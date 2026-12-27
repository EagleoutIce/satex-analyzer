//! Quick fixes for LaTeX errors and warnings on packages, files, references and
//! citations: applying a finding's edits gives the expected text, and a rerun no longer reports it.

use crate::fix::{BODY, check, fix, fix_files, lint_codes, project};
use crate::support::installed;

const BIB: &str = "@book{knuth1984,\n  author = {Donald Knuth},\n  title = {The TeXbook},\n  year = {1984}\n}\n";

/// A package name one letter off an installed one (`graphix`) is respelled:
/// `File graphix.sty not found` is gone.
#[test]
fn a_misspelled_package_is_respelled() {
    if !installed() {
        return;
    }
    let source = format!("\\documentclass{{article}}\n\\usepackage{{graphix}}\n{BODY}");
    let fixed = fix("qf-respell", &source, "unknown-package-name", true);
    check(&fixed, &format!("\\documentclass{{article}}\n\\usepackage{{graphicx}}\n{BODY}"));
}

/// A package no installed name is near cannot be respelled: deleting its
/// load lets LaTeX go on; from a list only its name goes.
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

/// Fixes the undefined `\{name}` of `body`, asserting a package of `packages` is loaded
/// and the rerun finds the name defined.
fn loads_a_package(name: &str, body: &str, packages: &[&str]) {
    let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let fixed = fix(&format!("qf-load-{name}"), &source, "undefined-control-sequence", true);
    let loaded = packages.iter().find(|p| fixed.text.contains(&format!("\\usepackage{{{p}}}\n")));
    assert!(loaded.is_some(), "\\{name}: no load of {packages:?} in\n{}", fixed.text);
    assert!(fixed.remaining.is_empty(), "\\{name} still reported: {:?}", fixed.remaining);
}

/// A command only a package defines (`\toprule`, `\mathbb`, ...) used without it
/// is undefined. The fix loads the package most files use for it (`graphics` or
/// `graphicx` for `\includegraphics`, never tikz, which only loads it, nor
/// adjustbox, which redefines it).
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

/// A command defined by its own definer or by xparse (`\DeclareUrlCommand\url`,
/// siunitx's `\NewDocumentCommand \SI`) is not seen as its package's when the run
/// never used that definer. The exports index then offers a package that defines it
/// plainly (`ltugboat`, lwarp's `SIunits` shim).
#[test]
fn a_command_made_by_a_package_s_own_definer_loads_its_package() {
    if !installed() {
        return;
    }
    loads_a_package("url", "\\url{https://example.org}", &["url", "hyperref"]);
    loads_a_package("SI", "\\SI{3}{\\metre}", &["siunitx"]);
}

/// A package provides the names of the code files it inputs (`tikz.sty` inputs
/// `tikz.code.tex`), and of environments made with `\NewDocumentEnvironment`.
/// Bug pinned: the index read only `.sty` texts and the run's definers, so
/// `tikzpicture` belonged to forest (which `\let`s it) and `forest` to nobody:
/// Insert's TikZ picture loaded forest, its forest tree loaded nothing.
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

/// An arrow tip only a TikZ library declares raises pgf's error at the
/// `\draw`: the fix adds the library's `\usetikzlibrary` to the preamble.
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

/// A library joins the document's own `\usetikzlibrary` list in the list's separator, not a second call.
#[test]
fn a_tikz_arrow_tip_library_joins_the_list() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{tikz}\n\\usetikzlibrary{calc, positioning}\n\\begin{document}\n\\tikz\\draw[-Stealth] (0,0) -- (1,0);\n\\end{document}\n";
    let fixed = fix("qf-tikzlib-join", source, "raised-error", false);
    check(&fixed, &source.replace("{calc, positioning}", "{calc, positioning, arrows.meta}"));
}

/// A reference one typo away from a label is respelled to it; a key far from
/// every label gets no edit, only the advice.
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

/// A key with `_` (a subscript character) is still a key of the list.
#[test]
fn a_reference_with_an_underscore_is_respelled() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{sec_intro}\nSee \\ref{sec_intor}.\n\\end{document}\n";
    let fixed = fix("qf-ref-underscore", source, "undefined-reference", true);
    check(&fixed, &source.replace("ref{sec_intor}", "ref{sec_intro}"));
}

/// A citation key one typo away from a database entry is respelled, inside a
/// key list behind an optional argument, leaving the other keys alone.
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

/// The second of two `\label{a}`s is renamed to a free key; no reference is
/// touched (they now resolve to the first, which the unsafe fix says).
#[test]
fn a_duplicate_label_is_renamed() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{a}\n\\section{B}\\label{a}\n\\label{a-2}See \\ref{a}.\n\\end{document}\n";
    let fixed = fix("qf-duplicate-label", source, "duplicate-label", true);
    check(&fixed, &source.replace("\\section{B}\\label{a}", "\\section{B}\\label{a-3}"));
}

/// Citations with no `\bibliography` at all: the `.bib` beside the document
/// is named at its end, with a style, so BibTeX finds its `\bibdata`.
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

/// Under biblatex the database goes to `\addbibresource` in the preamble and
/// the list to `\printbibliography`.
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

/// Biblatex names the databases in the preamble and prints the list elsewhere, so both can be right on
/// their own and the list still be missing. The page then has `[1]` and nothing it points to, without a warning.
/// Fault pinned: a named database was taken for a printed one. A style that cites in full needs no list.
/// Second fault pinned: biblatex expands `\blx@defcite@wrapper@footfullcite` while it loads, taken for a full citation.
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
    // whatever the command is called: what counts is that biblatex sets a list, or an entry in full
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

/// The playground bundle holds few packages, so all installed names come from the
/// `exports.tsv` the site build ships (`satex query exports`). `\toprule` still gets
/// `\usepackage{booktabs}`. The list has no internal (`@`, `_`) names, one file per name.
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
    .map(|r| (r["name"].as_str().unwrap_or_default().to_string(), r["file"].as_str().unwrap_or_default().to_string()))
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

/// The `}` TeX inserts before `\right` when a `{` stands open is its recovery, not what the
/// author meant, and the delimiter was the slip. Pins `$\left{ x \right}$` becoming `\left{ x }\right}` by a
/// safe fix, and a stray `}` left after both fixes: only the delimiter fix may apply, and it balances.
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

/// A stub for a missing key goes to the end of the database the document loads, so every
/// entry already there stays. Pins reports that `--unsafe-fixes` left one stub where a database stood.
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

/// A database is shared by design. Deleting the entry this document does not cite takes it
/// from every other document that reads the file, so no deletion is offered while another one does.
/// Pins `--fix --unsafe-fixes` emptying a `refs.bib` a second document still cites from.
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

/// A document with its own database may drop what it never cites, but only when asked
/// for with `--unsafe-fixes`: plain `--fix` leaves the file as the author wrote it.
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
