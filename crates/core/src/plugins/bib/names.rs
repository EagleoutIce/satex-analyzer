//! Names as BibTeX reads and writes them (bibtex.web, `num.names$` and `format.name$`).

use crate::engine::tex::UNKNOWN_ANY;

/// One name: `family` holds its `von` part, `suffix` the `Jr` part.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Name {
    pub family: String,
    pub given: String,
    pub suffix: String,
}

/// How a `.bst` writes a name list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameStyle {
    /// The `format.name$` template of the list's names, and of natbib's labels.
    pub format: String,
    pub label: String,
    /// Before the last name, after its predecessors when there are three, and for `and others`.
    pub and: String,
    pub serial: String,
    pub others: String,
}

impl Default for NameStyle {
    /// `plain.bst`'s.
    fn default() -> NameStyle {
        let s = String::from;
        NameStyle {
            format: s("{ff~}{vv~}{ll}{, jj}"),
            label: s("{vv~}{ll}"),
            and: s(" and "),
            serial: s(","),
            others: s(" et~al."),
        }
    }
}

impl NameStyle {
    /// Read from the style's name-list function; separators it does not show are unknown.
    pub(super) fn of<'a>(bodies: impl Iterator<Item = &'a str>) -> NameStyle {
        let unknown = NameStyle {
            and: UNKNOWN_ANY.to_string(),
            serial: String::new(),
            others: UNKNOWN_ANY.to_string(),
            ..NameStyle::default()
        };
        let mut lists =
            bodies.filter(|b| b.contains("format.name$") && b.contains("\"others\"") && b.contains("while$"));
        let Some(body) = lists.next() else { return unknown };
        // the odd pieces between quotes are the string literals
        let pieces: Vec<&str> = body.split('"').collect();
        let literals: Vec<(usize, &str)> = pieces.iter().enumerate().skip(1).step_by(2).map(|(i, l)| (i, *l)).collect();
        let format =
            literals.iter().find(|(i, _)| pieces.get(i + 1).is_some_and(|p| p.trim().starts_with("format.name$")));
        let others = literals.iter().position(|l| l.1 == "others").and_then(|at| literals.get(at + 1));
        let (Some(&(_, format)), Some(&(_, others))) = (format, others) else { return unknown };
        let and = literals.iter().map(|l| l.1).find(|l| {
            *l != others && l.starts_with(' ') && l.ends_with(' ') && l.chars().any(|c| c.is_alphabetic() || c == '&')
        });
        let serial = if literals.iter().any(|l| l.1 == ",") { "," } else { "" };
        NameStyle {
            format: format.to_string(),
            and: and.map_or_else(|| unknown.and.clone(), String::from),
            serial: serial.to_string(),
            others: others.to_string(),
            ..NameStyle::default()
        }
    }

    /// The list `who`, each name in `template`; `more` for BibTeX's `and others`.
    pub(super) fn list(&self, who: &[Name], more: bool, template: &str) -> String {
        let mut out = String::new();
        let count = who.len() + usize::from(more);
        for (i, name) in who.iter().enumerate() {
            if i > 0 {
                out.push_str(if i + 1 < count { ", " } else { "" });
                if i + 1 == count {
                    out.push_str(if count > 2 { &self.serial } else { "" });
                    out.push_str(&self.and);
                }
            }
            out.push_str(&format_name(name, template));
        }
        if more {
            out.push_str(if count > 2 { &self.serial } else { "" });
            out.push_str(&self.others);
        }
        out
    }
}

/// The `Last, First and …` names of a field.
pub fn names(value: &str) -> Vec<Name> {
    // BibTeX splits names and their parts only outside braces: `{GCC
    // Development Team}` is one family name, `Alexander {von Rhein}` a
    // first name and one family part.
    split_and(value)
        .into_iter()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(|n| {
            let owned = |s: &str| s.trim().to_string();
            match super::top_split(n, ",").as_slice() {
                [last, first] => Name { family: owned(last), given: owned(first), suffix: String::new() },
                [last, jr, first, ..] => Name { family: owned(last), given: owned(first), suffix: owned(jr) },
                // `First von Last`: the family starts at the first lower-case word, else it is the last word
                _ => {
                    let words = tokens(n);
                    let last = words.len().saturating_sub(1);
                    let at = words.iter().take(last).position(|w| lower(w.1)).unwrap_or(last);
                    let at = words.get(at).map_or(0, |w| w.0);
                    Name {
                        family: owned(&n[at..]),
                        given: owned(n[..at].trim_end_matches(['~', '-'])),
                        suffix: String::new(),
                    }
                }
            }
        })
        .collect()
}

/// `value` split at each `and` between blanks, in any case, outside braces.
fn split_and(value: &str) -> Vec<&str> {
    let (mut parts, mut start) = (Vec::new(), 0);
    let words = super::top_split(value, " ");
    let mut at = 0;
    for (i, w) in words.iter().enumerate() {
        if w.eq_ignore_ascii_case("and") && i > 0 && i + 1 < words.len() && at >= start {
            // `and and`: an empty name stands between them
            parts.push(value.get(start..at - 1).unwrap_or_default());
            start = at + w.len() + 1;
        }
        at += w.len() + 1;
    }
    parts.push(&value[start.min(value.len())..]);
    parts
}

/// The words of a name part outside braces, each with where it starts: blanks, ties and hyphens part them.
fn tokens(text: &str) -> Vec<(usize, &str)> {
    let (mut out, mut depth, mut start, mut escaped) = (Vec::new(), 0i32, 0, false);
    for (i, c) in text.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => depth -= 1,
            c if depth == 0 && (c.is_whitespace() || c == '~' || c == '-') => {
                out.push((start, &text[start..i]));
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push((start, &text[start..]));
    out.retain(|w| !w.1.is_empty());
    out
}

/// Whether BibTeX takes `word` for a `von` word: its first letter outside braces is lower
/// case; a `{\` group counts by its command, or by the letter it applies to.
fn lower(word: &str) -> bool {
    let mut depth = 0;
    for (i, c) in word.char_indices() {
        match c {
            '{' if depth == 0 && word[i + 1..].starts_with('\\') => {
                let body = &word[i + 2..];
                let end = body.find(|c: char| !c.is_alphabetic()).unwrap_or(body.len());
                let command = &body[..end];
                let letter =
                    if ["i", "j", "o", "l", "O", "L", "aa", "AA", "ae", "AE", "oe", "OE", "ss"].contains(&command) {
                        command.chars().next()
                    } else {
                        body[end..].chars().find(|c| c.is_alphabetic())
                    };
                return letter.is_some_and(char::is_lowercase);
            }
            '{' => depth += 1,
            '}' => depth -= 1,
            c if depth == 0 && c.is_alphabetic() => return c.is_lowercase(),
            _ => {}
        }
    }
    false
}

/// A family name's `von` part and the rest: the words up to the last lower-case one before the last word.
pub(super) fn von(family: &str) -> (&str, &str) {
    let words = tokens(family);
    let Some(n) = words.iter().take(words.len().saturating_sub(1)).rposition(|w| lower(w.1)) else {
        return ("", family);
    };
    let at = words[n + 1].0;
    (family[..at].trim_end_matches(['~', '-', ' ']), &family[at..])
}

/// The characters BibTeX counts: braces none, a `{\` group one.
fn length(text: &str) -> usize {
    let (mut n, mut depth, mut special) = (0, 0, false);
    for (i, c) in text.char_indices() {
        match c {
            '{' => {
                depth += 1;
                if depth == 1 && text[i + 1..].starts_with('\\') {
                    special = true;
                    n += 1;
                }
            }
            '}' => {
                depth -= 1;
                special &= depth > 0;
            }
            _ if !special => n += 1,
            _ => {}
        }
    }
    n
}

/// A word's initial: a `{\` group whole, else its first letter past braces.
fn initial_of(word: &str) -> &str {
    if word.starts_with("{\\") {
        return super::first_letter(word);
    }
    word.char_indices().find(|c| c.1.is_alphabetic()).map_or("", |(i, c)| &word[i..i + c.len_utf8()])
}

/// The words of a part joined as `format.name$` joins them: `between` if given, else a tie
/// after a short first word and before the last one; `.` after an initial.
fn join(part: &str, full: bool, between: Option<&str>) -> String {
    let words = tokens(part);
    let mut out = String::new();
    for (i, &(at, word)) in words.iter().enumerate() {
        if i > 0 {
            match between {
                Some(b) => out.push_str(b),
                None => {
                    if !full {
                        out.push('.');
                    }
                    let typed = part[..at].chars().next_back().filter(|c| matches!(c, '~' | '-'));
                    out.push(typed.unwrap_or(if i + 1 == words.len() || (i == 1 && length(&out) < 3) {
                        '~'
                    } else {
                        ' '
                    }));
                }
            }
        }
        out.push_str(if full { word } else { initial_of(word) });
    }
    out
}

/// BibTeX's `format.name$`: each `{…}` of `template` writes one part (`f`, `v`, `l`, `j`,
/// doubled for whole words) with the text around it, and nothing for a part the name lacks.
pub fn format_name(name: &Name, template: &str) -> String {
    let (von, last) = von(&name.family);
    let mut out = String::new();
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let mut depth = 0;
        let close = rest[open..].char_indices().find_map(|(i, c)| {
            depth += match c {
                '{' => 1,
                '}' => -1,
                _ => 0,
            };
            (depth == 0).then_some(open + i)
        });
        let Some(close) = close else { return out };
        let group = &rest[open + 1..close];
        rest = &rest[close + 1..];
        let Some(at) = group.find(['f', 'v', 'l', 'j']) else { continue };
        let letter = group[at..].chars().next().unwrap_or('l');
        let full = group[at + 1..].starts_with(letter);
        let part = match letter {
            'f' => name.given.as_str(),
            'v' => von,
            'l' => last,
            _ => name.suffix.as_str(),
        };
        if part.is_empty() {
            continue;
        }
        let mut after = &group[at + 1 + usize::from(full)..];
        let between = super::model::group(after).filter(|_| after.starts_with('{'));
        if let Some((_, tail)) = between {
            after = tail;
        }
        let written = format!("{}{}", &group[..at], join(part, full, between.map(|b| b.0)));
        out.push_str(&written);
        // a last `~` ties only a short part; `~~` always
        match after.strip_suffix('~') {
            Some(a) if !a.ends_with('~') => {
                out.push_str(a);
                out.push(if length(&written) + length(a) < 3 { '~' } else { ' ' });
            }
            Some(a) => out.push_str(a),
            None => out.push_str(after),
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What BibTeX 0.99d writes for these names.
    #[test]
    fn names_are_written_as_format_name_writes_them() {
        for (name, full, abbreviated) in [
            ("Ludwig van Beethoven", "Ludwig van Beethoven", "L.~van Beethoven"),
            ("Smith, Jr., John", "John Smith, Jr.", "J.~Smith, Jr."),
            ("Jean de La Fontaine", "Jean de~La~Fontaine", "J.~de~La~Fontaine"),
            ("Al Bo", "Al~Bo", "A.~Bo"),
            ("Donald Ervin Knuth", "Donald~Ervin Knuth", "D.~E. Knuth"),
            ("Jo Di Li", "Jo~Di Li", "J.~D. Li"),
            ("de la Vallee Poussin, Charles", "Charles de~la Vallee~Poussin", "C.~de~la Vallee~Poussin"),
            ("Jean-Paul Sartre", "Jean-Paul Sartre", "J.-P. Sartre"),
            (r"{\'E}mile Zola", r"{\'E}mile Zola", r"{\'E}.~Zola"),
            ("Charles~de~Gaulle", "Charles de~Gaulle", "C.~de~Gaulle"),
            (r"{\o}rsted Hans", r"{\o}rsted Hans", r"{\o}rsted Hans"),
            ("Abu al-Hasan", "Abu al~Hasan", "A.~al~Hasan"),
            ("Maria {de} Cruz", "Maria~{de} Cruz", "M.~d. Cruz"),
            ("{von} Neumann, John", "John {von}~Neumann", "J.~{von}~Neumann"),
            ("{The ATLAS Collaboration}", "{The ATLAS Collaboration}", "{The ATLAS Collaboration}"),
        ] {
            let n = &names(name)[0];
            assert_eq!(format_name(n, "{ff~}{vv~}{ll}{, jj}"), full, "{name}");
            assert_eq!(format_name(n, "{f.~}{vv~}{ll}{, jj}"), abbreviated, "{name}");
        }
        assert_eq!(names("A Anderson AND Bo Sand\u{0020}and {Barnes and Noble}").len(), 3);
    }

    #[test]
    fn a_list_takes_the_separators_of_the_style() {
        // BibTeX ties a first name of fewer than three letters
        let style = NameStyle::default();
        let who = names("Ann Doe and Bo Smith and Cy Roe");
        assert_eq!(style.list(&who[..2], false, &style.format), "Ann Doe and Bo~Smith");
        assert_eq!(style.list(&who, false, &style.format), "Ann Doe, Bo~Smith, and Cy~Roe");
        assert_eq!(style.list(&who[..1], true, &style.format), "Ann Doe et~al.");
        assert_eq!(style.list(&who[..2], true, &style.format), "Ann Doe, Bo~Smith, et~al.");
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// A name field of any shape splits into names, and any name is formatted by any template.
    #[test]
    fn no_name_field_is_too_broken() {
        const OWN: [&str; 22] = [
            "and", " and ", ",", "{", "}", "\\", "{\\", "\\'", "~", "-", ".", "von", "family=", "given=", "{f.}",
            "{vv~}", "{ll}", "{jj", "ff", "}{", "=", "  ",
        ];
        for text in crate::util::broken(&OWN, 12, 10_000) {
            von(&text);
            for name in names(&text) {
                format_name(&name, &text);
                format_name(&name, "{vv~}{ll}{, jj}{, f.}");
            }
        }
    }
}
