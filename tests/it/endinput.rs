//! tex.web § 362 keeps one global `force_eof`: the next file to ask for a line takes it and closes.

use crate::support::{PRELUDE, analyze_plain as analyze, diagnosed};
use crate::support::{installed, last_body as body, last_definition as definition};
use satex::analysis::facts::Code;
use satex::analysis::machine::{Analysis, Machine};
use satex::plugins::Kernel;
use satex::project::config::{Cache, Config, Engine, Load, Texmf};

fn analyze_files(source: &str, main: &std::path::Path) -> Analysis {
    let cfg = Config { engine: Some(Engine::PdfTeX), kernel: Some(Kernel::None), ..crate::support::config() };
    std::fs::write(main, source).unwrap();
    Machine::analyze(source, Some(main), &cfg)
}

fn state(analysis: &Analysis, names: &[&str]) -> String {
    names.iter().map(|n| format!("{n}={}", crate::support::presence(analysis, n))).collect::<Vec<_>>().join(" ")
}

fn scratch(tag: &str) -> std::path::PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-endinput-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn latex(dir: &std::path::Path) -> Config {
    let cfg = Config {
        cache: Cache { dir: Some(dir.join("cache")), document: false, ..Default::default() },
        load: Load { classes: true, ..Default::default() },
        ..crate::support::config()
    };
    crate::support::seed_kernel(&cfg);
    cfg
}

#[test]
fn the_rest_of_the_line_still_runs() {
    // pdftex on `\message{[L1]}\endinput\message{[rest]}` + a second line: `[L1] [rest]`, and the second line is never
    // read.
    let analysis = analyze("\\def\\one{1}\\endinput\\def\\rest{r}\n\\def\\two{2}\n\\def\\three{3}\n");
    assert_eq!(state(&analysis, &["one", "rest", "two", "three"]), "one=1 rest=1 two=0 three=0");
    assert_eq!(body(&analysis, "rest"), "r");
}

#[test]
fn the_argument_scan_past_the_line_carries_the_file_one_line_on() {
    // tex.web § 362: an argument read past the line's end has moved the mouth to that line already.
    let analysis = analyze("\\def\\grab#1{\\endinput}\\grab\n{x}\\def\\two{2}\n\\def\\three{3}\n");
    assert_eq!(state(&analysis, &["two", "three"]), "two=1 three=0");
}

#[test]
fn a_macro_from_another_file_ends_the_file_being_read() {
    if !installed() {
        return;
    }
    // pdftex: `(./defs.tex) (./sub.tex [S-L1] [S-rest]) [reached-DEF] [MAIN]`.
    let dir = scratch("macro");
    std::fs::write(dir.join("defs.tex"), "\\def\\stop{\\endinput\\def\\reached{1}}%\n").unwrap();
    std::fs::write(dir.join("sub.tex"), "\\def\\sone{1}\\stop\\def\\srest{1}\n\\def\\stwo{2}\n").unwrap();
    let source = format!("{PRELUDE}\\input defs \\input sub \\def\\mend{{1}}\n");
    let analysis = analyze_files(&source, &dir.join("main.tex"));
    assert_eq!(
        state(&analysis, &["sone", "reached", "srest", "stwo", "mend"]),
        "sone=1 reached=1 srest=1 stwo=0 mend=1"
    );
}

#[test]
fn a_file_ending_inside_skipped_text_inserts_fi() {
    if !installed() {
        return;
    }
    // tex.web §§ 336, 362
    let dir = scratch("skip");
    std::fs::write(dir.join("s1.tex"), "\\iffalse \\def\\a{1}\n").unwrap();
    std::fs::write(dir.join("s2.tex"), "\\iffalse \\iftrue \\def\\b{1}\n").unwrap();
    let source = format!("{PRELUDE}\\input s1 \\def\\mend{{1}}\n\\input s2 \\def\\skipped{{1}}\\fi\\def\\after{{1}}\n");
    let analysis = analyze_files(&source, &dir.join("main.tex"));
    assert_eq!(state(&analysis, &["a", "mend", "b", "skipped", "after"]), "a=0 mend=1 b=0 skipped=0 after=1");
    assert!(diagnosed(&analysis, "unterminated-conditional").is_empty());
}

#[test]
fn a_skip_past_a_cut_ends_with_the_file_its_conditional_began_in() {
    if !installed() {
        return;
    }
    let dir = scratch("cut-skip");
    std::fs::write(
        dir.join("lib.tex"),
        "\\def\\empty{}\\def\\start#1{#1\\start\\empty}\\def\\stop#1\\stoppoint{}\n\
         \\def\\lib{\\ifnum\\count1=0 \\start abcdef{\\stop x\\fi}\\stoppoint}\n",
    )
    .unwrap();
    std::fs::write(dir.join("chapter.tex"), "\\lib \\def\\a{1}\\else \\iftrue \\def\\b{1}\n").unwrap();
    let source = format!("{PRELUDE}\\input lib \\input chapter \\def\\after{{1}}\n\\fi\\def\\last{{1}}\n");
    let analysis = analyze_files(&source, &dir.join("main.tex"));
    let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(codes.contains(&"argument-ends-in-unknown"), "the cut drops the call: {codes:?}");
    assert_eq!(state(&analysis, &["a", "b", "after", "last"]), "a=1 b=? after=1 last=1");
    let ended = analysis
        .facts
        .diagnostics
        .iter()
        .any(|d| d.code == Code::UnbalancedConditional && d.message.contains("lib.tex"));
    assert!(ended, "the assumption is reported: {codes:?}");
}

/// tex.web §§ 336, 362
#[test]
fn a_conditional_outlives_the_file_it_began_in() {
    if !installed() {
        return;
    }
    let dir = scratch("open-if");
    std::fs::write(dir.join("yes.tex"), "\\iftrue \\def\\a{1}\n").unwrap();
    std::fs::write(dir.join("no.tex"), "\\iffalse x\\else \\def\\b{1}\n").unwrap();
    let source = format!(
        "{PRELUDE}\\input yes \\def\\one{{1}}\\else \\def\\skipped{{1}}\\fi \\def\\two{{1}}\n\
         \\input no \\def\\three{{1}}\\fi \\def\\four{{1}}\n\
         \\input yes \\ifnum\\currentiflevel=2 \\def\\level{{1}}\\fi\\fi\n"
    );
    let analysis = analyze_files(&source, &dir.join("main.tex"));
    assert_eq!(
        state(&analysis, &["a", "one", "skipped", "two", "b", "three", "four", "level"]),
        "a=1 one=1 skipped=0 two=1 b=1 three=1 four=1 level=1"
    );
    let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(!codes.contains(&"unbalanced-conditional") && !codes.contains(&"extra-or"), "{codes:?}");
}

#[test]
fn a_file_opened_on_the_same_line_takes_the_flag_over() {
    if !installed() {
        return;
    }
    // pdftex, xetex and luatex agree that the new file is the one that ends.
    let dir = scratch("steal");
    std::fs::write(dir.join("a.tex"), "\\def\\aone{1}\n\\def\\atwo{2}\n").unwrap();
    std::fs::write(dir.join("b.tex"), "\\def\\bone{1}\n\\def\\btwo{2}\n").unwrap();
    std::fs::write(
        dir.join("sub.tex"),
        "\\def\\sone{1}\\endinput\\input a \\input b \\def\\srest{1}\n\\def\\stwo{2}\n\\def\\sthree{3}\n",
    )
    .unwrap();
    let source = format!("{PRELUDE}\\input sub \\def\\mend{{1}}\n");
    let analysis = analyze_files(&source, &dir.join("main.tex"));
    assert_eq!(
        state(&analysis, &["sone", "aone", "atwo", "bone", "btwo", "srest", "stwo", "sthree", "mend"]),
        "sone=1 aone=1 atwo=0 bone=1 btwo=1 srest=1 stwo=1 sthree=1 mend=1"
    );
}

#[test]
fn the_innermost_file_opened_takes_the_flag() {
    if !installed() {
        return;
    }
    // pdftex: `(./sub.tex (./a.tex (./b.tex [B…` ends b.tex after a line.
    let dir = scratch("chain");
    std::fs::write(dir.join("b.tex"), "\\def\\bone{1}\n\\def\\btwo{2}\n").unwrap();
    std::fs::write(dir.join("a.tex"), "\\input b \\def\\aone{1}\n\\def\\atwo{2}\n").unwrap();
    std::fs::write(dir.join("sub.tex"), "\\endinput\\input a \\def\\srest{1}\n\\def\\stwo{2}\n").unwrap();
    let source = format!("{PRELUDE}\\input sub \\def\\mend{{1}}\n");
    let analysis = analyze_files(&source, &dir.join("main.tex"));
    assert_eq!(
        state(&analysis, &["bone", "btwo", "aone", "atwo", "srest", "stwo", "mend"]),
        "bone=1 btwo=0 aone=1 atwo=1 srest=1 stwo=1 mend=1"
    );
}

#[test]
fn everyeof_is_not_read_when_endinput_ends_the_file() {
    if !installed() {
        return;
    }
    // etex.ch § 362 inserts `\everyeof` only where the file ran out of lines.
    let dir = scratch("everyeof");
    std::fs::write(dir.join("e1.tex"), "\\def\\eone{1}\\endinput\\def\\erest{1}\n\\def\\etwo{2}\n").unwrap();
    std::fs::write(dir.join("e2.tex"), "\\def\\fone{1}\n").unwrap();
    let probe = "\\ifdefined\\saw\\def\\seen{1}\\fi";
    let ended = format!("{PRELUDE}\\everyeof{{\\def\\saw{{1}}}}\\input e1 {probe}\n");
    let analysis = analyze_files(&ended, &dir.join("main.tex"));
    assert_eq!(state(&analysis, &["eone", "erest", "etwo", "seen"]), "eone=1 erest=1 etwo=0 seen=0");
    let out = format!("{PRELUDE}\\everyeof{{\\def\\saw{{1}}}}\\input e2 {probe}\n");
    let analysis = analyze_files(&out, &dir.join("other.tex"));
    assert_eq!(state(&analysis, &["fone", "seen"]), "fone=1 seen=1");
}

#[test]
fn endinput_inside_scantokens_ends_the_pseudo_file() {
    if !installed() {
        return;
    }
    // eTeX reads a pseudo file with the same code as a file.
    let dir = scratch("scantokens");
    std::fs::write(
        dir.join("s.tex"),
        "\\def\\sone{1}\\scantokens{\\endinput}\\def\\srest{1}\n\\def\\stwo{2}\n\\def\\sthree{3}\n",
    )
    .unwrap();
    let source = format!("{PRELUDE}\\input s \\def\\mend{{1}}\n");
    let analysis = analyze_files(&source, &dir.join("main.tex"));
    assert_eq!(state(&analysis, &["sone", "srest", "stwo", "sthree", "mend"]), "sone=1 srest=1 stwo=1 sthree=1 mend=1");
}

#[test]
fn a_pseudo_file_opened_after_endinput_is_empty() {
    if !installed() {
        return;
    }
    // `pseudo_start` forces a line read, so the pending flag closes the pseudo file first.
    let dir = scratch("pseudo");
    std::fs::write(
        dir.join("t.tex"),
        "\\def\\tone{1}\\endinput\\scantokens{\\def\\inpseudo{1}}\\def\\trest{1}\n\\def\\ttwo{2}\n",
    )
    .unwrap();
    let source = format!("{PRELUDE}\\input t \\def\\mend{{1}}\n");
    let analysis = analyze_files(&source, &dir.join("main.tex"));
    assert_eq!(
        state(&analysis, &["tone", "inpseudo", "trest", "ttwo", "mend"]),
        "tone=1 inpseudo=0 trest=1 ttwo=1 mend=1"
    );
}

#[test]
fn endinput_in_the_only_file_ends_the_run() {
    // pdftex: `[M-L1] [M-rest]`, then `! Emergency stop.`
    let analysis = analyze("\\def\\one{1}\\endinput\\def\\rest{1}\n\\def\\two{2}\n");
    assert_eq!(state(&analysis, &["one", "rest", "two"]), "one=1 rest=1 two=0");
    assert!(diagnosed(&analysis, "unbalanced-file").is_empty());
    assert!(diagnosed(&analysis, "file-ended").is_empty());
}

#[test]
fn endinput_does_not_close_a_group() {
    if !installed() {
        return;
    }
    // tex.web § 1335
    let dir = scratch("group");
    std::fs::write(dir.join("g.tex"), "{\\def\\inner{1}\\endinput\\def\\grest{1}\n\\def\\gtwo{2}\n").unwrap();
    let source = format!("{PRELUDE}\\input g \\def\\mend{{1}}\n");
    let analysis = analyze_files(&source, &dir.join("main.tex"));
    assert_eq!(state(&analysis, &["inner", "grest", "gtwo", "mend"]), "inner=1 grest=1 gtwo=0 mend=1");
    let reported = diagnosed(&analysis, "unbalanced-file");
    assert_eq!(reported.len(), 1, "{reported:?}");
    assert!(reported[0].contains("end of main.tex occurred inside a group at level 1"), "{}", reported[0]);
    assert!(reported[0].contains("Opened by { at g.tex:1"), "{}", reported[0]);
}

#[test]
fn endinput_in_skipped_conditional_text_does_nothing() {
    // tex.web § 366: skipped text runs no primitive.
    let analysis = analyze("\\iffalse\\endinput\\fi\\def\\after{a}\n\\def\\two{2}\n");
    assert_eq!(state(&analysis, &["after", "two"]), "after=1 two=1");
    assert!(diagnosed(&analysis, "conditional-endinput").is_empty());
}

#[test]
fn endinput_under_an_undecided_condition_reads_on() {
    let source = "\\ifnum\\pdfuniformdeviate2=0 \\endinput\\fi\\def\\after{a}\n\\def\\two{2}\n";
    let analysis = analyze(source);
    assert_eq!(state(&analysis, &["after", "two"]), "after=1 two=?");
    let two = definition(&analysis, "two").expect("read on the path that did not end");
    assert!(!two.certain, "a line only one path reads is not certain");
}

#[test]
fn endinput_past_the_choice_limit_is_reported() {
    let cfg = Config {
        load: Load { packages: false, classes: false, inputs: false, format: false, ..Default::default() },
        texmf: Texmf { kpsewhich: false, ..Default::default() },
        limits: satex::project::config::Limits { choices: 0, ..crate::support::config().limits },
        ..crate::support::config()
    };
    let source = "\\ifnum\\pdfuniformdeviate2=0 \\endinput\\fi\\def\\after{a}\n\\def\\two{2}\n";
    let analysis = Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg);
    assert_eq!(state(&analysis, &["after", "two"]), "after=1 two=1");
    assert!(!definition(&analysis, "two").expect("read").certain, "the file may have ended");
    let reported = diagnosed(&analysis, "undecided-condition");
    assert_eq!(reported.len(), 1, "{reported:?}");
    assert!(reported[0].contains("taken as unknown text"), "{}", reported[0]);
}

#[test]
fn endinput_ends_a_package_read_by_usepackage() {
    if !installed() {
        return;
    }
    // pdflatex: `[A=Y][Rest=Y][B=N]`.
    let dir = scratch("sty");
    std::fs::write(
        dir.join("zei.sty"),
        "\\ProvidesPackage{zei}\n\\def\\zeiA{1}\\endinput\\def\\zeiRest{1}\n\\def\\zeiB{2}\n",
    )
    .unwrap();
    let source = "\\documentclass{article}\n\\usepackage{zei}\n\\begin{document}\\end{document}\n";
    let cfg = latex(&dir);
    let main = dir.join("main.tex");
    std::fs::write(&main, source).unwrap();
    let analysis = Machine::analyze(source, Some(&main), &cfg);
    assert_eq!(state(&analysis, &["zeiA", "zeiRest", "zeiB"]), "zeiA=1 zeiRest=1 zeiB=0");
    assert!(
        analysis.facts.loads.iter().any(|l| l.name == "zei"),
        "{:?}",
        analysis.facts.loads.iter().map(|l| l.name.clone()).collect::<Vec<_>>()
    );
}

#[test]
fn endinput_ends_an_included_file() {
    if !installed() {
        return;
    }
    // pdflatex prints `[INC-L1] [INC-rest]` and then `[AFTER-INCLUDE]` (latex.ltx `\@include`).
    let dir = scratch("include");
    std::fs::write(dir.join("zinc.tex"), "\\def\\incone{1}\\endinput\\def\\increst{1}\n\\def\\inctwo{2}\n").unwrap();
    let source =
        "\\documentclass{article}\n\\begin{document}\n\\include{zinc}\n\\def\\afterinclude{1}\n\\end{document}\n";
    let cfg = latex(&dir);
    let main = dir.join("main.tex");
    std::fs::write(&main, source).unwrap();
    let analysis = Machine::analyze(source, Some(&main), &cfg);
    assert_eq!(
        state(&analysis, &["incone", "increst", "inctwo", "afterinclude"]),
        "incone=1 increst=1 inctwo=0 afterinclude=1"
    );
}

/// docstrip.dtx: `\processLine` stops at an `\endinput` line of its own and does not copy it.
#[test]
fn a_dtx_stops_at_an_endinput_line_and_keeps_one_mid_line() {
    if !installed() {
        return;
    }
    let made = |test: &str, source: &str| {
        let dir = crate::support::tmp_root().join("satex-endinput-dtx").join(test);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("e.dtx"), source).unwrap();
        let products = Machine::products(&dir.join("e.dtx"), source, &crate::support::config());
        products.get("e.sty").expect("the package of the source").text.clone()
    };
    let view = made("alone", "%    \\begin{macrocode}\n\\def\\a{1}\n\\endinput\n\\def\\b{2}\n%    \\end{macrocode}\n");
    assert!(view.contains("\\def\\a{1}"), "{view:?}");
    assert!(!view.contains("\\endinput"), "the line is not copied: {view:?}");
    assert!(!view.contains("\\def\\b{2}"), "nothing after it is copied: {view:?}");

    let inline = "%    \\begin{macrocode}\n\\def\\a{1}\\endinput\\def\\b{2}\n\\def\\c{3}\n%    \\end{macrocode}\n";
    let view = made("inline", inline);
    assert!(view.contains("\\def\\a{1}\\endinput\\def\\b{2}"), "{view:?}");
    assert!(view.contains("\\def\\c{3}"), "the product keeps it, the interpreter ends the file: {view:?}");
}

#[test]
fn a_package_opened_on_the_same_line_takes_the_flag_over() {
    if !installed() {
        return;
    }
    let dir = scratch("require");
    std::fs::write(
        dir.join("zouter.sty"),
        "\\ProvidesPackage{zouter}\n\\def\\oone{1}\\endinput\\RequirePackage{zinner}\\def\\orest{1}\n\\def\\otwo{2}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("zinner.sty"),
        "\\ProvidesPackage{zinner}\\def\\ione{1}\n\\def\\itwo{2}\n\\def\\ithree{3}\n",
    )
    .unwrap();
    let source = "\\documentclass{article}\n\\usepackage{zouter}\n\\begin{document}\\end{document}\n";
    let cfg = latex(&dir);
    let main = dir.join("main.tex");
    std::fs::write(&main, source).unwrap();
    let analysis = Machine::analyze(source, Some(&main), &cfg);
    assert_eq!(
        state(&analysis, &["oone", "ione", "itwo", "ithree", "orest", "otwo"]),
        "oone=1 ione=1 itwo=0 ithree=0 orest=1 otwo=1"
    );
}
