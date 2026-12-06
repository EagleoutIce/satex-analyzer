//! What `satex compile` shows while it builds. Off a terminal: `satex: label: text` lines, which
//! scripts and tests read. On a terminal: labelled lines and one progress line per pass, redrawn
//! in place. With `--tui`: a full-screen overview on the alternate screen ([`render`]).
//! All three read one state ([`View`]): the screen is a pure function of its snapshot and size.
use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// What a pass's engine printed so far: files it opened (`(./file.tex`), pages it shipped
/// (`[12`), bytes. TeX flushes its terminal at both (tex.web § 537, § 638), so a pipe sees them
/// as they happen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meter {
    pub bytes: u64,
    pub files: u32,
    pub pages: u32,
    pub page: Option<i64>,
    /// The open files' names, innermost last (`""`: a parenthesis that opened no file).
    open: Vec<String>,
    /// Text whose last name may go on in the next chunk.
    tail: String,
}

/// Whether a `(name` of TeX's output is a file it opened, as `compile::track_files` has it.
fn file_like(name: &str) -> bool {
    name.contains('.') && (name.starts_with('.') || name.starts_with('/') || name.contains('/'))
}

/// The name after a `(` or `[`: up to a space or bracket.
fn word(text: &str) -> &str {
    let end = text.find(|c: char| c.is_whitespace() || "()[]{}<>".contains(c)).unwrap_or(text.len());
    &text[..end]
}

impl Meter {
    pub fn feed(&mut self, bytes: &[u8]) {
        self.bytes += bytes.len() as u64;
        self.tail.push_str(&String::from_utf8_lossy(bytes));
        // a name or page number at the end may not be whole yet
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

    /// The file the engine reads now: the innermost open one, or one whose name just came.
    pub fn file(&self) -> String {
        let tail = self.tail.strip_prefix('(').filter(|n| file_like(n));
        let named = tail.map(|n| n.rsplit('/').next().unwrap_or(n));
        named.or_else(|| self.open.iter().rev().find(|n| !n.is_empty()).map(String::as_str)).unwrap_or("").to_string()
    }
}

/// What one pass of the last build printed, for the next build's estimate (`JOB.stats` in the keep).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub pages: u32,
    pub files: u32,
    pub bytes: u64,
    pub millis: u64,
    /// Whether the pass read the preamble from a format: then it opens far fewer files.
    pub format: bool,
}

impl Stats {
    pub fn load(path: &std::path::Path) -> Vec<Stats> {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let line = |l: &str| {
            let n: Vec<u64> = l.split(' ').filter_map(|w| w.parse().ok()).collect();
            let [pages, files, bytes, millis, format] = n[..] else { return None };
            Some(Stats { pages: pages as u32, files: files as u32, bytes, millis, format: format == 1 })
        };
        text.lines().filter_map(line).collect()
    }

    pub fn store(path: &std::path::Path, all: &[Stats]) {
        let line = |s: &Stats| format!("{} {} {} {} {}\n", s.pages, s.files, s.bytes, s.millis, u8::from(s.format));
        let _ = std::fs::write(path, all.iter().map(line).collect::<String>());
    }

    /// The last build's pass to compare pass `n` (from 1) with: the nearest one read the same way,
    /// else the same pass, else the last.
    pub fn like(all: &[Stats], n: usize, format: bool) -> Option<Stats> {
        let at = n.saturating_sub(1);
        let same = all.iter().enumerate().filter(|(_, s)| s.format == format).min_by_key(|(i, _)| i.abs_diff(at));
        same.map(|(_, s)| s).or(all.get(at)).or(all.last()).copied()
    }

    /// How far a pass is that printed `now`, against a like pass of the last build: the mean of
    /// its pages', files' and bytes' shares, below 1 until it ends. None: nothing to go by.
    pub fn fraction(last: Option<&Stats>, now: &Meter) -> Option<f64> {
        let last = last?;
        let share = |a: u64, b: u64| (b > 0).then(|| a as f64 / b as f64);
        let shares = [
            share(now.pages.into(), last.pages.into()),
            share(now.files.into(), last.files.into()),
            share(now.bytes, last.bytes),
        ];
        let shares: Vec<f64> = shares.into_iter().flatten().collect();
        (!shares.is_empty()).then(|| (shares.iter().sum::<f64>() / shares.len() as f64).min(0.99))
    }
}

/// One pass done: its number, seconds, how it ran and why the next runs.
#[derive(Clone, Debug, Default)]
pub struct Pass {
    pub n: u32,
    pub secs: f64,
    pub how: String,
    pub why: String,
}

/// The pass running now.
#[derive(Clone, Debug, Default)]
pub struct Now {
    pub pass: u32,
    pub secs: f64,
    /// The like pass of the last build took this long.
    pub last_secs: Option<f64>,
    pub fraction: Option<f64>,
    pub page: Option<i64>,
    pub file: String,
}

/// A snapshot of the board: all the screen shows.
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
    /// Errors and warnings by file, and what came and went.
    pub findings: Vec<(String, usize, usize)>,
    pub delta: String,
    pub watch: String,
    /// Each build: when, passes, seconds, result. Newest first.
    pub history: Vec<[String; 4]>,
    pub log: Vec<String>,
    /// The build tools' own output, last lines ([`OUTPUT`]): the `l` pane.
    pub output: Vec<String>,
    /// Each finding as `file:line  message`, the most severe first: the `i` pane.
    pub messages: Vec<String>,
    /// The pane shown: 0 the board, 1 the output, 2 the findings.
    pub pane: u8,
    /// Advances each frame: the spinner.
    pub tick: usize,
}

struct Live {
    view: View,
    started: Option<Instant>,
    build: Option<Instant>,
    meter: Meter,
    last: Option<Stats>,
    /// A progress line is on the terminal (lines mode).
    drawn: bool,
    /// A line of output not ended yet.
    line: String,
    /// latexmk's reasons for its next run, as it lists them.
    reasons: Vec<String>,
    reading: bool,
    /// The tool latexmk runs now: its row, when it started, why.
    tool: Option<(String, Instant, String)>,
    /// The passes of this build and of the last one, for a build whose passes another tool runs.
    stats: Vec<Stats>,
    prev: Vec<Stats>,
}

static LIVE: Mutex<Live> = Mutex::new(Live {
    view: View {
        doc: String::new(),
        engine: String::new(),
        system: String::new(),
        format: String::new(),
        warm: String::new(),
        memoize: String::new(),
        plan: String::new(),
        passes: Vec::new(),
        now: None,
        tools: Vec::new(),
        findings: Vec::new(),
        delta: String::new(),
        watch: String::new(),
        history: Vec::new(),
        log: Vec::new(),
        output: Vec::new(),
        messages: Vec::new(),
        pane: 0,
        tick: 0,
    },
    started: None,
    build: None,
    meter: Meter { bytes: 0, files: 0, pages: 0, page: None, open: Vec::new(), tail: String::new() },
    last: None,
    drawn: false,
    line: String::new(),
    reasons: Vec::new(),
    reading: false,
    tool: None,
    stats: Vec::new(),
    prev: Vec::new(),
});

fn live() -> std::sync::MutexGuard<'static, Live> {
    LIVE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The full screen is up ([`Screen::open`]).
static SCREEN: AtomicBool = AtomicBool::new(false);
/// Keys of the screen: a rebuild asked for, the screen to quit.
pub static REBUILD: AtomicBool = AtomicBool::new(false);
pub static QUIT: AtomicBool = AtomicBool::new(false);
/// Lines of the log kept for the screen.
const LOG: usize = 200;
/// The tools' output goes to the terminal too: the progress line waits for its line ends.
pub static ECHO: AtomicBool = AtomicBool::new(false);
/// Lines of the tools' output kept for the screen.
const OUTPUT: usize = 2000;
/// The screen's pane: the board, the tools' output (`l`), the findings (`i`).
static PANE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn stderr_tty() -> bool {
    crate::util::progress::terminal(std::io::stderr())
}

/// The build's state on stderr, one labelled line per step: the plan and its estimate, the
/// format, each pass with why the next runs, the tools run or skipped. Off a terminal each line
/// is `satex: label: text`.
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
        let mut live = live();
        let line = format!("{label:>9} {text}");
        if label == "tools" {
            live.view.tools.push(text.to_string());
        }
        // the footer shows the watch
        if label != "watch" {
            live.view.log.push(line);
        }
        let over = live.view.log.len().saturating_sub(LOG);
        live.view.log.drain(..over);
        if SCREEN.load(Ordering::SeqCst) {
            return;
        }
        if live.drawn {
            eprint!("\r\x1b[2K");
            live.drawn = false;
        }
        match self.tty {
            true => eprintln!("\x1b[1;36m{label:>9}\x1b[0m {text}"),
            false => eprintln!("satex: {label}: {text}"),
        }
    }
    /// A line said only where it differs from the last of its label (a watch's next build).
    pub fn fresh(&self, label: &str, text: &str) {
        static SAID: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
        let mut said = SAID.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !self.tty || !said.iter().any(|(l, t)| l == label && t == text) {
            said.retain(|(l, _)| l != label);
            said.push((label.into(), text.into()));
            self.say(label, text);
        }
    }
    /// A line scripts read as `satex: {text}` off a terminal.
    pub fn tell(&self, label: &str, text: &str) {
        match self.tty {
            true => self.say(label, text),
            false => {
                live().view.log.push(format!("{label:>9} {text}"));
                eprintln!("satex: {text}");
            }
        }
    }
    /// A note of no label: on the screen into its log, else on stderr as it is.
    pub fn note(&self, text: &str) {
        match SCREEN.load(Ordering::SeqCst) {
            true => live().view.log.push(text.to_string()),
            false => self.say_raw(text),
        }
    }
    fn say_raw(&self, text: &str) {
        let mut live = live();
        if live.drawn {
            eprint!("\r\x1b[2K");
            live.drawn = false;
        }
        eprintln!("{text}");
    }
}

/// Changes the snapshot: the screen shows it at its next frame.
pub fn set(change: impl FnOnce(&mut View)) {
    change(&mut live().view);
}

/// A build starts: the last one's passes and tools go.
pub fn build_started() {
    let mut live = live();
    live.build = Some(Instant::now());
    live.view.passes.clear();
    live.view.tools.clear();
    if !live.stats.is_empty() {
        live.prev = std::mem::take(&mut live.stats);
    }
}

/// The passes of the last build of a tool that runs its own (latexmk), for the estimate.
pub fn last_stats(all: Vec<Stats>) {
    let mut live = live();
    if live.prev.is_empty() {
        live.prev = all;
    }
}

/// The passes this build ran, as [`last_stats`] reads them.
pub fn stats() -> Vec<Stats> {
    live().stats.clone()
}

/// What latexmk says it does: a run of a rule, why.
enum Step {
    Rule(String, String),
}

/// One line of latexmk's: the run of a rule starts (`Run number 2 of rule 'pdflatex'`), with the
/// reasons it listed before (`Changed files or newly in use/created:` and the files).
fn latexmk_line(live: &mut Live, line: &str) -> Option<Step> {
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
        return Some(Step::Rule(rule, why));
    }
    None
}

/// Ends what latexmk ran last: the pass, or the tool with its time.
pub fn close_step() {
    let running = live().view.now.is_some();
    if running {
        let stats = pass_ended(false);
        live().stats.push(stats);
    }
    let mut live = live();
    if let Some((row, at, why)) = live.tool.take() {
        let why = if why.is_empty() { String::new() } else { format!("  {why}") };
        live.view.tools.push(format!("{row}  {:.2} s{why}", at.elapsed().as_secs_f64()));
    }
}

fn apply(step: Step) {
    let Step::Rule(rule, why) = step;
    close_step();
    let engine = rule.ends_with("latex") || rule == "tex";
    if engine {
        let (n, last) = {
            let mut live = live();
            if let Some(p) = live.view.passes.last_mut() {
                p.why = why;
            }
            let n = live.view.passes.len() + 1;
            (n, Stats::like(&live.prev, n, false))
        };
        pass_started(n as u32, last);
    } else {
        live().tool = Some((rule, Instant::now(), why));
    }
}

/// The build ended with `result`: a row of the history.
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

/// Pass `n` starts, `last` the like pass of the last build.
pub fn pass_started(n: u32, last: Option<Stats>) {
    {
        let mut l = live();
        (l.started, l.meter, l.last) = (Some(Instant::now()), Meter::default(), last);
        l.view.now = Some(Now { pass: n, last_secs: last.map(|l| l.millis as f64 / 1000.0), ..Now::default() });
    }
    if !SCREEN.load(Ordering::SeqCst) && stderr_tty() {
        std::thread::spawn(move || {
            // one ticker per pass: it ends with the pass
            while live().view.now.as_ref().is_some_and(|p| p.pass == n) {
                draw_line();
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });
    }
}

/// What the engine printed, while a pass runs.
pub fn feed(bytes: &[u8]) {
    let mut steps = Vec::new();
    {
        let mut live = live();
        if live.view.now.is_some() {
            live.meter.feed(bytes);
        }
        live.line.push_str(&String::from_utf8_lossy(bytes));
        while let Some(i) = live.line.find('\n') {
            let line: String = live.line.drain(..=i).collect();
            let line = line.trim_end().to_string();
            steps.extend(latexmk_line(&mut live, &line));
            live.view.output.push(line);
        }
        let over = live.view.output.len().saturating_sub(OUTPUT);
        live.view.output.drain(..over);
    }
    steps.into_iter().for_each(apply);
}

/// The pass ended: what it printed, for the next build's estimate, and it as a row (its how and
/// why set later).
pub fn pass_ended(format: bool) -> Stats {
    let mut live = live();
    let millis = live.started.take().map_or(0, |s| s.elapsed().as_millis() as u64);
    let n = live.view.now.take().map_or(0, |p| p.pass);
    let m = &live.meter;
    let stats = Stats { pages: m.pages, files: m.files, bytes: m.bytes, millis, format };
    live.view.passes.push(Pass { n, secs: millis as f64 / 1000.0, ..Pass::default() });
    stats
}

/// The snapshot as of now: the running pass's time, share, page and file filled in.
pub fn snapshot() -> View {
    let mut live = live();
    live.view.tick += 1;
    live.view.pane = PANE.load(Ordering::SeqCst);
    let (started, meter, last) = (live.started, live.meter.clone(), live.last);
    if let Some(now) = live.view.now.as_mut() {
        now.secs = started.map_or(0.0, |s| s.elapsed().as_secs_f64());
        now.fraction = Stats::fraction(last.as_ref(), &meter);
        (now.page, now.file) = (meter.page, meter.file());
    }
    live.view.clone()
}

/// `[#####-----]` for a share, a block moving to and fro without one.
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

/// The progress of the running pass in one line: bar, share, page, file, time against the last.
pub fn progress_line(now: &Now, width: usize, tick: usize) -> String {
    let share = now.fraction.map_or("  ?%".to_string(), |f| format!("{:>3}%", (f * 100.0) as u32));
    let page = now.page.map(|p| format!(" p.{p}")).unwrap_or_default();
    let time = match now.last_secs {
        Some(l) => format!(" {:.1}/{l:.1} s", now.secs),
        None => format!(" {:.1} s", now.secs),
    };
    let head = format!("pass {} ", now.pass);
    let text = format!(" {share}{page}{time} {}", now.file);
    let room = width.saturating_sub(head.chars().count() + text.chars().count()).clamp(8, 32);
    cut(&format!("{head}{}{text}", bar(now.fraction, room, tick)), width)
}

/// `n thing` or `n things`.
pub fn count(n: usize, thing: &str) -> String {
    format!("{n} {thing}{}", if n == 1 { "" } else { "s" })
}

/// `text` cut to `width` characters.
fn cut(text: &str, width: usize) -> String {
    text.chars().take(width).collect()
}

/// Redraws the progress line in place (lines mode).
fn draw_line() {
    let view = snapshot();
    let Some(now) = &view.now else { return };
    let width = terminal_size::terminal_size_of(std::io::stderr()).map_or(80, |(w, _)| usize::from(w.0));
    let line = progress_line(now, width.saturating_sub(10), view.tick);
    let mut live = live();
    if live.view.now.is_some() && !(ECHO.load(Ordering::SeqCst) && !live.line.is_empty()) {
        eprint!("\r\x1b[2K\x1b[1;33m{:>9}\x1b[0m {}", "", line);
        let _ = std::io::stderr().flush();
        live.drawn = true;
    }
}

/// Clears the progress line (lines mode), before something else writes to the terminal.
pub fn clear_line() {
    let mut live = live();
    if live.drawn {
        eprint!("\r\x1b[2K");
        live.drawn = false;
    }
}

/// The screen of `view` at `width` x `height`: exactly `height` rows of exactly `width` characters.
pub fn render(view: &View, width: usize, height: usize) -> Vec<String> {
    let pad = |s: String| {
        let s = cut(&s, width);
        let n = s.chars().count();
        s + &" ".repeat(width - n)
    };
    let rule = |title: &str| {
        let head = cut(&format!("-- {title} "), width);
        let n = head.chars().count();
        head + &"-".repeat(width - n)
    };
    let state = match (&view.now, view.history.first()) {
        (Some(now), _) => format!("pass {}", now.pass),
        (None, Some(last)) => last[3].clone(),
        (None, None) => "starting".into(),
    };
    let format = match view.format.as_str() {
        "" | "-" => String::new(),
        f => format!("  format: {f}"),
    };
    let mut top = vec![
        pad(format!(" satex compile  {}  [{state}]", view.doc)),
        pad(format!(" {} via {}{format}", view.engine, view.system)),
    ];
    let speedups: Vec<&str> =
        [view.plan.as_str(), view.warm.as_str(), view.memoize.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
    if !speedups.is_empty() {
        top.push(pad(format!(" {}", speedups.join("  "))));
    }
    // passes: a bar each, long as its time against the longest
    let longest = view.passes.iter().map(|p| p.secs).fold(0.0, f64::max).max(1e-3);
    let span = (width / 4).clamp(8, 30);
    let mut passes: Vec<String> = view
        .passes
        .iter()
        .map(|p| {
            let full = ((p.secs / longest) * span as f64).round().max(1.0) as usize;
            let bar = "#".repeat(full.min(span)) + &" ".repeat(span - full.min(span));
            format!(" {:>2} {bar} {:>6.2} s  {}  {}", p.n, p.secs, p.how, p.why)
        })
        .collect();
    if let Some(now) = &view.now {
        passes.push(format!(" {}", progress_line(now, width.saturating_sub(2), view.tick)));
    }
    let wide = view.findings.iter().map(|(f, ..)| f.chars().count()).max().unwrap_or(0).min(40);
    let findings: Vec<String> = view
        .findings
        .iter()
        .map(|(file, e, w)| {
            let parts: Vec<String> =
                [(*e, "error"), (*w, "warning")].iter().filter(|(n, _)| *n > 0).map(|(n, t)| count(*n, t)).collect();
            format!(" {file:<wide$}  {}", parts.join(", "))
        })
        .collect();
    let (errors, warnings) = view.findings.iter().fold((0, 0), |(a, b), (_, e, w)| (a + e, b + w));
    let found = format!("Findings: {}, {}{}", count(errors, "error"), count(warnings, "warning"), view.delta);
    // oldest first, as the log: the newest stay in view
    let history: Vec<String> =
        view.history.iter().rev().map(|[at, n, s, r]| format!(" {at}  {n:<10} {s:>9}  {r}")).collect();
    let tools: Vec<String> = view.tools.iter().map(|t| format!(" {t}")).collect();
    let footer = pad(format!(" {}", if view.watch.is_empty() { "single build" } else { &view.watch }));
    let pane = view.pane;
    let keys = match pane {
        0 => "l log  i findings  r rebuild  q quit ",
        _ => "esc back  r rebuild  q quit ",
    };
    let footer = cut(&footer, width.saturating_sub(keys.len())) + keys;
    // sections in order, the log takes the rest
    let tall = height >= 30;
    // each up to its share: the last lines, the findings' first (the most errors)
    let sections: [(&str, &[String], usize, bool); 4] = [
        ("Passes", &passes, if tall { 10 } else { 5 }, true),
        ("Tools", &tools, 3, true),
        (&found, &findings, if tall { 8 } else { 3 }, false),
        ("History", &history, if tall { 8 } else { 3 }, true),
    ];
    let mut rows = top;
    // `l` and `i`: one list in all the room, the output's last lines, the findings' first
    let full: Option<(&str, &[String], bool)> = match pane {
        1 => Some(("Output (l)", &view.output, true)),
        2 => Some(("Findings (i)", &view.messages, false)),
        _ => None,
    };
    if let Some((title, lines, last)) = full {
        rows.push(rule(title));
        let room = height.saturating_sub(rows.len() + 1);
        let from = if last { lines.len().saturating_sub(room) } else { 0 };
        rows.extend(lines[from..].iter().take(room).map(|l| pad(format!(" {l}"))));
        if lines.is_empty() {
            rows.push(pad(" none".into()));
        }
    } else {
        // an empty section is left out: what is not there takes no rows
        for (title, lines, most, last) in sections {
            if lines.is_empty() && title != "Passes" {
                continue;
            }
            rows.push(rule(title));
            let shown = lines.len().min(most);
            let from = if last { lines.len() - shown } else { 0 };
            rows.extend(lines[from..from + shown].iter().map(|l| pad(l.clone())));
            if lines.is_empty() {
                rows.push(pad(" waiting for the first pass".into()));
            }
        }
        rows.push(rule("Log"));
        let room = height.saturating_sub(rows.len() + 1);
        let log = &view.log[view.log.len().saturating_sub(room)..];
        rows.extend(log.iter().map(|l| pad(format!(" {}", l.trim_start()))));
    }
    rows.truncate(height.saturating_sub(1));
    while rows.len() + 1 < height {
        rows.push(pad(String::new()));
    }
    rows.push(pad(footer));
    rows
}

/// The full screen: the alternate screen of the terminal, in raw mode, redrawn about ten times a
/// second and at a resize. Ended by [`Screen::close`], its drop, a panic, or `q` and Ctrl+C.
pub struct Screen;

/// The terminal as it was (`stty -g`), for the restore.
static SAVED: Mutex<Option<String>> = Mutex::new(None);
/// The terminal's settings and descriptor as they were, for a signal's restore: no lock, no
/// allocation there.
#[cfg(unix)]
static RAW: std::sync::OnceLock<(libc::c_int, libc::termios)> = std::sync::OnceLock::new();

/// SIGTERM or SIGHUP while the screen is up: the terminal back as it was, then the signal's own
/// end (the whole group where this process leads it, as [`super::group::die_together`] has it).
#[cfg(unix)]
extern "C" fn on_signal(sig: libc::c_int) {
    // SAFETY: `write`, `tcsetattr`, `getpgrp`, `getpid`, `kill`, `signal` and `raise` are
    // async-signal-safe; RAW is set once before this handler is installed.
    unsafe {
        if let Some((fd, saved)) = RAW.get() {
            libc::write(*fd, LEAVE.as_ptr().cast(), LEAVE.len());
            libc::tcsetattr(*fd, libc::TCSANOW, saved);
        }
        if libc::getpgrp() == libc::getpid() {
            libc::kill(0, libc::SIGKILL);
        }
        libc::signal(sig, libc::SIG_DFL);
        libc::raise(sig);
    }
}

/// Whether the full screen's signal handler is installed ([`Screen::open`]).
pub fn holds_signals() -> bool {
    #[cfg(unix)]
    return RAW.get().is_some();
    #[cfg(not(unix))]
    false
}

/// Enters and leaves the alternate screen, hides and shows the cursor.
const ENTER: &str = "\x1b[?1049h\x1b[?25l\x1b[H\x1b[2J";
const LEAVE: &str = "\x1b[?25h\x1b[?1049l";

fn stty(args: &[&str]) -> Option<String> {
    let tty = std::fs::File::open("/dev/tty").ok()?;
    let out = std::process::Command::new("stty").args(args).stdin(tty).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

impl Screen {
    /// Takes the terminal, when stderr is one (Unix). None: the board stays on lines.
    pub fn open() -> Option<Screen> {
        if !cfg!(unix) || !stderr_tty() {
            return None;
        }
        let saved = stty(&["-g"])?;
        let mut tty = std::fs::OpenOptions::new().read(true).write(true).open("/dev/tty").ok()?;
        #[cfg(unix)]
        if let Ok(own) = tty.try_clone() {
            use std::os::fd::IntoRawFd;
            let fd = own.into_raw_fd();
            // SAFETY: a zeroed termios is plain data that `tcgetattr` fills; `signal` installs a
            // handler that only makes async-signal-safe calls.
            unsafe {
                let mut t: libc::termios = std::mem::zeroed();
                if libc::tcgetattr(fd, &mut t) == 0 && RAW.set((fd, t)).is_ok() {
                    let handler = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
                    libc::signal(libc::SIGTERM, handler);
                    libc::signal(libc::SIGHUP, handler);
                }
            }
        }
        stty(&["raw", "-echo"])?;
        *SAVED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(saved);
        let _ = tty.write_all(ENTER.as_bytes());
        SCREEN.store(true, Ordering::SeqCst);
        crate::util::progress::disable();
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore();
            hook(info);
        }));
        let (Ok(mut keys), Ok(mut out)) = (tty.try_clone(), tty.try_clone()) else { return Some(Screen) };
        std::thread::spawn(move || {
            let mut key = [0u8];
            while SCREEN.load(Ordering::SeqCst) && std::io::Read::read(&mut keys, &mut key).is_ok_and(|n| n == 1) {
                let busy = {
                    let live = live();
                    live.view.now.is_some() || live.build.is_some()
                };
                match key[0] {
                    b'r' | b'R' => REBUILD.store(true, Ordering::SeqCst),
                    // a pane toggles; Esc (alone or opening an arrow key's sequence) and `b` go back
                    b'l' | b'L' => toggle(1),
                    b'i' | b'I' => toggle(2),
                    27 | b'b' | b'B' => PANE.store(0, Ordering::SeqCst),
                    // Ctrl+C and Ctrl+D: raw mode sends them as bytes
                    b'q' | b'Q' | 3 | 4 if busy => {
                        restore();
                        std::process::exit(if key[0] == 3 { 130 } else { 0 });
                    }
                    b'q' | b'Q' | 3 | 4 => QUIT.store(true, Ordering::SeqCst),
                    _ => {}
                }
            }
        });
        std::thread::spawn(move || {
            let mut shown: (Vec<String>, (usize, usize)) = (Vec::new(), (0, 0));
            while SCREEN.load(Ordering::SeqCst) {
                let size = terminal_size::terminal_size_of(&out).map(|(w, h)| (usize::from(w.0), usize::from(h.0)));
                let size = size.filter(|&(w, h)| w > 0 && h > 0).unwrap_or((80, 24));
                // the last column stays free: a terminal wraps a row that fills it (VS Code's does)
                let rows = render(&snapshot(), size.0.saturating_sub(1).max(1), size.1);
                if (&rows, size) != (&shown.0, shown.1) {
                    let mut frame = String::new();
                    // a resize leaves old rows: the screen is cleared first
                    if size != shown.1 {
                        frame.push_str("\x1b[2J");
                    }
                    for (i, row) in rows.iter().enumerate() {
                        let style = if i == 0 {
                            "\x1b[7m"
                        } else if row.starts_with("--") {
                            "\x1b[1;36m"
                        } else {
                            ""
                        };
                        frame.push_str(&format!("\x1b[{};1H{style}{row}\x1b[0m", i + 1));
                    }
                    let _ = out.write_all(frame.as_bytes()).and_then(|_| out.flush());
                    shown = (rows, size);
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });
        Some(Screen)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        restore();
    }
}

/// Gives the terminal back as it was: main screen, cursor, cooked mode. Once.
pub fn restore() {
    if !SCREEN.swap(false, Ordering::SeqCst) {
        return;
    }
    if let Ok(mut tty) = std::fs::OpenOptions::new().write(true).open("/dev/tty") {
        let _ = tty.write_all(LEAVE.as_bytes());
    }
    if let Some(saved) = SAVED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take() {
        stty(&[&saved]);
    }
}

/// Shows pane `p`, or the board when it is up.
fn toggle(p: u8) {
    let was = PANE.load(Ordering::SeqCst);
    PANE.store(if was == p { 0 } else { p }, Ordering::SeqCst);
}

/// Whether the full screen is up.
pub fn screen() -> bool {
    SCREEN.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TeX's terminal output in chunks as a pipe gives them: files opened and closed, pages, a
    /// name cut in two. Pins a progress line that names a file already closed or counts a
    /// warning's parenthesis as a file.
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

    /// A pass's share is the mean of its pages', files' and bytes' shares of the last build's like
    /// pass, never 1 before it ends, and unknown without a last build. The like pass is the one
    /// read the same way: a pass on a format opens far fewer files than one on the preamble.
    /// Pins a bar that jumps to full on the preamble's files, or estimates from nothing.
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
        let dir = std::env::temp_dir().join(format!("satex-board-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        Stats::store(&dir.join("doc.stats"), &all);
        assert_eq!(Stats::load(&dir.join("doc.stats")), all);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn sample() -> View {
        let pass = |n, secs, how: &str, why: &str| Pass { n, secs, how: how.into(), why: why.into() };
        View {
            doc: "thesis.tex".into(),
            engine: "pdflatex".into(),
            system: "satex".into(),
            format: "used".into(),
            warm: "warm engine".into(),
            memoize: "memoize: 3 pictures".into(),
            plan: "~2 passes (max 4)".into(),
            passes: vec![pass(1, 2.0, "format", "rerun: thesis.aux changed")],
            now: Some(Now {
                pass: 2,
                secs: 0.5,
                last_secs: Some(1.0),
                fraction: Some(0.5),
                page: Some(12),
                file: "chap3.tex".into(),
            }),
            tools: vec!["bibtex skipped (unchanged)".into()],
            findings: vec![("chap3.tex".into(), 1, 2), ("thesis.tex".into(), 0, 1)],
            delta: " (+1 new, -2 fixed)".into(),
            watch: "watching 22 files, auto-rebuild".into(),
            history: vec![["12:00:00".into(), "2 passes".into(), "3.10 s".into(), "1 error".into()]],
            log: (1..=30).map(|i| format!("line {i}")).collect(),
            ..View::default()
        }
    }

    /// The screen is a pure function of the snapshot and the size: every row as wide as the
    /// terminal, as many as it is high, header first and keys last, the newest log lines at the
    /// bottom of the room left. Pins a frame that wraps or scrolls the terminal.
    #[test]
    fn the_screen_fills_its_grid_exactly() {
        for (width, height) in [(80, 24), (120, 40), (40, 10)] {
            let rows = render(&sample(), width, height);
            assert_eq!(rows.len(), height);
            assert!(rows.iter().all(|r| r.chars().count() == width), "{rows:#?}");
            assert!(rows[0].contains("thesis.tex") && rows[0].contains("[pass 2]"), "{rows:#?}");
            assert!(rows[height - 1].ends_with("r rebuild  q quit "), "{rows:#?}");
        }
    }

    /// The whole screen at 80x24 and 120x40, as a user sees it. Pins the layout: a change here is
    /// a change of what users read, made on purpose.
    #[test]
    fn the_screen_at_two_sizes() {
        let small = render(&sample(), 80, 24).iter().map(|r| r.trim_end().to_string()).collect::<Vec<_>>().join("\n");
        let golden = " satex compile  thesis.tex  [pass 2]
 pdflatex via satex  format: used
 ~2 passes (max 4)  warm engine  memoize: 3 pictures
-- Passes ----------------------------------------------------------------------
  1 ####################   2.00 s  format  rerun: thesis.aux changed
 pass 2 [###############---------------]  50% p.12 0.5/1.0 s chap3.tex
-- Tools -----------------------------------------------------------------------
 bibtex skipped (unchanged)
-- Findings: 1 error, 3 warnings (+1 new, -2 fixed) ----------------------------
 chap3.tex   1 error, 2 warnings
 thesis.tex  1 warning
-- History ---------------------------------------------------------------------
 12:00:00  2 passes      3.10 s  1 error
-- Log -------------------------------------------------------------------------
 line 22
 line 23
 line 24
 line 25
 line 26
 line 27
 line 28
 line 29
 line 30
 watching 22 files, auto-rebuild           l log  i findings  r rebuild  q quit";
        assert_eq!(small, golden);
        let big = render(&sample(), 120, 40);
        // the taller screen shows more of the log, newest last, above the keys
        let log = big.iter().position(|r| r.starts_with("-- Log")).unwrap();
        let lines: Vec<&str> = big[log + 1..big.len() - 1].iter().map(|r| r.trim()).collect();
        let shown = sample().log;
        assert_eq!(lines, shown[shown.len() - lines.len()..].iter().map(String::as_str).collect::<Vec<_>>());
        assert!(lines.len() > small.matches("line ").count());
    }

    /// A section over its share keeps what matters: the newest builds, the files with the most
    /// errors. Pins a history that shows the oldest builds once it fills.
    #[test]
    fn a_full_section_keeps_the_newest_builds_and_the_worst_files() {
        let mut view = sample();
        let builds = 6;
        view.history =
            (0..builds).rev().map(|i| [format!("12:00:0{i}"), "1 pass".into(), "1.00 s".into(), "ok".into()]).collect();
        view.findings = (0..builds).map(|i| (format!("f{i}.tex"), builds - i, 0)).collect();
        let rows = render(&view, 80, 24);
        let at = |title: &str| rows.iter().position(|r| r.starts_with(&format!("-- {title}"))).unwrap();
        let history = &rows[at("History") + 1..at("Log")];
        assert!(history.last().unwrap().contains(&format!("12:00:0{}", builds - 1)), "{history:#?}");
        assert!(rows[at("Findings") + 1].starts_with(" f0.tex"), "{rows:#?}");
    }

    /// Without a last build there is no share: the bar is a block moving to and fro, within the
    /// bar at every tick. Pins a spinner that leaves its bar or stands still.
    #[test]
    fn an_unknown_share_spins_within_its_bar() {
        let frames: Vec<String> = (0..20).map(|t| bar(None, 12, t)).collect();
        assert!(frames.iter().all(|f| f.chars().count() == 12 && f.matches('=').count() == 3), "{frames:?}");
        assert!(frames.windows(2).any(|w| w[0] != w[1]));
        assert_eq!(bar(Some(0.5), 12, 0), "[#####-----]");
    }

    /// Intuition: latexmk runs the engine and the tools itself; its `Run number` lines are the
    /// passes and tools of the board, its reasons why the next pass runs. Pins a latexmk build
    /// whose board showed no pass and no tool.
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
        // in pieces, as a pipe gives it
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

    /// Intuition: `l` and `i` give one list all the rows. Pins the board without the tools'
    /// output or the findings' messages.
    #[test]
    fn a_pane_fills_the_screen_with_its_list() {
        let mut view = sample();
        view.messages = (0..50).map(|i| format!("a.tex:{i}  W1  word")).collect();
        view.pane = 2;
        let rows = render(&view, 60, 20);
        assert_eq!(rows.len(), 20);
        assert!(rows.iter().any(|r| r.starts_with("-- Findings (i)")));
        assert!(rows.iter().filter(|r| r.contains("W1")).count() >= 15);
        assert!(rows[19].contains("esc back"));
    }
}
