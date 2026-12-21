use crate::support::{PRELUDE, analyze_kernel, analyze_plain as analyze, depth_of, diagnosed, last_body, names};
use crate::support::{body, definition};
use satex::analysis::facts::MeaningKind;
use satex::analysis::machine::{Analysis, Machine};
use satex::engine::builtins::OccKind;
use satex::project::config::{Config, Load, Texmf};
use satex::queries::query::{self, Filter, Query};

#[test]
fn def_records_parameter_text_and_body() {
    let analysis = analyze(r"\def\pair#1,#2.{(#1|#2)}");
    let definition = definition(&analysis, "pair").expect("\\pair is defined");
    let mac = definition.mac.as_ref().expect("a macro");
    assert_eq!(mac.parameter_text.arity, 2);
    assert!(!mac.parameter_text.is_simple(), "the parameter text is delimited");
    assert_eq!(body(&analysis, "pair"), "(#1|#2)");
}

/// Probes that each define macros, with the body TeX gives each one.
const BODIES: &[crate::support::BodyRow] = &[
    ("delimited_arguments_are_matched", r"\def\pair#1,#2.{\def\seen{#1-#2}}\pair a,b.", &[("seen", "a-b")]),
    ("undelimited_argument_loses_one_brace_level", r"\def\id#1{\def\seen{#1}}\id{{x}}", &[("seen", "{x}")]),
    (
        "ifnum_is_decided_from_counter_values",
        r"\newcounter{n}\setcounter{n}{7}\ifnum\value{n}>3\def\big{yes}\else\def\big{no}\fi",
        &[("big", "yes")],
    ),
    ("ifx_compares_meanings", r"\def\a{x}\def\b{x}\ifx\a\b\def\same{yes}\else\def\same{no}\fi", &[("same", "yes")]),
    (
        "ifx_of_a_name_with_itself_is_true_whatever_it_means",
        r"\expandafter\let\expandafter\s\csname x\the\pdfelapsedtime\endcsname\def\w#1{\ifx#1\s\def\r{yes}\else\def\r{no}\fi}\w\s",
        &[("r", "yes")],
    ),
    (
        "a_name_around_number_text_spells_no_name_with_a_letter_there",
        r"\expandafter\def\csname b0x\endcsname{}\expandafter\ifx\csname b\the\pdfelapsedtime.\the\pdfelapsedtime\endcsname\relax\def\r{yes}\else\def\r{no}\fi",
        &[("r", "yes")],
    ),
    (
        "etex_expressions_are_evaluated",
        r"\ifnum\numexpr 2*3+1\relax>6 \def\big{yes}\else\def\big{no}\fi",
        &[("big", "yes")],
    ),
    (
        "a_nested_definition_substitutes_one_level_of_parameters",
        "\\def\\nest#1{\\def\\mid##1{\\def\\deep####1{(#1,##1,####1)}}}\n\\nest{A}\n\\mid{B}\n",
        &[("deep", "(A,B,#1)")],
    ),
    ("edef_expands_a_macro_that_takes_arguments", r"\def\id#1{[#1]}\edef\a{\id{x}}", &[("a", "[x]")]),
    (
        "edef_expands_undelimited_and_delimited_calls",
        r"\def\two#1#2{(#1,#2)}\def\del#1,#2.{<#1|#2>}\edef\a{\two ab}\edef\b{\del u,v.}",
        &[("a", "(a,b)"), ("b", "<u|v>")],
    ),
    (
        "edef_keeps_what_noexpand_and_protected_shield",
        r"\def\id#1{[#1]}\protected\def\p{q}\edef\a{\noexpand\id{x}}\edef\b{\p}",
        &[("a", r"\id {x}"), ("b", "\\p ")],
    ),
    ("expandafter_leaves_an_unexpandable_primitive_alone", r"\expandafter\relax\def\a{x}", &[("a", "x")]),
    (
        "csname_expands_while_it_reads_the_name",
        r"\def\stop{\endcsname}\expandafter\def\csname built\stop{body}",
        &[("built", "body")],
    ),
    (
        "a_number_may_come_out_of_an_expansion",
        r"\def\one{1}\ifnum0\one=1 \def\seen{yes}\else\def\seen{no}\fi",
        &[("seen", "yes")],
    ),
    // tex.web § 476: `#{` ends the parameter text and the `{` is put back.
    ("a_brace_delimited_parameter_stops_at_the_group", r"\def\grab#1#{\def\got{#1}}\grab abc{x}", &[("got", "abc")]),
    // The arm of a conditional is read token by token, so `\fi` is still a
    // token the macro can match on.
    ("a_parameter_may_be_delimited_by_fi", r"\def\grab#1\fi{\def\got{#1}}\iftrue \grab AB\fi", &[("got", "AB")]),
    // Each arm of an undecided conditional runs on its own copy of the state:
    // the `\else` arm does not see what the true arm defined.
    (
        "undecided_arms_do_not_see_each_other",
        r"\ifnum\pdfuniformdeviate2=0 \def\x{a}\else\ifx\x\undefined\def\clean{yes}\fi\fi",
        &[("clean", "yes")],
    ),
    // A count in [-6, -1] or [1, 6] is never 0, whatever joins it.
    (
        "a_count_of_either_sign_but_never_zero_is_not_zero",
        r"\count1=\pdfuniformdeviate 6 \advance\count1 1 \ifodd\pdfuniformdeviate 2 \count1=-\count1 \fi
\ifnum\count1=0 \def\x{zero}\else\def\x{nonzero}\fi",
        &[("x", "nonzero")],
    ),
    // tex.web § 1224: `\Z` is `\relax` while its number is scanned, so it
    // does not expand to `3` and the register is `\count1`.
    (
        "shorthand_def_name_is_relax_while_its_number_is_scanned",
        r"\def\Z{3}\countdef\Z=1\Z=5 \edef\seen{\the\count1}",
        &[("seen", "5")],
    ),
    // tex.web § 478: a token a scan reads and finds expandable is expanded, once, by the
    // main step. Intuition: a scan hands that token to the step as read again, without a
    // put-back frame, in every scan that does it: a number, a dimension, a token list, a
    // name, a conditional's tokens. Bug class pinned: a token read again twice (a macro
    // expanded two times) or not at all, in one of the places that share the shortcut.
    (
        "every_scan_that_finds_an_expandable_token_expands_it_once",
        r"\def\a{12}\def\b{{xy}}\def\c{b}
\count1=\a \edef\n{\the\count1}\dimen0=\a pt \edef\d{\the\dimen0}
\toks0=\b \edef\t{\the\toks0}\expandafter\def\csname n\c\endcsname{ok}
\if\c b\def\yes{y}\fi\edef\e{\c\a}\count3=\a\a \edef\k{\the\count3}",
        &[("n", "12"), ("d", "12.0pt"), ("t", "xy"), ("nb", "ok"), ("yes", "y"), ("e", "b12"), ("k", "1212")],
    ),
];

#[test]
fn macro_bodies_agree_with_tex() {
    crate::support::body_rows(BODIES, analyze);
}

#[test]
fn let_copies_a_meaning() {
    let analysis = analyze(r"\let\newcommand\relax \newcommand{\gone}[1]{#1}");
    assert!(!names(&analysis).contains(&"gone".to_string()), "\\newcommand was disabled by \\let");
}

#[test]
fn groups_restore_definitions() {
    let analysis = analyze(r"\def\a{1}{\def\a{2}\def\inner{\a}}\def\after{\a}");
    let inner = definition(&analysis, "inner").expect("inner");
    assert_eq!(inner.depth, 1, "defined one group deep");
    let outer = definition(&analysis, "a").expect("a");
    assert_eq!(outer.depth, 0);
}

#[test]
fn global_definitions_escape_groups() {
    let analysis = analyze(r"{\gdef\survivor{x}}");
    let definition = definition(&analysis, "survivor").expect("survivor");
    assert!(definition.global);
}

#[test]
fn newif_builds_the_three_control_sequences() {
    let analysis = analyze_kernel(r"\newif\ifdraft");
    let defined = names(&analysis);
    for expected in ["drafttrue", "draftfalse", "ifdraft"] {
        assert!(defined.contains(&expected.to_string()), "{expected} is missing");
    }
    assert_eq!(definition(&analysis, "ifdraft").map(|d| d.tag), Some("switch"));
}

#[test]
fn makeatletter_makes_at_a_letter() {
    let analysis = analyze_kernel(r"\makeatletter\def\a@b{x}\makeatother\def\c@d{y}");
    assert!(definition(&analysis, "a@b").is_some());
    assert!(definition(&analysis, "c@d").is_none(), "\\makeatother gives @ back");
}

#[test]
fn a_switch_decides_its_conditional() {
    let analysis = analyze_kernel(r"\newif\ifdraft \drafttrue \ifdraft\def\mode{draft}\else\def\mode{final}\fi");
    assert_eq!(body(&analysis, "mode"), "draft");
    let analysis = analyze_kernel(r"\newif\ifdraft \ifdraft\def\mode{draft}\else\def\mode{final}\fi");
    assert_eq!(body(&analysis, "mode"), "final", "\\newif starts false");
}

/// Capabilities: termination, unknown inputs, progressive recursion. The
/// empty arm expands the undefined `\stop`, an error in the document's own
/// text, so that path is kept: the walk reads on into `\fi\def` as pdftex
/// does, leaving `\rev` as `\def `.
#[test]
fn a_walk_past_an_undefined_stop_reads_on_as_tex_does() {
    let analysis = analyze(
        r"\def\walk#1{\ifx#1\stop\else\edef\rev{\rev#1}\expandafter\walk\fi}\def\conv#1{\def\rev{}\expandafter\walk#1\stop}\ifnum\pdfuniformdeviate2=0 \conv{12}\else\conv{}\fi\def\after{x}",
    );
    // A site both paths ran records each path's text.
    let bodies: Vec<String> = (analysis.facts.defs.iter())
        .filter(|d| analysis.interner.name(d.name) == "rev")
        .flat_map(|d| crate::support::site_bodies(&analysis, d))
        .collect();
    assert!(bodies.iter().all(|b| ["", "1", "12", "\\def "].contains(&b.as_str())), "{bodies:?}");
}

#[test]
fn an_undecidable_conditional_analyzes_both_arms() {
    let analysis = analyze(r"\ifnum\pdfuniformdeviate2=0 \def\one{a}\else\def\two{b}\fi");
    let defined = names(&analysis);
    assert!(defined.contains(&"one".to_string()) && defined.contains(&"two".to_string()));
    assert!(!definition(&analysis, "one").expect("one").certain);
}

/// A name `\csname` builds around unknown digits is one control sequence
/// (tex.web § 372), read as one undelimited argument. Bug: it was taken for
/// unknown text of any length, so `#2` became unknown text and the `\relax`
/// stayed behind; pgf's `\pgfutil@ifundefined` on a point of unknown width
/// then took the "defined" arm (pgfmoduleshapes 616: missing `\endcsname`).
#[test]
fn a_name_around_unknown_digits_is_one_argument() {
    let analysis = analyze(
        r"\def\t#1#2{\ifx#1#2\else\def\wrong{}\fi}\dimen0=\pdfelapsedtime sp
          \expandafter\t\csname b\the\dimen0,1\endcsname\relax
          \expandafter\t\csname b\the\pdfelapsedtime\endcsname\relax",
    );
    assert!(definition(&analysis, "wrong").is_none(), "#2 was not the \\relax after the name");
}

/// A name that holds an unknown character is a family: the first letter of an unknown roman
/// numeral may be `i`, and `a@i` is defined as `5`, so the count read after `0` may be 5. Bug
/// (2026-11-22, digitwalk): past `limits.meaning_set` splits at one `\csname` per line, the names
/// `a@-` and `a@<unknown char>` stay one token (`one_of_spelled`). It looked the second up as
/// spelled, found it undefined and made it `\relax`, so the count was 0 on every path.
/// pgfmath's `pgfmath@operation@<unknown>@arity` became a missing number the same way.
#[test]
fn a_spelled_name_with_an_unknown_character_may_be_any_name_of_its_family() {
    // Calls that use up the `\csname`'s splits on this line, over names spelled in full.
    let warm = r"\t{-}{+}".repeat(12);
    // Summaries off: each call runs, so the last decides by its own name.
    let mut cfg = crate::support::bare();
    cfg.limits.call_summary_after = 0;
    let source = format!(
        r"\expandafter\def\csname a@i\endcsname{{5}}\def\first#1#2\end{{#1}}\count1=\pdfuniformdeviate 200
          \advance\count1 1 \edef\r{{\expandafter\first\romannumeral\count1\end}}
          \def\t#1#2{{\ifnum\pdfuniformdeviate 2=0 \edef\x{{#1}}\else\edef\x{{#2}}\fi
            \count2=0\csname a@\x\endcsname\relax \ifnum\count2=5 \gdef\yes{{}}\fi}}
          {warm}\t{{-}}{{\r}}"
    );
    let a = Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg);
    assert!(crate::support::maybe_defined(&a, "yes"), "`a@\\r` may be `a@i`, which gives 5");
}

/// A name over one unknown digit, defined and then looked up by the same text (a counter per
/// page, `\csname c@\page\endcsname`). The lookup may find the definition. Bug pinned
/// (2026-11-26, a thesis's .lof): the definition went to the name spelled with the unknown digit
/// alone, which no lookup reads; the lookup rebuilt that name as `\relax` from its ten
/// undefined candidates, certainly, so `\ifx` decided "undefined" and a count read of it
/// raised a false "Missing number". TeX finds `0` here on every value of the digit.
#[test]
fn a_name_over_an_unknown_digit_defined_then_looked_up_may_be_defined() {
    let analysis = analyze(
        r"\xdef\q{\number\pdfuniformdeviate 9}
          \expandafter\def\csname d@\q\endcsname{0}
          \expandafter\ifx\csname d@\q\endcsname\relax \gdef\undef{}\else\gdef\found{}\fi",
    );
    assert!(crate::support::maybe_defined(&analysis, "found"), "the lookup may see the definition");
}

/// A counter per page, `\ifcsname c@\page\else ... 0\fi` then `+1`, over two pages that are
/// unknown numbers. They may be the same page, so the second count may be 2. Bug pinned
/// (2026-11-26, a thesis's .lof): the second name was defined on the arm that found it undefined,
/// and the join with the other arm left it "defined as 0, or undefined". Read again, the own
/// definition won, so the other page's count was lost and the count was 1 on every path.
#[test]
fn a_count_under_one_unknown_number_may_be_the_count_under_another() {
    let analysis = analyze(
        r"\def\cnt#1{\ifcsname c@#1\endcsname\else\expandafter\xdef\csname c@#1\endcsname{0}\fi
            \expandafter\xdef\csname c@#1\endcsname{\the\numexpr\csname c@#1\endcsname+1}%
            \expandafter\xdef\expandafter\v\expandafter{\csname c@#1\endcsname}}
          \xdef\p{\number\pdfuniformdeviate 100000}\cnt\p
          \xdef\p{\number\pdfuniformdeviate 100000}\cnt\p
          \ifnum\v=2 \gdef\two{}\else\gdef\one{}\fi",
    );
    assert!(crate::support::maybe_defined(&analysis, "two"), "both pages may be one");
    assert!(crate::support::maybe_defined(&analysis, "one"), "or two pages");
}

/// Digits an earlier run wrote of a number it did not know (a page in the `.aux`, one
/// character U+100003 standing for digits) read back as a number of its own. A name built
/// from it is that number's name: what is defined under it is what a lookup finds. Bug
/// pinned (2026-11-26, a thesis's .lof): the text read back as untyped digits, every such name was
/// one family, a lookup found `\relax` or any member, and the per-page float numbers became
/// any text, which the next run typeset in the list of figures over 100+ paths.
#[test]
fn written_unknown_digits_read_back_as_a_number_whose_name_keeps_its_definition() {
    let page = char::from_u32(0x10_0003).expect("a written unknown");
    let analysis = analyze(&format!(
        r"\xdef\p{{{page}}}\expandafter\def\csname d@\p\endcsname{{5}}
          \count1=\csname d@\p\endcsname\relax \ifnum\count1=5 \gdef\five{{}}\else\gdef\other{{}}\fi"
    ));
    assert!(crate::support::defined(&analysis, "five"), "the name keeps its definition");
    assert!(!crate::support::maybe_defined(&analysis, "other"), "and nothing else");
}

/// A count per page where the page is one of two values (a join left `\pa` as `6` or `7`):
/// the first count under it is 1 on every path, as in TeX. Red (precision, a thesis's .lof): the
/// paths that split on `\pa` and each defined `c@6` or `c@7` join at the `\fi`, which keeps no
/// pairing of `\pa`'s value with the name defined; the next `\csname c@\pa` reads `c@6` as
/// "0 or undefined", so a possible "Missing number" and a count of any text follow.
#[test]
fn a_count_under_a_page_of_two_values_is_one_at_first() {
    let analysis = analyze(
        r"\def\cnt#1{\ifcsname c@#1\endcsname\else\expandafter\xdef\csname c@#1\endcsname{0}\fi
            \expandafter\xdef\csname c@#1\endcsname{\the\numexpr\csname c@#1\endcsname+1}%
            \expandafter\xdef\expandafter\v\expandafter{\csname c@#1\endcsname}}
          \ifnum\pdfuniformdeviate 2=0 \xdef\pa{6}\else\xdef\pa{7}\fi
          \cnt\pa \ifnum\v=1 \gdef\one{}\else\gdef\other{}\fi",
    );
    assert!(crate::support::defined(&analysis, "one"), "the first count is 1");
    assert!(!crate::support::maybe_defined(&analysis, "other"), "on every path");
}

/// A line of a build file a join left as "this line or none" (`LINE_OR`): the path
/// parts there, one reads the line, one reads nothing, and both go on at the next line.
/// A label defined on the line may be defined, the line after it is read on every path.
/// Bug pinned (2026-11-26, a thesis): such a line was one line of any text, so every list
/// and note reader ran unknown code over hundreds of paths.
#[test]
fn a_line_that_may_be_missing_parts_the_path_and_the_paths_meet_again() {
    let or = char::from_u32(0x10_FFF6).expect("the line choice marker");
    let analysis =
        analyze(&format!("\n\\gdef\\lab{{1}}{or}\n\\gdef\\after{{}}\n\\gdef\\one{{a}}{or}\\gdef\\one{{b}}\n"));
    assert!(crate::support::maybe_defined(&analysis, "lab"), "on the path that read the line");
    assert!(!crate::support::defined(&analysis, "lab"), "not on the other");
    assert!(crate::support::defined(&analysis, "after"), "the next line on both");
    assert!(crate::support::defined(&analysis, "one"), "either choice defines it");
}

/// A dimension whose fraction holds an unknown digit, one place as a digit walk leaves it
/// (pgfmath's `\\pgfmath@number` assembled digit by digit), reads that place as a digit: the
/// whole `1.?pt` is the dimension, nothing is left to typeset. Bug pinned (2026-11-26, a
/// tcolorbox of unknown height): the fraction ended at the unknown digit, the unit read as
/// missing, and the digit and `pt` were typeset as stray text inside the box.
#[test]
fn an_unknown_digit_in_a_fraction_is_one_of_its_places() {
    let digit = char::from_u32(0x10_FFFE).expect("the unknown digit");
    let analysis = analyze(&format!("\n\\dimen1=1.{digit}5pt\\relax\\ifdim\\dimen1<2pt \\gdef\\below{{}}\\fi"));
    assert!(crate::support::defined(&analysis, "below"), "1.?5pt is below 2pt");
    let text = &analysis.facts.text.chars;
    assert!(!text.contains('p') && !text.contains(digit), "stray text {text:?}");
}

/// `\parshape` between a paragraph and a test of `\lastskip` (every LaTeX list sets it before its
/// first `\item` runs `\addpenalty` and `\addvspace`): an assignment puts nothing on the list, so the
/// paragraph's last line is still its end and `\lastskip` is 0pt. Bug pinned: any primitive not
/// named as quiet forgot the main vertical list's tail, so each list forked 14 times there (a thesis:
/// 300 forks a run at latex.ltx `\addvspace`, `\@xaddvskip`, `\addpenalty`).
#[test]
fn an_assignment_between_a_paragraph_and_lastskip_keeps_the_list_s_end() {
    let analysis =
        analyze("Text.\\par\\parshape 1 0pt 100pt \\ifdim\\lastskip=0pt \\gdef\\zero{}\\else\\gdef\\other{}\\fi");
    assert!(crate::support::defined(&analysis, "zero"), "the list ends with the paragraph's line");
    assert!(!crate::support::maybe_defined(&analysis, "other"));
    assert_eq!(analysis.forks, 0, "forks");
}

/// A delimiter that is typed digits (`\def\inn##1#1##2##3\stop` over a printed count, as pgfmath's
/// `\pgfmath@in@{#1}{+-+0-0}` builds it) matches a digit of the text only where the number is that
/// digit. The arm that passes the first `0` knows the number is not 0, so the second `0` is no
/// choice, and the arm that matched knows it is 0. `forks` counts each arm a path takes: one choice
/// of two arms is 2. Bug pinned: a choice per `0`, and a path per length of the number read as `##2`
/// behind the second one (12 forks, so pgfmath's `int` of an interval was cut at
/// `limits.call_learn_forks` and lost its bound).
#[test]
fn a_delimiter_of_typed_digits_teaches_each_arm_its_number() {
    let analysis = analyze(
        r"\count1=\pdfuniformdeviate 1000 \edef\D{\the\count1}
\def\isin#1#2{\def\inn##1#1##2##3\stop{\ifx\isin##2\gdef\miss{}\else\gdef\hit{##2}\fi}\inn#2#1\isin\stop}
\expandafter\isin\expandafter{\D}{+-+0-0}",
    );
    const ONE_CHOICE_OF_TWO_ARMS: u64 = 2;
    assert_eq!(analysis.forks, ONE_CHOICE_OF_TWO_ARMS, "forks");
    assert!(definition(&analysis, "miss").is_some(), "a number from 1 up is not in the text");
    assert!(definition(&analysis, "hit").is_some(), "0 is");
}

/// Two arms that set a switch differently and stand before its test stay apart until the test is
/// read: it is no choice then, each arm takes its side. `forks` counts each arm a path takes.
/// Bug pinned: the arms joined behind the first `\fi`, so the switch was a second undecided
/// choice (4 forks), unpaired with what the first test taught each arm (`\ifpgfmath@in@` behind
/// `\pgfmath@in@`).
#[test]
fn arms_that_differ_in_the_command_read_next_join_behind_it() {
    let analysis = analyze(
        r"\def\yes{\let\ifhit\iftrue}\def\no{\let\ifhit\iffalse}\no
\count1=\pdfuniformdeviate 2
\def\test{\ifnum\count1=0 \yes\else\no\fi\ifhit\gdef\zero{}\else\gdef\one{}\fi}
\test",
    );
    const ONE_CHOICE_OF_TWO_ARMS: u64 = 2;
    assert_eq!(analysis.forks, ONE_CHOICE_OF_TWO_ARMS, "forks");
    assert!(definition(&analysis, "zero").is_some() && definition(&analysis, "one").is_some());
}

/// A printed fraction read digit by digit with zeros behind it as padding (pgfmath's
/// `\pgfmathreciprocal@@#1.#2#3#4#5#6#7`, l3fp's blocks): each argument is one digit whether the
/// fraction or the padding gave it, so no path parts on the fraction's length. Bug pinned: a path
/// per length (10 forks here, 40 for one reciprocal), and two unknown digits scanned as any number.
#[test]
fn digits_read_off_a_padded_fraction_part_no_path() {
    let analysis = analyze(
        r"{\catcode`p=12 \catcode`t=12 \gdef\rem#1pt{#1}}
\dimen1=\pdfuniformdeviate 65536000sp \edef\x{\expandafter\rem\the\dimen1}
\def\take#1.#2#3#4\stop{\count1=#2#3\relax \ifnum\count1<100 \else\gdef\more{}\fi \gdef\rest{#4}}
\expandafter\take\x 000\stop",
    );
    assert!(definition(&analysis, "more").is_none(), "two digits are below 100");
    assert!(definition(&analysis, "rest").is_some());
    assert_eq!(analysis.forks, 0, "forks");
}

/// A `\csname` over one unknown digit asks the same of every name it may build where those names
/// hold one meaning (a dispatch table, as pgfmath's `pgfmath@token@numeric@0` to `9`): a test of the
/// built name against `\relax` is decided and no path parts. A digit of ten values parts none, so
/// one of four values must cost no more. Pins the root of pgfmath's digit forks (2548 for one signed
/// count): `name_step` parts a path per value of a number in a small interval and
/// `scan_csname_chars` a path per name, again at every lookup of the same digit.
#[test]
fn a_name_over_a_digit_of_few_values_parts_no_more_paths_than_one_of_ten() {
    let run = |values: u32| {
        let table: String = (0..values).map(|d| format!(r"\expandafter\let\csname tok@{d}\endcsname\e ")).collect();
        analyze(&format!(
            r"\def\e{{}}{table}\def\test#1{{\expandafter\ifx\csname tok@\string#1\endcsname\relax\def\no{{}}\else\def\yes{{}}\fi}}
              \count1=\pdfuniformdeviate {values} \expandafter\test\the\count1 \expandafter\test\the\count1 \expandafter\test\the\count1"
        ))
    };
    let (few, ten) = (run(4), run(10));
    for a in [&few, &ten] {
        assert!(definition(a, "yes").is_some() && definition(a, "no").is_none(), "every name is in the table");
    }
    assert!(few.forks <= ten.forks, "{} forks for a digit of 4 values, {} for one of 10", few.forks, ten.forks);
}

/// The page lock of a glossary (`\ifcsname gls@lock@<label>@\number<page>\endcsname`, else
/// `\gdef` it), over a page that is a small interval. `\ifcsname` asks every name the page
/// spells, on one path: decided where all agree, a path per name only where they differ. Bug
/// pinned (2026-12-11, thesis 4-impl.tex:84, 9.6k forks):
/// `name_step` parted a path per value of the number at the `\ifcsname` too, every `\gls` again.
#[test]
fn a_name_over_a_number_of_few_values_is_tested_on_one_path() {
    const VALUES: u64 = 3;
    let pages = format!(r"\count1=\numexpr 3+\pdfuniformdeviate {VALUES}\relax ");
    // Every page's name defined: the test holds on each, no path parts.
    let all = analyze(&format!(
        r"{pages}\def\d#1{{\expandafter\def\csname l@a@#1\endcsname{{}}}}\d3\d4\d5
          \ifcsname l@a@\number\count1\endcsname\def\yes{{}}\else\def\no{{}}\fi"
    ));
    assert_eq!(all.forks, 0, "every name agrees");
    assert!(definition(&all, "yes").is_some() && definition(&all, "no").is_none());
    // One page's name defined: either answer, never a certain one.
    let one = analyze(&format!(
        r"{pages}\expandafter\def\csname l@a@4\endcsname{{}}
          \ifcsname l@a@\number\count1\endcsname\gdef\yes{{}}\else\gdef\no{{}}\fi"
    ));
    assert!(crate::support::maybe_defined(&one, "yes") && crate::support::maybe_defined(&one, "no"));
    // Locks of three labels: each may have locked any page, and page 4's lock may be there or not.
    let lock = r"\def\lock#1{\ifcsname l@#1@\number\count1\endcsname\else
        \expandafter\gdef\csname l@#1@\number\count1\endcsname{}\fi}";
    let locks = analyze(&format!(
        r"{pages}{lock}\lock{{a}}\lock{{b}}\lock{{c}}\ifcsname l@a@4\endcsname\gdef\yes{{}}\else\gdef\no{{}}\fi"
    ));
    for page in 3..=5 {
        assert!(crate::support::maybe_defined(&locks, &format!("l@c@{page}")), "page {page} may be locked");
    }
    assert!(crate::support::maybe_defined(&locks, "yes") && crate::support::maybe_defined(&locks, "no"));
}

/// Definitions through names over a number of few values, more on one line than a site may
/// split for (`limits.meaning_set`). Whatever the splits leave, the last label's name for one
/// page is neither certainly defined nor certainly not. Pins the soundness of a cap on those
/// splits (tried 2026-12-11: names kept one of several past it).
#[test]
fn names_over_a_number_past_the_site_splits_are_each_maybe_defined() {
    let labels: Vec<char> = ('a'..='p').collect();
    let defs: String =
        labels.iter().map(|l| format!(r"\expandafter\gdef\csname m@{l}@\number\count1\endcsname{{}}")).collect();
    let last = labels.last().expect("a label");
    let a = analyze(&format!(
        r"\count1=\numexpr 3+\pdfuniformdeviate 3\relax {defs}
          \ifcsname m@{last}@4\endcsname\gdef\yes{{}}\else\gdef\no{{}}\fi"
    ));
    assert!(crate::support::maybe_defined(&a, "yes") && crate::support::maybe_defined(&a, "no"));
}

#[test]
fn csname_builds_a_control_sequence() {
    let analysis = analyze(r"\expandafter\def\csname myname\endcsname{body}");
    assert!(names(&analysis).iter().any(|n| n == "myname"));
}

#[test]
fn newcommand_signature_survives() {
    let analysis = analyze_kernel(r"\newcommand{\qcite}[2][see]{#1:#2}");
    let definition = definition(&analysis, "qcite").expect("qcite");
    let spec = query::signature(&analysis, definition.name, definition.mac.as_ref().unwrap()).expect("signature");
    assert_eq!(spec.raw, "O{see}m");
}

#[test]
fn document_command_signature_is_parsed() {
    if !crate::support::kernel_has("\\NewDocumentCommand") {
        return;
    }
    let analysis = analyze_kernel(r"\NewDocumentCommand\qx{s O{d} m}{#3}");
    let definition = definition(&analysis, "qx").expect("qx");
    let spec = query::signature(&analysis, definition.name, definition.mac.as_ref().unwrap()).expect("signature");
    assert_eq!(spec.items.len(), 3);
}

#[test]
fn environments_define_both_halves() {
    let analysis = analyze_kernel(r"\newenvironment{qbox}[1][plain]{begin #1}{end}");
    let defined = names(&analysis);
    assert!(defined.contains(&"qbox".to_string()) && defined.contains(&"endqbox".to_string()));
    assert_eq!(definition(&analysis, "qbox").map(|d| d.tag), Some("environment"));
}

#[test]
fn counters_and_lengths_hold_values() {
    let analysis = analyze_kernel(r"\newcounter{n}\addtocounter{n}{4}\newlength{\w}\setlength{\w}{1in}");
    assert_eq!(definition(&analysis, "c@n").map(|d| d.tag), Some("counter"));
    assert_eq!(definition(&analysis, "w").map(|d| d.tag), Some("length"));
}

#[test]
fn labels_and_references_are_recorded() {
    let analysis = analyze_kernel(r"\section{One}\label{sec:one}See \ref{sec:one} and \ref{missing}.");
    let labels: Vec<&str> =
        analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Label).map(|o| o.key.as_str()).collect();
    assert_eq!(labels, ["sec:one"]);
    let lints = satex::linter::lint(&analysis);
    assert!(lints.iter().any(|l| l["code"] == "undefined-reference"));
}

#[test]
fn recursion_is_found() {
    let analysis =
        analyze_kernel(r"\newcommand{\qloop}[1]{#1\qloop{#1}}\newcommand{\ping}{\pong}\newcommand{\pong}{\ping}");
    let found = query::run(&analysis, Query::Recursion, &Filter::Always);
    let names: Vec<&str> = found.iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"\\qloop"));
    assert!(names.contains(&"\\ping") && names.contains(&"\\pong"));
}

#[test]
fn recursion_terminates_without_exhausting_the_budget() {
    let analysis = analyze(r"\def\spin{\spin}\spin");
    assert!(!analysis.exhausted, "the recursion guard fires before the token budget");
}

#[test]
fn undefined_control_sequences_are_reported() {
    let analysis = analyze(r"\thisdoesnotexist");
    assert!(
        analysis
            .facts
            .expansions
            .iter()
            .any(|e| e.meaning == MeaningKind::Undefined && analysis.interner.name(e.name) == "thisdoesnotexist")
    );
}

/// A name one arm of an undecided conditional leaves undefined (`\let` to
/// `\undefined`, or defined on the other arm only) is "Undefined control
/// sequence" where it runs on that arm's runs (pdftex, seeds 1 and 3). The
/// join keeps the defined meaning and the undefined one: a use is a possible
/// error, a warning; a test that asks first (`\ifx`, `\ifdefined`) parts the
/// arms and finds nothing. Bug pinned: the join ran the name with its defined
/// meaning and reported nothing.
#[test]
fn a_name_undefined_on_one_arm_is_a_possible_error_where_it_runs() {
    let undefined = |source: &str| -> Vec<String> {
        let lints = satex::linter::lint(&analyze(source));
        let found = lints.iter().filter(|l| l["code"] == "undefined-control-sequence");
        found.map(|l| l["severity"].as_str().unwrap_or_default().to_string()).collect()
    };
    let arms = [r"\let\x\relax\else\let\x\undefined", r"\def\x{a}"];
    for arm in arms {
        let split = format!(r"\ifnum\pdfuniformdeviate2=0 {arm}\fi");
        assert_eq!(undefined(&format!(r"{split} \x")), ["warning"], "{arm}");
        assert_eq!(
            undefined(&format!(r"{split} \ifx\x\undefined\else\x\fi \ifdefined\x\x\fi \ifcsname x\endcsname\x\fi")),
            Vec::<String>::new()
        );
    }
}

#[test]
fn catcode_changes_take_effect_immediately() {
    let analysis = analyze("\\catcode`\\@=11 \\def\\a@b{x}");
    assert!(names(&analysis).contains(&"a@b".to_string()));
}

#[test]
fn expl_syntax_makes_colon_and_underscore_letters() {
    let analysis = analyze_kernel(r"\ExplSyntaxOn \cs_new:Npn \my_fn:n #1 { #1 } \ExplSyntaxOff");
    assert!(names(&analysis).contains(&"my_fn:n".to_string()));
}

#[test]
fn package_options_run_their_code() {
    // The kernel's own `\DeclareOption` and `\ProcessOptions` (clsguide
    // § 4.5): only the option the document passed runs.
    let directory = crate::support::tmp_root().join(format!("satex-options-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("qopts.sty"),
        "\\DeclareOption{draft}{\\def\\qmode{draft}}\\DeclareOption{final}{\\def\\qfinal{final}}\\ProcessOptions\\relax\n",
    )
    .unwrap();
    let source = "\\documentclass{article}\n\\usepackage[draft]{qopts}\n\\begin{document}\n\\end{document}\n";
    let document = directory.join("doc.tex");
    std::fs::write(&document, source).unwrap();
    let cfg = Config { load: Load { packages: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(source, Some(&document), &cfg);
    assert_eq!(body(&analysis, "qmode"), "draft");
    assert!(definition(&analysis, "qfinal").is_none(), "final was not passed");
    assert_eq!(definition(&analysis, "ds@draft").map(|d| d.tag), Some("option"));
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn filters_select_records() {
    let analysis = analyze_kernel(r"\newif\ifa \newcommand{\qq}{x}");
    let switches = query::run(&analysis, Query::Definitions, &Filter::parse("tag=switch").unwrap());
    assert!(!switches.is_empty());
    assert!(switches.iter().all(|r| r["tag"] == "switch"));

    let combined = Filter::parse(r"tag=macro and name~^\\qq$").unwrap();
    let macros = query::run(&analysis, Query::Definitions, &combined);
    assert_eq!(macros.len(), 1);

    let negated = Filter::parse("not tag=switch").unwrap();
    assert!(query::run(&analysis, Query::Definitions, &negated).iter().all(|r| r["tag"] != "switch"));
}

#[test]
fn filter_errors_are_reported() {
    assert!(Filter::parse("tag").is_err());
    assert!(Filter::parse("tag=(").is_err());
}

#[test]
fn a_global_definition_is_a_side_effect_of_the_expansion() {
    use satex::analysis::graph::EdgeKind;
    let analysis = analyze(r"\def\setup{\gdef\later{x}}\setup");
    let effects = analysis
        .graph
        .vertices
        .iter()
        .enumerate()
        .filter(|(id, _)| {
            analysis
                .graph
                .outgoing(satex::engine::env::NodeId::at(*id))
                .iter()
                .any(|(_, kind)| kind.intersects(EdgeKind::SIDE_EFFECT_ON_CALL))
        })
        .map(|(_, vertex)| analysis.interner.name(vertex.name).to_string())
        .collect::<Vec<_>>();
    assert!(effects.contains(&"later".to_string()), "got {effects:?}");
}

#[test]
fn dependency_graph_links_a_call_to_its_definition() {
    use satex::analysis::graph::{EdgeKind, VertexTag};
    let analysis = analyze_kernel(r"\newcommand{\greet}{hi}\greet");
    let call = analysis
        .graph
        .vertices
        .iter()
        .position(|v| v.tag == VertexTag::MacroCall && analysis.interner.name(v.name) == "greet")
        .expect("a call vertex");
    let edges = analysis.graph.outgoing(satex::engine::env::NodeId::at(call));
    assert!(edges.iter().any(|(_, kind)| kind.intersects(EdgeKind::READS)));
}

/// After an edit the language server carries the last run's scope rows over (`carry_scope`),
/// those of definitions the class made outside the project's files among them. Pins: those
/// rows were built anew after every edit (5 s per edit on the site's thesis example, which
/// the playground asks after each run); carried, they must equal a fresh run's in all the run
/// decides. Flaky before: the manuals index, written by another test meanwhile, changed descriptions.
#[test]
fn scope_carried_over_an_edit_equals_a_fresh_runs() {
    let text = |word: &str| {
        format!(
            "\\documentclass{{article}}\n\\newcommand{{\\greet}}{{{word}}}\n\\begin{{document}}\n\\greet\n\\end{{document}}\n"
        )
    };
    let before = analyze_kernel(&text("hi"));
    let _ = query::scope(&before, None, true);
    let after = analyze_kernel(&text("ho"));
    query::carry_scope(&before, &after);
    // What a row says of a name's documentation comes from the manuals index, a shared cache another
    // test may write meanwhile: not the run's, so not compared.
    let run_part = |rows: Vec<satex::queries::query::Record>| -> Vec<_> {
        rows.into_iter()
            .map(|mut r| {
                for k in ["does", "does_from", "doc", "manual", "tried", "via"] {
                    r.remove(k);
                }
                r
            })
            .collect()
    };
    assert_eq!(
        run_part(query::scope(&after, None, true)),
        run_part(query::scope(&analyze_kernel(&text("ho")), None, true))
    );
}

#[test]
fn scope_respects_position() {
    let analysis = analyze_kernel("\\newcommand{\\early}{1}\n\\newcommand{\\late}{2}\n");
    let visible = query::scope(&analysis, Some((analysis.main_file, 2, 1)), false);
    let names: Vec<&str> = visible.iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"\\early"));
    assert!(!names.contains(&"\\late"));
}

/// What the kernel defines while the document runs (`\usepackage` made an
/// error at `\begin{document}`) holds from where the run did it on.
#[test]
fn scope_orders_the_kernels_own_definitions_by_the_run() {
    let analysis = analyze_kernel("\\documentclass{article}\n\\usepa\n\\begin{document}\nx\n\\end{document}\n");
    let rows = |at| query::scope(&analysis, at, false);
    let usepackage = |rows: Vec<satex::queries::query::Record>| rows.into_iter().find(|r| r["name"] == "\\usepackage");
    let preamble = usepackage(rows(Some((analysis.main_file, 2, 6)))).expect("\\usepackage in the preamble");
    assert_ne!(usepackage(rows(None)).map(|r| r["line"].clone()), Some(preamble["line"].clone()));
}

#[test]
fn scope_has_one_row_per_name_the_meaning_in_force() {
    // Redefined once: the meaning at the end of the run is in force, and it
    // is the only row `\foo` gets, not one per definition.
    let analysis = analyze_kernel("\\newcommand{\\foo}{1}\\renewcommand{\\foo}{2}\n");
    let visible = query::scope(&analysis, None, false);
    let matches: Vec<_> = visible.iter().filter(|r| r["name"] == "\\foo").collect();
    assert_eq!(matches.len(), 1, "rows for \\foo: {matches:?}");
    assert_eq!(matches[0]["effective"], "\\foo");
}

#[test]
fn scope_never_shows_an_empty_or_unprintable_name() {
    let analysis = analyze_kernel("\\relax\n");
    let visible = query::scope(&analysis, None, false);
    assert!(!visible.is_empty());
    for record in &visible {
        let name = record["name"].as_str().expect("name is a string");
        // one `\` is the escape: `\\` (the forced line break) is the name `\`, not an empty one
        assert!(!name.strip_prefix('\\').unwrap_or(name).is_empty(), "empty name: {record:?}");
        assert!(name.chars().all(|c| !c.is_control()), "unprintable name: {name:?}");
    }
}

#[test]
fn scope_puts_the_document_before_the_kernel() {
    let analysis = analyze_kernel("\\newcommand{\\myown}{1}\n");
    let visible = query::scope(&analysis, None, false);
    let document = visible.iter().position(|r| r["name"] == "\\myown").expect("\\myown in scope");
    let kernel = visible.iter().position(|r| r["package"] == "kernel").expect("a kernel name in scope");
    assert!(document < kernel, "document definitions should sort before the kernel");
    assert_eq!(visible[document]["package"], "document");
}

#[test]
fn scope_hides_internal_names_unless_all() {
    let analysis =
        analyze_kernel("\\makeatletter\\newcommand{\\my@internal}{1}\\makeatother\\newcommand{\\myvisible}{2}\n");
    let hidden = query::scope(&analysis, None, false);
    assert!(!hidden.iter().any(|r| r["name"] == "\\my@internal"));
    assert!(hidden.iter().any(|r| r["name"] == "\\myvisible"));

    let shown = query::scope(&analysis, None, true);
    assert!(shown.iter().any(|r| r["name"] == "\\my@internal"));
}

#[test]
fn expl3_functions_carry_their_arity_in_the_signature() {
    use satex::engine::tex::expl3_arity;
    assert_eq!(expl3_arity("tl_set:Nn"), Some(2));
    assert_eq!(expl3_arity("seq_map_inline:Nn"), Some(2));
    assert_eq!(expl3_arity("cs_new:Npn"), None, "a parameter text has no fixed shape");
    assert_eq!(expl3_arity("group_begin:"), Some(0));
    assert_eq!(expl3_arity("newcommand"), None);
    assert_eq!(expl3_arity("foo:bar"), None);
}

#[test]
fn an_unmodeled_expl3_function_consumes_its_arguments() {
    let analysis = analyze(r"\ExplSyntaxOn \seq_map_inline:Nn \l_tmpa_seq { #1 } \def\after{here} \ExplSyntaxOff");
    assert_eq!(body(&analysis, "after"), "here", "the call did not swallow what follows it");
    assert!(
        !analysis
            .facts
            .expansions
            .iter()
            .any(|e| e.meaning == MeaningKind::Undefined && analysis.interner.name(e.name) == "seq_map_inline:Nn"),
        "an expl3 kernel function is not an undefined control sequence"
    );
}

#[test]
fn expl3_variants_are_generated() {
    let analysis = analyze_kernel(
        r"\ExplSyntaxOn \cs_new:Npn \my_do:nn #1#2 { #1#2 } \cs_generate_variant:Nn \my_do:nn { Vn , cn } \ExplSyntaxOff",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"my_do:Vn".to_string()));
    assert!(defined.contains(&"my_do:cn".to_string()));
}

#[test]
fn plain_tex_primitives_are_known() {
    let analysis = analyze(r"\hbox{x}\penalty100\relax");
    assert!(
        !analysis.facts.expansions.iter().any(|e| e.meaning == MeaningKind::Undefined),
        "plain TeX primitives are not undefined"
    );
}

#[test]
fn dimensions_use_scaled_points() {
    use satex::engine::value::{UNIT, parse_dimen};
    assert_eq!(parse_dimen("1pt"), Some(UNIT));
    assert_eq!(parse_dimen("1in"), Some(4_736_286));
    assert_eq!(parse_dimen("1bp"), Some(65_781));
}

#[test]
fn a_file_that_ends_mid_construct_does_not_eat_its_parent() {
    // `\def` with no body: the reader must stop at the end of the token list,
    // not run on into whatever follows.
    let analysis = analyze(r"\def\broken");
    assert!(!analysis.exhausted);
}

#[test]
fn a_decimal_dimension_is_rounded_before_the_unit_is_applied() {
    use satex::engine::value::parse_dimen;
    assert_eq!(parse_dimen("0.1pt"), Some(6554), "6553.6sp rounds away from zero");
    assert_eq!(parse_dimen("1in"), Some(4_736_286), "4736286.72sp truncates");
}

#[test]
fn expl_syntax_suppresses_the_end_of_line() {
    let analysis = analyze_kernel("\\ExplSyntaxOn\n\n\\cs_new:Npn \\a: { x }\n\n\\ExplSyntaxOff");
    assert!(
        !analysis.facts.expansions.iter().any(|e| analysis.interner.name(e.name) == "par"),
        "a blank line inside expl3 syntax makes no \\par"
    );
}

#[test]
fn etex_expressions_respect_precedence() {
    use satex::engine::value::eval_expr;
    assert_eq!(eval_expr("1+2*3", false), Some(7));
    assert_eq!(eval_expr("(1+2)*3", false), Some(9));
    assert_eq!(eval_expr("-5", false), Some(-5));
    assert_eq!(eval_expr("7/2", false), Some(4), "ties away from zero");
}

#[test]
fn document_commands_take_the_full_argument_specification() {
    if !crate::support::kernel_has("\\NewDocumentCommand") {
        return;
    }
    // pdflatex refuses `!` before a leading optional argument.
    let analysis = analyze_kernel(r"\NewDocumentCommand\qx{s o >{\TrimSpaces}m +m}{#4}");
    let definition = definition(&analysis, "qx").expect("qx");
    let spec = query::signature(&analysis, definition.name, definition.mac.as_ref().unwrap()).expect("signature");
    assert_eq!(spec.items.len(), 4);
}

fn sliced(analysis: &Analysis, names: &[&str], forward: bool) -> Vec<String> {
    let criteria: Vec<String> = names.iter().map(|n| n.to_string()).collect();
    let direction =
        if forward { satex::queries::query::Direction::Forward } else { satex::queries::query::Direction::Backward };
    query::slice(analysis, &criteria, None, direction)
        .into_iter()
        .map(|record| record["name"].as_str().unwrap_or_default().to_string())
        .collect()
}

#[test]
fn a_backward_slice_reaches_what_the_body_uses() {
    let analysis = analyze(r"\def\helper{H}\def\unused{U}\def\foo{\helper}\foo\unused");
    let names = sliced(&analysis, &["\\foo"], false);
    assert!(names.contains(&"\\helper".to_string()), "got {names:?}");
    assert!(!names.contains(&"\\unused".to_string()), "got {names:?}");
}

#[test]
fn a_forward_slice_is_the_transpose_of_the_backward_one() {
    let analysis = analyze(r"\def\helper{H}\def\foo{\helper}\foo");
    let backward = sliced(&analysis, &["\\foo"], false);
    let forward = sliced(&analysis, &["\\helper"], true);
    assert!(forward.contains(&"\\foo".to_string()), "got {forward:?}");
    assert!(backward.contains(&"\\helper".to_string()), "got {backward:?}");
}

#[test]
fn a_slice_follows_control_dependencies() {
    // a random number cannot be decided, so both outcomes are
    // analyzed and the guard governs them.
    let analysis = analyze(r"\def\a{1} \ifnum\pdfuniformdeviate2=0 \def\a{2}\fi \a");
    let names = sliced(&analysis, &["\\a"], false);
    assert!(names.contains(&"\\ifnum".to_string()), "the guard is part of the slice: {names:?}");
}

#[test]
fn a_conditional_without_an_else_keeps_the_earlier_definition() {
    let analysis = analyze("\\def\\a{1}\n\\ifnum\\pdfuniformdeviate2=0 \\def\\a{2}\\fi\n\\a\n");
    let definitions: Vec<u32> =
        analysis.facts.defs.iter().filter(|d| analysis.interner.name(d.name) == "a").map(|d| d.span.line).collect();
    assert_eq!(definitions, vec![1, 2], "the conditional definition does not replace the first");
    let names = sliced(&analysis, &["\\a"], false);
    assert!(names.contains(&"\\ifnum".to_string()), "got {names:?}");
}

#[test]
fn a_label_key_can_be_a_slicing_criterion() {
    let analysis = analyze_kernel("\\section{Intro}\n\\label{fig:one}\nSee \\ref{fig:one}.\n");
    let names = sliced(&analysis, &["fig:one"], false);
    assert_eq!(names.iter().filter(|n| *n == "fig:one").count(), 2, "label and reference: {names:?}");
}

#[test]
fn the_summary_states_what_the_input_is() {
    let analysis = analyze_kernel("\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n");
    let identity = query::identity(&analysis);
    assert_eq!(identity.kind, "LaTeX2e document");
    assert_eq!(identity.engine, "pdflatex");
    let fragment = analyze("\\def\\a{1}\\a\n");
    assert_eq!(query::identity(&fragment).kind, "TeX input");
}

#[test]
fn the_load_tree_carries_the_path_of_every_file() {
    let dir = crate::support::tmp_root().join("satex-load-tree-test");
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(dir.join("part.tex"), "\\def\\b{2}\n").unwrap();
    let main = dir.join("main.tex");
    std::fs::write(&main, format!("{PRELUDE}\\input{{part}}\n")).unwrap();
    let cfg = Config {
        load: Load { packages: false, classes: false, format: false, ..Default::default() },
        texmf: Texmf { kpsewhich: false, ..Default::default() },
        ..crate::support::config()
    };
    let source = std::fs::read_to_string(&main).unwrap();
    let analysis = Machine::analyze(&source, Some(&main), &cfg);
    let root = query::summary(&analysis);
    assert!(root.path.ends_with("main.tex"), "got {:?}", root.path);
    let part = root.children.first().expect("the input is a child of the main file");
    assert_eq!(part.status, "read");
    assert!(part.path.ends_with("part.tex"), "got {:?}", part.path);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_skip_begun_in_another_file_skips_on_as_tex_does() {
    // TeX skips `\opener`'s `\iffalse` on through main.tex to its `\else`.
    // With no gap before it satex knows the skip is TeX's own, the way
    // versions.sty and comment.sty skip the document's text on purpose, and
    // follows only that path (SEMANTICS.md § 14).
    let dir = crate::support::tmp_root().join(format!("satex-skip-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(dir.join("opener.tex"), "\\def\\opener{\\iffalse}\n").unwrap();
    let main = dir.join("main.tex");
    std::fs::write(
        &main,
        format!("{PRELUDE}\\input opener \\opener\\def\\a{{}}\\else\\def\\b{{}}\\fi\\def\\after{{}}\n"),
    )
    .unwrap();
    let cfg = Config {
        load: Load { packages: false, classes: false, format: false, ..Default::default() },
        texmf: Texmf { kpsewhich: false, ..Default::default() },
        ..crate::support::config()
    };
    let source = std::fs::read_to_string(&main).unwrap();
    let analysis = Machine::analyze(&source, Some(&main), &cfg);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(definition(&analysis, "a").is_none(), "the skipped text defines nothing");
    assert!(definition(&analysis, "b").expect("the false text").certain);
    assert!(definition(&analysis, "after").expect("after the conditional").certain);
    assert!(diagnosed(&analysis, "conditional-crosses-file").is_empty());
}

/// A plain run of `source` as `doc/main.tex`, with `files` in `lib/`, a
/// library outside the project.
fn analyze_with_library(tag: &str, files: &[(&str, &str)], source: &str) -> Analysis {
    let root =
        crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-{tag}-{}", std::process::id())));
    let (lib, doc) = (root.join("lib"), root.join("doc"));
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::create_dir_all(&doc).unwrap();
    for (name, text) in files {
        std::fs::write(lib.join(name), text).unwrap();
    }
    let main = doc.join("main.tex");
    std::fs::write(&main, source).unwrap();
    let cfg = Config {
        load: Load { packages: false, classes: false, format: false, ..Default::default() },
        texmf: Texmf { kpsewhich: false, ..Default::default() },
        ..crate::support::config()
    };
    let analysis = Machine::analyze(source, Some(&main), &cfg);
    let _ = std::fs::remove_dir_all(&root);
    analysis
}

/// Whether a skip is sure is told per open conditional: a recursive call
/// running the same `\ifnum` after an approximation leaves the outer one,
/// whose test came before it, unsure, so its skip into the document is
/// said to cross.
#[test]
fn a_recursive_conditional_leaves_the_outer_skip_unsure() {
    let source = format!(
        "{PRELUDE}\\input ../lib/r \\r{{1}}{{\\lccode\\pdfuniformdeviate 200=65 \\r{{0}}{{}}\\fi}}\\def\\a{{}}\\fi\\def\\after{{}}\n"
    );
    let analysis =
        analyze_with_library("recursive-skip", &[("r.tex", "\\def\\r#1#2{\\ifnum#1>0 #2\\else}\n")], &source);
    let crossed = diagnosed(&analysis, "conditional-crosses-file");
    assert!(!crossed.is_empty(), "{:?}", analysis.facts.diagnostics.iter().map(|d| d.code).collect::<Vec<_>>());
}

#[test]
fn a_terminal_read_in_nonstop_mode_ends_the_job() {
    // tex.web § 484: `*** (cannot \read from terminal in nonstop modes)`.
    let analysis = analyze(r"\nonstopmode\read-1 to\x \def\after{}");
    assert_eq!(diagnosed(&analysis, "terminal-read-fatal").len(), 1);
    assert!(definition(&analysis, "after").is_none());
    let analysis = analyze(r"\errorstopmode\read-1 to\x \def\after{}");
    assert!(definition(&analysis, "after").is_some());
}

/// A fatal error is a certain finding: TeX ends the job at a terminal read
/// in nonstop mode (tex.web § 484), in every run. On one arm of an undecided
/// conditional it is a possible one. Bug pinned: the stop was only a
/// diagnostic row, and the linter reported nothing about a run that it
/// said reached its end.
#[test]
fn a_fatal_terminal_read_is_a_certain_error_and_on_an_arm_a_possible_one() {
    let fatal = |source: &str| {
        let found = problems(&analyze(source));
        found.into_iter().filter(|p| p.4.contains("cannot \\read from terminal")).map(|p| p.1).collect::<Vec<_>>()
    };
    assert_eq!(fatal("\\nonstopmode\\read-1 to\\x\n"), ["error"]);
    assert_eq!(fatal("\\nonstopmode\\ifnum\\pdfuniformdeviate2=0 \\read-1 to\\x \\fi\n"), ["warning"]);
}

#[test]
fn a_literal_parameter_character_is_shown_doubled() {
    let analysis = analyze(r"\def\outer#1{\def\inner##1{[#1|##1]}}");
    assert_eq!(body(&analysis, "outer"), r"\def \inner ##1{[#1|##1]}");
    let nested = analyze(r"\def\nest#1{\def\mid##1{\def\deep####1{(#1,##1,####1)}}}");
    assert_eq!(body(&nested, "nest"), r"\def \mid ##1{\def \deep ####1{(#1,##1,####1)}}");
}

#[test]
fn edef_runs_the_gullet_primitives() {
    let analysis =
        analyze(r"\def\body{zz}\edef\a{\csname body\endcsname}\edef\b{\romannumeral 2024}\edef\c{\the\catcode`\~}");
    assert_eq!(body(&analysis, "a"), "zz");
    assert_eq!(body(&analysis, "b"), "mmxxiv");
    // IniTeX's `~` is other, not active (tex.web § 232; pdftex -ini -etex agrees).
    assert_eq!(body(&analysis, "c"), "12");
}

#[test]
fn let_takes_the_space_after_one_optional_space() {
    let analysis =
        analyze("\\def\\:{\\let\\spce= } \\: \\ifx\\spce\\relax\\def\\seen{relax}\\else\\def\\seen{space}\\fi");
    assert_eq!(body(&analysis, "seen"), "space");
}

#[test]
fn ifcat_sees_through_noexpand() {
    let analysis =
        analyze(r"\def\test#1{\ifcat\noexpand~\noexpand#1\def\seen{active}\else\def\seen{control}\fi}\test\relax");
    assert_eq!(body(&analysis, "seen"), "control");
}

#[test]
fn an_implicit_brace_opens_and_closes_a_group() {
    // tex.web § 1063: a control sequence whose meaning is a begin-group or
    // end-group character acts exactly like the character.
    let analysis = analyze(r"\let\ob={ \let\cb=} \ob\def\w{1}\cb\def\after{2}");
    assert_eq!(depth_of(&analysis, "w"), Some(1));
    assert_eq!(depth_of(&analysis, "after"), Some(0));
}

#[test]
fn bgroup_and_egroup_are_a_group() {
    // plain.tex: `\let\bgroup={ \let\egroup=}`.
    let analysis = analyze(r"\let\bgroup={ \let\egroup=} \bgroup\def\d{1}\egroup");
    assert_eq!(depth_of(&analysis, "d"), Some(1));
}

#[test]
fn math_shift_opens_a_group() {
    // tex.web § 1145: `init_math` pushes a `math_shift_group`.  IniTeX's `$`
    // is other (§ 232), so this test sets it to math shift itself.
    let analysis = analyze(r"\catcode`\$=3 $\def\e{1}$\def\after{2}");
    assert_eq!(depth_of(&analysis, "e"), Some(1));
    assert_eq!(depth_of(&analysis, "after"), Some(0));
}

#[test]
fn display_math_is_one_group() {
    // tex.web § 1145 reads the second `$` when display math starts and
    // § 1197 asks for it again at the end, so `$$…$$` is a single group.
    // IniTeX's `$` is other (§ 232), so this test sets it to math shift itself.
    let analysis = analyze(r"\catcode`\$=3 $$\def\dd{1}$$\def\after{2}");
    assert_eq!(depth_of(&analysis, "dd"), Some(1));
    assert_eq!(depth_of(&analysis, "after"), Some(0));
}

#[test]
fn aftergroup_reinserts_its_tokens_when_the_group_ends() {
    // tex.web § 326 saves the token; § 282 puts the saved tokens back in the
    // order they were given.
    let analysis = analyze(r"\begingroup\aftergroup\gdef\aftergroup\tt\aftergroup{\aftergroup2\aftergroup}\endgroup");
    assert_eq!(body(&analysis, "tt"), "2");
    assert!(definition(&analysis, "tt").is_some_and(|d| d.global));
}

#[test]
fn a_closer_of_the_wrong_kind_is_reported() {
    // tex.web § 269 keeps the group kind, § 1069 complains about a `}` that
    // meets a `\begingroup` group and § 1064 about the other way round: it
    // inserts the `}` and reads the `\endgroup` again, now at the bottom
    // level. `tex` says both: "Missing } inserted", "Extra \endgroup".
    let simple = analyze(r"{\endgroup");
    assert_eq!(diagnosed(&simple, "mismatched-group").len(), 2, "\\endgroup cannot close `{{`");
    let semi = analyze(r"\begingroup}");
    assert_eq!(diagnosed(&semi, "mismatched-group").len(), 1, "`}}` cannot close \\begingroup");
    let matched = analyze(r"{\def\a{1}}\begingroup\def\b{2}\endgroup");
    assert!(diagnosed(&matched, "mismatched-group").is_empty(), "matched closers are quiet");
}

#[test]
fn a_file_that_ends_inside_a_group_is_reported() {
    // tex.web § 1335 reports the groups still open when the input ends.
    let analysis = analyze(r"{\def\z{1}");
    let reported = diagnosed(&analysis, "unbalanced-file");
    assert_eq!(reported.len(), 1);
    assert!(reported[0].contains("at level 1. Opened by { at"), "{}", reported[0]);
    assert!(diagnosed(&analyze(r"{\def\z{1}}"), "unbalanced-file").is_empty());
}

#[test]
fn endinput_ends_the_file_and_not_the_expansion() {
    // tex.web § 362 sets `force_eof` for the file being read; the token list
    // that contained the `\endinput` runs to its end first (tex.web § 360).
    let analysis = analyze("\\def\\stop{\\endinput\\def\\reached{1}}\\stop\n\\def\\after{2}");
    assert_eq!(body(&analysis, "reached"), "1");
    assert!(definition(&analysis, "after").is_none(), "the file ended");
}

#[test]
fn csname_stops_at_a_token_it_cannot_expand() {
    // tex.web § 372: the scan ends at the first token expansion cannot
    // remove, and the missing `\endcsname` is inserted there.
    let analysis = analyze(r"\expandafter\def\csname name\relax{body}\def\after{2}");
    assert_eq!(body(&analysis, "after"), "2", "the scan did not eat the rest of the file");
}

#[test]
fn a_helper_used_again_further_down_is_not_a_loop() {
    // The per-site bound exists for loops, which repeat without reading
    // anything new; a helper called once per source line makes progress
    // every time and must keep expanding.
    let mut source = String::from(r"\def\helper#1{\expandafter\def\csname n#1\endcsname{#1}}");
    for i in 0..64 {
        source.push_str(&format!("\\helper{{{i}}}"));
    }
    let analysis = analyze(&source);
    assert!(definition(&analysis, "n63").is_some(), "the 64th call still expanded");
}

#[test]
fn a_false_arm_is_skipped_without_being_read() {
    let analysis = analyze(r"\iffalse\def\no{1}\else\def\yes{2}\fi");
    assert!(definition(&analysis, "yes").is_some());
    assert!(definition(&analysis, "no").is_none());
}

#[test]
fn ifcase_takes_the_numbered_arm() {
    let analysis = analyze(r"\ifcase 2 \def\a{}\or\def\b{}\or\def\c{}\else\def\d{}\fi");
    assert_eq!(names(&analysis), vec!["c".to_string()]);
}

#[test]
fn an_ifcase_skips_past_the_conditionals_its_selector_left_open() {
    // tex.web § 509: the number scan leaves three conditionals open, and
    // their `\fi` pops one each while the skip to the third `\or` goes on.
    // expl3's `\__fp_sanitize:Nw` is written exactly this way.
    let analysis = analyze(
        r"\ifcase\ifnum1>2 1\else\ifnum1>2 2\else\ifx AA3 \fi\fi\fi0 \def\zero{}\or\def\one{}\or\def\two{}\or\def\three{}\else\def\other{}\fi",
    );
    assert_eq!(names(&analysis), vec!["three".to_string()]);
}

#[test]
fn a_switch_asked_about_governs_both_arms() {
    // `satex controls \ifdraft` makes that one switch undecidable, which is
    // what lets the reached-through-\csname arm be recorded as well.
    let cfg = Config {
        load: Load { packages: false, classes: false, inputs: false, ..Default::default() },
        opaque_conditionals: vec!["ifdraft".into()],
        ..crate::support::config()
    };
    let analysis = Machine::analyze(r"\newif\ifdraft\csname ifdraft\endcsname\def\a{}\else\def\b{}\fi", None, &cfg);
    let defined = names(&analysis);
    assert!(defined.iter().any(|n| n == "a"), "then arm: {defined:?}");
    assert!(defined.iter().any(|n| n == "b"), "else arm: {defined:?}");
    let governed = query::controls(&analysis, "ifdraft");
    let macros: Vec<_> = governed.iter().filter(|r| r["tag"] == "macro").collect();
    assert_eq!(macros.len(), 2, "both arms are recorded: {governed:?}");
}

/// A switch is asked about by its stem (`draft` for `\\ifdraft`) or by
/// the option that sets it, whose handler `\\ProcessOptions` has let to
/// `\\relax` by then: each answers what `\\ifmy@draft` governs.
#[test]
fn a_switch_is_asked_about_by_its_stem_or_its_option() {
    let source = r"\catcode`\@=11 \newif\ifmy@draft \def\ds@draft{\my@drafttrue}\let\ds@draft\relax
\ifmy@draft\def\a{}\else\def\b{}\fi";
    for asked in ["my@draft", "draft"] {
        let cfg = Config {
            load: Load { packages: false, classes: false, inputs: false, ..Default::default() },
            opaque_conditionals: vec![asked.into()],
            ..crate::support::config()
        };
        let analysis = Machine::analyze(source, None, &cfg);
        let governed = query::controls(&analysis, asked);
        let macros: Vec<_> = governed.iter().filter(|r| r["tag"] == "macro").collect();
        assert_eq!(macros.len(), 2, "`{asked}` governs both arms: {governed:?}");
    }
}

#[test]
fn a_switch_is_found_by_its_meaning_not_its_name() {
    // `satex controls` lists what means `\iftrue` or `\iffalse`, whatever it is called
    // and however it was made: `\newif`, `\let`, or a toggle macro.
    let cfg = Config {
        load: Load { packages: false, classes: false, inputs: false, ..Default::default() },
        ..crate::support::config()
    };
    let analysis = Machine::analyze(
        r"\catcode`\@=11 \newif\my@ifdraft \let\ifmine\iffalse \let\mybool\iftrue \def\tgl{\iffalse}\def\plain{x}",
        None,
        &cfg,
    );
    let found: Vec<_> =
        query::switches(&analysis, false).iter().map(|r| r["name"].as_str().unwrap().to_string()).collect();
    for name in ["\\my@ifdraft", "\\ifmine", "\\mybool", "\\tgl"] {
        assert!(found.iter().any(|n| n == name), "{name} in {found:?}");
    }
    assert!(!found.iter().any(|n| n == "\\plain"), "{found:?}");
}

#[test]
fn every_switch_means_the_documents_own() {
    // `satex controls` without a name leaves the document's switches
    // undecided, and only those: the kernel's `\if@tempswa` and the like
    // keep deciding the code they drive.
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let cfg = Config {
        load: Load { classes: true, ..Default::default() },
        opaque_conditionals: vec![satex::project::config::EVERY_SWITCH.into()],
        ..crate::support::config()
    };
    let analysis = Machine::analyze(
        r"\documentclass{article}
\newif\ifdraft
\ifdraft\def\a{}\else\def\b{}\fi
\begin{document}\end{document}",
        None,
        &cfg,
    );
    let defined = names(&analysis);
    assert!(defined.iter().any(|n| n == "a") && defined.iter().any(|n| n == "b"), "{defined:?}");
    let switches = query::switches(&analysis, false);
    assert!(switches.iter().any(|r| r["name"] == "\\ifdraft"), "{switches:?}");
    let gaps = query::run(&analysis, Query::Gaps, &Filter::Always);
    assert!(gaps.is_empty(), "{gaps:?}");
}

/// The text the last `\edef\out` or `\def\out` of a run stored, for checking
/// satex against what `etex -ini` stores for the same source.
fn out(source: &str) -> String {
    let analysis = analyze(source);
    analysis
        .facts
        .defs
        .iter()
        .rev()
        .find(|d| analysis.interner.name(d.name) == "out")
        .and_then(|d| d.mac.as_ref())
        .map(|m| satex::engine::tex::detokenize(&m.replacement_text, &analysis.interner))
        .unwrap_or_default()
}

/// Probes and the text each one leaves in `\out`.
const OUTS: &[crate::support::PairRow] = &[
    // etex: `\ a` and `\a{b}`
    ("csname_keeps_spaces_and_braces_in_the_name", &[
        (r"\def\sp{ }\edef\out{\expandafter\string\csname\sp a\endcsname}", r"\ a"),
        (r"\edef\out{\expandafter\string\csname a{b}\endcsname}", r"\a{b}"),
    ]),
    // etex: `Y`, then `N` for a name cut short by an unexpandable token
    ("ifcsname_expands_the_name_it_tests", &[
        (r"\def\a{xx}\def\xx{}\edef\out{\ifcsname\a\endcsname Y\else N\fi}", "Y"),
        (r"\edef\out{\ifcsname\relax\endcsname Y\else N\fi}", "N"),
    ]),
    // etex: `x`; the `0` belongs to `\ifvoid`
    ("box_tests_read_their_register_number", &[(r"\edef\out{\ifvoid0 \fi x}", "x")]),
    // etex: `\a `
    ("the_token_register_is_not_expanded_again_in_edef", &[(r"\def\a{xx}\toks0={\a}\edef\out{\the\toks0}", r"\a ")]),
    // etex: `\a `
    ("unexpanded_expands_to_find_its_brace", &[
        (r"\def\a{xx}\def\b{\a}\edef\out{\unexpanded\expandafter{\b}}", r"\a "),
    ]),
    // etex: `7`
    ("the_expands_its_operand", &[(r"\countdef\c=5 \c=7 \edef\out{\the\csname c\endcsname}", "7")]),
    // etex: `relax`, `relax`, `/long macro:->/b `, `a `
    ("escapechar_governs_string_meaning_and_detokenize", &[
        (r"\escapechar=-1 \edef\out{\string\relax}", "relax"),
        (r"\escapechar=300 \edef\out{\string\relax}", "relax"),
        (r"\long\def\a{\b}\escapechar=`\/ \edef\out{\meaning\a}", "/long macro:->/b "),
        (r"\escapechar=-1 \edef\out{\detokenize{\a}}", "a "),
    ]),
    // etex: `macro:#1{->x{`
    ("meaning_of_a_brace_delimited_macro_shows_the_brace_once", &[
        (r"\def\d#1#{x}\edef\out{\meaning\d}", "macro:#1{->x{"),
    ]),
    // etex: `\csname\endcsname`
    ("the_empty_control_sequence_prints_as_csname_endcsname", &[
        (r"\edef\out{\expandafter\string\csname\endcsname}", r"\csname\endcsname"),
    ]),
    // etex: `a b` — the first line already ended in `^^M` when
    // `\endlinechar=-1` was executed.
    ("endlinechar_is_fixed_when_the_line_is_read", &[("\\endlinechar=-1 \\edef\\out{a\nb}", "a b")]),
    // etex: `x\^^My` — the escape at the end of the line names `^^M`, and the
    // next line's leading spaces are skipped.
    ("every_line_starts_in_state_n", &[("\\def\\out{x\\\n   y}", "x\\^^My")]),
    // etex: `-5`, `-2.0pt`, `-2.0pt`
    ("signs_apply_to_internal_quantities", &[
        (r"\count1=5 \edef\out{\number-\count1}", "-5"),
        (r"\dimen1=2pt \edef\out{\the\dimexpr-\dimen1\relax}", "-2.0pt"),
        (r"\dimen1=2pt \dimen2=-\dimen1 \edef\out{\the\dimen2}", "-2.0pt"),
    ]),
    // etex: `72.26999pt`; an integer register as unit counts in sp and the
    // unit after it is left over: `0.0001ptpt\relax `
    ("dimensions_follow_the_engine_units_and_factors", &[
        (r"\edef\out{\the\dimexpr 1truein\relax}", "72.26999pt"),
        (r"\count1=5 \edef\out{\the\dimexpr 1.5\count1 pt\relax}", r"0.0001ptpt\relax "),
        (r"\count1=5 \edef\out{\number\count1\count1}", r"5\count 1"),
    ]),
    // etex: `2.0pt plus 1.0pt`, `3.0mu plus 1.0fill`, `abc,abcx`
    ("glue_and_token_parameters_hold_their_kind", &[
        (r"\parskip=2pt plus 1pt \edef\out{\the\parskip}", "2.0pt plus 1.0pt"),
        (r"\thinmuskip=3mu plus 1fill \edef\out{\the\thinmuskip}", "3.0mu plus 1.0fill"),
        (r"\everypar{abc}\toks3=\expandafter{\the\everypar x}\edef\out{\the\everypar,\the\toks3}", "abc,abcx"),
    ]),
    // etex: `YN`; `Y` for any random value, decided by the interval of the
    // absolute value; and `N`, because the skipped `\ifpdfabsnum` needs its own `\fi`
    ("pdftex_absolute_conditionals_are_conditionals", &[
        (r"\edef\out{\ifpdfabsnum -5>3 Y\else N\fi\ifpdfabsdim -2pt<1pt Y\else N\fi}", "YN"),
        (r"\count1=\pdfuniformdeviate100 \advance\count1-200 \edef\out{\ifpdfabsnum\count1>100 Y\else N\fi}", "Y"),
        (r"\edef\out{\iffalse\ifpdfabsnum 1=1 \fi Y\else N\fi}", "N"),
    ]),
    // etex: `2.6,140`, `0`, `1`, `Y`, `1`
    ("engine_versions_and_levels_are_known", &[
        (r"\edef\out{\the\eTeXversion\eTeXrevision,\the\pdftexversion}", "2.6,140"),
        (r"\edef\out{\the\currentgrouplevel}", "0"),
        (r"{\xdef\out{\the\currentgrouplevel}}", "1"),
        (r"\edef\out{\ifnum\currentiflevel=1 Y\else N\fi}", "Y"),
        (r"\edef\out{\the\inputlineno}", "1"),
    ]),
    // etex: `\mathchar"7123` and `N`
    ("mathchardef_is_a_meaning_of_its_own", &[
        (r#"\mathchardef\mc="7123 \edef\out{\meaning\mc}"#, r#"\mathchar"7123"#),
        (r"\chardef\a=1 \mathchardef\b=1 \edef\out{\ifx\a\b Y\else N\fi}", "N"),
    ]),
    // etex: `\font \x \openin 1\message {a}`
    ("stomach_primitives_stay_unexpanded_in_edef", &[
        (r"\let\x\relax \edef\out{\font\x\openin1\message{a}}", r"\font \x \openin 1\message {a}"),
    ]),
    // etex: `a b`
    ("endlinechar_is_restored_by_the_end_of_a_group", &[("{\\endlinechar=-1 }\n\\edef\\out{a\nb}", "a b")]),
    // etex: `G`, `N`, `4`
    ("globaldefs_overrides_the_prefix", &[
        (r"{\globaldefs=1 \def\gd{G}}\edef\out{\gd}", "G"),
        (r"\globaldefs=-1 {\global\def\ge{E}}\globaldefs=0 \edef\out{\ifdefined\ge Y\else N\fi}", "N"),
        (r"\count1=1 {\globaldefs=1 \count1=4 }\edef\out{\the\count1}", "4"),
    ]),
    // etex: `AB`, and a `~` of category 12 in `\csname` names the control symbol `\~`
    ("active_characters_and_control_symbols_are_distinct", &[
        (r"\catcode`\~=13 \def~{A}\def\~{B}\edef\out{~\~}", "AB"),
        (r"\catcode`\~=13 \def~{A}\def\~{B}\edef\out{\csname\string~\endcsname}", "B"),
    ]),
    // etex: `inbox:b` — the token runs at the start of the box's contents
    ("afterassignment_after_setbox_goes_inside_the_box", &[
        (r"\def\out{}\def\b{\edef\out{\out b}}\afterassignment\b\setbox0\hbox{\edef\out{inbox:\out}}", "inbox:b"),
    ]),
    // etex: `macro:#1->##1a#1`: tex.web § 478 appends those tokens past the
    // parameter scan, so their `#` stays a character (expl3's
    // `\tl_put_right:Nn` builds token lists of code that way).
    ("edef_stores_what_the_and_unexpanded_give_without_parameters", &[
        (r"\toks0{#1}\edef\y#1{\the\toks0\unexpanded{a}#1}\edef\out{\meaning\y}", "macro:#1->##1a#1"),
    ]),
    // etex: `aftergroup TF-1` (no escape character once it is -1): `\let` keeps which primitive it copied, so
    // expl3's `\tex_escapechar:D` sets `\escapechar` itself.
    ("a_copy_of_a_primitive_is_that_primitive", &[(r"\def\space{ }\let\a\aftergroup \let\e\escapechar \e=-1
            \edef\out{\meaning\a\space\ifx\a\aftergroup T\else F\fi
              \ifx\a\afterassignment T\else F\fi
              \expandafter\ifx\csname new\endcsname\relax T\else F\fi\the\escapechar}", "aftergroup TFT-1")]),
    // etex: `-1`: the group's `\let` ends with the group, so `\e` is a copy
    // of `\escapechar` again (kvsetkeys' local `\let\ifincsname\iftrue`).
    ("a_copy_made_in_a_group_ends_with_it", &[(r"\let\e\escapechar \begingroup\let\e\endlinechar\endgroup \e=-1
            \edef\out{\the\escapechar}", "-1")]),
    // etex: `3|21`: e-TeX reads the next non-blank non-call token.
    ("an_expression_expands_to_find_its_operators", &[
        (r"\def\a{(4-1)}\edef\out{\number\numexpr\a\relax|\number\numexpr 2*\a*\a+\a\relax}", "3|21"),
    ]),
    // etex: `1`: expl3's `\int_gincr:N` on a fresh `\newcount` register.
    ("a_register_starts_at_zero_for_advance", &[(r"\countdef\x=30 \global\advance\x by 1 \edef\out{\the\x}", "1")]),
    // etex: `ab`: tex.web § 477 scans the body while expanding it, so the
    // `}` skipped by `\iffalse` does not end it (expl3's `\__iow_wrap_line:nw`).
    ("edef_body_ends_at_the_brace_expansion_balances", &[(r"\edef\out{\iffalse}\fi a\iffalse{\fi b}", "ab")]),
    // etex: `{ab}`: pdfTeX's `\expanded` reads like an `\edef` body, so the
    // `}}` its `\iffalse` skips do not end it (expl3's `\__keys_property_find_auxii:w`).
    ("expanded_scans_its_text_while_expanding", &[(r"\edef\out{\expanded{{a\iffalse}}\fi b}}}", "{ab}")]),
    // etex: `select font cmr10 at 0.00003pt|select font nullfont`
    // (tex.web § 1261); expl3's cctabs and intarrays test for it.
    ("a_font_identifier_means_the_font_it_selects", &[
        (r"\font\a=cmr10 at 2sp \edef\out{\meaning\a|\meaning\nullfont}", "select font cmr10 at 0.00003pt|select font nullfont"),
    ]),
    // etex: `\cs_set_eq:NN \a \relax x|undefined`: `\cs_set_eq:NN` is
    // `\protected` (as in l3basics), so the `\edef` stores it and defines
    // nothing. Undefined, it would expand to nothing (tex.web § 370).
    ("an_edef_copies_the_expl3_definition_functions", &[(r"\catcode`\_=11 \catcode`\:=11
            \protected\def\cs_set_eq:NN#1#2{\let#1=#2}
            \edef\t{\cs_set_eq:NN \noexpand\a \relax x}
            \edef\out{\meaning\t|\meaning\a}", r"macro:->\cs_set_eq:NN \a \relax x|undefined")]),
    // tex: `[4][7][7]`: a local assignment saves the old meaning once per
    // level, and one made global since is retained when the group ends
    // (tex.web §§ 277, 283).
    ("a_group_saves_a_name_once_and_keeps_a_global_one", &[(r"\def\a{1}{\def\a{2}\def\a{3}\gdef\a{4}\def\a{5}}\edef\x{[\a]}
            {\def\a{6}{\gdef\a{7}}\xdef\y{[\a]}}\edef\out{\x\y[\a]}", "[4][7][7]")]),
    // etex: `a`: latex.ltx opens with `\ifnum…\errmessage{…}\fi`; the
    // engine primitive has no help text to read, so the `\else` stays.
    ("errmessage_takes_only_its_message", &[(r"\def\out{a}\iftrue\errmessage{oops}\else\def\out{b}\fi", "a")]),
    // etex: `\ab`: expanding an undefined control sequence reports it and
    // removes it (tex.web § 370), so the name goes on to `\endcsname`.
    ("an_undefined_name_inside_csname_is_dropped", &[
        (r"\edef\out{\expandafter\string\csname a\undefinedthing b\endcsname}", r"\ab"),
    ]),
    // etex: `Y`: latex.ltx's `\@ifnextchar` skips a space by `\@xifnch`,
    // whose parameter text is one space; the line end is tokenized with the
    // catcode in force when the reader reaches it (tex.web § 343), here 10.
    ("a_line_end_made_a_space_is_skipped_by_futurelet_and_a_space_delimited_macro", &[("\\catcode`\\@=11 \\catcode`\\[=12
\\def\\:{\\let\\@sptoken= } \\:
\\def\\:{\\@xifnch} \\expandafter\\def\\: {\\futurelet\\@let@token\\@ifnch}
\\def\\@ifnch{\\ifx\\@let@token\\@sptoken \\let\\reserved@c\\@xifnch \\else \\ifx\\@let@token[\\def\\r{Y}\\else\\def\\r{N}\\fi \\let\\reserved@c\\relax\\fi \\reserved@c}
\\def\\t{\\futurelet\\@let@token\\@ifnch}
\\begingroup\\catcode13=10 \\t
 [x]\\global\\let\\r\\r\\endgroup
\\edef\\out{\\r}", "Y")]),
];

#[test]
fn out_agrees_with_tex() {
    crate::support::pair_rows(OUTS, |source, expected| {
        let got = out(source);
        (got != expected).then(|| format!("\\out is {got:?}, expected {expected:?}"))
    });
}

/// Which gaps make an expansion give up on the text it assembled, and which
/// leave it standing.  The two sides are not the same kind of thing, and
/// `WIDEN_ON` in src/analysis/machine.rs is the list that tells them apart.
///
/// A gap satex invented: the scan for `\stop` meets a `}` after text it
/// could not follow, so where the argument ended is satex's guess and the
/// text is not what the engine makes.  What is not known stays unknown.
///
/// An error the engine makes too, whose recovery tex.web defines: `\csname`
/// that runs into an unexpandable token is "Missing \endcsname inserted"
/// (tex.web § 373).  The engine inserts the `\endcsname` and reads on, and
/// satex inserts the same one, so the text satex assembled *is* the text the
/// engine makes -- `etex -ini` stores `N` here.  An argument that runs into
/// the `}` of an `\edef` body is "Argument of \d has an extra }" (§ 395):
/// `\par` is inserted before the brace, the call ends in a runaway (§ 396)
/// and the `\par` is stored, so `\out` is `\par`.  Widening either would
/// throw away an answer satex had right.
#[test]
fn an_expansion_gives_up_only_over_a_gap_satex_invented() {
    let invented = r"\count0=\pdfuniformdeviate 9 \catcode`\Q=\count0 \def\d#1\stop{[#1]}\edef\out{\d zQ}";
    assert_eq!(diagnosed(&analyze(invented), "argument-ends-in-unknown").len(), 1);
    assert!(out(invented).contains("unknown"), "{:?}", out(invented));

    // etex: `N`.
    let engines = r"\edef\out{\ifcsname\relax\endcsname Y\else N\fi}";
    assert_eq!(diagnosed(&analyze(engines), "missing-endcsname").len(), 1);
    assert_eq!(out(engines), "N");

    // etex: `\par `.
    let brace = r"\def\d#1\stop{[#1]}\edef\out{\d z}";
    let analysis = analyze(brace);
    for code in ["extra-right-brace", "runaway-argument"] {
        assert_eq!(diagnosed(&analysis, code).len(), 1, "{code}");
    }
    assert_eq!(out(brace), "\\par ");
}

/// tex.web § 392: only the text before the first delimiter is free of it.
/// Unknown text split at `macro:` leaves a rest that may still hold `->`,
/// so expl3's `\__cs_prefix_arg_replacement:wN` may find a replacement
/// text in the `\meaning` of an unknown name.
#[test]
fn the_rest_of_split_unknown_text_may_hold_the_next_delimiter() {
    let source = r"\edef\next{\def\noexpand\parse##1\detokenize{macro:}##2\detokenize{->}##3\noexpand\stop
            {\edef\noexpand\out{\noexpand\if\relax\noexpand\detokenize{##3}\relax E\noexpand\else N\noexpand\fi}}}\next
        \expandafter\def\csname u42\endcsname{x}
        \expandafter\let\expandafter\x\csname u\number\pdfuniformdeviate 99\endcsname
        \expandafter\parse\meaning\x\stop";
    let analysis = analyze(source);
    let outs: Vec<String> = analysis
        .facts
        .defs
        .iter()
        .filter(|d| analysis.interner.name(d.name) == "out")
        .filter_map(|d| d.mac.as_ref())
        .map(|m| satex::engine::tex::detokenize(&m.replacement_text, &analysis.interner))
        .collect();
    // `E` alone (an empty replacement text for sure) or no `\out` at all
    // (a runaway) drops the paths the engine may take.
    assert!(outs.iter().any(|o| o != "E"), "{outs:?}");
}

/// tex.web § 392: the argument read so far ends in `\mark`, and unknown
/// digits may begin with the `1` that completes the delimiter `\mark1`.
/// A path ends the argument before `\mark`; none ends it inside the digits
/// with the `\mark` kept in the argument.
#[test]
fn a_delimiter_may_begin_before_unknown_text_and_end_in_it() {
    let source = r"\def\p#1\mark1#2\stop{\edef\out{[\detokenize{#1}]}}
        \edef\n{\number\pdfuniformdeviate 20}
        \expandafter\p\expandafter\mark\n\mark1\stop";
    let analysis = analyze(source);
    // The site every path ran records each path's text.
    let outs: Vec<String> = analysis
        .facts
        .defs
        .iter()
        .filter(|d| analysis.interner.name(d.name) == "out")
        .flat_map(|d| crate::support::site_bodies(&analysis, d))
        .collect();
    assert!(outs.iter().any(|o| o == "[]"), "{outs:?}");
}

#[test]
fn a_brace_after_no_parameter_is_a_delimiter_put_back() {
    // etex: `xy`, `wv`.  tex.web § 476: `\def\m#{…}` matches the `{` and
    // the replacement text restores it (pdftexcmds' `\pdf@filemdfivesum`).
    assert_eq!(out(r"\def\m#{\detokenize}\edef\out{\m{x}y}"), "xy");
    assert_eq!(out(r"\def\n z#{\detokenize}\edef\out{\n z{w}v}"), "wv");
    let analysis = analyze(r"\def\m#{\detokenize}\edef\foo{\m{a}}\def\after{}");
    assert!(definition(&analysis, "after").is_some());
}

/// `\expandafter\first\else\expandafter\second\fi{A}{B}`: each arm takes its
/// own argument, and the paths meet again after both arguments.
#[test]
fn undecided_arms_meet_after_the_arguments_they_take() {
    let analysis = analyze(
        r"\long\def\first#1#2{\def\r{#1}}\long\def\second#1#2{\def\r{#2}}
          \ifnum\pdfuniformdeviate2=0 \expandafter\first\else\expandafter\second\fi{A}{B}\def\after{done}",
    );
    let bodies: Vec<String> = analysis
        .facts
        .defs
        .iter()
        .filter(|d| analysis.interner.name(d.name) == "r")
        .filter_map(|d| d.mac.as_ref())
        .map(|m| satex::engine::tex::detokenize(&m.replacement_text, &analysis.interner))
        .collect();
    assert!(bodies.contains(&"A".to_string()) && bodies.contains(&"B".to_string()), "{bodies:?}");
    assert_eq!(analysis.facts.defs.iter().filter(|d| analysis.interner.name(d.name) == "after").count(), 1);
}

/// Macros whose texts begin with tokens of disjoint classes differ: unknown
/// digits are never `\egroup`, so `\ifx` decides false (pgfmathparser).
#[test]
fn ifx_on_digits_and_a_control_sequence_decides_false() {
    let analysis = analyze(
        r"\edef\a{\pdfuniformdeviate 100}\def\e{\egroup}\let\l\egroup
          \ifx\a\e\def\same{}\else\def\differ{}\fi
          \ifx\a\l\def\samel{}\else\def\differl{}\fi",
    );
    let defined = names(&analysis);
    for (yes, no) in [("differ", "same"), ("differl", "samel")] {
        assert!(defined.contains(&yes.to_string()) && !defined.contains(&no.to_string()), "{yes}: {defined:?}");
    }
}

/// A name the arms define differently has no known meaning after the join,
/// so a test on it is undecided in turn and both of its arms run.
#[test]
fn a_joined_meaning_leaves_later_tests_undecided() {
    let analysis = analyze(
        r"\def\a{1}\ifnum\pdfuniformdeviate2=0 \def\m{1}\else\def\m{2}\fi
          \ifx\m\a\def\same{yes}\else\def\other{yes}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"same".to_string()) && defined.contains(&"other".to_string()));
}

fn analyze_splitting(source: &str) -> Analysis {
    analyze_with_splits(source, 8)
}

fn analyze_with_splits(source: &str, splits: u16) -> Analysis {
    let mut cfg = Config {
        load: Load { packages: false, classes: false, inputs: false, format: false, ..Default::default() },
        texmf: Texmf { kpsewhich: false, ..Default::default() },
        ..crate::support::config()
    };
    cfg.limits.meaning_splits = splits;
    Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg)
}

const DISPATCH: &str = r"\def\a{\def\resA{yes}}\def\b{\def\resB{yes}}
    \def\dispatch{\ifnum\pdfuniformdeviate2=0 \let\next\a\else\let\next\b\fi\next}";

/// `\ifx … \let\next\a \else \let\next\b \fi \next`: after the join `\next`
/// is `\a` or `\b`, not unknown, and running it runs each on a path of its
/// own, so what either defines is there.
#[test]
fn a_let_dispatch_after_an_undecided_test_runs_every_meaning() {
    let analysis = analyze_splitting(&format!(r"{DISPATCH}\dispatch\def\after{{done}}"));
    let defined = names(&analysis);
    assert!(defined.contains(&"resA".to_string()) && defined.contains(&"resB".to_string()), "{defined:?}");
    assert_eq!(analysis.facts.defs.iter().filter(|d| analysis.interner.name(d.name) == "after").count(), 1);
}

/// Without splitting the joined `\next` has an unknown meaning: running
/// it does what either macro may (`may_run`), so both may be defined.
#[test]
fn a_let_dispatch_without_splitting_may_define_both() {
    let names = names(&analyze_with_splits(&format!(r"{DISPATCH}\dispatch"), 0));
    assert!(names.contains(&"resA".to_string()) && names.contains(&"resB".to_string()), "{names:?}");
}

/// `\ifx` of a name a join left with several meanings is decided for each
/// of them: `\next` is `\a` or `\b`, never `\relax`.
#[test]
fn ifx_on_a_joined_meaning_is_decided_per_meaning() {
    let analysis = analyze_splitting(
        r"\def\a{A}\def\b{B}\ifnum\pdfuniformdeviate2=0 \let\next\a\else\let\next\b\fi
          \ifx\next\a\def\wasA{1}\else\def\wasB{1}\fi
          \ifx\next\relax\def\wasRelax{1}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"wasA".to_string()) && defined.contains(&"wasB".to_string()), "{defined:?}");
    assert!(!defined.contains(&"wasRelax".to_string()), "{defined:?}");
}

/// A dispatch loop whose exit is undecided ends: the name is the loop or
/// its exit, and the loop is taken one more pass.
#[test]
fn a_dispatch_loop_on_a_joined_meaning_ends() {
    let analysis = analyze_splitting(
        r"\def\loop{\ifnum\pdfuniformdeviate2=0 \let\next\loop\else\let\next\relax\fi\next}\loop\def\after{done}",
    );
    assert!(names(&analysis).contains(&"after".to_string()));
}

/// A `\global` assignment on one path is undone before the next path runs.
#[test]
fn a_global_assignment_stays_on_its_path() {
    let analysis = analyze(r"\ifnum\pdfuniformdeviate2=0 \global\let\g\relax\else\ifx\g\relax\def\leak{yes}\fi\fi");
    assert!(!names(&analysis).contains(&"leak".to_string()));
}

/// The `\read` stream a path consumes is its own.
#[test]
fn a_path_does_not_consume_the_input_of_another() {
    let analysis = analyze(r"\ifnum\pdfuniformdeviate2=0 \def\x{1}\else\def\x{2}\fi\def\y{3}");
    assert_eq!(analysis.facts.defs.iter().filter(|d| analysis.interner.name(d.name) == "y").count(), 1);
}

/// Every arm of an undecided `\ifcase` runs as its own path.
#[test]
fn an_undecided_ifcase_runs_every_arm() {
    let analysis = analyze(r"\ifcase\lastpenalty\def\a{0}\or\def\b{1}\else\def\c{2}\fi\def\d{3}");
    let defined = names(&analysis);
    for name in ["a", "b", "c"] {
        assert!(defined.contains(&name.to_string()), "{name}: {defined:?}");
    }
    assert_eq!(defined.iter().filter(|n| *n == "d").count(), 1);
}

#[test]
fn glue_is_scanned_with_its_keywords_and_orders() {
    // etex: `1.0pt plus 1.0fill minus 2.0fill`, then negated, then coerced
    let set = r"\skip3=1pt plus 1fil l minus 2 fill ";
    assert_eq!(out(&format!(r"{set}\edef\out{{\the\skip3}}")), "1.0pt plus 1.0fill minus 2.0fill");
    assert_eq!(out(&format!(r"{set}\skip4=-\skip3 \edef\out{{\the\skip4}}")), "-1.0pt plus -1.0fill minus -2.0fill");
    assert_eq!(out(&format!(r"{set}\dimen0=\skip3 \edef\out{{\the\dimen0}}")), "1.0pt");
    assert_eq!(out(r"\count1=5 \skip7=\count1 sp \edef\out{\the\skip7}"), "0.00008pt");
}

#[test]
fn etex_glue_accessors_read_their_glue() {
    // etex: `2.0pt,1,2,3.0pt` and `1.0mu plus 2.0fil minus 3.0fill`
    let set = r"\skip1=1pt plus 2fil minus 3fill ";
    assert_eq!(
        out(&format!(
            r"{set}\edef\out{{\the\gluestretch\skip1,\the\gluestretchorder\skip1,\the\glueshrinkorder\skip1,\the\glueshrink\skip1}}"
        )),
        "2.0pt,1,2,3.0pt"
    );
    assert_eq!(out(&format!(r"{set}\edef\out{{\the\gluetomu\skip1}}")), "1.0mu plus 2.0fil minus 3.0fill");
}

#[test]
fn a_font_table_is_extended_only_past_its_end() {
    // etex: `0.00018pt,0.0pt,42` — cmr10 has 7 parameters; the font loaded
    // last grows to 9, the new ones starting at zero.
    assert_eq!(
        out(
            r"\font\w=cmr10 at 7sp \fontdimen9\w=12sp \hyphenchar\w=42 \edef\out{\the\fontdimen9\w,\the\fontdimen8\w,\the\hyphenchar\w}"
        ),
        "0.00018pt,0.0pt,42"
    );
}

#[test]
fn pdftex_string_utilities_compute_their_result() {
    // pdftex: `-101,415A,AJ` and the MD5 of `abc`
    assert_eq!(
        out(
            r"\edef\out{\pdfstrcmp{abc}{abd}\pdfstrcmp{\relax}{\relax}\pdfstrcmp{b}{a},\pdfescapehex{AZ},\pdfunescapehex{414a}}"
        ),
        "-101,415A,AJ"
    );
    assert_eq!(out(r"\edef\out{\pdfmdfivesum{abc}}"), "900150983CD24FB0D6963F7D28E17F72");
}

/// A text with a character is never the empty text, whatever its unknown part: tagpdf's
/// `\seq_remove_all:Nn {}` on object references (`<n> 0 R`) forked, and the join it left behind
/// gave a false "sequence misused" error at `\end{document}` (2026-12-17).
#[test]
fn strcmp_with_the_empty_text_needs_only_one_character() {
    assert_eq!(out(r"\edef\out{\pdfstrcmp{\pdfuniformdeviate 9 0 R}{}\pdfstrcmp{}{\pdfuniformdeviate 9 0 R}}"), "1-1");
}

#[test]
fn parshape_and_penalty_arrays_are_read_back() {
    // etex: `2,2.0pt,3.0pt,3.0pt,3.0pt,4.0pt` and `3,102,103`
    assert_eq!(
        out(
            r"\parshape 2 1pt 2pt 3pt 4pt \edef\out{\the\parshape,\the\parshapelength 1,\the\parshapeindent 2,\the\parshapedimen 3,\the\parshapedimen 7,\the\parshapelength 5}"
        ),
        "2,2.0pt,3.0pt,3.0pt,3.0pt,4.0pt"
    );
    assert_eq!(
        out(
            r"\interlinepenalties 3 101 102 103 \edef\out{\the\interlinepenalties0,\the\interlinepenalties2,\the\interlinepenalties9}"
        ),
        "3,102,103"
    );
}

#[test]
fn immediate_write_and_message_expand_their_text() {
    let analysis = analyze(r"\def\a{xy}\immediate\write16{[\a]}\message{<\a>}");
    let keys: Vec<_> = analysis.facts.occurrences.iter().map(|o| o.key.clone()).collect();
    assert!(keys.iter().any(|k| k == "[xy]"), "{keys:?}");
    assert!(keys.iter().any(|k| k == "<xy>"), "{keys:?}");
}

/// Inside an `\edef` body an undecided conditional cannot run both arms as
/// commands: the text it yields is unknown, so the definition is not certain.
#[test]
fn an_undecided_conditional_in_an_edef_yields_one_arm() {
    let analysis = analyze(r"\edef\x{\ifnum\pdfuniformdeviate2=0 a\else b\fi}");
    assert!(!definition(&analysis, "x").expect("x").certain);
}

#[test]
fn noexpand_marks_the_token_for_ifx_and_the_stomach() {
    // etex: `FFFT`: behind the marker a macro is `relax` with
    // `no_expand_flag` (tex.web § 358), equal to neither itself nor `\relax`;
    // expl3's `\cs_generate_variant:Nn` tells protected functions apart so.
    let probe = r"\def\a#1{}\protected\def\b{}\def\c{\def\out{ran}}
        \edef\out{\expandafter\ifx\noexpand\a\a T\else F\fi
          \expandafter\ifx\noexpand\b\b T\else F\fi
          \expandafter\ifx\noexpand\a\relax T\else F\fi
          \expandafter\ifx\noexpand\relax\relax T\else F\fi}\noexpand\c";
    assert_eq!(out(probe), "FFFT");
}

#[test]
fn a_conditional_its_test_opened_ends_first() {
    // etex: `F|T|F`: the inner `\ifx` is still open when `\if` decides, so
    // the first `\fi` skipped is its own (tex.web § 500); expl3's
    // `\__fp_parse_exponent:N` tests `\if:w e \if:w E …\fi:`.
    assert_eq!(
        out(
            r"\edef\out{\if e\ifx AB x\else y\fi T\else F\fi|\if y\ifx AB x\else y\fi T\else F\fi|\if x\ifx AA x\else y\fi T\else F\fi}"
        ),
        "F|T|F"
    );
}

#[test]
fn read_appends_the_end_of_line_character_and_balances_braces() {
    // etex: `a;b |{c d}e |\par `: tex.web § 483 appends `\endlinechar` to
    // every line and reads on until the braces balance; past the end the
    // line is empty (expl3 reads UnicodeData.txt with `\ior_map_variable`).
    let dir = crate::support::tmp_root().join(format!("satex-read-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("rd.dat");
    std::fs::write(&file, "a;b\n{c\nd}e\n").unwrap();
    let source = format!(
        r"\openin3={} \read3 to\a \read3 to\b \edef\e{{\ifeof3 E\else N\fi}}\read3 to\c
          \edef\out{{\meaning\a|\meaning\b|\meaning\c|\e\ifeof3 E\else N\fi}}",
        crate::support::tex_path(&file)
    );
    // `\ifeof` turns true only once a read has found no line left.
    assert_eq!(out(&source), r"macro:->a;b |macro:->{c d}e |macro:->\par |NE");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn the_format_is_read_in_vertical_mode() {
    // pdflatex: latex.ltx typesets nothing, so its `\par` finds vertical
    // mode (tex.web § 211); `\ifhmode` in the preamble is false too.
    let analysis =
        analyze_kernel(r"\ifnum\pdfuniformdeviate2=0 \def\a{v}\else\def\a{x}\fi\ifhmode\def\b{h}\else\def\b{v}\fi");
    assert_eq!(body(&analysis, "a"), "v");
    assert_eq!(body(&analysis, "b"), "v");
}

#[test]
fn summary_defines_line_counts_document_concepts_separately() {
    let analysis = analyze_kernel(
        "\\newcommand{\\foo}{1}\n\
\\newenvironment{myenv}{begin}{end}\n\
\\newif\\ifbar\n\
\\begin{myenv}\n\\end{myenv}\n\
\\begin{myenv}\n\\end{myenv}\n",
    );
    let root = query::summary(&analysis);
    let text = satex::cli::render::summary(
        &analysis,
        &root,
        satex::cli::render::Detail::brief(),
        satex::cli::render::Links(false),
    );
    assert!(text.contains("defines"), "{text}");
    assert!(text.contains("1 command"), "{text}");
    assert!(text.contains("1 environment"), "{text}");
    assert!(text.contains("1 switch"), "{text}");
    assert!(text.contains("environments used"), "{text}");
    assert!(text.contains("myenv (2×)"), "{text}");
}

/// A switch joined again with a switch stays a conditional: the join of an
/// undecided switch with `\iffalse` is undecided, not an unknown token whose
/// `\else` and `\fi` would be extra (LaTeX's `\if@newlist` through `\par`).
#[test]
fn a_join_of_joined_switches_is_a_conditional() {
    let analysis = analyze(
        r"\let\ifs\iftrue \def\sfalse{\let\ifs\iffalse}
\ifnum\pdfuniformdeviate2=0 \sfalse\fi
\ifnum\pdfuniformdeviate2=0 \sfalse\fi
\ifs \def\a{1}\else \def\a{2}\fi",
    );
    assert!(diagnosed(&analysis, "extra-else").is_empty());
    assert!(diagnosed(&analysis, "extra-fi").is_empty());
}

/// Identical diagnostics at one place are one row with a count, so a loop
/// that repeats a mistake does not grow the report.
#[test]
fn identical_diagnostics_are_counted_not_repeated() {
    let analysis = analyze(r"\def\a{\fi}\a\a\a\a");
    let rows: Vec<_> = analysis.facts.diagnostics.iter().filter(|d| d.code == "extra-fi").collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].count, 4);
}

/// Unknown text may hold a delimiter: a delimited argument ends in it and
/// the rest of it is read next, once, instead of running past the end of
/// the input (TeX reads `a b` or `c d` here and finds both delimiters).
#[test]
fn unknown_text_may_hold_a_delimiter() {
    let analysis = analyze(
        r"\ifnum\pdfuniformdeviate2=0 \toks0{a b}\else\toks0{xc d}\fi
\edef\u{\the\toks0}
\def\first#1 #2\stop{\def\one{#1}\def\two{#2}}
\expandafter\first\u\stop
\def\g x#1\stop{\def\three{#1}}
\expandafter\g\u\stop
\def\R{done}",
    );
    for code in ["unbalanced-argument", "extra-right-brace", "file-ended"] {
        assert!(diagnosed(&analysis, code).is_empty(), "{code}");
    }
    // No scan runs away. `\g` on `a b` is pdfTeX's "Use of \g doesn't match its definition".
    let dropped = diagnosed(&analysis, "runaway-argument");
    assert!(dropped.iter().all(|d| d.contains("doesn't match")), "{dropped:?}");
    for name in ["one", "two", "three", "R"] {
        assert!(definition(&analysis, name).is_some(), "{name}");
    }
}

/// A loop that takes unknown text apart at its spaces ends: the rest of
/// the text is split once (microtype's `\MT@rem@last@space`).
#[test]
fn a_loop_over_unknown_text_ends() {
    let analysis = analyze(
        r"\ifnum\pdfuniformdeviate2=0 \toks0{a b}\else\toks0{c d e}\fi
\edef\u{\the\toks0}
\def\strip#1>{}
\def\rem#1 #2{#1\ifx\stop#2\else\space\expandafter\rem\expandafter#2\fi}
\edef\R{\expandafter\expandafter\expandafter\rem\expandafter\strip\meaning\u \stop}",
    );
    assert!(diagnosed(&analysis, "unbalanced-argument").is_empty());
    assert!(definition(&analysis, "R").is_some());
}

/// Token lists a join left a register stay exact through `\the` in an
/// `\edef` and through `\meaning`: a delimited scan splits them where
/// TeX would, and finds no unknown text.
#[test]
fn a_joined_token_register_stays_exact_through_the_and_meaning() {
    let analysis = analyze(
        r"\ifnum\pdfuniformdeviate2=0 \toks0{a b}\else\toks0{c d e}\fi
\edef\u{\the\toks0}\def\x#1 #2\stop{}\expandafter\x\u\stop
\def\strip#1>{}\def\y#1 #2\stop{}\expandafter\expandafter\expandafter\y\expandafter\strip\meaning\u\stop",
    );
    assert!(diagnosed(&analysis, "argument-ends-in-unknown").is_empty());
}

/// A loop whose exit is undecided and whose counter is unknown: the loop
/// head joins every pass's state and widens what still grows, so the run
/// ends and what the loop defines on any pass is there, and the counter
/// is not claimed to be any one number afterwards.
#[test]
fn a_loop_with_an_unknown_bound_reaches_a_widened_fixpoint() {
    let analysis = analyze_splitting(
        r"\setbox0\hbox{x}\count1=0 \def\body{\advance\count1 by 1 \ifnum\count1=3 \def\third{yes}\fi}
          \def\iterate{\body\ifdim\wd0>\count1 sp \expandafter\iterate\fi}\iterate
          \ifnum\count1=1 \def\one{yes}\else\def\more{yes}\fi \def\after{done}",
    );
    let defined = names(&analysis);
    for name in ["third", "one", "more", "after"] {
        assert!(defined.contains(&name.to_string()), "{name}: {defined:?}");
    }
}

/// Paths that leave a register one of a few values: `\ifnum` on it is
/// decided when every value decides it alike, and undecided otherwise.
#[test]
fn ifnum_on_joined_values_is_decided_by_every_member() {
    let analysis = analyze(
        r"\ifnum\pdfuniformdeviate2=0 \count1=4 \else\count1=6 \fi
          \ifnum\count1>3 \def\big{yes}\else\def\small{yes}\fi
          \ifodd\count1 \def\odd{yes}\else\def\even{yes}\fi
          \ifnum\count1=4 \def\four{yes}\else\def\six{yes}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"big".to_string()) && !defined.contains(&"small".to_string()), "{defined:?}");
    assert!(defined.contains(&"even".to_string()) && !defined.contains(&"odd".to_string()), "{defined:?}");
    assert!(defined.contains(&"four".to_string()) && defined.contains(&"six".to_string()), "{defined:?}");
}

/// An unknown dimension is some dimension: an undecided `\ifdim` teaches
/// each arm what it implies, arithmetic keeps the interval, and a later
/// test the interval decides is decided.
#[test]
fn intervals_narrow_on_each_arm_and_decide_later_tests() {
    let analysis = analyze(
        r"\setbox0\hbox{x}\dimen1=\wd0
          \ifdim\dimen1>5pt \advance\dimen1 by 1pt
            \ifdim\dimen1>6pt \def\yes{1}\else\def\no{1}\fi
          \fi
          \ifdim\dimen1<0pt \def\neg{1}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"yes".to_string()) && !defined.contains(&"no".to_string()), "{defined:?}");
    assert!(defined.contains(&"neg".to_string()), "{defined:?}");
}

/// `\ifdefined` of a name a join left defined on one path and undefined on
/// the other is undecided, not true.
#[test]
fn ifdefined_on_a_joined_meaning_is_decided_per_meaning() {
    let analysis = analyze(
        r"\let\u\undefined \ifnum\pdfuniformdeviate2=0 \def\u{x}\fi
          \ifdefined\u \def\a{1}\else\def\b{1}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"a".to_string()) && defined.contains(&"b".to_string()), "{defined:?}");
}

/// `\numexpr`/`\dimexpr` of unknown value is still a number of its kind:
/// a register alone keeps its interval, so a test the interval decides is
/// decided.
#[test]
fn expressions_keep_the_interval_of_a_register() {
    let analysis = analyze(
        r"\setbox0\hbox{x}\dimen1=\wd0
          \ifdim\dimen1>2pt \ifdim\dimexpr\dimen1\relax>1pt \def\yes{1}\else\def\no{1}\fi\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"yes".to_string()) && !defined.contains(&"no".to_string()), "{defined:?}");
}

/// A dimension `\the` printed into a macro is still one dimension on the
/// path: a test of the macro narrows it, so the same test again is decided
/// (tcolorbox's `\tcb@check@for@final@box` tests one total twice). Bug
/// pinned: only registers were narrowed, the second test parted again and
/// its impossible arm raised an error.
#[test]
fn a_printed_dimension_narrows_like_its_register() {
    let analysis = analyze(
        r"\setbox0\hbox{x}\dimen1=\wd0
          \ifdim\dimen1<0pt \else \edef\a{\the\dimen1}
            \ifdim\a>5pt \ifdim\a>\dimexpr5pt+0pt\relax \def\yes{1}\else\def\no{1}\fi\fi
          \fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"yes".to_string()) && !defined.contains(&"no".to_string()), "{defined:?}");
}

/// Two printed dimensions, both unknown and not negative: a test of one against the other
/// teaches each arm their difference, so the same test, or one it implies,
/// is decided there (tcolorbox's `\tcb@check@for@final@box` tests
/// `\tcb@h@total>\tcb@h@page`, then `>\dimexpr\tcb@h@page+0pt`). Bug pinned:
/// the second test parted again and its impossible arm called
/// `\enlargethispage` with any height ("dangerously large").
#[test]
fn a_test_of_two_unknown_dimensions_decides_what_it_implies() {
    let analysis = analyze(
        r"\setbox0\hbox{x}\setbox2\hbox{y}\dimen1=\wd0 \dimen2=\wd2
          \ifdim\dimen1<0pt \else \ifdim\dimen2<0pt \else \edef\x{\the\dimen1}\edef\y{\the\dimen2}
          \ifdim\x>\y \ifdim\x>\dimexpr\y+0pt\relax\else\def\badA{}\fi \ifdim\x<\y \def\badB{}\fi \fi
          \ifdim\x>\dimexpr\y+5pt\relax \ifdim\x>\dimexpr\y+3pt\relax\else\def\badC{}\fi\fi
          \ifdim\x>\y \else \ifdim\x<\y \def\lt{}\fi \ifdim\x=\y \def\eq{}\fi \fi
          \ifdim\x>\dimexpr\y+3pt\relax \ifdim\x>\dimexpr\y+5pt\relax\def\far{}\else\def\near{}\fi\fi
          \fi\fi",
    );
    let defined = names(&analysis);
    for bad in ["badA", "badB", "badC"] {
        assert!(!defined.contains(&bad.to_string()), "{bad} defined: {defined:?}");
    }
    for ok in ["lt", "eq", "far", "near"] {
        assert!(defined.contains(&ok.to_string()), "{ok} lost: {defined:?}");
    }
}

/// A macro two arms defined as two dimensions, read where no path may part
/// (inside `\edef`), is a dimension in their hull, not any text. Bug
/// pinned: the sum over it was any dimension, also a negative one.
#[test]
fn a_dimension_of_two_arms_reads_as_their_hull() {
    let analysis = analyze(
        r"\setbox0\hbox{x}\dimen1=\wd0
          \ifdim\dimen1<0pt \else
            \ifdim\dimen1<3pt \edef\a{\the\dimen1}\else\edef\a{3pt}\fi
            \edef\b{\the\dimexpr\a+1pt\relax}
            \ifdim\b<0pt \def\neg{1}\fi \ifdim\b>4pt \def\big{1}\fi \ifdim\b>2pt \def\some{1}\fi
          \fi",
    );
    let defined = names(&analysis);
    assert!(!defined.contains(&"neg".to_string()) && !defined.contains(&"big".to_string()), "{defined:?}");
    assert!(defined.contains(&"some".to_string()), "{defined:?}");
}

/// A box's length is one length on the path: `\ifnum` reads its interval,
/// and a test of it narrows what `\the` prints in the arm (tcolorbox's
/// `\tcb@defToTotalHeightBreakable`). Bug pinned: `\ifnum` took the width
/// for any number, and no arm kept what its test said of it.
#[test]
fn a_test_narrows_the_length_of_a_box() {
    let analysis = analyze(
        r"\setbox0\hbox{x}
          \ifnum\wd0<0 \else \ifnum\wd0<0 \def\neg{1}\fi
            \ifdim\wd0<3pt \edef\a{\the\wd0}\ifdim\a>4pt \def\far{1}\else\def\near{1}\fi\fi
          \fi",
    );
    let defined = names(&analysis);
    assert!(!defined.contains(&"neg".to_string()) && !defined.contains(&"far".to_string()), "{defined:?}");
    assert!(defined.contains(&"near".to_string()), "{defined:?}");
}

/// Steps one call of [`MIN_MAX`]'s `\adj` may take, generously: four tests, each run on
/// both arms and once more from their join.
const MIN_MAX_CALL_STEPS: u64 = 2_000;

/// tikz's `fit` in small: `\scan` walks points, `\handle` fits each point's four anchors,
/// and `\adj` keeps a running minimum and maximum with four `\ifdim` over unknown lengths.
const MIN_MAX: &str = r"\dimen4=100pt \dimen6=100pt \dimen8=-100pt \dimen10=-100pt
  \def\pt#1{\dimen0=\pdfuniformdeviate 1000sp \dimen2=\pdfuniformdeviate 1000sp }
  \def\adj#1{#1\ifdim\dimen0<\dimen4 \dimen4=\dimen0 \fi \ifdim\dimen2<\dimen6 \dimen6=\dimen2 \fi
    \ifdim\dimen0>\dimen8 \dimen8=\dimen0 \fi \ifdim\dimen2>\dimen10 \dimen10=\dimen2 \fi}
  \def\handle#1{\adj{\pt{#1w}}\adj{\pt{#1e}}\adj{\pt{#1n}}\adj{\pt{#1s}}\scan}
  \def\gobble#1{}
  \def\scan#1{\ifx\stop#1\expandafter\gobble\else\expandafter\handle\fi{#1}}";

/// Intuition: calling a macro again from the next place of one text is a new call, not a
/// pass of a loop: its tests join their arms and nothing is summarized, so the minimum
/// and maximum stay within what the points allow and code after it is untouched.
/// Bug pinned (27a7a3c3, tikz `fit` around two nodes): the head counted every arrival
/// while the loop entry counted passes along a path, so the eight calls of
/// `\tikz@lib@fit@adjust` were summarized as a loop that never converges. The summary
/// lost the font size, and one thesis line then ran out of `limits.line_steps`.
#[test]
fn sibling_calls_of_a_min_max_macro_are_no_loop() {
    let points = ["a", "b"];
    let calls = 4 * points.len() as u64;
    // Two paths that differ in the code they still run walk the points side by side, as
    // the paths of a picture do. Call summaries off: each call runs, as with tikz's points.
    let mut cfg = crate::support::bare();
    (cfg.limits.call_summary_after, cfg.analysis.assume_call_learned_effect) = (0, false);
    let scan = format!(r"\scan {}\stop", points.concat());
    let source = format!(
        r"{MIN_MAX}\def\size{{10}}\def\one{{{scan}\def\x{{}}}}\def\two{{{scan}\def\y{{}}}}
          \ifnum\pdfuniformdeviate 2=0 \expandafter\one\else\expandafter\two\fi
          \ifdim\dimen4>1pt \def\low{{}}\fi \ifdim\dimen10<0pt \def\neg{{}}\fi \ifdim\dimen8>1pt \def\high{{}}\fi
          \def\done{{}}"
    );
    let analysis = Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg);
    let summaries = diagnosed(&analysis, "recursion-widened");
    assert!(summaries.is_empty(), "{summaries:?}");
    let defined = names(&analysis);
    for lost in ["low", "neg", "high"] {
        assert!(!defined.contains(&lost.to_string()), "\\{lost}: {defined:?}");
    }
    assert!(defined.contains(&"done".to_string()), "{defined:?}");
    assert_eq!(body(&analysis, "size"), "10");
    assert!(analysis.steps < calls * MIN_MAX_CALL_STEPS, "{} steps for {calls} calls", analysis.steps);
}

/// Intuition: what a `_` awaits of the next token is its own path's. Paths that stand
/// side by side take turns, so one path's `_` is never the operand another path's `_`
/// waits for.
/// Bug pinned (a thesis formula `R_{…}` read by three paths two tikz pictures had left):
/// the awaited operand was the machine's, not the path's. The second path's `_` was taken
/// as the first one's operand, "missing { inserted" put a `{` in front of it, and the
/// path ran on with a group no `}` closed.
#[test]
fn a_script_awaits_its_operand_on_its_own_path() {
    // Two paths that differ in the code they still run read one formula side by side.
    let formula = r"$R_{1}+R_{2}$";
    let analysis = analyze_kernel(&format!(
        r"\def\one{{{formula}\def\x{{}}}}\def\two{{{formula}\def\y{{}}}}
          \ifnum\pdfuniformdeviate 2=0 \expandafter\one\else\expandafter\two\fi \def\done{{}}"
    ));
    for fault in ["missing-left-brace", "mismatched-group", "too-many-braces"] {
        let raised = diagnosed(&analysis, fault);
        assert!(raised.is_empty(), "{fault}: {raised:?}");
    }
    let defined = names(&analysis);
    for name in ["x", "y", "done"] {
        assert!(defined.contains(&name.to_string()), "\\{name}: {defined:?}");
    }
}

/// Intuition: `\edef` expands what a macro leaves, also where a join left the macro one
/// of two texts. Each text is read on by the scan, so the stored text holds the values
/// of that moment, not the code that prints them.
/// Bug pinned (tikz `fit` in a thesis): the texts were stored unexpanded as one token.
/// pgfmath then met `\the` in an expression it had expanded, took it for a count
/// register and raised a false "Missing number". Containing that fault made microtype's
/// font lists unknown, and every later font change ran its setup loops again.
#[test]
fn an_edef_expands_each_text_of_a_joined_macro() {
    let (then, later) = (7, 9);
    let analysis = analyze(&format!(
        r"\count1={then} \ifnum\pdfuniformdeviate 2=0 \def\w{{\the\count1 }}\else\def\w{{\the\count1 0}}\fi
          \edef\x{{\w}}\count1={later}
          \ifnum\x={then} \def\once{{}}\fi \ifnum\x={then}0 \def\tenfold{{}}\fi
          \ifnum\x={later} \def\late{{}}\fi \ifnum\x={later}0 \def\late{{}}\fi"
    ));
    let defined = names(&analysis);
    for name in ["once", "tenfold"] {
        assert!(defined.contains(&name.to_string()), "\\{name}: {defined:?}");
    }
    assert!(!defined.contains(&"late".to_string()), "{defined:?}");
}

/// Unknown digits taken as one token are one digit, 0 to 9: a name built
/// from it is one of ten names, and `\ifx` against `\relax` is decided
/// when all ten are defined (pgfmath's number check). The test leaves
/// the dimension not negative, so it has no sign.
#[test]
fn one_unknown_digit_names_one_of_ten_names() {
    let analysis = analyze(
        r"\setbox0\hbox{x}\dimen1=\wd0 \def\d#1{\expandafter\def\csname d@#1\endcsname{}}
          \d0\d1\d2\d3\d4\d5\d6\d7\d8\d9
          \def\a#1{\expandafter\ifx\csname d@\string#1\endcsname\relax\def\no{}\else\def\yes{}\fi}
          \ifdim\dimen1<0pt \else\edef\t{\the\dimen1}\expandafter\a\t\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"yes".to_string()) && !defined.contains(&"no".to_string()), "{defined:?}");
}

/// A test that narrowed unknown digits to one number leaves that
/// number's digits: `\ifx` of a macro holding them against `0` is true.
#[test]
fn digits_a_test_narrowed_to_zero_are_the_digit_zero() {
    let analysis = analyze(
        r"\def\zero{0}\def\a#1#2\stop{\if\noexpand#10\def\n{#1}\ifx\n\zero\def\same{}\else\def\differ{}\fi\fi}
          \edef\x{\pdfuniformdeviate 1000}\expandafter\a\x\stop",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"same".to_string()) && !defined.contains(&"differ".to_string()), "{defined:?}");
}

/// pgfmath's octal test: a number read digit by digit begins with `0`
/// only when it is 0. The path that took the `0` arm and the one that
/// read more digits meet at the reading loop, kept apart by what they set
/// before it, so no path reaches the octal arm with more digits.
#[test]
fn a_number_read_digit_by_digit_is_octal_only_when_zero() {
    let analysis = analyze(
        r"\def\zero{0}\def\empty{}
          \def\d#1{\expandafter\def\csname dig@#1\endcsname{}}\d0\d1\d2\d3\d4\d5\d6\d7\d8\d9
          \def\op#1{\let\base\empty\def\num{}\if\noexpand#10\def\base{8}\fi\acc#1}
          \def\acc#1{\expandafter\ifx\csname dig@\string#1\endcsname\relax\expandafter\done\else\edef\num{\num#1}\expandafter\acc\fi}
          \def\done{\ifx\base\empty\def\dec{}\else\ifx\num\zero\def\iszero{}\else\def\octal{}\fi\fi}
          \edef\x{\pdfuniformdeviate 1000+}\expandafter\op\x",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"dec".to_string()) && !defined.contains(&"octal".to_string()), "{defined:?}");
}

/// `\the` never prints a leading zero (tex.web § 103): a dimension of at
/// least 1pt begins with a digit 1-9, so `\if` against `0` is false
/// (pgfmath's octal-prefix test).
#[test]
fn the_of_a_dimension_of_at_least_1pt_does_not_begin_with_0() {
    let analysis = analyze(
        r"\setbox0\hbox{x}\dimen1=\wd0 \def\a#1#2\end{\if\noexpand#10\def\zero{}\else\def\other{}\fi}
          \ifdim\dimen1<1pt \else\ifdim\dimen1>100pt \else\edef\t{\the\dimen1}\expandafter\a\t\end\fi\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"other".to_string()) && !defined.contains(&"zero".to_string()), "{defined:?}");
}

/// A dimension in (-1pt, 1pt) may print `-0.` (tex.web § 103): the `-`
/// arm of its typed integer part spells `0` too.
#[test]
fn the_of_a_small_negative_dimension_may_print_minus_0() {
    let analysis = analyze(
        r"\dimen1=\pdfuniformdeviate 131072sp \advance\dimen1 -65536sp \edef\t{\the\dimen1}
          \def\a#1#2#3\end{\if-\noexpand#1\if0\noexpand#2\def\negzero{}\fi\fi}\expandafter\a\t\end",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"negzero".to_string()), "{defined:?}");
}

/// A printed dimension spells `-?[0-9]+.[0-9]+pt`, so a delimiter of two
/// `-` never lies in it (graphics' `\GPT@ZapMinusMinus`). Bug: `-` was
/// taken for a member of every digit token, the scan cut the number at a
/// `--` it cannot hold and read `\one` short with a wide rest in `\two`.
#[test]
fn a_two_token_delimiter_passes_printed_digits() {
    let analysis = analyze(
        r"\def\z#1--#2\nil{\def\one{#1}\def\two{#2}}\def\nil{\nil}
          \setbox0\hbox{\the\pdfrandomseed}\edef\p{\the\wd0}\expandafter\z\p--\nil",
    );
    assert_eq!(body(&analysis, "two"), "");
    assert!(body(&analysis, "one").ends_with("pt"), "{}", body(&analysis, "one"));
}

/// One read of a text that is one of several settles it for the copies
/// still waiting to be read: a test found `#1` not empty, so the call it
/// guards never meets `\nil` as its first argument. Bug: the copy held
/// every text again, and a false arm took the delimiter for an argument
/// (graphics' `\GPT@Reverse` over a fraction's rest).
#[test]
fn a_test_on_one_of_several_texts_holds_for_its_copies() {
    let analysis = analyze(
        r"\def\empty{}\def\nil{\nil}\edef\y{\ifnum\pdfuniformdeviate 2=0 a\fi}
          \def\c#1\nil{\ifx\empty#1\empty\else\d#1\nil\fi}
          \def\d#1#2\nil{\ifx\nil#1\def\bad{}\fi}
          \expandafter\c\y\nil",
    );
    let defined = names(&analysis);
    assert!(!defined.contains(&"bad".to_string()), "{defined:?}");
}

/// Two choices the same code made spell one token: reading one settles
/// nothing of the other, so `a` then nothing stays a possible run. Pins
/// that narrowing copies ([`Machine::narrow_one_of_copies`]) leaves a
/// token made twice alone.
#[test]
fn a_choice_made_twice_is_two_choices() {
    let analysis = analyze(
        r"\def\nil{}\def\empty{}\def\x{\ifnum\pdfuniformdeviate 2=0 a\fi}\edef\p{\x\x}
          \def\e#1#2\nil{\if a#1\ifx\empty#2\empty\def\onlyone{}\fi\fi}
          \expandafter\e\p\nil\nil",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"onlyone".to_string()), "{defined:?}");
}

/// `\the` prints integer digits without a leading zero (tex.web §§ 103,
/// 104): after a sign or alone, a `0` is the whole integer part, so a
/// dimension's `0` is followed by `.` and a count's `0` by nothing.
#[test]
fn the_of_an_unknown_number_has_nothing_after_a_leading_0() {
    leading_0_with(crate::support::bare());
}

/// The same with few paths before a join: what the joined code may define
/// still counts.
#[test]
fn the_of_an_unknown_number_has_nothing_after_a_leading_0_when_joined_early() {
    let mut cfg = crate::support::bare();
    cfg.limits.alike = 4;
    leading_0_with(cfg);
}

/// Joined past `limits.paths`, the code a path had left becomes unknown
/// text. What it may define is still defined: a name it, or a macro it
/// calls, may `\def` that had no meaning before.
#[test]
fn joined_code_counts_what_it_may_define() {
    let mut cfg = crate::support::bare();
    (cfg.limits.alike, cfg.limits.paths) = (1, 1);
    let analysis = Machine::analyze(
        &format!(
            "{PRELUDE}{}",
            r"\count1=\pdfuniformdeviate 1000 \advance\count1 by -500
          \def\d#1#2\end{\if\noexpand#10\if\relax\detokenize{#2}\relax\def\alone{}\else\def\follow{}\fi\fi}
          \def\c#1#2\end{\if\noexpand#1-\d#2\end\else\d#1#2\end\fi}
          \edef\u{\the\count1}\expandafter\c\u\end"
        ),
        None,
        &cfg,
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"alone".to_string()), "{defined:?}");
}

fn leading_0_with(cfg: Config) {
    let analysis = Machine::analyze(
        &format!(
            "{PRELUDE}{}",
            r"\dimen1=\pdfuniformdeviate 200000000sp \advance\dimen1 by -100000000sp
          \count1=\pdfuniformdeviate 1000 \advance\count1 by -500
          \def\b#1#2#3\end{\if\noexpand#10\if\noexpand#2.\def\dot{}\else\def\more{}\fi\else\def\nz{}\fi}
          \def\a#1#2\end{\if\noexpand#1-\def\neg{}\b#2\end\else\b#1#2\end\fi}
          \edef\t{\the\dimen1}\expandafter\a\t\end
          \def\d#1#2\end{\if\noexpand#10\if\relax\detokenize{#2}\relax\def\alone{}\else\def\follow{}\fi\fi}
          \def\c#1#2\end{\if\noexpand#1-\d#2\end\else\d#1#2\end\fi}
          \edef\u{\the\count1}\expandafter\c\u\end"
        ),
        None,
        &cfg,
    );
    let defined = names(&analysis);
    let has = |n: &str| defined.contains(&n.to_string());
    for n in ["dot", "nz", "neg", "alone"] {
        assert!(has(n), "{n}: {defined:?}");
    }
    assert!(!has("more") && !has("follow"), "{defined:?}");
}

/// TeX's arithmetic on joined values, member by member: `\advance` wraps,
/// `\multiply` and `\divide` keep the register on an overflow or a zero
/// divisor, `\numexpr` rounds (tex.web §§ 1238-1240, etex.ch `fract`), and
/// `\ifcase` runs only the arms the selector's values reach.
#[test]
fn arithmetic_on_joined_values_is_texs_member_by_member() {
    let analysis = analyze(
        r"\ifnum\pdfuniformdeviate2=0 \count1=4 \else\count1=6 \fi
          \count2=\count1 \divide\count2 by 2
          \ifcase\count2 \def\zero{}\or\def\one{}\or\def\two{}\or\def\three{}\else\def\other{}\fi
          \count3=-\count1
          \ifcase\count3 \def\nzero{}\else\def\negative{}\fi
          \count4=\numexpr\count1*3/4\relax
          \ifnum\count4=3 \def\three{}\fi \ifnum\count4=5 \def\five{}\fi \ifnum\count4=4 \def\four{}\fi
          \count5=\count1 \advance\count5 by 2147483643
          \ifnum\count5<0 \def\wrapped{}\else\def\unwrapped{}\fi
          \count6=\count1 \multiply\count6 by 400000000
          \ifnum\count6=4 \def\kept{}\fi \ifnum\count6=1600000000 \def\product{}\fi
          \count7=\count1 \advance\count7 -4 \count8=7 \divide\count8 by \count7
          \ifnum\count8=7 \def\divkept{}\fi \ifnum\count8=3 \def\quot{}\fi",
    );
    let defined = names(&analysis);
    let has = |n: &str| defined.contains(&n.to_string());
    for n in ["two", "three", "negative", "five", "wrapped", "unwrapped", "kept", "product", "divkept", "quot"] {
        assert!(has(n), "{n}: {defined:?}");
    }
    for n in ["zero", "one", "other", "nzero", "four"] {
        assert!(!has(n), "{n}: {defined:?}");
    }
}

/// An interval too wide to list: `\dimexpr` halves it with `quotient`'s
/// rounding, and a test outside the halves is decided.
#[test]
fn dimexpr_on_an_interval_bounds_its_result() {
    let analysis = analyze(
        r"\setbox0\hbox{x}\dimen1=\wd0
          \dimen2=\dimexpr\dimen1/2\relax
          \ifdim\dimen2>8192pt \def\above{}\else\def\within{}\fi
          \ifdim\dimen2<-8192pt \def\below{}\else\def\within{}\fi
          \ifdim\dimen2>1pt \def\big{}\else\def\small{}\fi
          \ifnum\pdfuniformdeviate2=0 \dimen3=1pt \else\dimen3=2pt \fi \dimen4=-2\dimen3
          \ifdim\dimen4<-1pt \def\negative{}\else\def\positive{}\fi",
    );
    let defined = names(&analysis);
    let has = |n: &str| defined.contains(&n.to_string());
    assert!(has("within") && !has("above") && !has("below"), "{defined:?}");
    assert!(has("big") && has("small"), "{defined:?}");
    assert!(has("negative") && !has("positive"), "{defined:?}");
}

// ---- writes and reads through a number satex could not pin down ----------

// Each probe below makes a number satex cannot follow (`\pdfuniformdeviate`
// is the engine's random generator) and then uses it where the engine would
// name a stream, a register, a character or a font.  What satex cannot pin
// down has to widen: never a plausible concrete answer, never a dropped
// assignment.

/// tex.web § 510: `\ifeof` asks about one stream, and a number satex could
/// not pin down names none of them.
#[test]
fn an_ifeof_of_a_stream_satex_cannot_pin_down_is_undecided() {
    let analysis = analyze(r"\count0=\pdfuniformdeviate 9\relax \ifeof\count0 \def\yes{}\else\def\no{}\fi");
    let defined = names(&analysis);
    assert!(defined.contains(&"yes".to_string()) && defined.contains(&"no".to_string()), "{defined:?}");
}

/// tex.web § 1275: `\openin` of a missing file through a number satex
/// could not pin down leaves every stream it may name at end.
#[test]
fn an_openin_of_a_missing_file_through_an_unknown_stream_stays_at_end() {
    let analysis = analyze(
        r"\ifeof3 \def\closedbefore{}\fi
          \count0=\pdfuniformdeviate 9 \openin\count0=nosuchfile
          \ifeof3 \def\yes{}\else\def\no{}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"closedbefore".to_string()), "a stream nothing opened is at end");
    assert!(defined.contains(&"yes".to_string()) && !defined.contains(&"no".to_string()), "{defined:?}");
}

/// tex.web § 484: a `\read` from the terminal ends the job in nonstop mode,
/// which a stream satex could not pin down may not be.
#[test]
fn a_read_from_a_stream_satex_cannot_pin_down_does_not_end_the_job() {
    let analysis = analyze(r"\count0=\pdfuniformdeviate 9 \read\count0 to\line \def\after{}");
    let defined = names(&analysis);
    assert!(defined.contains(&"after".to_string()), "the run went on: {defined:?}");
    assert!(diagnosed(&analysis, "terminal-read-fatal").is_empty());
}

/// `\toks0=\toks⟨n⟩` copies the other register (tex.web § 1227); a number
/// satex could not pin down names any of them, which is unknown text and
/// not the empty list.
#[test]
fn a_toks_register_satex_cannot_pin_down_reads_as_unknown_text() {
    let analysis = analyze(
        r"\count0=\pdfuniformdeviate 9 \toks1={a}\toks1=\toks\count0
          \edef\copied{\the\toks1}\def\marker{a}",
    );
    assert_ne!(body(&analysis, "copied"), "", "the copy is not the empty list");
    assert_ne!(body(&analysis, "copied"), "a", "and not what the register held before");
}

/// A token register never assigned holds the empty list (tex.web § 232),
/// also where `\toks0=\toks⟨n⟩` or a `\toksdef` name copies it
/// (amsart's `\nxandlist` does `\toks@\@emptytoks`).
#[test]
fn copying_an_unassigned_toks_register_copies_the_empty_list() {
    let analysis = analyze(
        r"\toksdef\et=7 \toks0={a}\toks0=\et \edef\named{\the\toks0}
          \toks0={a}\toks0=\toks8 \edef\numbered{\the\toks0}",
    );
    assert_eq!(body(&analysis, "named"), "");
    assert_eq!(body(&analysis, "numbered"), "");
}

/// `\string` of a name built from unknown text prints characters of
/// category 12 and spaces (tex.web § 464): the escape and what is known of
/// the name, and between them text that holds no control sequence. A scan
/// for a control sequence passes over it (expl3's `\__file_name_expand:n`).
#[test]
fn the_string_of_an_unknown_name_holds_no_control_sequence() {
    let analysis = analyze(
        r"\count0=\pdfuniformdeviate 9 \toks1=\toks\count0 \edef\u{\the\toks1}
          \edef\x{\expandafter\string\csname a\u b\endcsname}
          \def\g#1\stop{\def\got{#1}}\expandafter\g\x\stop\def\R{done}",
    );
    assert!(diagnosed(&analysis, "argument-ends-in-unknown").is_empty());
    assert!(body(&analysis, "got").starts_with("\\a"), "{}", body(&analysis, "got"));
    assert!(definition(&analysis, "R").is_some());
}

/// etex.ch: `\unless` before a name of unknown meaning may still open a
/// conditional, so its arms are analyzed rather than run one after the other
/// with the `\else` and `\fi` left over.
#[test]
fn an_unless_before_an_unknown_meaning_opens_a_conditional() {
    let analysis = analyze(
        r"\count0=\pdfuniformdeviate 9 \read\count0 to\maybeif
          \unless\maybeif\def\yes{}\else\def\no{}\fi \def\after{}",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"after".to_string()), "{defined:?}");
    for code in ["extra-else", "extra-fi"] {
        assert!(diagnosed(&analysis, code).is_empty(), "{code}");
    }
    for name in ["yes", "no"] {
        assert!(defined.contains(&name.to_string()), "{defined:?}");
    }
}

/// tex.web § 1232: `\catcode` of a character satex could not pin down may
/// have changed any category, the structural ones included. Where the
/// reader meets one that may be structural, the path splits per category,
/// so the run reads on where it was not hit.
#[test]
fn a_catcode_of_a_character_satex_cannot_pin_down_splits_where_the_reader_meets_it() {
    let analysis = analyze(
        r"\count0=\pdfuniformdeviate 999 \catcode\count0=11
          \edef\after{\the\catcode`\a}",
    );
    assert!(!diagnosed(&analysis, "unknown-catcode").is_empty());
    assert!(definition(&analysis, "after").is_some(), "read where `\\` and the braces were not hit");
}

/// The same where the character's interval is narrow: only the categories
/// it may name go unknown, so the braces and the letters stay known and
/// the rest of the file is still read.
#[test]
fn a_catcode_of_a_character_in_a_narrow_interval_widens_only_that_interval() {
    let analysis = analyze(
        // `\relax` ends the number: as TeX reads it, the digits scan looks
        // past them and would expand the conditional before the assignment.
        r"\count0=\pdfuniformdeviate 999\relax
          \ifnum\count0>200 \ifnum\count0<300 \catcode\count0=11 \fi\fi
          \edef\letter{\the\catcode`\a}
          \ifnum\catcode250=12 \def\stillother{1}\else\def\changed{1}\fi",
    );
    let said = diagnosed(&analysis, "unknown-catcode");
    assert!(said.iter().any(|m| m.contains("Each category it may name")), "{said:?}");
    assert!(!said.iter().any(|m| m.contains("no category is known")), "{said:?}");
    assert_eq!(body(&analysis, "letter"), "11", "a is still a letter");
    // The real state past the `\fi`, not just what the run said about it:
    // character 250 is one the interval may name, so its category is not
    // read back at the one it had.
    let defined = names(&analysis);
    assert!(defined.contains(&"stillother".to_string()) && defined.contains(&"changed".to_string()), "{defined:?}");
}

/// An assignment through an unpinned character number leaves each
/// character it may name at its old category or the new one: a character
/// already of the assigned category stays known, the others do not. This
/// holds for a narrow interval (each character) and a wide one (the reach).
#[test]
fn a_catcode_through_an_unpinned_number_keeps_categories_equal_to_the_new_one() {
    for most in ["999", "99999"] {
        let analysis = analyze(&format!(
            r"\catcode250=11 \catcode251=12 \count0=\pdfuniformdeviate {most}\relax
              \ifnum\count0>200 \catcode\count0=11 \fi
              \ifnum\catcode250=11 \def\same{{1}}\else\def\lost{{1}}\fi
              \ifnum\catcode251=12 \def\other{{1}}\else\def\letter{{1}}\fi"
        ));
        let defined = names(&analysis);
        assert!(defined.contains(&"same".to_string()) && !defined.contains(&"lost".to_string()), "{most}: {defined:?}");
        assert!(
            defined.contains(&"other".to_string()) && defined.contains(&"letter".to_string()),
            "{most}: {defined:?}"
        );
    }
}

/// tex.web §§ 232, 498: the arms of an undecided conditional may part
/// about a category, and what holds past the `\fi` is their join, not the
/// first arm's table.  `pdftex` with the count pinned to 11 or 12 prints
/// `11` or `12` for `\the\catcode`\@`.
#[test]
fn arms_that_part_about_a_category_leave_it_unknown_past_the_fi() {
    let analysis = analyze(
        r"\count2=\pdfuniformdeviate 9
          \ifnum\pdfuniformdeviate2=0 \relax \else \catcode`\@=\count2 \fi
          \ifnum\catcode`\@=12 \def\other{1}\fi \ifnum\catcode`\@=11 \def\letter{1}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"other".to_string()) && defined.contains(&"letter".to_string()), "{defined:?}");
}

/// The same for the code tables `\lccode` and its relatives: the entry is
/// not read back at the table's default.
#[test]
fn an_lccode_of_a_character_satex_cannot_pin_down_makes_the_table_unknown() {
    let analysis = analyze(
        r"\count0=\pdfuniformdeviate 999 \lccode`\a=`\a \lccode\count0=0
          \edef\after{\the\lccode`\a}",
    );
    assert!(!diagnosed(&analysis, "unknown-char-code").is_empty());
    assert!(definition(&analysis, "after").is_some(), "the run went on");
    assert_ne!(body(&analysis, "after"), "97", "the entry is no longer what it was set to");
}

/// tex.web § 1077: a `\setbox` through a register satex could not pin down
/// may have filled any box, so none of them is known to be void.
#[test]
fn a_setbox_through_a_register_satex_cannot_pin_down_leaves_every_box_unknown() {
    let analysis = analyze(
        r"\ifvoid3 \def\voidbefore{}\fi
          \count0=\pdfuniformdeviate 9 \setbox\count0=\hbox{x}
          \ifvoid3 \def\yes{}\else\def\no{}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"voidbefore".to_string()), "a box nothing filled is void");
    assert!(defined.contains(&"yes".to_string()) && defined.contains(&"no".to_string()), "{defined:?}");
}

/// tex.web § 580: a `\fontdimen` assigned a value satex could not follow is
/// not the font file's parameter any more.
#[test]
fn a_fontdimen_assigned_an_unknown_value_is_not_the_font_files() {
    let analysis = analyze(
        r"\font\f=cmr10 \dimen0=\fontdimen6\f \edef\design{\the\dimen0}
          \fontdimen6\f=\pdfuniformdeviate 999sp \dimen1=\fontdimen6\f
          \ifdim\dimen1=\design\def\same{}\else\def\other{}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"same".to_string()) && defined.contains(&"other".to_string()), "{defined:?}");
}

/// `\parshape` says how many ⟨dimen⟩ pairs follow (tex.web § 1248): a count
/// satex could not pin down leaves the shape unknown, not empty.
#[test]
fn a_parshape_count_satex_cannot_pin_down_leaves_the_shape_unknown() {
    let analysis = analyze(r"\parshape=\pdfuniformdeviate 9\relax \ifnum\parshape=0 \def\none{}\else\def\some{}\fi");
    let defined = names(&analysis);
    assert!(defined.contains(&"none".to_string()) && defined.contains(&"some".to_string()), "{defined:?}");
    assert!(!diagnosed(&analysis, "unknown-parshape").is_empty());
}

/// Intuition: the pairs after a `\parshape` count satex cannot pin down are its lines, not
/// commands. Bug: left unread, wrapfig's `\@@parshape\c@WF@wrappedlines … \z@ \hsize` (TeX
/// Live 2019, box height unknown) ran `\z@ \hsize` as an assignment: `\z@` became 345pt,
/// `\prevgraf` then read 22609920, and the next shape asked for 22 million lines.
#[test]
fn the_pairs_after_an_unknown_parshape_count_are_read_as_its_lines() {
    let analysis = analyze(
        r"\hsize=345pt \dimen1=0pt \parshape=\pdfuniformdeviate 9 \dimen1 \hsize \dimen1 \hsize \edef\x{\the\dimen1}",
    );
    assert_eq!(body(&analysis, "x"), "0.0pt");
    assert!(!diagnosed(&analysis, "unknown-parshape").is_empty());
    // the pairs a loop built, joined with the count after its group (wrapfig's `\WF@ps`)
    let joined = analyze(
        r"\hsize=345pt \dimen1=0pt \count1=\numexpr3+\pdfuniformdeviate 2\relax \count2=1 \gdef\ps{}
          \begingroup\loop\ifnum\count2<\count1 \xdef\ps{\ps 1pt 2pt }\advance\count2 1 \repeat\endgroup
          \parshape\count1 \ps\dimen1 \hsize \edef\x{\the\dimen1}",
    );
    assert_eq!(body(&joined, "x"), "0.0pt");
}

/// Intuition: TeX reads every line a `\parshape` count names (tex.web § 1248), however many.
/// satex keeps `limits.parshape_lines` of them and the budgets bound the reading, so a huge
/// known count ends. Bug: each of 2147483647 lines got two names of its own (wrapfig under
/// TeX Live 2019): memory ran out before any budget stopped it.
#[test]
fn a_huge_parshape_count_is_read_within_the_budgets() {
    let analysis = analyze(r"\parshape 2147483647 \def\after{}");
    assert!(analysis.interner.len() < 1_000_000, "{} names", analysis.interner.len());
}

/// Intuition: a line past the kept ones reads back unknown; a kept one stays known.
#[test]
fn a_parshape_line_past_the_kept_ones_is_unknown() {
    let kept = analyze("").settings.limits.parshape_lines as usize;
    let pairs = (0..kept + 2).map(|_| "0pt 2pt ").collect::<String>();
    let source = format!(
        r"\parshape {} {pairs}\ifdim\parshapelength 1=2pt \def\first{{}}\else\def\notfirst{{}}\fi
          \ifdim\parshapelength {}=2pt \def\past{{}}\else\def\notpast{{}}\fi",
        kept + 2,
        kept + 1
    );
    let defined = names(&analyze(&source));
    let has = |n: &str| defined.contains(&n.to_string());
    assert!(has("first") && !has("notfirst") && has("past") && has("notpast"), "{defined:?}");
}

/// tex.web § 1370: `\write` to a stream satex could not pin down may reach
/// the shell, so the run says a shell escape may have happened.
#[test]
fn a_write_to_a_stream_satex_cannot_pin_down_may_be_a_shell_escape() {
    let analysis = analyze(r"\count0=\pdfuniformdeviate 9 \immediate\write\count0{ls}");
    let kinds: Vec<_> = analysis.facts.occurrences.iter().map(|o| o.kind).collect();
    assert!(kinds.contains(&OccKind::ShellEscape), "{kinds:?}");
    assert!(!diagnosed(&analysis, "unknown-write-stream").is_empty());
}

/// tex.web §§ 395-396: a delimited argument that runs into the `}` of the
/// group it was called in gets "Argument of \grab has an extra }", the
/// `\par` inserted before the brace ends the call as a runaway, and the
/// call is dropped: `\got` is never defined.  Dropping the argument alone
/// once said it was empty and ran the body.
#[test]
fn an_argument_scan_that_ran_into_a_brace_drops_the_call() {
    let analysis = analyze(r"\def\grab#1\stop{\def\got{#1}}{\grab abc}");
    for code in ["extra-right-brace", "runaway-argument"] {
        assert_eq!(diagnosed(&analysis, code).len(), 1, "{code}");
    }
    assert!(diagnosed(&analysis, "unbalanced-argument").is_empty());
    assert!(!analysis.facts.defs.iter().any(|d| analysis.interner.name(d.name) == "got"), "the call was dropped");
}

/// The extra `}` names the macro whose argument is read (TeX's
/// `warning_index`), not the call the line started: `\grab` called from
/// `\zcall`'s body is "Argument of \grab". Pins the outer call's name.
#[test]
fn an_extra_brace_names_the_macro_reading_the_argument() {
    let analysis = analyze(r"\def\grab#1\stop{}\def\zcall{\grab}{\zcall abc}");
    assert_eq!(diagnosed(&analysis, "extra-right-brace"), ["Argument of \\grab has an extra }"]);
}

/// tex.web § 392: an argument is read by counting braces, and text satex
/// could not follow may hold a `{` or a `}` of its own.  A scan that met
/// such text inside a group does not know where the group ends, so the
/// delimiter it goes on to find is not known to be the one that ends the
/// argument.  Before, `\got` came out as `{xQy}z` with the braces taken on
/// trust.
#[test]
fn an_argument_whose_braces_hide_unknown_text_is_not_known() {
    let analysis = analyze(
        r"\count0=\pdfuniformdeviate 9 \catcode`\Q=\count0
          \def\grab#1\stop{\def\got{#1}}\grab {xQy}z\stop",
    );
    let got = body(&analysis, "got");
    assert!(!got.contains('}'), "the braces were not known to be the argument's: {got:?}");
    assert!(got.contains("unknown"), "what the argument holds is not known: {got:?}");
}

/// tex.web § 366: a macro call is replaced by its replacement text, and a
/// call satex stops expanding did not expand to nothing.  A scan that
/// cannot find the delimiter its argument ends at looks for it in the same
/// place on every round, so a loop around it is not converging and is
/// widened where a loop head widens, not run out to the per-site bound.
/// Before, one `\IfFileExists` on a name satex could not follow raised
/// `unbalanced-argument` 98297 times inside expl3's file-name scanners.
#[test]
fn a_scan_that_cannot_find_its_delimiter_does_not_run_out_the_site_budget() {
    // TeX Live 2019's kernel has no expl3, so no file-name scanners
    if !crate::support::kernel_has("\\ExplSyntaxOn") {
        return;
    }
    let analysis = analyze_kernel(r"\count0=\pdfuniformdeviate 9 \catcode`\Q=\count0 \IfFileExists{x/Q}{}{}");
    let raised: u32 = analysis
        .facts
        .diagnostics
        .iter()
        .filter(|d| matches!(d.code, "extra-right-brace" | "argument-ends-in-unknown"))
        .map(|d| d.count)
        .sum();
    assert!(raised > 0, "the scan does run into the end of its group");
    assert!(raised < 1000, "the loop around it is widened, not run out: {raised}");
}

/// tex.web § 366: expanding a macro puts its replacement text back for the
/// same reader, so a recursion that only assigns and re-enters has read
/// nothing.  The per-site bound counts an assignment as progress, to tell
/// apart the many calls one site sees between two tokens of a file, so a
/// recursion that assigns every round used to slip past it and run until
/// the stall limit.  Reading on is counted separately for that reason.
#[test]
fn a_recursion_that_only_assigns_is_bounded_before_the_stall() {
    let analysis = analyze(r"\def\spin{\count255=1 \spin}\spin");
    let codes: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code).collect();
    assert!(codes.contains(&"recursion-widened"), "the loop is widened where it is found: {codes:?}");
    assert!(!codes.contains(&"line-budget-cut"), "and not left to the line guard: {codes:?}");
}

/// The same cut must not touch a loop that decides its test: `\@tfor` over
/// twenty real items assigns its variable every round, reads nothing from
/// the file and is cut by nothing, and every item it walks reaches the body.
#[test]
fn an_ordinary_loop_over_twenty_items_is_not_cut() {
    let analysis =
        analyze_kernel(r"\makeatletter\def\acc{}\@tfor\itm:=abcdefghijklmnopqrst\do{\edef\acc{\acc\itm}}\makeatother");
    assert_eq!(last_body(&analysis, "acc"), "abcdefghijklmnopqrst");
    assert_eq!(diagnosed(&analysis, "recursion-widened").len(), 0);
    assert_eq!(diagnosed(&analysis, "line-budget-cut").len(), 0);
}

/// tex.web §§ 232, 344: of the categories a character may have, only 13
/// runs a meaning of its own, and that meaning is the one bound for the
/// character.  So what a character satex could not pin down may do is
/// bounded by the active characters the document has, and executing it
/// must join in what those could assign.  Nothing else it could be
/// assigns, so a character nothing binds leaves the run as precise as it
/// was.
#[test]
fn a_character_whose_category_is_unknown_may_do_what_it_is_bound_to_do() {
    let unbound = names(&analyze(
        r"\count1=5 \count0=\pdfuniformdeviate 9 \catcode`\Q=\count0
          Q \ifnum\count1=5 \def\same{}\else\def\changed{}\fi",
    ));
    assert!(unbound.contains(&"same".to_string()), "{unbound:?}");
    assert!(!unbound.contains(&"changed".to_string()), "nothing binds Q, so no meaning of it assigns: {unbound:?}");
    let bound = names(&analyze(
        r"\catcode`\~=13 \def~{\count1=7 }\count1=5
          \count0=\pdfuniformdeviate 9 \catcode`\~=\count0
          ~ \ifnum\count1=5 \def\same{}\else\def\changed{}\fi",
    ));
    assert!(
        bound.contains(&"same".to_string()) && bound.contains(&"changed".to_string()),
        "the character may still be active, and that meaning assigns: {bound:?}"
    );
}

/// `\pdffilemoddate` of a file that exists has the form `D:` and fourteen
/// digits and a zone, even where the digits are not read: epstopdf takes
/// it apart with eight undelimited parameters inside a conditional, and
/// unknown text of any length let them run past the `\fi`.
#[test]
fn file_mod_date_keeps_its_form() {
    let analysis = analyze(concat!(
        r"\def\D#1\nil{\ifx\relax#1\relax\else\DD#1\nil\fi\def\after{ok}}",
        r"\def\DD#1:#2#3#4#5#6#7#8#9{\def\day{#8#9}\T}",
        r"\def\T#1#2#3#4#5#6#7\nil{\def\time{#1#2}}",
        r"\expandafter\expandafter\expandafter\D\pdffilemoddate{Cargo.toml}\nil",
    ));
    let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code).collect();
    assert!(!codes.contains(&"unbalanced-conditional"), "{codes:?}");
    assert_eq!(last_body(&analysis, "after"), "ok");
    assert!(names(&analysis).iter().any(|n| n == "time"), "the time part is parsed");
}

/// A macro that reverses unknown digits one at a time, its accumulator
/// growing each pass (graphics' `\GPT@Reverse`): every length is a path
/// that ends, the passes meet as one loop head, and the result is digits,
/// never a fixed count of them nor a runaway past the delimiter.
#[test]
fn digit_reversal_over_unknown_digits_converges() {
    let source = concat!(
        r"\def\empty{}\def\gobble#1{}\def\firstofone#1{#1}",
        r"\def\rev#1#2#3\nil{\ifx\empty#3\empty#2#1\expandafter\gobble\else\expandafter\firstofone\fi{\rev{#2#1}#3\nil}}",
        r"\def\zap#1{\ifx0#1\expandafter\zap\else#1\fi}",
        r"\edef\f{\the\pdflastxpos}",
        r"\edef\r{\expandafter\rev\expandafter{\expandafter}\f\nil}",
        r"\edef\z{\expandafter\zap\f\empty}",
        r"\def\after{ok}",
    );
    let cfg = crate::support::unknown_positions(crate::support::bare());
    let analysis = Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg);
    let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code).collect();
    for code in ["runaway-argument", "recursion-widened", "limit-reached", "extra-right-brace"] {
        assert!(!codes.contains(&code), "{code}: {codes:?}");
    }
    assert_eq!(last_body(&analysis, "after"), "ok");
    for name in ["r", "z"] {
        let body = last_body(&analysis, name);
        assert!(!body.contains("unknown:") && !body.contains("rev") && !body.contains("nil"), "\\{name}: {body}");
    }
    // Two digits exactly is what reading the rest as one digit gave.
    let r = last_body(&analysis, "r");
    assert!(r.contains("one of") || r.contains("unknown digits"), "{r}");
}

/// The errors, warnings and precision notes, as (code, severity, line,
/// column, message).
fn problems(analysis: &Analysis) -> Vec<(String, String, u64, u64, String)> {
    let s =
        |f: &satex::queries::query::Record, k: &str| f.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    let n = |f: &satex::queries::query::Record, k: &str| f.get(k).and_then(|v| v.as_u64()).unwrap_or_default();
    satex::linter::lint(analysis)
        .iter()
        .filter(|f| s(f, "severity") != "info" || s(f, "code") == "analysis-imprecision")
        .map(|f| (s(f, "code"), s(f, "severity"), n(f, "line"), n(f, "col"), s(f, "message")))
        .collect()
}

/// tex.web §§ 338, 396: a file that ends inside an argument is one certain
/// error at the call. `\newcommand` makes `\long` macros, so it is not
/// "Paragraph ended", and the unclosed group is the same cause. TeX drops
/// what the argument read, the `\end{document}` with it, so the job ends
/// with no `\end`, as pdflatex says: "*** (job aborted, no legal \end found)".
#[test]
fn an_argument_the_file_ends_in_is_one_error_at_the_call() {
    let analysis =
        analyze_kernel("\\newcommand{\\greet}[1]{Hello, #1!}\n\\begin{document}\n\\greet{world\n\\end{document}\n");
    // Without a class `\begin{document}` and every page the output routine
    // makes miss `\normalsize`, as pdflatex reports.
    let found: Vec<_> = problems(&analysis).into_iter().filter(|p| !p.4.contains("\\normalsize")).collect();
    assert_eq!(found.len(), 2, "{found:?}");
    let (code, severity, line, col, message) = &found[0];
    assert_eq!((code.as_str(), severity.as_str(), *line, *col), ("raised-error", "error", 3, 1), "{found:?}");
    assert!(message.starts_with("File ended while scanning use of \\greet"), "{message}");
    assert!(found[1].0 == "missing-end" && found[1].4.contains("no legal \\end found"), "{found:?}");
}

/// tex.web § 396: `\par` in the argument of a macro not `\long` is an error
/// at the call, and the `}` left behind is a second one (§ 1068, "Too many
/// }'s"), as `tex` prints for `\def\g#1{} \g{a\par}`.
#[test]
fn a_paragraph_end_in_a_short_argument_is_an_error_at_the_call() {
    let analysis = analyze_kernel("\\def\\g#1{}\n\\g{a\\par}\n");
    let found = problems(&analysis);
    assert_eq!(found.len(), 2, "{found:?}");
    let (code, severity, line, col, message) = &found[0];
    assert_eq!((code.as_str(), severity.as_str(), *line, *col), ("raised-error", "error", 2, 1), "{found:?}");
    assert!(message.starts_with("Paragraph ended before \\g was complete"), "{message}");
    assert_eq!(found[1].4, "Too many }'s", "{found:?}");
}

/// `\the` of an unknown dimension is a sign, digits, `.`, digits and `pt`
/// of category 12. A loop taking it apart a character at a time, and a
/// macro delimited by `pt`, leave the text after it intact.
#[test]
fn the_of_an_unknown_dimen_read_by_characters_keeps_what_follows() {
    let analysis = analyze(
        r"\dimen1=\pdfuniformdeviate 100000sp
          \def\eat#1{\ifx#1\stop \else \expandafter\eat\fi}
          \edef\x{\the\dimen1}
          \expandafter\eat\x\stop
          {\catcode`\P=12 \catcode`\T=12 \lccode`\P=`\p \lccode`\T=`\t
           \lowercase{\gdef\getpt#1PT}{\gdef\num{#1}}}
          \expandafter\getpt\the\dimen1
          \def\after{ok}",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"num".to_string()), "{defined:?}");
    assert_eq!(last_body(&analysis, "after"), "ok");
}

/// A box of text has the size its font's metrics give (`\showthe\wd0` in
/// pdflatex: 15.27782pt, 6.94444pt, 0.0pt), and an hbox's height and depth
/// are never negative (tex.web § 649).
#[test]
fn a_box_of_text_has_the_size_of_its_characters() {
    let analysis = analyze_kernel(
        r"\font\tenrm=cmr10 \tenrm \setbox0\hbox{abc}
          \ifdim\wd0>0pt \def\wide{}\else\def\boxnowidth{}\fi
          \ifdim\wd0>15.27pt \ifdim\wd0<15.28pt \def\exact{}\fi\fi
          \ifdim\ht0<0pt \def\boxneg{}\fi \ifdim\dp0<0pt \def\boxneg{}\fi
          \ifdim\ht0>6.94pt \def\high{}\fi",
    );
    let defined = names(&analysis);
    for name in ["wide", "exact", "high"] {
        assert!(defined.contains(&name.to_string()), "{name}: {defined:?}");
    }
    assert!(!defined.iter().any(|n| n == "boxnowidth" || n == "boxneg"), "{defined:?}");
}

/// Inline math of plain characters adds their boxes: `$N$` is 9.12497pt
/// wide (with its italic correction) and 6.83331pt high in pdflatex.
/// Math satex does not follow still leaves the height non-negative.
#[test]
fn inline_math_of_characters_has_a_bounded_size() {
    let analysis = analyze_kernel(
        r"\setbox0\hbox{$N$}
          \ifdim\wd0>8pt \ifdim\wd0<9.13pt \def\wide{}\fi\fi
          \ifdim\ht0>6.83pt \ifdim\ht0<6.84pt \def\high{}\fi\fi
          \setbox2\hbox{$\alpha_i^2$}
          \ifdim\ht2<0pt \def\boxneg{}\fi \ifdim\dp2<0pt \def\boxneg{}\fi",
    );
    let defined = names(&analysis);
    for name in ["wide", "high"] {
        assert!(defined.contains(&name.to_string()), "{name}: {defined:?}");
    }
    assert!(!defined.iter().any(|n| n == "boxneg"), "{defined:?}");
}

/// A loop counting the characters of `\the` of an unknown dimension
/// cannot know the count: it is a range or unknown, never one number.
#[test]
fn a_character_loop_over_an_unknown_dimen_leaves_one_path() {
    let analysis = analyze(
        r"\dimen1=\pdfuniformdeviate 100000sp \count1=0
          \def\eat#1{\ifx#1\stop \else \advance\count1 1 \expandafter\eat\fi}
          \edef\x{\the\dimen1}
          \expandafter\eat\x\stop
          \edef\n{\the\count1}",
    );
    let n = last_body(&analysis, "n");
    assert!(n.parse::<i64>().is_err(), "an exact count: {n}");
}

/// Two rests printed by one macro are two texts: a test on the first
/// teaches nothing about the second.
#[test]
fn a_test_on_one_rest_leaves_another_alone() {
    let analysis = analyze(
        r"\dimen1=-\pdfuniformdeviate 100000sp \advance\dimen1 50000sp
          \dimen2=-\pdfuniformdeviate 100000sp \advance\dimen2 50000sp
          \def\pr{\the\dimen1;\the\dimen2;}
          \edef\p{\pr}
          \def\a#1#2{\ifx#2.\expandafter\b\fi}
          \def\b#1;#2#3{\ifx#3.\else\gdef\mixed{}\fi}
          \expandafter\a\p",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"mixed".to_string()), "{defined:?}");
}

/// The box sizes an article document leaves in `\out`.
fn article_sizes(body: &str) -> String {
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let source = format!("\\documentclass{{article}}\\begin{{document}}{body}\\end{{document}}");
    last_body(&Machine::analyze(&source, None, &cfg), "out")
}

/// A paragraph in a `\vbox` is broken into lines (tex.web §§ 813-890) and
/// stacked with interline glue (§ 679). `\showthe` in pdflatex: 16.30554pt,
/// 0.0pt, 113.81102pt.
#[test]
fn a_paragraph_with_a_forced_break_has_its_lines_height() {
    let out = article_sizes(r"\setbox0\vbox{\hsize=4cm p\\r}\xdef\out{\the\ht0/\the\dp0/\the\wd0}");
    assert_eq!(out, "16.30554pt/0.0pt/113.81102pt");
}

/// LaTeX's `\par` after `\strut` asks `\lastnodetype` (a character: 0 or
/// 7, never 11) and may add `\hskip0pt`; § 816 makes a final glue
/// `\penalty10000`, no breakpoint. With finite stretch (TikZ's `align=center`)
/// it stays one line. pdflatex: 8.39996pt, 3.60004pt, 56.9055pt.
#[test]
fn a_final_glue_is_no_breakpoint() {
    let skips = r"\leftskip0pt plus2em\rightskip0pt plus2em\parfillskip=0pt ";
    let out = article_sizes(&format!(
        r"\setbox0\vbox{{\hsize=2cm{skips}B\strut\par}}\xdef\out{{\the\ht0/\the\dp0/\the\wd0}}"
    ));
    assert_eq!(out, "8.39996pt/3.60004pt/56.9055pt");
    let out = article_sizes(&format!(
        r"\setbox0\vbox{{\hsize=2cm{skips}B\hskip3pt\par}}\xdef\out{{\the\ht0/\the\dp0/\the\wd0}}"
    ));
    assert_eq!(out, "6.83331pt/0.0pt/56.9055pt");
    // 3pt short of the line with 2em of stretch: badness 0 (§ 108), one
    // line beats any break (§ 859). pdflatex: 6.94444pt, 0.0pt, 26.88893pt.
    let out = article_sizes(&format!(
        r"\setbox2\hbox{{ab cd}}\setbox0\vbox{{\hsize=\wd2 \advance\hsize 3pt{skips}\noindent ab cd\par}}\xdef\out{{\the\ht0/\the\dp0/\the\wd0}}"
    ));
    assert_eq!(out, "6.94444pt/0.0pt/26.88893pt");
}

/// pdfTeX's `\pdfendlink` and `\pdfstartlink` append a whatsit (pdfTeX
/// manual): `\unskip` after a link takes nothing. pdflatex: 9, 7.50002pt.
#[test]
fn a_link_ends_in_a_whatsit() {
    let out = article_sizes(
        r"\setbox0\hbox{\pdfstartlink user{/S}A\pdfendlink\xdef\t{\the\lastnodetype}\unskip}\xdef\out{\t/\the\wd0}",
    );
    assert_eq!(out, "9/7.50002pt");
}

/// A font one path loaded is that font or `\relax` after the join: neither
/// expands, so `\selectfont`'s `\xdef\font@name{\csname…\endcsname}` keeps
/// the name and the parbox's paragraph stays horizontal. pdflatex: H.
#[test]
fn a_font_loaded_on_one_path_keeps_its_name() {
    let out = article_sizes(
        r"\ifnum\pdfuniformdeviate2=0 \textsc{a}\fi
          \setbox0\hbox{\parbox{3cm}{\textsc{One}\ifvmode\xdef\out{V}\else\xdef\out{H}\fi}}",
    );
    assert_eq!(out, "H");
}

/// `\ifx` of a macro of printed digits that may be none against one of
/// `\relax`: never equal, empty or not (tex.web § 507). pdflatex: F.
#[test]
fn digits_that_may_be_none_never_equal_a_command() {
    let out = article_sizes(
        r"\setbox0\hbox{\the\pdfrandomseed}\edef\w{\the\wd0}\def\a#1#2.#3\end{\def\r{#2}}\expandafter\a\w\end
          \def\e{\relax}\ifx\r\e\xdef\out{T}\else\xdef\out{F}\fi",
    );
    assert_eq!(out, "F");
}

/// Expanding `\ifdim\lastkern` inside a word does not end it: `A` and `V`
/// still kern (tex.web §§ 1034-1036), as csquotes relies on. A `\write`
/// is a whatsit, nothing after `\immediate` (§§ 1348, 1375); a font
/// setting is nothing. pdflatex: 13.8889pt twice, -1, 9, -1.
#[test]
fn expansion_inside_a_word_keeps_its_kerning() {
    let out = article_sizes(
        r"\setbox0\hbox{AV}\xdef\a{\the\wd0}\setbox0\hbox{A\ifdim\lastkern=0pt \fi V}\xdef\b{\the\wd0}
          \setbox0\hbox{\immediate\write-1{x}\xdef\c{\the\lastnodetype}}
          \setbox0\hbox{\write-1{x}\xdef\d{\the\lastnodetype}}
          \setbox0\hbox{\pdffontexpand\font 20 20 5 autoexpand\xdef\e{\the\lastnodetype}}\xdef\out{\a/\b/\c/\d/\e}",
    );
    assert_eq!(out, "13.8889pt/13.8889pt/-1/9/-1");
}

/// A centred minipage of two short lines is a `\vcenter` on the axis
/// (tex.web § 736): pdflatex gives 12.94444pt, 7.94444pt, 85.35826pt. Two
/// paragraphs stack the same way.
#[test]
fn a_minipage_of_two_lines_has_its_exact_size() {
    let out =
        article_sizes(r"\setbox0\hbox{\begin{minipage}{3cm}ab\\cg\end{minipage}}\xdef\out{\the\ht0/\the\dp0/\the\wd0}");
    assert_eq!(out, "12.94444pt/7.94444pt/85.35826pt");
    let out = article_sizes(r"\setbox0\vbox{\hsize=4cm p\par r}\xdef\out{\the\ht0/\the\dp0/\the\wd0}");
    assert_eq!(out, "16.30554pt/0.0pt/113.81102pt");
}

/// Where the line width is not known, the breaks are not either: the
/// height is a range from one line to one per breakpoint (four words, nine
/// breakpoints with hyphenation, ten lines), that count rounded up to a power of
/// two (16 lines of 12pt at most: a word typed into the paragraph then leaves the
/// bound as it was, see `incremental::letters_typed_into_a_paragraph_of_unknown_lines…`),
/// never one number and never negative.
#[test]
fn a_paragraph_of_uncertain_breaks_has_a_bounded_height() {
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(
        r"\documentclass{article}\begin{document}
          \setbox0\vbox{\hsize=\pdfuniformdeviate 300pt aa bb cc dd}
          \ifdim\ht0<0pt \gdef\negative{}\fi \ifdim\ht0>192pt \gdef\high{}\fi
          \xdef\out{\the\ht0}\end{document}",
        None,
        &cfg,
    );
    let out = last_body(&analysis, "out");
    assert!(out.contains("unknown"), "{out}");
    let defined = names(&analysis);
    assert!(!defined.iter().any(|n| n == "negative" || n == "high"), "{defined:?}");
}

/// Past `limits.choices` the reversal of unknown digits still gives an
/// over-approximation: never an empty or partial body without notice.
#[test]
fn digit_reversal_past_the_choices_limit_is_not_empty() {
    for choices in [4, 8] {
        let cfg = Config {
            limits: satex::project::config::Limits { choices, ..crate::support::bare().limits },
            ..crate::support::bare()
        };
        let analysis = Machine::analyze(
            &format!(
                "{PRELUDE}{}",
                concat!(
                    r"\def\empty{}\def\gobble#1{}\def\firstofone#1{#1}",
                    r"\def\rev#1#2#3\nil{\ifx\empty#3\empty#2#1\expandafter\gobble\else\expandafter\firstofone\fi{\rev{#2#1}#3\nil}}",
                    r"\count1=\pdfuniformdeviate 2000000000 \advance\count1 by -1000000000 ",
                    r"\edef\h{\the\count1}",
                    r"\edef\q{\expandafter\rev\expandafter{\expandafter}\h\nil}",
                )
            ),
            None,
            &cfg,
        );
        let q = last_body(&analysis, "q");
        let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code).collect();
        assert!(!q.is_empty(), "choices {choices}: \\q is empty, {codes:?}");
        assert!(q.contains("one of") || q.contains("unknown"), "choices {choices}: \\q is {q}");
    }
}

/// tex.web deviations, each checked against pdfTeX (`target/scratch/tw/u*.tex`).
const TEXWEB: &[crate::support::BodyRow] = &[
    // § 1069: a `}` that meets `\begingroup` is deleted; the group stays open.
    (
        "brace_meeting_begingroup_is_deleted",
        r"\begingroup } \def\y{b} \endgroup \ifx\y\undefined\def\r{u}\else\def\r{d}\fi",
        &[("r", "u")],
    ),
    // § 1064: `\endgroup` meeting `{` inserts `}`, then closes its own group.
    (
        "endgroup_meeting_brace_inserts_one",
        r"\begingroup{\endgroup \def\y{b}}\ifx\y\undefined\def\r{u}\else\def\r{d}\fi",
        &[("r", "d")],
    ),
    // § 1193: a `$` meeting `{` in math inserts `}`, then ends the math.
    (
        "math_shift_meeting_brace_inserts_one",
        r"\catcode`\$=3 $a{\def\y{b}$\ifx\y\undefined\def\r{u}\else\def\r{d}\fi",
        &[("r", "u")],
    ),
    // § 59: `\meaning` and `\detokenize` print to a string, raw characters.
    (
        "meaning_and_detokenize_print_raw_characters",
        r"\def\c#1{\ifx#1\end\else\advance\count1 1 \expandafter\c\fi}{\catcode1=12 \gdef\x{^^A}}\edef\y{\meaning\x}\expandafter\c\y\end\edef\a{\the\count1}\count1=0 \edef\d{\detokenize{^^e9^^c3}}\expandafter\c\d\end\edef\b{\the\count1}",
        &[("a", "9"), ("b", "2")],
    ),
    // etex.ch `pseudo_start` splits the raw string at `\newlinechar`.
    (
        "scantokens_splits_at_an_unprintable_newlinechar",
        r"{\catcode1=12 \gdef\x{a^^Ab}}\newlinechar=1 \everyeof{\noexpand}\edef\r{\expandafter\scantokens\expandafter{\x}}",
        &[("r", "a b ")],
    ),
    // A write to a stream not known adds a line of unknown text to each
    // open file: the lines known before it stay.
    (
        "a_write_to_an_unknown_stream_keeps_the_known_lines",
        r"\immediate\openout3=twun.tex \immediate\write3{a}\immediate\write\numexpr\pdfuniformdeviate2+3\relax{b}\immediate\closeout3 \openin1=twun.tex \read1 to\x",
        &[("x", "a ")],
    ),
    // § 59: a file line breaks at `\newlinechar` before `^^` notation.
    (
        "write_splits_at_an_unprintable_newlinechar",
        r"\newlinechar=10 \immediate\openout3=twnl.tex \immediate\write3{a^^Jb}\immediate\closeout3 \openin1=twnl.tex \read1 to\x \read1 to\y",
        &[("x", "a "), ("y", "b ")],
    ),
    // §§ 63, 262: `\escapechar`, and a space after `\@` when `@` is a letter now.
    (
        "scantokens_prints_with_escapechar_and_current_letters",
        r"\def\t{\@x}\catcode`\@=11 \def\@{AT}\def\@x{WRONG}\everyeof{\noexpand}\edef\r{\expandafter\scantokens\expandafter{\t}}{\escapechar=-1 \xdef\s{\scantokens{\relax}}}",
        &[("r", "ATx "), ("s", "relax ")],
    ),
    // § 483: an unmatched `}` aborts the line `\read` reads.
    (
        "read_drops_the_line_after_an_unmatched_brace",
        r"\begingroup\lccode`\]=`\} \lowercase{\endgroup\def\rb{]}}\immediate\openout3=twrb.tex \immediate\write3{a\rb b}\immediate\closeout3 \openin1=twrb.tex \read1 to\x",
        &[("x", "a")],
    ),
    // § 1212: a prefix before a non-assignment is dropped.
    (
        "prefix_before_a_non_assignment_is_dropped",
        r"\begingroup\global\hskip1pt \def\x{a}\endgroup\ifx\x\undefined\def\r{u}\else\def\r{d}\fi",
        &[("r", "u")],
    ),
    // §§ 405, 443: a name or active character `\let` to a space is a spacer.
    (
        "implicit_spaces_are_spacers",
        r"\def\:{\let\sp= }\: \catcode`\~=13 \let~= \sp \count0~=7 \count1 \sp=6 \count2\sp=5 \edef\r{\the\count0,\the\count1,\the\count2}",
        &[("r", "7,6,5")],
    ),
    // etex.ch `scan_expr` swallows any `cur_cmd = relax`.
    ("numexpr_swallows_an_active_relax", r"\catcode`\~=13 \let~\relax \edef\x{\the\numexpr1~}", &[("x", "1")]),
    // § 288 `prepare_mag` resets an illegal `\mag` to 1000.
    ("true_resets_an_illegal_mag", r"\mag=0 \dimen0=1truept \edef\m{\the\mag}", &[("m", "1000")]),
];

#[test]
fn texweb_deviations_agree_with_tex() {
    crate::support::body_rows(TEXWEB, analyze);
}

#[test]
fn immediate_covers_only_the_next_command() {
    // tex.web § 1375: `\immediate\relax\write` is a deferred write.
    let analysis = analyze(
        r"\immediate\openout3=twim.tex \immediate\relax\write3{x}\immediate\closeout3 \openin1=twim.tex \read1 to\y",
    );
    assert_ne!(body(&analysis, "y"), "x ");
}

#[test]
fn if_tells_a_control_sequence_from_char_256() {
    // tex.web § 506; XeTeX's `too_big_usv` is past every character (probed with xetex).
    let cfg = Config { engine: Some(satex::project::config::Engine::XeTeX), ..crate::support::bare() };
    let analysis =
        Machine::analyze(&format!("{PRELUDE}\\if \u{100}\\relax\\def\\r{{T}}\\else\\def\\r{{F}}\\fi"), None, &cfg);
    assert_eq!(body(&analysis, "r"), "F");
}

/// An image is its PDF page's crop box, else its media box (the pdfTeX
/// manual, "Graphics"): pdflatex gives 10.0375pt square.
/// `\ ` in math is glue, no atom (tex.web § 1045), as `\hskip` is. It lost the
/// box's width instead: `~` in a TikZ node's formula left the node's size
/// unknown, and every path drawn from that node forked in pgfmath.
/// pdflatex: 9.0486pt.
#[test]
fn a_control_space_in_math_keeps_the_width() {
    assert_eq!(article_sizes(r"\setbox0\hbox{$x\ $}\xdef\out{\the\wd0}"), "9.0486pt");
}

/// `\unhbox` uncovers the box's last node (tex.web § 1110), and whether a
/// character node is a ligature comes along. It was forgotten, so microtype's
/// probe on LuaTeX (`\unhbox … \ifnum\lastnodetype=7`) forked at each token of
/// every list item. pdflatex: 0, then 7.
#[test]
fn unboxing_keeps_whether_the_last_node_is_a_ligature() {
    let probe = |text: &str| {
        article_sizes(&format!(r"\setbox0\hbox{{{text}}}\setbox1\hbox{{\unhbox0 \xdef\out{{\the\lastnodetype}}}}"))
    };
    assert_eq!(probe("F"), "0");
    assert_eq!(probe("fi"), "7");
}

#[test]
fn a_pdf_image_has_its_page_size() {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/documents/includegraphics/title-banner-image.pdf");
    let raw = article_sizes(&format!(
        r"\pdfximage{{{file}}}\setbox0\hbox{{\pdfrefximage\pdflastximage}}\xdef\out{{\the\wd0/\the\ht0/\the\dp0}}"
    ));
    assert_eq!(raw, "10.0375pt/10.0375pt/0.0pt");
}

/// An `\halign`'s rows are packed naturally (tex.web §§ 796, 799), so its
/// height and depth are never negative, and exact where its entries are
/// known. pdflatex: 18.30554pt/0.0pt/11.55557pt, 16.30554pt/0.0pt/50.0pt,
/// 6.94444pt/1.94444pt for two columns.
#[test]
fn an_halign_of_two_rows_has_its_exact_height() {
    let out = article_sizes(
        r"\setbox0\vbox{\tabskip=3pt\halign{\hfil#\hfil\cr g\cr\noalign{\kern2pt}b\cr}}\xdef\out{\the\ht0/\the\dp0/\the\wd0}",
    );
    assert_eq!(out, "18.30554pt/0.0pt/11.55557pt");
    let out = article_sizes(r"\setbox0\vbox{\halign to 50pt{#\cr g\cr b\cr}}\xdef\out{\the\ht0/\the\dp0/\the\wd0}");
    assert_eq!(out, "16.30554pt/0.0pt/50.0pt");
    let out = article_sizes(r"\setbox0\vbox{\halign{#&#\cr g&b\cr}}\xdef\out{\the\ht0/\the\dp0}");
    assert_eq!(out, "6.94444pt/1.94444pt");
}

/// tex.web § 372: `\meaning` of a name built from unknown digits is the
/// meaning of a name of its family it may spell, or `\relax`: a path each,
/// so the text is one of those two, never unknown text.
#[test]
fn meaning_of_a_built_name_is_a_family_member_or_relax() {
    let source = r"\expandafter\def\csname zq1\endcsname#1#2{}
        \edef\h{\number\pdfuniformdeviate 20}
        \edef\out{\expandafter\meaning\csname zq\h\endcsname}";
    let text = out(source);
    assert!(!text.contains("text of") && text.contains("one of"), "{text}");
}

/// A family member defined after the family was looked up once is one of
/// its meanings at the next lookup: the name index catches up.
#[test]
fn a_family_member_defined_later_is_found_at_the_next_build() {
    let source = r"\expandafter\def\csname zq1\endcsname#1#2{}
        \edef\h{\number\pdfuniformdeviate 20}
        \edef\before{\expandafter\meaning\csname zq\h\endcsname}
        \expandafter\def\csname zq2\endcsname{later}
        \edef\out{\expandafter\meaning\csname zq\h\endcsname}";
    let analysis = analyze(source);
    let members = |name: &str| last_body(&analysis, name).matches(", ").count() + 1;
    assert_eq!(members("out"), members("before") + 1, "{}", last_body(&analysis, "out"));
}

/// tex.web § 294: `\meaning` prints unknown text in a body as characters
/// of its class, never as the name that stands for it, so a delimited
/// split of the meaning sees only the real delimiters (xcolor's sanitize).
#[test]
fn meaning_of_an_unknown_body_hides_no_delimiter() {
    let analysis = analyze(
        r"\edef\a{x\number\pdfuniformdeviate 9 y}\def\b#1:#2:#3\stop{\def\c{#3}}\expandafter\b\meaning\a:\stop",
    );
    assert_eq!(last_body(&analysis, "c"), "");
}

/// tex.web § 392: inside a group of a delimited argument no delimiter
/// matches, so unknown digits there (a `,` among their class) leave where
/// the argument ends known. The argument read stays typed, not untyped.
#[test]
fn unknown_digits_in_a_group_leave_a_delimited_argument_exact() {
    let analysis = analyze(concat!(
        r"\dimen0=\pdfuniformdeviate 100000sp \advance\dimen0 by -50000sp ",
        r"\def\grab#1,#2\stop{\gdef\first{#1}\gdef\second{#2}}",
        r"\expandafter\grab\expandafter{\the\dimen0}\relax\penalty\fi\else\ifx\iftrue\hbox\vbox\kern\hskip\vskip,tail\stop",
        r"\gdef\reached{}",
    ));
    assert_eq!(last_body(&analysis, "second"), "tail");
    assert!(names(&analysis).iter().any(|n| n == "reached"), "the end was reached");
    assert_eq!(analysis.untyped, 0, "every unknown is typed");
}

/// A name `\string` prints under an unknown `\escapechar` is at most one
/// character and then the name (tex.web §§ 63, 464): a delimited scan for
/// text the name spells (expl3's file name cleanup) finds it there, and
/// what follows the delimiter stays known on every path.
#[test]
fn a_name_printed_under_an_unknown_escapechar_keeps_its_characters() {
    let analysis = analyze(
        r"\escapechar=\pdfuniformdeviate 256
          \edef\marker{\detokenize{key=}}
          \def\x#1{\def\strip##1#1##2\stop{\def\rest{##2}}}\expandafter\x\expandafter{\marker}
          \expandafter\strip\string\key=value\stop
          \def\expected{value}
          \ifx\rest\expected \def\same{}\else \def\differs{}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"same".to_string()), "{defined:?}");
    assert!(!defined.contains(&"differs".to_string()), "{defined:?}");
    assert!(analysis.forks <= 2, "{} forks", analysis.forks);
}

/// tex.web § 1068: a `}` at the bottom level is deleted with "Too many }'s".
#[test]
fn a_right_brace_with_no_group_is_an_error() {
    let stray = analyze(r"\def\a{1} } \def\b{2}");
    assert_eq!(diagnosed(&stray, "too-many-braces").len(), 1);
    let balanced = analyze(r"{\def\a{1}} \def\b{2}");
    assert!(diagnosed(&balanced, "too-many-braces").is_empty());
}

/// tex.web § 1046: `^` and `_` outside math mode insert the `$` they lack.
#[test]
fn a_script_outside_math_is_an_error() {
    let text = analyze(r"\catcode`\_=8 a_b");
    assert_eq!(diagnosed(&text, "script-outside-math").len(), 1);
    let math = analyze(r"\catcode`\_=8 \catcode`\$=3 $a_b^c$");
    assert!(diagnosed(&math, "script-outside-math").is_empty());
    let boxed = analyze(r"\catcode`\_=8 \catcode`\$=3 \catcode`\{=1 \catcode`\}=2 $\hbox{$a_b$}$");
    assert!(diagnosed(&boxed, "script-outside-math").is_empty());
}

/// tex.web §§ 1046-1047: the missing `$` is found for a math-only primitive
/// in the document's text and for `\par` in math, also from a macro body.
/// Pins the shortcut that skips the check only for library text outside math.
#[test]
fn a_missing_dollar_is_found_in_text_and_in_math() {
    let text = analyze(r#"a\mathchar"141 b"#);
    assert_eq!(diagnosed(&text, "script-outside-math").len(), 1);
    let math = analyze(r"\catcode`\$=3 \catcode`\{=1 \catcode`\}=2 \def\p{\par}$a\p b$");
    assert_eq!(diagnosed(&math, "missing-dollar").len(), 1);
}

/// tex.web § 1128: an `&` read where no alignment is open is an error; in
/// an alignment's cell it ends the cell.
#[test]
fn an_alignment_tab_outside_an_alignment_is_an_error() {
    let text = analyze(r"\catcode`\&=4 a&b");
    assert_eq!(diagnosed(&text, "misplaced-tab").len(), 1);
    let cell = analyze(r"\catcode`\&=4 \catcode`\#=6 \catcode`\{=1 \catcode`\}=2 \halign{#&#\cr a&b\cr}");
    assert!(diagnosed(&cell, "misplaced-tab").is_empty());
}

/// tex.web § 459: a number with no unit after it is "Illegal unit of
/// measure (pt inserted)"; § 456 the same for `mu`.
#[test]
fn a_dimension_without_a_unit_is_an_error() {
    let bare = analyze(r"\dimen0=3 \relax");
    assert_eq!(diagnosed(&bare, "illegal-unit"), ["Illegal unit of measure (pt inserted)"]);
    let mu = analyze(r"\muskip0=3 \relax");
    assert_eq!(diagnosed(&mu, "illegal-unit"), ["Illegal unit of measure (mu inserted)"]);
    let fine = analyze(r"\dimen0=3pt \dimen1=1.5 truecm \dimen2=2\dimen0 \muskip0=3mu \skip0=1pt plus 2fil");
    assert!(diagnosed(&fine, "illegal-unit").is_empty());
}

/// A loop summary widens only the bounds its passes moved: a counter
/// counted up from 0 stays non-negative, and a name the loop may have
/// defined stays a digits macro or undefined.
#[test]
fn a_summarized_loop_keeps_the_bounds_no_pass_moved() {
    let analysis = analyze(
        r"\countdef\i=200 \countdef\n=201 \n=\pdfelapsedtime \i=0
          \def\lp{\ifnum\i<\n \advance\i1 \expandafter\edef\csname f\the\i\endcsname{\the\i}\relax\expandafter\lp\fi}\lp
          \ifnum\i<0 \def\neg{}\fi \ifnum\csname f2\endcsname<0 \def\below{}\fi",
    );
    let defined = names(&analysis);
    assert!(!defined.contains(&"neg".to_string()), "{defined:?}");
}

/// Intuition: `\sep 1` after `\sep` and a number of 11000..11999 is met at once: every
/// value is spelled with a leading `1`, so TeX's match is decided and the argument is `x`.
/// Bug pinned (H5, l3fp's `\__fp_exp_after_normal:Nwwwww` over `\int_value:w 1 #4`): the
/// read forked on whether the text begins with `1`. The arm where it does not is no run, and
/// once the site's forks were spent the read took that arm alone: it read on past the real
/// end, ran away, and every value of `\fp_eval:n{\a*\b}` was lost.
#[test]
fn digits_every_value_of_which_begins_a_delimiter_end_the_argument_there() {
    let analysis = analyze(
        r"\count1=\pdfuniformdeviate 1000 \advance\count1 by 11000 \def\a#1\sep 1#2\sep{\xdef\got{#1/#2}}
          \edef\b{\noexpand\a x\noexpand\sep\the\count1 \noexpand\sep}\b",
    );
    assert_eq!(analysis.peak_paths, 1, "no path parts on a decided match");
    assert!(diagnosed(&analysis, "raised-error").is_empty(), "{:?}", diagnosed(&analysis, "raised-error"));
    assert!(body(&analysis, "got").starts_with("x/"), "{}", body(&analysis, "got"));
}

/// Typed text that cannot hold a whole delimiter (other characters, and
/// `|\End` names a control sequence) meets it only where it ends in its
/// start: the argument never ends inside the text, so `\End` is not left
/// behind to run (hyperref's `\HyPsd@RemoveMask` on an unknown page label).
/// Library code, as there: only its arm that ran away is refuted
/// (`analysis.assume_compiles`).
#[test]
fn a_delimiter_only_straddles_text_that_cannot_hold_it() {
    let lib =
        crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-straddle-{}", std::process::id())));
    std::fs::write(
        lib.join("rm.tex"),
        "\\catcode`\\|=12 \\count1=\\pdfuniformdeviate 100 \
         \\def\\s{}\\def\\l{\\edef\\s{\\s|}\\advance\\count1 -1 \\ifnum\\count1>0 \\expandafter\\l\\fi}\\l \
         \\def\\rm|#1|\\End#2{\\def#2{#1}}\\expandafter\\rm\\expandafter|\\s\\End\\r\n",
    )
    .unwrap();
    let mut cfg = crate::support::bare();
    cfg.load.inputs = true;
    let source = format!("{PRELUDE}\\input {}/rm.tex ", crate::support::tex_path(&lib));
    let analysis = Machine::analyze(&source, None, &cfg);
    assert!(crate::support::defined(&analysis, "r"), "the argument ends where `|` ends the text");
    assert!(crate::support::undefined(&analysis, "End"), "`\\End` is never an argument");
}

/// `\s` holds `fill` an unknown number of times (at least once), then
/// `\rm` reads it up to `delimiter` and defines the token after it.
fn delimited_over_unknown_repeats(fill: &str, delimiter: &str) -> Analysis {
    analyze(&format!(
        "\\catcode`\\|=12 \\catcode`\\!=12 \\count1=\\pdfuniformdeviate 100 \
         \\def\\s{{}}\\def\\l{{\\edef\\s{{\\s {fill}}}\\advance\\count1 -1 \\ifnum\\count1>0 \\expandafter\\l\\fi}}\\l \
         \\def\\rm!#1{delimiter}#2{{\\def#2{{#1}}}}\\expandafter\\rm\\expandafter!\\s {delimiter}\\r"
    ))
}

/// Edge cases: a delimiter of several tokens, a control sequence alone,
/// text whose class holds none of it: the argument is all the text.
#[test]
fn a_delimiter_the_text_cannot_hold_is_met_after_it() {
    for (fill, delimiter) in [("a", "\\End"), ("|", "\\End"), ("a", "|\\End"), ("|", "||\\End"), ("a|", "|\\End")] {
        let analysis = delimited_over_unknown_repeats(fill, delimiter);
        let case = format!("{fill} then {delimiter}");
        assert!(crate::support::defined(&analysis, "r"), "{case}: the argument ends at the delimiter after the text");
        assert!(crate::support::undefined(&analysis, "End"), "{case}: `\\End` is never an argument");
    }
}

/// A delimiter inside braces never matches (tex.web § 392): text whose
/// texts hold it only in a group is read on to the real one.
#[test]
fn a_delimiter_in_braces_of_unknown_text_is_no_end() {
    let analysis = delimited_over_unknown_repeats("{|}", "|\\End");
    assert!(crate::support::defined(&analysis, "r"), "the argument ends after the braced texts");
}

/// A recursion that cuts the rest its own call put back, level after
/// level, reads that rest on instead of parting again: it ends, and
/// what follows runs (hyperref's `\HyPsd@GlyphProcess` over unknown text).
#[test]
fn a_recursion_over_its_own_rest_ends() {
    let analysis = analyze(
        "\\catcode`\\!=12 \\catcode`\\>=12 \\count1=\\pdfuniformdeviate 100 \
         \\def\\s{}\\def\\l{\\edef\\s{\\s!}\\advance\\count1 -1 \\ifnum\\count1>0 \\expandafter\\l\\fi}\\l \
         \\def\\p#1>#2\\end{\\ifx\\relax#2\\relax\\else\\p#2\\end\\fi}\\expandafter\\p\\s>\\end \\def\\done{}",
    );
    assert!(crate::support::defined(&analysis, "done"), "the recursion ends");
}

/// Mutation over delimiter and text: wherever TeX ends the argument at
/// the delimiter after the text for every count, so does satex, and
/// text that may hold the delimiter still may end it (a path that does).
#[test]
fn delimiters_over_unknown_text_agree_with_tex() {
    let fills = ["a", "|", "||", "a|", "|a", "!"];
    let delimiters = ["\\End", "|\\End", "||\\End", "a\\End", "|a\\End", "!\\End"];
    for fill in fills {
        for delimiter in delimiters {
            let analysis = delimited_over_unknown_repeats(fill, delimiter);
            let case = format!("{fill} then {delimiter}");
            // Without `\End` in the text TeX finds the delimiter only at
            // its end, whatever the count: `#2` is `\r`.
            assert!(crate::support::defined(&analysis, "r"), "{case}: TeX defines \\r");
            assert!(crate::support::undefined(&analysis, "End"), "{case}: TeX never defines \\End");
        }
    }
}

/// Places the model (semantics/mapping.md, D1-D11) found less sound than
/// it: each run here must keep the outcome the model keeps.
mod model_deviations {
    use super::PRELUDE;
    use crate::support::diagnosed;
    use satex::analysis::machine::{Analysis, Machine};
    use satex::project::config::{Config, Limits, Load, Texmf};

    /// Plain TeX with `limits` changed: no format, no inputs.
    fn run(source: &str, limits: impl Fn(&mut Limits)) -> Analysis {
        let mut cfg = Config {
            load: Load { packages: false, classes: false, inputs: false, format: false, ..Default::default() },
            texmf: Texmf { kpsewhich: false, ..Default::default() },
            ..crate::support::config()
        };
        limits(&mut cfg.limits);
        Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg)
    }

    /// The bodies of every definition of `\R`.
    fn bodies(analysis: &Analysis) -> Vec<String> {
        analysis
            .facts
            .defs
            .iter()
            .filter(|d| analysis.interner.name(d.name) == "R")
            .filter_map(|d| d.mac.as_ref())
            .map(|m| satex::engine::tex::detokenize(&m.replacement_text, &analysis.interner).trim().to_string())
            .collect()
    }

    /// D6, D9: past the choices, a conditional's arms run as `may_run`.
    /// What they may assign is no longer the value before.
    #[test]
    fn widened_arms_may_assign_every_kind() {
        let rows = [
            ("skip", r"\skip1=0pt \ifnum\pdfuniformdeviate2=0 \skip1=5pt\fi\edef\R{\the\skip1}", "0.0pt"),
            ("toks", r"\toks1={a}\ifnum\pdfuniformdeviate2=0 \toks1={b}\fi\edef\R{\the\toks1}", "a"),
            ("catcode", r"\ifnum\pdfuniformdeviate2=0 \catcode`\A=12 \fi\edef\R{\the\catcode`\A}", "11"),
            (
                "parameter",
                r"\escapechar=92 \ifnum\pdfuniformdeviate2=0 \escapechar=-1 \fi\edef\R{\the\escapechar}",
                "92",
            ),
            ("gdef in a group", r"\def\x{a}\ifnum\pdfuniformdeviate2=0 {\gdef\x{b}}\fi\edef\R{\x}", "a"),
            ("xdef in a group", r"\def\x{a}\ifnum\pdfuniformdeviate2=0 {\xdef\x{b}}\fi\edef\R{\x}", "a"),
            (
                "csname",
                r"\def\x{a}\ifnum\pdfuniformdeviate2=0 \expandafter\def\csname x\endcsname{b}\fi\edef\R{\x}",
                "a",
            ),
            (
                "register by name",
                r"\def\n{1}\count1=0 \ifnum\pdfuniformdeviate2=0 \count\n=5 \fi\edef\R{\the\count1}",
                "0",
            ),
            (
                "register after a value",
                r"\count2=0 \ifnum\pdfuniformdeviate2=0 \count1=5\count2=3 \fi\edef\R{\the\count2}",
                "0",
            ),
            (
                "register after a read",
                r"\countdef\m=22 \m=0 \ifnum\pdfuniformdeviate2=0 \edef\y{\the\count1}\m=3 \fi\edef\R{\the\m}",
                "0",
            ),
            (
                "advanced by name",
                r"\countdef\m=22 \m=0 \ifnum\pdfuniformdeviate2=0 \global\advance\m by 1 \fi\edef\R{\the\m}",
                "0",
            ),
        ];
        let wrong: Vec<String> = rows
            .iter()
            .filter_map(|(what, source, before)| {
                let got = bodies(&run(source, |l| l.choices = 0));
                got.iter().all(|b| b == before).then(|| format!("{what}: {got:?}"))
            })
            .collect();
        assert!(wrong.is_empty(), "kept the value before: {wrong:?}");
    }

    /// D6: a register the arms only read (`\the`, `\number`, a test, the
    /// value of an assignment) keeps its value, and one they set in a group
    /// they close gets it back. LaTeX's `\m@ne` havocked so made
    /// `\escapechar\m@ne` unknown and every `\string` after it.
    #[test]
    fn widened_arms_keep_registers_they_only_read() {
        let rows = [
            (
                "constant read by name",
                r"\countdef\m=22 \m=-1 \ifnum\pdfuniformdeviate2=0 \escapechar\m \count1=\m \advance\count1\m
                  \edef\y{\the\m\number\m}\ifnum\m<0 \fi\fi\edef\R{\the\m}",
                "-1",
            ),
            (
                "register read by number",
                r"\count2=7 \countdef\n=3 \n=\pdfuniformdeviate 9
                  \ifnum\pdfuniformdeviate2=0 \edef\y{\the\count\n}\ifnum\count\n>0 \fi\fi\edef\R{\the\count2}",
                "7",
            ),
            ("set in a group", r"\count1=0 \ifnum\pdfuniformdeviate2=0 {\count1=5 }\fi\edef\R{\the\count1}", "0"),
            (
                "escape char from a constant",
                r"\countdef\m=22 \m=-1 \ifnum\pdfuniformdeviate2=0 \escapechar\m\fi\escapechar\m\edef\R{\string\relax}",
                "relax",
            ),
        ];
        let wrong: Vec<String> = rows
            .iter()
            .filter_map(|(what, source, kept)| {
                let got = bodies(&run(source, |l| l.choices = 0));
                (got.iter().any(|b| b != kept) || got.is_empty()).then(|| format!("{what}: {got:?}"))
            })
            .collect();
        assert!(wrong.is_empty(), "lost a value the arms only read: {wrong:?}");
    }

    /// D6 (c): macros past `limits.may_run_depth` are reported, and
    /// followed when the limit allows.
    #[test]
    fn may_run_follows_macros_to_its_depth_and_says_so_past_it() {
        let source = r"\def\a{\b}\def\b{\c}\def\c{\d}\def\d{\count1=5 }\count1=0
            \ifnum\pdfuniformdeviate2=0 \a\fi\edef\R{\the\count1}";
        let shallow = run(source, |l| l.choices = 0);
        let said = diagnosed(&shallow, "joined-code-may-define");
        assert!(said.iter().any(|m| m.contains("may_run_depth")), "{said:?}");
        let deep = run(source, |l| {
            l.choices = 0;
            l.may_run_depth = 4;
        });
        assert!(bodies(&deep).iter().any(|b| b != "0"), "{:?}", bodies(&deep));
    }

    /// D11: a name a join left one of several macros, run where it may not
    /// split, does what any of them may do.
    #[test]
    fn a_joined_name_run_unsplit_does_what_its_macros_may() {
        let analysis = run(
            r"\def\a{\count1=5 }\def\b{\relax}\count1=0
              \ifnum\pdfuniformdeviate2=0 \let\n\a\else\let\n\b\fi\n\edef\R{\the\count1}",
            |l| l.meaning_splits = 0,
        );
        assert!(bodies(&analysis).iter().any(|b| b != "0"), "{:?}", bodies(&analysis));
    }

    /// D8: where no path may part, required text that may begin inside an
    /// unknown character (a digit or `-`, never empty) begins there.
    #[test]
    fn an_unforked_literal_begins_inside_unknown_text() {
        let analysis = run(
            r"\dimen1=\pdfuniformdeviate 5pt \advance\dimen1 -2pt \def\a-#1{\def\R{#1}}\expandafter\a\the\dimen1\relax",
            |l| l.choices = 0,
        );
        assert!(bodies(&analysis).iter().all(|b| !b.is_empty()), "{:?}", bodies(&analysis));
        assert!(!diagnosed(&analysis, "unforked-argument-end").is_empty());
    }

    /// D2: a loop summary joins a name one pass defined with "undefined"
    /// on the path that never did, so both answers of `\ifdefined` stay.
    #[test]
    fn a_loop_summary_keeps_a_name_only_some_passes_define() {
        let analysis = run(
            r"\count1=\pdfuniformdeviate 100 \def\lp{\ifnum\count1>0 \advance\count1 -1 \ifnum\count1=50 \def\hit{x}\fi
              \expandafter\lp\fi}\lp\ifdefined\hit\def\R{yes}\else\def\R{no}\fi",
            |_| {},
        );
        let got = bodies(&analysis);
        assert!(got.contains(&"yes".to_string()) && got.contains(&"no".to_string()), "{got:?}");
    }

    /// P1, P5 (semantics/PROOF-STATUS.md): a local write in a group whose
    /// depth a loop left open, or after a summarized loop in the same
    /// group, is put back by the group's end. The value TeX gives, or
    /// unknown digits, never another value.
    #[test]
    fn group_ends_restore_after_open_groups_and_summaries() {
        let rows = [
            (
                "groups a loop opened",
                r"\count0=7 \count1=\pdfuniformdeviate 5 \def\lp{\ifnum\count1>0 \advance\count1 -1 \begingroup\count0=2 \expandafter\lp\fi}
                  \begingroup\lp\count0=1 \endgroup\edef\R{\the\count0}",
                &["7", "2"][..],
            ),
            (
                "a global write among them",
                r"\count0=7 \count1=\pdfuniformdeviate 5 \def\lp{\ifnum\count1>0 \advance\count1 -1 \begingroup\count0=2 \expandafter\lp\fi}
                  \begingroup\lp\global\count0=1 \count0=3 \endgroup\edef\R{\the\count0}",
                &["1"][..],
            ),
            (
                "a summarized loop",
                r"\count0=7 {\count1=\pdfuniformdeviate 100 \def\lp{\ifnum\count1>0 \advance\count1 -1 \count0=3 \expandafter\lp\fi}\lp\count0=5}
                  \edef\R{\the\count0}",
                &["7"][..],
            ),
        ];
        let wrong: Vec<String> = rows
            .iter()
            .filter_map(|(what, source, tex)| {
                let got = bodies(&run(source, |_| {}));
                let ok = got.iter().all(|b| tex.contains(&b.as_str()) || b.contains("unknown"));
                (!ok || got.is_empty()).then(|| format!("{what}: {got:?}"))
            })
            .collect();
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    /// P6: a cut region's category changes are the old category or the
    /// new one afterwards, not the old one alone.
    #[test]
    fn a_cut_keeps_the_categories_the_region_set() {
        let analysis = run(
            r"\count1=60 \def\r{\ifnum\count1>0 \advance\count1 -1 \catcode`\A=12 \r\relax\fi}\r\edef\R{\the\catcode`\A}",
            |l| l.expansion_stack = 20,
        );
        let got = bodies(&analysis);
        assert!(!got.is_empty() && got.iter().all(|b| b != "11"), "{got:?}");
    }

    /// P6: groups a cut region opened may be any number afterwards: the
    /// skipped rest may open more (here TeX opens 60 and the cut sees 20).
    #[test]
    fn a_cut_keeps_the_groups_the_region_opened_open() {
        let closers = r"\endgroup".repeat(30);
        let analysis = run(
            &format!(
                r"\count0=7 \count1=60 \def\r{{\ifnum\count1>0 \begingroup\count0=\count1 \advance\count1 -1 \r\relax\fi}}\r{closers}\edef\R{{\the\count0}}"
            ),
            |l| l.expansion_stack = 20,
        );
        let got = bodies(&analysis);
        assert!(!got.is_empty() && got.iter().all(|b| b == "31" || b.contains("unknown")), "{got:?}");
    }

    /// D1: a join with a name of any meaning is any meaning, whichever side
    /// it is on.
    #[test]
    fn a_join_with_any_meaning_is_any_meaning_both_ways() {
        use satex::engine::env::{Binding, SetLimits, join_slot};
        use satex::engine::tex::Meaning;
        let mut some = Binding::builtin(Meaning::Unknown);
        some.may = Some(std::rc::Rc::from(vec![
            Meaning::Undefined,
            Meaning::Primitive(satex::engine::builtins::Primitive::Relax),
        ]));
        let top = Binding::builtin(Meaning::Unknown);
        let sets = SetLimits::default();
        let ab = join_slot(Some(some.clone()), Some(top.clone()), sets).expect("bound");
        let ba = join_slot(Some(top), Some(some), sets).expect("bound");
        assert_eq!((ab.meaning.clone(), ab.may.clone()), (Meaning::Unknown, None));
        assert_eq!((ba.meaning, ba.may), (ab.meaning, ab.may));
    }

    /// Plain TeX in a directory of its own, `files` beside it and `library`
    /// files in a texmf tree outside it, with `limits` changed.
    fn run_in(name: &str, source: &str, library: &[(&str, &str)], limits: impl Fn(&mut Limits)) -> Analysis {
        let dir = crate::support::scratch_dir(crate::support::tmp_root().join(name));
        let (tree, doc) = (dir.join("tree"), dir.join("doc"));
        for d in [&tree, &doc] {
            std::fs::create_dir_all(d).unwrap();
        }
        for (file, text) in library {
            std::fs::create_dir_all(tree.join("tex/plain/lib")).unwrap();
            std::fs::write(tree.join("tex/plain/lib").join(file), text).unwrap();
        }
        let main = doc.join("main.tex");
        let source = format!("{PRELUDE}{source}");
        std::fs::write(&main, &source).unwrap();
        let mut cfg = Config {
            load: Load { packages: false, classes: false, format: false, ..Default::default() },
            texmf: Texmf { roots: vec![tree], kpsewhich: false, ..Default::default() },
            ..crate::support::config()
        };
        limits(&mut cfg.limits);
        Machine::analyze(&source, Some(&main), &cfg)
    }

    /// R2-1: a library scan that read the document to its end after a
    /// refused fork where the argument may end sooner is no refuted run:
    /// the text is given back and the document is read on.
    #[test]
    fn a_library_scan_past_a_refused_end_reads_the_document_on() {
        let lib = [("lib.tex", "\\long\\def\\grab#1x1{}\\def\\go{\\expandafter\\grab\\expandafter x\\the\\count1}\n")];
        let analysis = run_in(
            "rv2-library-scan",
            "\\input lib \\count1=\\pdfuniformdeviate 300 \\advance\\count1 by 1 \\go\n\\def\\R{after}\n",
            &lib,
            |l| l.choices = 0,
        );
        assert!(bodies(&analysis).contains(&"after".to_string()), "{:?}", bodies(&analysis));
    }

    /// R2-2: a path that meets a state it was in before hangs in TeX: it
    /// ends, but its warning stays, as does the other arm of its fork.
    #[test]
    fn a_cycle_on_one_arm_is_reported() {
        let analysis = run(r"\def\r{\r}\ifodd\pdfuniformdeviate 2 \else\r\fi\def\R{done}", |_| {});
        assert!(!diagnosed(&analysis, "endless-loop").is_empty());
        assert!(bodies(&analysis).contains(&"done".to_string()), "{:?}", bodies(&analysis));
    }

    /// R2-3: an unknown digit written to a file is read back under the
    /// categories in force at the read, not as category 12 always.
    #[test]
    fn a_written_unknown_digit_reads_with_the_categories_of_the_read() {
        let analysis = run_in(
            "rv2-written-digit",
            "\\immediate\\openout1=t.tex \\ifodd\\pdfuniformdeviate 2 \\immediate\\write1{\\string\\x{a}{1}}%\n\
             \\else\\immediate\\write1{\\string\\x{a}{2}}\\fi\\immediate\\closeout1\n\
             \\def\\x#1#2{#2}\\catcode`\\1=13 \\def1{\\def\\R{one}}\\input t \n",
            &[],
            |_| {},
        );
        assert!(bodies(&analysis).contains(&"one".to_string()), "{:?}", bodies(&analysis));
    }

    /// R2-4: `\ifx` against a one-of token with an empty member compares
    /// first tokens (the next token for the empty one), never macros.
    #[test]
    fn ifx_of_a_one_of_with_an_empty_member_compares_first_tokens() {
        let analysis = run(
            "\\ifodd\\pdfuniformdeviate 2 \\toks0={ab}\\else\\toks0={}\\fi
             %\\satex@configure{limits.choices=0}
             \\expandafter\\ifx\\expandafter a\\the\\toks0 \\def\\R{T}\\else\\def\\R{F}\\fi",
            |_| {},
        );
        // Decided false on the `ab` path before: never only `F`.
        let got = bodies(&analysis);
        let open = !diagnosed(&analysis, "undecided-condition").is_empty();
        assert!(open || got.iter().any(|b| b == "T"), "{got:?}");
    }

    /// `\futurelet` onto a one-of token past `limits.choices`: the name
    /// means one of the texts' first tokens, here letters, so `\ifcat\noexpand`
    /// sees a letter. Bug: `\let` copied the token's own meanings, macros
    /// holding the texts, so the test saw a control sequence (pgfmath took
    /// `\pgfmathresult+40` for a count register, missing-number).
    #[test]
    fn futurelet_onto_a_one_of_means_its_first_tokens() {
        let analysis = run(
            "\\ifodd\\pdfuniformdeviate 2 \\toks0={ab}\\else\\toks0={c}\\fi
             %\\satex@configure{limits.choices=0}
             \\def\\test{\\ifcat\\noexpand\\t\\relax\\def\\R{cs}\\else\\def\\R{letter}\\fi}
             \\expandafter\\futurelet\\expandafter\\t\\expandafter\\test\\the\\toks0 ",
            |_| {},
        );
        assert_eq!(bodies(&analysis), ["letter"]);
    }

    /// R2-5: a box may be wider than `\maxdimen` (hpack does not check,
    /// tex.web § 656), and a count takes its width as it is (§ 461
    /// checks dimensions only): the sum is no top.
    #[test]
    fn a_box_wider_than_maxdimen_stays_wider() {
        let analysis = run(
            r"\dimen0=16383.99999pt \setbox0\hbox{\kern\dimen0\kern\dimen0}%
              \count1=\wd0 \ifnum\count1>\dimen0 \def\R{big}\else\def\R{small}\fi",
            |_| {},
        );
        // TeX: 2147483646.
        assert_eq!(bodies(&analysis), ["big"]);
    }

    /// R2-6: a delimiter may run from the end of a one-of member into
    /// unknown text after it: `za` then digits from `1`, delimiter `a1`.
    #[test]
    fn a_delimiter_from_a_one_of_end_into_unknown_text_ends_there() {
        let analysis = run(
            "\\count1=\\pdfuniformdeviate 10 \\advance\\count1 by 10
             \\ifodd\\pdfuniformdeviate 2 \\toks0={za}\\else\\toks0={q}\\fi\\edef\\x{\\the\\toks0 \\the\\count1}
             %\\satex@configure{limits.choices=0}
             \\def\\grab#1a1{\\def\\R{#1}}\\expandafter\\grab\\x a1",
            |_| {},
        );
        // TeX: `z`, or `q` and the digits. Never `za` and the digits.
        let got = bodies(&analysis);
        assert!(!got.is_empty() && !got.iter().any(|b| b.contains("one of") && b.contains("digits")), "{got:?}");
    }
}

/// Each card's text is a sentence that documents the name, and its usage
/// names every argument, never by a bare number: a kernel internal the
/// documented source has no prose for says so instead of quoting a change
/// note (`\@writefile`: "in the THEN case").
#[test]
fn scope_cards_say_what_a_name_does_and_name_its_arguments() {
    let analysis = crate::support::analyze_latex("\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n");
    let rows = query::scope(&analysis, None, true);
    let row = |name: &str| rows.iter().find(|r| r["name"] == name).unwrap_or_else(|| panic!("{name} in scope")).clone();
    for name in ["\\@writefile", "\\DeclareOption", "\\newcommand", "\\section", "\\relax", "\\tl_set:Nn"] {
        let r = row(name);
        let usage = r["usage"].as_str().expect("a usage");
        assert!(usage.starts_with(name), "{name}: {usage}");
        // every argument named: no `{1}`, `[2]`
        let args: String =
            usage[name.len()..].split('⟨').map(|p| p.split_once('⟩').map_or(p, |(_, after)| after)).collect();
        assert!(!args.chars().any(|c| c.is_ascii_digit()), "{name}: {usage}");
        if let Some(does) = r.get("does").and_then(|d| d.as_str()) {
            assert!(
                does.starts_with(|c: char| c.is_uppercase() || c == '`') && does.ends_with('.'),
                "{name}: {does:?}"
            );
        }
    }
    // its first argument is the name of a file the run checks with `\@ifundefined{tf@#1}`
    assert_eq!(row("\\@writefile")["usage"], "\\@writefile{⟨name⟩}{⟨arg2⟩}");
    assert_eq!(row("\\@writefile").get("does"), None, "no prose documents it");
    // l3doc's syntax line names the arguments, where the installation has the documented sources
    if row("\\tl_set:Nn").get("does").is_some() {
        assert_eq!(row("\\tl_set:Nn")["usage"], "\\tl_set:Nn{⟨tl var⟩}{⟨tokens⟩}");
    }
    for name in ["\\DeclareOption", "\\newcommand", "\\section", "\\relax"] {
        assert!(row(name).get("does").is_some(), "{name} is documented");
    }
}

/// A signature names optional arguments by role, a default only as a
/// hint, never its value or number as the label; a project's package is
/// named, not "document", and its comment documents its macros.
#[test]
fn signatures_name_optional_arguments_and_project_packages() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/scratch/sig-names");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("mine.sty"), "\\ProvidesPackage{mine}\n% Frames the text.\n% #1: the text to frame\n\\newcommand{\\myframe}[1]{\\fbox{#1}}\n").unwrap();
    let main = dir.join("main.tex");
    std::fs::write(&main, "\\documentclass{article}\n\\usepackage{mine}\n\\begin{document}\nx\n\\end{document}\n")
        .unwrap();
    let source = std::fs::read_to_string(&main).unwrap();
    let analysis = satex::analysis::machine::Machine::analyze(&source, Some(main.as_path()), &crate::support::config());
    let (records, _) =
        query::explain(&analysis, &["newcommand".into(), "includegraphics".into(), "section".into()], false).unwrap();
    for r in &records {
        let usage = r["usage"].as_str().unwrap();
        // outside the names, a digit is only a default's hint
        let args: String = usage[r["name"].as_str().unwrap().len()..]
            .split('⟨')
            .map(|p| p.split_once('⟩').map_or(p, |(_, after)| after))
            .collect();
        assert!(!args.replace(" = 0", "").chars().any(|c| c.is_ascii_digit()), "{usage}");
    }
    let newcommand =
        records.iter().find(|r| r["name"] == "\\newcommand").unwrap()["usage"].as_str().unwrap().to_string();
    assert!(newcommand.contains("{⟨command⟩}") && newcommand.contains(" = 0]"), "{newcommand}");
    let rows = query::scope(&analysis, None, true);
    let frame = rows.iter().find(|r| r["name"] == "\\myframe").expect("\\myframe in scope");
    assert_eq!(frame["package"], "mine");
    assert_eq!(frame["usage"], "\\myframe{⟨the text to frame⟩}");
    assert_eq!(frame["does"], "Frames the text.");
}

/// A definition local to a group a package's code opened ends with it:
/// `ifthen`'s `\let\ref…` while `\ifthenelse` runs never provides `\ref`.
#[test]
fn a_group_local_copy_never_provides_a_name() {
    let analysis = crate::support::analyze_latex(
        "\\documentclass{article}\n\\usepackage{ifthen}\n\\ifthenelse{\\equal{a}{a}}{}{}\n\\begin{document}\n\\ref{x}\n\\end{document}\n",
    );
    let rows = query::scope(&analysis, None, true);
    let r = rows.iter().find(|r| r["name"] == "\\ref").expect("\\ref in scope");
    assert_ne!(r.get("file").and_then(|f| f.as_str()), Some("ifthen.sty"), "{r:?}");
    let (records, _) = query::explain(&analysis, &["ref".into()], false).unwrap();
    assert!(records.iter().all(|r| r.get("file").and_then(|f| f.as_str()) != Some("ifthen.sty")), "{records:?}");
}

/// Typed digits then a one-of fraction (`\strip@pt`'s `\ifnum F>\z@ .F\fi`):
/// the number reads on into each text, so the unit is `pt` and the
/// relation is read, never a missing number (graphics' `\Gscale@box`).
#[test]
fn typed_digits_before_a_one_of_fraction_read_on_into_it() {
    let analysis = analyze(
        r"\edef\x{\the\numexpr\pdfuniformdeviate 100\relax\ifnum\pdfuniformdeviate 2>0 .5\fi}
\ifdim\x pt<\dimen0 \def\a{}\fi\def\after{}",
    );
    let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code).collect();
    assert!(!codes.contains(&"missing-number"), "{codes:?}");
    assert!(crate::support::defined(&analysis, "after"));
}

/// Digits then typed digits that may be negative (`1\x`, `\x` from
/// -10^9 to 10^9): TeX reads `1` and stops at the `-`, so under `\numexpr`
/// `1\x` is 1 minus the magnitude, which may be below 0. Bug pinned:
/// `scan_digits` read the typed digits as more digits and marked the
/// number unsigned, so the test `<0` never took its true arm.
#[test]
fn digits_then_typed_digits_of_either_sign_may_be_negative() {
    let analysis = analyze(
        r"\edef\x{\the\numexpr\pdfuniformdeviate 2000000001-1000000000\relax}
\ifnum\numexpr1\x\relax<0 \def\negative{}\fi\def\after{}",
    );
    assert!(crate::support::defined(&analysis, "after"));
    assert!(crate::support::maybe_defined(&analysis, "negative"), "1\\x may be below 0");
}

/// A `\def` or `\let` to a name of unknown text is assumed to make a fresh
/// name (`unknown-name-defines-fresh`, `unknown-name`). That assumption
/// approximates the path: in some runs the random name is `xi` (or `fooxi`),
/// the `\errmessage` macro is replaced, and TeX raises nothing (pdftex with
/// `\pdfsetrandomseed 18523` and range 5000 shows it). So `boom` is at most a
/// possible error. Pins: an `\errmessage` occurrence takes its certainty
/// from `exact()` alone, which ignores the path's `approximated` mark, so it
/// was reported as a certain `raised-error`.
#[test]
fn an_error_after_a_definition_of_an_unknown_name_is_only_possible() {
    for (what, source) in [
        (
            "def",
            "\\def\\xi{\\errmessage{boom}}\n\\expandafter\\def\\csname\\romannumeral\\pdfuniformdeviate 12\\endcsname{}\n\\xi\n",
        ),
        (
            "prefix",
            "\\def\\fooxi{\\errmessage{boom}}\n\\expandafter\\def\\csname foo\\romannumeral\\pdfuniformdeviate 12\\endcsname{}\n\\fooxi\n",
        ),
        (
            "let",
            "\\def\\xi{\\errmessage{boom}}\n\\expandafter\\let\\csname\\romannumeral\\pdfuniformdeviate 12\\endcsname\\relax\n\\xi\n",
        ),
    ] {
        let found = problems(&analyze(source));
        let certain: Vec<_> = found.iter().filter(|p| p.0 == "raised-error" && p.1 == "error").collect();
        assert!(certain.is_empty(), "{what}: a run may redefine the macro, so boom is not certain: {found:?}");
    }
}

/// `\csname foo\romannumeral<0..11>\endcsname` may spell `\fooxi`, a macro
/// that raises an error, so after the definition `\fooxi` means its old body
/// or the empty one: the error is possible, never certain. And a macro the
/// text cannot spell (`\barxi`) keeps its body: its error stays certain.
/// Pins: a definition of a name with a known prefix and an unknown rest
/// only marked undefined names as maybe defined. A bound name it may spell
/// kept its one meaning, so its error was reported as certain.
#[test]
fn a_prefixed_unknown_name_may_redefine_a_name_it_spells() {
    let define = "\\expandafter\\def\\csname foo\\romannumeral\\pdfuniformdeviate 12\\endcsname{}\n";
    let certain = |source: String| {
        let found = problems(&analyze(&source));
        found.iter().any(|p| p.0 == "raised-error" && p.1 == "error" && p.4.contains("boom"))
    };
    assert!(!certain(format!("\\def\\fooxi{{\\errmessage{{boom}}}}\n{define}\\fooxi\n")));
    assert!(certain(format!("\\def\\barxi{{\\errmessage{{boom}}}}\n{define}\\barxi\n")));
}

/// A name of wholly unknown text that may spell more names with a meaning
/// than `limits.text_names` touches none of them and says so: the row
/// `unknown-name-defines-fresh` names the assumption. Pins: the weak update
/// of every name the text may spell must stay bounded, and past the bound
/// the assumption must be reported, never made silently.
#[test]
fn an_unknown_name_past_the_bound_is_assumed_fresh_and_says_so() {
    let source = "\\def\\xi{\\errmessage{boom}}\n\\expandafter\\let\\csname\\romannumeral\\pdfuniformdeviate 12\\endcsname\\relax\n";
    let rows = analyze(source).facts.diagnostics;
    assert!(rows.iter().any(|d| d.code == "unknown-name-defines-fresh"), "{rows:?}");
}

/// A `\write` to a stream drawn from 0..3 never reaches the shell, and a
/// `\write18` on one arm of an undecided `\if` runs in only some runs.
/// Neither is a certain shell escape. Pins: the unpinned stream records a
/// `ShellEscape` occurrence, and the `shell-escape` rule reports every such
/// occurrence as an error without looking at `certain`.
#[test]
fn a_shell_escape_no_run_or_only_some_runs_make_is_no_certain_error() {
    for source in
        ["\\immediate\\write\\pdfuniformdeviate 4{b}\n", "\\ifnum\\pdfuniformdeviate2=0 \\immediate\\write18{b}\\fi\n"]
    {
        let found = problems(&analyze(source));
        let certain: Vec<_> = found.iter().filter(|p| p.0 == "shell-escape" && p.1 == "error").collect();
        assert!(certain.is_empty(), "{source}: {found:?}");
    }
}

/// `\the` prints a dimension so that reading it back gives the same
/// dimension (tex.web § 103, print_scaled is exact). A dimension of
/// whole points in 0..N-1 printed and read back is never past N-1 pt.
/// Pins the printed dimen's unknown fraction: `\the` of an interval is
/// its integer part then any five digits, so the top value plus any
/// fraction leaves the High arm live (pgfmath results go through this:
/// documents::pgfmath_signed_random_count_plus_a_constant_stays_in_range).
#[test]
fn a_printed_interval_dimen_read_back_keeps_its_bound() {
    const SPAN: i64 = 16000;
    let top = SPAN - 1;
    let analysis = analyze(&format!(
        r"\dimen0=\pdfuniformdeviate {SPAN}pt \edef\x{{\the\dimen0}}\ifdim\x>{top}pt \def\high{{}}\else\def\within{{}}\fi"
    ));
    assert!(!crate::support::undefined(&analysis, "within"), "the true arm is live");
    assert!(crate::support::undefined(&analysis, "high"), "\\the\\dimen0 read back may pass {top}pt");
}

/// The printed fraction belongs to the digits it was printed after
/// (tex.web § 103): `\the` of a dimension in 3pt to 4.5pt read back is
/// in that interval, in any unit, with either sign, and on the path a
/// test left its integer digits. After other digits it is any fraction.
/// Pins the link's soundness: each row names a test no run takes (`0`)
/// or some runs take (`?`), never one all take.
#[test]
fn a_printed_fraction_keeps_its_bound_only_after_its_own_digits() {
    const FROM_PT: i64 = 3;
    const SPAN_SP: i64 = 98304;
    let prelude = format!(
        r"\dimen0=\pdfuniformdeviate {SPAN_SP} sp \advance\dimen0 {FROM_PT}pt \edef\x{{\the\dimen0}}\dimen2=-\dimen0 \edef\n{{\the\dimen2}}\begingroup\catcode`P=12 \catcode`T=12 \lowercase{{\endgroup\def\strip#1PT{{#1}}\def\other#1.#2PT{{7.#2}}\def\on#1#2.#3PT#4{{\ifnum#2=#1 \ifdim#2.#3pt#4 \def\hit{{}}\fi\fi}}}}"
    );
    let rows = [
        (r"\ifdim\x>4.5pt \def\hit{}\fi", "0"),
        (r"\ifdim\x<3pt \def\hit{}\fi", "0"),
        (r"\ifdim\x>4.4pt \def\hit{}\fi", "?"),
        (r"\ifdim\n<-4.5pt \def\hit{}\fi", "0"),
        (r"\ifdim\n>-3pt \def\hit{}\fi", "0"),
        (r"\ifdim\n<-4.4pt \def\hit{}\fi", "?"),
        // 3pt to 4.5pt as centimetres: 85.3pt to 128.1pt
        (r"\ifdim\expandafter\strip\x cm>128.1pt \def\hit{}\fi", "0"),
        (r"\ifdim\expandafter\strip\x cm<85.3pt \def\hit{}\fi", "0"),
        (r"\ifdim\expandafter\strip\x cm>100pt \def\hit{}\fi", "?"),
        // its integer digits tested first
        (r"\expandafter\on\expandafter4\x{>4.5pt}", "0"),
        (r"\expandafter\on\expandafter4\x{<4pt}", "0"),
        (r"\expandafter\on\expandafter4\x{>4.4pt}", "?"),
        (r"\expandafter\on\expandafter3\x{>3.9pt}", "?"),
        // after other digits: 7.0pt to 7.99999pt
        (r"\ifdim\expandafter\other\x pt>7.6pt \def\hit{}\fi", "?"),
        (r"\ifdim\expandafter\other\x pt<7.4pt \def\hit{}\fi", "?"),
        (r"\ifdim\expandafter\other\x pt<7pt \def\hit{}\fi", "0"),
    ];
    for (test, expected) in rows {
        let analysis = analyze(&format!("{prelude}{test}"));
        assert_eq!(crate::support::presence(&analysis, "hit"), expected, "{test}");
    }
}

/// A number of unknown value typeset in a box is characters: one to five
/// digits of cmr10, each 5pt wide, so the box is 5pt to 25pt wide (and a
/// little room for kerns a neighbour may add). Pins:
/// typed digits were set as one character that may be `-`, which forms a
/// ligature in cmr10, so the box had any width (even negative): `\the
/// \dimexpr\wd0+7pt` overflowed and tikz shifts by it raised false errors.
/// One character also stood for up to five.
#[test]
fn typeset_unknown_digits_keep_the_box_width_bounded() {
    let source = "\\font\\r=cmr10 \\r\\setbox0\\hbox{\\number\\pdfuniformdeviate 100000}\n\
                  \\ifdim\\wd0>26pt \\errmessage{wide}\\fi\n\\ifdim\\wd0<5pt \\errmessage{narrow}\\fi\n\
                  \\ifdim\\wd0>20pt \\errmessage{five}\\fi\n\\ifdim\\wd0<10pt \\errmessage{one}\\fi\n";
    let found = problems(&analyze(source));
    let raised = |m: &str| found.iter().any(|p| p.0 == "raised-error" && p.4.contains(m));
    assert!(!raised("wide") && !raised("narrow"), "the width lies in 5pt..26pt: {found:?}");
    assert!(raised("five") && raised("one"), "five digits and one digit both happen: {found:?}");
}

/// tex.web checks each code, register and stream number and goes on with 0: the run reports the
/// same error, whichever command read the number. Pins "Bad register code", a `\catcode` above 15,
/// an `\uccode` of no character and the `\or` named `\else`, none of them shown before.
#[test]
fn a_number_out_of_its_range_is_tex_s_error() {
    for (text, error) in [
        (r"\count32768=1 ", "Bad register code (32768)"),
        (r"\skip-1=1pt ", "Bad register code (-1)"),
        (r"\advance\count32768 by 1 ", "Bad register code (32768)"),
        (r"\chardef\a=256 ", "Bad character code (256)"),
        ("\\mathchardef\\a=\"8001 ", "Bad mathchar (32769)"),
        (r"\catcode`a=99 ", "Invalid code (99)"),
        (r"\lccode`a=300 ", "Invalid code (300)"),
        (r"\uccode300=1 ", "Bad character code (300)"),
        (r"\closein16 ", "Bad number (16)"),
        (r"\count1=\numexpr(1+2\relax", "Missing ) inserted for expression"),
        (r"\iftrue\or\fi", "Extra \\or"),
        (r"\iffalse\else\else\fi", "Extra \\else"),
        (r"\or", "Extra \\or"),
    ] {
        let analysis = analyze(text);
        let raised: Vec<_> = analysis.facts.raised.iter().map(|r| r.text.as_str()).collect();
        assert!(raised.iter().any(|r| r.starts_with(error)), "{text}: {raised:?}");
    }
}
