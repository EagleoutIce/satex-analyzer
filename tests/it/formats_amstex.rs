//! AMS-TeX documents (`\input amstex`, `\documentstyle{amsppt}`, or the `amstex` program): satex against what the real
//! `amstex` run says.

use std::path::Path;

struct Row {
    file: &'static str,
    errors: &'static [u64],
}

const ROWS: &[Row] = &[
    Row { file: "amstex-clean.tex", errors: &[] },
    Row { file: "amstex-plain-style.tex", errors: &[] },
    Row { file: "amstex-format.tex", errors: &[] },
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
