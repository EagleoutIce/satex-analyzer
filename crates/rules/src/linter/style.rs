use std::collections::{BTreeMap, BTreeSet};

use crate::analysis::facts::CsnameRole;
use crate::analysis::machine::Analysis;
use crate::engine::builtins::{Material, ModeCmd, OccKind, Primitive};
use crate::engine::mode::Modes;
use crate::engine::tex::{Catcode, Span, Sym, Tok, Token};
use crate::linter::fix::{Applicability, Fix};
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};

pub static RULES: &[Rule] = &[
    Rule {
        code: "dead-definition",
        since: "0.1.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "definition replaced before use",
        explanation: "\
The name is defined, and defined again, with no use in between: the first
replacement text never reaches the typesetter.  Both definitions are made on
every path, so this is not a conditional fallback.  The first is no
`\\providecommand`, which yields to a later definition on purpose, and no empty
declaration (`\\newcommand\\x{}` before a `\\def\\x`, `\\tl_new:N`), and both
are statements the file reads in order: a definition inside a macro body runs
whenever the macro is called, so a default that a key handler or a later call
overrides is left alone.

Fix by deleting the first definition, or by checking which one was meant.",
        references: &[],
        fixes: &[Applicability::Safe, Applicability::Unsafe],
        engines: &[],
        run: dead_definition,
    },
    Rule {
        code: "unused-label",
        since: "0.1.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "label never referenced",
        explanation: "\
A `\\label` that no `\\ref`, `\\pageref` or `\\cref` in the run reads.

Fix by deleting the `\\label`, or by checking the `\\ref` that was meant to use it.",
        references: &[],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: unused_label,
    },
    Rule {
        code: "group-local-definition",
        since: "0.1.0",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "definition lost when its group closes",
        explanation: "\
`\\def` and `\\newcommand` are local.  Inside `{…}`, `\\begingroup…\\endgroup` or
an environment, the definition disappears at the closing brace.  So does a switch of
`\\newif`: `\\drafttrue` in a group is undone, and a `\\ifdraft` after the group reads the
old value.  A switch is only reported where that happens.

Fix by moving the definition out of the group, or by prefixing it with
`\\global`.",
        references: &[Ref { source: Source::TeXbook, at: "chapter 5" }],
        fixes: &[],
        engines: &[],
        run: group_local_definition,
    },
    Rule {
        code: "primitive-tex-command",
        since: "0.1.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "plain TeX primitive in LaTeX",
        explanation: "\
chktex warning 41 (`You ought to not use primitive TeX in LaTeX code`) flags
the primitives in chktexrc's `Primitives` list.  satex reports one only where
the name still means the primitive, and names the LaTeX command for the same
job.

For `\\csname` the job is the one the run saw the name formed for (defined,
aliased, tested or used), and the suggestion is
[etoolbox](https://ctan.org/pkg/etoolbox)'s command for it when the document
has it.

Fix by using LaTeX's interface for the same job.",
        references: &[Ref { source: Source::Chktex, at: "41" }, Ref { source: Source::L2tabu, at: "1" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: primitive_tex_command,
    },
    Rule {
        code: "old-font-command",
        since: "0.2.11",
        category: Category::Style,
        severity: Severity::Info,
        summary: "font command of LaTeX 2.09",
        explanation: "\
`{\\bf …}` first goes back to the normal font and then takes the one change, so
`{\\it a {\\bf b}}` loses the italics.  `\\bfseries` and `\\textbf` keep them.  LaTeX only
has the old commands where a class makes them with `\\DeclareOldFontCommand`, and some
classes have dropped them.

The rule reports the calls in the document's own files, as l2tabu asks.  A `\\bf` the
document defines itself is not one.

Fix by writing `\\textbf{…}`, or `\\mathbf{…}` in math.",
        references: &[Ref { source: Source::L2tabu, at: "2.1.1" }],
        fixes: &[],
        engines: &[],
        run: old_font_command,
    },
    Rule {
        code: "unused-definition",
        since: "0.1.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "macro never used",
        explanation: "\
Nothing expands this name.  A name some other definition of it gives a
meaning that is read is used: a default a later call overrides is no unused
name, and `dead-definition` covers a definition replaced before any use.

Fix by deleting it, or by checking why nothing calls it yet.",
        references: &[],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: unused_definition,
    },
    Rule {
        code: "stray-space",
        since: "0.1.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "space from a line end in a macro",
        explanation: "\
Inside a macro's replacement text, TeX turns the end of a line into a space
token unless a control word already skipped it or a `%` swallowed the rest
of the line (tex.web § 347).

The finding follows the modes the run read that space in (§ 1043: a space is
glue only in horizontal mode).  It says the macro *inserts* a space where
every reading was horizontal, and that it *may* where some might have been.
Only a space that a character, box or rule follows in its list is reported.
The glue that ends a paragraph goes (§ 816), and glue before it only widens
the end of the last line. A space that an `\\unskip` removes is gone too (§ 1105), as
at `\\end{center}`.

Fix by writing `%` at the end of that line.  That is safe where every use sets
another space beside this one: the words stay apart.  Elsewhere the space may be the
one between two words (`See\\spc here`), so the fix needs a review.",
        references: &[
            Ref { source: Source::TeXWeb, at: "347" },
            Ref { source: Source::TeXWeb, at: "816" },
            Ref { source: Source::TeXWeb, at: "1043" },
        ],
        fixes: &[Applicability::Safe, Applicability::Unsafe],
        engines: &[],
        run: stray_space,
    },
    Rule {
        code: "long-without-arguments",
        since: "0.2.8",
        category: Category::Style,
        severity: Severity::Info,
        summary: "\\long macro with no arguments",
        explanation: "\
A macro that takes no arguments gets nothing from `\\long`: it only marks the macro,
and `\\ifx` then finds it unequal to a macro with the same text.  `\\long\\def\\a{x}`
and `\\def\\a{x}` differ this way.  Before the LaTeX release of November 2025, so do
`\\newcommand{\\a}{x}` and `\\newcommand*{\\a}{x}`.  Newer releases never make such a
command `\\long`, and then the rule has nothing to report.

The finding reads the definition the run made, in the document's own files.
Macros of packages and classes, `\\let` copies and commands with an argument
specification are not reported.

The fix drops the `\\long` before `\\def`, or writes `*` after `\\newcommand`,
`\\renewcommand` or `\\providecommand`.  It needs a review where the run read the
macro's meaning (`\\ifx`, `\\let`, `\\meaning`): `\\long\\def\\empty{}` may be there to
equal an argument stored with `\\long\\def`.",
        references: &[
            Ref { source: Source::TeXWeb, at: "1211" },
            Ref {
                source: Source::LatexNews, at: "issue 42, “Ensure that commands without arguments are not \\long”"
            },
        ],
        fixes: &[Applicability::Safe, Applicability::Unsafe],
        engines: &[],
        run: long_without_arguments,
    },
];

fn bsphacked(body: &[Token], bsphack: Option<Sym>, esphack: Option<Sym>) -> bool {
    match (body.first(), body.last(), bsphack, esphack) {
        (Some(first), Some(last), Some(b), Some(e)) => first.tok == Tok::Cs(b) && last.tok == Tok::Cs(e),
        _ => false,
    }
}

/// Whether `span` is where a line ended. The [`Mouth`](crate::engine::tex::Mouth) takes a space token's span
/// before consuming the character, so an end-of-line space's column sits one past the last character.
fn line_end_space(text: Option<&crate::linter::fix::Text>, span: Span) -> bool {
    let Some(text) = text else { return false };
    // Only blanks (dropped by tex.web § 31) may stand between it and the end.
    let line = text.line(span.line);
    (line.trim_end_matches(' ').chars().count() as u32 + 1..=line.chars().count() as u32 + 1).contains(&span.col)
}

/// A line end between two characters separates two words. One before a paragraph end is glue `\par` removes (tex.web § 1096).
fn harmless_space(
    body: &[Token],
    i: usize,
    par: Option<crate::engine::tex::Sym>,
    starts_par: &crate::fixed::HashSet<crate::engine::tex::Sym>,
) -> bool {
    let word = |t: Option<&Token>| t.is_some_and(|t| t.is_cat(Catcode::Letter) || t.is_cat(Catcode::Other));
    let next = body.get(i + 1);
    let ends_par = next.and_then(|t| t.cs()).is_some_and(|c| Some(c) == par || starts_par.contains(&c));
    (word(i.checked_sub(1).and_then(|j| body.get(j))) && word(next)) || ends_par
}

fn long_without_arguments(report: &mut Report) {
    let analysis = report.analysis();
    let index = report.index();
    let mut seen = BTreeSet::new();
    let made: Vec<_> = (analysis.facts.defs.iter())
        .filter(|d| d.package.is_none() && d.spelled && d.certain && index.written_definition(d))
        .filter(|d| d.mac.as_ref().is_some_and(|m| m.long && !m.protected && m.plain()))
        .filter(|d| seen.insert(d.span))
        .collect();
    for def in made {
        let name = report.cs(def.name);
        let message = format!(
            "`{name}` takes no arguments but is `\\long`: `\\ifx` finds it unequal to the same text without it"
        );
        // expl3's definers say it in their names: `\cs_new_nopar:Npn` is the one that is not `\long`.
        let by = report.analysis.interner.name(def.by);
        let nopar = by.split_once(':').map(|(f, args)| format!("{f}_nopar:{args}"));
        // Whatever read the meaning may have seen the `\long`.
        let applicability = if index.looked_at(def) { Applicability::Unsafe } else { Applicability::Safe };
        let fix = match nopar.filter(|n| report.analysis.defined(n)) {
            Some(nopar) => Fix::new(
                format!("write `\\{nopar}`"),
                applicability,
                report.edits().rename_definer(def.span, by, &nopar),
            ),
            None => Fix::new(
                "drop `\\long`, or write `*` after the command",
                applicability,
                report.edits().unlong(def.span),
            ),
        };
        report.add_fix(def.span, &name, message, fix);
    }
}

fn stray_space(report: &mut Report) {
    let analysis = report.analysis();
    let index = report.index();
    let bsphack = analysis.interner.lookup("@bsphack");
    let esphack = analysis.interner.lookup("@esphack");
    let used = index.expanded();
    let par = analysis.interner.lookup("par");
    // Macros whose text starts a paragraph (`\def\blk#1{\par…}`).
    let starts_par: crate::fixed::HashSet<crate::engine::tex::Sym> = analysis
        .facts
        .defs
        .iter()
        .filter(|d| {
            d.mac.as_ref().and_then(|m| m.replacement_text.first()).and_then(|t| t.cs()).is_some_and(|c| Some(c) == par)
        })
        .map(|d| d.name)
        .collect();
    let mut found: Vec<(Span, String, String, bool)> = Vec::new();
    let mut texts: crate::fixed::HashMap<crate::engine::tex::FileId, Option<std::rc::Rc<crate::linter::fix::Text>>> =
        crate::fixed::HashMap::default();
    for def in &analysis.facts.defs {
        let Some(mac) = &def.mac else { continue };
        if def.package.is_some() || !used.contains(def.name) || !index.written_definition(def) {
            continue;
        }
        let body = &mac.replacement_text;
        if bsphacked(body, bsphack, esphack) {
            continue;
        }
        // tex.web § 347: two space tokens never sit next to each other in a replacement text.
        for (i, tok) in body.iter().enumerate() {
            // A space of another file is text handed to the definition (a frame's body), not a line of its body.
            if !tok.is_space() || tok.span.file != def.span.file || harmless_space(body, i, par, &starts_par) {
                continue;
            }
            let text = texts
                .entry(tok.span.file)
                .or_insert_with(|| report.edits().text(tok.span.file).map(|(_, text)| text))
                .clone();
            if line_end_space(text.as_deref(), tok.span) && analysis.facts.kept_spaces.contains_key(&tok.span) {
                let modes = analysis.facts.spaces.get(&tok.span).copied().unwrap_or_default();
                let verb = match (modes.meets(Modes::ANY_HORIZONTAL), modes.within(Modes::ANY_HORIZONTAL)) {
                    (false, _) => continue,
                    (true, true) => "inserts",
                    (true, false) => "may insert",
                };
                let name = report.cs(def.name);
                let message = format!(
                    "stray space in `{name}`: its body ends a line without `%`, so using `{name}` {verb} a space there"
                );
                // A body whose `}` starts the next line closes on this one.
                let closes = i + 1 == body.len()
                    && text.as_deref().is_some_and(|t| t.line(tok.span.line + 1).trim_start().starts_with('}'));
                found.push((tok.span, name, message, closes));
            }
        }
    }
    // Another space, itself no finding, beside each one: what the fix leaves between the words.
    let view = report.text();
    let stray: crate::fixed::HashSet<Span> = found.iter().map(|f| f.0).collect();
    let taken: crate::fixed::HashSet<u32> = analysis.facts.text.taken().into_iter().collect();
    let space = |i: usize| {
        view.char_at(i) == Some(' ')
            && view.span(i).is_some_and(|s| !stray.contains(&s))
            && !taken.contains(&(i as u32))
    };
    let mut spaced: crate::fixed::HashMap<Span, bool> = Default::default();
    for (i, _) in view.find(|c| c == ' ') {
        let Some(span) = view.span(i).filter(|s| stray.contains(s)) else { continue };
        let beside = i > 0 && space(i - 1) && view.beside(i) || space(i + 1) && view.beside(i + 1);
        spaced.entry(span).and_modify(|all| *all &= beside).or_insert(beside);
    }
    for (span, name, message, closes) in found {
        let applicability = match spaced.get(&span) {
            Some(true) => Applicability::Safe,
            _ => Applicability::Unsafe,
        };
        let fix = match closes {
            true => Fix::new("move the `}` up to this line", applicability, report.edits().join_next_line(span)),
            false => Fix::new("write % at the end of this line", applicability, report.edits().insert_percent(span)),
        };
        report.add_fix(span, &name, message, fix);
    }
}

fn unused_label(report: &mut Report) {
    report.absent("referenced");
    let analysis = report.analysis();
    let referenced: BTreeSet<&str> =
        analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Ref).map(|o| o.key.as_str()).collect();
    let unused: Vec<(Span, Option<String>, String)> = report
        .index()
        .labels()
        .iter()
        .filter(|(key, _)| !referenced.contains(*key))
        // A key the `.aux` file names after an `\include`d part is that part's checkpoint, carried back by its own file.
        .filter(|(key, _)| !analysis.facts.written_files.contains(&format!("{key}.aux")))
        .map(|(key, o)| {
            let (span, via) = report.site(o);
            (span, via, key.to_string())
        })
        .collect();
    for (span, via, key) in unused {
        let message = format!("label `{key}` is never referenced{}", via.as_deref().unwrap_or_default());
        // Deleting the call would also remove its other effects.
        if via.is_some() {
            report.add(span, &key, message, Some(format!("reference `{key}`, or stop the macro writing it")));
            continue;
        }
        let edits = report.edits().delete_command(span, &key);
        report.add_fix(
            span,
            &key,
            message,
            Fix::new(format!("delete `\\label{{{key}}}`"), Applicability::Unsafe, edits),
        );
    }
}

/// `\newif`'s `\xtrue` and `\xfalse` (plain.tex) typed in a group, whose switch is only tested after the group.
fn undone_switch(report: &mut Report) {
    let analysis = report.analysis();
    let baseline = analysis.document_depth.unwrap_or(0);
    // What `\x…` sets, where it was set in a group.
    let mut local: BTreeMap<Sym, Sym> = BTreeMap::new();
    for def in analysis.facts.defs.iter().filter(|d| d.depth > baseline && !d.global) {
        let switch = analysis.interner.name(def.name).strip_prefix("if");
        let set = switch.and_then(|switch| analysis.interner.name(def.by).strip_prefix(switch));
        if set.is_some_and(|end| matches!(end, "true" | "false")) {
            local.insert(def.by, def.name);
        }
    }
    let calls = &analysis.facts.expansions;
    for (i, call) in calls.iter().enumerate().filter(|(_, c)| c.count == 1 && c.within.is_none() && c.depth > baseline)
    {
        let Some(&switch) = local.get(&call.name).filter(|_| analysis.project_file(call.span.file)) else { continue };
        let mut tests = calls.iter().skip(i + 1).filter(|c| c.name == switch);
        let Some(test) = tests.next().filter(|t| t.depth < call.depth) else { continue };
        // Set again before the test, or tested in some group that may be this one.
        let again = calls.iter().skip(i + 1).take_while(|c| !std::ptr::eq(*c, test));
        if tests.any(|t| t.depth >= call.depth) || again.into_iter().any(|c| local.get(&c.name) == Some(&switch)) {
            continue;
        }
        let (setter, switch) = (report.cs(call.name), report.cs(switch));
        let message = format!("`{setter}` is undone when its group closes, and `{switch}` is only tested after it");
        let help = "move it out of the group, or write `\\global` before it".to_string();
        report.about(vec![report.at(test.span).noted("tested here")]);
        report.add(call.span, &setter, message, Some(help));
    }
}

fn group_local_definition(report: &mut Report) {
    let analysis = report.analysis();
    let baseline = analysis.document_depth.unwrap_or(0);
    undone_switch(report);
    for def in &analysis.facts.defs {
        if def.depth <= baseline || def.global || def.package.is_some() {
            continue;
        }
        // A scratch name a macro's text defines inside a group keeps the work local. Only a definition written
        // straight in the document can be meant to outlive the group.
        // Read before the group closes (`\begingroup\edef\x{…\endgroup…}\x`): done its work.
        if !def.stated || !def.spelled || report.index().used_definition(def) {
            continue;
        }
        let name = report.cs(def.name);
        report.add(
            def.span,
            &name,
            format!("{name} is defined inside a group and disappears when it closes"),
            Some("move it out of the group, or write `\\global` before it".to_string()),
        );
    }
}

// chktex's other `Primitives` (`\catcode`, `\expandafter`, …) have no LaTeX
// alternative, so they are reported only when `latex_alternatives` names them.

/// A primitive is worth reporting only while it means the primitive: a document redefining `\count` uses its own macro.
fn primitive_tex_command(report: &mut Report) {
    let analysis = report.analysis();
    // The alternatives are LaTeX's: a plain TeX document has only the primitives.
    if analysis.plugins.kernel != crate::plugins::Kernel::Latex {
        return;
    }
    // One lookup per expansion, not a table scan.
    let mut table: BTreeMap<Sym, (&str, bool)> = BTreeMap::new();
    // chktex's warning 41 (chktexrc's `Primitives`), from `conventions.alternatives`.
    // Configured ones come last and override.
    let conventional = analysis.settings.conventions.alternatives.iter().map(|a| (a, false));
    let configured = analysis.settings.latex_alternatives.iter().map(|a| (a, true));
    for ((primitive, alternative), set) in conventional.chain(configured) {
        if let Some(sym) = analysis.interner.lookup(primitive) {
            table.insert(sym, (alternative.as_str(), set));
        }
    }
    // `csname_alternative` and `interface` search the run: the answers repeat for every `\csname`.
    // Keyed per role and whether `@` is a letter there: the alternative and the name it may write.
    type Answer = ((CsnameRole, bool), (&'static str, Option<Sym>));
    let mut roles: Vec<Answer> = Vec::new();
    let mut interfaces: BTreeMap<Sym, String> = BTreeMap::new();
    // One finding per place, however often a run passed it.
    let mut raised: crate::fixed::HashSet<Span> = crate::fixed::HashSet::default();
    for expansion in &analysis.facts.expansions {
        let Some(&(alternative, overridden)) = table.get(&expansion.name) else { continue };
        if raised.contains(&expansion.span) {
            continue;
        }
        // The name's own primitive, and what it meant here: `\let\over\relax` is none, and a later definition undoes no use.
        let own = crate::engine::exec::primitive_named(analysis.plugins.engine, analysis.interner.name(expansion.name));
        let primitive = own.filter(|_| match analysis.env.meaning(expansion.name).prim() {
            Some(now) => Some(now) == own,
            None => expansion.meaning == crate::analysis::facts::MeaningKind::Primitive,
        });
        // Package and class code uses primitives as tools (`xlistings.sty`'s `\\csname`). The advice is for the document's text.
        let code_file = matches!(
            analysis.files.get(expansion.span.file as usize).map(|f| f.kind),
            Some(crate::engine::builtins::LoadKind::Package | crate::engine::builtins::LoadKind::Class)
        );
        if primitive.is_none() || code_file {
            continue;
        }
        let role = (primitive == Some(Primitive::Csname) && !overridden)
            .then(|| analysis.facts.csnames.get(&expansion.span).copied())
            .flatten();
        let name = report.cs(expansion.name);
        // The document's files read `@` as other, so a kernel `\@namedef` there breaks the line.
        let document = report.index().own(expansion.span.file);
        // The spelled-out command expands one step later than the primitive, which an `\expandafter` chain may count on.
        let alternate = role.map(|role| {
            let found = match roles.iter().find(|(seen, _)| *seen == (role, document)) {
                Some((_, found)) => *found,
                None => {
                    let found = csname_alternative(analysis, role, document);
                    roles.push(((role, document), found));
                    found
                }
            };
            (role, found)
        });
        let (message, fix) = match alternate {
            Some((role, (purpose, found))) => (
                format!("`{name}` is plain TeX. Here it {purpose}"),
                found.map(|sym| {
                    let edits = report.edits().csname(expansion.span, role, sym);
                    let spelled = interfaces.entry(sym).or_insert_with(|| interface(analysis, sym)).clone();
                    Fix::new(format!("use {spelled}"), Applicability::Unsafe, edits)
                }),
            ),
            None if alternative.is_empty() => {
                (format!("`{name}` is plain TeX, and LaTeX has no interface of its own for it"), None)
            }
            None => {
                // A glue primitive takes the same glue as its one-command alternative: `\vskip x` is `\vspace{x}`.
                let glue = matches!(
                    primitive,
                    Some(Primitive::Mode(ModeCmd::Vertical(Material::Glue) | ModeCmd::Horizontal(Material::Glue)))
                );
                let command = alternative.strip_prefix('`').and_then(|a| a.strip_suffix('`'));
                let edits = command
                    .filter(|c| glue && !c.contains(' '))
                    .and_then(|c| report.edits().glue_call(expansion.span, c));
                (
                    format!("`{name}` is plain TeX, and LaTeX has its own interface for this"),
                    Some(Fix::new(format!("use {alternative}"), Applicability::Unsafe, edits)),
                )
            }
        };
        // Nothing to act on, as for a `\csname` whose role satex cannot tie to a replacement. A `latex_alternatives`
        // entry naming this primitive keeps its finding even without a fix.
        if fix.is_none() && !overridden {
            continue;
        }
        raised.insert(expansion.span);
        match fix {
            Some(fix) => report.add_fix(expansion.span, &name, message, fix),
            None => report.add(expansion.span, &name, message, None),
        }
    }
}

/// A call in the document of what `\DeclareOldFontCommand` made (source2e, ltfssini.dtx).
fn old_font_command(report: &mut Report) {
    let analysis = report.analysis();
    let Some(maker) = analysis.interner.lookup("DeclareOldFontCommand") else { return };
    let mut old: BTreeSet<Sym> = BTreeSet::new();
    // The last definition of a name counts, so a document's own `\bf` is none.
    for def in &analysis.facts.defs {
        match def.by == maker {
            true => old.insert(def.name),
            false => old.remove(&def.name),
        };
    }
    let mut seen: BTreeSet<Span> = BTreeSet::new();
    for call in analysis.facts.expansions.iter().filter(|c| old.contains(&c.name)) {
        if !analysis.project_file(call.span.file) || !seen.insert(call.span) {
            continue;
        }
        let name = report.cs(call.name);
        let kind = if call.mode.meets(Modes::ANY_MATH) { "a `\\math…` command" } else { "a `\\text…` command" };
        let message = format!("`{name}` is a font command of LaTeX 2.09 and drops the font around it");
        report.add(call.span, &name, message, Some(format!("use {kind}")));
    }
}

/// The command a `\csname` was observed doing: etoolbox's when the run defined it (etoolbox manual §§ 3.1.1, 3.1.2, 3.6.1),
/// else the kernel's (source2e, ltdefns.dtx). The kernel's `\@namedef` counts only in package code.
fn csname_alternative(analysis: &Analysis, role: CsnameRole, document: bool) -> (&'static str, Option<Sym>) {
    let c = &analysis.settings.conventions.csname;
    let (purpose, candidates): (&str, &[String]) = match role {
        CsnameRole::Use => ("uses a control sequence by name", &c.r#use),
        CsnameRole::Define { global: false, expand: false } => ("defines a control sequence by name", &c.def),
        CsnameRole::Define { global: true, expand: false } => ("defines a control sequence by name globally", &c.gdef),
        CsnameRole::Define { global: false, expand: true } => {
            ("defines a control sequence by name with `\\edef`", &c.edef)
        }
        CsnameRole::Define { global: true, expand: true } => {
            ("defines a control sequence by name with `\\xdef`", &c.xdef)
        }
        CsnameRole::Let => ("lets a control sequence named by text", &c.r#let),
        CsnameRole::LetTo => ("lets a control sequence to one named by text", &c.let_to),
        CsnameRole::Test => ("tests whether a control sequence is undefined", &c.test),
    };
    let found = candidates
        .iter()
        .filter(|name| !document || crate::linter::shared::writable(name))
        .filter_map(|name| analysis.interner.lookup(name))
        .find(|sym| analysis.env.is_defined(*sym));
    (purpose, found)
}

/// A command, with the package the run saw define it.
fn interface(analysis: &Analysis, sym: crate::engine::tex::Sym) -> String {
    let package = analysis
        .facts
        .defs
        .iter()
        .rev()
        .find(|def| def.name == sym)
        .and_then(|def| def.package)
        .map(|package| format!(" ({})", analysis.interner.name(package)));
    format!("`{}`{}", analysis.interner.cs(sym), package.unwrap_or_default())
}

/// Whether `name` is private by `lints.unused-definition.private`.
fn looks_private(private: &[regex::Regex], name: &str) -> bool {
    let name = crate::engine::tex::bare_name(name);
    private.iter().any(|pattern| pattern.is_match(name))
}

/// pgfkeys stores a key as `\pgfk@/path/key/.@body` etc.: the user sets it.
fn is_pgf_key(name: &str) -> bool {
    name.starts_with("\\pgfk@")
}

/// The names replacement texts hold, expanded or not: a library read alone calls none of its commands.
struct NamedByText {
    /// Reached over the call graph from the names given.
    reached: crate::fixed::LookupSet<Sym>,
    /// Names built from pieces: `\csname foo@#1\endcsname`, `\use:c { __foo_#1:n }`.
    built: regex::RegexSet,
}

impl NamedByText {
    /// What the texts of every name outside `reportable` name, and of every name those name.
    fn of<'a>(
        analysis: &Analysis,
        reportable: &crate::fixed::LookupSet<Sym>,
        texts: impl Iterator<Item = &'a crate::analysis::facts::Definition>,
    ) -> NamedByText {
        let graph = &analysis.calls;
        let built = texts.filter_map(|def| def.mac.as_deref()).flat_map(|m| built_names(analysis, &m.replacement_text));
        let built = regex::RegexSet::new(built).unwrap_or_else(|_| regex::RegexSet::empty());
        // A macro's name inside its own definition is no use, even where the definer's plumbing keeps it (`\reserved@a`).
        let mut sites: crate::fixed::HashMap<Sym, Vec<Span>> = crate::fixed::HashMap::default();
        for def in &analysis.facts.defs {
            sites.entry(def.name).or_default().push(def.span);
        }
        let plumbing = |i: usize, j: usize| {
            let (holder, name) = (graph.name(i), graph.name(j));
            let text = analysis.env.meaning(holder).as_macro().map(|m| m.replacement_text.rc());
            let defined = |span: &Span| sites.get(&name).is_some_and(|at| at.contains(span));
            let mut written = text.iter().flat_map(|t| t.iter()).filter(|t| t.cs() == Some(name)).peekable();
            written.peek().is_some() && written.all(|t| defined(&t.span))
        };
        // A name a text builds is used as an outside name is.
        let outside = |name: &Sym| !reportable.contains(name) || built.is_match(analysis.interner.name(*name));
        let mut reached = crate::fixed::LookupSet::default();
        // Only a name that may be reported is worth a step. A format's texts name one only where it knows the name.
        let mut wanted = vec![false; graph.len()];
        reportable.iter().filter_map(|&name| graph.get(name)).for_each(|i| wanted[i] = true);
        let known = wanted[..graph.base().names().len()].contains(&true);
        let holders = (0..graph.len()).filter(|&i| known || graph.changed(i));
        let mut work: Vec<usize> = holders.filter(|&i| !wanted[i] || outside(&graph.name(i))).collect();
        // A copy is used as its source is (`\cs_new_eq:NN \mod_public:n \__mod_private:n`): the copy reads the meaning.
        use crate::analysis::graph::{EdgeKind, VertexTag};
        for def in analysis.facts.defs.iter().filter(|def| outside(&def.name)) {
            let copied =
                analysis.graph.outgoing(def.node).iter().filter(|(_, kind)| kind.intersects(EdgeKind::DEFINED_BY));
            let sources = copied.filter_map(|&(to, _)| analysis.graph.vertex(to)).filter(|v| v.tag == VertexTag::Use);
            for source in sources.map(|v| v.name).filter(|source| *source != def.name) {
                reached.insert(source);
                work.extend(graph.get(source));
            }
        }
        while let Some(i) = work.pop() {
            let named = graph.calls(i).iter().map(|&j| j as usize).filter(|&j| wanted[j] && !plumbing(i, j));
            work.extend(named.filter(|&j| reached.insert(graph.name(j))));
        }
        NamedByText { reached, built }
    }

    fn has(&self, analysis: &Analysis, name: Sym) -> bool {
        self.reached.contains(&name) || self.built.is_match(analysis.interner.name(name))
    }
}

/// The names `text` builds, each as a regex: between `\csname` and `\endcsname`, or an expl3 `c` argument
/// (interface3, "The naming scheme"). A character stands for itself, a parameter or command for any text.
fn built_names(analysis: &Analysis, text: &[Token]) -> Vec<String> {
    let prim = |t: &Token| t.cs().and_then(|cs| analysis.env.meaning(cs).prim());
    let pattern = |name: &[Token]| {
        let mut out = String::from("^");
        let mut literal = false;
        for token in name {
            match token.tok {
                Tok::Chr(c, _) => {
                    literal = true;
                    out.push_str(&regex::escape(c.encode_utf8(&mut [0; 4])));
                }
                _ if out.ends_with(".*") => {}
                _ => out.push_str(".*"),
            }
        }
        out.push('$');
        literal.then_some(out)
    };
    let mut out = Vec::new();
    for (i, token) in text.iter().enumerate() {
        let rest = &text[i + 1..];
        if prim(token) == Some(Primitive::Csname) {
            let end = rest.iter().position(|t| prim(t) == Some(Primitive::Endcsname)).unwrap_or(rest.len());
            out.extend(pattern(&rest[..end]));
            continue;
        }
        let Some((_, signature)) = token.cs().and_then(|cs| analysis.interner.name(cs).split_once(':')) else {
            continue;
        };
        let mut at = 0;
        // `p` and `w` take text no signature describes, so what follows them is not counted.
        for kind in signature.chars().take_while(|k| !matches!(k, 'p' | 'w')) {
            let Some(first) = rest.get(at) else { break };
            let argument = match first.tok {
                Tok::Chr(_, Catcode::Begin) => {
                    let mut depth = 0usize;
                    let close = rest[at..].iter().position(|t| {
                        match t.tok {
                            Tok::Chr(_, Catcode::Begin) => depth += 1,
                            Tok::Chr(_, Catcode::End) => depth -= 1,
                            _ => {}
                        }
                        depth == 0
                    });
                    let Some(close) = close else { break };
                    at += close + 1;
                    &rest[at - close..at - 1]
                }
                _ => {
                    at += 1;
                    &rest[at - 1..at]
                }
            };
            if kind == 'c' {
                out.extend(pattern(argument));
            }
        }
    }
    out
}

fn unused_definition(report: &mut Report) {
    let analysis = report.analysis();
    let index = report.index();
    let rule = &analysis.settings.lints.unused_definition;
    let ignore: Vec<regex::Regex> = rule.ignore.iter().filter_map(|p| regex::Regex::new(p).ok()).collect();
    let private: Vec<regex::Regex> = rule.private.iter().filter_map(|p| regex::Regex::new(p).ok()).collect();
    let read: BTreeSet<Sym> =
        analysis.facts.defs.iter().filter(|def| index.used_definition(def)).map(|def| def.name).collect();
    // Reportable: own macros no run read, and a library's private ones only.
    let mut candidates = Vec::new();
    for def in &analysis.facts.defs {
        // A name one call defines for another, whose text calls it (ltcmd's `\fd code`), implements that name.
        if def.tag != "macro"
            || read.contains(&def.name)
            || index.implements_sibling(def)
            || !index.own_definition(def)
            || index.used_definition(def)
        {
            continue;
        }
        let name = report.cs(def.name);
        // An internal `@` name of a package, class or config file is that file's implementation, often built with `\csname`.
        if name.contains('@')
            && report.edits().text(def.span.file).is_some()
            && std::path::Path::new(analysis.read_as(def.span.file))
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e, "sty" | "cls" | "cfg" | "def" | "clo"))
        {
            continue;
        }
        // A name not written where it is defined was built there (`\csname` in a called macro, like a `\cite` wrapper).
        // The line holds nothing to delete. The empty name (`\csname\endcsname`, or one the run could not decide) is always built.
        let written = !name.trim_start_matches('\\').is_empty()
            && report.edits().text(def.span.file).is_none_or(|(_, text)| {
                let needle = if name.starts_with('\\') { name.clone() } else { format!("\\{name}") };
                text.line(def.span.line).contains(&needle)
            });
        if !written {
            continue;
        }
        if (!rule.pgf_keys && is_pgf_key(&name))
            || (!rule.report_public && !looks_private(&private, &name))
            || ignore.iter().any(|re| re.is_match(&name))
        {
            continue;
        }
        candidates.push((def, name));
    }
    report.absent("used");
    // Every other name is there to be used by the document, a hook or a library: what its text names is used too.
    if candidates.is_empty() {
        return;
    }
    let reportable: crate::fixed::LookupSet<Sym> = candidates.iter().map(|(def, _)| def.name).collect();
    let own = || analysis.facts.defs.iter().filter(|def| index.own_definition(def));
    let named = NamedByText::of(analysis, &reportable, own());
    // A file that sets no text and only defines (`stats.tex`, numbers a script writes) gives one finding: its names are data.
    let data_files = crate::linter::shared::definition_files(analysis, &report.edits());
    let mut data: BTreeMap<crate::engine::tex::FileId, Vec<(&crate::analysis::facts::Definition, String)>> =
        BTreeMap::new();
    let report_one = |report: &mut Report, def: &crate::analysis::facts::Definition, name: &str| {
        let edits = report.edits().delete_definition(def);
        let fix = Fix::new(format!("delete `{name}`"), Applicability::Unsafe, edits);
        report.add_fix(def.span, name, format!("{name} is never used"), fix);
    };
    for (def, name) in candidates {
        if named.has(analysis, def.name) {
            continue;
        }
        if data_files.contains(&def.span.file) {
            data.entry(def.span.file).or_default().push((def, name));
            continue;
        }
        report_one(report, def, &name);
    }
    for (file, unused) in data {
        if unused.len() <= 3 {
            unused.iter().for_each(|(def, name)| report_one(report, def, name));
            continue;
        }
        let shown: Vec<&str> = unused.iter().take(5).map(|(_, n)| n.as_str()).collect();
        let message = format!(
            "{} names {} defines are never used: {}{}",
            unused.len(),
            analysis.file_name(file).rsplit('/').next().unwrap_or_default(),
            shown.join(", "),
            if unused.len() > shown.len() { ", …" } else { "" }
        );
        report.add(unused[0].0.span, "file", message, None);
    }
}

fn dead_definition(report: &mut Report) {
    report.absent("used");
    let analysis = report.analysis();
    let index = report.index();
    let mut written: Vec<&crate::analysis::facts::Definition> = analysis
        .facts
        .defs
        .iter()
        // A name package code builds per call (`\\cite`'s keys, a sankey node's flags) is no definition the document wrote.
        .filter(|def| def.certain && def.stated && def.spelled && def.mac.is_some() && index.own_definition(def))
        .collect();
    // Grouped by name, as the report is ordered. Only a name defined twice can have an unread definition.
    written.sort_by_key(|def| def.name);
    for sites in written.chunk_by(|a, b| a.name == b.name) {
        let name = sites[0].name;
        for pair in sites.windows(2) {
            let (first, second) = (pair[0], pair[1]);
            // Whatever reads the first definition reads it before the second replaces it.
            // A `\providecommand`-family definition is a fallback that yields on purpose.
            let fallback = analysis.interner.name(first.by).starts_with("provide");
            // A name declared, then defined: the document wrote no text for it (`\newcommand\x{}`, `\tl_new:N`, and
            // `\seq_new:N`, whose variables start with a text of expl3's; xparse's names only the command itself).
            let declared = first
                .mac
                .as_ref()
                .is_some_and(|m| !m.replacement_text.iter().any(|t| index.own(t.span.file) && t.span != first.span));
            if first.span == second.span
                || first.depth != second.depth
                || fallback
                || declared
                || index.used_definition(first)
            {
                continue;
            }
            let rendered = analysis.interner.cs(name);
            // Only a `\def` redefines what came before. A `\newcommand` or `\renewcommand` after the deleted one would change what it does.
            let applicability = match analysis.env.meaning(second.by).prim() {
                Some(Primitive::Def { .. }) => Applicability::Safe,
                _ => Applicability::Unsafe,
            };
            let edits = report.edits().delete_definition(first);
            report.add_fix(
                first.span,
                &rendered,
                format!("{rendered} is redefined at {} before anything uses it", report.place(second.span)),
                Fix::new(format!("delete this definition of `{rendered}`"), applicability, edits),
            );
        }
    }
}
