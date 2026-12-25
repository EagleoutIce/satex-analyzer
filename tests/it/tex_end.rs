//! What satex says where a run ends must be what TeX says there: the message TeX
//! prints, at the line TeX names, and nothing from past a fatal stop. Each case's
//! expectation is pdfLaTeX's log (TeX Live 2026) for the same input.

/// `satex lint` of `source` as a LaTeX document on disk: each finding as `line code message`, then the lines of its
/// related places, each as `<line>`.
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
    // without `\end` pdfTeX aborts ("no legal \end found") and notes no group: `missing-end` says it
    let found = lint("group-unended", "\\documentclass{article}\n\\begin{document}\nText {open group\n");
    assert!(found.iter().any(|f| f.contains("missing-end")), "{found:#?}");
    assert!(found.iter().all(|f| !f.contains("open-at-end")), "{found:#?}");
}

/// Intuition: e-TeX's log lists every group and conditional open at the end with the line the document was on as it
/// opened ("simple group (level 1) entered at line 4"), also where a macro or a package holds the opener. A group that is
/// open because TeX deleted its `}` belongs to that error. Checked with pdfLaTeX's logs.
/// Bug pinned: only the innermost was said, at its token's place, so a `\begingroup` in a macro body or in latex.ltx was
/// reported there or not at all, and a widened level hid the outer ones.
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

/// Intuition: one rule for every error: it stands where the document's text TeX was working on stands, and what a
/// definition or an earlier line has to do with it is a related place. Errors and their causes as pdfLaTeX has them.
/// Bug pinned: in text a command collects (a frame) the error stood at the frame, at the first command in it or in the
/// macro's definition, and no place named the cause.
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
    // the line and code of the finding, words of it, and the line of the cause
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
            // said once
            let code = at.split(' ').nth(1).unwrap_or_default();
            let same = found.iter().filter(|f| f.contains(code) && f.contains(words)).count();
            (found.iter().filter(right).count() != 1 || same != 1).then(|| format!("{found:#?}"))
        },
    );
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

/// Intuition: a listing that never ends reads the rest of the file as text, `\end{document}` too, and TeX stops with no
/// word of the reason: the finding names the `\begin` and the `\end` spelled another way.
/// Bug pinned: it said the ending is missing and pointed at nothing, with `\end{document}` in the last line.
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

/// Intuition: a caption's text is written to the `.lof` as its page goes out, and where that is satex assumes. What the
/// text raises there stands at the text. A `\\` whose argument begins on the next line is TeX's to misread there: what
/// follows the first error of a call stands no earlier than it.
/// Bugs pinned: the caption's errors stood at `\end{figure}`, where TeX says nothing, and `Missing number` also in the
/// row above the `[ms]` pdfTeX names.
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

/// Intuition: only what TeX says before an error can be its cause. A body a command takes whole raises its own errors at
/// its `\begin`, above the `\end` that TeX has complained about already.
/// Bug class pinned: what came first was read off the source's order, so TeX's first error "may follow from" a later one.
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

/// Intuition: a file TeX could not find may define a name used behind it, never one used before it.
/// Bug class pinned: any missing file, even one read last, made every undefined name a mere warning.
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
    // nor does the use before it follow from the gap the file leaves
    assert!(found.iter().all(|f| !(f.contains("\\before") && f.contains("may follow from"))), "{found:#?}");
}

/// Intuition: TeX logs two errors where an undefined command stands in text before `\begin{document}`, and each is told.
/// Bug class pinned: a finding hid the one raised error at its place, whatever that error was about.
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

/// Intuition: `\keys_set:nn` outside `\ExplSyntaxOn` is `\keys` and four characters: no package that defines a `\keys`
/// repairs it, nor an escaped `_`. A command before a subscript stays an undefined command.
/// Bug class pinned: a name cut by category codes was looked up as if the author had meant the piece.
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

/// Intuition: `\msg_fatal:nn` says what is wrong, then stops TeX with a read from the terminal: one error. A `\read` that
/// nothing announced is an error of its own.
/// Bug class pinned: the stop of an error was a second error, listed before it.
#[test]
fn the_read_that_stops_a_fatal_message_is_no_second_error() {
    if !crate::support::installed() || !crate::support::installed_file_has("fontspec.sty", "cannot-use-pdftex") {
        return;
    }
    let raised = |tag: &str, head: &str| {
        let source = format!("\\documentclass{{article}}\n{head}\n\\begin{{document}}\nx\n\\end{{document}}\n");
        lint(tag, &source).into_iter().filter(|f| f.contains("raised-error")).collect::<Vec<_>>()
    };
    let fatal = raised("stop", "\\usepackage{fontspec}");
    assert!(matches!(&fatal[..], [one] if one.contains("requires either XeTeX or")), "{fatal:#?}");
    let bare = raised("read", "\\read16 to\\x");
    assert!(matches!(&bare[..], [one] if one.contains("cannot \\read from terminal")), "{bare:#?}");
}

/// Intuition: the kernel's `\@title` before any `\title` is an error message, not a title, with and without tagging, which
/// defines it anew. A title a class sets is one.
/// Bug class pinned: any text a field's macro expands to was the field, so `LaTeX Error: No \title given` was the title.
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

/// Intuition: at `\begin{document}` one list holds what many packages stored, with the options the document gave them. Only
/// the command that raises the error and its arguments tell where its text was written.
/// Bug class pinned: the first token of the document in the list was taken, babel's option for cleveref's error.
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
