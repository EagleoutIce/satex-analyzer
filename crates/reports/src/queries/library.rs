//! The library search's index (`satex query library`): every name the installation's packages,
//! classes and the kernel define and every key the run holds, each with what its package's own
//! documentation says ([`crate::plugins::docs`]). The site's search page ranks these rows.

use crate::util::ends::{Ends as _, package_file};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use serde_json::{Value as Json, json};

use crate::analysis::footprint::writable;
use crate::analysis::machine::Analysis;
use crate::engine::tex::{Meaning, Sym};
use crate::queries::query::{Record, all_keys, defined_at};

#[derive(Default)]
struct Row {
    kind: &'static str,
    files: Vec<String>,
    doc: Option<crate::plugins::docs::Entry>,
}

const FILES: usize = 4;

pub fn library(analysis: &Analysis) -> Vec<Record> {
    let roots = &analysis.distribution.roots;
    let mut rows: BTreeMap<String, Row> = BTreeMap::new();
    if let Some(exports) = crate::linter::shared::exports(analysis) {
        for (name, files) in exports.every().filter(|(n, _)| writable(n)) {
            let first = exports.package_for(name).map(package_file);
            let mut all: Vec<String> = first.into_iter().collect();
            for f in files {
                if !all.iter().any(|a| a == f) {
                    all.push(f.to_string());
                }
            }
            rows.insert(name.to_string(), Row { kind: "command", files: all, doc: None });
        }
    }
    let class = analysis.files.iter().map(|f| file_name(&f.path)).find(|f| f.is_class_file());
    let read: std::collections::HashSet<String> = analysis.files.iter().map(|f| file_name(&f.path)).collect();
    for index in 0..analysis.interner.len() as u32 {
        let sym = Sym(index);
        let name = analysis.interner.name(sym);
        if !writable(name) || !analysis.env.is_defined(sym) {
            continue;
        }
        let meaning = analysis.env.meaning(sym);
        let file = match meaning {
            Meaning::Macro(_) => {
                let at = defined_at(analysis, sym);
                if !analysis.project_file(at.file) {
                    analysis
                        .files
                        .get(at.file as usize)
                        .map(|f| file_name(&f.path))
                        .unwrap_or_else(|| "latex.ltx".into())
                } else if analysis.facts.defs.iter().any(|d| d.name == sym && d.span.file == at.file) {
                    continue;
                } else {
                    let listed = rows.get(name).and_then(|r| r.files.iter().find(|f| read.contains(f.as_str())));
                    listed.cloned().or_else(|| class.clone()).unwrap_or_else(|| "latex.ltx".into())
                }
            }
            _ if meaning.prim().is_some() => "TeX".into(),
            _ => continue,
        };
        let row = rows.entry(name.to_string()).or_insert_with(|| Row { kind: "command", ..Row::default() });
        row.files.retain(|f| *f != file);
        row.files.insert(0, file);
    }
    for row in rows.values_mut() {
        row.files.truncate(FILES);
    }
    let same = |n: &String| {
        let end = rows.get(&format!("end{n}")).map(|r| &r.files);
        end.is_some_and(|end| rows[n].files.first().is_some_and(|f| end.contains(f)))
    };
    let envs: Vec<String> = rows.keys().filter(|n| same(n)).cloned().collect();
    for name in envs {
        rows.remove(&format!("end{name}"));
        if let Some(row) = rows.get_mut(&name) {
            row.kind = "environment";
        }
    }
    document(analysis, roots, &mut rows);
    let mut out: Vec<Record> = rows.into_iter().map(|(name, row)| record(&name, row)).collect();
    let mut keys: Vec<Record> = all_keys(analysis, None)
        .into_iter()
        .filter_map(|k| {
            let path = k.get("key")?.as_str()?;
            if k.get("internal") == Some(&Json::Bool(true)) || k.contains_key("value_of") {
                return None;
            }
            let at = k.get("defined").unwrap_or(&Json::Null);
            let file = at.get("file").or(k.get("file")).and_then(Json::as_str).map(file_name).unwrap_or_default();
            Some(record(path, Row { kind: "key", files: vec![file], doc: None }))
        })
        .collect();
    keys.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    keys.dedup_by(|a, b| a["name"] == b["name"]);
    out.extend(keys);
    out
}

fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

fn record(name: &str, row: Row) -> Record {
    let mut r = Record::new();
    r.insert("name".into(), json!(name));
    r.insert("kind".into(), json!(row.kind));
    r.insert("files".into(), json!(row.files));
    let Some(doc) = row.doc else { return r };
    let doc_of = doc.clone();
    let text = doc.text.filter(|_| doc.audience == crate::plugins::docs::Audience::User);
    for (key, value) in
        [("text", text.map(|t| json!(t))), ("usage", doc.usage.map(|u| json!(u))), ("link", doc.link.map(|l| json!(l)))]
    {
        if let Some(value) = value {
            r.insert(key.into(), value);
        }
    }
    let examples = crate::plugins::docs::mined::examples(&doc_of);
    if !examples.is_empty() {
        r.insert("examples".into(), json!(examples));
    }
    r
}

fn document(analysis: &Analysis, roots: &[PathBuf], rows: &mut BTreeMap<String, Row>) {
    use crate::plugins::docs::{Dirs, kept::mine_all};
    let config = &analysis.settings.docs;
    let mut by_dirs: HashMap<Dirs, Vec<String>> = HashMap::new();
    let mut found: HashMap<String, Option<Dirs>> = HashMap::new();
    for (name, row) in rows.iter() {
        let Some(file) = row.files.first() else { continue };
        let dirs = found
            .entry(file.clone())
            .or_insert_with(|| crate::caches::distribution::tex_file(roots, file).and_then(|p| Dirs::of(config, &p)));
        if let Some(dirs) = dirs {
            by_dirs.entry(dirs.clone()).or_default().push(name.clone());
        }
    }
    let (packages, names): (Vec<Dirs>, Vec<Vec<String>>) = by_dirs.into_iter().unzip();
    let cache = crate::caches::format::enabled_cache_dir(&analysis.settings);
    let (mined, _) = mine_all(cache.as_deref(), roots, config, analysis.settings.limits.workers(8), &packages);
    for (names, mut entries) in names.iter().zip(mined) {
        for name in names {
            if let (Some(row), Some(entry)) = (rows.get_mut(name), entries.remove(name)) {
                row.doc = Some(entry);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_names() {
        assert!(writable("section") && writable("tl_set:Nn") && writable("l_tmpa_tl") && writable("FancyQrLoad"));
        assert!(
            !writable("@title") && !writable("__tl_tmp:w") && !writable("pgfk@/tikz/x") && !writable("key code > x")
        );
    }
}
