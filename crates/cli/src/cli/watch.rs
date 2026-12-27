//! Shared by `satex compile --watch` and `satex lint --watch`: waiting for a change of the files
//! a run read ([`wait`]). `lint --watch` keeps the run in memory as the language server does
//! ([`crate::analysis::machine::Checkpoints`]), so a round resumes where an edit differs.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

use super::board::QUIT;
use super::{Command, Context, Format, Output};
use crate::analysis::machine::{Analysis, Checkpoints, Machine};
use crate::cli::render::{self, Links};
use crate::project::config::{Config, WatchConfig};
use crate::queries::query::Record;

/// Clears the screen.
const CLEAR: &[u8] = crate::util::style::CLEAR_SCREEN.as_bytes();

/// Why [`wait`] returned.
pub enum Wake {
    Quit,
    /// A rebuild asked for by a key, not by a change.
    Forced,
    /// The files whose contents differ from what was seen, which is updated.
    Changed(Vec<PathBuf>),
}

/// Each file's content hash (`0`: gone), cheap next to a run.
pub fn contents(files: &[PathBuf]) -> Vec<u64> {
    files.iter().map(|f| crate::util::read_whole(f).map_or(0, |b| crate::util::digest::bytes_hash(&b))).collect()
}

/// Waits until a file's contents differ from `seen` and hold still for `settle_ms`. A touch, a save
/// of the same text, or a delete and rewrite of the same content is no change. Parts of a save, or
/// a delete and a write, are one change. `interrupt` is asked at every poll.
/// Without `watching`, only `interrupt` ends the wait.
pub fn wait(
    files: &[PathBuf],
    seen: &mut Vec<u64>,
    watching: bool,
    times: &WatchConfig,
    interrupt: &mut dyn FnMut() -> Option<Wake>,
) -> Wake {
    // at 0 the files would be read without a pause
    let (poll, settle) = (Duration::from_millis(times.poll_ms.max(10)), Duration::from_millis(times.settle_ms));
    loop {
        std::thread::sleep(poll);
        if let Some(wake) = interrupt() {
            return wake;
        }
        if !watching {
            continue;
        }
        let mut now = contents(files);
        if now == *seen {
            continue;
        }
        loop {
            std::thread::sleep(settle);
            let again = contents(files);
            if again == now {
                break;
            }
            now = again;
        }
        if now == *seen {
            continue;
        }
        let changed = files.iter().zip(seen.iter().zip(&now)).filter(|(_, (a, b))| a != b).map(|(f, _)| f.clone());
        let changed = changed.collect();
        *seen = now;
        return Wake::Changed(changed);
    }
}

/// `watching main.tex, a.tex, b.sty and 2 more, round 1: 5.3 s`, the first round also saying how to stop.
fn status(files: &[PathBuf], dir: &Path, rounds: u32, seconds: f64) -> String {
    let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let there: Vec<&PathBuf> = files.iter().filter(|f| f.is_file()).collect();
    let name = |f: &&PathBuf| crate::util::one_line(&f.strip_prefix(&dir).unwrap_or(f).display().to_string());
    let mut names = there.iter().take(3).map(name).collect::<Vec<_>>().join(", ");
    if there.len() > 3 {
        names += &format!(" and {} more", there.len() - 3);
    }
    let stop = if rounds == 1 { " · Ctrl+C stops" } else { "" };
    format!("watching {names}, round {rounds}: {seconds:.1} s{stop}")
}

/// Set by Ctrl+C: the watch ends with the last round's exit code.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn on_interrupt(_: libc::c_int) {
    INTERRUPTED.store(true, SeqCst);
    QUIT.store(true, SeqCst);
}

fn catch_interrupt() {
    // SAFETY: the handler only stores into atomics, which is async-signal-safe.
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGINT, on_interrupt as extern "C" fn(libc::c_int) as libc::sighandler_t);
    }
}

/// What `satex lint --watch` and `--output` need besides the command.
pub struct Lint<'a> {
    pub command: &'a Command,
    pub format: Format,
    pub links: Links,
    /// Findings of a rule that repeats are counted, not listed (`--no-group` lists).
    pub group: bool,
    pub outputs: &'a [(Format, PathBuf)],
}

/// The document `format` makes of a round's findings for a file or pipe: JSON on one
/// line, anything else as is. Colors only on a terminal.
pub fn document(format: Format, records: &[Record], analysis: &Analysis, group: bool, links: Links) -> String {
    match format {
        Format::Text => {
            let text = render::lint(records, links, group) + &render::lint_end(analysis, records);
            anstream::adapter::strip_str(&text).to_string()
        }
        _ => format.render(records, links, env!("CARGO_PKG_VERSION")),
    }
}

/// `text` as one line if it is JSON, else as it is.
fn one_line(text: &str) -> String {
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(json) => serde_json::to_string(&json).unwrap_or_else(|_| text.to_string()) + "\n",
        Err(_) => text.to_string(),
    }
}

/// Writes `text` to `path` ([`crate::util::write_atomic`]), only if the content differs.
/// A non-regular file (a device, a pipe) is never read: the read may never end.
pub fn write_if_changed(path: &Path, text: &str) -> std::io::Result<()> {
    let regular = !std::fs::metadata(path).is_ok_and(|there| !there.is_file());
    if regular && crate::util::read_whole(path).is_ok_and(|old| old == text.as_bytes()) {
        return Ok(());
    }
    crate::util::write_atomic(path, text.as_bytes())
}

/// Each `--output FORMAT=FILE` is written with the findings, `-` for standard output. Never over a file
/// the run read, nor over another output. The error names the last failed file; the others are still written.
pub fn write_outputs(
    outputs: &[(Format, PathBuf)],
    records: &[Record],
    analysis: &Analysis,
    group: bool,
) -> Result<(), String> {
    let mut failed = Ok(());
    let same = crate::project::paths::same_file;
    for (i, (format, path)) in outputs.iter().enumerate() {
        let text = document(*format, records, analysis, group, Links(false));
        let wrote = if path == Path::new("-") {
            // A standard output error is reported at the end ([`super::out::written`]).
            let _ = super::out::stdout().write_all(text.as_bytes());
            Ok(())
        } else if analysis.files.iter().any(|f| same(path, Path::new(&f.path))) {
            Err("the document reads this file, it is left as it is".to_string())
        } else if outputs[..i].iter().any(|(_, earlier)| same(path, earlier)) {
            Err("`--output` names this file twice, the first one is kept".to_string())
        } else {
            write_if_changed(path, &text).map_err(|e| e.to_string())
        };
        if let Err(e) = wrote {
            failed = Err(format!("{}: {e}", path.display()));
        }
    }
    failed
}

/// The identity of a finding for what is new and what is gone.
fn key(r: &Record) -> String {
    format!("{:?}{:?}{:?}{:?}{:?}", r.get("file"), r.get("line"), r.get("col"), r.get("code"), r.get("message"))
}

fn place(r: &Record) -> String {
    crate::linter::early::line(r).replacen("early ", "", 1)
}

/// The files a watch waits on: what the run read outside any TeX tree, minus the build's own files, and those of
/// the project it looked for in vain: one created later is a change.
fn read_by(analysis: &Analysis, looked: Vec<PathBuf>, dir: &Path) -> Vec<PathBuf> {
    let roots = &analysis.distribution.roots;
    analysis
        .files
        .iter()
        .map(|f| PathBuf::from(&f.path))
        .chain(looked)
        .map(|f| if f.is_absolute() { f } else { dir.join(f) })
        .filter_map(|f| {
            let missing = || {
                // the folder may be missing too: resolved as far as it is there
                let there = f.ancestors().find(|a| a.exists())?;
                let f = there.canonicalize().ok()?.join(f.strip_prefix(there).ok()?);
                f.starts_with(dir).then_some(f)
            };
            f.canonicalize().ok().or_else(missing)
        })
        .filter(|f| !f.is_dir() && !roots.iter().any(|r| f.starts_with(r)))
        .filter(|f| !super::compile::is_build_output(f))
        .collect()
}

/// What one round gave.
enum Round {
    Done(Box<Analysis>, Vec<Record>),
    /// An edit came during the round: it ended early and gave nothing.
    Cut,
    Failed(String),
}

/// One lint of `root` as the language server makes one: from the last round's checkpoints.
fn round<'a>(
    cfg: &'a Config,
    checkpoints: &mut Checkpoints<'a>,
    root: &Path,
    args: &Lint<'_>,
    stale: Box<dyn Fn() -> bool>,
) -> Round {
    let source = match crate::project::overlay::read_to_string(root) {
        Ok(text) => text,
        Err(e) => return Round::Failed(format!("{}: {e}", root.display())),
    };
    let (analysis, cut) =
        crate::analysis::probe::cancellable(stale, || match crate::plugins::discovery::is_document(&source) {
            true => Machine::build(checkpoints, &source, root, cfg, true),
            false => Machine::analyze(&source, Some(root), cfg),
        });
    if cut {
        return Round::Cut;
    }
    crate::util::progress::finish();
    let context = Context { analysis: &analysis, source: &source, format: args.format, links: args.links };
    let mut sink = std::io::sink();
    match args.command.run(&context, &mut sink) {
        Ok(Output::Lint(records)) => Round::Done(Box::new(analysis), records),
        Ok(_) => Round::Failed("this command gives no findings".into()),
        Err(e) => Round::Failed(e),
    }
}

/// `satex lint --watch`: lints `root`, writes the extra formats, waits for a change of a file the
/// run read, and lints again until Ctrl+C. Returns the last round's exit code: 1 if the document was unreadable.
/// `configure` rereads the settings when a `satex.yaml` changed.
pub fn lint(
    root: &Path,
    args: &Lint<'_>,
    mut configure: impl FnMut() -> Result<(Config, Vec<PathBuf>), String>,
) -> i32 {
    let mut out = super::out::stdout();
    let tty = crate::util::progress::terminal(std::io::stdout());
    catch_interrupt();
    let dir = root.canonicalize().ok().and_then(|r| r.parent().map(Path::to_path_buf)).unwrap_or_default();
    let (mut files, mut seen): (Vec<PathBuf>, Vec<u64>) = (Vec::new(), Vec::new());
    // Every settings file seen, even one now ignored: its repair is a change.
    let mut settings = HashSet::<PathBuf>::new();
    let (mut last, mut rounds, mut code) = (Vec::<Record>::new(), 0u32, 0);
    'settings: loop {
        let (cfg, layers) = match configure() {
            Ok(c) => c,
            Err(e) => {
                crate::util::progress::note!("satex: {e}");
                code = 1;
                // Settings are reread when one of their files changes: wait on what was watched.
                let mut times = WatchConfig::default();
                times.settle_ms = times.poll_ms;
                match wait(&files, &mut seen, true, &times, &mut || QUIT.load(SeqCst).then_some(Wake::Quit)) {
                    Wake::Quit => return code,
                    _ => continue 'settings,
                }
            }
        };
        let layers: Vec<PathBuf> = layers.into_iter().filter_map(|l| l.canonicalize().ok()).collect();
        settings.extend(layers.iter().cloned());
        // and where one may appear: a settings file created during the watch is a change too
        settings.extend(dir.ancestors().map(|d| d.join(crate::project::config::FILE_NAME)));
        let mut checkpoints = Checkpoints::new(&cfg);
        loop {
            // Until the round reports more, wait on the document, the settings and the last round's files.
            let (mut now, mut hashes) = (Vec::<PathBuf>::new(), Vec::<u64>::new());
            let mut keep = |f: PathBuf, h: Option<u64>| {
                if !now.contains(&f) {
                    hashes.push(h.unwrap_or_else(|| contents(std::slice::from_ref(&f))[0]));
                    now.push(f);
                }
            };
            let main = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
            for f in std::iter::once(main).chain(settings.iter().cloned()) {
                let old = files.iter().position(|o| *o == f).map(|i| seen[i]);
                keep(f, old);
            }
            for (f, h) in files.iter().zip(&seen) {
                keep(f.clone(), Some(*h));
            }
            (files, seen) = (now, hashes);
            let started = Instant::now();
            let (every, last_check, flagged) =
                (cfg.watch.poll_ms.max(1), std::cell::Cell::new(Instant::now()), std::cell::Cell::new(false));
            let (watched, known) = (files.clone(), seen.clone());
            let stale = Box::new(move || {
                if flagged.get() || QUIT.load(SeqCst) {
                    return true;
                }
                if last_check.get().elapsed() < Duration::from_millis(every) {
                    return false;
                }
                last_check.set(Instant::now());
                flagged.set(contents(&watched) != known);
                flagged.get()
            });
            if !checkpoints.installation_stands() {
                checkpoints.outside_changed();
            }
            let result = round(&cfg, &mut checkpoints, root, args, stale);
            // What the run read joins the watch. A file that differs from what the run saw when it
            // opened it was edited during the round: it counts as changed, so a round follows.
            if let Round::Done(analysis, _) = &result {
                let moved: HashSet<PathBuf> = (checkpoints.reads().iter())
                    .filter(|r| r.text() && !r.holds())
                    .filter_map(|r| r.path.canonicalize().ok())
                    .collect();
                for f in read_by(analysis, checkpoints.looked(), &dir) {
                    if !files.contains(&f) {
                        seen.push(if moved.contains(&f) { u64::MAX } else { contents(std::slice::from_ref(&f))[0] });
                        files.push(f);
                    }
                }
            }
            match result {
                Round::Cut => {}
                Round::Failed(e) => {
                    (code, rounds) = (1, rounds + 1);
                    if tty && args.format.is_text() {
                        let _ = out.write_all(CLEAR);
                    }
                    crate::util::progress::note!("satex: {e}");
                }
                Round::Done(analysis, records) => {
                    (code, rounds) = (0, rounds + 1);
                    let seconds = started.elapsed().as_secs_f64();
                    if let Err(e) = write_outputs(args.outputs, &records, &analysis, args.group) {
                        crate::util::progress::note!("satex: {e}");
                    }
                    let (new, gone) = (
                        records
                            .iter()
                            .filter(|r| !crate::linter::suppressed(r) && !last.iter().any(|l| key(l) == key(r)))
                            .collect::<Vec<_>>(),
                        last.iter()
                            .filter(|l| !crate::linter::suppressed(l) && !records.iter().any(|r| key(r) == key(l)))
                            .collect::<Vec<_>>(),
                    );
                    let status = status(&files, &dir, rounds, seconds);
                    let body = document(args.format, &records, &analysis, args.group, args.links);
                    match (args.format, tty) {
                        (Format::Text, true) => {
                            let mut screen = body;
                            let delta = |label: &str, rs: &[&Record]| {
                                rs.iter().map(|r| format!("{label} {}\n", place(r))).collect::<String>()
                            };
                            if rounds > 1 {
                                screen += &(delta("new ", &new) + &delta("gone", &gone));
                            }
                            let _ = out.write_all(CLEAR);
                            let _ = writeln!(out, "{screen}{}", render::label(&status));
                        }
                        (format, _) => {
                            let text = match format {
                                Format::Text => render::terminal_safe(&body),
                                _ => one_line(&body),
                            };
                            let _ = write!(out, "{text}");
                            // One document per round, ended by a form feed line (JSON: one line).
                            if serde_json::from_str::<serde_json::Value>(&body).is_err() {
                                let _ = out.write_all(b"\x0c\n");
                            }
                            let _ = out.flush();
                            anstream::eprintln!("{}", render::status(&format!("satex: {status}")));
                        }
                    }
                    let _ = out.flush();
                    last = records;
                }
            }
            if INTERRUPTED.load(SeqCst) {
                return code;
            }
            let mut interrupt = || QUIT.load(SeqCst).then_some(Wake::Quit);
            match wait(&files, &mut seen, true, &cfg.watch, &mut interrupt) {
                Wake::Quit => return code,
                Wake::Forced => {}
                Wake::Changed(changed) => {
                    let changed: HashSet<_> = changed.into_iter().collect();
                    if settings.iter().any(|l| changed.contains(l)) {
                        continue 'settings;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod status_tests {
    use super::*;

    /// Bug pinned: the line named no file and did not say how to stop.
    #[test]
    fn the_status_names_three_files_and_says_once_how_to_stop() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).canonicalize().unwrap();
        let files: Vec<PathBuf> =
            ["Cargo.toml", "src/lib.rs", "src/cli/watch.rs", "src/cli/render.rs"].map(|f| dir.join(f)).into();
        let first = status(&files, &dir, 1, 5.3);
        let [lib, watch] =
            [&files[1], &files[2]].map(|f| f.strip_prefix(&dir).unwrap().components().collect::<PathBuf>());
        let (lib, watch) = (lib.display(), watch.display());
        assert_eq!(first, format!("watching Cargo.toml, {lib}, {watch} and 1 more, round 1: 5.3 s · Ctrl+C stops"));
        assert!(!status(&files, &dir, 2, 0.1).contains("Ctrl+C"));
    }
}
