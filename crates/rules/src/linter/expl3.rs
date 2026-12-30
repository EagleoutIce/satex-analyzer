//! expl3's naming conventions (interface3, "Naming functions and variables"), checked against how the run
//! set each variable ([`crate::analysis::facts::Facts::vars`]).

use crate::analysis::facts::Code;
use crate::analysis::machine::Analysis;
use crate::analysis::roles::VarKind;
use crate::engine::tex::{Catcode, CatcodeTable, Span, Sym, Tok, Token};
use crate::fixed::{HashMap, HashSet};
use crate::linter::fix::{Applicability, Fix, Pos, Scan};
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
    Rule {
        code: Code::Expl3Deprecated,
        since: "0.2.11",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "deprecated expl3 function",
        explanation: "\
l3kernel keeps a deprecated function working for a while and then removes it,
and nothing is printed until then. The installed kernel lists these functions,
each with its date and replacement, for its `check-deprecation` option, and
SaTeX reads that list from the run. A use is reported where your files call
the function or name it in the body of a definition. A definition of your own
under the old name is quiet, and so is a body that names the replacement too.
The check follows W202 of [expltools](https://github.com/witiko/expltools).

Fix by using the replacement. The fix is unsafe: an older TeX Live may lack it.",
        references: &[],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: deprecated,
    },
];

/// The kernel collects `\__kernel_deprecation_error:Nnn name {replacement}{date}` for every function it patches.
fn patched(a: &Analysis) -> HashMap<Sym, (Vec<Token>, String)> {
    let mut out = HashMap::default();
    let list = a.interner.lookup("g__debug_deprecation_on_tl").and_then(|s| a.env.meaning(s).as_macro().cloned());
    let (Some(list), Some(mark)) = (list, a.interner.lookup("__kernel_deprecation_error:Nnn")) else { return out };
    let mut rest = list.replacement_text.iter();
    while let Some(token) = rest.next() {
        if token.tok != Tok::Cs(mark) {
            continue;
        }
        let Some(&Token { tok: Tok::Cs(name), .. }) = rest.next() else { continue };
        // the next braced group, without its braces
        let mut group = || {
            let (mut depth, mut inner) = (0usize, Vec::new());
            for &t in rest.by_ref() {
                depth -= usize::from(matches!(t.tok, Tok::Chr(_, Catcode::End)) && depth > 0);
                if depth > 0 {
                    inner.push(t);
                } else if matches!(t.tok, Tok::Chr(_, Catcode::End)) {
                    break;
                }
                depth += usize::from(matches!(t.tok, Tok::Chr(_, Catcode::Begin)));
            }
            inner
        };
        let (instead, date) = (group(), group());
        let date = date.iter().filter_map(|t| if let Tok::Chr(c, _) = t.tok { Some(c) } else { None }).collect();
        out.insert(name, (instead, date));
    }
    out
}

fn deprecated(report: &mut Report) {
    let a = report.analysis();
    let patched = patched(a);
    if patched.is_empty() {
        return;
    }
    let ours = |span: Span| a.project_file(span.file);
    let defs = || a.facts.defs.iter().filter(|d| ours(d.span) && d.mac.is_some());
    // the project's own function under an old name is not the kernel's
    let own: HashSet<Sym> = defs().map(|d| d.name).filter(|s| patched.contains_key(s)).collect();
    let listed = |s: &Sym| patched.contains_key(s) && !own.contains(s);
    let mut found: Vec<(Span, Sym)> = Vec::new();
    let mut seen = HashSet::default();
    let edits = report.edits();
    // What the run called, where the document's text spells the name.
    for e in a.facts.expansions.iter().filter(|e| ours(e.span) && listed(&e.name)) {
        let name = a.interner.name(e.name);
        let Some((_, text)) = edits.text(e.span.file) else { continue };
        let Some(rest) = text.offset(Pos::of(e.span)).and_then(|at| text.body()[at..].strip_prefix('\\')) else {
            continue;
        };
        let ends = |r: &str| !r.starts_with(|c: char| c.is_alphabetic() || c == '_' || c == ':');
        if rest.strip_prefix(name).is_some_and(ends) && seen.insert((e.span.file, e.span.line, e.span.col)) {
            found.push((e.span, e.name));
        }
    }
    // What a definition holds, run or not. A body that also names the replacement chooses between them.
    let mut cats = CatcodeTable::latex();
    cats.set('_', Catcode::Letter);
    cats.set(':', Catcode::Letter);
    for def in defs() {
        let body = def.mac.as_ref().map_or(&[][..], |m| &m.replacement_text[..]);
        let mut wanted: HashMap<&str, (Sym, usize)> = HashMap::default();
        for t in body {
            let Tok::Cs(s) = t.tok else { continue };
            if !listed(&s)
                || patched[&s].0.iter().any(|r| matches!(r.tok, Tok::Cs(_)) && body.iter().any(|b| b.tok == r.tok))
            {
                continue;
            }
            wanted.entry(a.interner.name(s)).or_insert((s, 0)).1 += 1;
        }
        if wanted.is_empty() {
            continue;
        }
        let Some((_, text)) = edits.text(def.span.file) else { continue };
        let Some(mut scan) = Scan::at(&text, Pos::of(def.span), cats.clone()) else { continue };
        let mut left: usize = wanted.values().map(|w| w.1).sum();
        while let Some(lexeme) = scan.advance().filter(|_| left > 0) {
            if !matches!(lexeme.tok, Tok::Cs(_)) {
                continue;
            }
            let Some((sym, count)) = scan.name(&lexeme).and_then(|n| wanted.get_mut(n)) else { continue };
            if *count == 0 {
                continue;
            }
            (*count, left) = (*count - 1, left - 1);
            let span = Span::new(def.span.file, lexeme.start.line, lexeme.start.col);
            if seen.insert((span.file, span.line, span.col)) {
                found.push((span, *sym));
            }
        }
    }
    found.sort_by_key(|(s, _)| (s.file, s.line, s.col));
    for (span, sym) in found {
        let (instead, date) = &patched[&sym];
        let written: String = instead
            .iter()
            .map(|t| match t.tok {
                Tok::Cs(s) => a.interner.cs(s),
                Tok::Chr(c, _) => c.to_string(),
                _ => String::new(),
            })
            .collect();
        let written = written.trim().trim_start_matches('[').trim_end_matches(']').trim();
        let name = a.interner.cs(sym);
        let since = format!("`{name}` is deprecated since {date}");
        let message = match written {
            "" => since,
            w if w.starts_with('(') => format!("{since} and {}", w.trim_matches(['(', ')'])),
            w => format!("{since}: use `{w}`"),
        };
        // the same arguments under another name: only the name changes
        let signature = |cs: &str| cs.split_once(':').map(|(_, s)| s.trim_end().to_string());
        let renamed = matches!(instead[..], [Token { tok: Tok::Cs(to), .. }] if signature(&a.interner.cs(to)) == signature(&name));
        let end = Pos::new(span.line, span.col + name.trim_end().chars().count() as u32);
        let edit = renamed.then(|| report.edits().replace_in(span.file, Pos::of(span), end, written)).flatten();
        match edit {
            Some(edit) => {
                let fix = Fix::new(format!("write `{written}`"), Applicability::Unsafe, Some(vec![edit]));
                report.add_fix(span, &name, message, fix);
            }
            None => report.add(span, &name, message, None),
        }
    }
}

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
        v if v.split('_').any(|w| w.starts_with('g') && !w.starts_with("get")) => Act::Global,
        _ => Act::Local,
    }
}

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
