//! Engine snapshots (`compile.snapshots`, Linux): a preloaded library (`snap.c`) makes the engine fork frozen holders, and the
//! next pass resumes the last one whose past still holds. Sound, as a pass is a function of what it reads and looks for, its
//! command, environment and clock.
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

pub struct Pass<'a> {
    pub keep: &'a Path,
    pub dir: &'a Path,
    pub at: &'a Path,
    pub command: &'a [String],
    pub file: &'a str,
    pub job: &'a str,
    pub grain: &'a str,
    pub hours: u32,
    pub lines: usize,
    pub millis: u64,
    pub holders: usize,
    pub memory: f64,
    pub env: &'a [(&'a str, &'a str)],
}

pub struct Ran {
    pub status: ExitStatus,
    pub resumed: Option<Resumed>,
    /// whether the preamble came from a format, for a resumed run that of the run its snapshot is from
    pub formatted: bool,
}

#[derive(Clone)]
pub struct Resumed {
    at: Option<usize>,
    of: usize,
    later: Option<Unusable>,
}

#[derive(Clone)]
enum Unusable {
    Ended(usize),
    Changed(String),
}

impl Resumed {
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

pub fn fits(source: &str, file: &str, lines: usize) -> bool {
    if LIBRARY.is_empty() {
        return false;
    }
    let parts = source.contains("\\include") || source.contains("\\input");
    (parts || source.lines().count() >= lines.max(1)) && !file.starts_with(['\\', '&'])
}

fn digest(bytes: &[u8]) -> String {
    format!("{:016x}", fnv(bytes))
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(14695981039346656037, |h, &b| (h ^ b as u64).wrapping_mul(1099511628211))
}

/// What a pass sees of a file: of an `.aux` not the lines it skips ([`super::compile::unread`]).
fn seen(path: &Path) -> String {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
    digest(&super::compile::unread(ext, crate::util::read_whole(path).unwrap_or_default()))
}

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

enum Rec {
    Read(String, String, i32),
    Reopen(String, String, i32),
    Hash(String, String),
    Wrote(String, i32),
    Open(usize, i32),
    Missing(String),
    Renamed(String, String),
    Pause(usize, u32, u64, u64),
}

/// The records of `log`, which starts at byte `at` of its file, and where the last whole one ends.
fn parse(log: &str, mut at: u64) -> (Vec<Rec>, u64) {
    let mut end = at;
    let mut out = Vec::new();
    for line in log.split_inclusive('\n') {
        at += line.len() as u64;
        if !line.ends_with('\n') {
            break;
        }
        let f: Vec<&str> = line.trim_end_matches('\n').split('\t').collect();
        out.push(match f[..] {
            ["R", p, m, fd] => Rec::Read(p.into(), m.into(), fd.parse().unwrap_or(-1)),
            ["U", p, m, fd] => Rec::Reopen(p.into(), m.into(), fd.parse().unwrap_or(-1)),
            ["H", p, h] => Rec::Hash(p.into(), h.into()),
            ["W", p, fd] => Rec::Wrote(p.into(), fd.parse().unwrap_or(-1)),
            ["M", p] => Rec::Missing(p.into()),
            ["N", from, to] => Rec::Renamed(from.into(), to.into()),
            ["O", _, n, fd] => Rec::Open(n.parse().unwrap_or(usize::MAX), fd.parse().unwrap_or(-1)),
            ["P", k, pid, w] => {
                Rec::Pause(k.parse().unwrap_or(0), pid.parse().unwrap_or(0), at, w.parse().unwrap_or(0))
            }
            _ => break,
        });
        end = at;
    }
    (out, end)
}

fn read_log(path: &Path) -> Vec<Rec> {
    parse(&crate::util::read_to_string(path).unwrap_or_default(), 0).0
}

/// Appends what the log at `path` holds past byte `end`.
fn read_on(path: &Path, recs: &mut Vec<Rec>, end: &mut u64) {
    use std::io::{Read, Seek};
    let mut text = Vec::new();
    let read = crate::util::open(path)
        .and_then(|mut f| f.seek(std::io::SeekFrom::Start(*end)).and_then(|_| f.read_to_end(&mut text)));
    if read.is_ok() {
        let (more, at) = parse(&String::from_utf8_lossy(&text), *end);
        recs.extend(more);
        *end = at;
    }
}

fn running(ctl: &Path) -> Option<u32> {
    crate::util::read_to_string(ctl.join("running")).ok()?.trim().parse().ok()
}

/// Whether holder `pid` of snapshot `k` in `ctl` lives: a copied project's log names those of the project it is from. An ended one keeps its name until its parent reaps it, which the first
/// process of a container may never do.
fn holds(pid: u32, k: usize, ctl: &Path) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    let of = stat.split_once(" (").and_then(|(_, rest)| rest.rsplit_once(") "));
    of.is_some_and(|(name, state)| name == format!("satex-snap-{k}") && !state.starts_with(['Z', 'X']))
        && works_in(pid, ctl)
}

fn works_in(pid: u32, ctl: &Path) -> bool {
    let own = format!("SX_SNAP_DIR={}", ctl.display());
    std::fs::read(format!("/proc/{pid}/environ")).is_ok_and(|e| e.split(|&b| b == 0).any(|v| v == own.as_bytes()))
}

fn session(p: &Pass) -> String {
    let env = super::compile::environment(p.env);
    // The way to the preamble is no part of it: a holder is past it, whether it came from a format or not ([`origin`]).
    let way = |a: &&String| !a.starts_with("-fmt=") && *a != super::compile::PROGNAME;
    let command: Vec<&str> = p.command.iter().filter(way).map(String::as_str).collect();
    let program = crate::project::paths::which(&p.command[0]).map(|w| meta(&w)).unwrap_or_default();
    let format = if p.grain == "minute" { "+%F %R" } else { "+%F" };
    let clock = Command::new("date").arg(format).output().map(|o| o.stdout).unwrap_or_default();
    let clock = String::from_utf8_lossy(&clock);
    format!(
        "{}\n{}\n{} {} {}\n{program}\n{:016x}\n{clock}",
        command.join(" "),
        p.file,
        env,
        p.lines,
        p.millis,
        fnv(LIBRARY)
    )
}

/// Keeps what a run that begins with a format read through it: its log of reads has only the format's name.
fn begin(p: &Pass, origin: &Path) {
    for ext in ["key", "log", "fls", "of"] {
        let _ = std::fs::remove_file(origin.with_extension(ext));
    }
    let Some(fmt) = p.command.iter().find_map(|a| a.strip_prefix("-fmt=")) else { return };
    let real = p.dir.join(format!("{fmt}.fmt")).canonicalize().unwrap_or_default().display().to_string();
    let base = real.strip_suffix(".fmt").unwrap_or_default();
    // without a key the snapshots never hold
    let _ = crate::util::write_atomic(&origin.with_extension("of"), format!("{base}.key\n{fmt}.fmt").as_bytes());
    for ext in ["key", "log", "fls"] {
        let _ = crate::util::copy(format!("{base}.{ext}"), origin.with_extension(ext));
    }
}

/// The key of the format a run began with, and the name the run read it by.
fn began_with(origin: &Path) -> Option<(String, String)> {
    let of = crate::util::read_to_string(origin.with_extension("of")).ok()?;
    of.split_once('\n').map(|(key, fmt)| (key.to_string(), fmt.to_string()))
}

/// The format may be gone, as only its inputs count, but one refused since broke this run too.
fn began_soundly(origin: &Path, dir: &Path) -> bool {
    let Some((key, _)) = began_with(origin) else { return !origin.with_extension("of").exists() };
    let refused = |text: &str| text.lines().any(|l| l.starts_with(super::compile::UNUSABLE));
    crate::util::read_to_string(origin.with_extension("key")).is_ok_and(|k| {
        let inputs = k.split_once('\n').map_or("", |(_, rest)| rest);
        !refused(&k) && super::compile::changed_input(dir, inputs).is_none()
    }) && !crate::util::read_to_string(&key).is_ok_and(|k| refused(&k))
}

fn usable(recs: &[Rec], ctl: &Path, dir: &Path) -> Option<(Option<usize>, Resumed)> {
    let pauses: Vec<usize> =
        recs.iter().enumerate().filter(|(_, r)| matches!(r, Rec::Pause(..))).map(|(i, _)| i).collect();
    // a pause holds only if every earlier one does, as its past includes theirs
    let (mut found, mut at, mut ended, mut changed) = (None, None, 0, None);
    for (n, &i) in pauses.iter().enumerate() {
        let Rec::Pause(k, pid, ..) = recs[i] else { continue };
        if !holds(pid, k, ctl) {
            ended += 1;
            continue;
        }
        changed = changed_before(recs, i, &ctl.join(k.to_string()), dir);
        if changed.is_some() {
            break;
        }
        (found, at, ended) = (Some(i), Some(n + 1), 0);
    }
    let short = |f: String| Path::new(&f).strip_prefix(dir).map(|f| f.display().to_string()).unwrap_or(f.clone());
    let changed = changed.map(short);
    let later = (ended > 0).then_some(Unusable::Ended(ended)).or(changed.map(Unusable::Changed));
    (!pauses.is_empty()).then_some((found, Resumed { at, of: pauses.len(), later }))
}

fn changed_before(recs: &[Rec], i: usize, snap: &Path, dir: &Path) -> Option<String> {
    let said = |name: &str| crate::util::read_to_string(snap.join(name)).ok();
    // judged by its inputs ([`began_soundly`])
    let format = snap.parent().and_then(|ctl| began_with(&ctl.join(super::compile::ORIGIN))).map(|(_, f)| dir.join(f));
    let there = recs[..i].iter().find_map(|r| match r {
        Rec::Missing(p) if dir.join(p).exists() => Some(p),
        _ => None,
    });
    if let Some(path) = there {
        return Some(path.clone());
    }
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
        // A file that is gone fails its reopen, even if nothing of it was read yet.
        let bytes = crate::util::read_whole(dir.join(path));
        if !bytes.is_ok_and(|b| b.len() >= n && digest(&b[..n]) == hash) {
            return Some(path.clone());
        }
    }
    let reads_alike = |j: usize, path: &String, was: &String, fd: &i32| {
        let earlier = &recs[..j];
        // reopened by a resumed run before the pause: its prefix there covers what was read here
        if recs[j + 1..i].iter().any(|e| matches!(e, Rec::Reopen(p, _, f) if p == path && f == fd)) {
            return true;
        }
        // A file the pass wrote before reading it is its own text, so it cannot make the snapshot stale.
        if earlier.iter().any(|e| matches!(e, Rec::Wrote(w, _) if w == path)) {
            return true;
        }
        if open.iter().any(|o| o.0 == j) {
            return true;
        }
        // web2c reads the main file's first line for `%&` before TeX reads it
        let probe = !earlier.iter().any(|e| matches!(e, Rec::Read(p, ..) if p == path));
        let main = |o: &&(usize, usize, &str)| o.1 > 0 && matches!(&recs[o.0], Rec::Read(p, ..) if p == path);
        if probe && open.iter().any(|o| o.0 > j && main(&o)) {
            return true;
        }
        let file = dir.join(path);
        if format.as_ref() == Some(&file) {
            return true;
        }
        let later = recs[j + 1..].iter().find_map(|e| match e {
            Rec::Hash(p, h) if p == path => Some(Some(h)),
            Rec::Wrote(p, _) if p == path => Some(None),
            _ => None,
        });
        let alike = match later.flatten() {
            Some(h) => crate::util::read_whole(&file).is_ok_and(|b| digest(&b) == *h),
            None => meta(&file) == *was,
        };
        alike
            || said("hashes").is_some_and(|h| {
                h.lines().any(|l| l.split_once('\t').is_some_and(|(n, h)| n == j.to_string() && h == seen(&file)))
            })
    };
    recs[..i].iter().enumerate().find_map(|(j, r)| match r {
        Rec::Read(path, was, fd) | Rec::Reopen(path, was, fd) if !reads_alike(j, path, was, fd) => Some(path.clone()),
        _ => None,
    })
}

type Memo = std::collections::HashMap<String, String>;

/// `memo`: by path and stamp what this pass saw of a file, which it may have written since.
fn keep_pause(recs: &[Rec], ctl: &Path, k: usize, dir: &Path, at: &Path, memo: &mut Memo) {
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
        // changed since its open: no prefix of it is known, so the snapshot never holds
        if *was != meta(&dir.join(path)) || bytes.len() < n {
            return;
        }
        prefix += &format!("{j}\t{n}\t{}\n", digest(&bytes[..n]));
    }
    let _ = crate::util::write_atomic(&snap.join("written"), list.as_bytes());
    let _ = crate::util::write_atomic(&snap.join("prefix"), prefix.as_bytes());
    let mut hashes = String::new();
    for (j, r) in recs.iter().enumerate() {
        let (Rec::Read(path, was, _) | Rec::Reopen(path, was, _)) = r else { continue };
        let file = dir.join(path);
        if Path::new(path).is_absolute() && !file.starts_with(at) || path.ends_with(".fmt") {
            continue;
        }
        let key = format!("{path}\t{was}");
        if !memo.contains_key(&key) && meta(&file) == *was {
            memo.insert(key.clone(), seen(&file));
        }
        if let Some(hash) = memo.get(&key) {
            hashes += &format!("{j}\t{hash}\n");
        }
    }
    let _ = crate::util::write_atomic(&snap.join("hashes"), hashes.as_bytes());
}

/// `own`, the holder this pass resumed, stays.
fn thin(recs: &[Rec], ctl: &Path, max: usize, budget: u64, own: u32) {
    let mut live: Vec<(usize, u32, u64)> = recs
        .iter()
        .filter_map(|r| match *r {
            Rec::Pause(k, pid, _, w) if holds(pid, k, ctl) => Some((k, pid, w)),
            _ => None,
        })
        .collect();
    let pss = |pid: u32| {
        let rollup = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).unwrap_or_default();
        let kb = rollup.lines().find_map(|l| l.strip_prefix("Pss:")?.trim().strip_suffix("kB")?.trim().parse().ok());
        kb.unwrap_or(0u64) * 1024
    };
    // the copies of written files take disk, so they count like memory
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

fn ram() -> u64 {
    let info = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let kb = info.lines().find_map(|l| l.strip_prefix("MemTotal:")?.trim().strip_suffix("kB")?.trim().parse().ok());
    kb.unwrap_or(0u64) * 1024
}

#[cfg(satex_snap)]
const LIBRARY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/satex-snap.so"));
#[cfg(not(satex_snap))]
const LIBRARY: &[u8] = &[];
pub const BUILT: bool = cfg!(satex_snap);

fn library(keep: &Path) -> Option<PathBuf> {
    if LIBRARY.is_empty() {
        return None;
    }
    let lib = keep.join(format!("snap-{:016x}.so", fnv(LIBRARY)));
    // an engine runs what stands there, so its bytes decide, not its name
    if !crate::util::read_whole(&lib).is_ok_and(|b| b == LIBRARY) {
        crate::util::write_atomic(&lib, LIBRARY).ok()?;
    }
    Some(lib)
}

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
    let mut recs = read_log(&log_path);
    let session = session(p);
    let job_log = p.at.join(format!("{}.log", p.job));
    let shell = crate::util::read_to_string(&job_log).is_ok_and(|l| l.contains("runsystem("));
    let same = crate::util::read_to_string(ctl.join("session")).is_ok_and(|s| s == session) && !shell;
    let origin = ctl.join(super::compile::ORIGIN);
    let same = same && began_soundly(&origin, p.dir);
    let (pick, said) = same.then(|| usable(&recs, &ctl, p.dir)).flatten().unzip();
    let pick = pick.flatten();
    // a resumed run of an earlier build still going writes what this pass writes
    if let Some(pid) = running(&ctl).filter(|&pid| works_in(pid, &ctl)) {
        crate::util::process::kill(pid, "KILL");
    }
    let keep_to = pick.map_or(0, |i| i + 1);
    for r in &recs[keep_to..] {
        if let Rec::Pause(k, pid, ..) = r {
            if holds(*pid, *k, &ctl) {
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
        begin(p, &origin);
    }
    crate::util::write_atomic(&ctl.join("session"), session.as_bytes()).ok()?;
    let term = ctl.join("out");
    let from = if resumed.is_some() { std::fs::metadata(&term).map_or(0, |m| m.len()) } else { 0 };
    let ev = std::fs::OpenOptions::new().read(true).write(true).open(ctl.join("ev")).ok()?;
    let mut events = std::io::BufReader::new(ev.try_clone().ok()?);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    start();
    let waiter = match resumed {
        Some((k, pid)) => {
            say_to(&ctl.join(format!("cmd{k}")), "resume\n").ok()?;
            let (mut tell, stop, ctl) = (ev.try_clone().ok()?, stop.clone(), ctl.clone());
            std::thread::spawn(move || {
                while holds(pid, k, &ctl) && !stop.load(std::sync::atomic::Ordering::SeqCst) {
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
            engine.env("SX_SNAP_LINES", p.lines.to_string()).env("SX_SNAP_MS", p.millis.to_string());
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
    let mut end = match (&resumed, pick.map(|i| &recs[i])) {
        (Some(_), Some(Rec::Pause(_, _, end, _))) => *end,
        _ => 0,
    };
    let done = std::sync::atomic::AtomicBool::new(false);
    let mut memo = Memo::new();
    let hashed = resumed.and_then(|(k, _)| crate::util::read_to_string(ctl.join(k.to_string()).join("hashes")).ok());
    for (j, hash) in hashed.iter().flat_map(|h| h.lines()).filter_map(|l| l.split_once('\t')) {
        if let Some(Rec::Read(path, was, _) | Rec::Reopen(path, was, _)) =
            j.parse().ok().and_then(|j: usize| recs.get(j))
        {
            memo.insert(format!("{path}\t{was}"), hash.to_string());
        }
    }
    recs.truncate(if end == 0 { 0 } else { keep_to });
    let mut measured = std::time::Instant::now();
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
                    read_on(&log_path, &mut recs, &mut end);
                    keep_pause(&recs, &ctl, k.parse().unwrap_or(0), p.dir, p.at, &mut memo);
                    let _ = say_to(&ctl.join("go"), "go\n");
                    // their memory takes as long to add up as a page to typeset: once a second, and at the end
                    let few = recs.iter().filter(|r| matches!(r, Rec::Pause(..))).count() <= p.holders;
                    if !few || measured.elapsed().as_secs() >= 1 {
                        thin(&recs, &ctl, p.holders, budget, own);
                        measured = std::time::Instant::now();
                    }
                }
                ["S", _, pid] => {
                    let _ = crate::util::write_atomic(&ctl.join("running"), pid.as_bytes());
                }
                // a holder gone mid-resume: the pass is run plainly
                ["X", _, raw] => break raw.parse().ok(),
                _ => {}
            }
        };
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        status
    });
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    // A run whose holder is gone still writes, so it is killed before the pass runs plainly.
    if let Some(pid) = running(&ctl).filter(|_| status.is_none()) {
        crate::util::process::kill(pid, "KILL");
    }
    let _ = std::fs::remove_file(ctl.join("running"));
    // left by a pass that was killed (`apart` in snap.c)
    let _ = std::fs::remove_file(p.at.join(format!("{}.pdf.part", p.job)));
    let _ = waiter.join();
    thin(&read_log(&log_path), &ctl, p.holders, budget, 0);
    let status = std::os::unix::process::ExitStatusExt::from_raw(status?);
    let formatted = origin.with_extension("of").is_file();
    Some(Ran { status, resumed: said.filter(|s| s.at.is_some() == resumed.is_some()), formatted })
}

/// The reader may be gone, and a plain open would then wait for good.
fn say_to(fifo: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut pipe = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(fifo)?;
    pipe.write_all(text.as_bytes())
}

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

pub fn wrap(args: &[String]) -> i32 {
    let [keep, grain, hours, lines, millis, holders, memory, command @ .., file] = args else { return 2 };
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
        millis: millis.parse().unwrap_or(0),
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

pub const WRAP: &str = "--compile-snap";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pipe_whose_reader_is_gone_is_an_error_at_once() {
        let dir = crate::util::TestDir::new("pipe");
        let fifo = dir.join("go");
        assert!(Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        let (tell, told) = std::sync::mpsc::channel();
        let at = fifo.clone();
        std::thread::spawn(move || tell.send(say_to(&at, "go\n").is_err()));
        assert_eq!(told.recv_timeout(std::time::Duration::from_secs(20)), Ok(true));
        let mut reader = std::fs::OpenOptions::new().read(true).write(true).open(&fifo).unwrap();
        say_to(&fifo, "go\n").unwrap();
        let mut said = [0; 3];
        std::io::Read::read_exact(&mut reader, &mut said).unwrap();
        assert_eq!(&said, b"go\n");
    }

    /// Pins a holder that ended counting as held under an init that reaps nothing, as in a CI container.
    #[test]
    fn a_holder_that_ended_holds_nothing_before_it_is_reaped() {
        let dir = crate::util::TestDir::new("zombie");
        // the kernel names a process after its program
        let holder = dir.join("satex-snap-3");
        std::os::unix::fs::symlink(crate::project::paths::which("true").unwrap(), &holder).unwrap();
        let mut child = Command::new(&holder).env("SX_SNAP_DIR", dir.join("")).spawn().unwrap();
        let stat = format!("/proc/{}/stat", child.id());
        while !std::fs::read_to_string(&stat).unwrap().contains(") Z ") {
            std::thread::yield_now();
        }
        assert!(!holds(child.id(), 3, &dir.join("")));
        child.wait().unwrap();
    }

    /// Pins a pause that ended because the writer of the pause before closed late: the build then kept the files and
    /// positions of a later moment.
    #[test]
    #[cfg(satex_snap)]
    fn a_pause_waits_for_its_own_go() {
        use std::io::{BufRead, Write};
        use std::os::unix::fs::OpenOptionsExt;
        if crate::project::paths::which("pdftex").is_err() {
            return;
        }
        let dir = crate::util::TestDir::new("pause");
        // each `\openout` of an `.aux` is a pause
        let text = "\\immediate\\openout1=one.aux \\immediate\\openout2=two.aux \\end\n";
        std::fs::write(dir.join("job.tex"), text).unwrap();
        for fifo in ["ev", "go"] {
            assert!(Command::new("mkfifo").arg(dir.join(fifo)).status().unwrap().success());
        }
        let ev = std::fs::OpenOptions::new().read(true).write(true).open(dir.join("ev")).unwrap();
        let (tell, events) = std::sync::mpsc::channel();
        std::thread::spawn(move || std::io::BufReader::new(ev).lines().try_for_each(|l| tell.send(l.unwrap())));
        let mut engine = Command::new("pdftex")
            .args(["-ini", "-interaction=batchmode", "job.tex"])
            .current_dir(dir.join(""))
            .env("LD_PRELOAD", library(&dir.join("")).unwrap())
            .env("SX_SNAP_DIR", dir.join(""))
            .env("SX_SNAP_UNTIL", (crate::util::unix_now().as_secs() + 60).to_string())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let pause = || {
            let said: String = events.recv_timeout(std::time::Duration::from_secs(60)).expect("a pause");
            said.rsplit_once(' ').unwrap().1.parse::<u32>().unwrap()
        };
        let first = pause();
        let go = dir.join("go");
        let mut late = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(&go).unwrap();
        late.write_all(b"go\n").unwrap();
        let second = pause();
        drop(late);
        // an engine that goes on ends within milliseconds
        std::thread::sleep(std::time::Duration::from_secs(1));
        let waits = engine.try_wait().unwrap().is_none();
        if waits {
            say_to(&go, "go\n").unwrap();
        }
        engine.wait().unwrap();
        for holder in [first, second] {
            crate::util::process::kill(holder, "KILL");
        }
        assert!(waits, "the second pause ended without its go");
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    #[test]
    fn no_snapshot_trace_is_too_broken() {
        const OWN: [&str; 12] = ["R\t", "U\t", "H\t", "W\t", "M\t", "N\t", "O\t", "P\t", "\t", "\n", "7", "/a"];
        for text in crate::util::broken(&OWN, 14, 10_000) {
            parse(&text, 0);
        }
    }
}
