//! Progress rows on stderr for long work: a total bar, then one row per stage ([`Step`]), redrawn by a ticker
//! thread. Silent unless stderr is a terminal.

use crate::util::ends::Ends as _;
use crate::util::lock;
use crate::util::style::{self, ESC, SECONDARY, STRONG, SUCCESS, Style};
use std::collections::BTreeMap;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::ThreadId;
use unicode_width::UnicodeWidthStr;

struct Bars {
    now: Vec<(ThreadId, Detail)>,
    head: Option<Headline>,
    open: bool,
    title: String,
    total: Total,
    keep: Option<PathBuf>,
    packages: String,
    shown: Vec<String>,
    live: bool,
    held: Option<fn(&str)>,
}

static BARS: Mutex<Bars> = Mutex::new(Bars {
    now: Vec::new(),
    head: None,
    open: false,
    title: String::new(),
    total: Total::NEW,
    keep: None,
    packages: String::new(),
    shown: Vec::new(),
    live: false,
    held: None,
});

#[derive(Default)]
struct Detail {
    text: String,
    since: u64,
    next: Option<String>,
}

impl Detail {
    fn say(&mut self, text: String, now: u64) {
        self.next = Some(text).filter(|t| *t != self.text);
        self.settle(now);
    }

    fn settle(&mut self, now: u64) {
        if (self.text.is_empty() || now.saturating_sub(self.since) >= DWELL_MS)
            && let Some(next) = self.next.take()
        {
            (self.text, self.since) = (next, now);
        }
    }
}

#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub enum Stage {
    Kernel,
    Pass(u32),
    Rules,
}

impl Stage {
    fn name(self) -> String {
        match self {
            Stage::Kernel => "kernel".into(),
            Stage::Pass(n) => format!("pass {n}"),
            Stage::Rules => "rules".into(),
        }
    }
}

#[derive(Clone, Debug)]
struct Step {
    stage: Stage,
    since: u64,
    end: Option<u64>,
    steps: u64,
    why: String,
}

const KERNEL_MS: f64 = 8000.0;

pub const NOT_DONE: f64 = 0.99;

/// The bar never goes back.
struct Total {
    steps: Vec<Step>,
    last: Vec<(String, u64, u64)>,
    part: (f64, f64),
    at: f64,
    shown: f64,
    why: String,
    warm: bool,
    last_warm: bool,
    eta: Option<u64>,
}

impl Total {
    const NEW: Total = Total {
        steps: Vec::new(),
        last: Vec::new(),
        part: (0.0, 0.0),
        at: 0.0,
        shown: 0.0,
        why: String::new(),
        warm: true,
        last_warm: true,
        eta: None,
    };

    fn read(&mut self, kept: &str) {
        let (caches, last): (Vec<_>, Vec<_>) = kept.lines().filter_map(kept_time).partition(|l| l.0 == CACHES);
        (self.last, self.last_warm) = (last, caches.iter().all(|l| l.1 != 0));
    }

    fn begin(&mut self, stage: Stage, now: u64) {
        let early = stage == Stage::Rules && !self.steps.iter().any(|s| matches!(s.stage, Stage::Pass(_)));
        if early || self.steps.last().is_some_and(|s| s.stage >= stage) {
            return;
        }
        if let Some(step) = self.steps.last_mut() {
            step.end = Some(now);
        }
        self.part.0 = self.part.1;
        self.part.1 += (1.0 - self.part.1)
            * match stage {
                Stage::Kernel => 0.6,
                Stage::Pass(_) => 0.55,
                Stage::Rules => 0.95,
            };
        let why = std::mem::take(&mut self.why);
        self.steps.push(Step { stage, since: now, end: None, steps: 0, why });
    }

    fn timed(&self) -> bool {
        self.last.iter().any(|l| l.0 == "pass 1")
    }

    fn reach(&mut self, stage: Stage, share: f64, steps: u64, now: u64) {
        self.begin(stage, now);
        let before = self.steps.iter().rev().nth(1).filter(|s| matches!(s.stage, Stage::Pass(_))).map(|s| s.steps);
        let Some(step) = self.steps.last_mut().filter(|s| s.stage == stage) else { return };
        step.steps = step.steps.max(steps);
        let known = self.last.iter().find(|l| l.0 == stage.name());
        let same = known.filter(|_| self.warm == self.last_warm);
        let like = same.map(|l| l.2).or(before).filter(|&n| n > 0 && stage != Stage::Rules);
        let share = match like {
            Some(n) => steps as f64 / n as f64,
            None if stage == Stage::Kernel => 1.0 - (-((now - step.since) as f64) / KERNEL_MS).exp(),
            None => share,
        };
        let share = share.clamp(0.0, 1.0);
        let left = self.left(share, now).filter(|_| self.timed());
        self.eta = left.map(|left| now + left);
        let at = match left {
            Some(left) => now as f64 / (now + left).max(1) as f64,
            None => self.part.0 + (self.part.1 - self.part.0) * share,
        };
        self.at = self.at.max(at.min(NOT_DONE));
    }

    /// `None` while the estimate may be off by more than a factor of two.
    fn left(&self, share: f64, now: u64) -> Option<u64> {
        let step = self.steps.last()?;
        let here = self.last.iter().position(|l| l.0 == step.stage.name())?;
        let (spent, was) = ((now - step.since) as f64, self.last[here].1.max(1) as f64);
        let alike = self.warm == self.last_warm;
        let own = share > if alike { 0.2 } else { 0.5 };
        let rest = match own {
            _ if share >= 1.0 => return None,
            true => spent * (1.0 - share) / share,
            false if alike && spent <= 2.0 * was * share + 5000.0 => was * (1.0 - share),
            false => return None,
        };
        let later = self.last[here + 1..].iter().map(|l| l.1).sum::<u64>() as f64;
        let later = match alike {
            true if own => later * spent / share / was,
            true => later,
            false if later <= rest / 2.0 => later,
            false => return None,
        };
        Some((rest + later) as u64)
    }

    fn tick(&mut self) {
        self.shown += (self.at - self.shown) * 0.3;
    }
}

/// How each progress display of satex looks, be it drawn here or by the board of `satex compile`.
pub struct Glyphs {
    pub spin: &'static [&'static str],
    ok: &'static str,
    sub: &'static str,
    cells: (&'static str, &'static str, &'static str),
}

pub static UTF8: Glyphs =
    Glyphs { spin: &["◐", "◓", "◑", "◒"], ok: "✓", sub: "└", cells: ("━", "╸", "─") };
pub static ASCII: Glyphs = Glyphs { spin: &["|", "/", "-", "\\"], ok: "+", sub: "`-", cells: ("=", "-", "-") };

impl Glyphs {
    /// The done and the open part of a bar of `n` cells.
    pub fn track(&self, share: f64, n: usize) -> (String, String) {
        let halves = (share.clamp(0.0, 1.0) * 2.0 * n as f64) as usize;
        let (full, half) = (halves / 2, halves % 2);
        let (on, part, off) = self.cells;
        (on.repeat(full) + &part.repeat(half), off.repeat(n - full - half))
    }
}

pub fn glyphs() -> &'static Glyphs {
    static UNICODE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    #[cfg(not(target_os = "emscripten"))]
    let ask = || {
        std::env::var_os("TERM").is_none_or(|t| t != "linux") && supports_unicode::on(supports_unicode::Stream::Stderr)
    };
    #[cfg(target_os = "emscripten")]
    let ask = || false;
    match *UNICODE.get_or_init(ask) {
        true => &UTF8,
        false => &ASCII,
    }
}
const THROTTLE_MS: u64 = 100;
const NESTED: usize = 5;
const DWELL_MS: u64 = 400;
const QUIET_MS: u64 = 300;
pub const SIZE: (usize, usize) = (80, 24);

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

static ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub struct Held(());

/// One writer at a time: messages go to `sink` until the guard drops.
pub fn hold(sink: fn(&str)) -> Held {
    let mut bars = lock(&BARS);
    if active() && !bars.shown.is_empty() {
        let _ = std::io::stderr().lock().write_all(frame(bars.shown.len(), "", &[]).as_bytes());
    }
    bars.shown.clear();
    bars.held = Some(sink);
    Held(())
}

impl Drop for Held {
    fn drop(&mut self) {
        lock(&BARS).held = None;
    }
}

pub fn disable() {
    ENABLED.store(false, Ordering::Relaxed);
}

fn active() -> bool {
    static PIPED: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| piped(std::io::stdout()));
    ENABLED.load(Ordering::Relaxed) && terminal(std::io::stderr()) && !*PIPED
}

#[cfg(unix)]
fn piped(stream: impl std::os::fd::AsFd) -> bool {
    use std::os::unix::fs::FileTypeExt;
    let file = stream.as_fd().try_clone_to_owned().map(std::fs::File::from);
    file.and_then(|f| f.metadata()).is_ok_and(|m| m.file_type().is_fifo())
}

#[cfg(not(unix))]
fn piped(_: std::io::Stdout) -> bool {
    false
}

pub fn terminal(stream: impl IsTerminal) -> bool {
    stream.is_terminal() && !cfg!(target_os = "emscripten")
}

/// Whether stdout and stderr end in the same place, so that a reader of one reads the other.
pub fn one_stream() -> bool {
    #[cfg(unix)]
    {
        use std::os::{fd::AsFd, unix::fs::MetadataExt};
        let place = |fd: std::os::fd::BorrowedFd<'_>| {
            let meta = std::fs::File::from(fd.try_clone_to_owned().ok()?).metadata().ok()?;
            Some((meta.dev(), meta.ino()))
        };
        let out = place(std::io::stdout().as_fd());
        out.is_some() && out == place(std::io::stderr().as_fd())
    }
    #[cfg(not(unix))]
    {
        terminal(std::io::stdout()) && terminal(std::io::stderr())
    }
}

impl Bars {
    /// The rows to show, cut to the terminal size. A frame taller than the screen scrolls into the scrollback, where
    /// it cannot be overwritten.
    fn rows(&self, (width, height): (usize, usize), now: u64) -> Vec<String> {
        if !self.live {
            return Vec::new();
        }
        let (dim, bold, good) = (SECONDARY, STRONG, SUCCESS);
        let spin = glyphs().spin[(now / 150) as usize % glyphs().spin.len()];
        let title = super::elide(&self.title, 28);
        let room = width.saturating_sub(title.width() + 40).clamp(8, 40);
        let gap = if title.is_empty() { "" } else { "  " };
        let left = self.total.eta.map_or(0, |end| end.saturating_sub(now));
        let left = match left >= 5000 {
            true if left < 60_000 => format!(" · about {}s left", left / 1000),
            true => format!(" · about {} left", span(left)),
            false => String::new(),
        };
        let bar = paint(&format!(
            "  {spin} {bold}{title}{bold:#}{gap}{} {:>3}%  {dim}{}{left}{dim:#}",
            cells(self.total.shown, room),
            (self.total.shown * 100.0) as usize,
            span(now)
        ));
        let mut doing = self.now.iter().map(|(_, d)| d.text.as_str());
        let mut nested = doing.next().unwrap_or_default().split('\n');
        let first = nested.next().unwrap_or_default();
        let mut nested: Vec<&str> = nested.collect();
        nested.drain(..nested.len().saturating_sub((height / 4).min(NESTED)));
        let nested = nested.iter().enumerate().map(|(depth, file)| {
            paint(&format!("      {dim}{:depth$}{} {file}{dim:#}", "", glyphs().sub, depth = 2 * depth))
        });
        let steps = self.total.steps.iter().map(|s| {
            let (mark, color) = if s.end.is_some() { (glyphs().ok, good) } else { (spin, Style::new()) };
            let mut said = vec![s.why.as_str(), if s.end.is_some() { "" } else { first }];
            said.retain(|t| !t.is_empty());
            let took = span(s.end.unwrap_or(now) - s.since);
            paint(&format!(
                "    {color}{mark}{color:#} {:<7} {took:>6}  {dim}{}{dim:#}",
                s.stage.name(),
                said.join(" · ")
            ))
        });
        let steps: Vec<String> = match self.total.steps.is_empty() {
            true => vec![paint(&format!("    {dim}{first}{dim:#}"))],
            false => steps.collect(),
        };
        let open = self.open && self.head.is_some();
        let text = self.head.as_ref().map_or("", |h| if open { &h.full } else { &h.short });
        let mut head: Vec<String> = text.lines().map(String::from).collect();
        let most = if open { height.saturating_sub(2).max(1) } else { height / 2 };
        if open && head.len() > most {
            let more = head.len() + 1 - most;
            head.truncate(most - 1);
            head.push(paint(&format!("    {dim}… {more} more{dim:#}")));
        }
        head.truncate(most);
        let nested: Vec<String> = if open { Vec::new() } else { nested.collect() };
        let fits = !open || head.len() + steps.len() + 2 <= height;
        let loaded = (!self.packages.is_empty() && fits)
            .then(|| paint(&format!("    {good}{}{good:#} {:<7} {}", glyphs().ok, "loaded", self.packages)));
        let room = height.max(1).saturating_sub(1 + head.len() + nested.len() + usize::from(loaded.is_some()));
        let from = steps.len().saturating_sub(room);
        let threads = doing.map(|t| paint(&format!("      {dim}{}{dim:#}", t.replace('\n', " › "))));
        std::iter::once(bar)
            .chain(steps.into_iter().skip(from))
            .chain(nested)
            .chain(loaded)
            .chain(head)
            .chain(threads)
            .take(height.max(1))
            .map(|line| fit(&line, width.saturating_sub(1)))
            .collect()
    }

    fn tick(&mut self, now: u64, out: &mut impl Write) {
        if self.live && now >= QUIET_MS {
            self.total.tick();
            self.now.iter_mut().for_each(|(_, d)| d.settle(now));
            self.draw(now, out, "");
        }
    }

    fn say(&mut self, text: String) {
        let (me, now) = (std::thread::current().id(), now_ms());
        match self.now.iter_mut().find(|(id, _)| *id == me) {
            Some((_, row)) => row.say(text, now),
            None => self.now.push((me, Detail { text, since: now, next: None })),
        }
        self.start();
    }

    fn verdict(&self, now: u64) -> String {
        let passes: Vec<&Step> = self.total.steps.iter().filter(|s| matches!(s.stage, Stage::Pass(_))).collect();
        if now < 1000 || self.title.is_empty() || passes.is_empty() {
            return String::new();
        }
        let each: Vec<String> = passes.iter().map(|s| span(s.end.unwrap_or(now) - s.since)).collect();
        let dim = Style::new().dimmed();
        let kernel = self.total.steps.iter().find(|s| s.stage == Stage::Kernel).and_then(|s| Some(s.end? - s.since));
        let mut said: Vec<String> = kernel.map(|ms| format!("kernel built {}", span(ms))).into_iter().collect();
        if each.len() > 1 {
            said.push(format!("{} passes: {}", each.len(), each.join(", ")));
        }
        let each = said.iter().map(|t| paint(&format!("{dim} · {t}{dim:#}"))).collect::<String>();
        let loaded = match self.packages.as_str() {
            "" => String::new(),
            packages => format!("    {packages}\n"),
        };
        format!("{}{each}\n{loaded}", ok(&format!("analyzed {}", self.title), now))
    }

    /// A row is cut to the width, as a wrapped one would shift the next frame.
    fn draw(&mut self, now: u64, out: &mut impl Write, above: &str) {
        if self.held.is_some() {
            return;
        }
        let rows = self.rows(size(), now);
        if above.is_empty() && rows == self.shown {
            return;
        }
        let _ = out.write_all(frame(self.shown.len(), above, &rows).as_bytes());
        let _ = out.flush();
        self.shown = rows;
    }
}

fn size() -> (usize, usize) {
    terminal_size::terminal_size_of(std::io::stderr()).map_or(SIZE, |(w, h)| (w.0.into(), h.0.into()))
}

pub fn columns() -> usize {
    size().0
}

fn span(ms: u64) -> String {
    match ms {
        0..10_000 => format!("{:.1}s", ms as f64 / 1000.0),
        10_000..60_000 => format!("{}s", ms / 1000),
        _ => format!("{}m {:02}s", ms / 60_000, ms / 1000 % 60),
    }
}

fn ok(what: &str, ms: u64) -> String {
    let (dim, good) = (SECONDARY, SUCCESS);
    paint(&format!("  {good}{}{good:#} {what} {dim}{}{dim:#}", glyphs().ok, span(ms)))
}

fn frame(shown: usize, above: &str, rows: &[String]) -> String {
    let mut frame = String::from(style::FRAME_OPEN);
    if shown > 1 {
        frame.push_str(&style::up(shown - 1));
    }
    if shown > 0 {
        frame.push('\r');
    }
    for line in above.lines() {
        frame.push_str(line);
        frame.push_str(style::ERASE_LINE_END);
        frame.push('\n');
    }
    // Wrap off (DECAWM): a misreported width clips a long row at the margin
    // instead of wrapping it onto a row the next frame does not reach.
    frame.push_str(style::WRAP_OFF);
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            frame.push('\n');
        }
        frame.push_str(row);
        frame.push_str(style::ERASE_LINE_END);
    }
    frame.push_str(style::FRAME_CLOSE);
    frame
}

fn fit(line: &str, width: usize) -> String {
    use unicode_width::UnicodeWidthChar;
    let mut out = String::with_capacity(line.len());
    let (mut used, mut chars) = (0, line.chars().peekable());
    while let Some(c) = chars.next() {
        if c == ESC {
            out.push(c);
            match chars.next() {
                Some('[') => {
                    out.push('[');
                    for c in chars.by_ref() {
                        out.push(c);
                        if c.is_ascii_alphabetic() {
                            break;
                        }
                    }
                }
                Some(']') => {
                    out.push(']');
                    while let Some(c) = chars.next() {
                        out.push(c);
                        if c == '\x07' || (c == ESC && chars.peek() == Some(&'\\')) {
                            if c == ESC {
                                out.extend(chars.next());
                            }
                            break;
                        }
                    }
                }
                Some(c) => out.push(c),
                None => {}
            }
            continue;
        }
        let w = c.width().unwrap_or(0);
        if used + w > width {
            out.push_str(style::RESET);
            break;
        }
        used += w;
        out.push(c);
    }
    out
}

fn cells(share: f64, n: usize) -> String {
    let (done, open) = glyphs().track(share, n);
    format!("{done}{SECONDARY}{open}{SECONDARY:#}")
}

pub fn phase(text: &str) {
    if active() {
        lock(&BARS).say(text.to_string());
    }
}

pub fn title(name: &str, keep: Option<PathBuf>) {
    if !active() {
        return;
    }
    let mut bars = lock(&BARS);
    (bars.title, bars.keep) = (name.to_string(), keep);
    let read = |at: PathBuf| crate::util::read_to_string(at).unwrap_or_default();
    let kept = bars.keep.iter().map(|at| read(at.with_file_name(KERNEL_TIME)) + &read(at.clone())).collect::<String>();
    bars.total.read(&kept);
}

static COLD: Mutex<Option<&'static str>> = Mutex::new(None);

pub fn cold(why: &'static str) {
    *lock(&COLD) = Some(why);
}

const KERNEL_TIME: &str = "times-kernel.txt";

const CACHES: &str = "caches";

fn kept_time(line: &str) -> Option<(String, u64, u64)> {
    let mut parts = line.split('\t');
    Some((parts.next()?.to_string(), parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

pub fn again(files: &[String]) {
    if active() {
        let more = if files.len() > 2 { format!(" and {} more", files.len() - 2) } else { String::new() };
        lock(&BARS).total.why = format!("{}{more} changed", files[..files.len().min(2)].join(", "));
    }
}

impl Bars {
    fn start(&mut self) {
        static TICKER: std::sync::Once = std::sync::Once::new();
        self.live = true;
        TICKER.call_once(|| {
            let _ = std::thread::Builder::new().name("progress".into()).spawn(|| {
                loop {
                    std::thread::sleep(std::time::Duration::from_millis(THROTTLE_MS));
                    lock(&BARS).tick(now_ms(), &mut std::io::stderr().lock());
                }
            });
        });
    }
}

static RUN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
static RUNS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

#[derive(Clone)]
struct Package {
    order: usize,
    name: String,
    read: Option<u64>,
    /// How long parts of it ran that no cache held, where the rest was served.
    again: Option<u64>,
}

static PACKAGES: Mutex<BTreeMap<PathBuf, Package>> = Mutex::new(BTreeMap::new());

pub fn package(cache: &Path, name: &str, read: Option<std::time::Duration>) {
    let mut packages = lock(&PACKAGES);
    let order = packages.len();
    let entry =
        packages.entry(cache.into()).or_insert_with(|| Package { order, name: name.into(), read: None, again: None });
    // a load is stored again at each pause (for a package inside it), each time with the time since it began
    entry.read = entry.read.max(read.map(|read| read.as_millis() as u64));
}

/// The served package at `cache` ran for `took` outside its cache and the packages it loads.
pub fn package_ran(cache: &Path, took: std::time::Duration) {
    const NAMED_MS: u64 = 100;
    let ms = took.as_millis() as u64;
    if let Some(package) = lock(&PACKAGES).get_mut(cache).filter(|p| ms >= NAMED_MS && p.read.is_none()) {
        package.again = package.again.max(Some(ms));
    }
}

pub fn packages(dir: &Path) -> (usize, usize) {
    let packages = lock(&PACKAGES);
    let here: Vec<_> = packages.iter().filter(|(cache, _)| cache.starts_with(dir)).collect();
    let read = here.iter().filter(|(_, p)| p.read.is_some()).count();
    (here.len() - read, read)
}

fn packages_said(mut packages: Vec<Package>, why: Option<&str>) -> String {
    const NAMED: usize = 4;
    let dim = SECONDARY;
    packages.sort_by_key(|p| (std::cmp::Reverse(p.read.or(p.again)), p.order));
    let named = |some: &[&Package]| {
        let named = some.iter().take(NAMED).map(|p| {
            let name = crate::util::one_line(p.name.without_sty());
            p.read.or(p.again).map_or(name.to_string(), |ms| format!("{name} {}", span(ms)))
        });
        let more = (some.len() > NAMED).then(|| "…".to_string());
        named.chain(more).collect::<Vec<String>>().join(", ")
    };
    let (new, known): (Vec<&Package>, Vec<&Package>) = packages.iter().partition(|p| p.read.is_some());
    let (partly, served): (Vec<&Package>, Vec<&Package>) = known.into_iter().partition(|p| p.again.is_some());
    if packages.is_empty() {
        return String::new();
    }
    let after = match why {
        _ if !served.is_empty() => format!(": {}", named(&served)),
        Some(why) => format!(" ({why})"),
        None => String::new(),
    };
    let (good, loud) = (SUCCESS, STRONG);
    let mut said = format!("{good}{} of {} from the cache{good:#}{dim}{after}{dim:#}", served.len(), packages.len());
    if !partly.is_empty() {
        said += &format!("  {loud}{} partly{loud:#}{dim}: {}{dim:#}", partly.len(), named(&partly));
    }
    if !new.is_empty() {
        // stored as each load ended: the next run has them
        said += &format!("  {loud}{} cached now{loud:#}{dim}: {}{dim:#}", new.len(), named(&new));
    }
    paint(&said)
}

pub fn set_run(run: u32, runs: u32) {
    RUN.store(run, Ordering::Relaxed);
    RUNS.store(runs, Ordering::Relaxed);
}

pub fn run() -> u32 {
    RUN.load(Ordering::Relaxed)
}

pub fn bar(
    stage: Stage,
    share: f64,
    text: &str,
    steps: u64,
    files: &[(String, String, u32)],
    clock: Option<(u64, u64)>,
) {
    if !active() {
        return;
    }
    let mut said = vec![text.to_string()];
    let mut files = files.iter().map(|(name, path, line)| {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
        style::link(&crate::util::url::file_url(&path), &format!("{}:{line}", crate::util::one_line(name)))
    });
    said.extend(files.next());
    said.extend(clock.filter(|&(s, limit)| s * 2 > limit).map(|(s, limit)| format!("{s}s of {limit}s limit")));
    said.retain(|s| !s.is_empty());
    let loaded: Vec<Package> = lock(&PACKAGES).values().cloned().collect();
    let (why, new) = (*lock(&COLD), loaded.iter().filter(|p| p.read.is_some()).count());
    let warm = why.is_none() && new * 10 <= loaded.len();
    let packages = packages_said(loaded, why);
    let mut bars = lock(&BARS);
    bars.packages = packages;
    bars.total.warm = warm;
    bars.total.reach(stage, share, steps, now_ms());
    bars.say(std::iter::once(said.join(" · ")).chain(files).collect::<Vec<_>>().join("\n"));
}

type Met = (std::collections::HashMap<String, (u64, f64)>, (f64, f64));
thread_local! { static MET: std::cell::RefCell<Met> = Default::default(); }

/// The share only grows. A file met later adds to the total.
pub fn share(open: &[(String, usize, usize)]) -> f64 {
    let part = |read: usize, all: usize| if all == 0 { 1.0 } else { read as f64 / all as f64 };
    MET.with_borrow_mut(|(met, last)| {
        let Some((root, read, all)) = open.first() else { return 1.0 };
        if met.get(root).is_none_or(|&(_, was)| part(*read, *all) < was) {
            (*met, *last) = Default::default();
        }
        for (_, share) in met.values_mut() {
            *share = 1.0;
        }
        for (path, read, all) in open {
            let size = met.get(path).map(|e| e.0).or_else(|| std::fs::metadata(path).ok().map(|m| m.len()));
            met.insert(path.clone(), (size.unwrap_or(*all as u64), part(*read, *all)));
        }
        let (done, total) =
            met.values().fold((0.0, 0u64), |(d, t), &(size, share)| (d + size as f64 * share, t + size));
        let (now, (was, shown)) = (done / total.max(1) as f64, *last);
        let moved = if was < 1.0 { ((now - was) / (1.0 - was)).max(0.0) } else { 0.0 };
        *last = (now, shown + (1.0 - shown) * moved);
        last.1
    })
}

#[derive(Clone, Default, PartialEq, serde::Serialize)]
pub struct Status {
    pub text: String,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub phase: String,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub file: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub line: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub files: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub lines: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub cached: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub reached: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub total: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub ms: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub paths: u64,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub probe: String,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub why: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub run: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub runs: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

type Listener = Box<dyn Fn(&Status) + Send>;
static LISTENERS: Mutex<Vec<(u64, Listener)>> = Mutex::new(Vec::new());

#[must_use = "the listener stops when this is dropped"]
pub struct Listening(u64);

impl Drop for Listening {
    fn drop(&mut self) {
        lock(&LISTENERS).retain(|(id, ..)| *id != self.0);
    }
}

/// At most twice a second, with an empty status when idle. Listeners do not displace each other.
pub fn listen(listener: Listener) -> Listening {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    lock(&LISTENERS).push((id, listener));
    Listening(id)
}

thread_local! {
    static TRIAL: std::cell::Cell<Option<()>> = const { std::cell::Cell::new(None) };
}

/// Reported as phase `probe`, so no client takes it for a new analysis.
pub fn trial<T>(f: impl FnOnce() -> T) -> T {
    crate::util::slot::within(&TRIAL, Some(()), f).0
}

pub fn tell(mut status: Status) {
    if !status.text.is_empty() && TRIAL.get().is_some() {
        status.phase = "probe".into();
    }
    if !status.text.is_empty() {
        status.run = RUN.load(Ordering::Relaxed).into();
        status.runs = RUNS.load(Ordering::Relaxed).into();
    }
    // The throttle holds per thread: a build elsewhere in the process never silences this one's. It thins
    // out busy texts only: idle and the step out of it always go out, so idle is never told of a busy thread.
    thread_local! {
        static LAST: std::cell::RefCell<(Status, u64)> = std::cell::RefCell::new((Status::default(), 0));
    }
    let now = now_ms();
    let heard = LAST.with_borrow_mut(|(last, at)| {
        let due = status != *last && (status.text.is_empty() || last.text.is_empty() || now.saturating_sub(*at) >= 500);
        if due {
            (*last, *at) = (status.clone(), now);
        }
        due
    });
    if heard {
        for (_, hear) in lock(&LISTENERS).iter_mut() {
            hear(&status);
        }
    }
}

pub fn idle() {
    tell(Status::default());
}

thread_local! {
    static WHY: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

thread_local! {
    static DUE: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

pub fn due<T>(due: std::time::Instant, f: impl FnOnce() -> T) -> T {
    crate::util::slot::within(&DUE, Some(due), f).0
}

pub fn timed() -> bool {
    DUE.get().is_some()
}

pub fn late() -> bool {
    DUE.get().is_some_and(|due| due <= std::time::Instant::now())
}

pub type Pause = Box<dyn FnMut()>;

thread_local! {
    static PAUSE: std::cell::RefCell<Option<Pause>> = const { std::cell::RefCell::new(None) };
    static LOOKED: std::cell::Cell<Option<(std::time::Instant, &'static std::panic::Location<'static>)>> =
        const { std::cell::Cell::new(None) };
    static LONGEST: std::cell::Cell<std::time::Duration> = const { std::cell::Cell::new(std::time::Duration::ZERO) };
    static NEXT_LOOK: std::cell::Cell<NextLook> = const { std::cell::Cell::new(NextLook { skip: 0, stride: 1, last: None }) };
}

/// When [`pause`] reads the clock again: calls that come fast share a look, since a look costs more than their work.
#[derive(Clone, Copy)]
struct NextLook {
    skip: u32,
    stride: u32,
    last: Option<std::time::Instant>,
}

impl NextLook {
    /// So few that slow calls after fast ones wait for no more than this many of them.
    const MOST: u32 = 8;

    fn after(self, now: std::time::Instant, every: std::time::Duration) -> Self {
        let fast = self.last.is_some_and(|last| now.duration_since(last) < every / Self::MOST);
        let stride = if fast { (self.stride * 2).min(Self::MOST) } else { 1 };
        NextLook { skip: stride - 1, stride, last: Some(now) }
    }
}

#[track_caller]
pub fn pausing<T>(pause: Pause, f: impl FnOnce() -> T) -> T {
    let _restore = Restore(PAUSE.replace(Some(pause)));
    LOOKED.set(Some((std::time::Instant::now(), std::panic::Location::caller())));
    f()
}

pub fn built<T>(cell: &std::sync::OnceLock<T>, f: impl FnOnce() -> T) -> &T {
    if let Some(value) = cell.get() {
        return value;
    }
    let value = f();
    cell.get_or_init(|| value)
}

struct Restore(Option<Pause>);

impl Drop for Restore {
    fn drop(&mut self) {
        PAUSE.set(self.0.take());
    }
}

static PAUSE_EVERY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static NOTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const STRETCH: std::time::Duration = std::time::Duration::from_millis(100);

pub fn pause_every(ms: u64, noted: bool) {
    PAUSE_EVERY.store(ms, Ordering::Relaxed);
    NOTED.store(noted, Ordering::Relaxed);
}

/// Work may pause here. The pause runs once [`PAUSE_EVERY`] has passed, so callers may ask as often as they like.
#[track_caller]
pub fn pause() {
    if PAUSE.with_borrow(Option::is_none) {
        return;
    }
    let look = NEXT_LOOK.get();
    if look.skip > 0 {
        NEXT_LOOK.set(NextLook { skip: look.skip - 1, ..look });
        return;
    }
    let (now, last) = (std::time::Instant::now(), LOOKED.get());
    let every = std::time::Duration::from_millis(PAUSE_EVERY.load(Ordering::Relaxed));
    NEXT_LOOK.set(look.after(now, every));
    if last.is_some_and(|(at, _)| now.duration_since(at) < every) {
        return;
    }
    let here = std::panic::Location::caller();
    if let Some((at, from)) = last {
        let worked = now.duration_since(at);
        LONGEST.set(LONGEST.get().max(worked));
        if worked >= STRETCH && NOTED.load(Ordering::Relaxed) {
            message(format_args!("satex: no pause for {:.2}s, from {from} to {here}", worked.as_secs_f64()));
        }
    }
    if let Some(mut pause) = PAUSE.take() {
        pause();
        PAUSE.set(Some(pause));
    }
    LOOKED.set(Some((std::time::Instant::now(), here)));
}

pub fn longest_stretch() -> std::time::Duration {
    LONGEST.get()
}

pub struct Laps(Option<(std::time::Instant, String)>);

impl Laps {
    pub fn new(on: bool, what: &str) -> Self {
        Laps(on.then(|| (std::time::Instant::now(), format!("satex: {what}:"))))
    }

    pub fn lap(&mut self, what: &str) {
        if let Some((clock, said)) = &mut self.0 {
            use std::fmt::Write;
            let _ = write!(said, " {what} {:.2}s,", clock.elapsed().as_secs_f64());
            *clock = std::time::Instant::now();
        }
    }
}

impl Drop for Laps {
    fn drop(&mut self) {
        if let Some((_, said)) = &self.0 {
            message(format_args!("{}", said.trim_end_matches(',')));
        }
    }
}

pub fn because<T>(why: impl Into<String>, f: impl FnOnce() -> T) -> T {
    struct Pop;
    impl Drop for Pop {
        fn drop(&mut self) {
            WHY.with_borrow_mut(Vec::pop);
        }
    }
    WHY.with_borrow_mut(|w| w.push(why.into()));
    let _pop = Pop;
    f()
}

pub fn why() -> String {
    WHY.with_borrow(|w| w.join(": "))
}

pub fn message(args: std::fmt::Arguments) {
    let text = args.to_string();
    let text = if text.starts_with("satex: ") { crate::util::message_text(&text) } else { text };
    // The lock must be released before the sink writes.
    let held = lock(&BARS).held;
    if let Some(sink) = held {
        return sink(&text);
    }
    if !active() {
        eprintln!("{text}");
        return;
    }
    let mut bars = lock(&BARS);
    bars.draw(now_ms(), &mut std::io::stderr().lock(), &format!("{}\n", quiet(&text)));
}

fn quiet(text: &str) -> String {
    let dim = Style::new().dimmed();
    let line = |l: &str| match l.strip_prefix("satex: ") {
        Some(rest) => paint(&wrap(&format!("  {dim}{rest}{dim:#}"), size().0.saturating_sub(1).max(40), "    ")),
        None => l.to_string(),
    };
    text.lines().map(line).collect::<Vec<_>>().join("\n")
}

pub fn wrap(line: &str, width: usize, hang: &str) -> String {
    let visible = |s: &str| anstream::adapter::strip_str(s).to_string().width();
    let lead: String = line.chars().take_while(|c| *c == ' ').collect();
    let (mut rows, mut row, mut used) = (Vec::<String>::new(), lead.clone(), lead.len());
    for word in line.trim_start_matches(' ').split(' ') {
        let w = visible(word);
        if used + w >= width && used > hang.len().max(lead.len()) {
            rows.push(std::mem::replace(&mut row, hang.to_string()));
            used = hang.len();
        }
        row.push_str(word);
        row.push(' ');
        used += w + 1;
    }
    rows.push(row);
    rows.iter().map(|r| r.trim_end().to_string()).collect::<Vec<_>>().join("\n")
}

#[derive(Default)]
pub struct Headline {
    pub short: String,
    pub full: String,
}

pub fn headline(head: Option<Headline>) {
    if !active() {
        return;
    }
    let mut bars = lock(&BARS);
    bars.head = head.map(|h| Headline { short: paint(&h.short), full: paint(&h.full) });
    bars.start();
}

pub fn findings(head: Option<Headline>) -> Option<super::keys::Keys> {
    if !active() || !terminal(std::io::stdout()) {
        return None;
    }
    let keys = super::keys::listen(move |key| {
        if key.eq_ignore_ascii_case(&b'l') {
            lock(&BARS).toggle(now_ms(), &mut std::io::stderr().lock());
        }
    })?;
    headline(head);
    Some(keys)
}

impl Bars {
    fn toggle(&mut self, now: u64, out: &mut impl Write) {
        if self.head.is_some() {
            self.open = !self.open;
            self.draw(now, out, "");
        }
    }
}

pub fn paint(text: &str) -> String {
    let mut out = Vec::new();
    let _ = write!(anstream::AutoStream::new(&mut out, anstream::stderr().current_choice()), "{text}");
    String::from_utf8_lossy(&out).into_owned()
}

pub fn finish() {
    if !active() {
        return;
    }
    let mut bars = lock(&BARS);
    let (now, live) = (now_ms(), bars.live);
    let above = if live { bars.verdict(now) } else { String::new() };
    if !above.is_empty()
        && let Some(keep) = bars.keep.take()
    {
        let line = |s: &Step| format!("{}\t{}\t{}\n", s.stage.name(), s.end.unwrap_or(now) - s.since, s.steps);
        let (kernel, own): (Vec<&Step>, Vec<&Step>) = bars.total.steps.iter().partition(|s| s.stage == Stage::Kernel);
        let caches = format!("{CACHES}\t{}\t0\n", u8::from(bars.total.warm));
        for (at, steps, more) in [(keep.with_file_name(KERNEL_TIME), kernel, ""), (keep, own, caches.as_str())] {
            if !steps.is_empty() {
                let text = steps.into_iter().map(line).collect::<String>() + more;
                let _ = crate::util::write_atomic(&at, text.as_bytes());
            }
        }
    }
    (bars.head, bars.open, bars.now, bars.live) = (None, false, Vec::new(), false);
    bars.draw(now, &mut std::io::stderr().lock(), &above);
}

pub fn step(what: &str, why: &str, hint: &str) {
    if active() && lock(&BARS).held.is_none() {
        return phase(&format!("{what} · {hint} · {why}"));
    }
    let (dim, bold) = (SECONDARY, STRONG);
    let line = format!("{dim}satex:{dim:#} {bold}{what}{bold:#}: {why} {dim}({hint}){dim:#}");
    message(format_args!("{}", paint(&line)));
}

pub fn done(what: &str, took: std::time::Duration) {
    if !active() {
        return;
    }
    message(format_args!("{}", ok(what, took.as_millis() as u64)));
}

#[macro_export]
macro_rules! note {
    ($($arg:tt)*) => {
        $crate::util::progress::message(format_args!($($arg)*))
    };
}
pub use crate::note;

pub fn clear() {
    if !active() {
        return;
    }
    let (me, mut bars) = (std::thread::current().id(), lock(&BARS));
    if bars.now.len() > 1 {
        bars.now.retain(|(id, _)| *id != me);
    }
}

pub fn compact(n: u64) -> String {
    let (value, unit) = match n {
        999_950_000.. => (n as f64 / 1e9, "B"),
        999_950.. => (n as f64 / 1e6, "M"),
        1_000.. => (n as f64 / 1e3, "k"),
        _ => return n.to_string(),
    };
    format!("{value:.1}{unit}").replace(&format!(".0{unit}"), unit)
}

#[cfg(test)]
mod tests {
    use super::{Bars, Detail, Headline, Stage, Total};
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn a_pause_is_due_by_the_clock_not_by_the_count_of_calls() {
        use std::{cell::Cell, rc::Rc, time::Duration};
        let looks = Rc::new(Cell::new(0));
        let seen = looks.clone();
        super::pausing(Box::new(move || seen.set(seen.get() + 1)), || {
            for _ in 0..5 {
                std::thread::sleep(Duration::from_millis(15));
                super::pause();
            }
            assert_eq!(looks.get(), 5);
            std::thread::sleep(Duration::from_millis(60));
            super::pause();
        });
        assert_eq!(looks.get(), 6);
        assert!(super::longest_stretch() >= Duration::from_millis(60), "{:?}", super::longest_stretch());
        super::pause();
        assert_eq!(looks.get(), 6);
    }

    #[test]
    fn fast_calls_share_a_look_at_the_clock_and_slow_ones_do_not() {
        use super::NextLook;
        use std::time::{Duration, Instant};
        let every = Duration::from_millis(80);
        let (mut now, mut look) = (Instant::now(), NextLook { skip: 0, stride: 1, last: None });
        for _ in 0..20 {
            now += Duration::from_micros(1);
            look = look.after(now, every);
        }
        assert_eq!(look.stride, NextLook::MOST);
        look = look.after(now + Duration::from_millis(20), every);
        assert_eq!((look.stride, look.skip), (1, 0));
    }

    #[test]
    fn idle_and_the_step_out_of_it_are_always_told() {
        let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let into = heard.clone();
        let _listening = super::listen(Box::new(move |s: &super::Status| into.lock().unwrap().push(s.text.clone())));
        let busy = |text: &str| super::tell(super::Status { text: text.into(), ..Default::default() });
        super::idle();
        busy("idle-step-test a");
        super::idle();
        busy("idle-step-test b");
        busy("idle-step-test c");
        let heard = heard.lock().unwrap();
        let mine: Vec<&String> = heard.iter().filter(|t| t.starts_with("idle-step-test")).collect();
        assert_eq!(mine, ["idle-step-test a", "idle-step-test b"], "c comes within 500 ms of b: thinned out");
    }

    fn bars(rows: &[&str]) -> Bars {
        let me = std::thread::current().id();
        let now = rows.iter().map(|r| (me, Detail { text: r.to_string(), ..Detail::default() })).collect();
        let title = "main.tex".to_string();
        Bars {
            now,
            head: None,
            open: false,
            title,
            total: Total::NEW,
            keep: None,
            packages: String::new(),
            shown: Vec::new(),
            live: true,
            held: None,
        }
    }

    fn course(total: &mut Total, steps: &[(Stage, f64, u64)]) -> Vec<f64> {
        let at = |(i, &(stage, share, n)): (usize, &(Stage, f64, u64))| {
            total.reach(stage, share, n, 1000 * (i as u64 + 1));
            total.at
        };
        steps.iter().enumerate().map(at).collect()
    }

    #[test]
    fn the_bar_of_the_command_only_grows() {
        let passes = [
            (Stage::Kernel, 0.5, 0),
            (Stage::Rules, 0.9, 0),
            (Stage::Pass(1), 0.1, 10),
            (Stage::Pass(1), 0.9, 90),
            (Stage::Pass(1), 0.2, 95),
            (Stage::Pass(2), 0.0, 1),
            (Stage::Pass(2), 0.1, 80),
            (Stage::Pass(3), 0.5, 50),
            (Stage::Rules, 0.9, 0),
        ];
        for last in [vec![], vec![("pass 1".to_string(), 3000, 100), ("rules".to_string(), 100, 0)]] {
            let at = course(&mut Total { last, ..Total::NEW }, &passes);
            assert!(at.windows(2).all(|w| w[0] <= w[1]) && at[8] < 1.0 && at[0] == at[1] && at[1] < at[6], "{at:?}");
        }
    }

    #[test]
    fn the_last_runs_times_say_how_far_the_command_is() {
        let last = vec![("pass 1".to_string(), 4000, 100), ("pass 2".to_string(), 4000, 100)];
        let mut total = Total { last, ..Total::NEW };
        total.reach(Stage::Pass(1), 0.0, 0, 0);
        total.reach(Stage::Pass(1), 0.9, 25, 1000);
        assert!((total.at - 0.125).abs() < 0.01, "{}", total.at);
        assert_eq!(super::kept_time("pass 1\t4000\t100"), Some(total.last[0].clone()));
        assert_eq!(super::kept_time("garbage"), None);
    }

    #[test]
    fn a_kernel_build_does_not_leap() {
        let at = |last| {
            let mut total = Total { last, ..Total::NEW };
            total.reach(Stage::Kernel, 0.0, 0, 0);
            total.reach(Stage::Kernel, 0.7, 10, 1000);
            total.at
        };
        assert!(at(vec![]) < 0.1, "{}", at(vec![]));
        assert!((at(vec![("kernel".to_string(), 9000, 100)]) - 0.06).abs() < 0.001);
    }

    #[test]
    fn the_time_left_needs_a_run_before() {
        let said = |stage: &str| {
            let mut bars = bars(&["a"]);
            bars.total.last = vec![(stage.to_string(), 9000, 100)];
            bars.total.eta = bars.total.timed().then_some(16_000);
            bars.rows(super::SIZE, 4000)[0].contains("about 12s left")
        };
        assert!(said("pass 1") && !said("kernel"));
    }

    #[test]
    fn the_time_left_is_not_cut() {
        for width in [60, 80, 110] {
            let mut bars = bars(&["a"]);
            bars.total.eta = Some(59_000 + 924_000);
            let row = &bars.rows((width, 24), 59_000)[0];
            assert!(row.contains("about 15m 24s left"), "{width}: {row:?}");
        }
    }

    #[test]
    fn each_stage_has_a_row_with_its_time() {
        let mut bars = bars(&["chapter.tex:3"]);
        bars.total.reach(Stage::Pass(1), 0.5, 10, 0);
        bars.total.why = "main.aux changed".into();
        bars.total.reach(Stage::Pass(2), 0.1, 1, 2500);
        let rows = bars.rows(super::SIZE, 4000);
        assert_eq!(rows.len(), 3, "{rows:?}");
        assert!(rows[0].contains("main.tex") && rows[1].contains("pass 1") && rows[1].contains("2.5s"), "{rows:?}");
        let has = |t: &str| rows[2].contains(t);
        assert!(has("pass 2") && has("1.5s") && has("main.aux changed") && has("chapter.tex:3"), "{rows:?}");
        let said = bars.verdict(4000);
        assert!(said.contains("analyzed main.tex") && said.contains("2 passes: 2.5s, 1.5s"), "{said:?}");
        assert_eq!(bars.verdict(900), "", "a quick run says nothing");
    }

    #[test]
    fn nested_files_stand_below_the_file_that_reads_them() {
        let mut bars = bars(&["main.tex:9\none.tex:4\nplot.tex:2"]);
        bars.total.reach(Stage::Pass(1), 0.5, 10, 0);
        let at = |rows: &[String], name: &str| {
            let row = rows.iter().position(|r| r.contains(name))?;
            Some((row, rows[row].find(name)?))
        };
        let rows = bars.rows(super::SIZE, 4000);
        let [main, one, plot] = ["main.tex:9", "one.tex:4", "plot.tex:2"].map(|f| at(&rows, f).expect(f));
        assert!((main.0 + 1, one.0 + 1) == (one.0, plot.0) && one.1 < plot.1, "{rows:?}");
        let low = bars.rows((super::SIZE.0, 4), 4000);
        assert!(low.len() <= 4 && at(&low, "plot.tex:2").is_some() && at(&low, "one.tex:4").is_none(), "{low:?}");
    }

    #[test]
    fn a_row_stays_long_enough_to_be_read() {
        let mut row = Detail::default();
        row.say("a".into(), 0);
        row.say("b".into(), 100);
        row.say("c".into(), 200);
        assert_eq!(row.text, "a");
        row.settle(super::DWELL_MS);
        assert_eq!(row.text, "c");
    }

    #[test]
    fn an_unchanged_frame_writes_nothing() {
        let (mut bars, mut out) = (bars(&["a"]), Vec::new());
        bars.draw(1000, &mut out, "");
        assert!(!out.is_empty());
        out.clear();
        bars.draw(1000, &mut out, "");
        assert!(out.is_empty());
    }

    #[test]
    fn a_message_overwrites_the_rows_in_one_update() {
        let (mut bars, mut out) = (bars(&["a"]), Vec::new());
        bars.draw(1000, &mut out, "");
        out.clear();
        bars.head = Some(Headline { short: "2 early findings so far".into(), ..Headline::default() });
        bars.draw(1000, &mut out, "note\n");
        let text = String::from_utf8(out).unwrap();
        assert_eq!(text.matches("\x1b[?2026h").count(), 1);
        let (before, rows) = text.split_once("note").unwrap();
        assert!(!before.contains("\x1b[J"), "erased before writing: {text:?}");
        assert_eq!(rows.matches("\x1b[J").count(), 1, "only the rows past the frame go: {text:?}");
        assert!(rows.find("main.tex") < rows.find("early findings"), "the bar stands first: {text:?}");
    }

    #[test]
    fn a_frame_is_no_taller_than_the_screen() {
        let mut bars = bars(&["now"]);
        bars.head = Some(Headline { short: "head".into(), ..Headline::default() });
        (1..6).for_each(|n| bars.total.reach(Stage::Pass(n), 0.0, 0, 1000 * u64::from(n)));
        assert_eq!(bars.rows(super::SIZE, 9000).len(), 7);
        let low = bars.rows((super::SIZE.0, 4), 9000);
        assert!(
            low.len() == 4 && low[3] == "head" && low[0].contains("main.tex") && low[2].contains("pass 5"),
            "{low:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_is_told_from_a_file() {
        let (_read, write) = std::io::pipe().unwrap();
        assert!(super::piped(&write));
        assert!(!super::piped(std::fs::File::open("/dev/null").unwrap()));
    }

    #[test]
    fn a_phase_shows_before_the_first_stage() {
        let rows = bars(&["loading the kernel"]).rows(super::SIZE, 0);
        assert!(rows.len() == 2 && rows[1].contains("loading the kernel"), "{rows:?}");
    }

    #[test]
    fn the_bar_does_not_move_sideways() {
        let start = |text: &str, shown: f64| {
            let mut bars = bars(&[text]);
            bars.total.shown = shown;
            let row = anstream::adapter::strip_str(&bars.rows(super::SIZE, 5000)[0]).to_string();
            let column = |c: &[char]| row.chars().position(|x| c.contains(&x));
            (column(&['━', '╸', '─', '=', '-']), column(&['%']))
        };
        assert_eq!(start("a.tex:1", 0.0), start(&"long ".repeat(30), 0.97));
        assert!(start("a", 0.5).1.is_some());
    }

    #[test]
    fn the_ticker_is_silent_unless_live() {
        let (mut quiet, mut out) = (bars(&["a"]), Vec::new());
        quiet.tick(super::QUIET_MS - 1, &mut out);
        quiet.live = false;
        quiet.tick(5000, &mut out);
        assert!(out.is_empty());
        quiet.live = true;
        quiet.tick(5000, &mut out);
        assert!(!out.is_empty());
    }

    #[test]
    fn a_diagnostic_is_quiet_and_wraps_under_a_margin() {
        let long = format!("satex: {}", "word ".repeat(40));
        let said = super::quiet(&long);
        assert!(
            said.lines().count() > 1 && said.lines().all(|l| l.starts_with("  ") && l.chars().count() < 80),
            "{said}"
        );
        assert!(said.lines().skip(1).all(|l| l.starts_with("    ")) && !said.contains("satex:"));
        assert_eq!(super::quiet("  ✓ done"), "  ✓ done");
    }

    #[test]
    fn a_line_wraps_at_words_without_counting_escapes() {
        let line = "  \x1b[1mone\x1b[0m two three four-five six seven eight";
        let wrapped = super::wrap(line, 20, "    ");
        assert!(wrapped.lines().count() > 1);
        assert!(wrapped.lines().all(|l| anstream::adapter::strip_str(l).to_string().len() < 20), "{wrapped}");
        assert!(wrapped.lines().skip(1).all(|l| l.starts_with("    ")));
        assert_eq!(
            wrapped.replace(['\n', ' '], "").replace("\x1b[1m", "").replace("\x1b[0m", ""),
            "onetwothreefour-fivesixseveneight"
        );
        assert_eq!(super::wrap("  short", 20, "    "), "  short");
    }

    #[test]
    fn times_read_like_a_status_line() {
        assert_eq!([super::span(900), super::span(14_200), super::span(65_000)], ["0.9s", "14s", "1m 05s"]);
    }

    #[test]
    fn a_bar_has_a_fixed_width() {
        let width = |pct| super::cells(pct, 12).chars().filter(|c| matches!(c, '━' | '╸' | '─' | '=' | '-')).count();
        assert!([0.0, 0.01, 0.5, 0.99, 1.0, 2.5].iter().all(|&p| width(p) == 12));
    }

    #[test]
    fn a_line_is_cut_to_the_width_without_counting_escapes() {
        let line = "\x1b[1mabc\x1b[0m \x1b]8;;file:///x\x1b\\defgh\x1b]8;;\x1b\\";
        assert_eq!(super::fit(line, 20), line);
        assert_eq!(super::fit(line, 6), "\x1b[1mabc\x1b[0m \x1b]8;;file:///x\x1b\\de\x1b[0m\x1b]8;;\x1b\\");
    }

    #[test]
    fn loaded_packages_are_counted_and_named() {
        let load = |order: usize, name: &str, read| super::Package { order, name: name.into(), read, again: None };
        assert_eq!(super::packages_said(Vec::new(), None), "");
        let few = vec![load(0, "one.sty", None), load(1, "quick", Some(200)), load(2, "slow.sty", Some(1400))];
        let said = super::packages_said(few, None);
        let said = anstream::adapter::strip_str(&said).to_string();
        let at = |t: &str| said.find(t).unwrap_or_else(|| panic!("no {t} in {said}"));
        assert!(
            at("1 of 3 from the cache") < at("2 cached now")
                && at("2 cached now") < at("slow 1.4s")
                && at("slow") < at("quick"),
            "{said}"
        );
        assert!(said.contains("one") && !said.contains(".sty"), "{said}");
        let many = super::packages_said((0..99).map(|n| load(n, &format!("p{n}"), None)).collect(), None);
        assert!(many.contains("99 of 99 from the cache") && many.contains("p0") && !many.contains("p50"), "{many}");
    }

    #[test]
    fn a_served_package_that_ran_for_long_is_not_counted_as_cached() {
        let cache = |name: &str| std::path::PathBuf::from(format!("/nonexistent-ran-again/{name}"));
        for (name, ms) in [("whole", 20), ("slow.sty", 3100)] {
            super::package(&cache(name), name, None);
            super::package_ran(&cache(name), std::time::Duration::from_millis(ms));
        }
        let packages = super::lock(&super::PACKAGES);
        let here = packages.iter().filter(|(path, _)| path.starts_with("/nonexistent-ran-again"));
        let said = super::packages_said(here.map(|(_, p)| p.clone()).collect(), None);
        let said = anstream::adapter::strip_str(&said).to_string();
        assert_eq!(said, "1 of 2 from the cache: whole  1 partly: slow 3.1s");
    }

    #[test]
    fn a_cache_build_share_counts_the_files_met_and_only_grows() {
        let f = |p: &str, r, a| (format!("/nonexistent/{p}"), r, a);
        let share = super::share;
        assert_eq!(share(&[f("latex.ltx", 50, 1000)]), 0.05);
        assert_eq!(share(&[f("latex.ltx", 50, 1000), f("expl3.tex", 0, 10000)]), 0.05);
        let reading = share(&[f("latex.ltx", 50, 1000), f("expl3.tex", 9000, 10000), f("data.txt", 1000, 4000)]);
        let read = share(&[f("latex.ltx", 50, 1000), f("expl3.tex", 9000, 10000), f("data.txt", 3000, 4000)]);
        assert!(0.05 < reading && reading < read && read < 1.0, "{reading} {read}");
        assert!(share(&[f("latex.ltx", 900, 1000)]) > 0.95);
        assert_eq!(share(&[f("latex.ltx", 10, 1000)]), 0.01, "a new build");
    }

    #[test]
    fn wrapping_counts_columns() {
        let out = super::wrap(&"汉字汉字 ".repeat(8), 20, "  ");
        assert!(out.lines().all(|l| l.width() < 20), "{out}");
        let line = "see \x1b]8;;file:///home/someone/thesis/chapters/one.tex\x1b\\one.tex:3\x1b]8;;\x1b\\ ok";
        assert_eq!(super::wrap(line, 40, "  "), line);
    }

    #[test]
    fn a_count_never_says_a_thousand_of_a_unit() {
        let said = [999, 1000, 999_949, 999_950, 999_949_999, 999_950_000].map(super::compact);
        assert_eq!(said, ["999", "1k", "999.9k", "1M", "999.9M", "1B"]);
    }

    #[test]
    fn a_wide_title_does_not_cut_the_time_left() {
        for title in ["a", "汉"].map(|c| c.repeat(40)) {
            let total = Total { eta: Some(983_000), ..Total::NEW };
            let bars = Bars { title, total, ..bars(&[]) };
            let row = &bars.rows((80, 24), 59_000)[0];
            assert!(row.contains("left"), "{row:?}");
        }
    }

    #[test]
    fn a_run_with_nothing_cached_says_so_and_why() {
        let read = |order| super::Package { order, name: format!("p{order}"), read: Some(10), again: None };
        let said = super::packages_said((0..98).map(read).collect(), Some("first run of this satex build"));
        let said = anstream::adapter::strip_str(&said).to_string();
        assert!(
            said.starts_with("0 of 98 from the cache (first run of this satex build)  98 cached now: p0"),
            "{said}"
        );
    }

    #[test]
    fn a_package_stored_again_keeps_one_time() {
        let cache = std::path::Path::new("/nonexistent-stored-again/thesis");
        for seconds in [5, 12, 21] {
            super::package(cache, "thesis", Some(std::time::Duration::from_secs(seconds)));
        }
        super::package(cache, "thesis", None);
        assert_eq!(super::lock(&super::PACKAGES)[cache].read, Some(21_000));
    }

    #[test]
    fn l_opens_and_closes_the_listing_in_place() {
        let head = |n: usize| Headline {
            short: format!("{n} findings"),
            full: (0..=n).map(|i| format!("row{i}\n")).collect(),
        };
        let (mut bars, mut out) = (bars(&["a"]), Vec::new());
        bars.toggle(1000, &mut out);
        assert!(out.is_empty() && !bars.open, "nothing to list yet");
        bars.head = Some(head(2));
        let closed = bars.rows((80, 24), 1000);
        bars.toggle(1000, &mut out);
        let open = bars.rows((80, 24), 1000);
        assert!(open.iter().any(|r| r == "row2") && !open.iter().any(|r| r == "2 findings"), "{open:?}");
        bars.head = Some(head(3));
        assert!(bars.rows((80, 24), 1000).iter().any(|r| r == "row3"));
        bars.head = Some(head(2));
        bars.toggle(1000, &mut out);
        assert_eq!(bars.rows((80, 24), 1000), closed);
        assert_eq!(bars.shown.len(), closed.len(), "the frame on screen is the closed one again");
    }

    #[test]
    fn a_long_listing_counts_what_does_not_fit() {
        let mut bars = bars(&["a"]);
        bars.total.reach(Stage::Pass(1), 0.5, 10, 0);
        bars.head = Some(Headline { full: (0..40).map(|i| format!("row{i}\n")).collect(), ..Headline::default() });
        bars.open = true;
        for (width, height) in [(80, 24), (20, 8), (80, 3)] {
            let rows = bars.rows((width, height), 4000);
            let shown = rows.iter().filter(|r| r.starts_with("row")).count();
            assert!(rows.len() <= height && (rows[0].contains('%') || width < 40), "{height}: {rows:?}");
            let more = format!("… {} more", 40 - shown);
            assert!(rows.iter().any(|r| r.contains(&more)) || height < 4, "{more}: {rows:?}");
        }
    }

    fn after(warm: bool, last_warm: bool) -> Total {
        let mut total = Total { warm, ..Total::NEW };
        let kept =
            format!("pass 1\t60000\t100\npass 2\t20000\t100\nrules\t2000\t0\ncaches\t{}\t0\n", u8::from(last_warm));
        total.read(&kept);
        assert_eq!((total.last.len(), total.last_warm), (3, last_warm));
        total.reach(Stage::Pass(1), 0.0, 0, 0);
        total
    }

    #[test]
    fn another_cache_state_gives_no_time_left_until_this_run_s_pace_says() {
        for (warm, last) in [(false, true), (true, false)] {
            let mut total = after(warm, last);
            assert_eq!(total.left(0.03, 22_000), None);
            assert_eq!(total.left(0.4, 22_000), None);
            assert_eq!(total.left(0.6, 60_000), None);
            total.last.truncate(1);
            assert_eq!(total.left(0.6, 60_000), Some(40_000));
        }
    }

    #[test]
    fn this_run_s_pace_counts_over_the_last_run_s_times() {
        let total = after(true, true);
        assert_eq!(total.left(0.1, 6000), Some(54_000 + 22_000));
        assert_eq!(total.left(0.1, 30_000), None);
        assert_eq!(total.left(0.5, 60_000), Some(60_000 + 44_000));
        assert_eq!(total.left(1.0, 60_000), None);
    }
}

#[cfg(test)]
mod trial_tests {
    use super::*;

    #[test]
    fn a_trial_tells_phase_probe() {
        let heard = std::sync::Arc::new(Mutex::new(Vec::new()));
        let into = heard.clone();
        let me = std::thread::current().id();
        let _listening = listen(Box::new(move |s: &Status| {
            if std::thread::current().id() == me {
                lock(&into).push(s.phase.clone());
            }
        }));
        trial(|| tell(Status { text: "lint C001".into(), phase: "lint".into(), ..Default::default() }));
        assert_eq!(*lock(&heard), ["probe"]);
    }
}
