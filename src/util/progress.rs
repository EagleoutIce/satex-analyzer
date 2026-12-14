//! Progress for long work: building a kernel, caching a package, analyzing
//! a document. Each thread that works has its own bar, redrawn in place on
//! stderr, under an optional headline. Where no bar is drawn, the phase the
//! run is in shows as a row with a spinner and its time ([`phase`]); a ticker
//! thread redraws ten times a second, so both move while the work is silent.
//! Messages print above the rows, which stay visible. One writer draws all of
//! it, and only rows that changed. Silent unless stderr is a terminal, so
//! tests, pipes and the LSP see nothing.

use anstyle::{AnsiColor, Style};
use std::collections::BTreeMap;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::Ordering::Relaxed;
use std::thread::ThreadId;

/// The bars, the headline above them and the rows on the screen.
struct Bars {
    lines: Vec<(ThreadId, Vec<String>)>,
    /// A line for the whole run above the bars ([`headline`]).
    head: Option<String>,
    /// The rows as last drawn, cut to the width.
    shown: Vec<String>,
    last_draw_ms: u64,
    /// What the run does now, and since when (ms): shown while no bar is.
    phase: Option<(String, u64)>,
    /// The step the bars show, and since when: said done when its bars go.
    job: Option<(String, u64)>,
    /// Whether the ticker may draw: from the first phase or bar to [`finish`].
    live: bool,
}

static BARS: Mutex<Bars> = Mutex::new(Bars {
    lines: Vec::new(),
    head: None,
    shown: Vec::new(),
    last_draw_ms: 0,
    phase: None,
    job: None,
    live: false,
});
/// The characters the rows draw with: block and box-drawing characters that DejaVu Sans Mono,
/// the Linux console and Windows Terminal all have (a braille spinner showed an empty box in
/// DejaVu), and ASCII where the locale is not UTF-8.
struct Glyphs {
    spin: &'static [&'static str],
    ok: &'static str,
    cells: (&'static str, &'static str),
    sub: &'static str,
}

fn glyphs() -> &'static Glyphs {
    static UTF8: Glyphs = Glyphs { spin: &["▌", "▀", "▐", "▄"], ok: "✓", cells: ("━", "─"), sub: "↳" };
    static ASCII: Glyphs = Glyphs { spin: &["|", "/", "-", "\\"], ok: "+", cells: ("#", "-"), sub: ">" };
    static UNICODE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    // The wasm build has no terminal to ask.
    #[cfg(not(target_os = "emscripten"))]
    let ask = || supports_unicode::on(supports_unicode::Stream::Stderr);
    #[cfg(target_os = "emscripten")]
    let ask = || false;
    match *UNICODE.get_or_init(ask) {
        true => &UTF8,
        false => &ASCII,
    }
}
/// In a bar row: the spinner and the run's elapsed time, put in when the row is drawn.
const SPINNER: char = '\u{1}';
const ELAPSED: char = '\u{3}';
const THROTTLE_MS: u64 = 100;
/// Columns and rows of a terminal that does not say its size.
const SIZE: (usize, usize) = (80, 24);

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

/// Off when the output is meant for a program (`--format json` and the like).
static ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Shows no progress for the rest of the process.
pub fn disable() {
    ENABLED.store(false, std::sync::atomic::Ordering::Relaxed);
}

fn active() -> bool {
    ENABLED.load(std::sync::atomic::Ordering::Relaxed) && terminal(std::io::stderr())
}

/// Whether `stream` is a terminal. Emscripten says every standard stream
/// is, also where a page prints the lines one by one.
pub fn terminal(stream: impl IsTerminal) -> bool {
    stream.is_terminal() && !cfg!(target_os = "emscripten")
}

impl Bars {
    /// The rows to show: the headline, then every bar, each cut to `width`, and no more than
    /// `height` of them. A frame taller than the screen pushes its first rows into the
    /// scrollback, where the next frame cannot overwrite them: each would stay there for good.
    fn rows(&self, (width, height): (usize, usize)) -> Vec<String> {
        let (now, dim, cyan) = (now_ms(), Style::new().dimmed(), Style::new().fg_color(Some(AnsiColor::Cyan.into())));
        let spin = glyphs().spin[(now / 150) as usize % glyphs().spin.len()];
        let bars = self.lines.iter().flat_map(|(_, lines)| lines.iter().cloned());
        let live = (self.lines.is_empty().then_some(&self.phase).into_iter().flatten()).map(|(text, since)| {
            // a time under a fifth of a second looks like a stuck clock
            let took = if now - since < 200 { String::new() } else { span(now - since) };
            paint(&format!("  {cyan}{spin}{cyan:#} {text} {dim}{took}{dim:#}"))
        });
        let elapsed = span(now);
        (self.head.iter().cloned().chain(live).chain(bars))
            .take(height.max(1))
            .map(|line| fit(&line.replace(SPINNER, spin).replace(ELAPSED, &elapsed), width.saturating_sub(1)))
            .collect()
    }

    /// What the ticker does: the rows again, so spinner and clocks move, only while the rows are
    /// live. After [`finish`] it writes nothing.
    fn tick(&mut self, out: &mut impl Write) {
        if self.live {
            self.draw(out, "");
        }
    }

    /// The line saying the step of the bars is done, if it took long enough to notice; the step ends.
    fn end_job(&mut self, now: u64) -> String {
        let Some((label, since)) = self.job.take() else { return String::new() };
        let took = now.saturating_sub(since);
        let what = label.strip_prefix("analyzing ").map(|r| r.split(" (").next().unwrap_or(r));
        let (run, runs) = (RUN.load(Relaxed), RUNS.load(Relaxed));
        let run = if runs > 1 { format!(" · run {run}/{runs}") } else { String::new() };
        match what {
            Some(what) if took >= 1000 => format!("{}\n", ok(&format!("analyzed {what}{run}"), took)),
            _ => String::new(),
        }
    }

    /// Prints `above` (lines that stay) and then the rows over the old ones,
    /// leaving the cursor at the end of the last row. Nothing is written when
    /// there is nothing above and the rows are those shown, so an unchanged
    /// frame never repaints. Each row overwrites its old one in place and
    /// clears only its rest, inside a synchronized update with the cursor
    /// hidden: the terminal never shows a half-drawn or empty frame. A row is
    /// cut to the terminal's width: one that wrapped would leave the next
    /// frame one row short.
    fn draw(&mut self, out: &mut impl Write, above: &str) {
        let rows = self.rows(size());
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

/// `━━━━────` of `n` cells for `pct` percent, the filled ones green and the rest dimmed.
fn cells(pct: usize, n: usize) -> String {
    let filled = pct.min(100) * n / 100;
    let (dim, done) = (Style::new().dimmed(), Style::new().fg_color(Some(AnsiColor::Green.into())));
    let (on, off) = glyphs().cells;
    format!("{done}{}{done:#}{dim}{}{dim:#}", on.repeat(filled), off.repeat(n - filled))
}

/// The facts of a bar joined by ` · `. When they do not fit `width`, the least important
/// (lowest first number) go, so the row never ends in a cut word or loses the clock.
fn join_facts(mut facts: Vec<(u8, String)>, width: usize) -> String {
    // the clock marker counts as a few columns; margin and a space at the end
    let wide = |f: &[(u8, String)]| f.iter().map(|(_, t)| t.chars().count().max(6) + 3).sum::<usize>() + 4;
    while wide(&facts) > width && facts.len() > 1 {
        let drop = facts.iter().enumerate().min_by_key(|(_, (p, _))| *p).map_or(0, |(i, _)| i);
        facts.remove(drop);
    }
    facts.into_iter().map(|(_, t)| t).collect::<Vec<_>>().join(" · ")
}

/// The run does `text` now: a row with a spinner and the time, while no bar shows. Say it before
/// every stretch of work that draws no bar, so the screen never stands still.
pub fn phase(text: &str) {
    if !active() {
        return;
    }
    let mut bars = lock();
    bars.phase = Some((text.to_string(), now_ms()));
    bars.start();
    bars.draw(&mut std::io::stderr().lock(), "");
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
                    lock().tick(&mut std::io::stderr().lock());
                }
            });
        });
    }
}

/// The file being read now, when it is not the job's own: its name, line
/// and how much of it is read.
pub struct Sub {
    pub file: String,
    /// The full path the name links to (OSC 8), so a terminal opens the file.
    pub path: String,
    pub line: u32,
    pub reached: usize,
    pub total: usize,
}

/// `label [####------] 40% 12s/600s` for this thread: `reached` of `total`
/// characters of a file read, and under it `↳ file:line [##---] 24%` for the
/// innermost file when it is another one. Approximate, since what a file
/// loads is not counted, but cheap.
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

/// What the bar says of [`packages`].
fn packages_said(counts: (usize, usize)) -> String {
    let plural = |n: usize| if n == 1 { "package" } else { "packages" };
    match counts {
        (0, 0) => String::new(),
        (served, 0) => format!(" {served} {} from caches", plural(served)),
        (0, read) => format!(" {read} {} read and cached", plural(read)),
        (served, read) => format!(" {served} {} from caches, {read} read and cached", plural(served)),
    }
}

pub fn set_run(run: u32, runs: u32) {
    RUN.store(run, std::sync::atomic::Ordering::Relaxed);
    RUNS.store(runs, std::sync::atomic::Ordering::Relaxed);
}

/// The build's run going on.
pub fn run() -> u32 {
    RUN.load(std::sync::atomic::Ordering::Relaxed)
}

/// `steps`: the tokens read so far, and on the line being read.
pub fn bar(
    label: &str,
    reached: usize,
    total: usize,
    lines: (u64, u64),
    steps: (u64, u64),
    clock: Option<(u64, u64)>,
    subs: &[Sub],
) {
    if total == 0 || !active() {
        return;
    }
    let pct = (reached * 100 / total).min(100);
    let clip = |text: &str, max: usize| -> String {
        if text.chars().count() > max {
            text.chars().take(max - 1).chain(std::iter::once('…')).collect()
        } else {
            text.to_string()
        }
    };
    let width = size().0;
    let cells_n = if width >= 100 { 24 } else { 12 };
    // margin, spinner, bar, percent and the gaps between
    let room = width.saturating_sub(cells_n + 14).max(16);
    let shown = clip(label, room);
    let count = |n: u64| if n < 10_000 { n.to_string() } else { compact(n) };
    let (run, runs) = (RUN.load(Relaxed), RUNS.load(Relaxed));
    // each fact with how long it stays when the row is too wide: the least important goes first
    let mut facts: Vec<(u8, String)> = Vec::new();
    match lines {
        (0, _) => {}
        (all, 0) => facts.push((3, format!("{} lines", count(all)))),
        (all, cached) => facts.push((3, format!("{} lines ({} cached)", count(all), count(cached)))),
    }
    let caches = packages_said(packages(Path::new("")));
    facts.extend(Some(caches.trim().to_string()).filter(|c| !c.is_empty()).map(|c| (2, c)));
    facts.extend(Some(steps.0).filter(|&n| n > 0).map(|n| (1, format!("{} steps", count(n)))));
    facts.extend(Some(runs).filter(|&r| r > 1).map(|r| (4, format!("run {run}/{r}"))));
    facts.push((5, ELAPSED.to_string()));
    // the limit is no news until half of it is used
    let limit = clock
        .filter(|&(spent, limit)| spent * 2 > limit)
        .map(|(spent, limit)| (5, format!("{spent}s of {limit}s limit")));
    facts.extend(limit);
    let here = if steps.1 >= 100_000 { format!("{} on this line", count(steps.1)) } else { String::new() };
    let (dim, bold) = (Style::new().dimmed(), Style::new().bold());
    let row = |what: String| paint(&what);
    let mut lines =
        vec![row(format!("  {SPINNER} {bold}{shown}{bold:#}  {} {bold}{pct:>3}%{bold:#}", cells(pct, cells_n)))];
    let only = subs.iter().all(|s| s.total == 0);
    if only && !here.is_empty() {
        facts.push((2, here.clone()));
    }
    lines.push(row(format!("    {dim}{}{dim:#}", join_facts(facts, width))));
    for sub in subs.iter().filter(|s| s.total > 0) {
        let pct = (sub.reached * 100 / sub.total).min(100);
        let name = clip(&format!("{}:{}", sub.file, sub.line), room.saturating_sub(4));
        let name = if sub.path.is_empty() {
            name
        } else {
            let path = std::path::absolute(&sub.path).unwrap_or_else(|_| sub.path.clone().into());
            format!("\x1b]8;;file://{}\x1b\\{name}\x1b]8;;\x1b\\", path.display())
        };
        lines.push(row(format!(
            "    {dim}{}{dim:#} {name}  {} {pct:>3}%{dim} {here}{dim:#}",
            glyphs().sub,
            cells(pct, cells_n / 2)
        )));
    }
    let me = std::thread::current().id();
    let mut bars = lock();
    match bars.lines.iter_mut().find(|(id, _)| *id == me) {
        Some(slot) => slot.1 = lines,
        None => bars.lines.push((me, lines)),
    }
    let now = now_ms();
    if bars.job.is_none() {
        bars.job = Some((label.to_string(), now));
    }
    if !bars.live {
        bars.start();
    }
    if now.saturating_sub(bars.last_draw_ms) >= THROTTLE_MS {
        bars.last_draw_ms = now;
        bars.draw(&mut std::io::stderr().lock(), "");
    }
}

/// What a cache build met so far on this thread: each file by path as (its size, the share read),
/// a closed one read whole, and the share last shown.
type Met = (std::collections::HashMap<String, (u64, f64)>, (usize, usize));
thread_local! { static MET: std::cell::RefCell<Met> = Default::default(); }

/// How much of a cache build is read, from the files `open` under it now as (path, read, all):
/// latex.ltx inputs expl3-code.tex a few percent in, which reads UnicodeData.txt line by line
/// with `\read` (expl3-code.tex:35859), so the first file's own share stands still for most of
/// the build. Each file met counts by its size on disk, a closed one whole. The share only grows,
/// though a file met later adds to all; a first file read less than before is a new build.
pub fn share(open: &[(String, usize, usize)]) -> (usize, usize) {
    let part = |read: usize, all: usize| if all == 0 { 1.0 } else { read as f64 / all as f64 };
    MET.with_borrow_mut(|(met, last)| {
        let Some((root, read, all)) = open.first() else { return (1, 1) };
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
        let now = ((done / total.max(1) as f64 * 1000.0) as usize, 1000);
        *last = if now.0 >= last.0 { now } else { *last };
        *last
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
/// which tells the editor. With what it heard last, and when.
type Listener = Box<dyn Fn(&Status) + Send>;
static LISTENER: Mutex<Option<(Listener, Status, u64)>> = Mutex::new(None);

/// `listener` hears what the work is, at most twice a second, and an empty
/// status once it is idle; `None` stops.
pub fn listen(listener: Option<Listener>) {
    *LISTENER.lock().unwrap_or_else(|e| e.into_inner()) = listener.map(|l| (l, Status::default(), 0));
}

/// What the work is now, for the listener ([`listen`]).
pub fn tell(mut status: Status) {
    if !status.text.is_empty() {
        status.run = RUN.load(std::sync::atomic::Ordering::Relaxed).into();
        status.runs = RUNS.load(std::sync::atomic::Ordering::Relaxed).into();
    }
    let mut listener = LISTENER.lock().unwrap_or_else(|e| e.into_inner());
    let Some((hear, last, at)) = listener.as_mut() else { return };
    let now = now_ms();
    if status != *last && (status.text.is_empty() || now.saturating_sub(*at) >= 500) {
        hear(&status);
        (*last, *at) = (status, now);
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
    PAUSE_EVERY.store(ms, std::sync::atomic::Ordering::Relaxed);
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
    let every = std::time::Duration::from_millis(PAUSE_EVERY.load(std::sync::atomic::Ordering::Relaxed));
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
    if !active() {
        eprintln!("{args}");
        return;
    }
    let mut bars = lock();
    bars.draw(&mut std::io::stderr().lock(), &format!("{}\n", quiet(&args.to_string())));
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

/// `line` above the bars until [`finish`]; `None` takes it away.
pub fn headline(line: Option<String>) {
    if !active() {
        return;
    }
    let mut bars = lock();
    bars.head = line;
    bars.start();
    bars.draw(&mut std::io::stderr().lock(), "");
}

/// Findings made while the run goes on: `line` above the bars if any, and what `listing`
/// holds printed above them each time `l` is pressed. `None` where no key can be
/// read, so the caller prints the listing itself. The keys are read until the
/// guard drops.
pub fn findings(line: Option<&str>, listing: std::sync::Arc<std::sync::Mutex<String>>) -> Option<super::keys::Keys> {
    if !active() {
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
    let above = bars.end_job(now_ms());
    (bars.head, bars.lines, bars.phase, bars.live) = (None, Vec::new(), None, false);
    bars.draw(&mut std::io::stderr().lock(), &above);
}

/// A long step starting, above the bars: on a terminal `what` bold yellow with `why` and `hint`
/// dimmed after it, and `what` the phase until it is [`done`]; elsewhere `satex:` dimmed, `what`
/// bold yellow, `why` plain and `hint` dimmed, colored only where stderr takes it.
pub fn step(what: &str, why: &str, hint: &str) {
    let (dim, bold) = (Style::new().dimmed(), Style::new().bold().fg_color(Some(AnsiColor::Yellow.into())));
    let mut line = Vec::new();
    // on a terminal the reason is cut with an ellipsis before the line would be, and the hint goes first
    let room = size().0.saturating_sub(what.chars().count() + 8);
    let reason: String = match why.chars().count() > room {
        true => why.chars().take(room.saturating_sub(1)).chain(std::iter::once('…')).collect(),
        false => why.to_string(),
    };
    let hint = if active() && reason.chars().count() + hint.len() + 3 > room { "" } else { hint };
    let why = if active() { reason.as_str() } else { why };
    let _ = match active() {
        true => write!(
            anstream::AutoStream::new(&mut line, anstream::stderr().current_choice()),
            "  {bold}{what}{bold:#} {dim}· {why}{}{dim:#}",
            if hint.is_empty() { String::new() } else { format!(" · {hint}") }
        ),
        false => write!(
            anstream::AutoStream::new(&mut line, anstream::stderr().current_choice()),
            "{dim}satex:{dim:#} {bold}{what}{bold:#}: {why} {dim}({hint}){dim:#}"
        ),
    };
    let line = String::from_utf8_lossy(&line);
    let line = if active() { fit(&line, size().0.saturating_sub(1)) } else { line.into_owned() };
    message(format_args!("{line}"));
    phase(what);
}

/// A block of one-time work done, kept above the bars on a terminal:
/// `  ✓ cached package tikz 14.2s`. Silent elsewhere, as the bars.
pub fn done(what: &str, took: std::time::Duration) {
    if !active() {
        return;
    }
    lock().phase = None;
    message(format_args!("{}", ok(what, took.as_millis() as u64)));
}

/// `eprintln!` that keeps the progress bars below what it prints.
macro_rules! note {
    ($($arg:tt)*) => {
        $crate::util::progress::message(format_args!($($arg)*))
    };
}
pub(crate) use note;

/// This thread's work is done: its bar goes, the others stay.
pub fn clear() {
    if !active() {
        return;
    }
    let me = std::thread::current().id();
    let mut bars = lock();
    bars.lines.retain(|(id, _)| *id != me);
    let above = if bars.lines.is_empty() { bars.end_job(now_ms()) } else { String::new() };
    bars.phase = None;
    bars.draw(&mut std::io::stderr().lock(), &above);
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
    fn bars(rows: &[&str]) -> super::Bars {
        let lines = vec![(std::thread::current().id(), rows.iter().map(|r| r.to_string()).collect())];
        super::Bars { lines, head: None, shown: Vec::new(), last_draw_ms: 0, phase: None, job: None, live: false }
    }

    /// A frame the screen already shows is not written again. Repainting unchanged rows
    /// at 10 Hz made the bars flicker on terminals without synchronized updates.
    #[test]
    fn an_unchanged_frame_writes_nothing() {
        let (mut bars, mut out) = (bars(&["satex: a", "  b"]), Vec::new());
        bars.draw(&mut out, "");
        assert!(!out.is_empty());
        out.clear();
        bars.draw(&mut out, "");
        assert!(out.is_empty());
    }

    /// A message and the rows below it are one update that overwrites the old rows in place.
    /// The old writer erased the rows (`ESC [J`) and drew them anew in two writes, which
    /// showed a blank frame in between.
    #[test]
    fn a_message_overwrites_the_rows_in_one_update() {
        let (mut bars, mut out) = (bars(&["satex: a", "  b"]), Vec::new());
        bars.draw(&mut out, "");
        out.clear();
        bars.head = Some("satex: 2 early findings so far".into());
        bars.draw(&mut out, "note\n");
        let text = String::from_utf8(out).unwrap();
        assert_eq!(text.matches("\x1b[?2026h").count(), 1);
        let (before, rows) = text.split_once("note").unwrap();
        assert!(!before.contains("\x1b[J"), "erased before writing: {text:?}");
        assert_eq!(rows.matches("\x1b[J").count(), 1, "only the rows past the frame go: {text:?}");
        assert!(rows.find("early findings") < rows.find("satex: a"), "the headline stands first: {text:?}");
    }

    /// A frame has no more rows than the screen. One row more scrolled the headline into the
    /// scrollback, where no later frame reaches it: `N early findings so far` stayed there
    /// once for each time a deep `\\input` chain made the bars taller than a small terminal.
    #[test]
    fn a_frame_is_no_taller_than_the_screen() {
        let mut bars = bars(&["satex: a", "  b", "  c"]);
        bars.head = Some("head".into());
        let all = bars.lines[0].1.len() + 1;
        assert_eq!(bars.rows((super::SIZE.0, all)).len(), all);
        assert_eq!(bars.rows((super::SIZE.0, all - 1)), ["head", "satex: a", "  b"]);
    }

    /// A phase is the live row while no bar shows, and gives way to the bars: a run that is silent
    /// for seconds (kernel, caches, storing) showed nothing at all before.
    #[test]
    fn a_phase_shows_while_no_bar_does() {
        let mut quiet = bars(&[]);
        quiet.lines.clear();
        quiet.phase = Some(("loading the kernel".into(), 0));
        let rows = quiet.rows(super::SIZE);
        assert!(rows.len() == 1 && rows[0].contains("loading the kernel"), "{rows:?}");
        let mut busy = bars(&["  bar"]);
        busy.phase = quiet.phase.clone();
        assert_eq!(busy.rows(super::SIZE), ["  bar"]);
    }

    /// The spinner and the elapsed time of a bar row are put in at draw time, so the ticker moves
    /// them between two `bar` calls: a line that took seconds looked frozen.
    #[test]
    fn markers_in_a_row_become_spinner_and_time() {
        let rows = bars(&["\u{1} work · \u{3}"]).rows(super::SIZE);
        assert!(!rows[0].contains(['\u{1}', '\u{3}']), "{rows:?}");
        assert!(rows[0].ends_with('s'), "{rows:?}");
    }

    /// Once the run is over (`finish`) the ticker draws nothing: a row it drew after the verdict
    /// would stand between the output and the prompt.
    #[test]
    fn the_ticker_is_silent_unless_live() {
        let mut quiet = bars(&["  bar"]);
        let mut out = Vec::new();
        quiet.tick(&mut out);
        assert!(out.is_empty());
        quiet.live = true;
        quiet.tick(&mut out);
        assert!(!out.is_empty());
    }

    /// A step is said done only when it took long enough to be noticed, with its build run.
    #[test]
    fn a_long_step_is_said_done_with_its_run() {
        let mut quick = bars(&[]);
        quick.job = Some(("analyzing a.tex (document · tikzpicture)".into(), 100));
        assert_eq!(quick.end_job(600), "");
        let mut long = bars(&[]);
        long.job = Some(("analyzing a.tex (document · tikzpicture)".into(), 100));
        let said = long.end_job(2600);
        assert!(said.contains("analyzed a.tex") && said.contains("2.5s") && !said.contains("document"), "{said:?}");
        assert!(long.job.is_none());
    }

    /// On a narrow terminal the facts row drops its least important facts whole (steps, then
    /// packages), never cutting one in the middle or losing the run and the clock.
    #[test]
    fn facts_that_do_not_fit_are_dropped_least_important_first() {
        let facts = || {
            vec![
                (3, "564.3k lines (492.8k cached)".to_string()),
                (2, "81 packages: 34 from caches, 47 cached".to_string()),
                (1, "15M steps".to_string()),
                (4, "run 2/3".to_string()),
                (5, "\u{3}".to_string()),
            ]
        };
        assert_eq!(super::join_facts(facts(), 140).matches(" · ").count(), 4);
        let narrow = super::join_facts(facts(), 60);
        assert!(narrow.contains("run 2/3") && narrow.contains('\u{3}') && !narrow.contains("steps"), "{narrow}");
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

    /// A phase under a fifth of a second shows no time: `0.0s` next to a row that flashes by
    /// looks like a broken clock.
    #[test]
    fn a_brief_phase_shows_no_time() {
        let mut quiet = bars(&[]);
        quiet.lines.clear();
        quiet.phase = Some(("storing".into(), super::now_ms()));
        assert!(!quiet.rows(super::SIZE)[0].contains("0.0s"));
    }

    #[test]
    fn times_read_like_a_status_line() {
        assert_eq!([super::span(900), super::span(14_200), super::span(65_000)], ["0.9s", "14s", "1m 05s"]);
    }

    /// A bar is as wide as asked in cells, whatever the percentage, so rows do not jitter.
    #[test]
    fn a_bar_has_a_fixed_width() {
        let width = |pct| super::cells(pct, 12).chars().filter(|c| matches!(c, '━' | '─' | '#' | '-')).count();
        assert!([0, 1, 50, 99, 100, 250].iter().all(|&p| width(p) == 12));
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
        assert_eq!(super::packages_said((1, 0)), " 1 package from caches");
        assert_eq!(super::packages_said((0, 2)), " 2 packages read and cached");
        assert_eq!(super::packages_said((3, 2)), " 3 packages from caches, 2 read and cached");
    }

    /// A cache build's share counts every file met, a data file read by `\read` too: the
    /// kernel's first file stood at 5 % while expl3 read UnicodeData.txt for a minute. It never
    /// goes back when a file is met, and a new build of the same first file starts at its share.
    #[test]
    fn a_cache_build_share_counts_the_files_met_and_only_grows() {
        let f = |p: &str, r, a| (format!("/nonexistent/{p}"), r, a);
        let share = |open: &[(String, usize, usize)]| super::share(open).0;
        assert_eq!(share(&[f("latex.ltx", 50, 1000)]), 50);
        // expl3 met: the share is held, not dropped to 50 / 11000
        assert_eq!(share(&[f("latex.ltx", 50, 1000), f("expl3.tex", 0, 10000)]), 50);
        let reading = share(&[f("latex.ltx", 50, 1000), f("expl3.tex", 9000, 10000), f("data.txt", 1000, 4000)]);
        let read = share(&[f("latex.ltx", 50, 1000), f("expl3.tex", 9000, 10000), f("data.txt", 3000, 4000)]);
        assert!(50 < reading && reading < read, "{reading} {read}");
        // expl3 and the data file closed: read whole
        assert!(share(&[f("latex.ltx", 900, 1000)]) > 950);
        assert_eq!(share(&[f("latex.ltx", 10, 1000)]), 10, "a new build");
    }
}
