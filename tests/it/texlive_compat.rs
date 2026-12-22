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

/// The rule must stay cheap on the lint path: a document using 200
/// package commands, checked against 8 releases, costs under 10 ms once
/// the run is done. No TeX run per release, one database lookup per name.
#[test]
fn two_hundred_names_against_eight_releases_in_ten_ms() {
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
    let mut db = Mem::new();
    for year in [2019, 2020, 2021, 2022, 2023, 2024, 2025, 2026] {
        db = db.version(year, &format!("{year}-06-01"));
    }
    for name in &names {
        db = db.name(name, "tex/latex/amsfonts/amssymb.sty", NameKind::Macro, &[2021, 2022, 2023, 2024, 2025, 2026]);
    }
    let db = db.build();
    let body: String = names.iter().map(|n| format!("${n}$\n")).collect();
    let document =
        format!("\\documentclass{{article}}\n\\usepackage{{amssymb}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
    let analysis = Machine::analyze(&document, None, &cfg);
    let set = db.select(None, None, &[]);
    let start = std::time::Instant::now();
    let found = rows(&analysis, &db).iter().filter_map(|r| message(&db, r, set)).count();
    let took = start.elapsed();
    assert!(found >= names.len() * 3 / 4, "{found} of {}", names.len());
    assert!(took < std::time::Duration::from_millis(10), "{took:?}");
}

/// The rule against real compilations (h5: pdflatex on the TeX Live 2019 and 2025 images). Where the
/// database says a release lacks a use, that release must fail to compile. Where a release fails, the
/// rule says "no" or "?" for it, never all "ok". Runs need the database in the satex cache
/// (`satex tlver build`), else there is nothing to compare.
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

/// `satex compat`'s columns are the releases, which the generic table's column list does not know.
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
    let text = satex::cli::compat::text(&records);
    let plain: String = anstream::adapter::strip_str(&text).to_string();
    let lines: Vec<Vec<&str>> = plain.lines().map(|l| l.split_whitespace().collect()).collect();
    assert_eq!(lines[0], ["use", "2019", "2022", "2025", "at"], "{plain}");
    assert_eq!(lines[1], ["\\NewDocumentCommand", "no", "ok", "ok", "main.tex:2"]);
    assert_eq!(lines[2], ["\\qty", "?", "no", "ok", "main.tex:5"]);
}

/// A package the kernel loads itself (`epstopdf-base` from latex.ltx under pdfTeX's graphics driver)
/// is no use the document makes: `satex compat` listed it at latex.ltx:19670. Only loads in the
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
/// the columns it had and say nothing of the rest, which reads as "all fine". The note must name the
/// years without data and the command that fetches them, and start as an incomplete answer.
#[test]
fn compat_names_the_asked_years_the_database_lacks() {
    let mut cfg = crate::support::config();
    cfg.texlive.min = Some(2019);
    cfg.texlive.max = Some(2026);
    let analysis = Machine::analyze("\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n", None, &cfg);
    let db = Mem::new().version(2025, "2025-11-01").build();
    let satex::cli::Output::Partial(_, note) = satex::cli::compat::on(&analysis, &db, true).unwrap() else {
        panic!("compat gives a partial table")
    };
    assert!(note.starts_with(satex::cli::compat::INCOMPLETE), "{note}");
    assert!(note.contains("2019") && note.contains("2024") && note.contains("2026"), "{note}");
    assert!(!note.contains("2025,") && note.contains("tlver fetch"), "{note}");
    // a database with every asked year has nothing to add
    let full = (2019..=2026).fold(Mem::new(), |m, y| m.version(y, &format!("{y}-11-01"))).build();
    let satex::cli::Output::Partial(_, note) = satex::cli::compat::on(&analysis, &full, true).unwrap() else {
        panic!("compat gives a partial table")
    };
    assert!(!note.starts_with(satex::cli::compat::INCOMPLETE), "{note}");
}
