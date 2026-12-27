//! PDF tagging: what `\DocumentMetadata` set up, read from the run (`satex::analysis::tagging`),
//! and the lints that compare it with what a tagged PDF needs.

use satex::analysis::facts::Code;
use satex::analysis::machine::Analysis;
use satex::analysis::tagging::{self, Val};

/// `source` as `main.tex` of a directory of its own, so that fixes have a file to edit.
fn analyze(source: &str) -> Analysis {
    analyze_in(None, source)
}

/// [`analyze`] under `engine`, `None` for the default.
fn analyze_in(engine: Option<satex::project::config::Engine>, source: &str) -> Analysis {
    let dir = crate::support::tmp_root().join(format!("tagging-{:x}", fxhash(source)));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.png"), PNG).unwrap();
    let main = dir.join("main.tex");
    std::fs::write(&main, source).unwrap();
    let cfg = satex::project::config::Config {
        engine: engine.or(crate::support::config().engine),
        ..crate::support::config()
    };
    satex::analysis::machine::Machine::analyze(source, Some(&main), &cfg)
}

/// A name per source, so tests running at once keep apart.
fn fxhash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// The messages of the lint `code` on `analysis`.
fn found(analysis: &Analysis, code: &str) -> Vec<String> {
    satex::linter::lint(analysis)
        .iter()
        .filter(|f| f.get("code").is_some_and(|c| c == code))
        .map(|f| f.get("message").and_then(|m| m.as_str()).unwrap_or_default().to_string())
        .collect()
}

/// The replacement texts of the lint `code`'s fixes.
fn fixes(analysis: &Analysis, code: &str) -> Vec<String> {
    satex::linter::lint(analysis)
        .iter()
        .filter(|f| f.get("code").is_some_and(|c| c == code))
        .flat_map(|f| f.get("edits").and_then(|e| e.as_array()).cloned().unwrap_or_default())
        .map(|e| e["replacement"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// A body as documents have one: text and a figure with alt text. (A one-word body ends joined
/// under tagging, where title and language are unknown.)
const BODY: &str = "Text about ducks.\n\n\\includegraphics[alt={A duck}]{a}";

fn metadata(options: &str, preamble: &str, body: &str) -> String {
    format!(
        "\\DocumentMetadata{{{options}}}\n\\documentclass{{article}}\n{preamble}\\begin{{document}}\n{body}\n\\end{{document}}\n"
    )
}

/// Facts from the properties `\DocumentMetadata` records, read by `\GetDocumentProperties` at the
/// run's end: tagging, the standard (UA's part from `{2}{2024}`), language, the PDF version the
/// standard forces, and an empty title. The status comes from the installation's
/// `latex-tagging-status.ltx`, run as TeX.
#[test]
fn the_run_says_what_tagging_it_set_up() {
    if !crate::support::tagging_installed() {
        return;
    }
    let a = analyze(&metadata("lang=de-DE,pdfstandard=ua-2,tagging=on", "", "x"));
    let t = tagging::of(&a).expect("tagging facts");
    assert_eq!(t.active(), Some(true), "{:?}", t.tagging);
    assert_eq!(t.standards, ["UA-2"]);
    assert_eq!(t.lang, Val::Text("de-DE".into()));
    assert_eq!(t.lang_set, Val::Text("de-DE".into()));
    assert_eq!(t.pdfversion, Val::Text("2.0".into()));
    // No `\title`: never a title. Unknown where the run joins at `\end{document}` under tagging
    // (~/satex-learnings.md 2026-11-16).
    assert!(matches!(t.title, Val::Empty | Val::Unknown), "{:?}", t.title);
    let class = t.statuses.iter().find(|s| s.file == "article.cls").expect("article.cls in the status list");
    assert_eq!(class.meaning(), "compatible");
    // the tagging code's own files (code 8) are no packages to judge
    assert!(t.statuses.iter().all(|s| !s.file.starts_with("tagpdf")), "{:?}", t.statuses);
}

/// Without `\DocumentMetadata` there are no tagging facts and no tagging findings.
#[test]
fn without_document_metadata_there_is_nothing_to_tag() {
    if !crate::support::installed() {
        return;
    }
    let a = analyze("\\documentclass{article}\n\\usepackage{listings}\n\\begin{document}\nx\n\\end{document}\n");
    assert!(tagging::of(&a).is_none());
    assert_eq!(found(&a, "tagging-incompatible-package"), Vec::<String>::new());
}

/// `\DocumentMetadata{}` enables pdfmanagement, not tagging: a package marked incompatible breaks nothing.
#[test]
fn metadata_without_tagging_is_inactive() {
    if !crate::support::tagging_installed() {
        return;
    }
    let a = analyze(&metadata("", "\\usepackage{listings}\n", "x"));
    let t = tagging::of(&a).expect("tagging facts");
    assert_eq!(t.tagging, Val::Text("inactive".into()));
    assert_eq!(found(&a, "tagging-incompatible-package"), Vec::<String>::new());
}

/// `phase-I` to `phase-III` load nothing in LaTeX from 2025-11-01 on: they are reported, and the
/// fix writes `tagging=on`. Which values load nothing is asked of the run. Bug pinned: satex said
/// nothing of the deprecated key.
#[test]
fn an_old_testphase_is_reported_and_rewritten() {
    if !crate::support::tagging_installed() {
        return;
    }
    let say = |options: &str| {
        let a = analyze(&metadata(options, "", "x"));
        (found(&a, "tagging-testphase"), fixes(&a, "tagging-testphase"))
    };
    let (said, fixed) = say("lang=en,testphase=phase-III");
    if said.is_empty() {
        // an older LaTeX, where the phase still loads its modules
        let a = analyze(&metadata("testphase=phase-III", "", "x"));
        let asked = tagging::idle_phases(&a, &["phase-III"]);
        assert_eq!(asked, [false]);
        return;
    }
    assert!(said.len() == 1 && said[0].contains("`phase-III` loads nothing"), "{said:?}");
    assert_eq!(fixed, ["tagging=on"]);
    let (said, fixed) = say("testphase = {phase-II, tikz}, lang=en");
    assert!(said.len() == 1 && said[0].contains("`phase-II` loads") && !said[0].contains("tikz"), "{said:?}");
    assert_eq!(fixed, ["tagging=on, testphase={tikz}"]);
    // `tagging` set beside it: said, not edited
    let (said, fixed) = say("testphase={phase-I,phase-II},tagging=off,lang=en");
    assert!(said.len() == 1 && said[0].contains("`phase-I`, `phase-II` load nothing"), "{said:?}");
    assert!(fixed.is_empty(), "{fixed:?}");
    // nothing to say where the key is not there, or names a module that loads
    assert!(say("lang=en,tagging=on").0.is_empty());
    assert!(say("lang=en,testphase=tikz").0.is_empty());
}

/// With tagging on, a package the status list marks *currently incompatible* (listings) is
/// reported where the document loads it; one marked compatible (graphicx) is not.
#[test]
fn an_incompatible_package_is_reported_from_the_status_list() {
    if !crate::support::tagging_installed() {
        return;
    }
    let a = analyze(&metadata("lang=en,tagging=on", "\\usepackage{graphicx}\n\\usepackage{listings}\n", "x"));
    let msgs = found(&a, "tagging-incompatible-package");
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    assert!(msgs[0].contains("`listings.sty` is currently incompatible"), "{msgs:?}");
}

/// PDF/UA needs `dc:title`. Under tagging, latex-lab copies `\title` into `hyperref/pdftitle` at
/// the last page, so `\title{Hello}` alone gives the title: no finding. Without `\title` there is
/// one finding. Red while every tagged run faulted at `\end{document}` (`\the` of an unknown
/// object number printed nothing), joining the end.
#[test]
fn pdfua_without_any_title_is_reported() {
    if !crate::support::tagging_installed() {
        return;
    }
    let titled =
        analyze(&metadata("lang=en,pdfstandard=ua-2,tagging=on", "\\usepackage{graphicx}\n\\title{Hello}\n", BODY));
    assert_eq!(tagging::of(&titled).expect("tagging facts").title, Val::Text("Hello".into()));
    assert_eq!(found(&titled, "pdfua-without-title"), Vec::<String>::new());
    let a = analyze(&metadata("lang=en,pdfstandard=ua-2,tagging=on", "\\usepackage{graphicx}\n", BODY));
    assert_eq!(found(&a, "pdfua-without-title").len(), 1);
    // no formula: no MathML to miss
    assert_eq!(found(&a, "tagged-math-without-mathml"), Vec::<String>::new());
}

/// A title written as `\title[pdftitle=…]` is no finding. The MathML rule needs a formula the run
/// set: a math module's search for its file alone once fired on a document without math. `$x$`
/// under pdfLaTeX without `main-mathml.html` fires.
#[test]
fn a_pdf_title_is_no_finding_and_a_formula_wants_mathml() {
    if !crate::support::tagging_installed() {
        return;
    }
    let a = analyze(&metadata(
        "lang=en,pdfstandard=ua-2,tagging=on",
        "\\usepackage{graphicx}\n\\title[pdftitle={Hello}]{Hello}\n",
        &format!("{BODY} $x$"),
    ));
    assert_eq!(found(&a, "pdfua-without-title"), Vec::<String>::new());
    assert_eq!(found(&a, "tagged-math-without-mathml").len(), 1);
}

/// Without `lang=`, LaTeX guesses the language at `\begin{document}` (`en` without babel). The
/// rule tells the guess from a written key by that state. Its fix writes the guess, which leaves
/// the PDF as is.
#[test]
fn a_guessed_language_is_reported_and_written() {
    if !crate::support::tagging_installed() {
        return;
    }
    let a = analyze(&metadata("tagging=on", "\\usepackage{graphicx}\n", BODY));
    let t = tagging::of(&a).expect("tagging facts");
    assert_eq!(t.lang_set, Val::Empty);
    assert_eq!(found(&a, "tagging-without-language").len(), 1);
    // written after the key the call has
    assert_eq!(fixes(&a, "tagging-without-language"), [", lang=en"]);
}

/// A later `\DocumentMetadata` sets the language, as a class does via a `begindocument` hook.
/// Pins the rule to the first call alone.
#[test]
fn a_language_set_by_a_later_call_is_no_finding() {
    if !crate::support::tagging_installed() {
        return;
    }
    let hook = "\\AddToHook{begindocument}{\\DocumentMetadata{lang=de}}\n";
    let a = analyze(&metadata("tagging=on", hook, "x"));
    assert_eq!(found(&a, "tagging-without-language"), Vec::<String>::new());
}

/// `\DocumentMetadata` loads its code first, so `float` after it is the only order. Pins the
/// advice to load `float` first.
#[test]
fn what_the_metadata_loads_has_no_order_to_choose() {
    if !crate::support::tagging_installed() || !crate::support::installed_file_has("float.sty", "") {
        return;
    }
    let body = "\\begin{figure}[H]\\caption{x}\\end{figure}";
    let a = analyze(&metadata("tagging=on,lang=en", "\\usepackage{float}\n", body));
    assert_eq!(found(&a, "package-load-order"), Vec::<String>::new());
}

/// `\DocumentMetadata` after `\documentclass` is an error that leaves tagging off. A second call
/// after a first one before the class is allowed (the first redefines it to set keys), so it is
/// no finding.
#[test]
fn metadata_after_the_class_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let a =
        analyze("\\documentclass{article}\n\\DocumentMetadata{tagging=on}\n\\begin{document}\nx\n\\end{document}\n");
    assert_eq!(found(&a, "metadata-after-class").len(), 1);
    // a second call after a first one before the class only sets keys
    let a = analyze(
        "\\DocumentMetadata{}\n\\documentclass{article}\n\\DocumentMetadata{lang=en}\n\\begin{document}\nx\n\\end{document}\n",
    );
    assert_eq!(found(&a, "metadata-after-class"), Vec::<String>::new());
}

/// With tagging on, `\includegraphics` without `alt`, `artifact` or `actualtext` is reported, also
/// when a macro supplies the options: the run knows its keys, the source text did not.
#[test]
fn a_graphic_without_alternative_text_is_reported() {
    if !crate::support::tagging_installed() {
        return;
    }
    let body = "\\includegraphics[width=1cm]{a}\n\\includegraphics[alt={A dot}]{a}\n\\includegraphics[artifact]{a}\n\\def\\opts{width=1cm}\\expandafter\\includegraphics\\expandafter[\\opts]{a}";
    let a = analyze(&metadata("lang=en,tagging=on", "\\usepackage{graphicx}\n", body));
    let msgs = found(&a, "graphic-without-alt");
    assert_eq!(msgs.len(), 2, "{msgs:?}");
}

/// A 1×1 PNG: a figure the graphics driver reads the size of.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49,
    0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00,
    0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// `\newcount` with a counter known only as an interval (paths allocated different numbers, as
/// tagpdf's loading leaves) names a register whose `\meaning` prints that interval as typed digits.
/// supp-pdf strips that meaning a character at a time (`\ifnum10<9#1`) until the number, then
/// compares it with 20: `9` followed by an interval digit is an interval too, so both tests decide.
/// Before, the loop never decided, and every tagged document with graphicx stalled at
/// `\begin{document}`.
#[test]
fn an_allocated_register_of_an_interval_number_decides_supp_pdfs_loop() {
    if !crate::support::installed() {
        return;
    }
    let a = crate::support::analyze_latex(
        "\\documentclass{article}\n\\ifnum\\pdfuniformdeviate 2=0 \\global\\count10=300 \\else \\global\\count10=310 \\fi\n\\def\\strip#1{\\ifnum10<9#1 #1\\else\\expandafter\\strip\\fi}\n\\newcount\\foo\n\\edef\\y{\\meaning\\foo}\n\\edef\\z{\\ifnum\\expandafter\\strip\\meaning\\foo>20 big\\else small\\fi}\n\\begin{document}\n\\end{document}\n",
    );
    let y = crate::support::body(&a, "y");
    assert!(y.contains("301..311"), "{y}");
    assert_eq!(crate::support::body(&a, "z"), "big");
}

/// A register allocated while its counter is an interval is one of the registers in that interval,
/// so it holds what they hold: zero when none was written, a candidate's own value when one was.
/// tagpdf's `\l__tag_loglevel_int` is such a register. Before, every
/// `\int_compare:nNnT {\l__tag_loglevel_int} > {2}` forked into tagpdf's debug code (the `mc-used`
/// intarray), and a tagged `\maketitle` or tabular ran 8 paths to the end (300 s).
#[test]
fn a_register_of_an_interval_number_holds_what_its_candidates_hold() {
    if !crate::support::installed() {
        return;
    }
    let a = crate::support::analyze_latex(
        "\\documentclass{article}\n\\ifnum\\pdfuniformdeviate 2=0 \\global\\count10=300 \\else \\global\\count10=310 \\fi\n\\newcount\\foo\n\\edef\\y{\\ifnum\\foo>2 big\\else small\\fi}\n\\newcount\\baz\n\\baz=4\n\\edef\\z{\\the\\baz}\n\\global\\count306=7\n\\newcount\\qux\n\\edef\\v{\\ifnum\\qux>2 big\\else small\\fi}\n\\begin{document}\n\\end{document}\n",
    );
    assert_eq!(crate::support::body(&a, "y"), "small");
    assert_eq!(crate::support::body(&a, "z"), "4");
    // a candidate that holds 7 makes the test undecided
    assert_ne!(crate::support::body(&a, "v"), "small");
}

/// The body after a tagged `\maketitle` is followed on one path. The title's code reads tagpdf's
/// log level, a register allocated while `\count10` was an interval. Read as any number, it forked
/// into tagpdf's debug code, and up to 40 paths ran on (300 s, body unread).
#[test]
fn the_body_after_a_tagged_title_is_followed() {
    if !crate::support::installed() {
        return;
    }
    // The first run peaks while loading tagpdf (14 paths at its random ids). Warm the cache, then
    // compare two warm runs.
    let untitled_source = metadata("lang=en-US,tagging=on", "\\title{Ducks}\n", "\\gdef\\after{reached}\nText.");
    analyze(&untitled_source);
    let a =
        analyze(&metadata("lang=en-US,tagging=on", "\\title{Ducks}\n", "\\maketitle\n\\gdef\\after{reached}\nText."));
    assert_eq!(crate::support::body(&a, "after"), "reached");
    let untitled = analyze(&untitled_source);
    // the title's tabular may fork a little (4 paths against 2 on the CLI); the bug ran 40
    const TITLE_PATHS: usize = 4;
    assert!(
        a.peak_paths <= untitled.peak_paths + TITLE_PATHS,
        "{} paths, {} without the title",
        a.peak_paths,
        untitled.peak_paths
    );
    assert!(found(&a, "missing-end").is_empty());
}

/// `\fp_eval:n` over a position read back from the aux (unknown digits), as latex-lab's tagged
/// graphic computes its BBox. Bug pinned: l3fp inspected the unknown digits one by one and forked
/// 92k times (37 s for two sums); a tagged `\includegraphics` hit the time limit.
#[test]
fn an_fp_sum_over_an_unknown_position_stays_on_few_paths() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\ExplSyntaxOn\n\\tl_gset:Ne \\x {\\dim_to_decimal_in_bp:n {\\the\\pdflastxpos sp}}\n\\tl_gset:Ne \\y {\\fp_eval:n {\\x + 10}}\n\\tl_gset:Ne \\z {\\fp_eval:n {\\y + \\x}}\n\\ExplSyntaxOff\n\\gdef\\after{reached}\n\\end{document}\n";
    // A fresh cache's first run peaks while it loads the packages: only the body counts.
    let cfg = crate::support::unknown_positions(crate::support::config());
    satex::analysis::machine::Machine::analyze(source, None, &cfg);
    let a = satex::analysis::machine::Machine::analyze(source, None, &cfg);
    assert_eq!(crate::support::body(&a, "after"), "reached");
    // The bug forked per digit: 112.6k forks. A scan out of choices now ends as one unknown, so its
    // arms stay a handful.
    const FEW_FORKS: u64 = 1_000;
    assert!(a.forks <= FEW_FORKS, "{} forks", a.forks);
}

/// The smallest form of the root above: an unknown integer position, no decimals. The cache is
/// warmed first, as in the sum above. Bug pinned: `part_digits` keeps unbounded typed digits as one
/// token, so each char test in l3fp is undecided again per arm (67.7k forks, 18 s). Splitting them
/// fixes this but breaks the pgfmath canaries (fp-work.patch).
#[test]
fn an_fp_eval_of_an_unknown_integer_stays_on_few_paths() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\ExplSyntaxOn\\tl_gset:Ne\\x{\\int_use:N\\pdflastxpos}\\tl_gset:Ne\\y{\\fp_eval:n{\\x}}\\ExplSyntaxOff\n\\gdef\\after{reached}\n\\end{document}\n";
    let cfg = crate::support::unknown_positions(crate::support::config());
    satex::analysis::machine::Machine::analyze(source, None, &cfg);
    let a = satex::analysis::machine::Machine::analyze(source, None, &cfg);
    // one scan of the unknown integer: a handful of arms, never one per digit
    const FEW_FORKS: u64 = 100;
    assert!(a.forks <= FEW_FORKS, "{} forks", a.forks);
    assert_eq!(crate::support::body(&a, "after"), "reached");
}

/// The integer form above, held to the bound its sign split reaches. l3fp reads the first character
/// of `\x` (`9 < 1\token_to_str:N #2`, `\if:w 0`, `` `#2 ``), so a token of unknown sign forked per
/// test (7.6k forks). A read now parts it into `-` and its magnitude (1 or more), `0`, or digits
/// starting 1 to 9 (`\int_value:w 1 #1` then takes the sign off again). What still forks is the length inside l3fp's 4-digit blocks
/// (`\__fp_parse_pack_leading:NNNNNww`), which the target above wants gone too.
#[test]
fn an_fp_eval_of_an_unknown_integer_forks_only_on_its_length() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\ExplSyntaxOn\\tl_gset:Ne\\x{\\int_use:N\\pdflastxpos}\\tl_gset:Ne\\y{\\fp_eval:n{\\x}}\\ExplSyntaxOff\n\\gdef\\after{reached}\n\\end{document}\n";
    let cfg = crate::support::unknown_positions(crate::support::config());
    satex::analysis::machine::Machine::analyze(source, None, &cfg);
    let a = satex::analysis::machine::Machine::analyze(source, None, &cfg);
    assert_eq!(crate::support::body(&a, "after"), "reached");
    // sign arms, then length arms per block: 1.2k today
    const SIGN_THEN_LENGTH_FORKS: u64 = 1_300;
    assert!(a.forks <= SIGN_THEN_LENGTH_FORKS, "{} forks", a.forks);
}

/// `\fp_eval:n` of a random quotient set in the text. l3fp runs the whole computation inside one
/// `\romannumeral`, here on unknown digits, and every nested number scan parts within its own budget. Past `limits.scan_forks` choices, the expansion around
/// the outermost number scan is cut and the run reads on. Bug pinned: 1.68M forks and 1154 s for
/// this line. A cut of the number scan alone left one unknown token to l3fp's dispatch, whose
/// runaways refuted every path: the rest of the document went unread.
#[test]
fn an_fp_eval_of_a_random_quotient_ends_as_unknown_text() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\ExplSyntaxOn\n\\fp_eval:n { round ( \\pdfuniformdeviate 300 / 7 ) }\n\\ExplSyntaxOff\n\\gdef\\after{reached}\n\\end{document}\n";
    crate::support::analyze_latex(source);
    let a = crate::support::analyze_latex(source);
    assert_eq!(crate::support::body(&a, "after"), "reached");
    // the cut scan, then what dispatches on its unknown text: a few budgets, never thousands
    let few = 4 * u64::from(satex::project::config::Config::default().limits.scan_forks);
    assert!(a.forks <= few, "{} forks", a.forks);
    assert!(found(&a, "raised-error").is_empty(), "{:?}", found(&a, "raised-error"));
    assert!(!a.facts.diagnostics.iter().any(|d| d.code == Code::AnalysisEndedEarly), "every path was dropped");
}

/// Soundness of the same document: `\fp_eval:n` of an unknown integer gives its digits (up to ten,
/// perhaps a sign), so `\y` must end with a text covering them. Bug pinned: past the site's fork
/// budget, a widened `\if` skipped arms that read the input after them, so `\y` ended as one unknown
/// character, one unknown letter, or `\ExplSyntaxOff` from behind the brace: no text of several
/// digits, and one arm read past the body.
#[test]
fn an_fp_eval_of_an_unknown_integer_covers_its_digits() {
    // expl3 without e-type variants (TeX Live 2022) has no `\tl_gset:Ne`.
    if !crate::support::installed_file_has("expl3-code.tex", "\\cs_gset_nopar:Npe") {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\ExplSyntaxOn\\tl_gset:Ne\\x{\\int_use:N\\pdflastxpos}\\tl_gset:Ne\\y{\\fp_eval:n{\\x}}\\ExplSyntaxOff\n\\gdef\\after{reached}\n\\end{document}\n";
    let cfg = crate::support::unknown_positions(crate::support::config());
    let a = satex::analysis::machine::Machine::analyze(source, None, &cfg);
    let y = a.interner.lookup("y").and_then(|sym| a.env.slot(sym)).expect("\\y is defined");
    let texts: Vec<_> = match &y.may {
        Some(may) => may.iter().filter_map(|m| m.as_macro()).map(|m| m.replacement_text.rc()).collect(),
        None => y.meaning.as_macro().map(|m| m.replacement_text.rc()).into_iter().collect(),
    };
    let spelled: Vec<String> = texts.iter().map(|t| satex::engine::tex::detokenize(t, &a.interner)).collect();
    assert!(!spelled.iter().any(|t| t.contains("ExplSyntaxOff")), "an arm read past the body: {spelled:?}");
    // a text of one character token covers no number of two digits
    let one_char = |t: &[satex::engine::tex::Token]| matches!(t, [c] if c.cs().is_none());
    assert!(!texts.iter().all(|t| one_char(t)), "no text covers several digits: {spelled:?}");
}

/// LuaLaTeX makes MathML only through luamml, which latex-lab loads with unicode-math
/// (`latex-lab-math.ltx`, else the warning `unicode-math-missing`). Without it the formulas get no
/// MathML, as under pdfLaTeX: one finding. With unicode-math luamml writes
/// `main-luamml-mathml.html`, which the next run reads: no finding. Before, the rule asked for
/// pdfLaTeX and missed the first case.
#[test]
fn lualatex_without_unicode_math_writes_no_mathml() {
    if !crate::support::installed() {
        return;
    }
    let lua = Some(satex::project::config::Engine::LuaTeX);
    let doc = |pre: &str| {
        metadata(
            "lang=en,pdfstandard=ua-2,tagging=on",
            &format!("\\usepackage{{graphicx}}\n{pre}\\title{{Hello}}\n"),
            &format!("{BODY} $x$"),
        )
    };
    let plain = analyze_in(lua, &doc(""));
    assert_eq!(found(&plain, "tagged-math-without-mathml").len(), 1);
    let unicode = analyze_in(lua, &doc("\\usepackage{unicode-math}\n"));
    assert_eq!(found(&unicode, "tagged-math-without-mathml"), Vec::<String>::new());
}

/// latex-lab keeps one mode per graphic, the last mode key winning, and warns `alt-text-missing` in
/// mode `alt` (the default, and `tag=⟨struct⟩`) when `alt` is empty. lualatex warns for the first
/// three below and not the rest (TeX Live 2026). Before, any key named `alt` or `tag` counted as alt
/// text, so `alt={}`, `tag=Figure` and `artifact,alt=` were missed. Also pinned: pdftex.def loads a
/// file once (`\pdfximage`) and places it again by `\pdfrefximage`, and only the load was an
/// occurrence, so every later include of `a` was never checked.
#[test]
fn a_graphic_is_tagged_by_its_last_mode_key() {
    if !crate::support::tagging_installed() {
        return;
    }
    let warned = ["alt={}", "tag=Figure", "artifact,alt="];
    let quiet = [
        "tagging-setup={artifact}",
        "alt=x,tag=Figure",
        "tag=false",
        "tag=artifact",
        "alt=x,tagging-setup={tag=Figure}",
    ];
    let body: String = warned.iter().chain(&quiet).map(|o| format!("\\includegraphics[{o}]{{a}}\n")).collect();
    let a = analyze(&metadata("lang=en,tagging=on", "\\usepackage{graphicx}\n", &body));
    let msgs = found(&a, "graphic-without-alt");
    assert_eq!(msgs.len(), warned.len(), "{msgs:?}");
}

/// A tagged `\includegraphics` raises no certain error at `\end{document}`: TeX runs it cleanly.
/// The output routine maps tagpdf's MC mark (`\tex_splitfirstmarks:D`, a clist like `e+,3,6`) with
/// `\clist_map_function:nN`. `\__clist_trim_next:w` ended its `,`-delimited argument in that token
/// but kept the comma. The next scan split the same text at its comma, `\__seq_wrap_item:n` met the
/// group's `}`, and satex reported C013 and C007 as certain. `clip` skips latex-lab's BBox trim fp
/// and its forks.
#[test]
fn a_tagged_graphic_raises_no_error_at_the_end() {
    if !crate::support::kernel_has("\\DocumentMetadata") {
        return;
    }
    let source =
        metadata("testphase=latest,lang=en", "\\usepackage{graphicx}\n", "Text.\n\\includegraphics[clip,width=1cm]{a}");
    let a = analyze(&source);
    let certain: Vec<_> = satex::linter::lint(&a)
        .into_iter()
        .filter(|f| f.get("severity").and_then(|s| s.as_str()) == Some("error"))
        .map(|f| format!("{:?} {:?}", f.get("code"), f.get("message")))
        .collect();
    assert!(certain.is_empty(), "{certain:#?}");
}

/// The marks of a page with a heading are several texts to satex. tagpdf's output routine walks them as a comma list
/// (`\seq_set_from_clist:Nn`). Bug pinned: two scans in a row were taken to end in the same text, so satex reported
/// "Argument of \__seq_wrap_item:n has an extra }", which pdflatex does not.
#[test]
fn the_marks_of_a_tagged_page_are_walked_without_an_error() {
    if !crate::support::tagging_installed() {
        return;
    }
    let a = analyze(&metadata("lang=en,tagging=on", "", "\\section{Counts} Text"));
    let errors = ["extra-right-brace", "runaway-argument", "limit-reached"];
    let bad: Vec<_> =
        a.facts.diagnostics.iter().filter(|d| errors.contains(&d.code.as_str())).map(|d| d.message.as_str()).collect();
    assert!(bad.is_empty(), "{bad:?}");
}

/// `\DocumentMetadata` leaves the count of allocated registers open: a driver file allocates more on one path. Bug
/// pinned: a write to a copy of a new register (`\let\c@pgfmath@counta\c@pgf@counta`) reached every register, so
/// `\m@ne` was unknown from there on and a small `tikzpicture` never ended. pgf's core is read within the steps, with
/// no stream number lost.
#[test]
fn registers_allocated_after_document_metadata_are_told_apart() {
    if !crate::support::tagging_installed() || !crate::support::installed_file_has("pgfcore.sty", "") {
        return;
    }
    let body = "\\newcount\\first\\let\\second\\first\\second=5 \\edef\\minus{\\the\\csname m@ne\\endcsname}x";
    let a = analyze(&metadata("", "", body));
    assert_eq!(crate::support::last_body(&a, "minus"), "-1");
    let a = analyze(&metadata("", "\\usepackage{pgfcore}\n", "x"));
    let bad = ["unknown-write-stream", "limit-reached"];
    let bad: Vec<_> =
        a.facts.diagnostics.iter().filter(|d| bad.contains(&d.code.as_str())).map(|d| &d.message).collect();
    assert!(bad.is_empty(), "{bad:?}");
}

/// A tagged here-figure, then a list. The l3 code tagging them meets unknown text, and on an
/// approximated path an expandable error's `\???` scan runs off (a runaway). Bug pinned: that path
/// read past `\end{document}` and gave `missing-end` as a certain error, though pdflatex ends the
/// document. An end reached only through approximation is the analysis' end: nothing is reported.
#[test]
fn an_approximated_tagged_float_is_no_missing_end() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\begin{figure}[h]\n\\end{figure}\n\\begin{itemize}\\item one \\item two\\end{itemize}";
    let a = analyze(&metadata("lang=en,pdfversion=2.0,pdfstandard=ua-2,testphase={phase-III}", "", body));
    let bad: Vec<_> =
        satex::linter::lint(&a).into_iter().filter(|f| f.get("code").is_some_and(|c| c == "missing-end")).collect();
    assert!(bad.is_empty(), "{bad:?}");
}

/// `tagging=on` declares tagging, but a later `\tagpdfsetup` switches it off: pdflatex prints
/// `\tag_if_active:TF` as false and writes no structure tree. Bug pinned: satex read only the
/// declaration, called the document tagged, and reported listings as incompatible with a tagging
/// that never runs.
#[test]
fn the_tagging_code_says_whether_it_tags() {
    if !crate::support::tagging_installed() {
        return;
    }
    let off = "\\usepackage{listings}\n\\tagpdfsetup{activate/all=false}\n";
    let a = analyze(&metadata("lang=en,tagging=on", off, "x"));
    let t = tagging::of(&a).expect("tagging facts");
    assert_eq!(t.tagging, Val::Text("active".into()));
    assert_eq!(t.running, Val::Text("0".into()));
    assert_eq!(t.active(), Some(false));
    assert_eq!(found(&a, "tagging-incompatible-package"), Vec::<String>::new());
    let on = analyze(&metadata("lang=en,tagging=on", "", BODY));
    let t = tagging::of(&on).expect("tagging facts");
    assert_eq!(t.running, Val::Text("1".into()));
    assert_eq!(t.active(), Some(true));
}

/// Four graphics without `alt`: one under `\SuspendTagging`, one tagged, one in a group after
/// `\tag_stop:`, one an artifact. pdflatex warns `alt-text-missing` once, for the second. Bug pinned:
/// the rule read the keys from the source and ignored the tagging state at each graphic, so it
/// reported three. It now reports where the run raised latex-lab's warning. The marked content
/// agrees: one `Figure` sequence.
#[test]
fn a_graphic_set_while_tagging_is_suspended_is_no_finding() {
    if !crate::support::tagging_installed() {
        return;
    }
    let body = "Text one\n\\SuspendTagging{x}%\n\\includegraphics{a}%\n\\ResumeTagging{x}%\n\\includegraphics{a}%\n\
                {\\ExplSyntaxOn\\tag_stop:\\ExplSyntaxOff\n\\includegraphics{a}}\n\\includegraphics[artifact]{a}\nText two.";
    let a = analyze(&metadata("lang=en,tagging=on", "\\usepackage{graphicx}\n", body));
    let msgs = found(&a, "graphic-without-alt");
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    let t = tagging::of(&a).expect("tagging facts");
    let count = |tag: &str| t.marked.iter().find(|(t, _)| t == tag).map_or(0, |(_, n)| *n);
    assert_eq!(count("Figure"), 1, "{:?}", t.marked);
    assert!(count("Artifact") >= 1, "{:?}", t.marked);
}

/// Whether the installation ships the tagging project's status list (TeX Live 2026 does, 2022 does not).
fn status_list_installed() -> bool {
    crate::support::installed_file_has("latex-tagging-status.ltx", "")
}

/// A package without a status entry (the document's own `mine.sty`) is `unlisted`, not left out:
/// nobody checked it. The tagging code's own files (status 8) are not packages to judge. Before,
/// unlisted files were silently missing.
#[test]
fn an_unlisted_package_is_named_and_the_tagging_code_is_a_module() {
    if !crate::support::tagging_installed() || !status_list_installed() {
        return;
    }
    let source = metadata("lang=en,tagging=on", "\\usepackage{mine}\n", "x");
    let dir = crate::support::tmp_root().join(format!("tagging-{:x}", fxhash(&source)));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("mine.sty"), "\\ProvidesPackage{mine}\n").unwrap();
    let a = analyze(&source);
    let t = tagging::of(&a).expect("tagging facts");
    let mine = t.statuses.iter().find(|s| s.file == "mine.sty").expect("mine.sty has a status");
    assert_eq!((mine.code, mine.meaning()), (None, "unlisted"));
    assert!(!mine.incompatible() && !mine.flagged());
    assert!(t.modules.iter().any(|m| m == "tagpdf.sty"), "{:?}", t.modules);
    assert!(t.statuses.iter().all(|s| !t.modules.contains(&s.file)));
}

/// Without `\DocumentMetadata` there is no tagging state, but packages still have a status: what
/// turning tagging on would meet (listings is incompatible). Before, statuses existed only once
/// tagging was set up. Without a status list (TeX Live 2022) there are no statuses, and no file is
/// called unlisted.
#[test]
fn packages_have_a_status_before_tagging_is_set_up() {
    if !crate::support::installed() {
        return;
    }
    let a = analyze("\\documentclass{article}\n\\usepackage{listings}\n\\begin{document}\ny\n\\end{document}\n");
    assert!(tagging::of(&a).is_none());
    let loaded = tagging::loaded(&a);
    if !status_list_installed() {
        assert!(loaded.is_empty(), "{loaded:?}");
        return;
    }
    let listings = loaded.iter().find(|s| s.file == "listings.sty").expect("listings.sty has a status");
    assert!(listings.incompatible(), "{listings:?}");
    let rows =
        satex::queries::query::run(&a, satex::queries::query::Query::Tagging, &satex::queries::query::Filter::Always);
    assert!(!rows.is_empty() && rows.iter().all(|r| r["kind"] == "status"), "{rows:?}");
}

/// `tests/fixtures/documents/acmart_description`: a class with acmart's `\Description` code and two
/// figures, the first with `\Description`, the second without. `tagged` keeps the
/// `\DocumentMetadata` line. (Real acmart loads too much for a test, so the fixture's `acmart.tex`
/// stands in.)
fn described(tagged: bool) -> Option<Analysis> {
    if !crate::support::tagging_installed() {
        return None;
    }
    let from = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/documents/acmart_description");
    let dir = crate::support::tmp_root().join(format!("tagging-described-{tagged}"));
    std::fs::create_dir_all(&dir).unwrap();
    for f in ["describing.cls", "a.png"] {
        std::fs::copy(from.join(f), dir.join(f)).unwrap();
    }
    let source = std::fs::read_to_string(from.join("main.tex")).unwrap();
    let source = if tagged { source } else { source.lines().skip(1).map(|l| format!("{l}\n")).collect() };
    let main = dir.join("main.tex");
    std::fs::write(&main, &source).unwrap();
    Some(satex::analysis::machine::Machine::analyze(&source, Some(&main), &crate::support::config()))
}

/// acmart's `\Description` takes its text and drops it, so tagging warns for the described graphic
/// too. That finding says the description does not reach the PDF, and its fix writes the text on one
/// line as `alt`. Before, both findings read the same and the fix only said to add `alt`, though the
/// text was in the source.
#[test]
fn an_acmart_description_is_offered_as_alternative_text() {
    let Some(a) = described(true) else { return };
    let msgs = found(&a, "graphic-without-alt");
    assert_eq!(msgs.len(), 2, "{msgs:?}");
    let via = msgs.iter().filter(|m| m.contains("`\\Description` does not reach the tagged PDF"));
    assert_eq!(via.count(), 1, "{msgs:?}");
    assert_eq!(fixes(&a, "graphic-without-alt"), [", alt={A duck swimming on a pond}"]);
}

/// acmart warns `A possible image without description` at the end of a figure without
/// `\Description`, tagged or not. The rule reports that warning once, for the second figure only.
/// Before, no rule said so.
#[test]
fn an_acmart_figure_without_description_is_reported() {
    for tagged in [false, true] {
        let Some(a) = described(tagged) else { return };
        let msgs = found(&a, "figure-without-description");
        assert_eq!(msgs.len(), 1, "tagged {tagged}: {msgs:?}");
    }
}

/// A `\Description` the document defines itself is not acmart's: the finding stays as for any
/// graphic. Pins that the convention reads the class's macro, not any macro of that name.
#[test]
fn a_description_of_the_document_is_not_acmarts() {
    if !crate::support::tagging_installed() {
        return;
    }
    let preamble = "\\usepackage{graphicx}\n\\newcommand\\Description[1]{}\n";
    let body = "\\begin{figure}\\includegraphics{a}\\Description{A dot}\\end{figure}";
    let a = analyze(&metadata("lang=en,tagging=on", preamble, body));
    let msgs = found(&a, "graphic-without-alt");
    assert_eq!(msgs.len(), 1, "{msgs:?}");
    assert!(!msgs[0].contains("Description"), "{msgs:?}");
    assert_eq!(fixes(&a, "graphic-without-alt"), Vec::<String>::new());
}

/// LaTeX (pdfLaTeX and LuaLaTeX, TeX Live 2026) warns `Alternative text for graphic is missing` for
/// `\includegraphics` only, and only under tagging. A `tikzpicture` without `alt` is silently an
/// artifact (its text nodes stay tagged). The rule follows the run, so it reports the tagged graphic
/// and neither of the others. Pins the decision that C057 is no TikZ lint.
#[test]
fn only_a_tagged_graphic_needs_alt_a_tikz_picture_and_untagged_graphic_do_not() {
    if !crate::support::tagging_installed() {
        return;
    }
    let pre = "\\usepackage{graphicx,tikz}\n";
    let pic = "\\begin{tikzpicture}\\draw (0,0)--(1,1);\\end{tikzpicture}";
    let tagged = analyze(&metadata("lang=en,tagging=on", pre, &format!("{pic}\n\\includegraphics{{a}}")));
    assert_eq!(found(&tagged, "graphic-without-alt").len(), 1, "{:?}", found(&tagged, "graphic-without-alt"));
    let plain = analyze(&metadata("lang=en", pre, &format!("{pic}\n\\includegraphics{{a}}")));
    assert_eq!(found(&plain, "graphic-without-alt"), Vec::<String>::new());
}

/// Tagpdf names its namespace by random digits, which are an id, so one draw stands for
/// all and a tagged document's paragraphs stay known. Pins: unknown digits made every structure
/// element holding them unknown, so a second paragraph was read by its end only and the playground's
/// tagging example lost its alt text finding.
#[test]
fn the_random_namespace_of_tagpdf_leaves_the_paragraphs_known() {
    let analysis =
        analyze(&metadata("lang=en, tagging=on", "\\usepackage{graphicx}\n", "One.\n\nTwo.\n\n\\includegraphics{a}"));
    let codes: Vec<_> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&"random-assumed"), "{codes:?}");
    for gap in ["argument-ends-in-unknown", "rest-or-next-argument", "undecided-loop"] {
        assert!(!codes.contains(&gap), "{gap}: {codes:?}");
    }
    assert_eq!(found(&analysis, "graphic-without-alt").len(), 1);
}

/// A number the document draws stays any number of its range: both arms are followed.
#[test]
fn a_random_number_of_the_document_is_any_number() {
    let analysis = analyze(
        "\\documentclass{article}\n\\begin{document}\n\\edef\\x{\\pdfuniformdeviate 10 }\\ifnum\\x<5 \\undefinedlow\\else\\undefinedhigh\\fi\n\\end{document}\n",
    );
    assert!(!analysis.facts.diagnostics.iter().any(|d| d.code == Code::RandomAssumed));
    let said = format!("{:?}", satex::linter::lint(&analysis));
    assert!(said.contains("undefinedlow") && said.contains("undefinedhigh"), "{said}");
}

/// Tagpdf reads its marks as a list, and with a `\ref` to no label their text is unknown. The walk over it
/// was cut in the middle of a test, so the list was stored with a `}` too many. Read back, that `}` ended
/// `\pdfstrcmp`'s text early: the rest was typeset, a paragraph and a group that never closed, and so at every
/// `\par` of `\end{document}` again, to `limits.line_steps`.
#[test]
fn a_ref_to_no_label_leaves_the_marks_of_a_tagged_page_whole() {
    if !crate::support::tagging_installed() {
        return;
    }
    let a = analyze(
        "\\DocumentMetadata{lang=en,tagging=on}\n\\documentclass{article}\n\\begin{document}\n\
         \\ref{l}\\section{a}\n\\end{document}\n",
    );
    let marks = crate::support::last_body(&a, "l__tag_mc_firstmarks_seq");
    assert_eq!(marks.matches('{').count(), marks.matches('}').count(), "{marks}");
    let limits: Vec<&str> =
        a.facts.diagnostics.iter().filter(|d| d.code == Code::LimitReached).map(|d| d.message.as_str()).collect();
    assert!(limits.is_empty(), "{limits:?}");
}

/// A rule must know who says a thing. `\typeout` with latex-lab's or acmart's own words is the author's
/// text, and an empty `alt` is no author's text at all. Fault pinned: the rules looked for the words alone.
#[test]
fn a_message_the_document_types_is_not_the_tagging_codes() {
    if !crate::support::tagging_installed() {
        return;
    }
    let graphicx = "\\usepackage{graphicx}\n";
    let own = "\\newcommand\\say[1]{\\typeout{#1}}\n";
    let lost = "Alternative text for graphic is missing";
    let rows = [
        (format!("\\typeout{{{lost}}}"), 0),
        (format!("\\say{{{lost}}}"), 0),
        (format!("\\edef\\x{{{lost}: `a.png'}}\\typeout{{\\x}}"), 0),
        (format!("\\PackageWarning{{mine}}{{{lost}}}"), 0),
        ("\\includegraphics{a}".into(), 1),
        ("\\includegraphics[alt=]{a}".into(), 1),
        ("\\includegraphics[alt={A duck}]{a}".into(), 0),
        ("\\newcommand\\pic[1]{\\includegraphics{#1}}\\pic{a}".into(), 1),
    ];
    for (body, expected) in rows {
        let a = analyze(&metadata("lang=en,tagging=on", &format!("{graphicx}{own}"), &format!("Ducks.\n\n{body}")));
        assert_eq!(found(&a, "graphic-without-alt").len(), expected, "{body}");
    }
    let a = analyze(
        "\\documentclass{article}\n\\begin{document}\nx\\typeout{A possible image without description}\n\\end{document}\n",
    );
    assert_eq!(found(&a, "figure-without-description"), Vec::<String>::new());
}

/// What counts is the language the PDF names, whichever code wrote it there. Fault pinned: only the `lang`
/// key was read, so a catalog entry of the document's own was missed and an empty key was taken for a language.
#[test]
fn the_language_is_the_one_the_pdf_catalog_names() {
    if !crate::support::tagging_installed() {
        return;
    }
    let catalog = "\\ExplSyntaxOn\\pdfmanagement_add:nnn{Catalog}{Lang}{(de)}\\ExplSyntaxOff\n";
    let rows = [
        ("tagging=on", catalog, 0),
        ("tagging=on", "", 1),
        ("lang=,tagging=on", "", 1),
        ("lang=\\mylang,tagging=on", "", 0),
    ];
    for (options, preamble, expected) in rows {
        let a = analyze(&format!("\\newcommand\\mylang{{de}}\n{}", metadata(options, preamble, "x")));
        assert_eq!(found(&a, "tagging-without-language").len(), expected, "{options} {preamble}");
        if expected == 0 {
            assert_eq!(tagging::of(&a).expect("tagging facts").lang, Val::Text("de".into()), "{options} {preamble}");
        }
    }
}

/// A document that tags on one path only may be tagged, so its faults may be there, and the rule says so.
/// Fault pinned: a state the run could not decide was taken for "not tagged", and every tagging rule was silent.
#[test]
fn a_tagging_state_the_run_cannot_decide_is_said_as_such() {
    if !crate::support::tagging_installed() {
        return;
    }
    let undecided = "\\ifnum\\pdfuniformdeviate2=0 \\def\\state{on}\\else\\def\\state{off}\\fi\n";
    for (state, sure) in [("\\state", None), ("on", Some(true)), ("off", Some(false))] {
        // l3keys expands no choice, so an `\edef` does
        let call = format!("\\edef\\call{{\\noexpand\\DocumentMetadata{{lang=en,tagging={state}}}}}\\call\n");
        let rest = "\\documentclass{article}\n\\usepackage{listings}\n\\begin{document}\nx\n\\end{document}\n";
        let a = analyze(&format!("{undecided}{call}{rest}"));
        let t = tagging::of(&a).expect("tagging facts");
        assert_eq!(t.active(), sure, "{state}: {:?}", t.tagging);
        let said = found(&a, "tagging-incompatible-package");
        assert_eq!(said.is_empty(), sure == Some(false), "{state}: {said:?}");
        assert!(said.iter().all(|m| m.contains("could not decide") == sure.is_none()), "{state}: {said:?}");
    }
}

/// A value known on two paths is one of two values, which is more than nothing. Pinned: the join of
/// [`Val`]: idempotent, commutative, `Unknown` on top, and `Unknown` past the bound.
#[test]
fn the_values_of_a_property_join_to_their_set() {
    let text = |s: &str| Val::Text(s.into());
    let all = [Val::Empty, text("on"), text("off"), text("on").join(text("off"), 4), Val::Unknown];
    for a in &all {
        assert_eq!(a.clone().join(a.clone(), 4), *a);
        assert_eq!(a.clone().join(Val::Unknown, 4), Val::Unknown);
        for b in &all {
            let (ab, ba) = (a.clone().join(b.clone(), 4), b.clone().join(a.clone(), 4));
            assert!(all.iter().all(|v| ab.clone().join(v.clone(), 4) == ba.clone().join(v.clone(), 4)), "{a:?} {b:?}");
        }
    }
    let two = text("on").join(text("off"), 4);
    assert_eq!((two.is("on"), two.is("x"), two.empty()), (None, Some(false), Some(false)));
    assert_eq!((text("on").is("on"), Val::Unknown.is("on"), Val::Empty.empty()), (Some(true), None, Some(true)));
    assert_eq!(two.join(text("draft"), 2), Val::Unknown);
}

/// TeX meets the class first or it does not, whichever file holds either call. Fault pinned: two line
/// numbers of one file were compared.
#[test]
fn metadata_after_a_class_in_another_file_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let (class, call) = ("\\documentclass{article}\n", "\\DocumentMetadata{tagging=on}\n");
    let body = "\\begin{document}\nx\n\\end{document}\n";
    let rows = [
        (format!("\\input{{part}}\n{call}{body}"), class, 1),
        (format!("{class}\\input{{part}}\n{body}"), call, 1),
        (format!("{call}\\input{{part}}\n{body}"), class, 0),
        (format!("\\input{{part}}\n{class}{body}"), call, 0),
    ];
    for (i, (main, part, expected)) in rows.iter().enumerate() {
        let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("metadata-order-{i}")));
        std::fs::write(dir.join("part.tex"), part).unwrap();
        std::fs::write(dir.join("main.tex"), main).unwrap();
        let cfg = crate::support::config();
        let a = satex::analysis::machine::Machine::analyze(main, Some(&dir.join("main.tex")), &cfg);
        assert_eq!(found(&a, "metadata-after-class").len(), *expected, "{main}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// What a screen reader gets is in the PDF, so the run's own structure elements decide, not who made them.
/// Fault pinned: only `\includegraphics` warns, so a figure tagged by hand without a text passed in silence.
#[test]
fn a_figure_tagged_by_hand_needs_a_text() {
    if !crate::support::tagging_installed() {
        return;
    }
    let rows = [
        ("tag=Figure", 1),
        ("tag=\\kind", 1),
        ("tag=Figure,alt={A duck}", 0),
        ("tag=Figure,actualtext={A duck}", 0),
        ("tag=Div", 0),
    ];
    for (keys, expected) in rows {
        let body = format!(
            "Text.\n\n\\tagstructbegin{{{keys}}}\\tagmcbegin{{tag=Figure}}\\rule{{1cm}}{{1cm}}\\tagmcend\\tagstructend\n\nText."
        );
        let a = analyze(&metadata("lang=en,tagging=on", "\\newcommand\\kind{Figure}\n", &body));
        assert_eq!(found(&a, "graphic-without-alt").len(), expected, "{keys}");
    }
}

/// The warning is known by its name in latex-lab, so the words a release gives it do not matter.
#[test]
fn a_reworded_alt_text_warning_is_still_read() {
    if !crate::support::tagging_installed() {
        return;
    }
    let preamble = "\\usepackage{graphicx}\n\\ExplSyntaxOn\n\
                    \\msg_gset:nnn{tag}{alt-text-missing}{No~words~describe~the~graphic.\\\\ It~shows~'#1'.}\n\
                    \\ExplSyntaxOff\n";
    let a = analyze(&metadata("lang=en,tagging=on", preamble, "\\includegraphics{a}"));
    let msgs = found(&a, "graphic-without-alt");
    assert_eq!(msgs.len(), 1, "{msgs:?}");
}
