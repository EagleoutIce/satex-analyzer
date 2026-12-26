//! `texlive-compat`: what the document uses that some TeX Live release in the
//! configured range lacks. Answers come from the version database ([`crate::tlver`]),
//! never from a table here. Each release answers yes, no or unknown. Only a definite
//! no warns, and unknown is one info, never "ok".

use super::{Category, Ref, Report, Rule, Severity, Source};
use crate::analysis::machine::Analysis;
use crate::engine::tex::{Span, Sym};
use crate::linter::bibdb::file_name as base;
use crate::project::config::Profile;
use crate::tlver::{Avail, TlDb, VerSet};
pub use satex_reports::linter::texlive::*;
use std::collections::HashSet;

pub static RULES: &[Rule] = &[
    Rule {
        code: "texlive-compat",
        since: "0.2.11",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "not in every TeX Live release supported",
        explanation: "\
The document uses a command, environment, key, package, option, package date
or rollback that a TeX Live release in the supported range does not have:
`\\NewDocumentCommand` needs
`xparse` before the LaTeX kernel of 2020-10-01, and `\\usepackage{p}[2022/01/01]`
fails with every release that ships an older `p`.  The range is
`texlive: {min: 2020, max: latest}` or `texlive: {years: [2019, 2025]}` in
`satex.yaml`, or `lint --texlive 2020..`. Without one the rule is off.
`satex query compat` prints the whole table.

The answers come from the TeX Live version database (`satex cache tlver`), which
records what each release's files define.  A release the database cannot
answer for is reported once as unverified, never as fine.  The rule skips
what the document defines itself, names its text does not spell (a listing's
letters, font names), loads the kernel makes for it, and what it uses under a
version test such as
`\\IfFormatAtLeastTF`, which picks the code for each release itself.  Of a
package or class it also asks the names its text spells in code the run did
not execute, such as the body of a command no one calls, and reports those
only where one release has the name and another lacks it.  Without a
database, or without data for a release asked for, it says so.  It
checks the files the run read: a release that loads a command through other
files than this one is outside its view.

Fix by loading the package that provides the command in the older releases,
guarding the use with `\\IfFormatAtLeastTF`, or raising `texlive.min`.",
        references: &[Ref { source: Source::LatexNews, at: "issues 31–42" }],
        fixes: &[],
        engines: &[],
        run: compat,
    },
    Rule {
        code: "texlive-name-clash",
        since: "0.2.11",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "a name other TeX Live packages define too",
        explanation: "\
The package or class under analysis defines a name that other files of TeX
Live define as well, so a document loading both gets only one of the two
meanings.  It is an error when one side refuses a defined name: the second
`\\newcommand\\openbox` stops with `Command \\openbox already defined`.  It is a
warning when both overwrite or keep (`\\def`, `\\providecommand`): the file
loaded last wins, silently.  The finding names the files most often loaded
first.  Only names the package makes on its own path, new to the run, count.

The answers come from the TeX Live version database (`satex cache tlver`), over the
releases `texlive` selects, else over all it holds.  Without a database the
rule says so once.  A release whose extraction did not settle every file is
named: a file the database lacks may define the name too.

Fix by renaming the command with a prefix of the package, or by defining it
only where the other package is absent.",
        references: &[],
        fixes: &[],
        engines: &[],
        run: clash,
    },
];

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

fn compat(report: &mut Report) {
    let analysis = report.analysis();
    let Ok(Some(_)) = analysis.settings.texlive.wanted() else { return };
    match open(&analysis.settings) {
        Some(db) => run_with(report, &*db),
        None => {
            let message = "compatibility with older TeX Live is not checked: no version database".into();
            report.add_as(
                Severity::Info,
                Span::default(),
                "texlive",
                message,
                Some("`satex cache tlver fetch`".into()),
            );
        }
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
    let absent = crate::queries::compat::absent(analysis, db).unwrap_or_default();
    if !absent.is_empty() {
        let message = format!("not checked for TeX Live {}: the version database has no data", absent.join(", "));
        report.add_as(Severity::Info, Span::default(), "texlive", message, None);
    }
    let rows = rows(analysis, db);
    for (row, unclaimed) in rows.iter().zip(unclaimed(analysis, db, &rows)) {
        if let Some(message) = message(db, row, unclaimed.not_in(set)).filter(|_| report.wanted(row.span)) {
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
        report.add_as(Severity::Info, first.span, "texlive", message, Some("`satex query compat` lists them".into()));
    }
}

/// A finding of `texlive-name-clash`, for the rule and its tests.
pub struct Clash {
    pub span: Span,
    pub name: String,
    pub severity: Severity,
    pub message: String,
}

/// The names the analyzed package or class introduces on its own path, first definition each:
/// spelled in its main file, certain, new to the run, no option.
// TODO(footprint): once `analysis::footprint` lands, take these from `Footprint::file(main).writes`
// (certain, guard not `Later`, not read before) and the other side's guard from its `Test` flag.
fn introduced(analysis: &Analysis) -> Vec<&crate::analysis::facts::Definition> {
    let mut seen = HashSet::new();
    let first = analysis
        .facts
        .defs
        .iter()
        .filter(|d| d.span.file == analysis.main_file && d.spelled && d.tag != "option" && seen.insert(d.name));
    // what the format or another file of the run may have defined is no name of the package's own
    let kernel = |s: Sym| analysis.kernel.as_ref().is_some_and(|k| k.is_defined(s));
    let elsewhere: HashSet<Sym> =
        analysis.facts.defs.iter().filter(|d| d.span.file != analysis.main_file).map(|d| d.name).collect();
    let new = |d: &&crate::analysis::facts::Definition| !d.redefines && !kernel(d.name) && !elsewhere.contains(&d.name);
    let names: Vec<_> = first.filter(|d| d.certain && d.stated).filter(new).collect();
    // `\endX` beside `\X`: one environment
    let ours: HashSet<Sym> = names.iter().map(|d| d.name).collect();
    let half = |d: &&crate::analysis::facts::Definition| {
        let cs = analysis.interner.name(d.name);
        cs.strip_prefix("end").and_then(|x| analysis.interner.lookup(x)).is_some_and(|x| ours.contains(&x))
    };
    names.iter().filter(|d| !half(d)).copied().collect()
}

/// The clashes of the analyzed package or class with the files of `db`, `None` without a database.
pub fn clashes(analysis: &Analysis, db: Option<&dyn TlDb>) -> Vec<Clash> {
    use crate::linter::shared::{Guard as Definer, guard};
    let names = introduced(analysis);
    let Some(first) = names.first().map(|d| d.span) else { return Vec::new() };
    let info = |message: String| Clash { span: first, name: "texlive".into(), severity: Severity::Info, message };
    let Some(db) = db else {
        let message = format!("no TeX Live version database: {} names unchecked for clashes", names.len());
        return vec![info(message)];
    };
    let set = match selected(analysis, db) {
        Ok(Some(set)) => set,
        Ok(None) => VerSet::of(0..db.versions().len()),
        Err(e) => return vec![Clash { severity: Severity::Error, ..info(e) }],
    };
    let stem = |p: &str| base(p).rsplit_once('.').map_or(base(p), |(s, _)| s).to_string();
    let own = stem(analysis.file_name(analysis.main_file));
    let mut out = Vec::new();
    for def in &names {
        let cs = analysis.interner.cs(def.name);
        // per other file: its flags and the selected releases holding the name
        let mut others: Vec<(String, u8, VerSet)> = Vec::new();
        for f in db.name(&cs).iter().filter(|f| stem(&f.provider.file) != own) {
            let present = f.presence.present.and(set);
            match others.iter_mut().find(|o| o.0 == f.provider.file) {
                Some(o) => (o.1, o.2) = (o.1 | f.flags.0, o.2.or(present)),
                None if !present.is_empty() => others.push((f.provider.file.clone(), f.flags.0, present)),
                None => {}
            }
        }
        if others.is_empty() {
            continue;
        }
        let mut rank: Vec<(std::cmp::Reverse<usize>, &str)> = others
            .iter()
            .map(|o| (std::cmp::Reverse(crate::linter::shared::users_of(analysis, base(&o.0))), base(&o.0)))
            .collect();
        rank.sort();
        let shown = analysis.settings.texlive.clash_files.max(1);
        let mut files = rank.iter().take(shown).map(|r| r.1).collect::<Vec<_>>().join(", ");
        if rank.len() > shown {
            files.push_str(&format!(" and {} more", rank.len() - shown));
        }
        let within = others.iter().fold(VerSet::default(), |s, o| s.or(o.2));
        if within != set {
            files.push_str(&format!(" (TeX Live {})", years(db, &within.iter().collect::<Vec<_>>())));
        }
        let what = match crate::queries::query::environment_name(analysis, def.name) {
            Some(env) => format!("environment `{env}`"),
            None => format!("`{cs}`"),
        };
        let theirs = others.iter().fold(0, |f, o| f | o.1);
        let by = analysis.interner.cs(def.by);
        let (severity, mut why) = match guard(&by) {
            Definer::Refuses => (Severity::Error, format!("loading one of them first stops `{by}` here with \"already defined\"")),
            _ if theirs & crate::tlver::Flags::TEST != 0 => (
                Severity::Error,
                "their definition tests the name, so loaded after this package it raises \"already defined\" or keeps this one".into(),
            ),
            Definer::Keeps => (Severity::Warning, format!("`{by}` here keeps theirs when they load first")),
            Definer::Blind => (Severity::Warning, "the file loaded last wins".into()),
        };
        if theirs == 0 {
            why.push_str(" (how they define it is not recorded)");
        }
        out.push(Clash {
            span: def.span,
            name: cs.to_string(),
            severity,
            message: format!("{what} is also defined by {files}: {why}"),
        });
    }
    // a release with unsettled files may hold more definers than the database names
    let open: Vec<usize> = set
        .iter()
        .filter(|&i| db.runs().get(i).is_none_or(|r| !r.partial.is_empty() || !r.failed.is_empty() || r.unrun > 0))
        .collect();
    if !open.is_empty() {
        let message = format!(
            "{} names checked against a partial database for TeX Live {}: files it did not settle may define them too",
            names.len(),
            years(db, &open)
        );
        out.push(info(message));
    }
    out
}

fn clash(report: &mut Report) {
    let analysis = report.analysis();
    if !matches!(analysis.settings.profile, Some(Profile::Package | Profile::Class)) {
        return;
    }
    let db = open(&analysis.settings);
    for c in clashes(analysis, db.as_deref()) {
        if report.wanted(c.span) {
            report.add_as(c.severity, c.span, &c.name, c.message, None);
        }
    }
}
