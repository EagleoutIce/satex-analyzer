//! What a run repeats although nothing it read changed. Each test pins the answer (the same with and without the
//! shortcut) and a count (rules run, probes made, bytes held), never a time.

use satex::analysis::machine::{Analysis, Machine};
use satex::linter::lint_products;
use satex::queries::query::{Filter, Record};

/// Intuition: `--filter code=unused-label` can only show findings of that rule, so another rule runs only where it
/// decides on them (a display's finding covers its label's, any rule may explain a raised error). Bug pinned: every
/// rule ran, and the trial documents of an undefined command took most of a lint that asked for something else.
#[test]
fn a_filtered_lint_runs_the_rules_that_matter_and_finds_the_same() {
    const DOCUMENTS: [&str; 3] = [
        "\\section{A}\\label{a}\n\\begin{equation}\\label{b}x\\end{equation}\n\\toprule\n``a\" 3-4 ...\n",
        // errors TeX raises, at the place of a finding and beside one
        "\\label{a}\\label{a}\n$x^1^2$ \\undefinedhere\n\\newcommand\\section{}\n\\end{itemize}\n",
        "\\ifdim\\pdfelapsedtime sp>1pt \\undefinedhere\\fi\n\\unused\n\\ref{gone} \\cite{gone}\n",
    ];
    let filters = satex::linter::all().map(|r| format!("code={}", r.code)).chain(
        [
            "category=style",
            "category=correctness and severity=error",
            "category!=precision",
            "not code~unused",
            "number=C015 or message~label",
            "code=unused-label and line>2",
        ]
        .map(String::from),
    );
    let filters: Vec<(String, Filter)> = filters.map(|f| (f.clone(), Filter::parse(&f).unwrap())).collect();
    for body in DOCUMENTS {
        let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
        let analysis: Analysis = Machine::analyze(&source, None, &crate::support::config());
        let every = lint_products(&analysis, &source, &Filter::Always);
        let of = |found: &[Record], filter: &Filter| -> Vec<Record> {
            found.iter().filter(|r| filter.accepts(r)).cloned().collect()
        };
        for (text, filter) in &filters {
            assert_eq!(of(&lint_products(&analysis, &source, filter), filter), of(&every, filter), "{text}: {body}");
        }
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\toprule\\label{a}\n\\end{document}\n";
    let analysis = Machine::analyze(source, None, &crate::support::config());
    lint_products(&analysis, source, &Filter::parse("code=unused-label").unwrap());
    let mut ran: Vec<&str> = analysis.timings.rules().iter().map(|r| r.0).collect();
    ran.sort_unstable();
    assert_eq!(ran, ["raised-error", "unreferenced-numbered-display", "unused-label"]);
}

/// Intuition: a call that got what its parameter text takes, raised nothing and looked at nothing after it took all its
/// arguments, so the runs that find a command's shape would add none. One that reads on, looks ahead or raises is
/// still probed whole. Bug pinned: a package's lint ran several trial calls for each one-line macro, nearly all its time.
#[test]
fn a_package_command_that_runs_clean_is_called_once() {
    use satex::analysis::probe;
    let source = "\\def\\good#1{#1}\n\\def\\plain{x}\n\\def\\two#1#2{#1#2}\n\\def\\bad#1{\\undefinedthing #1}\n\
                  \\def\\more{\\two}\n\\def\\after{}\\def\\peeks{\\futurelet\\next\\after}\n\\def\\until#1;{#1}\n\
                  \\def\\late{\\lateon}\\def\\lateon#1{\\undefinedthing}\n";
    let analysis = Machine::analyze(source, Some(std::path::Path::new("calls.sty")), &crate::support::config());
    let names = ["good", "plain", "two", "bad", "more", "peeks", "until", "late"];
    let syms: Vec<_> = names.iter().map(|n| (analysis.interner.lookup(n).unwrap(), Default::default())).collect();
    let faults: Vec<_> = probe::call_faults(&analysis, &syms).into_iter().map(|(s, _)| s).collect();
    let faults: Vec<&str> = faults.iter().map(|&s| analysis.interner.name(s)).collect();
    assert_eq!(faults, ["bad", "late"]);
    let probed: Vec<_> = analysis.probes.lock().unwrap().keys().map(|k| k.0).collect();
    let mut probed: Vec<&str> = probed.iter().map(|&s| analysis.interner.name(s)).collect();
    probed.sort_unstable();
    assert_eq!(probed, ["bad", "late", "more", "peeks", "until"]);
}

/// Intuition: `satex trace` shows the document's own steps, so only those may fill `limits.trace`. Bug pinned: the
/// kernel's steps behind each command were kept, counted and hidden at the end, and the trace stopped mid-document.
#[test]
fn a_document_trace_holds_only_the_documents_steps() {
    if !crate::support::installed() {
        return;
    }
    let body = "A \\textbf{word} and \\emph{more} text.\n\n".repeat(40);
    let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
    let traced = |limit: usize| {
        let mut cfg = crate::support::config();
        (cfg.trace, cfg.trace_document_only, cfg.limits.trace) = (true, true, limit);
        Machine::analyze(&source, None, &cfg)
    };
    let (small, large) = (traced(5000), traced(500_000));
    assert!(large.trace.iter().all(|e| large.project_file(e.span.file)));
    let steps = |a: &Analysis| a.trace.iter().map(|e| (e.index, e.span.line, e.span.col)).collect::<Vec<_>>();
    assert_eq!(steps(&small), steps(&large), "{} steps", large.trace.len());
    assert!(small.limits.iter().all(|l| l.key != "trace"));
    assert!(small.trace.iter().any(|e| e.span.line > 80), "to the last paragraph");
}

/// Intuition: a pass of `\foreach` costs what the last one did. An undecided `\if` around `\draw` joins its arms within
/// the pass, so 24 passes part about four times as many paths as 6. Bug pinned: from the 7th pass on the loop was
/// summarized, and the summary parted 30 times as many paths on unknown coordinates as the 6 passes before it.
#[test]
fn a_foreach_around_an_undecided_draw_costs_the_same_per_pass() {
    if !crate::support::installed() {
        return;
    }
    let run = |passes: u32| {
        let source = format!(
            "\\documentclass{{article}}\n\\usepackage{{tikz}}\n\\begin{{document}}\n\\begin{{tikzpicture}}\n\
             \\foreach \\i in {{1,...,{passes}}}{{\\ifodd\\pdfuniformdeviate100 \\draw (\\i,0)--(\\i,1);\\else\
             \\draw (\\i,0) circle (1pt);\\fi}}\n\\end{{tikzpicture}}\n\\end{{document}}\n"
        );
        Machine::analyze(&source, None, &crate::support::config())
    };
    let (few, many) = (run(6), run(24));
    assert!(many.forks <= 5 * few.forks, "{} forks for 6 passes, {} for 24", few.forks, many.forks);
    assert!(many.joined_slots <= 6 * few.joined_slots, "{} slots, then {}", few.joined_slots, many.joined_slots);
}
