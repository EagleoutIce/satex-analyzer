//! `satex query controls`: what a switch governs.

use satex::analysis::facts::Code;
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, EVERY_SWITCH, Load};
use satex::queries::query;

/// `source` with the switches `opened` left undecided, as `satex query controls` runs it.
fn opened(source: &str, opened: &[&str]) -> Analysis {
    let cfg = Config {
        load: Load { classes: true, ..Default::default() },
        opaque_conditionals: opened.iter().map(|s| s.to_string()).collect(),
        ..crate::support::config()
    };
    Machine::analyze(source, None, &cfg)
}

/// An article with the true switch `\iffoo`, `preamble` and `body`.
fn article(preamble: &str, body: &str) -> String {
    format!(
        "\\documentclass{{article}}\n\\newif\\iffoo \\footrue\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
    )
}

/// The rows of `satex query controls NAME` as `name=arm`, sorted.
fn governed(analysis: &Analysis, name: &str, all: bool) -> Vec<String> {
    let mut rows: Vec<String> = query::controls(analysis, name, all)
        .iter()
        .filter(|r| r["tag"] != "switch")
        .map(|r| {
            let arm = r["detail"].as_str().unwrap_or_default().rsplit(' ').next().unwrap_or_default().to_string();
            format!("{} {}={arm}", r["tag"].as_str().unwrap_or_default(), r["name"].as_str().unwrap_or_default())
        })
        .collect();
    rows.sort();
    rows
}

/// A switch governs what the document writes in its arms. The `B` of the other arm starts a paragraph, which
/// runs kernel code: that is the kernel's, shown with `--all` only.
#[test]
fn a_switch_governs_what_the_document_writes_in_its_arms() {
    if !crate::support::installed() {
        return;
    }
    let analysis = opened(&article("", "\\iffoo \\relax\\else B\\fi"), &["iffoo"]);
    assert_eq!(governed(&analysis, "\\iffoo", false), ["use \\relax=true"]);
    let all = governed(&analysis, "\\iffoo", true);
    assert!(all.len() > 1 && all.contains(&"use \\relax=true".to_string()), "{all:?}");
}

/// The second test of a switch governs its arm like the first, also where a line inside a paragraph begins with it.
/// The main loop's fast path took the line's end after `\fi` for a character, read on into the switch, and could not
/// part the run there: the definition was lost. What both arms of the first test do depends on neither.
#[test]
fn a_switch_at_a_line_start_in_a_paragraph_governs_its_arm() {
    if !crate::support::installed() {
        return;
    }
    let analysis = opened(&article("", "\\iffoo A\\else B\\fi\n\\iffoo \\def\\x{1}\\fi"), &["iffoo"]);
    assert_eq!(governed(&analysis, "\\iffoo", false), ["macro \\x=true", "use \\def=true"]);
}

/// The same line start, with a test the run cannot decide itself: both arms run, each on its path, and the
/// conditional is not widened to unknown text.
#[test]
fn an_undecided_test_at_a_line_start_in_a_paragraph_runs_both_arms() {
    if !crate::support::installed() {
        return;
    }
    let body = "A\n\\relax\n\\ifnum\\pdfuniformdeviate 2=0 \\def\\x{1}\\else\\def\\y{2}\\fi";
    let analysis = opened(&article("", body), &[]);
    let defined =
        |name: &str| analysis.facts.defs.iter().any(|d| analysis.interner.name(d.name) == name && d.mac.is_some());
    assert!(defined("x") && defined("y"), "both arms define their macro");
    let widened = analysis.facts.diagnostics.iter().any(|d| d.code == Code::UndecidedCondition);
    assert!(!widened, "the test parts the run instead of being widened");
}

/// A switch tested in a macro's body is left undecided too. The fast tier decided it as it stood, so
/// `satex query controls` said the switch governs nothing.
#[test]
fn a_switch_tested_in_a_macro_governs_its_arms() {
    if !crate::support::installed() {
        return;
    }
    let source = article("\\def\\m{\\iffoo \\def\\x{1}\\else\\def\\z{2}\\fi}\\m", "");
    let analysis = opened(&source, &["iffoo"]);
    let want = ["macro \\x=true", "macro \\z=false", "use \\def=false", "use \\def=true"];
    assert_eq!(governed(&analysis, "\\iffoo", false), want);
}

/// Code that also runs outside the conditional does not depend on it, whichever run came first.
#[test]
fn what_runs_outside_the_conditional_too_is_not_governed() {
    if !crate::support::installed() {
        return;
    }
    let preamble = "\\def\\m{\\relax\\def\\x{1}}";
    for body in ["\\iffoo\\m\\else\\fi\n\\m", "\\m\n\\iffoo\\m\\else\\fi"] {
        let analysis = opened(&article(&format!("{preamble}{body}"), ""), &["iffoo"]);
        assert_eq!(governed(&analysis, "\\iffoo", false), ["use \\m=true"], "{body}");
    }
}

/// The `governs` count of a switch is the number of rows `satex query controls NAME` lists for it, its own row aside.
#[test]
fn the_governs_count_is_the_number_of_rows() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\iffoo \\relax\\else B\\fi\n\n\\iffoo \\def\\x{1}\\else\\let\\y\\x\\fi";
    let analysis = opened(&article("", body), &[EVERY_SWITCH]);
    for all in [false, true] {
        let switches = query::switches(&analysis, all);
        let count = switches.iter().find(|r| r["name"] == "\\iffoo").map(|r| r["governs"].clone());
        let rows = governed(&analysis, "\\iffoo", all).len();
        assert!(rows > 0, "the switch governs something");
        assert_eq!(count, Some(serde_json::json!(rows)), "all: {all}");
        // asked by name, the switch's own row says the same (it counted the kernel's rows too)
        let own = query::controls(&analysis, "\\iffoo", all).into_iter().find(|r| r["tag"] == "switch");
        assert_eq!(own.map(|r| r["governs"].clone()), count, "all: {all}");
    }
}

/// `satex query controls '\ifnum'` opens the tests the project writes, not the kernel's: library loops end by
/// theirs, so both arms of each never ended.
#[test]
fn a_primitive_test_is_opened_only_in_the_project() {
    if !crate::support::installed() {
        return;
    }
    let source = article("", "\\section{S}\n\n\\ifnum1<2 \\def\\x{1}\\else\\def\\y{2}\\fi");
    let analysis = opened(&source, &["ifnum"]);
    let want = ["macro \\x=true", "macro \\y=false", "use \\def=false", "use \\def=true"];
    assert_eq!(governed(&analysis, "\\ifnum", false), want);
    let (steps, plain) = (analysis.tex_steps(), opened(&source, &[]).tex_steps());
    assert!(steps < 2 * plain, "{steps} steps, {plain} with every test decided");
}

/// The run of a document loading the package `name` (source `sty`), its switches `names` left undecided.
fn package(name: &str, sty: &str, names: &[&str]) -> Analysis {
    let dir = crate::support::scratch_dir(
        crate::support::tmp_root().join(format!("satex-controls-{name}-{}", std::process::id())),
    );
    std::fs::write(dir.join(format!("{name}.sty")), sty).expect("the package");
    let source =
        format!("\\documentclass{{article}}\n\\usepackage{{{name}}}\n\\begin{{document}}\n\\end{{document}}\n");
    let path = dir.join("doc.tex");
    std::fs::write(&path, &source).expect("the document");
    let cfg =
        Config { opaque_conditionals: names.iter().map(|s| s.to_string()).collect(), ..crate::support::discover(&dir) };
    Machine::analyze(&source, Some(&path), &cfg)
}

/// An etoolbox toggle is a switch: `\iftoggle` selects one of two arguments, so both run, each under the toggle.
/// It was a plain macro call, decided by the toggle's value, and `satex query controls` gave no row.
#[test]
fn a_toggle_governs_both_of_its_arguments() {
    if !crate::support::installed() {
        return;
    }
    let sty = "\\RequirePackage{etoolbox}\n\\newtoggle{tga}\n\\iftoggle{tga}{\\def\\tgx{1}}{\\def\\tgy{0}}\n";
    let analysis = package("tga", sty, &["tga"]);
    let rows = governed(&analysis, "tga", false);
    for row in ["macro \\tgx=true", "macro \\tgy=false"] {
        assert!(rows.contains(&row.to_string()), "{row}: {rows:?}");
    }
    let own = query::controls(&analysis, "tga", false).into_iter().find(|r| r["tag"] == "switch");
    assert_eq!(own.expect("the toggle's own row")["value"], "false");
}

/// A short name opens only a toggle the project declared. The kernel's scratch `\reserved@a` is let to
/// `\@firstoftwo`: taken for a toggle `a`, both arms of kernel code ran and the run did not end.
#[test]
fn a_kernel_scratch_macro_is_no_toggle() {
    if !crate::support::installed() {
        return;
    }
    let sty = "\\RequirePackage{etoolbox}\n\\newtoggle{tgb}\n\\DeclareOption{a}{\\toggletrue{tgb}}\n\\ProcessOptions\n";
    let analysis = package("tgb", sty, &["a"]);
    assert_eq!(governed(&analysis, "a", true), Vec::<String>::new());
}

/// Asked about the outer switch only, the inner one stays undecided too: its `\else` arm depends on the outer
/// switch as much. It was decided, so the definition in its other arm was missing.
#[test]
fn a_nested_switch_keeps_the_outer_guard_on_both_arms() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\ifnsa \\ifnsb \\def\\x{1}\\else \\def\\y{2}\\fi\\fi";
    let analysis = opened(&article("\\newif\\ifnsa \\newif\\ifnsb", body), &["nsa"]);
    let rows = governed(&analysis, "nsa", false);
    for row in ["macro \\x=true", "macro \\y=true"] {
        assert!(rows.contains(&row.to_string()), "{row}: {rows:?}");
    }
}

/// An option that sets two switches governs what both guard, and a row names each switch it depends on.
#[test]
fn an_option_that_sets_two_switches_names_both() {
    if !crate::support::installed() {
        return;
    }
    let sty = "\\newif\\iftwa \\newif\\iftwb\n\\DeclareOption{ab}{\\twatrue\\twbtrue}\n\\ProcessOptions\\relax\n\
\\iftwa \\iftwb \\def\\twx{1}\\fi\\fi\n";
    let analysis = package("twa", sty, &["ab"]);
    let rows = query::controls(&analysis, "ab", false);
    let row = rows.iter().find(|r| r["name"] == "\\twx").expect("the definition both switches guard");
    assert_eq!(row["detail"], "\\iftwa = true, \\iftwb = true");
}

/// A switch a library declares for the package (kvoptions' `\DeclareBoolOption` runs `\newif` itself) is the
/// package's own, so asking for every switch opens it. Only `\new…` called in the project counted.
#[test]
fn a_switch_declared_through_a_library_is_the_package_s_own() {
    if !crate::support::installed() {
        return;
    }
    let sty = "\\RequirePackage{kvoptions}\n\\SetupKeyvalOptions{family=LB,prefix=LB@}\n\\DeclareBoolOption{fancy}\n\
\\ProcessKeyvalOptions*\n\\ifLB@fancy \\def\\lbx{1}\\fi\n";
    let analysis = package("lba", sty, &[EVERY_SWITCH]);
    let rows = governed(&analysis, "LB@fancy", false);
    assert!(rows.contains(&"macro \\lbx=true".to_string()), "{rows:?}");
}

/// The empty name is no switch: it matched `\if` and listed kernel code.
#[test]
fn the_empty_name_governs_nothing() {
    if !crate::support::installed() {
        return;
    }
    let analysis = opened(&article("", "\\iffoo \\relax\\fi"), &["iffoo"]);
    assert!(query::controls(&analysis, "", true).is_empty());
}

/// A `\newif`-style setter written with copies of `\let` and `\iftrue` is still its switch's. Bug pinned: the setter
/// was known only when its body spelled `\let`.
#[test]
fn a_switch_setter_may_use_copies() {
    if !crate::support::installed() {
        return;
    }
    let preamble =
        "\\let\\mylet\\let\\let\\yes\\iftrue\n\\mylet\\ifdraft\\iffalse\n\\def\\drafttrue{\\mylet\\ifdraft\\yes}";
    let analysis = opened(&article(preamble, ""), &[]);
    let setter = analysis.facts.defs.iter().find(|d| analysis.interner.name(d.name) == "drafttrue");
    assert_eq!(setter.map(|d| d.tag), Some("switch"));
}
