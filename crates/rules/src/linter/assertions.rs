//! The outcomes of `%\satex@assert`, `%\satex@assume` and
//! `%\satex@configure` ([`crate::analysis::machine::directive`]), joined over every
//! path that read them.

use crate::analysis::facts::Code;
use crate::linter::{Category, Report, Rule, Severity};
pub use satex_reports::linter::assertions::*;

const SYNTAX: &str = "\
A directive is a comment, so TeX skips it: `%\\satex@assert{cond}`,
`%\\satex@assume{cond}` or `%\\satex@configure{key=value, ...}`.  A condition
compares two TeX numbers (`\\thepage < 5`, `\\value{section} >= 2`) or two
dimensions when one has a unit (`\\wd0 <= 3cm`), with `<`, `<=`, `=` or
`==`, `!=`, `>=` or `>`.  It may also be a TeX conditional such as `\\ifdefined\\foo`.
`and`, `or` and `not` combine tests.  In a macro's argument, which TeX reads
before the code ahead of it runs, a condition is not decided.  `\\the<counter>` is the counter's value,
however `\\pagenumbering` prints it.

See [Assertions](#assertions).";

pub static RULES: &[Rule] = &[
    Rule {
        code: Code::AssertionRefuted,
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "assertion fails",
        explanation: "\
The condition of `%\\satex@assert` is false on a path that approximated
nothing, so a run of the document reaches it false.  The finding names the
values the condition read there.

See [Assertions](#assertions).",
        references: &[],
        fixes: &[],
        engines: &[],
        run: report,
    },
    Rule {
        code: Code::AssertionUnknown,
        since: "0.2.0",
        category: Category::Precision,
        severity: Severity::Info,
        summary: "assertion not decided",
        explanation: "\
The condition of `%\\satex@assert` is neither true on every path nor false on
an exact one: a value it reads is not known, a path approximated, or no path
reads the assertion.  `%\\satex@assume` can narrow what it reads.

See [Assertions](#assertions).",
        references: &[],
        fixes: &[],
        engines: &[],
        run: report,
    },
    Rule {
        code: Code::AssertionProved,
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Hint,
        summary: "assertion always holds",
        explanation: "\
The condition of `%\\satex@assert` is true on every path that reads it.  The
paths cover every run of the document, so the property holds, under the
assumptions the run reports.

See [Assertions](#assertions).",
        references: &[],
        fixes: &[],
        engines: &[],
        run: report,
    },
    Rule {
        code: Code::AssumptionMade,
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Info,
        summary: "document assumes a condition",
        explanation: "\
`%\\satex@assume` drops the paths where its condition is false and narrows the
registers it compares on the others.  What the run proves after it holds for
the runs where the assumption does.

See [Assertions](#assertions).",
        references: &[],
        fixes: &[],
        engines: &[],
        run: report,
    },
    Rule {
        code: Code::InvalidDirective,
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Error,
        summary: "unreadable satex directive",
        explanation: SYNTAX,
        references: &[],
        fixes: &[],
        engines: &[],
        run: report,
    },
];

fn report(report: &mut Report) {
    let code = report.rule.code;
    for (span, _, message) in verdicts(report.analysis).into_iter().filter(|(_, c, _)| *c == code) {
        report.add(span, code.as_str(), message, None);
    }
}
