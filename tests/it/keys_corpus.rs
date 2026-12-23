//! One small document per key system (tests/fixtures/keys): kvoptions, a declaring wrapper over keyval
//! (as KOMA's `\DefineFamilyKey`), options declared in a loop (as babel's), l3keys package options (one in a
//! module named unlike its package), `\ExecuteOptions` defaults, a setter dispatching through a scratch
//! macro (as `\KOMAoptions`), and pgfkeys handlers. Each package's options and each setter's keys must come out complete, with
//! choices, defaults and value rules, whatever system declared them. Pins the sweep of 2026-12-22,
//! where keys declared through wrappers were missing while plain `\DeclareOption` worked.

use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, Load, Texmf};
use serde_json::{Value as Json, json};
use std::path::PathBuf;

type Row = serde_json::Map<String, Json>;

fn corpus() -> Analysis {
    run_file(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/keys/corpus.tex"))
}

/// The run of `document` with its packages loaded and arguments recorded.
fn run_file(document: &std::path::Path) -> Analysis {
    let source = std::fs::read_to_string(document).unwrap();
    let cfg = Config {
        record_arguments: true,
        load: Load { packages: true, format: true, ..Default::default() },
        texmf: Texmf { kpsewhich: true, ..Default::default() },
        ..crate::support::bare()
    };
    Machine::analyze(&source, Some(document), &cfg)
}

/// The last part of each row's key, sorted.
fn keys(rows: &[Row]) -> Vec<String> {
    let mut keys: Vec<String> =
        rows.iter().filter_map(|r| Some(r["key"].as_str()?.rsplit('/').next()?.to_string())).collect();
    keys.sort();
    keys
}

fn field(rows: &[Row], key: &str, field: &str) -> Json {
    let row = rows.iter().find(|r| r["key"].as_str().is_some_and(|k| k.rsplit('/').next() == Some(key)));
    row.unwrap_or_else(|| panic!("{key} missing: {rows:?}")).get(field).cloned().unwrap_or_default()
}

/// Every package's options, as `controls` offers them: given ones marked, all others listed.
#[test]
fn each_key_system_offers_its_package_options() {
    let analysis = corpus();
    let rows = satex::queries::query::controls_of(&analysis, &[], true);
    let offers = |package: &str| {
        let row = rows.iter().find(|r| r["tag"] == "offers" && r["name"] == package);
        let value = row.unwrap_or_else(|| panic!("no offers row for {package}"))["value"].as_str().unwrap();
        let mut names: Vec<String> = value.split(", ").map(|n| n.trim_end_matches(" (given)").to_string()).collect();
        names.sort();
        names
    };
    assert_eq!(offers("kvo"), ["color", "draft", "final", "hide"]);
    assert_eq!(offers("fam"), ["paper", "size"]);
    assert_eq!(offers("lng"), ["english", "french", "main", "ngerman"]);
    assert_eq!(offers("l3k"), ["draft", "level", "mode", "width"]);
    // `\ProcessKeyOptions[lmx]` stores the module as the package's option handler (pdflatex: `\opt@handler@l3m.sty`)
    assert_eq!(offers("l3m"), ["on"]);
}

/// The options a package runs itself (`\ExecuteOptions{a,c}`) are its defaults, marked as such after the
/// given ones: pdflatex defines `\exo@a` and `\exo@c` with only `b` given. Pins the sweep rows where
/// article's letterpaper, 10pt, oneside showed no mark.
#[test]
fn executed_options_are_marked_default() {
    let analysis = corpus();
    let rows = satex::queries::query::controls_of(&analysis, &[], true);
    let row = rows.iter().find(|r| r["tag"] == "offers" && r["name"] == "exo").expect("offers row for exo");
    assert_eq!(row["value"], "b (given), a (default), c (default)");
}

/// xkeyval keeps `\DeclareOptionX` options in the family named by the file (`xko.sty`): the package's
/// other family holds keys, which pdflatex refuses as options ("Unknown option `size'"). A choice key's
/// first run hands on its definition text (`##1`), which is no initial value.
#[test]
fn xkeyval_options_are_the_file_family() {
    let analysis = corpus();
    let rows = satex::queries::query::controls_of(&analysis, &[], true);
    let row = rows.iter().find(|r| r["tag"] == "offers" && r["name"] == "xko").expect("offers row for xko");
    assert_eq!(row["value"], "color (given)");
    let keys = satex::queries::query::all_keys(&analysis, Some("xko/"));
    let shape = keys.iter().find(|k| k["key"] == "xko/shape").expect("xko/shape");
    assert!(shape.get("initial").is_none_or(|v| v.is_null()), "{shape:?}");
}

/// A setter whose code hands its keys to `\setkeys` through a scratch macro (`\@tempb`, as `\KOMAoptions`,
/// beamer's `frame` and `\chemsetup` do) still lists the keys of the family its calls looked up, and so
/// does the environment whose `\begin` ran it. The static call graph stops at scratch macros: only the
/// run ties a call to the keys it read.
#[test]
fn setter_through_scratch_macro_lists_the_keys_it_read() {
    let analysis = corpus();
    let options = |cmd: &str| satex::queries::query::options(&analysis, cmd);
    assert_eq!(keys(&options("dspset")), ["alpha", "beta"]);
    assert_eq!(keys(&options("dspbox")), ["alpha", "beta"]);
    assert_eq!(field(&options("dspset"), "beta", "default"), "on");
}

/// What pgfkeys handlers make of a key, read off the code they stored (pdflatex's `\meaning`s): `.store in`
/// the macro it sets, `.forward to` the key it passes the value on to, `.link` the key whose value it reads,
/// and `.search also` the paths the family's unknown handler tries.
#[test]
fn pgf_handlers_name_their_target() {
    let analysis = corpus();
    let pgf = satex::queries::query::options(&analysis, "pgk");
    assert_eq!((field(&pgf, "size", "kind"), field(&pgf, "size", "target")), (json!("store in"), json!("\\pgk@size")));
    assert_eq!(
        (field(&pgf, "colour", "kind"), field(&pgf, "colour", "target")),
        (json!("forward to"), json!("/pgk/color"))
    );
    assert_eq!((field(&pgf, "gap", "kind"), field(&pgf, "gap", "target")), (json!("link"), json!("/pgk/sep")));
    // `.style n args={2}` stores a style that reads two values (pdflatex: `\pgfk@/pgk/pair/.@args` is `#1#2`)
    assert_eq!(field(&pgf, "pair", "kind"), json!("style args"));
    let unknown = satex::queries::query::pgfkeys(&analysis, Some("/pgk/.unknown"));
    assert_eq!(
        (field(&unknown, ".unknown", "kind"), field(&unknown, ".unknown", "target")),
        (json!("search also"), json!(["/pgkx"]))
    );
}

/// Every setter's keys, as `options` gives them, with the fields a feature model needs.
#[test]
fn each_key_system_lists_its_setter_keys_with_fields() {
    let analysis = corpus();
    let options = |cmd: &str| satex::queries::query::options(&analysis, cmd);
    assert_eq!(keys(&options("kvosetup")), ["color", "draft", "final", "hide"]);
    assert_eq!(keys(&options("famoptions")), ["paper", "size"]);

    let l3 = options("lk");
    assert_eq!(keys(&l3), ["draft", "level", "mode", "width"]);
    assert_eq!(field(&l3, "draft", "choices"), json!(["false", "true"]));
    assert_eq!(field(&l3, "mode", "choices"), json!(["fast", "slow"]));
    assert_eq!(field(&l3, "width", "argument"), "required");
    assert_eq!(field(&l3, "level", "default"), "3");
    // `.initial:n` runs the key while the package loads: its value before the document's `mode=slow`
    assert_eq!(field(&l3, "mode", "initial"), "fast");

    let pgf = options("pgk");
    // `family` is the value `.is family` stores at `/pgk/family`, a key pdflatex finds defined too
    assert_eq!(
        keys(&pgf),
        ["color", "colour", "draft", "extra", "family", "gap", "mode", "north", "pair", "sep", "size", "south"]
    );
    assert_eq!(field(&pgf, "mode", "choices"), json!(["fast", "slow"]));
    assert_eq!(field(&pgf, "draft", "choices"), json!(["true", "false"]));
    assert_eq!(field(&pgf, "size", "argument"), "required");
    assert_eq!(field(&pgf, "sep", "initial"), "2pt");
}

/// The feature-model fixtures (`tests/fixtures/fmodel`, one package per key system) through the key
/// record, checked against pdflatex (`\usepackage[shadow,align=left,border=2pt]{fmxkv}` and
/// `[paper=b5]{fmkv}` load without error): xkeyval keys of the file's family are options, `\ExecuteOptions`
/// marks the default, l3keys' `.initial:n` is the initial value, and a value the document gave is none.
#[test]
fn feature_model_fixtures_offer_their_options() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fmodel");
    let analysis = run_file(&dir.join("main.tex"));
    let rows = satex::queries::query::controls_of(&analysis, &[], true);
    let offers = |name: &str| {
        let row = rows.iter().find(|r| r["tag"] == "offers" && r["name"] == name);
        row.and_then(|r| r["value"].as_str()).unwrap_or_default().to_string()
    };
    assert_eq!(offers("fmopts"), "final (default), draft, fast, strict, * (any other)");
    assert_eq!(offers("fmkv"), "paper (given), a5paper, color, compact, mono");
    assert_eq!(offers("fmlkeys"), "draft, quick, round, sep");
    assert_eq!(offers("fmxkv"), "align, border, shadow");
    let keys = satex::queries::query::all_keys(&analysis, None);
    let initial =
        |key: &str| keys.iter().find(|k| k["key"] == key).map(|k| k.get("initial").cloned().unwrap_or_default());
    assert_eq!(initial("fmlkeys/sep"), Some(serde_json::json!(";")));
    assert_eq!(initial("fmkv/paper"), Some(serde_json::Value::Null));
}

/// A setter called after the load (`\famoptions{size=2}`, as scrartcl's `\KOMAoptions{paper=letter}`)
/// changes package options the load row no longer shows: `controls` lists the call as a row of that
/// package's options, with what it gave. Without it the options in effect look like the load's.
#[test]
fn options_a_setter_sets_later_are_rows() {
    let analysis = corpus();
    let rows = satex::queries::query::controls_of(&analysis, &[], true);
    let later = rows.iter().find(|r| r["tag"] == "option" && r["detail"] == "set later" && r["by"] == "\\famoptions");
    let later = later.unwrap_or_else(|| panic!("no row for \\famoptions: {rows:#?}"));
    assert_eq!(later["name"], "fam");
    assert!(later["value"].as_str().is_some_and(|v| v.contains("size=2")), "{later:#?}");
}
