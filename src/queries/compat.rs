//! The `compat` query: which TeX Live releases have what the document uses, one field per
//! release: `ok`, `no`, or `?` where the version database cannot say.

use serde_json::json;

use super::query::Record;
use crate::analysis::machine::Analysis;
use crate::linter::texlive;
use crate::tlver::{Avail, TlDb};

/// One row per use, one field per release of `texlive` (every release the database has when unset).
pub fn records(analysis: &Analysis, db: &dyn TlDb) -> Vec<Record> {
    let Ok(set) = texlive::selected(analysis, db) else { return Vec::new() };
    let set = set.unwrap_or_else(|| db.select(None, None, &[]));
    let versions = db.versions();
    let columns: Vec<(usize, String)> = (0..versions.len())
        .filter(|&i| set.has(i))
        .map(|i| {
            let v = &versions[i];
            let twin = versions.iter().filter(|w| w.year == v.year).count() > 1;
            (i, if twin { format!("{}/{}", v.year, v.id) } else { v.year.to_string() })
        })
        .collect();
    texlive::rows(analysis, db)
        .iter()
        .map(|r| {
            let mut record = Record::new();
            record.insert("use".into(), json!(r.what));
            record.insert("at".into(), json!(format!("{}:{}", analysis.short_name(r.span.file), r.span.line)));
            for (i, name) in &columns {
                let cell = match r.cells[*i] {
                    Avail::Yes => "ok",
                    Avail::No => "no",
                    Avail::Unknown => "?",
                };
                record.insert(name.clone(), json!(cell));
            }
            record
        })
        .collect()
}

/// [`records`] for the CLI: runs what the database has not seen yet, and fails where it cannot answer.
pub fn answer(analysis: &Analysis) -> Result<Vec<Record>, String> {
    texlive::complete(analysis)?;
    let db = texlive::open(&analysis.settings)
        .ok_or("no TeX Live version database here: `satex cache tlver fetch` downloads one")?;
    let absent = absent(analysis, &*db)?;
    if !absent.is_empty() {
        return Err(format!("no data for TeX Live {}: `satex cache tlver fetch` downloads them", absent.join(", ")));
    }
    Ok(records(analysis, &*db))
}

/// The asked-for releases the database has no data on: their fields are not there, not "all fine".
pub fn absent(analysis: &Analysis, db: &dyn TlDb) -> Result<Vec<String>, String> {
    let known: Vec<u16> = db.versions().iter().map(|v| v.year).collect();
    let newest = known.iter().copied().max().unwrap_or(0);
    let asked: Vec<u16> = match analysis.settings.texlive.wanted()? {
        Some((_, _, list)) if !list.is_empty() => list.to_vec(),
        Some((min, max, _)) => (min.unwrap_or(newest)..=max.unwrap_or(newest)).collect(),
        None => Vec::new(),
    };
    Ok(asked.iter().filter(|y| !known.contains(y)).map(u16::to_string).collect())
}

/// The text table: the use, one column per release, the place. The same on a terminal and in a
/// pipe; the header's style is dropped where colours are not shown.
pub fn text(records: &[Record]) -> String {
    let bold = anstyle::Style::new().bold();
    let Some(first) = records.first() else { return String::new() };
    let releases: Vec<&String> = first.keys().filter(|k| *k != "use" && *k != "at").collect();
    let placed = first.contains_key("at");
    let cell = |r: &Record, k: &str| r.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let wide = |k: &str| records.iter().map(|r| cell(r, k).chars().count()).max().unwrap_or(0).max(k.len());
    let (uses, widths) = (wide("use"), releases.iter().map(|k| wide(k)).collect::<Vec<_>>());
    let mut out = format!("{bold}{:<uses$}", "use");
    for (k, w) in releases.iter().zip(&widths) {
        out += &format!("  {k:<w$}");
    }
    out += &format!("{}{bold:#}\n", if placed { "  at" } else { "" });
    for r in records {
        out += &format!("{:<uses$}", cell(r, "use"));
        for (k, w) in releases.iter().zip(&widths) {
            out += &format!("  {:<w$}", cell(r, k));
        }
        out += &match placed {
            true => format!("  {}\n", cell(r, "at")),
            false => "\n".into(),
        };
    }
    out
}
