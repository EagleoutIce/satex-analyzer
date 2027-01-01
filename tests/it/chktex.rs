//! satex's coverage of chktex's warnings, mapped in doc/chktex-coverage.md.

use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, Load, Texmf};

fn analyze(source: &str) -> Analysis {
    Machine::analyze(source, None, &bare())
}

/// A font is loaded because INITEX starts in `\nullfont`, which sets no character (tex.web § 552).
fn bare() -> Config {
    let pretex = r"\let\loadfont\font \loadfont\bodyfont=ecrm1000 \bodyfont ".into();
    Config { pretex, ..crate::support::bare() }
}

fn findings(analysis: &Analysis, code: &str) -> Vec<String> {
    satex::linter::lint(analysis)
        .into_iter()
        .filter(|record| record["code"] == code)
        .filter_map(|record| record["message"].as_str().map(str::to_string))
        .collect()
}

macro_rules! file_none {
    ($($(#[$doc:meta])* $name:ident($file:literal, $source:literal, $code:literal);)*) => {$(
        $(#[$doc])*
        #[test]
        fn $name() {
            let Some(analysis) = latex_file($file, $source) else { return };
            assert!(findings(&analysis, $code).is_empty());
        }
    )*};
}

macro_rules! bare_none {
    ($($(#[$doc:meta])* $name:ident($dir:literal, $source:literal, $code:literal);)*) => {$(
        $(#[$doc])*
        #[test]
        fn $name() {
            let doc = on_disk($dir, $source, false).expect("temporary directory");
            assert!(findings(&doc.analysis, $code).is_empty());
        }
    )*};
}

macro_rules! math_none {
    ($($(#[$doc:meta])* $name:ident($dir:literal, $body:expr, $code:literal);)*) => {$(
        $(#[$doc])*
        #[test]
        fn $name() {
            let Some(doc) = on_disk($dir, &math_document($body), true) else { return };
            assert!(findings(&doc.analysis, $code).is_empty());
        }
    )*};
}

type FindingRow = (&'static str, &'static str, &'static str, Option<&'static [&'static str]>);

fn finding_rows(rows: &[FindingRow], read: impl Fn(&str) -> Option<Analysis>) {
    crate::support::table(
        rows,
        |r| r.0,
        |&(_, source, code, texts)| {
            let found = findings(&read(source)?, code);
            match texts {
                None => (!found.is_empty()).then(|| format!("{code} reported {found:?}")),
                Some(texts) => (found.len() != 1 || !texts.iter().all(|t| found[0].contains(t)))
                    .then(|| format!("{code}: expected one finding holding {texts:?}, got {found:?}")),
            }
        },
    );
}

/// latex.ltx's `\end` raises the mismatch, so these run the kernel.
fn latex(source: &str) -> Option<Analysis> {
    satex::project::paths::which("kpsewhich").ok()?;
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    Some(Machine::analyze(source, None, &cfg))
}

#[test]
fn end_naming_the_wrong_environment_is_reported() {
    let Some(analysis) =
        latex(r"\documentclass{article}\begin{document}\begin{itemize}\item one\end{enumerate}\end{document}")
    else {
        return;
    };
    let found = findings(&analysis, "environment-mismatch");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("itemize"), "{found:?}");
    assert!(found[0].contains("enumerate"), "{found:?}");
}

#[test]
fn a_solo_end_is_reported() {
    let Some(analysis) = latex(r"\documentclass{article}\begin{document}\end{itemize}\end{document}") else {
        return;
    };
    let found = findings(&analysis, "environment-mismatch");
    assert!(
        found.iter().any(|f| f.contains(r"\begin{document}") && f.contains(r"ended by \end{itemize}")),
        "{found:?}"
    );
}

#[test]
fn an_environment_never_closed_is_reported() {
    let Some(analysis) = latex(r"\documentclass{article}\begin{document}\begin{itemize}\item one\end{document}") else {
        return;
    };
    let found = findings(&analysis, "environment-mismatch");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains(r"\begin{itemize}") && found[0].contains(r"ended by \end{document}"), "{found:?}");
}

#[test]
fn a_mismatch_after_an_error_names_the_error() {
    let Some(analysis) = latex(
        "\\documentclass{article}\n\\begin{document}\n\\begin{center}\n\\count0=x\n\\end{itemize}\n\\end{document}\n",
    ) else {
        return;
    };
    let rows: Vec<_> =
        satex::linter::lint(&analysis).into_iter().filter(|r| r["code"] == "environment-mismatch").collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["severity"], "error", "{rows:?}");
    assert!(rows[0]["message"].as_str().is_some_and(|m| m.contains("may follow from the error at")), "{rows:?}");
}

const BARE: &[FindingRow] = &[
    (
        "properly_nested_environments_are_not_reported",
        r"\begin{document}\begin{itemize}\item one\end{itemize}\end{document}",
        "environment-mismatch",
        None,
    ),
    (
        "plain_tex_primitives_with_no_latex_alternative_are_not_reported",
        r"\catcode`\@=11 \expandafter\relax\expandafter\relax\relax",
        "primitive-tex-command",
        None,
    ),
    (
        "a_latex_style_document_is_not_reported",
        r"\newcommand{\greeting}{hello}\greeting",
        "primitive-tex-command",
        None,
    ),
    (
        "a_second_italic_correction_with_nothing_between_is_reported",
        r"word\/\/ more",
        "stray-italic-correction",
        Some(&["nothing was set"]),
    ),
    (
        "an_italic_correction_followed_by_a_letter_is_not_reported",
        r"word\/ more\/ still",
        "stray-italic-correction",
        None,
    ),
    (
        "an_acute_accent_for_an_apostrophe_is_reported",
        "It is Andre\u{b4}s book.",
        "wrong-quote-character",
        Some(&["acute accent"]),
    ),
    ("proper_quotation_marks_are_not_reported", "He said ``hello'' to me.", "wrong-quote-character", None),
    (
        "a_quotation_opened_with_an_apostrophe_is_reported",
        "He said 'hello' to me.",
        "quote-direction",
        Some(&["opens a quotation"]),
    ),
    (
        "a_quotation_closed_with_a_backtick_is_reported",
        "He said ``hello` to me.",
        "quote-direction",
        Some(&["a double closing quote belongs"]),
    ),
    ("a_run_mixing_both_marks_is_reported", "A `' here.", "quote-direction", Some(&["empty quotation"])),
    (
        "apostrophes_and_elisions_are_not_reported",
        "Don't stop the boys' rock 'n' roll of the '90s.",
        "quote-direction",
        None,
    ),
    (
        "three_quotation_marks_in_a_row_are_reported",
        "A ``` run of three.",
        "quote-ligature",
        Some(&["nothing between them"]),
    ),
    (
        "punctuation_inside_a_quotation_is_reported",
        "He said ``hello.'' and left.",
        "quote-punctuation",
        Some(&["punctuation inside the quote"]),
    ),
    ("punctuation_after_a_quotation_is_not_reported", "He said ``hello''. Then he left.", "quote-punctuation", None),
    (
        "hand_set_quotation_marks_suggest_csquotes",
        "He said ``hello'' and ``goodbye'' to me.",
        "csquotes-available",
        Some(&["4 quotation marks"]),
    ),
    (
        "a_correctly_spaced_sentence_is_not_reported",
        r"\begin{document}One thing here. Another thing there. A. Smith wrote it.\end{document}",
        "sentence-spacing",
        None,
    ),
    (
        "punctuation_against_its_word_is_not_reported",
        r"\begin{document}one, two; three here.\end{document}",
        "space-before-punctuation",
        None,
    ),
    // chktex warning 30: `Multiple spaces detected in input.` TeX reads a run of spaces as one token, so only one
    // reached the page.
    (
        "spaces_the_run_collapsed_are_not_reported",
        "\\begin{document}one  two   three here.\\end{document}",
        "double-space",
        None,
    ),
    (
        "a_parenthesis_spaced_correctly_is_not_reported",
        r"\begin{document}The value (two) is one.\end{document}",
        "parenthesis-spacing",
        None,
    ),
];

#[test]
fn bare_documents_report_what_chktex_would() {
    finding_rows(BARE, |source| Some(analyze(source)));
}

#[test]
fn plain_tex_primitives_with_a_latex_alternative_are_reported() {
    let analysis = analyze(r"\hskip 1pt \vskip 1pt");
    let found = findings(&analysis, "primitive-tex-command");
    assert!(found.iter().any(|m| m.contains("\\hskip")), "{found:?}");
    assert!(found.iter().any(|m| m.contains("\\vskip")), "{found:?}");
}

#[test]
fn a_csname_role_with_no_loaded_alternative_is_not_reported() {
    let analysis = analyze(r"\expandafter\let\csname foo\endcsname\relax");
    assert!(
        findings(&analysis, "primitive-tex-command").is_empty(),
        "{:?}",
        findings(&analysis, "primitive-tex-command")
    );
}

#[test]
fn an_explicit_override_with_no_alternative_is_still_reported() {
    let cfg = Config {
        load: Load { packages: false, classes: false, inputs: false, format: false, ..Default::default() },
        texmf: Texmf { kpsewhich: false, ..Default::default() },
        latex_alternatives: std::collections::BTreeMap::from([("expandafter".to_string(), String::new())]),
        ..crate::support::config()
    };
    let analysis = Machine::analyze(r"\expandafter\relax\relax", None, &cfg);
    let found = findings(&analysis, "primitive-tex-command");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("\\expandafter"), "{found:?}");
}

#[test]
fn an_italic_correction_in_math_mode_is_reported() {
    let Some(analysis) = latex(r"\documentclass{article}\begin{document}text $x\/y$ more\end{document}") else {
        return;
    };
    let found = findings(&analysis, "zero-italic-correction");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("math mode"), "{found:?}");
}

#[test]
fn an_italic_correction_in_front_of_a_period_is_reported() {
    let analysis = analyze(r"word\/. More");
    let found = findings(&analysis, "stray-italic-correction");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains('.'), "{found:?}");
}

#[test]
fn an_italic_correction_a_closing_brace_hides_the_period_from_is_reported() {
    let Some(analysis) = latex(r"\documentclass{article}\begin{document}\textit{word\/}. More\end{document}") else {
        return;
    };
    let found = findings(&analysis, "stray-italic-correction");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains('.'), "{found:?}");
}

fn latex_file(name: &str, source: &str) -> Option<Analysis> {
    satex::project::paths::which("kpsewhich").ok()?;
    let dir = crate::support::tmp_root().join(format!("satex-chktex-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(name);
    std::fs::write(&path, source).ok()?;
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    Some(Machine::analyze(source, Some(&path), &cfg))
}

#[test]
fn a_text_accent_on_a_dotted_letter_is_reported() {
    let Some(analysis) =
        latex_file("accent.tex", "\\documentclass{article}\n\\begin{document}\nna\\^jve\n\\end{document}\n")
    else {
        return;
    };
    let found = findings(&analysis, "accent-on-dotted-letter");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains('j'), "{found:?}");
}

file_none! {
    a_text_accent_the_encoding_composes_is_not_reported("composed.tex", "\\documentclass{article}\n\\begin{document}\nna\\'ive and \\'{\\i}dem and \\^{}i\n\\end{document}\n", "accent-on-dotted-letter");
}

#[test]
fn a_math_accent_on_a_dotted_letter_is_reported() {
    let Some(analysis) =
        latex_file("mathaccent.tex", "\\documentclass{article}\n\\begin{document}\n$\\hat i$\n\\end{document}\n")
    else {
        return;
    };
    let found = findings(&analysis, "accent-on-dotted-letter");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains('i'), "{found:?}");
}

file_none! {
    a_math_accent_on_the_dotless_letter_is_not_reported("dotless.tex", "\\documentclass{article}\n\\begin{document}\n$\\hat\\imath$ and $\\bar x$\n\\end{document}\n", "accent-on-dotted-letter");
}

struct OnDisk {
    dir: std::path::PathBuf,
    analysis: Analysis,
}

impl Drop for OnDisk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn on_disk(name: &str, source: &str, kernel: bool) -> Option<OnDisk> {
    if kernel && satex::project::paths::which("kpsewhich").is_err() {
        return None;
    }
    let dir = crate::support::tmp_root().join(format!("satex-chktex-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).ok()?;
    let cfg = match kernel {
        true => Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() },
        false => bare(),
    };
    let analysis = Machine::analyze(source, Some(&path), &cfg);
    Some(OnDisk { dir, analysis })
}

#[test]
fn a_directive_in_an_own_verbatim_environment_is_text() {
    let source = "\\documentclass{article}\n\\usepackage{verbatim}\n\\newenvironment{code}{\\verbatim}{\\endverbatim}\n\\begin{document}\n\
                  \\begin{code}\n% satex-disable-file\n\\end{code}\nSee the text (here.\n\\end{document}\n";
    let Some(doc) = on_disk("own-verbatim-directive", source, true) else { return };
    assert!(!findings(&doc.analysis, "unbalanced-brackets").is_empty());
}

#[test]
fn a_file_with_more_openers_than_closers_is_reported() {
    let doc = on_disk("open", "\\begin{document}\nThis (is a test. And [this too.\n\\end{document}\n", false)
        .expect("temporary directory");
    let found = findings(&doc.analysis, "unbalanced-brackets");
    assert!(found.iter().any(|m| m.contains("1 `(` and 0 `)`")), "{found:?}");
    assert!(found.iter().any(|m| m.contains("1 `[` and 0 `]`")), "{found:?}");
}

bare_none! {
    brackets_that_match_are_not_reported("match", "\\begin{document}\nBalanced (ok) and [ok].\n\\end{document}\n", "unbalanced-brackets");
}

#[test]
fn a_half_open_interval_is_not_a_mismatch() {
    let Some(doc) = on_disk(
        "interval",
        "\\documentclass{article}\n\\begin{document}\nThe interval $[a,b)$ is half-open.\n\\end{document}\n",
        true,
    ) else {
        return;
    };
    assert!(findings(&doc.analysis, "unbalanced-brackets").is_empty());
}

bare_none! {
    /// Both lists are empty until `satex.yaml` sets them, so the rule is silent here.
    no_user_pattern_is_configured_by_default("patterns", "\\begin{document}\nChkTeX is spelled Chk\\TeX.\n\\end{document}\n", "user-pattern");
}

#[test]
fn an_escaped_period_after_a_command_is_reported() {
    let doc = on_disk("escape", "\\begin{document}\nA \\TeX\\. Right?\n\\end{document}\n", false)
        .expect("temporary directory");
    let found = findings(&doc.analysis, "unintended-escape");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("\\TeX") && found[0].contains("\\."), "{found:?}");
}

bare_none! {
    a_plain_period_after_a_command_is_not_reported("period", "\\begin{document}\nA \\TeX. Right?\n\\end{document}\n", "unintended-escape");
    /// `\,` is a thin space in math, where chktex reports it all the same.
    an_escaped_mark_in_math_is_not_reported("mathmark", "\\begin{document}\n$\\alpha\\, dx$\n\\end{document}\n", "unintended-escape");
}

#[test]
fn a_todo_marker_in_a_comment_is_reported() {
    let doc = on_disk("todo", "\\begin{document}\nHello. % TODO: fix this later\n\\end{document}\n", false)
        .expect("temporary directory");
    let found = findings(&doc.analysis, "comment-marker");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("TODO") && found[0].contains("fix this later"), "{found:?}");
}

bare_none! {
    a_comment_without_a_marker_is_not_reported("remark", "\\begin{document}\nHello. % a remark about TODOS\n\\end{document}\n", "comment-marker");
}

/// `fancyvrb` drops the rest of the closing line, the kernel's `verbatim` keeps it.
#[test]
fn text_a_verbatim_environment_drops_is_reported() {
    let Some(doc) = on_disk(
        "fancyvrb",
        "\\documentclass{article}\n\\usepackage{fancyvrb}\n\\begin{document}\n\
\\begin{Verbatim}\ncode\n\\end{Verbatim} tail two\n\\end{document}\n",
        true,
    ) else {
        return;
    };
    let found = findings(&doc.analysis, "ignored-verbatim-tail");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("tail two"), "{found:?}");
}

#[test]
fn text_the_kernel_verbatim_keeps_is_not_reported() {
    let Some(doc) = on_disk(
        "verbatim",
        "\\documentclass{article}\n\\begin{document}\n\
\\begin{verbatim}\ncode\n\\end{verbatim} tail three\n\\end{document}\n",
        true,
    ) else {
        return;
    };
    assert!(findings(&doc.analysis, "ignored-verbatim-tail").is_empty());
}

#[test]
fn a_straight_double_quote_is_reported() {
    let analysis = analyze(r#"He said "hello" to me."#);
    let found = findings(&analysis, "wrong-quote-character");
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].contains("opens a quotation"), "{found:?}");
    assert!(found[1].contains("closes a quotation"), "{found:?}");
}

#[test]
fn a_prime_in_math_mode_is_not_reported() {
    let Some(analysis) = latex(r"\documentclass{article}\begin{document}$f'(x)$ and $a''$\end{document}") else {
        return;
    };
    assert!(findings(&analysis, "quote-direction").is_empty());
    assert!(findings(&analysis, "csquotes-available").is_empty());
}

#[test]
fn marks_the_group_kept_apart_are_not_reported() {
    let Some(analysis) = latex(r"\documentclass{article}\begin{document}A ``{}` run.\end{document}") else { return };
    assert!(findings(&analysis, "quote-ligature").is_empty());
}

#[test]
fn a_document_with_csquotes_is_not_asked_to_load_it() {
    let Some(analysis) =
        latex(r"\documentclass{article}\usepackage{csquotes}\begin{document}\enquote{hello}\end{document}")
    else {
        return;
    };
    assert!(findings(&analysis, "csquotes-available").is_empty());
}

#[test]
fn a_language_that_does_not_use_english_quotes_gets_no_english_advice() {
    let Some(analysis) = latex(
        r#"\documentclass{article}\usepackage[french]{babel}\begin{document}Il a dit 'ceci` et "cela".\end{document}"#,
    ) else {
        return;
    };
    assert!(findings(&analysis, "quote-direction").is_empty());
    assert!(findings(&analysis, "wrong-quote-character").is_empty());
}

#[test]
fn quotes_follow_the_language_in_force_at_the_mark() {
    let switched = |main: &str, to: &str| {
        latex(&format!(
            r#"\documentclass{{article}}\usepackage[{to},{main}]{{babel}}\begin{{document}}\selectlanguage{{{to}}}He said ''Hello''.\selectlanguage{{{main}}}\end{{document}}"#
        ))
    };
    let Some(english) = switched("ngerman", "english") else { return };
    assert_eq!(findings(&english, "quote-direction").len(), 1);
    let Some(german) = switched("english", "ngerman") else { return };
    assert!(findings(&german, "quote-direction").is_empty());
}

fn math_document(body: &str) -> String {
    format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
}

#[test]
fn dollars_around_math_are_reported() {
    let Some(doc) = on_disk("dollars", &math_document(r"Display $$a+b$$ and inline $c+d$ here."), true) else {
        return;
    };
    let found = findings(&doc.analysis, "math-shift-dollars");
    // Only the display: inline `$` sets what `\(` does.
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("$$ … $$") && found[0].contains(r"\[ … \]"), "{found:?}");
}

math_none! {
    latex_math_delimiters_are_not_reported("delimiters", r"Display \[a+b\] and inline \(c+d\) here.", "math-shift-dollars");
}

#[test]
fn a_script_of_more_than_one_token_is_reported() {
    let Some(doc) = on_disk("script", &math_document(r"Math $x_12$ and $y^abc$ here."), true) else {
        return;
    };
    let found = findings(&doc.analysis, "math-script-braces");
    assert!(found.iter().any(|m| m.contains("`_12`")), "{found:?}");
    assert!(found.iter().any(|m| m.contains("`^abc`")), "{found:?}");
    let all = satex::linter::lint(&doc.analysis);
    let kinds: Vec<_> = all.iter().filter(|r| r["code"] == "math-script-braces").map(|r| &r["applicability"]).collect();
    assert!(!kinds.is_empty() && kinds.iter().all(|k| **k == "unsafe"), "{kinds:?}");
}

#[test]
fn a_script_on_a_closing_bracket_is_reported() {
    let Some(doc) = on_disk("bracket", &math_document(r"Math $(a+b)^2$ and $[c]_i$ here."), true) else {
        return;
    };
    let found = findings(&doc.analysis, "math-script-braces");
    assert!(found.iter().any(|m| m.contains("`^` attaches only to the `)`")), "{found:?}");
    assert!(found.iter().any(|m| m.contains("`_` attaches only to the `]`")), "{found:?}");
    // the usual notation `(a+b)^2` sets as meant: a note, never a warning
    let levels: Vec<String> = satex::linter::lint(&doc.analysis)
        .into_iter()
        .filter(|r| r["code"] == "math-script-braces")
        .filter_map(|r| r["severity"].as_str().map(str::to_string))
        .collect();
    assert!(!levels.is_empty() && levels.iter().all(|s| s == "info"), "{levels:?}");
}

#[test]
fn math_set_from_a_macro_body_reports_no_script_at_its_definition() {
    let defs = "\\ExplSyntaxOn\n\\cs_new:Npn \\my_show: { [a] }\n\\tl_new:N \\l_my_tl\n\\cs_new:Npn \\my_x: { x }\n\\ExplSyntaxOff\n";
    for (name, body) in [
        ("error", "\\my_x:\n\\ExplSyntaxOn \\my_show: \\my_x: \\ExplSyntaxOff"),
        ("dollar", "\\ExplSyntaxOn $\\my_show: \\my_x:$ \\ExplSyntaxOff"),
        ("paren", "\\ExplSyntaxOn \\( \\my_show: \\) \\ExplSyntaxOff"),
        ("letter", "\\ExplSyntaxOn $a_bc$ \\ExplSyntaxOff"),
    ] {
        let source = format!("\\documentclass{{article}}\n{defs}\\begin{{document}}\n{body}\n\\end{{document}}\n");
        let Some(doc) = on_disk(&format!("bodymath-{name}"), &source, true) else { return };
        let lines: Vec<u64> = satex::linter::lint(&doc.analysis)
            .into_iter()
            .filter(|r| r["code"] == "math-script-braces")
            .filter_map(|r| r["line"].as_u64())
            .collect();
        assert!(lines.iter().all(|l| !(2..=6).contains(l)), "{name}: {lines:?}");
        assert_eq!(name == "letter", lines.contains(&8), "{name}: {lines:?}");
    }
}

math_none! {
    a_script_after_right_is_not_reported("right", r"Math $\left(a+b\right)^2$ and $x^{12}$ here.", "math-script-braces");
}

#[test]
fn a_brace_after_left_is_reported() {
    let Some(doc) = on_disk("left", &math_document(r"Math $\left{a\right}$ here."), true) else {
        return;
    };
    let found = findings(&doc.analysis, "delimiter-not-followed");
    assert!(found.iter().any(|m| m.contains(r"missing delimiter after `\left`: `{`")), "{found:?}");
    assert!(found.iter().any(|m| m.contains(r"missing delimiter after `\right`: `}`")), "{found:?}");
}

#[test]
fn an_escaped_brace_after_left_is_not_reported() {
    let source = math_document(r"Math $\left\{a\right\}$ and $\left(b\right)$ here.");
    let Some(doc) = on_disk("escaped", &source, true) else {
        return;
    };
    assert!(findings(&doc.analysis, "delimiter-not-followed").is_empty());
}

#[test]
fn math_left_open_is_reported() {
    let Some(doc) = on_disk("left-open", &math_document("Text $x + y\n\nnext paragraph"), true) else {
        return;
    };
    let found = findings(&doc.analysis, "math-still-open");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("math mode was still on"), "{found:?}");
}

#[test]
fn a_database_named_behind_a_newline_is_named() {
    let body =
        "\\makeatletter\\immediate\\write\\@auxout{\\string\\bibstyle{plain}^^J\\string\\bibdata{refs}}\\cite{k}";
    let Some(doc) = on_disk("newline-bibdata", &math_document(body), true) else { return };
    assert!(findings(&doc.analysis, "missing-bibliography").is_empty());
}

#[test]
fn an_unclosed_formula_is_shown_at_its_dollar() {
    for (name, body, at) in
        [("two", "Costs \\$5, $a$ and $x + y\ngoes on\n\nnext", (3, 20)), ("display", "\\[ x\n\n\\] next", (4, 1))]
    {
        let Some(doc) = on_disk(&format!("dollar-{name}"), &math_document(body), true) else { return };
        let found = satex::linter::lint(&doc.analysis);
        let r = found.iter().find(|r| r["code"] == "math-still-open").unwrap_or_else(|| panic!("{name}: {found:?}"));
        assert_eq!((r["line"].as_u64(), r["col"].as_u64()), (Some(at.0), Some(at.1)), "{name}: {r:?}");
    }
}

#[test]
fn each_paragraph_left_in_math_is_reported() {
    let body = "Costs $x + y\n\nand $a$ then\n\nmore $z +\n1\n\n$\\hrule x$\n\nThe $end$.";
    let Some(doc) = on_disk("left-open-each", &math_document(body), true) else { return };
    let found = satex::linter::lint(&doc.analysis);
    let at: Vec<_> = found.iter().filter(|r| r["code"] == "math-still-open").map(|r| r["line"].as_u64()).collect();
    // pdflatex: Missing $ inserted at lines 4, 9, 10 and 11
    assert_eq!(at, [3, 7, 10].map(Some), "{found:?}");
}

math_none! {
    a_last_display_is_not_left_open("lastdisplay", r"\begin{equation} x \end{equation}", "math-still-open");
}

math_none! {
    a_formula_whose_argument_swallows_the_end_is_not_left_open("swallowed", r"Text $x \sqrt[3{y} and text.", "math-still-open");
}

math_none! {
    closed_math_is_not_reported("closed", r"Text $x + y$ here.", "math-still-open");
}

#[test]
fn math_open_where_a_limit_stopped_the_run_is_not_reported() {
    let source = "\\catcode`\\$=3 \\catcode`\\{=1 \\catcode`\\}=2 \\count1=0\n\
                  \\def\\b{\\advance\\count1 by 1 \\ifnum\\count1<100000000 \\expandafter\\b\\fi}\n\
                  Text $x \\b y$ here.\n";
    let mut cfg = bare();
    cfg.limits.steps = 100_000;
    let analysis = Machine::analyze(source, None, &cfg);
    assert!(findings(&analysis, "math-still-open").is_empty());
}

#[test]
fn a_math_delimiter_in_the_wrong_mode_is_reported() {
    let Some(doc) = on_disk("badmath", &math_document(r"Text $a$ \) here."), true) else {
        return;
    };
    let found = findings(&doc.analysis, "math-mode-mismatch");
    assert!(found.iter().any(|m| m.contains(r"`\)` expects math mode to be on here")), "{found:?}");
}

math_none! {
    /// `\protected@edef` stores `\(x\)` without running it, so there is no `\@badmath` in any mode.
    a_math_delimiter_that_is_only_stored_is_not_reported("stored", r"\makeatletter\protected@edef\e{\(x\)}\makeatother Text.", "math-mode-mismatch");
    paired_math_delimiters_are_not_reported("paired", r"Text \(a\) and \[b\] here.", "math-mode-mismatch");
}

#[test]
fn an_operator_name_in_math_italic_is_reported() {
    let Some(doc) = on_disk("operator", &math_document(r"Write $sin(x)$ here."), true) else {
        return;
    };
    let found = findings(&doc.analysis, "math-operator-name");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains(r"`\sin`"), "{found:?}");
}

math_none! {
    an_operator_set_by_its_command_is_not_reported("upright", r"Write $\sin(x)$ and $\mathrm{sin}(x)$ here.", "math-operator-name");
    letters_with_no_command_behind_them_are_not_reported("letters", r"Write $abc$ here.", "math-operator-name");
    a_command_that_is_no_operator_is_not_suggested("no-operator", r"Write $section$ here.", "math-operator-name");
}

#[test]
fn three_periods_are_reported() {
    let Some(doc) = on_disk("dots", &math_document(r"Text ... here and $1 + ... + 2$ there."), true) else {
        return;
    };
    let found = findings(&doc.analysis, "ellipsis-dots");
    assert!(found.iter().any(|m| m.contains(r"`\dots`")), "{found:?}");
    assert!(found.iter().any(|m| m.contains(r"`\cdots`")), "{found:?}");
}

math_none! {
    an_ellipsis_command_is_not_reported("ldots", r"Text \dots{} here and $x_1, \ldots, x_n$ there.", "ellipsis-dots");
}

#[test]
fn an_x_between_numbers_is_reported() {
    let Some(doc) = on_disk("times", &math_document(r"Screen 640x480 and $3x4$ here."), true) else {
        return;
    };
    let found = findings(&doc.analysis, "dimension-times");
    assert!(found.iter().any(|m| m.contains("`640x480`") && m.contains(r"`$\times$`")), "{found:?}");
    assert!(found.iter().any(|m| m.contains("`3x4`") && m.contains(r"`\times`")), "{found:?}");
}

math_none! {
    an_x_beside_letters_is_not_reported("letter-x", r"Screen 640 by 480 and ax4 and 4xa here.", "dimension-times");
    an_x_inside_an_identifier_is_not_reported("ident-x", r"Widget w120x5 and $v3x4$ here.", "dimension-times");
}

#[test]
fn punctuation_on_the_wrong_side_of_a_formula_is_reported() {
    let Some(doc) = on_disk("punctuation", &math_document("Inline $a+b.$ Here.\n\\[ c+d \\]."), true) else {
        return;
    };
    let found = findings(&doc.analysis, "math-punctuation");
    assert!(found.iter().any(|m| m.contains("set inside the formula")), "{found:?}");
    assert!(found.iter().any(|m| m.contains("set after the display")), "{found:?}");
}

#[test]
fn punctuation_after_an_equation_environment_is_reported() {
    let Some(doc) = on_disk("equation", &math_document(r"\begin{equation} a+b \end{equation}."), true) else {
        return;
    };
    let found = findings(&doc.analysis, "math-punctuation");
    assert!(found.iter().any(|m| m.contains("set after the display")), "{found:?}");
}

#[test]
fn a_mark_inside_a_name_is_not_sentence_punctuation() {
    let Some(doc) = on_disk("name-mark", &math_document("It adds a $use?$ edge, and $x.$ then."), true) else {
        return;
    };
    let found = findings(&doc.analysis, "math-punctuation");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("`use?` is a name"), "{found:?}");
}

math_none! {
    punctuation_on_the_right_side_is_not_reported("inside", "Inline $a+b$, here.\n\\[ c+d. \\]", "math-punctuation");
}

#[test]
fn a_command_that_ate_its_space_is_reported() {
    let source = "\\documentclass{article}\n\\begin{document}\nQ \\TeX ok.\n\\end{document}\n";
    let Some(doc) = on_disk("terminated", source, true) else { return };
    let found = findings(&doc.analysis, "command-terminated-space");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("TEXok"), "{found:?}");
}

#[test]
fn a_command_that_sets_nothing_where_the_space_stood_is_not_reported() {
    let source = "\\documentclass{article}\n\\begin{document}\nR {\\rm rm} q.\nS \\noindent nn.\n\
                  \\begin{itemize}\n\\item ii jj\n\\end{itemize}\nU $\\alpha x$ v.\n\\end{document}\n";
    let Some(doc) = on_disk("silent-space", source, true) else { return };
    assert!(findings(&doc.analysis, "command-terminated-space").is_empty());
}

#[test]
fn an_active_character_that_ate_its_space_is_reported() {
    let source = "\\documentclass{article}\n\\usepackage[T1]{fontenc}\n\\usepackage[ngerman]{babel}\n\\begin{document}\n\
                  A \"Haus\" und B~ ok.\n\\end{document}\n";
    let Some(doc) = on_disk("active-space", source, true) else { return };
    let found = findings(&doc.analysis, "command-terminated-space");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("`\"`") && found[0].contains("Hausünd"), "{found:?}");
}

/// The space is gone because an argument scan skipped it (tex.web § 393), whatever the character then sets.
#[test]
fn an_active_character_that_ate_its_space_is_reported_in_ot1() {
    let source = "\\documentclass{article}\n\\usepackage[ngerman]{babel}\n\\begin{document}\n\
                  A \"Haus\" und \"Baum\" test D\" {u}nd B~ ok.\n\\end{document}\n";
    let found = records("active-space-ot1", source, "command-terminated-space");
    let texts: Vec<_> = found.iter().map(|r| r["message"].as_str().unwrap_or_default()).collect();
    assert_eq!(found.len(), 3, "{found:?}");
    // Before a `t`, `"` takes it as its argument in babel-german 3.2, and is a quotation mark in 2.15.
    for (text, sets) in texts.iter().zip([&["Hausünd"][..], &["Baumttest", "Baum”test"], &["Dünd"]]) {
        assert!(sets.iter().any(|set| text.contains(&format!("`{set}`"))), "{sets:?}: {found:?}");
    }
    let space = |word: &str| source.lines().find_map(|l| l.find(word)).map(|at| at as u64 + word.len() as u64 + 1);
    assert_eq!(found[0]["col"].as_u64(), space("Haus\""), "{found:?}");
}

#[test]
fn an_active_character_that_kept_its_space_is_not_reported() {
    let body = "A \"Haus\", und \"a B\"\\ und D~ ok.";
    let cases = [
        ("kept-space-english", "", "A \"Haus\" und B."),
        ("kept-space-german", "\\usepackage[ngerman]{babel}\n", body),
    ];
    for (name, babel, body) in cases {
        let source = format!("\\documentclass{{article}}\n{babel}\\begin{{document}}\n{body}\n\\end{{document}}\n");
        let found = records(name, &source, "command-terminated-space");
        assert!(found.is_empty(), "{name}: {found:?}");
    }
}

/// t1enc.def declares `\ss` at slot 255.
#[test]
fn a_t1_slot_reads_as_its_encoding_declares_it() {
    let source = "\\documentclass{article}\n\\usepackage[T1]{fontenc}\n\\usepackage[ngerman]{babel}\n\\begin{document}\n\
                  A Haus\" sind B.\n\\end{document}\n";
    let Some(doc) = on_disk("t1-slot-sharp-s", source, true) else { return };
    let found = findings(&doc.analysis, "command-terminated-space");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("Hausßind"), "{found:?}");
}

#[test]
fn a_message_quoting_a_t1_word_shows_its_sharp_s() {
    let source = "\\documentclass{article}\n\\usepackage[T1]{fontenc}\n\\usepackage[ngerman]{babel}\n\\begin{document}\n\
                  Es ist spaet. gro\"se Haeuser stehen da.\n\\end{document}\n";
    let Some(doc) = on_disk("t1-slot-message", source, true) else { return };
    let found = findings(&doc.analysis, "sentence-capital");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("große"), "{found:?}");
}

#[test]
fn a_macro_that_takes_the_letters_as_its_argument_is_not_reported() {
    let source = "\\documentclass{article}\n\\def\\two#1{<#1>}\n\\begin{document}\nQ \\two abc.\n\\end{document}\n";
    let Some(doc) = on_disk("argument-space", source, true) else { return };
    assert!(findings(&doc.analysis, "command-terminated-space").is_empty());
}

#[test]
fn letters_in_an_operator_definition_are_not_reported() {
    let source = "\\documentclass{article}\n\\usepackage{amsmath}\n\\DeclareMathOperator{\\argmin}{arg\\,min}\n\\begin{document}\n$\\argmin_x f$ and $\\operatorname{arg\\,max} g$\n\\end{document}\n";
    let Some(doc) = on_disk("operator-def", source, true) else { return };
    assert!(findings(&doc.analysis, "math-operator-name").is_empty());
}

#[test]
fn a_space_in_front_of_a_reference_is_reported() {
    let source = "\\documentclass{article}\n\\begin{document}\nSection \\ref{a} is next.\\label{a}\n\\end{document}\n";
    let Some(doc) = on_disk("tie", source, true) else { return };
    let found = findings(&doc.analysis, "missing-nonbreaking-space");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("the reference"), "{found:?}");
}

#[test]
fn a_space_in_front_of_a_reference_after_a_non_ascii_letter_is_reported() {
    let source =
        "\\documentclass{article}\n\\begin{document}\nGrüße \\ref{a} und x ü x \\ref{a}.\\label{a}\n\\end{document}\n";
    let Some(doc) = on_disk("tie-utf8", source, true) else { return };
    let found = findings(&doc.analysis, "missing-nonbreaking-space");
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn a_bare_reference_after_non_ascii_letters_is_quoted_whole() {
    let source = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{q}\n\
                  éééé see \\ref{q} and more.\n\\end{document}\n";
    let Some(doc) = on_disk("bare-ref-bytes", source, true) else { return };
    let found = findings(&doc.analysis, "bare-reference");
    assert!(found.iter().any(|m| m.contains("`\\ref{q}` sets")), "{found:?}");
}

#[test]
fn a_wrapper_around_a_copy_of_ref_is_a_wrapper() {
    for copy in ["ref", "myref"] {
        let source = format!(
            "\\documentclass{{article}}\n\\let\\myref\\ref\n\\newcommand{{\\secref}}[1]{{Section~\\{copy}{{#1}}}}\n\
             \\begin{{document}}\n\\section{{A}}\\label{{q}}\nAs in \\ref{{q}} we go on.\n\\end{{document}}\n"
        );
        let Some(doc) = on_disk(&format!("wrap-{copy}"), &source, true) else { return };
        let records = satex::linter::lint(&doc.analysis);
        let found: Vec<String> =
            records.iter().filter(|r| r["code"] == "bare-reference").map(|r| format!("{:?}", r["fix"])).collect();
        assert!(found.iter().any(|fix| fix.contains("secref")), "{copy}: {found:?}");
    }
}

#[test]
fn a_space_in_front_of_a_naming_reference_is_not_reported() {
    let source = "\\documentclass{article}\n\\usepackage{cleveref}\n\\begin{document}\n\
                  Section \\label{a} see \\Cref{a} and \\cref{a} here.\n\\end{document}\n";
    let Some(doc) = on_disk("naming-ref", source, true) else { return };
    assert!(findings(&doc.analysis, "missing-nonbreaking-space").is_empty());
}

#[test]
fn a_reference_that_opens_a_paragraph_is_not_reported() {
    let source =
        "\\documentclass{article}\n\\begin{document}\n\\label{a}\n\\ref{a} opens a paragraph.\n\\end{document}\n";
    let Some(doc) = on_disk("vertical-tie", source, true) else { return };
    assert!(findings(&doc.analysis, "missing-nonbreaking-space").is_empty());
    assert!(findings(&doc.analysis, "space-before-command").is_empty());
}

fn cleveref_records(name: &str, body: &str) -> Vec<satex::queries::query::Record> {
    let source = format!("\\documentclass{{article}}\n{body}");
    let Some(doc) = on_disk(name, &source, true) else { return Vec::new() };
    satex::linter::lint(&doc.analysis).into_iter().filter(|r| r["code"] == "prefer-cleveref").collect()
}

fn replacements(record: &satex::queries::query::Record) -> Vec<String> {
    let edits = record.get("edits").and_then(|e| e.as_array()).cloned().unwrap_or_default();
    edits.iter().filter_map(|e| e["replacement"].as_str().map(str::to_string)).collect()
}

#[test]
fn a_hand_written_name_is_fixed_to_cref_when_cleveref_is_loaded() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\usepackage{cleveref}\n\\begin{document}\n\\section{A}\\label{sec:x}\n\
                Section~\\ref{sec:x}, Sec.~\\ref{sec:x}, see section~\\ref{sec:x} here.\n\
                Sections~\\ref{sec:x} and~\\ref{sec:x}.\n\\end{document}\n";
    let found = cleveref_records("cleveref-loaded", body);
    let fixes: Vec<String> = found.iter().flat_map(replacements).collect();
    assert_eq!(fixes, [r"\Cref{sec:x}", r"\cref{sec:x}", r"\Cref{sec:x,sec:x}"], "{found:?}");
    assert!(found[0]["message"].as_str().unwrap().contains(r"`\Cref{sec:x}`"), "{found:?}");
}

#[test]
fn a_hand_written_name_loads_cleveref_after_hyperref_when_it_is_missing() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\usepackage{hyperref}\n\\begin{document}\n\\section{A}\\label{sec:x}\nSection~\\ref{sec:x}.\n\\end{document}\n";
    let found = cleveref_records("cleveref-missing", body);
    assert_eq!(found.len(), 1, "{found:?}");
    let message = found[0]["message"].as_str().unwrap();
    let fix = found[0]["fix"].as_str().unwrap();
    assert!(fix.contains("load cleveref (after hyperref)") && message.contains(r"\Cref{sec:x}"), "{message} / {fix}");
    assert_eq!(replacements(&found[0]), ["\\usepackage{cleveref}\n", r"\Cref{sec:x}"], "{found:?}");
    assert_eq!(found[0]["edits"][0]["start"]["line"], 3, "{found:?}");
}

/// pdflatex: with cleveref loaded, `\\cref` prints `fig. 1`.
#[test]
fn the_wording_of_a_cleveref_that_is_not_loaded_is_not_claimed() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\begin{document}\nSee figure~\\ref{f:x}.\n\\begin{figure}x\\caption{A}\\label{f:x}\\end{figure}\n\\end{document}\n";
    let found = cleveref_records("cleveref-wording", body);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(!found[0]["message"].as_str().unwrap().contains("prints"), "{found:?}");
}

#[test]
fn the_name_must_fit_the_kind_of_the_label() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\usepackage{cleveref}\n\\begin{document}\n\\begin{figure}\\caption{c}\\label{f:y}\\end{figure}\n\
                Figure~\\ref{f:y} is one.\nSee table~\\ref{f:y} and in~\\ref{f:y}.\n\\end{document}\n";
    let found = cleveref_records("cleveref-kind", body);
    let fixes: Vec<String> = found.iter().flat_map(replacements).collect();
    assert_eq!(fixes, [r"\Cref{f:y}"], "{found:?}");
}

#[test]
fn names_and_lists_follow_the_kind_and_the_plural() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\usepackage{hyperref}\n\\usepackage{cleveref}\n\\begin{document}\n\\section{A}\\label{sec:a}\n\
                \\begin{figure}\\caption{F}\\label{fig:f}\\end{figure}\n\\section{B}\\label{sec:b}\n\
                Section~\\ref{sec:a} and Figure~\\ref{fig:f}, see~\\ref{sec:b}, \
                Sections~\\ref{sec:a} and~\\ref{sec:b}.\n\\end{document}\n";
    let found = cleveref_records("cleveref-repro", body);
    let fixes: Vec<String> = found.iter().flat_map(replacements).collect();
    assert_eq!(fixes, [r"\Cref{sec:a}", r"\Cref{fig:f}", r"\Cref{sec:a,sec:b}"], "{found:?}");
}

#[test]
fn a_plain_document_is_told_to_load_cleveref_for_a_named_reference() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\begin{document}\n\\section{A}\\label{sec:a}\nSection~\\ref{sec:a}.\nWe see~\\ref{sec:a} and in~\\ref{sec:a}.\n\\end{document}\n";
    let found = cleveref_records("cleveref-plain", body);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0]["fix"].as_str().unwrap().contains("load cleveref"), "{found:?}");
    // No `\usepackage` to follow: the load goes on the line after `\documentclass`,
    // before anything the document defines.
    assert_eq!(replacements(&found[0]), ["\\usepackage{cleveref}\n", r"\Cref{sec:a}"], "{found:?}");
    assert_eq!(found[0]["edits"][0]["start"]["line"], 2, "{found:?}");
}

#[test]
fn a_reference_without_a_name_is_not_a_cleveref_candidate() {
    let body = "\\usepackage{amsmath}\n\\begin{document}\n\\section{A}\\label{x}\n\
                \\eqref{x} (\\ref{x}) \\pageref{x} \\ref{x} and e.g.~\\ref{x} \\foo~\\ref{x} see~\\ref{x} in~\\ref{x}.\n\\end{document}\n";
    let found = cleveref_records("cleveref-negative", body);
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_lemma_sharing_the_theorem_counter_is_named_by_its_environment() {
    let body = "\\usepackage{amsthm}\n\\usepackage{cleveref}\n\\newtheorem{theorem}{Theorem}\n\\newtheorem{lemma}[theorem]{Lemma}\n\\begin{document}\n\\begin{lemma}\\label{l}x\\end{lemma}\nBy Lemma~\\ref{l}.\n\\end{document}\n";
    let Some(doc) = on_disk("lemma-name", &format!("\\documentclass{{article}}\n{body}"), true) else { return };
    assert!(findings(&doc.analysis, "bare-reference").is_empty());
}

#[test]
fn an_unpaired_apostrophe_before_a_word_is_no_opening_quote() {
    let body = "It was 'twas the night, and 'tis the season.\nWe went out 'em all, 'cause it was late.\n\
                Rock 'n' roll and the '90s, the boys' toys.\nHe said `hello', and 'quoted' words.";
    let found = records("elisions", &math_document(body), "quote-direction");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["line"], 6, "{found:?}");
}

#[test]
fn a_sentence_ends_after_a_group_as_after_a_word() {
    let body = "This is a test. this is wrong.\nThis is \\emph{done}. this is wrong too.\n\
                This is \\textbf{Note}. this is also wrong.\nSee Prof. Jones; this is fine.";
    let source = format!(
        "\\documentclass{{article}}\n\\usepackage[english]{{babel}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
    );
    let capital = records("group-end", &source, "sentence-capital");
    let lines: Vec<_> = capital.iter().map(|r| r["line"].as_u64().unwrap_or_default()).collect();
    assert_eq!(lines, [4, 5, 6], "{capital:?}");
    let spacing = records("group-end-space", &source, "sentence-spacing");
    assert!(spacing.iter().all(|r| r["line"] == 7), "{spacing:?}");
}

#[test]
fn a_same_file_macro_text_continues_no_word() {
    let source = "\\documentclass{article}\n\\newcommand{\\foo}{FOO}\n\\begin{document}\nHello \\foo bar here.\n\nStra\\ss e is one word.\n\\end{document}\n";
    let found = records("same-file-macro", source, "command-terminated-space");
    let lines: Vec<_> = found.iter().map(|r| r["line"].as_u64().unwrap_or_default()).collect();
    assert_eq!(lines, [4], "{found:?}");
}

#[test]
fn a_bare_reference_to_a_theorem_is_reported_whatever_defined_it() {
    for (package, name) in
        [("", ""), ("\\usepackage{amsthm}", ""), ("\\usepackage{amsthm}", "\\newcommand\\theoremname{Theorem}")]
    {
        let source = format!(
            "\\documentclass{{article}}\n{package}\n\\newtheorem{{theorem}}{{Theorem}}[section]\n{name}\n\\begin{{document}}\n\\section{{A}}\n\\begin{{theorem}}\\label{{thm:a}}x\\end{{theorem}}\nProved in \\ref{{thm:a}}.\n\\end{{document}}\n"
        );
        let Some(doc) = on_disk("thm-name", &source, true) else { return };
        let found = findings(&doc.analysis, "bare-reference");
        assert!(found.len() == 1 && found[0].contains("of a theorem"), "{package} {name}: {found:?}");
    }
}

#[test]
fn the_tie_fix_writes_a_tilde_only_where_it_is_the_tie() {
    let head = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{s}\n";
    for (change, fixed) in
        [("", true), ("Code \\verb|a~b| here.\n", true), ("\\catcode`\\~=12\n", false), ("\\def~{x}\n", false)]
    {
        let source = format!("{head}{change}See the text in \\ref{{s}}.\n\\end{{document}}\n");
        let found = records("tie-held", &source, "missing-nonbreaking-space");
        assert_eq!(found.len(), 1, "{change:?}: {found:?}");
        let edits: Vec<String> = found.iter().flat_map(replacements).collect();
        assert_eq!(edits == ["~"], fixed, "{change:?}: {found:?}");
    }
}

#[test]
fn a_label_set_twice_is_what_the_last_one_numbers() {
    let equation = "\\begin{equation}x\\label{k}\\end{equation}";
    for (package, first, last, kind) in [
        ("", equation, "\\section{C}\\label{k}", "section"),
        ("\\usepackage{hyperref}", equation, "\\section{C}\\label{k}", "section"),
        ("\\usepackage{cleveref}", equation, "\\section{C}\\label{k}", "section"),
        ("\\usepackage{cleveref}", "\\section{C}\\label{k}", equation, ""),
    ] {
        let source = format!(
            "\\documentclass{{article}}\n{package}\n\\begin{{document}}\n{first}\n{last}\n\nLook at \\ref{{k}}.\n\\end{{document}}\n"
        );
        let Some(doc) = on_disk("label-twice", &source, true) else { return };
        let found = findings(&doc.analysis, "bare-reference");
        let named = found.iter().any(|m| m.contains(&format!("of a {kind},")));
        assert_eq!(named, !kind.is_empty(), "{package}: {found:?}");
        assert!(named || found.is_empty(), "{package}: {found:?}");
    }
}

#[test]
fn a_space_in_front_of_a_label_or_a_footnote_is_reported() {
    let source =
        "\\documentclass{article}\n\\begin{document}\nWord \\label{a} and text \\footnote{f} here.\n\\end{document}\n";
    let Some(doc) = on_disk("hugging", source, true) else { return };
    let found = findings(&doc.analysis, "space-before-command");
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().any(|f| f.contains("the label")), "{found:?}");
    assert!(found.iter().any(|f| f.contains("\\footnote")), "{found:?}");
}

#[test]
fn a_space_the_paragraph_end_took_is_not_before_the_mark() {
    let document = |body: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage{{listings}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
        )
    };
    let listing = "Ends here\n\\begin{lstlisting}[label=l]\nx\n\\end{lstlisting}";
    for (name, body, expected) in [("listing", listing, 0), ("last", "Ends here \\label{l}\n\nNext.", 1)] {
        let Some(doc) = on_disk(&format!("taken-space-{name}"), &document(body), true) else { return };
        let found = findings(&doc.analysis, "space-before-command");
        assert_eq!(found.len(), expected, "{name}: {found:?}");
    }
}

#[test]
fn a_tie_next_to_an_ordinary_space_is_reported() {
    let source = "\\documentclass{article}\n\\begin{document}\nDr.~ Smith and Mr. ~Jones.\n\\end{document}\n";
    let Some(doc) = on_disk("tie-space", source, true) else { return };
    let found = findings(&doc.analysis, "double-space");
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn an_abbreviation_before_a_lowercase_word_is_reported() {
    let analysis = analyze(r"\begin{document}etc. and so on and on.\end{document}");
    let found = findings(&analysis, "sentence-spacing");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("etc.") && found[0].contains("runs on"), "{found:?}");
}

#[test]
fn an_abbreviation_after_a_line_break_is_named_alone() {
    let analysis = analyze(r"\begin{document}\parbox{3cm}{per cell\\e.g. toolx and so on}\end{document}");
    let found = findings(&analysis, "sentence-spacing");
    assert!(found.iter().any(|f| f.contains("`e.g.`")) && !found.iter().any(|f| f.contains("celle")), "{found:?}");
}

#[test]
fn a_period_before_a_new_line_or_group_is_no_abbreviation() {
    let Some(analysis) = latex(
        "\\documentclass{article}\n\\usepackage{xcolor}\n\\begin{document}\n\\hspace*{1in}Indented by an inch.\n\\textcolor{brown}{henlo}!\n\nThe end. {and} so.\n\\end{document}\n",
    ) else {
        return;
    };
    let found = findings(&analysis, "sentence-spacing");
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_listed_abbreviation_before_a_capital_is_reported() {
    let titled = findings(&analyze(r"\begin{document}Ask Dr. Smith here.\end{document}"), "sentence-spacing");
    assert!(titled.len() == 1 && titled[0].contains("`Dr.`"), "{titled:?}");
    let source = r"\begin{document}Ask Dept. Smith here.\end{document}";
    assert!(findings(&analyze(source), "sentence-spacing").is_empty());
    let mut cfg = bare();
    cfg.conventions.ties.abbreviations = vec!["Dept.".into()];
    let found = findings(&Machine::analyze(source, None, &cfg), "sentence-spacing");
    assert!(found.len() == 1 && found[0].contains("`Dept.`"), "{found:?}");
}

#[test]
fn ties_before_without_ref_does_not_report_ref() {
    let source = "\\documentclass{article}\n\\begin{document}\nSection \\ref{a} and Smith \\cite{b}.\\label{a}\n\\end{document}\n";
    let Some(doc) = on_disk("ties-before", source, true) else { return };
    let path = doc.analysis.file_name(doc.analysis.main_file).to_string();
    let mut cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let run = |cfg: &Config| {
        findings(&Machine::analyze(source, Some(std::path::Path::new(&path)), cfg), "missing-nonbreaking-space")
    };
    assert_eq!(run(&cfg).len(), 2, "{:?}", run(&cfg));
    cfg.conventions.ties.before = vec!["\\cite".into()];
    let found = run(&cfg);
    assert!(found.len() == 1 && found[0].contains("citation"), "{found:?}");
    cfg.conventions.ties.before.clear();
    assert!(run(&cfg).is_empty(), "{:?}", run(&cfg));
}

#[test]
fn a_period_after_capitals_before_a_capital_is_reported() {
    let analysis = analyze(r"\begin{document}The ABC. Next one here.\end{document}");
    let found = findings(&analysis, "sentence-spacing");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("ABC") && found[0].contains("a sentence ends"), "{found:?}");
}

#[test]
fn a_space_in_front_of_punctuation_is_reported() {
    let analysis = analyze(r"\begin{document}one , two ; three here.\end{document}");
    let found = findings(&analysis, "space-before-punctuation");
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn spaces_inside_parentheses_are_reported() {
    let analysis = analyze(r"\begin{document}one ( two ) three.\end{document}");
    let found = findings(&analysis, "parenthesis-spacing");
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().all(|f| f.contains("inside the parentheses")), "{found:?}");
}

#[test]
fn a_tie_after_a_parenthesis_is_a_space() {
    let source =
        "\\documentclass{article}\n\\begin{document}\nSee (a)~one and (b)\\ two, but (c)three.\n\\end{document}\n";
    let Some(doc) = on_disk("tie-paren", source, true) else { return };
    let found = findings(&doc.analysis, "parenthesis-spacing");
    assert_eq!(found.len(), 1, "{found:?}");
}

#[test]
fn an_inline_list_label_is_not_set_against_the_item() {
    let source = "\\documentclass{article}\n\\usepackage[inline]{enumitem}\n\\begin{document}\n\\begin{enumerate*}[label=(\\arabic*)]\n\\item one \\item two\n\\end{enumerate*}\n\\end{document}\n";
    let Some(doc) = on_disk("inline-list-paren", source, true) else { return };
    assert!(findings(&doc.analysis, "parenthesis-spacing").is_empty());
}

#[test]
fn a_parenthesis_in_math_is_not_reported() {
    let source = "\\documentclass{article}\n\\begin{document}\nThe value $f (x )$ is one.\n\\end{document}\n";
    let Some(doc) = on_disk("math-paren", source, true) else { return };
    assert!(findings(&doc.analysis, "parenthesis-spacing").is_empty());
}

#[test]
fn text_set_only_on_an_undecided_path_is_not_prose() {
    let source = "\\documentclass{article}\n\\newcommand\\Edge{\\ifdim\\pdfuniformdeviate 5pt>1pt \
                  (a.north west)--([xshift=1pt]b )\\fi}\n\\begin{document}\nPlain (bad )text.\n\\Edge\n\\end{document}\n";
    let Some(doc) = on_disk("undecided-path-prose", source, true) else { return };
    let found = findings(&doc.analysis, "parenthesis-spacing");
    assert_eq!(found.len(), 1, "only the sentence: {found:?}");
}

#[test]
fn an_undefined_commands_statement_is_not_prose() {
    for (i, class) in ["", "\\documentclass{article}\n"].iter().enumerate() {
        let source = format!(
            "{class}\\begin{{document}}\nPlain (bad )text with \\emph{{known}} words .\n\n\\node (a)at(b) {{c}};\n\\LC{{(x y )}}\n\\end{{document}}\n"
        );
        let Some(doc) = on_disk(&format!("undefined-command-prose-{i}"), &source, true) else { return };
        let found = findings(&doc.analysis, "parenthesis-spacing");
        assert_eq!(found.len(), 1, "only the sentence: {found:?}");
        assert_eq!(findings(&doc.analysis, "space-before-punctuation").len(), 1);
    }
}

#[test]
fn an_undefined_environments_body_is_not_prose() {
    let source = "\\begin{document}\n\\begin{foo}\nhello (x )y .\n\\begin{foo} in(ner ) .\\end{foo}\nouter (z )w .\n\\end{foo}\nPlain (bad )text .\n\\end{document}\n";
    let Some(doc) = on_disk("undefined-environment-prose", source, true) else { return };
    assert_eq!(findings(&doc.analysis, "parenthesis-spacing").len(), 1);
    assert_eq!(findings(&doc.analysis, "space-before-punctuation").len(), 1);
}

#[test]
fn every_prose_rule_skips_an_undefined_environment() {
    let sentence = format!("{PROGRAM_TEXT} and Dr.~ Smith and {{\\em f}} before");
    let source = |body: &str| format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let Some(open) = on_disk("unknown-rules-open", &source(&sentence), true) else { return };
    let inner = format!("\\begin{{foo}}\n{sentence}\n\\end{{foo}}");
    let Some(hidden) = on_disk("unknown-rules-hidden", &source(&inner), true) else { return };
    let spoken = ["double-space", "missing-italic-correction"];
    for rule in spoken {
        assert!(!findings(&open.analysis, rule).is_empty(), "{rule} outside");
    }
    for rule in TYPOGRAPHY.into_iter().chain(spoken).chain(["unbalanced-brackets"]) {
        let found = findings(&hidden.analysis, rule);
        assert!(found.is_empty(), "{rule} inside: {found:?}");
    }
}

#[test]
fn an_undefined_commands_reach_ends_with_its_statement() {
    let reported: &[&str] = &[
        "\\foo{a}; Plain (bad )text.",
        "\\emph{\\foo (a )} Plain (bad )text.",
        "\\foo (a )\nPlain (bad )text.",
        "Gr\u{f6}\u{df}e \\foo{(a )}; Plain (bad )text.",
        "\\foo{a\n(b )\nc}\nPlain (bad )text.",
        "\\foo{a}%\n{(b )}\nPlain (bad )text.",
        "\\foo[a,\n(b )]{c}\nPlain (bad )text.",
    ];
    for (i, body) in reported.iter().enumerate() {
        let source = format!("\\begin{{document}}\n{body}\n\\end{{document}}\n");
        let Some(doc) = on_disk(&format!("undefined-reach-{i}"), &source, true) else { return };
        let found = findings(&doc.analysis, "parenthesis-spacing");
        assert_eq!(found.len(), 1, "{body}: {found:?}");
    }
}

#[test]
fn an_undefined_environment_without_its_end_reaches_as_a_command() {
    let source = "\\newcommand\\x{\\begin{foo}}\n\\begin{document}\n\\x\nPlain (bad )text.\n\\end{document}\n";
    let Some(doc) = on_disk("undefined-environment-open", source, true) else { return };
    assert_eq!(findings(&doc.analysis, "parenthesis-spacing").len(), 1);
}

#[test]
fn a_chapter_without_a_class_is_still_prose() {
    let root = "\\documentclass{article}\n\\begin{document}\n\\input{chapter}\n\\end{document}\n";
    let Some(doc) = on_disk("chapter-prose", root, true) else { return };
    let part = "Plain (bad )text with \\emph{known} words .\n\\foo (a )\nMore (bad )text.\n";
    std::fs::write(doc.dir.join("chapter.tex"), part).expect("chapter");
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(root, Some(&doc.dir.join("doc.tex")), &cfg);
    assert_eq!(findings(&analysis, "parenthesis-spacing").len(), 2);
    assert_eq!(findings(&analysis, "space-before-punctuation").len(), 1);
}

// chktex warning 4: an italic correction that sets a kern of zero, which
// satex decides from the font the character was really set in.
#[test]
fn an_italic_correction_after_an_upright_letter_is_reported() {
    let Some(analysis) = latex_file(
        "upright.tex",
        "\\documentclass{article}\n\\begin{document}\n{\\bfseries bold\\/} text\n\\end{document}\n",
    ) else {
        return;
    };
    let found = findings(&analysis, "zero-italic-correction");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("cmbx10") && found[0].contains("kern of zero"), "{found:?}");
}

#[test]
fn an_italic_correction_after_a_space_is_reported() {
    let Some(analysis) =
        latex_file("glue.tex", "\\documentclass{article}\n\\begin{document}\nword \\/ more\n\\end{document}\n")
    else {
        return;
    };
    let found = findings(&analysis, "zero-italic-correction");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("glue"), "{found:?}");
}

file_none! {
    an_italic_correction_the_font_really_has_is_not_reported("wanted.tex", "\\documentclass{article}\n\\begin{document}\n\\textit{word\\/} after and \\emph{more\\/} here\n\\end{document}\n", "zero-italic-correction");
}

// `\emph` adds the `\/` itself through `\check@icr` (ltfntcmd.dtx), so only the declaration form lacks it.
#[test]
fn leaving_a_slanted_shape_without_a_correction_is_reported() {
    let Some(analysis) = latex_file(
        "overhang.tex",
        "\\documentclass{article}\n\\begin{document}\nThe \\emph{f} and {\\em f} before roman text\n\\end{document}\n",
    ) else {
        return;
    };
    let found = findings(&analysis, "missing-italic-correction");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("cmti10") && found[0].contains("`f`"), "{found:?}");
}

file_none! {
    a_slanted_letter_ending_a_box_is_not_reported("boxed.tex", "\\documentclass{article}\n\\begin{document}\nThe \\mbox{\\em f}\\mbox{x} roman\n\\end{document}\n", "missing-italic-correction");
    a_slanted_shape_that_ends_with_a_correction_is_not_reported("corrected.tex", "\\documentclass{article}\n\\begin{document}\nThe \\emph{f\\/} before roman text\n\\end{document}\n", "missing-italic-correction");
    a_slanted_shape_before_small_punctuation_is_not_reported("punctuated.tex", "\\documentclass{article}\n\\begin{document}\nThe \\emph{word}, and \\emph{another}.\n\\end{document}\n", "missing-italic-correction");
}

#[test]
fn upright_text_alone_is_not_reported() {
    let Some(analysis) = latex_file(
        "upright-only.tex",
        "\\documentclass{article}\n\\begin{document}\nPlain \\textbf{bold} and \\textsf{sans} text\n\\end{document}\n",
    ) else {
        return;
    };
    assert!(findings(&analysis, "missing-italic-correction").is_empty());
    assert!(findings(&analysis, "zero-italic-correction").is_empty());
}

fn display(name: &str, body: &str) -> Option<OnDisk> {
    let source =
        format!("\\documentclass{{article}}\n\\usepackage{{amsmath}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
    on_disk(name, &source, true)
}

#[test]
fn a_referenced_equation_is_not_reported() {
    let Some(doc) =
        display("eq-used", "\\begin{equation}\n  a = b\n  \\label{eq:used}\n\\end{equation}\nSee \\eqref{eq:used}.\n")
    else {
        return;
    };
    assert!(findings(&doc.analysis, "unreferenced-numbered-display").is_empty());
}

#[test]
fn an_unreferenced_equation_is_reported_once() {
    let Some(doc) = display("eq-unused", "\\begin{equation}\n  a = b\n  \\label{eq:unused}\n\\end{equation}\n") else {
        return;
    };
    let found = findings(&doc.analysis, "unreferenced-numbered-display");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("eq:unused"), "{found:?}");
    let labels = findings(&doc.analysis, "unused-label");
    assert!(labels.is_empty(), "{labels:?}");
}

#[test]
fn a_number_stepped_in_a_body_is_not_the_environments() {
    let columns = "\\begin{multicols}{2}\n\\section{A} x\\footnote{y}\n\\end{multicols}\n";
    let source = format!(
        "\\documentclass{{article}}\n\\usepackage{{multicol}}\n\\begin{{document}}\n{columns}\\end{{document}}\n"
    );
    let Some(doc) = on_disk("number-in-body", &source, true) else { return };
    assert_eq!(findings(&doc.analysis, "unreferenced-numbered-display"), Vec::<String>::new());
    let rows = "\\begin{align}\n  x &= 1 \\\\\n  y &= 2\n\\end{align}\n\\begin{eqnarray}\n  a &=& b\n\\end{eqnarray}\n";
    let Some(doc) = display("number-rows", rows) else { return };
    let found = findings(&doc.analysis, "unreferenced-numbered-display");
    assert!(found.len() == 2 && found[0].contains("align") && found[1].contains("eqnarray"), "{found:?}");
}

#[test]
fn an_unlabelled_numbered_equation_is_reported() {
    let Some(doc) = display("eq-bare", "\\begin{equation}\n  a = b\n\\end{equation}\n") else {
        return;
    };
    let found = findings(&doc.analysis, "unreferenced-numbered-display");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("carries no label"), "{found:?}");
}

#[test]
fn an_align_with_one_row_referenced_is_not_reported() {
    let Some(doc) = display(
        "align-row",
        "\\begin{align}\n  x &= 1 \\label{eq:r1} \\\\\n  y &= 2 \\\\\n  z &= 3\n\\end{align}\nRow \\eqref{eq:r1}.\n",
    ) else {
        return;
    };
    assert!(findings(&doc.analysis, "unreferenced-numbered-display").is_empty());
}

#[test]
fn a_starred_equation_is_not_reported() {
    let Some(doc) = display("eq-star", "\\begin{equation*}\n  a = b\n\\end{equation*}\n") else {
        return;
    };
    assert!(findings(&doc.analysis, "unreferenced-numbered-display").is_empty());
}

#[test]
fn a_figure_with_an_unreferenced_caption_is_not_reported() {
    let Some(doc) = display("float", "\\begin{figure}\n  \\caption{A figure}\n  \\label{fig:one}\n\\end{figure}\n")
    else {
        return;
    };
    assert!(findings(&doc.analysis, "unreferenced-numbered-display").is_empty());
}

const PROGRAM_TEXT: &str = "printf( \"[\" ) - a ... 640x480 , b";

const TYPOGRAPHY: [&str; 6] = [
    "wrong-quote-character",
    "wrong-dash",
    "ellipsis-dots",
    "dimension-times",
    "parenthesis-spacing",
    "space-before-punctuation",
];

#[test]
fn typography_is_not_reported_inside_a_verbatim_body() {
    let source = format!(
        "\\documentclass{{article}}\n\\begin{{document}}\n\\begin{{verbatim}}\n{PROGRAM_TEXT}\n\\end{{verbatim}}\n\\end{{document}}\n"
    );
    let Some(doc) = on_disk("verbatim-body", &source, true) else {
        return;
    };
    for code in TYPOGRAPHY {
        let found = findings(&doc.analysis, code);
        assert!(found.is_empty(), "{code}: {found:?}");
    }
    assert!(findings(&doc.analysis, "unbalanced-brackets").is_empty());
}

#[test]
fn typography_is_not_reported_after_an_inline_verbatim_reader() {
    let source =
        format!("\\documentclass{{article}}\n\\begin{{document}}\nA line: \\verb|{PROGRAM_TEXT}|\n\\end{{document}}\n");
    let Some(doc) = on_disk("verbatim-inline", &source, true) else {
        return;
    };
    for code in TYPOGRAPHY {
        let found = findings(&doc.analysis, code);
        assert!(found.is_empty(), "{code}: {found:?}");
    }
}

#[test]
fn the_same_characters_outside_a_verbatim_body_are_reported() {
    let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{PROGRAM_TEXT}\n\\end{{document}}\n");
    let Some(doc) = on_disk("verbatim-none", &source, true) else {
        return;
    };
    for code in TYPOGRAPHY {
        assert!(!findings(&doc.analysis, code).is_empty(), "{code} did not fire");
    }
    assert_eq!(findings(&doc.analysis, "unbalanced-brackets").len(), 1);
}

#[test]
fn a_bracket_after_a_macro_argument_is_counted() {
    let source = "\\documentclass{article}\n\\usepackage{cleveref}\n\\usepackage{xspace}\n\\begin{document}\n\
                  \\section{S}\\label{x}\n\
                  Text (see \\Cref{x}) and (cf.~\\Cref{x}), then (\\cite{z}) and (\\emph{y}), (\\textbf{w}\\/).\n\
                  \\begin{thebibliography}{9}\\bibitem{z} Z.\\end{thebibliography}\n\\end{document}\n";
    let Some(doc) = on_disk("bracket-lookahead", source, true) else { return };
    let found = findings(&doc.analysis, "unbalanced-brackets");
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_bracket_after_a_quiet_command_is_counted() {
    let head = "\\documentclass{article}\n\\newcommand{\\todo}[1]{\\textbf{#1}}\n\\newcommand{\\href}[2]{#2}\n\\begin{document}\n";
    let balanced = format!(
        "{head}A graph (in its first stage\\todo{{ref}}), it goes on.\n\
         Two bugs (\\href{{https://example.org/v1}}{{v1}}) were found.\n\\end{{document}}\n"
    );
    let quiet = |name: &str, source: &str| {
        let mut doc = on_disk(name, source, true)?;
        doc.analysis.settings.lints.quiet_arguments.commands = vec!["todo".into(), "href".into()];
        Some(doc)
    };
    let Some(doc) = quiet("bracket-quiet", &balanced) else { return };
    let found = findings(&doc.analysis, "unbalanced-brackets");
    assert!(found.is_empty(), "{found:?}");
    let open =
        format!("{head}A note\\todo{{see (1}} and a graph (in its first stage\\todo{{ref}}.\n\\end{{document}}\n");
    let Some(doc) = quiet("bracket-quiet-open", &open) else { return };
    let found = findings(&doc.analysis, "unbalanced-brackets");
    assert!(found.iter().any(|m| m.contains("1 `(` and 0 `)`")), "{found:?}");
}

#[test]
fn no_command_is_quiet_by_name() {
    for name in ["todo", "remark"] {
        let source = format!(
            "\\documentclass{{article}}\n\\newcommand{{\\{name}}}[1]{{#1}}\n\\begin{{document}}\n\\{name}{{Wait...}}\n\\end{{document}}\n"
        );
        let Some(doc) = on_disk(&format!("quiet-{name}"), &source, true) else { return };
        assert!(!findings(&doc.analysis, "ellipsis-dots").is_empty(), "{name}");
    }
}

#[test]
fn an_apostrophe_after_a_command_opens_no_quotation() {
    let source = "\\documentclass{article}\n\\newcommand{\\who}[1]{}\n\\begin{document}\n\
                  A version of~\\who{key}'s method and of \\who{key}'s other one.\n\\end{document}\n";
    let Some(doc) = on_disk("apostrophe-command", source, true) else { return };
    for code in ["quote-direction", "csquotes-available"] {
        let found = findings(&doc.analysis, code);
        assert!(found.is_empty(), "{code}: {found:?}");
    }
    let control = "\\documentclass{article}\n\\begin{document}\nHe said 'this' twice.\n\\end{document}\n";
    let Some(doc) = on_disk("apostrophe-control", control, true) else { return };
    assert!(!findings(&doc.analysis, "quote-direction").is_empty());
}

#[test]
fn a_back_reference_of_a_citation_is_no_label() {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage[backref=true]{biblatex}\n\
                  \\begin{filecontents}{lit.bib}\n\
                  @article{doe2000, author={Doe, Jane}, title={Sorting}, journal={Journal}, year={2000}}\n\
                  \\end{filecontents}\n\\addbibresource{lit.bib}\n\\begin{document}\n\
                  As described by \\citeauthor*{doe2000}~\\cite{doe2000}.\n\\printbibliography\n\\end{document}\n";
    let Some(doc) = on_disk("backref-label", source, true) else { return };
    let found = findings(&doc.analysis, "space-before-command");
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_reference_in_a_run_the_time_budget_stopped_may_be_defined_later() {
    let source = "\\documentclass{article}\n\\begin{document}\nSee \\ref{later}.\n\\end{document}\n";
    let Some(mut doc) = on_disk("stopped-reference", source, true) else { return };
    let found = findings(&doc.analysis, "undefined-reference");
    assert!(found.len() == 1 && !found[0].contains("later:"), "{found:?}");
    let at = satex::engine::tex::Span::new(doc.analysis.main_file, 3, 1);
    doc.analysis.limits.push(satex::analysis::machine::LimitHit { key: "seconds", value: 1, at, count: 1 });
    let found = findings(&doc.analysis, "undefined-reference");
    assert!(found.len() == 1 && found[0].contains("may be defined later"), "{found:?}");
}

#[test]
fn an_unused_label_may_be_used_in_a_file_not_read() {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-chktex-unread-label-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temporary directory");
    std::fs::write(dir.join("part.tex"), "See \\ref{s}.\n").expect("part");
    let source = "\\documentclass{article}\n\\begin{document}\n\\section{S}\\label{s}\n\\def\\z{\\z}\\csname z\\endcsname\n\\iffalse\n\\input{part}\n\\fi\n\\end{document}\n";
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).expect("doc");
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let doc = OnDisk { analysis: Machine::analyze(source, Some(&path), &cfg), dir };
    let rows: Vec<_> = satex::linter::lint(&doc.analysis).into_iter().filter(|r| r["code"] == "unused-label").collect();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(rows[0]["message"].as_str().is_some_and(|m| m.contains("may be referenced later")), "{rows:?}");
    assert!(rows[0].get("edits").is_none(), "{rows:?}");
}

#[test]
fn a_word_with_a_part_in_parentheses_is_not_reported() {
    let source = "\\documentclass{article}\n\\begin{document}\nCells hold file(s) and print(x) too, but text(like this) is not.\n\\end{document}\n";
    let Some(doc) = on_disk("paren-word", source, true) else { return };
    let found = findings(&doc.analysis, "parenthesis-spacing");
    assert_eq!(found.len(), 1, "{found:?}");
}

#[test]
fn a_sentence_before_an_item_label_ends() {
    let source = "\\documentclass{article}\n\\begin{document}\n\\begin{description}\n\\item[error] It is set by default.\n\\item[eval] The eval option.\n\\end{description}\nSee e.g. the end.\n\\end{document}\n";
    let Some(doc) = on_disk("sentence-item", source, true) else { return };
    let found = findings(&doc.analysis, "sentence-spacing");
    assert!(found.len() == 1 && found[0].contains("e.g."), "{found:?}");
}

#[test]
fn a_space_before_a_doubled_colon_is_not_reported() {
    let source = "\\documentclass{article}\n\\begin{document}\nThe input is pointers :: List, x := 1, and the output : none.\n\\end{document}\n";
    let Some(doc) = on_disk("double-colon", source, true) else { return };
    let found = findings(&doc.analysis, "space-before-punctuation");
    assert_eq!(found.len(), 1, "{found:?}");
}

#[test]
fn a_bracket_after_an_inline_reader_is_counted() {
    let source = "\\documentclass{article}\n\\newcommand\\esc[1]{{\\catcode`\\\\=0 #1}}\n\\begin{document}\n\
                  A (\\verb|x|) b and (see \\esc{y}) c.\n\\end{document}\n";
    let Some(doc) = on_disk("bracket-inline-reader", source, true) else { return };
    let found = findings(&doc.analysis, "unbalanced-brackets");
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn an_open_bracket_is_still_reported_after_lookahead_macros() {
    let source = "\\documentclass{article}\n\\usepackage{cleveref}\n\\begin{document}\n\
                  \\section{S}\\label{x}\nText (open \\Cref{x}.\n\\end{document}\n";
    let Some(doc) = on_disk("bracket-open", source, true) else { return };
    assert_eq!(findings(&doc.analysis, "unbalanced-brackets").len(), 1);
}

fn with_files(name: &str, source: &str, files: &[(&str, &str)]) -> Option<OnDisk> {
    if satex::project::paths::which("kpsewhich").is_err() {
        return None;
    }
    let dir = crate::support::tmp_root().join(format!("satex-chktex-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).ok()?;
    for (file, text) in files {
        std::fs::create_dir_all(dir.join(file).parent()?).ok()?;
        std::fs::write(dir.join(file), text).ok()?;
    }
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).ok()?;
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(source, Some(&path), &cfg);
    Some(OnDisk { dir, analysis })
}

#[test]
fn an_internal_name_of_a_package_file_is_not_an_unused_definition() {
    let source = "\\documentclass{article}\n\\usepackage{mine}\n\\begin{document}\nx\n\\end{document}\n";
    let sty = "\\ProvidesPackage{mine}\n\\def\\mine@internal{y}\n";
    let Some(doc) = with_files("sty-private", source, &[("mine.sty", sty)]) else { return };
    assert!(findings(&doc.analysis, "unused-definition").is_empty());
}

#[test]
fn a_name_built_with_csname_is_not_an_unused_definition() {
    let source = "\\documentclass{article}\n\\makeatletter\n\\newcommand\\mycite[1]{\\expandafter\\xdef\\csname mcited#1\\endcsname{x}}\n\\makeatother\n\\begin{document}\nText \\mycite{jupyter2016}.\n\\def\\literal{y}\n\\end{document}\n";
    let Some(doc) = with_files("csname-built", source, &[]) else { return };
    let found = findings(&doc.analysis, "unused-definition");
    assert!(found.iter().all(|f| !f.contains("mcited")), "{found:?}");
    assert!(found.iter().any(|f| f.contains("literal")), "a written name is still reported: {found:?}");
}

#[test]
fn each_definition_an_undecided_test_makes_is_used_by_the_call() {
    let source = "\\documentclass{article}\n\\ifnum\\pdfuniformdeviate 2=0 \\newcommand\\status{draft}\\else\n\
                  \\newcommand\\status{final}\\fi\n\\newcommand\\unused{u}\n\\typeout{Status \\status}\n\
                  \\begin{document}\nx\n\\end{document}\n";
    let Some(doc) = with_files("joined-definition", source, &[]) else { return };
    let found = findings(&doc.analysis, "unused-definition");
    assert!(found.len() == 1 && found[0].contains("unused"), "{found:?}");
}

#[test]
fn a_name_in_a_redefined_kernel_macro_is_not_an_unused_definition() {
    let source = "\\documentclass{article}\n\\newcommand\\never{n}\n\\newcommand\\unused{u}\n\
                  \\renewcommand\\today{d\\ifnum 1=2 \\never\\fi}\n\\begin{document}\n\\today\n\\end{document}\n";
    let Some(doc) = with_files("kernel-redefined", source, &[]) else { return };
    let found = findings(&doc.analysis, "unused-definition");
    assert!(found.len() == 1 && found[0].contains("unused"), "{found:?}");
}

#[test]
fn an_unused_package_among_others_is_still_found() {
    let files = [
        ("idle.sty", "\\ProvidesPackage{idle}\n\\RequirePackage{below}\n\\newcommand\\idlemacro{i}\n"),
        ("below.sty", "\\ProvidesPackage{below}\n\\newcommand\\belowmacro{b}\n"),
        ("busy.sty", "\\ProvidesPackage{busy}\n\\newcommand\\busymacro{b}\n"),
    ];
    let source = "\\documentclass{article}\n\\usepackage{busy}\n\\usepackage{idle}\n\
                  \\begin{document}\n\\busymacro\n\\end{document}\n";
    let Some(doc) = with_files("unused-among", source, &files) else { return };
    let found = findings(&doc.analysis, "unused-package");
    let of = |package: &str| found.iter().filter(|f| f.contains(package)).count();
    assert_eq!((of("idle"), of("below"), of("busy")), (1, 1, 0), "{found:?}");
}

#[test]
fn a_package_that_sets_a_register_the_typesetting_reads_is_used() {
    let files = [
        ("wide.sty", "\\ProvidesPackage{wide}\n\\setlength\\textwidth{400pt}\n"),
        ("idle.sty", "\\ProvidesPackage{idle}\n\\newdimen\\idledim\n\\idledim=3pt\n"),
    ];
    let lint = |name, loads: &str| {
        let source = format!("\\documentclass{{article}}\n{loads}\\begin{{document}}\nHi\n\\end{{document}}\n");
        with_files(name, &source, &files).map(|doc| findings(&doc.analysis, "unused-package"))
    };
    let Some(found) = lint("unused-register", "\\usepackage{wide}\n\\usepackage{idle}\n") else { return };
    let of = |package: &str| found.iter().filter(|f| f.contains(package)).count();
    assert_eq!((of("wide"), of("idle")), (0, 1), "{found:?}");
    let geometry = lint("unused-geometry", "\\usepackage[margin=3cm]{geometry}\n");
    assert!(geometry.is_some_and(|found| found.is_empty()));
}

#[test]
fn a_package_used_through_a_file_it_inputs_is_used() {
    let files = [
        ("outer.sty", "\\ProvidesPackage{outer}\n\\input{outer-code.tex}\n\\newcommand\\outeridle{i}\n"),
        ("outer-code.tex", "\\input{outer-more.tex}\n"),
        ("outer-more.tex", "\\newcommand\\outermacro{o}\n"),
    ];
    let source = "\\documentclass{article}\n\\usepackage{outer}\n\\begin{document}\n\\outermacro\n\\end{document}\n";
    let Some(doc) = with_files("unused-nested", source, &files) else { return };
    let found = findings(&doc.analysis, "unused-package");
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn hyphens_in_an_identifier_are_not_a_wrong_dash() {
    let source = "\\documentclass{article}\n\\begin{document}\nISBN 978-1-4503-XXXX-X/2018/06, on 2018-06-01, pages 10-20.\n\\end{document}\n";
    let Some(doc) = with_files("isbn", source, &[]) else { return };
    let found = findings(&doc.analysis, "wrong-dash");
    assert_eq!(found.len(), 1, "only the page range: {found:?}");
}

#[test]
fn a_graphic_epstopdf_converts_is_not_missing() {
    let source = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\
                  \\includegraphics{logo-eps-converted-to.pdf}\n\\includegraphics{nope.pdf}\n\\end{document}\n";
    let Some(doc) = with_files("eps", source, &[("logo.eps", "%!PS-Adobe-3.0 EPSF-3.0\n")]) else { return };
    let found = findings(&doc.analysis, "missing-graphic");
    assert!(found.iter().all(|f| !f.contains("logo")), "{found:?}");
}

#[test]
fn a_graphic_in_a_project_folder_suggests_its_graphicspath() {
    let source = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\includegraphics{pic}\n\\end{document}\n";
    let doc = with_files("graphicspath", source, &[("img/pic.png", "png")]).expect("kpsewhich and the fixture");
    let lint = satex::linter::lint(&doc.analysis);
    let of = |code: &str| {
        lint.iter()
            .filter(|r| r["code"] == code && serde_json::to_string(r).unwrap_or_default().contains("pic"))
            .cloned()
            .collect::<Vec<_>>()
    };
    let missing = of("missing-graphic");
    assert_eq!(missing.len(), 1, "{lint:?}");
    assert!(serde_json::to_string(&missing[0]).unwrap_or_default().contains("\\\\graphicspath{{img/}}"), "{missing:?}");
    assert!(of("unresolved-file").is_empty(), "graphics' own error is not a missing package: {lint:?}");
}

#[test]
fn a_frozen_path_gets_no_findings() {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-chktex-frozen-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("frozen")).unwrap();
    std::fs::write(dir.join("frozen/a.tex"), "\\def\\frozenunused{y}\n").unwrap();
    let source =
        "\\documentclass{article}\n\\begin{document}\n\\input{frozen/a}\n\\def\\freeunused{y}\nx\n\\end{document}\n";
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).unwrap();
    let names = |cfg: &Config| {
        let analysis = Machine::analyze(source, Some(&path), cfg);
        findings(&analysis, "unused-definition").join("\n")
    };
    let open = names(&crate::support::discover(&dir));
    assert!(open.contains("frozenunused") && open.contains("freeunused"), "{open}");
    std::fs::write(dir.join("satex.yaml"), "project: {frozen: [\"frozen/**\"]}\n").unwrap();
    let shut = names(&crate::support::discover(&dir));
    assert!(shut.contains("freeunused") && !shut.contains("frozenunused"), "{shut}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_error_in_a_frozen_path_is_still_reported() {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-chktex-frozen-error-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("frozen")).unwrap();
    std::fs::write(dir.join("frozen/page.tex"), "\\def\\frozenunused{y}\n\\includegraphics{\\img}\n").unwrap();
    std::fs::write(dir.join("satex.yaml"), "project: {frozen: [\"frozen/**\"]}\n").unwrap();
    let source = "\\documentclass{article}\n\\usepackage{graphicx}\n\\def\\img{lorem}\n\\begin{document}\n\
                  \\input{frozen/page}\n\\end{document}\n";
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).unwrap();
    let analysis = Machine::analyze(source, Some(&path), &crate::support::discover(&dir));
    let missing = findings(&analysis, "missing-graphic").join("\n");
    assert!(missing.contains("lorem"), "{missing}");
    assert!(findings(&analysis, "unused-definition").iter().all(|f| !f.contains("frozenunused")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_git_submodule_is_frozen() {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("target/scratch/it-submodule-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::create_dir_all(dir.join("vendor")).unwrap();
    std::fs::write(dir.join("vendor/.git"), "gitdir: ../.git/modules/vendor\n").unwrap();
    std::fs::write(dir.join("vendor/a.tex"), "\\def\\vendorunused{y}\n").unwrap();
    let source =
        "\\documentclass{article}\n\\begin{document}\n\\input{vendor/a}\n\\def\\ownunused{y}\nx\n\\end{document}\n";
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).unwrap();
    let names = |cfg: &Config| findings(&Machine::analyze(source, Some(&path), cfg), "unused-definition").join("\n");
    let mut cfg = crate::support::discover(&dir);
    let shut = names(&cfg);
    assert!(shut.contains("ownunused") && !shut.contains("vendorunused"), "{shut}");
    cfg.project.freeze_other_repositories = false;
    let open = names(&cfg);
    assert!(open.contains("vendorunused"), "{open}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_line_end_between_words_is_not_a_stray_space() {
    let source = "\\documentclass{article}\n\\def\\blk#1{\\par\\noindent#1: }\n\
                  \\def\\txt{one two\nthree four.\n\\blk{X}five}\n\\def\\bad{x\n}\n\
                  \\begin{document}\n\\txt\\ \\bad y\n\\end{document}\n";
    let Some(doc) = with_files("line-end-words", source, &[]) else { return };
    let found = findings(&doc.analysis, "stray-space");
    assert!(found.iter().all(|f| !f.contains("txt")), "{found:?}");
    assert!(found.iter().any(|f| f.contains("bad")), "{found:?}");
}

#[test]
fn a_space_of_zero_glue_is_not_a_stray_space() {
    let source = "\\documentclass{article}\n\\def\\pic{x\n}\n\\def\\bad{x\n}\n\\begin{document}\n\
                  \\hbox{\\nullfont\\spaceskip0pt\\pic}\\bad y\n\\end{document}\n";
    let Some(doc) = with_files("zero-glue-space", source, &[]) else { return };
    let found = findings(&doc.analysis, "stray-space");
    assert!(found.iter().all(|f| !f.contains("pic")), "{found:?}");
    assert!(found.iter().any(|f| f.contains("bad")), "{found:?}");
}

#[test]
fn a_package_error_the_document_causes_is_shown_at_the_cause() {
    let Some(analysis) = latex(
        r"\documentclass{article}
\ExplSyntaxOn
\int_set:Nn \l_tmpa_int { 1 + }
\ExplSyntaxOff
\begin{document}x\end{document}",
    ) else {
        return;
    };
    let rows: Vec<_> = satex::linter::lint(&analysis)
        .into_iter()
        .filter(|r| r["code"] == "caused-library-error" && r["origin"] == "document")
        .collect();
    // pdflatex: "! Missing number, treated as zero." at l.3, while expl3's integer expression reads `1 +`.
    let all = satex::linter::lint(&analysis);
    let missing = all.iter().find(|r| {
        r["code"] == "raised-error" && r["message"].as_str().is_some_and(|m| m.starts_with("Missing number"))
    });
    let missing = missing.unwrap_or_else(|| panic!("no missing-number row: {all:?}"));
    assert_eq!(missing["line"], 3, "{missing:?}");
    assert!(
        !rows.iter().any(|r| r["line"] == 3 && r["message"].as_str().is_some_and(|m| m.contains("missing number"))),
        "{rows:?}"
    );
    let mut keys: Vec<_> = rows.iter().map(|r| (r["line"].to_string(), r["name"].to_string())).collect();
    let all = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), all, "{rows:?}");
}

#[test]
fn an_error_only_an_approximation_raises_is_a_note() {
    let Some(analysis) = latex(
        r"\documentclass{article}
\usepackage{tikz}
\usetikzlibrary{fit}
\begin{document}
\begin{tikzpicture}
\node (n) {\rule{\pdfuniformdeviate 100 pt}{1cm}};
\node[draw, fit=(n)] {};
\end{tikzpicture}
\end{document}",
    ) else {
        return;
    };
    let rows: Vec<_> = satex::linter::lint(&analysis)
        .into_iter()
        .filter(|r| r["code"] == "caused-library-error" && r["category"] != "precision")
        .collect();
    assert!(rows.is_empty(), "{rows:?}");
}

#[test]
fn a_clean_document_causes_no_package_error() {
    let Some(analysis) = latex(
        r"\documentclass{article}
\ExplSyntaxOn
\str_set:Nn \l_tmpb_str { ab }
\tl_set:Nx \l_tmpa_tl { \str_upper_case:n { \l_tmpb_str } }
\ExplSyntaxOff
\begin{document}x\end{document}",
    ) else {
        return;
    };
    assert_eq!(findings(&analysis, "caused-library-error"), Vec::<String>::new());
}

fn placed(analysis: &Analysis, code: &str) -> Vec<String> {
    satex::linter::lint(analysis)
        .into_iter()
        .filter(|r| r["code"] == code)
        .map(|r| format!("{}:{} {}", r["line"], r["col"], r["message"].as_str().unwrap_or_default()))
        .collect()
}

const GREET: &str =
    "\\documentclass{article}\n\\newcommand{\\greet}[1]{\\label{hello:#1}Hello, #1!}\n\\begin{document}\n";

#[test]
fn a_label_from_a_macro_body_is_reported_at_the_call() {
    let Some(analysis) = latex(&format!("{GREET}\\greet{{world}}\n\\end{{document}}\n")) else { return };
    let found = placed(&analysis, "unused-label");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("4:1 ") && found[0].contains("via `\\greet`"), "{found:?}");
}

#[test]
fn a_label_a_macro_refers_to_is_used() {
    let body = "\\documentclass{article}\n\\begin{document}\n\\def\\body#1{\\section{S#1}\\label{sec:#1} See \\ref{sec:#1}.}\\body{1}\\body{2}\n\\end{document}\n";
    let Some(analysis) = latex(body) else { return };
    let found = placed(&analysis, "unused-label");
    assert!(found.is_empty(), "{found:?}");
    let some = "\\documentclass{article}\n\\begin{document}\n\\def\\body#1{\\section{S#1}\\label{sec:#1} Text.}\\body{1}\\body{2}\nSee \\ref{sec:1}.\n\\end{document}\n";
    let Some(analysis) = latex(some) else { return };
    let found = placed(&analysis, "unused-label");
    assert!(found.len() == 1 && found[0].contains("sec:2"), "{found:?}");
}

#[test]
fn a_label_in_a_margin_note_is_defined() {
    let body = "\\documentclass{article}\n\\begin{document}\nText\\marginpar{\\refstepcounter{figure}\\label{own}Note} and \\ref{own}.\n\\end{document}\n";
    let Some(analysis) = latex(body) else { return };
    let found = placed(&analysis, "undefined-reference");
    assert!(found.is_empty(), "{found:?}");
    let Some(analysis) = latex(&body.replace("\\label{own}", "")) else { return };
    assert_eq!(placed(&analysis, "undefined-reference").len(), 1, "the rule reports a label nobody sets");
}

#[test]
fn a_label_written_in_the_text_is_reported_where_it_stands() {
    let Some(analysis) = latex("\\documentclass{article}\n\\begin{document}\nx \\label{own}\n\\end{document}\n") else {
        return;
    };
    let found = placed(&analysis, "unused-label");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("3:3 ") && !found[0].contains("via"), "{found:?}");
}

#[test]
fn a_duplicate_label_from_two_calls_is_reported_at_the_second() {
    let Some(analysis) = latex(&format!("{GREET}\\greet{{x}}\n\\greet{{x}}\n\\end{{document}}\n")) else { return };
    let found = placed(&analysis, "duplicate-label");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("5:1 ") && !found[0].contains("via"), "{found:?}");
}

/// pdflatex warns about each label, so one finding names both.
#[test]
fn every_label_a_repeated_call_defines_again_is_named() {
    let source = "\\documentclass{article}\n\\newcommand\\two[1]{\\section{#1}\\label{a:#1}\\label{b:#1}}\n\
                  \\begin{document}\n\\two{x}\n\\two{x}\n\\end{document}\n";
    let Some(analysis) = latex(source) else { return };
    let found = placed(&analysis, "duplicate-label");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("5:1 ") && found[0].contains("`a:x`") && found[0].contains("`b:x`"), "{found:?}");
}

#[test]
fn a_reference_ahead_of_its_label_is_defined() {
    let source = "\\documentclass{article}\n\\usepackage{hyperref}\n\\begin{document}\nSee \\ref{fig:a}.\n\
                  \\begin{figure}\nX\\caption{C}\n\\label{fig:a}\n\\end{figure}\n\\end{document}\n";
    let Some(analysis) = latex(source) else { return };
    let found = placed(&analysis, "undefined-reference");
    assert!(found.is_empty(), "{found:?}");
}

/// nameref leaves `\r@⟨key⟩` `\relax` for an undefined reference, which declares no label.
#[test]
fn a_label_in_an_input_file_defines_the_key_a_later_reference_names() {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-chktex-ref-ahead"));
    std::fs::write(dir.join("part.tex"), "Text\\label{sec:a}\n").unwrap();
    let source = "\\documentclass{article}\n\\usepackage{hyperref}\n\\begin{document}\n\\input{part}\n\
                  \\ref{sec:a}\n\\end{document}\n";
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(source, Some(&path), &cfg);
    let _ = std::fs::remove_dir_all(&dir);
    let found = placed(&analysis, "undefined-reference");
    assert!(found.is_empty(), "{found:?}");
    let label =
        |o: &&satex::analysis::facts::Occurrence| o.kind == satex::engine::builtins::OccKind::Label && o.key == "sec:a";
    assert_eq!(analysis.facts.occurrences.iter().filter(label).count(), 1);
}

#[test]
fn an_error_in_an_argument_stands_at_its_command() {
    let source = "\\documentclass{article}\n\\newcommand\\wrap[1]{#1}\n\\begin{document}\n\\wrap{\n  Text\n  \\begin{nosuch}\n  y}\n\\end{document}\n";
    let Some(analysis) = latex(source) else { return };
    let found = placed(&analysis, "undefined-environment");
    assert!(found.len() == 1 && found[0].starts_with("6:3 "), "{found:?}");
}

#[test]
fn a_prefix_in_parentheses_is_one_word() {
    let source = "\\documentclass{article}\n\\begin{document}\nThe job is (re)executed.\n\\end{document}\n";
    let Some(doc) = on_disk("prefix-paren", source, true) else { return };
    assert!(findings(&doc.analysis, "parenthesis-spacing").is_empty());
}

#[test]
fn a_factorial_ends_a_formula() {
    let source = "\\documentclass{article}\n\\begin{document}\nThere are $n!$ ways, $n.$\n\\end{document}\n";
    let Some(doc) = on_disk("factorial", source, true) else { return };
    assert_eq!(findings(&doc.analysis, "math-punctuation").len(), 1);
}

#[test]
fn a_spaced_en_dash_is_a_dash() {
    let source = "\\documentclass{article}\n\\begin{document}\na\\,--\\,b but a--b.\n\\end{document}\n";
    let Some(doc) = on_disk("spaced-en-dash", source, true) else { return };
    assert_eq!(findings(&doc.analysis, "wrong-dash").len(), 1);
}

#[test]
fn a_package_command_for_a_mark_is_not_an_escape() {
    let source = "\\documentclass{article}\n\\usepackage{algorithm2e}\n\\begin{document}\n\\begin{algorithm}\n\\Return\\; foo\n\\end{algorithm}\n\\end{document}\n";
    let Some(doc) = on_disk("algo-endline", source, true) else { return };
    assert!(findings(&doc.analysis, "unintended-escape").is_empty());
}

/// pdflatex, run twice, reports `nb:A` and `nb:B` multiply defined and nothing else.
#[test]
fn a_label_in_a_box_is_placed_at_its_environment_and_counted_once() {
    let Some(analysis) = latex(
        r"\documentclass{article}
\usepackage{tikz}
\newcounter{nbid}
\newenvironment{nb}[1]{\refstepcounter{nbid}\label{nb:#1}\begin{tabular}{l}}{\end{tabular}}
\newsavebox{\mybox}
\begin{document}
\sbox{\mybox}{\parbox{3cm}{%
  \begin{nb}{A}x\end{nb}}}
\usebox{\mybox}
\resizebox{2cm}{!}{\begin{nb}{B}y\end{nb}}
\begin{tikzpicture}\node {\parbox{2cm}{\begin{nb}{C}z\end{nb}}};\end{tikzpicture}
\begin{figure}\begin{nb}{A}w\end{nb}\end{figure}
\sbox{\mybox}{\parbox{3cm}{%
  \begin{nb}{B}v\end{nb}}}\usebox{\mybox}
See \ref{nb:A}, \ref{nb:B}, \ref{nb:C}.
\end{document}",
    ) else {
        return;
    };
    let mut found = placed(&analysis, "duplicate-label");
    found.sort();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].starts_with("12:") && !found[0].starts_with("12:1 "), "{found:?}");
    assert!(found[0].contains("`nb:A` is already defined at <input>:8:"), "{found:?}");
    assert!(found[1].starts_with("14:") && !found[1].starts_with("14:1 "), "{found:?}");
    assert!(found[1].contains("`nb:B` is already defined at <input>:10:"), "{found:?}");
}

#[test]
fn a_reference_into_an_unread_part_is_a_precision_note() {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-chktex-unread-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temporary directory");
    std::fs::write(dir.join("part.tex"), "\\section{P}\\label{sec:p}\n").expect("write part");
    let source = "\\documentclass{report}\n\\begin{document}\n\\def\\z{\\z}\\csname z\\endcsname\n\\iffalse\n\\include{part}\n\\fi\nSee~\\ref{sec:p}.\n\\end{document}\n";
    let path = dir.join("main.tex");
    std::fs::write(&path, source).expect("write document");
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let undefined = |source: &str| -> Vec<_> {
        let analysis = Machine::analyze(source, Some(&path), &cfg);
        satex::linter::lint(&analysis).into_iter().filter(|r| r["code"] == "undefined-reference").collect()
    };
    let skipped = undefined(&source.replace("\\csname z\\endcsname", ""));
    assert!(skipped.len() == 1 && skipped[0]["category"] == "correctness", "TeX skips the part: {skipped:?}");
    let rows = undefined(source);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["category"], "precision", "{rows:?}");
    assert!(rows[0]["message"].as_str().unwrap_or_default().contains("never read"), "{rows:?}");
}

#[test]
fn parenthesis_spacing_skips_code() {
    let Some(analysis) = latex(
        r"\documentclass{article}
\begin{document}
Run x = c(1, 2, 3) then plot(x, y) and f() and \texttt{g( x )}.

A word(with a gap) and ( spaced ) text.
\end{document}",
    ) else {
        return;
    };
    let found = placed(&analysis, "parenthesis-spacing");
    assert!(found.iter().all(|f| f.starts_with("5:")), "{found:?}");
    assert_eq!(found.len(), 3, "{found:?}");
}

#[test]
fn a_symbol_named_by_document_text_is_not_the_documents_character() {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let root = crate::support::stable_dir("chktex-symbol");
    let (dir, lib) = (root.join("doc"), root.join("lib"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(
        lib.join("qsym.sty"),
        "\\ProvidesPackage{qsym}\n\\expandafter\\chardef\\csname Xqsym\\endcsname=34\n\\newcommand\\qsym[1]{\\csname #1qsym\\endcsname}\n",
    )
    .unwrap();
    let source = "\\documentclass{article}\n\\usepackage{qsym}\n\\begin{document}\nHe said \\qsym{X}hello\\qsym{X}.\n\\end{document}\n";
    let path = dir.join("main.tex");
    std::fs::write(&path, source).unwrap();
    let mut cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    cfg.search_paths = vec![lib];
    let analysis = Machine::analyze(source, Some(&path), &cfg);
    let _ = std::fs::remove_dir_all(&root);
    let found = findings(&analysis, "wrong-quote-character");
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_length_after_an_undefined_command_is_no_hand_set_quantity() {
    let source = "\\documentclass{article}\n\\begin{document}\n\\node[below=3.5mm] at(a) {b};\n\nIt moved 7\\,mm away.\n\\end{document}\n";
    let Some(doc) = on_disk("undefined-hand-set", source, true) else { return };
    let found = findings(&doc.analysis, "hand-set-quantity");
    assert_eq!(found.len(), 1, "only the sentence: {found:?}");
}

fn records(name: &str, source: &str, code: &str) -> Vec<satex::queries::query::Record> {
    let Some(doc) = on_disk(name, source, true) else { return Vec::new() };
    satex::linter::lint(&doc.analysis).into_iter().filter(|r| r["code"] == code).collect()
}

#[test]
fn doubled_punctuation_is_reported_and_the_extra_mark_deleted() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\newcommand\\etc{etc.}\nApples, pears etc.. And \\etc. Really?. One,, two;. Wait... e.g., so.";
    let found = records("doubled", &math_document(body), "doubled-punctuation");
    let messages: Vec<&str> = found.iter().filter_map(|r| r["message"].as_str()).collect();
    assert_eq!(messages.len(), 5, "{messages:?}");
    // After a control word the deletion leaves `{}`: TeX skips the space behind `\etc` (TeXbook chapter 8).
    let fixes: Vec<String> = found.iter().flat_map(replacements).collect();
    assert_eq!(fixes, ["", "{}", "", "", ""], "{found:?}");
}

#[test]
fn a_bare_reference_gets_a_name_the_document_uses() {
    if !crate::support::installed() {
        return;
    }
    let plain = "\\documentclass{article}\n\\usepackage{hyperref}\n\\begin{document}\n\\section{A}\\label{sec:a}\n\
                 \\begin{figure}\\caption{c}\\label{fig:f}\\end{figure}\n\
                 so, \\ref{sec:a}, Section~\\ref{sec:a}, \\S~\\ref{sec:a}, (\\ref{sec:a}).\n\\end{document}\n";
    let found = records("bare-hyperref", plain, "bare-reference");
    assert_eq!(found.iter().flat_map(replacements).collect::<Vec<_>>(), [r"\autoref{sec:a}"], "{found:?}");
    let cleveref = "\\documentclass{article}\n\\usepackage{hyperref}\n\\usepackage{cleveref}\n\\begin{document}\n\
                    \\section{A}\\label{sec:a}\nHere, \\ref{sec:a} starts. \\ref{sec:a} ends.\n\\end{document}\n";
    let found = records("bare-cleveref", cleveref, "bare-reference");
    assert_eq!(
        found.iter().flat_map(replacements).collect::<Vec<_>>(),
        [r"\cref{sec:a}", r"\Cref{sec:a}"],
        "{found:?}"
    );
    let own = "\\documentclass{article}\n\\usepackage{hyperref}\n\\newcommand\\secref[1]{Sect.~\\ref{#1}}\n\
               \\renewcommand\\secref[1]{Section~\\ref{#1}}\n\\begin{document}\n\\section{A}\\label{sec:a}\n\
               Here, \\ref{sec:a} starts, \\secref{sec:a}.\n\\end{document}\n";
    let found = records("bare-own", own, "bare-reference");
    assert_eq!(found.iter().flat_map(replacements).collect::<Vec<_>>(), [r"\secref{sec:a}"], "{found:?}");
}

#[test]
fn a_bare_reference_without_a_package_gets_no_invented_name() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{sec:intro}\n\
                  Also see \\ref{sec:intro}.\n\\end{document}\n";
    let found = records("bare-plain", source, "bare-reference");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found.iter().flat_map(replacements).next().is_none(), "{found:?}");
}

#[test]
fn a_bare_reference_in_a_table_cell_is_no_finding() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{hyperref}\n\\begin{document}\n\\section{A}\\label{sec:a}\n\
                  \\begin{tabular}{ll}\nSection & Topic\\\\\n\\ref{sec:a} & intro\\\\\n\\end{tabular}\n\
                  see \\ref{sec:a}.\n\\end{document}\n";
    let found = records("bare-cell", source, "bare-reference");
    let lines: Vec<u64> = found.iter().filter_map(|r| r["line"].as_u64()).collect();
    assert_eq!(lines, [9], "{found:?}");
}

/// `\solutionstrue` is a local `\let`, so pdflatex sets no solution.
#[test]
fn a_switch_set_in_a_group_and_tested_after_it_is_lost() {
    if !crate::support::installed() {
        return;
    }
    let rows = [
        ("\\begin{quote}\n\\draftrue\n\\end{quote}\n\\ifdraf A\\fi", 1),
        ("\\begin{quote}\n\\draftrue \\ifdraf A\\fi\n\\end{quote}\n\\ifdraf A\\fi", 0),
        ("\\begin{quote}\n\\global\\draftrue\n\\end{quote}\n\\ifdraf A\\fi", 0),
        ("\\begin{quote}\n\\draftrue\n\\end{quote}\n\\draftrue\\ifdraf A\\fi", 0),
        ("\\draftrue\n\\ifdraf A\\fi", 0),
    ];
    for (i, (body, expected)) in rows.into_iter().enumerate() {
        let source =
            format!("\\documentclass{{article}}\n\\newif\\ifdraf\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
        let found = records(&format!("lost-switch-{i}"), &source, "group-local-definition");
        assert_eq!(found.len(), expected, "{body}: {found:?}");
    }
}

/// A name the document hands to a loop is bound for the loop's body, in pgffor's group or in
/// one around the loop.
#[test]
fn a_name_bound_for_a_loop_body_is_local_by_design() {
    if !crate::support::installed() {
        return;
    }
    let preamble = "\\documentclass{article}\n\\usepackage{pgffor,multido,pgfplots,forloop,datatool,xparse}\n\
        \\newcounter{n}\n\\newcommand\\each[2]{\\def#1{a}#2}\n\\newcommand\\mine[1]{\\def#1{}}\n";
    let quiet = [
        "\\foreach \\x/\\y in {1/a,2/b} {\\y}",
        "\\foreach \\x in {1,2} {z}",
        "\\foreach \\x [count=\\i] in {a,b} {\\x}",
        "\\foreach \\x in {1}{\\foreach \\y in {2}{z}}",
        "\\begin{quote}\\foreach \\x in {1,2} {z}\\end{quote}",
        "\\fbox{\\foreach \\x in {1,2} {z}}",
        "\\multido{\\i=1+1}{3}{z}",
        "{\\makeatletter\\@for\\x:=a,b\\do{z}}",
        "{\\ExplSyntaxOn\\clist_map_variable:nNn{a,b}\\x{z}\\ExplSyntaxOff}",
        "{\\forloop{n}{0}{\\value{n}<2}{z}}",
        "{\\each\\x{z}}",
        "{\\pgfplotsforeachungrouped\\x in {1,2} {z}}",
        "\\DTLnewdb{d}\\DTLnewrow{d}\\DTLnewdbentry{d}{k}{v}{\\DTLforeach{d}{\\x=k}{z}}",
    ];
    let speaks = [
        "{\\def\\x{a}}\\x",
        "{\\def\\x{a}} z",
        "{\\newcommand\\x{a}}\\x",
        "{\\newcommand{\\x}{a}} z",
        "\\begin{quote}\\newcommand\\x{a} z\\end{quote}",
        "{\\mine\\x} z",
        "{\\mine\\x z}",
        "\\fbox{\\def\\x{a} z}",
        "\\fbox{{\\newcommand\\x{a}} z}",
        "{\\NewDocumentCommand\\x{}{a}} z",
        "\\foreach \\y in {1}{{\\def\\x{a}} \\y}",
    ];
    let rows = quiet.iter().map(|b| (b, 0)).chain(speaks.iter().map(|b| (b, 1)));
    for (i, (body, expected)) in rows.enumerate() {
        let source = format!("{preamble}\\begin{{document}}\n{body}\n\\end{{document}}\n");
        let found = records(&format!("loop-variable-{i}"), &source, "group-local-definition");
        assert_eq!(found.len(), expected, "{body}: {found:?}");
    }
}

/// hyperref's `\begingroup\edef\x{…\endgroup…}\x` reads a local definition before the group closes.
#[test]
fn a_group_local_definition_read_before_its_group_closes_is_no_finding() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n{\\def\\lost{a}}\n\
                  \\begingroup\\edef\\x{\\noexpand\\endgroup\\noexpand\\def\\noexpand\\kept{b}}\\x\n\
                  \\kept\n\\end{document}\n";
    let found = records("group-local", source, "group-local-definition");
    let names: Vec<&str> = found.iter().filter_map(|r| r["name"].as_str()).collect();
    assert_eq!(names, ["\\lost"], "{found:?}");
}

/// expl3's `\peek_analysis_map_inline:n` `\let`s the token it looks at, in a group of its own.
#[test]
fn a_token_a_command_peeks_at_in_its_own_group_is_no_definition_of_the_document() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\ExplSyntaxOn\n\\cs_new:Npn \\mypeek\n  { \\peek_analysis_map_inline:n \
                  { \\peek_analysis_map_break:n { \\exp_after:wN \\use_none:n ##1 } } }\n\\ExplSyntaxOff\n\
                  \\begin{document}\nx\\mypeek\\newpage\ny {\\def\\lost{a}} z\n\\end{document}\n";
    let found = records("peeked", source, "group-local-definition");
    let names: Vec<&str> = found.iter().filter_map(|r| r["name"].as_str()).collect();
    assert_eq!(names, ["\\lost"], "{found:?}");
}

#[test]
fn a_reference_named_for_another_kind_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{hyperref}\n\\begin{document}\n\\section{A}\\label{sec:a}\n\
                  \\subsection{B}\\label{sec:b}\n\\begin{table}\\caption{t}\\label{tab:t}\\end{table}\n\
                  Subsection~\\ref{sec:a}, Chapter~\\ref{sec:a}, Figure~\\ref{tab:t}, Section~\\ref{sec:b}, Sec.~\\ref{sec:a}.\n\
                  \\end{document}\n";
    let found = records("mismatch", source, "reference-name-mismatch");
    assert_eq!(found.iter().flat_map(replacements).collect::<Vec<_>>(), ["Section", "Section", "Table"], "{found:?}");
}

#[test]
fn a_sentence_that_starts_in_lowercase_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let body = "We stop here. then we go. Words like iPhone. iPhone works. Ask approx. the same. \
                It runs! next one. Wait... and so etc. and so. Funny? $x_{42}$ grows. It said ``! object not found''.";
    let found = records("capital", &math_document(body), "sentence-capital");
    assert_eq!(found.iter().flat_map(replacements).collect::<Vec<_>>(), ["T", "N"], "{found:?}");
    let Some(doc) = on_disk("capital-spacing", &math_document(body), true) else { return };
    let spacing = findings(&doc.analysis, "sentence-spacing");
    assert!(
        spacing.iter().any(|m| m.contains("approx.")) && !spacing.iter().any(|m| m.contains("here.")),
        "{spacing:?}"
    );
}

#[test]
fn a_capitalized_word_no_text_writes_alone_is_an_abbreviation() {
    if !crate::support::installed() {
        return;
    }
    let lint = |name: &str, body: &str| {
        let found = records(name, &math_document(body), "sentence-capital");
        found.iter().flat_map(replacements).collect::<Vec<_>>()
    };
    assert!(lint("capital-abbr", "See Univ. of Ulm, Dept. of CS.").is_empty());
    assert!(lint("capital-once", "We saw Berlin. then we left. Berlin. ends.").is_empty());
    assert_eq!(lint("capital-word", "Berlin is big. We saw Berlin. then we left."), ["T"]);
    assert_eq!(lint("capital-lower", "We stop here. then we go."), ["T"]);
    assert!(lint("capital-group", "See \\textbf{Univ.} of Ulm.").is_empty());
}

#[test]
fn a_cref_that_starts_a_sentence_wants_cref_capitalized() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{hyperref}\n\\usepackage{cleveref}\n\\begin{document}\n\
                  \\section{A}\\label{sec:a}\nWe are done here. \\cref{sec:a} shows it.\n\\end{document}\n";
    let found = records("capital-cref", source, "sentence-capital");
    assert_eq!(found.iter().flat_map(replacements).collect::<Vec<_>>(), ["C"], "{found:?}");
}

#[test]
fn a_skip_primitive_is_rewritten_to_the_latex_command() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\nA\n\n\\vskip\\baselineskip\nB\\hskip 1em plus 2pt\\relax C\n\\end{document}\n";
    let Some(doc) = on_disk("skip-fix", source, true) else { return };
    let found: Vec<_> =
        satex::linter::lint(&doc.analysis).into_iter().filter(|r| r["code"] == "primitive-tex-command").collect();
    let fixes: Vec<String> = found.iter().flat_map(replacements).collect();
    assert_eq!(fixes, [r"\vspace{\baselineskip}", r"\hspace{1em plus 2pt}"], "{found:?}");
}

#[test]
fn a_misspelled_magic_comment_is_found_and_fixed() {
    let body = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
    for (name, line, wrong, right) in [
        ("magic-head", "% !rex program = tex", "!rex", "!TeX"),
        ("magic-key", "% !TeX progam = lualatex", "progam", "program"),
    ] {
        let doc = on_disk(name, &format!("{line}\n{body}"), false).expect("temporary directory");
        let found = findings(&doc.analysis, "misspelled-magic-comment");
        assert!(found.len() == 1 && found[0].contains(wrong) && found[0].contains(right), "{line}: {found:?}");
    }
    let doc =
        on_disk("magic-right", &format!("% !TeX program = lualatex\n{body}"), false).expect("temporary directory");
    assert!(findings(&doc.analysis, "misspelled-magic-comment").is_empty());
}

#[test]
fn a_percent_meant_as_a_comment_is_quiet() {
    let body = "% a comment\nText % a note\nWidth\\hspace{5pt}% glue\n\\penalty 100% a value\n\
                $x = 5% formula\n$ and 7%\nrose by 12% here\n";
    let doc = on_disk(
        "percent",
        &format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n"),
        true,
    );
    let Some(doc) = doc else { return };
    let found = findings(&doc.analysis, "unescaped-percent");
    assert!(found.len() == 1 && found[0].contains("here"), "{found:?}");
}

#[test]
fn a_label_used_only_inside_an_argument_is_not_unused() {
    for (name, wrap) in [
        ("ref-footnote", "\\footnote{see \\ref{sec:a}}"),
        ("ref-emph", "\\emph{see \\ref{sec:a}}"),
        ("ref-caption", "\\begin{figure}\\caption{see \\ref{sec:a}}\\end{figure}"),
    ] {
        let doc = format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n\\section{{A}}\\label{{sec:a}}\nText {wrap}.\n\\end{{document}}\n"
        );
        let doc = on_disk(name, &doc, false).expect("temporary directory");
        let found = findings(&doc.analysis, "unused-label");
        assert!(found.is_empty(), "{wrap}: {found:?}");
    }
}

#[test]
fn an_illegal_parameter_number_is_reported_at_the_definition() {
    for (name, body) in [("lone-hash.tex", "The year # is."), ("hash-too-high.tex", "#2 is.")] {
        let doc = format!(
            "\\documentclass{{article}}\n\\def\\ck#1{{{body}\\par}}\n\\begin{{document}}\n\\ck{{1900}}\n\\end{{document}}\n"
        );
        let Some(analysis) = latex_file(name, &doc) else { return };
        let found = findings(&analysis, "raised-error");
        assert!(
            found.iter().any(|m| m.contains("Illegal parameter number in definition of \\ck")),
            "{body}: {found:?}"
        );
    }
    let ok = "\\documentclass{article}\n\\def\\ck#1{#1 and ## }\n\\begin{document}\nx\n\\end{document}\n";
    let Some(analysis) = latex_file("hash-ok.tex", ok) else { return };
    assert!(!findings(&analysis, "raised-error").iter().any(|m| m.contains("Illegal parameter")));
}

#[test]
fn a_contents_line_read_back_from_the_aux_is_no_entry() {
    let source = "\\documentclass{article}\n\\begin{document}\n\\tableofcontents\n\\section{A}\n\\subsection{B}\n\\end{document}\n";
    let Some(doc) = on_disk("aux-entries", source, true) else { return };
    let entries: Vec<&str> = doc
        .analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| o.kind == satex::engine::builtins::OccKind::Entry)
        .map(|o| o.key.as_str())
        .collect();
    assert!(entries.is_empty(), "{entries:?}");
}

#[test]
fn a_primitive_in_a_project_package_is_not_reported() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("primitive-in-package"));
    std::fs::write(dir.join("mine.sty"), "\\ProvidesPackage{mine}\n\\def\\mine{\\hskip 1pt}\n").unwrap();
    let main =
        "\\documentclass{article}\n\\usepackage{mine}\n\\begin{document}\nA\\mine B \\hskip 2pt C\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    let analysis =
        satex::analysis::machine::Machine::analyze(main, Some(&dir.join("main.tex")), &crate::support::config());
    let files: Vec<String> = satex::linter::lint(&analysis)
        .into_iter()
        .filter(|r| r["code"] == "primitive-tex-command" && r["origin"] == "document")
        .filter_map(|r| r["file"].as_str().map(str::to_string))
        .collect();
    assert!(!files.is_empty() && files.iter().all(|f| f.ends_with("main.tex")), "{files:?}");
}

#[test]
fn a_missing_graphic_hides_no_other_error_of_its_line() {
    let doc = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\includegraphics[widht=2cm]{nowhere}\n\\end{document}\n";
    let Some(analysis) = latex_file("widht.tex", doc) else { return };
    let found = findings(&analysis, "raised-error");
    assert!(found.iter().any(|m| m.contains("widht undefined")), "{found:?}");
}

/// Web2c skips a UTF-8 byte order mark at a file's start.
#[test]
fn a_byte_order_mark_is_no_text() {
    let doc = "\u{feff}\\documentclass{article}\n\\begin{document}\nHi\n\\end{document}\n";
    let Some(analysis) = latex_file("bom.tex", doc) else { return };
    assert_eq!(findings(&analysis, "raised-error"), Vec::<String>::new());
}

/// A character of category 15 is skipped after TeX's error (tex.web § 346).
#[test]
fn an_invalid_character_is_reported() {
    for line in ["A\u{0}B", "\\catcode127=15 C^^?D"] {
        let doc = format!("\\documentclass{{article}}\n\\begin{{document}}\n{line}\n\\end{{document}}\n");
        let Some(analysis) = latex_file("invalid.tex", &doc) else { return };
        let found = findings(&analysis, "raised-error");
        assert!(found.iter().any(|m| m.contains("invalid character")), "{line}: {found:?}");
    }
}

#[test]
fn an_empty_main_file_has_no_legal_end() {
    let Some(analysis) = latex_file("empty.tex", "") else { return };
    assert!(!findings(&analysis, "missing-end").is_empty());
}

#[test]
fn a_missing_end_stands_behind_the_last_code() {
    for (name, end) in [("notes.tex", "\n% note\n\n% more\n"), ("plain-end.tex", "\n")] {
        let doc = format!("\\documentclass{{article}}\n\\begin{{document}}\nText.{end}");
        let Some(analysis) = latex_file(name, &doc) else { return };
        let found = satex::linter::lint(&analysis);
        let lines: Vec<_> = found.iter().filter(|r| r["code"] == "missing-end").map(|r| r["line"].as_u64()).collect();
        assert_eq!(lines, [Some(3)], "{name}: {found:?}");
    }
}

#[test]
fn an_undefined_expl3_name_is_reported() {
    let doc = "\\documentclass{article}\n\\ExplSyntaxOn\n\\prop_bogus:Nn \\l_tmp_prop { k }\n\\ExplSyntaxOff\n\\begin{document}\nx\n\\end{document}\n";
    let Some(analysis) = latex_file("expl-undefined.tex", doc) else { return };
    let report = satex::linter::lint(&analysis);
    assert!(report.iter().any(|r| r["message"].as_str().is_some_and(|m| m.contains("prop_bogus:Nn"))), "{report:?}");
}

#[test]
fn source_lexing_rules_follow_what_the_run_read() {
    let mk = |pre: &str, body: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage{{amsmath}}\n{pre}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
        )
    };
    let at = "\\makeatletter\\def\\end@x{}\\def\\item@x{}\\def\\label@x#1{}\\makeatother";
    let expl = "\\ExplSyntaxOn\\cs_new:Npn\\end_x:{}\\cs_new:Npn\\item_x:{}\\cs_new:Npn\\label_x:n#1{}\\ExplSyntaxOff";
    let table = |c: &str| {
        format!("\\begin{{tabular}}{{rrl}}\\hline 1.5 & 2.25 & {c}\\\\ 3.125 & 4 & b\\\\\\hline\\end{{tabular}}")
    };
    let list = |c: &str| format!("\\begin{{itemize}}\\item[a] x {c} \\item[b] y\\end{{itemize}}");
    let display = |c: &str| format!("\\begin{{equation}} a+b {c} \\end{{equation}}");
    let escape = |c: &str| format!("A \\TeX\\. Right?\n\n{c}");
    type Case<'a> = (&'a [&'a str], String, Vec<(String, String)>);
    let cases: Vec<Case> = vec![
        (
            &["numbers-not-aligned", "inconsistent-precision"],
            mk("", &table("a")),
            vec![
                (String::new(), table("\\verb|&{|")),
                (at.into(), format!("\\makeatletter{}\\makeatother", table("\\end@x"))),
                (expl.into(), format!("\\ExplSyntaxOn{}\\ExplSyntaxOff", table("\\end_x:"))),
                (String::new(), table("\\nosuchcommand a")),
            ],
        ),
        (
            &["itemize-numbered", "itemize-described"],
            mk("", &list("")),
            vec![
                (String::new(), list("\\verb|\\item[c]{|")),
                (at.into(), format!("\\makeatletter{}\\makeatother", list("\\item@x[c]"))),
                (expl.into(), format!("\\ExplSyntaxOn{}\\ExplSyntaxOff", list("\\item_x:[c]"))),
            ],
        ),
        (
            &["unreferenced-numbered-display"],
            mk("", &display("")),
            vec![
                (at.into(), format!("\\makeatletter{}\\makeatother", display("\\label@x{k}"))),
                (expl.into(), format!("\\ExplSyntaxOn{}\\ExplSyntaxOff", display("\\label_x:n{k}"))),
            ],
        ),
        (
            &["unintended-escape"],
            mk("", &escape("")),
            vec![
                (String::new(), escape("\\verb|\\TeX\\.|")),
                (at.into(), escape("\\makeatletter\\end@x\\.\\makeatother")),
            ],
        ),
    ];
    for (n, (codes, base, decoys)) in cases.into_iter().enumerate() {
        let messages = |name: String, source: &str| -> Option<Vec<String>> {
            let doc = on_disk(&name, source, true)?;
            let mut found: Vec<String> = codes.iter().flat_map(|c| findings(&doc.analysis, c)).collect();
            found.sort();
            Some(found)
        };
        let Some(want) = messages(format!("lexed-{n}"), &base) else { return };
        assert!(!want.is_empty(), "{codes:?}: the base finds nothing\n{base}");
        for (k, (pre, body)) in decoys.iter().enumerate() {
            let source = mk(pre, body);
            let got = messages(format!("lexed-{n}-{k}"), &source).expect("the base ran");
            assert_eq!(got, want, "{codes:?}\n{source}");
        }
    }
}

#[test]
fn a_bracket_a_label_format_produces_is_not_counted() {
    let source = "\\documentclass{article}\n\\usepackage{enumitem}\n\\begin{document}\n\
                  \\begin{enumerate}[label=\\alph*)]\n\\item\\label{i:a} First\n\\item Second\n\\end{enumerate}\n\
                  See \\ref{i:a} (above).\n\\end{document}\n";
    let Some(doc) = on_disk("bracket-label-format", source, true) else { return };
    let found = findings(&doc.analysis, "unbalanced-brackets");
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_bracket_a_macro_sets_is_not_counted_at_its_definition() {
    let source = "\\documentclass{article}\n\\def\\lorem{\\textbackslash(}\n\\def\\ipsum{\\textbackslash)}\n\
                  \\begin{document}\n\\lorem{} dolor.\n\\end{document}\n";
    let Some(doc) = on_disk("bracket-macro-body", source, true) else { return };
    let found = findings(&doc.analysis, "unbalanced-brackets");
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_label_after_a_listings_environment_is_not_an_ignored_tail() {
    let source = "\\documentclass{article}\n\\usepackage{listings}\n\\lstnewenvironment{minted}[1][]{\\lstset{#1}}{}\n\
                  \\begin{document}\n\\section{Lorem}\n\\begin{minted}\nx <- 1\n\\end{minted}\\label{lst:ex}\n\
                  Lorem \\ref{lst:ex} dolor.\n\\end{document}\n";
    let Some(doc) = on_disk("verbatim-tail-label", source, true) else { return };
    let found = findings(&doc.analysis, "ignored-verbatim-tail");
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn a_range_is_not_doubled_punctuation() {
    if !crate::support::installed() {
        return;
    }
    let found = records("range", &math_document("Pick 1..n items and a..z too, etc.. Done."), "doubled-punctuation");
    assert_eq!(found.len(), 1, "{found:?}");
}

#[test]
fn a_math_accent_is_not_suggested_as_an_operator() {
    let source = "\\documentclass{article}\n\\usepackage{mathtools}\n\\begin{document}\nLorem $mid \\leq length(vec)$ dolor.\n\\end{document}\n";
    let Some(doc) = on_disk("accent-vec", source, true) else { return };
    assert!(
        findings(&doc.analysis, "math-operator-name").is_empty(),
        "{:?}",
        findings(&doc.analysis, "math-operator-name")
    );
}

#[test]
fn a_word_the_document_ties_to_its_references_names_their_kind() {
    let head = "\\documentclass{article}\n\\usepackage[ngerman]{babel}\n\\begin{document}\n\\section{A}\\label{a}\n\\begin{table}\\caption{T}\\label{t}\\end{table}\n";
    let run = |name: &str, body: &str| {
        let source = format!("{head}{body}\n\\end{{document}}\n");
        let doc = on_disk(name, &source, true)?;
        Some(findings(&doc.analysis, "bare-reference"))
    };
    let Some(tied) = run("tied-name", "Siehe Abschnitt~\\ref{a} und Abschnitt \\ref{a}.") else { return };
    assert!(tied.is_empty(), "{tied:?}");
    let untied = run("untied-name", "Siehe Abschnitt \\ref{a}.").unwrap();
    assert_eq!(untied.len(), 1, "{untied:?}");
    let both = run("both-kinds", "Siehe~\\ref{a} und siehe~\\ref{t}, siehe \\ref{a}.").unwrap();
    assert_eq!(both.len(), 3, "{both:?}");
    let english = run("english-tied", "See Section~\\ref{a}, Section \\ref{a}.").unwrap();
    assert!(english.is_empty(), "{english:?}");
}

fn typeset_of(name: &str, source: &str) -> Vec<String> {
    let doc = on_disk(name, source, true).expect("kernel");
    let mut rows = Vec::new();
    satex::queries::query::typeset_each(&doc.analysis, &mut |r| rows.push(r));
    let text = |r: &satex::queries::query::Record| r["detail"].as_str().unwrap_or("").replace('·', "");
    (rows.iter().filter(|r| r["kind"] == "paragraph"))
        .map(|r| text(r).split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

/// `\DeclareTextSymbol{\textquoteright}{OT1}{`\'}` puts it at slot 39, so an apostrophe is set as `’`.
#[test]
fn an_apostrophe_is_set_as_the_closing_quote_in_every_encoding() {
    for (name, preamble) in [("ot1", ""), ("t1", "\\usepackage[T1]{fontenc}\n")] {
        let source =
            format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\nIt's Peter's ok.\n\\end{{document}}\n");
        assert_eq!(typeset_of(&format!("apostrophe-{name}"), &source), ["It’s Peter’s ok."], "{name}");
    }
}

#[test]
fn sharp_s_and_umlauts_are_the_same_text_under_ot1_and_t1() {
    for (name, preamble) in [("ot1", ""), ("t1", "\\usepackage[T1]{fontenc}\n")] {
        for (i, typed) in ["Gr\\\"o\\ss e \\\"u", "Größe ü"].iter().enumerate() {
            let source =
                format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\n{typed}\n\\end{{document}}\n");
            assert_eq!(typeset_of(&format!("umlaut-{name}{i}"), &source), ["Größe ü"], "{name}: {typed}");
        }
    }
}

#[test]
fn a_bracket_closed_in_either_arm_is_balanced() {
    let of = |name: &str, line: &str| {
        let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{line}\n\\end{{document}}\n");
        findings(&on_disk(name, &source, true).expect("kernel").analysis, "unbalanced-brackets")
    };
    let either = "A text (here \\ifnum\\pdfuniformdeviate2=0 a)\\else b)\\fi{} and more.";
    assert_eq!(of("bracket-either", either), Vec::<String>::new());
    assert_eq!(of("bracket-open", "A text (here and more.").len(), 1);
}

#[test]
fn a_typed_numeric_argument_is_code_to_the_prose_rules() {
    let source = "\\documentclass{article}\n\\begin{document}\n\\begin{tabular}{|c|c|}\\hline a&b\\\\\\cline{1-1,2-2} c&d\\\\\\hline\\end{tabular}\n\\end{document}\n";
    let doc = on_disk("cline", source, true).expect("kernel");
    assert_eq!(findings(&doc.analysis, "wrong-dash"), Vec::<String>::new());
}

/// Red (owner cx, tests/known-red.txt): the text is set where the box is stored, and `\usebox` adds nothing.
#[test]
fn a_saved_box_is_typeset_where_it_is_used() {
    for (name, store) in
        [("sbox", "\\sbox{\\mybuf}{Buffered text}"), ("lrbox", "\\begin{lrbox}{\\mybuf}Buffered text\\end{lrbox}")]
    {
        let source = format!(
            "\\documentclass{{article}}\n\\newsavebox{{\\mybuf}}\n\\begin{{document}}\n{store}\nThen \\usebox{{\\mybuf}} end.\n\\end{{document}}\n"
        );
        assert_eq!(typeset_of(&format!("savebox-{name}"), &source), ["Then Buffered text end."], "{name}");
    }
}

/// Red (owner cx, tests/known-red.txt): the typeset text keeps source order, not the layer order pdflatex draws.
#[test]
fn a_pgf_layer_is_typeset_in_layer_order() {
    let source = "\\documentclass{article}\n\\usepackage{tikz}\n\\usetikzlibrary{backgrounds}\n\\pgfdeclarelayer{back}\n\\pgfsetlayers{back,main}\n\\begin{document}\n\\begin{tikzpicture}\n\\node at (0,1) {Main layer text};\n\\begin{pgfonlayer}{back}\\node {Back layer text};\\end{pgfonlayer}\n\\end{tikzpicture}\n\\end{document}\n";
    let text = typeset_of("pgf-layers", source).join(" ");
    let at = |s: &str| text.find(s).unwrap_or_else(|| panic!("{s:?} in {text:?}"));
    assert!(at("Back layer text") < at("Main layer text"), "{text:?}");
}

/// A row stands where its text begins, or the call that made that text, as a finding does.
#[test]
fn a_typeset_row_stands_where_it_begins() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\def\\foo{Foo text}\n\\begin{document}\n\\foo\\par\nA\\par\n\
                  \x20 \\noindent X\\par\n\\textbf{D}\\par\n\\label{a} Z\\par\n\\section{S}\n\\begin{itemize}\n\
                  \\item one\n\\end{itemize}\n\\newpage\nH\n\\end{document}\n";
    let Some(doc) = on_disk("typeset-places", source, true) else { return };
    let mut rows = Vec::new();
    satex::queries::query::typeset_each(&doc.analysis, &mut |r| rows.push(r));
    let at = |kind: &str| {
        let of = rows.iter().filter(|r| r["kind"] == kind);
        of.map(|r| (r["line"].as_u64().unwrap_or(0), r["col"].as_u64().unwrap_or(0))).collect::<Vec<_>>()
    };
    assert_eq!(at("paragraph"), [(4, 1), (5, 1), (6, 3), (7, 1), (8, 11), (9, 1), (11, 1), (14, 1)], "{rows:?}");
    assert_eq!(at("page").first(), Some(&(13, 1)), "{rows:?}");
}
