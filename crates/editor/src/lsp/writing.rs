//! Writes the document's own commands into a widget's inserted text: a body that
//! stands as prose becomes its command (`\model` for `TinyNet`). Only inserted
//! text changes. A call written twice gets a note to extract it.
//!
//! An occurrence is rewritten only when plain characters lead back from it to a
//! character the run typeset as word prose on every path (not math, code, verbatim),
//! and the command's one definition ran before it. Arguments the run never typesets
//! (`\label`, `\href`'s URL) therefore stay as they are.
//! Named assumption: a call that typesets its argument unchanged typesets a command
//! expanding to it the same way (`conventions.writing.macros`, off by default).

use super::snapshot::Edit;
use crate::analysis::facts::Definition;
use crate::analysis::machine::Analysis;
use crate::engine::tex::{FileId, Span};
use crate::text::Text;

/// Argument-less document commands whose body can stand for them, longest body first.
/// Only names with one definition, made on every path in the document's own text
/// and still in force at the run's end.
pub(super) fn own_macros(a: &Analysis) -> Vec<(String, String, &Definition)> {
    let mut count: crate::fixed::HashMap<_, u32> = Default::default();
    for d in &a.facts.defs {
        *count.entry(d.name).or_default() += 1;
    }
    let mut out: Vec<(String, String, &Definition)> = Vec::new();
    for d in &a.facts.defs {
        // cheap tests first
        let Some(m) = d.mac.as_ref().filter(|m| m.arity() == 0 && d.depth == 0) else { continue };
        let name = a.interner.name(d.name);
        let in_force = a.env.meaning(d.name).as_macro().is_some_and(|f| f.replacement_text == m.replacement_text);
        let own = d.context.is_empty() && a.project_file(d.span.file);
        let once = count[&d.name] == 1 && d.certain && d.stated;
        if !own || !once || !in_force || !name.bytes().all(|c| c.is_ascii_alphabetic()) {
            continue;
        }
        let body = written(&spelled(a, &m.replacement_text));
        // a body of one command is an alias, not text
        let alias = body.starts_with('\\') && body[1..].bytes().all(|c| c.is_ascii_alphabetic());
        if body.chars().count() < 2 || body != body.trim() || body.contains(['#', '%']) || alias || !balanced(&body) {
            continue;
        }
        out.push((name.to_string(), body, d));
    }
    out.sort_by_key(|(_, b, _)| std::cmp::Reverse(b.len()));
    out
}

/// The text of `tokens` with every character as itself, never `^^X`. An engine that reads bytes holds a letter
/// beyond ASCII as its UTF-8 bytes, one character each: they are that letter again.
fn spelled(a: &Analysis, tokens: &[crate::engine::tex::Token]) -> String {
    use crate::engine::tex::Shows;
    let text = crate::engine::tex::detokenize_shown(tokens, &a.interner, Shows::All);
    let bytes: Option<Vec<u8>> = text.chars().map(|c| u8::try_from(c).ok()).collect();
    bytes.and_then(|bytes| String::from_utf8(bytes).ok()).unwrap_or(text)
}

/// A detokenized body as a source writes it: `\mathbb {R}` becomes `\mathbb{R}`.
fn written(body: &str) -> String {
    let mut out = String::new();
    let mut word = false;
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        if c == ' ' && word && chars.peek().is_some_and(|n| !n.is_ascii_alphabetic()) {
            word = false;
            continue;
        }
        word = match c {
            '\\' => chars.peek().is_some_and(char::is_ascii_alphabetic),
            c if c.is_ascii_alphabetic() => word,
            _ => false,
        };
        out.push(c);
    }
    out
}

/// Whether the braces of `t` match, escaped ones left out.
pub(super) fn balanced(t: &str) -> bool {
    let (mut depth, mut escaped) = (0i32, false);
    for c in t.chars() {
        depth += match c {
            '{' if !escaped => 1,
            '}' if !escaped => -1,
            _ => 0,
        };
        escaped = c == '\\' && !escaped;
        if depth < 0 {
            return false;
        }
    }
    depth == 0
}

/// What decides a rewrite in one file: its typeset characters and the load tree.
struct Site<'a> {
    a: &'a Analysis,
    text: &'a Text,
    file: FileId,
    /// Per position of `file`: the prose character every run typeset there, else `None`.
    prose: crate::fixed::HashMap<Span, Option<char>>,
}

impl<'a> Site<'a> {
    fn new(a: &'a Analysis, text: &'a Text, file: FileId) -> Site<'a> {
        let sources = crate::linter::fix::Sources::default();
        let view = crate::linter::text::View::of(a, &sources);
        let mut prose: crate::fixed::HashMap<Span, Option<char>> = Default::default();
        for i in 0..view.len() {
            let Some(span) = view.span(i).filter(|s| s.file == file) else { continue };
            let c = view.char_at(i).filter(|_| view.is_word_prose(i) && view.certain(i));
            let e = prose.entry(span).or_insert(c);
            if *e != c {
                *e = None;
            }
        }
        Site { a, text, file, prose }
    }

    fn span(&self, offset: usize) -> Span {
        let p = self.text.pos(offset);
        Span { file: self.file, line: p.line, col: p.col }
    }

    /// A character that changes no state in running text: a letter of any script (inputenc's
    /// active ones typeset themselves), else one the run reads as itself and babel made no shorthand of.
    fn plain(&self, c: char) -> bool {
        use crate::engine::tex::Catcode;
        c.is_alphanumeric()
            || matches!(c, ' ' | '\n')
            || (matches!(self.a.catcodes.get(c), Catcode::Letter | Catcode::Other)
                && !self.a.defined(&format!("active@char{c}")))
    }

    /// The place of the prose character that plain text leads back to from `chars`
    /// (inserted, read backwards) and then byte `old`.
    fn anchor(&self, chars: impl Iterator<Item = char>, old: usize) -> Option<Span> {
        if !chars.into_iter().all(|c| self.plain(c)) {
            return None;
        }
        for (at, c) in self.text.body()[..old].char_indices().rev() {
            if !self.plain(c) {
                return None;
            }
            if c.is_alphanumeric() {
                let span = self.span(at);
                return (self.prose.get(&span) == Some(&Some(c))).then_some(span);
            }
        }
        None
    }

    /// Whether the definition at `def` ran before `site`, compared along their `\input` chains.
    fn before(&self, def: Span, site: Span) -> bool {
        let (Some(d), Some(s)) = (self.chain(def), self.chain(site)) else { return false };
        for (x, y) in d.iter().zip(&s) {
            if x.file != y.file {
                return false;
            }
            if (x.line, x.col) != (y.line, y.col) {
                return (x.line, x.col) < (y.line, y.col);
            }
        }
        false
    }

    /// The load sites from the main file down to `at`, then `at`.
    fn chain(&self, at: Span) -> Option<Vec<Span>> {
        let mut out = vec![at];
        while out[0].file != self.a.main_file {
            let mut loads = self.a.facts.loads.iter().filter(|l| l.file == Some(out[0].file));
            let load = loads.next().filter(|l| l.certain)?;
            if loads.next().is_some() || out.len() > self.a.files.len() {
                return None;
            }
            out.insert(0, load.span);
        }
        Some(out)
    }
}

/// The bytes of `t` that replace `old`, between their common prefix and suffix.
fn inserted(old: &str, t: &str) -> (usize, usize) {
    let pre = old.chars().zip(t.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum::<usize>();
    let room = old.len().min(t.len()) - pre;
    let suf = old.chars().rev().zip(t.chars().rev()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8());
    let suf = suf.scan(0, |n, l| {
        *n += l;
        (*n <= room).then_some(*n)
    });
    (pre, t.len() - suf.last().unwrap_or(0))
}

/// `t`, replacing bytes `from..to`, with each body the edit inserts as a whole word
/// rewritten to its command where it stands as prose.
fn with_macros(site: &Site, macros: &[(String, String, &Definition)], from: usize, to: usize, t: &str) -> String {
    let text = site.text.body();
    let (lo, hi) = inserted(&text[from..to], t);
    let mut chosen: Vec<(usize, usize, &str)> = Vec::new();
    for (name, body, def) in macros {
        if !body.chars().all(|c| site.plain(c)) || body.contains('\n') {
            continue;
        }
        for (k, _) in t[lo..hi].match_indices(body.as_str()) {
            let (k, end) = (lo + k, lo + k + body.len());
            if end > hi || chosen.iter().any(|&(a, b, _)| k < b && a < end) {
                continue;
            }
            let prev = t[..k].chars().next_back().or_else(|| text[..from].chars().next_back());
            let next = t[end..].chars().next().or_else(|| text[to..].chars().next());
            let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
            if letter(prev) || letter(next) {
                continue;
            }
            // the kept old text before `lo` counts as the file's
            let Some(anchor) = site.anchor(t[lo..k].chars().rev(), from + lo) else { continue };
            if site.before(def.span, anchor) {
                chosen.push((k, end, name));
            }
        }
    }
    chosen.sort();
    let mut out = String::with_capacity(t.len());
    let mut last = 0;
    for (k, end, name) in chosen {
        let next = t[end..].chars().next().or_else(|| text[to..].chars().next());
        out.push_str(&t[last..k]);
        out.push('\\');
        out.push_str(name);
        if next.is_some_and(|c| c.is_ascii_alphabetic() || c.is_whitespace()) {
            out.push_str("{}");
        }
        last = end;
    }
    out.push_str(&t[last..]);
    out
}

/// The calls (`\name` with its groups) in `t` of `min` bytes or more.
fn pieces(t: &str, min: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, _) in t.match_indices('\\') {
        if let Some((name_end, groups, end)) = super::plugins::call_at(t, i)
            && !groups.is_empty()
            && name_end > i + 1
            && !matches!(&t[i + 1..name_end], "begin" | "end")
            && end - i >= min
        {
            out.push(t[i..end].to_string());
        }
    }
    out.sort();
    out.dedup();
    out
}

/// `edits` with the document's own commands written in, plus notes for calls that
/// now stand twice. Without `file` nothing is written in.
pub(super) fn clean(a: &Analysis, doc: &Text, file: Option<FileId>, edits: Vec<Edit>) -> (Vec<Edit>, Vec<String>) {
    let cfg = &a.settings.conventions.writing;
    let text = doc.body();
    let macros = if cfg.macros && file.is_some() { own_macros(a) } else { Vec::new() };
    let edits: Vec<Edit> = match file.filter(|_| !macros.is_empty()) {
        Some(f) => {
            let site = Site::new(a, doc, f);
            edits.into_iter().map(|(s, e, t)| (s, e, with_macros(&site, &macros, s, e, &t))).collect()
        }
        None => edits,
    };
    let mut after = String::new();
    let mut last = 0;
    for (s, e, t) in &edits {
        after.push_str(&text[last..*s]);
        after.push_str(t);
        last = *e;
    }
    after.push_str(&text[last..]);
    let mut notes = Vec::new();
    for p in edits.iter().flat_map(|(.., t)| pieces(t, cfg.repeat_min)) {
        let (was, now) = (text.matches(p.as_str()).count(), after.matches(p.as_str()).count());
        let note = format!("`{p}` now stands {now} times: Extract to \\newcommand names it once");
        if now >= 2 && now > was && !notes.contains(&note) {
            notes.push(note);
        }
    }
    (edits, notes)
}

/// [`clean`] for LSP edits. Overlapping edits stay as they are.
pub(super) fn clean_lsp(
    a: &Analysis,
    doc: &Text,
    file: Option<FileId>,
    edits: Vec<lsp_types::TextEdit>,
) -> Vec<lsp_types::TextEdit> {
    let byte = |p: lsp_types::Position| doc.offset(super::handlers::to_pos(doc, p));
    let bytes: Option<Vec<Edit>> =
        edits.iter().map(|e| Some((byte(e.range.start)?, byte(e.range.end)?, e.new_text.clone()))).collect();
    let Some(mut b) = bytes else { return edits };
    b.sort_by_key(|e| (e.0, e.1));
    if b.windows(2).any(|w| w[0].1 > w[1].0) {
        return edits;
    }
    super::snapshot::lsp_edits(doc, clean(a, doc, file, b).0)
}
