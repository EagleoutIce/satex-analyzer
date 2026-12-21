//! What satex says where a run ends must be what TeX says there: the message TeX prints, at the
//! line TeX names, and nothing from past a fatal stop. Each case's expectation is pdfLaTeX's log
//! (TeX Live 2026) for the same input.

/// `satex lint` of `source` as a LaTeX document on disk: each finding as `line code message`.
pub(crate) fn lint(tag: &str, source: &str) -> Vec<String> {
    let dir = crate::support::tmp_root().join(format!("satex-tex-end-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("doc.tex"), source).unwrap();
    let out =
        crate::support::satex().args(["lint", "-f", "doc.tex", "--format", "json"]).current_dir(&dir).output().unwrap();
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stderr)));
    let _ = std::fs::remove_dir_all(&dir);
    rows.iter()
        .map(|r| format!("{} {} {}", r["line"], r["code"].as_str().unwrap_or(""), r["message"].as_str().unwrap_or("")))
        .collect()
}

/// Intuition: TeX's fatal stop ends the run, so no finding can come from past it, nor from a run
/// end TeX never reached. Bug pinned: fontspec's fatal error under pdfTeX was followed by
/// `expl-syntax-left-on`, a judgment of the run's end state.
#[test]
fn nothing_is_reported_past_a_fatal_stop() {
    if !crate::support::installed() || !crate::support::installed_file_has("fontspec.sty", "cannot-use-pdftex") {
        return;
    }
    let found =
        lint("fatal", "\\documentclass{article}\n\\usepackage{fontspec}\n\\begin{document}\nHello.\n\\end{document}\n");
    assert!(found.iter().any(|f| f.contains("requires either XeTeX or")), "{found:#?}");
    assert!(found.iter().all(|f| !f.contains("expl-syntax-left-on") && !f.starts_with("null")), "{found:#?}");
}

/// Intuition: a group still open at `\end` is what TeX's log notes as "(\end occurred inside a
/// group at level 1)"; the document is wrong though it compiles. Bug pinned: satex said nothing.
#[test]
fn a_group_open_at_the_end_is_said() {
    if !crate::support::installed() {
        return;
    }
    let found = lint("group", "\\documentclass{article}\n\\begin{document}\nText {open group\n\\end{document}\n");
    assert!(found.iter().any(|f| f.contains("occurred inside a group at level 1")), "{found:#?}");
}

/// Intuition: `\endinput` ends the main file at its line, so TeX's "no legal \end found" stands
/// there, not at the file's last line it never read. Bug pinned: satex named the last line.
#[test]
fn the_missing_end_stands_where_the_input_stopped() {
    if !crate::support::installed() {
        return;
    }
    let found = lint(
        "endinput",
        "\\documentclass{article}\n\\begin{document}\nHello\n\\endinput\nIgnored line\n\\end{document}\n",
    );
    let end: Vec<_> = found.iter().filter(|f| f.contains("missing-end")).collect();
    assert!(!end.is_empty() && end.iter().all(|f| f.starts_with("4 ")), "{found:#?}");
}

/// Intuition: a file that ends inside a skipped conditional is TeX's "Incomplete \iffalse; all
/// text was ignored after line 4" (tex.web § 336), not the "File ended while scanning" of an
/// argument scan. Bug pinned: satex said "File ended while scanning conditional text".
#[test]
fn an_open_conditional_at_the_end_says_tex_words() {
    if !crate::support::installed() {
        return;
    }
    let found = lint(
        "openif",
        "\\documentclass{article}\n\\begin{document}\nBefore\n\\iffalse\nhidden text\n\\end{document}\n",
    );
    assert!(found.iter().any(|f| f.contains("Incomplete \\iffalse; all text was ignored after line 4")), "{found:#?}");
    assert!(found.iter().all(|f| !f.contains("while scanning conditional")), "{found:#?}");
}

/// Intuition: `\hrule` where TeX cannot take it gets TeX's own words, tex.web § 1095. Bug pinned:
/// satex said "\hrule in a box is dropped", a text of its own.
#[test]
fn a_misplaced_hrule_says_tex_words() {
    if !crate::support::installed() {
        return;
    }
    let found = lint(
        "hrule",
        "\\documentclass{article}\n\\begin{document}\n\\begin{tabular}{ll} a & b \\hline c & d \\\\ \\end{tabular}\n\\end{document}\n",
    );
    assert!(found.iter().any(|f| f.contains("You can't use `\\hrule' here except with leaders")), "{found:#?}");
    assert!(found.iter().all(|f| !f.contains("in a box is dropped")), "{found:#?}");
}
