//! `satex query explain`: what a control sequence means, and where it comes from.

use crate::support::{analyze_kernel, analyze_plain as analyze};
use serde_json::{Value as Json, json};

use crate::support::{analyze_latex, installed};
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, Load};
use satex::queries::query::{self, Record};

fn explain_one(analysis: &Analysis, name: &str) -> Record {
    query::explain(analysis, &[name.to_string()], false)
        .unwrap_or_else(|e| panic!("\\{name} did not explain: {e}"))
        .0
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("\\{name} did not explain"))
}

fn str_field<'a>(record: &'a Record, field: &str) -> Option<&'a str> {
    record.get(field).and_then(Json::as_str)
}

#[test]
fn takes_is_a_min_max_object() {
    if !crate::support::kernel_has("\\NewDocumentCommand") {
        return;
    }
    // `s O{d} m`: one mandatory argument, two in all: the star is a form of the call, no argument.
    let analysis = analyze_kernel(r"\NewDocumentCommand\x{s O{d} m}{#3}");
    let record = explain_one(&analysis, "x");
    assert_eq!(record.get("takes"), Some(&json!({ "min": 1, "max": 2 })));
}

#[test]
fn takes_is_unbounded_for_def() {
    let analysis = analyze(r"\relax");
    let record = explain_one(&analysis, "def");
    // `\def\name#params{body}`: two mandatory pieces, no upper bound.
    assert_eq!(record.get("takes"), Some(&json!({ "min": 2, "max": null })));
}

#[test]
fn effective_signature_for_a_plain_macro() {
    let analysis = analyze(r"\def\highlight#1{\textbf{#1}}");
    let record = explain_one(&analysis, "highlight");
    assert_eq!(str_field(&record, "effective"), Some(r"\highlight{1}"));
}

#[test]
fn effective_signature_with_an_optional_argument() {
    // `\cite` is already `latex.ltx`'s own (base.ltx:17754), so a fresh name
    // is used here instead of redefining a kernel command.
    let analysis = analyze_kernel(r"\newcommand{\quote}[2][see]{#1:#2}");
    let record = explain_one(&analysis, "quote");
    assert_eq!(str_field(&record, "effective"), Some(r"\quote[see]{2}"));
}

#[test]
fn effective_signature_for_usepackage() {
    // `\documentclass` makes `\usepackage` `\RequirePackage`; the probe
    // sees it take `[options]{names}[date]` in that order.
    let analysis = analyze_kernel(r"\documentclass{article}");
    let record = explain_one(&analysis, "usepackage");
    assert_eq!(str_field(&record, "effective"), Some(r"\usepackage[1]{2}[3]"));
    assert_eq!(str_field(&record, "signature"), Some("omo"));
}

/// A probe ends where the command prompts the terminal (a missing file's
/// `\typein`): what follows is the user's answer, not an argument.
#[test]
fn effective_signature_for_input_ends_at_the_prompt() {
    let analysis = analyze_kernel(r"\documentclass{article}");
    let record = explain_one(&analysis, "input");
    assert_eq!(str_field(&record, "effective"), Some(r"\input{1}"));
    assert_eq!(str_field(&record, "signature"), Some("m"));
}

#[test]
fn primitive_body_and_kind() {
    let analysis = analyze(r"\relax");
    let record = explain_one(&analysis, "relax");
    assert_eq!(str_field(&record, "body"), Some(r"\relax"));
    assert_eq!(str_field(&record, "kind"), Some("primitive"));
}

/// A `\newif` switch is `\let` to `\iffalse`: its body names that
/// primitive, and a conditional takes no arguments.
#[test]
fn a_switch_shows_the_conditional_it_is() {
    let analysis = analyze(r"\let\ifdraft=\iffalse");
    let record = explain_one(&analysis, "ifdraft");
    assert_eq!(str_field(&record, "body"), Some(r"\iffalse"));
    assert_eq!(str_field(&record, "effective"), Some(r"\ifdraft"));
}

#[test]
fn expands_lists_callees_in_order_deduplicated() {
    // `expands` is what a call actually ran, not what the body merely names
    // (`calls`, the static graph `satex query calls` still answers), so `\a`
    // has to run for there to be anything to list.
    let analysis = analyze(r"\def\b{B}\def\c{C}\def\a{\b\c\b}\a");
    let record = explain_one(&analysis, "a");
    let expands: Vec<&str> = record
        .get("expands")
        .and_then(Json::as_array)
        .expect("expands is an array")
        .iter()
        .map(|v| v.as_str().expect("expands entries are strings"))
        .collect();
    assert_eq!(expands, vec![r"\b", r"\c"]);
}

#[test]
fn origin_present_for_a_kernel_name() {
    if !installed() {
        return;
    }
    // With the real kernel loaded, a name with no definition site of its own
    // (a primitive) still carries the format's path, not a null one.
    let analysis = analyze_latex(r"\relax");
    let record = explain_one(&analysis, "relax");
    assert_eq!(str_field(&record, "package"), Some("kernel"));
    assert!(
        record.get("path").is_some_and(Json::is_string),
        "a kernel name's path should not be null once the format is known"
    );
}

#[test]
fn documentation_field_for_a_package_command() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(
        r"\documentclass{article}
\usepackage{enumitem}
\begin{document}\end{document}",
        None,
        &cfg,
    );
    let record = explain_one(&analysis, "setlist");
    assert_eq!(str_field(&record, "documentation"), Some("package enumitem"));
}

/// The manual belongs to the meaning in force, not the name. A kernel definition seen
/// while a class loaded is still the kernel's, and a name the document defines has no
/// manual: the kernel's text on `\textbf` says nothing about the document's own.
#[test]
fn the_manual_is_that_of_the_meaning_in_force() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let own = r"\documentclass{article}
\def\section{own}
\renewcommand\textbf[1]{own}
\begin{document}\end{document}";
    let analysis = Machine::analyze(own, None, &cfg);
    for name in ["section", "textbf"] {
        let record = explain_one(&analysis, name);
        assert_eq!(str_field(&record, "documentation"), None, "{record:?}");
        assert_eq!(str_field(&record, "does"), None, "{record:?}");
    }
    for name in ["protect", "@ifdefinable", "MessageBreak"] {
        let record = explain_one(&analysis, name);
        assert!(str_field(&record, "reference").is_some_and(|l| l.contains("source2e")), "{record:?}");
    }
}

/// A package's link opens a page that exists: `ifthen` has one though it lies among the
/// kernel's files; KOMA's internal `scrkbase` has none, so its commands lead to `koma-script`.
#[test]
fn a_file_without_a_manual_links_the_page_of_its_package() {
    // which file has a manual is read from the installation's
    let manuals = satex::project::paths::which("kpsewhich").ok().and_then(|k| {
        let out = std::process::Command::new(k).arg("-var-value=TEXMFDIST").output().ok()?;
        Some(std::path::Path::new(String::from_utf8_lossy(&out.stdout).trim()).join("doc/latex/base/ifthen.pdf"))
    });
    if !installed() || !manuals.is_some_and(|m| m.exists()) {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let source = r"\documentclass{scrartcl}\usepackage{ifthen}\usepackage{array}\begin{document}\end{document}";
    let analysis = Machine::analyze(source, None, &cfg);
    for (name, page) in [("ifthenelse", "ifthen"), ("newcolumntype", "array"), ("KOMAoptions", "koma-script")] {
        let record = explain_one(&analysis, name);
        assert_eq!(str_field(&record, "reference"), Some(&*format!("https://ctan.org/pkg/{page}")), "{record:?}");
    }
}

// --- Signatures come from running the command, not from the kernel's dispatcher
// names: `\@dblarg`, `\@ifstar` and their copies under other names read the same.

#[test]
fn effective_signature_from_dblarg_dispatch_even_never_called() {
    // No call anywhere in this source: the probe runs `\mysec` itself.
    // `\@dblarg` reads an optional bracket and then a mandatory argument.
    let analysis = analyze_kernel(r"\makeatletter\def\myhelper[#1]#2{}\def\mysec{\@dblarg\myhelper}\makeatother");
    let record = explain_one(&analysis, "mysec");
    assert_eq!(str_field(&record, "effective"), Some(r"\mysec[1]{2}"));
    assert_eq!(str_field(&record, "signature"), Some("om"));
    assert_eq!(record.get("takes"), Some(&json!({ "min": 1, "max": 2 })));
}

#[test]
fn effective_signature_combines_star_and_dblarg_like_section() {
    let analysis = analyze_kernel(
        r"\makeatletter\def\starred#1{}\def\myhelper[#1]#2{}\def\mysec{\@ifstar\starred{\@dblarg\myhelper}}\makeatother",
    );
    let record = explain_one(&analysis, "mysec");
    assert_eq!(str_field(&record, "effective"), Some(r"\mysec*?[1]{2}"));
    // the star is a form of the call, no argument: `\section` takes one or two
    assert_eq!(record.get("takes"), Some(&json!({ "min": 1, "max": 2 })));
}

#[test]
fn renamed_dispatchers_give_the_same_signature() {
    // The kernel's `\@ifstar`/`\kernel@ifnextchar`/`\@dblarg` logic under
    // names no table knows: the signature is still `s o m`.
    let analysis = analyze(
        r"\def\myifnext#1#2#3{\let\myd=#1\def\mya{#2}\def\myb{#3}\futurelet\mytok\myifnch}
\def\myifnch{\ifx\mytok\myd\let\myc\mya\else\let\myc\myb\fi\myc}
\def\myfirst#1#2{#1}
\def\myifstar#1{\myifnext*{\myfirst{#1}}}
\def\mydbl#1{\myifnext[{#1}{\myxdbl{#1}}}
\def\myxdbl#1#2{#1[{#2}]{#2}}
\def\starred#1{}
\def\unstarred[#1]#2{}
\def\mysec{\myifstar\starred{\mydbl\unstarred}}",
    );
    let record = explain_one(&analysis, "mysec");
    assert_eq!(str_field(&record, "signature"), Some("som"));
    assert_eq!(str_field(&record, "effective"), Some(r"\mysec*?[1]{2}"));
}

#[test]
fn a_default_shows_when_it_is_substituted() {
    // `\myopt` supplies `dflt` itself when the bracket is left out, the way
    // `\@testopt` does, under a name of its own.
    let analysis = analyze(
        r"\def\myopt{\futurelet\next\mychoose}
\def\mychoose{\ifx[\next\expandafter\myinner\else\expandafter\mydefault\fi}
\def\mydefault{\myinner[dflt]}
\def\myinner[#1]#2{#1#2}",
    );
    let record = explain_one(&analysis, "myopt");
    assert_eq!(str_field(&record, "signature"), Some("O{dflt}m"));
    assert_eq!(str_field(&record, "effective"), Some(r"\myopt[dflt]{2}"));
}

#[test]
fn section_is_star_optional_mandatory() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(r"\documentclass{article}\begin{document}\end{document}", None, &cfg);
    let record = explain_one(&analysis, "section");
    assert_eq!(str_field(&record, "signature"), Some("som"));
    assert_eq!(str_field(&record, "effective"), Some(r"\section*?[1]{2}"));
}

#[test]
fn document_command_signature_from_the_probe() {
    if !crate::support::kernel_has("\\NewDocumentCommand") {
        return;
    }
    let analysis = analyze_kernel(r"\NewDocumentCommand\qx{s O{d} m}{#3}");
    let record = explain_one(&analysis, "qx");
    assert_eq!(str_field(&record, "effective"), Some(r"\qx*?[d]{2}"));
}

#[test]
fn never_called_newcommand_with_a_default() {
    let analysis = analyze_kernel(r"\newcommand{\qq}[3][see]{#1#2#3}");
    let record = explain_one(&analysis, "qq");
    assert_eq!(str_field(&record, "signature"), Some("O{see}mm"));
    assert_eq!(record.get("uses"), Some(&json!(0)));
}

#[test]
fn paper_usepackage_preamble_and_document() {
    if !installed() {
        return;
    }
    // A copy of samples/paper.tex and the package it loads from its folder.
    let directory = crate::support::tmp_root().join(format!("satex-explain-paper-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let samples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("samples");
    for file in ["paper.tex", "mypackage.sty", "preamble.tex"] {
        std::fs::copy(samples.join(file), directory.join(file)).unwrap();
    }
    let path = directory.join("paper.tex");
    let source = std::fs::read_to_string(&path).unwrap();
    let analysis = Machine::analyze(&source, Some(&path), &crate::support::config());
    let (records, _) = query::explain(&analysis, &["usepackage".to_string()], false).unwrap();
    let _ = std::fs::remove_dir_all(&directory);
    assert_eq!(records.len(), 2, "records: {records:?}");
    let (preamble, document) = (&records[0], &records[1]);
    assert_eq!(str_field(preamble, "when"), Some("preamble"), "records: {records:?}");
    // `\documentclass` makes `\usepackage` `\RequirePackage` (latex.ltx,
    // `\let\usepackage\RequirePackage`).
    assert_eq!(str_field(preamble, "by"), Some(r"\let"));
    assert_eq!(str_field(preamble, "signature"), Some("omo"));
    assert_eq!(str_field(preamble, "effective"), Some(r"\usepackage[1]{2}[3]"));
    assert_eq!(preamble.get("uses"), Some(&json!(4)));
    assert_eq!(str_field(document, "when"), Some("document"));
    assert_eq!(str_field(document, "effective"), Some(r"\usepackage"));
    assert_eq!(document.get("uses"), Some(&json!(0)));
    assert!(
        str_field(document, "error").is_some_and(|e| e.contains("only in preamble")),
        "the document meaning is the error: {document:?}"
    );
}

#[test]
fn kernel_call_graph_is_there_from_a_cached_format() {
    // Twice: the second run installs the format from its cache.
    for _ in 0..2 {
        let analysis = analyze_kernel(r"\relax");
        let from = analysis.interner.lookup("newcommand").unwrap();
        let callees: Vec<&str> =
            analysis.calls.edges().filter(|e| e.0 == from).map(|e| analysis.interner.name(e.1)).collect();
        assert!(callees.contains(&"new@command"), "\\newcommand calls: {callees:?}");
    }
}

#[test]
fn uses_counts_expansions_at_call_sites() {
    let analysis = analyze(r"\def\a{x}\a\a\a");
    let record = explain_one(&analysis, "a");
    assert_eq!(record.get("uses"), Some(&json!(3)));
}

#[test]
fn explain_has_no_calls_field_only_expands() {
    // `calls` duplicated `expands` for a macro with no conditionals, so only `expands`
    // is in the record now; the `calls` *query* is unaffected. `\a` takes an argument
    // so its expansion is tracked as `\b`'s caller (a zero-argument macro's is not).
    let analysis = analyze(r"\def\b{B}\def\a#1{\b#1}\a{x}");
    let record = explain_one(&analysis, "a");
    assert!(record.get("calls").is_none());
    assert!(record.get("expands").is_some());
}

#[test]
fn class_field_not_package_for_a_name_from_the_document_class() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(r"\documentclass{article}\begin{document}\end{document}", None, &cfg);
    let record = explain_one(&analysis, "section");
    assert_eq!(str_field(&record, "class"), Some("article"));
    assert!(record.get("package").is_none());
    assert_eq!(str_field(&record, "documentation"), Some("class article"));
}

#[test]
fn explain_shows_preamble_and_document_meanings_when_they_differ() {
    let analysis = analyze_kernel(
        r"\newcommand{\foo}{preamble}
\begin{document}
\renewcommand{\foo}{document}
\end{document}",
    );
    let (records, _) =
        query::explain(&analysis, &["foo".to_string()], false).unwrap_or_else(|e| panic!("did not explain: {e}"));
    assert_eq!(records.len(), 2, "records: {records:?}");
    assert_eq!(str_field(&records[0], "when"), Some("preamble"));
    assert_eq!(str_field(&records[0], "body"), Some("preamble"));
    assert_eq!(str_field(&records[1], "when"), Some("document"));
    assert_eq!(str_field(&records[1], "body"), Some("document"));
}

#[test]
fn usepackage_differentiates_preamble_from_document_error() {
    // `\@preamblecmds` `\let`s every preamble-only command to `\@notprerr` right after
    // `\begin{document}` (ltclass.dtx). The default view shows the meaning that answers
    // `\usepackage{x}`, and notes separately that it becomes that error once the document starts.
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(r"\documentclass{article}\begin{document}\end{document}", None, &cfg);
    let (records, _) = query::explain(&analysis, &["usepackage".to_string()], false)
        .unwrap_or_else(|e| panic!("did not explain: {e}"));
    assert_eq!(records.len(), 2, "records: {records:?}");
    assert_eq!(str_field(&records[0], "when"), Some("preamble"));
    assert!(
        !str_field(&records[0], "body").unwrap_or_default().contains("preamble"),
        "the preamble meaning should be the real \\usepackage, not the error stub: {:?}",
        records[0].get("body")
    );
    assert_eq!(str_field(&records[1], "when"), Some("document"));
    assert!(
        str_field(&records[1], "body").unwrap_or_default().contains("preamble"),
        "the document meaning should be the \\@notprerr error: {:?}",
        records[1].get("body")
    );
}

#[test]
fn explain_shows_one_record_when_preamble_and_document_agree() {
    let analysis = analyze_kernel(
        r"\newcommand{\foo}{same}
\begin{document}
\foo
\end{document}",
    );
    let (records, hints) =
        query::explain(&analysis, &["foo".to_string()], false).unwrap_or_else(|e| panic!("did not explain: {e}"));
    assert_eq!(records.len(), 1, "records: {records:?}");
    assert!(records[0].get("when").is_none());
    assert!(hints.is_empty());
}

fn expl3_mismatches(source: &str) -> Vec<String> {
    let analysis = analyze_kernel(source);
    satex::linter::lint(&analysis)
        .into_iter()
        .filter(|r| r.get("code").and_then(Json::as_str) == Some("expl3-signature-mismatch"))
        .filter_map(|r| r.get("name").and_then(Json::as_str).map(str::to_string))
        .collect()
}

#[test]
fn expl3_signature_mismatch_reports_a_function_that_takes_fewer() {
    let found = expl3_mismatches(
        r"\ExplSyntaxOn
\cs_new:Npn \my_short:nn #1 { #1 }
\cs_new:Npn \my_right:nn #1#2 { #1#2 }
\cs_new:Npn \my_after:nn #1#2 { \my_four:nnnn {#1} {#2} }
\cs_new:Npn \my_four:nnnn #1#2#3#4 { #1#2#3#4 }
\ExplSyntaxOff",
    );
    assert_eq!(found, vec![r"\my_short:nn".to_string()]);
}

/// siunitx hands on a text of several groups as `#1` without braces: how many arguments that is, no definition tells.
/// One token (`N`) is one argument, and a group is one. Bug: `\my_open:nnN` was said to take 4.
#[test]
fn a_parameter_without_braces_may_be_many_arguments() {
    let found = expl3_mismatches(
        r"\ExplSyntaxOn
\cs_new:Npn \my_all:nnnN #1#2#3#4 { [#1#2#3#4] }
\cs_new:Npn \my_open:nnN #1 { \my_all:nnnN #1 }
\cs_new:Npn \my_group:nnN #1 { \my_all:nnnN {#1} }
\cs_new:Npn \my_token:NnN #1 { \my_all:nnnN #1 }
\cs_new:Npn \my_more:n #1#2 { #1#2 }
\ExplSyntaxOff",
    );
    let names = [r"\my_group:nnN", r"\my_token:NnN", r"\my_more:n"].map(str::to_string);
    assert_eq!(std::collections::BTreeSet::from_iter(found), std::collections::BTreeSet::from(names));
}

#[test]
fn a_delimited_parameter_text_is_its_own_signature() {
    // tex.web §§ 391-399: the text before `#1` must follow the name, and
    // each argument runs to the text after it.
    let analysis = analyze_kernel("\\def\\Weird key: #1, value: #2, magic: #3\\;{%\n  #1#2#3%\n}\n");
    let record = explain_one(&analysis, "Weird");
    assert_eq!(str_field(&record, "effective"), Some(r"\Weird key: {1}, value: {2}, magic: {3}\;"));
    assert_eq!(record.get("takes"), Some(&json!({ "min": 3, "max": 3 })));
}

#[test]
fn undelimited_parameters_are_mandatory_arguments() {
    let analysis = analyze_kernel(r"\def\pair#1#2{#1#2}");
    let record = explain_one(&analysis, "pair");
    assert_eq!(str_field(&record, "effective"), Some(r"\pair{1}{2}"));
    assert_eq!(record.get("takes"), Some(&json!({ "min": 2, "max": 2 })));
}

#[test]
fn a_trailing_delimiter_runs_to_its_text() {
    let analysis = analyze_kernel(r"\def\upto#1.{#1}");
    let record = explain_one(&analysis, "upto");
    assert_eq!(str_field(&record, "effective"), Some(r"\upto{1}."));
}

#[test]
fn a_tail_call_adds_what_it_reads_after_the_parameter_text() {
    let analysis = analyze_kernel(r"\newcommand\qtail[2][d]{#1#2}\def\qhead key: #1\;{#1\qtail}");
    let record = explain_one(&analysis, "qhead");
    assert_eq!(str_field(&record, "signature"), Some(r"‹key: ›u{\;}O{d}m"));
    assert_eq!(str_field(&record, "effective"), Some(r"\qhead key: {1}\;[d]{3}"));
}

/// `(name, effective, signature)` for each, from one analysis.
fn assert_calls(analysis: &Analysis, expected: &[(&str, &str, &str)]) {
    for (name, effective, signature) in expected {
        let record = explain_one(analysis, name);
        assert_eq!(str_field(&record, "effective"), Some(*effective), "\\{name}");
        assert_eq!(str_field(&record, "signature"), Some(*signature), "\\{name}");
    }
}

#[test]
fn parameter_texts_are_learned_from_what_fails_to_match() {
    // tex.web §§ 392, 398: leading, infix and trailing text; `\long`,
    // `\outer`, `\protected`; control words (§ 354: the space after one is
    // skipped) and control symbols (a space after one is kept).
    let analysis = analyze_kernel(
        r"\def\Weird key: #1, value: #2, magic: #3\;super #4\; {}
\def\lead x#1{}\def\infix#1-#2{}\def\trail#1.{}
\long\def\ld#1\par{}\outer\def\od#1;{}\protected\def\pd<#1>{}
\def\ctrlw\foo #1{}\def\ctrls\;#1{}",
    );
    assert_calls(
        &analysis,
        &[
            (
                "Weird",
                r"\Weird key: {1}, value: {2}, magic: {3}\;super {4}\; ",
                r"‹key: ›u{, value: }u{, magic: }u{\;super }u{\; }",
            ),
            ("lead", r"\lead x{1}", "‹x›m"),
            ("infix", r"\infix{1}-{2}", "u{-}m"),
            ("trail", r"\trail{1}.", "u{.}"),
            ("ld", r"\ld{1}\par ", r"u{\par }"),
            ("od", r"\od{1};", "u{;}"),
            ("pd", r"\pd<{1}>", "‹<›u{>}"),
            ("ctrlw", r"\ctrlw\foo {1}", r"‹\foo ›m"),
            ("ctrls", r"\ctrls\;{1}", r"‹\;›m"),
        ],
    );
}

#[test]
fn delimited_macros_called_anywhere_are_followed() {
    // Tail and non-tail calls, into delimited and undelimited macros, and
    // through `\@ifnextchar` / `\futurelet` dispatch.
    let analysis = analyze_kernel(
        r"\makeatletter
\def\tailU{\tailB}\def\tailB#1#2{}
\def\midcall{\mid@a x\relax}\def\mid@a#1.{}
\def\nontail#1{\ntb\relax}\def\ntb#1;{}
\def\fut{\futurelet\next\futb}\def\futb{\futc}\def\futc#1:{}
\def\st{\@ifstar\sta\stb}\def\sta#1.{}\def\stb#1{}
\let\mystar\@ifstar\def\rs{\mystar\sta\stb}
\def\req[#1]#2{}
\makeatother",
    );
    assert_calls(
        &analysis,
        &[
            ("tailU", r"\tailU{1}{2}", "mm"),
            ("midcall", r"\midcall{1}.", "u{.}"),
            ("nontail", r"\nontail{1}{2};", "mu{;}"),
            ("fut", r"\fut{1}:", "u{:}"),
            ("st", r"\st*?{1}", "sm"),
            ("rs", r"\rs*?{1}", "sm"),
            // Required, not optional: the call without `[` does not match.
            ("req", r"\req[{1}]{2}", "‹[›u{]}m"),
        ],
    );
}

#[test]
fn document_commands_of_every_argument_type() {
    if !crate::support::kernel_has("\\NewDocumentCommand") {
        return;
    }
    let analysis = analyze_kernel(
        r"\NewDocumentCommand\na{s t+ o O{df} m}{}
\NewDocumentCommand\nb{r() R<>{rr} m}{}
\NewDocumentCommand\nc{d|| D(){dd} m}{}
\NewDocumentCommand\nd{m e{^_}}{}
\NewDocumentCommand\nv{v}{}
\NewDocumentCommand\nh{+m >{\TrimSpaces}m !o}{}
\NewDocumentEnvironment{menv}{o m}{}{}
\newenvironment{oenv}[2][q]{}{}
\DeclareRobustCommand\drc[2][x]{}",
    );
    assert_calls(
        &analysis,
        &[
            ("na", r"\na*?+?[1][df]{3}", "st+oO{df}m"),
            ("nb", r"\nb(1)<rr>{3}", "r()R<>{rr}m"),
            ("nc", r"\nc|1|?(dd)?{3}", "d||D(){dd}m"),
            ("nd", r"\nd{1}^{2}?_{3}?", "me{^}e{_}"),
            ("nv", r"\nv{1}", "m"),
            ("nh", r"\nh{1}{2}[3]", "mmo"),
            ("menv", r"\menv[1]{2}", "om"),
            ("oenv", r"\oenv[q]{2}", "O{q}m"),
            ("drc", r"\drc[x]{2}", "O{x}m"),
        ],
    );
}

/// A definer reads a parameter text, not arguments: The TeXbook's syntax,
/// not nine optionals a probe made up.
#[test]
fn a_definer_shows_its_parameter_text() {
    let analysis = analyze(r"\catcode`\{=1 \catcode`\}=2 ");
    let record = explain_one(&analysis, "def");
    assert_eq!(str_field(&record, "effective"), Some(r"\def⟨control sequence⟩⟨parameter text⟩{⟨replacement text⟩}"));
}

#[test]
fn primitives_take_keywords_and_quantities() {
    // The TeXbook, chapter 24: `\hbox to ⟨dimen⟩`, rule specifications,
    // glue with `plus`, a register number.  IniTeX's `{` is other (§ 232).
    let analysis = analyze(r"\catcode`\{=1 \catcode`\}=2 ");
    assert_calls(
        &analysis,
        &[
            ("hbox", r"\hbox [to|spread ⟨dimen⟩]{1}", "[to|spread ⟨dimen⟩]m"),
            // tex.web § 405: the `=` is optional, the number is not.
            ("count", r"\count⟨number⟩ [=]⟨number⟩", "⟨number⟩[=]⟨number⟩"),
            // A keyword a scan gives back (§ 407) is not the command's:
            // no stray `{1}`; `minus` may follow `plus` (§ 461).
            ("hskip", r"\hskip⟨glue⟩ [plus ⟨dimen⟩] [minus ⟨dimen⟩]", "⟨glue⟩[plus ⟨dimen⟩][minus ⟨dimen⟩]"),
            (
                "vrule",
                r"\vrule [width ⟨dimen⟩] [height ⟨dimen⟩] [depth ⟨dimen⟩]",
                "[width ⟨dimen⟩][height ⟨dimen⟩][depth ⟨dimen⟩]",
            ),
            // § 1257: a control sequence, `=`, a name, then `at` or `scaled`.
            ("font", r"\font⟨cs⟩ [=]{1} [at ⟨dimen⟩|scaled ⟨number⟩]", "⟨cs⟩[=]m[at ⟨dimen⟩|scaled ⟨number⟩]"),
            ("read", r"\read⟨number⟩ [to]⟨cs⟩", "⟨number⟩[to]⟨cs⟩"),
        ],
    );
}

/// Pins `\a [l] [minus ⟨dimen⟩|l]` for `\def\a{\hskip 1pt plus 1fil}`.
#[test]
fn a_scan_the_body_began_makes_its_lookahead_no_argument() {
    let analysis = analyze(
        r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6
\def\fil{\hskip 1pt plus 1fil}\def\glue{\hskip 1pt}\def\down{\vskip 1pt}\def\step{\advance\count1 by 1}
\def\pen{\penalty10}\def\bar{\vrule width 1pt}\def\part{\hskip 1pt plus}
\def\open{\hskip}\def\add{\advance\count1}\def\reg{\count0}\def\box{\hbox}\def\wide{\hbox to}
",
    );
    for name in ["fil", "glue", "down", "step", "pen", "bar"] {
        assert_eq!(str_field(&explain_one(&analysis, name), "effective"), Some(&*format!("\\{name}")));
    }
    assert_calls(
        &analysis,
        &[
            ("part", r"\part⟨dimen⟩", "⟨dimen⟩"),
            ("open", r"\open⟨glue⟩ [plus ⟨dimen⟩] [minus ⟨dimen⟩]", "⟨glue⟩[plus ⟨dimen⟩][minus ⟨dimen⟩]"),
            ("add", r"\add [by]⟨number⟩", "[by]⟨number⟩"),
            ("reg", r"\reg [=]⟨number⟩", "[=]⟨number⟩"),
            ("box", r"\box [to|spread ⟨dimen⟩]{1}", "[to|spread ⟨dimen⟩]m"),
            ("wide", r"\wide⟨dimen⟩{1}", "⟨dimen⟩m"),
        ],
    );
}

#[test]
fn forms_a_lookahead_leads_to() {
    // `#{` leaves the group to `\hbox`, which reads it; a star or a left-out
    // optional argument that leads to other arguments is a form of its own.
    let analysis = analyze_kernel(
        r"\def\brace#1#{\hbox#1}
\makeatletter
\def\nx{\@ifnextchar[\nxa\nxb}\def\nxa[#1]{}\def\nxb#1.{}
\def\st{\@ifstar\sta\stb}\def\sta#1#2{}\def\stb#1{}
\makeatother",
    );
    assert_calls(&analysis, &[("brace", r"\brace1{2}", "lm"), ("nx", r"\nx[1]", "o"), ("st", r"\st*?{1}", "sm")]);
    let forms = |name: &str| explain_one(&analysis, name).get("forms").cloned();
    assert_eq!(forms("nx"), Some(json!(["u{.}"])));
    assert_eq!(forms("st"), Some(json!(["smm"])));
}

/// What stands before a group is one text (color.sty's `[model]`, a `\def`'s parameter text), and what is read behind
/// the group counts.
#[test]
fn a_text_up_to_a_group_leaves_the_arguments_after_it() {
    if !installed() {
        return;
    }
    let analysis = analyze_kernel(
        r"\makeatletter
\def\mine#1#{\@mine{#1}}\def\@mine#1#2#3{(#1)(#2)(#3)}
\def\two#1#{\@two{#1}}\def\@two#1#2{(#1)(#2)}
\newcommand\cdef[1]{\expandafter\def\csname#1\endcsname}
\makeatother",
    );
    assert_calls(
        &analysis,
        &[("mine", r"\mine1{2}{3}", "lmm"), ("two", r"\two1{2}", "lm"), ("cdef", r"\cdef{1}2{3}", "mlm")],
    );
}

#[test]
fn an_argument_up_to_a_group_is_followed_by_the_group_it_leaves() {
    // xparse `l` reads up to the `{`, which the `m` after it then reads
    // (pdflatex: `\foo ab{c}` is `[ab|c]`); a `#{` macro leaves it.
    if !installed() {
        return;
    }
    let cfg = crate::support::config();
    let analysis = Machine::analyze(
        "\\documentclass{article}\\usepackage{xparse}\\NewDocumentCommand\\foo{lm}{[#1|#2]}\\def\\a#1#{[#1]}\n\\begin{document}\\end{document}",
        None,
        &cfg,
    );
    assert_eq!(str_field(&explain_one(&analysis, "foo"), "signature"), Some("lm"));
    assert_eq!(str_field(&explain_one(&analysis, "a"), "signature"), Some("l"));
}

// --- A name can mean different things in different contexts of the run:
// the environment stack the kernel tracks when it defined (or called) each
// one, found by running the document, never a table of environment names.

#[test]
fn item_means_differently_outside_and_inside_a_list() {
    if !installed() {
        return;
    }
    let analysis = Machine::analyze(
        r"\documentclass{article}
\begin{document}
\item
\begin{enumerate}
\item hi
\end{enumerate}
\end{document}",
        None,
        &crate::support::config(),
    );
    let (records, _) =
        query::explain(&analysis, &["item".to_string()], false).unwrap_or_else(|e| panic!("did not explain: {e}"));
    assert_eq!(records.len(), 2, "records: {records:?}");
    let outside = records
        .iter()
        .find(|r| str_field(r, "context") == Some("outside environments"))
        .unwrap_or_else(|| panic!("no outside-environments meaning: {records:?}"));
    assert!(
        str_field(outside, "error").is_some_and(|e| e.contains("item")),
        "\\item outside any list should carry the kernel's own error: {outside:?}"
    );
    let inside = records
        .iter()
        .find(|r| str_field(r, "context").is_some_and(|c| c.contains("enumerate")))
        .unwrap_or_else(|| panic!("no in-enumerate meaning: {records:?}"));
    assert!(str_field(inside, "error").is_none(), "\\item inside enumerate should not carry that error: {inside:?}");
}

#[test]
fn item_context_meanings_show_with_no_document_uses_at_all() {
    // The smallest document uses `\item` nowhere, so no real use's context can be read;
    // the distinct meanings still show, found by entering each environment worth trying
    // in a sandbox and calling `\item` there (crates/core/src/analysis/probe.rs).
    if !installed() {
        return;
    }
    let analysis = Machine::analyze(
        "\\documentclass{article}\n\\begin{document}\n\\end{document}\n",
        None,
        &crate::support::config(),
    );
    let (records, _) =
        query::explain(&analysis, &["item".to_string()], false).unwrap_or_else(|e| panic!("did not explain: {e}"));
    assert!(records.len() > 1, "should find more than one meaning by probing: {records:?}");
    // Merged with every other environment the probe found that raises the
    // same error `\item` does with nothing open at all — still starts with
    // "outside environments", since that is always among them.
    let outside = records
        .iter()
        .find(|r| str_field(r, "context").is_some_and(|c| c.starts_with("outside environments")))
        .unwrap_or_else(|| panic!("no outside-environments meaning: {records:?}"));
    assert!(
        str_field(outside, "error").is_some_and(|e| e.contains("item")),
        "\\item outside any list should carry the kernel's own error, probed: {outside:?}"
    );
    // `itemize`, `enumerate` and `description` are all built on `\trivlist`,
    // which sets up what `\item` needs before it is ever called there.
    for name in ["itemize", "enumerate", "description"] {
        // the probe must find each list: a missing one would leave nothing to check
        let record = records
            .iter()
            .find(|r| str_field(r, "context").is_some_and(|c| c.contains(name)))
            .unwrap_or_else(|| panic!("the probe found no {name} meaning: {records:?}"));
        assert!(str_field(record, "error").is_none(), "\\item in {name} should not error: {record:?}");
    }
}

/// Uses that all went through decide: the probe's call in text mode is no
/// meaning of a math alphabet the document only uses in math.
#[test]
fn a_command_used_only_where_it_works_carries_no_probed_error() {
    if !installed() {
        return;
    }
    let analysis = Machine::analyze(
        "\\documentclass{article}\n\\begin{document}\n\\begin{equation}\\mathcal{A}\\end{equation}\n\\[\\mathcal{B}\\]\n\\end{document}\n",
        None,
        &crate::support::config(),
    );
    let (records, _) =
        query::explain(&analysis, &["mathcal".to_string()], false).unwrap_or_else(|e| panic!("did not explain: {e}"));
    assert!(records.iter().all(|r| str_field(r, "error").is_none()), "{records:?}");
}

/// Only an argument the command reads on to a release check is a date: the
/// default of `\newcommand`'s optional argument is none.
#[test]
fn a_definitions_default_is_no_release_date() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(
        "\\documentclass{article}\n\\newcommand{\\foo}[1][x]{#1}\n\\begin{document}\\foo\\end{document}",
        None,
        &cfg,
    );
    let newcommand = explain_one(&analysis, "newcommand");
    let types = newcommand.get("types").map(ToString::to_string).unwrap_or_default();
    assert!(!types.contains("date"), "{newcommand:?}");
}

/// The bare probe hands `.` to `\end`'s argument, so `\end{.}` mismatches
/// whatever is open: an error about the probe's argument, not a meaning.
#[test]
fn end_has_one_meaning_and_no_probed_error() {
    if !installed() {
        return;
    }
    let analysis = Machine::analyze(
        "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n",
        None,
        &crate::support::config(),
    );
    let (records, _) =
        query::explain(&analysis, &["end".to_string()], false).unwrap_or_else(|e| panic!("did not explain: {e}"));
    assert_eq!(records.len(), 1, "{records:?}");
    assert!(str_field(&records[0], "error").is_none(), "{records:?}");
}

#[test]
fn macro_redefined_inside_a_custom_environment_is_a_distinct_meaning() {
    let analysis = analyze_kernel(
        r"\newcommand{\greet}{hello}
\newenvironment{loud}{\renewcommand{\greet}{HELLO}}{}
\begin{loud}\greet\end{loud}
\greet",
    );
    let (records, _) =
        query::explain(&analysis, &["greet".to_string()], false).unwrap_or_else(|e| panic!("did not explain: {e}"));
    assert_eq!(records.len(), 2, "records: {records:?}");
    let outside = records
        .iter()
        .find(|r| str_field(r, "body") == Some("hello"))
        .unwrap_or_else(|| panic!("no outside meaning: {records:?}"));
    assert_eq!(str_field(outside, "context"), Some("outside environments"));
    let inside = records
        .iter()
        .find(|r| str_field(r, "body") == Some("HELLO"))
        .unwrap_or_else(|| panic!("no inside meaning: {records:?}"));
    assert!(str_field(inside, "context").is_some_and(|c| c.contains("loud")), "{inside:?}");
}

#[test]
fn kernel_local_definition_inside_an_environment_is_a_distinct_meaning() {
    // `\list` (ltlists.dtx) runs `\def\@itemlabel{#1}` once per list environment: kernel code
    // re-run at the same source site, with a different label each time (`\@itemlabel` has no
    // meaning outside a list). Two real uses here, so two distinct meanings, one mechanism.
    if !installed() {
        return;
    }
    let analysis = Machine::analyze(
        r"\documentclass{article}
\begin{document}
\begin{itemize}
\item x
\end{itemize}
\begin{enumerate}
\item y
\end{enumerate}
\end{document}",
        None,
        &crate::support::config(),
    );
    let (records, _) = query::explain(&analysis, &["@itemlabel".to_string()], false)
        .unwrap_or_else(|e| panic!("did not explain: {e}"));
    assert_eq!(records.len(), 2, "records: {records:?}");
    let bodies: std::collections::HashSet<Option<&str>> = records.iter().map(|r| str_field(r, "body")).collect();
    assert_eq!(bodies.len(), 2, "itemize and enumerate should read \\@itemlabel differently: {records:?}");
    for record in &records {
        let context = str_field(record, "context").unwrap_or_default();
        assert!(
            context.contains("list") || context.contains("itemize") || context.contains("enumerate"),
            "should name the list-making mechanism or an environment that uses it: {record:?}"
        );
    }
}

#[test]
fn identical_redefinitions_in_different_environments_are_one_meaning() {
    let analysis = analyze_kernel(
        r"\newcommand{\shout}{HI}
\newenvironment{loud}{\renewcommand{\shout}{HI}}{}
\begin{loud}\shout\end{loud}",
    );
    let (records, _) =
        query::explain(&analysis, &["shout".to_string()], false).unwrap_or_else(|e| panic!("did not explain: {e}"));
    assert_eq!(records.len(), 1, "same meaning in both places should be one record: {records:?}");
    assert_eq!(str_field(&records[0], "context"), Some("outside environments, in loud"));
}

/// Bug class pinned: a fact was made again once 256 others stood after it, so which ones a run held hung on what it had
/// replayed, and a run after an edit held others than a fresh one.
#[test]
fn a_context_fact_is_made_once() {
    let analysis = analyze_kernel(
        r"\makeatletter
\newcommand{\setgreet}{\def\greet{hi}}
\newenvironment{first}{\setgreet}{}
\newenvironment{second}{\setgreet}{}
\begin{first}\end{first}
\begin{second}\end{second}
\begin{second}\end{second}
\count@=0
\loop\ifnum\count@<300 \advance\count@ 1 \expandafter\def\csname filler\the\count@\endcsname{}\repeat
\begin{second}\end{second}",
    );
    let greet = analysis.facts.defs.iter().filter(|d| analysis.interner.name(d.name) == "greet").count();
    assert_eq!(greet, 2, "one for first, one for second");
}

/// One definition site run in a second environment, the name undefined the first time and
/// defined the second: each fact says whether it redefined the name then. `\@currenvir` is
/// defined by its own change of environment. Pins that what only a fact tells is still asked
/// before the new meaning is set, and for every run that makes a fact.
#[test]
fn each_context_fact_tells_whether_it_redefined_the_name() {
    let analysis = analyze_kernel(
        r"\makeatletter
\newcommand{\setgreet}{\gdef\greet{hi}}
\newenvironment{first}{\setgreet}{}
\newenvironment{second}{\setgreet}{}
\begin{first}\end{first}
\begin{first}\end{first}
\begin{second}\end{second}",
    );
    let greet: Vec<bool> = (analysis.facts.defs.iter())
        .filter(|d| analysis.interner.name(d.name) == "greet")
        .map(|d| d.redefines)
        .collect();
    assert_eq!(greet, [false, true], "new in `first`, redefined in `second`");
}

/// latex.ltx `\let`s `\documentclass` to `\@twoclasseserror` once a class
/// is loaded. The preamble view must show the meaning the call ran with:
/// an optional argument and a mandatory one, not the error's `#1#{`.
#[test]
fn documentclass_explains_the_meaning_it_was_called_with() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(r"\documentclass{article}\begin{document}\end{document}", None, &cfg);
    let record = explain_one(&analysis, "documentclass");
    let body = str_field(&record, "body").unwrap_or_default();
    assert!(!body.contains("Two"), "the call's meaning, not the error it became: {body}");
    assert_eq!(str_field(&record, "effective"), Some(r"\documentclass[1]{2}[3]"), "an optional argument");
}

/// A macro that redefines itself when it runs (`\documentclass`,
/// `\@onlypreamble` lists, one-shot hooks) is marked `once`, from what the
/// run saw its expansion do.
#[test]
fn a_self_redefining_macro_is_marked_once() {
    let analysis = analyze(r"\def\foo{\global\let\foo\relax x}\def\bar{x}\foo\bar");
    assert_eq!(explain_one(&analysis, "foo").get("once"), Some(&json!(true)));
    assert_eq!(explain_one(&analysis, "bar").get("once"), None);
}

#[test]
fn a_list_tex_inserts_charges_nothing_to_the_macro_that_set_it_off() {
    // `\everypar` starts at the paragraph `\twice` begins (tex.web § 1091),
    // and its last token is read after the list has ended (§ 390).
    let analysis = analyze(r"\def\foo{}\def\bar{}\everypar{\foo\bar}\def\twice#1{#1#1}\twice{ab}");
    assert_eq!(explain_one(&analysis, "twice").get("expands"), None);
}

/// A macro no use typed takes the types its body's assignments and
/// scanners give its parameters ([`satex::analysis::roles`]).
#[test]
fn a_body_types_the_parameters_it_assigns() {
    let analysis = analyze(
        r"\def\setlen#1#2{#1#2\relax}\def\hsp#1{\hskip#1\relax}\def\setc#1#2{\global\csname c@#1\endcsname#2\relax}\countdef\n=10 \def\setn#1{\n=#1}\def\pair#1#2{#1#2}\def\twice#1{#1#1\relax}",
    );
    let types = |name: &str| explain_one(&analysis, name).get("types").cloned().unwrap_or_default();
    assert_eq!(types("setlen"), json!(["#1 register", "#2 quantity"]));
    assert_eq!(types("hsp"), json!(["#1 glue"]));
    assert_eq!(types("setc"), json!(["#1 name", "#2 quantity"]));
    assert_eq!(types("setn"), json!(["#1 number"]));
    // Text then text is no assignment.
    assert_eq!(types("pair"), Json::Null);
    assert_eq!(types("twice"), Json::Null);
}

/// The kernel's `\setlength` is typed though the document never calls it.
#[test]
fn an_uncalled_kernel_macro_is_typed_by_its_body() {
    let analysis = analyze_kernel(r"\relax");
    let record = explain_one(&analysis, "setlength");
    assert_eq!(record.get("types"), Some(&json!(["#1 register", "#2 quantity"])), "{record:?}");
}

/// Types name each argument by its place in the usage line, optional ones
/// counted: a loading command's options are a key list, its name a file. A
/// command that defines a control sequence reads one, a conditional for
/// `\newif`: `\if⟨name⟩`, typed `conditional`.
#[test]
fn types_count_optional_arguments_and_type_a_control_sequence() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze("\\documentclass{article}\n\\begin{document}\\end{document}", None, &cfg);
    for (name, ty) in [("usepackage", "package (.sty)"), ("documentclass", "class (.cls)")] {
        let records = query::explain(&analysis, &[name.to_string()], false).unwrap().0;
        assert!(
            records.iter().any(|r| r.get("types")
                == Some(&json!(["#1 options".to_string(), format!("#2 {ty}"), "#3 date, at least".to_string()]))),
            "{name}: {records:?}"
        );
    }
    let newif = explain_one(&analysis, "newif");
    assert_eq!(newif.get("signature"), Some(&json!("\\if⟨name⟩")), "{newif:?}");
    assert_eq!(newif.get("types"), Some(&json!(["#1 conditional"])), "{newif:?}");
}

/// The name `\newcommand{\x}` defines is read from the first braced group;
/// that group is no numbered argument, so its type stays off the body.
#[test]
fn the_defined_name_types_no_numbered_argument() {
    if !installed() {
        return;
    }
    let analysis = Machine::analyze(
        "\\documentclass{article}\n\\newcommand{\\greet}[1]{Hello, #1!}\n\\begin{document}\\greet{you}\\end{document}",
        None,
        &crate::support::config(),
    );
    let record = explain_one(&analysis, "newcommand");
    let types = record.get("types").cloned().unwrap_or_default().to_string();
    assert!(!types.contains("control sequence"), "{record:?}");
}

/// satex's line about a kernel macro is about the kernel's: the document's own `\bar` got "Puts a bar
/// over math." though it draws a rule.
#[test]
fn a_redefined_kernel_name_loses_the_kernels_description() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let source = r"\documentclass{article}\def\bar#1{\rule{#1}{1pt}}\begin{document}\bar{2pt}\end{document}";
    let analysis = Machine::analyze(source, None, &cfg);
    assert_eq!(str_field(&explain_one(&analysis, "bar"), "does"), None);
    assert!(str_field(&explain_one(&analysis, "hat"), "does").is_some());
}

#[test]
fn description_for_a_primitive_and_a_kernel_macro() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(r"\documentclass{article}\begin{document}\end{document}", None, &cfg);
    for name in ["endcsname", "section"] {
        let does = str_field(&explain_one(&analysis, name), "does").map(str::to_owned);
        assert!(does.is_some_and(|d| d.len() > 10), "\\{name} lacks a description");
    }
}

#[test]
fn every_builtin_primitive_has_a_description() {
    use satex::project::config::Engine::{EUpTeX, LuaTeX, PdfTeX, Tex, XeTeX};
    let mut missing: Vec<&str> = [Tex, PdfTeX, LuaTeX, XeTeX, EUpTeX]
        .into_iter()
        .flat_map(|e| satex::engine::builtins::primitive_names(e).keys().map(String::as_str))
        .filter(|n| satex::queries::query::describe(n).is_none())
        .collect();
    missing.sort_unstable();
    missing.dedup();
    assert!(
        missing.is_empty(),
        "{} primitives have no description in their entry (crates/tex/src/engine/engines):\n{}",
        missing.len(),
        missing.join("\n")
    );
}

#[test]
fn expands_splits_always_from_conditional_arms() {
    // Meanings decide: `\ifx` opens an arm and `\fi` closes it, so `\p` and
    // the test run whatever it says and `\q` only in the taken arm.
    let analysis = analyze(r"\def\p{P}\def\q{Q}\def\r{R}\def\a{\p\ifx\p\p\q\else\r\fi\p}\a");
    let record = explain_one(&analysis, "a");
    let names = |field| -> Vec<&str> {
        record.get(field).and_then(Json::as_array).map_or(vec![], |a| a.iter().map(|v| v.as_str().unwrap()).collect())
    };
    assert_eq!(names("expands"), vec![r"\p", r"\ifx"]);
    assert_eq!(names("may_expand"), vec![r"\q"]);
}

/// What a macro's expansion gives where TeX reads a quantity.
#[test]
fn a_macro_yields_the_quantity_its_body_gives() {
    let analysis =
        analyze(r"\countdef\n=10 \dimendef\d=11 \def\v{\the\n}\def\w{\the\d}\def\x{3pt}\def\y{12}\def\z{a}\v\w\x\y\z");
    let yields = |name| str_field(&explain_one(&analysis, name), "yields").map(str::to_string);
    let got: Vec<Option<String>> = ["v", "w", "x", "y", "z"].into_iter().map(yields).collect();
    let want: Vec<Option<String>> =
        ["number", "dimen", "dimen", "number"].iter().map(|t| Some(t.to_string())).chain([None]).collect();
    assert_eq!(got, want);
}

/// A number the run did not know (`\year` with the clock unknown) is no
/// command a macro expands.
#[test]
fn expands_lists_no_unknown_value() {
    let analysis = analyze("%\\satex@configure{clock=unknown}\n\\def\\y{\\ifnum\\year>0 \\the\\year\\fi}\\y");
    let record = explain_one(&analysis, "y");
    let all: Vec<&str> = ["expands", "may_expand"]
        .iter()
        .filter_map(|f| record.get(*f).and_then(Json::as_array))
        .flatten()
        .filter_map(Json::as_str)
        .collect();
    assert!(all.iter().all(|n| !n.contains("unknown")), "{all:?}");
    assert!(all.contains(&r"\the"), "{all:?}");
}

/// What a command's calls leave defined: the public name after the call's
/// group, the internal one folded apart, the local one inside it not at all.
/// A name only `\csname` can build (`\f/1`, a font's `\<-6>msam5`) is no one's to write: listed nowhere.
#[test]
fn creates_lists_what_the_calls_leave_defined() {
    let analysis = analyze(
        r"\catcode`\@=11 \def\mk{\gdef\made{x}\gdef\in@ner{y}\expandafter\gdef\csname f/1\endcsname{}{\def\gone{z}}}\mk",
    );
    let record = explain_one(&analysis, "mk");
    let names = |field| -> Vec<&str> {
        record.get(field).and_then(Json::as_array).map_or(vec![], |a| a.iter().map(|v| v.as_str().unwrap()).collect())
    };
    assert_eq!(names("creates"), vec![r"\made"]);
    assert_eq!(names("creates_internal"), vec![r"\in@ner"]);
}

/// A kernel macro that took a primitive's name is described as itself,
/// and `\def` shows its TeXbook syntax, not an argument shape.
#[test]
fn kernel_end_and_primitive_def_read_as_themselves() {
    let analysis = analyze_kernel(r"\documentclass{article}\begin{document}x\end{document}");
    assert_eq!(str_field(&explain_one(&analysis, "end"), "does"), Some("Ends an environment."));
    let def = explain_one(&analysis, "def");
    assert!(str_field(&def, "syntax").is_some_and(|s| s.contains("⟨parameter text⟩")), "{def:?}");
    assert_eq!(str_field(&def, "signature"), None);
}

/// The comment block above a definition documents it and its arguments,
/// wherever the definition is explained.
#[test]
fn a_definition_carries_its_source_comment() {
    let dir = crate::support::scratch_dir(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/explain-comment"),
    );
    let file = dir.join("a.tex");
    std::fs::write(&file, "% Greets someone.\n% #1 is the name to greet\n\\def\\foo#1{Hello #1}\n\\foo{World}\n")
        .unwrap();
    let out = crate::support::satex()
        .args(["query", "explain", "-f", file.to_str().unwrap(), "\\foo", "--no-packages", "--no-classes"])
        .output()
        .expect("satex runs");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("Greets someone."), "{text}");
    assert!(text.contains("⟨arg1⟩ is the name to greet"), "{text}");
}

fn chain_of(record: &Record) -> Vec<(String, String)> {
    let steps = record.get("chain").and_then(Json::as_array).cloned().unwrap_or_default();
    steps
        .iter()
        .map(|s| {
            let text = |k: &str| s.get(k).and_then(Json::as_str).unwrap_or_default().to_string();
            (text("role"), text("package"))
        })
        .collect()
}

#[test]
fn a_package_overwriting_a_package_shows_the_whole_chain() {
    if !installed() {
        return;
    }
    let analysis =
        analyze_latex("\\documentclass{article}\n\\usepackage{hyperref}\n\\begin{document}\nx\n\\end{document}\n");
    let record = explain_one(&analysis, "ref");
    let chain = chain_of(&record);
    let packages: Vec<&str> = chain.iter().map(|(_, p)| p.as_str()).collect();
    assert_eq!(packages.first(), Some(&"kernel"), "{chain:?}");
    // hyperref's own `\let\ref` is a scoped copy in `\pdfstringdef`, no definition.
    // Before 2020 hyperref defines `\ref` itself and nameref skips its own.
    let last = if crate::support::installed_file_has("hyperref.sty", "\\DeclareRobustCommand\\ref{") {
        "hyperref"
    } else {
        "nameref"
    };
    assert_eq!(packages, ["kernel", last], "{chain:?}");
    assert_eq!(chain.last().map(|(r, _)| r.as_str()), Some("in force"));
}

#[test]
fn redefining_a_kernel_name_in_the_document_is_kernel_then_document() {
    if !installed() {
        return;
    }
    let analysis =
        analyze_latex("\\documentclass{article}\n\\renewcommand\\emph[1]{X}\n\\begin{document}\n\\end{document}\n");
    let chain = chain_of(&explain_one(&analysis, "emph"));
    assert_eq!(chain.first().map(|(_, p)| p.as_str()), Some("kernel"), "{chain:?}");
    assert_eq!(chain.last().map(|(r, _)| r.as_str()), Some("in force"), "{chain:?}");
    let record = explain_one(&analysis, "emph");
    let steps = record["chain"].as_array().unwrap();
    assert_eq!(steps.last().unwrap()["package"], Json::Null, "the document is no package");
}

#[test]
fn a_let_saved_original_is_named_on_the_step_it_saved() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex(
        "\\documentclass{article}\n\\makeatletter\n\\let\\my@emph\\emph\n\\renewcommand\\emph[1]{Y\\my@emph{#1}}\n\\makeatother\n\\begin{document}\n\\end{document}\n",
    );
    let record = explain_one(&analysis, "emph");
    let steps = record["chain"].as_array().expect("a chain");
    assert_eq!(steps[0]["saved"], json!([r"\my@emph"]), "{steps:?}");
}

#[test]
fn a_name_defined_once_has_no_chain() {
    let analysis = analyze(r"\def\once{x}");
    assert!(explain_one(&analysis, "once").get("chain").is_none());
}

/// A counter's card carries the value the run ended with: what a float placement's `topnumber` allows.
#[test]
fn a_count_register_explains_with_its_value() {
    let analysis = analyze_kernel(r"\newcounter{shown}\setcounter{shown}{7}");
    assert_eq!(explain_one(&analysis, "c@shown").get("value"), Some(&json!(7)));
}

/// A body as `type_plugins.pretty` prints it, `width` wide.
fn pretty(analysis: &Analysis, name: &str, width: usize) -> String {
    let mac = analysis.env.meaning(analysis.interner.lookup(name).unwrap()).as_macro().cloned().unwrap();
    satex::queries::pretty::print(&mac.replacement_text, &analysis.interner, &|s| analysis.env.meaning(s), width)
}

/// Real kernel and package macros: one statement per line, the arguments each meaning reads kept
/// with it, conditionals and groups indented, a body that fits one line as it was.
#[test]
fn pretty_prints_kernel_and_package_bodies() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex("\\documentclass{article}\\usepackage{hyperref}\\begin{document}\\end{document}");
    assert_eq!(
        pretty(&analysis, "@ifnextchar", 30),
        "\\let\\reserved@d=#1\n\\def\\reserved@a{#2}\n\\def\\reserved@b{#3}\n\\futurelet\\@let@token\\@ifnch"
    );
    assert_eq!(pretty(&analysis, "@testopt", 60), "\\kernel@ifnextchar[{#1}{#1[{#2}]}");
    assert_eq!(
        pretty(&analysis, "@protected@testopt", 60),
        "\\ifx\\protect\\@typeset@protect\n  \\expandafter\\@testopt\n\\else\n  \\@x@protect#1\n\\fi"
    );
    // hyperref's: the long \edef's group opened over lines, the \csname kept with its \endcsname
    let star = pretty(&analysis, "HyRef@StarSetRef", 60);
    assert!(star.contains("\\edef\\x{\n  \\endgroup\n  \\noexpand\\HyRef@@StarSetRef\n  \\expandafter\\noexpand\\csname r@\\x\\endcsname{\\x}\n}"), "{star}");
}

/// Edge cases: braces and `#` in arguments, catcode-other braces, a key list, a very long body.
#[test]
fn pretty_prints_edge_cases() {
    let analysis = analyze(concat!(
        "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 ",
        "\\def\\set#1#2{\\def\\x##1{{#1}}}",
        "\\def\\keys{\\set{alpha=1,beta={2,3},gamma=a long value here,delta=another long value}{x}}",
        "\\edef\\other{\\string{x\\string}}\\def\\group{{x}}",
        "\\def\\many{\\set{a}{b}\\set{c}{d}\\set{e}{f}\\set{g}{h}\\set{i}{j}\\set{k}{l}\\set{m}{n}}",
    ));
    // a key list too long for a line: one key per line, the braced value whole
    assert_eq!(
        pretty(&analysis, "keys", 40),
        "\\set{\n  alpha=1,\n  beta={2,3},\n  gamma=a long value here,\n  delta=another long value\n}{x}"
    );
    // `#` parameters doubled inside, the inner group kept
    assert_eq!(pretty(&analysis, "set", 20), "\\def\\x##1{{#1}}");
    // a catcode-other `{` opens no group
    assert_eq!(pretty(&analysis, "other", 2), "{x}");
    assert_eq!(pretty(&analysis, "group", 2), "{\n  x\n}");
    // a long body: one call with its two arguments per line
    assert_eq!(pretty(&analysis, "many", 40).lines().count(), 7);
}

/// A name the run gave no meaning still gets an answer.
/// Bug pinned: `satex query explain \nosuch` printed nothing at all and exited 0,
/// the same as a run that never got to look.
#[test]
fn explaining_a_name_nothing_defines_says_so() {
    let analysis = crate::support::analyze_plain("\\def\\known{1}");
    let (records, hints) =
        satex::queries::query::explain(&analysis, &["\\nosuch".into(), "known".into()], false).unwrap();
    assert!(records.iter().any(|r| r["name"] == "\\known"), "{records:?}");
    assert_eq!(hints, ["`\\nosuch` has no meaning the run gave it"], "{records:?}");
}

/// `\csname k\pdfunescapehex{…}\endcsname` over a random number may spell `\kB`, so the end of the run may hold one no
/// binding names. `\jB` it never is.
#[test]
fn a_name_built_of_unknown_text_may_have_a_meaning() {
    let analysis = crate::support::analyze_plain(
        r"\expandafter\def\csname k\pdfunescapehex{\number\pdfuniformdeviate 10000}\endcsname{}",
    );
    let (records, hints) = satex::queries::query::explain(&analysis, &["\\kB".into(), "jB".into()], false).unwrap();
    assert!(records.is_empty(), "{records:?}");
    assert!(hints.len() == 2 && hints[0].starts_with("`\\kB` may have a meaning"), "{hints:?}");
    assert_eq!(hints[1], "`\\jB` has no meaning the run gave it");
}

/// `\csname\string\kB\endcsname` is `\kB` where an unknown `\escapechar` prints nothing (pdftex: defined on half the
/// seeds), and the run knows both: one path each.
#[test]
fn a_name_printed_under_an_unknown_escape_character_is_defined_on_some_paths() {
    let analysis = crate::support::analyze_plain(
        r"\escapechar=\ifnum\pdfuniformdeviate 2=0 -1 \else 47 \fi \expandafter\def\csname\string\kB\endcsname{}",
    );
    let (records, hints) = satex::queries::query::explain(&analysis, &["\\kB".into(), "kC".into()], false).unwrap();
    assert!(records.len() == 1 && records[0]["defined"] == "on some paths", "{records:?}");
    assert_eq!(hints, ["`\\kC` has no meaning the run gave it"]);
}

/// The text from the column `record` points at to its line's end.
fn pointed_text(record: &Record) -> String {
    let path = str_field(record, "path").expect("a path");
    let line = record["line"].as_u64().expect("a line") as usize;
    let col = record["col"].as_u64().expect("a column") as usize;
    assert!(col >= 1, "columns count from 1: {record:?}");
    let text = std::fs::read_to_string(path).unwrap();
    text.lines().nth(line - 1).unwrap().chars().skip(col - 1).collect()
}

/// A kernel command a kernel macro defines for a name it was handed
/// (`\DeclareTextFontCommand{\textit}` reaching the `\edef#1` inside
/// `\declare@robustcommand@auxiii`) stands where the name was written.
/// The site was the `\edef`'s when both are in `latex.ltx`: only a name
/// from another file moved it.
#[test]
fn a_kernel_command_made_for_a_handed_name_stands_at_its_declaration() {
    if !installed() {
        return;
    }
    let analysis = analyze_kernel(r"\relax");
    for name in ["textit", "textbf", "emph"] {
        let record = explain_one(&analysis, name);
        let rest = pointed_text(&record);
        assert!(rest.starts_with(&format!("\\{name}")), "\\{name} points at {rest:?}: {record:?}");
    }
}

/// The format cache keeps the column of each kernel definition: a run
/// that installs the kernel from its cache points at `\label`'s line and
/// column as the run that read `latex.ltx` did, never at column 0.
#[test]
fn kernel_sites_from_the_format_cache_keep_their_column() {
    if !installed() {
        return;
    }
    // Twice: the second run installs the format from its cache.
    for _ in 0..2 {
        let record = explain_one(&analyze_kernel(r"\relax"), "label");
        let rest = pointed_text(&record);
        assert!(rest.contains("\\label"), "points at {rest:?}: {record:?}");
    }
}

/// An empty name is refused with what to give instead: it once looked up the null control
/// sequence and printed "`\` has 2 definitions. ... `\` has no meaning". Pins that answer.
#[test]
fn an_empty_name_is_refused() {
    let analysis = analyze_kernel(r"\def\x{}");
    for name in ["", "  "] {
        let e = query::explain(&analysis, &[name.to_string()], false).unwrap_err();
        assert!(e.contains("give a name"), "{e}");
    }
}

/// Bug: `\tleapy` showed no documentation though `comment` held it, and a name nothing documents said nothing of why.
#[test]
fn explain_gives_the_comment_or_the_sources_asked() {
    let dir = crate::support::scratch_dir(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/explain-said"),
    );
    let file = dir.join("a.tex");
    std::fs::write(&file, "\\def\\tleapy{}% Special leap year.\n\\def\\bare#1{#1}\n\\tleapy\\bare{x}\n").unwrap();
    let explain = |name: &str| {
        let out = crate::support::satex()
            .args([
                "query",
                "explain",
                "-f",
                file.to_str().unwrap(),
                name,
                "--no-packages",
                "--no-classes",
                "--format",
                "json",
            ])
            .output()
            .expect("satex runs");
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        serde_json::from_str::<Json>(&text).unwrap_or_else(|e| panic!("{e}: {text}"))
    };
    let leap = explain("\\tleapy");
    assert_eq!(leap[0]["does"], "Special leap year.", "{leap}");
    assert_eq!(leap[0]["does_from"], "the source comment");
    let bare = explain("\\bare");
    assert!(bare[0].get("does").is_none());
    assert!(bare[0]["tried"].as_array().is_some_and(|t| !t.is_empty()), "{bare}");
}

/// `explain '~'` asks about the character the document writes, the active tie, not the
/// accent `\~` that a backslash would name. Bug pinned: both were looked up as the name `~`.
#[test]
fn a_bare_active_character_is_the_active_one() {
    let analysis = analyze_kernel(r"\documentclass{article}\begin{document}a~b\end{document}");
    let tie = explain_one(&analysis, "~");
    assert_eq!(str_field(&tie, "name"), Some("~"), "{tie:?}");
    let accent = explain_one(&analysis, r"\~");
    assert_ne!(str_field(&accent, "name"), Some("~"), "{accent:?}");
}

#[test]
fn a_probe_that_learns_nothing_claims_no_exact_count() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex(r"\documentclass{article}\begin{document}$\sqrt{2}$\end{document}");
    let record = explain_one(&analysis, "sqrt");
    assert_ne!(record["takes"]["max"], json!(0), "{}", record["takes"]);
}

/// Explains `names` in `source` through the CLI, as a person reads it: the text lines.
fn explained(dir: &str, file: &str, source: &str, names: &[&str]) -> String {
    let dir = crate::support::scratch_dir(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch").join(dir),
    );
    let path = dir.join(file);
    std::fs::write(&path, source).unwrap();
    let out = crate::support::satex()
        .args(["query", "explain", "-f", path.to_str().unwrap()])
        .args(names)
        .output()
        .expect("satex runs");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// An environment is written `\begin{name}…\end{name}`: its usage shows what `\begin` reads
/// before the body. A document's definition shows what the document wrote, not the kernel
/// helpers `\newenvironment` stored (`\@protected@testopt`). Pins `usage \mybox[..]{..}` and
/// `expands \@protected@testopt` for a user environment.
#[test]
fn an_environment_reads_as_begin_and_end() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\newenvironment{mybox}[2][default]{\\par\\textbf{#1}: #2\\par}{\\par}\n\
                  \\newenvironment{argless}{\\begin{center}}{\\end{center}}\n\\begin{document}\n\
                  \\begin{mybox}{one}Body\\end{mybox}\\begin{argless}A\\end{argless}\n\\end{document}\n";
    let text = explained("explain-env", "envs.tex", source, &["mybox", "argless"]);
    let usage = |name: &str| {
        text.lines().find(|l| l.trim_start().starts_with("usage") && l.contains(name)).unwrap_or_default().to_string()
    };
    assert!(usage("mybox").contains(r"\begin{mybox}[⟨") && usage("mybox").ends_with(r"\end{mybox}"), "{text}");
    assert!(usage("argless").contains(r"\begin{argless} … \end{argless}"), "{text}");
    assert!(!text.contains("@protected@testopt") && !text.contains("creates_internal"), "{text}");
}

/// The kernel is the installation's file, never a document's of the same name: a user's `plain.tex` is the
/// user's. Pins `\foo` of a document named plain.tex shown as "package kernel" with source2e as its manual.
#[test]
fn a_document_named_like_the_kernel_is_no_kernel() {
    if !installed() {
        return;
    }
    let text = explained("explain-plain", "plain.tex", "\\def\\foo#1{#1}\n\\foo{x}\n\\bye\n", &["\\foo"]);
    assert!(text.contains(r"\foo @ plain.tex") || text.contains(r"\foo @"), "{text}");
    assert!(!text.contains("kernel") && !text.contains("source2e"), "{text}");
}

/// The usage and `takes` lines of each of `names` explained in `source`, in order.
fn usage_takes(dir: &str, source: &str, names: &[&str]) -> Vec<(String, String)> {
    let text = explained(dir, "doc.tex", source, names);
    let field = |block: &str, key: &str| {
        block.lines().find_map(|l| l.trim_start().strip_prefix(key)).map(|v| v.trim().to_string()).unwrap_or_default()
    };
    let blocks: Vec<&str> = text.split("\n\\").collect();
    names
        .iter()
        .map(|n| {
            let block =
                blocks.iter().find(|b| b.trim_start_matches('\\').starts_with(&format!("{n} @"))).unwrap_or(&"");
            (field(block, "usage"), field(block, "takes"))
        })
        .collect()
}

/// Golden: an environment's usage is what `\begin` reads before its body, whatever grabs it.
/// amsmath's `\collect@@body` and an xparse `+b` read to `\end{name}`, which the probe offers
/// after the arguments, so the body is no argument. Pins `gather` and `align` with `takes 1-12`,
/// `note` (`O{x} m +b`) with the body as `{⟨arg3⟩}`, and environments shown as `\name`.
#[test]
fn environments_golden() {
    if !installed() {
        return;
    }
    let t1 = usage_takes("explain-golden-t1", T1, &["gather", "align", "tabular"]);
    assert_eq!(t1[0], (r"\begin{gather} … \end{gather}".into(), "0".into()));
    assert_eq!(t1[1], (r"\begin{align} … \end{align}".into(), "0".into()));
    assert_eq!(t1[2], (r"\begin{tabular}[⟨arg1⟩ = c]{⟨arg2⟩} … \end{tabular}".into(), "1-2".into()));
    if !crate::support::kernel_has("\\NewDocumentEnvironment") {
        return;
    }
    let envs = usage_takes("explain-golden-envs", ENVS, &["note", "mybox", "wrap", "argless"]);
    assert_eq!(envs[0], (r"\begin{note}[⟨arg1⟩ = x]{⟨arg2⟩} … \end{note}".into(), "1-2".into()));
    assert_eq!(envs[1], (r"\begin{mybox}[⟨arg1⟩ = default]{⟨arg2⟩} … \end{mybox}".into(), "1-2".into()));
    assert_eq!(envs[2], (r"\begin{wrap} … \end{wrap}".into(), "0".into()));
    assert_eq!(envs[3], (r"\begin{argless} … \end{argless}".into(), "0".into()));
}

/// Plain TeX reads an undelimited argument as one token or a group: `\def\foo#1{#1}` is used `\foo⟨arg1⟩`.
/// Pins `\foo{⟨arg1⟩}`, braces plain TeX does not need.
#[test]
fn a_plain_argument_has_no_braces() {
    if !installed() {
        return;
    }
    let got = usage_takes("explain-plain-usage", "\\def\\foo#1{#1}\n\\foo x\n\\bye\n", &["foo"]);
    assert_eq!(got[0], (r"\foo⟨arg1⟩".into(), "1".into()));
}

const T1: &str = r#"\documentclass{article}
\usepackage{amsmath}
\usepackage{tabularx}
\newcommand{\norm}[2][]{\left\|#1\right\|}
\begin{document}
\begin{align}
a &= b \\
c &= d
\end{align}
\begin{tabular}{ll}
x & y \\
\end{tabular}
\begin{itemize}
\item one
\end{itemize}
\norm{x}
\end{document}
"#;
const ENVS: &str = r#"\documentclass{article}
\usepackage{xparse}
\newenvironment{mybox}[2][default]{\par\textbf{#1}: #2\par}{\par}
\NewDocumentEnvironment{note}{O{x} m +b}{\par\emph{#1 #2}\par}{\par}
\newenvironment{wrap}{\begin{mybox}[opt]{arg}}{\end{mybox}}
\BeforeBeginEnvironment{quote}{\textbf{Q}}
\newenvironment{argless}{\begin{center}}{\end{center}}
\renewenvironment{quote}{\begin{center}}{\end{center}}
\begin{document}
\begin{mybox}{one}Body\end{mybox}
\begin{mybox}[o]{two}Body\end{mybox}
\begin{note}[k]{m}{verb \% text}\end{note}
\begin{wrap}Inside\end{wrap}
\begin{argless}A\end{argless}
\begin{mybox}{only}\end{mybox}
\begin{quote}Q\end{quote}
\end{document}
"#;

/// A color's name reads as one wherever the run formed xcolor's `\color@⟨name⟩` of it, whether by `\csname`
/// or by `\ifcsname` (`\colorlet`'s source test), and an error message naming it types nothing. Pins
/// `\colorlet{p}{nosuch}` and `\color{dup}` as color names, with no bare key nor declared key.
#[test]
fn colors_read_as_color_names() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{xcolor}\n\\definecolor{dup}{rgb}{1,0,0}\n\\begin{document}\n\
                  \\colorlet{p}{nosuch}\n\\color{dup}\\textcolor{dup}{q}\n\\end{document}\n";
    let text = explained("explain-colors", "colors.tex", source, &["colorlet", "color", "textcolor"]);
    let line = |key: &str, name: &str| {
        let block = text
            .split("\n\\")
            .find(|b| b.trim_start_matches('\\').starts_with(&format!("{name} @")))
            .unwrap_or_default();
        block.lines().find_map(|l| l.trim_start().strip_prefix(key)).map(|v| v.trim().to_string()).unwrap_or_default()
    };
    assert!(line("usage", "colorlet").ends_with("{⟨color name⟩}"), "{text}");
    assert!(line("types", "colorlet") == "#4 color name", "{text}");
    assert!(line("usage", "color").ends_with("{⟨color name⟩}"), "{text}");
    // xcolor.sty: `\def\textcolor#1#{\@textcolor{#1}}`, so the text up to the brace is an argument, and the name the next
    assert!(line("usage", "textcolor").starts_with(r"\textcolor⟨arg1⟩{⟨color name⟩}"), "{text}");
    assert_eq!(line("types", "textcolor"), "#2 color name", "{text}");
    assert!(["colorlet", "color", "textcolor"].iter().all(|n| !line("types", n).contains("key")), "{text}");
}

/// Text up to the next argument's brace may be empty, so a call needs only the braces. Bug: `\textcolor`, defined so by
/// color and xcolor, had no `args`, and completion wrote it without braces: the next letter joined its name.
#[test]
fn text_up_to_a_brace_is_left_out_of_a_call() {
    let analysis = analyze_kernel(
        "\\makeatletter\\def\\hue#1#{\\@hue{#1}}\\def\\@hue#1#2#3{\\message{#1}\\message{#2}#3}\\def\\upto#1#{\\message{#1}}\\makeatother",
    );
    let args = |name| explain_one(&analysis, name).get("args").and_then(|a| a.as_str()).map(str::to_string);
    assert_eq!(args("hue").as_deref(), Some("omm"));
    // the brace is left for no argument: what the call needs is not known
    assert_eq!(args("upto"), None);
}

/// A macro that calls itself on its own argument still takes that one argument: the recursive call
/// `\cnt{\numexpr#1-1\relax}` is a use, no second parameter. u09 saw `takes 2` and `signature ms`.
#[test]
fn a_recursive_one_argument_macro_takes_one_argument() {
    let analysis = analyze_kernel(r"\newcommand{\cnt}[1]{\ifnum#1>0 \cnt{\numexpr#1-1\relax}\fi}\cnt{2}");
    let record = explain_one(&analysis, "cnt");
    assert_eq!(record.get("takes"), Some(&json!({ "min": 1, "max": 1 })), "{record:?}");
}

/// One macro, one answer: `query definitions` lists every definition without probing its calls, and
/// said `\def\twice#1{#1#1}` takes "at least 1, the end not seen" where `explain` says 1. Both ask a call on
/// trial, which also sees what a command called last reads on (`\def\more#1{\twice}` takes two).
#[test]
fn definitions_and_explain_agree_on_takes() {
    let analysis = analyze("\\def\\twice#1{#1#1}\\def\\none{1}\\def\\more#1{\\twice}");
    let listed = |name: &str| {
        let rows = query::run(&analysis, query::Query::Definitions, &query::Filter::Always);
        rows.into_iter().find(|r| str_field(r, "name") == Some(name)).and_then(|r| r.get("takes").cloned())
    };
    for name in ["twice", "none"] {
        assert_eq!(listed(&format!("\\{name}")).as_ref(), explain_one(&analysis, name).get("takes"), "\\{name}");
    }
    assert_eq!(listed("\\twice"), Some(json!({ "min": 1, "max": 1 })));
    assert_eq!(listed("\\more"), Some(json!({ "min": 2, "max": 2 })));
}

#[test]
fn explain_at_a_place_before_the_definition_has_no_meaning() {
    let analysis = analyze("\\relax\n\\def\\twice#1{#1#1}\n\\twice{a}\n");
    let at = |place: &str| {
        let at = query::parse_explain_at(place).unwrap();
        query::explain_at(&analysis, &["\\twice".into(), "twice".into()], false, Some(&at)).unwrap()
    };
    let (records, hints) = at("1");
    assert!(records.is_empty(), "{records:?}");
    assert_eq!(hints.len(), 1, "said once, however often the name was given: {hints:?}");
    assert!(hints[0].contains("no meaning at 1"), "{hints:?}");
    for place in ["3", "3:1"] {
        let (records, _) = at(place);
        assert_eq!(str_field(&records[0], "body"), Some("#1#1"), "{place}");
    }
    // `\relax` is the kernel's throughout
    let relax = query::explain_at(&analysis, &["relax".into()], false, Some(&query::parse_explain_at("1").unwrap()));
    assert_eq!(relax.unwrap().0.len(), 1);
}

/// A register is read, not expanded: no count may call a used one unused.
#[test]
fn a_register_has_no_expansion_count() {
    let analysis = analyze(r"\countdef\n=10 \n=2 \message{\the\n}");
    let record = explain_one(&analysis, "n");
    assert!(record.get("name").is_some() && record.get("uses").is_none(), "{record:?}");
}

/// A robust command's body is no argument of the command itself. Bug: `#1` was typed `definition body`.
#[test]
fn a_robust_command_argument_is_no_definition_body() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex(r"\DeclareRobustCommand\rob[2]{#1#2}\rob{d}{e}");
    let record = explain_one(&analysis, "rob");
    // the arguments are named in the usage, so their kinds are in the record
    let usage = record.get("usage").and_then(|u| u.as_str());
    assert!(usage.is_some_and(|u| u.starts_with("\\rob{")), "{record:?}");
    assert!(!format!("{record:?}").contains("definition body"), "{record:?}");
}

/// Every query prints a value the run does not know by what it knows of it, a set of texts `{a|b}`, a number
/// `⟨0 to 9⟩`, else `⟨?⟩` or `…`: never satex's own name for it, a debug form or JSON.
///
/// Pins `explain` printing that name and the last arm of an undecided `\who` as its body, and `tagging` printing
/// `{"kind":"text","text":"active"}`. The document has each kind of unknown: a set, a number, a dimension, typed text,
/// a name built around one, and a name one path alone defines.
#[test]
fn no_query_prints_an_internal_name_of_an_unknown_value() {
    if !installed() {
        return;
    }
    use satex::cli::render::{Detail, Links, fields, table};
    use satex::queries::query::{Filter, Query};
    let a = analyze_latex(
        "\\DocumentMetadata{lang=en,tagging=on}\n\\documentclass{article}\n\\newif\\ifbig\n\
         \\ifnum\\pdfelapsedtime>100000 \\bigtrue \\def\\who{Alice}\\newcommand{\\only}{x}\\else \\def\\who{Bob}\\fi\n\
         \\newcount\\n \\n=\\pdfuniformdeviate 10\n\\edef\\val{\\the\\n}\n\\newdimen\\w \\w=\\n pt\\edef\\wide{\\the\\w}\n\
         \\newcommand\\size{\\ifbig large\\else small\\fi}\\edef\\sets{<\\ifbig a\\else b\\fi>}\\edef\\file{\\pdffiledump length 3 {article.cls}}\n\
         \\expandafter\\def\\csname at\\the\\n\\endcsname{\\val}\\newtoks\\t \\t=\\expandafter{\\val}\n\
         \\begin{document}\nHello \\who, \\val, \\wide. \\ifbig Big text.\\fi\\label{l\\val}\\ref{l\\val}\\typeout{\\val}\n\
         \\csname at\\the\\n\\endcsname\\section{\\val}\\end{document}\n",
    );
    let names: Vec<String> =
        ["who", "only", "val", "w", "wide", "sets", "file", "t"].iter().map(|n| n.to_string()).collect();
    let mut answers: Vec<(String, Vec<Record>)> =
        Query::ALL.iter().map(|&(name, query)| (name.to_string(), query::run(&a, query, &Filter::Always))).collect();
    answers.push(("explain".into(), query::explain(&a, &names, false).expect("names").0));
    answers.push(("explain --all".into(), query::explain(&a, &names, true).expect("names").0));
    answers.push(("summary".into(), vec![query::summary_json(&a).as_object().expect("an object").clone()]));
    // the queries `run` answers with nothing: they take a text, a name or a folder
    for text in ["1", "a", "Alice"] {
        answers.push((format!("produces {text}"), query::produces(&a, "", text)));
    }
    for name in ["documentclass", "section", "hypersetup", "at"] {
        answers.push((format!("options {name}"), query::options(&a, name)));
    }
    let dir = crate::support::tmp_root().join(format!("satex-own-names-{}", std::process::id()));
    let copied = "\\def\\who{\\ifx\\a\\b\\c\\else\\setbox4\\hbox{\\d}\\marks3{\\e}\\fi}\n".repeat(20);
    for package in ["one", "two"] {
        std::fs::create_dir_all(dir.join(package)).unwrap();
        std::fs::write(dir.join(package).join(format!("{package}.sty")), &copied).unwrap();
    }
    let asked = satex::cli::clones::Asked {
        paths: std::slice::from_ref(&dir),
        installed: false,
        against: &[],
        packages: &[],
        all: true,
    };
    let clones = satex::cli::clones::run(&asked, &a.settings);
    std::fs::remove_dir_all(&dir).unwrap();
    let clones = clones.expect("two packages");
    assert!(!clones.is_empty());
    answers.push(("clones".into(), clones));
    // A JSON object has a key: a macro may hold `{"` itself. A `�` may be a byte of a latin-1 file: satex's own marks
    // stand past U+F0000. Library descriptions say `one of:` in plain words.
    let own = regex::Regex::new(
        r#"[\x02\x04\x05\u{F0000}-\u{10FFFF}]|\\u000[245]|unknown digits|unknown name|one of:\[|\{"\w+":|Toks\(|Token \{"#,
    )
    .unwrap();
    // printed marks (`\^^Dpage.wait`), not a document's own `\^^D`
    let printed = regex::Regex::new(r"\\\^\^[BCD][A-Za-z]").unwrap();
    let bad = |l: &&str| own.is_match(l) || printed.is_match(l);
    let mut wrong = Vec::new();
    // Every name satex made for itself in this run, whatever its kind, as a row's name, in a list and within a text.
    // Pins engine state (`\^^Dpage.wait`, `\^^Dpdfstring`) in feature-model, calls, definitions and dependency-graph.
    let marks = '\u{2}'..='\u{8}';
    let (mut kinds, mut shapes) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    for sym in (0..a.interner.len() as u32).map(satex::engine::tex::Sym) {
        let raw = a.interner.name(sym);
        let Some(mark) = raw.chars().next().filter(|c| a.interner.own(sym) || marks.contains(c)) else { continue };
        kinds.insert(mark);
        // names that differ in a number or in a letter of another script are one kind
        let shape = raw.chars().map(|c| match c {
            '0'..='9' => '0',
            c if c.is_alphabetic() && !c.is_ascii() => 'x',
            c => c,
        });
        if !shapes.insert(shape.collect::<String>()) {
            continue;
        }
        for name in [raw.to_string(), a.interner.cs(sym)] {
            let row = json!({ "name": name, "governs": [name], "message": format!("`{name}' is set") });
            let other = json!({ "name": "\\x", "governs": [name], "message": format!("`{name}' is set") });
            let rows = [row, other].map(|r| r.as_object().expect("an object").clone()).to_vec();
            let left = |c: char| marks.contains(&c);
            for row in satex::cli::render::shown(rows) {
                let texts = [&row["name"], &row["message"], &row["governs"][0]];
                if texts.iter().filter_map(|t| t.as_str()).any(|t| t.contains(left) || printed.is_match(t)) {
                    wrong.push(format!("{name:?}: {texts:?}"));
                }
            }
        }
    }
    let summary = satex::cli::render::summary(&a, &query::summary(&a), Detail::full(), Links(false));
    wrong.extend(summary.lines().find(bad).map(|l| format!("summary (text): {l}")));
    assert!(kinds.contains(&'\u{2}') && kinds.contains(&'\u{4}'), "{kinds:?}");
    for (name, rows) in answers {
        let named = Query::ALL.iter().find(|(n, _)| *n == name).map_or(&[][..], |(_, q)| q.columns());
        let records = satex::cli::render::shown(rows);
        let json = query::render_json(&records);
        for (form, text) in
            [("table", table(&records, Links(false), named)), ("fields", fields(&records, Links(false)))]
        {
            wrong.extend(text.lines().find(bad).map(|l| format!("{name} ({form}): {l}")));
        }
        wrong.extend(json.lines().find(bad).map(|l| format!("{name} (json): {l}")));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

    // a body ending in digits or in arms of text takes nothing
    for name in ["val", "size"] {
        assert_eq!(explain_one(&a, name).get("takes"), Some(&json!({ "min": 0, "max": 0 })), "\\{name}");
    }
    let explained = |name: &str| fields(&[explain_one(&a, name)], Links(false));
    for (name, expected) in
        [("who", "Alice | Bob"), ("only", "on some paths"), ("val", "⟨0 to 9⟩"), ("sets", "<{a|b}>")]
    {
        let text = explained(name);
        assert!(text.contains(expected), "\\{name}: {expected} in {text}");
    }
}

/// Two names that stand for one register are one counter, whichever code made the second: aliascnt, a
/// `\let`, or the 2026 kernel's `\newcounteralias`. Pins that nothing said so.
#[test]
fn a_counter_names_the_others_of_its_register() {
    if !installed() {
        return;
    }
    let mut made = vec![
        "\\let\\c@twin\\c@main",
        "\\expandafter\\let\\csname c@twin\\expandafter\\endcsname\\csname c@main\\endcsname",
    ];
    if crate::support::kernel_has("\\newcounteralias") {
        made.push("\\newcounteralias{twin}{main}");
    }
    for alias in made {
        let source = format!(
            "\\documentclass{{article}}\\makeatletter\\newcounter{{main}}\\newcounter{{lone}}{alias}\\makeatother\n\
             \\begin{{document}}\\stepcounter{{twin}}\\stepcounter{{lone}}\\end{{document}}"
        );
        let analysis = analyze_latex(&source);
        let same = |name: &str| explain_one(&analysis, name).get("same_counter").cloned();
        assert_eq!(same("c@main"), Some(json!(["twin"])), "{alias}");
        assert_eq!(same("c@twin"), Some(json!(["main"])), "{alias}");
        assert_eq!(same("c@lone"), None, "{alias}");
    }
}
