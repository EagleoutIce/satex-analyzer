//! `satex query outline`: headings, captions and the lines a document adds to its lists, with the numbers, pages
//! and labels the build gives them.

use satex::queries::query::{Filter, Query, run};

/// The outline of `files` (the first is the main one), a row as `kind|number|title|page|label|file:line`.
fn outline(name: &str, files: &[(&str, &str)]) -> Vec<String> {
    let dir = crate::support::tmp_root().join(format!("outline-{name}"));
    for (file, text) in files {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let main = dir.join(files[0].0);
    let a = satex::analysis::machine::Machine::analyze(files[0].1, Some(&main), &crate::support::config());
    let rows = run(&a, Query::Outline, &Filter::Always);
    rows.iter()
        .map(|r| {
            let s = |k: &str| r.get(k).and_then(|v| v.as_str()).unwrap_or("-").to_string();
            let at = format!("{}:{}", s("file"), r["line"]);
            [s("kind"), s("number"), s("title"), s("page"), s("label"), at].join("|")
        })
        .collect()
}

fn body(class: &str, text: &str) -> String {
    format!("\\documentclass{{{class}}}\n\\begin{{document}}\n{text}\n\\end{{document}}\n")
}

/// The outline is the document's plan in the order of the source. pdflatex writes the figure's line before
/// the section's, since the float is shipped first.
#[test]
fn headings_captions_and_labels_in_reading_order() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\section{One}\\label{s:one}\nText.\n\\begin{figure}x\\caption{A fig}\\label{f:a}\\end{figure}\n\\subsection{Two}\\label{s:two}\nMore.";
    let rows = outline("order", &[("m.tex", &body("article", text))]);
    assert_eq!(
        rows,
        ["section|1|One|1|s:one|m.tex:3", "figure|1|A fig|1|f:a|m.tex:5", "subsection|1.1|Two|1|s:two|m.tex:6",]
    );
}

/// What the document adds itself is there too, and a starred heading, which no list has.
#[test]
fn added_lines_and_starred_headings() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\section*{Preface}\n\\addcontentsline{toc}{section}{Extra}\nText.\n\n\\addtocontents{toc}{\\protect\\vspace{1em}}\n\\section{One}\nMore.";
    let rows = outline("added", &[("m.tex", &body("article", text))]);
    assert_eq!(
        rows,
        [
            "unlisted|-|Preface|-|-|m.tex:3",
            "section|-|Extra|1|-|m.tex:4",
            "added|-|\\vspace{1em}|-|-|m.tex:7",
            "section|1|One|1|-|m.tex:8",
        ]
    );
}

/// `\chapter` writes spacing into the lists of figures and tables (report.cls). That is the class's line, not the
/// document's. The same line from a macro of the document is the document's.
#[test]
fn spacing_a_class_writes_is_no_entry() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\newcommand\\gap{\\addtocontents{toc}{\\protect\\bigskip}}\n\\chapter{A}\nx\n\\gap\n\\chapter{B}\ny";
    let rows = outline("class", &[("m.tex", &body("report", text))]);
    assert_eq!(rows, ["chapter|1|A|1|-|m.tex:4", "added|-|\\bigskip|-|-|m.tex:6", "chapter|2|B|2|-|m.tex:7"]);
}

/// Every `\include` has an `.aux` file of its own. Two sections of one title get their own numbers.
#[test]
fn equal_titles_in_included_files_keep_their_numbers() {
    if !crate::support::installed() {
        return;
    }
    let main = body("report", "\\include{z}\n\\include{a}\n\\chapter{End}\nx");
    let part = |t: &str| format!("\\chapter{{{t}}}\n\\section{{Summary}}\\label{{s:{t}}}\nText.\n");
    let rows = outline("include", &[("m.tex", &main), ("z.tex", &part("Z")), ("a.tex", &part("A"))]);
    assert_eq!(
        rows,
        [
            "chapter|1|Z|1|-|z.tex:1",
            "section|1.1|Summary|1|s:Z|z.tex:2",
            "chapter|2|A|2|-|a.tex:1",
            "section|2.1|Summary|2|s:A|a.tex:2",
            "chapter|3|End|3|-|m.tex:5",
        ]
    );
}

/// The heading `\tableofcontents` prints stands in no list, nor do the entries it prints count twice.
#[test]
fn a_table_of_contents_repeats_no_entry() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\tableofcontents\n\\section{One}\nText.\n\\begin{table}\\caption[Short]{A long one}\\end{table}";
    let rows = outline("toc", &[("m.tex", &body("article", text))]);
    assert_eq!(rows, ["unlisted|-|Contents|-|-|m.tex:3", "section|1|One|1|-|m.tex:4", "table|1|Short|1|-|m.tex:6"]);
}

/// No heading, no row. A number the run cannot know is left out rather than guessed.
#[test]
fn nothing_is_made_up() {
    if !crate::support::installed() {
        return;
    }
    assert!(outline("none", &[("m.tex", &body("article", "Only text, see \\textbf{bold words}."))]).is_empty());
    let text = "\\setcounter{section}{\\pdfuniformdeviate 9}\n\\section{Any}\nText.";
    let rows = outline("unknown", &[("m.tex", &body("article", text))]);
    assert_eq!(rows, ["section|-|Any|1|-|m.tex:4"]);
}

/// hyperref adds an anchor to every entry, and KOMA-Script numbers in its own command (`\nonumberline`).
#[test]
fn packages_that_change_the_entries() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\section{One}\\label{s:one}\nText.\n\\addsec{Plain}\nMore.";
    let source = body("scrartcl", text).replace("\\begin{document}", "\\usepackage{hyperref}\\begin{document}");
    let rows = outline("koma", &[("m.tex", &source)]);
    assert_eq!(rows, ["section|1|One|1|s:one|m.tex:3", "section|-|Plain|1|-|m.tex:5"]);
}

/// A title is what the list prints: umlauts, math, a font change at its start. pdfTeX reads `ü` as two active bytes.
/// `Chapter 1` above the title is part of the heading, not a second one.
#[test]
fn titles_keep_umlauts_math_and_fonts() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\chapter{Über \\& unter}\n\\section{\\texttt{code} here}\nText.\n\\section{Two~words}\nText.\n\\section*{Übrig}\nText.";
    let rows = outline("titles", &[("m.tex", &body("report", text))]);
    assert_eq!(
        rows,
        [
            "chapter|1|Über & unter|1|-|m.tex:3",
            "section|1.1|code here|1|-|m.tex:4",
            "section|1.2|Two words|1|-|m.tex:6",
            "unlisted|-|Übrig|-|-|m.tex:8",
        ]
    );
}

/// beamer's lines have numbers where LaTeX's have the level (`\beamer@subsectionintoc{1}{1}{Sub}…`).
#[test]
fn beamer_sections_have_their_titles() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\section{Intro}\n\\subsection{Sub}\n\\begin{frame}{Title}x\\end{frame}";
    let rows = outline("beamer", &[("m.tex", &body("beamer", text))]);
    let rows: Vec<&str> = rows.iter().map(String::as_str).filter(|r| !r.starts_with("unlisted")).collect();
    assert_eq!(rows, ["section|-|Intro|-|-|m.tex:3", "subsection|-|Sub|-|-|m.tex:4"]);
}

/// Bug pinned: each of 70 sections stood on "page 1" though pdflatex sets them on ten pages. Pages break only where
/// forced (`analysis.assume_forced_page_breaks`), so behind a page that filled a number is the least there is.
#[test]
fn a_page_number_behind_a_full_page_is_a_least_one() {
    if !crate::support::installed() {
        return;
    }
    let sections: String = (0..70).map(|i| format!("\\section{{Part {i}}}\nSome words.\n\n")).collect();
    let rows = outline("filled", &[("m.tex", &body("article", &sections))]);
    let page = |row: &String| row.split('|').nth(3).unwrap().to_string();
    assert_eq!((page(&rows[0]), page(&rows[69])), ("1".to_string(), "1+".to_string()), "{rows:?}");
}
