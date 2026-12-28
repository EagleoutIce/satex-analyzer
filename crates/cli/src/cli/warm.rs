//! A warm engine for the `satex` build (`compile.warm`, Linux). After a build, pdfTeX waits in its open of the main file's
//! name, which is a named pipe under the build's keep ([`pipe`]). The next pass writes the text into the pipe and saves
//! the engine's start (kpathsea's file database and loading the format).
//! This is sound because pdfTeX reads nothing before the open returns (tex.web § 537). Only the engine's own output (log,
//! recorder, SyncTeX) shows the pipe's name, and the build puts the main file's back. The engine reads the clock as it
//! starts (§ 241), so one from another minute, format or environment is not used. A reaper (`satex --warm-reap KEEP`,
//! [`reap`]) ends an engine that no build took. Whoever uses or ends an engine takes its record by rename first
//! ([`claim`]), so build and reaper never both act.
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

const DIR: &str = "warm";
/// What the kernel names the wait of a pipe's open for its other end (`fs/pipe.c`).
const WAITING: &str = "wait_for_partner";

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

fn format_stamp(command: &[String]) -> String {
    let fmt = command.iter().find_map(|a| a.strip_prefix("-fmt="));
    fmt.map(|f| super::compile::file_stamp(Path::new(&format!("{f}.fmt")))).unwrap_or_default()
}

fn in_open(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/wchan")).is_ok_and(|w| w.trim() == WAITING)
}

fn waiting(pid: u32, dir: &Path) -> bool {
    let cwd = std::fs::read_link(format!("/proc/{pid}/cwd")).ok();
    in_open(pid) && cwd.is_some_and(|c| dir.canonicalize().is_ok_and(|d| d == c))
}

fn alive(pid: u32) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    stat.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().next()).is_some_and(|s| s != "Z")
}

/// whoever renames the record first may use or end the engine
fn claim(keep: &Path) -> Option<Record> {
    let mine = keep.join(DIR).join(format!("engine.{}", std::process::id()));
    std::fs::rename(record_path(keep), &mine).ok()?;
    let record = read_at(&mine);
    let _ = std::fs::remove_file(&mine);
    record
}

fn stop(keep: &Path) {
    if let Some(r) = claim(keep) {
        end(&r);
    }
}

fn end(r: &Record) {
    // its number may belong to another process by now
    let ours = || alive(r.pid) && runs(r.pid, &r.command);
    if ours() {
        crate::util::process::kill(r.pid, "TERM");
    }
    while ours() {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// One second past the minute, so a build that found the engine usable has claimed it.
const REAP_AT: u64 = 61;

/// `satex --warm-reap KEEP`: the engine dies with this reaper (`PR_SET_PDEATHSIG`), so none waits in its open for ever.
pub fn reap(keep: &Path) {
    let Some(mut child) = spawn(keep) else { return };
    let Some(r) = read(keep) else { return };
    let now = || crate::util::unix_now().as_secs();
    let over = r.minute * 60 + REAP_AT;
    // A build claims the engine within its minute. After that nothing will, even if the record went with a removed
    // keep.
    while now() < over {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    std::thread::sleep(LOADING);
    if read(keep).is_some_and(|e| e.pid == r.pid) {
        stop(keep);
    } else if in_open(r.pid) {
        end(&r);
    }
    let _ = child.wait();
    let cwd =
        crate::util::read_to_string(keep.join(DIR).join(SPEC)).ok().and_then(|s| s.lines().next().map(PathBuf::from));
    unrecorded(&r, cwd.as_deref());
}

/// a stopped engine never renames its recorder file, and they piled up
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

fn spawn(keep: &Path) -> Option<std::process::Child> {
    let spec = crate::util::read_to_string(keep.join(DIR).join(SPEC)).ok()?;
    let mut lines = spec.lines();
    let dir = lines.next()?;
    let command: Vec<String> = lines.map(str::to_string).collect();
    let out = crate::util::fresh_log(&keep.join(DIR).join("out")).ok()?;
    let mut engine = Command::new(command.first()?);
    engine.args(&command[1..]).current_dir(dir);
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

fn runs(pid: u32, command: &[String]) -> bool {
    let line = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    let words: Vec<&[u8]> = line.split(|&b| b == 0).filter(|w| !w.is_empty()).collect();
    words.len() == command.len() && words.iter().zip(command).all(|(w, c)| *w == c.as_bytes())
}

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

const LOADING: std::time::Duration = std::time::Duration::from_millis(500);

pub const REAP: &str = "--warm-reap";

/// The environment is not written here, as that would show it to others.
const SPEC: &str = "spec";

const SOURCE: &str = "source";

/// a run reading a pipe satex 0.2.5 left in a file's place would wait forever
pub fn reclaim(path: &Path) {
    let dir = crate::project::paths::dir_of(path);
    if is_pipe(path) {
        states(&dir).iter().filter(|_| is_pipe(path)).for_each(|at| put_back(path, &dir, at));
    }
}

/// Must run before a scan or a build reads the files: a left pipe would block the read.
pub fn reclaim_all(dir: &Path) {
    use std::os::unix::fs::MetadataExt;
    let id = |p: &Path| std::fs::symlink_metadata(p).ok().filter(|_| is_pipe(p)).map(|m| (m.dev(), m.ino()));
    for at in states(dir) {
        let Some(pipe) = id(&at.join(super::compile::KEEP).join(DIR).join("pipe")) else { continue };
        let files = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
        files.filter(|p| id(p) == Some(pipe)).for_each(|p| put_back(&p, dir, &at));
    }
}

fn states(dir: &Path) -> Vec<PathBuf> {
    let project = crate::project::build_files::Project::discover_with(dir, &Default::default());
    // Trust does not matter here: the folder is only read.
    let out = super::compile::output_dir(&project, dir, true);
    std::iter::once(dir.to_path_buf()).chain(out).collect()
}

fn is_pipe(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| std::os::unix::fs::FileTypeExt::is_fifo(&m.file_type()))
}

/// The state folder may be a stranger's: no link in it is followed, and only an engine seen waiting in `dir` is stopped.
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

/// a pipe there is replaced, never fed
pub fn put(path: &Path, text: &[u8]) -> std::io::Result<()> {
    let (next, mut file) = crate::util::fresh_beside(path)?;
    std::io::Write::write_all(&mut file, text)?;
    std::fs::rename(&next, path)
}

pub fn pipe(keep: &Path, file: &str) -> PathBuf {
    keep.join(DIR).join("in").join(file)
}

fn read_by_tex(vars: impl Iterator<Item = (OsString, OsString)>, more: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    let mut read: Vec<(OsString, OsString)> = vars
        .filter(|(k, _)| super::compile::read_by_tex(&k.to_string_lossy()))
        .filter(|(k, _)| !more.iter().any(|(m, _)| k == m))
        .chain(more.iter().map(|(k, v)| (k.into(), v.into())))
        .collect();
    read.sort_unstable();
    read
}

fn environment(pid: u32) -> Option<Vec<(OsString, OsString)>> {
    use std::os::unix::ffi::OsStringExt;
    let all = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
    let pairs = all.split(|&b| b == 0).filter(|p| !p.is_empty()).map(|p| {
        let at = p.iter().position(|&b| b == b'=').unwrap_or(p.len());
        (OsString::from_vec(p[..at].to_vec()), OsString::from_vec(p[(at + 1).min(p.len())..].to_vec()))
    });
    Some(read_by_tex(pairs, &[]))
}

pub fn take(
    keep: &Path,
    dir: &Path,
    command: &[String],
    file: &str,
    log: &Path,
    env: &[(&str, &str)],
) -> Option<ExitStatus> {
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
    // An engine that reopens the pipe took the text and wants it again. No build waits for that, so end it.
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

/// opened without waiting: no engine at the other end is an error, not a hang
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

pub fn start(keep: &Path, dir: &Path, command: &[String], file: &str, env: &[(&str, &str)]) -> Option<u64> {
    stop(keep);
    let (at, pipe) = (keep.join(DIR), pipe(keep, file));
    let _ = std::fs::create_dir_all(pipe.parent().unwrap_or(&at));
    let _ = std::fs::remove_file(&pipe);
    if !Command::new("mkfifo").arg(&pipe).status().is_ok_and(|s| s.success()) {
        return None;
    }
    command.first()?;
    let spec = format!("{}\n{}", dir.display(), command.join("\n"));
    crate::util::write_atomic(&at.join(SPEC), spec.as_bytes()).ok()?;
    // The reaper has its own process group to outlive this build and whoever ends the build's group.
    let satex = std::env::current_exe().ok()?;
    let mut reaper = Command::new(satex);
    reaper.arg(REAP).arg(keep).envs(env.iter().copied()).stdin(std::process::Stdio::null());
    reaper.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    std::os::unix::process::CommandExt::process_group(&mut reaper, 0);
    super::group::alone(&mut reaper);
    reaper.spawn().ok()?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while read(keep).is_none() {
        if std::time::Instant::now() > deadline {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    Some(REAP_AT - crate::util::unix_now().as_secs() % 60)
}
