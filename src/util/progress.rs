//! Progress for long work: building a kernel, caching packages, analyzing a document,
//! checking the rules. On a terminal stderr ends in rows redrawn in place: the bar
//! of the whole command, which only grows ([`Total`]), and under it each stage of it with its
//! time ([`Step`]), the last one with what the run does now, changed at most every [`DWELL_MS`]. A ticker thread draws
//! ten times a second, so clock and spinner move while the work is silent. Messages print
//! above the rows. One writer draws all of it, and only rows that changed. Silent unless
//! stderr is a terminal, so tests, pipes and the LSP see nothing.

use anstyle::{AnsiColor, Style};
use std::collections::BTreeMap;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::ThreadId;

/// What is drawn: the headline, the bar of the whole command, what each thread does now.
struct Bars {
    /// What each working thread does now; the first one's row stays when its work is done.
    now: Vec<(ThreadId, Detail)>,
    /// Lines for the whole run below its stages ([`headline`]).
    head: Option<String>,
    /// What the command works on, in front of the bar ([`title`]).
    title: String,
    total: Total,
    /// The file that keeps the stages' times for the next run on the same document.
    keep: Option<PathBuf>,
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
    title: String::new(),
    total: Total::NEW,
    keep: None,
    shown: Vec::new(),
    live: false,
    held: None,
});

/// A row of what a thread does: the text on the screen since when (ms), and the one to follow it.
#[derive(Default)]
struct Detail {
    text: String,
    since: u64,
    next: Option<String>,
}

impl Detail {
    /// The row shows `text` once the one it shows was there for [`DWELL_MS`]: packages served
    /// from caches go by at a hundred a second.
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

/// How far the command is, from 0 to 1. The last run on the same document says how long each
/// stage takes. Without one, how many passes come is not known, so each stage takes a part of
/// what is left when it starts. Either way the bar never goes back and is full only at the end.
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
}

impl Total {
    const NEW: Total =
        Total { steps: Vec::new(), last: Vec::new(), part: (0.0, 0.0), at: 0.0, shown: 0.0, why: String::new() };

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
        // Tokens say more than a place in the main file: the same pass last time, else the pass before.
        let like = known.map(|l| l.2).or(before).filter(|&n| n > 0 && stage != Stage::Rules);
        let share = match like {
            Some(n) => steps as f64 / n as f64,
            // the files of a first kernel are met one by one: what is left of them is not known
            None if stage == Stage::Kernel => 1.0 - (-((now - step.since) as f64) / KERNEL_MS).exp(),
            None => share,
        };
        let share = share.clamp(0.0, 1.0);
        let at = match known {
            Some(_) if self.timed() => {
                let left = self.left(share, now).unwrap_or(0) as f64;
                now as f64 / (now as f64 + left).max(1.0)
            }
            _ => self.part.0 + (self.part.1 - self.part.0) * share,
        };
        self.at = self.at.max(at.min(0.99));
    }

    /// The time left (ms) with `share` of the current stage done, where the last run had this stage.
    fn left(&self, share: f64, now: u64) -> Option<u64> {
        let step = self.steps.last()?;
        let here = self.last.iter().position(|l| l.0 == step.stage.name())?;
        let spent = now - step.since;
        // past a fifth of the stage its own pace counts, not the last run's
        let rest =
            if share > 0.2 { spent as f64 * (1.0 - share) / share } else { self.last[here].1 as f64 * (1.0 - share) };
        Some(rest as u64 + self.last[here + 1..].iter().map(|l| l.1).sum::<u64>())
    }

    /// A tenth of a second later.
    fn tick(&mut self) {
        self.shown += (self.at - self.shown) * 0.3;
    }
}

/// The characters the rows draw with: geometric and box-drawing characters that DejaVu Sans Mono
/// and Windows Terminal have (a braille spinner showed an empty box in DejaVu), and ASCII on the
/// Linux console, whose font has no circles, and where the locale is not UTF-8.
struct Glyphs {
    spin: &'static [&'static str],
    ok: &'static str,
    /// A full cell, a half one and an empty one.
    cells: (&'static str, &'static str, &'static str),
}

fn glyphs() -> &'static Glyphs {
    static UTF8: Glyphs = Glyphs { spin: &["◐", "◓", "◑", "◒"], ok: "✓", cells: ("━", "╸", "─") };
    static ASCII: Glyphs = Glyphs { spin: &["|", "/", "-", "\\"], ok: "+", cells: ("=", "-", "-") };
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
/// How long a row of what is done now stays at least.
const DWELL_MS: u64 = 400;
/// A command done sooner draws nothing: rows that flash by say nothing.
const QUIET_MS: u64 = 300;
/// Columns and rows of a terminal that does not say its size.
const SIZE: (usize, usize) = (80, 24);

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

/// Off when the output is meant for a program (`--format json` and the like).
static ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// The terminal is another writer's, a build's lines or the full screen's, until this drops.
pub struct Held(());

/// Takes the rows off the terminal and hands it to the caller: one writer at a time. Messages go
/// to `sink` meanwhile. The rows come back when the guard drops and the work goes on.
pub fn hold(sink: fn(&str)) -> Held {
    let mut bars = lock();
    if active() && !bars.shown.is_empty() {
        let _ = std::io::stderr().lock().write_all(frame(bars.shown.len(), "", &[]).as_bytes());
    }
    bars.shown.clear();
    bars.held = Some(sink);
    Held(())
}

impl Drop for Held {
    fn drop(&mut self) {
        lock().held = None;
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

/// Whether `stream` is a terminal. Emscripten says every standard stream
/// is, also where a page prints the lines one by one.
pub fn terminal(stream: impl IsTerminal) -> bool {
    stream.is_terminal() && !cfg!(target_os = "emscripten")
}

impl Bars {
    /// The rows to show: the bar of the whole command, its stages, the headline, then what each
    /// further thread does, each cut to `width`, and no more than `height` of them. A frame taller
    /// than the screen pushes its first rows into the scrollback, where the next frame cannot
    /// overwrite them: each would stay there for good.
    fn rows(&self, (width, height): (usize, usize), now: u64) -> Vec<String> {
        if !self.live {
            return Vec::new();
        }
        let (dim, bold) = (Style::new().dimmed(), Style::new().bold());
        let [cyan, good] = [AnsiColor::Cyan, AnsiColor::Green].map(|c| Style::new().fg_color(Some(c.into())));
        let spin = glyphs().spin[(now / 150) as usize % glyphs().spin.len()];
        // the bar starts and ends at the same columns in every frame, and the widest time left beside it fits
        let title: String = self.title.chars().take(28).collect();
        let room = width.saturating_sub(title.chars().count() + 40).clamp(8, 40);
        let gap = if title.is_empty() { "" } else { "  " };
        let share = self.total.shown.max(0.001);
        let left = (now as f64 * (1.0 - share) / share) as u64;
        let left = match self.total.timed() && self.total.shown >= 0.05 && left >= 5000 {
            // whole seconds: it is an estimate
            true if left < 60_000 => format!(" · about {}s left", left / 1000),
            true => format!(" · about {} left", span(left)),
            false => String::new(),
        };
        let bar = paint(&format!(
            "  {cyan}{spin}{cyan:#} {bold}{title}{bold:#}{gap}{} {:>3}%  {dim}{}{left}{dim:#}",
            cells(self.total.shown, room),
            (self.total.shown * 100.0) as usize,
            span(now)
        ));
        let mut doing = self.now.iter().map(|(_, d)| d.text.as_str());
        let first = doing.next().unwrap_or_default();
        let steps = self.total.steps.iter().map(|s| {
            let (mark, color) = if s.end.is_some() { (glyphs().ok, good) } else { (spin, cyan) };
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
        // where the screen is low the bar and the last stages stay
        let head: Vec<String> = self.head.iter().flat_map(|h| h.lines()).take(height / 2).map(String::from).collect();
        let room = height.max(1).saturating_sub(1 + head.len());
        let from = steps.len().saturating_sub(room);
        let threads = doing.map(|t| paint(&format!("      {dim}{t}{dim:#}")));
        std::iter::once(bar)
            .chain(steps.into_iter().skip(from))
            .chain(head)
            .chain(threads)
            .take(height.max(1))
            .map(|line| fit(&line, width.saturating_sub(1)))
            .collect()
    }

    /// What the ticker does: the rows again, so spinner, bar and clock move, only while the rows
    /// are live. After [`finish`] it writes nothing.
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

    /// The lines that stay when the command is done, if it took long enough to notice: its time and
    /// that of each pass.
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
        format!("{}{each}\n", ok(&format!("analyzed {}", self.title), now))
    }

    /// Prints `above` (lines that stay) and then the rows over the old ones,
    /// leaving the cursor at the end of the last row. Nothing is written when
    /// there is nothing above and the rows are those shown, so an unchanged
    /// frame never repaints. Each row overwrites its old one in place and
    /// clears only its rest, inside a synchronized update with the cursor
    /// hidden: the terminal never shows a half-drawn or empty frame. A row is
    /// cut to the terminal's width: one that wrapped would leave the next
    /// frame one row short.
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
    let (dim, good) = (Style::new().dimmed(), Style::new().fg_color(Some(AnsiColor::Green.into())));
    paint(&format!("  {good}{}{good:#} {what} {dim}{}{dim:#}", glyphs().ok, span(ms)))
}

/// The bytes that turn `shown` rows into `rows`, with `above` printed first.
fn frame(shown: usize, above: &str, rows: &[String]) -> String {
    let mut frame = String::from("\x1b[?2026h\x1b[?25l");
    if shown > 1 {
        frame.push_str(&format!("\x1b[{}A", shown - 1));
    }
    if shown > 0 {
        frame.push('\r');
    }
    for line in above.lines() {
        frame.push_str(line);
        frame.push_str("\x1b[K\n");
    }
    // Wrapping off while the rows are drawn (DECAWM): where the width was
    // misreported, a long row is clipped at the margin instead of wrapping
    // onto a row the next frame does not reach.
    frame.push_str("\x1b[?7l");
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            frame.push('\n');
        }
        frame.push_str(row);
        frame.push_str("\x1b[K");
    }
    // Rows the last frame had and this one has not.
    frame.push_str("\x1b[J\x1b[?7h\x1b[?25h\x1b[?2026l");
    frame
}

/// `line` cut to `width` visible columns. Escape sequences (colors, OSC 8
/// links) take no room and are kept whole.
fn fit(line: &str, width: usize) -> String {
    use unicode_width::UnicodeWidthChar;
    let mut out = String::with_capacity(line.len());
    let (mut used, mut chars) = (0, line.chars().peekable());
    while let Some(c) = chars.next() {
        if c == '\x1b' {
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
                        if c == '\x07' || (c == '\x1b' && chars.peek() == Some(&'\\')) {
                            if c == '\x1b' {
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
            out.push_str("\x1b[0m\x1b]8;;\x1b\\");
            break;
        }
        used += w;
        out.push(c);
    }
    out
}

fn lock() -> std::sync::MutexGuard<'static, Bars> {
    BARS.lock().unwrap_or_else(|e| e.into_inner())
}

/// `━━━╸────` of `n` cells for a share of 1, the filled ones green and the rest dimmed.
fn cells(share: f64, n: usize) -> String {
    let halves = (share.clamp(0.0, 1.0) * 2.0 * n as f64) as usize;
    let (full, half) = (halves / 2, halves % 2);
    let (dim, done) = (Style::new().dimmed(), Style::new().fg_color(Some(AnsiColor::Green.into())));
    let (on, part, off) = glyphs().cells;
    format!("{done}{}{}{done:#}{dim}{}{dim:#}", on.repeat(full), part.repeat(half), off.repeat(n - full - half))
}

/// The run does `text` now. Say it before every stretch of work that draws no bar, so the row
/// under the bar is true.
pub fn phase(text: &str) {
    if active() {
        lock().say(text.to_string());
    }
}

/// The command works on the file `name`, said in front of the bar. `keep` is the file that holds
/// what its stages took last time, read for the estimate and written at the end.
pub fn title(name: &str, keep: Option<PathBuf>) {
    if !active() {
        return;
    }
    let mut bars = lock();
    (bars.title, bars.keep) = (name.to_string(), keep);
    let read = |at: PathBuf| std::fs::read_to_string(at).unwrap_or_default();
    let kept = bars.keep.iter().map(|at| read(at.with_file_name(KERNEL_TIME)) + &read(at.clone())).collect::<String>();
    bars.total.last = kept.lines().filter_map(kept_time).collect();
}

/// Beside the documents' times: the kernel's, which is none of one document.
const KERNEL_TIME: &str = "times-kernel.txt";

/// A line of the file that keeps the stages' times: name, ms and tokens, separated by tabs.
fn kept_time(line: &str) -> Option<(String, u64, u64)> {
    let mut parts = line.split('\t');
    Some((parts.next()?.to_string(), parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// The build makes another pass, since these files changed.
pub fn again(files: &[String]) {
    if active() {
        let more = if files.len() > 2 { format!(" and {} more", files.len() - 2) } else { String::new() };
        lock().total.why = format!("{}{more} changed", files[..files.len().min(2)].join(", "));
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
                    lock().tick(now_ms(), &mut std::io::stderr().lock());
                }
            });
        });
    }
}

/// Which run of the build the bars are of (latexmk's rounds), and at most how many.
static RUN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
static RUNS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

/// The packages this process loaded, by cache file: whether it read the package and stored it
/// (true), or only found it stored. A package asked for again, or read in parts, stays one.
static PACKAGES: Mutex<BTreeMap<PathBuf, bool>> = Mutex::new(BTreeMap::new());

/// The package of this cache file was served, with `read` also read and stored: the bar counts it.
pub fn package(cache: &Path, read: bool) {
    *PACKAGES.lock().unwrap_or_else(|e| e.into_inner()).entry(cache.into()).or_default() |= read;
}

/// The packages whose cache files are in `dir`: (only served, read and stored).
pub fn packages(dir: &Path) -> (usize, usize) {
    let packages = PACKAGES.lock().unwrap_or_else(|e| e.into_inner());
    let here = packages.iter().filter(|(cache, _)| cache.starts_with(dir));
    here.fold((0, 0), |(served, read), (_, new)| if *new { (served, read + 1) } else { (served + 1, read) })
}

/// What the row says of [`packages`].
fn packages_said((served, read): (usize, usize)) -> String {
    let all = served + read;
    let plural = if all == 1 { "package" } else { "packages" };
    match (all, read) {
        (0, _) => String::new(),
        (_, 0) => format!("{all} {plural}"),
        _ => format!("{all} {plural}, {read} new"),
    }
}

pub fn set_run(run: u32, runs: u32) {
    RUN.store(run, Ordering::Relaxed);
    RUNS.store(runs, Ordering::Relaxed);
}

/// The build's run going on.
pub fn run() -> u32 {
    RUN.load(Ordering::Relaxed)
}

/// Where the command stands: `share` of `stage` is done, and the thread does `text` now. `steps`
/// are the tokens the run read, `file` the one being read: its name, path and line. `clock` is
/// the time spent of `limits.seconds`, said once half of it is gone.
pub fn bar(
    stage: Stage,
    share: f64,
    text: &str,
    steps: u64,
    file: Option<(&str, &str, u32)>,
    clock: Option<(u64, u64)>,
) {
    if !active() {
        return;
    }
    let mut said = vec![text.to_string()];
    said.extend(file.map(|(name, path, line)| {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
        format!("\x1b]8;;{}\x1b\\{name}:{line}\x1b]8;;\x1b\\", crate::util::url::file_url(&path))
    }));
    if stage == Stage::Pass(1) {
        said.push(packages_said(packages(Path::new(""))));
    }
    said.extend(clock.filter(|&(s, limit)| s * 2 > limit).map(|(s, limit)| format!("{s}s of {limit}s limit")));
    said.retain(|s| !s.is_empty());
    let mut bars = lock();
    bars.total.reach(stage, share, steps, now_ms());
    bars.say(said.join(" · "));
}

/// What a cache build met so far on this thread: each file by path as (its size, the share read),
/// a closed one read whole, and the share read last, as it is and as shown.
type Met = (std::collections::HashMap<String, (u64, f64)>, (f64, f64));
thread_local! { static MET: std::cell::RefCell<Met> = Default::default(); }

/// How much of a cache build is read, from the files `open` under it now as (path, read, all):
/// latex.ltx inputs expl3-code.tex a few percent in, which reads UnicodeData.txt line by line
/// with `\read` (expl3-code.tex:35859), so the first file's own share stands still for most of
/// the build. Each file met counts by its size on disk, a closed one whole. The share only grows,
/// though a file met later adds to all: what is left of the bar is then for what is left to read.
/// A first file read less than before is a new build.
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

/// What the work is now, for the editor: `text` on its status bar, the
/// rest in that item's hover.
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

/// Who hears what the bars say where there are none: the language server,
/// which tells the editor. Each with what it heard last, and when.
type Listener = Box<dyn Fn(&Status) + Send>;
static LISTENERS: Mutex<Vec<(u64, Listener, Status, u64)>> = Mutex::new(Vec::new());

/// Hears for as long as it lives ([`listen`]).
#[must_use = "the listener stops when this is dropped"]
pub struct Listening(u64);

impl Drop for Listening {
    fn drop(&mut self) {
        LISTENERS.lock().unwrap_or_else(|e| e.into_inner()).retain(|(id, ..)| *id != self.0);
    }
}

/// `listener` hears what the work is, at most twice a second, and an empty
/// status once it is idle, until the result is dropped. Listeners do not
/// displace each other: two servers in one process both hear.
pub fn listen(listener: Listener) -> Listening {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    LISTENERS.lock().unwrap_or_else(|e| e.into_inner()).push((id, listener, Status::default(), 0));
    Listening(id)
}

/// What the work is now, for the listeners ([`listen`]).
pub fn tell(mut status: Status) {
    if !status.text.is_empty() {
        status.run = RUN.load(Ordering::Relaxed).into();
        status.runs = RUNS.load(Ordering::Relaxed).into();
    }
    let now = now_ms();
    for (_, hear, last, at) in LISTENERS.lock().unwrap_or_else(|e| e.into_inner()).iter_mut() {
        if status != *last && (status.text.is_empty() || now.saturating_sub(*at) >= 500) {
            hear(&status);
            (*last, *at) = (status.clone(), now);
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

/// What runs between two commands of a document's run on this thread.
pub type Pause = Box<dyn FnMut()>;

thread_local! {
    static PAUSE: std::cell::RefCell<Option<Pause>> = const { std::cell::RefCell::new(None) };
    static PAUSED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Runs `f` with `pause` called between the commands of the runs it makes:
/// the language server answers from its last analysis there.
pub fn pausing<T>(pause: Pause, f: impl FnOnce() -> T) -> T {
    let _restore = Restore(PAUSE.replace(Some(pause)));
    f()
}

/// `cell`'s value, made by `f` if there is none. `f` may pause, and a request answered
/// there may make the value too: the first one made stays.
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

/// A run stands between two of its commands: every so often, the pause runs.
pub fn pause() {
    let n = PAUSED.get().wrapping_add(1);
    PAUSED.set(n);
    if n.is_multiple_of(64) {
        pause_now();
    }
}

/// Between two long steps of work (a lint rule each): the pause runs now.
pub fn pause_now() {
    if let Some(mut pause) = PAUSE.take() {
        pause();
        PAUSE.set(Some(pause));
        PAUSED_AT.set(Some(std::time::Instant::now()));
    }
}

/// How long work goes on between two pauses at most, in ms: what a request waits during a run
/// (`lsp.pause_ms`, set by the server; until then at every look).
static PAUSE_EVERY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Sets [`PAUSE_EVERY`].
pub fn pause_every(ms: u64) {
    PAUSE_EVERY.store(ms, Ordering::Relaxed);
}

thread_local! {
    static PAUSED_AT: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// Inside a long command, asked every so many steps: the pause runs once [`PAUSE_EVERY`]
/// passed since the last one. A step count alone waits as long as the steps are slow.
pub fn pause_if_due() {
    if PAUSE.with_borrow(Option::is_none) {
        return;
    }
    let every = std::time::Duration::from_millis(PAUSE_EVERY.load(Ordering::Relaxed));
    if PAUSED_AT.get().is_none_or(|t| t.elapsed() >= every) {
        pause_now();
    }
}

/// The seconds each part of some work took, written as one note (`satex: <what>: a 0.01s, …`)
/// when dropped (`-vv`).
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
    // the lock is free again before the sink writes
    let held = lock().held;
    if let Some(sink) = held {
        return sink(&args.to_string());
    }
    if !active() {
        eprintln!("{args}");
        return;
    }
    let mut bars = lock();
    bars.draw(now_ms(), &mut std::io::stderr().lock(), &format!("{}\n", quiet(&args.to_string())));
}

/// On a terminal a line that starts `satex: ` (a diagnostic, a warning) as the rows look: no
/// prefix, the margin, dimmed. Other lines are styled already.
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
    let visible = |s: &str| s.chars().count() - escapes(s);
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

/// The characters of the escape sequences in `s`, which [`wrap`] does not count.
fn escapes(s: &str) -> usize {
    let (mut n, mut chars) = (0, s.chars());
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            n += 1;
            if chars.next() == Some('[') {
                n += 1;
                for c in chars.by_ref() {
                    n += 1;
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        }
    }
    n
}

/// `line` (or lines) below the stages until [`finish`]; `None` takes it away.
pub fn headline(line: Option<String>) {
    if !active() {
        return;
    }
    let mut bars = lock();
    bars.head = line;
    bars.start();
}

/// Findings made while the run goes on: `line` below the stages if any, and what `listing`
/// holds printed above them each time `l` is pressed. `None` where no key can be
/// read, so the caller prints the listing itself. The keys are read until the
/// guard drops.
pub fn findings(line: Option<&str>, listing: std::sync::Arc<std::sync::Mutex<String>>) -> Option<super::keys::Keys> {
    // a pager at the other end of the output reads the keys itself
    if !active() || !terminal(std::io::stdout()) {
        return None;
    }
    let keys = super::keys::listen(move |key| {
        let listing = listing.lock().map(|l| paint(l.trim_end())).unwrap_or_default();
        if key.eq_ignore_ascii_case(&b'l') && !listing.is_empty() {
            message(format_args!("{listing}"));
        }
    })?;
    headline(line.map(paint));
    Some(keys)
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
    let mut bars = lock();
    let (now, live) = (now_ms(), bars.live);
    let above = if live { bars.verdict(now) } else { String::new() };
    if !above.is_empty()
        && let Some(keep) = bars.keep.take()
    {
        let line = |s: &Step| format!("{}\t{}\t{}\n", s.stage.name(), s.end.unwrap_or(now) - s.since, s.steps);
        let (kernel, own): (Vec<&Step>, Vec<&Step>) = bars.total.steps.iter().partition(|s| s.stage == Stage::Kernel);
        for (at, steps) in [(keep.with_file_name(KERNEL_TIME), kernel), (keep, own)] {
            if !steps.is_empty() {
                let _ = std::fs::write(at, steps.into_iter().map(line).collect::<String>());
            }
        }
    }
    (bars.head, bars.now, bars.live) = (None, Vec::new(), false);
    bars.draw(now, &mut std::io::stderr().lock(), &above);
}

/// A long step starting: on a terminal what the run does now, with `why`, until it is [`done`];
/// elsewhere a line: `satex:` dimmed, `what` bold yellow, `why` plain and `hint` dimmed, colored
/// only where stderr takes it.
pub fn step(what: &str, why: &str, hint: &str) {
    if active() && lock().held.is_none() {
        return phase(&format!("{what} · {hint} · {why}"));
    }
    let (dim, bold) = (Style::new().dimmed(), Style::new().bold().fg_color(Some(AnsiColor::Yellow.into())));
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
macro_rules! note {
    ($($arg:tt)*) => {
        $crate::util::progress::message(format_args!($($arg)*))
    };
}
pub(crate) use note;

/// This thread's work is done: its row goes, unless it is the only one.
pub fn clear() {
    if !active() {
        return;
    }
    let (me, mut bars) = (std::thread::current().id(), lock());
    if bars.now.len() > 1 {
        bars.now.retain(|(id, _)| *id != me);
    }
}

/// `n` in thousands (`k`), millions (`M`) or billions (`B`), one decimal: `1.2B`.
pub fn compact(n: u64) -> String {
    let (value, unit) = match n {
        1_000_000_000.. => (n as f64 / 1e9, "B"),
        1_000_000.. => (n as f64 / 1e6, "M"),
        1_000.. => (n as f64 / 1e3, "k"),
        _ => return n.to_string(),
    };
    format!("{value:.1}{unit}").replace(&format!(".0{unit}"), unit)
}

#[cfg(test)]
mod tests {
    use super::{Bars, Detail, Stage, Total};

    fn bars(rows: &[&str]) -> Bars {
        let me = std::thread::current().id();
        let now = rows.iter().map(|r| (me, Detail { text: r.to_string(), ..Detail::default() })).collect();
        let title = "main.tex".to_string();
        Bars { now, head: None, title, total: Total::NEW, keep: None, shown: Vec::new(), live: true, held: None }
    }

    /// The bar of a command as its stages go on: (stage, share, tokens) at each second.
    fn course(total: &mut Total, steps: &[(Stage, f64, u64)]) -> Vec<f64> {
        let at = |(i, &(stage, share, n)): (usize, &(Stage, f64, u64))| {
            total.reach(stage, share, n, 1000 * (i as u64 + 1));
            total.at
        };
        steps.iter().enumerate().map(at).collect()
    }

    /// The bar of the whole command never goes back and is not full before the end, also when a
    /// pass more than expected comes. The bars it replaces showed the file being read: 4 %, 99 %,
    /// 22 %, 89 % within three seconds.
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

    /// A first kernel goes by the clock, one built before by its tokens. Its files are met one
    /// by one, and the first is tiny: the bar stood at 42 % after a second of ten.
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

    /// The time left is said from the document's own last run only. Bug pinned: with the kernel's
    /// time alone a first run said "about 5.4s left", from a share that is no share of time.
    #[test]
    fn the_time_left_needs_a_run_before() {
        let said = |stage: &str| {
            let mut bars = bars(&["a"]);
            (bars.total.last, bars.total.shown) = (vec![(stage.to_string(), 9000, 100)], 0.25);
            bars.rows(super::SIZE, 4000)[0].contains("about 12s left")
        };
        assert!(said("pass 1") && !said("kernel"));
    }

    /// The row of the bar fits the terminal with its longest time left. Bug pinned: at 80 columns
    /// the bar took the room, and "about 12s left" was cut.
    #[test]
    fn the_time_left_is_not_cut() {
        for width in [60, 80, 110] {
            let mut bars = bars(&["a"]);
            (bars.total.last, bars.total.shown) = (vec![("pass 1".to_string(), 9000, 100)], 0.06);
            let row = &bars.rows((width, 24), 59_000)[0];
            assert!(row.contains("about 15m 24s left"), "{width}: {row:?}");
        }
    }

    /// Every stage has a row: the passes done with their time, the one going on with why it is
    /// made and what it reads.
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

    /// What a thread does changes on the screen at most every [`super::DWELL_MS`], and the last
    /// text is never lost: packages served from caches flickered by ten a second.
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

    /// A frame the screen already shows is not written again. Repainting unchanged rows
    /// at 10 Hz made the bars flicker on terminals without synchronized updates.
    #[test]
    fn an_unchanged_frame_writes_nothing() {
        let (mut bars, mut out) = (bars(&["a"]), Vec::new());
        bars.draw(1000, &mut out, "");
        assert!(!out.is_empty());
        out.clear();
        bars.draw(1000, &mut out, "");
        assert!(out.is_empty());
    }

    /// A message and the rows below it are one update that overwrites the old rows in place.
    /// The old writer erased the rows (`ESC [J`) and drew them anew in two writes, which
    /// showed a blank frame in between.
    #[test]
    fn a_message_overwrites_the_rows_in_one_update() {
        let (mut bars, mut out) = (bars(&["a"]), Vec::new());
        bars.draw(1000, &mut out, "");
        out.clear();
        bars.head = Some("2 early findings so far".into());
        bars.draw(1000, &mut out, "note\n");
        let text = String::from_utf8(out).unwrap();
        assert_eq!(text.matches("\x1b[?2026h").count(), 1);
        let (before, rows) = text.split_once("note").unwrap();
        assert!(!before.contains("\x1b[J"), "erased before writing: {text:?}");
        assert_eq!(rows.matches("\x1b[J").count(), 1, "only the rows past the frame go: {text:?}");
        assert!(rows.find("main.tex") < rows.find("early findings"), "the bar stands first: {text:?}");
    }

    /// A frame has no more rows than the screen: on a low one the headline, the bar and the last
    /// stages stay. One row more scrolled the headline into the scrollback, where no later frame
    /// reaches it.
    #[test]
    fn a_frame_is_no_taller_than_the_screen() {
        let mut bars = bars(&["now"]);
        bars.head = Some("head".into());
        (1..6).for_each(|n| bars.total.reach(Stage::Pass(n), 0.0, 0, 1000 * u64::from(n)));
        assert_eq!(bars.rows(super::SIZE, 9000).len(), 7);
        let low = bars.rows((super::SIZE.0, 4), 9000);
        assert!(
            low.len() == 4 && low[3] == "head" && low[0].contains("main.tex") && low[2].contains("pass 5"),
            "{low:?}"
        );
    }

    /// A pipe is told from a file and a terminal: with `satex lint | less` the rows were drawn
    /// over the pager, on the terminal both share.
    #[cfg(unix)]
    #[test]
    fn a_pipe_is_told_from_a_file() {
        let (_read, write) = std::io::pipe().unwrap();
        assert!(super::piped(&write));
        assert!(!super::piped(std::fs::File::open("/dev/null").unwrap()));
    }

    /// Before the first stage the row under the bar says what the run does: a run silent for
    /// seconds showed nothing at all.
    #[test]
    fn a_phase_shows_before_the_first_stage() {
        let rows = bars(&["loading the kernel"]).rows(super::SIZE, 0);
        assert!(rows.len() == 2 && rows[1].contains("loading the kernel"), "{rows:?}");
    }

    /// Bar and percentage stand at the same columns in every frame, however long the text of
    /// what is read: the line number in front of the bar pushed it to and fro.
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

    /// Once the run is over (`finish`) the ticker draws nothing: a row it drew after the verdict
    /// would stand between the output and the prompt. Nor does it before a run has taken long
    /// enough to notice.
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

    /// A diagnostic on a terminal loses its `satex: ` prefix and gets the margin, and a long one
    /// wraps at words under a deeper margin: the old line broke at the screen's edge under
    /// the margin of nothing. Other lines (already styled) pass unchanged.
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

    /// A long summary line breaks at a space, never inside a word, the later rows under a
    /// deeper margin, and the escapes of its colors take no width: it once wrapped at the
    /// screen's edge in the middle of `limit-reached`.
    #[test]
    fn a_line_wraps_at_words_without_counting_escapes() {
        let line = "  \x1b[1mone\x1b[0m two three four-five six seven eight";
        let wrapped = super::wrap(line, 20, "    ");
        assert!(wrapped.lines().count() > 1);
        assert!(wrapped.lines().all(|l| l.chars().count() - super::escapes(l) < 20), "{wrapped}");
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

    /// What the bar says counts every package once: "144 from caches, 167 cached" counted a
    /// package read, stored and served again in one run as both.
    #[test]
    fn a_package_is_said_once() {
        assert_eq!(super::packages_said((0, 0)), "");
        assert_eq!(super::packages_said((1, 0)), "1 package");
        assert_eq!(super::packages_said((0, 2)), "2 packages, 2 new");
        assert_eq!(super::packages_said((3, 2)), "5 packages, 2 new");
    }

    /// A cache build's share counts every file met, a data file read by `\read` too: the
    /// kernel's first file stood at 5 % while expl3 read UnicodeData.txt for a minute. It never
    /// goes back when a file is met, and a new build of the same first file starts at its share.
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
}
