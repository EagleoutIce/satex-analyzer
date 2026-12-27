//! Engine snapshots for a build's passes (`compile.snapshots`, Linux). A pass runs the unmodified
//! engine with a preloaded library (`snap.c`, built in by build.rs). At each `.aux` it writes, each
//! `\include`, each project `.tex` it reads and every `compile.snapshot_lines` lines read, the engine
//! forks a frozen holder (`satex-snap-K`). The build copies the files written so far and goes on.
//! The next pass resumes the last holder whose past still holds: a fork reopens each file by name at
//! its position. Holders past `compile.snapshot_holders` or `compile.snapshot_memory` end, the least
//! CPU-saving first.
//!
//! Sound because a pass is a function of what it reads, the names it looked for, the command, its
//! environment and the clock. A holder holds while every file read before its pause reads the same:
//! by metadata, by content where the pass wrote it later (hash `H` before the write), or by prefix for
//! a file still open (an edit past the pause re-reads). Every name looked for in vain must still be
//! missing. Files written before the pause are restored. A shell escape (`runsystem`), another command,
//! environment, format, engine or clock grain (`day` or `minute`) parts a pass from every holder.
//! Anything off runs the pass plainly. A rename takes a descriptor's name along (web2c's `.fls`).
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

/// One pass: `command` (engine and options) on `file` in `dir`, writing `job` into `at`.
pub struct Pass<'a> {
    pub keep: &'a Path,
    pub dir: &'a Path,
    pub at: &'a Path,
    pub command: &'a [String],
    pub file: &'a str,
    pub job: &'a str,
    /// `day` or `minute`: how long a holder may stand for a fresh pass's clock.
    pub grain: &'a str,
    /// Hours a holder waits for a build.
    pub hours: u32,
    /// Lines of project files between pauses, holders kept at most, their share of the RAM.
    pub lines: usize,
    pub holders: usize,
    pub memory: f64,
    pub env: &'a [(&'a str, &'a str)],
}

/// How a pass ran: its status and the snapshot it resumed.
pub struct Ran {
    pub status: ExitStatus,
    pub resumed: Option<Resumed>,
}

/// The snapshot a pass resumed, counted from 1, if any, of how many, and why it was none after it.
#[derive(Clone)]
pub struct Resumed {
    at: Option<usize>,
    of: usize,
    later: Option<Unusable>,
}

/// Why a pass resumed no later snapshot.
#[derive(Clone)]
enum Unusable {
    /// The holders of the next so many are gone: ended by satex past its bounds, or by the system when memory runs
    /// short.
    Ended(usize),
    /// The next one read or missed this file, which is another now.
    Changed(String),
}

impl Resumed {
    /// What a build says of it, where the clock is told to the `grain`.
    pub fn said(&self, grain: &str) -> String {
        let (resumed, after) = match self.at {
            Some(at) => (format!("resumed at snapshot {at}/{} (its clock, same {grain})", self.of), " after it"),
            None => ("no snapshot resumed".to_string(), ""),
        };
        match &self.later {
            None => resumed,
            Some(Unusable::Ended(n)) => format!("{resumed}, {n}{after} no longer held"),
            Some(Unusable::Changed(file)) => {
                format!("{resumed}, {file} changed before snapshot {}", self.at.unwrap_or(0) + 1)
            }
        }
    }
}

/// Whether snapshots serve a LaTeX document: one with an `\include`, an `\input` or `lines` lines,
/// and its file named. Never where the library is not built in: the warm engine serves there.
pub fn fits(source: &str, file: &str, lines: usize) -> bool {
    if LIBRARY.is_empty() {
        return false;
    }
    let parts = source.contains("\\include") || source.contains("\\input");
    (parts || source.lines().count() >= lines.max(1)) && !file.starts_with(['\\', '&'])
}

/// A content's hash as the pause files write it.
fn digest(bytes: &[u8]) -> String {
    format!("{:016x}", fnv(bytes))
}

/// FNV-1a, as `snap.c` hashes.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(14695981039346656037, |h, &b| (h ^ b as u64).wrapping_mul(1099511628211))
}

/// A file's metadata as `snap.c` logs it.
fn meta(path: &Path) -> String {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).map_or_else(
        |_| "-".into(),
        |m| {
            let (ms, mn, cs, cn) = (m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec());
            format!("{} {} {} {ms}.{mn:09} {cs}.{cn:09}", m.dev(), m.ino(), m.size())
        },
    )
}

/// One line of the library's log; reads, writes and open inputs name their descriptor.
enum Rec {
    Read(String, String, i32),
    /// An input a resumed run reopened by name: from here its text is the file's now.
    Reopen(String, String, i32),
    Hash(String, String),
    Wrote(String, i32),
    Open(usize, i32),
    /// A name looked for and not found.
    Missing(String),
    /// A file renamed: from, to.
    Renamed(String, String),
    /// A pause: its index, holder, the log's length after it and the pass's CPU milliseconds there.
    Pause(usize, u32, u64, u64),
}

fn parse(log: &str) -> Vec<Rec> {
    let mut at = 0;
    let mut out = Vec::new();
    for line in log.split_inclusive('\n') {
        at += line.len() as u64;
        let f: Vec<&str> = line.trim_end_matches('\n').split('\t').collect();
        out.push(match f[..] {
            ["R", p, m, fd] => Rec::Read(p.into(), m.into(), fd.parse().unwrap_or(-1)),
            ["U", p, m, fd] => Rec::Reopen(p.into(), m.into(), fd.parse().unwrap_or(-1)),
            ["H", p, h] => Rec::Hash(p.into(), h.into()),
            ["W", p, fd] => Rec::Wrote(p.into(), fd.parse().unwrap_or(-1)),
            ["M", p] => Rec::Missing(p.into()),
            ["N", from, to] => Rec::Renamed(from.into(), to.into()),
            ["O", _, n, fd] => Rec::Open(n.parse().unwrap_or(usize::MAX), fd.parse().unwrap_or(-1)),
            ["P", k, pid, w] if line.ends_with('\n') => {
                Rec::Pause(k.parse().unwrap_or(0), pid.parse().unwrap_or(0), at, w.parse().unwrap_or(0))
            }
            _ => break,
        });
    }
    out
}

/// The records of the log file `path`.
fn read_log(path: &Path) -> Vec<Rec> {
    parse(&crate::util::read_to_string(path).unwrap_or_default())
}

/// The pid of the run in `ctl`, while it is recorded.
fn running(ctl: &Path) -> Option<u32> {
    crate::util::read_to_string(ctl.join("running")).ok()?.trim().parse().ok()
}

/// Whether holder `pid` of snapshot `k` lives. One that ended keeps its name until its parent takes note, which the
/// first process of a container may never do.
fn holds(pid: u32, k: usize) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    let of = stat.split_once(" (").and_then(|(_, rest)| rest.rsplit_once(") "));
    of.is_some_and(|(name, state)| name == format!("satex-snap-{k}") && !state.starts_with(['Z', 'X']))
}

/// What parts this pass from every holder but files: command, environment, format, clock grain.
fn session(p: &Pass) -> String {
    let env = super::compile::environment(p.env);
    let fmt = p.command.iter().find_map(|a| a.strip_prefix("-fmt=")).map(|f| meta(&p.dir.join(format!("{f}.fmt"))));
    let program = crate::project::paths::which(&p.command[0]).map(|w| meta(&w)).unwrap_or_default();
    let format = if p.grain == "minute" { "+%F %R" } else { "+%F" };
    let clock = Command::new("date").arg(format).output().map(|o| o.stdout).unwrap_or_default();
    let clock = String::from_utf8_lossy(&clock);
    format!("{}\n{}\n{}\n{fmt:?}\n{program}\n{clock}", p.command.join(" "), p.file, env)
}

/// The record of the last snapshot of `recs` whose past reads as it did, and what a build says of it. None where there
/// are no snapshots.
fn usable(recs: &[Rec], ctl: &Path, dir: &Path) -> Option<(Option<usize>, Resumed)> {
    let pauses: Vec<usize> =
        recs.iter().enumerate().filter(|(_, r)| matches!(r, Rec::Pause(..))).map(|(i, _)| i).collect();
    // a pause holds only where every earlier one does: the reads before it are theirs too
    let (mut found, mut at, mut ended, mut changed) = (None, None, 0, None);
    for (n, &i) in pauses.iter().enumerate() {
        let Rec::Pause(k, pid, ..) = recs[i] else { continue };
        if !holds(pid, k) {
            ended += 1;
            continue;
        }
        changed = changed_before(recs, i, &ctl.join(k.to_string()), dir);
        if changed.is_some() {
            break;
        }
        (found, at, ended) = (Some(i), Some(n + 1), 0);
    }
    let later = (ended > 0).then_some(Unusable::Ended(ended)).or(changed.map(Unusable::Changed));
    (!pauses.is_empty()).then_some((found, Resumed { at, of: pauses.len(), later }))
}

/// The first file that does not read now as it did before pause `i` ([`Rec`]); `snap` is its directory.
fn changed_before(recs: &[Rec], i: usize, snap: &Path, dir: &Path) -> Option<String> {
    let said = |name: &str| crate::util::read_to_string(snap.join(name)).ok();
    // a name looked for in vain before the pause: still not there
    let there = recs[..i].iter().find_map(|r| match r {
        Rec::Missing(p) if dir.join(p).exists() => Some(p),
        _ => None,
    });
    if let Some(path) = there {
        return Some(path.clone());
    }
    // the reads still open at the pause (by their record): their prefix up to the position
    let unknown = || Some("a file being read".to_string());
    let Some(prefix) = said("prefix") else { return unknown() };
    let open: Vec<(usize, usize, &str)> = prefix
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            Some((f.next()?.parse().ok()?, f.next()?.parse().ok()?, f.next()?))
        })
        .collect();
    if open.len() != prefix.lines().count() {
        return unknown();
    }
    for &(j, n, hash) in &open {
        let (Rec::Read(path, ..) | Rec::Reopen(path, ..)) = &recs[j] else { return unknown() };
        // a file gone fails its reopen: never a prefix, also of none read yet
        let bytes = crate::util::read_whole(dir.join(path));
        if !bytes.is_ok_and(|b| b.len() >= n && digest(&b[..n]) == hash) {
            return Some(path.clone());
        }
    }
    // a resumed run's reopen read the file's text from then on: checked as a read
    let reads_alike = |j: usize, path: &String, was: &String, fd: &i32| {
        let earlier = &recs[..j];
        // reopened by a resumed run before the pause: its prefix there covers what was read here
        if recs[j + 1..i].iter().any(|e| matches!(e, Rec::Reopen(p, _, f) if p == path && f == fd)) {
            return true;
        }
        // written by the pass before it read it: the pass's own text
        if earlier.iter().any(|e| matches!(e, Rec::Wrote(w, _) if w == path)) {
            return true;
        }
        // still open at the pause: its prefix decided
        if open.iter().any(|o| o.0 == j) {
            return true;
        }
        // web2c's look for a `%&` line, the main file's read before TeX's own: its first line, in the prefix
        let probe = !earlier.iter().any(|e| matches!(e, Rec::Read(p, ..) if p == path));
        let main = |o: &&(usize, usize, &str)| o.1 > 0 && matches!(&recs[o.0], Rec::Read(p, ..) if p == path);
        if probe && open.iter().any(|o| o.0 > j && main(&o)) {
            return true;
        }
        let file = dir.join(path);
        // a later write of it logged its content as read
        let later = recs[j + 1..].iter().find_map(|e| match e {
            Rec::Hash(p, h) if p == path => Some(Some(h)),
            Rec::Wrote(p, _) if p == path => Some(None),
            _ => None,
        });
        match later.flatten() {
            Some(h) => crate::util::read_whole(&file).is_ok_and(|b| digest(&b) == *h),
            // a project file saved again with the same text: its hash at the pause decides
            None => {
                meta(&file) == *was
                    || said("hashes").is_some_and(|h| {
                        h.lines().any(|l| {
                            *l == format!("{j}\t{}", digest(&crate::util::read_whole(&file).unwrap_or_default()))
                        })
                    })
            }
        }
    };
    recs[..i].iter().enumerate().find_map(|(j, r)| match r {
        Rec::Read(path, was, fd) | Rec::Reopen(path, was, fd) if !reads_alike(j, path, was, fd) => Some(path.clone()),
        _ => None,
    })
}

/// What the build keeps of a pause: the files written so far and the open files' prefixes.
/// `memo`: content hashes of the project's files by path and metadata, kept across the pass's pauses.
fn keep_pause(recs: &[Rec], ctl: &Path, k: usize, dir: &Path, memo: &mut std::collections::HashMap<String, String>) {
    let snap = ctl.join(k.to_string());
    let _ = std::fs::remove_dir_all(&snap);
    let _ = std::fs::create_dir_all(&snap);
    // each written file by its name now: renames after its open move it
    let renamed = |j: usize, p: &str| {
        recs[j..].iter().fold(p.to_string(), |n, r| match r {
            Rec::Renamed(from, to) if *from == n => to.clone(),
            _ => n,
        })
    };
    let mut written: Vec<String> = (recs.iter().enumerate())
        .filter_map(|(j, r)| if let Rec::Wrote(p, _) = r { Some(renamed(j, p)) } else { None })
        .collect();
    written.sort_unstable();
    written.dedup();
    let mut list = String::new();
    for (n, path) in written.iter().enumerate() {
        if crate::util::copy(dir.join(path), snap.join(n.to_string())).is_ok() {
            list += &format!("{n}\t{path}\n");
        }
    }
    // the open inputs: the read that opened each descriptor last, and its prefix up to the position
    let open: Vec<(usize, i32)> = recs
        .iter()
        .rev()
        .skip(1)
        .map_while(|r| if let Rec::Open(n, fd) = r { Some((*n, *fd)) } else { None })
        .collect();
    let mut prefix = String::new();
    for (n, fd) in open {
        let opened = recs
            .iter()
            .rposition(|r| matches!(r, Rec::Read(.., f) | Rec::Reopen(.., f) | Rec::Wrote(_, f) if *f == fd));
        let Some((j, Rec::Read(path, was, _) | Rec::Reopen(path, was, _))) = opened.map(|j| (j, &recs[j])) else {
            return;
        };
        let bytes = crate::util::read_whole(dir.join(path)).unwrap_or_default();
        // changed since its open: no prefix of it is known, the snapshot never holds
        if *was != meta(&dir.join(path)) || bytes.len() < n {
            return;
        }
        prefix += &format!("{j}\t{n}\t{}\n", digest(&bytes[..n]));
    }
    let _ = crate::util::write_atomic(&snap.join("written"), list.as_bytes());
    let _ = crate::util::write_atomic(&snap.join("prefix"), prefix.as_bytes());
    // the project's inputs unchanged since read: their text, for a save of the same text
    let mut hashes = String::new();
    for (j, r) in recs.iter().enumerate() {
        let (Rec::Read(path, was, _) | Rec::Reopen(path, was, _)) = r else { continue };
        if Path::new(path).is_absolute() || meta(&dir.join(path)) != *was {
            continue;
        }
        let key = format!("{path}\t{was}");
        let hash =
            memo.entry(key).or_insert_with(|| digest(&crate::util::read_whole(dir.join(path)).unwrap_or_default()));
        hashes += &format!("{j}\t{hash}\n");
    }
    let _ = crate::util::write_atomic(&snap.join("hashes"), hashes.as_bytes());
}

/// Ends holders past `max`, or while memory and copies together pass `budget` bytes, least useful first
/// (the one saving the least CPU past the holder before it). `own`, the holder this pass resumed, stays.
fn thin(recs: &[Rec], ctl: &Path, max: usize, budget: u64, own: u32) {
    let mut live: Vec<(usize, u32, u64)> = recs
        .iter()
        .filter_map(|r| match *r {
            Rec::Pause(k, pid, _, w) if holds(pid, k) => Some((k, pid, w)),
            _ => None,
        })
        .collect();
    let pss = |pid: u32| {
        let rollup = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).unwrap_or_default();
        let kb = rollup.lines().find_map(|l| l.strip_prefix("Pss:")?.trim().strip_suffix("kB")?.trim().parse().ok());
        kb.unwrap_or(0u64) * 1024
    };
    // the copies of the written files a holder keeps take disk: they count as much as its memory
    let copies = |k: usize| {
        let files = std::fs::read_dir(ctl.join(k.to_string())).into_iter().flatten().flatten();
        files.filter_map(|f| f.metadata().ok()).map(|m| m.len()).sum::<u64>()
    };
    let cost = |live: &[(usize, u32, u64)]| live.iter().map(|h| pss(h.1) + copies(h.0)).sum::<u64>();
    while !live.is_empty() && (live.len() > max || cost(&live) > budget) {
        let gap = |i: usize| live[i].2.saturating_sub(if i == 0 { 0 } else { live[i - 1].2 });
        let Some(i) = (0..live.len()).filter(|&i| live[i].1 != own).min_by_key(|&i| gap(i)) else { return };
        let (k, pid, _) = live.remove(i);
        crate::util::process::kill(pid, "KILL");
        let _ = std::fs::remove_dir_all(ctl.join(k.to_string()));
    }
}

/// The RAM's bytes, from `/proc/meminfo`.
fn ram() -> u64 {
    let info = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let kb = info.lines().find_map(|l| l.strip_prefix("MemTotal:")?.trim().strip_suffix("kB")?.trim().parse().ok());
    kb.unwrap_or(0u64) * 1024
}

/// The preload library, built into the binary by build.rs where the target has a C compiler and is
/// Linux on x86-64; empty elsewhere, where every pass runs plainly.
#[cfg(satex_snap)]
const LIBRARY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/satex-snap.so"));
#[cfg(not(satex_snap))]
const LIBRARY: &[u8] = &[];
/// Whether this build has the preload library.
pub const BUILT: bool = cfg!(satex_snap);

/// The preload library on disk beside the keep, one per build of it.
fn library(keep: &Path) -> Option<PathBuf> {
    if LIBRARY.is_empty() {
        return None;
    }
    let lib = keep.join(format!("snap-{:016x}.so", fnv(LIBRARY)));
    // an engine runs what stands there: its bytes decide, not its name
    if !crate::util::read_whole(&lib).is_ok_and(|b| b == LIBRARY) {
        crate::util::write_atomic(&lib, LIBRARY).ok()?;
    }
    Some(lib)
}

/// Runs pass `p`, resumed from the last snapshot that holds, else whole with new snapshots. The engine's
/// terminal goes to `out`, `start` is called as it starts. None where snapshots cannot run: the caller runs the pass.
pub fn run(p: &Pass, start: &dyn Fn(), out: &(dyn Fn(&[u8]) + Sync)) -> Option<Ran> {
    use std::io::{BufRead, Write};
    if std::env::var_os("LD_PRELOAD").is_some() {
        return None;
    }
    let ctl = p.keep.join(format!("snap-{}", p.job));
    std::fs::create_dir_all(&ctl).ok()?;
    let lib = library(p.keep)?;
    let ctl = ctl.canonicalize().ok()?;
    for fifo in ["ev", "go"] {
        if !ctl.join(fifo).exists() && !Command::new("mkfifo").arg(ctl.join(fifo)).status().ok()?.success() {
            return None;
        }
    }
    let log_path = ctl.join("log");
    let recs = read_log(&log_path);
    let session = session(p);
    let job_log = p.at.join(format!("{}.log", p.job));
    let shell = crate::util::read_to_string(&job_log).is_ok_and(|l| l.contains("runsystem("));
    let same = crate::util::read_to_string(ctl.join("session")).is_ok_and(|s| s == session) && !shell;
    let (pick, said) = same.then(|| usable(&recs, &ctl, p.dir)).flatten().unzip();
    let pick = pick.flatten();
    // a resumed run of an earlier build still going writes what this pass writes
    let ours = |pid: &u32| {
        let env = std::fs::read_to_string(format!("/proc/{pid}/environ"));
        env.is_ok_and(|e| e.contains(&format!("SX_SNAP_DIR={}\0", ctl.display())))
    };
    if let Some(pid) = running(&ctl).filter(ours) {
        crate::util::process::kill(pid, "KILL");
    }
    // the holders past the one resumed end, with what the build kept of them
    let keep_to = pick.map_or(0, |i| i + 1);
    for r in &recs[keep_to..] {
        if let Rec::Pause(k, pid, ..) = r {
            if holds(*pid, *k) {
                crate::util::process::kill(*pid, "KILL");
            }
            let _ = std::fs::remove_dir_all(ctl.join(k.to_string()));
        }
    }
    let resumed = pick.and_then(|i| {
        let Rec::Pause(k, pid, end, _) = recs[i] else { return None };
        let snap = ctl.join(k.to_string());
        let list = crate::util::read_to_string(snap.join("written")).ok()?;
        let log = std::fs::OpenOptions::new().write(true).open(&log_path).ok()?;
        log.set_len(end).ok()?;
        for (n, path) in list.lines().filter_map(|l| l.split_once('\t')) {
            crate::util::copy(snap.join(n), p.dir.join(path)).ok()?;
        }
        Some((k, pid))
    });
    if resumed.is_none() {
        let _ = crate::util::write_atomic(&log_path, b"");
    }
    crate::util::write_atomic(&ctl.join("session"), session.as_bytes()).ok()?;
    let term = ctl.join("out");
    // a fresh pass starts the terminal file anew; resumed runs append to it
    let from = if resumed.is_some() { std::fs::metadata(&term).map_or(0, |m| m.len()) } else { 0 };
    let ev = std::fs::OpenOptions::new().read(true).write(true).open(ctl.join("ev")).ok()?;
    let mut events = std::io::BufReader::new(ev.try_clone().ok()?);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    // the pass runs here: `start` says so, once
    start();
    let waiter = match resumed {
        Some((k, pid)) => {
            say_to(&ctl.join(format!("cmd{k}")), "resume\n").ok()?;
            let (mut tell, stop) = (ev.try_clone().ok()?, stop.clone());
            // a holder killed while its run goes (out of memory) says nothing more: the pass ends
            std::thread::spawn(move || {
                while holds(pid, k) && !stop.load(std::sync::atomic::Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                if !stop.load(std::sync::atomic::Ordering::SeqCst) {
                    let _ = writeln!(tell, "X {k} dead");
                }
            })
        }
        None => {
            let until = crate::util::unix_now().as_secs() + 3600 * p.hours as u64;
            let term_file = crate::util::fresh_log(&term).ok()?;
            let mut engine = Command::new(&p.command[0]);
            engine.args(&p.command[1..]).arg(&*crate::util::process::operand(p.file));
            engine.current_dir(p.dir).envs(p.env.iter().copied()).env("LD_PRELOAD", &lib);
            engine.env("SX_SNAP_DIR", &ctl).env("SX_SNAP_UNTIL", until.to_string());
            engine.env("SX_SNAP_LINES", p.lines.to_string());
            engine.stdin(std::process::Stdio::null()).stdout(term_file.try_clone().ok()?).stderr(term_file);
            let mut child = engine.spawn().ok()?;
            let mut tell = ev.try_clone().ok()?;
            std::thread::spawn(move || {
                use std::os::unix::process::ExitStatusExt;
                let raw = child.wait().map_or(1 << 8, |s| s.into_raw());
                let _ = writeln!(tell, "X f {raw}");
            })
        }
    };
    let done = std::sync::atomic::AtomicBool::new(false);
    let mut memo = std::collections::HashMap::new();
    let budget = (p.memory * ram() as f64) as u64;
    let own = resumed.map_or(0, |r| r.1);
    let status = std::thread::scope(|s| {
        s.spawn(|| tail(&term, from, &done, out));
        let mut line = String::new();
        let status = loop {
            line.clear();
            if events.read_line(&mut line).map_or(true, |n| n == 0) {
                break None;
            }
            let f: Vec<&str> = line.split_whitespace().collect();
            match f[..] {
                ["P", k, _] => {
                    let recs = read_log(&log_path);
                    keep_pause(&recs, &ctl, k.parse().unwrap_or(0), p.dir, &mut memo);
                    let _ = say_to(&ctl.join("go"), "go\n");
                    thin(&recs, &ctl, p.holders, budget, own);
                }
                ["S", _, pid] => {
                    let _ = crate::util::write_atomic(&ctl.join("running"), pid.as_bytes());
                }
                // a holder gone mid-resume (`dead`): the pass is run plainly
                ["X", _, raw] => break raw.parse().ok(),
                _ => {}
            }
        };
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        status
    });
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    // a run whose holder is gone still writes: ended before the pass runs plainly
    if let Some(pid) = running(&ctl).filter(|_| status.is_none()) {
        crate::util::process::kill(pid, "KILL");
    }
    let _ = std::fs::remove_file(ctl.join("running"));
    let _ = waiter.join();
    // the run's own holder too, now its run is done
    thin(&read_log(&log_path), &ctl, p.holders, budget, 0);
    let status = std::os::unix::process::ExitStatusExt::from_raw(status?);
    // what the build kept of a snapshot may be gone: then none is resumed
    Some(Ran { status, resumed: said.filter(|s| s.at.is_some() == resumed.is_some()) })
}

/// Writes `text` to the pipe `fifo`, whose reader opens it before it asks. One gone meanwhile is an error at once: a
/// plain open waits for it for good.
fn say_to(fifo: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut pipe = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(fifo)?;
    pipe.write_all(text.as_bytes())
}

/// Feeds what the engine writes to `term` from `from` on to `out`, until `done`.
fn tail(term: &Path, from: u64, done: &std::sync::atomic::AtomicBool, out: &(dyn Fn(&[u8]) + Sync)) {
    use std::io::{Read, Seek};
    let Ok(mut f) = crate::util::open(term) else { return };
    let _ = f.seek(std::io::SeekFrom::Start(from));
    let mut chunk = [0u8; 4096];
    loop {
        let last = done.load(std::sync::atomic::Ordering::SeqCst);
        match f.read(&mut chunk) {
            Ok(n @ 1..) => out(&chunk[..n]),
            _ if last => return,
            _ => std::thread::sleep(std::time::Duration::from_millis(20)),
        }
    }
}

/// `satex --compile-snap KEEP GRAIN HOURS LINES HOLDERS MEMORY ENGINE OPTIONS... FILE`: one engine pass as latexmk (or any
/// driver) starts it, through snapshots where they fit, else plainly. Exits with the engine's code.
pub fn wrap(args: &[String]) -> i32 {
    let [keep, grain, hours, lines, holders, memory, command @ .., file] = args else { return 2 };
    let (lines, holders, memory) =
        (lines.parse().unwrap_or(0), holders.parse().unwrap_or(0), memory.parse().unwrap_or(0.0));
    let plain =
        || Command::new(&command[0]).args(&command[1..]).arg(file).status().ok().and_then(|s| s.code()).unwrap_or(1);
    let dir = std::env::current_dir().unwrap_or_default();
    let named = |opt: &str| command.iter().find_map(|a| a.strip_prefix(opt).or_else(|| a.strip_prefix(&opt[1..])));
    let stem = Path::new(file).file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string();
    let job = named("--jobname=").map_or(stem, str::to_string);
    let at = named("--output-directory=").map_or(dir.clone(), |d| dir.join(d));
    let source = crate::util::read_to_string(dir.join(file)).unwrap_or_default();
    if command.is_empty() || !fits(&source, file, lines) {
        return plain();
    }
    let pass = Pass {
        keep: Path::new(keep),
        dir: &dir,
        at: &at,
        command,
        file,
        job: &job,
        grain,
        hours: hours.parse().unwrap_or(8),
        lines,
        holders,
        memory,
        env: &[],
    };
    let out = |b: &[u8]| {
        let _ = std::io::Write::write_all(&mut std::io::stdout(), b);
    };
    match run(&pass, &|| {}, &out) {
        Some(ran) => {
            if let Some(resumed) = ran.resumed {
                eprintln!("satex: {}", resumed.said(grain));
            }
            ran.status.code().unwrap_or(1)
        }
        None => plain(),
    }
}

/// `satex`'s first argument for [`wrap`].
pub const WRAP: &str = "--compile-snap";

#[cfg(test)]
mod tests {
    use super::*;

    /// Pins a build that waited for a dead engine to open its end: `satex compile` hung for good.
    #[test]
    fn a_pipe_whose_reader_is_gone_is_an_error_at_once() {
        let dir = crate::util::TestDir::new("pipe");
        let fifo = dir.join("go");
        assert!(Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        let (tell, told) = std::sync::mpsc::channel();
        let at = fifo.clone();
        std::thread::spawn(move || tell.send(say_to(&at, "go\n").is_err()));
        assert_eq!(told.recv_timeout(std::time::Duration::from_secs(20)), Ok(true));
        // one that waits is told
        let mut reader = std::fs::OpenOptions::new().read(true).write(true).open(&fifo).unwrap();
        say_to(&fifo, "go\n").unwrap();
        let mut said = [0; 3];
        std::io::Read::read_exact(&mut reader, &mut said).unwrap();
        assert_eq!(&said, b"go\n");
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// The trace of a build that was stopped anywhere is read up to the broken record.
    #[test]
    fn no_snapshot_trace_is_too_broken() {
        const OWN: [&str; 12] = ["R\t", "U\t", "H\t", "W\t", "M\t", "N\t", "O\t", "P\t", "\t", "\n", "7", "/a"];
        for text in crate::util::broken(&OWN, 14, 10_000) {
            parse(&text);
        }
    }
}
