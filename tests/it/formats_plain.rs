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

/// A plain TeX document's body and the first error pdfTeX raises in it, if any.
const MODE_ERRORS: &[(&str, Option<&str>)] = &[
    // an internal quantity stands only where a value is read (tex.web § 1048)
    (r"x\par\lastpenalty", Some("You can't use `\\lastpenalty' in vertical mode")),
    (r"$\badness$", Some("You can't use `\\badness' in math mode")),
    (r"\count1=\lastpenalty", None),
    // commands of other modes (§§ 1048, 1054, 1110, 1120, 1130, 1165, 776)
    (r"x\par\/", Some("You can't use `\\/' in vertical mode")),
    (r"\setbox1\vbox{\end}", Some("You can't use `\\end' in internal vertical mode")),
    (r#"$\accent"7F a$"#, Some("Please use \\mathaccent for accents in math mode")),
    (r"$\discretionary{a}{b}{c}$", Some("Illegal math \\discretionary")),
    (r"$\discretionary{a}{b}{}$", None),
    (r"$$\halign{#\cr a\cr}$$", None),
    (r"$\halign{}$", Some("You can't use `\\halign' in math mode")),
    (r"\setbox1\hbox{a}$\unhbox1$", Some("Incompatible list can't be unboxed")),
    (r"\setbox1\vbox{a}x\unhbox1", Some("Incompatible list can't be unboxed")),
    (r"$\unhbox1$", None),
    (r"$a\over b\over c$", Some("Ambiguous; you need another { and }")),
    (r"$$a\over{b\over c}$$", None),
    // § 776: only an empty display takes an alignment
    (r"A $$y\halign{#\cr a\cr}$$ B", Some("Improper \\halign inside $$'s")),
    (r"A $${}\halign{#\cr a\cr}$$ B", Some("Improper \\halign inside $$'s")),
    (r"A $$\kern1pt\halign{#\cr a\cr}$$ B", Some("Improper \\halign inside $$'s")),
    (r"A $$\hbox{}\halign{#\cr a\cr}$$ B", Some("Improper \\halign inside $$'s")),
    (r"A $$\penalty5\halign{#\cr a\cr}$$ B", Some("Improper \\halign inside $$'s")),
    (r"A $$\relax\halign{#\cr a\cr}$$ B", None),
    // the page builder took the list (§§ 1080, 1105), or something still waits for it
    (r"x\par\unkern", Some("You can't use `\\unkern' in vertical mode")),
    (r"x\par\setbox1\lastbox", Some("You can't use `\\lastbox' in vertical mode")),
    (r"x\par\kern1pt\unkern", None),
    // § 1078
    (r"x\par\leaders\hrule\hskip1pt", Some("Leaders not followed by proper glue")),
    (r"x\leaders\hrule\hfil y", None),
    // infinite shrink in a line (§ 826) and on the page (§ 1004); `\par` removes a last glue (§ 816)
    (r"x $y\hss$ z", Some("Infinite glue shrinkage found in a paragraph")),
    (r"x\par\vss", Some("Infinite glue shrinkage found on current page")),
    (r"x\par\vss\unskip", None),
    // The glue of an opened box, `\topskip` (§ 1001), `\parskip` (§ 1091) and interline glue (§ 679) as well, but not what
    // an empty page drops (§ 1000). satex counted only glue a command appends.
    (r"\setbox1\vbox{a\vss}x\par\unvbox1 ", Some("Infinite glue shrinkage found on current page")),
    (r"\setbox1\vbox{\vss a}\unvbox1 ", None),
    (r"\topskip=0pt minus 1fil x", Some("Infinite glue shrinkage found on current page")),
    (r"x\par\parskip=0pt minus 1fil y", Some("Infinite glue shrinkage found on current page")),
    (r"\parskip=0pt minus 1fil y", None),
    (r"x\par\baselineskip=9pt minus 1fil\hbox{y}", Some("Infinite glue shrinkage found on current page")),
    (r"x\par\baselineskip=9pt minus 1fil\nointerlineskip\hbox{y}", None),
    // What the page gets from inside a paragraph, an alignment or a box: `\vadjust` material (§ 889), interline glue
    // (§§ 799, 888) and lists satex records only the size of. They were silent.
    (r"x\vadjust{\vss}\par", Some("Infinite glue shrinkage found on current page")),
    (r"x\vadjust{\vss\unskip}\par", None),
    (r"\hbox{x\vadjust{\vss}}", Some("Infinite glue shrinkage found on current page")),
    (r"\halign{#\cr x\vadjust{\vss}\cr}", Some("Infinite glue shrinkage found on current page")),
    (r"\setbox1\hbox{\vadjust{\vss}}x\unhbox1\par", Some("Infinite glue shrinkage found on current page")),
    (r"\setbox1\vbox{x\vadjust{\vss}\par}y\par\unvbox1 ", Some("Infinite glue shrinkage found on current page")),
    (
        r"\noindent a\hfil\break b\baselineskip=9pt minus 1fil\par",
        Some("Infinite glue shrinkage found on current page"),
    ),
    (r"\noindent{\baselineskip=9pt minus 1fil a\hfil\break b}\par", None),
    (r"x\par\baselineskip=9pt minus 1fil\noindent a\par", Some("Infinite glue shrinkage found on current page")),
    (r"\baselineskip=9pt minus 1fil\halign{#\cr a\cr b\cr}", Some("Infinite glue shrinkage found on current page")),
    (r"\baselineskip=9pt minus 1fil\halign{#\cr a\cr}", None),
    (
        r"x\par\lineskiplimit=99pt\lineskip=0pt minus 1fil\halign{#\cr a\cr b\cr}",
        Some("Infinite glue shrinkage found on current page"),
    ),
    (r"\halign{#\cr a\cr\noalign{\vss}b\cr}", Some("Infinite glue shrinkage found on current page")),
    (r"\halign{#\cr\noalign{\vss}a\cr}", None),
    (
        r"\setbox1\vbox{\halign{#\cr a\cr b\cr}\vss}x\par\unvbox1 ",
        Some("Infinite glue shrinkage found on current page"),
    ),
    (
        r"\setbox1\vbox{\baselineskip=9pt minus 1fil\halign{#\cr a\cr b\cr}}x\par\unvbox1 ",
        Some("Infinite glue shrinkage found on current page"),
    ),
    (
        r"\setbox1\vbox{\baselineskip=9pt minus 1fil\noindent a\hfil\break b\par}x\par\unvbox1 ",
        Some("Infinite glue shrinkage found on current page"),
    ),
    (r"x\par\setbox1\vbox{a\par\vss\unskip}\unvbox1 ", None),
    (r"\setbox1\hbox{a\hss}\setbox2\copy1 x\unhbox2 y", Some("Infinite glue shrinkage found in a paragraph")),
    (r"\setbox1\hbox{a\hss}x\box1 y", None),
    (
        r"x\belowdisplayskip=0pt minus 1fil\belowdisplayshortskip=0pt minus 1fil$$y$$",
        Some("Infinite glue shrinkage found on current page"),
    ),
    (r"x\insert\footins{\vss}\par", None),
    (
        r"x\insert\footins{\vss\hrule height 9in\vss\hrule height 9in}\par",
        Some("Infinite glue shrinkage found in box being split"),
    ),
    (r"x\hss\par", None),
    // TeX--XeT is off unless asked for
    (r"x\beginL", Some("Improper \\beginL")),
    (r"\TeXXeTstate=1 x\beginL a\endL", None),
    // pdfTeX ends the run
    (r"x\par\pdfstartlink user{/A}", Some("pdfTeX error (ext1): \\pdfstartlink cannot be used in vertical mode")),
    (r"x\pdfendlink", Some("pdfTeX error (ext4): pdf_link_stack empty")),
    (r"x\pdfstartlink user{/A}a\pdfendlink", None),
    (r"\setbox1\hbox{\pdfendlink}x", None),
    (r"x\pdfstartthread num 1", Some("pdfTeX error (ext4): \\pdfstartthread ended up in hlist")),
    (r"\pdfstartthread num 1 x\par\pdfendthread", None),
    (r"x\pdfsnaprefpoint\par\pdfsnapy 2pt plus 1pt\pdfsnapycomp5 \pdfspacefont{cmr10}", None),
    // pdftex.web `check_pdfoutput`: what writes into a PDF ends a run with DVI output. satex went on.
    (r"\pdfoutput=0 \pdfliteral{x}", Some("pdfTeX error (\\pdfliteral): not allowed in DVI mode (\\pdfoutput <= 0)")),
    (r"\pdfoutput=0 x\pdfendlink", Some("pdfTeX error (\\pdfendlink): not allowed in DVI mode (\\pdfoutput <= 0)")),
    (r"\pdfoutput=0 \pdfsavepos\pdfinfo{x}\pdfsetrandomseed1 ", None),
    // §§ 370, 1237: the undefined name goes, and the next token is no register. It was taken for a count in silence.
    (r"\advance\undefinedzz 1", Some("You can't use `the character 1' after \\advance")),
    (r"\global\multiply\undefinedzz by 2", Some("You can't use `the letter b' after \\multiply")),
    // §§ 937, 1252
    (r"\hyphenation{a1b}", Some("Not a letter")),
    // the list is not known after a character by number or a language satex cannot tell, the letters are checked still
    (r"\hyphenation{a\char98 c}\hyphenation{a1b}", Some("Not a letter")),
    (r"\language=\pdfuniformdeviate 2 \hyphenation{a1b}", Some("Not a letter")),
    (r"\def\x{q-1w}\hyphenation{\x}", Some("Not a letter")),
    (r"\hyphenation{a\char98 c}", None),
    (r"\patterns{ab1c}", Some("Patterns can be loaded only by INITEX")),
];

/// Intuition: most of TeX's commands work in some modes only, and TeX says so and goes on. A silent run
/// hides an error the build prints, and an error at a legal use sends the reader after nothing. Each row is
/// what pdfTeX prints first.
#[test]
fn commands_are_errors_in_the_modes_the_engine_refuses() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("formats-plain-modes"));
    let mut wrong = Vec::new();
    for (body, expected) in MODE_ERRORS {
        std::fs::write(dir.join("m.tex"), format!("{body}\n\\bye\n")).unwrap();
        let out = crate::support::satex()
            .current_dir(&dir)
            .args(["lint", "--format", "json", "-f", "m.tex", "--set", "engine=pdftex"])
            .output()
            .expect("satex runs");
        let findings: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
        let errors: Vec<&str> =
            findings.iter().filter(|f| f["severity"] == "error").filter_map(|f| f["message"].as_str()).collect();
        let agrees = match expected {
            Some(text) => errors.iter().any(|e| e.contains(text)),
            None => errors.is_empty(),
        };
        if !agrees {
            wrong.push(format!("{body}: pdfTeX says {expected:?}, satex {errors:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
