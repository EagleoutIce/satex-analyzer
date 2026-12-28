//! PDF tagging and accessibility: what `\DocumentMetadata` asked for against what the document
//! gives. Facts come from [`crate::analysis::tagging`], the run's properties and the installation's
//! tagging-status list, never a table of names here.

use crate::analysis::machine::Analysis;
use crate::engine::builtins::LoadKind;
use crate::engine::tex::{Span, Sym};
use crate::util::ends::Ends as _;

pub fn descriptions(a: &Analysis) -> Vec<(Span, Span, Span)> {
    let Some(sym) = a.interner.lookup("Description") else { return Vec::new() };
    let class = |p: Sym| {
        let p = a.interner.name(p).without_cls();
        a.facts.loads.iter().any(|l| l.kind == LoadKind::Class && l.name.without_cls() == p)
    };
    let mut defs = a.facts.defs.iter().filter(|d| d.name == sym).peekable();
    if defs.peek().is_none() || !defs.all(|d| d.package.is_some_and(class)) {
        return Vec::new();
    }
    let figures = super::shared::objects(a);
    let mut out = Vec::new();
    for e in a.facts.expansions.iter().filter(|e| e.name == sym) {
        let inside = figures.iter().rfind(|(b, end, kind)| *kind == "figure" && within(e.span, *b, *end));
        if let Some((b, end, _)) = inside {
            out.push((*b, *end, e.span));
        }
    }
    out
}

pub fn description_at(described: &[(Span, Span, Span)], span: Span) -> Option<Span> {
    described.iter().rfind(|(b, e, _)| within(span, *b, *e)).map(|(.., c)| *c)
}

pub fn within(span: Span, begin: Span, end: Span) -> bool {
    let at = |s: Span| (s.line, s.col);
    span.file == begin.file && begin.file == end.file && at(begin) < at(span) && at(span) < at(end)
}

pub fn plain(text: &str) -> bool {
    let mut depth = 0i32;
    !text.trim().is_empty()
        && !text.contains(['\\', '%', '#'])
        && text.chars().all(|c| {
            depth += match c {
                '{' => 1,
                '}' => -1,
                _ => 0,
            };
            depth >= 0
        })
        && depth == 0
}

pub fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
