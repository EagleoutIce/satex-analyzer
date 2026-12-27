//! `%\satex@assert`, `%\satex@assume` and `%\satex@configure`: property
//! checks and local settings written in the document's comments.

use crate::support::{PRELUDE, bare, installed, names};
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::Limits;

/// With proved assertions reported, which the default leaves out.
fn analyze(source: &str) -> Analysis {
    let mut cfg = bare();
    cfg.lint_off.retain(|code| code != "assertion-proved");
    Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg)
}

/// The directive findings, as `code: message`.
fn outcomes(analysis: &Analysis) -> Vec<String> {
    let codes = ["assertion-refuted", "assertion-unknown", "assertion-proved", "assumption-made", "invalid-directive"];
    satex::linter::lint(analysis)
        .iter()
        .filter_map(|f| {
            let code = f.get("code")?.as_str()?;
            let message = f.get("message")?.as_str()?;
            codes.contains(&code).then(|| format!("{code}: {message}"))
        })
        .collect()
}

fn only(analysis: &Analysis, code: &str) -> String {
    let found = outcomes(analysis);
    match found.as_slice() {
        [one] if one.starts_with(&format!("{code}:")) => one.clone(),
        _ => panic!("want one {code}, got {found:?}"),
    }
}

/// A register set to a known value: the assertion holds on every path.
#[test]
fn an_assertion_on_a_known_value_is_proved() {
    let analysis = analyze("\\countdef\\x=10 \\x=3\n%\\satex@assert{\\x = 3 and \\x <= 3}\n\\relax\n");
    only(&analysis, "assertion-proved");
}

/// False on an exact path: an error naming what the operand is there.
#[test]
fn a_false_assertion_is_refuted_with_its_witness() {
    let analysis = analyze("\\countdef\\x=10 \\x=7\n% \\satex@assert{\\x < 5}\n\\relax\n");
    let found = only(&analysis, "assertion-refuted");
    assert!(found.contains("`\\x` is 7"), "{found}");
}

/// A value the run does not know: neither proved nor refuted.
#[test]
fn an_assertion_on_an_unknown_value_is_unknown() {
    let analysis = analyze("\\countdef\\x=10 \\x=\\pdfuniformdeviate 10\n%\\satex@assert{\\x < 5}\n\\relax\n");
    let found = only(&analysis, "assertion-unknown");
    assert!(found.contains("in [0, 9]"), "{found}");
}

/// Bug: a condition in an argument is neither proved nor refuted, one behind the call is.
#[test]
fn an_assertion_in_an_argument_is_not_decided_early() {
    let set = "\\countdef\\x=10 \\x=0 \\def\\f#1{\\x=7 #1}\n";
    let inside = analyze(&format!("{set}\\f{{a%\\satex@assert{{\\x < 5}}\n}}\\relax\n"));
    only(&inside, "assertion-unknown");
    let behind = analyze(&format!("{set}\\f{{a}}%\\satex@assert{{\\x < 5}}\n\\relax\n"));
    only(&behind, "assertion-refuted");
    // read by the number scan, which expands the call behind it before the assertion runs
    let ahead = analyze(&format!("{set}\\x=\\number3\n%\\satex@assert{{\\x < 5}}\n\\f{{a}}\n"));
    only(&ahead, "assertion-proved");
}

/// Bug: a condition with a part missing is invalid, and nothing else is said of it.
#[test]
fn an_unfinished_condition_is_invalid() {
    for open in ["\\x <", "\\x < 5 and", "\\x < 5 or not", "\\ifdefined", ""] {
        let analysis = analyze(&format!("\\countdef\\x=10 \\x=3\n%\\satex@assert{{{open}}}\n\\relax\n"));
        only(&analysis, "invalid-directive");
    }
}

/// The assumption narrows the register, so the assertion after it holds.
#[test]
fn an_assumption_narrows_what_follows() {
    let analysis = analyze(
        "\\countdef\\x=10 \\x=\\pdfuniformdeviate 10\n%\\satex@assume{\\x < 5}\n%\\satex@assert{\\x <= 4}\n\\relax\n",
    );
    let found = outcomes(&analysis);
    assert!(found.iter().any(|f| f.starts_with("assumption-made")), "{found:?}");
    assert!(found.iter().any(|f| f.starts_with("assertion-proved")), "{found:?}");
}

/// The proof names the range the operand was proved to lie in.
#[test]
fn a_proof_shows_the_range_it_rests_on() {
    let analysis = analyze(
        "\\countdef\\x=10 \\x=\\pdfuniformdeviate 10\n%\\satex@assume{\\x < 5}\n%\\satex@assert{\\x <= 4}\n\\relax\n"
            .replace("\\\\", "\\")
            .as_str(),
    );
    let found = outcomes(&analysis).into_iter().find(|f| f.starts_with("assertion-proved")).unwrap_or_default();
    assert!(found.contains("holds on every path") && found.contains("`\\x` is in ["), "{found}");
}

/// An assumption false on the path drops it: nothing after it runs there.
#[test]
fn a_false_assumption_drops_the_path() {
    let analysis = analyze("\\countdef\\x=10 \\x=1\n%\\satex@assume{\\x = 2}\n\\def\\after{}\n");
    assert!(!names(&analysis).contains(&"after".to_string()));
}

/// A setting changed in a group holds until the group ends.
#[test]
fn configure_is_scoped_to_its_group() {
    let analysis = analyze(
        "\\let\\iffoo\\iftrue\n\
         {%\\satex@configure{opaque_conditionals=[iffoo]}\n\
         \\iffoo\\def\\a{}\\else\\def\\b{}\\fi}\n\
         \\iffoo\\def\\c{}\\else\\def\\d{}\\fi\n",
    );
    let defined = names(&analysis);
    for (name, want) in [("a", true), ("b", true), ("c", true), ("d", false)] {
        assert_eq!(defined.contains(&name.to_string()), want, "{name}: {defined:?}");
    }
}

/// An unknown key names keys of its section, not the page of all of them.
#[test]
fn configure_with_an_unknown_key_lists_the_keys() {
    let analysis = analyze("%\\satex@configure{limits.xyzzy=1}\n\\relax\n");
    let found = only(&analysis, "invalid-directive");
    assert!(found.contains("Options there: ") && found.contains(" more"), "{found}");
}

/// Bug class pinned: a directive that set `lint_off` or `lints.*` was taken without a word and changed nothing.
#[test]
fn configure_says_what_has_no_effect_in_a_document() {
    for setting in ["lint_off=[missing-nonbreaking-space]", "lints.fail-on=warning"] {
        let analysis = analyze(&format!("%\\satex@configure{{{setting}}}\n\\relax\n"));
        assert!(only(&analysis, "invalid-directive").contains("has no effect here"), "{setting}");
    }
}

/// A document lowers a limit for a stretch of its text and never raises one, also where 0 lifts it.
#[test]
fn configure_only_lowers_a_limit() {
    for setting in ["limits.seconds=0", "limits.steps=18000000000000000000", "limits/line_steps=0", "limits.file=0"] {
        // the suite's own settings lift `limits.seconds`, and nothing raises a lifted limit
        let mut cfg = bare();
        cfg.limits = Limits { memory: cfg.limits.memory, ..Default::default() };
        let source = format!("{PRELUDE}%\\satex@configure{{{setting}}}\n\\relax\n");
        let analysis = Machine::analyze(&source, None, &cfg);
        assert!(only(&analysis, "invalid-directive").contains("` stays "), "{setting}");
    }
    let analysis = analyze("%\\satex@configure{limits.site_forks=8, limits.seconds=30}\n\\relax\n");
    assert!(outcomes(&analysis).is_empty(), "{:?}", outcomes(&analysis));
}

/// Text a conditional skips is never read: its assertion is not checked.
#[test]
fn an_assertion_in_skipped_text_is_not_reached() {
    let analysis = analyze("\\iffalse\n%\\satex@assert{1 = 2}\n\\fi\n\\relax\n");
    let found = only(&analysis, "assertion-unknown");
    assert!(found.contains("no path reads"), "{found}");
}

/// A TeX conditional is a condition too.
#[test]
fn a_conditional_is_a_condition() {
    let analysis = analyze("\\def\\x{}\n%\\satex@assert{\\ifdefined\\x and not \\ifdefined\\y}\n\\relax\n");
    only(&analysis, "assertion-proved");
}

/// `\thepage` is the page counter's value, printed in arabic or roman.
#[test]
fn thepage_compares_the_counter_whatever_prints_it() {
    if !installed() {
        return;
    }
    for numbering in ["arabic", "roman"] {
        let mut cfg = crate::support::config();
        cfg.lint_off.retain(|code| code != "assertion-proved");
        let analysis = Machine::analyze(
            &format!(
                "\\documentclass{{article}}\n\\pagenumbering{{{numbering}}}\n\\begin{{document}}\n\
                 \\setcounter{{page}}{{3}}\n%\\satex@assert{{\\thepage < 5}}\n%\\satex@assert{{\\thepage > 3}}\nx\n\\end{{document}}\n"
            ),
            None,
            &cfg,
        );
        let found = outcomes(&analysis);
        assert!(found.iter().any(|f| f.starts_with("assertion-proved: `\\thepage < 5`")), "{numbering}: {found:?}");
        assert!(found.iter().any(|f| f.starts_with("assertion-refuted: `\\thepage > 3`")), "{numbering}: {found:?}");
    }
}

/// An assertion on the file's last line, with nothing read after it, is
/// still checked.
#[test]
fn an_assertion_at_the_end_of_the_file_is_checked() {
    let analysis = analyze("\\countdef\\x=10 \\x=3\n%\\satex@assert{\\x = 3}\n");
    only(&analysis, "assertion-proved");
}

/// `>=` is the test `<` negated: assuming it narrows to the values at or
/// above the bound, so the same assertion after it holds.
#[test]
fn an_assumption_with_a_negated_relation_narrows_the_right_way() {
    let analysis = analyze(
        "\\countdef\\x=10 \\x=\\pdfuniformdeviate 10\n%\\satex@assume{\\x >= 5}\n%\\satex@assert{\\x >= 5}\n\\relax\n",
    );
    let found = outcomes(&analysis);
    assert!(found.iter().any(|f| f.starts_with("assertion-proved:")), "{found:?}");
}

/// Text that surely fills a page: TeX breaks it, satex assumes pages break only where forced and
/// keeps the counter at 1. Pins the assertion on `\thepage` there proved, though TeX is on page 4:
/// the assumption was taken silently on a sure fill, and a proof rested on it.
#[test]
fn an_assertion_on_the_page_of_text_that_fills_pages_is_not_proved() {
    if !installed() {
        return;
    }
    let mut cfg = crate::support::config();
    cfg.lint_off.retain(|code| code != "assertion-proved");
    let paragraph = "Some words of a paragraph that goes on for a while to fill the lines of the page. ".repeat(4);
    let body = vec![paragraph; 80].join("\n\n");
    let source = format!(
        "\\documentclass{{article}}\n\\begin{{document}}\n{body}\n%\\satex@assert{{\\thepage < 2}}\nx\n\\end{{document}}\n"
    );
    let found = outcomes(&Machine::analyze(&source, None, &cfg));
    assert!(found.iter().any(|f| f.starts_with("assertion-unknown") && f.contains("forced-page-breaks")), "{found:?}");
}
