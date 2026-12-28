//! Magic comments that suppress findings: `% satex-disable-next-line CODE`, `-line`, `-file`, and
//! `disable`/`enable` regions. Without codes they mean all. [`apply`] runs after every rule.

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
    references: &[],
    fixes: &[],
    engines: &[],
    run: |_| {},
}];
