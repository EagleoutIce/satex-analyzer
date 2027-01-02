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
    let analysis = analyze_kernel(r"\NewDocumentCommand\x{s O{d} m}{#3}");
    let record = explain_one(&analysis, "x");
    assert_eq!(record.get("takes"), Some(&json!({ "min": 1, "max": 2 })));
}

#[test]
fn takes_is_unbounded_for_def() {
    let analysis = analyze(r"\relax");
    let record = explain_one(&analysis, "def");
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
    let analysis = analyze_kernel(r"\newcommand{\quote}[2][see]{#1:#2}");
    let record = explain_one(&analysis, "quote");
    assert_eq!(str_field(&record, "effective"), Some(r"\quote[see]{2}"));
}

#[test]
fn effective_signature_for_usepackage() {
    let analysis = analyze_kernel(r"\documentclass{article}");
    let record = explain_one(&analysis, "usepackage");
    assert_eq!(str_field(&record, "effective"), Some(r"\usepackage[1]{2}[3]"));
    assert_eq!(str_field(&record, "signature"), Some("omo"));
}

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

#[test]
fn a_switch_shows_the_conditional_it_is() {
    let analysis = analyze(r"\let\ifdraft=\iffalse");
    let record = explain_one(&analysis, "ifdraft");
    assert_eq!(str_field(&record, "body"), Some(r"\iffalse"));
    assert_eq!(str_field(&record, "effective"), Some(r"\ifdraft"));
}

#[test]
fn expands_lists_callees_in_order_deduplicated() {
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

#[test]
fn a_file_without_a_manual_links_the_page_of_its_package() {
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
    assert_eq!(record.get("takes"), Some(&json!({ "min": 1, "max": 2 })));
}

#[test]
fn renamed_dispatchers_give_the_same_signature() {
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
    // The second run installs the format from its cache.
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

fn assert_calls(analysis: &Analysis, expected: &[(&str, &str, &str)]) {
    for (name, effective, signature) in expected {
        let record = explain_one(analysis, name);
        assert_eq!(str_field(&record, "effective"), Some(*effective), "\\{name}");
        assert_eq!(str_field(&record, "signature"), Some(*signature), "\\{name}");
    }
}

#[test]
fn parameter_texts_are_learned_from_what_fails_to_match() {
    // tex.web §§ 392, 398: leading, infix and trailing text. `\long`, `\outer`, `\protected`. Control words (§ 354: the
    // space after one is skipped) and control symbols (a space after one is kept).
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

#[test]
fn a_definer_shows_its_parameter_text() {
    let analysis = analyze(r"\catcode`\{=1 \catcode`\}=2 ");
    let record = explain_one(&analysis, "def");
    assert_eq!(str_field(&record, "effective"), Some(r"\def⟨control sequence⟩⟨parameter text⟩{⟨replacement text⟩}"));
}

#[test]
fn primitives_take_keywords_and_quantities() {
    // The TeXbook, chapter 24: `\hbox to ⟨dimen⟩`, rule specifications, glue with `plus`, a register number. IniTeX's
    // `{` is other (§ 232).
    let analysis = analyze(r"\catcode`\{=1 \catcode`\}=2 ");
    assert_calls(
        &analysis,
        &[
            ("hbox", r"\hbox [to|spread ⟨dimen⟩]{1}", "[to|spread ⟨dimen⟩]m"),
            // tex.web § 405: the `=` is optional, the number is not.
            ("count", r"\count⟨number⟩ [=]⟨number⟩", "⟨number⟩[=]⟨number⟩"),
            // A keyword a scan gives back (§ 407) is not the command's: no stray `{1}`. `minus` may follow `plus` (§
            // 461).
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
    let analysis = analyze_kernel(
        r"\def\brace#1#{\hbox#1}
\makeatletter
\def\nx{\@ifnextchar[\nxa\nxb}\def\nxa[#1]{}\def\nxb#1.{}
\def\st{\@ifstar\sta\stb}\def\sta#1#2{}\def\stb#1{}
\makeatother",
    );
    assert_calls(&analysis, &[("brace", r"\brace⟨arg1⟩{2}", "lm"), ("nx", r"\nx[1]", "o"), ("st", r"\st*?{1}", "sm")]);
    let forms = |name: &str| explain_one(&analysis, name).get("forms").cloned();
    assert_eq!(forms("nx"), Some(json!(["u{.}"])));
    assert_eq!(forms("st"), Some(json!(["smm"])));
}

/// The playground showed xcolor's as `\textcolor1{2}{3}`.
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
        &[
            ("mine", r"\mine⟨arg1⟩{2}{3}", "lmm"),
            ("two", r"\two⟨arg1⟩{2}", "lm"),
            ("cdef", r"\cdef{1}⟨arg2⟩{3}", "mlm"),
        ],
    );
}

#[test]
fn an_argument_up_to_a_group_is_followed_by_the_group_it_leaves() {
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
    let outside = records
        .iter()
        .find(|r| str_field(r, "context").is_some_and(|c| c.starts_with("outside environments")))
        .unwrap_or_else(|| panic!("no outside-environments meaning: {records:?}"));
    assert!(
        str_field(outside, "error").is_some_and(|e| e.contains("item")),
        "\\item outside any list should carry the kernel's own error, probed: {outside:?}"
    );
    for name in ["itemize", "enumerate", "description"] {
        let record = records
            .iter()
            .find(|r| str_field(r, "context").is_some_and(|c| c.contains(name)))
            .unwrap_or_else(|| panic!("the probe found no {name} meaning: {records:?}"));
        assert!(str_field(record, "error").is_none(), "\\item in {name} should not error: {record:?}");
    }
}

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

#[test]
fn a_self_redefining_macro_is_marked_once() {
    let analysis = analyze(r"\def\foo{\global\let\foo\relax x}\def\bar{x}\foo\bar");
    assert_eq!(explain_one(&analysis, "foo").get("once"), Some(&json!(true)));
    assert_eq!(explain_one(&analysis, "bar").get("once"), None);
}

#[test]
fn a_list_tex_inserts_charges_nothing_to_the_macro_that_set_it_off() {
    // `\everypar` starts at the paragraph `\twice` begins (tex.web § 1091), and its last token is read after the list
    // has ended (§ 390).
    let analysis = analyze(r"\def\foo{}\def\bar{}\everypar{\foo\bar}\def\twice#1{#1#1}\twice{ab}");
    assert_eq!(explain_one(&analysis, "twice").get("expands"), None);
}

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
    assert_eq!(types("pair"), Json::Null);
    assert_eq!(types("twice"), Json::Null);
}

#[test]
fn an_uncalled_kernel_macro_is_typed_by_its_body() {
    let analysis = analyze_kernel(r"\relax");
    let record = explain_one(&analysis, "setlength");
    assert_eq!(record.get("types"), Some(&json!(["#1 register", "#2 quantity"])), "{record:?}");
}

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
    let analysis = analyze(r"\def\p{P}\def\q{Q}\def\r{R}\def\a{\p\ifx\p\p\q\else\r\fi\p}\a");
    let record = explain_one(&analysis, "a");
    let names = |field| -> Vec<&str> {
        record.get(field).and_then(Json::as_array).map_or(vec![], |a| a.iter().map(|v| v.as_str().unwrap()).collect())
    };
    assert_eq!(names("expands"), vec![r"\p", r"\ifx"]);
    assert_eq!(names("may_expand"), vec![r"\q"]);
}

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

#[test]
fn kernel_end_and_primitive_def_read_as_themselves() {
    let analysis = analyze_kernel(r"\documentclass{article}\begin{document}x\end{document}");
    assert_eq!(str_field(&explain_one(&analysis, "end"), "does"), Some("Ends an environment."));
    let def = explain_one(&analysis, "def");
    assert!(str_field(&def, "syntax").is_some_and(|s| s.contains("⟨parameter text⟩")), "{def:?}");
    assert_eq!(str_field(&def, "signature"), None);
}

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

#[test]
fn the_expansions_at_one_place_are_counted_per_meaning() {
    let dir = crate::support::scratch_dir(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/explain-meanings"),
    );
    let file = dir.join("a.tex");
    let source = "\\def\\x{a}\n\\def\\run{\\x}\n\\run\\run\n\\let\\x\\relax\n\\run\\run\\run\n\\def\\x{b}\n\\run\n";
    std::fs::write(&file, source).unwrap();
    let out = crate::support::satex()
        .args(["query", "expansions", "--all", "--format", "json", "--no-packages", "--no-classes", "-f"])
        .arg(&file)
        .output()
        .expect("satex runs");
    let rows: Vec<Json> = serde_json::from_slice(&out.stdout).expect("the rows are JSON");
    let of_x: Vec<(&str, u64)> = (rows.iter().filter(|r| r["name"] == "\\x"))
        .map(|r| (r["meaning"].as_str().unwrap_or_default(), r["count"].as_u64().unwrap_or_default()))
        .collect();
    assert_eq!(of_x, [("macro", 3), ("primitive", 3)]);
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

#[test]
fn a_count_register_explains_with_its_value() {
    let analysis = analyze_kernel(r"\newcounter{shown}\setcounter{shown}{7}");
    assert_eq!(explain_one(&analysis, "c@shown").get("value"), Some(&json!(7)));
}

fn pretty(analysis: &Analysis, name: &str, width: usize) -> String {
    let mac = analysis.env.meaning(analysis.interner.lookup(name).unwrap()).as_macro().cloned().unwrap();
    satex::queries::pretty::print(&mac.replacement_text, &analysis.interner, &|s| analysis.env.meaning(s), width)
}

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
    let star = pretty(&analysis, "HyRef@StarSetRef", 60);
    assert!(star.contains("\\edef\\x{\n  \\endgroup\n  \\noexpand\\HyRef@@StarSetRef\n  \\expandafter\\noexpand\\csname r@\\x\\endcsname{\\x}\n}"), "{star}");
}

#[test]
fn pretty_prints_edge_cases() {
    let analysis = analyze(concat!(
        "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 ",
        "\\def\\set#1#2{\\def\\x##1{{#1}}}",
        "\\def\\keys{\\set{alpha=1,beta={2,3},gamma=a long value here,delta=another long value}{x}}",
        "\\edef\\other{\\string{x\\string}}\\def\\group{{x}}",
        "\\def\\many{\\set{a}{b}\\set{c}{d}\\set{e}{f}\\set{g}{h}\\set{i}{j}\\set{k}{l}\\set{m}{n}}",
    ));
    assert_eq!(
        pretty(&analysis, "keys", 40),
        "\\set{\n  alpha=1,\n  beta={2,3},\n  gamma=a long value here,\n  delta=another long value\n}{x}"
    );
    assert_eq!(pretty(&analysis, "set", 20), "\\def\\x##1{{#1}}");
    assert_eq!(pretty(&analysis, "other", 2), "{x}");
    assert_eq!(pretty(&analysis, "group", 2), "{\n  x\n}");
    assert_eq!(pretty(&analysis, "many", 40).lines().count(), 7);
}

#[test]
fn explaining_a_name_nothing_defines_says_so() {
    let analysis = crate::support::analyze_plain("\\def\\known{1}");
    let (records, hints) =
        satex::queries::query::explain(&analysis, &["\\nosuch".into(), "known".into()], false).unwrap();
    assert!(records.iter().any(|r| r["name"] == "\\known"), "{records:?}");
    assert_eq!(hints, ["`\\nosuch` has no meaning the run gave it"], "{records:?}");
}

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

/// pdftex defines `\kB` on half the seeds, those where the unknown `\escapechar` prints nothing.
#[test]
fn a_name_printed_under_an_unknown_escape_character_is_defined_on_some_paths() {
    let analysis = crate::support::analyze_plain(
        r"\escapechar=\ifnum\pdfuniformdeviate 2=0 -1 \else 47 \fi \expandafter\def\csname\string\kB\endcsname{}",
    );
    let (records, hints) = satex::queries::query::explain(&analysis, &["\\kB".into(), "kC".into()], false).unwrap();
    assert!(records.len() == 1 && records[0]["defined"] == "on some paths", "{records:?}");
    assert_eq!(hints, ["`\\kC` has no meaning the run gave it"]);
}

fn pointed_text(record: &Record) -> String {
    let path = str_field(record, "path").expect("a path");
    let line = record["line"].as_u64().expect("a line") as usize;
    let col = record["col"].as_u64().expect("a column") as usize;
    assert!(col >= 1, "columns count from 1: {record:?}");
    let text = std::fs::read_to_string(path).unwrap();
    text.lines().nth(line - 1).unwrap().chars().skip(col - 1).collect()
}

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

#[test]
fn kernel_sites_from_the_format_cache_keep_their_column() {
    if !installed() {
        return;
    }
    // The second run installs the format from its cache.
    for _ in 0..2 {
        let record = explain_one(&analyze_kernel(r"\relax"), "label");
        let rest = pointed_text(&record);
        assert!(rest.contains("\\label"), "points at {rest:?}: {record:?}");
    }
}

#[test]
fn an_empty_name_is_refused() {
    let analysis = analyze_kernel(r"\def\x{}");
    for name in ["", "  "] {
        let e = query::explain(&analysis, &[name.to_string()], false).unwrap_err();
        assert!(e.contains("give a name"), "{e}");
    }
}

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

#[test]
fn a_document_named_like_the_kernel_is_no_kernel() {
    if !installed() {
        return;
    }
    let text = explained("explain-plain", "plain.tex", "\\def\\foo#1{#1}\n\\foo{x}\n\\bye\n", &["\\foo"]);
    assert!(text.contains(r"\foo @ plain.tex") || text.contains(r"\foo @"), "{text}");
    assert!(!text.contains("kernel") && !text.contains("source2e"), "{text}");
}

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
    // xcolor.dtx: `\DescribeMacro\color\marg{color}`
    let color = if crate::lsp::documented_sources_installed() { "{⟨color⟩}" } else { "{⟨color name⟩}" };
    assert!(line("usage", "color").ends_with(color), "{text}");
    // xcolor.sty: `\def\textcolor#1#{\@textcolor{#1}}` hands the text up to the brace to a command that looks for a `[`:
    // xcolor.dtx documents `\textcolor[⟨model⟩]{⟨color⟩}{⟨text⟩}`
    assert!(line("usage", "textcolor").starts_with(&format!(r"\textcolor[⟨arg1⟩]{color}{{")), "{text}");
    assert_eq!(line("types", "textcolor"), "#2 color name", "{text}");
    assert!(["colorlet", "color", "textcolor"].iter().all(|n| !line("types", n).contains("key")), "{text}");
}

#[test]
fn text_up_to_a_brace_is_left_out_of_a_call() {
    let analysis = analyze_kernel(
        "\\makeatletter\\def\\hue#1#{\\@hue{#1}}\\def\\@hue#1#2#3{\\message{#1}\\message{#2}#3}\\def\\upto#1#{\\message{#1}}\\makeatother",
    );
    let args = |name| explain_one(&analysis, name).get("args").and_then(|a| a.as_str()).map(str::to_string);
    assert_eq!(args("hue").as_deref(), Some("omm"));
    assert_eq!(args("upto"), None);
}

#[test]
fn a_recursive_one_argument_macro_takes_one_argument() {
    let analysis = analyze_kernel(r"\newcommand{\cnt}[1]{\ifnum#1>0 \cnt{\numexpr#1-1\relax}\fi}\cnt{2}");
    let record = explain_one(&analysis, "cnt");
    assert_eq!(record.get("takes"), Some(&json!({ "min": 1, "max": 1 })), "{record:?}");
}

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
    let relax = query::explain_at(&analysis, &["relax".into()], false, Some(&query::parse_explain_at("1").unwrap()));
    assert_eq!(relax.unwrap().0.len(), 1);
}

#[test]
fn a_register_has_no_expansion_count() {
    let analysis = analyze(r"\countdef\n=10 \n=2 \message{\the\n}");
    let record = explain_one(&analysis, "n");
    assert!(record.get("name").is_some() && record.get("uses").is_none(), "{record:?}");
}

#[test]
fn a_robust_command_argument_is_no_definition_body() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex(r"\DeclareRobustCommand\rob[2]{#1#2}\rob{d}{e}");
    let record = explain_one(&analysis, "rob");
    let usage = record.get("usage").and_then(|u| u.as_str());
    assert!(usage.is_some_and(|u| u.starts_with("\\rob{")), "{record:?}");
    assert!(!format!("{record:?}").contains("definition body"), "{record:?}");
}

/// How many of a query's rows the blocking gate prints, beside every row that holds a mark of satex's.
const PRINTED: usize = 2000;

#[test]
fn no_query_prints_an_internal_name_of_an_unknown_value() {
    no_internal_name_is_printed(PRINTED);
}

/// Slow (tests/slow.txt): every row of every query is printed.
#[test]
fn no_row_of_any_query_prints_an_internal_name() {
    no_internal_name_is_printed(usize::MAX);
}

fn no_internal_name_is_printed(printed_rows: usize) {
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
    for text in ["1", "a", "Alice"] {
        answers.push((format!("produces {text}"), query::produces(&a, "", text)));
    }
    for name in ["documentclass", "section", "hypersetup", "at"] {
        answers.push((format!("options {name}"), query::options(&a, name)));
    }
    let dir = crate::support::tmp_root().join(format!("satex-own-names-{printed_rows}-{}", std::process::id()));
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
    // A `�` may be a byte of a latin-1 file, while satex's own marks lie past U+F0000.
    let own = regex::Regex::new(
        r#"[\x02\x04\x05\u{F0000}-\u{10FFFF}]|\\u000[245]|unknown digits|unknown name|one of:\[|\{"\w+":|Toks\(|Token \{"#,
    )
    .unwrap();
    let printed = regex::Regex::new(r"\\\^\^[BCD][A-Za-z]").unwrap();
    let bad = |l: &&str| own.is_match(l) || printed.is_match(l);
    let mut wrong = Vec::new();
    let marks = '\u{2}'..='\u{8}';
    let (mut kinds, mut shapes) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    for sym in (0..a.interner.len() as u32).map(satex::engine::tex::Sym) {
        let raw = a.interner.name(sym);
        let Some(mark) = raw.chars().next().filter(|c| a.interner.own(sym) || marks.contains(c)) else { continue };
        kinds.insert(mark);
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
        // `Debug` writes a mark as `\u{..}`
        let picked =
            rows.into_iter().enumerate().filter(|(i, r)| *i < printed_rows || format!("{r:?}").contains("\\u{"));
        let records = satex::cli::render::shown(picked.map(|(_, r)| r).collect());
        let json = query::render_json(&records);
        for (form, text) in
            [("table", table(&records, Links(false), named)), ("fields", fields(&records, Links(false)))]
        {
            wrong.extend(text.lines().find(bad).map(|l| format!("{name} ({form}): {l}")));
        }
        wrong.extend(json.lines().find(bad).map(|l| format!("{name} (json): {l}")));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));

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

/// A macro that hands its argument on takes what its parameter text says: what the macro it
/// calls looks for ends at the text behind that call.
#[test]
fn a_call_with_text_behind_it_looks_no_further_than_the_body() {
    if !installed() {
        return;
    }
    let preamble = r"\def\opt{\futurelet\next\optb}\def\optb{\ifx[\next\expandafter\optc\else\expandafter\optd\fi}
\def\optc[#1]#2{}\def\optd#1{}\newcommand\two[2][d]{}";
    let rows = [
        (r"\newcommand\w[1]{\opt{#1}}", "m"),
        (r"\newcommand\w[1]{\opt{#1}\relax}", "m"),
        (r"\newcommand\w[1]{\opt {#1} }", "m"),
        (r"\def\w#1{\expandafter\opt\expandafter{#1}}", "m"),
        (r"\newcommand\v[1]{\opt{#1}}\newcommand\w[1]{\v{#1}}", "m"),
        (r"\newcommand\w[1]{\two{#1}}", "m"),
        (r"\newcommand\w[1]{\ifx\relax#1\else\opt{#1}\fi}", "m"),
        (r"\DeclareRobustCommand\w[1]{\opt{#1}}", "m"),
        (r"\NewDocumentCommand\w{m}{\opt{#1}}", "m"),
        (r"\newcommand\w[2]{\opt{#1#2}}", "mm"),
        (r"\newcommand\w[2][d]{\two[#1]{#2}}", "O{d}m"),
        (r"\newcommand\w[1]{\section{#1}}", "m"),
        // Nothing of the body follows: what the last call looks for is the caller's to give.
        (r"\newcommand\w{\opt}", "om"),
        (r"\newcommand\w[1]{#1\opt}", "mom"),
        (r"\def\w#1{\emph{#1}\opt}", "mom"),
        (r"\newcommand\w{\two}", "O{d}m"),
    ];
    for (definition, expected) in rows {
        let analysis = analyze_kernel(&format!("{preamble}{definition}"));
        let record = explain_one(&analysis, "w");
        assert_eq!(str_field(&record, "signature"), Some(expected), "{definition}");
    }
}

fn signatures_under_luatex(source: &str, rows: &[(&str, &str)]) {
    let cfg = Config { engine: Some(satex::project::config::Engine::LuaTeX), ..crate::support::config() };
    let analysis = Machine::analyze(source, None, &cfg);
    for (name, expected) in rows {
        let record = explain_one(&analysis, name);
        assert_eq!(str_field(&record, "signature"), Some(*expected), "\\{name}");
    }
}

#[test]
fn a_command_that_runs_lua_reads_what_it_reads_in_the_document() {
    if !installed() {
        return;
    }
    let source = r#"\documentclass{article}
\usepackage{graphicx}
\newcommand\logo[1]{\includegraphics{#1}}
\newcommand\boxed[1]{\fbox{\includegraphics[width=1cm]{#1}}}
\newcommand\there[1]{\IfFileExists{#1}{yes}{no}}
\begin{document}
x
\end{document}"#;
    signatures_under_luatex(source, &[("logo", "m"), ("boxed", "m"), ("there", "m"), ("includegraphics", "soom")]);
}

#[test]
fn a_trial_has_the_lua_functions_of_the_document() {
    if !installed() {
        return;
    }
    let source = r#"\documentclass{article}
\makeatletter
\directlua{function one() tex.sprint("1") end count = 0
  function step() count = count + 1 tex.sprint(count) end}
\newcommand\w[1]{\ifnum\directlua{one()}=1 \expandafter\@firstofone\else\expandafter\@gobbletwo\fi{#1}}
\newcommand\own{\ifnum\directlua{one()}=1 \expandafter\@gobble\else\expandafter\@gobbletwo\fi}
\newcommand\first{\ifnum\directlua{step()}=1 \expandafter\@gobble\else\expandafter\@gobbletwo\fi}
\newcommand\again{\ifnum\directlua{step()}=1 \expandafter\@gobble\else\expandafter\@gobbletwo\fi}
\newcommand\late{\ifnum\directlua{two()}=2 \expandafter\@gobble\else\expandafter\@gobbletwo\fi}
\makeatother
\begin{document}
\directlua{function two() tex.sprint("2") end}
x
\end{document}"#;
    // Each trial starts from the document's state, whatever the one before it did to `count`.
    let rows = [("w", "m"), ("own", "m"), ("first", "m"), ("again", "m"), ("first", "m"), ("late", "m")];
    signatures_under_luatex(source, &rows);
}

#[test]
fn text_of_an_unknown_test_is_none_of_the_callers() {
    if !installed() {
        return;
    }
    let either = r"\ifnum\pdfuniformdeviate2=1 a\else b\fi";
    let rows = [
        (r"\newcommand\w[1]{\edef\zz{\expandafter\@firstofone\expandafter{\expanded{TEST}}}}", "m"),
        (r"\newcommand\w[1]{\expandafter\@firstofone\expandafter{\expanded{TEST}}}", "m"),
        (r"\newcommand\w[1]{\expandafter\@firstofone\expandafter{\csname new TEST\endcsname}}", "m"),
        (r"\newcommand\w[1]{\expandafter\@firstofone\expandafter{\romannumeral0TEST}}", "m"),
        (r"\newcommand\w[1]{\@firstofone{\expanded{TEST}}}", "m"),
        (r"\newcommand\w[1]{\expandafter\@gobbletwo\expanded{{TEST}}{x}}", "m"),
        (r"\newcommand\w[2]{\expandafter\@firstofone\expandafter{\expanded{TEST#2}}}", "mm"),
        (r"\newcommand\w[2][x]{\expandafter\@firstofone\expandafter{\expanded{TEST#1}}}", "O{x}m"),
        // What follows the unknown text still reads the caller's.
        (r"\newcommand\w[1]{\expanded{TEST}\@gobble}", "mm"),
        (r"\newcommand\w{\expandafter\@gobbletwo\expandafter{\expanded{TEST}}}", "m"),
        (r"\newcommand\w{\expandafter\@gobble\expandafter{\expanded{TEST}}}", ""),
    ];
    for (definition, expected) in rows {
        let definition = definition.replace("TEST", either);
        let analysis = analyze_kernel(&format!(r"\makeatletter{definition}\makeatother"));
        let record = explain_one(&analysis, "w");
        assert_eq!(str_field(&record, "signature").unwrap_or_default(), expected, "{definition}");
    }
}

#[test]
fn a_keys_value_types_no_argument_but_makes_it_a_key_list() {
    if !installed() {
        return;
    }
    let types = |package: &str, call: &str| {
        let source = format!(
            "\\documentclass{{article}}\n\\usepackage{{{package}}}\n\\begin{{document}}\n{call}\n\\end{{document}}"
        );
        let dir = crate::support::tmp_root().join(format!("satex-key-list-{package}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("doc.tex"), source).unwrap();
        let args = ["query", "explain", r"\includegraphics", "-f", "doc.tex"];
        let out = crate::support::satex().args(args).current_dir(&dir).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.lines().find(|l| l.trim_start().starts_with("types ")).unwrap_or_default().to_string()
    };
    let keys = types("graphicx", r"\includegraphics[width=2cm]{example-image}");
    assert!(keys.contains("#1 options") && !keys.contains("#1 dimen"), "{keys}");
    let lengths = types("graphics", r"\includegraphics[0,0][20,20]{example-image}");
    assert!(lengths.contains("#1 dimen") && lengths.contains("#2 dimen"), "{lengths}");
}

/// `\qty`: `O{} m >{\TrimSpaces} m`, and a call with a bad number swallows what follows. The count is the declared one.
#[test]
fn a_document_command_takes_no_more_than_it_declares_when_the_call_errs() {
    if !crate::support::kernel_has("\\NewDocumentCommand") {
        return;
    }
    let analysis = analyze_kernel(
        r"\NewDocumentCommand\bad{O{d} m m}{\errmessage{no}\def\next##1{}\next}
          \NewDocumentCommand\need{r[] m}{}
          \NewDocumentCommand\on{m}{\two{#1}}\newcommand\two[2]{}",
    );
    for (name, signature, min, max) in [("bad", "O{d}mm", 2, 3), ("need", "r[]m", 2, 2), ("on", "mm", 2, 2)] {
        let record = explain_one(&analysis, name);
        assert_eq!(str_field(&record, "signature"), Some(signature), "{name}");
        assert_eq!(record.get("takes"), Some(&json!({ "min": min, "max": max })), "{name}");
    }
}

/// `\cbox` of `physics-patch`: `{}` as its arguments and `\autocolorbox` as its code, which takes two and then calls
/// `\colorbox`, where the colour a trial gives is not defined.
#[test]
fn a_document_command_passes_on_what_is_read_before_an_error() {
    if !crate::support::kernel_has("\\NewDocumentCommand") {
        return;
    }
    let analysis = analyze_kernel(
        r"\NewDocumentCommand\pair{m m}{\errmessage{no}#1#2}
          \NewDocumentCommand\short{}{\pair}
          \NewDocumentCommand\late{m}{\errmessage{no}\pair{#1}}
          \NewDocumentCommand\starred{s m m}{\errmessage{no}#2#3}
          \NewDocumentCommand\passed{}{\starred}",
    );
    let rows = [("pair", "mm"), ("short", "mm"), ("late", "m"), ("starred", "smm"), ("passed", "smm")];
    for (name, signature) in rows {
        let record = explain_one(&analysis, name);
        assert_eq!(str_field(&record, "signature"), Some(signature), "{name}");
    }
}

/// `\forallglossaries`: the trial's `X` is no command to assign to, so `\@for` never meets its end and looks for a
/// further `,`.
#[test]
fn what_a_loop_looks_for_behind_an_error_is_no_argument() {
    let analysis = analyze_kernel(
        r"\makeatletter\def\names{,main}
          \newcommand*\each[3][\names]{\@for#2:=#1\do{\ifx#2\@empty\else#3\fi}}\makeatother",
    );
    assert_eq!(str_field(&explain_one(&analysis, "each"), "signature"), Some(r"O{\names}⟨cs⟩m"));
    if !installed() {
        return;
    }
    let analysis = analyze_latex("\\documentclass{article}\\usepackage{glossaries}\\begin{document}x\\end{document}");
    let found = str_field(&explain_one(&analysis, "forallglossaries"), "signature").map(str::to_string);
    assert_eq!(found.as_deref(), Some(r"O{\@glo@types}⟨cs⟩m"));
}

/// The kinds of an argument specification, a letter for each: no `+`, `!`, processor or default.
fn kinds(spec: &str) -> String {
    let mut out = String::new();
    let mut rest = spec.chars().filter(|c| *c != ' ');
    // The next argument of the specification: a character, or the text in braces.
    fn one(rest: &mut impl Iterator<Item = char>) -> String {
        let (mut text, mut depth) = (String::new(), 0);
        for c in rest {
            depth += i32::from(c == '{') - i32::from(c == '}');
            text.push(c);
            if depth == 0 {
                break;
            }
        }
        text.trim_start_matches('{').trim_end_matches('}').to_string()
    }
    while let Some(c) = rest.next() {
        let (letter, taken, marks) = match c {
            '+' | '!' => ("", 0, false),
            '>' => ("", 1, false),
            'O' => ("o", 1, false),
            'd' | 'r' => (if c == 'd' { "d" } else { "r" }, 2, false),
            'D' | 'R' => (if c == 'D' { "d" } else { "r" }, 3, false),
            't' => ("t", 1, false),
            'u' => ("u", 1, false),
            'G' => ("d{}", 1, false),
            'g' => ("d{}", 0, false),
            'e' => ("e", 0, true),
            'E' => ("e", 1, true),
            'b' => ("", 0, false),
            'm' | 'v' => ("m", 0, false),
            _ => {
                out.push(c);
                continue;
            }
        };
        if marks {
            out.push_str(&letter.repeat(one(&mut rest).chars().count()));
        } else {
            out.push_str(letter);
        }
        let mut shown = String::new();
        for i in 0..taken {
            let text = one(&mut rest);
            if (matches!(c, 'd' | 'D' | 'r' | 'R') && i < 2) || c == 't' {
                shown.push_str(&text);
            }
        }
        out.push_str(&shown);
    }
    out
}

/// The same letters from a signature of [`explain_one`].
fn found_kinds(signature: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    let mut mark = false;
    for c in signature.chars() {
        match c {
            '{' if !out.ends_with(['d', 'r']) || depth > 0 => depth += 1,
            '}' if depth > 0 => {
                depth -= 1;
                mark = false;
            }
            'O' | 'D' | 'R' if depth == 0 => out.push(c.to_ascii_lowercase()),
            _ if depth == 0 && !mark => out.push(c),
            _ => {}
        }
        mark |= depth > 0 && out.ends_with('e');
    }
    out
}

/// Each command recorded under `@packages` starts its signature with the declared kinds. What code reads after them, the
/// record does not say. One document per group, so that no command pays for packages it does not need.
fn takes_as_recorded(packages: &str) {
    if !installed() {
        return;
    }
    let analysis = analyze_latex(&format!(
        "\\documentclass{{article}}\\usepackage{{{packages}}}\n\\begin{{document}}x\\end{{document}}"
    ));
    let recorded = include_str!("ltcmd_specs.txt").split("\n@").skip(1);
    let group = recorded.filter_map(|g| g.split_once('\n')).find(|(of, _)| *of == packages);
    let group = group.unwrap_or_else(|| panic!("nothing recorded for {packages}")).1;
    let mut wrong = Vec::new();
    // an older release of a package has fewer commands: one that no file read here names is not in it yet
    let read: Vec<String> = (analysis.files.iter()).filter_map(|f| std::fs::read_to_string(&f.path).ok()).collect();
    let there = |name: &str| {
        let named = format!("\\{name}");
        read.iter().any(|t| t.split(&named).skip(1).any(|rest| !rest.starts_with(|c: char| c.is_ascii_alphabetic())))
    };
    for (name, spec) in group.lines().filter_map(|l| l.split_once(' ')).filter(|(name, _)| there(name)) {
        let found = str_field(&explain_one(&analysis, name), "signature").map(found_kinds);
        if !found.as_ref().is_some_and(|f| f.starts_with(&kinds(spec))) {
            wrong.push(format!("\\{name} {spec}: {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{} of them:\n{}", wrong.len(), wrong.join("\n"));
}

macro_rules! recorded_groups {
    ($($name:ident $packages:literal),*) => {$(
        #[test]
        fn $name() {
            takes_as_recorded($packages);
        }
    )*};
}

recorded_groups!(
    document_commands_as_recorded_acro "acro",
    document_commands_as_recorded_chemmacros "chemmacros",
    document_commands_as_recorded_chemformula "chemformula",
    document_commands_as_recorded_tabularray "tabularray,codehigh",
    document_commands_as_recorded_siunitx "siunitx,nicematrix,fontawesome5",
    document_commands_as_recorded_links "hyperref,menukeys,tcolorbox,zref-clever"
);

/// `\cmidrule(lr){1-2}`: a look-ahead in an installed package's code is an optional argument too.
#[test]
fn a_look_ahead_of_an_installed_package_is_an_optional_argument() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex("\\documentclass{article}\\usepackage{booktabs}\\begin{document}x\\end{document}");
    let found = str_field(&explain_one(&analysis, "cmidrule"), "signature").map(found_kinds);
    assert!(found.as_ref().is_some_and(|f| f.starts_with("od()m")), "{found:?}");
}

#[test]
fn a_theorems_typeset_head_is_no_default() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\newtheorem{satz}{Satz}\n\\begin{document}\n\\end{document}";
    let analysis = Machine::analyze(source, None, &crate::support::config());
    let record = explain_one(&analysis, "satz");
    assert_eq!(str_field(&record, "signature"), Some("o"), "{record:?}");
}

#[test]
fn an_argument_used_twice_has_the_type_both_uses_accept() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\newcommand\\two[1]{\\label{#1}\\vspace{#1}}\n\
                  \\newcommand\\keys[1]{\\label{#1}\\cite{#1}}\n\\begin{document}\n\\two{1pt}\\keys{a}\n\\end{document}\n";
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-two-uses"));
    std::fs::write(dir.join("doc.tex"), source).unwrap();
    let types = |name: &str| {
        let args = ["query", "explain", name, "-f", "doc.tex"];
        let out = crate::support::satex().args(args).current_dir(&dir).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.lines().find(|l| l.trim_start().starts_with("types ")).unwrap_or_default().to_string()
    };
    assert!(types("two").contains("glue"), "a name can be any text, so the glue decides: {}", types("two"));
    assert!(types("keys").contains("key"), "{}", types("keys"));
}

/// What satex runs by itself is no text of a package, wherever the document stands.
#[test]
fn a_signature_is_the_same_from_every_folder() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-signature-folder"));
    let sub = dir.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let source = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\end{document}\n";
    std::fs::write(sub.join("doc.tex"), source).unwrap();
    let signature = |at: &std::path::Path, file: &str| {
        let args = ["query", "explain", r"\includegraphics", "-f", file, "--format", "json"];
        let out = crate::support::satex().args(args).current_dir(at).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let found = text.split("\"signature\"").nth(1).and_then(|rest| rest.split('"').nth(1));
        found.unwrap_or_else(|| panic!("no signature in {text}")).to_string()
    };
    assert_eq!((signature(&sub, "doc.tex"), signature(&dir, "sub/doc.tex")), ("soom".into(), "soom".into()));
}
