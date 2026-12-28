//! What `satex compile` shows while it builds. Off a terminal: `satex: label: text` lines, which scripts read. On one: the
//! full screen (`cli/screen.rs`) or, with `--no-tui`, progress lines. All read one [`View`].
pub use crate::queries::records::file_url;
use crate::util::lock;
use crate::util::progress::{NOT_DONE, SIZE};
use crate::util::style::{self, CLEAR_LINE, STRONG};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

/// Counts what a pass's engine printed: files opened (`(./file.tex`), pages shipped (`[12`) and bytes. TeX flushes at files
/// and pages (tex.web § 537, § 638), so a pipe shows them as they happen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meter {
    pub bytes: u64,
    pub files: u32,
    pub pages: u32,
    pub page: Option<i64>,
    open: Vec<String>,
    tail: String,
}

fn file_like(name: &str) -> bool {
    name.contains('.') && (name.starts_with('.') || name.starts_with('/') || name.contains('/'))
}

fn word(text: &str) -> &str {
    let end = text.find(|c: char| c.is_whitespace() || "()[]{}<>".contains(c)).unwrap_or(text.len());
    &text[..end]
}

impl Meter {
    pub fn feed(&mut self, bytes: &[u8]) {
        self.bytes += bytes.len() as u64;
        self.tail.push_str(&String::from_utf8_lossy(bytes));
        let open = self.tail.rfind(['(', '[']).filter(|&i| word(&self.tail[i + 1..]).len() == self.tail.len() - i - 1);
        let done: String = self.tail.drain(..open.unwrap_or(self.tail.len())).collect();
        let mut rest = done.as_str();
        while let Some(i) = rest.find(['(', ')', '[']) {
            let name = word(&rest[i + 1..]);
            match rest.as_bytes()[i] {
                b')' => drop(self.open.pop()),
                b'(' if file_like(name) => {
                    self.files += 1;
                    self.open.push(name.rsplit('/').next().unwrap_or(name).to_string());
                }
                b'(' => self.open.push(String::new()),
                _ => {
                    if let Ok(n) = name.parse() {
                        self.pages += 1;
                        self.page = Some(n);
                    }
                }
            }
            rest = &rest[i + 1..];
        }
    }

    pub fn file(&self) -> String {
        let tail = self.tail.strip_prefix('(').filter(|n| file_like(n));
        let named = tail.map(|n| n.rsplit('/').next().unwrap_or(n));
        named.or_else(|| self.open.iter().rev().find(|n| !n.is_empty()).map(String::as_str)).unwrap_or("").to_string()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub pages: u32,
    pub files: u32,
    pub bytes: u64,
    pub millis: u64,
    pub format: bool,
}

impl Stats {
    pub fn load(path: &std::path::Path) -> Vec<Stats> {
        let text = crate::util::read_to_string(path).unwrap_or_default();
        let line = |l: &str| {
            let n: Vec<u64> = l.split(' ').filter_map(|w| w.parse().ok()).collect();
            let [pages, files, bytes, millis, format] = n[..] else { return None };
            Some(Stats { pages: pages as u32, files: files as u32, bytes, millis, format: format == 1 })
        };
        text.lines().filter_map(line).collect()
    }

    pub fn store(path: &std::path::Path, all: &[Stats]) {
        let line = |s: &Stats| format!("{} {} {} {} {}\n", s.pages, s.files, s.bytes, s.millis, u8::from(s.format));
        let _ = crate::util::write_atomic(path, all.iter().map(line).collect::<String>().as_bytes());
    }

    pub fn like(all: &[Stats], n: usize, format: bool) -> Option<Stats> {
        let at = n.saturating_sub(1);
        let same = all.iter().enumerate().filter(|(_, s)| s.format == format).min_by_key(|(i, _)| i.abs_diff(at));
        same.map(|(_, s)| s).or(all.get(at)).or(all.last()).copied()
    }

    /// Never 1: a pass beyond the last build's is unknown.
    pub fn overall(prev: &[Stats], pass: u32, f: Option<f64>) -> Option<f64> {
        let w = |s: &Stats| s.millis.max(1) as f64;
        let k = pass.checked_sub(1)? as usize;
        let total: f64 = prev.iter().map(w).sum();
        let done: f64 = prev.iter().take(k).map(w).sum();
        let this = prev.get(k).map_or(0.0, |s| w(s) * f.unwrap_or(0.0));
        (!prev.is_empty()).then(|| ((done + this) / total).min(NOT_DONE))
    }

    pub fn fraction(last: Option<&Stats>, now: &Meter) -> Option<f64> {
        let last = last?;
        let share = |a: u64, b: u64| (b > 0).then(|| a as f64 / b as f64);
        let shares = [
            share(now.pages.into(), last.pages.into()),
            share(now.files.into(), last.files.into()),
            share(now.bytes, last.bytes),
        ];
        let shares: Vec<f64> = shares.into_iter().flatten().collect();
        (!shares.is_empty()).then(|| (shares.iter().sum::<f64>() / shares.len() as f64).min(NOT_DONE))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Pass {
    pub n: u32,
    pub secs: f64,
    pub how: String,
    pub why: String,
    pub stats: Stats,
}

#[derive(Clone, Debug, Default)]
pub struct Now {
    pub pass: u32,
    pub secs: f64,
    pub last_secs: Option<f64>,
    pub fraction: Option<f64>,
    pub page: Option<i64>,
    pub file: String,
    pub meter: Stats,
    pub last: Option<Stats>,
    pub of: Option<u32>,
    pub overall: Option<f64>,
    pub eta: Option<f64>,
    pub stall: Option<(f64, String)>,
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub doc: String,
    pub engine: String,
    pub system: String,
    pub format: String,
    pub warm: String,
    pub memoize: String,
    pub plan: String,
    pub passes: Vec<Pass>,
    pub now: Option<Now>,
    pub tools: Vec<String>,
    pub findings: Vec<(String, usize, usize)>,
    pub delta: String,
    pub watch: String,
    pub history: Vec<[String; 4]>,
    pub log: Vec<String>,
    pub output: Vec<String>,
    pub messages: Vec<String>,
    pub files: Vec<(String, u32, u64)>,
    pub tick: usize,
}

#[derive(Default)]
struct Live {
    view: View,
    started: Option<Instant>,
    build: Option<Instant>,
    meter: Meter,
    last: Option<Stats>,
    /// a bar never moves back within a pass
    peak: f64,
    drawn: bool,
    line: String,
    reasons: Vec<String>,
    reading: bool,
    tool: Option<(String, Instant, String)>,
    ran_for: String,
    stats: Vec<Stats>,
    prev: Vec<Stats>,
    heard: Option<Instant>,
}

static LIVE: LazyLock<Mutex<Live>> = LazyLock::new(Mutex::default);

fn live() -> std::sync::MutexGuard<'static, Live> {
    lock(&LIVE)
}

pub(super) static SCREEN: AtomicBool = AtomicBool::new(false);
pub static REBUILD: AtomicBool = AtomicBool::new(false);
pub static QUIT: AtomicBool = AtomicBool::new(false);
const LOG: usize = 200;
pub static ECHO: AtomicBool = AtomicBool::new(false);
pub static ENGINE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Raw mode keeps Ctrl-C from the terminal's group, and latexmk's engine runs below latexmk.
pub fn stop_engine() {
    stop_tree(ENGINE.swap(0, Ordering::SeqCst));
}

fn pids() -> impl Iterator<Item = u32> {
    let entries = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    entries.filter_map(|e| e.file_name().to_str()?.parse().ok())
}

fn parent_of(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(not(windows))]
fn processes() -> Vec<(u32, u32)> {
    let listed: Vec<(u32, u32)> = pids().filter_map(|pid| Some((pid, parent_of(pid)?))).collect();
    if listed.is_empty() { ps_processes() } else { listed }
}

#[cfg(not(windows))]
fn ps_processes() -> Vec<(u32, u32)> {
    let out = std::process::Command::new("ps").args(["-A", "-o", "pid=", "-o", "ppid="]).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let row = |l: &str| {
        let mut words = l.split_whitespace().map(|w| w.parse().ok());
        Some((words.next()??, words.next()??))
    };
    text.lines().filter_map(row).collect()
}

/// A process that ignores the interrupt, as a script's background jobs do, is told to end.
fn stop_tree(root: u32) {
    if root == 0 {
        return;
    }
    // no kill(1) and no signals on Windows
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill").args(["/T", "/F", "/PID", &root.to_string()]).output();
    }
    #[cfg(not(windows))]
    interrupt_tree(root);
}

#[cfg(not(windows))]
fn interrupt_tree(root: u32) {
    let parents = processes();
    let mut tree = vec![root];
    let mut i = 0;
    while let Some(&p) = tree.get(i) {
        tree.extend(parents.iter().filter(|(_, pp)| *pp == p).map(|(c, _)| *c));
        i += 1;
    }
    for pid in tree.iter().rev() {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok();
        let ignored = status.as_deref().and_then(|s| s.lines().find_map(|l| l.strip_prefix("SigIgn:")));
        let ignored = ignored.and_then(|mask| u64::from_str_radix(mask.trim(), 16).ok());
        // SIGINT is signal 2, the mask's second bit. Where the mask is unknown, TERM is the surer one.
        let signal = if ignored.is_some_and(|mask| mask >> 1 & 1 == 0) { "INT" } else { "TERM" };
        crate::util::process::kill(pid, signal);
    }
}
const OUTPUT: usize = 2000;

fn stderr_tty() -> bool {
    crate::util::progress::terminal(std::io::stderr())
}

pub struct Board {
    pub tty: bool,
}

impl Default for Board {
    fn default() -> Self {
        Self::new()
    }
}

impl Board {
    pub fn new() -> Self {
        Board { tty: stderr_tty() || SCREEN.load(Ordering::SeqCst) }
    }
    pub fn say(&self, label: &str, text: &str) {
        let text = &crate::util::one_line(text);
        let mut live = live();
        let line = format!("{label:>9} {text}");
        if label == "tools" {
            live.view.tools.push(text.to_string());
        }
        if label != "watch" {
            live.view.log.push(line);
        }
        let over = live.view.log.len().saturating_sub(LOG);
        live.view.log.drain(..over);
        if SCREEN.load(Ordering::SeqCst) {
            return;
        }
        clear_drawn(&mut live);
        match self.tty {
            true => anstream::eprintln!("{STRONG}{label:>9}{STRONG:#} {}", linkify(text, links())),
            false => eprintln!("{}", plain_line(label, text)),
        }
    }
    pub fn fresh(&self, label: &str, text: &str) {
        static SAID: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
        let mut said = lock(&SAID);
        if !self.tty || !said.iter().any(|(l, t)| l == label && t == text) {
            said.retain(|(l, _)| l != label);
            said.push((label.into(), text.into()));
            self.say(label, text);
        }
    }
    pub fn tell(&self, label: &str, text: &str) {
        match self.tty {
            true => self.say(label, text),
            false => {
                let text = crate::util::one_line(text);
                live().view.log.push(format!("{label:>9} {text}"));
                eprintln!("satex: {text}");
            }
        }
    }
    pub fn note(&self, text: &str) {
        let text = &crate::util::one_line(text);
        match SCREEN.load(Ordering::SeqCst) {
            true => live().view.log.push(text.to_string()),
            false => self.say_raw(text),
        }
    }
    fn say_raw(&self, text: &str) {
        let mut live = live();
        clear_drawn(&mut live);
        eprintln!("{text}");
    }
}

fn clear_drawn(live: &mut Live) {
    if std::mem::take(&mut live.drawn) {
        eprint!("{CLEAR_LINE}");
    }
}

pub fn plain_line(label: &str, text: &str) -> String {
    format!("satex: {label}: {text}")
}

#[cfg(not(target_os = "emscripten"))]
fn links() -> bool {
    super::screen::caps().links
}
#[cfg(target_os = "emscripten")]
fn links() -> bool {
    false
}

pub fn linkify(text: &str, on: bool) -> String {
    if !on {
        return text.to_string();
    }
    let word = |w: &str| {
        let core = w.trim_end_matches([',', ';', ')', ':']);
        let path = super::split_file(core).0.unwrap_or(core);
        let real = path.contains('.') && std::path::Path::new(path).is_file();
        real.then(|| style::link(&file_url(path), core) + &w[core.len()..])
    };
    text.split_inclusive(' ')
        .map(|w| {
            let bare = w.trim_end_matches(' ');
            word(bare).map_or(w.to_string(), |l| format!("{l}{}", &w[bare.len()..]))
        })
        .collect()
}

pub fn set(change: impl FnOnce(&mut View)) {
    change(&mut live().view);
}

pub fn build_started() {
    let mut live = live();
    live.build = Some(Instant::now());
    live.view.passes.clear();
    live.view.tools.clear();
    live.view.files.retain(|f| f.1 > 0);
    if !live.stats.is_empty() {
        live.prev = std::mem::take(&mut live.stats);
    }
}

pub fn last_stats(all: Vec<Stats>) {
    let mut live = live();
    if live.prev.is_empty() {
        live.prev = all;
    }
}

pub fn previous(all: Vec<Stats>) {
    live().prev = all;
}

pub fn stats() -> Vec<Stats> {
    live().stats.clone()
}

fn latexmk_line(live: &mut Live, line: &str) -> Option<(String, String)> {
    let t = line.trim();
    if live.reading {
        match t {
            "" => live.reading = false,
            _ if line.starts_with(' ') => live.reasons.push(t.trim_matches('\'').to_string()),
            _ => live.reading = false,
        }
    }
    if t.starts_with("Changed files") || t.starts_with("Non-existent destination") {
        live.reading = true;
    } else if let Some(why) = t.strip_prefix("Reason or flag: ") {
        live.reasons.push(why.trim_matches('\'').to_lowercase());
    } else if let Some(rest) = t.strip_prefix("Run number ") {
        let rule = rest.split_once(" of rule '")?.1.strip_suffix('\'')?.to_string();
        let mut why = std::mem::take(&mut live.reasons);
        why.dedup();
        let why = match why.len() {
            0 => String::new(),
            1..=3 => why.join(", "),
            n => format!("{}, … ({n} files)", why[..2].join(", ")),
        };
        return Some((rule, why));
    }
    None
}

fn reason(why: &str) -> String {
    if why.is_empty() { String::new() } else { format!(", for {why}") }
}

pub fn close_step() {
    let running = live().view.now.is_some();
    if running {
        let stats = pass_ended(false);
        let (n, why) = {
            let mut live = live();
            live.stats.push(stats);
            (live.stats.len(), std::mem::take(&mut live.ran_for))
        };
        if Board::new().tty {
            Board::new().say(&format!("pass {n}"), &format!("{:.2} s{}", stats.millis as f64 / 1000.0, reason(&why)));
        }
    }
    let tool = live().tool.take();
    if let Some((row, at, why)) = tool {
        let text = format!("{row}  {:.2} s{}", at.elapsed().as_secs_f64(), reason(&why));
        match Board::new().tty {
            true => Board::new().say("tools", &text),
            false => live().view.tools.push(text),
        }
    }
}

fn apply((rule, why): (String, String)) {
    close_step();
    let engine = rule.ends_with("latex") || rule == "tex";
    if engine {
        let (n, last) = {
            let mut live = live();
            if let Some(p) = live.view.passes.last_mut() {
                p.why = why.clone();
            }
            live.ran_for = why;
            let n = live.view.passes.len() + 1;
            (n, Stats::like(&live.prev, n, false))
        };
        pass_started(n as u32, last);
    } else {
        live().tool = Some((rule, Instant::now(), why));
    }
}

pub fn wrote(name: &str, bytes: u64) {
    let mut live = live();
    if !live.view.files.iter().any(|f| f.0 == name) {
        live.view.files.push((name.to_string(), 0, bytes));
    }
}

pub fn build_ended(result: &str) {
    close_step();
    let mut live = live();
    let secs = live.build.take().map_or(0.0, |b| b.elapsed().as_secs_f64());
    let at = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    let at = format!("{:02}:{:02}:{:02}", at.hour(), at.minute(), at.second());
    let passes = match live.view.passes.len() {
        0 => "-".to_string(),
        1 => "1 pass".to_string(),
        n => format!("{n} passes"),
    };
    live.view.history.insert(0, [at, passes, format!("{secs:.2} s"), result.to_string()]);
    live.view.history.truncate(50);
}

pub fn pass_started(n: u32, last: Option<Stats>) {
    {
        let mut l = live();
        (l.started, l.meter, l.last, l.peak) = (Some(Instant::now()), Meter::default(), last, 0.0);
        l.view.now = Some(Now { pass: n, last_secs: last.map(|l| l.millis as f64 / 1000.0), ..Now::default() });
    }
    if !SCREEN.load(Ordering::SeqCst) && stderr_tty() {
        std::thread::spawn(move || {
            while live().view.now.as_ref().is_some_and(|p| p.pass == n) {
                draw_line();
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });
    }
}

pub fn feed(bytes: &[u8]) {
    let mut steps = Vec::new();
    let text = crate::util::tool_text(&String::from_utf8_lossy(bytes));
    {
        let mut live = live();
        live.heard = Some(Instant::now());
        if live.view.now.is_some() {
            live.meter.feed(text.as_bytes());
        }
        live.line.push_str(&text);
        while let Some(i) = live.line.find('\n') {
            let line: String = live.line.drain(..=i).collect();
            let line = line.trim_end().to_string();
            steps.extend(latexmk_line(&mut live, &line));
            if let Some(file) = output_written(&line) {
                live.view.files.retain(|f| f.0 != file.0);
                live.view.files.push(file);
            }
            live.view.output.push(line);
        }
        let over = live.view.output.len().saturating_sub(OUTPUT);
        live.view.output.drain(..over);
    }
    steps.into_iter().for_each(apply);
}

pub fn last_output(n: usize) -> Vec<String> {
    let live = live();
    let said: Vec<&String> = live.view.output.iter().filter(|l| !l.trim().is_empty()).collect();
    said[said.len().saturating_sub(n)..].iter().map(|l| l.to_string()).collect()
}

fn output_written(line: &str) -> Option<(String, u32, u64)> {
    let (name, rest) = line.strip_prefix("Output written on ")?.rsplit_once(" (")?;
    let mut n = rest.split(|c: char| !c.is_ascii_digit()).filter_map(|w| w.parse::<u64>().ok());
    Some((name.to_string(), n.next()? as u32, n.next().unwrap_or(0)))
}

pub fn pages_of(name: &str) -> Option<u32> {
    let live = live();
    let same = |f: &str| std::path::Path::new(f).file_name().is_some_and(|n| n == name);
    live.view.files.iter().find(|f| same(&f.0) && f.1 > 0).map(|f| f.1)
}

pub fn pass_ended(format: bool) -> Stats {
    let mut live = live();
    let millis = live.started.take().map_or(0, |s| s.elapsed().as_millis() as u64);
    let n = live.view.now.take().map_or(0, |p| p.pass);
    let m = &live.meter;
    let stats = Stats { pages: m.pages, files: m.files, bytes: m.bytes, millis, format };
    live.view.passes.push(Pass { n, secs: millis as f64 / 1000.0, stats, ..Pass::default() });
    stats
}

pub fn snapshot() -> View {
    let mut live = live();
    live.view.tick += 1;
    let (started, meter, last, peak, prev, heard) =
        (live.started, live.meter.clone(), live.last, live.peak, live.prev.clone(), live.heard);
    let mut shown = peak;
    if let Some(now) = live.view.now.as_mut() {
        now.secs = started.map_or(0.0, |s| s.elapsed().as_secs_f64());
        let f = Stats::fraction(last.as_ref(), &meter).map(|f| f.max(peak));
        (now.fraction, shown) = (f, f.unwrap_or(peak));
        now.eta = f.filter(|&f| f > 0.02 && now.secs > 0.2).map(|f| now.secs * (1.0 - f) / f);
        let since = |i: Option<Instant>| i.map_or(f64::MAX, |h| h.elapsed().as_secs_f64());
        let quiet = since(heard).min(since(started)).min(now.secs);
        now.stall = (quiet >= STALL).then(|| (quiet, waiting_on()));
        if now.stall.is_some() {
            now.eta = None;
        }
        now.of = (!prev.is_empty() && (prev.len() as u32) > now.pass).then_some(prev.len() as u32);
        now.overall = Stats::overall(&prev, now.pass, f);
        (now.page, now.file) = (meter.page, meter.file());
        now.meter = Stats { pages: meter.pages, files: meter.files, bytes: meter.bytes, millis: 0, format: false };
        now.last = last;
    }
    live.peak = shown;
    live.view.clone()
}

const STALL: f64 = 3.0;

fn waiting_on() -> String {
    waiting_under(ENGINE.load(Ordering::SeqCst))
}

fn waiting_under(root: u32) -> String {
    if root == 0 {
        return String::new();
    }
    let pids: Vec<u32> = pids().collect();
    let below = |pid: u32| {
        let mut at = pid;
        while let Some(p) = parent_of(at).filter(|&p| p > 1) {
            if p == root {
                return true;
            }
            at = p;
        }
        false
    };
    let argv = |pid: u32| -> Vec<String> {
        let raw = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
        raw.split(|&b| b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect()
    };
    let name = |a: &[String]| a.first().map(|c| c.rsplit('/').next().unwrap_or(c).to_string()).unwrap_or_default();
    let engines = ["pdflatex", "pdftex", "lualatex", "luatex", "xelatex", "xetex", "latexmk", "perl", "sh", "satex"];
    let mut found: Vec<(u32, Vec<String>)> =
        pids.into_iter().filter(|&p| p == root || below(p)).map(|p| (p, argv(p))).collect();
    found.sort_by_key(|f| f.0);
    // flock waits only while its command has not started: none of its children is an engine yet
    if let Some((pid, a)) = found.iter().find(|(_, a)| name(a) == "flock") {
        let started = found.iter().any(|(p, _)| parent_of(*p) == Some(*pid));
        if !started {
            return format!("waiting for the lock {}", a.get(1).cloned().unwrap_or_default());
        }
    }
    match found.iter().rev().find(|(_, a)| !engines.contains(&name(a).as_str()) && name(a) != "flock") {
        Some((_, a)) => {
            let text = a.iter().map(|w| w.rsplit('/').next().unwrap_or(w)).collect::<Vec<_>>().join(" ");
            format!("running {}", cut(&text, 48))
        }
        None => String::new(),
    }
}

pub fn bar(fraction: Option<f64>, width: usize, tick: usize) -> String {
    let inner = width.saturating_sub(2).max(1);
    let cells: String = match fraction {
        Some(f) => {
            let full = ((f.clamp(0.0, 1.0) * inner as f64).round() as usize).min(inner);
            "#".repeat(full) + &"-".repeat(inner - full)
        }
        None => {
            let span = inner.saturating_sub(3).max(1);
            let at = tick % (2 * span);
            let at = if at < span { at } else { 2 * span - at };
            (0..inner).map(|i| if (at..at + 3).contains(&i) { '=' } else { ' ' }).collect()
        }
    };
    format!("[{cells}]")
}

pub fn timing(now: &Now) -> String {
    if let Some((quiet, on)) = &now.stall {
        let on = if on.is_empty() { "no output".to_string() } else { on.clone() };
        return format!("{:.0} s, {on} ({quiet:.0} s)", now.secs);
    }
    match (now.eta, now.last_secs) {
        (Some(e), _) => format!("{:.1} s, eta {e:.1} s", now.secs),
        (None, Some(l)) => format!("{:.1}/{l:.1} s", now.secs),
        (None, None) => format!("{:.1} s", now.secs),
    }
}

pub fn pass_of(now: &Now) -> String {
    now.of.map_or(format!("pass {}", now.pass), |n| format!("pass {}/{n}", now.pass))
}

pub fn progress_line(now: &Now, width: usize, tick: usize) -> String {
    let share = now.fraction.map_or("  ?%".to_string(), |f| format!("{:>3}%", (f * 100.0) as u32));
    let all = now.overall.map_or(String::new(), |o| format!(" ({}% of all)", (o * 100.0) as u32));
    let counts = match now.fraction {
        None => format!(
            " {} {}",
            crate::util::plural(now.meter.files as usize, "file"),
            crate::util::plural(now.meter.pages as usize, "page")
        ),
        Some(_) => String::new(),
    };
    let page = now.page.map(|p| format!(" p.{p}")).unwrap_or_default();
    let head = format!("{} ", pass_of(now));
    let text = format!(" {share}{all}{counts}{page} {} {}", timing(now), now.file);
    let room = width.saturating_sub(head.chars().count() + text.chars().count()).clamp(8, 32);
    cut(&format!("{head}{}{text}", bar(now.fraction, room, tick)), width)
}

fn cut(text: &str, width: usize) -> String {
    text.chars().take(width).collect()
}

fn draw_line() {
    let view = snapshot();
    let Some(now) = &view.now else { return };
    let width = terminal_size::terminal_size_of(std::io::stderr()).map_or(SIZE.0, |(w, _)| usize::from(w.0));
    let line = progress_line(now, width.saturating_sub(10), view.tick);
    let mut live = live();
    if live.view.now.is_some() && !(ECHO.load(Ordering::SeqCst) && !live.line.is_empty()) {
        eprint!("{CLEAR_LINE}{:>9} {}", "", line);
        let _ = std::io::stderr().flush();
        live.drawn = true;
    }
}

pub fn echo(held: &mut Vec<u8>, bytes: &[u8]) {
    held.extend_from_slice(bytes);
    let from_end = |i: &usize| held[held.len() - i];
    let long = |lead: u8| if lead >= 0xF0 { 4 } else { 3 - usize::from(lead < 0xE0) };
    let lead = (1..=held.len().min(3)).find(|i| from_end(i) >= 0xC0).filter(|i| *i < long(from_end(i)));
    let whole: Vec<u8> = held.drain(..held.len() - lead.unwrap_or(0)).collect();
    let mut live = live();
    clear_drawn(&mut live);
    let _ = std::io::stderr().write_all(crate::util::tool_text(&String::from_utf8_lossy(&whole)).as_bytes());
}

pub fn aside(text: &str) {
    for line in anstream::adapter::strip_str(text).to_string().lines() {
        Board::new().say("analysis", line.trim().trim_start_matches("satex: "));
    }
}

#[cfg(not(target_os = "emscripten"))]
pub use super::screen::{Screen, holds_signals, restore, wanted};
#[cfg(target_os = "emscripten")]
pub struct Screen;
#[cfg(target_os = "emscripten")]
impl Screen {
    pub fn open(_explicit: bool) -> Option<Screen> {
        None
    }
}
#[cfg(target_os = "emscripten")]
pub fn restore() {}
#[cfg(target_os = "emscripten")]
pub fn holds_signals() -> bool {
    false
}
#[cfg(target_os = "emscripten")]
pub fn wanted() -> bool {
    false
}

pub fn screen() -> bool {
    SCREEN.load(Ordering::SeqCst)
}

pub fn busy() -> bool {
    let live = live();
    live.view.now.is_some() || live.build.is_some()
}

pub fn replay() {
    let lines = live().view.log.clone();
    lines.iter().for_each(|l| eprintln!("{l}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_meter_follows_files_and_pages_across_chunks() {
        let mut m = Meter::default();
        let parts = ["This is pdfTeX\n(./doc.tex (/usr/share/article.cls) (./ch", "ap1.tex [1] [2", "] (hyperref) x"];
        m.feed(parts[0].as_bytes());
        assert_eq!(m.file(), "ch", "a name coming in parts is shown as far as it came");
        m.feed(parts[1].as_bytes());
        assert_eq!((m.files, m.pages, m.page, m.file().as_str()), (3, 1, Some(1), "chap1.tex"));
        m.feed(parts[2].as_bytes());
        assert_eq!((m.files, m.pages, m.page, m.file().as_str()), (3, 2, Some(2), "chap1.tex"));
        m.feed(b")\n");
        assert_eq!(m.file(), "doc.tex", "the chapter closed, the main file reads on");
    }

    #[test]
    fn a_pass_is_estimated_from_the_last_builds_like_pass() {
        let last = Stats { pages: 10, files: 4, bytes: 1000, millis: 2000, format: true };
        let half = Meter { pages: 5, files: 2, bytes: 500, ..Meter::default() };
        assert_eq!(Stats::fraction(Some(&last), &half), Some(0.5));
        let past = Meter { pages: 20, files: 8, bytes: 2000, ..Meter::default() };
        assert!(Stats::fraction(Some(&last), &past).is_some_and(|f| f < 1.0));
        assert_eq!(Stats::fraction(None, &half), None);
        let full = Stats { format: false, files: 120, ..last };
        let all = [full, last];
        assert_eq!(Stats::like(&all, 1, true), Some(last), "pass 1 on the format is like the last on it");
        assert_eq!(Stats::like(&all, 3, true), Some(last));
        assert_eq!(Stats::like(&[], 1, true), None);
        assert_eq!(Stats::like(&all, 1, false), Some(full));
        let dir = crate::util::TestDir::new("board");
        Stats::store(&dir.join("doc.stats"), &all);
        assert_eq!(Stats::load(&dir.join("doc.stats")), all);
    }

    #[test]
    fn an_unknown_share_spins_within_its_bar() {
        let frames: Vec<String> = (0..20).map(|t| bar(None, 12, t)).collect();
        assert!(frames.iter().all(|f| f.chars().count() == 12 && f.matches('=').count() == 3), "{frames:?}");
        assert!(frames.windows(2).any(|w| w[0] != w[1]));
        assert_eq!(bar(Some(0.5), 12, 0), "[#####-----]");
    }

    #[test]
    fn latexmk_runs_are_passes_and_tools() {
        build_started();
        let out = "Latexmk: applying rule 'pdflatex'...\nRule 'pdflatex':  Reasons for rerun\n\
            Category 'other':\n    Reason or flag: 'Initial set up of rule'\n------------\n\
            Run number 1 of rule 'pdflatex'\n------------\n(./a.tex [1])\n\
            Rule 'bibtex a':  Reasons for rerun\n    Reason or flag: 'Initial set up of rule'\n\
            Run number 1 of rule 'bibtex a'\nRule 'pdflatex':  Reasons for rerun\n\
            Changed files or newly in use/created:\n  a.aux\n  a.bbl\n\n\
            Run number 2 of rule 'pdflatex'\n(./a.tex [1])\n";
        for chunk in out.as_bytes().chunks(7) {
            feed(chunk);
        }
        build_ended("ok");
        let v = snapshot();
        assert_eq!(v.passes.iter().map(|p| p.n).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(v.passes[0].why, "a.aux, a.bbl");
        assert_eq!(v.tools.len(), 1);
        assert!(v.tools[0].starts_with("bibtex a") && v.tools[0].ends_with("initial set up of rule"), "{:?}", v.tools);
        assert!(v.output.iter().any(|l| l == "Run number 2 of rule 'pdflatex'"));
    }

    #[test]
    fn the_estimate_is_monotone_bounded_and_falls_back() {
        let last = Stats { pages: 10, files: 10, bytes: 1000, millis: 3000, format: false };
        let mut m = Meter::default();
        let mut seen = Vec::new();
        for _ in 0..30 {
            m.pages += 1;
            m.files += 1;
            m.bytes += 100;
            seen.push(Stats::fraction(Some(&last), &m).unwrap());
        }
        assert!(seen.windows(2).all(|w| w[0] <= w[1]), "{seen:?}");
        assert!(seen.iter().all(|&f| f > 0.0 && f < 1.0), "{seen:?}");
        let empty = Stats::default();
        assert_eq!(Stats::fraction(Some(&empty), &m), None, "no totals: unknown");
        assert_eq!(Stats::fraction(None, &m), None);
        let prev = [Stats { millis: 1000, ..last }, Stats { millis: 3000, ..last }];
        assert_eq!(Stats::overall(&prev, 1, Some(0.5)), Some(0.125));
        assert_eq!(Stats::overall(&prev, 2, Some(0.5)), Some(0.625));
        assert_eq!(Stats::overall(&prev, 3, Some(1.0)), Some(0.99), "a pass the last build did not run");
        assert_eq!(Stats::overall(&[], 1, Some(0.5)), None);
    }

    #[test]
    fn the_progress_line_shows_pass_k_of_n_counts_or_eta() {
        let first =
            Now { pass: 1, secs: 1.0, meter: Stats { files: 4, pages: 2, ..Stats::default() }, ..Now::default() };
        let line = progress_line(&first, 100, 0);
        assert!(line.starts_with("pass 1 ") && line.contains("?%") && line.contains("4 files 2 pages"), "{line}");
        let known = Now {
            pass: 2,
            of: Some(3),
            fraction: Some(0.5),
            overall: Some(0.6),
            eta: Some(1.0),
            stall: None,
            secs: 1.0,
            ..Now::default()
        };
        let line = progress_line(&known, 100, 0);
        assert!(
            line.starts_with("pass 2/3 ")
                && line.contains("50%")
                && line.contains("60% of all")
                && line.contains("eta 1.0 s"),
            "{line}"
        );
    }

    #[test]
    fn off_a_terminal_the_lines_are_plain_and_links_need_a_real_file() {
        assert_eq!(
            plain_line("watch", "watching 22 files, auto-rebuild"),
            "satex: watch: watching 22 files, auto-rebuild"
        );
        let text = "changed Cargo.toml:3, nothing.zzz and words";
        assert_eq!(linkify(text, false), text);
        let linked = linkify(text, true);
        assert!(linked.contains("\x1b]8;;file://") && linked.contains("Cargo.toml:3\x1b]8;;\x1b\\,"), "{linked:?}");
        assert!(linked.contains(" nothing.zzz ") && !linked.contains("zzz\x1b"), "{linked:?}");
    }

    #[cfg(unix)]
    #[test]
    fn ps_lists_this_process_below_its_parent() {
        let me = (std::process::id(), std::os::unix::process::parent_id());
        assert!(super::ps_processes().contains(&me));
    }

    /// also where it ignores interrupts, as a script's background job does
    #[test]
    #[cfg(target_os = "linux")]
    fn a_pass_waiting_on_a_lock_is_named_by_it() {
        use std::process::{Command, Stdio};
        if Command::new("flock").arg("-V").output().is_err() {
            return;
        }
        let dir = crate::util::TestDir::new("board-lock");
        let lock = dir.join("held.lock");
        let quiet = || Stdio::null();
        let mut holder = Command::new("flock").arg(&lock).args(["sleep", "30"]).stdout(quiet()).spawn().unwrap();
        let held = || Command::new("flock").args(["-n", "-E", "3"]).arg(&lock).arg("true").status();
        let until = Instant::now() + std::time::Duration::from_secs(10);
        while held().is_ok_and(|s| s.code() != Some(3)) && Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        for first in ["", "trap '' INT; "] {
            let mut pass = Command::new("sh")
                .arg("-c")
                .arg(format!("{first}flock {} true", lock.display()))
                .stdout(quiet())
                .spawn()
                .unwrap();
            let until = Instant::now() + std::time::Duration::from_secs(10);
            let mut said = waiting_under(pass.id());
            while !said.contains("lock") && Instant::now() < until {
                std::thread::sleep(std::time::Duration::from_millis(50));
                said = waiting_under(pass.id());
            }
            assert!(said.contains("waiting for the lock") && said.contains("held.lock"), "{said:?}");
            stop_tree(pass.id());
            let ended = pass.wait().unwrap();
            assert!(!ended.success(), "the stopped pass ran on: {ended:?}");
        }
        let _ = holder.kill();
        let _ = holder.wait();
    }
}
