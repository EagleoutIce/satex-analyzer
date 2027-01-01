use satex::analysis::facts::Code;
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Cache, Load};
use std::path::PathBuf;

mod documents;

const SLACK_PERCENT: u64 = 20;
const SLOT_SLACK: u64 = 10;
const MEMORY_LIMIT: u64 = 64_000_000;

fn fresh(name: &str) -> PathBuf {
    let dir = crate::support::tmp_root().join("budgets").join(name);
    crate::support::scratch_dir(dir)
}

fn within(what: &str, steps: u64, measured: u64) {
    eprintln!("budget {what}: {steps} (measured {measured})");
    assert!(
        steps * 100 <= measured * (100 + SLACK_PERCENT),
        "{what}: {steps} steps, measured {measured}, fail at +{SLACK_PERCENT}%"
    );
}

fn analysis_steps(a: &Analysis) -> u64 {
    a.steps - a.load_steps
}

fn run(name: &str, source: &str) -> Analysis {
    run_at(name, source, None)
}

fn run_at(name: &str, source: &str, path: Option<&std::path::Path>) -> Analysis {
    let cfg = satex::project::config::Config {
        cache: Cache { dir: Some(fresh(name)), document: false, ..Default::default() },
        load: Load { packages: true, classes: true, ..Default::default() },
        ..crate::support::config()
    };
    crate::support::seed_kernel(&cfg);
    Machine::analyze(source, path, &cfg)
}

fn budget(name: &str, source: &str, measured: u64) -> Option<Analysis> {
    if !crate::support::installed() {
        return None;
    }
    let analysis = run(name, source);
    eprintln!("budget {name}: {} steps, {} loading", analysis.steps, analysis.load_steps);
    without(name, &analysis, &["line-budget-cut", "budget-exhausted"]);
    within(name, analysis_steps(&analysis), measured);
    Some(analysis)
}

fn without(name: &str, analysis: &Analysis, codes: &[&str]) {
    for code in codes {
        assert!(analysis.facts.diagnostics.iter().all(|d| *code != d.code), "{name}: {code}");
    }
}

const TIKZ: &str = "\\documentclass{article}\\usepackage{tikz}";

const KERNEL: u64 = 620765941;
const ROUNDED: u64 = 1667940;
const CLOUD: u64 = 1953470;
const PARAGRAPH: u64 = 1456856;
const DATETIME: u64 = 1734775;
/// Target 5773865; measured 14815177 on 2026-11-04, see plan.
const METADATA: u64 = 14_815_177;
const METADATA_LOADING: u64 = 87_207_865;
const FLAG: u64 = 852156;
const NOTEBOOK: u64 = 3669404;
const OVERFULL: u64 = 2287795;
const PGFMATH_TYPED: u64 = 2_830_219;
const PGFMATH_LOOP: u64 = 1_104_426;
const GRAPHIC: u64 = 1181589;
const REGEX_SCAN: u64 = 10924212;

#[test]
fn kernel_build() {
    if !crate::support::installed() {
        return;
    }
    let dir = fresh("kernel");
    let cfg = satex::project::config::Config {
        cache: Cache { dir: Some(dir.clone()), rebuild: true, ..Default::default() },
        timings: true,
        ..crate::support::config()
    };
    let analysis = Machine::analyze("", Some(&dir.join("kernel.tex")), &cfg);
    let format = analysis.format.as_ref().expect("a format");
    assert!(!format.cached, "the kernel was read from a cache");
    assert!(format.complete(), "the kernel was not read to the end");
    let cut: Vec<_> = analysis.facts.diagnostics.iter().filter(|d| d.code == Code::LineBudgetCut).collect();
    assert!(cut.is_empty(), "the kernel build was cut: {cut:?}");
    within("kernel", format.steps, KERNEL);
    assert!(format.fast > format.steps / 10 * 9, "the fast tier ran {} of {} steps", format.fast, format.steps);
}

#[test]
fn recorded_lists_past_their_limit_are_reported() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\nSome words of a paragraph, enough of them to record.\n\\end{document}\n";
    let named = |cfg: &satex::project::config::Config| {
        let analysis = Machine::analyze_once(source, None, cfg);
        analysis
            .facts
            .diagnostics
            .iter()
            .any(|d| d.code == Code::LimitReached && d.message.contains("limits.list_items"))
    };
    let mut cfg = crate::support::config();
    assert!(!named(&cfg), "the default limit was reached by one paragraph");
    cfg.limits.list_items = 8;
    assert!(named(&cfg), "the reached limit was not named");
}

#[test]
fn a_kernel_build_is_bounded_by_its_steps_not_by_the_seconds_limit() {
    if !crate::support::installed() || !crate::support::kernel_has("\\ExplSyntaxOn") {
        return;
    }
    let dir = fresh("kernel-seconds");
    let mut cfg = satex::project::config::Config {
        cache: Cache { dir: Some(dir.clone()), rebuild: true, ..Default::default() },
        ..crate::support::config()
    };
    cfg.limits.seconds = 1;
    let analysis = Machine::analyze("", Some(&dir.join("kernel.tex")), &cfg);
    assert!(!analysis.stopped(), "{:?}", analysis.limits);
    assert!(analysis.format.as_ref().expect("a format").complete(), "the kernel was cut");
}

#[test]
fn tikz_rounded_node() {
    let src = format!(
        "{TIKZ}\\begin{{document}}\\begin{{tikzpicture}}\\node[text width=4cm, rounded corners, draw] {{p}};\\end{{tikzpicture}}\\end{{document}}"
    );
    budget("rounded", &src, ROUNDED);
}

#[test]
fn tikz_cloud() {
    let src = format!(
        "{TIKZ}\\usetikzlibrary{{shapes.symbols}}\\begin{{document}}\\begin{{tikzpicture}}\\node[draw,align=center,shape=cloud] {{Feat.\\\\Identif.}};\\end{{tikzpicture}}\\end{{document}}"
    );
    budget("cloud", &src, CLOUD);
}

#[test]
fn a_kept_effect_holds_when_a_skipped_or_redefined_name_changed() {
    if !crate::support::installed() {
        return;
    }
    const MORE: usize = 4;
    let call = |i: usize| format!("\\def\\skipped{{s{i}}}\\def\\scratch{{t{i}}}\\work ");
    let steps = |calls: usize| {
        let src = format!(
            "\\documentclass{{article}}\\newcount\\k\\begin{{document}}\
             \\def\\work{{\\k=0 \\loop\\ifnum\\k<200 \\advance\\k1 \\ifnum\\k<0 \\skipped\\fi\\def\\scratch{{x}}\\repeat}}\
             {}\\end{{document}}",
            (0..calls).map(call).collect::<String>()
        );
        let analysis = run(&format!("kept-kind-{calls}"), &src);
        without("kept-kind", &analysis, &["line-budget-cut", "budget-exhausted"]);
        analysis_steps(&analysis)
    };
    let [none, one, two, all] = [0, 1, 2, 2 + MORE].map(steps);
    let (run, more) = (one - none, all - two);
    eprintln!("budget kept kind: one run {run}, {MORE} more calls {more}");
    assert!(more < 2 * run, "{MORE} more calls cost {more} steps, one run {run}");
}

#[test]
fn a_resized_picture_set_again_replays_its_calls() {
    if !crate::support::installed() {
        return;
    }
    let picture = "\\noindent\\resizebox{\\linewidth}{!}{\\begin{tikzpicture}[node distance=5mm]\
        \\node[draw, fill=white] (a) {Read};\\node[draw, right=of a] (b) {Build};\
        \\foreach \\i in {1,2,3} \\node[draw, above=of b, xshift={(\\i-2)*2.2cm}, minimum width={8mm+\\i*2mm}] (n\\i) {item \\i};\
        \\draw[->] (a) -- (b);\\draw (a) -- ($(n1.south)!0.5!(n2.south)$);\\end{tikzpicture}}\\par";
    let doc = |n: usize| {
        format!("{TIKZ}\\usetikzlibrary{{positioning,calc}}\\begin{{document}}{}\\end{{document}}", picture.repeat(n))
    };
    let steps = |n: usize| {
        let analysis = run(&format!("resized-{n}"), &doc(n));
        without("resized", &analysis, &["line-budget-cut", "budget-exhausted"]);
        assert_eq!(analysis.forks, 0, "{n} pictures fork");
        analysis_steps(&analysis)
    };
    let [none, once, twice] = [0, 1, 2].map(steps);
    let (first, second) = (once - none, twice - once);
    eprintln!("budget resized picture: first {first}, second {second}");
    assert!(second < first, "the second picture costs {second} steps, the first {first}");
}

#[test]
fn tikz_paragraph_node() {
    let src = format!(
        "{TIKZ}\\begin{{document}}\\begin{{tikzpicture}}\\node[draw,text width=9mm] (b) {{x}};\\end{{tikzpicture}}\\end{{document}}"
    );
    budget("paragraph", &src, PARAGRAPH);
}

#[test]
fn tikz_overfull_signal_bend() {
    let src = format!(
        "{TIKZ}\\usetikzlibrary{{shapes.symbols}}\\begin{{document}}\\begin{{tikzpicture}}\\node[signal,text width=5mm,gray] (b) at (0,1) {{~~}};\\node (a) at (0,0) {{}};\\draw (a) to[bend right] (b);\\end{{tikzpicture}}\\end{{document}}"
    );
    budget("overfull", &src, OVERFULL);
}

#[test]
fn overfull_paragraph_height_is_exact() {
    if !crate::support::installed() {
        return;
    }
    let src = "\\documentclass{article}\\begin{document}\\setbox0\\vbox{\\hsize14.2pt ~~\\par}\\ifdim\\ht0=12345pt \\UNDEF\\fi\\end{document}";
    let analysis = run("overfull-height", src);
    assert!(analysis.facts.diagnostics.iter().all(|d| d.code != Code::AssumedCompiles));
}

#[test]
fn unbroken_paragraph_with_math_is_never_flat() {
    if !crate::support::installed() {
        return;
    }
    let text = "By comparing the number of mutants being killed in covered code to the number of mutants being killed in the slice, we find that the latter are killed less often";
    let src = format!(
        "\\documentclass{{article}}\\begin{{document}}\\setbox0\\vbox{{\\hsize5cm {text} $p=q$ This.}}\\ifdim\\ht0>0pt \\else\\UNDEF\\fi\\end{{document}}"
    );
    let analysis = run("flat-paragraph", &src);
    assert!(analysis.facts.diagnostics.iter().all(|d| d.code != Code::UndefinedControlSequence));
}

#[test]
fn datetime2_hyperref_title() {
    budget(
        "datetime2",
        "\\documentclass{article}\\usepackage[en-US]{datetime2}\\usepackage{hyperref}\\date{\\today}\\begin{document}\\maketitle\\end{document}",
        DATETIME,
    );
}

#[test]
fn pgfmath_parse_of_typed_numbers() {
    let analysis = budget(
        "pgfmath-typed",
        "\\documentclass{article}\\usepackage{pgfmath}\\newcount\\k\\loop\\pgfmathparse{rand}\\pgfmathparse{\\pdfuniformdeviate 1000 + 1}\\advance\\k1 \\ifnum\\k<20 \\repeat\\begin{document}x\\end{document}",
        PGFMATH_TYPED,
    );
    if let Some(analysis) = analysis {
        without("pgfmath-typed", &analysis, &["limit-reached", "repeated-failure"]);
    }
}

#[test]
fn a_parse_in_a_loop_learns_its_effect() {
    let analysis = budget(
        "pgfmath-loop",
        "\\documentclass{article}\\usepackage{pgfmath}\\newcount\\k\\loop\\pgfmathparse{rand}\\pgfmathparse{\\pdfuniformdeviate 1000 + 1}\\advance\\k1 \\ifnum\\k<2 \\repeat\\begin{document}x\\end{document}",
        PGFMATH_LOOP,
    );
    if let Some(analysis) = analysis {
        without("pgfmath-loop", &analysis, &["limit-reached", "repeated-failure"]);
    }
}

fn warm_steps(name: &str, source: &str) -> Option<u64> {
    if !crate::support::installed() {
        return None;
    }
    let cfg = crate::support::warm_config(name);
    let cold = Machine::analyze(source, None, &cfg);
    let warm = Machine::analyze(source, None, &cfg);
    eprintln!("budget {name}: {} steps, {} served, cold {}", warm.steps, warm.served_steps, cold.steps);
    without(name, &warm, &["line-budget-cut", "budget-exhausted"]);
    let bound = cfg.limits.repeat_failures;
    let over: Vec<_> =
        warm.facts.diagnostics.iter().filter(|d| d.count > bound).map(|d| (d.code.as_str(), d.count)).collect();
    assert_eq!(over, Vec::new(), "{name}: gaps past the bound of {bound}");
    Some(warm.steps - warm.served_steps)
}

const WARM_TAGPDF: u64 = 19_400_000;
const WARM_METADATA: u64 = 19_340_000;

#[test]
fn document_metadata_warm() {
    let source = "\\DocumentMetadata{lang=en}\n\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
    if let Some(steps) = warm_steps("metadata-warm", source) {
        within("metadata warm", steps, WARM_METADATA);
    }
}

#[test]
fn tagpdf_warm() {
    let source =
        "\\DocumentMetadata{}\n\\documentclass{article}\n\\usepackage{tagpdf}\n\\begin{document}\nx\n\\end{document}\n";
    if let Some(steps) = warm_steps("tagpdf-warm", source) {
        within("tagpdf warm", steps, WARM_TAGPDF);
    }
}

const WARM_TESTPHASE_LOADING: u64 = 4_620_000;

#[test]
fn testphase_latest_loads_from_cache_warm() {
    if !crate::support::installed_file_has("latex-lab-testphase-latest.sty", "") {
        return;
    }
    let source = "\\DocumentMetadata{testphase=latest,lang=en}\n\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
    let cfg = crate::support::warm_config("testphase-warm");
    let cold = Machine::analyze(source, None, &cfg);
    let warm = Machine::analyze(source, None, &cfg);
    let codes = |a: &Analysis| a.facts.diagnostics.iter().map(|d| (d.code.as_str(), d.count)).collect::<Vec<_>>();
    assert_eq!(codes(&cold), codes(&warm), "cold and warm differ");
    assert_eq!(cold.facts.occurrences.len(), warm.facts.occurrences.len(), "cold and warm differ");
    assert_eq!(cold.served_steps, 0, "the cold run has no cache to replay");
    assert!(warm.served_steps * 10 >= warm.load_steps * 9, "warm loads not replayed: {}", warm.served_steps);
    within("testphase warm loading", warm.load_steps - warm.served_steps, WARM_TESTPHASE_LOADING);
}

#[test]
fn document_metadata() {
    let source = "\\DocumentMetadata{}\\documentclass{article}\\begin{document}x\\end{document}";
    if let Some(analysis) = budget("metadata", source, METADATA) {
        within("metadata loading", analysis.load_steps, METADATA_LOADING);
    }
}

#[test]
fn expl3_flag_unknown_times() {
    let analysis = budget(
        "flag",
        "\\documentclass{article}\n\\ExplSyntaxOn\n\\flag_new:n{test}\n\\int_step_inline:nn{\\pdfuniformdeviate 9}{\\flag_raise:n{test}}\n\\flag_clear:n{test}\n\\ExplSyntaxOff\n\\begin{document}x\\end{document}",
        FLAG,
    );
    if let Some(analysis) = analysis {
        without("flag", &analysis, &["limit-reached", "repeated-failure"]);
    }
}

#[test]
fn an_unknown_font_size_does_not_multiply_paths() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\(\\textrm{x}^{\\color{gray}y}\\)".repeat(20);
    let doc = |size: &str| {
        format!(
            "\\documentclass{{article}}\\usepackage{{xcolor}}\\begin{{document}}\\count255={size}\\fontsize{{\\the\\count255}}{{12}}\\selectfont {body}\\end{{document}}"
        )
    };
    let known = run("font-known", &doc("11 "));
    let unknown = run("font-unknown", &doc("\\pdfuniformdeviate 20 "));
    let (known, unknown_steps) = (analysis_steps(&known), analysis_steps(&unknown));
    eprintln!("analysis steps: known {known} unknown {unknown_steps}");
    assert!(unknown_steps < known * 2, "{unknown_steps} vs {known}");
    assert!(!unknown.facts.diagnostics.iter().any(|d| d.code == Code::BudgetExhausted));
}

#[test]
fn a_growing_document_stays_under_its_memory_limit() {
    let dir = fresh("memory");
    let seed = "0123456789".repeat(1000);
    let source = format!(
        "\\catcode`\\{{=1 \\catcode`\\}}=2 \\catcode`\\#=6\n\\def\\b{{{seed}}}\n\\def\\l{{\\advance\\count1 1 \\expandafter\\edef\\csname m\\the\\count1\\endcsname{{\\b}}\\l}}\\l\n"
    );
    std::fs::write(dir.join("grow.tex"), source).expect("write document");
    let output = crate::support::satex()
        .args(["lint", "--no-config", "--stats", "-f", "grow.tex", "--max-memory", &MEMORY_LIMIT.to_string()])
        .args(["--set", "load.format=false", "--set", "limits.seconds=0"])
        .current_dir(&dir)
        .output()
        .expect("satex runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.code().is_some(), "killed: {stderr}");
    assert!(stderr.contains("limits.memory"), "the memory limit did not stop the run: {stderr}");
    let peak: u64 = stderr
        .split_whitespace()
        .zip(stderr.split_whitespace().skip(1))
        .find_map(|(n, unit)| (unit == "MiB").then(|| n.parse().ok()).flatten())
        .expect("a peak in --stats");
    assert!(peak << 20 <= MEMORY_LIMIT * 3 / 2 + (48 << 20), "peak {peak} MiB past a {MEMORY_LIMIT}-byte limit");
}

#[test]
fn a_build_run_holds_no_earlier_run() {
    let dir = fresh("memory-build");
    let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6\n\
        \\openin1=\\jobname.aux \\ifeof1 \\else\\closein1 \\input \\jobname.aux \\fi\n\
        \\def\\l{\\advance\\count1 1 \\expandafter\\def\\csname m\\the\\count1\\endcsname{x}\\ifnum\\count1<300000 \\expandafter\\l\\fi}\\l\n\
        \\immediate\\openout2=\\jobname.aux \\immediate\\write2{\\relax}\\immediate\\closeout2\n";
    std::fs::write(dir.join("doc.tex"), source).expect("write document");
    let peak = |runs: &str| {
        let output = crate::support::satex()
            .args(["lint", "--no-config", "--stats", "-v", "-f", "doc.tex"])
            .args(["--set", "load.format=false", "--set", "limits.seconds=0", "--set", "cache.document=false"])
            .args(["--set", &format!("limits.build_runs={runs}")])
            .current_dir(&dir)
            .output()
            .expect("satex runs");
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        let peak: u64 = stderr
            .split_whitespace()
            .zip(stderr.split_whitespace().skip(1))
            .find_map(|(n, unit)| (unit == "MiB").then(|| n.parse().ok()).flatten())
            .expect("a peak in --stats");
        (peak, stderr)
    };
    let (one, _) = peak("1");
    let (two, stderr) = peak("2");
    assert!(stderr.contains("build run 2 took"), "no second run: {stderr}");
    // One run and the allocator's slack is 1.25 times, both runs held 2.3 times.
    assert!(two * 5 <= one * 7, "two runs peak at {two} MiB, one at {one} MiB");
}

#[test]
fn a_row_of_a_display_costs_no_more_on_a_longer_page() {
    const ROWS: usize = 6;
    const LONGER: usize = 8;
    if !crate::support::installed() {
        return;
    }
    let choices = |body: &str| {
        let source = format!(
            "\\documentclass{{article}}\n\\usepackage{{amsmath}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
        );
        let analysis = run("display-rows", &source);
        without("display-rows", &analysis, &["site-forks-widened", "undecided-condition"]);
        analysis.forks
    };
    let dropped = "\\ifnum\\pdfuniformdeviate2=0 \\undefined\\fi\n\n";
    let displays = [
        ("", "align*", "", r"\frac{a}{b} & \begin{matrix} 1 & 2 \end{matrix}"),
        ("", "align", "", r"\frac{a}{b} & \frac{a}{b}"),
        ("", "alignat*", "{2}", r"\frac{a}{b} & \frac{a}{b} & \frac{a}{b} & \frac{a}{b}"),
        ("", "gather", "", r"\frac{a}{b}"),
        ("", "align*", "", r"x & \frac{\begin{matrix} 1 & 2 \end{matrix}}{\begin{matrix} 1 & 2 \end{matrix}}"),
        ("", "align*", "", r"x & \frac{\frac{\frac{a}{b}}{\text{c}}}{\binom{a}{\sqrt{b}}}"),
        (dropped, "align*", "", r"\frac{a}{b} & \begin{matrix} 1 & 2 \end{matrix}"),
    ];
    for (before, name, argument, row) in displays {
        let page = choices(&format!("{before}x"));
        let of = |rows: usize| {
            let rows = vec![row; rows].join("\\\\\n");
            choices(&format!("{before}\\begin{{{name}}}{argument}\n{rows}\n\\end{{{name}}}")) - page
        };
        let (short, long) = (of(ROWS), of(LONGER * ROWS));
        assert!(long <= short * LONGER as u64, "{name} of {row}: {short} choices, {LONGER} times as long {long}");
    }
}

#[test]
fn a_build_stopped_in_its_second_run_reports_its_first() {
    let dir = fresh("build-fallback");
    let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6\n\
        \\openin1=\\jobname.aux \\ifeof1 \\def\\First{}\\else\\closein1 \\input \\jobname.aux \\fi\n\
        \\ifx\\again\\undefined\\else\\def\\l{\\advance\\count1 1 \\ifnum\\count1<100000000 \\expandafter\\l\\fi}\\l\\fi\n\
        \\immediate\\openout2=\\jobname.aux \\immediate\\write2{\\def\\noexpand\\again{}}\\immediate\\closeout2\n";
    let main = dir.join("doc.tex");
    std::fs::write(&main, source).expect("write document");
    let mut cfg = satex::project::config::Config {
        cache: Cache { dir: Some(dir.clone()), document: false, ..Default::default() },
        load: Load { format: false, ..Default::default() },
        ..crate::support::config()
    };
    (cfg.limits.steps, cfg.limits.seconds) = (1_000_000, 0);
    let analysis = Machine::analyze_build(source, Some(&main), &cfg);
    assert!(crate::support::defined(&analysis, "First"), "the report is not run 1's");
    let said = |d: &satex::analysis::facts::Diagnostic| d.code == Code::BudgetExhausted && d.message.contains("run 2");
    assert!(analysis.facts.diagnostics.iter().any(said), "run 2 was not stopped: {:?}", analysis.limits);
}

#[test]
fn a_build_stopped_in_its_third_run_reports_its_second() {
    let dir = fresh("build-fallback-third");
    let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6\n\
        \\def\\stage{0}\\openin1=\\jobname.aux \\ifeof1 \\else\\closein1 \\input \\jobname.aux \\fi\n\
        \\ifnum\\stage=1 \\def\\Second{}\\fi\n\
        \\ifnum\\stage=2 \\def\\l{\\advance\\count1 1 \\ifnum\\count1<100000000 \\expandafter\\l\\fi}\\l\\fi\n\
        \\count2=\\stage \\advance\\count2 1\n\
        \\immediate\\openout2=\\jobname.aux \\immediate\\write2{\\def\\noexpand\\stage{\\the\\count2}}\\immediate\\closeout2\n";
    let main = dir.join("doc.tex");
    std::fs::write(&main, source).expect("write document");
    let mut cfg = satex::project::config::Config {
        cache: Cache { dir: Some(dir.clone()), document: false, ..Default::default() },
        load: Load { format: false, ..Default::default() },
        ..crate::support::config()
    };
    (cfg.limits.steps, cfg.limits.seconds, cfg.limits.build_runs) = (1_000_000, 0, 4);
    let analysis = Machine::analyze_build(source, Some(&main), &cfg);
    assert!(crate::support::defined(&analysis, "Second"), "the report is not run 2's: {:?}", analysis.limits);
    assert_eq!(analysis.build_runs, 2);
    let said = |d: &satex::analysis::facts::Diagnostic| d.code == Code::BudgetExhausted && d.message.contains("run 3");
    assert!(analysis.facts.diagnostics.iter().any(said), "run 3 was not stopped: {:?}", analysis.limits);
}

fn counting_build(name: &str, runs: Option<u16>) -> Analysis {
    let dir = fresh(name);
    let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6\n\
        \\def\\k{0}\\openin1=\\jobname.aux \\ifeof1 \\else\\closein1 \\input \\jobname.aux \\fi\n\
        \\ifnum\\k>7 \\def\\Big{}\\else\\def\\Small{}\\fi\n\
        \\count2=\\k \\advance\\count2 1\n\
        \\immediate\\openout2=\\jobname.aux \\immediate\\write2{\\def\\noexpand\\k{\\the\\count2}}\\immediate\\closeout2\n";
    let main = dir.join("doc.tex");
    std::fs::write(&main, source).expect("write document");
    let mut cfg = satex::project::config::Config {
        cache: Cache { dir: Some(dir.clone()), document: false, ..Default::default() },
        load: Load { format: false, ..Default::default() },
        ..crate::support::config()
    };
    cfg.limits.build_runs = runs.unwrap_or(cfg.limits.build_runs);
    let analysis = Machine::analyze_build(source, Some(&main), &cfg);
    let _ = std::fs::remove_dir_all(&dir);
    analysis
}

#[test]
fn a_build_that_never_settles_ends_at_its_bound_widened_and_sound() {
    let build = counting_build("build-bound-counter", None);
    assert_eq!(satex::project::config::Config::default().limits.build_runs, 4, "the default bound");
    assert_eq!(build.build_runs, 4);
    let widened =
        |d: &satex::analysis::facts::Diagnostic| d.code == Code::BuildWidened && d.message.contains("doc.aux");
    assert!(build.facts.diagnostics.iter().any(widened), "the report does not say that it widened");
    assert!(!build.stopped() && build.limits.iter().all(|l| l.key == "build_runs"), "{:?}", build.limits);
    let aux = build.build_files.iter().find(|(at, _)| at.extension().is_some_and(|e| e == "aux"));
    let joined = |t: &str| t.chars().any(satex::engine::tex::written_join);
    assert!(aux.is_some_and(|(_, text)| joined(text)), "the counter is no typed value: {aux:?}");
    let arms = ["Big", "Small"].map(|name| crate::support::presence(&build, name));
    assert_eq!(arms, ["?", "?"], "the test on the counter was decided");
}

#[test]
fn the_bound_on_build_runs_is_configurable() {
    let one = counting_build("build-bound-one", Some(1));
    assert_eq!((one.build_runs, crate::support::presence(&one, "Small")), (1, "1"));
    let two = counting_build("build-bound-two", Some(2));
    assert_eq!(two.build_runs, 2);
    assert!(two.limits.iter().any(|l| l.key == "build_runs" && l.value == 2), "the cut is not said: {:?}", two.limits);
    let many = counting_build("build-bound-many", Some(9));
    assert!((4..9).contains(&many.build_runs), "{} runs", many.build_runs);
    assert!(many.limits.is_empty(), "{:?}", many.limits);
    assert_eq!(["Big", "Small"].map(|name| crate::support::presence(&many, name)), ["?", "?"]);
}

#[test]
fn many_small_allocations_stop_at_the_memory_limit() {
    let dir = fresh("memory-small");
    let preamble = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6\n";
    let grow = "\\def\\l{\\advance\\count1 1 \\expandafter\\def\\csname m\\the\\count1\\endcsname{x}\\l}\\l\n";
    std::fs::write(dir.join("empty.tex"), preamble).expect("write document");
    std::fs::write(dir.join("small.tex"), format!("{preamble}{grow}")).expect("write document");
    let run = |file: &str| {
        let output = crate::support::satex()
            .args(["lint", "--no-config", "--stats", "-f", file, "--max-memory", &MEMORY_LIMIT.to_string()])
            .args(["--set", "load.format=false", "--set", "limits.seconds=0"])
            .current_dir(&dir)
            .output()
            .expect("satex runs");
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(output.status.code().is_some(), "killed: {stderr}");
        let peak: u64 = stderr
            .split_whitespace()
            .zip(stderr.split_whitespace().skip(1))
            .find_map(|(n, unit)| (unit == "MiB").then(|| n.parse().ok()).flatten())
            .expect("a peak in --stats");
        (peak << 20, stderr)
    };
    let (empty, _) = run("empty.tex");
    let (peak, stderr) = run("small.tex");
    assert!(stderr.contains("limits.memory"), "the memory limit did not stop the run: {stderr}");
    assert!(
        peak <= empty + MEMORY_LIMIT * 5 / 4,
        "peak {} MiB past a {MEMORY_LIMIT}-byte limit over {} MiB",
        peak >> 20,
        empty >> 20
    );
}

#[test]
fn a_dropped_error_path_does_not_weigh_on_later_joins() {
    if !crate::support::installed() {
        return;
    }
    let doc = |before: &str| {
        format!(
            "{TIKZ}\\usetikzlibrary{{positioning}}{before}\\begin{{document}}\\begin{{tikzpicture}}\\node (a) {{N}};\\node[below=1mm of a, text width=4cm, rounded corners, draw] {{\\begin{{obeylines}}p(x)\\\\r(x)\\end{{obeylines}}}};\\end{{tikzpicture}}\\end{{document}}"
        )
    };
    let logo = concat!(env!("CARGO_MANIFEST_DIR"), "/doc/logo/logo.pdf");
    // A random number is no unknown width here: one drawn by a package is assumed (`analysis.assume_package_random`).
    let error = format!(
        "\\pdfximage width \\pdfelapsedtime sp {{{logo}}}\\setbox0\\hbox{{\\pdfrefximage\\pdflastximage}}\\ifdim\\wd0=0pt \\errmessage{{zero}}\\fi"
    );
    let sty = fresh("dropped-package").join("zerocheck");
    std::fs::write(sty.with_extension("sty"), error).expect("write package");
    let main = fresh("dropped-document").join("main.tex");
    let plain = run_at("dropped-plain", &doc(""), Some(&main));
    let dropped =
        run_at("dropped-error", &doc(&format!("\\usepackage{{{}}}", crate::support::tex_path(&sty))), Some(&main));
    let codes = |a: &Analysis| {
        use satex::analysis::facts::Severity::{Unsupported, Warning};
        let faults = a.facts.diagnostics.iter().filter(|d| matches!(d.severity, Unsupported | Warning));
        let mut codes: Vec<&str> = faults.map(|d| d.code.as_str()).collect();
        codes.sort_unstable();
        codes
    };
    assert!(dropped.facts.diagnostics.iter().any(|d| d.code == Code::AssumedCompiles), "the error path is dropped");
    assert_eq!(codes(&plain), codes(&dropped));
    eprintln!("joined slots: plain {} dropped {}", plain.joined_slots, dropped.joined_slots);
    assert!(
        dropped.joined_slots * 100 <= plain.joined_slots * (100 + SLACK_PERCENT) + SLOT_SLACK * 100,
        "{} vs {}",
        dropped.joined_slots,
        plain.joined_slots
    );
}

#[test]
fn stats_hotspots_show_the_loop_line() {
    let dir = fresh("hotspots");
    let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6\n\\count1=0\n\\def\\l{\\advance\\count1 1 \\ifnum\\count1<500 \\expandafter\\l\\fi}\\l\n";
    std::fs::write(dir.join("loop.tex"), source).expect("write document");
    let output = crate::support::satex()
        .args(["lint", "--no-config", "--stats", "-f", "loop.tex", "--set", "load.format=false"])
        .current_dir(&dir)
        .output()
        .expect("satex runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let steps = stderr.lines().find(|l| l.contains("hot steps")).unwrap_or_else(|| panic!("no hot steps: {stderr}"));
    assert!(steps.contains("loop.tex:3"), "the loop's line is not a hotspot: {steps}");
}

#[test]
fn stats_json_names_what_a_benchmark_compares() {
    let dir = fresh("stats-json");
    let pages = ["a", "b"];
    let source: String = pages.iter().map(|p| format!("\\shipout\\hbox{{{p}}}\n")).collect();
    std::fs::write(dir.join("pages.tex"), format!("\\catcode`\\{{=1 \\catcode`\\}}=2\n{source}\\end\n"))
        .expect("write document");
    let output = crate::support::satex()
        .args(["lint", "--no-config", "--stats-json", "-f", "pages.tex", "--set", "load.format=false"])
        .current_dir(&dir)
        .output()
        .expect("satex runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stats = stderr.lines().rev().find_map(|l| serde_json::from_str::<serde_json::Value>(l).ok());
    let stats = stats.unwrap_or_else(|| panic!("no statistics: {stderr}"));
    assert_eq!(stats["pages"], pages.len(), "{stats}");
    assert_eq!(stats["runs"], 1, "nothing is read back, so one run: {stats}");
}

#[test]
fn includegraphics_with_a_width_is_cheap() {
    let analysis = budget(
        "graphic",
        "\\documentclass{article}\\usepackage{graphicx}\\begin{document}\\includegraphics[width=3cm]{example-image}\\end{document}",
        GRAPHIC,
    );
    if let Some(analysis) = analysis {
        without(
            "graphic",
            &analysis,
            &["limit-reached", "repeated-failure", "runaway-argument", "extra-right-brace", "recursion-widened"],
        );
    }
}

#[test]
fn notebook_cell_with_an_inline_listing() {
    let cell = |n: u32, prev: u32, code: &str| {
        format!(
            "\\node[below=1mm of {prev}, inner sep=2mm, text width=4cm, rounded corners, draw] ({n}) {{\\small\\begin{{obeylines}}\\lstinline{{{code}}}\\end{{obeylines}}}};\\node[below left=0.5mm and 0mm of {n}.north east] {{\\footnotesize $A_{n}$}};"
        )
    };
    let src = format!(
        "{TIKZ}\\usetikzlibrary{{positioning}}\\usepackage{{listings}}\\begin{{document}}\\begin{{figure}}\\begin{{tikzpicture}}\\node (0) {{N}};{}{}{}\\end{{tikzpicture}}\\caption{{Simple}}\\end{{figure}}After.\\end{{document}}",
        cell(1, 0, "print(x)"),
        cell(2, 1, "x <- x + 1"),
        cell(3, 2, "x <- 2"),
    );
    budget("notebook_cell", &src, NOTEBOOK);
}

#[test]
fn a_seconds_limit_stops_the_run() {
    use satex::{
        plugins::Kernel,
        project::config::{Config, Engine},
    };
    let mut cfg = Config { engine: Some(Engine::PdfTeX), kernel: Some(Kernel::None), ..crate::support::config() };
    (cfg.limits.steps, cfg.limits.line_steps, cfg.limits.site_expansions) = (u64::MAX, 0, u32::MAX);
    (cfg.limits.facts, cfg.limits.vertices, cfg.limits.seconds) = (usize::MAX, usize::MAX, 1);
    let started = crate::support::worked();
    let source = "\\relax\n".repeat(8_000_000);
    let analysis = Machine::analyze(&source, None, &cfg);
    let took = crate::support::worked() - started;
    assert!(took.as_secs() < 20, "ran {took:?}");
    assert!(
        analysis
            .facts
            .diagnostics
            .iter()
            .any(|d| d.code == Code::BudgetExhausted && d.message.contains("limits.seconds")),
        "{} steps in {took:?}: {:?}",
        analysis.steps,
        analysis.facts.diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

#[test]
fn expl3_regex_scan_of_lines() {
    let source = "\\documentclass{article}\n\\ExplSyntaxOn\n\\seq_new:N \\l_m_seq \\prop_new:N \\g_d_prop\n\\cs_new_protected:Npn \\scan:n #1 { \\regex_extract_once:nnNT { \\A \\s* ([^=]+?) \\s* / \\. default \\s* = \\s* (.*?) \\s* \\Z } {#1} \\l_m_seq { \\prop_gput:Nxx \\g_d_prop { \\seq_item:Nn \\l_m_seq { 2 } } { \\seq_item:Nn \\l_m_seq { 3 } } } }\n\\int_step_inline:nn { 40 } { \\scan:n { key ##1 /.default = value~##1 } }\n\\ExplSyntaxOff\n\\begin{document}x\\end{document}";
    if let Some(analysis) = budget("regex-scan", source, REGEX_SCAN) {
        without("regex-scan", &analysis, &["limit-reached", "endless-loop"]);
    }
}

#[test]
fn timings_name_the_costly_line_and_macro() {
    let cfg = satex::project::config::Config { timings: true, ..crate::support::bare() };
    let source = format!("{}\\def\\x#1{{#1#1#1#1}}\n\\x{{\\x{{\\x{{\\relax}}}}}}\n\\relax\n", crate::support::PRELUDE);
    let analysis = satex::analysis::machine::Machine::analyze(&source, None, &cfg);
    let sites = analysis.timings.top_sites(1);
    assert_eq!(sites.first().map(|((_, line), _)| *line), Some(2), "{sites:?}");
    let calls = analysis.timings.top_calls(1);
    // `\x` runs once at the top, then four times per level for two levels.
    let runs = 1 + 4 + 4 * 4;
    assert_eq!(calls.first().map(|(sym, count)| (analysis.interner.name(*sym), *count)), Some(("x", runs)));
}

#[test]
fn a_run_stopped_before_the_body_reports_only_the_stop() {
    let mut cfg = crate::support::config();
    cfg.limits.steps = 20_000;
    let analysis = Machine::analyze(
        "\\documentclass{article}\n\\newcommand\\x{y}\n\\begin{document}\n\\x\n\\end{document}\n",
        None,
        &cfg,
    );
    assert!(analysis.exhausted, "the budget stops it");
    let codes: Vec<String> =
        satex::linter::lint(&analysis).iter().filter_map(|r| r["code"].as_str().map(str::to_string)).collect();
    assert_eq!(codes, ["unread-document"], "only the stop, where it stopped");
}

#[test]
fn main_heat_counts_tokens_per_line_read_last() {
    let mut t = satex::util::timing::Timings::new(false);
    t.count_main_token();
    t.at_main_line(3);
    (0..2).for_each(|_| t.count_main_token());
    t.at_main_line(5);
    t.count_main_token();
    t.at_main_line(3);
    t.count_main_token();
    assert_eq!(t.main_heat().collect::<Vec<_>>(), [(3, 3), (5, 1)]);
}

/// A conversion collects what each pass of a loop leaves, so no pass joins the one before. The choices of such a loop
/// must stay bounded by `limits.site_forks`.
#[test]
fn a_loop_that_collects_in_an_open_scan_is_bounded() {
    let source = "\\documentclass{article}\n\\ExplSyntaxOn\n\
        \\str_const:Ne \\c_x_str { \\int_to_Roman:n { \\int_rand:n {3000} } }\n\
        \\exp_args:NNe \\str_set_convert:Nnnn \\l_tmpa_str {\\c_x_str}{default}{utf8/string}\n\
        \\ExplSyntaxOff\n\\begin{document}x\\end{document}\n";
    let analysis = Machine::analyze(source, None, &crate::support::config());
    let steps = analysis_steps(&analysis);
    assert!(steps < 2_000_000, "one conversion takes {steps} steps");
}

/// Paths meet at pgf's angle of two unknown lengths and each brings values of its own. Their choices must stay bounded by
/// `limits.site_forks`, or the line runs into `limits.line_steps`.
#[test]
fn a_rounded_node_of_unknown_width_is_bounded() {
    if !crate::support::installed_file_has("tikz.sty", "pgf") {
        return;
    }
    const MOST: u64 = 30_000_000;
    let mut cfg = crate::support::config();
    cfg.limits.line_steps = MOST;
    let node = "\\tikz{\\node[rounded corners=3pt,draw] {\\number\\pdfuniformdeviate 1000};}";
    let source = format!(
        "\\documentclass{{article}}\n\\usepackage{{tikz}}\n\\setbox0=\\hbox{{{node}}}\n\\begin{{document}}x\\end{{document}}\n"
    );
    let steps = analysis_steps(&Machine::analyze(&source, None, &cfg));
    assert!(steps < MOST, "one rounded node takes {steps} steps");
}
