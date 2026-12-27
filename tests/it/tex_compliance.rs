//! TeX, e-TeX and pdfTeX compliance, pinned against `pdftex -ini -etex`.
//! Each probe reads back the text of `\R` (set with `\edef`), as `\meaning\R`
//! prints it. A known divergence stays red in tests/known-red.txt with its reason.

use satex::analysis::facts::Code;
use satex::analysis::machine::{Analysis, Machine};

const PRELUDE: &str =
    "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\catcode`\\^=7 \\catcode`\\ =10 \\catcode`\\%=14\n";

fn analyze(source: &str) -> Analysis {
    Machine::analyze(&format!("{PRELUDE}{source}"), None, &crate::support::bare())
}

/// Every replacement text of `\name`, in order, with whether it is certain.
fn bodies(analysis: &Analysis, name: &str) -> Vec<(String, bool)> {
    analysis
        .facts
        .defs
        .iter()
        .filter(|d| analysis.interner.name(d.name) == name)
        .map(|d| {
            let text = d
                .mac
                .as_ref()
                .map(|m| satex::engine::tex::detokenize(&m.replacement_text, &analysis.interner))
                .unwrap_or_else(|| format!("<{}>", d.tag));
            (text, d.certain)
        })
        .collect()
}

/// The texts of `\R`, whitespace removed (`\detokenize` spacing varies).
fn r(source: &str) -> Vec<String> {
    bodies(&analyze(source), "R").into_iter().map(|(t, _)| t.split_whitespace().collect()).collect()
}

/// The last certain text of `\R`, whitespace removed.
fn last(source: &str) -> String {
    r(source).pop().unwrap_or_else(|| "<undefined>".into())
}

/// Development aid: `PROBE=file cargo test --test it tex_compliance::probe -- --nocapture`
/// prints the texts of `\R` per `%%% name` section. Without `PROBE` it does nothing.
#[test]
fn probe() {
    let Ok(path) = std::env::var("PROBE") else { return };
    let text = std::fs::read_to_string(path).unwrap();
    for section in text.split("%%% ").skip(1) {
        let (name, body) = section.split_once('\n').unwrap();
        let a = analyze(body);
        let b = bodies(&a, "R");
        let b: Vec<String> =
            b.iter().map(|(t, c)| format!("{}{}", if *c { "" } else { "?" }, t.replace(' ', "_"))).collect();
        println!("SATEX {name}: {} steps={} exh={}", b.join(" | "), a.steps, a.exhausted);
        // Each one-of token of the last `\R`, with its texts.
        if let Some(d) = a.facts.defs.iter().rev().find(|d| a.interner.name(d.name) == "R")
            && let Some(m) = &d.mac
        {
            for t in m.replacement_text.iter() {
                let Some(sym) = t.cs() else { continue };
                let Some(may) = a.env.slot(sym).and_then(|b| b.may.clone()) else { continue };
                let texts: Vec<String> = may
                    .iter()
                    .map(|m| {
                        m.as_macro().map_or_else(
                            || format!("{m:?}"),
                            |m| satex::engine::tex::detokenize(&m.replacement_text, &a.interner),
                        )
                    })
                    .collect();
                println!("  one of {texts:?}");
            }
        }
    }
}

/// Whether the last definition of `\R` is marked certain.
fn last_certain(source: &str) -> bool {
    bodies(&analyze(source), "R").last().is_some_and(|(_, c)| *c)
}

/// What is wrong with the text `\R` ends with against pdfTeX's, or `None`.
fn mismatch(source: &str, expected: &str) -> Option<String> {
    let got = last(source);
    let expected: String = expected.split_whitespace().collect();
    (got != expected).then(|| format!("\\R is {got:?}, expected {expected:?} for probe: {source}"))
}

/// Asserts that `\R` ends with the text pdfTeX gives it (whitespace ignored).
fn check(source: &str, expected: &str) {
    if let Some(why) = mismatch(source, expected) {
        panic!("{why}");
    }
}

/// Asserts that every outcome pdfTeX can reach is among the texts `\R` may have.
fn includes_all(source: &str, outcomes: &[&str]) {
    let got = r(source);
    for o in outcomes {
        assert!(got.iter().any(|g| g == o), "outcome {o:?} missing from {got:?} for probe: {source}");
    }
}

/// Probes and the text pdfTeX leaves in `\R`, whitespace ignored. All pass.
const AGREES: &[crate::support::PairRow] = &[
    (
        "numexpr_rounds_half_away_from_zero",
        &[(
            r"\edef\R{\number\numexpr 7/2\relax,\number\numexpr -7/2\relax,\number\numexpr 3*(4+5)/2\relax}",
            "4,-4,14",
        )],
    ),
    (
        "dimexpr_and_glueexpr_print_like_tex",
        &[(
            r"\edef\R{\the\dimexpr 1pt*3/4\relax,\the\glueexpr 1pt plus 2fil minus 1fill\relax}",
            "0.75pt,1.0pt plus 2.0fil minus 1.0fill",
        )],
    ),
    (
        "romannumeral_of_zero_and_negative_is_empty",
        &[(r"\edef\R{\romannumeral 1984 ,\romannumeral 0 ,\romannumeral -5 x}", "mcmlxxxiv,,x")],
    ),
    (
        "number_reads_signs_and_radixes",
        &[(r#"\edef\R{\number -+-00012 ,\number `\a,\number"FF ,\number'17 }"#, "12,97,255,15")],
    ),
    (
        "string_honours_escapechar_out_of_range",
        &[
            (r"\escapechar=-1 \edef\R{\string\foo}", "foo"),
            (r"\escapechar=300 \edef\R{\string\foo}", "foo"),
            (r"\escapechar=`\  \edef\R{\string\x}", "x"),
        ],
    ),
    (
        "csname_of_an_undefined_name_is_relax",
        &[
            (r"\edef\R{\expandafter\meaning\csname qqq\endcsname}", r"\relax"),
            (r"\edef\R{\expandafter\ifx\csname qq\endcsname\relax T\else F\fi\ifdefined\qq T\else F\fi}", "TT"),
        ],
    ),
    ("ifcase_nests_or_and_else", &[(r"\edef\R{\ifcase 2 a\or b\or c\ifcase 1 x\or y\else z\fi\or d\else e\fi}", "cy")]),
    (
        "ifx_compares_chardefs_parameters_and_long",
        &[
            (r"\chardef\c=65 \chardef\d=65 \edef\R{\ifx\c\d T\else F\fi}", "T"),
            (r"\def\a#1{x}\def\b#1{x}\def\c#1.{x}\edef\R{\ifx\a\b T\else F\fi\ifx\a\c T\else F\fi}", "TF"),
            (r"\long\def\a{x}\def\b{x}\edef\R{\ifx\a\b T\else F\fi}", "F"),
            (r"\edef\R{\ifx\undefa\relax T\else F\fi\ifx\undefa\undefb T\else F\fi}", "FT"),
        ],
    ),
    (
        "let_takes_one_optional_space_after_equals",
        &[
            (r"\let\x= a\edef\R{\meaning\x}", "the letter a"),
            (r"\def\s{ }\expandafter\let\expandafter\x\expandafter=\s\s b\edef\R{\meaning\x}", "macro:-> "),
        ],
    ),
    (
        "lowercase_and_uppercase_map_characters_only",
        &[
            (r"\lccode`\A=`\b \lowercase{\def\R{A\A}}", r"b\A"),
            (r"\uccode`a=`Z \uppercase{\def\R{ab}}", "ZB"),
            (r"\lccode`\ =`x \lowercase{\def\R{a b}}", "axb"),
        ],
    ),
    (
        "large_register_numbers_are_valid",
        &[(r"\count300=5 \count32767=7 \edef\R{\the\count300,\the\count32767}", "5,7")],
    ),
    (
        "pdftex_string_functions",
        &[
            (r"\edef\R{\pdfstrcmp{a}{b},\pdfstrcmp{b}{a},\pdfstrcmp{ab}{ab}}", "-1,1,0"),
            (r"\edef\R{\pdfmdfivesum{abc}}", "900150983CD24FB0D6963F7D28E17F72"),
            (r"\edef\R{\pdfescapestring{a(b)\string\\c}}", r"a\(b\)\\\\c"),
            // microtype's `\MT@ifint`: a number keeps its slot known.
            (
                r"\edef\R{\pdfmatch{^-*[0-9]+ *$}{013},\pdflastmatch0,\pdflastmatch1,\pdfmatch{(a)|(b)}{xb},\pdflastmatch1,\pdflastmatch2,\pdfmatch{(}{x},\pdflastmatch2,\pdfmatch icase{A}{xa},\pdflastmatch0,\pdfmatch{z}{xa},\pdflastmatch0}",
                "1,0->013,-1->,1,-1->,1->b,-1,1->b,1,1->a,0,-1->",
            ),
        ],
    ),
    (
        "expanded_protected_and_unexpanded",
        &[
            (r"\def\a{A}\edef\R{\expanded{\a\noexpand\a}}", "AA"),
            (r"\protected\def\p{P}\edef\R{\p}", r"\p"),
            (r"\def\a{X}\edef\R{\unexpanded{\a}\a}", r"\aX"),
            (r"\toks0{#}\edef\R{\the\toks0\unexpanded{#}}", "####"),
        ],
    ),
    (
        "dimension_units_convert_like_tex",
        &[
            (
                r"\dimen0=1dd\dimen1=1cc\dimen2=1sp\dimen3=1pc\dimen4=1mm\edef\R{\the\dimen0,\the\dimen1,\the\dimen2,\the\dimen3,\the\dimen4}",
                "1.07pt,12.8401pt,0.00002pt,12.0pt,2.84526pt",
            ),
            (r"\dimen0=16384pt \edef\R{\the\dimen0}", "16383.99998pt"),
            (r"\count0=-7 \divide\count0 2 \edef\R{\the\count0}", "-3"),
        ],
    ),
    // No arm matches 9, and a negative selector runs `\else`, the inner `\fi` first.
    // An `\ifcase` inside the number of another one.
    (
        "ifcase_with_one_open_conditional_in_its_number",
        &[
            (r"\edef\R{\ifcase \ifnum 1>2 1 \else 9 \fi A\or B\else C\fi}", "C"),
            (r"\edef\R{\ifcase \ifnum 1<2 0 \fi A\or B\or C\fi}", "A"),
            (r"\edef\R{\ifcase \ifnum 1<2 -1 \fi A\or B\else C\fi}", "C"),
            (r"\edef\R{\ifcase \ifcase \ifnum 1<2 1 \fi 7\or 2\or 8\fi A\or B\or C\fi}", "C"),
        ],
    ),
    (
        "initex_code_tables",
        &[(r"\edef\R{\the\lccode`A,\the\uccode`a,\the\sfcode`A,\the\mathcode`a,\the\catcode`a}", "97,65,999,29025,11")],
    ),
    (
        "afterassignment_and_aftergroup_order",
        &[
            (r"\def\a{\xdef\R{\R A}}\def\b{\xdef\R{\R B}}\def\R{}{\aftergroup\a\aftergroup\b}", "AB"),
            (r"\def\a{\xdef\R{\R A}}\def\R{}\afterassignment\a\afterassignment\a\count1=5", "A"),
            (r"\def\R{}\def\a{\xdef\R{\R A[\meaning\q]}}\afterassignment\a\def\q{Q}", "A[macro:->Q]"),
        ],
    ),
    (
        "currentiftype_and_branch",
        &[
            (r"\ifnum1=1 \xdef\R{\the\currentiftype,\the\currentifbranch}\fi", "3,1"),
            (r"\unless\ifnum1=2 \xdef\R{\the\currentiftype,\the\currentifbranch}\fi", "-3,1"),
            (r"\ifcase1 \or\xdef\R{\the\currentiftype,\the\currentifbranch}\fi", "17,1"),
        ],
    ),
    ("lastnodetype_of_empty_list", &[(r"\edef\R{\the\lastnodetype}", "-1")]),
    (
        "if_and_ifcat_expand_active_characters",
        &[
            (r"\catcode`\~=13 \def~{a}\edef\R{\ifcat~a T\else F\fi}", "T"),
            (r"\catcode`\~=13 \def~{a}\edef\R{\if~a T\else F\fi}", "T"),
            (r"\catcode`\~=13 \let~\relax \edef\R{\ifcat~\relax T\else F\fi}", "T"),
        ],
    ),
    ("scantokens_everyeof_noexpand_idiom", &[(r"\everyeof{\noexpand}\edef\R{\scantokens{ab}}", "ab")]),
    (
        "control_space_is_a_primitive",
        &[(r"\edef\R{\meaning\ }", r"\ "), (r"\def\a{\edef\R{\meaning\x}}\futurelet\x\a\ b", r"\ ")],
    ),
    (
        "meaning_of_par_like_primitives",
        &[(r"\edef\R{\meaning\par,\meaning\noindent,\meaning\ignorespaces}", r"\par,\noindent,\ignorespaces")],
    ),
    (
        "meaning_of_marks",
        &[(r"\edef\R{\meaning\topmark,\meaning\firstmark,\meaning\botmark}", r"\topmark:,\firstmark:,\botmark:")],
    ),
    ("numexpr_overflow_is_zero", &[(r"\edef\R{\number\numexpr 2147483647+1\relax}", "0")]),
    (
        "missing_number_is_zero",
        &[(r"\edef\R{[\number\numexpr -(3)\relax]}", r"[0(3)\relax]"), (r#"\edef\R{\number"af }"#, "0af")],
    ),
    ("initex_delcode_of_period", &[(r"\edef\R{\the\delcode`.,\the\delcode`a}", "0,-1")]),
    // tex.web §§ 336-339: a pseudo file ending mid-scan ends the scan: `}` for a
    // definition or text, `\fi` for skipped text, an abandoned macro call.
    (
        "file_end_inside_a_scan",
        &[
            (r"\edef\R{\scantokens{ab}}", "ab"),
            (r"\scantokens{\def\R{ab}X", "ab"),
            (r"\def\a#1{\def\R{#1}}\def\R{none}\scantokens{\a}{x}", "none"),
            (r"\long\def\a#1.{\def\R{#1}}\def\R{none}\scantokens{\a x}.", "none"),
            (r"\def\R{0}\scantokens{\iffalse}\def\R{1}\fi", "1"),
        ],
    ),
    // etex.ch `pseudo_input`: the pseudo file is tokenized as read, so a catcode
    // change governs the rest of it, even on the same line.
    (
        "scantokens_tokenizes_lazily",
        &[
            (r"\begingroup\catcode`\#=12 \scantokens{\endgroup\def\x#1{[#1]}}\edef\R{\x{a}}", "[a]"),
            (r"\catcode`\~=12 \scantokens{\catcode`\~=13 \def~{q}\edef\R{~}}", "q"),
        ],
    ),
    // tex.web §§ 424, 1034: a paragraph's list has its own tail and space factor,
    // which `\@bsphack` and `\@esphack` read on every `\label`.
    // The `\relax` stops the glue scan from expanding the conditional (tex.web § 461).
    // tex.web § 418: outside horizontal mode it is an error read as zero.
    (
        "a_paragraph_keeps_its_tail_and_space_factor",
        &[
            (r"\noindent a\kern3pt\relax\ifdim\lastskip=0pt \def\R{Z}\else\def\R{N}\fi\par", "Z"),
            (r"\noindent a\hskip3pt\relax\ifdim\lastskip>0pt \def\R{P}\else\def\R{Z}\fi\par", "P"),
            (r"\noindent a\hskip3pt\unskip\ifdim\lastskip=0pt \def\R{Z}\else\def\R{N}\fi\par", "Z"),
            (r"\noindent a\kern3pt\relax\edef\R{\the\lastkern}\par", "3.0pt"),
            (r"\noindent A\edef\R{\the\spacefactor}\par", "999"),
            (r"\noindent\edef\R{\the\spacefactor}\par", "1000"),
            (r"\edef\R{\the\spacefactor}", "0"),
        ],
    ),
    // tex.web § 352: `^^` reads the buffer, whose last character is the appended `\endlinechar`,
    // and what it gives may begin the notation again. A `^^` taken to span lines eats a newline.
    (
        "carets_stay_on_their_line_and_reduce_again",
        &[
            ("\\edef\\R{a^^\nb}", "aMb"),
            ("\\edef\\R{a^^  \nb}", "aMb"),
            (r"\edef\R{\number`^^5e^^5e }", "305e"),
            (r"\catcode`\~=7 \edef\R{\number`^^>~A }", "1"),
        ],
    ),
    // tex.web § 348: an end of line inside a line drops the rest of it.
    (
        "an_end_of_line_character_drops_the_rest_of_the_line",
        &[
            ("\\def\\R{a^^Mjunk\nc}", "ac"),
            ("\\def\\R{\\a^^Mjunk\nc}", r"\ac"),
            ("\\catcode`\\x=5 \\def\\R{a%\nxjunk\nb}", r"a\parb"),
        ],
    ),
    // tex.web § 31: a line's newline and trailing spaces are no text, whatever their category.
    (
        "a_line_end_never_joins_a_name",
        &[("\\catcode`\\^^J=11 \\def\\y{\\a\nb}\\edef\\R{\\meaning\\y}", r"macro:->\ab")],
    ),
    // tex.web §§ 366, 370: every expanding read takes an undefined name, as an error and nothing.
    (
        "an_undefined_name_expands_to_nothing_in_every_scan",
        &[
            (r"\edef\R{\ifcat\foo\relax T\else F\fi}", "F"),
            (r"\edef\R{\number\numexpr1+2\foo\relax y}", "3y"),
            (r"\edef\R{\number\foo 12 }", "12"),
            (r"\edef\R{\the\foo x}", "0"),
            (r"\edef\R{\detokenize\foo{x}}", "x"),
        ],
    ),
    // tex.web § 428.
    (
        "the_of_no_quantity_is_zero",
        &[(r"\edef\R{\the\relax x}", "0x"), (r"\edef\R{\the ax}", "0x"), (r"\edef\R{\the\par x}", "0x")],
    ),
    // tex.web §§ 500, 510: an `\or` or `\else` past the limit is an error and ignored.
    (
        "an_extra_or_or_else_is_ignored",
        &[
            (r"\edef\R{\iftrue a\or b\fi}", "ab"),
            (r"\edef\R{\iffalse a\or b\else c\fi}", "c"),
            (r"\edef\R{\iffalse a\else b\else c\fi}", "bc"),
        ],
    ),
    // etex.ch: `\unless` before anything but a conditional puts the token back.
    (
        "unless_before_no_conditional_does_nothing",
        &[
            (r"\edef\R{\unless\relax x}", r"\relaxx"),
            (r"\def\x{\iftrue}\edef\R{\unless\x a\else b\fi}", "a"),
            (r"\edef\R{\unless\ifcase0 a\else b\fi}", "a"),
        ],
    ),
    // tex.web § 1257: `\r` is a font while the size after the file name is looked for.
    (
        "a_font_name_is_a_font_while_it_is_defined",
        &[(r"\def\r{at 5pt}\font\r=cmr10 \r\edef\R{\fontname\r,\fontname\font}", "cmr10,cmr10")],
    ),
    // tex.web § 509: the conditional is open while its number is read.
    ("ifcase_counts_itself_in_its_number", &[(r"\edef\R{\ifcase\currentiflevel 0\or1\or2\fi}", "1")]),
    // tex.web § 392: a token is compared with the delimiter before it is asked whether it is `\par`.
    (
        "par_delimits_an_argument_of_a_short_macro",
        &[(r"\def\a#1\par{[#1]}\edef\R{\a x\par z}", "[x]z"), (r"\def\a#1.\par{[#1]}\edef\R{\a x.\par z}", "[x]z")],
    ),
    // tex.web §§ 395-398: what each abandoned call leaves in the input.
    (
        "an_abandoned_call_leaves_what_tex_leaves",
        &[
            (r"\def\a#1.{[#1]}\def\R{n}{\edef\x{\a x}\xdef\R{\meaning\x}}", r"macro:->\par"),
            (r"\def\a#{x}\edef\R{\a z{y}}", "{y}"),
            (r"\outer\def\o{O}\def\a#1{[#1]}\edef\R{\a{x\o y}z}", ""),
            (r"\def\a#1.{[#1]}\edef\R{x\scantokens{\a y\noexpand}z}", "xz"),
        ],
    ),
    // tex.web §§ 336, 473: a parameter text is part of the definition, and an active character may be `\outer` too.
    (
        "outer_is_forbidden_in_parameter_texts_and_as_a_character",
        &[
            (r"\outer\def\o{O}\def\R\o{b}", ""),
            (r"\def\R{n}\scantokens{\def\R}{x}", ""),
            (r"\catcode`~=13 \outer\def~{O}\def\a#1{[#1]}\edef\R{\a{~}z}", ""),
        ],
    ),
    // tex.web §§ 294, 476, 479.
    (
        "parameter_characters_keep_their_own_shape",
        &[
            (r"\catcode`!=6 \def\a!1{!1##!#}\edef\R{\meaning\a}", "macro:!1->!1####"),
            (r"\catcode`1=11 \def\a#1{x}\catcode`1=12 \edef\R{\meaning\a}", "macro:#11->x"),
        ],
    ),
];

#[test]
fn r_agrees_with_pdftex() {
    crate::support::pair_rows(AGREES, mismatch);
}

/// An `\ifcase` whose number holds conditionals still open when the case is
/// chosen. tex.web § 500 pops each at its `\fi` and keeps skipping, passing over
/// their `\or`/`\else`. expl3's `\__fp_sanitize:Nw` relies on this: getting it
/// wrong loses the `\__fp_sep:` that ends every floating point value.
const CHAIN: &str =
    r"\def\chain#1#2#3{\ifcase \ifnum #1 1 \else\ifnum #2 2 \else\ifnum #3 3 \fi\fi\fi 0 A\or B\or C\or D\else E\fi}";

#[test]
fn ifcase_skips_past_the_fi_of_a_conditional_its_number_left_open() {
    check(&format!(r"{CHAIN}\edef\R{{\chain{{1>2}}{{3>4}}{{5<6}}}}"), "D");
    check(&format!(r"{CHAIN}\edef\R{{\chain{{1<2}}{{3>4}}{{5<6}}}}"), "B");
    check(&format!(r"{CHAIN}\edef\R{{\chain{{1>2}}{{3<4}}{{5<6}}}}"), "C");
    // All tests false: the innermost has no `\else`, so its `\fi` closes it.
    check(&format!(r"{CHAIN}\edef\R{{\chain{{1>2}}{{3>4}}{{5>6}}}}"), "A");
}

#[test]
fn ifcase_passes_over_the_else_of_a_conditional_its_number_left_open() {
    let pick = r"\def\pick#1{\ifcase \ifnum #1 2 \else 1 \fi 0 A\or B\or C\else D\fi}";
    check(&format!(r"{pick}\edef\R{{\pick{{1<2}}}}"), "C");
    check(&format!(r"{pick}\edef\R{{\pick{{1>2}}}}"), "B");
}

/// Two macros that record what ran, in what order, for the `\aftergroup` probes.
const AB: &str = r"\def\R{}\def\a{\xdef\R{\R A}}\def\b{\xdef\R{\R B}}";

/// tex.web § 265: a `\let` copy of `\aftergroup` is the command it copied, not
/// the name it is reached through. expl3 reaches it only through copies
/// (`\tex_aftergroup:D`, `\group_insert_after:N`), so a copy that waited for an
/// assignment would hold its token back for good.
#[test]
fn a_let_copy_of_aftergroup_still_ends_the_group() {
    check(&format!(r"{AB}\let\ag\aftergroup{{\ag\a\ag\b}}"), "AB");
    check(&format!(r"{AB}\let\ag\aftergroup\begingroup\ag\a\ag\b\endgroup"), "AB");
    check(&format!(r"{AB}\def\c{{\xdef\R{{\R C}}}}\let\ag\aftergroup{{\ag\a\ag\b\ag\c}}"), "ABC");
    // An implicit `{` closes like an explicit one (tex.web § 1063).
    check(&format!(r"{AB}\let\ag\aftergroup\let\bg={{ \let\eg=}} \bg\ag\a\eg"), "A");
}

/// tex.web § 1221: only an `=` of category 12 is `\let`'s optional equals.
/// An active `=` is the copied token (listings saves an active character this
/// way), and nothing after it is read.
#[test]
fn let_copies_an_active_equals_sign() {
    check(r"\catcode61=13 \def={A}\let\x=\relax\catcode61 12 \edef\R{\x}", "A");
    check(r"\catcode61=13 \def={A}\def\s#1#2{\let#1#2}\s\x=\catcode61 12 \edef\R{\x B}", "AB");
}

/// tex.web § 269: the tokens go back at the end of the group, in front of what
/// followed it, so a macro among them reads its arguments from there.
#[test]
fn a_token_from_aftergroup_reads_its_arguments_after_the_group() {
    let ag = r"\def\R{}\let\ag\aftergroup";
    // An undelimited argument, taken from after the group.
    check(&format!(r"{ag}\def\u#1{{\xdef\R{{\R[\string#1]}}}}{{\ag\u}}\relax"), r"[\relax]");
    // A braced one, which loses its braces.
    check(&format!(r"{ag}\def\u#1{{\xdef\R{{\R[#1]}}}}{{\ag\u}}{{ab}}"), "[ab]");
    // Two of them: the `\use_i:nn` shape every expl3 conditional returns with.
    check(&format!(r"{ag}\def\u#1#2{{\xdef\R{{\R(#1)}}}}{{\ag\u}}{{p}}{{q}}"), "(p)");
    // A delimited one, which scans past the group for its delimiter.
    check(&format!(r"{ag}\def\u#1\stop{{\xdef\R{{\R<\string#1>}}}}{{\ag\u}}\relax\stop"), r"<\relax>");
    // Same, with the group in a macro body and the arguments at the call site.
    check(&format!(r"{ag}\def\u#1#2{{\xdef\R{{\R(#1)}}}}\def\c{{{{\ag\u}}}}\c{{yes}}{{no}}"), "(yes)");
}

/// The innermost group ends first, so its tokens run first.
#[test]
fn aftergroup_in_nested_groups_runs_the_inner_group_first() {
    check(&format!(r"{AB}{{\aftergroup\a{{\aftergroup\b}}}}"), "BA");
    check(&format!(r"{AB}\let\ag\aftergroup{{\ag\a{{\ag\b}}}}"), "BA");
}

/// `\afterassignment` fires at the next assignment, `\aftergroup` at the end
/// of the group, whichever names they are reached through.
#[test]
fn aftergroup_and_afterassignment_are_told_apart() {
    check(&format!(r"{AB}\let\ag\aftergroup\let\aa\afterassignment{{\ag\a\aa\b\count255=1 }}"), "BA");
    check(&format!(r"{AB}\let\aa\afterassignment{{\aa\a}}\count255=3 "), "A");
}

#[test]
fn read_and_readline_from_a_file() {
    let dir = crate::support::tmp_root().join(format!("satex-compliance-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("data.txt");
    std::fs::write(&file, "abc\nsecond line\n").unwrap();
    let f = crate::support::tex_path(&file);
    check(&format!(r"\openin3={f} \read3 to\x \edef\R{{\meaning\x}}"), "macro:->abc");
    check(&format!(r"\openin3={f} \read3 to\x\read3 to\x \ifeof3 \def\R{{T}}\else\def\R{{F}}\fi"), "F");
    check(&format!(r"\openin3={f} \read3 to\x\read3 to\x\read3 to\x \ifeof3 \def\R{{T}}\else\def\R{{F}}\fi"), "T");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn undecidable_conditionals_keep_both_arms() {
    includes_all(r"\ifnum\pdfelapsedtime>0 \def\R{T}\else\def\R{F}\fi", &["T", "F"]);
    includes_all(r"\ifnum\numexpr\pdfuniformdeviate3*2\relax=4 \def\R{T}\else\def\R{F}\fi", &["T", "F"]);
    includes_all(
        r"\count1=0 \ifnum\pdfuniformdeviate2=0 \count1=5 \fi\ifnum\count1=5 \def\R{T}\else\def\R{F}\fi",
        &["T", "F"],
    );
    includes_all(r"\count1=\pdfuniformdeviate 10\relax \ifnum\count1>4 \def\R{T}\else\def\R{F}\fi", &["T", "F"]);
}

// Former divergences (see the critique report): each asserts pdfTeX's behavior,
// or, where two paths cannot be told apart, that no certain outcome is claimed.

/// tex.web § 445: the scan of the digits expands the `\ifnum` after them,
/// which reads the register before the assignment (pdfTeX, any seed).
#[test]
fn unknown_number_does_not_swallow_the_following_conditional() {
    check(r"\count1=\pdfuniformdeviate 10 \ifnum\count1>4 \def\R{T}\else\def\R{F}\fi", "F");
    check(r"\count1=7 \count1=\pdfuniformdeviate 10 \ifnum\count1>4 \def\R{T}\else\def\R{F}\fi", "T");
    includes_all(r"\count1=\pdfuniformdeviate 10 \relax\ifnum\count1>4 \def\R{T}\else\def\R{F}\fi", &["T", "F"]);
}

/// Probes whose last definition of `\R` must not be marked certain.
const UNCERTAIN: &[(&str, &str)] = &[
    ("mdfivesum_of_unknown_text_is_not_definite", r"\edef\R{\pdfmdfivesum{\pdfuniformdeviate 10}}"),
    // The paths stay apart while their catcodes differ; each defines `\R` at the
    // same site, so it is not certain.
    (
        "catcode_change_on_one_path_is_joined",
        r"\catcode`\~=13 \def~{T}\ifnum\pdfuniformdeviate2=0 \catcode`\Q=13 \let Q~\fi\edef\R{Q}",
    ),
    // `\escapechar` joins to unknown, and `\string` then gives unknown text.
    ("escapechar_change_on_one_path_is_joined", r"\ifnum\pdfuniformdeviate2=0 \escapechar=-1 \fi\edef\R{\string\x}"),
    ("uccode_change_on_one_path_is_joined", r"\ifnum\pdfuniformdeviate2=0 \uccode`a=`B \fi\uppercase{\def\R{a}}"),
    (
        "aftergroup_on_one_path_is_not_certain",
        r"\def\R{0}\def\a{\def\R{1}}{\ifnum\pdfuniformdeviate2=0 \aftergroup\a\fi}\edef\R{\R}",
    ),
    (
        "afterassignment_on_one_path_is_not_certain",
        r"\def\a{\def\R{A}}\def\R{0}\ifnum\pdfuniformdeviate2=0 \afterassignment\a\fi\count1=1",
    ),
    ("endinput_on_one_path_is_not_certain", "\\def\\R{0}\\ifnum\\pdfuniformdeviate2=0 \\endinput\\fi\n\\def\\R{1}\n"),
    // tex.web § 1105: `\unskip` on a list with an unknown tail must widen the
    // size. `\unhcopy` (§ 1110) moves the tail to the box's last node: glue on
    // one path (taken, 3pt), a kern on the other (kept, 4pt).
    (
        "unskip_on_an_unknown_tail_is_not_free",
        r"\setbox1=\hbox{\ifnum\pdfuniformdeviate2=0 \hskip2pt\else\kern1pt\fi}\setbox0=\hbox{\kern3pt\unhcopy1\unskip}\ifdim\wd0=3pt \def\R{K}\else\def\R{N}\fi",
    ),
];

#[test]
fn r_is_left_uncertain() {
    crate::support::table(
        UNCERTAIN,
        |r| r.0,
        |&(_, source)| last_certain(source).then(|| "\\R is certain".to_string()),
    );
}

/// tex.web § 1224: `\chardef` makes `\c` `\relax` before scanning, so the
/// `\ifnum` the digit scan expands is missing a number, taken as 0 (pdfTeX,
/// any seed). After `\relax` the value is unknown.
#[test]
fn chardef_from_unknown_number_is_unknown() {
    check(r"\chardef\c=\pdfuniformdeviate3 \ifnum\c=0 \def\R{T}\else\def\R{F}\fi", "T");
    includes_all(r"\chardef\c=\pdfuniformdeviate3 \relax\ifnum\c=0 \def\R{T}\else\def\R{F}\fi", &["T", "F"]);
}

#[test]
fn edef_with_unknown_value_is_not_certain() {
    assert!(!last_certain(r"\edef\R{\number\pdfuniformdeviate 10}"));
    assert!(!last_certain(r"\edef\R{\pdfnormaldeviate}"));
}

/// The name is unknown, so neither `\x` nor `\y` is known to be undefined.
#[test]
fn csname_from_joined_macro_keeps_both_names() {
    assert!(!last_certain(
        r"\ifnum\pdfuniformdeviate2=0 \def\n{x}\else\def\n{y}\fi\expandafter\def\csname\n\endcsname{Q}\edef\R{\ifdefined\x X\fi\ifdefined\y Y\fi}"
    ));
}

#[test]
fn gdef_on_one_path_in_a_group() {
    let src = r"\def\R{0}{\ifnum\pdfuniformdeviate2=0 \gdef\R{1}\fi}\edef\R{\R}";
    let got = last(src);
    assert!(!last_certain(src) || got == "0" || got == "1", "certain body {got:?} is neither outcome");
}

#[test]
fn read_from_terminal_is_unknown() {
    assert!(!last_certain(r"\read16 to\x \edef\R{\meaning\x}"));
    assert!(!last_certain(r"\read-1 to\x \edef\R{\meaning\x}"));
}

#[test]
fn self_nesting_number_scan_stops_instead_of_crashing() {
    // Widened, not exhausted: the run ends and reports the gap.
    let a = analyze(r"\def\a{\number\a}\a");
    assert!(!a.exhausted);
    assert!(a.facts.diagnostics.iter().any(|d| d.code == Code::NestingWidened));
}

#[test]
fn scantokens_in_everyeof_runs_out_of_input_levels() {
    // TeX's own fatal error, not a budget of satex
    let a = analyze(r"\everyeof{\scantokens{}}\scantokens{}");
    assert!(a.facts.diagnostics.iter().any(|d| d.code == Code::CapacityExceeded), "{:?}", a.facts.diagnostics);
    assert!(!a.exhausted);
}

#[test]
fn modes_follow_the_material() {
    let m = r"\catcode`\$=3 \def\m{\ifvmode V\fi\ifhmode H\fi\ifinner I\fi\ifmmode M\fi}";
    check(&format!(r"{m}\edef\R{{\m}}"), "V");
    check(&format!(r"{m}a\xdef\R{{\m}}"), "H");
    check(&format!(r"{m}a\par\xdef\R{{\m}}"), "V");
    check(&format!(r"{m}\hbox{{\xdef\R{{\m}}}}"), "HI");
    check(&format!(r"{m}\vbox{{\xdef\R{{\m}}}}"), "VI");
    check(&format!(r"{m}\vbox{{x\xdef\R{{\m}}}}"), "H");
    check(&format!(r"{m}\hbox{{x}}\xdef\R{{\m}}"), "V");
    check(&format!(r"{m}$\xdef\R{{\m}}$"), "IM");
    check(&format!(r"{m}x$$\xdef\R{{\m}}$$"), "M");
    check(&format!(r"{m}x$$ $$\xdef\R{{\m}}"), "H");
    check(&format!(r"{m}x\vskip 1pt\xdef\R{{\m}}"), "V");
    check(&format!(r"{m}\kern 1pt\penalty 100 \xdef\R{{\m}}"), "V");
    check(&format!(r"{m}\everypar{{\xdef\R{{\m}}}}x"), "H");
    check(&format!(r"{m}\noindent\xdef\R{{\m}}"), "H");
    check(r"\hbox{\xdef\R{\the\currentgrouptype}}", "3");
    check(r"\setbox0\hbox{\xdef\R{\the\currentgrouptype}}", "2");
}

#[test]
fn a_mode_left_open_by_one_path_is_undecided() {
    let m = r"\def\m{\ifvmode V\fi\ifhmode H\fi}";
    includes_all(&format!(r"{m}\ifnum\pdfuniformdeviate2=0 x\fi\ifvmode\xdef\R{{V}}\else\xdef\R{{H}}\fi"), &["V", "H"]);
    assert!(!last_certain(&format!(r"{m}\ifnum\pdfuniformdeviate2=0 x\fi\xdef\R{{\m}}")));
}

#[test]
fn box_registers_follow_setbox_box_copy_and_groups() {
    check(r"\edef\R{\ifvoid0 V\fi\ifhbox0 H\fi\ifvbox0 B\fi\the\wd0}", "V0.0pt");
    check(r"\setbox0\vbox{}\edef\R{\ifvoid0 V\fi\ifhbox0 H\fi\ifvbox0 B\fi}", "B");
    check(r"\setbox0\hbox{\xdef\R{\ifvoid0 V\fi}}", "V");
    check(r"{\setbox0\hbox{}}\edef\R{\ifvoid0 V\fi\ifhbox0 H\fi}", "V");
    check(r"{\global\setbox0\hbox{}}\edef\R{\ifvoid0 V\fi\ifhbox0 H\fi}", "H");
    check(r"\setbox0\hbox{}\setbox1\box0 \edef\R{\ifvoid0 V\fi\ifhbox1 H\fi}", "VH");
    check(r"\setbox0\hbox{}\hbox{\unhcopy0}\edef\R{\ifvoid0 V\fi\ifhbox0 H\fi}", "H");
    check(r"\setbox0\hbox{}\hbox{\unhbox0}\edef\R{\ifvoid0 V\fi}", "V");
    check(r"\setbox0\hbox{}{\box0}\edef\R{\ifvoid0 V\fi\ifhbox0 H\fi}", "V");
    check(r"\setbox0\hbox{}{\setbox0\hbox{}\box0}\edef\R{\ifvoid0 V\fi\ifhbox0 H\fi}", "H");
    check(r"\setbox0\hbox{}\wd0=5pt \edef\R{\the\wd0}", "5.0pt");
    check(r"\wd0=5pt \edef\R{\the\wd0}", "0.0pt");
    check(r"\setbox0\hbox{}\edef\R{\the\wd0,\the\ht0,\the\dp0}", "0.0pt,0.0pt,0.0pt");
    check(r"\setbox0\hbox to 7pt{x}\edef\R{\the\wd0}", "7.0pt");
    check(r"\setbox0\vbox to 7pt{}\edef\R{\the\ht0,\the\wd0}", "7.0pt,0.0pt");
    // tex.web § 1043: a space is interword glue, of `\nullfont`'s zero space.
    check(r"\setbox0\hbox{ }\edef\R{\the\wd0}", "0.0pt");
    // tex.web §§ 651, 1119: `hpack` skips the break texts; the empty
    // text without a break adds nothing (pdfTeX gives 0.0pt).
    check(r"\setbox0\hbox{\discretionary{}{}{}}\edef\R{\the\wd0}", "0.0pt");
    // Material satex does not measure leaves the size to typesetting.
    assert!(!last_certain(r"\catcode`\&=4 \setbox0\hbox{\valign{#\cr\vrule\cr}}\edef\R{\the\wd0}"));
}

/// A box register's size and facts are written once its box is packed, as `\setbox`
/// assigns them (tex.web § 1077): a group restores them, and undecided arms join each
/// fact. Pins two bugs: a fact written inside a group outlived it (written in place,
/// so not saved), and a join of the fact record lost its fields.
#[test]
fn box_facts_are_saved_with_the_register_and_join_per_fact() {
    check(r"\setbox0\hbox{\kern2pt}{\setbox0\hbox{\kern3pt}}\edef\R{\the\wd0}", "2.0pt");
    check(r"\setbox0\hbox{\kern2pt}{\setbox0\hbox{\kern3pt}}\setbox1\hbox{\unhcopy0\xdef\R{\the\lastkern}}", "2.0pt");
    // A box of unknown kind has no size written: the inner one's must not stay behind.
    assert!(!last_certain(r"\setbox0\box\pdfuniformdeviate 3 {\setbox0\hbox{\kern3pt}}\edef\R{\the\wd0}"));
    // The widths differ, the last kern does not: it stays known.
    let joined = r"\ifnum\pdfuniformdeviate2=0 \setbox0\hbox{\kern1pt}\else\setbox0\hbox{\kern2pt\kern1pt}\fi
        \setbox1\hbox{\unhcopy0\xdef\R{\the\lastkern}}";
    check(joined, "1.0pt");
}

/// tex.web §§ 1034, 1096: characters set no `\badness`; lines are packed at the
/// paragraph's end, so a box's badness survives its first letter (pdfTeX: 0).
#[test]
fn a_paragraphs_characters_leave_badness() {
    check(r"\setbox0\hbox{}\noindent x\edef\R{\the\badness}", "0");
}

/// tex.web § 358: behind `\noexpand` an expandable token is `relax` with
/// `no_expand_flag`, which `\ifx` equals to nothing else. The same holds when
/// the other operand has several meanings and `\ifx` splits on them.
#[test]
fn ifx_sees_a_noexpanded_macro_as_no_macro() {
    check(r"\def\a{x}\expandafter\ifx\noexpand\a\a\def\R{T}\else\def\R{F}\fi", "F");
    let joined = r"\def\a{x}\ifnum\pdfuniformdeviate2=0 \def\m{x}\else\def\m{y}\fi
        \expandafter\ifx\noexpand\a\m\def\R{T}\else\def\R{F}\fi";
    assert_eq!(r(joined), ["F"], "probe: {joined}");
}

/// An active character is a name (tex.web § 507 compares what it means). Bug class pinned: `\ifx` took it
/// for the character it is spelled with, so no test on it held, and expl3's regular expressions met `~` as a macro.
#[test]
fn an_active_character_is_compared_by_its_meaning() {
    let answer = r"\def\R{T}\else\def\R{F}\fi";
    let rows = [
        (r"\let~\undefined\ifx~\undefined", "T"),
        (r"\let~\undefined\ifx\undefined~", "T"),
        (r"\ifx~\undefined", "T"),
        (r"\let~\relax\ifx~\relax", "T"),
        (r"\let~\relax\ifx~\undefined", "F"),
        (r"\let~=x\ifx~x", "T"),
        (r"\let~=x\ifx~y", "F"),
        (r"\def~{a}\def\b{a}\ifx~\b", "T"),
        (r"\def~{a}\def\b{c}\ifx~\b", "F"),
        (r"\catcode`|=13 \def~{a}\let|~\ifx|~", "T"),
        (r"\def~{a}\expandafter\ifx\noexpand~~", "F"),
        (r"\lccode`\~=32 \lowercase{\let~}\undefined\lowercase{\ifx~}\undefined", "T"),
    ];
    for (test, want) in rows {
        check(&format!(r"\catcode`\~=13 {test}{answer}"), want);
    }
    // `\let` takes every meaning a join left it
    let joined = r"\catcode`\~=13 \ifnum\pdfuniformdeviate2=0 \def~{x}\else\def~{y}\fi\let\a~\def\b{y}\ifx\a\b";
    let said = r(&format!("{joined}{answer}"));
    assert!(["T", "F"].iter().all(|w| said.iter().any(|s| s == w)), "{said:?}");
}

/// tex.web §§ 325, 358: the `\noexpand` marker goes with the read, so a token
/// a scan gives back expands when read again (pdfTeX, XeTeX and LuaTeX agree).
#[test]
fn a_noexpanded_token_given_back_loses_the_marker() {
    let x = r"\def\R{}\def\x{\def\R{X}}";
    check(&format!(r"{x}\count1=1\noexpand\x "), "X");
    check(&format!(r"{x}\skip0=1pt plus 1pt\noexpand\x "), "X");
    check(&format!(r"{x}\expandafter\afterassignment\noexpand\x \count1=3 "), "X");
    check(&format!(r"{x}\def\z{{}}\expandafter\futurelet\expandafter\y\expandafter\z\noexpand\x "), "X");
}

/// tex.web § 420: `\wd` of a box whose list satex cannot follow is unknown,
/// never zero, or `\ifdim\wd0=0pt` would take an arm with confidence.
#[test]
fn a_box_satex_cannot_follow_has_no_width() {
    // `\pdfuniformdeviate` is unknown, so the kern's width is too.
    assert!(!last_certain(r"\setbox0=\hbox{\kern\pdfuniformdeviate 10sp}\ifdim\wd0=0pt \def\R{Z}\else\def\R{N}\fi"));
    // tex.web § 649: `hpack` of an empty list really is zero wide.
    check(r"\setbox0=\hbox{}\ifdim\wd0=0pt \def\R{Z}\else\def\R{N}\fi", "Z");
    // tex.web § 644: `\hbox to 0pt` is zero wide whatever the list holds.
    check(r"\setbox0=\hbox to 0pt{\kern\pdfuniformdeviate 10sp}\ifdim\wd0=0pt \def\R{Z}\else\def\R{N}\fi", "Z");
    // tex.web § 420: a void register reads as zero.
    check(r"\ifdim\wd7=0pt \def\R{Z}\else\def\R{N}\fi", "Z");
    // tex.web § 668: a vertical list of glue and kerns has no width.
    check(r"\setbox0=\vbox{\kern\pdfuniformdeviate 10sp}\ifdim\wd0=0pt \def\R{Z}\else\def\R{N}\fi", "Z");
    // tex.web § 644: a `to` size satex does not know is not zero either.
    assert!(!last_certain(
        r"\dimen0=\pdfuniformdeviate 10sp \setbox0=\hbox to \dimen0{}\ifdim\wd0=0pt \def\R{Z}\else\def\R{N}\fi"
    ));
}

/// tex.web §§ 649, 668: `hpack` and `vpack` start height and depth at zero and
/// take only maxima, so a packed box has neither below zero until `\ht` is assigned.
#[test]
fn a_packed_height_is_not_negative_unless_it_was_assigned() {
    check(r"\setbox0=\hbox{\kern\pdfuniformdeviate 10sp}\ifdim\ht0<0pt \def\R{N}\else\def\R{P}\fi", "P");
    assert!(!last_certain(
        r"\setbox0=\hbox{\kern\pdfuniformdeviate 10sp}\ifnum\pdfuniformdeviate2=0 \ht0=-3pt\fi
          \ifdim\ht0<0pt \def\R{N}\else\def\R{P}\fi"
    ));
}

/// A name defined on one path only is undefined on the other: `\ifx`
/// against an undefined name and `\ifdefined` see both (tex.web § 507).
#[test]
fn name_defined_on_one_path_may_be_undefined() {
    let set = r"\ifnum\pdfuniformdeviate2=0 \def\x{a}\fi";
    includes_all(&format!(r"{set}\ifx\x\undefined \def\R{{U}}\else\def\R{{D}}\fi"), &["U", "D"]);
    includes_all(&format!(r"{set}\ifdefined\x \def\R{{D}}\else\def\R{{U}}\fi"), &["U", "D"]);
    // Where it is defined, it is read with its meaning.
    includes_all(&format!(r"{set}\ifdefined\x \edef\R{{\x}}\else\def\R{{U}}\fi"), &["a", "U"]);
}

/// tex.web § 373: "Missing \endcsname inserted" is TeX's error. In a command
/// whose text satex does not know, it may be satex's own: then a gap, not an error.
#[test]
fn engine_error_after_unknown_text_is_a_gap() {
    let severity = |source: &str| {
        let a = analyze(source);
        let d = a.facts.diagnostics.iter().find(|d| d.code == Code::MissingEndcsname).expect("reported");
        (d.severity, a.facts.raised.iter().any(|r| r.text == "Missing \\endcsname inserted"))
    };
    use satex::analysis::facts::Severity;
    assert_eq!(severity(r"\expandafter\let\csname x\relax\endcsname\relax"), (Severity::Warning, true));
    assert_eq!(
        severity(r"\expandafter\let\csname x\pdfnormaldeviate\relax\endcsname\relax"),
        (Severity::Unsupported, false)
    );
}

/// tex.web § 1110: `\unhcopy` of an hbox of rules adds their natural width,
/// whatever `\wd` was set to since (`\strut` in a box, LaTeX's `\strutbox`).
#[test]
fn unhcopy_of_rules_adds_their_natural_width() {
    check(
        r"\setbox1\hbox{\vrule width 3pt height 2pt depth 1pt}\setbox0\hbox{\unhcopy1}\edef\R{\the\wd0/\the\ht0/\the\dp0}",
        "3.0pt/2.0pt/1.0pt",
    );
    check(r"\setbox1\hbox{\vrule width 3pt}\wd1=7pt \setbox0\hbox{\unhcopy1}\edef\R{\the\wd0}", "3.0pt");
    // The list's last node is the new tail: `\unskip` finds a rule there and
    // takes nothing; an empty list leaves the tail as it was.
    check(
        r"\setbox1\hbox{\vrule width 3pt height 2pt depth 1pt}\setbox0\hbox{\hskip2pt\unhcopy1\unskip}\edef\R{\the\wd0/\the\ht0/\the\dp0}",
        "5.0pt/2.0pt/1.0pt",
    );
    check(r"\setbox1\hbox{}\setbox0\hbox{\vrule width 1pt\kern2pt\unhcopy1\unkern}\edef\R{\the\wd0}", "1.0pt");
}

/// tex.web § 1375: `\immediate\write` and `\immediate\openout` leave the
/// list as it was; a deferred `\write` puts a whatsit at its end (§ 1352).
/// LaTeX's `\wlog` in a font's `.fd` file read inside a box is the case.
#[test]
fn immediate_write_leaves_the_tail() {
    check(r"\setbox0\hbox{\kern3pt\immediate\write-1{}\unkern}\edef\R{\the\wd0}", "0.0pt");
    check(r"\setbox0\hbox{\kern3pt\write-1{}\unkern}\edef\R{\the\wd0}", "3.0pt");
    // A literal is a whatsit (pdfTeX manual; `\pdfoutput=1` here): `\unskip`
    // finds no glue after it.
    check(r"\setbox0=\hbox{\kern3pt\pdfliteral{x}\unskip}\ifdim\wd0=3pt \def\R{K}\else\def\R{N}\fi", "K");
}

/// etex.ch: after a rule `\lastnodetype` is 3, never glue (11). LaTeX's
/// `\par` asks this, and a line of one rule stays one line.
#[test]
fn lastnodetype_after_a_rule_is_not_glue() {
    check(r"\setbox0\hbox{\vrule\edef\R{\ifnum\lastnodetype=11 G\else N\fi}}", "N");
    check(
        r"\setbox0\vbox{\hsize=100pt\parfillskip=0pt\noindent\vrule height 1pt\ifnum\lastnodetype=11 \hskip0pt\fi\par}\edef\R{\the\ht0}",
        "1.0pt",
    );
}

/// tex.web §§ 868, 1096: glue after a penalty is no breakpoint, and glue
/// alone makes a paragraph not null: `~~` in a narrow box is one line.
#[test]
fn glue_after_a_penalty_is_no_breakpoint() {
    check(
        r"\setbox0\vbox{\hsize=10pt\parfillskip=0pt\noindent\vrule height 1pt\penalty10000\hskip 5pt\penalty10000\hskip 5pt\vrule height 2pt\par}\edef\R{\the\wd0/\the\ht0}",
        "10.0pt/2.0pt",
    );
}

/// tex.web § 392: a delimiter holding several values (`x` in 0..3) may match
/// where its digits first could, or later. `\w ab0cd<x>\end` gives `[ab]` for 0
/// and `[ab0cd]` for 1..3; `\u+-+0-0<x>\relax\end` takes `-` for 0 and `\relax`
/// otherwise. Bug pinned: the earliest match was always taken, so `[ab]` and `T` were certain.
#[test]
fn a_delimiter_of_several_values_matches_where_it_first_may_or_later() {
    let a = analyze(
        r"\count1=\pdfuniformdeviate 4 \edef\x{\the\count1}\def\A{[ab]}\def\B{[ab0cd]}
\def\v#1{\def\w##1#1##2\end{\gdef\Rb{[##1]}}\w ab0cd#1\end}\expandafter\v\expandafter{\x}
\ifx\Rb\A\gdef\R{A}\else\ifx\Rb\B\gdef\R{B}\else\gdef\R{other}\fi\fi
\def\t#1{\def\u##1#1##2##3\end{\ifx\relax##2\gdef\S{F}\else\gdef\S{T}\fi}\u+-+0-0#1\relax\end}\expandafter\t\expandafter{\x}",
    );
    for (name, want) in [("R", ["A", "B"]), ("S", ["T", "F"])] {
        let got = bodies(&a, name);
        for w in want {
            assert!(got.iter().any(|(t, _)| t == w), "\\{name} misses {w}: {got:?}");
        }
        assert!(got.iter().all(|(_, certain)| !certain), "\\{name} is certain: {got:?}");
    }
}

/// `source` with one undecided choice per site, so a second read takes no more
/// paths: what its one path keeps must still cover every text.
fn analyze_one_fork(source: &str) -> Analysis {
    let mut cfg = crate::support::bare();
    cfg.limits.site_forks = 1;
    Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg)
}

/// Every text `\name` may hold: each definition, a one-of body split into its texts.
fn texts_of(analysis: &Analysis, name: &str) -> Vec<String> {
    (analysis.facts.defs.iter())
        .filter(|d| analysis.interner.name(d.name) == name)
        .flat_map(|d| crate::support::site_bodies(analysis, d))
        .map(|t| t.split_whitespace().collect())
        .collect()
}

/// tex.web § 392: on the empty text of `\t` (empty, `x` or `xx`) the undelimited
/// `#1` is the token after it, `\stop`; else `x`. Bug pinned: the read took the
/// one-of whole as `#1` (assumption "one-of-read-as-one-token"), so `\S` was never `\stop`.
#[test]
fn an_argument_read_from_one_of_texts_with_an_empty_one_is_the_next_token_there_without_a_fork() {
    let a = analyze_one_fork(
        r"\count1=\pdfuniformdeviate 3 \edef\t{\ifcase\count1 \or x\or xx\fi}
\def\c#1#2\end{}\def\d#1#2\end{\gdef\S{#1}}\expandafter\c\t\stop\end\expandafter\d\t\stop\end",
    );
    let got = texts_of(&a, "S");
    assert!(got.iter().any(|t| t == "\\stop") && got.iter().any(|t| t == "x"), "{got:?}");
    assert!(got.iter().all(|t| t == "\\stop" || t == "x"), "{got:?}");
}

/// tex.web § 392: `#1\sep 1` ends at the first `\sep` where the number begins
/// with `1`, else at the second. On the first end `\setF` is left to run, so `\F`
/// may be `\relax`. Bug pinned: the read-on arm alone was taken, so `\F` stayed
/// undefined on every path (`\R` certainly `n`).
#[test]
fn an_argument_end_no_path_may_take_still_leaves_its_text_to_run() {
    let a = analyze_one_fork(
        r"\let\sep\relax \def\setF{\global\let\F\relax}\count1=\pdfuniformdeviate 19000 \advance\count1 by 1000
\def\b#1{\def\a##1\sep 1##2\sep{}\edef\x{\noexpand\a x\noexpand\sep\the\count1 \noexpand\sep 1\noexpand#1\noexpand\sep}\x}
\b\relax\b\setF\edef\R{\ifx\F\relax y\else n\fi}",
    );
    let got = texts_of(&a, "R");
    assert!(got.iter().any(|t| t == "y") && got.iter().any(|t| t == "n"), "{got:?}");
}

/// As the test above, for the call's last parameter `#1\sep 1`: the read-on arm
/// takes `\setF` into `#1`, the other end leaves it to run. Bug pinned: as there.
#[test]
fn a_last_argument_end_no_path_may_take_still_leaves_its_text_to_run() {
    let a = analyze_one_fork(
        r"\let\sep\relax \def\setF{\global\let\F\relax}\count1=\pdfuniformdeviate 19000 \advance\count1 by 1000
\def\b#1{\def\a##1\sep 1{}\edef\x{\noexpand\a x\noexpand\sep\the\count1 \noexpand#1\noexpand\sep 1}\x}
\b\relax\b\setF\edef\R{\ifx\F\relax y\else n\fi}",
    );
    let got = texts_of(&a, "R");
    assert!(got.iter().any(|t| t == "y") && got.iter().any(|t| t == "n"), "{got:?}");
}

/// tex.web § 392: on the empty text of typed `\t` (letters, perhaps none; twelve
/// texts join) the undelimited `#1` is the `\stop` after it, else a letter. Bug
/// pinned: the typed text was taken whole as `#1`, so `\S` was certainly `n` and `e` was lost.
#[test]
fn an_argument_read_from_a_typed_rest_that_may_be_empty_keeps_its_empty_reading() {
    let a = analyze_one_fork(
        r"\count1=\pdfuniformdeviate 12 \edef\t{\ifcase\count1 \or a\or aa\or ab\or b\or ba\or bb\or c\or ca\or cb\or cc\or d\fi}
\def\c#1#2\end{}\def\d#1#2\end{\ifx\stop#1\gdef\S{e}\else\gdef\S{n}\fi}\expandafter\c\t\stop\end\expandafter\d\t\stop\end",
    );
    let got = texts_of(&a, "S");
    assert!(got.iter().any(|t| t == "e") && got.iter().any(|t| t == "n"), "{got:?}");
}

/// tex.web § 392: `#1\sep#2\sep` over `\t` (records `letter\sep digit\sep`) takes
/// the first record, so `#2` is its digit, never the `x` after `\t`. The rest put
/// back still holds `\sep`. Bug pinned: that rest was covered as cs-free text, so
/// `#2` ran through it to the `\sep` after `x`: every text of `\S` ended in `x`, silently.
#[test]
fn the_rest_of_one_of_several_texts_keeps_their_control_sequences() {
    let a = analyze(
        r"\let\sep\relax \count1=\pdfuniformdeviate 12
\edef\t{\ifcase\count1 a\sep1\sep\or a\sep1\sep b\sep2\sep\or a\sep1\sep b\sep2\sep c\sep3\sep\or b\sep1\sep\or b\sep2\sep a\sep1\sep\or c\sep3\sep\or c\sep3\sep a\sep1\sep\or a\sep2\sep\or a\sep3\sep\or b\sep3\sep\or c\sep1\sep\or c\sep2\sep\fi}
\def\a#1\sep#2\sep#3\end{\gdef\S{#2}}\expandafter\a\t x\sep y\sep\end",
    );
    let got = texts_of(&a, "S");
    assert!(got.iter().any(|t| !t.ends_with('x')), "{got:?}");
}

/// tex.web § 392: `#1\sep` over `\t` (`a` or `b\sep c`) then `z\sep` is `az` on
/// the first text and `b` on the second. The two ends leave the input at different
/// places, so the read parts even past the budget. Bug pinned: the read ended at the one-of, so `#1` was never `az`.
#[test]
fn a_one_of_that_may_hold_the_delimiter_before_another_parameter_parts_past_the_site_budget() {
    let a = analyze_one_fork(
        r"\let\sep\relax \count1=\pdfuniformdeviate 2 \edef\t{\ifcase\count1 a\or b\noexpand\sep c\fi}
\def\c#1\sep#2\end{}\def\d#1\sep#2\end{\gdef\S{#1}}\expandafter\c\t z\sep w\end\expandafter\d\t z\sep w\end",
    );
    let got = texts_of(&a, "S");
    assert!(got.iter().any(|t| t == "az") && got.iter().any(|t| t == "b"), "{got:?}");
    assert!(!got.iter().any(|t| t == "a"), "{got:?}");
}

/// tex.web § 398: `\d.` over typed `\t` (letters, perhaps none) then `.` matches
/// only where `\t` is empty; else TeX says "Use of \d doesn't match its definition".
/// The arms leave the input at different places, so the call parts past the budget.
/// Bug pinned: only the matching arm was kept, so the error was never reported.
#[test]
fn a_literal_after_text_that_may_be_empty_keeps_its_mismatch_past_the_site_budget() {
    let a = analyze_one_fork(
        r"\count1=\pdfuniformdeviate 12 \edef\t{\ifcase\count1 \or a\or aa\or ab\or b\or ba\or bb\or c\or ca\or cb\or cc\or d\fi}
\def\c.#1\end{}\def\d.#1\end{}\expandafter\c\t.\end\expandafter\d\t.\end",
    );
    let errors = crate::support::diagnosed(&a, "runaway-argument");
    assert!(errors.iter().any(|m| m.contains("\\d doesn't match")), "{errors:?}");
}

/// tex.web § 392: an undelimited argument from one of several texts (empty, `x`
/// or `xx`) is the text's first token, or the one after it when the text is empty.
/// So the argument count differs per text: 0, 1 or 2 here, 1, 2 or 3 for `a`/`bx`/`cxx`.
/// Bug pinned: the one-of was taken whole as one argument, losing the 1 from both counts.
#[test]
fn arguments_read_from_one_of_several_texts_count_as_each_text_does() {
    let a = analyze(
        r"\count1=\pdfuniformdeviate 3 \edef\t{\ifcase\count1 \or x\or xx\fi}\edef\u{\ifcase\count1 a\or bx\or cxx\fi}
\def\c#1#2#3\end{\ifx\stop#1\gdef\R{0}\else\ifx\stop#2\gdef\R{1}\else\gdef\R{2}\fi\fi}\expandafter\c\t\stop\stop\end
\def\d#1#2#3\end{\ifx\stop#2\gdef\S{1}\else\ifx\stop#3\gdef\S{2}\else\gdef\S{3}\fi\fi}\expandafter\d\u\stop\stop\end",
    );
    for (name, want) in [("R", ["0", "1", "2"]), ("S", ["1", "2", "3"])] {
        let got = bodies(&a, name);
        for w in want {
            assert!(got.iter().any(|(t, _)| t == w), "\\{name} misses {w}: {got:?}");
        }
    }
}

/// tex.web §§ 483, 538, 1213: an empty file still has one, empty, line, `\read` makes no `\long`
/// macro, and an `\outer` macro ends the text it reads. Each is what pdfTeX gives.
#[test]
fn files_are_read_line_by_line_as_tex_reads_them() {
    let dir = crate::support::tmp_root().join(format!("satex-read-half-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    std::fs::write(dir.join("empty.tex"), "").expect("writing");
    std::fs::write(dir.join("outer.tex"), "a\\o b\n").expect("writing");
    let main = dir.join("main.tex");
    for (source, expected) in [
        (r"\def\par{\def\R{par}}\input empty \relax", "par"),
        (r"\openin1=outer \long\read1 to\x\edef\R{\meaning\x}", r"macro:->a\ob"),
        (r"\outer\def\o{O}\openin1=outer \read1 to\x\edef\R{\meaning\x}", "macro:->a"),
    ] {
        let source = format!("{PRELUDE}{source}");
        std::fs::write(&main, &source).expect("writing");
        let mut cfg = crate::support::bare();
        cfg.load.inputs = true;
        let analysis = Machine::analyze(&source, Some(&main), &cfg);
        let got: String = bodies(&analysis, "R").pop().expect("a text").0.split_whitespace().collect();
        assert_eq!(got, expected, "{source}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// tex.web § 1227: a token parameter is copied as a register is. Pins "Missing { inserted" on
/// `\toks0\everyvbox`, which every `tabular` under arydshln runs. As pdfTeX: `A|B||`.
#[test]
fn a_token_parameter_is_copied_without_braces() {
    let copy = r"\everyvbox{A}\toks0\everyvbox \everyhbox=\everyvbox \everyhbox{B}\toks2=\everyhbox \toks4=\everycr";
    let analysis = analyze(&format!(r"{copy}\edef\R{{\the\toks0 |\the\toks2 |\the\toks4 |}}"));
    let faults: Vec<_> = analysis.facts.diagnostics.iter().filter(|d| d.code == Code::MissingLeftBrace).collect();
    assert!(faults.is_empty(), "{:?}", faults.iter().map(|d| &d.message).collect::<Vec<_>>());
    assert_eq!(bodies(&analysis, "R").pop().expect("a text").0, "A|B||");
}

/// tex.web § 403: a text without its `{` is an error, and TeX takes the tokens up to an unmatched `}`.
/// Bug pinned: SaTeX dropped the text.
#[test]
fn a_text_without_its_brace_is_an_error_and_not_empty() {
    let analysis = analyze(r"\edef\R{\detokenize -y}}");
    assert!(analysis.facts.diagnostics.iter().any(|d| d.code == Code::MissingLeftBrace));
    assert_eq!(bodies(&analysis, "R").pop().expect("a text").0, "-y");
}

/// tex.web §§ 342, 357, 394: `align_state` counts each brace once, so an `&` ends a
/// cell only at the cell's own level. Text read and expanded again (`\message`,
/// `\errmessage`, `\write`) and the `{` of a `#{` delimiter count once. Pins "Missing {
/// inserted" in a TikZ matrix cell and "Missing } inserted" on every pgfplots legend
/// (`\pgfplotsset` is `\def\pgfplotsset#{…}`). Each also runs in a group and a semi-simple group.
#[test]
fn a_cell_counts_each_brace_once() {
    let constructs = [
        r"\message{a&b}",
        r"\errmessage{y}",
        r"\immediate\write16{a&b}",
        r"\def\p#{\q}\def\q#1{}\p{x}",
        r"\def\p#1#{\q}\def\q#1{}\p a{x}",
        r"\def\p x#{\q}\def\q#1{}\p x{x}",
        r"\edef\x{\detokenize{a&b}}",
    ];
    for x in constructs {
        for cell in [x.to_string(), format!("{{{x}}}"), format!(r"\begingroup {x}\endgroup")] {
            let analysis = analyze(&format!(r"\catcode`\&=4 \halign{{#&#\cr {cell}& \gdef\R{{ok}}\cr}}"));
            let faults: Vec<_> = analysis
                .facts
                .diagnostics
                .iter()
                .filter(|d| {
                    ["missing-left-brace", "too-many-braces", "mismatched-group", "extra-alignment-tab"]
                        .contains(&d.code.as_str())
                })
                .map(|d| &d.message)
                .collect();
            assert!(faults.is_empty(), "{cell}: {faults:?}");
            let got: Vec<String> = bodies(&analysis, "R").into_iter().map(|(t, _)| t).collect();
            assert_eq!(got, ["ok"], "{cell}");
        }
    }
}

/// tex.web § 580: `\fontdimen` through an unknown number writes one parameter of its own font. Any cell of
/// it may hold the value, another font's keep theirs. Bug: every parameter of every font was made unknown one
/// by one, with expl3's integer arrays 158000 names, and paths that differ in them ran for 40 minutes.
#[test]
fn a_font_parameter_behind_an_unknown_number_is_one_of_its_font() {
    let write = |last: u32| {
        format!(
            r"\font\g=cmr10 at 9pt \font\f=cmr10 \fontdimen{last}\f=1sp \fontdimen3\f=7sp
              \count1=\pdfuniformdeviate 9 \advance\count1 1 \fontdimen\count1\f=5sp"
        )
    };
    for size in [30, 900] {
        let probe = |read: &str| format!(r"{}\edef\R{{{read}}}", write(size));
        assert!(!last_certain(&probe(r"\number\fontdimen3\f")), "{size}: the write was missed");
        assert_eq!(last(&probe(r"\ifnum\fontdimen3\g=\fontdimen3\g x\fi\ifdim\fontdimen2\g>1pt y\fi")), "xy", "{size}");
        assert!(last_certain(&probe(r"\number\fontdimen2\g")), "{size}: another font's was lost");
    }
    // 900 cells filled: the write is no write per cell.
    let cells = r"\font\f=cmr10 \count2=900 \def\w{\fontdimen\count2\f=1sp \advance\count2-1 \ifnum\count2>0 \expandafter\w\fi}\w";
    let writes = |more: &str| analyze(&format!("{cells}{more}")).env.assignments;
    let one = writes(r"\count1=\pdfuniformdeviate 9 \advance\count1 1 \fontdimen\count1\f=5sp") - writes("");
    assert!(one < 100, "{one} writes");
}
