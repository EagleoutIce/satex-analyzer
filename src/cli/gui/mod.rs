//! `satex gui [DIR]`: the browser playground on this machine. It serves the
//! site's pages on 127.0.0.1 and works on the project in `DIR` (a file
//! names the root document, its folder the project): its files
//! are the playground's files, edits are saved to them, the language server
//! is the native `satex lsp --lines` (so it reads this machine's TeX
//! installation), and Compile runs the local TeX.
//!
//! The page's worker (`doc/site/worker.js`) talks to it instead of the wasm:
//!
//! - `GET /__satex/local`: the project, `{dir, name, root, files: [[name, size]]}`. The root is
//!   the file given, else the document discovery starts from (`root_document`).
//! - `GET|PUT|DELETE /__satex/file?path=P`: a file. Reads reach the project
//!   and the files kpathsea finds, writes the project only.
//! - `POST /__satex/root`: `{root}`, the project's root from now on, kept in its `satex.yaml`
//!   (`project.root`). The answer is that file's new text.
//! - `POST /__satex/run`: `{args, cwd}`, one `satex` run, `{lines, status, ms}`.
//! - `POST /__satex/lsp?s=S`: one message to session `S`'s server. The
//!   answer streams its status lines and the findings of each run that ended, then the replies (`batch.rs`).
//! - `POST /__satex/lsp/reset?s=S`: `{args, cwd}`, the next server's.
//! - `POST /__satex/lsp/cancel?s=S`: stops the run under way.
//! - `GET /__satex/session?s=S`: held open by the worker; its end ends `S`.
//!
//! Only this user's browser drives it: the server binds 127.0.0.1, accepts
//! only its own `Host` and `Origin` ([`http::accept`]), and wants the random token it
//! printed, as a `SameSite=Strict` cookie that the first page load sets.
//!
//! A build runs what the project says (a `latexmkrc` is a Perl program), so a folder's first
//! build needs the user's click: [`Gui::trusted`].

pub mod compile;
pub mod http;

use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::net::TcpStream;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

/// The cookie that carries the token.
const COOKIE: &str = "satex-gui";

pub struct Gui {
    /// The project, canonical.
    pub dir: PathBuf,
    /// The root document, when `satex gui` was given a file.
    root: Mutex<Option<String>>,
    site: PathBuf,
    /// `doc/site` with `--dev`: the page's sources instead of the built ones.
    src: Option<PathBuf>,
    pub token: String,
    pub port: u16,
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    /// Each file's text as the page last read or saved it: a save over a text changed on disk since is refused.
    seen: Mutex<HashMap<PathBuf, Vec<u8>>>,
    /// Where the language servers' messages go: a log file, or with `-v` the terminal.
    log: Option<PathBuf>,
    /// The document the terminal's status line last named.
    said: Mutex<String>,
    /// `--config`, `--set` and the other config flags `satex gui` was given.
    flags: Vec<String>,
    /// The bytes of the largest request taken (`compile.max_request`).
    max_request: u64,
}

/// A language server for one page: the flags and directory of its next
/// start, the process, its input and its output.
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

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `satex gui`: serves `dir` until stopped, printing the address first.
/// How `satex gui` runs: open a browser, serve `doc/site`, print the
/// servers' messages, and the config flags every satex it starts gets.
pub struct Options {
    pub open: bool,
    pub dev: bool,
    pub verbose: bool,
    pub flags: Vec<String>,
    /// `compile.max_request`, in bytes.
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
        browse(&url);
    }
    gui.serve(listener);
    Ok(())
}

impl Gui {
    /// `verbose`: the language servers' messages go to the terminal, else to a log file.
    pub fn new(dir: &Path, site: Option<&Path>, options: Options, port: u16) -> Result<Arc<Gui>, String> {
        let Options { dev, verbose, flags, max_request, .. } = options;
        let given = dir.canonicalize().map_err(|e| format!("{}: {e}", dir.display()))?;
        // a file names the root document, its folder the project
        let (dir, root) = match given.is_file() {
            true => (
                given.parent().map(Path::to_path_buf).unwrap_or_default(),
                given.file_name().map(|n| n.to_string_lossy().into_owned()),
            ),
            // else the document the command line would start from
            false => {
                let found = crate::plugins::discovery::scan(&given).root_document();
                let root = found.and_then(|p| Some(p.strip_prefix(&given).ok()?.to_string_lossy().replace('\\', "/")));
                (given, root)
            }
        };
        let site = find_site(site)?.canonicalize().map_err(|e| e.to_string())?;
        let src = dev.then(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("doc/site"));
        // beside the builds, which are pruned
        let log = (!verbose).then(|| {
            let cfg = crate::project::config::Config::discover(&dir);
            log_file(
                &cfg.cache.dir.or_else(crate::caches::format::default_cache_dir).unwrap_or_else(std::env::temp_dir),
                port,
            )
        });
        if let Some(log) = &log {
            let _ = std::fs::create_dir_all(log.parent().unwrap_or(&dir)).and_then(|()| std::fs::write(log, ""));
        }
        Ok(Arc::new(Gui {
            dir,
            root: Mutex::new(root),
            site,
            src,
            token: token(),
            port,
            sessions: Mutex::default(),
            seen: Mutex::default(),
            log,
            said: Mutex::default(),
            flags,
            max_request,
        }))
    }

    pub fn serve(self: Arc<Self>, listener: std::net::TcpListener) {
        for stream in listener.incoming().flatten() {
            let gui = self.clone();
            std::thread::spawn(move || {
                let _ = gui.respond(stream);
            });
        }
    }

    fn respond(&self, mut stream: TcpStream) -> std::io::Result<()> {
        let Some(req) = http::accept(&mut stream, self.port, self.max_request)? else { return Ok(()) };
        let cookie = format!("{COOKIE}={}", self.token);
        let has_cookie = req.header("cookie").is_some_and(|c| c.split(';').any(|c| c.trim() == cookie));
        if req.param("token").as_deref() == Some(&self.token) {
            let cookie = format!("Set-Cookie: {cookie}; HttpOnly; SameSite=Strict; Path=/\r\n"); // not prose
            let to = format!("{cookie}{}", http::location("", &req.path));
            return http::status(&mut stream, "303 See Other", &to);
        }
        if !has_cookie {
            return http::status(&mut stream, "403 Forbidden", "");
        }
        let (method, path) = (req.method.as_str(), req.path.as_str());
        let session = || {
            let id = req.param("s").unwrap_or_default();
            lock(&self.sessions).entry(id).or_default().clone()
        };
        let json = |stream: &mut TcpStream, v: Value| {
            http::send(stream, method, "a.json", "no-cache", false, v.to_string().into_bytes())
        };
        match (method, path) {
            ("GET", "/__satex/local") => {
                let listed = compile::project(&self.dir);
                let files: Vec<Value> =
                    listed.iter().map(|(p, n)| json!([n, p.metadata().map(|m| m.len()).unwrap_or(0)])).collect();
                // files the project takes as given (`project.frozen`, another repository): no findings, no fixes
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
                    "GET" => self.readable(&asked).and_then(|p| std::fs::read(&p).ok().inspect(|b| _ = seen(&p, b))),
                    "PUT" => match self.inside(&asked) {
                        // changed on disk since the page read it (another editor): the disk's text wins, and goes back
                        Some(p) => match (std::fs::read(&p).ok(), self.seen_text(&p)) {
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
                            _ => save(&p, &req.body).ok().map(|()| {
                                std::fs::read(&p).ok().map(|b| seen(&p, &b));
                                vec![]
                            }),
                        },
                        None => None,
                    },
                    "DELETE" => self.entry(&asked).and_then(|p| std::fs::remove_file(p).ok()).map(|()| vec![]),
                    _ => None,
                };
                match done {
                    Some(bytes) => http::send(&mut stream, method, "file", "no-cache", false, bytes),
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
            // the library search's index (`satex query library`) of the project's root, made once
            ("GET", "/__satex/library") => match self.library(req.param("file")) {
                Some(bytes) => http::send(&mut stream, method, "a.json", "no-cache", false, bytes.to_vec()),
                None => http::status(&mut stream, "404 Not Found", ""),
            },
            ("GET", "/__satex/session") => {
                stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\n\r\n: ok\n\n",
                )?;
                stream.flush()?;
                // the page never writes again: a read returns once it is gone
                let _ = stream.read(&mut [0; 1]);
                if let Some(s) = lock(&self.sessions).remove(&req.param("s").unwrap_or_default()) {
                    s.stop();
                }
                Ok(())
            }
            _ if path.starts_with("/__satex/compile") => {
                let root = cache();
                let rest = &path["/__satex/compile".len()..];
                if method == "POST" && rest.is_empty() && !self.trusted(&req.body) {
                    return json(&mut stream, json!({ "error": UNTRUSTED }));
                }
                compile::respond(&mut stream, method, rest, &req.body, &root, Some(&self.dir))
            }
            (_, "/play/" | "/play/index.html") => {
                let page = http::page(&self.site, self.src.as_deref(), |m| {
                    m["local"] = json!({ "dir": self.dir, "trusted": self.known() });
                    // this machine's TeX has the packages: none is fetched
                    m["packages"] = json!([]);
                    m["preload"] = json!([]);
                });
                match page {
                    Some(page) => http::send(&mut stream, method, "index.html", "no-cache", false, page),
                    None => http::status(&mut stream, "500 Internal Server Error", ""),
                }
            }
            // the library search from its source (`--dev`): the built site has its own
            (_, "/search/" | "/search/index.html")
                if self.src.as_deref().is_some_and(|s| s.join("search.html").is_file()) =>
            {
                let src = self.src.as_deref().unwrap_or(Path::new(""));
                let page = http::filled(&std::fs::read_to_string(src.join("search.html")).unwrap_or_default());
                http::send(&mut stream, method, "index.html", "no-cache", false, page.into_bytes())
            }
            _ => match self.src.as_deref().and_then(|src| http::source(path, src)) {
                Some((name, body)) => http::send(&mut stream, method, &name, "no-cache", false, body),
                // the packed pages leave the front page and the documentation out
                None if path.ends_with('/') && !self.site.join(format!(".{path}index.html")).exists() => {
                    http::status(&mut stream, "302 Found", &http::location(WEB, path))
                }
                None => http::file(&mut stream, &req, &self.site, |_, body| body),
            },
        }
    }

    /// Whether the user built this folder before.
    fn known(&self) -> bool {
        let known = std::fs::read_to_string(trust_file()).unwrap_or_default();
        known.lines().any(|l| serde_json::from_str::<PathBuf>(l).is_ok_and(|d| d == self.dir))
    }

    /// Whether the build `body` asks for may run: the user clicked for it (`asked`), which is
    /// remembered for the folder, or did so before. A kept build (`cached`) only runs nothing.
    fn trusted(&self, body: &[u8]) -> bool {
        let ask: Value = serde_json::from_slice(body).unwrap_or_default();
        if ask["cached"] == true || self.known() {
            return true;
        }
        if ask["asked"] != true {
            return false;
        }
        let file = trust_file();
        let _ = std::fs::create_dir_all(file.parent().unwrap_or(&self.dir));
        // not written: this build runs, the next page asks again
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
            let _ = writeln!(f, "{}", json!(self.dir));
        }
        true
    }

    /// One message to the session's server, started on demand: its status
    /// lines and replies streamed to the page as they come.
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
                // a page gone still gets the rest read, so the next answer starts at its own line
                alive = alive && stream.write_all(line.as_bytes()).and_then(|()| stream.flush()).is_ok();
                if line.starts_with('[') {
                    return Ok(());
                }
                self.tell(&line);
            }
        }
        // no answer: the server stopped. The next message starts another
        out.take();
        s.stop();
        stream.write_all(b"{\"error\":\"the language server stopped\"}\n")
    }

    /// `root`, a file of the project, its root document from now on: for this page's next load,
    /// and in the project's `satex.yaml` for every other run.
    fn keep_root(&self, root: &str) -> Result<Value, String> {
        if !self.inside(&self.dir.join(root)).is_some_and(|p| p.is_file()) {
            return Err(format!("{root}: no file of the project"));
        }
        let file = self.dir.join(crate::project::config::FILE_NAME);
        let value = serde_yaml_ng::to_string(root).map_err(|e| e.to_string())?;
        crate::project::config::record_scalar(&file, &["project"], "root", value.trim_end())?;
        *lock(&self.root) = Some(root.to_string());
        Ok(
            json!({ "name": crate::project::config::FILE_NAME, "text": std::fs::read_to_string(&file).map_err(|e| e.to_string())? }),
        )
    }

    /// The terminal's status: the document a run reads, once per document.
    fn tell(&self, line: &str) {
        let Ok(status) = serde_json::from_str::<Value>(line) else { return };
        // `analyzing main.tex (preamble)`: the run's own file
        let text = status["params"]["text"].as_str().unwrap_or_default();
        let Some(file) = text.strip_prefix("analyzing ").and_then(|t| t.split(" (").next()) else { return };
        let file = file.to_string();
        let mut said = lock(&self.said);
        if *said != file {
            let _ = writeln!(std::io::stdout(), "satex gui: analyzing {file} …");
            *said = file;
        }
    }

    /// One `satex` run of the page's console: its lines, status and time.
    fn command(&self, ask: &Value) -> Value {
        let started = std::time::Instant::now();
        let mut command = Command::new(std::env::current_exe().unwrap_or_else(|_| "satex".into()));
        command.args(&self.flags).args(strings(&ask["args"])).current_dir(self.cwd(&ask["cwd"]));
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

    /// The library index of `file` (else the root): its run's names and keys, the installation's names, their
    /// documentation. Made by a `satex query library` once per file and process: the installation does not change under it.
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

    /// The page's working directory when inside the project, else the project.
    fn cwd(&self, asked: &Value) -> PathBuf {
        asked
            .as_str()
            .and_then(|p| self.inside(Path::new(p)))
            .filter(|p| p.is_dir())
            .unwrap_or_else(|| self.dir.clone())
    }

    /// `path` resolved, when it lies in the project: symbolic links followed,
    /// `..` refused, a file not there yet allowed.
    pub fn inside(&self, path: &Path) -> Option<PathBuf> {
        if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
            return None;
        }
        let mut rest = Vec::new();
        let mut at = path;
        let real = loop {
            if let Ok(real) = at.canonicalize() {
                break real;
            }
            // a dangling link: writing would replace the link, not reach its target
            if at.symlink_metadata().is_ok() {
                return None;
            }
            rest.push(at.file_name()?);
            at = at.parent()?;
        };
        let real = rest.iter().rev().fold(real, |p, n| p.join(n));
        real.starts_with(&self.dir).then_some(real)
    }

    /// `path` itself, its folder resolved, when that lies in the project: deleting a link deletes the link.
    fn entry(&self, path: &Path) -> Option<PathBuf> {
        Some(self.inside(path.parent()?)?.join(path.file_name()?))
    }

    /// `path` resolved, when it lies in the project or is the file kpathsea finds by its name.
    pub fn readable(&self, path: &Path) -> Option<PathBuf> {
        self.inside(path).or_else(|| {
            let real = path.canonicalize().ok()?;
            let found = Command::new("kpsewhich").arg(real.file_name()?).output().ok()?;
            let found = PathBuf::from(String::from_utf8_lossy(&found.stdout).trim()).canonicalize().ok()?;
            (found == real).then_some(real)
        })
    }
}

/// Writes `bytes` to `path` by a rename unless it holds them already (a build tool
/// watching it sees no change), making its directory. The page edits text
/// as UTF-8 with `\n` line ends: a file with `\r\n` keeps them, and a file
/// not in UTF-8, which the page cannot have read faithfully, is left alone.
impl Gui {
    /// The text of `path` the page last read or saved.
    fn seen_text(&self, path: &Path) -> Option<Vec<u8>> {
        lock(&self.seen).get(path).cloned()
    }
}

fn save(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let old = std::fs::read(path).ok();
    let crlf = old.as_deref().is_some_and(|o| o.windows(2).any(|w| w == b"\r\n")) && !bytes.contains(&b'\r');
    let bytes = if crlf { String::from_utf8_lossy(bytes).replace('\n', "\r\n").into_bytes() } else { bytes.to_vec() };
    match old {
        Some(old) if old == bytes => Ok(()),
        Some(old) if std::str::from_utf8(&old).is_err() => Err(std::io::Error::other("not UTF-8: left as it is")),
        _ => {
            // whole or not at all: a build copying the project meanwhile never reads half a file.
            // A link's target is written, with the file's permissions.
            let path = &std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
            let dir = path.parent().unwrap_or(path);
            std::fs::create_dir_all(dir)?;
            let tmp =
                dir.join(format!(".{}.satex-save", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
            std::fs::write(&tmp, bytes)?;
            if let Ok(m) = std::fs::metadata(path) {
                std::fs::set_permissions(&tmp, m.permissions())?;
            }
            std::fs::rename(&tmp, path)
        }
    }
}

/// The web site, which has the pages a packed `satex gui` does not.
const WEB: &str = "https://eagleoutice.github.io/satex-analyzer";

/// How many instances' logs stay: the newest, and every one whose instance still runs.
const KEPT_LOGS: usize = 8;

/// This instance's log: `gui/PORT-PID.log` in the cache directory `cache`, its own file, never
/// another instance's. The logs of instances that ended are pruned down to [`KEPT_LOGS`].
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
                n.split('-')
                    .nth(1)
                    .and_then(|p| p.strip_suffix(".log"))
                    .is_some_and(|p| Path::new("/proc").join(p).exists())
            };
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(".log") && !live(n))
        })
        .collect();
    old.sort();
    let drop = old.len().saturating_sub(KEPT_LOGS - 1);
    old.into_iter().take(drop).for_each(|(_, p)| _ = std::fs::remove_file(p));
    dir.join(format!("{port}-{pid}.log"))
}

/// The server's own directory in the cache: the builds, the log.
fn cache() -> PathBuf {
    crate::project::paths::cache_dir().unwrap_or_else(std::env::temp_dir).join("satex-gui")
}

/// The folders whose builds the user allowed, a JSON string per line. Beside the builds, which are pruned.
fn trust_file() -> PathBuf {
    cache().with_extension("trusted")
}

/// The answer to a build nobody clicked for in a folder that never was built.
const UNTRUSTED: &str = "not built yet: a build may run programs this folder's files name. Click Compile to build it";

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect()
}

/// 128 random bits as hex, from the keys the standard library seeds from the system.
fn token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let half = || {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        h.finish()
    };
    format!("{:016x}{:016x}", half(), half())
}

/// Where the last `cargo playground` built its site, in whichever checkout.
fn built_file() -> PathBuf {
    cache().with_extension("site")
}

/// `cargo playground` built the pages in `site`: an installed `satex gui` finds them there.
pub fn built(site: &Path) {
    if let (Ok(site), Some(dir)) = (site.canonicalize(), built_file().parent()) {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(built_file(), site.display().to_string());
    }
}

/// The pages a release packs into the binary (`scripts/pack-gui.py`, build.rs).
#[cfg(gui_pages)]
const PAGES: Option<&[u8]> = Some(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/gui-pages.zip")));
#[cfg(not(gui_pages))]
const PAGES: Option<&[u8]> = None;

/// The packed `pages` as files in a folder of `cache` named by their hash, unpacked once. Written
/// beside it and renamed, so that a second `satex gui` never sees half of them.
fn unpacked(pages: &[u8], cache: &Path) -> Result<PathBuf, String> {
    let dir = cache.join(format!("satex-gui-pages-{}", &crate::lsp::templates::sha256(pages)[..12]));
    if dir.join("play/index.html").is_file() {
        return Ok(dir);
    }
    let tmp = dir.with_extension(std::process::id().to_string());
    let files = crate::lsp::templates::unzip(pages, &Default::default())?;
    let written = files.iter().try_for_each(|(path, bytes)| {
        let file = tmp.join(path);
        std::fs::create_dir_all(file.parent().unwrap_or(&tmp))?;
        std::fs::write(file, bytes)
    });
    let placed = written.and_then(|()| std::fs::rename(&tmp, &dir));
    let _ = std::fs::remove_dir_all(&tmp);
    match placed {
        // another instance was first
        Err(_) if dir.join("play/index.html").is_file() => Ok(dir),
        Err(e) => Err(format!("{}: {e}", dir.display())),
        Ok(()) => Ok(dir),
    }
}

/// The built site: `--site`, else `share/satex/site` beside the installed binary, else the
/// `target/site` of the checkout this binary is from, else the pages packed into it, else the last
/// one `cargo playground` built.
fn find_site(given: Option<&Path>) -> Result<PathBuf, String> {
    let exe = std::env::current_exe().ok();
    let beside = exe.as_deref().and_then(Path::parent).and_then(Path::parent).map(|p| p.join("share/satex/site"));
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/site");
    let found = match given {
        Some(site) => Some(site.to_path_buf()),
        None => {
            let usable = |s: &PathBuf| s.join("play/index.html").is_file();
            let here = beside.into_iter().chain([checkout]).find(usable);
            match (here, PAGES) {
                (None, Some(pages)) => Some(unpacked(pages, cache().parent().unwrap_or(&std::env::temp_dir()))?),
                (here, _) => {
                    here.or_else(|| std::fs::read_to_string(built_file()).ok().map(PathBuf::from).filter(usable))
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

/// Opens `url` in the default browser, if the platform has a way.
fn browse(url: &str) {
    let opener: &[&str] = if cfg!(target_os = "macos") {
        &["open"]
    } else if cfg!(windows) {
        &["cmd", "/C", "start", ""]
    } else {
        &["xdg-open"]
    };
    let _ = Command::new(opener[0]).args(&opener[1..]).arg(url).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pages packed into a release are unpacked once into the cache and served from there: an
    /// installed `satex gui` found none and refused to start (2026-12-16). A second start reuses them.
    #[test]
    fn packed_pages_are_unpacked_once() {
        // a stored (method 0) zip, as the pack: a file at the root beside `play/`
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
        let cache = std::env::temp_dir().join(format!("satex-gui-pages-test-{}", std::process::id()));
        let dir = unpacked(&zip, &cache).unwrap();
        assert_eq!(std::fs::read(dir.join("play/index.html")).unwrap(), b"<p>hi");
        assert_eq!(unpacked(&zip, &cache).unwrap(), dir);
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1, "nothing half written stays");
        let _ = std::fs::remove_dir_all(&cache);
    }

    /// Two `satex gui` instances shared `satex-gui.log` (one truncated what the other wrote), and
    /// ignored `SATEX_CACHE`. Each now has `gui/PORT-PID.log` under the cache directory it is given,
    /// and the logs of ended instances are pruned to [`KEPT_LOGS`].
    #[test]
    fn each_instance_has_its_own_log_under_the_cache() {
        let cache = std::env::temp_dir().join(format!("satex-gui-log-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cache);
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
        let _ = std::fs::remove_dir_all(&cache);
    }
}
