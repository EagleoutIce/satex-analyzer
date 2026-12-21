//! `hand-set-quantity`: what the run has to have typeset for a number and a
//! unit beside it to be worth reporting, and what must not be reported.

use std::path::PathBuf;

use crate::support::installed;
use satex::analysis::machine::Machine;
use satex::project::config::{Config, Load};

const CODE: &str = "hand-set-quantity";

fn scratch(name: &str) -> PathBuf {
    let directory = crate::support::tmp_root().join("satex-units").join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("a scratch directory");
    directory
}

/// The `name` of every `hand-set-quantity` finding on a document whose body
/// is `body`, in the order they were reported.
fn findings(name: &str, body: &str) -> Vec<String> {
    findings_with(name, "", body)
}

fn findings_with(name: &str, preamble: &str, body: &str) -> Vec<String> {
    let directory = scratch(name);
    let document = format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let main = directory.join("main.tex");
    std::fs::write(&main, &document).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(&document, Some(&main), &cfg);
    let out = satex::linter::lint(&analysis)
        .into_iter()
        .filter(|record| record["code"] == CODE)
        .map(|record| record["message"].as_str().unwrap_or_default().split(' ').next().unwrap_or_default().to_string())
        .collect();
    let _ = std::fs::remove_dir_all(&directory);
    out
}

#[test]
fn a_number_and_a_unit_set_as_one_word_are_reported() {
    if !installed() {
        return;
    }
    assert_eq!(findings("glued", "A delay of 2ms."), ["2ms"]);
    assert_eq!(findings("decimal", "It weighs 1.5kg."), ["1.5kg"]);
    assert_eq!(findings("prefix", "Up to 50Hz."), ["50Hz"]);
}

#[test]
fn a_thin_space_before_the_unit_is_still_hand_made() {
    if !installed() {
        return;
    }
    assert_eq!(findings("thin", "A delay of \\(2\\,\\mathrm{ms}\\)."), ["2ms"]);
    assert_eq!(findings("tie", "A delay of 2~ms."), ["2ms"]);
}

#[test]
fn a_macro_that_holds_the_unit_is_reported_where_it_is_used() {
    if !installed() {
        return;
    }
    let found = findings_with("helper", "\\newcommand{\\ms}{\\,\\mathrm{ms}}\n", "A delay of \\(3\\ms\\).");
    assert_eq!(found, ["3ms"]);
}

#[test]
fn a_percentage_is_a_quantity_too() {
    if !installed() {
        return;
    }
    assert_eq!(findings("percent", "Growth of 5\\% per year."), ["5%"]);
}

#[test]
fn a_space_between_the_number_and_the_letters_is_left_alone() {
    if !installed() {
        return;
    }
    assert!(findings("space", "A delay of 2 ms.").is_empty());
}

#[test]
fn words_that_only_look_like_quantities_are_left_alone() {
    if !installed() {
        return;
    }
    // A decade, a letter before the digits, an ordinal, a letter that is no
    // unit, and a prefix with nothing under it.
    let body = "The 1980s, H2O, the 2nd of 3D printing on 5G, 100s of them.";
    assert!(findings("words", body).is_empty(), "{:?}", findings("words2", body));
}

/// A digit right after the letters makes one word: a commit hash such as
/// `10d214f` set no ten days.  Pins the tracker ending the run at the second
/// digit group and reporting `10d`.
#[test]
fn a_unit_inside_a_longer_word_is_no_quantity() {
    if !installed() {
        return;
    }
    assert!(findings("hash", "The commit 10d214f came first, then 3a7c.").is_empty());
    assert_eq!(findings("hash-control", "After 10d214f a wait of 14d."), ["14d"]);
}

#[test]
fn a_script_is_not_a_unit() {
    if !installed() {
        return;
    }
    assert!(findings("script", "\\(\\sum_{i=1}^{N} x_i\\) and \\(\\frac{1}{2}m\\).").is_empty());
}

#[test]
fn a_document_that_uses_siunitx_is_left_alone() {
    if !installed() {
        return;
    }
    let found = findings_with("siunitx", "\\usepackage{siunitx}\n", "A delay of \\qty{2}{\\milli\\second}.");
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn siunitx_is_still_recommended_where_the_document_sets_a_unit_by_hand() {
    if !installed() {
        return;
    }
    let found = findings_with("siunitx-hand", "\\usepackage{siunitx}\n", "A delay of 2ms.");
    assert_eq!(found, ["2ms"]);
}

/// One italic letter in a formula is a variable: `$2N+1$` sets no two newtons. Pins 43 theorems
/// with 688 such findings. Upright letters and units of more letters still count.
#[test]
fn a_variable_after_a_number_is_no_unit() {
    if !installed() {
        return;
    }
    assert!(findings("variable", "\\(2N+1\\), \\(3m\\) and \\[\\frac{N(2N+1)}{6}\\]").is_empty());
    assert_eq!(findings("upright", "\\(2\\mathrm{N}\\) and \\(5kg\\) and 2N."), ["2N", "5kg", "2N"]);
}

/// Intuition: a quantity is hand-set only where the document typed its digits and unit. `\the`,
/// `\showthe`'s cousin in the text, prints a register's value and its `pt` from one token
/// (tex.web § 465). The same length printed by `\the` of a set, a computed and a kernel length,
/// alone, in a group and inside an argument, is never reported; the typed `12ms` among them is.
/// Bug pinned: `Width \the\mylen` was said to space its unit by hand.
#[test]
fn printed_register_values_are_no_hand_set_quantities() {
    if !installed() {
        return;
    }
    let preamble = "\\newlength\\mylen\\setlength{\\mylen}{12pt}\n\\newlength\\other\\setlength{\\other}{\\textwidth}\\addtolength{\\other}{-2cm}\n";
    let body = "Width \\the\\mylen\\ here. The rule is \\the\\textwidth. {\\bfseries \\the\\other} and \\emph{\\the\\mylen}.\n\nA literal 12ms here.";
    assert_eq!(findings_with("printed", preamble, body), ["12ms"]);
}

/// Intuition: a unit TeX names itself is a length, not a prefixed SI symbol: `12pt` is twelve
/// points, never `\qty{12}{\pico\tonne}`, and `3pc` is no picocoulomb. An apostrophe before the
/// digits elides a century, so `'90s` is a decade. SI quantities beside them are still reported.
/// Bug pinned: `12pt` got the fix `\qty{12}{\pico\tonne}` and `'90s` was read as seconds.
#[test]
fn units_tex_names_and_elided_decades_are_no_si_quantities() {
    if !installed() {
        return;
    }
    let body = "The gap is 12pt wide and 3pc deep, in the '90s and the \u{2019}80s, after 2ms and 5cm.";
    assert_eq!(findings("tex-units", body), ["2ms", "5cm"]);
}
