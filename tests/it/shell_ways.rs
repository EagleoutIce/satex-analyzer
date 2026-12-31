//! `shell-escape` finds a command however the document gets it to the shell. Each way below ran its command in
//! TeX Live 2026 with `-shell-escape`, and none of the quiet ones did.

use crate::support::installed;
use satex::analysis::machine::Machine;
use satex::project::config::{Config, Engine, Load};

/// The programs `shell-escape` names, with where it finds them.
fn programs(engine: Engine, preamble: &str, body: &str) -> Vec<(String, u64)> {
    let source = format!("\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\nx{body}\n\\end{{document}}\n");
    let cfg =
        Config { engine: Some(engine), load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let records = satex::linter::lint(&Machine::analyze(&source, None, &cfg));
    let ours = records.iter().filter(|r| r["code"] == "shell-escape");
    ours.map(|r| (r["name"].as_str().unwrap_or_default().to_string(), r["line"].as_u64().unwrap_or(0))).collect()
}

const WRITTEN: &str = "\\begin{filecontents}[overwrite]{gen.tex}\nBODY\n\\end{filecontents}";

#[test]
fn every_way_to_the_shell_is_found() {
    if !installed() {
        return;
    }
    let written = |body: &str| WRITTEN.replace("BODY", body);
    let cases: &[(&str, &str)] = &[
        ("", r#"\input{|"touch q"}"#),
        ("", r#"\input|"touch q" "#),
        ("", r#"\input{"|touch q"}"#),
        ("", r"\csname input\endcsname{|touch}"),
        (r"\def\p{|}\def\c{touch q}", r"\input{\p\c}"),
        ("", r#"\input{^^7c"touch q"}"#),
        (r"\begingroup\lccode`!=`| \lowercase{\endgroup\def\p{!}}", r#"\input{\p"touch q"}"#),
        ("", r#"\input{|"touch \jobname"}"#),
        ("", r#"\newread\pipe \openin\pipe=|"touch q" "#),
        ("", r#"\newwrite\pipe \immediate\openout\pipe=|"touch q" "#),
        ("", r"\write18{touch q}"),
        ("", r"\immediate\write18{touch q}"),
        ("", r"\immediate\csname wri\string te\endcsname 18{touch q}"),
        ("", r"\scantokens{\immediate\write18{touch q}}"),
        (r"\let\sh\write", r"\immediate\sh18{touch q}"),
        (r"\chardef\x=18 ", r"\immediate\write\x{touch q}"),
        (r"\newcount\n \n=9 \multiply\n by2 ", r"\immediate\write\n{touch q}"),
        (r"\newcommand\run[1]{\immediate\write18{#1}}\newcommand\again{\run{touch q}}", r"\again"),
        (r"\AtEndDocument{\immediate\write18{touch q}}", ""),
        (r"\AddToHook{shipout/before}{\immediate\write18{touch q}}", ""),
        (r"\usepackage{shellesc}", r"\ShellEscape{touch q}"),
        ("", r"\ExplSyntaxOn \sys_shell_now:n{touch~q}\ExplSyntaxOff"),
    ];
    for (preamble, body) in cases {
        let found = programs(Engine::PdfTeX, preamble, body);
        assert!(found.iter().any(|(program, _)| program == "touch"), "{preamble} {body}: {found:?}");
    }
    // in a file the document writes itself, the finding stands where the document reads that file
    for body in [r"\immediate\write18{touch q}", r#"\input{|"touch q"}"#, r"\def\later{\immediate\write18{touch q}}"] {
        let found = programs(Engine::PdfTeX, &written(body), "\\input{gen}\n\\ifdefined\\later\\later\\fi");
        let reads = 3 + written(body).lines().count() as u64;
        let at = if body.contains("later") { reads + 1 } else { reads };
        assert_eq!(found, [("touch".to_string(), at)], "{body}");
    }
    // the bounding box of an EPS file is read by `\openin`, which only DVI output needs
    let dvi = programs(Engine::PdfTeX, r"\pdfoutput=0 \usepackage{graphicx}", r#"\includegraphics{|"touch q;".eps}"#);
    assert!(dvi.iter().any(|(program, _)| program == "touch"), "{dvi:?}");
    let lua =
        [r#"os.execute("touch q")"#, r#"io.popen("touch q"):close()"#, r#"local o = os; o["exe".."cute"]("touch q")"#];
    for code in lua {
        let found = programs(Engine::LuaTeX, "", &format!("\\directlua{{{code}}}"));
        assert!(found.iter().any(|(program, _)| program == "touch"), "{code}: {found:?}");
    }
}

#[test]
fn what_never_reaches_the_shell_stays_quiet() {
    if !installed() {
        return;
    }
    for (preamble, body) in [
        ("", r"% \immediate\write18{touch q}"),
        ("", r"\verb+\immediate\write18{touch q}+"),
        ("", r"\typeout{touch q}"),
        ("", r"\immediate\write16{touch q}"),
        ("", r"\iffalse\immediate\write18{touch q}\fi"),
        (r"\newcommand\never{\immediate\write18{touch q}}", ""),
        ("", r"a | touch q | b"),
    ] {
        let found = programs(Engine::PdfTeX, preamble, body);
        assert!(found.is_empty(), "{preamble} {body}: {found:?}");
    }
    let unread = programs(Engine::PdfTeX, &WRITTEN.replace("BODY", r"\immediate\write18{touch q}"), "");
    assert!(unread.is_empty(), "a written file nothing reads: {unread:?}");
}
