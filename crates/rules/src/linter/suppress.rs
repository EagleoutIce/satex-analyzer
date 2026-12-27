//! Magic comments that suppress findings, read from the document's own text: `% satex-disable-next-line
//! CODE[,CODE]` suppresses the line after it, `% satex-disable-line …` (trailing on a line of code)
//! suppresses that line, and `% satex-disable CODE…` / `% satex-enable CODE…` open and close a region.
//! `% satex-disable-file CODE…` suppresses the whole file. Leaving off the codes means every code. A
//! rule's number (`C012`) names it too. [`apply`] runs once, after every rule has produced its
//! findings, so every output format and `--fix` (which relints after each round) see the same set.

use crate::analysis::facts::Code;
use crate::linter::{Category, Rule, Severity};
use satex_reports::linter::suppress as given;
pub use satex_reports::linter::suppress::*;

with_rules! { given:
    fn unknown_finding(path: &str, line: u32, col: u32, code: &str) -> crate::queries::query::Record;
    fn apply(analysis: &crate::analysis::machine::Analysis, records: Vec<crate::queries::query::Record>) -> Vec<crate::queries::query::Record>;
}

pub static RULES: &[Rule] = &[Rule {
    code: Code::UnknownSuppressCode,
    since: "0.1.0",
    category: Category::Style,
    severity: Severity::Warning,
    summary: "suppression names no rule",
    explanation: "\
A `satex-disable…`/`satex-enable` magic comment named a code that
`satex lint --rules` does not list, most often a typo.  It suppresses
nothing, since matching a finding's own code is all these comments do.

Fix by correcting the code, or removing it if the rule was renamed or
never existed.",
    // `suppress::apply` produces the finding while it scans every magic comment for the map. A second,
    // ordinary rule pass would repeat that scan.
    references: &[],
    fixes: &[],
    engines: &[],
    run: |_| {},
}];
