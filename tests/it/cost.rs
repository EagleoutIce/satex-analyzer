//! What a run repeats although nothing it read changed. Each test pins the answer (the same with and without the
//! shortcut) and a count (rules run, probes made, bytes held), never a time.

use satex::analysis::facts::Code;
use satex::analysis::machine::{Analysis, Machine};
use satex::engine::builtins::OccKind;
use satex::linter::lint_products;
use satex::queries::query::{Filter, Record};

/// Bug: every rule ran, and the trial documents of an undefined command took most of a lint that asked for something
/// else.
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

/// Bug: a package's lint ran several trial calls for each one-line macro, nearly all its time.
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

/// Bug: the kernel's steps behind each command were kept, counted and hidden at the end, and the trace stopped
/// mid-document.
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
    // neither the kernel's nor those of the `.aux` read back
    let other: std::collections::BTreeSet<_> = large
        .trace
        .iter()
        .map(|e| e.span.file)
        .filter(|&f| !large.project_file(f))
        .map(|f| large.file_path(f))
        .collect();
    assert!(other.is_empty(), "steps of {other:?}");
    let steps = |a: &Analysis| a.trace.iter().map(|e| (e.index, e.span.line, e.span.col)).collect::<Vec<_>>();
    assert_eq!(steps(&small), steps(&large), "{} steps", large.trace.len());
    assert!(small.limits.iter().all(|l| l.key != "trace"));
    assert!(small.trace.iter().any(|e| e.span.line > 80), "to the last paragraph");
}

/// Bug: from the 7th pass on the loop was summarized, and the summary parted 30 times as many paths on unknown
/// coordinates as the 6 passes before it.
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

/// Bug: the names completion offers first were each called on trial there, more than a second a key.
#[test]
fn what_follows_every_run_calls_nothing_on_trial() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\section{A}\n\\end{document}\n";
    let analysis = Machine::analyze(source, None, &crate::support::config());
    let asked = |a: &Analysis| a.probes.lock().unwrap().len();
    let before = asked(&analysis);
    satex::queries::query::scope_named(&analysis, None, false, |_| true);
    assert_eq!(asked(&analysis), before, "the rows of the names in force");
    satex::queries::query::probe_offered(&analysis, false);
    assert!(asked(&analysis) > before, "a listing asks them");
}

/// Bug: each `prefer-cleveref` finding asked for the trial of cleveref again, a check of every file that trial read:
/// half the time of all rules on a document of sixty references.
#[test]
fn a_package_s_trial_is_asked_for_once_per_lint() {
    let named = "See Section~\\ref{sec:a} there.\n\n".repeat(4);
    let source = format!(
        "\\documentclass{{article}}\n\\newcommand\\own{{x}}\n\\begin{{document}}\n\\section{{A}}\\label{{sec:a}}\n{named}\\own\n\\end{{document}}\n"
    );
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-cost-trial"));
    let main = dir.join("main.tex");
    std::fs::write(&main, &source).expect("main.tex");
    let analysis: Analysis = Machine::analyze(&source, Some(&main), &crate::support::discover(&dir));
    let found = lint_products(&analysis, &source, &Filter::Always);
    let planned = found.iter().filter(|r| r["code"] == "prefer-cleveref").count();
    assert!(planned >= 2, "{found:?}");
    let makes = analysis.timings.makes();
    let asked = makes.iter().find(|m| m.0 == "names a package takes").map_or(0, |m| m.1);
    // one per package some fix loads (cleveref, microtype)
    assert!((1..planned).contains(&asked), "{asked} of {planned} findings: {makes:?}");
}

/// Bug: each rule read them from the whole document again, a multiple of the lint's time on every key.
#[test]
fn what_rules_share_is_read_once_per_lint() {
    let table = "\\begin{tabular}{|l|c|}\\hline\na & 1.5\\,kg\\\\\\hline\nb & 12.25\\,kg\\\\\\hline\nc & 3\\,kg\\\\\\hline\n\\end{tabular}\n";
    let body =
        format!("\\section{{A}}\\label{{sec:a}}\nSee section \\ref{{sec:a}} and \\ref{{sec:a}}.\n{table}{table}");
    let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
    // on disk: the rules on tables read their file
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-cost-shared"));
    let main = dir.join("main.tex");
    std::fs::write(&main, &source).expect("main.tex");
    let analysis: Analysis = Machine::analyze(&source, Some(&main), &crate::support::discover(&dir));
    let found = lint_products(&analysis, &source, &Filter::Always);
    // several rules on tables and on references ran
    let codes: Vec<String> = found.iter().map(|r| r["code"].to_string()).collect();
    assert!(found.iter().any(|r| r["code"] == "table-rules"), "{codes:?}");
    let ran: Vec<&str> = analysis.timings.rules().iter().map(|r| r.0).collect();
    let on_tables = ["table-rules", "numbers-not-aligned", "inconsistent-precision", "unit-in-cells"];
    let on_references = ["prefer-cleveref", "bare-reference", "reference-name-mismatch", "unnumbered-label"];
    for rules in [on_tables, on_references] {
        assert!(rules.iter().filter(|r| ran.contains(r)).count() >= 2, "{rules:?} of {ran:?}");
    }
    let makes = analysis.timings.makes();
    let made = |what: &str| makes.iter().find(|m| m.0 == what).map_or(0, |m| m.1);
    assert_eq!((made("tables"), made("records set")), (1, 1), "{makes:?}");
    assert!(made("reference sites") <= 1, "{makes:?}");
    // one per list of `conventions` asked for: the bare references, the plain rules, the naming citations
    assert!((1..=3).contains(&made("kin")), "{makes:?}");
}

/// Bug: `\edef\acc{\acc…}` kept every text whole, 3 GB at 4000 entries.
#[test]
fn a_macro_grown_entry_by_entry_holds_what_each_entry_adds() {
    type Grow = fn(usize) -> String;
    let ways: [(&str, &str, Grow); 3] = [
        ("edef", "\\def\\acc{}\n", |i| format!("\\edef\\acc{{\\acc{{key{i}}}{{value{i}}}}}\n")),
        ("xdef in a group", "\\gdef\\acc{}\n", |i| format!("\\begingroup\\xdef\\acc{{\\acc k{i},}}\\endgroup\n")),
        ("token list", "\\toksdef\\t=0 \\def\\acc{}\n", |i| {
            format!("\\t\\expandafter{{\\acc\\k {i}}}\\edef\\acc{{\\the\\t}}\n")
        }),
    ];
    for (way, start, entry) in ways {
        // Tokens in all the lists the definitions hold, each list once; the texts; the longest.
        let held = |n: usize| {
            let source = start.to_string() + &(0..n).map(entry).collect::<String>();
            let a = Machine::analyze(&source, None, &crate::support::config());
            let acc = a.interner.lookup("acc").expect("defined");
            let macs = || a.facts.defs.iter().filter(|d| d.name == acc).filter_map(|d| d.mac.as_ref());
            let lists: std::collections::BTreeMap<_, _> = macs().map(|m| m.replacement_text.list()).collect();
            let lengths: Vec<usize> = macs().map(|m| m.replacement_text.len()).collect();
            assert_eq!(lengths.len(), n + 1, "{way}: one text for each definition");
            assert!(lengths.windows(2).all(|w| w[0] < w[1]), "{way}: each longer than the last: {lengths:?}");
            let last = a.env.meaning(acc).as_macro().expect("a macro").replacement_text.len();
            assert_eq!(lengths.last(), Some(&last), "{way}");
            (lists.values().sum::<usize>(), last)
        };
        let (tokens, longest) = held(300);
        // Doubled lists come to four times the last, and the texts below the bound are whole.
        assert!(tokens < 4 * longest + 1500, "{way}: {tokens} tokens held for a text of {longest}");
    }
}

/// Bug: every use nested to `limits.recursion_depth` or `limits.expansion_depth` again (9238 times to the latter in one
/// thesis, past `limits.seconds`). Now a hundred later uses cost less than five times the first.
#[test]
fn a_call_cut_at_its_nesting_bound_is_cut_sooner_the_next_time() {
    let run = |uses: usize| {
        let source = format!(
            "{}\\def\\a{{}}\\def\\r{{\\edef\\a{{\\a x}}\\r\\relax}}\n{}",
            crate::support::PRELUDE,
            "\\ifnum\\pdfuniformdeviate2=0 \\r\\fi\\relax\n".repeat(uses)
        );
        Machine::analyze(&source, None, &crate::support::bare())
    };
    let (none, one, many, most) = (run(0), run(1), run(120), run(220));
    let cuts = |a: &Analysis| a.limits.iter().find(|l| l.key == "expansion_depth").map_or(0, |l| l.count);
    assert!(cuts(&one) > 0, "the first use nests to the bound: {:?}", one.limits);
    let (first, later) = (one.steps - none.steps, most.steps - many.steps);
    assert!(later < 5 * first, "{first} steps for the first use, {later} for uses 121 to 220");
}

/// Bug: `\noexpand` lost its meaning there, the caption's `\protect` expanded itself to `limits.expansion_depth` at
/// every later use, and the playground's thesis ran past `limits.seconds`. lualatex writes the caption's `\TeX` to the
/// `.aux` file unexpanded.
#[test]
fn a_picture_under_luatex_leaves_protect_to_the_kernel() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-protect-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let run = |style: &str| {
        let figure = format!(
            "\\begin{{figure}}\n\\begin{{tikzpicture}}[node distance=2.4cm, every node/.style={{{style}}}]\n\
             \\node (a) {{\\TeX{{}} file}};\n\\node (b) [right of=a] {{B}};\n\\draw[->] (a) -- (b);\n\
             \\end{{tikzpicture}}\n\\caption{{From \\TeX{{}} to B}}\n\\end{{figure}}\n\
             \\makeatletter\\def\\f{{F}}\\xdef\\probe{{\\noexpand\\f}}\\protected@xdef\\kept{{a\\protect\\f b}}\\makeatother\n"
        );
        std::fs::write(dir.join("fig.tex"), figure).unwrap();
        let source = "\\documentclass{article}\n\\usepackage{tikz}\n\\begin{document}\n\\input{fig}\n\
                      \\section{After}\nText\\\\ more\n\\end{document}\n";
        let main = dir.join("main.tex");
        std::fs::write(&main, source).unwrap();
        let cfg = satex::project::config::Config {
            engine: Some(satex::project::config::Engine::LuaTeX),
            ..crate::support::config()
        };
        Machine::analyze(source, Some(&main), &cfg)
    };
    let (plain, round) = (run("draw"), run("draw, rounded corners"));
    for analysis in [&plain, &round] {
        let deep: Vec<_> = analysis.limits.iter().filter(|l| l.key == "expansion_depth").collect();
        assert!(deep.is_empty(), "{deep:?}");
        let cut: Vec<_> = (analysis.facts.diagnostics.iter())
            .filter(|d| d.code == Code::RecursionWidened && d.message.starts_with("\\protect"))
            .map(|d| &d.message)
            .collect();
        assert!(cut.is_empty(), "{cut:?}");
        assert_eq!(crate::support::last_body(analysis, "probe").trim(), "\\f");
        assert_eq!(crate::support::last_body(analysis, "kept").trim(), "a\\protect \\f b");
    }
    assert!(2 * round.steps <= 3 * plain.steps, "{} steps without rounded corners, {} with", plain.steps, round.steps);
}

#[test]
fn trials_side_by_side_say_what_one_after_another_says() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("cost-side"));
    let keys: String = (0..60)
        .map(|i| {
            let other = (i + 1) % 60;
            format!(
                "\\newif\\iffmside@{i}\n\\DeclareOption{{k{i}}}{{\\fmside@{other}true\
                 \\iffmside@{i}\\PackageError{{fmside}}{{both}}{{}}\\fi}}\n"
            )
        })
        .collect();
    let text = format!("\\ProvidesPackage{{fmside}}\n{keys}\\ProcessOptions\\relax\n");
    std::fs::write(dir.join("fmside.sty"), text).expect("the package");
    let asked = |threads: usize| {
        let mut cfg = satex::project::config::Config { record_arguments: true, ..crate::support::discover(&dir) };
        cfg.limits.threads = threads;
        let source = "\\documentclass{article}\n\\usepackage{fmside}\n\\begin{document}\n\\end{document}\n";
        let analysis = Machine::analyze(source, Some(&dir.join("main.tex")), &cfg);
        let rows = satex::queries::features::feature_model(&analysis, &["fmside".to_string()]).expect("found");
        serde_json::to_string(&rows).expect("rows")
    };
    let one = asked(1);
    assert!(one.contains("fmside/k59"), "{one}");
    assert_eq!(asked(4), one);
}

/// The written lines run to learn what they define: how many, and how many of those pass on a table of contents' entry.
fn lines_run(body: &str) -> (Analysis, u32, u32) {
    lines_run_with("article", "", body, "\\contentsline")
}

/// [`lines_run`] after `preamble`, with how many of the lines run start with `head`.
fn lines_run_with(class: &str, preamble: &str, body: &str, head: &str) -> (Analysis, u32, u32) {
    // Tests run side by side.
    let test = std::thread::current().name().unwrap_or("lines").replace("::", "-");
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(test));
    let main = dir.join("main.tex");
    let source = format!("\\documentclass{{{class}}}\n{preamble}\\begin{{document}}\n{body}\n\\end{{document}}\n");
    std::fs::write(&main, &source).expect("main.tex");
    let load = satex::project::config::Load { classes: true, ..Default::default() };
    let cfg = satex::project::config::Config { timings: true, load, ..crate::support::config() };
    let analysis = Machine::analyze(&source, Some(&main), &cfg);
    let lines = analysis.timings.top_written(usize::MAX);
    let runs = |of: &str| lines.iter().filter(|(_, w)| w.2.starts_with(of)).map(|(_, w)| w.1).sum();
    let (all, entries) = (runs(""), runs(head));
    (analysis, all, entries)
}

/// A line written to a file is run where it is read back to learn which of its keys it declares. One that holds no key
/// of the document's has none to declare: `\end{document}` passes every entry of the contents on, each a whole
/// typeset line. Bug pinned: all of them were run, a twentieth of a thesis' pass.
#[test]
fn a_written_line_without_a_key_is_not_run() {
    if !crate::support::installed() {
        return;
    }
    let run = |n: usize| {
        let sections: String =
            (0..n).map(|i| format!("\\section{{Part}}\\label{{s{i}}} See \\ref{{s{i}}}.\n\n")).collect();
        lines_run(&format!("\\tableofcontents\n{sections}"))
    };
    let ((_, few, _), (_, many, entries)) = (run(6), run(12));
    assert!(few >= 6, "each label is run: {few}");
    assert_eq!(entries, 0, "of {many} lines run");
    assert!(many <= 2 * few, "{few} lines run for a text, {many} for twice the text");
}

/// Bug: the lines of a `.idx` or `.glo` were run as TeX's too, a glossary's of 27k tokens each, though only makeindex
/// reads them: nothing defines their first command.
#[test]
fn a_line_for_another_program_is_not_run() {
    if !crate::support::installed() {
        return;
    }
    let (_, all, entries) = lines_run_with("article", "\\makeindex\n", "\\index{word}\\label{s}", "\\indexentry");
    assert!(all > 0, "the label's line is run");
    assert_eq!(entries, 0, "of {all} lines run");
}

/// The keys of `kind` the run found.
fn keys(analysis: &Analysis, kind: OccKind) -> Vec<&str> {
    analysis.facts.occurrences.iter().filter(|o| o.kind == kind).map(|o| &*o.key).collect()
}

/// A line that waits defines what a later one is made of: `\mk` comes from a line without a key, and `\mk{alpha}`
/// declares its key only through it. Both run then, in the order written.
#[test]
fn a_line_that_waits_runs_before_one_that_needs_it() {
    if !crate::support::installed() {
        return;
    }
    let (analysis, all, _) = lines_run(
        "\\makeatletter\\immediate\\write\\@auxout{\\string\\gdef\\string\\mk\\string#1{\\string\\global\\string\\@namedef{k@\\string#1}{}}}\n\
         \\def\\declare#1{\\immediate\\write\\@auxout{\\string\\mk{#1}}}\\def\\use#1{\\csname k@#1\\endcsname}\n\
         \\declare{alpha}\\use{alpha}\\use{beta}",
    );
    assert!(all >= 2, "{all} lines run");
    assert_eq!(keys(&analysis, OccKind::Label), ["alpha"]);
    assert_eq!(keys(&analysis, OccKind::Ref), ["alpha", "beta"]);
}

/// The labels of a text that writes `lines` for the key `alpha` to a file, runs `then`, where `\back` reads the file
/// back, and refers to `alpha`.
fn labels_read_back(lines: &str, then: &str) -> Vec<String> {
    let (analysis, ..) = lines_run(&format!(
        "\\makeatletter\\newwrite\\w\\immediate\\openout\\w=\\jobname.lst\n\
         \\def\\back{{\\input{{\\jobname.lst}}}}\\def\\labels#1{{\\global\\@namedef{{r@#1}}{{{{1}}{{1}}}}}}\n\
         \\newcommand\\mylabel[1]{{{lines}}}\n\
         \\mylabel{{alpha}}\\immediate\\closeout\\w\n{then}\nSee~\\ref{{alpha}}."
    ));
    keys(&analysis, OccKind::Label).into_iter().map(str::to_string).collect()
}

/// A written line whose first command the text defines only later declares its key where the file is read back.
#[test]
fn a_line_waits_for_the_text_to_define_its_first_command() {
    if !crate::support::installed() {
        return;
    }
    let entry = r"\immediate\write\w{\string\entry{#1}}";
    let cases = [
        ("read back", entry, r"\let\entry\labels \back"),
        ("undefined again", entry, r"\let\entry\labels \back \let\entry\undefined"),
        ("defined on one path", entry, r"\ifodd\pdfuniformdeviate2 \let\entry\labels \fi \back"),
        ("read back on one path first", entry, r"\ifodd\pdfuniformdeviate2 \back \fi \let\entry\labels \back"),
        ("never read back", entry, r"\let\entry\labels"),
        ("a space first", r"\immediate\write\w{\space\string\entry{#1}}", r"\let\entry\labels \back"),
        (
            "defined by the line before",
            r"\immediate\write\w{\string\set{#1}\string\entry}\immediate\write\w{\string\entry{#1}}",
            r"\def\set#1#2{\global\let#2\labels}\back",
        ),
        (
            "the definition its argument",
            r"\immediate\write\w{\string\entry{#1}{\string\labels{#1}}}",
            r"\def\entry#1#2{#2}\back",
        ),
    ];
    for (case, lines, then) in cases {
        assert_eq!(labels_read_back(lines, then), ["alpha"], "{case}");
    }
}

/// As `pdflatex` says: "Undefined control sequence" where the file is read, then "Reference `alpha' undefined".
#[test]
fn a_command_defined_after_the_file_is_read_back_declares_nothing() {
    if !crate::support::installed() {
        return;
    }
    let labels = labels_read_back(r"\immediate\write\w{\string\entry{#1}}", r"\back \let\entry\labels");
    assert!(labels.is_empty(), "{labels:?}");
}

/// The key may stand first in the name a line defines (`alpha@at`).
#[test]
fn a_name_that_starts_with_its_key_relates_label_and_use() {
    if !crate::support::installed() {
        return;
    }
    let (analysis, ..) = lines_run_with(
        "article",
        "\\makeatletter\\def\\mk#1{\\global\\@namedef{#1@at}{}}\n",
        "\\def\\declare#1{\\immediate\\write\\@auxout{\\string\\mk{#1}}}\\def\\use#1{\\csname #1@at\\endcsname}\n\
         \\declare{alpha}\\use{alpha}\\use{beta}",
        "\\mk",
    );
    assert_eq!(keys(&analysis, OccKind::Label), ["alpha"]);
    assert_eq!(keys(&analysis, OccKind::Ref), ["alpha", "beta"]);
}

/// A note's label is written with the page, long after the note: the line that declares it is asked for at the end,
/// and with it only the lines before it. Bug pinned: the notes written after the last such line, each a typeset box,
/// were run too, 6 % of a thesis' pass.
#[test]
fn a_written_line_after_the_last_one_asked_for_is_not_run() {
    if !crate::support::installed_file_has("scrlayer-notecolumn.sty", "") {
        return;
    }
    let run = |after: usize| {
        let body = format!(
            "A\\makenote*{{X\\label{{fig:a}}}} \\ref{{fig:a}}\\clearpage\n{}",
            "B\\makenote*{Y}\\clearpage\n".repeat(after)
        );
        lines_run_with(
            "scrbook",
            "\\usepackage{scrlayer-scrpage,scrlayer-notecolumn}\\pagestyle{scrheadings}\n",
            &body,
            "\\@writefile{slnc}",
        )
    };
    let ((analysis, _, few), (_, _, many)) = (run(1), run(8));
    let labels = analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Label && o.key == "fig:a");
    assert_eq!(labels.count(), 1, "the note's label is declared");
    assert!(few >= 1, "the label's own line needs what stands before it");
    assert_eq!(few, many, "notes run for one page after the label, and for eight");
}
