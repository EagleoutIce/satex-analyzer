//! The `.ind` makeindex makes of an `.idx`, by the rules of its scanid.c, sortid.c, genind.c and scanst.c.
//! Lines are not broken at `line_max`: TeX reads the break as the space that is there anyway.

use std::cmp::Ordering;
use std::collections::HashMap;

use crate::engine::tex::{UNKNOWN_ANY, reserved};

/// What a style file can set, with makeindex's own values (scanst.h).
const DEFAULTS: [(&str, &str); 44] = [
    ("keyword", "\\indexentry"),
    ("arg_open", "{"),
    ("arg_close", "}"),
    ("range_open", "("),
    ("range_close", ")"),
    ("level", "!"),
    ("actual", "@"),
    ("encap", "|"),
    ("quote", "\""),
    ("escape", "\\"),
    ("page_compositor", "-"),
    ("page_precedence", "rnaRA"),
    ("preamble", "\\begin{theindex}\n"),
    ("postamble", "\n\n\\end{theindex}\n"),
    ("group_skip", "\n\n  \\indexspace\n"),
    ("headings_flag", "0"),
    ("heading_prefix", ""),
    ("heading_suffix", ""),
    ("symhead_positive", "Symbols"),
    ("symhead_negative", "symbols"),
    ("numhead_positive", "Numbers"),
    ("numhead_negative", "numbers"),
    ("item_0", "\n  \\item "),
    ("item_1", "\n    \\subitem "),
    ("item_2", "\n      \\subsubitem "),
    ("item_01", "\n    \\subitem "),
    ("item_12", "\n      \\subsubitem "),
    ("item_x1", "\n    \\subitem "),
    ("item_x2", "\n      \\subsubitem "),
    ("delim_0", ", "),
    ("delim_1", ", "),
    ("delim_2", ", "),
    ("delim_n", ", "),
    ("delim_r", "--"),
    ("delim_t", ""),
    ("suffix_2p", ""),
    ("suffix_3p", ""),
    ("suffix_mp", ""),
    ("encap_prefix", "\\"),
    ("encap_infix", "{"),
    ("encap_suffix", "}"),
    ("line_max", "72"),
    ("indent_space", "\t\t"),
    ("indent_length", "16"),
];

const LEVELS: usize = 3;

#[derive(Default)]
pub struct Style(HashMap<&'static str, String>);

impl Style {
    pub fn read(file: &str) -> Style {
        let mut style = Style::default();
        let mut rest = file.trim_start();
        while !rest.is_empty() {
            let (name, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            let known = DEFAULTS.iter().find(|(known, _)| known.eq_ignore_ascii_case(name));
            let value = known.and_then(|_| attribute(after.trim_start()));
            rest = match (known, value) {
                (Some((known, _)), Some((value, left))) => {
                    style.0.insert(known, value);
                    left
                }
                _ if rest.starts_with('%') => next_line(rest),
                _ => next_line(after.trim_start()),
            }
            .trim_start();
        }
        if style.mark("quote") == style.mark("escape") {
            style.0.remove("quote");
            style.0.remove("escape");
        }
        style
    }

    fn text(&self, name: &str) -> &str {
        let own = || DEFAULTS.iter().find(|(known, _)| *known == name).expect("an attribute of makeindex").1;
        self.0.get(name).map_or_else(own, String::as_str)
    }

    fn mark(&self, name: &str) -> char {
        self.text(name).chars().next().unwrap_or('\0')
    }
}

fn next_line(text: &str) -> &str {
    text.split_once('\n').map_or("", |(_, rest)| rest)
}

/// A `"string"`, a `'c'` or a number, and what follows it.
fn attribute(text: &str) -> Option<(String, &str)> {
    let Some(delimiter) = text.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
        let end = text.find(|c: char| !c.is_ascii_digit() && c != '-').unwrap_or(text.len());
        return (end > 0).then(|| (text[..end].to_string(), &text[end..]));
    };
    let mut value = String::new();
    let mut chars = text.char_indices().skip(1);
    while let Some((at, c)) = chars.next() {
        match c {
            '\\' => value.push(match chars.next()?.1 {
                'n' => '\n',
                't' => '\t',
                c => c,
            }),
            c if c == delimiter => return Some((value, &text[at + c.len_utf8()..])),
            c => value.push(c),
        }
    }
    None
}

/// What makeindex is called with.
#[derive(Default, Debug, PartialEq)]
pub struct Options {
    pub style: Option<String>,
    compress_blanks: bool,
    german: bool,
    letter_ordering: bool,
    separate_pages: bool,
}

impl Options {
    pub fn read(command: &str) -> Options {
        let mut options = Options::default();
        let mut words = command.split_whitespace();
        while let Some(word) = words.next() {
            for flag in word.strip_prefix('-').unwrap_or_default().chars() {
                match flag {
                    's' => options.style = words.next().map(str::to_string),
                    'o' | 't' | 'p' => _ = words.next(),
                    'c' => options.compress_blanks = true,
                    'g' => options.german = true,
                    'l' => options.letter_ordering = true,
                    'r' => options.separate_pages = true,
                    _ => {}
                }
            }
        }
        options
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Char {
    Plain(char),
    Quoted(char),
}

/// The characters of an entry with their places, without those that quote. After an odd number of escapes the
/// quote character is an ordinary one, as in `\"U`.
pub fn characters(entry: &str, quote: char, escape: char) -> impl Iterator<Item = (usize, Char)> {
    let mut chars = entry.char_indices();
    let mut escaped = false;
    std::iter::from_fn(move || {
        let (at, c) = chars.next()?;
        if c == quote && !escaped {
            return chars.next().map(|(at, c)| (at, Char::Quoted(c)));
        }
        escaped = c == escape && !escaped;
        Some((at, Char::Plain(c)))
    })
}

#[derive(Default, PartialEq, Debug)]
struct Field {
    sort: String,
    /// The text shown instead.
    actual: Option<String>,
}

impl Field {
    fn shown(&self) -> &str {
        self.actual.as_ref().unwrap_or(&self.sort)
    }
}

struct Entry {
    fields: Vec<Field>,
    encap: String,
    page: Page,
}

struct Page {
    text: String,
    /// The rank of each part's kind and its value. `None`: satex does not know the page.
    number: Option<Vec<(usize, i64)>>,
}

impl Page {
    /// How many pages `later` is behind, in the same chapter.
    fn distance(&self, later: &Page) -> Option<i64> {
        let (rank, last) = self.number.as_ref()?.last()?;
        let (later_rank, later_last) = later.number.as_ref()?.last()?;
        (rank == later_rank && self.may_share_chapter(later)).then_some(later_last - last)
    }

    fn may_share_chapter(&self, other: &Page) -> bool {
        let (Some(own), Some(other)) = (&self.number, &other.number) else { return true };
        own.len() == other.len() && own[..own.len() - 1] == other[..own.len() - 1]
    }

    fn may_share_kind(&self, other: &Page) -> bool {
        let (Some(own), Some(other)) = (&self.number, &other.number) else { return true };
        own[0].0 == other[0].0
    }

    fn unknown(&self) -> bool {
        self.number.is_none()
    }
}

/// The parts of an entry, or `None` for one that makeindex rejects.
fn split(entry: &str, style: &Style, options: &Options) -> Option<(Vec<Field>, String)> {
    let [level, actual, encap] = ["level", "actual", "encap"].map(|name| style.mark(name));
    let mut fields = vec![Field::default()];
    let mut format = None::<String>;
    for (_, c) in characters(entry, style.mark("quote"), style.mark("escape")) {
        let deepest = fields.len() == LEVELS;
        let field = fields.last_mut()?;
        match c {
            Char::Plain(c) if c == level && format.is_none() && !deepest => {
                fields.push(Field::default());
            }
            Char::Plain(c) if c == actual && format.is_none() && field.actual.is_none() => {
                field.actual = Some(String::new());
            }
            Char::Plain(c) if c == encap && format.is_none() => format = Some(String::new()),
            Char::Plain(c) if [level, actual, encap].contains(&c) => return None,
            Char::Plain(_) | Char::Quoted(_) => {
                let text = format.as_mut().unwrap_or(field.actual.as_mut().unwrap_or(&mut field.sort));
                match c {
                    Char::Plain(' ' | '\t') if options.compress_blanks && (text.is_empty() || text.ends_with(' ')) => {}
                    Char::Plain('\t') if options.compress_blanks => text.push(' '),
                    Char::Plain(c) | Char::Quoted(c) => text.push(c),
                }
            }
        }
    }
    if options.compress_blanks {
        let texts = fields.iter_mut().flat_map(|field| std::iter::once(&mut field.sort).chain(&mut field.actual));
        for text in texts.chain(&mut format) {
            if text.ends_with(" ") {
                text.pop();
            }
        }
    }
    if options.german {
        fields.iter_mut().for_each(spell_umlauts);
    }
    for field in &mut fields {
        field.actual.take_if(|actual| actual.is_empty());
    }
    let used = fields.iter().rposition(|field| *field != Field::default())? + 1;
    fields.truncate(used);
    fields.iter().all(|field| !field.sort.is_empty()).then(|| (fields, format.unwrap_or_default()))
}

/// `-g` sorts `"a` as `ae` and shows it as written.
fn spell_umlauts(field: &mut Field) {
    const SPELLED: [(&str, &str); 7] =
        [("\"a", "ae"), ("\"A", "Ae"), ("\"o", "oe"), ("\"O", "Oe"), ("\"u", "ue"), ("\"U", "Ue"), ("\"s", "ss")];
    let sort = SPELLED.iter().fold(field.sort.clone(), |sort, (written, sorted)| sort.replace(written, sorted));
    let written = std::mem::replace(&mut field.sort, sort);
    if written != field.sort {
        field.actual.get_or_insert(written);
    }
}

/// Reads page numbers in the order of the file: whether `c` is a roman number depends on those before it.
struct Numbering<'s> {
    compositor: &'s str,
    precedence: &'s str,
    /// The kind that each part of the last page number had.
    kinds: Vec<char>,
}

impl Numbering<'_> {
    fn number(&mut self, page: &str) -> Option<Vec<(usize, i64)>> {
        let parts: Vec<&str> = match self.compositor {
            "" => vec![page],
            compositor => page.split(compositor).collect(),
        };
        parts.iter().enumerate().map(|(depth, part)| self.part(depth, part)).collect()
    }

    fn part(&mut self, depth: usize, part: &str) -> Option<(usize, i64)> {
        let first = part.chars().next()?;
        let kind = match first {
            '0'..='9' => 'n',
            'a'..='z' => self.letters(depth, part, 'r', 'a')?,
            'A'..='Z' => self.letters(depth, part, 'R', 'A')?,
            _ => return None,
        };
        self.kinds.resize(self.kinds.len().max(depth + 1), ' ');
        self.kinds[depth] = kind;
        let value = match kind {
            'n' => part.parse().ok()?,
            'r' | 'R' => roman(part, first.is_lowercase())?,
            _ => i64::from(first.to_ascii_lowercase() as u8 - b'a'),
        };
        Some((self.precedence.find(kind).unwrap_or(self.precedence.len()), value))
    }

    fn letters(&self, depth: usize, part: &str, roman: char, alphabetic: char) -> Option<char> {
        let lower = roman == 'r';
        let digits = part.chars().take_while(|c| roman_digit(*c, lower).is_some()).count();
        let before = self.kinds.get(depth).copied().filter(|kind| [roman, alphabetic].contains(kind));
        let guess = match digits {
            0 => alphabetic,
            1 => before.unwrap_or(if "ivxIVX".contains(&part[..1]) { roman } else { alphabetic }),
            _ => roman,
        };
        let other = if guess == roman { alphabetic } else { roman };
        let possible = |kind: &char| self.precedence.contains(*kind) && (*kind == alphabetic || digits > 0);
        [guess, other].into_iter().find(possible)
    }
}

fn roman_digit(c: char, lower: bool) -> Option<i64> {
    let digits = [('i', 1), ('v', 5), ('x', 10), ('l', 50), ('c', 100), ('d', 500), ('m', 1000)];
    let digit = digits.iter().find(|(digit, _)| c.is_lowercase() == lower && *digit == c.to_ascii_lowercase());
    digit.map(|(_, value)| *value)
}

fn roman(text: &str, lower: bool) -> Option<i64> {
    let digits: Vec<i64> = text.chars().map(|c| roman_digit(c, lower)).collect::<Option<_>>()?;
    let signed = |(at, value): (usize, &i64)| if digits.get(at + 1) > Some(value) { -value } else { *value };
    Some(digits.iter().enumerate().map(signed).sum())
}

/// The first argument, whose braces are balanced, and what follows it.
fn argument<'t>(text: &'t str, style: &Style) -> Option<(&'t str, &'t str)> {
    let [open, close, quote, escape] = ["arg_open", "arg_close", "quote", "escape"].map(|name| style.mark(name));
    let mut depth = 0;
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            c if c == quote || c == escape => _ = chars.next(),
            c if c == open => depth += 1,
            c if c == close && depth == 0 => return Some((&text[..at], &text[at + c.len_utf8()..])),
            c if c == close => depth -= 1,
            _ => {}
        }
    }
    None
}

fn entry(line: &str, style: &Style, options: &Options, numbering: &mut Numbering) -> Option<Entry> {
    let open = style.mark("arg_open");
    let first = line.trim_start().strip_prefix(style.text("keyword"))?.trim_start().strip_prefix(open)?;
    let (key, rest) = argument(first, style)?;
    let (page, rest) = rest.trim_start().strip_prefix(open)?.split_once(style.mark("arg_close"))?;
    if !rest.trim().is_empty() {
        return None;
    }
    let (fields, encap) = split(key, style, options)?;
    let page = page.trim();
    let number = match page.contains(reserved) {
        true => None,
        false => Some(numbering.number(page)?),
    };
    Some(Entry { fields, encap, page: Page { text: page.to_string(), number } })
}

#[derive(PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
enum Group {
    Symbols,
    Numbers,
    Letters,
}

fn group(sort: &str) -> Group {
    match sort.as_bytes() {
        all if all.iter().all(u8::is_ascii_digit) => Group::Numbers,
        [first, ..] if first.is_ascii_punctuation() || first.is_ascii_digit() => Group::Symbols,
        _ => Group::Letters,
    }
}

fn compare_letters(a: &str, b: &str, options: &Options) -> Ordering {
    let (mut rest_a, mut rest_b) = (a.as_bytes(), b.as_bytes());
    while !rest_a.is_empty() && !rest_b.is_empty() {
        if options.letter_ordering {
            rest_a = rest_a.strip_prefix(b" ").unwrap_or(rest_a);
            rest_b = rest_b.strip_prefix(b" ").unwrap_or(rest_b);
        }
        let folded = |rest: &[u8]| rest.first().map(u8::to_ascii_lowercase);
        match folded(rest_a).cmp(&folded(rest_b)) {
            Ordering::Equal => (rest_a, rest_b) = (rest_a.get(1..).unwrap_or(&[]), rest_b.get(1..).unwrap_or(&[])),
            different => return different,
        }
    }
    let cased = if options.german { b.cmp(a) } else { a.cmp(b) };
    rest_a.len().min(1).cmp(&rest_b.len().min(1)).then(cased)
}

fn compare_texts(a: &str, b: &str, options: &Options) -> Ordering {
    if a.is_empty() || b.is_empty() {
        return b.is_empty().cmp(&a.is_empty());
    }
    let place = |group: Group| match group {
        Group::Numbers if options.german => Group::Letters as u8 + 1,
        group => group as u8,
    };
    let number = |digits: &str| digits.parse::<i64>().unwrap_or(i64::MAX);
    let digit_first = |text: &str| text.starts_with(|c: char| c.is_ascii_digit());
    let (group_a, group_b) = (group(a), group(b));
    place(group_a).cmp(&place(group_b)).then_with(|| match group_a {
        Group::Symbols => digit_first(a).cmp(&digit_first(b)).then_with(|| a.cmp(b)),
        Group::Numbers => number(a).cmp(&number(b)),
        Group::Letters => compare_letters(a, b, options),
    })
}

fn compare_fields(a: &Entry, b: &Entry, options: &Options) -> Ordering {
    let pairs = a.fields.iter().zip(&b.fields);
    let compared = pairs.map(|(a, b)| {
        let [actual_a, actual_b] = [a, b].map(|field| field.actual.as_deref().unwrap_or_default());
        compare_texts(&a.sort, &b.sort, options).then_with(|| compare_texts(actual_a, actual_b, options))
    });
    compared.fold(Ordering::Equal, Ordering::then).then(a.fields.len().cmp(&b.fields.len()))
}

struct Writer<'s> {
    style: &'s Style,
    options: &'s Options,
}

impl Writer<'_> {
    fn opens(&self, entry: &Entry) -> bool {
        entry.encap.starts_with(self.style.mark("range_open"))
    }

    fn closes(&self, entry: &Entry) -> bool {
        entry.encap.starts_with(self.style.mark("range_close"))
    }

    fn command<'e>(&self, entry: &'e Entry) -> &'e str {
        match self.opens(entry) || self.closes(entry) {
            true => entry.encap.get(1..).unwrap_or_default(),
            false => &entry.encap,
        }
    }

    fn sort(&self, entries: &mut Vec<Entry>) {
        entries.sort_by(|a, b| compare_fields(a, b, self.options).then_with(|| a.page.number.cmp(&b.page.number)));
        let same = |a: &Entry, b: &Entry| a.fields == b.fields && a.page.number == b.page.number;
        for page in entries.chunk_by_mut(same) {
            // the ends of ranges stay in the order of the file
            if !page.iter().any(|entry| self.opens(entry) || self.closes(entry)) {
                page.sort_by(|a, b| compare_letters(&a.encap, &b.encap, self.options));
            }
        }
        entries.dedup_by(|b, a| {
            let range = self.opens(a) || self.closes(a);
            !range && !a.page.unknown() && same(a, b) && a.encap == b.encap
        });
    }

    fn encapsulated(&self, command: &str, pages: &str) -> String {
        if command.is_empty() {
            return pages.to_string();
        }
        let [prefix, infix, suffix] = ["encap_prefix", "encap_infix", "encap_suffix"].map(|name| self.style.text(name));
        format!("{prefix}{command}{infix}{pages}{suffix}")
    }

    fn span(&self, first: &Entry, last: &Entry, in_range: bool) -> String {
        let (from, to) = (&first.page.text, &last.page.text);
        let distance = first.page.distance(&last.page);
        let [two, three, many] = ["suffix_2p", "suffix_3p", "suffix_mp"].map(|name| self.style.text(name));
        let nearest = if two.is_empty() { 1 } else { 0 };
        let pages = match distance {
            Some(0) => from.clone(),
            Some(distance) if !in_range && distance <= nearest => format!("{from}{}{to}", self.style.text("delim_n")),
            Some(1) if !two.is_empty() => format!("{from}{two}"),
            Some(2) if !three.is_empty() => format!("{from}{three}"),
            Some(2..) if !many.is_empty() => format!("{from}{many}"),
            _ => format!("{from}{}{to}", self.style.text("delim_r")),
        };
        self.encapsulated(self.command(first), &pages)
    }

    /// The pages of entries that differ in nothing else.
    fn pages(&self, entries: &[Entry]) -> String {
        let mut spans = Vec::new();
        let (mut first, mut last) = (&entries[0], &entries[0]);
        let (mut open, mut ranged) = (self.opens(first), false);
        for [before, entry] in entries.array_windows() {
            if open && self.opens(entry) {
                continue;
            }
            let same = self.command(entry) == self.command(first);
            let joins = match open {
                true => before.page.may_share_kind(&entry.page) && last.page.may_share_chapter(&entry.page),
                false => match last.page.distance(&entry.page) {
                    Some(0) => same,
                    Some(1) => same && !self.options.separate_pages,
                    _ => false,
                },
            };
            if joins {
                last = entry;
                ranged |= open;
                if open && !entry.encap.is_empty() && !self.closes(entry) && !same {
                    spans.push(self.encapsulated(&entry.encap, &entry.page.text));
                }
            } else {
                spans.push(self.span(first, last, ranged));
                (first, last, ranged) = (entry, entry, false);
            }
            open = self.opens(entry) || open && !self.closes(entry);
        }
        spans.push(self.span(first, last, ranged));
        spans.join(self.style.text("delim_n"))
    }

    fn heading(&self, entry: &Entry) -> String {
        let flag = self.style.text("headings_flag").parse().unwrap_or(0);
        let upper = match flag.cmp(&0) {
            Ordering::Equal => return String::new(),
            sign => sign == Ordering::Greater,
        };
        let named = |positive, negative| self.style.text(if upper { positive } else { negative }).to_string();
        let sort = &entry.fields[0].sort;
        let name = match group(sort) {
            Group::Symbols => named("symhead_positive", "symhead_negative"),
            Group::Numbers => named("numhead_positive", "numhead_negative"),
            // of a longer character makeindex writes the first byte alone
            Group::Letters => match sort.chars().next().filter(char::is_ascii) {
                Some(letter) if upper => letter.to_ascii_uppercase().to_string(),
                Some(letter) => letter.to_ascii_lowercase().to_string(),
                None => UNKNOWN_ANY.to_string(),
            },
        };
        format!("{}{name}{}", self.style.text("heading_prefix"), self.style.text("heading_suffix"))
    }

    fn starts_group(&self, entry: &Entry, before: &Entry) -> bool {
        let first_letter = |entry: &Entry| entry.fields[0].sort.as_bytes()[0].to_ascii_lowercase();
        match (group(&before.fields[0].sort), group(&entry.fields[0].sort)) {
            (_, Group::Letters) => first_letter(entry) != first_letter(before),
            (Group::Symbols, Group::Numbers) => true,
            (Group::Letters, _) => self.options.german,
            _ => false,
        }
    }

    /// `lost`: a line of the `.idx` holds text satex does not know.
    fn write(&self, entries: &[Entry], lost: bool) -> String {
        let mut out = self.style.text("preamble").to_string();
        let mut before: Option<(&Entry, usize)> = None;
        for same in entries.chunk_by(|a, b| a.fields == b.fields) {
            let entry = &same[0];
            if before.is_some() {
                out.push_str(self.style.text("delim_t"));
            }
            let starts = before.is_some_and(|(before, _)| self.starts_group(entry, before));
            if starts {
                out.push_str(self.style.text("group_skip"));
            }
            if starts || before.is_none() {
                out.push_str(&self.heading(entry));
            }
            let (kept, depth) = before.map_or((0, 0), |(before, depth)| {
                (entry.fields.iter().zip(&before.fields).take_while(|(a, b)| a == b).count(), depth)
            });
            for (level, field) in entry.fields.iter().enumerate().skip(kept) {
                let item = match level {
                    _ if level > kept => format!("item_x{level}"),
                    _ if level > depth => format!("item_{}{level}", level - 1),
                    _ => format!("item_{level}"),
                };
                out.push_str(self.style.text(&item));
                out.push_str(field.shown());
            }
            let deepest = entry.fields.len() - 1;
            out.push_str(self.style.text(&format!("delim_{deepest}")));
            out.push_str(&self.pages(same));
            // after a second page makeindex takes the next item for one that goes back up
            before = Some((entry, if same.len() > 1 { LEVELS } else { deepest }));
        }
        out.push_str(self.style.text("delim_t"));
        if lost {
            out.push(UNKNOWN_ANY);
        }
        out.push_str(self.style.text("postamble"));
        out
    }
}

/// `None` when makeindex writes nothing: no entry is accepted, or `-g` leaves `"` the quote character.
/// What may hide an entry is unknown in the list too.
pub fn ind(idx: &str, style: &Style, options: &Options) -> Option<String> {
    if options.german && style.mark("quote") == '"' {
        return None;
    }
    let [compositor, precedence] = ["page_compositor", "page_precedence"].map(|name| style.text(name));
    let mut numbering = Numbering { compositor, precedence, kinds: Vec::new() };
    let mut lost = false;
    let read = |line: &str| {
        let read = entry(line, style, options, &mut numbering);
        lost |= read.is_none() && line.contains(reserved);
        read
    };
    let mut entries: Vec<Entry> = idx.lines().filter_map(read).collect();
    if entries.is_empty() {
        return lost.then(|| format!("{UNKNOWN_ANY}\n"));
    }
    let writer = Writer { style, options };
    writer.sort(&mut entries);
    Some(writer.write(&entries, lost))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items_with(entries: &[&str], style: &str, options: &str) -> Vec<String> {
        let idx: String = entries.iter().map(|entry| format!("\\indexentry{{{entry}}}{{1}}\n")).collect();
        let text = ind(&idx, &Style::read(style), &Options::read(options)).unwrap_or_default();
        text.lines().map(str::trim).filter(|line| line.contains("item")).map(str::to_string).collect()
    }

    fn items(entries: &[&str]) -> Vec<String> {
        items_with(entries, "", "")
    }

    #[test]
    fn a_quote_after_an_odd_number_of_escapes_is_an_ordinary_character() {
        assert_eq!(items(&[r#"\"Uber"#]), [r#"\item \"Uber, 1"#]);
        assert_eq!(items(&[r#"\\"!x"#]), [r"\item \\!x, 1"]);
        assert_eq!(items(&[r#"x\"Uber|textbf"#]), [r#"\item x\"Uber, \textbf{1}"#]);
    }

    #[test]
    fn a_quoted_mark_is_text() {
        assert_eq!(items(&[r#"a"!b"#]), [r"\item a!b, 1"]);
        assert_eq!(items(&[r#"a"@b"#]), [r"\item a@b, 1"]);
        assert_eq!(items(&[r#"a""b"#]), [r#"\item a"b, 1"#]);
        assert_eq!(items(&[r#"b@\emph{B}!c"!d"#]), [r"\item \emph{B}", r"\subitem c!d, 1"]);
    }

    #[test]
    fn what_makeindex_rejects_is_left_out() {
        for rejected in ["", "a@b@c", "a!b!c!d", "a!@b", "a|see{b!c}", "a|b|c"] {
            assert_eq!(items(&[rejected, "z"]), [r"\item z, 1"], "{rejected}");
        }
    }

    #[test]
    fn a_style_names_the_marks_and_what_is_written() {
        let german = "quote '+' % for \"a\nactual '='\ndelim_0 \" \\\\dotfill \"\nno_such 3\n";
        assert_eq!(items_with(&[r#""a@b+!=c+@d"#], german, ""), [r"\item c@d \dotfill 1"]);
        assert_eq!(
            items_with(&[r#""arger"#, "af"], german, "-g"),
            [r#"\item "arger \dotfill 1"#, r"\item af \dotfill 1"]
        );
        assert_eq!(items_with(&["a"], "", "-g"), [""; 0]);
    }

    #[test]
    fn options_are_read_as_makeindex_reads_them() {
        let options = Options::read("makeindex -lr -t x.ilg -o y.ind -s a.ist x.idx");
        let wanted =
            Options { style: Some("a.ist".into()), letter_ordering: true, separate_pages: true, ..Default::default() };
        assert_eq!(options, wanted);
    }

    #[test]
    fn an_unknown_page_stays_in_the_list() {
        let page = UNKNOWN_ANY;
        let idx = format!("\\indexentry{{a}}{{{page}}}\n\\indexentry{{a|(}}{{2}}\n\\indexentry{{a|)}}{{{page}}}\n");
        let text = ind(&idx, &Style::default(), &Options::default()).expect("a file");
        assert!(text.contains(&format!("\\item a, {page}")), "{text}");
    }

    #[test]
    fn a_line_that_may_hold_an_entry_is_not_dropped() {
        let (style, options) = (Style::default(), Options::default());
        let lost = format!("{UNKNOWN_ANY}\n");
        assert_eq!(ind(&lost, &style, &options), Some(lost.clone()));
        let text = ind(&format!("\\indexentry{{a}}{{1}}\n{lost}"), &style, &options).expect("a file");
        assert!(text.contains(UNKNOWN_ANY) && text.contains("\\item a, 1"), "{text}");
    }

    /// `sort_by` panics on an order that is none.
    #[test]
    fn every_set_of_options_sorts() {
        const PIECES: [&str; 14] = ["a", "A", " ", "  ", "1", "12", "*", "é", "!", "@", "|x", "|(", "|)", "\"\"a"];
        let style = Style::read("quote '+'");
        let mut state = 1_usize;
        let mut below = |n: usize| {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) % n
        };
        for flags in ["", "-l", "-g", "-lgcr"] {
            for _ in 0..300 {
                let idx: String = (0..40)
                    .map(|_| {
                        let key: String = (0..=below(4)).map(|_| PIECES[below(PIECES.len())]).collect();
                        format!("\\indexentry{{{key}}}{{{}}}\n", ["1", "2", "i", "A", "1-1"][below(5)])
                    })
                    .collect();
                ind(&idx, &style, &Options::read(flags));
            }
        }
    }

    #[test]
    fn no_file_is_too_broken() {
        const OWN: [&str; 14] =
            ["\\indexentry{", "}{", "!", "@", "|", "\"", "|(", "|)", "\\", "x", "{ii}", "quote '", "item_0 \"", "\n"];
        for text in crate::util::broken(&OWN, 14, 10_000) {
            ind(&text, &Style::read(&text), &Options::read(&text));
        }
    }
}
