//! PDF tagging: what `\DocumentMetadata` set up, read from the run (`satex::analysis::tagging`), and the lints that
//! compare it with what a tagged PDF needs.

use satex::analysis::facts::Code;
use satex::analysis::machine::Analysis;
use satex::analysis::tagging::{self, Val};

fn analyze(source: &str) -> Analysis {
    analyze_in(None, source)
}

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

fn fxhash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn found(analysis: &Analysis, code: &str) -> Vec<String> {
    satex::linter::lint(analysis)
        .iter()
        .filter(|f| f.get("code").is_some_and(|c| c == code))
        .map(|f| f.get("message").and_then(|m| m.as_str()).unwrap_or_default().to_string())
        .collect()
}

fn fixes(analysis: &Analysis, code: &str) -> Vec<String> {
    satex::linter::lint(analysis)
        .iter()
        .filter(|f| f.get("code").is_some_and(|c| c == code))
        .flat_map(|f| f.get("edits").and_then(|e| e.as_array()).cloned().unwrap_or_default())
        .map(|e| e["replacement"].as_str().unwrap_or_default().to_string())
        .collect()
}

const BODY: &str = "Text about ducks.\n\n\\includegraphics[alt={A duck}]{a}";

fn metadata(options: &str, preamble: &str, body: &str) -> String {
    format!(
        "\\DocumentMetadata{{{options}}}\n\\documentclass{{article}}\n{preamble}\\begin{{document}}\n{body}\n\\end{{document}}\n"
    )
}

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
    // No `\title`: never a title. Unknown where the run joins at `\end{document}` under tagging.
    assert!(matches!(t.title, Val::Empty | Val::Unknown), "{:?}", t.title);
    let class = t.statuses.iter().find(|s| s.file == "article.cls").expect("article.cls in the status list");
    assert_eq!(class.meaning(), "compatible");
    assert!(t.statuses.iter().all(|s| !s.file.starts_with("tagpdf")), "{:?}", t.statuses);
}

#[test]
fn without_document_metadata_there_is_nothing_to_tag() {
    if !crate::support::installed() {
        return;
    }
    let a = analyze("\\documentclass{article}\n\\usepackage{listings}\n\\begin{document}\nx\n\\end{document}\n");
    assert!(tagging::of(&a).is_none());
    assert_eq!(found(&a, "tagging-incompatible-package"), Vec::<String>::new());
}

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
    let (said, fixed) = say("testphase={phase-I,phase-II},tagging=off,lang=en");
    assert!(said.len() == 1 && said[0].contains("`phase-I`, `phase-II` load nothing"), "{said:?}");
    assert!(fixed.is_empty(), "{fixed:?}");
    assert!(say("lang=en,tagging=on").0.is_empty());
    assert!(say("lang=en,testphase=tikz").0.is_empty());
}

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
    assert_eq!(found(&a, "tagged-math-without-mathml"), Vec::<String>::new());
}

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

#[test]
fn a_guessed_language_is_reported_and_written() {
    if !crate::support::tagging_installed() {
        return;
    }
    let a = analyze(&metadata("tagging=on", "\\usepackage{graphicx}\n", BODY));
    let t = tagging::of(&a).expect("tagging facts");
    assert_eq!(t.lang_set, Val::Empty);
    assert_eq!(found(&a, "tagging-without-language").len(), 1);
    assert_eq!(fixes(&a, "tagging-without-language"), [", lang=en"]);
}

#[test]
fn a_language_set_by_a_later_call_is_no_finding() {
    if !crate::support::tagging_installed() {
        return;
    }
    let hook = "\\AddToHook{begindocument}{\\DocumentMetadata{lang=de}}\n";
    let a = analyze(&metadata("tagging=on", hook, "x"));
    assert_eq!(found(&a, "tagging-without-language"), Vec::<String>::new());
}

#[test]
fn what_the_metadata_loads_has_no_order_to_choose() {
    if !crate::support::tagging_installed() || !crate::support::installed_file_has("float.sty", "") {
        return;
    }
    let body = "\\begin{figure}[H]\\caption{x}\\end{figure}";
    let a = analyze(&metadata("tagging=on,lang=en", "\\usepackage{float}\n", body));
    assert_eq!(found(&a, "package-load-order"), Vec::<String>::new());
}

#[test]
fn metadata_after_the_class_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let a =
        analyze("\\documentclass{article}\n\\DocumentMetadata{tagging=on}\n\\begin{document}\nx\n\\end{document}\n");
    assert_eq!(found(&a, "metadata-after-class").len(), 1);
    let a = analyze(
        "\\DocumentMetadata{}\n\\documentclass{article}\n\\DocumentMetadata{lang=en}\n\\begin{document}\nx\n\\end{document}\n",
    );
    assert_eq!(found(&a, "metadata-after-class"), Vec::<String>::new());
}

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

const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0b, 0x49,
    0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x60, 0x00, 0x02, 0x00, 0x00, 0x05, 0x00, 0x01, 0xe9, 0xfa, 0xdc, 0xd8, 0x00,
    0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// `\newcount` with a counter known only as an interval (paths allocated different numbers, as tagpdf's loading leaves)
/// names a register whose `\meaning` prints that interval as typed digits. supp-pdf strips that meaning a character at
/// a time (`\ifnum10<9#1`) until the number, then compares it with 20: `9` followed by an interval digit is an interval
/// too, so both tests decide.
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

/// A register allocated while its counter is an interval is one of the registers in that interval, so it holds what
/// they hold: zero when none was written, a candidate's own value when one was. tagpdf's `\l__tag_loglevel_int` is such
/// a register.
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
    assert_ne!(crate::support::body(&a, "v"), "small");
}

#[test]
fn the_body_after_a_tagged_title_is_followed() {
    if !crate::support::installed() {
        return;
    }
    // The first run peaks while loading tagpdf, so warm the cache and compare two warm runs.
    let untitled_source = metadata("lang=en-US,tagging=on", "\\title{Ducks}\n", "\\gdef\\after{reached}\nText.");
    analyze(&untitled_source);
    let a =
        analyze(&metadata("lang=en-US,tagging=on", "\\title{Ducks}\n", "\\maketitle\n\\gdef\\after{reached}\nText."));
    assert_eq!(crate::support::body(&a, "after"), "reached");
    let untitled = analyze(&untitled_source);
    const TITLE_PATHS: usize = 4;
    assert!(
        a.peak_paths <= untitled.peak_paths + TITLE_PATHS,
        "{} paths, {} without the title",
        a.peak_paths,
        untitled.peak_paths
    );
    assert!(found(&a, "missing-end").is_empty());
}

#[test]
fn an_fp_sum_over_an_unknown_position_stays_on_few_paths() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\pdfsavepos\n\\ExplSyntaxOn\n\\tl_gset:Ne \\x {\\dim_to_decimal_in_bp:n {\\the\\pdflastxpos sp}}\n\\tl_gset:Ne \\y {\\fp_eval:n {\\x + 10}}\n\\tl_gset:Ne \\z {\\fp_eval:n {\\y + \\x}}\n\\ExplSyntaxOff\n\\gdef\\after{reached}\n\\end{document}\n";
    // A fresh cache's first run peaks while it loads the packages, so only the body counts.
    let cfg = crate::support::unknown_positions(crate::support::config());
    satex::analysis::machine::Machine::analyze(source, None, &cfg);
    let a = satex::analysis::machine::Machine::analyze(source, None, &cfg);
    assert_eq!(crate::support::body(&a, "after"), "reached");
    const FEW_FORKS: u64 = 1_000;
    assert!(a.forks <= FEW_FORKS, "{} forks", a.forks);
}

#[test]
fn an_fp_eval_of_an_unknown_integer_stays_on_few_paths() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\pdfsavepos\n\\ExplSyntaxOn\\tl_gset:Ne\\x{\\int_use:N\\pdflastxpos}\\tl_gset:Ne\\y{\\fp_eval:n{\\x}}\\ExplSyntaxOff\n\\gdef\\after{reached}\n\\end{document}\n";
    let cfg = crate::support::unknown_positions(crate::support::config());
    satex::analysis::machine::Machine::analyze(source, None, &cfg);
    let a = satex::analysis::machine::Machine::analyze(source, None, &cfg);
    const FEW_FORKS: u64 = 100;
    assert!(a.forks <= FEW_FORKS, "{} forks", a.forks);
    assert_eq!(crate::support::body(&a, "after"), "reached");
}

#[test]
fn an_fp_eval_of_an_unknown_integer_forks_only_on_its_length() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\pdfsavepos\n\\ExplSyntaxOn\\tl_gset:Ne\\x{\\int_use:N\\pdflastxpos}\\tl_gset:Ne\\y{\\fp_eval:n{\\x}}\\ExplSyntaxOff\n\\gdef\\after{reached}\n\\end{document}\n";
    let cfg = crate::support::unknown_positions(crate::support::config());
    satex::analysis::machine::Machine::analyze(source, None, &cfg);
    let a = satex::analysis::machine::Machine::analyze(source, None, &cfg);
    assert_eq!(crate::support::body(&a, "after"), "reached");
    const SIGN_THEN_LENGTH_FORKS: u64 = 1_300;
    assert!(a.forks <= SIGN_THEN_LENGTH_FORKS, "{} forks", a.forks);
}

#[test]
fn an_fp_eval_of_a_random_quotient_ends_as_unknown_text() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\ExplSyntaxOn\n\\fp_eval:n { round ( \\pdfuniformdeviate 300 / 7 ) }\n\\ExplSyntaxOff\n\\gdef\\after{reached}\n\\end{document}\n";
    crate::support::analyze_latex(source);
    let a = crate::support::analyze_latex(source);
    assert_eq!(crate::support::body(&a, "after"), "reached");
    let few = 4 * u64::from(satex::project::config::Config::default().limits.scan_forks);
    assert!(a.forks <= few, "{} forks", a.forks);
    assert!(found(&a, "raised-error").is_empty(), "{:?}", found(&a, "raised-error"));
    assert!(!a.facts.diagnostics.iter().any(|d| d.code == Code::AnalysisEndedEarly), "every path was dropped");
}

#[test]
fn an_fp_eval_of_an_unknown_integer_covers_its_digits() {
    // expl3 without e-type variants (TeX Live 2022) has no `\tl_gset:Ne`.
    if !crate::support::installed_file_has("expl3-code.tex", "\\cs_gset_nopar:Npe") {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\pdfsavepos\n\\ExplSyntaxOn\\tl_gset:Ne\\x{\\int_use:N\\pdflastxpos}\\tl_gset:Ne\\y{\\fp_eval:n{\\x}}\\ExplSyntaxOff\n\\gdef\\after{reached}\n\\end{document}\n";
    let cfg = crate::support::unknown_positions(crate::support::config());
    let a = satex::analysis::machine::Machine::analyze(source, None, &cfg);
    let y = a.interner.lookup("y").and_then(|sym| a.env.slot(sym)).expect("\\y is defined");
    let texts: Vec<_> = match &y.may {
        Some(may) => may.iter().filter_map(|m| m.as_macro()).map(|m| m.replacement_text.rc()).collect(),
        None => y.meaning.as_macro().map(|m| m.replacement_text.rc()).into_iter().collect(),
    };
    let spelled: Vec<String> = texts.iter().map(|t| satex::engine::tex::detokenize(t, &a.interner)).collect();
    assert!(!spelled.iter().any(|t| t.contains("ExplSyntaxOff")), "an arm read past the body: {spelled:?}");
    let one_char = |t: &[satex::engine::tex::Token]| matches!(t, [c] if c.cs().is_none());
    assert!(!texts.iter().all(|t| one_char(t)), "no text covers several digits: {spelled:?}");
}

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

fn status_list_installed() -> bool {
    crate::support::installed_file_has("latex-tagging-status.ltx", "")
}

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

#[test]
fn an_acmart_description_is_offered_as_alternative_text() {
    let Some(a) = described(true) else { return };
    let msgs = found(&a, "graphic-without-alt");
    assert_eq!(msgs.len(), 2, "{msgs:?}");
    let via = msgs.iter().filter(|m| m.contains("`\\Description` does not reach the tagged PDF"));
    assert_eq!(via.count(), 1, "{msgs:?}");
    assert_eq!(fixes(&a, "graphic-without-alt"), [", alt={A duck swimming on a pond}"]);
}

#[test]
fn an_acmart_figure_without_description_is_reported() {
    for tagged in [false, true] {
        let Some(a) = described(tagged) else { return };
        let msgs = found(&a, "figure-without-description");
        assert_eq!(msgs.len(), 1, "tagged {tagged}: {msgs:?}");
    }
}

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

#[test]
fn a_random_number_of_the_document_is_any_number() {
    let analysis = analyze(
        "\\documentclass{article}\n\\begin{document}\n\\edef\\x{\\pdfuniformdeviate 10 }\\ifnum\\x<5 \\undefinedlow\\else\\undefinedhigh\\fi\n\\end{document}\n",
    );
    assert!(!analysis.facts.diagnostics.iter().any(|d| d.code == Code::RandomAssumed));
    let said = format!("{:?}", satex::linter::lint(&analysis));
    assert!(said.contains("undefinedlow") && said.contains("undefinedhigh"), "{said}");
}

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

#[test]
fn a_tagging_state_the_run_cannot_decide_is_said_as_such() {
    if !crate::support::tagging_installed() {
        return;
    }
    let undecided = "\\ifnum\\pdfuniformdeviate2=0 \\def\\state{on}\\else\\def\\state{off}\\fi\n";
    for (state, sure) in [("\\state", None), ("on", Some(true)), ("off", Some(false))] {
        // l3keys expands no choice, so an `\edef` does.
        let call = format!("\\edef\\call{{\\noexpand\\DocumentMetadata{{lang=en,tagging={state}}}}}\\call\n");
        let rest = "\\documentclass{article}\n\\usepackage{listings}\n\\begin{document}\nx\n\\end{document}\n";
        let a = analyze(&format!("{undecided}{call}{rest}"));
        let t = tagging::of(&a).expect("tagging facts");
        assert_eq!(t.active(), sure, "{state}: {:?}", t.tagging);
        let said = found(&a, "tagging-incompatible-package");
        assert_eq!(said.is_empty(), sure == Some(false), "{state}: {said:?}");
        assert!(said.iter().all(|m| m.contains("(only if tagging is on)") == sure.is_none()), "{state}: {said:?}");
    }
}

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
