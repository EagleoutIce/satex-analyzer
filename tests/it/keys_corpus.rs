//! One small document per key system (tests/fixtures/keys): kvoptions, a declaring wrapper over keyval
//! (as KOMA's `\DefineFamilyKey`), options declared in a loop (as babel's), l3keys package options, and
//! pgfkeys handlers. Each package's options and each setter's keys must come out complete, with
//! choices, defaults and value rules, whatever system declared them. Pins the sweep of 2026-12-22,
//! where keys declared through wrappers were missing while plain `\DeclareOption` worked.

use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, Load, Texmf};
use serde_json::{Value as Json, json};
use std::path::PathBuf;

type Row = serde_json::Map<String, Json>;

fn corpus() -> Analysis {
    let document = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/keys/corpus.tex");
    let source = std::fs::read_to_string(&document).unwrap();
    let cfg = Config {
        record_arguments: true,
        load: Load { packages: true, format: true, ..Default::default() },
        texmf: Texmf { kpsewhich: true, ..Default::default() },
        ..crate::support::bare()
    };
    Machine::analyze(&source, Some(&document), &cfg)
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

    let pgf = options("pgk");
    // `family` is the value `.is family` stores at `/pgk/family`, a key pdflatex finds defined too
    assert_eq!(keys(&pgf), ["color", "colour", "draft", "extra", "family", "mode", "north", "sep", "size", "south"]);
    assert_eq!(field(&pgf, "mode", "choices"), json!(["fast", "slow"]));
    assert_eq!(field(&pgf, "draft", "choices"), json!(["true", "false"]));
    assert_eq!(field(&pgf, "size", "argument"), "required");
    assert_eq!(field(&pgf, "sep", "initial"), "2pt");
}
