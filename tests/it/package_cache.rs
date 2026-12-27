//! A package read once is replayed from its cache on later runs, with the same report as a read.

use satex::analysis::facts::Code;
use std::path::{Path, PathBuf};

use crate::support::{defined, installed, undefined};
use satex::analysis::facts::LoadStatus;
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Cache, Config};

fn project(name: &str) -> PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-package-cache-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temporary directory");
    std::fs::write(dir.join("inner.sty"), "\\ProvidesPackage{inner}[2020/01/01 v1]\n\\def\\innermacro#1{[#1]}\n")
        .expect("inner.sty");
    std::fs::write(
        dir.join("outer.sty"),
        "\\ProvidesPackage{outer}[2020/01/01 v1]\n\\RequirePackage{inner}\n\
         \\def\\outermacro{\\innermacro{x}}\n\\newcount\\outercount \\outercount=7\n\
         \\AtBeginDocument{\\def\\fromhook{}}\n\\ifdefined\\userflag\\def\\flagged{}\\fi\n\\outerundefined\n",
    )
    .expect("outer.sty");
    std::fs::write(
        dir.join("withopts.sty"),
        "\\ProvidesPackage{withopts}\n\\def\\before{}\n\\DeclareOption{draft}{\\def\\isdraft{}}\n\\ProcessOptions\\relax\n\\def\\after{}\n",
    )
    .expect("withopts.sty");
    dir
}

fn run(dir: &Path, source: &str) -> Analysis {
    run_with(dir, source, true)
}

fn run_with(dir: &Path, source: &str, auto: bool) -> Analysis {
    let mut cfg = latex(dir);
    cfg.cache.index.auto = auto;
    analyze(dir, source, &cfg)
}

fn analyze(dir: &Path, source: &str, cfg: &Config) -> Analysis {
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).expect("doc.tex");
    Machine::analyze(source, Some(&path), cfg)
}

/// The installation's LaTeX with the kernel interpreted. Each test directory starts from one
/// shared kernel cache and keeps its own package caches.
fn latex(dir: &Path) -> Config {
    let cfg = Config {
        cache: Cache { dir: Some(dir.join("cache")), document: false, ..Default::default() },
        ..crate::support::config()
    };
    crate::support::seed_kernel(&cfg);
    cfg
}

const DOCUMENT: &str = "\\documentclass{article}\n\\usepackage{outer}\n\\begin{document}\\outermacro\\end{document}\n";

/// `DOCUMENT` with `lines` before `\usepackage{outer}`.
fn preamble(lines: &str) -> String {
    DOCUMENT.replacen("\\usepackage", &format!("{lines}\n\\usepackage"), 1)
}

/// `Some(true)` if the package came from its cache, `Some(false)` if it was read and stored.
fn served(analysis: &Analysis, package: &str) -> Option<bool> {
    analysis.package_caches.iter().rev().find(|(name, ..)| name == package).and_then(|(.., state)| {
        match state.as_str() {
            state if satex::analysis::machine::cache_served(state) => Some(true),
            state if state.ends_with("stored") => Some(false),
            _ => None,
        }
    })
}

/// Everything a query or lint reads, rendered so two runs compare.
fn facts(analysis: &Analysis) -> Vec<String> {
    let mut out = vec![format!("{:?}", definitions(analysis)), format!("{:?}", diagnostics(analysis))];
    out.push(format!("{:?}", loads(analysis)));
    out.extend(analysis.facts.occurrences.iter().map(|o| format!("{:?} {} {:?}", o.kind, o.key, o.span)));
    out.extend(
        analysis
            .facts
            .expansions
            .iter()
            .map(|e| format!("{} {:?} {} {}", analysis.interner.name(e.name), e.span, e.meaning.as_str(), e.count)),
    );
    out.push(format!("{} vertices, {} edges", analysis.graph.len(), analysis.graph.edge_count()));
    let text = &analysis.facts.text;
    out.push(format!("typeset {:?} pars {:?} open {:?}", text.chars, text.pars, text.open));
    out.push(serde_json::to_string(&satex::linter::lint(analysis)).unwrap_or_default());
    out
}

/// Every [`satex::analysis::facts::Facts`] field, by name, rendered with names for symbols.
fn every_fact(a: &Analysis) -> Vec<(&'static str, Vec<String>)> {
    let f = &a.facts;
    let n = |s: satex::engine::tex::Sym| a.interner.name(s).to_string();
    let o = |s: Option<satex::engine::tex::Sym>| s.map(n);
    let sorted = |mut v: Vec<String>| {
        v.sort();
        v
    };
    let t = &f.text;
    vec![
        (
            "defs",
            f.defs
                .iter()
                .map(|d| {
                    format!("{} {} {} {:?} {} {} {}", n(d.name), n(d.by), d.tag, d.span, d.global, d.certain, d.depth)
                })
                .collect(),
        ),
        ("written_files", f.written_files.iter().cloned().collect()),
        ("absent", f.absent.iter().cloned().collect()),
        ("shapes", sorted(f.shapes.iter().map(|(k, v)| format!("{} {v}", n(*k))).collect())),
        ("types", sorted(f.types.iter().map(|(k, v)| format!("{k:?} {v:?}")).collect())),
        ("length_fonts", sorted(f.length_fonts.iter().map(|(k, v)| format!("{k:?} {v:?}")).collect())),
        ("vars", f.vars.iter().map(|v| format!("{} {:?} {} {:?}", n(v.name), v.kind, n(v.by), v.span)).collect()),
        ("letters", f.letters.iter().map(|l| format!("{l:?}")).collect()),
        (
            "expansions",
            f.expansions
                .iter()
                .map(|e| format!("{} {:?} {} {} {:?}", n(e.name), e.span, e.meaning.as_str(), e.count, o(e.within)))
                .collect(),
        ),
        (
            "loads",
            f.loads.iter().map(|l| format!("{} {} {:?} {:?}", l.name, l.status.as_str(), l.path, l.span)).collect(),
        ),
        (
            "occurrences",
            f.occurrences
                .iter()
                .map(|x| format!("{:?} {} {:?} {:?} {}", x.kind, x.key, x.detail, x.span, x.certain))
                .collect(),
        ),
        ("literals", f.literals.iter().map(|l| format!("{l:?}")).collect()),
        (
            "diagnostics",
            f.diagnostics.iter().map(|d| format!("{} {:?} {} {}", d.code, d.span, d.message, d.count)).collect(),
        ),
        ("csnames", sorted(f.csnames.iter().map(|(k, v)| format!("{k:?} {v:?}")).collect())),
        ("slots", sorted(f.slots.iter().map(|(k, v)| format!("{k:?} {v}")).collect())),
        ("groups", f.groups.iter().map(|g| format!("{g:?}")).collect()),
        ("raised", f.raised.iter().map(|r| format!("{} {} {:?} {}", n(r.name), r.text, r.span, r.certain)).collect()),
        ("spaces", sorted(f.spaces.iter().map(|(k, v)| format!("{k:?} {v:?}")).collect())),
        ("kept_spaces", sorted(f.kept_spaces.iter().map(|(k, _)| format!("{k:?}")).collect())),
        (
            "conditionals",
            f.conditionals
                .iter()
                .map(|c| format!("{} {:?} {:?} {:?} {:?} {}", n(c.name), c.at, c.arms, c.fi, c.taken, c.undecided))
                .collect(),
        ),
        (
            "quantities",
            f.quantities
                .iter()
                .map(|q| format!("{} {} {:?} {:?} {}", q.number, q.unit, q.span, o(q.via), q.certain))
                .collect(),
        ),
        (
            "colors",
            f.colors
                .iter()
                .map(|c| format!("{} {:?} {:?} {:?} {}", c.name, c.span, o(c.via), o(c.package), c.certain))
                .collect(),
        ),
        (
            "color_uses",
            f.color_uses
                .iter()
                .map(|c| format!("{} {:?} {} {:?} {}", c.name, c.role, c.defined, c.span, c.certain))
                .collect(),
        ),
        (
            "color_stack",
            f.color_stack.iter().map(|c| format!("{:?} {:?} {:?} {}", c.stack, c.op, c.span, c.certain)).collect(),
        ),
        ("text", vec![format!("{:?} {:?} {:?} {:?} {:?} {:?}", t.chars, t.at, t.pars, t.open, t.kept, t.closed)]),
        ("lines", sorted(f.lines.iter().map(|(k, v)| format!("{k:?} {v:?}")).collect())),
    ]
}

/// Each field a read and a replayed run disagree on.
pub(crate) fn differing_facts(read: &Analysis, replayed: &Analysis) -> Vec<String> {
    every_fact(read)
        .into_iter()
        .zip(every_fact(replayed))
        .filter(|((_, x), (_, y))| x != y)
        .map(|((name, x), (_, y))| {
            let at = x.iter().zip(&y).take_while(|(p, q)| p == q).count();
            format!("{name}: {} / {}: {:?} / {:?}", x.len(), y.len(), x.get(at), y.get(at))
        })
        .collect()
}

fn definitions(analysis: &Analysis) -> Vec<(String, u32)> {
    analysis.facts.defs.iter().map(|d| (analysis.interner.name(d.name).to_string(), d.span.line)).collect()
}

fn diagnostics(analysis: &Analysis) -> Vec<(&'static str, String)> {
    analysis
        .facts
        .diagnostics
        .iter()
        .map(|d| (d.code.as_str(), format!("{}:{}", analysis.file_name(d.span.file), d.span.line)))
        .collect()
}

fn loads(analysis: &Analysis) -> Vec<(String, &'static str, Option<String>)> {
    analysis.facts.loads.iter().map(|l| (l.name.clone(), l.status.as_str(), l.path.clone())).collect()
}

/// Every dependency-graph edge, by the sites of its ends.
pub(crate) fn edges(a: &Analysis) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    for (i, v) in a.graph.vertices.iter().enumerate() {
        for (to, kind) in a.graph.outgoing(satex::engine::env::NodeId::at(i)) {
            let t = &a.graph.vertices[to.index()];
            out.insert(format!(
                "{} {}:{}:{} {:?} -> {} {}:{}:{} {:?} {:?}",
                a.interner.name(v.name),
                a.file_name(v.span.file),
                v.span.line,
                v.span.col,
                v.tag,
                a.interner.name(t.name),
                a.file_name(t.span.file),
                t.span.line,
                t.span.col,
                t.tag,
                kind.names()
            ));
        }
    }
    out
}

/// The first fact two runs disagree on, for a readable failure.
fn same_facts(a: &Analysis, b: &Analysis) {
    if std::env::var_os("SATEX_FACTS_CONTEXT").is_some() {
        let (x, y) = (edges(a), edges(b));
        for e in x.difference(&y).take(10) {
            eprintln!("cold only {e}");
        }
        for e in y.difference(&x).take(10) {
            eprintln!("warm only {e}");
        }
        let lints = |a: &Analysis| -> std::collections::BTreeSet<String> {
            satex::linter::lint(a)
                .iter()
                .map(|r| format!("{} {} {} {}", r["code"], r["file"], r["line"], r["message"]))
                .collect()
        };
        let (x, y) = (lints(a), lints(b));
        for e in x.difference(&y).take(10) {
            eprintln!("cold lint only {e}");
        }
        for e in y.difference(&x).take(10) {
            eprintln!("warm lint only {e}");
        }
    }
    let (a, b) = (facts(a), facts(b));
    if a.len() != b.len() {
        let at = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        panic!("facts differ from {at}: {:?} / {:?}", a.get(at), b.get(at));
    }
    for (k, (x, y)) in a.iter().zip(&b).enumerate() {
        if x != y {
            if std::env::var_os("SATEX_FACTS_CONTEXT").is_some() {
                for j in k.saturating_sub(4)..(k + 3).min(a.len()) {
                    eprintln!(
                        "{j} cold {} | warm {}",
                        a[j].chars().take(160).collect::<String>(),
                        b[j].chars().take(160).collect::<String>()
                    );
                }
            }
            let at = x.chars().zip(y.chars()).take_while(|(p, q)| p == q).count();
            let from = at.saturating_sub(200);
            panic!(
                "facts differ at {at}:\n  {}\n  {}",
                x.chars().skip(from).take(400).collect::<String>(),
                y.chars().skip(from).take(400).collect::<String>()
            );
        }
    }
}

/// A package in the user's own directory records what the user's files do (expl3 variables,
/// letters, argument types, groups). Its replay reports every such fact.
#[test]
fn an_own_package_replays_every_fact_reading_it_records() {
    if !installed() {
        return;
    }
    let dir = project("own-facts");
    std::fs::write(
        dir.join("facty.sty"),
        "\\ProvidesPackage{facty}[2020/01/01 v1]\n\\makeatletter\n\\newcount\\factycount \\factycount=3\n\
         \\newdimen\\factydim \\factydim=2em\n\\begingroup\n\\def\\factyx{}\n\\endgroup\n\
         \\expandafter\\def\\csname r@facty\\endcsname{}\n\\IfFileExists{facty-absent.tex}{}{}\n\
         \\ExplSyntaxOn\n\\tl_new:N \\g_facty_tl\n\\tl_gset:Nn \\g_facty_tl {a}\n\\ExplSyntaxOff\n\\makeatother\n",
    )
    .expect("facty.sty");
    let document = "\\documentclass{article}\n\\usepackage{facty}\n\\begin{document}x\\end{document}\n";
    let read = run(&dir, document);
    let replayed = run(&dir, document);
    assert_eq!(served(&read, "facty"), Some(false), "{:?}", read.package_caches);
    assert_eq!(served(&replayed, "facty"), Some(true), "{:?}", replayed.package_caches);
    assert!(read.facts.vars.iter().any(|v| read.interner.name(v.name).contains("g_facty_tl")));
    assert_eq!(differing_facts(&read, &replayed), Vec::<String>::new());
}

/// A package the document opened with `\\openin` before loading it is still a package. Older
/// kernels' `\\IfFileExists` open each file so, and the load kept that first read's kind (input),
/// so no segment was ever stored.
#[test]
fn a_package_opened_before_its_load_is_cached() {
    if !installed() {
        return;
    }
    let dir = project("opened-first");
    let document = preamble("\\newread\\probe \\openin\\probe=outer.sty \\closein\\probe");
    let read = run(&dir, &document);
    let replayed = run(&dir, &document);
    assert_eq!(served(&read, "outer"), Some(false), "{:?}", read.package_caches);
    assert_eq!(served(&replayed, "outer"), Some(true), "{:?}", replayed.package_caches);
}

/// A replayed load that sets nothing on the main vertical list keeps its tail: `\\lastkern`
/// reads the kern before it, served or read.
#[test]
fn a_replayed_load_that_appends_nothing_keeps_the_main_list_tail() {
    if !installed() {
        return;
    }
    let dir = project("main-tail");
    std::fs::write(dir.join("quiet.sty"), "\\ProvidesPackage{quiet}[2020/01/01 v1]\n\\def\\quietmacro{}\n")
        .expect("quiet.sty");
    let document = "\\documentclass{article}\n\\kern3pt\n\\usepackage{quiet}\n\\edef\\R{\\the\\lastkern}\n\\begin{document}x\\end{document}\n";
    let read = run(&dir, document);
    let replayed = run(&dir, document);
    assert_eq!(served(&replayed, "quiet"), Some(true), "{:?}", replayed.package_caches);
    for analysis in [&read, &replayed] {
        assert_eq!(crate::support::last_body(analysis, "R").replace(' ', ""), "3.0pt");
    }
}

/// A register the package assigns, then assigns again past a line the preamble decides. A run
/// that serves the front and records the rest keys it as it stands, so the next run serves all.
#[test]
fn a_register_assigned_in_the_served_front_keys_the_recorded_rest_as_it_stands() {
    if !installed() {
        return;
    }
    let dir = project("served-front");
    std::fs::write(
        dir.join("fronty.sty"),
        "\\ProvidesPackage{fronty}[2020/01/01 v1]\n\\newdimen\\frontydim\n\\frontydim=3pt\n\\relax\n\
         \\ifdefined\\userflag\\def\\frontyflagged{}\\fi\n\\frontydim=5pt\n\\relax\n",
    )
    .expect("fronty.sty");
    let plain = "\\documentclass{article}\n\\usepackage{fronty}\n\\begin{document}x\\end{document}\n";
    let flagged = plain.replacen("\\usepackage", "\\def\\userflag{}\n\\usepackage", 1);
    run(&dir, plain);
    let resumed = run(&dir, &flagged);
    assert_eq!(served(&resumed, "fronty"), Some(false), "{:?}", resumed.package_caches);
    let replayed = run(&dir, &flagged);
    let state = replayed.package_caches.iter().rfind(|(name, ..)| name == "fronty").map(|(.., s)| s.as_str());
    assert_eq!(state, Some("cached"), "{:?}", replayed.package_caches);
    assert_eq!(differing_facts(&run_cold(&dir, &flagged), &replayed), Vec::<String>::new());
}

/// A replay may serve the segment over a nested load, then go on in a chain that resumed after
/// a live read of that load. The chain's reads are keyed on the state at the resume line, not on
/// the served segment's writes. Bug pinned: a run that recorded past such a jump took the served
/// segment's writes as its own (no read of `\\qval`) and hung the rest under the resumed chain.
/// A later run that read the nested load with another result replayed a stale `\\pout`. Seen as
/// KOMA's scrkbase (line 671 over scrlogo) poisoned in the fast tier.
#[test]
fn a_chain_recorded_past_a_jump_to_a_resumed_chain_keys_what_the_jump_left_behind() {
    if !installed() {
        return;
    }
    let dir = project("resume-jump");
    std::fs::write(dir.join("jumpq.sty"), "\\ProvidesPackage{jumpq}\n\\edef\\qval{\\ifdefined\\qalt B\\else A\\fi}\n")
        .expect("jumpq.sty");
    std::fs::write(
        dir.join("jumpp.sty"),
        "\\ProvidesPackage{jumpp}\n\\RequirePackage{jumpq}\n\\def\\pone{1}\n\\relax\n\
         \\ifdefined\\userflag\\def\\pflag{}\\fi\n\\edef\\pout{\\qval}\n\\relax\n",
    )
    .expect("jumpp.sty");
    let plain = "\\documentclass{article}\n\\usepackage{jumpp}\n\\begin{document}x\\end{document}\n";
    let flagged = plain.replacen("\\usepackage", "\\def\\userflag{}\n\\usepackage", 1);
    let other = flagged.replacen("\\usepackage", "\\def\\qalt{}\n\\usepackage", 1);
    // Run 1 reads jumpq live: jumpp resumes after it, and a rehearsal stores the segment over it.
    run(&dir, plain);
    // Run 2 serves that segment, jumps to the resumed chain and records past the flag.
    run(&dir, &flagged);
    let replayed = run(&dir, &other);
    assert_eq!(crate::support::body(&replayed, "pout"), "B", "{:?}", replayed.package_caches);
    assert_eq!(differing_facts(&run_cold(&dir, &other), &replayed), Vec::<String>::new());
}

/// tagpdf replays whole. Its namespaces get random ids (`\\int_rand:n`) forked, and their paths
/// leave fewer finished input levels below the file than it opened on. Run 2 still reads the
/// request lines of tagpdf's nested loads (their caches only exist from run 1 on) and stores them
/// with the loads they serve, so run 3 serves nearly all of it (TeX Live 2019's tagpdf requests
/// more packages than a newer one).
#[test]
fn tagpdf_replays_whole_and_reports_the_same() {
    if !installed() {
        return;
    }
    let dir = project("tagpdf");
    // tagpdf needs the PDF management `\\DocumentMetadata` loads: without it pdflatex reports undefined l3pdf names
    let document =
        "\\DocumentMetadata{}\n\\documentclass{article}\n\\usepackage{tagpdf}\n\\begin{document}\nx\n\\end{document}\n";
    let first = run(&dir, document);
    let second = run(&dir, document);
    assert_eq!(served(&second, "tagpdf"), Some(true), "{:?}", second.package_caches);
    let third = run(&dir, document);
    assert_eq!(served(&third, "tagpdf"), Some(true), "{:?}", third.package_caches);
    assert!(third.served_steps * 10 > third.load_steps * 9, "{} of {}", third.served_steps, third.load_steps);
    assert_eq!(first.steps, third.steps);
    same_facts(&first, &third);
}

/// TeX counts errors (tex.web § 82) and gives up at the hundredth, so a replayed load leaves the count a read leaves.
/// Bug: a replay left the count where it was, so the warm run never reached a hundred. TeX Live 2022's tagpdf without
/// `\\DocumentMetadata` gave 51 errors in pdflatex, and its warm run loaded two packages the cold run never reached.
#[test]
fn a_replayed_load_counts_its_errors_toward_the_hundred() {
    if !installed() {
        return;
    }
    let dir = project("error-count");
    let errors: String = (0..60).map(|_| "\\count255=\\relax\n").collect();
    std::fs::write(dir.join("erra.sty"), format!("\\ProvidesPackage{{erra}}\n{errors}")).expect("the package");
    let document = format!(
        "\\documentclass{{article}}\n\\usepackage{{erra}}\n{errors}\\begin{{document}}\nx\n\\end{{document}}\n"
    );
    let cold = run(&dir, &document);
    let warm = run(&dir, &document);
    assert_eq!(served(&warm, "erra"), Some(true), "{:?}", warm.package_caches);
    let stops = |a: &Analysis| a.facts.diagnostics.iter().filter(|d| d.code == Code::TooManyErrors).count();
    assert_eq!(stops(&cold), 1, "a hundred errors in the cold run");
    assert_eq!(stops(&warm), stops(&cold), "the warm run counts the replayed errors");
}

/// Runs 2 and 3 of `document` on one cache rebuild nothing: every key a
/// cache entry has is what the next run sees again. The project and run 3.
fn rebuilds_nothing_warm(name: &str, document: &str) -> Option<(PathBuf, Analysis)> {
    if !installed() {
        return None;
    }
    let dir = project(name);
    run(&dir, document);
    // TeX writes `language.dat` into the user's TEXMFVAR, so a rebuild is right once it changed.
    // On an image without a format, another test's TeX run regenerates it (its date line), and a
    // satex that read the old one may write its cache after this one.
    let var = std::process::Command::new("kpsewhich").arg("-var-value=TEXMFVAR").output();
    let var = var.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let generated = |line: &str| {
        let file = line.split_once("content changed: ").map(|(_, f)| f.trim_end_matches(')'));
        !var.is_empty() && file.is_some_and(|f| Path::new(f).starts_with(&var))
    };
    let mut last = None;
    for warm in [2, 3] {
        let analysis = run(&dir, document);
        let report = analysis.cache_report();
        let rebuilt: Vec<_> = report.iter().filter(|l| l.contains("rebuilt") && !generated(l)).collect();
        assert!(rebuilt.is_empty(), "run {warm}: {rebuilt:?}");
        last = Some(analysis);
    }
    Some((dir, last?))
}

#[test]
fn document_metadata_rebuilds_nothing_warm() {
    rebuilds_nothing_warm(
        "warm-metadata",
        "\\DocumentMetadata{pdfversion=2.0}\\documentclass{article}\\begin{document}x\\end{document}\n",
    );
}

/// beamer's `\\mode<presentation>` reads its theme files ahead, and they are stored all the same.
#[test]
fn beamer_rebuilds_nothing_warm() {
    rebuilds_nothing_warm("warm-beamer", BEAMER);
}

const BEAMER: &str = "\\documentclass{beamer}\\begin{document}\\begin{frame}x\\end{frame}\\end{document}\n";

/// The replay decides hyperref's `\ifnum\lastnodetype=1` in
/// `\Hy@SaveLastskip` as reading it does.
#[test]
fn beamer_replays_what_reading_it_reports() {
    if let Some((dir, replayed)) = rebuilds_nothing_warm("replay-beamer", BEAMER) {
        assert_eq!(differing_facts(&run_cold(&dir, BEAMER), &replayed), Vec::<String>::new());
    }
}

/// Lines a lookahead reads ahead, as beamer's `\\mode` does (the last one of a package it loads
/// too), start at rest once the tokens are given back. The package is stored and replays as a read.
#[test]
fn a_package_read_ahead_by_a_lookahead_is_stored_and_replays_the_same() {
    if !installed() {
        return;
    }
    let dir = project("lookahead");
    let mode = "\\def\\peekmode{\\@ifstar\\relax\\peekat}\\def\\peekat<#1>{\\@ifnextchar\\bgroup\\@firstofone\\relax}";
    let peeky = format!(
        "\\ProvidesPackage{{peeky}}\n{mode}\n\\peekmode<a>\n\n\\def\\peekx{{x}}\n\\RequirePackage{{peekin}}\n\n\
         \\def\\peeky{{\\peekx\\peekz}}\n\\peekmode\n<b>\n"
    );
    std::fs::write(dir.join("peeky.sty"), peeky).expect("peeky.sty");
    std::fs::write(dir.join("peekin.sty"), "\\ProvidesPackage{peekin}\n\\def\\peekz{z}\n\\peekmode\n<c>\n")
        .expect("peekin.sty");
    let document = "\\documentclass{article}\n\\usepackage{peeky}\n\\begin{document}\\peeky\\end{document}\n";
    let read = run(&dir, document);
    let replayed = run(&dir, document);
    let report = replayed.cache_report();
    assert!(!report.iter().any(|l| l.contains("peek") && l.contains("rebuilt")), "{report:?}");
    assert_eq!(served(&replayed, "peeky"), Some(true), "{:?}", replayed.package_caches);
    assert_eq!(differing_facts(&read, &replayed), Vec::<String>::new());
    same_facts(&read, &replayed);
}

/// A package's cache summarizes the package, not where it was loaded from. A document that loads
/// it from a file it `\\input`s is served the cache another document stored by loading it directly,
/// with the definitions a cold read gives. Pins three keys that held the loader's state whole: the
/// expansions open around the load (`\\input`'s tokens wait below the file), the enclosing calls,
/// and the recently expanded call sites. Each now counts only where the package looks at it. Also
/// pins the lines a package read: keyed by bare file numbers, they were served onto whatever file
/// the serving run numbered so (`pre.tex` took `plainy.sty`'s lines).
#[test]
fn a_package_loaded_from_an_input_file_is_served_the_direct_load_cache() {
    if !installed() {
        return;
    }
    let dir = project("input-served");
    std::fs::write(
        dir.join("plainy.sty"),
        "\\ProvidesPackage{plainy}[2020/01/01 v1]\n\\newcount\\plainycount \\plainycount=3\n\\def\\plainymacro#1{(#1)}\n",
    )
    .expect("plainy.sty");
    std::fs::write(dir.join("pre.tex"), "\\usepackage{plainy}\n").expect("pre.tex");
    let direct = "\\documentclass{article}\n\\usepackage{plainy}\n\\begin{document}\\plainymacro{x}\\end{document}\n";
    let via = "\\documentclass{article}\n\\input{pre}\n\\begin{document}\\plainymacro{x}\\end{document}\n";
    let stored = run(&dir, direct);
    assert_eq!(served(&stored, "plainy"), Some(false), "{:?}", stored.package_caches);
    let warm = run(&dir, via);
    assert_eq!(served(&warm, "plainy"), Some(true), "{:?}", warm.package_caches);
    let _ = std::fs::remove_dir_all(dir.join("cache"));
    let cold = run(&dir, via);
    assert_eq!(served(&cold, "plainy"), Some(false), "{:?}", cold.package_caches);
    assert_eq!(definitions(&warm), definitions(&cold));
    assert_eq!(differing_facts(&cold, &warm), Vec::<String>::new());
}

/// Bug: the stack's text was a key of each load that loads another, so every document but the first read those packages
/// again, on every run.
#[test]
fn a_document_of_another_name_is_served_what_the_first_one_stored() {
    if !installed() {
        return;
    }
    let dir = project("other-name");
    std::fs::write(
        dir.join("middle.sty"),
        "\\ProvidesPackage{middle}\n\\RequirePackage{outer}\n\\def\\middletwo{2}\n\\RequirePackage{second}\n\\def\\middlethree{3}\n",
    )
    .expect("middle.sty");
    // It asks for a package its sibling has loaded, as amsbsy does within amsmath.
    std::fs::write(dir.join("second.sty"), "\\ProvidesPackage{second}\n\\RequirePackage{inner}\n\\def\\secondone{2}\n")
        .expect("second.sty");
    std::fs::write(dir.join("pre.tex"), "\\usepackage{middle}\n").expect("pre.tex");
    let body = "\\begin{document}\\middletwo\\outermacro\\end{document}\n";
    let direct = format!("\\documentclass{{article}}\n\\usepackage{{middle}}\n{body}");
    let via = format!("\\documentclass{{article}}\n\\input{{pre}}\n{body}");
    let cfg = latex(&dir);
    let run = |name: &str, source: &str| {
        let path = dir.join(name);
        std::fs::write(&path, source).expect("a document");
        Machine::analyze(source, Some(&path), &cfg)
    };
    let stored = run("first.tex", &direct);
    assert_eq!(served(&stored, "middle"), Some(false), "{:?}", stored.package_caches);
    for (name, source) in [("another-one.tex", &direct), ("deeper.tex", &via)] {
        let warm = run(name, source);
        let again = warm.package_caches.iter().any(|(.., state)| !satex::analysis::machine::cache_served(state));
        assert!(!again, "{name}: {:?}", warm.package_caches);
        std::fs::rename(dir.join("cache"), dir.join("kept")).expect("the cache put aside");
        crate::support::seed_kernel(&cfg);
        let cold = run(name, source);
        assert_eq!(served(&cold, "middle"), Some(false), "{name}: {:?}", cold.package_caches);
        assert_eq!(definitions(&warm), definitions(&cold));
        assert_eq!(differing_facts(&cold, &warm), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(dir.join("cache"));
        std::fs::rename(dir.join("kept"), dir.join("cache")).expect("the cache back");
    }
}

/// Bug: a request line whose stored work did not fit was read live on every run and never stored again. A stored step
/// given up as unfit left its files registered, so the step stored next took them as known and a served run listed
/// fewer files.
#[test]
fn request_lines_are_stored_again_for_another_document() {
    if !installed() {
        return;
    }
    let dir = project("request-again");
    let cfg = latex(&dir);
    let run = |name: &str, packages: &str| {
        let source = format!("\\documentclass{{article}}\n{packages}\n\\begin{{document}}x\\end{{document}}\n");
        let path = dir.join(name);
        std::fs::write(&path, &source).expect("a document");
        Machine::analyze(&source, Some(&path), &cfg)
    };
    let files =
        |a: &Analysis| a.files.iter().map(|f| f.path.clone()).filter(|f| !f.ends_with(".tex")).collect::<Vec<_>>();
    run("first.tex", "\\usepackage{xcolor,amsmath}\n\\usepackage{hyperref}");
    run("other.tex", "\\usepackage{hyperref}");
    let warm = run("other.tex", "\\usepackage{hyperref}");
    let again = run("other.tex", "\\usepackage{hyperref}");
    std::fs::remove_dir_all(dir.join("cache")).expect("the cache");
    crate::support::seed_kernel(&cfg);
    let cold = run("other.tex", "\\usepackage{hyperref}");
    assert_eq!(files(&warm), files(&cold));
    assert_eq!(files(&again), files(&cold));
    assert_eq!(definitions(&again), definitions(&cold));
    assert_eq!(differing_facts(&cold, &again), Vec::<String>::new());
    assert!(again.served_steps * 3 > again.steps * 2, "{} of {}", again.served_steps, again.steps);
}

#[test]
fn tikz_rebuilds_nothing_warm() {
    rebuilds_nothing_warm(
        "warm-tikz",
        "\\documentclass{article}\\usepackage{tikz}\\begin{document}\\tikz\\draw(0,0)--(1,1);\\end{document}\n",
    );
}

#[test]
fn hyperref_rebuilds_nothing_warm() {
    rebuilds_nothing_warm(
        "warm-hyperref",
        "\\documentclass{article}\\usepackage{hyperref}\\begin{document}\\section{A}\\label{a}\\ref{a}\\end{document}\n",
    );
}

#[test]
fn biblatex_rebuilds_nothing_warm() {
    rebuilds_nothing_warm(
        "warm-biblatex",
        "\\documentclass{article}\\usepackage{biblatex}\\begin{document}\\cite{a}\\printbibliography\\end{document}\n",
    );
}

/// expl3's `\\seq_map_inline:Nn` gsets `\\__seq_map_<level>:w`, and its `\\csname` asks whether the
/// name exists only to make it `\\relax`. A package recorded where earlier maps left those functions
/// is served where none did, and the replay reports what reading it does.
#[test]
fn a_map_function_some_earlier_package_left_does_not_key_the_cache() {
    if !installed() {
        return;
    }
    let nested = |name: &str| {
        format!(
            "\\ProvidesExplPackage{{{name}}}{{2020/01/01}}{{1}}{{t}}\n\\seq_new:N \\g_{name}_seq\n\
             \\seq_gput_right:Nn \\g_{name}_seq {{a}}\n\
             \\seq_map_inline:Nn \\g_{name}_seq {{ \\seq_map_inline:Nn \\g_{name}_seq {{\n\
             \\seq_map_inline:Nn \\g_{name}_seq {{ \\cs_gset:cpn {{{name}_##1####1########1}} {{}} }} }} }}\n\
             \\cs_new:Npn \\{name}done {{}}\n"
        )
    };
    let dir = project("mapped");
    std::fs::write(dir.join("mapper.sty"), nested("mapper")).expect("mapper.sty");
    // What an earlier map leaves: the map functions of its levels.
    let made: String =
        (1..=3).map(|level| format!("\\expandafter\\gdef\\csname __seq_map_{level}:w\\endcsname#1{{}}\n")).collect();
    let both =
        format!("\\documentclass{{article}}\n{made}\\usepackage{{mapper}}\n\\begin{{document}}x\\end{{document}}\n");
    let alone = "\\documentclass{article}\n\\usepackage{mapper}\n\\begin{document}x\\end{document}\n";
    run(&dir, &both);
    let replayed = run(&dir, alone);
    assert_eq!(served(&replayed, "mapper"), Some(true), "{:?}", replayed.package_caches);
    assert!(defined(&replayed, "mapperdone"));
    for entry in std::fs::read_dir(dir.join("cache")).expect("cache directory").flatten() {
        if entry.file_name().to_string_lossy().starts_with("package-mapper-") {
            std::fs::remove_file(entry.path()).expect("mapper's cache");
        }
    }
    let read = run(&dir, alone);
    assert_eq!(served(&read, "mapper"), Some(false), "{:?}", read.package_caches);
    assert_eq!(differing_facts(&read, &replayed), Vec::<String>::new());
    same_facts(&read, &replayed);
}

#[test]
fn a_second_run_replays_the_package_and_reports_the_same() {
    let dir = project("replay");
    let first = run(&dir, DOCUMENT);
    let second = run(&dir, DOCUMENT);
    assert_eq!(
        served(&first, "outer"),
        Some(false),
        "the first run stores the cache: {:?} {:?}",
        loads(&first),
        diagnostics(&first)
    );
    assert_eq!(served(&second, "outer"), Some(true), "the second run reads it: {:?}", second.package_caches);
    assert_eq!(definitions(&first), definitions(&second));
    assert_eq!(diagnostics(&first), diagnostics(&second));
    // TeX's "Undefined control sequence" in the package is its expansion.
    let undefined = |a: &Analysis| {
        a.facts.expansions.iter().any(|e| {
            e.meaning == satex::analysis::facts::MeaningKind::Undefined
                && a.file_name(e.span.file).ends_with("outer.sty")
                && e.span.line == 7
        })
    };
    assert!(undefined(&second), "the package's own error is kept");
    assert_eq!(loads(&first), loads(&second));
    assert!(loads(&second).iter().any(|(name, ..)| name == "inner"), "a nested load is still reported");
    for name in ["outermacro", "innermacro"] {
        assert_eq!(defined(&first, name), defined(&second, name), "\\{name} after a replay");
        assert!(defined(&first, name), "\\{name} is defined");
    }
    assert_eq!(first.steps, second.steps);
    same_facts(&first, &second);
    let uncached = run_cold(&dir, DOCUMENT);
    assert_eq!(served(&uncached, "outer"), None, "a cold run neither reads nor stores it");
    same_facts(&uncached, &second);
}

#[test]
fn a_replayed_package_reports_the_tokens_and_time_it_stands_for() {
    let dir = project("timed");
    let timed = |dir: &Path| {
        let mut cfg = latex(dir);
        cfg.timings = true;
        cfg
    };
    let _first = analyze(&dir, DOCUMENT, &timed(&dir));
    let second = analyze(&dir, DOCUMENT, &timed(&dir));
    assert_eq!(served(&second, "outer"), Some(true), "the second run replays outer.sty from its cache");
    let root = satex::queries::query::summary(&second);
    let outer = root.children.iter().find(|n| n.name == "outer.sty").expect("outer.sty in the tree");
    assert!(outer.cached, "the replayed file is marked cached");
    assert!(outer.tokens > 0, "outer.sty reports the tokens its cache stands for, got {}", outer.tokens);
    // `inner.sty` has a cache entry of its own, replayed between outer's segments.
    assert_eq!(served(&second, "inner"), Some(true), "{:?}", second.package_caches);
    let text = satex::cli::render::timings(&second, satex::cli::render::Links(false));
    assert!(text.contains("inner"), "inner.sty is named:\n{text}");
}

#[test]
fn a_changed_package_file_is_read_again() {
    let dir = project("stamp");
    run(&dir, DOCUMENT);
    std::fs::write(dir.join("inner.sty"), "\\ProvidesPackage{inner}\n\\def\\innermacro#1{}\\def\\added{}\n")
        .expect("inner.sty");
    let again = run(&dir, DOCUMENT);
    // The nested load has its own entry: only it is read again.
    assert_eq!(served(&again, "inner"), Some(false));
    assert_eq!(served(&again, "outer"), Some(true), "{:?}", again.package_caches);
    assert!(
        again.package_caches.iter().any(|(name, _, state)| name == "inner"
            && state.contains("content changed")
            && state.contains("inner.sty")),
        "the stale cache says why: {:?}",
        again.package_caches
    );
    assert!(defined(&again, "added"));
}

/// A package loaded from a file `\\input`ed by a class, and one from a file the document
/// `\\input`s: each has its own entry. The class resumes after the input. A second run serves all
/// three, and an edit to the package reads only it again.
#[test]
fn a_package_loaded_from_an_input_file_is_cached() {
    if !installed() {
        return;
    }
    let dir = project("via-input");
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).expect(name);
    write(
        "viaclass.cls",
        "\\ProvidesClass{viaclass}\n\\LoadClass{article}\n\\input{viasetup.tex}\n\\def\\afterinput{}\n",
    );
    write("viasetup.tex", "\\RequirePackage{vialocal}\n\\def\\setupdone{}\n");
    write("vialocal.sty", "\\ProvidesPackage{vialocal}\n\\def\\localmacro{L}\n\\newcount\\localcount\n");
    write("viadoc.tex", "\\RequirePackage{viaother}\n");
    write("viaother.sty", "\\ProvidesPackage{viaother}\n\\def\\othermacro{O}\n");
    let document =
        "\\documentclass{viaclass}\n\\input{viadoc.tex}\n\\begin{document}\\localmacro\\othermacro\\end{document}\n";
    let read = run(&dir, document);
    let replayed = run(&dir, document);
    for name in ["vialocal", "viaother", "viaclass"] {
        assert_eq!(served(&read, name), Some(false), "{name}: {:?}", read.package_caches);
        assert_eq!(served(&replayed, name), Some(true), "{name}: {:?}", replayed.package_caches);
    }
    assert!(defined(&replayed, "afterinput") && defined(&replayed, "setupdone"));
    assert_eq!(differing_facts(&read, &replayed), Vec::<String>::new());
    same_facts(&read, &replayed);
    write("vialocal.sty", "\\ProvidesPackage{vialocal}\n\\def\\localmacro{M}\n\\def\\added{}\n");
    let edited = run(&dir, document);
    assert_eq!(served(&edited, "vialocal"), Some(false), "{:?}", edited.package_caches);
    assert_eq!(served(&edited, "viaother"), Some(true), "{:?}", edited.package_caches);
    assert!(defined(&edited, "added") && undefined(&edited, "localcount"));
    same_facts(&run_cold(&dir, document), &edited);
}

/// An edit that keeps size and modification time (a save within the same second, `cp -p`)
/// still makes the cache stale.
#[test]
fn a_same_size_edit_in_the_same_second_is_read_again() {
    let dir = project("same-size");
    let path = dir.join("inner.sty");
    let text = std::fs::read_to_string(&path).expect("inner.sty");
    let edited = text.replacen("innermacro", "innermacrx", 1);
    assert_eq!(edited.len(), text.len());
    run(&dir, DOCUMENT);
    // The old modification time restored, as a same-second save or `cp -p` leaves it.
    let modified = std::fs::metadata(&path).and_then(|m| m.modified()).expect("a modification time");
    std::fs::write(&path, &edited).expect("inner.sty");
    std::fs::File::options().write(true).open(&path).and_then(|f| f.set_modified(modified)).expect("set mtime");
    let again = run(&dir, DOCUMENT);
    assert_eq!(served(&again, "inner"), Some(false), "{:?}", again.package_caches);
    assert!(defined(&again, "innermacrx"));
}

/// A name the cached package defined, now gone from the edited file, is undefined where the
/// document uses it. The replay carries no stale definition.
#[test]
fn a_name_the_package_no_longer_defines_is_undefined() {
    let dir = project("gone");
    let path = dir.join("inner.sty");
    let text = std::fs::read_to_string(&path).expect("inner.sty");
    let source = "\\documentclass{article}\n\\usepackage{outer}\n\\begin{document}\\innermacro{x}\\end{document}\n";
    let undefined = |a: &Analysis| {
        let named = |r: &serde_json::Map<String, serde_json::Value>| {
            r["message"].as_str().is_some_and(|m| m.contains("`\\innermacro`"))
        };
        satex::linter::lint(a).iter().any(|r| r["code"] == "undefined-control-sequence" && named(r))
    };
    let warm = run(&dir, source);
    assert!(!undefined(&warm));
    let modified = std::fs::metadata(&path).and_then(|m| m.modified()).expect("a modification time");
    std::fs::write(&path, text.replacen("innermacro", "innermacrx", 1)).expect("inner.sty");
    std::fs::File::options().write(true).open(&path).and_then(|f| f.set_modified(modified)).expect("set mtime");
    let again = run(&dir, source);
    assert!(crate::support::undefined(&again, "innermacro"));
    assert!(undefined(&again), "{:?}", again.package_caches);
}

#[test]
fn the_same_package_after_a_different_preamble_is_served_and_reports_what_reading_it_does() {
    let dir = project("state");
    run(&dir, DOCUMENT);
    let other = preamble("\\def\\before{}\\def\\another{x}");
    let warm = run(&dir, &other);
    assert_eq!(served(&warm, "outer"), Some(true), "{:?}", warm.package_caches);
    let cold = run_cold(&dir, &other);
    assert_eq!(facts(&cold).len(), facts(&warm).len());
    same_facts(&cold, &warm);
}

/// A `\\read` stream the document left open is no state for a package that never touches a
/// stream. Its cache serves the run and reports as a read would. Before, the open stream keyed
/// every later package apart (datatool-base held three identical 20 MB variants).
#[test]
fn a_stream_the_package_never_reads_does_not_key_its_cache() {
    let dir = project("open-stream");
    run(&dir, DOCUMENT);
    let other = preamble("\\openin15=doc.tex");
    let warm = run(&dir, &other);
    assert_eq!(served(&warm, "outer"), Some(true), "{:?}", warm.package_caches);
    same_facts(&run_cold(&dir, &other), &warm);
}

/// Bug: a served package reported the line of the document that stored it.
#[test]
fn a_served_package_changes_letters_where_this_document_stands() {
    let dir = project("letters-stand");
    let package = "\\ProvidesPackage{passer}\n\\ExplSyntaxOn\n\\ExplSyntaxOff\n";
    std::fs::write(dir.join("passer.sty"), package).expect("passer.sty");
    let document = |before: &str| {
        format!("\\documentclass{{article}}\n{before}\\usepackage{{passer}}\n\\begin{{document}}x\\end{{document}}\n")
    };
    run(&dir, &document(""));
    let moved = document("\n\n");
    let (warm, cold) = (run(&dir, &moved), run_cold(&dir, &moved));
    assert_eq!(served(&warm, "passer"), Some(true), "{:?}", warm.package_caches);
    assert_eq!(warm.facts.letters, cold.facts.letters);
}

/// Bug: each of the five keyed every package after it, so `\makeindex` between two packages rebuilt 24 of 38 packages
/// of a thesis whose cache other documents had filled.
#[test]
fn the_state_a_package_passes_by_does_not_key_its_cache() {
    // package text, the lines before and after its load, whether the plain document's cache serves,
    // a macro and its body
    let open = "\\immediate\\openout3=aside";
    let read_back = "\\immediate\\closeout3 \\input{aside}";
    let held = "\\immediate\\openout3=aside \\write3{\\def\\string\\held{yes}}";
    let table: [(&str, &str, &str, &str, bool, &str, &str); 13] = [
        ("quiet-file", "\\def\\M{q}", open, "", true, "M", "q"),
        ("quiet-held", "\\def\\M{q}", "\\write3{held}", "", true, "M", "q"),
        ("quiet-conditional", "\\def\\M{q}", "\\iftrue", "\\fi", true, "M", "q"),
        // xcolor's color properties: the `\fi` is a token of an argument
        (
            "quiet-argument",
            "\\def\\drop#1\\stop{}\\drop a\\else b\\fi c\\stop\n\\def\\M{q}",
            "\\iftrue",
            "\\fi",
            true,
            "M",
            "q",
        ),
        ("quiet-tail", "\\def\\M{q}", "\\kern3pt", "\\edef\\N{\\the\\lastkern}", true, "N", "3.0pt"),
        ("assigns", "\\parindent=5pt", "\\parindent=2pt", "\\edef\\N{\\the\\parindent}", true, "N", "5.0pt"),
        (
            "asks",
            "\\def\\M{none}\n\\InputIfFileExists{aside}{}{}",
            "\\immediate\\openout3=aside \\immediate\\write3{\\def\\string\\M{own}}\\immediate\\closeout3",
            "",
            false,
            "M",
            "own",
        ),
        ("writes", "\\immediate\\write3{\\def\\string\\M{line}}", open, read_back, false, "M", "line"),
        ("ships", "\\shipout\\hbox{x}", held, read_back, false, "held", "yes"),
        ("level", "\\edef\\M{\\the\\currentiflevel}", "\\iftrue", "\\fi", false, "M", "*"),
        ("type", "\\edef\\M{\\the\\currentiftype}", "\\iftrue", "\\fi", false, "M", "13"),
        ("branch", "\\edef\\M{\\the\\currentifbranch}", "\\iftrue", "\\fi", false, "M", "-1"),
        ("last-item", "\\edef\\M{\\the\\lastkern}", "\\kern3pt", "", false, "M", "3.0pt"),
    ];
    for (name, text, before, after, serves, sym, body) in table {
        let dir = project(&format!("passed-{name}"));
        std::fs::write(dir.join("passer.sty"), format!("\\ProvidesPackage{{passer}}\n{text}\n")).expect("passer.sty");
        let document = |before: &str, after: &str| {
            format!(
                "\\documentclass{{article}}\n{before}\n\\usepackage{{passer}}\n{after}\n\\begin{{document}}x\\end{{document}}\n"
            )
        };
        assert_eq!(served(&run(&dir, &document("", "")), "passer"), Some(false), "{name}: the first run stores");
        let other = document(before, after);
        let (warm, cold) = (run(&dir, &other), run_cold(&dir, &other));
        // Read, the rest after a served start may have no text to stamp or no line at rest: nothing is stored then.
        assert_eq!(served(&warm, "passer") == Some(true), serves, "{name}: {:?}", warm.package_caches);
        same_facts(&cold, &warm);
        let found = crate::support::last_body(&warm, sym).replace(' ', "");
        assert_eq!(found, crate::support::last_body(&cold, sym).replace(' ', ""), "{name}");
        assert!(body == "*" || found == body, "{name}: \\{sym} is {found}");
        // Kept for both: neither document's state takes the other's place. A file the run wrote itself has no text a
        // cache could be stamped with, so what reads it is read every time.
        for source in [document("", "")].into_iter().chain((name != "asks").then_some(other)) {
            let again = run(&dir, &source);
            assert_eq!(served(&again, "passer"), Some(true), "{name}: kept for both: {:?}", again.package_caches);
        }
    }
}

/// Bug: the page left its marks at 0 where they had been unset, and the first `\newcount` of a document keyed every
/// package after it, so beamer built 105 of 108 packages that other documents had cached.
#[test]
fn a_page_gone_and_a_register_made_do_not_key_the_packages_after() {
    // package text, the other document's lines before the load, whether article's cache serves, and whether
    // `\M` says the same there
    let count = "\\newcount\\zz@own\n\\def\\M{q}";
    let goal = "\\def\\N{q}\n\n\\edef\\M{\\the\\pagegoal}";
    let table = [
        ("blank-line", "\\def\\M{q}\n\n\\def\\N{q}", "", true, true),
        ("goal", goal, "", true, true),
        ("register", count, "", true, true),
        ("rule", goal, "\\hrule", false, false),
        ("value", count, "\\def\\value#1{\\csname zz@#1\\endcsname}", false, true),
    ];
    for (name, text, before, serves, same) in table {
        let dir = project(&format!("page-gone-{name}"));
        std::fs::write(dir.join("passer.sty"), format!("\\ProvidesPackage{{passer}}\n{text}\n")).expect("passer.sty");
        let document = |class: &str, before: &str| {
            format!(
                "\\documentclass{{{class}}}\n{before}\n\\usepackage{{passer}}\n\\begin{{document}}x\\end{{document}}\n"
            )
        };
        let first = run(&dir, &document("article", ""));
        assert_eq!(served(&first, "passer"), Some(false), "{name}: the first run stores");
        let other = document("minimal", before);
        let (warm, cold) = (run(&dir, &other), run_cold(&dir, &other));
        assert_eq!(served(&warm, "passer") == Some(true), serves, "{name}: {:?}", warm.package_caches);
        same_facts(&cold, &warm);
        let [was, found, right] = [&first, &warm, &cold].map(|a| crate::support::last_body(a, "M"));
        assert_eq!(found, right, "{name}");
        assert_eq!(was == found, same, "{name}: {was} and {found}");
    }
}

#[test]
fn a_package_that_closes_a_conditional_around_it_is_not_served_past_that() {
    // An argument over joined text with no `.`: it ends in that text or at the `\fi`.
    let joined = "\\edef\\two{\\ifnum\\pdfuniformdeviate2=0 0\\else 00\\fi}";
    let argument = format!("{joined}\\def\\digit#1.#2\\stop{{}}\\expandafter\\digit\\two\\fi");
    for (name, closer) in [("fi", "\\fi"), ("else", "\\else"), ("argument", &argument)] {
        let dir = project(&format!("closes-{name}"));
        let package = format!("\\ProvidesPackage{{closer}}\n\\def\\A{{a}}\n{closer}\n\\def\\M{{q}}\n");
        std::fs::write(dir.join("closer.sty"), package).expect("closer.sty");
        let document = |open: &str| {
            format!(
                "\\documentclass{{article}}\n{open}\n\\usepackage{{closer}}\n\\begin{{document}}x\\end{{document}}\n"
            )
        };
        for source in [document(""), document("\\iftrue"), document("\\iftrue\\iftrue"), document("")] {
            same_facts(&run_cold(&dir, &source), &run(&dir, &source));
        }
    }
}

/// Bug: the access was part of every package's key, so two projects sharing a cache rebuilt all 17 packages of a tikz
/// document for it.
#[test]
fn the_shell_escape_keys_only_a_package_that_asks_for_it() {
    use satex::project::config::ShellEscape;
    let dir = project("shell-escape");
    std::fs::write(dir.join("asks.sty"), "\\ProvidesPackage{asks}\n\\ifnum\\pdfshellescape=1 \\def\\mayrun{}\\fi\n")
        .expect("asks.sty");
    let document = preamble("\\usepackage{asks}");
    let with = |access| analyze(&dir, &document, &Config { shell_escape: Some(access), ..latex(&dir) });
    assert!(undefined(&with(ShellEscape::None), "mayrun"));
    let granted = with(ShellEscape::Full);
    assert_eq!(served(&granted, "outer"), Some(true), "{:?}", granted.package_caches);
    assert_eq!(served(&granted, "asks"), Some(false), "{:?}", granted.package_caches);
    assert!(defined(&granted, "mayrun"), "the package sees the access in effect");
    let again = with(ShellEscape::None);
    assert_eq!(served(&again, "asks"), Some(true), "{:?}", again.package_caches);
    assert!(undefined(&again, "mayrun"));
}

/// Bug: only a finished build was left out, so a limit that fell inside a build cut it, nothing was stored, and every
/// later run repeated the same cut.
#[test]
fn the_time_limit_does_not_cut_a_cache_being_built() {
    let slow = "\\ProvidesPackage{slow}\n\\newcount\\slown\n\\loop\\advance\\slown 1 \\ifnum\\slown<4000000 \\repeat\n";
    // the build's time on this machine, under its load: the limit is put inside it
    let build = |name: &str, seconds: u64| {
        let dir = project(name);
        std::fs::write(dir.join("slow.sty"), slow).expect("slow.sty");
        let mut cfg = latex(&dir);
        cfg.limits.seconds = seconds;
        let started = std::time::Instant::now();
        let cold = analyze(&dir, &preamble("\\usepackage{slow}"), &cfg);
        (dir, cfg, cold, started.elapsed())
    };
    let alone = build("slow-alone", 0).3;
    // three quarters: the build is past it by a third, and may run half as long again before twice the limit
    let seconds = ((alone.as_secs_f64() * 0.75).round() as u64).max(1);
    let (dir, cfg, cold, took) = build("slow-build", seconds);
    assert!(took.as_secs() >= seconds, "the build outlasts the limit, or this tests nothing: {took:?}");
    assert!(!cold.stopped(), "{:?}", cold.limits);
    let warm = analyze(&dir, &preamble("\\usepackage{slow}"), &cfg);
    assert_eq!(served(&warm, "slow"), Some(true), "{:?}", warm.package_caches);
}

/// Bug: any use of any stream keyed the load on every stream's state.
#[test]
fn a_package_testing_its_own_stream_is_served_where_another_is_open() {
    let dir = project("own-stream");
    std::fs::write(
        dir.join("own.sty"),
        "\\ProvidesPackage{own}\n\\openin14=own.sty \\ifeof14 \\def\\ownmissing{}\\else\\closein14 \\def\\ownfound{}\\fi\n",
    )
    .expect("own.sty");
    let document = |pre: &str| {
        format!(
            "\\documentclass{{article}}\n{pre}\\usepackage{{own}}\n\\ifeof14 \\def\\shut{{}}\\fi\\ifeof15 \\def\\atend{{}}\\fi\n\\begin{{document}}\\end{{document}}\n"
        )
    };
    run(&dir, &document(""));
    let open = document("\\openin15=doc.tex\n");
    let warm = run(&dir, &open);
    assert_eq!(served(&warm, "own"), Some(true), "{:?}", warm.package_caches);
    assert!(defined(&warm, "ownfound") && defined(&warm, "shut") && undefined(&warm, "atend"));
    same_facts(&run_cold(&dir, &open), &warm);
    // Its own stream open before: the replay closes it, as the recording ended with it closed.
    let reopened = document("\\openin14=doc.tex\n");
    let again = run(&dir, &reopened);
    assert_eq!(served(&again, "own"), Some(true), "{:?}", again.package_caches);
    assert!(defined(&again, "shut"), "the replay left stream 14 open");
    same_facts(&run_cold(&dir, &reopened), &again);
}

/// The other side: a package that tests a stream, recorded with every stream closed, is never
/// replayed where one is open. It reads it again.
#[test]
fn a_package_that_tests_a_stream_is_keyed_by_it() {
    let dir = project("tested-stream");
    std::fs::write(
        dir.join("eof.sty"),
        "\\ProvidesPackage{eof}\n\\ifeof15 \\def\\atend{}\\else\\def\\notatend{}\\fi\n",
    )
    .expect("eof.sty");
    let document = |pre: &str| {
        format!("\\documentclass{{article}}\n{pre}\\usepackage{{eof}}\n\\begin{{document}}\\end{{document}}\n")
    };
    let cold = run(&dir, &document(""));
    assert!(defined(&cold, "atend"));
    let warm = run(&dir, &document("\\openin15=doc.tex\n"));
    assert_eq!(served(&warm, "eof"), Some(false), "{:?}", warm.package_caches);
    assert!(defined(&warm, "notatend") && undefined(&warm, "atend"));
    // Both states now have a variant, each replays its own.
    let again = run(&dir, &document(""));
    assert_eq!(served(&again, "eof"), Some(true), "{:?}", again.package_caches);
    assert!(defined(&again, "atend") && undefined(&again, "notatend"));
}

#[test]
fn a_replay_keeps_the_primitive_copies_made_before_the_load() {
    // Recorded where `\mydraft` is no copy of `\pdfdraftmode`: replayed
    // where it is one, the copy stays and the test on it stays decided.
    let dir = project("aliases");
    std::fs::write(dir.join("few.sty"), "\\ProvidesPackage{few}\n\\def\\fewmacro{x}\n").expect("few.sty");
    let document = |preamble: &str, body: &str| {
        format!(
            "\\documentclass{{article}}\n{preamble}\\usepackage{{few}}\n\\begin{{document}}{body}\\end{{document}}\n"
        )
    };
    run(&dir, &document("", ""));
    let warm = run(&dir, &document("\\let\\mydraft\\pdfdraftmode\n", "\\ifnum\\mydraft=0 \\else\\notdefined\\fi"));
    assert_eq!(served(&warm, "few"), Some(true), "{:?}", warm.package_caches);
    // Lost, it forks: two paths join that "differed in \mydraft".
    let wrong: Vec<_> = warm.facts.diagnostics.iter().filter(|d| d.message.contains("draft")).collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn a_prior_definition_the_package_tests_makes_it_miss() {
    let dir = project("tested");
    run(&dir, DOCUMENT);
    let warm = run(&dir, &preamble("\\def\\userflag{}"));
    assert_eq!(served(&warm, "outer"), Some(false), "{:?}", warm.package_caches);
    assert!(defined(&warm, "flagged"));
}

#[test]
fn other_options_make_it_miss() {
    let dir = project("options");
    run(&dir, "\\documentclass{article}\n\\usepackage{withopts}\n\\begin{document}\\end{document}\n");
    let other = "\\documentclass{article}\n\\usepackage[draft]{withopts}\n\\begin{document}\\end{document}\n";
    let warm = run(&dir, other);
    assert_eq!(served(&warm, "withopts"), Some(false), "{:?}", warm.package_caches);
    assert!(defined(&warm, "isdraft"));
    let cold = run_cold(&dir, other);
    same_facts(&cold, &warm);
}

#[test]
fn a_file_that_now_shadows_a_lookup_makes_the_cache_stale() {
    let dir = project("shadow");
    let other = dir.join("other");
    std::fs::create_dir_all(&other).expect("other");
    std::fs::rename(dir.join("inner.sty"), other.join("inner.sty")).expect("move");
    let mut cfg = latex(&dir);
    cfg.search_paths = vec![other.clone()];
    crate::support::seed_kernel_in(&cfg, &dir);
    let first = analyze(&dir, DOCUMENT, &cfg);
    assert_eq!(served(&first, "outer"), Some(false));
    std::fs::write(dir.join("inner.sty"), "\\def\\innermacro#1{}\\def\\shadowed{}\n").expect("inner.sty");
    let second = analyze(&dir, DOCUMENT, &cfg);
    assert_eq!(served(&second, "inner"), Some(false), "{:?}", second.package_caches);
    assert!(defined(&second, "shadowed"));
}

/// Two repositories can each ship an `outer.sty` with the same name. A cache shared between them
/// (the platform cache directory is one per machine) must not let one project's analysis stand
/// for the other's. The key includes the resolved path, not just the name.
#[test]
fn two_projects_sharing_a_cache_do_not_shadow_each_others_package() {
    let shared_cache = crate::support::tmp_root().join(format!("satex-package-cache-shared-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&shared_cache);
    std::fs::create_dir_all(&shared_cache).expect("shared cache dir");

    let a = project("shadow-a");
    let b = project("shadow-b");
    // Same package name, different content, in two unrelated directories.
    std::fs::write(
        a.join("outer.sty"),
        "\\ProvidesPackage{outer}[2020/01/01 v1]\n\\def\\outermacro{fromA}\n\\def\\onlyinA{}\n",
    )
    .expect("outer.sty in a");
    std::fs::write(
        b.join("outer.sty"),
        "\\ProvidesPackage{outer}[2020/01/01 v1]\n\\def\\outermacro{fromB}\n\\def\\onlyinB{}\n",
    )
    .expect("outer.sty in b");

    let cfg_for = |dir: &Path| -> Config {
        let mut cfg = latex(dir);
        cfg.cache.dir = Some(shared_cache.clone());
        cfg
    };

    let from_a = analyze(&a, DOCUMENT, &cfg_for(&a));
    assert!(defined(&from_a, "onlyinA"), "a's own package was read: {:?}", from_a.package_caches);
    assert!(undefined(&from_a, "onlyinB"), "a must not see b's package");

    let from_b = analyze(&b, DOCUMENT, &cfg_for(&b));
    assert!(defined(&from_b, "onlyinB"), "b must read its own outer.sty, not a's cache: {:?}", from_b.package_caches);
    assert!(undefined(&from_b, "onlyinA"), "b must not see a's package");
    assert_eq!(
        served(&from_b, "outer"),
        Some(false),
        "a's cache for the same name must not be served to b: {:?}",
        from_b.package_caches
    );

    // Running each project a second time replays its own cache, still
    // without crossing over.
    let a_again = analyze(&a, DOCUMENT, &cfg_for(&a));
    assert_eq!(served(&a_again, "outer"), Some(true), "{:?}", a_again.package_caches);
    assert!(defined(&a_again, "onlyinA"));
    assert!(undefined(&a_again, "onlyinB"));

    let b_again = analyze(&b, DOCUMENT, &cfg_for(&b));
    assert_eq!(served(&b_again, "outer"), Some(true), "{:?}", b_again.package_caches);
    assert!(defined(&b_again, "onlyinB"));
    assert!(undefined(&b_again, "onlyinA"));
}

#[test]
fn cache_build_builds_what_is_missing_and_refresh_rebuilds() {
    let dir = project("index");
    let mut cfg = latex(&dir);
    cfg.search_paths = vec![dir.clone()];
    cfg.cache.index.packages = vec!["outer".into()];
    cfg.cache.index.auto = false;
    let states = |refresh| -> Vec<String> {
        let mut lines = Vec::new();
        let prepared =
            satex::cli::cache::build::prepare(&cfg, refresh, &[], &[], None, &mut |line| lines.push(line.to_string()))
                .expect("prepared");
        assert!(lines[0].starts_with("plan:"), "the plan comes first: {lines:?}");
        assert!(lines.iter().any(|l| l.starts_with("[2/2] outer")), "then each item: {lines:?}");
        prepared
            .into_iter()
            .filter(|p| p.package != "kernel")
            .map(|p| {
                if p.outcome == "failed" {
                    format!("{} failed: {:?} {}", p.package, p.reason, p.state)
                } else {
                    format!("{} {}", p.package, p.outcome)
                }
            })
            .collect()
    };
    assert_eq!(states(false), ["outer built"]);
    assert_eq!(states(false), ["outer fresh"]);
    assert_eq!(states(true), ["outer built"]);
    let outer = std::fs::read_to_string(dir.join("outer.sty")).expect("outer.sty");
    std::fs::write(dir.join("outer.sty"), outer.replacen("outermacro", "outermacrx", 1)).expect("outer.sty");
    assert_eq!(states(false), ["outer rebuilt"], "a changed file is rejected and rebuilt");
}

fn run_latex(dir: &Path, source: &str, auto: bool) -> Analysis {
    let mut cfg = latex(dir);
    cfg.cache.index.auto = auto;
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).expect("doc.tex");
    Machine::analyze(source, Some(&path), &cfg)
}

fn register_of(analysis: &Analysis, name: &str) -> Option<u16> {
    let sym = analysis.interner.lookup(name)?;
    match analysis.env.meaning(sym) {
        satex::engine::tex::Meaning::Register(_, index) => Some(index),
        _ => None,
    }
}

#[test]
fn a_register_the_package_allocates_is_allocated_again_after_other_allocations() {
    if !installed() {
        return;
    }
    let dir = project("registers");
    // Cache the kernel first, as `satex cache build` does. A run that interprets latex.ltx
    // itself leaves a state no later run starts from.
    run_latex(&dir, "\\relax\n", true);
    let first =
        run_latex(&dir, "\\documentclass{article}\n\\usepackage{outer}\n\\begin{document}\\end{document}\n", true);
    let other = "\\documentclass{article}\n\\newcount\\mine\\newcount\\yours\n\\usepackage{outer}\n\\begin{document}\\end{document}\n";
    let warm = run_latex(&dir, other, true);
    assert_eq!(served(&warm, "outer"), Some(true), "{:?}", warm.package_caches);
    let (before, after) = (register_of(&first, "outercount"), register_of(&warm, "outercount"));
    assert_eq!(before.map(|n| n + 2), after, "the register is renumbered after the two the preamble took");
    // The kernel cache stays: a run that interprets latex.ltx reports the
    // kernel's own diagnostics too, which says nothing about packages.
    for entry in std::fs::read_dir(dir.join("cache")).expect("cache").flatten() {
        if entry.file_name().to_string_lossy().starts_with("package-") {
            std::fs::remove_file(entry.path()).expect("removed");
        }
    }
    let cold = run_latex(&dir, other, false);
    assert_eq!(register_of(&cold, "outercount"), after);
    same_facts(&cold, &warm);
}

/// A run that reads every package, from the kernel cache only.
fn run_cold(dir: &Path, source: &str) -> Analysis {
    let mut cfg = latex(dir);
    cfg.cache.index.auto = false;
    cfg.cache.index.refresh = true;
    analyze(dir, source, &cfg)
}

const BASE: &[&str] = &[
    "\\documentclass[11pt]{article}",
    "\\usepackage{amsmath}",
    "\\usepackage{graphicx}",
    "\\usepackage{xcolor}",
    "\\begin{document}x\\end{document}",
];

/// Warm the caches with `base`, then run `edited`. Check which packages are served whole and which
/// are read and stored again (a miss must show as stored, or a weaker check would pass). The run must
/// report exactly what a run that reads every package reports.
fn after_edit(name: &str, base: &[String], edited: &[String], hit: &[&str], miss: &[&str]) {
    if !installed() {
        return;
    }
    let dir = project(name);
    run_latex(&dir, "\\relax\n", true);
    run_latex(&dir, &base.join("\n"), true);
    let source = edited.join("\n");
    let warm = run_latex(&dir, &source, true);
    for package in hit {
        assert_eq!(served(&warm, package), Some(true), "{package} is served after {name}: {:?}", warm.package_caches);
    }
    for package in miss {
        assert_eq!(
            served(&warm, package),
            Some(false),
            "{package} is read again after {name}: {:?}",
            warm.package_caches
        );
    }
    let cold = run_cold(&dir, &source);
    same_facts(&cold, &warm);
}

fn lines(from: &[&str]) -> Vec<String> {
    from.iter().map(|l| l.to_string()).collect()
}

fn edit(from: &[&str], at: usize, remove: usize, insert: &[&str]) -> Vec<String> {
    let mut lines = lines(from);
    lines.splice(at..at + remove, insert.iter().map(|l| l.to_string()));
    lines
}

#[test]
fn an_unrelated_package_added_before_or_after_keeps_the_others_served() {
    let before = edit(BASE, 1, 0, &["\\usepackage{xspace}"]);
    after_edit("added-before", &lines(BASE), &before, &["article", "amsmath", "graphicx", "xcolor"], &[]);
    let after = edit(BASE, 4, 0, &["\\usepackage{xspace}"]);
    after_edit("added-after", &lines(BASE), &after, &["article", "amsmath", "graphicx", "xcolor"], &[]);
}

#[test]
fn an_unrelated_package_removed_or_moved_keeps_the_others_served() {
    let with = edit(BASE, 2, 0, &["\\usepackage{xspace}"]);
    after_edit("removed", &with, &lines(BASE), &["article", "amsmath", "graphicx", "xcolor"], &[]);
    let moved = edit(BASE, 1, 0, &["\\usepackage{xspace}"]);
    after_edit("moved", &with, &moved, &["article", "amsmath", "graphicx", "xcolor"], &[]);
}

/// The kernel's `\\ProcessOptions` looks for each declared option in the class options (`\\in@`
/// over `\\@classoptionslist`). A package that declares options is read again when the list changes.
/// One that declares none stays served.
#[test]
fn class_options_are_read_by_the_packages_that_declare_options() {
    let base = edit(BASE, 1, 0, &["\\usepackage{etoolbox}"]);
    let larger = edit(&base.iter().map(String::as_str).collect::<Vec<_>>(), 0, 1, &["\\documentclass[12pt]{article}"]);
    after_edit("class-options", &base, &larger, &["etoolbox"], &["article", "amsmath", "graphics", "xcolor"]);
}

#[test]
fn preamble_definitions_and_the_body_a_package_does_not_read_keep_it_served() {
    let all = ["article", "amsmath", "graphicx", "xcolor"];
    let defined = edit(BASE, 1, 0, &["\\newcommand\\foo{x}\\setlength\\parskip{1pt}\\def\\definecolor{}"]);
    after_edit("preamble", &lines(BASE), &defined, &all, &[]);
    let body = edit(BASE, 4, 1, &["\\begin{document}\\textcolor{red}{y}\\end{document}"]);
    after_edit("body", &lines(BASE), &body, &all, &[]);
}

#[test]
fn an_option_of_the_package_itself_reads_it_again() {
    let table = edit(BASE, 3, 1, &["\\usepackage[table]{xcolor}"]);
    after_edit("own-option", &lines(BASE), &table, &["article", "amsmath", "graphicx"], &["xcolor"]);
    let passed = edit(BASE, 3, 0, &["\\PassOptionsToPackage{table}{xcolor}"]);
    after_edit("passed-option", &lines(BASE), &passed, &["article", "amsmath", "graphicx"], &["xcolor"]);
}

#[test]
fn a_preamble_definition_of_a_name_the_package_reads_reads_it_again() {
    let defined = edit(BASE, 1, 0, &["\\makeatletter\\def\\Gin@driver{dvips.def}\\makeatother"]);
    after_edit("read-name", &lines(BASE), &defined, &["article", "amsmath", "graphicx", "xcolor"], &["graphics"]);
}

/// The characters of `name`'s replacement text.
fn text_of(analysis: &Analysis, name: &str) -> Option<String> {
    let sym = analysis.interner.lookup(name)?;
    let meaning = analysis.env.meaning(sym);
    let text = &meaning.as_macro()?.replacement_text;
    Some(
        text.iter()
            .filter_map(|t| match t.tok {
                satex::engine::tex::Tok::Chr(c, _) => Some(c),
                _ => None,
            })
            .collect(),
    )
}

/// The site's examples report the same, their packages read or replayed.
#[test]
fn the_examples_report_the_same_cold_and_warm() {
    if !installed() {
        return;
    }
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("doc/site/examples");
    for name in ["thesis", "spacing", "option-clash"] {
        let dir = project(&format!("example-{name}"));
        for entry in std::fs::read_dir(&examples).expect("examples").flatten() {
            std::fs::copy(entry.path(), dir.join(entry.file_name())).expect("example file");
        }
        let source = std::fs::read_to_string(dir.join(format!("{name}.tex"))).expect("example");
        let path = dir.join(format!("{name}.tex"));
        let cfg = latex(&dir);
        Machine::analyze(&source, Some(&path), &cfg);
        let warm = Machine::analyze(&source, Some(&path), &cfg);
        let mut read = cfg.clone();
        (read.cache.index.auto, read.cache.index.refresh) = (false, true);
        let cold = Machine::analyze(&source, Some(&path), &read);
        same_facts(&cold, &warm);
    }
}

/// A group that sets a name locally, then globally, then locally again leaves the global meaning
/// (tex.web § 283). The replay restores it too.
#[test]
fn a_global_definition_between_local_ones_in_a_group_is_replayed() {
    if !installed() {
        return;
    }
    let dir = project("group-global");
    std::fs::write(
        dir.join("grouped.sty"),
        "\\ProvidesPackage{grouped}\n\\begingroup\n\\let\\groupedname\\relax\n\\gdef\\groupedname{G}\n\
         \\def\\groupedname{L}\n\\endgroup\n",
    )
    .expect("grouped.sty");
    let doc = "\\documentclass{article}\n\\usepackage{grouped}\n\\begin{document}\\groupedname\\end{document}\n";
    let cold = run(&dir, doc);
    let warm = run(&dir, doc);
    assert_eq!(served(&warm, "grouped"), Some(true), "{:?}", warm.package_caches);
    assert_eq!(text_of(&warm, "groupedname").as_deref(), Some("G"));
    same_facts(&cold, &warm);
}

/// A package that appends to a list with `\\xdef\\list{\\list,…}` copies the old text through
/// unread. After a different list it is served, and the list is what reading makes of it.
#[test]
fn a_list_the_package_appends_to_unread_keeps_it_served() {
    if !installed() {
        return;
    }
    let dir = project("copy-through");
    std::fs::write(
        dir.join("appender.sty"),
        "\\ProvidesPackage{appender}\n\\xdef\\biglist{\\biglist,appender}\n\\def\\appended{}\n",
    )
    .expect("appender.sty");
    let doc = |list: &str| {
        format!(
            "\\documentclass{{article}}\n\\gdef\\biglist{{{list}}}\n\\usepackage{{appender}}\n\\begin{{document}}\\end{{document}}\n"
        )
    };
    run_latex(&dir, "\\relax\n", true);
    run_latex(&dir, &doc("a"), true);
    let source = doc("b,c");
    let warm = run_latex(&dir, &source, true);
    assert_eq!(served(&warm, "appender"), Some(true), "{:?}", warm.package_caches);
    assert_eq!(text_of(&warm, "biglist").as_deref(), Some("b,c,appender"));
    let cold = run_cold(&dir, &source);
    assert_eq!(text_of(&cold, "biglist"), text_of(&warm, "biglist"));
    same_facts(&cold, &warm);
}

/// A package that reads the list's old text before appending to it is read again after a different list.
#[test]
fn a_list_the_package_inspects_before_appending_makes_it_miss() {
    if !installed() {
        return;
    }
    let dir = project("copy-inspected");
    std::fs::write(
        dir.join("inspector.sty"),
        "\\ProvidesPackage{inspector}\n\\def\\reference{a}\n\\ifx\\biglist\\reference\\def\\wasa{}\\fi\n\
         \\xdef\\biglist{\\biglist,inspector}\n",
    )
    .expect("inspector.sty");
    let doc = |list: &str| {
        format!(
            "\\documentclass{{article}}\n\\gdef\\biglist{{{list}}}\n\\usepackage{{inspector}}\n\\begin{{document}}\\end{{document}}\n"
        )
    };
    run_latex(&dir, "\\relax\n", true);
    run_latex(&dir, &doc("a"), true);
    let source = doc("b");
    let warm = run_latex(&dir, &source, true);
    assert_eq!(served(&warm, "inspector"), Some(false), "{:?}", warm.package_caches);
    assert!(undefined(&warm, "wasa"));
    assert_eq!(text_of(&warm, "biglist").as_deref(), Some("b,inspector"));
    same_facts(&run_cold(&dir, &source), &warm);
}

/// A `\\input` name that exists on disk only under other case is a
/// `LoadStatus::CaseMismatch { on_disk }`. `unresolved-file` reports the exact name found on disk,
/// not just "not found". (`\\usepackage` checks existence with `\\IfFileExists`/`\\openin` first, as a
/// case-sensitive engine does, so it never reaches `\\input`. A bare `\\input` has no such gate.)
/// The file is a `.tex`: kpathsea adds only that to an `\\input`, so `mismatch` never asks for a `.sty` (pdflatex:
/// "I can't find file `mismatch'." beside a `mismatch.sty`).
#[test]
fn a_case_mismatched_load_reports_the_disk_name_in_the_lint() {
    if !installed() {
        return;
    }
    let dir = project("case-mismatch-lint");
    std::fs::write(dir.join("Mismatch.tex"), "\\def\\mismatchmacro{}\n").expect("Mismatch.tex");
    // `\\input{mismatch}` goes through the kernel's `\\@iinput`, which checks existence like
    // `\\usepackage` does. This host is case-sensitive, so the check fails and `\\input` is never
    // reached. `\\@@input` (kept aside by latex.ltx) is the unconditional form, so it exercises
    // the loader's own case-fold detection.
    let analysis =
        run(&dir, "\\documentclass{article}\n\\makeatletter\n\\begin{document}\\@@input mismatch \\end{document}\n");

    let load = analysis.facts.loads.iter().find(|l| l.name == "mismatch").expect("a load for `mismatch`");
    let LoadStatus::CaseMismatch { on_disk } = load.status else {
        panic!("expected a case-mismatch status, got {:?}", load.status);
    };
    assert_eq!(analysis.interner.name(on_disk), "Mismatch.tex");

    let findings = satex::linter::lint(&analysis);
    let finding = findings
        .iter()
        .find(|r| r.get("code").and_then(|c| c.as_str()) == Some("unresolved-file"))
        .expect("an unresolved-file finding");
    assert_eq!(
        finding.get("message").and_then(|m| m.as_str()),
        Some("exists as `Mismatch.tex` but was asked for as `mismatch`: works here, breaks on case-sensitive systems")
    );
    assert_eq!(
        finding.get("fix").and_then(|m| m.as_str()),
        Some("rename `Mismatch.tex` to match the requested name `mismatch`")
    );
}

/// The case-mismatch name lives beside the index-based `STATUSES` array, in `CachedLoad`
/// (`case_mismatch_on_disk`). It must survive a cache round trip: cache a package whose body
/// case-mismatches a load, replay it, and check the reported disk name.
#[test]
fn a_case_mismatch_survives_a_package_cache_round_trip() {
    if !installed() {
        return;
    }
    let dir = project("case-mismatch-cache");
    std::fs::write(dir.join("Mismatch.tex"), "\\def\\mismatchmacro{}\n").expect("Mismatch.tex");
    std::fs::write(
        dir.join("container.sty"),
        "\\ProvidesPackage{container}[2020/01/01 v1]\n\\@@input mismatch \n\\def\\containermacro{}\n",
    )
    .expect("container.sty");
    let source = "\\documentclass{article}\n\\usepackage{container}\n\\begin{document}\\end{document}\n";

    let cold = run(&dir, source);
    assert_eq!(served(&cold, "container"), Some(false), "{:?}", cold.package_caches);
    let warm = run(&dir, source);
    assert_eq!(served(&warm, "container"), Some(true), "{:?}", warm.package_caches);

    for (analysis, label) in [(&cold, "cold"), (&warm, "warm")] {
        let load = analysis
            .facts
            .loads
            .iter()
            .find(|l| l.name == "mismatch")
            .unwrap_or_else(|| panic!("{label}: no load for `mismatch`"));
        let LoadStatus::CaseMismatch { on_disk } = load.status else {
            panic!("{label}: expected a case-mismatch status, got {:?}", load.status);
        };
        assert_eq!(analysis.interner.name(on_disk), "Mismatch.tex", "{label} run");
    }
}

/// A cache is keyed by what changes the interpretation only. A run that reports, lints or traces
/// differently, has other resource limits, or names the engine it would pick anyway reads the same
/// cache. One stored by a run that kept call arguments (the language server does) serves a run that
/// keeps none; the other way the arguments would be missing
/// ([`a_package_stored_without_arguments_never_serves_a_run_that_keeps_them`]).
#[test]
fn settings_that_do_not_change_the_interpretation_share_a_cache() {
    let dir = project("key");
    let mut keeping = latex(&dir);
    (keeping.cache.index.auto, keeping.record_arguments) = (true, true);
    let first = analyze(&dir, DOCUMENT, &keeping);
    assert_eq!(served(&first, "outer"), Some(false), "{:?}", first.package_caches);
    let mut other = latex(&dir);
    other.verbose = 2;
    other.lint_off = vec!["unused-label".into()];
    other.profile = Some(satex::project::config::Profile::Document);
    other.engine = Some(first.plugins.engine);
    other.limits.memory = bytesize::ByteSize::gib(3);
    other.limits.degrade_at_percent = 90;
    let second = analyze(&dir, DOCUMENT, &other);
    assert_eq!(served(&second, "outer"), Some(true), "{:?}", second.package_caches);
}

#[test]
fn a_local_class_is_reused_by_a_second_run_and_the_report_says_so() {
    if !installed() {
        return;
    }
    let dir = project("class-reuse");
    std::fs::write(dir.join("part.tex"), "\\def\\frompart{x}\n").expect("part.tex");
    std::fs::write(
        dir.join("mine.cls"),
        "\\NeedsTeXFormat{LaTeX2e}\\ProvidesClass{mine}[2024/01/01]\n\\DeclareOption*{\\PassOptionsToClass{\\CurrentOption}{article}}\n\
         \\ProcessOptions\\relax\n\\LoadClass{article}\n\\RequirePackage{inner}\n\
         \\IfFileExists{missing.sty}{\\def\\there{}}{\\def\\gone{}}\n\\InputIfFileExists{part.tex}{}{}\n",
    )
    .expect("mine.cls");
    let source = "\\documentclass{mine}\n\\begin{document}\\frompart\\end{document}\n";
    let first = run(&dir, source);
    assert!(first.cache_report().iter().any(|l| l.contains("class mine: rebuilt")), "{:?}", first.cache_report());
    let second = run(&dir, source);
    let report = second.cache_report();
    assert!(report.iter().any(|l| l == "cache class mine: reused"), "{report:?}");
    assert_eq!(served(&second, "mine"), Some(true), "{report:?}");
    std::fs::write(dir.join("part.tex"), "\\def\\frompart{yy}\n").expect("part.tex");
    let third = run(&dir, source);
    assert!(
        third.cache_report().iter().any(|l| l.contains("class mine: rebuilt") && l.contains("content changed")),
        "{:?}",
        third.cache_report()
    );
}

/// A package that reads the clock is replayed from its cache with the cached date. The replay
/// records this in the one clock assumption, not in a diagnostic, so the cached run diagnoses as the cold one.
#[test]
fn a_cached_package_that_read_the_clock_diagnoses_as_the_cold_run() {
    if !installed() {
        return;
    }
    let dir = project("clock");
    std::fs::write(dir.join("dated.sty"), "\\ProvidesPackage{dated}\n\\edef\\stamp{\\the\\year}\n").expect("dated.sty");
    let source = "\\documentclass{article}\\usepackage{dated}\\begin{document}\\stamp\\end{document}\n";
    let codes = |a: &Analysis| {
        a.facts.diagnostics.iter().map(|d| format!("{}|{}|{}", d.code, d.span.line, d.message)).collect::<Vec<_>>()
    };
    let built = run(&dir, source);
    let read = run(&dir, source);
    assert!(read.cache_report().iter().any(|l| l.contains("segments: 1 reused")), "{:?}", read.cache_report());
    assert_eq!(codes(&built), codes(&read));
}

fn files_of(cache: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(cache).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

fn aged(path: &Path, bytes: u64) {
    let file = std::fs::File::options().create(true).append(true).open(path).unwrap();
    file.set_len(bytes).unwrap();
    file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600)).unwrap();
}

/// A cache file of this build, as a template for stale neighbours.
fn own_package_cache(cache: &Path) -> String {
    files_of(cache)
        .into_iter()
        .find(|n| n.starts_with("package-outer-") && n.ends_with(".postcard"))
        .expect("outer cached")
}

#[test]
fn a_write_removes_what_another_build_or_encoding_left() {
    if !installed() {
        return;
    }
    let dir = project("evict-stale");
    run_latex(&dir, DOCUMENT, true);
    let cache = dir.join("cache");
    let own = own_package_cache(&cache);
    let (rest, hash) = own.rsplit_once('-').unwrap();
    let (family, key) = rest.rsplit_once('-').unwrap();
    let foreign = format!("{family}-deadbeefdeadbeef-{hash}");
    // A name from before keys replaced encoding versions.
    let old_encoding = format!("{family}-v16-s2{key}-{hash}");
    for name in [&foreign, &old_encoding] {
        aged(&cache.join(name), 10);
        aged(&cache.join(name.replace(".postcard", ".lock")), 0);
    }
    let orphan = "package-gone-d0123456789abcdef-0123456789abcdef.lock";
    aged(&cache.join(orphan), 0);
    // A change to a package makes the next run write a cache.
    std::fs::write(dir.join("inner.sty"), "\\ProvidesPackage{inner}\n\\def\\innermacro#1{}\n").unwrap();
    run_latex(&dir, DOCUMENT, true);
    let left = files_of(&cache);
    for gone in
        [&foreign, &old_encoding, &foreign.replace(".postcard", ".lock"), &old_encoding.replace(".postcard", ".lock")]
    {
        assert!(!left.contains(gone), "{gone} survived a write: {left:?}");
    }
    assert!(!left.iter().any(|n| n == orphan), "a lock nothing holds survived: {left:?}");
    assert!(left.contains(&own) || left.iter().any(|n| n.starts_with("package-outer-")), "{left:?}");
}

#[test]
fn the_cache_directory_stays_within_its_size_bound() {
    if !installed() {
        return;
    }
    let dir = project("evict-bound");
    let mut cfg = latex(&dir);
    run_latex(&dir, DOCUMENT, true);
    let cache = dir.join("cache");
    let own = own_package_cache(&cache);
    let (prefix, _) = own.rsplit_once('-').unwrap();
    // Older neighbours of this build, big enough to burst the bound.
    for (i, age) in [3000u64, 2000, 1000].iter().enumerate() {
        let name = format!("{prefix}-{i:016x}.postcard");
        let path = cache.join(&name);
        aged(&path, 1_000_000);
        let file = std::fs::File::options().append(true).open(&path).unwrap();
        file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(*age)).unwrap();
    }
    let size = |dir: &Path| -> u64 {
        std::fs::read_dir(dir).unwrap().flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
    };
    let kernel: u64 = files_of(&cache)
        .iter()
        .filter(|n| n.starts_with("format-"))
        .map(|n| std::fs::symlink_metadata(cache.join(n)).unwrap().len())
        .sum();
    // less than the neighbours' 3 MB, so some of them must go
    let bound = kernel + 1_700_000;
    cfg.limits.cache_size = bytesize::ByteSize::b(bound);
    std::fs::write(dir.join("inner.sty"), "\\ProvidesPackage{inner}\n\\def\\innermacro#1{}\n").unwrap();
    let path = dir.join("doc.tex");
    std::fs::write(&path, DOCUMENT).unwrap();
    Machine::analyze(DOCUMENT, Some(&path), &cfg);
    let left = files_of(&cache);
    let sizes: Vec<(String, u64)> =
        left.iter().map(|n| (n.clone(), std::fs::metadata(cache.join(n)).map_or(0, |m| m.len()))).collect();
    assert!(size(&cache) <= bound, "{} > {bound}: {sizes:?}", size(&cache));
    assert!(left.iter().any(|n| n.starts_with("format-")), "the kernel cache is never evicted: {left:?}");
    assert!(
        !left.iter().any(|n| n.contains("0000000000000000.postcard")),
        "the least recently used goes first: {left:?}"
    );
}

/// Bug: the cold run reads the nested loads live, so the parent's recording stops at each request line and goes on a
/// line later. The next run serves the nested load whole, finds no segment for its request line, and records one more.
/// Caches grew one nesting level a run (a thesis: 76, 22, 8, 3 caches stored in warm runs 1-4). Now a copy of the run
/// from the request records that segment once the nested loads are stored.
#[test]
fn a_second_run_of_nested_loads_stores_no_cache() {
    let dir = project("nested-requests");
    for (name, next) in [("lvla", Some("lvlb")), ("lvlb", Some("lvlc")), ("lvlc", None)] {
        let ask = next.map_or(String::new(), |n| format!("\\RequirePackage{{{n}}}\n"));
        let text = format!("\\ProvidesPackage{{{name}}}\n\\def\\{name}x{{1}}\n{ask}\\def\\{name}y{{2}}\n");
        std::fs::write(dir.join(format!("{name}.sty")), text).expect("package");
    }
    let source = "\\documentclass{article}\n\\usepackage{lvla}\n\\begin{document}x\\end{document}\n";
    let stored = |a: &Analysis| -> Vec<String> {
        a.package_caches.iter().filter(|(.., s)| s.ends_with("stored")).map(|(n, _, s)| format!("{n}: {s}")).collect()
    };
    let cold = run(&dir, source);
    assert!(!stored(&cold).is_empty(), "the cold run stores: {:?}", cold.package_caches);
    let warm = run(&dir, source);
    assert_eq!(stored(&warm), Vec::<String>::new(), "{:?}", warm.package_caches);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A class that assigns only the value of a register (a box, an uccode) is read again by the next
/// segment from the state replayed so far. The replay agrees with the live run, so runs after the
/// first reuse the cache whole and the caches stop growing. The first run also records the request
/// lines of the nested loads it reads (a copy of the run from each request serves them once stored).
#[test]
fn a_class_assigning_register_values_is_reused_whole() {
    let dir = project("register-values");
    let cfg = latex(&dir);
    let source = "\\documentclass{scrbook}\n\\begin{document}x\\end{document}\n";
    // What the package caches hold: a run that adds nothing leaves the next alike.
    let stored_bytes = |dir: &Path| -> u64 {
        std::fs::read_dir(dir.join("cache"))
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("package-"))
            .filter(|e| e.file_name().to_string_lossy().ends_with(".postcard"))
            .map(|e| e.metadata().unwrap().len())
            .sum()
    };
    let first = analyze(&dir, source, &cfg);
    assert_eq!(served(&first, "scrbook"), Some(false), "{:?}", first.package_caches);
    let stored = stored_bytes(&dir);
    for run in 2..=3 {
        let again = analyze(&dir, source, &cfg);
        let state = again.package_caches.iter().rev().find(|(n, ..)| n == "scrbook").map(|(.., s)| s.clone());
        assert_eq!(state.as_deref(), Some("cached"), "run {run}: {:?}", again.package_caches);
        assert_eq!(stored_bytes(&dir), stored, "run {run}: the caches still grow");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Caches carry paths relative to their tree and check file contents, not times. A copied tree
/// with new modification times reuses them, and an edit in the copy is still seen.
#[test]
fn caches_built_against_one_tree_are_reused_from_a_copy_and_an_edit_rebuilds_them() {
    let dir = crate::support::scratch_dir(
        crate::support::tmp_root().join(format!("satex-package-cache-tree-copy-{}", std::process::id())),
    );
    let (first, cache, doc) = (dir.join("a"), dir.join("cache"), dir.join("doc"));
    let tree_a = crate::support::mini_texmf(&first);
    std::fs::create_dir_all(&doc).expect("doc");
    let source = "\\usepackage{demo}\n\\demomacro\n";
    let run = |tree: &Path| {
        let path = doc.join("doc.tex");
        std::fs::write(&path, source).expect("doc.tex");
        Machine::analyze(source, Some(&path), &crate::support::mini_config(tree, &cache))
    };
    let built = run(&tree_a);
    assert_eq!(served(&built, "demo"), Some(false), "{:?}", built.package_caches);
    // Copied without `-p`, and the original gone: nothing can be read from it.
    std::thread::sleep(std::time::Duration::from_millis(20));
    let second = dir.join("b");
    let copied = std::process::Command::new("cp").arg("-r").arg(&first).arg(&second).status().expect("cp");
    assert!(copied.success());
    std::fs::remove_dir_all(&first).expect("the first tree removed");
    let tree_b = second.join("texmf-dist");
    let moved = run(&tree_b);
    let report = moved.cache_report();
    assert!(report.iter().any(|l| l.ends_with("kernel pdftex: reused")), "{report:?}");
    assert_eq!(served(&moved, "demo"), Some(true), "{:?}", moved.package_caches);
    assert!(defined(&moved, "demomacro") && defined(&moved, "kernelend"));
    // Provenance resolves to the copy.
    let site = crate::support::definition(&moved, "demomacro").expect("\\demomacro defined");
    assert!(
        moved.file_name(site.span.file).starts_with(&*tree_b.to_string_lossy()),
        "{}",
        moved.file_name(site.span.file)
    );
    let kernel = crate::support::definition(&moved, "kernelmacro").map(|d| moved.file_name(d.span.file).to_string());
    assert!(kernel.as_deref().is_none_or(|k| k.starts_with(&*tree_b.to_string_lossy())), "{kernel:?}");
    // An edit in the copy.
    let package = tree_b.join("tex/latex/demo/demo.sty");
    let text = std::fs::read_to_string(&package).expect("demo.sty");
    std::fs::write(&package, text.replace("\\def\\demoend{}", "\\def\\demoended{}")).expect("demo.sty");
    let edited = run(&tree_b);
    let report = edited.cache_report();
    assert!(
        report.iter().any(|l| l.contains("package demo: rebuilt (content changed: ") && l.contains("demo.sty")),
        "{report:?}"
    );
    assert!(defined(&edited, "demoended"));
    let kernel = tree_b.join("tex/latex/base/minipart.ltx");
    std::fs::write(&kernel, "\\def\\fromkernelpart#1{\\kernelmacro{#1#1}}\n").expect("minipart.ltx");
    let report = run(&tree_b).cache_report();
    assert!(
        report.iter().any(|l| l.contains("kernel pdftex: rebuilt (content changed: ") && l.contains("minipart.ltx")),
        "{report:?}"
    );
}

/// Trees A, a cache dir built against it, and a document, for the archive tests.
struct Portable {
    dir: PathBuf,
    tree: PathBuf,
    cache: PathBuf,
    archive: PathBuf,
}

impl Portable {
    fn new(name: &str) -> Portable {
        let dir = crate::support::scratch_dir(
            crate::support::tmp_root().join(format!("satex-package-cache-{name}-{}", std::process::id())),
        );
        let tree = crate::support::mini_texmf(&dir.join("a"));
        let cache = dir.join("cache");
        let archive = dir.join("caches.bin");
        std::fs::create_dir_all(dir.join("doc")).expect("doc");
        Portable { dir, tree, cache, archive }
    }

    fn run(&self, cfg: &Config) -> Analysis {
        let source = "\\usepackage{demo}\n\\demomacro\n";
        let path = self.dir.join("doc/doc.tex");
        std::fs::write(&path, source).expect("doc.tex");
        Machine::analyze(source, Some(&path), cfg)
    }

    fn built(&self) -> Config {
        let cfg = crate::support::mini_config(&self.tree, &self.cache);
        let first = self.run(&cfg);
        assert_eq!(served(&first, "demo"), Some(false), "{:?}", first.package_caches);
        cfg
    }

    fn export(&self, cfg: &Config) {
        let mut out = Vec::new();
        satex::cli::cache::export(cfg, &self.archive, (&[], &[]), false, &mut out).expect("export");
    }

    fn import(&self, cfg: &Config) -> String {
        let mut out = Vec::new();
        satex::cli::cache::import(cfg, &self.archive, false, &mut out).expect("import");
        String::from_utf8_lossy(&out).into_owned()
    }
}

fn all_reused(analysis: &Analysis) {
    let report = analysis.cache_report();
    assert!(report.iter().any(|l| l.ends_with("kernel pdftex: reused")), "{report:?}");
    assert_eq!(served(analysis, "demo"), Some(true), "{:?}", analysis.package_caches);
    assert!(report.iter().all(|l| !l.contains("rebuilt")), "{report:?}");
}

/// An exported archive, imported after the cache directory is gone, serves every cache.
#[test]
fn an_exported_cache_archive_is_reused_after_import() {
    let p = Portable::new("archive");
    let cfg = p.built();
    p.export(&cfg);
    std::fs::remove_dir_all(&p.cache).expect("cache wiped");
    let said = p.import(&cfg);
    assert!(said.contains("imported ") && !said.contains("skipped"), "{said}");
    all_reused(&p.run(&cfg));
}

/// A tree with one file changed rebuilds that cache after import.
#[test]
fn an_imported_cache_is_rebuilt_when_the_tree_differs() {
    let p = Portable::new("archive-edit");
    let cfg = p.built();
    p.export(&cfg);
    std::fs::remove_dir_all(&p.cache).expect("cache wiped");
    p.import(&cfg);
    let package = p.tree.join("tex/latex/demo/demo.sty");
    let text = std::fs::read_to_string(&package).expect("demo.sty");
    std::fs::write(&package, text.replace("\\def\\demoend{}", "\\def\\demoended{}")).expect("demo.sty");
    let report = p.run(&cfg).cache_report();
    assert!(report.iter().any(|l| l.contains("package demo: rebuilt (content changed: ")), "{report:?}");
}

/// An archive in another layout (older, or damaged) is skipped whole with a line saying so, never a
/// crash, and the kernel is built again.
#[test]
fn an_archive_in_another_layout_is_skipped() {
    let p = Portable::new("archive-version");
    let cfg = p.built();
    p.export(&cfg);
    // The key's length is the first byte after the magic string.
    let mut bytes = std::fs::read(&p.archive).expect("archive");
    let at = bytes.windows(19).position(|w| w == b"satex-cache-archive").expect("magic") + 19;
    bytes[at] = bytes[at].wrapping_add(1);
    std::fs::write(&p.archive, bytes).expect("archive");
    std::fs::remove_dir_all(&p.cache).expect("cache wiped");
    let said = p.import(&cfg);
    assert!(said.contains("skipped "), "{said}");
    assert!(said.contains("imported 0 cache files"), "{said}");
    let report = p.run(&cfg).cache_report();
    assert!(report.iter().any(|l| l.contains("kernel pdftex: rebuilt")), "{report:?}");
}

/// An archive of another satex build (another key, as after an interpreter change) is skipped
/// whole, never loaded, and the kernel is built again. Bug: the playground built its kernel for
/// minutes on a first visit.
#[test]
fn an_archive_of_another_key_is_skipped() {
    let p = Portable::new("archive-key");
    let cfg = p.built();
    p.export(&cfg);
    let mut bytes = std::fs::read(&p.archive).expect("archive");
    let key = satex::caches::format::cache_key().as_bytes();
    let at = bytes.windows(key.len()).position(|w| w == key).expect("key") + key.len() - 1;
    bytes[at] = if bytes[at] == b'0' { b'1' } else { b'0' };
    std::fs::write(&p.archive, bytes).expect("archive");
    std::fs::remove_dir_all(&p.cache).expect("cache wiped");
    let said = p.import(&cfg);
    assert!(said.contains("(key ") && said.contains("imported 0 cache files"), "{said}");
    let report = p.run(&cfg).cache_report();
    assert!(report.iter().any(|l| l.contains("kernel pdftex: rebuilt")), "{report:?}");
}

/// A bundle as the only root, with the imported caches: no installation needed.
#[test]
fn a_bundle_is_the_only_root_and_reuses_the_imported_caches() {
    let p = Portable::new("archive-bundle");
    let cfg = p.built();
    p.export(&cfg);
    let bundle = p.dir.join("bundle");
    let copied = std::process::Command::new("cp").arg("-r").arg(&p.tree).arg(&bundle).status().expect("cp");
    assert!(copied.success());
    std::fs::remove_dir_all(p.dir.join("a")).expect("the first tree removed");
    std::fs::remove_dir_all(&p.cache).expect("cache wiped");
    let mut cfg = crate::support::mini_config(&bundle, &p.cache);
    cfg.texmf.roots.clear();
    cfg.texmf.bundle = Some(bundle.clone());
    p.import(&cfg);
    let analysis = p.run(&cfg);
    all_reused(&analysis);
    assert_eq!(analysis.distribution.roots, vec![bundle]);
    assert!(defined(&analysis, "demomacro") && defined(&analysis, "kernelend"));
}

/// Caches built against several trees serve a bundle holding the same files. Roots and their tags
/// are no part of the input.
#[test]
fn caches_built_against_several_trees_serve_a_bundle_alone() {
    let p = Portable::new("archive-trees");
    let local = p.dir.join("texmf-local");
    std::fs::create_dir_all(&local).expect("an empty local tree");
    let mut cfg = crate::support::mini_config(&p.tree, &p.cache);
    cfg.texmf.roots = vec![local, p.tree.clone()];
    let first = p.run(&cfg);
    assert_eq!(served(&first, "demo"), Some(false), "{:?}", first.package_caches);
    p.export(&cfg);
    let bundle = p.dir.join("bundle");
    let copied = std::process::Command::new("cp").arg("-r").arg(&p.tree).arg(&bundle).status().expect("cp");
    assert!(copied.success());
    std::fs::remove_dir_all(&p.cache).expect("cache wiped");
    let mut cfg = crate::support::mini_config(&bundle, &p.cache);
    cfg.texmf.roots.clear();
    cfg.texmf.bundle = Some(bundle);
    p.import(&cfg);
    let analysis = p.run(&cfg);
    assert_eq!(served(&analysis, "demo"), Some(true), "{:?}", analysis.package_caches);
}

/// A kernel's cache family comes from its own release, not from its path.
#[test]
fn a_kernel_is_named_by_its_release_not_its_path() {
    let dir = crate::support::scratch_dir(
        crate::support::tmp_root().join(format!("satex-release-name-{}", std::process::id())),
    );
    let kernel = dir.join("latex.ltx");
    std::fs::write(&kernel, "\\edef\\fmtversion{2031-06-01}\n").expect("kernel");
    assert_eq!(satex::caches::format::release_name(&kernel), "2031");
    let bare = dir.join("other.ltx");
    std::fs::write(&bare, "\\relax\n").expect("kernel");
    assert_eq!(satex::caches::format::release_name(&bare), satex::caches::format::tree_name(&bare));
}

/// No state from an interrupted run: every package cache entry of `a`.
fn no_leftover_misses(a: &Analysis) {
    for (name, _, state) in &a.package_caches {
        assert!(!state.contains("root differs"), "{name}: {state}");
    }
}

#[test]
fn a_run_that_lowered_its_precision_stores_nothing_the_next_run_replays() {
    let dir = project("degraded");
    let mut cfg = latex(&dir);
    cfg.limits.degrade_at_percent = 0;
    let degraded = analyze(&dir, DOCUMENT, &cfg);
    assert_eq!(served(&degraded, "outer"), None, "{:?}", degraded.package_caches);
    let next = run(&dir, DOCUMENT);
    no_leftover_misses(&next);
    assert_eq!(served(&next, "outer"), Some(false), "{:?}", next.package_caches);
    assert_eq!(served(&run(&dir, DOCUMENT), "outer"), Some(true));
}

#[test]
fn a_cache_file_cut_short_by_a_killed_run_is_replaced() {
    let dir = project("killed");
    let first = run(&dir, DOCUMENT);
    let (_, cache, _) = first.package_caches.iter().find(|(name, ..)| name == "outer").expect("outer cached");
    let cache = PathBuf::from(cache);
    let bytes = std::fs::read(&cache).expect("cache file");
    std::fs::write(&cache, &bytes[..bytes.len() / 2]).expect("truncated");
    std::fs::write(cache.with_extension("1-0.tmp"), &bytes[..10]).expect("temporary");
    let next = run(&dir, DOCUMENT);
    no_leftover_misses(&next);
    assert_eq!(served(&next, "outer"), Some(false), "{:?}", next.package_caches);
    let third = run(&dir, DOCUMENT);
    assert_eq!(served(&third, "outer"), Some(true), "{:?}", third.package_caches);
    same_facts(&first, &third);
}

/// A replayed package is the work of its own lines, not of the line that loads it. The termination
/// guard (`limits.line_steps`) charges the replay to no line, so a cheap package never cuts the
/// `\\usepackage` line that replays it.
#[test]
fn a_replay_is_not_charged_to_the_line_that_loads_it() {
    let dir = project("guard");
    let line = "\\count@=0 \\loop\\advance\\count@ 1 \\ifnum\\count@<3000 \\repeat\n";
    std::fs::write(
        dir.join("busy.sty"),
        format!("\\ProvidesPackage{{busy}}\n{}\\def\\busydone{{}}\n", line.repeat(80)),
    )
    .expect("busy.sty");
    let source = "\\documentclass{article}\n\\usepackage{busy}\n\\begin{document}\\end{document}\n";
    let mut cfg = latex(&dir);
    cfg.cache.index.auto = true;
    cfg.limits.line_steps = 2_000_000;
    for (run, cached) in [("first", false), ("second", true)] {
        let a = analyze(&dir, source, &cfg);
        assert_eq!(served(&a, "busy"), Some(cached), "{run} run: {:?} {:?}", a.package_caches, diagnostics(&a));
        let cut: Vec<_> =
            diagnostics(&a).into_iter().filter(|(code, _)| code.contains("budget") || code.contains("limit")).collect();
        assert!(cut.is_empty(), "{run} run: {cut:?}");
        assert!(definitions(&a).iter().any(|(name, _)| name == "busydone"), "{run} run");
    }
}

/// A class that loads two packages, and a package of the same name loaded
/// by a document.
fn class_project(name: &str) -> PathBuf {
    let dir = project(name);
    std::fs::write(
        dir.join("mycls.cls"),
        "\\ProvidesClass{mycls}\n\\LoadClass{article}\n\\RequirePackage{pa}\n\\RequirePackage{pb}\n",
    )
    .expect("mycls.cls");
    std::fs::write(dir.join("pa.sty"), "\\ProvidesPackage{pa}\n\\def\\pamacro{a}\n").expect("pa.sty");
    std::fs::write(dir.join("pb.sty"), "\\ProvidesPackage{pb}\n\\def\\pbmacro{b}\n").expect("pb.sty");
    dir
}

const WITH_CLASS: &str = "\\documentclass{mycls}\n\\begin{document}\\pamacro\\pbmacro\\end{document}\n";

#[test]
fn each_package_a_class_loads_has_a_cache_entry_of_its_own() {
    if !installed() {
        return;
    }
    let dir = class_project("class-entries");
    run_latex(&dir, "\\relax\n", true);
    let first = run_latex(&dir, WITH_CLASS, true);
    for package in ["pa", "pb"] {
        assert_eq!(served(&first, package), Some(false), "{package}: {:?}", first.package_caches);
    }
    // Another class that loads one of them finds the entry the first class made.
    std::fs::write(dir.join("other.cls"), "\\ProvidesClass{other}\n\\LoadClass{article}\n\\RequirePackage{pb}\n")
        .unwrap();
    let source = "\\documentclass{other}\n\\begin{document}\\pbmacro\\end{document}\n";
    let other = run_latex(&dir, source, true);
    assert_eq!(served(&other, "pb"), Some(true), "{:?}", other.package_caches);
}

#[test]
fn a_changed_package_of_a_class_rebuilds_only_that_package() {
    if !installed() {
        return;
    }
    let dir = class_project("class-edit");
    run_latex(&dir, "\\relax\n", true);
    run_latex(&dir, WITH_CLASS, true);
    std::fs::write(dir.join("pa.sty"), "\\ProvidesPackage{pa}\n\\def\\pamacro{changed}\n").unwrap();
    let again = run_latex(&dir, WITH_CLASS, true);
    assert_eq!(served(&again, "pb"), Some(true), "{:?}", again.package_caches);
    assert_eq!(served(&again, "pa"), Some(false), "{:?}", again.package_caches);
    same_facts(&run_cold(&dir, WITH_CLASS), &again);
}

/// `--only` and `--without` keep the caches that hold, or do not hold, the named package.
#[test]
fn an_export_can_be_limited_to_a_package() {
    let p = Portable::new("archive-filter");
    let cfg = p.built();
    let count = |only: &[&str], without: &[&str]| {
        let (only, without): (Vec<String>, Vec<String>) =
            (only.iter().map(|s| s.to_string()).collect(), without.iter().map(|s| s.to_string()).collect());
        let mut out = Vec::new();
        satex::cli::cache::export(&cfg, &p.archive, (&only, &without), true, &mut out).expect("export");
        let said: serde_json::Value = serde_json::from_slice(&out).expect("json");
        (said["entries"].as_u64().unwrap(), said["holds"].as_object().unwrap().keys().cloned().collect::<Vec<_>>())
    };
    let (all, held) = count(&[], &[]);
    assert!(held.iter().any(|n| n.starts_with("package-demo-")), "{held:?}");
    let (only, held) = count(&["demo"], &[]);
    assert_eq!((only, held.len() as u64), (1, 1), "{held:?}");
    let (without, held) = count(&[], &["demo"]);
    assert_eq!(without + only, all);
    assert!(held.iter().all(|n| !n.starts_with("package-demo-")), "{held:?}");
}

/// `\\RequirePackage` on a package's last line looks past its end for `[` while the load still runs.
/// The package it names is read, both on a run that stores the cache and on one that replays it.
#[test]
fn a_package_loaded_on_the_last_line_is_read_cold_and_warm() {
    if !installed() {
        return;
    }
    let dir = class_project("last-line");
    run_latex(&dir, "\\relax\n", true);
    for run in ["cold", "warm"] {
        let analysis = run_latex(&dir, WITH_CLASS, true);
        let undefined: Vec<_> = satex::linter::lint(&analysis)
            .into_iter()
            .filter(|r| r["code"] == "undefined-control-sequence")
            .map(|r| r["message"].to_string())
            .collect();
        assert!(undefined.is_empty(), "{run}: {undefined:?}");
    }
}

/// A name partly built from unknown text may be any name of its shape. A package asking whether such
/// a name is defined must not be served the answer of a run without it.
#[test]
fn a_package_read_after_a_name_of_unknown_spelling_is_not_served_the_plain_answer() {
    if !installed() {
        return;
    }
    let package = "\\ProvidesPackage{wp}\n\\ifdefined\\wpx\\def\\wpseen{}\\fi\n\\relax\n";
    let (dir, fresh) = (project("wild"), project("wild-fresh"));
    for d in [&dir, &fresh] {
        std::fs::write(d.join("wp.sty"), package).expect("wp.sty");
    }
    let plain = "\\documentclass{article}\\usepackage{wp}\\begin{document}x\\end{document}\n";
    let wild = "\\documentclass{article}\\expandafter\\def\\csname wp\\romannumeral\\pdfuniformdeviate 30\\endcsname{}\n\
                \\usepackage{wp}\\begin{document}x\\end{document}\n";
    let _ = run(&dir, plain);
    let warm = run(&dir, wild);
    let cold = run(&fresh, wild);
    assert!(!defined(&cold, "wpseen") && !undefined(&cold, "wpseen"), "a fresh read leaves it open");
    assert!(!defined(&warm, "wpseen") && !undefined(&warm, "wpseen"), "{:?}", warm.package_caches);
}

/// A package loaded once the aux file is open (graphics loads epstopdf-base at `\\begin{document}`)
/// replays in a document of another name. Files written so far count by their name past `\\jobname`.
/// Keyed by `a.aux`, the playground rebuilt epstopdf-base for every example but the bundle's own.
#[test]
fn a_package_loaded_after_the_aux_opened_replays_under_another_job_name() {
    if !installed() {
        return;
    }
    let dir = project("job-name");
    std::fs::write(dir.join("late.sty"), "\\ProvidesPackage{late}[2020/01/01 v1]\n\\def\\latemacro{}\n")
        .expect("late.sty");
    let source =
        "\\documentclass{article}\n\\AtBeginDocument{\\RequirePackage{late}}\n\\begin{document}x\\end{document}\n";
    let cfg = latex(&dir);
    let named = |job: &str| {
        let path = dir.join(format!("{job}.tex"));
        std::fs::write(&path, source).expect("document");
        Machine::analyze(source, Some(&path), &cfg)
    };
    assert_eq!(served(&named("a"), "late"), Some(false));
    let other = named("b");
    assert_eq!(served(&other, "late"), Some(true), "{:?}", other.package_caches);
}

/// A load in a paragraph runs in that mode, so what a load in vertical mode stored does not stand
/// for it, nor the other way round. Real: a document with text before its `\\usepackage` lost its
/// pages to an entry another document had stored.
#[test]
fn a_package_loaded_in_a_paragraph_stays_out_of_the_cache() {
    if !installed() {
        return;
    }
    let dir = project("in-paragraph");
    assert_eq!(served(&run(&dir, &preamble("")), "outer"), Some(false));
    assert_eq!(served(&run(&dir, &preamble("text")), "outer"), None);
    assert_eq!(served(&run(&dir, &preamble("")), "outer"), Some(true));
}

/// A `.cfg` in the document's folder overrides the installed one, so a cached package must read it
/// rather than replay the installed file's effect. `color.cfg` is what `color.sty` loads with `\\InputIfFileExists`.
#[test]
fn a_cfg_the_document_s_folder_overrides_is_not_served_stale() {
    if !installed() {
        return;
    }
    let dir = project("local-cfg");
    let document = "\\documentclass{article}\n\\usepackage{color}\n\\begin{document}\nx\n\\end{document}\n";
    let first = run(&dir, document);
    assert!(!defined(&first, "localcfgmark"));
    std::fs::write(dir.join("color.cfg"), "\\def\\localcfgmark{}\n").expect("color.cfg");
    let second = run(&dir, document);
    assert!(defined(&second, "localcfgmark"), "{:?}", second.package_caches);
}

/// `\\begin{document}` loads `l3backend-pdftex.def` (latex.ltx `\\document`, `\\@expl@sys@load@backend@@`),
/// about a quarter of the line's steps on a minimal article. A second run should serve it from a
/// cache, as a package. RED: a `.def` is no package or class (`cacheable_at_push` takes only those).
/// The group `\\begin` opens first (latex.ltx `\\begin`: `\\begingroup`) no longer refuses it
/// (tests/known-red.txt).
#[test]
fn the_backend_loaded_by_begin_document_is_served_from_a_cache() {
    if !installed() {
        return;
    }
    let dir = project("backend");
    let document = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
    run(&dir, document);
    let second = run(&dir, document);
    let backend = second.package_caches.iter().find(|(name, ..)| name.contains("l3backend"));
    assert!(
        backend.is_some_and(|(.., state)| satex::analysis::machine::cache_served(state)),
        "{:?}",
        second.package_caches
    );
}

/// Pins xcolor, of which only the last line was read, reported as "49 % cached": the served steps stood on both sides.
#[test]
fn a_package_read_from_its_last_line_is_said_almost_whole() {
    if !installed() {
        return;
    }
    let dir = project("share");
    let document = "\\documentclass{article}\n\\usepackage{xcolor}\n\\begin{document}\nx\n\\end{document}\n";
    run(&dir, document);
    let second = run(&dir, document);
    let state = second.package_caches.iter().find(|(name, ..)| name == "xcolor").map(|(.., s)| s.as_str());
    let state = state.expect("xcolor");
    let share = state.split_once(" %").and_then(|(n, _)| n.parse::<u32>().ok());
    assert!(state == "cached" || share.is_some_and(|n| n >= 90), "{state}");
}

/// Pins a package read again after every edit of the file it measured, and one that must be read again once the digits
/// change.
#[test]
fn a_package_that_measures_a_file_is_served_until_the_size_gains_a_digit() {
    if !installed() {
        return;
    }
    let dir = project("measures");
    let sty = "\\ProvidesPackage{measures}\n\\edef\\measured{\\pdffilesize{data.txt}}\n";
    std::fs::write(dir.join("measures.sty"), sty).expect("measures.sty");
    let document = DOCUMENT.replacen("{outer}", "{measures,outer}", 1);
    let with = |data: &str| {
        std::fs::write(dir.join("data.txt"), data).expect("data.txt");
        let warm = run(&dir, &document);
        same_facts(&run_cold(&dir, &document), &warm);
        served(&warm, "measures")
    };
    assert_eq!(with("one\n"), Some(false));
    assert_eq!(with("others\n"), Some(true), "one digit as before");
    assert_eq!(with("a longer text\n"), Some(false), "two digits");
    assert_eq!(with(""), Some(false), "empty");
}

/// Pins the facts a recording left out: the literals and colors a served package drew, and the errors it raised, were
/// missing from the run.
#[test]
fn a_served_package_draws_and_raises_what_reading_it_does() {
    if !installed() {
        return;
    }
    let dir = project("draws");
    let sty = "\\ProvidesPackage{draws}\n\\pdfliteral{/Artifact BMC}\n\\pdfliteral{EMC}\n\
               \\chardef\\drawstack=\\pdfcolorstackinit page direct{0 g 0 G}\n\
               \\pdfcolorstack\\drawstack push{1 0 0 rg}\n\\pdfcolorstack\\drawstack pop\\relax\n\
               \\special{pdf:literal 1 1 m}\n\\errmessage{drawn}\n";
    std::fs::write(dir.join("draws.sty"), sty).expect("draws.sty");
    let document = DOCUMENT.replacen("{outer}", "{draws,outer}", 1);
    run(&dir, &document);
    let replayed = run(&dir, &document);
    assert_eq!(served(&replayed, "draws"), Some(true), "{:?}", replayed.package_caches);
    let read = run_cold(&dir, &document);
    assert_eq!(read.facts.literals.len(), 4);
    assert!(read.facts.raised.iter().any(|r| r.text.contains("drawn")));
    assert_eq!(differing_facts(&read, &replayed), Vec::<String>::new());
}

/// Pins that package served to a document without the first: the error was then missing.
#[test]
fn a_package_that_repeats_an_error_raises_it_where_it_is_the_first() {
    if !installed() {
        return;
    }
    let dir = project("repeats-error");
    for name in ["firsterr", "seconderr"] {
        let sty = format!("\\ProvidesPackage{{{name}}}\n\\errmessage{{the same}}\n");
        std::fs::write(dir.join(format!("{name}.sty")), sty).expect("the package");
    }
    let both = DOCUMENT.replacen("{outer}", "{firsterr,seconderr}", 1);
    run(&dir, &both);
    // recorded behind the first, it is stored all the same, not read again in every run
    let again = run(&dir, &both);
    assert_eq!(served(&again, "seconderr"), Some(true), "{:?}", again.package_caches);
    let document = DOCUMENT.replacen("{outer}", "{seconderr}", 1);
    let second = run(&dir, &document);
    assert!(second.facts.raised.iter().any(|r| r.text.contains("the same")), "{:?}", second.package_caches);
}

/// Pins a package that inputs one read again in every run: its stamp was taken for the size of a measured file.
#[test]
fn a_package_that_reads_an_empty_file_is_served() {
    if !installed() {
        return;
    }
    let dir = project("empty-file");
    let sty = "\\ProvidesPackage{reads}\n\\input{empty.cfg}\n\\def\\readsit{}\n";
    std::fs::write(dir.join("reads.sty"), sty).expect("reads.sty");
    std::fs::write(dir.join("empty.cfg"), "").expect("empty.cfg");
    let document = DOCUMENT.replacen("{outer}", "{reads,outer}", 1);
    run(&dir, &document);
    assert_eq!(served(&run(&dir, &document), "reads"), Some(true));
    std::fs::write(dir.join("empty.cfg"), "\\def\\filled{}\n").expect("empty.cfg");
    assert!(defined(&run(&dir, &document), "filled"));
}

/// Pins a cached package that went on as if `late.cfg` were missing once it was there: only the run's first look at a
/// name was kept as a dependency, and the document had looked.
#[test]
fn a_file_the_document_looked_for_first_still_keys_the_package_that_looks_again() {
    if !installed() {
        return;
    }
    let dir = project("asked-before");
    let asks =
        "\\ProvidesPackage{asks}\n\\openin9=late.cfg \\ifeof9 \\def\\late{no}\\else\\def\\late{yes}\\fi\\closein9\n";
    std::fs::write(dir.join("asks.sty"), asks).expect("asks.sty");
    let document =
        DOCUMENT.replacen("\\usepackage{outer}", "\\openin9=late.cfg \\closein9\n\\usepackage{outer,asks}", 1);
    for _ in 0..2 {
        assert_eq!(text_of(&run(&dir, &document), "late").as_deref(), Some("no"));
    }
    std::fs::write(dir.join("late.cfg"), "x\n").expect("late.cfg");
    assert_eq!(text_of(&run(&dir, &document), "late").as_deref(), Some("yes"));
}

/// A package loaded inside a group is cached by what it does, its local assignments local to that
/// group. After the group its `\\def` is gone and its `\\gdef` stays, fresh or cached alike.
/// Pinned: caching refused every load inside a group. A replay sets a local as a local (tex.web
/// § 279), and a checkpoint needs the group's `\\aftergroup` tokens and category codes as at the
/// load's start.
#[test]
fn a_package_loaded_in_a_group_is_cached_with_its_locals_local() {
    if !installed() {
        return;
    }
    let dir = project("in-group");
    std::fs::write(dir.join("grouped.sty"), "\\ProvidesPackage{grouped}\n\\def\\localone{1}\n\\gdef\\globalone{1}\n")
        .expect("grouped.sty");
    let document = "\\documentclass{article}\n\\begingroup\\usepackage{grouped}\\endgroup\n\\begin{document}\nx\n\\end{document}\n";
    let first = run(&dir, document);
    let second = run(&dir, document);
    for run in [&first, &second] {
        assert!(undefined(run, "localone") && defined(run, "globalone"));
    }
    assert_eq!(served(&first, "grouped"), Some(false), "{:?}", first.package_caches);
    assert_eq!(served(&second, "grouped"), Some(true), "{:?}", second.package_caches);
}

/// A kernel cut short by `limits.format_steps` is never cached. The run starts the document from the
/// same state with a cache directory or without one: the same call graph and facts. Pins the
/// kernel's graph built as vertices only whenever a cache directory was set, but dropped and its
/// calls replayed only when the kernel was stored. So a truncated kernel with a cache directory
/// lost every kernel call the uncached run kept.
#[test]
fn a_truncated_kernel_starts_the_document_alike_with_or_without_a_cache() {
    if !installed() {
        return;
    }
    let dir = project("truncated-kernel");
    let source = "\\def\\a{\\b}\\def\\b{x}\\a\n";
    // a directory of its own: a seeded full kernel would be read instead
    let mut cached = Config {
        cache: Cache { dir: Some(dir.join("fresh")), document: false, ..Default::default() },
        ..crate::support::config()
    };
    cached.limits.format_steps = cached.limits.format_steps.min(20_000);
    let mut bare = cached.clone();
    bare.cache.enabled = false;
    let (a, b) = (Machine::analyze(source, None, &cached), Machine::analyze(source, None, &bare));
    assert!(a.format.as_ref().is_some_and(|f| f.cache.is_some()), "the kernel run had a cache directory");
    // The format ends at the cut: the document is its one line, fewer steps than the cut
    // kernel took. Bug: the kernel's open files were read on as the document's text until
    // `limits.steps` (TeX Live 2022: more than 17 minutes).
    for x in [&a, &b] {
        let kernel = x.format.as_ref().map_or(0, |f| f.steps);
        assert!(x.steps <= 2 * kernel, "the document read on in the kernel: {} steps, the kernel {kernel}", x.steps);
    }
    let calls = |x: &Analysis| -> std::collections::BTreeSet<(String, String)> {
        let name = |s| x.interner.name(s).to_string();
        x.calls.edges().map(|(from, to)| (name(from), name(to))).collect()
    };
    let (ca, cb) = (calls(&a), calls(&b));
    assert!(!ca.is_empty(), "the kernel's macros call others");
    assert_eq!(ca, cb, "the call graphs differ");
    same_facts(&a, &b);
}

/// The state a run reports for a package's cache.
fn cache_state<'a>(analysis: &'a Analysis, package: &str) -> Option<&'a str> {
    analysis.package_caches.iter().rfind(|(name, ..)| name == package).map(|(.., state)| state.as_str())
}

/// A package copies a preamble macro, whose tokens stand in the document. Lines added above move
/// that text, not what it says: the copy is served, and its tokens point where the text stands now.
/// Pins the cache keyed by the positions of document tokens a package read (TeX Live 2019's
/// `\\@currname` is such a copy, so every edit above a load missed).
#[test]
fn a_package_copying_document_text_that_moved_is_served_where_it_stands() {
    if !installed() {
        return;
    }
    let dir = project("moved-text");
    std::fs::write(dir.join("copier.sty"), "\\ProvidesPackage{copier}\n\\edef\\copied{\\mytext}\n")
        .expect("copier.sty");
    let document = |above: &str| {
        format!(
            "\\documentclass{{article}}\n{above}\\def\\mytext{{abc}}\n\\usepackage{{copier}}\n\\begin{{document}}\\copied\\end{{document}}\n"
        )
    };
    run(&dir, &document(""));
    let moved = document("%\n%\n");
    let warm = run(&dir, &moved);
    assert_eq!(cache_state(&warm, "copier"), Some("cached"), "{:?}", warm.package_caches);
    assert_eq!(differing_facts(&run_cold(&dir, &moved), &warm), Vec::<String>::new());
}

/// A package whose last line inputs a project file through a macro. The file's commands are read on
/// no call's behalf, so the package ends with no call charged. Its end is at rest and the package
/// replays whole. Pins the end-of-file checkpoint that wanted the load's charged call back (TeX Live
/// 2019's `\\InputIfFileExists`).
#[test]
fn a_package_ending_in_an_input_file_replays_whole() {
    if !installed() {
        return;
    }
    let dir = project("ends-in-input");
    std::fs::write(dir.join("part.tex"), "\\def\\frompart{x}\n").expect("part.tex");
    std::fs::write(dir.join("ender.sty"), "\\ProvidesPackage{ender}\n\\def\\inp{\\input{part.tex}}\n\\inp\n")
        .expect("ender.sty");
    let document = "\\documentclass{article}\n\\usepackage{ender}\n\\begin{document}\\frompart\\end{document}\n";
    run(&dir, document);
    let warm = run(&dir, document);
    assert_eq!(cache_state(&warm, "ender"), Some("cached"), "{:?}", warm.package_caches);
    assert_eq!(differing_facts(&run_cold(&dir, document), &warm), Vec::<String>::new());
}

/// A package that requests cached packages from its own lines. Each request line is the kernel's
/// work around a served load. The second run records each line with the load it serves (the nested
/// caches only exist from the first run on). The third replays the package whole and serves nearly
/// all of the load.
#[test]
fn request_lines_of_cached_children_replay_with_their_parent() {
    if !installed() {
        return;
    }
    let dir = project("request-lines");
    let children = ["ca", "cb", "cc", "cd", "ce", "cf"];
    for c in children {
        std::fs::write(dir.join(format!("{c}.sty")), format!("\\ProvidesPackage{{{c}}}\n\\def\\{c}macro{{}}\n"))
            .expect("child");
    }
    let lines: String = children.iter().map(|c| format!("\\RequirePackage{{{c}}}\n")).collect();
    std::fs::write(dir.join("many.sty"), format!("\\ProvidesPackage{{many}}\n{lines}\\def\\manydone{{}}\n"))
        .expect("many");
    let document = "\\documentclass{article}\n\\usepackage{many}\n\\begin{document}x\\end{document}\n";
    run(&dir, document);
    let second = run(&dir, document);
    assert!(children.iter().all(|c| served(&second, c) == Some(true)), "{:?}", second.package_caches);
    let third = run(&dir, document);
    assert_eq!(cache_state(&third, "many"), Some("cached"), "{:?}", third.package_caches);
    assert!(children.iter().all(|c| served(&third, c) == Some(true)), "{:?}", third.package_caches);
    assert!(third.served_steps * 20 > third.load_steps * 19, "{} of {}", third.served_steps, third.load_steps);
    assert_eq!(differing_facts(&run_cold(&dir, document), &third), Vec::<String>::new());
}

/// Bug: the stamp was hashed from the disk, where the build's file is not, so no segment past the read could be written
/// ("a segment could not be written"). Every rerun read the package again, and a thesis built 17 package caches in
/// every warm lint. A stale copy on disk would have stamped text the run never read.
#[test]
fn a_package_that_reads_a_build_file_is_served_in_every_run() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(
        crate::support::tmp_root().join(format!("cache-build-file-{}", std::process::id())),
    );
    std::fs::write(
        dir.join("notes.sty"),
        "\\ProvidesPackage{notes}\n\\newread\\notes\n\\immediate\\openin\\notes=\\jobname.nts\n\
         \\edef\\notesum{\\pdfmdfivesum file {\\jobname.nts}}\n\\def\\notesone{1}\n",
    )
    .unwrap();
    let text = "\\documentclass{article}\n\\usepackage{notes}\n\\begin{document}\nText \\notesum.\n\
                \\newwrite\\noteout\\immediate\\openout\\noteout=\\jobname.nts\n\
                \\immediate\\write\\noteout{a}\\immediate\\closeout\\noteout\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let cache = crate::support::own_cache(dir.join("cache"));
    let lint = || {
        let out = crate::support::satex()
            .args(["lint", "-vv", "--set", "limits.seconds=0", "--set", "cache.document=false", "-f"])
            .arg(dir.join("main.tex"))
            .env("SATEX_CACHE", &cache)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    let (first, second) = (lint(), lint());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(first.contains("build run 2"), "{first}");
    for log in [&first, &second] {
        assert!(!log.contains("notes is recorded only up to"), "{log}");
    }
    assert!(!second.contains("notes: ") && !second.contains(" built ("), "{second}");
}

/// Bug: a served segment checked the stamp but logged no read, so the third run of a warm build resumed in the body
/// with the second run's sum of a changed file.
#[test]
fn a_served_load_counts_as_a_read_of_what_it_stamped() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(
        crate::support::tmp_root().join(format!("cache-stamp-read-{}", std::process::id())),
    );
    std::fs::write(
        dir.join("notes.sty"),
        "\\ProvidesPackage{notes}\n\\newread\\notes\n\\immediate\\openin\\notes=\\jobname.nts\n\
         \\edef\\notesum{\\pdfmdfivesum file {\\jobname.nts}}\n\\def\\notesone{1}\n",
    )
    .unwrap();
    // The file reads `a` once, then `b` for good: three runs.
    let text = "\\documentclass{article}\n\\usepackage{notes}\n\\begin{document}\nText.\n\
                \\ifeof\\notes \\def\\noteline{none}\\else \\read\\notes to\\noteline \\fi\n\\def\\none{none}\n\
                \\newwrite\\sumout\\immediate\\openout\\sumout=\\jobname.sum\n\
                \\immediate\\write\\sumout{\\notesum}\\immediate\\closeout\\sumout\n\
                \\newwrite\\noteout\\immediate\\openout\\noteout=\\jobname.nts\n\
                \\immediate\\write\\noteout{\\ifx\\noteline\\none a\\else b\\fi}\\immediate\\closeout\\noteout\n\\end{document}\n";
    let main = dir.join("main.tex");
    std::fs::write(&main, text).unwrap();
    let mut cfg = latex(&dir);
    cfg.cache.index.auto = true;
    let build = || {
        let analysis = Machine::build(&mut satex::analysis::machine::Checkpoints::new(&cfg), text, &main, &cfg, false);
        satex::project::overlay::clear();
        let sum = analysis.written.iter().find(|(name, _)| name.ends_with(".sum")).and_then(|(_, t)| t.clone());
        (analysis.build_runs, sum)
    };
    let (cold, warm) = (build(), build());
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(cold.0, 3, "{cold:?}");
    assert_eq!(cold, warm, "the warm build summed another file");
}

/// Pins a rerun that knew only its own caching (none: run 1 cached all) and so charged run 1's caching to the budget.
/// Also pins a resumed rerun whose cloned caching made `build run 2 took 0.0s` (bug 2026-11-25). It counts the caching
/// once: a resumed rerun held the build's caching and was given it again, so each run doubled it, and a thesis's fourth
/// run of 124 s showed as `took 0.0s` (bug 2026-11-30).
#[test]
fn a_rerun_counts_the_caching_of_the_runs_before() {
    if !installed() {
        return;
    }
    let dir =
        crate::support::scratch_dir(crate::support::tmp_root().join(format!("cache-rerun-{}", std::process::id())));
    let cfg = latex(&dir);
    let text =
        "\\documentclass{article}\n\\usepackage{xcolor}\n\\begin{document}\n\\label{a}\\ref{a}\n\\end{document}\n";
    let main = dir.join("main.tex");
    std::fs::write(&main, text).unwrap();
    let first = std::rc::Rc::new(std::cell::RefCell::new(None));
    let mut checkpoints = satex::analysis::machine::Checkpoints::new(&cfg);
    let heard = first.clone();
    checkpoints.between_runs = Some(Box::new(move |a: &Analysis| {
        heard.borrow_mut().get_or_insert(a.caching);
    }));
    let last = Machine::build(&mut checkpoints, text, &main, &cfg, false);
    let _ = std::fs::remove_dir_all(&dir);
    let first = first.take().expect("a rerun");
    assert!(first > std::time::Duration::ZERO, "run 1 cached no package");
    assert!(last.caching >= first, "the rerun counts {:?} of run 1's {first:?}", last.caching);
    // The rerun caches nothing (run 1 cached xcolor): the build's caching stays run 1's.
    assert!(last.caching < first * 3 / 2, "the rerun counts {:?} for run 1's {first:?}", last.caching);
}

/// Warm runs within which the package caches of these documents are all stored.
const MAX_CONVERGE_RUNS: usize = 8;

/// Warm runs until no package cache is stored, so every request line of a nested load has its
/// bridge: a segment over the line that serves the load whole.
fn converge(dir: &Path, source: &str) -> Analysis {
    for _ in 0..MAX_CONVERGE_RUNS {
        let warm = run(dir, source);
        if warm.package_caches.iter().all(|(.., s)| !s.ends_with("stored")) {
            return warm;
        }
    }
    panic!("the caches still grow after {MAX_CONVERGE_RUNS} runs");
}

/// Bug: graphics asks `\\providecommand\\Gin@driver{}`, a read of whether a name no run had made yet is defined. The
/// bridge dropped reads of names this run had not made, so a preamble that defines `\\Gin@driver` first still served
/// graphicx whole, and the run defined `\\Gin@driver` at graphics.sty as if it had been undefined.
#[test]
fn a_bridge_keys_on_the_reads_of_the_load_it_serves() {
    if !installed() {
        return;
    }
    let dir = project("bridge-reads");
    run_latex(&dir, "\\relax\n", true);
    for _ in 0..MAX_CONVERGE_RUNS {
        let warm = run_latex(&dir, &BASE.join("\n"), true);
        if warm.package_caches.iter().all(|(.., s)| !s.ends_with("stored")) {
            break;
        }
    }
    let source = edit(BASE, 1, 0, &["\\makeatletter\\def\\Gin@driver{dvips.def}\\makeatother"]).join("\n");
    let warm = run_latex(&dir, &source, true);
    same_facts(&run_cold(&dir, &source), &warm);
}

/// Bug: a segment over the class's `\\input` line ends charging a call made in the input file (the kernel's file-hook
/// pop), not the load's. The replay charged the load's call, so the pop lost its edges to `\\@currname`, `\\@currext`
/// and the rest it assigns, and the later `\\RequirePackage` in the document's input file gained edges to it.
#[test]
fn bridges_over_input_lines_keep_the_edges_of_the_read() {
    if !installed() {
        return;
    }
    let dir = project("bridge-edges");
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).expect(name);
    write(
        "viaclass.cls",
        "\\ProvidesClass{viaclass}\n\\LoadClass{article}\n\\input{viasetup.tex}\n\\def\\afterinput{}\n",
    );
    write("viasetup.tex", "\\RequirePackage{vialocal}\n\\def\\setupdone{}\n");
    write("vialocal.sty", "\\ProvidesPackage{vialocal}\n\\def\\localmacro{L}\n\\newcount\\localcount\n");
    write("viadoc.tex", "\\RequirePackage{viaother}\n");
    write("viaother.sty", "\\ProvidesPackage{viaother}\n\\def\\othermacro{O}\n");
    let document =
        "\\documentclass{viaclass}\n\\input{viadoc.tex}\n\\begin{document}\\localmacro\\othermacro\\end{document}\n";
    let read = run(&dir, document);
    same_facts(&read, &converge(&dir, document));
}

/// Bug class pinned: a repeat of the last few rows makes no new row, and a row from before the recording counted too.
/// So a package the first document had also read by `\\input` was stored without its message, and the next document
/// served from that cache lacked them.
#[test]
fn a_load_keeps_what_the_document_said_before_it() {
    if !installed() {
        return;
    }
    let dir = project("said-before");
    std::fs::write(dir.join("says.sty"), "\\typeout{says so}\n").expect("says.sty");
    let document = |before: &str| {
        format!("\\documentclass{{article}}\n{before}\n\\usepackage{{says}}\n\\begin{{document}}x\\end{{document}}\n")
    };
    let first = run(&dir, &document("\\input{says.sty}"));
    assert_eq!(served(&first, "says"), Some(false), "{:?}", first.package_caches);
    let replayed = run(&dir, &document("\\relax"));
    assert_eq!(served(&replayed, "says"), Some(true), "{:?}", replayed.package_caches);
    let keys = |a: &Analysis| -> Vec<String> {
        let own = a.facts.occurrences.iter().filter(|o| a.file_name(o.span.file).ends_with("says.sty"));
        own.map(|o| o.key.clone()).collect()
    };
    assert_eq!(keys(&replayed), ["says so"]);
    let read = run_cold(&dir, &document("\\relax"));
    same_facts(&read, &replayed);
}

/// `lines` as `luapkg.sty` in a project of its own, and a LuaLaTeX run's settings there.
fn lua_project(name: &str, lines: &str) -> (PathBuf, Config) {
    let dir = project(name);
    let cfg = Config { engine: Some(satex::project::config::Engine::LuaTeX), ..latex(&dir) };
    crate::support::seed_kernel(&cfg);
    std::fs::write(dir.join("luapkg.sty"), format!("\\ProvidesPackage{{luapkg}}\n{lines}\n")).expect("luapkg.sty");
    (dir, cfg)
}

/// A LuaLaTeX document that loads `luapkg` after `before`; then a chunk makes `\seen` of the global `kept`.
fn lua_document(before: &str) -> String {
    format!(
        "\\documentclass{{article}}\n{before}\n\\usepackage{{luapkg}}\n\\directlua{{token.set_macro('seen', \
         tostring(kept), 'global')}}\n\\begin{{document}}x\\end{{document}}\n"
    )
}

/// Reads every package of `source` ([`run_cold`]) under `cfg`.
fn cold_lua(dir: &Path, source: &str, cfg: &Config) -> Analysis {
    let mut cfg = cfg.clone();
    (cfg.cache.index.auto, cfg.cache.index.refresh) = (false, true);
    analyze(dir, source, &cfg)
}

/// Pins every package that runs `\directlua` read again in every run (no cache held Lua's state).
#[test]
fn a_package_that_runs_lua_is_served_with_the_lua_state_it_left() {
    if !installed() {
        return;
    }
    let (dir, cfg) = lua_project(
        "lua",
        "\\count255=7\n\
         \\directlua{local m = require('luamod') kept = m.name .. tex.count[255] token.set_macro('frompkg', kept, 'global')}\n\
         \\directlua{tex.runtoks(function() token.put_next(token.create('nested')) end) kept = kept .. inner}",
    );
    std::fs::write(dir.join("luamod.lua"), "return { name = 'mod' }\n").expect("luamod.lua");
    let source = lua_document("\\def\\nested{\\directlua{inner = '!'}}");
    let first = analyze(&dir, &source, &cfg);
    assert_eq!(served(&first, "luapkg"), Some(false), "{:?}", first.package_caches);
    let second = analyze(&dir, &source, &cfg);
    assert_eq!(served(&second, "luapkg"), Some(true), "{:?}", second.package_caches);
    assert_eq!(text_of(&second, "frompkg").as_deref(), Some("mod7"));
    assert_eq!(text_of(&second, "seen").as_deref(), Some("mod7!"), "the later chunk sees the global");
    same_facts(&cold_lua(&dir, &source, &cfg), &second);
}

/// Pins a global of the stopped rest read as nil after a replay.
#[test]
fn a_served_package_whose_lua_stopped_leaves_what_the_rest_sets_unknown() {
    if !installed() {
        return;
    }
    let (dir, cfg) = lua_project("lua-stopped", "\\directlua{kept = 'a' font.getfont(1) kept = 'b' other = 1}");
    let source = lua_document("");
    analyze(&dir, &source, &cfg);
    let warm = analyze(&dir, &source, &cfg);
    assert_eq!(served(&warm, "luapkg"), Some(true), "{:?}", warm.package_caches);
    assert_eq!(text_of(&warm, "seen"), None);
    same_facts(&cold_lua(&dir, &source, &cfg), &warm);
}

/// Pins `lua.run: false` and a chunk that stops before its first write: served, the text was gone and the register kept
/// its old value as sure.
#[test]
fn a_served_package_keeps_the_text_of_lua_that_did_not_run() {
    if !installed() {
        return;
    }
    let (dir, cfg) = lua_project("lua-text", "\\directlua{font.getfont(1) function set() tex.count.mine = 2 end}");
    let source = "\\documentclass{article}\n\\usepackage{luapkg}\n\\newcount\\mine \\mine=1\n\\directlua{set()}\n\
                  \\ifnum\\mine=1 \\gdef\\old{}\\fi\n\\begin{document}x\\end{document}\n";
    let read = analyze(&dir, source, &cfg);
    assert!(!defined(&read, "old"));
    let warm = analyze(&dir, source, &cfg);
    assert_eq!(served(&warm, "luapkg"), Some(true), "{:?}", warm.package_caches);
    assert!(!defined(&warm, "old"), "the call may have set it");
}

/// Pins a stale `\frompkg` served for another `\count255`, another global, or a global set by a chunk of the same text
/// that read something else.
#[test]
fn a_package_whose_lua_reads_other_state_is_read_again() {
    if !installed() {
        return;
    }
    let (dir, cfg) = lua_project(
        "lua-keyed",
        "\\directlua{kept = tostring(before) .. tex.count[255] token.set_macro('frompkg', kept, 'global')}",
    );
    let before = |n: u32, chunk: &str| lua_document(&format!("\\count255={n} \\directlua{{{chunk}}}\\count255=1"));
    analyze(&dir, &lua_document("\\count255=1"), &cfg);
    for (n, chunk, expect) in
        [(0, "before = 'b'", "b1"), (5, "before = tex.count[255]", "51"), (6, "before = tex.count[255]", "61")]
    {
        let source = before(n, chunk);
        let run = analyze(&dir, &source, &cfg);
        assert_eq!(served(&run, "luapkg"), Some(false), "{chunk}: {:?}", run.package_caches);
        assert_eq!(text_of(&run, "frompkg").as_deref(), Some(expect));
        let again = analyze(&dir, &source, &cfg);
        assert_eq!(served(&again, "luapkg"), Some(true), "{chunk}: {:?}", again.package_caches);
        assert_eq!(text_of(&again, "seen").as_deref(), Some(expect));
    }
    let other = analyze(&dir, &lua_document("\\count255=2"), &cfg);
    assert_eq!(text_of(&other, "frompkg").as_deref(), Some("nil2"), "{:?}", other.package_caches);
}

/// Pins an edited module served as it was.
#[test]
fn a_package_whose_lua_module_changed_is_read_again() {
    if !installed() {
        return;
    }
    let (dir, cfg) = lua_project("lua-module", "\\directlua{kept = require('luamod')}");
    let source = lua_document("");
    for text in ["one", "other"] {
        std::fs::write(dir.join("luamod.lua"), format!("return '{text}'\n")).expect("luamod.lua");
        let run = analyze(&dir, &source, &cfg);
        assert_eq!(served(&run, "luapkg"), Some(false), "{:?}", run.package_caches);
        assert_eq!(text_of(&run, "seen").as_deref(), Some(text));
    }
}

/// Pins Lua left with the number of the first document.
#[test]
fn a_package_whose_lua_holds_a_register_number_is_not_served_where_it_moves() {
    if !installed() {
        return;
    }
    let (dir, cfg) = lua_project("lua-register", "\\newcount\\own\n\\directlua{kept = token.create('own').index}");
    analyze(&dir, &lua_document(""), &cfg);
    let source = lua_document("\\newcount\\mine\\newcount\\yours");
    let moved = analyze(&dir, &source, &cfg);
    let own = register_of(&moved, "own").expect("a register").to_string();
    assert_eq!(text_of(&moved, "seen"), Some(own), "{:?}", moved.package_caches);
    same_facts(&cold_lua(&dir, &source, &cfg), &moved);
}

/// Pins a replay of a draw the run did not make.
#[test]
fn a_package_whose_lua_is_not_the_same_again_is_never_served() {
    if !installed() {
        return;
    }
    let shown = "kept = os.getenv('HOME')";
    for chunk in ["kept = math.random(100)", "kept = os.getenv('LANG')", shown, "while true do kept = 1 end"] {
        let (dir, mut cfg) = lua_project("lua-refused", &format!("\\directlua{{{chunk}}}"));
        if chunk == shown {
            // what a run that may not see it stored is no answer for one that may
            analyze(&dir, &lua_document(""), &cfg);
            cfg.lua.environment.push("HOME".into());
        }
        for _ in 0..3 {
            let run = analyze(&dir, &lua_document(""), &cfg);
            assert_ne!(cache_state(&run, "luapkg"), Some("cached"), "{chunk}: {:?}", run.package_caches);
        }
    }
}

/// Pins the inner package's chunk run twice (once for each cache that knew it).
#[test]
fn a_served_package_runs_the_lua_of_a_package_it_loads_once() {
    if !installed() {
        return;
    }
    let (dir, cfg) =
        lua_project("lua-nested", "\\directlua{n = 1}\n\\RequirePackage{luainner}\n\\directlua{n = n + 1 kept = n}");
    std::fs::write(dir.join("luainner.sty"), "\\ProvidesPackage{luainner}\n\\directlua{n = n + 10}\n")
        .expect("luainner.sty");
    let source = lua_document("");
    for warm in [false, true, true] {
        let run = analyze(&dir, &source, &cfg);
        assert_eq!(served(&run, "luapkg"), Some(warm), "{:?}", run.package_caches);
        assert_eq!(text_of(&run, "seen").as_deref(), Some("12"), "{:?}", run.package_caches);
    }
    // the inner package alone, after other Lua: its chunk still runs once
    let alone = "\\documentclass{article}\n\\directlua{n = 100}\n\\usepackage{luainner}\n\\directlua{token.set_macro('seen', \
                 tostring(n), 'global')}\n\\begin{document}x\\end{document}\n";
    for _ in 0..2 {
        assert_eq!(text_of(&analyze(&dir, alone, &cfg), "seen").as_deref(), Some("110"));
    }
}

/// Pins a served package whose Lua answers came from the log of a run that found another file.
#[test]
fn a_package_whose_lua_asks_about_a_file_is_read_again_when_the_file_changes() {
    if !installed() {
        return;
    }
    // each: a chunk, and three states of the file with what the chunk then keeps
    type States = [(Option<&'static str>, &'static str); 3];
    let cases: [(&str, &str, States); 3] = [
        (
            "read",
            "local f = io.open('data.txt') kept = f:read('a') f:close()",
            [(Some("one"), "one"), (Some("other"), "other"), (Some("one"), "one")],
        ),
        (
            "size",
            "kept = lfs.attributes('data.txt', 'size')",
            [(Some("one"), "3"), (Some("longer"), "6"), (Some("two"), "3")],
        ),
        (
            "find",
            "kept = kpse.find_file('data.txt') and 'found'",
            [(Some("one"), "found"), (None, "nil"), (Some("one"), "found")],
        ),
    ];
    for (name, chunk, states) in cases {
        let (dir, cfg) = lua_project(&format!("lua-file-{name}"), &format!("\\directlua{{{chunk}}}"));
        let source = lua_document("");
        for (text, expect) in states {
            match text {
                Some(text) => std::fs::write(dir.join("data.txt"), text).expect("data.txt"),
                None => std::fs::remove_file(dir.join("data.txt")).expect("data.txt"),
            }
            for again in [false, true] {
                let run = analyze(&dir, &source, &cfg);
                assert_eq!(text_of(&run, "seen").as_deref(), Some(expect), "{name} {text:?}: {:?}", run.package_caches);
                // the same file again is served: what holds the answer is a cache, not a load that is never kept
                assert!(!again || served(&run, "luapkg") == Some(true), "{name} {text:?}: {:?}", run.package_caches);
            }
        }
    }
}

#[test]
fn a_package_stored_without_arguments_never_serves_a_run_that_keeps_them() {
    let dir = project("arguments");
    std::fs::write(
        dir.join("execopts.sty"),
        "\\ProvidesPackage{execopts}\n\\DeclareOption{draft}{\\def\\isdraft{}}\n\\ExecuteOptions{draft}\n\\ProcessOptions\\relax\n",
    )
    .expect("execopts.sty");
    let source = "\\documentclass{article}\n\\usepackage{execopts}\n\\begin{document}\nx\n\\end{document}\n";
    let mut cfg = latex(&dir);
    analyze(&dir, source, &cfg);
    cfg.record_arguments = true;
    let kept = analyze(&dir, source, &cfg);
    let execute = kept.interner.lookup("ExecuteOptions").expect("the kernel defines it");
    let call = kept.facts.expansions.iter().find(|e| e.name == execute).expect("execopts runs it");
    assert!(!call.arguments.is_empty(), "the argument is kept");
    assert_eq!(served(&analyze(&dir, source, &cfg), "execopts"), Some(true), "its own kind serves it");
}

/// Bug class pinned: a kept load that did not fit left the files it had looked for in the run's log, so what a run was
/// said to look for hung on what the cache held (`array-2016-10-06.sty` of a session, not of a fresh run).
#[test]
fn a_kept_load_that_does_not_fit_leaves_no_looks() {
    if !installed() {
        return;
    }
    let dir = project("unfit");
    let mut cfg = latex(&dir);
    cfg.cache.index.auto = true;
    std::fs::write(
        dir.join("asks.sty"),
        "\\ProvidesPackage{asks}\n\\ifnum\\mode=1 \\IfFileExists{only-one.cfg}{}{}\\fi\n\\def\\asked{}\n",
    )
    .unwrap();
    let main = dir.join("doc.tex");
    let looked = |mode: u8| {
        let text = format!(
            "\\documentclass{{article}}\n\\def\\mode{{{mode}}}\n\\usepackage{{asks}}\n\\begin{{document}}\nx\n\\end{{document}}\n"
        );
        std::fs::write(&main, &text).unwrap();
        let mut checkpoints = satex::analysis::machine::Checkpoints::new(&cfg);
        let a = Machine::build(&mut checkpoints, &text, &main, &cfg, true);
        let asked = checkpoints.looked().iter().any(|p| p.ends_with("only-one.cfg"));
        (asked, served(&a, "asks"))
    };
    assert_eq!(looked(1), (true, Some(false)), "the load that asks, stored");
    assert_eq!(looked(1), (true, Some(true)), "served, it asked all the same");
    assert_eq!(looked(0), (false, Some(false)), "another load, beside the kept one");
}

/// What the rule on expl3 signatures finds in a document that loads `own.sty`, read and then served from its cache, with
/// the trial calls it made each time. `text` is the package's.
fn signatures_found(name: &str, text: &str) -> [(Vec<String>, u64); 2] {
    let dir = project(name);
    std::fs::write(
        dir.join("own.sty"),
        format!("\\ProvidesPackage{{own}}\n\\RequirePackage{{expl3}}\n\\ExplSyntaxOn\n{text}\\ExplSyntaxOff\n"),
    )
    .expect("own.sty");
    let mut cfg = latex(&dir);
    // each run answers for itself: none finds what the other kept
    cfg.cache.answers = false;
    let source = "\\documentclass{article}\n\\usepackage{own}\n\\begin{document}\nText.\n\\end{document}\n";
    let found = [Some(false), Some(true)].map(|cached| {
        let analysis = analyze(&dir, source, &cfg);
        assert_eq!(served(&analysis, "own"), cached, "{:?}", analysis.package_caches);
        let found = || {
            let of = satex::linter::lint(&analysis).into_iter().filter(|r| r["code"] == "expl3-signature-mismatch");
            of.map(|r| format!("{} {} {}", r["line"], r["name"], r["message"])).collect::<Vec<_>>()
        };
        satex::util::work::during("probe", found)
    });
    let _ = std::fs::remove_dir_all(&dir);
    found
}

/// A function's letters: an expl3 name holds no digit.
fn letters(i: usize) -> String {
    i.to_string().bytes().map(|b| (b - b'0' + b'a') as char).collect()
}

/// A package's definitions are judged alike whether it is read or served, and by their text alone. Bugs pinned: the
/// rule held a definition to be in force only where it and the binding were one object, which a cached load never
/// gives, so the second run of a document reported nothing; and it called each function on trial, in a copy of the
/// whole run a call, nine minutes for the vendored packages of a thesis.
#[test]
fn a_served_function_s_signature_is_judged_as_a_read_one_s() {
    if !installed() {
        return;
    }
    let functions = |n: usize| -> String {
        let of = |i| {
            let l = letters(i);
            format!(
                "\\cs_new_protected:Npn \\own_right_{l}:nn #1#2 {{ \\tl_set:Nn \\l_tmpa_tl {{#1#2}} }}\n\
                 \\cs_new_protected:Npn \\own_tail_{l}:nn #1 {{ \\own_right_{l}:nn {{#1}} }}\n\
                 \\cs_new:Npn \\own_loop_{l}:n {{ \\int_step_inline:nn {{ 9 }} {{ \\own_right_{l}:nn {{##1}} }} }}\n\
                 \\cs_new:Npn \\own_short_{l}:nn #1 {{ #1 }}\n"
            )
        };
        (0..n).map(of).collect()
    };
    for n in [10, 200] {
        let [(read, calls), (served, again)] = signatures_found(&format!("signatures-{n}"), &functions(n));
        assert_eq!(read.len(), n, "{read:?}");
        assert!(read.iter().all(|f| f.contains("own_short_")), "{read:?}");
        assert_eq!(served, read);
        assert_eq!([calls, again], [0; 2], "no trial call, however many functions");
    }
    // what no text tells is no finding: a name built of an argument, a command given to another to run, a lookahead
    let hidden = "\\cs_new:Npn \\own_two:nn #1#2 {#1#2}\n\
                  \\cs_new:Npn \\own_built:n #1 { \\use:c { own_two:nn } {#1} }\n\
                  \\cs_new:Npn \\own_given:n #1 { \\exp_args:No \\own_two:nn {#1} }\n\
                  \\cs_new:Npn \\own_star:n { \\@ifstar { \\use:n } { \\use:n } }\n";
    assert_eq!(signatures_found("signatures-hidden", hidden), [(vec![], 0), (vec![], 0)]);
}

/// A function whose text ends in one that takes the rest takes what both read, and what no text tells is no finding. A
/// library's functions are not the document's to judge. Bug pinned: a library's functions were counted by the calls the
/// run saw, which end with the function's own parameters, so ctexhook's `\ctex_at_end_package:nn` "took 1 argument".
#[test]
fn a_function_that_hands_the_rest_on_takes_all_of_it() {
    if !installed() {
        return;
    }
    let text = "\\cs_new_protected:Npn \\own_add:nnn #1#2#3 { \\tl_gput_right:Nn \\g_tmpa_tl {#1#2#3} }\n\
        \\cs_new_protected:Npn \\own_hook:nn #1 { \\@ifpackageloaded {#1} { \\use:n } { \\own_add:nnn { after } {#1} } }\n\
        \\cs_new_protected:Npn \\own_alias:nn { \\own_hook:nn }\n\
        \\cs_new_protected:Npn \\own_maybe:nn #1 { \\cs_if_exist_use:NF \\own_add_unknown:n { \\own_add:nnn {#1} { x } } }\n\
        \\cs_new:Npn \\own_until:nn #1 { \\own_until_aux:w #1 }\n\\cs_new:Npn \\own_until_aux:w #1 \\q_stop {#1}\n\
        \\cs_new_protected:Npn \\own_fails:nn #1 { \\own_no_such_command:n {#1} }\n\
        \\cs_new:Npn \\own_short:nn #1 { #1 }\n";
    let calls = "\\own_hook:nn {a} {b} \\own_alias:nn {a} {b} \\own_maybe:nn {a} {b} \\own_short:nn {a} \\own_until:nn {a} {b} \\q_stop\n";
    for library in [false, true] {
        let root = project(&format!("signatures-rest-{library}"));
        let (dir, lib) = (root.join("doc"), root.join("lib"));
        for folder in [&dir, &lib] {
            std::fs::create_dir_all(folder).expect("folder");
        }
        let own = if library { &lib } else { &dir }.join("own.sty");
        let package = format!(
            "\\ProvidesPackage{{own}}\n\\RequirePackage{{expl3}}\n\\ExplSyntaxOn\n{text}{calls}\\ExplSyntaxOff\n"
        );
        std::fs::write(&own, package).expect("own.sty");
        let mut cfg = latex(&dir);
        cfg.search_paths.push(lib);
        let source = "\\documentclass{article}\n\\usepackage{own}\n\\begin{document}\nText.\n\\end{document}\n";
        for _ in ["read", "served"] {
            let analysis = analyze(&dir, source, &cfg);
            assert!(served(&analysis, "own").is_some(), "{:?}", analysis.package_caches);
            let found = satex::linter::lint(&analysis);
            let named = found.iter().filter(|r| r["code"] == "expl3-signature-mismatch");
            let named: Vec<String> = named.map(|r| r["name"].as_str().unwrap_or_default().to_string()).collect();
            let own: &[&str] = if library { &[] } else { &["\\own_short:nn"] };
            assert_eq!(named, own, "library: {library}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// A LuaLaTeX package's cache serves a document in another folder, unless its Lua was told the folder.
#[test]
fn a_lua_package_is_reused_in_another_folder() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("package-cache-lua-folders"));
    let cache = crate::support::own_cache(dir.join("cache"));
    // whether the package's cache served the run
    let reused = |folder: &str, package: &str| {
        let at = dir.join(folder);
        std::fs::create_dir_all(&at).unwrap();
        let doc = format!(
            "%!TeX program = lualatex\n\\documentclass{{article}}\n\\usepackage{{{package}}}\n\\begin{{document}}\nx\n\\end{{document}}\n"
        );
        std::fs::write(at.join("main.tex"), doc).unwrap();
        let mut run = crate::support::satex();
        run.args(["lint", "-v", "-f", "main.tex"])
            .env("SATEX_CACHE", &cache)
            .env("TEXINPUTS", format!("{}//:", dir.join("tree").display()));
        let out = run.current_dir(&at).stdin(std::process::Stdio::null()).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        // only a rebuilt one is named, with its reason
        let rebuilt = said.contains(&format!("cache package {package}: rebuilt"));
        assert!(rebuilt || said.contains(&format!("{package} from its cache")), "{package} was not loaded: {said}");
        !rebuilt
    };
    std::fs::create_dir_all(dir.join("tree")).unwrap();
    let told = format!("satexfolder = '{}'", crate::support::tex_path(&dir.join("a")));
    for (name, lua) in [("luaplain", "satexplain = 1"), ("luafolder", &told)] {
        let text = format!("\\ProvidesPackage{{{name}}}\n\\directlua{{{lua}}}\n");
        std::fs::write(dir.join(format!("tree/{name}.sty")), text).unwrap();
        assert!(!reused("a", name), "{name} has no cache yet");
    }
    assert!(reused("b", "luaplain"), "its Lua says nothing of the folder");
    assert!(!reused("c", "luafolder"), "its Lua was told the folder");
}

/// What a project's package read with means a reader after the document cut off, whether the package ran or came
/// from its cache: text the run never reached names the same unread file both times.
#[test]
fn a_package_from_its_cache_keeps_what_it_read_with() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-pc-readers"));
    let mine = "\\ProvidesPackage{mine}\n\\def\\load#1{\\input{#1}}\n\\load{setup}\n";
    for (file, text) in [("mine.sty", mine), ("setup.tex", ""), ("ch2.tex", "")] {
        std::fs::write(dir.join(file), text).expect(file);
    }
    let cut = "\\documentclass{article}\n\\usepackage{mine}\n\\begin{document}\n\\def\\spin{\\spin x}\\spin\n\
               \\load{ch2}\n\\end{document}\n";
    let unread = |a: &Analysis| a.facts.diagnostics.iter().filter(|d| d.code == Code::FileNotRead).count();
    let (fresh, again) = (run(&dir, cut), run(&dir, cut));
    assert_eq!(served(&again, "mine"), Some(true), "{:?}", again.package_caches);
    assert_eq!((unread(&fresh), unread(&again)), (1, 1));
}
