//! `satex gui [DIR]`: the browser playground on this machine, on the project in `DIR`. The page's worker calls the routes
//! below instead of the wasm. Only this user's browser drives it ([`http::accept`] and the printed token). A folder's first
//! build needs a click, as a `latexmkrc` is Perl ([`Gui::trusted`]).

pub mod compile;
pub mod http;
mod opened;

use crate::cli::UNTRUSTED;
use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::project::trust;
use crate::util::lock;

const COOKIE: &str = "satex-gui";

pub struct Gui {
    pub dir: PathBuf,
    root: Mutex<Option<String>>,
    site: PathBuf,
    src: Option<PathBuf>,
    pub token: String,
    pub port: u16,
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    seen: Mutex<HashMap<PathBuf, Vec<u8>>>,
    log: Option<PathBuf>,
    said: Mutex<String>,
    flags: Vec<String>,
    max_request: u64,
    /// The browser's way in, until a request came with the secret.
    opened: Mutex<Option<opened::Opened>>,
}

#[derive(Default)]
struct Session {
    spec: Mutex<(Vec<String>, PathBuf)>,
    child: Mutex<Option<Child>>,
    stdin: Mutex<Option<ChildStdin>>,
    stdout: Mutex<Option<std::io::BufReader<ChildStdout>>>,
}

impl Session {
    fn stop(&self) {
        if let Some(mut child) = lock(&self.child).take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        lock(&self.stdin).take();
    }
}

pub struct Options {
    pub open: bool,
    pub dev: bool,
    pub verbose: bool,
    pub flags: Vec<String>,
    pub max_request: u64,
}

pub fn run(dir: &Path, port: u16, site: Option<&Path>, options: Options) -> Result<(), String> {
    let listener = http::bind(port)?;
    let (open, port) = (options.open, listener.local_addr().map_err(|e| e.to_string())?.port());
    let gui = Gui::new(dir, site, options, port)?;
    let url = format!("http://127.0.0.1:{}/play/?token={}", gui.port, gui.token);
    let root = lock(&gui.root).as_deref().map(|r| format!(", root {r}")).unwrap_or_default();
    // stdout may close (a closed terminal, `| head`): the server keeps serving
    let _ = writeln!(std::io::stdout(), "satex gui: {}{root} at\n  {url}\nCtrl+C stops", gui.dir.display());
    if let Some(log) = &gui.log {
        let _ =
            writeln!(std::io::stdout(), "The language server's messages go to {} (-v prints them here)", log.display());
    }
    if open {
        browse(&gui, &url);
    }
    gui.serve(listener);
    Ok(())
}

impl Gui {
    pub fn new(dir: &Path, site: Option<&Path>, options: Options, port: u16) -> Result<Arc<Gui>, String> {
        let Options { dev, verbose, flags, max_request, .. } = options;
        let given = dir.canonicalize().map_err(|e| format!("{}: {e}", dir.display()))?;
        let (dir, root) = match given.is_file() {
            true => (
                given.parent().map(Path::to_path_buf).unwrap_or_default(),
                given.file_name().map(|n| n.to_string_lossy().into_owned()),
            ),
            false => {
                let found = crate::plugins::discovery::scan(&given).root_document();
                let root = found.and_then(|p| Some(p.strip_prefix(&given).ok()?.to_string_lossy().replace('\\', "/")));
                (given, root)
            }
        };
        let site = find_site(site)?.canonicalize().map_err(|e| e.to_string())?;
        if crate::project::paths::cache_dir().is_some() {
            let _ = cache();
        }
        let src = dev
            .then(|| std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(PathBuf::new, PathBuf::from).join("doc/site"));
        let log = (!verbose).then(|| {
            let cfg = crate::project::config::Config::discover(&dir);
            let kept = cfg.cache.dir.or_else(crate::caches::format::default_cache_dir).or_else(|| cache().ok());
            kept.map(|kept| log_file(&kept, port))
        });
        let log = log.flatten();
        if let Some(log) = &log {
            let _ = crate::util::private_dir(log.parent().unwrap_or(&dir))
                .and_then(|()| crate::util::write_atomic(log, b""));
        }
        Ok(Arc::new(Gui {
            dir,
            root: Mutex::new(root),
            site,
            src,
            token: trust::token(),
            port,
            sessions: Mutex::default(),
            seen: Mutex::default(),
            log,
            said: Mutex::default(),
            flags,
            max_request,
            opened: Mutex::default(),
        }))
    }

    pub fn serve(self: Arc<Self>, listener: std::net::TcpListener) {
        http::serve(&listener, move |stream| _ = self.respond(stream));
    }

    fn respond(&self, mut stream: TcpStream) -> std::io::Result<()> {
        let gate = http::Token(COOKIE, &self.token);
        let admitted = |req: &http::Request| gate.admits(req);
        let Some(req) = http::accept(&mut stream, self.port, self.max_request, admitted)? else { return Ok(()) };
        if gate.enter(&mut stream, &req)? {
            lock(&self.opened).take();
            return Ok(());
        }
        let (method, path) = (req.method.as_str(), req.path.as_str());
        let session = || {
            let id = req.param("s").unwrap_or_default();
            lock(&self.sessions).entry(id).or_default().clone()
        };
        let json =
            |stream: &mut TcpStream, v: Value| http::send_fresh(stream, method, "a.json", v.to_string().into_bytes());
        match (method, path) {
            ("GET", "/__satex/local") => {
                let listed = compile::project(&self.dir);
                let files: Vec<Value> =
                    listed.iter().map(|(p, n)| json!([n, p.metadata().map(|m| m.len()).unwrap_or(0)])).collect();
                let config = crate::project::config::Config::discover(&self.dir);
                let frozen = crate::linter::Frozen::new(&config.project, std::slice::from_ref(&self.dir));
                let frozen: Vec<&String> = listed.iter().filter(|(p, _)| frozen.holds(p)).map(|(_, n)| n).collect();
                let name = self.dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let local = json!({ "dir": self.dir, "name": name, "root": *lock(&self.root), "files": files, "frozen": frozen });
                json(&mut stream, local)
            }
            (_, "/__satex/file") => {
                let asked = PathBuf::from(req.param("path").unwrap_or_default());
                let seen = |p: &Path, bytes: &[u8]| lock(&self.seen).insert(p.to_path_buf(), bytes.to_vec());
                let done = match method {
                    "GET" => self
                        .readable(&asked)
                        .and_then(|p| crate::util::read_whole(&p).ok().inspect(|b| _ = seen(&p, b))),
                    "PUT" => match self.inside(&asked) {
                        Some(p) => match (crate::util::read_whole(&p).ok(), self.seen_text(&p)) {
                            (Some(now), Some(was)) if now != was && now != req.body => {
                                seen(&p, &now);
                                return http::answer(
                                    &mut stream,
                                    "409 Conflict",
                                    method,
                                    "file",
                                    "no-cache",
                                    false,
                                    now,
                                );
                            }
                            _ => match save(&p, &req.body) {
                                Ok(()) => {
                                    crate::util::read_whole(&p).ok().map(|b| seen(&p, &b));
                                    Some(vec![])
                                }
                                Err(e) => {
                                    let why = e.to_string().into_bytes();
                                    let status = "422 Unprocessable Content";
                                    return http::answer(&mut stream, status, method, "file", "no-cache", false, why);
                                }
                            },
                        },
                        None => None,
                    },
                    "DELETE" => self.entry(&asked).and_then(|p| std::fs::remove_file(p).ok()).map(|()| vec![]),
                    _ => None,
                };
                match done {
                    Some(bytes) => http::send_fresh(&mut stream, method, "file", bytes),
                    None => http::status(&mut stream, "404 Not Found", ""),
                }
            }
            ("POST", "/__satex/root") => {
                let ask: Value = serde_json::from_slice(&req.body).unwrap_or_default();
                json(
                    &mut stream,
                    self.keep_root(ask["root"].as_str().unwrap_or_default()).unwrap_or_else(|e| json!({ "error": e })),
                )
            }
            ("POST", "/__satex/run") => {
                let ask: Value = serde_json::from_slice(&req.body).unwrap_or_default();
                json(&mut stream, self.command(&ask))
            }
            ("POST", "/__satex/lsp") => self.exchange(&session(), &mut stream, &req.body),
            ("POST", "/__satex/lsp/reset") => {
                let ask: Value = serde_json::from_slice(&req.body).unwrap_or_default();
                let s = session();
                s.stop();
                lock(&s.stdout).take();
                *lock(&s.spec) = (strings(&ask["args"]), self.cwd(&ask["cwd"]));
                http::status(&mut stream, "204 No Content", "")
            }
            ("POST", "/__satex/lsp/cancel") => {
                if let Some(stdin) = lock(&session().stdin).as_mut() {
                    let _ = stdin.write_all(b"{\"cancel\":true}\n").and_then(|()| stdin.flush());
                }
                http::status(&mut stream, "204 No Content", "")
            }
            ("GET", "/__satex/library") => match self.library(req.param("file")) {
                Some(bytes) => http::send_fresh(&mut stream, method, "a.json", bytes.to_vec()),
                None => http::status(&mut stream, "404 Not Found", ""),
            },
            ("GET", "/__satex/session") => {
                http::event_stream(&mut stream)?;
                // the page never writes again: a read returns once it is gone
                let _ = stream.read(&mut [0; 1]);
                if let Some(s) = lock(&self.sessions).remove(&req.param("s").unwrap_or_default()) {
                    s.stop();
                }
                Ok(())
            }
            _ if path.starts_with("/__satex/compile") => {
                let root = cache()?;
                let rest = &path["/__satex/compile".len()..];
                if method == "POST" && rest.is_empty() && !self.trusted(&req.body) {
                    return json(&mut stream, json!({ "error": UNTRUSTED }));
                }
                compile::respond(&mut stream, method, rest, &req.body, &root, Some(&self.dir))
            }
            (_, "/play/" | "/play/index.html") => {
                let page = http::page(&self.site, self.src.as_deref(), |m| {
                    m["local"] = json!({ "dir": self.dir, "trusted": trust::known(&self.dir) });
                    m["packages"] = json!([]);
                    m["preload"] = json!([]);
                });
                match page {
                    Some(page) => http::send_fresh(&mut stream, method, "index.html", page),
                    None => http::status(&mut stream, "500 Internal Server Error", ""),
                }
            }
            (_, "/search/" | "/search/index.html")
                if self.src.as_deref().is_some_and(|s| s.join("search.html").is_file()) =>
            {
                let src = self.src.as_deref().unwrap_or(Path::new(""));
                let page = http::filled(&crate::util::read_to_string(src.join("search.html")).unwrap_or_default());
                http::send_fresh(&mut stream, method, "index.html", page.into_bytes())
            }
            _ => match self.src.as_deref().and_then(|src| http::source(path, src)) {
                Some((name, body)) => http::send_fresh(&mut stream, method, &name, body),
                None if path.ends_with('/') && !self.site.join(format!(".{path}index.html")).exists() => {
                    http::status(&mut stream, "302 Found", &http::location(WEB, path))
                }
                None => http::file(&mut stream, &req, &self.site, |_, body| body),
            },
        }
    }

    /// Security: a build runs the project's files only after a click or earlier trust.
    fn trusted(&self, body: &[u8]) -> bool {
        let ask: Value = serde_json::from_slice(body).unwrap_or_default();
        if ask["cached"] == true || trust::known(&self.dir) {
            return true;
        }
        if ask["asked"] != true {
            return false;
        }
        let _ = trust::remember(&self.dir);
        true
    }

    fn exchange(&self, s: &Session, stream: &mut TcpStream, message: &[u8]) -> std::io::Result<()> {
        let mut out = lock(&s.stdout);
        if out.is_none() {
            let (args, cwd) = lock(&s.spec).clone();
            let started = Command::new(std::env::current_exe()?)
                .args(&self.flags)
                .args(&args)
                .args(["lsp", "--lines"])
                .current_dir(&cwd)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(match self.log.as_ref().and_then(|l| std::fs::OpenOptions::new().append(true).open(l).ok()) {
                    Some(log) => Stdio::from(log),
                    None => Stdio::inherit(),
                })
                .spawn();
            if let Ok(mut child) = started {
                *lock(&s.stdin) = child.stdin.take();
                *out = child.stdout.take().map(std::io::BufReader::new);
                *lock(&s.child) = Some(child);
            }
        }
        let sent = lock(&s.stdin)
            .as_mut()
            .is_some_and(|i| i.write_all(message).and_then(|()| i.write_all(b"\n")).and_then(|()| i.flush()).is_ok());
        stream.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        )?;
        let mut alive = true;
        if let (true, Some(reader)) = (sent, out.as_mut()) {
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                alive = alive && stream.write_all(line.as_bytes()).and_then(|()| stream.flush()).is_ok();
                if line.starts_with('[') {
                    return Ok(());
                }
                self.tell(&line);
            }
        }
        out.take();
        s.stop();
        stream.write_all(b"{\"error\":\"the language server stopped\"}\n")
    }

    fn keep_root(&self, root: &str) -> Result<Value, String> {
        if !self.inside(&self.dir.join(root)).is_some_and(|p| p.is_file()) {
            return Err(format!("{root}: no file of the project"));
        }
        let (file, _) = crate::project::config::recordable(&self.dir)?;
        let value = serde_yaml_ng::to_string(root).map_err(|e| e.to_string())?;
        crate::project::config::record_scalar(&file, &["project"], "root", value.trim_end())?;
        *lock(&self.root) = Some(root.to_string());
        Ok(
            json!({ "name": crate::project::config::FILE_NAME, "text": crate::util::read_to_string(&file).map_err(|e| e.to_string())? }),
        )
    }

    fn tell(&self, line: &str) {
        let Ok(status) = serde_json::from_str::<Value>(line) else { return };
        let text = status["params"]["text"].as_str().unwrap_or_default();
        let Some(file) = text.strip_prefix("analyzing ").and_then(|t| t.split(" (").next()) else { return };
        let file = file.to_string();
        let mut said = lock(&self.said);
        if *said != file {
            let _ = writeln!(std::io::stdout(), "satex gui: analyzing {file}…");
            *said = file;
        }
    }

    fn command(&self, ask: &Value) -> Value {
        let started = std::time::Instant::now();
        let mut command = Command::new(std::env::current_exe().unwrap_or_else(|_| "satex".into()));
        // the page's console is no Compile click, so it runs nothing an untrusted folder may not
        let gate = (!self.trusted(b"")).then_some("--read-only");
        command.args(gate).args(&self.flags).args(strings(&ask["args"])).current_dir(self.cwd(&ask["cwd"]));
        let Ok(out) = crate::cli::group::output_unless(&mut command, || None) else {
            return json!({ "lines": [["err", "satex did not start"]], "status": "aborted", "ms": 0 });
        };
        let lines = |kind: &str, bytes: &[u8]| -> Vec<Value> {
            String::from_utf8_lossy(bytes).lines().map(|l| json!([kind, l])).collect()
        };
        let mut all = lines("out", &out.stdout);
        all.extend(lines("err", &out.stderr));
        json!({ "lines": all, "status": out.status.code(), "ms": started.elapsed().as_millis() as u64 })
    }

    fn library(&self, file: Option<String>) -> Option<Arc<Vec<u8>>> {
        static MADE: Mutex<Option<HashMap<PathBuf, Arc<Vec<u8>>>>> = Mutex::new(None);
        let file = file.or_else(|| lock(&self.root).clone())?;
        let path = self.inside(&self.dir.join(file)).filter(|p| p.is_file())?;
        if let Some(made) = lock(&MADE).as_ref().and_then(|m| m.get(&path)) {
            return Some(made.clone());
        }
        let mut command = Command::new(std::env::current_exe().ok()?);
        command
            .args(&self.flags)
            .args(["query", "library", "--format", "json", "-f"])
            .arg(&path)
            .current_dir(&self.dir);
        let out = crate::cli::group::output_unless(&mut command, || None).ok()?;
        let made = Arc::new(out.stdout).clone();
        (made.first() == Some(&b'[')).then(|| lock(&MADE).get_or_insert_default().insert(path, made.clone()));
        Some(made)
    }

    fn cwd(&self, asked: &Value) -> PathBuf {
        asked
            .as_str()
            .and_then(|p| self.inside(Path::new(p)))
            .filter(|p| p.is_dir())
            .unwrap_or_else(|| self.dir.clone())
    }

    pub fn inside(&self, path: &Path) -> Option<PathBuf> {
        trust::inside(&self.dir, path)
    }

    fn entry(&self, path: &Path) -> Option<PathBuf> {
        Some(self.inside(path.parent()?)?.join(path.file_name()?))
    }

    pub fn readable(&self, path: &Path) -> Option<PathBuf> {
        self.inside(path).or_else(|| {
            let real = path.canonicalize().ok()?;
            let found = crate::util::process::kpsewhich(&[real.file_name()?.to_str()?], None);
            let found = PathBuf::from(found.trim()).canonicalize().ok()?;
            (found == real).then_some(real)
        })
    }
}

impl Gui {
    fn seen_text(&self, path: &Path) -> Option<Vec<u8>> {
        lock(&self.seen).get(path).cloned()
    }
}

/// An unchanged text is not written, so a watching build sees no change. A file's `\r\n` is kept. One not in UTF-8 is left
/// alone.
fn save(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let old = crate::util::read_whole(path).ok();
    let crlf = old.as_deref().is_some_and(|o| o.windows(2).any(|w| w == b"\r\n")) && !bytes.contains(&b'\r');
    let bytes = if crlf { String::from_utf8_lossy(bytes).replace('\n', "\r\n").into_bytes() } else { bytes.to_vec() };
    match old {
        Some(old) if old == bytes => Ok(()),
        Some(old) if std::str::from_utf8(&old).is_err() => Err(std::io::Error::other("not UTF-8: left as it is")),
        // Whole or not at all, so a build copying the project never reads half a file.
        _ => crate::util::write_atomic(path, &bytes),
    }
}

const WEB: &str = "https://eagleoutice.github.io/satex-analyzer";

const KEPT_LOGS: usize = 8;

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    // SAFETY: signal 0 sends nothing, it only asks whether the process is there.
    let there = |pid| unsafe { libc::kill(pid, 0) } == 0;
    libc::pid_t::try_from(pid)
        .is_ok_and(|pid| pid > 0 && (there(pid) || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)))
}

#[cfg(windows)]
fn alive(pid: u32) -> bool {
    let filter = format!("PID eq {pid}");
    let out = std::process::Command::new("tasklist").args(["/NH", "/FO", "CSV", "/FI", &filter]).output();
    out.map_or(true, |o| String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\"")))
}

#[cfg(not(any(unix, windows)))]
fn alive(_: u32) -> bool {
    false
}

fn log_file(cache: &Path, port: u16) -> PathBuf {
    let dir = cache.join("gui");
    let pid = std::process::id();
    let mut old: Vec<_> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .filter(|(_, p)| {
            let live = |n: &str| {
                n.split('-').nth(1).and_then(|p| p.strip_suffix(".log")).and_then(|p| p.parse().ok()).is_some_and(alive)
            };
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(".log") && !live(n))
        })
        .collect();
    old.sort();
    let drop = old.len().saturating_sub(KEPT_LOGS - 1);
    old.into_iter().take(drop).for_each(|(_, p)| _ = std::fs::remove_file(p));
    dir.join(format!("{port}-{pid}.log"))
}

/// It holds copies of the documents, so it is this user's alone, never a name another could have taken.
fn cache() -> std::io::Result<PathBuf> {
    static RUN: Mutex<Option<PathBuf>> = Mutex::new(None);
    if let Some(dir) = crate::project::paths::cache_dir().map(|d| d.join("satex-gui")) {
        return crate::util::own_dir(&dir).map(|()| dir);
    }
    let mut run = lock(&RUN);
    if run.is_none() {
        *run = Some(crate::util::fresh_temp("satex-gui")?);
    }
    Ok(run.clone().unwrap_or_default())
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect()
}

/// None without a cache folder: a page read from a shared one would run with the server's token.
fn built_file() -> Option<PathBuf> {
    crate::project::paths::cache_dir().map(|d| d.join("satex-gui.site"))
}

pub fn built(site: &Path) {
    if let (Ok(site), Some(file)) = (site.canonicalize(), built_file()) {
        let _ = file.parent().map(crate::util::private_dir);
        let _ = crate::util::write_atomic(&file, site.display().to_string().as_bytes());
    }
}

#[cfg(gui_pages)]
const PAGES: Option<&[u8]> = Some(include_bytes!(env!("SATEX_GUI_PAGES")));
#[cfg(not(gui_pages))]
const PAGES: Option<&[u8]> = None;

/// Unpacks beside the folder and renames, so a second `satex gui` never sees half the pages.
fn unpacked(pages: &[u8], cache: &Path) -> Result<PathBuf, String> {
    let dir = cache.join(format!("satex-gui-pages-{}", &crate::util::digest::sha256(pages)[..12]));
    if dir.join("play/index.html").is_file() {
        return Ok(dir);
    }
    let files = crate::lsp::templates::unzip(pages, &Default::default())?;
    let tmp = crate::util::private_dir(cache).and_then(|()| crate::util::fresh_dir(&dir));
    let tmp = tmp.map_err(|e| format!("{}: {e}", cache.display()))?;
    let written = files.iter().try_for_each(|(path, bytes)| crate::util::write_atomic(&tmp.join(path), bytes));
    let placed = written.and_then(|()| std::fs::rename(&tmp, &dir));
    let _ = std::fs::remove_dir_all(&tmp);
    match placed {
        Err(_) if dir.join("play/index.html").is_file() => Ok(dir),
        Err(e) => Err(format!("{}: {e}", dir.display())),
        Ok(()) => Ok(dir),
    }
}

fn find_site(given: Option<&Path>) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().ok();
    let beside = exe.as_deref().and_then(Path::parent).and_then(Path::parent).map(|p| p.join("share/satex/site"));
    let checkout = exe.as_deref().and_then(Path::parent).and_then(Path::parent).map(|p| p.join("site"));
    let found = match given {
        Some(site) => Some(site.to_path_buf()),
        None => {
            let usable = |s: &PathBuf| s.join("play/index.html").is_file();
            let here = beside.into_iter().chain(checkout).find(usable);
            match (here, PAGES) {
                (None, Some(pages)) => {
                    let kept = crate::project::paths::cache_dir().map_or_else(cache, Ok);
                    Some(unpacked(pages, &kept.map_err(|e| e.to_string())?)?)
                }
                (here, _) => {
                    here.or_else(|| Some(crate::util::read_to_string(built_file()?).ok()?.into()).filter(usable))
                }
            }
        }
    };
    found.filter(|s| s.join("play/index.html").is_file()).ok_or_else(|| {
        "satex gui needs its pages, and this build has none: install a release (`cargo install satex-analyzer`), \
         pass `--site DIR` with a built site, or run `cargo playground` once in a checkout of satex"
            .to_string()
    })
}

/// Starts the system's opener on a page leading to `url`, which holds the secret (see [`opened`]).
fn browse(gui: &Gui, url: &str) {
    let opener: &[&str] = if cfg!(target_os = "macos") {
        &["open"]
    } else if cfg!(windows) {
        &["cmd", "/C", "start", ""]
    } else {
        &["xdg-open"]
    };
    let write = |within: PathBuf| opened::Opened::write(&within, url);
    let made = crate::project::paths::home_dir().and_then(|home| write(home).ok());
    let Some(made) = made.or_else(|| write(cache().ok()?).ok()) else { return };
    opened::remove_on_signal(&made);
    let _ =
        Command::new(opener[0]).args(&opener[1..]).arg(made.page()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    *lock(&gui.opened) = Some(made);
    let _ = writeln!(std::io::stdout(), "If the browser shows no page, open the address above.");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_pages_are_unpacked_once() {
        let (mut zip, mut central) = (Vec::new(), Vec::new());
        for (name, body) in [("play/index.html", "<p>hi"), ("rules.json", "{}")] {
            let (n, size) = ((name.len() as u16).to_le_bytes(), (body.len() as u32).to_le_bytes());
            let common = [&[20, 0][..], &[0; 12], &size, &size, &n, &[0, 0]].concat();
            let at = (zip.len() as u32).to_le_bytes();
            central.extend([&b"PK\x01\x02\x14\0"[..], &common, &[0; 10], &at, name.as_bytes()].concat());
            zip.extend([&b"PK\x03\x04"[..], &common, name.as_bytes(), body.as_bytes()].concat());
        }
        let sizes = [(central.len() as u32).to_le_bytes(), (zip.len() as u32).to_le_bytes()].concat();
        zip.extend([&central[..], b"PK\x05\x06\0\0\0\0\x02\0\x02\0", &sizes, &[0, 0]].concat());
        let cache = crate::util::TestDir::new("gui-pages-test");
        let dir = unpacked(&zip, &cache).unwrap();
        assert_eq!(std::fs::read(dir.join("play/index.html")).unwrap(), b"<p>hi");
        assert_eq!(unpacked(&zip, &cache).unwrap(), dir);
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1, "nothing half written stays");
    }

    #[test]
    fn each_instance_has_its_own_log_under_the_cache() {
        let cache = crate::util::TestDir::new("gui-log-test");
        let (a, b) = (log_file(&cache, 8800), log_file(&cache, 8801));
        assert_ne!(a, b);
        assert!(a.starts_with(&cache) && b.starts_with(&cache));
        let dir = cache.join("gui");
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..KEPT_LOGS + 4 {
            std::fs::write(dir.join(format!("{i}-4000000{i}.log")), "").unwrap();
        }
        log_file(&cache, 8802);
        let left = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(left, KEPT_LOGS - 1, "the newest ended instances stay, with room for the new log");
    }
}
