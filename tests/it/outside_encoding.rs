//! `letter-outside-encoding`: where it fires, where it stays quiet, and what its fix writes.

use crate::support::installed;
use satex::analysis::machine::Machine;
use satex::project::config::{Config, Engine, Load};

/// The findings of the rule, and of `raised-error`, for a `class` document.
fn found(class: &str, preamble: &str, body: &str) -> (Vec<String>, usize) {
    found_by(None, class, preamble, body)
}

fn found_by(engine: Option<Engine>, class: &str, preamble: &str, body: &str) -> (Vec<String>, usize) {
    let source = format!("\\documentclass{{{class}}}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let cfg = Config { engine, load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let records = satex::linter::lint(&Machine::analyze(&source, None, &cfg));
    let of = |code: &'static str| records.iter().filter(move |r| r["code"] == code);
    let ours = of("letter-outside-encoding")
        .map(|r| format!("{} | {}", r["message"].as_str().unwrap_or_default(), r["fix"].as_str().unwrap_or_default()))
        .collect();
    (ours, of("raised-error").count())
}

#[test]
fn a_letter_the_encoding_lacks_is_reported_once_per_encoding() {
    if !installed() {
        return;
    }
    // class, preamble, body, then the encoding each finding names
    let t1 = "\\usepackage[T1]{fontenc}";
    let ot1 = "\\usepackage[OT1]{fontenc}";
    let plex = "\\usepackage[T1]{fontenc}\\usepackage{plex-serif}";
    let lgr = "\\usepackage[LGR,T1]{fontenc}";
    let cases: &[(&str, &str, &str, &[&str])] = &[
        ("article", "", "α", &["LGR"]),
        ("article", t1, "α", &["LGR"]),
        ("article", t1, "α β γ and again α", &["LGR"]),
        ("article", t1, "$α$", &["LGR"]),
        ("article", t1, "Ω\n\nand π", &["LGR"]),
        ("article", t1, "\\textbf{λ}", &["LGR"]),
        ("article", plex, "α", &["LGR"]),
        ("article", lgr, "α", &["LGR"]),
        ("article", lgr, "\\textalpha", &["LGR"]),
        ("article", "", "Привет", &["T2A"]),
        ("article", t1, "Ж и Ю", &["T2A"]),
        ("article", ot1, "\\guillemotleft x\\guillemotright", &["T1"]),
        ("article", ot1, "\\k{a}", &["T1"]),
        ("article", ot1, "\\DH", &["T1"]),
        ("article", "", "\\dj\\ and \\DH", &["T1"]),
        ("article", "", "\\th", &["T1"]),
        ("article", ot1, "\\guillemotleft\\ α Я", &["LGR", "T1", "T2A"]),
        ("article", t1, "α and Я", &["LGR", "T2A"]),
        ("report", t1, "α", &["LGR"]),
        ("book", "", "Я", &["T2A"]),
        ("article", t1, "\\begin{itemize}\\item α\\end{itemize}", &["LGR"]),
        ("article", t1, "\\newcommand\\greek{α}\\greek", &["LGR"]),
        ("article", t1, "\\iftrue α\\fi", &["LGR"]),
        // verbatim leaves the bytes of a UTF-8 letter active, and pdflatex stops there too
        ("article", t1, "\\begin{verbatim}\nα\n\\end{verbatim}", &["LGR"]),
        ("article", t1, "\\section{α}", &["LGR"]),
    ];
    for (class, preamble, body, want) in cases {
        let (said, raised) = found(class, preamble, body);
        let named: Vec<&str> =
            want.iter().filter(|e| said.iter().any(|s| s.contains(&format!("{e} ")))).copied().collect();
        assert_eq!((said.len(), &named[..]), (want.len(), *want), "{preamble} {body}: {said:?}");
        assert_eq!(raised, 0, "{preamble} {body}: said twice");
    }
}

#[test]
fn a_letter_the_run_can_set_is_left_alone() {
    if !installed() {
        return;
    }
    let t1 = "\\usepackage[T1]{fontenc}";
    let lgr = "\\usepackage[LGR,T1]{fontenc}";
    let plex = "\\usepackage[LGR,T1]{fontenc}\\usepackage{plex-serif}";
    let cases: &[(&str, &str, &str)] = &[
        ("article", t1, "Grüße, à côté, Łódź, \\guillemotleft x\\guillemotright\\ \\k{a} \\DH"),
        ("article", "", "Grüße, façade, naïve"),
        ("article", "", "Plain ASCII text."),
        ("article", "\\usepackage[OT1]{fontenc}", "Plain ASCII text."),
        ("article", "", "``Quotes'' -- and --- dashes."),
        ("article", t1, "\\texteuro\\ \\textdegree\\ \\textmu\\ \\textbullet"),
        ("article", "", "\\textcopyright\\ \\textregistered\\ \\texttrademark\\ \\textsection"),
        ("article", t1, "$\\alpha + \\beta$"),
        ("article", t1, "$\\Omega$ \\ensuremath{\\pi}"),
        ("article", "\\usepackage[T1]{fontenc}\\usepackage{plex-serif}", "$\\alpha$"),
        ("article", plex, "$\\alpha$"),
        ("article", lgr, "{\\fontencoding{LGR}\\selectfont α β}"),
        ("article", "\\usepackage[T2A,T1]{fontenc}", "{\\fontencoding{T2A}\\selectfont Привет}"),
        ("article", "\\usepackage[T2A]{fontenc}", "Привет"),
        ("article", "\\usepackage[greek,english]{babel}", "\\foreignlanguage{greek}{λόγος}"),
        ("article", "\\usepackage[russian]{babel}", "Привет"),
        ("article", "\\usepackage{textalpha}", "α and \\textbeta"),
        ("article", "\\usepackage{alphabeta}", "α and $α$"),
        ("article", t1, "\\begin{verbatim}\n\\DH Grüße \\alpha\n\\end{verbatim}"),
        ("article", t1, "\\verb|\\DH|"),
        ("article", t1, "x % α Привет"),
        ("article", t1, "\\iffalse α\\fi x"),
        ("article", t1, "\\newcommand\\unused{α}x"),
        ("article", "\\usepackage{fontspec}", "α Привет"),
        ("article", t1, "\\end{document} α"),
        ("article", t1, "\\typeout{x}y"),
        ("article", "\\usepackage{textcomp}", "\\textohm\\ \\textonehalf"),
    ];
    for (class, preamble, body) in cases {
        let (said, _) = found(class, preamble, body);
        assert!(said.is_empty(), "{preamble} {body}: {said:?}");
    }
    for engine in [Engine::LuaTeX, Engine::XeTeX] {
        let (said, _) = found_by(Some(engine), "article", "", "α Привет \\DH");
        assert!(said.is_empty(), "{engine:?}: {said:?}");
    }
}

#[test]
fn the_fix_keeps_the_default_and_leaves_no_error() {
    if !installed() {
        return;
    }
    let head = "\\documentclass{article}\n";
    let t1 = format!("{head}\\usepackage[T1]{{fontenc}}\n");
    let doc = |pre: &str, body: &str| format!("{pre}\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let both = format!("{head}\\usepackage[LGR,T1]{{fontenc}}\n");
    let cases = [
        ("greek", doc(&t1, "Text α β."), doc(&both, "Text {\\fontencoding{LGR}\\selectfont α β}.")),
        ("greek-math", doc(&both, "$α$"), doc(&both, "$\\mbox{\\fontencoding{LGR}\\selectfont α}$")),
        ("greek-script", doc(&both, "$x_α$"), doc(&both, "$x_{\\mbox{\\fontencoding{LGR}\\selectfont α}}$")),
        (
            "cyrillic",
            doc(head, "Привет"),
            doc(&format!("{head}\\usepackage[T2A,OT1]{{fontenc}}\n"), "{\\fontencoding{T2A}\\selectfont Привет}"),
        ),
        (
            "latin",
            doc(&format!("{head}\\usepackage[OT1]{{fontenc}}\n"), "\\guillemotleft x"),
            doc(&format!("{head}\\usepackage[OT1,T1]{{fontenc}}\n"), "\\guillemotleft x"),
        ),
        ("latin-new", doc(head, "\\DH"), doc(&t1, "\\DH")),
    ];
    for (name, source, want) in cases {
        let fixed = crate::fix::fix(name, &source, "letter-outside-encoding", true);
        assert_eq!(fixed.text, want, "{name}");
        assert!(fixed.remaining.is_empty(), "{name}: {:?}", fixed.remaining);
    }
}
