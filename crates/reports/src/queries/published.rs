//! Findings in the protocol's shape: diagnostics, quick fixes and fix-alls.

use serde_json::Value as Json;

use crate::queries::query::Record;
use crate::queries::records::{edits_by_file, field, file_url, num, plain, rule_id};

fn lsp_severity(record: &Record) -> u8 {
    match record.get("severity").and_then(Json::as_str) {
        Some("error") => 1,
        Some("warning") => 2,
        Some("hint") => 4,
        _ => 3,
    }
}

/// Positions are 0-based, columns in UTF-16 code units.
pub fn lsp(records: &[Record]) -> String {
    let render = Published::under(&|path| file_url(path));
    let mut files: Vec<(String, Vec<(&Record, Json)>)> = Vec::new();
    for record in records {
        let path = field(record, "path");
        let found = (record, render.diagnostic(record));
        match files.iter_mut().find(|(p, _)| *p == path) {
            Some((_, list)) => list.push(found),
            None => files.push((path, vec![found])),
        }
    }
    let out: Vec<Json> = files
        .into_iter()
        .map(|(path, found)| {
            let actions = render.actions(found.iter().map(|(r, d)| (*r, d)));
            let diagnostics: Vec<Json> = found.into_iter().map(|(_, d)| d).collect();
            serde_json::json!({ "uri": file_url(&path), "diagnostics": diagnostics, "codeActions": actions })
        })
        .collect();
    serde_json::to_string_pretty(&out).unwrap_or_default()
}

fn call_end(line: &str, col: u32) -> u32 {
    let start = crate::engine::source::byte_of_col(line, col).min(line.len());
    let rest = &line[start..];
    let mut chars = rest.char_indices().peekable();
    let word = |c: char| c.is_alphanumeric() || c == '@';
    let mut end = match chars.next() {
        Some((_, '\\')) => {
            let first = chars.next().map_or(1, |(i, c)| i + c.len_utf8());
            let mut end = first;
            while let Some(&(i, c)) = chars.peek().filter(|(_, c)| word(*c) && rest[1..first].chars().all(word)) {
                end = i + c.len_utf8();
                chars.next();
            }
            end
        }
        Some((_, c)) if word(c) => rest.find(|c: char| !word(c)).unwrap_or(rest.len()),
        Some((_, c)) => c.len_utf8(),
        None => 0,
    };
    if rest.starts_with('\\') {
        let base = end;
        let (mut depth, mut closed) = (0u32, base);
        for (i, c) in rest[base..].char_indices() {
            match c {
                '{' | '[' => depth += 1,
                '}' | ']' if depth > 0 => {
                    depth -= 1;
                    if depth == 0 {
                        closed = base + i + 1;
                    }
                }
                '*' | ' ' if depth == 0 => {}
                _ if depth == 0 => break,
                _ => {}
            }
        }
        end = if depth > 0 { rest.len() } else { closed };
    }
    crate::engine::source::col_of_byte(line, start + end)
}

pub struct Published<'u> {
    sources: crate::linter::fix::Sources,
    uri: &'u dyn Fn(&str) -> String,
    uris: std::cell::RefCell<crate::fixed::HashMap<String, String>>,
}

impl<'u> Published<'u> {
    pub fn under(uri: &'u dyn Fn(&str) -> String) -> Self {
        Published { sources: Default::default(), uri, uris: Default::default() }
    }

    pub fn uri(&self, path: &str) -> String {
        if let Some(uri) = self.uris.borrow().get(path) {
            return uri.clone();
        }
        let uri = (self.uri)(path);
        self.uris.borrow_mut().insert(path.to_string(), uri.clone());
        uri
    }

    fn position(&self, path: &str, line: u64, col: u64) -> Json {
        let pos = crate::text::Pos::new(line.max(1) as u32, col.max(1) as u32);
        let (line, character) =
            self.sources.get(path).and_then(|text| text.utf16(pos)).unwrap_or((pos.line - 1, pos.col - 1));
        serde_json::json!({ "line": line, "character": character })
    }

    pub fn diagnostic(&self, record: &Record) -> Json {
        let path = field(record, "path");
        let line = num(record, "line", 1);
        let col = num(record, "col", 1);
        let end = self.end(&path, line, col);
        let code = field(record, "code");
        let mut diagnostic = serde_json::json!({
            "range": { "start": self.position(&path, line, col), "end": self.position(&path, line, end) },
            "severity": lsp_severity(record),
            "code": rule_id(&code),
            "source": "satex",
            "message": field(record, "message"),
            "data": { "rule": code, "category": record.get("category"), "fix": record.get("fix"), "applicability": record.get("applicability"), "group": record.get("group") },
        });
        if code.parse().is_ok_and(crate::linter::settled) {
            diagnostic["data"]["settled"] = true.into();
        }
        if record.get("provisional").is_some() {
            diagnostic["data"]["provisional"] = true.into();
        }
        if crate::linter::number(&code).is_some() {
            diagnostic["codeDescription"] = serde_json::json!({ "href": crate::linter::url(&code) });
        }
        if let Some(related) = record.get("related").and_then(Json::as_array) {
            let place = |r: &Json| {
                let path = plain(r.get("path").unwrap_or(&Json::Null));
                let (line, col) = (r["line"].as_u64().unwrap_or(1), r["col"].as_u64().unwrap_or(1));
                let at = self.position(&path, line, col);
                let note = r.get("note").and_then(Json::as_str).unwrap_or("repeated here");
                serde_json::json!({ "location": { "uri": self.uri(&path), "range": { "start": at, "end": at } }, "message": note })
            };
            diagnostic["relatedInformation"] = related.iter().map(place).collect();
        }
        diagnostic
    }

    /// A finding with a second place in another file is one of that file too: its uri and the finding there.
    pub fn elsewhere(&self, record: &Record, diagnostic: &Json) -> Vec<(String, Json)> {
        let own = self.uri(&field(record, "path"));
        let back = serde_json::json!([{ "location": { "uri": own, "range": diagnostic["range"] }, "message": "reported here" }]);
        let mut found: Vec<(String, Json)> = Vec::new();
        for place in record.get("related").and_then(Json::as_array).into_iter().flatten() {
            let path = plain(place.get("path").unwrap_or(&Json::Null));
            let uri = self.uri(&path);
            if path.is_empty() || uri == own || found.iter().any(|(u, _)| *u == uri) {
                continue;
            }
            let (line, col) = (place["line"].as_u64().unwrap_or(1), place["col"].as_u64().unwrap_or(1));
            let end = self.end(&path, line, col);
            let mut there = diagnostic.clone();
            there["range"] =
                serde_json::json!({ "start": self.position(&path, line, col), "end": self.position(&path, line, end) });
            there["relatedInformation"] = back.clone();
            found.push((uri, there));
        }
        found
    }

    fn end(&self, path: &str, line: u64, col: u64) -> u64 {
        self.sources.get(path).map_or(col, |text| call_end(text.line(line.max(1) as u32), col as u32) as u64)
    }

    pub fn actions<'r>(&self, found: impl Iterator<Item = (&'r Record, &'r Json)>) -> Vec<Json> {
        let mut actions = Vec::new();
        for (record, diagnostic) in found {
            let others = record.get("alternatives").and_then(Json::as_array).into_iter().flatten();
            let fixes = std::iter::once((record, false)).chain(others.filter_map(Json::as_object).map(|a| (a, true)));
            for (fix, alternative) in fixes {
                let files = edits_by_file(fix);
                let held = |file: &str, e: &crate::text::Edit| self.sources.get(file).is_none_or(|t| e.fits(&t));
                if !files.iter().all(|(file, edits)| edits.iter().all(|e| held(file, e))) {
                    continue;
                }
                let changes: serde_json::Map<String, Json> = files
                    .into_iter()
                    .map(|(file, edits)| {
                        let edits: Vec<Json> = edits
                            .iter()
                            .map(|edit| {
                                serde_json::json!({
                                    "range": {
                                        "start": self.position(&file, edit.start.line.into(), edit.start.col.into()),
                                        "end": self.position(&file, edit.end.line.into(), edit.end.col.into()),
                                    },
                                    "newText": edit.replacement,
                                })
                            })
                            .collect();
                        (self.uri(&file), Json::Array(edits))
                    })
                    .collect();
                if changes.is_empty() {
                    continue;
                }
                let mut action = serde_json::json!({
                    "title": field(fix, "fix"),
                    "kind": "quickfix",
                    "diagnostics": [diagnostic],
                    "isPreferred": !alternative && fix.get("applicability").and_then(Json::as_str) == Some("safe"),
                    "edit": { "changes": changes },
                });
                if alternative {
                    action["data"] =
                        serde_json::json!({ "alternative": true, "applicability": fix.get("applicability") });
                }
                actions.push(action);
            }
        }
        actions.extend(fix_all(&actions));
        actions
    }
}

pub fn fix_all(actions: &[Json]) -> Vec<Json> {
    fn field<'a>(a: &'a Json, k: &str) -> &'a str {
        a["diagnostics"][0]["data"][k].as_str().unwrap_or_default()
    }
    let mut scopes: Vec<(&str, &str)> = vec![("all", "")];
    for a in actions {
        for scope in [("category", field(a, "category")), ("rule", field(a, "rule"))] {
            if !scope.1.is_empty() && !scopes.contains(&scope) {
                scopes.push(scope);
            }
        }
    }
    let mut out = Vec::new();
    for (scope, key) in scopes {
        let within = |a: &&Json| (scope == "all" || field(a, scope) == key) && a["data"]["alternative"] != true;
        let safe: Vec<&Json> = actions.iter().filter(within).filter(|a| a["isPreferred"] == true).collect();
        let all: Vec<&Json> = actions.iter().filter(within).collect();
        for (unsafe_, mine) in [(false, safe), (true, all)] {
            let mine = applied(mine);
            let enough = if unsafe_ { mine.iter().any(|a| a["isPreferred"] != true) } else { mine.len() >= 2 };
            if !enough {
                continue;
            }
            let what = if scope == "all" { String::new() } else { format!(" {key}") };
            let kind = if unsafe_ { ", unsafe too" } else { "" };
            let mut changes = serde_json::Map::new();
            for a in &mine {
                for (file, edits) in a["edit"]["changes"].as_object().into_iter().flatten() {
                    let list = changes.entry(file.clone()).or_insert_with(|| Json::Array(Vec::new()));
                    let Some(list) = list.as_array_mut() else { continue };
                    let new = edits.as_array().into_iter().flatten().filter(|e| !list.contains(e)).cloned();
                    let new: Vec<Json> = new.collect();
                    list.extend(new);
                }
            }
            out.push(serde_json::json!({
                "title": format!("Fix all{what} in this file ({}{kind})", mine.len()),
                "kind": "quickfix",
                "diagnostics": mine.iter().map(|a| a["diagnostics"][0].clone()).collect::<Vec<_>>(),
                "edit": { "changes": changes },
                "data": { "scope": scope, "key": key, "count": mine.len(), "unsafe": unsafe_ },
            }));
        }
    }
    out
}

/// The fixes of `actions` one round of `satex lint --fix` applies: whole fixes in the order they
/// start, each left out when an edit of it overlaps one taken (the next round, after the edit,
/// takes it). Never a part of a fix, and a fix-all counts only what it applies.
fn applied(mut actions: Vec<&Json>) -> Vec<&Json> {
    type Range = (String, (u64, u64), (u64, u64), String);
    let at = |p: &Json| (p["line"].as_u64().unwrap_or(0), p["character"].as_u64().unwrap_or(0));
    let ranges = |a: &Json| -> Vec<Range> {
        let files = a["edit"]["changes"].as_object().into_iter().flatten();
        let edits = files.flat_map(|(f, e)| e.as_array().into_iter().flatten().map(move |e| (f.clone(), e)));
        edits.map(|(f, e)| (f, at(&e["range"]["start"]), at(&e["range"]["end"]), e["newText"].to_string())).collect()
    };
    // As `--fix`: two different insertions at one place both apply, the same one twice only once.
    let line = |r: &Range| r.1 == r.2 && r.3.contains("\\n");
    let overlaps =
        |a: &Range, b: &Range| a.0 == b.0 && ((a.1 < b.2 && b.1 < a.2) || (a.1 == a.2 && a == b && !line(a)));
    actions.sort_by_cached_key(|a| ranges(a).into_iter().map(|r| (r.0, r.1)).min());
    // Taken ranges never overlap, so only the last ones starting before a range's end can reach into it.
    let mut taken: std::collections::BTreeSet<Range> = Default::default();
    let clashes = |taken: &std::collections::BTreeSet<Range>, r: &Range| {
        let before = taken.range(..(r.0.clone(), r.2, (0, 0), String::new())).rev();
        taken.contains(r) && !line(r) || before.take_while(|o| o.0 == r.0 && o.2 > r.1).any(|o| overlaps(r, o))
    };
    actions.retain(|a| {
        let mine = ranges(a);
        let clash =
            mine.iter().enumerate().any(|(i, r)| clashes(&taken, r) || mine[..i].iter().any(|o| overlaps(r, o)));
        if !clash {
            taken.extend(mine);
        }
        !clash
    });
    actions
}
