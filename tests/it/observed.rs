//! What the run observes rather than looks up: citations from the `\citation` lines
//! in the `.aux`, `\bibitem`s, the names a `\csname` forms, OT1 accents, and PDF payloads.

use std::path::{Path, PathBuf};

use crate::support::analyze_latex as analyze;
use crate::support::installed;
use satex::analysis::machine::{Analysis, Machine};
use satex::engine::builtins::OccKind;
use satex::project::config::Config;

/// A document written to a directory of its own, beside the files it names. The lints read them too,
/// so the directory outlives the analysis.
fn analyze_in(name: &str, source: &str, beside: &[(&str, &str)]) -> Analysis {
    analyze_in_with(name, source, beside, &crate::support::config())
}

fn analyze_in_with(name: &str, source: &str, beside: &[(&str, &str)], cfg: &Config) -> Analysis {
    let dir: PathBuf = crate::support::tmp_root().join(format!("satex-observed-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temporary directory");
    for (file, text) in beside {
        std::fs::write(dir.join(file), text).expect("write beside");
    }
    let main = dir.join(format!("{name}.tex"));
    std::fs::write(&main, source).expect("write document");
    Machine::analyze(source, Some(Path::new(&main)), cfg)
}

fn keys(analysis: &Analysis, kind: OccKind) -> Vec<(String, u32)> {
    analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| o.kind == kind && o.span.file == analysis.main_file)
        .map(|o| (o.key.clone(), o.span.line))
        .collect()
}

/// Every occurrence of `kind` in the main file: key, line and column.
fn places(analysis: &Analysis, kind: OccKind) -> Vec<(String, u32, u32)> {
    analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| o.kind == kind && o.span.file == analysis.main_file)
        .map(|o| (o.key.clone(), o.span.line, o.span.col))
        .collect()
}

fn findings(analysis: &Analysis, code: &str) -> Vec<(String, Option<String>)> {
    satex::linter::lint(analysis)
        .into_iter()
        .filter(|record| record["code"] == code)
        .map(|record| {
            (record["message"].as_str().unwrap_or_default().to_string(), record["fix"].as_str().map(str::to_string))
        })
        .collect()
}

/// Intuition: one mistake, one finding. `align` takes its body whole, so a missing `\end{align}` takes `\end{document}` with it, and the
/// error stands at the `\begin`. Three findings once told the author to delete `\end{document}` and append one.
#[test]
fn an_align_without_its_end_is_told_to_close_it() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\n\\begin{align}\na &= b \\\\\nc &= d\n\\end{document}\n";
    let a = analyze_in("openalign", source, &[]);
    let mismatch = findings(&a, "environment-mismatch");
    assert_eq!(mismatch.len(), 1, "{mismatch:?}");
    let told = mismatch[0].1.as_deref().unwrap_or_default();
    assert!(!mismatch[0].0.contains("closes nothing") && told.starts_with("close `\\begin{align}`"), "{mismatch:?}");
    assert!(findings(&a, "missing-end").is_empty(), "{:?}", findings(&a, "missing-end"));
}

#[test]
fn natbib_citations_are_observed_with_their_notes_and_stars() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\usepackage{natbib}
\begin{document}
\citep[see][p.~3]{knuth84,lamport94}
\citet*{knuth84}
\citealp{other}
\nocite{extra}
\end{document}",
    );
    let cited = keys(&analysis, OccKind::Cite);
    for (key, line) in [("knuth84", 4), ("lamport94", 4), ("knuth84", 5), ("other", 6), ("extra", 7)] {
        assert!(cited.contains(&(key.to_string(), line)), "{key} at {line}: {cited:?}");
    }
    assert!(cited.iter().all(|(key, _)| !key.contains('[') && key != "*"), "{cited:?}");
}

#[test]
fn citations_are_checked_against_the_bibitems_and_the_database() {
    if !installed() {
        return;
    }
    let analysis = analyze_in(
        "cite",
        r"\documentclass{article}
\begin{document}
\cite{knuth84,lamport94} \cite[p.~2]{missing} \cite{indatabase}
\bibliography{refs}
\begin{thebibliography}{9}
\bibitem{knuth84} Knuth.
\bibitem[L94]{lamport94} Lamport.
\bibitem{uncited} Nobody.
\bibitem{knuth84} Again.
\end{thebibliography}
\end{document}",
        &[("refs.bib", "@string{x = \"y\"}\n@book{indatabase, title={T}}\n@misc{dup,}\n@misc{dup,}\n")],
    );
    assert_eq!(keys(&analysis, OccKind::Bibliography), vec![("refs".to_string(), 4)]);
    let items: Vec<String> = keys(&analysis, OccKind::BibItem).into_iter().map(|(k, _)| k).collect();
    assert_eq!(items, ["knuth84", "lamport94", "uncited", "knuth84"]);
    assert!(
        keys(&analysis, OccKind::Cite).iter().all(|(_, line)| *line == 3),
        "a \\bibitem is no citation: {:?}",
        keys(&analysis, OccKind::Cite)
    );

    let undefined = findings(&analysis, "undefined-citation");
    assert_eq!(undefined.len(), 1, "{undefined:?}");
    assert!(undefined[0].0.contains("missing"), "{undefined:?}");

    let unused = findings(&analysis, "unused-bibitem");
    assert_eq!(unused.len(), 1, "{unused:?}");
    assert!(unused[0].0.contains("uncited"), "{unused:?}");

    let duplicates = findings(&analysis, "duplicate-bibliography-entry");
    assert_eq!(duplicates.len(), 2, "{duplicates:?}");
    assert!(duplicates.iter().any(|(m, _)| m.contains("knuth84")), "{duplicates:?}");
    assert!(duplicates.iter().any(|(m, _)| m.contains("dup") && m.contains("refs.bib:4")), "{duplicates:?}");
    cleanup("cite");
}

/// A `\bibitem` is one also where nothing is cited, a `\label` never is: the macros that would use them tell the two
/// apart. Bug pinned: without any `\cite` the entry was a label nobody refers to, and the fix offered to delete
/// `\label{k}`, which the document does not hold.
#[test]
fn an_entry_of_a_document_that_cites_nothing_is_no_label() {
    if !installed() {
        return;
    }
    for package in ["", r"\usepackage{hyperref}", r"\usepackage[numbers]{natbib}"] {
        let source = format!(
            "\\documentclass{{article}}{package}\n\\begin{{document}}\nA\\label{{here}}\n\\begin{{thebibliography}}{{9}}\n\\bibitem{{k}} Knuth.\n\\end{{thebibliography}}\n\\end{{document}}"
        );
        let analysis = analyze_in("cites-nothing", &source, &[]);
        assert_eq!(keys(&analysis, OccKind::BibItem), [("k".to_string(), 5)], "{package}");
        assert_eq!(keys(&analysis, OccKind::Label), [("here".to_string(), 3)], "{package}");
        cleanup("cites-nothing");
    }
}

/// Intuition: `\\include{part}` writes `\\@setckpt{part}` to the `.aux`: the name of a file, not a key anyone cites.
/// Bug pinned: each `\\include` of a document that cites nothing was an unused `\\bibitem`.
#[test]
fn an_included_file_is_no_entry() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{report}\n\\begin{document}\n\\include{part}\n\\end{document}";
    let analysis = analyze_in("include-entry", source, &[("part.tex", "\\chapter{One}\\label{one}\n")]);
    assert!(keys(&analysis, OccKind::BibItem).is_empty(), "{:?}", keys(&analysis, OccKind::BibItem));
    cleanup("include-entry");
}

/// The unknown keys of one `\\cite` are one finding at that `\\cite` naming each: none hides another,
/// and none is put at a name `\\cite` built from a key.
#[test]
fn every_unknown_key_of_one_cite_is_named() {
    if !installed() {
        return;
    }
    let analysis = analyze_in(
        "cites",
        r"\documentclass{article}
\begin{document}
\cite{a,zz,b} \cite{qq,zz} \cite{zz}
\bibliography{refs}
\end{document}",
        &[("refs.bib", "@book{a, title={A}}\n@book{b, title={B}}\n")],
    );
    let undefined: Vec<String> = findings(&analysis, "undefined-citation").into_iter().map(|(m, _)| m).collect();
    assert_eq!(undefined.len(), 3, "{undefined:?}");
    assert!(undefined.iter().all(|m| !m.contains("via")), "{undefined:?}");
    assert!(undefined.iter().any(|m| m.contains("`qq`, `zz`")), "{undefined:?}");
    cleanup("cites");
}

/// Intuition: LaTeX drops the blank before a key and keeps the one after it (latex.ltx `\\@citex`, `\\@firstofone`),
/// so `\\cite{dye }` asks for `b@dye `, which no entry defines (pdflatex: "Citation `dye ' undefined"). A key and its
/// use that both end in a blank agree.
#[test]
fn a_blank_after_a_key_is_part_of_it() {
    if !installed() {
        return;
    }
    let analysis = analyze_in(
        "blank-key",
        r"\documentclass{article}
\begin{document}
\cite{dye } \cite{ ink}
\cite{dye, wax }
\section{A}\label{same }\label{plain}\label{ early}
\ref{same } \ref{plain} \ref{ early}
\ref{plain }
\ref{same}
\ref{ plain}
\bibliography{refs}
\end{document}",
        &[("refs.bib", "@book{dye, title={A}}\n@book{ink, title={B}}\n@book{wax, title={C}}\n")],
    );
    let undefined: Vec<String> = findings(&analysis, "undefined-citation").into_iter().map(|(m, _)| m).collect();
    assert_eq!(undefined.len(), 2, "{undefined:?}");
    assert!(undefined[0].contains("`dye `") && undefined[1].contains("`wax `"), "{undefined:?}");
    assert!(!undefined[1].contains("`dye"), "{undefined:?}");
    // `\\ref` drops neither blank (pdflatex: "Reference ` plain' undefined")
    let lost: Vec<String> = findings(&analysis, "undefined-reference").into_iter().map(|(m, _)| m).collect();
    assert_eq!(lost.len(), 3, "{lost:?}");
    for (message, key) in lost.iter().zip(["`plain `", "`same`", "` plain`"]) {
        assert!(message.contains(key), "{key}: {lost:?}");
    }
    cleanup("blank-key");
}

#[test]
fn an_unreadable_database_keeps_citations_unjudged() {
    if !installed() {
        return;
    }
    let analysis = analyze_in(
        "nodb",
        r"\documentclass{article}
\begin{document}
\cite{anything}
\bibliography{nowhere}
\end{document}",
        &[],
    );
    assert!(findings(&analysis, "undefined-citation").is_empty());
    cleanup("nodb");
}

/// Intuition: BibTeX reads a cited entry's `crossref` parent, so the parent is no unused entry. Deleting it breaks the child.
/// An entry nothing reaches is still reported.
#[test]
fn a_crossref_parent_of_a_cited_entry_is_cited() {
    if !installed() {
        return;
    }
    let analysis = analyze_in(
        "bibxref",
        "\\documentclass{article}\n\\begin{document}\n\\cite{paper}\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}",
        &[(
            "refs.bib",
            "@inproceedings{paper, author = {A. B}, title = {T}, crossref = {proc}}\n\n@proceedings{proc, title = {Proc}, year = 2020, booktitle = {Proc}}\n\n@misc{spare, title = {Never cited}}\n",
        )],
    );
    let uncited = findings(&analysis, "uncited-bibliography-entry").into_iter().map(|(m, _)| m).collect::<Vec<_>>();
    assert_eq!(uncited.len(), 1, "{uncited:?}");
    assert!(uncited[0].contains("`spare`") && !uncited[0].contains("`proc`"), "{uncited:?}");
}

/// The databases against the style: a file loaded twice, one work under two keys, a cited entry missing a
/// required field, a constant neither an `@string` nor the style (plain.bst's `jul`, `cacm`) defines, and uncited entries.
#[test]
fn the_databases_are_checked_against_the_style() {
    if !installed() {
        return;
    }
    let analysis = analyze_in(
        "bibdb",
        r"\documentclass{article}
\begin{document}
\cite{knuth84,lamport78,twin}
\bibliographystyle{plain}
\bibliography{refs,more,refs}
\end{document}",
        &[
            (
                "refs.bib",
                "@string{cacm = {Comm. ACM}}\n@article{knuth84,\n  author = {Donald E. Knuth},\n  title = {Literate Programming},\n  journal = {The Computer Journal},\n  year = 1984,\n  doi = {10.1093/comjnl/27.2.97}\n}\n\n@article{lamport78,\n  author = {Leslie Lamport},\n  title = {Time, Clocks},\n  journal = cacm # nosuch,\n  month = jul,\n}\n\n@misc{spare, title = {Never cited}}\n\n@misc{extra, title = {Never cited either}}\n",
            ),
            (
                "more.bib",
                "@article{twin,\n  author = {D. E. Knuth},\n  title = {Literate programming},\n  journal = {Comput. J.},\n  year = {1984},\n  doi = {https://doi.org/10.1093/COMJNL/27.2.97}\n}\n",
            ),
        ],
    );
    let messages = |code: &str| findings(&analysis, code).into_iter().map(|(m, _)| m).collect::<Vec<_>>();
    let twice = messages("duplicate-bibliography-load");
    assert_eq!(twice.len(), 1, "{twice:?}");
    assert!(twice[0].contains("refs.bib"), "{twice:?}");
    let twins = messages("duplicate-bibliography-work");
    assert_eq!(twins.len(), 1, "{twins:?}");
    assert!(
        twins[0].contains("`knuth84`") && twins[0].contains("`twin`") && twins[0].contains("the same DOI"),
        "{twins:?}"
    );
    let missing = messages("bibliography-entry-missing-field");
    assert_eq!(missing.len(), 1, "{missing:?}");
    assert!(missing[0].contains("`lamport78`") && missing[0].contains("`year`"), "{missing:?}");
    let undefined = messages("undefined-bibliography-string");
    assert_eq!(undefined.len(), 1, "{undefined:?}");
    assert!(
        undefined[0].contains("`nosuch`") && !undefined[0].contains("`jul`") && !undefined[0].contains("`cacm`"),
        "{undefined:?}"
    );
    let uncited = messages("uncited-bibliography-entry");
    // Every uncited entry, in one finding at its database's `\bibliography` (only the first was named before).
    assert_eq!(uncited.len(), 1, "{uncited:?}");
    assert!(uncited[0].contains("`spare`") && uncited[0].contains("`extra`"), "{uncited:?}");
    // The fixes: drop the second load, merge the twin into the richer entry.
    let records = satex::linter::lint(&analysis);
    let fix = |code: &str| {
        records.iter().find(|r| r["code"] == code).map(|r| format!("{} {}", r["fix"], r["edits"])).unwrap_or_default()
    };
    let load = fix("duplicate-bibliography-load");
    assert!(load.contains("drop the second load") && load.contains("bibdb.tex"), "{load}");
    let merge = fix("duplicate-bibliography-work");
    assert!(
        merge.contains("merge `twin` into `knuth84`")
            && merge.contains("more.bib")
            && merge.contains("\"replacement\":\"knuth84\""),
        "{merge}"
    );
    cleanup("bibdb");
}

fn cleanup(name: &str) {
    let _ = std::fs::remove_dir_all(
        crate::support::tmp_root().join(format!("satex-observed-{name}-{}", std::process::id())),
    );
}

#[test]
fn csname_is_matched_to_the_interface_for_what_it_was_formed_for() {
    if !installed() {
        return;
    }
    let body = r"\expandafter\def\csname foo\endcsname{x}
\expandafter\gdef\csname bar\endcsname{x}
\expandafter\let\csname baz\endcsname\relax
\expandafter\let\expandafter\qux\csname foo\endcsname
\expandafter\ifx\csname foo\endcsname\relax a\else b\fi
\begin{document}
\csname foo\endcsname
\end{document}";
    let fixes = |analysis: &Analysis| -> Vec<Option<String>> {
        satex::linter::lint(analysis)
            .into_iter()
            .filter(|r| r["code"] == "primitive-tex-command" && r["name"] == "\\csname")
            .filter(|r| r["origin"] == "document")
            .map(|r| r["fix"].as_str().map(str::to_string))
            .collect()
    };
    let with = analyze(&format!("\\documentclass{{article}}\n\\usepackage{{etoolbox}}\n{body}"));
    let expected = ["\\csdef", "\\csgdef", "\\cslet", "\\letcs", "\\ifcsundef", "\\csuse"];
    let found = fixes(&with);
    assert_eq!(found.len(), expected.len(), "{found:?}");
    for (fix, want) in found.iter().zip(expected) {
        let fix = fix.as_deref().unwrap_or_default();
        assert!(fix.starts_with(&format!("use `{want}`")) && fix.contains("etoolbox"), "{fix} for {want}");
    }

    // `\gdef`, `\let` and `\let` to a `\csname`-formed name have no kernel fallback, only etoolbox's.
    // With no fix to offer, none of the three is reported. The kernel's `\\@namedef`, `\\@ifundefined` and `\\@nameuse`
    // are no fix either: `@` is not a letter there, so the fix would break the line.
    let without = analyze(&format!("\\documentclass{{article}}\n{body}"));
    let found = fixes(&without);
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn accents_built_in_ot1_recommend_t1() {
    if !installed() {
        return;
    }
    let accented = analyze(
        r#"\documentclass{article}
\begin{document}
Sch\"on und gr\'e\`e.
\end{document}"#,
    );
    let found = findings(&accented, "ot1-font-encoding");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].0.contains("hyphenate"), "{found:?}");
    assert!(found[0].1.as_deref().is_some_and(|fix| fix.contains("[T1]{fontenc}")), "{found:?}");

    let plain = analyze(
        r"\documentclass{article}
\begin{document}
Plain words.
\end{document}",
    );
    assert!(findings(&plain, "ot1-font-encoding").is_empty());

    let t1 = analyze(
        r#"\documentclass{article}
\usepackage[T1]{fontenc}
\begin{document}
Sch\"on.
\end{document}"#,
    );
    assert!(findings(&t1, "ot1-font-encoding").is_empty());
    assert_eq!(findings(&t1, "computer-modern-in-t1").len(), 1);

    let lmodern = analyze(
        r#"\documentclass{article}
\usepackage[T1]{fontenc}
\usepackage{lmodern}
\begin{document}
Sch\"on.
\end{document}"#,
    );
    assert!(findings(&lmodern, "computer-modern-in-t1").is_empty());

    // Vertical mode ignores a space (tex.web § 1043): the preamble sets nothing.
    let preamble = analyze(
        r"\documentclass{article}
\usepackage[T1]{fontenc}
\def\foo{x}
\begin{document}
\end{document}",
    );
    assert!(findings(&preamble, "computer-modern-in-t1").is_empty());
}

/// After `\clearpage` ships the page out, the page is empty and `\pagegoal` reads `\maxdimen` (tex.web §§ 987, 1017).
/// article.cls runs `\onecolumn`, so `\clearpage` at its end.
#[test]
fn the_page_is_empty_after_a_forced_page_break() {
    let analysis = analyze(
        r"\documentclass{article}
\begin{document}
\ifdim\pagegoal=\maxdimen \gdef\PageEmpty{}\else\gdef\PageTouched{}\fi
\end{document}",
    );
    assert!(crate::support::defined(&analysis, "PageEmpty"));
    assert!(crate::support::undefined(&analysis, "PageTouched"), "the page room is not known");
}

/// tex.web § 370: an undefined name is an error and adds nothing, so the formula is empty and the box is 0pt wide.
#[test]
fn an_undefined_name_in_math_sets_nothing() {
    let analysis = analyze(
        r"\documentclass{article}
\begin{document}
\setbox0\hbox{$\nosuchmacro$}\ifdim\wd0=0pt \gdef\WdZero{}\else\gdef\WdOther{}\fi
\end{document}",
    );
    assert!(crate::support::defined(&analysis, "WdZero"));
    assert!(crate::support::undefined(&analysis, "WdOther"), "the width is not known");
}

#[test]
fn microtype_is_recommended_only_for_justified_text_where_the_engine_supports_it() {
    if !installed() {
        return;
    }
    let prose = "Running text that fills the line. ".repeat(150);
    let doc = |preamble: &str, body: &str| {
        format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\n{body}\n\\end{{document}}")
    };
    let source = doc("", &prose);
    assert_eq!(findings(&analyze(&source), "microtype-available").len(), 1);
    for quiet in [
        doc("\\usepackage{microtype}\n", &prose),
        doc("", "Text."),
        doc("", &format!("\\raggedright\n{prose}")),
        doc("", &format!("\\mbox{{{prose}}}")),
    ] {
        assert!(findings(&analyze(&quiet), "microtype-available").is_empty(), "{quiet}");
    }
    let xetex = Config { engine: Some(satex::project::config::Engine::XeTeX), ..crate::support::config() };
    assert!(findings(&Machine::analyze(&source, None, &xetex), "microtype-available").is_empty());
}

/// Macros taking about a million tokens per `\a`: a cost of known size.
const COSTLY: &str = r"\def\e{\relax}\def\d{\e\e\e\e\e\e\e\e\e\e}\def\c{\d\d\d\d\d\d\d\d\d\d}
\def\b{\c\c\c\c\c\c\c\c\c\c}\def\a{\b\b\b\b\b\b\b\b\b\b}";

#[test]
fn preamble_cost_speaks_only_for_a_preamble_that_is_most_of_a_costly_build() {
    if !installed() {
        return;
    }
    let calls = r"\a".repeat(200);
    let doc = |preamble: &str, body: &str| {
        format!("\\documentclass{{article}}\n{COSTLY}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}")
    };
    let found = findings(&analyze(&doc(&calls, "x")), "preamble-cost");
    // No `\usepackage` of its own: the class is named, never "0 packages requested directly".
    assert!(found.len() == 1 && found[0].0.starts_with("the class article reads"), "{found:?}");
    for quiet in [doc("", "x"), doc(&calls, &format!("{calls}{calls}"))] {
        assert!(findings(&analyze(&quiet), "preamble-cost").is_empty(), "{quiet}");
    }
}

#[test]
fn includeonly_is_suggested_for_costly_included_parts_built_whole() {
    if !installed() {
        return;
    }
    let calls = r"\a".repeat(200);
    let parts = [("part-a.tex", calls.as_str()), ("part-b.tex", calls.as_str())];
    let doc = |preamble: &str| {
        format!(
            "\\documentclass{{report}}\n{COSTLY}\n{preamble}\\begin{{document}}\n\\include{{part-a}}\n\\include{{part-b}}\n\\end{{document}}\n"
        )
    };
    // Two parts of no text are no book: quiet by default.
    let short = analyze_in("includeonly-short", &doc(""), &parts);
    assert!(findings(&short, "includeonly-available").is_empty());
    let mut cfg = crate::support::config();
    cfg.lints.build_cost.characters = 0;
    let whole = analyze_in_with("includeonly-whole", &doc(""), &parts, &cfg);
    assert_eq!(findings(&whole, "includeonly-available").len(), 1);
    // A part's checkpoint in its own `.aux` file is no label.
    assert!(findings(&whole, "unused-label").is_empty());
    let only = analyze_in_with("includeonly-only", &doc("\\includeonly{part-a}\n"), &parts, &cfg);
    assert!(findings(&only, "includeonly-available").is_empty());
    let cheap = [("part-a.tex", "A."), ("part-b.tex", "B.")];
    assert!(
        findings(&analyze_in_with("includeonly-cheap", &doc(""), &cheap, &cfg), "includeonly-available").is_empty()
    );
}

#[test]
fn marked_content_in_literals_has_to_balance() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\pdfpageresources{/Properties << /oc1 5 0 R >>}
\begin{document}
\pdfliteral{/OC /oc1 BDC}shown\pdfliteral{EMC}
\pdfliteral{/OC /oc9 BDC}lost
\pdfliteral{q 1 0 0 1 0 0 cm}\pdfliteral{Q Q}
\special{pdf:content EMC}
\end{document}",
    );
    let pdf = keys(&analysis, OccKind::Pdf);
    assert!(pdf.iter().any(|(k, _)| k.contains("/OC /oc1 BDC")), "{pdf:?}");
    let unbalanced = findings(&analysis, "unbalanced-pdf-content");
    let messages: Vec<&str> = unbalanced.iter().map(|(m, _)| m.as_str()).collect();
    // The special closes the BDC the second literal left open.
    assert_eq!(
        messages,
        ["`\\pdfliteral` closes the graphics state (`Q`) that nothing here opened: \
                            no matching `q` precedes it"]
    );
    let undefined = findings(&analysis, "undefined-optional-content");
    assert_eq!(undefined.len(), 1, "{undefined:?}");
    assert!(undefined[0].0.contains("oc9"), "{undefined:?}");
}

#[test]
fn marked_content_left_open_is_reported_where_it_opens() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\begin{document}
\pdfliteral{/OC /oc1 BDC}never closed
\end{document}",
    );
    let unbalanced = findings(&analysis, "unbalanced-pdf-content");
    assert_eq!(unbalanced.len(), 1, "{unbalanced:?}");
    assert!(
        unbalanced[0].0.starts_with("`\\pdfliteral` opens marked content (`BDC`) and never closes it (`EMC`)"),
        "{unbalanced:?}"
    );
    assert!(findings(&analysis, "undefined-optional-content").is_empty(), "no resources were observed");
}

/// Intuition: a site skipped again skips code each time but reports its row once. A `q` opened between two skips
/// at one site may lose its `Q` to the later one, so that balance is unknown.
/// Bug pinned: a `q` before a repeated skip was reported as never closed (`literals_around_skipped_code_have_unknown_balance`
/// went red once kept effects stopped replaying a TikZ key handler and summarized its calls).
#[test]
fn a_skip_met_again_counts_where_it_is_met() {
    use satex::analysis::facts::{Diagnostic, Facts, Severity};
    let mut facts = Facts::default();
    let row = |code: &'static str, after| Diagnostic {
        severity: Severity::Imprecision,
        code,
        message: String::new(),
        span: satex::engine::tex::Span::default(),
        count: 2,
        origin: None,
        opened: None,
        after,
    };
    facts.diagnostics.push(row("site-forks-widened", 2));
    facts.skips = vec![2, 9].into();
    assert!(facts.skipped_between(5, 12), "the second skip lies after the opener");
    assert!(!facts.skipped_between(3, 8), "no skip between");
    assert!(facts.skipped_between(0, 2), "the first one counts as before");
    let mut summarized = Facts::default();
    summarized.diagnostics.push(row("call-summarized", 4));
    assert!(summarized.skipped_between(4, 4), "a summarized call runs no body");
}

/// Skipped code may write any `q` or `Q`: thirty TikZ nodes of random width, whose pgfmath parse is widened or skipped,
/// leave the balance of `\end{tikzpicture}`'s `Q` unknown.
#[test]
fn literals_around_skipped_code_have_unknown_balance() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\usepackage{tikz}
\usetikzlibrary{positioning}
\begin{document}
\begin{tikzpicture}
\foreach \i [count=\n from 0] in {1,...,30} {
  \pgfmathsetmacro{\w}{1+\pdfuniformdeviate 5}
  \pgfmathparse{\w*2+\i}
  \colorlet{c\i}{blue!\pgfmathresult!red}
  \ifnum\i=1
    \node[draw, text width=\w cm, fill=c\i] (n\i) {Node \i};
  \else
    \node[draw, text width=\w cm, fill=c\i, right=of n\n] (n\i) {Node \i};
  \fi
}
\end{tikzpicture}
\end{document}",
    );
    let skipped =
        ["undecided-condition", "site-forks-widened", "recursion-widened", "region-skipped", "fault-contained"];
    assert!(skipped.iter().any(|c| !crate::support::diagnosed(&analysis, c).is_empty()));
    assert!(findings(&analysis, "unbalanced-pdf-content").is_empty());
}

/// One macro's `EMC` closes the `BDC` at every call site: `\EndAccSupp` is one definition used many times.
#[test]
fn accsupp_used_twice_is_balanced() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\usepackage{accsupp}
\newcommand\alt[1]{\BeginAccSupp{method=escape,ActualText={}}#1\EndAccSupp{}}
\begin{document}
One \alt{a} and two \alt{b}.
\end{document}",
    );
    assert!(findings(&analysis, "unbalanced-pdf-content").is_empty());
}

/// The wrapper's `BDC` and the one inside a listings literate replacement share the call site: `B B E E` is balanced.
#[test]
fn nested_accsupp_at_one_call_site_is_balanced() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\usepackage{listings,accsupp,amssymb,amsmath}
\def\Arrow{\text{\BeginAccSupp{method=escape,ActualText={<-}}\(\leftarrow\)\EndAccSupp{}}}
\lstset{literate={<-}{{{\!\Arrow\!}}}2}
\newcommand*\code[1]{\BeginAccSupp{method=escape,ActualText={#1}}\lstinline`#1`\EndAccSupp{}}
\begin{document}
Use \code{x <- 2} and \code{y <- 3}.
\end{document}",
    );
    assert!(findings(&analysis, "unbalanced-pdf-content").is_empty());
}

#[test]
fn ocg_p_layers_are_balanced() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\usepackage{ocg-p}
\begin{document}
\begin{ocg}{Layer}{l1}{1}shown\end{ocg}
\end{document}",
    );
    assert!(findings(&analysis, "unbalanced-pdf-content").is_empty());
}

/// A graphics-state save never restored: exactly one finding, at the `q`, naming the construct and what leaks.
#[test]
fn unclosed_graphics_state_is_reported_once() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\begin{document}
\pdfliteral{q}
\end{document}",
    );
    let unbalanced = findings(&analysis, "unbalanced-pdf-content");
    assert_eq!(unbalanced.len(), 1, "{unbalanced:?}");
    assert_eq!(
        unbalanced[0].0,
        "`\\pdfliteral` opens the graphics state (`q`) and never closes it (`Q`): color, line width and the \
         current transform leak into everything typeset after it"
    );
    assert_eq!(unbalanced[0].1.as_deref(), Some("add the matching `Q` in the same group before it ends"));
}

/// A `\special{pdf:…}` save closed in the same group: no finding.
#[test]
fn balanced_graphics_state_is_not_reported() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\begin{document}
\special{pdf:content q}\special{pdf:content Q}
\end{document}",
    );
    assert!(findings(&analysis, "unbalanced-pdf-content").is_empty());
}

/// `\special{pdf:…}` is named as the emitting construct, not `\pdfliteral`.
#[test]
fn the_special_form_is_named_in_its_own_finding() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\begin{document}
\special{pdf:content q}
\end{document}",
    );
    let unbalanced = findings(&analysis, "unbalanced-pdf-content");
    assert_eq!(unbalanced.len(), 1, "{unbalanced:?}");
    assert!(unbalanced[0].0.starts_with("`\\special{pdf:…}` opens"), "{unbalanced:?}");
}

/// The interpreter may record one content-stream operator twice under the same graph node (directly, and via an `expanded` site).
/// [`payloads`] in `crates/rules/src/linter/pdf.rs` keeps the first only. Without that dedup this test sees two findings, not one.
#[test]
fn a_literal_recorded_twice_under_the_same_node_is_reported_once() {
    if !installed() {
        return;
    }
    let mut analysis = analyze(
        r"\documentclass{article}
\begin{document}
\pdfliteral{q}
\end{document}",
    );
    let duplicate = analysis
        .facts
        .occurrences
        .iter()
        .find(|o| o.kind == OccKind::Pdf && o.span.file == analysis.main_file)
        .cloned()
        .expect("the run recorded the \\pdfliteral");
    let mut duplicate = duplicate;
    duplicate.expanded = Some(satex::engine::tex::Span::default());
    analysis.facts.occurrences.push(duplicate);
    let unbalanced = findings(&analysis, "unbalanced-pdf-content");
    assert_eq!(unbalanced.len(), 1, "{unbalanced:?}");
}

#[test]
fn content_stream_operators_skip_strings_and_dictionaries() {
    use satex::plugins::pdf::{Operator, operators};
    let ops = operators("q (a Q in a string) Tj /Span << /ActualText (EMC) >> BDC /OC /l1 BDC EMC EMC Q % Q\n");
    let names: Vec<&str> = ops.iter().map(Operator::name).collect();
    assert_eq!(names, ["q", "BDC", "BDC", "EMC", "EMC", "Q"]);
    assert_eq!(ops[2], Operator::BeginMarked { operator: "BDC", optional_content: Some("l1".into()) });
}

#[test]
fn bib_entries_skip_strings_and_comments() {
    let entries = satex::plugins::bib::entries(
        "@comment{x}\n@String{a = b}\n@Article{one,\n title={@ not an entry}}\n@book ( two , )\n",
    );
    let keys: Vec<(&str, u32)> = entries.iter().map(|e| (e.key.as_str(), e.line)).collect();
    assert_eq!(keys, [("one", 3), ("two", 5)]);
}

/// amsmath defers a display's `\label` to the environment's end, so the `\newlabel` line is written at the `\end`
/// (at the `\begin` for an absorbed body). The key's own tokens stay where the `\label` put them.
#[test]
fn a_label_in_a_display_stands_where_the_document_wrote_it() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\usepackage{amsmath}
\begin{document}
Text \label{sec:a} more.
\begin{equation}
  g = h
  \label{eq:b}
\end{equation}
\begin{align}
  c &= d \label{eq:a} \\
  e &= f \label{eq:c}
\end{align}
\end{document}",
    );
    let labels = places(&analysis, OccKind::Label);
    assert_eq!(
        labels,
        [("sec:a".into(), 4, 6), ("eq:b".into(), 7, 10), ("eq:a".into(), 10, 17), ("eq:c".into(), 11, 17)],
        "{labels:?}"
    );
    // The write site stays, as what the key was reached through.
    let written: Vec<(String, Option<u32>)> = analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| o.kind == OccKind::Label && o.span.file == analysis.main_file)
        .map(|o| (o.key.clone(), o.expanded.map(|e| e.line)))
        .collect();
    assert_eq!(
        written,
        [("sec:a".into(), None), ("eq:b".into(), Some(8)), ("eq:a".into(), Some(9)), ("eq:c".into(), Some(9))],
        "{written:?}"
    );
}

/// amsmath reads a display's body as one argument (`\collect@@body#1\end#2`), so the `\end` is a delimiter
/// inside the call the `\begin` started. The delimiter token still stands in the file.
#[test]
fn an_absorbed_body_ends_at_its_own_end() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\usepackage{amsmath}
\begin{document}
\begin{align}
  c &= d \\
  e &= f
\end{align}
\begin{equation}
  g = h
\end{equation}
\end{document}",
    );
    let ends = places(&analysis, OccKind::EndEnvironment);
    assert_eq!(ends, [("align".into(), 7, 1), ("equation".into(), 10, 1), ("document".into(), 11, 1)], "{ends:?}");
    let begins = places(&analysis, OccKind::BeginEnvironment);
    assert_eq!(begins, [("document".into(), 3, 1), ("align".into(), 4, 1), ("equation".into(), 8, 1)], "{begins:?}");
}

/// tex.web § 465: a primitive's text stands where its operand did, so `\string\x` gives one whole name at one span.
/// Counting each pushed a peeked token's position out of the window, so `\begin{document}` was read as a macro body's
/// and attributed to the `\usepackage` before it. hyperref makes enough such text, so it comes last here.
#[test]
fn begin_document_stands_at_its_own_line_after_any_number_of_packages() {
    if !installed() {
        return;
    }
    for packages in [&["hyperref"][..], &["amsmath", "hyperref"][..], &["amsmath", "xcolor", "hyperref"][..]] {
        let loads: String = packages.iter().map(|p| format!("\\usepackage{{{p}}}\n")).collect();
        let source = format!("\\documentclass{{article}}\n{loads}\\begin{{document}}\nx\n\\end{{document}}\n");
        let analysis = analyze(&source);
        let begin: Vec<(String, u32, u32)> = places(&analysis, OccKind::BeginEnvironment);
        assert_eq!(begin, [("document".to_string(), 2 + packages.len() as u32, 1)], "{packages:?}: {begin:?}");
    }
}

/// The window of given-back positions is per file. A file read while the main file's peeked token waits may give back
/// many tokens: `\the\toks0` puts back 70 that stand in `burst.tex`. One shared window pushed the main file's `\begin`
/// out, and a class loaded there (acmart, hyperxmp) was "loaded after `\begin{document}`".
#[test]
fn a_file_read_under_a_peeked_token_keeps_that_token_the_main_file_s() {
    if !installed() {
        return;
    }
    let burst = ["a"; 70].join(" ");
    let preamble = format!(
        "\\documentclass{{article}}\n\\begin{{filecontents}}[overwrite]{{burst.tex}}\n\\toks0{{{burst}}}\\expandafter\\toks\\expandafter0\\expandafter{{\\the\\toks0 b}}\n\\end{{filecontents}}\n\\newcommand\\peek[1][]{{\\input{{burst}}}}\n\\peek\n"
    );
    let begin_line = preamble.lines().count() as u32 + 1;
    let analysis = analyze(&format!("{preamble}\\begin{{document}}\nx\n\\end{{document}}\n"));
    let begin: Vec<(String, u32, u32)> = places(&analysis, OccKind::BeginEnvironment);
    assert_eq!(begin.last(), Some(&("document".to_string(), begin_line, 1)), "{begin:?}");
}

/// BibTeX writes the `.bbl`: its typography is the style's, so no warning stands there. The document's own text still has them.
#[test]
fn a_bbl_file_has_no_findings_of_its_own() {
    if !installed() {
        return;
    }
    let analysis = analyze_in(
        "bbl",
        "\\documentclass{article}\n\\begin{document}\nSee \\cite{a} , e.g. this.\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n",
        &[
            ("refs.bib", "@book{a, title={T}, author={A}}\n"),
            (
                "bbl.bbl",
                "\\begin{thebibliography}{1}\n\\bibitem{a} A. Author , e.g. a title.\n\\end{thebibliography}\n",
            ),
        ],
    );
    let all = satex::linter::lint(&analysis);
    let place = |r: &satex::queries::query::Record| r["file"].as_str().unwrap_or_default().to_string();
    assert!(!all.iter().any(|r| place(r).ends_with(".bbl")), "{all:?}");
    assert!(all.iter().any(|r| place(r).ends_with("bbl.tex")), "{all:?}");
    cleanup("bbl");
}

/// Intuition: a group end restores the categories saved inside it, so `@` stops being a letter where a group
/// that ran `\makeatletter` ends. A group that changed none notes nothing. Pins the group end's letter check
/// (compared as one block, masks only when the categories differ).
#[test]
fn a_group_end_restores_letters_it_changed_only() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        "\\documentclass{article}\n\\begin{document}\n\\begingroup\\makeatletter\\endgroup\nx\n\\begingroup\\catcode`\\@=11 \\begingroup\\endgroup\\endgroup\n\\end{document}\n",
    );
    let main: Vec<(u32, char, bool)> = (analysis.facts.letters.iter())
        // Lines 3 to 5: `\begin` and `\end` flip letters of their own.
        .filter(|(s, ..)| s.file == analysis.main_file && (3..=5).contains(&s.line))
        .map(|(s, c, l)| (s.line, *c, *l))
        .collect();
    assert_eq!(main, [(3, '@', true), (3, '@', false), (5, '@', true), (5, '@', false)], "{main:?}");
}

/// Intuition: hyperref's `\pdfstringdef` decides what a bookmark drops, so the finding names exactly the tokens its
/// `Token not allowed in a PDF string` warnings name, at their heading. Plain text has none. The fix wraps each in
/// `\texorpdfstring`. Pins: no rule told of a bookmark that silently lost the heading's math, and a heading of math
/// alone, which hyperref names at the command, got no fix (2026-12-17).
#[test]
fn a_bookmark_that_drops_heading_tokens_is_reported_with_its_fix() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{hyperref}\n\\begin{document}\n\
                  \\section{The $\\alpha$ case}\n\\section{Plain \\emph{em}}\n\\section{A \\\\ break}\n\
                  \\section{Sub $z$}\n\\section[short $a$]{long $b$}\n\\end{document}\n";
    let analysis = analyze_in("pdfstring", source, &[]);
    let records: Vec<_> =
        satex::linter::lint(&analysis).into_iter().filter(|r| r["code"] == "pdf-string-drops").collect();
    let lines: Vec<u64> = records.iter().filter_map(|r| r["line"].as_u64()).collect();
    assert_eq!(lines, [4, 6, 7, 8], "{records:?}");
    let replacement = |i: usize| records[i]["edits"][0]["replacement"].as_str().unwrap_or_default().to_string();
    assert_eq!(replacement(0), "The \\texorpdfstring{$\\alpha$}{alpha} case");
    assert_eq!(replacement(1), "A \\texorpdfstring{\\\\}{ } break");
    // Math alone: hyperref names the heading, whose bookmark text is the short title when given.
    assert_eq!(replacement(2), "Sub \\texorpdfstring{$z$}{z}");
    assert_eq!(replacement(3), "short \\texorpdfstring{$a$}{a}");
}

/// Intuition: a counter, a label and a citation of one name are told apart by the names their calls build
/// (`c@item`, `r@item`, `b@item`). Bug pinned: beside a counter `item`, a label `item` was taken for the counter's use,
/// so a second `\\label{item}` and a `\\ref` to no label went unreported, and `\\cite{item}` was no citation.
#[test]
fn a_label_is_told_apart_from_a_counter_of_its_name() {
    if !installed() {
        return;
    }
    let kinds = |body: &str| {
        let source = format!(
            "\\documentclass{{article}}\n\\newcounter{{item}}\n\\begin{{document}}\n\\section{{A}}\\label{{other}}\\ref{{other}}\n{body}\\stepcounter{{item}}\n\\end{{document}}\n"
        );
        let analysis = analyze(&source);
        let of = |o: &&satex::analysis::facts::Occurrence| o.key == "item" && o.span.line == 5;
        let mut kinds: Vec<_> = analysis.facts.occurrences.iter().filter(of).map(|o| o.kind.as_str()).collect();
        kinds.sort();
        kinds.dedup();
        (kinds, findings(&analysis, "duplicate-label").len(), findings(&analysis, "undefined-reference").len())
    };
    assert_eq!(kinds("\\label{item}\\ref{item}\\cite{item}"), (vec!["cite", "key-use", "label", "ref"], 0, 0));
    assert_eq!(kinds("\\label{item}\\label{item}"), (vec!["key-use", "label"], 1, 0));
    assert_eq!(kinds("\\ref{item}"), (vec!["key-use", "ref"], 0, 1));
    // A reference left empty is undefined in LaTeX too.
    assert_eq!(kinds("\\ref{}"), (vec!["key-use"], 0, 1));
}

/// Intuition: pdfTeX copies a plain PNG into the PDF, but unpacks and recompresses one with an alpha channel in every build.
/// Only the header decides it, and only a large one costs anything. XeTeX recodes every PNG, so the rule is silent there.
#[test]
fn a_large_png_with_transparency_costs_every_build() {
    if !installed() {
        return;
    }
    let png = |width: u32, color: u8, interlace: u8| {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        b.extend(width.to_be_bytes());
        // at width 3000, over the default `lints.build-cost.pixels`
        b.extend(2000u32.to_be_bytes());
        b.extend([8, color, 0, 0, interlace, 0, 0, 0, 0]);
        b.extend(b"\0\0\0\0IEND\0\0\0\0");
        b
    };
    let dir = crate::support::tmp_root().join(format!("satex-observed-png-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temporary directory");
    let images = [("alpha", 3000, 6, 0), ("plain", 3000, 2, 0), ("laced", 3000, 2, 1), ("small", 300, 6, 0)];
    let mut body = String::new();
    for (name, width, color, interlace) in images {
        std::fs::write(dir.join(format!("{name}.png")), png(width, color, interlace)).expect("write image");
        body += &format!("\\includegraphics[width=3cm]{{{name}}}\n\\includegraphics[width=2cm]{{{name}}}\n");
    }
    let source =
        format!("\\documentclass{{article}}\n\\usepackage{{graphicx}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
    let main = dir.join("main.tex");
    std::fs::write(&main, &source).expect("write document");
    let analysis = Machine::analyze(&source, Some(Path::new(&main)), &crate::support::config());
    let found = findings(&analysis, "transparent-image");
    assert_eq!(found.len(), 2, "once per image, {found:?}");
    assert!(found[0].0.contains("alpha.png (3000 × 2000 pixels) has an alpha channel"), "{found:?}");
    assert!(found[1].0.contains("laced.png (3000 × 2000 pixels) is interlaced"), "{found:?}");
}

/// Intuition: inside `\ifdraft … \fi` a second `\ifdraft` goes the same way, unless something sets the switch in between.
/// What a macro might set counts as set.
#[test]
fn a_switch_tested_inside_its_own_arm_is_redundant() {
    if !installed() {
        return;
    }
    let found = |name: &str, preamble: &str, body: &str| {
        let source = format!(
            "\\documentclass{{article}}\n\\newif\\ifdraft\n\\newif\\ifother\n\\drafttrue\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
        );
        findings(&analyze_in(name, &source, &[]), "repeated-test").len()
    };
    assert_eq!(found("test-nested", "", "\\ifdraft a\\ifdraft b\\else c\\fi\\fi"), 1);
    assert_eq!(found("test-beside", "", "\\ifdraft a\\fi\\ifdraft b\\fi"), 0);
    assert_eq!(found("test-other", "\\othertrue", "\\ifdraft a\\ifother b\\fi\\fi"), 0);
    assert_eq!(found("test-set", "", "\\ifdraft a\\draftfalse\\ifdraft b\\fi\\fi"), 0);
    assert_eq!(found("test-macro", "\\newcommand\\final{\\draftfalse}", "\\ifdraft a\\final\\ifdraft b\\fi\\fi"), 0);
    assert_eq!(found("test-let", "", "\\ifdraft a\\let\\ifdraft\\iffalse\\ifdraft b\\fi\\fi"), 0);
}

/// Intuition: a recursion's inner test runs once per round. A switch set after some rounds, directly, via a macro
/// redefined on the way, or by `\let`, makes the test go both ways, so it is not redundant. The rounds may be unknown.
#[test]
fn a_switch_a_recursion_sets_after_some_rounds_is_tested_again_rightly() {
    let found = |name: &str, count: &str, setter: &str, body: &str| {
        let source = format!(
            "\\documentclass{{article}}\n\\newif\\ifgo \\gotrue\n\\newcount\\n \\n={count}\n\\def\\hook{{}}\n\\def\\rec{{{body}\n  \\advance\\n -1 \\ifnum\\n=2 {setter}\\fi\n  \\ifnum\\n>0 \\expandafter\\rec\\fi \\fi}}\n\\begin{{document}}\n\\rec\n\\end{{document}}\n"
        );
        findings(&analyze_in(name, &source, &[]), "repeated-test").len()
    };
    let hooked = "\\ifgo \\hook \\ifgo [\\the\\n]\\else stop\\fi";
    for count in ["6", "\\pdfuniformdeviate 40"] {
        assert_eq!(found("rec-def", count, "\\def\\hook{\\gofalse}", hooked), 0, "{count}");
        assert_eq!(found("rec-let", count, "\\let\\hook\\gofalse", hooked), 0, "{count}");
        assert_eq!(
            found("rec-set", count, "", "\\ifgo \\ifnum\\n=3 \\gofalse\\fi \\ifgo [\\the\\n]\\else stop\\fi"),
            0
        );
        assert_eq!(found("rec-nested", count, "", "\\ifgo \\ifgo [\\the\\n]\\else stop\\fi"), 1, "{count}");
    }
}

/// Intuition: an environment begins with each `\begin`, also right inside one of its own name, and a group that only
/// sets the name again begins none. Bug pinned: the kernel's name for the environment did not change there, so a list
/// in a list was no fact of the run, and the fix that turns the outer one into an `enumerate` was called safe.
#[test]
fn an_environment_inside_one_of_its_name_is_seen() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\makeatletter\n\
        \\newcommand\\again{\\setbox0\\hbox\\bgroup\\edef\\@currenvir{\\@currenvir}\\egroup}\n\\makeatother\n\\begin{document}\n\
        \\begin{itemize}\n\\item \\again\n\\begin{itemize}\n\\item \\begingroup x\\endgroup\n\\end{itemize}\n\\end{itemize}\n\
        \\end{document}\n";
    let analysis = analyze_in("nested-same", source, &[]);
    let lines = |kind| {
        let of = keys(&analysis, kind).into_iter().filter(|(key, _)| key == "itemize");
        of.map(|(_, line)| line).collect::<Vec<_>>()
    };
    assert_eq!(lines(OccKind::BeginEnvironment), [6, 8]);
    assert_eq!(lines(OccKind::EndEnvironment), [10, 11]);
}
