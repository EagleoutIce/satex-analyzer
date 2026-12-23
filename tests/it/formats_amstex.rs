//! AMS-TeX documents (`\input amstex`, `\documentstyle{amsppt}`, or the `amstex` program): satex against
//! what the real `amstex` run says. The expectations were read off `amstex -file-line-error` once.

use std::path::Path;

/// One row per document. `errors` are the lines the engine raises an error at (empty: none).
struct Row {
    file: &'static str,
    errors: &'static [u64],
}

const ROWS: &[Row] = &[
    // \topmatter, \head, \proclaim, \demo, \Refs from amsppt.sty and \Bbb, \frac, \tag from amstex.tex
    Row { file: "amstex-clean.tex", errors: &[] },
    // no \documentstyle: amstex.tex alone, \bold and \tag work, \Bbb would need amsppt's \loadmsbm
    Row { file: "amstex-plain-style.tex", errors: &[] },
    // run by `amstex file.tex`, named by a magic comment, no `\input amstex` in the file
    Row { file: "amstex-format.tex", errors: &[] },
    // one undefined command, found at its line
    Row { file: "amstex-error.tex", errors: &[4] },
];

fn run(dir: &Path, file: &str, args: &[&str]) -> String {
    let out = crate::support::satex().current_dir(dir).args(args).args(["-f", file]).output().expect("satex runs");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn scratch(name: &str) -> Option<std::path::PathBuf> {
    if !crate::support::installed() {
        return None;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(name));
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/formats/amstex");
    for row in ROWS {
        std::fs::copy(fixtures.join(row.file), dir.join(row.file)).unwrap();
    }
    Some(dir)
}

/// Intuition: AMS-TeX is a format on top of plain TeX, not LaTeX. Its documents open with `\documentstyle`
/// (which LaTeX 2.09 shares) and end with `\enddocument`, so a reading as LaTeX reports a missing
/// `\documentclass`. satex must run amstex.tex and amsppt.sty as code: reach the end and raise exactly
/// the errors the `amstex` engine raises, at the lines it raises them.
#[test]
fn amstex_documents_agree_with_the_engine() {
    let Some(dir) = scratch("formats-amstex") else { return };
    let mut wrong = Vec::new();
    for row in ROWS {
        let findings: Vec<serde_json::Value> =
            serde_json::from_str(&run(&dir, row.file, &["lint", "--format", "json"])).unwrap();
        let mut errors: Vec<u64> =
            findings.iter().filter(|f| f["severity"] == "error").filter_map(|f| f["line"].as_u64()).collect();
        errors.sort_unstable();
        errors.dedup();
        if errors != row.errors {
            wrong.push(format!("{}: error lines {errors:?}, the engine raises {:?}", row.file, row.errors));
        }
        if !run(&dir, row.file, &["lint"]).contains("complete: the run reached the end") {
            wrong.push(format!("{}: the run did not reach the end", row.file));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Intuition: `\documentstyle{amsppt}` loads amsppt.sty through amstex.tex's own `\input`, so a command only
/// that style defines (`\topmatter`'s `\title`, `\proclaim`) is known to the run. Pins: the typeset text
/// carries the title (set in capitals by the style) and the theorem it typesets, which a run without the style would drop.
#[test]
fn the_amsppt_style_is_loaded() {
    let Some(dir) = scratch("formats-amstex-style") else { return };
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(&run(&dir, "amstex-clean.tex", &["query", "typeset", "--format", "json"])).unwrap();
    let text: String =
        rows.iter().filter_map(|r| r["detail"].as_str()).collect::<Vec<_>>().join(" ").replace('\u{b7}', "");
    for piece in ["A SMALL TITLE", "Every", "Trivial."] {
        assert!(text.contains(piece), "typeset text lacks {piece:?}: {text:?}");
    }
}

/// Intuition: the magic comment `% !TeX program = amstex` names the `amstex` program, so `satex compile`
/// must run it (pdfTeX with the AMS-TeX format, which writes DVI like `etex`) and not pdflatex, which has no `\document`.
#[test]
fn compile_runs_the_amstex_program() {
    if satex::project::paths::which("amstex").is_err() {
        return;
    }
    let Some(dir) = scratch("formats-amstex-compile") else { return };
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["compile", "-f", "amstex-format.tex", "--set", "limits.seconds=0"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("$ amstex ") && !said.contains("pdflatex"), "not run by amstex: {said}");
    assert!(dir.join("amstex-format.dvi").is_file(), "no DVI: {said}");
}
