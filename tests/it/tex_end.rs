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
        .map(|r| {
            let about = r["related"].as_array().into_iter().flatten().map(|p| p["line"].to_string());
            let about = about.map(|line| format!(" <{line}>")).collect::<String>();
            let text = |key: &str| r[key].as_str().unwrap_or("").to_string();
            format!("{} {} {}{about}", r["line"], text("code"), text("message"))
        })
        .collect()
}

#[test]
fn nothing_is_reported_past_a_fatal_stop() {
    if !crate::support::installed() || !crate::support::installed_file_has("fontspec.sty", "cannot-use-pdftex") {
        return;
    }
    let found = lint(
        "fatal",
        "% !TeX program = pdflatex\n\\documentclass{article}\n\\usepackage{fontspec}\n\\begin{document}\nHello.\n\\end{document}\n",
    );
    assert!(found.iter().any(|f| f.contains("requires either XeTeX or")), "{found:#?}");
    assert!(found.iter().all(|f| !f.contains("expl-syntax-left-on") && !f.starts_with("null")), "{found:#?}");
}

#[test]
fn a_group_open_at_the_end_is_said() {
    if !crate::support::installed() {
        return;
    }
    let found = lint("group", "\\documentclass{article}\n\\begin{document}\nText {open group\n\\end{document}\n");
    assert!(found.iter().any(|f| f.contains("occurred inside a group at level 1")), "{found:#?}");
    // without `\end` pdfTeX aborts ("no legal \end found") and notes no group: `missing-end` says it
    let found = lint("group-unended", "\\documentclass{article}\n\\begin{document}\nText {open group\n");
    assert!(found.iter().any(|f| f.contains("missing-end")), "{found:#?}");
    assert!(found.iter().all(|f| !f.contains("open-at-end")), "{found:#?}");
}

#[test]
fn each_level_open_at_the_end_stands_where_the_document_opened_it() {
    if !crate::support::installed() {
        return;
    }
    let macros = "\\newcommand\\open{\\begingroup\\bfseries}\n\\newcommand\\when{\\ifnum1=1 }\n";
    let rows: [(&str, &str, &[u32]); 8] = [
        ("brace", "A {small\ncat", &[5]),
        ("two", "A {small\nB {cat", &[5, 6]),
        ("bgroup", "Text.\nA \\bgroup small", &[6]),
        ("macro", "A {small\nB \\open cat", &[5, 6]),
        ("conditional", "Text.\nA \\when cat", &[6]),
        ("closed", "A {small} cat\n\\when Yes.\\fi", &[]),
        ("deleted", "A {small $x}$ cat\nText.", &[]),
        ("environment", "Text.\n\\begin{center}\nText.", &[]),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |(name, body, lines)| {
            let source =
                format!("\\documentclass{{article}}\n{macros}\\begin{{document}}\n{body}\n\\end{{document}}\n");
            let found = lint(&format!("open-{name}"), &source);
            let line = |f: &String| f.split_once(" open-at-end ").and_then(|(l, _)| l.parse::<u32>().ok());
            let mut at: Vec<u32> = found.iter().filter_map(line).collect();
            at.sort_unstable();
            (at != *lines).then(|| format!("{found:#?}"))
        },
    );
}

#[test]
fn an_error_stands_at_the_text_tex_was_at_and_names_its_cause() {
    if !crate::support::installed() {
        return;
    }
    let article = |head: &str, body: &str| {
        format!("\\documentclass{{article}}\n{head}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
    };
    let frame = |head: &str, body: &str| {
        let body = format!("\\begin{{frame}}{{Plan}}\n{body}\n\\end{{frame}}");
        article(head, &body).replace("{article}", "{beamer}")
    };
    let rows: [(&str, String, &str, &str, &str); 8] = [
        (
            "unit",
            frame("\\newcommand\\w[1]{\\hspace{#1}}", "Text.\n\nmore \\w{3} text."),
            "7 raised-error",
            "Illegal unit",
            "<2>",
        ),
        (
            "body",
            frame("\\newcommand\\w{\\hspace{3}}", "Text.\n\nmore \\w{} text."),
            "7 raised-error",
            "Illegal unit",
            "<2>",
        ),
        (
            "mismatch",
            frame("", "\\begin{block}{Aim}\nText.\n\\end{alertblock}"),
            "7 environment-mismatch",
            "alertblock",
            "<5>",
        ),
        (
            "verbatim",
            article("\\usepackage{fancyvrb}", "\\begin{Verbatim}\na\nb\nc\n\\end{Verbatim} and run"),
            "8 raised-error",
            "Extraneous input",
            "",
        ),
        (
            "bibtex",
            article("\\usepackage{biblatex}\\newcommand\\sty{\\bibliographystyle{plain}}", "Text.\n\\sty"),
            "5 bibtex-command-under-biblatex",
            "",
            "<2>",
        ),
        (
            "label",
            article(
                "\\newcommand\\fig[1]{\\begin{figure}\\label{#1}\\caption{C}\\end{figure}}",
                "\\fig{a}\n\\fig{b}\nSee~\\ref{a} and~\\ref{b}.",
            ),
            "2 unnumbered-label",
            "",
            "<4> <5>",
        ),
        ("use", article("\\def\\pair(#1){#1}", "Text.\n\\pair[2]."), "5 raised-error", "doesn't match", "<2>"),
        ("expl", article("", "Text.\n\\ExplSyntaxOn\nMore."), "5 expl-syntax-left-on", "", ""),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |(name, source, at, words, cause)| {
            let found = lint(&format!("stands-{name}"), source);
            let right = |f: &&String| f.starts_with(at) && f.contains(words) && f.ends_with(cause);
            let code = at.split(' ').nth(1).unwrap_or_default();
            let same = found.iter().filter(|f| f.contains(code) && f.contains(words)).count();
            (found.iter().filter(right).count() != 1 || same != 1).then(|| format!("{found:#?}"))
        },
    );
}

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

/// tex.web § 336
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

/// tex.web § 1095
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

#[test]
fn a_listing_left_open_to_the_end_is_named() {
    if !crate::support::installed_file_has("listings.sty", "\\lstnewenvironment") {
        return;
    }
    let source = |end: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage{{listings}}\n\\lstnewenvironment{{py}}{{}}{{}}\n\\begin{{document}}\n\
             \\begin{{py}}\nx\n\\end{{py}}\n\\begin{{py}}\ny\n\\end{{{end}}}\nz\n\\end{{document}}\n"
        )
    };
    let ends = |tag: &str, end: &str| {
        let found = lint(tag, &source(end));
        found.into_iter().filter(|f| f.contains("missing-end")).collect::<Vec<_>>()
    };
    let wrong = ends("listing-open", "Py");
    assert!(wrong.len() == 1 && wrong[0].ends_with(" <8> <10>"), "{wrong:#?}");
    assert!(ends("listing-closed", "py").is_empty());
}

#[test]
fn an_error_stands_at_the_text_that_raises_it() {
    if !crate::support::installed() {
        return;
    }
    let raised = |tag: &str, body: &str| -> Vec<u32> {
        let found = lint(tag, &format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n"));
        let rows = found.iter().filter(|f| f.contains("raised-error"));
        let mut lines: Vec<u32> = rows.filter_map(|f| f.split(' ').next()?.parse().ok()).collect();
        lines.dedup();
        lines
    };
    let float = "\\begin{figure}\n\\caption{The log \\verb|run_all.sh|.}\n\\end{figure}\nText.\n";
    assert_eq!(raised("shipped", float), [4]);
    let table = "\\begin{tabular}{lr}\na & b \\\\\n[ms] & 12 \\\\\n\\end{tabular}\n";
    assert_eq!(raised("next-line", table), [5]);
}

#[test]
fn an_error_never_follows_from_a_later_one() {
    if !crate::support::installed() {
        return;
    }
    let display = "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\n\\begin{multline}\n  a + b \\\\\n  \
                   c \\shoveleft\n\\end{multline}\n\\end{document}\n";
    let frame = "\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}\n\\begin{columns}\\begin{column}{1cm}\na\n\
                 \\end{colum}\\end{columns}\n\\end{frame}\n\\end{document}\n";
    for (tag, source, first) in
        [("order-display", display, "ended by \\end{$}"), ("order-frame", frame, "\\end{colum}")]
    {
        let found = lint(tag, source);
        let said = found.iter().find(|f| f.contains("environment-mismatch") && f.contains(first));
        assert!(said.is_some_and(|f| !f.contains("may follow from")), "{tag}: {found:#?}");
    }
}

/// The one cause is shown, its hundreds of echoes are counted.
#[test]
fn a_missing_file_is_one_finding() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("one-missing-file"));
    let body: String = ('a'..='z').map(|c| format!("\\own{c}{{x}} \\begin{{env{c}}}y\\end{{env{c}}}\n")).collect();
    let source =
        format!("\\documentclass{{article}}\n\\usepackage{{gone}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
    std::fs::write(dir.join("main.tex"), source).unwrap();
    let out = crate::support::satex().args(["lint", "--color", "never", "-f", "main.tex"]).current_dir(&dir).output();
    let text = String::from_utf8(out.unwrap().stdout).unwrap();
    assert!(text.contains("gone") && text.contains("withheld"), "{text}");
    assert!(!text.contains("\\owna") && !text.contains("enva"), "{text}");
}

#[test]
fn a_missing_file_excuses_only_what_is_used_behind_it() {
    if !crate::support::installed() {
        return;
    }
    let source =
        "\\documentclass{article}\n\\begin{document}\n\\before\n\n\\input{gone}\n\n\\behind\n\\end{document}\n";
    let found = lint("excused", source);
    let excused = |name: &str| {
        let mut of = found.iter().filter(|f| f.contains("undefined-control-sequence") && f.contains(name));
        of.next().unwrap_or_else(|| panic!("{name}: {found:#?}")).contains("unless the file missing at")
    };
    assert_eq!((excused("\\before"), excused("\\behind")), (false, true), "{found:#?}");
    assert!(found.iter().all(|f| !(f.contains("\\before") && f.contains("may follow from"))), "{found:#?}");
}

#[test]
fn an_undefined_command_hides_no_other_error_at_its_place() {
    if !crate::support::installed() {
        return;
    }
    let source =
        "\\documentclass{article}\n\\def\\a#1{#1}\n\\a{\\undefinedthing abc}\n\\begin{document}\n\\end{document}\n";
    let found = lint("both", source);
    for told in ["undefined-control-sequence", "Missing \\begin{document}"] {
        assert!(found.iter().any(|f| f.starts_with("3 ") && f.contains(told)), "{told}: {found:#?}");
    }
}

#[test]
fn a_name_cut_by_category_codes_is_told_whole() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-cut-name"));
    let rows = |body: &str| -> Vec<serde_json::Value> {
        let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
        std::fs::write(dir.join("doc.tex"), source).unwrap();
        let args = ["lint", "-f", "doc.tex", "--format", "json"];
        let out = crate::support::satex().args(args).current_dir(&dir).output().unwrap();
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
        rows.into_iter().filter(|r| r["category"] == "correctness").collect()
    };
    let cut = rows("\\keys_set:nn{a}{b}");
    let undefined = cut.iter().find(|r| r["code"] == "undefined-control-sequence").expect("the undefined name");
    assert!(undefined["message"].as_str().unwrap().contains("\\keys_set:nn"), "{undefined}");
    assert!(undefined["fix"].as_str().unwrap().contains("\\ExplSyntaxOn"), "{undefined}");
    assert!(cut.iter().all(|r| r.get("edits").is_none()), "{cut:#?}");
    let subscript = rows("$\\nosuchname_a:b$");
    let undefined = subscript.iter().find(|r| r["code"] == "undefined-control-sequence").expect("the undefined name");
    assert!(!undefined["fix"].to_string().contains("ExplSyntaxOn"), "{undefined}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_read_that_stops_a_fatal_message_is_no_second_error() {
    if !crate::support::installed() || !crate::support::installed_file_has("fontspec.sty", "cannot-use-pdftex") {
        return;
    }
    let raised = |tag: &str, head: &str| {
        let source = format!(
            "% !TeX program = pdflatex\n\\documentclass{{article}}\n{head}\n\\begin{{document}}\nx\n\\end{{document}}\n"
        );
        lint(tag, &source).into_iter().filter(|f| f.contains("raised-error")).collect::<Vec<_>>()
    };
    let fatal = raised("stop", "\\usepackage{fontspec}");
    assert!(matches!(&fatal[..], [one] if one.contains("requires either XeTeX or")), "{fatal:#?}");
    let bare = raised("read", "\\read16 to\\x");
    assert!(matches!(&bare[..], [one] if one.contains("cannot \\read from terminal")), "{bare:#?}");
}

#[test]
fn a_field_nothing_set_has_no_value() {
    if !crate::support::installed() || !crate::support::tagging_installed() {
        return;
    }
    let fields = |head: &str| {
        let source = format!("{head}\\begin{{document}}\nHello.\n\\end{{document}}\n");
        let fields = crate::support::analyze_latex(&source).metadata.clone();
        fields.iter().filter(|m| m.field != "date").map(|m| format!("{}={}", m.field, m.text)).collect::<Vec<_>>()
    };
    let tagged = "\\DocumentMetadata{tagging=on, pdfstandard=ua-2}\n\\documentclass{article}\n";
    assert_eq!(fields(tagged), Vec::<String>::new());
    assert_eq!(fields(&format!("{tagged}\\title{{Tides}}\n")), ["title=Tides"]);
    assert_eq!(fields("\\documentclass{article}\n\\makeatletter\\def\\@title{Tides}\\makeatother\n"), ["title=Tides"]);
}

#[test]
fn an_error_of_a_shared_hook_names_no_text_of_another_package() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage[english]{babel}\n\\usepackage{cleveref}\n\\usepackage{glossaries}\n\
                  \\begin{document}\n\\end{document}\n";
    let found = lint("hook", source);
    let error = found.iter().find(|f| f.contains("cleveref must be loaded after")).expect("cleveref's error");
    assert!(!error.contains("<2>") && error.contains("<3>"), "babel stands on line 2: {found:#?}");
}

fn errors(tag: &str, source: &str) -> Vec<String> {
    lint(tag, source).into_iter().filter(|f| f.split(' ').nth(1) == Some("raised-error")).collect()
}

/// tex.web § 1014, ltpage.dtx: the head of a page is set when it is shipped, with that page's marks.
#[test]
fn a_running_head_errs_with_the_marks_of_its_page() {
    if !crate::support::installed() {
        return;
    }
    let doc = |body: &str| {
        format!(
            "\\documentclass{{article}}\n\\pagestyle{{myheadings}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
        )
    };
    for (tag, body) in [
        ("first", "\\markright{b & c}y"),
        ("line", "x\\markright{b & c}"),
        ("paragraph", "x\\par\\markright{b & c}y"),
        ("section", "\\section{A}\\markright{b & c}y"),
        ("optional", "\\pagestyle{headings}\\section[b & c]{A}x"),
        ("list", "x\\begin{itemize}\\item a\\item b\\end{itemize}\\markright{b & c}y"),
        ("pages", "x\n\ny\n\n\\newpage z\n\n\\markright{b & c}\n\nw"),
        ("display", "x \\[x\\] y\\par\\markright{b & c}z"),
        ("behind", "\\markright{b & c}x \\[x\\]"),
        ("number", "x\\markright{b & c}\n\\begin{equation}x\\end{equation}\ny"),
        ("footnote", "y\\footnote{x}\\par\\markright{b & c}z"),
        ("inline", "\\markright{b & c}\\parbox{2cm}{$\\frac{a}{b}$ x}"),
    ] {
        let found = errors(&format!("mark-{tag}"), &doc(body));
        assert!(found.iter().any(|f| f.contains("Misplaced alignment tab character &")), "{body}: {found:?}");
    }
    for (tag, body) in [
        ("escaped", "x\\par\\markright{b \\& c}y"),
        ("unshown", "\\pagestyle{plain}x\\par\\markright{b & c}y"),
        ("later", "x\\par\\markright{b \\& c}y\n\n\\thispagestyle{empty}\\markright{b & c}"),
    ] {
        assert_eq!(errors(&format!("mark-{tag}"), &doc(body)), Vec::<String>::new(), "{body}");
    }
}

/// listings types its error itself and then asks for another file name (`\lst@MissingFileError`).
#[test]
fn a_listing_file_that_is_missing_is_named() {
    if !crate::support::installed_file_has("listings.sty", "lst@MissingFileError") {
        return;
    }
    let doc = "\\documentclass{article}\n\\usepackage{listings}\n\\begin{document}\n\\lstinputlisting{nix.java}\n\\end{document}\n";
    let found = errors("listing", doc);
    assert!(matches!(&found[..], [f] if f.starts_with("4 ") && f.contains("File `nix(.java)' not found")), "{found:?}");
}

/// tex.web § 360: "*** (job aborted, no legal \end found)", and pdfTeX writes no PDF.
#[test]
fn a_run_without_a_legal_end_says_that_no_pdf_is_written() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-no-legal-end"));
    for (body, stops) in [
        ("Text.\n\\end{document}", false),
        ("a $x_1 b\n\\end{document}", false),
        ("Text.", true),
        ("a \\textbf{abc\n\\end{document}", true),
        ("\\begin{figure}a\n\\end{document}", true),
    ] {
        let doc = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n");
        std::fs::write(dir.join("doc.tex"), doc).unwrap();
        let out = crate::support::satex().args(["lint", "-f", "doc.tex"]).current_dir(&dir).output().unwrap();
        let out = String::from_utf8_lossy(&out.stdout);
        assert_eq!(out.contains("writes no PDF"), stops, "{body}: {out}");
        assert_eq!(out.contains("complete: the run reached the end"), !stops, "{body}: {out}");
    }
}
