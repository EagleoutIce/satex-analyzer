//! Undecided choices inside one command: the arms part at the choice and join again inside the command (SEMANTICS.md §
//! 14).

use crate::support::{PRELUDE, broken_gaps, engine_out, names, presence, table, undefined};
use crate::support::{body, installed, last_body};
use satex::analysis::facts::Code;
use satex::analysis::facts::Severity;
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, Engine};

const LOOP_STEPS: u64 = 100_000;

fn analyze(source: &str) -> Analysis {
    let cfg =
        crate::support::unknown_positions(satex::project::config::Config { arm_joins: true, ..crate::support::bare() });
    Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg)
}

fn analyze_latex(source: &str) -> Analysis {
    let cfg = satex::project::config::Config { arm_joins: true, ..crate::support::config() };
    Machine::analyze(source, None, &cfg)
}

fn with_code(analysis: &Analysis, code: &str) -> Vec<String> {
    analysis.facts.diagnostics.iter().filter(|d| code == d.code).map(|d| format!("{}: {}", d.code, d.message)).collect()
}

#[test]
fn edef_with_twelve_independent_undecided_tests_keeps_every_arm() {
    let test = r"\ifnum\pdfuniformdeviate2=0 a\else b\fi ";
    let analysis = analyze(&format!(r"\edef\t{{{}}}", test.repeat(12)));
    assert!(with_code(&analysis, "undecided-condition").is_empty(), "{:?}", broken_gaps(&analysis));
    let t = body(&analysis, "t");
    assert_eq!(t.matches("one of:").count(), 12, "{t}");
}

#[test]
fn joined_edef_body_acts_as_either_arm() {
    let analysis = analyze(
        r"\def\a{\def\gotA{}}\def\b{\def\gotB{}}
          \edef\t{x\ifnum\pdfuniformdeviate2=0 \noexpand\a\else\noexpand\b\fi y}
          \def\x{}\def\y{}\t",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"gotA".to_string()) && defined.contains(&"gotB".to_string()), "{defined:?}");
}

#[test]
fn joined_token_register_is_read_on_one_path() {
    let joined = r"\ifnum\pdfuniformdeviate2=0 \toks0={\a}\else\toks0={\b}\fi ";
    let reads = r"\toks2=\toks0 \edef\x{\the\toks0}\toks4=\expandafter{\the\toks2}\edef\y{\the\toks4}";
    let (alone, read) = (analyze(joined), analyze(&format!("{joined}{reads}")));
    assert_eq!(read.forks, alone.forks);
    let y = body(&read, "y");
    assert!(y.contains("one of:"), "{y}");
}

#[test]
fn texts_that_differ_in_numbers_join_to_one() {
    let joined = r"\ifnum\pdfuniformdeviate2=0 \gdef\buf{\seg{1.5pt}{2pt}\seg{3pt}{4pt}}\else\gdef\buf{\seg{-7.25pt}{2pt}\seg{3pt}{10pt}}\fi ";
    let reads = r"\def\seg#1#2{}\buf\buf\edef\x{\buf}";
    let (alone, read) = (analyze(joined), analyze(&format!("{joined}{reads}")));
    assert_eq!(read.forks, alone.forks);
    let buf = body(&read, "buf");
    assert!(buf.contains("seg") && !buf.contains("one of:"), "{buf}");
}

#[test]
fn joined_edef_body_keeps_common_text() {
    let analysis = analyze(r"\edef\t{p\ifnum\pdfuniformdeviate2=0 a\else bb\fi q}");
    let t = body(&analysis, "t");
    assert!(t.starts_with('p') && t.ends_with('q') && t.contains("one of:"), "{t}");
}

#[test]
fn nested_undecided_tests_in_an_edef_join_inside_out() {
    let analysis =
        analyze(r"\edef\t{\ifnum\pdfuniformdeviate2=0 a\ifnum\pdfuniformdeviate2=0 b\else c\fi\else d\fi e}");
    assert!(with_code(&analysis, "undecided-condition").is_empty(), "{:?}", broken_gaps(&analysis));
    let t = body(&analysis, "t");
    assert!(t.ends_with('e') && t.contains("one of:"), "{t}");
}

#[test]
fn datatool_list_test_in_an_edef_over_unknown_text_keeps_every_arm() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex(
        r"\documentclass{article}
\usepackage{datatool}
\begin{document}
\edef\unk{\pdfuniformdeviate 100}
\edef\t{\DTLifinlist{\unk}{1,2,3}{yes}{no}}
\ExplSyntaxOn
\edef\u{\expandafter\tl_if_empty:nTF\expandafter{\unk}{e}{n}}
\ExplSyntaxOff
\end{document}",
    );
    assert!(with_code(&analysis, "undecided-condition").is_empty(), "{:?}", broken_gaps(&analysis));
    let (t, u) = (body(&analysis, "t"), body(&analysis, "u"));
    assert!(t.contains("one of:") || t.contains("unknown"), "{t}");
    assert!(u == "e" || u == "n" || u.contains("one of:") || u.contains("unknown"), "{u}");
}

#[test]
fn expandable_loop_of_undecided_length_in_an_edef_converges() {
    let analysis = analyze(
        r"\def\rec{x\ifnum\pdfuniformdeviate2=0 \expandafter\rec\fi}
          \edef\t{\rec}\def\after{}",
    );
    assert!(with_code(&analysis, "budget-exhausted").is_empty(), "{:?}", broken_gaps(&analysis));
    assert!(with_code(&analysis, "undecided-condition").is_empty(), "{:?}", broken_gaps(&analysis));
    let t = body(&analysis, "t");
    assert!(t.starts_with('x') && (t.contains("one of:") || t.contains("unknown")), "{t}");
    assert!(names(&analysis).contains(&"after".to_string()));
}

#[test]
fn csname_over_undecided_tests_defines_every_name() {
    let analysis = analyze(
        r"\expandafter\def\csname pre\ifnum\pdfuniformdeviate2=0 a\else b\fi\ifnum\pdfuniformdeviate2=0 c\else d\fi post\endcsname{}
          \def\after{}",
    );
    assert!(with_code(&analysis, "undecided-condition").is_empty(), "{:?}", broken_gaps(&analysis));
    let defined = names(&analysis);
    for name in ["preacpost", "preadpost", "prebcpost", "prebdpost", "after"] {
        assert!(defined.contains(&name.to_string()), "{name}: {defined:?}");
    }
}

#[test]
fn split_one_of_narrows_its_copies_on_the_path() {
    let analysis = analyze(
        r"\edef\x{\ifnum\pdfuniformdeviate2=0 a\else b\fi}\edef\y{\x}\def\a{}
          \expandafter\ifx\csname\x\endcsname\a \expandafter\ifx\y a\def\same{}\else\def\apart{}\fi\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"same".to_string()) && !defined.contains(&"apart".to_string()), "{defined:?}");
}

#[test]
fn split_one_of_leaves_other_choices_of_the_same_texts() {
    let analysis = analyze(
        r"\edef\x{\ifnum\pdfuniformdeviate2=0 a\else b\fi}\edef\y{\ifnum\pdfuniformdeviate2=0 a\else b\fi}
          \expandafter\ifx\x a\expandafter\ifx\y a\def\ya{}\else\def\yb{}\fi\fi
          \def\m#1{\expandafter\ifx\x#1\def\ms{}\else\def\md{}\fi}\count1=0
          \def\pass{\edef\x{\ifnum\pdfuniformdeviate2=0 a\else b\fi}\ifnum\count1=0 \let\z\x\fi
            \advance\count1 1 \ifnum\count1<2 \expandafter\pass\fi}
          \pass\expandafter\m\z
          \def\n#1{\expandafter\ifx\x#1\def\ns{}\else\def\nd{}\fi}\count1=0
          \def\more{\edef\x{\ifnum\pdfuniformdeviate2=0 a\else b\fi}\ifnum\count1=0 \let\w\x\fi
            \advance\count1 1 \ifnum\pdfuniformdeviate2=0 \expandafter\more\fi}
          \more\expandafter\n\w",
    );
    let defined = names(&analysis);
    for name in ["ya", "yb", "ms", "md", "ns", "nd"] {
        assert!(defined.contains(&name.to_string()), "{name}: {defined:?}");
    }
}

#[test]
fn uniformdeviate_is_bounded_through_text() {
    let analysis = analyze(
        r"\edef\a{\pdfuniformdeviate 100}
          \def\dt#1#2\sep{(#1#2-8)/16}
          \count1=\numexpr\expandafter\dt\a\sep\relax
          \ifnum\count1>6 \def\big{}\fi
          \ifnum\count1<-1 \def\neg{}\fi
          \ifnum\count1<7 \def\small{}\fi
          \count2=\numexpr\the\numexpr\pdfuniformdeviate 10+1\relax*2\relax
          \ifnum\count2>20 \def\bigb{}\fi \ifnum\count2<2 \def\smallb{}\fi",
    );
    let a = body(&analysis, "a");
    assert!(a.contains("unknown digits:0..99"), "{a}");
    let defined = names(&analysis);
    for name in ["big", "neg", "bigb", "smallb"] {
        assert!(!defined.contains(&name.to_string()), "{name}: {defined:?}");
    }
    assert!(defined.contains(&"small".to_string()), "{defined:?}");
}

#[test]
fn recursion_over_a_bounded_number_ends_by_its_bound() {
    let analysis = analyze(
        r"\def\rec#1{\ifnum#1<16 x\else\expandafter\rec\expandafter{\number\numexpr(#1-8)/16\relax}\fi}
          \edef\h{\rec{\pdfuniformdeviate 65536}}",
    );
    assert!(with_code(&analysis, "limit-reached").is_empty(), "{:?}", broken_gaps(&analysis));
    assert!(with_code(&analysis, "undecided-condition").is_empty(), "{:?}", broken_gaps(&analysis));
    let h = body(&analysis, "h");
    assert!(h.contains('x'), "{h}");
}

#[test]
fn digit_tests_inside_a_number_join_at_its_end() {
    let analysis = analyze(
        r"\let\sep=;
          \def\divt#1#2\sep#3#4\sep{\ifx0#1 0\else(#1#2\ifx-#1+\else-\fi(\ifx-#3-\fi#3#4-1)/2)\fi/#3#4}
          \def\div#1#2{\number\numexpr\expandafter\divt\number\numexpr#1\expandafter\sep\number\numexpr#2\sep\relax}
          \def\letter#1{\ifcase\numexpr#1-10\relax A\or B\or C\or D\or E\or F\else\number#1\fi}
          \def\hex#1{\ifnum#1<16 \letter{#1}\else\expandafter\hex\expandafter{\number\div{#1}{16}}\letter{\number\numexpr#1-16*\div{#1}{16}\relax}\fi}
          \count1=\pdfuniformdeviate 65536
          \edef\h{\expandafter\hex\expandafter{\the\count1}}
          \count2=\div{\count1}{16}
          \ifnum\count2>4095 \def\toobig{}\fi \ifnum\count2<0 \def\negative{}\fi \ifnum\count2<4096 \def\fits{}\fi",
    );
    assert!(with_code(&analysis, "limit-reached").is_empty(), "{:?}", broken_gaps(&analysis));
    assert!(broken_gaps(&analysis).is_empty(), "{:?}", broken_gaps(&analysis));
    let defined = names(&analysis);
    for name in ["toobig", "negative"] {
        assert!(!defined.contains(&name.to_string()), "{name}: {defined:?}");
    }
    assert!(defined.contains(&"fits".to_string()) && defined.contains(&"h".to_string()), "{defined:?}");
}

#[test]
fn a_number_scan_through_undecided_tests_reads_a_bounded_way() {
    let steps = |assign: &str, lines: usize| {
        let analysis = analyze(&format!(
            "\\def\\m{{\\ifnum\\pdfuniformdeviate2=0 {assign}\\fi}}\n{}\\relax\n\\ifnum\\count1=0 \\def\\none{{}}\\fi\n\
             \\ifnum\\count1={lines} \\def\\all{{}}\\fi\n\\def\\after{{}}\n",
            "\\m\n".repeat(lines)
        ));
        assert!(crate::support::defined(&analysis, "after"), "{assign}: the run reads on after {lines} lines");
        if assign.starts_with("\\advance\\count1") {
            for name in ["none", "all"] {
                assert!(crate::support::maybe_defined(&analysis, name), "\\{name} after {lines} lines");
            }
        }
        analysis.steps
    };
    steps("\\advance\\count1 by 1", 3);
    for assign in ["\\advance\\count1 by 1", "\\count1=1", "\\advance\\dimen1 by 1pt", "\\skip1=1pt"] {
        let (short, long) = (steps(assign, 300), steps(assign, 600));
        assert!(long * 2 <= short * 5, "{assign}: {short} steps for 300 lines, {long} for 600");
    }
}

#[test]
fn a_number_nothing_bounds_gives_one_digit_per_undelimited_parameter() {
    let analysis = analyze(
        r"\count1=\pdfuniformdeviate 2147483647 \advance\count1 1000000
          \def\r#1#2#3#4\e{\gdef\took{#2.#3#4}}\expandafter\r\the\count1 \e \gdef\reached{}",
    );
    // The true run's path is live. Arms of a shorter number may run away (TeX may raise it).
    let live = |n: &str| crate::support::maybe_defined(&analysis, n);
    assert!(live("reached") && live("took"), "{:?}", with_code(&analysis, "raised-error"));
}

#[test]
fn a_bounded_number_taken_apart_digit_by_digit_keeps_its_places() {
    let analysis = analyze(
        r"\count1=\numexpr1000000+\pdfuniformdeviate 100001\relax
          \def\r#1#2#3#4\stop{\ifx1#1\def\one{}\else\def\notone{}\fi \count2=#2#3#4\relax \count3=#1#2#3#4\relax}
          \expandafter\r\the\count1 \stop
          \ifnum\count2>999999 \def\toobig{}\fi \ifnum\count3<1000000 \def\toosmall{}\fi
          \ifnum\count3>1100000 \def\toobigc{}\fi",
    );
    assert!(broken_gaps(&analysis).is_empty(), "{:?}", broken_gaps(&analysis));
    assert!(with_code(&analysis, "digits-read-as-one-token").is_empty());
    let defined = names(&analysis);
    for name in ["notone", "toobig", "toosmall", "toobigc"] {
        assert!(!defined.contains(&name.to_string()), "{name}: {defined:?}");
    }
    assert!(defined.contains(&"one".to_string()), "{defined:?}");
}

#[test]
fn typed_digits_never_equal_a_letter() {
    let analysis = analyze(r"\catcode`\A=11 \edef\a{\pdfuniformdeviate 100}\expandafter\ifx\a A\def\bad{}\fi");
    assert!(!names(&analysis).contains(&"bad".to_string()), "{:?}", names(&analysis));
}

/// `\ifx` of a token standing for several texts compares the first token of each text on its own path
/// (tex.web § 507 compares one token), so it is decided on every path.
#[test]
fn ifx_of_a_joined_text_is_decided_per_member() {
    let analysis = analyze(
        r"\def\cls{cls}\def\sty{sty}
          \edef\ext{\ifnum\pdfuniformdeviate2=0 \noexpand\cls\else\noexpand\sty\fi}
          \def\test#1{\ifx#1\cls\def\isclass{}\else\def\ispackage{}\fi}
          \expandafter\test\ext",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"isclass".to_string()) && defined.contains(&"ispackage".to_string()), "{defined:?}");
    assert!(with_code(&analysis, "undecided-condition").is_empty(), "{:?}", broken_gaps(&analysis));
}

#[test]
fn a_loop_past_its_passes_is_widened_not_cut() {
    let cfg = satex::project::config::Config { arm_joins: true, ..crate::support::bare() };
    let analysis = Machine::analyze(
        &format!(
            "{PRELUDE}\\def\\a{{\\advance\\count1 1 \\ifnum\\count1<\\count2 \\expandafter\\a\\fi}}\\count2=\\pdfuniformdeviate 100000 \\a\\def\\after{{}}"
        ),
        None,
        &cfg,
    );
    assert!(names(&analysis).contains(&"after".to_string()), "{:?}", names(&analysis));
}

/// A register one arm never assigned holds zero there (tex.web § 232), so the join is a range. Not where a write to a
/// register of unknown number may have reached it.
#[test]
fn an_unassigned_register_joins_as_zero() {
    let after = |before: &str| {
        let arms = r"\ifnum\pdfuniformdeviate2=0 \count77=1 \fi \ifnum\count77<0 \def\neg{}\fi \edef\t{\the\count77}";
        names(&analyze(&format!("{before}{arms}"))).contains(&"neg".to_string())
    };
    assert!(!after(""), "0 or 1 is not negative");
    assert!(after(r"\count\pdfuniformdeviate100=-5 "), "a write to any register may have reached it");
}

/// The ranges a loop's head goes through, by its `widen` events: a number that moves in each pass is widened in pass
/// `widen_after`, one that stays or moves once keeps its join.
#[test]
fn a_number_that_keeps_moving_is_widened_in_the_last_exact_pass() {
    let widened = |passes: u16| {
        let mut cfg = crate::support::unknown_positions(satex::project::config::Config {
            arm_joins: true,
            trace: true,
            ..crate::support::bare()
        });
        cfg.limits.widen_after = passes;
        let source = r"\count8=7 \count9=0
            \def\a{\ifnum\pdfuniformdeviate2=0 \advance\count9 1 \count8=8 \expandafter\a\fi}\relax\a";
        let analysis = Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg);
        let events = analysis.trace.iter().filter(|e| e.kind == satex::analysis::machine::Step::Widen);
        events.filter_map(|e| e.detail.as_deref().map(str::to_string)).collect::<Vec<_>>()
    };
    let first = |passes| widened(passes).first().cloned().unwrap_or_default();
    assert_eq!(first(3), "count9 0..1 ∇ 1..2 = 0..2147483647");
    assert_eq!(first(5), "count9 0..3 ∇ 1..4 = 0..2147483647");
    assert!(widened(3).iter().all(|w| !w.starts_with("count8")), "count8 is 7 or 8: {:?}", widened(3));
}

#[test]
fn paths_join_at_document() {
    let analysis = analyze(
        r"\def\a{\def\m{a}\document}\def\b{\def\m{b}\document}\def\document{\relax}
          \def\pick{\ifnum\pdfuniformdeviate2=0 \expandafter\a\else\expandafter\b\fi}
          \pick \edef\z{\m}",
    );
    let joined = with_code(&analysis, "paths-joined-at");
    assert_eq!(joined.len(), 1, "{joined:?}");
    assert!(joined[0].contains("2 paths") && joined[0].contains(r"\m"), "{joined:?}");
    assert!(body(&analysis, "z").contains("one of:"), "{}", body(&analysis, "z"));
}

#[test]
fn a_join_point_another_path_passed_waits_no_longer() {
    let run = |join: &str| {
        let analysis = analyze(&format!(
            r"\def\document{{\relax}}\def\a{{\def\m{{a}}{join}}}\def\b{{\def\m{{b}}}}
              \ifnum\pdfuniformdeviate2=0 \expandafter\a\else\expandafter\b\fi{}\edef\z{{\m}}",
            r"\def\t{x}\edef\u{\t\t}".repeat(40)
        ));
        assert!(body(&analysis, "z").contains("one of:"), "{}", body(&analysis, "z"));
        analysis.steps
    };
    let (waits, plain) = (run(r"\document"), run(""));
    assert!(waits <= plain + plain / 4, "{waits} steps with a join point, {plain} without");
}

#[test]
fn a_path_waiting_to_the_end_still_runs_on() {
    let analysis = analyze(
        r"\def\document{\relax}\def\a{\def\m{a}\document x}\def\b{\def\m{b}x}
          \ifnum\pdfuniformdeviate2=0 \expandafter\a\else\expandafter\b\fi\edef\z{\m}",
    );
    assert!(body(&analysis, "z").contains("one of:"), "{}", body(&analysis, "z"));
    let (records, _) = satex::queries::query::explain(&analysis, &["z".into()], false).unwrap();
    let one_of = records.iter().find_map(|r| r.get("one_of")?.as_array().cloned()).unwrap_or_default();
    let bodies: Vec<&str> = one_of.iter().filter_map(|o| o.get("body")?.as_str()).collect();
    assert!(bodies.contains(&"a") && bodies.contains(&"b"), "{records:?}");
    let one = analyze(r"\def\set#1{\edef\z{#1}}\set a\set b");
    assert_eq!(body(&one, "z"), "b");
}

#[test]
fn a_path_waiting_at_an_output_routines_end_joins_the_one_that_passed() {
    let steps = |page_break: &str| {
        let rest = r"\section{S}\label{s}Some words. ".repeat(120);
        let a =
            analyze_latex(&format!(r"\documentclass{{article}}\begin{{document}}x{page_break}{rest}\end{{document}}"));
        a.steps - a.load_steps
    };
    let (either, always) = (steps(r"\ifnum\pdfuniformdeviate2=0 \clearpage\fi "), steps(r"\clearpage "));
    assert!(either <= always + always / 4, "{either} steps with the break on one arm, {always} with it on both");
}

#[test]
fn paths_ending_apart_keep_every_effect() {
    for pending in [r"\afterassignment\relax", r"\begingroup\aftergroup\relax", "{"] {
        let analysis = analyze(&format!(r"\ifnum\pdfuniformdeviate2=0 \def\m{{a}}{pending}\else\def\m{{b}}\fi"));
        let may = analysis.interner.lookup("m").and_then(|m| analysis.env.slot(m)?.may.clone());
        assert_eq!(may.map_or(0, |may| may.len()), 2, "{pending}");
    }
}

#[test]
fn latex_body_starts_on_one_path() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex(
        r"\documentclass{article}
          \ifnum\pdfuniformdeviate 2=0 \def\m{a}\else\def\m{b}\fi
          \begin{document}\edef\z{\m}\end{document}",
    );
    let joined = with_code(&analysis, "paths-joined-at");
    assert!(joined.len() <= 1, "{joined:?}");
    assert!(body(&analysis, "z").contains("one of:"), "{}", body(&analysis, "z"));
}

#[test]
fn paths_meet_after_group_end() {
    let run = |n: usize| {
        let analysis = analyze(&format!(
            r"\def\x{{\begingroup\ifnum\pdfuniformdeviate 2=0 \def\y{{a}}\else\def\y{{b}}\fi\endgroup}}{}",
            r"\x".repeat(n)
        ));
        assert!(broken_gaps(&analysis).is_empty(), "{:?}", broken_gaps(&analysis));
        assert!(with_code(&analysis, "paths-widened").is_empty());
        analysis.steps
    };
    let (three, twelve) = (run(3), run(12));
    assert!(twelve <= 5 * three, "{three} steps for 3 calls, {twelve} for 12");
}

#[test]
fn text_command_group_keeps_no_path_apart() {
    if !installed() {
        return;
    }
    let doc = |n: usize| {
        format!(
            r"\documentclass{{article}}\def\c{{\textrm{{c\ifnum\pdfuniformdeviate 2=0 \def\y{{a}}\else\def\y{{b}}\fi}}}}
              \begin{{document}}{}\end{{document}}",
            r"\c ".repeat(n)
        )
    };
    let (three, twelve) = (analyze_latex(&doc(3)).steps, analyze_latex(&doc(12)).steps);
    let base = analyze_latex(&doc(0)).steps;
    assert!(twelve - base <= 5 * (three - base), "{base} base, {three} for 3 calls, {twelve} for 12");
}

/// The file read here lies in a TeX tree: one the document reads from anywhere else is its author's, and an error of
/// the author's is kept.
#[test]
fn certain_error_drops_its_path() {
    let arm = r"\ifnum\pdfuniformdeviate2=0 \def\m{a}\undefinedcs\else\def\m{b}\fi ";
    let lib = crate::support::scratch_dir(
        crate::support::tmp_root().join(format!("texmf/satex-join-lib-{}", std::process::id())),
    );
    std::fs::write(lib.join("arm.tex"), arm).unwrap();
    let source = format!(r"\input {}/arm.tex \edef\z{{\m}}", crate::support::tex_path(&lib));
    let mut cfg = satex::project::config::Config { arm_joins: true, ..crate::support::bare() };
    cfg.load.inputs = true;
    cfg.analysis.assume_package_random = false; // the draw stands for any choice
    let analysis = Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg);
    assert_eq!(body(&analysis, "z"), "b");
    let assumed = with_code(&analysis, "assumed-compiles");
    assert_eq!(assumed.len(), 1, "{assumed:?}");
    assert!(assumed[0].contains("Undefined control sequence"), "{assumed:?}");
    let own = analyze(&format!(r"{arm}\edef\z{{\m}}"));
    assert!(body(&own, "z").contains("one of:"), "{}", body(&own, "z"));
    assert!(with_code(&own, "assumed-compiles").is_empty());
    cfg.analysis.assume_compiles = false;
    let kept = Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg);
    assert!(body(&kept, "z").contains("one of:"), "{}", body(&kept, "z"));
    assert!(with_code(&kept, "assumed-compiles").is_empty());
}

#[test]
fn a_crossing_skip_is_refuted_only_while_the_document_may_compile() {
    let lib = crate::support::scratch_dir(
        crate::support::tmp_root().join(format!("texmf/satex-join-cross-{}", std::process::id())),
    );
    std::fs::write(lib.join("opener.tex"), r"\def\opener{\iftrue}").unwrap();
    let bad = r"\ifnum\pdfuniformdeviate2=0 \undefinedcs\else\undefinedtoo\fi ";
    std::fs::write(lib.join("bad.tex"), bad).unwrap();
    let run = |error: &str| {
        let source = format!(
            r"\input {}/opener.tex {error}\opener\lccode\pdfuniformdeviate 200=65 \else\def\a{{}}\fi\def\after{{}}",
            crate::support::tex_path(&lib)
        );
        let mut cfg = satex::project::config::Config { arm_joins: true, ..crate::support::bare() };
        cfg.load.inputs = true;
        cfg.analysis.assume_package_random = false; // the draw stands for any choice
        let analysis = Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg);
        with_code(&analysis, "conditional-crosses-file")
    };
    let refuted = run("");
    assert!(refuted.iter().any(|d| d.ends_with("it ends there")), "{refuted:?}");
    let kept = run(&format!(r"\input {}/bad.tex ", crate::support::tex_path(&lib)));
    assert!(kept.iter().any(|d| d.contains("both its end there and the skip on")), "{kept:?}");
}

fn raised_on_arm(analysis: &Analysis) -> Vec<String> {
    let rows = analysis.facts.diagnostics.iter().filter(|d| d.code != Code::AssumedCompiles);
    rows.filter(|d| d.message.contains("argcs")).map(|d| format!("{}: {}", d.code, d.message)).collect()
}

#[test]
fn a_refuted_path_retracts_what_it_raised() {
    let lib = crate::support::scratch_dir(
        crate::support::tmp_root().join(format!("texmf/satex-join-retract-{}", std::process::id())),
    );
    let run = |arm: &str, compiles: bool| {
        std::fs::write(lib.join("arm.tex"), arm).unwrap();
        let source = format!(r"\input {}/arm.tex \edef\z{{\m}}", crate::support::tex_path(&lib));
        let mut cfg = satex::project::config::Config { arm_joins: true, ..crate::support::bare() };
        cfg.load.inputs = true;
        cfg.analysis.assume_package_random = false; // the draw stands for any choice
        cfg.analysis.assume_compiles = compiles;
        Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg)
    };
    let one = r"\def\argcs#1{}\ifnum\pdfuniformdeviate2=0 \def\m{a}\argcs\par\else\def\m{b}\fi ";
    let dropped = run(one, true);
    assert_eq!(with_code(&dropped, "assumed-compiles").len(), 1);
    assert_eq!(raised_on_arm(&dropped), Vec::<String>::new());
    assert!(!raised_on_arm(&run(one, false)).is_empty(), "kept without the assumption");
    let both = r"\def\argcs#1{}\ifnum\pdfuniformdeviate2=0 \def\m{a}\argcs\par\else\def\m{b}\argcs\par\fi ";
    let kept = run(both, true);
    assert!(!raised_on_arm(&kept).is_empty(), "no arm compiles: {:?}", with_code(&kept, "assumed-compiles"));
}

/// Once the running path raises a certain error too, nothing compiles: the dropped path runs on at once and joins it,
/// so the text after is read once.
#[test]
fn a_dropped_path_rejoins_once_nothing_compiles() {
    let source = r"\ifnum\pdfuniformdeviate2=0 \def\m{a}\undefinedcs\else\def\m{b}\fi
        \def\n{x}\undefinedtoo \def\w{\m}\edef\z{\m}";
    let analysis = analyze(source);
    let z = body(&analysis, "z");
    assert!(z.contains('a') && z.contains('b'), "{z}");
    let w = names(&analysis).iter().filter(|n| *n == "w").count();
    assert_eq!(w, 1, "the text after the errors was read {w} times");
}

#[test]
fn loop_heads_left_behind_are_retired() {
    let cfg = satex::project::config::Config {
        engine: Some(satex::project::config::Engine::PdfTeX),
        kernel: Some(satex::plugins::Kernel::None),
        ..crate::support::config()
    };
    let calls = r"\l".repeat(200);
    let source = format!(
        r"\catcode`\{{=1 \catcode`\}}=2 \countdef\n=9 \n=\pdfelapsedtime
\def\i{{\ifnum\count1<\n \advance\count1 1 \expandafter\i\fi}}
\def\l{{\count1=0 \i\relax}}\def\hook{{\ifnum\n>9 \begingroup\fi{calls}}}\hook"
    );
    let analysis = Machine::analyze(&source, None, &cfg);
    assert!(analysis.facts.diagnostics.iter().any(|d| d.code == Code::UndecidedLoop), "no loop ran");
    assert!(analysis.loop_heads <= 8, "{} loop heads kept at once", analysis.loop_heads);
}

#[test]
fn alternating_heads_of_a_tail_loop_meet_again() {
    let mut cfg = satex::project::config::Config {
        engine: Some(satex::project::config::Engine::PdfTeX),
        kernel: Some(satex::plugins::Kernel::None),
        ..crate::support::config()
    };
    cfg.limits.steps = 2_000_000;
    let source = r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6 \countdef\n=9 \n=\pdfelapsedtime
\def\first#1#2{#1}\def\second#1#2{#2}
\def\ifdimpos#1{\ifdim#1>0pt \expandafter\first\else\expandafter\second\fi}
\def\ifnumpos#1{\ifnum#1>0 \expandafter\first\else\expandafter\second\fi}
\def\u{\ifdimpos\lastskip{\unskip\u}{\ifnumpos\lastpenalty{\unpenalty\u}{}}}
\indent x\hskip\n sp\penalty\n\hskip\n sp\penalty\n\hskip\n sp\penalty\n\u.";
    let analysis = Machine::analyze(source, None, &cfg);
    let codes: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(!codes.contains(&"limit-reached") && !codes.contains(&"budget-exhausted"), "{codes:?}");
    assert!(analysis.steps < LOOP_STEPS, "{} steps", analysis.steps);
}

#[test]
fn csname_arms_ending_apart_keep_their_input() {
    for arms in [r"\expandafter\p\else\expandafter\q", r"\expandafter\q\else\expandafter\p"] {
        let analysis = analyze(&format!(
            r"\def\p{{\endcsname}}\def\q#1{{\endcsname}}
              \def\x{{\ifnum\pdfuniformdeviate2=0 {arms}\fi}}
              \csname n\x\def\gotA{{}}\def\gotB{{}}"
        ));
        let defined = names(&analysis);
        for name in ["gotA", "gotB"] {
            assert!(defined.contains(&name.to_string()), "{arms}: {name}: {defined:?}");
        }
    }
}

#[test]
fn an_argument_over_joined_text_leaves_no_open_conditional() {
    let analysis = analyze(
        r"\edef\r{\ifnum\pdfuniformdeviate2=0 0\else 00\fi}
          \def\digit#1.#2\end{\def\got{#1}}
          \def\run{\ifnum1=1 \expandafter\digit\r C\end\def\inside{}\fi\def\after{}}
          \run",
    );
    let defined = names(&analysis);
    for name in ["got", "inside", "after"] {
        assert!(defined.contains(&name.to_string()), "{name}: {defined:?}");
    }
    assert!(!with_code(&analysis, "argument-ends-in-unknown").is_empty(), "{:?}", broken_gaps(&analysis));
}

fn defined_times(analysis: &Analysis, name: &str) -> usize {
    analysis.facts.defs.iter().filter(|d| analysis.interner.name(d.name) == name).count()
}

const PICK2: &str = r"\ifnum\pdfuniformdeviate2=0 ";

#[test]
fn if_and_ifcat_decide_typed_digits() {
    let analysis = analyze(
        r"\edef\a{\pdfuniformdeviate 100}
          \expandafter\ifcat\expandafter\noexpand\a 0\def\cat{}\else\def\nocat{}\fi
          \expandafter\if\a x\def\letter{}\else\def\noletter{}\fi
          \expandafter\if\a -\def\minus{}\else\def\nominus{}\fi",
    );
    let defined = names(&analysis);
    for (yes, no) in [("cat", "nocat"), ("noletter", "letter"), ("nominus", "minus")] {
        assert!(defined.contains(&yes.to_string()) && !defined.contains(&no.to_string()), "{yes}: {defined:?}");
    }
    assert!(with_code(&analysis, "undecided-condition").is_empty());
}

#[test]
fn noexpand_of_a_name_joined_to_a_character_tests_each_meaning() {
    let analysis = analyze(&format!(
        r"{PICK2}\let\x=a\else\let\x=\relax\fi
          \ifcat\noexpand\x a\def\cat{{}}\else\def\nocat{{}}\fi
          \if\noexpand\x a\def\same{{}}\else\def\notsame{{}}\fi"
    ));
    let defined = names(&analysis);
    for name in ["cat", "nocat", "same", "notsame"] {
        assert!(defined.contains(&name.to_string()), "{name}: {defined:?}");
    }
}

#[test]
fn a_name_joined_to_a_register_and_a_macro_scans_as_each_dimension() {
    let analysis = analyze(&format!(
        r"\baselineskip=12pt {PICK2}\let\h=\baselineskip\else\def\h{{2pt-1sp}}\fi
          \dimen5=\dimexpr 1pt+\h\relax
          \ifdim\dimen5>5pt \def\tall{{}}\else\def\short{{}}\fi"
    ));
    for code in ["illegal-unit", "missing-number"] {
        assert!(with_code(&analysis, code).is_empty(), "{code}: {:?}", with_code(&analysis, code));
    }
    let defined = names(&analysis);
    for name in ["tall", "short"] {
        assert!(defined.contains(&name.to_string()), "{name}: {defined:?}");
    }
}

#[test]
fn one_of_texts_that_agree_decide_the_test() {
    let analysis = analyze(&format!(
        r"\def\x{{}}\let\y=\x
          \edef\r{{{PICK2}a\else b\fi}}
          \expandafter\ifcat\expandafter\noexpand\r x\def\cat{{}}\else\def\nocat{{}}\fi
          \expandafter\if\r 0\def\zero{{}}\else\def\nozero{{}}\fi
          \edef\s{{{PICK2}\noexpand\x\else\noexpand\y\fi}}
          \expandafter\ifx\s\x\def\same{{}}\else\def\notsame{{}}\fi"
    ));
    let defined = names(&analysis);
    for (yes, no) in [("cat", "nocat"), ("nozero", "zero"), ("same", "notsame")] {
        assert!(defined.contains(&yes.to_string()) && !defined.contains(&no.to_string()), "{yes}: {defined:?}");
    }
    assert!(with_code(&analysis, "undecided-condition").is_empty());
}

#[test]
fn one_of_texts_that_disagree_split_per_answer() {
    let analysis = analyze(
        r"\edef\r{\ifnum\pdfuniformdeviate3=0 a\else\ifnum\pdfuniformdeviate2=0 b\else 1\fi\fi}
          \expandafter\ifcat\expandafter\noexpand\r x\def\yes{}\else\def\no{}\fi
          \expandafter\if\r b\def\isb{}\else\def\notb{}\fi",
    );
    for name in ["yes", "no", "isb", "notb"] {
        assert_eq!(defined_times(&analysis, name), 1, "{name}: {:?}", names(&analysis));
    }
    assert!(with_code(&analysis, "undecided-condition").is_empty());
}

#[test]
fn one_of_text_that_may_be_empty_is_undecided() {
    let analysis = analyze(&format!(
        r"\edef\r{{{PICK2}a\fi}}\expandafter\ifcat\expandafter\noexpand\r x\def\yes{{}}\else\def\no{{}}\fi"
    ));
    let defined = names(&analysis);
    assert!(defined.contains(&"yes".to_string()) && defined.contains(&"no".to_string()), "{defined:?}");
}

#[test]
fn delimited_scan_over_one_of_where_some_texts_hold_the_delimiter() {
    let analysis = analyze(&format!(
        r"\edef\r{{{PICK2}a.b\else c\fi}}
          \def\get#1.#2\end{{\expandafter\def\csname got#1/#2\endcsname{{}}}}\expandafter\get\r.\end"
    ));
    let defined = names(&analysis);
    assert!(defined.contains(&"gota/b.".to_string()) && defined.contains(&"gotc/".to_string()), "{defined:?}");
}

const UNKNOWN_DIMS: &str =
    r"\setbox0\hbox to\pdfnormaldeviate sp{}\dimen1=\wd0 \setbox2\hbox to\pdfnormaldeviate sp{}\dimen3=\wd2 ";

#[test]
fn data_only_arms_join_at_fi_into_an_interval() {
    let analysis = analyze(&format!(
        r"{UNKNOWN_DIMS}\def\run{{\ifdim\dimen1>5pt \dimen2=1pt \else \dimen2=3pt \fi
          \ifdim\dimen3>5pt \count1=1 \else \count1=2 \fi
          \ifdim\dimen2<4pt \def\below{{}}\else\def\above{{}}\fi
          \ifdim\dimen2>2pt \def\big{{}}\fi \ifdim\dimen2<2pt \def\small{{}}\fi}}\run"
    ));
    let defined = names(&analysis);
    assert!(analysis.peak_paths <= 2, "{} paths", analysis.peak_paths);
    assert!(defined.contains(&"below".to_string()) && !defined.contains(&"above".to_string()), "{defined:?}");
    assert!(defined.contains(&"big".to_string()) && defined.contains(&"small".to_string()), "{defined:?}");
}

#[test]
fn arms_defining_a_macro_differently_join_into_a_meaning_set() {
    let analysis = analyze(&format!(
        r"{UNKNOWN_DIMS}\def\a{{a}}\def\b{{b}}
          \def\run{{\ifdim\dimen1>5pt \def\x{{a}}\else \def\x{{b}}\fi
          \ifdim\dimen3>5pt \count1=1 \else \count1=2 \fi
          \ifx\x\a \def\isa{{}}\fi \ifx\x\b \def\isb{{}}\fi}}\run"
    ));
    let defined = names(&analysis);
    assert!(analysis.peak_paths <= 2, "{} paths", analysis.peak_paths);
    assert!(defined.contains(&"isa".to_string()) && defined.contains(&"isb".to_string()), "{defined:?}");
}

#[test]
fn a_macro_one_arm_defines_is_maybe_defined_after_fi() {
    let analysis = analyze(&format!(
        r"{UNKNOWN_DIMS}\def\run{{\ifdim\dimen1>5pt \def\y{{}}\fi
          \ifdim\dimen3>5pt \count1=1 \else \count1=2 \fi
          \ifdefined\y \def\has{{}}\else\def\hasnot{{}}\fi}}\run"
    ));
    let defined = names(&analysis);
    assert!(analysis.peak_paths <= 2, "{} paths", analysis.peak_paths);
    assert!(defined.contains(&"has".to_string()) && defined.contains(&"hasnot".to_string()), "{defined:?}");
}

#[test]
fn a_straddling_test_splits_the_interval() {
    let analysis = analyze(&format!(
        r"{UNKNOWN_DIMS}\ifdim\dimen1<0pt \dimen1=0pt \fi \ifdim\dimen1>345pt \dimen1=345pt \fi
          \ifdim\dimen1>100pt \ifdim\dimen1>99pt \def\hi{{}}\else\def\nohi{{}}\fi
          \else \ifdim\dimen1>100pt \def\lo{{}}\else\def\nolo{{}}\fi\fi
          \ifdim\dimen1>345pt \def\over{{}}\fi"
    ));
    let defined = names(&analysis);
    assert!(defined.contains(&"hi".to_string()) && !defined.contains(&"nohi".to_string()), "{defined:?}");
    assert!(defined.contains(&"nolo".to_string()) && !defined.contains(&"lo".to_string()), "{defined:?}");
    assert!(!defined.contains(&"over".to_string()), "{defined:?}");
}

#[test]
fn a_recursive_undecided_conditional_terminates() {
    let analysis = analyze(&format!(
        r"{UNKNOWN_DIMS}\count1=0
          \def\r{{\advance\count1 1 \ifdim\dimen1>\count1 pt \ifnum\count1<30 \expandafter\expandafter\expandafter\r\fi\fi}}\r
          \def\done{{}}"
    ));
    assert!(names(&analysis).contains(&"done".to_string()), "{:?}", names(&analysis));
    assert!(!analysis.exhausted);
}

#[test]
fn fifty_sequential_bbox_updates_stay_two_paths() {
    let mut body = String::new();
    for i in 0..50 {
        body.push_str(&format!(
            r"\dimen5={i}pt \advance\dimen5 by \dimen1 \ifdim\dimen5>\dimen7 \global\dimen7=\dimen5\fi "
        ));
    }
    let analysis = analyze(&format!(r"{UNKNOWN_DIMS}\dimen7=0pt \def\update{{{body}}}\update \def\done{{}}"));
    assert!(names(&analysis).contains(&"done".to_string()), "{:?}", names(&analysis));
    assert!(analysis.peak_paths <= 2, "{} paths", analysis.peak_paths);
}

#[test]
fn arms_with_different_catcodes_join_at_their_fi() {
    let mut body = String::new();
    for i in 0..12 {
        body.push_str(&format!(r"\ifdim\dimen1>{i}pt \catcode`\~=13 \fi "));
    }
    let analysis = analyze(&format!(r"{UNKNOWN_DIMS}\def\update{{{body}}}\update \def\done{{}}"));
    assert!(names(&analysis).contains(&"done".to_string()), "{:?}", names(&analysis));
    assert!(analysis.peak_paths <= 2, "{} paths", analysis.peak_paths);
}

#[test]
fn disjoint_intervals_join_to_an_interval_set() {
    let source = format!(
        r"{UNKNOWN_DIMS}\ifdim\dimen1<0pt \dimen1=0pt\fi \ifdim\dimen1>10pt \dimen1=10pt\fi
          \dimen2=\dimen1 \ifdim\dimen3>5pt \advance\dimen2 by 100pt \fi
          \ifdim\dimen2>50pt \def\big{{}}\else\def\small{{}}\fi
          \ifdim\dimen2>20pt \ifdim\dimen2<90pt \def\middle{{}}\fi\fi
          \ifdim\dimen2<120pt \def\below{{}}\else\def\above{{}}\fi"
    );
    let analysis = analyze(&source);
    let defined = names(&analysis);
    assert!(defined.contains(&"big".to_string()) && defined.contains(&"small".to_string()), "{defined:?}");
    assert!(!defined.contains(&"middle".to_string()), "{defined:?}");
    assert!(defined.contains(&"below".to_string()) && !defined.contains(&"above".to_string()), "{defined:?}");
    // One member keeps only the hull, which holds values between them.
    let mut cfg = satex::project::config::Config { arm_joins: true, ..crate::support::bare() };
    cfg.limits.interval_set = 1;
    let hull = Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg);
    assert!(names(&hull).contains(&"middle".to_string()), "{:?}", names(&hull));
}

#[test]
fn a_walk_over_joined_digits_meets_its_marker() {
    let analysis = crate::support::analyze_kernel(
        "\\newcount\\c \\newcount\\k \\k=\\pdfuniformdeviate 1000 \\let\\foo\\empty
\\loop\\ifnum\\k>0 \\edef\\foo{\\the\\k\\foo}\\divide\\k by 16 \\repeat
\\def\\walk#1{\\ifx\\stop#1\\expandafter\\relax\\else\\advance\\c-1 \\expandafter\\walk\\fi}
\\def\\stop{\\BADSTOP}
\\expandafter\\walk\\foo\\stop",
    );
    let bad = crate::support::diagnosed(&analysis, "undefined-control-sequence");
    assert!(!bad.iter().any(|m| m.contains("BADSTOP")), "{bad:?}");
}

#[test]
fn a_widened_arm_reads_its_arguments_past_the_fi() {
    let mut cfg = crate::support::bare();
    cfg.limits.choices = 0;
    let source = r"\long\def\firstoftwo#1#2{#1}\long\def\secondoftwo#1#2{#2}
\def\test{\ifodd\pdfuniformdeviate2 \relax\fi\ifodd\pdfuniformdeviate2 \expandafter\firstoftwo\else\expandafter\secondoftwo\fi{\gdef\a{1}}{\gdef\a{2}}}
\iftrue\test\fi
\gdef\after{}";
    let analysis = Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg);
    assert!(!with_code(&analysis, "undecided-condition").is_empty(), "the conditional was not widened");
    let a = body(&analysis, "a");
    assert!(!["1", "2"].contains(&a.as_str()), "an argument ran as code after the \\fi: \\a is {a}");
    assert!(names(&analysis).contains(&"after".to_string()));
    assert!(with_code(&analysis, "extra-fi").is_empty(), "{:?}", with_code(&analysis, "extra-fi"));
}

#[test]
fn vertical_glue_in_a_joined_mode_reads_its_glue() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex(
        r"\documentclass{article}
\makeatletter
\def\maybe{\ifodd\pdfuniformdeviate 2 \leavevmode\fi}
\begin{document}
\vbox{\maybe\vskip\z@}
\end{document}",
    );
    assert!(with_code(&analysis, "missing-number").is_empty(), "{:?}", with_code(&analysis, "missing-number"));
}

#[test]
fn a_printed_glue_is_read_back_whole() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex(
        r"\documentclass{article}
\makeatletter
\begin{document}
\par\skip@=-\lastskip
\edef\x{\vskip\the\skip@\relax}\x
\ifhmode\gdef\Horizontal{}\fi
\end{document}",
    );
    assert!(!names(&analysis).contains(&"Horizontal".to_string()), "part of the glue was typeset");
}

fn analyze_files(source: &str) -> Analysis {
    let mut cfg = satex::project::config::Config { arm_joins: true, ..crate::support::bare() };
    cfg.load.inputs = true;
    Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg)
}

fn two_texts(name: &str, short_first: bool) -> String {
    let (short, long) =
        (r"\immediate\write1{\gdef\noexpand\a{}}", r"\immediate\write1{\gdef\noexpand\b{}\gdef\noexpand\c{}}");
    let (x, y) = if short_first { (short, long) } else { (long, short) };
    format!(
        r"\def\run{{\immediate\openout1={name} \ifnum\pdfuniformdeviate2=0 {x}\else {y}\fi \immediate\closeout1 }}\run "
    )
}

const TWO_TESTS: &str = r"\def\run{\ifnum\pdfuniformdeviate2=0 \count1=1 \else \count1=2 \fi
  \ifnum\pdfuniformdeviate2=0 \count2=1 \else \count2=2 \fi}\run \gdef\reached{}";

#[test]
fn paths_that_read_different_texts_of_a_file_join_after_it() {
    for short_first in [true, false] {
        let analysis =
            analyze_files(&format!(r"{}\input twotexts.tex {TWO_TESTS}", two_texts("twotexts.tex", short_first)));
        let defined = names(&analysis);
        let all = ["a", "b", "c", "reached"].iter().all(|n| defined.contains(&n.to_string()));
        assert!(all, "short first {short_first}: {defined:?}");
        assert!(analysis.peak_paths <= 2, "short first {short_first}: {} paths", analysis.peak_paths);
    }
}

fn read_loop(long: usize, long_first: bool, reader: &str) -> (String, Vec<String>) {
    let name = |n: usize| format!("line{}", char::from(b'a' + n as u8));
    let line = |n: usize| format!(r"\immediate\write1{{{}}}", name(n));
    let (short, long_text) = (line(0), (1..=long).map(line).collect::<String>());
    let (x, y) = if long_first { (&long_text, &short) } else { (&short, &long_text) };
    let write = format!(
        r"\def\run{{\immediate\openout1=lines.tex \ifnum\pdfuniformdeviate2=0 {x}\else {y}\fi \immediate\closeout1 }}\run "
    );
    let read = format!(
        r"\openin1=lines.tex \endlinechar=-1 \def\next{{\ifeof1 \else \{reader}1 to\l
          \expandafter\gdef\csname\l\endcsname{{}}\expandafter\next\fi}}\next \closein1 \endlinechar=13 "
    );
    (format!("{write}{read}{TWO_TESTS}"), (0..=long).map(name).collect())
}

#[test]
fn a_read_loop_over_a_file_of_two_lengths_ends_on_both_paths() {
    for (long, long_first, reader) in
        [(3, false, "read"), (3, true, "read"), (3, false, "readline"), (6, false, "read")]
    {
        let (source, lines) = read_loop(long, long_first, reader);
        let analysis = analyze_files(&source);
        let defined = names(&analysis);
        let case = format!("{long} lines, long first {long_first}, {reader}");
        assert!(
            lines.iter().chain([&"reached".to_string()]).all(|n| defined.contains(n)),
            "{case}: {defined:?} {:?}",
            analysis.facts.diagnostics.iter().map(|d| format!("{} {}", d.code, d.message)).collect::<Vec<_>>()
        );
        assert!(
            with_code(&analysis, "terminal-read").is_empty(),
            "{case}: {:?}",
            with_code(&analysis, "terminal-read")
        );
        assert!(analysis.peak_paths <= 2, "{case}: {} paths", analysis.peak_paths);
    }
}

#[test]
fn a_stream_read_past_its_end_on_one_path_is_at_end_there_only() {
    let (source, _) = read_loop(2, false, "read");
    let write = &source[..source.find(r"\openin").expect("the read")];
    let read = r"\openin1=lines.tex \read1 to\l \read1 to\l \ifeof1 \gdef\ended{} \else \gdef\open{} \fi";
    let analysis = analyze_files(&format!("{write}{read}"));
    let defined = names(&analysis);
    assert!(["ended", "open"].iter().all(|n| defined.contains(&n.to_string())), "{defined:?}");
    assert!(with_code(&analysis, "terminal-read").is_empty(), "{:?}", with_code(&analysis, "terminal-read"));
}

#[test]
fn a_read_loop_flag_stays_with_its_stream_place() {
    for lines in [2, 6] {
        let write = (0..lines).map(|n| format!(r"\immediate\write1{{l{n}}}")).collect::<String>();
        let source = format!(
            r"\immediate\openout1=flag.tex {write}\immediate\closeout1 \nonstopmode \openin1=flag.tex
              \def\body{{\read1 to\l \let\go\body \ifnum\pdfuniformdeviate2=0 \let\go\relax\fi
                \ifeof1 \let\go\relax\fi \go}}
              \def\readto{{\ifeof1 \else \expandafter\body\fi}}\readto \readto \gdef\reached{{}}"
        );
        let analysis = analyze_files(&source);
        let certain: Vec<_> = analysis
            .facts
            .diagnostics
            .iter()
            .filter(|d| d.code == Code::TerminalReadFatal && d.severity == satex::analysis::facts::Severity::Warning)
            .collect();
        assert!(certain.is_empty(), "{lines} lines: {:?}", with_code(&analysis, "terminal-read-fatal"));
        assert!(names(&analysis).contains(&"reached".to_string()), "{lines} lines: {:?}", names(&analysis));
    }
}

#[test]
fn a_written_unknown_line_reads_back_typed() {
    let write = r"\count3=\pdfuniformdeviate 100 \immediate\openout1=unknown.tex
      \immediate\write1{\noexpand\count4=\the\count3 \relax}\immediate\closeout1 ";
    let read = r"\openin1=unknown.tex \def\next{\ifeof1 \else \read1 to\l \l \expandafter\next\fi}\next \closein1
      \ifnum\count4<100 \gdef\fits{}\fi \count4=-1 \input unknown.tex \ifnum\count4>-1 \gdef\again{}\fi";
    let analysis = analyze_files(&format!("{write}{read}"));
    let defined = names(&analysis);
    assert!(defined.contains(&"fits".to_string()) && defined.contains(&"again".to_string()), "{defined:?}");
    assert!(with_code(&analysis, "missing-number").is_empty(), "{:?}", with_code(&analysis, "missing-number"));
}

#[test]
fn a_word_set_on_one_path_and_ended_on_the_other_keeps_its_width() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex(
        r"\documentclass{article}
\begin{document}
\setbox2\hbox{2.}
\setbox0\hbox{\ifodd\pdfrandomseed 2\else 3\relax\fi.}
\ifdim\wd0=\wd2 \gdef\Same{}\else\gdef\Apart{}\fi
\end{document}",
    );
    let names = names(&analysis);
    assert!(names.contains(&"Same".to_string()) && !names.contains(&"Apart".to_string()), "{names:?}");
}

#[test]
fn an_unknown_letter_of_a_joined_text_is_set_with_an_unknown_width() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex(
        r"\documentclass{article}
\begin{document}
\edef\x{\ifcase\pdfuniformdeviate 3 A\or b\else C\fi}
\setbox2\hbox{\x\ifnum\spacefactor<1000 \gdef\Capital{}\else\gdef\Small{}\fi}
\ifdim\wd2>1pt \gdef\Wide{}\fi
\end{document}",
    );
    let names = names(&analysis);
    let missed: Vec<_> = ["Wide", "Capital", "Small"].into_iter().filter(|n| !names.contains(&n.to_string())).collect();
    assert!(missed.is_empty(), "{missed:?}");
}

/// `AV` kerns (14.17pt) and `B\relax V` does not (14.58pt).
#[test]
fn a_settled_word_keeps_the_kern_it_may_get() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex(
        r"\documentclass{article}
\begin{document}
\setbox0\hbox{\ifodd\pdfrandomseed A\else B\relax\fi V}
\ifdim\wd0<14.2pt \gdef\Kerned{}\fi
\ifdim\wd0>14.5pt \gdef\Plain{}\fi
\end{document}",
    );
    let names = names(&analysis);
    assert!(names.contains(&"Kerned".to_string()) && names.contains(&"Plain".to_string()), "{names:?}");
}

/// `fi` is one 5.56pt ligature, narrower than `f` and `i` side by side.
#[test]
fn a_word_that_may_ligature_is_not_settled() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex(
        r"\documentclass{article}
\begin{document}
\setbox0\hbox{\ifodd\pdfrandomseed f\else x\relax\fi i}
\ifdim\wd0<5.6pt \gdef\Ligature{}\fi
\ifdim\wd0>8pt \gdef\Wide{}\fi
\end{document}",
    );
    let names = names(&analysis);
    assert!(names.contains(&"Ligature".to_string()) && names.contains(&"Wide".to_string()), "{names:?}");
}

#[test]
fn a_name_read_from_a_family_keeps_the_meanings_it_was_given() {
    let analysis = analyze(
        r"\count255=\pdfuniformdeviate 100000 \relax
          \expandafter\let\csname probe@\romannumeral\count255\endcsname\iftrue
          \expandafter\let\expandafter\probeif\csname probe@\romannumeral\count255\endcsname
          \probeif \def\inarm{}\fi",
    );
    assert!(with_code(&analysis, "unknown-text-run").is_empty(), "{:?}", with_code(&analysis, "unknown-text-run"));
    assert!(names(&analysis).contains(&"inarm".to_string()));
}

#[test]
fn a_call_by_an_unknown_name_ends_with_the_list_it_stands_in() {
    let analysis = analyze(
        r"\expandafter\def\csname fami\endcsname#1{}
          \expandafter\def\csname famii\endcsname#1#2#3{}
          \count255=\pdfuniformdeviate 100000 \relax
          \edef\call{\expandafter\noexpand\csname fam\romannumeral\count255\endcsname{x}}
          \call\def\after{}\relax",
    );
    assert_eq!(crate::support::presence(&analysis, "after"), "1");
}

#[test]
fn lists_of_names_through_an_undecided_loop_keep_their_names() {
    let analysis = analyze(
        r"\chardef\bA=1 \chardef\bB=2 \def\F{}\let\elt\relax
          \def\loop{\ifnum\pdfuniformdeviate2=0
            \ifnum\pdfuniformdeviate2=0 \xdef\F{\F\elt\bA}\else\xdef\F{\F\elt\bB}\fi
            \expandafter\loop\fi}\loop
          \def\elt#1{\global\let\got#1}\F",
    );
    assert!(with_code(&analysis, "unknown-text-run").is_empty(), "{:?}", with_code(&analysis, "unknown-text-run"));
    assert!(crate::support::maybe_defined(&analysis, "got"));
}

#[test]
fn a_definition_through_a_list_of_names_may_define_each_name() {
    let analysis = analyze(
        r"\chardef\bA=1 \chardef\bB=2 \def\F{}\let\elt\relax
          \def\loop{\ifnum\pdfuniformdeviate2=0
            \ifnum\pdfuniformdeviate2=0 \xdef\F{\F\elt\bA}\else\xdef\F{\F\elt\bB}\fi
            \expandafter\loop\fi}\loop
          \expandafter\def\F{x}\def\X{x}\ifx\elt\X\def\hit{}\fi",
    );
    assert!(crate::support::maybe_defined(&analysis, "hit"), "\\elt may now mean x");
}

#[test]
fn a_loop_of_two_heads_met_in_turns_ends_in_its_summary() {
    let analysis = analyze(
        r"\def\A{}\def\loop{\ifnum\pdfuniformdeviate2=0
            \ifnum\pdfuniformdeviate2=0 \xdef\A{\A\relax}\else\xdef\A{\A\par}\fi
            \expandafter\loop\fi}\loop",
    );
    for code in ["site-forks-widened", "undecided-condition", "joined-code-may-define"] {
        assert!(with_code(&analysis, code).is_empty(), "{:?}", with_code(&analysis, code));
    }
}

#[test]
fn a_call_met_again_in_a_replayed_copy_of_its_text_is_not_a_pass() {
    let analysis = analyze(
        r"\dimendef\mx=1
          \def\upd#1{\ifdim#1>\mx \global\mx=#1\relax\fi}
          \def\run#1{#1}
          \def\body{\run{\global\mx=\pdfuniformdeviate 19660800sp \upd{1pt}x\upd{2pt}y\upd{3pt}z}}
          \count1=0
          \def\iterate{\advance\count1 1 \body\ifnum\count1<3 \expandafter\iterate\fi}\iterate
          \ifdim\mx<3pt \def\Bad{}\else\def\Good{}\fi",
    );
    assert!(with_code(&analysis, "recursion-widened").is_empty(), "{:?}", with_code(&analysis, "recursion-widened"));
    assert!(crate::support::defined(&analysis, "Good"));
    assert!(!crate::support::maybe_defined(&analysis, "Bad"));
}

#[test]
fn paired_lists_copied_together_keep_their_pairing() {
    let analysis = analyze(
        r"\chardef\bA=1 \def\T{}\def\D{\elt\bA}
          \ifnum\pdfuniformdeviate2=0 \def\T{\elt\bA}\def\D{}\fi
          \let\elt\relax \xdef\F{\T\D}",
    );
    assert_eq!(crate::support::last_body(&analysis, "F"), r"\elt \bA ");
}

#[test]
fn a_marker_one_arm_defines_is_not_surely_defined() {
    let analysis = analyze(r"\ifnum\pdfuniformdeviate2=0 \gdef\reached{}\fi");
    assert!(!crate::support::defined(&analysis, "reached") && !crate::support::undefined(&analysis, "reached"));
}

#[test]
fn an_error_after_a_split_of_joined_lists_is_not_certain() {
    let dir = crate::support::scratch_dir(
        crate::support::tmp_root().join(format!("satex-joined-error-{}", std::process::id())),
    );
    let tree = crate::support::mini_texmf(&dir);
    std::fs::write(
        tree.join("tex/latex/demo/lists.sty"),
        "\\chardef\\bA=1 \\def\\T{}\\def\\D{\\elt\\bA}\n\
         \\ifnum\\pdfuniformdeviate2=0 \\def\\T{\\elt\\bA}\\def\\D{}\\fi\n\
         \\let\\elt\\relax \\xdef\\F{\\T\\D}\\def\\one{\\elt\\bA}\n\
         \\ifx\\F\\one\\else\\errmessage{lost}\\fi\n",
    )
    .expect("lists.sty");
    let source = "\\usepackage{lists}\n";
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).expect("doc.tex");
    let analysis = Machine::analyze(source, Some(&path), &crate::support::mini_config(&tree, &dir.join("cache")));
    let certain: Vec<_> = analysis.facts.raised.iter().filter(|r| r.certain).map(|r| r.text.clone()).collect();
    assert!(certain.is_empty(), "{certain:?}");
}

#[test]
fn a_loop_defines_late_what_its_first_passes_do_not() {
    let a = analyze(
        "\\def\\loop#1\\repeat{\\def\\body{#1}\\iterate}\
         \\def\\iterate{\\body\\let\\next\\iterate\\else\\let\\next\\relax\\fi\\next}\
         \\count1=0 \\loop\\advance\\count1 1 \\ifnum\\count1>3 \\gdef\\late{}\\fi\
         \\ifnum\\count1<\\pdfuniformdeviate100 \\repeat",
    );
    assert!(crate::support::maybe_defined(&a, "late"), "\\late is never defined after the loop");
}

#[test]
fn a_family_given_a_text_per_record_keeps_the_paths_few() {
    let peak = |records: usize| {
        let name = r"\csname rec@\romannumeral\count255\endcsname";
        let mut source = String::from(r"\long\def\addto#1#2{\toks0\expandafter{#1#2}\xdef#1{\the\toks0}}");
        for r in 0..records {
            source += &format!("\\count255=\\pdfuniformdeviate 100000 \\expandafter\\addto{name}{{\\def\\r{{{r}}}}}\n");
        }
        source += &format!("{name}{name}");
        analyze(&source).peak_paths
    };
    let (few, many) = (peak(2), peak(6));
    assert!(many <= few, "{many} paths with 6 records, {few} with 2");
}

#[test]
fn a_mode_split_after_a_joined_fi_is_no_loop() {
    let a = analyze(
        r"\setbox1\hbox{\vrule height 8pt depth 3pt width 0pt}\def\strut{\relax\ifmmode\copy1\else\unhcopy1\fi}
          \everypar{\relax}
          \setbox0\vbox{\ifnum\pdfuniformdeviate2=0 x\fi
            \strut\ignorespaces a\par\strut\ignorespaces b\par\strut\ignorespaces c\par\gdef\inbox{}}\gdef\after{}",
    );
    assert!(with_code(&a, "recursion-widened").is_empty(), "{:?}", with_code(&a, "recursion-widened"));
    assert!(crate::support::defined(&a, "inbox") && crate::support::defined(&a, "after"));
}

#[test]
fn copies_of_a_typed_number_are_one_text() {
    let analysis = analyze(
        r"\pdfsavepos\count1=\pdflastypos \ifnum\count1<4 \count1=4 \fi
          \edef\x{\the\count1}\edef\a{\x x}\edef\b{\x x}
          \ifx\a\b \gdef\same{}\else \gdef\differ{}\fi
          \edef\c{\the\count1}\count1=\pdflastxpos \ifnum\count1<4 \count1=4 \fi \edef\d{\the\count1}
          \ifx\c\d \gdef\mayequal{}\else \gdef\maydiffer{}\fi",
    );
    let names = names(&analysis);
    assert!(names.contains(&"same".to_string()), "{names:?}");
    assert!(!names.contains(&"differ".to_string()), "{names:?}");
    assert!(names.contains(&"mayequal".to_string()) && names.contains(&"maydiffer".to_string()), "{names:?}");
}

#[test]
fn digits_of_any_length_part_into_few_lengths_above_any_small_bound() {
    let analysis = analyze(
        r"\pdfsavepos\count1=\pdflastypos \ifnum\count1<4 \count1=4 \fi
          \edef\x{\the\count1}\def\f#1#2\end{\gdef\got{#1}\gdef\rest{#2}}\expandafter\f\x\end",
    );
    assert!(with_code(&analysis, "digits-read-as-one-token").is_empty());
    let lengths = usize::from(analysis.settings.limits.digit_lengths);
    assert!(analysis.peak_paths <= lengths, "{} paths", analysis.peak_paths);
    let negative = analyze(
        r"\pdfsavepos\count1=\pdflastypos \ifnum\count1>0 \count1=0 \fi
          \edef\x{\the\count1}\def\f#1#2\end{\gdef\got{#1}\gdef\rest{#2}}\expandafter\f\x\end",
    );
    let signs = ["-", "0"].len();
    assert!(negative.peak_paths <= signs, "{} paths", negative.peak_paths);
}

#[test]
fn the_rest_of_a_number_of_open_length_has_no_known_width() {
    let analysis = analyze(
        r"\pdfsavepos\count1=\pdflastypos \ifnum\count1<4 \count1=4 \fi \edef\x{\the\count1}
          \def\f#1#2\end{\count2=#1#2\relax \ifnum\count2=4 \gdef\four{}\fi}\expandafter\f\x\end",
    );
    assert!(crate::support::maybe_defined(&analysis, "four"), "{:?}", with_code(&analysis, "raised-error"));
}

#[test]
fn no_double_dash_starts_in_a_printed_number() {
    let args = |delimiter: &str| {
        analyze(&format!(
            r"\pdfsavepos\count1=\pdflastypos \ifnum\count1>0 \count1=0 \fi \edef\x{{\the\count1}}
              \def\f#1{delimiter}#2\end{{\gdef\one{{#1}}\gdef\two{{#2}}}}\expandafter\f\x{delimiter}\end"
        ))
    };
    assert_eq!(body(&args("--"), "two"), "");
    assert_ne!(body(&args("-"), "two"), "");
}

#[test]
fn the_of_a_constant_of_unknown_value_prints_digits() {
    let analysis = analyze(
        r"\chardef\y=\pdfuniformdeviate 100 \edef\s{[\the\y]}
          \ifnum\pdfuniformdeviate 2=0 \global\mathchardef\z=5 \else \global\countdef\z=300 \z=7 \fi
          \edef\t{[\the\z]}\count1=\the\z\relax",
    );
    for name in ["s", "t"] {
        assert_ne!(crate::support::last_body(&analysis, name), "[]", "{name}");
    }
    assert!(with_code(&analysis, "missing-number").is_empty(), "{:?}", with_code(&analysis, "missing-number"));
}

/// With category 11 `\end{document}` ends the job, else TeX stops with "no legal \end found", so the missing end is
/// only possible.
#[test]
fn a_joined_catcode_does_not_make_the_missing_end_certain() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\nx\n\\ifnum\\pdfuniformdeviate2=0 \\catcode`\\d=12 \\fi\n\\end{document}\n";
    let findings = satex::linter::lint(&crate::support::analyze_latex(source));
    let wrong: Vec<_> = findings
        .iter()
        .filter(|f| f.get("code").and_then(|c| c.as_str()) == Some("missing-end"))
        .filter(|f| f.get("severity").and_then(|s| s.as_str()) == Some("error"))
        .collect();
    assert!(wrong.is_empty(), "one arm reaches \\end{{document}}: {wrong:?}");
}

fn certain_errors(analysis: &Analysis) -> Vec<String> {
    let errors = satex::linter::lint(analysis).into_iter().filter(|r| r["severity"] == "error");
    errors.map(|r| format!("{}: {}", r["code"], r["message"])).collect()
}

#[test]
fn an_arm_no_run_takes_raises_no_certain_error() {
    if !installed() {
        return;
    }
    let pairs = crate::support::config().limits.join_arms.ilog2() as usize + 1;
    let names: Vec<char> = ('a'..='z').take(pairs).collect();
    for bad in [r"\undefinedcommand", r"\setlength{\parindent}{}"] {
        let mut source = String::from("\\documentclass{article}\n\\begin{document}\n");
        for n in &names {
            source += &format!(
                "\\ifnum\\pdfuniformdeviate 2=0 \\def\\x{n}{{1}}\\def\\y{n}{{1}}\\else\\def\\x{n}{{2}}\\def\\y{n}{{2}}\\fi\nText.\n\n"
            );
        }
        for n in &names {
            source += &format!("\\ifnum\\x{n}=\\y{n} \\else {bad} \\fi\n");
        }
        source += "\\end{document}\n";
        let analysis = analyze_latex(&source);
        assert_eq!(certain_errors(&analysis), Vec::<String>::new(), "{bad}");
    }
}

#[test]
fn an_error_on_an_arm_is_possible_and_one_after_it_certain() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex(
        r"\documentclass{article}
\begin{document}
\count1=\pdfuniformdeviate 2 \count2=\count1
\ifnum\count1=\count2 \else \setlength{\parindent}{} \fi
Text.

\ifnum\pdfuniformdeviate 2=0 \def\b{1}\else\def\b{2}\fi
Text.

\ifnum\b=1 \setlength{\parskip}{}\undefinedcommand \fi
Text.

\errmessage{Always}
\end{document}",
    );
    let errors = certain_errors(&analysis);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("Always"), "{errors:?}");
    let raised = &analysis.facts.raised;
    assert!(raised.iter().any(|r| r.text.starts_with("Missing number") && !r.certain), "no possible error raised");
}

#[test]
fn the_texts_of_a_joined_macro_keep_their_order_after_tokens_tex_ignores() {
    let order = |relaxes: usize| {
        let a = analyze(&format!(
            "{}\\count1=\\pdfuniformdeviate 2 \\count2=\\pdfuniformdeviate 1000 \\count3=\\pdfuniformdeviate 1000 \\edef\\t{{\\ifcase\\count1 x\\the\\count2 \\or \\the\\count3 y\\fi}}",
            "\\relax".repeat(relaxes)
        ));
        (a.facts.defs.iter())
            .filter(|d| a.interner.name(d.name) == "t")
            .flat_map(|d| crate::support::site_bodies(&a, d))
            .map(|t| t.chars().take(1).collect())
            .collect::<Vec<String>>()
    };
    let plain = order(0);
    assert_eq!(plain.len(), 2, "{plain:?}");
    for relaxes in 1..=12 {
        assert_eq!(plain, order(relaxes), "{relaxes} `\\relax` before change the order");
    }
}

#[test]
fn a_site_run_again_after_the_paths_joined_holds_its_last_text() {
    let texts = |body: &str| {
        let a = analyze(&format!("\\def\\set#1{{\\def\\t{{#1}}}}\\set{{a}}{body}"));
        let mut texts: Vec<String> = (a.facts.defs.iter())
            .filter(|d| a.interner.name(d.name) == "t")
            .flat_map(|d| crate::support::site_bodies(&a, d))
            .collect();
        texts.sort();
        texts
    };
    let fork = "\\ifnum\\pdfuniformdeviate 2=0 \\def\\u{1}\\else\\def\\u{2}\\fi ";
    assert_eq!(texts(&format!("{fork}\\set{{b}}\\set{{c}}")), ["c"]);
    assert_eq!(texts("\\ifnum\\pdfuniformdeviate 2=0 \\set{b}\\fi "), ["a", "b"]);
    assert_eq!(texts("\\ifnum\\pdfuniformdeviate 2=0 \\set{b}\\fi \\relax\\set{c}"), ["c"]);
}

#[test]
fn a_site_run_on_an_arm_after_a_load_holds_the_texts_it_held() {
    if !installed() {
        return;
    }
    let fork = "\\ifnum\\pdfuniformdeviate 2=0 ";
    let a = analyze_latex(&format!(
        "\\documentclass{{article}}\\def\\set#1{{\\def\\tx{{#1}}}}\n{fork}\\set{{a}}\\else\\set{{b}}\\fi\n\\usepackage{{ifthen}}\n{fork}\\set{{c}}\\fi\n\\begin{{document}}\\end{{document}}"
    ));
    let mut texts: Vec<String> = (a.facts.defs.iter())
        .filter(|d| a.interner.name(d.name) == "tx")
        .flat_map(|d| crate::support::site_bodies(&a, d))
        .collect();
    texts.sort();
    assert_eq!(texts, ["a", "b", "c"]);
}

#[test]
fn tokens_tex_ignores_before_a_date_comparison_do_not_change_the_rows() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-relax-lot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temporary directory");
    let eps = "%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 200 100\nnewpath 0 0 moveto 200 100 lineto stroke\nshowpage\n%%EOF\n";
    std::fs::write(dir.join("logo.eps"), eps).expect("logo.eps");
    std::fs::write(dir.join("logo-eps-converted-to.pdf"), "%PDF-1.4\n").expect("converted pdf");
    let rows = |relaxes: usize| {
        let pad = "\\relax".repeat(relaxes);
        let source = format!(
            "\\documentclass{{article}}\n\\usepackage{{graphicx}}\n\\begin{{document}}\n\
{pad}\\strut\\hfill\\includegraphics[width=73mm]{{logo}}\\hskip 1cm\\null\n\n\
{pad}\\includegraphics[width=\\textwidth]{{logo}}\n\\end{{document}}\n"
        );
        let path = dir.join("doc.tex");
        std::fs::write(&path, &source).expect("doc.tex");
        let analysis = Machine::analyze(&source, Some(&path), &crate::support::config());
        let mut rows: Vec<String> =
            analysis.facts.diagnostics.iter().map(|d| format!("{} {}", d.code, d.severity.as_str())).collect();
        rows.sort();
        rows
    };
    let plain = rows(0);
    for relaxes in 1..=16 {
        assert_eq!(plain, rows(relaxes), "{relaxes} `\\relax` before each command change the rows");
    }
}

#[test]
fn an_ifcase_of_letters_on_an_unknown_number_takes_no_path() {
    let analysis = analyze(r"\count1=\pdfuniformdeviate 3 \ifcase\count1 a\or b\or c\fi xyz\par");
    assert_eq!(analysis.forks, 0, "{:?}", broken_gaps(&analysis));
    let analysis = analyze(r"\edef\t{\ifcase\pdfuniformdeviate 3 a\or b\or c\fi}");
    assert_eq!(body(&analysis, "t").matches("one of:").count(), 1, "{}", body(&analysis, "t"));
}

fn letters_met(analysis_of: impl Fn(&str) -> Analysis, ifcase: &str) -> Vec<String> {
    let tests: String = "abcz".chars().map(|c| format!(r"\def\l{{{c}}}\ifx\t\l \def\may{c}{{}}\fi ")).collect();
    let analysis = analysis_of(&format!(r"\edef\t{{{ifcase}}}{tests}"));
    let defined = names(&analysis);
    "abcz".chars().map(|c| format!("may{c}")).filter(|n| defined.contains(n)).collect()
}

#[test]
fn an_ifcase_of_letters_past_its_last_or_takes_the_else_text() {
    let met = letters_met(analyze, r"\ifcase\pdfuniformdeviate 4 a\or b\else z\fi");
    assert_eq!(met, ["maya", "mayb", "mayz"]);
    let met = letters_met(analyze, r"\ifcase\pdfuniformdeviate 3 a\or b\or c\fi");
    assert_eq!(met, ["maya", "mayb", "mayc"]);
}

#[test]
fn an_ifcase_with_a_command_in_an_arm_still_runs_each_arm() {
    let analysis = analyze(r"\ifcase\pdfuniformdeviate 2 \def\gotA{}\or b\fi \par");
    assert!(names(&analysis).contains(&"gotA".to_string()), "{:?}", names(&analysis));
    assert!(analysis.forks > 0);
}

#[test]
fn a_test_on_an_ifcase_letter_is_decided_per_member() {
    let analysis = analyze(
        r"\edef\t{\ifcase\pdfuniformdeviate 3 a\or b\or c\fi}
          \def\b{b}\def\q{q}
          \ifx\t\b \def\mayB{}\fi \ifx\t\q \def\neverQ{}\fi",
    );
    let defined = names(&analysis);
    assert!(defined.contains(&"mayB".to_string()) && !defined.contains(&"neverQ".to_string()), "{defined:?}");
}

#[test]
fn letters_of_an_ifcase_are_typeset_in_a_paragraph_on_one_path() {
    let doc = r"\documentclass{article}\begin{document}\count1=\pdfuniformdeviate 3
C \ifcase\count1 a\or b\or c\fi D
\end{document}";
    assert_eq!(analyze_latex(doc).forks, 0);
}

/// One expansion leaves the conditional open (tex.web § 509), which l3int's `\exp_after:wN \exp_after:wN \if_case:w`
/// relies on.
#[test]
fn one_expansion_of_an_ifcase_of_letters_leaves_its_closer() {
    let analysis =
        analyze(r"\count1=\pdfuniformdeviate 2 \edef\x{\unexpanded\expandafter{\ifcase\count1 A\or B\fi}}\fi");
    let x = body(&analysis, "x");
    assert!(x.matches("one of:").count() == 1 && x.trim_end().ends_with("\\fi"), "{x}");
    assert_eq!(analysis.forks, 0, "{:?}", broken_gaps(&analysis));
}

#[test]
fn letters_of_an_ifcase_with_a_command_arm_keep_the_paragraph() {
    let doc = r"\documentclass{article}\begin{document}\count1=\pdfuniformdeviate 30
C \ifcase\count1 @\or a\or b\else \relax\fi D
\end{document}";
    assert_eq!(analyze_latex(doc).forks, 2);
}

/// An `&` ends a cell only where no brace of the cell is open (tex.web § 342), so the two arms read the same `&`
/// differently.
#[test]
fn arms_that_leave_another_brace_count_in_a_cell_end_it_each_their_own_way() {
    for arms in [r"\expandafter\x\else\expandafter\y", r"\expandafter\y\else\expandafter\x"] {
        let analysis = analyze(&format!(
            r"\catcode`\&=4 \def\x{{\iffalse{{\fi\ifnum0=`}}\fi}}\def\y{{}}\def\vv{{}}
              \def\look{{\ifx\next\vv \gdef\sawv{{}}\else\gdef\sawtab{{}}\fi}}
              \halign{{#\vv&[#]\cr
              x\ifnum\pdfuniformdeviate2=0 {arms}\fi \futurelet\next\look & b\cr}}"
        ));
        let defined = names(&analysis);
        assert!(["sawv", "sawtab"].iter().all(|n| defined.iter().any(|d| d == n)), "{arms}: {defined:?}");
    }
}

#[test]
fn the_last_name_built_on_either_arm_is_not_one_arms_name() {
    let cfg = satex::project::config::Config {
        arm_joins: true,
        engine: Some(satex::project::config::Engine::LuaTeX),
        ..crate::support::bare()
    };
    let analysis = Machine::analyze(
        &format!(
            r"{PRELUDE}\def\fa{{\gdef\gotA{{}}}}\def\fb{{\gdef\gotB{{}}}}
              \ifnum\uniformdeviate2=0 \ifcsname fa\endcsname\fi\else\ifcsname fb\endcsname\fi\fi
              \relax\lastnamedcs"
        ),
        None,
        &cfg,
    );
    let defined = names(&analysis);
    let (a, b) = (defined.contains(&"gotA".into()), defined.contains(&"gotB".into()));
    assert_eq!(a, b, "{defined:?}");
    assert!(a || !broken_gaps(&analysis).is_empty() || !analysis.facts.diagnostics.is_empty(), "{defined:?}");
}

#[test]
fn a_printed_sign_joins_with_the_number() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex(
        r"\documentclass{article}\begin{document}
          \count1=\pdfuniformdeviate 14 \advance\count1 1 \dimen0=-\count1 pt
          \count2=\pdfuniformdeviate 38 \advance\count2 -14 \dimen2=\count2 pt
          \ifodd\pdfuniformdeviate2 \edef\h{\noexpand\dimen5=\the\dimen0}\else\edef\h{\noexpand\dimen5=\the\dimen2}\fi
          \xdef\k{\meaning\h}
          \end{document}",
    );
    let text = body(&analysis, "k");
    // The hull of -14..-1 and -14..23 is one number, with no `-` before digits of 1..14.
    assert!(text.contains("digits:-14..23#") && !text.contains("digits:1..14#") && text.ends_with("pt"), "{text}");
}

#[test]
fn pgfmath_reads_a_typed_signed_number_without_errors() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex(
        r"\documentclass{article}\usepackage{tikz}\begin{document}
          \count1=\pdfuniformdeviate 14 \advance\count1 1 \dimen0=-\count1 pt \advance\dimen0 -.3pt
          \count2=\pdfuniformdeviate 38 \advance\count2 -14 \dimen2=\count2 pt \advance\dimen2 .7pt
          \def\use#1{\gdef\got{#1}}
          \expandafter\use\expandafter{\the\ifodd\pdfuniformdeviate2 \dimen0\else\dimen2\fi-.5\dp0}
          \pgfmathparse{\got}\end{document}",
    );
    let raised: Vec<_> = satex::linter::lint(&analysis)
        .into_iter()
        .filter(|r| r["code"] == "raised-error")
        .map(|r| r["message"].clone())
        .collect();
    assert!(raised.is_empty(), "{} {raised:?}", body(&analysis, "got"));
}

struct OneArm<'a> {
    what: &'static str,
    engine: Engine,
    source: &'a str,
}

#[test]
fn a_value_joined_from_two_arms_is_read_as_either() {
    use Engine::{LuaTeX, PdfTeX, XeTeX};
    let row = |what, engine, source| OneArm { what, engine, source };
    let rows = [
        row(
            "line end active",
            PdfTeX,
            "< \\catcode`\\^^M=13 \\fi\\def\\a{x\n}\\catcode`\\^^M=5 %\n\\def\\b{x }\\edef\\v{\\ifx\\a\\b1\\else2\\fi}",
        ),
        row(
            "line end other",
            PdfTeX,
            "< \\catcode`\\^^M=12 \\fi\\def\\a{x\n}\\catcode`\\^^M=5 %\n\\def\\b{x }\\edef\\v{\\ifx\\a\\b1\\else2\\fi}",
        ),
        row(
            "line end ignored",
            PdfTeX,
            "< \\catcode`\\^^M=9 \\fi\\def\\a{x\ny}\\catcode`\\^^M=5 %\n\\edef\\v{\\meaning\\a}",
        ),
        row(
            "line end a letter",
            PdfTeX,
            "< \\catcode`\\^^M=11 \\fi\\def\\a{\\x\ny}\\catcode`\\^^M=5 %\n\\def\\b{\\x y}\\edef\\v{\\ifx\\a\\b1\\else2\\fi}",
        ),
        row(
            "line end in mid-line",
            PdfTeX,
            "< \\catcode`\\q=5 \\fi\\def\\a{xqy\n}\\catcode`\\q=11 %\n\\edef\\v{\\meaning\\a}",
        ),
        row("superscript", PdfTeX, "< \\catcode`\\^=12 \\fi\\def\\a{^^41}\\catcode`\\^=12 \\edef\\v{\\meaning\\a}"),
        row(
            "letter in a printed name",
            PdfTeX,
            "\\def\\a{\\_a}< \\catcode`\\_=11 \\fi\\edef\\v{\\detokenize\\expandafter{\\a}}\\catcode`\\_=12 ",
        ),
        row(
            "letter in a meaning",
            PdfTeX,
            "\\def\\a{\\_a}< \\catcode`\\_=11 \\fi\\edef\\v{\\meaning\\a}\\catcode`\\_=12 ",
        ),
        row(
            "newlinechar of a write",
            PdfTeX,
            "< \\newlinechar=`\\| \\fi\\immediate\\openout3=joined.out \\immediate\\write3{a|b}\\immediate\\closeout3 \\openin3=joined.out \\read3 to\\a\\closein3 \\edef\\v{\\meaning\\a}",
        ),
        row(
            "newlinechar of scantokens",
            PdfTeX,
            "< \\newlinechar=`\\| \\fi\\scantokens{\\def\\a{a|b}}\\edef\\v{\\meaning\\a}",
        ),
        row(
            "escapechar of a write",
            PdfTeX,
            "< \\escapechar=`\\! \\fi\\immediate\\openout3=joined.out \\immediate\\write3{\\noexpand\\foo}\\immediate\\closeout3 \\endlinechar=-1 \\openin3=joined.out \\readline3 to\\a\\closein3 \\endlinechar=13 \\escapechar=92 \\edef\\v{\\meaning\\a}",
        ),
        row(
            "escapechar of scantokens",
            PdfTeX,
            "< \\escapechar=`\\! \\fi\\scantokens{\\def\\a{\\b}}\\escapechar=92 \\edef\\v{\\meaning\\a}",
        ),
        row(
            "escapechar of a noexpanded name",
            PdfTeX,
            "\\def\\a{}< \\escapechar=`\\! \\fi\\edef\\v{\\expandafter\\meaning\\noexpand\\a}",
        ),
        row(
            "endlinechar of readline",
            PdfTeX,
            "\\immediate\\openout3=joined.out \\immediate\\write3{ab}\\immediate\\closeout3 < \\endlinechar=-1 \\fi\\openin3=joined.out \\readline3 to\\a\\closein3 \\endlinechar=13 \\edef\\b{\\detokenize{ab}}\\edef\\v{\\ifx\\a\\b1\\else2\\fi}",
        ),
        row("everyhbox", PdfTeX, "< \\everyhbox={\\global\\count1=1 }\\fi\\setbox0=\\hbox{}\\edef\\v{\\the\\count1}"),
        row(
            "alignment cell",
            PdfTeX,
            "\\catcode`\\&=4 \\def\\next{&\\kern20pt}\\setbox0=\\vbox{\\halign{#&#\\cr\\kern1pt < \\next\\fi\\cr\\kern3pt&\\kern4pt\\cr}}\\edef\\v{\\the\\wd0}",
        ),
        row(
            "inter-character state",
            XeTeX,
            "\\XeTeXcharclass`\\a=1 \\XeTeXinterchartoks 4095 1={\\global\\count1=1 }< \\XeTeXinterchartokenstate=1 \\fi\\setbox0=\\hbox{a}\\edef\\v{\\the\\count1}",
        ),
        row("table in force", LuaTeX, "\\savecatcodetable5 < \\catcodetable5 \\fi\\edef\\v{\\the\\catcodetable}"),
        row(
            "table in force in a register",
            LuaTeX,
            "\\savecatcodetable5 < \\catcodetable5 \\fi\\count1=\\catcodetable \\edef\\v{\\the\\count1}",
        ),
        row("meaning of a name one arm defines", PdfTeX, "< \\def\\a{x}\\fi\\edef\\v{\\meaning\\a}"),
        row(
            "saved category",
            LuaTeX,
            "< \\catcode`\\|=13 \\fi\\savecatcodetable5 \\catcode`\\|=12 \\catcodetable5 \\edef\\v{\\the\\catcode`\\|}",
        ),
        row(
            "table number",
            LuaTeX,
            "\\savecatcodetable6 \\catcode`\\|=11 \\savecatcodetable7 \\count1=6 < \\count1=7 \\fi\\catcodetable\\count1 \\edef\\v{\\the\\catcode`\\|}",
        ),
        row(
            "table saved twice",
            LuaTeX,
            "\\savecatcodetable6 < \\catcode`\\|=11 \\savecatcodetable6 \\catcode`\\|=12 \\fi\\catcodetable6 \\edef\\v{\\the\\catcode`\\|}",
        ),
        row(
            "table left",
            LuaTeX,
            "\\savecatcodetable6 \\savecatcodetable7 \\savecatcodetable8 < \\catcodetable6 \\else \\catcodetable7 \\fi\\catcode`\\|=11 \\catcodetable8 \\catcodetable6 \\edef\\v{\\the\\catcode`\\|}",
        ),
    ];
    read_as_either(&rows, None);
}

fn read_as_either(rows: &[OneArm], splits: Option<u16>) {
    use Engine::PdfTeX;
    table(
        rows,
        |r| r.what,
        |r| {
            let run = |text: &str| {
                let kernel = Some(satex::plugins::Kernel::None);
                let mut cfg = Config { arm_joins: true, engine: Some(r.engine), kernel, ..crate::support::bare() };
                cfg.limits.meaning_splits = splits.unwrap_or(cfg.limits.meaning_splits);
                Machine::analyze(&format!("{PRELUDE}{text}"), None, &cfg)
            };
            let mut answers = Vec::new();
            for arm in ["\\iftrue", "\\iffalse"] {
                let source = r.source.replace('<', arm);
                let said = last_body(&run(&source), "v");
                let binary = format!("{:?}", r.engine).to_lowercase();
                if let Some(engine) = engine_out(&binary, &format!("{PRELUDE}{source}\\let\\out\\v"))
                    && engine.trim_end() != said.trim_end()
                {
                    return Some(format!("{arm}: satex {said:?}, {binary} {engine:?}"));
                }
                answers.push(said);
            }
            if answers[0] == answers[1] {
                return Some(format!("both arms give {:?}: the row tests nothing", answers[0]));
            }
            let draw = if r.engine == PdfTeX { "\\ifnum\\pdfuniformdeviate2=0" } else { "\\ifnum\\uniformdeviate2=0" };
            let asks: String = (answers.iter().zip(["one", "other"]))
                .map(|(said, name)| format!("\\edef\\e{{\\detokenize{{{said}}}}}\\ifx\\v\\e\\def\\{name}{{}}\\fi "))
                .collect();
            let joined = run(&format!("{}{asks}", r.source.replace('<', draw)));
            let lost: Vec<_> = answers
                .iter()
                .zip(["one", "other"])
                .filter(|(_, name)| undefined(&joined, name))
                .map(|a| a.0)
                .collect();
            let gap = |d: &satex::analysis::facts::Diagnostic| d.severity == Severity::Unsupported;
            let says = splits.is_some() && joined.facts.diagnostics.iter().any(gap);
            (!lost.is_empty() && !says).then(|| format!("never {lost:?}, only {:?}", last_body(&joined, "v")))
        },
    );
}

#[test]
fn a_joined_macro_is_expanded_by_every_scan() {
    let row = |what, source| OneArm { what, engine: Engine::PdfTeX, source };
    let rows = [
        row("glue keyword", r"< \def\u{plus 1fil}\else\def\u{minus 2pt}\fi\skip2=1pt \u\relax\edef\v{\the\skip2}"),
        row(
            "keyword or nothing",
            r"< \def\u{plus}\else\def\u{}\fi\setbox1\hbox{\global\skip2=1pt \u 3pt}\edef\v{\the\skip2}",
        ),
        row(
            "keyword of an argument",
            r"< \def\u#1{plus #1pt}\else\def\u#1{minus #1pt}\fi\skip2=1pt \u3\relax\edef\v{\the\skip2}",
        ),
        row("order of infinity", r"< \def\u{l}\else\def\u{}\fi\skip2=1pt plus 2fil\u\relax\edef\v{\the\skip2}"),
        row("rule", r"< \def\u{width}\else\def\u{height}\fi\setbox1\hbox{\vrule \u 5pt}\edef\v{\the\wd1/\the\ht1}"),
        row("box size", r"< \def\u{to}\else\def\u{spread}\fi\setbox1\hbox\u 5pt{\kern3pt}\edef\v{\the\wd1}"),
        row("box brace", r"\let\b={ < \def\u{\b\kern1pt}\else\def\u{\b\kern2pt}\fi\setbox1\hbox\u}\edef\v{\the\wd1}"),
        row("advance", r"< \def\u{by}\else\def\u{by1}\fi\count2=5 \advance\count2\u3 \edef\v{\the\count2}"),
        row("equals", r"< \def\u{=}\else\def\u{=1}\fi\count2\u5 \edef\v{\the\count2}"),
        row("number", r"< \def\u#1{#1}\else\def\u#1{1#1}\fi\count2=\u5\relax\edef\v{\the\count2}"),
        row("relation", r"< \def\u{=}\else\def\u{>}\fi\ifnum2\u1 \def\v{1}\else\def\v{2}\fi"),
        row("if", r"< \def\u{aa}\else\def\u{ab}\fi\if\u\def\v{1}\else\def\v{2}\fi"),
        row("ifcat", r"< \def\u{ab}\else\def\u{a1}\fi\ifcat\u\def\v{1}\else\def\v{2}\fi"),
    ];
    read_as_either(&rows, None);
    read_as_either(&rows, Some(0));
    let source = r"\ifnum\pdfuniformdeviate2=0 \def\u{by}\else\def\u{}\fi\count2=5 \advance\count2 \u 3 ";
    let lacks = analyze(source).facts.diagnostics.into_iter().find(|d| d.code == Code::MissingNumber);
    assert!(lacks.is_none(), "{lacks:?}");
}

#[test]
fn joined_hyphen_minima_leave_the_lines_open() {
    if !installed() {
        return;
    }
    let run = |test: &str| {
        analyze_latex(&format!(
            r"\documentclass{{article}}\begin{{document}}{test} \lefthyphenmin=6 \righthyphenmin=6 \fi
              \setbox0\vbox{{\hsize=1cm \noindent\hskip0pt hyphenation}}
              \ifdim\ht0>10pt \gdef\broken{{}}\else\gdef\whole{{}}\fi\end{{document}}"
        ))
    };
    let answers = |a: &Analysis| ["whole", "broken"].map(|name| presence(a, name));
    assert_eq!(answers(&run(r"\iftrue")), ["1", "0"]);
    assert_eq!(answers(&run(r"\iffalse")), ["0", "1"]);
    let both = answers(&run(r"\ifnum\pdfuniformdeviate2=0"));
    assert!(both.iter().all(|p| *p != "0"), "{both:?}");
}

#[test]
fn infinite_shrink_of_one_arm_is_a_possible_error() {
    let rows = [
        ("page", r"\hbox{}< \vskip0pt minus1fil \fi\hbox{}\penalty0 "),
        ("paragraph", r"\noindent< \hskip0pt minus1fil \fi\kern1pt\par"),
    ];
    table(
        &rows,
        |r| r.0,
        |r| {
            let found = |test: &str| {
                let analysis = analyze(&r.1.replace('<', test));
                let mut found = analysis.facts.diagnostics.iter().filter(|d| d.code == Code::InfiniteShrinkage);
                found.next().map(|d| d.severity)
            };
            let got = [r"\iftrue", r"\iffalse", r"\ifnum\pdfuniformdeviate2=0"].map(found);
            let want = [Some(Severity::Warning), None, Some(Severity::Imprecision)];
            (got != want).then(|| format!("{got:?}, expected {want:?}"))
        },
    );
}

#[test]
fn a_call_is_answered_only_where_it_reads_the_same() {
    let rows = [
        ("category", r"\the\catcode`\~", r"\catcode`\~=12 \x"),
        ("conditional depth", r"\the\currentiflevel", r"\iftrue\iftrue\x\fi\fi"),
        ("conditional", r"\the\currentiftype", r"\ifnum1=1 \x\fi"),
        ("inner mode", r"\ifinner1\else2\fi", r"\setbox2\vbox{\x}"),
        ("horizontal mode", r"\ifhmode1\else2\fi", r"\setbox2\hbox{\x}"),
        ("last glue", r"\the\lastskip", r"\setbox2\vbox{\vskip3pt \x}"),
        ("code table", r"\the\lccode`\~", r"\lccode`\~=5 \x"),
        ("register", r"\the\count7", r"\count7=5 \x"),
        ("defined name", r"\ifdefined\y1\else2\fi", r"\def\y{}\x"),
    ];
    let sources = rows.map(|(_, reads, then)| {
        let before = r"\catcode`\~=13 < \def\u{a}\else\def\u{b}\fi\def\x{\h{\u}}";
        // Compared as printed: `\r` holds letters, the asked answer characters of category 12.
        format!(r"\def\h#1{{\xdef\r{{#1{reads}}}}}{before}\x\x\x\x {then}\edef\v{{\detokenize\expandafter{{\r}}}}")
    });
    let rows: Vec<_> =
        (rows.iter().zip(&sources)).map(|(r, source)| OneArm { what: r.0, engine: Engine::PdfTeX, source }).collect();
    read_as_either(&rows, None);
}

#[test]
fn a_loop_its_undecided_test_does_not_end_is_followed_to_its_end() {
    const PASSES: u32 = 20;
    const FORKS: u64 = 2 * PASSES as u64;
    let flip = r"\ifnum\pdfuniformdeviate2=0 \advance\count2 1 \else\advance\count2 2 \fi";
    let loops = [
        format!(r"\def\a{{{flip}\advance\count1 1 \ifnum\count1<{PASSES} \expandafter\a\fi}}\a"),
        format!(r"\def\a{{\ifnum\count1<{PASSES} {flip}\advance\count1 1 \expandafter\a\fi}}\a"),
        format!(
            r"\def\b{{{flip}\advance\count1 1 \advance\count3 1 \ifnum\count3<4 \expandafter\b\fi}}
              \def\a{{\count3=0 \b\ifnum\count1<{PASSES} \expandafter\a\fi}}\a"
        ),
        format!(
            r"\def\a#1{{{flip}\count1=#1 \ifnum#1<{PASSES} \expandafter\b\expandafter{{\the\count1}}\fi}}
              \def\b#1{{\count4=#1 \advance\count4 1 \edef\n{{{{\the\count4}}}}\expandafter\a\n}}\a{{1}}"
        ),
    ];
    for source in loops {
        let analysis = analyze(&format!(
            r"\count1=0 \count2=0 {source}\edef\n{{\the\count1}}
              \ifnum\count2={PASSES} \def\least{{}}\fi \ifnum\count2={} \def\most{{}}\fi
              \ifnum\count2<{PASSES} \def\less{{}}\fi \ifnum\count2>{} \def\more{{}}\fi",
            2 * PASSES,
            2 * PASSES
        ));
        assert_eq!(last_body(&analysis, "n"), PASSES.to_string(), "{source}");
        for name in ["least", "most"] {
            assert!(crate::support::maybe_defined(&analysis, name), "\\{name}: {source}");
        }
        for name in ["less", "more"] {
            assert!(!crate::support::maybe_defined(&analysis, name), "\\{name}: {source}");
        }
        for code in ["undecided-loop", "recursion-widened"] {
            assert!(with_code(&analysis, code).is_empty(), "{:?}: {source}", with_code(&analysis, code));
        }
        assert!(analysis.forks <= FORKS + 8, "{} forks: {source}", analysis.forks);
    }
}

#[test]
fn a_loop_that_goes_round_is_summarized_early() {
    const FEW: u64 = 5_000;
    let cfg = Config { arm_joins: true, ..crate::support::bare() };
    let flip = r"\ifnum\pdfuniformdeviate2=0 \def\b{x}\else\def\b{y}\fi";
    let rounds = [
        format!(r"\def\a{{{flip}\a}}"),
        format!(r"\def\a{{{flip}\edef\c{{\the\count1}}\count2=7 \count2=8 \a}}"),
        format!(r"\def\a{{{flip}\c}}\def\c{{{flip}\a}}"),
        // an arm counts: the passes differ until the choice is out of forks and the count is unknown
        r"\def\a{\ifnum\pdfuniformdeviate2=0 \advance\count2 1 \else\def\b{x}\fi\a}".to_string(),
    ];
    for source in rounds {
        let source = format!("{PRELUDE}\\count1=\\pdfuniformdeviate 100000\n{source}\n\\a\n\\def\\after{{}}\n");
        let analysis = Machine::analyze(&source, None, &cfg);
        assert!(analysis.steps < FEW, "{} steps: {source}", analysis.steps);
        assert!(crate::support::definition(&analysis, "after").is_some(), "the run reads on: {source}");
    }
    let known = [
        format!(r"\def\a#1{{\ifx#1.\else{flip}\def\n{{#1}}\expandafter\a\fi}}\def\l{{\a 1111111111112.}}\l"),
        format!(
            r"\count1=0 \def\a{{{flip}\advance\count1 1 \edef\n{{\the\count1}}\ifnum\count1<12 \expandafter\a\fi}}\a"
        ),
        format!(
            r"\def\a#1{{{flip}\ifnum#1<12 \expandafter\a\expandafter{{\number\numexpr#1+1\expandafter}}\else\def\n{{#1}}\fi}}\a{{1}}"
        ),
    ];
    for (source, last) in known.iter().zip(["2", "12", "12"]) {
        let analysis = analyze(source);
        assert_eq!(last_body(&analysis, "n"), last, "{source}");
        assert!(with_code(&analysis, "recursion-widened").is_empty(), "{source}");
    }
}

#[test]
fn an_endless_loop_whose_arms_join_ends_in_its_summary() {
    let mut cfg = Config { arm_joins: true, ..crate::support::bare() };
    cfg.limits.loop_steps = 10_000;
    let source = format!(
        "{PRELUDE}\\def\\a{{\\ifnum\\pdfuniformdeviate2=0 \\advance\\count2 1 \\else\\def\\b{{x}}\\fi\\a}}\n\\a\n\\def\\after{{}}\n"
    );
    let analysis = Machine::analyze(&source, None, &cfg);
    assert!(analysis.steps < 5 * cfg.limits.loop_steps, "{} steps", analysis.steps);
}

#[test]
fn an_undecided_switch_may_be_either_when_another_is_tested() {
    let mut cfg = Config { arm_joins: true, ..crate::support::bare() };
    cfg.limits.site_forks = 1;
    let source = r"\def\first{\let\ifp\iftrue\let\ifq\iffalse}\def\second{\let\ifp\iffalse\let\ifq\iftrue}
\let\ifp\iffalse\let\ifq\iffalse \count2=\pdfelapsedtime
\def\go{\ifnum\count2>0 \ifnum\count2=5 \first\else\ifnum\count2=7 \second\fi\fi
\advance\count2 -1 \expandafter\go\fi}\go
\ifp\def\P{}\else\ifq\def\Q{}\else\def\N{}\fi\fi \ifx\ifq\iftrue\def\X{}\fi";
    let analysis = Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg);
    for name in ["P", "Q", "N", "X"] {
        assert!(crate::support::maybe_defined(&analysis, name), "\\{name} after a loop of unknown length");
    }
}
