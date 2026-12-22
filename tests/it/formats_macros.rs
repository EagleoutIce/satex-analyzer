//! Macro packages on plain TeX, each checked against the engine that ran it once while
//! the row was written: `tex` for the Knuth-style sets, `etex` where the package needs
//! e-TeX (`\ifcsname`, `\detokenize`). SaTeX must agree: it ends the run, raises an
//! error exactly where the engine does, and typesets the text the engine did.

use std::path::PathBuf;

/// Intuition: a package loaded on plain TeX is the common case outside LaTeX; one row per
/// distinct package family, since each exercises other machinery (`\csname` registries,
/// `\catcode` games, `\input` of `.sty` through miniltx, e-TeX only code).
///
/// `raises`: whether the engine raised an error. `text`: a piece of the typeset text.
fn agrees(fixture: &str, input: &str, raises: bool, text: &str) {
    let kpse = std::process::Command::new("kpsewhich").arg(input).output();
    if !kpse.is_ok_and(|o| o.status.success()) {
        assert!(std::env::var("SATEX_REQUIRE_TEX").as_deref() != Ok("1"), "{input} is not installed");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/formats/macros");
    let run = |args: &[&str]| {
        let out = crate::support::satex()
            .args(args)
            .args(["-f", fixture, "--set", "kernel=plain"])
            .current_dir(&dir)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let findings: serde_json::Value = serde_json::from_str(&run(&["lint", "--format", "json"])).unwrap();
    let errors = findings.as_array().unwrap().iter().filter(|r| r["severity"] == "error").count();
    assert_eq!(
        errors > 0,
        raises,
        "{fixture}: the engine {} an error: {findings}",
        if raises { "raised" } else { "raised nothing" }
    );
    let end = run(&["lint"]);
    assert!(end.contains("complete: the run reached the end") || raises, "{fixture}: {end}");
    let typeset = run(&["query", "typeset"]);
    assert!(typeset.contains(text), "{fixture}: expected `{text}` in\n{typeset}");
}

macro_rules! rows {
    ($($name:ident: $fixture:literal, $input:literal, $raises:literal, $text:literal;)*) => {
        $(#[test] fn $name() { agrees(concat!($fixture, ".tex"), $input, $raises, $text) })*
    };
}

rows! {
    eplain_cross_reference: "eplain-xref", "eplain.tex", false, "See p.1.1."; // \definexref registry read by \xref
    eplain_numbered_list: "eplain-hlist", "eplain.tex", false, "1) First item."; // counters inside \numberedlist
    manmac_section: "manmac-sections", "manmac.tex", false, "Start"; // Knuth's manual macros, fonts and logos
    webmac_section: "webmac-doc", "webmac.tex", false, "Intro"; // WEB macros, \fin balancing conditionals
    texinfo_short: "texinfo-short", "texinfo.tex", false, "Hello world"; // the big texinfo.tex under plain
    btxmac_citation: "btxmac-bib", "btxmac.tex", false, "Cited"; // bibliography macros without a .bbl
    miniltx_keyval: "miniltx-keyval", "miniltx.tex", false, "Width is 3cm."; // LaTeX \define@key in plain
    miniltx_graphicx: "miniltx-graphicx", "graphicx.sty", false, "Turned"; // graphics.sty on miniltx
    miniltx_xcolor: "miniltx-xcolor", "xcolor.sty", true, "red"; // xcolor needs the LaTeX kernel: engine errors
    tikz_plain: "tikz-plain", "tikz.tex", false, "AB"; // pgf in plain, nodes and a path
    pstricks_plain: "pstricks-plain", "pstricks.tex", true, ""; // pstricks wants expl3: engine errors
    // The MWEs of the four above, each checked with etex.
    let_hash_parameter: "let-hash", "plain.tex", false, "(A,B)"; // miniltx's `\@hash@`: a name let to `#` is `#` in `\def`
    value_never_run: "value-loop", "plain.tex", false, "Text"; // texinfo's `\value`: recording a counter runs no macro
    open_conditional_at_end: "open-if", "plain.tex", false, "Open"; // webmac's `\ifon`: `\end` closes it with a note
    library_undefined: "lib-undefined", "tikzlibrarypgfplots.decorations.softclip.code.tex", true, ""; // TeX's error in library code
}
