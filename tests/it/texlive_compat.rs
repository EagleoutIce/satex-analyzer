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

/// Without a version database a range set is said unchecked, once: silence read as compatible.
#[test]
fn no_database_is_said() {
    let mut cfg = crate::support::config();
    cfg.texlive.min = Some(2019);
    cfg.cache.dir = Some(crate::support::tmp_root().join(format!("satex-tlver-none-{}", std::process::id())));
    let analysis = Machine::analyze(
        "\\documentclass{article}\n\\begin{document}\n\\NewDocumentCommand\\x{}{}\n\\end{document}\n",
        None,
        &cfg,
    );
    let lint = satex::linter::lint(&analysis);
    let found: Vec<_> = lint.iter().filter(|r| r["code"] == "texlive-compat").collect();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["severity"], "info", "{found:?}");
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

/// `--texlive 2019..2026` over a database that has only some of those years used to show
/// the fields it had and say nothing of the rest, which reads as "all fine". The query names the
/// years without data (and the command that fetches them) beside what it has, so they are known here.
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

/// An author linting a package alone must learn which TeX Live files define the same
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

/// A finding names a bounded list of other definers, so a name dozens of files share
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

/// No database, or one whose extraction did not settle a release, must never read as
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

/// The rule is for package and class authors; a document defining a name a package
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

/// `satex compat -f pkg.sty` lists what the package uses. The document satex makes to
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

/// A package's command runs only when a document calls it, so `\\IfBlankTF` in its body passed unasked
/// (the playground's example). A name every release has, and one none has, stay quiet.
#[test]
fn a_packages_uncalled_body_is_asked_too() {
    let db = releases()
        .name("\\IfBlankTF", KERNEL, NameKind::Macro, &[2022, 2025])
        .name("\\par", KERNEL, NameKind::Macro, &[2019, 2022, 2025])
        .build();
    let analysis =
        package("\\ProvidesPackage{lazy}\n\\def\\lazycmd#1{\\IfBlankTF{#1}{}{#1}\\par\\lazyown}\n", "lazy.sty");
    let set = db.select(None, None, &[]);
    let found: Vec<String> = rows(&analysis, &db).iter().filter_map(|r| message(&db, r, set)).collect();
    assert_eq!(found, ["`\\IfBlankTF` needs TeX Live 2022 (kernel 2022-11-01) or newer: not in 2019"]);
}

/// `[=name]` rolls back to a release the package declares: LaTeX stops on a name the release's copy
/// does not declare (`Requested version 'v2.4' for package 'array' is unknown`), and a rollback to a
/// date only warns. Neither is a date the package must reach (h5: every release was "no").
#[test]
fn a_rollback_asks_for_a_declared_release() {
    let db = releases()
        .package("array.sty", &[2019, 2022, 2025], &[(2019, "2019/08/31", "v2.4l"), (2022, "2022/09/04", "v2.5g")])
        .releases("array.sty", 2019, &[""])
        .releases("array.sty", 2022, &["", "v2.4"])
        .build();
    assert_eq!(
        findings(&db, "\\usepackage{array}[=v2.4]\n", "x"),
        ["`\\usepackage{array}[=v2.4]` needs TeX Live 2022 or newer: not in 2019"]
    );
    assert_eq!(findings(&db, "\\usepackage{array}[=2016-10-06]\n", "x"), Vec::<String>::new());
}

/// A primitive is its engine's: only the run's engine answers, whatever file of the kernel holds a
/// copy (h5: `\pdfstrcmp` facts of `xetex` or a `\let` in latex.ltx made a pdfTeX feature "ok").
#[test]
fn a_primitive_is_answered_by_the_runs_engine() {
    let db = releases()
        .name("\\pdfstrcmp", "bin/pdftex", NameKind::Primitive, &[2025])
        .name("\\pdfstrcmp", "bin/xetex", NameKind::Primitive, &[2019, 2022, 2025])
        .build();
    assert_eq!(
        findings(&db, "", "\\ifnum\\pdfstrcmp{a}{b}=0 \\fi"),
        ["`\\pdfstrcmp` needs TeX Live 2025 or newer: not in 2019, 2022"]
    );
}

/// The facts one file gives a name are one answer: a macro in one release and a `\let` copy in another
/// (h5: `\mathcolor` two kinds, one unsettled) must not fold a settled "no" into "?".
#[test]
fn one_files_facts_are_one_answer() {
    let db = releases()
        .name("\\section", KERNEL, NameKind::Macro, &[2025])
        .name_unknown("\\section", KERNEL, NameKind::Other, &[], &[2022])
        .build();
    assert_eq!(findings(&db, "", "\\section{A}"), ["`\\section` needs TeX Live 2025 or newer: not in 2019, 2022"]);
}

/// Only control sequences the document's text spells are uses: the letters of a listing that
/// `listings` makes active and the font names `\selectfont` builds (`\T1/cmr/m/n/10`) are none
/// (h5: they were rows no release could answer, and font names a false "no").
#[test]
fn only_spelled_control_sequences_are_uses() {
    if !crate::support::installed_file_has("listings.sty", "") {
        return;
    }
    let db = releases().build();
    let document = "\\documentclass{article}\n\\usepackage[T1]{fontenc}\n\\usepackage{listings}\n\\begin{document}\n\\begin{lstlisting}\nex = 1;\n\\end{lstlisting}\n\\large x\n\\end{document}\n";
    let directory = crate::support::tmp_root().join(format!("satex-texlive-spelled-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let main = directory.join("main.tex");
    std::fs::write(&main, document).unwrap();
    let analysis = Machine::analyze(document, Some(&main), &crate::support::config());
    let what: Vec<String> = rows(&analysis, &db).into_iter().map(|r| r.what).collect();
    let _ = std::fs::remove_dir_all(&directory);
    assert!(what.iter().all(|w| w.starts_with('\\') && !w.contains('/')), "{what:?}");
    assert!(what.iter().any(|w| w == "\\large"), "{what:?}");
}

/// A key the document gives a command is a requirement like a command: graphicx's `alt` came with
/// TeX Live 2021, and `\includegraphics[alt=…]` stops older releases with `Package keyval Error`
/// (h5: no key had a row, so the release said "ok"). The row asks for the macro storing the key.
#[test]
fn a_key_the_document_gives_is_a_use() {
    if !crate::support::installed_file_has("graphicx.sty", "") {
        return;
    }
    let db = releases()
        .name("\\KV@Gin@alt", "tex/latex/graphics/graphicx.sty", NameKind::Macro, &[2022, 2025])
        .name("\\KV@Gin@width", "tex/latex/graphics/graphicx.sty", NameKind::Macro, &[2019, 2022, 2025])
        .build();
    assert_eq!(
        findings(&db, "\\usepackage{graphicx}\n", "\\includegraphics[width=1cm, alt={A cat}]{example-image}"),
        ["`\\includegraphics[alt]` needs TeX Live 2022 or newer: not in 2019"]
    );
}

/// The database runs each package without options, so what an option makes a package define or load
/// is no fact of any release: `xcolor[table]` defined `\rowcolors` itself before colortbl took it over
/// (h5: TeX Live 2019 to 2021 were a false "no"). An absence through such files is unknown.
#[test]
fn an_option_hides_absences_from_the_database() {
    if !crate::support::installed_file_has("colortbl.sty", "") {
        return;
    }
    let db = releases().name("\\rowcolors", "tex/latex/colortbl/colortbl.sty", NameKind::Macro, &[2025]).build();
    assert_eq!(findings(&db, "\\usepackage[table]{xcolor}\n", "\\rowcolors{1}{white}{white}"), Vec::<String>::new());
    assert_eq!(
        findings(&db, "\\usepackage{colortbl}\n", "\\rowcolors{1}{white}{white}"),
        ["`\\rowcolors` needs TeX Live 2025 or newer: not in 2019, 2022"]
    );
}

/// A command the run leaves undefined is this release's "no", and older releases still answer: pgf
/// removed `\pgfversiondatetime` in 2022 (h5: undefined uses had no row, so 2019 to 2021 said nothing).
/// A name no release's read files had stays with the undefined-name rules.
#[test]
fn an_undefined_use_asks_the_releases_that_had_it() {
    let db = releases().name("\\oldthing", KERNEL, NameKind::Macro, &[2019]).build();
    assert_eq!(
        findings(&db, "", "\\oldthing"),
        ["`\\oldthing` is gone from 2022, 2025: last in TeX Live 2019 (kernel 2020-02-02)"]
    );
    assert_eq!(findings(&db, "", "\\neverthing"), Vec::<String>::new());
}

/// expl3 names are spelled under `\ExplSyntaxOn`, where `_` and `:` are letters: the use's own text
/// decides, not LaTeX's catcodes (h5: every expl3 command of a document was left out).
#[test]
fn expl3_names_are_spelled_uses() {
    let db = releases().name("\\tl_new:N", KERNEL, NameKind::L3, &[2025]).build();
    assert_eq!(
        findings(&db, "\\ExplSyntaxOn\n\\tl_new:N \\l_my_tl\n\\ExplSyntaxOff\n", "x"),
        ["`\\tl_new:N` needs TeX Live 2025 (kernel 2025-11-01) or newer: not in 2019, 2022"]
    );
}

/// A key this run's family lacks is named as the family stores its other keys: fancyvrb dropped
/// `file_ext` for `fileext` in 2022, so `\fvset{file_ext=…}` fails there and after (compat run: every
/// release said "ok", since only keys the run defined had rows). The release that had it answers.
#[test]
fn a_key_the_run_lacks_is_named_as_its_family_stores_keys() {
    if !crate::support::installed_file_has("fancyvrb.sty", "") {
        return;
    }
    let sty = "tex/latex/fancyvrb/fancyvrb.sty";
    let db = releases().name("\\KV@FV@file_ext", sty, NameKind::Macro, &[2019]).build();
    assert_eq!(
        findings(&db, "\\usepackage{fancyvrb}\n", "\\fvset{file_ext=.tex}"),
        ["`\\fvset[file_ext]` is gone from 2022, 2025: last in TeX Live 2019"]
    );
}

/// An option no release declares with `\DeclareOption` is a key of the package's option family:
/// geometry's `a4paper` is `\KV@Gm@a4paper`, as biblatex's `pluralothers` is a `blx@opt@pre` key
/// (compat run: `\usepackage[pluralothers]{biblatex}` said "ok" where TeX Live 2019 stops).
#[test]
fn a_load_option_is_a_key_of_the_packages_family() {
    if !crate::support::installed_file_has("geometry.sty", "") {
        return;
    }
    let sty = "tex/latex/geometry/geometry.sty";
    let db = releases()
        .package("geometry.sty", &[2019, 2022, 2025], &[])
        .name("\\newgeometry", sty, NameKind::Macro, &[2019, 2022, 2025])
        .name("\\KV@Gm@a4paper", sty, NameKind::Macro, &[2022, 2025])
        .build();
    assert_eq!(
        findings(&db, "\\usepackage[a4paper]{geometry}\n", "x"),
        ["`\\usepackage[a4paper]{geometry}` needs TeX Live 2022 or newer: not in 2019"]
    );
}

/// A key the run lacks is only a guess at its name, read off a sibling: where no release's file
/// defines that name, the database knows nothing, so there is no row at all rather than "unknown"
/// in every release (compat run: xcolor's `usenames`, which `\DeclareOption*` takes, was '?' everywhere).
#[test]
fn a_guessed_key_no_release_defines_gives_no_row() {
    if !crate::support::installed_file_has("geometry.sty", "") {
        return;
    }
    let sty = "tex/latex/geometry/geometry.sty";
    let db = releases()
        .package("geometry.sty", &[2019, 2022, 2025], &[])
        .name("\\KV@Gm@a4paper", sty, NameKind::Macro, &[2019, 2022, 2025])
        .build();
    assert!(findings(&db, "\\usepackage[satexnokey]{geometry}\n", "x").is_empty());
}

/// A key's value is the macro its code builds from `#1` and tests: pgfplots' `compat` asks
/// `\pgfkeysifdefined{/pgfplots/compat/general/#1/.@cmd}` and stops on a value its release lacks
/// (compat run: `compat=1.18` said "ok" for TeX Live 2019, which stops).
#[test]
fn a_keys_value_is_the_name_its_code_tests() {
    if !crate::support::installed_file_has("pgfplots.sty", "") {
        return;
    }
    let code = "tex/generic/pgfplots/pgfplots.code.tex";
    let general = "\\pgfk@/pgfplots/compat/general/1.18/.@cmd";
    let db = releases()
        .name("\\pgfk@/pgfplots/compat/.@cmd", code, NameKind::Macro, &[2019, 2022, 2025])
        .name(general, code, NameKind::Macro, &[2022, 2025])
        .build();
    assert_eq!(
        findings(&db, "\\usepackage{pgfplots}\n\\pgfplotsset{compat=1.18}\n", "x"),
        ["`\\pgfplotsset[compat=1.18]` needs TeX Live 2022 or newer: not in 2019"]
    );
}

/// Options explain an absence only through what they load: the optionless probe of biblatex saw
/// `\AtNextRefsection` in 2022, so `[backend=bibtex]` leaves 2019's "no" standing (compat run: every
/// biblatex command of a document with options was "unknown").
#[test]
fn an_option_explains_no_absence_its_files_show_without_it() {
    if !crate::support::installed_file_has("geometry.sty", "") {
        return;
    }
    let db =
        releases().name("\\newgeometry", "tex/latex/geometry/geometry.sty", NameKind::Macro, &[2022, 2025]).build();
    assert_eq!(
        findings(&db, "\\usepackage[a4paper]{geometry}\n", "\\newgeometry{margin=1cm}"),
        ["`\\newgeometry` needs TeX Live 2022 or newer: not in 2019"]
    );
}

/// `query compat`'s table over an old release (2000) and the one the run reads, which is returned with it.
/// `files` are written beside the document.
fn table(files: &[(&str, &str)], preamble: &str, body: &str) -> (String, Vec<satex::queries::query::Record>) {
    let document = format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let directory = crate::support::tmp_root().join("satex-compat-table").join(format!(
        "{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    for (name, text) in files {
        std::fs::write(directory.join(name), text).unwrap();
    }
    let main = directory.join("main.tex");
    std::fs::write(&main, &document).unwrap();
    let analysis = Machine::analyze(&document, Some(&main), &crate::support::config());
    let source = &analysis.format.as_ref().expect("a LaTeX run").source;
    // the run's column is its tree's year, and by its kernel's date where the tree names none
    let tree = satex::caches::format::tree_name(std::path::Path::new(source));
    let release = || satex::caches::format::release_name(std::path::Path::new(source)).parse().expect("a dated kernel");
    let year: u16 = tree.parse().unwrap_or_else(|_| release());
    let ran = year.to_string();
    let dated = satex::linter::shared::macro_text(&analysis, "fmtversion").expect("LaTeX's date");
    let mut db = Mem::new().version(2000, "2000-01-01").version(year, &dated);
    for (name, _) in files {
        db = db.package(name, &[2000, year], &[]);
    }
    let db = db
        .name("\\NewDocumentCommand", KERNEL, NameKind::Macro, &[year])
        .name("\\counterwithin", KERNEL, NameKind::Macro, &[2000, year])
        .name("\\counterwithin code", KERNEL, NameKind::Macro, &[year])
        .name_unknown("\\textbf", KERNEL, NameKind::Macro, &[year], &[2000])
        .build();
    let records = satex::queries::compat::records(&analysis, &db);
    let _ = std::fs::remove_dir_all(&directory);
    (ran, records)
}

/// The cells of the row for `what`: the old release, the run's, and why.
fn cells(records: &[satex::queries::query::Record], ran: &str, what: &str) -> [String; 3] {
    let row = records.iter().find(|r| r["use"] == what).unwrap_or_else(|| panic!("no row {what}: {records:?}"));
    ["2000", ran, "why"].map(|k| row.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string())
}

/// A package that raises an error while it loads is there, and does not work: its row and the run's say so.
#[test]
fn an_error_of_the_run_is_no_ok() {
    let sty = "\\ProvidesPackage{bad}\n\\PackageError{bad}{Patching failed}{}\n";
    let (ran, records) = table(&[("bad.sty", sty)], "\\usepackage{bad}\n", "x");
    let [old, run, why] = cells(&records, &ran, "\\usepackage{bad}");
    assert_eq!([old.as_str(), run.as_str()], ["ok", "error"], "{records:?}");
    assert!(why.contains("Patching failed"), "{why}");
    let [old, run, why] = cells(&records, &ran, "(the run)");
    assert_eq!([old.as_str(), run.as_str()], ["?", "error"], "{records:?}");
    assert!(why.contains("not run"), "{why}");
}

/// A loop that never ends is an error, and what comes after it is not known to work.
#[test]
fn an_endless_loop_is_no_ok() {
    let (ran, records) = table(&[], "", "\\def\\again{\\again}\n\\again\n\\textbf{x}");
    assert_eq!(cells(&records, &ran, "(the run)")[1], "error", "{records:?}");
    assert_ne!(cells(&records, &ran, "\\textbf")[1], "ok", "{records:?}");
}

/// A package that stops the run because it needs another engine claims no pdfTeX: not claimed, not an error.
/// What the run never reached is no `ok`: the run's row says so.
#[test]
fn an_engine_the_package_never_claimed_is_no_fault() {
    let sty = "\\ProvidesPackage{uni}\n\\RequirePackage{iftex}\n\\RequireLuaTeX\n";
    let (ran, records) = table(&[("uni.sty", sty)], "\\usepackage{uni}\n\\usepackage{later}\n", "x");
    assert_eq!(cells(&records, &ran, "(the run)")[1], "not claimed", "{records:?}");
    assert_ne!(cells(&records, &ran, "\\usepackage{uni}")[1], "error", "{records:?}");
}

/// A release older than the LaTeX date the document requires is not claimed.
#[test]
fn a_release_older_than_the_required_date_is_not_claimed() {
    let preamble = "\\NeedsTeXFormat{LaTeX2e}[2010/01/01]\n\\NewDocumentCommand\\hi{m}{#1}\n";
    let (ran, records) = table(&[], preamble, "\\hi{x}");
    assert_eq!(cells(&records, &ran, "\\NewDocumentCommand")[..2], ["not claimed", "ok"], "{records:?}");
    let (ran, records) = table(&[], "\\NewDocumentCommand\\hi{m}{#1}\n", "\\hi{x}");
    assert_eq!(cells(&records, &ran, "\\NewDocumentCommand")[..2], ["no", "ok"], "{records:?}");
}

/// An unknown cell says why, and the control space, which is TeX's own, is no row.
#[test]
fn an_unknown_cell_says_why() {
    let (ran, records) = table(&[], "", "\\textbf{a\\ b}");
    let [old, _, why] = cells(&records, &ran, "\\textbf");
    assert_eq!((old.as_str(), why.as_str()), ("?", "release not probed for latex.ltx"), "{records:?}");
    assert!(records.iter().all(|r| r["use"] != "\\ "), "{records:?}");
    let text = satex::queries::compat::text(&records);
    assert!(text.contains("why") && text.contains("release not probed for latex.ltx"), "{text}");
}

/// An option or an optional argument the database cannot vouch for is no `ok`: ltcmd's `\\x code` marks a
/// command an older release defined another way.
#[test]
fn an_argument_the_database_cannot_vouch_for_is_unknown() {
    let sty = "\\ProvidesPackage{opt}\n\\DeclareOption*{}\n\\ProcessOptions\n\\NewDocumentCommand\\mine{om}{}\n";
    let (ran, records) = table(&[("opt.sty", sty)], "\\usepackage[fancy]{opt}\n", "x");
    assert_eq!(cells(&records, &ran, "\\usepackage[fancy]{opt}")[0], "?", "{records:?}");
}

/// `\\counterwithin[\\roman]` where an older kernel had the name only: its optional argument is not verified.
#[test]
fn an_optional_argument_an_older_command_may_lack_is_unknown() {
    let (ran, records) = table(&[], "", "\\counterwithin[\\roman]{footnote}{section}");
    assert_eq!(cells(&records, &ran, "\\counterwithin")[..2], ["?", "ok"], "{records:?}");
    let (ran, records) = table(&[], "", "\\counterwithin{footnote}{section}");
    assert_eq!(cells(&records, &ran, "\\counterwithin")[..2], ["ok", "ok"], "{records:?}");
}

/// A file a release ships with no name recorded for it was run to no effect there: its names are not missing.
#[test]
fn a_file_recorded_with_no_name_makes_nothing_absent() {
    if !crate::support::installed_file_has("aliascnt.sty", "") {
        return;
    }
    let db = releases()
        .package("aliascnt.sty", &[2019, 2022, 2025], &[])
        .name("\\newaliascnt", "tex/latex/aliascnt/aliascnt.sty", NameKind::Macro, &[2025])
        .build();
    assert_eq!(findings(&db, "\\usepackage{aliascnt}\n", "\\newaliascnt{a}{page}"), Vec::<String>::new());
}

/// `\usepackage[T1]{fontenc}` compiles, though no release declares `T1` (`\DeclareOption*` takes it): the release the
/// run stands for is `ok`, the others stay unknown.
#[test]
fn an_undeclared_option_the_run_took_is_ok_there() {
    if !crate::support::installed_file_has("fontenc.sty", "") {
        return;
    }
    let document = "\\documentclass{article}\n\\usepackage[T1]{fontenc}\n\\begin{document}\nx\n\\end{document}\n";
    let directory = crate::support::scratch_dir(
        crate::support::tmp_root().join(format!("satex-texlive-option-{}", std::process::id())),
    );
    let main = directory.join("main.tex");
    std::fs::write(&main, document).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(document, Some(&main), &cfg);
    let year = |f: &str| f.split(['/', '\\']).find_map(|p| p.parse::<u16>().ok());
    let Some(ran) = analysis.format.as_ref().and_then(|f| year(&f.source.to_string())) else { return };
    let db = Mem::new()
        .version(2019, "2020-02-02")
        .version(ran, &format!("{}-11-01", ran - 1))
        .package("fontenc.sty", &[2019, ran], &[])
        .build();
    let records = satex::queries::compat::records(&analysis, &db);
    let row = records.iter().find(|r| r["use"] == "\\usepackage[T1]{fontenc}").expect("the option's row");
    assert_eq!(row[&ran.to_string()], "ok", "{row:?}");
    assert_eq!(row["2019"], "?", "{row:?}");
    let _ = std::fs::remove_dir_all(&directory);
}
