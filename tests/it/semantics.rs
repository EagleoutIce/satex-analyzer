use crate::support::{PRELUDE, analyze_kernel, analyze_plain as analyze, depth_of, diagnosed, last_body, names};
use crate::support::{body, definition};
use satex::analysis::facts::Code;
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
    // A conditional's arm is read token by token, so `\fi` is a token the macro can match.
    ("a_parameter_may_be_delimited_by_fi", r"\def\grab#1\fi{\def\got{#1}}\iftrue \grab AB\fi", &[("got", "AB")]),
    // Each arm of an undecided conditional runs on its own copy of the state.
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
    // tex.web § 1224: `\Z` is `\relax` while its number is scanned, so it stays unexpanded.
    (
        "shorthand_def_name_is_relax_while_its_number_is_scanned",
        r"\def\Z{3}\countdef\Z=1\Z=5 \edef\seen{\the\count1}",
        &[("seen", "5")],
    ),
    // tex.web § 478: an expandable token a scan finds is expanded once by the main step.
    // Every scan (number, dimension, token list, name, conditional) hands it back the same way.
    // Bug class: a token expanded twice or never, in one of those scans.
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

/// Termination, unknown inputs, progressive recursion. The empty arm expands the undefined `\stop`,
/// an error in the document's text, so that path is kept and the walk reads on as pdftex does.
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

/// A `\csname` around unknown digits is one control sequence (tex.web § 372), one argument.
/// Bug: it was read as unknown text of any length, so `#2` was not the `\relax` after it
/// (pgfmoduleshapes 616: missing `\endcsname`).
#[test]
fn a_name_around_unknown_digits_is_one_argument() {
    let analysis = analyze(
        r"\def\t#1#2{\ifx#1#2\else\def\wrong{}\fi}\dimen0=\pdfelapsedtime sp
          \expandafter\t\csname b\the\dimen0,1\endcsname\relax
          \expandafter\t\csname b\the\pdfelapsedtime\endcsname\relax",
    );
    assert!(definition(&analysis, "wrong").is_none(), "#2 was not the \\relax after the name");
}

/// A name with an unknown character is a family: `a@i` may be the name, so the count may be 5.
/// Bug (2026-11-22, digitwalk): past `limits.meaning_set` the name stayed one token
/// (`one_of_spelled`), was looked up as spelled, found undefined, and the count was 0 on every path.
#[test]
fn a_spelled_name_with_an_unknown_character_may_be_any_name_of_its_family() {
    // Warm calls use up the splits on this line.
    let warm = r"\t{-}{+}".repeat(12);
    // No summaries: each call runs and decides by its own name.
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

/// A name over one unknown digit, defined then looked up (`\csname c@\page\endcsname`), may be found.
/// Bug (2026-11-26, a thesis's .lof): the definition went to the name with the digit unspelled,
/// so the lookup read `\relax` and raised a false "Missing number".
#[test]
fn a_name_over_an_unknown_digit_defined_then_looked_up_may_be_defined() {
    let analysis = analyze(
        r"\xdef\q{\number\pdfuniformdeviate 9}
          \expandafter\def\csname d@\q\endcsname{0}
          \expandafter\ifx\csname d@\q\endcsname\relax \gdef\undef{}\else\gdef\found{}\fi",
    );
    assert!(crate::support::maybe_defined(&analysis, "found"), "the lookup may see the definition");
}

/// A counter per page (`\ifcsname c@\page ... 0\fi`, then `+1`) over two unknown pages.
/// They may be one page, so the second count may be 2.
/// Bug (2026-11-26, a thesis's .lof): the join left the second name "0 or undefined", and the
/// other page's count was lost, so the count was 1 on every path.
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

/// Digits an earlier run wrote (U+100003 standing for unknown digits) read back as one number.
/// A name built from them keeps its definition. Bug (2026-11-26, a thesis's .lof): the digits
/// read back as untyped text, so every such name was one family and float numbers became text.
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

/// A page that is `6` or `7` after a join: the first count under it is 1 on every path.
/// Red (precision, a thesis's .lof): the join at `\fi` kept no pairing of `\pa` with the
/// defined name, so `c@6` read as "0 or undefined" and a false "Missing number" followed.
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

/// `text` as a file an earlier run of the build wrote reads it back: only there do satex's own characters mean anything.
fn analyze_written(name: &str, text: &str) -> Analysis {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(name));
    let (main, own) = (dir.join("main.tex"), dir.join("own.tex"));
    std::fs::write(&own, "").unwrap();
    let source = format!("{PRELUDE}\\input own.tex \n");
    std::fs::write(&main, &source).unwrap();
    satex::project::overlay::set_written(&own, text.to_string());
    let bare = crate::support::bare();
    let cfg = Config { load: Load { inputs: true, ..bare.load.clone() }, ..bare };
    let analysis = Machine::analyze(&source, Some(&main), &cfg);
    satex::project::overlay::remove(&own);
    analysis
}

/// A line a join left as "this line or none" (`LINE_OR`) parts the path: one reads it, one
/// skips it, and both meet at the next line. Bug (2026-11-26, a thesis): such a line was
/// unknown text of any length, so list and note readers ran unknown code over hundreds of paths.
#[test]
fn a_line_that_may_be_missing_parts_the_path_and_the_paths_meet_again() {
    let or = char::from_u32(0x10_FFF6).expect("the line choice marker");
    let analysis = analyze_written(
        "line-or",
        &format!("\n\\gdef\\lab{{1}}{or}\n\\gdef\\after{{}}\n\\gdef\\one{{a}}{or}\\gdef\\one{{b}}\n"),
    );
    assert!(crate::support::maybe_defined(&analysis, "lab"), "on the path that read the line");
    assert!(!crate::support::defined(&analysis, "lab"), "not on the other");
    assert!(crate::support::defined(&analysis, "after"), "the next line on both");
    assert!(crate::support::defined(&analysis, "one"), "either choice defines it");
}

/// A dimension whose fraction holds an unknown digit (pgfmath's digit-by-digit `\pgfmath@number`)
/// reads that digit as part of it: the whole `1.?pt` is the dimension. Bug (2026-11-26, a tcolorbox
/// of unknown height): the fraction ended at the digit, and the digit and `pt` were typeset as stray text.
#[test]
fn an_unknown_digit_in_a_fraction_is_one_of_its_places() {
    let digit = char::from_u32(0x10_FFFE).expect("the unknown digit");
    let analysis = analyze_written(
        "digit-place",
        &format!("\n\\dimen1=1.{digit}5pt\\relax\\ifdim\\dimen1<2pt \\gdef\\below{{}}\\fi"),
    );
    assert!(crate::support::defined(&analysis, "below"), "1.?5pt is below 2pt");
    let text = &analysis.facts.text.chars;
    assert!(!text.contains('p') && !text.contains(digit), "stray text {text:?}");
}

/// An assignment (`\parshape`, as every LaTeX list sets it) between a paragraph and a `\lastskip`
/// test puts nothing on the list, so `\lastskip` is still 0pt. Bug: a primitive not named as
/// quiet dropped the vertical list's tail, and each list forked 14 times (a thesis: 300 forks
/// at latex.ltx `\addvspace`, `\@xaddvskip`, `\addpenalty`).
#[test]
fn an_assignment_between_a_paragraph_and_lastskip_keeps_the_list_s_end() {
    let analysis =
        analyze("Text.\\par\\parshape 1 0pt 100pt \\ifdim\\lastskip=0pt \\gdef\\zero{}\\else\\gdef\\other{}\\fi");
    assert!(crate::support::defined(&analysis, "zero"), "the list ends with the paragraph's line");
    assert!(!crate::support::maybe_defined(&analysis, "other"));
    assert_eq!(analysis.forks, 0, "forks");
}

/// A delimiter of typed digits (pgfmath's `\pgfmath@in@`) matches a digit only where the number
/// is that digit, and each arm learns its number. `forks` counts each arm a path takes, so one
/// choice of two arms is 2. Bug: a choice per `0`, and a path per length of the number (12 forks,
/// so pgfmath's `int` was cut at `limits.call_learn_forks` and lost its bound).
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

/// Arms that set a switch differently stay apart until its test is read: no choice then.
/// Bug: the arms joined behind the first `\fi`, so the switch was a second choice (4 forks),
/// unpaired with what the first test taught each arm.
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

/// A printed fraction read digit by digit, zeros behind it as padding (pgfmath's
/// `\pgfmathreciprocal@@`, l3fp's blocks): each argument is one digit, so no path parts on the
/// fraction's length. Bug: a path per length (40 forks for one reciprocal).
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

/// A `\csname` over one unknown digit whose names all hold one meaning (a dispatch table, as
/// pgfmath's `pgfmath@token@numeric@0` to `9`) decides a `\relax` test with no path parts.
/// Ten values must cost no more than four. Root of pgfmath's digit forks (2548 for one count):
/// `name_step` and `scan_csname_chars` parted a path per value and per name.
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

/// A glossary page lock (`\ifcsname gls@lock@<label>@\number<page>\endcsname`) over a page in a
/// small interval. `\ifcsname` asks every name on one path: decided where all agree, a path per
/// name only where they differ. Bug (2026-12-11, thesis 4-impl.tex:84, 9.6k forks): `name_step`
/// parted a path per value of the number at every `\gls`.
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
    // Each label may have locked any page, and page 4's lock may or may not be there.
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

/// Names over few values, more on one line than `limits.meaning_set` splits for: past the cap,
/// the last label's name is neither certainly defined nor not. Pins that cap's soundness.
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
    let spec = query::signature(&analysis, definition.name).expect("signature");
    assert_eq!(spec.raw, "O{see}m");
}

#[test]
fn document_command_signature_is_parsed() {
    if !crate::support::kernel_has("\\NewDocumentCommand") {
        return;
    }
    let analysis = analyze_kernel(r"\NewDocumentCommand\qx{s O{d} m}{#3}");
    let definition = definition(&analysis, "qx").expect("qx");
    let spec = query::signature(&analysis, definition.name).expect("signature");
    assert_eq!(spec.items.len(), 3);
}

/// `\x`, `\x[]` and `\x[a]` are three calls where an argument may have no value (usrguide § 2.1), so `left_out` tells
/// "no value" from a default, and an empty default from both. The signature keeps its short letters. Pins: nothing told
/// `o` from `O{}`, nor `e{^_}` from `E{^_}{{a}{}}`, and the processors `={key}` and `!` were lost.
#[test]
fn a_signature_tells_no_value_from_a_default() {
    if !crate::support::kernel_has("\\NewDocumentCommand") {
        return;
    }
    let mut forms = vec![
        ("o", "o", "#1 no value"),
        ("O{}", "o", "#1 {}"),
        ("O{dd}m", "O{dd}m", "#1 {dd}"),
        ("d<>", "d<>", "#1 no value"),
        ("D<>{}", "d<>", "#1 {}"),
        ("m", "m", ""),
        ("som", "som", "#1 no value"),
        ("e{^_}", "e{^}e{_}", "#1 no value, #2 no value"),
        ("E{^_}{{a}{}}", "e{^}e{_}", "#1 {a}, #2 {}"),
        ("O{#2}m", "om", "#1 {#2}"),
        ("O{x#2}m", "om", "#1 {x#2}"),
        ("sO{#3}m", "som", "#1 {#2}"),
        ("m!o", "mo", "#2 no value (!)"),
    ];
    if crate::support::kernel_has("__cmd_normalize_type_=:w") {
        forms.push(("={cap}O{}m", "om", "#1 {} (={cap})"));
    }
    let name = |i: usize| format!("q{}", char::from(b'a' + i as u8));
    let source: String = (forms.iter().enumerate())
        .map(|(i, (spec, ..))| {
            let used: String = (1..=if spec.starts_with('m') && spec.len() == 1 { 1 } else { 2 })
                .filter(|n| n <= &spec.matches(['o', 'O', 'd', 'D', 'm', 's', '^', '_']).count())
                .map(|n| format!("(#{n})"))
                .collect();
            format!("\\NewDocumentCommand\\{}{{{spec}}}{{{used}}}\n", name(i))
        })
        .collect();
    let analysis = analyze_kernel(&source);
    for (i, (spec, signature, left_out)) in forms.iter().enumerate() {
        let (rows, _) = query::explain(&analysis, &[name(i)], false).expect("explained");
        let row = &rows[0];
        let holds: Vec<&str> =
            row.get("left_out").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|v| v.as_str()).collect();
        let shown = row.get("signature").and_then(|v| v.as_str()).unwrap_or_default();
        assert_eq!((shown, holds.join(", ").as_str()), (*signature, *left_out), "{spec}");
    }
}

/// `\newcommand` has no "no value": its optional argument is its default, an empty one for `[]`.
#[test]
fn newcommand_with_an_empty_default_is_no_missing_value() {
    let analysis = analyze_kernel(r"\newcommand\qa[2][]{#1:#2}\newcommand\qb[1][x y]{#1}");
    for (name, signature) in [("qa", "om"), ("qb", "O{x y}")] {
        let definition = definition(&analysis, name).expect("defined");
        assert_eq!(query::signature(&analysis, definition.name).expect("signature").raw, signature);
    }
}

/// Soundness: LaTeX decides `\IfNoValueTF` on a call by whether the argument stands there, `\IfBlankTF` by its text:
/// `\x` has no value, `\x[]` has an empty one. After a branch the run cannot decide, each branch may run.
#[test]
fn no_value_and_an_empty_value_are_two_values() {
    if !crate::support::kernel_has("\\NewDocumentCommand") {
        return;
    }
    let analysis = analyze_kernel(
        r"\NewDocumentCommand\x{m o}{\IfNoValueTF{#2}{\gdef#1{none}}{\IfBlankTF{#2}{\gdef#1{blank}}{\gdef#1{text}}}}
          \x\ra \x\rb[] \x\rc[ ] \x\rd[a]
          \NewDocumentCommand\y{o}{\IfNoValueTF{#1}{\gdef\none{}}{\gdef\some{}}}
          \def\z{\ifnum\pdfuniformdeviate2=0 \y\else\y[]\fi}\z
          \NewDocumentCommand\give{o}{\ifnum\pdfuniformdeviate2=0 \def\arg{#1}\else\def\arg{}\fi}\give
          \edef\test{\noexpand\IfNoValueTF{\unexpanded\expandafter{\arg}}}\test{\gdef\joined{}}{\gdef\other{}}",
    );
    let body = |name: &str| {
        let symbol = analysis.interner.lookup(name).expect(name);
        let meaning = analysis.env.meaning(symbol);
        analysis.spelled(&meaning.as_macro().expect(name).replacement_text)
    };
    assert_eq!(["ra", "rb", "rc", "rd"].map(body), ["none", "blank", "blank", "text"]);
    for name in ["none", "some", "joined", "other"] {
        assert!(crate::support::maybe_defined(&analysis, name), "{name}");
    }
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

/// A name one arm of an undecided conditional leaves undefined is "Undefined control sequence" on
/// that arm (pdftex, seeds 1 and 3). The join keeps both meanings: a possible error, not a certain one.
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
    // The kernel's `\DeclareOption` and `\ProcessOptions` (clsguide § 4.5) run only the passed option.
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

/// After an edit the language server carries the last run's scope rows over (`carry_scope`).
/// Carried rows must equal a fresh run's, or the per-edit cost (5 s on the thesis example) returns.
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
    // Documentation text comes from the shared manuals index, which another test may write: not compared.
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

/// What the kernel defines while the document runs holds from where the run defined it.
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
    // Redefined: the meaning at the run's end is in force, one row per name.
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
fn document_commands_take_the_full_argument_specification() {
    if !crate::support::kernel_has("\\NewDocumentCommand") {
        return;
    }
    // pdflatex refuses `!` before a leading optional argument.
    let analysis = analyze_kernel(r"\NewDocumentCommand\qx{s o >{\TrimSpaces}m +m}{#4}");
    let definition = definition(&analysis, "qx").expect("qx");
    let spec = query::signature(&analysis, definition.name).expect("signature");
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

/// For each line holding a call of `\show`, the lines of the calls it depends on for what they made.
fn made_for_show(source: &str) -> Vec<(u32, Vec<u32>)> {
    use satex::analysis::graph::{EdgeKind, VertexTag};
    let analysis = analyze(source);
    let graph = &analysis.graph;
    let shows = graph.vertices.iter().enumerate().filter(|(_, v)| {
        v.tag == VertexTag::MacroCall && analysis.interner.name(v.name) == "show" && v.span.file == analysis.main_file
    });
    let made = |i: usize| {
        let out = graph.outgoing(satex::engine::env::NodeId(i as u32)).iter();
        let mut lines: Vec<u32> = out
            .filter(|(_, kind)| kind.intersects(EdgeKind::SIDE_EFFECT_ON_CALL))
            .filter_map(|(to, _)| graph.vertex(*to))
            .filter(|v| v.tag == VertexTag::MacroCall)
            .map(|v| v.span.line)
            .collect();
        lines.sort_unstable();
        lines
    };
    shows.map(|(i, v)| (v.span.line, made(i))).collect()
}

/// a group's end gives a name back what it had (tex.web § 282), so a call after the group depends on the call that made
/// that, not on the one in the group. A global definition outlives the group (§ 283), and a call on an undecided arm
/// leaves both. Bug: the graph kept one maker for each site, the last call that ran it, so every `\begin{table}` hung
/// on the `\section` before it, whose group had set the font sizes, and a slice held the whole document.
#[test]
fn a_group_gives_back_who_made_a_definition() {
    let start = "\\def\\set#1{#1\\def\\x{s}}\\def\\show{\\x}\n\\set\\relax\n";
    let after = |text: &str| made_for_show(&format!("{start}{text}\n\\show\n")).pop().expect("a last call");
    assert_eq!(after("{\\set\\relax\\show}"), (4, vec![2]), "a local definition ends with its group");
    assert_eq!(after("\\begingroup{\\set\\relax}\\set\\relax\\endgroup"), (4, vec![2]), "in any depth");
    assert_eq!(after("{\\set\\global}"), (4, vec![3]), "a global one outlives it");
    assert_eq!(after("\\set\\relax"), (4, vec![3]), "with no group the last call made it");
    let undecided = after("\\ifnum\\pdfuniformdeviate2=0 \\set\\relax\\fi");
    assert_eq!(undecided, (4, vec![2, 3]), "either call may have made it");
    // Often enough that calls are replayed, not run: each reads what stands where it stands.
    let pair = "{\\set\\relax\\show}\n\\show\n";
    let many = made_for_show(&format!("{start}{}", pair.repeat(6)));
    let outside: Vec<_> = many.iter().filter(|(line, _)| line % 2 == 0).collect();
    assert_eq!(outside.len(), 6);
    assert!(outside.iter().all(|(_, made)| *made == [2]), "{many:?}");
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

/// Bug: backwards, every `\ref` was part of the criterion and kept the text around it.
#[test]
fn a_label_key_can_be_a_slicing_criterion() {
    let analysis = analyze_kernel("\\section{Intro}\n\\label{fig:one}\nSee \\ref{fig:one}.\n");
    let holds = |forward| {
        let names = sliced(&analysis, &["fig:one"], forward);
        ["\\label", "\\ref"].map(|call| names.iter().any(|n| n == call))
    };
    assert_eq!((holds(false), holds(true)[1]), ([true, false], true), "the label, then its reference too");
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

/// Whether a skip is sure is told per open conditional. A recursive call that reruns the same
/// `\ifnum` after an approximation leaves the outer one unsure, so its skip into the document crosses.
#[test]
fn a_recursive_conditional_leaves_the_outer_skip_unsure() {
    let source = format!(
        "{PRELUDE}\\input ../lib/r \\r{{1}}{{\\lccode\\pdfuniformdeviate 200=65 \\r{{0}}{{}}\\fi}}\\def\\a{{}}\\fi\\def\\after{{}}\n"
    );
    let analysis =
        analyze_with_library("recursive-skip", &[("r.tex", "\\def\\r#1#2{\\ifnum#1>0 #2\\else}\n")], &source);
    let crossed = diagnosed(&analysis, "conditional-crosses-file");
    assert!(
        !crossed.is_empty(),
        "{:?}",
        analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect::<Vec<_>>()
    );
}

/// A library's macro ends in a decided test, as `\FPifgt` does, and the document writes the arms. Bug: the fast tier
/// kept no record of the test, so the skip of the `\else` arm counted as unsure and the arm ran too.
#[test]
fn a_decided_test_of_a_library_skips_the_else_arm_of_the_document() {
    for test in ["\\iftrue", "\\ifnum1<2 ", "\\ifx\\a\\a", "\\ifcase0 "] {
        let source = format!("{PRELUDE}\\input ../lib/q \\q\\def\\a{{}}\\else\\def\\b{{}}\\fi\\def\\after{{}}\n");
        let analysis = analyze_with_library("decided-skip", &[("q.tex", &format!("\\def\\q{{{test}}}\n"))], &source);
        assert!(definition(&analysis, "a").expect("the true text").certain, "{test}");
        assert!(definition(&analysis, "b").is_none(), "{test}: the skipped text defines nothing");
        assert!(diagnosed(&analysis, "conditional-crosses-file").is_empty(), "{test}");
    }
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

/// A fatal error is a certain finding: a terminal read in nonstop mode ends the job (tex.web § 484),
/// and on one arm of an undecided conditional a possible one. Bug: the stop was only a diagnostic
/// row, and the linter reported nothing about a run that stopped.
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
    // tex.web § 1063: a control sequence that means a begin- or end-group character acts as it.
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
    // tex.web § 1145: `init_math` pushes a `math_shift_group`. IniTeX's `$` is other (§ 232), so set it.
    let analysis = analyze(r"\catcode`\$=3 $\def\e{1}$\def\after{2}");
    assert_eq!(depth_of(&analysis, "e"), Some(1));
    assert_eq!(depth_of(&analysis, "after"), Some(0));
}

#[test]
fn display_math_is_one_group() {
    // tex.web § 1145 and § 1197 read the second `$` at the start and the end: `$$…$$` is one group.
    // IniTeX's `$` is other (§ 232), so set it.
    let analysis = analyze(r"\catcode`\$=3 $$\def\dd{1}$$\def\after{2}");
    assert_eq!(depth_of(&analysis, "dd"), Some(1));
    assert_eq!(depth_of(&analysis, "after"), Some(0));
}

#[test]
fn aftergroup_reinserts_its_tokens_when_the_group_ends() {
    // tex.web § 326 saves the token and § 282 puts the saved tokens back in order.
    let analysis = analyze(r"\begingroup\aftergroup\gdef\aftergroup\tt\aftergroup{\aftergroup2\aftergroup}\endgroup");
    assert_eq!(body(&analysis, "tt"), "2");
    assert!(definition(&analysis, "tt").is_some_and(|d| d.global));
}

#[test]
fn a_closer_of_the_wrong_kind_is_reported() {
    // tex.web § 269 keeps the group kind. A `}` meeting `\begingroup` (§ 1069) inserts the `}`
    // and rereads `\endgroup` at the bottom level (§ 1064): "Missing } inserted", "Extra \endgroup".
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
    // `satex query controls \ifdraft` makes that one switch undecidable, which is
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
    let governed = query::controls(&analysis, "ifdraft", false);
    let macros: Vec<_> = governed.iter().filter(|r| r["tag"] == "macro").collect();
    assert_eq!(macros.len(), 2, "both arms are recorded: {governed:?}");
}

/// A switch is asked about by its stem (`draft` for `\\ifdraft`) or by the option that set it;
/// each answers what `\\ifmy@draft` governs.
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
        let governed = query::controls(&analysis, asked, false);
        let macros: Vec<_> = governed.iter().filter(|r| r["tag"] == "macro").collect();
        assert_eq!(macros.len(), 2, "`{asked}` governs both arms: {governed:?}");
    }
}

#[test]
fn a_switch_is_found_by_its_meaning_not_its_name() {
    // `satex query controls` lists what means `\iftrue` or `\iffalse`, whatever it is called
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
    // `satex query controls` without a name leaves the document's switches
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

/// Which gaps make an expansion give up on the text it assembled, and which keep it.
/// `Meaning::widens` in crates/tex/src/code.rs marks them.
///
/// A gap satex invented (`\stop` meets a `}` after text it could not follow) is a guess, so
/// the text is unknown.
///
/// An error the engine makes too keeps its text: a `\csname` that meets an unexpandable token
/// inserts `\endcsname` (tex.web § 373), as satex does, and `etex -ini` stores `N`. An argument
/// that meets the `}` of an `\edef` body inserts `\par` (§ 395, § 396): `\out` is `\par`.
/// Widening either would discard an answer satex had right.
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

/// tex.web § 392: only the text before the first delimiter is free of it. Unknown text split at
/// `macro:` may leave a `->` in the rest, which expl3's `\__cs_prefix_arg_replacement:wN` finds.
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

/// tex.web § 392: unknown digits may begin with the `1` that completes the delimiter `\mark1`.
/// A path ends the argument before `\mark`, never inside the digits.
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

/// Macros whose texts begin with disjoint token classes differ: unknown digits are never `\egroup`.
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

/// A name the arms define differently has no known meaning after the join, so its test is undecided too.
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

/// After `\ifx … \let\next\a \else \let\next\b \fi`, `\next` is `\a` or `\b`, and running it
/// runs each on its own path, so what either defines is there.
#[test]
fn a_let_dispatch_after_an_undecided_test_runs_every_meaning() {
    let analysis = analyze_splitting(&format!(r"{DISPATCH}\dispatch\def\after{{done}}"));
    let defined = names(&analysis);
    assert!(defined.contains(&"resA".to_string()) && defined.contains(&"resB".to_string()), "{defined:?}");
    assert_eq!(analysis.facts.defs.iter().filter(|d| analysis.interner.name(d.name) == "after").count(), 1);
}

/// Unsplit, the joined `\next` has an unknown meaning: running it does what either may (`may_run`).
#[test]
fn a_let_dispatch_without_splitting_may_define_both() {
    let names = names(&analyze_with_splits(&format!(r"{DISPATCH}\dispatch"), 0));
    assert!(names.contains(&"resA".to_string()) && names.contains(&"resB".to_string()), "{names:?}");
}

/// `\ifx` on a name with several joined meanings is decided for each: `\next` is `\a` or `\b`, never `\relax`.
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

/// A text with a character is never empty, whatever its unknown part. Bug (2026-12-17): tagpdf's
/// `\seq_remove_all:Nn {}` on object references forked, and the join gave a false "sequence misused".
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

/// A switch joined with `\iffalse` stays a conditional, not an unknown token whose `\else` and `\fi` are extra.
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

/// Identical diagnostics at one place are one row with a count, so a loop that repeats a mistake does not grow the
/// report. The place is where the document stands: pdfTeX prints "Extra \fi." four times for either source, with one
/// `l.1` context for the one call of `\b`, and with four contexts, each a call further, for the four calls of `\a`.
/// Counted as one row, those four said nothing of three of the calls to mend.
#[test]
fn identical_diagnostics_are_counted_not_repeated() {
    let rows = |source: &str| -> Vec<(Option<satex::engine::tex::Span>, u32)> {
        let analysis = analyze(source);
        let found = analysis.facts.diagnostics.iter().filter(|d| d.code == Code::ExtraFi);
        found.map(|d| (d.origin, d.count)).collect()
    };
    let one = rows(r"\def\a{\fi}\def\b{\a\a\a\a}\b");
    assert!(matches!(one[..], [(_, 4)]), "one call: {one:?}");
    let four = rows(r"\def\a{\fi}\a\a\a\a");
    assert_eq!(four.iter().map(|r| r.1).collect::<Vec<_>>(), [1; 4], "{four:?}");
    assert!(four.windows(2).all(|w| w[0].0.map(|s| s.col) < w[1].0.map(|s| s.col)), "a row per call: {four:?}");
}

/// Unknown text may hold a delimiter: a delimited argument ends in it, and the rest is read once,
/// not past the end of the input.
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

/// A loop that splits unknown text at its spaces ends: the rest is split once (microtype's `\MT@rem@last@space`).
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

/// Token lists a join left in a register stay exact through `\the` and `\meaning`, so a delimited scan splits them as TeX does.
#[test]
fn a_joined_token_register_stays_exact_through_the_and_meaning() {
    let analysis = analyze(
        r"\ifnum\pdfuniformdeviate2=0 \toks0{a b}\else\toks0{c d e}\fi
\edef\u{\the\toks0}\def\x#1 #2\stop{}\expandafter\x\u\stop
\def\strip#1>{}\def\y#1 #2\stop{}\expandafter\expandafter\expandafter\y\expandafter\strip\meaning\u\stop",
    );
    assert!(diagnosed(&analysis, "argument-ends-in-unknown").is_empty());
}

/// A loop with an undecided exit and an unknown counter: the head joins each pass's state and
/// widens what still grows, so the run ends and the counter is no particular number after it.
#[test]
fn a_loop_with_an_unknown_bound_reaches_a_widened_fixpoint() {
    let analysis = analyze_splitting(
        r"\setbox0\hbox to\pdfnormaldeviate sp{}\count1=0 \def\body{\advance\count1 by 1 \ifnum\count1=3 \def\third{yes}\fi}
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
        r"\setbox0\hbox to\pdfnormaldeviate sp{}\dimen1=\wd0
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
        r"\setbox0\hbox to\pdfnormaldeviate sp{}\dimen1=\wd0
          \ifdim\dimen1>2pt \ifdim\dimexpr\dimen1\relax>1pt \def\yes{1}\else\def\no{1}\fi\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"yes".to_string()) && !defined.contains(&"no".to_string()), "{defined:?}");
}

/// A dimension `\the` printed into a macro narrows like a register: a repeated test is decided
/// (tcolorbox's `\tcb@check@for@final@box`). Bug: only registers narrowed, so the impossible arm raised an error.
#[test]
fn a_printed_dimension_narrows_like_its_register() {
    let analysis = analyze(
        r"\setbox0\hbox to\pdfnormaldeviate sp{}\dimen1=\wd0
          \ifdim\dimen1<0pt \else \edef\a{\the\dimen1}
            \ifdim\a>5pt \ifdim\a>\dimexpr5pt+0pt\relax \def\yes{1}\else\def\no{1}\fi\fi
          \fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"yes".to_string()) && !defined.contains(&"no".to_string()), "{defined:?}");
}

/// Two unknown, non-negative printed dimensions: a test of one against the other teaches each arm
/// their difference, so a later test it implies is decided (tcolorbox's `\tcb@check@for@final@box`).
/// Bug: the impossible arm called `\enlargethispage` with any height ("dangerously large").
#[test]
fn a_test_of_two_unknown_dimensions_decides_what_it_implies() {
    let analysis = analyze(
        r"\setbox0\hbox to\pdfnormaldeviate sp{}\setbox2\hbox to\pdfnormaldeviate sp{}\dimen1=\wd0 \dimen2=\wd2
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

/// A macro two arms defined as two dimensions, read where no path may part (inside `\edef`), is a
/// dimension in their hull. Bug: a sum over it could be any dimension, even a negative one.
#[test]
fn a_dimension_of_two_arms_reads_as_their_hull() {
    let analysis = analyze(
        r"\setbox0\hbox to\pdfnormaldeviate sp{}\dimen1=\wd0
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

/// A box's length is one length on the path: `\ifnum` reads its interval, and a test narrows what
/// `\the` prints in the arm (tcolorbox's `\tcb@defToTotalHeightBreakable`). Bug: a width counted as any number.
#[test]
fn a_test_narrows_the_length_of_a_box() {
    let analysis = analyze(
        r"\setbox0\hbox to\pdfnormaldeviate sp{}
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

/// A call from a later place of one text is a new call, not a loop pass: nothing is summarized.
/// Bug (27a7a3c3, tikz `fit`): the head counted every arrival, so the eight calls of
/// `\tikz@lib@fit@adjust` were summarized as a loop that never converges.
#[test]
fn sibling_calls_of_a_min_max_macro_are_no_loop() {
    let points = ["a", "b"];
    let calls = 4 * points.len() as u64;
    // Paths walk the points side by side, as a picture's paths do. No call summaries.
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

/// What a `_` awaits is its own path's operand, never another path's.
/// Bug (a thesis formula `R_{…}`): the awaited operand was the machine's, so a false
/// "missing { inserted" put a `{` before the second path's `_`.
#[test]
fn a_script_awaits_its_operand_on_its_own_path() {
    // Two paths read one formula side by side.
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

/// `\edef` expands what a macro leaves, also where a join left two texts. The stored text holds
/// the values of that moment. Bug (tikz `fit`): the texts were stored unexpanded, so pgfmath
/// raised a false "Missing number".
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

/// Unknown digits taken as one token are one digit, 0 to 9: a name built from it is one of ten
/// names, so `\ifx` against `\relax` is decided when all ten are defined (pgfmath's number check).
#[test]
fn one_unknown_digit_names_one_of_ten_names() {
    let analysis = analyze(
        r"\setbox0\hbox to\pdfnormaldeviate sp{}\dimen1=\wd0 \def\d#1{\expandafter\def\csname d@#1\endcsname{}}
          \d0\d1\d2\d3\d4\d5\d6\d7\d8\d9
          \def\a#1{\expandafter\ifx\csname d@\string#1\endcsname\relax\def\no{}\else\def\yes{}\fi}
          \ifdim\dimen1<0pt \else\edef\t{\the\dimen1}\expandafter\a\t\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"yes".to_string()) && !defined.contains(&"no".to_string()), "{defined:?}");
}

/// Bug: only the first 10000 spellings were looked up and defined (a definition of `d@?????` never reached `d@12345`),
/// and each `\csname` built and interned all of them outside every budget, so a paper with nested such names ran past
/// `limits.seconds` without end.
#[test]
fn a_name_over_many_unknown_digits_is_one_of_its_family() {
    let analysis = analyze(
        r"\setbox0\hbox to\pdfnormaldeviate sp{}\dimen1=\wd0 \def\new{new}\expandafter\def\csname d@12345\endcsname{known}
          \def\a#1#2\stop{\expandafter\def\csname d@\string#1\string#1\string#1\string#1\string#1\endcsname{new}}
          \ifdim\dimen1<0pt \else\edef\t{\the\dimen1}\expandafter\a\t\stop
          \expandafter\ifx\csname d@12345\endcsname\new\def\yes{}\else\def\no{}\fi\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"yes".to_string()) && defined.contains(&"no".to_string()), "{defined:?}");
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

/// pgfmath's octal test: a digit-by-digit number begins with `0` only when it is 0. The paths
/// that read more digits stay apart at the loop, so none reaches the octal arm with more digits.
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

/// `\the` never prints a leading zero (tex.web § 103), so a dimension of at least 1pt
/// is not `\if` against `0` (pgfmath's octal-prefix test).
#[test]
fn the_of_a_dimension_of_at_least_1pt_does_not_begin_with_0() {
    let analysis = analyze(
        r"\setbox0\hbox to\pdfnormaldeviate sp{}\dimen1=\wd0 \def\a#1#2\end{\if\noexpand#10\def\zero{}\else\def\other{}\fi}
          \ifdim\dimen1<1pt \else\ifdim\dimen1>100pt \else\edef\t{\the\dimen1}\expandafter\a\t\end\fi\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"other".to_string()) && !defined.contains(&"zero".to_string()), "{defined:?}");
}

/// A dimension in (-1pt, 1pt) may print `-0.` (tex.web § 103), so its `-` arm spells `0` too.
#[test]
fn the_of_a_small_negative_dimension_may_print_minus_0() {
    let analysis = analyze(
        r"\dimen1=\pdfuniformdeviate 131072sp \advance\dimen1 -65536sp \edef\t{\the\dimen1}
          \def\a#1#2#3\end{\if-\noexpand#1\if0\noexpand#2\def\negzero{}\fi\fi}\expandafter\a\t\end",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"negzero".to_string()), "{defined:?}");
}

/// A printed dimension spells `-?[0-9]+.[0-9]+pt`, so `--` never lies in it (graphics'
/// `\GPT@ZapMinusMinus`). Bug: `-` counted as a digit, so the scan cut the number at a `--`.
#[test]
fn a_two_token_delimiter_passes_printed_digits() {
    let analysis = analyze(
        r"\def\z#1--#2\nil{\def\one{#1}\def\two{#2}}\def\nil{\nil}
          \setbox0\hbox{\the\pdfrandomseed}\edef\p{\the\wd0}\expandafter\z\p--\nil",
    );
    assert_eq!(body(&analysis, "two"), "");
    assert!(body(&analysis, "one").ends_with("pt"), "{}", body(&analysis, "one"));
}

/// `\csname` over a text that is `aa` or `bb` names one of two control sequences, and `\string` prints one of the two
/// names (tex.web §§ 262, 372). Bug: both printed satex's own mark for such a name, both names in one after NUL
/// characters, and `satex query files` listed that as a file fontspec looked for.
#[test]
fn a_name_that_is_one_of_two_prints_as_one_of_them() {
    let analysis = analyze(
        r"\ifnum\pdfrandomseed=3 \def\x{aa}\else\def\x{bb}\fi \def\cut#1.#2\nil{\def\r{#2}}
          \edef\y{\expandafter\string\csname\x.end\endcsname}\expandafter\cut\y\nil
          \edef\z{\detokenize\expandafter{\csname\x.end\endcsname}}",
    );
    assert_eq!(body(&analysis, "r"), "end", "the end both names share");
    for name in ["y", "z"] {
        let text = body(&analysis, name);
        assert!(!text.contains('\0'), "\\{name} holds satex's own mark: {text:?}");
    }
}

/// `\csname` over one of two texts is one of two names, and where both mean the same (both undefined, so `\relax`,
/// tex.web § 372) the run need not part to go on. What TeX does to the one name is kept as a possibility for each: it
/// is `\relax` now, a later definition under its own name reaches a text that holds it, and as a delimiter it is
/// matched by name (§ 392). pdfTeX: with `aa`, `\ifcsname m@aa` holds, `\r` is `LATE` and `\got` is `Q`; with `bb` none
/// is so.
#[test]
fn a_name_that_is_one_of_two_alike_is_either() {
    const EITHER: &str = r"\ifnum\pdfuniformdeviate 2=0 \def\x{aa}\else\def\x{bb}\fi ";
    let rows = [
        ("it is relax", r"\expandafter\let\expandafter\k\csname m@\x\endcsname\ifx\k\relax\def\Hit{}\fi", true),
        (
            "the other may be undefined",
            r"\edef\k{\csname m@\x\endcsname}\ifcsname m@aa\endcsname\else\def\Hit{}\fi",
            true,
        ),
        ("the first may be relax", r"\begingroup\csname m@\x\endcsname\ifcsname m@aa\endcsname\gdef\Hit{}\fi", true),
        (
            "defined later under its own name",
            r"\edef\s{\csname n@\x\endcsname}\expandafter\def\csname n@aa\endcsname{LATE}\edef\r{\s}\def\W{LATE}\ifx\r\W\def\Hit{}\fi",
            true,
        ),
        (
            "a delimiter",
            r"\def\cut#1\aa{\def\got{#1}}\expandafter\cut\expandafter Q\csname\x\endcsname Z\aa\def\W{Q}\ifx\got\W\def\Hit{}\fi",
            true,
        ),
        (
            "one choice read twice",
            r"\def\n#1{\csname#1#1\endcsname}\expandafter\n\expandafter{\x}\ifcsname aabb\endcsname\def\Hit{}\fi",
            false,
        ),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |&(_, source, want)| {
            let got = crate::support::maybe_defined(&analyze(&format!("{EITHER}{source}")), "Hit");
            (got != want).then(|| format!("reached: {got}"))
        },
    );
}

/// `\csname` makes an undefined name `\relax` (tex.web § 372), so pdfTeX's `\ifcsname` holds for the name `\y` was, and
/// for no other. The `\relax` ends the number: without it `\count1` is still 0 where the name is built.
#[test]
fn a_name_that_is_one_of_several_may_be_relax_after() {
    let sources = [
        r"\count1=\pdfuniformdeviate 3 \relax\edef\y{f@\the\count1}",
        r"\count1=\pdfuniformdeviate 10 \relax\edef\y{f@\the\count1}",
        r"\count1=\pdfelapsedtime \relax\edef\y{f@\the\count1}",
        r"\count1=\pdfelapsedtime \relax\edef\y{\ifcase\count1 f@0\or f@1\or f@2\else f@a\fi}",
        r"\count1=\pdfelapsedtime \relax\edef\y{f@\ifcase\count1 0\or 1\or 2\else a\fi}\ifnum\count1=5 \def\used{}\expandafter\def\csname f@1\endcsname{}\fi",
    ];
    for source in sources {
        // Past the paths a command may part into, the name stays one of several.
        for paths in [1, 32] {
            let mut cfg = crate::support::bare();
            cfg.limits.site_forks = paths;
            let tests = r"\csname\y\endcsname \ifcsname f@1\endcsname\def\Hit{}\else\def\Miss{}\fi
                \expandafter\ifx\csname f@1\endcsname\relax\def\Relax{}\fi";
            let analysis = Machine::analyze(&format!("{}{source}{tests}", crate::support::PRELUDE), None, &cfg);
            for name in ["Hit", "Miss", "Relax"] {
                assert!(crate::support::maybe_defined(&analysis, name), "\\{name} after {source}, {paths} paths");
            }
        }
    }
}

/// `\csname` over an unknown number touches only the names the number spells. `\foo12` (digits read as letters) stays
/// undefined for certain, `\foo2` is `\relax` in some runs and undefined in the others: both are said. pdfTeX: "Undefined
/// control sequence" for `\foo12` in every run, for `\foo2` unless `\count1` is 2.
#[test]
fn a_name_a_csname_cannot_have_made_stays_undefined() {
    use satex::analysis::facts::MeaningKind;
    // Few names, one digit, and an interval too wide for a path each.
    let numbers = [("4", "2", "12"), ("10", "2", "12"), ("60", "12", "112")];
    for ((below, in_it, beyond), paths) in numbers.into_iter().flat_map(|row| [(row, 1), (row, 64)]) {
        let mut cfg = crate::support::bare();
        cfg.limits.site_forks = paths;
        let source = format!(
            r"{PRELUDE}\count1=\pdfuniformdeviate {below} \relax\csname foo\the\count1\endcsname
              \catcode`\2=11 \catcode`\1=11 \foo{beyond} \foo{in_it} "
        );
        let analysis = Machine::analyze(&source, None, &cfg);
        let kinds = |name: &str| -> Vec<MeaningKind> {
            let uses = analysis.facts.expansions.iter();
            uses.filter(|e| analysis.interner.name(e.name) == name).map(|e| e.meaning).collect()
        };
        let (beyond, in_it) = (kinds(&format!("foo{beyond}")), kinds(&format!("foo{in_it}")));
        let certain = |k: &MeaningKind| *k == MeaningKind::Undefined;
        assert!(!beyond.is_empty() && beyond.iter().all(certain), "below {below}, {paths} paths: {beyond:?}");
        assert!(in_it.iter().any(|k| k.undefined()), "below {below}, {paths} paths: {in_it:?}");
    }
}

/// One read of one of several texts settles it for the copies still waiting: a test found `#1`
/// not empty, so the guarded call never meets `\nil`. Bug (graphics' `\GPT@Reverse`): a copy
/// held every text again, and a false arm took the delimiter for an argument.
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

/// Two choices spelling one token: reading one settles nothing of the other. Pins that
/// [`Machine::narrow_one_of_copies`] leaves a token made twice alone.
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

/// `\the` prints no leading zero (tex.web §§ 103, 104): a `0` alone is the whole integer part.
#[test]
fn the_of_an_unknown_number_has_nothing_after_a_leading_0() {
    leading_0_with(crate::support::bare());
}

/// Same with few paths before a join: what the joined code may define still counts.
#[test]
fn the_of_an_unknown_number_has_nothing_after_a_leading_0_when_joined_early() {
    let mut cfg = crate::support::bare();
    cfg.limits.alike = 4;
    leading_0_with(cfg);
}

/// Joined past `limits.paths`, the left code becomes unknown text, but what it may define stays defined.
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

/// TeX's arithmetic on joined values, member by member (tex.web §§ 1238-1240, etex.ch `fract`):
/// `\advance` wraps, `\multiply` and `\divide` keep the register on overflow or zero, `\numexpr`
/// rounds, and `\ifcase` runs only the arms its values reach.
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
        r"\setbox0\hbox to\pdfnormaldeviate sp{}\dimen1=\wd0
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

// Each probe uses a number satex cannot follow (`\pdfuniformdeviate`) where the engine names a
// stream, register, character or font. Such a number must widen: never a concrete guess, never a dropped assignment.

/// tex.web § 510: an unpinned stream number in `\ifeof` names none of them.
#[test]
fn an_ifeof_of_a_stream_satex_cannot_pin_down_is_undecided() {
    let analysis = analyze(r"\count0=\pdfuniformdeviate 9\relax \ifeof\count0 \def\yes{}\else\def\no{}\fi");
    let defined = names(&analysis);
    assert!(defined.contains(&"yes".to_string()) && defined.contains(&"no".to_string()), "{defined:?}");
}

/// tex.web § 1275: an unpinned stream number in `\openin` leaves every stream it may name at end.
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

/// tex.web § 484: a `\read` from the terminal ends the job in nonstop mode, which an unpinned stream may not.
#[test]
fn a_read_from_a_stream_satex_cannot_pin_down_does_not_end_the_job() {
    let analysis = analyze(r"\count0=\pdfuniformdeviate 9 \read\count0 to\line \def\after{}");
    let defined = names(&analysis);
    assert!(defined.contains(&"after".to_string()), "the run went on: {defined:?}");
    assert!(diagnosed(&analysis, "terminal-read-fatal").is_empty());
}

/// `\toks0=\toks⟨n⟩` copies the other register (tex.web § 1227); an unpinned `n` is unknown text, not an empty list.
#[test]
fn a_toks_register_satex_cannot_pin_down_reads_as_unknown_text() {
    let analysis = analyze(
        r"\count0=\pdfuniformdeviate 9 \toks1={a}\toks1=\toks\count0
          \edef\copied{\the\toks1}\def\marker{a}",
    );
    assert_ne!(body(&analysis, "copied"), "", "the copy is not the empty list");
    assert_ne!(body(&analysis, "copied"), "a", "and not what the register held before");
}

/// A never-assigned token register holds the empty list (tex.web § 232), also when copied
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

/// `\string` of a name built from unknown text prints category-12 characters and spaces (tex.web
/// § 464): no control sequence in it, so a scan for one passes over it (expl3's `\__file_name_expand:n`).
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

/// Bug: the digits printed as any printed text, so `\input{part-\the\count0}` looped on quotes the name could not hold
/// until `limits.line_steps` and never reached the end of the document.
#[test]
fn the_string_of_a_name_around_unknown_digits_prints_digits() {
    let analysis = analyze(
        r##"\count0=\pdfuniformdeviate 9 \edef\u{\the\count0}
          \edef\x{\expandafter\string\csname a\u b\endcsname}
          \def\g#1"#2\stop{\def\got{#1}}\expandafter\g\x"c\stop\def\R{done}"##,
    );
    assert_eq!(analysis.forks, 0, "a quote was looked for in digits");
    assert!(body(&analysis, "got").ends_with('b'), "{}", body(&analysis, "got"));
    assert!(definition(&analysis, "R").is_some());
}

/// in math `\/` is a kern of 0 whatever stands before it (tex.web § 1112), not the italic correction of a character, so
/// a formula with it has a known size. Bug: the kern was unknown, so a URL with a hyphen (url.sty sets `-` as
/// `\mathchar\sb{\/}`) made the title box of a class unknown and every later size test on the page forked (a paper's
/// e-mail address cost 20 times the forks).
#[test]
fn an_italic_correction_in_math_is_a_kern_of_zero() {
    let analysis = analyze_kernel(r"\setbox0\hbox{$\/$}\ifdim\wd0>0pt \def\wide{}\else\def\none{}\fi");
    let defined = names(&analysis);
    assert!(defined.contains(&"none".to_string()) && !defined.contains(&"wide".to_string()), "{defined:?}");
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

/// tex.web § 1232: an unpinned character's `\catcode` may change any category, structural ones
/// included. The path splits per category where the reader meets one that may be structural.
#[test]
fn a_catcode_of_a_character_satex_cannot_pin_down_splits_where_the_reader_meets_it() {
    let analysis = analyze(
        r"\count0=\pdfuniformdeviate 999 \catcode\count0=11
          \edef\after{\the\catcode`\a}",
    );
    assert!(!diagnosed(&analysis, "unknown-catcode").is_empty());
    assert!(definition(&analysis, "after").is_some(), "read where `\\` and the braces were not hit");
}

/// With a narrow interval only the categories it may name go unknown, so braces and letters stay known.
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

/// An assignment through an unpinned character number leaves each character it may name at its
/// old or new category. Holds for a narrow interval and a wide one.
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

/// tex.web §§ 232, 498: past the `\fi` a category is the join of the arms, not the first arm's
/// table (`pdftex` prints `11` or `12` for `\the\catcode`\@` when the count is 11 or 12).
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

/// Likewise for the code tables (`\lccode` and kin): the entry is not read back at the default.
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

/// tex.web § 1077: a `\setbox` through an unpinned register may fill any box, so none is known void.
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

/// tex.web § 580: a `\fontdimen` assigned an unfollowed value is no longer the font's parameter.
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

/// Each `\parshape` line spans its indent and length (tex.web § 889). Bug: lines of unlike lengths left a box's width
/// unknown, though all end at one place, as listings' broken lines do, and tcolorbox's listings forked on it.
#[test]
fn a_box_of_unlike_parshape_lines_is_as_wide_as_they_reach() {
    let shaped =
        |lines: &str, then: &str| out(&format!(r"\setbox0\vbox{{\parshape 2 {lines} \noindent\hbox{{}}\par}}{then}"));
    assert_eq!(shaped("0pt 300pt 20pt 280pt", r"\edef\out{\the\wd0}"), "300.0pt");
    let within = r"\def\out{within}\ifdim\wd0<300pt \def\out{less}\fi\ifdim\wd0>310pt \def\out{more}\fi";
    assert_eq!(shaped("0pt 300pt 20pt 290pt", within), "within");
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

/// Pairs after an unpinned `\parshape` count are lines, not commands. Bug: wrapfig's unread
/// `\z@ \hsize` ran as an assignment, so `\prevgraf` read 22609920 and the next shape asked for 22 million lines.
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

/// TeX reads every line a `\parshape` count names (tex.web § 1248). satex keeps
/// `limits.parshape_lines` of them and the budgets bound the rest. Bug: 2147483647 lines each
/// got two names, so memory ran out first (wrapfig under TeX Live 2019).
#[test]
fn a_huge_parshape_count_is_read_within_the_budgets() {
    let analysis = analyze(r"\parshape 2147483647 \def\after{}");
    assert!(analysis.interner.len() < 1_000_000, "{} names", analysis.interner.len());
}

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

/// tex.web § 1370: a `\write` to an unpinned stream may reach the shell, so a shell escape is possible.
#[test]
fn a_write_to_a_stream_satex_cannot_pin_down_may_be_a_shell_escape() {
    let analysis = analyze(r"\count0=\pdfuniformdeviate 9 \immediate\write\count0{ls}");
    let kinds: Vec<_> = analysis.facts.occurrences.iter().map(|o| o.kind).collect();
    assert!(kinds.contains(&OccKind::ShellEscape), "{kinds:?}");
    assert!(!diagnosed(&analysis, "unknown-write-stream").is_empty());
}

/// tex.web §§ 395-396: an argument that runs into the `}` of its group gets "Argument of \grab has
/// an extra }", the `\par` ends the call as a runaway, and `\got` is never defined. Dropping only
/// the argument once ran the body as if it were empty.
#[test]
fn an_argument_scan_that_ran_into_a_brace_drops_the_call() {
    let analysis = analyze(r"\def\grab#1\stop{\def\got{#1}}{\grab abc}");
    for code in ["extra-right-brace", "runaway-argument"] {
        assert_eq!(diagnosed(&analysis, code).len(), 1, "{code}");
    }
    assert!(diagnosed(&analysis, "unbalanced-argument").is_empty());
    assert!(!analysis.facts.defs.iter().any(|d| analysis.interner.name(d.name) == "got"), "the call was dropped");
}

/// The extra `}` names the macro whose argument is read (TeX's `warning_index`), not the line's
/// call: `\grab` called from `\zcall`'s body is "Argument of \grab".
#[test]
fn an_extra_brace_names_the_macro_reading_the_argument() {
    let analysis = analyze(r"\def\grab#1\stop{}\def\zcall{\grab}{\zcall abc}");
    assert_eq!(diagnosed(&analysis, "extra-right-brace"), ["Argument of \\grab has an extra }"]);
}

/// tex.web § 392: an argument counts braces, and unfollowed text may hold a `{` or `}`. Inside
/// such a group the delimiter found is not known to end the argument. Bug: `\got` came out as
/// `{xQy}z` with the braces taken on trust.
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

/// tex.web § 366: a call satex stops expanding did not expand to nothing. A scan that cannot find
/// its argument's delimiter looks in the same place every round, so the loop is widened at its
/// head, not run to the per-site bound. Bug: one `\IfFileExists` raised `unbalanced-argument` 98297 times.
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
        .filter(|d| matches!(d.code, Code::ExtraRightBrace | Code::ArgumentEndsInUnknown))
        .map(|d| d.count)
        .sum();
    assert!(raised > 0, "the scan does run into the end of its group");
    assert!(raised < 1000, "the loop around it is widened, not run out: {raised}");
}

/// tex.web § 366: a recursion that only assigns and re-enters has read nothing. The per-site
/// bound counts assignments as progress, so such a recursion ran to the stall limit. Reading on
/// is therefore counted separately.
#[test]
fn a_recursion_that_only_assigns_is_bounded_before_the_stall() {
    let analysis = analyze(r"\def\spin{\count255=1 \spin}\spin");
    let codes: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&"recursion-widened"), "the loop is widened where it is found: {codes:?}");
    assert!(!codes.contains(&"line-budget-cut"), "and not left to the line guard: {codes:?}");
}

/// The cut must not touch a loop that decides its test: `\@tfor` assigns its variable each round
/// and reads nothing, yet reaches every item's body.
#[test]
fn an_ordinary_loop_over_twenty_items_is_not_cut() {
    let analysis =
        analyze_kernel(r"\makeatletter\def\acc{}\@tfor\itm:=abcdefghijklmnopqrst\do{\edef\acc{\acc\itm}}\makeatother");
    assert_eq!(last_body(&analysis, "acc"), "abcdefghijklmnopqrst");
    assert_eq!(diagnosed(&analysis, "recursion-widened").len(), 0);
    assert_eq!(diagnosed(&analysis, "line-budget-cut").len(), 0);
}

/// tex.web §§ 232, 344: only category 13 (active) runs a meaning, so an unpinned character can
/// do only what the document's active characters could. A character nothing binds leaves the run as precise as before.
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

/// `\pdffilemoddate` of an existing file is `D:`, fourteen digits and a zone. epstopdf takes it
/// apart with eight undelimited parameters, which unknown text of any length ran past the `\fi`.
#[test]
fn file_mod_date_keeps_its_form() {
    let analysis = analyze(concat!(
        r"\def\D#1\nil{\ifx\relax#1\relax\else\DD#1\nil\fi\def\after{ok}}",
        r"\def\DD#1:#2#3#4#5#6#7#8#9{\def\day{#8#9}\T}",
        r"\def\T#1#2#3#4#5#6#7\nil{\def\time{#1#2}}",
        r"\expandafter\expandafter\expandafter\D\pdffilemoddate{Cargo.toml}\nil",
    ));
    let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(!codes.contains(&"unbalanced-conditional"), "{codes:?}");
    assert_eq!(last_body(&analysis, "after"), "ok");
    assert!(names(&analysis).iter().any(|n| n == "time"), "the time part is parsed");
}

/// A macro reversing unknown digits one at a time (graphics' `\GPT@Reverse`): each length is a path
/// that ends, the passes meet at one loop head, and the result is digits, never a runaway.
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
    let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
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

/// tex.web §§ 338, 396: a file ending inside an argument is one certain error at the call, not
/// "Paragraph ended" (`\newcommand` makes `\long` macros), and the unclosed group is the same cause. TeX drops the `\end{document}` it read,
/// so the job ends with "*** (job aborted, no legal \end found)", as pdflatex says.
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

/// tex.web § 396: a `\par` in a non-`\long` argument is an error at the call, and the `}` left
/// behind is a second one (§ 1068, "Too many }'s").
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

/// `\the` of an unknown dimension is sign, digits, `.`, digits and `pt` in category 12. Splitting
/// it per character or by `pt` leaves the text after it intact.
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

/// A text box has its font's metrics as size (pdflatex: 15.27782pt, 6.94444pt, 0.0pt), and an
/// hbox's height and depth are never negative (tex.web § 649).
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

/// Inline math of plain characters adds their boxes: `$N$` is 9.12497pt wide (with its italic
/// correction) and 6.83331pt high in pdflatex. Math satex does not follow still leaves the height non-negative.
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

/// A loop counting the characters of an unknown dimension's `\the` yields a range, never one number.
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

/// Two rests printed by one macro are two texts: a test on the first teaches nothing of the second.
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

/// A paragraph in a `\vbox` is broken into lines (tex.web §§ 813-890) and stacked with interline glue (§ 679).
#[test]
fn a_paragraph_with_a_forced_break_has_its_lines_height() {
    let out = article_sizes(r"\setbox0\vbox{\hsize=4cm p\\r}\xdef\out{\the\ht0/\the\dp0/\the\wd0}");
    assert_eq!(out, "16.30554pt/0.0pt/113.81102pt");
}

/// LaTeX's `\par` after `\strut` asks `\lastnodetype` (a character: 0 or 7, never 11) and may add `\hskip0pt`, and § 816 makes the final glue a
/// `\penalty10000`, so with finite stretch (TikZ's `align=center`) it stays one line.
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
    // 3pt short with 2em of stretch: badness 0 (§ 108), and one line beats any break (§ 859).
    let out = article_sizes(&format!(
        r"\setbox2\hbox{{ab cd}}\setbox0\vbox{{\hsize=\wd2 \advance\hsize 3pt{skips}\noindent ab cd\par}}\xdef\out{{\the\ht0/\the\dp0/\the\wd0}}"
    ));
    assert_eq!(out, "6.94444pt/0.0pt/26.88893pt");
}

/// pdfTeX's `\pdfendlink` and `\pdfstartlink` append a whatsit, so `\unskip` after a link takes nothing.
#[test]
fn a_link_ends_in_a_whatsit() {
    let out = article_sizes(
        r"\setbox0\hbox{\pdfstartlink user{/S}A\pdfendlink\xdef\t{\the\lastnodetype}\unskip}\xdef\out{\t/\the\wd0}",
    );
    assert_eq!(out, "9/7.50002pt");
}

/// A font one path loaded is that font or `\relax` after the join, and neither expands, so
/// `\selectfont`'s `\xdef\font@name` keeps the name and the parbox stays horizontal.
#[test]
fn a_font_loaded_on_one_path_keeps_its_name() {
    let out = article_sizes(
        r"\ifnum\pdfuniformdeviate2=0 \textsc{a}\fi
          \setbox0\hbox{\parbox{3cm}{\textsc{One}\ifvmode\xdef\out{V}\else\xdef\out{H}\fi}}",
    );
    assert_eq!(out, "H");
}

/// `\ifx` of printed digits, possibly none, against `\relax` is never equal (tex.web § 507).
#[test]
fn digits_that_may_be_none_never_equal_a_command() {
    let out = article_sizes(
        r"\setbox0\hbox{\the\pdfrandomseed}\edef\w{\the\wd0}\def\a#1#2.#3\end{\def\r{#2}}\expandafter\a\w\end
          \def\e{\relax}\ifx\r\e\xdef\out{T}\else\xdef\out{F}\fi",
    );
    assert_eq!(out, "F");
}

/// Expanding `\ifdim\lastkern` inside a word does not end it: `A` and `V` still kern (tex.web
/// §§ 1034-1036, as csquotes relies on). A `\write` is a whatsit (§§ 1348, 1375), a font setting nothing.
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

/// A centred minipage is a `\vcenter` on the axis (tex.web § 736), and two paragraphs stack the same way.
#[test]
fn a_minipage_of_two_lines_has_its_exact_size() {
    let out =
        article_sizes(r"\setbox0\hbox{\begin{minipage}{3cm}ab\\cg\end{minipage}}\xdef\out{\the\ht0/\the\dp0/\the\wd0}");
    assert_eq!(out, "12.94444pt/7.94444pt/85.35826pt");
    let out = article_sizes(r"\setbox0\vbox{\hsize=4cm p\par r}\xdef\out{\the\ht0/\the\dp0/\the\wd0}");
    assert_eq!(out, "16.30554pt/0.0pt/113.81102pt");
}

/// With an unknown line width the breaks are unknown too: the height is a range from one line to
/// one per breakpoint (four words, nine breakpoints with hyphenation, ten lines), rounded up to a power
/// of two (16 lines of 12pt at most, so a word typed in leaves the bound as it was), never one number and
/// never negative. See `incremental::letters_typed_into_a_paragraph_of_unknown_lines…`.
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

/// Past `limits.choices` the reversal still over-approximates: never an empty or partial body silently.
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
        let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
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

/// An image is its PDF page's crop box, else its media box (pdfTeX manual, "Graphics").
/// `\ ` in math is glue, not an atom (tex.web § 1045). Bug: `~` in a TikZ node's formula lost the
/// box's width, so every path drawn from the node forked in pgfmath.
#[test]
fn a_control_space_in_math_keeps_the_width() {
    assert_eq!(article_sizes(r"\setbox0\hbox{$x\ $}\xdef\out{\the\wd0}"), "9.0486pt");
}

/// `\unhbox` uncovers the box's last node (tex.web § 1110), with its ligature flag. Bug: the flag
/// was dropped, so microtype's `\ifnum\lastnodetype=7` probe forked at each token of every item.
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

/// An `\halign`'s rows are packed naturally (tex.web §§ 796, 799): never negative height or depth,
/// and exact where the entries are known.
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

/// tex.web § 372: `\meaning` of a name built from unknown digits is one of its family's meanings, or `\relax`:
/// a path each, never unknown text.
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

/// tex.web § 294: `\meaning` prints unknown text as characters of its class, never as a name, so a
/// delimited split sees only the real delimiters (xcolor's sanitize).
#[test]
fn meaning_of_an_unknown_body_hides_no_delimiter() {
    let analysis = analyze(
        r"\edef\a{x\number\pdfuniformdeviate 9 y}\def\b#1:#2:#3\stop{\def\c{#3}}\expandafter\b\meaning\a:\stop",
    );
    assert_eq!(last_body(&analysis, "c"), "");
}

/// tex.web § 392: inside a group no delimiter matches, so where the argument ends stays known, and
/// the argument stays typed.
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

/// A name `\string` prints under an unknown `\escapechar` is at most one character and the name
/// (tex.web §§ 63, 464), so a delimited scan (expl3's file name cleanup) finds it and what follows stays known.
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

/// tex.web §§ 1046-1047: the missing `$` is found for math-only primitives and for `\par` in math,
/// also from macro bodies. Pins the shortcut that skips the check only for library text outside math.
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

/// A loop summary widens only the bounds its passes moved: a counter counted up from 0 stays
/// non-negative, and a name the loop may define stays a digits macro or undefined.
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

/// Every number of 11000..11999 is spelled with a leading `1`, so `\sep 1` matches at once and the
/// argument is `x`. Bug (H5, l3fp's `\__fp_exp_after_normal:Nwwwww`): the read forked on that `1`,
/// and once forks ran out it read past the real end, so every `\fp_eval:n` value was lost.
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

/// Typed text that cannot hold a whole delimiter (`|\End` names a control sequence) meets it only
/// where the text ends, so `\End` is never left behind to run (hyperref's `\HyPsd@RemoveMask`).
/// In library code only the arm that ran away is refuted (`analysis.assume_compiles`).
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

/// Edge cases (a multi-token delimiter, a lone control sequence, a class without it): the argument is all the text.
#[test]
fn a_delimiter_the_text_cannot_hold_is_met_after_it() {
    for (fill, delimiter) in [("a", "\\End"), ("|", "\\End"), ("a", "|\\End"), ("|", "||\\End"), ("a|", "|\\End")] {
        let analysis = delimited_over_unknown_repeats(fill, delimiter);
        let case = format!("{fill} then {delimiter}");
        assert!(crate::support::defined(&analysis, "r"), "{case}: the argument ends at the delimiter after the text");
        assert!(crate::support::undefined(&analysis, "End"), "{case}: `\\End` is never an argument");
    }
}

/// A delimiter inside braces never matches (tex.web § 392): the read goes on to the real one.
#[test]
fn a_delimiter_in_braces_of_unknown_text_is_no_end() {
    let analysis = delimited_over_unknown_repeats("{|}", "|\\End");
    assert!(crate::support::defined(&analysis, "r"), "the argument ends after the braced texts");
}

/// A recursion cutting the rest its call put back reads that rest on instead of parting again, so it ends (hyperref's `\HyPsd@GlyphProcess`).
#[test]
fn a_recursion_over_its_own_rest_ends() {
    let analysis = analyze(
        "\\catcode`\\!=12 \\catcode`\\>=12 \\count1=\\pdfuniformdeviate 100 \
         \\def\\s{}\\def\\l{\\edef\\s{\\s!}\\advance\\count1 -1 \\ifnum\\count1>0 \\expandafter\\l\\fi}\\l \
         \\def\\p#1>#2\\end{\\ifx\\relax#2\\relax\\else\\p#2\\end\\fi}\\expandafter\\p\\s>\\end \\def\\done{}",
    );
    assert!(crate::support::defined(&analysis, "done"), "the recursion ends");
}

/// Mutation over delimiter and text: wherever TeX ends the argument for every count, satex does too,
/// and text that may hold the delimiter may still end it.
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

/// Places where the model (semantics/mapping.md, D1-D11) was less sound than the code: each keeps the model's outcome.
mod model_deviations {
    use super::PRELUDE;
    use crate::support::diagnosed;
    use satex::analysis::facts::Severity;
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

    /// D6, D9: past the choices, a conditional's arms run as `may_run`, so what they assign is unknown.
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

    /// D6: a register only read keeps its value, and one set in a closed group gets it back.
    /// Havocking `\m@ne` made `\escapechar\m@ne` unknown, and every later `\string` with it.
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

    /// D6 (c): macros past `limits.may_run_depth` are reported, and followed while the limit allows.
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

    /// D11: a name a join left as one of several macros, run unsplit, does what any of them may do.
    #[test]
    fn a_joined_name_run_unsplit_does_what_its_macros_may() {
        let analysis = run(
            r"\def\a{\count1=5 }\def\b{\relax}\count1=0
              \ifnum\pdfuniformdeviate2=0 \let\n\a\else\let\n\b\fi\n\edef\R{\the\count1}",
            |l| l.meaning_splits = 0,
        );
        assert!(bodies(&analysis).iter().any(|b| b != "0"), "{:?}", bodies(&analysis));
    }

    /// D8: where no path may part, required text that may begin inside an unknown character begins there.
    #[test]
    fn an_unforked_literal_begins_inside_unknown_text() {
        let analysis = run(
            r"\dimen1=\pdfuniformdeviate 5pt \advance\dimen1 -2pt \def\a-#1{\def\R{#1}}\expandafter\a\the\dimen1\relax",
            |l| l.choices = 0,
        );
        assert!(bodies(&analysis).iter().all(|b| !b.is_empty()), "{:?}", bodies(&analysis));
        assert!(!diagnosed(&analysis, "unforked-argument-end").is_empty());
    }

    #[test]
    fn an_error_past_a_refused_argument_end_is_a_possible_one() {
        let ends = r"\expandafter\a\expandafter;\number\count1\relax";
        let rows = [
            ("a paragraph in the argument", format!(r"\def\a#1;7{{}}{ends}\par")),
            ("a paragraph in the next one", format!(r"\def\a#1;7#2;{{}}{ends};\par")),
            ("the end of the file", format!(r"\long\def\a#1;7{{}}{ends}")),
            ("an outer macro", format!(r"\outer\def\o{{}}\def\a#1;7{{}}{ends}\o")),
            ("a call in its body", format!(r"\def\a#1;7{{\b}}\def\b#1z{{}}{ends} z;7\par")),
            ("a brace after its body", format!(r"\def\a#1;7{{\b}}\def\b#1z{{}}{{{ends} z;7}}")),
            ("a \\fi in its body", format!(r"\def\a#1;7{{\fi}}\iftrue{ends}\iffalse;7\par\fi")),
        ];
        let sure = |source: &str| {
            let analysis = run(&format!(r"\count1=\pdfuniformdeviate 100\relax {source}"), |l| l.choices = 0);
            let rows = analysis.facts.diagnostics.iter().filter(|d| d.severity == Severity::Warning);
            rows.map(|d| d.code.to_string())
                .filter(|c| {
                    ["runaway-argument", "extra-right-brace", "extra-fi", "forbidden-outer"].contains(&c.as_str())
                })
                .collect::<Vec<_>>()
        };
        crate::support::table(
            &rows,
            |r| r.0,
            |(_, source)| Some(sure(source)).filter(|s| !s.is_empty()).map(|s| format!("{s:?} is sure")),
        );
        let later = format!(r"\def\a#1;7{{}}{ends};7 \def\b#1!{{}}\b\par");
        assert_eq!(sure(&later), ["runaway-argument"], "an error of the file's own text");
    }

    /// D2: a loop summary joins a name defined on one pass with "undefined" on the path that never did.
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

    /// P1, P5 (semantics/PROOF-STATUS.md): a local write in a group a loop left open, or after a
    /// summarized loop, is put back at the group's end. Only TeX's value or unknown digits result.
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

    /// P6: after a cut region a category is the old or the new one, not the old one alone.
    #[test]
    fn a_cut_keeps_the_categories_the_region_set() {
        let analysis = run(
            r"\count1=60 \def\r{\ifnum\count1>0 \advance\count1 -1 \catcode`\A=12 \r\relax\fi}\r\edef\R{\the\catcode`\A}",
            |l| l.expansion_stack = 20,
        );
        let got = bodies(&analysis);
        assert!(!got.is_empty() && got.iter().all(|b| b != "11"), "{got:?}");
    }

    /// P6: groups a cut region opened may be any number afterwards, since the skipped rest may open more.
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

    /// D1: a join with a name of any meaning is any meaning, on either side.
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

    /// R2-1: a library scan past a refused fork, where the argument may end sooner, is no refuted run:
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

    /// R2-2: a path meeting a state it was in before hangs in TeX: it ends, its warning stays, and so does the other arm.
    #[test]
    fn a_cycle_on_one_arm_is_reported() {
        let analysis = run(r"\def\r{\r}\ifodd\pdfuniformdeviate 2 \else\r\fi\def\R{done}", |_| {});
        assert!(!diagnosed(&analysis, "endless-loop").is_empty());
        assert!(bodies(&analysis).contains(&"done".to_string()), "{:?}", bodies(&analysis));
    }

    /// R2-3: an unknown digit written to a file is read back under the categories in force, not always category 12.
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

    /// R2-4: `\ifx` against a one-of token with an empty member compares first tokens, never macros.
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

    /// `\futurelet` onto a one-of token past `limits.choices` means one of the texts' first tokens,
    /// so `\ifcat\noexpand` sees a letter. Bug: `\let` copied macros, so the test saw a control
    /// sequence and pgfmath read `\pgfmathresult+40` as a count (missing number).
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

    /// R2-5: a box may be wider than `\maxdimen` (tex.web § 656), and a count takes its width as is (§ 461), so the sum is no top.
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

    /// R2-6: a delimiter may run from a one-of member's end into unknown text after it: `za`, then digits, delimiter `a1`.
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

/// A card documents the name in a sentence, and its usage names every argument, never a bare
/// number. A kernel internal without prose says so, not a change note (`\@writefile`: "in the THEN case").
#[test]
fn scope_cards_say_what_a_name_does_and_name_its_arguments() {
    let analysis = crate::support::analyze_latex("\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n");
    let rows = query::scope(&analysis, None, true);
    let row = |name: &str| rows.iter().find(|r| r["name"] == name).unwrap_or_else(|| panic!("{name} in scope")).clone();
    for name in ["\\@writefile", "\\DeclareOption", "\\newcommand", "\\section", "\\relax", "\\tl_set:Nn"] {
        let r = row(name);
        let usage = r["usage"].as_str().expect("a usage");
        assert!(usage.starts_with(name), "{name}: {usage}");
        // every argument named: no `{1}`, `[2]`; a default is no name (`[⟨arg1⟩ = 0]`)
        let bare = |p: &str| p.starts_with(|c: char| c.is_ascii_digit());
        assert!(!usage[name.len()..].split(['{', '[']).any(bare), "{name}: {usage}");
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

/// A signature names optional arguments by role, a default only as a hint. A project's package is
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

/// Typed digits then a one-of fraction (`\strip@pt`): the number reads on into each text, so the
/// unit is `pt` and the relation is read, never a missing number (graphics' `\Gscale@box`).
#[test]
fn typed_digits_before_a_one_of_fraction_read_on_into_it() {
    let analysis = analyze(
        r"\edef\x{\the\numexpr\pdfuniformdeviate 100\relax\ifnum\pdfuniformdeviate 2>0 .5\fi}
\ifdim\x pt<\dimen0 \def\a{}\fi\def\after{}",
    );
    let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(!codes.contains(&"missing-number"), "{codes:?}");
    assert!(crate::support::defined(&analysis, "after"));
}

/// Digits then typed digits that may be negative (`1\x`, `\x` from -10^9 to 10^9): TeX stops at
/// the `-`, so `1\x` may be below 0. Bug: `scan_digits` marked the number unsigned, so `<0` never held.
#[test]
fn digits_then_typed_digits_of_either_sign_may_be_negative() {
    let analysis = analyze(
        r"\edef\x{\the\numexpr\pdfuniformdeviate 2000000001-1000000000\relax}
\ifnum\numexpr1\x\relax<0 \def\negative{}\fi\def\after{}",
    );
    assert!(crate::support::defined(&analysis, "after"));
    assert!(crate::support::maybe_defined(&analysis, "negative"), "1\\x may be below 0");
}

/// A `\def` or `\let` to a name of unknown text is assumed to make a fresh name
/// (`unknown-name-defines-fresh`). In some runs that name is `xi` and replaces `\errmessage`,
/// so `boom` is at most a possible error (pdftex with `\pdfsetrandomseed 18523` shows it).
/// Bug: `exact()` ignored the `approximated` mark, so the error was reported as certain.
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

/// `\csname foo\romannumeral<0..11>\endcsname` may spell `\fooxi`, so its error is possible, never
/// certain. A macro the text cannot spell (`\barxi`) keeps its body and its certain error.
/// Bug: a bound name the text may spell kept its one meaning, so its error was reported as certain.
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

/// Unknown text that may spell more names than `limits.text_names` touches none of them and says so
/// (`unknown-name-defines-fresh`). Past the bound the assumption is reported, never silent.
#[test]
fn an_unknown_name_past_the_bound_is_assumed_fresh_and_says_so() {
    let source = "\\def\\xi{\\errmessage{boom}}\n\\expandafter\\let\\csname\\romannumeral\\pdfuniformdeviate 12\\endcsname\\relax\n";
    let rows = analyze(source).facts.diagnostics;
    assert!(rows.iter().any(|d| d.code == Code::UnknownNameDefinesFresh), "{rows:?}");
}

/// A `\write` to a stream from 0..3 never reaches the shell, and a `\write18` on one arm runs in
/// only some runs: neither is a certain escape. An unpinned stream records a `ShellEscape`, reported
/// as an error whatever `certain` says.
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

/// `\the` prints a dimension that reads back the same (tex.web § 103). Whole points in 0..N-1
/// printed and read back stay at most N-1 pt. An interval's printed fraction is unknown, so the
/// top value plus any fraction keeps the High arm live (pgfmath results, see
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

/// The printed fraction belongs to the digits it follows (tex.web § 103): read back, a dimension
/// in 3pt to 4.5pt stays in that interval on the path a test left its integer digits. After other
/// digits it is any fraction. Each row is a test no run takes (`0`) or some take (`?`), never all.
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

/// An unknown number typeset in a box is one to five digits of cmr10, 5pt each: a box 5pt to
/// 25pt wide. Bug: the digits were one character that may be `-`, forming a cmr10 ligature, so the
/// box had any width, even negative, and tikz shifts raised false errors.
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

/// tex.web checks each code, register and stream number and goes on with 0, whichever command read it.
/// Pins "Bad register code", a `\catcode` above 15, an `\uccode` of no character, and `\or`.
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
