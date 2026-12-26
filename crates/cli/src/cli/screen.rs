//! The full-screen view of `satex compile` (ratatui on crossterm): panes for the passes, the
//! engine's log, the diagnostics and the output files, redrawn ten times a second from the
//! board's snapshot ([`board::snapshot`]). [`Caps`] detects the glyphs, colour level and OSC 8
//! links once. Drawing is a pure function of the snapshot, the view state ([`Ui`]) and the
//! capabilities, so tests draw it on a `TestBackend`.
use super::board::{self, Now, Pass, QUIT, REBUILD, SCREEN, View};
use crate::util::lock;
use crate::util::plural;
use crate::util::progress::{NOT_DONE, SIZE};
use ratatui::backend::{Backend, CrosstermBackend};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use ratatui::crossterm::terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode};
use ratatui::crossterm::{cursor, event::DisableMouseCapture, event::EnableMouseCapture, execute};
use ratatui::layout::{Alignment, Constraint, Layout, Margin, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::{border, scrollbar};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState};
use ratatui::{Frame, Terminal, TerminalOptions, Viewport};
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How many colours the terminal shows.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub enum Level {
    None,
    Basic,
    Ansi256,
    True,
}

/// What the terminal can show: Unicode glyphs, colours, OSC 8 links.
#[derive(Clone, Copy, Debug)]
pub struct Caps {
    pub unicode: bool,
    pub color: Level,
    pub links: bool,
}

impl Caps {
    /// ASCII, no colour, no links: what a dumb terminal gets.
    pub const PLAIN: Caps = Caps { unicode: false, color: Level::None, links: false };

    /// From the environment, as the `supports-*` crates read it (`NO_COLOR`, `CLICOLOR_FORCE`,
    /// `FORCE_HYPERLINK`, `TERM`, locale ...), for stderr, where the screen is drawn.
    pub fn detect() -> Caps {
        let color = match supports_color::on(supports_color::Stream::Stderr) {
            Some(c) if c.has_16m => Level::True,
            Some(c) if c.has_256 => Level::Ansi256,
            Some(_) => Level::Basic,
            None => Level::None,
        };
        Caps {
            unicode: supports_unicode::on(supports_unicode::Stream::Stderr),
            color,
            links: supports_hyperlinks::on(supports_hyperlinks::Stream::Stderr),
        }
    }
}

/// The capabilities of this terminal, detected once.
pub fn caps() -> Caps {
    static CAPS: OnceLock<Caps> = OnceLock::new();
    *CAPS.get_or_init(Caps::detect)
}

/// Whether the screen is the default here: an interactive, capable terminal that is not a CI log
/// and not tiny.
pub fn wanted() -> bool {
    let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let size = terminal_size::terminal_size_of(std::io::stderr()).map(|(w, h)| (w.0, h.0));
    capable() && var("CI").is_none() && size.is_some_and(|(w, h)| w >= 60 && h >= 16)
}

/// A terminal that can take the screen: stderr is one and `TERM` is not `dumb`.
pub(super) fn capable() -> bool {
    crate::util::progress::terminal(std::io::stderr())
        && std::env::var("TERM").is_ok_and(|t| !t.is_empty() && t != "dumb")
}

/// Clears and forces a full redraw. Not `Terminal::clear`, which asks for the cursor (`ESC[6n`)
/// and waits 2 s per call for an answer a multiplexer or serial console never gives. The
/// board hides the cursor, so none is needed.
fn wipe<B: ratatui::backend::Backend>(term: &mut Terminal<B>) {
    let area = term.get_frame().area();
    let _ = term.resize(area);
}

/// The glyphs of one look.
pub(super) struct Glyphs {
    pub(super) ok: &'static str,
    pub(super) bad: &'static str,
    pub(super) warn: &'static str,
    spin: &'static [&'static str],
    pub(super) full: &'static str,
    pub(super) empty: &'static str,
    pub(super) dot: &'static str,
    pub(super) border: border::Set<'static>,
    track: &'static str,
    thumb: &'static str,
    pub(super) arrow: &'static str,
    /// Eighths of a cell, for a bar that ends inside one; none in ASCII.
    eighths: &'static [&'static str],
}

const UNICODE: Glyphs = Glyphs {
    ok: "✓",
    bad: "✗",
    warn: "!",
    spin: &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"],
    full: "█",
    empty: "░",
    dot: "·",
    border: border::ROUNDED,
    track: "│",
    thumb: "┃",
    arrow: "→",
    eighths: &["▏", "▎", "▍", "▌", "▋", "▊", "▉"],
};

const ASCII: Glyphs = Glyphs {
    ok: "+",
    bad: "x",
    warn: "!",
    spin: &["|", "/", "-", "\\"],
    full: "#",
    empty: "-",
    dot: "*",
    border: border::Set {
        top_left: "+",
        top_right: "+",
        bottom_left: "+",
        bottom_right: "+",
        vertical_left: "|",
        vertical_right: "|",
        horizontal_top: "-",
        horizontal_bottom: "-",
    },
    track: "|",
    thumb: "#",
    arrow: "->",
    eighths: &[],
};

/// The glyphs and styles `caps` can show.
pub(super) fn look(caps: Caps) -> (&'static Glyphs, Theme) {
    (if caps.unicode { &UNICODE } else { &ASCII }, Theme::new(caps.color))
}

/// The styles of one colour level. Without colour, bold and dim carry the emphasis.
pub(super) struct Theme {
    pub(super) dim: Style,
    pub(super) ok: Style,
    pub(super) bad: Style,
    pub(super) warn: Style,
    pub(super) accent: Style,
    pub(super) bold: Style,
}

impl Theme {
    fn new(level: Level) -> Theme {
        let color = |c: Color| if level == Level::None { Style::new() } else { Style::new().fg(c) };
        let dim = match level {
            Level::None => Style::new().add_modifier(Modifier::DIM),
            Level::Basic => Style::new().fg(Color::DarkGray),
            _ => Style::new().fg(Color::Indexed(244)),
        };
        let accent = match level {
            Level::True => Style::new().fg(Color::Rgb(86, 182, 194)),
            _ => color(Color::Cyan),
        };
        Theme {
            dim,
            ok: color(Color::Green),
            bad: color(Color::Red).add_modifier(Modifier::BOLD),
            warn: color(Color::Yellow),
            accent: accent.add_modifier(Modifier::BOLD),
            bold: Style::new().add_modifier(Modifier::BOLD),
        }
    }
}

/// An OSC 8 link the screen draws over cells it has drawn: `len` cells from (`x`, `y`).
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub x: u16,
    pub y: u16,
    pub len: u16,
    pub url: String,
}

/// One row of a pane: its line, and where in it a file name stands (column, width, address).
struct Row {
    line: Line<'static>,
    link: Option<(usize, usize, String)>,
}

impl From<Line<'static>> for Row {
    fn from(line: Line<'static>) -> Row {
        Row { line, link: None }
    }
}

/// A file's row: `lead` spans, then the name as a link when the file is there.
fn file_row(
    lead: Vec<Span<'static>>,
    name: &str,
    dir: &std::path::Path,
    mut rest: Vec<Span<'static>>,
    th: &Theme,
) -> Row {
    let col: usize = lead.iter().map(Span::width).sum();
    let path = super::split_file(name).0.unwrap_or(name);
    let found = [dir.join(path), path.into()].into_iter().find(|p| p.is_file());
    let mut spans = lead;
    spans.push(Span::styled(name.to_string(), if found.is_some() { th.accent } else { Style::new() }));
    spans.append(&mut rest);
    Row { line: Line::from(spans), link: found.map(|p| (col, name.chars().count(), board::file_url(&p))) }
}

const PASSES: usize = 0;
const LOG: usize = 1;
const DIAG: usize = 2;
const FILES: usize = 3;
const NAMES: [&str; 4] = ["Passes", "Log", "Diagnostics", "Files"];
/// The key that opens each pane.
const KEYS: [char; 4] = ['p', 'l', 'd', 'f'];

/// One pane's scroll: its first row, whether it follows the newest, and what the last frame drew.
#[derive(Clone, Copy, Debug, Default)]
struct Pane {
    pos: usize,
    follow: bool,
    len: usize,
    rows: usize,
    rect: Rect,
}

/// The view's own state: focus, scrolling, selection, help.
#[derive(Clone, Debug, Default)]
pub struct Ui {
    /// The pane shown over the whole body; none: the summary.
    open: Option<usize>,
    focus: usize,
    pane: [Pane; 4],
    sel: usize,
    help: bool,
    flash: Option<(String, Instant)>,
}

impl Ui {
    pub fn new() -> Ui {
        let follow = |n: usize| Pane { follow: n == LOG, ..Pane::default() };
        Ui { pane: [0, 1, 2, 3].map(follow), ..Ui::default() }
    }

    /// Moves the focused pane by `d` rows: its view, the diagnostics' selection.
    fn scroll(&mut self, n: usize, d: isize) {
        let p = &mut self.pane[n];
        let max = p.len.saturating_sub(p.rows);
        if n == DIAG {
            self.sel = self.sel.saturating_add_signed(d).min(p.len.saturating_sub(1));
            return;
        }
        let at = if p.follow { max } else { p.pos.min(max) };
        p.pos = at.saturating_add_signed(d).min(max);
        p.follow = p.pos == max;
    }

    fn jump(&mut self, n: usize, end: bool) {
        match n {
            DIAG => self.sel = if end { self.pane[DIAG].len.saturating_sub(1) } else { 0 },
            _ => (self.pane[n].pos, self.pane[n].follow) = (0, end),
        }
    }

    fn page(&self, n: usize) -> isize {
        self.pane[n].rows.saturating_sub(1).max(1) as isize
    }

    fn show(&mut self, n: usize) {
        (self.open, self.focus) = (Some(n), n);
    }

    /// Opens pane `n`, or closes it when it is open.
    fn toggle(&mut self, n: usize) {
        match self.open == Some(n) {
            true => self.open = None,
            false => self.show(n),
        }
    }

    fn say(&mut self, text: String) {
        self.flash = Some((text, Instant::now()));
    }
}

/// What a key or mouse event asks of the loop.
#[derive(Debug, PartialEq)]
enum Act {
    None,
    Quit,
    Stop,
    Open(usize),
}

impl Ui {
    fn key(&mut self, k: KeyEvent) -> Act {
        if k.kind == KeyEventKind::Release {
            return Act::None;
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let n = self.focus;
        let page = self.page(n);
        match k.code {
            KeyCode::Char('c' | 'd') if ctrl => return Act::Stop,
            KeyCode::Esc if self.help => self.help = false,
            KeyCode::Esc if self.open.is_some() => self.open = None,
            KeyCode::Char('q') | KeyCode::Esc => return Act::Quit,
            KeyCode::Char('?') => self.help = !self.help,
            KeyCode::Tab => self.show((n + 1) % 4),
            KeyCode::BackTab => self.show((n + 3) % 4),
            KeyCode::Char(c @ '1'..='4') => self.toggle(c as usize - '1' as usize),
            KeyCode::Char(c) if KEYS.contains(&c) => self.toggle(KEYS.iter().position(|&k| k == c).unwrap_or(0)),
            KeyCode::Char('r') => REBUILD.store(true, std::sync::atomic::Ordering::SeqCst),
            KeyCode::Up | KeyCode::Char('k') => self.scroll(n, -1),
            KeyCode::Down | KeyCode::Char('j') => self.scroll(n, 1),
            KeyCode::PageUp => self.scroll(n, -page),
            KeyCode::PageDown => self.scroll(n, page),
            KeyCode::Home | KeyCode::Char('g') => self.jump(n, false),
            KeyCode::End | KeyCode::Char('G') => self.jump(n, true),
            KeyCode::Enter => return Act::Open(n),
            _ => {}
        }
        Act::None
    }

    fn mouse(&mut self, m: event::MouseEvent) {
        let at = Position::new(m.column, m.row);
        let Some(n) = self.open.filter(|&n| self.pane[n].rect.contains(at)) else { return };
        match m.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                self.focus = n;
                self.scroll(n, if m.kind == MouseEventKind::ScrollUp { -3 } else { 3 });
            }
            MouseEventKind::Down(MouseButton::Left) => {
                self.focus = n;
                let p = self.pane[n];
                let row = usize::from(m.row.saturating_sub(p.rect.y + 1));
                if n == DIAG && row < p.rows {
                    self.sel = (p.pos + row).min(p.len.saturating_sub(1));
                }
            }
            _ => {}
        }
    }
}

/// Bytes as `12.3 KiB`.
fn size(bytes: u64) -> String {
    bytesize::ByteSize(bytes).to_string()
}

/// A bar of `width` cells: filled to `fraction`, else a block moving to and fro.
fn gauge(fraction: Option<f64>, width: usize, tick: usize, g: &Glyphs, th: &Theme) -> Vec<Span<'static>> {
    let (full, at) = match fraction {
        Some(f) => ((f.clamp(0.0, 1.0) * width as f64).round() as usize, 0),
        None => {
            let span = width.saturating_sub(3).max(1);
            let t = tick % (2 * span);
            (3.min(width), if t < span { t } else { 2 * span - t })
        }
    };
    let fill = |n: usize, s: &str| s.repeat(n);
    match fraction {
        Some(f) => {
            // whole cells, then the eighths of the one it ends in
            let eighths = (f.clamp(0.0, 1.0) * width as f64 * 8.0).round() as usize;
            let (whole, part) = match g.eighths.is_empty() {
                true => (full, ""),
                false => (eighths / 8, g.eighths.get((eighths % 8).wrapping_sub(1)).copied().unwrap_or("")),
            };
            let rest = width.saturating_sub(whole + usize::from(!part.is_empty()));
            vec![Span::styled(fill(whole, g.full) + part, th.ok), Span::styled(fill(rest, g.empty), th.dim)]
        }
        None => vec![
            Span::styled(fill(at, g.empty), th.dim),
            Span::styled(fill(full, g.full), th.ok),
            Span::styled(fill(width.saturating_sub(at + full), g.empty), th.dim),
        ],
    }
}

/// A pass done: its time against the longest, then what it read and set and why it ran.
/// E.g. `read 17 files → 3 pages`.
fn read(p: &Pass, g: &Glyphs) -> String {
    format!("read {} {} {}", plural(p.stats.files as usize, "file"), g.arrow, plural(p.stats.pages as usize, "page"))
}

/// The widest [`read`] of `v`'s passes: the column the rows' reasons start after.
fn read_width(v: &View, g: &Glyphs) -> usize {
    v.passes.iter().map(|p| read(p, g).chars().count()).max().unwrap_or(0)
}

/// `width`: the column of the reasons, so they align across the rows.
fn pass_row(p: &Pass, longest: Option<f64>, width: usize, g: &Glyphs, th: &Theme) -> Row {
    let mut spans = vec![Span::styled(format!("{} ", g.ok), th.ok), Span::raw(format!("pass {:<2} ", p.n))];
    if let Some(longest) = longest {
        spans.extend(gauge(Some(p.secs / longest), 8, 0, g, th));
        spans.push(Span::raw(" "));
    }
    spans.push(Span::raw(format!("{:>6.2} s  ", p.secs)));
    spans.push(Span::styled(format!("{:<width$}  ", read(p, g)), th.dim));
    spans.push(Span::raw(format!("{}  ", p.how)));
    // why the next pass ran: the files this one changed
    let why = match p.why.trim() {
        "" => String::new(),
        w if w.split(',').all(|f| f.trim().contains('.') && !f.trim().contains(' ')) => format!("rerun: {w} changed"),
        w => w.to_string(),
    };
    spans.push(Span::styled(why, th.dim));
    Row::from(Line::from(spans))
}

/// Cells of the files, pages, bytes and build gauges, which stand under each other.
const BUILD_GAUGE: usize = 14;

/// The running pass: a header and one gauge each of files, pages and bytes against the last build's.
fn now_rows(now: &Now, tick: usize, g: &Glyphs, th: &Theme) -> Vec<Row> {
    let spin = g.spin[tick % g.spin.len()];
    let share = now.fraction.map_or("  ?%".to_string(), |f| format!("{:>3}%", (f * 100.0) as u32));
    let page = now.page.map(|p| format!(" p.{p}")).unwrap_or_default();
    let mut head = vec![Span::styled(format!("{spin} "), th.accent), Span::raw(format!("{:<9}", board::pass_of(now)))];
    head.extend(gauge(now.fraction, 8, tick, g, th));
    head.push(Span::raw(format!(" {share} {}{page} ", board::timing(now))));
    head.push(Span::styled(now.file.clone(), th.accent));
    let (m, last) = (now.meter, now.last);
    let item = |name: &str, a: u64, b: Option<u64>, show: &dyn Fn(u64) -> String| {
        let mut spans = vec![Span::styled(format!("      {name:<6}"), th.dim)];
        match b.filter(|&b| b > 0) {
            Some(b) => {
                spans.extend(gauge(Some((a as f64 / b as f64).min(NOT_DONE)), BUILD_GAUGE, tick, g, th));
                spans.push(Span::raw(format!(" {}/{}", show(a), show(b))));
            }
            None => spans.push(Span::raw(show(a))),
        }
        Row::from(Line::from(spans))
    };
    let n = |v: u64| v.to_string();
    let mut all = vec![Span::styled(format!("      {:<6}", "build"), th.dim)];
    all.extend(gauge(now.overall, BUILD_GAUGE, tick, g, th));
    all.push(Span::raw(now.overall.map_or(String::new(), |o| format!(" {}%", (o * 100.0) as u32))));
    vec![
        Row::from(Line::from(head)),
        Row::from(Line::from(all)),
        item("files", m.files.into(), last.map(|l| l.files.into()), &n),
        item("pages", m.pages.into(), last.map(|l| l.pages.into()), &n),
        item("bytes", m.bytes, last.map(|l| l.bytes), &size),
    ]
}

/// The longest pass's seconds, the scale of the bars: none for one pass, a bar of times only compares.
fn longest(v: &View) -> Option<f64> {
    (v.passes.len() > 1).then(|| v.passes.iter().map(|p| p.secs).fold(0.0, f64::max).max(1e-3))
}

/// The running pass, the done ones, then the tools' rows.
fn pass_pane(v: &View, g: &Glyphs, th: &Theme) -> Vec<Row> {
    let (longest, width) = (longest(v), read_width(v, g));
    // the running pass first, then the done ones newest first: what matters stays in view
    let mut rows: Vec<Row> = v.now.iter().flat_map(|n| now_rows(n, v.tick, g, th)).collect();
    rows.extend(v.passes.iter().rev().map(|p| pass_row(p, longest, width, g, th)));
    rows.extend(v.tools.iter().map(|t| Line::from(Span::styled(format!("{} {t}", g.dot), th.dim)).into()));
    if rows.is_empty() {
        rows.push(Line::from(Span::styled("waiting for the first pass", th.dim)).into());
    }
    rows
}

/// The engine's output, or the board's own lines before it printed any.
fn log_pane(v: &View, th: &Theme) -> Vec<Row> {
    let lines = if v.output.is_empty() { &v.log } else { &v.output };
    let style = |l: &str| match () {
        _ if l.starts_with('!') || l.contains("Error") => th.bad,
        _ if l.contains("Warning") => th.warn,
        _ => Style::new(),
    };
    lines.iter().map(|l| Line::from(Span::styled(l.trim().to_string(), style(l))).into()).collect()
}

/// The directory the document is in: the files findings name are relative to it or to here.
fn dir(v: &View) -> std::path::PathBuf {
    std::path::Path::new(&v.doc).parent().map(Into::into).unwrap_or_default()
}

/// A finding is `file:line  code  message`; the errors come first.
fn diag_pane(v: &View, g: &Glyphs, th: &Theme) -> Vec<Row> {
    let errors: usize = v.findings.iter().map(|f| f.1).sum();
    let dir = dir(v);
    let mut rows = Vec::new();
    for (i, m) in v.messages.iter().enumerate() {
        let (at, rest) = m.split_once(char::is_whitespace).unwrap_or((m, ""));
        let (icon, style) = if i < errors { (g.bad, th.bad) } else { (g.warn, th.warn) };
        let lead = vec![Span::styled(format!("{icon} "), style)];
        rows.push(file_row(lead, at, &dir, vec![Span::raw(format!(" {}", rest.trim_start()))], th));
    }
    if rows.is_empty() {
        let text = if v.history.is_empty() { "none yet" } else { "none" };
        rows.push(Line::from(Span::styled(text, th.dim)).into());
    }
    rows
}

/// The files the engine wrote.
fn file_pane(v: &View, g: &Glyphs, th: &Theme) -> Vec<Row> {
    let dir = dir(v);
    let mut rows: Vec<Row> = v
        .files
        .iter()
        .map(|(name, pages, bytes)| {
            let lead = vec![Span::styled(format!("{} ", g.ok), th.ok)];
            let pages = if *pages > 0 { format!("  {}", plural(*pages as usize, "page")) } else { String::new() };
            let rest = vec![Span::styled(format!("{pages}  {}", size(*bytes)), th.dim)];
            file_row(lead, name, &dir, rest, th)
        })
        .collect();
    if rows.is_empty() {
        rows.push(Line::from(Span::styled("none yet", th.dim)).into());
    }
    rows
}

/// One pane in `area`: bordered, titled, its rows from the scroll position, a scrollbar when
/// they do not fit. The links of the visible rows go to `links`.
fn pane(
    f: &mut Frame,
    (area, n): (Rect, usize),
    info: String,
    rows: Vec<Row>,
    ui: &mut Ui,
    (g, th): (&Glyphs, &Theme),
    links: &mut Vec<Link>,
) {
    ui.pane[n].rect = area;
    if area.is_empty() {
        return;
    }
    let focused = ui.focus == n;
    let border = if focused { th.accent } else { th.dim };
    let title =
        Line::from(vec![Span::styled(format!(" {} {} ", n + 1, NAMES[n]), if focused { th.accent } else { th.bold })]);
    let block = Block::bordered().border_set(g.border).border_style(border).title(title);
    let block = if info.is_empty() {
        block
    } else {
        block.title(Line::from(Span::styled(format!(" {info} "), th.dim)).right_aligned())
    };
    let inner = block.inner(area);
    f.render_widget(block, area);
    let (len, h) = (rows.len(), usize::from(inner.height));
    let max = len.saturating_sub(h);
    let sel = ui.sel.min(len.saturating_sub(1));
    let p = &mut ui.pane[n];
    (p.len, p.rows) = (len, h);
    p.pos = match n {
        DIAG if sel < p.pos => sel,
        DIAG if h > 0 && sel >= p.pos + h => sel + 1 - h,
        _ if p.follow => max,
        _ => p.pos,
    }
    .min(max);
    let pos = p.pos;
    let mut lines = Vec::new();
    for (i, row) in rows.into_iter().skip(pos).take(h).enumerate() {
        push_link(links, inner, i, row.link);
        let selected = n == DIAG && pos + i == sel && !row.line.spans.is_empty() && len > 0;
        let sel_style = if focused { Style::new().add_modifier(Modifier::REVERSED) } else { th.bold };
        lines.push(if selected { row.line.patch_style(sel_style) } else { row.line });
    }
    f.render_widget(Paragraph::new(lines), inner);
    if len > h {
        let bar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .symbols(scrollbar::Set { track: g.track, thumb: g.thumb, begin: "", end: "" })
            .begin_symbol(None)
            .end_symbol(None)
            .style(border);
        let mut state = ScrollbarState::new(max + 1).position(pos).viewport_content_length(h);
        f.render_stateful_widget(bar, area.inner(Margin::new(0, 1)), &mut state);
    }
}

/// The summary: the running pass (or the last build's passes and files), the findings, the
/// newest log line.
fn summary(v: &View, g: &Glyphs, th: &Theme) -> Vec<Row> {
    let mut rows: Vec<Row> = match &v.now {
        Some(now) => now_rows(now, v.tick, g, th).into_iter().take(2).collect(),
        // what the build made first, then the findings, then the passes: a short screen keeps the top
        // (the engine's output: the tools' files are in the files pane)
        None => {
            file_pane(v, g, th).into_iter().zip(&v.files).filter(|(_, f)| f.1 > 0).map(|(r, _)| r).take(2).collect()
        }
    };
    let (errors, warnings) = v.findings.iter().fold((0, 0), |(a, b), f| (a + f.1, b + f.2));
    if !v.history.is_empty() || errors + warnings > 0 {
        let head = format!("{}, {}{}", plural(errors, "error"), plural(warnings, "warning"), v.delta);
        let style = if errors > 0 { th.bad } else { th.bold };
        rows.push(Line::from(Span::styled(head, style)).into());
        let diags = diag_pane(v, g, th);
        let more = diags.len().saturating_sub(SHOWN);
        if !v.messages.is_empty() {
            rows.extend(diags.into_iter().take(SHOWN));
        }
        if more > 0 && !v.messages.is_empty() {
            rows.push(Line::from(Span::styled(format!("… {more} more: d"), th.dim)).into());
        }
    }
    if v.now.is_none() && !v.passes.is_empty() {
        let (longest, width) = (longest(v), read_width(v, g));
        rows.extend(v.passes.iter().map(|p| pass_row(p, longest, width, g, th)));
    }
    if let (Some(_), Some(last)) = (&v.now, v.output.last().or(v.log.last()).filter(|l| !l.trim().is_empty())) {
        rows.push(Line::from(Span::styled(last.trim().to_string(), th.dim)).into());
    }
    rows
}

/// Findings the summary lists before it points at the pane.
const SHOWN: usize = 5;

/// The link of row `i` of `area` (column, width, url), cut to the area's width.
fn push_link(links: &mut Vec<Link>, area: Rect, i: usize, link: Option<(usize, usize, String)>) {
    let Some((col, width, url)) = link else { return };
    let room = usize::from(area.width).saturating_sub(col);
    if room > 0 {
        links.push(Link { x: area.x + col as u16, y: area.y + i as u16, len: width.min(room) as u16, url });
    }
}

/// `rows` from the top of `area`, without a frame; their links to `links`.
fn bare(f: &mut Frame, area: Rect, rows: Vec<Row>, links: &mut Vec<Link>) {
    let mut lines = Vec::new();
    for (i, row) in rows.into_iter().take(usize::from(area.height)).enumerate() {
        push_link(links, area, i, row.link);
        lines.push(row.line);
    }
    f.render_widget(Paragraph::new(lines), area);
}

/// The whole screen for `v`. Returns the links to lay over what was drawn ([`overlay`]).
pub fn draw(f: &mut Frame, v: &View, ui: &mut Ui, caps: Caps) -> Vec<Link> {
    let (g, th) = look(caps);
    let area = f.area();
    let mut links = Vec::new();
    // any size shows something: the info line, the keys and the margins go first as rows run out
    let (info_rows, foot_rows) = (u16::from(area.height >= 6), u16::from(area.height >= 3));
    let [head, body, foot] =
        Layout::vertical([Constraint::Length(1 + info_rows), Constraint::Min(0), Constraint::Length(foot_rows)])
            .areas(area);
    let spin = g.spin[v.tick % g.spin.len()];
    let state = match (&v.now, v.history.first()) {
        (Some(now), _) => Span::styled(format!("{spin} pass {}", now.pass), th.accent),
        (None, Some(last)) if last[3].starts_with("ok") => Span::styled(format!("{} {}", g.ok, last[3]), th.ok),
        (None, Some(last)) if last[3] == "skipped" => Span::styled(format!("{} skipped", g.ok), th.ok),
        (None, Some(last)) => Span::styled(format!("{} {}", g.bad, last[3]), th.bad),
        (None, None) => Span::styled(format!("{spin} starting"), th.dim),
    };
    // the last build's time and clock, also while the next one runs
    let took = v.history.first().map(|h| {
        let label = if v.now.is_some() { "last " } else { "" };
        Span::styled(format!("  {label}{} {} {}", h[2], g.dot, &h[0][..5.min(h[0].len())]), th.dim)
    });
    let title = Line::from(vec![Span::styled("satex compile ", th.accent), Span::styled(v.doc.clone(), th.bold)]);
    // the time yields to the title on a narrow screen
    let room = usize::from(head.width).saturating_sub(title.width() + state.width() + 1);
    let took = took.filter(|t| t.width() <= room);
    let state = Line::from([Some(state), took].into_iter().flatten().collect::<Vec<_>>());
    let [left, right] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(state.width() as u16 + 1)]).areas(head);
    f.render_widget(Paragraph::new(title), left);
    f.render_widget(Paragraph::new(state).alignment(Alignment::Right), Rect { height: 1, ..right });
    let sep = format!(" {} ", g.dot);
    let format = (!matches!(v.format.as_str(), "" | "-")).then(|| format!("preamble format: {}", v.format));
    let via = format!("{} via {}", v.engine, v.system);
    let info: Vec<String> = [Some(via), format, Some(v.plan.clone()), Some(v.warm.clone()), Some(v.memoize.clone())]
        .into_iter()
        .flatten()
        .filter(|s| !s.trim().is_empty() && s != " via ")
        .collect();
    if info_rows > 0 {
        let info_area = Rect { y: head.y + 1, height: 1, ..head };
        f.render_widget(Paragraph::new(Span::styled(info.join(&sep), th.dim)), info_area);
    }

    if ui.open.is_none() {
        let margin = Margin::new(u16::from(body.width >= 40), u16::from(body.height >= 8));
        bare(f, body.inner(margin), summary(v, g, &th), &mut links);
    }
    let pass_info = match v.now {
        Some(_) => String::new(),
        None => v.history.first().map(|h| format!("{}  {}", h[1], h[2])).unwrap_or_default(),
    };
    let (errors, warnings) = v.findings.iter().fold((0, 0), |(a, b), f| (a + f.1, b + f.2));
    let diag_info = format!("{}, {}{}", plural(errors, "error"), plural(warnings, "warning"), v.delta);
    let log_info = match ui.pane[LOG].follow {
        true => "follow".to_string(),
        false => format!("{}/{}", ui.pane[LOG].pos + ui.pane[LOG].rows, ui.pane[LOG].len),
    };
    let style = (g, &th);
    let files = format!("{}", v.files.len());
    match ui.open {
        Some(PASSES) => pane(f, (body, PASSES), pass_info, pass_pane(v, g, &th), ui, style, &mut links),
        Some(LOG) => pane(f, (body, LOG), log_info, log_pane(v, &th), ui, style, &mut links),
        Some(DIAG) => pane(f, (body, DIAG), diag_info, diag_pane(v, g, &th), ui, style, &mut links),
        Some(_) => pane(f, (body, FILES), files, file_pane(v, g, &th), ui, style, &mut links),
        None => {}
    }

    let flash = ui.flash.as_ref().filter(|(_, at)| at.elapsed() < Duration::from_secs(4)).map(|(t, _)| t.clone());
    let left = flash.unwrap_or_else(|| if v.watch.is_empty() { "single build".into() } else { v.watch.clone() });
    let keys = match (ui.open.is_some(), usize::from(foot.width) >= left.chars().count() + 50) {
        (true, true) => "j/k scroll  Tab next  Esc back  ? help  q quit",
        (false, true) => "d diagnostics  l log  p passes  f files  ? help  q quit",
        _ => "? help  q quit",
    };
    let [l, r] = Layout::horizontal([Constraint::Min(0), Constraint::Length(keys.len() as u16 + 1)]).areas(foot);
    f.render_widget(Paragraph::new(Span::raw(left)), l);
    f.render_widget(Paragraph::new(Span::styled(keys, th.dim)).alignment(Alignment::Right), r);
    if ui.help {
        links.clear();
        help(f, g, &th);
    }
    if caps.color == Level::None {
        for c in &mut f.buffer_mut().content {
            (c.fg, c.bg) = (Color::Reset, Color::Reset);
        }
    }
    links
}

/// The keys, over the middle of the screen.
fn help(f: &mut Frame, g: &Glyphs, th: &Theme) {
    let keys = [
        ("d l p f", "diagnostics, log, passes, files"),
        ("Tab  S-Tab  1-4", "next pane, previous, by number"),
        ("Esc", "back to the summary"),
        ("j k  Up Down", "scroll, or move the selection"),
        ("PgUp PgDn", "scroll a page"),
        ("Home  End", "top, bottom (End follows the log)"),
        ("mouse wheel", "scroll the pane under it"),
        ("Enter", "open file:line in $EDITOR"),
        ("r", "rebuild"),
        ("?", "this help"),
        ("q", "quit"),
        ("Ctrl-C", "stop the build"),
    ];
    let lines: Vec<Line> = keys
        .iter()
        .map(|(k, d)| Line::from(vec![Span::styled(format!(" {k:<16}"), th.accent), Span::raw(*d)]))
        .collect();
    let (w, h) = (52.min(f.area().width), (lines.len() as u16 + 2).min(f.area().height));
    let area = Rect::new(f.area().width.saturating_sub(w) / 2, f.area().height.saturating_sub(h) / 2, w, h);
    f.render_widget(Clear, area);
    let block = Block::bordered().border_set(g.border).border_style(th.accent).title(" Keys ");
    f.render_widget(Paragraph::new(lines).block(block), area);
}

/// Writes the links over the cells just drawn: each one's text again, between OSC 8 start and end.
fn overlay(backend: &mut CrosstermBackend<std::io::Stderr>, buf: &Buffer, links: &[Link]) -> std::io::Result<()> {
    for l in links {
        let cells: Vec<_> = (l.x..l.x + l.len).map(|x| (x, l.y, &buf[(x, l.y)])).collect();
        write!(backend, "\x1b]8;;{}\x1b\\", l.url)?;
        Backend::draw(backend, cells.into_iter())?;
        write!(backend, "\x1b]8;;\x1b\\")?;
    }
    Ok(())
}

/// The terminal's modes the screen sets, and gives back.
#[cfg(unix)]
const LEAVE: &str = "\x1b[?1006l\x1b[?1015l\x1b[?1003l\x1b[?1002l\x1b[?1000l\x1b[?25h\x1b[?1049l";

/// Serializes drawing and the restore: nothing is drawn once the terminal is given back.
static DRAW: Mutex<()> = Mutex::new(());
/// Findings picked with Enter where no editor is set: printed after the screen closes.
static PICKED: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The terminal's settings and descriptor as they were, for a signal's restore: no lock, no
/// allocation there.
#[cfg(unix)]
static RAW: OnceLock<(libc::c_int, libc::termios)> = OnceLock::new();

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

/// Saves the terminal's settings and takes SIGTERM and SIGHUP, so a kill gives the terminal back.
#[cfg(unix)]
fn catch_signals() {
    let Ok(tty) = std::fs::File::open("/dev/tty") else { return };
    use std::os::fd::IntoRawFd;
    let fd = tty.into_raw_fd();
    // SAFETY: a zeroed termios is plain data that `tcgetattr` fills; `signal` installs a handler
    // that only makes async-signal-safe calls.
    unsafe {
        let mut t: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(fd, &mut t) == 0 && RAW.set((fd, t)).is_ok() {
            let handler = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
            libc::signal(libc::SIGTERM, handler);
            libc::signal(libc::SIGHUP, handler);
        }
    }
}

/// The full screen, on stderr's terminal in raw mode on the alternate screen. A thread draws it
/// and reads the keys; the build is never waited for. Ended by [`restore`], the drop, a panic,
/// `q` (between builds: the watch sees [`QUIT`]) and Ctrl+C.
pub struct Screen(Option<std::thread::JoinHandle<()>>);

pub(super) type Term = Terminal<CrosstermBackend<std::io::Stderr>>;

fn enter() -> std::io::Result<()> {
    enable_raw_mode()?;
    execute!(std::io::stderr(), EnterAlternateScreen, EnableMouseCapture, cursor::Hide)
}

fn leave() {
    let _ = execute!(std::io::stderr(), DisableMouseCapture, LeaveAlternateScreen, cursor::Show);
    let _ = disable_raw_mode();
}

/// Takes the terminal: raw mode, the alternate screen, and given back on a signal, a panic or [`restore`].
pub(super) fn take() -> Option<Term> {
    #[cfg(unix)]
    catch_signals();
    // a terminal that reports no size (a bare pty) gets the classic 80x24
    let sized = ratatui::crossterm::terminal::size().is_ok_and(|(w, h)| w > 0 && h > 0);
    let viewport =
        if sized { Viewport::Fullscreen } else { Viewport::Fixed(Rect::new(0, 0, SIZE.0 as u16, SIZE.1 as u16)) };
    let mut term: Term =
        Terminal::with_options(CrosstermBackend::new(std::io::stderr()), TerminalOptions { viewport }).ok()?;
    enter().ok()?;
    SCREEN.store(true, std::sync::atomic::Ordering::SeqCst);
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        hook(info);
    }));
    wipe(&mut term);
    Some(term)
}

impl Screen {
    /// Takes the terminal. None (the lines stay): stderr is no terminal that can take it.
    /// Unless `explicit`, a terminal that is [`wanted`] only.
    pub fn open(explicit: bool) -> Option<Screen> {
        if !capable() || !(explicit || wanted()) {
            return None;
        }
        let mut term = take()?;
        Some(Screen(std::thread::Builder::new().name("screen".into()).spawn(move || run(&mut term)).ok()))
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        restore();
        if let Some(thread) = self.0.take() {
            let _ = thread.join();
        }
    }
}

/// Gives the terminal back as it was: main screen, cursor, cooked mode. Once. Then the findings
/// picked without an editor.
pub fn restore() {
    let _draw = lock(&DRAW);
    if !SCREEN.swap(false, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    leave();
    let picked = std::mem::take(&mut *lock(&PICKED));
    picked.iter().for_each(|p| eprintln!("{p}"));
}

/// The loop: a frame, then the events of the next 100 ms.
fn run(term: &mut Term) {
    let (caps, mut ui) = (caps(), Ui::new());
    let mut tick = 0;
    loop {
        {
            let _draw = lock(&DRAW);
            if !SCREEN.load(std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            // stray writes to the terminal (other threads' stderr) are painted over now and then
            if tick % 30 == 29 {
                wipe(term);
            }
            let mut view = board::snapshot();
            (view.tick, tick) = (tick, tick + 1);
            let mut links = Vec::new();
            let done = term.draw(|f| links = draw(f, &view, &mut ui, caps));
            if let (Ok(done), true) = (done, caps.links && !links.is_empty()) {
                let buf = done.buffer.clone();
                let _ = overlay(term.backend_mut(), &buf, &links).and_then(|()| Write::flush(term.backend_mut()));
            }
        }
        let mut act = Act::None;
        while event::poll(Duration::from_millis(100)).unwrap_or(false) {
            match event::read() {
                Ok(Event::Key(k)) => act = ui.key(k),
                Ok(Event::Mouse(m)) => ui.mouse(m),
                Ok(Event::Resize(..)) | Ok(_) => {}
                Err(_) => return,
            }
            if act != Act::None || !SCREEN.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
        }
        match act {
            Act::Stop => {
                restore();
                board::stop_engine();
                crate::cli::exit::Exit::Interrupted.exit();
            }
            Act::Quit if board::busy() => {
                restore();
                crate::cli::exit::Exit::Ok.exit();
            }
            Act::Quit => QUIT.store(true, std::sync::atomic::Ordering::SeqCst),
            Act::Open(n) => open(term, &mut ui, n),
            Act::None => {}
        }
    }
}

/// Enter on a finding opens it in `$VISUAL`/`$EDITOR` (the screen waits for it), else names it.
/// On a file: its path.
fn open(term: &mut Term, ui: &mut Ui, n: usize) {
    let view = board::snapshot();
    let pick = match n {
        DIAG => view.messages.get(ui.sel).and_then(|m| m.split_whitespace().next()).map(str::to_string),
        FILES => view.files.get(ui.pane[FILES].pos.min(view.files.len().saturating_sub(1))).map(|f| f.0.clone()),
        _ => None,
    };
    let Some(at) = pick else { return };
    let (file, line) = at.rsplit_once(':').filter(|(_, l)| l.parse::<u32>().is_ok()).unwrap_or((&at, ""));
    let dir = dir(&view);
    let path = [dir.join(file), file.into()].into_iter().find(|p| p.exists()).unwrap_or(file.into());
    let editor = std::env::var("VISUAL").or_else(|_| std::env::var("EDITOR")).ok().filter(|e| !e.trim().is_empty());
    let (Some(editor), true) = (editor, n == DIAG) else {
        ui.say(at.clone());
        lock(&PICKED).push(at);
        return;
    };
    // a path with spaces is one program, not a program and its options
    let mut words: Vec<&str> = match std::path::Path::new(&editor).is_file() {
        true => vec![&editor],
        false => editor.split_whitespace().collect(),
    };
    let cmd = words.remove(0);
    let configured = crate::project::config::Config::discover(&dir).editors;
    let args = editor_args(&configured, cmd, &path.display().to_string(), line);
    let _draw = lock(&DRAW);
    leave();
    let status = std::process::Command::new(cmd).args(words).args(args).status();
    let _ = enter();
    wipe(term);
    if let Err(e) = status {
        ui.say(format!("{cmd}: {e}"));
    }
}

/// The arguments that open `file` at `line` (empty: none) in the editor `cmd`, after `configured` and
/// `editors.txt`.
fn editor_args(
    configured: &std::collections::BTreeMap<String, String>,
    cmd: &str,
    file: &str,
    line: &str,
) -> Vec<String> {
    // `code.cmd` is `code`
    let name = std::path::Path::new(cmd).file_stem().and_then(|n| n.to_str()).unwrap_or(cmd);
    let known = include_str!("editors.txt").lines().filter(|l| !l.starts_with('#'));
    let template = configured
        .get(name)
        .map(String::as_str)
        .or_else(|| known.filter_map(|l| l.split_once(' ')).find(|(n, _)| *n == name).map(|(_, t)| t));
    match template.filter(|_| !line.is_empty()) {
        // split before the path goes in: one with spaces stays one argument
        Some(t) => t.split_whitespace().map(|w| w.replace("{line}", line).replace("{file}", file)).collect(),
        None => vec![file.to_string()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;

    /// A terminal that never answers the cursor query: asking panics.
    struct Mute(TestBackend);
    impl ratatui::backend::Backend for Mute {
        type Error = std::convert::Infallible;
        fn draw<'a, I>(&mut self, c: I) -> Result<(), Self::Error>
        where
            I: Iterator<Item = (u16, u16, &'a ratatui::buffer::Cell)>,
        {
            self.0.draw(c)
        }
        fn hide_cursor(&mut self) -> Result<(), Self::Error> {
            self.0.hide_cursor()
        }
        fn show_cursor(&mut self) -> Result<(), Self::Error> {
            self.0.show_cursor()
        }
        fn get_cursor_position(&mut self) -> Result<ratatui::layout::Position, Self::Error> {
            panic!("asked the terminal for its cursor");
        }
        fn set_cursor_position<P: Into<ratatui::layout::Position>>(&mut self, p: P) -> Result<(), Self::Error> {
            self.0.set_cursor_position(p)
        }
        fn clear(&mut self) -> Result<(), Self::Error> {
            self.0.clear()
        }
        fn clear_region(&mut self, t: ratatui::backend::ClearType) -> Result<(), Self::Error> {
            self.0.clear_region(t)
        }
        fn size(&self) -> Result<ratatui::layout::Size, Self::Error> {
            self.0.size()
        }
        fn window_size(&mut self) -> Result<ratatui::backend::WindowSize, Self::Error> {
            self.0.window_size()
        }
        fn flush(&mut self) -> Result<(), Self::Error> {
            self.0.flush()
        }
    }

    /// Clearing sends no cursor query (`ESC[6n`). Bug pinned: `Terminal::clear` sent it, and a
    /// terminal that never answers (a multiplexer, a serial console, a CI pty) held
    /// `compile --tui` 2 s per clear, so the board never showed.
    #[test]
    fn each_editor_is_told_the_line_its_way() {
        let mut configured = std::collections::BTreeMap::new();
        let args = |c: &std::collections::BTreeMap<_, _>, e| super::editor_args(c, e, "a b.tex", "7").join("|");
        assert_eq!(args(&configured, "/usr/bin/vim"), "+7|a b.tex");
        assert_eq!(args(&configured, "windsurf"), "-g|a b.tex:7");
        assert_eq!(args(&configured, "code.cmd"), "-g|a b.tex:7");
        // an editor satex does not know gets no flag it might take for a file
        assert_eq!(args(&configured, "myeditor"), "a b.tex");
        configured.insert("myeditor".to_string(), "--at={line} {file}".to_string());
        assert_eq!(args(&configured, "myeditor"), "--at=7|a b.tex");
    }

    #[test]
    fn wiping_the_screen_never_asks_for_the_cursor() {
        let mut term = Terminal::new(Mute(TestBackend::new(20, 5))).unwrap();
        wipe(&mut term);
    }

    const ALL: Caps = Caps { unicode: true, color: Level::True, links: true };

    fn sample() -> View {
        let pass = |n, secs, how: &str, why: &str, files, pages, bytes| Pass {
            n,
            secs,
            how: how.into(),
            why: why.into(),
            stats: board::Stats { pages, files, bytes, millis: 0, format: false },
        };
        View {
            doc: "thesis.tex".into(),
            engine: "pdflatex".into(),
            system: "satex".into(),
            format: "used".into(),
            warm: "warm engine".into(),
            memoize: "memoize: 3 pictures".into(),
            plan: "~2 passes (max 4)".into(),
            passes: vec![pass(1, 2.0, "format", "thesis.aux changed", 41, 9, 120_000)],
            now: Some(Now {
                pass: 2,
                secs: 0.5,
                last_secs: Some(1.0),
                fraction: Some(0.5),
                page: Some(12),
                file: "chap3.tex".into(),
                meter: board::Stats { pages: 5, files: 20, bytes: 60_000, millis: 0, format: false },
                last: Some(board::Stats { pages: 10, files: 40, bytes: 120_000, millis: 1000, format: false }),
                of: Some(3),
                overall: Some(0.4),
                eta: Some(0.5),
                stall: None,
            }),
            tools: vec!["bibtex skipped (unchanged)".into()],
            findings: vec![("chap3.tex".into(), 1, 2), ("thesis.tex".into(), 0, 1)],
            messages: vec![
                "chap3.tex:12                 E001  Undefined control sequence".into(),
                "chap3.tex:40                 W004  Overfull hbox (3.2pt too wide)".into(),
                "chap3.tex:77                 W010  Citation `knuth' undefined".into(),
                "thesis.tex:5                 W002  Font shape not available".into(),
            ],
            delta: " (+1 new)".into(),
            watch: "watching 22 files, auto-rebuild".into(),
            history: vec![["12:00:00".into(), "2 passes".into(), "3.10 s".into(), "1 error".into()]],
            log: vec!["plan".into()],
            output: (1..=60).map(|i| format!("(./chap{i}.tex [{i}]")).collect(),
            files: vec![("thesis.pdf".into(), 9, 120_000)],
            ..View::default()
        }
    }

    /// The screen as the rows of text a user reads, trailing blanks cut, and the links drawn.
    fn show(view: &View, ui: &mut Ui, caps: Caps, (w, h): (u16, u16)) -> (String, Vec<Link>) {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        let mut links = Vec::new();
        term.draw(|f| links = draw(f, view, ui, caps)).unwrap();
        let buf = term.backend().buffer();
        let rows = (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>());
        (rows.map(|r| r.trim_end().to_string()).collect::<Vec<_>>().join("\n"), links)
    }

    /// Compares `text` with tests/golden/`name`.txt; `BLESS=1` writes it instead.
    fn golden(name: &str, text: &str) {
        let path = format!("{}/../../tests/golden/{name}.txt", env!("CARGO_MANIFEST_DIR"));
        if std::env::var_os("BLESS").is_some() {
            std::fs::write(&path, format!("{text}\n")).unwrap();
        }
        let want = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text, want.trim_end_matches('\n'), "{text}");
    }

    /// The summary at 120x30 with Unicode, as a build starts. Pins the first screen users see:
    /// a change here is deliberate.
    #[test]
    fn the_wide_screen_in_unicode() {
        let (text, _) = show(&sample(), &mut Ui::new(), Caps { links: false, ..ALL }, (120, 30));
        golden("screen_wide", &text);
    }

    /// The summary at 70x26 in ASCII: no box-drawing or braille glyph anywhere. Pins the
    /// fallback of a terminal without Unicode.
    #[test]
    fn the_stacked_screen_in_ascii() {
        let (text, _) = show(&sample(), &mut Ui::new(), Caps::PLAIN, (70, 26));
        assert!(text.is_ascii(), "{text}");
        golden("screen_ascii", &text);
    }

    /// A finished build names each pass and what it read and set; its time bar shows only when
    /// there are passes to compare. Pins a lone full bar with an unlabelled size beside the PDF's
    /// own, read as two sizes of one file (2026-12-17).
    #[test]
    fn a_done_pass_says_what_it_read_and_set() {
        let mut view = View { now: None, ..sample() };
        let (one, _) = show(&view, &mut Ui::new(), Caps { unicode: true, ..Caps::PLAIN }, (120, 30));
        let row = one.lines().find(|l| l.contains("pass 1")).expect(&one).to_string();
        assert!(row.contains("read 41 files → 9 pages") && !row.contains('█'), "{row}");
        view.passes.push(Pass { n: 2, secs: 1.0, ..view.passes[0].clone() });
        let (two, _) = show(&view, &mut Ui::new(), Caps { unicode: true, ..Caps::PLAIN }, (120, 30));
        assert!(two.lines().any(|l| l.contains("pass 2") && l.contains('█')), "{two}");
        let (short, _) = show(&view, &mut Ui::new(), Caps { unicode: true, ..Caps::PLAIN }, (100, 12));
        golden("screen_done", &short);
    }

    /// Panes open on demand: the summary shows none, `l` opens the log over the body, Tab
    /// moves to the next pane, `l` again or Esc goes back. A one-row screen still shows the
    /// title. Pins a pane drawn unasked, a key opening another pane, and Esc quitting from one.
    #[test]
    fn panes_open_on_demand_and_the_tiniest_screen_shows_none() {
        let mut ui = Ui::new();
        let (none, _) = show(&sample(), &mut ui, ALL, (60, 14));
        assert!(!none.contains("1 Passes") && !none.contains("2 Log"), "{none}");
        ui.key(KeyEvent::from(KeyCode::Char('l')));
        let (log, _) = show(&sample(), &mut ui, ALL, (60, 14));
        assert!(log.contains("2 Log") && log.contains("(./chap60.tex [60]"), "{log}");
        ui.key(KeyEvent::from(KeyCode::Tab));
        let (diag, _) = show(&sample(), &mut ui, ALL, (60, 14));
        assert!(diag.contains("3 Diagnostics") && !diag.contains("2 Log"), "{diag}");
        assert_eq!(ui.key(KeyEvent::from(KeyCode::Esc)), Act::None);
        let (back, _) = show(&sample(), &mut ui, ALL, (60, 14));
        assert!(!back.contains("3 Diagnostics"), "{back}");
        assert_eq!(ui.key(KeyEvent::from(KeyCode::Esc)), Act::Quit);
        // never "too small": the state first, then what fits
        let (tiny, _) = show(&sample(), &mut ui, ALL, (20, 5));
        assert!(tiny.contains("satex") && !tiny.contains("too small"), "{tiny}");
        let (one, _) = show(&sample(), &mut ui, ALL, (30, 1));
        assert!(one.starts_with("satex compile"), "{one}");
    }

    /// The log follows its end until scrolled, End follows again, Home shows the first line, a
    /// page moves by the pane's height less one. Pins a log that jumps back while following or
    /// cannot return to the end.
    #[test]
    fn the_log_follows_scrolls_and_follows_again() {
        let (mut ui, v) = (Ui::new(), sample());
        ui.show(LOG);
        let size = (120, 30);
        let (end, _) = show(&v, &mut ui, ALL, size);
        assert!(end.contains("chap60.tex") && end.contains("follow"), "{end}");
        ui.key(KeyEvent::from(KeyCode::Home));
        let (top, _) = show(&v, &mut ui, ALL, size);
        assert!(top.contains("chap1.tex") && !top.contains("chap60.tex") && !top.contains("follow"), "{top}");
        ui.key(KeyEvent::from(KeyCode::PageDown));
        let (page, _) = show(&v, &mut ui, ALL, size);
        assert!(!page.contains("(./chap1.tex"), "{page}");
        ui.key(KeyEvent::from(KeyCode::End));
        let (end, _) = show(&v, &mut ui, ALL, size);
        assert!(end.contains("chap60.tex") && end.contains("follow"), "{end}");
    }

    /// j and k move the diagnostics' selection within the list, and Enter asks to open the
    /// selected one. Pins a selection that leaves the list or opens another row.
    #[test]
    fn the_selection_moves_within_the_diagnostics_and_enter_opens_it() {
        let (mut ui, v) = (Ui::new(), sample());
        ui.show(DIAG);
        show(&v, &mut ui, ALL, (120, 30));
        let key = |ui: &mut Ui, c| ui.key(KeyEvent::from(KeyCode::Char(c)));
        (0..10).for_each(|_| {
            key(&mut ui, 'j');
        });
        assert_eq!(ui.sel, 3, "stops at the last of four");
        key(&mut ui, 'k');
        assert_eq!((ui.sel, ui.key(KeyEvent::from(KeyCode::Enter))), (2, Act::Open(DIAG)));
        assert_eq!(ui.key(KeyEvent::from(KeyCode::Char('q'))), Act::Quit);
        assert_eq!(ui.key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)), Act::Stop);
    }

    /// With links on, existing files' names are `file://` links within the screen, in the
    /// summary's findings and the files pane; without, none. Pins links that point at nothing
    /// or are drawn on a terminal that cannot show them.
    #[test]
    fn existing_files_are_links_where_the_terminal_has_them() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).join("target/scratch/tui-links");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("chap3.tex"), "x").unwrap();
        std::fs::write(dir.join("thesis.pdf"), "x").unwrap();
        let mut v = sample();
        v.doc = format!("{}/thesis.tex", dir.display());
        let (_, links) = show(&v, &mut Ui::new(), ALL, (120, 30));
        let urls: Vec<&str> = links.iter().map(|l| l.url.as_str()).collect();
        assert!(urls.iter().any(|u| u.starts_with("file://") && u.ends_with("/chap3.tex")), "{urls:?}");
        let mut files = Ui::new();
        files.show(FILES);
        let (_, written) = show(&v, &mut files, ALL, (120, 30));
        assert!(written.iter().any(|l| l.url.ends_with("/thesis.pdf")), "{written:?}");
        assert!(links.iter().all(|l| l.x + l.len <= 120 && l.y < 30));
        let mut ui = Ui::new();
        ui.help = true;
        assert!(show(&v, &mut ui, ALL, (120, 30)).1.is_empty(), "the help covers them");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Without colour no cell carries a colour, only modifiers: `NO_COLOR` is honoured by the
    /// buffer itself, whatever the widgets asked for.
    #[test]
    fn no_colour_level_strips_every_colour() {
        let mut term = Terminal::new(TestBackend::new(100, 24)).unwrap();
        let no = Caps { color: Level::None, ..ALL };
        term.draw(|f| drop(draw(f, &sample(), &mut Ui::new(), no))).unwrap();
        assert!(term.backend().buffer().content.iter().all(|c| c.fg == Color::Reset && c.bg == Color::Reset));
        term.draw(|f| drop(draw(f, &sample(), &mut Ui::new(), ALL))).unwrap();
        assert!(term.backend().buffer().content.iter().any(|c| c.fg != Color::Reset));
    }
}
