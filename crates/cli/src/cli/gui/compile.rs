//! The playground's Compile button, on this machine's TeX.
//! `POST /__satex/compile` takes `{main, files, at?, pages?}` and runs `satex compile`
//! (or `satex slice --at`) in a fresh directory beside the site, with the page's `sets`
//! (`KEY=VALUE`, each a `--set`). The answer holds the pages (PNG by `pdftocairo`, none
//! with `pages: false`), their words (`pdftotext -bbox`), the objects and link annotations
//! (`qpdf --json`), the log, the explained messages and every command run.
//! A file is text or `{"b64": ...}` (an image). The same request answers from the kept
//! build, and with `cached` only a kept build answers.
//! `GET /__satex/compile/ID/FILE` serves a build's files. `GET /__satex/compile` probes
//! for the server; a static host has none, so the page offers Compile only where it answers.
//! Under `satex gui` a build starts from a copy of the project (`base`, ignored files
//! too: [`inputs`]), with the page's texts laid over it.
use crate::util::lock;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::Ordering::Relaxed;

use serde_json::{Value, json};

use super::http::{inert, send_fresh, status};
use crate::cli::group::output_unless;

/// Builds kept for their pages and SyncTeX data: the newest few.
const KEEP: usize = 4;
/// The resolution of the page images, which the answer names.
const PAGE_DPI: u32 = 144;

/// One build at a time: TeX runs are heavy, the page waits anyway.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// Whether the caches of a fresh `satex` are still being built.
static WARMING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Builds the page asked for that wait for [`ONE`]: the warm-up yields to them.
static WANTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Counts requests that supersede the build under way (another root): a build stops once it moved on.
static SUPERSEDED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Compiles every example once in the background, so the first Compile finds
/// the native caches built: a stale cache costs a minute, a warm one seconds.
/// One warm-up per site root: the caches it fills are shared, so a second server serves
/// at once and leaves the folder to the first, whose lock ends with its process.
pub fn warm(root: &Path, examples: &Path) {
    let (root, examples) = (root.to_path_buf(), examples.to_path_buf());
    let _ = crate::util::private_dir(&root);
    let Ok(Some(held)) = crate::cli::cache::background::try_lock(&root.join("warm.lock")) else { return };
    WARMING.store(true, std::sync::atomic::Ordering::Relaxed);
    std::thread::spawn(move || {
        let _held = held;
        let dir = root.join("warm");
        let _ = std::fs::remove_dir_all(&dir);
        let copied = std::fs::create_dir_all(&dir).is_ok()
            && std::fs::read_dir(&examples)
                .into_iter()
                .flatten()
                .flatten()
                .all(|e| crate::util::copy(e.path(), dir.join(e.file_name())).is_ok());
        let satex = std::env::current_exe().map(|e| e.with_file_name("satex"));
        if let (true, Ok(satex)) = (copied, satex) {
            // Example by example, each stopped and taken again later when the page asks for a build.
            let mut todo: std::collections::VecDeque<String> = mains(&dir).into();
            while let Some(main) = todo.pop_front() {
                while WANTED.load(Relaxed) > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                let _one = lock(&ONE);
                let mut command = Command::new(&satex);
                command
                    .args(["--format", "json", "--set", "compile.wait=true", "compile", "-f", &main])
                    .current_dir(&dir);
                let wanted = || (WANTED.load(Relaxed) > 0).then(|| "a build of the page comes first".to_string());
                if output_unless(&mut command, wanted).is_err() {
                    todo.push_back(main);
                }
            }
        }
        WARMING.store(false, std::sync::atomic::Ordering::Relaxed);
    });
}

/// The root documents among `dir`'s `.tex` files: those with a `\documentclass`.
fn mains(dir: &Path) -> Vec<String> {
    let mut mains: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| crate::util::read_to_string(e.path()).is_ok_and(|t| t.contains("\\documentclass")))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.ends_with(".tex"))
        .collect();
    mains.sort();
    mains
}

/// Where the builds of the site `site` go: beside it.
pub fn root(site: &Path) -> PathBuf {
    site.with_file_name(format!("{}-compile", site.file_name().and_then(|n| n.to_str()).unwrap_or("site")))
}

pub fn respond(
    stream: &mut std::net::TcpStream,
    method: &str,
    rest: &str,
    body: &[u8],
    root: &Path,
    base: Option<&Path>,
) -> std::io::Result<()> {
    let root = root.to_path_buf();
    // `POST /__satex/compile/render`: a PDF's first page as PNG, for the image dialog (doc/site/dialogs.js)
    if method == "POST" && rest == "/render" {
        return match render(&root, body) {
            Some(png) => send_fresh(stream, method, "page.png", png),
            None => status(stream, "422 Unprocessable", ""),
        };
    }
    if method == "POST" && rest.is_empty() {
        // A request for another root stops the build under way; the warm-up yields to any.
        if serde_json::from_slice::<Value>(body).is_ok_and(|r| r["supersedes"] == true) {
            SUPERSEDED.fetch_add(1, Relaxed);
        }
        WANTED.fetch_add(1, Relaxed);
        let one = lock(&ONE);
        WANTED.fetch_sub(1, Relaxed);
        let mut runs = Vec::new();
        let stop = Stop::new(stream, body);
        // asked for no longer while it waited its turn: not built at all
        let answer = match stop.why() {
            Some(why) => json!({ "error": why }),
            None => {
                build(&root, body, base, &mut runs, &stop).unwrap_or_else(|e| json!({ "error": e, "commands": runs }))
            }
        };
        drop(one);
        // the answer is written as any other: waiting for the page to take it
        stream.set_nonblocking(false)?;
        return send_fresh(stream, method, "answer.json", answer.to_string().into_bytes());
    }
    if rest.is_empty() {
        let warming = WARMING.load(std::sync::atomic::Ordering::Relaxed);
        let probe = json!({ "compile": true, "warming": warming });
        return send_fresh(stream, method, "probe.json", probe.to_string().into_bytes());
    }
    // `ID.zip`, `ID/slice.zip`: every file of that build, sources as compiled included
    if let Some(build) = rest.strip_suffix(".zip") {
        let dir = root.join(build.trim_start_matches('/')).canonicalize().ok();
        if let Some(dir) = dir.filter(|d| root.canonicalize().is_ok_and(|r| d.starts_with(&r) && *d != r) && d.is_dir())
        {
            let name = format!("{}.zip", dir.file_name().and_then(|n| n.to_str()).unwrap_or("build"));
            return send_fresh(stream, method, &name, zip(&dir)?);
        }
    }
    let file = root.join(rest.trim_start_matches('/')).canonicalize().ok();
    match file.filter(|f| root.canonicalize().is_ok_and(|r| f.starts_with(r)) && f.is_file()) {
        Some(f) => {
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
            let bytes = crate::util::read_whole(&f)?;
            inert(stream, method, &name, bytes)
        }
        None => status(stream, "404 Not Found", ""),
    }
}

/// The first page of the PDF `pdf` as PNG, by `pdftocairo`.
fn render(root: &Path, pdf: &[u8]) -> Option<Vec<u8>> {
    crate::util::private_dir(root).ok()?;
    let dir = crate::util::fresh_dir(&root.join("render")).ok()?;
    crate::util::write_atomic(&dir.join("in.pdf"), pdf).ok()?;
    let ok = Command::new("pdftocairo")
        .args(["-png", "-singlefile", "-f", "1", "-l", "1", "-r", "96", "in.pdf", "page"])
        .current_dir(&dir)
        .status()
        .is_ok_and(|s| s.success());
    let png = ok.then(|| crate::util::read_whole(dir.join("page.png")).ok()).flatten();
    let _ = std::fs::remove_dir_all(&dir);
    png
}

/// One build of the request's project in a new directory under `root`.
/// Every command it runs goes into `runs`, the page shows them.
fn build(root: &Path, body: &[u8], base: Option<&Path>, runs: &mut Vec<Value>, stop: &Stop) -> Result<Value, String> {
    let mut request: Value = serde_json::from_slice(body).map_err(|e| format!("bad request: {e}"))?;
    let main = request["main"].as_str().filter(|m| safe(m)).ok_or("no main file")?.to_string();
    let main = main.as_str();
    // the project's other files, by name, size and time: a change to one is another build
    let copied: Vec<(PathBuf, String)> = base.map(inputs).unwrap_or_default();
    let stamps: Vec<String> = copied
        .iter()
        .filter_map(|(p, n)| {
            let m = p.metadata().ok()?;
            Some(format!("{n} {} {:?}", m.len(), m.modified().ok()?))
        })
        .collect();
    // another satex may read the same build otherwise
    request["base"] = json!([crate::util::program_id(), stamps]);
    let key = request_key(&request);
    if let Some(kept) = kept(root, &key) {
        return Ok(kept);
    }
    if request["cached"].as_bool() == Some(true) {
        return Ok(json!({ "none": true }));
    }
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis()
        .to_string();
    prune(root);
    let dir = root.join(&id);
    for (file, name) in &copied {
        let to = dir.join(name);
        std::fs::create_dir_all(to.parent().unwrap_or(&dir)).map_err(|e| e.to_string())?;
        match crate::util::copy(file, &to) {
            // gone since the listing (a build or an editor renamed it): the build goes without it
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            r => _ = r.map_err(|e| format!("{}: {e}", file.display()))?,
        }
    }
    for (name, text) in request["files"].as_object().into_iter().flatten() {
        let bytes = text.as_str().map(|t| t.as_bytes().to_vec()).or_else(|| Some(unb64(text["b64"].as_str()?)));
        let (Some(bytes), true) = (bytes, safe(name)) else { continue };
        let file = dir.join(name);
        std::fs::create_dir_all(file.parent().unwrap_or(&dir)).map_err(|e| e.to_string())?;
        crate::util::write_atomic(&file, &bytes).map_err(|e| e.to_string())?;
    }
    let satex = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("satex");
    // The page's settings: `--set KEY=VALUE` pairs only. With no project of the user's behind the page
    // (`cargo playground`) they are no more the user's word than a project's satex.yaml.
    let sets: Vec<&str> = (request["sets"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .filter(|set| base.is_some() || page_may_set(set))
        .collect();
    // a project's folder: the gui let this build start because the user trusts it (`Gui::trusted`), but it runs in a copy
    let trust = if base.is_some() { "compile.trust=true" } else { "compile.trust=false" };
    // satex's own build, explained by rules: the page's analysis explains the rest
    let flags: Vec<&str> = ["compile.system=satex", "compile.explain=false"]
        .iter()
        .chain(&sets)
        .chain([&trust])
        .flat_map(|s| ["--set", s])
        .collect();
    // the last build of this lineage seeds this one, as latexmk's directory would
    let lineage = request_key(&json!({ "main": main, "at": request["at"], "sets": sets }));
    seed(root, &dir, &lineage, base, main);
    // A slice is a project of its own: the main file cut down, the local files it needs.
    let work = match request["at"].as_str() {
        Some(at) => {
            let out = run(
                runs,
                stop,
                Command::new(&satex)
                    .args(&flags)
                    .args(["slice", "--at", at, "--out", "slice", "-f", main])
                    .current_dir(&dir),
            )?;
            if !out.status.success() || !dir.join("slice").join(main).is_file() {
                return Err(format!("satex slice --at {at} wrote no {main} ({}): {}", out.status, said(&out)));
            }
            dir.join("slice")
        }
        None => dir.clone(),
    };
    // The whole project builds in its lineage's own directory, where the last build left an engine
    // waiting (`compile.warm`, src/cli/warm.rs); this build's directory gets what it wrote.
    let warm = (cfg!(target_os = "linux") && request["at"].is_null()).then(|| root.join(format!("{WARM}{lineage}")));
    let mut flags = flags;
    if let Some(w) = &warm {
        fill(w, &dir).map_err(|e| format!("{}: {e}", w.display()))?;
        flags.extend(["--set", "compile.warm=true"]);
    }
    let ran = warm.clone().unwrap_or_else(|| work.clone());
    let started = std::time::SystemTime::now();
    let out = run(
        runs,
        stop,
        Command::new(&satex)
            .args(&flags)
            .args(["--format", "json", "--set", "compile.wait=true", "compile", "-f", main])
            .current_dir(&ran),
    )?;
    if let Some(w) = &warm {
        mirror(w, &dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut records: Vec<Value> = serde_json::from_slice(&out.stdout).unwrap_or_default();
    for r in &mut records {
        if let Some(p) = r["path"].as_str() {
            let p = Path::new(p);
            r["path"] = json!(p.strip_prefix(&ran).unwrap_or(p).to_string_lossy().trim_start_matches("./"));
        }
    }
    let wrote = Wrote::of(&work, main);
    let pdf = work.join(wrote.file("pdf"));
    let log = crate::util::read_to_string(work.join(wrote.file("log"))).unwrap_or_default();
    let gave = pdf.is_file() && !no_output(&log);
    let (labels, keys) = if gave {
        // A page with pdf.js draws the pages itself, as they come into view (`pages: false`)
        if request["pages"].as_bool() != Some(false) {
            run(
                runs,
                stop,
                Command::new("pdftocairo")
                    .args(["-png", "-r", &PAGE_DPI.to_string()])
                    .arg(&pdf)
                    .arg(work.join("page"))
                    .current_dir(&work),
            )?;
        }
        // the words, the links and the page labels are three reads of one PDF: run them side by side
        let (words, links, labels) = std::thread::scope(|scope| {
            let words = scope.spawn(|| {
                let mut r = Vec::new();
                let out = run(
                    &mut r,
                    stop,
                    Command::new("pdftotext").arg("-bbox").arg(&pdf).arg(work.join("words.html")).current_dir(&work),
                );
                (r, out)
            });
            // without qpdf the pages only lack their links. It exits 3 on mere warnings
            let links = scope.spawn(|| {
                let mut r = Vec::new();
                let _ = run(
                    &mut r,
                    stop,
                    Command::new("qpdf")
                        .args(["--json=2", "--json-key=pages", "--json-key=qpdf"])
                        .arg(&pdf)
                        .arg(work.join("links.json"))
                        .current_dir(&work),
                );
                r
            });
            let labels = scope.spawn(|| pagelabels(&pdf));
            let keys = scope.spawn(|| pagekeys(&pdf));
            (words.join(), links.join(), (labels.join(), keys.join()))
        });
        let (mut r, out) = words.map_err(|_| "pdftotext panicked".to_string())?;
        runs.append(&mut r);
        out?;
        runs.extend(links.unwrap_or_default());
        (labels.0.unwrap_or_else(|_| json!([])), labels.1.unwrap_or_default())
    } else {
        (json!([]), Vec::new())
    };
    let mut pages: Vec<String> = std::fs::read_dir(&work)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with("page-") && n.ends_with(".png"))
        .collect();
    // `page-2` before `page-10`: pdftocairo pads to the widest number, so length first.
    pages.sort_by_key(|n| (n.len(), n.clone()));
    let base = work.strip_prefix(root).unwrap_or(&work).to_string_lossy().into_owned();
    // What the build wrote beside the sources: the page shows each, the logs (BibTeX's too) as text.
    let sent: std::collections::HashSet<&str> = request["files"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(n, _)| n.as_str())
        .chain(copied.iter().map(|(_, n)| n.as_str()))
        .collect();
    let mut outputs = Vec::new();
    let mut logs = serde_json::Map::new();
    for entry in walkdir(&work) {
        let Ok(name) = entry.strip_prefix(&work).map(|n| n.to_string_lossy().into_owned()) else { continue };
        if ours(&name) || sent.contains(name.as_str()) || name.starts_with("slice/") {
            continue;
        }
        if [".log", ".blg", ".ilg"].iter().any(|e| name.ends_with(e)) {
            logs.insert(
                name.clone(),
                json!(String::from_utf8_lossy(&crate::util::read_whole(&entry).unwrap_or_default())),
            );
        }
        outputs.push(json!({ "name": name, "size": entry.metadata().map(|m| m.len()).unwrap_or(0) }));
    }
    let error = no_pdf_why(gave, &records, &out);
    let answer = json!({
        "error": error,
        "ahead": passes_ahead(&ran.join(&wrote.rest).join(crate::cli::compile::KEEP).join(format!("{}.stats", wrote.job)), started),
        "key": key,
        "base": format!("{base}/"),
        "pdf": gave.then(|| wrote.file("pdf")),
        // the folder's PDF of an earlier build: shown as that when the page has no pages of its own
        "older": (!gave && request["at"].is_null() && pdf.is_file()).then(|| wrote.file("pdf")),
        "synctex": Some(wrote.file("synctex.gz")).filter(|f| gave && work.join(f).is_file()),
        "pages": pages,
        "pagelabels": labels,
        "pagekeys": keys,
        "words": work.join("words.html").is_file().then_some("words.html"),
        "links": work.join("links.json").is_file().then_some("links.json"),
        "dpi": PAGE_DPI,
        "records": records,
        "log": log,
        "stderr": String::from_utf8_lossy(&out.stderr),
        "commands": runs,
        "outputs": outputs,
        "logs": logs,
    });
    crate::util::write_atomic(&dir.join("answer.json"), answer.to_string().as_bytes()).map_err(|e| e.to_string())?;
    Ok(answer)
}

/// Whether a page without a user's project may give `--set set`: what a project's satex.yaml may, so
/// neither the build system, the trust, a program nor a path. A profile block holds any of them.
fn page_may_set(set: &str) -> bool {
    set.split_once('=').is_some_and(|(key, _)| {
        let key = key.trim();
        !key.starts_with("profiles") && !crate::project::config::user_key(key)
    })
}

/// How long the build that began at `started` ran passes before its last one, in ms: the next edit of
/// a text needs the last alone.
fn passes_ahead(stats: &Path, started: std::time::SystemTime) -> u64 {
    if stats.metadata().and_then(|m| m.modified()).is_ok_and(|at| at < started) {
        return 0;
    }
    let all = crate::cli::board::Stats::load(stats);
    all.iter().rev().skip(1).map(|s| s.millis).sum()
}

/// Whether TeX's log says the run wrote no PDF (a fatal error, tex.web § 93 as pdfTeX ends it, or no page,
/// § 642). The folder may still hold one, of the build this one started from: those are not its pages.
fn no_output(log: &str) -> bool {
    log.lines().any(|l| {
        l.starts_with("No pages of output.") || l.ends_with("==> Fatal error occurred, no output PDF file produced!")
    })
}

/// Why a build has no PDF when no record says (a TeX error does): how `satex compile` ended.
/// A signal leaves no exit status, so the page had only "exit undefined" to show.
fn no_pdf_why(pdf: bool, records: &[Value], out: &std::process::Output) -> Option<String> {
    if pdf || records.iter().any(|r| r["severity"] == "error") {
        return None;
    }
    let last = said(out).lines().next_back().unwrap_or_default().to_string();
    Some(match out.status.success() {
        true => format!("the build wrote no PDF: {last}"),
        false => format!("satex compile ended with {}: {last}", out.status),
    })
}

/// Where a build writes, from the project's root: beside the main file, or where the
/// build files say (`$out_dir = 'build'` in a latexmkrc).
struct Wrote {
    job: String,
    pdf: PathBuf,
    rest: PathBuf,
}

impl Wrote {
    fn of(project: &Path, main: &str) -> Wrote {
        let main = Path::new(main);
        let dir = main.parent().unwrap_or(Path::new(""));
        let files = crate::project::build_files::Project::discover(&project.join(dir));
        let at = |out: Option<String>| out.map_or(dir.to_path_buf(), |out| dir.join(out));
        Wrote {
            job: main.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
            pdf: at(files.pdf_dir()),
            rest: at(files.output_dir().map(|(d, _)| d)),
        }
    }

    /// The file of the job with `extension`: latexmk keeps SyncTeX's beside the PDF.
    fn file(&self, extension: &str) -> PathBuf {
        let dir = if matches!(extension, "pdf" | "synctex.gz") { &self.pdf } else { &self.rest };
        dir.join(format!("{}.{extension}", self.job))
    }
}

/// Where a lineage's builds run, beside the builds: `w-` and the lineage.
const WARM: &str = "w-";

/// The lineage directory `w` made for `dir`'s project: its files and build state.
/// A waiting engine there is stopped unless it waits in its open (src/cli/warm.rs `settle`).
/// Files go in by rename, so the pipe in the main file's place is replaced, never fed.
/// A file gone from `dir` goes from `w`, so the build sees what a fresh one would.
#[cfg(target_os = "linux")]
fn fill(w: &Path, dir: &Path) -> std::io::Result<()> {
    let keep = w.join(crate::cli::compile::KEEP);
    std::fs::create_dir_all(&keep)?;
    crate::cli::warm::settle(&keep, w);
    let file = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file());
    let state = |name: &Path| name.components().next().is_some_and(|c| c.as_os_str() == crate::cli::compile::KEEP);
    for old in walkdir(w) {
        let Ok(name) = old.strip_prefix(w) else { continue };
        if !state(name) && file(&old) && !file(&dir.join(name)) {
            std::fs::remove_file(&old)?;
        }
    }
    for from in walkdir(dir) {
        let Ok(name) = from.strip_prefix(dir) else { continue };
        // the build state of a first build of the lineage, from the build it was seeded by
        if (state(name) && w.join(name).exists()) || !file(&from) {
            continue;
        }
        let to = w.join(name);
        std::fs::create_dir_all(to.parent().unwrap_or(w))?;
        crate::cli::warm::put(&to, &crate::util::read_whole(&from)?)?;
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn fill(_: &Path, _: &Path) -> std::io::Result<()> {
    Ok(())
}

/// What the build in `w` wrote into `dir`: its plain files, no build state, no pipe.
fn mirror(w: &Path, dir: &Path) -> std::io::Result<()> {
    for from in walkdir(w) {
        let Ok(name) = from.strip_prefix(w) else { continue };
        let state = name.components().next().is_some_and(|c| c.as_os_str() == crate::cli::compile::KEEP);
        if state || !std::fs::symlink_metadata(&from).is_ok_and(|m| m.is_file()) || name == Path::new(LINEAGE) {
            continue;
        }
        let to = dir.join(name);
        std::fs::create_dir_all(to.parent().unwrap_or(dir))?;
        crate::util::copy(&from, &to)?;
    }
    Ok(())
}

/// Copies the build files and satex's build state of the newest build of `lineage` into `dir`.
fn seed(root: &Path, dir: &Path, lineage: &str, base: Option<&Path>, main: &str) {
    let mut builds: Vec<PathBuf> =
        std::fs::read_dir(root).into_iter().flatten().filter_map(|e| Some(e.ok()?.path())).collect();
    builds.sort();
    let last = builds
        .into_iter()
        .rev()
        .find(|b| b != dir && crate::util::read_to_string(b.join(LINEAGE)).is_ok_and(|l| l == lineage));
    let _ = crate::util::write_atomic(&dir.join(LINEAGE), lineage.as_bytes());
    // a first build starts from the project's own (its .aux, .bbl, .toc): fewer passes, as latexmk
    // gets from its directory. Not its build state: that names the project's files, not this copy's.
    let Some(last) = last else {
        let Some(base) = base else { return };
        // into the directory this build writes to as well: elsewhere TeX does not look
        let rest = Wrote::of(base, main).rest;
        // an absolute one is the project's own: the build there finds its files already
        if rest.is_absolute() {
            return;
        }
        let to = dir.join(&rest);
        let _ = std::fs::create_dir_all(&to);
        for e in std::fs::read_dir(base.join(&rest)).into_iter().flatten().flatten() {
            let (from, name) = (e.path(), e.file_name());
            let ext = from.extension().and_then(|e| e.to_str()).unwrap_or_default();
            if e.file_type().is_ok_and(|t| t.is_file()) && crate::cli::compile::rests(ext) && !to.join(&name).exists() {
                let _ = crate::util::copy(&from, to.join(&name));
            }
        }
        return;
    };
    for from in walkdir(&last) {
        let Ok(name) = from.strip_prefix(&last) else { continue };
        let ext = name.extension().and_then(|e| e.to_str()).unwrap_or_default();
        let state = name.components().any(|c| c.as_os_str() == crate::cli::compile::KEEP);
        // a lineage directory's waiting engine stays its own
        let engine = name.components().any(|c| c.as_os_str() == "warm");
        let plain = std::fs::symlink_metadata(&from).is_ok_and(|m| m.is_file());
        if !(state || crate::cli::compile::rests(ext)) || engine || !plain || dir.join(name).exists() {
            continue;
        }
        let to = dir.join(name);
        let _ = std::fs::create_dir_all(to.parent().unwrap_or(dir));
        // a format is only read: linked, not copied
        let _ = std::fs::hard_link(&from, &to).or_else(|_| crate::util::copy(&from, &to).map(drop));
    }
}

/// The file naming a build's lineage.
const LINEAGE: &str = "lineage.txt";

/// What a request determines: its main file, slice point and files.
fn request_key(request: &Value) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for part in [&request["main"], &request["at"], &request["files"], &request["sets"], &request["base"]] {
        part.to_string().hash(&mut hasher);
    }
    format!("{:016x}", hasher.finish())
}

/// The answer of a kept build with this key. A failure TeX gave no reason for is built again.
fn kept(root: &Path, key: &str) -> Option<Value> {
    std::fs::read_dir(root).ok()?.find_map(|d| {
        let mut answer: Value =
            serde_json::from_slice(&crate::util::read_whole(d.ok()?.path().join("answer.json")).ok()?).ok()?;
        (answer["key"] == key && answer["error"].is_null()).then(|| {
            answer["cached"] = json!(true);
            answer
        })
    })
}

/// Bytes of base64 text, skipping what is not in the alphabet.
fn unb64(text: &str) -> Vec<u8> {
    let (mut out, mut bits, mut have) = (Vec::new(), 0u32, 0);
    for c in text.bytes() {
        let Some(v) = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".iter().position(|&a| a == c)
        else {
            continue;
        };
        (bits, have) = (bits << 6 | v as u32, have + 6);
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
            bits &= (1 << have) - 1;
        }
    }
    out
}

/// Runs `command`, noted in `runs` as the page shows it: its words, paths
/// inside the build directory relative, exit status and time.
fn run(runs: &mut Vec<Value>, stop: &Stop, command: &mut Command) -> Result<std::process::Output, String> {
    let dir = command.get_current_dir().map(Path::to_path_buf).unwrap_or_default();
    let word = |w: &std::ffi::OsStr| {
        let p = Path::new(w);
        let p = p.strip_prefix(&dir).unwrap_or(p);
        // the native satex beside this server is plain `satex` to the reader
        let w = if p.file_name() == Some("satex".as_ref()) { "satex".into() } else { p.to_string_lossy() };
        if w.contains([' ', '\\']) { format!("'{w}'") } else { w.into_owned() }
    };
    let line: Vec<String> = std::iter::once(command.get_program()).chain(command.get_args()).map(word).collect();
    let start = std::time::Instant::now();
    let out = output_unless(command, || stop.why());
    runs.push(json!({
        "command": line.join(" "),
        "status": out.as_ref().ok().and_then(|o| o.status.code()),
        "ms": start.elapsed().as_millis() as u64,
        "error": out.as_ref().err().map(ToString::to_string),
    }));
    out.map_err(|e| match e.kind() {
        std::io::ErrorKind::Interrupted => e.to_string(),
        _ => format!("cannot run {}: {e}", command.get_program().to_string_lossy()),
    })
}

/// When a build stops before its end: another root was requested, the asking page is gone
/// (reload, newer build, closed tab), or it ran past `compile.timeout`.
/// No build outlives who waits for it. The connection is only asked, never waited on ([`gone`]).
struct Stop<'a> {
    since: u64,
    asker: &'a std::net::TcpStream,
    until: Option<(std::time::Instant, u64)>,
}

impl Stop<'_> {
    fn new<'a>(asker: &'a std::net::TcpStream, body: &[u8]) -> Stop<'a> {
        // the page's setting, else the default (`compile.timeout` in satex.yaml); 0: no limit
        let set = serde_json::from_slice::<Value>(body).ok().and_then(|r| {
            let sets = r["sets"].as_array()?.iter().filter_map(Value::as_str);
            sets.filter_map(|s| s.strip_prefix("compile.timeout=")).next_back()?.parse::<u64>().ok()
        });
        let secs = set.unwrap_or(u64::from(crate::project::config::CompileConfig::default().timeout));
        let until = (secs > 0).then(|| (std::time::Instant::now() + std::time::Duration::from_secs(secs), secs));
        let _ = asker.set_nonblocking(true);
        Stop { since: SUPERSEDED.load(Relaxed), asker, until }
    }

    fn why(&self) -> Option<String> {
        if SUPERSEDED.load(Relaxed) != self.since {
            return Some("superseded by a newer request".into());
        }
        if gone(self.asker) {
            return Some("stopped: the page that asked for this build no longer waits for it".into());
        }
        let (at, secs) = self.until?;
        (std::time::Instant::now() > at)
            .then(|| format!("stopped after {secs} s: the build ran longer than `compile.timeout` allows"))
    }
}

/// Whether the other end of `stream` closed it. A request is whole before its build starts,
/// so a read that would not wait means the end.
fn gone(stream: &std::net::TcpStream) -> bool {
    match stream.peek(&mut [0]) {
        Ok(read) => read == 0,
        Err(e) => e.kind() != std::io::ErrorKind::WouldBlock,
    }
}

/// What a run printed, stderr then stdout, for an error message.
fn said(out: &std::process::Output) -> String {
    let text = [&out.stderr, &out.stdout].map(|b| String::from_utf8_lossy(b).trim().to_string());
    let text = text.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
    if text.is_empty() { "it printed nothing".into() } else { text }
}

/// A relative path that stays inside the build directory.
fn safe(name: &str) -> bool {
    let path = Path::new(name);
    !name.is_empty() && path.components().all(|c| matches!(c, std::path::Component::Normal(_)))
}

/// The page's own files beside a build: its page images, words, links and answer.
fn ours(name: &str) -> bool {
    name.starts_with("page-") && name.ends_with(".png")
        || ["words.html", "links.json", "answer.json", LINEAGE].contains(&name)
        || name.starts_with(crate::cli::compile::KEEP)
}

/// The build in `dir` as a zip. Stored, not deflated: the PDF and `.synctex.gz` are compressed already.
/// The page's own files and a slice's directory are left out.
fn zip(dir: &Path) -> std::io::Result<Vec<u8>> {
    let crc = |bytes: &[u8]| {
        !bytes
            .iter()
            .fold(!0u32, |c, &b| (0..8).fold(c ^ u32::from(b), |c, _| c >> 1 ^ (0xEDB8_8320 & (c & 1).wrapping_neg())))
    };
    let (mut out, mut central, mut count) = (Vec::new(), Vec::new(), 0u16);
    for path in walkdir(dir) {
        let Ok(name) = path.strip_prefix(dir).map(|n| n.to_string_lossy().replace('\\', "/")) else { continue };
        if ours(&name) || name.starts_with("slice/") {
            continue;
        }
        let bytes = crate::util::read_whole(&path)?;
        let (sum, size, at) = (crc(&bytes), bytes.len() as u32, out.len() as u32);
        // version 2.0, no flags, stored, no time; the sizes, the name
        let common = |head: &mut Vec<u8>| {
            for v in [20u16, 0, 0, 0, 0x21] {
                head.extend(v.to_le_bytes());
            }
            for v in [sum, size, size] {
                head.extend(v.to_le_bytes());
            }
            head.extend((name.len() as u16).to_le_bytes());
            head.extend(0u16.to_le_bytes());
        };
        out.extend(0x0403_4b50u32.to_le_bytes());
        common(&mut out);
        out.extend(name.as_bytes());
        out.extend(&bytes);
        central.extend(0x0201_4b50u32.to_le_bytes());
        central.extend(20u16.to_le_bytes());
        common(&mut central);
        // no comment, disk 0, no attributes; where its header stands
        central.extend([0u8; 10]);
        central.extend(at.to_le_bytes());
        central.extend(name.as_bytes());
        count += 1;
    }
    let (start, len) = (out.len() as u32, central.len() as u32);
    out.extend(central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    for v in [0u16, 0, count, count] {
        out.extend(v.to_le_bytes());
    }
    out.extend(len.to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    Ok(out)
}

/// The project's files in `dir`, hidden and ignored ones (`.gitignore`) left out.
pub fn project(dir: &Path) -> Vec<(PathBuf, String)> {
    ignore::WalkBuilder::new(dir)
        .build()
        .flatten()
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .filter_map(|e| {
            let name = e.path().strip_prefix(dir).ok()?.to_str()?.replace('\\', "/");
            Some((e.path().to_path_buf(), name))
        })
        .collect()
}

/// What a build in `dir` may read: its sources ([`project`]) and the files TeX reads
/// although ignored (a generated style, a figure a global ignore names). No hidden folder
/// (`.git`, satex's build state) and no ignored build file (`.aux`, `.log`): the build writes those.
pub fn inputs(dir: &Path) -> Vec<(PathBuf, String)> {
    let mut all = project(dir);
    let known: std::collections::HashSet<PathBuf> = all.iter().map(|(p, _)| p.clone()).collect();
    let output = |p: &Path| {
        let name = p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
        let ext = p.extension().map(|e| e.to_string_lossy()).unwrap_or_default();
        crate::cli::compile::rests(&ext)
            || matches!(&*ext, "log" | "fls" | "fdb_latexmk" | "synctex" | "blg" | "bcf" | "ilg" | "glg" | "xdv")
            || name.ends_with(".synctex.gz")
            || name.ends_with(".run.xml")
            // an engine's file in the making (`job.synctex(busy)`), renamed when its pass ends
            || name.ends_with("(busy)")
    };
    // another build's output directory (the latexmkrc's, or one satex's own build keeps state in):
    // what it holds the build writes itself, and a build running there renames files under the copy
    let out = crate::project::build_files::Project::discover(dir).output_dir().map(|(d, _)| dir.join(d));
    let hidden_dir = move |e: &ignore::DirEntry| {
        e.depth() > 0
            && e.file_type().is_some_and(|t| t.is_dir())
            && (e.file_name().to_string_lossy().starts_with('.')
                || out.as_deref() == Some(e.path())
                || e.path().join(crate::cli::compile::KEEP).is_dir())
    };
    let more =
        ignore::WalkBuilder::new(dir).standard_filters(false).filter_entry(move |e| !hidden_dir(e)).build().flatten();
    for e in
        more.filter(|e| e.file_type().is_some_and(|t| t.is_file()) && !known.contains(e.path()) && !output(e.path()))
    {
        let Some(name) = e.path().strip_prefix(dir).ok().and_then(|n| n.to_str()).map(|n| n.replace('\\', "/")) else {
            continue;
        };
        all.push((e.path().to_path_buf(), name));
    }
    all
}

/// Every file under `dir`, sorted.
fn walkdir(dir: &Path) -> Vec<PathBuf> {
    let walk = walkdir::WalkDir::new(dir).follow_links(true).into_iter().flatten();
    let mut out: Vec<PathBuf> = walk.filter(|e| !e.file_type().is_dir()).map(walkdir::DirEntry::into_path).collect();
    out.sort();
    out
}

/// Drops all but the newest [`KEEP`] builds.
fn prune(root: &Path) {
    // builds are named by their time; a lineage's directory (`WARM`) and the warm-up's stay
    let build =
        |p: &PathBuf| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
    let mut builds: Vec<PathBuf> =
        std::fs::read_dir(root).into_iter().flatten().filter_map(|e| Some(e.ok()?.path())).filter(build).collect();
    builds.sort();
    for old in builds.iter().rev().skip(KEEP - 1) {
        let _ = std::fs::remove_dir_all(old);
    }
}

/// A page's key: a hash of everything a renderer draws it from, its dictionary and every
/// object it reaches, not its `/Parent`, but the attributes inherited from the page tree
/// (ISO 32000-1 § 7.7.3.4). Equal keys draw alike, so images survive builds.
/// A font's new subset only redraws. Empty where qpdf cannot read the PDF.
pub fn pagekeys(pdf: &Path) -> Vec<String> {
    let out = Command::new("qpdf")
        .args(["--json=2", "--json-key=qpdf", "--json-key=pages", "--json-stream-data=inline"])
        .arg(pdf)
        .arg("-")
        .output();
    out.ok().and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok()).map_or(Vec::new(), |json| keys_of(&json))
}

/// The page keys of qpdf's JSON. Each object is read once, however many pages reach it:
/// re-reading a book's fonts per page took a minute.
fn keys_of(json: &Value) -> Vec<String> {
    use std::collections::{HashMap, HashSet, hash_map::DefaultHasher};
    use std::hash::{Hash, Hasher};
    /// `N G R`: an indirect object's reference, as qpdf's JSON writes it.
    fn reference(v: &Value) -> Option<&str> {
        let s = v.as_str()?.strip_suffix(" R")?;
        s.split(' ').all(|n| n.parse::<u64>().is_ok()).then_some(v.as_str()?)
    }
    /// Hashes `v` itself and collects the objects it names.
    fn read<'a>(v: &'a Value, refs: &mut Vec<&'a str>, h: &mut DefaultHasher) {
        match v {
            Value::Object(map) => map.iter().filter(|(k, _)| *k != "/Parent").for_each(|(k, v)| {
                k.hash(h);
                read(v, refs, h);
            }),
            Value::Array(items) => {
                items.len().hash(h);
                items.iter().for_each(|v| read(v, refs, h));
            }
            Value::String(s) => {
                s.hash(h);
                refs.extend(reference(v));
            }
            other => other.to_string().hash(h),
        }
    }
    let objects = &json["qpdf"][1];
    let object = |r: &str| &objects[format!("obj:{r}")];
    let is_page = |r: &str| object(r)["value"]["/Type"] == "/Page";
    let mut known: HashMap<&str, (u64, Vec<&str>)> = HashMap::new();
    let pages = json["pages"].as_array().into_iter().flatten();
    pages
        .map(|page| {
            let (mut h, mut todo) = (DefaultHasher::new(), Vec::new());
            let own = reference(&page["object"]);
            todo.extend(own);
            // what the page inherits: the nearest ancestor's, as a reader takes it
            for key in ["/Resources", "/MediaBox", "/CropBox", "/Rotate"] {
                let mut node = own.map(|r| &object(r)["value"]);
                while let Some(n) = node.filter(|n| n.get(key).is_none()) {
                    node = n.get("/Parent").and_then(reference).map(|r| &object(r)["value"]);
                }
                key.hash(&mut h);
                read(node.and_then(|n| n.get(key)).unwrap_or(&Value::Null), &mut todo, &mut h);
            }
            let mut seen = HashSet::new();
            while let Some(r) = todo.pop() {
                // a link's target page is not drawn here
                if !seen.insert(r) || own != Some(r) && is_page(r) {
                    continue;
                }
                let (hash, refs) = known.entry(r).or_insert_with(|| {
                    let (mut h, mut refs) = (DefaultHasher::new(), Vec::new());
                    read(object(r), &mut refs, &mut h);
                    (h.finish(), refs)
                });
                (r, *hash).hash(&mut h);
                todo.extend(refs.iter());
            }
            format!("{:016x}", h.finish())
        })
        .collect()
}

/// The PDF's page labels (beamer gives a frame's overlay steps one range, so one label).
fn pagelabels(pdf: &Path) -> Value {
    Command::new("qpdf")
        .args(["--json=2", "--json-key=pagelabels"])
        .arg(pdf)
        .output()
        .ok()
        .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
        .map_or(json!([]), |v| v["pagelabels"].clone())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn a_page_sets_no_build_system_and_no_trust() {
        use super::page_may_set;
        assert!(page_may_set("engine=pdftex"));
        for set in [
            "compile.system=make",
            " compile.trust =true",
            "compile={system: make}",
            "compile.viewer=x",
            "profiles.document.compile.system=make",
            "profiles={}",
            "engine",
        ] {
            assert!(!page_may_set(set), "{set}");
        }
    }

    /// The page takes the passes before the last off a build's time, and none of a build that ran no pass.
    #[test]
    fn the_last_pass_is_what_the_next_edit_costs() {
        let dir = std::env::temp_dir().join(format!("satex-passes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (at, now) = (dir.join("a.stats"), std::time::SystemTime::now());
        let pass = |millis| crate::cli::board::Stats { millis, ..Default::default() };
        crate::cli::board::Stats::store(&at, &[pass(300), pass(200), pass(100)]);
        assert_eq!(passes_ahead(&at, now - std::time::Duration::from_secs(9)), 500);
        assert_eq!(passes_ahead(&at, now + std::time::Duration::from_secs(9)), 0);
        assert_eq!(passes_ahead(&dir.join("none"), now), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two servers of one site root warm in the same folder.
    #[test]
    fn a_second_server_leaves_the_warm_up_to_the_first() {
        let root = std::env::temp_dir().join(format!("satex-warm-{}", std::process::id()));
        std::fs::create_dir_all(root.join("warm")).unwrap();
        std::fs::write(root.join("warm/a.tex"), "x").unwrap();
        let first = crate::cli::cache::background::try_lock(&root.join("warm.lock")).unwrap();
        assert!(first.is_some());
        warm(&root, &root.join("none"));
        assert!(!WARMING.load(Relaxed), "it says it is ready at once");
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(root.join("warm/a.tex").exists(), "the first one's folder is untouched");
        drop(first);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A page's key follows what it draws: its text, fonts and inherited size, never a linked page.
    /// Reading all fonts per page took a minute for 448 pages. The time bound is far above one read
    /// of each object and far below one per page.
    #[test]
    fn page_keys_read_each_object_once() {
        let font = "QUJD".repeat(50_000);
        let pdf = |text: &str, font: &str, size: u32, pages: usize| {
            let mut objects = serde_json::Map::new();
            objects.insert("obj:1 0 R".into(), json!({ "value": { "/Type": "/Pages", "/MediaBox": [0, 0, size, 9] } }));
            objects.insert("obj:2 0 R".into(), json!({ "stream": { "data": font } }));
            for i in 0..pages {
                let next = format!("{} 0 R", 10 + 2 * ((i + 1) % pages));
                let body = if i == 1 { text.to_string() } else { format!("page {i}") };
                let page = json!({ "/Type": "/Page", "/Parent": "1 0 R", "/Contents": format!("{} 0 R", 11 + 2 * i),
                    "/Resources": { "/Font": "2 0 R" }, "/Annots": [{ "/Dest": [next, "/Fit"] }] });
                objects.insert(format!("obj:{} 0 R", 10 + 2 * i), json!({ "value": page }));
                objects.insert(format!("obj:{} 0 R", 11 + 2 * i), json!({ "stream": { "data": body } }));
            }
            let pages: Vec<Value> = (0..pages).map(|i| json!({ "object": format!("{} 0 R", 10 + 2 * i) })).collect();
            json!({ "pages": pages, "qpdf": [{}, objects] })
        };
        let old = keys_of(&pdf("a", &font, 9, 3));
        assert_eq!(old, keys_of(&pdf("a", &font, 9, 3)));
        assert_eq!(old.iter().collect::<std::collections::HashSet<_>>().len(), old.len());
        let changed = |new: Vec<String>| old.iter().zip(&new).map(|(a, b)| a != b).collect::<Vec<_>>();
        assert_eq!(changed(keys_of(&pdf("b", &font, 9, 3))), [false, true, false]);
        assert_eq!(changed(keys_of(&pdf("a", "QUJE", 9, 3))), [true; 3]);
        assert_eq!(changed(keys_of(&pdf("a", &font, 8, 3))), [true; 3]);
        let book = pdf("a", &font, 9, 2000);
        let started = std::time::Instant::now();
        assert_eq!(keys_of(&book).len(), 2000);
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
    }

    /// A `satex compile` killed by a signal has no exit code, so the answer names the signal
    /// and the page never prints "exit undefined". A TeX error already explains a failed build.
    #[cfg(unix)]
    /// `$out_dir = 'build'` in a latexmkrc: the PDF and its log are read there, a first build
    /// starts from the project's own `.aux` there, and a PDF of that name beside the main file
    /// is not taken for the build's. Pins "the build wrote no PDF" after a build that wrote one.
    #[test]
    fn the_build_is_read_where_the_latexmkrc_puts_it() {
        let dir = std::env::temp_dir().join(format!("satex-out-dir-{}", std::process::id()));
        let (base, work) = (dir.join("base"), dir.join("work"));
        for d in [&base.join("build"), &work] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(base.join(".latexmkrc"), "$out_dir = 'build'").unwrap();
        std::fs::write(base.join("build/main.aux"), "\\relax").unwrap();
        let wrote = super::Wrote::of(&base, "main.tex");
        assert_eq!(wrote.file("pdf"), std::path::Path::new("build/main.pdf"));
        assert_eq!(wrote.file("log"), std::path::Path::new("build/main.log"));
        super::seed(&dir, &work, "l", Some(&base), "main.tex");
        assert!(work.join("build/main.aux").is_file(), "the first build starts from the project's .aux");
        // not prose: a latexmkrc
        std::fs::write(base.join(".latexmkrc"), "$out_dir = 'out';\n$aux_dir = 'aux';\n").unwrap();
        let wrote = super::Wrote::of(&base, "sub/main.tex");
        assert_eq!(wrote.file("log").file_name().unwrap(), "main.log");
        let wrote = super::Wrote::of(&base, "main.tex");
        assert_eq!(wrote.file("synctex.gz"), std::path::Path::new("out/main.synctex.gz"));
        assert_eq!(wrote.file("log"), std::path::Path::new("aux/main.log"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Compile after such a failure builds again. Pins the stored "wrote no PDF" of an older
    /// satex shown as the answer of the one that had it fixed.
    #[test]
    fn a_failure_tex_did_not_explain_is_not_kept() {
        let dir = std::env::temp_dir().join(format!("satex-gui-kept-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("1")).unwrap();
        for (error, kept) in [(serde_json::json!("the build wrote no PDF"), false), (serde_json::Value::Null, true)] {
            let answer = serde_json::json!({ "key": "k", "error": error });
            std::fs::write(dir.join("1/answer.json"), answer.to_string()).unwrap();
            assert_eq!(super::kept(&dir, "k").is_some(), kept);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A build starts from the last one's files, its PDF included, and TeX leaves that in place when it dies:
    /// the page showed the old pages as the failed build's. A log without TeX's word (ConTeXt) is no proof.
    #[test]
    fn a_log_that_says_no_output_disowns_the_folders_pdf() {
        let fatal = "! Emergency stop.\nl.3 \\input{gone}\n!  ==> Fatal error occurred, no output PDF file produced!\n";
        for (log, none) in [
            (fatal, true),
            ("(./a.aux) )\nNo pages of output.\n", true),
            ("! Undefined control sequence.\nOutput written on a.pdf (1 page, 9 bytes).\n", false),
            ("mkiv lua stats  > runtime: 0.4 seconds\n", false),
            ("", false),
        ] {
            assert_eq!(super::no_output(log), none, "{log}");
        }
    }

    #[test]
    fn a_build_without_pdf_says_how_it_ended() {
        use std::os::unix::process::ExitStatusExt;
        let out = |code| std::process::Output {
            status: std::process::ExitStatus::from_raw(code),
            stdout: vec![],
            stderr: b"first\nlast words".to_vec(),
        };
        let killed = super::no_pdf_why(false, &[], &out(9)).expect("an error");
        assert!(killed.contains("signal: 9") && killed.ends_with("last words"), "{killed}");
        assert!(super::no_pdf_why(false, &[], &out(0)).unwrap().starts_with("the build wrote no PDF"));
        assert_eq!(super::no_pdf_why(true, &[], &out(9)), None);
        let tex = [serde_json::json!({ "severity": "error" })];
        assert_eq!(super::no_pdf_why(false, &tex, &out(256)), None);
    }

    use super::*;

    /// Whether process `pid` still runs (a zombie has ended).
    fn runs(pid: &str) -> bool {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        stat.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().next()).is_some_and(|s| s != "Z")
    }

    /// A build is a process tree (`satex compile`, latexmk, the engine). Ending only the root
    /// left engines running without a parent, dozens a day. A stopped build leaves no process.
    #[test]
    fn a_stopped_build_leaves_no_process() {
        let dir = std::env::temp_dir().join(format!("satex-stop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let started = std::time::Instant::now();
        // a child that starts a grandchild, as a build tool starts the engine; both would run a minute
        let mut build = Command::new("sh");
        build.args(["-c", "sh -c 'echo $$ > inner; exec sleep 60' & echo $$ > outer; wait"]).current_dir(&dir); // not prose
        let both = || dir.join("inner").metadata().is_ok_and(|m| m.len() > 0) && dir.join("outer").is_file();
        let out = output_unless(&mut build, || both().then(|| "stopped".to_string()));
        assert_eq!(out.unwrap_err().to_string(), "stopped");
        assert!(started.elapsed() < std::time::Duration::from_secs(30), "the stop waited for the build's end");
        for name in ["inner", "outer"] {
            let pid = crate::util::read_to_string(dir.join(name)).unwrap();
            let gone = || !runs(pid.trim());
            let waited = (0..200).any(|_| {
                gone() || {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    false
                }
            });
            assert!(waited, "the {name} process {pid} outlived the stopped build");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A build whose page reloaded or closed has nobody to answer. It must stop, or it holds
    /// the next page's first build behind it.
    #[test]
    fn a_build_stops_once_its_page_is_gone() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let page = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (asker, _) = listener.accept().unwrap();
        let stop = Stop::new(&asker, br#"{"sets": ["engine=pdftex", "compile.timeout=0"]}"#);
        assert_eq!(stop.why(), None, "an open page waits for its build");
        assert!(stop.until.is_none(), "compile.timeout=0 is no limit");
        drop(page);
        let waited = (0..200).any(|_| {
            stop.why().is_some() || {
                std::thread::sleep(std::time::Duration::from_millis(10));
                false
            }
        });
        assert!(waited, "the closed connection did not stop the build");
        assert!(stop.why().unwrap().contains("no longer waits"));
    }

    /// The words, links and page labels of a PDF are read side by side, each asking whether the
    /// page still waits. Pins: one reader's question made the connection wait while another
    /// looked at it, which then held every later build behind it.
    #[test]
    fn asking_for_the_page_side_by_side_never_waits() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let page = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (asker, _) = listener.accept().unwrap();
        let (done, ended) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let stop = std::sync::Arc::new(Stop::new(&asker, b"{}"));
            for _ in 0..4 {
                let (stop, done) = (stop.clone(), done.clone());
                scope.spawn(move || {
                    let waits = (0..20_000).all(|_| stop.why().is_none());
                    let _ = done.send(waits);
                });
            }
            let all = (0..4).all(|_| ended.recv_timeout(std::time::Duration::from_secs(20)) == Ok(true));
            // ends a question that waits, so that a failure is one and no hang
            drop(page);
            assert!(all, "a question waited for the page");
        });
    }

    /// A build that never ends (an engine waiting for input) held the one-build lock for good.
    /// `compile.timeout` ends it, and the answer says so.
    #[test]
    fn a_build_stops_at_its_time_limit() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let _page = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (asker, _) = listener.accept().unwrap();
        let limit = Stop::new(&asker, br#"{"sets": ["compile.timeout=1"]}"#);
        let default = u64::from(crate::project::config::CompileConfig::default().timeout);
        assert_eq!(Stop::new(&asker, b"{}").until.map(|(_, secs)| secs), Some(default));
        let out = output_unless(Command::new("sleep").arg("60"), || limit.why());
        assert!(out.unwrap_err().to_string().contains("compile.timeout"));
    }
}
