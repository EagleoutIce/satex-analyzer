//! Incremental plugins: whether the last run still holds after an edit. Each decides from what the run read, never from the
//! text alone.

use super::TypePlugin;
use crate::analysis::machine::Analysis;
use crate::engine::tex::{DIRECTIVE, FileId, LineRead};

pub(in crate::lsp) struct Edit<'a> {
    pub analysis: &'a Analysis,
    pub old: &'a str,
    pub new: &'a str,
    pub file: FileId,
    pub line: u32,
    pub col: u32,
    pub start: usize,
    pub old_end: usize,
    pub new_end: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::lsp) enum Reuse {
    Fresh,
    Shifted,
    Provisional,
}

impl<'a> Edit<'a> {
    pub fn new(analysis: &'a Analysis, path: &str, old: &'a str, new: &'a str) -> Option<Self> {
        if old == new {
            return None;
        }
        let file = super::super::type_at::file_of(analysis, path)?;
        let (a, b) = (old.as_bytes(), new.as_bytes());
        let mut suffix = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count();
        let mut start = a.iter().zip(b).take(a.len().min(b.len()) - suffix).take_while(|(x, y)| x == y).count();
        while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
            start -= 1;
        }
        while !old.is_char_boundary(a.len() - suffix) || !new.is_char_boundary(b.len() - suffix) {
            suffix -= 1;
        }
        let line_start = old[..start].rfind('\n').map_or(0, |i| i + 1);
        let line = old[..start].matches('\n').count() as u32 + 1;
        let col = crate::engine::source::with(analysis.plugins.engine.encoding(), || {
            crate::engine::source::col_of_byte(&old[line_start..], start - line_start)
        });
        Some(Edit { analysis, old, new, file, line, col, start, old_end: a.len() - suffix, new_end: b.len() - suffix })
    }

    pub fn removed(&self) -> &str {
        &self.old[self.start..self.old_end]
    }

    pub fn inserted(&self) -> &str {
        &self.new[self.start..self.new_end]
    }

    fn in_line(&self) -> bool {
        !self.removed().contains(['\n', '\r']) && !self.inserted().contains(['\n', '\r'])
    }

    fn lines(&self) -> (&str, &str) {
        let from = self.old[..self.start].rfind('\n').map_or(0, |i| i + 1);
        let end = |t: &'a str, at: usize| t[at..].find('\n').map_or(t.len(), |i| at + i);
        (&self.old[from..end(self.old, self.old_end)], &self.new[from..end(self.new, self.new_end)])
    }

    fn read(&self, line: u32) -> Option<&'a LineRead> {
        self.analysis.facts.lines.get(&(self.file, line))
    }

    pub fn shift(&self) -> Shift {
        let from = self.old[..self.start].rfind('\n').map_or(0, |i| i + 1);
        let units = |s: &str| s.encode_utf16().count() as u32;
        let at = units(&self.old[from..self.start]);
        Shift { line: self.line - 1, at, old_end: at + units(self.removed()), new_end: at + units(self.inserted()) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(in crate::lsp) struct Shift {
    pub line: u32,
    pub at: u32,
    pub old_end: u32,
    pub new_end: u32,
}

impl Shift {
    pub fn moved(&self, line: u32, character: u32) -> u32 {
        match () {
            _ if line != self.line || character <= self.at => character,
            _ if character >= self.old_end => character - self.old_end + self.new_end,
            _ => self.at,
        }
    }

    pub fn apply(&self, value: &mut serde_json::Value) {
        use serde_json::Value;
        match value {
            Value::Object(map) => {
                if let (Some(line), Some(Value::Number(c))) =
                    (map.get("line").and_then(Value::as_u64), map.get("character"))
                    && let Some(c) = c.as_u64()
                {
                    let moved = self.moved(line as u32, c as u32);
                    map.insert("character".into(), moved.into());
                    return;
                }
                map.values_mut().for_each(|v| self.apply(v));
            }
            Value::Array(items) => items.iter_mut().for_each(|v| self.apply(v)),
            _ => {}
        }
    }
}

pub(super) struct CommentEdit;

impl TypePlugin for CommentEdit {
    meta!(
        comment_edit,
        "incremental",
        &[],
        &["reuse"],
        "an edit inside text every read of its line skipped as a comment, no \\satex@ directive or magic comment"
    );
    /// Sound because the mouth drops a comment's characters unread (tex.web
    /// § 347). The edit lies after the comment character of every read of its
    /// line, so no read tokenized it. Comment readers that change a run
    /// (`%\satex@` directives, magic comments) must read the same before and after.
    fn reuse(&self, e: &Edit) -> Option<Reuse> {
        let comment = e.read(e.line)?.comment?;
        if !e.in_line() || e.col <= comment {
            return None;
        }
        let (old, new) = e.lines();
        let directive = |line: &str| {
            let at = crate::engine::source::with(e.analysis.plugins.engine.encoding(), || {
                crate::engine::source::byte_of_col(line, comment)
            });
            line.get(at + 1..).is_some_and(|body| body.trim_start_matches([' ', '\t']).starts_with(DIRECTIVE))
        };
        if directive(old) || directive(new) {
            return None;
        }
        let magic = |text: &str| format!("{:?}", crate::plugins::magic::scan_with(text, &e.analysis.settings.magic));
        (magic(e.old) == magic(e.new)).then_some(Reuse::Fresh)
    }
}

pub(super) struct WhitespaceEdit;

impl TypePlugin for WhitespaceEdit {
    meta!(
        whitespace_edit,
        "incremental",
        &[],
        &["reuse"],
        "spaces added beside a space every read skipped, and white space past the last line the run read"
    );
    /// Extra spaces where every read already skipped one (state N or S, tex.web § 347) are skipped too. White space after the
    /// last line the run read to its end, with no limit hit, was never read.
    fn reuse(&self, e: &Edit) -> Option<Reuse> {
        if !e.removed().is_empty() || !e.inserted().chars().all(char::is_whitespace) {
            return None;
        }
        // the first line counts as read although `\bye` may leave it unread
        let read_past = e.line == 1 || e.analysis.facts.lines.keys().any(|&(f, l)| f == e.file && l + 1 >= e.line);
        if !read_past && !e.analysis.exhausted && e.analysis.limits.is_empty() {
            return Some(Reuse::Fresh);
        }
        let space = e.inserted().chars().next()?;
        let patterns = &e.analysis.settings.lints.user_pattern;
        if !e.in_line() || !matches!(space, ' ' | '\t') || e.inserted().chars().any(|c| c != space) {
            return None;
        }
        if !patterns.patterns.is_empty() || !patterns.regexes.is_empty() {
            return None;
        }
        let skipped = e.read(e.line)?.skipped;
        let run = e.old[e.start..].chars().take_while(|&c| c == space).count() as u32;
        (e.col..e.col + run).any(|col| col <= u128::BITS && skipped & (1 << (col - 1)) != 0).then_some(Reuse::Shifted)
    }
}

pub(super) struct Typing;

impl TypePlugin for Typing {
    meta!(
        typing,
        "incremental",
        &[],
        &["reuse"],
        "letters typed into a control word the run met undefined: the last results stand until typing pauses"
    );
    /// Never claimed sound: the run met the old name undefined on every path and nothing defines the new one. A run follows
    /// once typing pauses.
    fn reuse(&self, e: &Edit) -> Option<Reuse> {
        let letters = |s: &str| s.chars().all(|c| c.is_ascii_alphabetic());
        if !e.in_line() || !letters(e.removed()) || !letters(e.inserted()) {
            return None;
        }
        let (old, new) = e.lines();
        let line_at = e.start - e.old[..e.start].rfind('\n').map_or(0, |i| i + 1);
        let word = old[..line_at].trim_end_matches(|c: char| c.is_ascii_alphabetic());
        let slash = word.len().checked_sub(1).filter(|&i| word[i..].starts_with('\\'))?;
        let name = |line: &str| -> String { line[slash + 1..].chars().take_while(char::is_ascii_alphabetic).collect() };
        let (was, now) = (name(old), name(new));
        if now.is_empty() || was == now {
            return None;
        }
        let a = e.analysis;
        let col =
            crate::engine::source::with(a.plugins.engine.encoding(), || crate::engine::source::col_of_byte(old, slash));
        let at = crate::engine::tex::Span::new(e.file, e.line, col);
        let undefined = |m: crate::analysis::facts::MeaningKind| m.undefined();
        let met: Vec<_> = a.facts.expansions.iter().filter(|x| x.span == at).collect();
        if met.is_empty() || !met.iter().all(|x| undefined(x.meaning)) {
            return None;
        }
        let defined = a
            .interner
            .lookup(&now)
            .is_some_and(|sym| a.env.is_defined(sym) || a.facts.defs.iter().any(|d| d.name == sym));
        (!defined).then_some(Reuse::Provisional)
    }
}

pub(in crate::lsp) fn decide(edit: &Edit) -> Option<(&'static str, Reuse)> {
    let cfg = &edit.analysis.settings.type_plugins;
    (super::PLUGINS.iter())
        .filter(|p| p.category() == "incremental" && p.enabled(cfg))
        .find_map(|p| p.reuse(edit).map(|r| (p.name(), r)))
}

static COUNTS: std::sync::Mutex<std::collections::BTreeMap<&'static str, u64>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

pub(in crate::lsp) fn count(name: &'static str) {
    *crate::util::lock(&COUNTS).entry(name).or_default() += 1;
}

pub(in crate::lsp) fn counts() -> Vec<String> {
    crate::util::lock(&COUNTS).iter().map(|(n, k)| format!("reused {n} {k}")).collect()
}
