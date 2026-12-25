//! Cross-references and author names typed by hand.

use satex::analysis::machine::Machine;
use satex::project::config::{Config, Load};
use satex::queries::query::Record;

/// The findings of `code` on `body` after `\documentclass{article}`, with `refs.bib` beside it.
/// Empty without a TeX installation.
fn records(name: &str, body: &str, bib: &str, code: &str) -> Vec<Record> {
    records_in("article", name, body, bib, code)
}

/// [`records`] under the class `class`.
fn records_in(class: &str, name: &str, body: &str, bib: &str, code: &str) -> Vec<Record> {
    if !crate::support::installed() {
        return Vec::new();
    }
    let dir = crate::support::tmp_root().join(format!("satex-xref-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("doc.tex");
    let source = format!("\\documentclass{{{class}}}\n{body}");
    std::fs::write(&path, &source).unwrap();
    std::fs::write(dir.join("refs.bib"), bib).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(&source, Some(&path), &cfg);
    let out = satex::linter::lint(&analysis).into_iter().filter(|r| r["code"] == code).collect();
    let _ = std::fs::remove_dir_all(&dir);
    out
}

fn replacements(found: &[Record]) -> Vec<String> {
    found
        .iter()
        .flat_map(|r| r.get("edits").and_then(|e| e.as_array()).cloned().unwrap_or_default())
        .filter_map(|e| e["replacement"].as_str().map(str::to_string))
        .collect()
}

const BIB: &str = "@book{knuth84, author = {Donald E. Knuth}, title = {The TeXbook}, year = 1984}\n\
                   @book{kp81, author = {Knuth, Donald E. and Plass, Michael F.}, title = {Breaking}, year = 1981}\n";

#[test]
fn a_typed_section_number_names_its_label() {
    let body = "\\begin{document}\n\\section{A}\\label{sec:a}\nSee Section 1 and Sec.~1 here.\n\
                \\begin{equation}x\\label{eq:x}\\end{equation}\nBy Eq. (1) and Table 9.\n\
                \\appendix\n\\section{B}\\label{app:b}\nIn Appendix A.\n\\end{document}\n";
    let found = records("typed", body, "", "hand-written-reference");
    // A kernel without `\@currentcounter` (TeX Live 2019) and without anchors in `\newlabel`
    // names no label's counter, so no number is known to be a section's.
    if !crate::support::kernel_has("\\@currentcounter") {
        return;
    }
    // the fix writes `\Cref` after a capital word and loads cleveref, which prints the word itself
    let (loads, calls): (Vec<String>, Vec<String>) =
        replacements(&found).into_iter().partition(|r| r.contains("usepackage"));
    assert_eq!(calls, [r"\Cref{sec:a}", r"\Cref{sec:a}", r"\Cref{eq:x}", r"\Cref{app:b}"], "{found:?}");
    assert!(loads.len() == 4 && loads.iter().all(|l| l.contains(r"\usepackage{cleveref}")), "{loads:?}");
    // `Table 9`: the document labels no table, so nothing could be referred to.
    assert_eq!(found.len(), 4, "{found:?}");
}

#[test]
fn a_typed_number_becomes_a_cleveref_reference() {
    let body = "\\usepackage{amsmath}\n\\usepackage{hyperref}\n\\begin{document}\n\\section{A}\\label{sec:a}\n\
                \\begin{figure}\\caption{c}\\label{fig:f}\\end{figure}\nSee Figure 1 and Section 4.\n\\end{document}\n";
    let found = records("autoref", body, "", "hand-written-reference");
    if !crate::support::installed() {
        return;
    }
    // with hyperref loaded, cleveref still names the figure: loaded after it
    let calls: Vec<String> = replacements(&found).into_iter().filter(|r| !r.contains("usepackage")).collect();
    assert_eq!(calls, [r"\Cref{fig:f}"], "{found:?}");
    // No label prints 4: the finding asks for one.
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn a_number_set_by_ref_or_kept_out_of_prose_is_not_typed() {
    let body = "\\begin{document}\n\\section{A}\\label{sec:a}\nSection~\\ref{sec:a}, \\verb|Section 1|,\n\
                $\\mathrm{Section}\\ 1$ % Section 1\n\\end{document}\n";
    assert!(records("untyped", body, "", "hand-written-reference").is_empty());
}

#[test]
fn an_author_typed_before_a_citation_is_fixed() {
    let body = "\\usepackage{natbib}\n\\begin{document}\nAs Knuth \\cite{knuth84} and Knuth and Plass~[\\cite{kp81}] say.\n\
                \\bibliographystyle{plainnat}\n\\bibliography{refs}\n\\end{document}\n";
    let found = records("author", body, BIB, "hand-written-author");
    if !crate::support::installed() {
        return;
    }
    assert_eq!(replacements(&found), [r"\citet{knuth84}", r"\citet{kp81}"], "{found:?}");
}

#[test]
fn a_citation_without_its_author_or_without_natbib_is_left_alone() {
    let cited = "\\begin{document}\nAs Plass \\cite{knuth84} and $Knuth$ \\cite{knuth84} say.\n\
                 \\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n";
    assert!(
        records("other-author", &format!("\\usepackage{{natbib}}\n{cited}"), BIB, "hand-written-author").is_empty()
    );
    let plain = "\\begin{document}\nAs Knuth \\cite{knuth84} says.\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n";
    assert!(records("no-natbib", plain, BIB, "hand-written-author").is_empty());
}

#[test]
fn a_space_before_a_wrapper_of_ref_is_reported() {
    let body = "\\newcommand\\secref[1]{\\ref{#1}}\n\\newcommand\\Secref[1]{Section~\\ref{#1}}\n\\begin{document}\n\
                \\section{A}\\label{a}\nSection \\secref{a} and see \\Secref{a}.\n\\end{document}\n";
    let found = records("wrapper", body, "", "missing-nonbreaking-space");
    if !crate::support::installed() {
        return;
    }
    let columns: Vec<_> = found.iter().map(|r| r["col"].clone()).collect();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(replacements(&found), ["~"], "{columns:?}");
}

const TASK: &str = "\\usepackage{amsthm}\n\\usepackage{cleveref}\n\\newcounter{task}\n\\newtheorem{claim}{Claim}\n";

/// The `undefined-cref-format` findings: severity, line and fix edits.
fn cref_findings(name: &str, preamble: &str, text: &str) -> Vec<(String, u64, Vec<String>)> {
    let body = format!(
        "{TASK}{preamble}\\begin{{document}}\n\\refstepcounter{{task}}\\label{{t:a}}\n\
         \\begin{{claim}}\\label{{c:a}}x\\end{{claim}}\\begin{{claim}}\\label{{c:b}}y\\end{{claim}}\n\
         \\begin{{figure}}\\caption{{c}}\\label{{f:a}}\\end{{figure}}\n\
         \\begin{{equation}}x\\label{{e:a}}\\end{{equation}}\n{text}\n\\end{{document}}\n"
    );
    records(name, &body, "", "undefined-cref-format")
        .iter()
        .map(|r| {
            let severity = r["severity"].as_str().unwrap_or_default().to_string();
            (severity, r["line"].as_u64().unwrap_or_default(), replacements(std::slice::from_ref(r)))
        })
        .collect()
}

/// The line `text` starts on in [`cref_findings`]'s document.
fn text_line(preamble: &str) -> u64 {
    // + 6: `\begin{document}`, the four label lines of [`cref_findings`], then `text`
    (format!("\\documentclass{{article}}\n{TASK}{preamble}").lines().count() + 6) as u64
}

#[test]
fn a_reference_to_an_unnamed_counter_asks_for_crefname_once() {
    let found = cref_findings("cref-task", "", "See \\cref{t:a}, \\Cref{t:a} and \\cref{t:a}.");
    if !crate::support::installed() {
        return;
    }
    // a line of its own at the next line's start ([`satex::linter::fix::Edits::insert_after_load`])
    let fix = vec!["\\crefname{task}{task}{tasks}\n".to_string()];
    assert_eq!(found, [("warning".to_string(), text_line(""), fix)]);
}

#[test]
fn a_theorem_range_without_crefname_asks_for_it() {
    // cleveref names a theorem from its heading, but makes no range format.
    let found = cref_findings("cref-claim", "", "See \\cref{c:a}.\n\\crefrange{c:a}{c:b}.");
    if !crate::support::installed() {
        return;
    }
    // a line of its own at the next line's start ([`satex::linter::fix::Edits::insert_after_load`])
    let fix = vec!["\\crefname{claim}{claim}{claims}\n".to_string()];
    assert_eq!(found, [("warning".to_string(), text_line("") + 1, fix)]);
}

#[test]
fn named_and_built_in_types_need_no_crefname() {
    let preamble = "\\crefname{task}{task}{tasks}\n\\crefname{claim}{claim}{claims}\n";
    let text = "\\cref{t:a}, \\Cref{c:a}, \\crefrange{c:a}{c:b}, \\cref{f:a}, \\cref{e:a}, \\ref{t:a}.";
    assert!(cref_findings("cref-named", preamble, text).is_empty());
}

#[test]
fn a_reference_made_on_some_paths_only_is_a_hint() {
    let found = cref_findings("cref-path", "", "\\ifnum\\pdfuniformdeviate 2=0 \\cref{t:a}\\fi");
    if !crate::support::installed() {
        return;
    }
    assert_eq!(found.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["hint"], "{found:?}");
}

#[test]
fn a_name_given_on_some_paths_only_is_never_a_warning() {
    let preamble = "\\ifnum\\pdfuniformdeviate 2=0 \\crefname{task}{task}{tasks}\\fi\n";
    let found = cref_findings("cref-maybe", preamble, "See \\cref{t:a}.");
    assert!(found.iter().all(|f| f.0 == "hint"), "{found:?}");
}

/// The edits of `hand-written-reference` on a document with these lists.
fn item_fixes(name: &str, preamble: &str, lists: &str, text: &str) -> Vec<String> {
    let body = format!("{preamble}\\begin{{document}}\n{lists}\n{text}\n\\end{{document}}\n");
    replacements(&records(name, &body, "", "hand-written-reference"))
}

#[test]
fn a_typed_item_number_labels_the_item() {
    let lists = "\\begin{enumerate}\n\\item a\n\\item b\n\\end{enumerate}";
    let found = item_fixes("item-plain", "\\usepackage{cleveref}\n", lists, "See item 2.");
    if !crate::support::installed() {
        return;
    }
    assert_eq!(found, [r"\label{item:2}", r"\cref{item:2}"]);
}

#[test]
fn an_inline_list_item_is_labelled_too() {
    let lists = "\\begin{enumerate*}[label=(\\alph*)]\n\\item a \\item b\n\\end{enumerate*}";
    let found =
        item_fixes("item-inline", "\\usepackage[inline]{enumitem}\n\\usepackage{cleveref}\n", lists, "In item (b).");
    if !crate::support::installed() {
        return;
    }
    assert_eq!(found, [r"\label{item:b}", r"\cref{item:b}"]);
}

#[test]
fn a_label_format_gives_its_own_word() {
    let lists = "\\begin{enumerate}[label=Step~\\arabic*]\n\\item a\n\\item b\n\\end{enumerate}";
    let found = item_fixes("item-step", "\\usepackage{enumitem}\n", lists, "Then step 2 follows.");
    if !crate::support::installed() {
        return;
    }
    assert_eq!(found, [r"\label{item:step2}", r"\ref{item:step2}"]);
}

/// Intuition: a robust hard space in the item's number (`\protect\nobreakspace␣` after
/// `\protected@edef`, what `~` leaves before LaTeX made it `\protected`) prints as `~` does.
/// Bug: on TeX Live 2022 the label read `Stepprotectnobreakspace 2`, so no word was found.
#[test]
fn a_robust_hard_space_in_the_label_is_a_space() {
    let preamble = "\\renewcommand\\theenumi{Step\\nobreakspace\\arabic{enumi}}\n";
    let lists = "\\begin{enumerate}\n\\item a\n\\item b\n\\end{enumerate}";
    let found = item_fixes("item-robust", preamble, lists, "Then step 2 follows.");
    if !crate::support::installed() {
        return;
    }
    assert_eq!(found, [r"\label{item:step2}", r"\ref{item:step2}"]);
}

#[test]
fn a_nested_item_number_names_both_levels() {
    let lists = "\\begin{enumerate}\n\\item a\n\\item b\n\\begin{enumerate}\n\\item c\n\\item d\n\\end{enumerate}\n\\end{enumerate}";
    let found = item_fixes("item-nested", "\\usepackage{cleveref}\n", lists, "See item 2b.");
    if !crate::support::installed() {
        return;
    }
    assert_eq!(found, [r"\label{item:2b}", r"\cref{item:2b}"]);
}

#[test]
fn a_number_no_item_prints_or_an_item_with_its_own_label_is_left_alone() {
    let lists = "\\begin{enumerate}[label=Step~\\arabic*]\n\\item a\n\\item[x] b\n\\end{enumerate}\n\
                 \\begin{enumerate}\n\\item c\\label{it:c}\n\\end{enumerate}";
    let text = "See step 3, item 7 and in 1.) here.";
    let found = item_fixes("item-none", "\\usepackage{enumitem}\n\\usepackage{cleveref}\n", lists, text);
    assert!(found.is_empty(), "{found:?}");
}

/// Intuition: an index finds the one label printing a typed mention's number, so mentions cost no scan
/// of every label. Bug: that scan per mention made the rule quadratic (12000 mentions, 25 s).
#[test]
fn many_typed_numbers_each_find_their_own_target() {
    const N: usize = 30;
    let sections: String = (1..=N).map(|k| format!("\\section{{S{k}}}\\label{{s{k}}}\n")).collect();
    let items: String = (1..=N).map(|k| format!("\\item i{k}\n")).collect();
    let labelled = "\\begin{enumerate}[label=Step~\\arabic*]\n\\item z\\label{it:z}\n\\end{enumerate}";
    let lists = format!("{sections}\\begin{{enumerate}}\n{items}\\end{{enumerate}}\n{labelled}");
    let text: String = (1..=N).map(|k| format!("\n\nAs Section {k} shows, item {k} and step 1 do.")).collect();
    let found = item_fixes("item-many", "\\usepackage{enumitem}\n\\usepackage{cleveref}\n", &lists, &text);
    if !crate::support::installed() || !crate::support::kernel_has("\\@currentcounter") {
        return;
    }
    let want: Vec<String> = (1..=N)
        .flat_map(|k| [format!("\\Cref{{s{k}}}"), format!("\\label{{item:{k}}}"), format!("\\cref{{item:{k}}}")])
        .collect();
    let mut found = found;
    found.sort();
    let mut want = want;
    want.sort();
    assert_eq!(found, want);
}

const ETAL: &str =
    "@article{lps20, author = {Lamport, Leslie and Plass, Michael and Spivak, Michael}, title = {T}, year = 2020}\n";

#[test]
fn an_et_al_author_becomes_the_citation_of_the_loaded_package() {
    let tail = "\\begin{document}\nAs Lamport et al.~\\cite{lps20} say.\n";
    let natbib = format!(
        "\\usepackage{{natbib}}\n{tail}\\bibliographystyle{{plainnat}}\n\\bibliography{{refs}}\n\\end{{document}}\n"
    );
    let biblatex = format!(
        "\\usepackage{{biblatex}}\n\\addbibresource{{refs.bib}}\n{tail}\\printbibliography\n\\end{{document}}\n"
    );
    let natbib = records("etal-natbib", &natbib, ETAL, "hand-written-author");
    let biblatex = records("etal-biblatex", &biblatex, ETAL, "hand-written-author");
    if !crate::support::installed() {
        return;
    }
    assert_eq!(replacements(&natbib), [r"\citet{lps20}"], "{natbib:?}");
    assert_eq!(replacements(&biblatex), [r"\textcite{lps20}"], "{biblatex:?}");
}

/// A cite in a caption after a non-ASCII word: the author check sliced the line before checking for the
/// backslash, split the `ä`, and panicked, so a thesis lost every finding, its missing-file one too.
#[test]
fn a_cite_after_a_non_ascii_word_in_a_caption_does_not_stop_the_lint() {
    let body = "\\usepackage[T1]{fontenc}\n\\usepackage[backend=bibtex]{biblatex}\n\\addbibresource{refs.bib}\n\\begin{document}\n\
                \\begin{figure}\n\\caption[Short]{Text by Hä~\\cite{Häk20} and more.}\n\\end{figure}\n\
                \\printbibliography\n\\end{document}\n";
    let bib = "@article{Häk20, author = {Häk, Ada}, title = {T}, year = 2020}\n";
    records("etal-umlaut", body, bib, "hand-written-author");
}

#[test]
fn an_et_al_author_the_entry_does_not_start_with_gets_a_hint() {
    let body = "\\usepackage{natbib}\n\\begin{document}\nAs Plass et al.~\\cite{lps20} and Knuth et al. \\cite{knuth84} say.\n\
                \\bibliographystyle{plainnat}\n\\bibliography{refs}\n\\end{document}\n";
    let found = records("etal-other", body, &format!("{BIB}{ETAL}"), "hand-written-author");
    if !crate::support::installed() {
        return;
    }
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(replacements(&found).is_empty(), "{found:?}");
}

#[test]
fn et_al_spelled_another_way_is_fixed() {
    let body = "\\begin{document}\nBy Lamport et. al. and Plass et.al. and Knuth et~al and Spivak et alii, and Lamport et al. [3].\n\\end{document}\n";
    let found = records("etal-spelling", body, "", "et-al");
    if !crate::support::installed() {
        return;
    }
    assert_eq!(replacements(&found), ["et al.", "et al.", "et~al.", "et al."], "{found:?}");
    // `[3]` gets a hint without an edit.
    assert_eq!(found.len(), 5, "{found:?}");
}

/// Intuition: a lint judges what the run made. `et~al\adddot` is a style's way to print the
/// period, so the run reads `et al.`, and a definition's body is no prose at all. Bug pinned:
/// the source text `et~al` was judged and its fix would have doubled the dot.
#[test]
fn et_al_whose_period_a_macro_makes_or_that_is_a_definition_is_not_reported() {
    let body = "\\newcommand\\adddot{.}\n\\def\\andothers{et~al\\adddot}\n\\begin{document}\nBy Foo et~al\\adddot{} and \\andothers{} here.\n\\end{document}\n";
    assert!(records("etal-macro", body, "", "et-al").is_empty());
}

#[test]
fn et_al_in_math_verbatim_or_a_comment_is_not_read() {
    let body = "\\begin{document}\nBy Lamport et al. here, $et. al$, \\verb|et. al.| % et. al.\n\
                and petal, set alike, et all.\n\\end{document}\n";
    assert!(records("etal-quiet", body, "", "et-al").is_empty());
}

#[test]
fn et_al_before_a_lowercase_word_wants_a_word_space_unless_frenchspacing() {
    let body = "\\begin{document}\nLamport et al. and Plass et al. Then more.\n\\end{document}\n";
    let found = records("etal-space", body, "", "sentence-spacing");
    let french = records("etal-french", &format!("\\frenchspacing\n{body}"), "", "sentence-spacing");
    if !crate::support::installed() {
        return;
    }
    assert_eq!(replacements(&found), [r"\ "], "{found:?}");
    assert!(french.is_empty(), "{french:?}");
}

/// `\citeauthor` and `\textcite` print words of the sentence, a name: a line
/// may break before them, so no tie is asked for. A bare `\cite` still gets one.
#[test]
fn no_tie_before_a_citation_that_prints_a_name() {
    let body = "\\usepackage{biblatex}\n\\addbibresource{refs.bib}\n\\begin{document}\n\
                As described by \\citeauthor{knuth84}~\\cite{knuth84} and by \\textcite{kp81}, see \\cite{kp81}.\n\
                \\end{document}\n";
    let found = records("naming-cite", body, BIB, "missing-nonbreaking-space");
    if !crate::support::installed() {
        return;
    }
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(replacements(&found), ["~"]);
}

/// biber predefines the month constants as BibTeX's styles do; with biblatex
/// the `.aux` names `biblatex.bst`, which defines none, so `jun` was reported.
#[test]
fn biblatex_knows_the_month_constants() {
    let bib = "@article{koop17, author = {A. Koop}, title = {T}, journal = {J}, year = {2017}, month = jun}\n";
    let body = "\\usepackage{biblatex}\n\\addbibresource{refs.bib}\n\\begin{document}\n\\cite{koop17}\n\\printbibliography\n\\end{document}\n";
    let found = records("months", body, bib, "undefined-bibliography-string");
    assert!(found.is_empty(), "{found:?}");
}

/// Intuition: cleveref's `\\cref` reads the name `\\r@⟨key⟩@cref` its `\\label` declared, from the same
/// document key, so the read is a use of that key with or without hyperref, for every form (`\\Cref`,
/// `\\crefrange`, `\\labelcref`, lists). Soundness: `unused-label` must never call a used label unused,
/// since its fix deletes the label. Bug pinned: without hyperref the package-made suffix `@cref` was
/// folded into the key, and a list `f,g` was one part, so no read matched and S050 fired on referenced
/// labels.
#[test]
fn a_label_used_only_by_cleveref_is_not_unused() {
    let keys = ["a", "b", "c", "d", "e", "f", "g"];
    let labels: String = keys.iter().map(|k| format!("\\section{{{k}}}\\label{{{k}}}\n")).collect();
    let uses = "\\Cref{a}, \\cref{b}, \\crefrange{c}{d}, \\labelcref{e}, \\cref{f,g}.";
    for hyperref in ["", "\\usepackage{hyperref}\n"] {
        let body =
            format!("{hyperref}\\usepackage{{cleveref}}\n\\begin{{document}}\n{labels}{uses}\n\\end{{document}}\n");
        let found = records(&format!("unused-cref{}", hyperref.len()), &body, "", "unused-label");
        let found: Vec<_> = found.iter().map(|r| r["message"].to_string()).collect();
        assert!(found.is_empty(), "{hyperref}: {found:?}");
    }
}

/// Intuition: a command that looks ahead (`\\futurelet`) before it cites is one call per place, so each
/// place is a citation. Bug pinned: the command run after the look counted as one read, so two calls
/// looked like one and the second citation was missing (user 2026-12-15, a footnote-citation command).
#[test]
fn a_command_that_looks_ahead_cites_at_each_call() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\makeatletter\n\
                  \\newcommand\\cf[1]{\\def\\cf@keys{#1}\\futurelet\\cf@next\\cf@peek}\n\
                  \\def\\cf@peek{\\ifx\\cf@next,\\expandafter\\cf@over\\else\\expandafter\\cf@marks\\fi}\n\
                  \\def\\cf@over#1{#1\\cf@marks}\n\
                  \\def\\cf@marks{\\expandafter\\cite\\expandafter{\\cf@keys}}\n\\makeatother\n\
                  \\begin{document}\nOne\\cf{k84}, two\\cf{k84} three\\cf{k84}.\n\
                  \\begin{thebibliography}{9}\\bibitem{k84} K.\\end{thebibliography}\n\\end{document}\n";
    let line = source.lines().find(|l| l.starts_with("One\\cf")).unwrap();
    let calls: Vec<usize> = line.match_indices("\\cf").map(|(i, _)| i + 1).collect();
    let analysis = Machine::analyze(source, None, &crate::support::config());
    let cites: Vec<usize> = satex::queries::query::occurrences_of(&analysis, |k| k.as_str() == "cite")
        .iter()
        .map(|r| r["col"].as_u64().unwrap() as usize)
        .collect();
    assert_eq!(cites, calls, "{line}");
}

/// Intuition: `\label` records `\@currentlabel`, which a float empties until its `\caption`, so a
/// `\label` before the caption gets an empty number: `\ref` prints nothing, and the label is of no
/// kind, whatever counter a previous float stepped. Checked over figure and table, alone or after
/// another float, with and without hyperref, against a `\label` after the caption and one only
/// `\pageref` reads. Bug pinned: satex said nothing about the empty `\ref`, and after a table it
/// claimed `Figure~\ref{fig:a}` named a table.
#[test]
fn a_label_before_the_caption_has_no_number() {
    let mut n = 0;
    for float in ["figure", "table"] {
        for before in ["", "\\begin{table}\\caption{T}\\label{tab:t}\\end{table}\n"] {
            for package in ["", "\\usepackage{hyperref}\n"] {
                n += 1;
                let kind = if float == "figure" { "Figure" } else { "Table" };
                let body = format!(
                    "{package}\\begin{{document}}\n{before}\
                     \\begin{{{float}}}\\label{{x:a}}\\caption{{A}}\\end{{{float}}}\n\
                     \\begin{{{float}}}\\caption{{B}}\\label{{x:b}}\\end{{{float}}}\n\
                     \\begin{{{float}}}\\label{{x:c}}\\caption{{C}}\\end{{{float}}}\n\
                     {kind}~\\ref{{x:a}} and {kind}~\\ref{{x:b}}, page \\pageref{{x:c}}.\n\\end{{document}}\n"
                );
                let found = records(&format!("unnumbered{n}"), &body, "", "unnumbered-label");
                if !crate::support::installed() {
                    return;
                }
                let at: Vec<String> = found.iter().map(|r| r["message"].to_string()).collect();
                assert!(at.len() == 1 && at[0].contains("x:a"), "{float} {before:?} {package:?}: {at:#?}");
                let mismatch = records(&format!("mismatch{n}"), &body, "", "reference-name-mismatch");
                assert!(mismatch.is_empty(), "{float} {before:?} {package:?}: {mismatch:#?}");
            }
        }
    }
}

/// Intuition: `\label` takes the number of the last `\refstepcounter` of its group, so beside a thing numbered
/// elsewhere it records the section's, and TeX says nothing (latex.ltx, `\@currentlabel`: local, where hyperref's
/// anchor is global). Each row stands after `\section{A}\section{B}`, `!` marks one that is right. Read off the
/// `.aux` of pdflatex: the wrong ones have the number 2. Bug pinned: only an empty number was reported, and after
/// `\end{figure}` the label counted as the figure's.
#[test]
fn a_label_that_records_the_number_of_another_thing() {
    if !crate::support::kernel_has("\\@currentcounter") {
        return;
    }
    let caption = "\\begin{figure}\\label{x}\\caption{C}\\end{figure}";
    let rows = [
        ("before the caption", caption, "Figure~\\ref{x}", "of the figure"),
        ("!after the caption", "\\begin{figure}\\caption{C}\\label{x}\\end{figure}", "Figure~\\ref{x}", ""),
        ("!in the caption", "\\begin{figure}\\caption{C\\label{x}}\\end{figure}", "Figure~\\ref{x}", ""),
        ("after the float", "\\begin{figure}\\caption{C}\\end{figure}\n\\label{x}", "Figure~\\ref{x}", "of the figure"),
        // the author says which number is meant, and typed text between them breaks the tie
        ("!meant", "\\begin{figure}\\caption{C}\\end{figure}\n\\label{x}", "Section~\\ref{x}", ""),
        ("!text between", "\\begin{figure}\\caption{C}\\end{figure}\nText.\\label{x}", "\\ref{x}", ""),
        ("after a theorem", "\\begin{lem}T\\end{lem}\\label{x}", "Lemma~\\ref{x}", "of the lem"),
        ("!in a theorem", "\\begin{lem}\\label{x}T\\begin{center}y\\end{center}\\end{lem}", "Lemma~\\ref{x}", ""),
        ("after a footnote", "Text\\footnote{F}\\label{x}.", "note~\\ref{x}", "of the footnote"),
        ("a stepped counter", "\\trial\\label{x}", "trial~\\ref{x}", "of the trial"),
        ("!a counter set", "\\setcounter{trial}{4}\\label{x}\\thetrial", "part~\\ref{x}", ""),
        ("a group", "{\\refstepcounter{trial}Trial \\thetrial.}\\label{x}", "trial~\\ref{x}", "of the trial"),
        ("!the same group", "\\refstepcounter{trial}Trial \\thetrial.\\label{x}", "trial~\\ref{x}", ""),
        ("an item", "\\begin{itemize}\\item T\\label{x}\\end{itemize}", "tip~\\ref{x}", "of its `\\item`"),
        ("!a numbered item", "\\begin{enumerate}\\item T\\label{x}\\end{enumerate}", "step~\\ref{x}", ""),
        ("a formula", "\\begin{equation*}y\\label{x}\\end{equation*}", "\\eqref{x}", "of its formula"),
        ("!a tagged formula", "\\begin{equation*}y\\tag{2}\\label{x}\\end{equation*}", "\\eqref{x}", ""),
        ("!inside a row", "\\begin{align}\\begin{split}y&=z\\label{x}\\end{split}\\end{align}", "\\eqref{x}", ""),
        ("a starred heading", "\\section*{P}\\label{x}", "Section~\\ref{x}", "of the starred heading"),
        // `see 2` for a part of section 2 is what the author can have wanted
        ("!a starred part", "\\subsection*{P}\\label{x}", "Section~\\ref{x}", ""),
        ("!a text of its own", "\\makeatletter\\def\\@currentlabel{H}\\makeatother\\label{x}", "\\ref{x}", ""),
        ("!only the page", caption, "page~\\pageref{x}", ""),
    ];
    for (n, package) in ["", "\\usepackage{hyperref}\n"].iter().enumerate() {
        for (k, (case, text, reference, thing)) in rows.iter().enumerate() {
            let body = format!(
                "\\usepackage{{amsmath}}\n{package}\\newtheorem{{lem}}{{Lemma}}\\newcounter{{trial}}\n\
                 \\newcommand\\trial{{\\stepcounter{{trial}}Trial \\thetrial.}}\n\\begin{{document}}\n\
                 \\section{{A}}\\section{{B}}\nText.\n\n{text}\n\nSee {reference}.\n\\end{{document}}\n"
            );
            let name = format!("placed{n}-{k}");
            let found = records(&name, &body, "", "unnumbered-label");
            let said: Vec<&str> = found.iter().filter_map(|r| r["message"].as_str()).collect();
            match case.strip_prefix('!') {
                Some(case) => assert!(said.is_empty(), "{case} {package:?}: {said:#?}"),
                None => {
                    let right = said.len() == 1 && said[0].contains("of a section") && said[0].contains(thing);
                    assert!(right && said[0].contains("`2`"), "{case} {package:?}: {said:#?}");
                    // one finding for the cause, none for the word the reference has right
                    let mismatch = records(&name, &body, "", "reference-name-mismatch");
                    assert!(mismatch.is_empty(), "{case} {package:?}: {mismatch:#?}");
                }
            }
        }
    }
}

/// Intuition: a macro that puts its `\label` before its `\caption` is wrong once, in its body, however often it is
/// called and whatever key each call gives. Bug pinned: the key's text took the place of the body's `\label`, so each
/// call was a finding.
#[test]
fn a_label_before_the_caption_in_a_macro_is_said_in_the_macro() {
    let body = "\\newcommand\\fig[2]{\\begin{figure}\\label{#2}\\caption{#1}\\end{figure}}\n\\begin{document}\n\
                \\fig{A}{x}\n\\fig{B}{y}\nFigure~\\ref{x} and Figure~\\ref{y}.\n\\end{document}\n";
    let found = records("label-in-macro", body, "", "unnumbered-label");
    if crate::support::installed() {
        let calls = found.first().and_then(|f| f["related"].as_array()).map_or(0, Vec::len);
        assert_eq!((found.len(), calls), (1, 2), "{found:#?}");
        assert_eq!(found[0]["line"], 2, "{found:#?}");
    }
}

/// Intuition: beamer reads a frame as an argument, so what its figure steps stands at the frame's `\begin`, right
/// before the frame's own label. Doubt pinned: that label is no label "after the figure".
#[test]
fn a_label_that_opens_a_frame_stands_after_nothing() {
    let body = "\\begin{document}\n\\section{A}\n\\begin{frame}{T}\\label{x}\n\\begin{figure}\\caption{C}\\label{y}\\end{figure}\n\
                See~\\ref{x} and~\\ref{y}.\n\\end{frame}\n\\end{document}\n";
    let said = |name, body: &str| {
        let found = records_in("beamer", name, body, "", "unnumbered-label");
        found.iter().filter_map(|r| r["message"].as_str().map(str::to_string)).collect::<Vec<_>>()
    };
    // the rule reads this class: a label before anything is numbered records an empty number
    let early = "\\begin{document}\n\\label{w}\n\\begin{frame}{T}See~\\ref{w}.\\end{frame}\n\\end{document}\n";
    assert!(!said("frame-label-early", early).is_empty(), "the rule says nothing at all");
    let said = said("frame-label", body);
    assert!(said.is_empty(), "{said:#?}");
}

/// Intuition: the caption package puts a command in the place of the number until `\caption` runs, so `\ref` prints
/// `??` (caption.sty, `\caption@undefinedlabel`). Bug pinned: the record was no empty text, so nothing was said.
#[test]
fn a_label_before_the_caption_under_the_caption_package() {
    let body = "\\usepackage{caption}\n\\begin{document}\n\\section{A}\n\\begin{figure}\\label{x}\\caption{C}\\end{figure}\n\
                \\begin{figure}\\caption{D}\\label{y}\\end{figure}\nFigure~\\ref{x} and Figure~\\ref{y}.\n\\end{document}\n";
    if crate::support::installed() {
        assert_eq!(keys("caption-package", body, "unnumbered-label"), ["x"]);
    }
}

/// Intuition: a reference's finding says what the run did with the typed `\label`. amsmath drops
/// one in `align*`, so the reference is undefined, and the reason is what the run defines, not
/// what the text holds. `gather*` keeps it with an empty number, so `\eqref` prints `()`. Bug
/// pinned: the first said "no `\label{eq:a}` anywhere in the document" beside the typed label,
/// the second said nothing.
#[test]
fn a_label_in_a_starred_display_is_said_for_what_it_is() {
    for (env, code, said) in
        [("align*", "undefined-reference", "defines no label `eq:a`"), ("gather*", "unnumbered-label", "empty number")]
    {
        let body = format!(
            "\\usepackage{{amsmath}}\n\\begin{{document}}\n\\begin{{{env}}}a=b\\label{{eq:a}}\\end{{{env}}}\nSee \\eqref{{eq:a}}.\n\\end{{document}}\n"
        );
        let found = records(&format!("starred-{}", env.trim_end_matches('*')), &body, "", code);
        if !crate::support::installed() {
            return;
        }
        let got: Vec<String> = found.iter().map(|r| r["message"].to_string()).collect();
        assert!(got.len() == 1 && got[0].contains(said), "{env}: {got:#?}");
    }
}

/// Intuition: `Appendix~\ref{x}` is right only for a unit numbered after the body restyled its
/// numbers (`\appendix`, the `appendices` environment), which the run records at each label.
/// Checked for article and book, the kernel's `\appendix` and the appendix package, with and
/// without cleveref: the unit before is a mismatch, the unit after is not. Bug pinned:
/// `Appendix~\ref{sec:intro}` for section 1 was accepted, though it prints "Appendix 1".
#[test]
fn appendix_names_only_a_unit_after_the_appendix() {
    let mut n = 0;
    for (class, unit) in [("article", "section"), ("book", "chapter")] {
        for (package, open, close) in
            [("", "\\appendix", ""), ("\\usepackage{appendix}\n", "\\begin{appendices}", "\\end{appendices}")]
        {
            for cref in ["", "\\usepackage{cleveref}\n"] {
                n += 1;
                let body = format!(
                    "{package}{cref}\\begin{{document}}\n\\{unit}{{Intro}}\\label{{u:pre}}\nText.\n{open}\n\\{unit}{{Data}}\\label{{u:post}}\n\
                     In Appendix~\\ref{{u:pre}} and Appendix~\\ref{{u:post}}.\n{close}\n\\end{{document}}\n"
                );
                let found = records_in(class, &format!("appendix{n}"), &body, "", "reference-name-mismatch");
                if !crate::support::installed() {
                    return;
                }
                let said: Vec<String> = found.iter().map(|r| r["message"].to_string()).collect();
                assert!(said.len() == 1 && said[0].contains("u:pre"), "{class} {package:?} {cref:?}: {said:#?}");
            }
        }
    }
}

/// The keys `code` names, one per finding, sorted.
fn keys(name: &str, body: &str, code: &str) -> Vec<String> {
    let mut out: Vec<String> =
        records(name, body, "", code).iter().filter_map(|r| r["name"].as_str().map(str::to_string)).collect();
    out.sort();
    out
}

/// `\cref{a,b}` reads each key: pdflatex warns about every undefined one, the first as well
/// as the last. All stand at one call, so one finding there names each.
#[test]
fn every_undefined_key_of_a_cref_list_is_reported() {
    let body = "\\usepackage{cleveref}\n\\begin{document}\n\\section{A}\\label{sec:a}\n\
                See \\cref{sec:x,sec:y} and \\cref{sec:a,sec:z}.\n\\end{document}\n";
    let found = records("cref-list", body, "", "undefined-reference");
    let said: Vec<&str> = found.iter().filter_map(|r| r["message"].as_str()).collect();
    if !crate::support::installed() {
        return;
    }
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said.iter().any(|m| m.contains("`sec:x`") && m.contains("`sec:y`")), "{said:?}");
    assert!(said.iter().any(|m| m.contains("`sec:z`") && !m.contains("`sec:a`")), "{said:?}");
}

/// `\hyperref[key]{text}` reads `\r@key` like `\ref` does, so a key no label defines is a
/// reference to nothing (hyperref warns `Hyper reference ... undefined`), with labels or none.
#[test]
fn a_hyperref_to_an_undefined_label_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let text = "Lorem \\hyperref[sym:lorem]{ipsum} dolor.\nSit \\ref{sym:amet} amet \\hyperref[sym:sit]{x}.\n";
    for (name, label) in [("hyperref-none", ""), ("hyperref-some", "\\section{A}\\label{sec:a}\\hyperref[sec:a]{A}\n")]
    {
        let body = format!("\\usepackage{{hyperref}}\n\\begin{{document}}\n{label}{text}\\end{{document}}\n");
        assert_eq!(keys(name, &body, "undefined-reference"), ["sym:amet", "sym:lorem", "sym:sit"], "{name}");
    }
}

/// A `\label` in a saved box writes its `\newlabel` each time the box is shipped: a box used
/// twice defines the label twice, and LaTeX warns that it is multiply defined.
#[test]
fn a_label_in_a_box_used_twice_is_defined_twice() {
    let body = "\\newsavebox{\\bx}\n\\begin{document}\n\\sbox{\\bx}{\\refstepcounter{section}\\label{lorem}ipsum}\n\
                \\usebox{\\bx}\\par\n\\usebox{\\bx}\n\\end{document}\n";
    if !crate::support::installed() {
        return;
    }
    assert_eq!(keys("box-label", body, "duplicate-label"), ["lorem"]);
}

/// Intuition: a float's page is shipped once, so its `\label` is written once, where it stands. Bug pinned: LaTeX looks
/// for marks in a copy of each page (`\__mark_update_singlecol_structures:`). Where a box's writes went to whichever use
/// came first, that copy took them, and the page itself wrote a second label at the `\end{document}`.
#[test]
fn a_label_in_a_float_is_defined_once() {
    if !crate::support::installed() {
        return;
    }
    let float = |env: &str, place: &str, key: &str| {
        format!("\\begin{{{env}}}{place}\nX\\caption{{A {env}}}\\label{{{key}}}\n\\end{{{env}}}\n")
    };
    let mut rows: Vec<(String, String, Vec<String>)> = Vec::new();
    for class in ["article", "report"] {
        for place in ["", "[htbp]", "[p]"] {
            for (env, key) in [("figure", "fig:a"), ("table", "tab:a")] {
                rows.push((class.into(), format!("Lorem \\ref{{{key}}}.\n{}Ipsum.\n", float(env, place, key)), vec![]));
            }
        }
        let two = float("figure", "[t]", "fig:a") + &float("table", "[b]", "tab:b");
        rows.push((class.into(), format!("{two}Lorem \\ref{{fig:a}} and \\ref{{tab:b}}.\n"), vec![]));
        let wide = float("figure*", "", "fig:a") + &float("figure", "", "fig:b");
        rows.push((class.into(), format!("\\twocolumn {wide}Lorem \\ref{{fig:a}} and \\ref{{fig:b}}.\n"), vec![]));
        let parts =
            vec![float("figure", "", "fig:a") + "Lorem.\n", "Ipsum.\n".to_string() + &float("table", "", "tab:b")];
        rows.push((class.into(), "\\include{p0}\\include{p1}\\ref{fig:a} and \\ref{tab:b}.\n".into(), parts));
        rows.push((class.into(), "\\begin{figure}\nX\\label{fig:a}\n\\end{figure}\n\\pageref{fig:a}\n".into(), vec![]));
    }
    let dir = crate::support::tmp_root().join(format!("satex-float-label-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("doc.tex");
    let mut failed = Vec::new();
    for (class, body, parts) in &rows {
        for (i, part) in parts.iter().enumerate() {
            std::fs::write(dir.join(format!("p{i}.tex")), part).unwrap();
        }
        let source = format!("\\documentclass{{{class}}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
        std::fs::write(&path, &source).unwrap();
        let analysis = Machine::analyze(&source, Some(&path), &crate::support::config());
        let text = body.clone() + &parts.concat();
        let label = satex::engine::builtins::OccKind::Label;
        let own = |o: &&satex::analysis::facts::Occurrence| {
            o.kind == label && text.contains(&format!("\\label{{{}}}", o.key))
        };
        let labels = analysis.facts.occurrences.iter().filter(own).count();
        let wanted = text.matches("\\label").count();
        let wrong = ["duplicate-label", "reference-name-mismatch", "undefined-reference"];
        let found: Vec<Record> =
            satex::linter::lint(&analysis).into_iter().filter(|r| wrong.iter().any(|w| r["code"] == *w)).collect();
        if labels != wanted || !found.is_empty() {
            failed.push(format!("{class}: {labels} labels for {wanted}: {body}{found:?}"));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(failed.is_empty(), "{} of {}:\n{}", failed.len(), rows.len(), failed.join("\n"));
}
