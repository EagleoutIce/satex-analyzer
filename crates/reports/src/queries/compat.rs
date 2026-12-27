//! The `compat` query: which TeX Live releases have what the document uses, one field per
//! release: `ok`, `no`, `not claimed` (missing where a file says it does not work: an older LaTeX than it requires,
//! another engine), or `?` with the reason in `why`. The run's own release also says `error` where the run failed,
//! and a last row `(the run)` says so where the run failed or did not read everything.

use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::json;

use super::query::Record;
use super::verdict::incomplete;
use crate::analysis::facts::Severity as Sev;
use crate::analysis::machine::{Analysis, Gap};
use crate::caches::format::tree_name;
use crate::engine::tex::{FileId, uncommented};
use crate::linter::{lint_facts, texlive};
use crate::project::config::Engine;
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
    let rows = texlive::rows(analysis, db);
    let unclaimed = texlive::unclaimed(analysis, db, &rows);
    // the column the run itself stands for: the release of the tree whose format it read, not the year of its
    // kernel's date (TeX Live 2026 ships that of 2025-11-01); by the date where the tree names no year
    let ran = analysis.format.as_ref().and_then(|f| {
        let tree = tree_name(Path::new(&f.source));
        let named = tree.parse::<u16>().is_ok();
        let date = crate::analysis::machine::macro_text(analysis, "fmtversion");
        let run = |i: usize| match named {
            true => versions[i].year.to_string() == tree,
            false => date.as_deref() == Some(versions[i].kernel_date.as_str()),
        };
        columns.iter().map(|c| c.0).find(|&i| run(i))
    });
    let faults = faults(analysis);
    let cut = incomplete(analysis, 0);
    let stop = stop(analysis, &faults);
    let mut records: Vec<Record> = rows
        .iter()
        .zip(&unclaimed)
        .map(|(r, unclaimed)| {
            let mut record = Record::new();
            record.insert("use".into(), json!(r.what));
            record.insert("at".into(), json!(format!("{}:{}", analysis.short_name(r.span.file), r.span.line)));
            let here: Vec<&Fault> = faults.iter().filter(|f| f.at_row(analysis, r)).collect();
            let after = stop.is_some_and(|(file, line)| r.span.file == file && r.span.line > line);
            let mut why = None;
            // An option no release declares that the run took without a fault (`\DeclareOption*`, `utf8.def`).
            let undeclared = r.what.contains("]{") && r.cells.iter().all(|c| *c == Avail::Unknown);
            let accepted = undeclared && cut.is_none() && here.is_empty() && !after;
            for (i, name) in &columns {
                let mut cell = match r.cells[*i] {
                    Avail::Yes => "ok",
                    Avail::No if unclaimed.has(*i) => "not claimed",
                    Avail::No => "no",
                    Avail::Unknown => "?",
                };
                if Some(*i) == ran && !here.is_empty() {
                    cell = if here.iter().any(|f| f.claimed) { "error" } else { "not claimed" };
                    why = Some(here[0].message.clone());
                } else if Some(*i) == ran && after && cell == "ok" {
                    cell = "?";
                    why.get_or_insert_with(|| "used after the run stopped".to_string());
                } else if Some(*i) == ran && accepted && cell == "?" {
                    cell = "ok";
                }
                if cell == "?" && why.is_none() {
                    why = Some(unprobed(db, r, *i));
                }
                record.insert(name.clone(), json!(cell));
            }
            if let Some(why) = why {
                record.insert("why".into(), json!(why));
            }
            record
        })
        .collect();
    // The run as a whole: what it reported or did not read is no `ok` of any use.
    let summary = match (faults.first(), cut) {
        (Some(f), _) => {
            let cell = if f.claimed { "error" } else { "not claimed" };
            let more = match faults.len() {
                1 => String::new(),
                n => format!(" (and {} more)", n - 1),
            };
            Some((cell, f.at.clone(), format!("{}{more}", f.message)))
        }
        (None, Some(why)) => Some(("?", String::new(), why)),
        (None, None) => None,
    };
    if let Some((cell, at, why)) = summary {
        let mut record = Record::new();
        record.insert("use".into(), json!("(the run)"));
        record.insert("at".into(), json!(at));
        for (i, name) in &columns {
            record.insert(name.clone(), json!(if Some(*i) == ran { cell } else { "?" }));
        }
        let others = if columns.len() > 1 || ran.is_none() { ". The other releases were not run" } else { "" };
        record.insert("why".into(), json!(format!("{why}{others}")));
        records.push(record);
    }
    records
}

/// The rules whose errors stop a compile.
const STOPS: [&str; 12] = [
    "already-defined",
    "caused-library-error",
    "environment-mismatch",
    "math-still-open",
    "missing-end",
    "new-redefines",
    "not-defined",
    "option-clash",
    "raised-error",
    "undefined-control-sequence",
    "undefined-environment",
    "unguarded-recursion",
];

/// What makes the run fail.
struct Fault {
    path: String,
    line: u64,
    /// `file:line`.
    at: String,
    message: String,
    /// Whether what failed supports the run's engine: an engine it never claimed is no fault of its own.
    claimed: bool,
}

impl Fault {
    /// The fault stands at the row's place, or in a file the row's load brought in.
    fn at_row(&self, analysis: &Analysis, row: &texlive::Row) -> bool {
        if analysis.file_name(row.span.file) == self.path && u64::from(row.span.line) == self.line {
            return true;
        }
        let mut path = self.path.as_str();
        // a chain with no cycle passes each load at most once
        for _ in 0..analysis.facts.loads.len() {
            let loads = &analysis.facts.loads;
            let Some(load) = loads.iter().find(|l| l.file.is_some_and(|f| analysis.file_name(f) == path)) else {
                break;
            };
            if load.span == row.span && row.what.contains(&format!("{{{}}}", load.name)) {
                return true;
            }
            path = analysis.file_name(load.span.file);
        }
        false
    }
}

/// The run's errors and endless loops, TeX's fatal stop among them.
fn faults(analysis: &Analysis) -> Vec<Fault> {
    let field = |r: &Record, k: &str| r.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let engine = analysis.plugins.engine;
    // the files a fault may come from: the one it stands in, and the package its message says was being read
    let claimed = |path: &str, message: &str, stopped: Option<&str>| {
        let read = message.strip_prefix("reading ").and_then(|m| m.split_once(':')).map(|(name, _)| name);
        let loaded = analysis.facts.loads.iter().filter(|l| Some(l.name.as_str()) == read).filter_map(|l| l.file);
        let loaded = loaded.map(|f| analysis.file_name(f));
        !std::iter::once(path).chain(stopped).chain(loaded).any(|p| {
            let head = crate::util::head(Path::new(p), 16 * 1024).unwrap_or_default();
            let needs = engines_needed(&String::from_utf8_lossy(&head));
            !needs.is_empty() && !needs.contains(&engine)
        })
    };
    let fatal = match analysis.coverage().first() {
        Some(Gap::Fatal(at)) => Some(at),
        _ => None,
    };
    let stopped = fatal.map(|at| analysis.file_name(at.file));
    let mut out: Vec<Fault> = lint_facts(analysis, &STOPS)
        .iter()
        .filter(|r| field(r, "severity") == "error")
        .map(|r| {
            let (path, message) = (field(r, "path"), field(r, "message"));
            let line = r.get("line").and_then(|v| v.as_u64()).unwrap_or_default();
            let claimed = claimed(&path, &message, stopped);
            Fault { at: format!("{}:{line}", field(r, "file")), path, line, message, claimed }
        })
        .collect();
    if let Some(at) = fatal.filter(|_| out.is_empty()) {
        let path = analysis.file_name(at.file).to_string();
        let name = analysis.short_name(at.file);
        out.push(Fault {
            claimed: claimed(&path, "", None),
            path,
            line: at.line.into(),
            message: format!("TeX's fatal stop in {name}"),
            at: format!("{name}:{}", at.line),
        });
    }
    out
}

/// The line of the main file after which the run no longer is TeX's: its fatal stop or a loop that never ends.
fn stop(analysis: &Analysis, faults: &[Fault]) -> Option<(FileId, u32)> {
    let main = analysis.main_file;
    let fatal = match analysis.coverage().first() {
        Some(Gap::Fatal(at)) => Some(at),
        _ => None,
    };
    let looped = analysis.facts.diagnostics.iter().find(|d| d.code == "endless-loop" && d.severity == Sev::Warning);
    let at = fatal.or_else(|| looped.map(|d| d.origin.unwrap_or(d.span)))?;
    if at.file == main {
        return Some((main, at.line));
    }
    // inside a file it loads: where the document asked for it
    let line = faults.iter().filter(|f| f.path == analysis.file_name(main)).map(|f| f.line).min()?;
    Some((main, line as u32))
}

/// Why a cell of `row` is unknown.
fn unprobed(db: &dyn TlDb, row: &texlive::Row, i: usize) -> String {
    if db.name(&row.what).iter().any(|f| f.presence.at(i) == Avail::Yes) {
        return "defined another way there: `*` and `[…]` are not verified".to_string();
    }
    if row.what.contains("]{") {
        return "not a declared option of the package (a default handler may take it): not recorded".to_string();
    }
    // a load's row names its file; the command `\usepackage` itself does not
    let load =
        row.what.contains('{') && (row.what.starts_with("\\usepackage") || row.what.starts_with("\\documentclass"));
    let file = load.then(|| {
        let name = row.what.split_once('{').and_then(|(_, r)| r.split_once('}')).map_or("", |(n, _)| n);
        format!("{name}.{}", if row.what.starts_with("\\documentclass") { "cls" } else { "sty" })
    });
    let mut files: Vec<&str> = match &file {
        Some(f) => vec![f],
        None => db.name(&row.what).iter().map(|f| f.provider.file.rsplit('/').next().unwrap_or_default()).collect(),
    };
    files.sort_unstable();
    files.dedup();
    match files.as_slice() {
        [] => "no release's database records it".to_string(),
        [one] => format!("release not probed for {one}"),
        [one, rest @ ..] => format!("release not probed for {one} and {} more", rest.len()),
    }
}

/// The engines a file says it needs: `\RequireLuaTeX`, or a message such as "requires either
/// XeTeX or LuaTeX" (fontspec). "Don't use XeTeX" is no such message. None found means any engine.
pub fn engines_needed(head: &str) -> Vec<Engine> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        let engine = r"(Lua|Xe)(?:La)?TeX";
        Regex::new(&format!(
            r"(?i)\\Require(Lua|Xe)TeX\b|requires?[\s~]+(?:either[\s~]+)?{engine}(?:[\s~]+or[\s~]+{engine})?|use[\s~]+{engine}(?:[\s~]+or[\s~]+{engine})?[\s~]+instead|{engine}[\s~]+(?:is[\s~]+)?required"
        ))
        .unwrap()
    });
    let mut out = Vec::new();
    for line in head.lines().map(uncommented) {
        // `\def\RequireLuaTeX` (iftex) defines the test, it does not ask for it.
        let asked = |c: &regex::Captures| !line[..c.get(0).map_or(0, |m| m.start())].trim_end().ends_with("def");
        for name in re.captures_iter(line).filter(asked).flat_map(|c| c.iter().skip(1).flatten().collect::<Vec<_>>()) {
            let engine = if name.as_str().eq_ignore_ascii_case("lua") { Engine::LuaTeX } else { Engine::XeTeX };
            if !out.contains(&engine) {
                out.push(engine);
            }
        }
    }
    out
}

/// [`records`] for the CLI: runs what the database has not seen yet, and fails where it cannot answer.
pub fn answer(analysis: &Analysis) -> Result<(Vec<Record>, Option<String>), String> {
    texlive::complete(analysis)?;
    let db = texlive::open(&analysis.settings)
        .ok_or("no TeX Live version database here: `satex cache tlver fetch` downloads one")?;
    let absent = absent(analysis, &*db)?;
    let missing = (!absent.is_empty())
        .then(|| format!("no data for TeX Live {}: `satex cache tlver fetch` downloads them", absent.join(", ")));
    // Releases the database has answer all the same: only an ask it has nothing of fails.
    let some = texlive::selected(analysis, &*db)?.is_none_or(|set| (0..db.versions().len()).any(|i| set.has(i)));
    match missing {
        Some(why) if !some => Err(why),
        missing => Ok((records(analysis, &*db), missing)),
    }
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
    let bold = crate::util::style::STRONG;
    let Some(first) = records.first() else { return String::new() };
    let releases: Vec<&String> = first.keys().filter(|k| !["use", "at", "why"].contains(&k.as_str())).collect();
    let placed = first.contains_key("at");
    let cell = |r: &Record, k: &str| r.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let wide = |k: &str| records.iter().map(|r| cell(r, k).chars().count()).max().unwrap_or(0).max(k.len());
    let (uses, widths) = (wide("use"), releases.iter().map(|k| wide(k)).collect::<Vec<_>>());
    let mut out = format!("{bold}{:<uses$}", "use");
    for (k, w) in releases.iter().zip(&widths) {
        out += &format!("  {k:<w$}");
    }
    let whys = records.iter().any(|r| r.contains_key("why"));
    let places = if placed { wide("at") } else { 0 };
    out += &match (placed, whys) {
        (true, true) => format!("  {:<places$}  why{bold:#}\n", "at"),
        (true, false) => format!("  at{bold:#}\n"),
        _ => format!("{bold:#}\n"),
    };
    for r in records {
        out += &format!("{:<uses$}", cell(r, "use"));
        for (k, w) in releases.iter().zip(&widths) {
            out += &format!("  {:<w$}", cell(r, k));
        }
        out += &match (placed, r.contains_key("why")) {
            (true, true) => format!("  {:<places$}  {}\n", cell(r, "at"), cell(r, "why")),
            (true, false) => format!("  {}\n", cell(r, "at")),
            _ => "\n".into(),
        };
    }
    out
}
