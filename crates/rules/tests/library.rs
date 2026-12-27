//! The rules as another program uses them. A process of its own: no other test has registered them.

use satex_core::{Config, Machine};

fn config() -> Config {
    let mut config = Config::default();
    (config.load.format, config.load.packages, config.load.classes) = (false, false, false);
    config
}

#[test]
fn a_program_that_registers_nothing_gets_findings() {
    let analysis = Machine::analyze("\\undefinedname\n\\bye\n", None, &config());
    let found = satex_rules::linter::lint(&analysis);
    assert!(found.iter().any(|f| f["code"] == "undefined-control-sequence"), "{found:?}");
}

#[test]
fn every_rule_is_known_by_its_code() {
    let mut codes: Vec<&str> = satex_rules::linter::all().map(|rule| rule.code.as_str()).collect();
    assert!(codes.len() > 100, "{}", codes.len());
    assert!(codes.iter().all(|code| satex_reports::linter::explanation(code).is_some()));
    codes.sort_unstable();
    let count = codes.len();
    codes.dedup();
    assert_eq!(codes.len(), count, "two rules share a code");
}
