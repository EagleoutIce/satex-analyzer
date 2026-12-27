//! Recommendations for the typeset result, from what the run observed: the font
//! encoding, the accents it built, the engine and the output target.

use crate::fixed::HashSet;

use crate::engine::builtins::OccKind;
use crate::engine::tex::{FileId, Span};
use crate::linter::fix::{Applicability, Fix};
use crate::linter::shared::document_start;
use crate::linter::text::View;
use crate::linter::{Category, Ref, Report, Rule, Severity, Source};
use crate::plugins::Output;
use crate::project::config::Engine;

pub static RULES: &[Rule] = &[
    Rule {
        code: "ot1-font-encoding",
        since: "0.1.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "accents built with \\accent in OT1",
        explanation: "\
OT1, LaTeX's default text encoding, has no accented letters: it builds each
one with the `\\accent` primitive (ot1enc.def, fntguide § 5).  TeX does not
hyphenate a word holding an `\\accent` (The TeXbook, appendix H), and the PDF's text
layer holds an accent and a letter instead of the character.

Every character carries the encoding it was set in, so a document whose
default is T1 but which sets one stretch in OT1 is reported for that stretch
alone.

Fix by loading `\\usepackage[T1]{fontenc}`.",
        references: &[
            Ref { source: Source::Source2e, at: "ot1enc.def" },
            Ref { source: Source::Fntguide, at: "5" },
            Ref { source: Source::TeXbook, at: "appendix H" },
        ],
        fixes: &[Applicability::Unsafe],
        engines: &[Engine::PdfTeX],
        run: ot1_font_encoding,
    },
    Rule {
        code: "computer-modern-in-t1",
        since: "0.1.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "T1 text relies on cm-super",
        explanation: "\
Computer Modern in T1 is the EC family, which TeX Live ships as scalable
Type 1 fonts only through cm-super.  Without it the PDF gets bitmap fonts
that look blurred on screen.  [Latin Modern](https://ctan.org/pkg/lm) is the
same design with T1 glyphs of its own.

The rule reads the encoding and the family of every character the document
set, so it fires on the characters really set in T1 `cmr`.

Fix by loading `\\usepackage{lmodern}`, or by making sure cm-super is
installed.",
        references: &[Ref { source: Source::Lmodern, at: "Latin Modern" }, Ref { source: Source::Fntguide, at: "5" }],
        fixes: &[Applicability::Unsafe],
        engines: &[Engine::PdfTeX],
        run: computer_modern_in_t1,
    },
    Rule {
        code: "microtype-available",
        since: "0.1.0",
        category: Category::Style,
        severity: Severity::Info,
        summary: "microtype not loaded",
        explanation: "\
pdfTeX and LuaTeX writing PDF support character protrusion and font expansion
(pdfTeX manual, `\\pdfprotrudechars` and `\\pdfadjustspacing`), which make
margins look straighter and let paragraphs break with fewer hyphens and less
uneven spacing.  microtype turns both on (microtype manual § 1).  The rule
fires when both are still off at the end of the run and the body set about a
page of text in justified paragraphs, so a figure, a standalone picture or
ragged slides are left alone.  XeTeX only protrudes, and DVI output supports
neither, so the rule stays silent there.

Fix by loading `\\usepackage{microtype}`.",
        references: &[
            Ref { source: Source::Microtype, at: "1" },
            Ref { source: Source::Pdftex, at: "\\pdfprotrudechars" },
        ],
        fixes: &[Applicability::Unsafe],
        engines: &[Engine::PdfTeX, Engine::LuaTeX],
        run: microtype_available,
    },
];

/// The characters a document set in one NFSS shape: where the first one stands, and the lines they cover.
/// No message counts them: said while the run reads on, a total would be taken back.
#[derive(Default)]
struct Set {
    first: Option<Span>,
    lines: HashSet<(FileId, u32)>,
    /// Whether one of them was set in the kernel's roman family.
    kernel_roman: bool,
}

/// The characters the document itself certainly set in `encoding`, with
/// `family` when one is asked for (fntguide § 2).
fn set_in(report: &Report, view: &View, encoding: &str, family: Option<&str>) -> Set {
    let roman = &report.analysis().settings.conventions.fonts.roman;
    let mut out = Set::default();
    let mut line = None;
    for run in view.runs() {
        let Some(font) = view.font(run.at.start) else { continue };
        if &*font.encoding != encoding || family.is_some_and(|want| &*font.family != want) {
            continue;
        }
        // An undecided path never proves what the reader gets.
        for span in run
            .at
            .filter(|i| view.char_at(*i) != Some(' ') && view.certain(*i) && view.is_ours(*i))
            .filter_map(|i| view.span(i))
        {
            out.first.get_or_insert(span);
            let here = (span.file, span.line);
            if line.replace(here) != Some(here) {
                out.lines.insert(here);
            }
            out.kernel_roman |= &*font.family == roman.as_str();
        }
    }
    out
}

fn ot1_font_encoding(report: &mut Report) {
    let analysis = report.analysis;
    let ot1 = set_in(report, report.text(), "OT1", None);
    let Some(first) = ot1.first else { return };
    let occurrences = &analysis.facts.occurrences;
    let Some(start) = occurrences.iter().position(|o| o.kind == OccKind::BeginEnvironment && o.key == "document")
    else {
        return;
    };
    // Only an accent standing where OT1 text stands is one OT1 had to build.
    let accents: Vec<_> = occurrences
        .iter_from(start)
        .filter(|o| o.kind == OccKind::Accent && ot1.lines.contains(&(o.span.file, o.span.line)))
        .collect();
    let Some(accent) = accents.first() else { return };
    let span = document_start(analysis).unwrap_or(first);
    // an accent in an argument stands at the command that sets it: the letter written after that
    let letter = report.edits().text(accent.span.file).and_then(|(_, text)| {
        let line = text.columns(accent.span.line);
        let built = |i: &usize| match line.get(*i) {
            Some('\\') => line.get(*i + 1).is_some_and(|c| "\"'`^~=.".contains(*c)),
            c => c.is_some_and(|c| !c.is_ascii() && c.is_alphabetic()),
        };
        ((accent.span.col as usize).saturating_sub(1)..line.len()).find(built)
    });
    let letter = letter.map_or(accent.span, |i| Span { col: i as u32 + 1, ..accent.span });
    let (packages, load) = match ot1.kernel_roman {
        true => (
            "\\usepackage[T1]{fontenc}\n\\usepackage{lmodern}",
            "load `\\usepackage[T1]{fontenc}` and `\\usepackage{lmodern}`",
        ),
        false => ("\\usepackage[T1]{fontenc}", "load `\\usepackage[T1]{fontenc}`"),
    };
    let edits = document_start(analysis).and_then(|begin| report.edits().insert_before(begin, packages));
    report.add_fix(
        span,
        "OT1",
        format!(
            "the document sets text in OT1, first at {}, which builds accented letters with `\\accent` \
             ({} in that text, first at {}): TeX does not hyphenate words containing them and the PDF text holds \
             accent and letter apart",
            report.place(first),
            accents.len(),
            report.place(letter)
        ),
        Fix::new(load, Applicability::Unsafe, edits),
    );
}

fn computer_modern_in_t1(report: &mut Report) {
    let analysis = report.analysis;
    // Once lmodern is loaded, offering it again only hands `duplicate-package` a finding.
    if crate::linter::shared::loaded(analysis, "lmodern") {
        return;
    }
    let ec = set_in(report, report.text(), "T1", Some(&analysis.settings.conventions.fonts.roman));
    let Some(first) = ec.first else { return };
    let span = document_start(analysis).unwrap_or(first);
    let edits = report.edits().ensure_package("lmodern");
    report.add_fix(
        span,
        "T1",
        format!(
            "the document sets T1 Computer Modern, first at {}, which is the EC fonts: they \
             are scalable only when cm-super is installed",
            report.place(first)
        ),
        Fix::new("load `\\usepackage{lmodern}`, or install cm-super", Applicability::Unsafe, edits),
    );
}

fn microtype_available(report: &mut Report) {
    let analysis = report.analysis;
    let plugins = &analysis.plugins;
    if plugins.output != Output::Pdf || !matches!(plugins.engine, Engine::PdfTeX | Engine::LuaTeX) {
        return;
    }
    // Either feature on (microtype or by hand) is enough, and so is an undecided value.
    let [protrude, adjust] = match plugins.engine {
        Engine::LuaTeX => ["protrudechars", "adjustspacing"],
        _ => ["pdfprotrudechars", "pdfadjustspacing"],
    };
    let off = |name: &str| analysis.interner.lookup(name).is_none_or(|sym| analysis.env.value(sym).as_int() == Some(0));
    let justified = analysis.facts.text.justified(|i| !report.text().code(i)) as u64;
    if !(off(protrude) && off(adjust)) || justified < analysis.settings.lints.microtype_available.characters {
        return;
    }
    let Some(span) = document_start(analysis) else { return };
    let message = format!(
        "microtype is not loaded. Under {} it evens out the spacing and line breaks of the justified text",
        plugins.engine.as_str()
    );
    // What a stopped run did not read may switch either on, and sets more text.
    if let Some(note) = report.unloaded("switched on") {
        return report.add_held(span, "microtype", message, &note);
    }
    let edits = report.edits().ensure_package("microtype");
    report.add_fix(
        span,
        "microtype",
        message,
        Fix::new("load `\\usepackage{microtype}`", Applicability::Unsafe, edits),
    );
}
