use satex::analysis::facts::Code;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use satex::analysis::machine::Machine;
use satex::plugins::Kernel;
use satex::project::config::{Config, Engine};

const CUT_STEPS: u64 = 2_000;

const REPEAT_CUT_STEPS: u64 = 5_000;

const LOOP_STEPS: u64 = 100_000;

const CONVERGE_STEPS: u64 = 10_000;

const INPUTS: &[(&str, &str)] = &[
    ("expansion", "\\def\\a{\\a}\\a"),
    ("growing expansion", "\\def\\a{x\\a}\\a"),
    ("doubling", "\\def\\a{\\a\\a}\\a"),
    ("edef", "\\def\\a{x\\a}\\edef\\b{\\a}"),
    ("xdef of nothing", "\\def\\a{\\a}\\xdef\\b{\\a}"),
    ("csname", "\\def\\a{x\\a}\\csname\\a\\endcsname"),
    ("ifcsname", "\\def\\a{x\\a}\\ifcsname\\a\\endcsname\\fi"),
    ("expanded", "\\def\\a{x\\a}\\expanded{\\a}"),
    ("message", "\\def\\a{x\\a}\\message{\\a}"),
    ("write", "\\def\\a{x\\a}\\immediate\\write16{\\a}"),
    ("number", "\\def\\a{1\\a}\\count0=\\a"),
    ("dimension", "\\def\\a{1\\a}\\dimen0=\\a pt"),
    ("keyword fill", "\\def\\a{l\\a}\\hskip 1pt plus 1fil\\a"),
    ("delimited argument", "\\def\\a{x\\a}\\def\\b#1\\end{}\\expandafter\\b\\a"),
    ("undelimited argument", "\\def\\a#1{\\a{#1#1}}\\a x"),
    ("skipped conditional", "\\def\\a{\\iffalse\\a}\\a"),
    ("skipping forever", "\\def\\a{x\\a}\\iffalse\\a\\fi"),
    ("undecided loop", "\\def\\a{\\ifnum\\x>0 \\advance\\count1 1 \\expandafter\\a\\fi}\\a"),
    (
        "undecided loop with an unknown counter",
        "\\setbox0\\hbox{x}\\def\\a{\\advance\\dimen1 1pt \\ifdim\\dimen1<\\wd0 \\expandafter\\a\\fi}\\a",
    ),
    ("dispatch loop", "\\def\\a{\\ifnum\\x>0 \\let\\n\\a\\else\\let\\n\\relax\\fi\\edef\\c{\\c x}\\n}\\def\\c{}\\a"),
    ("undecided recursion", "\\def\\a{\\ifx\\x\\y\\a\\else\\a\\a\\fi}\\a"),
    ("groups", "\\def\\a{\\begingroup\\a}\\a"),
    ("braces", "\\def\\a{{\\a}\\a"),
    ("assignments", "\\def\\a{\\global\\advance\\count1 1 \\a}\\a"),
    ("scantokens", "\\def\\a{\\scantokens{\\a}}\\a"),
    ("everyeof", "\\everyeof{\\a}\\def\\a{\\scantokens{}}\\a"),
    ("uppercase", "\\def\\a{\\uppercase{\\a}}\\a"),
    ("afterassignment", "\\def\\a{\\afterassignment\\a\\count1=1 }\\a"),
    ("aftergroup", "\\def\\a{{\\aftergroup\\a}}\\a"),
    ("romannumeral", "\\def\\a{\\romannumeral 100000000 \\a}\\edef\\b{\\a}"),
    ("toks", "\\def\\a{\\toks0\\expandafter{\\the\\toks0 x}\\a}\\a"),
    ("string", "\\def\\a{\\edef\\b{\\detokenize\\expandafter{\\b\\b}}\\a}\\def\\b{x}\\a"),
    ("box", "\\def\\a{\\setbox0\\hbox{\\a}}\\a"),
    ("output", "\\output{\\a}\\def\\a{\\shipout\\hbox{}\\a}\\a"),
    (
        "message of a register",
        "\\def\\b{xxxxxxxxxxxxxxxx}\\edef\\b{\\b\\b\\b\\b\\b\\b\\b\\b}\\edef\\b{\\b\\b\\b\\b\\b\\b\\b\\b}\\edef\\b{\\b\\b\\b\\b}\\toks0\\expandafter{\\b}\\def\\a{\\message{\\the\\toks0}\\a}\\a",
    ),
    (
        "edef of a register",
        "\\def\\b{xxxxxxxxxxxxxxxx}\\edef\\b{\\b\\b\\b\\b\\b\\b\\b\\b}\\edef\\b{\\b\\b\\b\\b\\b\\b\\b\\b}\\edef\\b{\\b\\b\\b\\b}\\toks0\\expandafter{\\b}\\def\\a{\\edef\\c{\\the\\toks0}\\a}\\a",
    ),
    (
        "comparing macros",
        "\\def\\b{xxxxxxxxxxxxxxxx}\\edef\\b{\\b\\b\\b\\b\\b\\b\\b\\b}\\edef\\b{\\b\\b\\b\\b\\b\\b\\b\\b}\\edef\\b{\\b\\b\\b\\b}\\toks0\\expandafter{\\b}\\let\\c\\b\\edef\\c{\\b}\\def\\a{\\ifx\\b\\c\\fi\\a}\\a",
    ),
    (
        "doubling a register",
        "\\toks0{x}\\def\\a{\\toks0\\expandafter{\\the\\expandafter\\toks\\expandafter0\\the\\toks0}\\a}\\a",
    ),
    (
        "showing a register",
        "\\def\\b{xxxxxxxxxxxxxxxx}\\edef\\b{\\b\\b\\b\\b\\b\\b\\b\\b}\\edef\\b{\\b\\b\\b\\b\\b\\b\\b\\b}\\edef\\b{\\b\\b\\b\\b}\\toks0\\expandafter{\\b}\\def\\a{\\showthe\\toks0 \\a}\\a",
    ),
    (
        "meaning in message",
        "\\def\\b{xxxxxxxxxxxxxxxx}\\edef\\b{\\b\\b\\b\\b\\b\\b\\b\\b}\\edef\\b{\\b\\b\\b\\b\\b\\b\\b\\b}\\edef\\b{\\b\\b\\b\\b}\\toks0\\expandafter{\\b}\\def\\a{\\message{\\meaning\\b}\\a}\\a",
    ),
    (
        "detokenize in write",
        "\\def\\b{xxxxxxxxxxxxxxxx}\\edef\\b{\\b\\b\\b\\b\\b\\b\\b\\b}\\edef\\b{\\b\\b\\b\\b\\b\\b\\b\\b}\\edef\\b{\\b\\b\\b\\b}\\toks0\\expandafter{\\b}\\def\\a{\\immediate\\write16{\\detokenize\\expandafter{\\the\\toks0}}\\a}\\a",
    ),
    (
        "scantokens of a register",
        "\\def\\b{xxxxxxxxxxxxxxxx}\\edef\\b{\\b\\b\\b\\b\\b\\b\\b\\b}\\edef\\b{\\b\\b\\b\\b\\b\\b\\b\\b}\\edef\\b{\\b\\b\\b\\b}\\toks0\\expandafter{\\b}\\def\\a{\\edef\\c{\\scantokens\\expandafter{\\the\\toks0}}\\a}\\a",
    ),
];

fn cfg(steps: u64) -> Config {
    let mut cfg = Config { engine: Some(Engine::PdfTeX), kernel: Some(Kernel::None), ..crate::support::config() };
    cfg.limits.steps = steps;
    cfg.limits.line_steps = steps / 4;
    cfg.limits.seconds = 0;
    cfg
}

/// A loop on known values runs as TeX runs it, however much one line holds.
#[test]
fn a_long_assigning_loop_on_known_values_is_not_cut() {
    let prelude = crate::support::PRELUDE;
    let mut config = cfg(50_000_000);
    config.limits.site_expansions = 64;
    let rounds = 32 * config.limits.site_expansions;
    let source = format!(
        r"{prelude}\def\walk{{\advance\count1 by 1 \ifnum\count1<{rounds} \expandafter\walk\fi}}\walk
          \ifnum\count1={rounds} \def\exact{{}}\else \def\cut{{}}\fi"
    );
    let analysis = Machine::analyze(&source, None, &config);
    assert!(crate::support::defined(&analysis, "exact"), "the loop was cut");
    assert!(!crate::support::maybe_defined(&analysis, "cut"), "the loop was cut");

    let endless =
        Machine::analyze(&format!(r"{prelude}\def\spin{{\advance\count1 by 1 \spin}}\spin"), None, &cfg(1_000_000));
    assert!(!endless.facts.diagnostics.is_empty(), "the endless loop was not reported");
}

/// Plain TeX's `\loop` nested without braces: the inner `\repeat` ends the outer body, so TeX counts forever.
#[test]
fn a_loop_counting_past_its_unknown_bound_converges() {
    let source = r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6
        \def\loop#1\repeat{\def\body{#1}\iterate}\def\iterate{\body\let\next\iterate\else\let\next\relax\fi\next}\let\repeat\fi
        \count9=\pdfuniformdeviate 100 \relax
        \count1=0 \loop\advance\count1 1
        \count2=0 \loop\advance\count2 1
        \ifnum\count2<\count9 \repeat
        \ifnum\count1<\count9 \repeat";
    let analysis = Machine::analyze(source, None, &cfg(20_000_000));
    let limits: Vec<&str> = analysis
        .facts
        .diagnostics
        .iter()
        .map(|d| d.code.as_str())
        .filter(|c| c.contains("budget") || c.contains("limit"))
        .collect();
    assert!(limits.is_empty(), "{limits:?}");
    assert!(analysis.steps < 2_000_000, "{} steps", analysis.steps);
}

#[test]
fn a_step_counter_joined_at_a_loop_head_keeps_its_bounds() {
    if !crate::support::installed() {
        return;
    }
    let analysis = crate::support::analyze_latex(
        "\\documentclass{article}\\begin{document}\n\\ExplSyntaxOn \\int_set:Nn \\l_tmpa_int { \\pdfuniformdeviate 100 }\n\
         \\int_step_inline:nn { \\l_tmpa_int } { \\int_compare:nT { #1 > 0 } { \\int_gincr:N \\g_tmpb_int } }\n\
         \\ExplSyntaxOff\n\\end{document}",
    );
    assert!(analysis.forks < 850, "{} forks", analysis.forks);
}

mod repeated_failures {
    use satex::analysis::facts::Severity;
    use satex::analysis::machine::{Analysis, Machine};
    use satex::plugins::Kernel;
    use satex::project::config::{Config, Engine};

    const USES: usize = 40;

    /// The unknown line count makes TeX read what follows as unknown (tex.web § 1248).
    fn same_gap_n_times() -> String {
        format!(
            "\\catcode`\\{{=1 \\catcode`\\}}=2 \\def\\x{{\\parshape\\pdfelapsedtime }}{}",
            "\\x\\relax ".repeat(USES)
        )
    }

    fn cfg(bound: u32) -> Config {
        let mut cfg = Config { engine: Some(Engine::PdfTeX), kernel: Some(Kernel::None), ..crate::support::config() };
        cfg.limits.steps = 200_000;
        cfg.limits.line_steps = 50_000;
        cfg.limits.seconds = 0;
        cfg.limits.repeat_failures = bound;
        cfg
    }

    fn rows(analysis: &Analysis, code: &str) -> Vec<u32> {
        analysis
            .facts
            .diagnostics
            .iter()
            .filter(|d| code == d.code && d.severity == Severity::Unsupported)
            .map(|d| d.count)
            .collect()
    }

    #[test]
    fn the_default_bound_is_eight() {
        assert_eq!(Config::default().limits.repeat_failures, 8);
    }

    #[test]
    fn one_site_reports_the_gap_exactly_the_bound_of_times() {
        let analysis = Machine::analyze(&same_gap_n_times(), None, &cfg(8));
        assert_eq!(rows(&analysis, "unknown-parshape"), vec![8]);
        assert_eq!(rows(&analysis, "repeated-failure"), vec![1]);
    }

    #[test]
    fn the_bound_follows_the_limit() {
        let analysis = Machine::analyze(&same_gap_n_times(), None, &cfg(3));
        assert_eq!(rows(&analysis, "unknown-parshape"), vec![3]);
        assert_eq!(rows(&analysis, "repeated-failure"), vec![1]);
    }

    #[test]
    fn zero_lifts_the_bound() {
        let analysis = Machine::analyze(&same_gap_n_times(), None, &cfg(0));
        assert_eq!(rows(&analysis, "unknown-parshape"), vec![USES as u32]);
        assert_eq!(rows(&analysis, "repeated-failure"), Vec::<u32>::new());
    }

    #[test]
    fn the_cut_keeps_the_run_inside_its_budget() {
        let analysis = Machine::analyze(&same_gap_n_times(), None, &cfg(8));
        assert_eq!(rows(&analysis, "budget-exhausted"), Vec::<u32>::new());
        assert!(!analysis.exhausted, "the run was exhausted");
    }
}

mod self_referential_macros {
    use super::{CUT_STEPS, REPEAT_CUT_STEPS};
    use satex::analysis::facts::{Code, Severity};
    use satex::analysis::machine::{Analysis, Machine};
    use satex::plugins::Kernel;
    use satex::project::config::{Config, Engine};

    fn cfg() -> Config {
        let mut cfg = Config { engine: Some(Engine::PdfTeX), kernel: Some(Kernel::None), ..crate::support::config() };
        cfg.limits.steps = 200_000;
        cfg.limits.line_steps = 50_000;
        cfg.limits.seconds = 0;
        cfg
    }

    fn messages(analysis: &Analysis, code: &str) -> Vec<String> {
        analysis
            .facts
            .diagnostics
            .iter()
            .filter(|d| code == d.code && d.severity == Severity::Imprecision)
            .map(|d| d.message.clone())
            .collect()
    }

    /// tex.web § 390: TeX drops the used-up body, so it loops in constant space.
    #[test]
    fn a_self_referential_macro_through_expandafter_widens_cheaply() {
        let analysis = Machine::analyze(
            "\\catcode`\\{=1 \\catcode`\\}=2 \\def\\q{\\q}\\edef\\b{\\expandafter\\relax\\q}",
            None,
            &cfg(),
        );
        let widened = messages(&analysis, "recursion-widened");
        assert_eq!(widened.len(), 1, "{widened:?}");
        assert!(widened[0].contains("\\q: it meets the state it was in before"), "{widened:?}");
        let endless = analysis.facts.diagnostics.iter().filter(|d| d.code == Code::EndlessLoop).count();
        assert_eq!(endless, 1);
    }

    #[test]
    fn a_loop_writing_back_the_same_state_is_a_cycle() {
        let analysis = Machine::analyze(
            "\\catcode`\\{=1 \\catcode`\\}=2 \\def\\a{\\count1=3 \\advance\\count1 -1 \\def\\t{x}\\a}\\a",
            None,
            &cfg(),
        );
        let widened = messages(&analysis, "recursion-widened");
        assert!(widened.iter().any(|m| m.contains("it meets the state it was in before")), "{widened:?}");
        assert!(analysis.steps < CUT_STEPS, "{} steps", analysis.steps);
    }

    #[test]
    fn a_loop_whose_body_repeats_is_cut_where_it_loops() {
        let analysis = Machine::analyze(
            "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\let\\ifs\\iftrue\n\
             \\long\\def\\w#1\\fi#2{#1#2\\iw{#1#2}\\fi\\fi}\n\
             \\long\\def\\iw#1\\fi{#1\\expandafter\\iw\\else\\g\\fi{#1}\\fi}\n\
             \\long\\def\\g#1#2{}\\def\\b{\\count1=1 }\n\
             \\w\\ifs\\fi{\\b}\\def\\done{}",
            None,
            &cfg(),
        );
        let widened = messages(&analysis, "recursion-widened");
        assert!(widened.iter().any(|m| m.contains("\\iw: it")), "{widened:?}");
        assert!(crate::support::defined(&analysis, "done"));
        assert!(analysis.steps < REPEAT_CUT_STEPS, "{} steps", analysis.steps);
    }

    #[test]
    fn the_bound_follows_recursion_depth() {
        let mut c = cfg();
        c.limits.cycle_after = 0;
        c.limits.recursion_depth = 6;
        let analysis = Machine::analyze(
            "\\catcode`\\{=1 \\catcode`\\}=2 \\def\\q{\\q}\\edef\\b{\\expandafter\\relax\\q}",
            None,
            &c,
        );
        let widened = messages(&analysis, "recursion-widened");
        assert_eq!(widened.len(), 1, "{widened:?}");
        assert!(widened[0].contains("\\q: expanded again and again into itself"), "{widened:?}");
    }
}

#[test]
fn a_walk_over_unknown_text_reaches_its_end_marker() {
    let analysis = Machine::analyze(
        "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \n\
         \\def\\x{}\\def\\l{\\edef\\x{\\x a}\\ifnum\\pdfuniformdeviate 2=0 \\expandafter\\l\\fi}\\l\n\
         \\def\\stop{\\stopx}\\def\\stopx{}\\def\\pre{}\n\
         \\def\\split#1#2#3#4{\\ifx#4\\stop\\let\\next\\relax\\else\\edef\\pre{\\pre#1}\\let\\next\\split\\fi\\next#4}\n\
         \\expandafter\\split\\x\\stop\\stop\\stop\\stop\\def\\done{}",
        None,
        &cfg(400_000),
    );
    let cut: Vec<_> = analysis.facts.diagnostics.iter().filter(|d| d.code == Code::LineBudgetCut).collect();
    assert!(cut.is_empty(), "the walk ran into the line budget: {} steps", analysis.steps);
    assert!(crate::support::defined(&analysis, "done"));
}

#[test]
fn unknown_marker_through_expandafter_terminates_with_tex_errors() {
    let mut cfg = Config { engine: Some(Engine::PdfTeX), kernel: Some(Kernel::None), ..crate::support::config() };
    cfg.limits.steps = 200_000;
    cfg.limits.line_steps = 50_000;
    cfg.limits.seconds = 0;
    cfg.clock = satex::project::config::Clock::Unknown;
    let analysis = Machine::analyze(
        "\\catcode`\\{=1 \\catcode`\\}=2 \
         \\edef\\b{\\expandafter\\relax\\pdfcreationdate}\\ifnum\\b=0 \\fi",
        None,
        &cfg,
    );
    let gaps: Vec<_> =
        analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).filter(|&c| c != Code::NoFormat).collect();
    assert_eq!(gaps, vec!["missing-number", "missing-paren"], "{gaps:?}");
}

#[test]
fn pathological_input_terminates_within_its_budget() {
    let bound = crate::support::under_load(Duration::from_secs(60));
    let mut slow = Vec::new();
    for &(what, source) in INPUTS {
        let (done, ended) = mpsc::channel();
        let started = Instant::now();
        let source = source.to_string();
        std::thread::Builder::new()
            .stack_size(256 << 20)
            .spawn(move || {
                let analysis = Machine::analyze(&source, None, &cfg(200_000));
                let _ = done.send(analysis.steps);
            })
            .unwrap();
        match ended.recv_timeout(bound) {
            Ok(steps) => assert!(steps <= 200_000 + 1, "{what}: {steps} steps past the budget"),
            Err(_) => slow.push(what),
        }
        eprintln!("{what}: {:?}", started.elapsed());
    }
    assert!(slow.is_empty(), "no end within {bound:?}: {slow:?}");
}

const CONVERGING: &[(&str, &str)] = &[
    ("counting", r"\def\a{\ifnum\count1<\n \advance\count1 1 \expandafter\a\fi}"),
    ("growing a macro", r"\def\a{\ifnum\count1<\n \advance\count1 1 \edef\c{\c x}\expandafter\a\fi}"),
    ("doubling a macro", r"\def\a{\ifnum\count1<\n \advance\count1 1 \edef\c{\c\c}\expandafter\a\fi}"),
    (
        "growing a register",
        r"\def\a{\ifnum\count1<\n \advance\count1 1 \toks0\expandafter{\the\toks0 x}\expandafter\a\fi}",
    ),
    ("recursing", r"\def\a{\ifnum\count1<\n \advance\count1 1 \a\fi}"),
    ("nesting groups", r"\def\a{\ifnum\count1<\n \advance\count1 1 \begingroup\expandafter\a\fi}"),
    (
        "changing meanings",
        r"\def\a{\ifnum\count1<\n \advance\count1 1 \ifodd\count1 \let\m\relax\else\def\m{y\m}\fi\expandafter\a\fi}",
    ),
    ("dimensions", r"\def\a{\ifdim\dimen1<\n pt \advance\dimen1 1pt \expandafter\a\fi}"),
    ("boxes", r"\def\a{\ifnum\count1<\n \advance\count1 1 \setbox0\hbox{\box0 x}\expandafter\a\fi}"),
    (
        "csnames",
        r"\def\a{\ifnum\count1<\n \advance\count1 1 \expandafter\def\csname c\the\count1\endcsname{}\expandafter\a\fi}",
    ),
    ("mutual recursion", r"\def\b{\a\relax}\def\a{\ifnum\count1<\n \advance\count1 1 \b\fi}"),
    (
        "growing argument",
        r"\def\g#1{}\def\a#1{\ifnum\count1<\n \advance\count1 1 \expandafter\a\else\expandafter\g\fi{#1x}}",
    ),
    ("afterassignment", r"\def\a{\ifnum\count1<\n \afterassignment\a\advance\count1 1 \fi}"),
    (
        "nested loops",
        r"\def\i{\ifnum\count2<\n \advance\count2 1 \expandafter\i\fi}\def\a{\ifnum\count1<\n \advance\count1 1 \count2=0 \i\expandafter\a\fi}",
    ),
];

fn undecided_tests(n: usize) -> String {
    (0..n).map(|_| r"\ifnum\count1<\n \advance\count2 1 \fi\advance\count1 1 ").collect()
}

fn diverging_meanings(n: usize) -> String {
    (0..n).map(|k| format!(r"\ifnum\n>{k} \def\m{{a{k}}}\else\let\m\relax\fi\edef\c{{\c\m}}")).collect()
}

/// These still end by a limit where they should widen.
const OPEN: &[&str] = &["recursing", "nesting groups", "mutual recursion", "afterassignment", "growing argument"];

#[test]
fn undecided_loops_reach_a_fixpoint_before_any_limit() {
    converge(|what| !OPEN.contains(&what));
}

#[test]
fn deep_undecided_recursion_reaches_a_fixpoint_before_any_limit() {
    converge(|what| OPEN.contains(&what));
}

fn converge(pick: impl Fn(&str) -> bool) {
    let bound = crate::support::under_load(Duration::from_secs(60));
    let budget = 200_000;
    let prefix = r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6 \countdef\n=9 \n=\pdfelapsedtime \def\c{x}";
    let loops = CONVERGING.iter().map(|&(what, defs)| (what, format!(r"{prefix}{defs}\a{{}}"), true));
    let generated = [
        ("forty undecided tests", format!("{prefix}{}", undecided_tests(40)), false),
        ("thirty diverging meanings", format!("{prefix}{}", diverging_meanings(30)), false),
    ];
    let mut failed = Vec::new();
    for (what, source, is_loop) in loops.chain(generated).filter(|(what, ..)| pick(what)) {
        let (done, ended) = mpsc::channel();
        let started = Instant::now();
        std::thread::Builder::new()
            .stack_size(256 << 20)
            .spawn(move || {
                let analysis = Machine::analyze(&source, None, &cfg(budget));
                let limits: Vec<String> = analysis
                    .facts
                    .diagnostics
                    .iter()
                    .filter(|d| ["budget-exhausted", "limit-reached", "repeated-failure"].contains(&d.code.as_str()))
                    .map(|d| format!("{} {}", d.code, d.message))
                    .collect();
                let looped = analysis
                    .facts
                    .diagnostics
                    .iter()
                    .any(|d| ["undecided-loop", "recursion-widened"].contains(&d.code.as_str()));
                let _ = done.send((analysis.steps, limits, looped));
            })
            .unwrap();
        match ended.recv_timeout(bound) {
            Ok((steps, limits, _)) if steps >= budget / 2 || !limits.is_empty() => {
                failed.push(format!("{what}: {steps} steps, {limits:?}"))
            }
            Ok((_, _, false)) if is_loop => failed.push(format!("{what}: no undecided loop, so the input is wrong")),
            Ok(_) => {}
            Err(_) => failed.push(format!("{what}: no end within {bound:?}")),
        }
        eprintln!("{what}: {:?}", started.elapsed());
    }
    assert!(failed.is_empty(), "ended by a limit, not a fixpoint:\n{}", failed.join("\n"));
}

#[test]
fn digit_consuming_recursion_with_an_accumulator_converges() {
    let source = r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6 \count1=\pdfelapsedtime \edef\n{\the\count1}
        \def\stop{}\def\r{}\def\a#1{\ifx\stop#1\else\advance\count2 1 \edef\r{\r#1}\expandafter\a\fi}
        \expandafter\a\n\stop\def\after{}";
    let analysis = Machine::analyze(source, None, &cfg(20_000));
    let limits: Vec<&str> = analysis
        .facts
        .diagnostics
        .iter()
        .filter(|d| ["budget-exhausted", "limit-reached", "repeated-failure"].contains(&d.code.as_str()))
        .map(|d| d.message.as_str())
        .collect();
    assert!(limits.is_empty(), "{limits:?}");
    assert!(analysis.steps < CONVERGE_STEPS, "{} steps", analysis.steps);
}

#[test]
fn char_loop_over_text_that_may_be_empty_ends() {
    let source = r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6
        \count1=\pdfuniformdeviate 5 \count2=\pdfuniformdeviate 2 \edef\y{\the\count1}
        \ifnum\count2=0 \edef\x{\y|}\else\edef\x{\y\noexpand\/|}\fi
        \long\def\R#1\fi#2\E{\fi\fi#1}\def\S{}
        \def\C#1#2\E{\ifcat\relax\noexpand#1\relax\else\expandafter\def\expandafter\S\expandafter{\S#1}\fi
          \iftrue\ifx\scrollmode#2\scrollmode\else\R{\C#2\E}\fi\fi\E}
        \expandafter\C\x\E\def\after{}";
    let analysis = Machine::analyze(source, None, &cfg(400_000));
    let limits: Vec<&str> = analysis
        .facts
        .diagnostics
        .iter()
        .filter(|d| ["budget-exhausted", "limit-reached", "repeated-failure"].contains(&d.code.as_str()))
        .map(|d| d.message.as_str())
        .collect();
    assert!(limits.is_empty(), "{limits:?}");
    assert!(analysis.steps < LOOP_STEPS, "{} steps", analysis.steps);
}

#[test]
fn reentry_nested_deeper_each_round_is_cut_early() {
    let source = r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6 \def\x{0}\let\expandafter\x
        \def\a#1{\ifx\stop#1\relax\else\expandafter\a\fi}\a\fi\stop";
    let analysis = Machine::analyze(source, None, &cfg(200_000));
    assert!(analysis.steps < CUT_STEPS, "{} steps", analysis.steps);
    assert!(analysis.facts.diagnostics.iter().any(|d| d.message.contains("nested deeper each time")));
}

#[test]
fn reentry_deeper_on_the_input_stack_is_cut_early() {
    for source in [
        r"\catcode`\{=1 \catcode`\}=2 \def\a{\a x}\edef\b{\a}",
        r"\catcode`\{=1 \catcode`\}=2 \def\n{}\def\p{\expandafter\expandafter\expandafter\relax\expandafter\t\n x}
          \let\t\p\message{\p}",
    ] {
        let analysis = Machine::analyze(source, None, &cfg(200_000));
        let codes: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(!codes.contains(&"limit-reached"), "{source}: {codes:?}");
        assert!(
            analysis.facts.diagnostics.iter().any(|d| d.message.contains("nested deeper each time")),
            "{source}: {codes:?}"
        );
        assert!(analysis.steps < CUT_STEPS, "{source}: {} steps", analysis.steps);
    }
}

/// tex.web § 94: on TeX's own path the inner recursion overflows its stacks first.
#[test]
fn a_cut_inside_each_round_hides_no_outer_nesting() {
    let source = r"\catcode`\{=1 \catcode`\}=2 \def\b{\b x}\def\a{\b\a y}\edef\c{\a}";
    let analysis = Machine::analyze(source, None, &cfg(200_000));
    let codes: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(!codes.contains(&"limit-reached"), "{codes:?}");
    assert!(
        analysis.facts.diagnostics.iter().any(|d| d.message.contains("TeX and the analysis stop here")),
        "{codes:?}"
    );
    assert!(analysis.steps < CUT_STEPS, "{} steps", analysis.steps);
}

#[test]
fn reentry_deeper_while_assigning_runs_to_its_end() {
    let source = r"\catcode`\{=1 \catcode`\}=2 \count1=0
        \def\a{\advance\count1 1 \ifnum\count1<40 \a x\fi}\setbox0\hbox{\a}";
    let analysis = Machine::analyze(source, None, &cfg(200_000));
    let codes: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(!codes.contains(&"recursion-widened"), "{codes:?}");
    assert!(!codes.contains(&"limit-reached"), "{codes:?}");
}

#[test]
fn a_join_never_folds_code_into_data() {
    if !crate::support::installed() {
        return;
    }
    let source = r"\documentclass{article}
\ExplSyntaxOn
\str_set:Ne \l_tmpb_str { a \int_to_Hex:n{\int_rand:n{255}} b }
\exp_args:NNo \str_set_convert:Nnnn \l_tmpa_str \l_tmpb_str {utf8}{}
\ExplSyntaxOff
\begin{document}x\end{document}";
    let dir = crate::support::tmp_root().join("termination/join-code");
    let cfg = Config {
        cache: satex::project::config::Cache {
            dir: Some(crate::support::scratch_dir(dir)),
            document: false,
            ..Default::default()
        },
        load: satex::project::config::Load { packages: true, classes: true, ..Default::default() },
        ..crate::support::config()
    };
    crate::support::seed_kernel(&cfg);
    let analysis = Machine::analyze(source, None, &cfg);
    let bad: Vec<String> = analysis
        .facts
        .diagnostics
        .iter()
        .filter(|d| {
            d.message.contains("extra }")
                || d.code == Code::BudgetExhausted
                || (d.code == Code::LimitReached
                    && ["limits.steps", "limits.seconds"].iter().any(|l| d.message.contains(l)))
        })
        .map(|d| format!("{} {}", d.code, d.message))
        .collect();
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn text_a_cut_left_raises_no_extra_brace() {
    let prelude = r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6 \catcode`\ =10
        \def\empty{}\def\start#1{#1\start\empty}";
    for tail in [
        r"\def\stop#1\stoppoint{}\edef\result{\start abcdef{\stop x}\stoppoint}",
        r"\def\stop#1{}\edef\result{\start abcdef{\stop}}",
    ] {
        let source = format!("{prelude}{tail}\\def\\after{{}}");
        let analysis = Machine::analyze(&source, None, &cfg(200_000));
        let ds = &analysis.facts.diagnostics;
        assert!(ds.iter().any(|d| d.code == Code::RecursionWidened), "no cut: {source}");
        assert!(
            !ds.iter().any(|d| d.message.contains("extra }") || d.code == Code::RunawayArgument),
            "{source}: {ds:?}"
        );
        for name in ["result", "after"] {
            assert!(analysis.facts.defs.iter().any(|d| analysis.interner.name(d.name) == name), "{name}: {source}");
        }
    }
}

#[test]
fn a_cut_in_an_expansion_leaves_no_code_of_its_caller() {
    let walk = r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6 \chardef\zero=0
        \count1=\pdfuniformdeviate 100 \marks\count1{a,b}\setbox\count1\hbox{}\setbox2\vsplit\count1 to 1pt
        \edef\unsure{\splitfirstmarks0 }\def\empty{}\def\stop{\stop}\def\first#1#2{#1}\def\second#1#2{#2}
        \def\trim#1,{\ifx\empty#1\empty\expandafter\first\else\expandafter\second\fi{\trim}{\zero{#1}}}
        \def\item#1{\unexpanded{\it{#1}}}
        \def\map#1{\ifx\stop#1\expandafter\first\else\expandafter\second\fi{}{\item{#1}\next}}
        \def\next{\expandafter\map\romannumeral\trim}
        \def\walk#1{\xdef\result{\expandafter\map\romannumeral\trim#1,\stop,}}
        \output{\expandafter\walk\expandafter{\unsure}\shipout\box255 }\hbox{a}\penalty-10000
        \def\after{}";
    let grow = r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6 \def\first#1#2{#1}\def\second#1#2{#2}
        \count1=\pdfuniformdeviate 100 \def\step#1{\ifnum\count1=0 \expandafter\second\else\expandafter\first\fi{}{\step{x#1},}}
        \xdef\result{\step{}}\def\after{}";
    for (source, end) in [(walk, "unforked-argument-end"), (grow, "recursion-widened")] {
        let mut config = cfg(200_000);
        config.limits.expansion_depth = 64;
        let a = Machine::analyze(source, None, &config);
        let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&end), "no {end}: {codes:?}");
        let result = crate::support::last_body(&a, "result");
        assert!(!result.is_empty() && !result.trim_end().ends_with(','), "{result}");
        assert!(crate::support::definition(&a, "after").is_some(), "the run reads on");
    }
}

/// TeX makes `{[a]}b,` of the mark `a,b` when the unknown text holds the comma.
#[test]
fn an_argument_end_no_path_takes_leaves_the_expansion_unknown() {
    let rows = [
        ("no choice left", 0, r"\walk"),
        ("a page being made", 8, r"\output{\walk\shipout\box255 }\hbox{a}\penalty-10000"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |(_, choices, run)| {
            let source = format!(
                r"\catcode`\{{=1 \catcode`\}}=2 \catcode`\#=6
                \count1=\pdfuniformdeviate 100 \marks\count1{{a,b}}\setbox\count1\hbox{{}}\setbox2\vsplit\count1 to 1pt
                \edef\unsure{{\splitfirstmarks0 }}\def\item#1,{{{{\apply#1,\wrap}}}}\def\apply#1,#2{{#2{{#1}}}}\def\wrap#1{{[#1]}}
                \def\walk{{\xdef\result{{\expandafter\item\unsure,}}}}{run} \def\after{{}}"
            );
            let mut config = cfg(200_000);
            config.limits.choices = *choices;
            let a = Machine::analyze(&source, None, &config);
            let errors = ["extra-right-brace", "runaway-argument", "argument-ends-in-unknown"];
            if let Some(d) = a.facts.diagnostics.iter().find(|d| errors.contains(&d.code.as_str())) {
                return Some(format!("{}: {}", d.code, d.message));
            }
            let result = crate::support::last_body(&a, "result");
            let known = result.is_empty() || result.contains('[') || result.trim_end().ends_with([',', '}']);
            if known {
                return Some(format!("TeX may make another text than {result}"));
            }
            crate::support::definition(&a, "after").is_none().then(|| "the run stopped".into())
        },
    );
}

#[test]
fn a_summarized_loop_leaves_the_rest_of_the_document_read() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("termination/rest-read"));
    std::fs::write(dir.join("rest.tex"), r"\def\reached{yes}").unwrap();
    let source = format!(
        r"\documentclass{{article}}
\countdef\n=9 \n=\pdfelapsedtime
\def\a{{\ifnum\count1<\n \advance\count1 1 \begingroup\expandafter\a\fi}}
\begin{{document}}
\a{{}}
\input{{{}/rest.tex}}
\ifdefined\reached \else\errmessage{{not reached}}\fi
\end{{document}}",
        crate::support::tex_path(&dir)
    );
    let cfg = Config {
        cache: satex::project::config::Cache { dir: Some(dir.join("cache")), document: false, ..Default::default() },
        load: satex::project::config::Load { packages: true, classes: true, ..Default::default() },
        ..crate::support::config()
    };
    crate::support::seed_kernel(&cfg);
    let analysis = Machine::analyze(&source, None, &cfg);
    let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(!codes.contains(&"analysis-ended-early"), "{codes:?}");
    let ends = codes.iter().any(|c| matches!(*c, "recursion-widened" | "undecided-loop"));
    assert!(ends, "the loop is joined or summarized: {codes:?}");
    let reached = analysis.facts.diagnostics.iter().any(|d| d.message.contains("not reached"));
    assert!(!reached, "the second file was not read");
    assert!(analysis.files.iter().any(|f| f.path.ends_with("rest.tex")), "rest.tex is read");
}

#[test]
fn a_summarized_loop_consumes_no_source_text() {
    if !crate::support::installed() {
        return;
    }
    let source = r"\documentclass{article}
\countdef\n=9 \n=\pdfelapsedtime
\def\a{\ifnum\count1<\n \advance\count1 1 \begingroup\expandafter\a\fi}
\begin{document}
\a{}
Plain text after the loop.
\section{After}\label{sec:after}
\end{document}";
    let dir = crate::support::tmp_root().join("termination/no-gobble");
    let cfg = Config {
        cache: satex::project::config::Cache {
            dir: Some(crate::support::scratch_dir(dir)),
            document: false,
            ..Default::default()
        },
        load: satex::project::config::Load { packages: true, classes: true, ..Default::default() },
        ..crate::support::config()
    };
    crate::support::seed_kernel(&cfg);
    let analysis = Machine::analyze(source, None, &cfg);
    let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    let ends = codes.iter().any(|c| matches!(*c, "recursion-widened" | "undecided-loop"));
    assert!(ends, "the loop is joined or summarized: {codes:?}");
    assert!(!codes.contains(&"analysis-ended-early"), "{codes:?}");
    let label = analysis.interner.lookup("r@sec:after").or_else(|| analysis.interner.lookup("sec:after"));
    let seen = format!("{:?}", analysis.facts.diagnostics).contains("sec:after")
        || label.is_some()
        || analysis.document_depth.is_some();
    assert!(seen, "the \\section after the loop is read: {codes:?}");
}

mod line_guard {
    use satex::analysis::machine::{Analysis, Machine};

    const LINE: u64 = 100_000;
    const HEAD: &str =
        "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\count1=\\pdfelapsedtime \\edef\\u{\\the\\count1}";

    fn run(defs: &str, call: &str, alone: bool) -> Analysis {
        let mut cfg = super::cfg(1_000_000_000);
        cfg.limits.line_steps = LINE;
        cfg.limits.seconds = 600; // a backstop: the step bound below is what the test checks
        if alone {
            let l = &mut cfg.limits;
            (l.widen_after, l.cycle_after, l.recursion_depth, l.expansion_depth) =
                (u16::MAX, u16::MAX, u16::MAX, u16::MAX);
            (l.call_summary_after, l.site_expansions, l.repeat_failures) = (0, u32::MAX, u32::MAX);
            (l.expansion_stack, l.held_tokens, l.site_forks) = (usize::MAX, usize::MAX, 0);
        }
        let source = format!("{HEAD}\n{defs}\n{call}{call}\\def\\Lost{{}}\n\\def\\Next{{}}\n");
        let lines = source.lines().count() as u64;
        let a = Machine::analyze(&source, None, &cfg);
        assert!(a.steps <= lines * 3 * LINE + 10_000, "{} steps over the bound", a.steps);
        a
    }

    fn check(defs: &str, call: &str) {
        for alone in [false, true] {
            let a = run(defs, call, alone);
            let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
            let defined = |name: &str| a.facts.defs.iter().any(|d| a.interner.name(d.name) == name);
            assert!(defined("Next"), "the next line is read ({alone}): {codes:?}");
            assert!(!a.exhausted, "{codes:?}");
            if alone {
                assert!(codes.contains(&"line-budget-cut") && codes.contains(&"stalled-line-skipped"), "{codes:?}");
                assert!(!crate::support::defined(&a, "Lost"), "{codes:?}");
            }
        }
    }

    #[test]
    fn endless_recursion_on_an_unknown_test() {
        check("\\def\\x{\\advance\\count2 1 \\ifx\\u\\relax\\expandafter\\x\\else\\expandafter\\x\\fi}", "\\x");
    }

    #[test]
    fn char_loop_over_unknown_text_of_unknown_length() {
        check("\\def\\c#1{\\expandafter\\c\\u#1}", "\\expandafter\\c\\u");
    }

    #[test]
    fn recursion_inside_setbox() {
        check("\\def\\r{\\advance\\count2 1 \\r}", "\\setbox0\\hbox{\\r}");
    }

    #[test]
    fn a_write_to_any_of_many_saved_registers() {
        let mut cfg = super::cfg(1_000_000_000);
        cfg.limits.memory = bytesize::ByteSize::mib(600);
        let source = format!(
            "{HEAD}\\begingroup\n\\count2=0\n\\def\\l{{\\toks\\count2{{a}}\\advance\\count2 1 \
             \\ifnum\\count2<6000 \\expandafter\\l\\fi}}\\l\n\\count3=\\pdfuniformdeviate 6000 \\relax\n\
             \\ifnum\\count1=7 \\global\\toks\\count3{{b}}\\fi\n\\edef\\In{{\\the\\toks5}}\\endgroup\n\
             \\edef\\Out{{\\the\\toks5}}\\def\\Next{{}}\n"
        );
        let a = Machine::analyze(&source, None, &cfg);
        assert!(!a.exhausted, "{:?}", a.limits.iter().map(|hit| hit.key).collect::<Vec<_>>());
        assert!(crate::support::defined(&a, "Next"));
        for name in ["In", "Out"] {
            assert!(!["a", "b", ""].contains(&crate::support::body(&a, name).as_str()), "\\{name}");
        }
    }

    #[test]
    fn endless_loop_in_an_edef() {
        check("\\def\\l{\\ifnum\\count1>0 x\\expandafter\\l\\else\\expandafter\\l\\fi}", "\\edef\\e{\\l}");
    }
}

mod convergence {
    use satex::analysis::facts::Code;
    use satex::analysis::machine::{Analysis, Machine};
    use satex::project::config::Config;

    fn latex(name: &str, source: &str, tune: impl Fn(&mut Config)) -> Option<Analysis> {
        if !crate::support::installed() {
            return None;
        }
        let dir = crate::support::tmp_root().join("convergence").join(name);
        let dir = crate::support::scratch_dir(dir);
        let main = dir.join("main.tex");
        std::fs::write(&main, source).expect("the document is written");
        let mut cfg = crate::support::discover(&dir);
        cfg.cache.dir = Some(dir.join("cache"));
        tune(&mut cfg);
        crate::support::seed_kernel(&cfg);
        Some(Machine::analyze(source, Some(&main), &cfg))
    }

    fn converged(a: &Analysis, forks: u64) {
        let budgets = ["limits.steps", "limits.seconds", "limits.line_steps", "limits.memory"];
        let cut: Vec<String> = a
            .facts
            .diagnostics
            .iter()
            .filter(|d| {
                d.code == Code::BudgetExhausted
                    || d.code == Code::LineBudgetCut
                    || (d.code == Code::LimitReached && budgets.iter().any(|b| d.message.contains(b)))
                    || (d.code == Code::AnalysisEndedEarly
                        && d.severity != satex::analysis::facts::Severity::Imprecision)
            })
            .map(|d| format!("{} {}", d.code, d.message))
            .collect();
        assert!(cut.is_empty(), "{cut:?}");
        let main: Vec<String> = a
            .facts
            .diagnostics
            .iter()
            .filter(|d| d.span.file == 0)
            .map(|d| format!("{}:{} {} {}", d.span.line, d.span.col, d.code, d.message))
            .collect();
        assert!(crate::support::defined(a, "SatexReachedEnd"), "the end was not reached: {main:#?}");
        assert!(a.forks <= forks, "{} forks, at most {forks} expected", a.forks);
    }

    fn document(preamble: &str, body: &str) -> String {
        format!(
            "\\documentclass{{article}}\n{preamble}\n\\AtEndDocument{{\\gdef\\SatexReachedEnd{{}}}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
        )
    }

    /// Runs `line` twenty times with `\Any` unknown and known. The unknown run reads every line whole, for at most
    /// `factor` times the steps.
    fn an_unknown_size_costs_little(name: &str, preamble: &str, line: &str, factor: u64) {
        const LINES: usize = 20;
        let run = |kind: &str, any: &str| {
            let preamble = format!("{preamble}\n\\newdimen\\Size \\newcommand\\Any{{{any}}}\\newcount\\Lines");
            let body = format!("{line}\\global\\advance\\Lines1 \n").repeat(LINES) + "\\xdef\\Read{\\the\\Lines}";
            latex(&format!("{name}-{kind}"), &document(&preamble, &body), |_| {})
        };
        let Some((known, unknown)) = run("known", "50pt").zip(run("unknown", "\\pdfuniformdeviate 6553600 sp")) else {
            return;
        };
        for a in [&known, &unknown] {
            converged(a, u64::MAX);
            assert!(a.limits.is_empty() && !a.exhausted, "{:?}", a.limits.iter().map(|h| h.key).collect::<Vec<_>>());
            assert!(crate::support::diagnosed(a, "stalled-line-skipped").is_empty());
            assert_eq!(crate::support::body(a, "Read"), LINES.to_string(), "every line is read to its end");
        }
        eprintln!("{name}: {} steps, {} known, {} forks", unknown.steps, known.steps, unknown.forks);
        assert!(unknown.steps <= factor * known.steps, "{} steps, {} known", unknown.steps, known.steps);
    }

    #[test]
    fn a_pgfmath_expression_of_an_unknown_size_reads_its_lines_whole() {
        let line = "\\Size=\\Any\\pgfmathsetmacro\\x{sqrt(\\Size)*sin(\\Size)/3+veclen(\\Size,2)}\\x";
        an_unknown_size_costs_little("pgfmath", "\\usepackage{tikz}", line, 4);
    }

    #[test]
    fn a_loop_up_to_an_unknown_size_reads_its_lines_whole() {
        let line = "\\Size=\\Any\\count0=0 \\loop\\ifdim\\Size>\\count0pt \\advance\\count0 by1 \
                    \\ifodd\\count0 a\\else b\\fi\\repeat";
        an_unknown_size_costs_little("loop", "", line, 4);
    }

    /// `\cs_new:cpe` finds each name free, so it never takes the error path that wraps a message over unknown text.
    #[test]
    fn nested_expl3_maps_defining_names_with_an_unknown_part() {
        let preamble = r"\ExplSyntaxOn
\tl_new:N \l_my_unknown_tl
\tl_set:Nx \l_my_unknown_tl { \int_eval:n { \pdfuniformdeviate 100 } }
\tl_map_inline:nn { a b c d e f } {
  \tl_map_inline:nn { g h i j k l } {
    \tl_map_inline:nn { m n o p q r } {
      \cs_new:cpe { my_ #1 ##1 ####1 \l_my_unknown_tl :n } ########1 { #1 ##1 ####1 ########1 }
    }
  }
}
\ExplSyntaxOff";
        if !crate::support::engine_defines("cs_new:cpe") {
            return;
        }
        let Some(a) = latex("expl3-maps", &document(preamble, "Text."), |_| {}) else { return };
        converged(&a, 0);
        assert!(crate::support::diagnosed(&a, "site-forks-widened").is_empty());
    }

    #[test]
    fn tikz_nodes_of_unknown_width() {
        let preamble = "\\usepackage{tikz}\n\\usetikzlibrary{positioning}";
        let body = r"\begin{tikzpicture}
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
\end{tikzpicture}";
        let Some(a) = latex("tikz-nodes", &document(preamble, body), |_| {}) else { return };
        converged(&a, TIKZ_NODES_FORKS);
    }

    const TIKZ_NODES_FORKS: u64 = 32_000;

    #[test]
    fn colorlet_of_an_unknown_pgfmath_result() {
        const NODES: u64 = 30;
        const FEW_PATHS: usize = 3;
        let body = r"\pgfmathsetmacro{\w}{1+\pdfuniformdeviate 5}
\pgfmathparse{\w*2+3}
\colorlet{c}{blue!\pgfmathresult!red}";
        let Some(a) = latex("tikz-colorlet", &document("\\usepackage{tikz}", body), |_| {}) else { return };
        converged(&a, TIKZ_NODES_FORKS / NODES);
        assert!(a.peak_paths <= FEW_PATHS, "{} paths", a.peak_paths);
    }

    #[test]
    fn colorlet_of_a_learned_pgfmath_result() {
        let body = r"\pgfmathparse{1+2}\pgfmathparse{3*4}
\pgfmathparse{(1+\pdfuniformdeviate 5)*2+3}
\colorlet{c1}{blue!\pgfmathresult!red}";
        let Some(a) = latex("colorlet-learned", &document("\\usepackage{pgfmath,xcolor}", body), |_| {}) else {
            return;
        };
        let bad: Vec<String> = (a.facts.diagnostics.iter())
            .filter(|d| d.severity == satex::analysis::facts::Severity::Unsupported)
            .map(|d| format!("{}:{} {} {}", d.span.line, d.span.col, d.code, d.message))
            .collect();
        assert!(bad.is_empty(), "{bad:#?}");
        // xcolor defines `\@namedef{\@backslashchar color@c1}` (xcolor.sty 557).
        assert!(crate::support::defined(&a, "\\color@c1"), "the color was not defined");
    }

    #[test]
    fn pgfmath_keeps_the_bound_of_a_random_operand() {
        // `\w` is in 1..5 plus a fraction, `\pgfmathresult` in 5..13 plus one.
        let body = r"\pgfmathsetmacro{\w}{1+\pdfuniformdeviate 5}
\ifdim\w pt<1pt \gdef\Wide{}\fi \ifdim\w pt>6pt \gdef\Wide{}\fi
\pgfmathparse{\w*2+3}
\ifdim\pgfmathresult pt<5pt \gdef\Wide{}\fi \ifdim\pgfmathresult pt>14pt \gdef\Wide{}\fi";
        let Some(a) = latex("pgfmath-bound", &document("\\usepackage{tikz}", body), |_| {}) else { return };
        converged(&a, TIKZ_NODES_FORKS / 30);
        assert!(crate::support::undefined(&a, "Wide"), "a result left its interval");
    }

    #[test]
    fn a_printed_dimension_keeps_its_bound_through_pgfmathsetlength() {
        let body = r"\newdimen\src \newdimen\mine \src=\dimexpr 10pt+\pdfuniformdeviate 20pt\relax
\pgfmathsetlength\mine{\the\src}
\ifdim\mine<10pt \gdef\Wide{}\fi \ifdim\mine>30pt \gdef\Wide{}\fi";
        let Some(a) = latex("pgfmath-printed-dimen", &document("\\usepackage{tikz}", body), |_| {}) else { return };
        assert!(crate::support::undefined(&a, "Wide"), "the length left its interval");
    }

    /// xcolor's `\meaning` sanitizing must give the typed digits back with category 12 (tex.web § 465).
    #[test]
    fn mixing_a_color_by_typed_digits_keeps_their_bound() {
        const FORKS: u64 = 8;
        const PATHS: usize = 2;
        let body = r"\makeatletter\edef\r{\the\numexpr\pdfuniformdeviate 5+5\relax}
\extractcolorspecs{blue!\r!red}\m\c";
        let Some(a) = latex("typed-mix", &document("\\usepackage{xcolor}", body), |_| {}) else { return };
        converged(&a, FORKS);
        assert!(a.peak_paths <= PATHS, "{} paths", a.peak_paths);
    }

    #[test]
    fn environment_named_one_of_two_ends_in_few_forks() {
        let preamble = r"\newenvironment{va}{}{}\newenvironment{vb}{}{}
\edef\which{\ifodd\pdfuniformdeviate9 va\else vb\fi}";
        let body = r"\expandafter\begin\expandafter{\which}\expandafter\end\expandafter{\which}";
        let Some(a) = latex("one-of-environment", &document(preamble, body), |_| {}) else { return };
        converged(&a, 300);
    }

    #[test]
    fn pdf_string_of_an_unknown_page_number() {
        let body = r"\makeatletter\c@page=\pdfuniformdeviate 9 \relax
\pdfstringdef\x{\thepage}
{\let\@number\@firstofone\Hy@unicodefalse\pdfstringdef\x{\thepage}}";
        let Some(a) = latex("pdfstring-page", &document(r"\usepackage{hyperref}", body), |_| {}) else { return };
        converged(&a, 32_000);
    }

    #[test]
    fn a_built_text_of_unknown_length_holds_its_end_mark() {
        let preamble = r"\ExplSyntaxOn \tl_new:N \l_x_tl \tl_build_begin:N \l_x_tl
            \int_do_while:nn { \pdfuniformdeviate 9 > 0 } { \tl_build_put_right:Nn \l_x_tl {z} }
            \tl_build_end:N \l_x_tl \ExplSyntaxOff";
        let Some(a) = latex("expl3-build", &document(preamble, "Text."), |_| {}) else { return };
        let codes = crate::support::codes(&a);
        let wrong = |c: &String| matches!(c.as_str(), "extra-right-brace" | "runaway-argument" | "raised-error");
        assert!(!codes.iter().any(wrong), "{codes:?}");
    }

    #[test]
    fn expl3_loop_to_the_elapsed_time() {
        let preamble = r"\ExplSyntaxOn
\int_new:N \l_my_i_int
\int_new:N \l_my_bound_int
\int_set:Nn \l_my_bound_int { \pdfelapsedtime }
\int_do_while:nNnn { \l_my_i_int } < { \l_my_bound_int }
  {
    \int_incr:N \l_my_i_int
    \tl_set:Nx \l_tmpa_tl { \int_use:N \l_my_i_int }
  }
\int_step_inline:nn { \l_my_bound_int } { \tl_put_right:Nn \l_tmpb_tl { #1 } }
\ExplSyntaxOff";
        let Some(a) = latex("expl3-elapsed", &document(preamble, "Text."), |_| {}) else { return };
        converged(&a, 500);
    }

    #[test]
    fn beamer_frame_with_microtype_at_an_unknown_size() {
        let source = r"\documentclass{beamer}
\usepackage{microtype}
\newdimen\mysize
\mysize=\pdfuniformdeviate 20pt
\AtEndDocument{\gdef\SatexReachedEnd{}}
\begin{document}
\begin{frame}{A title}
\fontsize{\mysize}{1.2\mysize}\selectfont
Some text with microtype protrusion and expansion.
\begin{itemize}
\item One
\item Two
\end{itemize}
\end{frame}
\end{document}
";
        let Some(a) = latex("beamer-microtype", source, |_| {}) else { return };
        converged(&a, 3_000);
    }

    /// tex.web § 372: `\csname` of an undefined name gives `\relax`, so the test is decided until such a name may be
    /// defined.
    #[test]
    fn a_csname_that_can_spell_no_defined_name_is_relax() {
        const HEAD: &str = "\\catcode`\\{=1 \\catcode`\\}=2 \\count1=\\pdfelapsedtime \\edef\\u{\\the\\count1}";
        const TEST: &str = "\\expandafter\\ifx\\csname a\\u b\\endcsname\\relax\\def\\Free{}\\else\\def\\Taken{}\\fi";
        let run = |defs: &str| {
            let a = Machine::analyze(&format!("{HEAD}{defs}{TEST}"), None, &super::cfg(1_000_000));
            (crate::support::presence(&a, "Free"), crate::support::presence(&a, "Taken"))
        };
        assert_eq!(run(""), ("1", "0"));
        assert_eq!(run("\\def\\axyb{}"), ("1", "0"));
        assert_eq!(run("\\expandafter\\def\\csname a42b\\endcsname{}"), ("?", "?"));
        assert_eq!(run("\\expandafter\\def\\csname a\\u b\\endcsname{}"), ("0", "1"));
        assert_eq!(run("\\def\\cxyd{}\\def\\xab{}"), ("1", "0"));
    }

    #[test]
    fn a_number_in_a_name_spells_only_its_values() {
        let source = "\\catcode`\\{=1 \\catcode`\\}=2
\\expandafter\\def\\csname base@0x\\endcsname{16}
\\edef\\r{\\the\\numexpr10+\\pdfuniformdeviate 80}
\\expandafter\\ifx\\csname base@\\r x\\endcsname\\relax\\def\\NotBase{}\\else\\def\\IsBase{}\\fi
\\def\\n{}\\expandafter\\def\\expandafter\\n\\expandafter{\\r}
\\expandafter\\ifx\\csname base@\\n x\\endcsname\\relax\\def\\NotBaseB{}\\else\\def\\IsBaseB{}\\fi
";
        let a = Machine::analyze(source, None, &super::cfg(1_000_000));
        for (name, defined) in [("NotBase", true), ("IsBase", false), ("NotBaseB", true), ("IsBaseB", false)] {
            assert_eq!(crate::support::defined(&a, name), defined, "{name}");
        }
    }

    #[test]
    fn a_site_past_its_fork_budget_widens_its_conditional() {
        let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\count1=\\pdfelapsedtime \\count3=0
\\def\\x{\\advance\\count2 1 \\ifnum\\count1>\\count2 \\count3=1 \\expandafter\\x\\else\\expandafter\\x\\fi}\\x
\\ifnum\\count3=0 \\def\\Zero{}\\else\\def\\One{}\\fi
\\def\\Next{}
";
        let mut cfg = super::cfg(1_000_000_000);
        let l = &mut cfg.limits;
        (l.widen_after, l.cycle_after, l.recursion_depth) = (u16::MAX, u16::MAX, u16::MAX);
        const SITE_FORKS: u32 = 64;
        (l.call_summary_after, l.site_expansions, l.site_forks) = (0, u32::MAX, SITE_FORKS);
        let a = Machine::analyze(source, None, &cfg);
        let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"site-forks-widened"), "{codes:?}");
        assert!(!codes.contains(&"line-budget-cut"), "{codes:?}");
        assert!(crate::support::defined(&a, "Next"), "{codes:?}");
        assert!(crate::support::maybe_defined(&a, "Zero") && crate::support::maybe_defined(&a, "One"), "{codes:?}");
        assert!(a.forks <= 2 * u64::from(SITE_FORKS), "{} forks", a.forks);
    }

    #[test]
    fn arms_that_meet_in_a_counted_loop_spend_no_fork_budget() {
        let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\count1=\\pdfelapsedtime
\\def\\x{\\ifnum\\count1>\\count2 \\count3=1 \\fi\\advance\\count2 1 \\ifnum\\count2<100 \\expandafter\\x\\fi}\\x
\\edef\\R{\\the\\count2}
";
        let mut cfg = super::cfg(1_000_000);
        cfg.limits.site_forks = 4;
        let a = Machine::analyze(source, None, &cfg);
        let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(!codes.contains(&"site-forks-widened"), "{codes:?}");
        assert_eq!(crate::support::body(&a, "R"), "100", "{codes:?}");
    }

    #[test]
    fn a_widened_conditional_keeps_an_alias_after_an_expandafter_separator() {
        let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\count1=\\pdfelapsedtime
\\let\\sep\\let \\let\\value\\number
\\def\\x{\\advance\\count2 1 \\ifnum\\count1>\\count2 \\expandafter\\sep\\value 0 \\expandafter\\x\\else\\expandafter\\x\\fi}\\x
\\edef\\Check{\\value 12}
";
        let mut cfg = super::cfg(1_000_000_000);
        let l = &mut cfg.limits;
        (l.widen_after, l.cycle_after, l.recursion_depth) = (u16::MAX, u16::MAX, u16::MAX);
        (l.call_summary_after, l.site_expansions, l.site_forks) = (0, u32::MAX, 4);
        let a = Machine::analyze(source, None, &cfg);
        let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"site-forks-widened"), "{codes:?}");
        assert_eq!(crate::support::body(&a, "Check"), "12", "{codes:?}");
    }

    #[test]
    fn a_widened_conditional_keeps_an_alias_after_a_delimiting_separator() {
        let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\count1=\\pdfelapsedtime
\\let\\sep\\let \\let\\stop\\relax \\def\\m#1\\sep#2\\sep{#1}
\\def\\x{\\advance\\count2 1 \\ifnum\\count1>\\count2 \\m 1\\sep 2\\sep\\stop \\expandafter\\x\\else\\expandafter\\x\\fi}\\x
\\edef\\Check{\\ifx\\stop\\relax y\\else n\\fi}
";
        let mut cfg = super::cfg(1_000_000_000);
        let l = &mut cfg.limits;
        (l.widen_after, l.cycle_after, l.recursion_depth) = (u16::MAX, u16::MAX, u16::MAX);
        (l.call_summary_after, l.site_expansions, l.site_forks) = (0, u32::MAX, 4);
        let a = Machine::analyze(source, None, &cfg);
        let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"site-forks-widened"), "{codes:?}");
        assert_eq!(crate::support::body(&a, "Check"), "y", "{codes:?}");
    }

    #[test]
    fn a_test_of_a_register_plus_a_constant_narrows_the_register() {
        let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\count1=\\pdfuniformdeviate 16\\relax
\\ifcase\\numexpr\\count1-10\\relax \\def\\C{y}\\or\\def\\C{y}\\or\\def\\C{y}\\or\\def\\C{y}\\or\\def\\C{y}\\or\\def\\C{y}\\else\\edef\\C{\\ifnum\\count1<10 y\\else n\\fi}\\fi
\\ifnum\\numexpr\\count1-10\\relax<0 \\edef\\D{\\ifnum\\count1<10 y\\else n\\fi}\\else\\edef\\D{\\ifnum\\count1>9 y\\else n\\fi}\\fi
";
        let a = Machine::analyze(source, None, &super::cfg(1_000_000_000));
        assert_eq!(crate::support::body(&a, "D"), "y");
        assert_eq!(crate::support::body(&a, "C"), "y");
    }

    const WRAP_STEPS: u64 = 2_000_000;
    const WRAP_FORKS: u64 = 200;

    fn wrapped(name: &str, value: &str, call: &str) -> Option<Analysis> {
        let preamble = format!(
            r"\ExplSyntaxOn
\msg_new:nnn {{ my }} {{ x }} {{ The~value~'#1'~is~not~one~I~know~of,~so~I~wrap~it~over~lines~here~and~'#2'. }}
\tl_set:Ne \l_my_tl {{ {value} }}
{call}
\ExplSyntaxOff"
        );
        latex(name, &document(&preamble, "Text."), |_| {})
    }

    fn wrap_document(name: &str, value: &str, call: &str) {
        let Some(a) = wrapped(name, value, call) else { return };
        converged(&a, WRAP_FORKS);
        assert!(a.steps <= WRAP_STEPS, "{} steps, at most {WRAP_STEPS} expected", a.steps);
        let unsupported: Vec<&str> = a
            .facts
            .diagnostics
            .iter()
            .filter(|d| d.severity == satex::analysis::facts::Severity::Unsupported)
            .map(|d| d.code.as_str())
            .collect();
        assert_eq!(unsupported, Vec::<&str>::new());
    }

    #[test]
    fn a_message_wrapped_over_one_of_several_texts_converges() {
        wrap_document(
            "iow-wrap-one-of",
            r"\int_case:nnF { \pdfuniformdeviate 4 } { {0}{a~b} {1}{d} {2}{ccccccccccccccccccc} } { \c_space_tl }",
            r"\msg_warning:nnee { my } { x } { \l_my_tl } { \l_my_tl \l_my_tl }",
        );
    }

    #[test]
    fn a_message_wrapped_over_one_of_several_texts_ends_on_its_line() {
        let Some(a) = wrapped(
            "iow-wrap-one-of-line",
            r"\int_case:nnF { \pdfuniformdeviate 4 } { {0}{a~b} {1}{d} {2}{ccccccccccccccccccc} } { \c_space_tl }",
            r"\msg_warning:nnee { my } { x } { \l_my_tl } { \l_my_tl \l_my_tl }",
        ) else {
            return;
        };
        let read_on = ["runaway-argument", "file-ended", "unbalanced-file", "unbalanced-conditional", "missing-end"];
        let found: Vec<&str> =
            a.facts.diagnostics.iter().map(|d| d.code.as_str()).filter(|c| read_on.contains(c)).collect();
        assert_eq!(found, Vec::<&str>::new());
        assert!(crate::support::defined(&a, "SatexReachedEnd"));
    }

    #[test]
    fn a_message_wrapped_over_unknown_chunks_long_words_and_spaces_converges() {
        wrap_document(
            "iow-wrap-edge",
            r"\int_if_odd:nTF { \pdfuniformdeviate 4 } { a~b } { \int_if_odd:nTF { \pdfuniformdeviate 4 } { d~~~e } { ccccccccccccccccccc } }",
            r"\msg_warning:nnee { my } { x } { \l_my_tl ~ \int_eval:n { \pdfuniformdeviate 99 } ~ \l_my_tl }
  { averyveryverylongwordwithoutanyspaceinitthatrunsfarpastthelinewidthofseventynineletters ~~ \l_my_tl }",
        );
    }

    fn wrap_call(name: &str, text: &str, assume: bool) -> Option<Analysis> {
        if !crate::support::engine_defines("cs_gset:Npe") {
            return None;
        }
        let preamble = format!(
            r"\ExplSyntaxOn
\int_new:N \g_my_int
\tl_set:Ne \l_my_tl {{ \int_eval:n {{ \pdfuniformdeviate 99 }} }}
\iow_wrap:nnnN {{ {text} }} {{ }} {{ \int_gset:Nn \g_my_int {{ 5 }} }} \iow_term:n
\cs_gset:Npe \After {{ \int_use:N \g_my_int }}
\ExplSyntaxOff"
        );
        latex(name, &document(&preamble, "Text."), |cfg| cfg.analysis.assume_messages_output_only = assume)
    }

    fn assumed(a: &Analysis) -> usize {
        a.facts.diagnostics.iter().filter(|d| d.code == Code::MessageOutputOnly).count()
    }

    #[test]
    fn a_wrap_over_unknown_text_is_assumed_output_only() {
        let Some(a) = wrap_call(
            "iow-assume-unknown",
            r"value~\l_my_tl~and~more~words~than~fit~on~one~line~of~the~terminal~here",
            true,
        ) else {
            return;
        };
        converged(&a, WRAP_FORKS);
        assert_eq!(assumed(&a), 1);
        assert_eq!(crate::support::body(&a, "After"), "5");
        assert!(crate::support::defined(&a, "SatexReachedEnd"));
    }

    #[test]
    fn a_wrap_over_known_text_runs_for_real() {
        let Some(a) =
            wrap_call("iow-assume-known", r"value~and~more~words~than~fit~on~one~line~of~the~terminal~here", true)
        else {
            return;
        };
        assert_eq!(assumed(&a), 0);
        assert_eq!(crate::support::body(&a, "After"), "5");
    }

    #[test]
    fn a_wrap_without_the_assumption_runs_for_real() {
        let Some(a) = wrap_call("iow-assume-off", r"value~\l_my_tl", false) else { return };
        assert_eq!(assumed(&a), 0);
        assert_eq!(crate::support::body(&a, "After"), "5");
        assert!(crate::support::defined(&a, "SatexReachedEnd"));
    }

    #[test]
    fn a_widened_conditional_may_clear_a_loop_flag() {
        let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6
\\def\\stop{\\let\\ifgo\\iffalse}\\let\\ifgo\\iftrue
\\def\\x{\\ifgo\\ifnum\\pdfuniformdeviate2=0 \\stop\\fi\\expandafter\\x\\fi}\\x
\\def\\Next{}
";
        let mut cfg = super::cfg(20_000_000);
        cfg.limits.site_forks = 1;
        let a = Machine::analyze(source, None, &cfg);
        let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(codes.contains(&"undecided-condition"), "{codes:?}");
        assert!(!codes.contains(&"line-budget-cut"), "{codes:?}");
        assert!(crate::support::defined(&a, "Next"), "{codes:?}");
    }
}

fn look_ahead_cut(calls: usize) -> (Vec<String>, Vec<(u32, u32)>) {
    let mut cfg = Config {
        load: satex::project::config::Load { packages: false, classes: false, ..Default::default() },
        ..crate::support::config()
    };
    cfg.limits.line_steps = JOB_BUDGET;
    let looks: &str = &"\\h{V}".repeat(calls);
    let source = [
        "\\makeatletter\\def\\h{\\@ifstar\\hh\\hh}\\def\\hh#1{\\@ifnextchar[\\relax\\relax}\\makeatother\n\\h*{T}\\h{U}",
        looks,
        " x \\newcommand\\foo{x}\\foo\n",
    ];
    let analysis = Machine::analyze(&source.concat(), None, &cfg);
    let never = analysis
        .facts
        .expansions
        .iter()
        .filter(|e| e.meaning == satex::analysis::facts::MeaningKind::Undefined)
        .map(|e| analysis.interner.name(e.name).to_string())
        .collect();
    let cuts = analysis
        .facts
        .diagnostics
        .iter()
        .filter(|d| d.code == Code::LineBudgetCut)
        .map(|d| (d.span.line, d.span.col))
        .collect();
    (never, cuts)
}

const LOOK_AHEAD_LINE: u32 = 2;

const JOB_BUDGET: u64 = 6_000;

const LOOK_AHEAD_CALLS: usize = 400;

const PARAGRAPH_CALLS: usize = 1;

#[test]
fn cut_after_a_look_ahead_keeps_earlier_definitions() {
    let (never, cuts) = look_ahead_cut(LOOK_AHEAD_CALLS);
    assert!(cuts.iter().any(|&(line, _)| line == LOOK_AHEAD_LINE), "no cut in the look-ahead: {cuts:?}");
    assert!(never.is_empty(), "undefined on an exact path: {never:?}");
}

#[test]
fn a_cut_where_a_paragraph_starts_keeps_later_definitions() {
    let (never, cuts) = look_ahead_cut(PARAGRAPH_CALLS);
    assert!(cuts.iter().any(|&(line, _)| line == LOOK_AHEAD_LINE), "no cut on the line: {cuts:?}");
    assert!(never.is_empty(), "undefined on an exact path: {never:?} (cuts {cuts:?})");
}

#[test]
fn lint_probes_stop_at_the_run_deadline() {
    let mut cfg = crate::support::config();
    cfg.limits.seconds = 60;
    let a = satex::analysis::machine::Machine::analyze("\\def\\foo#1#2{#1}\n\\foo ab\n", None, &cfg);
    let foo = a.interner.lookup("foo").expect("defined");
    let past = Instant::now() - Duration::from_secs(cfg.limits.seconds + 1);
    let cut = satex::analysis::probe::within_run(Some(past), || {
        satex::analysis::probe::probe(&a, foo, satex::analysis::probe::State::End)
    });
    assert!(cut.as_ref().is_none_or(|p| !p.complete), "{cut:?}");
    assert!(satex::analysis::probe::probe(&a, foo, satex::analysis::probe::State::End).is_some_and(|p| p.complete));
}

#[test]
fn a_cut_before_a_pending_fi_in_the_output_routine_ends() {
    const LINE: u64 = 2_000;
    const PHASES: u64 = 512;
    let root = crate::support::tmp_root().join("satex-termination").join("pending-fi");
    let (doc, lib) = (root.join("doc"), root.join("lib"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&doc).unwrap();
    std::fs::create_dir_all(&lib).unwrap();
    let main = doc.join("main.tex");
    let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\count1=\\pdfelapsedtime \\input ../lib/p\n\
                  \\ifnum\\count1>0 \\def\\m{}\\else\\let\\m\\relax\\fi\n\
                  \\output={\\b\\setbox0\\box255 \\deadcycles0 }\n\
                  \\hsize100pt \\vsize100pt \\ifnum1=1 \\hbox{}\\penalty-10000\n\\def\\Next{}\n";
    std::fs::write(&main, source).unwrap();
    let mut cfg = Config {
        engine: Some(Engine::PdfTeX),
        kernel: Some(Kernel::None),
        load: satex::project::config::Load { inputs: true, ..Default::default() },
        ..crate::support::config()
    };
    let l = &mut cfg.limits;
    l.line_steps = LINE;
    (l.widen_after, l.cycle_after, l.recursion_depth, l.expansion_depth) = (u16::MAX, u16::MAX, u16::MAX, u16::MAX);
    (l.call_summary_after, l.site_expansions, l.repeat_failures, l.site_forks) = (0, u32::MAX, u32::MAX, 0);
    let bound = crate::support::under_load(Duration::from_secs(30));
    for pad in LINE - PHASES..LINE {
        let body = "\\relax".repeat(pad as usize);
        std::fs::write(lib.join("p.tex"), format!("\\def\\b{{{body}\\count2=1\\m\\fi}}\n")).unwrap();
        let (done, ended) = mpsc::channel();
        let (cfg, main, source) = (cfg.clone(), main.clone(), source.to_string());
        std::thread::spawn(move || {
            let _ = done.send(Machine::analyze(&source, Some(&main), &cfg).steps);
        });
        assert!(ended.recv_timeout(bound).is_ok(), "{pad} steps of padding: no end within {bound:?}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

const KEPT_CALL_STEPS: u32 = 500;

fn memo_runs(source: &str) -> [satex::analysis::machine::Analysis; 2] {
    let source = format!("{}{source}", crate::support::PRELUDE);
    [KEPT_CALL_STEPS, 0].map(|memo| {
        let mut cfg = cfg(1_000_000_000);
        cfg.limits.call_memo_steps = memo;
        Machine::analyze(&source, None, &cfg)
    })
}

fn expansion_counts(a: &satex::analysis::machine::Analysis) -> Vec<(u32, u32, u32)> {
    let mut c: Vec<_> = a.facts.expansions.iter().map(|e| (e.span.line, e.span.col, e.count)).collect();
    c.sort();
    c
}

#[test]
fn a_full_record_stack_still_stops_long_runs() {
    let source = format!(
        "{}\\countdef\\n=10
\\def\\step{{\\advance\\n 1 \\ifnum\\n<3000 \\expandafter\\step\\fi}}
\\def\\upto#1{{\\n=0 \\step\\xdef\\got{{\\the\\n}}}}
\\upto{{a}}\\upto{{a}}\\upto{{a}}\\upto{{a}}
",
        crate::support::PRELUDE
    );
    let run = |longest: u64| {
        let mut cfg = cfg(1_000_000_000);
        (cfg.limits.call_rec_depth, cfg.limits.call_memo_longest) = (2, longest);
        Machine::analyze(&source, None, &cfg)
    };
    let (long, short) = (run(1_000_000), run(1_000));
    assert!(long.call_memo[0] > 0, "{:?} kept, replayed, saved", long.call_memo);
    assert_eq!(short.call_memo[0], 0, "{:?} kept, replayed, saved", short.call_memo);
    assert!(crate::support::defined(&short, "got"));
}

#[test]
fn a_repeated_call_applies_its_kept_effect() {
    let [kept, ran] = memo_runs(
        "\\countdef\\n=10
\\def\\upto#1{{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<#1 \\expandafter\\step\\fi}\\step\\xdef\\got{\\the\\n}}}
\\upto{300}\\upto{300}\\upto{300}\\upto{300}\\upto{300}
\\gdef\\got{0}\\upto{300}
\\def\\three{300}\\ifx\\got\\three\\def\\Kept{}\\else\\def\\Lost{}\\fi
",
    );
    for a in [&kept, &ran] {
        assert!(crate::support::defined(a, "Kept") && !crate::support::maybe_defined(a, "Lost"));
    }
    // The first call is only noted and the second keeps, so four of six replay.
    assert_eq!(kept.call_memo[1], 4, "{:?} kept, replayed, saved", kept.call_memo);
    assert!(kept.steps * 3 <= ran.steps * 2, "{} steps kept, {} run", kept.steps, ran.steps);
}

#[test]
fn nested_replays_count_the_steps_a_run_takes() {
    let [kept, ran] = memo_runs(
        "\\countdef\\n=10 \\countdef\\m=11
\\def\\upto#1{{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<#1 \\expandafter\\step\\fi}\\step\\global\\m=\\n}}
\\def\\outer#1{{\\upto{#1}\\upto{#1}\\xdef\\got{\\the\\m}}}
\\upto{300}\\upto{300}
\\outer{300}\\outer{300}\\outer{300}\\outer{300}
",
    );
    assert!(kept.call_memo[1] >= 4, "{:?} kept, replayed, saved", kept.call_memo);
    let apart = kept.tex_steps().abs_diff(ran.tex_steps());
    assert!(apart <= kept.call_memo[1], "{apart} steps apart for {:?}", kept.call_memo);
}

fn environments_met(a: &satex::analysis::machine::Analysis) -> Vec<String> {
    let mut met: Vec<_> =
        a.facts.occurrences.iter().map(|o| format!("{:?} {} {}:{}", o.kind, o.key, o.span.line, o.span.col)).collect();
    met.sort();
    met
}

#[test]
fn a_call_with_groups_replays_in_another_environment() {
    let names = ["a", "b", "c", "d", "e", "f", "g", "h"];
    for (open, close) in
        [("{", "}"), (r"\begingroup ", r"\endgroup"), (r"\begingroup\def\@currenvir{list}", r"\endgroup")]
    {
        let calls: String = names.iter().map(|n| format!(r"\in{{{n}}}")).collect();
        let [kept, ran] = memo_runs(&format!(
            r"\catcode`\@=11 \countdef\n=10
\def\step{{\advance\n 1 \ifnum\n<300 \expandafter\step\fi}}
\def\work{{{open}\n=0 \step\xdef\got{{\the\n}}{close}}}
\def\in#1{{\begingroup\def\@currenvir{{#1}}\work\endgroup}}
{calls}
"
        ));
        assert!(kept.call_memo[1] >= names.len() as u64 - 2, "{open}: {:?} kept, replayed, saved", kept.call_memo);
        assert_eq!(environments_met(&kept), environments_met(&ran), "{open}");
        assert_eq!(expansion_counts(&kept), expansion_counts(&ran), "{open}");
    }
}

#[test]
fn a_replayed_call_types_the_tokens_of_its_arguments() {
    let [kept, ran] = memo_runs(
        "\\countdef\\n=10
\\def\\upto#1{{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<#1 \\expandafter\\step\\fi}\\step}}
\\upto{300}\\upto{300}\\upto{300}
",
    );
    assert!(kept.call_memo[1] > 0, "{:?} kept, replayed, saved", kept.call_memo);
    let types = |a: &satex::analysis::machine::Analysis| {
        let mut typed: Vec<String> =
            a.facts.types.iter().map(|(at, ty)| format!("{}:{} {ty:?}", at.line, at.col)).collect();
        typed.sort();
        typed
    };
    assert!(!types(&ran).is_empty(), "the arguments are typed");
    assert_eq!(types(&kept), types(&ran));
}

#[test]
fn kept_effects_stay_within_their_bytes() {
    let source = format!(
        "{}\\countdef\\n=10
\\def\\upto#1{{{{\\n=0 \\def\\step{{\\advance\\n 1 \\ifnum\\n<#1 \\expandafter\\step\\fi}}\\step\\xdef\\got{{\\the\\n}}}}}}
{}",
        crate::support::PRELUDE,
        "\\upto{300}\\upto{301}".repeat(4)
    );
    let replays = |bytes: u64| {
        let mut cfg = cfg(1_000_000_000);
        cfg.limits.call_memo_steps = KEPT_CALL_STEPS;
        cfg.limits.call_memo_bytes = bytesize::ByteSize::b(bytes);
        Machine::analyze(&source, None, &cfg).call_memo
    };
    let roomy = replays(cfg(1).limits.call_memo_bytes.as_u64());
    assert!(roomy[1] >= 4, "{roomy:?} kept, replayed, saved");
    let tight = replays(1);
    assert_eq!(tight[1], 0, "{tight:?} kept, replayed, saved");
}

#[test]
fn a_full_memo_drops_the_least_recently_used_effect() {
    let run = |body: &str, bytes: u64| {
        let source = format!(
            "{}\\countdef\\r=11
\\def\\cnt#1{{\\ifnum#1<600 \\expandafter\\cnt\\expandafter{{\\the\\numexpr#1+1\\expandafter}}\\else#1\\fi}}
\\def\\upto#1{{{{\\global\\r=\\cnt{{#1}}\\relax}}}}
{body}",
            crate::support::PRELUDE
        );
        let mut cfg = cfg(1_000_000_000);
        cfg.limits.call_memo_steps = KEPT_CALL_STEPS;
        cfg.limits.call_memo_bytes = bytesize::ByteSize::b(bytes);
        Machine::analyze(&source, None, &cfg).call_memo[1]
    };
    // An effect larger than the room is kept alone, so the room for two is measured.
    let two = |bytes| run("\\upto{300}\\upto{300}\\upto{301}\\upto{301}\\upto{300}", bytes) > 0;
    let (mut lo, mut hi) = (1, 1u64 << 24);
    assert!(two(hi));
    while lo < hi {
        let mid = (lo + hi) / 2;
        if two(mid) { hi = mid } else { lo = mid + 1 }
    }
    let rounds = 4;
    let others: String = (1..=rounds).map(|i| format!("\\upto{{30{i}}}\\upto{{30{i}}}\\upto{{300}}")).collect();
    let replays = run(&format!("\\upto{{300}}\\upto{{300}}{others}"), lo);
    assert_eq!(replays, rounds, "`\\upto{{300}}` replays in every round");
}

#[test]
fn a_replay_counts_the_expansions_its_run_made() {
    let [kept, ran] = memo_runs(
        "\\def\\cnt#1{\\ifnum#1<600 \\expandafter\\cnt\\expandafter{\\the\\numexpr#1+1\\expandafter}\\else#1\\fi}
\\countdef\\r=11 \\def\\upto{{\\global\\r=\\cnt{300}\\relax}}
\\upto\\upto\\upto\\upto
",
    );
    assert_eq!(kept.call_memo[1], 2, "{:?} kept, replayed, saved", kept.call_memo);
    assert!(expansion_counts(&ran).iter().any(|c| c.2 >= 4 * 300), "the loop's sites count every round");
    assert_eq!(expansion_counts(&kept), expansion_counts(&ran));
}

#[test]
fn a_replayed_call_counts_the_uses_of_the_kept_calls_inside() {
    let [kept, ran] = memo_runs(
        "\\def\\cnt#1{\\ifnum#1<600 \\expandafter\\cnt\\expandafter{\\the\\numexpr#1+1\\expandafter}\\else#1\\fi}
\\countdef\\r=11 \\countdef\\s=12 \\def\\upto{{\\global\\r=\\cnt{300}\\relax}}
\\def\\outer{{\\upto\\upto\\global\\s=\\cnt{400}\\relax}}
\\upto\\upto\\outer\\outer\\outer\\outer
",
    );
    assert!(kept.call_memo[1] >= 3, "{:?} kept, replayed, saved", kept.call_memo);
    assert_eq!(expansion_counts(&kept), expansion_counts(&ran));
}

#[test]
fn replays_in_a_row_and_a_call_right_after_one_count_their_own_uses() {
    let [kept, ran] = memo_runs(
        "\\def\\cnt#1{\\ifnum#1<600 \\expandafter\\cnt\\expandafter{\\the\\numexpr#1+1\\expandafter}\\else#1\\fi}
\\countdef\\r=11 \\countdef\\s=12 \\def\\upto{{\\global\\r=\\cnt{300}\\relax}}
\\def\\tail{{\\global\\s=\\cnt{450}\\relax}}
\\def\\after{{\\upto\\upto\\tail\\upto}}
\\upto\\upto\\tail\\tail\\after\\after\\after\\after
",
    );
    assert!(kept.call_memo[1] >= 6, "{:?} kept, replayed, saved", kept.call_memo);
    assert_eq!(expansion_counts(&kept), expansion_counts(&ran));
}

#[test]
fn a_call_met_again_from_one_site_counts_its_own_uses() {
    let [kept, ran] = memo_runs(
        "\\def\\cnt#1{\\ifnum#1<600 \\expandafter\\cnt\\expandafter{\\the\\numexpr#1+1\\expandafter}\\else#1\\fi}
\\countdef\\r=11 \\def\\upto{{\\global\\r=\\cnt{300}\\relax}}
\\def\\lp#1{\\upto\\ifnum#1>0 \\expandafter\\lp\\expandafter{\\the\\numexpr#1-1\\expandafter}\\fi}
\\lp{6}
",
    );
    assert!(kept.call_memo[1] > 0, "{:?} kept, replayed, saved", kept.call_memo);
    assert_eq!(expansion_counts(&kept), expansion_counts(&ran));
}

#[test]
fn each_variant_of_a_call_kept_in_three_states_replays() {
    let replays = |trailing: &str| {
        let [kept, _] = memo_runs(&format!(
            "\\def\\cnt#1{{\\ifnum#1<600 \\expandafter\\cnt\\expandafter{{\\the\\numexpr#1+1\\expandafter}}\\else#1\\fi}}
\\countdef\\r=11 \\countdef\\s=12 \\def\\a{{}}\\def\\b{{x}}\\def\\c{{y}}
\\def\\v{{{{\\global\\r=\\cnt{{300}}\\relax\\ifx\\sw\\a\\global\\s=1 \\else\\ifx\\sw\\b\\global\\s=2 \\else\\global\\s=3 \\fi\\fi}}}}
\\let\\sw\\a \\v\\v \\let\\sw\\b \\v\\v \\let\\sw\\c \\v\\v {trailing}
"
        ));
        kept.call_memo[1]
    };
    let more = replays("\\let\\sw\\a \\v \\let\\sw\\b \\v \\let\\sw\\c \\v") - replays("");
    assert_eq!(more, 3, "each trailing call replays its state's variant");
}

#[test]
fn the_use_bound_counts_the_uses_a_run_met() {
    let source = format!(
        "{}\\def\\cnt#1{{\\ifnum#1<600 \\expandafter\\cnt\\expandafter{{\\the\\numexpr#1+1\\expandafter}}\\else#1\\fi}}
\\countdef\\r=11 \\def\\upto{{{{\\global\\r=\\cnt{{300}}\\relax}}}}
\\upto\\upto\\upto\\upto
",
        crate::support::PRELUDE
    );
    let kept = |uses: u32| {
        let mut cfg = cfg(1_000_000_000);
        (cfg.limits.call_memo_steps, cfg.limits.call_memo_uses) = (KEPT_CALL_STEPS, uses);
        Machine::analyze(&source, None, &cfg).call_memo[0]
    };
    assert!(kept(65_536) > 0, "kept under the default bound");
    assert_eq!(kept(300), 0, "a run of 300 rounds met more than 300 uses");
}

#[test]
fn a_kept_variant_in_use_outlives_older_ones() {
    let source = format!(
        "{}\\countdef\\m=11 \\countdef\\r=12
\\def\\cnt#1{{\\ifnum#1<600 \\expandafter\\cnt\\expandafter{{\\the\\numexpr#1+1\\expandafter}}\\else#1\\fi}}
\\def\\upto{{{{\\global\\r=\\cnt\\m\\relax}}}}
\\m=0 \\upto\\upto \\m=1 \\upto \\m=0 \\upto \\m=2 \\upto \\m=0 \\upto
\\ifnum\\r=600 \\def\\Kept{{}}\\else\\def\\Lost{{}}\\fi
",
        crate::support::PRELUDE
    );
    let mut cfg = cfg(1_000_000_000);
    cfg.limits.call_memo_steps = KEPT_CALL_STEPS;
    cfg.limits.call_memo_variants = 2;
    let a = Machine::analyze(&source, None, &cfg);
    assert!(crate::support::defined(&a, "Kept") && !crate::support::maybe_defined(&a, "Lost"));
    assert_eq!(a.call_memo[1], 2, "{:?} kept, replayed, saved", a.call_memo);
}

#[test]
fn many_variants_of_a_call_each_replay_their_own_state() {
    let states = [0, 1, 2, 3, 4, 0, 1, 4, 3, 2, 1, 0];
    let calls: String = states.iter().map(|m| format!("\\m={m} {}", "\\upto ".repeat(3))).collect();
    // Each call logs 600 plus its state, plus 5 for `\x` in odd states.
    let want: String = states.iter().map(|m| format!("{},", 600 + m + 5 * (m % 2)).repeat(3)).collect();
    let source = format!(
        "{}\\countdef\\m=11 \\countdef\\r=12 \\def\\x{{5}}\\def\\log{{}}
\\def\\cnt#1{{\\ifnum#1<600 \\expandafter\\cnt\\expandafter{{\\the\\numexpr#1+1\\expandafter}}\\else#1+\\m\\ifodd\\m+\\x\\fi\\fi}}
\\def\\work{{{{\\global\\r=\\numexpr\\cnt\\m\\relax}}}}\\def\\upto{{\\work\\xdef\\log{{\\log\\the\\r,}}}}
{calls}
\\edef\\want{{{want}}}\\ifx\\log\\want \\def\\Kept{{}}\\else\\def\\Lost{{}}\\fi
",
        crate::support::PRELUDE,
    );
    let mut cfg = cfg(1_000_000_000);
    cfg.limits.call_memo_steps = KEPT_CALL_STEPS;
    cfg.limits.call_memo_variants = 3;
    let a = Machine::analyze(&source, None, &cfg);
    assert!(crate::support::defined(&a, "Kept") && !crate::support::maybe_defined(&a, "Lost"));
    assert!(a.call_memo[1] > 0, "{:?} kept, replayed, saved", a.call_memo);
}

fn memo_states(work: &str, states: &[&str], want: &str, variants: u16) -> (u64, bool) {
    let calls: String = states.iter().map(|s| format!("{s} \\work\\xdef\\log{{\\log\\the\\r,}}\n")).collect();
    let source = format!(
        "{}\\countdef\\m=11 \\countdef\\r=12 \\countdef\\f=13 \\countdef\\g=14 \\def\\log{{}}
\\def\\cnt#1{{\\ifnum#1<600 \\expandafter\\cnt\\expandafter{{\\the\\numexpr#1+1\\expandafter}}\\else#1\\fi}}
\\def\\work{{{work}}}
\\m=99 \\work
\\def\\log{{}}
{calls}\\edef\\want{{{want}}}\\ifx\\log\\want \\def\\Kept{{}}\\else\\def\\Lost{{}}\\fi
",
        crate::support::PRELUDE,
    );
    let mut cfg = cfg(1_000_000_000);
    cfg.limits.call_memo_steps = KEPT_CALL_STEPS;
    cfg.limits.call_memo_variants = variants;
    let a = Machine::analyze(&source, None, &cfg);
    (a.call_memo[1], crate::support::defined(&a, "Kept") && !crate::support::maybe_defined(&a, "Lost"))
}

#[test]
fn kept_variants_stay_within_their_cap() {
    let work = r"{\global\r=\numexpr\cnt0+\m\relax}";
    let order: Vec<i32> = (0..10).chain((0..10).rev()).collect();
    let states: Vec<String> = order.iter().map(|m| format!("\\m={m}")).collect();
    let states: Vec<&str> = states.iter().map(String::as_str).collect();
    let want: String = order.iter().map(|m| format!("{},", 600 + m)).collect();
    assert_eq!(memo_states(work, &states, &want, 5), (5, true));
    assert_eq!(memo_states(work, &states, &want, 10), (10, true));
}

#[test]
fn a_merged_variant_replays_for_each_value_it_met() {
    let work = r"{\global\r=\numexpr\cnt0\ifnum\f>2 +100\fi\relax}";
    let states = ["\\f=1", "\\f=2", "\\f=1", "\\f=2", "\\f=3", "\\f=3", "\\f=1"];
    let want = "600,600,600,600,700,700,600,";
    assert_eq!(memo_states(work, &states, want, 1), (2, true));
}

#[test]
fn a_merge_never_covers_pairs_no_run_met() {
    let work = r"{\global\r=\numexpr\cnt0\ifnum\f=\g\else+100\fi\relax}";
    let pairs = ["\\f=1 \\g=1", "\\f=2 \\g=2", "\\f=1 \\g=2", "\\f=2 \\g=1"];
    let states: Vec<&str> = pairs.iter().chain(&pairs).copied().collect();
    let want = "600,600,700,700,".repeat(2);
    assert_eq!(memo_states(work, &states, &want, 5), (3, true));
}

#[test]
fn a_read_of_what_the_run_assigned_guards_nothing() {
    let work = r"{\def\tmp{7}\global\r=\numexpr\cnt0+\tmp\relax}";
    let states = ["\\def\\tmp{1}", "\\def\\tmp{2}", "\\def\\tmp{3}", "\\def\\tmp{4}"];
    assert_eq!(memo_states(work, &states, "607,607,607,607,", 5), (3, true));
    let work = r"{\begingroup\def\tmp{7}\endgroup\global\r=\numexpr\cnt0+\tmp\relax}";
    let states = ["\\def\\tmp{1}", "\\def\\tmp{2}", "\\def\\tmp{1}", "\\def\\tmp{2}"];
    assert_eq!(memo_states(work, &states, "601,602,601,602,", 5), (2, true));
}

#[test]
fn a_recording_past_its_uses_keeps_nothing() {
    let source = format!(
        "{}\\countdef\\n=10
\\def\\upto#1{{{{\\n=0 \\def\\step{{\\advance\\n 1 \\ifnum\\n<#1 \\expandafter\\step\\fi}}\\step\\xdef\\got{{\\the\\n}}}}}}
\\upto{{300}}\\upto{{300}}\\upto{{300}}\\upto{{300}}
",
        crate::support::PRELUDE
    );
    let replays = |uses: u32| {
        let mut cfg = cfg(1_000_000_000);
        cfg.limits.call_memo_steps = KEPT_CALL_STEPS;
        cfg.limits.call_memo_uses = uses;
        Machine::analyze(&source, None, &cfg).call_memo[1]
    };
    assert!(replays(cfg(1).limits.call_memo_uses) > 0, "the default room keeps the loop");
    assert_eq!(replays(100), 0, "300 uses do not fit in 100");
}

#[test]
fn early_misses_do_not_stop_recording_for_good() {
    let probes = usize::from(cfg(1).limits.call_memo_probes);
    let long = "\\upto{300}".repeat(probes + 6);
    let [kept, ran] = memo_runs(&format!(
        "\\countdef\\n=10
\\def\\upto#1{{{{\\n=0 \\def\\step{{\\advance\\n 1 \\ifnum\\n<#1 \\expandafter\\step\\fi}}\\step\\xdef\\got{{\\the\\n}}}}}}
{}
{long}
\\def\\three{{300}}\\ifx\\got\\three\\def\\Kept{{}}\\else\\def\\Lost{{}}\\fi
",
        "\\upto{1}".repeat(probes + 1)
    ));
    for a in [&kept, &ran] {
        assert!(crate::support::defined(a, "Kept") && !crate::support::maybe_defined(a, "Lost"));
    }
    assert!(kept.call_memo[1] >= 3, "{:?} kept, replayed, saved", kept.call_memo);
}

#[test]
fn kept_effects_that_never_stand_stop_being_recorded() {
    let calls = 100;
    let source = format!(
        "{}\\countdef\\n=10 \\countdef\\k=11 \\k=0
\\def\\upto{{{{\\n=0 {}\\global\\advance\\k 1 \\xdef\\got{{\\the\\k}}}}}}
{}
\\def\\all{{{calls}}}\\ifx\\got\\all\\def\\Done{{}}\\else\\def\\Lost{{}}\\fi
",
        crate::support::PRELUDE,
        "\\advance\\n 1 ".repeat(50),
        "\\upto".repeat(calls)
    );
    let run = |dry: u32| {
        let mut cfg = cfg(1_000_000_000);
        cfg.limits.call_memo_steps = 100;
        cfg.limits.call_memo_dry = dry;
        Machine::analyze(&source, None, &cfg)
    };
    let (dry, wet) = (run(8), run(0));
    for a in [&dry, &wet] {
        assert!(crate::support::defined(a, "Done") && !crate::support::maybe_defined(a, "Lost"));
        assert_eq!(a.call_memo[1], 0, "{:?} kept, replayed, saved", a.call_memo);
    }
    assert!(wet.call_memo[0] as usize >= calls - 2, "{:?} kept, replayed, saved", wet.call_memo);
    assert!(dry.call_memo[0] * 2 < wet.call_memo[0], "{:?} kept with, {:?} without", dry.call_memo, wet.call_memo);
}

#[test]
fn arguments_whose_kept_effects_never_stand_stop_being_recorded() {
    let calls = 200;
    let source = format!(
        "{}\\countdef\\n=10 \\countdef\\k=11 \\countdef\\m=12 \\k=0
\\def\\work#1{{{{\\n=0 {}\\if#1s\\global\\m=\\n \\else\\global\\advance\\k 1 \\xdef\\got{{\\the\\k}}\\fi}}}}
{}
\\def\\all{{{calls}}}\\ifx\\got\\all\\def\\Done{{}}\\else\\def\\Lost{{}}\\fi
",
        crate::support::PRELUDE,
        "\\advance\\n 1 ".repeat(50),
        "\\work s\\work n".repeat(calls)
    );
    let run = |dry: u32| {
        let mut cfg = cfg(1_000_000_000);
        cfg.limits.call_memo_steps = 100;
        cfg.limits.call_memo_dry = dry;
        Machine::analyze(&source, None, &cfg)
    };
    let (dry, wet) = (run(8), run(0));
    for a in [&dry, &wet] {
        assert!(crate::support::defined(a, "Done") && !crate::support::maybe_defined(a, "Lost"));
        assert!(a.call_memo[1] as usize + 4 > calls, "{:?} kept, replayed, saved", a.call_memo);
    }
    assert_eq!(dry.call_memo[1], wet.call_memo[1], "only `\\work s` replays, bounded or not");
    assert_eq!((dry.tex_steps(), expansion_counts(&dry)), (wet.tex_steps(), expansion_counts(&wet)));
    assert!(wet.call_memo[0] as usize >= calls - 2, "{:?} kept, replayed, saved", wet.call_memo);
    assert!(dry.call_memo[0] * 4 < wet.call_memo[0], "{:?} kept with, {:?} without", dry.call_memo, wet.call_memo);
}

#[test]
fn a_call_that_reads_an_unknown_value_without_a_choice_keeps_its_effect() {
    let [kept, ran] = memo_runs(
        "\\countdef\\n=10 \\countdef\\k=11 \\countdef\\r=12 \\k=\\pdfuniformdeviate 5
\\def\\upto{{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step\\global\\r=\\k \\global\\advance\\r\\n}}
\\upto\\upto\\upto\\upto\\upto
\\ifnum\\r>299 \\ifnum\\r<305 \\def\\Kept{}\\else\\def\\Lost{}\\fi\\else\\def\\Lost{}\\fi
",
    );
    for a in [&kept, &ran] {
        assert!(crate::support::defined(a, "Kept") && !crate::support::maybe_defined(a, "Lost"));
    }
    assert_eq!(kept.call_memo[1], 4, "{:?} kept, replayed, saved", kept.call_memo);
}

#[test]
fn a_run_that_names_an_unknown_value_is_not_replayed_for_another() {
    let [kept, ran] = memo_runs(
        "\\countdef\\n=10 \\countdef\\k=11
\\def\\upto{{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step\\xdef\\got{\\the\\k}}}
\\k=\\pdfuniformdeviate 5 \\upto\\upto\\upto \\let\\a\\got
\\k=\\pdfuniformdeviate 5 \\upto \\let\\b\\got
\\ifx\\a\\b \\def\\Same{}\\else\\def\\Differ{}\\fi
",
    );
    for a in [&kept, &ran] {
        assert!(crate::support::maybe_defined(a, "Differ"), "two draws were taken for one number");
    }
}

#[test]
fn a_kept_effect_replays_inside_another_conditional_and_group() {
    let [kept, ran] = memo_runs(
        "\\countdef\\n=10
\\def\\upto#1{{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<#1 \\expandafter\\step\\fi}\\step\\xdef\\got{\\the\\n}}}
\\upto{300}\\upto{300}
\\iftrue\\ifnum1=1 \\upto{300}\\fi\\fi
\\def\\three{300}\\ifx\\got\\three\\def\\Kept{}\\else\\def\\Lost{}\\fi
\\begingroup\\aftergroup\\relax\\aftergroup\\relax\\upto{300}\\endgroup
\\ifx\\got\\three\\def\\Grouped{}\\else\\def\\Lost{}\\fi
",
    );
    for a in [&kept, &ran] {
        assert!(crate::support::defined(a, "Kept") && crate::support::defined(a, "Grouped"));
        assert!(!crate::support::maybe_defined(a, "Lost"));
    }
    assert_eq!(kept.call_memo[1], 2, "{:?} kept, replayed, saved", kept.call_memo);
}

/// tex.web § 283: one global assignment replays a local write followed by a global one.
#[test]
fn a_name_written_locally_then_globally_replays_as_the_global_write() {
    let [kept, ran] = memo_runs(
        "\\countdef\\n=10 \\countdef\\m=11
\\def\\upto{\\begingroup\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step\\m=7 \\global\\m=\\n \\endgroup}
\\upto\\upto \\m=5 {\\upto}
\\ifnum\\m=300 \\def\\Kept{}\\else\\def\\Lost{}\\fi
\\def\\both{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step\\global\\m=1 \\m=\\n}
{\\both}{\\both}\\global\\m=9 {\\both}
\\ifnum\\m=1 \\def\\Outer{}\\else\\def\\Lost{}\\fi
",
    );
    for a in [&kept, &ran] {
        assert!(crate::support::defined(a, "Kept") && crate::support::defined(a, "Outer"));
        assert!(!crate::support::maybe_defined(a, "Lost"));
    }
    assert!(kept.call_memo[1] >= 1, "{:?} kept, replayed, saved", kept.call_memo);
}

#[test]
fn a_local_write_after_a_global_one_replays_both() {
    let [kept, ran] = memo_runs(&format!(
        "\\countdef\\n=10 \\countdef\\m=11
\\def\\both{{\\n=0 {}\\global\\m=1 \\m=\\n}}
{{\\both \\ifnum\\m=300 \\gdef\\Inner{{}}\\fi}}{{\\both}}\\global\\m=9 {{\\both \\ifnum\\m=300 \\else\\gdef\\Lost{{}}\\fi}}
\\ifnum\\m=1 \\def\\Outer{{}}\\else\\def\\Lost{{}}\\fi
",
        "\\advance\\n 1 ".repeat(300)
    ));
    for a in [&kept, &ran] {
        assert!(crate::support::defined(a, "Inner") && crate::support::defined(a, "Outer"));
        assert!(!crate::support::maybe_defined(a, "Lost"));
    }
    assert_eq!(kept.call_memo[1], 1, "{:?} kept, replayed, saved", kept.call_memo);
}

#[test]
fn a_chardef_in_a_call_keeps_its_effect() {
    let [kept, ran] = memo_runs(
        "\\countdef\\n=10 \\chardef\\got=1
\\def\\upto{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<200 \\expandafter\\step\\fi}\\step\\chardef\\got=\\n}
\\upto\\upto\\upto\\upto\\upto \\ifnum\\got=200 \\def\\Kept{}\\else\\def\\Lost{}\\fi
\\chardef\\got=5 \\begingroup\\upto\\endgroup
\\ifnum\\got=5 \\def\\Local{}\\else\\def\\Leaked{}\\fi
",
    );
    for a in [&kept, &ran] {
        assert!(crate::support::defined(a, "Kept") && !crate::support::maybe_defined(a, "Lost"));
        assert!(crate::support::defined(a, "Local") && !crate::support::maybe_defined(a, "Leaked"));
    }
    assert!(kept.call_memo[1] >= 3, "{:?} kept, replayed, saved", kept.call_memo);
}

#[test]
fn a_kept_effect_misses_when_a_name_it_read_changed() {
    let [kept, ran] = memo_runs(
        "\\countdef\\n=10 \\def\\base{1}
\\def\\calc{{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step\\xdef\\got{\\base\\the\\n}}}
\\calc\\calc\\calc\\def\\base{2}\\calc
\\def\\want{2300}\\ifx\\got\\want\\def\\Fresh{}\\else\\def\\Stale{}\\fi
",
    );
    for a in [&kept, &ran] {
        assert!(crate::support::defined(a, "Fresh") && !crate::support::maybe_defined(a, "Stale"));
    }
    assert_eq!(kept.call_memo[1], 3, "the third call and two loops replay");
}

#[test]
fn a_name_read_after_its_group_undid_the_write_is_read_from_before() {
    let [kept, ran] = memo_runs(
        "\\countdef\\n=10 \\def\\x{1}
\\def\\calc{{\\begingroup\\def\\x{0}\\endgroup\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step\\xdef\\got{\\x\\the\\n}}}
\\calc\\calc\\calc\\def\\x{2}\\calc
\\def\\want{2300}\\ifx\\got\\want\\def\\Fresh{}\\else\\def\\Stale{}\\fi
",
    );
    for a in [&kept, &ran] {
        assert!(crate::support::defined(a, "Fresh") && !crate::support::maybe_defined(a, "Stale"));
    }
    assert_eq!(kept.call_memo[1], 3, "the third call and two loops replay");
}

#[test]
fn a_call_that_ends_its_callers_group_replays_the_end() {
    let [kept, ran] = memo_runs(
        "\\countdef\\n=10
\\def\\inner{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step\\gdef\\seen{y}\\expandafter\\endgroup\\expandafter\\def\\expandafter\\res\\expandafter{\\the\\n}}
\\def\\outer{\\begingroup\\def\\tmp{x}\\inner}
\\outer\\outer\\outer\\outer
\\def\\want{300}\\ifx\\res\\want\\def\\Right{}\\fi
\\ifx\\tmp\\undefined\\else\\def\\Leak{}\\fi
",
    );
    for a in [&kept, &ran] {
        assert!(crate::support::defined(a, "Right") && crate::support::defined(a, "seen"));
        assert!(!crate::support::maybe_defined(a, "Leak"));
    }
    assert_eq!(kept.call_memo[1], 3, "{:?} kept, replayed, saved", kept.call_memo);
}

#[test]
fn a_put_back_token_of_a_call_stays_its_own() {
    let [kept, ran] = memo_runs(
        "\\countdef\\n=10
\\def\\add{\\begingroup\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step
  \\expandafter\\endgroup\\ifnum\\n<0 \\gdef\\Never{}\\fi}
\\def\\extras{\\gdef\\seen{y}\\add}
\\def\\switch#1{\\csname extras\\endcsname\\relax\\xdef\\last{#1}}
\\switch1\\switch2\\switch3\\switch4
\\ifnum\\currentgrouplevel=0 \\def\\Closed{}\\else\\def\\Open{}\\fi
",
    );
    for a in [&kept, &ran] {
        assert!(crate::support::defined(a, "Closed") && crate::support::defined(a, "seen"));
        assert!(!crate::support::maybe_defined(a, "Open") && !crate::support::maybe_defined(a, "Never"));
    }
    assert!(kept.call_memo[1] >= 2, "{:?} kept, replayed, saved", kept.call_memo);
}

#[test]
fn a_call_an_expandafter_expands_replays_no_effect() {
    let [kept, ran] = memo_runs(
        "\\countdef\\n=10
\\def\\bump{{\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step}\\gdef\\done{y}}
\\def\\mark{\\xdef\\order{\\ifx\\done\\relax n\\else y\\fi}}
\\let\\done\\relax\\bump\\let\\done\\relax\\bump\\let\\done\\relax\\bump
\\let\\done\\relax\\expandafter\\mark\\bump
\\def\\nn{n}\\ifx\\order\\nn\\def\\Right{}\\else\\def\\Wrong{}\\fi
",
    );
    for a in [&kept, &ran] {
        assert!(crate::support::defined(a, "Right") && !crate::support::maybe_defined(a, "Wrong"));
    }
    assert_eq!(kept.call_memo[1], 3, "the third call and two loops replay");
}

#[test]
fn a_kept_local_assignment_stays_in_its_group() {
    let [kept, ran] = memo_runs(
        "\\countdef\\n=10 \\countdef\\k=11
\\def\\bump{\\begingroup\\n=0 \\def\\step{\\advance\\n 1 \\ifnum\\n<300 \\expandafter\\step\\fi}\\step
  \\expandafter\\endgroup\\expandafter\\k\\the\\n\\relax}
\\bump\\bump \\k=5 \\begingroup\\bump\\endgroup
\\ifnum\\k=5 \\def\\Local{}\\else\\def\\Leaked{}\\fi
",
    );
    for a in [&kept, &ran] {
        assert!(crate::support::defined(a, "Local") && !crate::support::maybe_defined(a, "Leaked"));
    }
    assert_eq!(kept.call_memo[1], 2, "the call in the group and one loop replay");
}

#[test]
fn a_summary_holds_only_for_the_body_it_ran() {
    let analysis = crate::support::analyze_plain(
        "\\count1=\\pdfuniformdeviate 9 \
         \\def\\set#1{\\edef\\tmp{\\def\\noexpand\\out{#1}\\advance\\count2\\count1 }\\tmp}\
         \\set{\\the\\count1}\\set{\\the\\count1}\\set{\\the\\count1}\\set{5}\\edef\\shown{\\out}",
    );
    let def = analysis.facts.defs.iter().rev().find(|d| analysis.interner.name(d.name) == "shown").expect("shown");
    let shown =
        satex::engine::tex::detokenize(&def.mac.as_ref().expect("a macro").replacement_text, &analysis.interner);
    assert_eq!(shown, "5");
}

#[test]
fn work_on_waiting_paths_counts_against_the_line_budget() {
    let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\count1=\\pdfelapsedtime
\\def\\loop{\\ifnum\\count2<4000 \\advance\\count2 1 \\expandafter\\def\\csname n\\the\\count2\\endcsname{}\\expandafter\\loop\\fi}
\\begingroup\\ifnum\\count1>5 \\aftergroup\\relax\\fi\\loop\\endgroup
";
    let run = |walk_per_step: u64, line_steps: u64| {
        let mut cfg = cfg(1_000_000_000);
        (cfg.limits.walk_per_step, cfg.limits.line_steps) = (walk_per_step, line_steps);
        Machine::analyze(source, None, &cfg)
    };
    let cut =
        |a: &satex::analysis::machine::Analysis| a.facts.diagnostics.iter().any(|d| d.code == Code::LineBudgetCut);
    let free = run(u64::MAX, 0);
    assert!(!cut(&run(u64::MAX, free.steps)), "steps alone stay within the budget");
    assert!(cut(&run(1, free.steps)), "the walks of the waiting paths are charged to the line");
}

#[test]
fn a_line_whose_choices_were_widened_uses_its_budget_up_sooner() {
    let work = "\\def\\work{\\ifnum\\count2<9000 \\advance\\count2 1 \\expandafter\\work\\fi}";
    let choices = "\\def\\choose{\\ifnum\\pdfuniformdeviate2=0 \\count3=1 \\else\\count3=2 \\fi}";
    let start = format!("\\catcode`\\{{=1 \\catcode`\\}}=2 {work}{choices}\n");
    let run = |line: &str, cost: u64, line_steps: u64| {
        let mut cfg = cfg(1_000_000_000);
        (cfg.limits.site_forks, cfg.limits.widened_step_cost, cfg.limits.line_steps) = (1, cost, line_steps);
        Machine::analyze(&format!("{start}{line}\n"), None, &cfg)
    };
    let cut =
        |a: &satex::analysis::machine::Analysis| a.facts.diagnostics.iter().any(|d| d.code == Code::LineBudgetCut);
    let (exact, widened) = ("\\work".to_string(), format!("{}\\work", "\\choose".repeat(12)));
    let enough = 4 * run(&widened, 1, 0).steps;
    assert!(!cut(&run(&widened, 1, enough)), "without a cost the line is read whole");
    assert!(cut(&run(&widened, 16, enough)), "with it the line is cut");
    assert!(!cut(&run(&exact, 16, enough)), "a line without a choice keeps its budget");
}

/// tex.web § 479: a `#` with no parameter after it stays a `#` character.
#[test]
fn a_hash_with_no_parameter_stays_a_character() {
    let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\def\\empty{}
\\def\\a{\\def\\b{#1}}\\a
\\def\\first#1#2\\end{\\edef\\m{\\meaning#1}}\\expandafter\\first\\b\\end
\\def\\loop#1{\\edef\\n{\\meaning#1}\\ifx\\n\\empty\\expandafter\\loop\\fi#1}\\expandafter\\loop\\b
";
    let analysis = Machine::analyze(source, None, &cfg(20_000_000));
    let cut: Vec<_> =
        analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).filter(|c| c.contains("budget")).collect();
    assert!(cut.is_empty(), "{cut:?}");
    let m = satex::analysis::machine::macro_text(&analysis, "m");
    assert_eq!(m.as_deref(), Some("macro parameter character #"));
}

const LINE_GOAL: u64 = 10_000_000;

fn expl3_run(body: &str, scratch: &str) -> satex::analysis::machine::Analysis {
    let source = format!(
        "\\documentclass{{article}}\n\\ExplSyntaxOn\n{body}\n\\ExplSyntaxOff\n\\begin{{document}}\nText.\n\\end{{document}}"
    );
    let dir = crate::support::tmp_root().join("termination").join(scratch);
    let mut cfg = Config {
        cache: satex::project::config::Cache {
            dir: Some(crate::support::scratch_dir(dir)),
            document: false,
            ..Default::default()
        },
        load: satex::project::config::Load { packages: true, classes: true, ..Default::default() },
        ..crate::support::config()
    };
    cfg.limits.line_steps = LINE_GOAL;
    crate::support::seed_kernel(&cfg);
    Machine::analyze(&source, None, &cfg)
}

const JOINED_PROP: &str =
    r"\int_compare:nNnTF {\pdfuniformdeviate 2} = 0 { \prop_new_linked:N \g_x_prop } { \prop_new:N \g_x_prop }";

#[test]
fn a_loop_walking_unknown_text_ends_within_the_line_goal() {
    if !crate::support::installed() {
        return;
    }
    let body = format!(
        "{JOINED_PROP}\n\\prop_gput:Nnn \\g_x_prop {{a}}{{1}}\n\\int_compare:nNnT {{\\pdfuniformdeviate 2}} = 0 {{ \\prop_gput:Nnn \\g_x_prop {{b}}{{2}} }}\n\\prop_gclear:N \\g_x_prop"
    );
    let analysis = expl3_run(&body, "unknown-walk");
    let limits: Vec<String> = analysis
        .facts
        .diagnostics
        .iter()
        .filter(|d| ["budget-exhausted", "limit-reached", "analysis-ended-early"].contains(&d.code.as_str()))
        .map(|d| format!("{} {}", d.code, d.message))
        .collect();
    assert!(limits.is_empty(), "{limits:?}");
}

#[test]
fn a_put_into_a_joined_prop_raises_no_error() {
    if !crate::support::installed() {
        return;
    }
    let analysis = expl3_run(&format!("{JOINED_PROP}\n\\prop_gput:Nnn \\g_x_prop {{a}}{{1}}"), "joined-put");
    let errors: Vec<String> = analysis
        .facts
        .diagnostics
        .iter()
        .filter(|d| {
            ["runaway-argument", "extra-right-brace", "missing-number", "extra-fi", "extra-else"]
                .contains(&d.code.as_str())
        })
        .map(|d| format!("{} {}", d.code, d.message))
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn a_kernel_build_that_nesting_cuts_ends_at_the_cut() {
    const NESTING: u32 = 3;
    const STEPS: u64 = 50_000_000;
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("kernel-nesting-cut"));
    let mut cfg = crate::support::config();
    cfg.cache.dir = Some(dir.join("cache"));
    (cfg.limits.nesting, cfg.limits.format_steps) = (NESTING, STEPS);
    let a = Machine::analyze("\\documentclass{article}\\begin{document}x\\end{document}\n", None, &cfg);
    let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&"nesting-widened") && codes.contains(&"format-truncated"), "{codes:?}");
    assert!(a.exhausted, "a run without a kernel went on");
    assert!(!a.limits.iter().any(|l| l.key == "format_steps"), "the kernel was read on past the cut");
}

fn stored_kernels(dir: &std::path::Path) -> usize {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    files
        .filter(|f| {
            f.file_name().to_string_lossy().starts_with("format-") && f.path().extension() == Some("postcard".as_ref())
        })
        .count()
}

#[test]
fn a_kernel_line_past_its_budget_ends_the_kernel() {
    const LINE: u64 = 200_000;
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("kernel-line-cut"));
    let mut cfg = crate::support::config();
    cfg.engine = Some(satex::project::config::Engine::LuaTeX);
    (cfg.cache.dir, cfg.lua.run) = (Some(dir.clone()), false);
    cfg.limits.format_line_steps = LINE;
    let a = Machine::analyze("\\documentclass{article}\\begin{document}x\\end{document}\n", None, &cfg);
    let hit: Vec<&str> = a.limits.iter().map(|l| l.key).collect();
    assert_eq!(hit, ["format_line_steps"]);
    let said = a.facts.diagnostics.iter().find(|d| d.code == Code::FormatTruncated).map(|d| d.message.as_str());
    assert!(a.exhausted && said.is_some_and(|said| said.contains("the document itself is not analyzed")), "{said:?}");
    let verdict = satex::cli::render::lint_end(&a, &[]);
    assert!(verdict.contains("nor the document analyzed"), "{verdict}");
    assert_eq!(stored_kernels(&dir), 0, "a kernel cut short was kept");
}

const INITEX: &str = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 ";

fn on_kernel(tag: &str, kernel: &str) -> (satex::analysis::machine::Analysis, usize) {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(tag));
    let base = dir.join("texmf/tex/latex/base");
    std::fs::create_dir_all(&base).unwrap();
    std::fs::write(base.join("latex.ltx"), format!("{INITEX}\n{kernel}\\dump\n")).unwrap();
    let mut cfg = crate::support::config();
    (cfg.texmf.bundle, cfg.texmf.kpsewhich, cfg.texmf.fallback) = (Some(dir.join("texmf")), false, false);
    cfg.cache.dir = Some(dir.join("cache"));
    cfg.limits.format_steps = 1_000_000;
    let a = Machine::analyze("\\def\\mine{}\n", None, &cfg);
    (a, stored_kernels(&dir.join("cache")))
}

/// What `\@missingfileerror` does (latex.ltx): it says which file is missing and asks for a name.
const ASK: &str = "\\def\\ask#1{\\immediate\\write16{! LaTeX Error: File `#1' not found.}\\read-1 to\\answer}";

#[test]
fn a_file_the_kernel_lacks_is_said_and_its_kernel_not_kept() {
    let (a, kept) = on_kernel("kernel-lacks", &format!("{ASK}\n\\ask{{data.tex}}\n\\def\\later{{}}"));
    let said = a.facts.diagnostics.iter().find(|d| d.code == Code::KernelFileMissing).expect("the file is named");
    assert!(said.message.contains("`data.tex`"), "{}", said.message);
    assert!(crate::support::defined(&a, "later") && crate::support::defined(&a, "mine"), "the run ended");
    assert_eq!(kept, 0, "a kernel without its file was kept");
    assert_eq!(on_kernel("kernel-whole", &format!("{ASK}\n\\def\\later{{}}")).1, 1);
}

#[test]
fn a_missing_file_prompt_that_never_ends_is_left() {
    const FOREVER: &str = "\\def\\again#1{\\ask{#1}\\again{.tex}}";
    let prompts = |a: &satex::analysis::machine::Analysis| {
        a.facts.diagnostics.iter().filter(|d| d.code == Code::MissingFilePrompt).count()
    };
    let (a, kept) = on_kernel("kernel-asks", &format!("{ASK}{FOREVER}\n\\again{{data.tex}}\n\\def\\later{{}}"));
    assert_eq!((prompts(&a), a.limits.len(), kept), (1, 0, 0));
    assert!(a.exhausted, "a run without a kernel went on");
    let mut cfg = crate::support::bare();
    cfg.limits.steps = 1_000_000;
    let a = Machine::analyze(&format!("{INITEX}{ASK}{FOREVER}\\again{{data.tex}}\\def\\after{{}}\n"), None, &cfg);
    assert_eq!((prompts(&a), a.limits.len()), (1, 0));
    assert!(crate::support::defined(&a, "after") && !a.exhausted, "the document ended at the prompt");
}

#[test]
fn a_recursion_through_a_test_whose_arms_the_caller_holds_is_widened() {
    let mut cfg = crate::support::bare();
    cfg.limits.site_forks = 0;
    let source = format!(
        "{}{}",
        crate::support::PRELUDE,
        "\\def\\first#1#2{#1}\\def\\second#1#2{#2}\
         \\def\\test{\\ifnum\\pdfuniformdeviate2=0 \\expandafter\\first\\else\\expandafter\\second\\fi}\
         \\def\\rec{\\begingroup\\test{\\rec x}{}\\endgroup}\\rec\\def\\after{1}"
    );
    let a = Machine::analyze(&source, None, &cfg);
    let widened: Vec<&str> =
        a.facts.diagnostics.iter().filter(|d| d.code == Code::RecursionWidened).map(|d| d.message.as_str()).collect();
    assert!(matches!(widened[..], [m] if m.contains("decides a recursion")), "{widened:?}");
    assert!(a.loop_heads <= usize::from(cfg.limits.recursion_depth) + 1, "{} loop heads", a.loop_heads);
    assert!(crate::support::definition(&a, "after").is_some(), "the run did not go on past the recursion");
}

#[test]
fn a_number_nest_past_the_nesting_bound_forks_within_one_scan_budget() {
    let cfg = crate::support::bare();
    let levels = cfg.limits.nesting as usize + 50;
    let source = format!("{}\\edef\\x{{{}1}}\\def\\after{{1}}", crate::support::PRELUDE, "\\number".repeat(levels));
    let a = Machine::analyze(&source, None, &cfg);
    let budget = 2 * u64::from(cfg.limits.scan_forks) + 2;
    assert!(a.forks <= budget, "{} forks", a.forks);
    assert!(crate::support::definition(&a, "after").is_some(), "the run reads on");
}

#[test]
fn definitions_pay_for_the_numbered_names_they_look_at() {
    const PASSES: u64 = 3_000;
    const STEPS: u64 = 100;
    let mut cfg = crate::support::bare();
    cfg.limits.line_steps = STEPS * PASSES;
    let source = format!(
        "{}\\count1=\\pdfelapsedtime \\count3=0 \\def\\b{{\\advance\\count3 1 \\advance\\count1 1 \
         \\expandafter\\def\\csname n\\the\\count1\\endcsname{{x}}\\def\\y{{z}}\\ifnum\\count3<{PASSES} \\expandafter\\b\\fi}}\n\
         \\b\n\\def\\after{{1}}\n",
        crate::support::PRELUDE
    );
    let a = Machine::analyze(&source, None, &cfg);
    let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(a.steps < cfg.limits.line_steps, "{} steps: the loop's steps alone stay under the budget", a.steps);
    assert!(codes.contains(&"line-budget-cut"), "the looks are paid: {codes:?}");
    assert!(crate::support::definition(&a, "after").is_some(), "the run reads on");
}

#[test]
fn other_definitions_look_at_no_numbered_name() {
    const NAMES: u64 = 500;
    const PASSES: u64 = 3_000;
    const STEPS: u64 = 100;
    let mut cfg = crate::support::bare();
    cfg.limits.line_steps = STEPS * PASSES;
    let source = format!(
        "{}\\count1=\\pdfelapsedtime \\count3=0 \\def\\b{{\\advance\\count3 1 \\advance\\count1 1 \
         \\expandafter\\def\\csname n\\the\\count1\\endcsname{{x}}\\ifnum\\count3<{NAMES} \\expandafter\\b\\fi}}\n\
         \\b\n\\count3=0 \\def\\c{{\\advance\\count3 1 \\def\\y{{z}}\\ifnum\\count3<{PASSES} \\expandafter\\c\\fi}}\\c\n\
         \\def\\after{{1}}\n",
        crate::support::PRELUDE
    );
    let a = Machine::analyze(&source, None, &cfg);
    let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&"unknown-name"), "numbered names were made: {codes:?}");
    assert!(!codes.contains(&"line-budget-cut"), "{codes:?}");
    assert!(crate::support::definition(&a, "after").is_some(), "the run reads on");
}

#[test]
fn a_loop_whose_body_is_cut_for_its_unknown_text_is_cut_itself() {
    const LINE: u64 = 1_000_000;
    let mut cfg = crate::support::bare();
    cfg.limits.line_steps = LINE;
    let source = format!(
        "{}\\count1=\\pdfuniformdeviate 100000\n\\def\\inner#10#2\\stop{{\\def\\got{{#1}}}}\n\
         \\def\\l{{\\expandafter\\inner\\the\\count1 0\\stop\\l}}\n\\l\n\\def\\after{{1}}\n",
        crate::support::PRELUDE
    );
    let a = Machine::analyze(&source, None, &cfg);
    assert!(a.steps < LINE / 10, "{} steps", a.steps);
    assert!(crate::support::definition(&a, "after").is_some(), "the run reads on");
}

#[test]
fn a_loop_that_only_nests_deeper_goes_round() {
    let cfg = crate::support::bare();
    let source = format!(
        "{}\\def\\l{{\\begingroup\\ifnum\\pdfuniformdeviate2=0 \\def\\a{{1}}\\else\\def\\a{{2}}\\fi\\l}}\\l\\def\\after{{}}",
        crate::support::PRELUDE
    );
    let a = Machine::analyze(&source, None, &cfg);
    assert!(a.forks < u64::from(cfg.limits.site_forks), "{} forks", a.forks);
    assert!(crate::support::definition(&a, "after").is_some(), "the run reads on");
}

#[test]
fn argument_reads_nest_no_deeper_than_limits_nesting() {
    const NESTING: u32 = 20;
    let mut cfg = crate::support::bare();
    (cfg.limits.nesting, cfg.limits.choices) = (NESTING, 0);
    let doubled = "\\edef\\u{\\u\\u}".repeat(10);
    let source = format!(
        "{}\\count1=\\pdfuniformdeviate 100000 \\edef\\r{{\\romannumeral\\count1}}\\edef\\u{{\\r}}{doubled}\
         \\def\\g#1{{\\def\\got{{#1}}}}\\expandafter\\g\\u\\relax\\def\\after{{1}}",
        crate::support::PRELUDE
    );
    let a = Machine::analyze(&source, None, &cfg);
    let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&"argument-nesting-widened"), "{codes:?}");
    assert!(crate::support::definition(&a, "after").is_some(), "the run reads on");
}

#[test]
fn a_page_loop_on_an_assumed_arm_takes_the_exit_and_keeps_the_counters() {
    let source = r"\documentclass{article}
\makeatletter
\def\spin{\spin}
\AddToHook{shipout/background}{\setbox0\vbox{\spin\@killglue}}
\makeatother
\ExplSyntaxOn
\AtEndDocument{\clearpage\edef\Probe{\the\count0,\int_use:N\g__kernel_prg_map_int,\int_use:N\g_shipout_totalpages_int}}
\ExplSyntaxOff
\begin{document}
Text.
\clearpage
More text.
\end{document}
";
    let a = crate::support::analyze_latex(source);
    assert_eq!(crate::support::last_body(&a, "Probe"), "3,0,2");
    let whiles: Vec<String> =
        crate::support::diagnosed(&a, "recursion-widened").into_iter().filter(|d| d.contains("iwhiledim")).collect();
    assert!(whiles.is_empty(), "{whiles:?}");
}

#[test]
fn a_second_cut_recursion_on_one_line_keeps_what_ran_between() {
    let source = r"\documentclass{article}
\newcount\mycnt
\def\twirl#1{\twirl{#1}}
\begin{document}
\twirl{a}\global\advance\mycnt1 \twirl{a}\global\advance\mycnt1 \edef\Probe{\the\mycnt}
\end{document}
";
    let a = crate::support::analyze_latex(source);
    assert_eq!(crate::support::last_body(&a, "Probe"), "2");
}

#[test]
fn a_call_site_decided_on_known_values_still_ends_a_loop_on_unknowns() {
    let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\countdef\\n=9 \\n=3 \\def\\a{\\ifnum\\count1<\\n \\advance\\count1 1 \\expandafter\\a\\fi}\\a\n\
        \\n=\\pdfelapsedtime \\count1=0 \\a\n\\def\\after{}";
    let analysis = Machine::analyze(source, None, &cfg(200_000));
    let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(!codes.contains(&"analysis-ended-early"), "{codes:?}");
    assert!(analysis.facts.defs.iter().any(|d| analysis.interner.name(d.name) == "after"), "{codes:?}");
}

#[test]
fn a_scale_by_an_unknown_ratio_reads_a_number() {
    let source = r"\documentclass{article}
\usepackage{graphicx}
\begin{document}
\makeatletter\newdimen\w \w=\pdfuniformdeviate 100000sp \advance\w 1sp
\Gscale@div\r{73mm}{\w}\Gscale@box\r[\r]{x}
\end{document}
";
    let a = crate::support::analyze_latex(source);
    let bad: Vec<String> =
        ["missing-number", "illegal-unit"].iter().flat_map(|c| crate::support::diagnosed(&a, c)).collect();
    assert!(bad.is_empty(), "{bad:?}");
}

mod loop_watch {
    use super::{CUT_STEPS, INPUTS, cfg};
    use satex::analysis::machine::{Analysis, Machine};
    use satex::project::config::Config;

    const ALWAYS: u64 = 0;
    const NEVER: u64 = u64::MAX;

    fn run(source: &str, after: u64) -> Analysis {
        let mut c = cfg(2_000_000);
        c.limits.loop_watch_after = after;
        Machine::analyze(source, None, &c)
    }

    fn codes(a: &Analysis) -> Vec<String> {
        let mut c: Vec<String> = a.facts.diagnostics.iter().map(|d| d.code.to_string()).collect();
        c.sort();
        c
    }

    fn default_after() -> u64 {
        Config::default().limits.loop_watch_after
    }

    #[test]
    fn concrete_loops_end_alike_watched_or_not() {
        let loops = [
            (
                "loop repeat",
                r"\def\loop#1\repeat{\def\body{#1}\iterate}\def\iterate{\body\let\next\iterate\else\let\next\relax\fi\next}\let\repeat\fi
                  \loop\advance\count1 1 \ifnum\count1<5000 \repeat",
                5000,
            ),
            ("tail recursion", r"\def\a{\advance\count1 1 \ifnum\count1<5000 \expandafter\a\fi}\a", 5000),
            ("nesting recursion", r"\def\a{\advance\count1 1 \ifnum\count1<90 \a\fi}\a", 90),
            ("mutual recursion", r"\def\b{\a}\def\a{\advance\count1 1 \ifnum\count1<5000 \expandafter\b\fi}\a", 5000),
        ];
        for (what, body, n) in loops {
            let source = format!(r"{}{body}\ifnum\count1={n} \def\exact{{}}\fi\def\done{{}}", crate::support::PRELUDE);
            let runs = [ALWAYS, default_after(), NEVER].map(|after| run(&source, after));
            for (a, after) in runs.iter().zip([ALWAYS, default_after(), NEVER]) {
                assert!(crate::support::defined(a, "exact"), "{what}, after {after}: {:?}", codes(a));
                assert!(crate::support::defined(a, "done"), "{what}, after {after}");
                assert!(a.steps > default_after(), "{what}: the loop is too short to test anything");
                assert_eq!(codes(a), codes(&runs[0]), "{what}, after {after}");
            }
        }
    }

    #[test]
    fn a_loop_whose_key_turns_unknown_midway_is_watched() {
        let source = format!(
            r"{}\def\a{{\advance\count1 1 \ifnum\count1=3000 \count1=\pdfelapsedtime\fi
              \ifnum\count1<6000 \expandafter\a\fi}}\a\def\done{{}}",
            crate::support::PRELUDE
        );
        for after in [ALWAYS, default_after(), NEVER] {
            let a = run(&source, after);
            let codes = codes(&a);
            assert!(crate::support::maybe_defined(&a, "done"), "after {after}: {codes:?}");
            assert!(!codes.iter().any(|c| c == "limit-reached" || c == "budget-exhausted"), "after {after}: {codes:?}");
        }
    }

    #[test]
    fn an_endless_loop_is_reported_as_when_watched() {
        for body in [r"\def\a{\a}\a", r"\def\a{\a x}\edef\b{\a}", r"\def\b{\b x}\def\a{\b\a y}\edef\c{\a}"] {
            let source = format!(r"{}{body}\def\done{{}}", crate::support::PRELUDE);
            let (watched, lazy) = (run(&source, ALWAYS), run(&source, default_after()));
            assert_eq!(codes(&lazy), codes(&watched), "{body}");
            assert!(lazy.steps < default_after() + CUT_STEPS, "{body}: {} steps", lazy.steps);
            let off = run(&source, NEVER);
            assert!(off.steps <= 2_000_000 + 1, "{body}: {} steps", off.steps);
        }
    }

    #[test]
    fn an_endless_counting_loop_ends_at_the_line_budget() {
        let source = format!(r"{}\def\spin{{\advance\count1 by 1 \spin}}\spin\def\done{{}}", crate::support::PRELUDE);
        let (watched, lazy) = (run(&source, ALWAYS), run(&source, default_after()));
        assert!(!watched.facts.diagnostics.is_empty(), "the endless loop was not reported");
        assert_eq!(codes(&lazy), codes(&watched));
        assert!(lazy.steps <= 2_000_000 + 1, "{} steps", lazy.steps);
    }

    #[test]
    fn a_loop_that_only_counts_ends_after_count_rounds() {
        let rounds = 1000;
        for (test, ends) in [("1=1", false), ("\\count1<2000", true)] {
            let source = format!(
                r"{}\def\a{{\ifnum{test} \advance\count1 by 1 \expandafter\a\fi}}\a\def\done{{}}",
                crate::support::PRELUDE
            );
            let mut c = cfg(50_000_000);
            c.limits.loop_watch_after = ALWAYS;
            c.limits.count_rounds = rounds;
            let a = Machine::analyze(&source, None, &c);
            let codes = codes(&a);
            assert!(crate::support::maybe_defined(&a, "done"), "{test}: {codes:?}");
            assert!(codes.iter().any(|c| c == "endless-loop"), "{test}: {codes:?}");
            assert!(!codes.iter().any(|c| c == "limit-reached"), "{test}: {codes:?}");
            assert!(ends || a.steps < 200 * u64::from(rounds), "{test}: {} steps", a.steps);
        }
    }

    #[test]
    fn pathological_input_ends_at_the_budget_unwatched() {
        for &(what, source) in INPUTS {
            let mut c = cfg(200_000);
            c.limits.loop_watch_after = NEVER;
            let steps = std::thread::scope(|s| {
                std::thread::Builder::new()
                    .stack_size(256 << 20)
                    .spawn_scoped(s, || Machine::analyze(source, None, &c).steps)
                    .unwrap()
                    .join()
                    .unwrap()
            });
            assert!(steps <= 200_000 + 1, "{what}: {steps} steps past the budget");
        }
    }
}

/// TeX Live's `max_in_open` is 15, the main file among them.
#[test]
fn input_levels_end_where_tex_ends_them() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("input-levels"));
    for i in 1..=15 {
        let next = if i < 15 { format!("\\input{{g{}}}", i + 1) } else { String::new() };
        std::fs::write(dir.join(format!("g{i}.tex")), format!("{next}x\n")).unwrap();
    }
    let cfg = crate::support::config();
    for (levels, ends) in [(14, false), (15, true)] {
        let files = format!("\\input{{g{}}}", 16 - levels);
        let texts = format!(
            "\\def\\a#1{{\\ifnum#1>0 \\scantokens\\expandafter{{\\expandafter\\a\\expandafter{{\\number\\numexpr#1-1}}x}}\\fi}}\\a{{{levels}}}"
        );
        for text in [files, texts] {
            let text = format!("\\documentclass{{article}}\n\\begin{{document}}\n{text}\n\\end{{document}}\n");
            let run = satex::analysis::machine::Machine::analyze(&text, Some(&dir.join("main.tex")), &cfg);
            let said = run.facts.diagnostics.iter().any(|d| d.code == Code::CapacityExceeded);
            assert_eq!((said, run.exhausted), (ends, false), "{levels} levels of {text}: {:?}", run.facts.diagnostics);
        }
    }
}

#[test]
fn a_counting_scan_over_unknown_text_converges() {
    let source = r##"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6
      \count1=\pdfuniformdeviate 9 \read\count1 to\x
      \def\s#1#2"{\ifx\tail#2\e\fi #2\s{#1+1}}
      \def\e\fi#1\s#2\stop#3{\fi\ifodd\numexpr#2\relax\def\odd{}\fi}
      \expandafter\s\expandafter{\expandafter0\expandafter}\x"\tail"\stop{}\def\R{done}"##;
    let analysis = Machine::analyze(source, None, &cfg(2_000_000));
    let codes: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(!codes.contains(&"limit-reached"), "{codes:?}");
    assert!(crate::support::definition(&analysis, "R").is_some(), "{codes:?}");
    assert!(analysis.steps < LOOP_STEPS, "{} steps", analysis.steps);
}

#[test]
fn an_input_of_an_unknown_name_ends_in_few_steps() {
    let analysis = crate::support::analyze_kernel(
        "\\count1=\\pdfuniformdeviate 9 \\read\\count1 to\\x\n\\input{mt-\\x.cfg}\n\\def\\R{done}",
    );
    let codes: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(!codes.contains(&"limit-reached"), "{codes:?}");
    assert!(crate::support::definition(&analysis, "R").is_some(), "{codes:?}");
    assert!(analysis.steps < 3_000_000, "{} steps", analysis.steps);
}

#[test]
fn names_printed_under_a_joined_escape_character_agree_on_it() {
    let source = r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6 \chardef\zero=0
      \def\bare{\romannumeral\if\string\ \none\fi\expandafter\drop\string}
      \def\none#1\drop{-\number\fi\expandafter\zero}\def\drop#1{\zero}
      \escapechar=\ifodd\pdfuniformdeviate 9 92 \else -1 \fi
      \edef\R{\bare\foo}";
    let analysis = Machine::analyze(source, None, &cfg(1_000_000));
    let text = |d: &satex::analysis::facts::Definition| {
        satex::engine::tex::detokenize(&d.mac.as_ref().unwrap().replacement_text, &analysis.interner)
    };
    let printed: Vec<String> =
        analysis.facts.defs.iter().filter(|d| analysis.interner.name(d.name) == "R").map(text).collect();
    assert!(!printed.is_empty() && printed.iter().all(|t| t == "foo"), "{printed:?}");
}

#[test]
fn a_walk_over_ever_longer_names_is_cut_on_an_arm() {
    let source = r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6
      \def\e{}\def\drop#1{}\def\stop#1\endcsname{}\escapechar=92 \def\x{a}
      \def\walk#1{\ifx#1\e\expandafter\stop\fi\let#1\e
        \expandafter\walk\csname\expandafter\drop\string#1'\endcsname}
      \ifodd\pdfuniformdeviate 9 \walk\x\fi\def\R{done}";
    let analysis = Machine::analyze(source, None, &cfg(100_000_000));
    let codes: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(crate::support::definition(&analysis, "R").is_some(), "{codes:?}");
    assert!(analysis.steps < 2_000_000, "{} steps: {codes:?}", analysis.steps);
}
