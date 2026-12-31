//! Builds the site and its playground from this tree and serves them on localhost (`doc/developing.md`):
//! `cargo playground [--port 8000] [--out target/site] [--dev] [--as-is]`.
//! `--dev` serves CSS, JS and the playground page from the sources and reloads on change. `--as-is` builds nothing.

#![forbid(unsafe_code)]

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicU32, Ordering};

use satex::cli::gui::{compile, http};

const COOKIE: &str = "satex-playground";

/// The address to open. The token lets a page run the compiler, so only a terminal shows it: a log keeps it.
fn address(port: u16, token: &str, terminal: bool) -> String {
    let url = format!("http://127.0.0.1:{port}/play/");
    match terminal {
        true => format!("{url}?token={token}"),
        false => format!("{url} (to compile, add ?token= from target/playground-token/token)"),
    }
}

/// A newer server uses it to ask an older one to quit.
fn secret(root: &Path) -> Result<String, String> {
    let dir = root.join("target/playground-token");
    let file = dir.join("token");
    let kept = || std::fs::read_to_string(&file).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
    if let Some(token) = kept() {
        return Ok(token);
    }
    std::fs::create_dir_all(root.join("target"))
        .and_then(|()| satex::util::private_dir(&dir))
        .and_then(|()| satex::util::write_atomic(&file, satex::project::trust::token().as_bytes()))
        .map_err(|e| format!("{}: {e}", file.display()))?;
    kept().ok_or_else(|| format!("{}: not written", file.display()))
}

static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

fn main() -> ExitCode {
    satex::install();
    STARTED.get_or_init(std::time::Instant::now);
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("playground: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let (mut port, mut out, mut profile) = ("8000".to_string(), PathBuf::from("target/site"), "playground");
    let (mut dev, mut serving, mut as_is) = (false, true, false);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" => port = args.next().ok_or("--port needs a number")?,
            "--out" => out = args.next().ok_or("--out needs a directory")?.into(),
            "--release" => profile = "release",
            "--dev" => dev = true,
            "--as-is" => as_is = true,
            "--build-only" => serving = false,
            _ => {
                return Err(format!(
                    "unknown argument `{arg}`. Usage: cargo playground [--port N] [--out DIR] [--release] [--dev] [--as-is] [--build-only]"
                ));
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    if !serving {
        let site = root.join(&out);
        let lock = build(root, &site, profile)?;
        return finish(root, &site, profile, &lock);
    }
    let dev = dev.then(|| root.join("doc/site"));
    let token = secret(root)?;
    take_over(&port, &token);
    let port: u16 = port.parse().map_err(|_| format!("`{port}` is no port"))?;
    let built = root.join(&out).join("play/index.html").is_file();
    if built && (as_is || (dev.is_some() && !outdated(root, &root.join(&out)))) {
        let listener = http::bind(port)?;
        warm(root, &root.join(&out));
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        _ = PORT.set(port);
        let url = address(port, &token, std::io::stdout().is_terminal());
        println!("playground: serving the existing build in {} at {url}", out.display());
        return serve(&root.join(&out), listener, dev, token);
    }
    let site = root.join(&out);
    let listener = http::bind(port)?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    _ = PORT.set(port);
    let url = address(port, &token, std::io::stdout().is_terminal());
    if site.join("play/index.html").is_file() {
        println!("playground: serving the last build at {url} while rebuilding. Ctrl+C stops");
        let next = site.clone();
        std::thread::spawn(move || match build(root, &next, profile) {
            Ok(lock) => finished(finish(root, &next, profile, &lock)),
            Err(message) => eprintln!("playground: {message}. The last build stays"),
        });
        return serve(&site, listener, dev, token);
    }
    let lock = build(root, &site, profile)?;
    let next = site.clone();
    std::thread::spawn(move || finished(finish(root, &next, profile, &lock)));
    println!("playground: serving {url}. Ctrl+C stops");
    serve(&site, listener, dev, token)
}

/// After the fast build: the whole one, swapped in when done. `_lock` keeps other builds out.
/// A failed satex-doc still lets the site build run; the first failure is the result.
fn finish(root: &Path, site: &Path, profile: &str, _lock: &std::fs::File) -> Result<(), String> {
    warm(root, site);
    say("built without the slow steps. Reload the page to load it. The rest follows");
    let docs = docs(root, profile)
        .map_err(|message| format!("{message}. The pages satex-doc could not write stay as they are"));
    site_build(root, site, profile, false)
        .and_then(|()| swap(site))
        .map_err(|message| format!("{message}. The fast build stays"))?;
    warm(root, site);
    satex::cli::gui::built(site);
    let took = STARTED.get().map_or(0, |t| t.elapsed().as_secs());
    say(&format!("built whole in {}m{:02}s. Reload the page to load this build", took / 60, took % 60));
    docs
}

fn outdated(root: &Path, site: &Path) -> bool {
    let time = |p: &Path| p.metadata().ok().and_then(|m| m.modified().ok());
    let Some(built) = time(&site.join("play/index.html")) else { return true };
    ["doc", "crates", "src", "Cargo.toml", "Cargo.lock"].iter().any(|part| {
        let files = walkdir::WalkDir::new(root.join(part)).into_iter().flatten().filter(|e| e.file_type().is_file());
        files.filter_map(|e| time(e.path())).any(|t| t > built)
    })
}

fn warm(root: &Path, site: &Path) {
    compile::warm(&compile::root(site), &root.join("doc/site/examples"));
}

fn finished(result: Result<(), String>) {
    if let Err(message) = result {
        eprintln!("playground: {message}");
    }
}

static BUILD: AtomicU32 = AtomicU32::new(0);

fn tracked(command: &mut Command) -> Result<(), String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let mut child = command.spawn().map_err(|e| format!("cannot run {name}: {e}"))?;
    BUILD.store(child.id(), Ordering::SeqCst);
    let status = child.wait().map_err(|e| e.to_string());
    BUILD.store(0, Ordering::SeqCst);
    let status = status?;
    status.success().then_some(()).ok_or_else(|| format!("{name} failed ({status})"))
}

fn stop_build() {
    let build = BUILD.swap(0, Ordering::SeqCst);
    if build != 0 {
        satex::util::process::kill(build, "TERM");
    }
}

fn docs(root: &Path, profile: &str) -> Result<(), String> {
    say("README and wiki pages from doc/src");
    let built = target(root).join(profile);
    tracked(
        Command::new(built.join("satex-doc"))
            .env("SATEX_DOC_BIN", built.join("satex"))
            .env("SATEX_NO_SETUP", "1")
            .current_dir(root),
    )
}

fn target(root: &Path) -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from)
}

static PORT: std::sync::OnceLock<u16> = std::sync::OnceLock::new();

fn site_build(root: &Path, site: &Path, profile: &str, fast: bool) -> Result<(), String> {
    let target = target(root);
    let mut python = Command::new("python3");
    python
        .arg("doc/site/build.py")
        .arg("--satex")
        .arg(target.join(profile).join("satex"))
        .arg("--wasm")
        .arg(target.join("wasm32-unknown-emscripten").join(profile))
        .args(["--keep-listings", "--out"])
        .arg(site.with_extension("next"))
        .arg("--work")
        .arg(site.with_file_name("site-work"))
        .env("SATEX_WASM_READY", target.join("playground-wasm.ready"))
        .envs(PORT.get().map(|port| ("SITE_URL", format!("http://127.0.0.1:{port}"))))
        .current_dir(root);
    python.arg(if fast { "--fast" } else { "--precompress" });
    tracked(&mut python).map_err(|e| format!("doc/site/build.py: {e}"))
}

fn swap(site: &Path) -> Result<(), String> {
    let old = site.with_extension("old");
    let _ = std::fs::remove_dir_all(&old);
    if site.exists() {
        std::fs::rename(site, &old).map_err(|e| e.to_string())?;
    }
    std::fs::rename(site.with_extension("next"), site).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

/// Builds into `site.next` and swaps it in. The returned lock holds until the whole build is done.
fn build(root: &Path, site: &Path, profile: &'static str) -> Result<std::fs::File, String> {
    say("[1/4] toolchain: wasm32-unknown-emscripten, Emscripten SDK");
    let wasm = wasm_cargo()?;
    let cargo = || {
        let mut c = Command::new(wasm.get_program());
        c.envs(wasm.get_envs().filter_map(|(k, v)| Some((k, v?)))).current_dir(root);
        c
    };
    let path = emscripten_path(root)?;
    let target = target(root);
    // One build at a time: two would share the site's work directory and its caches.
    std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    let lock = std::fs::File::create(target.join("playground.lock")).map_err(|e| e.to_string())?;
    if lock.try_lock().is_err() {
        say("another playground build is running. Waiting for it to finish");
        lock.lock().map_err(|e| e.to_string())?;
    }
    // Both builds share one source and profile, since a cache is keyed on the source digest. The native
    // one uses the `cargo` running this, whose library build it reuses (rustup's `rustc` would redo it).
    say("[2/4] satex, native");
    step(
        Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .args([
                "build",
                "--locked",
                "--profile",
                profile,
                "--features",
                "tools",
                "-p",
                "satex-analyzer",
                "-p",
                "satex-docs",
                "--bin",
                "satex",
                "--bin",
                "satex-doc",
            ])
            .current_dir(root),
    )?;
    say("[3/4] satex, wasm, while [4/4] builds the site: pages, TeX files, caches");
    let ready = target.join("playground-wasm.ready");
    let _ = std::fs::remove_file(&ready);
    let (root_, site_) = (root.to_path_buf(), site.to_path_buf());
    let python = std::thread::spawn(move || site_build(&root_, &site_, profile, true));
    let built = step(
        cargo()
            .args([
                "build",
                "--locked",
                "-q",
                "--profile",
                profile,
                "--target",
                "wasm32-unknown-emscripten",
                "--bin",
                "satex",
            ])
            .env("PATH", &path),
    );
    let _ = std::fs::write(&ready, if built.is_ok() { "ok" } else { "failed" });
    eprintln!(
        "{}playground: [3/4] satex, wasm: {}",
        satex::util::style::CLEAR_REST,
        if built.is_ok() { "built" } else { "failed" }
    );
    if built.is_err() {
        stop_build();
    }
    let python = python.join().map_err(|_| "doc/site/build.py's thread panicked".to_string())?;
    built?;
    python?;
    swap(site)?;
    Ok(lock)
}

/// Serves like GitHub Pages: `.gz` beside a file for gzip clients, hashed assets cached for good.
fn serve(site: &Path, listener: std::net::TcpListener, dev: Option<PathBuf>, token: String) -> Result<(), String> {
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let limit = satex::project::config::CompileConfig::default().max_request.as_u64();
    let site = site.canonicalize().map_err(|e| format!("{}: {e}", site.display()))?;
    http::serve(&listener, move |stream| {
        let gate = http::Token(COOKIE, &token);
        _ = respond(stream, &site, dev.as_deref(), port, limit, &gate);
    });
    Ok(())
}

fn respond(
    mut stream: std::net::TcpStream,
    site: &Path,
    dev: Option<&Path>,
    port: u16,
    limit: u64,
    gate: &http::Token,
) -> std::io::Result<()> {
    let admitted = |req: &http::Request| !req.path.starts_with("/__satex/") || gate.admits(req);
    let Some(req) = http::accept(&mut stream, port, limit, admitted)? else { return Ok(()) };
    if gate.enter(&mut stream, &req)? {
        return Ok(());
    }
    let (method, path) = (req.method.as_str(), req.path.as_str());
    if method == "POST" && path == "/__satex/quit" {
        http::status(&mut stream, "200 OK", "x-satex-playground: quit\r\n")?;
        let _ = std::io::Write::flush(&mut stream);
        stop_build();
        std::process::exit(0);
    }
    if let Some(rest) = path.strip_prefix("/__satex/compile") {
        return compile::respond(&mut stream, method, rest, &req.body, &compile::root(site), None);
    }
    let Some(src) = dev else { return http::file(&mut stream, &req, site, |_, body| body) };
    if path == "/__dev/events" {
        return watch(stream, src);
    }
    let found = match path {
        "/__dev.js" => Some(("dev.js".into(), include_bytes!("../../doc/site/dev.js").to_vec())),
        "/play/sw.js" => std::fs::read_to_string(src.join("sw.js"))
            .ok()
            .map(|w| ("sw.js".into(), w.replace("__VERSION__", "dev").into_bytes())),
        "/play/" | "/play/index.html" => http::page(site, Some(src), |_| ()).map(|p| ("index.html".into(), p)),
        _ => http::source(path, src),
    };
    match found {
        Some((name, body)) => http::send_fresh(&mut stream, method, &name, dev_inject(&name, body)),
        None => http::file(&mut stream, &req, site, dev_inject),
    }
}

fn dev_inject(name: &str, body: Vec<u8>) -> Vec<u8> {
    if !name.ends_with(".html") {
        return body;
    }
    String::from_utf8_lossy(&body).replace("</body>", "<script src=\"/__dev.js\"></script></body>").into_bytes()
}

fn stamps(dir: &Path) -> (std::time::SystemTime, std::time::SystemTime) {
    let (mut css, mut rest) = (std::time::UNIX_EPOCH, std::time::UNIX_EPOCH);
    for e in walkdir::WalkDir::new(dir).into_iter().flatten().filter(|e| e.file_type().is_file()) {
        let Some(t) = e.metadata().ok().and_then(|m| m.modified().ok()) else { continue };
        let slot = if e.path().extension().is_some_and(|x| x == "css") { &mut css } else { &mut rest };
        *slot = (*slot).max(t);
    }
    (css, rest)
}

fn watch(mut stream: std::net::TcpStream, dir: &Path) -> std::io::Result<()> {
    use std::io::Write;
    http::event_stream(&mut stream)?;
    let mut seen = stamps(dir);
    loop {
        std::thread::sleep(std::time::Duration::from_millis(250));
        let now = stamps(dir);
        let event = if now.1 != seen.1 {
            "data: reload\n\n"
        } else if now.0 != seen.0 {
            "data: css\n\n"
        } else {
            ": \n\n"
        };
        seen = now;
        stream.write_all(event.as_bytes())?;
        stream.flush()?;
    }
}

fn say(what: &str) {
    println!("playground: {what}");
}

fn take_over(port: &str, token: &str) {
    use std::io::{Read, Write};
    let Ok(port) = port.parse::<u16>() else { return };
    let Ok(mut stream) = std::net::TcpStream::connect(("127.0.0.1", port)) else { return };
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
    let quit = format!("POST /__satex/quit HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nCookie: {COOKIE}={token}\r\n\r\n");
    let _ = stream.write_all(quit.as_bytes());
    let mut reply = String::new();
    let _ = stream.read_to_string(&mut reply);
    if !reply.contains("x-satex-playground: quit") {
        return;
    }
    for _ in 0..40 {
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            say(&format!("stopped the playground server that held port {port}"));
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

fn wasm_cargo() -> Result<Command, String> {
    let var = |name, default| std::env::var_os(name).unwrap_or_else(|| std::ffi::OsString::from(default));
    let libdir = Command::new(var("RUSTC", "rustc"))
        .args(["--print", "target-libdir", "--target", "wasm32-unknown-emscripten"])
        .output();
    if libdir.is_ok_and(|o| o.status.success() && Path::new(String::from_utf8_lossy(&o.stdout).trim()).is_dir()) {
        return Ok(Command::new(var("CARGO", "cargo")));
    }
    let rustup = |args: &[&str]| -> Result<String, String> {
        match Command::new("rustup").args(args).output() {
            Ok(out) if out.status.success() => Ok(String::from_utf8_lossy(&out.stdout).trim().to_string()),
            Ok(out) => Err(format!("rustup {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim())),
            Err(e) => Err(format!("no rustc with the wasm32-unknown-emscripten target and no rustup: {e}")),
        }
    };
    let active = rustup(&["show", "active-toolchain"])?;
    let toolchain = active.split_whitespace().next().ok_or("rustup has no default toolchain")?.to_string();
    if !rustup(&["target", "list", "--installed", "--toolchain", &toolchain])?
        .lines()
        .any(|t| t == "wasm32-unknown-emscripten")
    {
        step(Command::new("rustup").args(["target", "add", "wasm32-unknown-emscripten", "--toolchain", &toolchain]))?;
    }
    let mut cargo = Command::new(rustup(&["which", "cargo", "--toolchain", &toolchain])?);
    cargo.env("RUSTC", rustup(&["which", "rustc", "--toolchain", &toolchain])?);
    Ok(cargo)
}

fn emscripten_path(root: &Path) -> Result<String, String> {
    let path = std::env::var("PATH").unwrap_or_default();
    if satex::project::paths::which("emcc").is_ok() {
        return Ok(path);
    }
    let emsdk = match std::env::var("EMSDK") {
        Ok(dir) => PathBuf::from(dir),
        Err(_) => install_emsdk(root)?,
    };
    let compiler = emsdk.join("upstream/emscripten");
    if !compiler.join("emcc").exists() {
        return Err(format!("{} has no emcc: run `emsdk install` and `emsdk activate` there", compiler.display()));
    }
    Ok(format!("{}:{}:{path}", compiler.display(), emsdk.display()))
}

fn emsdk_version(root: &Path) -> Result<String, String> {
    let path = root.join(".github/workflows/pages.yml");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let workflow: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let jobs = workflow["jobs"].as_mapping().into_iter().flatten();
    jobs.flat_map(|(_, job)| job["steps"].as_sequence().into_iter().flatten())
        .find(|step| step["uses"].as_str().is_some_and(|u| u.contains("/setup-emsdk@")))
        .and_then(|step| step["with"]["version"].as_str().map(str::to_string))
        .ok_or_else(|| format!("{}: no setup-emsdk step with a version", path.display()))
}

fn install_emsdk(root: &Path) -> Result<PathBuf, String> {
    let version = emsdk_version(root)?;
    let emsdk = root.join("target/emsdk");
    if !emsdk.join("emsdk").exists() {
        println!("playground: installing the Emscripten SDK {version} into {}", emsdk.display());
        step(
            Command::new("git")
                .args(["clone", "--depth", "1", "https://github.com/emscripten-core/emsdk.git"])
                .arg(&emsdk),
        )?;
    }
    if !emsdk.join("upstream/emscripten/emcc").exists() {
        step(Command::new("./emsdk").args(["install", &version]).current_dir(&emsdk))?;
        step(Command::new("./emsdk").args(["activate", &version]).current_dir(&emsdk))?;
    }
    Ok(emsdk)
}

fn step(command: &mut Command) -> Result<(), String> {
    let status = command.status().map_err(|e| format!("cannot run {:?}: {e}", command.get_program()))?;
    status.success().then_some(()).ok_or_else(|| format!("{:?} failed ({status})", command.get_program()))
}

#[cfg(test)]
mod tests {
    /// A page edited after the build is served from a new one: `--dev` once kept pages two days old.
    #[test]
    fn a_build_older_than_its_sources_is_outdated() {
        let root = satex::util::TestDir::new("playground-outdated");
        let site = root.join("site");
        let write = |p: &std::path::Path| {
            std::fs::create_dir_all(p.parent().expect("a parent")).expect("folders");
            std::fs::write(p, "x").expect("a file");
        };
        let at = |p: &std::path::Path, seconds| {
            let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
            std::fs::File::options().write(true).open(p).and_then(|f| f.set_modified(time)).expect("a time");
        };
        let (page, source) = (site.join("play/index.html"), root.join("doc/site/template.html"));
        write(&source);
        assert!(super::outdated(&root, &site), "none built");
        write(&page);
        at(&page, 20);
        at(&source, 10);
        assert!(!super::outdated(&root, &site));
        at(&source, 30);
        assert!(super::outdated(&root, &site));
    }

    #[test]
    fn only_a_terminal_shows_the_token() {
        assert_eq!(super::address(8000, "s3", true), "http://127.0.0.1:8000/play/?token=s3");
        assert!(!super::address(8000, "s3", false).contains("s3"));
    }

    #[test]
    fn the_workflow_names_the_emscripten_version() {
        let version = super::emsdk_version(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert!(version.split('.').all(|n| n.parse::<u32>().is_ok()), "{version}");
    }
}
