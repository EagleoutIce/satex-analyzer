//! `texlive-compat`: what the document uses that some TeX Live release in
//! the configured range lacks. The answers come from the version database
//! ([`crate::tlver`]), built from real releases, never from a table here.
//! Each release answers yes, no or unknown, and only a definite no is a
//! warning: what the database cannot answer is one info, never "ok".

use std::collections::HashSet;

use super::{Category, Ref, Report, Rule, Severity, Source};
use crate::analysis::facts::MeaningKind;
use crate::analysis::machine::Analysis;
use crate::engine::builtins::LoadKind;
use crate::engine::tex::{CatcodeTable, FileId, Span};
use crate::linter::fix::{Edits, Pos, Scan, Sources};
use crate::tlver::{Avail, Presence, TlDb, VerSet};

pub static RULES: &[Rule] = &[Rule {
    code: "texlive-compat",
    since: "0.2.11",
    category: Category::Correctness,
    severity: Severity::Warning,
    summary: "not in every TeX Live release supported",
    explanation: "\
The document uses a command, package, option or package date that a TeX Live
release in the supported range does not have: `\\NewDocumentCommand` needs
`xparse` before the LaTeX kernel of 2020-10-01, and `\\usepackage{p}[2022/01/01]`
fails with every release that ships an older `p`.  The range is
`texlive: {min: 2020, max: latest}` or `texlive: {years: [2019, 2025]}` in
`satex.yaml`, or `lint --texlive 2020..`. Without one the rule is off.
`satex compat` prints the whole table.

The answers come from the TeX Live version database (`satex tlver`), which
records what each release's files define.  A release the database cannot
answer for is reported once as unverified, never as fine.  The rule skips
what the document defines itself and uses under a version test such as
`\\IfFormatAtLeastTF`, which picks the code for each release itself.  It
checks the files the run read: a release that loads a command through other
files than this one is outside its view.

Fix by loading the package that provides the command in the older releases,
guarding the use with `\\IfFormatAtLeastTF`, or raising `texlive.min`.",
    references: &[Ref { source: Source::LatexNews, at: "issues 31–42" }],
    fixes: &[],
    engines: &[],
    run: compat,
}];

/// One use the document makes, and each database release's answer for it.
pub struct Row {
    /// `\NewDocumentCommand`, `\usepackage{p}`, `\usepackage[o]{p}`, `\usepackage{p}[date]`.
    pub what: String,
    pub span: Span,
    pub cells: Vec<Avail>,
    /// Held by the format: its releases are named with their kernel date.
    pub kernel: bool,
}

/// The releases `settings.texlive` asks for, `None` when the rule is off.
pub fn selected(analysis: &Analysis, db: &dyn TlDb) -> Result<Option<VerSet>, String> {
    Ok(analysis.settings.texlive.wanted()?.map(|(min, max, list)| db.select(min, max, list)))
}

/// Every use the document's own files make that the database can speak to, in source order.
pub fn rows(analysis: &Analysis, db: &dyn TlDb) -> Vec<Row> {
    let n = db.versions().len();
    let cells = |f: &dyn Fn(usize) -> Avail| (0..n).map(f).collect::<Vec<_>>();
    let mut rows = Vec::new();
    let sources = Sources::default();
    let edits = Edits { analysis, sources: &sources };
    let own: Vec<bool> = (0..analysis.files.len()).map(|f| analysis.project_file(f as FileId)).collect();
    let own = |s: Span| own.get(usize::from(s.file)).copied().unwrap_or(false);
    // a load the kernel or a package makes (`epstopdf-base` from latex.ltx) is none of the document's
    for load in
        analysis.facts.loads.iter().filter(|l| l.kind.is_package() && l.depth == 0 && l.by.is_none() && own(l.span))
    {
        let ext = if load.kind == LoadKind::Class { "cls" } else { "sty" };
        let file = format!("{}.{ext}", load.name);
        let fact = db.package(&file);
        let has = |i| fact.map_or(Avail::Unknown, |f| f.presence.at(i));
        let head = if ext == "cls" { "documentclass" } else { "usepackage" };
        let row = |what, cells, rows: &mut Vec<Row>| rows.push(Row { what, span: load.span, cells, kernel: false });
        row(format!("\\{head}{{{}}}", load.name), cells(&has), &mut rows);
        let required = load.required.clone().or_else(|| edits.load_date(load.span));
        if let (Some(date), Some(fact)) = (&required, fact) {
            let at = |i: usize| {
                let year = db.versions()[i].year;
                let ident = fact.idents.iter().filter(|(from, ..)| *from <= year).max_by_key(|(from, ..)| *from);
                let fresh = |d: &str| match d.is_empty() {
                    true => Avail::Unknown,
                    false if digits(d) >= digits(date) => Avail::Yes,
                    false => Avail::No,
                };
                both(has(i), ident.map_or(Avail::Unknown, |(_, d, _)| fresh(d)))
            };
            row(format!("\\{head}{{{}}}[{date}]", load.name), cells(&at), &mut rows);
        }
        for option in &load.options {
            let option = option.split('=').next().unwrap_or_default().trim();
            let known = db.option(&file, option);
            // an option no release declares is one the database cannot see (a key, `\DeclareOption*`)
            if known.present.0 != 0 {
                row(format!("\\{head}[{option}]{{{}}}", load.name), cells(&|i| both(has(i), known.at(i))), &mut rows);
            }
        }
    }
    let read: HashSet<&str> = analysis.files.iter().map(|f| base(&f.path)).collect();
    // per name: 0 never defined in the run (the format's), 1 by a package, 2 by the document
    let mut defined = vec![0u8; analysis.interner.len()];
    for def in analysis.facts.defs.iter() {
        let at = &mut defined[def.name.0 as usize];
        *at = (*at).max(1 + u8::from(own(def.span)));
    }
    let guarded = guards(analysis, &edits, &own);
    let private = analysis.settings.texlive.private;
    let mut seen = HashSet::new();
    for use_ in analysis.facts.expansions.iter() {
        // a meaning the run could not settle is no evidence either way
        let settled = !use_.meaning.undefined() && use_.meaning != MeaningKind::Unknown;
        if !own(use_.span) || !settled || defined[use_.name.0 as usize] == 2 {
            continue;
        }
        let cs = analysis.interner.cs(use_.name);
        let hidden = !private && (cs.contains('@') || cs.contains("__"));
        if hidden || guarded.iter().any(|g| g.holds(use_.span)) || !seen.insert(use_.name) {
            continue;
        }
        let facts = db.name(&cs);
        let reached: Vec<Presence> = facts
            .iter()
            .filter(|f| f.kind == crate::tlver::NameKind::Primitive || read.contains(base(&f.provider.file)))
            .map(|f| f.presence)
            .collect();
        let at = |i: usize| {
            let answers = reached.iter().map(|p| p.at(i));
            answers.fold(if reached.is_empty() { Avail::Unknown } else { Avail::No }, either)
        };
        rows.push(Row { what: cs, span: use_.span, cells: cells(&at), kernel: defined[use_.name.0 as usize] == 0 });
    }
    rows
}

/// Present only if the package and what it is asked for are.
fn both(a: Avail, b: Avail) -> Avail {
    match (a, b) {
        (Avail::No, _) | (_, Avail::No) => Avail::No,
        (Avail::Yes, Avail::Yes) => Avail::Yes,
        _ => Avail::Unknown,
    }
}

/// Present if one provider has it.
fn either(a: Avail, b: Avail) -> Avail {
    match (a, b) {
        (Avail::Yes, _) | (_, Avail::Yes) => Avail::Yes,
        (Avail::No, Avail::No) => Avail::No,
        _ => Avail::Unknown,
    }
}

fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// A date's digits: `2022-01-01` and `2022/01/01` alike.
fn digits(date: &str) -> String {
    date.chars().filter(char::is_ascii_digit).collect()
}

/// The braced arguments of a call in the document's files that runs the
/// format's version test: their code is chosen per release by the document.
struct Guard {
    file: crate::engine::tex::FileId,
    from: Pos,
    to: Pos,
}

impl Guard {
    fn holds(&self, s: Span) -> bool {
        s.file == self.file && (self.from..self.to).contains(&Pos::of(s))
    }
}

fn guards(analysis: &Analysis, edits: &Edits, own: &dyn Fn(Span) -> bool) -> Vec<Guard> {
    // `\@ifl@t@r` is the one date test every `\IfFormatAtLeastTF` and `\@ifpackagelater` runs
    let Some(test) = analysis.interner.lookup("@ifl@t@r") else { return Vec::new() };
    // every name whose text reaches the test: callers added pass by pass, a few passes deep
    let mut tests = vec![false; analysis.interner.len()];
    tests[test.0 as usize] = true;
    let mut grew = true;
    while grew {
        grew = false;
        for (from, to) in analysis.calls.edges() {
            if tests[to.0 as usize] && !tests[from.0 as usize] {
                (tests[from.0 as usize], grew) = (true, true);
            }
        }
    }
    let mut out = Vec::new();
    for e in analysis.facts.expansions.iter().filter(|e| own(e.span) && tests[e.name.0 as usize]) {
        let Some((_, text)) = edits.text(e.span.file) else { continue };
        let Some(mut scan) = Scan::at(&text, Pos::of(e.span), CatcodeTable::latex()) else { continue };
        scan.advance();
        let groups: Vec<_> = std::iter::from_fn(|| scan.group()).take(4).collect();
        if let (Some(first), Some(last)) = (groups.first(), groups.last()) {
            out.push(Guard { file: e.span.file, from: first.start, to: last.end });
        }
    }
    out
}

/// The releases of `set` as `2019, 2020`.
fn years(db: &dyn TlDb, set: &[usize]) -> String {
    set.iter().map(|&i| db.versions()[i].year.to_string()).collect::<Vec<_>>().join(", ")
}

/// What a row with a definite no in `set` says, `None` when it has none.
pub fn message(db: &dyn TlDb, row: &Row, set: VerSet) -> Option<String> {
    let index: Vec<usize> = (0..row.cells.len()).filter(|&i| set.has(i)).collect();
    let no: Vec<usize> = index.iter().copied().filter(|&i| row.cells[i] == Avail::No).collect();
    let (&first, &last) = (no.first()?, no.last()?);
    let yes = |i: Option<&usize>| i.copied().filter(|&i| row.cells[i] == Avail::Yes);
    // the release right after the last no, or right before the first, has it: a boundary
    let after =
        yes(index.iter().find(|&&i| i > last)).filter(|_| no.len() == index.iter().take_while(|&&i| i <= last).count());
    let before =
        yes(index.iter().rev().find(|&&i| i < first)).filter(|_| index.iter().all(|&i| i < first || no.contains(&i)));
    let named = |i: usize| {
        let v = &db.versions()[i];
        if row.kernel {
            format!("TeX Live {} (kernel {})", v.year, v.kernel_date)
        } else {
            format!("TeX Live {}", v.year)
        }
    };
    let what = &row.what;
    Some(match (after, before) {
        (Some(y), _) => format!("`{what}` needs {} or newer: not in {}", named(y), years(db, &no)),
        (_, Some(y)) => format!("`{what}` is gone from {}: last in {}", years(db, &no), named(y)),
        _ => format!("`{what}` is not in TeX Live {}", years(db, &no)),
    })
}

/// The rows some release of `set` cannot answer for, and those releases.
pub fn unverified(rows: &[Row], set: VerSet) -> (Vec<&Row>, Vec<usize>) {
    let open = |r: &Row| (0..r.cells.len()).filter(|&i| set.has(i) && r.cells[i] == Avail::Unknown).collect::<Vec<_>>();
    let rows: Vec<&Row> = rows.iter().filter(|r| !open(r).is_empty()).collect();
    let mut versions: Vec<usize> = rows.iter().flat_map(|r| open(r)).collect();
    versions.sort_unstable();
    versions.dedup();
    (rows, versions)
}

/// Runs, on this installation, the packages and classes the document loaded from it
/// that no layer of the database has run yet ([`crate::tlver::extract::on_demand`]):
/// their cells for this release are then computed, not unknown. Only for `satex
/// compat`: a lint never runs anything.
pub fn complete(analysis: &Analysis) -> Result<(), String> {
    let settings = &analysis.settings;
    let Some(cache) = settings.cache.dir.clone().or_else(crate::caches::format::default_cache_dir) else {
        return Ok(());
    };
    // each loaded file's installation: the folder above it holding `tlpkg/texlive.tlpdb`
    let mut wanted: std::collections::BTreeMap<std::path::PathBuf, Vec<String>> = Default::default();
    for path in analysis.facts.loads.iter().filter(|l| l.kind.is_package()).filter_map(|l| l.path.as_deref()) {
        let path = std::path::Path::new(path);
        if let Some(root) = path.ancestors().find(|a| a.join("tlpkg/texlive.tlpdb").is_file()) {
            wanted.entry(root.to_path_buf()).or_default().push(base(&path.to_string_lossy()).to_string());
        }
    }
    for (root, mut files) in wanted {
        files.sort();
        files.dedup();
        crate::tlver::extract::on_demand(&cache, &root, &files).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The version database under the satex cache, `None` without one.
pub fn open(settings: &crate::project::config::Config) -> Option<Box<dyn TlDb>> {
    let dir = settings.cache.dir.clone().or_else(crate::caches::format::default_cache_dir)?;
    crate::tlver::load(&dir).ok()
}

fn compat(report: &mut Report) {
    let analysis = report.analysis();
    let Ok(Some(_)) = analysis.settings.texlive.wanted() else { return };
    if let Some(db) = open(&analysis.settings) {
        run_with(report, &*db);
    }
}

/// The rule against `db`: what [`compat`] does once the database is open.
pub fn run_with(report: &mut Report, db: &dyn TlDb) {
    let analysis = report.analysis();
    let set = match selected(analysis, db) {
        Ok(Some(set)) => set,
        Ok(None) => return,
        Err(e) => return report.add(Span::default(), "texlive", e, None),
    };
    let rows = rows(analysis, db);
    for row in &rows {
        if let Some(message) = message(db, row, set).filter(|_| report.wanted(row.span)) {
            report.add(row.span, &row.what, message, None);
        }
    }
    let (open, versions) = unverified(&rows, set);
    if let Some(first) = open.first() {
        let message = format!(
            "{} uses could not be checked for TeX Live {}: not in the version database",
            open.len(),
            years(db, &versions)
        );
        report.add_as(Severity::Info, first.span, "texlive", message, Some("`satex compat` lists them".into()));
    }
}
