//! Pathological input under small limits ends within a bound, whatever loop it drives: expansion,
//! `\edef`, `\csname`, `\expanded`, `\message`, number and keyword scans, delimited arguments,
//! skipped conditionals, undecided loops, groups and `\scantokens`.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use satex::analysis::machine::Machine;
use satex::plugins::Kernel;
use satex::project::config::{Config, Engine};

/// Steps a run cut after a few rounds may take.
const CUT_STEPS: u64 = 2_000;

/// Steps a loop whose body repeats may take before it is cut.
const REPEAT_CUT_STEPS: u64 = 5_000;

/// Steps a loop that reaches its fixpoint may take.
const LOOP_STEPS: u64 = 100_000;

/// Steps a recursion that converges under a small budget may take.
const CONVERGE_STEPS: u64 = 10_000;

/// Each input, with a budget a run at any sane token rate reaches well under the bound.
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
    // Each step touches all state built so far, which counts only if the budget does.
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

/// A loop on known values runs as TeX runs it, however long one line holds it.
/// A `pgfplotstable` row predicate re-walks its rows (quadratic) and was cut as
/// "spinning", poisoning the rest of the run. An endless loop still ends at the line budget.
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

/// Plain TeX's `\loop` nested without braces: the inner `\repeat` ends the outer body,
/// so TeX counts on forever past the unknown bound. Each round changes two counters,
/// so no state repeats and the concrete tier never cut it (128M steps on four lines).
/// Now the counters widen after `recursion_depth` rounds and the loop converges.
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
        .map(|d| d.code)
        .filter(|c| c.contains("budget") || c.contains("limit"))
        .collect();
    assert!(limits.is_empty(), "{limits:?}");
    // `recursion_depth` rounds of a body of some dozens of steps, on a few paths
    assert!(analysis.steps < 2_000_000, "{} steps", analysis.steps);
}

/// `\int_step_inline` up to an unknown bound passes its counter as digits.
/// Joined passes 1 and 2 became digits that a number scan read as any 32-bit number
/// (`-2147483647..99`), and `\int_compare` forked per sign and length (about 1000 forks,
/// measured 2026-12-21). Passes differing only in numbers now join to typed digits
/// of their hull (about 700 forks).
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

/// A gap at one place is counted to `limits.repeat_failures` and no further, then the
/// expansion is widened: a path failing at a site fails there again on every round.
mod repeated_failures {
    use satex::analysis::facts::Severity;
    use satex::analysis::machine::{Analysis, Machine};
    use satex::plugins::Kernel;
    use satex::project::config::{Config, Engine};

    /// How often the input below reaches the one failing site.
    const USES: usize = 40;

    /// A `\parshape` whose line count is unknown (the clock gives it), in `\x`'s body, so
    /// every use has the same code and span. TeX reads what follows the count as unknown
    /// (tex.web § 1248). The engine's own errors (`extra-fi`) are recovered as TeX does and
    /// never cut. A `\relax` after each use: the next `\parshape` could read as a dimension
    /// of the one before.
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

    /// The count of every unsupported row carrying `code`.
    fn rows(analysis: &Analysis, code: &str) -> Vec<u32> {
        analysis
            .facts
            .diagnostics
            .iter()
            .filter(|d| d.code == code && d.severity == Severity::Unsupported)
            .map(|d| d.count)
            .collect()
    }

    /// The default the rest of the tests assert against.
    #[test]
    fn the_default_bound_is_eight() {
        assert_eq!(Config::default().limits.repeat_failures, 8);
    }

    /// Exactly `repeat_failures` of the gap, then one `repeated-failure` saying the expansion was widened.
    #[test]
    fn one_site_reports_the_gap_exactly_the_bound_of_times() {
        let analysis = Machine::analyze(&same_gap_n_times(), None, &cfg(8));
        assert_eq!(rows(&analysis, "unknown-parshape"), vec![8]);
        assert_eq!(rows(&analysis, "repeated-failure"), vec![1]);
    }

    /// The bound is the limit's, not a constant: three means three.
    #[test]
    fn the_bound_follows_the_limit() {
        let analysis = Machine::analyze(&same_gap_n_times(), None, &cfg(3));
        assert_eq!(rows(&analysis, "unknown-parshape"), vec![3]);
        assert_eq!(rows(&analysis, "repeated-failure"), vec![1]);
    }

    /// Zero lifts the bound, as before: every occurrence is counted and nothing cuts the path.
    #[test]
    fn zero_lifts_the_bound() {
        let analysis = Machine::analyze(&same_gap_n_times(), None, &cfg(0));
        assert_eq!(rows(&analysis, "unknown-parshape"), vec![USES as u32]);
        assert_eq!(rows(&analysis, "repeated-failure"), Vec::<u32>::new());
    }

    /// The cut spends the budget on the rest of the document, not on one site: `budget-exhausted` is never reached.
    #[test]
    fn the_cut_keeps_the_run_inside_its_budget() {
        let analysis = Machine::analyze(&same_gap_n_times(), None, &cfg(8));
        assert_eq!(rows(&analysis, "budget-exhausted"), Vec::<u32>::new());
        assert!(!analysis.exhausted, "the run was exhausted");
    }
}

/// A macro whose whole body is itself (a quark such as `\q_nil`) is a fixed point by construction:
/// it takes no argument, so a re-entry at its call site never shrinks. expl3 only compares quarks,
/// but a path satex cannot rule out may expand one, as `\__prop_if_flat:NTF` reaches `\q_nil`
/// through `\exp_after:wN` in expl3-code.tex. Before, only `limits.site_expansions` (16384 rounds)
/// cut it; now `limits.recursion_depth` rounds cut it, as for a repeated gap (`repeated-failure`).
mod self_referential_macros {
    use super::{CUT_STEPS, REPEAT_CUT_STEPS};
    use satex::analysis::facts::Severity;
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
            .filter(|d| d.code == code && d.severity == Severity::Imprecision)
            .map(|d| d.message.clone())
            .collect()
    }

    /// `\q`'s call in `\edef` is reached by `\expandafter`, as `\exp_after:wN` reaches a quark
    /// in the real bug. Each call meets the state the last one did (tex.web § 390 drops the used-up
    /// body, so TeX loops in constant space): the cycle cut ends it after `cycle_after` repeats,
    /// with one `endless-loop` warning and one `recursion-widened` gap, not after 16384.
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
        let endless = analysis.facts.diagnostics.iter().filter(|d| d.code == "endless-loop").count();
        assert_eq!(endless, 1);
    }

    /// A loop that assigns each round but leaves each name as it was a round before is in the
    /// state it was in (tex.web § 366), as a quark is. pgfmath's `\pgfmath@ensurenumberlength`,
    /// given its own sentinel on a path over unknown text, loops so. The cycle cut ends it after
    /// `cycle_after` repeats, not after the 16 × 16384 rounds a writing loop otherwise gets.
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

    /// LaTeX's `\@whilesw` whose body never clears its switch, as `\clearnotecolumns` runs in an
    /// output routine. The body's `\b` meets its state of a round before. Cutting `\b` would leave
    /// the loop running, so the cut goes to `\iw`, the expansion carrying the loop, and the run
    /// reads on to `\done`. (A body closing a group each round is not met as a repeat yet: see the plan.)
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

    /// With the cycle cut off (`cycle_after: 0`), the quark rule bounds the same fixed point,
    /// by `recursion_depth`, not by a constant.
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

/// A loop reading four tokens at a time, as pgf's `\pgfprocesssplitsubpath` walks a soft path
/// to `\pgf@stop`, over text a widened loop left unknown (`\x` is "some letters"). TeX's text is
/// finite, so the walk meets `\stop` after a few rounds. satex reads the unknown text's first
/// character and puts back a rest of the same kind, so no round reads the `\stop` behind it and
/// no conditional is undecided at a loop head. The walk ran to the line budget (500M steps by
/// default): hang.tex's 30-node `\foreach` spent 420M tokens there on an infeasible `\ifpgf@worry`
/// arm. A rest read from unbounded unknown text must make progress, so the walk ends well before the budget.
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
    let cut: Vec<_> = analysis.facts.diagnostics.iter().filter(|d| d.code == "line-budget-cut").collect();
    assert!(cut.is_empty(), "the walk ran into the line budget: {} steps", analysis.steps);
    assert!(crate::support::defined(&analysis, "done"));
}

/// satex's marker for unreadable text is a fixed point: `Meaning::Unknown` on that reserved
/// symbol expands back to itself (`Machine::unknown_token`). `\exp_after:wN` reaches it in the
/// real bug (`\__prop_if_flat:NTF` in expl3-code.tex): the T-branch of `\prop_if_exist:NT` is
/// the bare `\exp_after:wN`, expanding the prop variable in place. `\pdfcreationdate` is a
/// side-effect-free source of the marker (see `tests/it/counterexamples.rs`).
///
/// Terminates with no code change: `expand_once` refuses to expand a symbol that
/// `is_unknown_marker` names and leaves it, so the marker cannot loop through itself. pdfTeX
/// then says what TeX says once the scans meet the `\relax` that `\expandafter` held back: a
/// missing number (tex.web § 446), then a missing `=` (§ 503).
#[test]
fn unknown_marker_through_expandafter_terminates_with_tex_errors() {
    let mut cfg = Config { engine: Some(Engine::PdfTeX), kernel: Some(Kernel::None), ..crate::support::config() };
    cfg.limits.steps = 200_000;
    cfg.limits.line_steps = 50_000;
    cfg.limits.seconds = 0;
    // The creation date stands for unknown text only when the clock is not assumed.
    cfg.clock = satex::project::config::Clock::Unknown;
    let analysis = Machine::analyze(
        "\\catcode`\\{=1 \\catcode`\\}=2 \
         \\edef\\b{\\expandafter\\relax\\pdfcreationdate}\\ifnum\\b=0 \\fi",
        None,
        &cfg,
    );
    let gaps: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code).filter(|&c| c != "no-format").collect();
    assert_eq!(gaps, vec!["missing-number", "missing-paren"], "{gaps:?}");
}

#[test]
fn pathological_input_terminates_within_its_budget() {
    // Generous for a debug build: a run is ~200k tokens.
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

/// Loops a real run ends, whose bound is unknown: each counts up to or grows by `\n`, read
/// from `\pdfelapsedtime`. Widening must reach a fixpoint long before any budget, so none may
/// end by a limit. Each defines `\a`, which the run calls.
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

/// `n` conditionals in a row on the unknown bound: one path per outcome is 2^n, so paths must join.
fn undecided_tests(n: usize) -> String {
    (0..n).map(|_| r"\ifnum\count1<\n \advance\count2 1 \fi\advance\count1 1 ").collect()
}

/// `n` tests each giving `\m` its own meaning or `\relax`, appended to `\c` each time: meaning and value sets stay bounded.
fn diverging_meanings(n: usize) -> String {
    (0..n).map(|k| format!(r"\ifnum\n>{k} \def\m{{a{k}}}\else\let\m\relax\fi\edef\c{{\c\m}}")).collect()
}

/// Loops that still end by a limit where they should widen: a recursion keeping a `\fi` per
/// level is cut at `limits.recursion_depth`, nested groups at `limits.line_steps`, and an
/// argument growing each pass makes a new loop head each time.
const OPEN: &[&str] = &["recursing", "nesting groups", "mutual recursion", "afterassignment", "growing argument"];

#[test]
fn undecided_loops_reach_a_fixpoint_before_any_limit() {
    converge(|what| !OPEN.contains(&what));
}

#[test]
fn deep_undecided_recursion_reaches_a_fixpoint_before_any_limit() {
    converge(|what| OPEN.contains(&what));
}

/// Runs every input `pick` accepts: each must reach a fixpoint under half the step budget,
/// with no limit reached, and a loop must run.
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
                    .filter(|d| ["budget-exhausted", "limit-reached", "repeated-failure"].contains(&d.code))
                    .map(|d| format!("{} {}", d.code, d.message))
                    .collect();
                // A recursion widened at its depth ran as a loop too.
                let looped = analysis
                    .facts
                    .diagnostics
                    .iter()
                    .any(|d| ["undecided-loop", "recursion-widened"].contains(&d.code));
                let _ = done.send((analysis.steps, limits, looped));
            })
            .unwrap();
        match ended.recv_timeout(bound) {
            Ok((steps, limits, _)) if steps >= budget / 2 || !limits.is_empty() => {
                failed.push(format!("{what}: {steps} steps, {limits:?}"))
            }
            // A loop that never ran proves nothing.
            Ok((_, _, false)) if is_loop => failed.push(format!("{what}: no undecided loop, so the input is wrong")),
            Ok(_) => {}
            Err(_) => failed.push(format!("{what}: no end within {bound:?}")),
        }
        eprintln!("{what}: {:?}", started.elapsed());
    }
    assert!(failed.is_empty(), "ended by a limit, not a fixpoint:\n{}", failed.join("\n"));
}

/// A recursion consuming digits of unknown count one by one, with an accumulator growing each
/// pass, reaches its fixpoint well inside a small step budget, with no limit reached.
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
        .filter(|d| ["budget-exhausted", "limit-reached", "repeated-failure"].contains(&d.code))
        .map(|d| d.message.as_str())
        .collect();
    assert!(limits.is_empty(), "{limits:?}");
    assert!(analysis.steps < CONVERGE_STEPS, "{} steps", analysis.steps);
}

/// hyperref's `\HyPsd@CheckCatcodes` shape over one of two texts: a scan that gives up types
/// what it read, and typed text that may be empty keeps the argument perhaps empty. Typed
/// non-empty, the end test said "not yet" on every pass and the loop never ended.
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
        .filter(|d| ["budget-exhausted", "limit-reached", "repeated-failure"].contains(&d.code))
        .map(|d| d.message.as_str())
        .collect();
    assert!(limits.is_empty(), "{limits:?}");
    assert!(analysis.steps < LOOP_STEPS, "{} steps", analysis.steps);
}

/// A call re-entered with the same arguments and input, one conditional deeper each time (its
/// `\fi` taken as argument), never ends: cut after a few rounds, not at `limits.site_expansions`.
#[test]
fn reentry_nested_deeper_each_round_is_cut_early() {
    let source = r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6 \def\x{0}\let\expandafter\x
        \def\a#1{\ifx\stop#1\relax\else\expandafter\a\fi}\a\fi\stop";
    let analysis = Machine::analyze(source, None, &cfg(200_000));
    assert!(analysis.steps < CUT_STEPS, "{} steps", analysis.steps);
    assert!(analysis.facts.diagnostics.iter().any(|d| d.message.contains("nested deeper each time")));
}

/// A call re-entered with the same arguments and the input below it unchanged, only with the
/// last round's text stacked on top, nests one level deeper each time: cut after a few rounds,
/// not at `limits.expansion_depth`. The second input is what pgf's `\pgfmath@parse@numexpr`
/// does in an error message once a join made `\pgfmath@token` one of its own parser macros.
#[test]
fn reentry_deeper_on_the_input_stack_is_cut_early() {
    for source in [
        r"\catcode`\{=1 \catcode`\}=2 \def\a{\a x}\edef\b{\a}",
        r"\catcode`\{=1 \catcode`\}=2 \def\n{}\def\p{\expandafter\expandafter\expandafter\relax\expandafter\t\n x}
          \let\t\p\message{\p}",
    ] {
        let analysis = Machine::analyze(source, None, &cfg(200_000));
        let codes: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code).collect();
        assert!(!codes.contains(&"limit-reached"), "{source}: {codes:?}");
        assert!(
            analysis.facts.diagnostics.iter().any(|d| d.message.contains("nested deeper each time")),
            "{source}: {codes:?}"
        );
        assert!(analysis.steps < CUT_STEPS, "{source}: {} steps", analysis.steps);
    }
}

/// A recursion inside each round of another: on TeX's own path the inner one overflows TeX's
/// stacks first (tex.web § 94), so the run ends there, fast, with no budget hit. This was
/// LaTeX's `\par` death cycle in a list (`\par` → `\@noitemerr` → `\@latex@error`, each cut),
/// read on for minutes.
#[test]
fn a_cut_inside_each_round_hides_no_outer_nesting() {
    let source = r"\catcode`\{=1 \catcode`\}=2 \def\b{\b x}\def\a{\b\a y}\edef\c{\a}";
    let analysis = Machine::analyze(source, None, &cfg(200_000));
    let codes: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code).collect();
    assert!(!codes.contains(&"limit-reached"), "{codes:?}");
    assert!(analysis.facts.diagnostics.iter().any(|d| d.message.contains("TeX stops here")), "{codes:?}");
    assert!(analysis.steps < CUT_STEPS, "{} steps", analysis.steps);
}

/// A recursion nesting deeper while assigning makes progress: it runs to its end, uncut.
#[test]
fn reentry_deeper_while_assigning_runs_to_its_end() {
    let source = r"\catcode`\{=1 \catcode`\}=2 \count1=0
        \def\a{\advance\count1 1 \ifnum\count1<40 \a x\fi}\setbox0\hbox{\a}";
    let analysis = Machine::analyze(source, None, &cfg(200_000));
    let codes: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code).collect();
    assert!(!codes.contains(&"recursion-widened"), "{codes:?}");
    assert!(!codes.contains(&"limit-reached"), "{codes:?}");
}

/// Paths joined at unequal input depth: code the deeper one still has to run is not one data
/// token. An x-expansion would store it unexpanded, breaking the braces ("Argument has an extra }").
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
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/termination/join-code");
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
                || d.code == "budget-exhausted"
                || (d.code == "limit-reached"
                    && ["limits.steps", "limits.seconds"].iter().any(|l| d.message.contains(l)))
        })
        .map(|d| format!("{} {}", d.code, d.message))
        .collect();
    assert!(bad.is_empty(), "{bad:?}");
}

/// A cut ends a recursion reading its terminator from the list below it: the `{\stop…}` group
/// and the `\stoppoint` `\stop` is delimited by. What the cut left after its `\unknown` may have
/// been taken as arguments, so a `}` an argument scan meets there is not TeX's "Argument has an
/// extra }". The argument is unknown, the braces stay balanced, and the definition ends at its own `}`.
#[test]
fn text_a_cut_left_raises_no_extra_brace() {
    let prelude = r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6 \catcode`\ =10
        \def\empty{}\def\start#1{#1\start\empty}";
    // A delimited argument and an undelimited one.
    for tail in [
        r"\def\stop#1\stoppoint{}\edef\result{\start abcdef{\stop x}\stoppoint}",
        r"\def\stop#1{}\edef\result{\start abcdef{\stop}}",
    ] {
        let source = format!("{prelude}{tail}\\def\\after{{}}");
        let analysis = Machine::analyze(&source, None, &cfg(200_000));
        let ds = &analysis.facts.diagnostics;
        assert!(ds.iter().any(|d| d.code == "recursion-widened"), "no cut: {source}");
        assert!(!ds.iter().any(|d| d.message.contains("extra }") || d.code == "runaway-argument"), "{source}: {ds:?}");
        for name in ["result", "after"] {
            assert!(analysis.facts.defs.iter().any(|d| analysis.interner.name(d.name) == name), "{name}: {source}");
        }
    }
}

/// Intuition: a call cut in an `\edef` leaves its caller's code unread: here the rest of a list walk, `,`. Run on
/// its own, that code wrote a `,` behind the unknown text, an end no text TeX makes has. The definition is unknown
/// from the cut on instead. The walk of unknown text in the output routine ends where its first argument may, the
/// one that grows on known text in a cut.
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
        // Reached before the line's budget.
        config.limits.expansion_depth = 64;
        let a = Machine::analyze(source, None, &config);
        let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code).collect();
        assert!(codes.contains(&end), "no {end}: {codes:?}");
        let result = crate::support::last_body(&a, "result");
        assert!(!result.is_empty() && !result.trim_end().ends_with(','), "{result}");
        assert!(crate::support::definition(&a, "after").is_some(), "the run reads on");
    }
}

/// `\item#1,` reads its argument in unknown text, which may hold the comma: TeX makes `{[a]}b,` of the mark `a,b`.
/// Where no path may part, no one text covers both ends, so the expansion is unknown as a whole. Bugs pinned: past
/// `limits.choices` the text behind the comma was lost, and on a page being made each scan was taken to end in the
/// text, the second one too, so `\wrap` met the `}` and an error no run has was reported.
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
            if let Some(d) = a.facts.diagnostics.iter().find(|d| errors.contains(&d.code)) {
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

/// A summarized loop never ends the analysis: the input after it (a second file here) is still read.
#[test]
fn a_summarized_loop_leaves_the_rest_of_the_document_read() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/termination/rest-read"),
    );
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
    let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code).collect();
    assert!(!codes.contains(&"analysis-ended-early"), "{codes:?}");
    // Its groups widen to any number: it may meet a fixpoint, not a summary.
    let ends = codes.iter().any(|c| matches!(*c, "recursion-widened" | "undecided-loop"));
    assert!(ends, "the loop is joined or summarized: {codes:?}");
    let reached = analysis.facts.diagnostics.iter().any(|d| d.message.contains("not reached"));
    assert!(!reached, "the second file was not read");
    assert!(analysis.files.iter().any(|f| f.path.ends_with("rest.tex")), "rest.tex is read");
}

/// A summarized loop in the body consumes no source: the text and the `\section` after it are still read.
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
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/termination/no-gobble");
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
    let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code).collect();
    // Its groups widen to any number: it may meet a fixpoint, not a summary.
    let ends = codes.iter().any(|c| matches!(*c, "recursion-widened" | "undecided-loop"));
    assert!(ends, "the loop is joined or summarized: {codes:?}");
    assert!(!codes.contains(&"analysis-ended-early"), "{codes:?}");
    let label = analysis.interner.lookup("r@sec:after").or_else(|| analysis.interner.lookup("sec:after"));
    let seen = format!("{:?}", analysis.facts.diagnostics).contains("sec:after")
        || label.is_some()
        || analysis.document_depth.is_some();
    assert!(seen, "the \\section after the loop is read: {codes:?}");
}

/// The termination guard (`limits.line_steps`): each loop ends within the bound with the next
/// line read, once as the precision cuts leave it and once with them all off. With the guard
/// alone, a second loop on the line skips its rest and the next line is read. The run takes at
/// most 3 times the budget per line read.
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
            let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code).collect();
            let defined = |name: &str| a.facts.defs.iter().any(|d| a.interner.name(d.name) == name);
            assert!(defined("Next"), "the next line is read ({alone}): {codes:?}");
            assert!(!a.exhausted, "{codes:?}");
            if alone {
                assert!(codes.contains(&"line-budget-cut") && codes.contains(&"stalled-line-skipped"), "{codes:?}");
                // Dropped, not run: it may be defined, no more.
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
    fn endless_loop_in_an_edef() {
        check("\\def\\l{\\ifnum\\count1>0 x\\expandafter\\l\\else\\expandafter\\l\\fi}", "\\edef\\e{\\l}");
    }
}

/// Documents with unknown values still converge: each reaches its end with few paths, by the
/// abstraction (exact `\relax` for a `\csname` that can spell no defined name) or the per-site
/// fork budget, never by running out of steps.
mod convergence {
    use satex::analysis::machine::{Analysis, Machine};
    use satex::project::config::Config;

    fn latex(name: &str, source: &str, tune: impl Fn(&mut Config)) -> Option<Analysis> {
        if !crate::support::installed() {
            return None;
        }
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/convergence").join(name);
        let dir = crate::support::scratch_dir(dir);
        let main = dir.join("main.tex");
        std::fs::write(&main, source).expect("the document is written");
        let mut cfg = crate::support::discover(&dir);
        cfg.cache.dir = Some(dir.join("cache"));
        tune(&mut cfg);
        crate::support::seed_kernel(&cfg);
        Some(Machine::analyze(source, Some(&main), &cfg))
    }

    /// The run reads `\end{document}`, stopped by no budget, within `forks` undecided choices.
    /// Every path dropped at some point is no end: the run reads on from there (`analysis-ended-early`).
    fn converged(a: &Analysis, forks: u64) {
        let budgets = ["limits.steps", "limits.seconds", "limits.line_steps", "limits.memory"];
        let cut: Vec<String> = a
            .facts
            .diagnostics
            .iter()
            .filter(|d| {
                d.code == "budget-exhausted"
                    || d.code == "line-budget-cut"
                    || (d.code == "limit-reached" && budgets.iter().any(|b| d.message.contains(b)))
                    || (d.code == "analysis-ended-early" && d.severity != satex::analysis::facts::Severity::Imprecision)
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

    /// (1) Three nested maps over constant lists whose body defines a name built with an unknown:
    /// `\cs_new:cpe` finds each name free (no defined name has its known prefix and suffix), so it
    /// never takes the error path that wraps its message over the unknown text.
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

    /// (2) Thirty TikZ nodes whose text width depends on a random number, with pgfmath, `\colorlet` and positioning.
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
        // A library scan running to the file's end gives the text back, so the rest is read too.
        converged(&a, TIKZ_NODES_FORKS);
    }

    /// Forks the thirty nodes of [`tikz_nodes_of_unknown_width`] may take.
    const TIKZ_NODES_FORKS: u64 = 32_000;

    /// (2a) One node's color of (2): `\colorlet` over a pgfmath result of unknown value. xcolor
    /// reads the percentage digit by digit (xcolor.sty 407, 591), so its digit arms must rejoin
    /// within the line, on few paths and within one node's share of (2)'s forks. Bug (2026-11-17,
    /// owner p1): 1.3k forks and 8 paths to the line's end, as the digit-split wait in `partner`
    /// counts the parked arms but not the running one, so four arms at one place wait for a fifth.
    /// Since p1c (`\meaning` keeps typed digits): 700 forks, but 14 paths still meet only at the
    /// line's end, as the percentage is any dimension (pgfmath's result types as -16384..16383)
    /// and xcolor's clamps (xcolor.sty 479) part each component in three.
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

    /// (2a'') A learned effect must not turn a bounded `\pgfmathresult` into a color error. After
    /// two `\pgfmathparse` on constants, the call on `(1+\pdfuniformdeviate 5)*2+3` forks, so it is
    /// cut and replaced by what the earlier runs left, each name widened to its type
    /// (`call-learned-effect`). `\pgfmathresult` then holds any dimension (-16384..16383) instead of
    /// 5..14, and xcolor's `\XC@c@lcR#1.#2.#3:` (xcolor.sty 477-480) and `\XC@vec` (430) read text
    /// of no known shape: missing numbers, runaway arguments, unit errors, and other files' text run
    /// as code. pdflatex compiles this with no error and defines `\color@c1`. Bug (2026-12-08): inside
    /// a `tikzpicture` the same chain drops `\XC@sdef` (xcolor.sty 122, argument-ends-in-unknown) and
    /// `fill=c1` reads no color. Bug (2026-12-25): the text of `\XC@clean` (354-357) was one token or more, and on the
    /// path of one token `\@gobbletwo` met the `}` of the `\edef`: its `\par` went into the color. The library's call
    /// compiles, so its text holds both arguments (pdflatex: `,,` and then the values).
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

    /// (2a') The number of (2a) keeps its bound through pgfmath: parse, operand stack and print of
    /// `1+\pdfuniformdeviate 5`, then `*2+3`, stay within their intervals, so no later test parts on
    /// a wider range. Pins that (2a)'s paths come from xcolor's digit handling, not from a pgfmath
    /// result of any value (2026-11-17, p1d: it was thought to type as -16384..16383).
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

    /// (2a'') A printed dimension handed to `\pgfmathsetlength` keeps its bound. pgfmath reads the fraction one
    /// digit at a time, so its arms hold the number at several lengths and join to one of several texts, each
    /// with unknown digits after the point.
    /// Bug: a number scan parted only texts it could read exactly, so `\pgfmath@dimen=<one of them>pt` was any
    /// dimension. Every coordinate tikz computes from a length of unknown value then lost its bound, and pgf's
    /// rounded corners raised a false "divide by zero".
    #[test]
    fn a_printed_dimension_keeps_its_bound_through_pgfmathsetlength() {
        // `\src` is in 10pt..29pt.
        let body = r"\newdimen\src \newdimen\mine \src=\dimexpr 10pt+\pdfuniformdeviate 20pt\relax
\pgfmathsetlength\mine{\the\src}
\ifdim\mine<10pt \gdef\Wide{}\fi \ifdim\mine>30pt \gdef\Wide{}\fi";
        let Some(a) = latex("pgfmath-printed-dimen", &document("\\usepackage{tikz}", body), |_| {}) else { return };
        assert!(crate::support::undefined(&a, "Wide"), "the length left its interval");
    }

    /// (2b) A mix percentage of typed digits (5..9). xcolor sanitizes the spec with `\meaning`
    /// (`\XC@edef`), which must give the typed digits back as they are: category 12 (tex.web § 465).
    /// Bug (2026-11-17, p1c): `\meaning` printed them as typed text of no bound, the percentage
    /// became any dimension, and each component's digits split by length (88 forks, 7 paths).
    #[test]
    fn mixing_a_color_by_typed_digits_keeps_their_bound() {
        const FORKS: u64 = 8;
        // `\strip@pt` forks once on whether the fraction is 0.
        const PATHS: usize = 2;
        let body = r"\makeatletter\edef\r{\the\numexpr\pdfuniformdeviate 5+5\relax}
\extractcolorspecs{blue!\r!red}\m\c";
        let Some(a) = latex("typed-mix", &document("\\usepackage{xcolor}", body), |_| {}) else { return };
        converged(&a, FORKS);
        assert!(a.peak_paths <= PATHS, "{} paths", a.peak_paths);
    }

    /// An environment whose name is one of two: `\end` looks its hooks up by a name holding the
    /// one-of token, many `\cs:w` at one site. Past the fresh entries of that point the token is an
    /// unknown part of the name: summarized, not parted again per lookup (2k forks).
    #[test]
    fn environment_named_one_of_two_ends_in_few_forks() {
        let preamble = r"\newenvironment{va}{}{}\newenvironment{vb}{}{}
\edef\which{\ifodd\pdfuniformdeviate9 va\else vb\fi}";
        let body = r"\expandafter\begin\expandafter{\which}\expandafter\end\expandafter{\which}";
        let Some(a) = latex("one-of-environment", &document(preamble, body), |_| {}) else { return };
        converged(&a, 300);
    }

    /// hyperref's `\pdfstringdef` of an unknown page number, plain and as its page anchors make it:
    /// its char loop ends on every path, not at `limits.line_steps`.
    #[test]
    fn pdf_string_of_an_unknown_page_number() {
        let body = r"\makeatletter\c@page=\pdfuniformdeviate 9 \relax
\pdfstringdef\x{\thepage}
{\let\@number\@firstofone\Hy@unicodefalse\pdfstringdef\x{\thepage}}";
        let Some(a) = latex("pdfstring-page", &document(r"\usepackage{hyperref}", body), |_| {}) else { return };
        // hyperref's Unicode conversion (`\HyPsd@DoConvert`, a test per character) runs here since group
        // ends restore exact meanings; a leaked unknown meaning skipped it before (18k forks).
        converged(&a, 32_000);
    }

    /// Intuition: expl3's `\tl_build` text ends in its mark, which is read as a delimiter. After a loop of unknown
    /// length the text is known by its class alone, and the mark is somewhere in it. Bug pinned: the walk over such
    /// text took its last rest for text without the mark, met the `}` after it and reported "Argument of
    /// \__tl_build_get:w has an extra }". fontspec's `\newfontfamily\greekfont{FreeSerif}[Script=Greek]` showed it.
    /// pdflatex raises no error, however often the loop runs.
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

    /// (3) An expl3 loop whose bound is `\pdfelapsedtime`.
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

    /// (4) A beamer frame with microtype and a font size that is not known.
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

    /// `\csname` of a name with an unknown part that can spell no defined name gives `\relax`, as
    /// TeX does for every undefined name (tex.web § 372), so a test of it is decided. Once such a
    /// name may be or is defined, the test is undecided again.
    #[test]
    fn a_csname_that_can_spell_no_defined_name_is_relax() {
        const HEAD: &str = "\\catcode`\\{=1 \\catcode`\\}=2 \\count1=\\pdfelapsedtime \\edef\\u{\\the\\count1}";
        const TEST: &str = "\\expandafter\\ifx\\csname a\\u b\\endcsname\\relax\\def\\Free{}\\else\\def\\Taken{}\\fi";
        let run = |defs: &str| {
            let a = Machine::analyze(&format!("{HEAD}{defs}{TEST}"), None, &super::cfg(1_000_000));
            (crate::support::presence(&a, "Free"), crate::support::presence(&a, "Taken"))
        };
        assert_eq!(run(""), ("1", "0"));
        // Digits never spell letters: only a name with digits between.
        assert_eq!(run("\\def\\axyb{}"), ("1", "0"));
        assert_eq!(run("\\expandafter\\def\\csname a42b\\endcsname{}"), ("?", "?"));
        // The same digits spell the same name: the one just defined.
        assert_eq!(run("\\expandafter\\def\\csname a\\u b\\endcsname{}"), ("0", "1"));
        assert_eq!(run("\\def\\cxyd{}\\def\\xab{}"), ("1", "0"));
    }

    /// A number's digits in a name spell only the values `\the` prints: 10..89 never spells `0`, so
    /// pgfmath's `0x` prefix stays undefined for it, also after the digits went through a macro.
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

    /// A place that keeps parting paths stops once it passed `limits.site_forks` while one line is
    /// read: its conditional is widened and the run reads on, not spending the budget.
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
        let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code).collect();
        assert!(codes.contains(&"site-forks-widened"), "{codes:?}");
        assert!(!codes.contains(&"line-budget-cut"), "{codes:?}");
        assert!(crate::support::defined(&a, "Next"), "{codes:?}");
        assert!(crate::support::maybe_defined(&a, "Zero") && crate::support::maybe_defined(&a, "One"), "{codes:?}");
        assert!(a.forks <= 2 * u64::from(SITE_FORKS), "{} forks", a.forks);
    }

    /// A loop a known test ends is followed to its end, however often an undecided test in it parts paths that meet
    /// again: `limits.site_forks` counts the choices since they last did.
    #[test]
    fn arms_that_meet_in_a_counted_loop_spend_no_fork_budget() {
        let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\count1=\\pdfelapsedtime
\\def\\x{\\ifnum\\count1>\\count2 \\count3=1 \\fi\\advance\\count2 1 \\ifnum\\count2<100 \\expandafter\\x\\fi}\\x
\\edef\\R{\\the\\count2}
";
        let mut cfg = super::cfg(1_000_000);
        cfg.limits.site_forks = 4;
        let a = Machine::analyze(source, None, &cfg);
        let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code).collect();
        assert!(!codes.contains(&"site-forks-widened"), "{codes:?}");
        assert_eq!(crate::support::body(&a, "R"), "100", "{codes:?}");
    }

    /// A widened conditional runs what its arms may do, but a `\let` separator (expl3's
    /// `\__int_sep:`) after `\expandafter` defines nothing: the name past it expands first. An alias
    /// of `\number` there keeps its meaning.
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
        let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code).collect();
        assert!(codes.contains(&"site-forks-widened"), "{codes:?}");
        assert_eq!(crate::support::body(&a, "Check"), "12", "{codes:?}");
    }

    /// A `\let` separator read as a delimiter by a macro called before it (expl3's
    /// `\__int_mod:ww ... \__int_sep: \__int_eval_end:`) defines nothing: the alias after it keeps its meaning.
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
        let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code).collect();
        assert!(codes.contains(&"site-forks-widened"), "{codes:?}");
        assert_eq!(crate::support::body(&a, "Check"), "y", "{codes:?}");
    }

    /// A test of `\numexpr x-10` narrows `x` on each arm (`\ifcase` and `\ifnum` alike), so
    /// `\int_to_Hex:n`'s base recursion ends by intervals.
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

    /// Steps a document whose message text is one of a few known texts may take: the bare article takes about half.
    const WRAP_STEPS: u64 = 2_000_000;
    /// Undecided choices it may make: a few per possible text.
    const WRAP_FORKS: u64 = 200;

    /// A document that sets `\l_my_tl` to `value` and then runs `call`.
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
            .map(|d| d.code)
            .collect();
        assert_eq!(unsupported, Vec::<&str>::new());
    }

    /// expl3's `\iow_wrap` (every message) cuts text into chunks of eight tokens. Over one of several
    /// texts its loop converges in a few paths per text, not a fork per chunk.
    #[test]
    fn a_message_wrapped_over_one_of_several_texts_converges() {
        wrap_document(
            "iow-wrap-one-of",
            r"\int_case:nnF { \pdfuniformdeviate 4 } { {0}{a~b} {1}{d} {2}{ccccccccccccccccccc} } { \c_space_tl }",
            r"\msg_warning:nnee { my } { x } { \l_my_tl } { \l_my_tl \l_my_tl }",
        );
    }

    /// A scan that gave up gives the document text it read back to the file: no path of the message
    /// reads the document ahead of the others, so none runs off its end or ends in the message's group.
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
        let found: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code).filter(|c| read_on.contains(c)).collect();
        assert_eq!(found, Vec::<&str>::new());
        assert!(crate::support::defined(&a, "SatexReachedEnd"));
    }

    /// The same over several unknown chunks: a word longer than a line, and runs of spaces.
    #[test]
    fn a_message_wrapped_over_unknown_chunks_long_words_and_spaces_converges() {
        wrap_document(
            "iow-wrap-edge",
            r"\int_if_odd:nTF { \pdfuniformdeviate 4 } { a~b } { \int_if_odd:nTF { \pdfuniformdeviate 4 } { d~~~e } { ccccccccccccccccccc } }",
            r"\msg_warning:nnee { my } { x } { \l_my_tl ~ \int_eval:n { \pdfuniformdeviate 99 } ~ \l_my_tl }
  { averyveryverylongwordwithoutanyspaceinitthatrunsfarpastthelinewidthofseventynineletters ~~ \l_my_tl }",
        );
    }

    /// `analysis.assume_messages_output_only`: a wrap over unknown text is one step leaving unknown
    /// string text, stated as an assumption. The code the wrap runs before it (#3, the text's
    /// expansion) still runs; a wrap over known text runs for real.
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
        a.facts.diagnostics.iter().filter(|d| d.code == "message-output-only").count()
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

    /// A loop whose flag a macro in a widened conditional clears (scrlayer-notecolumn's
    /// `\ifeof\slnc@file\@tempswafalse\fi` over a joined stream): the flag may be false after it, so the loop may end.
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
        let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code).collect();
        assert!(codes.contains(&"undecided-condition"), "{codes:?}");
        assert!(!codes.contains(&"line-budget-cut"), "{codes:?}");
        assert!(crate::support::defined(&a, "Next"), "{codes:?}");
    }
}

/// The names expanded as undefined on an exact path, and where each cut fell, when the
/// look-ahead document, with `\h{V}` `calls` times, runs with [`JOB_BUDGET`] steps a line.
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
        .filter(|d| d.code == "line-budget-cut")
        .map(|d| (d.span.line, d.span.col))
        .collect();
    (never, cuts)
}

/// The look-ahead line of [`look_ahead_cut`].
const LOOK_AHEAD_LINE: u32 = 2;

/// More steps than the start of the job takes on line 1: cut there, what the kernel's own start may set (any category
/// of any character) leaves nothing to look at behind it.
const JOB_BUDGET: u64 = 6_000;

/// Calls whose look-aheads alone pass the budget, so its cut falls in one of them.
const LOOK_AHEAD_CALLS: usize = 400;

/// Calls so few that the cut falls where the paragraph starts, at `x`.
const PARAGRAPH_CALLS: usize = 1;

/// Intuition: a line-budget cut that drops no list (the lists left call the document's text: a
/// `\@ifstar`/`\@ifnextchar` look-ahead) widens only what was written since that text, never every
/// name. `\newcommand` stays the kernel's, so `\foo` is defined after the cut. Pins a cut that widened every name.
#[test]
fn cut_after_a_look_ahead_keeps_earlier_definitions() {
    let (never, cuts) = look_ahead_cut(LOOK_AHEAD_CALLS);
    assert!(cuts.iter().any(|&(line, _)| line == LOOK_AHEAD_LINE), "no cut in the look-ahead: {cuts:?}");
    assert!(never.is_empty(), "undefined on an exact path: {never:?}");
}

/// Intuition: a cut where a paragraph starts (`\everypar`, the kernel's hooks, an expl3 group
/// open) leaves the run approximate, not exact. `\newcommand\foo` after it still defines `\foo`,
/// or the path is marked approximated. Pins `\foo` expanded as undefined on an exact path after such a cut (a false error).
#[test]
fn a_cut_where_a_paragraph_starts_keeps_later_definitions() {
    let (never, cuts) = look_ahead_cut(PARAGRAPH_CALLS);
    assert!(cuts.iter().any(|&(line, _)| line == LOOK_AHEAD_LINE), "no cut on the line: {cuts:?}");
    assert!(never.is_empty(), "undefined on an exact path: {never:?} (cuts {cuts:?})");
}

/// Lint probes share the run's clock: past `limits.seconds` they stop at once, and their findings are not kept for a later hover.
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

/// A line cut on the look-ahead after a number leaves a `\fi` of a conditional opened before the
/// output routine, in library code, for the next. The cut refuses its read and the output routine
/// may not close it. Pending `\fi`s must stop there, at every phase of the budget check.
#[test]
fn a_cut_before_a_pending_fi_in_the_output_routine_ends() {
    // `limits.line_steps`, and the steps between two budget checks: every phase of the check against the look-ahead is tried.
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

/// `limits.call_memo_steps` of the tests that keep call effects.
const KEPT_CALL_STEPS: u32 = 500;

/// Runs `source` with kept call effects ([`KEPT_CALL_STEPS`]) and without, the plain catcodes set first.
fn memo_runs(source: &str) -> [satex::analysis::machine::Analysis; 2] {
    let source = format!("{}{source}", crate::support::PRELUDE);
    [KEPT_CALL_STEPS, 0].map(|memo| {
        let mut cfg = cfg(1_000_000_000);
        cfg.limits.call_memo_steps = memo;
        Machine::analyze(&source, None, &cfg)
    })
}

/// Every expansion site of `a` with its count, sorted: what a replay must leave as a run does.
fn expansion_counts(a: &satex::analysis::machine::Analysis) -> Vec<(u32, u32, u32)> {
    let mut c: Vec<_> = a.facts.expansions.iter().map(|e| (e.span.line, e.span.col, e.count)).collect();
    c.sort();
    c
}

/// Intuition: a call whose run passed `limits.call_memo_longest` keeps no effect, also when the
/// record stack is full. A tail-recursive loop keeps its first records open to its end (each
/// call's text ends where the next begins), so no new record is pushed. Bug pinned: the limit
/// was checked only when a record could be pushed, so these records logged every read and
/// expansion to the loop's end (a 1M-round loop: 300 MB, a third of its time) and still kept their effects.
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
    // Each run of `\upto` takes some 30k steps: under the default limit its effect is kept.
    let (long, short) = (run(1_000_000), run(1_000));
    assert!(long.call_memo[0] > 0, "{:?} kept, replayed, saved", long.call_memo);
    assert_eq!(short.call_memo[0], 0, "{:?} kept, replayed, saved", short.call_memo);
    assert!(crate::support::defined(&short, "got"));
}

/// A long call met again on the same text, reading the same values, makes the assignments its
/// first run left instead of running. The kept writes are every write the run left, also one
/// leaving the old value: the call after `\gdef\got{0}` must leave 300 again, not 0.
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
    // The first call is only noted, the second keeps, four replay: the `\\xdef` asks only whether
    // what it replaces is defined, which `\\gdef\\got{0}` leaves as it was.
    assert_eq!(kept.call_memo[1], 4, "{:?} kept, replayed, saved", kept.call_memo);
    // Replays of the loop save three of the six runs, at least a third of all steps.
    assert!(kept.steps * 3 <= ran.steps * 2, "{} steps kept, {} run", kept.steps, ran.steps);
}

/// Intuition: a replay stands for the steps its run took, plus one for its call. A run with
/// replays inside keeps its steps without their extra ones, so replaying `\outer` (which replayed
/// `\upto` inside) counts what running it counts, plus one. Bug pinned: the extra steps of nested
/// replays piled up in the outer kept effect (10 steps apart for 6 replays).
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

/// Intuition: a replayed call stands for its run, including what TeX read its arguments' tokens
/// as. A replay at another call reads that call's tokens: `300` is a number at each of the three
/// calls, replayed or run. Bug pinned: a replay left the types of its run's tokens only (the kept
/// call's), so the calls it stood for had untyped arguments, and what the linter and editor read
/// of the user's text depended on which calls were replayed.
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

/// Intuition: kept effects are bounded by their size, `limits.call_memo_bytes`, not their number:
/// 100k effects of any size held a quarter of a thesis run's memory. Past the bound the least
/// recently used go and the newest is kept: with room for one, `\upto{300}` and `\upto{301}`
/// called in turn push each other out and none replays; with the default room both replay.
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

/// Intuition: kept effects past their bytes go least recently used first, so a call replayed all
/// along stays while calls met in passing come and go. Bug pinned: at the bound all went at once,
/// and a repeated tikz picture lost its kept effects each time other calls filled the room (8
/// copies of one picture ran each anew). Here the room holds two: `\upto{300}` replays between
/// each pair of other calls. The count runs in a number scan: no call inside `\upto` is kept besides it.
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
    // The room two kept effects take: the least in which one replays after another was kept.
    // An effect larger than the room is kept alone, so one alone does not measure it.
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

/// Intuition: a kept effect counts each site its run expanded, and a replay adds those counts: a
/// loop of 300 rounds meets its few sites 300 times each, held as a site and a count. Bug pinned:
/// an effect held one entry per expansion, so a loop's effect was some 30 times its size, filled
/// `limits.call_memo_bytes` early and made each replay walk them all. Counts stay as when every
/// call runs (a guard: they were right before too).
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

/// Intuition: a loop's sites take turns, so a site met again adds to its entry in the use log,
/// and a kept inner call's uses are taken once by the calls around it. A replay of `\outer` still
/// counts every expansion its run made, the kept `\upto` inside it too. Pins: counts equal with
/// and without kept effects when uses repeat apart and nest.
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

/// Intuition: a replay inside a recorded run hands that run its uses as one part of the log, and
/// the part takes one place of it. Two replays in a row, and a call recorded right after a replay,
/// count only what each met. Bug class pinned: a part without a place of its own is taken by a
/// recording begun right after it, which then counts the replay's uses as its own, and every
/// replay of that recording counts them again.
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

/// Intuition: a loop calls a kept call from one site, round after round: each round meets the same
/// sites as the last, and a recording begun after the previous run ended counts its own uses, not
/// the entries that run left in the log. Bug class pinned: a use met again merged into an entry of
/// a run already ended (the log place a part or record holds), so the later run lost uses and
/// replays counted fewer expansions than the runs made.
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

/// Intuition: a kept call has a variant per state it read (here the meaning of `\sw`), and a call
/// in a state it was kept in replays that variant, whichever order the states came in. Each of the
/// three trailing calls replays one of three variants kept before. Bug class pinned: the lookup
/// tree (`Sieve`) followed one branch of a read only, so the other values' variants were never
/// found and ran again. Counted as the difference of two runs, no absolute number.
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

/// Intuition: `limits.call_memo_uses` bounds the uses a run met, not the entries its log holds: a
/// loop over a few sites logs few entries but meets its sites 300 times apart. Pins: the bound keeps
/// its meaning while the log holds each site once.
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

/// Intuition: a call kept in more states than `limits.call_memo_variants` drops the state it met
/// least recently, not the one kept first. Bug pinned: the oldest variant went even when it was the
/// one replayed all along, so a loop that kept returning to one state ran it anew. `\upto` reads
/// `\m`: state 0 replays, 1 and 2 are kept in passing, and with room for two, state 0 replays again after 2 is kept.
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

/// Intuition: a call's variants are looked up by a tree of what they read, each name peeked once
/// on the paths the state agrees with. `\\work` reads `\\x` in odd states only, so its variants read
/// different names. Each call still takes the variant of its own state, also after older variants
/// gave way (room for three of five states) and the tree dropped them. Bug pinned: a lookup
/// printing the state once per variant cost more than the runs it saved (a thesis: a thousand names peeked per lookup).
#[test]
fn many_variants_of_a_call_each_replay_their_own_state() {
    let states = [0, 1, 2, 3, 4, 0, 1, 4, 3, 2, 1, 0];
    let calls: String = states.iter().map(|m| format!("\\m={m} {}", "\\upto ".repeat(3))).collect();
    // Each call logs 600 + its state, plus `\\x` (5) in odd states.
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

/// Runs `\work` once per state, each a list of `\name=value` settings, with room for `variants`
/// kept effects; returns the replays and whether `\r`'s log after each call is `want`. `\cnt`
/// counts to 600, so each run is long enough to keep.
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

/// Intuition: a call keeps at most `limits.call_memo_variants` effects. Ten states are kept in turn,
/// then met again newest first: room for five replays the five newest, room for ten replays all ten.
/// Bug pinned: 64 variants per call, 46 met per lookup on a thesis, most never replayed.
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

/// Intuition: two runs that made the same effect and read alike but for `\f` merge into one kept
/// effect for both values, so with room for one variant both replay. `\f=3` makes another effect:
/// not covered, it runs and leaves 700 (its first run makes the `+100` site's fact and keeps
/// nothing; the second evicts the merged variant, so `\f=1` runs last). Bug pinned: one value per
/// variant, so a call alternating two states that do not matter to it ran every time.
#[test]
fn a_merged_variant_replays_for_each_value_it_met() {
    let work = r"{\global\r=\numexpr\cnt0\ifnum\f>2 +100\fi\relax}";
    let states = ["\\f=1", "\\f=2", "\\f=1", "\\f=2", "\\f=3", "\\f=3", "\\f=1"];
    let want = "600,600,600,600,700,700,600,";
    assert_eq!(memo_states(work, &states, want, 1), (2, true));
}

/// Intuition: runs differing in two reads never merge: a guard of both values each would admit
/// pairs no run met. `(1,1)` and `(2,2)` leave 600, the mixed pairs 700, each kept alone and
/// replayed, but `(1,2)`: its first run makes the `+100` site's fact and keeps nothing. Bug class
/// pinned: a merge across two reads replays 600 for `(1,2)`.
#[test]
fn a_merge_never_covers_pairs_no_run_met() {
    let work = r"{\global\r=\numexpr\cnt0\ifnum\f=\g\else+100\fi\relax}";
    let pairs = ["\\f=1 \\g=1", "\\f=2 \\g=2", "\\f=1 \\g=2", "\\f=2 \\g=1"];
    let states: Vec<&str> = pairs.iter().chain(&pairs).copied().collect();
    let want = "600,600,700,700,".repeat(2);
    assert_eq!(memo_states(work, &states, &want, 5), (3, true));
}

/// Intuition: a name the run assigns before reading it is read as the run left it: its value
/// outside does not split variants. `\tmp` holds other text before each call, which the call
/// defines anew, so the calls after the first kept one replay. A read after a group restored `\tmp`
/// sees the outside value again and still guards: `\outer` there must count.
#[test]
fn a_read_of_what_the_run_assigned_guards_nothing() {
    let work = r"{\def\tmp{7}\global\r=\numexpr\cnt0+\tmp\relax}";
    let states = ["\\def\\tmp{1}", "\\def\\tmp{2}", "\\def\\tmp{3}", "\\def\\tmp{4}"];
    assert_eq!(memo_states(work, &states, "607,607,607,607,", 5), (3, true));
    let work = r"{\begingroup\def\tmp{7}\endgroup\global\r=\numexpr\cnt0+\tmp\relax}";
    let states = ["\\def\\tmp{1}", "\\def\\tmp{2}", "\\def\\tmp{1}", "\\def\\tmp{2}"];
    assert_eq!(memo_states(work, &states, "601,602,601,602,", 5), (2, true));
}

/// Intuition: an open recording is bounded by the sites its run meets (`limits.call_memo_uses`),
/// not only by its steps: past the bound it keeps nothing and its log stops growing, sound since a
/// dropped recording is a miss. `\upto{300}` meets `\step` 300 times: room for 100 uses keeps
/// nothing, the default room replays. Bug pinned: a recording open across a tail recursion grew its
/// use log without bound (a fifth of a recursive loop's time).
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

/// Misses of a definition in one place say little of its calls elsewhere: short `\upto{1}` runs
/// (below `call_memo_steps`) used up its probes, and the many long `\upto{300}` calls after them
/// were never recorded again. In a thesis, pgfmath's parser missed this way in the first calls of
/// the body, so every later tikz picture ran without kept effects (a sankey diagram 120M -> 170M
/// steps on its line). A probed-out definition is probed again after geometrically more calls.
#[test]
fn early_misses_do_not_stop_recording_for_good() {
    let probes = usize::from(cfg(1).limits.call_memo_probes);
    // `probes` misses, then `probes` refused calls, then noted, kept, replayed.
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

/// A definition whose kept effects never stand again costs a record and a lookup over all its
/// variants per call, and saves nothing: `\\lst@GFM@` or expl3's regex state in a thesis, a fifth
/// of the run. Here each call reads a counter the call before changed, so no lookup finds a kept
/// effect. After `limits.call_memo_dry` such lookups in a row, the definition is no longer recorded
/// or looked up until probed again ([`early_misses_do_not_stop_recording_for_good`]). The calls
/// still run, so what they leave is the same.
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
    // Without the bound every call from the second on keeps a variant that never stands.
    assert!(wet.call_memo[0] as usize >= calls - 2, "{:?} kept, replayed, saved", wet.call_memo);
    // With it the definition is probed again only after geometrically more calls.
    assert!(dry.call_memo[0] * 2 < wet.call_memo[0], "{:?} kept with, {:?} without", dry.call_memo, wet.call_memo);
}

/// Intuition: whether a kept effect ever stands again hangs on the arguments, not on the definition
/// alone. `\work s` leaves the same each time and replays. `\work n` counts on, so each run meets a
/// state no kept one stood in. Bug pinned: the replays of the first reset the definition's dry count
/// ([`kept_effects_that_never_stand_stop_being_recorded`]), so every `\work n` was recorded, kept and
/// looked up for nothing: a table package's cell machine, where the kept effects cost a quarter more
/// than they saved. Those arguments now run dry by themselves and are probed again after
/// geometrically more calls. The other calls replay as before, and what is left is the same.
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
        // Met once, kept at the second call, replayed from the third on.
        assert!(a.call_memo[1] as usize + 4 > calls, "{:?} kept, replayed, saved", a.call_memo);
    }
    assert_eq!(dry.call_memo[1], wet.call_memo[1], "only `\\work s` replays, bounded or not");
    assert_eq!((dry.tex_steps(), expansion_counts(&dry)), (wet.tex_steps(), expansion_counts(&wet)));
    // Without the bound every `\work n` from the second on keeps a state that never stands.
    assert!(wet.call_memo[0] as usize >= calls - 2, "{:?} kept, replayed, saved", wet.call_memo);
    // With it: 8 lookups, then 8, 16, 32 and 64 calls unrecorded with 4 lookups after each, so 24 of 200.
    assert!(dry.call_memo[0] * 4 < wet.call_memo[0], "{:?} kept with, {:?} without", dry.call_memo, wet.call_memo);
}

/// A run is a function of what it read, also where a value it read is only known to lie in an
/// interval: it met no choice, so what it wrote holds for each value in the interval. Such runs
/// kept nothing ("vague read"), and in a thesis whose box sizes, marks and page numbers are unknown
/// that was most repeated calls (a third of all steps). `\r` is 300 plus the unknown `\k`, replayed
/// or run. Three calls of `\upto` replay, and the loop of `\step` (defined anew, same text) in the second.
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

/// The other side of the rule above: a run that gave an unknown value a name of its own (the digits
/// `\the` prints of an interval) wrote that one value. Replayed, a later call's digits would carry
/// the same name, and `\ifx` would take two numbers drawn apart for equal. So such a run keeps nothing: `\a` and `\b` may differ.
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

/// What a run can read of where it stands is the mode, the lists, the categories and the pending
/// prefixes, not how many conditionals or `\aftergroup` tokens are open around it (`\currentiflevel`
/// is a side effect that keeps nothing). A replay asked for the same count of both, so a call kept
/// at top level ran again inside every `\if`.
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

/// A name written locally and then globally holds the global value at every level (tex.web § 283),
/// so one global assignment replays it: pgf's point macros work in a group and hand the result out
/// with `\global`, and none kept its effect ("global and local"). A local write after the global one
/// replays as both writes (next test): `\m` must be 1 after the group, not 9 or 300.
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

/// A local write after a global one in the same run leaves the global value saved under the local
/// one: replayed as both writes, in that order, the group's end brings the global value back as it
/// does after the run (tex.web § 283). Bug pinned: such runs kept nothing ("global and local": pgf's
/// path processing and xkeyval's preset keys ran in full every time). `\both` has no inner call: its
/// second run is kept (a first is only noted), and the third call, after `\global\m=9`, is the one replay.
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

/// A `\chardef` is one assignment, also when satex writes its number into the binding after
/// defining it. That second write counted as a change no assignment replays, so no call making a
/// `\chardef` kept its effect (a thesis's pgfmath calls never did). `\got` must still be 200 after
/// the replays, and a replay in a group stays local to it.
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

/// A kept effect holds only while every name its run read holds what it held: `\calc` reads
/// `\base`, so after `\def\base{2}` it runs again and leaves `2300`, not the `1300` its first runs
/// kept. `\step` is defined anew with the same text each call, so it is one definition by its code,
/// and its loop replays in the second and fourth call (three replays, one of `\calc`).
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

/// A name the run set in a group of its own and read after the group ended holds what it held
/// before the run: `\calc` reads `\x` so, and after `\def\x{2}` it runs again and leaves `2300`.
/// Its loop `\step` (defined anew, same text) replays in the second and fourth call.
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

/// pgfmath's pattern: `\outer` opens a group, `\inner` computes in it and ends it with `\endgroup`,
/// handing its result out. Such a run keeps its effect up to that `\endgroup` and the text it left:
/// a replay makes the global writes, closes the group (`\tmp` is gone again) and reads the rest
/// (`\def\res{300}`). Two calls of `\outer` replay, and the loop of `\step` (defined anew, same text) in the second.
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

/// babel's `\csname extras<lang>\endcsname\relax` around cleveref's `\cref@stack@add`: `\extras`
/// ends in a call that opens a group, loops, then `\expandafter\endgroup\ifnum…\fi`. The false
/// `\ifnum` uses up every list of the call, so the put-back `\endgroup` went into the empty frame
/// `\csname` had left below the call. The run seemed to end before its `\endgroup` with a group
/// open, so it never kept its effect.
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

/// Only a call the main loop expands keeps or replays an effect. Under `\expandafter\mark\bump`
/// TeX expands `\bump` first but runs `\mark` before `\bump`'s text, so `\mark` still sees `\done`
/// as `\relax`. A replay there would set `\done` before `\mark` runs. The third `\bump` replays,
/// and the loop `\step` inside it (defined anew, same text) in the second and last: that one only
/// assigns `\n`, in the main loop.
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

/// A replayed local assignment stays local: `\bump` sets the count register `\k` at its caller's
/// level. Replayed inside a group, the group's end must restore `\k` to 5. Registers start as
/// global bindings, so taking the binding's own `global` flag for the write's kind made it leak out.
/// The loop `\step` (defined anew, same text) replays in the second call.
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

/// A macro redefined at one place before each call (`\use:x`'s scratch macro) runs other code each
/// time. Its call site has one place but many bodies, so a summary of its first runs must not stand
/// for a run of another body: here the last call sets `\out` to 5, not the unknown number of the
/// first two. (A summary keyed by place alone lost a shipout's group level this way, and with it the page's `.aux` line.)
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

/// Joining, comparing and resuming waiting paths reads no token. On a thesis with 60 paths waiting
/// at one line, this ran minutes while the step count stood still, so `limits.line_steps` never cut
/// the line. The map entries such work walks are charged to the line too: with the line's budget at
/// what the run's steps cost, the line is cut once the walks count (`limits.walk_per_step` 1), not
/// while they are free. Here two paths stay apart in one group (one queued an `\aftergroup`) while
/// both define names, so each switch between them walks what they changed.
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
    let cut = |a: &satex::analysis::machine::Analysis| a.facts.diagnostics.iter().any(|d| d.code == "line-budget-cut");
    let free = run(u64::MAX, 0);
    assert!(!cut(&run(u64::MAX, free.steps)), "steps alone stay within the budget");
    assert!(cut(&run(1, free.steps)), "the walks of the waiting paths are charged to the line");
}

/// A `#` with no parameter after it stays a `#` character (tex.web § 479): `\def\b{#1}` in a macro
/// of no parameters holds `#` and `1`. satex stored it as a reference to parameter 1, which no call
/// fills, so the reference leaked into the input and `\meaning` printed nothing. KOMA's
/// `\scr@ifiscount` recursion (expand the first token while its meaning starts with `macro:`) took
/// the empty text for a macro and expanded the same token forever on one path: 500M steps per line
/// on a thesis whose toc entry ran into `\Ifstr{#1}`.
#[test]
fn a_hash_with_no_parameter_stays_a_character() {
    let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\def\\empty{}
\\def\\a{\\def\\b{#1}}\\a
\\def\\first#1#2\\end{\\edef\\m{\\meaning#1}}\\expandafter\\first\\b\\end
\\def\\loop#1{\\edef\\n{\\meaning#1}\\ifx\\n\\empty\\expandafter\\loop\\fi#1}\\expandafter\\loop\\b
";
    let analysis = Machine::analyze(source, None, &cfg(20_000_000));
    let cut: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code).filter(|c| c.contains("budget")).collect();
    assert!(cut.is_empty(), "{cut:?}");
    let m = satex::analysis::machine::macro_text(&analysis, "m");
    assert_eq!(m.as_deref(), Some("macro parameter character #"));
}

/// Steps one source line may take: the goal for every line of a real document, far above what the lines below need.
const LINE_GOAL: u64 = 10_000_000;

/// An expl3 preamble `body` in an article, run with packages and `limits.line_steps` at [`LINE_GOAL`], caches under `scratch`.
fn expl3_run(body: &str, scratch: &str) -> satex::analysis::machine::Analysis {
    let source = format!(
        "\\documentclass{{article}}\n\\ExplSyntaxOn\n{body}\n\\ExplSyntaxOff\n\\begin{{document}}\nText.\n\\end{{document}}"
    );
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/termination").join(scratch);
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

/// A property list that is linked on one path and flat on the other.
const JOINED_PROP: &str =
    r"\int_compare:nNnTF {\pdfuniformdeviate 2} = 0 { \prop_new_linked:N \g_x_prop } { \prop_new:N \g_x_prop }";

/// A loop over unknown text that never forks: l3prop's `\__prop_clear_loop:Nw` walks the items of a
/// property list whose paths joined a flat and a linked form, so its item names are unknown text.
/// Each round splits a fresh rest (a new serial) off that text, so no round meets the state of the
/// last one exactly: no loop head, no cycle, no call summary (the round writes nothing).
/// `\prop_gclear:N` ran 100M+ steps on its line, and lthooks did the same at `\begin{document}` after
/// beamer's templates. Rounds equal but for the rests they walk are a loop, cut after `limits.widen_after`.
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
        .filter(|d| ["budget-exhausted", "limit-reached", "analysis-ended-early"].contains(&d.code))
        .map(|d| format!("{} {}", d.code, d.message))
        .collect();
    assert!(limits.is_empty(), "{limits:?}");
}

/// A put into that list reads its form twice: `\__prop_split:NnTFn` tests flat or linked, then
/// `\__prop_put_linked:wnnN` takes the linked form apart. Each read of the joined macro was one of
/// its texts alone, so the linked arm met the flat text and raised "Paragraph ended before
/// \__prop_pop_linked_prev:w" and "Argument has an extra }", errors no TeX path raises. A path that
/// took one text keeps the macro at it.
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
            ["runaway-argument", "extra-right-brace", "missing-number", "extra-fi", "extra-else"].contains(&d.code)
        })
        .map(|d| format!("{} {}", d.code, d.message))
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}

/// Intuition: a kernel is read exactly or not at all. Where `limits.nesting` cuts an expansion of
/// `latex.ltx`, what it defined is unknown and every later kernel line meets unknown names. So the
/// format ends at the cut, as at its step budget, and the run says which limit was too low. Pins
/// reading on: no budget per line or site held while a format was read, so the kernel's error
/// messages recursed on unknown names for 13 minutes and 10 GB; then the stack's end on a 2 MiB
/// thread cut it. Here the bound is the configured one, far below what the kernel nests.
#[test]
fn a_kernel_build_that_nesting_cuts_ends_at_the_cut() {
    /// Levels no LaTeX kernel loads within: its first definitions nest deeper.
    const NESTING: u32 = 3;
    /// Steps the cut is reached long before, and a kernel read on in spends at once.
    const STEPS: u64 = 50_000_000;
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("kernel-nesting-cut"));
    let mut cfg = crate::support::config();
    cfg.cache.dir = Some(dir.join("cache"));
    (cfg.limits.nesting, cfg.limits.format_steps) = (NESTING, STEPS);
    let a = Machine::analyze("\\documentclass{article}\\begin{document}x\\end{document}\n", None, &cfg);
    let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code).collect();
    assert!(codes.contains(&"nesting-widened") && codes.contains(&"format-truncated"), "{codes:?}");
    assert!(a.exhausted, "a run without a kernel went on");
    assert!(!a.limits.iter().any(|l| l.key == "format_steps"), "the kernel was read on past the cut");
}

/// The kernel's cache files in `dir`.
fn stored_kernels(dir: &std::path::Path) -> usize {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    files
        .filter(|f| {
            f.file_name().to_string_lossy().starts_with("format-") && f.path().extension() == Some("postcard".as_ref())
        })
        .count()
}

/// Intuition: a kernel is read exactly or not at all, and a line past its own budget ends it. Every
/// kernel has lines of hundreds of thousands of steps (the Unicode data), so a budget below them is
/// met in each release. Pins a guard that slept while a kernel was read: only `limits.format_steps`,
/// a quarter of an hour of work, ended a build stuck on a line (LuaTeX with Lua off, on one constant of expl3).
#[test]
fn a_kernel_line_past_its_budget_ends_the_kernel() {
    /// Less than the longest lines of a LuaTeX kernel take (3M).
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
    let said = a.facts.diagnostics.iter().find(|d| d.code == "format-truncated").map(|d| d.message.as_str());
    assert!(a.exhausted && said.is_some_and(|said| said.contains("the document itself is not analyzed")), "{said:?}");
    let verdict = satex::cli::render::lint_end(&a, &[]);
    assert!(verdict.contains("nor the document analyzed"), "{verdict}");
    assert_eq!(stored_kernels(&dir), 0, "a kernel cut short was kept");
}

/// The categories initex lacks.
const INITEX: &str = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 ";

/// Analyzes a line on a kernel of its own, whose one tree holds `latex.ltx` alone: `kernel`.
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

/// Intuition: a TeX installation without a file the kernel reads makes no format, so the run says
/// which file and goes on with what there is, and no later run takes that kernel for a good one.
/// Pins "complete: the run reached the end" on a kernel without `load-unicode-data.tex`, which was cached.
#[test]
fn a_file_the_kernel_lacks_is_said_and_its_kernel_not_kept() {
    let (a, kept) = on_kernel("kernel-lacks", &format!("{ASK}\n\\ask{{data.tex}}\n\\def\\later{{}}"));
    let said = a.facts.diagnostics.iter().find(|d| d.code == "kernel-file-missing").expect("the file is named");
    assert!(said.message.contains("`data.tex`"), "{}", said.message);
    assert!(crate::support::defined(&a, "later") && crate::support::defined(&a, "mine"), "the run ended");
    assert_eq!(kept, 0, "a kernel without its file was kept");
    // the same kernel with the file is kept
    assert_eq!(on_kernel("kernel-whole", &format!("{ASK}\n\\def\\later{{}}")).1, 1);
}

/// Intuition: Return at the prompt reads the empty `.tex`. Without that file the prompt asks
/// forever, so the kernel ends there. Pins a loop of hundreds of millions of steps at one `\input`.
#[test]
fn a_missing_file_prompt_that_never_ends_is_left() {
    const FOREVER: &str = "\\def\\again#1{\\ask{#1}\\again{.tex}}";
    let prompts = |a: &satex::analysis::machine::Analysis| {
        a.facts.diagnostics.iter().filter(|d| d.code == "missing-file-prompt").count()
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

/// Intuition: a recursion an undecided test decides is widened after `limits.recursion_depth` levels,
/// wherever the test reads its arms. Written as expl3 writes every `TF`, the test returns first and
/// its arm is the caller's next argument: the caller's list has been read further when the arm calls
/// again, and it is still the same call. Pins the levels counting only while every list below the
/// test stood where it was: no level of such a recursion counted, each left a loop head behind, and
/// every new one was compared with them all. `limits.site_forks` hid it in a document. While a format
/// is read there is no such budget: a kernel build that a nesting cut had left with unknown names
/// recursed in `\__msg_use:nnnnnnn` to `limits.expansion_depth`, for 13 minutes and 10 GB.
#[test]
fn a_recursion_through_a_test_whose_arms_the_caller_holds_is_widened() {
    let mut cfg = crate::support::bare();
    // no budget per site, as while a format is read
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
        a.facts.diagnostics.iter().filter(|d| d.code == "recursion-widened").map(|d| d.message.as_str()).collect();
    assert!(matches!(widened[..], [m] if m.contains("decides a recursion")), "{widened:?}");
    // one head per level, and the one that met them all
    assert!(a.loop_heads <= usize::from(cfg.limits.recursion_depth) + 1, "{} loop heads", a.loop_heads);
    assert!(crate::support::definition(&a, "after").is_some(), "the run did not go on past the recursion");
}

/// Intuition: a nest of `\number` deeper than `limits.nesting` inside an `\edef` is cut at the
/// bound, and each level above the cut then scans its number from the unknown text the cut left.
/// Those scans are one nest, so `limits.scan_forks` bounds their choices together and the `\edef`
/// ends as unknown text. Pins a choice per level after the cut: 112.7k forks and 3 s for 350
/// levels, 240 s for 1500.
#[test]
fn a_number_nest_past_the_nesting_bound_forks_within_one_scan_budget() {
    let cfg = crate::support::bare();
    let levels = cfg.limits.nesting as usize + 50;
    let source = format!("{}\\edef\\x{{{}1}}\\def\\after{{1}}", crate::support::PRELUDE, "\\number".repeat(levels));
    let a = Machine::analyze(&source, None, &cfg);
    // the cut, then the scans above it charged to one budget (and their replays)
    let budget = 2 * u64::from(cfg.limits.scan_forks) + 2;
    assert!(a.forks <= budget, "{} forks", a.forks);
    assert!(crate::support::definition(&a, "after").is_some(), "the run reads on");
}

/// Intuition: every definition looks at each number's own name made so far (a name built around the
/// digits of an unknown number), since the defined name may be one of them. That list only grows, so
/// a loop defining such names and others pays more per pass, though its steps do not: about `STEPS`
/// per pass, while the looks grow to thousands. Looks are paid like a walk, so the line's budget sees
/// them and cuts the loop; the run reads on. Pins the hang of
/// `tagging::lualatex_without_unicode_math_writes_no_mathml`: tagpdf.sty's loop at :1770 made
/// thousands of numbered names and ran hours inside `limits.steps`.
#[test]
fn definitions_pay_for_the_numbered_names_they_look_at() {
    /// Passes of the loop, and a bound on the steps of one.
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
    let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code).collect();
    assert!(a.steps < cfg.limits.line_steps, "{} steps: the loop's steps alone stay under the budget", a.steps);
    assert!(codes.contains(&"line-budget-cut"), "the looks are paid: {codes:?}");
    assert!(crate::support::definition(&a, "after").is_some(), "the run reads on");
}

/// Intuition: a definition looks only at the numbered names of the families its name may share.
/// `\y` shares none with `n…`, so a loop defining it after many numbered names were made pays per
/// pass about what a pass of `\y` alone pays, far below the line's budget. Bug pinned: every
/// definition walked all numbered names the run made, so this loop cost `NAMES` looks a pass and
/// was cut once those looks were paid.
#[test]
fn other_definitions_look_at_no_numbered_name() {
    /// Numbered names made on the first line, passes of the second line's loop, and a
    /// bound on one pass' steps and looks.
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
    let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code).collect();
    assert!(codes.contains(&"unknown-name"), "numbered names were made: {codes:?}");
    assert!(!codes.contains(&"line-budget-cut"), "{codes:?}");
    assert!(crate::support::definition(&a, "after").is_some(), "the run reads on");
}

/// Intuition: `\inner` splits unknown digits at a `0` each pass of the endless `\l`, so it is
/// re-entered in the state of its last round but for fresh rests, and is cut (`limits.widen_after`).
/// Cut alone, the loop carrying it went on and was cut again on every pass, forever (millions of
/// cuts, no step budget near). The cut goes through the loop, as a cycle's does: `\l` is cut and the
/// run reads on. Pins the stall of `tagging::lualatex_without_unicode_math_writes_no_mathml`:
/// `\__ior_map_1:n` at tagpdf's namespace reader was cut 175k times in 60M steps.
#[test]
fn a_loop_whose_body_is_cut_for_its_unknown_text_is_cut_itself() {
    /// The line's budget: the loop ends far below it.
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

/// Intuition: an endless loop that opens a group each pass is in the state of the pass before, only deeper. It is
/// summarized as one that goes round, and does not run until its choice is out of `limits.site_forks`.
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

/// Intuition: an undelimited argument over text that may be empty takes the argument after it, and
/// that read may meet such text again: argument reads nest, one Rust frame each. They count with the
/// steps around them against `limits.nesting`. Past it the argument is unknown text and the run reads
/// on. Pins the crash of `tagging::lualatex_without_unicode_math_writes_no_mathml`: `read_undelimited`
/// and `next_argument` called each other until the stack overflowed, as no counter covered that
/// recursion. A chain of `\romannumeral` texts of unknown length nests the reads; the bound here is far below it.
#[test]
fn argument_reads_nest_no_deeper_than_limits_nesting() {
    /// Levels the chain below passes many times over.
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
    let codes: Vec<&str> = a.facts.diagnostics.iter().map(|d| d.code).collect();
    assert!(codes.contains(&"argument-nesting-widened"), "{codes:?}");
    assert!(crate::support::definition(&a, "after").is_some(), "the run reads on");
}

/// A recursion cut inside the shipout box leaves unknown material there, so `\@killglue`'s
/// `\@whiledim\lastskip>\z@` is undecided while a page is made. `page_arm` assumes its first arm
/// (`\unskip` adds no state), and the loop meets the state of its last round. That arm can only loop
/// forever, so the choice takes its exit (no cut). Before, the cut widened what the output routine had
/// written since an earlier cut: `\count0`, expl3's map depth and the shipped-page count became any.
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

/// Two cut recursions on one source line, a global count step between them. The second begins where
/// the first's input was read on, so its cut widens only what its own rounds wrote. Before, the site's
/// mark was still the first recursion's (an expansion of the name was open when the second began),
/// so the cut widened `\mycnt` too.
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

/// Intuition: a call site whose run read only known values opens no record again while those values
/// stand (recorded once per site and arguments, `CallRuns::precise`). Here the loop's inner call is
/// decided on a known bound, then the bound turns unknown: the loop over it still ends and the text
/// after it is read. Skipping a record only withholds runs from a summary, so this pins that a
/// decided site never stalls a later loop on unknowns.
#[test]
fn a_call_site_decided_on_known_values_still_ends_a_loop_on_unknowns() {
    let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\countdef\\n=9 \\n=3 \\def\\a{\\ifnum\\count1<\\n \\advance\\count1 1 \\expandafter\\a\\fi}\\a\n\
        \\n=\\pdfelapsedtime \\count1=0 \\a\n\\def\\after{}";
    let analysis = Machine::analyze(source, None, &cfg(200_000));
    let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code).collect();
    assert!(!codes.contains(&"analysis-ended-early"), "{codes:?}");
    assert!(analysis.facts.defs.iter().any(|d| analysis.interner.name(d.name) == "after"), "{codes:?}");
}

/// Intuition: `\Gscale@div` leaves a ratio of unknown digits (a dimension of unknown size divided in
/// a loop), and `\Gscale@box` scales a box by it: `\hbox to <ratio>\wd0` reads a number there in TeX
/// on every path. Bug (thesis titlepage, `\includegraphics[width=..]` of an image of unknown size):
/// the run reported "missing number" and "illegal unit" at graphics.sty:531, a false error.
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

/// Loop detection on demand (`limits.loop_watch_after`): a lone path on known values runs as TeX
/// does, so the call sites' loop checks change only when a loop TeX never leaves is ended. Each test
/// runs a source watched always (`0`), on demand (the default) and never (`u64::MAX`, the line budget
/// of [`satex::analysis::machine::Machine::charge`] alone).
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

    /// The default the tests below lean on: a few hundred rounds of a tight loop.
    fn default_after() -> u64 {
        Config::default().limits.loop_watch_after
    }

    /// Intuition: finite loops on known values end where TeX ends them, watched or not. `\loop…\repeat`,
    /// a tail recursion, a recursion nesting in conditionals and a mutual recursion each run far past
    /// `loop_watch_after` steps; every setting reaches the exact count with the same findings. Pins that
    /// skipping the checks never cuts (or fails to cut) a loop TeX ends.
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

    /// Intuition: a loop on known values whose counter turns unknown midway (read from `\pdfelapsedtime`)
    /// approximates, and from then the checks watch it at once: it converges and the run reads on, as when
    /// watched from the start, never left to the line budget. Pins the hand-over from unwatched to watched rounds of one site.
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

    /// Intuition: a loop TeX never leaves, in a state it was in before (`\def\a{\a}`) or stacking deeper
    /// (`\def\a{\a x}` in an `\edef`), is still ended by the checks with the report of a watched run, up
    /// to `loop_watch_after` steps later. With the checks off the line budget ends it. Pins that the
    /// checks resume on a source that stands still.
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

    /// Intuition: a loop TeX never leaves that never meets a state twice (a counter goes up) is no loop
    /// the checks see: the line budget ([`Machine::charge`]) ends it, watched or not, with the same report,
    /// and the text after it is read.
    #[test]
    fn an_endless_counting_loop_ends_at_the_line_budget() {
        let source = format!(r"{}\def\spin{{\advance\count1 by 1 \spin}}\spin\def\done{{}}", crate::support::PRELUDE);
        let (watched, lazy) = (run(&source, ALWAYS), run(&source, default_after()));
        assert!(!watched.facts.diagnostics.is_empty(), "the endless loop was not reported");
        assert_eq!(codes(&lazy), codes(&watched));
        assert!(lazy.steps <= 2_000_000 + 1, "{} steps", lazy.steps);
    }

    /// Intuition: a loop with a constant test that only counts never meets a state twice, so it ran to the
    /// line budget (500M steps, 44 s for a six-line document). Past `limits.count_rounds` its count is a
    /// range, the state repeats, and it is said to be endless. A loop that tests its count still ends.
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

    /// Intuition: the never-hang guarantee does not rest on the loop checks. Every pathological input of
    /// [`INPUTS`] (growing texts, groups, `\scantokens`, …) ends within its step budget with the checks off on known values.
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

/// TeX Live opens 15 input files at a time (`max_in_open`), the main file among them, and stops for
/// good at the next. Text read by `\scantokens` counts as a file. Bug pinned: a chain of `\input` of
/// any depth up to `limits.file_depth` gave "no findings", and `\scantokens` got one level more.
/// The borders are pdfTeX's own: 14 levels beside the main file build, 15 do not.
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
            let said = run.facts.diagnostics.iter().any(|d| d.code == "capacity-exceeded");
            assert_eq!((said, run.exhausted), (ends, false), "{levels} levels of {text}: {:?}", run.facts.diagnostics);
        }
    }
}

/// Intuition: a scan that walks unknown text delimiter by delimiter and counts in an argument
/// (`\s{#1+1}`, expl3's quote scan of every file name) has no last pass the run could find: the text
/// may hold any number of delimiters. After a few passes the count is a number of unknown size and the
/// scan is over, in few steps. A guard, green before: it holds the plain form of the walk that
/// `an_input_of_an_unknown_name_ends_in_few_steps` pins under the kernel.
#[test]
fn a_counting_scan_over_unknown_text_converges() {
    let source = r##"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6
      \count1=\pdfuniformdeviate 9 \read\count1 to\x
      \def\s#1#2"{\ifx\tail#2\e\fi #2\s{#1+1}}
      \def\e\fi#1\s#2\stop#3{\fi\ifodd\numexpr#2\relax\def\odd{}\fi}
      \expandafter\s\expandafter{\expandafter0\expandafter}\x"\tail"\stop{}\def\R{done}"##;
    let analysis = Machine::analyze(source, None, &cfg(2_000_000));
    let codes: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code).collect();
    assert!(!codes.contains(&"limit-reached"), "{codes:?}");
    assert!(crate::support::definition(&analysis, "R").is_some(), "{codes:?}");
    assert!(analysis.steps < LOOP_STEPS, "{} steps", analysis.steps);
}

/// Intuition: a file name is any text, and LaTeX's `\input` walks it for quotes with a counting loop
/// (expl3's `\__file_name_strip_quotes:nw`). Where the run takes the walk's next call alone (one of the
/// texts the loop's summary stands for), its arguments lie past that text's end: the call is dropped,
/// not run with empty arguments. Bug pinned: run so, it called itself 11000 times without a test to
/// stop at, copying its growing counter each time, and spent the whole `limits.line_steps` of the
/// `\input` line (128M steps).
#[test]
fn an_input_of_an_unknown_name_ends_in_few_steps() {
    let analysis = crate::support::analyze_kernel(
        "\\count1=\\pdfuniformdeviate 9 \\read\\count1 to\\x\n\\input{mt-\\x.cfg}\n\\def\\R{done}",
    );
    let codes: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code).collect();
    assert!(!codes.contains(&"limit-reached"), "{codes:?}");
    assert!(crate::support::definition(&analysis, "R").is_some(), "{codes:?}");
    assert!(analysis.steps < 3_000_000, "{} steps", analysis.steps);
}

/// Intuition: the escape character prints with a name or it does not, and both names printed one after the other
/// show the same. expl3's `\cs_to_str:N` prints `\ ` first to learn it, then drops the `\` of the name it is given.
/// Bug pinned: with `\escapechar` 92 on one path and -1 on another, each `\string` gave "a character or nothing" of its
/// own, so the name lost a letter or kept its `\`. `\tl_build_end:N` then never met the empty list it ends at, and
/// every `\regex_match:nn` after such a join ran to the line's budget (3 minutes).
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

/// Intuition: a walk over names it makes up (`\x`, `\x'`, `\x''`, ...) ends at the one that is empty. On a path that lost
/// that one no later name can be it, and each round costs the length of its name. Such a walk is cut like a call nested
/// too deep, and the text after it is read. Bug pinned: each round assigns, which starts the other counts of rounds
/// over, so it ran to the line's budget on every path.
#[test]
fn a_walk_over_ever_longer_names_is_cut_on_an_arm() {
    let source = r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6
      \def\e{}\def\drop#1{}\def\stop#1\endcsname{}\escapechar=92 \def\x{a}
      \def\walk#1{\ifx#1\e\expandafter\stop\fi\let#1\e
        \expandafter\walk\csname\expandafter\drop\string#1'\endcsname}
      \ifodd\pdfuniformdeviate 9 \walk\x\fi\def\R{done}";
    let analysis = Machine::analyze(source, None, &cfg(100_000_000));
    let codes: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code).collect();
    assert!(crate::support::definition(&analysis, "R").is_some(), "{codes:?}");
    assert!(analysis.steps < 2_000_000, "{} steps: {codes:?}", analysis.steps);
}
