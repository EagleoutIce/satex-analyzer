//! The library search's index (`satex query library`): every name the installation's packages,
//! classes and the kernel define and every key the run holds, each with what its package's own
//! documentation says ([`crate::plugins::docs`]). The site's search page ranks these rows.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use serde_json::{Value as Json, json};

use crate::analysis::machine::Analysis;
use crate::engine::tex::{Meaning, Sym};
use crate::queries::query::{Record, defined_at, stored_keys};

/// One row: the name, its kind, the files that define it (the one to load first) and its documentation.
#[derive(Default)]
struct Row {
    kind: &'static str,
    files: Vec<String>,
    doc: Option<crate::plugins::docs::Entry>,
}

/// How many of a name's defining files a row lists.
const FILES: usize = 4;

/// Whether a name is one a document or a package author writes: no `@` internals, no expl3 `__` privates,
/// no name with spaces or other characters only `\csname` reaches.
fn public(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['@', ' '])
        && !name.contains("__")
        && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | ':' | '*'))
}

/// The library index: a record per name and key ([`Row`]), names before keys, each sorted.
pub fn library(analysis: &Analysis) -> Vec<Record> {
    let roots = &analysis.distribution.roots;
    let mut rows: BTreeMap<String, Row> = BTreeMap::new();
    if let Some(exports) = crate::linter::shared::exports(analysis) {
        for (name, files) in exports.every().filter(|(n, _)| public(n)) {
            // the package to load first, then the others that define it (a class's `\chapter`, a shim's copy)
            let first = exports.package_for(name).map(|p| format!("{p}.sty"));
            let mut all: Vec<String> = first.into_iter().collect();
            for f in files {
                if !all.iter().any(|a| a == f) {
                    all.push(f.to_string());
                }
            }
            rows.insert(name.to_string(), Row { kind: "command", files: all, doc: None });
        }
    }
    // the run's own definer first (the kernel's `\maketitle`, the class's `\section`, the engine's `\hbox`):
    // many packages redefine such a name, none is where it comes from
    let class = analysis.files.iter().map(|f| file_name(&f.path)).find(|f| f.ends_with(".cls"));
    let read: std::collections::HashSet<String> = analysis.files.iter().map(|f| file_name(&f.path)).collect();
    for index in 0..analysis.interner.len() as u32 {
        let sym = Sym(index);
        let name = analysis.interner.name(sym);
        if !public(name) || !analysis.env.is_defined(sym) {
            continue;
        }
        let meaning = analysis.env.meaning(sym);
        let file = match meaning {
            Meaning::Macro(_) => {
                let at = defined_at(analysis, sym);
                if crate::queries::query::origin(analysis, at.file) != "document" {
                    analysis
                        .files
                        .get(at.file as usize)
                        .map(|f| file_name(&f.path))
                        .unwrap_or_else(|| "latex.ltx".into())
                } else if analysis.facts.defs.iter().any(|d| d.name == sym && d.span.file == at.file) {
                    continue; // the document's own
                } else {
                    // made while the document ran, by no line of it: a file the run read that the index says defines
                    // it (tikz's `tikzpicture`), else the class (KOMA's `\section` at `\begin{document}`), else the kernel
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
    // `\foo` with `\endfoo` is environment `foo`
    // ... defined by the same file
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
    // the run's keys, by path: `/tikz/draw`, `/pingu/hat`
    let mut keys: Vec<Record> = stored_keys(analysis, None)
        .into_iter()
        .filter_map(|k| {
            let path = k.get("key")?.as_str()?;
            if path.contains('@') || path.split('/').any(|p| p.starts_with('.')) {
                return None;
            }
            let file = k.get("file").and_then(Json::as_str).map(file_name).unwrap_or_default();
            Some(record(path, Row { kind: "key", files: vec![file], doc: None }))
        })
        .collect();
    keys.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    keys.dedup_by(|a, b| a["name"] == b["name"]);
    out.extend(keys);
    out
}

/// A path's file name: `tikz.sty` of `…/tex/latex/pgf/frontendlayer/tikz.sty`.
fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

/// A row as a record: `name`, `kind`, `files`, and from the documentation `text`, `usage` and `link` (its manual),
/// each only when known: the page links a row without one to its first file's package on texdoc.org.
fn record(name: &str, row: Row) -> Record {
    let mut r = Record::new();
    r.insert("name".into(), json!(name));
    r.insert("kind".into(), json!(row.kind));
    r.insert("files".into(), json!(row.files));
    let Some(doc) = row.doc else { return r };
    // implementation prose ("Simple little shortcut.") is no user's description
    let text = doc.text.filter(|_| doc.audience == crate::plugins::docs::Audience::User);
    for (key, value) in
        [("text", text.map(|t| json!(t))), ("usage", doc.usage.map(|u| json!(u))), ("link", doc.link.map(|l| json!(l)))]
    {
        if let Some(value) = value {
            r.insert(key.into(), value);
        }
    }
    r
}

/// Each row's documentation: its first file's package's documented sources mined
/// ([`crate::plugins::docs::mine`]), every package once, on all cores.
fn document(analysis: &Analysis, roots: &[PathBuf], rows: &mut BTreeMap<String, Row>) {
    use crate::plugins::docs::{Dirs, PLUGINS, mine};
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
    let jobs: Vec<(Dirs, Vec<String>)> = by_dirs.into_iter().collect();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mined: Vec<(String, crate::plugins::docs::Entry)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some((dirs, names)) = jobs.get(i) else { break };
                        let mut entries = mine(PLUGINS, config, dirs);
                        out.extend(names.iter().filter_map(|n| Some((n.clone(), entries.remove(n)?))));
                    }
                    out
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().unwrap_or_default()).collect()
    });
    for (name, entry) in mined {
        if let Some(row) = rows.get_mut(&name) {
            row.doc = Some(entry);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Intuition: the index lists what a user writes, never a package's internals.
    /// Pins `\@title` or `\__tl_tmp:w` offered by the search.
    #[test]
    fn only_public_names() {
        assert!(public("section") && public("tl_set:Nn") && public("l_tmpa_tl") && public("FancyQrLoad"));
        assert!(!public("@title") && !public("__tl_tmp:w") && !public("pgfk@/tikz/x") && !public("key code > x"));
    }
}
