use std::path::{Path, PathBuf};

use satex::analysis::machine::{Analysis, Machine};
use satex::queries::query::Record;
use serde_json::Value as Json;

fn model(package: &str) -> Vec<Record> {
    let dir: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fmodel");
    let path = dir.join("main.tex");
    let source = std::fs::read_to_string(&path).expect("main.tex");
    let cfg = satex::project::config::Config { record_arguments: true, ..crate::support::discover(&dir) };
    let analysis: Analysis = Machine::analyze(&source, Some(&path), &cfg);
    satex::queries::features::feature_model(&analysis, &[package.to_string()]).expect("the package is found")
}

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

#[test]
fn latex_options_imply_override_and_exclude() {
    let rows = model("fmopts");
    assert!(has(row(&rows, "fmopts/fast"), "implies", "fmopts/draft"), "{rows:#?}");
    assert!(has(row(&rows, "fmopts/draft"), "overrides", "fmopts/final"), "{rows:#?}");
    assert!(has(row(&rows, "fmopts/draft"), "sets", "\\iffm@draft=true"), "{rows:#?}");
    assert!(has(row(&rows, "fmopts/strict"), "excludes", "fmopts/draft"), "{rows:#?}");
    assert!(row(&rows, "fmopts/strict")["errors"].as_array().is_some_and(Vec::is_empty), "strict alone errs");
    row(&rows, "fmopts/*");
}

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

#[test]
fn an_alias_option_applies_the_key_it_sets() {
    let rows = model("fmkv");
    let alias = row(&rows, "fmkv/a5paper");
    assert!(has(alias, "implies", "fmkv/paper"), "{alias:#?}");
    assert!(has(alias, "applies", "fmkv/paper=a5"), "{alias:#?}");
}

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

#[test]
fn xkeyval_keys_are_options() {
    let rows = model("fmxkv");
    for key in ["fmxkv/shadow", "fmxkv/align", "fmxkv/border"] {
        assert_eq!(row(&rows, key)["kind"], "option", "{key}");
    }
    assert_eq!(row(&rows, "fmxkv/border")["default"], "1pt");
}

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

#[test]
fn a_key_set_twice_holds_its_last_value() {
    let rows = model("fmkv");
    let paper = row(&rows, "fmkv/paper");
    assert!(has(paper, "value", "\\fmkv@paper=letter"), "{paper:#?}");
    assert!(paper["applied"].as_array().is_some_and(|a| a.len() >= 2), "{paper:#?}");
    assert_eq!(paper["may"], false);
}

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
    assert!(uvl.contains("\"fmgrp/12pt\" over \"fmgrp/11pt\" over \"fmgrp/10pt\""), "{uvl}");
}

#[test]
fn a_load_only_key_is_marked_not_an_error() {
    let rows = model("fmload");
    let draft = row(&rows, "fmload/draft");
    assert_eq!(draft["usage"], "load", "{draft:#?}");
    assert!(draft["errors"].as_array().is_some_and(Vec::is_empty), "{draft:#?}");
    let wrote = draft["value"]
        .as_array()
        .is_some_and(|v| v.iter().any(|v| v.as_str().is_some_and(|v| v.starts_with("\\fmload@mode="))));
    assert!(wrote, "{draft:#?}");
    assert_eq!(row(&rows, "fmload/wide")["usage"], Json::Null);
}

#[test]
fn a_package_an_option_loads_is_read_in_its_trial() {
    let rows = model("fmlate");
    let per = row(&rows, "fmlate/per");
    assert!(per["errors"].as_array().is_some_and(Vec::is_empty), "{per:#?}");
    assert!(has(per, "loads", "fmlatedep"), "{per:#?}");
}

#[test]
fn an_error_is_claimed_as_the_document_with_the_option_raises_it() {
    let rows = model("fmlate");
    let early = row(&rows, "fmlate/early");
    assert!(early["errors"].as_array().is_some_and(Vec::is_empty), "{early:#?}");
    let bad = row(&rows, "fmlate/bad");
    assert!(bad["errors"].as_array().is_some_and(|e| !e.is_empty()), "{bad:#?}");
}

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

#[test]
fn an_option_governs_the_code_under_its_switch() {
    let rows = model("fmgov");
    let draft = row(&rows, "fmgov/draft");
    assert!(has(draft, "loads", "fmdep"), "{draft:#?}");
    assert!(has(draft, "governs", "\\fmgov@mode"), "{draft:#?}");
    assert!(!has(row(&rows, "fmgov/final"), "loads", "fmdep"), "{rows:#?}");
}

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

#[test]
fn scratch_macros_group_no_options() {
    let rows = model("fmrel");
    let groups = |f: &str| format!("{}", row(&rows, f)["group"]);
    assert!(!groups("fmrel/wide").contains("fmrel@tmp"), "{}", groups("fmrel/wide"));
    assert!(has(row(&rows, "fmrel/wide"), "overrides", "fmrel/narrow"), "{rows:#?}");
}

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

#[test]
fn every_value_of_a_key_is_tried() {
    let rows = model("fmrel");
    let off = row(&rows, "fmrel/frame/false");
    assert_eq!((&off["kind"], &off["parent"]), (&"choice".into(), &"fmrel/frame".into()));
    assert!(has(off, "loads", "fmdep"), "{off:#?}");
    assert!(!has(row(&rows, "fmrel/frame"), "loads", "fmdep"), "{rows:#?}");
    let rows = model("fmxkv");
    assert!(!rows.iter().any(|r| r["feature"] == "fmxkv/shadow/false"), "{rows:#?}");
    let uvl = satex::queries::features::render(&rows, false);
    for value in ["left", "center"] {
        assert!(uvl.contains(&format!("\"fmxkv/align/{value}\"")), "{value} in\n{uvl}");
    }
}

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
    let said = |r: &Record| r.get("note").and_then(Json::as_str).is_some_and(|n| n.contains("its own run"));
    assert!(found.iter().all(|r| said(r) && r["effects"] == "unknown"), "{found:#?}");
}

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

#[test]
fn a_table_shows_its_rows_subject() {
    use satex::cli::format::Format;
    use satex::queries::query::Query;
    let rows = model("fmopts");
    let links = satex::cli::render::Links(false);
    let text = Format::Text.render_owned(rows.clone(), links, "", Query::FeatureModel.columns());
    let csv = Format::Csv.render_owned(rows, links, "", Query::FeatureModel.columns());
    let head = text.lines().next().unwrap_or_default();
    let first = head.split_whitespace().next().unwrap_or_default();
    assert!(first.contains("feature") && text.contains("fmopts/strict"), "{text}");
    assert!(csv.lines().next().is_some_and(|l| l.contains("implies") && l.contains("excludes")), "{csv}");
    for (query, subject) in [(Query::Keys, "key"), (Query::Recursion, "cycle"), (Query::Dependencies, "options")] {
        assert!(query.columns().contains(&subject), "{subject}");
    }
}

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

#[test]
fn a_name_starts_no_line_of_the_model() {
    let mut rows = model("fmgrp");
    for r in &mut rows {
        r.insert("group".into(), serde_json::json!(["g\n    evil"]));
    }
    let uvl = satex::queries::features::render(&rows, false);
    assert!(uvl.contains("evil") && !uvl.lines().any(|l| l.trim().starts_with("evil")), "{uvl}");
}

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

#[test]
fn an_option_is_tried_as_the_load_runs_it() {
    let rows = hooked();
    let late = row(&rows, "fmhook/late");
    assert!(late["errors"].as_array().is_some_and(Vec::is_empty), "{late:#?}");
    assert!(late["excludes"].as_array().is_some_and(Vec::is_empty), "{late:#?}");
    assert!(late["changes"][0]["from"] == "old" && late["changes"][0]["to"] == "late", "{late:#?}");
}

#[test]
fn a_scratch_register_makes_no_override() {
    let rows = hooked();
    let wide = row(&rows, "fmhook/wide");
    assert!(!has(wide, "overrides", "fmhook/tall"), "{wide:#?}");
}

#[test]
fn a_required_value_is_said_not_given_as_a_default() {
    let rows = hooked();
    let name = row(&rows, "/fmhook/name");
    assert!(name["value_required"] == true && name["default"].is_null(), "{name:#?}");
}

#[test]
fn an_option_the_package_executes_is_initial_by_any_command() {
    let rows = model("fmxdef");
    // `\ExecuteOptionsX`, and what it set is read by a load after `\ProcessOptionsX`
    assert_eq!(row(&rows, "fmxdef/10pt")["initial"], true, "{rows:#?}");
    assert_eq!(row(&rows, "fmxdef/11pt")["initial"], false, "{rows:#?}");
}

#[test]
fn an_option_that_changes_nothing_is_initial() {
    let rows = hooked();
    assert_eq!(row(&rows, "fmhook/kept")["initial"], true, "{rows:#?}");
    assert_eq!(row(&rows, "fmhook/left")["initial"], false, "{rows:#?}");
}

#[test]
fn the_later_declared_option_wins_and_a_transforming_one_rivals_none() {
    let rows = hooked();
    let small = row(&rows, "fmhook/small");
    assert!(has(small, "overrides", "fmhook/big") && has(small, "beats", "fmhook/big"), "{small:#?}");
    assert_eq!(small["wins"], "declared later", "{small:#?}");
    assert!(!has(row(&rows, "fmhook/turned"), "overrides", "fmhook/big"), "{rows:#?}");
}

#[test]
fn an_error_of_an_unknown_value_is_not_claimed() {
    let source = "\\documentclass{article}\\usepackage{inputenc}\\begin{document}\\end{document}";
    let rows = model_of(source, "encoded.tex", Some("inputenc")).expect("the package is found");
    let any = row(&rows, "inputenc/*");
    assert!(any["errors"].as_array().is_some_and(Vec::is_empty), "{any:#?}");
    assert!(any["note"].as_str().is_some_and(|note| note.contains("unknown value")), "{any:#?}");
}

fn alone(package: &str) -> Vec<Record> {
    let source = format!("\\documentclass{{article}}\\usepackage{{{package}}}\\begin{{document}}\\end{{document}}");
    model_of(&source, &format!("{package}-alone.tex"), Some(package)).expect("the package is found")
}

/// tex.web § 232: a register starts at zero.
#[test]
fn a_register_that_was_never_assigned_holds_zero() {
    let rows = alone("fmsetup");
    let size = row(&rows, "fmsetup/size");
    assert_eq!(size["value"], serde_json::json!(["\\fmsetup@size=0"]), "{size:#?}");
    assert_eq!(size["changes"][0]["from"], "0", "{size:#?}");
}

/// pdflatex refuses `\usepackage[stop]{fmsetup}`, `\usepackage[wide]{fmlset}` and `\usepackage[wide]{fmpgfset}`.
#[test]
fn a_key_the_load_does_not_look_up_is_no_option() {
    let kinds = |package: &str| -> std::collections::BTreeMap<String, String> {
        let text = |r: &Record, field: &str| r[field].as_str().unwrap_or_default().to_string();
        alone(package).iter().map(|r| (text(r, "feature"), text(r, "kind"))).collect()
    };
    let keyval = kinds("fmsetup");
    assert_eq!((&*keyval["fmsetup/size"], &*keyval["fmsetup/plain"]), ("option", "option"), "{keyval:?}");
    assert_eq!(keyval["fmsetup/FMX/stop"], "key", "{keyval:?}");
    let l3keys = kinds("fmlset");
    assert_eq!(l3keys["fmlset/wide"], "key", "{l3keys:?}");
    let pgfkeys = kinds("fmpgfset");
    assert_eq!(pgfkeys["/fmpgfset/wide"], "key", "{pgfkeys:?}");
}

/// pdflatex: `\usepackage[log,names]{fmonly}` passes in both orders.
#[test]
fn a_load_only_key_excludes_no_key_that_reads_what_it_wrote() {
    let rows = alone("fmonly");
    for feature in ["fmonly/log", "fmonly/names"] {
        let key = row(&rows, feature);
        assert_eq!(
            (&key["excludes"], &key["may_exclude"]),
            (&serde_json::json!([]), &serde_json::json!([])),
            "{key:#?}"
        );
    }
}

/// `\ProcessOptions` runs the options as the package declares them, its star and a key list as they are given.
#[test]
fn the_written_model_says_which_option_wins() {
    let uvl = |package: &str| satex::queries::features::render(&model(package), false);
    let text = uvl("fmrel");
    let line = text.lines().find(|l| l.contains("one holds") && l.contains("draft")).unwrap_or_default();
    let order = ["in whatever order given", "fmrel/final", " over ", "fmrel/draft"].map(|part| line.find(part));
    assert!(order.iter().all(Option::is_some) && order.is_sorted(), "{text}");
    let text = uvl("fmpgf");
    assert!(!text.contains("in whatever order given"), "{text}");
}
