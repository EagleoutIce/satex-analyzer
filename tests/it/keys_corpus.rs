use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, Load, Texmf};
use serde_json::{Value as Json, json};
use std::path::PathBuf;

type Row = serde_json::Map<String, Json>;

fn corpus() -> Analysis {
    run_file(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/keys/corpus.tex"))
}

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
    // pdflatex stores the module as the package's option handler: `\opt@handler@l3m.sty`.
    assert_eq!(offers("l3m"), ["on"]);
}

#[test]
fn executed_options_are_marked_default() {
    let analysis = corpus();
    let rows = satex::queries::query::controls_of(&analysis, &[], true);
    let row = rows.iter().find(|r| r["tag"] == "offers" && r["name"] == "exo").expect("offers row for exo");
    assert_eq!(row["value"], "b (given), a (default), c (default)");
}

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

#[test]
fn setter_through_scratch_macro_lists_the_keys_it_read() {
    let analysis = corpus();
    let options = |cmd: &str| satex::queries::query::options(&analysis, cmd);
    assert_eq!(keys(&options("dspset")), ["alpha", "beta"]);
    assert_eq!(keys(&options("dspbox")), ["alpha", "beta"]);
    assert_eq!(field(&options("dspset"), "beta", "default"), "on");
}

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
    // pdflatex: `\pgfk@/pgk/pair/.@args` is `#1#2`.
    assert_eq!(field(&pgf, "pair", "kind"), json!("style args"));
    let unknown = satex::queries::query::pgfkeys(&analysis, Some("/pgk/.unknown"));
    assert_eq!(
        (field(&unknown, ".unknown", "kind"), field(&unknown, ".unknown", "target")),
        (json!("search also"), json!(["/pgkx"]))
    );
}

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
    assert_eq!(field(&l3, "mode", "initial"), "fast");

    let pgf = options("pgk");
    assert_eq!(
        keys(&pgf),
        ["color", "colour", "draft", "extra", "family", "gap", "mode", "north", "pair", "sep", "size", "south"]
    );
    assert_eq!(field(&pgf, "mode", "choices"), json!(["fast", "slow"]));
    assert_eq!(field(&pgf, "draft", "choices"), json!(["true", "false"]));
    assert_eq!(field(&pgf, "size", "argument"), "required");
    assert_eq!(field(&pgf, "sep", "initial"), "2pt");
}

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

#[test]
fn options_a_setter_sets_later_are_rows() {
    let analysis = corpus();
    let rows = satex::queries::query::controls_of(&analysis, &[], true);
    let later = rows.iter().find(|r| r["tag"] == "option" && r["detail"] == "set later" && r["by"] == "\\famoptions");
    let later = later.unwrap_or_else(|| panic!("no row for \\famoptions: {rows:#?}"));
    assert_eq!(later["name"], "fam");
    assert!(later["value"].as_str().is_some_and(|v| v.contains("size=2")), "{later:#?}");
}
