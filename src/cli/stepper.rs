//! `satex trace --interactive` on a terminal: the document with the step's token lit, what the step does, and the
//! state it ran in. It reads the trace's records and nothing else, so it shows what `--state --format json` prints.
use super::screen::{self, Caps, Glyphs, Theme};
use crate::queries::query::Record;
use ratatui::Frame;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEventKind};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use serde_json::Value as Json;

/// What the keys type into: a line to go to, a name to find.
#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Line,
    Name,
}

/// The steps of the run from one number up to another, the kernel's and the packages' with them.
type Inner<'a> = &'a dyn Fn(u64, u64) -> Vec<Record>;

pub struct Stepper<'a> {
    inner: Inner<'a>,
    steps: Vec<Record>,
    at: usize,
    sources: crate::fixed::HashMap<String, Vec<String>>,
    ask: Option<(Ask, String)>,
    found: String,
    say: &'static str,
    help: bool,
}

fn text<'a>(r: &'a Json, key: &str) -> &'a str {
    r.get(key).and_then(Json::as_str).unwrap_or_default()
}

fn list<'a>(r: &'a Json, key: &str) -> &'a [Json] {
    r.get(key).and_then(Json::as_array).map_or(&[], Vec::as_slice)
}

impl<'a> Stepper<'a> {
    pub fn new(steps: Vec<Record>, inner: Inner<'a>) -> Stepper<'a> {
        let sources = crate::fixed::HashMap::default();
        let mut s = Stepper { inner, steps, at: 0, sources, ask: None, found: String::new(), say: "", help: false };
        s.read_sources();
        s
    }

    fn read_sources(&mut self) {
        for path in self.steps.iter().filter_map(|r| r.get("path")?.as_str()) {
            if !self.sources.contains_key(path) {
                let file = crate::project::overlay::read_to_string(std::path::Path::new(path)).unwrap_or_default();
                self.sources.insert(path.to_string(), file.lines().map(str::to_string).collect());
            }
        }
    }

    /// How many steps of the kernel and the packages the run made between this step and the next one listed.
    fn skipped(&self) -> u64 {
        let next = self.steps.get(self.at + 1).and_then(|r| r.get("index")?.as_u64());
        next.map_or(0, |n| n.saturating_sub(self.num(self.at, "index") + 1))
    }

    fn is_inner(&self, i: usize) -> bool {
        self.steps.get(i).is_some_and(|r| r.contains_key("inner"))
    }

    /// Lists the steps skipped here and goes to the first; inside them, puts them away and goes back to their call.
    fn inside(&mut self) {
        if self.is_inner(self.at) {
            let from = (0..self.at).rev().find(|&i| !self.is_inner(i)).map_or(0, |i| i + 1);
            let to = (self.at..self.steps.len()).find(|&i| !self.is_inner(i)).unwrap_or(self.steps.len());
            self.steps.drain(from..to);
            self.at = from.saturating_sub(1);
            return;
        }
        if self.is_inner(self.at + 1) {
            self.at += 1;
            return;
        }
        let here = self.num(self.at, "index") + 1;
        let mut found = (self.inner)(here, here + self.skipped());
        if found.is_empty() {
            self.say = "nothing inside";
            return;
        }
        found.iter_mut().for_each(|r| _ = r.insert("inner".into(), Json::Bool(true)));
        self.at += 1;
        self.steps.splice(self.at..self.at, found);
        self.read_sources();
    }

    fn str(&self, i: usize, key: &str) -> &str {
        self.steps[i].get(key).and_then(Json::as_str).unwrap_or_default()
    }

    fn num(&self, i: usize, key: &str) -> u64 {
        self.steps[i].get(key).and_then(Json::as_u64).unwrap_or_default()
    }

    /// Goes to the next (`by` 1) or an earlier (-1) step that `is`, or says there is none.
    fn seek(&mut self, by: isize, none: &'static str, is: impl Fn(&Stepper, usize) -> bool) {
        let mut i = self.at;
        while let Some(next) = i.checked_add_signed(by).filter(|&n| n < self.steps.len()) {
            i = next;
            if is(self, i) {
                self.at = i;
                return;
            }
        }
        self.say = none;
    }

    fn line(&mut self, by: isize) {
        let here = (self.num(self.at, "line"), self.str(self.at, "path").to_string());
        let other = |s: &Stepper, i: usize| s.str(i, "path") == here.1 && s.num(i, "line") != here.0;
        self.seek(by, "no other line", |s, i| s.num(i, "line") > 0 && other(s, i));
    }

    fn find(&mut self, by: isize) {
        let name = self.found.clone();
        self.seek(by, "not found", |s, i| !name.is_empty() && s.str(i, "name").contains(&name));
    }

    /// The calls the step runs inside, outermost first: the last step of each smaller depth before it.
    fn calls(&self) -> Vec<usize> {
        let (mut depth, mut found) = (self.num(self.at, "depth"), Vec::new());
        for i in (0..self.at).rev() {
            if depth > 0 && self.num(i, "depth") < depth && self.str(i, "step") == "expand" {
                depth = self.num(i, "depth");
                found.push(i);
            }
        }
        found.reverse();
        found
    }

    /// One key. False: the stepper ends.
    fn key(&mut self, k: KeyEvent) -> bool {
        self.say = "";
        if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL) {
            return false;
        }
        if let Some((ask, mut typed)) = self.ask.take() {
            match k.code {
                KeyCode::Esc => {}
                KeyCode::Enter if ask == Ask::Name => {
                    self.found = typed;
                    self.find(1);
                }
                KeyCode::Enter => {
                    let (line, path) = (typed.parse().unwrap_or(0), self.str(self.at, "path").to_string());
                    let from = std::mem::take(&mut self.at);
                    let there = |s: &Stepper, i: usize| s.str(i, "path") == path && s.num(i, "line") >= line;
                    if !there(self, 0) {
                        self.seek(1, "no step there", there);
                    }
                    if !self.say.is_empty() {
                        self.at = from;
                    }
                }
                KeyCode::Backspace => {
                    typed.pop();
                    self.ask = Some((ask, typed));
                }
                KeyCode::Char(c) if ask == Ask::Name || c.is_ascii_digit() => {
                    typed.push(c);
                    self.ask = Some((ask, typed));
                }
                _ => self.ask = Some((ask, typed)),
            }
            return true;
        }
        if std::mem::take(&mut self.help) {
            return true;
        }
        let depth = self.num(self.at, "depth");
        let last = self.steps.len() - 1;
        match k.code {
            KeyCode::Right | KeyCode::Enter | KeyCode::Char(' ' | 'n' | 'e') => self.seek(1, "last step", |_, _| true),
            KeyCode::Left | KeyCode::Backspace | KeyCode::Char('p' | 'b') => self.seek(-1, "first step", |_, _| true),
            KeyCode::Down | KeyCode::Char('l' | 'j') => self.line(1),
            KeyCode::Up | KeyCode::Char('k') => self.line(-1),
            KeyCode::Char('o') => self.seek(1, "last step", |s, i| s.num(i, "depth") <= depth),
            KeyCode::Char('i') => self.inside(),
            KeyCode::Char('u') => self.seek(1, "in no call", |s, i| s.num(i, "depth") < depth),
            KeyCode::PageDown => self.at = (self.at + 20).min(last),
            KeyCode::PageUp => self.at = self.at.saturating_sub(20),
            KeyCode::Home => self.at = 0,
            KeyCode::End => self.at = last,
            KeyCode::Char('g' | 's') => self.ask = Some((Ask::Line, String::new())),
            KeyCode::Char('/') => self.ask = Some((Ask::Name, String::new())),
            KeyCode::Char('f') => self.find(1),
            KeyCode::Char('F') => self.find(-1),
            KeyCode::Char('?' | 'h') => self.help = true,
            KeyCode::Char('q') | KeyCode::Esc => return false,
            _ => {}
        }
        true
    }

    /// The file around the step's line, its token lit.
    fn source(&self, area: Rect, g: &Glyphs, th: &Theme) -> Vec<Line<'static>> {
        let (line, name) = (self.num(self.at, "line") as usize, self.str(self.at, "name"));
        let Some(lines) = self.sources.get(self.str(self.at, "path")).filter(|l| !l.is_empty()) else {
            return vec![Line::styled("the run wrote this file, it is not there to show", th.dim)];
        };
        let rows = usize::from(area.height);
        let from = line.saturating_sub(rows / 2 + 1).min(lines.len().saturating_sub(rows));
        let gutter = lines.len().to_string().len();
        let room = usize::from(area.width).saturating_sub(gutter + 4);
        // the lines of the calls the step runs inside
        let calls: Vec<usize> = (self.calls().into_iter())
            .filter(|&i| self.str(i, "path") == self.str(self.at, "path"))
            .map(|i| self.num(i, "line") as usize)
            .collect();
        let shown = lines.iter().enumerate().skip(from).take(rows);
        shown
            .map(|(i, raw)| {
                let here = i + 1 == line;
                let inside = calls.contains(&(i + 1));
                let mark = if here { g.arrow } else { ["", g.dot][usize::from(inside)] };
                let lead = Span::styled(
                    format!("{mark:<2}{:>gutter$}  ", i + 1),
                    if here || inside { th.accent } else { th.dim },
                );
                if !here {
                    return Line::from([vec![lead], tex(&cut(raw, 0, room), true, th)].concat());
                }
                let col = self.num(self.at, "col") as u32;
                let at = raw[..crate::engine::source::byte_of_col(raw, col)].chars().count();
                let written = raw.chars().skip(at).collect::<String>().starts_with(name);
                let width = if written { name.chars().count() } else { 1 };
                // a long line is cut around the token
                let off = (at + width + 8).saturating_sub(room).min(at);
                let part = |a: usize, b: usize| cut(raw, a, b.min(off + room).saturating_sub(a));
                let token = Span::styled(part(at, at + width), th.accent.add_modifier(Modifier::REVERSED));
                Line::from(
                    [
                        vec![lead],
                        tex(&part(off, at), true, th),
                        vec![token],
                        tex(&part(at + width, usize::MAX), true, th),
                    ]
                    .concat(),
                )
            })
            .collect()
    }

    /// What the step does: the arguments it took, what the call becomes, what is read next.
    fn step(&self, width: usize, g: &Glyphs, th: &Theme) -> Vec<Line<'static>> {
        let r = &self.steps[self.at];
        let mut out = vec![Line::from(vec![
            Span::styled(format!("{:<9}", self.str(self.at, "step")), th.bold),
            Span::styled(self.str(self.at, "name").to_string(), th.accent),
            Span::styled(self.str(self.at, "parameters").to_string(), th.dim),
        ])];
        let mut row = |label: &str, text: &str, max: usize| out.extend(rows(label, text, width, max, th));
        for (i, a) in list(&Json::Object(r.clone()), "arguments").iter().enumerate() {
            row(&format!("#{}", i + 1), a.as_str().unwrap_or_default(), 3);
        }
        row("becomes", self.str(self.at, "inserts"), 6);
        let label = match self.str(self.at, "step") {
            "branch" => "test",
            "define" | "assign" => "now",
            _ => "detail",
        };
        row(label, self.str(self.at, "detail"), 4);
        row("sets", self.str(self.at, "sets"), 2);
        row("next", self.str(self.at, "ahead"), 2);
        let mut calls: Vec<&str> = self.calls().into_iter().map(|i| self.str(i, "name")).collect();
        // a call that ends its caller's text takes its place: the body being read says which
        let reading = r.get("state").and_then(|s| list(s, "input").first()).map_or("", |i| text(i, "expanding"));
        if !reading.is_empty() && !calls.contains(&reading) {
            calls.push(reading);
        }
        row("inside", &calls.join(&format!(" {} ", g.arrow)), 2);
        row("so far", self.str(self.at, "set_so_far"), 2);
        match self.skipped() {
            0 => {}
            n => row("skipped", &format!("{n} steps in the kernel and packages, press i to step inside"), 2),
        }
        out
    }

    /// The rows of the state a step ran in.
    fn state_rows(&self, i: usize, width: usize, th: &Theme) -> Vec<Vec<Line<'static>>> {
        let mut out = Vec::new();
        let mut row = |label: &str, text: String| out.push(rows(label, &text, width, 3, th));
        let Some(s) = self.steps[i].get("state") else {
            // inside the kernel's code: what the names read next mean
            for (name, meaning) in self.steps[i].get("meanings").and_then(Json::as_object).into_iter().flatten() {
                row(name, meaning.as_str().unwrap_or_default().to_string());
            }
            out.retain(|r| !r.is_empty());
            return out;
        };
        let modes: Vec<&str> = list(s, "mode").iter().filter_map(Json::as_str).collect();
        row("mode", modes.join(" in "));
        for c in list(s, "conditionals") {
            let many = if c["many"] == true { ", on some paths" } else { "" };
            row("if", format!("{}, up to \\{}{many}", text(c, "at"), text(c, "limit").to_lowercase()));
        }
        for g in list(s, "groups") {
            row("group", format!("{} {}", text(g, "kind").to_lowercase(), text(g, "at")));
        }
        for i in list(s, "input").iter().take(4) {
            let left = |key: &str| i.get(key).and_then(Json::as_u64);
            let many = |n: u64, what: &str| format!("{n} token{} {what}", if n == 1 { "" } else { "s" });
            row(
                "reads",
                match (i.get("file").or(i.get("scantokens")).and_then(Json::as_str), left("returned"), left("tokens")) {
                    (Some(at), ..) => at.to_string(),
                    (_, Some(n), _) => many(n, "given back"),
                    (.., Some(n)) if text(i, "expanding").is_empty() => many(n, "left"),
                    (.., n) => many(n.unwrap_or(0), &format!("left of {}", text(i, "expanding"))),
                },
            );
        }
        let live = s["paths"]["live"].as_u64().unwrap_or(1);
        if live > 1 {
            row("paths", format!("{live}, {}", text(&s["paths"], "apart")));
        }
        for c in list(s, "choices") {
            row("chose", format!("arm {} of {} of {} at {}", c["arm"], c["arms"], text(c, "by"), text(c, "at")));
        }
        for b in list(s, "bindings") {
            let v = &b["value"];
            let known = match (v.get("exact").and_then(Json::as_str), v.get("interval"), v.get("set")) {
                (Some(x), ..) => x.to_string(),
                (_, Some(i), _) => format!("{} to {}", i[0], i[1]),
                (.., Some(_)) => list(v, "set").iter().filter_map(Json::as_str).collect::<Vec<_>>().join(" or "),
                _ if v.is_object() => "unknown".to_string(),
                _ if b.get("may").is_some() => {
                    list(b, "may").iter().filter_map(Json::as_str).collect::<Vec<_>>().join(" or ")
                }
                _ if text(b, "meaning") == "primitive" => continue,
                _ => text(b, "meaning").to_string(),
            };
            row(text(b, "name"), known);
        }
        out
    }

    /// The state the step ran in, what the step before did not have marked.
    fn state(&self, width: usize, g: &Glyphs, th: &Theme) -> Vec<Line<'static>> {
        let before = self.at.checked_sub(1).map(|i| self.state_rows(i, width, th)).unwrap_or_default();
        let rows = self.state_rows(self.at, width, th);
        rows.into_iter()
            .flat_map(|mut row| {
                if self.at > 0 && !before.contains(&row) {
                    row[0].spans.insert(0, Span::styled(format!("{} ", g.dot), th.warn));
                } else {
                    row[0].spans.insert(0, Span::raw("  "));
                }
                row.iter_mut().skip(1).for_each(|l| l.spans.insert(0, Span::raw("  ")));
                row
            })
            .collect()
    }
}

/// `n` characters of `s` from `from`, control characters as blanks.
fn cut(s: &str, from: usize, n: usize) -> String {
    s.chars().skip(from).take(n).map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// TeX text: control sequences stand out. In a `file`'s text a comment steps back, elsewhere a `%` is a character.
fn tex(s: &str, file: bool, th: &Theme) -> Vec<Span<'static>> {
    let chars: Vec<char> = s.chars().collect();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < chars.len() {
        let from = i;
        let style = match chars[i] {
            '\\' => {
                i += 1;
                let word = |c: char| c.is_alphabetic() || c == '@';
                while i < chars.len() && word(chars[i]) {
                    i += 1;
                }
                i = i.max(from + 2).min(chars.len());
                th.accent.remove_modifier(Modifier::BOLD)
            }
            '%' if file => {
                i = chars.len();
                th.dim
            }
            // one of several texts, as `{even|odd}`
            '{' if !file && choice(&chars[i..]).is_some() => {
                i += choice(&chars[i..]).unwrap_or(1);
                th.warn
            }
            _ => {
                while i < chars.len()
                    && (i == from || chars[i] != '\\' && !(file && chars[i] == '%') && (file || chars[i] != '{'))
                {
                    i += 1;
                }
                Style::new()
            }
        };
        out.push(Span::styled(chars[from..i].iter().collect::<String>(), style));
    }
    out
}

/// The length of a choice between texts (`{even|odd}`) at the start of `chars`.
fn choice(chars: &[char]) -> Option<usize> {
    let end = chars.iter().skip(1).position(|c| matches!(c, '{' | '}' | '\\'))? + 1;
    (chars[end] == '}' && chars[..end].contains(&'|')).then_some(end + 1)
}

/// `label  text`, the text broken at blanks under itself and cut after `max` lines. Nothing for no text.
fn rows(label: &str, text: &str, width: usize, max: usize, th: &Theme) -> Vec<Line<'static>> {
    let text = cut(text.trim(), 0, usize::MAX);
    if text.is_empty() {
        return Vec::new();
    }
    // a long name gets the line to itself where the text does not fit beside it
    let lead = label.chars().count().max(8) + 1;
    let room = width.saturating_sub(lead + 2).max(12);
    let (mut lines, mut rest): (Vec<String>, &str) = (Vec::new(), &text);
    while !rest.is_empty() && lines.len() < max {
        let end = rest.char_indices().nth(room).map_or(rest.len(), |(i, _)| i);
        let end = if end == rest.len() { end } else { rest[..end].rfind(' ').filter(|&i| i > 0).unwrap_or(end) };
        lines.push(rest[..end].trim_end().to_string());
        rest = rest[end..].trim_start();
    }
    if !rest.is_empty() {
        let last = lines.last_mut().expect("one line at least");
        *last = format!("{} ...", cut(last, 0, room.saturating_sub(4)));
    }
    let pad = |i: usize| Span::styled(format!("{:<lead$}", if i == 0 { label } else { "" }), th.dim);
    lines.iter().enumerate().map(|(i, l)| Line::from([vec![pad(i)], tex(l, label == "next", th)].concat())).collect()
}

const KEYS: [(&str, &str); 12] = [
    ("Right Enter", "next step, into a call"),
    ("Left", "the step before"),
    ("i", "inside the kernel's steps, and back"),
    ("o", "over the call"),
    ("u", "out of the call"),
    ("Down Up", "next line, the line before"),
    ("g", "go to a line"),
    ("/  f  F", "find a name, next, previous"),
    ("PgDn PgUp", "20 steps"),
    ("Home End", "first step, last step"),
    ("?", "this help"),
    ("q", "quit"),
];

pub fn draw(f: &mut Frame, s: &Stepper, caps: Caps) {
    let (g, th) = screen::look(caps);
    let [head, body, foot] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(0), Constraint::Length(1)]).areas(f.area());
    let place = format!(" {}:{}", s.str(s.at, "file"), s.num(s.at, "line"));
    let count = format!("step {} of {} ", s.at + 1, s.steps.len());
    let room = usize::from(head.width).saturating_sub(place.chars().count() + count.len() + 4).min(40);
    let full = if s.steps.len() < 2 { room } else { s.at * room / (s.steps.len() - 1) };
    let gap = usize::from(head.width).saturating_sub(place.chars().count() + count.len() + room + 2);
    f.render_widget(
        Line::from(vec![
            Span::styled(place, th.bold),
            Span::raw(" ".repeat(gap)),
            Span::styled(g.full.repeat(full), th.accent),
            Span::styled(g.empty.repeat(room - full), th.dim),
            Span::raw("  "),
            Span::styled(count, th.dim),
        ]),
        head,
    );
    let wide = body.width >= 100;
    let pane = |f: &mut Frame, area: Rect, title: &str, rows: &dyn Fn(Rect) -> Vec<Line<'static>>| {
        let block = Block::bordered().border_set(g.border).border_style(th.dim);
        let block = block.title(Span::styled(format!(" {title} "), th.bold));
        let inner = block.inner(area);
        f.render_widget(block, area);
        f.render_widget(Paragraph::new(rows(inner)), inner);
    };
    let (left, side) = if wide {
        let [a, b] = Layout::horizontal([Constraint::Percentage(58), Constraint::Min(0)]).areas(body);
        (a, b)
    } else {
        let [a, b] = Layout::vertical([Constraint::Percentage(68), Constraint::Min(0)]).areas(body);
        (a, b)
    };
    let does = s.step(usize::from(left.width).saturating_sub(2), g, &th);
    // the step pane takes what it needs, the document the rest, and neither all
    let need = (does.len() as u16 + 2).max(if wide { 14 } else { 9 }).min(left.height.saturating_sub(5));
    let [top, below] = Layout::vertical([Constraint::Min(0), Constraint::Length(need)]).areas(left);
    pane(f, top, "document", &|a| s.source(a, g, &th));
    pane(f, below, "step", &|_| does.clone());
    pane(f, side, "state", &|a| s.state(usize::from(a.width), g, &th));
    let keys = match &s.ask {
        Some((ask, typed)) => {
            let what = if *ask == Ask::Line { "line" } else { "name" };
            vec![Span::styled(format!(" {what}: "), th.accent), Span::raw(format!("{typed}_"))]
        }
        None => {
            let short: [(&str, &str); 9] = [
                (if caps.unicode { "→" } else { "Right" }, "step"),
                (if caps.unicode { "←" } else { "Left" }, "back"),
                ("i", "inside"),
                ("o", "over"),
                ("u", "out"),
                (if caps.unicode { "↓" } else { "Down" }, "next line"),
                ("/", "find"),
                ("?", "keys"),
                ("q", "quit"),
            ];
            let mut spans: Vec<Span> = short
                .iter()
                .flat_map(|(k, what)| {
                    [Span::styled(format!(" {k}"), th.accent), Span::styled(format!(" {what} "), th.dim)]
                })
                .collect();
            spans.push(Span::styled(format!("  {}", s.say), th.warn));
            spans
        }
    };
    f.render_widget(Line::from(keys), foot);
    if s.help {
        let lines: Vec<Line> = KEYS
            .iter()
            .map(|(k, d)| Line::from(vec![Span::styled(format!(" {k:<13}"), th.accent), Span::raw(*d)]))
            .collect();
        let all = f.area();
        let (w, h) = (54.min(all.width), (lines.len() as u16 + 2).min(all.height));
        let area = Rect::new((all.width - w) / 2, (all.height - h) / 2, w, h);
        f.render_widget(Clear, area);
        let block = Block::bordered().border_set(g.border).border_style(th.accent).title(" Keys ");
        f.render_widget(Paragraph::new(lines).block(block), area);
    }
}

/// Whether `--interactive` gets the screen here: keys come from a terminal that can show it.
pub fn wanted() -> bool {
    std::io::IsTerminal::is_terminal(&std::io::stdin()) && screen::capable()
}

/// Steps through `steps` until `q`. False: the terminal could not be taken.
pub fn run(steps: Vec<Record>, inner: Inner) -> bool {
    // the run's progress lines would be drawn over the screen
    crate::util::progress::finish();
    let Some(mut term) = screen::take() else { return false };
    let mut s = Stepper::new(steps, inner);
    loop {
        // each frame shows whole
        let _ = execute!(std::io::stderr(), BeginSynchronizedUpdate);
        let drawn = term.draw(|f| draw(f, &s, screen::caps())).is_ok();
        let _ = execute!(std::io::stderr(), EndSynchronizedUpdate);
        if !drawn {
            break;
        }
        match event::read() {
            Ok(Event::Key(k)) if k.kind != KeyEventKind::Release => {
                if !s.key(k) {
                    break;
                }
            }
            Ok(Event::Mouse(m)) if m.kind == MouseEventKind::ScrollDown => s.seek(1, "last step", |_, _| true),
            Ok(Event::Mouse(m)) if m.kind == MouseEventKind::ScrollUp => s.seek(-1, "first step", |_, _| true),
            Ok(_) => {}
            Err(_) => break,
        }
    }
    screen::restore();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    /// A run of four steps: a call, two steps inside it, and the line after it.
    fn stepper() -> Stepper<'static> {
        let state = |n: &str| serde_json::json!({ "mode": ["horizontal"], "bindings": [{ "name": "\\count1", "value": { "exact": n } }] });
        let step = |name: &str, kind: &str, line: u32, depth: u32, n: &str| {
            let r = serde_json::json!({ "name": name, "step": kind, "line": line, "col": 1, "depth": depth,
                "file": "a.tex", "path": "a.tex", "ahead": "x\n", "state": state(n) });
            r.as_object().expect("an object").clone()
        };
        let mut call = step("\\rate", "expand", 1, 0, "3");
        call.insert("arguments".into(), serde_json::json!(["20"]));
        call.insert("inserts".into(), "20\\%".into());
        let mut steps = vec![
            call,
            step("\\a", "expand", 1, 1, "3"),
            step("\\b", "execute", 1, 2, "4"),
            step("\\c", "execute", 3, 0, "4"),
        ];
        for (r, index) in steps.iter_mut().zip([10, 11, 12, 15]) {
            r.insert("index".into(), index.into());
        }
        let mut s = Stepper::new(steps, &|from, to| {
            let inner = |i: u64| serde_json::json!({ "name": format!("\\k{i}"), "step": "expand", "index": i, "path": "", "depth": 3, "meanings": { "\\z": "\\relax" } });
            (from..to).filter_map(|i| inner(i).as_object().cloned()).collect()
        });
        s.sources.insert("a.tex".into(), vec!["\\rate{20} % why".into(), "text".into(), "\\c".into()]);
        s
    }

    fn screen(s: &Stepper, caps: Caps, (w, h): (u16, u16)) -> String {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| draw(f, s, caps)).unwrap();
        let buf = term.backend().buffer();
        let rows = (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>());
        rows.map(|r| r.trim_end().to_string()).collect::<Vec<_>>().join("\n")
    }

    fn press(s: &mut Stepper, keys: &str) -> bool {
        keys.chars().all(|c| {
            let code = match c {
                '\n' => KeyCode::Enter,
                c => KeyCode::Char(c),
            };
            s.key(KeyEvent::new(code, KeyModifiers::NONE))
        })
    }

    /// Over, out, back, the next line, a line and a name: each key lands on the step it names, and one that finds
    /// none stays where it is and says so.
    #[test]
    fn each_key_lands_on_the_step_it_names() {
        for (keys, at) in
            [("e", 1), ("o", 3), ("eeu", 3), ("eu", 3), ("eeb", 1), ("l", 3), ("lk", 2), ("g3\n", 3), ("/\\b\n", 2)]
        {
            let mut s = stepper();
            assert!(press(&mut s, keys));
            assert_eq!(s.at, at, "{keys}");
        }
        for keys in ["b", "u", "g9\n", "/none\n"] {
            let mut s = stepper();
            assert!(press(&mut s, keys));
            assert!(s.at == 0 && !s.say.is_empty(), "{keys}");
        }
        assert!(!press(&mut stepper(), "q"));
    }

    /// A command such as `\begin{document}` runs thousands of the kernel's steps: the step says how many it passed over,
    /// `i` lists them and the same key puts them away again.
    #[test]
    fn the_steps_passed_over_are_counted_and_open() {
        let mut s = stepper();
        press(&mut s, "ee");
        assert!(screen(&s, Caps::PLAIN, (110, 30)).contains("skipped  2 steps"));
        press(&mut s, "i");
        assert_eq!((s.str(s.at, "name"), s.steps.len()), ("\\k13", 6));
        assert!(screen(&s, Caps::PLAIN, (110, 30)).contains("\\z       \\relax"));
        press(&mut s, "ei");
        assert_eq!((s.at, s.steps.len()), (2, 4));
        press(&mut s, "bi");
        assert!(s.at == 1 && !s.say.is_empty(), "nothing lies between two steps in a row");
    }

    /// The text of a choice stands out, a group of the source does not.
    #[test]
    fn a_choice_between_texts_is_marked() {
        let (_, th) = screen::look(Caps::PLAIN);
        let parts = |s: &str, file| tex(s, file, &th).into_iter().map(|p| p.content.into_owned()).collect::<Vec<_>>();
        assert_eq!(parts("is {even|odd}. {a}", false), ["is ", "{even|odd}", ". ", "{a}"]);
        assert_eq!(parts("{even|odd}", true), ["{even|odd}"]);
    }

    /// The screen shows the token's line, the argument, what the call becomes, the calls around a step and what
    /// changed since the step before, in ASCII where the terminal has no more, at any size.
    #[test]
    fn the_screen_shows_the_step_and_what_changed() {
        let mut s = stepper();
        let first = screen(&s, Caps::PLAIN, (110, 30));
        assert!(first.is_ascii(), "{first}");
        for part in
            ["a.tex:1", "step 1 of 4", "->1  \\rate{20} % why", "#1       20", "becomes  20\\%", "  \\count1  3"]
        {
            assert!(first.contains(part), "{part}\n{first}");
        }
        press(&mut s, "ee");
        let third = screen(&s, Caps::PLAIN, (110, 30));
        assert!(third.contains("inside   \\rate -> \\a") && third.contains("* \\count1  4"), "{third}");
        for size in [(40, 12), (20, 5), (3, 2), (1, 1)] {
            screen(&s, Caps::PLAIN, size);
        }
    }
}
