//! A warm engine for the `satex` build (`compile.warm`). After a build, pdfTeX waits in
//! its open of the main file's name: a named pipe under the build's keep ([`pipe`]). The
//! next pass feeds the pipe the text instead of starting an engine, saving the start
//! (kpathsea's file database and the format's load).
//!
//! Sound because pdfTeX opens the name it was given (tex.web § 537) and reads nothing
//! before the open returns. No project file is touched, and the engine runs where a fresh
//! one does, so every other name means what it means there. Only the engine's own output
//! (log, recorder, SyncTeX, memory statistics) shows the pipe's name, and the build puts
//! the main file's name back. The job name is the file's own (§ 537). The engine reads
//! the clock as it starts (§ 241): one started in another minute, on another format or
//! under another environment is not used. Linux only: the engine must be seen waiting in
//! its open (`/proc/PID/wchan`).
//!
//! An engine no build took ends with its minute. A reaper (`satex --warm-reap KEEP`,
//! [`reap`]) outlives the build to end it. Whoever uses or ends an engine first takes its
//! record by rename ([`claim`]), so a build and the reaper never both act.
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

/// The engine's directory under the build's keep (`.satex-build`): its pipe, record and output.
const DIR: &str = "warm";
/// What the kernel names the wait of a pipe's open for its other end (`fs/pipe.c`).
const WAITING: &str = "wait_for_partner";

/// The engine waiting for the next pass: its process, the minute it started, the format file's
/// size and time, and the command it runs (in `dir`).
struct Record {
    pid: u32,
    minute: u64,
    format: String,
    command: Vec<String>,
}

fn record_path(keep: &Path) -> PathBuf {
    keep.join(DIR).join("engine")
}

fn read(keep: &Path) -> Option<Record> {
    read_at(&record_path(keep))
}

fn read_at(record: &Path) -> Option<Record> {
    let text = crate::util::read_to_string(record).ok()?;
    let mut lines = text.lines();
    let pid = lines.next()?.parse().ok()?;
    let minute = lines.next()?.parse().ok()?;
    let format = lines.next()?.to_string();
    Some(Record { pid, minute, format, command: lines.map(str::to_string).collect() })
}

fn minute() -> u64 {
    crate::util::unix_now().as_secs() / 60
}

/// The format file a command loads (`-fmt=PATH`), by size and time: a dump in between is another format.
fn format_stamp(command: &[String]) -> String {
    let fmt = command.iter().find_map(|a| a.strip_prefix("-fmt="));
    fmt.map(|f| super::compile::file_stamp(Path::new(&format!("{f}.fmt")))).unwrap_or_default()
}

/// Whether process `pid` waits in a pipe's open.
fn in_open(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/wchan")).is_ok_and(|w| w.trim() == WAITING)
}

/// Whether process `pid` waits in a pipe's open, with `dir` as its directory.
fn waiting(pid: u32, dir: &Path) -> bool {
    let cwd = std::fs::read_link(format!("/proc/{pid}/cwd")).ok();
    in_open(pid) && cwd.is_some_and(|c| dir.canonicalize().is_ok_and(|d| d == c))
}

fn alive(pid: u32) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    // the state follows the command's closing parenthesis; a zombie has ended
    stat.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().next()).is_some_and(|s| s != "Z")
}

/// The record of `keep`'s engine, taken: whoever renames it first has the engine, for use or to end it.
fn claim(keep: &Path) -> Option<Record> {
    let mine = keep.join(DIR).join(format!("engine.{}", std::process::id()));
    std::fs::rename(record_path(keep), &mine).ok()?;
    let record = read_at(&mine);
    let _ = std::fs::remove_file(&mine);
    record
}

/// Stops the engine of `keep`, if any, and waits for its end.
fn stop(keep: &Path) {
    if let Some(r) = claim(keep) {
        end(&r);
    }
}

/// Stops the engine `r` names and waits for its end.
fn end(r: &Record) {
    // the recorded process only: its number may have gone to another since
    let ours = || alive(r.pid) && runs(r.pid, &r.command);
    if ours() {
        crate::util::process::kill(r.pid, "TERM");
    }
    while ours() {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// Seconds from the start of an engine's minute until it is reaped: one past the minute, so a build
/// that found it usable has claimed it by then.
const REAP_AT: u64 = 61;

/// `satex --warm-reap KEEP`: starts the engine the spec in `keep` names, as its child, and ends it
/// a second after its minute unless a build took it. It outlives the build, and the engine dies
/// with it (`PR_SET_PDEATHSIG`): killed by whatever signal, no engine waits in its open for ever.
pub fn reap(keep: &Path) {
    let Some(mut child) = spawn(keep) else { return };
    let Some(r) = read(keep) else { return };
    let now = || crate::util::unix_now().as_secs();
    let over = r.minute * 60 + REAP_AT;
    // a build takes it within its minute and feeds it at once; one still in its open
    // after that has no build, also when its record went with a removed keep
    while now() < over {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    std::thread::sleep(LOADING);
    if read(keep).is_some_and(|e| e.pid == r.pid) {
        stop(keep);
    } else if in_open(r.pid) {
        end(&r);
    }
    // a taken engine runs on: this process stays its parent until it ends
    let _ = child.wait();
    // the engine's directory: the spec's first line
    let cwd =
        crate::util::read_to_string(keep.join(DIR).join(SPEC)).ok().and_then(|s| s.lines().next().map(PathBuf::from));
    unrecorded(&r, cwd.as_deref());
}

/// Removes the recorder's first file (`⟨program⟩⟨pid⟩.fls`) of the ended engine `r`. An engine that reads its document
/// renames it, one stopped while it waits leaves it: a thousand piled up, copied with every build.
/// The file is in the output directory, else in the engine's `cwd`.
fn unrecorded(r: &Record, cwd: Option<&Path>) {
    let out = r.command.iter().find_map(|a| a.strip_prefix("-output-directory=")).map(Path::new).or(cwd);
    let tail = format!("{}.fls", r.pid);
    for entry in out.and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.strip_suffix(&tail).is_some_and(|program| !program.ends_with(|c: char| c.is_ascii_digit())) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The engine of `keep`'s spec, started here: its record written, its parent this process.
fn spawn(keep: &Path) -> Option<std::process::Child> {
    let spec = crate::util::read_to_string(keep.join(DIR).join(SPEC)).ok()?;
    let mut lines = spec.lines();
    let dir = lines.next()?;
    let count: usize = lines.next()?.parse().ok()?;
    let env: Vec<(&str, &str)> = lines.by_ref().take(count).filter_map(|l| l.split_once('=')).collect();
    let command: Vec<String> = lines.map(str::to_string).collect();
    let out = std::fs::File::create(keep.join(DIR).join("out")).ok()?;
    let mut engine = Command::new(command.first()?);
    engine.args(&command[1..]).current_dir(dir).envs(env);
    engine.stdin(std::process::Stdio::null()).stderr(out.try_clone().ok()?).stdout(out);
    // it outlives the build: nothing the build was handed stays open with it
    super::group::alone(&mut engine);
    // SAFETY: runs between fork and exec; `prctl` is async-signal-safe and touches no memory.
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(&mut engine, || {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
    let child = engine.spawn().ok()?;
    let text = format!("{}\n{}\n{}\n{}\n", child.id(), minute(), format_stamp(&command), command.join("\n"));
    // whole or not at all: the build polls for it while it is written
    crate::util::write_atomic(&record_path(keep), text.as_bytes()).ok()?;
    Some(child)
}

/// Whether process `pid` runs `command`.
fn runs(pid: u32, command: &[String]) -> bool {
    let line = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    let words: Vec<&[u8]> = line.split(|&b| b == 0).filter(|w| !w.is_empty()).collect();
    words.len() == command.len() && words.iter().zip(command).all(|(w, c)| *w == c.as_bytes())
}

/// Waits for the engine of `keep` to load its format and reach its open; one not seen waiting
/// there in time is stopped. (An engine of an older satex waits on a pipe in the main file's own
/// place: stopped here, it never opens the file a build writes there.)
pub fn settle(keep: &Path, dir: &Path) {
    let Some(r) = read(keep) else { return };
    let deadline = std::time::Instant::now() + LOADING;
    while alive(r.pid) && !waiting(r.pid, dir) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    if !waiting(r.pid, dir) {
        stop(keep);
    }
}

/// How long a build waits for the engine to finish loading: about a fresh engine's start.
const LOADING: std::time::Duration = std::time::Duration::from_millis(500);

/// `satex`'s first argument for [`reap`], then the keep.
pub const REAP: &str = "--warm-reap";

/// What the reaper starts: the engine's directory, its environment, its command.
const SPEC: &str = "spec";

/// The main file's text while the pipe of satex 0.2.5 took its place.
const SOURCE: &str = "source";

/// A run reading `path` while the warm pipe of satex 0.2.5 sits there would wait forever: the
/// engine is stopped and its kept text put back first. Other pipes stay.
pub fn reclaim(path: &Path) {
    let dir = crate::project::paths::dir_of(path);
    if is_pipe(path) {
        states(&dir).iter().filter(|_| is_pipe(path)).for_each(|at| put_back(path, &dir, at));
    }
}

/// [`reclaim`] for each file of `dir`, before a scan or a build reads one: the file's pipe is the state
/// folder's own (`warm/pipe`), linked in its place.
pub fn reclaim_all(dir: &Path) {
    use std::os::unix::fs::MetadataExt;
    let id = |p: &Path| std::fs::symlink_metadata(p).ok().filter(|_| is_pipe(p)).map(|m| (m.dev(), m.ino()));
    for at in states(dir) {
        let Some(pipe) = id(&at.join(super::compile::KEEP).join(DIR).join("pipe")) else { continue };
        let files = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
        files.filter(|p| id(p) == Some(pipe)).for_each(|p| put_back(&p, dir, &at));
    }
}

/// Where builds of `dir` may have kept their state: there, and in the output folder its build files name.
fn states(dir: &Path) -> Vec<PathBuf> {
    let project = crate::project::build_files::Project::discover_with(dir, &Default::default());
    // only read: whether the folder is trusted does not matter
    let out = super::compile::output_dir(&project, dir, true);
    std::iter::once(dir.to_path_buf()).chain(out).collect()
}

fn is_pipe(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| std::os::unix::fs::FileTypeExt::is_fifo(&m.file_type()))
}

/// The text kept in `at` put in place of the pipe `path` of `dir`. The state may be a stranger's: no link in it is
/// followed, and only an engine seen waiting in `dir` is stopped.
fn put_back(path: &Path, dir: &Path, at: &Path) {
    let keep = at.join(super::compile::KEEP);
    let (warm, source) = (keep.join(DIR), keep.join(DIR).join(SOURCE));
    let is = |p: &Path, kind: fn(&std::fs::Metadata) -> bool| std::fs::symlink_metadata(p).is_ok_and(|m| kind(&m));
    if !is(&keep, |m| m.is_dir()) || !is(&warm, |m| m.is_dir()) || !is(&source, |m| m.is_file()) {
        return;
    }
    let Ok(text) = crate::util::read_whole(source) else { return };
    if read(&keep).is_some_and(|r| waiting(r.pid, dir)) {
        stop(&keep);
    }
    let _ = put(path, &text);
}

/// Writes `text` to `path` through a new file put in its place: a pipe there is replaced, never fed.
pub fn put(path: &Path, text: &[u8]) -> std::io::Result<()> {
    let (next, mut file) = crate::util::fresh_beside(path)?;
    std::io::Write::write_all(&mut file, text)?;
    std::fs::rename(&next, path)
}

/// The pipe the engine of `keep` reads in `file`'s stead: named like it, so the job is too.
pub fn pipe(keep: &Path, file: &str) -> PathBuf {
    keep.join(DIR).join("in").join(file)
}

/// The pass `command` in `dir` by the waiting engine, when that engine runs this command on the
/// current format and started this minute: fed `file`'s text, its status from its log (not this
/// process's child). Any other engine is stopped, and the pass goes to a fresh one.
/// The variables TeX may read (`compile::read_by_tex`) of `vars`, with `more` as a pass adds them.
fn read_by_tex(vars: impl Iterator<Item = (OsString, OsString)>, more: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    let mut read: Vec<(OsString, OsString)> = vars
        .filter(|(k, _)| super::compile::read_by_tex(&k.to_string_lossy()))
        .filter(|(k, _)| !more.iter().any(|(m, _)| k == m))
        .chain(more.iter().map(|(k, v)| (k.into(), v.into())))
        .collect();
    read.sort_unstable();
    read
}

/// What process `pid` has of them: an engine started under another search path or pinned clock
/// is not the engine a pass would start now.
fn environment(pid: u32) -> Option<Vec<(OsString, OsString)>> {
    use std::os::unix::ffi::OsStringExt;
    let all = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
    let pairs = all.split(|&b| b == 0).filter(|p| !p.is_empty()).map(|p| {
        let at = p.iter().position(|&b| b == b'=').unwrap_or(p.len());
        (OsString::from_vec(p[..at].to_vec()), OsString::from_vec(p[(at + 1).min(p.len())..].to_vec()))
    });
    Some(read_by_tex(pairs, &[]))
}

/// (`env`: what the passes add to this process's environment.)
pub fn take(
    keep: &Path,
    dir: &Path,
    command: &[String],
    file: &str,
    log: &Path,
    env: &[(&str, &str)],
) -> Option<ExitStatus> {
    // an engine still loading its format gets to its open sooner than a fresh one would
    settle(keep, dir);
    let r = claim(keep)?;
    let usable = r.command == command
        && runs(r.pid, command)
        && r.minute == minute()
        && r.format == format_stamp(command)
        && environment(r.pid).is_some_and(|theirs| theirs == read_by_tex(std::env::vars_os(), env))
        && waiting(r.pid, dir)
        && std::fs::symlink_metadata(dir.join(file)).is_ok_and(|m| m.is_file());
    let text = usable.then(|| crate::util::read_whole(dir.join(file)).ok()).flatten();
    let Some(text) = text else {
        end(&r);
        return None;
    };
    let fed = feed(&pipe(keep, file), &text);
    if fed.is_err() {
        if runs(r.pid, command) {
            crate::util::process::kill(r.pid, "TERM");
        }
        return None;
    }
    // An engine back in a pipe's open took the text and asks for it again: no build waits for
    // that. It is ended, and the pass is a fresh engine's.
    let mut asked: Option<std::time::Instant> = None;
    while alive(r.pid) && runs(r.pid, command) {
        std::thread::sleep(std::time::Duration::from_millis(1));
        match waiting(r.pid, dir) {
            true if asked.get_or_insert_with(std::time::Instant::now).elapsed() > LOADING => {
                end(&r);
                return None;
            }
            true => {}
            false => asked = None,
        }
    }
    // web2c exits 1 once TeX's history is past warnings (tex.web § 76): an error in the log
    let failed = crate::util::read_to_string(log).is_ok_and(|l| super::compile::has_error(&l, dir));
    Some(std::os::unix::process::ExitStatusExt::from_raw(i32::from(failed) << 8))
}

/// The text into the pipe the engine waits on. Opened without waiting: no engine at its other end
/// is an error, not a hang.
fn feed(pipe: &Path, text: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut w = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(pipe)?;
    let mut rest = text;
    while !rest.is_empty() {
        match w.write(rest) {
            Ok(n) => rest = &rest[n..],
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(1))
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Starts the engine for the next build: `command` in `dir`, its input the [`pipe`] of `file`.
/// With `env` as the passes have it. Gives the seconds it waits at most, None when none started.
pub fn start(keep: &Path, dir: &Path, command: &[String], file: &str, env: &[(&str, &str)]) -> Option<u64> {
    stop(keep);
    let (at, pipe) = (keep.join(DIR), pipe(keep, file));
    let _ = std::fs::create_dir_all(pipe.parent().unwrap_or(&at));
    let _ = std::fs::remove_file(&pipe);
    if !Command::new("mkfifo").arg(&pipe).status().is_ok_and(|s| s.success()) {
        return None;
    }
    command.first()?;
    let mut spec = format!("{}\n{}\n", dir.display(), env.len());
    for (k, v) in env {
        spec.push_str(&format!("{k}={v}\n"));
    }
    spec.push_str(&command.join("\n"));
    std::fs::write(at.join(SPEC), spec).ok()?;
    // its reaper, in a group of its own: it starts the engine, outlives this build and who ends
    // the build's group
    let satex = std::env::current_exe().ok()?;
    let mut reaper = Command::new(satex);
    reaper.arg(REAP).arg(keep).stdin(std::process::Stdio::null());
    reaper.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    std::os::unix::process::CommandExt::process_group(&mut reaper, 0);
    super::group::alone(&mut reaper);
    reaper.spawn().ok()?;
    // the engine is the reaper's: its record says when it is there
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while read(keep).is_none() {
        if std::time::Instant::now() > deadline {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    // the reaper ends it a second after its minute
    Some(REAP_AT - crate::util::unix_now().as_secs() % 60)
}
