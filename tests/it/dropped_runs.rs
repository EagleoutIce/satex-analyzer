//! Runs the analysis may not drop. Where it cannot follow every path of a
//! choice, it over-approximates them (unknown values, a cut expansion, kept
//! paths) instead of following one and losing the rest.

use crate::support::definition;
use satex::analysis::facts::Code;
use satex::analysis::machine::{Analysis, Machine};
use satex::plugins::Kernel;
use satex::project::config::{Config, Engine, Load, Texmf};

/// A scratch directory of its own per test.
fn scratch(tag: &str) -> std::path::PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-dropped-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// INITEX with `\input` reading real files, and `limits` set by `tune`.
fn analyze_files(dir: &std::path::Path, source: &str, tune: impl FnOnce(&mut Config)) -> Analysis {
    let mut cfg = Config {
        engine: Some(Engine::PdfTeX),
        kernel: Some(Kernel::None),
        load: Load { packages: false, classes: false, format: false, ..Default::default() },
        texmf: Texmf { kpsewhich: false, ..Default::default() },
        ..crate::support::config()
    };
    tune(&mut cfg);
    let main = dir.join("main.tex");
    let source = format!("{}{source}", crate::support::PRELUDE);
    std::fs::write(&main, &source).unwrap();
    Machine::analyze(&source, Some(&main), &cfg)
}

/// Every diagnostic, as `code: message`.
fn all(analysis: &Analysis) -> Vec<String> {
    analysis.facts.diagnostics.iter().map(|d| format!("{}: {}", d.code, d.message)).collect()
}

/// An error in the document's own text survives an approximation too. Past a
/// `\write` to an unknown stream, one arm leaves `\grab`'s argument open to
/// the end of the file (tex.web §§ 336-339) and says so. The other arm reads both files.
#[test]
fn an_error_only_an_approximation_reaches_leaves_the_files_read() {
    let dir = scratch("approximated-error");
    std::fs::write(dir.join("a.tex"), "\\gdef\\ina{}\n").unwrap();
    std::fs::write(dir.join("b.tex"), "\\gdef\\inb{}\n").unwrap();
    let source = "\\def\\grab#1{}\n\\ifnum\\pdfuniformdeviate2=0 \\relax\\else\\immediate\\write\\pdfuniformdeviate9{x}\\expandafter\\grab\\expandafter{\\fi\n\\input a\n\\input b\n";
    let analysis = analyze_files(&dir, source, |_| {});
    let read = |name: &str| definition(&analysis, name).is_some();
    assert!(read("ina") && read("inb"), "{:#?}", all(&analysis));
    let reported = all(&analysis);
    assert!(
        reported.iter().any(|d| d.starts_with("runaway-argument"))
            && !reported.iter().any(|d| d.starts_with("assumed-compiles")),
        "{reported:#?}"
    );
}

/// An undefined expl3 name reads no argument (tex.web § 370), so the text after
/// the `\input` runs as the document's. It was once stepped over by its
/// signature, which hid `\prop_bogus:Nn` from the report (2026-12-17).
#[test]
fn an_undefined_expl3_name_reads_no_argument() {
    let dir = scratch("stepped-over");
    std::fs::write(dir.join("b.tex"), "\\catcode`\\_=11 \\catcode`\\:=11 \\foo_bar:n\n").unwrap();
    let source = "\\input b\n{\\gdef\\after{}}\n";
    let analysis = analyze_files(&dir, source, |_| {});
    assert!(definition(&analysis, "after").is_some(), "{:#?}", all(&analysis));
    assert!(!all(&analysis).iter().any(|d| d.starts_with("runaway-argument")), "{:#?}", all(&analysis));
}

/// A frame steps a count up at its start and back at its end. One arm of an
/// undecided choice opens an argument that a paragraph end runs into (tex.web
/// § 396): TeX abandons the call and the step back with it. The count stays 1
/// on that arm (with an error) and is 0 on the arm that compiles (`pdftex -ini`,
/// each arm forced by `\pdfsetrandomseed`). Approximated (`\write` to an
/// unknown stream) or not, the count afterwards is 0 or unknown, never an exact 1.
#[test]
fn a_runaway_that_abandons_a_frame_end_leaves_no_exact_count_of_its_own() {
    let head =
        "\\count10=0 \\def\\grab#1{}\\def\\fs{\\global\\advance\\count10 1 }\\def\\fe{\\global\\advance\\count10 -1 }";
    let w = "\\immediate\\write\\pdfuniformdeviate9{y}";
    let arms = [("\\relax", ""), ("\\relax", w), (w, w), (w, "")];
    for (clean, runaway) in arms {
        let source = format!(
            "{head}\\fs\\ifnum\\pdfuniformdeviate2=0 {clean}\\else{runaway}\\expandafter\\grab\\expandafter{{\\fi\\fe\n\n\\xdef\\P{{\\the\\count10}}"
        );
        let analysis = crate::support::analyze_plain(&source);
        let diagnostics = all(&analysis);
        assert!(diagnostics.iter().any(|d| d.starts_with("runaway-argument")), "{diagnostics:#?}");
        let count = crate::support::last_body(&analysis, "P");
        assert!(count == "0" || count.contains("unknown"), "arms {clean:?} {runaway:?}: {count:?}");
    }
}

/// A run stopped while it builds the kernel (the playground's cancel on a newer
/// text) reads no document. The stop was once cleared with the kernel's facts:
/// the text ran on the cut kernel, found `\documentclass` undefined, ended
/// unexhausted, and the next run took that end as its own.
#[test]
fn a_run_stopped_in_its_kernel_build_reads_no_document() {
    let cfg = Config {
        cache: satex::project::config::Cache { enabled: false, ..Default::default() },
        ..crate::support::config()
    };
    let source = "\\documentclass{article}\n\\begin{document}\nHello.\n\\end{document}\n";
    let (analysis, stopped) =
        satex::analysis::probe::cancellable(Box::new(|| true), || Machine::analyze(source, None, &cfg));
    let undefined: Vec<_> = (analysis.facts.expansions.iter())
        .filter(|e| e.meaning == satex::analysis::facts::MeaningKind::Undefined)
        .map(|e| analysis.interner.name(e.name).to_string())
        .collect();
    assert!(stopped && analysis.exhausted, "{:#?}", all(&analysis));
    assert!(undefined.is_empty(), "{undefined:?}");
}

/// `source` in plain INITEX, `limits` set by `tune`; `\M` and `\N` are registers.
fn cut(source: &str, tune: impl FnOnce(&mut satex::project::config::Limits)) -> Analysis {
    let mut cfg = crate::support::bare();
    tune(&mut cfg.limits);
    let head = "\\countdef\\N=20 \\countdef\\M=21 \\def\\out#1{\\immediate\\write16{#1}}\n";
    Machine::analyze(&format!("{}{head}{source}", crate::support::PRELUDE), None, &cfg)
}

/// A call ended by its learned effect leaves text no run of it read: `\ifnum\M>2` was false in every run the lesson
/// has, so `\late` was never defined there. The cut said nothing of that text, and `\late` was reported as "never
/// defined" in a run said to be complete. The code ran on `\M=3`.
#[test]
fn a_call_ended_by_its_learned_effect_may_do_what_no_run_of_it_did() {
    let head = "\\def\\h#1{\\edef\\r{#1\\ifvmode V\\else H\\fi}\\out{h \\r}\n\
         \\ifnum\\M>2 \\gdef\\late{}\\out{late}\\undefinedlate \\fi \\out{done \\the\\M}}\n\
         \\def\\x{\\N=\\pdfuniformdeviate 10 \\relax \\ifnum\\N>5 \\def\\u{a}\\else\\def\\u{b}\\fi \\h{\\u}}\n";
    let rows = [
        ("counted up", "\\M=1 \\x \\M=2 \\x \\M=3 \\x \\M=4 \\x\n"),
        ("the same count twice", "\\M=1 \\x \\x \\M=3 \\x\n"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |r| {
            let analysis = cut(&format!("{head}{}\\def\\end{{}}\n", r.1), |_| {});
            let late = crate::support::maybe_defined(&analysis, "late");
            (!late).then(|| format!("\\late has no meaning: {:#?}", all(&analysis)))
        },
    );
}

/// A copy of `\let` that `\each` reads as its delimiter, as expl3 names its separators.
const SEP: &str = "\\let\\sep\\let\\def\\flag{0}\\def\\one{1}\\def\\brk#1\\stop{}\\def\\each#1#2\\sep{#2}\\def\\till#1\\sep{}\\def\\kind#1{\\till}\\def\\two\\mark#1\\sep{}";

/// A line cut at its step budget drops the rest of `\work`, whose assignments TeX makes: the values before it were
/// kept as exact, so the arm TeX never takes ran alone and its `\errmessage` was reported as certain.
#[test]
fn a_line_cut_at_its_budget_may_do_what_its_rest_does() {
    let long = "\\def\\go{\\ifnum\\N<100000 \\advance\\N1 \\expandafter\\go\\fi}";
    let rows = [
        ("macro", "\\def\\flag{0}", "\\def\\flag{1}", "\\flag", "0"),
        ("register", "\\count3=5 ", "\\count3=7 ", "\\the\\count3", "5"),
        ("macro in a macro", "\\def\\flag{0}\\def\\set#1{\\def\\flag{#1}}", "\\set1", "\\flag", "0"),
        ("switch", "\\let\\ifd\\iftrue", "\\let\\ifd\\iffalse", "\\ifd T\\else F\\fi", "T"),
        ("with a parameter", "\\def\\nxt#1{A}", "\\def\\nxt##1{B}", "\\nxt x", "A"),
        ("fresh name", "", "\\gdef\\late{}", "\\ifx\\late\\nolate U\\else D\\fi", "U"),
        (
            "a copy called behind its group",
            "\\def\\flag{0}\\def\\set{\\def\\flag{1}}",
            "\\begingroup\\global\\let\\nxt\\set\\endgroup\\nxt",
            "\\flag",
            "0",
        ),
        (
            "behind a copy that closes",
            "\\def\\flag{0}\\def\\close{\\endgroup}",
            "\\begingroup\\let\\nxt\\close\\nxt\\def\\flag{1}",
            "\\flag",
            "0",
        ),
        ("a copy of \\let", SEP, "\\sep\\flag\\one", "\\flag", "0"),
        ("one behind what a call expands to", SEP, "\\kind x\\sep\\sep\\flag\\one", "\\flag", "0"),
        ("one behind the delimiter", SEP, "\\each x{\\brk}\\sep\\sep\\flag\\one", "\\flag", "0"),
        ("the last", "\\toks1={a}", "\\undefinedafter\\toks1={b}", "\\the\\toks1", "a"),
        // In text that runs, a definer before `\noexpand` defines it (feynmf: `\let\noexpand\relax`).
        ("a primitive", "\\def\\f{F}", "\\let\\noexpand\\relax", "\\noexpand\\f", "\\f"),
        ("after an \\edef", "\\def\\f{F}", "\\edef\\t{}\\let\\noexpand\\relax", "\\noexpand\\f", "\\f"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |r| {
            let source = format!("{long}{}\\def\\work{{\\N=0 \\go {}}}\n\\work\n\\edef\\R{{{}}}\n", r.1, r.2, r.3);
            let analysis = cut(&source, |l| (l.line_steps, l.text_line_steps) = (20_000, 20_000));
            let cut = all(&analysis).iter().any(|d| d.starts_with("line-budget-cut"));
            let got = crate::support::last_body(&analysis, "R");
            (!cut || got.trim() == r.4 || got.is_empty()).then(|| format!("cut {cut}, {got:?}"))
        },
    );
}

/// Text a cut drops does not run as a whole, so what it puts back or only names keeps its meaning. `\let\x\nothing`
/// in it made `\nothing` "may be defined": in expl3 that is `\tex_undefined:D`, and every existence test after it
/// went both ways. A `\let` to a macro was taken as
/// its call: pgfmath binds what closes its group to `\pgfmath@parse@next`, and all its scratch names were taken as set
/// behind the group, so later parses ran on unknown text. A name behind a call counted as its target where the call
/// reached a `\futurelet` and a `\def#1` at any depth. Every l3fp macro does over its error messages, so after an
/// `\fp_eval:n` cut short `\use_i:nn` and others were unknown, and the end of the document made 1500 forks for 97.
/// expl3's separators are copies of `\let`: a call takes one as its delimiter. A call in braces between them
/// (`\each x{\brk}\sep`) that waits for a delimiter of its own hid that, and `\sep\flag\one` defined `\flag`. So did a
/// first delimiter inside an argument the cut left unknown, and a call whose expansion only reads on.
#[test]
fn a_cut_line_keeps_what_its_rest_leaves_alone() {
    let long = "\\def\\go{\\ifnum\\N<100000 \\advance\\N1 \\expandafter\\go\\fi}";
    let far = "\\def\\flag{0}\\def\\wa{\\wb}\\def\\wb{\\wc}\\def\\wc{\\wx}\\def\\wx{\\we}\
         \\def\\we{\\futurelet\\seen\\wf}\\def\\wf{\\wg\\made}\\def\\wg#1{\\def#1{}}";
    // As pgfmath, which unread made every register behind a `\pgfmathparse` a name of unknown meaning.
    let own = "\\def\\flag{0}\\def\\wa{\\futurelet\\seen\\wb}\\def\\wb{\\wc\\made{}\\expandafter\\wc\\expandafter\\made\\expandafter{\\seen}}\
         \\def\\wc#1#2{\\def#1{#2}}";
    let rows = [
        ("source of a \\let", "", "\\let\\x\\nothing", "\\ifx\\nothing\\nolate U\\else D\\fi", "U"),
        ("compared name", "", "\\ifx\\nothing\\x\\fi", "\\ifx\\nothing\\nolate U\\else D\\fi", "U"),
        // Not in braces: behind the `\fi` of `\go` they may be an argument.
        ("set in a group", "\\count3=5 ", "\\begingroup\\count3=7 \\endgroup", "\\the\\count3", "5"),
        (
            "before a copy that closes",
            "\\def\\flag{0}\\def\\close{\\endgroup}",
            "\\begingroup\\ifnum\\M>5 \\let\\nxt\\close\\else\\let\\nxt\\close\\fi\\def\\flag{1}\\nxt",
            "\\flag",
            "0",
        ),
        ("another name", "\\def\\flag{0}", "\\def\\other{1}", "\\flag", "0"),
        ("behind a call that looks far down", far, "\\wa\\flag", "\\flag", "0"),
        ("behind a call that defines a name of its own", own, "\\wa\\flag", "\\flag", "0"),
        ("behind a delimiter", SEP, "\\each x{y}\\sep\\flag\\one", "\\flag", "0"),
        ("behind a delimiter past an argument not seen", SEP, "\\two\\u\\sep\\flag\\one", "\\flag", "0"),
        ("behind the delimiter of what a call expands to", SEP, "\\kind x\\sep\\flag\\one", "\\flag", "0"),
        ("behind a delimiter after a call in braces", SEP, "\\each x{\\brk}\\sep\\flag\\one", "\\flag", "0"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |r| {
            let source = format!("{long}{}\\def\\work{{\\N=0 \\go {}}}\n\\work\n\\edef\\R{{{}}}\n", r.1, r.2, r.3);
            let analysis = cut(&source, |l| (l.line_steps, l.text_line_steps) = (20_000, 20_000));
            let got = crate::support::last_body(&analysis, "R");
            (got.trim() != r.4).then(|| format!("{got:?}"))
        },
    );
}

/// An `\edef` body or a `\write`'s text is expanded, not run, and `\noexpand` there hands the next token on
/// (tex.web §§ 367, 477): in `\edef\t{\def\noexpand\y{}}` the definer names `\y`. Bug pinned: dropped by a cut, such
/// text made `\noexpand` itself "may be defined" (pgf and the LaTeX kernel hold it), and for the rest of the run
/// `\noexpand\f` expanded `\f`. Every `\protect` (`\noexpand\protect\noexpand`) then expanded itself up to
/// `limits.expansion_depth`: 9238 times in a thesis with one TikZ picture under LuaTeX, past `limits.seconds`.
/// Each row is what pdftex gives when the text does run.
#[test]
fn text_a_cut_drops_that_tex_only_expands_leaves_noexpand_its_meaning() {
    let long = "\\def\\go{\\ifnum\\N<100000 \\advance\\N1 \\expandafter\\go\\fi}";
    let protect = "\\def\\p{\\noexpand\\p\\noexpand}";
    // An `\edef` assigns no register: this loop counts in its argument.
    let down = "\\def\\down#1{\\ifnum#1>0 \\expandafter\\down\\expandafter{\\number\\numexpr#1-1\\expandafter}\\fi}";
    let rows = [
        ("an \\edef", "", "\\edef\\t{\\def\\noexpand\\y{}}", "\\noexpand\\f", "\\f"),
        ("an \\xdef, \\let", "", "\\xdef\\t{\\let\\noexpand\\y\\noexpand\\f}", "\\noexpand\\f", "\\f"),
        ("a \\write", "", "\\immediate\\write-1{\\def\\noexpand\\y{}}", "\\noexpand\\f", "\\f"),
        ("\\expanded", "", "\\edef\\t{\\expanded{\\gdef\\noexpand\\y{}}}", "\\noexpand\\f", "\\f"),
        ("a name it protects", protect, "\\edef\\t{\\gdef\\noexpand\\y{}}", "a\\p\\f b", "a\\p \\f b"),
        (
            "nested",
            protect,
            "\\edef\\t{\\edef\\noexpand\\u{\\def\\noexpand\\noexpand\\noexpand\\y{}}}",
            "\\p\\f",
            "\\p \\f",
        ),
        // The cut falls inside the text being expanded: what is left of it begins behind the definer.
        ("inside an \\edef", down, "\\edef\\t{\\down{30000}\\def\\noexpand\\y{}}", "\\noexpand\\f", "\\f"),
        ("inside a \\write", down, "\\immediate\\write-1{\\down{30000}\\def\\noexpand\\y{}}", "\\noexpand\\f", "\\f"),
        (
            "inside a nested one",
            down,
            "\\edef\\t{\\expanded{\\down{30000}\\gdef\\noexpand\\y{}}}",
            "\\noexpand\\f",
            "\\f",
        ),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |r| {
            let head = format!("\\def\\f{{F}}{}", r.1);
            let source = format!("{long}{head}\\def\\work{{\\N=0 \\go {}}}\n\\work\n\\edef\\R{{{}}}\n", r.2, r.3);
            let analysis = cut(&source, |l| (l.line_steps, l.text_line_steps) = (20_000, 20_000));
            let cut = all(&analysis).iter().any(|d| d.starts_with("line-budget-cut"));
            let got = crate::support::last_body(&analysis, "R");
            let tex = crate::support::engine_out("pdftex", &format!("{head}{}\\edef\\out{{{}}}", r.2, r.3));
            let tex = tex.map_or(r.4.to_string(), |t| t.trim().to_string());
            (!cut || got.trim() != r.4 || tex != r.4).then(|| format!("cut {cut}, {got:?}, pdftex {tex:?}"))
        },
    );
    // What follows its `}` runs: there `\f` is `G`.
    let source = format!(
        "{down}\\def\\f{{F}}\\def\\work{{\\edef\\t{{\\down{{30000}}}}\\def\\f{{G}}}}\n\\work\n\\edef\\R{{\\f}}\n"
    );
    let got = crate::support::last_body(&cut(&source, |l| (l.line_steps, l.text_line_steps) = (20_000, 20_000)), "R");
    assert_ne!(got.trim(), "F", "the code behind the text the cut left");
}

/// Code a join made unknown assigns by macros that take the target as an argument, and boxes and the font: all kept
/// their value as exact. An error it raises, or a name it runs that has no meaning, leaves the run incomplete.
#[test]
fn code_a_join_made_unknown_may_assign_through_parameters_boxes_and_fonts() {
    let head = "\\def\\mydef#1#2{\\def#1{#2}}\\def\\mylet#1#2{\\let#1#2}\\def\\setc#1#2{#1=#2 }\
         \\long\\def\\look#1{\\def\\then{#1}\\futurelet\\next\\looked}\\def\\looked{\\then}\
         \\def\\star{\\look\\give}\\def\\give#1{\\def#1}\
         \\def\\far{\\farb\\give}\\def\\farb#1{\\farc{#1}}\\def\\farc#1{\\look{#1}}\
         \\def\\run{\\nxt}\\def\\sets{\\def\\f{1}}\
         \\def\\hand{\\futurelet\\next\\handb}\\def\\handb#1{\\expandafter\\give\\expandafter#1}";
    let rows = [
        ("definer", "\\def\\f{0}", "\\mydef\\f{1}", "\\f", "0"),
        ("\\let", "\\def\\f{0}", "\\mylet\\f\\relax", "\\ifx\\f\\relax R\\else N\\fi", "N"),
        ("register", "\\count1=0 \\countdef\\c=1 ", "\\setc\\c{7}", "\\the\\c", "0"),
        ("target behind a look-ahead", "\\def\\f{0}", "\\star\\f{1}", "\\f", "0"),
        // As deep as `\renewcommand`'s.
        ("target behind a look three macros down", "\\def\\f{0}", "\\far\\f{1}", "\\f", "0"),
        ("target handed on behind an \\expandafter", "\\def\\f{0}", "\\hand\\f{1}", "\\f", "0"),
        // The body of `\run` is read before the second `\let` and after it.
        ("a call bound anew", "\\def\\f{0}", "\\let\\nxt\\relax\\run\\let\\nxt\\sets\\run", "\\f", "0"),
        ("two \\expandafter", "\\def\\f{0}", "\\expandafter\\def\\expandafter\\f\\expandafter{\\f1}", "\\f", "0"),
        ("box size", "\\setbox3\\hbox{}", "\\wd3=5pt ", "\\the\\wd3", "0.0pt"),
        ("box", "\\setbox3\\hbox{}", "\\setbox3\\hbox{\\kern3pt}", "\\the\\wd3", "0.0pt"),
        ("font", "\\font\\z=cmr10 \\nullfont", "\\z", "\\fontname\\font", "nullfont"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |r| {
            let arm = format!("{head}{}\\ifnum\\pdfuniformdeviate2=0 {}\\fi\\edef\\R{{{}}}\n", r.1, r.2, r.3);
            let analysis = cut(&arm, |l| l.choices = 0);
            let got = crate::support::last_body(&analysis, "R");
            (got.trim() == r.4 || got.is_empty()).then(|| format!("{got:?}"))
        },
    );
    let gap =
        |head: &str, arm: &str| {
            let analysis = cut(&format!("{head}\\ifnum\\pdfuniformdeviate2=0 {arm}\\fi\n"), |l| l.choices = 0);
            analysis.facts.diagnostics.iter().any(|d| {
                d.code == Code::JoinedCodeMayDefine && d.severity == satex::analysis::facts::Severity::Unsupported
            })
        };
    let takes = "\\def\\a#1#2{\\def\\b{#1}}";
    for (head, arm) in [("", "\\errmessage{no}"), ("", "\\undefinedinarm"), (takes, "\\a{x}y\\undefinedinarm")] {
        assert!(gap(head, arm), "{arm} raises an error");
    }
    // Data a call reads runs nothing: pgfmath's `\pgfmath@@@` made every parse of an unknown number a gap.
    let marked = "\\def\\a{\\b}\\def\\b#1\\mark{}";
    for (head, arm) in [("", "\\def\\f{\\late}"), ("", marked), (takes, "\\a{x}\\late"), (marked, "\\a x\\mark")] {
        assert!(!gap(head, arm), "{arm} may raise nothing");
    }
}

/// expl3's `\tl_analysis` walks unknown text up to a mark, each round reading on or ending. Cut at its bound, the walk
/// left the mark's own ending to run alone: it read past the document's text as its argument and the state after it
/// was lost, until the line reached its step budget. One last round reads up to the mark, so the line ends as in TeX.
#[test]
fn a_walk_over_unknown_text_leaves_no_ending_behind() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\ExplSyntaxOn\n\\cs_new_protected:Npn \\m_walk:n #1\n\
         { \\tl_analysis_map_inline:nn {#1} { \\tl_set:Nn \\l_tmpa_tl {##2} } }\n\
         \\exp_args:Ne \\m_walk:n { \\tex_filemoddate:D { \\jobname .tex } }\n\\ExplSyntaxOff\n\
         \\begin{document}\\def\\behind{}x\\end{document}\n";
    let mut cfg = crate::support::config();
    cfg.clock = satex::project::config::Clock::Unknown;
    let analysis = Machine::analyze(source, None, &cfg);
    let bad: Vec<String> = all(&analysis)
        .into_iter()
        .filter(|d| ["limit-reached", "line-budget-cut", "runaway-argument"].iter().any(|c| d.starts_with(c)))
        .collect();
    assert!(bad.is_empty(), "{bad:#?}");
    assert!(crate::support::defined(&analysis, "behind"));
}
