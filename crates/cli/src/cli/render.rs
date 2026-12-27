//! Terminal output: aligned tables, color, and OSC 8 hyperlinks.

use crate::analysis::facts::Code;
use std::fmt::Write as _;
use std::path::Path;

use serde_json::Value as Json;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::analysis::machine::Step;
use crate::queries::query::Record;
pub use crate::queries::records::plain;
pub use crate::queries::records::{edits_by_file, field, file_url, num, rule_id, shown};
pub use crate::queries::verdict::{self, incomplete, shown_col};
use crate::util::style::{
    self, CACHED, ERROR, IMPRECISION, INFO, NAME, SECONDARY, STRONG, SUCCESS, Style, WARNING, paint,
};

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

/// A trace step's word tells its kind; color only marks a secondary or a doubtful one.
pub(crate) fn step_style(step: Step) -> Style {
    match step {
        Step::OpenFile | Step::CloseFile => SECONDARY,
        Step::Widen => IMPRECISION,
        Step::Undefined => ERROR,
        _ => Style::new(),
    }
}

fn column_style(column: &str) -> Style {
    match column {
        "name" | "callee" | "key" | "feature" | "subject" | "part_of" | "package" | "class" | "for" => NAME,
        "number" | "code" | "category" | "by" | "status" | "kind" | "tag" | "step" | "file" | "root" | "when"
        | "context" => SECONDARY,
        _ => Style::new(),
    }
}

pub(crate) fn hyperlink(text: &str, target: &str, links: Links) -> String {
    if !links.0 || target.is_empty() {
        return text.to_string();
    }
    style::link(target, text)
}

pub use crate::util::terminal_safe;

fn reference(record: &Record) -> &str {
    record.get("reference").and_then(Json::as_str).unwrap_or_default()
}

/// The link target of a record's place: its file as a `file://` URL. The line stays in the link text, as a `file:` URL cannot name one.
fn location(record: &Record) -> String {
    let Some(Json::String(path)) = record.get("path") else { return String::new() };
    file_url(path)
}

#[rustfmt::skip]
const COLUMNS: [&str; 64] = [
    "index", "warning", "covered", "rules", "id", "step", "severity", "category", "number", "code", "kind", "status",
    "tag", "name", "callee", "key", "char", "letter", "subject", "same_counter", "part_of", "for", "means", "when", "context", "defined", "redefined", "usage", "effective", "error", "installed", "newest", "note",
    "signature", "left_out", "roles", "types", "parameters", "arity", "takes", "uses", "count", "value", "default", "governs", "package",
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

/// The style of `text` in `column`.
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
        let _ = writeln!(out, "{NAME}{name}{NAME:#} {SECONDARY}{}{SECONDARY:#}", position(record));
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
                        let _ = writeln!(out, "  {SECONDARY}{head:label$}{SECONDARY:#}  {part}");
                    }
                    let error = error.as_deref().and_then(|e| e.lines().next()).unwrap_or("no error");
                    let style = if error == "no error" { SECONDARY } else { column_style("error") };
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
                        // a detail view has no filter to name a field to: words, not `may_expand`
                        let head = column.replace('_', " ");
                        let _ = writeln!(out, "  {SECONDARY}{head:label$}{SECONDARY:#}  {style}{shown}{style:#}");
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
const DROP_FIRST: [&str; 11] =
    ["subject", "part_of", "arity", "takes", "package", "class", "by", "redefined", "context", "uses", "reference"];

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

/// The rows a terminal shows of a long answer: a few screens.
pub fn first_screens(mut records: Vec<Record>, hint: Option<String>) -> super::Output {
    let rows = terminal_size::terminal_size().map_or(40, |(_, terminal_size::Height(h))| usize::from(h).max(24));
    let more = records.len().saturating_sub(rows * 3);
    // a few rows over are shown: the line saying they were left out would be as long
    if more <= rows / 2 {
        return match hint {
            Some(hint) => super::Output::Partial(records, hint),
            None => super::Output::Records(records),
        };
    }
    records.truncate(rows * 3);
    let left = format!("{more} more rows, `--all` shows them, `--filter` narrows them");
    super::Output::Partial(records, hint.map_or(left.clone(), |hint| format!("{left}. {hint}")))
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
        let _ = write!(out, "{STRONG}{shown}{STRONG:#}{:pad$}  ", "");
    }
    out.push('\n');
    for (row, record) in rows.iter().zip(records) {
        for ((text, styled), slot) in row.iter().zip(&widths) {
            let cut = cell_cut(text, *slot);
            // the last place it stands: a link names it in its address first
            let (before, after) = styled.rsplit_once(text.as_str()).unwrap_or_default();
            let pad = slot - width(&cut);
            let _ = write!(out, "{before}{cut}{after}{:pad$}  ", "");
        }
        match position(record) {
            place if place.is_empty() => out.truncate(out.trim_end_matches(' ').len()),
            place => _ = write!(out, "{SECONDARY}{place}{SECONDARY:#}"),
        }
        out.push('\n');
    }
    out
}

/// `text` within `limit` columns: a path loses its middle, so that the file it names stays, other text its end.
fn cell_cut(text: &str, limit: usize) -> String {
    if width(text) <= limit || !text.contains('/') || text.contains(' ') || limit < MIN_COLUMN {
        return crate::util::elide(text, limit);
    }
    let head = crate::util::split_at_width(text, limit / 3).0;
    let mut tail = text;
    while width(tail) + width(head) + 1 > limit {
        let mut chars = tail.chars();
        chars.next();
        tail = chars.as_str();
    }
    format!("{head}…{tail}")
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
        "{pad}{SECONDARY}{number} \u{2502}{SECONDARY:#} {SECONDARY}{before}{SECONDARY:#}{style}{mark}{style:#}{SECONDARY}{after}{SECONDARY:#}"
    );
    let under = width(&before);
    let carets = "^".repeat(width(mark).max(1));
    let _ = writeln!(out, "{pad}{:gutter$} {SECONDARY}\u{2502}{SECONDARY:#} {:under$}{style}{carets}{style:#}", "", "");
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
    let _ = writeln!(out, "    {SECONDARY}{shown_place}{SECONDARY:#}  {}", lines.next().unwrap_or_default());
    for line in lines {
        let _ = writeln!(out, "{:indent$}{line}", "");
    }
    let style = severity_style(&field(record, "severity"));
    for place in record.get("related").and_then(Json::as_array).into_iter().flatten() {
        let note = place.get("note").and_then(Json::as_str).unwrap_or("see");
        let at = format!("{}:{}:{}", plain(&place["file"]), place["line"], place["col"]);
        let _ = writeln!(out, "{:indent$}{SECONDARY}{note}: {at}{SECONDARY:#}", "");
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
        let _ = writeln!(out, "{:bar$}{SECONDARY}{head}{line}{SECONDARY:#}", "");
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
            "\n  {style}{symbol}{style:#} {STRONG}{}{STRONG:#} {SECONDARY}({}){SECONDARY:#}",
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
        // the severity JSON calls `info` has no plural
        .map(|(n, word, style)| match *word {
            "info" => format!("{style}{n} {word}{style:#}"),
            _ => format!("{style}{}{style:#}", plural(*n, word)),
        })
        .collect();
    parts.join(&label(", "))
}

/// The rows that stand for `records` while the run goes on, on a terminal: the [`EARLY_SHOWN`] worst, and all of
/// them while the listing is open. `waiting` are those the pass `pass` may still change.
pub fn early_head(records: &[Record], waiting: &[Record], pass: u32) -> crate::util::progress::Headline {
    let short = early_line(records, waiting.len(), EARLY_SHOWN, "list");
    let mut full = early_line(records, waiting.len(), usize::MAX, "close");
    if !waiting.is_empty() {
        // the same rows, under their own heading
        let rows = early_line(waiting, 0, usize::MAX, "close");
        let rows = rows.split_once('\n').map_or("", |r| r.1);
        let _ = write!(full, "\n  {}\n{rows}", label(&format!("waiting for pass {pass}:")));
    }
    crate::util::progress::Headline { short, full }
}

/// `  3 early findings: 1 error, 2 warnings · press l to list` and the `most` worst, one line each. With `waiting`
/// ones the counts make room for theirs: the line fits 60 columns.
fn early_line(records: &[Record], waiting: usize, most: usize, key: &str) -> String {
    let count = |level: &str| records.iter().filter(|r| r.get("severity").map(plain).as_deref() == Some(level)).count();
    let counts = tally(&[(count("error"), "error", ERROR), (count("warning"), "warning", WARNING)]);
    let counts = if counts.is_empty() { String::new() } else { format!(": {counts}") };
    let found = match (records.len(), waiting) {
        (n, 0) => format!("{}{counts}", plural(n, "early finding")),
        (0, m) => format!("{}, not final yet", plural(m, "early finding")),
        (n, m) => format!("{}, {m} may change", plural(n, "early finding")),
    };
    let mut out = format!("  {found}{}", label(&format!(" · press {STRONG}l{STRONG:#}{SECONDARY} to {key}")));
    let rank = |r: &&Record| ["error", "warning"].iter().position(|s| *s == field(r, "severity")).unwrap_or(2);
    let mut worst: Vec<&Record> = records.iter().collect();
    worst.sort_by_key(rank);
    for r in worst.into_iter().take(most) {
        let style = [ERROR, WARNING, STRONG][rank(&r)];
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
            _ if record.get("code").map(plain).as_deref() == Some(Code::PreambleUnknown.as_str()) => {}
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
        (suggestions, "info", INFO),
        (performance.len(), "performance note", Style::new()),
        (if on_terminal() { 0 } else { precision.len() }, "precision note", IMPRECISION),
    ]);
    let tty = on_terminal();
    let margin = if tty { "  " } else { "" };
    let _ = match counts.is_empty() {
        true => write!(out, "{margin}{SUCCESS}no findings{SUCCESS:#}"),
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
        counted(Code::ShellEscape.as_str(), &|n| format!("asks to run {}", plural(n, "program"))),
        counted(Code::ForeignRead.as_str(), &|n| format!("reads {} outside the project", plural(n, "file"))),
        counted(Code::RunnableWrite.as_str(), &|n| {
            format!("writes {} outside the project or run as code", plural(n, "file"))
        }),
        counted(Code::BuildRunsCode.as_str(), &|n| format!("brings {} with code", plural(n, "build file"))),
        counted(Code::UnreadLua.as_str(), &|n| format!("has {} satex cannot judge", plural(n, "Lua call"))),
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
    let (weight, verdict) = verdict::coverage(analysis, unchecked(records), on_terminal());
    let style = match weight {
        verdict::Weight::Good => SUCCESS,
        verdict::Weight::Warning => WARNING,
        verdict::Weight::Imprecision => IMPRECISION,
    };
    match on_terminal() {
        true => format!("{}{style}{verdict}{style:#}\n", label(" · ")),
        false => format!("{style}{verdict}{style:#}\n"),
    }
}

/// The parts of the document the rules left unchecked: their `unread-document` gaps, not a hidden note.
pub fn unchecked(records: &[Record]) -> usize {
    let gap = |r: &&Record| r.get("code").and_then(|v| v.as_str()) == Some(Code::UnreadDocument.as_str());
    records.iter().filter(gap).filter(|r| !crate::linter::suppressed(r)).count()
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
    if cached { format!("{CACHED}{hit}{CACHED:#}{SECONDARY}") } else { miss.to_string() }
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
    repository_path(path).map_or_else(|| file_url(path), |p| relative_uri(&p))
}

/// RFC 3986 § 4.2: a `:` in the first segment of a relative reference would end a scheme.
fn relative_uri(path: &str) -> String {
    let p = percent_encoding::utf8_percent_encode(path, crate::util::url::URL_PATH).to_string();
    let (first, rest) = p.split_at(p.find('/').unwrap_or(p.len()));
    format!("{}{rest}", first.replace(':', "%3A"))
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
        let (line, column) = (num(record, "line", 1).max(1), num(record, "col", 1).max(1));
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
            let mut location = serde_json::json!({ "artifactLocation": { "uri": artifact_uri(&path) } });
            // § 3.30.5: lines count from 1, a finding without a place has no region
            if line > 0 {
                location["region"] = serde_json::json!({ "startLine": line, "startColumn": column.max(1) });
            }
            let mut result = serde_json::json!({
                "ruleId": rule_id(&field(record, "code")),
                "level": level(record, "note"),
                "message": { "text": field(record, "message") },
                "locations": [{ "physicalLocation": location }],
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
                    let uri = artifact_uri(&plain(r.get("path").unwrap_or(&Json::Null)));
                    let mut location = serde_json::json!({ "artifactLocation": { "uri": uri } });
                    if line > 0 {
                        let column = r["col"].as_u64().unwrap_or(1).max(1);
                        location["region"] = serde_json::json!({ "startLine": line, "startColumn": column });
                    }
                    serde_json::json!({ "physicalLocation": location, "message": { "text": text } })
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
    format!("{STRONG}{text}{STRONG:#}")
}

/// A line under a table naming what it leaves out.
pub fn footer(text: &str) -> String {
    label(&format!("  {text}"))
}

pub fn label(text: &str) -> String {
    format!("{SECONDARY}{text}{SECONDARY:#}")
}

pub fn subject(text: &str) -> String {
    format!("{NAME}{text}{NAME:#}")
}

pub fn good(text: &str) -> String {
    format!("{SUCCESS}{text}{SUCCESS:#}")
}

/// Colors one `--stats`/`-v` status line (cache, stats, hotspot, limit),
/// keeping its text. `anstream` drops the codes where color is off.
pub fn status(line: &str) -> String {
    let (lead, body) = line.split_at(line.len() - line.trim_start().len());
    let colored = if let Some(rest) = body.strip_prefix("satex: ") {
        format!("satex: {}", status(rest))
    } else if let Some(rest) = body.strip_prefix("hot ") {
        let (name, rows) = rest.split_once(' ').unwrap_or((rest, ""));
        let rows = rows.split("  ").map(|r| match r.split_once(' ') {
            Some((n, at)) => format!("{} {}", paint(STRONG, n), paint(NAME, at)),
            None => r.to_string(),
        });
        format!("hot {} {}", paint(STRONG, name), rows.collect::<Vec<_>>().join("  "))
    } else if let Some(rest) = body.strip_prefix("limits.") {
        let Some((key, rest)) = rest.split_once(" = ") else { return line.to_string() };
        let (value, rest) = rest.split_once(" was reached ").unwrap_or((rest, ""));
        let (count, rest) = rest.split_once(" (").unwrap_or((rest, ""));
        let (at, advice) = rest.split_once("). ").unwrap_or((rest, ""));
        format!(
            "limits.{} = {} was reached {} ({}). {}",
            paint(WARNING, key),
            paint(STRONG, value),
            paint(STRONG, count),
            paint(NAME, at),
            paint(SECONDARY, advice)
        )
    } else if body.starts_with("cache ") {
        match body.split_once("rebuilt (") {
            Some((head, why)) => format!("{head}{} {}", paint(STRONG, "rebuilt"), paint(SECONDARY, &format!("({why}"))),
            None => match body.rsplit_once("reused") {
                Some((head, tail)) => format!("{head}{}{tail}", paint(SUCCESS, "reused")),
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
        let all = std::iter::once(paint(STRONG, first)).chain(rest);
        all.collect::<Vec<_>>().join("  |  ")
    } else {
        body.to_string()
    };
    format!("{lead}{colored}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queries::published::fix_all;

    /// Bug pinned: at 60 columns the headline of a run going on was cut inside a word.
    #[test]
    fn the_early_headline_fits_60_columns() {
        let finding = |severity: &str| {
            let record = serde_json::json!({ "code": "S001", "severity": severity, "message": "m" });
            record.as_object().cloned().unwrap().into_iter().collect::<Record>()
        };
        let some: Vec<Record> = (0..100).map(|i| finding(if i < 2 { "warning" } else { "info" })).collect();
        for (records, waiting) in [(&some[..], &[][..]), (&[], &some), (&some, &some)] {
            let head = early_head(records, waiting, 2).short;
            let first = anstream::adapter::strip_str(head.lines().next().unwrap()).to_string();
            assert!(first.chars().count() < 60 && !first.contains("at most"), "{first}");
        }
    }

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

    /// SARIF counts lines from 1, and a `:` before the first `/` would read as a scheme.
    #[test]
    fn sarif_has_no_line_0_and_no_colon_scheme() {
        let v = serde_json::json!({ "path": "s:ub/a.tex", "line": 0, "col": 0, "code": "C079", "message": "m" });
        let text = sarif(&[v.as_object().unwrap().clone()], "0");
        assert!(!text.contains("startLine"), "{text}");
        assert_eq!(relative_uri("s:ub/a:b.tex"), "s%3Aub/a:b.tex");
    }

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
                .contains("1 error, 1 warning, 1 info, 1 performance note, 1 precision note")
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
        let ours = format!("{STRONG}x{STRONG:#} \x1b]8;;file:///a.tex\x1b\\a.tex\x1b]8;;\x1b\\\n\tz");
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
        let dir = crate::util::TestDir::new("render");
        let path = dir.join("doc.tex");
        std::fs::write(&path, "x\n\tsee \\foo here\n").unwrap();
        let mut record =
            finding_record("error", "correctness", "undefined-control-sequence", "never defined", Some("define it"));
        record.insert("path".into(), Json::from(path.display().to_string()));
        record.insert("line".into(), Json::from(2));
        record.insert("col".into(), Json::from(6));
        record.insert("name".into(), Json::from("\\foo"));
        let out = unstyled(&lint(&[record], Links(false), true));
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

    #[test]
    fn a_cut_path_keeps_its_file() {
        let cut = cell_cut("/usr/local/texlive/2026/texmf-dist/tex/latex/base/article.cls", 30);
        assert!(width(&cut) <= 30 && cut.starts_with("/usr") && cut.ends_with("article.cls"), "{cut}");
        assert_eq!(
            cell_cut("a long sentence with no path", 10),
            crate::util::elide("a long sentence with no path", 10)
        );
    }

    #[test]
    fn a_long_answer_is_cut_and_says_so() {
        let rows = vec![Record::new(); 100_000];
        let crate::cli::Output::Partial(shown, said) = first_screens(rows, None) else { panic!("not cut") };
        assert!(shown.len() < 100_000 && said.contains("`--all` shows them"), "{said}");
        let crate::cli::Output::Records(all) = first_screens(vec![Record::new(); 3], None) else { panic!("cut") };
        assert_eq!(all.len(), 3);
    }
}
