//! A file that is no document of its own: read as a part of the document that reads it, else as the body of one that is
//! not known.

use crate::support::{installed, scratch_dir, tmp_root};
use satex::analysis::facts::PREAMBLE;
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, Load};
use serde_json::Value;

/// What a writer has in a chapter: a heading, typed quotes, a space before a comma, a reference to another chapter and
/// a command of the preamble's.
const CHAPTER: &str =
    "\\section{Intro}\nHe said \"hello\" to me , and left.\n\nAs Figure \\ref{x} shows, \\thetool{fast}.\n";

/// `text` analyzed as the file `name`, alone in a folder.
fn alone(name: &str, text: &str) -> Analysis {
    let dir = scratch_dir(tmp_root().join(format!("fragment-{name}")));
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    Machine::analyze(text, Some(&path), &cfg)
}

/// The JSON findings of `satex lint -f file` in `dir`, and what it said beside them.
fn lint(dir: &std::path::Path, file: &str) -> (Vec<Value>, String) {
    let out = crate::support::satex()
        .args(["lint", "-f", file, "--no-config", "--format", "json"])
        .current_dir(dir)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    (serde_json::from_slice(&out.stdout).expect("the findings as JSON"), String::from_utf8_lossy(&out.stderr).into())
}

fn codes(found: &[impl std::ops::Index<&'static str, Output = Value>]) -> Vec<&str> {
    found.iter().filter_map(|f| f["code"].as_str()).collect()
}

/// Intuition: a chapter is read by a document that is not here, so its class and commands exist, only unknown. Bug
/// pinned: the chapter ran as a whole document. `\nullfont` was in force, so each letter was a finding and the rules
/// about text saw none, `\section` was undefined and `Missing \begin{document}` was raised.
#[test]
fn a_chapter_alone_is_read_in_the_body_of_an_unknown_document() {
    if !installed() {
        return;
    }
    let analysis = alone("chapter.tex", CHAPTER);
    let found = satex::linter::lint(&analysis);
    let codes = codes(&found);
    for wanted in ["wrong-quote-character", "space-before-punctuation"] {
        assert!(codes.contains(&wanted), "{wanted}: {codes:?}");
    }
    assert!(!codes.contains(&"missing-character"), "{codes:?}");
    // an error would hold in every document that reads the chapter
    let errors: Vec<_> = found.iter().filter(|f| f["severity"] == "error").collect();
    assert!(errors.is_empty(), "{errors:?}");
    let tool = found.iter().find(|f| f["name"] == "\\thetool").expect("the unknown command is noted");
    assert_eq!((&tool["severity"], &tool["category"]), (&"info".into(), &"precision".into()), "{tool:?}");
    // the assumption by name, once
    assert_eq!(found.iter().filter(|f| f["name"] == PREAMBLE).count(), 1, "{found:?}");
    let text: String = analysis.facts.text.chars.chars().collect();
    assert!(text.contains("Intro") && text.contains("fast"), "{text}");
}

/// Intuition: what an unknown environment reads is its own business: `_`, `&` and `#` are text in a listing and `\end`
/// closes what the preamble defines. TeX's errors there come from the missing definition. Bug pinned: one listing,
/// one theorem and one display of a chapter raised a dozen warnings behind the notes that name them.
#[test]
fn what_follows_an_unknown_environment_is_only_noted() {
    if !installed() {
        return;
    }
    let source = "\\chapter{Intro}\\label{a}\nSee \\ref{a}.\n\\begin{lstlisting}\na_b & # c {\n\\end{lstlisting}\n\
                  \\begin{theorem}\nLet $\\RR$ be.\n\\end{theorem}\n\\begin{align}\na &= b\n\\end{align}\nDone \"here\".\n";
    let found = satex::linter::lint(&alone("rich.tex", source));
    let raised: Vec<_> = found.iter().filter(|f| f["category"] == "correctness").collect();
    assert!(raised.is_empty(), "{raised:?}");
    let noted = |name: &str| found.iter().any(|f| f["name"] == name && f["category"] == "precision");
    assert!(noted("\\chapter") && noted("lstlisting") && noted("align"), "{found:?}");
    assert!(codes(&found).contains(&"wrong-quote-character"), "{found:?}");
}

/// Intuition: an error before any unknown command is the chapter's own, whoever reads it. Control for the test above.
#[test]
fn an_error_of_the_chapters_own_is_reported() {
    if !installed() {
        return;
    }
    let found = satex::linter::lint(&alone("wrong.tex", "A\n\\begin{itemize}\n\\item one\n\\end{enumerate}\n"));
    let wrong = found.iter().find(|f| f["code"] == "environment-mismatch").expect("the mismatch is reported");
    assert_eq!(wrong["category"], "correctness", "{wrong:?}");
}

/// Intuition: the project says who reads the chapter, so its own preamble decides. Control for the test above: nothing
/// is assumed, `\thetool` is defined, and the label the other chapter sets is found.
#[test]
fn a_chapter_in_a_project_is_read_through_its_document() {
    if !installed() {
        return;
    }
    let dir = scratch_dir(tmp_root().join("fragment-project"));
    std::fs::create_dir_all(dir.join("chapters")).unwrap();
    let main = "\\documentclass{article}\n\\newcommand\\thetool[1]{Tool (#1)}\n\\begin{document}\n\\input{chapters/intro}\n\
                \\begin{figure}F\\caption{A}\\label{x}\\end{figure}\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    std::fs::write(dir.join("chapters/intro.tex"), CHAPTER).unwrap();
    let (found, said) = lint(&dir, "chapters/intro.tex");
    assert_eq!(said.matches("is read through its root ./main.tex").count(), 1, "{said}");
    let codes = codes(&found);
    assert!(codes.contains(&"wrong-quote-character"), "{codes:?}");
    assert!(!codes.contains(&"undefined-control-sequence") && !codes.contains(&"undefined-reference"), "{found:?}");
    assert!(!found.iter().any(|f| f["name"] == PREAMBLE), "{found:?}");
}

/// Intuition: a file that loads packages belongs above `\begin{document}`, where LaTeX allows `\usepackage`
/// (`\@preamblecmds` lists it). In the body its first line would raise `Can be used only in preamble`.
#[test]
fn a_part_of_the_preamble_is_read_in_the_preamble() {
    if !installed() {
        return;
    }
    let analysis = alone("setup.tex", "\\usepackage{xcolor}\n\\newcommand\\hot[1]{\\textcolor{red}{#1}}\n");
    let found = satex::linter::lint(&analysis);
    assert!(analysis.preamble_unknown().is_some_and(|d| d.message.contains("in the preamble")));
    // `lint` shows no finding of a library: xcolor sets the document's color outside any group
    let raised: Vec<_> = found.iter().filter(|f| f["category"] == "correctness" && f["origin"] == "document").collect();
    assert!(raised.is_empty(), "{raised:?}");
}

/// Intuition: a package, a class and a file of plain TeX are whole as they are: `\usepackage` or `\documentclass` reads
/// the first two (`load.alone`), `\bye` ends the third under plain TeX's own fonts. None is a chapter.
#[test]
fn a_package_a_class_and_plain_tex_are_no_fragments() {
    if !installed() {
        return;
    }
    let files = [
        ("mine.sty", "\\ProvidesPackage{mine}\n\\newcommand\\mine{x}\n"),
        ("mine.cls", "\\ProvidesClass{mine}\n\\LoadClass{article}\n"),
        ("letter.tex", "He said \"hello\" to me.\n\\bye\n"),
        ("whole.tex", "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n"),
    ];
    for (name, text) in files {
        let analysis = alone(name, text);
        assert!(analysis.preamble_unknown().is_none(), "{name}");
        let found = satex::linter::lint(&analysis);
        let codes = codes(&found);
        assert!(
            !codes.contains(&"missing-character") && !codes.contains(&"undefined-control-sequence"),
            "{name}: {found:?}"
        );
    }
}

/// Intuition: a file whose `\input` names its file by a macro is a document if that file is one, which only a run tells.
/// Bug pinned: a second class was put around it, and pdfTeX's clean document raised `Can be used only in preamble`.
#[test]
fn a_file_that_reads_a_whole_document_is_no_fragment() {
    if !installed() {
        return;
    }
    let dir = scratch_dir(tmp_root().join("fragment-wrapper"));
    std::fs::write(dir.join("whole.tex"), "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n").unwrap();
    std::fs::write(dir.join("chapter.tex"), "A chapter.\n").unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    for (file, fragment) in [("whole", false), ("chapter", true)] {
        let main = format!("\\def\\job{{{file}}}\n\\input\\job\n");
        let path = dir.join("main.tex");
        std::fs::write(&path, &main).unwrap();
        let analysis = Machine::analyze(&main, Some(&path), &cfg);
        assert_eq!(analysis.preamble_unknown().is_some(), fragment, "{file}");
        let found = satex::linter::lint(&analysis);
        assert!(!codes(&found).contains(&"raised-error"), "{file}: {found:?}");
    }
}

/// Intuition: the last line of the terminal says what the findings rest on, so nobody takes a chapter for checked whole.
#[test]
fn the_footer_names_the_assumption() {
    if !installed() {
        return;
    }
    let dir = scratch_dir(tmp_root().join("fragment-footer"));
    std::fs::write(dir.join("chapter.tex"), CHAPTER).unwrap();
    let out = crate::support::satex()
        .args(["lint", "-f", "chapter.tex", "--no-config"])
        .current_dir(&dir)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert_eq!(said.matches(PREAMBLE).count(), 1, "{said}");
}
