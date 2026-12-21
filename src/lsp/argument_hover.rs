//! Hover over typed text: the type [`super::type_at::type_at`] finds says
//! what the text names, one small helper per kind says what the run knows of it.

use super::handlers::{cite_hover, command_hover, load_hover};
use crate::analysis::facts::Occurrence;
use crate::analysis::machine::Analysis;
use crate::analysis::roles::{FileKind, KeyKind, Ty};
use crate::engine::builtins::OccKind;
use crate::engine::tex::RegKind;
use crate::text::{Pos, Text};
use crate::util::markdown::code;
use std::path::Path;

/// What the text under `pos` names, by its types, the most precise first, else what `untyped`
/// knows of it. The plugins' links stand under either.
pub(super) fn typed_hover(
    analysis: &Analysis,
    doc: &Text,
    path: &str,
    pos: Pos,
    untyped: impl FnOnce() -> Option<String>,
) -> Option<String> {
    // the whole name: asked at its end
    let found = super::plugins::hover_types(analysis, doc, path, pos);
    let (card, links) = super::plugins::hover(analysis, doc, path, pos, &found);
    let key = found.item.typed.trim();
    // what the run knows of the name, then what a plugin adds
    let own = found.hits.iter().find_map(|hit| {
        let key = hit.typed.as_deref().unwrap_or(key);
        match hit.ty {
            _ if key.is_empty() => None,
            Ty::Key(KeyKind::Cite) => cite_hover(analysis, key),
            Ty::Key(KeyKind::Label) => label_hover(analysis, &format!("{}{key}", hit.prefix)),
            Ty::Key(KeyKind::Environment) => environment_hover(analysis, path, pos, key),
            Ty::File(FileKind::Cls | FileKind::Sty | FileKind::Theme) => load_hover(analysis, path, pos, key),
            Ty::File(kind) => file_hover(analysis, path, pos, key, kind),
            Ty::Named(RegKind::Count) => command_hover(analysis, &format!("c@{key}"), None),
            _ => None,
        }
    });
    let own = own.or_else(|| if card.is_none() { untyped() } else { None });
    let plugin: Vec<String> = card.into_iter().chain(links).collect();
    match (own, (!plugin.is_empty()).then(|| plugin.join("\n\n"))) {
        (Some(own), Some(plugin)) => Some(format!("{own}\n\n---\n\n{plugin}")),
        (own, plugin) => own.or(plugin),
    }
}

/// A file argument: the load the run made of it, else the file beside the document when there is one.
fn file_hover(analysis: &Analysis, path: &str, pos: Pos, key: &str, kind: FileKind) -> Option<String> {
    if let Some(md) = load_hover(analysis, path, pos, key) {
        return Some(md);
    }
    let beside = Path::new(path).parent()?;
    let named = beside.join(key);
    let found =
        [Some(named.clone()), kind.ext().map(|e| named.with_extension(e))].into_iter().flatten().find(|p| p.is_file());
    Some(format!("{}{}\n", super::handlers::heading(kind.label(), key), code(&found?.display().to_string())))
}

/// The `\begin`/`\end` pair of the environment `key` the cursor's line opens or closes, and its definition.
fn environment_hover(analysis: &Analysis, path: &str, pos: Pos, key: &str) -> Option<String> {
    let mut delimiters: Vec<&Occurrence> = analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| matches!(o.kind, OccKind::BeginEnvironment | OccKind::EndEnvironment))
        .filter(|o| o.key == key && analysis.file_name(o.span.file) == path)
        .collect();
    delimiters.sort_by_key(|o| (o.span.line, o.span.col));
    let mut open: Vec<&Occurrence> = Vec::new();
    let mut pairs: Vec<(&Occurrence, &Occurrence)> = Vec::new();
    for o in delimiters {
        match o.kind {
            OccKind::BeginEnvironment => open.push(o),
            _ => pairs.extend(open.pop().map(|b| (b, o))),
        }
    }
    // the definition heads as its `\begin{key}`, else the kind and key do
    let definition = command_hover(analysis, key, None);
    let (mut md, rest) = match definition.as_deref().and_then(|d| d.split_once("\n\n")) {
        Some((head, rest)) => (format!("{head}\n\n"), rest),
        None => (super::handlers::heading("environment", key), "No definition recorded by the run.\n"),
    };
    if let Some((b, e)) = pairs.iter().find(|(b, e)| b.span.line == pos.line || e.span.line == pos.line) {
        md.push_str(&format!("`\\begin` on line {}, `\\end` on line {}\n\n", b.span.line, e.span.line));
    }
    md.push_str(rest);
    Some(md)
}

/// A label or reference key: where it is defined, how often it is referenced and what a reference typesets.
fn label_hover(analysis: &Analysis, key: &str) -> Option<String> {
    let named = |kind| analysis.facts.occurrences.iter().filter(move |o| o.key == key && o.kind == kind);
    let defined = named(OccKind::Label).next();
    let refs: Vec<&Occurrence> = named(OccKind::Ref).collect();
    if defined.is_none() && refs.is_empty() {
        return None;
    }
    let place = |o: &Occurrence| code(&format!("{}:{}", analysis.short_name(o.span.file), o.span.line));
    let mut md = super::handlers::heading("label", key);
    match defined {
        Some(o) => md.push_str(&format!("Defined at {}\n\n", place(o))),
        None => md.push_str("Not defined by the run.\n\n"),
    }
    md.push_str(&format!("{}\n\n", super::handlers::counted(refs.len(), "reference")));
    if let Some(set) = refs.iter().find_map(|o| crate::queries::query::typeset_by(analysis, o.span)) {
        md.push_str(&format!("A reference typesets {set}\n\n"));
    }
    Some(md)
}
