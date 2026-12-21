//! `satex compat`: which TeX Live releases have what the document uses, one
//! column per release: `ok`, `no`, or `?` where the version database cannot say.

use serde_json::json;

use super::{Context, Output};
use crate::linter::texlive;
use crate::queries::query::Record;
use crate::tlver::Avail;

pub fn run(context: &Context, all: bool) -> Result<Output, String> {
    let analysis = context.analysis;
    texlive::complete(analysis)?;
    let db = texlive::open(&analysis.settings)
        .ok_or("no TeX Live version database here: `satex tlver fetch` downloads one")?;
    let db = &*db;
    let set = texlive::selected(analysis, db)?.unwrap_or_else(|| db.select(None, None, &[]));
    let versions = db.versions();
    let columns: Vec<(usize, String)> = (0..versions.len())
        .filter(|&i| set.has(i))
        .map(|i| {
            let v = &versions[i];
            let twin = versions.iter().filter(|w| w.year == v.year).count() > 1;
            (i, if twin { format!("{}/{}", v.year, v.id) } else { v.year.to_string() })
        })
        .collect();
    let rows = texlive::rows(analysis, db);
    let mut missing = 0;
    let records: Vec<Record> = rows
        .iter()
        .filter(|r| all || columns.iter().any(|(i, _)| r.cells[*i] != Avail::Yes))
        .map(|r| {
            missing += usize::from(columns.iter().any(|(i, _)| r.cells[*i] == Avail::No));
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
        .collect();
    let (open, gaps) = texlive::unverified(&rows, set);
    let answered: Vec<&str> = columns.iter().filter(|(i, _)| !gaps.contains(i)).map(|(_, n)| n.as_str()).collect();
    let note = format!(
        "{} uses, {missing} missing in some release, {} unverified (`?`). Answered in full by the database: {}.{}",
        rows.len(),
        open.len(),
        if answered.is_empty() { "none".into() } else { answered.join(", ") },
        if all { "" } else { " `--all` lists every use." }
    );
    Ok(Output::Partial(records, note))
}

/// The text table: the use, one column per release, the place. The same on a terminal and in a
/// pipe; the header's style is dropped where colours are not shown.
pub fn text(records: &[Record]) -> String {
    let bold = anstyle::Style::new().bold();
    let Some(first) = records.first() else { return String::new() };
    let releases: Vec<&String> = first.keys().filter(|k| *k != "use" && *k != "at").collect();
    let cell = |r: &Record, k: &str| r.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let wide = |k: &str| records.iter().map(|r| cell(r, k).chars().count()).max().unwrap_or(0).max(k.len());
    let (uses, widths) = (wide("use"), releases.iter().map(|k| wide(k)).collect::<Vec<_>>());
    let mut out = format!("{bold}{:<uses$}", "use");
    for (k, w) in releases.iter().zip(&widths) {
        out += &format!("  {k:<w$}");
    }
    out += &format!("  at{bold:#}\n");
    for r in records {
        out += &format!("{:<uses$}", cell(r, "use"));
        for (k, w) in releases.iter().zip(&widths) {
            out += &format!("  {:<w$}", cell(r, k));
        }
        out += &format!("  {}\n", cell(r, "at"));
    }
    out
}
