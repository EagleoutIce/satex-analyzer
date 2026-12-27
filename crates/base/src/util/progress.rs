//! Progress for long work: kernel builds, package caches, document analysis, lint rules.
//! On a terminal, stderr ends in rows redrawn in place: the whole command's bar ([`Total`]),
//! then each stage with its time ([`Step`]). The last stage shows what the run does now,
//! changed at most every [`DWELL_MS`]. A ticker thread redraws ten times a second, so the
//! clock and spinner move while the work is silent. Messages print above the rows.
//! Silent unless stderr is a terminal, so tests, pipes and the LSP see nothing.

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

/// What is drawn: the headline, the bar of the whole command, what each thread does now.
struct Bars {
    /// What each working thread does now; the first one's row stays when its work is done.
    now: Vec<(ThreadId, Detail)>,
    /// Lines for the whole run below its stages ([`headline`]).
    head: Option<Headline>,
    /// Whether the headline's full listing is up (`l`).
    open: bool,
    /// What the command works on, in front of the bar ([`title`]).
    title: String,
    total: Total,
    /// The file that keeps the stages' times for the next run on the same document.
    keep: Option<PathBuf>,
    /// What was loaded so far ([`packages_said`]).
    packages: String,
    /// The rows as last drawn, cut to the width.
    shown: Vec<String>,
    /// Whether the ticker may draw: from the first phase or bar to [`finish`].
    live: bool,
    /// Who has the terminal instead ([`hold`]): nothing is drawn, messages go there.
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

/// A thread's row: the text on screen since when (ms), and the text to follow it. Its further lines are the files
/// read inside the first line's file, from the outside in.
#[derive(Default)]
struct Detail {
    text: String,
    since: u64,
    next: Option<String>,
}

impl Detail {
    /// Shows `text` once the current one has been up for [`DWELL_MS`]: cached packages pass at 100/s.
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

/// The stages of a command, in order.
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub enum Stage {
    Kernel,
    /// A pass of the build over the document, from 1.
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

/// A stage of the command: when it began and ended (ms), the tokens it read, and why it runs.
#[derive(Clone, Debug)]
struct Step {
    stage: Stage,
    since: u64,
    end: Option<u64>,
    steps: u64,
    why: String,
}

/// What a kernel takes about, where none was timed yet.
const KERNEL_MS: f64 = 8000.0;

/// The most a bar shows before its run ends: full would say done.
pub const NOT_DONE: f64 = 0.99;

/// Progress from 0 to 1. The last run on the same document gives each stage's time. Without one,
/// the number of passes is unknown, so each stage takes a share of what is left. The bar never goes back.
struct Total {
    steps: Vec<Step>,
    /// The stages of the last run: (name, ms, tokens read).
    last: Vec<(String, u64, u64)>,
    /// Where the current stage began and ends, without a last run.
    part: (f64, f64),
    at: f64,
    /// What the screen shows: it follows `at` in small steps.
    shown: f64,
    /// Why the next pass is made ([`again`]).
    why: String,
    /// Whether this run's package caches, and the last run's, held nearly all: cold times say nothing of warm ones.
    warm: bool,
    last_warm: bool,
    /// When the command ends (ms), where that is known to a factor of two.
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

    /// The last run's stages and cache state, from its file.
    fn read(&mut self, kept: &str) {
        let (caches, last): (Vec<_>, Vec<_>) = kept.lines().filter_map(kept_time).partition(|l| l.0 == CACHES);
        (self.last, self.last_warm) = (last, caches.iter().all(|l| l.1 != 0));
    }

    fn begin(&mut self, stage: Stage, now: u64) {
        // Rules on the bare text, before any pass, are part of the start.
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

    /// Whether the document was run before. The kernel's time alone says nothing of it.
    fn timed(&self) -> bool {
        self.last.iter().any(|l| l.0 == "pass 1")
    }

    /// `share` of `stage` is done, after `steps` tokens of it.
    fn reach(&mut self, stage: Stage, share: f64, steps: u64, now: u64) {
        self.begin(stage, now);
        let before = self.steps.iter().rev().nth(1).filter(|s| matches!(s.stage, Stage::Pass(_))).map(|s| s.steps);
        let Some(step) = self.steps.last_mut().filter(|s| s.stage == stage) else { return };
        step.steps = step.steps.max(steps);
        let known = self.last.iter().find(|l| l.0 == stage.name());
        // Tokens are finer than a file position: the same pass last time, else the one before.
        // a warm run reads fewer tokens than a cold one
        let same = known.filter(|_| self.warm == self.last_warm);
        let like = same.map(|l| l.2).or(before).filter(|&n| n > 0 && stage != Stage::Rules);
        let share = match like {
            Some(n) => steps as f64 / n as f64,
            // A first kernel's files come one by one: what is left of them is unknown.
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

    /// The time left (ms) with `share` of the current stage done, or `None` where it may be off by more than a
    /// factor of two. Past a part of a stage its own pace counts: a fifth, half where the last run's caches were
    /// in another state (a cold stage is slowest at its start).
    fn left(&self, share: f64, now: u64) -> Option<u64> {
        let step = self.steps.last()?;
        let here = self.last.iter().position(|l| l.0 == step.stage.name())?;
        let (spent, was) = ((now - step.since) as f64, self.last[here].1.max(1) as f64);
        let alike = self.warm == self.last_warm;
        let own = share > if alike { 0.2 } else { 0.5 };
        let rest = match own {
            _ if share >= 1.0 => return None,
            true => spent * (1.0 - share) / share,
            // not yet twice as slow as the last run
            false if alike && spent <= 2.0 * was * share + 5000.0 => was * (1.0 - share),
            false => return None,
        };
        let later = self.last[here + 1..].iter().map(|l| l.1).sum::<u64>() as f64;
        let later = match alike {
            // at this run's pace
            true if own => later * spent / share / was,
            true => later,
            // unknown, so it must not matter
            false if later <= rest / 2.0 => later,
            false => return None,
        };
        Some((rest + later) as u64)
    }

    /// A tenth of a second later.
    fn tick(&mut self) {
        self.shown += (self.at - self.shown) * 0.3;
    }
}

/// Characters for the rows: geometric and box-drawing glyphs that DejaVu Sans Mono and Windows Terminal
/// have (a braille spinner showed an empty box in DejaVu), ASCII on the Linux console and non-UTF-8 locales.
/// Linux console, whose font has no circles, and where the locale is not UTF-8.
struct Glyphs {
    spin: &'static [&'static str],
    ok: &'static str,
    /// Before a file read inside the one above.
    sub: &'static str,
    /// A full cell, a half one and an empty one.
    cells: (&'static str, &'static str, &'static str),
}

fn glyphs() -> &'static Glyphs {
    static UTF8: Glyphs =
        Glyphs { spin: &["◐", "◓", "◑", "◒"], ok: "✓", sub: "└", cells: ("━", "╸", "─") };
    static ASCII: Glyphs = Glyphs { spin: &["|", "/", "-", "\\"], ok: "+", sub: "`-", cells: ("=", "-", "-") };
    static UNICODE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    // The wasm build has no terminal to ask.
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
/// The most files shown below the one that reads them.
const NESTED: usize = 5;
/// How long a row of what is done now stays at least.
const DWELL_MS: u64 = 400;
/// A command done sooner draws nothing: rows that flash by say nothing.
const QUIET_MS: u64 = 300;
/// Columns and rows of a terminal that does not say its size.
pub const SIZE: (usize, usize) = (80, 24);

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

/// Off when the output is meant for a program (`--format json` and the like).
static ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// The terminal is another writer's, a build's lines or the full screen's, until this drops.
pub struct Held(());

/// Takes the terminal for the caller, one writer at a time: messages go to `sink` meanwhile.
/// The rows return when the guard drops.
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

/// Shows no progress for the rest of the process.
pub fn disable() {
    ENABLED.store(false, Ordering::Relaxed);
}

fn active() -> bool {
    static PIPED: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| piped(std::io::stdout()));
    ENABLED.load(Ordering::Relaxed) && terminal(std::io::stderr()) && !*PIPED
}

/// Whether `stream` is a pipe: what reads it (a pager) may draw on the same terminal.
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

/// Whether `stream` is a terminal. Emscripten says yes for all, as its page prints line by line.
pub fn terminal(stream: impl IsTerminal) -> bool {
    stream.is_terminal() && !cfg!(target_os = "emscripten")
}

impl Bars {
    /// The rows to show: the bar, the stages, the headline, then each other thread, cut to `width`
    /// and at most `height` rows. A frame taller than the screen pushes rows into the scrollback,
    /// where later frames cannot overwrite them.
    fn rows(&self, (width, height): (usize, usize), now: u64) -> Vec<String> {
        if !self.live {
            return Vec::new();
        }
        let (dim, bold, good) = (SECONDARY, STRONG, SUCCESS);
        let spin = glyphs().spin[(now / 150) as usize % glyphs().spin.len()];
        // The bar keeps its columns in every frame, so the widest time left must fit beside it.
        let title = super::elide(&self.title, 28);
        let room = width.saturating_sub(title.width() + 40).clamp(8, 40);
        let gap = if title.is_empty() { "" } else { "  " };
        let left = self.total.eta.map_or(0, |end| end.saturating_sub(now));
        let left = match left >= 5000 {
            // Whole seconds: an estimate.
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
        // of a deep nest the innermost files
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
        // where the screen is low the bar and the last stages stay; an open listing takes all but two rows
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
        // the files read make room for the listing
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

    /// Redraws the rows so spinner, bar and clock move. Writes nothing after [`finish`].
    fn tick(&mut self, now: u64, out: &mut impl Write) {
        if self.live && now >= QUIET_MS {
            self.total.tick();
            self.now.iter_mut().for_each(|(_, d)| d.settle(now));
            self.draw(now, out, "");
        }
    }

    /// This thread does `text` now.
    fn say(&mut self, text: String) {
        let (me, now) = (std::thread::current().id(), now_ms());
        match self.now.iter_mut().find(|(id, _)| *id == me) {
            Some((_, row)) => row.say(text, now),
            None => self.now.push((me, Detail { text, since: now, next: None })),
        }
        self.start();
    }

    /// The lines kept when the command is done, if it took long enough: its time and each pass's.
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

    /// Prints `above` (kept lines), then the rows over the old ones, leaving the cursor after the last row.
    /// Writes nothing when there is nothing above and the rows are unchanged, so an idle frame never repaints.
    /// Each row overwrites its old one and clears only its rest, inside a synchronized update with the
    /// cursor hidden: the terminal never shows a half-drawn frame. A row is cut to the width: a wrapped one
    /// would leave the next frame a row short.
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

/// Columns and rows of the terminal.
fn size() -> (usize, usize) {
    terminal_size::terminal_size_of(std::io::stderr()).map_or(SIZE, |(w, h)| (w.0.into(), h.0.into()))
}

/// The columns of the terminal.
pub fn columns() -> usize {
    size().0
}

/// `1.2s`, `14s`, `1m 05s`: a time as a status line shows it.
fn span(ms: u64) -> String {
    match ms {
        0..10_000 => format!("{:.1}s", ms as f64 / 1000.0),
        10_000..60_000 => format!("{}s", ms / 1000),
        _ => format!("{}m {:02}s", ms / 60_000, ms / 1000 % 60),
    }
}

/// `  ✓ what  1.2s`: a finished step, the check green and the time dimmed.
fn ok(what: &str, ms: u64) -> String {
    let (dim, good) = (SECONDARY, SUCCESS);
    paint(&format!("  {good}{}{good:#} {what} {dim}{}{dim:#}", glyphs().ok, span(ms)))
}

/// The bytes that turn `shown` rows into `rows`, with `above` printed first.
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
    // Rows the last frame had and this one has not.
    frame.push_str(style::FRAME_CLOSE);
    frame
}

/// `line` cut to `width` visible columns. Escape sequences (colors, OSC 8
/// links) take no room and are kept whole.
fn fit(line: &str, width: usize) -> String {
    use unicode_width::UnicodeWidthChar;
    let mut out = String::with_capacity(line.len());
    let (mut used, mut chars) = (0, line.chars().peekable());
    while let Some(c) = chars.next() {
        if c == ESC {
            out.push(c);
            // CSI ends at a letter; OSC at BEL or ESC `\`.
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
            // Close any color and link the cut left open.
            out.push_str(style::RESET);
            break;
        }
        used += w;
        out.push(c);
    }
    out
}

/// `━━━╸────` of `n` cells for a share of 1, the filled ones green and the rest dimmed.
fn cells(share: f64, n: usize) -> String {
    let halves = (share.clamp(0.0, 1.0) * 2.0 * n as f64) as usize;
    let (full, half) = (halves / 2, halves % 2);
    let (on, part, off) = glyphs().cells;
    format!("{}{}{SECONDARY}{}{SECONDARY:#}", on.repeat(full), part.repeat(half), off.repeat(n - full - half))
}

/// The run does `text` now. Set it before each stretch of work without a bar, so the row stays true.
pub fn phase(text: &str) {
    if active() {
        lock(&BARS).say(text.to_string());
    }
}

/// The file the command works on, shown before the bar. `keep` holds the stage times: read for the estimate, written at the end.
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

/// Why no cache serves this run, where that is so from its start ([`cold`]).
static COLD: Mutex<Option<&'static str>> = Mutex::new(None);

/// No cache of this build stands yet, for the reason `why`.
pub fn cold(why: &'static str) {
    *lock(&COLD) = Some(why);
}

/// Beside the documents' times: the kernel's, which is none of one document.
const KERNEL_TIME: &str = "times-kernel.txt";

/// The line of that file with the run's cache state, in place of a stage's: 1 for warm.
const CACHES: &str = "caches";

/// A line of the file that keeps the stages' times: name, ms and tokens, separated by tabs.
fn kept_time(line: &str) -> Option<(String, u64, u64)> {
    let mut parts = line.split('\t');
    Some((parts.next()?.to_string(), parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// The build makes another pass, since these files changed.
pub fn again(files: &[String]) {
    if active() {
        let more = if files.len() > 2 { format!(" and {} more", files.len() - 2) } else { String::new() };
        lock(&BARS).total.why = format!("{}{more} changed", files[..files.len().min(2)].join(", "));
    }
}

impl Bars {
    /// The rows are live from here to [`finish`]; the ticker is there to redraw them.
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

/// Which run of the build the bars are of (latexmk's rounds), and at most how many.
static RUN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
static RUNS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

/// A package this process loaded: its place in the order of the loads, its name, and how long (ms) it was read where
/// no cache held it.
#[derive(Clone)]
struct Package {
    order: usize,
    name: String,
    read: Option<u64>,
}

/// Per cache file, so a package asked for again, or read in parts, stays one.
static PACKAGES: Mutex<BTreeMap<PathBuf, Package>> = Mutex::new(BTreeMap::new());

/// The package `name` of this cache file was served, or `read` in that time and stored.
pub fn package(cache: &Path, name: &str, read: Option<std::time::Duration>) {
    let mut packages = lock(&PACKAGES);
    let order = packages.len();
    let entry = packages.entry(cache.into()).or_insert_with(|| Package { order, name: name.into(), read: None });
    // a load is stored again at each pause (for a package inside it), each time with the time since it began
    entry.read = entry.read.max(read.map(|read| read.as_millis() as u64));
}

/// The packages whose cache files are in `dir`: (only served, read and stored).
pub fn packages(dir: &Path) -> (usize, usize) {
    let packages = lock(&PACKAGES);
    let here: Vec<_> = packages.iter().filter(|(cache, _)| cache.starts_with(dir)).collect();
    let read = here.iter().filter(|(_, p)| p.read.is_some()).count();
    (here.len() - read, read)
}

/// `12 of 15 cached: amsmath, tikz, …  3 new: siunitx 1.4s, …`: the first ones served, and those that took longest
/// to read. `why` says why none is served.
fn packages_said(mut packages: Vec<Package>, why: Option<&str>) -> String {
    /// Names of each kind: more is a list nobody reads while it grows.
    const NAMED: usize = 4;
    let dim = SECONDARY;
    packages.sort_by_key(|p| (std::cmp::Reverse(p.read), p.order));
    let named = |some: &[&Package]| {
        let named = some.iter().take(NAMED).map(|p| {
            let name = crate::util::one_line(p.name.without_sty());
            p.read.map_or(name.to_string(), |ms| format!("{name} {}", span(ms)))
        });
        let more = (some.len() > NAMED).then(|| "…".to_string());
        named.chain(more).collect::<Vec<String>>().join(", ")
    };
    let (new, served): (Vec<&Package>, Vec<&Package>) = packages.iter().partition(|p| p.read.is_some());
    if packages.is_empty() {
        return String::new();
    }
    let after = match why {
        _ if !served.is_empty() => format!(": {}", named(&served)),
        Some(why) => format!(" ({why})"),
        None => String::new(),
    };
    let (good, loud) = (SUCCESS, STRONG);
    let mut said = format!("{good}{} of {} cached{good:#}{dim}{after}{dim:#}", served.len(), packages.len());
    if !new.is_empty() {
        said += &format!("  {loud}{} new{loud:#}{dim}: {}{dim:#}", new.len(), named(&new));
    }
    paint(&said)
}

pub fn set_run(run: u32, runs: u32) {
    RUN.store(run, Ordering::Relaxed);
    RUNS.store(runs, Ordering::Relaxed);
}

/// The build's run going on.
pub fn run() -> u32 {
    RUN.load(Ordering::Relaxed)
}

/// Where the command stands: `share` of `stage` done, `text` now. `steps` are tokens read, `files` the open
/// files (name, path, line), each read by the one before it. `clock` is the time spent of `limits.seconds`, shown once half is gone.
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

/// What a cache build met on this thread: per file path (size, share read); a closed file counts whole. Also the last share, raw and shown.
type Met = (std::collections::HashMap<String, (u64, f64)>, (f64, f64));
thread_local! { static MET: std::cell::RefCell<Met> = Default::default(); }

/// Share of a cache build read, from the files `open` now as (path, read, all). latex.ltx inputs
/// expl3-code.tex a few percent in, which reads UnicodeData.txt via `\read` (expl3-code.tex:35859), so the
/// first file's share stands still for most of the build. Each file counts by its size on disk, a closed one
/// whole. The share only grows; a file met later adds to all, so what is left of the bar is for what is left
/// to read. A first file read less than before is a new build.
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

/// What the work is now, for the editor: `text` on the status bar, the rest in its hover.
#[derive(Clone, Default, PartialEq, serde::Serialize)]
pub struct Status {
    pub text: String,
    /// `format`, `package`, `preamble`, `document`, `lint` or `probe`.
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
    /// Lines the kernel and package caches stood for.
    #[serde(skip_serializing_if = "is_zero")]
    pub cached: u64,
    /// Characters of the job's file read, of all of them.
    #[serde(skip_serializing_if = "is_zero")]
    pub reached: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub total: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub ms: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub paths: u64,
    /// The command a probe calls, and who asked ([`because`]).
    #[serde(skip_serializing_if = "str::is_empty")]
    pub probe: String,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub why: String,
    /// The build's run, of at most `runs` ([`set_run`]): [`tell`] fills them.
    #[serde(skip_serializing_if = "is_zero")]
    pub run: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub runs: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// Hears the bar status where none is drawn (the language server, for the editor), each with what it heard last
/// and when.
type Listener = Box<dyn Fn(&Status) + Send>;
static LISTENERS: Mutex<Vec<(u64, Listener)>> = Mutex::new(Vec::new());

/// Hears for as long as it lives ([`listen`]).
#[must_use = "the listener stops when this is dropped"]
pub struct Listening(u64);

impl Drop for Listening {
    fn drop(&mut self) {
        lock(&LISTENERS).retain(|(id, ..)| *id != self.0);
    }
}

/// `listener` hears what the work is, at most twice a second, and an empty
/// status once it is idle, until the result is dropped. Listeners do not
/// displace each other: two servers in one process both hear.
pub fn listen(listener: Listener) -> Listening {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    lock(&LISTENERS).push((id, listener));
    Listening(id)
}

thread_local! {
    static TRIAL: std::cell::Cell<Option<()>> = const { std::cell::Cell::new(None) };
}

/// `f`, a question beside the document (a quick fix on trial): what it tells is phase `probe`, so no client takes it
/// for a new analysis of the text.
pub fn trial<T>(f: impl FnOnce() -> T) -> T {
    crate::util::slot::within(&TRIAL, Some(()), f).0
}

/// What the work is now, for the listeners ([`listen`]).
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

/// The work is done: the listener hears an empty status.
pub fn idle() {
    tell(Status::default());
}

thread_local! {
    static WHY: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

thread_local! {
    static DUE: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// Runs `f`, whose best parts are wanted by `due`: it leaves out what it can do without from then on ([`late`]).
pub fn due<T>(due: std::time::Instant, f: impl FnOnce() -> T) -> T {
    crate::util::slot::within(&DUE, Some(due), f).0
}

/// Whether [`due`] gives a time.
pub fn timed() -> bool {
    DUE.get().is_some()
}

/// Whether the time [`due`] gives is over.
pub fn late() -> bool {
    DUE.get().is_some_and(|due| due <= std::time::Instant::now())
}

/// What runs between two commands of a document's run on this thread.
pub type Pause = Box<dyn FnMut()>;

thread_local! {
    static PAUSE: std::cell::RefCell<Option<Pause>> = const { std::cell::RefCell::new(None) };
    /// When this thread last looked, and where: the caller of [`pause`] or [`pausing`].
    static LOOKED: std::cell::Cell<Option<(std::time::Instant, &'static std::panic::Location<'static>)>> =
        const { std::cell::Cell::new(None) };
    static LONGEST: std::cell::Cell<std::time::Duration> = const { std::cell::Cell::new(std::time::Duration::ZERO) };
}

/// Runs `f` with `pause` called between the runs' commands, where the LSP answers from its last analysis.
#[track_caller]
pub fn pausing<T>(pause: Pause, f: impl FnOnce() -> T) -> T {
    let _restore = Restore(PAUSE.replace(Some(pause)));
    // the caller looked itself until here
    LOOKED.set(Some((std::time::Instant::now(), std::panic::Location::caller())));
    f()
}

/// `cell`'s value, made by `f` if empty. `f` may pause, and a request answered there may make it too: the first wins.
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

/// Most ms of work between two pauses: what a request waits during a run
/// (`lsp.pause_ms`, set by the server; until then at every look).
static PAUSE_EVERY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Whether a stretch of [`STRETCH`] or more without a pause is noted (the server's `-vv`).
static NOTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Work without a pause a typist feels.
const STRETCH: std::time::Duration = std::time::Duration::from_millis(100);

/// Sets [`PAUSE_EVERY`], and whether long stretches without a pause are noted.
pub fn pause_every(ms: u64, noted: bool) {
    PAUSE_EVERY.store(ms, Ordering::Relaxed);
    NOTED.store(noted, Ordering::Relaxed);
}

/// Work on this thread may stop here for a moment: between two commands of a run, two rules of a lint, every few
/// steps of a long command. The pause runs once [`PAUSE_EVERY`] has passed since the last, so the clock alone
/// decides and a caller asks as often as it likes: a count of calls waits as long as the calls are slow.
#[track_caller]
pub fn pause() {
    if PAUSE.with_borrow(Option::is_none) {
        return;
    }
    let (now, last) = (std::time::Instant::now(), LOOKED.get());
    let every = std::time::Duration::from_millis(PAUSE_EVERY.load(Ordering::Relaxed));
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

/// The longest work between two pauses on this thread so far.
pub fn longest_stretch() -> std::time::Duration {
    LONGEST.get()
}

/// Times of parts of some work, written as one note (`satex: <what>: a 0.01s, …`) on drop at `-vv`.
pub struct Laps(Option<(std::time::Instant, String)>);

impl Laps {
    pub fn new(on: bool, what: &str) -> Self {
        Laps(on.then(|| (std::time::Instant::now(), format!("satex: {what}:"))))
    }

    /// The time since the last lap went to `what`.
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

/// Runs `f` with `why` added to what this thread's work is for.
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

/// What this thread's work is for, outermost first.
pub fn why() -> String {
    WHY.with_borrow(|w| w.join(": "))
}

/// Print a message above the bars, which are drawn again below it.
pub fn message(args: std::fmt::Arguments) {
    let text = args.to_string();
    // satex's own lines: a block of several is styled already
    let text = if text.starts_with("satex: ") { crate::util::message_text(&text) } else { text };
    // the lock is free again before the sink writes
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

/// On a terminal, a `satex: ` line (diagnostic, warning) loses its prefix, gets the margin and is dimmed. Other lines are already styled.
fn quiet(text: &str) -> String {
    let dim = Style::new().dimmed();
    let line = |l: &str| match l.strip_prefix("satex: ") {
        Some(rest) => paint(&wrap(&format!("  {dim}{rest}{dim:#}"), size().0.saturating_sub(1).max(40), "    ")),
        None => l.to_string(),
    };
    text.lines().map(line).collect::<Vec<_>>().join("\n")
}

/// `line` broken at spaces to `width` visible columns (escape sequences take none), each row
/// after the first starting with `hang`. A word wider than a row is left whole.
pub fn wrap(line: &str, width: usize, hang: &str) -> String {
    let visible = |s: &str| anstream::adapter::strip_str(s).to_string().width();
    // the margin of the line stays on its first row only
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

/// What stands below the stages: `short`, and `full` while the listing is open (`l`), one finding a line.
#[derive(Default)]
pub struct Headline {
    pub short: String,
    pub full: String,
}

/// `head` below the stages until [`finish`]; `None` takes it away.
pub fn headline(head: Option<Headline>) {
    if !active() {
        return;
    }
    let mut bars = lock(&BARS);
    bars.head = head.map(|h| Headline { short: paint(&h.short), full: paint(&h.full) });
    bars.start();
}

/// Findings shown while the run goes on: `head` below the stages, its full listing opened and closed by `l`.
/// `None` where keys cannot be read: the caller prints the listing. Keys are read until the guard drops.
pub fn findings(head: Option<Headline>) -> Option<super::keys::Keys> {
    // a pager at the other end of the output reads the keys itself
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
    /// Opens or closes the listing, in place.
    fn toggle(&mut self, now: u64, out: &mut impl Write) {
        if self.head.is_some() {
            self.open = !self.open;
            self.draw(now, out, "");
        }
    }
}

/// `text` as standard error shows it.
pub fn paint(text: &str) -> String {
    let mut out = Vec::new();
    let _ = write!(anstream::AutoStream::new(&mut out, anstream::stderr().current_choice()), "{text}");
    String::from_utf8_lossy(&out).into_owned()
}

/// The run is over: the headline and every bar go.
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

/// A long step starts: on a terminal the row shows `what` and `why` until [`done`]; elsewhere a line with
/// `satex:` dimmed, `what` bold, `why` plain, `hint` dimmed (styles only where stderr takes them).
pub fn step(what: &str, why: &str, hint: &str) {
    if active() && lock(&BARS).held.is_none() {
        return phase(&format!("{what} · {hint} · {why}"));
    }
    let (dim, bold) = (SECONDARY, STRONG);
    let line = format!("{dim}satex:{dim:#} {bold}{what}{bold:#}: {why} {dim}({hint}){dim:#}");
    message(format_args!("{}", paint(&line)));
}

/// A block of one-time work done, kept above the bars on a terminal:
/// `  ✓ cached package tikz 14.2s`. Silent elsewhere, as the bars.
pub fn done(what: &str, took: std::time::Duration) {
    if !active() {
        return;
    }
    message(format_args!("{}", ok(what, took.as_millis() as u64)));
}

/// `eprintln!` that keeps the progress bars below what it prints.
#[macro_export]
macro_rules! note {
    ($($arg:tt)*) => {
        $crate::util::progress::message(format_args!($($arg)*))
    };
}
pub use crate::note;

/// This thread's work is done: its row goes, unless it is the only one.
pub fn clear() {
    if !active() {
        return;
    }
    let (me, mut bars) = (std::thread::current().id(), lock(&BARS));
    if bars.now.len() > 1 {
        bars.now.retain(|(id, _)| *id != me);
    }
}

/// `n` in thousands (`k`), millions (`M`) or billions (`B`), one decimal: `1.2B`.
/// What rounds up to a thousand of a unit is one of the next.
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

    /// Bug: one kind of pause came every 64th call only, so calls that were slow each (a top-level command, a probe)
    /// held a completion back for most of a second.
    #[test]
    fn a_pause_is_due_by_the_clock_not_by_the_count_of_calls() {
        use std::{cell::Cell, rc::Rc, time::Duration};
        let looks = Rc::new(Cell::new(0));
        let seen = looks.clone();
        super::pausing(Box::new(move || seen.set(seen.get() + 1)), || {
            // longer apart than `lsp.pause_ms` in any test of this process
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
        // none is installed: nothing runs
        super::pause();
        assert_eq!(looks.get(), 6);
    }

    /// Pins the server telling idle through a lint seconds long, so a test took the session for done.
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

    /// The bar of a command as its stages go on: (stage, share, tokens) at each second.
    fn course(total: &mut Total, steps: &[(Stage, f64, u64)]) -> Vec<f64> {
        let at = |(i, &(stage, share, n)): (usize, &(Stage, f64, u64))| {
            total.reach(stage, share, n, 1000 * (i as u64 + 1));
            total.at
        };
        steps.iter().enumerate().map(at).collect()
    }

    /// The whole-command bar never goes back and is not full before the end, even when more passes than expected
    /// come. The old per-file bars jumped: 4 %, 99 %, 22 %, 89 % in three seconds.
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

    /// With the last run's times the bar says the share of the time: one second into a pass that
    /// took 4 s with 4 s to follow is an eighth. Without it the passes to come were guessed.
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

    /// A first kernel goes by the clock, a known one by tokens. Its files come one by one, and the first is tiny:
    /// the bar stood at 42 % after a second of ten.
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

    /// Time left comes from the document's own last run only. Bug pinned: the kernel's time alone gave
    /// "about 5.4s left" for a first run, from a share that is no share of time.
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

    /// The bar row fits the terminal with its longest time left. Bug pinned: at 80 columns the bar took the
    /// room and "about 12s left" was cut.
    #[test]
    fn the_time_left_is_not_cut() {
        for width in [60, 80, 110] {
            let mut bars = bars(&["a"]);
            bars.total.eta = Some(59_000 + 924_000);
            let row = &bars.rows((width, 24), 59_000)[0];
            assert!(row.contains("about 15m 24s left"), "{width}: {row:?}");
        }
    }

    /// Each stage has a row: finished passes with their time, the current one with why it runs and what it reads.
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

    /// Below the last stage stand the files read inside its file, each further in than the one that reads it. On a low
    /// screen the innermost stay.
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

    /// A thread's text changes on screen at most every [`super::DWELL_MS`]; the last text is never lost
    /// (cached packages flickered at ten a second).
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

    /// A frame already on screen is not written again: repainting at 10 Hz flickered on terminals without synchronized updates.
    #[test]
    fn an_unchanged_frame_writes_nothing() {
        let (mut bars, mut out) = (bars(&["a"]), Vec::new());
        bars.draw(1000, &mut out, "");
        assert!(!out.is_empty());
        out.clear();
        bars.draw(1000, &mut out, "");
        assert!(out.is_empty());
    }

    /// A message and the rows below are one update overwriting the old rows in place. Erasing and redrawing
    /// in two writes showed a blank frame in between.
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

    /// A frame has no more rows than the screen: on a low one, headline, bar and last stages stay. One row more
    /// scrolled the headline into the unreachable scrollback.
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

    /// A pipe is not a terminal: with `satex lint | less` the rows were drawn over the pager.
    #[cfg(unix)]
    #[test]
    fn a_pipe_is_told_from_a_file() {
        let (_read, write) = std::io::pipe().unwrap();
        assert!(super::piped(&write));
        assert!(!super::piped(std::fs::File::open("/dev/null").unwrap()));
    }

    /// Before the first stage, the row under the bar says what the run does, so a silent start is not blank.
    #[test]
    fn a_phase_shows_before_the_first_stage() {
        let rows = bars(&["loading the kernel"]).rows(super::SIZE, 0);
        assert!(rows.len() == 2 && rows[1].contains("loading the kernel"), "{rows:?}");
    }

    /// Bar and percentage keep their columns in every frame, whatever the text read: a line number in front pushed them back and forth.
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

    /// After `finish` the ticker draws nothing, so no row stands between the verdict and the prompt.
    /// Nor before a run has taken long enough to notice.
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

    /// A diagnostic on a terminal loses its `satex: ` prefix, gets the margin, and wraps at words under a
    /// deeper margin. The old line broke at the screen's edge with no margin. Other (styled) lines pass unchanged.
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

    /// A long summary line breaks at a space, not inside a word; later rows get a deeper margin, and color
    /// escapes take no width. It once broke inside `limit-reached`.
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

    /// A bar is as wide as asked in cells, whatever the percentage, so rows do not jitter.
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

    /// The row of loaded packages counts and names both kinds, the slowest read first, and stays short with many.
    #[test]
    fn loaded_packages_are_counted_and_named() {
        let load = |order: usize, name: &str, read| super::Package { order, name: name.into(), read };
        assert_eq!(super::packages_said(Vec::new(), None), "");
        let few = vec![load(0, "one.sty", None), load(1, "quick", Some(200)), load(2, "slow.sty", Some(1400))];
        let said = super::packages_said(few, None);
        let said = anstream::adapter::strip_str(&said).to_string();
        let at = |t: &str| said.find(t).unwrap_or_else(|| panic!("no {t} in {said}"));
        assert!(
            at("1 of 3 cached") < at("2 new") && at("2 new") < at("slow 1.4s") && at("slow") < at("quick"),
            "{said}"
        );
        assert!(said.contains("one") && !said.contains(".sty"), "{said}");
        let many = super::packages_said((0..99).map(|n| load(n, &format!("p{n}"), None)).collect(), None);
        assert!(many.contains("99 of 99 cached") && many.contains("p0") && !many.contains("p50"), "{many}");
    }

    /// A cache build's share counts every file met, data files read by `\read` too: the kernel's first file
    /// stood at 5 % while expl3 read UnicodeData.txt for a minute. The share never goes back; a new build of
    /// the same first file starts at its share.
    #[test]
    fn a_cache_build_share_counts_the_files_met_and_only_grows() {
        let f = |p: &str, r, a| (format!("/nonexistent/{p}"), r, a);
        let share = super::share;
        assert_eq!(share(&[f("latex.ltx", 50, 1000)]), 0.05);
        // expl3 met: the share is held, not dropped to 50 / 11000
        assert_eq!(share(&[f("latex.ltx", 50, 1000), f("expl3.tex", 0, 10000)]), 0.05);
        let reading = share(&[f("latex.ltx", 50, 1000), f("expl3.tex", 9000, 10000), f("data.txt", 1000, 4000)]);
        let read = share(&[f("latex.ltx", 50, 1000), f("expl3.tex", 9000, 10000), f("data.txt", 3000, 4000)]);
        assert!(0.05 < reading && reading < read && read < 1.0, "{reading} {read}");
        // expl3 and the data file closed: read whole
        assert!(share(&[f("latex.ltx", 900, 1000)]) > 0.95);
        assert_eq!(share(&[f("latex.ltx", 10, 1000)]), 0.01, "a new build");
    }

    /// Columns are what the terminal shows: a wide character takes two, a link's address none.
    #[test]
    fn wrapping_counts_columns() {
        let out = super::wrap(&"汉字汉字 ".repeat(8), 20, "  ");
        assert!(out.lines().all(|l| l.width() < 20), "{out}");
        let line = "see \x1b]8;;file:///home/someone/thesis/chapters/one.tex\x1b\\one.tex:3\x1b]8;;\x1b\\ ok";
        assert_eq!(super::wrap(line, 40, "  "), line);
    }

    /// A count just below the next unit is said in that unit, never as a thousand of the smaller one.
    #[test]
    fn a_count_never_says_a_thousand_of_a_unit() {
        let said = [999, 1000, 999_949, 999_950, 999_949_999, 999_950_000].map(super::compact);
        assert_eq!(said, ["999", "1k", "999.9k", "1M", "999.9M", "1B"]);
    }

    /// The time left stays on screen beside a title of wide characters, as beside a Latin one.
    #[test]
    fn a_wide_title_does_not_cut_the_time_left() {
        for title in ["a", "汉"].map(|c| c.repeat(40)) {
            let total = Total { eta: Some(983_000), ..Total::NEW };
            let bars = Bars { title, total, ..bars(&[]) };
            let row = &bars.rows((80, 24), 59_000)[0];
            assert!(row.contains("left"), "{row:?}");
        }
    }

    /// Bug: `0 cached` was left out, so a run of a new build said only `98 new`.
    #[test]
    fn a_run_with_nothing_cached_says_so_and_why() {
        let read = |order| super::Package { order, name: format!("p{order}"), read: Some(10) };
        let said = super::packages_said((0..98).map(read).collect(), Some("first run of this satex build"));
        let said = anstream::adapter::strip_str(&said).to_string();
        assert!(said.starts_with("0 of 98 cached (first run of this satex build)  98 new: p0"), "{said}");
    }

    /// Bug: a load stored again at each pause added its time since it began each time: `thesis 2m 08s` after 22 s.
    #[test]
    fn a_package_stored_again_keeps_one_time() {
        let cache = std::path::Path::new("/nonexistent-stored-again/thesis");
        for seconds in [5, 12, 21] {
            super::package(cache, "thesis", Some(std::time::Duration::from_secs(seconds)));
        }
        super::package(cache, "thesis", None);
        assert_eq!(super::lock(&super::PACKAGES)[cache].read, Some(21_000));
    }

    /// `l` opens the listing in place and closes it again, and what is open follows new findings. Bug: each
    /// press printed the findings once more.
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

    /// An open listing longer than the screen shows what fits and counts the rest, at every size.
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

    /// The last run: two passes and the rules, 60 s, 20 s and 2 s, with warm caches.
    fn after(warm: bool, last_warm: bool) -> Total {
        let mut total = Total { warm, ..Total::NEW };
        let kept =
            format!("pass 1\t60000\t100\npass 2\t20000\t100\nrules\t2000\t0\ncaches\t{}\t0\n", u8::from(last_warm));
        total.read(&kept);
        assert_eq!((total.last.len(), total.last_warm), (3, last_warm));
        total.reach(Stage::Pass(1), 0.0, 0, 0);
        total
    }

    /// Bug: a run whose caches were in another state than the last one's was estimated from its times.
    #[test]
    fn another_cache_state_gives_no_time_left_until_this_run_s_pace_says() {
        for (warm, last) in [(false, true), (true, false)] {
            let mut total = after(warm, last);
            assert_eq!(total.left(0.03, 22_000), None);
            assert_eq!(total.left(0.4, 22_000), None);
            // later stages would matter: unknown
            assert_eq!(total.left(0.6, 60_000), None);
            total.last.truncate(1);
            assert_eq!(total.left(0.6, 60_000), Some(40_000));
        }
    }

    /// The same cache state: the last run's times, then this run's pace for the stage and those to come. A run
    /// more than twice as slow says nothing until its pace is known.
    #[test]
    fn this_run_s_pace_counts_over_the_last_run_s_times() {
        let total = after(true, true);
        assert_eq!(total.left(0.1, 6000), Some(54_000 + 22_000));
        assert_eq!(total.left(0.1, 30_000), None);
        // twice as slow: 60 s of this stage, 44 s for the rest
        assert_eq!(total.left(0.5, 60_000), Some(60_000 + 44_000));
        assert_eq!(total.left(1.0, 60_000), None);
    }
}

#[cfg(test)]
mod trial_tests {
    use super::*;

    /// A trial's status said `lint`: a client took it for a new analysis and hid the findings, for ever.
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
