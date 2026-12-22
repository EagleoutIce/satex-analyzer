//! `texlive-compat`: what the document uses that some TeX Live release in the
//! configured range lacks. Answers come from the version database ([`crate::tlver`]),
//! never from a table here. Each release answers yes, no or unknown. Only a definite
//! no warns, and unknown is one info, never "ok".

use std::collections::HashSet;

use super::{Category, Ref, Report, Rule, Severity, Source};
use crate::analysis::facts::MeaningKind;
use crate::analysis::machine::Analysis;
use crate::engine::builtins::LoadKind;
use crate::engine::tex::{CatcodeTable, FileId, Span, Sym};
use crate::linter::fix::{Edits, Pos, Scan, Sources};
use crate::tlver::{Avail, Presence, TlDb, VerSet};

pub static RULES: &[Rule] = &[
    Rule {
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
`satex query compat` prints the whole table.

The answers come from the TeX Live version database (`satex cache tlver`), which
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
    // the document made to load a package alone is none of the author's: its loads and calls are no uses
    let made = |f: usize| analysis.files[f].path == crate::analysis::machine::ALONE;
    let own: Vec<bool> = (0..analysis.files.len()).map(|f| analysis.project_file(f as FileId) && !made(f)).collect();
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

/// The braced arguments of a document call to the format's version test: the document picks their code per release.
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

/// Runs the packages and classes the document loaded from this installation that no database
/// layer has run yet ([`crate::tlver::extract::on_demand`]), so their cells are computed, not
/// unknown. Only `satex query compat` does this: a lint never runs anything.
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
    use crate::project::config::Profile;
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
