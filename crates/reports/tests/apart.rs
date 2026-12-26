//! The reports without what a program registers. A process of its own: no other test has registered anything.

use satex_core::{Config, Machine};
use satex_reports::queries::{query::Query, request};

fn config() -> Config {
    let mut config = Config::default();
    (config.load.format, config.load.packages, config.load.classes) = (false, false, false);
    config
}

/// A run without rules would look clean.
#[test]
#[should_panic(expected = "no lint rules in this program")]
fn a_lint_without_rules_stops() {
    satex_reports::linter::lint(&Machine::analyze("a\\bye\n", None, &config()));
}

#[test]
fn the_editor_s_plugins_are_absent_without_an_editor() {
    let analysis = Machine::analyze("a\\bye\n", None, &config());
    assert!(request::run(&analysis, Query::TypePlugins).is_empty());
    assert!(!request::run(&analysis, Query::Files).is_empty());
}
