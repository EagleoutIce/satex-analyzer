//! Expected answers were read from `pdftex` and `pdflatex` (TeX Live 2026) runs.

use crate::support::{analyze_plain as analyze, last_body, names};
use crate::support::{body, installed};
use satex::analysis::facts::Code;
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, Load};

const BODIES: &[crate::support::BodyRow] = &[
    // tex.web §§ 461-475
    (
        "unbraced_skip_register_is_scanned_as_glue",
        r"\skip0=1pt plus 2pt \edef\v{\the\skip0}",
        &[("v", "1.0pt plus 2.0pt")],
    ),
    // tex.web § 326
    (
        "afterassignment_runs_after_the_assignment_completes",
        r"\count0=0 \def\mark{\xdef\seen{\the\count0}} \afterassignment\mark\count0=5",
        &[("seen", "5")],
    ),
    (
        "futurelet_binds_the_first_lookahead_token",
        r"\futurelet\test=XY \edef\z{\meaning\test}",
        &[("z", "the letter X")],
    ),
    // TeXbook ch. 7
    ("lowercase_shifts_characters_via_lccode", r"\lowercase{\def\lo{X}}", &[("lo", "x")]),
    ("uppercase_is_not_expandable_inside_edef", r"\edef\z{\uppercase{ab}}", &[("z", r"\uppercase {ab}")]),
    // TeXbook ch. 24: 32-bit registers wrap on overflow.
    (
        "count_register_arithmetic_wraps_at_32_bits",
        r"\count0=2147483647 \advance\count0 by 1 \edef\v{\the\count0}",
        &[("v", "-2147483648")],
    ),
    // tex.web § 1221
    (
        "let_of_an_active_character_copies_its_bound_meaning",
        r"\catcode`\~=13 \def~{TILDE} \let\altTilde~ \edef\altmeaning{\meaning\altTilde}",
        &[("altmeaning", "macro:->TILDE")],
    ),
    // tex.web § 298
    ("meaning_of_a_letter_says_the_letter", r"\let\a=X \edef\am{\meaning\a}", &[("am", "the letter X")]),
    // tex.web § 367
    (
        "expandafter_chain_expands_only_the_last_token",
        r"\def\a{A}\def\b{B}\expandafter\def\expandafter\c\expandafter{\a\b}",
        &[("c", "A\\b ")],
    ),
    // tex.web § 369
    ("noexpand_survives_edef", r"\def\foo{FOO}\edef\z{\noexpand\foo bar}", &[("z", r"\foo bar")]),
    ("let_skips_the_optional_equals_and_space", r"\let\! = X \edef\z{\ifx\!X yes\else no\fi}", &[("z", " yes")]),
    // tex.web § 509
    (
        "ifcase_with_a_negative_selector_runs_the_else_branch",
        r"\ifcase-1 \def\seen{A}\or\def\seen{B}\else\def\seen{C}\fi",
        &[("seen", "C")],
    ),
    // tex.web § 372
    (
        "csname_builds_its_name_from_expansion",
        r"\def\name{foo}\expandafter\def\csname\name\endcsname{BAR}",
        &[("foo", "BAR")],
    ),
    // `\countdef`, because `\newcount` is a plain.tex macro that initex lacks.
    (
        "global_register_assignment_survives_its_group",
        r"\countdef\mycount=5 \mycount=0 {\global\mycount=5 } \edef\v{\the\mycount}",
        &[("v", "5")],
    ),
    // tex.web § 465
    ("the_of_a_toks_register_is_verbatim", r"\toks0={a b c} \edef\v{\the\toks0}", &[("v", "a b c")]),
    // eTeX manual § 3.2
    (
        "unless_negates_the_following_conditional",
        r"\unless\ifnum1>2 \def\seen{A}\else\def\seen{B}\fi",
        &[("seen", "A")],
    ),
    // tex.web § 461
    (
        "a_muskip_is_scanned_and_printed_in_mu",
        r"\muskip0=1mu plus 2fill minus 3mu \edef\v{\the\muskip0}",
        &[("v", "1.0mu plus 2.0fill minus 3.0mu")],
    ),
    // tex.web § 407
    (
        "glue_keywords_are_matched_without_regard_to_case",
        r"\skip0=1pt PLUS 2pt \edef\v{\the\skip0}",
        &[("v", "1.0pt plus 2.0pt")],
    ),
    // tex.web §§ 1239, 1240
    (
        "glue_arithmetic_works_on_every_component",
        r"\skip0=1pt plus 2pt \advance\skip0 by 1pt \edef\v{\the\skip0}
          \skip1=1pt plus 2pt \multiply\skip1 by 3 \edef\w{\the\skip1}",
        &[("v", "2.0pt plus 2.0pt"), ("w", "3.0pt plus 6.0pt")],
    ),
    // tex.web § 1240: unlike `\advance`, these report overflow and leave the register.
    (
        "multiply_leaves_the_register_alone_when_it_overflows",
        r"\count0=2147483647 \multiply\count0 by 2 \edef\v{\the\count0}
          \count1=7 \divide\count1 by 0 \edef\w{\the\count1}",
        &[("v", "2147483647"), ("w", "7")],
    ),
    // tex.web § 445
    (
        "an_integer_constant_is_clamped_to_the_32_bit_maximum",
        r"\count0=2147483648 \edef\v{\the\count0}",
        &[("v", "2147483647")],
    ),
    // tex.web §§ 449, 453: an internal integer is only a factor, an internal dimension a unit.
    (
        "a_dimension_may_be_a_factor_times_an_internal_unit",
        r"\dimen0=1.5pt \dimen0=-.5\dimen0 \edef\v{\the\dimen0}
          \count1=3 \dimen1=\count1 pt \edef\w{\the\dimen1}",
        &[("v", "-0.75pt"), ("w", "3.0pt")],
    ),
    // tex.web § 448
    ("a_dimension_eats_the_space_that_ends_it", r"\edef\v{[\ifdim 1pt<2pt T\else F\fi]}", &[("v", "[T]")]),
    // tex.web § 262
    (
        "a_control_word_detokenizes_with_a_trailing_space",
        r"\def\a{X}\def\v{\a}\def\!{bang}\def\w{\!}",
        &[("v", "\\a "), ("w", "\\!")],
    ),
    // tex.web § 296
    (
        "meaning_names_the_prefixes_a_macro_was_defined_with",
        r"\long\def\a#1{#1}\edef\v{\meaning\a}
          \protected\long\def\b#1{x}\edef\w{\meaning\b}",
        &[("v", r"\long macro:#1->#1"), ("w", r"\protected\long macro:#1->x")],
    ),
    // tex.web § 298
    (
        "meaning_names_each_category_by_its_own_phrase",
        r"\let\a=, \edef\v{\meaning\a}
          \let\b={ \edef\w{\meaning\b}
          \let\c=# \edef\x{\meaning\c}",
        &[("v", "the character ,"), ("w", "begin-group character {"), ("x", "macro parameter character #")],
    ),
    // TeXbook ch. 20
    (
        "a_long_macro_accepts_par_in_an_argument",
        r"\long\def\keep#1{KEPT:[#1]}\edef\v{\keep{a\par b}}",
        &[("v", r"KEPT:[a\par b]")],
    ),
    // tex.web § 232
    (
        "the_case_tables_have_inited_defaults_and_can_be_set",
        r"\edef\v{[\the\lccode`\A][\the\uccode`\a][\the\sfcode`\A]}
          \lccode`\Q=`\z \lowercase{\def\w{Q}}",
        &[("v", "[97][65][999]"), ("w", "z")],
    ),
    // tex.web § 358
    (
        "an_undefined_name_behind_noexpand_means_relax",
        r"\def\m{x}\edef\u{\expandafter\meaning\noexpand\undefinedQ}\edef\v{\expandafter\meaning\noexpand\m}",
        &[("u", r"\relax"), ("v", r"\relax")],
    ),
];

#[test]
fn macro_bodies_agree_with_tex() {
    crate::support::body_rows(BODIES, analyze);
}

/// tex.web §§ 400, 479-480
#[test]
// tex.web § 477: a `{` an abandoned argument consumed does not count towards the body's balance.
fn par_is_forbidden_in_a_non_long_macro_argument() {
    let analysis = analyze(r"\def\eat#1{GOT:[#1]}\edef\result{\eat{a\par b}}");
    assert_eq!(body(&analysis, "result"), r"\par b");
}

/// TeXbook ch. 20
#[test]
fn aftergroup_tokens_run_in_the_order_they_were_saved() {
    let analysis = analyze(
        r"\def\reset{\gdef\seen{}}\def\one{\xdef\seen{\seen 1}}\def\two{\xdef\seen{\seen 2}}\reset{\aftergroup\one\aftergroup\two}",
    );
    assert_eq!(last_body(&analysis, "seen"), "12");
}

/// tex.web § 445: only uppercase `A`-`F` are hexadecimal digits.
#[test]
fn hexadecimal_constants_take_only_uppercase_digits() {
    let analysis = analyze(r#"\count0="7FFF \edef\v{\the\count0}"#);
    assert_eq!(body(&analysis, "v"), "32767");
    let analysis = analyze(r#"\count0="7fff \edef\v{\the\count0}"#);
    assert_eq!(body(&analysis, "v"), "7");
}

/// tex.web § 1269: `\afterassignment` is no assignment, so the second replaces the held token.
#[test]
fn a_second_afterassignment_replaces_the_token_held_by_the_first() {
    let analysis = analyze(
        r"\count0=0 \def\one{\xdef\seen{one:\the\count0}}\def\two{\xdef\seen{two:\the\count0}}
          \afterassignment\one \afterassignment\two \count0=5",
    );
    assert_eq!(last_body(&analysis, "seen"), "two:5");
}

/// tex.web § 396
#[test]
fn par_aborts_an_unbraced_argument_of_a_non_long_macro() {
    let analysis = analyze(r"\def\eat#1{GOT:[#1]}\edef\v{\eat\par}");
    assert_eq!(body(&analysis, "v"), "\\par ");
    let analysis = analyze(r"\def\two#1#2{[#1][#2]}\edef\v{\two{x}\par}");
    assert_eq!(body(&analysis, "v"), "\\par ");
}

fn agrees(cases: &[(&str, &str)]) {
    let mut wrong = Vec::new();
    for (source, engine) in cases {
        let got = body(&analyze(source), "v");
        if got != *engine {
            wrong.push(format!("{source}\n     satex {got:?}\n    pdftex {engine:?}"));
        }
    }
    assert!(wrong.is_empty(), "{} inputs disagree with pdftex:\n{}", wrong.len(), wrong.join("\n"));
}

/// tex.web §§ 440-445
#[test]
fn integer_scanning_agrees_with_the_engine() {
    agrees(&[
        (r"\count0=`\\ \edef\v{\the\count0}", "92"),
        (r"\count0=`\  \edef\v{\the\count0}", "32"),
        (r"\count0=+-+3 \edef\v{\the\count0}", "-3"),
        (r"\count0='777 \edef\v{\the\count0}", "511"),
        (r"\def\five{5}\count0=1\five7 \edef\v{\the\count0}", "157"),
        (r"\count0=`\A \advance\count0 by `\B \edef\v{[\the\count0]}", "[131]"),
        (r"\count0=1 \count0=\count0 \edef\v{[\the\count0]}", "[1]"),
        (r"\count255=5 \edef\v{[\the\count255]}", "[5]"),
        (r"\count0=1 \edef\v{[\the\count 0]}", "[1]"),
        (r"\chardef\cc=65 \edef\v{[\the\cc][\number\cc]}", "[65][65]"),
        (r"\edef\v{[\the\catcode`\A][\the\escapechar]}", "[11][92]"),
        (r"\edef\v{[\the\count7][\the\skip0][\the\muskip0]}", "[0][0.0pt][0.0mu]"),
    ]);
}

/// tex.web §§ 448-454, 461
#[test]
fn dimension_and_glue_scanning_agrees_with_the_engine() {
    agrees(&[
        (r"\dimen0=1in \edef\v{\the\dimen0}", "72.26999pt"),
        (r"\dimen0=1bp \edef\v{[\the\dimen0]}", "[1.00374pt]"),
        (r"\dimen0=1dd \edef\v{[\the\dimen0]}", "[1.07pt]"),
        (r"\dimen0=.5pt \edef\v{\the\dimen0}", "0.5pt"),
        (r"\dimen0=1,5pt \edef\v{\the\dimen0}", "1.5pt"),
        (r"\dimen0=2pt \advance\dimen0 by 3pt \edef\v{\the\dimen0}", "5.0pt"),
        (r"\skip0=1pt plus 1fil minus 2fill \edef\v{\the\skip0}", "1.0pt plus 1.0fil minus 2.0fill"),
        (r"\skip0=-3pt plus-1.5fill \edef\v{\the\skip0}", "-3.0pt plus -1.5fill"),
        (r"\skip0=0pt plus 1fill \edef\v{[\the\skip0]}", "[0.0pt plus 1.0fill]"),
        (r"\skip0=0pt \edef\v{[\the\skip0]}", "[0.0pt]"),
        (r"\dimen0=1pt \skip0=\dimen0 plus 1pt \edef\v{\the\skip0}", "1.0pt plus 1.0pt"),
        (r"\skip1=1pt plus 2pt \dimen1=\skip1 \edef\v{\the\dimen1}", "1.0pt"),
        (r"\skip1=1pt plus 2pt \count0=\skip1 \edef\v{\the\count0}", "65536"),
        (r"\toks0={a b c} \edef\v{\the\toks0}", "a b c"),
        (r"\toks0={\a\b} \toks1=\toks0 \edef\v{\the\toks1}", "\\a \\b "),
    ]);
}

/// eTeX manual § 3.5
#[test]
fn expressions_agree_with_the_engine() {
    agrees(&[
        (r"\edef\v{[\the\numexpr 1+2*3-4/2\relax]}", "[5]"),
        (r"\edef\v{[\the\numexpr(2+3)*(4-1)\relax]}", "[15]"),
        (r"\edef\v{[\the\numexpr 2 + 3 \relax]}", "[5]"),
        (r"\edef\v{[\the\numexpr -7/2\relax][\the\numexpr 7/-2\relax]}", "[-4][-4]"),
        (r"\edef\v{[\the\numexpr\numexpr 2+3\relax*2\relax]}", "[10]"),
        (r"\count0=1 \edef\v{[\the\numexpr\ifnum\count0=1 5\else 6\fi+1\relax]}", "[6]"),
        (r"\count0=5 \edef\v{[\the\numexpr\count0+1\relax]}", "[6]"),
        (r"\count0=5 \edef\v{[\the\numexpr 2*\count0\relax]}", "[10]"),
        (r"\countdef\cnt=6 \cnt=4 \edef\v{[\the\numexpr\cnt*3\relax]}", "[12]"),
        (r"\dimen0=10pt \edef\v{[\the\numexpr\dimen0+1\relax]}", "[655361]"),
        (r"\edef\v{[\the\dimexpr 1pt+1sp\relax]}", "[1.00002pt]"),
        (r"\edef\v{[\the\dimexpr 1pt+2pt*3\relax]}", "[7.0pt]"),
        (r"\edef\v{[\the\dimexpr 1pt/3\relax]}", "[0.33333pt]"),
        (r"\dimen0=10pt \edef\v{[\the\dimexpr\dimen0/2\relax]}", "[5.0pt]"),
        (r"\dimen0=10pt \edef\v{[\the\dimexpr 2\dimen0\relax]}", "[20.0pt]"),
        (r"\dimen0=10pt \edef\v{[\the\dimexpr\dimen0*2\relax]}", "[20.0pt]"),
        (r"\edef\v{[\the\muexpr 1mu+2mu\relax]}", "[3.0mu]"),
        (r"\edef\v{[\the\glueexpr 1pt plus 2pt+1pt plus 1fil\relax]}", "[2.0pt plus 1.0fil]"),
        (r"\edef\v{[\the\glueexpr 3pt plus 2fil-1pt plus 1fil\relax]}", "[2.0pt plus 1.0fil]"),
        (r"\edef\v{[\the\glueexpr 1pt plus 1fil-2pt plus 3pt\relax]}", "[-1.0pt plus 1.0fil]"),
        (r"\edef\v{[\the\glueexpr 1pt plus 4pt/2\relax]}", "[0.5pt plus 2.0pt]"),
    ]);
}

/// tex.web §§ 366-372, 494-509
#[test]
fn expansion_and_conditionals_agree_with_the_engine() {
    agrees(&[
        (r"\def\a{A}\def\b{B}\edef\v{\noexpand\a\noexpand\b}", "\\a \\b "),
        (r"\def\a{A}\def\b{B}\edef\v{\string\a\noexpand\b}", "\\a\\b "),
        (
            r"\def\a{A}\def\b{B}\expandafter\expandafter\expandafter\def\expandafter\expandafter\expandafter\v\expandafter\expandafter\expandafter{\a\b}",
            "A\\b ",
        ),
        (r"\def\name{foo}\expandafter\def\csname\name\endcsname{BAR}\edef\v{\meaning\foo}", "macro:->BAR"),
        (r"\expandafter\let\csname qq\endcsname=\relax \edef\v{\meaning\qq}", "\\relax"),
        (
            r"\def\name{foo}\expandafter\def\csname\name\endcsname{BAR}\edef\v{[\ifcsname foo\endcsname Y\else N\fi][\ifcsname zzz\endcsname Y\else N\fi]}",
            "[Y][N]",
        ),
        (r"\edef\v{[\ifnum1<2 \ifnum2<3 AA\else AB\fi\else B\fi]}", "[AA]"),
        (r"\edef\v{[\iftrue\iffalse A\else B\fi\else C\fi]}", "[B]"),
        (r"\edef\v{[\ifcase2 z\or o\or t\or th\else e\fi]}", "[t]"),
        (r"\edef\v{[\unless\ifnum1>2 T\else F\fi]}", "[T]"),
        (r"\def\a{A}\def\b{B}\edef\v{[\ifx\a\b S\else D\fi][\ifx\a\a S\else D\fi]}", "[D][S]"),
        (r"\let\p=+ \let\q=+ \let\r=- \edef\v{[\ifx\p\q S\else D\fi][\ifx\p\r S\else D\fi]}", "[S][D]"),
        (r"\def\u{x}\let\w=\u \edef\v{[\ifx\u\w S\else D\fi]}", "[S]"),
        (r"\def\a{A}\def\b{B}\edef\v{[\if AB s\else d\fi][\if\a\b s\else d\fi]}", "[d][d]"),
        (r"\edef\v{[\ifcat AB s\else d\fi][\ifcat A1 s\else d\fi]}", "[ s][d]"),
        (r"\edef\v{[\ifodd 3 T\else F\fi][\ifodd 4 T\else F\fi]}", "[T][F]"),
        (r"\edef\v{[\romannumeral 1984][\romannumeral -3][\number-0]}", "[mcmlxxxiv][][0]"),
        (r"\escapechar=-1 \edef\v{\string\foo}", "foo"),
        (r"{\catcode`\!=13 \def!{BANG}}\edef\v{[\the\catcode`\!]}", "[12]"),
        (r"\catcode`\!=13 \def!{X}\edef\v{!}", "X"),
        (r"\catcode`\!=13 \def!{X}\edef\v{\noexpand!}", "!"),
        (r"\def\bar{\catcode`\?=13 }\bar \edef\v{[\ifnum\catcode`\?=13 T\else F\fi]}", "[T]"),
        (r"\uppercase{\def\v{ab}}", "AB"),
        (r"\uccode`\-=`\_ \uppercase{\def\v{a-b}}", "A_B"),
        (r"\lccode`\X=0 \lowercase{\def\v{X}}", "X"),
        (r"\catcode`\~=13 \def~{T}\uppercase{\def\v{~}}", "~"),
        (r"{\lccode`\A=`\b }\edef\v{[\the\lccode`\A]}", "[97]"),
        (r"\global\lccode`\A=`\c \edef\v{[\the\lccode`\A]}", "[99]"),
        (r"\count0=0 {\afterassignment\relax\count0=1 }\edef\v{[\the\count0]}", "[0]"),
        (r"\count0=0 \def\show{\xdef\v{\the\count0}}\afterassignment\show{\count0=4 }", "4"),
    ]);
}

fn document(source: &str) -> Analysis {
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    Machine::analyze(source, None, &cfg)
}

fn findings(analysis: &Analysis) -> Vec<String> {
    let field = |f: &satex::queries::query::Record, key: &str| {
        f.get(key).and_then(|v| v.as_str()).unwrap_or_default().to_string()
    };
    satex::linter::lint(analysis)
        .iter()
        .filter(|f| field(f, "origin") == "document")
        .map(|f| format!("{} {}", field(f, "code"), field(f, "name")))
        .collect()
}

fn found(analysis: &Analysis, code: &str) -> bool {
    findings(analysis).iter().any(|f| f.split(' ').next() == Some(code))
}

/// `\repeat` is latex.ltx's `\let\repeat=\fi`, so `\newcommand` refuses it.
#[test]
fn newcommand_on_a_kernel_name_is_refused() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\newcommand{\repeat}[1]{#1\repeat{#1}}
\begin{document}
x
\end{document}",
    );
    let all = findings(&analysis);
    assert!(all.contains(&r"already-defined \repeat".to_string()), "{all:?}");
    assert!(!found(&analysis, "unguarded-recursion"), "{all:?}");
}

/// latex.ltx's `\@ifundefined` treats `\relax` as undefined.
#[test]
fn a_name_let_to_relax_counts_as_undefined() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\makeatletter
\expandafter\let\csname qqfoo\endcsname\relax
\@ifundefined{qqfoo}{\def\qqr{U}}{\def\qqr{D}}
\providecommand\qqfoo{P}
\begin{document}
\end{document}",
    );
    assert_eq!(last_body(&analysis, "qqr"), "U");
    assert_eq!(last_body(&analysis, "qqfoo"), "P");
}

fn recursion_findings(analysis: &Analysis) -> Vec<(String, String, u64, u64)> {
    satex::linter::lint(analysis)
        .into_iter()
        .filter(|r| r["code"] == "unguarded-recursion")
        .map(|r| {
            (
                r["code"].as_str().unwrap_or_default().to_string(),
                r["name"].as_str().unwrap_or_default().to_string(),
                r["line"].as_u64().unwrap_or_default(),
                r["col"].as_u64().unwrap_or_default(),
            )
        })
        .collect()
}

#[test]
fn optional_argument_wrappers_are_not_unguarded_recursion() {
    if !installed() {
        return;
    }
    let cases = [
        r"\newcommand*\foo[1][]{body #1}",
        r"\newcommand\foo[2][x]{body #1 #2}",
        r"\DeclareRobustCommand\foo[1][x]{body #1}",
        r"\DeclareRobustCommand*\foo[1][x]{body #1}",
        r"\providecommand\foo[1][x]{body #1}",
        r"\newenvironment{foo}[1][x]{start #1}{end}",
    ];
    for body in cases {
        let analysis = document(&format!("\\documentclass{{article}}\n{body}\n\\begin{{document}}\\end{{document}}"));
        let findings = recursion_findings(&analysis);
        assert!(findings.is_empty(), "{body}: {findings:?}");
    }
}

#[test]
fn newdocumentcommand_with_optional_argument_is_not_unguarded_recursion() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\usepackage{xparse}
\NewDocumentCommand\foo{o m}{body #1 #2}
\begin{document}
\end{document}",
    );
    assert!(recursion_findings(&analysis).is_empty(), "{:?}", recursion_findings(&analysis));
}

#[test]
fn a_directly_recursive_def_is_still_reported() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\def\loop{\loop}
\begin{document}
\end{document}",
    );
    let findings = recursion_findings(&analysis);
    assert_eq!(findings, [("unguarded-recursion".to_string(), "\\loop".to_string(), 2, 1)], "{findings:?}");
}

#[test]
fn a_mutually_recursive_pair_is_reported_for_both_names() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\def\mutA{\mutB}
\def\mutB{\mutA}
\begin{document}
\end{document}",
    );
    let mut findings = recursion_findings(&analysis);
    findings.sort();
    assert_eq!(
        findings,
        [
            ("unguarded-recursion".to_string(), "\\mutA".to_string(), 2, 1),
            ("unguarded-recursion".to_string(), "\\mutB".to_string(), 3, 1),
        ],
        "{findings:?}"
    );
}

#[test]
fn a_cycle_one_of_whose_macros_tests_is_guarded() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\def\stepA#1{#1\stepB}
\def\stepB#1{\ifx#1\relax\else\expandafter\stepA\fi}
\begin{document}
\end{document}",
    );
    let findings = recursion_findings(&analysis);
    assert!(findings.is_empty(), "a test on the cycle ends it: {findings:?}");
}

#[test]
fn a_macro_that_only_names_itself_is_no_recursion() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\def\once{x\global\let\once\relax}
\def\eqA{\let\eqA\relax\let\eqB\relax}
\def\eqB{\let\eqB\relax\let\eqA\relax}
\def\named{\typeout\string\named}
\def\handed{\unexpanded{\handed}}
\def\flush{\addsub\relax}
\def\addsub#1{\typeout{\string\flush}}
\def\twice{\def\twice{}\twice}
\begin{document}
\end{document}",
    );
    let findings = recursion_findings(&analysis);
    assert_eq!(findings.iter().map(|f| f.1.as_str()).collect::<Vec<_>>(), ["\\twice"], "{findings:?}");
}

#[test]
fn a_quark_is_no_recursion() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\def\qend{\qend}
\def\upto#1\qend{#1}
\def\qmark{\qmark}
\def\ismark#1{\ifx#1\qmark yes\fi}
\def\qspace{ \qspace}
\def\tospace#1\qspace{#1}
\def\lonely{\lonely}
\begin{document}
\end{document}",
    );
    let findings = recursion_findings(&analysis);
    assert_eq!(findings.iter().map(|f| f.1.as_str()).collect::<Vec<_>>(), ["\\lonely"], "{findings:?}");
}

#[test]
fn a_genuinely_recursive_newcommand_with_an_optional_argument_is_reported_by_its_run() {
    if !installed() {
        return;
    }
    let source = |body: &str| {
        format!(
            "\\documentclass{{article}}\n\\newcommand\\realrec[1][x]{{\\realrec{{#1}}}}\n\\begin{{document}}\n{body}\\end{{document}}"
        )
    };
    let called = findings(&document(&source("\\realrec\n")));
    let endless = |f: &String| f.starts_with("unguarded-recursion") || f.starts_with("raised-error");
    assert!(called.iter().any(endless), "the run goes round the cycle: {called:?}");
    let unread = recursion_findings(&document(&source("")));
    assert!(unread.is_empty(), "{unread:?}");
}

#[test]
fn a_genuinely_recursive_plain_newcommand_is_still_reported() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\newcommand\realrec[1]{\realrec{#1}}
\begin{document}
\end{document}",
    );
    let findings = recursion_findings(&analysis);
    assert_eq!(findings, [("unguarded-recursion".to_string(), "\\realrec".to_string(), 2, 12)], "{findings:?}");
}

/// `\@empty` and a zero-argument `\newcommand` are not `\long`, so they compare equal.
#[test]
fn ifx_compares_empty_macros_the_way_the_engine_does() {
    if !installed() {
        return;
    }
    let source = r"\documentclass{article}
\makeatletter
\newcommand*\qa{}\newcommand\qb{}\newcommand*\qc[1]{#1}\def\qd#1{#1}\edef\qe{}
\xdef\qv{[\ifx\qa\@empty T\else F\fi][\ifx\qb\@empty T\else F\fi][\ifx\qc\qd T\else F\fi][\ifx\qe\@empty T\else F\fi]}
\typeout{QV \qv}
\begin{document}
\end{document}";
    let analysis = document(source);
    assert_eq!(last_body(&analysis, "qv"), crate::support::engine_typeout(source, "QV", "[T][T][T][T]"));
}

#[test]
fn ifmmode_is_false_where_no_math_group_is_open() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\def\qa{$$}
\begin{document}
\begin{center}\ifmmode\relax\else\qa\fi x\ifmmode\else\relax\fi\qa\end{center}
\end{document}",
    );
    let all = findings(&analysis);
    assert!(!all.iter().any(|f| f.contains("unbalanced") || f.contains("mismatched")), "{all:?}");
}

#[test]
fn amsmath_display_environments_close_their_groups() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\usepackage{amsmath}
\begin{document}
\begin{equation}\label{qe}x\end{equation}
\[ y \]
\begin{align}a&=b\label{qx}\\c&=d\nonumber\end{align}
\eqref{qe} \eqref{qx}
\end{document}",
    );
    let all = findings(&analysis);
    assert!(
        !all.iter().any(|f| f.contains("unbalanced") || f.contains("mismatched") || f.contains("environment-mismatch")),
        "{all:?}"
    );
}

fn cite_keys(analysis: &Analysis) -> Vec<String> {
    analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| o.kind == satex::engine::builtins::OccKind::Cite)
        .map(|o| o.key.clone())
        .collect()
}

#[test]
fn natbib_numbers_records_every_key() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\usepackage[numbers]{natbib}
\begin{document}
\citeauthor{knuth84} \citeyear{lamport94} \citealt{knuth84} \citep*{lamport94}
\citep[p.~3]{knuth84} \citep[see][]{lamport94} \citet*[ch.~2]{knuth84}
\end{document}",
    );
    assert_eq!(
        cite_keys(&analysis),
        ["knuth84", "lamport94", "knuth84", "lamport94", "knuth84", "lamport94", "knuth84"]
    );
}

#[test]
fn cite_sty_keeps_every_key_of_a_list() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\usepackage{cite}
\begin{document}
\cite{knuth84} \cite[p.~2]{lamport94,knuth84} \cite{a1, b2 ,c3}
\end{document}",
    );
    assert_eq!(cite_keys(&analysis), ["knuth84", "lamport94", "knuth84", "a1", "b2", "c3"]);
}

/// pdflatex compiles this file with one error (`\repeat` already defined).
#[test]
fn the_sample_paper_ends_balanced() {
    if !installed() {
        return;
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/project/paper.tex");
    let source = std::fs::read_to_string(&path).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(&source, Some(&path), &cfg);
    let all = findings(&analysis);
    assert!(all.contains(&r"already-defined \repeat".to_string()), "{all:?}");
    for bad in ["unbalanced", "mismatched", "environment-mismatch", "unguarded-recursion"] {
        assert!(!all.iter().any(|f| f.contains(bad)), "{bad}: {all:?}");
    }
}

#[test]
fn an_environment_left_open_is_ended_by_the_document() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\begin{document}
\begin{itemize}\item x
\end{document}",
    );
    let all = findings(&analysis);
    assert!(all.contains(&"environment-mismatch document".to_string()), "{all:?}");
}

const MAYBE: &str = r"\pdfuniformdeviate2";

/// tex.web § 1224
#[test]
fn a_write_through_an_unknown_register_number_reaches_every_register_it_may_name() {
    let analysis = analyze(&format!(
        r"\count0=0 \count1=0 \ifnum{MAYBE}=0 \count2=0 \else \count2=1 \fi \count\count2=99
          \ifnum\count0=0 \def\zero{{1}}\fi \ifnum\count0=99 \def\written{{1}}\fi
          \ifnum\count0=7 \def\other{{1}}\fi"
    ));
    let defined = names(&analysis);
    assert!(defined.contains(&"zero".to_string()), "{defined:?}");
    assert!(defined.contains(&"written".to_string()), "{defined:?}");
    assert!(!defined.contains(&"other".to_string()), "{defined:?}");
}

/// tex.web § 1238
#[test]
fn advance_through_an_unknown_register_number_reaches_every_register_it_may_name() {
    let analysis = analyze(&format!(
        r"\count0=0 \ifnum{MAYBE}=0 \count2=0 \else \count2=1 \fi \advance\count\count2 by 7
          \ifnum\count0=0 \def\zero{{1}}\fi \ifnum\count0=7 \def\grown{{1}}\fi"
    ));
    let defined = names(&analysis);
    assert!(defined.contains(&"zero".to_string()) && defined.contains(&"grown".to_string()), "{defined:?}");
}

#[test]
fn a_wide_register_number_reaches_registers_satex_has_not_seen() {
    let analysis = analyze(
        r"\count0=0 \count9=0 \count2=\pdfuniformdeviate 1234567 \count\count2=5
          \ifnum\count0=5 \def\first{1}\fi \ifnum\count9=5 \def\ninth{1}\fi
          \ifnum\count5=5 \def\unseen{1}\fi \ifnum\count5=0 \def\still{1}\fi",
    );
    let defined = names(&analysis);
    for name in ["first", "ninth", "unseen", "still"] {
        assert!(defined.contains(&name.to_string()), "{name}: {defined:?}");
    }
}

#[test]
fn a_known_register_number_is_precise_after_a_wide_one() {
    let analysis = analyze(
        r"\setbox0\hbox{x}\count2=\wd0 \count\count2=5 \count0=3
          \ifnum\count0=3 \def\three{1}\fi \ifnum\count0=4 \def\four{1}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"three".to_string()) && !defined.contains(&"four".to_string()), "{defined:?}");
}

/// tex.web § 433
#[test]
fn a_register_number_out_of_range_names_register_zero() {
    let analysis = analyze(r"\count0=0 \count-1=7 \ifnum\count0=7 \def\moved{1}\fi \ifnum\count0=0 \def\kept{1}\fi");
    let defined = names(&analysis);
    assert!(defined.contains(&"moved".to_string()), "{defined:?}");
    let analysis = analyze(r"\count0=0 \count32768=8 \ifnum\count0=8 \def\moved{1}\fi");
    assert!(names(&analysis).contains(&"moved".to_string()), "{:?}", names(&analysis));
}

#[test]
fn a_group_undoes_a_write_through_an_unknown_register_number() {
    let analysis = analyze(
        r"\setbox0\hbox{x}\count0=0 {\count2=\wd0 \count\count2=5 }
          \ifnum\count0=0 \def\kept{1}\fi \ifnum\count0=5 \def\moved{1}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"kept".to_string()) && !defined.contains(&"moved".to_string()), "{defined:?}");
}

/// tex.web § 1238: `\advance` on a dimension has no range check.
#[test]
fn advance_may_put_a_dimension_past_maxdimen() {
    let analysis = analyze(
        r"\dimen0=1073741823sp \advance\dimen0 by 1073741823sp \edef\shown{\the\dimen0}
          \count0=\dimen0 \edef\asint{\the\count0}
          \ifnum\dimen0>1073741823 \def\past{1}\fi",
    );
    assert_eq!(body(&analysis, "shown"), "32767.99997pt");
    assert_eq!(body(&analysis, "asint"), "2147483646");
    assert!(names(&analysis).contains(&"past".to_string()), "{:?}", names(&analysis));
}

/// tex.web § 460
#[test]
fn a_dimension_past_maxdimen_reads_back_as_maxdimen() {
    let analysis = analyze(
        r"\dimen0=1073741823sp \advance\dimen0 by 1073741823sp
          \dimen1=\dimen0 \ifdim\dimen1=16383.99998pt \def\clamped{1}\fi",
    );
    assert!(names(&analysis).contains(&"clamped".to_string()), "{:?}", names(&analysis));
    let analysis = analyze(
        r"\dimen0=1073741823sp \advance\dimen0 by 1073741823sp
          \ifnum\pdfuniformdeviate2=0 \advance\dimen0 by -1sp \fi
          \dimen1=\dimen0 \ifdim\dimen1=16383.99998pt \def\clamped{1}\fi
          \ifdim\dimen1<16383.99998pt \def\under{1}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"clamped".to_string()) && !defined.contains(&"under".to_string()), "{defined:?}");
}

/// tex.web § 498
#[test]
fn undecided_arms_join_their_assignments() {
    let analysis = analyze(r"\count0=0 \ifnum\pdfuniformdeviate2=0 \count0=1 \else \count0=2 \fi \edef\v{\the\count0}");
    assert_ne!(body(&analysis, "v"), "2");
    let analysis = analyze(
        r"\count0=0 \ifnum\pdfuniformdeviate2=0 \count0=1 \else \count0=2 \fi
          \ifnum\count0=1 \def\one{1}\fi \ifnum\count0=2 \def\two{1}\fi \ifnum\count0=0 \def\zero{1}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"one".to_string()) && defined.contains(&"two".to_string()), "{defined:?}");
    assert!(!defined.contains(&"zero".to_string()), "{defined:?}");
}

#[test]
fn undecided_arms_join_their_meanings() {
    let analysis = analyze(
        r"\def\m{}\ifnum\pdfuniformdeviate2=0 \def\m{a}\else \def\m{b}\fi
          \def\a{a}\def\b{b}
          \ifx\m\a \def\isa{1}\fi \ifx\m\b \def\isb{1}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"isa".to_string()) && defined.contains(&"isb".to_string()), "{defined:?}");
}

#[test]
fn undecided_arms_join_global_assignments() {
    let analysis = analyze(
        r"\count0=0 {\ifnum\pdfuniformdeviate2=0 \global\count0=1 \else \global\count0=2 \fi}
          \ifnum\count0=1 \def\one{1}\fi \ifnum\count0=2 \def\two{1}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"one".to_string()) && defined.contains(&"two".to_string()), "{defined:?}");
}

/// tex.web § 232
#[test]
fn an_arm_that_could_not_pin_a_catcode_down_leaves_no_category_known() {
    let ran = |source: &str| {
        let analysis = analyze(source);
        analysis.facts.defs.iter().any(|d| analysis.interner.name(d.name) == "ran" && d.certain)
    };
    let body = r"\catcode`\~=13 \def~{\def\ran{1}}\count2=\pdfuniformdeviate 999
                \def\m{\ifnum\pdfuniformdeviate2=0 \catcode`\~=13 \catcode\count2=11 \fi}";
    assert!(ran(&format!(r"{body}~")), "an active character runs when its category is known");
    assert!(!ran(&format!(r"{body}\m ~")), "the arm left no category known, so `~` is not known to run");
}

/// tex.web § 1232
#[test]
fn an_arm_that_could_not_pin_a_code_table_entry_down_leaves_no_entry_known() {
    let analysis = analyze(
        r"\count2=\pdfuniformdeviate 999 \lccode`\a=`\a
          \ifnum\pdfuniformdeviate2=0 \lccode\count2=0 \fi
          \ifnum\lccode`\a=97 \def\same{1}\fi \ifnum\lccode`\a=0 \def\zero{1}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"same".to_string()) && defined.contains(&"zero".to_string()), "{defined:?}");
}

/// tex.web § 1077
#[test]
fn an_arm_that_could_not_pin_a_box_register_down_leaves_no_box_void() {
    let analysis = analyze(
        r"\count2=\pdfuniformdeviate 9
          \ifnum\pdfuniformdeviate2=0 \setbox\count2=\hbox{x}\fi
          \ifvoid3 \def\yes{}\else\def\no{}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"yes".to_string()) && defined.contains(&"no".to_string()), "{defined:?}");
}

/// tex.web § 232
#[test]
fn a_catcode_assigned_an_unknown_number_is_not_known() {
    let analysis = analyze(
        r"\ifnum\pdfuniformdeviate2=0 \count2=11 \else \count2=12 \fi
          \catcode`\@=\count2
          \ifnum\catcode`\@=12 \def\other{1}\fi \ifnum\catcode`\@=11 \def\letter{1}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"other".to_string()) && defined.contains(&"letter".to_string()), "{defined:?}");
}

#[test]
fn a_catcode_of_an_unknown_character_is_not_known() {
    let analysis = analyze(
        r"\ifnum\pdfuniformdeviate2=0 \count2=`\@ \else \count2=`\! \fi
          \catcode\count2=11
          \ifnum\catcode`\@=12 \def\atother{1}\fi \ifnum\catcode`\@=11 \def\atletter{1}\fi
          \ifnum\catcode`\!=12 \def\bangother{1}\fi \ifnum\catcode`\!=11 \def\bangletter{1}\fi",
    );
    let defined = names(&analysis);
    for name in ["atother", "atletter", "bangother", "bangletter"] {
        assert!(defined.contains(&name.to_string()), "{name} missing from {defined:?}");
    }
}

/// tex.web § 1232
#[test]
fn a_char_code_assigned_an_unknown_number_is_not_known() {
    let analysis = analyze(
        r"\ifnum\pdfuniformdeviate2=0 \count2=65 \else \count2=66 \fi
          \lccode`\a=\count2
          \ifnum\lccode`\a=65 \def\isa{1}\fi \ifnum\lccode`\a=66 \def\isb{1}\fi
          \ifnum\lccode`\a=97 \def\isdefault{1}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"isa".to_string()) && defined.contains(&"isb".to_string()), "{defined:?}");
}

#[test]
fn a_register_joined_after_a_mode_split_keeps_only_the_paths_values() {
    let analysis = analyze(
        r"\count10=272 \count20=252
\ifnum\time>0 \leavevmode\fi
\ifhmode \ifnum\time>0 x\fi \par \fi
\global\advance\count10 by 1
\ifnum\count10<\count20 \def\lt{}\else\def\ge{}\fi
\ifnum\count10>500 \def\bad{}\fi
\edef\v{\the\count10}",
    );
    for d in &analysis.facts.diagnostics {
        eprintln!("{} {} {}:{} {}", d.code, d.severity.as_str(), d.span.line, d.span.col, d.message);
    }
    assert_eq!(last_body(&analysis, "v"), "273");
    assert!(crate::support::undefined(&analysis, "bad"), "\\count10 read a value no path assigned");
    assert!(crate::support::defined(&analysis, "ge"));
    assert!(crate::support::undefined(&analysis, "lt"));
}

/// tex.web § 433
#[test]
fn an_out_of_range_register_number_touches_no_other_register() {
    let analysis = analyze(
        r"\count0=0 \count10=272 \global\count40000=1000
\ifnum\count0=1000 \def\zero{}\fi
\ifnum\count10=272 \def\kept{}\fi
\ifnum\count10>500 \def\bad{}\fi",
    );
    assert!(crate::support::defined(&analysis, "zero"));
    assert!(crate::support::defined(&analysis, "kept"));
    assert!(crate::support::undefined(&analysis, "bad"), "\\count10 read a value no assignment gave it");
    assert!(analysis.facts.diagnostics.iter().any(|d| d.code == Code::BadRegisterCode));
}

/// tex.web § 283
#[test]
fn join_after_closing_the_fork_group_keeps_the_save_stack() {
    let a = analyze(
        r"\def\m{A}\begingroup\begingroup\def\m{B}\ifnum\pdfuniformdeviate2=0 \endgroup\def\n{C}\begingroup\def\x{1}\else\endgroup\def\n{C}\begingroup\def\x{2}\fi\endgroup\endgroup\edef\R{\ifdefined\n D\else U\fi}",
    );
    assert_eq!(last_body(&a, "R"), "U");
}

fn covers(analysis: &Analysis, name: &str, value: &str) -> bool {
    let within = |b: &str| {
        let (lo, rest) = b.split_once("unknown digits:")?.1.split_once("..")?;
        let v = value.split('.').next()?.parse::<i64>().ok()?;
        Some((lo.parse::<i64>().ok()?..=rest.split('#').next()?.parse::<i64>().ok()?).contains(&v))
    };
    let Some(d) = crate::support::last_definition(analysis, name) else { return false };
    crate::support::site_bodies(analysis, d)
        .iter()
        .any(|b| b == value || within(b).unwrap_or(b.contains('\u{2}') && !b.contains("digits:")))
}

/// tex.web § 1211
#[test]
fn a_prefix_on_one_arm_only_keeps_both_assignments() {
    let rows: [(&str, &[&str]); 5] = [
        (r"\count2=1 {\ifnum\pdfuniformdeviate 2=0 \global\fi \count2=5 }\edef\v{\the\count2}", &["1", "5"]),
        (r"\def\x{1}{\ifnum\pdfuniformdeviate 2=0 \global\fi \def\x{5}}\edef\v{\x}", &["1", "5"]),
        (r"\count2=1 {\ifnum\pdfuniformdeviate 2=0 \global\fi \advance\count2 by 4 }\edef\v{\the\count2}", &["1", "5"]),
        (r"\ifnum\pdfuniformdeviate 2=0 \long\fi \def\x{5}\edef\v{\meaning\x}", &[r"\long macro:->5", "macro:->5"]),
        (
            r"\ifnum\pdfuniformdeviate 2=0 \protected\fi \def\x{5}\edef\v{\meaning\x}",
            &[r"\protected macro:->5", "macro:->5"],
        ),
    ];
    for (source, values) in rows {
        let analysis = analyze(source);
        for value in values {
            assert!(
                covers(&analysis, "v", value),
                "{source}: \\v is {:?}, pdfTeX also gives {value:?}",
                body(&analysis, "v")
            );
        }
    }
}

/// tex.web §§ 216, 1244
#[test]
fn prevgraf_is_the_vertical_list_s_own() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\begin{document}
A B\par
\setbox0\vbox{\xdef\fresh{\the\prevgraf}\hsize=40pt \noindent a b c d e f g h i j k l m\par\xdef\inner{\the\prevgraf}}
\xdef\after{\the\prevgraf}
\setbox0\vbox{\halign{#\cr\xdef\row{\the\prevgraf}\cr}\prevgraf=9 }
\xdef\kept{\the\prevgraf}
\setbox0\hbox{\prevgraf=7 }\xdef\set{\the\prevgraf}
\end{document}",
    );
    for (name, lines) in [("fresh", "0"), ("inner", "3"), ("after", "1"), ("row", "0"), ("kept", "1"), ("set", "7")] {
        assert_eq!(last_body(&analysis, name), lines, "\\{name}");
    }
}

/// tex.web §§ 638, 1024
#[test]
fn deadcycles_is_not_zero_after_an_output_run() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\begin{document}
A\par\xdef\one{\the\deadcycles}
\begin{figure}[t]x\end{figure}\xdef\two{\the\deadcycles}
\clearpage\xdef\three{\the\deadcycles}
\end{document}",
    );
    for (name, cycles) in [("one", "1"), ("two", "3"), ("three", "1")] {
        assert!(
            covers(&analysis, name, cycles),
            "\\{name} is {:?}, pdflatex gives {cycles}",
            last_body(&analysis, name)
        );
    }
}

#[test]
fn an_arm_taken_by_assumption_learns_no_value() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\newcount\n
\AddToHook{shipout/before}{\ifnum\n=3 \fi}
\begin{document}
\n=\pdfuniformdeviate 5 x\clearpage
\xdef\after{\the\n}
\end{document}",
    );
    for n in 0..5 {
        let n = n.to_string();
        assert!(covers(&analysis, "after", &n), "\\after is {:?}, which leaves out {n}", last_body(&analysis, "after"));
    }
}

/// tex.web § 1026
#[test]
fn a_forced_break_the_output_routine_leaves_fires_it_again() {
    if !crate::support::kernel_has("\\AddToHook") {
        return;
    }
    for (class, after) in [("[twocolumn]", "2/1"), ("", "2/1")] {
        let source = format!(
            r"\documentclass{class}{{article}}
\AddToHook{{enddocument/afterlastpage}}{{\xdef\last{{\the\count0/\the\ReadonlyShipoutCounter}}\typeout{{LAST \last}}}}
\begin{{document}}
x
\clearpage
\xdef\after{{\the\count0/\the\ReadonlyShipoutCounter}}
y
\end{{document}}"
        );
        let analysis = document(&source);
        // Older kernels step `\count0` once more before the hook: TeX Live 2022 gives 3/2.
        let last = crate::support::engine_typeout(&source, "LAST", "2/2");
        for (name, pages) in [("after", after), ("last", last.as_str())] {
            assert!(
                covers(&analysis, name, pages),
                "{class} \\{name} is {:?}, pdflatex gives {pages}",
                last_body(&analysis, name)
            );
        }
    }
}

/// tex.web §§ 1056, 1060
#[test]
fn a_rule_waits_on_the_contribution_list() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\begin{document}
g\par\hrule height 2pt depth 30pt \xdef\total{\the\pagetotal}
\end{document}",
    );
    assert!(covers(&analysis, "total", "10.0pt"), "\\total is {:?}", last_body(&analysis, "total"));
}

#[test]
fn a_heading_kept_with_its_text_starts_the_next_page() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\newcount\n
\begin{document}
\loop Line of text.\par\advance\n1 \ifnum\n<44 \repeat
\xdef\before{\the\pagetotal}
\section{Kept with its text}
Text a.\par
\xdef\last{\the\pagetotal}
Text b.\par Text c.\par
\xdef\total{\the\pagetotal}
\xdef\side{\ifdim\pagetotal<200pt low\else high\fi}
\end{document}",
    );
    for (name, tex) in [("before", "526.0pt"), ("last", "580.97215pt"), ("total", "55.90276pt"), ("side", "low")] {
        assert!(covers(&analysis, name, tex), "\\{name} is {:?}, {tex} in TeX", last_body(&analysis, name));
    }
    assert_eq!(last_body(&analysis, "before"), "526.0pt", "nothing broke yet");
}

#[test]
fn control_characters_have_the_kernel_s_category_codes() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\begin{document}
\edef\v{\the\catcode0,\the\catcode1,\the\catcode12,\the\catcode31,\the\catcode9,\the\catcode10,\the\catcode13,\the\catcode127}
\end{document}",
    );
    assert_eq!(last_body(&analysis, "v"), "15,13,13,13,10,12,5,15");
}

/// tex.web § 339
#[test]
fn a_brace_inserted_where_a_scantokens_file_ends_is_read_on() {
    let analysis =
        analyze(r"\endlinechar=-1 \def\x{\catcode`\Z=12 }\x\xdef\R{\expandafter\ifcat\scantokens{Z}a L\else O\fi}");
    assert_eq!(body(&analysis, "R"), "O");
}

#[test]
fn scantokens_of_unknown_text_reads_it_back_as_unknown_text() {
    for unknown in [r"\pdftexbanner", r"\pdflastmatch\pdfuniformdeviate 9 "] {
        let analysis = analyze(&format!(
            r"\def\rem This is #1\relax{{\gdef\R{{[#1]}}}}\def\btp#1{{{{\scantokens{{\rem#1\relax}}}}}}
\expandafter\btp\expandafter{{{unknown}}}\def\S{{end}}"
        ));
        assert_eq!(crate::support::broken_gaps(&analysis), Vec::<String>::new(), "{unknown}");
        assert!(!crate::support::codes(&analysis).iter().any(|c| c == "raised-error"), "{unknown}");
        assert_eq!(body(&analysis, "S"), "end", "{unknown}");
        assert!(crate::support::maybe_defined(&analysis, "R") || crate::support::defined(&analysis, "R"), "{unknown}");
    }
}

#[test]
fn the_banner_is_the_installed_pdftexs() {
    let analysis = analyze(r"\edef\R{\pdftexbanner}");
    if std::process::Command::new("pdftex").arg("--version").output().is_ok() {
        assert!(body(&analysis, "R").starts_with("This is pdfTeX, Version 3."), "{}", body(&analysis, "R"));
    }
}

/// pdftex.web `\pdfprimitive`
#[test]
fn a_frozen_pdfprimitive_prints_as_pdfprimitive() {
    let analysis = analyze(r"\xdef\R{\expandafter\string\pdfprimitive\relax}");
    assert_eq!(body(&analysis, "R"), r"\pdfprimitive\relax ");
}

/// pdftex.web `\pdfprimitive`: `pdftex` gives `\R` as `3.0pt`.
#[test]
fn a_primitive_behind_pdfprimitive_runs_once() {
    let analysis = analyze(r"\setbox0\hbox{\pdfprimitive\kern3pt}\xdef\R{\the\wd0}");
    assert_eq!(body(&analysis, "R"), "3.0pt");
}

#[test]
fn a_lastbox_loop_shipping_through_pdfprimitive_ends() {
    let analysis = analyze(
        r"\setbox1\hbox{x}\setbox2\vbox{\copy1}
\setbox3\vbox{\vskip1pt \unvbox2
  \def\next{\ifdim0pt=\lastskip \setbox4\lastbox \pdfprimitive\shipout\box4 \expandafter\next\fi}\next}
\gdef\R{end}",
    );
    assert_eq!(body(&analysis, "R"), "end");
}

/// web2c `scan_file_name_braced`: a braced file name expands as in `\edef`.
#[test]
fn a_braced_file_name_expands_the_job_name() {
    let analysis = analyze(r"\immediate\openout1{\jobname.zz}\immediate\closeout1 \xdef\R{\jobname.zz}");
    let name = body(&analysis, "R");
    let written: Vec<_> = analysis.written.iter().map(|(n, _)| n.as_str()).collect();
    assert!(written.contains(&name.as_str()), "{name} not in {written:?}");
}

fn texts(analysis: &Analysis, name: &str) -> Vec<String> {
    crate::support::last_definition(analysis, name).map_or_else(Vec::new, |d| crate::support::site_bodies(analysis, d))
}

#[test]
fn an_fp_quotient_over_an_unknown_sign_keeps_both_signs() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\ExplSyntaxOn
\int_set:Nn\l_tmpa_int{\int_rand:nn{-1}{1}}\xdef\Ra{\fp_eval:n{1/\l_tmpa_int}}
\ExplSyntaxOff
\begin{document}\Ra\end{document}",
    );
    let texts = texts(&analysis, "Ra");
    assert!(covers(&analysis, "Ra", "-1") && covers(&analysis, "Ra", "1"), "{texts:?}");
}

#[test]
fn an_fp_quotient_over_an_unknown_positive_integer_covers_its_values() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\ExplSyntaxOn
\int_set:Nn\l_tmpa_int{\int_rand:nn{1}{2}}\xdef\Ra{\fp_eval:n{1/\l_tmpa_int}}
\ExplSyntaxOff
\begin{document}\Ra\end{document}",
    );
    let texts = texts(&analysis, "Ra");
    assert!(covers(&analysis, "Ra", "1") && covers(&analysis, "Ra", "0.5"), "{texts:?}");
}

#[test]
fn a_call_its_first_runs_do_not_describe_is_run() {
    let unknown =
        r"\edef\unk{\romannumeral\pdfelapsedtime}\def\runs#1{\expandafter\s\expandafter#1\expandafter{\unk}\relax}";
    let ranges = r"\edef\few{\pdfuniformdeviate 5}\edef\many{\pdfuniformdeviate 50}\def\runs#1{\expandafter\s\expandafter{#1}\relax}";
    for (what, setup, text) in [
        (
            "a character",
            unknown,
            r"\def\s#1#2{\ifx#1c\def\res{2}\else\def\res{1}\fi}\runs a\runs b\runs c\ifnum\res=2 \def\right{}\fi",
        ),
        (
            "a name written",
            unknown,
            r"\def\s#1#2{\def\res{0}\ifx#1c\def\seen{}\fi}\runs a\runs b\runs c\ifdefined\seen\def\right{}\fi",
        ),
        (
            "a wider number",
            ranges,
            r"\def\s#1{\ifnum#1>10 \def\res{2}\else\def\res{1}\fi}\runs\few\runs\few\runs\many\ifnum\res=2 \def\right{}\fi",
        ),
    ] {
        let analysis = analyze(&format!("{setup}{text}"));
        assert!(names(&analysis).iter().any(|n| n == "right"), "{what}: the arm of the third call is lost");
    }
}

#[test]
fn two_errors_at_one_place_are_said_once_each() {
    if !installed() {
        return;
    }
    let analysis = document(
        r"\documentclass{article}
\def\twice{\newcommand\textbf{x}\renewcommand\zqnone{y}}
\begin{document}
\twice
\end{document}",
    );
    let lint = satex::linter::lint(&analysis);
    let at4: Vec<String> = lint
        .iter()
        .filter(|f| f.get("line").and_then(|v| v.as_u64()) == Some(4))
        .map(|f| format!("{} {}", f["code"].as_str().unwrap_or_default(), f["message"].as_str().unwrap_or_default()))
        .collect();
    for name in [r"\textbf", r"\zqnone"] {
        let said = at4.iter().filter(|f| f.split_whitespace().any(|w| w.trim_matches(['`', '.', ',']) == name)).count();
        assert_eq!(said, 1, "{name}: {at4:?}");
    }
}

#[test]
fn a_recursion_a_limit_cut_never_ended() {
    let mut cfg = crate::support::bare();
    cfg.limits.held_tokens = 100_000;
    let source = format!("{}\\def\\a#1{{\\a{{#1#1}}}}\n\\a{{x}}\n\\bye\n", crate::support::PRELUDE);
    let analysis = Machine::analyze(&source, None, &cfg);
    let lint = satex::linter::lint(&analysis);
    let found: Vec<_> = lint.iter().filter(|r| r["code"] == "unguarded-recursion").collect();
    assert!(found.iter().any(|r| r["name"] == "\\a" && r["severity"] == "error"), "{found:?}");
}

#[test]
fn an_unclosed_frame_is_an_error() {
    if !installed() || !crate::support::installed_file_has("beamerbaseframe.sty", "beamer@collect@@body") {
        return;
    }
    let analysis = document(
        r"\documentclass{beamer}
\begin{document}
\begin{frame}{Unclosed}
  Text
\end{document}",
    );
    let errors: Vec<String> = satex::linter::lint(&analysis)
        .iter()
        .filter(|f| f["origin"] == "document" && f["severity"] == "error")
        .map(|f| format!("{} {}", f["code"], f["message"]))
        .collect();
    assert!(errors.iter().any(|e| e.contains("File ended while scanning")), "{errors:?}");
}

#[test]
fn a_missing_input_stops_tex() {
    if !installed() {
        return;
    }
    let analysis =
        document("\\documentclass{article}\n\\begin{document}\n\\input nofile-satex-none\n\\end{document}\n");
    let missing: Vec<String> = satex::linter::lint(&analysis)
        .iter()
        .filter(|f| f["code"] == "unresolved-file")
        .map(|f| format!("{} {}", f["severity"], f["message"]))
        .collect();
    assert!(missing.iter().any(|m| m.starts_with("\"error\"") && m.contains("TeX stops")), "{missing:?}");
}
