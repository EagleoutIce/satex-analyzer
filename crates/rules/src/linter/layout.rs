//! Lines and boxes TeX packs wider than they may be, reported only where the run knew every width on
//! every visit ([`crate::analysis::facts::Overfull`]).

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use crate::analysis::facts::{Code, Definition, Wide};
use crate::analysis::graph::VertexTag;
use crate::engine::builtins::{LoadKind, Primitive};
use crate::engine::tex::{Catcode, FileId, MacroDef, Meaning, RegKind, Span, Sym, Tok};
use crate::engine::value::render_dimen;
use crate::linter::fix::{Applicability, Fix, Pos, Scan};
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};
use crate::project::config::TemplateChange;
use crate::util::ends::Ends as _;

pub static RULES: &[Rule] = &[
    Rule {
        code: Code::OverfullLine,
        since: "0.2.5",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "line wider than the text block",
        explanation: "\
TeX breaks a paragraph into lines and packs each to the line width (tex.web
§ 889). A line whose natural width still exceeds the width once all its glue
has shrunk sticks out into the right margin, and TeX writes
`Overfull \\hbox (…pt too wide) in paragraph` to the log (§ 666).

satex runs TeX's own line breaker (§§ 813-890) on the paragraph, so it
reports exactly the lines TeX reports, at the user's line that ended the
paragraph, by the same amount. It stays silent where any width, font or
parameter is unknown and where the paragraph may be set differently on
another path. Where character protrusion or font expansion (microtype) is
on, pdfTeX breaks the lines differently, and satex reports only a part of
the paragraph without a breakpoint (a long word of a font that does not
hyphenate) that is wider than the line however far its font shrinks and
its ends hang into the margins: by at least the amount it names.

Fix the text, not the measure: allow a hyphenation point in the long word
(`\\-`, or `\\hyphenation{…}`), let the paragraph space out
(`\\begin{sloppypar}` or `\\emergencystretch`), or rephrase it. satex
never rewrites the text itself.",
        references: &[
            Ref { source: Source::TeXWeb, at: "889" },
            Ref { source: Source::TeXWeb, at: "666" },
            Ref { source: Source::TeXbook, at: "chapter 14" },
        ],
        fixes: &[],
        engines: &[],
        run: overfull_line,
    },
    Rule {
        code: Code::OverfullBox,
        since: "0.2.5",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "hbox too wide for its width",
        explanation: "\
`\\hbox to ⟨width⟩{…}`, and the LaTeX boxes built on it such as
`\\makebox[⟨width⟩][s]{…}`, pack their material to a given width (tex.web
§ 649). Material wider than that, after all its glue shrank, sticks out of
the box, and TeX writes `Overfull \\hbox (…pt too wide) detected at line …`
to the log (§ 666). The rule reports that line's box by the same amount,
only where its material and width were known on every visit.  A displayed
formula wider than its line is such a box too.

Fix by widening the box, shortening its material, or giving it infinitely
shrinkable glue (`\\hss`) where sticking out is meant.",
        references: &[Ref { source: Source::TeXWeb, at: "664" }, Ref { source: Source::TeXWeb, at: "666" }],
        fixes: &[],
        engines: &[],
        run: overfull_box,
    },
    Rule {
        code: Code::WiderThanLine,
        since: "0.2.5",
        category: Category::Style,
        severity: Severity::Warning,
        summary: "box wider than its lines",
        explanation: "\
A box or rule set in a paragraph, such as an `\\includegraphics`, a
`tabular` or a `tikzpicture`, that is wider than the line width
(`\\linewidth`) cannot fit on any line: it sticks out into the margin
however the paragraph breaks (tex.web § 889). The rule reports the call
that set it, by how much it passes the line, where its width and the line
width were known on every visit.

An `\\includegraphics` whose `width=` is the reason gets the fix
`width=\\linewidth`. It applies only when no other key sets the final width: no
`height`, `scale`, `angle`, `bb` or key satex does not know, and no comment. It
changes the picture's size, so it is unsafe. Otherwise
scale the material down (`\\resizebox`, a smaller font), or let it stick
out on purpose (`\\makebox[\\linewidth]{…}`), which TeX does not report.",
        references: &[Ref { source: Source::TeXWeb, at: "889" }, Ref { source: Source::Graphics, at: "4.4" }],
        fixes: &[Applicability::Unsafe],
        engines: &[],
        run: wider_than_line,
    },
    Rule {
        code: Code::TemplateSetting,
        since: "0.2.11",
        category: Category::Style,
        severity: Severity::Info,
        summary: "internal of the template changed by hand",
        explanation: "\
A class and its packages keep their inner macros and lengths under names with
an `@`, such as `\\@makechapterhead`, `\\@listi` or `\\@fptop`.  They are not
made for documents: a later version may rename them or change what they
expect, and most have a documented way to the same result, as an option, a
key or a hook of the class.

The rule names each place of the document's own files that redefines, patches
or assigns such a name of LaTeX, the class or a package.  What the document
makes itself is not one, nor is what the project's own class or package sets:
that is the template.

A journal or an examiner may forbid any change of the layout. The setting
`lints.template-setting.report` names the kinds of changes to report:
`internal` (the default), `length` (`\\parindent`), `glue` (`\\itemsep`) and
`number` (a macro holding one, `\\baselinestretch`).  What is fine to change
goes into `allow`, by document class or `*` for any:

    lints:
      template-setting:
        report: [internal, length, glue]
        allow:
          scrartcl: ['\\parskip', '\\@list*']
          '*': [glue]

What a package sets for a key, as `\\geometry{margin=1cm}`, is never reported.

Fix by using the option, key or command the class or package documents, or by
moving the change into a class or package of your own.",
        references: &[],
        fixes: &[],
        engines: &[],
        run: template_setting,
    },
];

fn sure(report: &Report, kind: Wide) -> Vec<(crate::engine::tex::Span, crate::analysis::facts::Overfull)> {
    let facts = &report.analysis().facts.overfull;
    let mut found: Vec<_> = facts
        .iter()
        .filter(|((_, k), o)| *k == kind && !o.unsure && o.count > 0)
        .map(|((span, _), o)| (*span, *o))
        .collect();
    found.sort_by_key(|(s, _)| (s.file, s.line, s.col));
    found
}

fn overfull_line(report: &mut Report) {
    for (span, o) in sure(report, Wide::Line) {
        let (target, excess) = (render_dimen(o.target), render_dimen(o.excess));
        let message = match o.count {
            1 => format!("a line of the paragraph ending here is {excess} too wide for its {target} line"),
            n => {
                format!("{n} lines of the paragraph ending here are too wide for their {target} line, one by {excess}")
            }
        };
        let hint = "allow a hyphenation point (`\\-`), set the paragraph in `sloppypar`, or rephrase it";
        report.add(span, Code::OverfullLine.as_str(), message, Some(hint.to_string()));
    }
    for (span, o) in sure(report, Wide::Part) {
        let message = format!(
            "a line of the paragraph ending here is at least {} too wide for its {} line: a part of it has no \
             breakpoint, and font expansion and margin kerning gain less",
            render_dimen(o.excess),
            render_dimen(o.target)
        );
        let hint = "allow a break in the long part (`\\-`, `\\allowbreak`, `\\url`), or rephrase it";
        report.add(span, Code::OverfullLine.as_str(), message, Some(hint.to_string()));
    }
}

fn overfull_box(report: &mut Report) {
    for (span, o) in sure(report, Wide::Box) {
        let message = format!(
            "the box closed here is {} too wide for its {} width",
            render_dimen(o.excess),
            render_dimen(o.target)
        );
        report.add(span, Code::OverfullBox.as_str(), message, None);
    }
}

fn wider_than_line(report: &mut Report) {
    for (span, o) in sure(report, Wide::Content) {
        if o.target <= 0 {
            continue;
        }
        let message = format!(
            "this is {} wider than the {} line and sticks out into the margin",
            render_dimen(o.excess),
            render_dimen(o.target)
        );
        // The keys that leave `width=` the picture's final width (grfguide § 4.4).
        let allowed = [
            "width",
            "keepaspectratio",
            "clip",
            "trim",
            "viewport",
            "page",
            "pagebox",
            "draft",
            "interpolate",
            "alt",
            "type",
            "ext",
            "read",
            "command",
            "quiet",
            "decodearray",
            "hiresbb",
        ];
        let edits = report.edits().replace_key(span, "includegraphics", "width", "\\linewidth", &allowed);
        match edits {
            Some(edits) => {
                let fix = Fix::new("set its `width=\\linewidth`", Applicability::Unsafe, Some(edits));
                report.add_fix(span, Code::WiderThanLine.as_str(), message, fix);
            }
            None => {
                report.add(span, Code::WiderThanLine.as_str(), message, Some("scale it to `\\linewidth`".to_string()))
            }
        }
    }
}

/// A macro that holds a number, as `\baselinestretch` does.
fn holds_number(def: &Definition) -> bool {
    let text = |m: &MacroDef| {
        m.replacement_text
            .iter()
            .map(|t| match t.tok {
                Tok::Chr(c, _) => Some(c),
                _ => None,
            })
            .collect::<Option<String>>()
    };
    def.arity() == 0 && def.mac.as_ref().and_then(|m| text(m)).is_some_and(|t| t.trim().parse::<f64>().is_ok())
}

/// `text` as `pattern` has it, where `*` stands for any characters.
fn like(pattern: &str, text: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == text,
        Some((head, rest)) => (text.strip_prefix(head)).is_some_and(|text| {
            text.char_indices().map(|(i, _)| i).chain([text.len()]).any(|i| like(rest, &text[i..]))
        }),
    }
}

fn template_setting(report: &mut Report) {
    let analysis = report.analysis();
    let settings = &analysis.settings.lints.template_setting;
    // the project's own class and packages are the template
    let document = |file: FileId| {
        let path = Path::new(analysis.file_name(file));
        analysis.project_file(file) && !path.extension().is_some_and(|e| e == "cls" || e == "sty")
    };
    let classes = analysis.facts.loads.iter().filter(|l| l.kind == LoadKind::Class).map(|l| l.name.without_cls());
    let allowed: Vec<&str> =
        classes.chain(["*"]).filter_map(|class| settings.allow.get(class)).flatten().map(String::as_str).collect();
    let internal = |name: &str| name.contains('@') || name.contains("__");
    let mut own: HashSet<Sym> = HashSet::new();
    let mut found: BTreeMap<(Span, Sym), Option<TemplateChange>> = BTreeMap::new();
    for def in analysis.facts.defs.iter().filter(|d| analysis.project_file(d.span.file)) {
        if !def.redefines {
            own.insert(def.name);
        } else if document(def.span.file) && def.spelled {
            found.insert((def.span, def.name), holds_number(def).then_some(TemplateChange::Number));
        }
    }
    for v in analysis.graph.vertices.iter().filter(|v| v.tag == VertexTag::VariableDefinition) {
        let kind = match analysis.env.meaning(v.name) {
            Meaning::Register(RegKind::Dimen, _) | Meaning::Primitive(Primitive::DimenParameter) => {
                TemplateChange::Length
            }
            Meaning::Register(RegKind::Skip, _) | Meaning::Primitive(Primitive::GlueParameter { mu: false }) => {
                TemplateChange::Glue
            }
            _ => continue,
        };
        let named = || analysis.interner.name(v.name).chars().all(|c| c.is_ascii_alphabetic() || "@_:".contains(c));
        // `\itemsep`, `\setlength{\itemsep}` and `\advance\itemsep`, not what an environment sets for itself
        let written = || {
            let edits = report.edits();
            let Some((_, text)) = edits.text(v.span.file) else { return false };
            let mut cats = edits.cats(v.span.file);
            let name = analysis.interner.name(v.name);
            name.chars().filter(|c| "@_:".contains(*c)).for_each(|c| cats.set(c, Catcode::Letter));
            let Some(mut scan) = Scan::at(&text, Pos::of(v.span), cats) else { return false };
            let Some(first) = scan.advance() else { return false };
            let next = std::iter::from_fn(|| scan.advance())
                .find(|l| !matches!(l.tok, Tok::Chr(_, Catcode::Space | Catcode::Begin)));
            [Some(first), next].iter().flatten().any(|l| scan.name(l) == Some(name))
        };
        if document(v.span.file) && named() && written() {
            found.insert((v.span, v.name), Some(kind));
        }
    }
    for ((span, sym), kind) in found.into_iter().filter(|((_, sym), _)| !own.contains(sym)) {
        let name = analysis.interner.name(sym);
        let kinds = || kind.into_iter().chain(internal(name).then_some(TemplateChange::Internal));
        let fine = |entry: &&str| {
            kinds().any(|k| k.as_str() == *entry) || like(entry.strip_prefix('\\').unwrap_or(entry), name)
        };
        if !kinds().any(|k| settings.report.contains(&k)) || allowed.iter().any(fine) {
            continue;
        }
        let what = match internal(name) {
            true => "an internal name of LaTeX, the class or a package,",
            false => "a setting of the template,",
        };
        let name = report.cs(sym);
        report.add(span, &name, format!("`{name}`, {what} is changed here"), None);
    }
}
