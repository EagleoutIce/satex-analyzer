//! ConTeXt's pictures: the keys that reach a reader who does not see them. graphicx's `alt` is no key there
//! (TeX Live 2026: it does nothing).

use lsp_types::{CompletionItem, CompletionItemKind, CompletionTextEdit, InsertTextFormat, Range, TextEdit};
use serde_json::{Value as Json, json};

use super::handlers::to_lsp;
use super::tabular::group_end;
use crate::analysis::machine::Analysis;
use crate::text::{Pos, Text};

/// Each key with what it reaches.
const KEYS: [(&str, &str); 2] = [
    ("descriptiontext", "the export's alt text, not the PDF's /Alt"),
    ("alternativetext", "the PDF's /Alt, which the export falls back to"),
];

const CALL: &str = "\\externalfigure";

/// The keys of the options `before` ends in: `\externalfigure[file][name][…`.
pub(super) fn completion(doc: &Text, before: &str, pos: Pos) -> Option<Vec<CompletionItem>> {
    let mut i = before.rfind(CALL)? + CALL.len();
    let mut closed = 0;
    let open = loop {
        i += before[i..].len() - before[i..].trim_start().len();
        if !before[i..].starts_with('[') {
            return None;
        }
        match group_end(before, i) {
            Some(end) => (i, closed) = (end, closed + 1),
            None => break i + 1,
        }
    };
    let options = &before[open..];
    let typed = options.rsplit(',').next().unwrap_or_default().trim_start();
    if closed == 0 || typed.contains(['=', '{', '}']) {
        return None;
    }
    let start = Pos::new(pos.line, pos.col - crate::engine::source::columns(typed) as u32);
    let range = Range { start: to_lsp(doc, start), end: to_lsp(doc, pos) };
    let item = |&(key, what): &(&str, &str)| CompletionItem {
        label: key.into(),
        kind: Some(CompletionItemKind::PROPERTY),
        detail: Some(what.into()),
        insert_text_format: Some(InsertTextFormat::SNIPPET),
        text_edit: Some(CompletionTextEdit::Edit(TextEdit { range, new_text: format!("{key}={{$1}}") })),
        ..Default::default()
    };
    Some(KEYS.iter().filter(|(key, _)| !options.contains(&format!("{key}="))).map(item).collect())
}

/// For each picture without text in the bytes `from..to`: `descriptiontext` to write, and in a tagged document
/// `alternativetext` too.
pub(super) fn describe(analysis: &Analysis, doc: &Text, uri: &str, from: usize, to: usize) -> Vec<Json> {
    let text = doc.body();
    let code = |l: &str| l.split('%').next().unwrap_or_default().contains("\\setuptagging");
    let root = crate::project::overlay::read_to_string(analysis.main_path()).unwrap_or_default();
    let tagged = text.lines().chain(root.lines()).any(code);
    let blank = |i: usize| i + text[i..].len() - text[i..].trim_start().len();
    let mut out = Vec::new();
    for (at, _) in text.match_indices(CALL) {
        let line = text[..at].rfind('\n').map_or(0, |n| n + 1);
        let mut end = at + CALL.len();
        let mut groups = Vec::new();
        while text[blank(end)..].starts_with('[')
            && let Some(e) = group_end(text, blank(end))
        {
            groups.push((blank(end), e));
            end = e;
        }
        if text[line..at].contains('%') || groups.is_empty() || at > to || end < from {
            continue;
        }
        let options = groups.last().filter(|&&(a, b)| groups.len() > 1 && text[a..b].contains('='));
        let has = |key: &str| options.is_some_and(|&(a, b)| text[a..b].contains(key));
        let missing: Vec<String> = KEYS
            .iter()
            .map(|k| k.0)
            .filter(|key| match tagged {
                true => !has(key),
                false => *key == KEYS[0].0 && !has(KEYS[0].0) && !has(KEYS[1].0),
            })
            .map(|key| format!("{key}={{}}"))
            .collect();
        if missing.is_empty() {
            continue;
        }
        let written = missing.join(", ");
        let (offset, new_text) = match options {
            Some(&(a, b)) if text[a + 1..b - 1].trim().is_empty() => (b - 1, written),
            Some(&(_, b)) => (b - 1, format!(", {written}")),
            None => (end, format!("[{written}]")),
        };
        let position = to_lsp(doc, doc.pos(offset));
        let edit = TextEdit { range: Range { start: position, end: position }, new_text };
        let names: Vec<&str> = missing.iter().map(|m| m.trim_end_matches("={}")).collect();
        out.push(json!({
            "title": format!("Describe the picture ({})", names.join(", ")),
            "kind": "quickfix",
            "edit": { "changes": { uri: [edit] } },
        }));
    }
    out
}
