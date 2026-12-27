//! expl3's naming conventions (interface3, "Naming functions and variables"), checked against
//! the run: the function that made or set each variable ([`crate::analysis::facts::Facts::vars`])
//! and whether its assignment was global. A name says what the author meant; the run says what happened.

use crate::analysis::facts::Code;
use crate::analysis::roles::VarKind;
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};

pub static RULES: &[Rule] = &[
    Rule {
        code: Code::Expl3Scope,
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "expl3 scope prefix mismatch",
        explanation: "\
A variable named `\\l_…` is local and `\\g_…` global (interface3). The run set
this one the other way: a `\\l_` variable by a global function (`\\tl_gset:Nn`),
or a `\\g_` variable by a local one. Declarations (`\\…_new:N`) are global for
every variable and do not count.

Fix by renaming the variable or using the function of the other scope.",
        references: &[Ref { source: Source::Interface3, at: "Naming functions and variables" }],
        fixes: &[],
        engines: &[],
        run: scope,
    },
    Rule {
        code: Code::Expl3Type,
        since: "0.2.0",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "expl3 type suffix mismatch",
        explanation: "\
A variable's name ends in its type (`_tl`, `_seq`, `_int`, … in interface3). The
run made or set this one with another module's function, as `\\seq_set_split:Nnn`
on a `_tl` variable. A string and a comma list are token lists, so token list
functions on them are fine.

Fix by renaming the variable or using the functions of its type.",
        references: &[Ref { source: Source::Interface3, at: "Naming functions and variables" }],
        fixes: &[],
        engines: &[],
        run: types,
    },
    Rule {
        code: Code::Expl3ConstantSet,
        since: "0.2.0",
        category: Category::Correctness,
        severity: Severity::Warning,
        summary: "expl3 constant set again",
        explanation: "\
A `\\c_…` variable is a constant (interface3): it is made once, by `\\…_const:N…`
or `\\…_new:N`, and never set. The run tried to set this one again: a small integer is no
register then, and TeX stops at it.

Fix by making it a variable (`\\l_…` or `\\g_…`) or by not changing it.",
        references: &[Ref { source: Source::Interface3, at: "Naming functions and variables" }],
        fixes: &[],
        engines: &[],
        run: constants,
    },
];

/// What a function does to its variable, by its name: declare it, set it
/// globally, or set it locally (interface3's `new`/`const`, `g…` and the rest).
#[derive(PartialEq)]
enum Act {
    Declare,
    Global,
    Local,
}

fn act(function: &str) -> Act {
    let action = function.trim_start_matches('\\').split(':').next().unwrap_or_default();
    let verb = action.split_once('_').map_or("", |(_, v)| v);
    match verb {
        v if v == "new" || v.starts_with("const") || v.starts_with("new_") => Act::Declare,
        // `gset`, `build_gput_right`
        v if v.split('_').any(|w| w.starts_with('g') && !w.starts_with("get")) => Act::Global,
        _ => Act::Local,
    }
}

/// The variables the user's files passed, each with its name and the function.
fn uses(report: &Report) -> Vec<(crate::engine::tex::Span, String, VarKind, String)> {
    let a = report.analysis();
    a.facts.vars.iter().map(|v| (v.span, a.interner.cs(v.name), v.kind, a.interner.cs(v.by))).collect()
}

fn scope(report: &mut Report) {
    for (span, name, _, by) in uses(report) {
        let bare = name.trim_start_matches('\\');
        let wrong = match act(&by) {
            Act::Global => bare.starts_with("l_"),
            Act::Local => bare.starts_with("g_"),
            Act::Declare => false,
        };
        if wrong {
            let other = if bare.starts_with("l_") { "local" } else { "global" };
            let message = format!("`{name}` is {other} by its name, but `{by}` sets it the other way");
            report.add(span, &name, message, None);
        }
    }
}

fn types(report: &mut Report) {
    for (span, name, kind, by) in uses(report) {
        let Some(suffix) = name.rsplit('_').next() else { continue };
        let named = VarKind::parse(suffix);
        let numbered = matches!(suffix, "box" | "ior" | "iow");
        let compatible = |a: VarKind, b: VarKind| {
            let up = |k: VarKind| if matches!(k, VarKind::Str | VarKind::Clist) { VarKind::Tl } else { k };
            a == b || up(a) == b || up(b) == a
        };
        let disagrees = match named {
            Some(named) => !compatible(named, kind),
            None => numbered,
        };
        if disagrees {
            let message =
                format!("`{name}` is a `{suffix}` variable by its name, but `{by}` treats it as `{}`", kind.as_str());
            report.add(span, &name, message, None);
        }
    }
}

fn constants(report: &mut Report) {
    for (span, name, _, by) in uses(report) {
        if name.trim_start_matches('\\').starts_with("c_") && act(&by) != Act::Declare {
            let message = format!("`{name}` is a constant by its name, but `{by}` sets it");
            report.add(span, &name, message, None);
        }
    }
}
