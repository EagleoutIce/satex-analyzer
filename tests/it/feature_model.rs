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
    satex::queries::features::feature_model(&analysis, &[package.to_string()]).expect("the package is found")
}

/// The model of `package` (the file itself with none) in the run of `source`, read as `file` of the fixture folder.
fn model_of(source: &str, file: &str, package: Option<&str>) -> Result<Vec<Record>, String> {
    let dir: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fmodel");
    let cfg = satex::project::config::Config { record_arguments: true, ..crate::support::discover(&dir) };
    let analysis: Analysis = Machine::analyze(source, Some(&dir.join(file)), &cfg);
    let names: Vec<String> = package.into_iter().map(str::to_string).collect();
    satex::queries::features::feature_model(&analysis, &names)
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
    for package in ["fmopts", "fmkv", "fmpgf", "fmlkeys", "fmxkv", "fmgrp", "fmload", "fmgov", "fmrel"] {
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

/// A model is the package's: the same through a document that gives options, one that does not load the
/// package, and the `.sty` alone. Pins `strict` losing its exclusion of `draft`, and reading as "always an
/// error", where the document itself gave `draft`: the options were tried on top of the document's.
#[test]
fn a_model_is_the_same_through_every_document() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fmodel");
    let sty = std::fs::read_to_string(dir.join("fmrel.sty")).expect("fmrel.sty");
    let doc =
        |load: &str| format!("\\documentclass[twoside]{{report}}\n{load}\n\\begin{{document}}x\\end{{document}}\n");
    let uvl = |r: Vec<Record>| satex::queries::features::render(&r, false);
    let own = model_of(&sty, "fmrel.sty", None).expect("the file itself");
    assert!(own.iter().any(|r| r["feature"] == "fmrel/draft"), "{own:#?}");
    for load in ["\\usepackage[draft,mono,german]{fmrel}", ""] {
        let through = model_of(&doc(load), "doc.tex", Some("fmrel")).expect("fmrel is found");
        assert_eq!(uvl(through), uvl(own.clone()), "through {load:?}");
    }
    assert!(has(row(&own, "fmrel/strict"), "excludes", "fmrel/draft"), "{own:#?}");
    // what a document says of it is the document's
    let through = model_of(&doc("\\usepackage[draft]{fmrel}"), "doc.tex", Some("fmrel")).expect("fmrel is found");
    let draft = row(&through, "fmrel/draft");
    assert!(has(draft, "value", "\\iffmrel@draft=true"), "{draft:#?}");
    let places: Vec<(&Json, &Json)> =
        draft["applied"].as_array().expect("places").iter().map(|p| (&p["file"], &p["line"])).collect();
    assert_eq!(places.len(), 1, "{places:?}");
    assert_eq!(places[0].1, 2, "the load that gave it, no line of the kernel: {places:?}");
    // article runs its own `\ExecuteOptions{final}`: not this package's
    assert_eq!(row(&through, "fmrel/final")["applied"], serde_json::json!([]));
    let unknown = model_of(&doc(""), "doc.tex", Some("fmnowhere"));
    assert!(unknown.is_err_and(|e| e.contains("fmnowhere")), "a name no file has is an error, not an empty model");
}

/// What an option does shows as the option's: `*` runs the package's `\DeclareOption*`, a warning (pdflatex:
/// "Unknown option"), not the kernel's error; `print` applies `final`, a flag without a value; `german`
/// passes `ngerman` to babel, not a change of `\opt@babel.sty`; a length shows by its name.
#[test]
fn an_options_effects_read_as_a_package_author_says_them() {
    let rows = model("fmrel");
    let any = row(&rows, "fmrel/*");
    assert!(any["errors"].as_array().is_some_and(Vec::is_empty), "{any:#?}");
    assert!(any["file"].as_str().is_some_and(|f| f.ends_with("fmrel.sty")), "{any:#?}");
    let print = row(&rows, "fmrel/print");
    assert!(has(print, "implies", "fmrel/final") && has(print, "implies", "fmrel/mono"), "{print:#?}");
    assert_eq!(print["applies"], serde_json::json!([]), "{print:#?}");
    let german = row(&rows, "fmrel/german");
    assert_eq!(german["passes"], serde_json::json!(["babel: ngerman"]), "{german:#?}");
    assert!(has(row(&rows, "fmrel/wide"), "group", "\\fmrel@width"), "{rows:#?}");
    let text = format!("{rows:?}");
    for raw in ["if:", "Int(", "Dimen(", "Primitive(", "Tok", "\u{2}", "opt@"] {
        assert!(!text.contains(raw), "{raw} is satex's own spelling in {text}");
    }
}

/// A name every body defines before it reads it (`\def\fmrel@tmp{x}\ifx\fmrel@tmp…`) carries nothing from one
/// option to the next: it groups none. Pins hyperref's `\Hy@tempa` as a group of forty options.
#[test]
fn scratch_macros_group_no_options() {
    let rows = model("fmrel");
    let groups = |f: &str| format!("{}", row(&rows, f)["group"]);
    assert!(!groups("fmrel/wide").contains("fmrel@tmp"), "{}", groups("fmrel/wide"));
    assert!(has(row(&rows, "fmrel/wide"), "overrides", "fmrel/narrow"), "{rows:#?}");
}

/// The code after `\ProcessOptions` acts on what an option stored, so it is part of what the option does, though
/// no document gave the option: `draft` loads fmdep and defines `\fmrel@note` otherwise (pdflatex:
/// `[draft]` loads fmdep.sty), and with `mono` the load errs ("draft needs color") though neither does alone.
/// What is left to `\begin{document}` counts too.
#[test]
fn an_option_acts_through_the_rest_of_the_load() {
    let rows = model("fmrel");
    let draft = row(&rows, "fmrel/draft");
    assert!(has(draft, "loads", "fmdep") && has(draft, "governs", "\\fmrel@note"), "{draft:#?}");
    assert!(draft["errors"].as_array().is_some_and(Vec::is_empty), "{draft:#?}");
    assert!(has(draft, "excludes", "fmrel/mono"), "{draft:#?}");
    assert!(!has(draft, "excludes", "fmrel/final") && !has(draft, "excludes", "fmrel/color"), "{draft:#?}");
    assert!(has(row(&rows, "fmrel/wide"), "governs", "\\fmrel@late"), "{rows:#?}");
    assert_eq!(row(&rows, "fmrel/final")["loads"], serde_json::json!([]));
}

/// Both values of a switch and every value of a choice are tried. `frame=false` loads fmdep, which setting
/// `frame` alone never shows: a switch whose `false` does more than undo `true` has both values below it.
#[test]
fn every_value_of_a_key_is_tried() {
    let rows = model("fmrel");
    let off = row(&rows, "fmrel/frame/false");
    assert_eq!((&off["kind"], &off["parent"]), (&"choice".into(), &"fmrel/frame".into()));
    assert!(has(off, "loads", "fmdep"), "{off:#?}");
    assert!(!has(row(&rows, "fmrel/frame"), "loads", "fmdep"), "{rows:#?}");
    // a plain switch stays one feature
    let rows = model("fmxkv");
    assert!(!rows.iter().any(|r| r["feature"] == "fmxkv/shadow/false"), "{rows:#?}");
    let uvl = satex::queries::features::render(&rows, false);
    for value in ["left", "center"] {
        assert!(uvl.contains(&format!("\"fmxkv/align/{value}\"")), "{value} in\n{uvl}");
    }
}

/// No pair of options is left out in silence. The last of 60 options conflicts with the first 59, each through a
/// switch of its own: more pairs that touch than the 400 a cap once let through. With `limits.feature_steps`
/// too low, the options say how many they were not tried with.
#[test]
fn no_pair_is_left_out_in_silence() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("feature-pairs"));
    let (mut sty, n) = (String::from("\\ProvidesPackage{fmmany}\n"), 60);
    let name = |i: usize| format!("o{}{}", (b'a' + (i / 26) as u8) as char, (b'a' + (i % 26) as u8) as char);
    for i in 0..n {
        let o = name(i);
        sty.push_str(&format!("\\newif\\iffmm@{o}\n"));
        let all: String = (0..i).map(|j| format!("\\iffmm@{}\\fmm@count\\fi", name(j))).collect();
        let clash = if i + 1 == n { "\\PackageError{fmmany}{clash}{}" } else { "" };
        sty.push_str(&format!("\\DeclareOption{{{o}}}{{\\fmm@{o}true\\def\\fmm@count{{{clash}}}{all}}}\n"));
    }
    std::fs::write(dir.join("fmmany.sty"), sty + "\\ProcessOptions\\relax\n").expect("fmmany.sty");
    let source = "\\documentclass{article}\n\\usepackage{fmmany}\n\\begin{document}\n\\end{document}\n";
    let mut cfg = satex::project::config::Config { record_arguments: true, ..crate::support::discover(&dir) };
    let rows = |cfg: &satex::project::config::Config| {
        let analysis = Machine::analyze(source, Some(&dir.join("main.tex")), cfg);
        satex::queries::features::feature_model(&analysis, &["fmmany".to_string()]).expect("fmmany")
    };
    let found = rows(&cfg);
    let last = row(&found, &format!("fmmany/{}", name(n - 1)));
    assert_eq!(last["excludes"].as_array().map(Vec::len), Some(n - 1), "{last:#?}");
    assert!(found.iter().all(|r| !r.contains_key("note")), "every pair was tried");
    cfg.limits.feature_steps = 1;
    let found = rows(&cfg);
    let last = row(&found, &format!("fmmany/{}", name(n - 1)));
    assert!(last["note"].as_str().is_some_and(|n| n.contains("limits.feature_steps")), "{last:#?}");
    // each option's own run counts too: hyperref's alone took minutes no limit held
    let said = |r: &Record| r.get("note").and_then(Json::as_str).is_some_and(|n| n.contains("its own run"));
    assert!(found.iter().all(|r| said(r) && r["effects"] == "unknown"), "{found:#?}");
}

/// What an option does hangs on no option tried before it, and its last command does what it does in a document.
/// Four options of one code are four equal rows: the third once raised LaTeX's `Missing \begin{document}`, as
/// all ran in one machine. Each loads fmtail, from beside the document wherever satex runs: a `\RequirePackage`
/// at the end of an option's code found no next token to look at and loaded nothing. `more` adds to a list
/// (`\edef\x{\x,…}`), which is state and no temporary.
#[test]
fn options_of_one_code_act_alike() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("feature-alike"));
    let mut sty = String::from("\\ProvidesPackage{fmalike}\n\\def\\fmalike@list{x}\n");
    let names = ["one", "two", "three", "four"];
    for o in names {
        sty.push_str(&format!("\\DeclareOption{{{o}}}{{\\RequirePackage{{fmtail}}}}\n"));
    }
    sty.push_str("\\DeclareOption{more}{\\edef\\fmalike@list{\\fmalike@list,more}}\n\\ProcessOptions\\relax\n");
    std::fs::write(dir.join("fmalike.sty"), sty).expect("fmalike.sty");
    std::fs::write(dir.join("fmtail.sty"), "\\ProvidesPackage{fmtail}\n").expect("fmtail.sty");
    let source = "\\documentclass{article}\n\\usepackage{fmalike}\n\\begin{document}\n\\end{document}\n";
    let cfg = satex::project::config::Config { record_arguments: true, ..crate::support::discover(&dir) };
    let analysis = Machine::analyze(source, Some(&dir.join("main.tex")), &cfg);
    let rows = satex::queries::features::feature_model(&analysis, &["fmalike".to_string()]).expect("fmalike");
    for o in names {
        let r = row(&rows, &format!("fmalike/{o}"));
        assert_eq!(r["loads"], serde_json::json!(["fmtail"]), "{r:#?}");
        assert_eq!((&r["errors"], &r["effects"]), (&serde_json::json!([]), &"exact".into()), "{r:#?}");
    }
    assert!(has(row(&rows, "fmalike/more"), "value", "\\fmalike@list=x"), "{rows:#?}");
}

/// The table names the feature each row is about, and the queries whose fields the usual columns miss name
/// theirs. Pins rows of `option` and `\ifmy@draft=true` that never said which option.
#[test]
fn a_table_shows_its_rows_subject() {
    use satex::cli::format::Format;
    use satex::queries::query::Query;
    let rows = model("fmopts");
    let links = satex::cli::render::Links(false);
    let text = Format::Text.render_owned(rows.clone(), links, "", Query::FeatureModel.columns());
    let csv = Format::Csv.render_owned(rows, links, "", Query::FeatureModel.columns());
    // a terminal's bold stands before the first heading
    let head = text.lines().next().unwrap_or_default();
    let first = head.split_whitespace().next().unwrap_or_default();
    assert!(first.contains("feature") && text.contains("fmopts/strict"), "{text}");
    assert!(csv.lines().next().is_some_and(|l| l.contains("implies") && l.contains("excludes")), "{csv}");
    for (query, subject) in [(Query::Keys, "key"), (Query::Recursion, "cycle"), (Query::Dependencies, "options")] {
        assert!(query.columns().contains(&subject), "{subject}");
    }
}

/// The UVL is UVL: quoted names hold no quote or dot, strings no quote and are not empty, and each feature
/// stands once. Pins `default ''`, `\'` in a default and a `constraints` section of comments alone, which
/// the grammar refuses.
#[test]
fn uvl_follows_its_grammar() {
    for package in ["fmopts", "fmkv", "fmpgf", "fmlkeys", "fmxkv", "fmgrp", "fmrel"] {
        let uvl = satex::queries::features::render(&model(package), false);
        let (tree, rules) = uvl.split_once("constraints\n").unwrap_or((&uvl, ""));
        let mut seen = std::collections::BTreeSet::new();
        for line in tree.lines().map(str::trim).filter(|l| l.contains('"') && !l.starts_with("//")) {
            let name = line.split('"').nth(1).expect("a quoted name");
            assert!(seen.insert(name) && !name.contains('.') && !name.is_empty(), "{line}\n{uvl}");
            let attributes = line.rsplit('"').next().unwrap_or_default();
            assert!(!attributes.contains("''") && attributes.matches('\'').count() % 2 == 0, "{line}");
        }
        let real: Vec<&str> = rules.lines().filter(|l| !l.trim().starts_with("//")).collect();
        assert!(!uvl.contains("constraints\n") || !real.is_empty(), "{uvl}");
        for name in real.iter().flat_map(|l| l.split(" // ").next().unwrap_or_default().split('"').skip(1).step_by(2)) {
            assert!(seen.contains(name), "{name} is no feature\n{uvl}");
        }
    }
}

/// A name with a line end is one name: written as it is, what follows would be a line of the model of its own.
#[test]
fn a_name_starts_no_line_of_the_model() {
    let mut rows = model("fmgrp");
    for r in &mut rows {
        r.insert("group".into(), serde_json::json!(["g\n    evil"]));
    }
    let uvl = satex::queries::features::render(&rows, false);
    assert!(uvl.contains("evil") && !uvl.lines().any(|l| l.trim().starts_with("evil")), "{uvl}");
}

/// What a package offers is read off the run that loads it alone, so asking again reads it back, and
/// editing the package asks its runs anew. Bug pinned: every query made all trial runs again (geometry 7 s twice).
#[test]
fn a_model_asked_again_runs_no_package_and_an_edit_runs_it() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("fmodel-kept"));
    let package = |switch: &str| {
        let text = format!("\\ProvidesPackage{{fmkept}}\n\\DeclareOption{{{switch}}}{{}}\n\\ProcessOptions\\relax\n");
        std::fs::write(dir.join("fmkept.sty"), text).expect("the package");
    };
    let asked = || {
        let mut cfg = satex::project::config::Config { record_arguments: true, ..crate::support::discover(&dir) };
        // tests keep no whole run by default, and a cache inside the project would change the folder the run read
        cfg.cache.document = true;
        cfg.cache.dir = Some(crate::support::tmp_root().join("fmodel-kept-cache"));
        crate::support::seed_kernel(&cfg);
        let source = "\\documentclass{article}\n\\usepackage{fmkept}\n\\begin{document}\n\\end{document}\n";
        let analysis = Machine::analyze(source, Some(&dir.join("main.tex")), &cfg);
        let rows = satex::queries::features::feature_model(&analysis, &["fmkept".to_string()]).expect("found");
        let ran = analysis.timings.makes().iter().any(|(what, _)| *what == "feature-model packages run");
        (serde_json::to_string(&rows).expect("rows"), ran)
    };
    package("first");
    let (first, ran) = asked();
    assert!(ran, "nothing is kept yet");
    assert_eq!(asked(), (first.clone(), false), "the same answer from the kept one");
    package("second");
    let (edited, ran) = asked();
    assert!(ran && edited.contains("fmkept/second") && !edited.contains("fmkept/first"), "{edited}");
}

fn hooked() -> Vec<Record> {
    let source = "\\documentclass{article}\\usepackage{fmhook}\\begin{document}\\end{document}";
    model_of(source, "hooked.tex", Some("fmhook")).expect("the package is found")
}

/// An option runs while its file loads: what it leaves for the end of the load runs, and excludes nothing.
#[test]
fn an_option_is_tried_as_the_load_runs_it() {
    let rows = hooked();
    let late = row(&rows, "fmhook/late");
    assert!(late["errors"].as_array().is_some_and(Vec::is_empty), "{late:#?}");
    assert!(late["excludes"].as_array().is_some_and(Vec::is_empty), "{late:#?}");
    assert!(late["changes"][0]["from"] == "old" && late["changes"][0]["to"] == "late", "{late:#?}");
}

/// A register each option sets and reads for itself is no state: the two override nothing of each other.
#[test]
fn a_scratch_register_makes_no_override() {
    let rows = hooked();
    let wide = row(&rows, "fmhook/wide");
    assert!(!has(wide, "overrides", "fmhook/tall"), "{wide:#?}");
}

/// pgf stores a marker as the default of a key that needs a value: it is no default.
#[test]
fn a_required_value_is_said_not_given_as_a_default() {
    let rows = hooked();
    let name = row(&rows, "/fmhook/name");
    assert!(name["value_required"] == true && name["default"].is_null(), "{name:#?}");
}

/// An option that writes what holds anyway is where the package starts, though no `\ExecuteOptions` ran it.
#[test]
fn an_option_that_changes_nothing_is_initial() {
    let rows = hooked();
    assert_eq!(row(&rows, "fmhook/kept")["initial"], true, "{rows:#?}");
    assert_eq!(row(&rows, "fmhook/left")["initial"], false, "{rows:#?}");
}

/// Of two options that replace what the other set the later declared wins, whatever the order given; one that
/// swaps what is there replaces nothing.
#[test]
fn the_later_declared_option_wins_and_a_transforming_one_rivals_none() {
    let rows = hooked();
    let small = row(&rows, "fmhook/small");
    assert!(has(small, "overrides", "fmhook/big") && has(small, "beats", "fmhook/big"), "{small:#?}");
    assert_eq!(small["wins"], "declared later", "{small:#?}");
    assert!(!has(row(&rows, "fmhook/turned"), "overrides", "fmhook/big"), "{rows:#?}");
}

/// inputenc's `\DeclareOption*` reads the name of an encoding: tried with unknown text, its run raises "Missing
/// number", which no document raises that names one. So the row claims no error and says why.
#[test]
fn an_error_of_an_unknown_value_is_not_claimed() {
    let source = "\\documentclass{article}\\usepackage{inputenc}\\begin{document}\\end{document}";
    let rows = model_of(source, "encoded.tex", Some("inputenc")).expect("the package is found");
    let any = row(&rows, "inputenc/*");
    assert!(any["errors"].as_array().is_some_and(Vec::is_empty), "{any:#?}");
    assert!(any["note"].as_str().is_some_and(|note| note.contains("unknown value")), "{any:#?}");
}
