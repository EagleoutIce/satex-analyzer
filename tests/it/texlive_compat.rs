//! `texlive-compat` against an in-memory version database. A release lacking a feature is a
//! warning naming the release. What the database cannot answer is never "ok". The document's
//! own definitions and version tests keep a use out of the report.

use satex::analysis::machine::Machine;
use satex::linter::texlive::{message, rows, unverified};
use satex::project::config::{Config, Load};
use satex::tlver::Db;
use satex::tlver::testdb::Mem;
use satex::tlver::{Avail, NameKind, TlDb};

const KERNEL: &str = "tex/latex/base/latex.ltx";

/// Releases 2019, 2022 and 2025 with their kernel dates, as the images ship them.
fn releases() -> Mem {
    Mem::new().version(2019, "2020-02-02").version(2022, "2022-11-01").version(2025, "2025-11-01")
}

/// The messages `db` gives for a document with `preamble` and `body`, over every release. The rule
/// reads its file text (a version test's arguments, a load's date) from the document.
fn findings(db: &Db, preamble: &str, body: &str) -> Vec<String> {
    let document = format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let directory = crate::support::tmp_root().join("satex-texlive-compat").join(format!(
        "{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let main = directory.join("main.tex");
    std::fs::write(&main, &document).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(&document, Some(&main), &cfg);
    let set = db.select(None, None, &[]);
    let found = rows(&analysis, db).iter().filter_map(|r| message(db, r, set)).collect();
    let _ = std::fs::remove_dir_all(&directory);
    found
}

/// The kernel's `\NewDocumentCommand` before 2020-10-01 came only from xparse: without it a document
/// fails on TeX Live 2019 (h5: `Undefined control sequence` there), named by its kernel date.
#[test]
fn kernel_command_newer_than_the_oldest_release() {
    let db = releases()
        .name("\\NewDocumentCommand", KERNEL, NameKind::Macro, &[2022, 2025])
        .name("\\NewDocumentCommand", "tex/latex/l3packages/xparse/xparse.sty", NameKind::Macro, &[2019, 2022, 2025])
        .build();
    let found = findings(&db, "\\NewDocumentCommand\\hi{m}{#1}\n", "\\hi{x}");
    assert_eq!(found, ["`\\NewDocumentCommand` needs TeX Live 2022 (kernel 2022-11-01) or newer: not in 2019"]);
}

/// With xparse loaded the 2019 release has the command through it: a
/// provider the run reads counts, whichever file it is.
#[test]
fn a_package_the_document_loads_provides_it_in_old_releases() {
    if !crate::support::installed_file_has("xparse.sty", "") {
        return;
    }
    let db = releases()
        .name("\\NewDocumentCommand", KERNEL, NameKind::Macro, &[2022, 2025])
        .name("\\NewDocumentCommand", "tex/latex/l3packages/xparse/xparse.sty", NameKind::Macro, &[2019, 2022, 2025])
        .build();
    assert_eq!(
        findings(&db, "\\usepackage{xparse}\n\\NewDocumentCommand\\hi{m}{#1}\n", "\\hi{x}"),
        Vec::<String>::new()
    );
}

/// A command the newest release dropped is named with the last release that
/// had it. `\\section` is article.cls's, not the kernel's: no kernel date.
#[test]
fn command_removed_in_the_newest_release() {
    let db = releases().name("\\section", "tex/latex/base/article.cls", NameKind::Macro, &[2019, 2022]).build();
    assert_eq!(findings(&db, "", "\\section{A}"), ["`\\section` is gone from 2025: last in TeX Live 2022"]);
}

/// A package one release lacks, or a date older releases do not reach: each its own finding. An
/// option counts as missing only where its package is. A release may still take it as a key or
/// through `\\DeclareOption*`, so it is `?`. An option no release declares is outside the database.
#[test]
fn package_presence_date_and_option() {
    let db = releases()
        .package("amsmath.sty", &[2022, 2025], &[(2022, "2022/04/08", "v2.17n"), (2025, "2025/06/16", "v2.17x")])
        .package("graphicx.sty", &[2019, 2022, 2025], &[(2019, "2019/11/30", "v1.2a"), (2022, "2021/09/16", "v1.2d")])
        .name("\\ds@fleqn", "tex/latex/amsmath/amsmath.sty", NameKind::Macro, &[2025])
        .build();
    let document = "\\usepackage[fleqn, keyval=1]{amsmath}\n\\usepackage{graphicx}[2020/01/01]\n";
    assert_eq!(
        findings(&db, document, "x"),
        [
            "`\\usepackage{amsmath}` needs TeX Live 2022 or newer: not in 2019",
            "`\\usepackage[fleqn]{amsmath}` is not in TeX Live 2019",
            "`\\usepackage{graphicx}[2020/01/01]` needs TeX Live 2022 or newer: not in 2019",
        ]
    );
}

/// A use under `\IfFormatAtLeastTF` is the document's own polyfill: each
/// release takes the branch its kernel date picks, so none is reported.
#[test]
fn a_version_test_guards_its_branches() {
    let db = releases().name("\\NewDocumentCommand", KERNEL, NameKind::Macro, &[2022, 2025]).build();
    let preamble = "\\IfFormatAtLeastTF{2020-10-01}{\\NewDocumentCommand\\hi{m}{#1}}{\\newcommand\\hi[1]{#1}}\n";
    assert_eq!(findings(&db, preamble, "\\hi{x}"), Vec::<String>::new());
}

/// A name the document defines itself is the document's, whatever the
/// releases ship under that name.
#[test]
fn the_documents_own_definition_shadows_the_release() {
    let db = releases().name("\\mytool", KERNEL, NameKind::Macro, &[2025]).build();
    assert_eq!(findings(&db, "\\def\\mytool{x}\n", "\\mytool"), Vec::<String>::new());
}

/// A release whose extraction failed answers `?`: no warning, one
/// unverified row, and the release named among those left open.
#[test]
fn unknown_is_never_ok_and_never_a_warning() {
    let db = releases().name_unknown("\\section", KERNEL, NameKind::Macro, &[2022, 2025], &[2019]).build();
    let document = "\\documentclass{article}\n\\begin{document}\n\\section{A}\n\\end{document}\n";
    let analysis = Machine::analyze(document, None, &crate::support::config());
    let (all, set) = (rows(&analysis, &db), db.select(None, None, &[]));
    assert!(all.iter().all(|r| message(&db, r, set).is_none()));
    let (open, versions) = unverified(&all, set);
    assert!(open.iter().any(|r| r.what == "\\section"), "{:?}", open.iter().map(|r| &r.what).collect::<Vec<_>>());
    let section = all.iter().find(|r| r.what == "\\section").unwrap();
    assert_eq!(section.cells, [Avail::Unknown, Avail::Yes, Avail::Yes]);
    assert!(versions.contains(&0));
    // a name the database has never seen is unknown in every release
    assert!(open.iter().any(|r| r.what == "\\begin"));
}

/// The range restricts the check: 2022.. leaves the 2019-only gap out.
#[test]
fn the_range_leaves_older_releases_out() {
    let db = releases().name("\\section", KERNEL, NameKind::Macro, &[2022, 2025]).build();
    let analysis = Machine::analyze(
        "\\documentclass{article}\n\\begin{document}\n\\section{A}\n\\end{document}\n",
        None,
        &crate::support::config(),
    );
    let set = db.select(Some(2022), None, &[]);
    assert!(rows(&analysis, &db).iter().all(|r| message(&db, r, set).is_none()));
}

/// Without a version database the rule stays silent even with a range set:
/// no database is no finding, never a guess.
#[test]
fn no_database_is_silent() {
    let mut cfg = crate::support::config();
    cfg.texlive.min = Some(2019);
    cfg.cache.dir = Some(crate::support::tmp_root().join(format!("satex-tlver-none-{}", std::process::id())));
    let analysis = Machine::analyze(
        "\\documentclass{article}\n\\begin{document}\n\\NewDocumentCommand\\x{}{}\n\\end{document}\n",
        None,
        &cfg,
    );
    assert!(satex::linter::lint(&analysis).iter().all(|r| r["code"] != "texlive-compat"));
}

/// Counts the lookups the rule makes of the database it wraps: the rule's cost, as the work it does, the same on
/// any machine (a wall-clock bound failed on a loaded CI runner: 12.8 ms of 10).
struct Counted<'a> {
    db: &'a dyn TlDb,
    lookups: std::cell::Cell<usize>,
}

impl Counted<'_> {
    fn count(&self) {
        self.lookups.set(self.lookups.get() + 1);
    }
}

impl TlDb for Counted<'_> {
    fn versions(&self) -> &[satex::tlver::VersionInfo] {
        self.db.versions()
    }
    fn name(&self, cs: &str) -> &[satex::tlver::NameFact] {
        self.count();
        self.db.name(cs)
    }
    fn package(&self, file: &str) -> Option<&satex::tlver::PackageFact> {
        self.count();
        self.db.package(file)
    }
    fn readers(&self, cs: &str) -> &[satex::tlver::LinkFact] {
        self.count();
        self.db.readers(cs)
    }
    fn loads(&self, file: &str) -> &[satex::tlver::LinkFact] {
        self.count();
        self.db.loads(file)
    }
    fn runs(&self) -> &[satex::tlver::Runs] {
        self.db.runs()
    }
}

/// The rule must stay cheap on the lint path: a document using 200 package commands, checked against
/// 8 releases once the run is done, costs no TeX run per release and a few lookups per name, as many as
/// against 2 releases.
#[test]
fn two_hundred_names_against_eight_releases_cost_lookups_per_name() {
    if !crate::support::installed_file_has("amssymb.sty", "") {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let probe = Machine::analyze(
        "\\documentclass{article}\n\\usepackage{amssymb}\n\\begin{document}\n\\end{document}\n",
        None,
        &cfg,
    );
    let mut names: Vec<String> = probe
        .facts
        .defs
        .iter()
        .filter(|d| {
            probe.file_name(d.span.file).ends_with("amssymb.sty")
                || probe.file_name(d.span.file).ends_with("amsfonts.sty")
        })
        .map(|d| probe.interner.cs(d.name))
        .filter(|n| n[1..].chars().all(|c| c.is_ascii_alphabetic()))
        .collect();
    names.sort();
    names.dedup();
    names.truncate(200);
    assert!(names.len() >= 150, "{}", names.len());
    let db = |years: &[u16]| {
        let mut db = Mem::new();
        for &year in years {
            db = db.version(year, &format!("{year}-06-01"));
        }
        let present: Vec<u16> = years.iter().copied().filter(|&y| y >= 2021).collect();
        for name in &names {
            db = db.name(name, "tex/latex/amsfonts/amssymb.sty", NameKind::Macro, &present);
        }
        db.build()
    };
    let body: String = names.iter().map(|n| format!("${n}$\n")).collect();
    let document =
        format!("\\documentclass{{article}}\n\\usepackage{{amssymb}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
    let analysis = Machine::analyze(&document, None, &cfg);
    let cost = |years: &[u16]| {
        let db = db(years);
        let counted = Counted { db: &db, lookups: Default::default() };
        let set = counted.select(None, None, &[]);
        let found = rows(&analysis, &counted).iter().filter_map(|r| message(&counted, r, set)).count();
        (found, counted.lookups.get())
    };
    let (found, lookups) = cost(&[2019, 2020, 2021, 2022, 2023, 2024, 2025, 2026]);
    assert!(found >= names.len() * 3 / 4, "{found} of {}", names.len());
    eprintln!("lookups {lookups} for {} names", names.len());
    assert!(lookups <= 4 * names.len(), "{lookups} lookups for {} names", names.len());
    assert_eq!(cost(&[2020, 2026]).1, lookups, "the releases checked cost no lookups of their own");
}

/// The rule against real compilations (h5: pdflatex on the TeX Live 2019 and 2025 images). Where the
/// database says a release lacks a use, that release must fail to compile. Where a release fails, the
/// rule says "no" or "?" for it, never all "ok". Runs need the database in the satex cache
/// (`satex cache tlver build`), else there is nothing to compare.
#[test]
fn verdicts_match_real_compilations() {
    let Some(dir) = satex::caches::format::default_cache_dir() else { return };
    let Ok(db) = satex::tlver::load(&dir) else {
        return eprintln!("no TeX Live version database in {}", dir.display());
    };
    // document, then whether TeX Live 2019 and 2025 compile it
    let cases: &[(&str, &str, [bool; 2])] = &[
        (
            "t1",
            "\\documentclass{article}\n\\NewDocumentCommand{\\foo}{m}{[#1]}\n\\begin{document}\n\\foo{x}\n\\end{document}\n",
            [false, true],
        ),
        (
            "t2",
            "\\DocumentMetadata{}\n\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n",
            [false, true],
        ),
        (
            "t3",
            "\\documentclass{article}\n\\usepackage{siunitx}\n\\begin{document}\n\\qty{3}{m}\n\\end{document}\n",
            [false, true],
        ),
        (
            "t4",
            "\\documentclass{article}\n\\AddToHook{shipout/background}{}\n\\begin{document}\nx\n\\end{document}\n",
            [false, true],
        ),
        (
            "t5",
            "\\documentclass{article}\n\\usepackage{xparse}\\NewDocumentCommand{\\myblank}{m}{\\IfBlankTF{#1}{empty}{full}}\n\\begin{document}\n\\myblank{}\n\\end{document}\n",
            [false, true],
        ),
        (
            "t6",
            "\\documentclass{article}\n\\usepackage[utf8x]{inputenc}\n\\begin{document}\nx\n\\end{document}\n",
            [true, true],
        ),
        (
            "t7",
            "\\documentclass{article}\n\\usepackage{pgfplots}\\pgfplotsset{compat=1.18}\n\\begin{document}\n\\begin{tikzpicture}\\begin{axis}\\addplot{x};\\end{axis}\\end{tikzpicture}\n\\end{document}\n",
            [false, true],
        ),
        (
            "t8",
            "\\documentclass{article}\n\\usepackage{expl3}\n\\begin{document}\n\\ExplSyntaxOn\\tl_set:Nx\\l_tmpa_tl{\\str_casefold:n{ABC}}\\tl_use:N\\l_tmpa_tl\\ExplSyntaxOff\n\\end{document}\n",
            [false, true],
        ),
    ];
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let mut wrong = Vec::new();
    for (name, document, compiles) in cases {
        let analysis = Machine::analyze(document, None, &cfg);
        let all = rows(&analysis, &*db);
        for (i, v) in db.versions().iter().enumerate() {
            let Some(k) = [2019, 2025].iter().position(|y| *y == v.year) else { continue };
            let cells: Vec<_> = all.iter().map(|r| r.cells[i]).collect();
            let no = cells.contains(&Avail::No);
            let open = cells.contains(&Avail::Unknown);
            if (no && compiles[k]) || (!no && !open && !compiles[k]) {
                wrong.push(format!(
                    "{name} on {} ({}): rule says {}",
                    v.year,
                    v.id,
                    if no { "fails" } else { "compiles" }
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// `satex query compat`'s columns are the releases, which the generic table's column list does not know.
/// Piped, it printed one blank line per use. Its text table must carry every release and the cells,
/// with and without a terminal (only the header style differs).
#[test]
fn the_compat_table_shows_every_release_in_a_pipe() {
    let record = |what: &str, cells: [&str; 3], at: &str| {
        let mut r = satex::queries::query::Record::new();
        r.insert("use".into(), what.into());
        for (year, cell) in ["2019", "2022", "2025"].into_iter().zip(cells) {
            r.insert(year.into(), cell.into());
        }
        r.insert("at".into(), at.into());
        r
    };
    let records = [
        record("\\NewDocumentCommand", ["no", "ok", "ok"], "main.tex:2"),
        record("\\qty", ["?", "no", "ok"], "main.tex:5"),
    ];
    let text = satex::queries::compat::text(&records);
    let plain: String = anstream::adapter::strip_str(&text).to_string();
    let lines: Vec<Vec<&str>> = plain.lines().map(|l| l.split_whitespace().collect()).collect();
    assert_eq!(lines[0], ["use", "2019", "2022", "2025", "at"], "{plain}");
    assert_eq!(lines[1], ["\\NewDocumentCommand", "no", "ok", "ok", "main.tex:2"]);
    assert_eq!(lines[2], ["\\qty", "?", "no", "ok", "main.tex:5"]);
}

/// A package the kernel loads itself (`epstopdf-base` from latex.ltx under pdfTeX's graphics driver)
/// is no use the document makes: `satex query compat` listed it at latex.ltx:19670. Only loads in the
/// document's own files are rows.
#[test]
fn a_load_the_kernel_makes_is_no_document_use() {
    if !crate::support::installed_file_has("graphicx.sty", "") {
        return;
    }
    let db = releases()
        .package("graphicx.sty", &[2019, 2022, 2025], &[])
        .package("epstopdf-base.sty", &[2019, 2022, 2025], &[])
        .build();
    let document = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\nx\n\\end{document}\n";
    let directory = crate::support::tmp_root().join(format!("satex-texlive-kernel-load-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let main = directory.join("main.tex");
    std::fs::write(&main, document).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(document, Some(&main), &cfg);
    let uses: Vec<String> =
        rows(&analysis, &db).into_iter().map(|r| r.what).filter(|w| w.starts_with("\\usepackage{")).collect();
    let _ = std::fs::remove_dir_all(&directory);
    assert_eq!(uses, ["\\usepackage{graphicx}"]);
}

/// Intuition: `--texlive 2019..2026` over a database that has only some of those years used to show
/// the fields it had and say nothing of the rest, which reads as "all fine". The query fails on the
/// years without data (and names the command that fetches them), so they are known here.
#[test]
fn compat_names_the_asked_years_the_database_lacks() {
    let mut cfg = crate::support::config();
    cfg.texlive.min = Some(2019);
    cfg.texlive.max = Some(2026);
    let analysis = Machine::analyze("\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n", None, &cfg);
    let db = Mem::new().version(2025, "2025-11-01").build();
    let absent = satex::queries::compat::absent(&analysis, &db).unwrap();
    assert_eq!(absent.first().map(String::as_str), Some("2019"), "{absent:?}");
    assert!(absent.contains(&"2024".into()) && absent.contains(&"2026".into()) && !absent.contains(&"2025".into()));
    // a database with every asked year has nothing to add
    let full = (2019..=2026).fold(Mem::new(), |m, y| m.version(y, &format!("{y}-11-01"))).build();
    assert!(satex::queries::compat::absent(&analysis, &full).unwrap().is_empty());
}

/// A package analyzed alone, as `satex lint -f name` runs it: written to disk, so the run loads it
/// from a document made for it, with the profile its extension gives.
fn package(source: &str, name: &str) -> satex::analysis::machine::Analysis {
    let dir = crate::support::scratch_dir(
        crate::support::tmp_root().join(format!("texlive-alone-{name}-{:?}", std::thread::current().id())),
    );
    let path = dir.join(name);
    std::fs::write(&path, source).unwrap();
    let mut cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    cfg.apply_profile(satex::project::config::Profile::Package).unwrap();
    let analysis = Machine::analyze(source, Some(&path), &cfg);
    assert!(analysis.files.iter().any(|f| f.path.starts_with('<')), "no document made around {name}");
    analysis
}

/// Every release of `db` settled in full: no unsettled file can hide another definer.
fn settled(db: Mem) -> Mem {
    [2019, 2022, 2025].into_iter().fold(db, |db, y| db.runs(y, satex::tlver::Runs { settled: 1, ..Default::default() }))
}

/// `(severity, message)` of each `texlive-name-clash` finding.
fn clashes(analysis: &satex::analysis::machine::Analysis, db: Option<&Db>) -> Vec<(String, String)> {
    satex::linter::texlive::clashes(analysis, db.map(|d| d as &dyn TlDb))
        .into_iter()
        .map(|c| (format!("{:?}", c.severity), c.message))
        .collect()
}

const AUTHOR: &str = "\\ProvidesPackage{authorpkg}[2026/01/01]\n\
    \\newcommand\\openbox{x}\n\
    \\def\\SI#1#2{#1#2}\n\
    \\providecommand\\rowcolor[1]{}\n\
    \\newenvironment{comment}{}{}\n\
    \\def\\authorpkgonly{}\n\
    \\def\\maketitle{}\n";

/// Intuition: an author linting a package alone must learn which TeX Live files define the same
/// names, before a user co-loads them. A `\newcommand` here refuses a name another file made
/// (error), a file whose definition tests the name refuses ours (error), two blind definitions
/// silently keep the last (warning), and the database not knowing how the other defines it is said.
/// A name the package redefines (the kernel's `\maketitle`), one no other file has, and the
/// package's own file in the database are no clash. Pins: `satex lint -f pkg.sty` said "no findings".
#[test]
fn a_package_alone_names_the_other_definers_of_its_names() {
    let test = satex::tlver::Flags::TEST;
    let db = settled(releases())
        .name("\\openbox", "tex/latex/alpha/alpha.sty", NameKind::Macro, &[2019, 2022, 2025])
        .name("\\SI", "tex/latex/beta/beta.sty", NameKind::Macro, &[2019, 2022, 2025])
        .flagged("\\rowcolor", "tex/latex/gamma/gamma.sty", NameKind::Macro, test, &[2019, 2022, 2025])
        .flagged("\\comment", "tex/latex/delta/delta.sty", NameKind::Macro, satex::tlver::Flags::BLIND, &[2022, 2025])
        .name("\\endcomment", "tex/latex/delta/delta.sty", NameKind::Macro, &[2022, 2025])
        .name("\\authorpkgonly", "tex/latex/authorpkg/authorpkg.sty", NameKind::Macro, &[2025])
        .name("\\maketitle", "tex/latex/epsilon/epsilon.sty", NameKind::Macro, &[2019, 2022, 2025])
        .build();
    let found = clashes(&package(AUTHOR, "authorpkg.sty"), Some(&db));
    assert_eq!(
        found,
        [
            (
                "Error".into(),
                "`\\openbox` is also defined by alpha.sty: loading one of them first stops `\\newcommand` here with \"already defined\" (how they define it is not recorded)".into()
            ),
            ("Warning".into(), "`\\SI` is also defined by beta.sty: the file loaded last wins (how they define it is not recorded)".into()),
            (
                "Error".into(),
                "`\\rowcolor` is also defined by gamma.sty: their definition tests the name, so loaded after this package it raises \"already defined\" or keeps this one".into()
            ),
            (
                "Error".into(),
                "environment `comment` is also defined by delta.sty (TeX Live 2022, 2025): loading one of them first stops `\\newenvironment` here with \"already defined\"".into()
            ),
        ] as [(String, String); 4]
    );
}

/// Intuition: a finding names a bounded list of other definers, so a name dozens of files share
/// stays one readable line; the rest is counted, never dropped silently. Without an index of how
/// often each file is loaded (these files are not installed) the order is by name.
#[test]
fn a_clash_names_a_bounded_list_of_definers() {
    let mut db = settled(releases());
    for f in ["e", "d", "c", "b", "a"] {
        db = db.name("\\shared", &format!("tex/latex/{f}x/{f}x.sty"), NameKind::Macro, &[2025]);
    }
    let found = clashes(&package("\\def\\shared{}\n", "boundpkg.sty"), Some(&db.build()));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].1.starts_with("`\\shared` is also defined by ax.sty, bx.sty, cx.sty and 2 more (TeX Live 2025):"),
        "{found:?}"
    );
}

/// Intuition: no database, or one whose extraction did not settle a release, must never read as
/// "no clash": the first is one info, the second names the releases a missing file may hide in.
#[test]
fn a_missing_or_partial_database_is_said() {
    let analysis = package(AUTHOR, "authorpkg.sty");
    assert_eq!(
        clashes(&analysis, None),
        [("Info".into(), "no TeX Live version database: 5 names unchecked for clashes".into())]
    );
    let partial = satex::tlver::Runs { settled: 1, failed: vec![(0, "stopped".into())], ..Default::default() };
    let db = releases()
        .runs(2019, partial)
        .runs(2022, satex::tlver::Runs::default())
        .runs(2025, satex::tlver::Runs::default())
        .build();
    assert_eq!(
        clashes(&analysis, Some(&db)),
        [(
            "Info".into(),
            "5 names checked against a partial database for TeX Live 2019: files it did not settle may define them too"
                .into()
        )]
    );
}

/// Intuition: the rule is for package and class authors; a document defining a name a package
/// also has is the document's own business (`already-defined` covers a real refusal).
#[test]
fn a_document_gets_no_clash_findings() {
    let analysis = Machine::analyze(
        "\\documentclass{article}\n\\newcommand\\openbox{x}\n\\begin{document}\n\\end{document}\n",
        None,
        &crate::support::config(),
    );
    assert!(satex::linter::lint(&analysis).iter().all(|r| r["code"] != "texlive-name-clash"));
}

/// Intuition: `satex compat -f pkg.sty` lists what the package uses. The document satex makes to
/// load it alone is none of the author's: its `\usepackage{pkg}` showed as `?` at `<load.alone>:2`
/// (the author's file is in no database) beside `\documentclass` and `\begin` rows. The package's
/// own uses stay, at its file.
#[test]
fn compat_of_a_package_lists_only_the_packages_uses() {
    let db = releases().name("\\NewDocumentCommand", KERNEL, NameKind::Macro, &[2022, 2025]).build();
    let analysis = package("\\ProvidesPackage{usespkg}\n\\NewDocumentCommand\\usescmd{m}{#1}\n", "usespkg.sty");
    let all = rows(&analysis, &db);
    let places: Vec<String> = all.iter().map(|r| format!("{} {}", r.what, analysis.file_name(r.span.file))).collect();
    assert!(all.iter().all(|r| analysis.file_name(r.span.file).ends_with("usespkg.sty")), "{places:?}");
    let set = db.select(None, None, &[]);
    let found: Vec<String> = all.iter().filter_map(|r| message(&db, r, set)).collect();
    assert_eq!(found, ["`\\NewDocumentCommand` needs TeX Live 2022 (kernel 2022-11-01) or newer: not in 2019"]);
}
