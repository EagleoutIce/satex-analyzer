//! `satex query outline`: the document as its lists show it, in reading order. Headings, captions and the
//! lines `\addcontentsline` and `\addtocontents` add come from what the run wrote to the list files, and
//! headings no list has (`\section*`) from the typeset text. Numbers, pages and labels are those of the `.aux`
//! files.

use std::collections::{HashMap, HashSet};

use serde_json::{Value as Json, json};

use super::query::{ReadingOrder, Record, place, typeset_each};
use crate::analysis::facts::Occurrence;
use crate::analysis::machine::Analysis;
use crate::engine::builtins::OccKind;
use crate::engine::tex::Span;

/// A `\contentsline` of the `.aux` files: its level, title, number and page.
struct Line {
    level: String,
    /// The title as words, and its letters.
    title: String,
    key: String,
    number: Option<String>,
    page: Option<String>,
}

/// What the `.aux` files hold, each `\@input` one where the main one reads it, as the next run does.
#[derive(Default)]
struct Aux {
    lines: Vec<Line>,
    /// Each label's number as its `\newlabel` wrote it.
    labels: HashMap<String, String>,
}

impl Aux {
    fn of(analysis: &Analysis) -> Aux {
        let file = |name: &str| {
            analysis.written.iter().find(|(n, _)| n.trim_start_matches("./") == name).and_then(|(_, t)| t.as_deref())
        };
        let main = analysis.main_path().with_extension("aux");
        let main = main.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        // The main one first: another job name leaves only `\@input` to tell.
        let start = file(main).or_else(|| {
            let mut all =
                analysis.written.iter().filter(|(n, _)| n.ends_with(".aux")).filter_map(|(_, t)| t.as_deref());
            all.next().filter(|_| all.next().is_none())
        });
        let mut aux = Aux::default();
        aux.read(start.unwrap_or_default(), &file, &mut HashSet::new());
        aux
    }

    fn read<'a>(&mut self, text: &'a str, file: &impl Fn(&str) -> Option<&'a str>, seen: &mut HashSet<&'a str>) {
        for line in text.lines() {
            if let Some(rest) = line.trim_start().strip_prefix("\\@input") {
                if let Some(&name) = groups(rest).first()
                    && seen.insert(name)
                {
                    self.read(file(name).unwrap_or_default(), file, seen);
                }
            } else if let Some(rest) = line.trim_start().strip_prefix("\\newlabel") {
                if let [key, value, ..] = groups(rest).as_slice()
                    && let Some(number) = groups(value).first().and_then(|n| sure(n))
                {
                    self.labels.insert(key.trim().to_string(), number);
                }
            } else if let Some(at) = line.find("\\contentsline")
                && let [level, title, more @ ..] = groups(&line[at + "\\contentsline".len()..]).as_slice()
            {
                let title = title.trim_start();
                let numbered = title.strip_prefix("\\numberline").map(str::trim_start);
                let number = numbered.and_then(|t| groups(t).first().copied());
                // the title goes on after the number's group
                let title = numbered.zip(number).map_or(title, |(t, n)| &t[n.len() + 2..]);
                self.lines.push(Line {
                    level: level.trim().to_string(),
                    title: clean(title).replace(crate::engine::tex::reserved, "?"),
                    key: letters(title),
                    number: number.and_then(sure),
                    page: more.first().copied().and_then(sure),
                });
            }
        }
    }

    /// The line of each of `entries` (level, letters of the title). The run wrote both in one order, so where a level
    /// has as many of each they pair up. Else (a heading on one of several paths) the next of that title.
    fn of_entries<'a>(&self, entries: impl Iterator<Item = (&'a str, String)>) -> Vec<Option<&Line>> {
        let entries: Vec<_> = entries.collect();
        let mut taken: HashMap<&str, usize> = HashMap::new();
        entries
            .iter()
            .map(|(level, key)| {
                let lines: Vec<&Line> = self.lines.iter().filter(|l| l.level == *level).collect();
                let next = taken.entry(level).or_default();
                let paired = lines.len() == entries.iter().filter(|e| e.0 == *level).count();
                let i = (*next..lines.len()).find(|&i| paired || lines[i].key.ends_with(key.as_str()))?;
                *next = i + 1;
                Some(lines[i])
            })
            .collect()
    }
}

/// A number as the run wrote it, unless a part of it is unknown.
fn sure(text: &str) -> Option<String> {
    let text = clean(text);
    (!text.is_empty() && !text.contains(crate::engine::tex::reserved)).then_some(text)
}

/// The letters and digits of a title, by which two spellings of it are compared.
fn letters(text: &str) -> String {
    clean(text).chars().filter(|c| c.is_alphanumeric()).collect()
}

/// One record per heading, caption and added line, in reading order.
pub fn outline(analysis: &Analysis) -> Vec<Record> {
    let aux = Aux::of(analysis);
    let mut order = ReadingOrder::of(analysis);
    let mut rows: Vec<(Vec<(u32, u32)>, Record)> = Vec::new();
    // each entry's title, as `rows` has them
    let mut listed: Vec<String> = Vec::new();
    let entries: Vec<_> = (analysis.facts.occurrences.iter())
        .filter(|o| matches!(o.kind, OccKind::Section | OccKind::Contents))
        .collect();
    let lines = aux.of_entries(entries.iter().map(|o| (o.detail.as_deref().unwrap_or_default(), letters(&o.key))));
    for (o, line) in entries.into_iter().zip(lines).filter(|(o, _)| analysis.project_file(o.span.file)) {
        let level = o.detail.as_deref().unwrap_or_default();
        let mut row = place(analysis, o.span);
        let title = line.map_or(o.key.as_str(), |l| l.title.as_str());
        if let Some(list) = level.strip_prefix('.') {
            row.insert("kind".into(), json!("added"));
            row.insert("list".into(), json!(list));
        } else {
            // beamer's lines start with a number, not the level: there it is the command called
            let named = level.starts_with(char::is_alphabetic);
            let call = o.call.map(|(name, _)| analysis.interner.name(name)).filter(|_| !named);
            row.insert("kind".into(), json!(call.unwrap_or(level)));
            row.insert("number".into(), json!(line.and_then(|l| l.number.as_deref())));
            row.insert("page".into(), json!(line.and_then(|l| l.page.as_deref())));
        }
        row.insert("title".into(), json!(title));
        listed.push(letters(title));
        rows.push((order.of_span(o.span), row));
    }
    // The headings the pages show, by place: `Chapter 1` and the title below it stand at one.
    let mut shown: Vec<(String, u32, u32, Vec<String>)> = Vec::new();
    // Where the first page filled, or may have: pages break only where forced, so a later number is the least there is.
    let mut filled = analysis.facts.text.open_pages.contains(&0).then(Vec::new);
    typeset_each(analysis, &mut |r| {
        let n = |k: &str| r.get(k).and_then(Json::as_u64).unwrap_or(1) as u32;
        let path = r.get("path").and_then(Json::as_str).unwrap_or_default();
        if filled.is_none() && r.contains_key("filled") {
            let file = (0..analysis.files.len()).map(|f| f as _).find(|&f| analysis.file_name(f) == path);
            filled = file.map(|f| order.of_span(Span::new(f, n("line"), n("col"))));
        }
        let title = r.get("detail").and_then(Json::as_str).unwrap_or_default();
        let ours = r.get("origin").is_none_or(|o| o == "document");
        if !r.contains_key("kept") || !ours || letters(title).is_empty() {
            return;
        }
        match shown.last_mut().filter(|s| (s.0.as_str(), s.1, s.2) == (path, n("line"), n("col"))) {
            Some(same) => same.3.push(title.to_string()),
            None => shown.push((path.to_string(), n("line"), n("col"), vec![title.to_string()])),
        }
    });
    for (_, row) in rows.iter_mut().filter(|(place, _)| filled.as_ref().is_some_and(|at| at < place)) {
        if let Some(page) = row.get("page").and_then(Json::as_str) {
            let least = json!(format!("{page}+"));
            row.insert("page".into(), least);
        }
    }
    let ends: Vec<_> = rows.iter().map(|(place, _)| place.clone()).collect();
    for (path, line, col, titles) in shown {
        let Some(file) = (0..analysis.files.len()).map(|f| f as _).find(|&f| analysis.file_name(f) == path) else {
            continue;
        };
        let at = Span::new(file, line, col);
        let place_of = order.of_span(at);
        // the entry this heading would be of: the last to start before it
        let entry = (0..ends.len()).filter(|&i| ends[i] <= place_of && !listed[i].is_empty()).max_by_key(|&i| &ends[i]);
        if entry.is_some_and(|i| titles.iter().any(|t| letters(t).ends_with(&listed[i]))) {
            continue;
        }
        let mut row = place(analysis, at);
        row.insert("kind".into(), json!("unlisted"));
        row.insert("title".into(), json!(titles.last()));
        rows.push((place_of, row));
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    // a label names the entry before it that has its number
    let mut named: Vec<(usize, &str)> = Vec::new();
    let ours = |o: &&Occurrence| o.kind == OccKind::Label && analysis.project_file(o.span.file);
    for l in analysis.facts.occurrences.iter().filter(ours) {
        let (at, number) = (order.of_span(l.span), aux.labels.get(&l.key));
        let before = rows.partition_point(|(place, _)| *place <= at);
        let numbered = |(_, r): &(_, Record)| r.get("number").and_then(Json::as_str) == number.map(String::as_str);
        if let Some(i) = number.and_then(|_| rows[..before].iter().rposition(numbered)) {
            named.push((i, &l.key));
        }
    }
    for (i, key) in named {
        rows[i].1.entry("label").or_insert_with(|| json!(key));
    }
    rows.into_iter().map(|(_, row)| row).collect()
}

/// The braced groups `text` starts with, spaces between them skipped.
pub fn groups(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text.trim_start();
    while rest.starts_with('{') {
        let mut depth = 0;
        let Some(end) = rest.char_indices().find_map(|(i, c)| {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(i)
        }) else {
            break;
        };
        out.push(&rest[1..end]);
        rest = rest[end + 1..].trim_start();
    }
    out
}

/// TeX text as words: no control words (`\ignorespaces`), braces or ties.
pub fn clean(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                // a control word is dropped, a control symbol keeps its character (`\&`)
                if chars.peek().is_some_and(|c| c.is_ascii_alphabetic() || *c == '@') {
                    while chars.peek().is_some_and(|c| c.is_ascii_alphabetic() || *c == '@') {
                        chars.next();
                    }
                } else if let Some(c) = chars.next() {
                    out.push(c);
                }
            }
            '{' | '}' => {}
            '~' => out.push(' '),
            c => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `\newlabel`'s value is groups in a group; a caption's entry has its number as `\numberline`'s argument.
    #[test]
    fn groups_and_clean_text() {
        assert_eq!(groups("{sec:a}{{1.2}{3}{Intro}{section.1.2}{}}"), ["sec:a", "{1.2}{3}{Intro}{section.1.2}{}"]);
        assert_eq!(clean("\\ignorespaces A {network}~graph \\& more"), "A network graph & more");
    }
}
