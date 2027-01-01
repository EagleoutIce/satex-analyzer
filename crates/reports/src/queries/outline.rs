//! `satex query outline`: the document as its lists show it, in reading order. Headings, captions and the
//! lines `\addcontentsline` and `\addtocontents` add come from what the run wrote to the list files, and
//! headings no list has (`\section*`) from the typeset text. Numbers, pages and labels are those of the `.aux`
//! files.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde_json::{Value as Json, json};

use super::query::{ReadingOrder, Record, place, typeset_each};
use crate::analysis::facts::Occurrence;
use crate::analysis::machine::Analysis;
use crate::engine::builtins::OccKind;
use crate::engine::tex::Span;

struct Line {
    level: String,
    title: String,
    key: String,
    number: Option<String>,
    page: Option<String>,
    /// The page may be a later one.
    later: Option<u32>,
}

impl Line {
    /// `3`, or `3+` where satex does not place the page's end: the page is 3 or a later one.
    fn shown_page(&self) -> Option<String> {
        let page = self.page.as_ref()?;
        match self.later {
            None => Some(page.clone()),
            Some(0) => Some(format!("{page}+")),
            // That many pages before it may not come.
            Some(n) => Some(format!("{}+", page.parse::<u32>().ok()?.saturating_sub(n).max(1))),
        }
    }
}

/// The lines typeset at one place, where one of them is a heading.
struct Shown {
    path: String,
    line: u32,
    col: u32,
    heading: String,
    lines: Vec<String>,
}

#[derive(Default)]
struct Aux {
    lines: Vec<Line>,
    labels: HashMap<String, String>,
}

impl Aux {
    fn of(analysis: &Analysis) -> Aux {
        let file = |name: &str| {
            analysis.written.iter().find(|(n, _)| n.trim_start_matches("./") == name).and_then(|(_, t)| t.as_deref())
        };
        let main = analysis.main_path().with_extension("aux");
        let main = main.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let start = file(main).or_else(|| {
            let mut all =
                analysis.written.iter().filter(|(n, _)| n.ends_with(".aux")).filter_map(|(_, t)| t.as_deref());
            all.next().filter(|_| all.next().is_none())
        });
        let mut aux = Aux::default();
        aux.read(start.unwrap_or_default(), &file, &analysis.facts.later_lines, &mut HashSet::new());
        aux
    }

    fn read<'a>(
        &mut self,
        text: &'a str,
        file: &impl Fn(&str) -> Option<&'a str>,
        later: &BTreeSet<(String, u32)>,
        seen: &mut HashSet<&'a str>,
    ) {
        for line in text.lines() {
            if let Some(rest) = line.trim_start().strip_prefix("\\@input") {
                if let Some(&name) = groups(rest).first()
                    && seen.insert(name)
                {
                    self.read(file(name).unwrap_or_default(), file, later, seen);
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
                let title = numbered.zip(number).map_or(title, |(t, n)| &t[n.len() + 2..]);
                self.lines.push(Line {
                    level: level.trim().to_string(),
                    title: clean(title).replace(crate::engine::tex::reserved, "?"),
                    key: letters(title),
                    number: number.and_then(sure),
                    page: more.first().copied().and_then(sure),
                    later: later.iter().filter(|l| l.0 == line.trim()).map(|l| l.1).max(),
                });
            }
        }
    }

    /// A float is written when its page is, so the lines of a level need not stand in the entries' order.
    fn of_entries<'a>(&self, entries: impl Iterator<Item = (&'a str, String)>) -> Vec<Option<&Line>> {
        let entries: Vec<_> = entries.collect();
        let mut left: HashMap<&str, Vec<&Line>> = HashMap::new();
        self.lines.iter().for_each(|l| left.entry(&l.level).or_default().push(l));
        let mut open: HashMap<&str, usize> = HashMap::new();
        entries.iter().for_each(|e| *open.entry(e.0).or_default() += 1);
        let paired = |level: &str| self.lines.iter().filter(|l| l.level == level).count() == open[level];
        let mut out = vec![None; entries.len()];
        let ways: [fn(&str, &str) -> bool; 3] = [|l, e| l == e, |l, e| !e.is_empty() && l.ends_with(e), |_, _| true];
        for (way, fits) in ways.iter().enumerate() {
            for (found, (level, key)) in out.iter_mut().zip(&entries).filter(|(f, _)| f.is_none()) {
                let Some(lines) = left.get_mut(level).filter(|_| way < 2 || paired(level)) else { continue };
                *found = lines.iter().position(|l| fits(&l.key, key)).map(|i| lines.remove(i));
            }
        }
        out
    }
}

fn sure(text: &str) -> Option<String> {
    let text = clean(text);
    (!text.is_empty() && !text.contains(crate::engine::tex::reserved)).then_some(text)
}

fn letters(text: &str) -> String {
    clean(text).chars().filter(|c| c.is_alphanumeric()).collect()
}

pub fn outline(analysis: &Analysis) -> Vec<Record> {
    let aux = Aux::of(analysis);
    let mut order = ReadingOrder::of(analysis);
    let mut rows: Vec<(Vec<(u32, u32)>, Record)> = Vec::new();
    let mut listed: Vec<String> = Vec::new();
    let entries: Vec<_> = (analysis.facts.occurrences.iter())
        .filter(|o| matches!(o.kind, OccKind::Section | OccKind::Contents))
        .collect();
    let lines = aux.of_entries(entries.iter().map(|o| (o.detail.as_deref().unwrap_or_default(), letters(&o.key))));
    for (o, line) in entries.into_iter().zip(lines).filter(|(o, _)| analysis.project_file(o.span.file)) {
        let level = o.detail.as_deref().unwrap_or_default();
        let mut row = place(analysis, o.span);
        let number = line.and_then(|l| l.number.as_deref()).or(o.number.as_deref().filter(|n| sure(n).is_some()));
        let title = line.filter(|l| l.number.is_some() || o.number.is_none()).map_or(&*o.key, |l| &*l.title);
        if let Some(list) = level.strip_prefix('.') {
            row.insert("kind".into(), json!("added"));
            row.insert("list".into(), json!(list));
        } else {
            let named = level.starts_with(char::is_alphabetic);
            let call = o.call.map(|(name, _)| analysis.interner.name(name)).filter(|_| !named);
            row.insert("kind".into(), json!(call.unwrap_or(level)));
            row.insert("number".into(), json!(number));
            row.insert("page".into(), json!(line.and_then(Line::shown_page)));
        }
        row.insert("title".into(), json!(title));
        if !o.certain {
            row.insert("certain".into(), json!(false));
        }
        listed.push(letters(title));
        rows.push((order.of_span(o.span), row));
    }
    let mut shown: Vec<Shown> = Vec::new();
    typeset_each(analysis, &mut |r| {
        let n = |k: &str| r.get(k).and_then(Json::as_u64).unwrap_or(1) as u32;
        let path = r.get("path").and_then(Json::as_str).unwrap_or_default();
        let title = r.get("detail").and_then(Json::as_str).unwrap_or_default();
        let ours = r.get("origin").is_none_or(|o| o == "document");
        if !ours || letters(title).is_empty() {
            return;
        }
        let (kept, title) = (r.contains_key("kept"), title.to_string());
        match shown.last_mut().filter(|s| (s.path.as_str(), s.line, s.col) == (path, n("line"), n("col"))) {
            Some(same) => {
                if kept {
                    same.heading.clone_from(&title);
                }
                same.lines.push(title);
            }
            None if kept => {
                let (line, col, lines) = (n("line"), n("col"), vec![title.clone()]);
                shown.push(Shown { path: path.to_string(), line, col, heading: title, lines });
            }
            None => {}
        }
    });
    let ends: Vec<_> = rows.iter().map(|(place, _)| place.clone()).collect();
    for Shown { path, line, col, heading, lines } in shown {
        let Some(file) = (0..analysis.files.len()).map(|f| f as _).find(|&f| analysis.file_name(f) == path) else {
            continue;
        };
        let at = Span::new(file, line, col);
        let place_of = order.of_span(at);
        let entry = (0..ends.len()).filter(|&i| ends[i] <= place_of && !listed[i].is_empty()).max_by_key(|&i| &ends[i]);
        if entry.is_some_and(|i| lines.iter().any(|t| letters(t).ends_with(&listed[i]))) {
            continue;
        }
        let mut row = place(analysis, at);
        row.insert("kind".into(), json!("unlisted"));
        row.insert("title".into(), json!(heading));
        rows.push((place_of, row));
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0));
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

pub fn clean(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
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

    #[test]
    fn groups_and_clean_text() {
        assert_eq!(groups("{sec:a}{{1.2}{3}{Intro}{section.1.2}{}}"), ["sec:a", "{1.2}{3}{Intro}{section.1.2}{}"]);
        assert_eq!(clean("\\ignorespaces A {network}~graph \\& more"), "A network graph & more");
    }
}
