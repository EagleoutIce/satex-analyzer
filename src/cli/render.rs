//! Terminal output: aligned tables, color, and OSC 8 hyperlinks.

use std::fmt::Write as _;
use std::path::Path;

use anstyle::{AnsiColor, Color, Style};
use serde_json::Value as Json;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::analysis::machine::Step;
use crate::queries::query::Record;

const BOLD: Style = Style::new().bold();
// Gray, which every terminal shows; SGR 2 (dim) some ignore.
const DIM: Style = fg(AnsiColor::BrightBlack);
const NAME: Style = fg(AnsiColor::Cyan);
const ERROR: Style = fg(AnsiColor::Red).bold();
const WARNING: Style = fg(AnsiColor::Yellow);
const INFO: Style = fg(AnsiColor::Blue);
const IMPRECISION: Style = fg(AnsiColor::Magenta);
const GOOD: Style = fg(AnsiColor::Green);
const CACHED: Style = Style::new().underline();

const fn fg(color: AnsiColor) -> Style {
    Style::new().fg_color(Some(Color::Ansi(color)))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Links(pub bool);

fn severity_style(value: &str) -> Style {
    match value {
        "error" => ERROR,
        "warning" => WARNING,
        "info" => INFO,
        "imprecision" => IMPRECISION,
        _ => Style::new(),
    }
}

/// The color of a trace step, in the terminal's own palette.
pub(crate) fn step_style(step: Step) -> Style {
    match step {
        Step::Expand => fg(AnsiColor::Cyan),
        Step::Execute => fg(AnsiColor::Blue),
        Step::Define | Step::Assign => fg(AnsiColor::Green),
        Step::OpenGroup | Step::CloseGroup => fg(AnsiColor::Magenta),
        Step::Condition | Step::Branch => fg(AnsiColor::Yellow),
        Step::OpenFile | Step::CloseFile => DIM,
        Step::Widen | Step::Undefined => fg(AnsiColor::Red),
    }
}

fn column_style(column: &str) -> Style {
    match column {
        "name" | "callee" | "key" | "feature" | "subject" | "package" | "class" | "for" => NAME,
        "number" | "code" | "category" | "by" | "status" | "kind" | "tag" | "step" | "file" | "root" | "when"
        | "context" => DIM,
        _ => Style::new(),
    }
}

pub(crate) fn hyperlink(text: &str, target: &str, links: Links) -> String {
    if !links.0 || target.is_empty() {
        return text.to_string();
    }
    format!("\x1b]8;;{target}\x1b\\{text}\x1b]8;;\x1b\\")
}

pub use crate::util::terminal_safe;

pub fn plain(value: &Json) -> String {
    match value {
        // the text's own escape sequences are no styles of satex's
        Json::String(s) => s.replace('\x1b', "\u{FFFD}"),
        Json::Null => String::new(),
        Json::Array(items) => items.iter().map(plain).collect::<Vec<_>>().join(", "),
        // `takes`: `{"min": N, "max": M}` prints as `N-M`, `N` when they
        // agree, `N+` when `max` is null (unbounded, e.g. `\halign`).
        Json::Object(map) if map.contains_key("min") && map.contains_key("max") => {
            let min = map.get("min").and_then(Json::as_u64).unwrap_or(0);
            match map.get("max").and_then(Json::as_u64) {
                Some(max) if max == min => min.to_string(),
                Some(max) => format!("{min}-{max}"),
                // a macro whose end the probe did not see: no count is known
                None if map.contains_key("unseen") && min == 0 => "not known".into(),
                None if map.contains_key("unseen") => format!("at least {min}, the end not seen"),
                None => format!("{min}+"),
            }
        }
        // any other object by its fields: `set en`. One that holds objects (a step's `state`) stays JSON, which says
        // what belongs to what.
        Json::Object(map) if !map.values().any(holds_object) => {
            let shown = map.iter().map(|(k, v)| (k, plain(v))).filter(|(_, v)| !v.is_empty());
            shown.map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ")
        }
        other => other.to_string(),
    }
}

fn holds_object(value: &Json) -> bool {
    value.is_object() || value.as_array().is_some_and(|items| items.iter().any(holds_object))
}

/// `key`'s value in `record` as plain text, empty when it has none.
fn field(record: &Record, key: &str) -> String {
    let text = record.get(key).map(plain).unwrap_or_default();
    if key == "file" { crate::util::one_line(&text) } else { text }
}

fn reference(record: &Record) -> &str {
    record.get("reference").and_then(Json::as_str).unwrap_or_default()
}

/// The link target of a record's place: its file as a `file://` URL. The line stays in the link text, as a `file:` URL cannot name one.
fn location(record: &Record) -> String {
    let Some(Json::String(path)) = record.get("path") else { return String::new() };
    file_url(path)
}

#[rustfmt::skip]
const COLUMNS: [&str; 58] = [
    "index", "warning", "covered", "rules", "id", "step", "severity", "category", "number", "code", "kind", "status",
    "tag", "name", "callee", "key", "char", "letter", "subject", "for", "means", "when", "context", "defined", "redefined", "usage", "effective", "error",
    "signature", "roles", "types", "parameters", "arity", "takes", "uses", "count", "value", "default", "governs", "package",
    "class", "by", "detail", "fix", "message", "does", "about", "comment", "arguments", "documentation", "expands", "may_expand", "creates", "body", "reference", "root",
    "file", "state",
];

fn cell(column: &str, record: &Record, links: Links) -> (String, String) {
    let Some(value) = record.get(column) else { return (String::new(), String::new()) };
    let text = plain(value);
    if text.is_empty() {
        return (text.clone(), text);
    }
    let style = value_style(column, &text);
    let shown = linked(column, &text, record, links);
    (text, format!("{style}{shown}{style:#}"))
}

/// The colour of `text` in `column`.
fn value_style(column: &str, text: &str) -> Style {
    match column {
        "severity" => severity_style(text),
        "step" => Step::parse(text).map_or_else(Style::new, step_style),
        _ => column_style(column),
    }
}

/// `text` of `column` with the link it carries, if any.
fn linked(column: &str, text: &str, record: &Record, links: Links) -> String {
    match column {
        "file" => hyperlink(text, &location(record), links),
        // The documentation cell carries the link, so the reference needs no column of its own.
        "documentation" => hyperlink(text, reference(record), links),
        _ => text.to_string(),
    }
}

const DEFAULT_WIDTH: usize = 120;
const MIN_COLUMN: usize = 8;
const GUTTER: usize = 2;

pub fn terminal_width() -> usize {
    terminal_size::terminal_size()
        .map(|(terminal_size::Width(columns), _)| columns as usize)
        .or_else(|| std::env::var("COLUMNS").ok()?.parse().ok())
        .filter(|columns| *columns > MIN_COLUMN)
        .unwrap_or(DEFAULT_WIDTH)
}

const SHRINK_FIRST: [&str; 14] = [
    "body",
    "detail",
    "parameters",
    "signature",
    "usage",
    "effective",
    "does",
    "documentation",
    "fix",
    "expands",
    "may_expand",
    "creates",
    "creates_internal",
    "path",
];

/// Free text gives way before the columns that identify a row.
fn shrink_rank(column: &str) -> usize {
    match column {
        "message" => SHRINK_FIRST.len(),
        _ => SHRINK_FIRST.iter().position(|c| *c == column).unwrap_or(SHRINK_FIRST.len() + 1),
    }
}

/// The least a column is cut to: free text may shrink to a stub, a name or a file keeps `READABLE`
/// characters (a line a little too long beats a name cut to a stub).
fn floor(column: &str) -> usize {
    if SHRINK_FIRST.contains(&column) || column == "message" { MIN_COLUMN } else { READABLE }
}

fn fit(columns: &[&str], widths: &mut [usize], budget: usize) {
    let separators = widths.len() * GUTTER;
    loop {
        let total: usize = widths.iter().sum::<usize>() + separators;
        if total <= budget {
            return;
        }
        let Some(victim) = widths
            .iter()
            .enumerate()
            .filter(|(index, width)| **width > floor(columns[*index]))
            .min_by_key(|(index, width)| (shrink_rank(columns[*index]), std::cmp::Reverse(**width)))
            .map(|(index, _)| index)
        else {
            return;
        };
        let excess = total - budget;
        let room = widths[victim] - floor(columns[victim]);
        widths[victim] -= excess.min(room);
    }
}

fn width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// Whether `record` has something to show in `column`. Its usage line names the arguments
/// `effective` only numbers, so that one steps back.
fn shows(record: &Record, column: &str) -> bool {
    record.get(column).is_some_and(|v| !plain(v).is_empty()) && !(column == "effective" && record.contains_key("usage"))
}

/// The columns these records carry, in the order the table shows them.
/// `named` are the query's own, else the usual ones.
fn present_columns(records: &[Record], named: &[&'static str]) -> Vec<&'static str> {
    let columns = if named.is_empty() { &COLUMNS[..] } else { named };
    columns.iter().copied().filter(|c| records.iter().any(|r| shows(r, c))).collect()
}

/// For a terminal that follows links, the reference rides on the `documentation` cell instead of a column.
fn shown_columns(records: &[Record], links: Links, named: &[&'static str]) -> Vec<&'static str> {
    let mut present = present_columns(records, named);
    if links.0 {
        present.retain(|column| *column != "reference");
    }
    present
}

/// RFC 4180: a field with a comma, quote or newline is quoted, and quotes inside are doubled.
/// The columns a CSV or Markdown table carries: the text table's, and the `@ file:line:col` place.
/// A table of columns the text table does not know (`compat`'s releases) carries its records' own, in their order.
fn data_columns<'a>(records: &'a [Record], named: &[&'static str]) -> Vec<&'a str> {
    let mut present: Vec<&str> = present_columns(records, named);
    if present.is_empty() {
        return records.first().map_or_else(Vec::new, |r| r.keys().map(String::as_str).collect());
    }
    let at = present.iter().position(|c| *c == "file").map_or(present.len(), |i| i + 1);
    let place = ["line", "col"].into_iter().filter(|c| records.iter().any(|r| r.get(*c).is_some_and(Json::is_u64)));
    present.splice(at..at, place);
    present
}

pub fn csv(records: &[Record], named: &[&'static str]) -> String {
    let present = data_columns(records, named);
    let escape = |text: &str| {
        if text.contains([',', '"', '\n']) { format!("\"{}\"", text.replace('"', "\"\"")) } else { text.to_string() }
    };
    let mut out = present.join(",");
    out.push('\n');
    for record in records {
        let row: Vec<String> = present.iter().map(|c| escape(&field(record, c))).collect();
        out.push_str(&row.join(","));
        out.push('\n');
    }
    out
}

/// A GitHub-flavoured Markdown table. A pipe is escaped, and a backslash before one too (`\|`): it would unescape it.
pub fn markdown(records: &[Record], named: &[&'static str]) -> String {
    let present = data_columns(records, named);
    if present.is_empty() {
        return String::new();
    }
    let mut out = format!("| {} |\n", present.join(" | "));
    out.push_str(&format!("|{}\n", present.iter().map(|_| " --- |").collect::<String>()));
    for record in records {
        let row: Vec<String> =
            present.iter().map(|c| field(record, c).replace("\\|", "\\\\|").replace('|', "\\|")).collect();
        out.push_str(&format!("| {} |\n", row.join(" | ")));
    }
    out
}

/// A record with the contexts it holds in, each with the error raised there.
type Grouped = (Record, Vec<(String, Option<String>)>);

/// Records that differ only in their contexts and the error raised there merge into one record with its contexts.
fn by_context(records: &[Record]) -> Vec<Grouped> {
    let shared = |r: &Record| {
        let mut r = r.clone();
        let context = r.remove("context").map(|v| plain(&v));
        let error = r.remove("error").map(|v| plain(&v));
        (r, context, error)
    };
    let mut groups: Vec<Grouped> = Vec::new();
    for record in records {
        let (rest, context, error) = shared(record);
        match (groups.last_mut(), context) {
            (Some((first, contexts)), Some(context)) if !contexts.is_empty() && *first == rest => {
                contexts.push((context, error))
            }
            (_, Some(context)) => groups.push((rest, vec![(context, error)])),
            (_, None) => groups.push((record.clone(), Vec::new())),
        }
    }
    // A context of its own is shown as the record's fields.
    groups
        .into_iter()
        .map(|(mut record, contexts)| {
            if let [(context, error)] = contexts.as_slice() {
                record.insert("context".into(), Json::from(context.clone()));
                if let Some(error) = error {
                    record.insert("error".into(), Json::from(error.clone()));
                }
                return (record, Vec::new());
            }
            if !contexts.is_empty() {
                record.insert("context".into(), Json::from(""));
            }
            (record, contexts)
        })
        .collect()
}

/// One block per record instead of a row, with nothing cut: the detail views, whose fields are too wide for a table.
pub fn fields(records: &[Record], links: Links) -> String {
    let (mut out, records) = (String::new(), shown(records.to_vec()));
    for (index, (record, contexts)) in by_context(&records).iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let name = field(record, "name");
        let _ = writeln!(out, "{NAME}{name}{NAME:#} {DIM}{}{DIM:#}", position(record));
        let present: Vec<&str> = COLUMNS
            .iter()
            .copied()
            .filter(|c| *c != "name")
            // `takes` carries it, since the two numbers only mean something
            // side by side.
            .filter(|c| *c != "arity")
            .filter(|c| !(links.0 && *c == "reference"))
            .filter(|c| shows(record, c) || (*c == "context" && !contexts.is_empty()))
            .collect();
        let label = present.iter().map(|c| width(c)).max().unwrap_or(0);
        let indent = 2 + label + 2;
        let room = terminal_width().saturating_sub(indent).max(MIN_COLUMN);
        for column in present {
            if column == "context" && !contexts.is_empty() {
                // Each context, and under it the first line of what it raises.
                for (i, (context, error)) in contexts.iter().enumerate() {
                    let head = if i == 0 { column } else { "" };
                    for (line, part) in wrap(context, room).into_iter().enumerate() {
                        let head = if line == 0 { head } else { "" };
                        let _ = writeln!(out, "  {DIM}{head:label$}{DIM:#}  {part}");
                    }
                    let error = error.as_deref().and_then(|e| e.lines().next()).unwrap_or("no error");
                    let style = if error == "no error" { DIM } else { column_style("error") };
                    for part in wrap(error, room.saturating_sub(2).max(MIN_COLUMN)) {
                        let _ = writeln!(out, "{:indent$}  {style}{part}{style:#}", "");
                    }
                }
                continue;
            }
            let text = match column {
                "file" => path_of(record),
                "uses" => match record.get(column).and_then(Json::as_u64) {
                    Some(1) => "1 time, in this run".to_string(),
                    Some(n) => format!("{n} times, in this run"),
                    None => plain(&record[column]),
                },
                _ => field(record, column),
            };
            let style = value_style(column, &text);
            for (line, part) in wrap(&text, room).into_iter().enumerate() {
                let shown = if line == 0 { linked(column, &part, record, links) } else { part };
                match line {
                    0 => {
                        let _ = writeln!(out, "  {DIM}{column:label$}{DIM:#}  {style}{shown}{style:#}");
                    }
                    _ => {
                        let _ = writeln!(out, "{:indent$}{style}{shown}{style:#}", "");
                    }
                }
            }
        }
    }
    out
}

/// The full path a record names, with its line, or the short name for a file not on this machine.
fn path_of(record: &Record) -> String {
    let path = match record.get("path").and_then(Json::as_str) {
        Some(path) => std::fs::canonicalize(path).map(|p| p.display().to_string()).unwrap_or_else(|_| path.to_string()),
        None => field(record, "file"),
    };
    match record.get("line").and_then(Json::as_u64).filter(|line| *line > 0) {
        Some(line) => format!("{path}:{line}"),
        None => path,
    }
}

/// Breaks text into lines of at most `limit` columns, at a space if any, else inside a word.
fn wrap(text: &str, limit: usize) -> Vec<String> {
    // Even a column narrower than one character must make progress: one character per line.
    let limit = limit.max(1);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let start = lines.len();
        let mut line = String::new();
        for word in paragraph.split(' ') {
            let mut word = word;
            while width(word) > limit {
                let used = width(&line) + usize::from(!line.is_empty());
                match crate::util::split_at_width(word, limit.saturating_sub(used)) {
                    ("", _) if !line.is_empty() => lines.push(std::mem::take(&mut line)),
                    // A character wider than the column gets a line of its own.
                    ("", _) => {
                        let mut rest = word.chars();
                        let first = rest.next().expect("a word wider than the column");
                        lines.push(first.to_string());
                        word = rest.as_str();
                    }
                    (head, tail) => {
                        if !line.is_empty() {
                            line.push(' ');
                        }
                        line.push_str(head);
                        lines.push(std::mem::take(&mut line));
                        word = tail;
                    }
                }
            }
            if !line.is_empty() && width(&line) + 1 + width(word) > limit {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        if !line.is_empty() || lines.len() == start {
            lines.push(line);
        }
    }
    lines
}

/// Columns that repeat another or say least, in the order a narrow terminal
/// gives them up.
const DROP_FIRST: [&str; 10] =
    ["subject", "arity", "takes", "package", "class", "by", "redefined", "context", "uses", "reference"];

/// The width free text is squeezed to before a column is dropped instead.
const READABLE: usize = 24;

/// Drops [`DROP_FIRST`] columns, one at a time, until the rest fit with the
/// free-text columns cut to [`READABLE`].
fn drop_for_width(records: &[Record], present: &mut Vec<&'static str>, budget: usize) {
    let natural = |column: &str| {
        let cells = records.iter().filter_map(|r| r.get(column)).map(|v| width(&plain(v)));
        let widest = cells.max().unwrap_or(0).max(width(column));
        if SHRINK_FIRST.contains(&column) || column == "message" { widest.min(READABLE) } else { widest }
    };
    for column in DROP_FIRST {
        let total: usize = present.iter().map(|c| natural(c) + GUTTER).sum();
        if total <= budget {
            return;
        }
        present.retain(|c| *c != column);
    }
}

pub fn table(records: &[Record], links: Links, named: &[&'static str]) -> String {
    if records.is_empty() {
        return String::new();
    }
    let mut present = shown_columns(records, links, named);
    let position_width = records.iter().map(|record| width(&position(record))).max().unwrap_or(0);
    drop_for_width(records, &mut present, terminal_width().saturating_sub(position_width));
    let rows: Vec<Vec<(String, String)>> =
        records.iter().map(|r| present.iter().map(|c| cell(c, r, links)).collect()).collect();

    let mut widths: Vec<usize> = present.iter().map(|c| width(c)).collect();
    for row in &rows {
        for (slot, (text, _)) in widths.iter_mut().zip(row) {
            *slot = (*slot).max(width(text));
        }
    }
    fit(&present, &mut widths, terminal_width().saturating_sub(position_width));

    let mut out = String::new();
    for (column, slot) in present.iter().zip(&widths) {
        let shown = crate::util::elide(column, *slot);
        let pad = slot - width(&shown);
        let _ = write!(out, "{BOLD}{shown}{BOLD:#}{:pad$}  ", "");
    }
    out.push('\n');
    for (row, record) in rows.iter().zip(records) {
        for ((text, styled), slot) in row.iter().zip(&widths) {
            let cut = crate::util::elide(text, *slot);
            // the last place it stands: a link names it in its address first
            let (before, after) = styled.rsplit_once(text.as_str()).unwrap_or_default();
            let pad = slot - width(&cut);
            let _ = write!(out, "{before}{cut}{after}{:pad$}  ", "");
        }
        let _ = writeln!(out, "{DIM}{}{DIM:#}", position(record));
    }
    out
}

/// The number `record` holds under `key`.
fn num(record: &Record, key: &str, default: u64) -> u64 {
    record.get(key).and_then(Json::as_u64).unwrap_or(default)
}

/// `file:line:col`, or just the file for a record with no place (a widened
/// recursion, say, which has none).
fn place_text(record: &Record) -> String {
    let file = field(record, "file");
    match record.get("line").and_then(Json::as_u64).filter(|line| *line > 0) {
        Some(line) => format!("{file}:{line}:{}", num(record, "col", 0)),
        None => file,
    }
}

fn place_key(record: &Record) -> (String, u64, u64) {
    (field(record, "file"), num(record, "line", 0), num(record, "col", 0))
}

pub(crate) use crate::util::plural;

/// One finding, never cut: `place  severity  code  message`, wrapped at the
/// terminal width rather than elided, with `fix: ...` indented below it when
/// the rule suggests one.
/// The shape the documentation gives a severity: ◆ error, ▲ warning, ● info, ✓ hint.
fn severity_symbol(severity: &str) -> &'static str {
    match severity {
        "error" => "\u{25C6}",
        "warning" => "\u{25B2}",
        "hint" => "\u{2713}",
        _ => "\u{25CF}",
    }
}

/// The files findings point into, each read once, to show the line under a finding.
#[derive(Default)]
struct Sources {
    files: std::collections::HashMap<String, Option<Vec<Vec<u8>>>>,
}

impl Sources {
    /// Line `line` of `path` as shown, and the character a [`shown`] column
    /// stands on (0-based).
    fn line(&mut self, path: &str, line: u64, col: u64) -> Option<(String, usize)> {
        let lines = self.files.entry(path.to_string()).or_insert_with(|| {
            let bytes = crate::util::read_whole(path).ok()?;
            let text = crate::engine::source::without_bom(&bytes);
            Some(text.split(|b| *b == b'\n').map(|l| l.strip_suffix(b"\r").unwrap_or(l).to_vec()).collect())
        });
        let raw = lines.as_ref()?.get(usize::try_from(line).ok()?.checked_sub(1)?)?;
        let text = String::from_utf8_lossy(raw).replace('\t', " ");
        Some((text, col.saturating_sub(1) as usize))
    }
}

/// How many characters from `col` (0-based) the finding marks: a control
/// sequence, the finding's own name where it stands there, or one character.
fn marked(line: &[char], col: usize, name: &str) -> usize {
    let rest = &line[col.min(line.len())..];
    let named: Vec<char> = name.chars().collect();
    if !named.is_empty() && rest.starts_with(&named) {
        return named.len();
    }
    match rest {
        ['\\', c, ..] if c.is_ascii_alphabetic() => {
            1 + rest[1..].iter().take_while(|c| c.is_ascii_alphabetic()).count()
        }
        ['\\', _, ..] => 2,
        [] => 0,
        _ => 1,
    }
}

/// The source line under a finding, the marked part in the severity's color, with its number in a gutter:
/// `  8 │ \foo`, then `    │ ^^^^`. A long line shows the part around the mark.
fn snippet(out: &mut String, sources: &mut Sources, record: &Record, style: Style) -> Option<usize> {
    let path = record.get("path").and_then(Json::as_str)?;
    let number = record.get("line").and_then(Json::as_u64).filter(|n| *n > 0)?;
    let (text, col) = sources.line(path, number, num(record, "col", 1))?;
    let chars: Vec<char> = text.trim_end().chars().collect();
    let col = col.min(chars.len());
    let len = marked(&chars, col, &field(record, "name"));
    let gutter = number.to_string().len();
    let room = terminal_width().saturating_sub(SNIPPET + gutter + 3).max(MIN_COLUMN * 4);
    // The mark and what follows it get two thirds of the room, what is before it the rest.
    let [before, rest] = [&chars[..col], &chars[col..]].map(|part| part.iter().collect::<String>());
    let before = tail(&before, room - width(&rest).min(room - room / 3));
    let rest = crate::util::elide(&rest, room - width(&before));
    let (mark, after) = rest.split_at(rest.char_indices().nth(len).map_or(rest.len(), |(at, _)| at));
    let pad = " ".repeat(SNIPPET);
    let _ = writeln!(
        out,
        "{pad}{DIM}{number} \u{2502}{DIM:#} {DIM}{before}{DIM:#}{style}{mark}{style:#}{DIM}{after}{DIM:#}"
    );
    let under = width(&before);
    let carets = "^".repeat(width(mark).max(1));
    let _ = writeln!(out, "{pad}{:gutter$} {DIM}\u{2502}{DIM:#} {:under$}{style}{carets}{style:#}", "", "");
    Some(gutter)
}

/// Where a finding's source line starts.
const SNIPPET: usize = 6;

/// One finding under its rule: the place (dimmed) and the message, the
/// source line it points at, and the fix (dimmed) with how
/// `satex lint --fix` applies it.
fn finding(out: &mut String, sources: &mut Sources, record: &Record, links: Links) {
    let message = field(record, "message");
    let place = place_text(record);
    let indent = 4 + width(&place) + 2;
    let room = terminal_width().saturating_sub(indent).max(MIN_COLUMN);
    let shown_place = hyperlink(&place, &location(record), links);
    let mut lines = wrap(&message, room).into_iter();
    let _ = writeln!(out, "    {DIM}{shown_place}{DIM:#}  {}", lines.next().unwrap_or_default());
    for line in lines {
        let _ = writeln!(out, "{:indent$}{line}", "");
    }
    let style = severity_style(&field(record, "severity"));
    for place in record.get("related").and_then(Json::as_array).into_iter().flatten() {
        let note = place.get("note").and_then(Json::as_str).unwrap_or("see");
        let at = format!("{}:{}:{}", plain(&place["file"]), place["line"], place["col"]);
        let _ = writeln!(out, "{:indent$}{DIM}{note}: {at}{DIM:#}", "");
    }
    // The fix stands under the gutter's bar, or where the source line would.
    let bar = match snippet(out, sources, record, style) {
        Some(gutter) => SNIPPET + gutter + 1,
        None => SNIPPET,
    };
    let Some(fix) = record.get("fix").and_then(Json::as_str).filter(|f| !f.is_empty()) else { return };
    let tag = match record.get("applicability").and_then(Json::as_str) {
        Some("safe") => "= fix",
        Some("unsafe") => "= unsafe fix",
        _ => "= hint",
    };
    let others = record.get("alternatives").and_then(Json::as_array).into_iter().flatten();
    // a question ends its clause: `did you mean `a10`? Or add …`
    let or = |all: String, f: &str| match all.ends_with('?') {
        true => format!("{all} Or {f}"),
        false => format!("{all}, or {f}"),
    };
    let fix = others.filter_map(|a| a["fix"].as_str()).fold(fix.to_string(), or);
    let fix_room = terminal_width().saturating_sub(bar + width(tag) + 2).max(MIN_COLUMN);
    for (i, line) in wrap(&fix, fix_room).into_iter().enumerate() {
        let head = if i == 0 { format!("{tag}: ") } else { " ".repeat(width(tag) + 2) };
        let _ = writeln!(out, "{:bar$}{DIM}{head}{line}{DIM:#}", "");
    }
}

/// How many findings one rule shows before the rest become a count. A rule firing on every quantity says the same
/// thing each time; the places are for `--filter`.
const SHOWN_PER_RULE: usize = 3;

/// A section of findings, one heading per rule: its severity's shape, its
/// code and count, then its findings.
fn findings_section(
    out: &mut String,
    sources: &mut Sources,
    title: &str,
    records: &[&Record],
    links: Links,
    group: bool,
) {
    if records.is_empty() {
        return;
    }
    let code = |r: &&Record| field(r, "code");
    let margin = if on_terminal() { "  " } else { "" };
    let _ = writeln!(out, "{margin}{}", heading(&format!("{title} ({})", records.len())));
    for rule in records.chunk_by(|a, b| code(a) == code(b)) {
        let severity = field(rule[0], "severity");
        let style = severity_style(&severity);
        let symbol = severity_symbol(&severity);
        let _ = writeln!(
            out,
            "\n  {style}{symbol}{style:#} {BOLD}{}{BOLD:#} {DIM}({}){DIM:#}",
            crate::linter::label(&code(&rule[0])),
            rule.len()
        );
        let shown = if group { SHOWN_PER_RULE.min(rule.len()) } else { rule.len() };
        // An error unlike every one shown is never folded away: `raised-error` holds all of TeX's.
        // Alike are messages that differ in quoted names and numbers only.
        let shape = |r: &&Record| {
            let message = field(r, "message");
            message.split('`').step_by(2).flat_map(str::chars).filter(|c| !c.is_ascii_digit()).collect::<String>()
        };
        let mut seen: std::collections::HashSet<String> = rule[..shown].iter().map(shape).collect();
        let unlike = |r: &&&Record| r.get("severity").map(plain).as_deref() == Some("error") && seen.insert(shape(r));
        let more: Vec<&&Record> = rule[shown..].iter().filter(unlike).collect();
        for (i, record) in rule[..shown].iter().chain(more.iter().copied()).enumerate() {
            if i > 0 {
                out.push('\n');
            }
            finding(out, sources, record, links);
        }
        let folded = rule.len() - shown - more.len();
        if folded > 0 {
            let _ = writeln!(out, "\n    {}", label(&format!("{folded} more, shown by --no-group")));
        }
    }
    out.push('\n');
}

/// What the analysis could not resolve, one count per rule rather than per site: a widened recursion, a reached budget,
/// or a finding the analysis may cause (an error on an approximated path, an absence in an unread part). Never a defect.
fn precision_line(records: &[&Record]) -> String {
    let mut codes: Vec<String> = records.iter().map(|r| field(r, "code")).collect();
    codes.sort();
    let rules: Vec<String> = codes.chunk_by(|a, b| a == b).map(|c| format!("{} {}", c[0], c.len())).collect();
    if on_terminal() {
        return format!(
            "  {} {}",
            heading("precision"),
            label(&format!("{} withheld, run approximated · `--filter category=precision`", records.len()))
        );
    }
    format!(
        "{} {}",
        heading("precision"),
        label(&format!(
            "{} withheld as the run approximated or left parts unread ({}) · `--filter category=precision`",
            plural(records.len(), "finding"),
            rules.join(", ")
        ))
    )
}

/// The counts in `parts` that are not zero, each in its color: `1 error, 2 warnings`.
fn tally(parts: &[(usize, &str, Style)]) -> String {
    let parts: Vec<String> = parts
        .iter()
        .filter(|(n, ..)| *n > 0)
        .map(|(n, word, style)| format!("{style}{}{style:#}", plural(*n, word)))
        .collect();
    parts.join(&label(", "))
}

/// `  3 early findings: 1 error, 2 warnings · press l to list` and the [`EARLY_SHOWN`] worst, one
/// line each: the rows that stand for `records` while the run goes on, on a terminal.
pub fn early_line(records: &[Record]) -> String {
    let count = |level: &str| records.iter().filter(|r| r.get("severity").map(plain).as_deref() == Some(level)).count();
    let counts = tally(&[(count("error"), "error", ERROR), (count("warning"), "warning", WARNING)]);
    let counts = if counts.is_empty() { String::new() } else { format!(": {counts}") };
    let found = plural(records.len(), "early finding");
    let mut out = format!("  {found}{counts}{}", label(&format!(" · press {BOLD}l{BOLD:#}{DIM} to list")));
    let rank = |r: &&Record| ["error", "warning"].iter().position(|s| *s == field(r, "severity")).unwrap_or(2);
    let mut worst: Vec<&Record> = records.iter().collect();
    worst.sort_by_key(rank);
    for r in worst.into_iter().take(EARLY_SHOWN) {
        let style = [ERROR, WARNING, BOLD][rank(&r)];
        let message = field(r, "message");
        let message = message.lines().next().unwrap_or_default();
        let _ = write!(out, "\n    {style}{}{style:#} {} {}", field(r, "code"), label(&place_text(r)), message);
    }
    terminal_safe(&out)
}

/// Findings the rows of a run going on name.
const EARLY_SHOWN: usize = 3;

/// A status line of the run for stderr: on a terminal without the `satex:` prefix and a margin
/// like the rows of the progress, elsewhere as it is.
pub fn report(line: &str) -> String {
    let line = &if line.starts_with("satex: ") { crate::util::message_text(line) } else { terminal_safe(line) };
    match (crate::util::progress::terminal(std::io::stderr()), line.strip_prefix("satex: ")) {
        (true, Some(rest)) => format!("  {}", status(rest)),
        _ => status(line),
    }
}

/// `satex lint`'s text output: findings grouped by category, with build costs and unresolved cases kept apart.
pub fn lint(records: &[Record], links: Links, group: bool) -> String {
    let (hidden, records): (Vec<Record>, Vec<Record>) =
        shown(records.to_vec()).into_iter().partition(crate::linter::suppressed);
    let records = &records;
    let mut document: Vec<&Record> = Vec::new();
    let mut performance: Vec<&Record> = Vec::new();
    let mut precision: Vec<&Record> = Vec::new();
    for record in records {
        match record.get("category").map(plain).as_deref() {
            // the last line says it ([`lint_end`])
            _ if record.get("code").map(plain).as_deref() == Some(crate::analysis::facts::PREAMBLE) => {}
            Some("performance") => performance.push(record),
            // a precision error (a part never read) says the findings are not all: never withheld
            Some("precision") if record.get("severity").map(plain).as_deref() != Some("error") => {
                precision.push(record)
            }
            _ => document.push(record),
        }
    }
    // One section per category, most important first. Inside one: errors, then warnings, then notes, each rule in source
    // order. The rule whose error comes first leads: the others may follow from it.
    let severity = |r: &Record| field(r, "severity");
    let weight = |r: &Record| match severity(r).as_str() {
        "error" => 0,
        "warning" => 1,
        _ => 2,
    };
    let code = |r: &Record| field(r, "code");
    let mut first = std::collections::HashMap::new();
    for r in document.iter().filter(|r| weight(r) == 0) {
        let at = first.entry(code(r)).or_insert_with(|| place_key(r));
        *at = place_key(r).min(at.clone());
    }
    let key = |r: &&Record| (weight(r), first.get(&code(r)).cloned(), code(r), place_key(r));
    document.sort_by_key(key);
    performance.sort_by_key(key);
    let count = |level: &str| document.iter().filter(|r| severity(r) == level).count();
    let (errors, warnings) = (count("error"), count("warning"));
    let suggestions = count("info");

    let (mut out, mut sources) = (String::new(), Sources::default());
    let all: Vec<&Record> = document.iter().copied().chain(&hidden).collect();
    let left_out = hidden.iter().filter(|r| field(r, crate::linter::SUPPRESSED) == crate::linter::SETTINGS);
    let left_out = left_out.map(|r| field(r, "message"));
    let lines: Vec<String> = reaches(&all).into_iter().chain(switched_off(&hidden)).chain(left_out).collect();
    if !lines.is_empty() {
        let _ = writeln!(out, "{WARNING}{}{WARNING:#}\n", lines.join("\n"));
    }
    for category in ["correctness", "security", "style"] {
        let these: Vec<&Record> =
            document.iter().copied().filter(|r| r.get("category").map(plain).as_deref() == Some(category)).collect();
        findings_section(&mut out, &mut sources, category, &these, links, group);
    }
    let other: Vec<&Record> = document
        .iter()
        .copied()
        .filter(|r| !matches!(r.get("category").map(plain).as_deref(), Some("correctness" | "security" | "style")))
        .collect();
    findings_section(&mut out, &mut sources, "other", &other, links, group);
    findings_section(&mut out, &mut sources, "performance", &performance, links, group);
    if !precision.is_empty() {
        let _ = writeln!(out, "{}", precision_line(&precision));
        out.push('\n');
    }
    let counts = tally(&[
        (errors, "error", ERROR),
        (warnings, "warning", WARNING),
        (suggestions, "suggestion", INFO),
        (performance.len(), "performance note", Style::new()),
        (if on_terminal() { 0 } else { precision.len() }, "precision note", IMPRECISION),
    ]);
    let tty = on_terminal();
    let margin = if tty { "  " } else { "" };
    let _ = match counts.is_empty() {
        true => write!(out, "{margin}{GOOD}no findings{GOOD:#}"),
        false => write!(out, "{margin}{counts}"),
    };
    let fixable = |applicability: &str| {
        records.iter().filter(|r| r.get("applicability").and_then(Json::as_str) == Some(applicability)).count()
    };
    // `295 fixable (--fix, --unsafe-fixes)`
    let (safe, more) = (fixable("safe"), fixable("unsafe"));
    let keys = match (safe, more) {
        (_, 0) => "--fix",
        (0, _) => "--unsafe-fixes",
        _ => "--fix, --unsafe-fixes",
    };
    if safe + more > 0 {
        let _ = write!(out, "{}", label(&format!(" · {} fixable ({keys})", safe + more)));
    }
    out.push('\n');
    out
}

/// How many security findings the document or its project hides, and which of them does.
fn switched_off(hidden: &[Record]) -> Option<String> {
    let by = |who: &str| hidden.iter().any(|r| field(r, crate::linter::SUPPRESSED) == who);
    let who = match (by("document"), by("project")) {
        (true, true) => "the document itself and its satex.yaml",
        (true, false) => "the document itself",
        (false, true) => "the project's satex.yaml",
        (false, false) => return None,
    };
    let n = hidden.iter().filter(|r| field(r, crate::linter::SUPPRESSED) != crate::linter::SETTINGS).count();
    let is = if n == 1 { "is" } else { "are" };
    Some(format!("{} {is} switched off by {who}", plural(n, "security finding")))
}

/// What the document does beyond its own project, in one line for who did not write it, counted from the findings.
fn reaches(findings: &[&Record]) -> Option<String> {
    let counted = |code: &str, says: &dyn Fn(usize) -> String| {
        let of = findings.iter().filter(|r| field(r, "code") == code).map(|r| field(r, "name"));
        match of.collect::<std::collections::BTreeSet<_>>().len() {
            0 => None,
            n => Some(says(n)),
        }
    };
    let parts: Vec<String> = [
        counted("shell-escape", &|n| format!("asks to run {}", plural(n, "program"))),
        counted("foreign-read", &|n| format!("reads {} outside the project", plural(n, "file"))),
        counted("runnable-write", &|n| format!("writes {} outside the project or run as code", plural(n, "file"))),
        counted("build-runs-code", &|n| format!("brings {} with code", plural(n, "build file"))),
        counted("unread-lua", &|n| format!("has {} satex cannot judge", plural(n, "Lua call"))),
    ]
    .into_iter()
    .flatten()
    .collect();
    let (last, first) = parts.split_last()?;
    let and = if first.is_empty() { "" } else { " and " };
    Some(format!("this document {}{and}{last}", first.join(", ")))
}

/// Whether stdout is a terminal: the findings and their summary get the look of the rows.
fn on_terminal() -> bool {
    crate::util::progress::terminal(std::io::stdout())
}

/// Whether `lint`'s findings are all there is: `complete` when the run reached the end and the rules
/// checked all they meant to (`records` has no gap of theirs), else which limit stopped it and where, or what
/// it approximated or left unread.
pub fn lint_end(analysis: &crate::analysis::machine::Analysis, records: &[Record]) -> String {
    let (style, verdict) = coverage(analysis, unchecked(records), on_terminal());
    match on_terminal() {
        true => format!("{}{style}{verdict}{style:#}\n", label(" · ")),
        false => format!("{style}{verdict}{style:#}\n"),
    }
}

/// The parts of the document the rules left unchecked: their `unread-document` gaps, not a hidden note.
pub fn unchecked(records: &[Record]) -> usize {
    let gap = |r: &&Record| r.get("code").and_then(|v| v.as_str()) == Some("unread-document");
    records.iter().filter(gap).filter(|r| !crate::linter::suppressed(r)).count()
}

/// The reason the run is incomplete, `None` when its findings are all there is: `lint_end`'s
/// verdict, so `--stats-json` and the text agree.
pub fn incomplete(analysis: &crate::analysis::machine::Analysis, unchecked: usize) -> Option<String> {
    coverage(analysis, unchecked, false).1.strip_prefix("incomplete: ").map(str::to_string)
}

/// The verdict of [`lint_end`] in its short (`terminal`) or long wording, with its style.
fn coverage(analysis: &crate::analysis::machine::Analysis, unchecked: usize, terminal: bool) -> (Style, String) {
    let (style, verdict) = wording(analysis, unchecked, terminal);
    if let Some(assumed) = analysis.preamble_unknown().filter(|_| !analysis.stopped()) {
        let shown = if terminal { "no document reads this file, its preamble is unknown" } else { &assumed.message };
        return (WARNING, format!("incomplete: {shown} ({})", assumed.code));
    }
    // never `complete` over a run that left something out, whatever cut it
    match !verdict.starts_with("incomplete") && analysis.coverage().partial() {
        true => (WARNING, "incomplete: the run did not read the whole document".to_string()),
        false => (style, verdict),
    }
}

fn wording(analysis: &crate::analysis::machine::Analysis, unchecked: usize, terminal: bool) -> (Style, String) {
    let place = |hit: &crate::analysis::machine::LimitHit| match hit.at.line {
        0 => String::new(),
        line => format!(" at {}:{line}", analysis.short_name(hit.at.file)),
    };
    if let Some(crate::analysis::machine::Gap::Fatal(at)) = analysis.coverage().first() {
        let at = format!(
            "{}:{}:{}",
            analysis.short_name(at.file),
            at.line,
            shown_col(analysis.file_name(at.file), at.line, at.col)
        );
        return match terminal {
            true => (WARNING, format!("incomplete: TeX stops at {at}")),
            false => (WARNING, format!("incomplete: TeX's fatal stop at {at} ended the run")),
        };
    }
    let stop = analysis.limits.iter().find(|h| matches!(h.key, "seconds" | "memory"));
    let unread =
        || analysis.facts.diagnostics.iter().filter(|d| matches!(d.code, "file-not-read" | "unresolved-input"));
    // the first by name: a file library code asks for has no finding that names it
    let first = unread().find_map(|d| unread_name(&d.message));
    let unread = unread().count();
    let lacking = || match (first, unread) {
        (Some(name), 1) => format!("1 file not read ({name})"),
        (Some(name), n) => format!("{n} files not read ({name} and {} more)", n - 1),
        (None, n) => format!("{} not read", plural(n, "file")),
    };
    let cut: Vec<String> = analysis
        .limits
        .iter()
        .filter(|h| !matches!(h.key, "seconds" | "memory"))
        .map(|h| format!("limits.{} = {}{}", h.key, h.shown(), place(h)))
        .collect();
    // What the run could not follow or gave up on, one entry per code, first place.
    let mut gaps: Vec<(&str, &crate::analysis::facts::Diagnostic)> = Vec::new();
    for d in &analysis.facts.diagnostics {
        let gap = d.severity == crate::analysis::facts::Severity::Unsupported
            || crate::analysis::machine::WIDEN_ON.contains(&d.code)
            || crate::analysis::facts::NOT_RUN.contains(&d.code)
            // TeX never gets past it, so what the run read after it is no part of TeX's run
            || d.code == "endless-loop" && d.severity != crate::analysis::facts::Severity::Imprecision;
        if gap && !gaps.iter().any(|(c, _)| *c == d.code) {
            gaps.push((d.code, d));
        }
    }
    let gaps = match gaps.len() {
        0 => String::new(),
        n => {
            // a limit by its setting, which its message begins with
            let name = |code: &str, d: &crate::analysis::facts::Diagnostic| match code {
                "limit-reached" => format!("{} reached", d.message.split(' ').next().unwrap_or(code)),
                code => code.to_string(),
            };
            let at = |(code, d): &(&str, &crate::analysis::facts::Diagnostic)| match d.span.line {
                // of the whole run, at no place: what it says, up to its details
                0 => format!("{} ({})", d.message.split(": ").next().unwrap_or_default(), name(code, d)),
                line => format!("{} at {}:{line}", name(code, d), analysis.short_name(d.span.file)),
            };
            let shown: Vec<String> = gaps.iter().take(3).map(at).collect();
            let more = if n > 3 { format!(" and {} more", n - 3) } else { String::new() };
            format!("{}{more}", shown.join(", "))
        }
    };
    let unread_format = |d: &crate::analysis::facts::Diagnostic| d.code == "format-truncated" && analysis.exhausted;
    if stop.is_none() && analysis.facts.diagnostics.iter().any(unread_format) {
        return (WARNING, "incomplete: the format was not read to the end, nor the document analyzed".to_string());
    }
    // what a rule left unchecked, when the run itself is whole
    let whole = stop.is_none() && !analysis.exhausted && unread == 0 && gaps.is_empty();
    if whole && unchecked > 0 {
        return (WARNING, format!("incomplete: {} left unchecked by the rules", plural(unchecked, "part")));
    }
    if terminal {
        return match (stop, analysis.exhausted, unread, cut.is_empty()) {
            (Some(hit), ..) => (WARNING, format!("incomplete: limits.{} = {}{}", hit.key, hit.shown(), place(hit))),
            (None, true, ..) => (WARNING, "incomplete: budget ran out".to_string()),
            (None, false, n, _) if n > 0 => (WARNING, format!("incomplete: {}", lacking())),
            (None, false, _, _) if !gaps.is_empty() => (WARNING, format!("incomplete: {gaps}")),
            (None, false, _, false) => (IMPRECISION, format!("complete, approximated by {}", cut.join(", "))),
            _ => (GOOD, "complete".to_string()),
        };
    }
    match (stop, analysis.exhausted, unread, cut.is_empty()) {
        (Some(hit), ..) => {
            (WARNING, format!("incomplete: limits.{} = {} stopped the run{}", hit.key, hit.shown(), place(hit)))
        }
        (None, true, ..) if !cut.is_empty() => (WARNING, format!("incomplete: {} stopped the run", cut[cut.len() - 1])),
        (None, true, ..) => (WARNING, "incomplete: the run's budget ran out".to_string()),
        (None, false, n, _) if n > 0 => (WARNING, format!("incomplete: {}", lacking())),
        (None, false, _, _) if !gaps.is_empty() => {
            (WARNING, format!("incomplete: the run gave up or approximated, {gaps}"))
        }
        (None, false, _, false) => (IMPRECISION, format!("complete, approximated where {} cut it", cut.join(", "))),
        _ => (GOOD, "complete: the run reached the end".to_string()),
    }
}

/// The file a gap about an unread one names: `input file `x.tex` was not found…`, `x.tex exists but…`.
fn unread_name(message: &str) -> Option<&str> {
    let quoted = message.strip_prefix("input file `").and_then(|m| m.split_once('`'));
    quoted.or_else(|| message.split_once(" exists but ")).map(|(name, _)| name)
}

fn position(record: &Record) -> String {
    let (Some(line), Some(col)) = (record.get("line"), record.get("col")) else {
        return String::new();
    };
    if line.is_null() {
        return String::new();
    }
    match Some(field(record, "file")).filter(|f| !f.is_empty()) {
        Some(file) => format!("@ {file}:{line}:{col}"),
        None => format!("@ {line}:{col}"),
    }
}

pub fn summary(
    analysis: &crate::analysis::machine::Analysis,
    root: &crate::queries::query::Node,
    detail: Detail,
    links: Links,
) -> String {
    let identity = crate::queries::query::identity(analysis);
    let mut out = String::new();
    let _ = writeln!(out, "{}", heading(&root.name));
    let class = match (&identity.class, identity.class_options.as_slice()) {
        (Some(class), []) => format!(", class {}", subject(class)),
        (Some(class), options) => {
            format!(", class {}{}", subject(class), label(&format!("[{}]", options.join(","))))
        }
        (None, _) => String::new(),
    };
    let _ = writeln!(out, "  {} {}{class}", label("identified"), identity.kind);
    for entry in &analysis.metadata {
        let _ = writeln!(out, "  {} {}", label(entry.field), entry.text);
    }
    let _ =
        writeln!(out, "  {} {} {}", label("engine"), identity.engine, label(&format!("({})", identity.engine_source)));
    for (kind, value, source) in analysis.plugins.rows() {
        if kind == crate::plugins::Kind::Engine {
            continue;
        }
        let room = terminal_width().saturating_sub(kind.as_str().len() + source.len() + 8);
        let _ = writeln!(
            out,
            "  {} {} {}",
            label(kind.as_str()),
            crate::util::elide(&value, room),
            label(&format!("({source})"))
        );
    }
    let _ = writeln!(out, "  {} {}", label("installation"), analysis.distribution.status());
    if let Some(format) = &analysis.format {
        let _ = writeln!(
            out,
            "  {} {} definitions from {}{}",
            label("format"),
            format.definitions,
            format.source,
            if format.cached { format!(" {CACHED}(cached){CACHED:#}") } else { String::new() }
        );
    }
    let _ = writeln!(
        out,
        "  {} {}",
        label("config"),
        analysis
            .config
            .as_ref()
            .map_or_else(|| "built-in defaults".to_string(), |path| linked_file(&path.display().to_string(), links))
    );
    let caches: Vec<String> = [
        analysis.format.as_ref().and_then(|f| f.cache.clone()),
        analysis.distribution.index_cache.as_ref().map(|p| p.display().to_string()),
    ]
    .into_iter()
    .flatten()
    .map(|path| linked_file(&path, links))
    .collect();
    if !caches.is_empty() {
        let _ = writeln!(out, "  {} {}", label("caches"), caches.join(", "));
    }
    if !analysis.package_caches.is_empty() {
        // What became of each package in the end, grouped by that: a cache
        // found stale and stored again counts as stored.
        let mut last: Vec<(&str, &str)> = Vec::new();
        for (name, _, state) in &analysis.package_caches {
            match last.iter_mut().find(|(n, _)| n == name) {
                Some(entry) => entry.1 = state,
                None => last.push((name, state)),
            }
        }
        let group = |test: &dyn Fn(&str) -> bool, show: &dyn Fn(&str, &str) -> String| -> Vec<String> {
            last.iter().filter(|(_, s)| test(s)).map(|(n, s)| show(n, s)).collect()
        };
        let parts: Vec<String> = [
            ("cached", group(&|s| s == "cached", &|n, _| n.to_string())),
            (
                "partly cached",
                group(&|s| s.contains("% cached"), &|n, s| format!("{n} {}", s.split(" cached").next().unwrap_or(s))),
            ),
            ("stored", group(&|s| s == "stored", &|n, _| n.to_string())),
            ("stale", group(&|s| s.starts_with("stale"), &|n, s| format!("{n} ({})", s.trim_start_matches("stale: ")))),
            (
                "not stored",
                group(&|s| s.starts_with("not stored"), &|n, s| {
                    format!("{n} ({})", s.trim_start_matches("not stored: "))
                }),
            ),
        ]
        .into_iter()
        .filter(|(_, names)| !names.is_empty())
        .map(|(what, names)| format!("{what}: {}", crate::linter::shared::readable(&names.join(", "))))
        .collect();
        let _ = writeln!(out, "  {} {}", label("package caches"), parts.join(", "));
    }
    let _ = writeln!(out, "  {} {} files, {} tokens", label("read"), analysis.files.len(), analysis.steps);
    if let Some(defines) = defines_line(root) {
        let _ = writeln!(out, "  {} {defines}", label("defines"));
    }
    if let Some(uses) = environment_uses_line(analysis, root) {
        let _ = writeln!(out, "  {} {uses}", label("environments used"));
    }
    contents(&mut out, root, "  ", detail);
    for (i, child) in root.children.iter().enumerate() {
        node(&mut out, child, "", i + 1 == root.children.len(), 1, detail);
    }
    if detail.depth < usize::MAX {
        let _ = writeln!(out, "{}", label("  `--all` shows every file and what it defines"));
    }
    out
}

#[derive(Clone, Copy)]
pub struct Detail {
    pub depth: usize,
    pub contents: bool,
}

impl Detail {
    pub fn brief() -> Detail {
        Detail { depth: 1, contents: false }
    }
    pub fn full() -> Detail {
        Detail { depth: usize::MAX, contents: true }
    }
}

fn node(out: &mut String, node: &crate::queries::query::Node, prefix: &str, last: bool, depth: usize, detail: Detail) {
    let branch = if last { "└─ " } else { "├─ " };
    let hidden = node.children.len();
    let options = if node.options.is_empty() { String::new() } else { format!("[{}]", node.options.join(",")) };
    let status = if node.status == "read" { String::new() } else { format!(" {}", label(node.status)) };
    let _ = writeln!(
        out,
        "{prefix}{branch}{}{}{status}{}",
        subject(&node.name),
        label(&options),
        node.identification
            .as_ref()
            .filter(|text| !text.is_empty())
            .map(|text| format!("  {}", label(text)))
            .unwrap_or_default()
    );
    let inner = format!("{prefix}{}", if last { "   " } else { "│  " });
    if depth >= detail.depth {
        if hidden > 0 {
            let _ = writeln!(out, "{inner}{}", label(&format!("{hidden} more")));
        }
        return;
    }
    contents(out, node, &inner, detail);
    for (i, child) in node.children.iter().enumerate() {
        self::node(out, child, &inner, i + 1 == node.children.len(), depth + 1, detail);
    }
}

/// The word a definition tag reads as in a sentence: LaTeX calls a macro a
/// "command"; every other tag (`environment`, `switch`, `counter`,
/// `length`, `option`, …) already reads as one, whatever the facts hand it.
fn concept(tag: &str) -> &str {
    if tag == "macro" { "command" } else { tag }
}

/// "3 commands, 2 environments, 1 switch": what the document's own file
/// defines, one clause per tag the facts recorded. Generic, so a tag with
/// no word of its own still reads, pluralized plainly.
fn defines_line(root: &crate::queries::query::Node) -> Option<String> {
    let parts: Vec<String> = root
        .provides
        .iter()
        .filter(|(_, names)| !names.is_empty())
        .map(|(tag, names)| {
            let count = names.len();
            let word = concept(tag);
            // Usage tags are recorded already plural.
            if matches!(word, "labels" | "references" | "citations" | "environments used") {
                return format!("{count} {word}");
            }
            // `plural`'s plain "+s" reads wrong for the two tags that need
            // more than that.
            let irregular = match word {
                "alias" => Some("aliases"),
                "switch" => Some("switches"),
                _ => None,
            };
            match irregular {
                Some(many) if count != 1 => format!("{count} {many}"),
                _ => plural(count, word),
            }
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// How often the document's own environments (`root`'s `environment`
/// provides) were actually opened in the main file, from the run's own
/// `\begin{name}` occurrences, not a count of the definitions themselves.
fn environment_uses_line(
    analysis: &crate::analysis::machine::Analysis,
    root: &crate::queries::query::Node,
) -> Option<String> {
    let owned = root.provides.get("environment")?;
    if owned.is_empty() {
        return None;
    }
    let mut counts: Vec<(&str, usize)> = owned
        .iter()
        .map(|name| {
            let count = analysis
                .facts
                .occurrences
                .iter()
                .filter(|o| {
                    o.kind == crate::engine::builtins::OccKind::BeginEnvironment
                        && o.key == *name
                        && o.span.file == analysis.main_file
                })
                .count();
            (name.as_str(), count)
        })
        .filter(|(_, count)| *count > 0)
        .collect();
    if counts.is_empty() {
        return None;
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    Some(counts.iter().map(|(name, count)| format!("{name} ({count}×)")).collect::<Vec<_>>().join(", "))
}

const SHOWN: usize = 8;

fn contents(out: &mut String, node: &crate::queries::query::Node, prefix: &str, detail: Detail) {
    if !detail.contents {
        return;
    }
    for (tag, names) in &node.provides {
        if names.is_empty() {
            continue;
        }
        let shown: Vec<&str> = names.iter().take(SHOWN).map(String::as_str).collect();
        let rest = names.len().saturating_sub(shown.len());
        let more = if rest > 0 { format!(" +{rest}") } else { String::new() };
        let _ =
            writeln!(out, "{prefix}{} {}{}", label(&format!("{tag}({})", names.len())), shown.join(" "), label(&more));
    }
    if !node.catcodes.is_empty() {
        let _ = writeln!(out, "{prefix}{} {}", label("catcodes"), node.catcodes.join(" "));
    }
}

const TIME_WIDTH: usize = 8 + 3;
const TOKENS_WIDTH: usize = 9 + 7;

/// The run's accounting as one JSON object, for `--stats-json`: what the
/// benchmark page plots. Phase times are in milliseconds.
pub fn stats_json(
    analysis: &crate::analysis::machine::Analysis,
    elapsed: std::time::Duration,
    unchecked: usize,
) -> String {
    use crate::analysis::facts::Severity;
    let facts = &analysis.facts;
    let severity =
        |s: Severity| facts.diagnostics.iter().filter(|d| d.severity == s).map(|d| u64::from(d.count)).sum::<u64>();
    let phases: serde_json::Map<String, Json> = analysis
        .timings
        .phases()
        .into_iter()
        .map(|(phase, took)| (phase.as_str().to_string(), Json::from((took.as_secs_f64() * 1e5).round() / 100.0)))
        .collect();
    // Counts the segments reused whole, so partly reused ones count as rebuilt.
    let package_cache =
        |reused: bool| analysis.package_caches.iter().filter(|(_, _, state)| (state == "cached") == reused).count();
    serde_json::json!({
        "seconds": (elapsed.as_secs_f64() * 1e3).round() / 1e3,
        "peak_mib": crate::analysis::machine::peak_memory().map(|kb| kb / 1024),
        "phases_ms": phases,
        "files": analysis.files.len(),
        "lines": analysis.lines,
        "steps": analysis.steps,
        "runs": analysis.build_runs,
        "pages": facts.text.pages.len(),
        "load_steps": analysis.load_steps,
        "served_steps": analysis.served_steps,
        "definitions": facts.defs.len(),
        "expansions": facts.expansions.len(),
        "forks": analysis.forks,
        "call_memo": { "kept": analysis.call_memo[0], "replayed": analysis.call_memo[1], "steps_saved": analysis.call_memo[2] },
        "peak_paths": analysis.peak_paths,
        "joined_slots": analysis.joined_slots,
        "loop_heads": analysis.loop_heads,
        "vertices": analysis.graph.len(),
        "edges": analysis.graph.edge_count(),
        "diagnostics": {
            "info": severity(Severity::Info),
            "warning": severity(Severity::Warning),
            "imprecision": severity(Severity::Imprecision),
            "unsupported": severity(Severity::Unsupported),
            "assumption": severity(Severity::Assumption),
        },
        "exhausted": analysis.exhausted,
        "limits_hit": analysis.limits.len(),
        // the limit that ended the run or the build early, as the last line of a lint names it
        "stopped": incomplete(analysis, unchecked),
        // false: served from the stored run, whose per-line step counts and phases were not kept
        "counted": analysis.hot.is_some(),
        "rules": crate::linter::rules().len(),
        "cache": {
            "discovery": analysis.distribution.index_cached,
            "kernel": analysis.format.as_ref().map(|f| f.cached),
            "packages_reused": package_cache(true),
            "packages_rebuilt": package_cache(false),
        },
    })
    .to_string()
}

pub fn timings(analysis: &crate::analysis::machine::Analysis, links: Links) -> String {
    let mut out = String::from("\n");
    let _ = writeln!(out, "{}", heading("phase"));
    for (phase, elapsed) in analysis.timings.phases() {
        let note = match phase {
            crate::util::timing::Phase::Discovery => {
                let index = &analysis.distribution;
                let source = marker(index.index_cached, "cache hit", "indexed");
                detail(&format!(
                    "{source}: {} files in {} trees via {}",
                    index.indexed,
                    index.roots.len(),
                    index.discovery.as_str()
                ))
            }
            crate::util::timing::Phase::Format => match &analysis.format {
                Some(format) => {
                    let source = marker(format.cached, "cache hit", "interpreted");
                    detail(&format!("{source}: {}", format.source))
                }
                None => detail("no format"),
            },
            crate::util::timing::Phase::Document => detail(&format!("{} files read", analysis.files.len())),
            crate::util::timing::Phase::Lint => {
                let slow: Vec<String> = analysis
                    .timings
                    .rules()
                    .iter()
                    .take(3)
                    .map(|(code, t, _)| format!("{code} {:.1} s", t.as_secs_f64()))
                    .collect();
                detail(&format!("{} rules, slowest {}", crate::linter::rules().len(), slow.join(", ")))
            }
            crate::util::timing::Phase::Hooks | crate::util::timing::Phase::Fix => String::new(),
        };
        let _ = writeln!(out, "  {:<10} {:>8.1} ms{note}", phase.as_str(), elapsed.as_secs_f64() * 1000.0);
    }

    let calls = analysis.timings.top_calls(15);
    if !calls.is_empty() {
        let _ = writeln!(out, "{}", heading("most expanded"));
        for (sym, count) in calls {
            let _ = writeln!(out, "  {count:>12}  \\{}", analysis.interner.name(sym));
        }
    }

    // a file's name without its directory
    let base =
        |file| analysis.files.get(usize::from(file)).map_or("", |f| f.path.rsplit('/').next().unwrap_or_default());
    let sites = analysis.timings.top_sites(15);
    if !sites.is_empty() {
        let _ = writeln!(out, "{}", heading("costliest lines (tokens read until the next own line)"));
        for ((file, line), tokens) in sites {
            let name = base(file);
            let _ = writeln!(out, "  {tokens:>12}  {name}:{line}");
        }
    }

    let written = analysis.timings.top_written(10);
    if !written.is_empty() {
        let _ = writeln!(out, "{}", heading("costliest written lines (tokens to run them where they are read back)"));
        for ((file, line), (tokens, lines, text)) in written {
            let name = base(file);
            let _ = writeln!(out, "  {tokens:>12}  {name}:{line} ×{lines}  {}", label(&terminal_safe(&text)));
        }
    }

    let root = crate::queries::query::summary(analysis);
    let mut rows: Vec<(String, &crate::queries::query::Node)> = Vec::new();
    flatten(&root, String::new(), true, true, &mut rows);
    if rows.is_empty() {
        return out;
    }
    // `flatten` folds repeat reads of a file, even under a different parent,
    // into one line. A frame this run opened counts at least the token that
    // finds its end, so zero tokens on `read` means no frame.
    let mut again: Vec<&str> = Vec::new();
    rows.retain(|(_, node)| {
        let repeat = node.tokens == 0 && matches!(node.status, "already-loaded" | "read");
        if repeat {
            again.push(node.name.as_str());
        }
        !repeat
    });
    let name_width = rows.iter().map(|(name, _)| width(name)).max().unwrap_or(0);
    // Indent, name, time, tokens and the gutters between them, as the row is printed.
    let fixed = 2 + name_width + 1 + TIME_WIDTH + 2 + TOKENS_WIDTH + 2;
    let path_room = terminal_width().saturating_sub(fixed);

    let _ = writeln!(out, "{}", heading("file"));
    for (name, node) in &rows {
        let pad = name_width - width(name);
        let path_width = if node.path.is_empty() {
            0
        } else if node.tokens == 0 {
            path_room.saturating_sub(width(why_empty(node)) + 3)
        } else if node.cached {
            path_room.saturating_sub(" (from its cache)".len())
        } else {
            path_room
        }
        .max(MIN_COLUMN);
        let path = if node.path.is_empty() {
            let reason = why_empty(node);
            if reason.is_empty() { note(node) } else { reason.to_string() }
        } else if node.tokens == 0 {
            format!("{} ({})", tail(&node.path, path_width), why_empty(node))
        } else if node.cached {
            format!("{} ({CACHED}from its cache{CACHED:#})", tail(&node.path, path_width))
        } else {
            tail(&node.path, path_width)
        };
        let shown =
            if node.path.is_empty() { label(&path) } else { label(&hyperlink(&path, &file_url(&node.path), links)) };
        let _ = writeln!(out, "  {name}{:pad$} {:>8.1} ms  {:>9} tokens  {shown}", "", node.millis, node.tokens);
    }
    if !again.is_empty() {
        again.sort_unstable();
        again.dedup();
        let _ = writeln!(out, "  {}", label(&format!("read again, no further cost: {}", again.join(", "))));
    }
    out
}

fn detail(text: &str) -> String {
    format!("  {}", label(text))
}

fn marker(cached: bool, hit: &str, miss: &'static str) -> String {
    if cached { format!("{CACHED}{hit}{CACHED:#}{DIM}") } else { miss.to_string() }
}

fn flatten<'a>(
    node: &'a crate::queries::query::Node,
    prefix: String,
    root: bool,
    last: bool,
    rows: &mut Vec<(String, &'a crate::queries::query::Node)>,
) {
    let name = if root {
        node.name.clone()
    } else {
        format!("{prefix}{}{}", if last { "└─ " } else { "├─ " }, node.name)
    };
    rows.push((name, node));
    let inner = if root { String::new() } else { format!("{prefix}{}", if last { "   " } else { "│  " }) };
    // A file read once is listed once. Repeats, in any order, are gathered
    // into the row of the first of them.
    let mut shown: Vec<usize> = Vec::new();
    let mut repeats: Vec<&str> = Vec::new();
    for (i, child) in node.children.iter().enumerate() {
        if child.tokens == 0 && node.children[..i].iter().any(|seen| seen.name == child.name) {
            repeats.push(child.name.as_str());
            continue;
        }
        shown.push(i);
    }
    for (position, index) in shown.iter().enumerate() {
        let child = &node.children[*index];
        let last = position + 1 == shown.len();
        flatten(child, inner.clone(), false, last && repeats.is_empty(), rows);
    }
    if !repeats.is_empty() {
        repeats.sort_unstable();
        repeats.dedup();
        let first = node.children.first().expect("a repeat implies a child");
        let name = format!("{inner}└─ {} read again", repeats.join(", "));
        rows.push((name, first));
    }
}

fn note(node: &crate::queries::query::Node) -> String {
    match node.status {
        "read" => String::new(),
        other => other.replace('-', " "),
    }
}

/// Why a file cost nothing: it was read before, or never read at all.
fn why_empty(node: &crate::queries::query::Node) -> &'static str {
    match node.status {
        "already-loaded" => "read once, above",
        "not-found" => "not found",
        "skipped" => "skipped by the configuration",
        "not-followed" => "not followed",
        "unreadable" => "could not be read",
        "too-deep" => "past the file_depth limit",
        _ => "requested again",
    }
}

/// `text` if it fits `limit` columns, else `…` and its end, which starts with no mark of a dropped character.
fn tail(text: &str, limit: usize) -> String {
    if width(text) <= limit {
        return text.to_string();
    }
    let mut ends = text.char_indices().filter(|(_, c)| c.width() != Some(0)).map(|(at, _)| &text[at..]);
    format!("…{}", ends.find(|end| width(end) < limit).unwrap_or_default())
}

/// A path shown by its name and linked to the file itself, when the terminal
/// takes links. The whole path otherwise.
fn linked_file(path: &str, links: Links) -> String {
    let name = Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path);
    if links.0 { hyperlink(name, &file_url(path), links) } else { path.to_string() }
}

pub(crate) fn file_url(path: &str) -> String {
    super::board::file_url(Path::new(path))
}

/// `records` as every format but LSP shows them: findings in source order (files in first-named order), columns in code points.
/// No string holds satex's own spelling of unknown text or engine state ([`crate::linter::shared::readable`]).
/// A row or list item about state TeX has no word for is left out, and with it the edges to its `node`.
/// Satex counts columns in bytes, as pdfTeX does; LSP converts them to UTF-16 itself. A place is an object with `line` and `col`;
/// its file is its own `path` or the nearest enclosing one's.
pub fn shown(mut out: Vec<Record>) -> Vec<Record> {
    /// Whether what the row is about is satex's own: its `name`, or the `callee` of a call.
    fn bookkeeping(row: &Record) -> bool {
        let of = |key| row.get(key).and_then(Json::as_str).is_some_and(crate::linter::shared::is_bookkeeping);
        of("name") || of("callee")
    }
    fn walk_map(map: &mut Record, path: Option<&str>, sources: &crate::linter::fix::Sources) {
        let path = map.get("path").and_then(Json::as_str).map(str::to_string).or(path.map(str::to_string));
        if let (Some(p), Some(line), Some(col)) =
            (&path, map.get("line").and_then(Json::as_u64), map.get("col").and_then(Json::as_u64))
        {
            let pos = crate::text::Pos::new(line.max(1) as u32, col.max(1) as u32);
            if let Some(c) = sources.get(p).and_then(|text| text.code_point_col(pos)) {
                map.insert("col".into(), c.into());
            }
        }
        map.values_mut().for_each(|v| walk(v, path.as_deref(), sources));
    }
    fn walk(value: &mut Json, path: Option<&str>, sources: &crate::linter::fix::Sources) {
        match value {
            Json::Object(map) => walk_map(map, path, sources),
            Json::Array(items) => {
                items.retain(|v| match v {
                    Json::Object(row) => !bookkeeping(row),
                    v => !v.as_str().is_some_and(crate::linter::shared::is_bookkeeping),
                });
                let states = items.iter().any(|v| v.as_str().is_some_and(crate::linter::shared::names_state));
                items.iter_mut().for_each(|v| walk(v, path, sources));
                // several states of one primitive are one name; a list of states is a set
                if states {
                    let mut seen = std::collections::HashSet::new();
                    items.retain(|v| v.as_str().is_none_or(|s| seen.insert(s.to_string())));
                }
            }
            // the last net below [`Analysis::spelled`]: a name built around unknown text, a message quoting it
            Json::String(s) if crate::linter::shared::names_internals(s) => {
                *s = crate::linter::shared::readable(s);
            }
            _ => {}
        }
    }
    let mut gone = std::collections::HashSet::new();
    out.retain(|r| {
        let own = bookkeeping(r);
        gone.extend(r.get("node").and_then(Json::as_u64).filter(|_| own));
        !own
    });
    if !gone.is_empty() {
        for edges in out.iter_mut().filter_map(|r| r.get_mut("edges")).filter_map(Json::as_array_mut) {
            edges.retain(|e| e.get("to").and_then(Json::as_u64).is_none_or(|to| !gone.contains(&to)));
        }
    }
    let sources = crate::linter::fix::Sources::default();
    out.iter_mut().for_each(|r| walk_map(r, None, &sources));
    // Other records (trace steps) keep their order: it is time, not place.
    if out.iter().all(|r| r.contains_key("severity") && r.contains_key("code")) {
        let mut files: Vec<String> = Vec::new();
        for r in &out {
            let path = field(r, "path");
            if !files.contains(&path) {
                files.push(path);
            }
        }
        let file = |r: &Record| files.iter().position(|f| *f == field(r, "path"));
        out.sort_by_cached_key(|r| {
            (file(r), num(r, "line", 0), num(r, "col", 0), field(r, "code"), field(r, "message"))
        });
    }
    out
}

/// The column [`shown`] gives one place.
pub fn shown_col(path: &str, line: u32, col: u32) -> u32 {
    let at = shown(vec![Record::from_iter([
        ("path".into(), path.into()),
        ("line".into(), line.into()),
        ("col".into(), col.into()),
    ])]);
    at[0]["col"].as_u64().map_or(col, |c| c as u32)
}

/// Where a tool outside satex looks for `path`: below the repository satex runs in (below the working
/// directory outside one), `/` between folders. `None` for a file that is not there.
fn repository_path(path: &str) -> Option<String> {
    static ROOT: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    let root = ROOT.get_or_init(|| {
        let here = std::env::current_dir().and_then(|d| d.canonicalize()).ok()?;
        Some(crate::linter::repository(&here).unwrap_or(here))
    });
    // a file that is gone (an unsaved buffer) has its folder still
    let path = Path::new(path);
    let real = path.canonicalize().or_else(|_| {
        let dir = crate::project::paths::dir_of(path).canonicalize()?;
        Ok::<_, std::io::Error>(dir.join(path.file_name().unwrap_or_default()))
    });
    let real = real.ok()?;
    let parts = real.strip_prefix(root.as_ref()?).ok()?.components();
    Some(parts.map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))
}

/// `path` as a SARIF `uri`: relative to the repository, else a `file://` URL.
fn artifact_uri(path: &str) -> String {
    let encoded = |p: String| percent_encoding::utf8_percent_encode(&p, crate::util::url::URL_PATH).to_string();
    repository_path(path).map_or_else(|| file_url(path), encoded)
}

pub fn github(records: &[Record]) -> String {
    let mut out = String::new();
    // the signs that end a command's text, and those that end one of its properties
    let data = |t: &str| t.replace('%', "%25").replace('\n', "%0A").replace('\r', "%0D");
    let property = |t: &str| data(t).replace(':', "%3A").replace(',', "%2C");
    for record in records {
        let level = level(record, "notice");
        let message = field(record, "message");
        let title = crate::linter::label(&field(record, "code"));
        let file = field(record, "path");
        let line = num(record, "line", 1);
        let column = num(record, "col", 1);
        let (file, title) = (property(&repository_path(&file).unwrap_or(file)), property(&title));
        let _ = writeln!(out, "::{level} file={file},line={line},col={column},title={title}::{}", data(&message));
    }
    out
}

/// `compact`: one line per finding, `file:line:col: severity code message`, nothing
/// elided, so a pipe or a grep sees the whole message. Records without a
/// message (not findings) keep the table.
pub fn compact(records: &[Record], links: Links) -> String {
    if records.iter().any(|r| r.get("message").is_none()) {
        return table(records, links, &[]);
    }
    let mut out = String::new();
    for record in records {
        let field = |name: &str| field(record, name);
        let message = field("message").split_whitespace().collect::<Vec<_>>().join(" ");
        let _ = writeln!(out, "{}: {} {} {message}", place_text(record), field("severity"), field("code"));
    }
    out
}

/// Findings as TeX's own log reports them: a file frame `(./f.tex … )`,
/// `! Package satex Error: …` with `l.⟨line⟩`, and `Package satex Warning:
/// … on input line ⟨line⟩.` for the rest, which TeXstudio's log view reads.
pub fn texlog(records: &[Record]) -> String {
    let mut out = String::new();
    let sources = crate::linter::fix::Sources::default();
    for record in records {
        let text = |key: &str| field(record, key).replace('\n', " ");
        let line = num(record, "line", 1);
        let (path, code, message) = (text("path"), crate::linter::label(&text("code")), text("message"));
        // TeX opens a file as `(./name.tex`.
        let path = if path.starts_with(['/', '.']) { path } else { format!("./{path}") };
        // TeX shows the line broken where it stopped: the read part after `l.⟨line⟩`, the rest below.
        let col = num(record, "col", 1).max(1) as usize - 1;
        let source = sources.get(&text("path")).map(|t| t.line(line as u32).trim_end().to_string()).unwrap_or_default();
        let cut = source.char_indices().nth(col).map_or(source.len(), |(i, _)| i);
        let (read, rest) = source.split_at(cut);
        let rest = if rest.is_empty() {
            String::new()
        } else {
            format!("\n{}{rest}", " ".repeat(format!("l.{line} {read}").chars().count()))
        };
        let _ = match record.get("severity").and_then(Json::as_str) {
            Some("error") => {
                writeln!(out, "({path}\n! Package satex Error: {code}: {message}.\nl.{line} {read}{rest}\n)")
            }
            _ => writeln!(out, "({path}\nPackage satex Warning: {code}: {message} on input line {line}.\n)"),
        };
    }
    out
}

pub fn sarif(records: &[Record], version: &str) -> String {
    let rules: Vec<serde_json::Value> = {
        let mut codes: Vec<String> = records.iter().map(|r| field(r, "code")).collect();
        codes.sort();
        codes.dedup();
        codes.into_iter().map(|code| sarif_rule(&code)).collect()
    };
    let results: Vec<serde_json::Value> = records
        .iter()
        .map(|record| {
            let path = field(record, "path");
            let line = num(record, "line", 1);
            let column = num(record, "col", 1);
            let mut result = serde_json::json!({
                "ruleId": rule_id(&field(record, "code")),
                "level": level(record, "note"),
                "message": { "text": field(record, "message") },
                "locations": [{
                    "physicalLocation": {
                        "artifactLocation": { "uri": artifact_uri(&path) },
                        "region": { "startLine": line, "startColumn": column }
                    }
                }],
                "properties": { "fix": record.get("fix") },
            });
            if let Some(fixes) = sarif_fixes(record) {
                result["fixes"] = fixes;
            }
            // § 3.35: `inSource` a comment, `external` a file beside it
            if let Some(by) = record.get(crate::linter::SUPPRESSED).and_then(Json::as_str) {
                let kind = if by == "document" { "inSource" } else { "external" };
                let why = match by == crate::linter::SETTINGS {
                    true => "set by the project itself, not by the user".to_string(),
                    false => format!("switched off by the {by} itself, not by the user"),
                };
                result["suppressions"] = serde_json::json!([{ "kind": kind, "justification": why }]);
            }
            if let Some(related) = record.get("related").and_then(Json::as_array) {
                let place = |r: &Json| {
                    let line = r["line"].as_u64().unwrap_or(1);
                    let text = r.get("note").and_then(Json::as_str).unwrap_or("related");
                    serde_json::json!({
                        "physicalLocation": {
                            "artifactLocation": { "uri": artifact_uri(&plain(r.get("path").unwrap_or(&Json::Null))) },
                            "region": { "startLine": line, "startColumn": r["col"].as_u64().unwrap_or(1) }
                        },
                        "message": { "text": text },
                    })
                };
                result["relatedLocations"] = related.iter().map(place).collect();
            }
            result
        })
        .collect();
    let report = serde_json::json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": { "driver": { "name": "satex", "version": version, "rules": rules } },
            "columnKind": "unicodeCodePoints",
            "results": results,
        }],
    });
    serde_json::to_string_pretty(&report).unwrap_or_default()
}

/// The edits a finding's fix carries, grouped by file in the order given.
fn edits_by_file(record: &Record) -> Vec<(String, Vec<crate::text::Edit>)> {
    let mut out: Vec<(String, Vec<crate::text::Edit>)> = Vec::new();
    let edits = record.get("edits").and_then(Json::as_array).into_iter().flatten();
    for edit in edits.filter_map(crate::text::Edit::from_json) {
        match out.iter_mut().find(|(path, _)| *path == edit.path) {
            Some((_, list)) => list.push(edit),
            None => out.push((edit.path.clone(), vec![edit])),
        }
    }
    out
}

/// SARIF 2.1.0 § 3.55: a fix is the changes it makes, so a finding whose
/// fix is prose only has none; its prose is under `properties.fix`.
fn sarif_fixes(record: &Record) -> Option<Json> {
    let changes: Vec<Json> = edits_by_file(record)
        .into_iter()
        .map(|(path, edits)| {
            let replacements: Vec<Json> = edits
                .iter()
                .map(|edit| {
                    serde_json::json!({
                        "deletedRegion": {
                            "startLine": edit.start.line,
                            "startColumn": edit.start.col,
                            "endLine": edit.end.line,
                            "endColumn": edit.end.col,
                        },
                        "insertedContent": { "text": edit.replacement },
                    })
                })
                .collect();
            serde_json::json!({ "artifactLocation": { "uri": artifact_uri(&path) }, "replacements": replacements })
        })
        .collect();
    let description = serde_json::json!({ "text": field(record, "fix") });
    let applicability = serde_json::json!({ "applicability": record.get("applicability") });
    (!changes.is_empty()).then(
        || serde_json::json!([{ "description": description, "artifactChanges": changes, "properties": applicability }]),
    )
}

/// The id a finding's rule has outside satex: its number, else its code.
fn rule_id(code: &str) -> String {
    crate::linter::number(code).unwrap_or(code).to_string()
}

/// SARIF 2.1.0 § 3.49: a rule's number as its id, its code as its name.
fn sarif_rule(code: &str) -> Json {
    match crate::linter::number(code) {
        Some(_) => serde_json::json!({ "id": rule_id(code), "name": code, "helpUri": crate::linter::url(code) }),
        None => serde_json::json!({ "id": code }),
    }
}

/// LSP severities (`DiagnosticSeverity`): 1 error, 2 warning, 3 information, 4 hint.
/// A finding's severity as a CI annotation level: errors and warnings by name, else `other`.
fn level(record: &Record, other: &'static str) -> &'static str {
    match record.get("severity").and_then(Json::as_str) {
        Some("error") => "error",
        Some("warning") => "warning",
        _ => other,
    }
}

fn lsp_severity(record: &Record) -> u8 {
    match record.get("severity").and_then(Json::as_str) {
        Some("error") => 1,
        Some("warning") => 2,
        Some("hint") => 4,
        _ => 3,
    }
}

/// Findings as a language server publishes them: per file, the
/// `Diagnostic`s and the `quickfix` `CodeAction`s that repair them, with
/// positions 0-based and columns in UTF-16 code units, as the protocol
/// counts them. An editor integration hands these on unchanged.
pub fn lsp(records: &[Record]) -> String {
    let render = Published::under(&file_url);
    let mut files: Vec<(String, Vec<(&Record, Json)>)> = Vec::new();
    for record in records {
        let path = field(record, "path");
        let found = (record, render.diagnostic(record));
        match files.iter_mut().find(|(p, _)| *p == path) {
            Some((_, list)) => list.push(found),
            None => files.push((path, vec![found])),
        }
    }
    let out: Vec<Json> = files
        .into_iter()
        .map(|(path, found)| {
            let actions = render.actions(found.iter().map(|(r, d)| (*r, d)));
            let diagnostics: Vec<Json> = found.into_iter().map(|(_, d)| d).collect();
            serde_json::json!({ "uri": file_url(&path), "diagnostics": diagnostics, "codeActions": actions })
        })
        .collect();
    serde_json::to_string_pretty(&out).unwrap_or_default()
}

/// The column just past what a finding at `col` is about: a command with
/// the `{…}`/`[…]` groups that follow it on its line (to the line's end
/// when one stays open, as a runaway argument does), else the word there.
fn call_end(line: &str, col: u32) -> u32 {
    let start = crate::engine::source::byte_of_col(line, col).min(line.len());
    let rest = &line[start..];
    let mut chars = rest.char_indices().peekable();
    let word = |c: char| c.is_alphanumeric() || c == '@';
    let mut end = match chars.next() {
        Some((_, '\\')) => {
            let first = chars.next().map_or(1, |(i, c)| i + c.len_utf8());
            let mut end = first;
            while let Some(&(i, c)) = chars.peek().filter(|(_, c)| word(*c) && rest[1..first].chars().all(word)) {
                end = i + c.len_utf8();
                chars.next();
            }
            end
        }
        Some((_, c)) if word(c) => rest.find(|c: char| !word(c)).unwrap_or(rest.len()),
        Some((_, c)) => c.len_utf8(),
        None => 0,
    };
    if rest.starts_with('\\') {
        let base = end;
        let (mut depth, mut closed) = (0u32, base);
        for (i, c) in rest[base..].char_indices() {
            match c {
                '{' | '[' => depth += 1,
                '}' | ']' if depth > 0 => {
                    depth -= 1;
                    if depth == 0 {
                        closed = base + i + 1;
                    }
                }
                '*' | ' ' if depth == 0 => {}
                _ if depth == 0 => break,
                _ => {}
            }
        }
        end = if depth > 0 { rest.len() } else { closed };
    }
    crate::engine::source::col_of_byte(line, start + end)
}

/// Findings as the protocol has them: positions counted in the texts as first read, and the URI each path is published
/// under.
pub struct Published<'u> {
    sources: crate::linter::fix::Sources,
    uri: &'u dyn Fn(&str) -> String,
    /// The URI of each path asked for: the server's looks at the disk.
    uris: std::cell::RefCell<crate::fixed::HashMap<String, String>>,
}

impl<'u> Published<'u> {
    pub fn under(uri: &'u dyn Fn(&str) -> String) -> Self {
        Published { sources: Default::default(), uri, uris: Default::default() }
    }

    pub fn uri(&self, path: &str) -> String {
        if let Some(uri) = self.uris.borrow().get(path) {
            return uri.clone();
        }
        let uri = (self.uri)(path);
        self.uris.borrow_mut().insert(path.to_string(), uri.clone());
        uri
    }

    fn position(&self, path: &str, line: u64, col: u64) -> Json {
        let pos = crate::text::Pos::new(line.max(1) as u32, col.max(1) as u32);
        let (line, character) =
            self.sources.get(path).and_then(|text| text.utf16(pos)).unwrap_or((pos.line - 1, pos.col - 1));
        serde_json::json!({ "line": line, "character": character })
    }

    /// The `Diagnostic` of `record`.
    pub fn diagnostic(&self, record: &Record) -> Json {
        let path = field(record, "path");
        let line = num(record, "line", 1);
        let col = num(record, "col", 1);
        let end =
            self.sources.get(&path).map_or(col, |text| call_end(text.line(line.max(1) as u32), col as u32) as u64);
        let code = field(record, "code");
        let mut diagnostic = serde_json::json!({
            "range": { "start": self.position(&path, line, col), "end": self.position(&path, line, end) },
            "severity": lsp_severity(record),
            "code": rule_id(&code),
            "source": "satex",
            "message": field(record, "message"),
            "data": { "rule": code, "category": record.get("category"), "fix": record.get("fix"), "applicability": record.get("applicability"), "group": record.get("group") },
        });
        if crate::linter::settled(&code) {
            diagnostic["data"]["settled"] = true.into();
        }
        if record.get("provisional").is_some() {
            diagnostic["data"]["provisional"] = true.into();
        }
        if crate::linter::number(&code).is_some() {
            diagnostic["codeDescription"] = serde_json::json!({ "href": crate::linter::url(&code) });
        }
        if let Some(related) = record.get("related").and_then(Json::as_array) {
            let place = |r: &Json| {
                let path = plain(r.get("path").unwrap_or(&Json::Null));
                let (line, col) = (r["line"].as_u64().unwrap_or(1), r["col"].as_u64().unwrap_or(1));
                let at = self.position(&path, line, col);
                let note = r.get("note").and_then(Json::as_str).unwrap_or("repeated here");
                serde_json::json!({ "location": { "uri": self.uri(&path), "range": { "start": at, "end": at } }, "message": note })
            };
            diagnostic["relatedInformation"] = related.iter().map(place).collect();
        }
        diagnostic
    }

    /// The `CodeAction`s of a file's findings, each with its diagnostic, and the fixes of several at once.
    pub fn actions<'r>(&self, found: impl Iterator<Item = (&'r Record, &'r Json)>) -> Vec<Json> {
        let mut actions = Vec::new();
        for (record, diagnostic) in found {
            // The finding's fix, and each other way to repair it (never in a fix-all).
            let others = record.get("alternatives").and_then(Json::as_array).into_iter().flatten();
            let fixes = std::iter::once((record, false)).chain(others.filter_map(Json::as_object).map(|a| (a, true)));
            for (fix, alternative) in fixes {
                let changes: serde_json::Map<String, Json> = edits_by_file(fix)
                    .into_iter()
                    .map(|(file, edits)| {
                        let edits: Vec<Json> = edits
                            .iter()
                            .map(|edit| {
                                serde_json::json!({
                                    "range": {
                                        "start": self.position(&file, edit.start.line.into(), edit.start.col.into()),
                                        "end": self.position(&file, edit.end.line.into(), edit.end.col.into()),
                                    },
                                    "newText": edit.replacement,
                                })
                            })
                            .collect();
                        (self.uri(&file), Json::Array(edits))
                    })
                    .collect();
                if changes.is_empty() {
                    continue;
                }
                let mut action = serde_json::json!({
                    "title": field(fix, "fix"),
                    "kind": "quickfix",
                    "diagnostics": [diagnostic],
                    "isPreferred": !alternative && fix.get("applicability").and_then(Json::as_str) == Some("safe"),
                    "edit": { "changes": changes },
                });
                if alternative {
                    action["data"] =
                        serde_json::json!({ "alternative": true, "applicability": fix.get("applicability") });
                }
                actions.push(action);
            }
        }
        actions.extend(fix_all(&actions));
        actions
    }
}

/// The fixes of a file at once, per rule, per category and all of them: an
/// action where a scope has several. Safe fixes only, and again with the
/// unsafe ones where a scope has some (`data.unsafe`, never preferred).
/// Edits merge in source order; one overlapping an earlier one waits for the
/// next check. `data` names the scope (`rule`, `category`, `all`), its key and
/// how many findings it fixes.
fn fix_all(actions: &[Json]) -> Vec<Json> {
    fn field<'a>(a: &'a Json, k: &str) -> &'a str {
        a["diagnostics"][0]["data"][k].as_str().unwrap_or_default()
    }
    let mut scopes: Vec<(&str, &str)> = vec![("all", "")];
    for a in actions {
        for scope in [("category", field(a, "category")), ("rule", field(a, "rule"))] {
            if !scope.1.is_empty() && !scopes.contains(&scope) {
                scopes.push(scope);
            }
        }
    }
    let mut out = Vec::new();
    for (scope, key) in scopes {
        let within = |a: &&Json| (scope == "all" || field(a, scope) == key) && a["data"]["alternative"] != true;
        let safe: Vec<&Json> = actions.iter().filter(within).filter(|a| a["isPreferred"] == true).collect();
        let all: Vec<&Json> = actions.iter().filter(within).collect();
        for (unsafe_, mine) in [(false, safe), (true, all)] {
            let mine = applied(mine);
            let enough = if unsafe_ { mine.iter().any(|a| a["isPreferred"] != true) } else { mine.len() >= 2 };
            if !enough {
                continue;
            }
            let what = if scope == "all" { String::new() } else { format!(" {key}") };
            let kind = if unsafe_ { ", unsafe too" } else { "" };
            let mut changes = serde_json::Map::new();
            for a in &mine {
                for (file, edits) in a["edit"]["changes"].as_object().into_iter().flatten() {
                    let list = changes.entry(file.clone()).or_insert_with(|| Json::Array(Vec::new()));
                    let Some(list) = list.as_array_mut() else { continue };
                    let new = edits.as_array().into_iter().flatten().filter(|e| !list.contains(e)).cloned();
                    let new: Vec<Json> = new.collect();
                    list.extend(new);
                }
            }
            out.push(serde_json::json!({
                "title": format!("Fix all{what} in this file ({}{kind})", mine.len()),
                "kind": "quickfix",
                "diagnostics": mine.iter().map(|a| a["diagnostics"][0].clone()).collect::<Vec<_>>(),
                "edit": { "changes": changes },
                "data": { "scope": scope, "key": key, "count": mine.len(), "unsafe": unsafe_ },
            }));
        }
    }
    out
}

/// The fixes of `actions` one round of `satex lint --fix` applies: whole fixes in the order they
/// start, each left out when an edit of it overlaps one taken (the next round, after the edit,
/// takes it). Never a part of a fix, and a fix-all counts only what it applies.
fn applied(mut actions: Vec<&Json>) -> Vec<&Json> {
    type Range = (String, (u64, u64), (u64, u64), String);
    let at = |p: &Json| (p["line"].as_u64().unwrap_or(0), p["character"].as_u64().unwrap_or(0));
    let ranges = |a: &Json| -> Vec<Range> {
        let files = a["edit"]["changes"].as_object().into_iter().flatten();
        let edits = files.flat_map(|(f, e)| e.as_array().into_iter().flatten().map(move |e| (f.clone(), e)));
        edits.map(|(f, e)| (f, at(&e["range"]["start"]), at(&e["range"]["end"]), e["newText"].to_string())).collect()
    };
    // As `--fix` has it: two different insertions at one place both go in, the same one twice once. A line two fixes
    // ask for, the load of a package both need, stands for both.
    let line = |r: &Range| r.1 == r.2 && r.3.contains("\\n");
    let overlaps =
        |a: &Range, b: &Range| a.0 == b.0 && ((a.1 < b.2 && b.1 < a.2) || (a.1 == a.2 && a == b && !line(a)));
    actions.sort_by_cached_key(|a| ranges(a).into_iter().map(|r| (r.0, r.1)).min());
    // Those taken overlap nowhere, so they end in the order they start: only the last ones starting before a range's
    // end may reach into it.
    let mut taken: std::collections::BTreeSet<Range> = Default::default();
    let clashes = |taken: &std::collections::BTreeSet<Range>, r: &Range| {
        let before = taken.range(..(r.0.clone(), r.2, (0, 0), String::new())).rev();
        taken.contains(r) && !line(r) || before.take_while(|o| o.0 == r.0 && o.2 > r.1).any(|o| overlaps(r, o))
    };
    actions.retain(|a| {
        let mine = ranges(a);
        let clash =
            mine.iter().enumerate().any(|(i, r)| clashes(&taken, r) || mine[..i].iter().any(|o| overlaps(r, o)));
        if !clash {
            taken.extend(mine);
        }
        !clash
    });
    actions
}

/// What the run could not follow, in a few lines: every cause with how often
/// it happened and where it first did. `gaps.report: false` turns it off.
pub fn gaps(analysis: &crate::analysis::machine::Analysis) -> String {
    /// Enough to show the causes that matter without burying the answer.
    const SHOWN: usize = 5;
    let records = crate::queries::query::run(
        analysis,
        crate::queries::query::Query::Gaps,
        &crate::queries::query::Filter::Always,
    );
    if records.is_empty() {
        return String::new();
    }
    let mut out = format!("{}\n", heading("recognized gaps"));
    for record in records.iter().take(SHOWN) {
        let count = num(record, "count", 0);
        let code = field(record, "code");
        let line = num(record, "line", 0);
        let file = field(record, "file");
        let _ = writeln!(out, "  {} {count}× first at {file}:{line}", label(&code));
    }
    if records.len() > SHOWN {
        let _ = writeln!(out, "  {}", footer(&format!("… +{}", records.len() - SHOWN)));
    }
    out
}

pub fn heading(text: &str) -> String {
    format!("{BOLD}{text}{BOLD:#}")
}

/// A line under a table naming what it leaves out.
pub fn footer(text: &str) -> String {
    label(&format!("  {text}"))
}

pub fn label(text: &str) -> String {
    format!("{DIM}{text}{DIM:#}")
}

pub fn subject(text: &str) -> String {
    format!("{NAME}{text}{NAME:#}")
}

pub fn good(text: &str) -> String {
    format!("{GOOD}{text}{GOOD:#}")
}

fn paint(style: Style, text: &str) -> String {
    format!("{style}{text}{style:#}")
}

/// Colors one `--stats`/`-v` status line (cache, stats, hotspot, limit),
/// keeping its text. `anstream` drops the codes where color is off.
pub fn status(line: &str) -> String {
    let (lead, body) = line.split_at(line.len() - line.trim_start().len());
    let colored = if let Some(rest) = body.strip_prefix("satex: ") {
        format!("satex: {}", status(rest))
    } else if let Some(rest) = body.strip_prefix("hot ") {
        let (name, rows) = rest.split_once(' ').unwrap_or((rest, ""));
        let label = match name {
            "steps" => fg(AnsiColor::Blue).bold(),
            "forks" => fg(AnsiColor::Magenta).bold(),
            "joins" => fg(AnsiColor::Green).bold(),
            _ => fg(AnsiColor::Yellow).bold(),
        };
        let rows = rows.split("  ").map(|r| match r.split_once(' ') {
            Some((n, at)) => format!("{} {}", paint(BOLD, n), paint(NAME, at)),
            None => r.to_string(),
        });
        format!("hot {} {}", paint(label, name), rows.collect::<Vec<_>>().join("  "))
    } else if let Some(rest) = body.strip_prefix("limits.") {
        let Some((key, rest)) = rest.split_once(" = ") else { return line.to_string() };
        let (value, rest) = rest.split_once(" was reached ").unwrap_or((rest, ""));
        let (count, rest) = rest.split_once(" (").unwrap_or((rest, ""));
        let (at, advice) = rest.split_once("). ").unwrap_or((rest, ""));
        format!(
            "limits.{} = {} was reached {} ({}). {}",
            paint(WARNING, key),
            paint(BOLD, value),
            paint(BOLD, count),
            paint(NAME, at),
            paint(DIM, advice)
        )
    } else if body.starts_with("cache ") {
        match body.split_once("rebuilt (") {
            Some((head, why)) => format!("{head}{} {}", paint(WARNING, "rebuilt"), paint(DIM, &format!("({why}"))),
            None => match body.rsplit_once("reused") {
                Some((head, tail)) => format!("{head}{}{tail}", paint(GOOD, "reused")),
                None => body.to_string(),
            },
        }
    } else if body.starts_with(|c: char| c.is_ascii_digit()) && body.contains(" files") {
        let mut parts = body.split("  |  ");
        let first = parts.next().unwrap_or("");
        let rest = parts.map(|p| match p {
            "budget exhausted" => paint(ERROR, p),
            _ => p.to_string(),
        });
        let all = std::iter::once(paint(BOLD, first)).chain(rest);
        all.collect::<Vec<_>>().join("  |  ")
    } else {
        body.to_string()
    };
    format!("{lead}{colored}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name or a file keeps room to be read when the row is too wide: only free text shrinks to a
    /// stub. Pins `\c_sys_…` for a long name beside a wide body.
    #[test]
    fn identifying_columns_keep_room_when_text_shrinks() {
        let columns = ["name", "body", "file"];
        let mut widths = [30, 60, 14];
        fit(&columns, &mut widths, 70);
        assert_eq!(widths, [30, 20, 14]);
        let mut widths = [30, 60, 14];
        fit(&columns, &mut widths, 10);
        assert_eq!(widths, [24, MIN_COLUMN, 14]);
    }

    /// A query over a big document returns millions of records: `shown` moves them on, it does
    /// not copy them (a copy beside the table and its text put `query definitions` of a 100-page
    /// thesis past 9 GB). Pinned by the text buffers keeping their address.
    #[test]
    fn shown_moves_records_instead_of_copying_them() {
        let records: Vec<Record> = (0..3)
            .map(|i| serde_json::json!({ "name": format!("long-name-{i}"), "line": i }).as_object().unwrap().clone())
            .collect();
        let at = |r: &[Record]| r.iter().map(|r| r["name"].as_str().unwrap().as_ptr()).collect::<Vec<_>>();
        let before = at(&records);
        assert_eq!(at(&shown(records)), before);
    }

    /// `compact` is one whole line per finding. Bug pinned: it was the wide table, which cut
    /// the message to 24 characters even into a pipe.
    #[test]
    fn compact_keeps_the_whole_message_on_one_line() {
        let record = |v: serde_json::Value| v.as_object().unwrap().clone();
        let long = "File ended while scanning use of \\textbf: the argument never closes";
        let one = record(serde_json::json!({
            "file": "a.tex", "line": 5, "col": 1, "severity": "error", "code": "raised-error", "message": long
        }));
        let text = compact(&[one], Links::default());
        assert_eq!(text, format!("a.tex:5:1: error raised-error {long}\n"));
    }

    /// Intuition: `raised-error` holds every TeX error, so folding its fourth away hid an error unlike
    /// the three shown (u16: `\\bar allowed only in math mode` after a `Missing $`). Only repeats of
    /// a shown message fold; a stopped run's precision error is shown, never withheld.
    #[test]
    fn grouping_folds_only_errors_like_those_shown() {
        let record = |line: u64, category: &str, message: &str| {
            let v = serde_json::json!({ "file": "a.tex", "line": line, "col": 1, "severity": "error",
                "code": "raised-error", "category": category, "message": message });
            v.as_object().unwrap().clone()
        };
        let mut records: Vec<Record> =
            (1..=5).map(|line| record(line, "correctness", &format!("Missing $ inserted at {line}"))).collect();
        records.push(record(9, "correctness", "Package amsmath Error: \\bar allowed only in math mode."));
        records.push(record(1, "precision", "analysis stopped here"));
        let text = lint(&records, Links::default(), true);
        assert!(text.contains("\\bar allowed") && text.contains("2 more"), "{text}");
        assert!(text.contains("analysis stopped here") && !text.contains("no findings"), "{text}");
    }

    fn node_with(provides: &[(&'static str, &[&str])]) -> crate::queries::query::Node {
        crate::queries::query::Node {
            name: "root".into(),
            path: String::new(),
            kind: "input",
            status: "read",
            options: Vec::new(),
            identification: None,
            span: None,
            provides: provides
                .iter()
                .map(|(tag, names)| (*tag, names.iter().map(|n| (*n).to_string()).collect()))
                .collect(),
            catcodes: Vec::new(),
            tokens: 0,
            cached: false,
            millis: 0.0,
            children: Vec::new(),
        }
    }

    /// A fix of `rule` in `category` at line 0, columns `from..to`.
    fn fix(rule: &str, category: &str, from: u64, to: u64, safe: bool) -> Json {
        let pos = |c: u64| serde_json::json!({ "line": 0, "character": c });
        serde_json::json!({
            "diagnostics": [{ "data": { "rule": rule, "category": category } }],
            "isPreferred": safe,
            "edit": { "changes": { "f": [{ "range": { "start": pos(from), "end": pos(to) }, "newText": "x" }] } },
        })
    }

    /// A fix-all is one round of `satex lint --fix`: an overlapping fix waits for the next round,
    /// and the title and count name only the fixes the edit applies (c5-17 said 5 and applied 4).
    #[test]
    fn fix_all_scopes_rule_category_and_file_and_drops_overlaps() {
        let actions = [
            fix("a", "style", 0, 2, true),
            fix("a", "style", 1, 3, true),
            fix("a", "style", 3, 4, true),
            fix("b", "style", 5, 6, true),
            fix("c", "correctness", 8, 9, false),
        ];
        let all = fix_all(&actions);
        let scope = |s: &str, k: &str, unsafe_: bool| {
            all.iter().find(|a| a["data"]["scope"] == s && a["data"]["key"] == k && a["data"]["unsafe"] == unsafe_)
        };
        let edits = |a: &Json| a["edit"]["changes"]["f"].as_array().map_or(0, Vec::len);
        for a in &all {
            let count = a["data"]["count"].as_u64().unwrap_or(0) as usize;
            assert_eq!((count, a["diagnostics"].as_array().map_or(0, Vec::len)), (edits(a), edits(a)), "{a}");
            assert!(a["title"].as_str().unwrap_or_default().contains(&format!("({count}")), "{a}");
        }
        let rule = scope("rule", "a", false).expect("rule a");
        assert_eq!(edits(rule), 2, "the overlapping fix waits");
        assert_eq!(scope("category", "style", false).map(edits), Some(3));
        assert_eq!(scope("all", "", false).map(edits), Some(3), "the unsafe fix stays out");
        assert_eq!(scope("all", "", true).map(edits), Some(4), "asked for, it is in");
        assert!(scope("rule", "b", false).is_none(), "one fix needs no fix-all");
    }

    /// A fix of several edits goes in whole or waits whole: half a fix (a load without the
    /// command it serves) is a broken document.
    #[test]
    fn fix_all_never_applies_part_of_a_fix() {
        let mut two = fix("a", "style", 0, 2, true);
        let far = serde_json::json!({ "range": { "start": { "line": 0, "character": 9 }, "end": { "line": 0, "character": 9 } }, "newText": "y" });
        two["edit"]["changes"]["f"].as_array_mut().unwrap().push(far);
        let all = fix_all(&[fix("b", "style", 1, 3, true), two, fix("c", "style", 5, 6, true)]);
        let every = all.iter().find(|a| a["data"]["scope"] == "all" && a["data"]["unsafe"] == false).expect("fix all");
        let texts: Vec<&str> =
            every["edit"]["changes"]["f"].as_array().unwrap().iter().filter_map(|e| e["newText"].as_str()).collect();
        assert_eq!(texts, ["x", "y", "x"], "the two-edit fix whole, the one it overlaps waits");
        assert_eq!(every["data"]["count"], 2);
    }

    #[test]
    fn defines_line_counts_each_tag_separately_and_generically() {
        let node =
            node_with(&[("macro", &["a", "b"]), ("environment", &["e"]), ("switch", &["s"]), ("bespoke", &["x"])]);
        let line = defines_line(&node).unwrap();
        assert!(line.contains("2 commands"), "{line}");
        assert!(line.contains("1 environment"), "{line}");
        assert!(line.contains("1 switch"), "{line}");
        // A tag this has no special word for still reads, plainly pluralized.
        assert!(line.contains("1 bespoke"), "{line}");
    }

    #[test]
    fn defines_line_pluralizes_the_two_irregulars() {
        let node = node_with(&[("alias", &["a", "b"]), ("switch", &["s", "t"])]);
        let line = defines_line(&node).unwrap();
        assert!(line.contains("2 aliases"), "{line}");
        assert!(line.contains("2 switches"), "{line}");
    }

    #[test]
    fn defines_line_is_none_when_nothing_is_defined() {
        assert!(defines_line(&node_with(&[])).is_none());
    }

    #[test]
    fn narrow_columns_terminate() {
        assert_eq!(wrap("abc de", 1), vec!["a", "b", "c", "d", "e"]);
        assert_eq!(wrap("漢字", 1), vec!["漢", "字"]);
        assert_eq!(wrap("ab", 0), vec!["a", "b"]);
    }

    #[test]
    fn no_line_is_wider_than_the_column() {
        for limit in 2..12 {
            for text in ["hello world foo", "漢字漢字漢字 abc", "aaaaaaaaaaaaaaaaaaaa", ""] {
                for line in wrap(text, limit) {
                    assert!(width(&line) <= limit, "{text:?} at {limit}: {line:?}");
                }
            }
        }
    }

    fn finding_record(severity: &str, category: &str, code: &str, message: &str, fix: Option<&str>) -> Record {
        serde_json::json!({
            "file": "paper.tex", "path": "paper.tex", "line": 1, "col": 1,
            "severity": severity, "category": category, "code": code, "name": code,
            "message": message, "fix": fix, "origin": "document",
        })
        .as_object()
        .unwrap()
        .clone()
    }

    #[test]
    fn lint_groups_by_category_and_never_truncates() {
        let long_message = "x".repeat(200);
        let records = vec![
            finding_record("error", "correctness", "some-code", &long_message, Some("fix it")),
            finding_record("warning", "correctness", "other-code", "short", None),
            finding_record("info", "style", "style-code", "a suggestion", None),
            finding_record("warning", "performance", "perf-code", "5 files read", Some("precompile")),
            finding_record("info", "precision", "analysis-imprecision", "widened", None),
        ];
        let out = lint(&records, Links(false), true);
        assert!(out.contains("correctness (2)"));
        assert!(out.contains("style (1)"));
        assert!(out.contains("performance (1)"));
        // Errors before warnings, categories in their order.
        let at = |code: &str| out.find(code).unwrap_or(usize::MAX);
        assert!(at("some-code") < at("other-code") && at("other-code") < at("style-code"));
        assert!(at("style-code") < at("perf-code"));
        assert!(out.contains("precision"));
        // wrapped, not cut: no ellipsis, and the tail of the long message
        // still shows up somewhere in the output.
        assert!(!out.contains('…'));
        assert!(out.contains(&long_message[long_message.len() - 10..]));
        assert!(
            anstream::adapter::strip_str(&out)
                .to_string()
                .contains("1 error, 1 warning, 1 suggestion, 1 performance note, 1 precision note")
        );
    }

    #[test]
    fn texlog_reads_as_a_latex_log() {
        let records = vec![
            finding_record("error", "correctness", "e", "bad", None),
            finding_record("info", "style", "s", "meh", None),
        ];
        assert_eq!(
            texlog(&records),
            "(./paper.tex\n! Package satex Error: e: bad.\nl.1 \n)\n(./paper.tex\nPackage satex Warning: s: meh on input line 1.\n)\n"
        );
    }

    #[test]
    fn text_for_a_terminal_keeps_only_satex_s_own_styles_and_links() {
        let ours = format!("{BOLD}x{BOLD:#} \x1b]8;;file:///a.tex\x1b\\a.tex\x1b]8;;\x1b\\\n\tz");
        assert_eq!(terminal_safe(&ours), ours);
        assert_eq!(terminal_safe("a\x1b]0;title\x07b\x1b[2Jc\rd"), "a\u{FFFD}]0;title\u{FFFD}b\u{FFFD}[2Jc\u{FFFD}d");
        // C1: U+009B alone is `ESC [`
        assert_eq!(terminal_safe("a\u{9b}2Jb\u{80}\u{9f}"), "a\u{FFFD}2Jb\u{FFFD}\u{FFFD}");
    }

    /// Text without its terminal styles.
    fn unstyled(text: &str) -> String {
        let mut out = String::new();
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            match c {
                '\x1b' => {
                    chars.by_ref().find(|c| c.is_ascii_alphabetic());
                }
                c => out.push(c),
            }
        }
        out
    }

    #[test]
    fn a_finding_shows_the_line_it_stands_on_with_its_place_marked() {
        let path = std::env::temp_dir().join(format!("satex-render-{}.tex", std::process::id()));
        std::fs::write(&path, "x\n\tsee \\foo here\n").unwrap();
        let mut record =
            finding_record("error", "correctness", "undefined-control-sequence", "never defined", Some("define it"));
        record.insert("path".into(), Json::from(path.display().to_string()));
        record.insert("line".into(), Json::from(2));
        record.insert("col".into(), Json::from(6));
        record.insert("name".into(), Json::from("\\foo"));
        let out = unstyled(&lint(&[record], Links(false), true));
        std::fs::remove_file(&path).unwrap();
        assert!(out.contains("      2 \u{2502}  see \\foo here\n        \u{2502}      ^^^^\n"), "{out}");
        assert!(out.contains("        = hint: define it"), "{out}");
    }

    fn record(value: Json) -> Record {
        value.as_object().expect("an object").clone()
    }

    fn visible(text: &str) -> String {
        anstream::adapter::strip_str(text).to_string()
    }

    /// A row exactly as wide as the terminal is printed whole: its place counts without its colors.
    #[test]
    fn a_row_that_fits_is_not_cut() {
        let name = "x".repeat(READABLE);
        let detail = "y".repeat(terminal_width() - name.len() - "@ 1:2".len() - 2 * GUTTER);
        let out = visible(&table(
            &[record(serde_json::json!({ "name": name, "detail": detail, "line": 1, "col": 2 }))],
            Links(false),
            &[],
        ));
        assert!(!out.contains('…'), "{} columns:\n{out}", terminal_width());
    }

    /// A cut cell of wide characters is padded to its column, so the places behind the rows line up.
    #[test]
    fn cut_wide_cells_stay_aligned() {
        let long = terminal_width();
        let rows = ["漢".repeat(long), "a".repeat(long), format!("a{}", "漢".repeat(long))]
            .map(|detail| record(serde_json::json!({ "name": "n", "detail": detail, "line": 1, "col": 2 })));
        let out = visible(&table(&rows, Links(false), &[]));
        let places: Vec<usize> = out.lines().skip(1).map(|l| width(&l[..l.find('@').expect("a place")])).collect();
        assert!(places.iter().all(|p| *p == places[0]), "{places:?}\n{out}");
    }

    /// Cutting a linked file name cuts what is shown, not the address it links to.
    #[test]
    fn a_cut_file_link_keeps_its_target() {
        let file = format!("{}.tex", "c".repeat(terminal_width()));
        let path = format!("/no/such/{file}");
        let row = record(serde_json::json!({ "name": "n".repeat(30), "file": file, "path": path }));
        let out = table(&[row], Links(true), &[]);
        assert!(out.contains(&format!("\x1b]8;;{}\x1b\\", file_url(&path))), "{out:?}");
        assert!(visible(&out).contains('…'), "{out:?}");
    }

    /// The source line under a finding fits the terminal, with its ellipses and with wide characters, and the
    /// carets stand under the mark wherever it is.
    #[test]
    fn a_source_line_fits_the_terminal_around_the_mark() {
        let long = terminal_width() * 3;
        for c in ["a", "漢"] {
            for at in [0, long / 2, long] {
                let line = format!("{}\\mark{}", c.repeat(at), c.repeat(long - at));
                let mut sources = Sources::default();
                sources.files.insert("p".into(), Some(vec![line.into_bytes()]));
                let found = record(serde_json::json!({ "path": "p", "line": 1, "col": at + 1 }));
                let mut out = String::new();
                snippet(&mut out, &mut sources, &found, ERROR).expect("a snippet");
                let out = visible(&out);
                let [source, under] = out.lines().collect::<Vec<_>>()[..] else { panic!("{out}") };
                assert!(width(source) <= terminal_width(), "{} of {}: {source}", width(source), terminal_width());
                let mark = source.find("\\mark").expect("the mark");
                assert_eq!(width(&source[..mark]), width(&under[..under.find('^').expect("carets")]), "{out}");
            }
        }
    }

    /// Every cut counts what the terminal shows: an emoji's selector makes it wide, an accent of its own adds nothing.
    #[test]
    fn cuts_count_marks_with_their_character() {
        let emoji = "\u{26a0}\u{fe0f}".repeat(10);
        assert_eq!(
            wrap(&emoji, 8),
            ["\u{26a0}\u{fe0f}".repeat(4), "\u{26a0}\u{fe0f}".repeat(4), "\u{26a0}\u{fe0f}".repeat(2)]
        );
        assert_eq!(crate::util::elide(&emoji, 8), format!("{}…", "\u{26a0}\u{fe0f}".repeat(3)));
        let path = "u\u{308}".repeat(30);
        assert_eq!(tail(&path, 10), format!("…{}", "u\u{308}".repeat(9)));
        assert_eq!(crate::util::elide(&path, 10), format!("{}…", "u\u{308}".repeat(9)));
    }
}
