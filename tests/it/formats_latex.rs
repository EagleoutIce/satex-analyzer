use crate::support::{defined, installed, scratch_dir, tmp_root};
use satex::analysis::machine::Machine;
use satex::project::config::{Config, Load};

const CUTS: &[&str] = &["budget-exhausted", "line-budget-cut", "analysis-ended-early", "fault-contained"];

const DVI: &str = "% !TeX program = latex\n";

type Row = (&'static str, &'static str, &'static str);

const ROWS: &[Row] = &[
    ("legacy-209", "pdflatex", "Legacy mode text."),
    ("letter", "pdflatex", "Letter body text."),
    ("slides", "pdflatex", "Slide body text."),
    ("proc", "pdflatex", "Proceedings body text."),
    ("book-parts", "pdflatex", "Appendix text."),
    ("ltxdoc", "pdflatex", "Use"),
    ("ltxguide", "pdflatex", "Guide text."),
    ("minimal", "pdflatex", "Minimal text."),
    ("standalone", "pdflatex", "Standalone text."),
    ("beamer-overlays", "pdflatex", "First line."),
    ("dvi-ifpdf", "pdflatex", "Mode is pdf."),
    ("dvi-ifpdf", "latex", "Mode is dvi."),
    ("expl3-doc", "pdflatex", "one,two"),
    ("document-metadata", "pdflatex", "Tagged text."),
];

/// Kept apart, it is red: the loop variable `\x` is appended unexpanded.
const INTERNALS: &[Row] = &[("internals", "pdflatex", "plain")];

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

#[test]
fn latex_families_agree_with_the_engine() {
    agree(ROWS);
}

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
