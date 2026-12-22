//! `satex compat`: which TeX Live releases have what the document uses, one
//! column per release: `ok`, `no`, or `?` where the version database cannot say.

use serde_json::json;

use super::{Context, Output};
use crate::linter::texlive;
use crate::queries::query::Record;
use crate::tlver::Avail;

/// Starts the note of a `compat` run that lacks data for a release asked for.
pub const INCOMPLETE: &str = "incomplete:";

pub fn run(context: &Context, all: bool) -> Result<Output, String> {
    let analysis = context.analysis;
    texlive::complete(analysis)?;
    let db = texlive::open(&analysis.settings)
        .ok_or("no TeX Live version database here: `satex tlver fetch` downloads one")?;
    on(analysis, &*db, all)
}

/// [`run`] against `db`.
pub fn on(
    analysis: &crate::analysis::machine::Analysis,
    db: &dyn crate::tlver::TlDb,
    all: bool,
) -> Result<Output, String> {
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
    // asked-for releases the database has no data on: their columns are not there, not "all fine"
    let known: Vec<u16> = versions.iter().map(|v| v.year).collect();
    let newest = known.iter().copied().max().unwrap_or(0);
    let asked: Vec<u16> = match analysis.settings.texlive.wanted()? {
        Some((_, _, list)) if !list.is_empty() => list.to_vec(),
        Some((min, max, _)) => (min.unwrap_or(newest)..=max.unwrap_or(newest)).collect(),
        None => Vec::new(),
    };
    let absent: Vec<String> = asked.iter().filter(|y| !known.contains(y)).map(u16::to_string).collect();
    let (open, gaps) = texlive::unverified(&rows, set);
    let answered: Vec<&str> = columns.iter().filter(|(i, _)| !gaps.contains(i)).map(|(_, n)| n.as_str()).collect();
    let lack = match absent.is_empty() {
        true => String::new(),
        false => format!("{INCOMPLETE} no data for {}: `satex tlver fetch` downloads them. ", absent.join(", ")),
    };
    let note = format!(
        "{lack}{} uses, {missing} missing in some release, {} unverified (`?`). Answered in full by the database: {}.{}",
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
