//! Entries mined before, kept as a `.satex-docs` file in the package's
//! documentation directory: what an installation without the documented
//! sources (the browser's bundle) reads instead of them. `satex query`'s
//! `docs` writes them.

use std::path::Path;

use serde_json::{Value as Json, json};

use super::examples::Example;
use super::{Audience, Entry, Place};

pub struct Mined;

/// The extension of a file of mined entries.
pub const EXTENSION: &str = "satex-docs";

impl super::DocPlugin for Mined {
    fn mine(&self, _: &crate::project::config::DocsConfig, file: &Path, text: &str, out: &mut Vec<Entry>) {
        if file.extension().is_none_or(|e| e != EXTENSION) {
            return;
        }
        let Ok(Json::Array(rows)) = serde_json::from_str(text) else { return };
        out.extend(rows.iter().filter_map(entry));
    }
}

fn entry(row: &Json) -> Option<Entry> {
    let text = |k: &str| row.get(k).and_then(Json::as_str).map(str::to_string);
    let link = row
        .get("link")
        .and_then(Json::as_array)
        .and_then(|l| Some((l.first()?.as_str()?.into(), l.get(1)?.as_str()?.into())));
    let at = row.get("at").map(|at| {
        let text = |k: &str| at.get(k).and_then(Json::as_str).map(str::to_string);
        let line = at.get("line").and_then(Json::as_u64).unwrap_or(1) as usize;
        Place { path: text("path").unwrap_or_default(), line, section: text("section") }
    });
    let own = at.as_ref().map(|p| p.path.as_str());
    let example = |row: &Json| {
        let line = row.get("line")?.as_u64()? as usize;
        let text = row.get("text")?.as_str()?.to_string();
        let file = row.get("file").and_then(Json::as_str);
        let path = file.filter(|file| Some(*file) != own).map(str::to_string);
        Some(Example { path, line, end: line + text.matches('\n').count(), text: Some(text) })
    };
    let examples = row.get("examples").and_then(Json::as_array).into_iter().flatten().filter_map(example).collect();
    Some(Entry {
        examples,
        name: text("name")?,
        usage: text("usage"),
        text: text("text"),
        audience: if text("audience").as_deref() == Some("code") { Audience::Code } else { Audience::User },
        from: text("from").unwrap_or_default(),
        link,
        at,
    })
}

/// `entry` as a row of a `.satex-docs` file.
pub fn row(entry: &Entry) -> Json {
    json!({
        "examples": examples(entry),
        "name": entry.name,
        "usage": entry.usage,
        "text": entry.text,
        "audience": if entry.audience == Audience::Code { "code" } else { "user" },
        "from": entry.from,
        "link": entry.link.as_ref().map(|(label, url)| [label, url]),
        "at": entry.at.as_ref().map(|p| json!({ "path": p.path, "line": p.line, "section": p.section })),
    })
}

/// The examples of `entry` with their text, file and first line.
pub fn examples(entry: &Entry) -> Vec<Json> {
    let own = entry.at.as_ref().map_or("", |p| p.path.as_str());
    let row =
        |e: &Example| Some(json!({ "text": e.text(own)?, "file": e.path.as_deref().unwrap_or(own), "line": e.line }));
    entry.examples.iter().filter_map(row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::docs::DocPlugin;

    #[test]
    fn a_mined_file_gives_back_its_entries() {
        let entry = Entry {
            name: "bar".into(),
            usage: Some("\\bar{⟨text⟩}".into()),
            text: Some("Draws a bar.".into()),
            audience: Audience::User,
            from: "pkg".into(),
            link: Some(("pkg manual".into(), "https://texdoc.org/pkg/pkg".into())),
            at: Some(Place { path: "pkg.dtx".into(), line: 7, section: Some("Usage".into()) }),
            examples: vec![Example { path: None, line: 9, end: 10, text: Some("\\bar{x}\n\\bar{y}".into()) }],
        };
        let text = Json::Array(vec![row(&entry)]).to_string();
        let mut out = Vec::new();
        Mined.mine(&Default::default(), Path::new("doc/latex/pkg/pkg.satex-docs"), &text, &mut out);
        assert_eq!(out, vec![entry]);
        let mut none = Vec::new();
        Mined.mine(&Default::default(), Path::new("doc/latex/pkg/pkg.tex"), &text, &mut none);
        assert!(none.is_empty());
    }
}
