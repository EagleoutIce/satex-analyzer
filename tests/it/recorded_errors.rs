//! What pdflatex reports, `satex lint` reports: the errors of small documents, recorded from pdflatex's logs.

use satex::analysis::machine::Machine;
use satex::project::config::{Config, Load};

const RECORDED: &str = include_str!("recorded_errors/pdflatex.txt");

fn letters(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
}

#[test]
fn an_error_pdflatex_reports_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let mut wrong = Vec::new();
    for case in RECORDED.split("=== ").skip(1) {
        let (name, rest) = case.split_once('\n').unwrap();
        let at = rest.find("\\documentclass").unwrap();
        let (errors, source) = rest.split_at(at);
        let found: Vec<String> = satex::linter::lint(&Machine::analyze(source, None, &cfg))
            .iter()
            .filter(|r| r["severity"] == "error" && r["origin"] == "document")
            .map(|r| letters(&format!("{} {}", r["code"].as_str().unwrap(), r["message"].as_str().unwrap())))
            .collect();
        // an undefined command is told by its rule's code
        let said = |e: &str| found.iter().any(|f| f.contains(&letters(e).chars().take(22).collect::<String>()));
        let missed: Vec<&str> = errors.lines().map(|e| e.trim_start_matches("! ")).filter(|e| !said(e)).collect();
        if !missed.is_empty() || errors.is_empty() && !found.is_empty() {
            wrong.push(format!("{name}: missed {missed:?}, found {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
