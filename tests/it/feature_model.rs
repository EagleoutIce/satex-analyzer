//! `satex query feature-model`: a package's features and their constraints, read off the run. The
//! fixture packages under `tests/fixtures/fmodel` declare the same kinds of features in each
//! dialect: LaTeX2e options, kvoptions, xkeyval, pgfkeys with pgfopts, and l3keys.

use std::path::{Path, PathBuf};

use satex::analysis::machine::{Analysis, Machine};
use satex::queries::query::Record;
use serde_json::Value as Json;

/// The model of `package` in the run of `tests/fixtures/fmodel/main.tex`, which loads every fixture package.
fn model(package: &str) -> Vec<Record> {
    let dir: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fmodel");
    let path = dir.join("main.tex");
    let source = std::fs::read_to_string(&path).expect("main.tex");
    // `\ExecuteOptions` is read off its recorded argument
    let cfg = satex::project::config::Config { record_arguments: true, ..crate::support::discover(&dir) };
    let analysis: Analysis = Machine::analyze(&source, Some(&path), &cfg);
    satex::queries::features::feature_model(&analysis, &[package.to_string()])
}

fn row<'a>(rows: &'a [Record], feature: &str) -> &'a Record {
    rows.iter().find(|r| r["feature"] == feature).unwrap_or_else(|| {
        let ids: Vec<&Json> = rows.iter().map(|r| &r["feature"]).collect();
        panic!("no feature {feature} among {ids:?}")
    })
}

fn has(r: &Record, field: &str, other: &str) -> bool {
    r[field].as_array().is_some_and(|a| a.iter().any(|v| v == other))
}

/// `\DeclareOption`s: `fast` runs `\ExecuteOptions{draft}`, so it implies `draft`; `draft` and
/// `final` set one switch to opposite values, so each overrides the other; and `strict` errs after
/// `draft`, so the two exclude each other though neither errs alone. A model that misses one of
/// these lets a configurator offer a combination the package rejects.
#[test]
fn latex_options_imply_override_and_exclude() {
    let rows = model("fmopts");
    assert!(has(row(&rows, "fmopts/fast"), "implies", "fmopts/draft"), "{rows:#?}");
    assert!(has(row(&rows, "fmopts/draft"), "overrides", "fmopts/final"), "{rows:#?}");
    assert!(has(row(&rows, "fmopts/draft"), "sets", "\\iffm@draft=true"), "{rows:#?}");
    assert!(has(row(&rows, "fmopts/strict"), "excludes", "fmopts/draft"), "{rows:#?}");
    assert!(row(&rows, "fmopts/strict")["errors"].as_array().is_some_and(Vec::is_empty), "strict alone errs");
    // `\DeclareOption*` takes any name: a feature of its own
    row(&rows, "fmopts/*");
}

/// kvoptions: a bool option, its complement and a void option that sets two others. The
/// complement writes the same switch to the other value: they override each other.
#[test]
fn kvoptions_keys_are_options_with_types() {
    let rows = model("fmkv");
    assert_eq!(row(&rows, "fmkv/color")["kind"], "option");
    assert_eq!(row(&rows, "fmkv/color")["type"], "bool");
    assert!(has(row(&rows, "fmkv/mono"), "overrides", "fmkv/color"), "{rows:#?}");
    let compact = row(&rows, "fmkv/compact");
    assert!(has(compact, "implies", "fmkv/paper") && has(compact, "implies", "fmkv/color"), "{compact:#?}");
    assert_eq!(compact["type"], "flag", "a void option is a flag");
}

/// An option whose code sets another key is an alias of it: `a5paper` applies `paper=a5`, the
/// value its run left in the state `paper`'s own run writes.
#[test]
fn an_alias_option_applies_the_key_it_sets() {
    let rows = model("fmkv");
    let alias = row(&rows, "fmkv/a5paper");
    assert!(has(alias, "implies", "fmkv/paper"), "{alias:#?}");
    assert!(has(alias, "applies", "fmkv/paper=a5"), "{alias:#?}");
}

/// pgfkeys: a choice's values are alternatives under it, a style implies the keys it sets, a key
/// that stores into another (`size` into `width`) implies it, and `.is if` is a boolean.
#[test]
fn pgfkeys_choices_styles_and_booleans() {
    let rows = model("fmpgf");
    assert_eq!(row(&rows, "/fmpgf/mode")["type"], "choice");
    assert_eq!(row(&rows, "/fmpgf/mode/fast")["kind"], "choice");
    assert_eq!(row(&rows, "/fmpgf/mode/fast")["parent"], "/fmpgf/mode");
    assert_eq!(row(&rows, "/fmpgf/fancy")["type"], "bool");
    let preset = row(&rows, "/fmpgf/preset");
    assert!(has(preset, "implies", "/fmpgf/mode/fast") && has(preset, "implies", "/fmpgf/fancy"), "{preset:#?}");
    assert!(has(row(&rows, "/fmpgf/size"), "implies", "/fmpgf/width"), "{rows:#?}");
    assert!(has(row(&rows, "/fmpgf/plain"), "excludes", "/fmpgf/fancy"), "{rows:#?}");
}

/// l3keys: `.choice:` values, `.bool_set:N` read as a boolean, `.meta:n` implying what it sets.
#[test]
fn l3keys_choices_booleans_and_meta_keys() {
    let rows = model("fmlkeys");
    assert_eq!(row(&rows, "fmlkeys/round")["type"], "choice");
    assert_eq!(row(&rows, "fmlkeys/round/up")["kind"], "choice");
    assert_eq!(row(&rows, "fmlkeys/draft")["type"], "bool");
    assert!(!rows.iter().any(|r| r["feature"] == "fmlkeys/round/unknown"), "the error child is no choice");
    let quick = row(&rows, "fmlkeys/quick");
    assert!(has(quick, "implies", "fmlkeys/round/up") && has(quick, "implies", "fmlkeys/draft"), "{quick:#?}");
}

/// xkeyval: `\DeclareOptionX` and `\define@boolkey`/`\define@choicekey` in the package's own family
/// are load options.
#[test]
fn xkeyval_keys_are_options() {
    let rows = model("fmxkv");
    for key in ["fmxkv/shadow", "fmxkv/align", "fmxkv/border"] {
        assert_eq!(row(&rows, key)["kind"], "option", "{key}");
    }
    assert_eq!(row(&rows, "fmxkv/border")["default"], "1pt");
}

/// Whatever a feature's run could not follow is said: every feature with code has effects
/// `exact`, `may` or `unknown`, never a silent nothing. The UVL and DOT renderings name every feature.
#[test]
fn every_feature_says_how_sure_its_effects_are() {
    for package in ["fmopts", "fmkv", "fmpgf", "fmlkeys", "fmxkv", "fmgrp", "fmload", "fmgov"] {
        let rows = model(package);
        assert!(!rows.is_empty(), "{package} has features");
        for r in &rows {
            let how = r["effects"].as_str().unwrap_or_default();
            assert!(["exact", "may", "unknown", "none"].contains(&how), "{r:#?}");
        }
        let uvl = satex::queries::features::render(&rows, false);
        let dot = satex::queries::features::render(&rows, true);
        for r in rows.iter().filter(|r| r["kind"] != "group") {
            let id = r["feature"].as_str().unwrap_or_default();
            assert!(uvl.contains(&format!("\"{id}\"")) && dot.contains(&format!("\"{id}\"")), "{id} in\n{uvl}");
        }
    }
}

/// A key set at load (`paper=b5`) and again later (`\setkeys{fmkv}{paper=letter}`) holds the later
/// value at the run's end, and both places are where it was applied. Pins `controls` showing the
/// load-time value of a key the document changed afterwards.
#[test]
fn a_key_set_twice_holds_its_last_value() {
    let rows = model("fmkv");
    let paper = row(&rows, "fmkv/paper");
    assert!(has(paper, "value", "\\fmkv@paper=letter"), "{paper:#?}");
    assert!(paper["applied"].as_array().is_some_and(|a| a.len() >= 2), "{paper:#?}");
    assert_eq!(paper["may"], false);
}

/// Options that write one name, each its own value, form a group: of `10pt,11pt,12pt` (one macro) and
/// `leqno,reqno` (one switch) only one holds after `\ProcessOptions` (pdflatex: `[12pt,10pt]` leaves
/// `12pt`, the later declared). The groups come from what the options write, not their names, and do not mix.
/// `\ExecuteOptions{10pt,reqno}` makes those two the initial ones.
#[test]
fn options_writing_one_name_form_a_group() {
    let rows = model("fmgrp");
    let size = row(&rows, "fmgrp/11pt");
    assert!(has(size, "alternatives", "fmgrp/10pt") && has(size, "alternatives", "fmgrp/12pt"), "{size:#?}");
    assert!(!has(size, "alternatives", "fmgrp/leqno"), "{size:#?}");
    assert!(has(row(&rows, "fmgrp/leqno"), "alternatives", "fmgrp/reqno"), "{rows:#?}");
    assert_eq!(row(&rows, "fmgrp/10pt")["initial"], true);
    assert_eq!(row(&rows, "fmgrp/reqno")["initial"], true);
    assert_eq!(row(&rows, "fmgrp/11pt")["initial"], false);
    let uvl = satex::queries::features::render(&rows, false);
    assert!(uvl.contains("\"fmgrp/10pt\" | \"fmgrp/11pt\" | \"fmgrp/12pt\""), "{uvl}");
}

/// A key with `.usage = load` may only be set while its package loads: set later, pdflatex says
/// "Key "draft" may only be used during loading". The model says `usage: load` and gives what the key
/// does at load, not the error its replaced code raises after it. A key without the rule stays settable.
#[test]
fn a_load_only_key_is_marked_not_an_error() {
    let rows = model("fmload");
    let draft = row(&rows, "fmload/draft");
    assert_eq!(draft["usage"], "load", "{draft:#?}");
    assert!(draft["errors"].as_array().is_some_and(Vec::is_empty), "{draft:#?}");
    // what its load-time code writes, as the document leaves it (it never set the key)
    let wrote = draft["value"]
        .as_array()
        .is_some_and(|v| v.iter().any(|v| v.as_str().is_some_and(|v| v.starts_with("\\fmload@mode="))));
    assert!(wrote, "{draft:#?}");
    assert_eq!(row(&rows, "fmload/wide")["usage"], Json::Null);
}

/// kvoptions stores `\KVO@VOID@` as a void option's default: a sentinel its code tests for "no value",
/// not a value a user writes. The key row shows no default and says the option takes no value.
#[test]
fn a_void_options_sentinel_is_no_default() {
    let dir: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fmodel");
    let path = dir.join("main.tex");
    let source = std::fs::read_to_string(&path).expect("main.tex");
    let analysis = Machine::analyze(&source, Some(&path), &crate::support::discover(&dir));
    let keys = satex::queries::query::all_keys(&analysis, None);
    let compact = keys.iter().find(|k| k["key"] == "fmkv/compact").expect("fmkv/compact");
    assert_eq!(compact["default"], Json::Null, "{compact:#?}");
    assert_eq!(compact["argument"], "forbidden", "{compact:#?}");
}

/// What an option governs is the package's code under the switch it sets: `draft` sets `\iffmgov@draft`,
/// under which fmgov defines `\fmgov@mode` and loads fmdep (pdflatex: `[draft]` loads fmdep.sty). The
/// option's own code only sets the switch, so without this the model misses the load.
#[test]
fn an_option_governs_the_code_under_its_switch() {
    let rows = model("fmgov");
    let draft = row(&rows, "fmgov/draft");
    assert!(has(draft, "loads", "fmdep"), "{draft:#?}");
    assert!(has(draft, "governs", "\\fmgov@mode"), "{draft:#?}");
    assert!(!has(row(&rows, "fmgov/final"), "loads", "fmdep"), "{rows:#?}");
}
