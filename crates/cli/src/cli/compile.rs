//! `satex compile` builds with latexmk or the engine and explains each logged error and warning. Code the project brings
//! (latexmkrc, arara lines, Makefile) runs only in a [`trusted`] folder.
use crate::analysis::facts::Code;
use crate::util::ends::Ends as _;
use crate::util::lock;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::board::Board;
use super::{Context, Output};
use crate::project::trust;
use crate::queries::query::Record;
use crate::util::digest::bytes_hash;
use serde_json::json;

#[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Logged {
    path: Option<PathBuf>,
    line: Option<u64>,
    col: Option<u64>,
    error: bool,
    message: String,
}

pub struct Built {
    main: PathBuf,
    keep: PathBuf,
    job: String,
    logged: Vec<Logged>,
    failed: Option<String>,
    #[cfg_attr(not(unix), allow(dead_code))]
    head: String,
    stored: Option<Vec<Record>>,
    explaining: Option<crate::util::Locked>,
}

pub const ASIDE: &str = "SATEX_COMPILE_ASIDE";

impl Built {
    pub fn needs_analysis(&self, lint: bool) -> bool {
        self.stored.is_none() && (lint || self.logged.iter().any(|l| l.line.is_some()))
    }

    pub fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    fn file(&self, ext: &str) -> PathBuf {
        self.keep.join(format!("{}.{ext}", self.job))
    }

    pub fn is_aside(&self) -> bool {
        self.explaining.is_some()
    }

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

struct Place {
    main: PathBuf,
    dir: PathBuf,
    job: String,
    out_dir: Option<PathBuf>,
}

/// make, l3build and arara run nothing but the project's files, so naming one is consent.
fn trusted(settings: &crate::project::config::Config, system: Option<&str>, main: &Path) -> bool {
    matches!(system.unwrap_or(&settings.compile.system), "make" | "l3build" | "arara") || trust::trusted(settings, main)
}

/// An untrusted project's output stays below `dir`: its Makefile or latexmkrc must not send files elsewhere.
pub fn output_dir(project: &crate::project::build_files::Project, dir: &Path, trusted: bool) -> Option<PathBuf> {
    let at = dir.join(project.output_dir()?.0);
    (trusted || trust::inside(dir, &at).is_some()).then_some(at)
}

#[cfg(feature = "lsp")]
use crate::lsp::output_holds;

#[cfg(not(feature = "lsp"))]
fn output_holds(_: &crate::analysis::machine::Analysis, _: &Path, _: &str, _: &[&str]) -> Option<&'static str> {
    None
}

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

    fn keep(&self) -> PathBuf {
        self.at().join(KEEP)
    }

    fn at(&self) -> &Path {
        self.out_dir.as_ref().unwrap_or(&self.dir)
    }
}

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
    let mut before: Vec<(PathBuf, u64)> = Vec::new();
    let mut pending = first;
    let mut built: Option<String> = if first { None } else { crate::util::read_to_string(&place.main).ok() };
    let mut judge: Option<Judge> = None;
    let mut building = 0.0;
    let ours = whole(context.analysis).then_some(context.source);
    let skip = context.analysis.settings.compile.skip;
    loop {
        if !pending {
            let stale = judge.as_ref().is_none_or(|j| Some(&j.text) != built.as_ref() && j.cheaper(building));
            if skip
                && ours.is_none()
                && stale
                && let Some(text) = &built
            {
                judge = Some(Judge::start(text.clone(), place.main.clone(), context.analysis.settings.clone()));
            }
            // a build that broke off read fewer files, so the set only grows and a fix there still rebuilds
            files.extend(watched(&place, context.analysis));
            files.sort_unstable();
            files.dedup();
            let mut seen = watch::contents(&files);
            // an edit saved while the build ran is news, unless the build wrote it
            let wrote = outputs_of(&place.keep(), &place.dir, &place.job);
            for (now, file) in seen.iter_mut().zip(&files).filter(|(_, f)| !wrote.contains(f)) {
                if let Some((_, was)) = before.iter().find(|(f, _)| f == file) {
                    *now = *was;
                }
            }
            let count = crate::util::plural(files.len(), "file");
            let what = if auto { format!("watching {count}, auto-rebuild") } else { "idle, r rebuilds".into() };
            super::board::set(|v| v.watch = what.clone());
            board.fresh("watch", &what);
            let mut interrupt = || {
                if let Some((state, new)) = Dump::news() {
                    if new {
                        board.fresh("format", &state);
                    }
                    super::board::set(|v| v.format = state);
                }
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
            if !place.main.is_file() {
                let name = place.main.strip_prefix(&place.dir).unwrap_or(&place.main).display().to_string();
                board.say("waiting", &format!("{name} is gone, the watch waits for it"));
                continue;
            }
            if board.tty && !screen() {
                let rule = "─".repeat(60);
                anstream::eprintln!("{}", crate::util::style::paint(crate::util::style::SECONDARY, &rule));
            }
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
        before = files.iter().cloned().zip(watch::contents(&files)).collect();
        let (read, text) = before.iter().cloned().unzip::<_, _, Vec<PathBuf>, Vec<u64>>();
        let edited = move |wrote: &[PathBuf]| {
            let now = watch::contents(&read);
            read.iter().zip(now.iter().zip(&text)).any(|(f, (n, t))| n != t && !wrote.contains(f))
        };
        EDITED.set(auto.then(|| Box::new(edited) as Edited));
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

fn whole(run: &crate::analysis::machine::Analysis) -> bool {
    !run.facts.lines.is_empty() && !run.stopped()
}

type Edited = Box<dyn Fn(&[PathBuf]) -> bool>;
thread_local! {
    /// Under a watch: whether a file was edited since the build began, but for those the build wrote.
    static EDITED: std::cell::RefCell<Option<Edited>> = const { std::cell::RefCell::new(None) };
}

type Asked = (String, String, std::sync::mpsc::Sender<Option<&'static str>>);

/// The watch never waits for this run. Until it ends, no edit is skipped.
struct Judge {
    text: String,
    done: std::sync::Arc<std::sync::Mutex<Option<f64>>>,
    ask: std::sync::mpsc::Sender<Asked>,
}

impl Judge {
    fn start(text: String, main: PathBuf, cfg: crate::project::config::Config) -> Judge {
        let (ask, asked) = std::sync::mpsc::channel::<Asked>();
        let done = std::sync::Arc::new(std::sync::Mutex::new(None));
        let (read, ready) = (text.clone(), done.clone());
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

    fn cheaper(&self, build: f64) -> bool {
        self.secs().is_some_and(|s| s <= build)
    }

    fn holds(&self, built: &str, now: &str) -> Option<&'static str> {
        self.secs()?;
        let (answer, answered) = std::sync::mpsc::channel();
        self.ask.send((built.into(), now.into(), answer)).ok()?;
        answered.recv().ok().flatten()
    }
}

fn tally(records: &[Record]) -> (usize, usize) {
    let errors = records.iter().filter(|r| r["severity"] == "error").count();
    (errors, records.len() - errors)
}

fn messages(records: &[Record]) -> Vec<String> {
    let text = |r: &Record, k: &str| r.get(k).map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string));
    let mut out: Vec<(bool, String)> = records
        .iter()
        .map(|r| {
            let line = r.get("line").and_then(|l| l.as_u64()).map_or(String::new(), |l| format!(":{l}"));
            let at = text(r, "file").unwrap_or_default() + &line;
            let code = text(r, "code").unwrap_or_default();
            let message = text(r, "message").unwrap_or_default().replace('\n', " ");
            (r["severity"] != "error", format!("{at:<28} {code:<6} {message}"))
        })
        .collect();
    out.sort_by_key(|(warning, _)| *warning);
    out.into_iter().map(|(_, m)| m).collect()
}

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

fn head(logged: &[Logged], failed: &Option<String>, main: &Path, context: &Context) -> String {
    let settings = serde_json::to_vec(&context.analysis.settings).unwrap_or_default();
    let said =
        [format!("{logged:?}{failed:?}{main:?}").as_bytes(), context.source.as_bytes(), &settings].map(bytes_hash);
    format!("{}\t{said:016x?}\n", crate::util::program_id())
}

pub fn run(context: &Context, system: Option<&str>, view: bool) -> Result<Output, String> {
    let built = build_only(context, system, view)?;
    Ok(explained(built, context.analysis, true))
}

pub fn explained(built: Built, analysis: &crate::analysis::machine::Analysis, analyzed: bool) -> Output {
    if let Some(records) = built.stored {
        Board::new().note("satex: explained as the last build was, nothing the analysis read changed");
        return Output::Lint(records);
    }
    let c = &analysis.settings.compile;
    let wanted = built.needs_analysis(c.lint) && c.explain;
    let asked = wanted && analyzed;
    let findings = if asked { crate::linter::lint(analysis) } else { Vec::new() };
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
    if analysis.settings.compile.lint {
        let own = |f: &Record| f.get("origin").and_then(|o| o.as_str()) == Some("document");
        records.extend(findings.iter().zip(&used).filter(|(f, u)| !**u && own(f)).map(|(f, _)| f.clone()));
    }
    if let Some(status) = built.failed.as_ref().filter(|_| !built.logged.iter().any(|l| l.error)) {
        let message = format!("the build failed ({status}) without a TeX error in the log");
        records.push(record(&built.main, None, true, Code::Build.as_str(), message, None));
    }
    #[cfg(unix)]
    if asked && !analysis.stopped() {
        store(&built, analysis, &records);
    }
    Output::Lint(records)
}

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

#[cfg(unix)]
fn stored(keep: &Path, job: &str, head: &str) -> Option<Vec<Record>> {
    let key = crate::util::read_to_string(keep.join(format!("{job}.explained"))).ok()?;
    let written = std::fs::metadata(keep.join(format!("{job}.explained"))).and_then(|m| m.modified()).ok();
    holds(key.strip_prefix(head)?, written).then_some(())?;
    serde_json::from_slice(&crate::util::read_whole(keep.join(format!("{job}.explained.json"))).ok()?).ok()
}
#[cfg(unix)]
fn kpathsea(dir: &Path) -> String {
    let ask = |args: &[&str]| crate::util::process::kpsewhich(args, Some(dir));
    let (databases, path) = (ask(&["-all", "ls-R"]), ask(&["-show-path=tex"]));
    let mut key: String = databases.lines().filter(|l| !l.is_empty()).map(|l| stamp(Path::new(l), false)).collect();
    key.extend(searched(dir, &path).map(|d| stamp(&d, true)));
    key
}

#[cfg(unix)]
fn searched<'a>(dir: &'a Path, path: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
    let disk = path.trim().split(':').filter(|d| !d.starts_with("!!") && !d.is_empty() && *d != ".");
    disk.map(move |d| dir.join(d.trim_end_matches('/')))
}

#[cfg(not(unix))]
fn stored(_: &Path, _: &str, _: &str) -> Option<Vec<Record>> {
    None
}

/// Builds. A document that names no engine and fails is built again with the engine that gets past the error.
pub fn build_only(context: &Context, system: Option<&str>, view: bool) -> Result<Built, String> {
    let settled = other_engine(context, None);
    let context = &settled.as_ref().map_or(*context, |analysis| Context { analysis, ..*context });
    let built = build_once(context, system, view)?;
    let Some(analysis) = &other_engine(context, Some(&built)) else { return Ok(built) };
    let (was, now) = (&context.analysis.plugins.program, &analysis.plugins.program);
    Board::new().say("engine", &format!("{was} fails, building with {now} (`% !TeX program = {now}` keeps it)"));
    build_once(&Context { analysis, ..*context }, system, view)
}

/// The document under the engine that runs of it found, where that is not the default: `failed` starts such runs.
fn other_engine(context: &Context, failed: Option<&Built>) -> Option<crate::analysis::machine::Analysis> {
    let plugins = &context.analysis.plugins;
    let default = plugins.source(crate::plugins::Kind::Engine) == "default";
    let main = context.analysis.main_path();
    let source = (default && plugins.kernel == crate::plugins::Kernel::Latex)
        .then(|| crate::project::overlay::read_to_string(main).ok())??;
    let cfg = &context.analysis.settings;
    if let Some(built) = failed {
        let error = built.logged.iter().find(|l| l.error)?;
        let own = error.path.as_ref().is_some_and(|p| p.file_name() == main.file_name());
        let line = error.line.filter(|_| own).and_then(|l| u32::try_from(l).ok());
        crate::analysis::machine::Machine::find_engine(&source, line, main, cfg);
    }
    let sketch = crate::analysis::machine::Analysis::sketch(&source, &[main.to_path_buf()], cfg, Vec::new());
    (sketch.plugins.engine != plugins.engine).then_some(sketch)
}

fn build_once(context: &Context, system: Option<&str>, view: bool) -> Result<Built, String> {
    #[cfg(not(target_os = "emscripten"))]
    super::group::die_together();
    let analysis = context.analysis;
    let place = Place::of(analysis, system);
    let Place { main, dir, job, out_dir } = &place;
    let (main, dir, job, out_dir) = (main.clone(), dir.clone(), job.clone(), out_dir.clone());
    let file = main.file_name().and_then(|f| f.to_str()).ok_or("the document has no file name")?;
    let project = &analysis.project;
    let trusted = trusted(&analysis.settings, system, &main);
    // A text that satex 0.2.5 kept must be back in place before its folder may go.
    #[cfg(target_os = "linux")]
    super::warm::reclaim_all(&dir);
    let log_path = out_dir.clone().unwrap_or_else(|| dir.clone()).join(format!("{job}.log"));
    let engine = analysis.plugins.engine;
    let latex = analysis.plugins.kernel == crate::plugins::Kernel::Latex;
    let plain = analysis.plugins.kernel.is_plain_family();
    let develops = format!("{}-dev", engine.program());
    let program = match latex || analysis.plugins.program.is_empty() {
        true if analysis.plugins.program.ends_with("-dev") => develops.as_str(),
        true => engine.program(),
        false => analysis.plugins.program.as_str(),
    };
    let context_run = analysis.plugins.kernel == crate::plugins::Kernel::Context;
    let named = analysis.distribution.discovery == crate::caches::distribution::Discovery::Configured
        || analysis.settings.texlive.year.is_some();
    let found = |p: &str| match named {
        true => analysis.distribution.program(p),
        false => crate::project::paths::which(p).ok(),
    };
    let context_program = context_run.then(|| at_home(found("context")));
    let program = context_program.as_deref().unwrap_or(program);
    let out_dir = out_dir.filter(|_| !context_run);
    // Knuth's `tex` writes DVI only, so pdfTeX runs the same plain format.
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
    let configured = arara || project.files.iter().any(|f| f.tool == "latexmk" || f.tool == "tectonic");
    let asked = if asked == "satex" && configured { "auto" } else { asked };
    let mut preamble = String::new();
    // latexmk puts both into commands that it hands to a shell
    let below = out_dir.as_deref().map(|o| o.strip_prefix(&dir).unwrap_or(o).to_string_lossy());
    let plain_names = stands_for_itself(file, true) && below.is_none_or(|o| stands_for_itself(&o, true));
    let chosen = match asked {
        "auto" if arara && trusted && installed("arara") => "arara",
        "auto" if dir.join("Tectonic.toml").is_file() && installed("tectonic") => "tectonic",
        "auto"
            if latex && configured && !(arara && !trusted) && rc.is_none() && plain_names && installed("latexmk") =>
        {
            "latexmk"
        }
        "satex" if context_run => "engine",
        "auto" if latex => "satex",
        "auto" => "engine",
        "engine" => "engine",
        "satex" => "satex",
        "latexmk" if !plain_names => {
            return Err(
                "latexmk hands the file and output folder names to a shell: rename them or use `--system satex`"
                    .to_string(),
            );
        }
        s @ ("latexmk" | "arara" | "tectonic" | "make" | "l3build") if installed(s) => s,
        s @ ("latexmk" | "arara" | "tectonic" | "make" | "l3build") => return Err(format!("{s} is not installed")),
        other => {
            return Err(format!(
                "unknown build system `{other}`: latexmk, arara, tectonic, make, l3build, engine or satex"
            ));
        }
    };
    drop_old_format_links(place.at(), &format_root(analysis, &place));
    if !trusted {
        no_links_out(place.at(), &job)?;
    }
    let old = trust::claim(&dir, place.at()).map_err(|e| format!("cannot create {}: {e}", place.keep().display()))?;
    if let Some(old) = old {
        Board::new().say("moved", &format!("{KEEP} of an older satex or a stranger to {}", old.display()));
    }
    // one build at a time per output directory: a second (a watch, the gui, another shell) waits
    let _lock = exclusive(&place.keep(), &job)?;
    supersede(&place.keep(), &job);
    if recover(&place.keep(), &dir, &job) {
        Board::new().say("recovered", "the last build was cut off: the files it was writing are made anew");
    }
    // an untrusted rc's folders for TeX's search paths run no code, so the build keeps them
    let paths = &analysis.settings.paths;
    *lock(&PATHS) = match rc.is_some() {
        true => crate::project::paths::effective_all(project, paths, &dir)
            .into_iter()
            .filter(|p| p.source == crate::project::paths::Source::Latexmkrc)
            .map(|p| (p.variable, p.raw))
            .collect(),
        false => Vec::new(),
    };
    if let Some(path) = analysis.distribution.bin.as_deref().filter(|_| named).and_then(with_bin) {
        lock(&PATHS).push(("PATH", path));
    }
    let configs: Vec<String> = analysis.settings.given.files.iter().map(|p| seen(p)).collect();
    if !configs.is_empty() {
        Board::new().say("config", &configs.join(", "));
    }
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
    QUIET.set(chosen == "satex" || (chosen == "latexmk" && analysis.settings.verbose == 0));
    VERBOSE.set(analysis.settings.verbose);
    super::board::set(|v| {
        (v.doc, v.engine, v.system) = (file.to_string(), program.to_string(), chosen.to_string());
        if chosen != "satex" {
            (v.format, v.plan, v.warm, v.memoize) = ("-".into(), String::new(), String::new(), String::new());
        }
    });
    let status = match chosen {
        // never `--verbose` for arara: it leaves each tool's input open, and TeX waits at `?` forever
        "arara" => build("arara", &[], file, &dir)?,
        "tectonic" => {
            let mut args = vec!["-X", "compile", "--synctex", "--keep-logs", "--keep-intermediates"];
            args.extend((!trusted).then_some("--untrusted"));
            build("tectonic", &args, file, &dir)?
        }
        "make" => build("make", &[], "", &dir)?,
        "l3build" => build("l3build", &["doc"], "", &dir)?,
        // latexmk reads the latexmkrc. The engine is ours only where that names none.
        "latexmk" => {
            let rcs = if trusted { Vec::new() } else { user_rc_only(own_rc.as_deref()) };
            let at = out_dir.as_ref().filter(|_| !trusted).map(|d| format!("-outdir={}", d.display()));
            let mut args: Vec<&str> = rcs.iter().chain(&at).map(String::as_str).collect();
            args.extend(["-interaction=nonstopmode", "-file-line-error", "-synctex=1", "-f", "-pv-", "-pvc-"]);
            let setting = |key: &str| project.setting(key).filter(|_| trusted);
            let runs;
            if !["pdf_mode", "pdflatex", "lualatex", "xelatex", "latex"].iter().any(|k| setting(k).is_some()) {
                if engine.has_ptex() {
                    args.extend(["-e", "$dvipdf=q(dvipdfmx %O -o %D %S)", "-e"]);
                }
                if engine.has_ptex() || program.ends_with("-dev") {
                    runs = format!("${}=q({program} %O %S)", engine.props().format.latexmk.command);
                    args.extend((!engine.has_ptex()).then_some("-e"));
                    args.push(&runs);
                }
                args.push(engine.props().format.latexmk.flag);
            }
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
                d.outputs = outputs_of(&place.keep(), &dir, &job);
            }
            let keep = place.keep();
            let _ = std::fs::create_dir_all(&keep);
            if let Some(d) = dump.as_mut().filter(|d| !d.usable()) {
                d.env = latexmk_env(&dir, &rcs);
            }
            let state = dump.as_ref().map_or_else(|| "none".to_string(), Dump::state);
            prune(&root, analysis.settings.compile.format_size.as_u64(), analysis.settings.compile.format_days);
            // Unix runs the command through a shell, so each pass can ask for a format dumped mid-run.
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
                    .filter(|f| stands_for_itself(f, true))
                    .map(|f| format!("{PROGNAME} -fmt=\"{f}\"")),
            };
            let rule = fmt.map(|f| [format!("$satex_fmt = q{{{f}}}"), "$pdflatex =~ s/%O/$satex_fmt %O/".to_string()]);
            let c = &analysis.settings.compile;
            let satex = std::env::current_exe().ok().map(|e| e.display().to_string());
            let keep_at = keep.canonicalize().map(|k| k.display().to_string()).ok();
            let snap_rule = satex
                .zip(keep_at)
                .filter(|_| cfg!(target_os = "linux") && latex && c.snapshots != crate::project::config::Snapshots::Off && snap_fits(&now, file, c.snapshot_lines))
                .filter(|(s, k)| stands_for_itself(s, false) && stands_for_itself(k, false))
                .map(|(s, k)| {
                    let (grain, hours, lines) = (c.snapshots.as_str(), c.snapshot_hours, c.snapshot_lines);
                    let wrap = format!(
                        "{s} --compile-snap {k} {grain} {hours} {lines} {} {} {} ",
                        c.snapshot_ms, c.snapshot_holders, c.snapshot_memory
                    );
                    format!(
                        r#"for my $c (\$pdflatex, \$lualatex, \$xelatex) {{ $$c = q{{{wrap}}} . $$c if $$c =~ /^[\w-]+ / && $$c !~ /[;&|<>`]/ }}"#
                    )
                });
            for e in rule.iter().flatten().chain(snap_rule.iter()) {
                args.extend(["-e", e.as_str()]);
            }
            // skips `.aux` lines that only the next run's reader reads: `\@writefile` of a list the pass writes itself
            args.extend(["-e", HASH_IGNORE]);
            let biber = (!trusted).then(|| format!("$biber =~ s/%O/{} %O/", own_biber_conf()));
            args.extend(biber.iter().flat_map(|rule| ["-e", rule.as_str()]));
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
                // never again after the format broke a pass the preamble does not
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
            let now = crate::util::read_to_string(&main).unwrap_or_else(|_| context.source.to_string());
            let (status, dumped) =
                own(program, latex, &now, file, &job, &dir, &at, c, warm, &format_root(analysis, &place), trusted)?;
            preamble = dumped;
            status
        }
        "engine" if context_run => build(program, &["--nonstopmode"], file, &dir)?,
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
    let mut logged = parse_log(&preamble, &dir);
    logged.extend(parse_log(&String::from_utf8_lossy(&log), &dir));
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
    let passed = super::board::last_pass();
    Board::new().say("program", &ran(chosen, program, passed.as_deref()));
    // the engine's log, then the bibliography program's
    for log in [log_path.clone(), log_path.with_extension("blg")].iter().filter(|l| l.is_file()) {
        Board::new().say("log", &seen(log));
    }
    super::board::set(|v| v.log_file = log_path.display().to_string());
    if VIEW_LOG.swap(false, std::sync::atomic::Ordering::SeqCst) {
        open_log();
    }
    let head = head(&logged, &failed, &main, context);
    let keep = place.keep();
    let stored = stored(&keep, &job, &head).filter(|_| !logged.is_empty());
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

/// A surviving `.building` mark means the last build was cut off and its outputs may end mid-line.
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

fn outputs_of(keep: &Path, dir: &Path, job: &str) -> Vec<PathBuf> {
    let text = crate::util::read_to_string(keep.join(format!("{job}.outputs"))).unwrap_or_default();
    text.lines().filter_map(|p| dir.join(p).canonicalize().ok()).collect()
}

/// What TeX said of a preamble it read from the format at `base`.
fn preamble_log(base: &Path) -> String {
    crate::util::read_to_string(format!("{}.log", base.display())).unwrap_or_default()
}

fn finished(keep: &Path, dir: &Path, job: &str, out: Option<&Path>) {
    let fls = crate::util::read_to_string(out.unwrap_or(dir).join(format!("{job}.fls"))).unwrap_or_default();
    let mut outputs: Vec<&str> = fls.lines().filter_map(|l| l.strip_prefix("OUTPUT ")).collect();
    outputs.sort_unstable();
    outputs.dedup();
    let _ = crate::util::write_atomic(&keep.join(format!("{job}.outputs")), outputs.join("\n").as_bytes());
    let _ = std::fs::remove_file(keep.join(format!("{job}.building")));
}

fn format_root(analysis: &crate::analysis::machine::Analysis, place: &Place) -> PathBuf {
    let cache = crate::caches::format::enabled_cache_dir(&analysis.settings);
    let root = cache.map(|c| c.join("formats")).unwrap_or_else(|| place.keep());
    // the link to a format and its dump run from other folders
    std::path::absolute(&root).unwrap_or(root)
}

const OWN: [&str; 16] =
    ["aux", "toc", "lof", "lot", "out", "bbl", "ind", "nav", "snm", "vrb", "gls", "acr", "nls", "loa", "lol", "thm"];
/// An `.aux` is compared without the `\@writefile` lines of lists in [`OWN`], which are compared on their own.
pub(super) fn unread(ext: &str, text: Vec<u8>) -> Vec<u8> {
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

const HASH_IGNORE: &str = r"$hash_calc_ignore_pattern{aux} = join q!|!, grep { length } ($hash_calc_ignore_pattern{aux} // q!!), q!^\\\@writefile[{]!";

fn user_rc_only(own: Option<&Path>) -> Vec<String> {
    let own = own.map(|rc| ["-r".to_string(), rc.display().to_string()]);
    std::iter::once("-norc".to_string()).chain(own.into_iter().flatten()).collect()
}

/// biber reads a `biber.conf` beside the document, which can name the file it writes: the user's own, or none.
fn own_biber_conf() -> String {
    let own = crate::project::paths::home_dir().map(|h| h.join(".biber.conf")).filter(|c| c.is_file());
    match own.map(|c| c.display().to_string()).filter(|c| stands_for_itself(c, false)) {
        Some(own) => format!("--configfile={own}"),
        None => "--noconf".to_string(),
    }
}

/// latexmk's rc files run first and may set variables (`ensure_path('TEXINPUTS', …)`).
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

pub fn rests(ext: &str) -> bool {
    OWN.contains(&ext)
}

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

/// A state folder moved aside (`trust::claim`) holds satex's link to a format in its cache `formats`, which
/// [`no_links_out`] would take for a stranger's. Any other link stays, for that check to refuse.
fn drop_old_format_links(at: &Path, formats: &Path) {
    let entries = |d: &Path| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path());
    let old = |p: &PathBuf| {
        let name = p.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_prefix(KEEP));
        name.is_some_and(|rest| rest.starts_with(".old-")) && p.symlink_metadata().is_ok_and(|m| m.is_dir())
    };
    for link in entries(at).filter(old).flat_map(|d| entries(&d)) {
        let to = std::fs::read_link(&link).ok();
        if to.is_some_and(|to| to.extension().is_some_and(|e| e == "fmt") && to.ancestors().nth(2) == Some(formats)) {
            let _ = std::fs::remove_file(&link);
        }
    }
}

/// Engines write through links, so a project could make a build overwrite a file of the user's.
fn no_links_out(at: &Path, job: &str) -> Result<(), String> {
    let written = |p: &Path| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let own = name.strip_prefix(job).is_some_and(|rest| rest.starts_with('.')) && is_build_output(p);
        own || name.ends_with(".aux")
    };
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

pub const KEEP: &str = trust::STATE;

fn seed() -> &'static str {
    static SEED: std::sync::OnceLock<&str> = std::sync::OnceLock::new();
    SEED.get_or_init(|| {
        let ltx =
            crate::util::read_whole(crate::util::process::kpsewhich(&["latex.ltx"], None).trim()).unwrap_or_default();
        let needle = b"\\@abspage@last";
        SEEDS[usize::from(!ltx.windows(needle.len()).any(|w| w == needle))]
    })
}

/// Kernels before 2020-10 (TeX Live 2019) write no `\@abspage@last`. Asking `kpsewhich` which kernel it is would cost
/// half an edit's build.
const SEEDS: [&str; 2] = ["\\relax \n\\gdef \\@abspage@last{1}\n", "\\relax \n"];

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
    args.push("-recorder".into());
    // XeTeX's xdvipdfmx takes a third to half of a pass, so passes write `.xdv` and it runs once after the last, as latexmk does
    if matches!(program, "xelatex" | "xetex") {
        args.push("-no-pdf".into());
    }
    if at != dir {
        args.push(format!("-output-directory={}", at.display()));
    }
    // A dumped preamble would not read an option given before the file, and pdfTeX reads a `%&format` line only from
    // the file it is given.
    let fls = at.join(format!("{job}.fls"));
    let memoize = memoize && !source.starts_with("%&");
    let mark = keep.join(format!("{job}.memoize"));
    let log = at.join(format!("{job}.log"));
    let own = crate::plugins::memoize::may_load(source, &log) && !(mark.is_file() && !source.contains("memoize"));
    let pictures = match memoize && program == "pdflatex" && !own {
        true => crate::plugins::memoize::auto(source, &dir.join(file), &fls, dir, c.memoize_pictures),
        false => None,
    };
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
    let snaps = cfg!(target_os = "linux")
        && latex
        && !memoize
        && c.snapshots != crate::project::config::Snapshots::Off
        && snap_fits(source, file, c.snapshot_lines);
    let warm = warm && !snaps;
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
    if let Some(d) = dump.as_mut() {
        d.outputs = outputs_of(&keep, dir, job);
    }
    let pointer = keep.join(format!("{job}.format"));
    let _ = match &dump {
        Some(d) => crate::util::write_atomic(&pointer, d.fmt.display().to_string().as_bytes()),
        None => std::fs::remove_file(&pointer),
    };
    let formats = |args: &[String]| args.iter().any(|a| a.starts_with("-fmt="));
    // `-progname` only with an output directory: without one, a warm engine's recorder file would land in a stamped directory
    let named = (at != dir).then_some(PROGNAME);
    let read = |ext: &str| crate::util::read_whole(at.join(format!("{job}.{ext}"))).unwrap_or_default();
    let rested = || -> Vec<Vec<u8>> { OWN.iter().map(|e| unread(e, read(e))).collect() };
    let read_back = || -> Vec<bool> {
        let fls = String::from_utf8_lossy(&read("fls")).into_owned();
        let inputs: Vec<&str> = fls.lines().filter_map(|l| l.strip_prefix("INPUT ")).collect();
        OWN.iter().map(|e| inputs.iter().any(|i| i.ends_with(&format!("{job}.{e}")))).collect()
    };
    let board = Board::new();
    let (mut tooled, mut tool_failures, mut tool_broke) = tools(job, dir, at, &keep, trusted)?;
    let done = keep.join(format!("{job}.done"));
    let origin = keep.join(format!("snap-{job}")).join(ORIGIN);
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
        let base = snaps.then(|| origin.clone()).or(dump.map(|d| d.fmt)).filter(|_| read);
        let dumped = base.map(|b| preamble_log(&b)).unwrap_or_default();
        let status = std::os::unix::process::ExitStatusExt::from_raw(raw);
        return Ok((failing(status, tool_broke), said_by_tools(dumped, &tool_failures)));
    }
    let _ = std::fs::remove_file(&done);
    let ask = |args: &[&str]| {
        Command::new("kpsewhich").args(args).envs(engine_env()).stdout(std::process::Stdio::piped()).spawn().ok()
    };
    let asked = [ask(&["-all", "ls-R"]), ask(&["-show-path=tex"])];
    let aux = at.join(format!("{job}.aux"));
    if latex && aux.symlink_metadata().is_err() {
        crate::util::write_atomic(&aux, seed().as_ref()).map_err(|e| format!("{}: {e}", aux.display()))?;
    }
    let mut was = rested();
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
    let format = match &dump {
        None => format!("none ({})", none.unwrap_or("no preamble")),
        Some(d) => d.state(),
    };
    board.fresh("format", &format);
    prune(store, c.format_size.as_u64(), c.format_days);
    let warm_text = if warm { "warm engine" } else { "" };
    super::board::set(|v| (v.plan, v.format, v.warm, v.memoize) = (plan, format, warm_text.into(), memo_text));
    for t in tooled.drain(..) {
        board.say("tools", &t);
    }
    let stats_path = keep.join(format!("{job}.stats"));
    let (last_stats, mut stats) = (super::board::Stats::load(&stats_path), Vec::new());
    super::board::previous(last_stats.clone());
    let (mut status, mut ran, mut rest, mut cut) = (None, 0, false, false);
    let command = |args: &[String]| -> Vec<String> {
        // web2c opens its input once to look for a `%&format` line, which would consume the pipe and leave TeX waiting
        let last = ["-no-parse-first-line", piped_arg.as_str()];
        let words = [program].into_iter().chain(args.iter().map(String::as_str)).chain(last);
        words.map(str::to_string).collect()
    };
    // a pass cut off takes the PDF with it, so the one before the build is put aside
    let pdf = at.join(format!("{job}.pdf"));
    let good = keep.join(format!("{job}.good.pdf"));
    if complete(&pdf) {
        let _ = crate::util::copy(&pdf, &good);
    }
    // stamped by the file system's clock, which the files of the build are compared with
    let began_at = keep.join(format!("{job}.began"));
    let _ = crate::util::write_atomic(&began_at, b"");
    let since = std::fs::metadata(&began_at).and_then(|m| m.modified()).ok();
    // the format the last pass read its preamble from: its files without their ending
    let mut began: Option<PathBuf> = None;
    for _ in 0..passes.max(1) {
        ran += 1;
        let pass_started = std::time::Instant::now();
        let log_before = file_stamp(&at.join(format!("{job}.log")));
        if let Some(d) = dump.as_ref().filter(|d| !formats(&args) && d.usable()) {
            args.extend(named.iter().map(|p| p.to_string()).chain([format!("-fmt={}", d.linked(&keep).display())]));
        }
        let mut formatted = formats(&args);
        super::board::pass_started(ran, super::board::Stats::like(&last_stats, ran as usize, formatted));
        let pass_args: Vec<&str> = args.iter().map(String::as_str).collect();
        let whole =
            |name: &str| format!("{}/./{name}", dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf()).display());
        let followed = follow(at, job, &keep, warm.then(|| (piped.clone(), whole(main))));
        let snapped = snaps.then(|| snapped(program, &args, &keep, dir, at, main, job, c)).flatten();
        let ran_warm = snapped
            .is_none()
            .then(|| warmed(warm && formatted, &keep, dir, &command(&args), main, &at.join(format!("{job}.log"))))
            .flatten();
        if ran_warm.is_some() {
            // A warm engine read a pipe, so the log and `.fls` are given the main file's name as a fresh pass writes
            // it.
            let given = (format!("**{piped}"), format!(" %&-line parsing enabled.\n**{main}"));
            for (ext, name) in [("log", format!("./{main}")), ("fls", main.to_string())] {
                let path = at.join(format!("{job}.{ext}"));
                let text = crate::util::read_whole(&path).unwrap_or_default();
                let text = replaced(&text, given.0.as_bytes(), given.1.as_bytes());
                let _ = crate::util::write_atomic(&path, &replaced(&text, piped.as_bytes(), name.as_bytes()));
            }
        }
        // a pass resumed from a snapshot read the preamble as the pass before it did
        formatted = snapped.as_ref().map_or(formatted, |s| s.2);
        began = match &snapped {
            _ if !formatted => None,
            Some(_) => Some(origin.clone()),
            None => dump.as_ref().map(|d| d.fmt.clone()),
        };
        let ran_pass = match (snapped.as_ref().map(|s| s.0), ran_warm) {
            (Some(status), _) | (_, Some(status)) => Ok(status),
            _ => build(program, &pass_args, file, dir),
        };
        followed.finish();
        stats.push(super::board::pass_ended(formatted));
        let ended = ran_pass?;
        status = Some(ended);
        // nothing it left is read, nor held against the preamble
        if ended.code().is_none() {
            break;
        }
        let failures;
        (tooled, failures, tool_broke) = tools(job, dir, at, &keep, trusted)?;
        tool_failures = failures;
        let mut extracted = false;
        for (args, script, extern_) in crate::plugins::memoize::extractions(job, at).into_iter().filter(|_| memoize) {
            build("pdftex", &args.each_ref().map(String::as_str), &script, at)?;
            extracted |= at.join(extern_).is_file();
        }
        let now = rested();
        let log = String::from_utf8_lossy(&read("log")).into_owned();
        // A pass that wrote no log died while reading the format, which counts as a broken format.
        let silent = file_stamp(&at.join(format!("{job}.log"))) == log_before;
        if let Some(d) = dump.take_if(|_| formatted && (silent || log.contains(BROKEN))) {
            // one removed under the pass is no fault of the preamble
            if d.at("fmt").is_file() {
                d.refuse();
            }
            // nor may a snapshot of that run be resumed
            let _ = std::fs::remove_file(origin.with_file_name("session"));
            began = None;
            args.retain(|a| !a.starts_with("-fmt=") && a != PROGNAME);
            continue;
        }
        if unfinished(ended, log.as_bytes()) {
            rest = false;
            break;
        }
        // A file not there before the pass may be read by the next one (a first `.toc`).
        let back = read_back();
        let moved: Vec<String> = (OWN.iter().zip(&back).zip(now.iter().zip(&was)))
            .filter(|((_, read), (n, w))| n != w && (**read || w.is_empty()))
            .map(|((e, _), _)| format!("{job}.{e}"))
            .collect();
        let asked = log.contains("Rerun to get") || log.contains("Label(s) may have changed");
        let resumed = snapped.as_ref().and_then(|s| s.1.clone());
        let whole = !resumed.as_ref().is_some_and(|r| r.starts_with("resumed"));
        let how =
            [(ran_warm.is_some(), "warm"), (whole && formatted, "format"), (whole && !formatted, "full preamble")];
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
        let shown = at.join(format!("{job}.pdf")).is_file();
        let watched = EDITED.with_borrow(|e| {
            let fls = String::from_utf8_lossy(&read("fls")).into_owned();
            let wrote = fls.lines().filter_map(|l| dir.join(l.strip_prefix("OUTPUT ")?).canonicalize().ok());
            e.as_ref().map(|edited| edited(&wrote.collect::<Vec<_>>()))
        });
        // the next build begins with what this one found out
        if watched == Some(true) {
            cut = true;
            break;
        }
        if watched.is_some() && shown && ran < passes {
            board.say("pdf", &format!("{job}.pdf is new, its references may still change"));
        }
    }
    if !trusted && glossary_style(&String::from_utf8_lossy(&read("aux"))).is_some_and(|s| s.ends_with(".xdy")) {
        untrusted("xindy");
    }
    let mut status = status.ok_or("no pass ran")?;
    if let Some(driven) = drive(program, &at.join(format!("{job}.log")), dir)?.filter(|_| status.success()) {
        status = driven;
    }
    if let Some(d) = dump.as_ref().filter(|d| !formats(&args) && d.usable()) {
        args.extend(named.iter().map(|p| p.to_string()).chain([format!("-fmt={}", d.linked(&keep).display())]));
    }
    // not the document's result: nothing of the build stands for the next one
    let lost = unfinished(status, &read("log"));
    if lost {
        rest = false;
        if let Some(since) = since {
            cut_off(at, job, since, &good);
        }
    }
    let _ = std::fs::remove_file(&good);
    let dumped = began.as_deref().map(preamble_log).unwrap_or_default();
    // waited for also when unused, or a long-lived `satex gui` keeps zombies
    let [databases, path] = asked.map(|c| c.and_then(|c| c.wait_with_output().ok()).map(|o| o.stdout));
    let [databases, path] = [databases, path].map(|o| String::from_utf8_lossy(&o.unwrap_or_default()).into_owned());
    // Only a build that rested gives what the next would, failed or not.
    #[cfg(unix)]
    if rest {
        let raw = std::os::unix::process::ExitStatusExt::into_raw(status);
        let store = dump.as_ref().and_then(|d| d.fmt.parent());
        let read = reads(dir, at, job, &keep, began.as_deref().zip(store), &databases, &path);
        // the stamps are of the files as they are now, which the passes may not have read
        if !since.is_some_and(|since| edited_since(dir, at, job, since)) {
            let _ = crate::util::write_atomic(&done, format!("{head}{raw}\n{read}").as_bytes());
        }
    }
    #[cfg(not(unix))]
    let _ = (rest, head, databases, path, clock);
    let secs = started.elapsed().as_secs_f64();
    if !lost {
        let _ = crate::util::write_atomic(&counted, ran.to_string().as_bytes());
        super::board::Stats::store(&stats_path, &stats);
    }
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
        _ if cut => "stopped for a newer edit",
        _ => "pass limit hit, references may be stale (compile.passes)",
    };
    board.tell("done", &format!("{ran} pass{} in {secs:.2} s, {settled}", if ran == 1 { "" } else { "es" }));
    #[cfg(not(target_os = "linux"))]
    let _ = (warm, command);
    // A warm engine saves only the format's loading, so it needs a format.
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

/// Whether a file the last pass read and did not write changed after `since`: its contents, or what its name leads to.
#[cfg(unix)]
fn edited_since(dir: &Path, at: &Path, job: &str, since: std::time::SystemTime) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let since = since.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let fls = crate::util::read_to_string(at.join(format!("{job}.fls"))).unwrap_or_default();
    let written: std::collections::HashSet<&str> = fls.lines().filter_map(|l| l.strip_prefix("OUTPUT ")).collect();
    let own = |p: &Path| {
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or_default();
        ext == "fmt" || p.file_stem().is_some_and(|s| s == job) && OWN.contains(&ext)
    };
    let read = fls.lines().filter_map(|l| l.strip_prefix("INPUT ")).filter(|p| !written.contains(p));
    read.map(|p| dir.join(p)).filter(|p| !own(p)).any(|p| {
        std::fs::metadata(p)
            .is_ok_and(|m| std::time::Duration::new(m.ctime().max(0) as u64, m.ctime_nsec() as u32) >= since)
    })
}

/// An engine a signal ended, or one that failed before the line that closes a log (a full disk, a folder it cannot
/// write), tells nothing of the document.
fn unfinished(status: std::process::ExitStatus, log: &[u8]) -> bool {
    let closed = |l: &[u8]| l.starts_with(b"Output written on ") || l.starts_with(b"No pages of output");
    status.code().is_none() || !status.success() && !log.split(|&b| b == b'\n').any(closed)
}

fn complete(pdf: &Path) -> bool {
    let tail = crate::util::read_whole(pdf).unwrap_or_default();
    tail[tail.len().saturating_sub(1024)..].windows(5).any(|w| w == b"%%EOF")
}

/// Removes the files of [`OWN`] written since `since`, which may end mid-line, and puts the PDF at `good` back where
/// the build's is gone or cut.
fn cut_off(at: &Path, job: &str, since: std::time::SystemTime, good: &Path) {
    for ext in OWN {
        let path = at.join(format!("{job}.{ext}"));
        if std::fs::metadata(&path).and_then(|m| m.modified()).is_ok_and(|t| t >= since) {
            let _ = std::fs::remove_file(path);
        }
    }
    let pdf = at.join(format!("{job}.pdf"));
    if !complete(&pdf) && good.is_file() {
        let _ = std::fs::rename(good, pdf);
    }
}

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

fn said_by_tools(mut said: String, failures: &[String]) -> String {
    for f in failures {
        said.push_str(&format!("\n{f}\n"));
    }
    said
}

/// Whether latexmk and the shell it starts read `word`, a path put into a command of theirs, as the text it is: in
/// double quotes (`quoted`) or bare. A folder's name is not the user's word, and `$(…)` in one would run.
fn stands_for_itself(word: &str, quoted: bool) -> bool {
    let special = |c: char| "{}%\"$`".contains(c) || cfg!(unix) && c == '\\';
    let apart = |c: char| c.is_whitespace() || "';&|<>()[]*?#~!".contains(c);
    !word.contains(|c: char| special(c) || !quoted && apart(c))
}

#[cfg(target_os = "linux")]
fn snap_fits(source: &str, file: &str, lines: usize) -> bool {
    super::snap::fits(source, file, lines)
}
#[cfg(not(target_os = "linux"))]
fn snap_fits(_: &str, _: &str, _: usize) -> bool {
    false
}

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
) -> Option<(std::process::ExitStatus, Option<String>, bool)> {
    #[cfg(target_os = "linux")]
    {
        let command: Vec<String> = [program.to_string()].into_iter().chain(args.iter().cloned()).collect();
        let (grain, hours) = (c.snapshots.as_str(), c.snapshot_hours);
        let (lines, millis, holders, memory) = (c.snapshot_lines, c.snapshot_ms, c.snapshot_holders, c.snapshot_memory);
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
            millis,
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
        return Some((ran.status, ran.resumed.map(|resumed| resumed.said(grain)), ran.formatted));
    }
    #[allow(unreachable_code)]
    None
}

/// A lowercase variable overrides the `texmf.cnf` setting of its name.
pub(super) fn read_by_tex(key: &str) -> bool {
    ["TEX", "BIB", "BST", "KPSE", "MF", "SOURCE_DATE"].iter().any(|p| key.contains(p))
        || key.starts_with(|c: char| c.is_ascii_lowercase())
}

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

/// Hashed, as it may hold a token or a proxy password that others who read the folder must not see.
pub(super) fn environment(more: &[(&str, &str)]) -> String {
    let own = std::env::vars().filter(|(k, _)| read_by_tex(k)).map(|(k, v)| format!("{k}={v}"));
    let mut env: Vec<String> = own.chain(more.iter().map(|(k, v)| format!("{k}={v}"))).collect();
    env.sort_unstable();
    trust::sealed(&env.join("\0"))
}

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

#[cfg(unix)]
fn reads(
    dir: &Path,
    at: &Path,
    job: &str,
    keep: &Path,
    fmt: Option<(&Path, &Path)>,
    databases: &str,
    path: &str,
) -> String {
    // The format's `.fls` counts only when the pass read it: one dumped aside may still be being written.
    let fls = [Some(at.join(format!("{job}.fls"))), fmt.map(|f| PathBuf::from(format!("{}.fls", f.0.display())))];
    let store = fmt.map_or(keep, |f| f.1);
    let text: String = fls.iter().flatten().map(|f| crate::util::read_to_string(f).unwrap_or_default()).collect();
    let mut files: Vec<PathBuf> = text
        .lines()
        .filter_map(|l| l.strip_prefix("INPUT ").or_else(|| l.strip_prefix("OUTPUT ")))
        .map(|p| dir.join(p))
        .filter(|p| !(p.starts_with(keep) || p.starts_with(store)) || p.extension().is_some_and(|e| e == "fmt"))
        .collect();
    files.extend(databases.lines().filter(|l| !l.is_empty()).map(PathBuf::from));
    files.push(at.join(format!("{job}.pdf")));
    files.sort_unstable();
    files.dedup();
    let root = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let mut dirs: Vec<PathBuf> = files
        .iter()
        .filter_map(|f| f.canonicalize().ok()?.parent().map(Path::to_path_buf))
        .filter(|d| !d.starts_with(&root) && !store.canonicalize().is_ok_and(|s| *d == s))
        .collect();
    dirs.sort_unstable();
    dirs.dedup();
    let mut key: String = files.iter().map(|f| stamp(f, false)).collect();
    key.extend(dirs.iter().map(|d| stamp(d, false)));
    key.extend([root].into_iter().chain(searched(dir, path)).map(|d| stamp(&d, true)));
    key
}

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

#[cfg(unix)]
fn parted(was: &str, now: &str) -> &'static str {
    const FIELDS: [&str; 5] =
        ["the engine", "the engine's options", "the main file", "the environment TeX reads", "the engine or satex"];
    let grain = |f: &str| f.rsplit_once(' ').map(|(g, _)| g.to_string());
    let mut fields = was.split('\t').zip(now.split('\t')).enumerate();
    match fields.find(|(_, (w, n))| w != n) {
        Some((3, (w, n))) if grain(w) != grain(n) => "the clock the document may read (compile.clock)",
        Some((i, _)) => FIELDS.get(i).unwrap_or(&"the build"),
        None => "the build",
    }
}

/// Equal marks and an old enough change mean equal contents (git's index rule).
#[cfg(unix)]
fn meta(m: &std::fs::Metadata) -> String {
    use std::os::unix::fs::MetadataExt;
    let ns = |s: i64, n: i64| s as i128 * 1_000_000_000 + n as i128;
    format!("{}:{}:{}:{}:{}", m.dev(), m.ino(), m.size(), ns(m.mtime(), m.mtime_nsec()), ns(m.ctime(), m.ctime_nsec()))
}

#[cfg(unix)]
fn holds(key: &str, written: Option<std::time::SystemTime>) -> bool {
    !key.is_empty() && changed(key, written).is_none()
}

#[cfg(unix)]
fn changed(key: &str, written: Option<std::time::SystemTime>) -> Option<&str> {
    let gone = key.lines().find(|l| !stamps_so(l, written));
    gone.map(|l| l.split('\t').next().unwrap_or_default())
}

#[cfg(unix)]
fn stamps_so(l: &str, written: Option<std::time::SystemTime>) -> bool {
    let path = l.split('\t').next().unwrap_or_default();
    // git's racy rule: a file changed within the clock's grain of the stamp keeps its metadata, so its hash decides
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
    static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static VERBOSE: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

static PATHS: std::sync::Mutex<Vec<(&'static str, String)>> = std::sync::Mutex::new(Vec::new());

#[cfg(target_os = "linux")]
fn borrowed<'a>(env: &'a [(&'static str, String)]) -> Vec<(&'a str, &'a str)> {
    env.iter().map(|(k, v)| (*k, v.as_str())).collect()
}

fn with_bin(bin: &Path) -> Option<String> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs = std::iter::once(bin.to_path_buf()).chain(std::env::split_paths(&path));
    std::env::join_paths(dirs).ok()?.into_string().ok()
}

fn engine_env() -> Vec<(&'static str, String)> {
    std::iter::once((PRINT_LINE.0, PRINT_LINE.1.to_string())).chain(lock(&PATHS).iter().cloned()).collect()
}

/// Long enough that paths and messages are not wrapped. BibTeX refuses 20000 and more ("3 is a bad bad").
const PRINT_LINE: (&str, &str) = ("max_print_line", "10000");

struct Tool {
    program: String,
    args: Vec<String>,
    input: String,
    output: String,
    more: Vec<String>,
}

fn glossary_style(aux: &str) -> Option<&str> {
    aux.lines().find_map(|l| l.strip_prefix("\\@istfilename{")?.strip_suffix('}'))
}

fn bib2gls_resources(aux: &str) -> (Vec<&str>, Vec<String>) {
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

fn tools(
    job: &str,
    dir: &Path,
    at: &Path,
    keep: &Path,
    trusted: bool,
) -> Result<(Vec<String>, Vec<String>, bool), String> {
    // Regular files only: reading a device or a pipe that an `.aux` names never ends.
    let load =
        |p: PathBuf| if p.is_file() { crate::util::read_to_string(p).unwrap_or_default() } else { String::new() };
    let read = |name: &str| load(at.join(name));
    let text = |ext: &str| read(&format!("{job}.{ext}"));
    let found = |file: String, format: &str| -> String {
        let beside = dir.join(&file);
        if beside.is_file() {
            return load(beside);
        }
        let mut search = Command::new("kpsewhich");
        search.arg(format!("-format={format}")).arg(&*crate::util::process::operand(&file));
        let out = search.envs(engine_env()).current_dir(dir).output();
        let path = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        if path.is_empty() { String::new() } else { load(dir.join(path)) }
    };
    let bib = |by: &str, names: &mut dyn Iterator<Item = &str>| -> String {
        names.map(|n| found(crate::plugins::bib::opened(n.trim(), Some(by)), "bib")).collect()
    };
    let mut listed: Vec<String> =
        std::fs::read_dir(at).into_iter().flatten().filter_map(|e| e.ok()?.file_name().into_string().ok()).collect();
    listed.sort();
    let stems = |ext: &str| -> Vec<String> {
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
        let conf = (!trusted).then(own_biber_conf);
        let stem = crate::util::process::operand(job);
        let args: Vec<&str> = [&*stem].into_iter().chain(conf.as_deref()).collect();
        runs.push(tool("biber", &args, input, format!("{job}.bbl")));
    }
    for stem in stems("idx") {
        runs.push(tool(
            "makeindex",
            &[&crate::util::process::operand(&stem)],
            read(&format!("{stem}.idx")),
            format!("{stem}.ind"),
        ));
    }
    if at.join(format!("{job}.nlo")).is_file() {
        let (from, to) = (format!("{job}.nlo"), format!("{job}.nls"));
        runs.push(tool(
            "makeindex",
            &[&crate::util::process::operand(&from), "-s", "nomencl.ist", "-o", &to],
            text("nlo"),
            to.clone(),
        ));
    }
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
        // makeglossaries passes names from the `.aux` to a shell, so satex runs makeindex itself
        let letters = aux.lines().any(|l| l == "\\@glsorder{letter}");
        for l in aux.lines().filter_map(|l| l.strip_prefix("\\@newglossary{")?.strip_suffix('}')) {
            let [_, log, set, entries] = l.split("}{").collect::<Vec<_>>()[..] else { continue };
            // the names are extensions, so none can lead out of the folder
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
            let hash = format!("{:016x}", bytes_hash(format!("{}{:?}", t.input, tool_env(at, dir)).as_bytes()));
            let missing = std::iter::once(&t.output).chain(&t.more).any(|f| !at.join(f).is_file());
            let stale = missing || crate::util::read_to_string(&stamp).ok().as_deref() != Some(&hash);
            let broke = crate::util::read_to_string(stamp.with_extension("failed")).ok();
            let broke = broke.filter(|b| b.starts_with(&hash)).and_then(|b| Some(b.split_once('\n')?.1.to_string()));
            let run = stale && broke.is_none();
            // the old stamp goes first, so a failed or cut-off run leaves none
            if run {
                let _ = std::fs::remove_file(&stamp);
            }
            (t, stamp, hash, missing, run, broke)
        })
        .collect();
    let ran: Vec<Result<Ran, String>> = std::thread::scope(|scope| {
        let started: Vec<_> = (due.iter().filter(|d| d.4))
            .map(|(t, ..)| scope.spawn(move || quiet_run(&t.program, &t.args, at, dir)))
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
            failed.extend((!erred).then(|| format!("! {why}.")));
            continue;
        }
        let _ = std::fs::remove_file(stamp.with_extension("failed"));
        crate::util::write_atomic(&stamp, hash.as_ref()).map_err(|e| format!("{}: {e}", stamp.display()))?;
        did.push(format!("{name} ran ({})", if missing { "first" } else { "input changed" }));
    }
    Ok((did, failed, broken))
}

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
            // A message that fills its line leaves `---line …` to the next one (`I couldn't open database file x.bib`).
            let message = match message {
                "" => i.checked_sub(1).map_or("", |j| lines[j]),
                said => said,
            };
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

type Ran = (Vec<u8>, Option<String>);

/// The variables by which the tools of a build find the document's own files. One that runs in the output directory `at`
/// looks in the document's `dir` too, and what a value names relative to that stays there.
fn tool_env(at: &Path, dir: &Path) -> Vec<(&'static str, String)> {
    let full = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.into());
    let (at, dir) = (full(at), full(dir));
    if at == dir {
        return Vec::new();
    }
    let given = engine_env();
    let rooted = |entry: &str| match entry {
        "" => String::new(),
        e if e.starts_with(['/', '$', '~', '!']) || Path::new(e).is_absolute() => e.to_string(),
        e => dir.join(e).display().to_string(),
    };
    let sep = if cfg!(windows) { ";" } else { ":" };
    ["BIBINPUTS", "BSTINPUTS", "INDEXSTYLE", "TEXINPUTS"]
        .map(|name| {
            let set = given.iter().find(|(k, _)| *k == name).map(|(_, v)| v.clone());
            let set = set.or_else(|| std::env::var(name).ok()).unwrap_or_default();
            let set: Vec<String> = set.split(sep).map(rooted).collect();
            (name, [".".to_string(), dir.display().to_string()].into_iter().chain(set).collect::<Vec<_>>().join(sep))
        })
        .into()
}

fn quiet_run(program: &str, args: &[String], at: &Path, dir: &Path) -> Result<Ran, String> {
    let out = Command::new(program)
        .args(args)
        .current_dir(at)
        .envs(engine_env())
        .envs(tool_env(at, dir))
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
        let marked = lines.iter().find(|l| program == "bibtex" && l.contains("---"));
        let error = || lines.iter().find(|l| l.to_lowercase().contains("error"));
        let why = marked.or_else(error).or(lines.last()).copied().unwrap_or("");
        format!("{program} failed ({}): {why}", out.status.code().map_or("killed".into(), |c| format!("exit {c}")))
    });
    Ok((text, failure))
}

#[derive(Clone)]
pub struct Dump {
    fmt: PathBuf,
    head: String,
    preamble: String,
    main: Option<PathBuf>,
    dir: PathBuf,
    file: String,
    root: PathBuf,
    shell: bool,
    env: Vec<(String, String)>,
    plain: std::cell::OnceCell<Option<Pass>>,
    timeout: u64,
    /// what the build itself writes
    outputs: Vec<PathBuf>,
}

const TIMEOUT_VAR: &str = "SATEX_FORMAT_TIMEOUT";
/// Dumps of one preamble that crash before it is given up.
const TRIES: u32 = 3;
/// Dumps in a row that are stopped (a kill, a timeout) before the next waits [`RETRY`].
const STOPS: u32 = 6;
const RETRY: std::time::Duration = std::time::Duration::from_secs(3600);
/// A dump at work touches its lock file many times a second.
const HUNG: std::time::Duration = std::time::Duration::from_secs(60);

type Pass = (Vec<String>, Vec<String>);

pub const DUMP: &str = "--compile-dump";
pub const FORMAT: &str = "--compile-format";
/// Without `-progname` web2c names the program after the format's whole path, and the recorder's file cannot be opened.
pub(super) const PROGNAME: &str = "-progname=pdflatex";
const READ_FORMAT: &str = "(mylatexformat)Info: start reading document";

impl Dump {
    fn of(source: &str, file: &str, job: &str, dir: &Path, root: &Path, shell: bool) -> Option<Dump> {
        let preamble = &source[..crate::engine::tex::uncommented_text(source).find("\\begin{document}")?];
        if source.starts_with("%&") {
            return None;
        }
        let head =
            format!("{:016x}{}\n", bytes_hash(preamble.as_bytes()) ^ format_way(), if shell { " shell" } else { "" });
        let main = dir.join(file).canonicalize().ok();
        let project = format!("{}/{job}", dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf()).display());
        let at = root.join(format!("{:016x}-{:016x}", bytes_hash(project.as_bytes()), bytes_hash(head.as_bytes())));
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
            outputs: Vec::new(),
        };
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

    fn at(&self, ext: &str) -> PathBuf {
        PathBuf::from(format!("{}.{ext}", self.fmt.display()))
    }

    /// `path` stays as the recorder wrote it, relative in the project, so a copy of the project keeps the key.
    fn stamp(dir: &Path, path: &str) -> String {
        format!("{path}\t{:016x}\n", bytes_hash(&crate::util::read_whole(dir.join(path)).unwrap_or_default()))
    }

    fn fresh(&self) -> Option<String> {
        self.kept().filter(|rest| changed_input(&self.dir, rest).is_none())
    }

    fn kept(&self) -> Option<String> {
        Some(crate::util::read_to_string(self.key()).ok()?.strip_prefix(&self.head)?.to_string())
    }

    fn usable(&self) -> bool {
        self.fresh().is_some_and(|rest| !rest.lines().any(|l| l.starts_with(UNUSABLE)))
            && self.at("fmt").is_file()
            && self.lock().is_some()
    }

    fn lock(&self) -> Option<crate::util::Locked> {
        std::fs::create_dir_all(self.fmt.parent()?).ok()?;
        super::cache::background::try_lock(&self.at("dumping")).ok().flatten()
    }

    fn done(&self) -> Option<String> {
        self.fresh().filter(|rest| self.at("fmt").is_file() || rest.contains(UNUSABLE))
    }

    fn refused(&self) -> Option<String> {
        let rest = self.fresh()?;
        let why = rest.lines().find_map(|l| l.strip_prefix(UNUSABLE))?.trim_start_matches(':').trim();
        Some(if why.is_empty() { "the dump failed".into() } else { why.to_string() })
    }

    /// pdfTeX's recorder renames its file into the output directory, which fails across file systems, so passes name the format
    /// by a link in the keep.
    fn linked(&self, keep: &Path) -> PathBuf {
        let name = self.fmt.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let link = keep.join(format!("{name}.fmt"));
        #[cfg(unix)]
        {
            let target = self.at("fmt");
            // Passes only read the dump: a write through the link must fail.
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

    /// No build of another project removes a format while this process, a watch or one build, lives.
    fn hold(&self) {
        let of = self.dir.join(&self.file);
        let mut held = lock(&HELD);
        let path = self.fmt.with_file_name(HOLD);
        if held.iter().any(|(o, p, _)| *o == of && *p == path) && path.is_file() {
            return;
        }
        held.retain(|(o, ..)| *o != of);
        let file = std::fs::create_dir_all(self.fmt.parent().unwrap_or(&self.root))
            .and_then(|()| crate::util::open_rw(&path, true));
        held.extend(
            file.ok().filter(|f| f.try_lock_shared().is_ok()).map(|f| (of, path, crate::util::Locked::held(f))),
        );
    }

    fn state(&self) -> String {
        self.hold();
        let state = self.states();
        let settled = state.starts_with("used") || state.starts_with(UNUSABLE);
        *lock(&PENDING) = (!settled).then(|| (self.clone(), std::time::Instant::now()));
        state
    }

    fn states(&self) -> String {
        if self.usable() {
            let _ = crate::util::write_atomic(&self.at("used"), b"");
            let cut = self.fresh().and_then(|rest| rest.lines().find_map(|l| Some(l.strip_prefix(CUT)?.to_string())));
            return cut
                .map_or_else(|| "used".into(), |c| format!("used, preamble {}", c.trim_start_matches(':').trim()));
        }
        let refused = || self.refused().map(|why| format!("unusable ({why}), tried again once the preamble changes"));
        if let Some(why) = refused() {
            return why;
        }
        let moved = self.kept().and_then(|rest| changed_input(&self.dir, &rest));
        let begun = || {
            let (tries, why) = self.tries();
            let last = why.unwrap_or_else(|| "it was stopped".into());
            match &moved {
                _ if tries > 1 => format!("building in background, try {tries} (the last: {last})"),
                Some(file) => format!("building in background, {} changed", self.shown(file)),
                None => "building in background".into(),
            }
        };
        if self.start() {
            return begun();
        }
        if let Some(why) = refused() {
            return why;
        }
        if let Some((why, left)) = self.lock().and_then(|_| self.waits()) {
            let left = crate::util::plural((left.as_secs() / 60 + 1) as usize, "minute");
            return format!("failed {} times ({why}), next try in {left}", self.tries().0);
        }
        if self.hung() {
            #[cfg(unix)]
            if let Some(pid) = self.holder().0.filter(|&p| p > 1 && self.lock().is_none()) {
                // SAFETY: only sends a signal, to the group the dump leads (`detached`)
                unsafe { libc::killpg(pid as libc::pid_t, libc::SIGKILL) };
            }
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
        match self.holder().1.map(|t| t.elapsed().unwrap_or_default().as_secs()) {
            Some(s) if s >= 60 => format!("still building ({} min)", s / 60),
            Some(s) => format!("still building ({s} s)"),
            None => "still building".into(),
        }
    }

    fn shown(&self, file: &str) -> String {
        Path::new(file).file_name().map_or_else(|| file.to_string(), |n| n.to_string_lossy().into_owned())
    }

    /// Dumps started since the last that ended by itself, and why the last did not.
    fn tries(&self) -> (u32, Option<String>) {
        let text = crate::util::read_to_string(self.at("tries")).unwrap_or_default();
        let (n, why) = text.trim().split_once(' ').unwrap_or((text.trim(), ""));
        (n.parse().unwrap_or(0), Some(why.to_string()).filter(|w| !w.is_empty()))
    }

    fn waits(&self) -> Option<(String, std::time::Duration)> {
        let (tries, why) = self.tries();
        let last = std::fs::metadata(self.at("tries")).and_then(|m| m.modified()).ok()?;
        // a time to come is a clock set back
        let left = RETRY.checked_sub(last.elapsed().ok()?).filter(|_| tries >= STOPS)?;
        Some((why.unwrap_or_else(|| "each was stopped before its end".into()), left))
    }

    /// After a sleep of the machine the last touch is old too, so a dump has a moment to show that it lives.
    fn hung(&self) -> bool {
        let touched = || std::fs::metadata(self.at("dumping")).and_then(|m| m.modified()).ok();
        let Some(last) = touched().filter(|t| t.elapsed().is_ok_and(|e| e > HUNG)) else { return false };
        std::thread::sleep(std::time::Duration::from_secs(1));
        self.lock().is_none() && touched() == Some(last)
    }

    fn holder(&self) -> (Option<u32>, Option<std::time::SystemTime>) {
        let text = crate::util::read_to_string(self.at("dumping")).unwrap_or_default();
        let mut words = text.split_whitespace().map(|w| w.parse::<u64>().ok());
        // a number no process can have names none, and is never cut to another one's
        let pid = words.next().flatten().and_then(|p| i32::try_from(p).ok()).map(|p| p as u32);
        let since = words.next().flatten().map(|s| std::time::UNIX_EPOCH + std::time::Duration::from_secs(s));
        (pid, since)
    }

    fn start(&self) -> bool {
        let Some(lock) = self.lock() else { return false };
        // the holder is gone, and its pid may be another program's by now
        sign(&lock, "");
        if self.done().is_some() {
            return false;
        }
        if self.waits().is_some() {
            return false;
        }
        drop(lock);
        // A dump stopped from outside (session end, shutdown) is no fault of the preamble. One that crashed says why.
        let (tries, why) = self.tries();
        let crashed = std::fs::metadata(self.at("dump.err")).is_ok_and(|m| m.len() > 0);
        let give_up = |why: String| {
            let _ = crate::util::write_atomic(&self.key(), format!("{}{UNUSABLE}: {why}\n", self.head).as_bytes());
            false
        };
        if crashed && tries >= TRIES {
            return give_up(format!("the dump crashed, see {}", self.at("dump.err").display()));
        }
        // A preamble that reads what each build writes would be dumped for good.
        let moved = self.kept().and_then(|rest| changed_input(&self.dir, &rest));
        let written = |f: &String| self.dir.join(f).canonicalize().is_ok_and(|f| self.outputs.contains(&f));
        if let Some(file) = moved.filter(written) {
            let times = crate::util::read_to_string(self.at("moved")).unwrap_or_default().lines().count() as u32 + 1;
            if times >= TRIES {
                return give_up(format!("the preamble reads {}, which the build changes", self.shown(&file)));
            }
            let _ = crate::util::write_atomic(&self.at("moved"), "again\n".repeat(times as usize).as_bytes());
        }
        let last = why.map(|w| format!(" {w}")).unwrap_or_default();
        let _ = crate::util::write_atomic(&self.at("tries"), format!("{}{last}", tries + 1).as_bytes());
        let _ = std::fs::remove_file(self.key());
        let Ok(satex) = std::env::current_exe() else { return false };
        let job = self.fmt.file_name().unwrap_or_default();
        let mut command = super::cache::background::detached(&satex, None, true);
        command.arg(DUMP).args([self.dir.as_os_str(), self.file.as_ref(), job, self.root.as_os_str()]);
        command.args(self.shell.then_some("shell"));
        command
            .envs(engine_env())
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .env(TIMEOUT_VAR, self.timeout.to_string());
        command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null());
        let err = crate::util::fresh_log(&self.at("dump.err")).map_or_else(|_| std::process::Stdio::null(), Into::into);
        command.stderr(err);
        // reaped by a thread: a long-lived caller (`satex gui`) keeps no zombie
        let Ok(mut child) = command.spawn() else { return false };
        std::thread::spawn(move || child.wait());
        true
    }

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
        let (late, all) = (std::cell::RefCell::new(None), std::time::Instant::now());
        let run = |program: &str, args: &[&str]| {
            let mut command = Command::new(program);
            command.args(args).current_dir(dir).env(PRINT_LINE.0, PRINT_LINE.1);
            // a run past `compile.format_timeout` hangs, as do all together past four times it
            let begun = std::time::Instant::now();
            let limit = std::time::Duration::from_secs(dump.timeout);
            let stop = || {
                let _ = lock.set_modified(std::time::SystemTime::now());
                let past = begun.elapsed() > limit || all.elapsed() > 4 * limit;
                (dump.timeout > 0 && past).then(|| format!("{program} ran past {limit:?}"))
            };
            match crate::util::process::output_unless(&mut command, stop) {
                Ok(out) => out.status.success(),
                Err(e) => {
                    let e = match e.kind() {
                        std::io::ErrorKind::Interrupted => e.to_string(),
                        _ => format!("{program} does not start: {e}"),
                    };
                    *late.borrow_mut() = Some(e);
                    false
                }
            }
        };
        let whole = dump.attempt(None, &run);
        let mut note = None;
        if let Some(why) = &whole {
            let _ = crate::util::copy(dump.at("log"), dump.at("failed.log"));
            let lines = cuts(&dump.preamble);
            // If a prefix dumps, every shorter one does, so bisect. The first error's line is tried first.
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
                good = (lo >= 0)
                    .then_some(lo as usize)
                    .filter(|&i| last == Some(i as isize) || dump.attempt(Some(lines[i]), &run).is_none());
            }
            note = Some(match good {
                Some(i) => format!("{CUT}: cut at line {}: {why}", lines[i]),
                None => format!("{UNUSABLE}: {why}"),
            });
            // no fault of the preamble: tried again
            if let Some(why) = late.take().filter(|_| good.is_none()) {
                let _ = crate::util::write_atomic(&dump.at("tries"), format!("{} {why}", dump.tries().0).as_bytes());
                return sign(&lock, "");
            }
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
            // TeX takes a file name with a space only quoted.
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

    fn erred_at(&self) -> Option<u64> {
        let first = parse_log(&self.said(), &self.dir).into_iter().find(|l| l.error)?;
        (first.path?.canonicalize().ok() == self.main).then_some(first.line).flatten()
    }

    /// mylatexformat replays the preamble's `\openout` at `\begin{document}`, which can break, so a draft pass on the format
    /// must list the same [`STATE`] as one on the preamble.
    fn proven(&self, cut: bool, run: &dyn Fn(&str, &[&str]) -> bool) -> Result<(), String> {
        let at = self.at("proof");
        let probe = at.join(&self.file);
        let text = format!("{}\\begin{{document}}\n{STATE}\\end{{document}}\n", self.preamble);
        let job = self.fmt.file_name().map(|j| j.to_string_lossy().into_owned()).unwrap_or_default();
        let pass = |format: bool| -> Option<Pass> {
            // The probe's own `.aux` is found before the build's, which a pass may be writing.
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
        if !errors.is_empty() && !(cut && errors.iter().all(|m| plain.0.contains(m))) {
            return Err(breaks());
        }
        match state == plain.1 {
            true => Ok(()),
            false => Err("sets the text differently".into()),
        }
    }

    pub fn ask(dir: &Path, file: &str, job: &str, root: &Path, keep: &Path, shell: bool) -> Option<String> {
        let source = crate::util::read_whole(dir.join(file)).ok()?;
        let dump = Dump::of(&String::from_utf8_lossy(&source), file, job, dir, root, shell)?;
        let link = dump.linked(keep).display().to_string();
        (dump.usable() && !link.contains(char::is_whitespace)).then(|| {
            let _ = crate::util::write_atomic(&dump.at("used"), b"");
            format!("{PROGNAME} -fmt={link}")
        })
    }

    fn refuse(&self) {
        let key = crate::util::read_to_string(self.key()).unwrap_or_default();
        let _ = crate::util::write_atomic(&self.key(), format!("{key}{UNUSABLE}: broke a pass\n").as_bytes());
    }

    fn said(&self) -> String {
        crate::util::read_to_string(self.at("log")).unwrap_or_default()
    }

    /// While a watch waits, once a second: how far the last build's dump is, and whether that is news. One that ended
    /// early begins again.
    fn news() -> Option<(String, bool)> {
        let dump = {
            let mut said = lock(&PENDING);
            let (dump, asked) = said.as_mut().filter(|s| s.1.elapsed().as_secs() >= 1)?;
            *asked = std::time::Instant::now();
            dump.clone()
        };
        let waits = dump.lock().is_none() || dump.waits().is_some();
        let state = dump.state();
        Some((if state.starts_with("used") { "ready, for the next build".into() } else { state }, !waits))
    }
}

/// The first of a format's inputs, lines of its key, that is not what the dump read.
pub(super) fn changed_input(dir: &Path, lines: &str) -> Option<String> {
    let same = |l: &str| {
        ((l.starts_with(UNUSABLE) || l.starts_with(CUT)) && !l.contains('\t'))
            || Dump::stamp(dir, l.split('\t').next().unwrap_or_default()) == format!("{l}\n")
    };
    lines.lines().find(|l| !same(l)).map(|l| l.split('\t').next().unwrap_or_default().to_string())
}

const HOLD: &str = "held";
/// Per document the format this process holds.
static HELD: std::sync::Mutex<Vec<(PathBuf, PathBuf, crate::util::Locked)>> = std::sync::Mutex::new(Vec::new());
/// The format last said to be on its way, and when it was looked at.
static PENDING: std::sync::Mutex<Option<(Dump, std::time::Instant)>> = std::sync::Mutex::new(None);

/// Removes what no build came back to for `days`, a project's third format and what is past `size` together: first what
/// one build alone made, so many other documents never push out one that is worked on. A format held ([`Dump::hold`]),
/// being dumped or used in the last minutes stays.
fn prune(root: &Path, size: u64, days: u32) {
    const RECENT: std::time::Duration = std::time::Duration::from_secs(300);
    let time = |m: std::fs::Metadata| m.modified().unwrap_or(std::time::UNIX_EPOCH);
    struct Kept {
        at: PathBuf,
        when: std::time::SystemTime,
        used: bool,
        bytes: u64,
        empty: bool,
    }
    let mut all = Vec::new();
    for dir in std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path()) {
        let ours = dir.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.len() == 33 && n.as_bytes()[16] == b'-');
        let Some(meta) = std::fs::metadata(&dir).ok().filter(|m| ours && m.is_dir()) else { continue };
        let mut kept = Kept { when: time(meta), at: dir, used: false, bytes: 0, empty: true };
        for file in std::fs::read_dir(&kept.at).into_iter().flatten().flatten() {
            let (path, meta) = (file.path(), file.metadata());
            let Ok(meta) = meta else { continue };
            kept.bytes += meta.len();
            match path.extension().and_then(|x| x.to_str()) {
                Some("used") => (kept.used, kept.when) = (true, time(meta)),
                Some("key" | "tries" | "fmt") => kept.empty = false,
                _ => {}
            }
        }
        all.push(kept);
    }
    all.sort_unstable_by(|a, b| (b.used, b.when, &b.at).cmp(&(a.used, a.when, &a.at)));
    let mut per: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut total = 0;
    for k in &all {
        let project = k.at.file_name().and_then(|n| n.to_str()).map(|n| n[..16].to_string()).unwrap_or_default();
        let seen = per.entry(project).or_default();
        *seen += 1;
        let age = k.when.elapsed().unwrap_or_default();
        let old = days > 0 && age.as_secs() > 24 * 3600 * u64::from(days);
        total += k.bytes;
        if age < RECENT || !(k.empty || old || *seen > 2 || total > size) {
            continue;
        }
        // locks others hold: a build's or watch's hold, a dump at work
        let free = |p: &Path| !p.is_file() || matches!(super::cache::background::try_lock(p), Ok(Some(_)));
        let files = std::fs::read_dir(&k.at).into_iter().flatten().flatten().map(|e| e.path());
        let mut locks = files.filter(|p| p.ends_with(HOLD) || p.extension().is_some_and(|x| x == "dumping"));
        if locks.all(|p| free(&p)) && std::fs::remove_dir_all(&k.at).is_ok() {
            total -= k.bytes;
        }
    }
}

pub(super) const UNUSABLE: &str = "unusable";
const CUT: &str = "cut";
/// The format's job reads the skipped lines as plain characters (no brace or `%` joins two), where mylatexformat would look
/// for an `\endofdump` the main file lacks.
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

/// The engine is part of it: a format is one executable's image, and another binary stops on it before it opens a log.
fn format_way() -> u64 {
    let path = lock(&PATHS).iter().find(|(k, _)| *k == "PATH").map(|(_, v)| v.clone());
    let name = format!("pdftex{}", std::env::consts::EXE_SUFFIX);
    // as the process that dumps finds it, whose `PATH` this one is
    let own = path.and_then(|p| std::env::split_paths(&p).map(|d| d.join(&name)).find(|p| p.is_file()));
    let engine = own.or_else(|| crate::project::paths::which("pdftex").ok()).and_then(|p| p.canonicalize().ok());
    let engine = engine.map(|p| format!("{} {}", p.display(), file_stamp(&p))).unwrap_or_default();
    bytes_hash([CARRY, SKIP, STATE, &engine].concat().as_bytes())
}

pub(super) fn file_stamp(path: &Path) -> String {
    std::fs::metadata(path).map(|m| format!("{} {:?}", m.len(), m.modified().ok())).unwrap_or_default()
}

/// Keeps in the dump what the preamble left: `@` is a letter again and the page is held without TeX's `\vfill`.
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

/// pdfTeX dumps no color stack, so a package that makes one cannot be dumped.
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
/// In a document's snapshot folder: the key, log and `.fls` of the format its snapshots began with, if with one.
pub(super) const ORIGIN: &str = "origin";
const BROKEN: &str = "\\MYLATEX@";

/// pdfTeX's gzip costs a quarter of a long pass. [`follow`] compresses on another core.
const SYNCTEX: &str = "-synctex=-1";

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

/// An `!⟨bytes⟩` record counts the bytes since the record before, so renaming must take out what it removed.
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

struct Followed {
    done: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Followed {
    fn finish(mut self) {
        self.done.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn follow(at: &Path, job: &str, keep: &Path, named: Option<(String, String)>) -> Followed {
    use std::io::{Read, Write};
    use std::sync::atomic::Ordering;
    let name = |ext: &str| at.join(format!("{job}.{ext}"));
    let (busy, plain, gz) = (name("synctex(busy)"), name("synctex"), name("synctex.gz"));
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
            let _ = (std::fs::remove_file(&next), std::fs::remove_file(&gz));
            return;
        };
        let mut pipe = gzip.stdin.take();
        let mut chunk = vec![0; 1 << 16];
        let mut whole = true;
        // Sends whole lines only, so a name to replace is never cut in two.
        let mut lines: Vec<u8> = Vec::new();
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

/// Set by `--view-log`: the first build opens its log.
pub static VIEW_LOG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A path as the user can open it: from the working folder where it lies below it.
fn seen(path: &Path) -> String {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let here = std::env::current_dir().unwrap_or_default();
    path.strip_prefix(&here).unwrap_or(&path).display().to_string()
}

/// Opens the last build's log with the system's opener.
pub(super) fn open_log() {
    let log = super::board::log_file();
    if !log.is_empty() {
        open_viewer("auto", Path::new(&log));
    }
}

/// The one line that says which program ran, and how.
fn ran(chosen: &str, program: &str, last: Option<&str>) -> String {
    let how = |how: &str| match () {
        _ if how.contains("resumed at snapshot") => "resumed from a snapshot",
        _ if how.contains("warm") => "kept warm",
        _ if how.contains("format") => "resumed from a format of the preamble",
        _ => "from the start",
    };
    match (chosen, last) {
        ("satex", Some(last)) => format!("{program}, {}", how(last)),
        ("satex", None) => format!("{program} not run, the PDF is up to date"),
        ("engine", _) => program.to_string(),
        ("latexmk" | "arara", _) => format!("{chosen}, running {program}"),
        _ => chosen.to_string(),
    }
}

fn open_viewer(viewer: &str, pdf: &Path) {
    let program = match viewer {
        "auto" | "none" | "" if cfg!(target_os = "macos") => "open",
        "auto" | "none" | "" if cfg!(windows) => "explorer",
        "auto" | "none" | "" => "xdg-open",
        other => other,
    };
    let board = Board::new();
    board.note(&format!("$ {program} {}", pdf.display()));
    let what = pdf.extension().map_or_else(String::new, |e| e.to_string_lossy().to_uppercase());
    let spawned = Command::new(program)
        .arg(pdf)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    if let Err(e) = spawned {
        board.note(&format!("satex: cannot open the {what} with {program}: {e}"));
    }
}

/// two engines writing one `.aux` would break each other. The lock dies with the process
fn exclusive(keep: &Path, job: &str) -> Result<crate::util::Locked, String> {
    std::fs::create_dir_all(keep).map_err(|e| format!("cannot create {}: {e}", keep.display()))?;
    let path = keep.join(format!("{job}.lock"));
    let file = crate::util::open_rw(&path, true).map_err(|e| format!("{}: {e}", path.display()))?;
    if file.try_lock().is_err() {
        Board::new().say("wait", "another build of this document runs");
        file.lock().map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(crate::util::Locked::held(file))
}

fn sign(mut held: &std::fs::File, text: &str) {
    use std::io::{Seek, Write};
    let _ = held.set_len(0).and_then(|()| held.rewind()).and_then(|()| held.write_all(text.as_bytes()));
}

fn quiet_here(board: &Board) -> bool {
    board.tty && (QUIET.get() || super::board::screen())
}

fn say_command(board: &Board, program: &str, args: &[&str], file: &str) -> bool {
    let quiet = quiet_here(board);
    if !quiet || VERBOSE.get() > 0 {
        board.note(&format!("$ {program} {} {}", args.join(" "), crate::util::process::operand(file)));
    }
    quiet
}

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
    // never wait for the end: a waiting engine snapshot holds the pipe open for hours
    let ended = std::time::Instant::now();
    while errors.as_ref().is_some_and(|e| !e.is_finished()) && ended.elapsed().as_millis() < 100 {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    status
}

/// LuaMetaTeX looks for its files beside the path it was called by and follows no link there.
pub fn at_home(found: Option<PathBuf>) -> String {
    let mut path = found.unwrap_or_else(|| "context".into());
    while let Some(to) = std::fs::read_link(&path).ok().map(|to| path.with_file_name(to))
        && to.file_name() == path.file_name()
    {
        path = to;
    }
    path.display().to_string()
}

fn continued(lines: &mut std::iter::Peekable<std::str::Lines>, message: &mut String, keep: impl Fn(&str) -> bool) {
    while let Some(next) = lines.next_if(|l| keep(l)) {
        message.push(' ');
        message.push_str(next.split_once(')').map_or(next, |(_, rest)| rest).trim());
    }
}

fn parse_log(log: &str, dir: &Path) -> Vec<Logged> {
    let mut out = Vec::new();
    let mut files: Vec<PathBuf> = Vec::new();
    let mut lines = log.lines().peekable();
    let mut missing = false;
    while let Some(line) = lines.next() {
        let above = line
            .strip_prefix("! ")
            .filter(|_| lines.peek().and_then(|l| context_error(l)).is_some_and(|(.., message)| message.is_empty()));
        let line = if above.is_some() { lines.next().unwrap_or(line) } else { line };
        if let Some((path, number, message)) = context_error(line) {
            let message = above.unwrap_or(message);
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
            let (path, line) = match chunk.ends_with(".lua") {
                true => (Some(dir.join(chunk)), Some(number)),
                false => (files.last().cloned(), below.iter().find_map(|l| context_line(l))),
            };
            let col = below.iter().find_map(|l| stopped_at(l, line?)).filter(|_| !chunk.ends_with(".lua"));
            out.push(Logged { path, line, col, error: true, message: format!("Lua: {message}") });
            continue;
        }
        if let Some((path, number, message)) = file_line_error(line) {
            let (error, message) = match message.strip_prefix("Warning--") {
                Some(m) => (false, m),
                None => (true, message),
            };
            let mut message = message.to_string();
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

fn said_once(mut logged: Vec<Logged>) -> Vec<Logged> {
    let raised = logged.iter().filter(|l| l.error).filter_map(|l| missing_file(&l.message));
    let raised: Vec<String> = raised.map(str::to_string).collect();
    logged.retain(|l| l.error || missing_file(&l.message).is_none_or(|m| raised.iter().all(|r| r != m)));
    logged
}

fn quoted(message: &str) -> Option<&str> {
    message.split_once('`').and_then(|(_, rest)| rest.split_once('\'')).map(|(key, _)| key)
}

fn missing_file(message: &str) -> Option<&str> {
    quoted(message).filter(|_| code_of(message) == Some(Code::UnresolvedFile))
}

const LUA_ENDS: &str = "The lua interpreter ran into a problem";

fn lua_error(line: &str) -> Option<(&str, u64, &str)> {
    let (head, message) = line.split_once(": ")?;
    let (chunk, number) = head.rsplit_once(':')?;
    Some((chunk, number.parse().ok()?, message))
}

fn context_line(context: &str) -> Option<u64> {
    context.strip_prefix("l.")?.split_once(' ')?.0.parse().ok()
}

#[cfg(target_os = "linux")]
pub(super) fn has_error(log: &str, dir: &Path) -> bool {
    parse_log(log, dir).iter().any(|l| l.error)
}

const CONTEXT_LINES: usize = 40;

fn context_error(line: &str) -> Option<(&str, u64, &str)> {
    let (_, said) = line.split_once(" error ")?;
    let (_, said) = said.split_once("> ")?;
    let (kind, place) = said.split_once(" error on line ")?;
    let (number, rest) = place.split_once(" in file ")?;
    let (path, message) = rest.split_once(':')?;
    (kind.chars().all(|c| c.is_ascii_alphabetic())).then_some((path, number.parse().ok()?, message.trim()))
}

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

fn context_stop<'a>(mut lines: impl Iterator<Item = &'a str>, number: u64) -> Option<u64> {
    lines.by_ref().find(|l| l.starts_with("<line ") && l.trim_end().ends_with(&format!(".{number}>")))?;
    let read = lines.next()?.trim_start();
    let source =
        lines.find_map(|l| l.strip_prefix(&format!("{number} >>"))).map(|l| l.strip_prefix("  ").unwrap_or(l))?;
    let indent = source.chars().take_while(|c| c.is_whitespace()).count();
    let cut = read.is_empty() || !source.trim_start().starts_with(read);
    (!cut).then(|| stopped_after(&format!("{}{read}", " ".repeat(indent))))
}

fn file_line_error(line: &str) -> Option<(&str, u64, &str)> {
    let (head, message) = line.split_once(": ")?;
    let (path, number) = head.rsplit_once(':')?;
    let number = number.parse().ok()?;
    let bare = Path::new(path).extension().is_some() && !path.contains(' ');
    (bare || path.contains('/')).then_some((path, number, message))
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

fn stopped_after(read: &str) -> u64 {
    let n = read.chars().count();
    let word = read.chars().rev().take_while(|c| c.is_ascii_alphabetic() || *c == '@').count();
    let control = word > 0 && read.chars().rev().nth(word) == Some('\\');
    (if control { n - word } else { n.max(1) }) as u64
}

fn worded(message: &str) -> String {
    message.chars().filter(|c| !c.is_ascii_digit()).collect()
}

const EARLIER: &str = " (from the last build's explanation)";

fn explain(logged: &Logged, findings: &[Record], earlier: &[Record], main: &Path) -> (Record, Option<usize>) {
    let path = logged.path.clone().filter(|p| p.is_file()).unwrap_or_else(|| main.to_path_buf());
    let same = |p: &str| Path::new(p).canonicalize().ok() == path.canonicalize().ok();
    let code = code_of(&logged.message);
    // A finding explains the message only when it is about the same thing:
    // the same rule, and the key the message quotes (`` `knuth84' ``). Only a rule's message quotes a key:
    // a tool's own quotes are its punctuation (BibTeX's `` `,' ``).
    let key = code.and(quoted(&logged.message));
    // TeX logs where it looked for a missing file, the finding stands where the document asks for it.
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
        let named = |k: &str| {
            text.contains(k)
                || missing && k.rsplit_once('.').is_some_and(|(stem, _)| text.contains(&format!("`{stem}`")))
        };
        let rule = r.get("code").and_then(|c| c.as_str());
        (code.is_none_or(|c| rule == Some(c.as_str())) || missing && rule == Some(Code::MissingGraphic.as_str()))
            && key.is_none_or(named)
    };
    let quoted = |r: &Record| {
        let said = logged.message.trim_end_matches('.');
        logged.line.is_none()
            && here(&r)
            && r.get("message").and_then(|m| m.as_str()).is_some_and(|m| m.starts_with(said))
    };
    let by = findings.iter().position(|r| near(&r) && about(&r)).or_else(|| findings.iter().position(quoted));
    let finding = by.map(|i| &findings[i]);
    let by_rule = || {
        let installed = |k: &str| k.is_load_file();
        if missing && !key.is_some_and(installed) {
            return Some("no folder TeX searches holds a file of this name: correct the name or add the file".into());
        }
        let rule = code.and_then(|c| crate::linter::all().find(|r| c == r.code)).map(|r| r.summary.to_string());
        rule.or_else(|| SAID.iter().find(|(text, _)| logged.message.contains(text)).map(|(_, why)| why.to_string()))
    };
    let before = || {
        let text = |r: &Record, key: &str| r.get(key).and_then(|m| m.as_str()).map(str::to_string);
        let again = |r: &&Record| {
            text(r, "path").is_some_and(|p| same(&p))
                && text(r, "message").is_some_and(|m| worded(&m) == worded(&logged.message))
        };
        let fix = earlier.iter().find(again).and_then(|r| text(r, "fix"))?;
        let fix = fix.strip_suffix(EARLIER).unwrap_or(&fix).to_string();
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
    let code = finding.filter(|_| missing).and_then(|f| f.get("code")?.as_str()).or(code.map(Code::as_str));
    let code = code.unwrap_or(if logged.error { Code::TexError } else { Code::TexWarning }.as_str());
    let found = finding.and_then(|f| f.get("line")?.as_u64());
    let line = if logged.error { found.or(logged.line) } else { logged.line.or(found) };
    let mut r = record(&path, line, logged.error, code, logged.message.clone(), why);
    if let Some(col) = finding.and_then(|f| f.get("col").and_then(|c| c.as_u64())).or(logged.col) {
        r.insert("col".into(), json!(col));
    }
    (r, by)
}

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

fn code_of(message: &str) -> Option<Code> {
    const NAMED: [(&str, Code); 8] = [
        ("Overfull \\hbox (", Code::OverfullLine),
        ("Undefined control sequence", Code::UndefinedControlSequence),
        ("Environment ", Code::UndefinedEnvironment),
        ("' not found", Code::UnresolvedFile),
        ("multiply defined", Code::DuplicateLabel),
        ("Citation `", Code::UndefinedCitation),
        ("Reference `", Code::UndefinedReference),
        ("Missing number", Code::MissingNumber),
    ];
    if message.starts_with("Overfull \\hbox") && message.contains("detected at line") {
        return Some(Code::OverfullBox);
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
    #[test]
    fn a_path_in_a_shell_command_starts_nothing() {
        let fits = |word: &str, quoted| super::stands_for_itself(word, quoted);
        assert!(fits("/home/a/thesis-2/.satex/x.fmt", false) && fits("/home/a/My Thesis (1)/x.fmt", true));
        for name in ["$(touch x)", "`id`", "a\"b", "a{b", "100%", "$HOME"] {
            assert!(!fits(name, true) && !fits(name, false), "{name}");
        }
        for name in ["a b", "a;b", "a&b", "a|b", "a>b", "a(b)", "a'b"] {
            assert!(fits(name, true) && !fits(name, false), "{name}");
        }
    }

    #[test]
    fn a_log_line_names_a_file_of_any_ending() {
        let path = |line| super::file_line_error(line).map(|(path, ..)| path);
        assert_eq!(path("chap.q7:12: Undefined control sequence."), Some("chap.q7"));
        assert_eq!(path("./my file.tex:3: Missing $ inserted."), Some("./my file.tex"));
        assert_eq!(path("Package foo v1.2:3: text"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_build_run_again_says_what_parted_it() {
        let dir = crate::util::TestDir::new("built-again");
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
    }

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

    #[test]
    fn only_a_dump_that_crashed_stops_being_started() {
        let dir = crate::util::TestDir::new("dump-tries");
        std::fs::write(dir.join("main.tex"), "x").unwrap();
        let source = "\\documentclass{article}\n\\begin{document}\n";
        let dump = Dump::of(source, "main.tex", "main", &dir, &dir.join("keep"), false).unwrap();
        drop(dump.lock());
        std::fs::write(dump.at("tries"), TRIES.to_string()).unwrap();
        std::fs::write(dump.at("dump.err"), "").unwrap();
        assert!(dump.start() && dump.refused().is_none());
        std::fs::write(dump.at("tries"), TRIES.to_string()).unwrap();
        std::fs::write(dump.at("dump.err"), "thread main panicked").unwrap();
        assert!(!dump.start());
        assert!(dump.refused().is_some_and(|why| why.contains("crashed")));
    }

    fn a_dump(dir: &Path) -> Dump {
        std::fs::write(dir.join("main.tex"), "x").unwrap();
        let source = "\\documentclass{article}\n\\begin{document}\n";
        Dump::of(source, "main.tex", "main", dir, &dir.join("keep"), false).unwrap()
    }

    #[test]
    fn a_dump_stopped_again_and_again_waits_and_says_so() {
        let dir = crate::util::TestDir::new("dump-stops");
        let dump = a_dump(&dir);
        assert!(!dir.join("keep").exists(), "a format asked for is a folder");
        drop(dump.lock());
        std::fs::write(dump.at("tries"), format!("{STOPS} pdftex ran past 120s")).unwrap();
        // a test beside this one that forks holds the lock a moment
        let mut said = dump.state();
        for _ in 0..100 {
            if said.starts_with("failed") {
                break;
            }
            said = dump.state();
        }
        assert_eq!(said, "failed 6 times (pdftex ran past 120s), next try in 60 minutes");
        let file = std::fs::File::options().write(true).open(dump.at("tries")).unwrap();
        file.set_modified(std::time::SystemTime::now() - RETRY).unwrap();
        let said = dump.state();
        assert!(said.starts_with("building in background, try 7 (the last: pdftex ran past 120s)"), "{said}");
    }

    #[test]
    fn a_preamble_that_reads_what_the_build_writes_is_given_up() {
        let dir = crate::util::TestDir::new("dump-moved");
        let mut dump = a_dump(&dir);
        std::fs::write(dir.join("main.mem"), "new").unwrap();
        dump.outputs = vec![dir.join("main.mem").canonicalize().unwrap()];
        drop(dump.lock());
        for _ in 1..TRIES {
            std::fs::write(dump.key(), format!("{}main.mem\t0\n", dump.head)).unwrap();
            assert!(dump.refused().is_none());
            // the test program that is started for the dump ends at once
            while !dump.start() && dump.refused().is_none() {
                std::thread::yield_now();
            }
            let _ = std::fs::remove_file(dump.at("tries"));
        }
        std::fs::write(dump.key(), format!("{}main.mem\t0\n", dump.head)).unwrap();
        while dump.refused().is_none() {
            assert!(!dump.start() || dump.refused().is_none());
        }
        let said = dump.state();
        assert!(said.contains("the preamble reads main.mem, which the build changes"), "{said}");
    }

    /// Both processes must name one format: the dump runs with the build's `PATH` as its own.
    #[test]
    #[cfg(unix)]
    fn an_engine_of_a_chosen_tex_live_has_one_format() {
        let dir = crate::util::TestDir::new("dump-path");
        std::fs::write(dir.join("pdftex"), "").unwrap();
        lock(&PATHS).push(("PATH", format!("{}:/nowhere", dir.display())));
        let build = format_way();
        lock(&PATHS).retain(|(_, v)| !v.starts_with(&dir.display().to_string()));
        assert_ne!(build, format_way());
        let engine = dir.join("pdftex").canonicalize().unwrap();
        let engine = format!("{} {}", engine.display(), file_stamp(&engine));
        assert_eq!(build, bytes_hash([CARRY, SKIP, STATE, &engine].concat().as_bytes()));
    }

    /// `dir` opened so that its times can be set. Windows opens a folder only when asked for one.
    fn folder(dir: &Path) -> std::fs::File {
        let mut open = std::fs::File::options();
        #[cfg(not(windows))]
        open.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
            open.write(true).custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
        }
        open.open(dir).unwrap()
    }

    #[test]
    fn formats_worked_on_outlive_those_built_once() {
        let dir = crate::util::TestDir::new("prune");
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(1800);
        let make = |project: u64, version: u64, files: &[&str]| {
            let at = dir.join(format!("{project:016x}-{version:016x}"));
            std::fs::create_dir(&at).unwrap();
            for f in files {
                std::fs::write(at.join(f), [0; 1000]).unwrap();
                std::fs::File::options().write(true).open(at.join(f)).unwrap().set_modified(old).unwrap();
            }
            folder(&at).set_modified(old).unwrap();
            at
        };
        let worked = make(1, 1, &["a.fmt", "a.key", "a.used"]);
        let held = make(2, 1, &["a.fmt", "a.key", HOLD]);
        let hold = std::fs::File::open(held.join(HOLD)).unwrap();
        hold.try_lock_shared().unwrap();
        let hold = crate::util::Locked::held(hold);
        let once: Vec<PathBuf> = (3..33).map(|p| make(p, 1, &["a.fmt", "a.key"])).collect();
        let empty = make(40, 1, &["a.dumping"]);
        prune(&dir, 9000, 30);
        assert!(worked.exists() && held.exists() && !empty.exists());
        assert!(once.iter().filter(|p| p.exists()).count() <= 3);
        prune(&dir, 0, 30);
        assert!(!worked.exists() && held.exists());
        drop(hold);
        prune(&dir, 0, 30);
        assert!(!held.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_lock_nobody_holds_names_no_process() {
        let dir = crate::util::TestDir::new("dump-pid");
        std::fs::write(dir.join("main.tex"), "x").unwrap();
        let source = "\\documentclass{article}\n\\begin{document}\n";
        let dump = Dump::of(source, "main.tex", "main", &dir, &dir.join("keep"), false).unwrap();
        drop(dump.lock());
        let mut other = std::process::Command::new("sleep");
        std::os::unix::process::CommandExt::process_group(&mut other, 0);
        let mut other = other.arg("60").spawn().unwrap();
        std::fs::write(dump.at("dumping"), format!("{} 1", other.id())).unwrap();
        std::fs::write(dump.at("tries"), TRIES.to_string()).unwrap();
        std::fs::write(dump.at("dump.err"), "thread main panicked").unwrap();
        dump.state();
        assert_eq!(dump.holder().0, None);
        assert!(other.try_wait().unwrap().is_none(), "another program was stopped");
        let _ = (other.kill(), other.wait());
    }

    #[test]
    fn an_edit_below_a_comment_that_names_the_body_makes_a_new_format() {
        let dir = crate::util::TestDir::new("dump-key");
        let head = |value: &str| {
            let text = format!(
                "\\documentclass{{article}}\n% before \\begin{{document}}\n\\def\\v{{{value}}}\n\\begin{{document}}\\v\\end{{document}}\n"
            );
            Dump::of(&text, "main.tex", "main", &dir, &dir.join("keep"), false).map(|d| (d.head, d.preamble))
        };
        let (old, new) = (head("old").unwrap(), head("new").unwrap());
        assert_ne!(old.0, new.0);
        assert!(old.1.ends_with("\\def\\v{old}\n"), "{}", old.1);
    }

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
        assert_eq!(code_of(&got[0].message), Some(Code::UndefinedControlSequence));
        assert_eq!(code_of(&got[1].message), Some(Code::UndefinedReference));
    }

    #[test]
    fn an_undefined_name_in_a_body_is_named() {
        let log = "./e.tex:4: Undefined control sequence.\n\\mymac ->\\frobnicate \n                     {x}\nl.4 Text \\mymac\n\n";
        let got = parse_log(log, Path::new("/d"));
        assert_eq!(got[0].message, "Undefined control sequence `\\frobnicate' in the body of `\\mymac`.");
        assert_eq!(got[0].col, Some(6));
        assert_eq!(code_of(&got[0].message), Some(Code::UndefinedControlSequence));
    }

    #[test]
    fn an_error_is_at_the_column_tex_stopped() {
        let log = "./c.tex:2: Undefined control sequence.\nl.2 Hello world, see \\cite{k}. \\undefinedmacro\n\n";
        let got = parse_log(log, Path::new("/d"));
        assert_eq!(got[0].col, Some("Hello world, see \\cite{k}. ".len() as u64 + 1));
        assert_eq!(stopped_at("l.7 a}", 7), Some(2));
        assert_eq!(stopped_at("l.7 ...long \\x", 7), None);
    }

    #[test]
    fn a_context_error_said_above_its_place_is_one() {
        let log = "! Undefined control sequence\ntex error       > tex error on line 3 in file ./a.tex: \n\n<line 3.3> \n    \\no\n\n1     \\starttext\n3 >>  \\no\n";
        let found = parse_log(log, Path::new("/d"));
        let said: Vec<_> = found.iter().map(|l| (l.line, l.col, l.message.as_str())).collect();
        assert_eq!(said, [(Some(3), Some(1), "Undefined control sequence")]);
    }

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
                (false, "Module `nosuch' not found", Some(Code::UnresolvedFile)),
                (true, "MetaPost: Improper 'addto'", None),
                (false, "Reference `fig:no' undefined", Some(Code::UndefinedReference)),
            ]
        );
    }

    #[test]
    fn bibliography_tools_are_heard_at_the_database_line() {
        let dir = crate::util::TestDir::new("blg");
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
        let missing = "I couldn't open database file x.bib\n---line 1 of file refs.bib\n : \\bibdata{x\n";
        assert_eq!(heard("bibtex", missing).1[0].3, "bibtex: I couldn't open database file x.bib");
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
    #[cfg(unix)]
    fn context_is_called_in_its_own_folder() {
        let dir = crate::util::TestDir::new("at-home");
        std::fs::create_dir_all(dir.join("live")).unwrap();
        std::fs::write(dir.join("live/luametatex"), "").unwrap();
        std::os::unix::fs::symlink("luametatex", dir.join("live/context")).unwrap();
        std::os::unix::fs::symlink(dir.join("live/context"), dir.join("context")).unwrap();
        let got = at_home(Some(dir.join("context")));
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

    #[test]
    fn synctex_data_renamed_counts_as_if_written_so() {
        let data = |name: &str, counts: [usize; 3]| {
            format!(
                "SyncTeX Version:1\nInput:1:{name}\nInput:2:/t/a.sty\n!{}\n{{1\n!{}\n}}1\n!{}\n",
                counts[0], counts[1], counts[2]
            )
        };
        let (pipe, file) = ("/p/.satex-build/warm/in/d.tex", "/p/./d.tex");
        let less = pipe.len() - file.len();
        let (written, wanted) = (data(pipe, [1000, 9, 12]), data(file, [1000 - less, 8, 12]));
        let mut carried = 0;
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
        assert!(why("Reference `sec:other' on page 1 undefined").is_some_and(|w| !w.contains("sec:nope")));
        assert!(why("Citation `knuth84' on page 1 undefined").is_some_and(|w| !w.contains("TeX")));
    }

    #[test]
    fn a_finding_in_the_database_explains_the_tools_error() {
        let dir = crate::util::TestDir::new("explain-bib");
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
        assert_eq!(by, Some(0));
        assert_eq!(got["fix"], "`bad` breaks off. add the comma");
    }

    #[test]
    fn a_message_without_a_line_is_explained_by_its_key() {
        satex_rules::linter::install();
        let main = Path::new("main.tex");
        let found = record(main, Some(2), true, "unresolved-file", "`gone.sty` is not installed".into(), None);
        let logged = |message: &str| Logged { path: None, line: None, col: None, error: true, message: message.into() };
        let (got, by) = explain(&logged("LaTeX Error: File `gone.sty' not found."), &[found], &[], main);
        assert_eq!((by, got["line"].as_u64()), (Some(0), Some(2)));
        assert_eq!(
            explain(&logged("LaTeX Error: File `other.sty' not found."), std::slice::from_ref(&got), &[], main).1,
            None
        );
        assert_eq!(explain(&logged("Emergency stop."), &[got], &[], main).1, None);
    }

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

    #[test]
    fn no_log_or_synctex_is_too_broken() {
        const OWN: [&str; 27] = [
            "! ",
            "l.",
            ":",
            "\n",
            "(",
            ")",
            "./a.tex",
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
