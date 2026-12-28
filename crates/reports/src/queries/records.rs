//! Reading a [`Record`]: its fields as text and numbers, its edits, its links.

use std::path::Path;

use serde_json::Value as Json;

use super::query::Record;

pub fn plain(value: &Json) -> String {
    match value {
        Json::String(s) => s.replace(crate::util::style::ESC, "\u{FFFD}"),
        Json::Null => String::new(),
        Json::Array(items) => items.iter().map(plain).collect::<Vec<_>>().join(", "),
        Json::Object(map) if map.contains_key("min") && map.contains_key("max") => {
            let min = map.get("min").and_then(Json::as_u64).unwrap_or(0);
            match map.get("max").and_then(Json::as_u64) {
                Some(max) if max == min => min.to_string(),
                Some(max) => format!("{min}-{max}"),
                None if map.contains_key("unseen") && min == 0 => "not known".into(),
                None if map.contains_key("unseen") => format!("at least {min}, the end not seen"),
                None => format!("{min}+"),
            }
        }
        Json::Object(map) if !map.values().any(holds_object) => {
            let shown = map.iter().map(|(k, v)| (k, plain(v))).filter(|(_, v)| !v.is_empty());
            shown.map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ")
        }
        other => other.to_string(),
    }
}

pub fn holds_object(value: &Json) -> bool {
    value.is_object() || value.as_array().is_some_and(|items| items.iter().any(holds_object))
}

pub fn field(record: &Record, key: &str) -> String {
    let text = record.get(key).map(plain).unwrap_or_default();
    if key == "file" { crate::util::one_line(&text) } else { text }
}

pub fn num(record: &Record, key: &str, default: u64) -> u64 {
    record.get(key).and_then(Json::as_u64).unwrap_or(default)
}

pub fn rule_id(code: &str) -> String {
    crate::linter::number(code).unwrap_or(code).to_string()
}

pub fn edits_by_file(record: &Record) -> Vec<(String, Vec<crate::text::Edit>)> {
    let mut out: Vec<(String, Vec<crate::text::Edit>)> = Vec::new();
    let edits = record.get("edits").and_then(Json::as_array).into_iter().flatten();
    for edit in edits.filter_map(crate::text::Edit::from_json) {
        match out.iter_mut().find(|(path, _)| *path == edit.path) {
            Some((_, list)) => list.push(edit),
            None => out.push((edit.path.clone(), vec![edit])),
        }
    }
    out
}

pub fn file_url(path: impl AsRef<Path>) -> String {
    let path = path.as_ref();
    crate::project::paths::file_url(&std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()))
}

/// Columns stay bytes (as pdfTeX counts). LSP converts to UTF-16 itself.
pub fn shown(mut out: Vec<Record>) -> Vec<Record> {
    fn bookkeeping(row: &Record) -> bool {
        let of = |key| row.get(key).and_then(Json::as_str).is_some_and(crate::linter::shared::is_bookkeeping);
        of("name") || of("callee")
    }
    fn walk_map(map: &mut Record, path: Option<&str>, sources: &crate::linter::fix::Sources) {
        let path = map.get("path").and_then(Json::as_str).map(str::to_string).or(path.map(str::to_string));
        if let (Some(p), Some(line), Some(col)) =
            (&path, map.get("line").and_then(Json::as_u64), map.get("col").and_then(Json::as_u64))
        {
            let pos = crate::text::Pos::new(line.max(1) as u32, col.max(1) as u32);
            if let Some(c) = sources.get(p).and_then(|text| text.code_point_col(pos)) {
                map.insert("col".into(), c.into());
            }
        }
        map.values_mut().for_each(|v| walk(v, path.as_deref(), sources));
    }
    fn walk(value: &mut Json, path: Option<&str>, sources: &crate::linter::fix::Sources) {
        match value {
            Json::Object(map) => walk_map(map, path, sources),
            Json::Array(items) => {
                items.retain(|v| match v {
                    Json::Object(row) => !bookkeeping(row),
                    v => !v.as_str().is_some_and(crate::linter::shared::is_bookkeeping),
                });
                let states = items.iter().any(|v| v.as_str().is_some_and(crate::linter::shared::names_state));
                items.iter_mut().for_each(|v| walk(v, path, sources));
                if states {
                    let mut seen = std::collections::HashSet::new();
                    items.retain(|v| v.as_str().is_none_or(|s| seen.insert(s.to_string())));
                }
            }
            Json::String(s) if crate::linter::shared::names_internals(s) => {
                *s = crate::linter::shared::readable(s);
            }
            _ => {}
        }
    }
    let mut gone = std::collections::HashSet::new();
    out.retain(|r| {
        let own = bookkeeping(r);
        gone.extend(r.get("node").and_then(Json::as_u64).filter(|_| own));
        !own
    });
    if !gone.is_empty() {
        for edges in out.iter_mut().filter_map(|r| r.get_mut("edges")).filter_map(Json::as_array_mut) {
            edges.retain(|e| e.get("to").and_then(Json::as_u64).is_none_or(|to| !gone.contains(&to)));
        }
    }
    let sources = crate::linter::fix::Sources::default();
    out.iter_mut().for_each(|r| walk_map(r, None, &sources));
    // Trace steps keep their order, which is time.
    if out.iter().all(|r| r.contains_key("severity") && r.contains_key("code")) {
        let mut files: Vec<String> = Vec::new();
        for r in &out {
            let path = field(r, "path");
            if !files.contains(&path) {
                files.push(path);
            }
        }
        let file = |r: &Record| files.iter().position(|f| *f == field(r, "path"));
        out.sort_by_cached_key(|r| {
            (file(r), num(r, "line", 0), num(r, "col", 0), field(r, "code"), field(r, "message"))
        });
    }
    out
}
