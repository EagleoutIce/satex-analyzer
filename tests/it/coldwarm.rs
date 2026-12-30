//! Cold against warm over whole documents: a run that builds its package caches, the run served from them, and a run
//! served from the kept analysis must say the same, row for row.

use std::path::{Path, PathBuf};

use crate::support::installed;
use satex::analysis::machine::{Analysis, Machine};

fn at(analysis: &Analysis, span: satex::engine::tex::Span) -> String {
    format!("{}:{}:{}", analysis.file_name(span.file), span.line, span.col)
}

pub fn said(analysis: &Analysis) -> Vec<String> {
    reported(analysis).into_iter().chain(satex_oracle::rows::rows(analysis)).collect()
}

fn reported(analysis: &Analysis) -> Vec<String> {
    let name = |sym| analysis.interner.name(sym).to_string();
    let f = &analysis.facts;
    let diagnostics = f
        .diagnostics
        .iter()
        .map(|d| format!("{:?}|{}|{}|{}|{}", d.severity, d.code, at(analysis, d.span), d.count, d.message));
    let defs = f
        .defs
        .iter()
        .map(|d| format!("def|{}|{}|{}|{}|{}", name(d.name), name(d.by), d.tag, at(analysis, d.span), d.certain));
    let uses = f
        .expansions
        .iter()
        .map(|e| format!("use|{}|{}|{}|{:?}|{:?}", name(e.name), at(analysis, e.span), e.count, e.meaning, e.mode));
    let from = |span: Option<_>| span.map_or("-".into(), |s| at(analysis, s));
    let occurrences = f.occurrences.iter().map(|o| {
        let places = [o.expanded, o.call.map(|c| c.1), o.site.map(|s| s.1)].map(from).join("|");
        format!("occ|{:?}|{}|{}|{places}", o.kind, o.key, at(analysis, o.span))
    });
    let summary = [format!("steps|{}", analysis.tex_steps()), format!("typeset|{}", analysis.typeset)];
    diagnostics.chain(defs).chain(uses).chain(occurrences).chain(summary).collect()
}

const ROW: usize = 400;

pub fn difference(a: &[String], b: &[String]) -> String {
    if a == b {
        return String::new();
    }
    let count = |rows: &[String]| {
        let mut m = std::collections::BTreeMap::<String, i64>::new();
        rows.iter().for_each(|r| *m.entry(r.clone()).or_default() += 1);
        m
    };
    let (x, y) = (count(a), count(b));
    let mut out = Vec::new();
    for (sign, these, those) in [('<', &x, &y), ('>', &y, &x)] {
        for (row, _) in these.iter().filter(|(row, n)| those.get(*row) != Some(n)) {
            let beside = [those.range(row.clone()..).next(), those.range(..row.clone()).next_back()];
            let alike = |o: &String| o.chars().zip(row.chars()).take_while(|(a, b)| a == b).count();
            let same = beside.iter().flatten().map(|(o, _)| alike(o)).max().unwrap_or(0);
            let from = if row.chars().count() <= ROW { 0 } else { same.saturating_sub(ROW / 2) };
            let kind = row.split('|').next().unwrap_or_default();
            let shown: String = row.chars().skip(from).take(ROW).collect();
            out.push(if from == 0 { format!("{sign} {shown}") } else { format!("{sign} {kind}|…{shown}") });
        }
    }
    if out.is_empty() {
        out.push("order only".into());
    }
    out.join("\n")
}

fn main_of(root: &Path) -> Option<PathBuf> {
    let mut files: Vec<_> = std::fs::read_dir(root).ok()?.flatten().map(|e| e.path()).collect();
    files.sort_by_key(|p| (p.file_stem().is_none_or(|s| s != "main"), p.clone()));
    files.into_iter().find(|p| {
        p.extension().is_some_and(|e| e == "tex")
            && std::fs::read_to_string(p)
                .is_ok_and(|t| t.contains("\\documentclass") || t.contains("\\DocumentMetadata"))
    })
}

fn three_ways(root: &Path, tag: &str) -> String {
    let Some(path) = main_of(root) else { return String::new() };
    let source = std::fs::read_to_string(&path).expect("fixture source");
    let mut cfg = crate::support::discover(root);
    cfg.cache.dir = Some(crate::support::scratch_dir(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/coldwarm").join(tag),
    ));
    crate::support::seed_kernel(&cfg);
    cfg.limits.seconds = 0;
    cfg.cache.document = false;
    let t = std::time::Instant::now();
    let cold = said(&Machine::analyze(&source, Some(&path), &cfg));
    let t_cold = t.elapsed().as_secs_f32();
    let warm = said(&Machine::analyze(&source, Some(&path), &cfg));
    cfg.cache.document = true;
    let keep = said(&Machine::analyze(&source, Some(&path), &cfg));
    let kept = said(&Machine::analyze(&source, Some(&path), &cfg));
    let mut report = String::new();
    for (what, a, b) in [("cold/warm", &cold, &warm), ("warm/keeping", &warm, &keep), ("keeping/kept", &keep, &kept)] {
        let d = difference(a, b);
        if !d.is_empty() {
            report += &format!("== {tag} {what}: {} rows\n{d}\n", d.lines().count());
        }
    }
    eprintln!(
        "coldwarm {tag}: {t_cold:.1}s cold, {} rows, {}",
        cold.len(),
        if report.is_empty() { "same" } else { "DIFFERENT" }
    );
    report
}

#[test]
fn sweep() {
    let Ok(filter) = std::env::var("SATEX_SWEEP") else { return };
    if !installed() {
        return;
    }
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut jobs: Vec<(String, PathBuf)> = std::fs::read_dir(base.join("tests/fixtures/documents"))
        .unwrap()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    jobs.sort();
    jobs.retain(|(n, _)| filter == "all" || filter.split(',').any(|f| n.contains(f)));
    let jobs = std::sync::Mutex::new(jobs);
    let failed = std::sync::Mutex::new(Vec::new());
    let n = std::env::var("SATEX_SWEEP_JOBS").ok().and_then(|n| n.parse().ok()).unwrap_or(4);
    std::thread::scope(|s| {
        for _ in 0..n {
            s.spawn(|| {
                loop {
                    let Some((name, root)) = jobs.lock().unwrap().pop() else { break };
                    let report = three_ways(&root, &name);
                    let out = base.join("target/scratch/coldwarm").join(format!("{name}.diff"));
                    if report.is_empty() {
                        let _ = std::fs::remove_file(out);
                    } else {
                        std::fs::write(out, &report).unwrap();
                        failed.lock().unwrap().push(name);
                    }
                }
            });
        }
    });
    let failed = failed.into_inner().unwrap();
    assert!(failed.is_empty(), "cold and warm differ: {failed:?}");
}

#[test]
fn a_package_that_runs_lua_says_the_same_built_and_served() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("coldwarm-lua");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("luapkg.sty"),
        "\\ProvidesPackage{luapkg}\n\\newcommand\\before{}\n\\directlua{pkgvalue = 7}\n\\newcommand\\after{}\n",
    )
    .unwrap();
    let text = "\\documentclass{article}\n\\usepackage{luapkg}\n\\begin{document}\n\
                \\ifnum\\directlua{tex.print(pkgvalue)}=7 \\def\\seven{}\\fi\n\\end{document}\n";
    let main = dir.join("main.tex");
    std::fs::write(&main, text).unwrap();
    let mut cfg = crate::support::config();
    cfg.engine = Some(satex::project::config::Engine::LuaTeX);
    cfg.cache.dir = Some(dir.join("cache"));
    crate::support::seed_kernel(&cfg);
    cfg.cache.document = false;
    let built = Machine::analyze(text, Some(&main), &cfg);
    let served = Machine::analyze(text, Some(&main), &cfg);
    assert!(crate::support::defined(&built, "seven"), "the run that read the package knows pkgvalue");
    assert!(crate::support::defined(&served, "seven"), "the run served from its cache knows pkgvalue");
    assert_eq!(difference(&said(&built), &said(&served)), "", "packages built vs served");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_let_copy_of_a_cached_definition_replays_kept_calls_built_and_served() {
    if !installed() {
        return;
    }
    let dir = crate::support::stable_dir("coldwarm-let-memo");
    let (doc, lib) = (dir.join("doc"), dir.join("lib"));
    std::fs::create_dir_all(&doc).unwrap();
    std::fs::create_dir_all(&lib).unwrap();
    let steps = "\\count@=5 ".repeat(100);
    std::fs::write(lib.join("worker.sty"), format!("\\ProvidesPackage{{worker}}\n\\def\\work{{{steps}}}\n")).unwrap();
    std::fs::write(lib.join("copier.sty"), "\\ProvidesPackage{copier}\n\\let\\alias\\work\n").unwrap();
    let text = "\\documentclass{article}\n\\usepackage{worker}\n\\usepackage{copier}\n\\begin{document}\n\\work\\work\\alias\\alias\n\\end{document}\n";
    let main = doc.join("main.tex");
    std::fs::write(&main, text).unwrap();
    let mut cfg = crate::support::config();
    cfg.search_paths.push(lib);
    cfg.cache.dir = Some(dir.join("cache"));
    crate::support::seed_kernel(&cfg);
    cfg.cache.document = false;
    let built = Machine::analyze(text, Some(&main), &cfg);
    let served = Machine::analyze(text, Some(&main), &cfg);
    assert_eq!(difference(&said(&built), &said(&served)), "", "packages built vs served");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_line_read_between_served_parts_names_the_same_calls() {
    let deep = "\\RequirePackage{leaf}\n\\def\\midmade{}\n";
    for (tag, outer) in [
        ("first", "\\RequirePackage{mid}\n\\catcode`\\!=13\n"),
        ("later", "\\def\\before{}\n\\catcode`\\|=13\n\\RequirePackage{mid}\n\\catcode`\\!=13\n"),
        ("two", "\\def\\before{}\n\\RequirePackage{mid}\\RequirePackage{side}\n\\catcode`\\!=13\n"),
    ] {
        // Outside the document's folder, so that the project's last call stays `\usepackage`.
        let dir = crate::support::tmp_root().join(format!("coldwarm-between-{tag}"));
        let _ = std::fs::remove_dir_all(&dir);
        let (doc, lib) = (dir.join("doc"), dir.join("lib"));
        std::fs::create_dir_all(&doc).unwrap();
        std::fs::create_dir_all(&lib).unwrap();
        for (name, text) in
            [("outer", outer), ("mid", deep), ("side", deep), ("leaf", "\\def\\leafmade{}\n\\catcode`\\?=13\n")]
        {
            std::fs::write(lib.join(format!("{name}.sty")), text).unwrap();
        }
        let text = "\\documentclass{article}\n\\usepackage{outer}\n\\begin{document}\nx\n\\end{document}\n";
        let main = doc.join("main.tex");
        std::fs::write(&main, text).unwrap();
        let mut cfg = crate::support::config();
        cfg.search_paths.push(lib);
        cfg.cache.dir = Some(dir.join("cache"));
        crate::support::seed_kernel(&cfg);
        cfg.cache.document = false;
        let runs = [(); 3].map(|()| said(&Machine::analyze(text, Some(&main), &cfg)));
        let place = |row: &&String| row.starts_with("occ|Catcode|@|") && row.contains("outer.sty");
        let first = runs[0].iter().find(place).expect("the line that loads the package changes `@`");
        assert!(first.contains("main.tex:2:1"), "{tag}: {first}");
        for (n, run) in runs.iter().enumerate().skip(1) {
            assert_eq!(difference(&runs[0], run), "", "{tag}: read against run {n} from the cache");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_rerun_of_a_build_does_not_run_lua_on_the_first_runs_state() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("coldwarm-lua-rerun");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let text = "\\documentclass{article}\n\\directlua{n = 0}\n\\begin{document}\n\\directlua{n = n + 1}\n\
                \\section{A}\\label{a} See Section~\\ref{a}.\n\n\
                \\ifnum\\directlua{tex.print(n)}=1 \\def\\one{}\\fi\n\\end{document}\n";
    let main = dir.join("main.tex");
    std::fs::write(&main, text).unwrap();
    let mut cfg = crate::support::config();
    cfg.engine = Some(satex::project::config::Engine::LuaTeX);
    cfg.cache.dir = Some(dir.join("cache"));
    crate::support::seed_kernel(&cfg);
    let mut checkpoints = satex::analysis::machine::Checkpoints::new(&cfg);
    let built = Machine::build(&mut checkpoints, text, &main, &cfg, true);
    assert!(crate::support::defined(&built, "one"), "every run steps the counter once, from a fresh state");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_row_raised_after_a_load_stands_at_the_same_place_built_and_served() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("coldwarm-place");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let text = "\\documentclass{article}\n\\usepackage[T1]{fontenc}\n\\begin{document}\nText.\n\\end{document}\n";
    let main = dir.join("main.tex");
    std::fs::write(&main, text).unwrap();
    let mut cfg = crate::support::config();
    cfg.cache.dir = Some(dir.join("cache"));
    crate::support::seed_kernel(&cfg);
    cfg.cache.document = false;
    let built = said(&Machine::analyze(text, Some(&main), &cfg));
    let served = said(&Machine::analyze(text, Some(&main), &cfg));
    assert_eq!(difference(&built, &served), "", "packages built vs served");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_line_cut_falls_on_the_same_step_built_and_served() {
    if !installed() {
        return;
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/documents/cut_inside_include");
    assert_eq!(three_ways(&root, "cut-built-served"), "");
}

#[test]
fn a_font_served_from_a_cache_keeps_its_identifier() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("coldwarm-font-identifier");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("own.sty"), "\\ProvidesPackage{own}\n\\font\\mwe=cmr10 \\relax\n").unwrap();
    let main = dir.join("main.tex");
    let mut cfg = crate::support::config();
    cfg.cache.dir = Some(dir.join("cache"));
    crate::support::seed_kernel(&cfg);
    cfg.cache.document = false;
    let run = |before: &str| {
        let text = format!(
            "\\documentclass{{article}}\n{before}\\usepackage{{own}}\n\\begin{{document}}\n\
             \\mwe\\expandafter\\ifx\\the\\font\\mwe \\def\\same{{}}\\fi\n\\end{{document}}\n"
        );
        std::fs::write(&main, &text).unwrap();
        let analysis = Machine::analyze(&text, Some(&main), &cfg);
        crate::support::defined(&analysis, "same")
    };
    assert!(run(""), "read");
    assert!(run("\\ifx\\mweA\\mweB\\fi\n"), "served");
    let _ = std::fs::remove_dir_all(&dir);
}

fn built_and_served(tag: &str, package: &str, body: &str, line_steps: u64) -> (Vec<String>, Vec<String>) {
    let dir = crate::support::tmp_root().join(format!("coldwarm-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("own.sty"), format!("\\ProvidesPackage{{own}}\n{package}\n")).unwrap();
    let text =
        format!("\\documentclass{{article}}\n\\usepackage{{own}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let main = dir.join("main.tex");
    std::fs::write(&main, &text).unwrap();
    let mut cfg = crate::support::config();
    cfg.cache.dir = Some(dir.join("cache"));
    crate::support::seed_kernel(&cfg);
    cfg.cache.document = false;
    if line_steps > 0 {
        cfg.limits.line_steps = line_steps;
    }
    let built = said(&Machine::analyze(&text, Some(&main), &cfg));
    let served = said(&Machine::analyze(&text, Some(&main), &cfg));
    let _ = std::fs::remove_dir_all(&dir);
    (built, served)
}

const SHORT_LINE: u64 = 20_000;

#[test]
fn a_load_that_was_cut_leaves_the_same_doubt_built_and_served() {
    if !installed() {
        return;
    }
    let package = "\\count255=0 \\loop\\advance\\count255 1 \\ifnum\\count255<9000000 \\repeat\n\\newcommand\\after{}";
    let body = "\\ifnum\\count255=9000000 \\def\\whole{}\\fi\n\\undefinedcommand\n\\after";
    let (built, served) = built_and_served("cut-load", package, body, SHORT_LINE);
    assert!(built.iter().any(|row| row.contains("line-budget-cut")), "the package's loop was not cut");
    assert_eq!(difference(&built, &served), "", "packages built vs served");
}

/// A cut inside an `\edef` leaves an unknown token for the text it dropped, which runs where the token does (tex.web §
/// 366 expands it, § 1206 stores it). A cache holds the token, so it must hold what it stands for.
#[test]
fn what_a_cut_dropped_is_the_same_built_and_served() {
    if !installed() {
        return;
    }
    let cut = |name: &str| {
        format!(
            r"\count1=\pdfuniformdeviate 2 \multiply\count1 by 58 \def\r#1{{\ifnum#1=40 \noexpand\gdef\noexpand{name}{{2}}\fi\ifnum#1<\count1 \expandafter\r\expandafter{{\the\numexpr#1+1\relax}}\fi}}\edef\t{{\r{{0}}}}"
        )
    };
    let (built, served) = built_and_served("cut-text", &cut(r"\late"), r"\def\late{1}\t\edef\R{\late}", 0);
    let told =
        |rows: &[String]| rows.iter().any(|r| r.contains("text a cut dropped may have run") && r.contains("\\late"));
    assert!(told(&built), "the cut kept no text: {built:#?}");
    assert_eq!(difference(&built, &served), "", "packages built vs served");

    let dir = crate::support::tmp_root().join("coldwarm-cut-text-of-the-document");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("own.sty"), "\\ProvidesPackage{own}\n\\def\\late{1}\\def\\lately{1}\n\\t\n").unwrap();
    let mut cfg = crate::support::config();
    cfg.cache.document = false;
    let mut run = |cache: &str, name: &str| {
        let head = format!("\\documentclass{{article}}\n{}\n\\usepackage{{own}}\n", cut(name));
        let text = format!("{head}\\begin{{document}}\n\\edef\\R{{\\late\\lately}}\n\\end{{document}}\n");
        std::fs::write(dir.join("main.tex"), &text).unwrap();
        cfg.cache.dir = Some(dir.join(cache));
        crate::support::seed_kernel(&cfg);
        said(&Machine::analyze(&text, Some(&dir.join("main.tex")), &cfg))
    };
    run("shared", "\\late  ");
    let (served, alone) = (run("shared", "\\lately"), run("alone", "\\lately"));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(difference(&alone, &served), "", "served after a document whose cut dropped other text");
}

#[test]
fn a_limit_a_served_load_reached_is_named_once() {
    if !installed() {
        return;
    }
    let package = "\\count255=0 \\loop\\advance\\count255 1 \\ifnum\\count255<9000000 \\repeat";
    let body = "\\count1=0 \\loop\\advance\\count1 1 \\ifnum\\count1<9000000 \\repeat";
    let (built, served) = built_and_served("limit-once", package, body, SHORT_LINE);
    assert_eq!(built.iter().filter(|row| row.contains("|limit-reached|")).count(), 1, "{built:?}");
    assert_eq!(difference(&built, &served), "", "packages built vs served");
}

#[test]
fn typed_numbers_made_in_a_load_are_named_the_same_built_and_served() {
    if !installed() {
        return;
    }
    let package = "\\newcount\\drawn \\drawn=\\pdfuniformdeviate 1000 \\newcommand\\after{}";
    let body = "\\count255=\\pdfuniformdeviate 1000 \\typeout{drawn \\the\\drawn, \\the\\count255}\n\
                \\ifnum\\drawn>\\count255 \\def\\larger{}\\fi\n\\after";
    let (built, served) = built_and_served("typed-load", package, body, 0);
    assert_eq!(difference(&built, &served), "", "packages built vs served");
}

#[test]
fn a_choice_made_in_a_load_joins_the_same_built_and_served() {
    if !installed() {
        return;
    }
    let package = "\\ifodd\\pdfuniformdeviate 7 \\def\\branch{odd}\\else\\def\\branch{even}\\def\\onlyeven{}\\fi";
    let body = "\\typeout{\\branch}\\onlyeven\n\\undefinedcommand";
    let (built, served) = built_and_served("fork-load", package, body, 0);
    assert!(built.iter().any(|row| row.contains("undefinedcommand")), "the document's error is among the rows");
    assert_eq!(difference(&built, &served), "", "packages built vs served");
}

fn at_two_clocks(tag: &str, package: &str, body: &str, built: &str, served: &str) -> [Analysis; 3] {
    at_two_clocks_in(None, tag, package, body, built, served)
}

fn at_two_clocks_in(
    engine: Option<satex::project::config::Engine>,
    tag: &str,
    package: &str,
    body: &str,
    built: &str,
    served: &str,
) -> [Analysis; 3] {
    let dir = crate::support::tmp_root().join(format!("coldwarm-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("own.sty"), format!("\\ProvidesPackage{{own}}\n{package}\n\\newcommand\\after{{}}\n"))
        .unwrap();
    let text = format!(
        "\\documentclass{{article}}\n\\usepackage{{own}}\n{body}\n\\begin{{document}}\n\\after\n\\end{{document}}\n"
    );
    let main = dir.join("main.tex");
    std::fs::write(&main, &text).unwrap();
    let mut cfg = crate::support::config();
    cfg.cache.document = false;
    cfg.engine = engine;
    let mut run = |cache: &str, clock: &str| {
        cfg.clock = clock.parse().unwrap();
        cfg.cache.dir = Some(dir.join(cache));
        crate::support::seed_kernel(&cfg);
        Machine::analyze(&text, Some(&main), &cfg)
    };
    let runs = [run("cache", built), run("cache", served), run("alone", served)];
    let _ = std::fs::remove_dir_all(&dir);
    runs
}

#[test]
fn a_package_that_reads_the_clock_reads_the_date_it_runs_at() {
    if !installed() {
        return;
    }
    let package = "\\newcount\\loaded \\loaded=\\time \\multiply\\loaded\\year";
    // 12:00 is minute 720, 08:30 minute 510.
    let body = format!(
        "\\ifnum\\loaded={} \\def\\atbuilt{{}}\\fi \\ifnum\\loaded={} \\def\\atserved{{}}\\fi\n\
         \\ifnum\\year=2027 \\def\\docyear{{}}\\fi \\ifnum\\time=510 \\def\\doctime{{}}\\fi",
        720 * 2026,
        510 * 2027
    );
    let [built, served, alone] = at_two_clocks("clock", package, &body, "2026-01-01T12:00Z", "2027-06-15T08:30Z");
    let known =
        |a: &Analysis| ["atbuilt", "atserved", "docyear", "doctime"].map(|n| crate::support::presence(a, n)).join("");
    assert_eq!(known(&built), "1000", "built: the load's product and the document's date are 2026's");
    assert_eq!(known(&served), "0111", "served at 2027: the load's product is 2027's, not replayed");
    assert_eq!(difference(&said(&alone), &said(&served)), "", "served at another date vs read at it");
}

fn unserved(tag: &str, own: &str) -> (u64, Vec<String>) {
    let dir = crate::support::tmp_root().join(format!("coldwarm-nest-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("inner.sty"), "\\ProvidesPackage{inner}\n\\def\\innerone{1}\n").unwrap();
    std::fs::write(dir.join("own.sty"), own).unwrap();
    let text = "\\documentclass{article}\n\\usepackage{own}\n\\begin{document}\nx\n\\end{document}\n";
    let main = dir.join("main.tex");
    std::fs::write(&main, text).unwrap();
    let mut cfg = crate::support::config();
    cfg.cache.document = false;
    cfg.cache.dir = Some(dir.join("cache"));
    crate::support::seed_kernel(&cfg);
    let runs = [(); 2].map(|()| Machine::analyze(text, Some(&main), &cfg));
    let _ = std::fs::remove_dir_all(&dir);
    let read = runs[1].package_caches.iter().filter(|(.., state)| state != "cached");
    (runs[1].load_steps - runs[1].served_steps, read.map(|(name, _, state)| format!("{name}: {state}")).collect())
}

#[test]
fn a_package_that_asks_for_another_is_served_as_one() {
    if !installed() {
        return;
    }
    let filler = format!("% {}\n", "a comment that makes the file a long one, ".repeat(8));
    let own = |asks: &str| format!("\\ProvidesPackage{{own}}\n{asks}{filler}\\def\\ownone{{1}}\n");
    let flat = unserved("flat", &own(""));
    let nest = unserved("nest", &own("\\RequirePackage{inner}\n"));
    assert_eq!(nest, flat, "tokens of the load a served run read, and the loads not served");
}

fn own_cache(analysis: &Analysis) -> String {
    let state = analysis.package_caches.iter().rev().find(|(name, ..)| name == "own");
    state.map(|(.., state)| state.clone()).unwrap_or_default()
}

#[test]
fn a_branch_read_after_a_served_part_is_served_the_next_time() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("coldwarm-branch");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let text = "\\documentclass{article}\n\\usepackage{tikz}\n\\usepackage{datetime2}\n\\begin{document}\n\\today\n\\end{document}\n";
    let main = dir.join("main.tex");
    std::fs::write(&main, text).unwrap();
    let mut cfg = crate::support::config();
    cfg.cache.document = false;
    cfg.cache.dir = Some(dir.join("cache"));
    let mut run = |clock: &str| {
        cfg.clock = clock.parse().unwrap();
        crate::support::seed_kernel(&cfg);
        Machine::analyze(text, Some(&main), &cfg)
    };
    let runs = ["2026-01-01T12:00:01Z", "2026-01-01T12:00:02Z", "2026-01-01T12:00:02Z"].map(&mut run);
    let _ = std::fs::remove_dir_all(&dir);
    let state = |a: &Analysis| {
        let found = a.package_caches.iter().rev().find(|(name, ..)| name == "datetime2");
        found.map(|(.., state)| state.clone()).unwrap_or_default()
    };
    // An installation without datetime2 has nothing to pin.
    if state(&runs[0]).is_empty() {
        return;
    }
    assert_eq!(state(&runs[1]), "cached", "another second: served, the date filled in: {:?}", runs[1].package_caches);
    assert_eq!(state(&runs[2]), "cached", "that second again: {:?}", runs[2].package_caches);
    assert_eq!(difference(&said(&runs[1]), &said(&runs[2])), "", "read at that date vs served at it");
}

#[test]
fn a_date_a_package_only_stores_is_filled_in_where_it_is_served() {
    if !installed() {
        return;
    }
    let package = "\\newcount\\clk \\clk=\\time \\divide\\clk by 60 \\edef\\hour{\\the\\clk}\n\
                   \\multiply\\clk by -60 \\advance\\clk by \\time \\edef\\minute{\\the\\clk}\n\
                   \\edef\\thisyear{in \\the\\year!}\\edef\\stamp{\\pdfcreationdate}\\clk=-\\month";
    let body = "\\ifnum\\hour=8 \\def\\ha{}\\fi \\ifnum\\minute=30 \\def\\ma{}\\fi \\ifnum\\clk=-6 \\def\\mo{}\\fi\n\
                \\def\\want{in 2027!}\\ifx\\thisyear\\want \\def\\ya{}\\fi\n\
                \\edef\\want{\\pdfcreationdate}\\ifx\\stamp\\want \\def\\sa{}\\fi";
    let [built, served, alone] =
        at_two_clocks("clock-flow", package, body, "2026-01-01T12:00:07Z", "2027-06-15T08:30:41Z");
    let known = |a: &Analysis| ["ha", "ma", "mo", "ya", "sa"].map(|n| crate::support::presence(a, n)).join("");
    assert_eq!(known(&built), "00001", "built in 2026: only the stamp is the document's own");
    assert_eq!(known(&served), "11111", "served in 2027: every stored part is 2027's");
    assert_eq!(own_cache(&served), "cached", "no part of the load is read again: {:?}", served.package_caches);
    assert_eq!(difference(&said(&alone), &said(&served)), "", "served at another date vs read at it");
}

#[test]
fn a_seed_made_of_the_clock_is_served_while_its_test_comes_out_alike() {
    if !installed() {
        return;
    }
    let package = "\\newcount\\clk\n\\begingroup\n\\clk=\\time\n\\multiply\\clk by\\year\n\
                   \\ifnum\\clk=0 \\clk=1 \\fi\n\\xdef\\seed{\\the\\clk}\n\\endgroup";
    let body = format!("\\ifnum\\seed={} \\def\\served{{}}\\fi \\ifnum\\seed=1 \\def\\midnight{{}}\\fi", 510 * 2027);
    let known = |a: &Analysis| ["served", "midnight"].map(|n| crate::support::presence(a, n)).join("");
    let [_, served, alone] = at_two_clocks("clock-seed", package, &body, "2026-01-01T12:00Z", "2027-06-15T08:30Z");
    assert_eq!(known(&served), "10", "the seed is the serving minute's");
    assert_eq!(own_cache(&served), "cached", "the test came out alike: {:?}", served.package_caches);
    assert_eq!(difference(&said(&alone), &said(&served)), "", "served at another minute vs read at it");
    let [_, served, alone] = at_two_clocks("clock-seed0", package, &body, "2026-01-01T12:00Z", "2027-06-15T00:00Z");
    assert_eq!(known(&served), "01", "at midnight the product is 0 and the seed 1");
    assert_ne!(own_cache(&served), "cached", "the test comes out differently: read again");
    assert_eq!(difference(&said(&alone), &said(&served)), "", "served at midnight vs read at it");
}

/// LuaTeX asks each token of a body whether it means `\\alignmark`, which is not a look at its text.
#[test]
fn a_body_that_names_the_seed_does_not_look_at_it_with_lua_either() {
    if !installed() {
        return;
    }
    let package = "\\newcount\\clk\n\\begingroup\n\\clk=\\time\n\\multiply\\clk by\\year\n\\xdef\\seed{\\the\\clk}\n\\endgroup\n\
                   \\def\\setseed#1{\\def\\seed{#1}}\n\\let\\mark=\\alignmark\n\\def\\one\\mark1{<\\mark1>}";
    let body = "\\edef\\said{\\one{a}}\\def\\wanted{<a>}\\ifx\\said\\wanted \\def\\served{}\\fi";
    let luatex = Some(satex::project::config::Engine::LuaTeX);
    let [_, served, alone] =
        at_two_clocks_in(luatex, "clock-seed-lua", package, body, "2026-01-01T12:00Z", "2027-06-15T08:30Z");
    assert_eq!(crate::support::presence(&served, "served"), "1", "`\\alignmark` is a parameter character");
    assert_eq!(own_cache(&served), "cached", "{:?}", served.package_caches);
    assert_eq!(difference(&said(&alone), &said(&served)), "", "served at another minute vs read at it");
}

#[test]
fn a_date_a_package_looks_at_is_read_again_where_it_differs() {
    if !installed() {
        return;
    }
    let package = "\\expandafter\\def\\csname in\\the\\year\\endcsname{}\\ifnum\\month>6 \\def\\late{}\\fi";
    let body = "";
    let known = |a: &Analysis| ["in2026", "in2027", "late"].map(|n| crate::support::presence(a, n)).join("");
    let [built, served, alone] = at_two_clocks("clock-look", package, body, "2026-01-01T12:00Z", "2026-03-09T08:30Z");
    assert_eq!((known(&built).as_str(), known(&served).as_str()), ("100", "100"));
    assert_eq!(own_cache(&served), "cached", "same year, same half: {:?}", served.package_caches);
    assert_eq!(difference(&said(&alone), &said(&served)), "", "served on another day vs read on it");
    let [_, served, alone] = at_two_clocks("clock-look2", package, body, "2026-01-01T12:00Z", "2026-09-09T08:30Z");
    assert_eq!(known(&served), "101", "the test on the month comes out differently");
    assert_ne!(own_cache(&served), "cached");
    assert_eq!(difference(&said(&alone), &said(&served)), "", "served in the other half vs read in it");
    let [_, served, alone] = at_two_clocks("clock-look3", package, body, "2026-01-01T12:00Z", "2027-01-01T12:00Z");
    assert_eq!(known(&served), "010", "the name is the serving year's");
    assert_ne!(own_cache(&served), "cached");
    assert_eq!(difference(&said(&alone), &said(&served)), "", "served next year vs read then");
}

fn cache_state(analysis: &Analysis, package: &str) -> String {
    let state = analysis.package_caches.iter().rev().find(|(name, ..)| name == package);
    state.map(|(.., state)| state.clone()).unwrap_or_default()
}

#[test]
fn datetime2_is_served_at_another_clock_with_that_clock_s_date() {
    if !installed() {
        return;
    }
    let body = "\\makeatletter\\ifnum\\@dtm@currentyear=2027 \\def\\yearok{}\\fi
                \\ifnum\\@dtm@currentmonth=6 \\def\\monthok{}\\fi\\ifnum\\@dtm@currentday=15 \\def\\dayok{}\\fi
                \\ifnum\\@dtm@currenthour=8 \\def\\hourok{}\\fi\\ifnum\\@dtm@currentsecond=41 \\def\\secok{}\\fi\\makeatother";
    let [built, served, alone] =
        at_two_clocks("clock-dtm", "\\RequirePackage{datetime2}", body, "2026-01-12T12:00:07Z", "2027-06-15T08:30:41Z");
    // An installation without datetime2 has nothing to pin.
    if cache_state(&built, "datetime2").is_empty() {
        return;
    }
    let known = |a: &Analysis| {
        ["yearok", "monthok", "dayok", "hourok", "secok"].map(|n| crate::support::presence(a, n)).join("")
    };
    assert_eq!(known(&built), "00000", "built in 2026: none of the 2027 values");
    assert_eq!(known(&served), "11111", "served in 2027: every stored part is 2027's");
    assert_eq!(cache_state(&served, "datetime2"), "cached", "{:?}", served.package_caches);
    assert_eq!(difference(&said(&alone), &said(&served)), "", "served at another date vs read at it");
}

#[test]
fn a_date_taken_apart_is_served_where_its_tests_come_out_alike() {
    if !installed() {
        return;
    }
    let package = "\\def\\parse#1:#2#3#4#5#6#7#8#9\\relax{\\def\\yr{#2#3#4#5}\\ifnum#8<2 \\def\\early{}\\fi}
                   \\edef\\stamp{\\pdfcreationdate}\\expandafter\\parse\\stamp\\relax
                   \\ifnum\\day<15 \\def\\first{}\\fi";
    let body = "\\def\\want{2027}\\ifx\\yr\\want \\def\\yrok{}\\fi";
    let known = |a: &Analysis| ["yrok", "early", "first"].map(|n| crate::support::presence(a, n)).join("");
    let built_at = "2026-01-12T12:00Z";
    for (tag, at, want, cached) in [
        ("clock-parse", "2027-06-14T08:30Z", "111", true),
        ("clock-parse1", "2027-06-09T08:30Z", "111", false),
        ("clock-parse2", "2027-06-15T08:30Z", "110", false),
        ("clock-parse3", "2027-06-20T08:30Z", "100", false),
    ] {
        let [built, served, alone] = at_two_clocks(tag, package, body, built_at, at);
        assert_eq!(known(&built), "011", "built on the 12th of 2026");
        assert_eq!(known(&served), want, "served at {at}");
        assert_eq!(own_cache(&served) == "cached", cached, "served at {at}: {:?}", served.package_caches);
        assert_eq!(difference(&said(&alone), &said(&served)), "", "served at {at} vs read at it");
    }
}

#[test]
fn pgfmath_draws_the_same_built_at_one_date_and_served_at_another() {
    if !installed() {
        return;
    }
    let [_, served, alone] = at_two_clocks(
        "clock-pgf",
        "\\RequirePackage{pgfmath}",
        "\\pgfmathsetmacro\\r{rnd}",
        "2026-01-01T12:00Z",
        "2027-06-15T08:30Z",
    );
    assert_eq!(difference(&said(&alone), &said(&served)), "", "served at another date vs read at it");
}

#[test]
fn pgfmath_rand_with_an_unknown_seed_reaches_the_end() {
    if !installed() {
        return;
    }
    let mut cfg = crate::support::config();
    cfg.clock = satex::project::config::Clock::Unknown;
    let text =
        "\\documentclass{article}\\usepackage{pgfmath}\n\\pgfmathparse{rand}\n\\begin{document}x\\end{document}\n";
    let a = Machine::analyze(text, None, &cfg);
    let codes = crate::support::codes(&a);
    assert!(!codes.iter().any(|c| c == "missing-end" || c == "analysis-ended-early"), "{codes:?}");
}

type Run<'a> = (&'a str, &'a str, &'a [(&'a str, &'a str)]);

fn one_cache(tag: &str, package: &str, runs: &[Run]) -> (Vec<Analysis>, Analysis) {
    let dir = crate::support::tmp_root().join(format!("coldwarm-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("own.sty"), format!("\\ProvidesPackage{{own}}\n{package}\n\\newcommand\\after{{}}\n"))
        .unwrap();
    let mut cfg = crate::support::config();
    cfg.cache.document = false;
    let mut analyze = |cache: &str, (name, text, files): &Run| {
        files.iter().for_each(|(file, content)| std::fs::write(dir.join(file), content).unwrap());
        let main = dir.join(name);
        std::fs::write(&main, text).unwrap();
        cfg.cache.dir = Some(dir.join(cache));
        crate::support::seed_kernel(&cfg);
        Machine::analyze(text, Some(&main), &cfg)
    };
    let shared: Vec<Analysis> = runs.iter().map(|run| analyze("cache", run)).collect();
    let alone = analyze("alone", runs.last().unwrap());
    let _ = std::fs::remove_dir_all(&dir);
    (shared, alone)
}

#[test]
fn a_package_that_expands_the_job_name_sees_each_documents_own() {
    if !installed() {
        return;
    }
    let package = "\\edef\\JobAtLoad{\\jobname}\\xdef\\JobGlobal{\\jobname}\n\
                   \\expandafter\\def\\csname at\\jobname\\endcsname{}\n\
                   \\newwrite\\ownout \\immediate\\openout\\ownout=\\jobname.zz \\immediate\\write\\ownout{x}\\immediate\\closeout\\ownout\n\
                   \\IfFileExists{\\jobname.cfg}{\\def\\HasCfg{}}{}";
    let text = "\\documentclass{article}\n\\usepackage{own}\n\\edef\\here{\\jobname}\n\
                \\ifx\\here\\JobAtLoad \\def\\okedef{}\\fi \\ifx\\here\\JobGlobal \\def\\okxdef{}\\fi\n\
                \\expandafter\\ifx\\csname at\\jobname\\endcsname\\relax\\else\\def\\okcsname{}\\fi\n\
                \\IfFileExists{\\jobname.zz}{\\def\\okopenout{}}{}\n\\begin{document}\n\\after\n\\end{document}\n";
    let (runs, alone) = one_cache("jobname", package, &[("a.tex", text, &[]), ("b.tex", text, &[("b.cfg", "cfg\n")])]);
    let names = ["okedef", "okxdef", "okcsname", "okopenout", "HasCfg"];
    let known = |a: &Analysis| names.map(|n| crate::support::presence(a, n)).join("");
    assert_eq!(known(&runs[0]), "11110", "a, read");
    assert_eq!(known(&runs[1]), "11111", "b, after a on one cache");
    assert_eq!(difference(&said(&alone), &said(&runs[1])), "", "b alone vs b after a");
}

#[test]
fn a_file_a_package_hashes_is_stamped_like_one_it_reads() {
    if !installed() {
        return;
    }
    let package = "\\edef\\Sum{\\pdfmdfivesum file{data.txt}}";
    let text = "\\documentclass{article}\n\\usepackage{own}\n\\edef\\Now{\\pdfmdfivesum file{data.txt}}\n\
                \\ifx\\Sum\\Now \\def\\same{}\\fi\n\\begin{document}\n\\after\n\\end{document}\n";
    let runs: [Run; 2] =
        [("main.tex", text, &[("data.txt", "one\n")]), ("main.tex", text, &[("data.txt", "another\n")])];
    let (runs, alone) = one_cache("hashed", package, &runs);
    assert_eq!(crate::support::presence(&runs[0], "same"), "1", "read");
    assert_eq!(crate::support::presence(&runs[1], "same"), "1", "after the file changed");
    assert_eq!(difference(&said(&alone), &said(&runs[1])), "", "alone vs after the edit");
}

#[test]
fn a_job_name_a_package_only_stores_is_filled_in_where_it_is_served() {
    if !installed() {
        return;
    }
    let package = "\\edef\\AuxName{\\jobname.aux}\\xdef\\JobGlobal{\\jobname}";
    let text = "\\documentclass{article}\n\\usepackage{own}\n\\edef\\here{\\jobname.aux}\\edef\\job{\\jobname}\n\
                \\ifx\\here\\AuxName \\def\\okedef{}\\fi \\ifx\\job\\JobGlobal \\def\\okxdef{}\\fi\n\
                \\begin{document}\n\\after\n\\end{document}\n";
    let (runs, alone) = one_cache("jobflow", package, &[("first.tex", text, &[]), ("b.tex", text, &[])]);
    let known = |a: &Analysis| ["okedef", "okxdef"].map(|n| crate::support::presence(a, n)).join("");
    assert_eq!(known(&runs[0]), "11", "first, read");
    assert_eq!(known(&runs[1]), "11", "b, after first on one cache");
    assert_eq!(own_cache(&runs[1]), "cached", "no part of the load is read again: {:?}", runs[1].package_caches);
    assert_eq!(difference(&said(&alone), &said(&runs[1])), "", "b alone vs b after first");
}

fn graph_of(a: &Analysis) -> (String, Vec<u8>) {
    let g = &a.graph;
    let edges: Vec<_> = (0..g.len()).map(|v| g.outgoing(satex::engine::env::NodeId::at(v)).to_vec()).collect();
    (format!("{edges:?}"), postcard::to_allocvec(g).expect("encodes"))
}

#[test]
fn a_run_that_builds_the_kernel_keeps_the_vertex_cap() {
    if !installed() {
        return;
    }
    let mut cfg = crate::support::config();
    cfg.cache.enabled = false;
    let text = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
    let a = Machine::analyze(text, None, &cfg);
    assert_eq!(a.graph.cap, cfg.limits.vertices);
}

#[test]
fn a_graph_does_not_depend_on_what_the_cache_holds() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("coldwarm-graph-cache-state");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("own.sty"),
        "\\ProvidesPackage{own}\n\\RequirePackage{xcolor}\n\\newcommand\\own[1]{\\textcolor{red}{#1}}\n",
    )
    .unwrap();
    let text = "\\documentclass{article}\n\\usepackage{own}\n\\begin{document}\n\\own{x}\n\\end{document}\n";
    let main = dir.join("main.tex");
    std::fs::write(&main, text).unwrap();
    let mut cfg = crate::support::config();
    cfg.cache.dir = Some(dir.join("cache"));
    cfg.cache.document = false;
    let runs: Vec<_> = (0..3).map(|_| graph_of(&Machine::analyze(text, Some(&main), &cfg))).collect();
    let _ = std::fs::remove_dir_all(&dir);
    for (i, run) in runs.iter().enumerate().skip(1) {
        assert!(runs[0].0 == run.0, "run {i}: edges differ from the run that built the caches");
        assert!(runs[0].1 == run.1, "run {i}: stored bytes differ from the run that built the caches");
    }
}

fn files_read_and_served(tag: &str, files: &[(&str, &str)], main: &str) -> (Vec<String>, Vec<String>, Vec<String>) {
    let dir = crate::support::tmp_root().join(format!("coldwarm-files-{tag}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let path = dir.join("main.tex");
    std::fs::write(&path, main).unwrap();
    let mut cfg = crate::support::config();
    cfg.cache.dir = Some(dir.join("cache"));
    crate::support::seed_kernel(&cfg);
    cfg.cache.document = false;
    cfg.cache.files = true;
    let all = |a: &Analysis| -> Vec<String> {
        reported(a).into_iter().chain(satex::linter::lint(a).iter().map(|f| format!("{f:?}"))).collect()
    };
    let read = all(&Machine::analyze(main, Some(&path), &cfg));
    let second = Machine::analyze(main, Some(&path), &cfg);
    let states = second
        .package_caches
        .iter()
        .filter(|(name, ..)| files.iter().any(|(file, _)| name.ends_with(file)))
        .map(|(name, _, state)| format!("{name}: {state}"))
        .collect();
    let served = all(&second);
    let _ = std::fs::remove_dir_all(&dir);
    (read, served, states)
}

/// A file the body reads between paragraphs, with text, a list, definitions, a counter and
/// references in it.
const PART: &str = "First paragraph with \\shared{emphasis} and math $x^2$.\n\n\\newcommand\\partmade{made in the part}\n\\stepcounter{mine}\nSecond paragraph, \\undefinedmacro{} and \\ref{sec:before} and \\ref{nowhere}.\n\n\\begin{itemize}\n\\item One item.\n\\item Another with \\textbf{bold}.\n\\end{itemize}\n\n\\def\\unusedhere{never used}\nLast paragraph \\themine.\n\n";

#[test]
fn a_file_the_body_inputs_says_the_same_read_and_served() {
    if !installed() {
        return;
    }
    let main = "\\documentclass{article}\n\\newcommand\\shared[1]{\\emph{#1}}\n\\newcounter{mine}\n\\begin{document}\nBefore.\\label{sec:before}\n\n\\input{part}\n\nAfter \\partmade{} and \\themine, see \\ref{sec:before}.\n\\end{document}\n";
    let (read, served, states) = files_read_and_served("input", &[("part.tex", PART)], main);
    assert_eq!(difference(&read, &served), "", "read against served");
    assert!(read.iter().any(|row| row.contains("unused-definition") && row.contains("unusedhere")), "{read:#?}");
    assert!(
        states.iter().any(|s| satex::analysis::machine::cache_served(s.rsplit(": ").next().unwrap())),
        "{states:?}"
    );
}

#[test]
fn a_served_file_keeps_the_conditionals_it_met() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join("coldwarm-files-conditionals");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let part = "Text of the part.\n\n\\ifnum\\value{mine}>0 one\\else none\\fi\n\\pick1\n\n\\ifodd\\value{mine} odd\\fi\n\nMore text.\n\n";
    std::fs::write(dir.join("part.tex"), part).unwrap();
    let mut cfg = crate::support::config();
    cfg.cache.dir = Some(dir.join("cache"));
    crate::support::seed_kernel(&cfg);
    cfg.cache.document = false;
    let path = dir.join("main.tex");
    let main = "\\documentclass{article}\n\\newcounter{mine}\n\\newcommand\\pick[1]{\\ifnum#1=0 zero\\else more\\fi}\n\\begin{document}\n\\pick0\n\n\\input{part}\n\nAfter.\n\\end{document}\n";
    std::fs::write(&path, main).unwrap();
    let mut met = |files: bool| {
        cfg.cache.files = files;
        let a = Machine::analyze(main, Some(&path), &cfg);
        let rows: Vec<String> = (a.facts.conditionals.iter())
            .map(|c| format!("{} {:?}", a.interner.name(c.name), (c.at, &c.arms, c.fi, &c.taken, c.undecided)))
            .collect();
        let served = (a.package_caches.iter())
            .any(|(name, _, state)| name.ends_with("part.tex") && satex::analysis::machine::cache_served(state));
        (rows, served)
    };
    // A build's second run is served what its first one stored, so only a run without is a fresh read.
    met(true);
    let ((read, _), (again, served)) = (met(false), met(true));
    assert!(served, "the file is served");
    let lost: Vec<_> = read.iter().filter(|row| !again.contains(row)).collect();
    let more: Vec<_> = again.iter().filter(|row| !read.contains(row)).collect();
    assert!(lost.is_empty() && more.is_empty(), "lost {lost:#?}, more {more:#?}");
    assert_eq!(read, again, "in the same order");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chapters_that_write_labels_say_the_same_read_and_served() {
    if !installed() {
        return;
    }
    let a = "\\chapter{First}\\label{ch:a}\nText with \\shared{emphasis}, see \\ref{ch:b} on page \\pageref{ch:b}.\n\\stepcounter{mine}\n\n\\section{Inner}\\label{sec:a}\n\\begin{figure}\n  \\caption{A figure}\\label{fig:a}\n\\end{figure}\nMore text. \\undefinedmacro\n";
    let b = "\\chapter{Second}\\label{ch:b}\nSee \\ref{ch:a} and \\ref{fig:a}. Counter mine is \\themine.\n\\renewcommand\\shared[1]{\\textbf{#1}}\n\\begin{equation}\n  a = b \\label{eq:b}\n\\end{equation}\n";
    let c = "\\chapter{Third}\\label{ch:c}\nUses \\shared{bold now}, \\ref{eq:b} and \\ref{nowhere}.\n\\stepcounter{mine}\\themine\n\n\\section{Last}\nText $x^2$ and the end.\n";
    let main = "\\documentclass{report}\n\\newcommand\\shared[1]{\\emph{#1}}\n\\newcounter{mine}\n\\begin{document}\n\\tableofcontents\n\\include{a}\n\\include{b}\n\\include{c}\n\\end{document}\n";
    let (read, served, states) = files_read_and_served("include", &[("a.tex", a), ("b.tex", b), ("c.tex", c)], main);
    assert_eq!(difference(&read, &served), "", "read against served");
    assert!(read.iter().any(|row| row.contains("unused-label") && row.contains("sec:a")), "{read:#?}");
    assert!(states.iter().all(|s| !s.contains(".aux")), "{states:?}");
}

#[test]
fn a_file_is_read_again_where_the_state_it_read_differs() {
    if !installed() {
        return;
    }
    let main = |shared: &str| {
        format!(
            "\\documentclass{{article}}\n\\newcommand\\shared[1]{{{shared}}}\n\\newcounter{{mine}}\n\\begin{{document}}\nBefore.\\label{{sec:before}}\n\n\\input{{part}}\n\nAfter \\partmade.\n\\end{{document}}\n"
        )
    };
    let dir = crate::support::tmp_root().join("coldwarm-files-state");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("part.tex"), PART).unwrap();
    let path = dir.join("main.tex");
    let mut cfg = crate::support::config();
    cfg.cache.dir = Some(dir.join("cache"));
    crate::support::seed_kernel(&cfg);
    cfg.cache.document = false;
    let mut run = |files: bool, shared: &str| {
        cfg.cache.files = files;
        let text = main(shared);
        std::fs::write(&path, &text).unwrap();
        reported(&Machine::analyze(&text, Some(&path), &cfg))
    };
    run(true, "\\emph{#1}");
    let served = run(true, "\\undefinedinshared #1");
    let alone = run(false, "\\undefinedinshared #1");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(difference(&alone, &served), "", "no cache against a cache recorded in another state");
    assert!(served.iter().any(|row| row.contains("undefinedinshared")), "{served:#?}");
}

const DOCUMENTS: &[(&str, &str, &str)] = &[
    ("hyperref", "\\usepackage[hidelinks]{hyperref}", "\\section{A}\\label{a}\\ref{a}\\href{u}{t}"),
    ("tikz", "\\usepackage{tikz}\\usetikzlibrary{calc}", "\\tikz\\draw (0,0) -- ($(1,1)!0.5!(2,0)$);"),
    ("ams", "\\usepackage{amsmath,amsthm}\\newtheorem{T}{T}", "\\begin{T}x\\end{T}\\begin{align}a&=b\\end{align}"),
    ("siunitx", "\\usepackage{siunitx}", "\\qty{3}{\\metre}"),
    ("listings", "\\usepackage{listings}\\lstset{language=C}", "\\begin{lstlisting}\nint x;\n\\end{lstlisting}"),
    ("babel", "\\usepackage[ngerman]{babel}\\usepackage{csquotes}", "\\enquote{\"Ubung}"),
    ("tables", "\\usepackage{booktabs,xcolor,graphicx}", "\\begin{tabular}{l}\\toprule a\\\\\\end{tabular}"),
];

#[test]
fn every_kind_of_fact_is_the_same_read_served_and_served_from_a_shared_cache() {
    if !installed() {
        return;
    }
    let root = crate::support::tmp_root().join("coldwarm-kinds");
    let _ = std::fs::remove_dir_all(&root);
    let run = |cache: &str, (name, preamble, body): &(&str, &str, &str)| {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let main = dir.join("main.tex");
        let text = format!("\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
        std::fs::write(&main, &text).unwrap();
        let mut cfg = crate::support::config();
        cfg.cache.dir = Some(root.join(cache));
        crate::support::seed_kernel(&cfg);
        cfg.cache.document = false;
        said(&Machine::analyze(&text, Some(&main), &cfg))
    };
    let alone: Vec<_> = DOCUMENTS.iter().map(|d| [run(d.0, d), run(d.0, d)]).collect();
    let shared = [(); 2].map(|()| DOCUMENTS.iter().map(|d| run("shared", d)).collect::<Vec<_>>());
    let _ = std::fs::remove_dir_all(&root);
    let rows: Vec<_> = (0..DOCUMENTS.len()).collect();
    crate::support::table(
        &rows,
        |&i| DOCUMENTS[i].0,
        |&i| {
            let [read, served] = &alone[i];
            let runs = [("served", served), ("filled by others", &shared[0][i]), ("again", &shared[1][i])];
            let apart = runs.map(|(how, said)| (how, difference(read, said)));
            let apart: Vec<_> =
                apart.iter().filter(|(_, d)| !d.is_empty()).map(|(how, d)| format!("{how}:\n{d}")).collect();
            (!apart.is_empty()).then(|| apart.join("\n"))
        },
    );
}

fn built_and_served_agree(name: &str, of: &str) {
    if !crate::support::tagging_installed() {
        return;
    }
    let main = Path::new(env!("CARGO_MANIFEST_DIR")).join(of);
    let mut cfg = crate::support::config();
    let cache = crate::support::tmp_root().join(format!("coldwarm-kernel-{name}"));
    let _ = std::fs::remove_dir_all(&cache);
    cfg.cache.dir = Some(cache.clone());
    cfg.cache.document = false;
    let text = std::fs::read_to_string(&main).unwrap();
    let [built, served, again] = [(); 3].map(|()| Machine::analyze(&text, Some(&main), &cfg));
    let _ = std::fs::remove_dir_all(&cache);
    let cached = |a: &Analysis| a.format.as_ref().is_some_and(|f| f.cached);
    assert!(!cached(&built) && cached(&served));
    for (how, a, b) in [("built, then served", &built, &served), ("served twice", &served, &again)] {
        let told = difference(&said(a), &said(b));
        let words = b.apart(a).err().unwrap_or_default();
        assert!(told.is_empty() && words.is_empty(), "{how}: {words}\n{told}");
    }
}

#[test]
fn where_the_index_of_the_trees_came_from_tells_no_runs_apart() {
    if !installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\begin{document}\nA\n\\end{document}\n";
    let [a, mut b] = [(); 2].map(|()| Machine::analyze(text, None, &crate::support::config()));
    b.distribution.index_cached = !a.distribution.index_cached;
    assert_eq!(b.apart(&a).err(), None);
    b.distribution.indexed += 1;
    assert_eq!(b.apart(&a).err().as_deref(), Some("distribution"));
}

#[test]
fn a_paper_says_the_same_where_its_run_builds_the_kernel() {
    built_and_served_agree("paper", "samples/paper.tex");
}

#[test]
fn a_tagged_document_says_the_same_where_its_run_builds_the_kernel() {
    built_and_served_agree("tagging", "doc/site/examples/tagging.tex");
}

#[test]
fn a_package_xetex_reads_otherwise_is_read_so_behind_its_served_part() {
    if !installed() || !crate::support::tool_runs("xelatex", &["--version"], &crate::support::tmp_root()) {
        return;
    }
    // Longer than a segment, so that a part is served.
    let long = "\\count255=0 \\loop\\ifnum\\count255<4000 \\advance\\count255 1 \\repeat\n";
    let ask = "\\ifdefined\\late\\def\\seen{}\\fi\n";
    let first = |c: u32| format!("\\def\\first#1#2\\end{{\\ifnum`#1={c} \\def\\Hit{{}}\\fi}}\n");
    let (byte, both) = (first(195), first(233));
    let rows = [
        (
            "the encoding of the file",
            format!("\\XeTeXinputencoding \"latin1\"\n{long}{ask}{byte}\\first \u{e9}\\end\n"),
            "\\def\\late{}",
            "",
        ),
        (
            "the encoding files open in",
            format!("{long}{byte}\\first \u{e9}\\end\n"),
            "\\XeTeXdefaultencoding \"latin1\"",
            "",
        ),
        ("normalized", format!("{long}{both}\\first e\u{301}x\\end\n"), "\\XeTeXinputnormalization=1", ""),
        ("a package normalizes", format!("{both}{long}\\XeTeXinputnormalization=1\n"), "", "\\first e\u{301}x\\end"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |(name, package, before, after)| {
            let dir = crate::support::tmp_root().join(format!("coldwarm-foreign-{}", name.replace(' ', "-")));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("own.sty"), format!("\\ProvidesPackage{{own}}\n{package}")).unwrap();
            let mut cfg = crate::support::config();
            cfg.engine = Some(satex::project::config::Engine::XeTeX);
            cfg.cache.document = false;
            let mut run = |cache: &str, before: &str| {
                let text = format!(
                    "\\documentclass{{article}}\n{before}\n\\usepackage{{own}}\n\\begin{{document}}\n{after}\n\\end{{document}}\n"
                );
                std::fs::write(dir.join("main.tex"), &text).unwrap();
                cfg.cache.dir = Some(dir.join(cache));
                crate::support::seed_kernel(&cfg);
                Machine::analyze(&text, Some(&dir.join("main.tex")), &cfg)
            };
            run("shared", "");
            let (served, alone) = (run("shared", before), run("alone", before));
            let _ = std::fs::remove_dir_all(&dir);
            let apart = difference(&said(&alone), &said(&served));
            let ruled_out = !crate::support::maybe_defined(&served, "Hit");
            (ruled_out || !apart.is_empty()).then(|| format!("ruled out {ruled_out}\n{apart}"))
        },
    );
}
