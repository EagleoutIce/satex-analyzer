use crate::analysis::facts::Code;
use crate::fixed::HashMap;

use crate::linter::{Category, Report, Rule, Severity};

pub static RULES: &[Rule] = &[
    Rule {
        code: Code::ExpectedLoad,
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Info,
        summary: "file read with what its code expects",
        explanation: "\
A package or class read on its own may need what another one defines, as a
beamer theme needs beamer's commands.  When `load.expect_detect` is on, SaTeX
reads the file again after what its own code asks for: a class it tests for or
names in an error it raises, the class of a command it tests or runs, or the
packages of the commands it runs.  Where it runs primitives that only another
engine has, SaTeX uses that engine.  A second reading counts only when it leaves
fewer names undefined or fewer errors.  That a class loads the file is no reason
to read the file under it.  Where several classes fit, the finding lists them.

A document that names no engine is read with pdflatex.  Where that run fails in
the preamble, or meets primitives only another engine has, SaTeX runs the
document with xelatex, then lualatex, and keeps the first that gets past that
place.  Where you name the engine, SaTeX keeps it and only says which one gets
past the error.

Fix by naming the engine in the first line (`% !TeX program = xelatex`), what
a package or class expects in `load.expect` or `engine`, or
by loading it with `\\RequirePackage` in the file itself.",
        references: &[],
        fixes: &[],
        engines: &[],
        run: expected_load,
    },
    Rule {
        code: Code::UnreadDocument,
        since: "0.2.1",
        category: Category::Precision,
        severity: Severity::Error,
        summary: "document not fully read",
        explanation: "\
A file the document's own `\\input`, `\\include` or `\\subfile` names exists but
the run never read it, a scan read on past the document's end, or a limit
stopped the run before it.  Every finding
about what that part defines, typesets or references is then missing, and
findings that something is undefined or never used may be wrong.

It also names what a rule meant to check and did not: a trial run of a
package that a limit stopped, a package command the package check could
not call, a rule the clock left out.  That rule's findings lack those parts.

There is nothing to fix in the document: this is a gap of the analysis.  Raising the limits in `satex.yaml` may close it.",
        references: &[],
        fixes: &[],
        engines: &[],
        run: unread_document,
    },
    Rule {
        code: Code::PreambleUnknown,
        since: "0.2.11",
        category: Category::Precision,
        severity: Severity::Info,
        summary: "file read without the document it belongs to",
        explanation: "\
A chapter has no `\\documentclass` of its own, and SaTeX found no document that
reads it: none of its folder or the folders above names it, and it has no
`% !TeX root` line.  SaTeX reads it in the body of a document of the class
`load.alone`, or in the preamble where it uses a command LaTeX allows only there,
such as `\\usepackage`.

What the real preamble loads and defines is then unknown.  A command, label or
citation this file does not define may come from there, so such a finding is a
note.

Fix by naming the document in the first lines, as in `% !TeX root = ../main.tex`.",
        references: &[],
        fixes: &[],
        engines: &[],
        run: preamble_unknown,
    },
    Rule {
        code: Code::AnalysisImprecision,
        since: "0.1.0",
        category: Category::Precision,
        severity: Severity::Info,
        summary: "analysis had to widen",
        explanation: "\
Undecided conditionals are analyzed arm by arm, so they are not reported here.
This rule reports the two places where the analysis is incomplete instead:
a recursion that was widened, and a budget that was reached.  Findings that
depend on such a point may be incomplete.

There is nothing to fix in the document.  Raising the limits in `satex.yaml` or
narrowing the analysis with `load.packages: false` can reduce it.",
        references: &[],
        fixes: &[],
        engines: &[],
        run: imprecision,
    },
];

fn relay(report: &mut Report, from: &[Code], code: Code) {
    let found: Vec<_> = (report.analysis.facts.diagnostics.iter())
        .filter(|d| from.contains(&d.code))
        .map(|d| (d.span, d.message.clone()))
        .collect();
    for (span, message) in found {
        report.add(span, code.as_str(), message, None);
    }
}

fn expected_load(report: &mut Report) {
    relay(report, &[Code::ExpectedLoad], Code::ExpectedLoad);
}

fn preamble_unknown(report: &mut Report) {
    relay(report, &[Code::PreambleUnknown], Code::PreambleUnknown);
}

fn unread_document(report: &mut Report) {
    relay(
        report,
        &[Code::FileNotRead, Code::AnalysisEndedEarly, Code::BudgetExhausted, Code::InternalError],
        Code::UnreadDocument,
    );
}

fn imprecision(report: &mut Report) {
    let mut order: Vec<(crate::engine::tex::Span, Code, String)> = Vec::new();
    let mut counts: HashMap<(Code, String), usize> = HashMap::default();
    for diagnostic in &report.analysis.facts.diagnostics {
        if diagnostic.severity == crate::analysis::facts::Severity::Assumption || diagnostic.code.meaning().own_rule {
            continue;
        }
        let key = (diagnostic.code, diagnostic.message.clone());
        let count = counts.entry(key).or_default();
        if *count == 0 {
            order.push((diagnostic.span, diagnostic.code, diagnostic.message.clone()));
        }
        *count += 1;
    }
    for (span, code, message) in order {
        let count = counts.get(&(code, message.clone())).copied().unwrap_or(1);
        let message = if count > 1 { format!("{message} ({count} sites)") } else { message };
        report.add(span, code.as_str(), message, None);
    }
}
