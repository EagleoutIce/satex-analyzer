//! Plain TeX documents under `tex`, `etex` and `pdftex`: satex against what the real engine says.
//! The expectations were read off the engine once (error lines from `-file-line-error`, text
//! from the PDF/DVI); the profile and kernel come from satex's detection (`\bye`), as the CLI does.

use std::path::Path;

/// One row per property no other row pins. `errors` are the lines of the document the engine
/// raises an error at (empty: none); `text` are pieces of the typeset text, soft hyphens removed.
struct Row {
    file: &'static str,
    engine: &'static str,
    errors: &'static [u64],
    text: &'static [&'static str],
}

const ROWS: &[Row] = &[
    // alignment, footnote, \item, \loop, \uppercase, \csname; the first \halign cell counts rows with \global
    Row {
        file: "plain-tables.tex",
        engine: "tex",
        errors: &[],
        text: &["Stars: ***.", "SHOUT and whisper.", "via csname.", "First note."],
    },
    // \openout/\write/\read round trip through a file: the text read back is what was written
    Row {
        file: "plain-rw.tex",
        engine: "tex",
        errors: &[],
        text: &["Read back: First line of data and Second line of data ."],
    },
    // a replaced \output with \shipout, \folio and a small \vsize: text spreads over three pages
    Row {
        file: "plain-output.tex",
        engine: "tex",
        errors: &[],
        text: &["Lorem ipsum dolor sit amet. Lorem ipsum", "Ut labore et dolore."],
    },
    // a public TeX Live input (story.tex) with a changed \hsize
    Row { file: "plain-story.tex", engine: "tex", errors: &[], text: &["A SHORT STORY", "Once upon a time"] },
    // a public TeX Live input (manmac.tex) heading macros
    Row {
        file: "plain-manmac.tex",
        engine: "tex",
        errors: &[],
        text: &["1.1. A section", "Text in the manual's layout"],
    },
    // both errors the engine raises: an undefined control sequence and a missing number
    Row { file: "plain-error.tex", engine: "tex", errors: &[3, 4], text: &[] },
    // e-TeX expressions, \detokenize/\unexpanded/\protected edefs, \ifcsname, \scantokens, \showgroups
    Row {
        file: "etex-primitives.tex",
        engine: "pdftex",
        errors: &[],
        text: &["Result: 14, 5.0pt, 2.0pt plus 4.0pt, beebee."],
    },
    // pdfTeX \pdfstrcmp, \pdfoutput, \pdfliteral, \pdfinfo
    Row { file: "pdftex-primitives.tex", engine: "pdftex", errors: &[], text: &["Helloworld"] },
];

/// Intuition: plain TeX, e-TeX and pdfTeX documents are not LaTeX, and satex must treat them as the engine
/// does: reach the end, raise exactly the errors the engine raises, and typeset the same text. One run per
/// document through the detected profile; a row that differs names the document and the property.
#[test]
fn plain_documents_agree_with_the_engine() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("formats-plain"));
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/formats/plain");
    let mut wrong = Vec::new();
    for row in ROWS {
        std::fs::copy(fixtures.join(row.file), dir.join(row.file)).unwrap();
        let engine = format!("engine={}", row.engine);
        let run = |args: &[&str]| {
            let out = crate::support::satex()
                .current_dir(&dir)
                .args(args)
                .args(["-f", row.file, "--set", &engine])
                .output()
                .expect("satex runs");
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let findings: Vec<serde_json::Value> = serde_json::from_str(&run(&["lint", "--format", "json"])).unwrap();
        let mut errors: Vec<u64> =
            findings.iter().filter(|f| f["severity"] == "error").filter_map(|f| f["line"].as_u64()).collect();
        errors.sort_unstable();
        errors.dedup();
        if errors != row.errors {
            wrong.push(format!("{}: error lines {errors:?}, the engine raises {:?}", row.file, row.errors));
        }
        if !run(&["lint"]).contains("complete: the run reached the end") {
            wrong.push(format!("{}: the run did not reach the end", row.file));
        }
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(&run(&["query", "typeset", "--format", "json"])).unwrap();
        let text: String = rows
            .iter()
            .filter(|r| r["kind"] == "paragraph")
            .filter_map(|r| r["detail"].as_str())
            .collect::<Vec<_>>()
            .join(" ")
            .replace('\u{b7}', "");
        for piece in row.text {
            if !text.contains(piece) {
                wrong.push(format!("{}: typeset text lacks {piece:?}: {text:?}", row.file));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
