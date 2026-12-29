//! Lines and boxes TeX packs wider than they may be, reported only where the run knew every width on
//! every visit ([`crate::analysis::facts::Overfull`]).

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use crate::analysis::facts::{Code, Definition, Wide};
use crate::analysis::graph::VertexTag;
use crate::engine::builtins::Primitive;
use crate::engine::tex::{Catcode, FileId, MacroDef, Meaning, RegKind, Span, Sym, Tok};
use crate::engine::value::render_dimen;
use crate::linter::fix::{Applicability, Fix};
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};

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
parameter is not known and where the paragraph may be set differently on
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
only where its material and width were known on every visit.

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
        summary: "setting of the template changed by hand",
        explanation: "\
A class and its packages choose the lengths of a document: the space between
the items of a list (`\\itemsep`), between paragraphs (`\\parskip`), around
floats (`\\textfloatsep`), the text block, the stretch of the lines.  A
journal or an examiner that gives a template mostly forbids to change them,
and a change in the middle of the text is easy to forget.

The rule names each place of the document's own files that assigns a length
of TeX, the class or a package, or that redefines one of their macros holding
a number, such as `\\baselinestretch`.  A length or macro the document makes
itself is not one, nor is what the project's own class or package sets: that
is the template.  What a package sets for a key, as
`\\geometry{margin=1cm}`, is not reported.

The rule is off by default: take it out of `lint_off` in `satex.yaml`
(`lint_off: []` turns every rule on).

Fix by deleting the change, or by making it once in the preamble or the class.",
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

fn template_setting(report: &mut Report) {
    let analysis = report.analysis();
    // the project's own class and packages are the template
    let document = |file: FileId| {
        let path = Path::new(analysis.file_name(file));
        analysis.project_file(file) && !path.extension().is_some_and(|e| e == "cls" || e == "sty")
    };
    let mut own: HashSet<Sym> = HashSet::new();
    let mut found: BTreeSet<(Span, Sym)> = BTreeSet::new();
    for def in analysis.facts.defs.iter().filter(|d| analysis.project_file(d.span.file)) {
        if !def.redefines {
            own.insert(def.name);
        } else if document(def.span.file) && def.spelled && holds_number(def) {
            found.insert((def.span, def.name));
        }
    }
    for v in analysis.graph.vertices.iter().filter(|v| v.tag == VertexTag::VariableDefinition) {
        let length = || {
            matches!(
                analysis.env.meaning(v.name),
                Meaning::Register(RegKind::Dimen | RegKind::Skip, _)
                    | Meaning::Primitive(Primitive::DimenParameter | Primitive::GlueParameter { mu: false })
            )
        };
        let named = || analysis.interner.name(v.name).chars().all(|c| c.is_ascii_alphabetic());
        // `\itemsep`, `\setlength{\itemsep}` and `\advance\itemsep`, not what an environment sets for itself
        let written = || {
            let edits = report.edits();
            let Some((_, _, mut scan, first)) = edits.command(v.span) else { return false };
            let name = Some(analysis.interner.name(v.name));
            let next = std::iter::from_fn(|| scan.advance())
                .find(|l| !matches!(l.tok, Tok::Chr(_, Catcode::Space | Catcode::Begin)));
            scan.name(&first) == name || next.is_some_and(|l| scan.name(&l) == name)
        };
        if document(v.span.file) && named() && length() && written() {
            found.insert((v.span, v.name));
        }
    }
    for (span, sym) in found.into_iter().filter(|(_, sym)| !own.contains(sym)) {
        let name = report.cs(sym);
        report.add(span, &name, format!("`{name}` of the template is changed here"), None);
    }
}
