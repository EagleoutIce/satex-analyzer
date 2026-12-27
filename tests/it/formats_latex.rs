//! LaTeX beyond the plain article: each fixture of `tests/fixtures/formats/latex` runs under the installed
//! `pdflatex` (or `latex` for DVI), the truth. SaTeX must reach the document's end, raise an error on exactly
//! the lines the engine does, and typeset the text the engine does. Article, report, book, KOMA, memoir, AMS
//! and a beamer frame are `classes.rs`'s, so only the rest is here.

use crate::support::{defined, installed, scratch_dir, tmp_root};
use satex::analysis::machine::Machine;
use satex::project::config::{Config, Load};

/// Cuts that end or blur a run.
const CUTS: &[&str] = &["budget-exhausted", "line-budget-cut", "analysis-ended-early", "fault-contained"];

/// The magic comment that makes `latex` write DVI, for the engine and for SaTeX alike.
const DVI: &str = "% !TeX program = latex\n";

/// (fixture, program, text the paragraphs must contain; the property the row pins)
type Row = (&'static str, &'static str, &'static str);

const ROWS: &[Row] = &[
    // `\documentstyle[12pt]` loads latex209.def and its compatibility mode
    ("legacy-209", "pdflatex", "Legacy mode text."),
    // the letter class: `\address`, `\signature`, the letter environment
    ("letter", "pdflatex", "Letter body text."),
    // slides: `slide` and `overlay` environments, no sectioning
    ("slides", "pdflatex", "Slide body text."),
    // proc: a two-column class with `\maketitle`
    ("proc", "pdflatex", "Proceedings body text."),
    // book's `\frontmatter`, `\mainmatter`, `\appendix`, `\backmatter` switches
    ("book-parts", "pdflatex", "Appendix text."),
    // ltxdoc: the documentation class with `\cs`
    ("ltxdoc", "pdflatex", "Use"),
    // ltxguide: the old guide class
    ("ltxguide", "pdflatex", "Guide text."),
    // the minimal class defines almost nothing
    ("minimal", "pdflatex", "Minimal text."),
    // standalone: crops the page to the content
    ("standalone", "pdflatex", "Standalone text."),
    // beamer overlays: `\pause` and `\only<2>` replay a frame per slide
    ("beamer-overlays", "pdflatex", "First line."),
    // `\ifpdf` is true under pdflatex
    ("dvi-ifpdf", "pdflatex", "Mode is pdf."),
    // and false under `latex`, which writes DVI
    ("dvi-ifpdf", "latex", "Mode is dvi."),
    // LaTeX3 at document level: argument specs o m s D, l3seq, l3prop, l3fp
    ("expl3-doc", "pdflatex", "one,two"),
    // `\DocumentMetadata` starts the PDF management before the class
    ("document-metadata", "pdflatex", "Tagged text."),
];

/// Kernel internals (`\@ifnextchar`, `\@namedef`, `\@for`, `\g@addto@macro`). Kept apart, it is red: the loop
/// variable `\x` is appended unexpanded, so the engine raises undefined-control-sequence at the use of
/// `\collected` (line 14) and SaTeX raises nothing there.
const INTERNALS: &[Row] = &[("internals", "pdflatex", "plain")];

/// The lines `program` reports errors on in `file`, sorted, once each.
fn engine_error_lines(program: &str, dir: &std::path::Path) -> Vec<u32> {
    std::process::Command::new(program)
        .args(["-interaction=nonstopmode", "-file-line-error", "-no-shell-escape", "main.tex"])
        .current_dir(dir)
        .output()
        .expect("the engine runs");
    let log = std::fs::read_to_string(dir.join("main.log")).expect("a log");
    let mut lines: Vec<u32> =
        log.lines().filter_map(|l| l.strip_prefix("./main.tex:")?.split(':').next()?.parse().ok()).collect();
    lines.sort_unstable();
    lines.dedup();
    lines
}

/// A document a real engine accepts must not get a false error, one it rejects must get exactly
/// its errors, and neither may be cut short. Every row is a different class or syntax family the article
/// tests never reach.
#[test]
fn latex_families_agree_with_the_engine() {
    agree(ROWS);
}

/// A loop variable that `\g@addto@macro` appends unexpanded is undefined once the loop ended. The
/// engine errors where the macro is used; missing that error is a soundness gap in the run of `\@for`.
#[test]
fn a_loop_variable_used_after_its_loop_is_an_error() {
    agree(INTERNALS);
}

fn agree(rows: &[Row]) {
    if !installed() {
        return;
    }
    let mut failures = Vec::new();
    for (name, program, text) in rows {
        let Ok(engine) = satex::project::paths::which(program) else { continue };
        let fixture = format!("{}/tests/fixtures/formats/latex/{name}.tex", env!("CARGO_MANIFEST_DIR"));
        let mut source = std::fs::read_to_string(&fixture).expect("fixture");
        if *program == "latex" {
            source.insert_str(0, DVI);
        }
        let dir = scratch_dir(tmp_root().join(format!("formats-latex-{name}-{program}-{}", std::process::id())));
        std::fs::write(dir.join("main.tex"), &source).unwrap();
        let want = engine_error_lines(engine.to_str().unwrap(), &dir);
        let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
        let analysis = Machine::analyze(&source, Some(&dir.join("main.tex")), &cfg);
        let cuts: Vec<_> = analysis
            .facts
            .diagnostics
            .iter()
            .filter(|d| CUTS.contains(&d.code.as_str()))
            .map(|d| d.code.as_str())
            .collect();
        let mut got: Vec<u32> = satex::linter::lint(&analysis)
            .iter()
            .filter(|r| r["severity"] == "error" && r["origin"] == "document")
            .filter_map(|r| r["line"].as_u64().and_then(|l| u32::try_from(l).ok()))
            .collect();
        got.sort_unstable();
        got.dedup();
        let mut shown = String::new();
        satex::queries::query::typeset_each(&analysis, &mut |r| {
            shown.push_str(r["detail"].as_str().unwrap_or(""));
            shown.push('\n');
        });
        let shown = shown.replace('·', "").split_whitespace().collect::<Vec<_>>().join(" ");
        if !cuts.is_empty() || !defined(&analysis, "reached") || got != want || !shown.contains(text) {
            failures.push(format!(
                "{name} ({program}): cuts {cuts:?}, reached {}, errors {got:?} vs engine {want:?}, text {shown:?}",
                defined(&analysis, "reached")
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
