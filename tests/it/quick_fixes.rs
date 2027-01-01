use crate::fix::{BODY, check, fix, fix_files, lint_codes, project};
use crate::support::installed;

/// One finding, and nothing for `--fix` to write.
fn unfixed(name: &str, source: &str, code: &str) {
    let (records, dir) = lint_codes(name, source, code);
    assert!(records.len() == 1 && records[0].get("edits").is_none(), "{name}: {records:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

const BIB: &str = "@book{knuth1984,\n  author = {Donald Knuth},\n  title = {The TeXbook},\n  year = {1984}\n}\n";

#[test]
fn a_misspelled_package_is_respelled() {
    if !installed() {
        return;
    }
    let source = format!("\\documentclass{{article}}\n\\usepackage{{graphix}}\n{BODY}");
    let fixed = fix("qf-respell", &source, "unknown-package-name", true);
    check(&fixed, &format!("\\documentclass{{article}}\n\\usepackage{{graphicx}}\n{BODY}"));
}

#[test]
fn an_unknown_package_is_deleted() {
    if !installed() {
        return;
    }
    let source = format!("\\documentclass{{article}}\n\\usepackage{{zqxwvnopackage}}\n{BODY}");
    let fixed = fix("qf-delete", &source, "unresolved-file", true);
    check(&fixed, &format!("\\documentclass{{article}}\n{BODY}"));
    drop(fixed);
    let source = format!("\\documentclass{{article}}\n\\usepackage{{amsmath,zqxwvnopackage}}\n{BODY}");
    let fixed = fix("qf-delete-list", &source, "unresolved-file", true);
    check(&fixed, &format!("\\documentclass{{article}}\n\\usepackage{{amsmath}}\n{BODY}"));
}

fn loads_a_package(name: &str, body: &str, packages: &[&str]) {
    let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let fixed = fix(&format!("qf-load-{name}"), &source, "undefined-control-sequence", true);
    let loaded = packages.iter().find(|p| fixed.text.contains(&format!("\\usepackage{{{p}}}\n")));
    assert!(loaded.is_some(), "\\{name}: no load of {packages:?} in\n{}", fixed.text);
    assert!(fixed.remaining.is_empty(), "\\{name} still reported: {:?}", fixed.remaining);
}

#[test]
fn a_command_without_its_package_loads_it() {
    if !installed() {
        return;
    }
    let cases: [(&str, &str, &[&str]); 4] = [
        ("toprule", "\\begin{tabular}{l}\\toprule x\\\\\\bottomrule\\end{tabular}", &["booktabs"]),
        ("includegraphics", "\\includegraphics{example-image}", &["graphicx", "graphics"]),
        ("href", "\\href{https://example.org}{x}", &["hyperref"]),
        ("mathbb", "$\\mathbb{R}$", &["amssymb", "amsfonts"]),
    ];
    for (name, body, packages) in cases {
        loads_a_package(name, body, packages);
    }
}

#[test]
fn a_command_made_by_a_package_s_own_definer_loads_its_package() {
    if !installed() {
        return;
    }
    loads_a_package("url", "\\url{https://example.org}", &["url", "hyperref"]);
    loads_a_package("SI", "\\SI{3}{\\metre}", &["siunitx"]);
}

#[test]
fn names_from_input_code_files_and_ltcmd_environments_load_their_package() {
    if !installed() {
        return;
    }
    loads_a_package("tikz", "\\tikz\\draw (0,0) -- (1,0);", &["tikz"]);
    let source = "\\documentclass{article}\n\\begin{document}\n\\begin{forest}[a [b]]\\end{forest}\n\\end{document}\n";
    let fixed = fix("qf-load-forest-env", source, "undefined-environment", true);
    assert!(fixed.text.contains("\\usepackage{forest}\n"), "{}", fixed.text);
}

#[test]
fn a_tikz_arrow_tip_loads_its_library() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{tikz}\n\\begin{document}\n\\tikz\\draw[-Stealth] (0,0) -- (1,0);\n\\end{document}\n";
    let fixed = fix("qf-tikzlib", source, "raised-error", false);
    check(
        &fixed,
        "\\documentclass{article}\n\\usepackage{tikz}\n\\usetikzlibrary{arrows.meta}\n\\begin{document}\n\\tikz\\draw[-Stealth] (0,0) -- (1,0);\n\\end{document}\n",
    );
}

#[test]
fn a_tikz_arrow_tip_library_joins_the_list() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{tikz}\n\\usetikzlibrary{calc, positioning}\n\\begin{document}\n\\tikz\\draw[-Stealth] (0,0) -- (1,0);\n\\end{document}\n";
    let fixed = fix("qf-tikzlib-join", source, "raised-error", false);
    check(&fixed, &source.replace("{calc, positioning}", "{calc, positioning, arrows.meta}"));
}

#[test]
fn a_misspelled_reference_is_respelled() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{sec:intro}\nSee \\ref{sec:intor}.\n\\end{document}\n";
    let fixed = fix("qf-ref", source, "undefined-reference", true);
    check(&fixed, &source.replace("ref{sec:intor}", "ref{sec:intro}"));
    let far = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{sec:intro}\nSee \\ref{fig:plot}.\n\\end{document}\n";
    let (records, dir) = lint_codes("qf-ref-far", far, "undefined-reference");
    assert!(records.len() == 1 && records[0].get("edits").is_none(), "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reference_to_what_may_be_another_thing_is_only_a_hint() {
    if !installed() {
        return;
    }
    // (label, reference): another item, a number, a variant
    for (i, (label, wrong)) in
        [("a", "b"), ("sec:a", "sec:b"), ("eq:2", "eq:1"), ("part:ii", "part:i"), ("fig:plot", "fig:plots")]
            .into_iter()
            .enumerate()
    {
        let source = format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n\\section{{A}}\\label{{{label}}}\nSee \\ref{{{wrong}}} and \\ref{{{label}}}.\n\\end{{document}}\n"
        );
        unfixed(&format!("qf-ref-hint-{i}"), &source, "undefined-reference");
    }
}

#[test]
fn a_command_that_differs_in_case_is_not_rewritten() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n$\\Alpha$\n\\end{document}\n";
    unfixed("qf-case", source, "undefined-control-sequence");
}

#[test]
fn a_fix_of_csquotes_adds_no_unused_package() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\nEr sagte ``Zitat'' zu mir.\n\\end{document}\n";
    unfixed("qf-csquotes", source, "csquotes-available");
}

#[test]
fn the_space_before_dots_stays() {
    if !installed() {
        return;
    }
    let text = |body: &str| format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let source = text("Wort ... und . . . da .. dort, .NET und .5 Liter, die .tex Datei.");
    let (records, dir) = lint_codes("qf-dots-space", &source, "space-before-punctuation");
    assert!(records.is_empty(), "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
    let fixed = fix("qf-dot-space", &text("Wort . Und."), "space-before-punctuation", true);
    check(&fixed, &text("Wort. Und."));
}

#[test]
fn a_mark_beside_an_ellipsis_stays() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\nUnd (x,...,y).\n\\end{document}\n";
    let (records, dir) = lint_codes("qf-ellipsis-comma", source, "doubled-punctuation");
    assert!(records.is_empty(), "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reference_after_a_word_gets_no_second_name() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{hyperref}\n\\begin{document}\n\\section{Eins}\\label{s}\nSiehe Abschnitt \\ref{s} und.\n\\end{document}\n";
    unfixed("qf-bare-noun", source, "bare-reference");
}

#[test]
fn a_vertical_skip_in_a_paragraph_still_ends_it() {
    if !installed() {
        return;
    }
    let text = |body: &str| format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let fixed = fix("qf-vskip", &text("x \\vskip 1em y"), "primitive-tex-command", true);
    check(&fixed, &text("x \\par\\vspace{1em} y"));
}

#[test]
fn a_package_whose_length_the_document_sets_is_not_deleted() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{booktabs}\n\\setlength{\\heavyrulewidth}{2pt}\n\\begin{document}\nText.\n\\end{document}\n";
    unfixed("qf-package-length", source, "unused-package");
}

#[test]
fn a_brace_a_call_read_is_not_deleted() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\newcommand{\\{name}}[1]{#1}\n\\begin{document}\nx\n\\end{document}\n";
    let (records, dir) = lint_codes("qf-read-brace", source, "raised-error");
    assert!(records.iter().all(|r| r.get("applicability").is_none_or(|a| a != "safe")), "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reference_with_an_underscore_is_respelled() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{sec_intro}\nSee \\ref{sec_intor}.\n\\end{document}\n";
    let fixed = fix("qf-ref-underscore", source, "undefined-reference", true);
    check(&fixed, &source.replace("ref{sec_intor}", "ref{sec_intro}"));
}

#[test]
fn a_misspelled_citation_is_respelled() {
    if !installed() {
        return;
    }
    let bib = format!(
        "{BIB}@book{{lamport1994,\n  author = {{Leslie Lamport}},\n  title = {{LaTeX}},\n  year = {{1994}}\n}}\n"
    );
    let source = "\\documentclass{article}\n\\begin{document}\n\\cite[p.~3]{lamport1994,knut1984}\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n";
    let fixed = fix_files("qf-cite", &[("doc.tex", source), ("refs.bib", &bib)], "undefined-citation", true, false);
    check(&fixed, &source.replace("knut1984", "knuth1984"));
}

#[test]
fn a_duplicate_label_is_renamed() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{a}\n\\section{B}\\label{a}\n\\label{a-2}See \\ref{a}.\n\\end{document}\n";
    let fixed = fix("qf-duplicate-label", source, "duplicate-label", true);
    check(&fixed, &source.replace("\\section{A}\\label{a}", "\\section{A}\\label{a-3}"));
}

#[test]
fn of_three_labels_the_last_keeps_the_name() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{a}\n\\section{B}\\label{a}\n\\section{C}\\label{a}\nSee \\ref{a}.\n\\end{document}\n";
    let fixed = fix("qf-three-labels", source, "duplicate-label", true);
    assert!(fixed.text.contains("\\section{C}\\label{a}\n"), "{}", fixed.text);
    assert!(fixed.text.contains("\\label{a-2}") && fixed.text.contains("\\label{a-3}"), "{}", fixed.text);
    assert!(fixed.remaining.is_empty(), "{:?}", fixed.remaining);
}

#[test]
fn a_merged_citation_names_its_work_once() {
    if !installed() {
        return;
    }
    let work = |key: &str| {
        format!(
            "@article{{{key},\n  author = {{A B}},\n  title = {{Same Title}},\n  journal = {{J}},\n  year = 2001,\n  doi = {{10.1000/x}}\n}}\n"
        )
    };
    let bib = format!(
        "{}{}@book{{b,\n  author = {{B}},\n  title = {{Bees}},\n  publisher = {{P}},\n  year = 2002\n}}\n",
        work("a"),
        work("c")
    );
    let document = |package: &str, body: &str, end: &str| {
        format!("\\documentclass{{article}}\n{package}\\begin{{document}}\n{body}\n{end}\n\\end{{document}}\n")
    };
    let merged = |package: &str, body: &str, end: &str| {
        let source = document(package, body, end);
        let files = [("doc.tex", &*source), ("refs.bib", &*bib)];
        fix_files("qf-merge", &files, "duplicate-bibliography-work", true, false).text.clone()
    };
    let (old, new) = ("\\bibliographystyle{plain}\n\\bibliography{refs}", "\\nocite{c}\\nocite{a,c}\\cite{a,c}");
    let body = format!("{new} \\cite[p.~1]{{c, b, a}} \\cite{{b,c,a}} \\cite{{ a , c }} \\cite{{c,b}}");
    let want = "\\nocite{a}\\nocite{a}\\cite{a} \\cite[p.~1]{a, b} \\cite{b,a} \\cite{ a } \\cite{a,b}";
    assert_eq!(merged("", &body, old), document("", want, old));
    let (package, end) = ("\\usepackage{biblatex}\n\\addbibresource{refs.bib}\n", "\\printbibliography");
    let body = "\\cites{a}{c} \\cites[1]{a}{c}{b} \\parencites{c}{b}";
    let want = "\\cites{a} \\cites[1]{a}{b} \\parencites{a}{b}";
    assert_eq!(merged(package, body, end), document(package, want, end));
}

#[test]
fn a_missing_bibliography_names_the_database() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\cite{knuth1984}\n\\end{document}\n";
    let fixed = fix_files("qf-nobib", &[("doc.tex", source), ("refs.bib", BIB)], "missing-bibliography", true, false);
    check(
        &fixed,
        "\\documentclass{article}\n\\begin{document}\n\\cite{knuth1984}\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n",
    );
}

#[test]
fn a_missing_bibliography_under_biblatex_adds_the_resource() {
    if !installed() {
        return;
    }
    let source =
        "\\documentclass{article}\n\\usepackage{biblatex}\n\\begin{document}\n\\cite{knuth1984}\n\\end{document}\n";
    let fixed =
        fix_files("qf-nobib-biblatex", &[("doc.tex", source), ("refs.bib", BIB)], "missing-bibliography", true, false);
    assert_eq!(
        fixed.text,
        "\\documentclass{article}\n\\usepackage{biblatex}\n\\addbibresource{refs.bib}\n\\begin{document}\n\\cite{knuth1984}\n\\printbibliography\n\\end{document}\n"
    );
    assert!(fixed.remaining.is_empty(), "{:?}", fixed.remaining);
}

#[test]
fn a_database_no_one_prints_is_reported() {
    if !installed() {
        return;
    }
    let source = |style: &str, end: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage[style={style}]{{biblatex}}\n\\addbibresource{{refs.bib}}\n\
             \\begin{{document}}\n\\cite{{knuth1984}}\n{end}\\end{{document}}\n"
        )
    };
    let print = "\\printbibliography\n";
    let files = [("doc.tex", &*source("numeric", "")), ("refs.bib", BIB)];
    let fixed = fix_files("qf-unprinted", &files, "missing-bibliography", true, false);
    assert_eq!(fixed.text, source("numeric", print));
    let lint = |style: &str, end: &str| {
        let files = [("doc.tex", &*source(style, end)), ("refs.bib", BIB)];
        crate::fix::lint_files("qf-printed", &files, "missing-bibliography")
    };
    let quiet = [
        ("numeric", print),
        ("verbose", ""),
        ("numeric", "\\fullcite{knuth1984}\n"),
        ("numeric", "\\footfullcite{knuth1984}\n"),
        ("numeric", "\\let\\whole\\fullcite\\whole{knuth1984}\n"),
        ("numeric", "\\let\\refs\\printbibliography\\refs\n"),
        ("numeric", "\\newcommand\\refs{\\printbibliography[heading=none]}\\refs\n"),
        ("numeric", "\\bibbysection\n"),
    ];
    for (style, end) in quiet {
        let (found, dir) = lint(style, end);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(found.is_empty(), "{style} {end}: {found:?}");
    }
    let none = [
        "\\newcommand\\printbibnote{See the web page.}\\printbibnote\n",
        "\\printbibheading\n",
        "\\citeauthor{knuth1984}\n",
    ];
    for end in none {
        let (found, dir) = lint("numeric", end);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(found.len(), 1, "{end}: {found:?}");
    }
}

#[test]
fn a_bundle_offers_packages_from_its_shipped_names() {
    if !installed() {
        return;
    }
    let cfg = satex::project::config::Config {
        load: satex::project::config::Load { classes: true, ..Default::default() },
        ..crate::support::config()
    };
    let probe = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
    let probe = satex::analysis::machine::Machine::analyze(probe, None, &cfg);
    let names: Vec<(String, String)> = satex::queries::query::run(
        &probe,
        satex::queries::query::Query::Exports,
        &satex::queries::query::Filter::Always,
    )
    .iter()
    .flat_map(|r| {
        let text = |k: &str| r.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        // the index's marks, as `exports_run` in doc/site/build.py writes them
        let marked = |role: &str| match role {
            "fallback" => format!("+{}", text("name")),
            "also" => format!("={}", text("name")),
            _ => text("name"),
        };
        text("role").split(", ").map(|role| (marked(role), text("file"))).collect::<Vec<_>>()
    })
    .collect();
    assert!(names.iter().any(|(n, f)| n == "toprule" && f == "booktabs.sty"), "{} names", names.len());
    assert!(names.iter().all(|(n, _)| !n.contains(['@', '_'])));
    let mut by_file: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
    names.iter().for_each(|(n, f)| by_file.entry(f).or_default().push(n));
    let text: String = by_file.iter().map(|(f, ns)| format!("{f}\t{}\n", ns.join("\t"))).collect();
    eprintln!("exports.tsv: {} names, {} bytes", names.len(), text.len());
    let dir = crate::support::tmp_root().join(format!("satex-qf-bundle-{}", std::process::id()));
    let bundle = dir.join("texmf.bundle");
    std::fs::create_dir_all(&bundle).unwrap();
    std::fs::write(bundle.join("exports.tsv"), text).unwrap();
    let mut cfg = cfg;
    // Installation trees plus the bundle beside them: the bundle alone holds no kernel.
    cfg.texmf.roots = probe.distribution.roots.clone();
    cfg.texmf.bundle = Some(bundle);
    let source =
        "\\documentclass{article}\n\\begin{document}\n\\begin{tabular}{l}\\toprule x\\end{tabular}\n\\end{document}\n";
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).unwrap();
    let analysis = satex::analysis::machine::Machine::analyze(source, Some(&path), &cfg);
    assert!(analysis.distribution.bundle.is_some());
    let records = satex::linter::lint(&analysis);
    let fix = records.iter().find(|r| {
        r["code"] == "undefined-control-sequence" && r["message"].as_str().is_some_and(|m| m.contains("toprule"))
    });
    let edits = fix.and_then(|r| r.get("edits")).map(|e| e.to_string()).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    let all: Vec<_> = records.iter().filter(|r| r["code"] == "undefined-control-sequence").collect();
    assert!(edits.contains("usepackage{booktabs}"), "{all:?}");
}

#[test]
fn a_recovery_brace_before_right_is_no_fix() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n$\\left{ x \\right}$\n\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-qf-left-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).unwrap();
    let cfg = satex::project::config::Config {
        load: satex::project::config::Load { classes: true, ..Default::default() },
        ..crate::support::config()
    };
    let analysis = satex::analysis::machine::Machine::analyze(source, Some(&path), &cfg);
    let keep = |r: &satex::queries::query::Record| r["origin"] == "document";
    let records: Vec<_> = satex::linter::lint(&analysis).into_iter().filter(|r| keep(r)).collect();
    let raised = |r: &&satex::queries::query::Record| r["code"] == "raised-error" && r.get("edits").is_some();
    assert!(records.iter().filter(raised).all(|r| r["applicability"] != "safe"), "{records:?}");
    let outcome = crate::support::fixpoint(&analysis, &cfg, &keep, true);
    let (_, text) = outcome.changed.values().next().expect("the delimiter fix applied");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(text, "\\documentclass{article}\n\\begin{document}\n$\\left\\{ x \\right\\}$\n\\end{document}\n");
}

#[test]
fn a_citation_stub_is_appended_to_the_database() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\nSee~\\cite{keep,nokey}.\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n";
    let entry = "@book{keep, title={Keep me}, year={1999}}\n";
    let fixed =
        fix_files("qf-stub-append", &[("doc.tex", source), ("refs.bib", entry)], "undefined-citation", true, false);
    let bib = std::fs::read_to_string(fixed.dir.join("refs.bib")).unwrap();
    assert_eq!(bib, format!("{entry}\n@misc{{nokey,\n  title = {{TODO}}\n}}\n"));
}

const TWO_ENTRIES: &str = "@book{a, title={A}}\n@book{b, title={B}}\n";

fn cites(key: &str) -> String {
    format!(
        "\\documentclass{{article}}\n\\begin{{document}}\nSee~\\cite{{{key}}}.\n\\bibliographystyle{{plain}}\n\\bibliography{{refs}}\n\\end{{document}}\n"
    )
}

#[test]
fn an_entry_a_second_document_may_cite_is_never_deleted() {
    if !installed() {
        return;
    }
    let (first, second) = (cites("a"), cites("b"));
    let dir = project("qf-shared-bib", &[("doc.tex", &first), ("other.tex", &second), ("refs.bib", TWO_ENTRIES)]);
    let path = dir.join("doc.tex");
    let cfg = satex::project::config::Config {
        load: satex::project::config::Load { classes: true, ..Default::default() },
        ..crate::support::config()
    };
    let analysis = satex::analysis::machine::Machine::analyze(&first, Some(&path), &cfg);
    let keep = |r: &satex::queries::query::Record| r["code"] == "uncited-bibliography-entry";
    let records: Vec<_> = satex::linter::lint(&analysis).into_iter().filter(|r| keep(r)).collect();
    let outcome = crate::support::fixpoint(&analysis, &cfg, &keep, true);
    let bib = std::fs::read_to_string(dir.join("refs.bib")).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!records.is_empty(), "the finding stays");
    assert!(records.iter().all(|r| r.get("edits").is_none()), "{records:?}");
    assert!(outcome.changed.is_empty() && bib == TWO_ENTRIES, "{bib}");
}

#[test]
fn an_uncited_entry_of_an_own_database_is_deleted_only_unsafely() {
    if !installed() {
        return;
    }
    let source = cites("a");
    let files = [("doc.tex", source.as_str()), ("refs.bib", TWO_ENTRIES)];
    let kept = fix_files("qf-own-bib-safe", &files, "uncited-bibliography-entry", false, false);
    assert_eq!(std::fs::read_to_string(kept.dir.join("refs.bib")).unwrap(), TWO_ENTRIES);
    let fixed = fix_files("qf-own-bib-unsafe", &files, "uncited-bibliography-entry", true, false);
    assert_eq!(std::fs::read_to_string(fixed.dir.join("refs.bib")).unwrap(), "@book{a, title={A}}\n");
}
