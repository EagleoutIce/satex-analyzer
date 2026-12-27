//! `satex compile`: builds with the tools this machine has (latexmk if
//! installed, else the analysed engine) and explains each logged error and
//! warning: by the finding satex made at that place, else by the rule for
//! that message.
//!
//! What runs code of the project (its latexmkrc, arara lines, Makefile, an xindy
//! style) runs only in a folder the user trusts ([`trusted`]); elsewhere satex builds
//! itself, or latexmk without the project's rc, and says what it left out. satex adds
//! only what keeps the log readable (`-file-line-error`, long lines) and never opens a
//! viewer (`-pv-`). It asks for SyncTeX data, which editors and the playground's
//! PDF view link source by.
use crate::util::lock;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::board::Board;
use super::{Context, Output};
use crate::project::trust;
use crate::queries::query::Record;
use crate::util::digest::bytes_hash;
use serde_json::json;

/// One message of the build log, where TeX says it arose.
#[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Logged {
    path: Option<PathBuf>,
    line: Option<u64>,
    /// The column TeX stopped at, from its context line `l.⟨line⟩ ⟨text read⟩`.
    col: Option<u64>,
    error: bool,
    message: String,
}

/// A build done and its log read: what explaining it needs.
pub struct Built {
    main: PathBuf,
    keep: PathBuf,
    job: String,
    logged: Vec<Logged>,
    /// The engine's status, when it failed or wrote no PDF.
    failed: Option<String>,
    /// The key of the explanation: the logged messages, the source, satex and its settings.
    #[cfg_attr(not(unix), allow(dead_code))]
    head: String,
    /// The records the last explanation of this log gave, when nothing it read changed since.
    stored: Option<Vec<Record>>,
    /// Held by a satex that explains aside ([`Built::resumed`]): one per job.
    explaining: Option<std::fs::File>,
}

/// Set for the `satex compile` a build starts aside to explain it ([`Built::aside`]). No build
/// runs there; the analysis does, and the explanation is stored for the next `satex compile`.
pub const ASIDE: &str = "SATEX_COMPILE_ASIDE";

impl Built {
    /// Whether explaining needs the analysis: a finding at a logged line explains it, unless a
    /// stored explanation with unchanged inputs already does. Messages without a line never
    /// start one ([`explain`] matches by line). `lint`: the analysis's findings are listed too.
    pub fn needs_analysis(&self, lint: bool) -> bool {
        self.stored.is_none() && (lint || self.logged.iter().any(|l| l.line.is_some()))
    }

    /// Why the build failed, if it did: the engine's status and whether a PDF was written.
    pub fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    fn file(&self, ext: &str) -> PathBuf {
        self.keep.join(format!("{}.{ext}", self.job))
    }

    /// Whether this satex explains a build aside: it waits for the analysis, no one waits for it.
    pub fn is_aside(&self) -> bool {
        self.explaining.is_some()
    }

    /// Starts a detached, lowest-priority satex that analyzes the document and stores the
    /// explanation of this build's messages ([`Built::resumed`]). The caller returns with the
    /// PDF; the next `satex compile` of the same text reads the stored records.
    pub fn aside(&self) -> bool {
        let record = json!({ "logged": self.logged, "failed": self.failed, "main": self.main });
        let Ok(satex) = std::env::current_exe() else { return false };
        if std::fs::create_dir_all(&self.keep).is_err()
            || crate::util::write_atomic(&self.file("explain"), record.to_string().as_bytes()).is_err()
        {
            return false;
        }
        use super::cache::background::{NO_SETUP, detached, nice};
        let mut command = detached(&satex, nice().as_deref(), true);
        command.args(std::env::args_os().skip(1)).env(ASIDE, "1").env(NO_SETUP, "1");
        command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null());
        command.stderr(std::process::Stdio::null());
        // reaped by a thread: a long-lived caller keeps no zombie
        command.spawn().map(|mut child| std::thread::spawn(move || child.wait())).is_ok()
    }

    /// In a satex started aside ([`ASIDE`]): the build to explain, as its starter recorded it.
    /// `None`: not such a satex. `Some(None)`: nothing to explain (another satex has it, or the record is gone).
    pub fn resumed(context: &Context, system: Option<&str>) -> Option<Option<Built>> {
        std::env::var_os(ASIDE)?;
        let place = Place::of(context.analysis, system);
        let (keep, job) = (place.keep(), place.job.clone());
        let resume = || {
            let explaining = super::cache::background::try_lock(&keep.join(format!("{job}.explaining"))).ok()??;
            sign(&explaining, &std::process::id().to_string());
            let record: serde_json::Value =
                serde_json::from_slice(&crate::util::read_whole(keep.join(format!("{job}.explain"))).ok()?).ok()?;
            let logged: Vec<Logged> = serde_json::from_value(record["logged"].clone()).ok()?;
            let failed = record["failed"].as_str().map(str::to_string);
            let head = head(&logged, &failed, &place.main, context);
            let (main, keep) = (place.main.clone(), keep.clone());
            Some(Built {
                main,
                keep,
                job: job.clone(),
                logged,
                failed,
                head,
                stored: None,
                explaining: Some(explaining),
            })
        };
        Some(resume())
    }
}

/// Stops the satex explaining an earlier build of `job` aside: its text is no longer current.
/// Its lock says it runs; its file names its pid.
fn supersede(keep: &Path, job: &str) {
    let file = keep.join(format!("{job}.explaining"));
    if !file.is_file() || !matches!(super::cache::background::try_lock(&file), Ok(None)) {
        return;
    }
    let pid = crate::util::read_to_string(&file).unwrap_or_default();
    if cfg!(unix) && !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()) {
        crate::util::process::kill(&pid, "TERM");
    }
}

/// Where a document's build is: its main file, directory, job name and output directory.
struct Place {
    main: PathBuf,
    dir: PathBuf,
    job: String,
    out_dir: Option<PathBuf>,
}

/// Whether a build of the document `main` may run what the project's files say: the user trusts its
/// folder ([`trust::trusted`]) or named a `system` that is nothing but such files.
fn trusted(settings: &crate::project::config::Config, system: Option<&str>, main: &Path) -> bool {
    matches!(system.unwrap_or(&settings.compile.system), "make" | "l3build" | "arara") || trust::trusted(settings, main)
}

/// Where a build in `dir` writes, as its build files say. An untrusted one's only below `dir`: the text
/// of a Makefile or latexmkrc must not send a build's files anywhere else.
pub fn output_dir(project: &crate::project::build_files::Project, dir: &Path, trusted: bool) -> Option<PathBuf> {
    let at = dir.join(project.output_dir()?.0);
    (trusted || trust::inside(dir, &at).is_some()).then_some(at)
}

#[cfg(feature = "lsp")]
use crate::lsp::output_holds;

/// The editor's plugins judge an edit. Without them every edit builds.
#[cfg(not(feature = "lsp"))]
fn output_holds(_: &crate::analysis::machine::Analysis, _: &Path, _: &str, _: &[&str]) -> Option<&'static str> {
    None
}

/// Says what of the project's a build left out for want of trust.
fn untrusted(what: &str) {
    Board::new().fresh("trust", &format!("{what} not run, --trust runs this folder's build files"));
}

impl Place {
    fn of(analysis: &crate::analysis::machine::Analysis, system: Option<&str>) -> Place {
        let main = analysis.main_path().to_path_buf();
        let main = main.canonicalize().unwrap_or(main);
        let dir =
            main.parent().map(Path::to_path_buf).filter(|d| !d.as_os_str().is_empty()).unwrap_or_else(|| ".".into());
        let job = main.file_stem().and_then(|f| f.to_str()).unwrap_or_default().to_string();
        let out_dir = output_dir(&analysis.project, &dir, trusted(&analysis.settings, system, &main));
        Place { main, dir, job, out_dir }
    }

    /// Where satex keeps its state of this build.
    fn keep(&self) -> PathBuf {
        self.at().join(KEEP)
    }

    /// Where the build writes.
    fn at(&self) -> &Path {
        self.out_dir.as_ref().unwrap_or(&self.dir)
    }
}

/// `satex compile --watch`: after each build, wait until a file the build read changes contents
/// (a touch or a save of the same text rebuilds nothing), then build and show the findings with
/// what came and went. A burst of saves is one change; a change during a build is seen at its
/// end; the build's own files are not watched. `first`: build before the first wait. `auto`:
/// rebuild on changes, else only on the screen's `r`. On the full screen ([`super::board::Screen`])
/// findings go to the screen, and to `show` once it quits.
pub fn watch(
    context: &Context,
    system: Option<&str>,
    show: &mut dyn FnMut(&[Record]),
    first: bool,
    auto: bool,
) -> Result<(), String> {
    use super::board::{QUIT, REBUILD, screen};
    use super::watch::{self, Wake, wait};
    use std::sync::atomic::Ordering::SeqCst;
    let place = Place::of(context.analysis, system);
    let board = Board::new();
    let key = |r: &Record| format!("{:?}{:?}{:?}", r.get("file"), r.get("line"), r.get("message"));
    let mut last: Vec<String> = Vec::new();
    let mut shown: Vec<Record> = Vec::new();
    let (mut builds, mut files) = (0u32, Vec::new());
    let mut pending = first;
    // the main text the PDF is of, and the run an edit is judged by ([`skips`]); without `first` the caller built it
    let mut built: Option<String> = if first { None } else { crate::util::read_to_string(&place.main).ok() };
    let mut judge: Option<Judge> = None;
    // seconds of the last build: a run is made again only while it is the cheaper
    let mut building = 0.0;
    let ours = whole(context.analysis).then_some(context.source);
    let skip = context.analysis.settings.compile.skip;
    loop {
        if !pending {
            // an edit is judged by a run of the built text, made again for a new text while the last run was cheaper than a build
            let stale = judge.as_ref().is_none_or(|j| Some(&j.text) != built.as_ref() && j.cheaper(building));
            if skip
                && ours.is_none()
                && stale
                && let Some(text) = &built
            {
                judge = Some(Judge::start(text.clone(), place.main.clone(), context.analysis.settings.clone()));
            }
            // a build that broke off read fewer files: the set only grows, so a fix there still rebuilds
            files.extend(watched(&place, context.analysis));
            files.sort_unstable();
            files.dedup();
            let mut seen = watch::contents(&files);
            let count = crate::util::plural(files.len(), "file");
            let what = if auto { format!("watching {count}, auto-rebuild") } else { "idle, r rebuilds".into() };
            super::board::set(|v| v.watch = what.clone());
            board.fresh("watch", &what);
            let mut interrupt = || {
                if QUIT.load(SeqCst) { Some(Wake::Quit) } else { REBUILD.swap(false, SeqCst).then_some(Wake::Forced) }
            };
            let (changed, forced) =
                match wait(&files, &mut seen, auto, &context.analysis.settings.watch, &mut interrupt) {
                    Wake::Quit => {
                        super::board::restore();
                        show(&shown);
                        return Ok(());
                    }
                    Wake::Forced => (vec![place.main.clone()], true),
                    Wake::Changed(changed) => (changed, false),
                };
            let names: Vec<String> =
                changed.iter().map(|f| f.strip_prefix(&place.dir).unwrap_or(f).display().to_string()).collect();
            // a main file that is gone or mid-save builds nothing: wait for it
            if !place.main.is_file() {
                let name = place.main.strip_prefix(&place.dir).unwrap_or(&place.main).display().to_string();
                board.say("waiting", &format!("{name} is gone, the watch waits for it"));
                continue;
            }
            if board.tty && !screen() {
                let rule = "─".repeat(60);
                anstream::eprintln!("{}", crate::util::style::paint(crate::util::style::SECONDARY, &rule));
            }
            // the PDF stands where the run proves pdfTeX reads no changed byte
            let now = crate::util::read_to_string(&place.main).ok();
            let alone = changed == std::slice::from_ref(&place.main) && skip && !forced;
            let by = match (ours, &judge, built.as_deref().zip(now.as_deref())) {
                _ if !alone => None,
                (Some(read), _, Some((b, n))) => {
                    let run = context.analysis;
                    output_holds(run, run.main_path(), read, &[b, n])
                }
                (None, Some(judge), Some((b, n))) => judge.holds(b, n),
                _ => None,
            };
            if let Some(by) = by {
                board.say("skipped", &format!("{}: unchanged output, skipped ({by})", names.join(", ")));
                super::board::build_started();
                super::board::build_ended("skipped");
                continue;
            }
            board.say("changed", &format!("{} · build {}", names.join(", "), builds + 1));
        }
        built = crate::util::read_to_string(&place.main).ok();
        let started = std::time::Instant::now();
        pending = false;
        builds += 1;
        super::board::build_started();
        super::board::set(|v| v.watch = format!("building, build {builds}"));
        // a build that cannot run says why; the next edit may fix it
        let done = match crate::util::guard::caught(|| build_only(context, system, false)) {
            Ok(Ok(done)) => done,
            Ok(Err(e)) => {
                board.say("failed", &e);
                super::board::build_ended("failed");
                continue;
            }
            Err(bug) => {
                board.say("failed", &bug.message("building"));
                super::board::build_ended("crashed");
                continue;
            }
        };
        building = started.elapsed().as_secs_f64();
        let Output::Lint(records) = explained(done, context.analysis, false) else { continue };
        let now: Vec<String> = records.iter().map(key).collect();
        let (came, went) =
            (now.iter().filter(|k| !last.contains(k)).count(), last.iter().filter(|k| !now.contains(k)).count());
        let delta = format!(" (+{came} new, −{went} fixed)");
        if came + went > 0 && (builds > 1 || !last.is_empty()) {
            board.say("findings", &format!("{}{delta}", now.len()));
        }
        let (errors, warnings) = tally(&records);
        let result = match (errors, warnings) {
            (0, 0) => "ok".to_string(),
            (0, w) => format!("ok, {}", crate::util::plural(w, "warning")),
            (e, _) => crate::util::plural(e, "error"),
        };
        super::board::build_ended(&result);
        super::board::set(|v| {
            v.findings = by_file(&records);
            v.messages = messages(&records);
            v.delta = if came + went > 0 { delta } else { String::new() };
        });
        match screen() {
            true => shown = records,
            false => show(&records),
        }
        last = now;
    }
}

/// Whether `run` read the document (a sketch reads nothing) to its end: what an edit is judged by.
fn whole(run: &crate::analysis::machine::Analysis) -> bool {
    !run.facts.lines.is_empty() && !run.stopped()
}

/// The question to a [`Judge`]: the built text, the text now, where to answer.
type Asked = (String, String, std::sync::mpsc::Sender<Option<&'static str>>);

/// A run of the main file's `text`, made on a thread. It answers which plugin a build of an edit
/// gives the PDF another build gave (`lsp::output_holds`). The watch never waits for it; until it
/// is there, no edit is skipped.
struct Judge {
    text: String,
    /// The run's seconds, once it is there and whole.
    done: std::sync::Arc<std::sync::Mutex<Option<f64>>>,
    ask: std::sync::mpsc::Sender<Asked>,
}

impl Judge {
    fn start(text: String, main: PathBuf, cfg: crate::project::config::Config) -> Judge {
        let (ask, asked) = std::sync::mpsc::channel::<Asked>();
        let done = std::sync::Arc::new(std::sync::Mutex::new(None));
        let (read, ready) = (text.clone(), done.clone());
        // the analysis' depth needs the stack a run gets (`limits.stack`)
        let stack = cfg.limits.stack.as_u64() as usize;
        let _ = std::thread::Builder::new().stack_size(stack).spawn(move || {
            let started = std::time::Instant::now();
            let run = crate::analyze(&read, Some(&main), &cfg);
            if !whole(&run) {
                return;
            }
            *lock(&ready) = Some(started.elapsed().as_secs_f64());
            Board::new().fresh("skips", "ready");
            let name = run.main_path().to_path_buf();
            for (built, now, answer) in asked {
                let _ = answer.send(output_holds(&run, &name, &read, &[&built, &now]));
            }
        });
        Judge { text, done, ask }
    }

    fn secs(&self) -> Option<f64> {
        *lock(&self.done)
    }

    /// Whether a new run is worth it: this one is done and took less than a build.
    fn cheaper(&self, build: f64) -> bool {
        self.secs().is_some_and(|s| s <= build)
    }

    /// The plugin by which `now` builds the PDF `built` built, once the run is there.
    fn holds(&self, built: &str, now: &str) -> Option<&'static str> {
        self.secs()?;
        let (answer, answered) = std::sync::mpsc::channel();
        self.ask.send((built.into(), now.into(), answer)).ok()?;
        answered.recv().ok().flatten()
    }
}

/// Errors and warnings among `records`.
fn tally(records: &[Record]) -> (usize, usize) {
    let errors = records.iter().filter(|r| r["severity"] == "error").count();
    (errors, records.len() - errors)
}

/// Each finding as `file:line  code  message`, errors first.
fn messages(records: &[Record]) -> Vec<String> {
    let text = |r: &Record, k: &str| r.get(k).map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string));
    let mut out: Vec<(bool, String)> = records
        .iter()
        .map(|r| {
            let at = format!("{}:{}", text(r, "file").unwrap_or_default(), text(r, "line").unwrap_or_default());
            let code = text(r, "code").unwrap_or_default();
            let message = text(r, "message").unwrap_or_default().replace('\n', " ");
            (r["severity"] != "error", format!("{at:<28} {code:<6} {message}"))
        })
        .collect();
    out.sort_by_key(|(warning, _)| *warning);
    out.into_iter().map(|(_, m)| m).collect()
}

/// Errors and warnings per file, the most errors first.
fn by_file(records: &[Record]) -> Vec<(String, usize, usize)> {
    let mut files: Vec<(String, usize, usize)> = Vec::new();
    for r in records {
        let file = r.get("file").and_then(|f| f.as_str()).unwrap_or("?").to_string();
        let error = r["severity"] == "error";
        match files.iter_mut().find(|f| f.0 == file) {
            Some(f) => *(if error { &mut f.1 } else { &mut f.2 }) += 1,
            None => files.push((file, usize::from(error), usize::from(!error))),
        }
    }
    files.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)));
    files
}

/// What a watch waits on: the files the build's engine read (`.fls`) and the analysis read,
/// inside the project, minus the build's own files.
fn watched(place: &Place, analysis: &crate::analysis::machine::Analysis) -> Vec<PathBuf> {
    let at = place.out_dir.clone().unwrap_or_else(|| place.dir.clone());
    let fls = crate::util::read_to_string(at.join(format!("{}.fls", place.job))).unwrap_or_default();
    let read = fls.lines().filter_map(|l| l.strip_prefix("INPUT ")).map(PathBuf::from);
    let analyzed = analysis.files.iter().map(|f| PathBuf::from(&f.path));
    let mut files: Vec<PathBuf> = std::iter::once(place.main.clone())
        .chain(read)
        .chain(analyzed)
        .map(|f| if f.is_absolute() { f } else { place.dir.join(f) })
        .filter_map(|f| f.canonicalize().ok())
        .filter(|f| f.starts_with(&place.dir) && !f.starts_with(place.keep()))
        .filter(|f| !is_build_output(f))
        .collect();
    files.sort_unstable();
    files.dedup();
    files
}

/// The key of a build's explanation: the logged messages, the source, satex and its settings.
fn head(logged: &[Logged], failed: &Option<String>, main: &Path, context: &Context) -> String {
    let settings = serde_json::to_vec(&context.analysis.settings).unwrap_or_default();
    // keyed by the logged messages, not the log, whose first line holds the time
    let said =
        [format!("{logged:?}{failed:?}{main:?}").as_bytes(), context.source.as_bytes(), &settings].map(bytes_hash);
    format!("{}\t{said:016x?}\n", crate::util::program_id())
}

/// The build, explained by the findings of `context`'s analysis (rules only without `compile.explain`).
pub fn run(context: &Context, system: Option<&str>, view: bool) -> Result<Output, String> {
    let built = build_only(context, system, view)?;
    Ok(explained(built, context.analysis, true))
}

/// Each logged message explained: by the stored records where they hold; else by satex's finding
/// there, if `analysis` is the document's (`analyzed`; a sketch has none); else by the last
/// analysis's finding of the same message; else by its rule. Stores what an analysis gave.
pub fn explained(built: Built, analysis: &crate::analysis::machine::Analysis, analyzed: bool) -> Output {
    if let Some(records) = built.stored {
        Board::new().note("satex: explained as the last build was, nothing the analysis read changed");
        return Output::Lint(records);
    }
    let c = &analysis.settings.compile;
    let wanted = built.needs_analysis(c.lint) && c.explain;
    let asked = wanted && analyzed;
    let findings = if asked { crate::linter::lint(analysis) } else { Vec::new() };
    // what the last analysis said of a message this build repeats, while none of this text is there
    let earlier: Vec<Record> = match wanted && !analyzed {
        true => {
            crate::util::read_whole(built.file("explained.json")).ok().and_then(|j| serde_json::from_slice(&j).ok())
        }
        false => None,
    }
    .unwrap_or_default();
    let mut used = vec![false; findings.len()];
    let mut records: Vec<Record> = built
        .logged
        .iter()
        .map(|l| {
            let (record, by) = explain(l, &findings, &earlier, &built.main);
            if let Some(i) = by {
                used[i] = true;
            }
            record
        })
        .collect();
    // satex's own document findings that no log message carries, as `satex lint` lists them
    if analysis.settings.compile.lint {
        let own = |f: &Record| f.get("origin").and_then(|o| o.as_str()) == Some("document");
        records.extend(findings.iter().zip(&used).filter(|(f, u)| !**u && own(f)).map(|(f, _)| f.clone()));
    }
    if let Some(status) = built.failed.as_ref().filter(|_| !built.logged.iter().any(|l| l.error)) {
        let message = format!("the build failed ({status}) without a TeX error in the log");
        records.push(record(&built.main, None, true, "build", message, None));
    }
    #[cfg(unix)]
    // a run a budget stopped gives findings of the time it had
    if asked && !analysis.stopped() {
        store(&built, analysis, &records);
    }
    Output::Lint(records)
}

/// Key: the head, then stamps of the files read and of the project tree (a looked-for file that
/// is missing shows there). The records go beside it.
#[cfg(unix)]
fn store(built: &Built, analysis: &crate::analysis::machine::Analysis, records: &[Record]) {
    let (key, json) = (built.file("explained"), built.file("explained.json"));
    let root = built.main.parent().map(Path::to_path_buf).unwrap_or_default();
    let path = |f: &str| Path::new(f).canonicalize().unwrap_or_else(|_| root.join(f));
    let mut files: Vec<PathBuf> = analysis.files.iter().map(|f| path(&f.path)).collect();
    files.sort_unstable();
    files.dedup();
    let mut text = built.head.clone();
    text.extend(files.iter().map(|f| stamp(f, false)));
    text.push_str(&stamp(&root, true));
    text.push_str(&kpathsea(&root));
    let _ = std::fs::create_dir_all(&built.keep);
    let _ = crate::util::write_atomic(&json, &serde_json::to_vec(records).unwrap_or_default());
    let _ = crate::util::write_atomic(&key, text.as_bytes());
}

/// The stored records of `head`'s explanation, when its key holds.
#[cfg(unix)]
fn stored(keep: &Path, job: &str, head: &str) -> Option<Vec<Record>> {
    let key = crate::util::read_to_string(keep.join(format!("{job}.explained"))).ok()?;
    let written = std::fs::metadata(keep.join(format!("{job}.explained"))).and_then(|m| m.modified()).ok();
    holds(key.strip_prefix(head)?, written).then_some(())?;
    serde_json::from_slice(&crate::util::read_whole(keep.join(format!("{job}.explained.json"))).ok()?).ok()
}
/// Stamps of where kpathsea finds files the project lacks: its `ls-R` databases and the search
/// path's disk directories (no `!!`), to every level.
#[cfg(unix)]
fn kpathsea(dir: &Path) -> String {
    let ask = |args: &[&str]| crate::util::process::kpsewhich(args, Some(dir));
    let (databases, path) = (ask(&["-all", "ls-R"]), ask(&["-show-path=tex"]));
    let mut key: String = databases.lines().filter(|l| !l.is_empty()).map(|l| stamp(Path::new(l), false)).collect();
    key.extend(searched(dir, &path).map(|d| stamp(&d, true)));
    key
}

/// The search path's directories kpathsea reads from disk, not from an `ls-R` (`!!`).
#[cfg(unix)]
fn searched<'a>(dir: &'a Path, path: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
    let disk = path.trim().split(':').filter(|d| !d.starts_with("!!") && !d.is_empty() && *d != ".");
    disk.map(move |d| dir.join(d.trim_end_matches('/')))
}

#[cfg(not(unix))]
fn stored(_: &Path, _: &str, _: &str) -> Option<Vec<Record>> {
    None
}

/// The build with the tools this machine has, its log read.
pub fn build_only(context: &Context, system: Option<&str>, view: bool) -> Result<Built, String> {
    // no tool this build starts outlives it
    #[cfg(not(target_os = "emscripten"))]
    super::group::die_together();
    let analysis = context.analysis;
    let place = Place::of(analysis, system);
    let Place { main, dir, job, out_dir } = &place;
    let (main, dir, job, out_dir) = (main.clone(), dir.clone(), job.clone(), out_dir.clone());
    let file = main.file_name().and_then(|f| f.to_str()).ok_or("the document has no file name")?;
    let project = &analysis.project;
    let trusted = trusted(&analysis.settings, system, &main);
    // a text satex 0.2.5 kept is back in its place before its folder may go
    #[cfg(target_os = "linux")]
    super::warm::reclaim_all(&dir);
    let log_path = out_dir.clone().unwrap_or_else(|| dir.clone()).join(format!("{job}.log"));
    let engine = analysis.plugins.engine;
    // latexmk runs LaTeX: a plain TeX file (`% !TeX program = tex`) runs its own program.
    let latex = analysis.plugins.kernel == crate::plugins::Kernel::Latex;
    let plain = analysis.plugins.kernel.is_plain_family();
    let develops = format!("{}-dev", engine.program());
    let program = match latex || analysis.plugins.program.is_empty() {
        // `% !TeX program = pdflatex-dev`: the next LaTeX's format
        true if analysis.plugins.program.ends_with("-dev") => develops.as_str(),
        true => engine.program(),
        false => analysis.plugins.program.as_str(),
    };
    // `context` picks its engine and reruns itself, and writes beside the document.
    let context_run = analysis.plugins.kernel == crate::plugins::Kernel::Context;
    // The installation the settings name brings its programs; without one `PATH` says what builds.
    let named = analysis.distribution.discovery == crate::caches::distribution::Discovery::Configured
        || analysis.settings.texlive.year.is_some();
    let found = |p: &str| match named {
        true => analysis.distribution.program(p),
        false => crate::project::paths::which(p).ok(),
    };
    let context_program = context_run.then(|| at_home(found("context")));
    let program = context_program.as_deref().unwrap_or(program);
    let out_dir = out_dir.filter(|_| !context_run);
    // Knuth's `tex` writes DVI only, so pdfTeX runs the same plain format. A document ending
    // in `\bye` is plain TeX, whatever the engine's name.
    let program = match program {
        "tex" => "pdftex",
        "pdflatex" if plain => "pdftex",
        "lualatex" if plain => "luatex",
        "xelatex" if plain => "xetex",
        _ => program,
    };
    let installed = |p: &str| found(p).is_some();
    let arara = analysis.plugins.magic.iter().any(|m| m.key == "arara");
    let own_rc = crate::project::paths::latexmkrc();
    let brought = trust::brought(project, &analysis.plugins.magic, &main);
    // the project's own rc is code of the project's, the user's own is not
    let rc = brought.iter().find(|b| b.tool == "latexmk").filter(|_| !trusted);
    let asked = system.unwrap_or(&analysis.settings.compile.system);
    // satex's own build yields to a build the project configures itself
    let configured = arara || project.files.iter().any(|f| f.tool == "latexmk" || f.tool == "tectonic");
    let asked = if asked == "satex" && configured { "auto" } else { asked };
    let mut preamble = String::new();
    let chosen = match asked {
        "auto" if arara && trusted && installed("arara") => "arara",
        "auto" if dir.join("Tectonic.toml").is_file() && installed("tectonic") => "tectonic",
        // a latexmkrc is the project's own build, else satex's build does latexmk's work, faster
        "auto" if latex && configured && !(arara && !trusted) && rc.is_none() && installed("latexmk") => "latexmk",
        "satex" if context_run => "engine",
        "auto" if latex => "satex",
        "auto" => "engine",
        "engine" => "engine",
        "satex" => "satex",
        s @ ("latexmk" | "arara" | "tectonic" | "make" | "l3build") if installed(s) => s,
        s @ ("latexmk" | "arara" | "tectonic" | "make" | "l3build") => return Err(format!("{s} is not installed")),
        other => {
            return Err(format!(
                "unknown build system `{other}`: latexmk, arara, tectonic, make, l3build, engine or satex"
            ));
        }
    };
    if !trusted {
        no_links_out(place.at(), &job)?;
    }
    // a build refused above left no file behind
    let old = trust::claim(&dir, place.at()).map_err(|e| format!("cannot create {}: {e}", place.keep().display()))?;
    if let Some(old) = old {
        Board::new().say("moved", &format!("{KEEP} of an older satex or a stranger to {}", old.display()));
    }
    // one build at a time per output directory: a second (a watch, the gui, another shell) waits
    let _lock = exclusive(&place.keep(), &job)?;
    // an explanation of an earlier text is of no use now
    supersede(&place.keep(), &job);
    if recover(&place.keep(), &dir, &job) {
        Board::new().say("recovered", "the last build was cut off: the files it was writing are made anew");
    }
    // the folders an rc left out names for TeX's searches are no code: the build still has them
    let paths = &analysis.settings.paths;
    *lock(&PATHS) = match rc.is_some() {
        true => crate::project::paths::effective_all(project, paths, &dir)
            .into_iter()
            .filter(|p| p.source == crate::project::paths::Source::Latexmkrc)
            .map(|p| (p.variable, p.raw))
            .collect(),
        false => Vec::new(),
    };
    // every engine and tool of the build is that of the installation analyzed, `PATH` behind it
    if let Some(path) = analysis.distribution.bin.as_deref().filter(|_| named).and_then(with_bin) {
        lock(&PATHS).push(("PATH", path));
    }
    // a first line at once: what builds, before any check or tool runs
    Board::new().say("build", &format!("{chosen} {file}"));
    if !trusted {
        let would = |b: &&trust::Brought| b.tool == "latexmk" || b.tool == "arara" && arara && asked == "auto";
        let left: Vec<String> = brought.iter().filter(would).map(trust::Brought::name).collect();
        if !left.is_empty() {
            untrusted(&left.join(" and "));
        }
        if let Some((d, _)) = project.output_dir().filter(|_| out_dir.is_none() && !context_run) {
            Board::new().say("trust", &format!("output folder {d} is outside the project, not used, --trust uses it"));
        }
    }
    // these two have a line per step: the others keep the engine's output, and `-v` latexmk's
    QUIET.set(chosen == "satex" || (chosen == "latexmk" && analysis.settings.verbose == 0));
    VERBOSE.set(analysis.settings.verbose);
    super::board::set(|v| {
        (v.doc, v.engine, v.system) = (file.to_string(), program.to_string(), chosen.to_string());
        if chosen != "satex" {
            (v.format, v.plan, v.warm, v.memoize) = ("-".into(), String::new(), String::new(), String::new());
        }
    });
    let status = match chosen {
        // each reads its own config. Never `--verbose`: arara leaves each tool's input open, and TeX waits at `?` forever
        "arara" => build("arara", &[], file, &dir)?,
        "tectonic" => {
            let mut args = vec!["-X", "compile", "--synctex", "--keep-logs", "--keep-intermediates"];
            args.extend((!trusted).then_some("--untrusted"));
            build("tectonic", &args, file, &dir)?
        }
        "make" => build("make", &[], "", &dir)?,
        "l3build" => build("l3build", &["doc"], "", &dir)?,
        // latexmk reruns as needed and reads the latexmkrc; the engine is ours only where that names none.
        "latexmk" => {
            // `-f`: past an error, so the references the later runs resolve are not reported.
            let rcs = if trusted { Vec::new() } else { user_rc_only(own_rc.as_deref()) };
            let at = out_dir.as_ref().filter(|_| !trusted).map(|d| format!("-outdir={}", d.display()));
            let mut args: Vec<&str> = rcs.iter().chain(&at).map(String::as_str).collect();
            args.extend(["-interaction=nonstopmode", "-file-line-error", "-synctex=1", "-f", "-pv-", "-pvc-"]);
            let setting = |key: &str| project.setting(key).filter(|_| trusted);
            let runs;
            if !["pdf_mode", "pdflatex", "lualatex", "xelatex", "latex"].iter().any(|k| setting(k).is_some()) {
                if engine.has_ptex() {
                    // Their formats write DVI, which dvipdfmx turns into a PDF.
                    args.extend(["-e", "$dvipdf=q(dvipdfmx %O -o %D %S)", "-e"]);
                }
                if engine.has_ptex() || program.ends_with("-dev") {
                    let set = match engine {
                        _ if engine.has_ptex() => "latex",
                        crate::project::config::Engine::PdfTeX => "pdflatex",
                        _ => engine.program(),
                    };
                    runs = format!("${set}=q({program} %O %S)");
                    args.extend((!engine.has_ptex()).then_some("-e"));
                    args.push(&runs);
                }
                args.push(match engine {
                    crate::project::config::Engine::LuaTeX => "-lualatex",
                    crate::project::config::Engine::XeTeX => "-xelatex",
                    _ if engine.has_ptex() => "-pdfdvi",
                    _ => "-pdf",
                });
            }
            // the preamble from our format: latexmk's engine command (its rc's, with any `flock` or `-shell-escape`) gets `-fmt` first
            let command = setting("pdflatex").unwrap_or("pdflatex %O %S");
            let shell = command.contains("-shell-escape") || command.contains("--shell-escape");
            let now = crate::util::read_to_string(&main).unwrap_or_else(|_| context.source.to_string());
            let root = format_root(analysis, &place);
            let mut dump = match () {
                _ if !latex || program != "pdflatex" => None,
                _ if !command.contains("%O") || now.contains("{memoize}") => None,
                _ => Dump::of(&now, file, &job, &dir, &root, shell),
            };
            if let Some(d) = dump.as_mut() {
                d.timeout = analysis.settings.compile.format_timeout.into();
            }
            let keep = place.keep();
            let _ = std::fs::create_dir_all(&keep);
            // the dump reads the preamble as latexmk's passes do: with the paths its rc sets
            if let Some(d) = dump.as_mut().filter(|d| !d.usable()) {
                d.env = latexmk_env(&dir, &rcs);
            }
            let state = dump.as_ref().map_or_else(|| "none".to_string(), Dump::state);
            // each pass asks for the format as it starts (unix: a shell runs the command), so a format
            // dumped mid-run serves the next pass. Elsewhere the build's start decides.
            let fmt = match cfg!(unix) {
                true => dump.as_ref().and_then(|_| {
                    let satex = std::env::current_exe().ok()?.display().to_string();
                    let words = [satex.as_str(), FORMAT, &dir.display().to_string(), file, &job]
                        .into_iter()
                        .map(str::to_string)
                        .chain([root.display().to_string(), keep.display().to_string()])
                        .chain(shell.then(|| "shell".to_string()))
                        .collect::<Vec<_>>();
                    let plain = words.iter().all(|w| !w.contains(['\'', '%', '{', '}']));
                    plain
                        .then(|| format!("$({})", words.iter().map(|w| format!("'{w}'")).collect::<Vec<_>>().join(" ")))
                }),
                false => dump
                    .as_ref()
                    .filter(|d| d.usable())
                    .map(|d| d.linked(&keep).display().to_string())
                    .filter(|f| !f.contains(['{', '}', '"', '%']))
                    .map(|f| format!("{PROGNAME} -fmt=\"{f}\"")),
            };
            // a Perl string of its own: a `/` or `$` in it is not read as the substitution's
            let rule = fmt.map(|f| [format!("$satex_fmt = q{{{f}}}"), "$pdflatex =~ s/%O/$satex_fmt %O/".to_string()]);
            // each engine pass latexmk starts goes through snapshots (cli::snap) if its command is one
            // plain command (a `$(…)` for the format is one: the shell runs it first)
            let c = &analysis.settings.compile;
            let satex = std::env::current_exe().ok().map(|e| e.display().to_string());
            let keep_at = keep.canonicalize().map(|k| k.display().to_string()).ok();
            let snap_rule = satex
                .zip(keep_at)
                .filter(|_| cfg!(target_os = "linux") && latex && c.snapshots != "off" && snap_fits(&now, file, c.snapshot_lines))
                .filter(|(s, k)| !format!("{s}{k}").contains(|ch: char| ch.is_whitespace() || "{}'\"".contains(ch)))
                .map(|(s, k)| {
                    let (grain, hours, lines) = (&c.snapshots, c.snapshot_hours, c.snapshot_lines);
                    let wrap = format!(
                        "{s} --compile-snap {k} {grain} {hours} {lines} {} {} ",
                        c.snapshot_holders, c.snapshot_memory
                    );
                    format!(
                        r#"for my $c (\$pdflatex, \$lualatex, \$xelatex) {{ $$c = q{{{wrap}}} . $$c if $$c =~ /^[\w-]+ / && $$c !~ /[;&|<>`]/ }}"#
                    )
                });
            for e in rule.iter().flatten().chain(snap_rule.iter()) {
                args.extend(["-e", e.as_str()]);
            }
            // a line only the aux's next reader reads: `\@writefile` of a list the pass writes itself
            args.extend(["-e", HASH_IGNORE]);
            // latexmk would keep a PDF an older satex built from a format made another way
            let (way, made) = (keep.join(format!("{job}.way")), format!("{:016x}", format_way()));
            if dump.is_some() && crate::util::read_to_string(&way).ok().as_ref() != Some(&made) {
                args.push("-g");
                let _ = crate::util::write_atomic(&way, made.as_bytes());
            }
            let counted = keep.join(format!("{job}.latexmk-stats"));
            let last = super::board::Stats::load(&counted);
            let runs = match last.len() {
                0 => "first build".to_string(),
                n => format!("~{}", crate::util::plural(n, "run")),
            };
            super::board::last_stats(last);
            super::board::set(|v| (v.format, v.plan) = (state, runs));
            let started = std::time::Instant::now();
            let status = build("latexmk", &args, file, &dir)?;
            super::board::close_step();
            let ran = super::board::stats();
            if Board::new().tty && status.success() {
                let secs = started.elapsed().as_secs_f64();
                Board::new().say("done", &format!("{} in {secs:.2} s", crate::util::plural(ran.len(), "run")));
            }
            super::board::Stats::store(&counted, &ran);
            if let Some(d) = dump.filter(|_| rule.is_some()) {
                let log = crate::util::read_to_string(&log_path).unwrap_or_default();
                // the format broke a pass the preamble does not: never again, the next build reads the preamble
                if log.contains(BROKEN) {
                    d.refuse();
                } else if log.contains(READ_FORMAT) {
                    preamble = d.said();
                }
            }
            status
        }
        "satex" => {
            let at = out_dir.clone().unwrap_or_else(|| dir.clone());
            let c = &analysis.settings.compile;
            let warm = c.warm && cfg!(target_os = "linux");
            // the file as the engine reads it now: the analysis may be of an older text (a watch)
            let now = crate::util::read_to_string(&main).unwrap_or_else(|_| context.source.to_string());
            let (status, dumped) =
                own(program, latex, &now, file, &job, &dir, &at, c, warm, &format_root(analysis, &place), trusted)?;
            preamble = dumped;
            status
        }
        "engine" if context_run => build(program, &["--nonstopmode"], file, &dir)?,
        // The engine alone: rerun while the log asks, as cross-references need.
        _ => {
            let output = out_dir.as_ref().map(|d| format!("-output-directory={}", d.display()));
            let mut args = vec!["-interaction=nonstopmode", "-file-line-error"];
            args.push("-synctex=1");
            args.extend(output.as_deref());
            let mut status = build(program, &args, file, &dir)?;
            for _ in 0..2 {
                let log = crate::util::read_to_string(&log_path).unwrap_or_default();
                if !log.contains("Rerun to get") {
                    break;
                }
                status = build(program, &args, file, &dir)?;
            }
            // an `.xdv` here is an older build's: `xelatex` drove its own pages
            let dvi = crate::project::config::Engine::writes_dvi(program);
            let driven = if dvi { drive(program, &log_path, &dir)? } else { None };
            driven.filter(|_| status.success()).unwrap_or(status)
        }
    };
    if view {
        open_viewer(&analysis.settings.compile.viewer, &log_path.with_extension("pdf"));
    }
    let log = crate::util::read_whole(&log_path).map_err(|e| match e.kind() {
        // the real cause stands in the engine's own output: a name TeX cannot open is one
        std::io::ErrorKind::NotFound if !status.success() => format!(
            "TeX stopped before it wrote {}: its output above says why (special characters in a file name can do this)",
            log_path.display()
        ),
        _ => format!("{}: {e}", log_path.display()),
    })?;
    // a preamble read from a format said its messages while the format was dumped
    let mut logged = parse_log(&preamble, &dir);
    logged.extend(parse_log(&String::from_utf8_lossy(&log), &dir));
    // the engine's word and the PDF decide, not whether the log names an error
    let pdf = log_path.with_extension("pdf").is_file();
    let failed = (!status.success() || !pdf).then(|| format!("{status}{}", if pdf { "" } else { ", no PDF" }));
    if failed.is_some() && Board::new().tty && QUIET.get() {
        super::board::last_output(5).iter().for_each(|l| Board::new().say("failed", l));
    }
    if failed.is_none() {
        let product = log_path.with_extension("pdf");
        let name = product.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let pages = super::board::pages_of(&name).map(|n| format!(" ({})", crate::util::plural(n as usize, "page")));
        let shown = product.strip_prefix(&dir).unwrap_or(&product).display().to_string();
        Board::new().say("wrote", &format!("{shown}{}", pages.unwrap_or_default()));
    }
    let head = head(&logged, &failed, &main, context);
    let keep = place.keep();
    let stored = stored(&keep, &job, &head).filter(|_| !logged.is_empty());
    // the job's files beside the PDF, whichever tool wrote them (`.aux`, `.bbl`, `.blg`, `.glg`,
    // a `-SAVE-ERROR` of biber's), to inspect in the files pane
    let out = out_dir.unwrap_or(dir);
    if let Ok(entries) = std::fs::read_dir(&out) {
        let mut files: Vec<(String, u64)> = entries
            .flatten()
            .filter_map(|e| Some((e.file_name().into_string().ok()?, e.metadata().ok().filter(|m| m.is_file())?.len())))
            .filter(|(n, _)| n.strip_prefix(&job).is_some_and(|r| r.starts_with('.')) && out.join(n) != main)
            .collect();
        files.sort();
        files.iter().for_each(|(n, b)| super::board::wrote(n, *b));
    }
    finished(&keep, &place.dir, &job, place.out_dir.as_deref());
    Ok(Built { main, keep, job, logged, failed, head, stored, explaining: None })
}

/// Before a build: a surviving `.building` mark means the last build was cut off, and an output
/// it wrote may end mid-line. The outputs of the last whole build (`.outputs`) changed since are
/// removed; the passes make them anew. Only TeX's own outputs. Returns whether one was cut off.
fn recover(keep: &Path, dir: &Path, job: &str) -> bool {
    let mark = keep.join(format!("{job}.building"));
    let since = std::fs::metadata(&mark).and_then(|m| m.modified()).ok();
    let _ = std::fs::create_dir_all(keep);
    let _ = crate::util::write_atomic(&mark, b"");
    let Some(since) = since else { return false };
    let outputs = crate::util::read_to_string(keep.join(format!("{job}.outputs"))).unwrap_or_default();
    // the recorder's names are the document's: none leads out of where the build writes
    let roots: Vec<PathBuf> =
        [dir, keep.parent().unwrap_or(dir)].iter().filter_map(|d| d.canonicalize().ok()).collect();
    let within = |p: &PathBuf| roots.iter().any(|r| p.starts_with(r));
    for path in outputs.lines().filter_map(|p| dir.join(p).canonicalize().ok()).filter(within) {
        if std::fs::metadata(&path).and_then(|m| m.modified()).is_ok_and(|t| t >= since) {
            let _ = std::fs::remove_file(&path);
        }
    }
    true
}

/// After a build that ran to its end: what it wrote, for [`recover`], and its mark taken away.
fn finished(keep: &Path, dir: &Path, job: &str, out: Option<&Path>) {
    let fls = crate::util::read_to_string(out.unwrap_or(dir).join(format!("{job}.fls"))).unwrap_or_default();
    let mut outputs: Vec<&str> = fls.lines().filter_map(|l| l.strip_prefix("OUTPUT ")).collect();
    outputs.sort_unstable();
    outputs.dedup();
    let _ = crate::util::write_atomic(&keep.join(format!("{job}.outputs")), outputs.join("\n").as_bytes());
    let _ = std::fs::remove_file(keep.join(format!("{job}.building")));
}

/// Where preamble formats live: satex's cache (`cache.dir`), else the build's keep.
fn format_root(analysis: &crate::analysis::machine::Analysis, place: &Place) -> PathBuf {
    let cache = crate::caches::format::enabled_cache_dir(&analysis.settings);
    cache.map(|c| c.join("formats")).unwrap_or_else(|| place.keep())
}

/// The build files a run reads back: equal before and after a pass, the references rest.
const OWN: [&str; 16] =
    ["aux", "toc", "lof", "lot", "out", "bbl", "ind", "nav", "snm", "vrb", "gls", "acr", "nls", "loa", "lol", "thm"];
/// A build file as the next pass reads it: an `.aux` without its `\@writefile` lines for lists in
/// [`OWN`]. Those lists are compared on their own, as the pass writes them itself.
fn unread(ext: &str, text: Vec<u8>) -> Vec<u8> {
    if ext != "aux" {
        return text;
    }
    let listed = |l: &&[u8]| {
        let rest = l.strip_prefix(b"\\@writefile{".as_slice());
        let list = rest.and_then(|r| r.split(|&b| b == b'}').next());
        list.is_some_and(|e| OWN.iter().any(|o| o.as_bytes() == e))
    };
    text.split_inclusive(|&b| b == b'\n').filter(|l| !listed(l)).flatten().copied().collect()
}

/// Adds to latexmk's `.aux` hash ignore pattern the lines [`unread`] drops, on top of the rc's own.
const HASH_IGNORE: &str = r"$hash_calc_ignore_pattern{aux} = join q!|!, grep { length } ($hash_calc_ignore_pattern{aux} // q!!), q!^\\\@writefile[{]!";

/// latexmk's options to read no rc file but the user's `own`.
fn user_rc_only(own: Option<&Path>) -> Vec<String> {
    let own = own.map(|rc| ["-r".to_string(), rc.display().to_string()]);
    std::iter::once("-norc".to_string()).chain(own.into_iter().flatten()).collect()
}

/// The environment latexmk runs its passes in, where it differs from satex's: its rc files run
/// first (`ensure_path('TEXINPUTS', …)` sets the variable there).
fn latexmk_env(dir: &Path, rcs: &[String]) -> Vec<(String, String)> {
    let print = r#"print STDOUT map { "$_=$ENV{$_}\0" } sort keys %ENV; exit 0;"#;
    let out = Command::new("latexmk")
        .args(rcs)
        .args(["-e", print])
        .current_dir(dir)
        .envs(engine_env())
        .stdin(std::process::Stdio::null())
        .output();
    let out = out.map(|o| o.stdout).unwrap_or_default();
    String::from_utf8_lossy(&out)
        .split('\0')
        .filter_map(|pair| pair.split_once('='))
        .filter(|(k, v)| !k.is_empty() && std::env::var(k).ok().as_deref() != Some(*v))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// Whether a file of this extension is a build file a run reads back.
pub fn rests(ext: &str) -> bool {
    OWN.contains(&ext)
}

/// Whether `file` is one a build writes, so no source to watch.
pub fn is_build_output(file: &Path) -> bool {
    file.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        rests(e)
            || [
                "log",
                "pdf",
                "fls",
                "synctex",
                "synctex(busy)",
                "gz",
                "fmt",
                "bcf",
                "xdv",
                "dvi",
                "idx",
                "ilg",
                "blg",
                "run.xml",
            ]
            .contains(&e)
    })
}

/// An error where a file that a build of `job` writes below `at` is a link out of the project: engines write through one,
/// so a project could name a file of the user's. Beside the job's own files each chapter has an `.aux`. The state folder
/// is [`trust::claim`]'s: no link in it is a stranger's, and none is written through.
fn no_links_out(at: &Path, job: &str) -> Result<(), String> {
    let written = |p: &Path| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let own = name.strip_prefix(job).is_some_and(|rest| rest.starts_with('.')) && is_build_output(p);
        own || name.ends_with(".aux")
    };
    // deeper than chapters are kept, a walk costs more than the build saves
    let files = walkdir::WalkDir::new(at)
        .min_depth(1)
        .max_depth(3)
        .into_iter()
        .filter_entry(|e| e.file_name() != KEEP)
        .flatten()
        .filter(|e| e.path_is_symlink());
    let mut files = files.map(|e| e.into_path()).filter(|p| written(p));
    match files.find(|p| crate::project::paths::behind_link(p).is_err()) {
        Some(link) => Err(format!(
            "{} is a link out of the project, and the build would write through it: remove it, or build with `--trust`",
            link.display()
        )),
        None => Ok(()),
    }
}

/// Where satex's build keeps its formats and the stamps of its tools' inputs.
pub const KEEP: &str = trust::STATE;

/// What a one-page document's `.aux` holds without references, as latexmk seeds it: a pass that
/// reads and rewrites it is at rest. Kernels before 2020-10 (TeX Live 2019) write no `\@abspage@last`.
fn seed() -> &'static str {
    static SEED: std::sync::OnceLock<&str> = std::sync::OnceLock::new();
    SEED.get_or_init(|| {
        let ltx =
            crate::util::read_whole(crate::util::process::kpsewhich(&["latex.ltx"], None).trim()).unwrap_or_default();
        let needle = b"\\@abspage@last";
        SEEDS[usize::from(!ltx.windows(needle.len()).any(|w| w == needle))]
    })
}

/// [`seed`] of a kernel that writes `\@abspage@last`, and of an older one. Which it is takes a `kpsewhich`, half an
/// edit's build: a build that finds an `.aux` asks only whether it is one of them.
const SEEDS: [&str; 2] = ["\\relax \n\\gdef \\@abspage@last{1}\n", "\\relax \n"];

/// The PDF of the pages a `program` that writes none left beside `log`: XeTeX's `.xdv`, a DVI of pTeX's formats.
fn drive(program: &str, log: &Path, dir: &Path) -> Result<Option<std::process::ExitStatus>, String> {
    let (driver, pages) = match program {
        "xelatex" | "xetex" => ("xdvipdfmx", log.with_extension("xdv")),
        _ if crate::project::config::Engine::writes_dvi(program) => ("dvipdfmx", log.with_extension("dvi")),
        _ => return Ok(None),
    };
    if !pages.is_file() {
        return Ok(None);
    }
    let pdf = log.with_extension("pdf").display().to_string();
    let args: &[&str] = if driver == "xdvipdfmx" { &["-q", "-E", "-o", &pdf] } else { &["-q", "-o", &pdf] };
    build(driver, args, &pages.display().to_string(), dir).map(Some)
}

/// satex's own build in `at`: engine passes until the build files rest (at most `passes`), with
/// BibTeX, Biber and makeindex where their inputs changed. The preamble is read from a format
/// dumped once per preamble. An `.aux`-less build starts from [`seed`]. SyncTeX is compressed
/// beside the pass ([`follow`]). With `warm`, a pass goes to the warm engine the last build left
/// waiting (`warm.rs`), and this build leaves one for the next. Inputs as the last rested build
/// left them run no pass (`current`). With `memoize`, the externs are extracted here where the
/// document may load it (`plugins::memoize`). Gives the status and the dump's log.
#[allow(clippy::too_many_arguments)]
fn own(
    program: &str,
    latex: bool,
    source: &str,
    file: &str,
    job: &str,
    dir: &Path,
    at: &Path,
    c: &crate::project::config::CompileConfig,
    warm: bool,
    store: &Path,
    trusted: bool,
) -> Result<(std::process::ExitStatus, String), String> {
    let (passes, clock, memoize) = (c.passes, c.clock.as_str(), c.memoize);
    let started = std::time::Instant::now();
    let keep = at.join(KEEP);
    std::fs::create_dir_all(&keep).map_err(|e| format!("cannot create {}: {e}", keep.display()))?;
    let mut args = vec!["-interaction=nonstopmode".to_string(), "-file-line-error".into(), SYNCTEX.into()];
    // the .fls names every file a pass reads and writes, for `current`
    args.push("-recorder".into());
    // XeTeX hands pages to xdvipdfmx, which waits for none while a pass runs (a third to half of
    // it). Passes keep the pages; the driver runs once after the last, as latexmk does.
    if matches!(program, "xelatex" | "xetex") {
        args.push("-no-pdf".into());
    }
    if at != dir {
        args.push(format!("-output-directory={}", at.display()));
    }
    // memoize's option goes before the file, as latexmk's -usepretex does. A dumped preamble
    // would not read it, so passes read the preamble themselves. pdfTeX reads a `%&format` line
    // only from the file it is given.
    let fls = at.join(format!("{job}.fls"));
    let memoize = memoize && !source.starts_with("%&");
    // the document's own memoize, or memoize the build loads where pictures gain (`auto`), marked in the mark file
    let mark = keep.join(format!("{job}.memoize"));
    let log = at.join(format!("{job}.log"));
    let own = crate::plugins::memoize::may_load(source, &log) && !(mark.is_file() && !source.contains("memoize"));
    let pictures = match memoize && program == "pdflatex" && !own {
        true => crate::plugins::memoize::auto(source, &dir.join(file), &fls, dir, c.memoize_pictures),
        false => None,
    };
    // memoize gains only if its pictures cost less than its own work: the mark's timings with and
    // without it decide; without it first
    let timed = |with: bool| -> Option<u64> {
        let text = crate::util::read_to_string(&mark).ok()?;
        text.lines().find_map(|l| l.strip_prefix(if with { "with " } else { "without " })?.parse().ok())
    };
    let slower = timed(true).zip(timed(false)).is_some_and(|(with, without)| with >= without);
    let tried = pictures.is_some();
    let pictures = pictures.filter(|_| !slower && timed(false).is_some());
    if !tried {
        let _ = std::fs::remove_file(&mark);
    }
    let memoize = memoize && (pictures.is_some() || own);
    // engine snapshots (cli::snap) take the warm engine's place
    let snaps = cfg!(target_os = "linux")
        && latex
        && !memoize
        && c.snapshots != "off"
        && snap_fits(source, file, c.snapshot_lines);
    let warm = warm && !snaps;
    // a warm engine reads a pipe in the main file's stead (Linux only, cli::warm); elsewhere the pass reads the file
    #[cfg(target_os = "linux")]
    let (main, piped) = (file, super::warm::pipe(&keep, file).display().to_string());
    #[cfg(not(target_os = "linux"))]
    let (main, piped) = (file, file.to_string());
    let given = |file: &str| match memoize {
        true => format!(
            "{}{}\\input{{{file}}}",
            crate::plugins::memoize::PRETEX,
            if pictures.is_some() { crate::plugins::memoize::LOAD } else { "" }
        ),
        false => file.to_string(),
    };
    let (pretex, piped_arg) = (given(file), given(&piped));
    let file = pretex.as_str();
    if memoize {
        args.push(format!("-jobname={job}"));
    }
    // why no format is dumped, where none is
    let none = match () {
        _ if !latex => Some("plain TeX"),
        _ if program != "pdflatex" => Some(program),
        _ if memoize => Some("memoize option"),
        _ if source.starts_with("%&") => Some("%& line"),
        _ => None,
    };
    let mut dump = if none.is_none() { Dump::of(source, file, job, dir, store, false) } else { None };
    if let Some(d) = dump.as_mut() {
        d.timeout = c.format_timeout.into();
        d.env = lock(&PATHS).iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    }
    let pointer = keep.join(format!("{job}.format"));
    let _ = match &dump {
        Some(d) => crate::util::write_atomic(&pointer, d.fmt.display().to_string().as_bytes()),
        None => std::fs::remove_file(&pointer),
    };
    let formats = |args: &[String]| args.iter().any(|a| a.starts_with("-fmt="));
    // the program's name only under an output directory: without one, the recorder's first file
    // lands beside the format, where a warm engine's stays out of the stamped directories
    let named = (at != dir).then_some(PROGNAME);
    let read = |ext: &str| crate::util::read_whole(at.join(format!("{job}.{ext}"))).unwrap_or_default();
    let rested = || -> Vec<Vec<u8>> { OWN.iter().map(|e| unread(e, read(e))).collect() };
    // Build files the last pass read (`.fls`). latexmk reruns only for changes to those, so an
    // unread `.toc` lets the build rest.
    let read_back = || -> Vec<bool> {
        let fls = String::from_utf8_lossy(&read("fls")).into_owned();
        let inputs: Vec<&str> = fls.lines().filter_map(|l| l.strip_prefix("INPUT ")).collect();
        OWN.iter().map(|e| inputs.iter().any(|i| i.ends_with(&format!("{job}.{e}")))).collect()
    };
    let board = Board::new();
    // a changed .bib reruns BibTeX first: its new .bbl is a changed input
    let (mut tooled, mut tool_failures, mut tool_broke) = tools(job, dir, at, &keep, trusted)?;
    let done = keep.join(format!("{job}.done"));
    // a pass reads the same from the format as from the preamble: the format is no part of the key
    let way = format!("{:016x}", format_way());
    let head = format!("{}\n", [program, &args.join(" "), file, &clock_key(clock), &way].join("\t"));
    #[cfg(unix)]
    let kept = current(&done, &head);
    #[cfg(unix)]
    if let Err(why) = &kept
        && VERBOSE.get() >= 3
    {
        eprintln!("satex: built again: {why}");
    }
    #[cfg(unix)]
    if let Ok(raw) = kept {
        let secs = started.elapsed().as_secs_f64();
        board.tell("done", &format!("up to date, nothing it reads changed ({secs:.2} s)"));
        let read = crate::util::read_to_string(&done).is_ok_and(|key| key.contains(".fmt\t"));
        let dumped = dump.filter(|_| read).map(|d| d.said()).unwrap_or_default();
        let status = std::os::unix::process::ExitStatusExt::from_raw(raw);
        return Ok((failing(status, tool_broke), said_by_tools(dumped, &tool_failures)));
    }
    let _ = std::fs::remove_file(&done);
    // kpathsea's databases and search path, asked while the passes run
    let ask = |args: &[&str]| {
        Command::new("kpsewhich").args(args).envs(engine_env()).stdout(std::process::Stdio::piped()).spawn().ok()
    };
    let asked = [ask(&["-all", "ls-R"]), ask(&["-show-path=tex"])];
    let aux = at.join(format!("{job}.aux"));
    // the link itself: a dangling one is no missing file
    if latex && aux.symlink_metadata().is_err() {
        crate::util::write_atomic(&aux, seed().as_ref()).map_err(|e| format!("{}: {e}", aux.display()))?;
    }
    let mut was = rested();
    // the last build's pass count is the estimate; a build with no `.aux` of its own takes two or more
    let counted = keep.join(format!("{job}.passes"));
    let last: Option<u32> = crate::util::read_to_string(&counted).ok().and_then(|t| t.trim().parse().ok());
    let fresh = crate::util::read_whole(&aux).is_ok_and(|t| SEEDS.iter().any(|s| t == s.as_bytes()));
    let estimate = match last {
        Some(0..=1) if !fresh => "~1 pass".to_string(),
        Some(n) if !fresh => format!("~{n} passes"),
        _ => "~2 passes (first build)".to_string(),
    };
    let plan = format!("{program} {main}, {estimate} (max {passes})");
    board.fresh("plan", &plan);
    let memo_text = match pictures {
        Some(n) => format!("memoize: auto, {n} TikZ pictures"),
        None if memoize => "memoize externs".into(),
        None if tried && slower => "memoize: off, slower here".into(),
        None => String::new(),
    };
    let speedups: Vec<&str> =
        [(warm, "warm engine"), (snaps, "snapshots"), (!memo_text.is_empty(), memo_text.as_str())]
            .iter()
            .filter_map(|(on, what)| on.then_some(*what))
            .collect();
    if !speedups.is_empty() {
        board.fresh("speedups", &speedups.join(", "));
    }
    // a stale format is dumped aside: the passes read the preamble until it is there
    let format = match &dump {
        None => format!("none ({})", none.unwrap_or("no preamble")),
        Some(d) => d.state(),
    };
    board.fresh("format", &format);
    prune(store, c.formats, dump.as_ref().and_then(|d| d.fmt.parent()));
    let warm_text = if warm { "warm engine" } else { "" };
    super::board::set(|v| (v.plan, v.format, v.warm, v.memoize) = (plan, format, warm_text.into(), memo_text));
    for t in tooled.drain(..) {
        board.say("tools", &t);
    }
    let stats_path = keep.join(format!("{job}.stats"));
    let (last_stats, mut stats) = (super::board::Stats::load(&stats_path), Vec::new());
    super::board::previous(last_stats.clone());
    let (mut status, mut ran, mut rest) = (None, 0, false);
    let command = |args: &[String]| -> Vec<String> {
        // web2c opens its input once to look for a `%&format` line; that open would take the pipe's
        // text and TeX would wait for more. Our documents have no such line (`Dump::of`), so the look is told off.
        let last = ["-no-parse-first-line", piped_arg.as_str()];
        let words = [program].into_iter().chain(args.iter().map(String::as_str)).chain(last);
        words.map(str::to_string).collect()
    };
    let mut formatted = false;
    for _ in 0..passes.max(1) {
        ran += 1;
        let pass_started = std::time::Instant::now();
        let log_before = file_stamp(&at.join(format!("{job}.log")));
        if let Some(d) = dump.as_ref().filter(|d| !formats(&args) && d.usable()) {
            args.extend(named.iter().map(|p| p.to_string()).chain([format!("-fmt={}", d.linked(&keep).display())]));
        }
        formatted = formats(&args);
        super::board::pass_started(ran, super::board::Stats::like(&last_stats, ran as usize, formatted));
        let pass_args: Vec<&str> = args.iter().map(String::as_str).collect();
        // the SyncTeX data names its inputs by their whole path
        let whole =
            |name: &str| format!("{}/./{name}", dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf()).display());
        let followed = follow(at, job, &keep, warm.then(|| (piped.clone(), whole(main))));
        let snapped = snaps.then(|| snapped(program, &args, &keep, dir, at, main, job, c)).flatten();
        let ran_warm = snapped
            .is_none()
            .then(|| warmed(warm && formatted, &keep, dir, &command(&args), main, &at.join(format!("{job}.log"))))
            .flatten();
        if ran_warm.is_some() {
            // the engine's name for its input is the main file's, as a fresh pass writes it: the log's
            // command line has the name as given, without the `./` of an opened file
            let given = (format!("**{piped}"), format!(" %&-line parsing enabled.\n**{main}"));
            for (ext, name) in [("log", format!("./{main}")), ("fls", main.to_string())] {
                let path = at.join(format!("{job}.{ext}"));
                let text = crate::util::read_whole(&path).unwrap_or_default();
                let text = replaced(&text, given.0.as_bytes(), given.1.as_bytes());
                let _ = crate::util::write_atomic(&path, &replaced(&text, piped.as_bytes(), name.as_bytes()));
            }
        }
        let ran_pass = match (snapped.as_ref().map(|s| s.0), ran_warm) {
            (Some(status), _) | (_, Some(status)) => Ok(status),
            _ => build(program, &pass_args, file, dir),
        };
        followed.finish();
        stats.push(super::board::pass_ended(formatted));
        status = Some(ran_pass?);
        let failures;
        (tooled, failures, tool_broke) = tools(job, dir, at, &keep, trusted)?;
        tool_failures = failures;
        // an extern made now leaves its page in this pass's PDF: one more pass drops it
        let mut extracted = false;
        for (args, script, extern_) in crate::plugins::memoize::extractions(job, at).into_iter().filter(|_| memoize) {
            build("pdftex", &args.each_ref().map(String::as_str), &script, at)?;
            extracted |= at.join(extern_).is_file();
        }
        let now = rested();
        let log = String::from_utf8_lossy(&read("log")).into_owned();
        // mylatexformat replays the preamble's \openout at \begin{document}, which can break there
        // (an \openout under \if, glossaries' \makeglossaries) where a plain run does not. The format
        // is then unusable and the pass runs again on the preamble. A body that breaks where an
        // empty pass does not also refuses the format. A pass that wrote no log ended as the engine
        // read the format: the same holds.
        let silent = file_stamp(&at.join(format!("{job}.log"))) == log_before;
        if let Some(d) = dump.take_if(|_| formatted && (silent || log.contains(BROKEN))) {
            d.refuse();
            args.retain(|a| !a.starts_with("-fmt=") && a != PROGNAME);
            continue;
        }
        // one not there before the pass may be read by the next (a first `.toc`)
        let back = read_back();
        let moved: Vec<String> = (OWN.iter().zip(&back).zip(now.iter().zip(&was)))
            .filter(|((_, read), (n, w))| n != w && (**read || w.is_empty()))
            .map(|((e, _), _)| format!("{job}.{e}"))
            .collect();
        let asked = log.contains("Rerun to get") || log.contains("Label(s) may have changed");
        let resumed = snapped.as_ref().and_then(|s| s.1.clone());
        let how = [(ran_warm.is_some(), "warm"), (formatted, "format"), (!formatted, "full preamble")];
        let how: Vec<&str> = how.iter().filter(|h| h.0).map(|h| h.1).chain(resumed.as_deref()).collect();
        let failed = status.is_some_and(|s| !s.success());
        let why = match (extracted, moved.is_empty(), asked) {
            (true, ..) => "rerun: memoize externs".to_string(),
            (_, false, _) => format!("rerun: {} changed", moved.join(", ")),
            (_, true, true) => "rerun: log asks".to_string(),
            _ if failed => "failed".to_string(),
            _ => "settled".to_string(),
        };
        let how = how.join(", ");
        board.say(&format!("pass {ran}"), &format!("{:.2} s, {how}, {why}", pass_started.elapsed().as_secs_f64()));
        super::board::set(|v| {
            if let Some(p) = v.passes.last_mut() {
                (p.how, p.why) = (how, why);
            }
        });
        for t in tooled.drain(..) {
            board.say("tools", &t);
        }
        if !extracted && moved.is_empty() && !asked {
            rest = true;
            break;
        }
        was = now;
    }
    if !trusted && glossary_style(&String::from_utf8_lossy(&read("aux"))).is_some_and(|s| s.ends_with(".xdy")) {
        untrusted("xindy");
    }
    let mut status = status.ok_or("no pass ran")?;
    if let Some(driven) = drive(program, &at.join(format!("{job}.log")), dir)?.filter(|_| status.success()) {
        status = driven;
    }
    // the next build's passes read the format when it is there by now: its warm engine too
    if let Some(d) = dump.as_ref().filter(|d| !formats(&args) && d.usable()) {
        args.extend(named.iter().map(|p| p.to_string()).chain([format!("-fmt={}", d.linked(&keep).display())]));
    }
    #[cfg(unix)]
    let read_fmt = dump.as_ref().filter(|_| formatted).map(|d| d.fmt.clone());
    let dumped = dump.filter(|_| formatted).map(|d| d.said()).unwrap_or_default();
    // waited for also when unused: a long-lived `satex gui` keeps no zombies
    let [databases, path] = asked.map(|c| c.and_then(|c| c.wait_with_output().ok()).map(|o| o.stdout));
    let [databases, path] = [databases, path].map(|o| String::from_utf8_lossy(&o.unwrap_or_default()).into_owned());
    // only a build that rested gives what its next one would, failed or not: what it read is its key
    #[cfg(unix)]
    if rest {
        let raw = std::os::unix::process::ExitStatusExt::into_raw(status);
        let read = reads(dir, at, job, &keep, read_fmt.as_deref(), &databases, &path);
        let _ = crate::util::write_atomic(&done, format!("{head}{raw}\n{read}").as_bytes());
    }
    #[cfg(not(unix))]
    let _ = (rest, head, databases, path, clock);
    let secs = started.elapsed().as_secs_f64();
    let _ = crate::util::write_atomic(&counted, ran.to_string().as_bytes());
    super::board::Stats::store(&stats_path, &stats);
    // a candidate's settled one-pass time, by whether memoize was loaded
    if tried
        && rest
        && ran == 1
        && let Some(pass) = stats.last()
    {
        let with = pictures.is_some();
        let other =
            timed(!with).map(|t| format!("{} {t}\n", if with { "without" } else { "with" })).unwrap_or_default();
        let now = format!("{} {}\n", if with { "with" } else { "without" }, pass.millis);
        let _ = crate::util::write_atomic(&mark, (other + &now).as_bytes());
    }
    let settled = match (status.success(), rest) {
        (false, _) => "failed",
        (true, true) => "settled",
        _ => "pass limit hit, references may be stale (compile.passes)",
    };
    board.tell("done", &format!("{ran} pass{} in {secs:.2} s, {settled}", if ran == 1 { "" } else { "es" }));
    #[cfg(not(target_os = "linux"))]
    let _ = (warm, command);
    // only on a format: that is the start a warm engine saves, and the document has no `%&` line then
    #[cfg(target_os = "linux")]
    if warm && formats(&args) {
        let held = super::warm::start(&keep, dir, &command(&args), main, &borrowed(&engine_env()));
        if let Some(seconds) = held {
            match board.tty {
                true => {
                    board.fresh("warm", "engine kept warm");
                    super::board::set(|v| v.warm = format!("warm engine ready ({seconds} s)"));
                }
                false => eprintln!("satex: a pdfTeX waits {seconds} s for the next build, then ends (compile.warm)"),
            }
        }
    }
    Ok((failing(status, tool_broke), said_by_tools(dumped, &tool_failures)))
}

/// A build whose tool failed fails, as a TeX error does: its PDF is not what the sources mean.
fn failing(status: std::process::ExitStatus, broke: bool) -> std::process::ExitStatus {
    if !(broke && status.success()) {
        return status;
    }
    #[cfg(unix)]
    let failed = std::os::unix::process::ExitStatusExt::from_raw(1 << 8);
    #[cfg(not(unix))]
    let failed = std::os::windows::process::ExitStatusExt::from_raw(1);
    failed
}

/// Appends what each tool said, so a missing Biber or a broken `.bib` is a build finding in every output format.
fn said_by_tools(mut said: String, failures: &[String]) -> String {
    for f in failures {
        said.push_str(&format!("\n{f}\n"));
    }
    said
}

#[cfg(target_os = "linux")]
fn snap_fits(source: &str, file: &str, lines: usize) -> bool {
    super::snap::fits(source, file, lines)
}
#[cfg(not(target_os = "linux"))]
fn snap_fits(_: &str, _: &str, _: usize) -> bool {
    false
}

/// A pass of `program` with `args` through engine snapshots (`cli::snap`): its status and the
/// snapshot it resumed. None where they cannot run.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
fn snapped(
    program: &str,
    args: &[String],
    keep: &Path,
    dir: &Path,
    at: &Path,
    file: &str,
    job: &str,
    c: &crate::project::config::CompileConfig,
) -> Option<(std::process::ExitStatus, Option<String>)> {
    #[cfg(target_os = "linux")]
    {
        let command: Vec<String> = [program.to_string()].into_iter().chain(args.iter().cloned()).collect();
        let (grain, hours) = (c.snapshots.as_str(), c.snapshot_hours);
        let (lines, holders, memory) = (c.snapshot_lines, c.snapshot_holders, c.snapshot_memory);
        let env = engine_env();
        let pass = super::snap::Pass {
            keep,
            dir,
            at,
            command: &command,
            file,
            job,
            grain,
            hours,
            lines,
            holders,
            memory,
            env: &borrowed(&env),
        };
        let echo = !std::io::IsTerminal::is_terminal(&std::io::stderr());
        let held = std::sync::Mutex::new(Vec::new());
        let out = |b: &[u8]| {
            super::board::feed(b);
            if echo {
                super::board::echo(&mut lock(&held), b);
            }
        };
        let start =
            || _ = say_command(&Board::new(), program, &args.iter().map(String::as_str).collect::<Vec<_>>(), file);
        let ran = super::snap::run(&pass, &start, &out)?;
        return Some((
            ran.status,
            ran.resumed.map(|(k, n)| format!("resumed at snapshot {k}/{n} (its clock, same {grain})")),
        ));
    }
    #[allow(unreachable_code)]
    None
}

/// Whether the engine or kpathsea reads the variable `key`: TeX's own, and every lowercase one
/// (it overrides a `texmf.cnf` setting of its name).
pub(super) fn read_by_tex(key: &str) -> bool {
    ["TEX", "BIB", "BST", "KPSE", "MF", "SOURCE_DATE"].iter().any(|p| key.contains(p))
        || key.starts_with(|c: char| c.is_ascii_lowercase())
}

/// What tells this build from the last besides files: the environment TeX reads, and the clock
/// at `clock`'s grain (`compile.clock`), unless fixed.
fn clock_key(clock: &str) -> String {
    let fixed =
        std::env::var("FORCE_SOURCE_DATE").is_ok_and(|v| v == "1") && std::env::var("SOURCE_DATE_EPOCH").is_ok();
    let now = crate::util::unix_now().as_secs() / 60;
    let grain = match (fixed, clock) {
        (true, _) => "fixed".to_string(),
        (_, "day") => format!("day {}", now / (24 * 60)),
        _ => format!("minute {now}"),
    };
    format!("{grain} {}", environment(&[]))
}

/// The variables TeX reads, with `more`, as a key on disk: sealed, as a proxy's address or a token among them is no
/// one's to read who gets the folder.
pub(super) fn environment(more: &[(&str, &str)]) -> String {
    let own = std::env::vars().filter(|(k, _)| read_by_tex(k)).map(|(k, v)| format!("{k}={v}"));
    let mut env: Vec<String> = own.chain(more.iter().map(|(k, v)| format!("{k}={v}"))).collect();
    env.sort_unstable();
    trust::sealed(&env.join("\0"))
}

/// A file's key line: path, content hash and metadata ([`meta`]). A directory's: path with a slash
/// (two when `deep`) and the hash of its names, to every level if `deep` (so a looked-for missing file shows).
#[cfg(unix)]
fn stamp(path: &Path, deep: bool) -> String {
    let meta = std::fs::metadata(path);
    // a pipe or device gives other bytes each read: its line never holds again
    if meta.as_ref().is_ok_and(|m| !m.is_file() && !m.is_dir()) {
        return format!("{}\t{:?}\n", path.display(), std::time::SystemTime::now());
    }
    if !meta.as_ref().is_ok_and(|m| m.is_dir()) {
        let said = meta.as_ref().map(|m| format!("\t{}", self::meta(m))).unwrap_or_default();
        return format!(
            "{}\t{:016x}{said}\n",
            path.display(),
            bytes_hash(&crate::util::read_whole(path).unwrap_or_default())
        );
    }
    fn names(dir: &Path, deep: bool, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            // satex's own files and the history move with every build or commit
            if name == KEEP || name == ".git" {
                continue;
            }
            out.push(e.path().display().to_string());
            if deep && e.file_type().is_ok_and(|t| t.is_dir()) {
                names(&e.path(), deep, out);
            }
        }
    }
    let mut out = Vec::new();
    names(path, deep, &mut out);
    out.sort_unstable();
    format!("{}{}\t{:016x}\n", path.display(), if deep { "//" } else { "/" }, bytes_hash(out.join("\n").as_bytes()))
}

/// The key of the build just run: every file its last pass read or wrote (`-recorder`), the
/// format's dump when that pass read the format (`fmt`), the directories outside `dir` they lie in,
/// `dir` and the search path's disk directories to every level, and kpathsea's `ls-R` databases.
/// A file found nowhere would show there.
#[cfg(unix)]
fn reads(dir: &Path, at: &Path, job: &str, keep: &Path, fmt: Option<&Path>, databases: &str, path: &str) -> String {
    // the dump's only when the pass read the format: one dumped aside is still being written
    let fls = [Some(at.join(format!("{job}.fls"))), fmt.map(|f| PathBuf::from(format!("{}.fls", f.display())))];
    let store = fmt.and_then(Path::parent).unwrap_or(keep);
    let text: String = fls.iter().flatten().map(|f| crate::util::read_to_string(f).unwrap_or_default()).collect();
    let mut files: Vec<PathBuf> = text
        .lines()
        .filter_map(|l| l.strip_prefix("INPUT ").or_else(|| l.strip_prefix("OUTPUT ")))
        .map(|p| dir.join(p))
        .filter(|p| !(p.starts_with(keep) || p.starts_with(store)) || p.extension().is_some_and(|e| e == "fmt"))
        .collect();
    files.extend(databases.lines().filter(|l| !l.is_empty()).map(PathBuf::from));
    // the PDF too, where a driver wrote it after the pass: a build without it is not the last one's
    files.push(at.join(format!("{job}.pdf")));
    files.sort_unstable();
    files.dedup();
    let root = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let mut dirs: Vec<PathBuf> = files
        .iter()
        .filter_map(|f| f.canonicalize().ok()?.parent().map(Path::to_path_buf))
        // the format's own directory is read by no search: its `.fmt` is named whole (`-fmt=`)
        .filter(|d| !d.starts_with(&root) && !store.canonicalize().is_ok_and(|s| *d == s))
        .collect();
    dirs.sort_unstable();
    dirs.dedup();
    let mut key: String = files.iter().map(|f| stamp(f, false)).collect();
    key.extend(dirs.iter().map(|d| stamp(d, false)));
    key.extend([root].into_iter().chain(searched(dir, path)).map(|d| stamp(&d, true)));
    key
}

/// The status of the build whose key in `done` still holds: head `head`, every stamp unchanged.
/// Else what parts this build from it.
#[cfg(unix)]
fn current(done: &Path, head: &str) -> Result<i32, String> {
    let none = || "no settled build is recorded".to_string();
    let key = crate::util::read_to_string(done).map_err(|_| none())?;
    let (was, rest) = key.split_once('\n').ok_or_else(none)?;
    if was != head.trim_end_matches('\n') {
        return Err(format!("{} changed", parted(was, head.trim_end_matches('\n'))));
    }
    let (raw, rest) = rest.split_once('\n').ok_or_else(none)?;
    let written = std::fs::metadata(done).and_then(|m| m.modified()).ok();
    match changed(rest, written) {
        Some(path) => Err(format!("{path} changed")),
        None => raw.parse().ok().filter(|_| !rest.is_empty()).ok_or_else(none),
    }
}

/// The first field by which the heads `was` and `now` of two keys differ.
#[cfg(unix)]
fn parted(was: &str, now: &str) -> &'static str {
    const FIELDS: [&str; 5] =
        ["the engine", "the engine's options", "the main file", "the environment TeX reads", "the engine or satex"];
    // the clock field is `GRAIN ENVIRONMENT`
    let grain = |f: &str| f.rsplit_once(' ').map(|(g, _)| g.to_string());
    let mut fields = was.split('\t').zip(now.split('\t')).enumerate();
    match fields.find(|(_, (w, n))| w != n) {
        Some((3, (w, n))) if grain(w) != grain(n) => "the clock the document may read (compile.clock)",
        Some((i, _)) => FIELDS.get(i).unwrap_or(&"the build"),
        None => "the build",
    }
}

/// A file's identity and change marks: device, inode, size, modification and change times in
/// nanoseconds. Equal marks and an old enough change mean equal contents (git's index rule).
#[cfg(unix)]
fn meta(m: &std::fs::Metadata) -> String {
    use std::os::unix::fs::MetadataExt;
    let ns = |s: i64, n: i64| s as i128 * 1_000_000_000 + n as i128;
    format!("{}:{}:{}:{}:{}", m.dev(), m.ino(), m.size(), ns(m.mtime(), m.mtime_nsec()), ns(m.ctime(), m.ctime_nsec()))
}

/// Whether every line of a key (`stamp`) stamps as it did, `written` when the key was.
#[cfg(unix)]
fn holds(key: &str, written: Option<std::time::SystemTime>) -> bool {
    !key.is_empty() && changed(key, written).is_none()
}

/// The path of the first line of `key` that no longer stamps as it did.
#[cfg(unix)]
fn changed(key: &str, written: Option<std::time::SystemTime>) -> Option<&str> {
    let gone = key.lines().find(|l| !stamps_so(l, written));
    gone.map(|l| l.split('\t').next().unwrap_or_default())
}

/// Whether the line `l` of a key written at `written` stamps as it did.
#[cfg(unix)]
fn stamps_so(l: &str, written: Option<std::time::SystemTime>) -> bool {
    let path = l.split('\t').next().unwrap_or_default();
    // unchanged metadata holds, unless the file may have changed within the clock's grain
    // after the stamp (git's racy rule): then its hash decides
    if let [_, sum, was] = l.split('\t').collect::<Vec<_>>()[..] {
        let now = std::fs::metadata(path);
        let racy = |m: &std::fs::Metadata| {
            let at = m.modified().ok().zip(written);
            at.is_none_or(|(at, written)| at + std::time::Duration::from_secs(2) > written)
        };
        if now.as_ref().is_ok_and(|m| m.is_file() && meta(m) == was && !racy(m)) {
            return true;
        }
        let again = stamp(Path::new(path), false);
        return again.split('\t').nth(1).map(|h| h.trim_end()) == Some(sum);
    }
    let (path, deep) = match path.strip_suffix("//") {
        Some(d) => (d, true),
        None => (path.strip_suffix('/').unwrap_or(path), false),
    };
    stamp(Path::new(path), deep) == format!("{l}\n")
}

/// The pass `command` by the warm engine (`warm.rs`), named on stderr as a run is.
#[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
fn warmed(
    warm: bool,
    keep: &Path,
    dir: &Path,
    command: &[String],
    file: &str,
    log: &Path,
) -> Option<std::process::ExitStatus> {
    #[cfg(target_os = "linux")]
    if warm {
        // the engine writes its terminal to a file of the keep: followed, as a fresh one's pipe is
        let out = keep.join("warm/out");
        let from = std::fs::metadata(&out).map_or(0, |m| m.len());
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let tail = std::thread::spawn({
            let done = done.clone();
            move || {
                use std::io::{Read, Seek};
                let Ok(mut f) = crate::util::open(&out) else { return };
                let _ = f.seek(std::io::SeekFrom::Start(from));
                let mut chunk = [0u8; 4096];
                loop {
                    let last = done.load(std::sync::atomic::Ordering::SeqCst);
                    match f.read(&mut chunk) {
                        Ok(n @ 1..) => super::board::feed(&chunk[..n]),
                        _ if last => return,
                        _ => std::thread::sleep(std::time::Duration::from_millis(30)),
                    }
                }
            }
        });
        let status = super::warm::take(keep, dir, command, file, log, &borrowed(&engine_env()));
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = tail.join();
        let status = status?;
        if !std::io::IsTerminal::is_terminal(&std::io::stderr()) {
            eprintln!("$ {} (warm)", crate::util::one_line(&command.join(" ")));
        }
        return Some(status);
    }
    None
}

thread_local! {
    /// Whether this build's steps have their own lines, so the engine's output stays in its log.
    static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The `-v`s of this build.
    static VERBOSE: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// The search paths this build gives its engines and tools ([`crate::project::paths::VARIABLES`]).
static PATHS: std::sync::Mutex<Vec<(&'static str, String)>> = std::sync::Mutex::new(Vec::new());

#[cfg(target_os = "linux")]
fn borrowed<'a>(env: &'a [(&'static str, String)]) -> Vec<(&'a str, &'a str)> {
    env.iter().map(|(k, v)| (*k, v.as_str())).collect()
}

/// `PATH` with `bin` before it.
fn with_bin(bin: &Path) -> Option<String> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs = std::iter::once(bin.to_path_buf()).chain(std::env::split_paths(&path));
    std::env::join_paths(dirs).ok()?.into_string().ok()
}

/// What satex sets in the environment of each engine and tool.
fn engine_env() -> Vec<(&'static str, String)> {
    std::iter::once((PRINT_LINE.0, PRINT_LINE.1.to_string())).chain(lock(&PATHS).iter().cloned()).collect()
}

/// Unwrapped log lines keep paths and messages whole. BibTeX refuses 20000 and more ("3 is a bad bad").
const PRINT_LINE: (&str, &str) = ("max_print_line", "10000");

/// One tool a pass asked for: the program and its arguments, what it reads and the file it writes.
struct Tool {
    program: String,
    args: Vec<String>,
    /// What it reads, hashed into its stamp: it runs again only when this changed.
    input: String,
    /// The file it writes, in the output directory: it runs when this is missing.
    output: String,
    /// Further files it writes: it runs when one is missing.
    more: Vec<String>,
}

/// The style file glossaries names in the `.aux`: xindy's (`.xdy`, a Lisp program) or makeindex's.
fn glossary_style(aux: &str) -> Option<&str> {
    aux.lines().find_map(|l| l.strip_prefix("\\@istfilename{")?.strip_suffix('}'))
}

/// The databases bib2gls reads for the resources `aux` names, and the files it writes for them. A line is
/// `\glsxtr@resource{options}{name}`: the databases are the option `src`, else `name`.
fn bib2gls_resources(aux: &str) -> (Vec<&str>, Vec<String>) {
    // a leading `{…}` group and what follows it
    fn group(text: &str) -> Option<(&str, &str)> {
        let mut depth = 0;
        for (i, b) in text.bytes().enumerate() {
            match b {
                b'{' => depth += 1,
                b'}' if depth == 1 => return Some((&text[1..i], &text[i + 1..])),
                b'}' => depth -= 1,
                _ if depth == 0 => return None,
                _ => {}
            }
        }
        None
    }
    let (mut sources, mut outputs) = (Vec::new(), Vec::new());
    for line in aux.lines().filter_map(|l| l.strip_prefix("\\glsxtr@resource")) {
        let Some((options, rest)) = group(line) else { continue };
        let Some((name, _)) = group(rest) else { continue };
        outputs.push(format!("{name}.glstex"));
        // the value of the last `src`, commas inside braces being its own
        let (mut depth, mut from, mut src) = (0, 0, None);
        for (i, b) in options.bytes().chain(*b",").enumerate() {
            match b {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                b',' if depth == 0 => {
                    if let Some((key, value)) = options[from..i].split_once('=')
                        && key.trim() == "src"
                    {
                        src = Some(value.trim());
                    }
                    from = i + 1;
                }
                _ => {}
            }
        }
        let src = src.map(|v| group(v).map_or(v, |g| g.0));
        sources.extend(src.unwrap_or(name).split(',').map(str::trim).filter(|s| !s.is_empty()));
    }
    (sources, outputs)
}

/// The tools the last pass asked for: BibTeX per `.aux` naming databases (multibib, bibunits) or
/// Biber, makeindex per index (imakeidx, index), nomencl's makeindex, makeglossaries and bib2gls.
/// Each runs where its input changed or its output is missing. Due tools run at once; their output
/// is shown after, in this order.
/// What ran, and each tool's failure (missing, or a non-zero exit) as an error of TeX's form, plus
/// BibTeX's and biber's messages about the databases at their places ([`placed`]): the failed tool's
/// stamp is not written, but its failure is kept under the input's hash: it is not run again until
/// the input changes. The last value says a tool failed (the build fails with it).
fn tools(
    job: &str,
    dir: &Path,
    at: &Path,
    keep: &Path,
    trusted: bool,
) -> Result<(Vec<String>, Vec<String>, bool), String> {
    // files only: a device or a pipe an `.aux` names never ends
    let load =
        |p: PathBuf| if p.is_file() { crate::util::read_to_string(p).unwrap_or_default() } else { String::new() };
    let read = |name: &str| load(at.join(name));
    let text = |ext: &str| read(&format!("{job}.{ext}"));
    // the files a tool reads, beside the document or where kpathsea finds them: their edits rerun it
    let found = |file: String, format: &str| -> String {
        let beside = dir.join(&file);
        if beside.is_file() {
            return load(beside);
        }
        let mut search = Command::new("kpsewhich");
        search.arg(format!("-format={format}")).arg(&*crate::util::process::operand(&file));
        let out = search.envs(engine_env()).current_dir(dir).output();
        let path = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        // found relative to the folder kpsewhich ran in
        if path.is_empty() { String::new() } else { load(dir.join(path)) }
    };
    // `by` names the database to its tool ([`crate::plugins::bib::opened`])
    let bib = |by: &str, names: &mut dyn Iterator<Item = &str>| -> String {
        names.map(|n| found(crate::plugins::bib::opened(n.trim(), Some(by)), "bib")).collect()
    };
    let mut listed: Vec<String> =
        std::fs::read_dir(at).into_iter().flatten().filter_map(|e| e.ok()?.file_name().into_string().ok()).collect();
    listed.sort();
    let stems = |ext: &str| -> Vec<String> {
        // a file beside a log of its name is another job's, whose own build runs its tools
        let own = |stem: &&str| *stem == job || !listed.contains(&format!("{stem}.log"));
        listed.iter().filter_map(|n| n.strip_suffix(&format!(".{ext}"))).filter(own).map(str::to_string).collect()
    };
    let tool = |program: &str, args: &[&str], input: String, output: String| Tool {
        program: program.into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        input,
        output,
        more: Vec::new(),
    };
    let aux = text("aux");
    let bcf = text("bcf");
    let mut runs: Vec<Tool> = Vec::new();
    if bcf.is_empty() {
        // BibTeX reads the citations, databases and style an `.aux` names, and the databases
        for stem in stems("aux") {
            let aux = read(&format!("{stem}.aux"));
            if !aux.contains("\\bibdata{") {
                continue;
            }
            let cites: String = (aux.lines())
                .filter(|l| ["\\citation", "\\bibdata", "\\bibstyle"].iter().any(|p| l.starts_with(p)))
                .collect();
            let named = |p: &str| aux.lines().filter_map(|l| l.strip_prefix(p)?.strip_suffix('}')).collect::<Vec<_>>();
            let style = |n: &str| found(crate::plugins::bib::bibtex_file(n.trim(), "bst"), "bst");
            let style: String = named("\\bibstyle{").into_iter().map(style).collect();
            let data = &mut named("\\bibdata{").into_iter().flat_map(|d| d.split(','));
            let input = cites.clone() + &bib(crate::plugins::bib::BIBDATA, data) + &style;
            runs.push(tool("bibtex", &[&crate::util::process::operand(&stem)], input, format!("{stem}.bbl")));
        }
    } else {
        let sources =
            bcf.split("<bcf:datasource").skip(1).filter_map(|d| d.split_once('>')?.1.split_once('<').map(|(n, _)| n));
        let input = bcf.clone() + &bib(crate::plugins::bib::DATASOURCE, &mut { sources });
        runs.push(tool("biber", &[&crate::util::process::operand(job)], input, format!("{job}.bbl")));
    }
    for stem in stems("idx") {
        // an emptied index sets an empty one: no entry is no reason to keep the last
        runs.push(tool(
            "makeindex",
            &[&crate::util::process::operand(&stem)],
            read(&format!("{stem}.idx")),
            format!("{stem}.ind"),
        ));
    }
    // nomencl: its entries in `.nlo`, set by makeindex with its own style
    if at.join(format!("{job}.nlo")).is_file() {
        let (from, to) = (format!("{job}.nlo"), format!("{job}.nls"));
        runs.push(tool(
            "makeindex",
            &[&crate::util::process::operand(&from), "-s", "nomencl.ist", "-o", &to],
            text("nlo"),
            to.clone(),
        ));
    }
    // glossaries' `\makeglossaries` names its style in the `.aux`, the entries are in `.glo`, `.acn`, …
    let kinds = ["glo", "acn", "slo"];
    let ist = glossary_style(&aux);
    if let Some(ist) = ist.filter(|_| trusted)
        && kinds.iter().any(|k| at.join(format!("{job}.{k}")).is_file())
    {
        let glossaries = kinds.map(text).concat() + &read(ist);
        let program = ["makeglossaries", "makeglossaries-lite"]
            .into_iter()
            .find(|t| crate::project::paths::which(t).is_ok())
            .unwrap_or("makeglossaries");
        runs.push(tool(program, &[&crate::util::process::operand(job)], glossaries, format!("{job}.gls")));
    } else if let Some(ist) = ist.filter(|s| !s.ends_with(".xdy")) {
        // makeglossaries hands the names of the `.aux` to a shell: makeindex is run as it would, by satex
        let letters = aux.lines().any(|l| l == "\\@glsorder{letter}");
        // `\@newglossary{type}{glg}{gls}{glo}`: the log, what is set, the entries
        for l in aux.lines().filter_map(|l| l.strip_prefix("\\@newglossary{")?.strip_suffix('}')) {
            let [_, log, set, entries] = l.split("}{").collect::<Vec<_>>()[..] else { continue };
            // extensions, not a way out of the folder
            if [log, set, entries].iter().any(|e| !e.chars().all(char::is_alphanumeric)) {
                continue;
            }
            let [log, set, from] = [log, set, entries].map(|ext| format!("{job}.{ext}"));
            let input = read(&from);
            if input.is_empty() {
                continue;
            }
            let mut args = vec![
                crate::util::process::operand(&from),
                "-s".into(),
                ist.into(),
                "-t".into(),
                log.into(),
                "-o".into(),
            ];
            args.extend([crate::util::process::operand(&set)].into_iter().chain(letters.then(|| "-l".into())));
            let args: Vec<&str> = args.iter().map(|a| &**a).collect();
            runs.push(tool("makeindex", &args, input + &read(ist), set.clone()));
        }
    }
    // glossaries-extra's `record`: bib2gls reads the resources the `.aux` names, and their databases
    if aux.contains("\\glsxtr@resource") {
        let resources: String = aux.lines().filter(|l| l.starts_with("\\glsxtr@")).collect::<Vec<_>>().join("\n");
        let (sources, mut outputs) = bib2gls_resources(&aux);
        let input = resources.clone() + &bib(crate::plugins::bib::BIBDATA, &mut sources.into_iter());
        let first = if outputs.is_empty() { format!("{job}.glstex") } else { outputs.remove(0) };
        let mut run = tool("bib2gls", &[&crate::util::process::operand(job)], input, first);
        run.more = outputs;
        runs.push(run);
    }
    let due: Vec<_> = runs
        .into_iter()
        .map(|t| {
            let stamp = keep.join(format!("{job}.{}-{}", t.program, t.output));
            let hash = format!("{:016x}", bytes_hash(t.input.as_bytes()));
            let missing = std::iter::once(&t.output).chain(&t.more).any(|f| !at.join(f).is_file());
            let stale = missing || crate::util::read_to_string(&stamp).ok().as_deref() != Some(&hash);
            // a failure of this very input, kept by an earlier run
            let broke = crate::util::read_to_string(stamp.with_extension("failed")).ok();
            let broke = broke.filter(|b| b.starts_with(&hash)).and_then(|b| Some(b.split_once('\n')?.1.to_string()));
            let run = stale && broke.is_none();
            // the run overwrites the output, so the stamp of its earlier input goes first: a failed or cut-off run
            // leaves none
            if run {
                let _ = std::fs::remove_file(&stamp);
            }
            (t, stamp, hash, missing, run, broke)
        })
        .collect();
    let ran: Vec<Result<Ran, String>> = std::thread::scope(|scope| {
        let started: Vec<_> = (due.iter().filter(|d| d.4))
            .map(|(t, ..)| scope.spawn(move || quiet_run(&t.program, &t.args, at)))
            .collect();
        started.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("a tool's thread failed".into()))).collect()
    });
    let mut ran = ran.into_iter();
    let (mut did, mut failed, mut broken) = (Vec::new(), Vec::new(), false);
    for (t, stamp, hash, missing, stale, broke) in due {
        let name = match t.output.strip_prefix(job).is_some_and(|r| r.starts_with('.')) {
            true => t.program.clone(),
            false => format!("{} {}", t.program, t.output),
        };
        // the databases' faults, said again on a build that skips the tool: its `.blg` stays
        let (said, erred) = placed(&t.program, &t.args[0], at, dir);
        failed.extend(said);
        if let Some(why) = broke {
            did.push(format!("{name} skipped (failed on this input)"));
            broken = true;
            failed.extend((!erred).then(|| format!("! {why}.")));
            continue;
        }
        if !stale {
            did.push(format!("{name} skipped (unchanged)"));
            continue;
        }
        let (output, failure) = match ran.next().unwrap_or_else(|| Err(format!("{} did not run", t.program))) {
            Ok(out) => out,
            Err(e) => {
                did.push(format!("{name} could not run"));
                broken = true;
                failed.push(format!("! {e}."));
                continue;
            }
        };
        super::board::feed(&output);
        let board = Board::new();
        if !quiet_here(&board) {
            super::board::echo(&mut Vec::new(), &output);
        }
        if let Some(why) = failure {
            did.push(format!("{name} failed"));
            broken = true;
            let _ = crate::util::write_atomic(&stamp.with_extension("failed"), format!("{hash}\n{why}").as_bytes());
            // an error at its place says why better than the tool's last words
            failed.extend((!erred).then(|| format!("! {why}.")));
            continue;
        }
        let _ = std::fs::remove_file(stamp.with_extension("failed"));
        crate::util::write_atomic(&stamp, hash.as_ref()).map_err(|e| format!("{}: {e}", stamp.display()))?;
        did.push(format!("{name} ran ({})", if missing { "first" } else { "input changed" }));
    }
    Ok((did, failed, broken))
}

/// What BibTeX or biber wrote to `⟨stem⟩.blg` about the databases, as TeX-style log lines
/// (`file:line: message`, then `l.⟨line⟩`), and whether one is an error. BibTeX gives
/// `Repeated entry---line 16 of file refs.bib` with the cut line below (` : `) and a `Warning--` its
/// place on the next line. biber names a line of its UTF-8 copy of the data source it found last,
/// or an entry by its key. What has no place in a database is said by the build or the analysis.
fn placed(program: &str, stem: &str, at: &Path, dir: &Path) -> (Vec<String>, bool) {
    if !matches!(program, "bibtex" | "biber") {
        return (Vec::new(), false);
    }
    let blg = crate::util::read_to_string(at.join(format!("{stem}.blg"))).unwrap_or_default();
    let file = |name: &str| [at, dir].map(|d| d.join(name)).into_iter().find(|p| p.is_file());
    let (mut out, mut erred) = (Vec::new(), false);
    let mut say = |path: &Path, line: u64, error: bool, message: String, read: &str| {
        let warning = if error { "" } else { "Warning--" };
        out.push(format!("{}:{line}: {warning}{program}: {message}\nl.{line} {read}", path.display()));
        erred |= error;
    };
    let lines: Vec<&str> = blg.lines().collect();
    if program == "bibtex" {
        for (i, l) in lines.iter().enumerate() {
            let warned =
                l.strip_prefix("--line ").zip(i.checked_sub(1).and_then(|j| lines[j].strip_prefix("Warning--")));
            let Some((place, message, error)) =
                warned.map(|(p, m)| (p, m, false)).or_else(|| l.split_once("---line ").map(|(m, p)| (p, m, true)))
            else {
                continue;
            };
            let Some((n, name)) = place.split_once(" of file ") else { continue };
            let (Ok(n), Some(path)) = (n.parse(), file(name.trim())) else { continue };
            let read = lines.get(i + 1).and_then(|c| c.strip_prefix(" :")).filter(|_| error).unwrap_or_default();
            say(&path, n, error, message.to_string(), read.strip_prefix(' ').unwrap_or(read));
        }
    } else {
        let mut source: Option<(PathBuf, Vec<crate::plugins::bib::Entry>)> = None;
        for l in lines {
            if let Some((name, _)) = l.split_once("data source '").and_then(|(_, n)| n.split_once('\'')) {
                let entries =
                    |p: &PathBuf| crate::plugins::bib::entries(&crate::util::read_to_string(p).unwrap_or_default());
                source = file(name).map(|p| (p.clone(), entries(&p)));
                continue;
            }
            let (Some((path, entries)), Some((error, said))) = (
                &source,
                (l.split_once("ERROR - ").map(|s| (true, s.1)))
                    .or_else(|| l.split_once("WARN - ").map(|s| (false, s.1))),
            ) else {
                continue;
            };
            // `BibTeX subsystem: …/x.utf8, line 61, syntax error: …`, else `… in entry 'a3' …`
            let numbered = said.split_once(", line ").and_then(|(_, r)| r.split_once(", "));
            let numbered = numbered.and_then(|(n, m)| Some((n.parse().ok()?, m.trim_start_matches("warning: "))));
            let keyed = || {
                let key = ["entry '", "key '"].iter().find_map(|p| said.rsplit_once(p)?.1.split_once('\''))?.0;
                entries.iter().find(|e| e.key == key).map(|e| (u64::from(e.line), said))
            };
            if let Some((line, message)) = numbered.or_else(keyed) {
                say(path, line, error, message.to_string(), "");
            }
        }
    }
    (out, erred)
}

/// What a tool printed, and why it failed if it did.
type Ran = (Vec<u8>, Option<String>);

/// `program args` in `dir`, output kept and not shown, for tools that run side by side. A failure
/// names its first error line, else the last line.
fn quiet_run(program: &str, args: &[String], dir: &Path) -> Result<Ran, String> {
    let out = Command::new(program)
        .args(args)
        .current_dir(dir)
        .envs(engine_env())
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => format!("{program} is not installed or not on the PATH"),
            _ => format!("cannot run {program}: {e}"),
        })?;
    let board = Board::new();
    if !quiet_here(&board) {
        board.note(&format!("$ {program} {}", args.join(" ")));
    }
    let text = [out.stdout, out.stderr].concat();
    let failure = (!out.status.success()).then(|| {
        let said = String::from_utf8_lossy(&text);
        let lines: Vec<&str> = said.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        // bibtex marks each error `⟨what⟩---⟨where⟩`; `(There was 1 error message)` only counts them
        let marked = lines.iter().find(|l| program == "bibtex" && l.contains("---"));
        let error = || lines.iter().find(|l| l.to_lowercase().contains("error"));
        let why = marked.or_else(error).or(lines.last()).copied().unwrap_or("");
        format!("{program} failed ({}): {why}", out.status.code().map_or("killed".into(), |c| format!("exit {c}")))
    });
    Ok((text, failure))
}

/// A LaTeX preamble's format (mylatexformat) under the build's keep. No build waits for it: a stale
/// one is dumped aside ([`Dump::aside`]), and passes read the preamble until the format is there and
/// proven. A dump that fails, reports an error or breaks at `\begin{document}` is unusable.
#[derive(Clone)]
pub struct Dump {
    /// The format file, without its extension.
    fmt: PathBuf,
    /// The preamble's hash, the key's first line.
    head: String,
    /// The preamble, for the proof.
    preamble: String,
    main: Option<PathBuf>,
    dir: PathBuf,
    file: String,
    /// Where the formats of all projects are.
    root: PathBuf,
    /// Dumped with shell escape, as the build's engine runs: a preamble's `\\write18` runs then.
    shell: bool,
    /// The environment the dump runs in: latexmk's, where its rc sets `TEXINPUTS` (`ensure_path`).
    env: Vec<(String, String)>,
    /// What a pass that reads the preamble itself leaves ([`Dump::proven`]), run once per dump.
    plain: std::cell::OnceCell<Option<Pass>>,
    /// `compile.format_timeout`: seconds one TeX run of the dump may take, 0 none.
    timeout: u64,
}

/// How a build tells its aside dump `compile.format_timeout`.
const TIMEOUT_VAR: &str = "SATEX_FORMAT_TIMEOUT";
/// Starts of one preamble's dump that may crash before it counts as failing.
const TRIES: u32 = 3;

/// What a proof's pass left: its errors, and the characters and parameters as [`STATE`] lists them.
type Pass = (Vec<String>, Vec<String>);

/// `satex`'s first argument for [`Dump::aside`], then the directory, the main file, the job and the keep.
pub const DUMP: &str = "--compile-dump";
/// `satex`'s first argument for [`Dump::ask`], then as [`DUMP`]'s and the build's keep.
pub const FORMAT: &str = "--compile-format";
/// The engine's name beside `-fmt`. Without it web2c names the program after the format, as a whole
/// path, and the recorder's first file (`out/⟨program⟩⟨pid⟩.fls`) cannot be opened.
const PROGNAME: &str = "-progname=pdflatex";
/// What a pass's log says when it read a format of mylatexformat's.
const READ_FORMAT: &str = "(mylatexformat)Info: start reading document";

impl Dump {
    /// The format of `source`'s preamble, or None if there is none to dump. It lives in `root`,
    /// under a directory keyed by project and preamble: another never takes its place.
    fn of(source: &str, file: &str, job: &str, dir: &Path, root: &Path, shell: bool) -> Option<Dump> {
        // A comment that names `\begin{document}` ends no preamble: what follows it counts for the key.
        let preamble = &source[..crate::engine::tex::uncommented_text(source).find("\\begin{document}")?];
        // a `%&format` line picks a format of its own
        if source.starts_with("%&") {
            return None;
        }
        let head =
            format!("{:016x}{}\n", bytes_hash(preamble.as_bytes()) ^ format_way(), if shell { " shell" } else { "" });
        let main = dir.join(file).canonicalize().ok();
        let project = format!("{}/{job}", dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf()).display());
        let at = root.join(format!("{:016x}-{:016x}", bytes_hash(project.as_bytes()), bytes_hash(head.as_bytes())));
        std::fs::create_dir_all(&at).ok()?;
        let (preamble, dir, file, root) = (preamble.to_string(), dir.to_path_buf(), file.to_string(), root.into());
        let own = Dump {
            fmt: at.join(job),
            head,
            preamble,
            main,
            dir,
            file,
            root,
            shell,
            env: Vec::new(),
            plain: Default::default(),
            timeout: std::env::var(TIMEOUT_VAR).ok().and_then(|t| t.parse().ok()).unwrap_or(120),
        };
        // Another project's format of this preamble whose files are as here (a copy of this project,
        // the gui's build directory) serves as well: its key names the files in the project by
        // their place in it.
        let suffix = format!("-{:016x}", bytes_hash(own.head.as_bytes()));
        let ready = |d: &Dump| d.fresh().is_some() && d.at("fmt").is_file();
        if ready(&own) {
            return Some(own);
        }
        let other = std::fs::read_dir(&own.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path() != at && e.file_name().to_string_lossy().ends_with(&suffix))
            .map(|e| Dump { fmt: e.path().join(job), ..own.clone() })
            .find(ready);
        Some(other.unwrap_or(own))
    }

    fn key(&self) -> PathBuf {
        self.at("key")
    }

    /// The format's file of extension `ext`: appended, a job `a.b` keeps its dot.
    fn at(&self, ext: &str) -> PathBuf {
        PathBuf::from(format!("{}.{ext}", self.fmt.display()))
    }

    /// A key line: the path as the recorder wrote it (relative for the project's own files, so a
    /// copy elsewhere keeps the key) and its content hash in `dir`.
    fn stamp(dir: &Path, path: &str) -> String {
        format!("{path}\t{:016x}\n", bytes_hash(&crate::util::read_whole(dir.join(path)).unwrap_or_default()))
    }

    /// The key's lines after its head, if it is this preamble's and every file the dump read
    /// (but the main one) is unchanged.
    fn fresh(&self) -> Option<String> {
        let stored = crate::util::read_to_string(self.key()).ok()?;
        let rest = stored.strip_prefix(&self.head)?;
        let same = |l: &str| {
            // a note, not a file's line: those have a tab
            ((l.starts_with(UNUSABLE) || l.starts_with(CUT)) && !l.contains('\t'))
                || Self::stamp(&self.dir, l.split('\t').next().unwrap_or_default()) == format!("{l}\n")
        };
        rest.lines().all(same).then(|| rest.to_string())
    }

    /// Whether passes can read the format now: its key holds and no dump is writing it.
    fn usable(&self) -> bool {
        self.fresh().is_some_and(|rest| !rest.lines().any(|l| l.starts_with(UNUSABLE)))
            && self.at("fmt").is_file()
            && self.lock().is_some()
    }

    /// The dump's lock, None while a dump holds it.
    fn lock(&self) -> Option<std::fs::File> {
        super::cache::background::try_lock(&self.at("dumping")).ok().flatten()
    }

    /// The key, when it holds and its dump is done: a format, or a mark that there is none to use.
    fn done(&self) -> Option<String> {
        self.fresh().filter(|rest| self.at("fmt").is_file() || rest.contains(UNUSABLE))
    }

    /// Why no pass may read the format, when the key says so.
    fn refused(&self) -> Option<String> {
        let rest = self.fresh()?;
        let why = rest.lines().find_map(|l| l.strip_prefix(UNUSABLE))?.trim_start_matches(':').trim();
        Some(if why.is_empty() { "the dump failed".into() } else { why.to_string() })
    }

    /// The format as passes name it: a link in the keep. pdfTeX's recorder renames its file into the
    /// output directory at the job's start, which fails across file systems (a disk cache, a tmpfs
    /// project): the pass would leave no `.fls`.
    fn linked(&self, keep: &Path) -> PathBuf {
        let name = self.fmt.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let link = keep.join(format!("{name}.fmt"));
        #[cfg(unix)]
        {
            let target = self.at("fmt");
            // passes only read it: a write through the link fails, and a new dump makes the file anew
            let mode = std::fs::metadata(&target).map(|m| m.permissions());
            if let Some(mut mode) = mode.ok().filter(|m| !m.readonly()) {
                mode.set_readonly(true);
                let _ = std::fs::set_permissions(&target, mode);
            }
            if std::fs::read_link(&link).ok().as_ref() != Some(&target) {
                let _ = std::fs::remove_file(&link);
                if std::os::unix::fs::symlink(&target, &link).is_err() {
                    return self.fmt.clone();
                }
            }
            keep.join(name)
        }
        #[cfg(not(unix))]
        {
            let _ = link;
            self.fmt.clone()
        }
    }

    /// The format's state for this build, short: used, unusable and why, or being dumped (a
    /// stale one is dumped aside now).
    fn state(&self) -> String {
        if self.usable() {
            let _ = crate::util::write_atomic(&self.at("used"), b"");
            let cut = self.fresh().and_then(|rest| rest.lines().find_map(|l| Some(l.strip_prefix(CUT)?.to_string())));
            return cut
                .map_or_else(|| "used".into(), |c| format!("used, preamble {}", c.trim_start_matches(':').trim()));
        }
        if let Some(why) = self.refused() {
            return format!("unusable ({why})");
        }
        if self.start() {
            return "building in background".into();
        }
        // a dump holding its lock past its time hangs: stopped, and started again
        let (pid, since) = self.holder();
        let past = since.map(|t| t.elapsed().unwrap_or_default().as_secs());
        if self.timeout > 0 && past.is_some_and(|s| s > 4 * self.timeout) {
            #[cfg(unix)]
            if let Some(pid) = pid.filter(|&p| p > 1 && self.lock().is_none()) {
                // SAFETY: only sends a signal, to the group the dump leads (`detached`)
                unsafe { libc::killpg(pid as libc::pid_t, libc::SIGKILL) };
            }
            let _ = pid;
            // the lock is free once the killed group has ended
            for _ in 0..40 {
                if self.lock().is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            if self.start() {
                return "restarted, the last dump hung".into();
            }
        }
        match past {
            Some(s) if s >= 60 => format!("still building ({} min)", s / 60),
            _ => "still building".into(),
        }
    }

    /// The running dump's process (its group) and since when it runs, as it wrote them in its lock.
    fn holder(&self) -> (Option<u32>, Option<std::time::SystemTime>) {
        let text = crate::util::read_to_string(self.at("dumping")).unwrap_or_default();
        let mut words = text.split_whitespace().map(|w| w.parse::<u64>().ok());
        let pid = words.next().flatten().map(|p| p as u32);
        let since = words.next().flatten().map(|s| std::time::UNIX_EPOCH + std::time::Duration::from_secs(s));
        let mtime = std::fs::metadata(self.at("dumping")).and_then(|m| m.modified()).ok();
        (pid, since.or(mtime))
    }

    /// Starts a detached dump of a stale format ([`Dump::aside`]) unless one runs. Returns whether it started one.
    fn start(&self) -> bool {
        let Some(lock) = self.lock() else { return false };
        // whoever held it is gone, and its number may be another program's by now
        sign(&lock, "");
        if self.done().is_some() {
            return false;
        }
        drop(lock);
        // no key until the dump is done: one that ends early is started again. One stopped from outside (a
        // session's end, a shutdown) says nothing and is no fault of the preamble; one that crashed says why.
        let tries = crate::util::read_to_string(self.at("tries")).ok().and_then(|t| t.trim().parse::<u32>().ok());
        let crashed = std::fs::metadata(self.at("dump.err")).is_ok_and(|m| m.len() > 0);
        if crashed && tries.unwrap_or(0) >= TRIES {
            let why = format!("{UNUSABLE}: the dump crashed, see {}\n", self.at("dump.err").display());
            let _ = crate::util::write_atomic(&self.key(), format!("{}{why}", self.head).as_bytes());
            return false;
        }
        let _ = crate::util::write_atomic(&self.at("tries"), (tries.unwrap_or(0) + 1).to_string().as_bytes());
        let _ = std::fs::remove_file(self.key());
        let Ok(satex) = std::env::current_exe() else { return false };
        let job = self.fmt.file_name().unwrap_or_default();
        let mut command = super::cache::background::detached(&satex, None, true);
        command.arg(DUMP).args([self.dir.as_os_str(), self.file.as_ref(), job, self.root.as_os_str()]);
        command.args(self.shell.then_some("shell"));
        command.envs(self.env.iter().map(|(k, v)| (k, v))).env(TIMEOUT_VAR, self.timeout.to_string());
        command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null());
        let err = crate::util::fresh_log(&self.at("dump.err")).map_or_else(|_| std::process::Stdio::null(), Into::into);
        command.stderr(err);
        // reaped by a thread: a long-lived caller (`satex gui`) keeps no zombie
        let Ok(mut child) = command.spawn() else { return false };
        std::thread::spawn(move || child.wait());
        true
    }

    /// `satex --compile-dump DIR FILE JOB ROOT`: dumps and proves the format of `FILE`'s preamble,
    /// then writes its key. One at a time per job. A preamble that does not dump whole dumps its
    /// longest prefix that does (bisecting its lines, the first error's line first); passes read
    /// the rest. The first failure's log stays beside the format.
    pub fn aside(dir: &Path, file: &str, job: &str, keep: &Path, shell: bool) {
        let Ok(source) = crate::util::read_whole(dir.join(file)) else { return };
        let Some(dump) = Dump::of(&String::from_utf8_lossy(&source), file, job, dir, keep, shell) else { return };
        // a build or a pass asking for the format holds the lock a moment: wait that out
        let mut lock = None;
        for _ in 0..100 {
            lock = dump.lock();
            if lock.is_some() || dump.done().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let Some(lock) = lock.filter(|_| dump.done().is_none()) else { return };
        sign(&lock, &format!("{} {}", std::process::id(), crate::util::unix_now().as_secs()));
        let run = |program: &str, args: &[&str]| {
            let mut command = Command::new(program);
            command.args(args).current_dir(dir).env(PRINT_LINE.0, PRINT_LINE.1);
            // a run past `compile.format_timeout` hangs: stopped, and the attempt fails
            let begun = std::time::Instant::now();
            let limit = std::time::Duration::from_secs(dump.timeout);
            let stop =
                || (dump.timeout > 0 && begun.elapsed() > limit).then(|| format!("{program} ran past {limit:?}"));
            match crate::util::process::output_unless(&mut command, stop) {
                Ok(out) => out.status.success(),
                Err(e) => {
                    eprintln!("satex: {e}");
                    false
                }
            }
        };
        let whole = dump.attempt(None, &run);
        let mut note = None;
        if let Some(why) = &whole {
            let _ = crate::util::copy(dump.at("log"), dump.at("failed.log"));
            let lines = cuts(&dump.preamble);
            // try the cut before the first error's line, else bisect: prefixes that dump are downward closed
            let hint = dump.erred_at().and_then(|l| lines.iter().rposition(|&c| c as u64 <= l));
            let mut good = hint.filter(|&i| dump.attempt(Some(lines[i]), &run).is_none());
            if good.is_none() {
                let (mut lo, mut hi, mut last) = (-1isize, lines.len() as isize, None);
                while hi - lo > 1 {
                    let mid = (lo + hi) / 2;
                    last = Some(mid);
                    match dump.attempt(Some(lines[mid as usize]), &run) {
                        None => lo = mid,
                        Some(_) => hi = mid,
                    }
                }
                // the format on disk is the last attempt's
                good = (lo >= 0)
                    .then_some(lo as usize)
                    .filter(|&i| last == Some(i as isize) || dump.attempt(Some(lines[i]), &run).is_none());
            }
            note = Some(match good {
                Some(i) => format!("{CUT}: cut at line {}: {why}", lines[i]),
                None => format!("{UNUSABLE}: {why}"),
            });
        }
        let fls = crate::util::read_to_string(dump.at("fls")).unwrap_or_default();
        let mut inputs: Vec<&str> = fls.lines().filter_map(|l| l.strip_prefix("INPUT ")).collect();
        inputs.sort_unstable();
        inputs.dedup();
        let own = dump.fmt.parent().map(Path::to_path_buf).unwrap_or_default();
        inputs.retain(|p| dir.join(p).canonicalize().ok() != dump.main && !Path::new(p).starts_with(&own));
        let mut text = dump.head.clone();
        text.extend(inputs.iter().map(|p| Self::stamp(dir, p)));
        text.extend(note.map(|n| format!("{n}\n")));
        let _ = crate::util::write_atomic(&dump.key(), text.as_bytes());
        let _ = std::fs::remove_file(dump.at("tries"));
        sign(&lock, "");
    }

    /// Dumps the preamble, or its lines before `cut` (a copy ending in [`SKIP`]), and proves it.
    /// None if usable, else the log's first error.
    fn attempt(&self, cut: Option<usize>, run: &dyn Fn(&str, &[&str]) -> bool) -> Option<String> {
        let _ = std::fs::remove_file(self.at("fmt"));
        let input = match cut {
            Some(line) => {
                let copy = self.at("cut.tex");
                let head: Vec<&str> = self.preamble.split('\n').take(line - 1).collect();
                let text = format!("{}\n{}", head.join("\n"), SKIP.replace("LINES", &(line - 1).to_string()));
                crate::util::write_atomic(&copy, text.as_bytes()).ok()?;
                format!("\"{}\"", copy.display())
            }
            // a name with a space is TeX's file name only quoted
            None if self.file.contains(' ') => format!("\"{}\"", self.file),
            None => crate::util::process::operand(&self.file).into_owned(),
        };
        let out = format!("-output-directory={}", self.fmt.parent().unwrap_or(&self.root).display());
        let job = self.fmt.file_name().map(|j| j.to_string_lossy().into_owned()).unwrap_or_default();
        let name = format!("-jobname={job}");
        let ini = ["-ini", "-interaction=nonstopmode", "-file-line-error", "-recorder"];
        let shell: &[&str] = if self.shell { &["-shell-escape"] } else { &[] };
        let keep = self.at("keep.tex");
        crate::util::write_atomic(&keep, CARRY.as_ref()).ok()?;
        let keep = format!("\"{}\"", keep.display());
        let dumped =
            run("pdftex", &[&ini[..], shell, &[&out, &name, "&pdflatex", "mylatexformat.ltx", &keep, &input]].concat());
        let first = parse_log(&self.said(), &self.dir).into_iter().find(|l| l.error).map(|l| {
            let place = l.path.as_ref().and_then(|p| p.file_name()).map(|f| f.to_string_lossy().into_owned());
            let place = place.zip(l.line).map(|(f, n)| format!("{f}:{n}: ")).unwrap_or_default();
            let message: String = l.message.chars().take(72).collect();
            format!("{place}{message}")
        });
        match first {
            Some(why) => Some(why),
            None if !dumped || !self.at("fmt").is_file() => Some("dump failed, its log names no error".into()),
            None => self.proven(cut.is_some(), run).err(),
        }
    }

    /// The main file's line of the dump's first error, where it is in the main file.
    fn erred_at(&self) -> Option<u64> {
        let first = parse_log(&self.said(), &self.dir).into_iter().find(|l| l.error)?;
        (first.path?.canonicalize().ok() == self.main).then_some(first.line).flatten()
    }

    /// Whether the format reads on into a document. mylatexformat replays the preamble's `\openout`
    /// at `\begin{document}` and can break there (an `\openout` under `\if`, glossaries'
    /// `\makeglossaries`), which a pass on the preamble does not. The proof: a draft pass with an
    /// empty body on the format, in its own directory. The body lists what the preamble set
    /// ([`STATE`]), which must match the preamble's own pass: a format that sets text differently
    /// typesets another document.
    fn proven(&self, cut: bool, run: &dyn Fn(&str, &[&str]) -> bool) -> Result<(), String> {
        let at = self.at("proof");
        let probe = at.join(&self.file);
        let text = format!("{}\\begin{{document}}\n{STATE}\\end{{document}}\n", self.preamble);
        let job = self.fmt.file_name().map(|j| j.to_string_lossy().into_owned()).unwrap_or_default();
        // a pass on the probe, with the format or without; None where the replay broke
        let pass = |format: bool| -> Option<Pass> {
            // its own `.aux`, found before the build's: a pass may be writing that one
            let written = std::fs::create_dir_all(probe.parent().unwrap_or(&at)).is_ok()
                && crate::util::write_atomic(&probe, text.as_bytes()).is_ok()
                && crate::util::write_atomic(&at.join(format!("{job}.aux")), seed().as_ref()).is_ok();
            let mut args = vec![
                "-interaction=nonstopmode".to_string(),
                "-file-line-error".into(),
                "-draftmode".into(),
                format!("-output-directory={}", at.display()),
                format!("-jobname={job}"),
            ];
            args.extend(
                format.then(|| [PROGNAME.to_string(), format!("-fmt={}", self.fmt.display())]).into_iter().flatten(),
            );
            args.extend(self.shell.then(|| "-shell-escape".to_string()));
            args.push(probe.display().to_string());
            let ran = written && run("pdflatex", &args.iter().map(String::as_str).collect::<Vec<_>>());
            let log = crate::util::read_to_string(at.join(format!("{job}.log"))).unwrap_or_default();
            let _ = std::fs::remove_dir_all(&at);
            let errors: Vec<String> =
                parse_log(&log, &self.dir).into_iter().filter(|l| l.error).map(|l| l.message).collect();
            let state = log.lines().filter(|l| l.starts_with("satex state")).map(str::to_string).collect();
            (written && !log.contains(BROKEN) && (ran || !errors.is_empty())).then_some((errors, state))
        };
        let breaks = || "breaks at \\begin{document}".to_string();
        let (errors, state) = pass(true).ok_or_else(breaks)?;
        let plain = self.plain.get_or_init(|| pass(false)).as_ref().ok_or_else(breaks)?;
        // a prefix's passes read the rest of the preamble: its errors are the plain pass's own
        if !errors.is_empty() && !(cut && errors.iter().all(|m| plain.0.contains(m))) {
            return Err(breaks());
        }
        match state == plain.1 {
            true => Ok(()),
            false => Err("sets the text differently".into()),
        }
    }

    /// `satex --compile-format DIR FILE JOB ROOT KEEP [shell]`: the engine's option that reads the
    /// format, when a pass may now. A latexmk pass asks as it starts.
    pub fn ask(dir: &Path, file: &str, job: &str, root: &Path, keep: &Path, shell: bool) -> Option<String> {
        let source = crate::util::read_whole(dir.join(file)).ok()?;
        let dump = Dump::of(&String::from_utf8_lossy(&source), file, job, dir, root, shell)?;
        let link = dump.linked(keep).display().to_string();
        (dump.usable() && !link.contains(char::is_whitespace)).then(|| {
            let _ = crate::util::write_atomic(&dump.at("used"), b"");
            format!("{PROGNAME} -fmt={link}")
        })
    }

    /// Marks the format unusable: a pass that read it broke where a pass on the preamble does not.
    fn refuse(&self) {
        let key = crate::util::read_to_string(self.key()).unwrap_or_default();
        let _ = crate::util::write_atomic(&self.key(), format!("{key}{UNUSABLE}: broke a pass\n").as_bytes());
    }

    /// The dump's log: what the preamble said while the format was dumped.
    fn said(&self) -> String {
        crate::util::read_to_string(self.at("log")).unwrap_or_default()
    }
}

/// Removes all but the `most` formats used last under `root`, and all but the two last of each
/// project: never `current`, one being dumped, or one used in the last minutes (a build reading it).
fn prune(root: &Path, most: usize, current: Option<&Path>) {
    const RECENT: std::time::Duration = std::time::Duration::from_secs(300);
    let Ok(entries) = std::fs::read_dir(root) else { return };
    let used = |d: &Path| {
        let file = std::fs::read_dir(d)
            .ok()
            .and_then(|mut e| e.find_map(|f| f.ok().filter(|f| f.path().extension().is_some_and(|x| x == "used"))));
        let meta = file.and_then(|f| f.metadata().ok()).or_else(|| std::fs::metadata(d).ok());
        meta.and_then(|m| m.modified().ok()).unwrap_or(std::time::UNIX_EPOCH)
    };
    // `PROJECT-PREAMBLE` directories, newest first
    let mut all: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.len() == 33 && n.as_bytes()[16] == b'-')
        })
        .map(|p| (used(&p), p))
        .collect();
    all.sort_unstable_by(|a, b| b.cmp(a));
    let mut per: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (i, (when, dir)) in all.iter().enumerate() {
        let project = dir.file_name().and_then(|n| n.to_str()).map(|n| n[..16].to_string()).unwrap_or_default();
        let seen = per.entry(project).or_default();
        *seen += 1;
        let recent = when.elapsed().is_ok_and(|e| e < RECENT);
        if (i < most && *seen <= 2) || recent || Some(dir.as_path()) == current {
            continue;
        }
        // a dump at work holds its lock
        let locks = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
        if locks
            .filter(|p| p.extension().is_some_and(|x| x == "dumping"))
            .any(|p| matches!(super::cache::background::try_lock(&p), Ok(None)))
        {
            continue;
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The key's line of a format no pass may read.
const UNUSABLE: &str = "unusable";
/// The key's line of a format of a prefix of the preamble: where the passes read on, and why.
const CUT: &str = "cut";
/// A prefix's copy ends in this skip of `LINES` lines: the format's job reads that many lines as
/// plain characters (no brace or `%` joins two lines), then continues as TeX does, where
/// mylatexformat would look for an `\endofdump` the main file lacks.
const SKIP: &str = r"\edef\SATEXat{\the\catcode`\@}\catcode`\@=11 %
\begingroup\catcode`\^^M=13 %
\gdef\MYLATEX@scanpreamble{\begingroup\count@=0 %
\loop\catcode\count@=12 \ifnum\count@<255 \advance\count@ by 1 \repeat%
\catcode`\^^M=13 \count@=LINES\relax\SATEX@skip}%
\gdef\SATEX@skip{\ifnum\count@>0 \advance\count@ by -1 \expandafter\SATEX@line\else\expandafter\SATEX@start\fi}%
\long\gdef\SATEX@line#1^^M{\SATEX@skip}%
\endgroup
\gdef\SATEX@start{\MYLATEX@start0{}}%
\catcode`\@=\SATEXat\relax
\endofdump
";

/// How formats are made: another way makes old ones, and what was built from them, stale. The
/// engine is part of it: a format is one executable's image, and another (another TeX Live in
/// `PATH`, an in-place update) stops on it before it opens a log.
fn format_way() -> u64 {
    let engine = crate::project::paths::which("pdftex").ok().and_then(|p| p.canonicalize().ok());
    let engine = engine.map(|p| format!("{} {}", p.display(), file_stamp(&p))).unwrap_or_default();
    // another installation's `bin` is another engine
    let engine = lock(&PATHS)
        .iter()
        .filter(|(k, _)| *k == "PATH")
        .map(|(_, v)| v.as_str())
        .chain([&*engine])
        .collect::<String>();
    bytes_hash([CARRY, SKIP, STATE, &engine].concat().as_bytes())
}

/// A file's size and time, empty for one that is not there.
pub(super) fn file_stamp(path: &Path) -> String {
    std::fs::metadata(path).map(|m| format!("{} {:?}", m.len(), m.modified().ok())).unwrap_or_default()
}

/// Read between mylatexformat and the preamble: the dump keeps what the preamble left.
/// - mylatexformat ends with `\makeatother`, so a `\@title` after a preamble's `\makeatletter`
///   would read `\@` and `title`: `@` is put back.
/// - Its sample text in each font size preloads fonts, whose boxes and substitutions move the text: left out.
/// - TeX ends a page holding anything (a preamble's `\color`) before it dumps, with an empty line
///   and a `\vfill` that LaTeX's output routine keeps for the first page. Ours holds the page
///   without them, and the job starts with it and its `\prevdepth`.
///
/// The last line reads the file named next, as mylatexformat's does.
const CARRY: &str = r"\makeatletter
\let\MYLATEX@fontpreloading\relax
\let\SATEX@endofdump\endofdump
\let\SATEX@dump\dump
\def\endofdump{\edef\dump{\catcode`\noexpand\@=\the\catcode`\@\relax\noexpand\SATEX@hold\noexpand\dump}%
  \SATEX@endofdump}
\def\SATEX@hold{\let\dump\SATEX@dump
  \edef\SATEX@output{\unexpanded\expandafter{\the\output}}\edef\SATEX@depth{\the\prevdepth}%
  \output{\global\setbox\@holdpg\vbox{\unvbox\@cclv\unskip\setbox\z@\lastbox\unskip}\global\deadcycles\z@}%
  \everyjob\expandafter{\expandafter\SATEX@page\the\everyjob}}
\def\SATEX@page{\output\expandafter{\SATEX@output}\unvbox\@holdpg\prevdepth\SATEX@depth\relax}
\makeatother
\expandafter\input\endinput%
";

/// Lists into the log how each character reads, the registers, the parameters text is set
/// with and the next color stack (pdfTeX dumps none: a package that makes one cannot be dumped).
const STATE: &str = r"{\edef\SATEXdepth{\the\prevdepth}\count255=0 \loop\immediate\write-1{satex state \the\count255:
\the\catcode\count255 \space\the\lccode\count255 \space\the\uccode\count255 \space\the\mathcode\count255 \space\the\sfcode\count255}%
\ifnum\count255<255 \advance\count255 by 1 \repeat
\count255=0 \loop\immediate\write-1{satex state r\the\count255: \the\count\count255 \space\the\dimen\count255 \space
\the\skip\count255 \space\the\muskip\count255 \space\the\wd\count255 \space\the\ht\count255 \space\the\dp\count255}%
\ifnum\count255<4095 \advance\count255 by 1 \repeat
\immediate\write-1{satex state \the\endlinechar,\the\escapechar,\the\newlinechar,\the\language,\the\parindent,\the\parskip,
\the\hsize,\the\vsize,\the\baselineskip,\the\lineskip,\the\topskip,\the\pagetotal,\the\maxdepth,\the\tolerance,\fontname\font,
\SATEXdepth,\ifdefined\pdfcolorstackinit\the\numexpr\pdfcolorstackinit page direct{}\relax\fi}}
";

/// The lines (from 1) of a preamble a prefix may end before: after the `\documentclass` line,
/// outside braces, environments and `\makeatletter`, as `%` comments and `\{` leave them.
fn cuts(preamble: &str) -> Vec<usize> {
    let (mut depth, mut out, mut class) = (0i64, Vec::new(), false);
    for (i, line) in preamble.split('\n').enumerate() {
        if class && depth == 0 {
            out.push(i + 1);
        }
        let bytes = line.as_bytes();
        let mut k = 0;
        while k < bytes.len() {
            match bytes[k] {
                b'%' => break,
                b'{' => depth += 1,
                b'}' => depth -= 1,
                b'\\' => {
                    let word: String =
                        line[k + 1..].chars().take_while(|c| c.is_ascii_alphabetic() || *c == '@').collect();
                    depth += match word.as_str() {
                        "begin" | "makeatletter" | "ExplSyntaxOn" => 1,
                        "end" | "makeatother" | "ExplSyntaxOff" => -1,
                        _ => 0,
                    };
                    class |= word == "documentclass" || word == "documentstyle";
                    k += word.len().max(1);
                }
                _ => {}
            }
            k += 1;
        }
    }
    out
}
/// What a log names when the format's replay of the preamble broke.
const BROKEN: &str = "\\MYLATEX@";

/// SyncTeX uncompressed: pdfTeX's gzip costs a quarter of a long pass (1000 pages: 2.8 s without,
/// 3.8 s with). [`follow`] compresses on another core.
const SYNCTEX: &str = "-synctex=-1";

/// `text` with every `from` replaced by `to`.
fn replaced(text: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.windows(from.len().max(1)).position(|w| w == from) {
        out.extend_from_slice(&rest[..at]);
        out.extend_from_slice(to);
        rest = &rest[at + from.len()..];
    }
    out.extend_from_slice(rest);
    out
}

/// SyncTeX lines with the input `from` renamed `to`, as the engine would have written them. An
/// `Input:` line gets the name. Each `!⟨bytes⟩` record counts the bytes since the record before;
/// it loses the bytes taken out (`less`, kept across calls, and a record that got shorter counts for the next).
fn renamed(lines: &[u8], from: &[u8], to: &[u8], less: &mut i64) -> Vec<u8> {
    let mut out = Vec::with_capacity(lines.len());
    for line in lines.split_inclusive(|&b| b == b'\n') {
        let text = line.strip_suffix(b"\n").unwrap_or(line);
        let count = text.strip_prefix(b"!").filter(|d| !d.is_empty() && d.iter().all(u8::is_ascii_digit));
        let count = count.and_then(|d| std::str::from_utf8(d).ok()?.parse::<i64>().ok());
        if text.starts_with(b"Input:") && text.ends_with(from) {
            out.extend_from_slice(&text[..text.len() - from.len()]);
            out.extend_from_slice(to);
            *less += from.len() as i64 - to.len() as i64;
        } else if let Some(count) = count {
            let moved = format!("!{}", count.saturating_sub(*less));
            *less = text.len() as i64 - moved.len() as i64;
            out.extend_from_slice(moved.as_bytes());
        } else {
            out.extend_from_slice(text);
        }
        out.extend_from_slice(&line[text.len()..]);
    }
    out
}

/// The compression of the SyncTeX data the next pass in `at` writes, running beside that pass.
struct Followed {
    done: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Followed {
    /// The pass ended: the rest is compressed and `job.synctex.gz` is in place.
    fn finish(mut self) {
        self.done.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Follows the SyncTeX file the pass writes (`job.synctex(busy)`, renamed to `job.synctex` at its
/// end) and feeds it to `gzip`: `job.synctex.gz` is whole when the pass is. Without gzip the
/// uncompressed file stays, which viewers read too. A pass ending without SyncTeX data leaves the
/// files as they were. `named`: an input's name the data may hold, and the name to put in its place
/// (a warm engine's pipe).
fn follow(at: &Path, job: &str, keep: &Path, named: Option<(String, String)>) -> Followed {
    use std::io::{Read, Write};
    use std::sync::atomic::Ordering;
    let name = |ext: &str| at.join(format!("{job}.{ext}"));
    let (busy, plain, gz) = (name("synctex(busy)"), name("synctex"), name("synctex.gz"));
    // made in the state folder: a name beside the document may be the project's
    let packed = keep.join(format!("{job}.synctex.gz"));
    let _ = (std::fs::remove_file(&busy), std::fs::remove_file(&plain));
    let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let ended = done.clone();
    let thread = std::thread::spawn(move || {
        let pause = || std::thread::sleep(std::time::Duration::from_millis(2));
        let open = || crate::util::open(&busy).or_else(|_| crate::util::open(&plain));
        let mut data = loop {
            let last = ended.load(Ordering::SeqCst);
            match open() {
                Ok(file) => break file,
                Err(_) if last => return,
                Err(_) => pause(),
            }
        };
        let Ok((next, out)) = crate::util::fresh_beside(&packed) else { return };
        let gzip = Command::new("gzip").arg("-c").stdin(std::process::Stdio::piped()).stdout(out).spawn();
        let Ok(mut gzip) = gzip else {
            // the uncompressed data is the pass's: no older compressed file beside it
            let _ = (std::fs::remove_file(&next), std::fs::remove_file(&gz));
            return;
        };
        let mut pipe = gzip.stdin.take();
        let mut chunk = vec![0; 1 << 16];
        let mut whole = true;
        // whole lines only: a name to replace is never cut in two
        let mut lines: Vec<u8> = Vec::new();
        // bytes the renaming took out since the data's last `!` record
        let mut less = 0i64;
        let mut send = |bytes: &[u8]| match &named {
            Some((from, to)) => {
                let named = renamed(bytes, from.as_bytes(), to.as_bytes(), &mut less);
                pipe.as_mut().is_some_and(|p| p.write_all(&named).is_ok())
            }
            None => pipe.as_mut().is_some_and(|p| p.write_all(bytes).is_ok()),
        };
        loop {
            let last = ended.load(Ordering::SeqCst);
            match data.read(&mut chunk) {
                Ok(0) if last => break,
                Ok(0) => pause(),
                Ok(n) => {
                    lines.extend_from_slice(&chunk[..n]);
                    let end = lines.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
                    whole &= send(&lines[..end]);
                    lines.drain(..end);
                }
                Err(_) => whole = false,
            }
            if !whole {
                break;
            }
        }
        whole &= send(&lines);
        drop(pipe.take());
        whole &= gzip.wait().is_ok_and(|s| s.success());
        // an aborted pass removes its data: what was read of it is no file
        match whole && plain.is_file() {
            true => {
                let _ = (std::fs::rename(&next, &gz), std::fs::remove_file(&plain));
            }
            false => {
                let _ = std::fs::remove_file(&next);
            }
        }
    });
    Followed { done, thread: Some(thread) }
}

/// Opens `pdf` in `viewer` (`auto`/`none`: the system's opener), detached.
fn open_viewer(viewer: &str, pdf: &Path) {
    let program = match viewer {
        "auto" | "none" | "" if cfg!(target_os = "macos") => "open",
        "auto" | "none" | "" if cfg!(windows) => "explorer",
        "auto" | "none" | "" => "xdg-open",
        other => other,
    };
    let board = Board::new();
    board.note(&format!("$ {program} {}", pdf.display()));
    let spawned = Command::new(program)
        .arg(pdf)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    if let Err(e) = spawned {
        board.note(&format!("satex: cannot open the PDF with {program}: {e}"));
    }
}

/// Holds `keep/job.lock` while the returned file lives: builds of one job in one output directory
/// run in turn, as two engines writing one `.aux` would break each other. The lock dies with the
/// process, so a killed build leaves none.
fn exclusive(keep: &Path, job: &str) -> Result<std::fs::File, String> {
    std::fs::create_dir_all(keep).map_err(|e| format!("cannot create {}: {e}", keep.display()))?;
    let path = keep.join(format!("{job}.lock"));
    let file = crate::util::open_rw(&path, true).map_err(|e| format!("{}: {e}", path.display()))?;
    if file.try_lock().is_err() {
        Board::new().say("wait", "another build of this document runs");
        file.lock().map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(file)
}

/// `text` as all that the lock file `held` holds: who has it.
fn sign(mut held: &std::fs::File, text: &str) {
    use std::io::{Seek, Write};
    let _ = held.set_len(0).and_then(|()| held.rewind()).and_then(|()| held.write_all(text.as_bytes()));
}

/// Whether the board shows a run itself: the run's own lines stay off stderr.
fn quiet_here(board: &Board) -> bool {
    board.tty && (QUIET.get() || super::board::screen())
}

/// Says the command of a pass, unless the board is the full screen. Returns whether it is quiet.
fn say_command(board: &Board, program: &str, args: &[&str], file: &str) -> bool {
    let quiet = quiet_here(board);
    if !quiet {
        board.note(&format!("$ {program} {} {}", args.join(" "), crate::util::process::operand(file)));
    }
    quiet
}

/// One run of `program` on `file` in `dir`, its output feeding the board's progress. Output goes on
/// to stderr off a terminal and, on one, for the systems without a line per step (arara, make):
/// satex's own build, latexmk and the full screen hide it.
fn build(program: &str, args: &[&str], file: &str, dir: &Path) -> Result<std::process::ExitStatus, String> {
    let board = Board::new();
    let quiet = say_command(&board, program, args, file);
    let mut child = Command::new(program)
        .args(args)
        .args((!file.is_empty()).then(|| crate::util::process::operand(file).into_owned()))
        .current_dir(dir)
        .envs(engine_env())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        // hidden, latexmk's notes still say its steps and what it failed on
        .stderr(match quiet && program != "latexmk" {
            true => std::process::Stdio::null(),
            false => std::process::Stdio::piped(),
        })
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => format!("{program} not found: is a TeX distribution on the PATH?"),
            _ => format!("cannot run {program}: {e}"),
        })?;
    super::board::ENGINE.store(child.id(), std::sync::atomic::Ordering::SeqCst);
    let errors = child.stderr.take().map(|mut piped| {
        std::thread::spawn(move || {
            let (mut chunk, mut held) = ([0u8; 4096], Vec::new());
            while let Ok(n @ 1..) = std::io::Read::read(&mut piped, &mut chunk) {
                match quiet {
                    true => super::board::feed(&chunk[..n]),
                    false => super::board::echo(&mut held, &chunk[..n]),
                }
            }
        })
    });
    super::board::ECHO.store(!quiet, std::sync::atomic::Ordering::SeqCst);
    if let Some(mut piped) = child.stdout.take() {
        let (mut chunk, mut held) = ([0u8; 4096], Vec::new());
        while let Ok(n @ 1..) = std::io::Read::read(&mut piped, &mut chunk) {
            super::board::feed(&chunk[..n]);
            if !quiet {
                super::board::echo(&mut held, &chunk[..n]);
            }
        }
    }
    let status = child.wait().map_err(|e| format!("cannot run {program}: {e}"));
    super::board::ENGINE.store(0, std::sync::atomic::Ordering::SeqCst);
    // what it said last is still read, but never waited for: an engine snapshot waiting for the next build holds the
    // pipe open for hours
    let ended = std::time::Instant::now();
    while errors.as_ref().is_some_and(|e| !e.is_finished()) && ended.elapsed().as_millis() < 100 {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    status
}

/// The `context` found on the `PATH`, resolved through its links to the distribution's own folder:
/// LuaMetaTeX looks for its files beside the path it was called by, and does not follow a link there.
pub fn at_home(found: Option<PathBuf>) -> String {
    let mut path = found.unwrap_or_else(|| "context".into());
    // the last link names the engine (`context -> luametatex`), which then runs without `context`
    while let Some(to) = std::fs::read_link(&path).ok().map(|to| path.with_file_name(to))
        && to.file_name() == path.file_name()
    {
        path = to;
    }
    path.display().to_string()
}

/// Appends to `message` what follows the first `)` of each next line `keep` takes.
fn continued(lines: &mut std::iter::Peekable<std::str::Lines>, message: &mut String, keep: impl Fn(&str) -> bool) {
    while let Some(next) = lines.next_if(|l| keep(l)) {
        message.push(' ');
        message.push_str(next.split_once(')').map_or(next, |(_, rest)| rest).trim());
    }
}

/// A log's errors (`file:line: message`) and LaTeX, class and package warnings, each with the
/// innermost `(file` TeX was reading.
fn parse_log(log: &str, dir: &Path) -> Vec<Logged> {
    let mut out = Vec::new();
    let mut files: Vec<PathBuf> = Vec::new();
    let mut lines = log.lines().peekable();
    let mut missing = false;
    while let Some(line) = lines.next() {
        // ConTeXt of TeX Live 2025 says what is wrong above the place: `! Undefined control sequence`
        let above = line
            .strip_prefix("! ")
            .filter(|_| lines.peek().and_then(|l| context_error(l)).is_some_and(|(.., message)| message.is_empty()));
        let line = if above.is_some() { lines.next().unwrap_or(line) } else { line };
        if let Some((path, number, message)) = context_error(line) {
            let message = above.unwrap_or(message);
            // Lua's reason stands below
            let mut below = std::iter::once(message).chain(lines.by_ref());
            let reason = below.find(|l| !l.trim().is_empty()).unwrap_or_default();
            let col = context_stop(lines.clone().take(CONTEXT_LINES), number);
            let (path, message) = (Some(dir.join(path)), reason.trim().to_string());
            out.push(Logged { path, line: Some(number), col, error: true, message });
            continue;
        }
        if let Some((error, message)) = context_unplaced(line, &mut missing) {
            out.push(Logged { path: None, line: None, col: None, error, message });
            continue;
        }
        if let Some((chunk, number, message)) = lua_error(line)
            && let Some(end) = lines.clone().take_while(|l| !l.is_empty()).position(|l| l.starts_with(LUA_ENDS))
        {
            let below: Vec<&str> = lines.by_ref().take(end + 1).collect();
            // a Lua file's own line, else the line TeX read the code in
            let (path, line) = match chunk.ends_with(".lua") {
                true => (Some(dir.join(chunk)), Some(number)),
                false => (files.last().cloned(), below.iter().find_map(|l| context_line(l))),
            };
            let col = below.iter().find_map(|l| stopped_at(l, line?)).filter(|_| !chunk.ends_with(".lua"));
            out.push(Logged { path, line, col, error: true, message: format!("Lua: {message}") });
            continue;
        }
        if let Some((path, number, message)) = file_line_error(line) {
            // a tool's warning at its place ([`placed`])
            let (error, message) = match message.strip_prefix("Warning--") {
                Some(m) => (false, m),
                None => (true, message),
            };
            let mut message = message.to_string();
            // A package error goes on in lines that start with `(package)`.
            continued(&mut lines, &mut message, |l| l.starts_with('(') && l.contains(')'));
            let col = lines.clone().take(8).find_map(|l| stopped_at(l, number));
            if message.starts_with("Undefined control sequence")
                && let Some(named) = lines.peek().and_then(|l| undefined_in_body(l))
            {
                message = named;
            }
            out.push(Logged { path: Some(dir.join(path)), line: Some(number), col, error, message });
            continue;
        }
        if let Some(at) = ["LaTeX Warning: ", "Package ", "Class "].iter().find_map(|p| line.find(p))
            && line[at..].contains("Warning: ")
        {
            let mut message = line[at..].to_string();
            continued(&mut lines, &mut message, |l| l.starts_with('(') || l.starts_with("  "));
            // The end-of-run summaries repeat what was said where it arose.
            if message.starts_with("LaTeX Warning: There were") || message.contains("Label(s) may have changed") {
                continue;
            }
            let number = message.rsplit_once("on input line ").and_then(|(_, n)| n.trim_end_matches('.').parse().ok());
            out.push(Logged { path: files.last().cloned(), line: number, col: None, error: false, message });
            continue;
        }
        // TeX's fatal ends without a place: `*** (job aborted, no legal \end found)` (tex.web § 360)
        // and `! Emergency stop.` (§ 93), and LaTeX's `! LaTeX Error: File … not found.`, unless an
        // error with its place came before
        let stop = |m: &str| m == "Emergency stop." || m.starts_with(" ==> Fatal");
        let unplaced = line.strip_prefix("! ").filter(|m| !(stop(m) && out.iter().any(|l: &Logged| l.error)));
        if let Some(message) = line.strip_prefix("*** (").and_then(|m| m.strip_suffix(')')).or(unplaced) {
            out.push(Logged {
                path: files.last().cloned(),
                line: None,
                col: None,
                error: true,
                message: message.to_string(),
            });
            continue;
        }
        // `Overfull \hbox (12.3pt too wide) in paragraph at lines 4--7`: by how much, where it begins
        if line.starts_with("Overfull \\") || line.starts_with("Underfull \\") {
            let number = ["at lines ", "at line "]
                .iter()
                .find_map(|p| line.rsplit_once(p))
                .and_then(|(_, n)| n.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok());
            out.push(Logged {
                path: files.last().cloned(),
                line: number,
                col: None,
                error: false,
                message: line.to_string(),
            });
            continue;
        }
        track_files(line, dir, &mut files);
    }
    said_once(fold_stop(out))
}

/// TeX's stop (tex.web § 93) is no fault of its own: `Emergency stop.` takes the reason the log
/// gives below it, and goes with the error before it where TeX asked for a missing file.
/// `==> Fatal error occurred` only says there is no PDF.
fn fold_stop(logged: Vec<Logged>) -> Vec<Logged> {
    let mut out: Vec<Logged> = Vec::new();
    for l in logged {
        let said = out.iter().rfind(|l| l.error);
        let asked = l.message.starts_with("cannot \\read from terminal") || l.message.contains("file error in nonstop");
        if l.error && said.is_some() && l.message.trim_start().starts_with("==> Fatal error occurred") {
            continue;
        }
        if l.error && l.line.is_none() && said.is_some_and(|s| s.message == "Emergency stop.") {
            let Some(mut stop) = out.pop() else { continue };
            let file = |m: &str| m.contains("not found") || m.contains("can't find file");
            match out.iter_mut().rfind(|l| l.error).filter(|s| asked && file(&s.message)) {
                // the missing file is where TeX asked for it
                Some(missing) if missing.line.is_none() => {
                    (missing.path, missing.line, missing.col) = (stop.path, stop.line, stop.col);
                }
                Some(_) => {}
                None => {
                    stop.message = format!("Emergency stop: {}", l.message);
                    out.push(stop);
                }
            }
            continue;
        }
        out.push(l);
    }
    out
}

/// Without the warnings about a missing file that an error of the same file tells again: graphics warns that an image
/// is not found, then raises the error.
fn said_once(mut logged: Vec<Logged>) -> Vec<Logged> {
    let raised = logged.iter().filter(|l| l.error).filter_map(|l| missing_file(&l.message));
    let raised: Vec<String> = raised.map(str::to_string).collect();
    logged.retain(|l| l.error || missing_file(&l.message).is_none_or(|m| raised.iter().all(|r| r != m)));
    logged
}

/// The key a message quotes: `` `knuth84' ``.
fn quoted(message: &str) -> Option<&str> {
    message.split_once('`').and_then(|(_, rest)| rest.split_once('\'')).map(|(key, _)| key)
}

/// The file a message says TeX did not find.
fn missing_file(message: &str) -> Option<&str> {
    quoted(message).filter(|_| code_of(message) == Some("unresolved-file"))
}

/// How LuaTeX closes every error of Lua code, below its reason, the traceback and the text read.
const LUA_ENDS: &str = "The lua interpreter ran into a problem";

/// `[\directlua]:1: attempt to call a nil value` or `./tools.lua:3: …`: the chunk, its line and the reason.
fn lua_error(line: &str) -> Option<(&str, u64, &str)> {
    let (head, message) = line.split_once(": ")?;
    let (chunk, number) = head.rsplit_once(':')?;
    Some((chunk, number.parse().ok()?, message))
}

/// The line of `l.12 \foo`, the text TeX stopped in.
fn context_line(context: &str) -> Option<u64> {
    context.strip_prefix("l.")?.split_once(' ')?.0.parse().ok()
}

/// Whether a log names an error.
#[cfg(target_os = "linux")]
pub(super) fn has_error(log: &str, dir: &Path) -> bool {
    parse_log(log, dir).iter().any(|l| l.error)
}

/// How far below its message ConTeXt shows the text an error stopped in.
const CONTEXT_LINES: usize = 40;

/// ConTeXt's `tex error > tex error on line 3 in file ./main.tex: Undefined control sequence`, and
/// `lua error > …`, whose message follows on the next line.
fn context_error(line: &str) -> Option<(&str, u64, &str)> {
    let (_, said) = line.split_once(" error ")?;
    let (_, said) = said.split_once("> ")?;
    let (kind, place) = said.split_once(" error on line ")?;
    let (number, rest) = place.split_once(" in file ")?;
    let (path, message) = rest.split_once(':')?;
    (kind.chars().all(|c| c.is_ascii_alphabetic())).then_some((path, number.parse().ok()?, message.trim()))
}

/// What ConTeXt says without a line: a missing module, MetaPost's error, and the references listed
/// as `missing`. Returns whether it is an error, and the message.
fn context_unplaced(line: &str, missing: &mut bool) -> Option<(bool, String)> {
    let (kind, said) = line.split_once("> ")?;
    let said = said.trim();
    match kind.trim_end() {
        "modules" => {
            let name = said.strip_prefix('\'')?.strip_suffix("' is not found")?;
            Some((false, format!("Module `{name}' not found")))
        }
        "metafun" => said.strip_prefix("log > error: ").map(|e| (true, format!("MetaPost: {e}"))),
        "references" if said == "start missing references" || said == "stop missing references" => {
            *missing = said.starts_with("start");
            None
        }
        "references" if *missing => {
            let (_, name) = said.strip_suffix(']')?.rsplit_once('[')?;
            Some((false, format!("Reference `{name}' undefined")))
        }
        _ => None,
    }
}

/// The column ConTeXt stopped at: below `<line 3.2>` (file level 3, line 2) stands the text read
/// without its indentation, and `2 >>  …` is the whole source line.
fn context_stop<'a>(mut lines: impl Iterator<Item = &'a str>, number: u64) -> Option<u64> {
    lines.by_ref().find(|l| l.starts_with("<line ") && l.trim_end().ends_with(&format!(".{number}>")))?;
    let read = lines.next()?.trim_start();
    let source =
        lines.find_map(|l| l.strip_prefix(&format!("{number} >>"))).map(|l| l.strip_prefix("  ").unwrap_or(l))?;
    let indent = source.chars().take_while(|c| c.is_whitespace()).count();
    let cut = read.is_empty() || !source.trim_start().starts_with(read);
    (!cut).then(|| stopped_after(&format!("{}{read}", " ".repeat(indent))))
}

/// `./chapter.tex:12: Undefined control sequence.`
fn file_line_error(line: &str) -> Option<(&str, u64, &str)> {
    let (head, message) = line.split_once(": ")?;
    let (path, number) = head.rsplit_once(':')?;
    let number = number.parse().ok()?;
    (path.ends_with(".tex") || path.ends_with(".sty") || path.ends_with(".cls") || path.contains('/'))
        .then_some((path, number, message))
}

/// TeX's first context line of an undefined name met in a macro's body, `\\mymac ->\\frobnicate`
/// (tex.web § 314): it ends at that name, which the line `l.N` of the call does not show.
fn undefined_in_body(context: &str) -> Option<String> {
    let (call, body) = context.split_once("->")?;
    let call = call.split_whitespace().next().filter(|c| c.starts_with('\\'))?;
    let at = body.trim_end().rfind('\\')?;
    let name = &body.trim_end()[at..];
    Some(format!("Undefined control sequence `{name}' in the body of `{call}`."))
}

/// The files a log line opens with `(path` and closes with `)`.
fn track_files(line: &str, dir: &Path, files: &mut Vec<PathBuf>) {
    let mut rest = line;
    while let Some(i) = rest.find(['(', ')']) {
        if rest[i..].starts_with(')') {
            files.pop();
            rest = &rest[i + 1..];
            continue;
        }
        let name: String = rest[i + 1..].chars().take_while(|c| !c.is_whitespace() && !"()".contains(*c)).collect();
        let opened = name.contains('.') && (name.starts_with('.') || name.starts_with('/') || name.contains('/'));
        files.push(if opened { dir.join(&name) } else { PathBuf::new() });
        rest = &rest[i + 1 + name.len()..];
    }
}

/// The column of TeX's context line `l.⟨line⟩ ⟨text read⟩` (tex.web § 318): the text ends where TeX
/// stopped, on the control sequence it is at. None when the text is cut short (`...`).
fn stopped_at(context: &str, line: u64) -> Option<u64> {
    let read = context.strip_prefix(&format!("l.{line} "))?;
    (!read.starts_with("...")).then(|| stopped_after(read))
}

/// The column of the last token of `read`.
fn stopped_after(read: &str) -> u64 {
    let n = read.chars().count();
    let word = read.chars().rev().take_while(|c| c.is_ascii_alphabetic() || *c == '@').count();
    let control = word > 0 && read.chars().rev().nth(word) == Some('\\');
    (if control { n - word } else { n.max(1) }) as u64
}

/// A message without its numbers: the same message of another build, whose lines and pages moved.
fn worded(message: &str) -> String {
    message.chars().filter(|c| !c.is_ascii_digit()).collect()
}

/// What follows an explanation taken from the analysis of an earlier text.
const EARLIER: &str = " (said by the analysis of an earlier text)";

/// The record for one logged message: satex's finding there, else what the last analysis said of
/// the same message in that file (`earlier`, marked), else the rule's summary, else what TeX means
/// by it ([`SAID`]). Also returns the index of the explaining finding.
fn explain(logged: &Logged, findings: &[Record], earlier: &[Record], main: &Path) -> (Record, Option<usize>) {
    let path = logged.path.clone().filter(|p| p.is_file()).unwrap_or_else(|| main.to_path_buf());
    let same = |p: &str| Path::new(p).canonicalize().ok() == path.canonicalize().ok();
    let code = code_of(&logged.message);
    // A finding explains the message only when it is about the same thing:
    // the same rule, and the key the message quotes (`` `knuth84' ``). Only a rule's message quotes a key:
    // a tool's own quotes are its punctuation (BibTeX's `` `,' ``).
    let key = code.and(quoted(&logged.message));
    // A message with no line (a file a dumped preamble looked for) is placed by its key alone. So is a missing
    // file: TeX logs where it looked, the finding is where the document asks for it.
    let missing = missing_file(&logged.message).is_some();
    let here = |r: &&Record| r.get("path").and_then(|p| p.as_str()).is_some_and(same);
    let near = |r: &&Record| {
        here(r)
            && match (logged.line, r.get("line").and_then(|l| l.as_u64())) {
                (Some(a), Some(b)) => missing || a.abs_diff(b) <= 1,
                (None, _) => key.is_some() && code.is_some(),
                _ => false,
            }
    };
    let about = |r: &&Record| {
        let text = r.get("message").and_then(|m| m.as_str()).unwrap_or_default();
        // a finding names a package without its file's extension
        let named = |k: &str| {
            text.contains(k)
                || missing && k.rsplit_once('.').is_some_and(|(stem, _)| text.contains(&format!("`{stem}`")))
        };
        // a missing image has a rule of its own
        let rule = r.get("code").and_then(|c| c.as_str());
        (code.is_none_or(|c| rule == Some(c)) || missing && rule == Some("missing-graphic")) && key.is_none_or(named)
    };
    // TeX gives no place at a file's end: the finding that says TeX's own words has it
    let quoted = |r: &Record| {
        let said = logged.message.trim_end_matches('.');
        logged.line.is_none()
            && here(&r)
            && r.get("message").and_then(|m| m.as_str()).is_some_and(|m| m.starts_with(said))
    };
    let by = findings.iter().position(|r| near(&r) && about(&r)).or_else(|| findings.iter().position(quoted));
    let finding = by.map(|i| &findings[i]);
    let by_rule = || {
        // only a package or a class is installed
        let installed = |k: &str| [".sty", ".cls"].iter().any(|e| k.ends_with(e));
        if missing && !key.is_some_and(installed) {
            return Some("no folder TeX searches holds a file of this name: correct the name or add the file".into());
        }
        let rule = code.and_then(|c| crate::linter::all().find(|r| r.code == c)).map(|r| r.summary.to_string());
        rule.or_else(|| SAID.iter().find(|(text, _)| logged.message.contains(text)).map(|(_, why)| why.to_string()))
    };
    // the same message in the same file: only its numbers may differ
    let before = || {
        let text = |r: &Record, key: &str| r.get(key).and_then(|m| m.as_str()).map(str::to_string);
        let again = |r: &&Record| {
            text(r, "path").is_some_and(|p| same(&p))
                && text(r, "message").is_some_and(|m| worded(&m) == worded(&logged.message))
        };
        let fix = earlier.iter().find(again).and_then(|r| text(r, "fix"))?;
        let fix = fix.strip_suffix(EARLIER).unwrap_or(&fix).to_string();
        // a rule's summary is no finding: it is said without the mark
        (Some(&fix) != by_rule().as_ref()).then(|| format!("{fix}{EARLIER}"))
    };
    let why = match finding {
        Some(f) => {
            let text = f.get("message").and_then(|m| m.as_str()).unwrap_or_default();
            let fix = f.get("fix").and_then(|m| m.as_str()).map(|fix| format!(". {fix}")).unwrap_or_default();
            Some(format!("{text}{fix}"))
        }
        None => before().or_else(by_rule),
    };
    let code = finding.filter(|_| missing).and_then(|f| f.get("code")?.as_str()).or(code);
    let code = code.unwrap_or(if logged.error { "tex-error" } else { "tex-warning" });
    // an error stands where its cause is, which TeX may only pass later
    let found = finding.and_then(|f| f.get("line")?.as_u64());
    let line = if logged.error { found.or(logged.line) } else { logged.line.or(found) };
    let mut r = record(&path, line, logged.error, code, logged.message.clone(), why);
    if let Some(col) = finding.and_then(|f| f.get("col").and_then(|c| c.as_u64())).or(logged.col) {
        r.insert("col".into(), json!(col));
    }
    (r, by)
}

/// What TeX and LaTeX mean by the messages no lint rule is about, in plain words.
const SAID: [(&str, &str); 11] = [
    (
        "Underfull \\hbox",
        "a line is set loose: its spaces are stretched past what \\tolerance and \\hbadness accept. Rephrase, allow a hyphenation, or accept it",
    ),
    (
        "Underfull \\vbox",
        "a page or column is not filled: its stretchable space cannot reach the height, often before a heading, float or display that did not fit. \\raggedbottom accepts it",
    ),
    (
        "Overfull \\vbox",
        "a page or box is higher than its height: its material cannot shrink enough and sticks out below",
    ),
    ("Font shape", "the font has no such shape, series or size: LaTeX set the substitute it names"),
    ("float specifier changed", "the float cannot go where its specifier says: LaTeX added the place it names"),
    ("Float too large", "the float is higher than the page: it sticks out below"),
    ("Marginpar on page", "a margin note would overlap the one above it and was moved down"),
    (
        "destination with the same identifier",
        "two link targets share a name, often pages numbered alike: links go to the first",
    ),
    (
        "Token not allowed in a PDF string",
        "a bookmark is plain text: hyperref dropped the command it names. \\texorpdfstring gives the bookmark its own text",
    ),
    ("Unused global option", "no package used this class option: a misspelling, or an option of a package not loaded"),
    ("Empty bibliography", "the bibliography has no entry: nothing was cited, or BibTeX or Biber did not run"),
];

/// The lint rule a TeX or LaTeX message is.
fn code_of(message: &str) -> Option<&'static str> {
    const NAMED: [(&str, &str); 8] = [
        ("Overfull \\hbox (", "overfull-line"),
        ("Undefined control sequence", "undefined-control-sequence"),
        ("Environment ", "undefined-environment"),
        ("' not found", "unresolved-file"),
        ("multiply defined", "duplicate-label"),
        ("Citation `", "undefined-citation"),
        ("Reference `", "undefined-reference"),
        ("Missing number", "missing-number"),
    ];
    // a box packed to a width (`detected at line`) is another rule than a paragraph's line
    if message.starts_with("Overfull \\hbox") && message.contains("detected at line") {
        return Some("overfull-box");
    }
    NAMED.iter().find(|(text, _)| message.contains(text)).map(|(_, code)| *code)
}

fn record(path: &Path, line: Option<u64>, error: bool, code: &str, message: String, why: Option<String>) -> Record {
    let mut r = Record::new();
    let file = path.file_name().and_then(|f| f.to_str()).unwrap_or_default();
    r.insert("file".into(), json!(file));
    r.insert("path".into(), json!(path.display().to_string()));
    r.insert("line".into(), json!(line));
    r.insert("col".into(), json!(1));
    r.insert("code".into(), json!(code));
    r.insert("category".into(), json!("correctness"));
    r.insert("severity".into(), json!(if error { "error" } else { "warning" }));
    r.insert("origin".into(), json!("build"));
    r.insert("message".into(), json!(message));
    r.insert("fix".into(), json!(why));
    r
}

#[cfg(test)]
mod tests {
    /// A build that runs again says why: the minute a document may read, else the first changed file.
    #[cfg(unix)]
    #[test]
    fn a_build_run_again_says_what_parted_it() {
        let dir = crate::util::fresh_dir(&std::env::temp_dir().join("satex-built-again")).unwrap();
        let (done, read) = (dir.join("doc.done"), dir.join("doc.tex"));
        std::fs::write(&read, "a").unwrap();
        let head = |minute: u32| format!("pdflatex\t-recorder\tdoc.tex\tminute {minute} 0f\t1\n");
        std::fs::write(&done, format!("{}0\n{}", head(1), super::stamp(&read, false))).unwrap();
        assert_eq!(super::current(&done, &head(1)), Ok(0));
        let why = super::current(&done, &head(2)).unwrap_err();
        assert!(why.contains("compile.clock"), "{why}");
        std::fs::write(&read, "b").unwrap();
        let why = super::current(&done, &head(1)).unwrap_err();
        assert!(why.starts_with(&read.display().to_string()), "{why}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The options of a resource are a key list: `src` in any place, braced or not, else the resource's name.
    #[test]
    fn bib2gls_databases_of_a_resource_line() {
        let aux = "\\providecommand*{\\glsxtr@resource}[2]{}\n\
                   \\glsxtr@resource{sort={de-CH},src=entries}{job}\n\
                   \\glsxtr@resource{src={a, b},type={x}}{job-1}\n\
                   \\glsxtr@resource{selection=all}{own}\n";
        let (sources, outputs) = super::bib2gls_resources(aux);
        assert_eq!(sources, ["entries", "a", "b", "own"]);
        assert_eq!(outputs, ["job.glstex", "job-1.glstex", "own.glstex"]);
    }

    use super::*;

    /// Bug: three dumps killed with their session made the format "unusable", pointing at an empty file.
    #[test]
    fn only_a_dump_that_crashed_stops_being_started() {
        let dir = crate::util::fresh_dir(&std::env::temp_dir().join("satex-dump-tries")).unwrap();
        std::fs::write(dir.join("main.tex"), "x").unwrap();
        let source = "\\documentclass{article}\n\\begin{document}\n";
        let dump = Dump::of(source, "main.tex", "main", &dir, &dir.join("keep"), false).unwrap();
        std::fs::write(dump.at("tries"), TRIES.to_string()).unwrap();
        std::fs::write(dump.at("dump.err"), "").unwrap();
        assert!(dump.start() && dump.refused().is_none());
        std::fs::write(dump.at("tries"), TRIES.to_string()).unwrap();
        std::fs::write(dump.at("dump.err"), "thread main panicked").unwrap();
        assert!(!dump.start());
        assert!(dump.refused().is_some_and(|why| why.contains("crashed")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The number in a lock that nobody holds is of a process long gone, and by now maybe of another program: it is
    /// dropped, never signalled. Pins a hung dump's number that outlived its dump.
    #[cfg(unix)]
    #[test]
    fn a_lock_nobody_holds_names_no_process() {
        let dir = crate::util::fresh_dir(&std::env::temp_dir().join("satex-dump-pid")).unwrap();
        std::fs::write(dir.join("main.tex"), "x").unwrap();
        let source = "\\documentclass{article}\n\\begin{document}\n";
        let dump = Dump::of(source, "main.tex", "main", &dir, &dir.join("keep"), false).unwrap();
        let mut other = std::process::Command::new("sleep");
        std::os::unix::process::CommandExt::process_group(&mut other, 0);
        let mut other = other.arg("60").spawn().unwrap();
        std::fs::write(dump.at("dumping"), format!("{} 1", other.id())).unwrap();
        // no dump starts: this one crashed too often
        std::fs::write(dump.at("tries"), TRIES.to_string()).unwrap();
        std::fs::write(dump.at("dump.err"), "thread main panicked").unwrap();
        dump.state();
        assert_eq!(dump.holder().0, None);
        assert!(other.try_wait().unwrap().is_none(), "another program was stopped");
        let _ = (other.kill(), other.wait());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_edit_below_a_comment_that_names_the_body_makes_a_new_format() {
        let dir = std::env::temp_dir().join(format!("satex-dump-key-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let head = |value: &str| {
            let text = format!(
                "\\documentclass{{article}}\n% before \\begin{{document}}\n\\def\\v{{{value}}}\n\\begin{{document}}\\v\\end{{document}}\n"
            );
            Dump::of(&text, "main.tex", "main", &dir, &dir.join("keep"), false).map(|d| (d.head, d.preamble))
        };
        let (old, new) = (head("old").unwrap(), head("new").unwrap());
        let _ = std::fs::remove_dir_all(&dir);
        assert_ne!(old.0, new.0);
        assert!(old.1.ends_with("\\def\\v{old}\n"), "{}", old.1);
    }

    /// A Lua error has no `!` in the log: its reason stands above, TeX's line below. Pins a LuaLaTeX
    /// build that "failed without a TeX error", and a traceback read as errors of its own.
    #[test]
    fn a_lua_error_is_one_error_at_the_line_tex_read() {
        let end = "The lua interpreter ran into a problem, so the\nremainder of this lua chunk will be ignored.\n";
        let log = format!(
            "(./a.tex\n[\\directlua]:1: boom\nstack traceback:\n\t[C]: in function 'error'\n\t./t.lua:3: in function 'f'\n\t[\\directlua]:1: in main chunk.\nl.9 \\directlua{{error(\"boom\")}}\n                             \n{end}\n[\\directlua]:1: unexpected symbol near <eof>.\nl.12 \\directlua{{ local x = }}\n            \n{end}\n./t.lua:3: bad\nstack traceback:\n\t[C]: in ?\nl.14 x\n  \n{end}\n[1]:2: no error\n"
        );
        let got: Vec<_> =
            parse_log(&log, Path::new("/d")).into_iter().map(|l| (l.path, l.line, l.error, l.message)).collect();
        let at =
            |file: &str, line, message: &str| (Some(Path::new("/d").join(file)), Some(line), true, message.to_string());
        assert_eq!(
            got,
            [
                at("./a.tex", 9, "Lua: boom"),
                at("./a.tex", 12, "Lua: unexpected symbol near <eof>."),
                at("./t.lua", 3, "Lua: bad")
            ]
        );
    }

    #[test]
    fn a_log_gives_its_errors_and_warnings_where_they_arose() {
        let log = "This is pdfTeX\n(./main.tex (/usr/share/article.cls)\n(./intro.tex\n\
                   ./intro.tex:3: Undefined control sequence.\nl.3 \\foo\n\n\
                   LaTeX Warning: Reference `x' on page 1 undefined on input line 5.\n)\n\
                   ./main.tex:9: Package foo Error: bad\n(foo)                more here.\n)";
        let got = parse_log(log, Path::new("/d"));
        assert_eq!(got.len(), 3, "{got:?}");
        assert_eq!(got[0].path.as_deref(), Some(Path::new("/d/./intro.tex")));
        assert_eq!((got[0].line, got[0].error), (Some(3), true));
        assert_eq!(got[1].path.as_deref(), Some(Path::new("/d/./intro.tex")));
        assert_eq!((got[1].line, got[1].error), (Some(5), false));
        assert_eq!(got[2].message, "Package foo Error: bad more here.");
        assert_eq!(code_of(&got[0].message), Some("undefined-control-sequence"));
        assert_eq!(code_of(&got[1].message), Some("undefined-reference"));
    }

    /// An undefined name met in a macro's body stands only in TeX's first context line, `\\mymac ->\\frobnicate`.
    /// The message names it, or the author searches the body. Bug pinned: the error at `\\mymac` named nothing.
    #[test]
    fn an_undefined_name_in_a_body_is_named() {
        let log = "./e.tex:4: Undefined control sequence.\n\\mymac ->\\frobnicate \n                     {x}\nl.4 Text \\mymac\n\n";
        let got = parse_log(log, Path::new("/d"));
        assert_eq!(got[0].message, "Undefined control sequence `\\frobnicate' in the body of `\\mymac`.");
        assert_eq!(got[0].col, Some(6));
        assert_eq!(code_of(&got[0].message), Some("undefined-control-sequence"));
    }

    /// The column of TeX's context line is where it stopped: the control sequence's start, never a
    /// fixed 1 (J22: compile said 2:1, lint 2:34).
    #[test]
    fn an_error_is_at_the_column_tex_stopped() {
        let log = "./c.tex:2: Undefined control sequence.\nl.2 Hello world, see \\cite{k}. \\undefinedmacro\n\n";
        let got = parse_log(log, Path::new("/d"));
        assert_eq!(got[0].col, Some("Hello world, see \\cite{k}. ".len() as u64 + 1));
        assert_eq!(stopped_at("l.7 a}", 7), Some(2));
        assert_eq!(stopped_at("l.7 ...long \\x", 7), None);
    }

    /// One mistake is one finding. Pins ConTeXt of TeX Live 2025, whose message stands on the line
    /// above its place: it was an error without a line, and the place one without a message.
    #[test]
    fn a_context_error_said_above_its_place_is_one() {
        let log = "! Undefined control sequence\ntex error       > tex error on line 3 in file ./a.tex: \n\n<line 3.3> \n    \\no\n\n1     \\starttext\n3 >>  \\no\n";
        let found = parse_log(log, Path::new("/d"));
        let said: Vec<_> = found.iter().map(|l| (l.line, l.col, l.message.as_str())).collect();
        assert_eq!(said, [(Some(3), Some(1), "Undefined control sequence")]);
    }

    /// ConTeXt words errors its own way, and Lua's reason stands a line below (LuaMetaTeX logs, TeX
    /// Live 2026). Pins: a failed ConTeXt build had no error with a place.
    #[test]
    fn a_context_error_is_where_context_stopped() {
        let log = "tex error       > tex error on line 2 in file ./mid.tex: Undefined control sequence\n<line 3.2> \n    \
                   Before \\notacommand\n     after.\n1     \\starttext\n2 >>    Before \\notacommand after.\n";
        let got = parse_log(log, Path::new("/d"));
        assert_eq!((got.len(), got[0].line, got[0].error), (1, Some(2), true), "{got:?}");
        assert_eq!(got[0].message, "Undefined control sequence");
        assert_eq!(got[0].col, Some("  Before \\".len() as u64), "{got:?}");
        let log = "lua error       > lua error on line 5 in file ./luae.tex:\n\n\
                   token call, execute: [ctxlua]:3: attempt to index a nil value (local 'x')\nstack traceback:\n";
        let got = parse_log(log, Path::new("/d"));
        assert_eq!((got.len(), got[0].line), (1, Some(5)), "{got:?}");
        assert!(got[0].message.contains("attempt to index a nil value"), "{got:?}");
    }

    /// ConTeXt ends with success though a module or reference is missing, and gives MetaPost's error
    /// no line. Pins: a build missing its module was said to have no problem.
    #[test]
    fn what_context_says_without_a_line_is_said() {
        let log = "modules         > 'nosuch' is not found\nmetafun         > log > error: Improper 'addto'\n\
                   references      > start missing references\nreferences      >    1  [][fig:no]\n\
                   references      > stop missing references\nreferences      > 3 [a]\n";
        let got = parse_log(log, Path::new("/d"));
        let said: Vec<_> = got.iter().map(|g| (g.error, g.message.as_str(), code_of(&g.message))).collect();
        assert_eq!(
            said,
            [
                (false, "Module `nosuch' not found", Some("unresolved-file")),
                (true, "MetaPost: Improper 'addto'", None),
                (false, "Reference `fig:no' undefined", Some("undefined-reference")),
            ]
        );
    }

    /// `context` is often a link into TeX Live, itself linking to the engine. Called by the first,
    /// ConTeXt finds no files; called as the engine, it is no `context`.
    #[cfg(unix)]
    /// Pins `satex compile` saying only "bibtex failed (exit 2): (Error may have been on previous line)" at main.tex,
    /// and biber's errors at a line of its temporary copy, or none. The `.blg`s are those BibTeX 0.99e and biber 2.21
    /// wrote; warnings stay warnings.
    #[test]
    fn bibliography_tools_are_heard_at_the_database_line() {
        let dir = std::env::temp_dir().join(format!("satex-blg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bib = "@article{a1, author={A B}}\n\n@article{a3, year={twenty}}\n";
        std::fs::write(dir.join("refs.bib"), bib).unwrap();
        let bibtex = "Database file #1: refs.bib\nRepeated entry---line 16 of file refs.bib\n : @article{smith2020\n :                   ,\n\
                      I'm skipping whatever remains of this entry\nWarning--I'm ignoring dup's extra \"title\" field\n--line 26 of file refs.bib\n\
                      Warning--I didn't find a database entry for \"ghost\"\n(There were 1 error messages)\n";
        let biber = "[74] bibtex.pm:1519> INFO - Found BibTeX data source 'refs.bib'\n\
                     [97] Utils.pm:479> ERROR - BibTeX subsystem: /var/tmp/x/8fe4.utf8, line 61, syntax error: found \"journal\"\n\
                     [97] Biber.pm:132> WARN - legacy year field 'twenty' in entry 'a3' is not an integer\n\
                     [97] Biber.pm:132> WARN - I didn't find a database entry for 'ghost'\n";
        let heard = |program: &str, blg: &str| {
            std::fs::write(dir.join("main.blg"), blg).unwrap();
            let (said, erred) = placed(program, "main", &dir, &dir);
            let got = parse_log(&said.join("\n"), &dir);
            (erred, got.iter().map(|l| (l.line, l.col, l.error, l.message.clone())).collect::<Vec<_>>())
        };
        let (bt, bb) = (heard("bibtex", bibtex), heard("biber", biber));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            bt,
            (
                true,
                vec![
                    (Some(16), Some(18), true, "bibtex: Repeated entry".into()),
                    (Some(26), Some(1), false, "bibtex: I'm ignoring dup's extra \"title\" field".into())
                ]
            )
        );
        assert_eq!(
            bb,
            (
                true,
                vec![
                    (Some(61), Some(1), true, "biber: syntax error: found \"journal\"".into()),
                    (
                        Some(3),
                        Some(1),
                        false,
                        "biber: legacy year field 'twenty' in entry 'a3' is not an integer".into()
                    )
                ]
            )
        );
    }

    #[test]
    #[cfg(unix)] // the test builds its tree with symlinks
    fn context_is_called_in_its_own_folder() {
        let dir = std::env::temp_dir().join(format!("satex-at-home-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("live")).unwrap();
        std::fs::write(dir.join("live/luametatex"), "").unwrap();
        std::os::unix::fs::symlink("luametatex", dir.join("live/context")).unwrap();
        std::os::unix::fs::symlink(dir.join("live/context"), dir.join("context")).unwrap();
        let got = at_home(Some(dir.join("context")));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(got, dir.join("live/context").display().to_string());
        assert_eq!(at_home(None), "context");
    }

    #[test]
    fn a_bad_box_is_a_warning_at_its_first_line() {
        let log = "(./main.tex\nOverfull \\hbox (12.3pt too wide) in paragraph at lines 4--7\n[]\\OT1/cmr/m/n/10 x\n\n\
                   Underfull \\vbox (badness 10000) detected at line 9\n)";
        let got = parse_log(log, Path::new("/d"));
        assert_eq!(got.iter().map(|g| (g.line, g.error)).collect::<Vec<_>>(), [(Some(4), false), (Some(9), false)]);
        assert_eq!(got[0].path.as_deref(), Some(Path::new("/d/./main.tex")));
        assert!(got[0].message.contains("12.3pt too wide"), "{got:?}");
    }

    /// SyncTeX counts, in each `!` record, the bytes since the record before. A warm engine writes
    /// the pipe's name; swapping in the main file's name shortens it, and the next record must count
    /// that difference less. A record that loses a digit passes one byte on. Pins: counts viewers
    /// read stay right.
    #[test]
    fn synctex_data_renamed_counts_as_if_written_so() {
        let data = |name: &str, counts: [usize; 3]| {
            format!(
                "SyncTeX Version:1\nInput:1:{name}\nInput:2:/t/a.sty\n!{}\n{{1\n!{}\n}}1\n!{}\n",
                counts[0], counts[1], counts[2]
            )
        };
        // the first record counts the head (1000 with the pipe's name, 13 bytes longer than the file's)
        let (pipe, file) = ("/p/.satex-build/warm/in/d.tex", "/p/./d.tex");
        let less = pipe.len() - file.len();
        let (written, wanted) = (data(pipe, [1000, 9, 12]), data(file, [1000 - less, 8, 12]));
        let mut carried = 0;
        // fed in two parts, as the follower reads it: what was taken out is carried over
        let (head, tail) = written.split_at(written.find("!1000").unwrap());
        let mut got = renamed(head.as_bytes(), pipe.as_bytes(), file.as_bytes(), &mut carried);
        got.extend(renamed(tail.as_bytes(), pipe.as_bytes(), file.as_bytes(), &mut carried));
        assert_eq!(String::from_utf8(got).unwrap(), wanted);
    }

    #[test]
    fn a_finding_explains_only_the_message_about_its_key() {
        satex_rules::linter::install();
        let main = Path::new("main.tex");
        let finding = |code: &str, message: &str| record(main, Some(4), false, code, message.into(), None);
        let findings = [
            finding("space-after-command", "the space after \\TeX is lost"),
            finding("undefined-reference", "no `\\label{sec:nope}` anywhere"),
        ];
        let logged =
            |message: &str| Logged { path: None, line: Some(4), col: None, error: false, message: message.into() };
        let why = |message: &str| explain(&logged(message), &findings, &[], main).0["fix"].as_str().map(str::to_owned);
        assert_eq!(why("Reference `sec:nope' on page 1 undefined").as_deref(), Some("no `\\label{sec:nope}` anywhere"));
        // another key on that line: the rule's summary, not the finding about `sec:nope`
        assert!(why("Reference `sec:other' on page 1 undefined").is_some_and(|w| !w.contains("sec:nope")));
        // a citation: no finding of its rule there, so none of the others either
        assert!(why("Citation `knuth84' on page 1 undefined").is_some_and(|w| !w.contains("TeX")));
    }

    /// BibTeX's error stands at its database's line ([`placed`]), and the finding about that entry stands there
    /// too, so it explains the message: one error with the tool's words and the finding's advice. Pins the
    /// finding at the `\cite` line, leaving the message with only the rule's summary.
    #[test]
    fn a_finding_in_the_database_explains_the_tools_error() {
        let dir = std::env::temp_dir().join(format!("satex-explain-bib-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bib = dir.join("r.bib");
        std::fs::write(&bib, "@article{bad,\n author = {B}\n title = {X}\n}\n").unwrap();
        let found = record(
            &bib,
            Some(3),
            true,
            "malformed-bibliography-entry",
            "`bad` breaks off".into(),
            Some("add the comma".into()),
        );
        let logged = Logged {
            path: Some(bib.clone()),
            line: Some(3),
            col: None,
            error: true,
            message: "bibtex: I was expecting a `,' or a `}'".into(),
        };
        let (got, by) = explain(&logged, &[found], &[], &dir.join("main.tex"));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(by, Some(0));
        assert_eq!(got["fix"], "`bad` breaks off. add the comma");
    }

    /// A dumped preamble logs a missing package with no line. The analysis's finding about the same file
    /// still explains it: one error, not that message and the finding beside it. Pins a second `satex
    /// compile` that listed one missing package twice.
    #[test]
    fn a_message_without_a_line_is_explained_by_its_key() {
        satex_rules::linter::install();
        let main = Path::new("main.tex");
        let found = record(main, Some(2), true, "unresolved-file", "`gone.sty` is not installed".into(), None);
        let logged = |message: &str| Logged { path: None, line: None, col: None, error: true, message: message.into() };
        let (got, by) = explain(&logged("LaTeX Error: File `gone.sty' not found."), &[found], &[], main);
        assert_eq!((by, got["line"].as_u64()), (Some(0), Some(2)));
        // another file's message, or one with no key, is not this finding's
        assert_eq!(
            explain(&logged("LaTeX Error: File `other.sty' not found."), std::slice::from_ref(&got), &[], main).1,
            None
        );
        assert_eq!(explain(&logged("Emergency stop."), &[got], &[], main).1, None);
    }

    /// Bug: a misspelled package was reported at `\begin{document}`, where TeX noticed it, and a file ending inside an
    /// argument at no line at all, while the analysis knew both causes.
    #[test]
    fn an_error_points_at_the_cause_the_analysis_knows() {
        let main = Path::new("main.tex");
        let logged = |line, message: &str| Logged { path: None, line, col: None, error: true, message: message.into() };
        let package = record(main, Some(2), true, "unresolved-file", "`amsmth` is not installed".into(), None);
        let (got, by) = explain(&logged(Some(9), "LaTeX Error: File `amsmth.sty' not found."), &[package], &[], main);
        assert_eq!((by, got["line"].as_u64()), (Some(0), Some(2)));
        let why = "File ended while scanning use of \\frame: the argument never closes";
        let brace = record(main, Some(3), true, "raised-error", why.into(), None);
        let (got, by) = explain(&logged(None, "File ended while scanning use of \\frame."), &[brace], &[], main);
        assert_eq!((by, got["line"].as_u64()), (Some(0), Some(3)));
    }

    /// One missing package is one error: TeX's stop at the prompt for another name follows from it.
    /// Pins four errors for one fault, and a missing `\input` after another error that was lost.
    /// A stop for its own reason still counts.
    #[test]
    fn how_tex_stops_is_no_second_error() {
        let said = |log: &str| -> Vec<String> {
            parse_log(log, Path::new("/d")).into_iter().filter(|l| l.error).map(|l| l.message).collect()
        };
        let stop = |why: &str| {
            let end = "./a.tex:3:  ==> Fatal error occurred, no output PDF file produced!\n";
            format!(
                "./a.tex:3: Emergency stop.\n<read *> \n         \nl.3 \\begin\n          {{document}}^^M\n*** ({why})\n\n{end}"
            )
        };
        let missing = "./a.tex:2: LaTeX Error: File `gone.sty' not found.\n\n";
        let asked = stop("cannot \\read from terminal in nonstop modes");
        assert_eq!(said(&format!("{missing}{asked}")), ["LaTeX Error: File `gone.sty' not found."]);
        assert_eq!(said(&asked), ["Emergency stop: cannot \\read from terminal in nonstop modes"]);
        // LaTeX says a missing `\input` file with no place: after another error it still counts, at the stop
        let unplaced = format!(
            "./a.tex:1: Undefined control sequence.\nl.1 \\foo\n\n! LaTeX Error: File `gone.tex' not found.\n\n{asked}"
        );
        let got: Vec<_> = parse_log(&unplaced, Path::new("/d")).into_iter().map(|l| (l.line, l.message)).collect();
        assert_eq!(
            got,
            [
                (Some(1), "Undefined control sequence.".into()),
                (Some(3), "LaTeX Error: File `gone.tex' not found.".into())
            ]
        );
        let unended = stop("job aborted, no legal \\end found");
        let both = said(&format!("./a.tex:2: Undefined control sequence.\nl.2 \\foo\n\n{unended}"));
        assert_eq!(both, ["Undefined control sequence.", "Emergency stop: job aborted, no legal \\end found"]);
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// A log or SyncTeX data of a pass that was stopped anywhere is read as far as it goes.
    #[test]
    fn no_log_or_synctex_is_too_broken() {
        const OWN: [&str; 30] = [
            "! ",
            "l.",
            ":",
            "\n",
            "(",
            ")",
            "./a.tex",
            "[",
            "]",
            "LaTeX Warning: ",
            "Package ",
            "Class ",
            "Warning: ",
            "on input line ",
            "*** (",
            "Emergency stop.",
            "Undefined control sequence",
            "tex error",
            "lua error",
            "stack traceback:",
            "<",
            ">",
            "...",
            "\\",
            "Input:",
            "!9223372036854775807",
            "!",
            "1:",
            "error on line ",
            "in file ",
        ];
        for text in crate::util::broken(&OWN, 20, 8000) {
            parse_log(&text, Path::new("/p"));
            let mut less = -5;
            renamed(text.as_bytes(), b"a", b"long name", &mut less);
            replaced(text.as_bytes(), b"", b"x");
            replaced(text.as_bytes(), b"a", b"");
        }
    }
}
