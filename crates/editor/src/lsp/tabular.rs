//! The table plugin's model: a `tabular`'s text as the grid its dialog
//! edits, and the grid written back. A row the dialog left as it was keeps
//! its own text; new and edited rows follow the table's style.

use serde::{Deserialize, Serialize};

/// A column: its letter (`l`, `p`, `S`, a `\newcolumntype`), its argument
/// (`p`'s width, `S`'s options), what `>{…}` and `<{…}` add.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Col {
    pub align: String,
    #[serde(default)]
    pub arg: String,
    #[serde(default)]
    pub pre: String,
    #[serde(default)]
    pub post: String,
    /// The package that gives the letter, for when the run lacks it (the dialog's menu says).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
}

/// A cell: its text, and for a `\multicolumn` the columns it spans and its spec.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Cell {
    pub text: String,
    #[serde(default = "one")]
    pub span: usize,
    #[serde(default)]
    pub spec: String,
}

fn one() -> usize {
    1
}

/// A row with the rules and comments before it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Row {
    #[serde(default)]
    pub before: Vec<String>,
    /// Whether `before` stood on the previous row's line.
    #[serde(default)]
    pub inline: bool,
    pub cells: Vec<Cell>,
    /// `\\` with its `*` or `[skip]`, empty on a last row without one.
    #[serde(default)]
    pub end: String,
    #[serde(default)]
    pub comment: String,
    /// The row's own text, kept while its cells are as parsed from it.
    #[serde(default)]
    pub raw: String,
}

/// How the table is written: indentation, `&` with spaces, padded columns,
/// rules on the row line before them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Style {
    pub indent: String,
    pub spaced: bool,
    pub aligned: bool,
    pub inline_rules: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Table {
    pub env: String,
    /// The braced argument before the spec (`tabular*`'s, `tabularx`'s width).
    #[serde(default)]
    pub width: Option<String>,
    #[serde(default)]
    pub pos: Option<String>,
    pub cols: Vec<Col>,
    /// What stands between columns (`|`, `@{}`): one more than `cols`.
    pub seps: Vec<String>,
    pub rows: Vec<Row>,
    #[serde(default)]
    pub after: Vec<String>,
    #[serde(default)]
    pub after_inline: bool,
    pub style: Style,
    /// The rest of the `\begin` line (a comment), and the `\end`'s indentation.
    #[serde(default)]
    pub head_tail: String,
    #[serde(default)]
    pub end_indent: String,
    /// A tabularray spec written as keys (`colspec={lX}, hlines`): `cols` and `seps` are its `colspec`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner: Option<Inner>,
}

/// The text of a key-list spec around its `colspec` value; `implied`: the whole spec where it names
/// no `colspec` (the columns are then tabularray's default `Q`, one per cell of the widest row).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Inner {
    pub before: String,
    pub after: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub implied: Option<String>,
}

/// Rules a row may have before it.
const RULES: &[&str] =
    &["hline", "toprule", "midrule", "bottomrule", "cline", "cmidrule", "addlinespace", "specialrule", "morecmidrules"];

/// The end of the group opening at `s[i] == open`, past its close.
pub(super) fn group_end(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    let (open, close) = match b.get(i)? {
        b'{' => (b'{', b'}'),
        b'[' => (b'[', b']'),
        b'(' => (b'(', b')'),
        _ => return None,
    };
    let mut depth = 0usize;
    let mut j = i;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 1,
            b'%' => {
                while j < b.len() && b[j] != b'\n' {
                    j += 1;
                }
            }
            c if c == open => depth += 1,
            c if c == close => {
                depth -= 1;
                if depth == 0 {
                    return Some(j + 1);
                }
            }
            b'{' if open != b'{' => j = group_end(s, j)? - 1,
            _ => {}
        }
        j += 1;
    }
    None
}

fn skip_ws(s: &str, mut i: usize) -> usize {
    while s[i..].starts_with([' ', '\t']) {
        i += 1;
    }
    i
}

/// Past blanks, newlines and comments.
fn skip_blank(s: &str, mut i: usize) -> usize {
    loop {
        match s.as_bytes().get(i) {
            Some(b' ' | b'\t' | b'\r' | b'\n') => i += 1,
            Some(b'%') => i = s[i..].find('\n').map_or(s.len(), |n| i + n),
            _ => return i,
        }
    }
}

/// The table environments the run knows: `\begin{name}` runs into `\@array`'s code, not through a
/// saved copy; array.sty's `\@tabarray` calls it by another name (`\let\@@array\@array`).
pub(super) fn is_table(analysis: &crate::analysis::machine::Analysis, name: &str, calls: &Calls) -> bool {
    let Some(array) = analysis.interner.lookup("@array") else { return false };
    let code = analysis.env.meaning(array);
    let reached = super::handlers::body_reach(analysis, name, super::handlers::REACH, false);
    // only a macro's code: an undefined `\@array` would equal every undefined name reached
    let copy = |s: &crate::engine::tex::Sym| code.as_macro().is_some() && analysis.env.meaning(*s) == code;
    reached.contains(&array) || reached.iter().any(copy) || splits_at_tabs(analysis, name, calls)
}

/// The calls library code made in the run, by caller (`within`), built once when first asked.
#[derive(Default)]
pub(super) struct Calls(std::cell::OnceCell<std::collections::HashMap<Sym, Vec<Sym>>>);

impl Calls {
    fn of(&self, analysis: &crate::analysis::machine::Analysis) -> &std::collections::HashMap<Sym, Vec<Sym>> {
        self.0.get_or_init(|| {
            let mut callees: std::collections::HashMap<Sym, Vec<Sym>> = Default::default();
            for e in &analysis.facts.expansions {
                if let Some(w) = e.within
                    && !analysis.project_file(e.span.file)
                {
                    callees.entry(w).or_default().push(e.name);
                }
            }
            callees
        })
    }
}

type Sym = crate::engine::tex::Sym;

/// Whether the code the run expanded from `\name` on holds an alignment tab `&` as data: a
/// table splitting its body into cells at `&` itself (tabularray's `\seq_set_split`) instead
/// of reaching `\@array`. Walks the calls the run recorded (`within`), not the names a body
/// spells (ltcmd's `+b` runs its body by a built name), and only library code's calls: a
/// tabular in a frame's body is the frame's content, not its split.
fn splits_at_tabs(analysis: &crate::analysis::machine::Analysis, name: &str, calls: &Calls) -> bool {
    use crate::engine::tex::{Catcode, Tok};
    let Some(start) = analysis.interner.lookup(name) else { return false };
    let callees = calls.of(analysis);
    let mut seen = std::collections::BTreeSet::from([start]);
    let mut queue = std::collections::VecDeque::from([start]);
    while let Some(sym) = queue.pop_front() {
        let holds_tab = (analysis.env.meaning(sym).as_macro())
            .is_some_and(|m| m.replacement_text.iter().any(|t| matches!(t.tok, Tok::Chr('&', Catcode::Tab))));
        if holds_tab {
            return true;
        }
        for &c in callees.get(&sym).into_iter().flatten() {
            if seen.len() < analysis.settings.limits.table_reach && seen.insert(c) {
                queue.push_back(c);
            }
        }
    }
    false
}

/// The `\begin{name}` at or before `at` on its line (else after it), and
/// the offset past its matching `\end{name}`.
pub(super) fn extent(text: &str, at: usize, name: &str) -> Option<(usize, usize)> {
    let begin = format!("\\begin{{{name}}}");
    let line = text.as_bytes()[..at.min(text.len())].iter().rposition(|&b| b == b'\n').map_or(0, |n| n + 1);
    let line_end = text[line..].find('\n').map_or(text.len(), |n| line + n);
    let mut upto = (at + begin.len()).min(line_end);
    while !text.is_char_boundary(upto) {
        upto -= 1;
    }
    let start = text[line..upto]
        .rfind(&begin)
        .map(|n| line + n)
        .or_else(|| text[line..line_end].find(&begin).map(|n| line + n))?;
    let end_tag = format!("\\end{{{name}}}");
    let (mut depth, mut j) = (0usize, start);
    while j < text.len() {
        let rest = &text[j..];
        if rest.starts_with('%') {
            j += rest.find('\n').unwrap_or(rest.len());
            continue;
        }
        if rest.starts_with("\\\\") || rest.starts_with("\\%") {
            j += 2;
            continue;
        }
        if rest.starts_with(&begin) {
            depth += 1;
        } else if rest.starts_with(&end_tag) {
            depth -= 1;
            if depth == 0 {
                return Some((start, j + end_tag.len()));
            }
        }
        j += rest.chars().next().map_or(1, char::len_utf8);
    }
    None
}

/// The columns and separators of a spec (`|l|c@{}S[table-format=1.2]`).
pub fn parse_spec(spec: &str) -> (Vec<Col>, Vec<String>) {
    let (cols, seps) = spec_at(spec);
    (cols.into_iter().map(|(c, _, _)| c).collect(), seps)
}

/// The bytes `from..to` of a text.
pub type Span = (usize, usize);
/// A column with the bytes of its argument and of its `>{…}` groups, letter and argument.
pub type Spanned = (Col, Option<Span>, Span);

/// As [`parse_spec`], each column with its argument's bytes in `spec`; a `*{n}{…}` repeats one.
/// Read up to where it nests deeper than [`SPEC_DEPTH`] or has more than [`SPEC_COLS`] columns, as up to an argument
/// without an end.
fn spec_at(spec: &str) -> (Vec<Spanned>, Vec<String>) {
    spec_in(spec, 0)
}

/// `*{n}{…}` in each other, and columns of one table: past both is a slip or an attack, no table.
const SPEC_DEPTH: usize = 32;
const SPEC_COLS: usize = 4096;

fn spec_in(spec: &str, depth: usize) -> (Vec<Spanned>, Vec<String>) {
    let (mut cols, mut seps) = (Vec::new(), vec![String::new()]);
    let mut pre = String::new();
    // where the next column's `>{…}` groups begin: its spec is written from there
    let mut pre_at = None;
    let mut i = 0;
    let s = spec;
    while i < s.len() {
        let c = s[i..].chars().next().unwrap_or(' ');
        // an argument: its content, its brace and its end; TeX skips blanks and comments before each
        let arg = |from: usize| {
            let open = skip_blank(s, from);
            group_end(s, open).map(|e| (s[open + 1..e - 1].to_string(), open, e))
        };
        match c {
            ' ' | '\t' | '\n' => i += 1,
            '|' | ':' => {
                seps.last_mut().unwrap().push(c);
                i += 1;
            }
            '@' | '!' => {
                let Some((a, _, e)) = arg(i + 1) else { break };
                seps.last_mut().unwrap().push_str(&format!("{c}{{{a}}}"));
                i = e;
            }
            '>' => {
                let Some((a, _, e)) = arg(i + 1) else { break };
                pre_at.get_or_insert(i);
                pre.push_str(&format!(">{{{a}}}"));
                i = e;
            }
            '<' => {
                let Some((a, _, e)) = arg(i + 1) else { break };
                if let Some((col, _, _)) = cols.last_mut() {
                    Col::post_push(col, &a);
                }
                i = e;
            }
            '*' => {
                let Some((n, _, e)) = arg(i + 1) else { break };
                let Some((body, open, end)) = arg(e) else { break };
                if depth == SPEC_DEPTH {
                    break;
                }
                let (more, more_seps) = spec_in(&body, depth + 1);
                pre_at = None;
                let times = n.trim().parse::<usize>().unwrap_or(1);
                if times.saturating_mul(more.len().max(1)) > SPEC_COLS - cols.len().min(SPEC_COLS) {
                    break;
                }
                for _ in 0..times {
                    seps.last_mut().unwrap().push_str(&more_seps[0]);
                    for (k, (col, at, (x, y))) in more.iter().enumerate() {
                        cols.push((
                            col.clone(),
                            at.map(|(a, b)| (open + 1 + a, open + 1 + b)),
                            (open + 1 + x, open + 1 + y),
                        ));
                        seps.push(more_seps[k + 1].clone());
                    }
                }
                i = end;
            }
            _ => {
                let start = pre_at.take().unwrap_or(i);
                i += c.len_utf8();
                let mut col = Col { align: c.to_string(), pre: std::mem::take(&mut pre), ..Default::default() };
                let (open, wants) = (s[skip_blank(s, i)..].chars().next(), matches!(c, 'p' | 'm' | 'b' | 'w' | 'W'));
                let mut at = None;
                // a width in braces (`p{3cm}`), options in brackets (siunitx's `S[…]`, tabularray's `X[2,c]`, `Q[r]`)
                if ((wants && open == Some('{')) || (!wants && open == Some('[')))
                    && let Some((a, open, e)) = arg(i)
                {
                    col.arg = a;
                    at = wants.then_some((open + 1, e - 1));
                    i = e;
                }
                // more braced groups are the letter's own (`w{c}{3cm}`, dcolumn's `D{.}{,}{2}`): kept as written
                while s[skip_blank(s, i)..].starts_with('{')
                    && let Some((_, open, e)) = arg(i)
                {
                    col.post.push_str(&s[open..e]);
                    i = e;
                }
                cols.push((col, at, (start, i)));
                seps.push(String::new());
            }
        }
    }
    (cols, seps)
}

pub fn spec_text(cols: &[Col], seps: &[String]) -> String {
    let mut out = seps.first().cloned().unwrap_or_default();
    for (k, c) in cols.iter().enumerate() {
        out.push_str(&c.pre);
        out.push_str(&col_text(c));
        out.push_str(&c.post);
        out.push_str(seps.get(k + 1).map_or("", String::as_str));
    }
    out
}

impl Col {
    fn post_push(&mut self, a: &str) {
        self.post.push_str(&format!("<{{{a}}}"));
    }
}

fn col_text(c: &Col) -> String {
    match (c.align.as_str(), c.arg.is_empty()) {
        ("p" | "m" | "b" | "w" | "W", _) => format!("{}{{{}}}", c.align, c.arg),
        ("l" | "c" | "r", _) => c.align.clone(),
        (a, false) => format!("{a}[{}]", c.arg),
        (a, _) => a.to_string(),
    }
}

/// A rule command at the start of `s`, with its arguments.
fn rule_at(s: &str) -> Option<usize> {
    let name = s.strip_prefix('\\')?;
    let len = name.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(name.len());
    // longtable's marks take no argument: what follows is the cell's
    if ["endfirsthead", "endhead", "endfoot", "endlastfoot"].contains(&&name[..len]) {
        return Some(1 + len);
    }
    if !RULES.contains(&&name[..len]) {
        return None;
    }
    let mut i = 1 + len;
    while let Some(e) = s[i..].starts_with(['[', '(', '{']).then(|| group_end(s, i)).flatten() {
        i = e;
    }
    Some(i)
}

/// A cell's text as a cell: a `\multicolumn{n}{spec}{text}` spans; in a tabularray table (`keyed`) a
/// `\SetCell[c=n]{spec} text` does (its `spec` tabularray's key list there), other options stay text.
fn cell(text: &str, keyed: bool) -> Cell {
    let t = text.trim();
    if keyed {
        return set_cell(t).unwrap_or_else(|| Cell { text: t.to_string(), span: 1, spec: String::new() });
    }
    let multi = t.strip_prefix("\\multicolumn").and_then(|r| {
        let at = t.len() - r.len();
        let mut groups = Vec::new();
        let mut i = skip_ws(t, at);
        while groups.len() < 3 {
            let e = group_end(t, i).filter(|_| t[i..].starts_with('{'))?;
            groups.push(t[i + 1..e - 1].to_string());
            i = skip_ws(t, e);
        }
        (i == t.len()).then_some(groups)
    });
    match multi {
        Some(g) => Cell { span: g[0].trim().parse().unwrap_or(1), spec: g[1].clone(), text: g[2].clone() },
        None => Cell { text: t.to_string(), span: 1, spec: String::new() },
    }
}

/// `\SetCell[c=n]{spec} text` (the `[…]` holding at most `c`) as a cell spanning `n` columns.
fn set_cell(t: &str) -> Option<Cell> {
    let r = t.strip_prefix("\\SetCell")?;
    let at = skip_ws(t, t.len() - r.len());
    let mut span = 1;
    let mut i = at;
    if t[i..].starts_with('[') {
        let e = group_end(t, i)?;
        for (a, b) in top_items(&t[i + 1..e - 1]) {
            match key_value(&t[i + 1 + a..i + 1 + b]) {
                ("c", Some((n, _))) => span = n.trim().parse().ok().filter(|&n| n >= 1)?,
                _ => return None,
            }
        }
        i = skip_ws(t, e);
    }
    let e = group_end(t, i).filter(|_| t[i..].starts_with('{'))?;
    let spec = t[i + 1..e - 1].to_string();
    // a cell spec of `1` and none at all are the same cell
    (span > 1 || !spec.trim().is_empty()).then(|| Cell { text: t[e..].trim_start().to_string(), span, spec })
}

fn cell_text(c: &Cell, keyed: bool) -> String {
    match (c.span > 1 || !c.spec.is_empty(), keyed) {
        (false, _) => c.text.clone(),
        (true, false) => format!("\\multicolumn{{{}}}{{{}}}{{{}}}", c.span, c.spec, c.text),
        (true, true) => {
            let n = if c.span > 1 { format!("[c={}]", c.span) } else { String::new() };
            // tabularray's rules are keys of their own: an array spec's `|` has no place here
            format!("\\SetCell{n}{{{}}} {}", c.spec.replace('|', "").trim(), c.text)
        }
    }
}

/// A table's `\begin` (`text` from it): its name, the inner bytes of its braced arguments (the
/// spec last, a width before it), its `[pos]`, and where its head ends.
fn head(s: &str) -> Option<(String, Vec<Span>, Option<String>, usize)> {
    let name_end = group_end(s, "\\begin".len())?;
    let env = s["\\begin{".len()..name_end - 1].to_string();
    let (mut groups, mut pos, mut i) = (Vec::new(), None, name_end);
    loop {
        let j = skip_ws(s, i);
        match s[j..].chars().next() {
            Some('{') if groups.len() < 2 => {
                let e = group_end(s, j)?;
                groups.push((j + 1, e - 1));
                i = e;
            }
            Some('[') if pos.is_none() => {
                let e = group_end(s, j)?;
                pos = Some(s[j + 1..e - 1].to_string());
                i = e;
            }
            _ => break,
        }
        // a table's spec is its last braced argument: one, or two after a width
        if groups.len() == 2 || (groups.len() == 1 && !env.ends_with('*') && !env.ends_with('x')) {
            break;
        }
    }
    Some((env, groups, pos, i))
}

/// The widths a table writes (`text` from its `\begin`): its own (`tabularx`'s), and each column
/// with the bytes of its argument (`p{3cm}`'s `3cm`), all in `text`.
pub fn widths(text: &str) -> Option<(Option<Span>, Vec<Spanned>)> {
    let (_, mut groups, _, _) = head(text)?;
    let (mut a, mut b) = groups.pop()?;
    // a key-list spec: its `colspec` value; none written, no widths
    if let Some((inner, colspec)) = inner_spec(&text[a..b], &|_| false) {
        if inner.implied.is_some() {
            return Some((None, Vec::new()));
        }
        (a, b) = (a + inner.before.len(), a + inner.before.len() + colspec.len());
    }
    let cols =
        spec_at(&text[a..b]).0.into_iter().map(|(c, at, (x, y))| (c, at.map(|(p, q)| (a + p, a + q)), (a + x, a + y)));
    Some((groups.pop(), cols.collect()))
}

/// The items of a key list at its top level (commas in groups belong to their item), as byte ranges.
pub(super) fn top_items(s: &str) -> Vec<Span> {
    let (mut out, mut from, mut i) = (Vec::new(), 0, 0);
    while i < s.len() {
        match s.as_bytes()[i] {
            b'{' | b'[' => i = group_end(s, i).unwrap_or(s.len()),
            b'\\' => i += 2,
            b',' => {
                out.push((from, i));
                from = i + 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    out.push((from, s.len()));
    out.into_iter().filter(|&(a, b)| !s[a..b].trim().is_empty()).collect()
}

/// An item's key and value (`key = {v}` gives `v` unbraced), the value's bytes in the item.
pub(super) fn key_value(item: &str) -> (&str, Option<(&str, Span)>) {
    let mut i = 0;
    while i < item.len() {
        match item.as_bytes()[i] {
            b'{' | b'[' => i = group_end(item, i).unwrap_or(item.len()),
            b'\\' => i += 2,
            b'=' => {
                let lead = item[i + 1..].len() - item[i + 1..].trim_start().len();
                // `key= ` has no value yet: the empty text behind the sign
                let mut b = item.trim_end().len().max(i + 1);
                let mut a = (i + 1 + lead).min(b);
                if item[a..b].starts_with('{') && group_end(item, a) == Some(b) {
                    (a, b) = (a + 1, b - 1);
                }
                return (item[..i].trim(), Some((&item[a..b], (a, b))));
            }
            _ => i += 1,
        }
    }
    (item.trim(), None)
}

/// A spec written as keys, as tabularray reads it (`\__tblr_parse_table_spec:n`): its first item has a value
/// or names a key (`is_key`), else it is a column spec. The text around its `colspec` value, and that value.
pub(super) fn inner_spec(spec: &str, is_key: &dyn Fn(&str) -> bool) -> Option<(Inner, String)> {
    let items = top_items(spec);
    let &(a, b) = items.first()?;
    let (name, value) = key_value(&spec[a..b]);
    let name = &name[..name.find(['{', '[']).unwrap_or(name.len())];
    if value.is_none() && !is_key(name) {
        return None;
    }
    for (a, b) in items {
        if let (key, Some((v, (x, y)))) = key_value(&spec[a..b])
            && key == "colspec"
        {
            let inner = Inner { before: spec[..a + x].into(), after: spec[a + y..].into(), implied: None };
            return Some((inner, v.to_string()));
        }
    }
    let sep = if spec.trim().is_empty() { "" } else { ", " };
    let before = format!("{}{sep}colspec={{", spec.trim_end());
    Some((Inner { before, after: "}".into(), implied: Some(spec.into()) }, String::new()))
}

/// The table's spec as written: a key list's `colspec` in its keys.
fn spec_written(t: &Table) -> String {
    let own = spec_text(&t.cols, &t.seps);
    match &t.inner {
        None => own,
        Some(Inner { implied: Some(spec), .. })
            if t.cols.iter().all(|c| *c == Col::implied()) && own.chars().all(|c| c == 'Q') =>
        {
            spec.clone()
        }
        Some(i) => format!("{}{own}{}", i.before, i.after),
    }
}

impl Col {
    /// tabularray's default column, what a spec without `colspec` has.
    fn implied() -> Col {
        Col { align: "Q".into(), ..Col::default() }
    }
}

/// The table at `text[start..end]` (from `\begin` to past `\end`), its spec read as columns.
#[cfg(test)]
pub fn parse(text: &str) -> Option<Table> {
    parse_with(text, &|_| false)
}

/// [`parse`], a spec whose first item `is_key` read as a key list.
pub fn parse_with(text: &str, is_key: &dyn Fn(&str) -> bool) -> Option<Table> {
    let s = text;
    let (env, groups, pos, i) = head(s)?;
    let mut groups: Vec<String> = groups.into_iter().map(|(a, b)| s[a..b].to_string()).collect();
    let spec = groups.pop()?;
    let width = groups.pop();
    let (inner, spec) = match inner_spec(&spec, is_key) {
        Some((inner, colspec)) => (Some(inner), colspec),
        None => (None, spec),
    };
    let (cols, seps) = parse_spec(&spec);
    let end_at = s.rfind("\\end{").filter(|&end| end >= i)?;
    // rows or rules on the `\begin` line are the body's: only a comment there is the head's
    let first = skip_ws(s, i);
    let inline = first < end_at && !s[first..].starts_with(['%', '\n', '\r']);
    let line_end = if inline { first } else { s[i..end_at].find('\n').map_or(end_at, |n| i + n) };
    let head_tail = if inline { String::new() } else { s[i..line_end].to_string() };
    let end_indent: String = s[..end_at].rsplit('\n').next().unwrap_or("").to_string();
    let end_indent = if end_indent.trim().is_empty() { end_indent } else { String::new() };
    let from = if inline { first } else { (line_end + 1).min(end_at) };
    let body = &s[from..end_at - end_indent.len()];
    let mut t = Table { env, width, pos, cols, seps, head_tail, end_indent, inner, ..Default::default() };
    body_rows(body, &mut t);
    if inline {
        let next = body.lines().skip(1).find(|l| !l.trim().is_empty());
        t.style.indent = next.map_or("  ", |l| &l[..l.len() - l.trim_start().len()]).to_string();
    }
    if t.inner.as_ref().is_some_and(|i| i.implied.is_some()) {
        let n = t.rows.iter().map(|r| r.cells.iter().map(|c| c.span.max(1)).sum::<usize>()).max().unwrap_or(1);
        (t.cols, t.seps) = (vec![Col::implied(); n], vec![String::new(); n + 1]);
    }
    Some(t)
}

/// The length of the row end (`\\` or `\tabularnewline`) opening `s`, 0 where none does.
fn row_end(s: &str) -> usize {
    match s.strip_prefix("\\tabularnewline") {
        _ if s.starts_with("\\\\") => 2,
        Some(r) if !r.starts_with(|c: char| c.is_ascii_alphabetic()) => s.len() - r.len(),
        _ => 0,
    }
}

/// The length of the `\verb` (or `\verb*`) text opening `s`, up to its closing delimiter on the line, 0 where none does.
fn verb_len(s: &str) -> usize {
    let Some(r) = s.strip_prefix("\\verb") else { return 0 };
    let r2 = r.strip_prefix('*').unwrap_or(r);
    let Some(d) = r2.chars().next().filter(|c| !c.is_ascii_alphabetic() && !c.is_whitespace()) else { return 0 };
    let body = &r2[d.len_utf8()..];
    match body.find([d, '\n']) {
        Some(k) if body[k..].starts_with(d) => s.len() - body.len() + k + d.len_utf8(),
        _ => 0,
    }
}

/// Splits the body into rows at `\\`, cells at `&`, outside groups.
fn body_rows(b: &str, t: &mut Table) {
    let keyed = t.inner.is_some();
    let mut row = Row::default();
    let (mut cur, mut cells) = (String::new(), Vec::<String>::new());
    let (mut row_start, mut i, mut line_has_row) = (None::<usize>, 0, false);
    let mut indent = None;
    let mut seen_inline = false;
    while i < b.len() {
        let rest = &b[i..];
        let empty = cells.is_empty() && cur.trim().is_empty();
        if empty {
            if rest.starts_with(['\n']) {
                line_has_row = false;
                cur.clear();
                i += 1;
                continue;
            }
            if rest.starts_with([' ', '\t']) {
                cur.push_str(&rest[..1]);
                i += 1;
                continue;
            }
            if let Some(n) =
                rule_at(rest).or_else(|| rest.starts_with('%').then(|| rest.find('\n').unwrap_or(rest.len())))
            {
                if !line_has_row && indent.is_none() {
                    indent = Some(cur.clone());
                }
                if line_has_row && row.before.is_empty() && !rest.starts_with('%') {
                    row.inline = true;
                    seen_inline = true;
                }
                row.before.push(rest[..n].to_string());
                cur.clear();
                i += n;
                continue;
            }
        }
        if row_start.is_none() {
            if indent.is_none() && !line_has_row {
                indent = Some(cur.clone());
            }
            // a row opening with an empty cell (under a `\multirow`) keeps its spaces past the indent
            let extra = match rest.starts_with('&') {
                true => cur.len().saturating_sub(indent.as_ref().map_or(0, String::len)),
                false => 0,
            };
            cur.clear();
            row_start = Some(i - extra);
        }
        let c = rest.chars().next().unwrap_or(' ');
        let nested = rest.strip_prefix("\\begin{").and_then(|r| extent(b, i, r.split('}').next()?));
        match c {
            '{' => {
                let e = group_end(b, i).unwrap_or(b.len());
                cur.push_str(&b[i..e]);
                i = e;
            }
            '&' => {
                cells.push(std::mem::take(&mut cur));
                i += 1;
            }
            '%' => {
                let e = rest.find('\n').map_or(b.len(), |n| i + n + 1);
                cur.push_str(&b[i..e]);
                i = e;
            }
            '\\' if row_end(rest) > 0 => {
                let mut e = i + row_end(rest);
                if b[e..].starts_with('*') {
                    e += 1;
                }
                let k = skip_ws(b, e);
                if b[k..].starts_with('[') {
                    e = group_end(b, k).unwrap_or(e);
                }
                cells.push(std::mem::take(&mut cur));
                row.end = b[i..e].to_string();
                let k = skip_ws(b, e);
                if b[k..].starts_with('%') {
                    let ce = b[k..].find('\n').map_or(b.len(), |n| k + n);
                    row.comment = b[k..ce].to_string();
                    e = ce;
                }
                row.raw = b[row_start.take().unwrap_or(i)..e].to_string();
                row.cells = spans(cells.drain(..).map(|c| cell(&c, keyed)).collect(), keyed);
                t.rows.push(std::mem::take(&mut row));
                line_has_row = true;
                i = e;
            }
            // A nested environment (a tabular in a cell) holds its own `&` and `\\`, as a group does:
            // its own alignment takes them (tex.web § 789: an entry ends at its own `&` only).
            '\\' if nested.is_some() => {
                let e = nested.map_or(i + 1, |(_, e)| e);
                cur.push_str(&b[i..e]);
                i = e;
            }
            // `\verb|x&y|` is one piece: its text is no cell or row end
            '\\' if verb_len(rest) > 0 => {
                let n = verb_len(rest);
                cur.push_str(&rest[..n]);
                i += n;
            }
            '\\' => {
                let n = 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
                cur.push_str(&rest[..n]);
                i += n;
            }
            _ => {
                cur.push(c);
                i += c.len_utf8();
            }
        }
    }
    if !cells.is_empty() || !cur.trim().is_empty() {
        cells.push(cur);
        row.raw = b[row_start.unwrap_or(0)..].trim_end().to_string();
        row.cells = spans(cells.into_iter().map(|c| cell(&c, keyed)).collect(), keyed);
        t.rows.push(row);
    } else {
        t.after_inline = row.inline;
        t.after = row.before;
    }
    t.style.indent = indent.unwrap_or_default();
    t.style.inline_rules = seen_inline;
    t.style.spaced = t.rows.iter().any(|r| r.raw.contains(" & ")) || !t.rows.iter().any(|r| r.raw.contains('&'));
    t.style.aligned = aligned(&t.rows);
}

/// A tabularray row's cells with the empty ones a `\SetCell[c=n]` covers taken into it; a covered cell
/// with text keeps its place (tabularray hides it, the dialog shows it).
fn spans(cells: Vec<Cell>, keyed: bool) -> Vec<Cell> {
    if !keyed {
        return cells;
    }
    let mut out: Vec<Cell> = Vec::new();
    let mut cover = 0;
    for c in cells {
        if cover > 0 && c.text.is_empty() && c.span == 1 && c.spec.is_empty() {
            cover -= 1;
            continue;
        }
        if cover > 0
            && let Some(last) = out.last_mut()
        {
            // text under a span: the span shrinks to what is free
            last.span -= cover;
        }
        cover = c.span - 1;
        out.push(c);
    }
    if cover > 0
        && let Some(last) = out.last_mut()
    {
        last.span -= cover;
    }
    out
}

/// Whether the rows pad their cells so the `&`s line up.
fn aligned(rows: &[Row]) -> bool {
    let amps = |r: &Row| -> Option<Vec<usize>> {
        (r.cells.iter().all(|c| c.span == 1) && !r.raw.contains('\n'))
            .then(|| r.raw.char_indices().filter(|(_, c)| *c == '&').map(|(k, _)| r.raw[..k].chars().count()).collect())
    };
    let all: Vec<Vec<usize>> = rows.iter().filter_map(amps).filter(|a| !a.is_empty()).collect();
    all.len() >= 2 && all.windows(2).all(|w| w[0] == w[1]) && rows.iter().any(|r| r.raw.contains("  &"))
}

/// The row's text: its own while its cells are as it has them.
fn row_text(r: &Row, widths: &[usize], style: &Style, keyed: bool) -> String {
    if !r.raw.is_empty()
        && let Some(old) = parse_row(&r.raw, keyed)
        && old.cells == r.cells
        && old.end == r.end
        && old.comment == r.comment
    {
        return r.raw.clone();
    }
    let amp = if style.spaced { " & " } else { "&" };
    // the texts between `&`s: a tabularray span writes the cells it covers, empty
    let mut texts: Vec<(String, usize, bool)> = Vec::new();
    for c in &r.cells {
        match keyed {
            true => {
                texts.push((cell_text(c, keyed), 1, c.span == 1));
                texts.extend((1..c.span).map(|_| (String::new(), 1, false)));
            }
            false => texts.push((cell_text(c, keyed), c.span.max(1), c.span == 1)),
        }
    }
    let mut out = String::new();
    let mut col = 0;
    let n = texts.len();
    for (k, (text, cols, single)) in texts.iter().enumerate() {
        // an empty cell between two: `a & & b`, one space each side of the `&`s
        if text.is_empty() && !style.aligned && k > 0 && out.ends_with("& ") {
            out.pop();
        }
        out.push_str(text);
        if k + 1 < n {
            if style.aligned && *single {
                let w = widths.get(col).copied().unwrap_or(0);
                out.push_str(&" ".repeat(w.saturating_sub(text.chars().count())));
            }
            out.push_str(amp);
        }
        col += cols;
    }
    if !r.end.is_empty() {
        out.push_str(if style.spaced { " " } else { "" });
        out.push_str(&r.end);
    }
    if !r.comment.is_empty() {
        out.push(' ');
        out.push_str(&r.comment);
    }
    out
}

/// One row's text read back as a row, to tell an edited row from its text.
fn parse_row(raw: &str, keyed: bool) -> Option<Row> {
    let mut t = Table { inner: keyed.then(Inner::default), ..Table::default() };
    body_rows(raw, &mut t);
    (t.rows.len() == 1).then(|| t.rows.remove(0))
}

/// `row` with `\\` after it, before the comment its last line may hold.
fn ended(row: &str) -> String {
    let last = row.rfind('\n').map_or(0, |n| n + 1);
    let mut chars = row[last..].char_indices();
    let mut comment = None;
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => drop(chars.next()),
            '%' => {
                comment = Some(last + i);
                break;
            }
            _ => {}
        }
    }
    match comment {
        Some(at) if row[..at].trim().is_empty() => format!("{row}\n\\\\"),
        Some(at) => format!("{} \\\\ {}", row[..at].trim_end(), &row[at..]),
        None => format!("{row} \\\\"),
    }
}

/// The table's text, from `\begin` to past `\end`.
pub fn emit(t: &Table) -> String {
    let mut out = format!("\\begin{{{}}}", t.env);
    if let Some(w) = &t.width {
        out.push_str(&format!("{{{w}}}"));
    }
    if let Some(p) = &t.pos {
        out.push_str(&format!("[{p}]"));
    }
    out.push_str(&format!("{{{}}}{}", spec_written(t), t.head_tail));
    let ncols = t.cols.len();
    let mut widths = vec![0; ncols];
    for r in t.rows.iter().filter(|r| r.cells.iter().all(|c| c.span == 1)) {
        for (k, c) in r.cells.iter().enumerate().filter(|(k, _)| k + 1 < r.cells.len()) {
            if let Some(w) = widths.get_mut(k) {
                *w = (*w).max(c.text.chars().count());
            }
        }
    }
    let ind = &t.style.indent;
    let rules = |out: &mut String, items: &[String], inline: bool| {
        let inline = inline && items.iter().all(|r| !r.starts_with('%')) && !out.ends_with('\n');
        for r in items {
            if inline {
                out.push(' ');
            } else {
                out.push('\n');
                out.push_str(ind);
            }
            out.push_str(r);
        }
    };
    for (k, r) in t.rows.iter().enumerate() {
        rules(&mut out, &r.before, r.inline);
        out.push('\n');
        out.push_str(ind);
        let text = row_text(r, &widths, &t.style, t.inner.is_some());
        // what follows, a row or a rule, needs this one ended (tex.web § 785: `\noalign` only after `\cr`)
        let followed = k + 1 < t.rows.len() || t.after.iter().any(|a| !a.starts_with('%'));
        match r.end.is_empty() && followed {
            true => out.push_str(&ended(&text)),
            false => out.push_str(&text),
        }
    }
    rules(&mut out, &t.after, t.after_inline);
    out.push('\n');
    out.push_str(&t.end_indent);
    out.push_str(&format!("\\end{{{}}}", t.env));
    out
}

/// booktabs' rules for the table's: `\toprule` first, `\midrule` between,
/// `\bottomrule` last, `\cmidrule` for `\cline`; no vertical rules.
pub fn booktabs(t: &mut Table) {
    let n = t.rows.len();
    let map = |items: &mut Vec<String>, rule: &str| {
        let mut out: Vec<String> = Vec::new();
        let mut put = false;
        for it in items.drain(..) {
            if it.starts_with("\\hline")
                || it.starts_with("\\toprule")
                || it.starts_with("\\midrule")
                || it.starts_with("\\bottomrule")
            {
                if !put {
                    out.push(rule.to_string());
                    put = true;
                }
            } else if let Some(arg) = it.strip_prefix("\\cline") {
                out.push(format!("\\cmidrule(lr){arg}"));
            } else {
                out.push(it);
            }
        }
        *items = out;
    };
    for (k, r) in t.rows.iter_mut().enumerate() {
        map(&mut r.before, if k == 0 { "\\toprule" } else { "\\midrule" });
    }
    map(&mut t.after, "\\bottomrule");
    let has = |items: &[String], rule: &str| items.iter().any(|r| r == rule);
    if n > 0 && !has(&t.rows[0].before, "\\toprule") {
        t.rows[0].before.insert(0, "\\toprule".into());
    }
    if n > 1 && !t.rows[1..].iter().any(|r| has(&r.before, "\\midrule")) {
        t.rows[1].before.push("\\midrule".into());
        t.rows[1].inline = t.style.inline_rules;
    }
    if !has(&t.after, "\\bottomrule") {
        t.after.push("\\bottomrule".into());
    }
    for s in &mut t.seps {
        *s = s.replace('|', "");
    }
}

/// `tabularx` for a `tabular` with `X` columns (they need a width); whether it switched.
pub fn to_tabularx(t: &mut Table) -> bool {
    let switch = t.env == "tabular" && t.cols.iter().any(|c| c.align == "X");
    if switch {
        t.env = "tabularx".into();
        t.width = Some("\\linewidth".into());
    }
    switch
}

/// A number siunitx reads: digits, a decimal mark, an exponent, an uncertainty.
fn number(s: &str) -> Option<(usize, usize)> {
    let s = s.trim().trim_start_matches(['+', '-', '−']);
    let (mant, _) = s.split_once(['e', 'E']).map_or((s, ""), |(m, e)| (m, e));
    let mant = mant.split(['±']).next()?.trim();
    let (int, dec) = mant.split_once(['.', ',']).unwrap_or((mant, ""));
    let digits = |x: &str| x.chars().all(|c| c.is_ascii_digit());
    (!(int.is_empty() && dec.is_empty()) && digits(int) && digits(dec)).then_some((int.len().max(1), dec.len()))
}

/// The columns whose cells below a header are all numbers.
pub fn numeric_columns(t: &Table) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for k in 0..t.cols.len() {
        if !matches!(t.cols[k].align.as_str(), "l" | "c" | "r") {
            continue;
        }
        let (mut int, mut dec, mut nums, mut ok, mut header) = (0, 0, 0, true, true);
        for r in &t.rows {
            let Some(c) = at_col(r, k) else { continue };
            let text = c.text.trim();
            match number(text) {
                Some((i, d)) => {
                    (int, dec, nums, header) = (int.max(i), dec.max(d), nums + 1, false);
                }
                None if text.is_empty() || header => {}
                None => ok = false,
            }
        }
        if ok && nums > 0 {
            out.push((k, format!("table-format={int}.{dec}")));
        }
    }
    out
}

/// The cell starting at column `k`, if one does and spans only it.
fn at_col(r: &Row, k: usize) -> Option<&Cell> {
    let mut col = 0;
    for c in &r.cells {
        if col == k {
            return (c.span == 1).then_some(c);
        }
        col += c.span.max(1);
    }
    None
}

/// siunitx `S` columns for the numeric ones; a text cell in them is braced.
pub fn siunitx(t: &mut Table) -> bool {
    let cols = numeric_columns(t);
    for (k, format) in &cols {
        t.cols[*k].align = "S".into();
        t.cols[*k].arg = format.clone();
        t.cols[*k].package = Some("siunitx".into());
    }
    protect_s(t);
    !cols.is_empty()
}

/// Braces the text cells of the S columns (a header `Score`): siunitx reads every other cell as a number.
pub fn protect_s(t: &mut Table) {
    for r in &mut t.rows {
        let mut col = 0;
        for c in &mut r.cells {
            let text = c.text.trim();
            let s = t.cols.get(col).is_some_and(|k| k.align == "S");
            if s && c.span == 1 && !text.is_empty() && number(text).is_none() && !text.starts_with('{') {
                c.text = format!("{{{text}}}");
            }
            col += c.span.max(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAPER: &str = "\\begin{tabular}{lc}\n    Method & Score \\\\ \\hline\n    Ours     & 0.92  \\\\\n    Baseline & 1.5   \\\\\n  \\end{tabular}";

    /// Blanks and comments may stand before an argument: `p {3cm}` is one column with its width.
    /// A spec is read from any text the cursor is in: a repeat of billions took all memory, a deep one the stack.
    #[test]
    fn a_spec_past_every_table_is_read_in_bounded_work() {
        for spec in ["c*{4000000000}{c}", "c*{4000000000}{|}", "c*{99999}{*{99999}{*{99999}{c}}}"] {
            assert_eq!(spec_at(spec).0.len(), 1, "{spec}");
        }
        assert_eq!(spec_at("*{3}{*{2}{c}}l").0.len(), 7);
        let deep = "*{1}{".repeat(20_000) + "c" + &"}".repeat(20_000);
        assert!(spec_at(&deep).0.is_empty());
    }

    #[test]
    fn a_blank_before_a_column_argument_is_skipped() {
        let spec = "l >{x} p {3cm} @ {} *{2} {c}";
        let cols = spec_at(spec).0;
        let got: Vec<_> =
            cols.iter().map(|(c, at, _)| (c.align.as_str(), c.arg.as_str(), at.map(|(a, b)| &spec[a..b]))).collect();
        assert_eq!(got, [("l", "", None), ("p", "3cm", Some("3cm")), ("c", "", None), ("c", "", None)]);
    }

    /// pdflatex stops at a rule or a row behind a row without `\\` ("Misplaced \noalign").
    #[test]
    fn an_unended_last_row_is_ended_before_what_follows() {
        let mut t = parse("\\begin{tabular}{ll}\n a & b \\\\\n c & d\n\\end{tabular}").unwrap();
        booktabs(&mut t);
        assert!(emit(&t).contains("c & d \\\\\n \\bottomrule"), "{}", emit(&t));
        let mut t = parse("\\begin{tabular}{ll}\n a & b % x\n\\end{tabular}").unwrap();
        booktabs(&mut t);
        assert!(emit(&t).contains("a & b \\\\ % x\n"), "{}", emit(&t));
        let mut t = parse("\\begin{tabular}{l}\n a\n\\end{tabular}").unwrap();
        t.rows.push(t.rows[0].clone());
        assert!(emit(&t).contains("a \\\\\n a\n"), "{}", emit(&t));
    }

    /// Rows on the `\begin` line were taken for the line's comment: the dialog showed none of them.
    #[test]
    fn rows_on_the_begin_line_are_rows() {
        let mut t = parse("\\begin{tabular}{ll} a & b \\\\ c & d \\end{tabular}").unwrap();
        assert_eq!(t.rows.len(), 2);
        booktabs(&mut t);
        let want = "\\begin{tabular}{ll}\n  \\toprule\n  a & b \\\\\n  \\midrule\n  c & d \\\\\n  \\bottomrule\n\\end{tabular}";
        assert_eq!(emit(&t), want);
        let t = parse("\\begin{tabular}{ll} a & b \\\\\n  c & d \\\\\n\\end{tabular}").unwrap();
        assert_eq!((t.rows.len(), t.style.indent.as_str()), (2, "  "));
    }

    #[test]
    fn a_table_round_trips_its_text() {
        let cases = [
            PAPER,
            "\\begin{tabular}{|l|r|}\n  \\hline\n  a & b \\\\\n  \\hline\n  c & d \\\\\n  \\hline\n\\end{tabular}",
            "\\begin{tabular*}{\\linewidth}[t]{@{}l@{\\extracolsep{\\fill}}S[table-format=1.2]@{}} % note\n\\toprule\nx & {y} \\\\ % head\n\\midrule\n\\multicolumn{2}{c}{both} \\\\[2pt]\na\\&b & {1 & 2} \\\\\n% a full-line comment\nlast & 1 \\\\\n\\bottomrule\n\\end{tabular*}",
        ];
        for c in cases {
            let t = parse(c).unwrap();
            assert_eq!(emit(&t), c, "{t:#?}");
        }
    }

    /// A longtable's marks stand between rows and take no argument, so a "continued" head after
    /// `\\endfirsthead` is one wide cell. Before, the mark was the cell's text and the span was lost.
    #[test]
    fn a_span_after_a_longtable_mark_is_a_wide_cell() {
        let s = "\\begin{longtable}{ll}\nA & B \\\\\n\\endfirsthead\n\\multicolumn{2}{c}{more} \\\\\n\\endhead\n{\\bf x} & y \\\\\n\\end{longtable}";
        let t = parse(s).unwrap();
        assert_eq!((t.rows[1].before.join(" "), t.rows[1].cells[0].span), ("\\endfirsthead".into(), 2));
        assert_eq!((t.rows[2].before.join(" "), t.rows[2].cells[0].text.as_str()), ("\\endhead".into(), "{\\bf x}"));
        assert_eq!(emit(&t), s);
    }

    /// Pins the table dialog splitting `\begin{tabular}{c}in1 \\ in2\end{tabular}` into two outer rows, so any edit in
    /// the dialog rewrote the nested table broken.
    #[test]
    fn a_nested_tabular_is_one_cell() {
        let src = "\\begin{tabular}{lll}\n\\multirow{2}{*}{a} & b & \\begin{tabular}{@{}c@{}}in1 \\\\ in2\\end{tabular} \\\\\n & c & d \\\\\n\\end{tabular}";
        let t = parse(src).unwrap();
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.rows[0].cells[2].text, "\\begin{tabular}{@{}c@{}}in1 \\\\ in2\\end{tabular}");
        assert_eq!(emit(&t), src);
        // a `\begin` without its `\end` stays text, the rows after it are read as before
        let open = parse("\\begin{tabular}{ll}\na & \\begin{x} \\\\\nc & d \\\\\n\\end{tabular}").unwrap();
        assert_eq!(open.rows.len(), 2);
    }

    /// Pins the dialog showing the raw `\SetCell[c=2]{c} Both` as text in the first cell and an empty one beside it.
    #[test]
    fn a_tabularray_span_is_a_merged_cell() {
        let src = "\\begin{tblr}{colspec={lrc}, hlines}\n\\SetCell[c=2]{c} Both & & x \\\\\n\\SetCell[r=2]{l} a & 1 & y \\\\\n\\end{tblr}";
        let t = parse_with(src, &|k| k == "hlines").unwrap();
        let first = &t.rows[0].cells;
        assert_eq!((first.len(), first[0].span, first[0].spec.as_str(), first[0].text.as_str()), (2, 2, "c", "Both"));
        assert_eq!(t.rows[1].cells[0].text, "\\SetCell[r=2]{l} a");
        assert_eq!(emit(&t), src);
        // split in the dialog: two plain cells, written as such
        let mut s = t.clone();
        s.rows[0].cells = vec![cell("Both", false), cell("", false), cell("x", false)];
        assert!(emit(&s).contains("\nBoth & & x \\\\\n"), "{}", emit(&s));
        // merged in the dialog: a span with the array spec's rules dropped
        s.rows[1].cells = vec![Cell { text: "a".into(), span: 2, spec: "|l|".into() }, cell("y", false)];
        assert!(emit(&s).contains("\n\\SetCell[c=2]{l} a & & y \\\\\n"), "{}", emit(&s));
    }

    #[test]
    fn cells_split_outside_groups_and_comments() {
        let t = parse("\\begin{tabular}{ll}\n{a & b} & c % x & y\n\\\\ \\multicolumn{2}{|c|}{m}\\\\\n\\end{tabular}")
            .unwrap();
        assert_eq!(t.rows[0].cells.len(), 2);
        assert_eq!(t.rows[0].cells[0].text, "{a & b}");
        assert_eq!((t.rows[1].cells[0].span, t.rows[1].cells[0].spec.as_str()), (2, "|c|"));
    }

    /// `\verb|x&y|` holds a raw `&`: it is text of its cell, as TeX reads it (the bug split the cell there).
    #[test]
    fn verb_text_is_no_cell_break() {
        let t = parse("\\begin{tabular}{ll}\n\\verb|x&y| & \\verb*+a\\\\b+ \\\\\n\\end{tabular}").unwrap();
        assert_eq!(t.rows.len(), 1);
        assert_eq!(t.rows[0].cells.len(), 2);
        assert_eq!(t.rows[0].cells[0].text, "\\verb|x&y|");
        assert_eq!(t.rows[0].cells[1].text.trim(), "\\verb*+a\\\\b+");
    }

    #[test]
    fn edited_rows_follow_the_style() {
        let mut t = parse(PAPER).unwrap();
        t.rows[1].cells[1].text = "0.95".into();
        t.rows.push(Row {
            cells: vec![
                Cell { text: "New".into(), span: 1, spec: String::new() },
                Cell { text: "2".into(), span: 1, spec: String::new() },
            ],
            end: "\\\\".into(),
            ..Default::default()
        });
        let out = emit(&t);
        assert!(out.contains("    Ours & 0.95 \\\\\n    Baseline & 1.5   \\\\\n    New & 2 \\\\\n"), "{out}");
    }

    #[test]
    fn booktabs_and_siunitx_rewrite_rules_and_columns() {
        let mut t = parse("\\begin{tabular}{|l|c|}\n\\hline\nMethod & Score \\\\ \\hline\\hline\nOurs & 0.92 \\\\ \\cline{1-2}\nBase & 11.5 \\\\\n\\hline\n\\end{tabular}").unwrap();
        booktabs(&mut t);
        assert!(siunitx(&mut t));
        let out = emit(&t);
        assert_eq!(
            out,
            "\\begin{tabular}{lS[table-format=2.2]}\n\\toprule\nMethod & {Score} \\\\ \\midrule\nOurs & 0.92 \\\\ \\cmidrule(lr){1-2}\nBase & 11.5 \\\\\n\\bottomrule\n\\end{tabular}"
        );
    }

    #[test]
    fn x_columns_switch_to_tabularx_and_multirow_cells_round_trip() {
        let mut t = parse("\\begin{tabular}{lX}\n\\multirow{2}{*}{a} & b \\\\\n & c \\\\\n\\end{tabular}").unwrap();
        assert_eq!(t.rows[0].cells[0].text, "\\multirow{2}{*}{a}");
        assert!(to_tabularx(&mut t) && !to_tabularx(&mut t));
        assert_eq!(
            emit(&t),
            "\\begin{tabularx}{\\linewidth}{lX}\n\\multirow{2}{*}{a} & b \\\\\n & c \\\\\n\\end{tabularx}"
        );
    }

    #[test]
    fn specs_expand_and_keep_their_parts() {
        let (cols, seps) = parse_spec("*{2}{c|}>{\\bfseries}p{3cm}<{x}S[table-format=1.2]");
        assert_eq!(cols.len(), 4);
        assert_eq!(spec_text(&cols, &seps), "c|c|>{\\bfseries}p{3cm}<{x}S[table-format=1.2]");
    }

    /// The widths a column-width drag rewrites: each `p`/`m`/`b` argument's bytes, an
    /// expression whole, a repeat's one shared argument, `tabularx`'s own width; an `X`, an `S`
    /// option list and an inner table's spec have none. Pins the spans the PDF handles write.
    #[test]
    fn widths_are_the_bytes_a_drag_rewrites() {
        fn at(t: &str) -> (Option<&str>, Vec<(String, Option<&str>)>) {
            let (own, cols) = widths(t).unwrap();
            let span = |s: Option<Span>| s.map(|(a, b)| &t[a..b]);
            (span(own), cols.into_iter().map(|(c, s, _)| (c.align, span(s))).collect())
        }
        let nested =
            "\\begin{tabular}{lp{3.26cm}|p{2cm}}\na & b & \\begin{tabular}{p{1cm}}x\\end{tabular}\\\\\n\\end{tabular}";
        assert_eq!(at(nested).1, [("l".into(), None), ("p".into(), Some("3.26cm")), ("p".into(), Some("2cm"))]);
        let expr = "\\begin{tabular} [t] {>{\\raggedright}p{\\dimexpr 0.3\\linewidth-2\\tabcolsep}m{1in}S[table-format=1.2]}\\end{tabular}";
        assert_eq!(
            at(expr).1,
            [
                ("p".into(), Some("\\dimexpr 0.3\\linewidth-2\\tabcolsep")),
                ("m".into(), Some("1in")),
                ("S".into(), None)
            ]
        );
        let (own, cols) = at("\\begin{tabularx}{.9\\linewidth}{*{2}{b{1cm}}X}\\end{tabularx}");
        assert_eq!(own, Some(".9\\linewidth"));
        assert_eq!(cols, [("b".into(), Some("1cm")), ("b".into(), Some("1cm")), ("X".into(), None)]);
        // the repeat's columns point at one argument
        let t = "\\begin{tabular}{*{2}{p{1cm}}}\\end{tabular}";
        let (_, cols) = widths(t).unwrap();
        assert_eq!(cols[0].1, cols[1].1);
        // a mutation: an unclosed spec has no widths past the break, and nothing panics
        assert!(widths("\\begin{tabular}{p{1cm").is_none_or(|(_, c)| c.is_empty()));
    }

    /// Each column's `>{…}` groups, letter and width, what an alignment change in the PDF rewrites
    /// (a paragraph's `\raggedleft` lives in its `>{…}`): no `<{…}` or rule around it, a repeat's
    /// columns the one spec inside. Pins the spans the PDF's column layer writes into.
    #[test]
    fn column_specs_are_the_bytes_an_alignment_change_rewrites() {
        let specs = |t: &str| -> Vec<String> {
            widths(t).unwrap().1.into_iter().map(|(_, _, (a, b))| t[a..b].to_string()).collect()
        };
        assert_eq!(
            specs("\\begin{tabular}{|l|>{\\bfseries}c<{x}|p{2cm}@{}r}\\end{tabular}"),
            ["l", ">{\\bfseries}c", "p{2cm}", "r"]
        );
        assert_eq!(
            specs("\\begin{tabular}{>{\\raggedleft\\arraybackslash} >{x}p{1cm}l}\\end{tabular}"),
            [">{\\raggedleft\\arraybackslash} >{x}p{1cm}", "l"]
        );
        assert_eq!(specs("\\begin{tabular}{*{2}{m{1cm}}l}\\end{tabular}"), ["m{1cm}", "m{1cm}", "l"]);
    }

    /// Pins the second and third group being read as columns named `{`.
    #[test]
    fn a_column_keeps_all_its_braced_arguments() {
        for (spec, n) in [("lw{c}{3cm}r", 3), ("lD{.}{,}{2}r", 3), ("W{r}{2cm}|c", 2)] {
            let (cols, seps) = parse_spec(spec);
            assert_eq!(cols.len(), n, "{spec}: {cols:?}");
            assert_eq!(spec_text(&cols, &seps), spec);
        }
    }

    /// Pins a table whose rows end so reading as one row of 3 cells, and the dialog writing it back misaligned.
    #[test]
    fn tabularnewline_ends_a_row() {
        let src = "\\begin{tabular}{ll}\na & b \\tabularnewline\nc & d \\tabularnewline\n\\end{tabular}";
        let t = parse(src).unwrap();
        assert_eq!(t.rows.iter().map(|r| r.cells.len()).collect::<Vec<_>>(), [2, 2]);
        assert_eq!(emit(&t), src);
        assert_eq!(parse("\\begin{tabular}{l}\na \\tabularnewlinex\n\\end{tabular}").unwrap().rows.len(), 1);
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// A table half typed, or its spec, parses or does not, at any caret.
    #[test]
    fn no_table_under_edit_is_too_broken() {
        const OWN: [&str; 34] = [
            "\\begin{tabular}",
            "\\end{tabular}",
            "\\begin{tblr}",
            "\\end{tblr}",
            "{",
            "}",
            "[",
            "]",
            "(",
            ")",
            "l",
            "c",
            "p",
            "*",
            "@",
            ">",
            "|",
            "&",
            "\\\\",
            "\\",
            "%",
            "\\hline",
            "\\multicolumn",
            "\\cmidrule",
            "\\verb",
            "\\verb|",
            "=",
            ",",
            "colspec",
            "\\tabularnewline",
            "$",
            "\\toprule",
            "S",
            "[t]",
        ];
        let is_key = |k: &str| k == "colspec";
        for text in crate::util::broken(&OWN, 14, 4000) {
            parse_spec(&text);
            widths(&text);
            top_items(&text);
            key_value(&text);
            inner_spec(&text, &is_key);
            for head in ["", "\\begin{tabular}{lc}", "\\begin{tblr}{"] {
                let table = format!("{head}{text}\\end{{tabular}}");
                if let Some(mut t) = parse_with(&table, &is_key) {
                    numeric_columns(&t);
                    booktabs(&mut t);
                    siunitx(&mut t);
                    protect_s(&mut t);
                    to_tabularx(&mut t);
                    emit(&t);
                }
                parse(&format!("{head}{text}"));
            }
            for at in 0..=text.len() + 1 {
                extent(&text, at, "tabular");
                group_end(&text, at);
            }
        }
    }
}
