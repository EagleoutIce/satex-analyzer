//! Differential testing of satex's predictions against pdflatex (skipped without TeX).

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::support::analyze_latex;
use satex::analysis::machine::Machine;
use satex::project::config::Config;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Compiles,
    UndefinedControlSequence,
    AlreadyDefined,
    NotDefined,
    UndefinedEnvironment,
    FileNotFound,
}

const CLASSES: [(Verdict, &str, &str); 5] = [
    (Verdict::UndefinedControlSequence, "! Undefined control sequence", "undefined-control-sequence"),
    (Verdict::AlreadyDefined, "already defined", "already-defined"),
    (Verdict::UndefinedEnvironment, "! LaTeX Error: Environment", "undefined-environment"),
    (Verdict::NotDefined, " undefined.", "not-defined"),
    (Verdict::FileNotFound, "! LaTeX Error: File `", "unresolved-file"),
];

fn engine() -> Option<PathBuf> {
    let which = Command::new("kpsewhich").arg("--var-value=SELFAUTOLOC").output().ok()?;
    let directory = PathBuf::from(String::from_utf8(which.stdout).ok()?.trim());
    let binary = directory.join("pdflatex");
    binary.is_file().then_some(binary)
}

fn scratch() -> PathBuf {
    let directory = crate::support::tmp_root().join(format!("satex-differential-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("a scratch directory");
    // Absolute, since the engine runs inside it and a relative TMPDIR would point elsewhere.
    directory.canonicalize().expect("a scratch directory")
}

fn engine_verdict(binary: &Path, source: &str, name: &str) -> Verdict {
    let directory = scratch();
    let file = directory.join(format!("{name}.tex"));
    std::fs::write(&file, source).expect("writing the document");
    let output = Command::new(binary)
        .current_dir(&directory)
        .args(["-interaction=nonstopmode", "-halt-on-error", "-no-shell-escape"])
        .arg(&file)
        .output()
        .expect("running the engine");
    let log = String::from_utf8_lossy(&output.stdout);
    CLASSES
        .iter()
        .filter_map(|(verdict, marker, _)| log.find(marker).map(|at| (at, *verdict)))
        .min_by_key(|(at, _)| *at)
        .map_or(Verdict::Compiles, |(_, verdict)| verdict)
}

fn satex_verdict(source: &str, name: &str) -> Result<Verdict, String> {
    let directory = scratch();
    let file = directory.join(format!("{name}.tex"));
    std::fs::write(&file, source).expect("writing the document");
    let cfg = crate::support::discover(&directory);
    let analysis = Machine::analyze(source, Some(&file), &cfg);
    if !analysis.limits.is_empty() {
        let hits: Vec<String> = analysis.limits.iter().map(|h| format!("limits.{} x{}", h.key, h.count)).collect();
        return Err(hits.join(", "));
    }
    Ok(satex::linter::lint(&analysis)
        .into_iter()
        .filter(|record| record["origin"] == "document")
        .filter_map(|record| {
            let line = record["line"].as_u64().unwrap_or(0);
            let verdict =
                CLASSES.iter().find(|(_, _, code)| record["code"] == *code).map(|(verdict, _, _)| *verdict)?;
            Some((line, verdict))
        })
        .min_by_key(|(line, _)| *line)
        .map_or(Verdict::Compiles, |(_, verdict)| verdict))
}

const CASES: [(&str, &str, Verdict); 7] = [
    (
        "plain",
        r"\documentclass{article}
\begin{document}
Hello.
\end{document}
",
        Verdict::Compiles,
    ),
    (
        "defined",
        r"\documentclass{article}
\newcommand{\greet}{hello}
\begin{document}
\greet
\end{document}
",
        Verdict::Compiles,
    ),
    (
        "misspelled",
        r"\documentclass{article}
\newcommand{\greet}{hello}
\begin{document}
\greeet
\end{document}
",
        Verdict::UndefinedControlSequence,
    ),
    (
        "missing-package-command",
        r"\documentclass{article}
\begin{document}
\includegraphics{x}
\end{document}
",
        Verdict::UndefinedControlSequence,
    ),
    (
        "renewed-without-definition",
        r"\documentclass{article}
\renewcommand{\nosuchmacro}{x}
\begin{document}
Hello.
\end{document}
",
        Verdict::NotDefined,
    ),
    (
        "unknown-environment",
        r"\documentclass{article}
\begin{document}
\begin{nosuchenvironment}
x
\end{nosuchenvironment}
\end{document}
",
        Verdict::UndefinedEnvironment,
    ),
    (
        "missing-package",
        r"\documentclass{article}
\usepackage{nosuchpackage}
\begin{document}
Hello.
\end{document}
",
        Verdict::FileNotFound,
    ),
];

#[test]
fn satex_predicts_what_the_engine_does() {
    let Some(binary) = engine() else {
        eprintln!("no pdflatex found; skipping the differential suite");
        return;
    };
    let mut disagreements = Vec::new();
    for (name, source, expected) in CASES {
        let engine = engine_verdict(&binary, source, name);
        assert_eq!(engine, expected, "the case `{name}` does not describe the engine's behavior");
        let satex = satex_verdict(source, name);
        if satex.as_ref() != Ok(&engine) {
            disagreements.push(format!("{name}: satex said {satex:?}, the engine said {engine:?}"));
        }
    }
    assert!(disagreements.is_empty(), "{}", disagreements.join("\n"));
}

/// What a document reads back: a box dimension, the space factor or the list tail
/// (tex.web § 420, § 418, § 424). Each case runs through `pdftex -ini -etex` and satex
/// with no format, so both see INITEX's catcodes and parameters. Each puts its answer in `\r`.
const PRELUDE: &str = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\catcode`\\^=7 \\font\\f=cmr10 \\f ";

macro_rules! math_fonts {
    () => {
        concat!(
            r"\font\mi=cmmi10 \font\ms=cmmi7 \font\sy=cmsy10 \font\ss=cmsy7 \font\ex=cmex10 \font\rs=cmr7 \textfont0=\f \scriptfont0=\rs ",
            r"\textfont2=\sy \scriptfont2=\ss \scriptscriptfont2=\ss \textfont3=\ex \scriptfont3=\ex \scriptscriptfont3=\ex ",
        )
    };
}

macro_rules! math_setup {
    () => {
        concat!(
            math_fonts!(),
            r"\textfont1=\mi \scriptfont1=\ms \catcode`\$=3 \catcode`\_=8 \scriptspace=0.5pt \delimiterfactor=901 ",
            r#"\delimitershortfall=5pt \nulldelimiterspace=1.2pt \mathcode`x="7178 \mathcode`y="7179 \mathcode`i="7169 "#,
            r#"\mathcode`1="7031 \mathcode`2="7032 \mathcode`-="2200 \mathcode`=="303D \delcode`(="028300 \delcode`)="029301 "#,
        )
    };
}

const TYPESET_CASES: &[(&str, &str)] = &[
    ("hbox-empty", r"\setbox0=\hbox{}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("hbox-word", r"\setbox0=\hbox{abc}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("hbox-kern", r"\setbox0=\hbox{\kern3pt}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("hbox-negative-kern", r"\setbox0=\hbox{\kern-3pt}\xdef\r{\the\wd0}"),
    ("hbox-space", r"\setbox0=\hbox{a b}\xdef\r{\the\wd0}"),
    // tex.web §§ 755-758: a character script on a character nucleus.
    (
        "math-subscript",
        concat!(
            math_fonts!(),
            r"\textfont1=\mi \scriptfont1=\ms \catcode`\$=3 \catcode`\_=8 \scriptspace=0.5pt ",
            r"\setbox0=\hbox{$A_1$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"
        ),
    ),
    (
        "math-superscript",
        concat!(
            math_fonts!(),
            r"\textfont1=\mi \scriptfont1=\ms \catcode`\$=3 \scriptspace=0.5pt ",
            r"\setbox0=\hbox{$f^2x$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"
        ),
    ),
    // tex.web §§ 1145, 1199-1205: a display counts as three lines to `\prevgraf`. Equal short and normal skips keep the
    // size off `\predisplaysize`.
    (
        "display-in-paragraph",
        concat!(
            math_fonts!(),
            r"\textfont1=\mi \scriptfont1=\ms \catcode`\$=3 \catcode`\^=7 \hsize=100pt \parfillskip=0pt plus 1fil \baselineskip=12pt ",
            r"\abovedisplayskip=10pt \abovedisplayshortskip=10pt \belowdisplayskip=4pt \belowdisplayshortskip=4pt ",
            r"\setbox0=\vbox{a$$x^2$$\par\xdef\p{\the\prevgraf}}\xdef\r{\the\wd0,\the\ht0,\the\dp0,\p}"
        ),
    ),
    // tex.web § 1146: `\predisplaysize` tells the short skips from the long ones.
    (
        "display-short-skips",
        concat!(
            math_fonts!(),
            r"\textfont1=\mi \scriptfont1=\ms \catcode`\$=3 \catcode`\^=7 \hsize=100pt \parfillskip=0pt plus 1fil \baselineskip=12pt ",
            r"\abovedisplayskip=10pt \abovedisplayshortskip=10pt \belowdisplayskip=4pt \belowdisplayshortskip=4pt ",
            r"\setbox0=\vbox{a$$x$$\par}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"
        ),
    ),
    // § 1204: a number that fits goes beside the formula, in the same box.
    (
        "display-eqno",
        concat!(
            math_fonts!(),
            r"\textfont1=\mi \scriptfont1=\ms \catcode`\$=3 \catcode`\^=7 \hsize=100pt \parfillskip=0pt plus 1fil \baselineskip=12pt ",
            r"\abovedisplayskip=10pt \abovedisplayshortskip=10pt \belowdisplayskip=4pt \belowdisplayshortskip=4pt ",
            r"\setbox0=\vbox{a$$x\eqno\hbox{(1)}$$b\par}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"
        ),
    ),
    // tex.web §§ 749, 756: an operator in text style is a box on the axis. A subscript takes its italic correction
    // away, a superscript sits by the box's drops.
    (
        "math-op-scripts",
        concat!(math_setup!(), r#"\setbox0=\hbox{$\mathchar"1352_1^2x$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#),
    ),
    // § 750: `\limits` stacks the scripts above and below, `big_op_spacing1`-`5` apart.
    (
        "math-op-limits",
        concat!(math_setup!(), r#"\setbox0=\hbox{$\mathchar"1350\limits_1$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#),
    ),
    (
        "math-op-display",
        concat!(
            math_setup!(),
            r#"\setbox0=\hbox{$\displaystyle\mathchar"1350_{x=1}^2x$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#
        ),
    ),
    // §§ 749, 1186: `\mathop{…}` around a list is that list's box: no axis, no italic correction.
    // Its scripts sit by the box's drops. Unknown here once, a paragraph with `$\min$` had no known lines.
    (
        "math-op-group",
        concat!(math_setup!(), r#"\setbox0=\hbox{$\mathop{xy}_1^2x$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#),
    ),
    // § 1186: one ordinary character alone in the group is the operator character itself (§ 749).
    (
        "math-op-group-alone",
        concat!(math_setup!(), r#"\setbox0=\hbox{$\mathop{x}_1^2x$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#),
    ),
    (
        "math-op-group-alone-display",
        concat!(math_setup!(), r#"\setbox0=\hbox{$\displaystyle\mathop{x}_1^2x$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#),
    ),
    // § 750: the list's box takes limits in display style and after `\limits`. A kern keeps one character a list
    // (amsmath's `\qopname`).
    (
        "math-op-group-limits",
        concat!(
            math_setup!(),
            r#"\setbox0=\hbox{$\displaystyle\mathop{xy}_{x=1}^2x$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#
        ),
    ),
    (
        "math-op-group-displaylimits",
        concat!(
            math_setup!(),
            r#"\setbox0=\hbox{$\mathop{\kern0pt x}\displaylimits_1x\mathop{\kern0pt x}\limits_1^2$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#
        ),
    ),
    (
        "math-left-right",
        concat!(math_setup!(), r#"\setbox0=\hbox{$y\left(x^2\right)^2$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#),
    ),
    (
        "math-left-right-extensible",
        concat!(
            math_setup!(),
            r#"\setbox0=\hbox{$\left(\hbox{\vrule height 30pt depth 30pt}\right.$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#
        ),
    ),
    // § 738: an accent on a character, its scripts below the accent.
    (
        "math-accent-char",
        concat!(math_setup!(), r#"\setbox0=\hbox{$\mathaccent"705E x_i^2$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#),
    ),
    // § 738: an accent on a list is a box, which a script sits on by its drops. A wide one takes the largest successor
    // no wider.
    (
        "math-accent-list",
        concat!(
            math_setup!(),
            r#"\setbox0=\hbox{$\mathaccent"705E{xy}^2\mathaccent"7362{xxxxxx}$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#
        ),
    ),
    (
        "math-group-scripts",
        concat!(
            math_setup!(),
            r#"\mathcode`g="7167 \setbox0=\hbox{${g}_1{gx}_1^2$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#
        ),
    ),
    (
        "display-limits-delimiters-accent",
        concat!(
            math_setup!(),
            r"\parfillskip=0pt plus 1fil \baselineskip=12pt \abovedisplayskip=10pt \abovedisplayshortskip=10pt \belowdisplayskip=4pt \belowdisplayshortskip=4pt ",
            r#"\setbox0=\vbox{\hsize=100pt a$$\mathchar"1350_{i=1}^{2}\left\delimiter"26B30D x_i-\mathaccent"705E{x}_i\right\delimiter"26B30D^2$$\par}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#
        ),
    ),
    ("hbox-ligature", r"\setbox0=\hbox{ff}\xdef\r{\the\wd0}"),
    ("hbox-kern-pair", r"\setbox0=\hbox{Vo}\xdef\r{\the\wd0}"),
    ("hbox-nested", r"\setbox0=\hbox{\hbox{a}\hbox{b}}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    // tex.web § 463 `scan_rule_spec`: 0.4pt, the rest running.
    ("hbox-vrule", r"\setbox0=\hbox{\vrule}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("hbox-vrule-spec", r"\setbox0=\hbox{\vrule height 2pt depth 1pt width 5pt}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    // tex.web § 644: `to` and `spread` set the size whatever the list holds.
    ("hbox-to", r"\setbox0=\hbox to 0pt{abc}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("hbox-spread", r"\setbox0=\hbox spread 3pt{}\xdef\r{\the\wd0}"),
    // tex.web § 1113 `append_italic_correction`.
    ("hbox-italic", r"\setbox0=\hbox{f\/}\xdef\r{\the\wd0}"),
    ("hbox-italic-ligature", r"\setbox0=\hbox{ff\/}\xdef\r{\the\wd0}"),
    ("hbox-italic-after-kern", r"\setbox0=\hbox{a\kern1pt\/}\xdef\r{\the\wd0}"),
    ("hbox-italic-after-box", r"\setbox0=\hbox{\hbox{a}\/}\xdef\r{\the\wd0}"),
    // tex.web § 668 `vpack`, § 1086 `\boxmaxdepth` and § 1087 `\vtop`.
    ("vbox-empty", r"\setbox0=\vbox{}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("vbox-kern", r"\setbox0=\vbox{\kern3pt}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("vbox-box", r"\setbox0=\vbox{\hbox{abc}}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("vbox-box-depth", r"\setbox0=\vbox{\hbox{g}}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("vbox-box-kern", r"\setbox0=\vbox{\hbox{a}\kern3pt}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("vbox-kern-box", r"\setbox0=\vbox{\kern3pt\hbox{a}}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("vbox-hrule", r"\setbox0=\vbox{\hrule}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("vbox-spread", r"\setbox0=\vbox spread 3pt{}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    // §§ 651, 729: a rule as deep as its line, and a binary atom that turns ordinary, in wrapped lines.
    (
        "lines-after-running-rule",
        r"\setbox0=\vtop{\hsize100pt a longer text that must break somewhere \noindent\vrule height5pt width0pt  a longer text that must break somewhere \noindent\vrule height5pt width0pt  a longer text that must break somewhere }\xdef\r{\the\wd0,\the\ht0,\the\dp0}",
    ),
    (
        "lines-formula-ends-binary",
        r"\setbox0=\vtop{\hsize100pt a longer text that must break somewhere $2\times$ a longer text that must break somewhere $2\times$ a longer text that must break somewhere }\xdef\r{\the\wd0,\the\ht0,\the\dp0}",
    ),
    (
        "lines-formula-binary-before-relation",
        r"\setbox0=\vtop{\hsize100pt a longer text that must break somewhere $a+=b$ a longer text that must break somewhere $a+=b$ a longer text that must break somewhere }\xdef\r{\the\wd0,\the\ht0,\the\dp0}",
    ),
    (
        "lines-formula-binary-before-closing",
        r"\setbox0=\vtop{\hsize100pt a longer text that must break somewhere $(a+)+b-$ a longer text that must break somewhere $(a+)+b-$ a longer text that must break somewhere }\xdef\r{\the\wd0,\the\ht0,\the\dp0}",
    ),
    ("vtop-kern", r"\setbox0=\vtop{\kern3pt}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("vtop-box", r"\setbox0=\vtop{\hbox{abc}}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("vtop-kern-box", r"\setbox0=\vtop{\kern3pt\hbox{a}}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    // tex.web § 653, § 670, § 1073: `\raise` and relatives.
    ("hbox-raise", r"\setbox0=\hbox{\raise2pt\hbox{}}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("hbox-raise-word", r"\setbox0=\hbox{\raise2pt\hbox{abc}}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("hbox-lower-word", r"\setbox0=\hbox{\lower3pt\hbox{a}}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("vbox-moveright", r"\setbox0=\vbox{\moveright3pt\hbox{a}}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("vbox-moveleft", r"\setbox0=\vbox{\moveleft3pt\hbox{a}}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    ("hbox-raise-register", r"\setbox1=\hbox{a}\setbox0=\hbox{\raise2pt\copy1}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
    // tex.web § 1086: `\boxmaxdepth` moves the depth into the height.
    ("vbox-boxmaxdepth", r"\setbox0=\vbox{\boxmaxdepth=\maxdimen\hbox{g}}\xdef\r{\the\wd0}"),
    (
        "vbox-boxmaxdepth-outer",
        "\\boxmaxdepth=1pt \\setbox0=\\vbox{\\hbox{g}}\\xdef\\r{\\the\\wd0,\\the\\ht0,\\the\\dp0}",
    ),
    // tex.web § 1080: `\lastbox` is void when the tail is no box.
    ("lastbox-after-glue", r"\setbox0=\hbox{a\hskip3pt\setbox1=\lastbox\xdef\r{\the\wd1,\the\lastskip}}"),
    // tex.web §§ 1105, 1110: `\unvbox` gives the whole list back, so `\unskip`, `\unkern` and
    // `\unpenalty` uncover the items under its last one, through `\box` and `\copy` too.
    (
        "unskip-after-unvbox",
        concat!(
            r"\setbox0=\vbox{\hbox{a}\penalty7\kern2pt\vskip1pt\vskip3pt}\setbox2=\box0 \setbox0=\copy2 ",
            r"\setbox2=\vbox{\unvbox0 \unskip\xdef\a{\the\lastskip}\unskip\xdef\b{\the\lastkern}\unkern",
            r"\xdef\r{\a,\b,\the\lastpenalty}}"
        ),
    ),
    // tex.web §§ 801, 809, 811: the last row and each cell `\lastbox` takes off, as amsmath's `\measure@` walks them:
    // a column is as wide as its widest cell, a later row may widen earlier ones, short rows and spans included.
    (
        "row-cells",
        concat!(
            "\\def\\walk{\\setbox2\\vbox{\\unvbox0 \\unpenalty\\global\\setbox1\\lastbox}\\xdef\\r{\\the\\wd1,\\the\\ht1,\\the\\dp1}\\loop\\global\\setbox1\\hbox{\\unhbox1 \\unskip\\global\\setbox3\\lastbox}\\ifhbox3 \\xdef\\r{\\r,\\the\\wd3}\\repeat}",
            "\\setbox0\\vbox{\\tabskip1pt\\halign{#\\hfil\\tabskip2pt&\\hfil$#$&#\\cr abc&x&y\\cr a&y=2&gg\\cr}}\\walk",
        ),
    ),
    (
        "row-cells-short",
        concat!(
            "\\def\\walk{\\setbox2\\vbox{\\unvbox0 \\unpenalty\\global\\setbox1\\lastbox}\\xdef\\r{\\the\\wd1,\\the\\ht1,\\the\\dp1}\\loop\\global\\setbox1\\hbox{\\unhbox1 \\unskip\\global\\setbox3\\lastbox}\\ifhbox3 \\xdef\\r{\\r,\\the\\wd3}\\repeat}",
            "\\setbox0\\vbox{\\halign{#&#\\cr a&b\\cr only\\cr}}\\walk",
        ),
    ),
    // tex.web § 679: interline glue lies between two boxes of a vertical list, so under a box
    // `\lastbox` took it is the tail, not the glue before it.
    (
        "lastbox-uncovers-interline-glue",
        r"\baselineskip=12pt \setbox0=\vbox{\hbox{a}\vskip3pt\vbox{}\setbox1=\lastbox\xdef\r{\the\lastskip}}",
    ),
    // tex.web §§ 668, 1080, 1105: a list is as high as before, once the items an `\unvbox` put
    // on it are taken off again (LaTeX's output routine does so with `\box255` at every float).
    (
        "lastbox-and-unskip-restore-the-size",
        concat!(
            r"\baselineskip=12pt \setbox0=\vbox{\hbox{a}\vskip3pt\vbox{}}",
            r"\setbox2=\vbox{\hrule height5pt \unvbox0 \setbox4=\lastbox\xdef\a{\the\lastskip}\unskip}",
            r"\xdef\r{\a,\the\ht2,\the\dp2}"
        ),
    ),
    // tex.web §§ 863, 889, 1080: a paragraph with no legal break is one line, so `\lastbox` takes it.
    (
        "one-line-of-unknown-size-is-one-box",
        concat!(
            math_setup!(),
            r#"\setbox0=\vbox{\hsize=1sp \parfillskip=0pt plus 1fil \noindent\hskip0pt\relax\hbox{$\radical"270370 x$}\par}"#,
            r"\setbox2=\vbox{\unvcopy0 \unskip\unpenalty\global\setbox1=\lastbox}",
            r"\setbox4=\vbox{\unvbox2 \unskip\unpenalty\global\setbox3=\lastbox}",
            r"\xdef\r{\ifvoid1 V\else H\fi\ifvoid3 V\else H\fi,\the\wd1,\the\wd2,\the\ht2}",
            // The engine runs every case in one job, so the global boxes are made void again.
            r"\global\setbox1=\box99 \global\setbox3=\box99 "
        ),
    ),
    (
        "lastbox-leaves-the-glue-under-it",
        concat!(
            r"\baselineskip=12pt \setbox0=\vbox{\hbox{g}\kern3pt\penalty5\hbox{y}}",
            r"\setbox2=\vbox{\hrule height5pt depth1pt \unvbox0 \setbox4=\lastbox\unpenalty\unkern}",
            r"\xdef\r{\the\ht2,\the\dp2}"
        ),
    ),
    // tex.web § 668: glue over glue adds its width alone, the depth before it being zero.
    (
        "unskip-glue-over-glue",
        concat!(
            r"\setbox0=\vbox{\hbox{g}\vskip3pt\vskip4pt}",
            r"\setbox2=\vbox{\hrule height5pt depth1pt \unvbox0 \unskip\vskip0pt\unskip\unskip}",
            r"\xdef\r{\the\ht2,\the\dp2}"
        ),
    ),
    // tex.web § 1078: a leader box goes on no list of its own.
    ("hbox-leaders", r"\setbox0=\hbox{a\leaders\hbox{.}\hskip5pt}\xdef\r{\the\wd0}"),
    // tex.web § 420: a void register reads as zero in all three.
    ("void-box", r"\xdef\r{\the\wd3,\the\ht3,\the\dp3}"),
    ("hbox-unhbox-void", r"\setbox0=\hbox{\unhbox1}\xdef\r{\the\wd0}"),
    // tex.web § 424: the tail of the current list.
    ("lastskip-hbox", r"\setbox0=\hbox{a\hskip3pt\xdef\r{\the\lastskip}}"),
    ("lastskip-hbox-empty", r"\setbox0=\hbox{\xdef\r{\the\lastskip}}"),
    ("lastskip-hbox-char", r"\setbox0=\hbox{ab\xdef\r{\the\lastskip}}"),
    ("lastskip-par", "\\noindent a\\hskip3pt\\xdef\\r{\\the\\lastskip}\\par"),
    ("lastskip-par-char", "\\noindent ab\\xdef\\r{\\the\\lastskip}\\par"),
    ("lastskip-par-space", "\\noindent a \\xdef\\r{\\the\\lastskip}\\par"),
    ("lastskip-par-start", "\\noindent\\xdef\\r{\\the\\lastskip}\\par"),
    ("lastkern-par", "\\noindent a\\kern3pt\\xdef\\r{\\the\\lastkern}\\par"),
    ("lastpenalty-par", "\\noindent a\\penalty7 \\xdef\\r{\\the\\lastpenalty}\\par"),
    // tex.web § 737 `make_radical`: the sign covers the cramped nucleus and its clearance, hangs from the rule, and the
    // rule is as thick as the sign is high.
    (
        "math-radical",
        concat!(math_setup!(), r#"\setbox0=\hbox{$\radical"270370{x}$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#),
    ),
    (
        "math-radical-char",
        concat!(math_setup!(), r#"\setbox0=\hbox{$x\radical"270370 y^2_1x$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#),
    ),
    (
        "math-radical-list",
        concat!(math_setup!(), r#"\setbox0=\hbox{$x\radical"270370{xy_1}^2x$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#),
    ),
    (
        "math-radical-display",
        concat!(
            math_setup!(),
            r#"\setbox0=\hbox{$\displaystyle\radical"270370{x^2}$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#
        ),
    ),
    (
        "math-radical-nested",
        concat!(
            math_setup!(),
            r#"\setbox0=\hbox{$\radical"270370{\radical"270370{x}y}$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#
        ),
    ),
    (
        "math-radical-tall",
        concat!(
            math_setup!(),
            r#"\setbox0=\hbox{$\radical"270370{\displaystyle\mathchar"1350_1}_1$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#
        ),
    ),
    (
        "math-radical-script",
        concat!(math_setup!(), r#"\setbox0=\hbox{$x^{\radical"270370{x}}$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#),
    ),
    // tex.web § 1105: `\unskip` takes the tail away.
    ("unskip-par", "\\noindent a\\hskip3pt\\unskip\\xdef\\r{\\the\\lastskip}\\par"),
    ("unskip-hbox", r"\setbox0=\hbox{\kern3pt\hskip5pt\unskip}\xdef\r{\the\wd0}"),
    // tex.web § 418 and § 1034: the space factor.
    ("spacefactor-start", r"\setbox0=\hbox{\xdef\r{\the\spacefactor}}"),
    ("spacefactor-upper", r"\setbox0=\hbox{A\xdef\r{\the\spacefactor}}"),
    ("spacefactor-upper-period", r"\setbox0=\hbox{A.\xdef\r{\the\spacefactor}}"),
    ("spacefactor-after-kern", r"\setbox0=\hbox{A\kern1pt\xdef\r{\the\spacefactor}}"),
    ("spacefactor-after-box", r"\setbox0=\hbox{A\hbox{}\xdef\r{\the\spacefactor}}"),
    ("spacefactor-after-rule", r"\setbox0=\hbox{A\vrule\xdef\r{\the\spacefactor}}"),
    ("spacefactor-par", "\\noindent A\\xdef\\r{\\the\\spacefactor}\\par"),
    ("spacefactor-par-start", "\\noindent\\xdef\\r{\\the\\spacefactor}\\par"),
    ("spacefactor-vmode", r"\xdef\r{\the\spacefactor}"),
    ("vbox-hrule-width", r"\setbox0=\vbox{\hrule width 5pt}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"),
];

const TYPESET_APPROXIMATE: &[(&str, &str)] = &[
    (
        "row-cells-to",
        concat!(
            "\\def\\walk{\\setbox2\\vbox{\\unvbox0 \\unpenalty\\global\\setbox1\\lastbox}\\xdef\\r{\\the\\wd1,\\the\\ht1,\\the\\dp1}\\loop\\global\\setbox1\\hbox{\\unhbox1 \\unskip\\global\\setbox3\\lastbox}\\ifhbox3 \\xdef\\r{\\r,\\the\\wd3}\\repeat}",
            "\\setbox0\\vbox{\\halign to100pt{#\\tabskip0pt plus1fil&#\\cr a&b\\cr ccc&d\\cr\\noalign{\\penalty5}}}\\walk",
        ),
    ),
    (
        "row-cells-span",
        concat!(
            "\\def\\walk{\\setbox2\\vbox{\\unvbox0 \\unpenalty\\global\\setbox1\\lastbox}\\xdef\\r{\\the\\wd1,\\the\\ht1,\\the\\dp1}\\loop\\global\\setbox1\\hbox{\\unhbox1 \\unskip\\global\\setbox3\\lastbox}\\ifhbox3 \\xdef\\r{\\r,\\the\\wd3}\\repeat}",
            "\\setbox0\\vbox{\\halign{#&#\\cr a&b\\cr wide\\span wide\\cr}}\\walk",
        ),
    ),
    (
        "row-widened-by-a-later-one",
        r"\setbox0\vbox{\halign{#&#\cr a&b\cr ccc&ddd\cr}}\setbox2\vbox{\unvbox0 \setbox1\lastbox\unskip\global\setbox1\lastbox}\xdef\r{\the\wd1}",
    ),
    ("vbox-two-boxes", r"\setbox0=\vbox{\hbox{a}\hbox{bb}}\xdef\r{\the\wd0}"),
    ("vbox-two-boxes-height", r"\setbox0=\vbox{\hbox{a}\hbox{bb}}\xdef\r{\the\ht0}"),
    // The engine writes a character without metrics off the list, satex widens instead (tex.web § 1034 `char_warning`).
    ("hbox-missing-char", r"\setbox0=\hbox{A\char200}\xdef\r{\the\wd0}"),
    // tex.web § 1119: a `\discretionary`'s third list goes on the enclosing
    // one, which satex does not follow.
    ("hbox-discretionary", r"\setbox0=\hbox{a\discretionary{-}{}{}b}\xdef\r{\the\wd0}"),
    // tex.web § 1123 `\accent`.
    ("hbox-accent", r"\setbox0=\hbox{\accent23 a}\xdef\r{\the\wd0}"),
];

fn engine_dimensions(binary: &Path) -> Vec<String> {
    let directory = scratch();
    let out = directory.join("typeset.out");
    let _ = std::fs::remove_file(&out);
    let mut source = String::from("\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\catcode`\\^=7\n");
    source.push_str("\\immediate\\openout0=typeset.out\n");
    for (name, case) in TYPESET_CASES.iter().chain(TYPESET_APPROXIMATE) {
        source.push_str(&format!("{{{PRELUDE}{case}\\immediate\\write0{{{name} => \\r}}}}\n"));
    }
    source.push_str("\\end\n");
    let file = directory.join("typeset.tex");
    std::fs::write(&file, &source).expect("writing the probe");
    Command::new(binary)
        .current_dir(&directory)
        .args(["-ini", "-etex", "-interaction=nonstopmode", "typeset.tex"])
        .output()
        .expect("running the engine");
    let written = std::fs::read_to_string(&out).expect("the engine's answers");
    written
        .lines()
        .filter_map(|line| line.split_once(" => ").map(|(name, value)| (name.to_string(), value.to_string())))
        .collect::<std::collections::HashMap<_, _>>()
        .into_iter()
        .collect::<Vec<_>>()
        .into_iter()
        .map(|(name, value)| format!("{name}\u{1}{value}"))
        .collect()
}

fn satex_dimension(case: &str) -> String {
    let source = format!("{PRELUDE}{case}\n");
    let cfg = Config { kernel: Some(satex::plugins::Kernel::None), ..crate::support::config() };
    let analysis = Machine::analyze(&source, None, &cfg);
    let sym = analysis.interner.lookup("r");
    let def = sym.and_then(|sym| analysis.facts.defs.iter().rev().find(|d| d.name == sym));
    match def.and_then(|d| d.mac.as_ref()) {
        Some(mac) => satex::engine::tex::detokenize(&mac.replacement_text, &analysis.interner),
        None => "<none>".into(),
    }
}

#[test]
fn box_dimensions_never_disagree_with_the_engine() {
    let Some(directory) = engine().and_then(|p| p.parent().map(Path::to_path_buf)) else {
        eprintln!("no pdftex found; skipping the typesetting suite");
        return;
    };
    let binary = directory.join("pdftex");
    if !binary.is_file() {
        eprintln!("no pdftex found; skipping the typesetting suite");
        return;
    }
    let truth: std::collections::HashMap<String, String> = engine_dimensions(&binary)
        .into_iter()
        .map(|line| {
            let (name, value) = line.split_once('\u{1}').expect("a name and a value");
            (name.to_string(), value.to_string())
        })
        .collect();
    let mut wrong = Vec::new();
    let mut vague = Vec::new();
    for (name, case) in TYPESET_CASES.iter().chain(TYPESET_APPROXIMATE) {
        let engine = truth.get(*name).unwrap_or_else(|| panic!("the engine answered `{name}`"));
        let satex = satex_dimension(case);
        if satex.contains("unknown") {
            vague.push(*name);
        } else if &satex != engine {
            wrong.push(format!("{name}: satex said `{satex}`, the engine said `{engine}`"));
        }
    }
    assert!(wrong.is_empty(), "satex reported a number the engine does not:\n{}", wrong.join("\n"));
    vague.retain(|name| TYPESET_CASES.iter().any(|(c, _)| c == name));
    assert!(vague.is_empty(), "satex could not follow: {vague:?}");
}

fn typeset_covers(stem: &str, exact: bool) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("doc/src/wiki/challenges");
    let engine = std::fs::read_to_string(dir.join(format!("{stem}.pdflatex.txt"))).expect("kept pdflatex text");
    let engine = engine.split("\n---\n").next().unwrap_or_default();
    let engine: Vec<&str> = engine.lines().filter(|l| !l.starts_with("! ")).collect();
    // One at a time, since racing cold runs on one kernel cache lose the kernel.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let out = crate::support::satex()
        .current_dir(&dir)
        // No wall clock: a busy runner must not cut the kernel build short.
        .args(["query", "typeset", "-f", &format!("{stem}.tex"), "--format", "json", "--set", "limits.seconds=0"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    // A run cut short typesets `⟨?⟩`, which covers anything and would let a challenge pass unfollowed.
    let cut: Vec<&serde_json::Value> = rows.iter().filter(|r| r.get("cut").is_some()).collect();
    assert!(cut.is_empty(), "{stem}: the run was cut short: {cut:?}");
    let computed: Vec<(String, bool)> = rows
        .iter()
        .filter(|r| r["kind"] == "paragraph")
        .map(|r| (r["detail"].as_str().unwrap_or("").to_string(), r["open"].as_bool().unwrap_or(false)))
        .collect();
    let engine: Vec<String> = engine.into_iter().map(String::from).collect();
    for (e, range) in satex::queries::query::pair_paragraphs(&computed, &engine) {
        let c = computed[range].iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join(" ");
        let verdict = satex::queries::query::typeset_verdict(&c, &e);
        assert_ne!(verdict, "DIFFERS", "{stem}: pdflatex sets {e:?}, satex computes {c:?} (all: {computed:?})");
        assert!(!exact || verdict == "equal", "{stem}: pdflatex sets {e:?}, satex only covers it with {c:?}");
    }
}

#[test]
fn a_kernel_cut_short_typesets_unknown_text() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("doc/src/wiki/challenges");
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "typeset", "-f", "05-packages.tex", "--format", "json"])
        .args(["--set", "limits.seconds=0", "--set", "limits.format_steps=20000", "--set", "cache.enabled=false"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let text: Vec<&str> =
        rows.iter().filter(|r| r["kind"] == "paragraph").filter_map(|r| r["detail"].as_str()).collect();
    assert_eq!(text, ["⟨?⟩"]);
    let cut: Vec<&str> = rows.iter().filter_map(|r| r["cut"].as_str()).collect();
    assert_eq!(cut, ["kernel"]);
}

#[test]
fn a_filled_page_is_marked_where_it_breaks() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("typeset-page-fill");
    std::fs::create_dir_all(&dir).unwrap();
    let sentence = "Some text that fills the page with words and more words. ";
    let paragraphs: Vec<String> = (0..15).map(|_| sentence.repeat(4)).collect();
    let body = paragraphs.join("\n\n");
    std::fs::write(
        dir.join("p.tex"),
        format!("\\documentclass{{article}}\n\\begin{{document}}\n\\section{{A}}\n{body}\n\\end{{document}}\n"),
    )
    .unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "typeset", "-f", "p.tex", "--format", "json", "--set", "limits.seconds=0"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let pages: Vec<&str> = rows.iter().filter(|r| r["kind"] == "page").filter_map(|r| r["detail"].as_str()).collect();
    // pdflatex sets these 15 three-line paragraphs on two pages
    assert_eq!(pages, ["page 1 → 2 by here", "page 2"]);
}

#[test]
fn the_sample_paper_breaks_its_pages_where_pdflatex_does() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("typeset-sample-pages");
    std::fs::create_dir_all(&dir).unwrap();
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("samples");
    for file in ["preamble.tex", "mypackage.sty", "satex.yaml"] {
        std::fs::copy(samples.join(file), dir.join(file)).unwrap();
    }
    let paper = std::fs::read_to_string(samples.join("paper.tex")).unwrap();
    let paper = paper.replacen("\\input{preamble.tex}", "\\drafttrue\n\\input{preamble.tex}", 1).replacen(
        "\\begin{document}",
        "\\usepackage{booktabs}\n\\begin{document}",
        1,
    );
    std::fs::write(dir.join("paper.tex"), paper).unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "typeset", "-f", "paper.tex", "--format", "json", "--set", "limits.seconds=0"])
        .args(["--set", "analysis.assume_page_one_arm=false"])
        .args(["--set", "clock=2026-11-30"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let seq: Vec<String> = rows
        .iter()
        .filter_map(|r| {
            let detail = r["detail"].as_str()?.replace('·', "");
            match r["kind"].as_str()? {
                "page" => Some(detail),
                "paragraph" => Some(detail.split_whitespace().next()?.to_string()),
                _ => None,
            }
        })
        .collect();
    let expected = [
        "A",
        "satex",
        "November",
        "1",
        "This",
        "2",
        "We",
        "ℒ=∑i=1N‖xi−xi‖2(1)",
        "▬",
        "Figure",
        "3",
        "Equation",
        "Table",
        "Method",
        "page 1 → 2 by here",
        "4",
        "satex",
        "page 2",
    ];
    assert_eq!(seq, expected, "{rows:?}");
}

#[test]
fn a_page_a_heading_fills_breaks_before_the_heading() {
    let body = "\\noindent\\rule{1pt}{0.97\\textheight}\\par\nFirst.\\par\n\\section{Next}\nText after.";
    let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let rows = typeset_doc("heading-fills", &source, &["analysis.assume_page_one_arm=false"]);
    let seq: Vec<&str> = rows
        .iter()
        .filter(|r| r["kind"] == "page" || r["kind"] == "paragraph")
        .filter_map(|r| r["detail"].as_str())
        .collect();
    assert_eq!(seq[1..], ["page 1 → 2 by here", "1 Next", "Text after.", "page 2"], "{seq:?}");
}

fn float_pages(tag: &str, body: &str) -> Vec<String> {
    let rows = typeset_doc(
        tag,
        &format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"),
        &["analysis.assume_page_one_arm=false"],
    );
    rows.iter().filter(|r| r["kind"] == "page").filter_map(|r| r["detail"].as_str().map(String::from)).collect()
}

/// Checked with pdflatex (TeX Live 2026): the lines of each paragraph, and that a word breaks before its accent.
#[test]
fn accented_words_break_into_lines_as_in_tex() {
    let lines = |setup: &str, width: u32, text: &str| {
        format!("\\setbox0\\vbox{{\\hsize={width}pt {setup} {text}\\par\\xdef\\n{{\\the\\prevgraf}}}}\\n;")
    };
    let words = "Gr\\\"o\\ss e \\\"uber Gruppenf\\\"uhrer, caf\\'e und \\v Skoda, na\\\"\\i ve \\\"Uberraschungen represent\\'ed ";
    let body = [
        lines("", 100, &words.repeat(2)),
        lines("\\raggedright", 100, &words.repeat(2)),
        lines("\\tolerance=9999", 60, words),
        lines("\\hyphenpenalty=10000", 200, &words.repeat(3)),
    ]
    .concat();
    let rows = typeset_rows("accent-lines", "", &body);
    let set: Vec<&str> = (rows.iter().filter(|r| r["kind"] == "paragraph"))
        .filter_map(|r| Some(r["detail"].as_str()?.split_once(';')?.0))
        .collect();
    assert_eq!(set, ["7", "9", "5", "5"], "{rows:?}");
}

/// Checked with pdflatex (TeX Live 2026): two pages. Every letter of a paragraph with an accent counted as a break.
#[test]
fn a_page_of_accented_text_has_a_known_number() {
    let text = "The quick brown f\\\"ox jumps over the lazy dog and sleeps under the old tree.\n\n\
        A caf\\'e near the river opens at noon, and the r\\^ole of its cook is to bake bread for every guest who asks.";
    let source = format!(
        "\\documentclass{{article}}\n\\textwidth=4.1cm \\textheight=5\\baselineskip \\parindent=0pt \\raggedright\n\
         \\begin{{document}}\n{text}\n\\end{{document}}\n"
    );
    let rows = typeset_doc("accent-pages", &source, &["analysis.assume_page_one_arm=false"]);
    let pages: Vec<&str> = rows.iter().filter(|r| r["kind"] == "page").filter_map(|r| r["detail"].as_str()).collect();
    assert_eq!(pages, ["page 1 → 2 by here", "page 2"], "{rows:?}");
}

/// `\pdfvariable` sets a parameter and adds nothing to the page.
#[test]
fn one_line_is_one_page_in_luatex() {
    let source = "\\documentclass{article}\n\\begin{document}\nOne line.\n\\end{document}\n";
    for engine in ["luatex", "luametatex"] {
        let rows = typeset_doc(&format!("one-line-{engine}"), source, &[&format!("engine={engine}")]);
        let pages: Vec<_> = rows.iter().filter(|r| r["kind"] == "page").map(|r| r["detail"].as_str()).collect();
        assert_eq!(pages, [Some("page 1")], "{engine}: {rows:?}");
    }
}

/// Checked with pdflatex (TeX Live 2026): one page each. The space that ends the text vanishes with the page.
#[test]
fn space_after_the_last_box_fills_no_page() {
    let text = "The quick brown fox jumps over the lazy dog and then sleeps under the old tree for a while.";
    for (tag, body) in [
        ("list", format!("\\begin{{itemize}}\\item {text} \\item {text}\\end{{itemize}}")),
        ("skip", "a\\par\\vspace{70pt}".into()),
    ] {
        let source = format!(
            "\\documentclass{{article}}\n\\textheight=5\\baselineskip\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
        );
        let rows = typeset_doc(&format!("hung-{tag}"), &source, &["analysis.assume_page_one_arm=false"]);
        let last = rows.iter().rfind(|r| r["kind"] == "page").and_then(|r| r["detail"].as_str());
        assert_eq!(last, Some("page 1–2"), "{tag}: {rows:?}");
    }
}

const HERE_FIGURE: &str =
    "\\begin{figure}[ht]\n\\centering\n\\rule{0.4\\linewidth}{0.3pt}\n\\caption{A figure.}\n\\end{figure}";

#[test]
fn a_here_figure_after_a_lead_in_stays_on_its_page() {
    let rows: [(&str, &str, [&str; 1]); 3] = [
        ("here-figure", "Some text.", ["page 1"]),
        ("display-figure", "Some text.\n\\[ x \\]", ["page 1"]),
        ("limits-figure", "Some text.\n\\[ \\sum_{i=1}^{N} \\left\\| x_i - \\hat{x}_i \\right\\|^2 \\]", ["page 1"]),
    ];
    for (tag, lead, pages) in rows {
        assert_eq!(float_pages(tag, &format!("{lead}\n{HERE_FIGURE}")), pages, "{tag}");
    }
}

#[test]
fn a_short_document_is_one_page() {
    let rows = [
        ("footnote", "Words.\\footnote{A small note.}\n\n\\begin{itemize}\n\\item a\n\\item b\n\\end{itemize}\nMore."),
        ("abstract", "\\begin{abstract}\nShort.\n\\end{abstract}\n\\section{One}\nWords."),
        ("float", "\\begin{figure}\n\\rule{3cm}{2cm}\n\\end{figure}"),
        ("float-clear", "\\begin{figure}\n\\rule{3cm}{2cm}\n\\end{figure}\n\\clearpage"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |&(tag, body)| {
            let pages = float_pages(&format!("one-page-{tag}"), body);
            (pages != ["page 1"]).then(|| format!("{pages:?}"))
        },
    );
}

/// Checked with pdflatex (TeX Live 2026): `\unvbox` gives the page the box's own items.
#[test]
fn a_box_unpackaged_onto_the_page_keeps_the_count() {
    let boxed = |list: &str| format!("\\setbox0\\vbox{{{list}}}\\unvbox0");
    assert_eq!(float_pages("unvbox-short", &boxed("\\hbox{a}\\hbox{b}")), ["page 1"]);
    // Two pages: the natural height counts, not the packed one.
    for (tag, list) in [("unvbox-tall", "\\hbox{a}\\vskip600pt\\hbox{b}"), ("unvbox-break", "a\\par\\penalty-10000 b")]
    {
        assert_ne!(float_pages(tag, &boxed(list)), ["page 1"], "{tag}");
    }
    let squeezed = "\\setbox0\\vbox to0pt{\\hbox{a}\\vskip600pt\\hbox{b}\\vss}\\unvbox0";
    assert_ne!(float_pages("unvbox-to", squeezed), ["page 1"]);
}

/// Page counts of pdflatex (TeX Live 2026). A top float takes room from its own page only.
#[test]
fn a_top_float_lowers_one_page() {
    let lines = |sentences: usize| format!("{}\n\n", "Some text that fills the page with words. ".repeat(sentences));
    let table = "\\begin{table}[t]\\centering x\\rule{1pt}{9cm}\\caption{A}\\end{table}";
    let figure = "\\begin{figure}[h]\\centering x\\caption{B}\\end{figure}";
    let heads = format!("\\subsection{{A}}\n{table}\n\\subsection{{B}}\n\\subsubsection{{C}}\n{figure}\n");
    for (tag, option, text, real) in [
        ("top-float-a", "12pt,a4paper", [23, 3, 30, 23].map(lines).concat(), 2),
        ("top-float-b", "12pt,a4paper", lines(27).repeat(4), 3),
        ("top-float-c", "", lines(9).repeat(8), 2),
        ("top-float-d", "", lines(9).repeat(20), 3),
    ] {
        let source =
            format!("\\documentclass[{option}]{{article}}\n\\begin{{document}}\n{heads}{text}\\end{{document}}\n");
        let rows = typeset_doc(tag, &source, &[]);
        let last = rows.iter().rfind(|r| r["kind"] == "page").and_then(|r| r["detail"].as_str()).unwrap_or_default();
        let pages: Vec<usize> = last.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
        assert!(pages[0] <= real && real <= pages[pages.len() - 1], "{tag}: {last}");
    }
}

/// `\section` takes the skip below a display back (`\addvspace`), which moves no line up, and which of the two skips
/// it is places no float elsewhere. Pages of pdflatex.
#[test]
fn a_display_leaves_the_page_sure() {
    let float = |at: &str| format!("\\begin{{figure}}[{at}]X\\caption{{c}}\\end{{figure}}");
    let prose =
        "Some words in a paragraph that is long enough to go over a line or two of the page, so that it is prose.";
    let between =
        [String::new(), format!("text {}", float("htb")), float("t"), float("h"), format!("\n{}", float("ht"))];
    let docs = between.map(|float| {
        format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n\\section{{A}}\\label{{a}} {prose}\n\n\\[ x = y \\]\n{float}\n\\section{{B}} {prose}\n\\end{{document}}\n"
        )
    });
    let paper = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/project");
    for (k, source) in docs.into_iter().chain([std::fs::read_to_string(paper.join("paper.tex")).unwrap()]).enumerate() {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("display-page-{k}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(paper.join("mypackage.sty"), dir.join("mypackage.sty")).unwrap();
        std::fs::write(dir.join("a.tex"), source).unwrap();
        let args = ["query", "outline", "-f", "a.tex", "--format", "json", "--set", "limits.seconds=0"];
        let out = crate::support::satex().current_dir(&dir).args(args).output().expect("satex runs");
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
        let mut sections = rows.iter().filter(|r| r["kind"] == "section").peekable();
        assert!(sections.peek().is_some() && sections.all(|r| r["page"] == "1"), "{k}: {rows:?}");
    }
}

/// Four pages of pdflatex: how many floats wait for a page of their own depends on what fit before.
#[test]
fn pages_of_waiting_floats_have_no_sure_end() {
    let rows = typeset_doc("waiting-floats", include_str!("../fixtures/deferred-floats.tex"), &[]);
    let last = rows.iter().rfind(|r| r["kind"] == "page").and_then(|r| r["detail"].as_str()).unwrap_or_default();
    let pages: Vec<usize> = last.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
    assert!(pages[0] <= 4 && (last.contains("–?") || 4 <= pages[pages.len() - 1]), "{last}");
}

/// The bounds of every page row hold for the pages of pdflatex (TeX Live 2026): the rows of an `\halign` in a display
/// all count (tex.web § 1206), a block without a break may leave a page short, and a break that may not come is none.
#[test]
fn page_bounds_hold_for_rows_and_footnotes() {
    let lorem = "Lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. ";
    let align = r"\begin{align} a&=1\\ b&=2\\ c&=3 \end{align}";
    let array = r"\begin{eqnarray} a&=&1\\ b&=&2\\ c&=&3 \end{eqnarray}";
    let docs = [
        ("rows", format!("{lorem}{align}\n").repeat(8), 2),
        ("rows-plain", format!("{lorem}{array}\n").repeat(8), 2),
        (
            "rows-items",
            format!("\\begin{{itemize}}\n{}\\end{{itemize}}", format!("\\item {lorem}{align}\n").repeat(20)),
            4,
        ),
        ("notes", format!("{lorem}\\footnote{{{lorem}{lorem}}}\n\n").repeat(60), 6),
    ];
    for (tag, body, real) in docs {
        let source = format!(
            "\\documentclass{{article}}\n\\usepackage{{amsmath}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
        );
        let rows = typeset_doc(tag, &source, &[]);
        let pages: Vec<&str> =
            rows.iter().filter(|r| r["kind"] == "page").filter_map(|r| r["detail"].as_str()).collect();
        let numbers = |row: &str| -> Vec<usize> {
            row.split(" → ")
                .next()
                .unwrap()
                .split(|c: char| !c.is_ascii_digit())
                .filter_map(|n| n.parse().ok())
                .collect()
        };
        assert!(pages.iter().all(|row| numbers(row)[0] <= real), "{tag}: {pages:?}");
        let last = rows.iter().rfind(|r| r["kind"] == "page" && r["filled"].is_null()).unwrap();
        let last = last["detail"].as_str().unwrap();
        assert!(last.contains("–?") || real <= *numbers(last).last().unwrap(), "{tag}: {last}");
    }
}

/// `\balance@columns@out` ships no page here, so the `\thepage` after it is no lower bound.
#[test]
fn a_page_after_balanced_columns_is_not_stated_too_late() {
    let source = "\\documentclass{article}\n\\usepackage{multicol}\n\\begin{document}\n\\begin{multicols}{2}\n\\begin{itemize}\n\\item word\n\\end{itemize}\n\\end{multicols}\n\\section{B}\\label{b}x\n\\end{document}\n";
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("balanced-columns");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.tex"), source).unwrap();
    let args = ["query", "outline", "-f", "a.tex", "--format", "json", "--set", "limits.seconds=0"];
    let out = crate::support::satex().current_dir(&dir).args(args).output().expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let page = rows.iter().find(|r| r["kind"] == "section").and_then(|r| r["page"].as_str());
    assert!(matches!(page, Some("1" | "1+")), "{rows:?}");
}

/// Page counts of pdflatex (TeX Live 2026). `\\@outputdblcol` ships only with the second column.
#[test]
fn a_full_column_is_not_a_page() {
    let lines = |n: usize| format!("{}\n\n", "Some text that fills the page with words. ".repeat(9)).repeat(n);
    let figure = "\\begin{figure}x\\caption{y}\\end{figure}";
    let docs = [
        ("twocolumn", lines(12), 2, false),
        ("twocolumn", lines(30), 3, false),
        ("twocolumn", "A\\newpage B".into(), 1, true),
        ("twocolumn", "A\\newpage B\\newpage C".into(), 2, true),
        ("twocolumn", "A\\clearpage B\\cleardoublepage C".into(), 3, true),
        ("twocolumn", format!("{}{figure}{}", lines(3), lines(3)), 1, false),
        ("twocolumn", format!("{}\\onecolumn {}", lines(12), lines(20)), 4, false),
        ("", "A\\twocolumn[Top] B\\newpage C\\onecolumn D".into(), 3, true),
        ("", format!("{}\\twocolumn[\\section{{X}}]{}\\onecolumn {}", lines(3), lines(12), lines(3)), 4, false),
        ("", format!("{}\\twocolumn {}", lines(20), lines(4)), 4, true),
        ("", lines(20), 3, true),
        ("", format!("{}{figure}{}", lines(20), lines(20)), 5, false),
    ];
    for (k, (option, body, real, sure)) in docs.into_iter().enumerate() {
        let source = format!("\\documentclass[{option}]{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
        let rows = typeset_doc(&format!("column-{k}"), &source, &[]);
        let last = rows.iter().rfind(|r| r["kind"] == "page").and_then(|r| r["detail"].as_str()).unwrap_or_default();
        let pages: Vec<usize> = last.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
        // The page a `maybe` row ends may not come.
        let least = pages[0] - usize::from(last.ends_with("maybe"));
        assert!(least <= real && (last.contains('?') || real <= pages[pages.len() - 1]), "{k}: {last}");
        assert!(!sure || last == format!("page {real}"), "{k}: {last}");
    }
}

/// Checked with pdflatex, uplatex and euptex (TeX Live 2026).
#[test]
fn columns_and_long_tables_keep_the_count() {
    let pages = |tag: &str, class: &str, body: &str, sets: &[&str]| -> Vec<String> {
        let source = format!("\\documentclass{{article}}\n{class}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
        let rows = typeset_doc(tag, &source, sets);
        rows.iter().filter(|r| r["kind"] == "page").filter_map(|r| r["detail"].as_str().map(String::from)).collect()
    };
    let (columns, table) = ("\\usepackage{multicol}", "\\usepackage{longtable}");
    let one = [
        ("mc", columns, "\\begin{multicols}{2}Eins Zwei\\end{multicols}", &[][..]),
        ("mc-text", columns, "Vor\n\n\\begin{multicols}{3}Eins\n\nZwei\\end{multicols}\nNach", &[]),
        ("mc-three", columns, "\\begin{multicols}{3}Eins\n\nZwei\n\nDrei\n\nVier\\end{multicols}", &[]),
        ("lt", table, "\\begin{longtable}{ll}a&b\\\\\\end{longtable}", &[]),
        ("lt-lines", table, "\\begin{longtable}{l|p{3cm}}\\hline a&b\\\\\\hline c&d e\\\\\\end{longtable}\nNach", &[]),
        ("uptex", "", "Hallo", &["engine=uplatex"]),
    ];
    for (tag, preamble, body, sets) in one {
        assert_eq!(pages(tag, preamble, body, sets), ["page 1"], "{tag}");
    }
    let list = "\\begin{multicols}{2}Eins\n\\begin{itemize}\\item a\\item b\\end{itemize}\nZwei\\end{multicols}";
    let rows = pages("mc-list", columns, list, &[]);
    // A split of lines not followed is assumed to fit, which the row may only say with "maybe".
    assert!(["page 1", "page 1 maybe"].contains(&rows.join(";").as_str()), "{rows:?}");
    let source = "\\documentclass{article}\n\\begin{document}\nHallo\n\\end{document}\n";
    let rows = typeset_doc("uptex-text", source, &["engine=uplatex"]);
    let text: Vec<&str> =
        rows.iter().filter(|r| r["kind"] == "paragraph").filter_map(|r| r["detail"].as_str()).collect();
    assert_eq!(text, ["Hallo"], "a box pLaTeX measures is no text");
    let rows = "a&b\\\\".repeat(60);
    let more = [
        ("mc-long", columns, format!("\\begin{{multicols}}{{2}}{}\\end{{multicols}}", "Zeile\\par ".repeat(120))),
        ("lt-long", table, format!("\\begin{{longtable}}{{ll}}{rows}\\end{{longtable}}")),
    ];
    for (tag, preamble, body) in more {
        assert_ne!(pages(tag, preamble, &body, &[]), ["page 1"], "{tag}");
    }
}

/// Checked with pdflatex (TeX Live 2026). The depth of a page's last box and a frame that may go on fill no page.
#[test]
fn the_page_count_of_a_frame_is_no_more_than_pdflatex_makes_at_least() {
    let items = "\\item x\\footnote{f}\n".repeat(30);
    let frames = [
        ("foot", "", "x\\footnote{f}", 1),
        ("foot-breaks", "[allowframebreaks]", "x\\footnote{f}", 1),
        ("foot-items", "[allowframebreaks]", &format!("\\begin{{itemize}}{items}\\end{{itemize}}"), 2),
        ("display", "[allowframebreaks]", "t\\[a\\]", 1),
        ("display-item", "[allowframebreaks]", "\\begin{itemize}\\item t\\[a\\]\\end{itemize}", 1),
        ("rule", "[allowframebreaks]", "x\\par\\rule{1pt}{\\pdfuniformdeviate 100pt}\\par y", 1),
    ];
    let mut wrong = Vec::new();
    for (tag, option, body, real) in frames {
        let source = format!(
            "\\documentclass{{beamer}}\n\\begin{{document}}\n\\begin{{frame}}{option}{{L}}\n{body}\n\\end{{frame}}\n\\end{{document}}\n"
        );
        let rows = typeset_doc(&format!("frame-count-{tag}"), &source, &[]);
        let last = rows.iter().rfind(|r| r["kind"] == "page").and_then(|r| r["detail"].as_str()).unwrap_or("none");
        let ends: Vec<usize> = last.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
        let least = ends.first().is_some_and(|&n| n <= real);
        if !least || !last.contains('?') && ends.last().is_none_or(|&n| n < real) {
            wrong.push(format!("{tag}: {last}, not {real}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_page_only_some_paths_ship_reads_maybe() {
    let rows = typeset_rows("maybe-page", "", "A\n\\ifodd\\pdfuniformdeviate 2 \\clearpage\\fi\nB");
    let pages: Vec<&str> = rows.iter().filter(|r| r["kind"] == "page").filter_map(|r| r["detail"].as_str()).collect();
    assert_eq!(pages, ["page 1 → 2 maybe", "page 1–2"], "{rows:?}");
}

#[test]
fn pages_of_unbounded_height_have_an_open_count() {
    let rule = "\\rule{1pt}{\\pdfuniformdeviate 2000pt}\\par\n";
    let rows = typeset_rows("open-pages", "", &format!("{}\\clearpage\nB", rule.repeat(4)));
    let pages: Vec<&str> = rows.iter().filter(|r| r["kind"] == "page").filter_map(|r| r["detail"].as_str()).collect();
    assert!(pages.iter().any(|p| p.starts_with("page 1–? ")), "{pages:?}");
    assert_eq!(pages.last(), Some(&"page 2–?"), "{pages:?}");
    let assumed = rows.iter().filter(|r| r["kind"] == "assumption" && r["detail"] == "forced-page-breaks").count();
    assert_eq!(assumed, 1, "{rows:?}");
}

#[test]
fn a_loop_of_unknown_length_names_the_forced_breaks_assumption() {
    let body = "\\newcount\\n \\n=\\pdfuniformdeviate 2000 \\relax\n\\loop \\rule{1pt}{100pt}\\par \\advance\\n by -1 \\ifnum\\n>0 \\repeat\n\\clearpage\nB\n\\clearpage\nC";
    let rows = typeset_rows("open-loop", "", body);
    let assumed = rows.iter().any(|r| r["kind"] == "assumption" && r["detail"] == "forced-page-breaks");
    assert!(assumed, "{rows:?}");
    let pages: Vec<&str> = rows.iter().filter(|r| r["kind"] == "page").filter_map(|r| r["detail"].as_str()).collect();
    assert!(!pages.contains(&"page 1 → 2"), "{pages:?}");
}

/// A frame with `allowframebreaks` is split by `\vsplit` until nothing is left (`\beamer@autobreakframebox`).
#[test]
fn a_bibliography_in_a_beamer_frame_has_the_pages_pdflatex_makes() {
    if !crate::support::installed_file_has("beamer.cls", "beamer") {
        return;
    }
    let entry = |i| format!("\\bibitem{{k{i}}} Author {i}. \\newblock Title {i}. \\newblock Journal, 2000.\n");
    let books = |n: usize| {
        format!("\\begin{{thebibliography}}{{99}}\n{}\\end{{thebibliography}}", (0..n).map(entry).collect::<String>())
    };
    // The page count of pdflatex, and whether satex knows it too.
    for (tag, body, want, exact) in [
        ("three", books(3), 1, true),
        ("thirty", books(30), 6, true),
        ("items", "\\begin{itemize}\\item $\\bullet$ A.\\end{itemize}".into(), 1, true),
        ("displays", format!("\\begin{{itemize}}{}\\end{{itemize}}", "\\item t\\[a\\]\n".repeat(20)), 3, true),
        ("unknown", "x\\par\\rule{1pt}{\\pdfuniformdeviate 400pt}\\par y\\par z".into(), 2, false),
    ] {
        let source = format!(
            "\\documentclass{{beamer}}\n\\begin{{document}}\n\\begin{{frame}}[allowframebreaks]{{L}}{body}\n\\end{{frame}}\n\\end{{document}}\n"
        );
        let rows = typeset_doc(&format!("frame-{tag}"), &source, &[]);
        let pages: Vec<&str> =
            rows.iter().filter(|r| r["kind"] == "page").filter_map(|r| r["detail"].as_str()).collect();
        let last = pages.last().copied().unwrap_or_default().trim_start_matches("page ");
        let ends: Vec<Option<u32>> = last.split(' ').next().unwrap().split('–').map(|n| n.parse().ok()).collect();
        let holds = ends[0].is_some_and(|lo| lo <= want) && ends.last().unwrap().is_none_or(|hi| want <= hi);
        assert!(holds && (!exact || ends == [Some(want)]), "{tag}: {pages:?}");
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("typeset-frame-{tag}"));
        let out = crate::support::satex().current_dir(&dir).args(["lint", "-f", "t.tex"]).output().expect("satex runs");
        let said = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
        assert!(said.contains("complete: the run reached the end") && !said.contains("C037"), "{tag}: {said}");
    }
}

#[test]
fn math_symbols_are_typeset() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("typeset-math-symbols");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("m.tex"),
        "\\documentclass{article}\n\\begin{document}\nSee $\\alpha\\leq\\langle x\\rangle$.\n\\[\\sum\\limits_{i=1}^{n} \\Gamma\\]\n\\end{document}\n",
    )
    .unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "typeset", "-f", "m.tex", "--format", "json", "--set", "limits.seconds=0"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let text: String = rows.iter().filter(|r| r["kind"] == "paragraph").filter_map(|r| r["detail"].as_str()).collect();
    for glyph in ['α', '≤', '⟨', '⟩', '∑', 'Γ'] {
        assert!(text.contains(glyph), "{glyph} missing in {text:?}");
    }
}

#[test]
fn a_graphic_stays_in_its_float() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("typeset-graphic-float");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("g.tex"),
        "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\begin{figure}\n\\includegraphics{example-image}\n\\caption{Cap.}\n\\end{figure}\n\\end{document}\n",
    )
    .unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "typeset", "-f", "g.tex", "--format", "json", "--set", "limits.seconds=0"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let row = rows.iter().find(|r| r["detail"].as_str().is_some_and(|d| d.contains("▢"))).expect("a graphic row");
    assert_eq!(row["env"], "figure", "{row}");
    assert_eq!(row["envs"][0]["env"], "figure", "{row}");
}

#[test]
fn rules_are_typeset_between_the_text() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("typeset-rules");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("r.tex"),
        "\\documentclass{article}\n\\begin{document}\nA\\strut B\n\n\\begin{tabular}{|l|c|}\\hline a & b \\\\ \\hline\\end{tabular}\n\nRule \\rule{1cm}{2pt} here.\n\\end{document}\n",
    )
    .unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "typeset", "-f", "r.tex", "--format", "json", "--set", "limits.seconds=0"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let text: Vec<String> = rows
        .iter()
        .filter(|r| r["kind"] == "paragraph")
        .filter_map(|r| r["detail"].as_str())
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    assert_eq!(text, ["AB", "―│ a │ b │―", "Rule ▬ here."]);
    let marks: Vec<&str> = rows
        .iter()
        .flat_map(|r| r["align"].as_array().into_iter().flatten())
        .filter_map(|m| m["mark"].as_str())
        .filter(|m| matches!(*m, "begin" | "cell" | "row" | "end"))
        .collect();
    assert_eq!(marks, ["begin", "cell", "row", "end"]);
}

#[test]
fn hyphenation_points_match_showhyphens() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("hyphenation");
    std::fs::create_dir_all(&dir).unwrap();
    let words = "dependencies hyphenation typesetting paragraph analysis Uncertainty associate";
    std::fs::write(
        dir.join("h.tex"),
        format!("\\documentclass{{article}}\n\\begin{{document}}\n\\hsize=1cm\n{words}\n\\end{{document}}\n"),
    )
    .unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "typeset", "-f", "h.tex", "--format", "json", "--set", "limits.seconds=0"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let text: Vec<&str> =
        rows.iter().filter(|r| r["kind"] == "paragraph").filter_map(|r| r["detail"].as_str()).collect();
    // pdflatex's lines: dependencies | hyphen- | ation type- | setting | paragraph | analysis | Uncer- | tainty as- |
    // sociate
    assert_eq!(text, ["dependencies hyphen-ation type-setting paragraph analysis Uncer-tainty as-sociate"]);
}

/// `\patterns` expands what it reads (tex.web § 960), as the active bytes by which hyph-utf8 converts to an 8-bit
/// encoding. Read as they stand, they left every such language without patterns, and a break after each letter.
#[test]
fn the_lines_of_languages_with_accents_are_pdflatexs() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("accent-patterns"));
    for (language, words) in [
        ("ngerman", "Die Trägerraketen, Straßenbahnhaltestellen, Übungsgrößen, Maßstäbe und Schließfächer"),
        ("french", "Les événements du développement, hétérogénéité, particulièrement considérablement"),
        ("swedish", "Självständigheten och återvändsgränder, överenskommelser, utvecklingsmöjligheter"),
    ] {
        let text = format!(
            "\\documentclass{{article}}\n\\usepackage[T1]{{fontenc}}\n\\usepackage[{language}]{{babel}}\n\
             \\pagestyle{{empty}}\n\\begin{{document}}\n\\hsize=55pt\\parindent0pt\\tolerance9999\\raggedright\n{words}\n\
             \\end{{document}}\n"
        );
        std::fs::write(dir.join(format!("{language}.tex")), text).unwrap();
        let run = |program: &mut std::process::Command, args: &[&str]| {
            program.current_dir(&dir).args(args).output().expect("it runs").stdout
        };
        let pdf = format!("{language}.pdf");
        run(&mut std::process::Command::new("pdflatex"), &["-interaction=batchmode", language]);
        let set = run(&mut std::process::Command::new("pdftotext"), &["-layout", &pdf, "-"]);
        let set = String::from_utf8_lossy(&set).replace('\u{fb01}', "fi");
        let set: Vec<&str> = set.lines().map(str::trim).filter(|l| !l.is_empty() && *l != "\u{c}").collect();
        let file = format!("{language}.tex");
        let rows = run(&mut crate::support::satex(), &["query", "typeset", "-f", &file, "--format", "json"]);
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&rows).expect("json");
        let ours: Vec<&str> =
            rows.iter().flat_map(|r| r["linebreaks"].as_array()).flatten().filter_map(|l| l.as_str()).collect();
        assert!(ours.len() > 5 && ours == set, "{language}: {ours:?}\n{set:?}");
    }
}

/// latex.ltx `\@makecaption` sets a short caption in an `\hbox`: the paragraph around its float ends where the caption
/// does, and lends it no lines.
#[test]
fn a_line_in_a_box_is_not_broken_by_the_paragraph_around_it() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("caption-box");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let float = |text: &str| format!("\\begin{{figure}}[ht]\\centering x\\caption{{{text}}}\\end{{figure}}");
    let long = "Words of a caption that is broken. ".repeat(6);
    for (name, body, word, want) in [
        ("above", format!("Above.\n{}", float("Quokka")), "Quokka", false),
        ("between", format!("Above.\n{}\n\nBelow.", float("Quokka")), "Quokka", false),
        ("long", format!("Above.\n{}", float(&long)), "caption", true),
        ("after", format!("Above.\n{}\nBelow.", float("Quokka")), "Below", true),
        ("parbox", "Above \\parbox{3cm}{Quokka runs}".into(), "Quokka", true),
        ("item", "\\begin{itemize}\\item Quokka\\end{itemize}".into(), "Quokka", true),
        ("mbox", "Above \\mbox{Quokka}".into(), "Quokka", true),
    ] {
        let file = format!("{name}.tex");
        std::fs::write(
            dir.join(&file),
            format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"),
        )
        .unwrap();
        let args = ["query", "typeset", "-f", &file, "--format", "json"];
        let out = crate::support::satex().current_dir(&dir).args(args).output().expect("it runs").stdout;
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&out).expect("json");
        let row = rows.iter().find(|r| r["detail"].as_str().is_some_and(|d| d.contains(word))).expect(name);
        assert_eq!(row["shape"]["broken"], want, "{name}: {row}");
    }
}

#[test]
fn the_arms_of_a_conditional_are_hyphenated_apart() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("hyphenation-arms");
    std::fs::create_dir_all(&dir).unwrap();
    let body = r"\hsize=1cm
A \ifodd\pdfuniformdeviate 2 odd\else even\fi. The \ifodd\pdfuniformdeviate 2 hyphen\else dependen\fi cies";
    std::fs::write(
        dir.join("h.tex"),
        format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"),
    )
    .unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "typeset", "-f", "h.tex", "--format", "json", "--set", "limits.seconds=0"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let text = rows.iter().find(|r| r["kind"] == "paragraph").and_then(|r| r["detail"].as_str()).unwrap_or_default();
    assert!(text.contains("odd") && text.contains("even"), "{text}");
    assert!(text.contains("de·pen·den") && text.contains("hy·phen"), "{text}");
}

#[test]
fn paragraph_lines_match_pdflatex() {
    let par = |t: &str, r: &str| {
        format!(
            "\\setbox0=\\vbox{{\\hsize=3cm {t}\\par\\xdef\\p{{\\the\\prevgraf}}}}\\xdef\\{r}{{\\the\\ht0,\\the\\dp0,\\p}}\n"
        )
    };
    let source = format!(
        "\\documentclass{{article}}\n\\begin{{document}}\n{}{}{}\\end{{document}}\n",
        par("The quick brown fox jumps over the lazy dog and keeps running far away.", "rA"),
        par("Typesetting paragraphs with dependencies requires careful hyphenation of words.", "rB"),
        par("\\centering files, dependencies, more", "rC"),
    );
    let analysis = analyze_latex(&source);
    let value = |name: &str| {
        let sym = analysis.interner.lookup(name);
        let def = sym.and_then(|sym| analysis.facts.defs.iter().rev().find(|d| d.name == sym));
        def.and_then(|d| d.mac.as_ref())
            .map_or("<none>".into(), |m| satex::engine::tex::detokenize(&m.replacement_text, &analysis.interner))
    };
    // pdflatex 2025: \showbox gives 4, 4 and 2 lines.
    assert_eq!(
        ["rA", "rB", "rC"].map(value),
        ["42.94444pt,1.94444pt,4", "42.83331pt,1.94444pt,4", "18.94444pt,0.0pt,2"]
    );
}

#[test]
fn a_word_a_box_follows_is_not_hyphenated() {
    if !crate::support::installed() {
        return;
    }
    // pdflatex 2025 prints these `\prevgraf`: `None` where satex may answer that it does not know.
    let cases = [
        ("understanding\\hbox{$\\sqrt{x}$}", "1", true),
        ("understanding,\\hbox{$\\sqrt{x}$}", "1", true),
        ("\\hbox{$\\sqrt{x}$}understanding", "1", true),
        ("\\hbox{$\\sqrt{x}$},", "1", true),
        ("understanding\\vrule", "1", true),
        ("understanding\\special{}\\hbox{$\\sqrt{x}$}", "4", false),
        ("understanding\\kern1pt\\hbox{$\\sqrt{x}$}", "4", false),
        ("\\hbox{$\\sqrt{x}$}\\hskip0pt understanding", "5", false),
    ];
    let name = |i: usize| format!("r{}", (b'A' + i as u8) as char);
    let body: String = cases
        .iter()
        .enumerate()
        .map(|(i, (text, ..))| {
            format!(
                "\\setbox0\\vbox{{\\hsize1sp \\hyphenpenalty-10000 \\pretolerance-1 \\tolerance10000 \\noindent\\hskip0pt {text}\\par\\xdef\\{}{{\\the\\prevgraf}}}}\n",
                name(i)
            )
        })
        .collect();
    let analysis =
        analyze_latex(&format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n"));
    for (i, (text, lines, exact)) in cases.iter().enumerate() {
        let sym = analysis.interner.lookup(&name(i));
        let def = sym.and_then(|sym| analysis.facts.defs.iter().rev().find(|d| d.name == sym));
        let said = def
            .and_then(|d| d.mac.as_ref())
            .map_or("<none>".into(), |m| satex::engine::tex::detokenize(&m.replacement_text, &analysis.interner));
        let vague = said.contains("unknown");
        assert!(said == *lines || (vague && !exact), "{text}: satex said `{said}`, pdflatex {lines}");
    }
}

#[test]
fn an_open_paragraph_pairs_with_what_it_may_go_on_into() {
    use satex::queries::query::{pair_paragraphs, typeset_verdict};
    let paragraphs = |page: &str| -> Vec<(String, bool)> {
        [(format!("The label was on page {page}."), true), ("Here.".into(), true), ("{Here. |}".into(), false)].into()
    };
    let covered = |computed: &[(String, bool)], set: &[&str]| {
        let set: Vec<String> = set.iter().map(|s| s.to_string()).collect();
        pair_paragraphs(computed, &set).into_iter().all(|(e, range)| {
            let c = computed[range].iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join(" ");
            typeset_verdict(&c, &e) != "DIFFERS"
        })
    };
    // `⟨?⟩` may stand for more than one character, so it may swallow a run on.
    for computed in [paragraphs("{1|2}"), paragraphs("{⟨?⟩|2}")] {
        assert!(covered(&computed, &["The label was on page 1.", "Here."]), "{computed:?}");
        assert!(covered(&computed, &["The label was on page 2. Here."]), "{computed:?}");
    }
    let computed = paragraphs("{1|2}");
    let closed: Vec<(String, bool)> = computed.iter().map(|(t, _)| (t.clone(), false)).collect();
    let set = vec!["The label was on page 2. Here.".to_string()];
    let pairs = pair_paragraphs(&closed, &set);
    assert!(pairs.iter().all(|(_, r)| r.len() <= 1), "{pairs:?}");
}

macro_rules! challenges {
    ($($test:ident: $stem:literal,)*) => {
        $(#[test]
        fn $test() {
            typeset_covers($stem, false);
        })*
    };
}

challenges! {
    typeset_catcode: "01-catcode",
    typeset_code_as_data: "02-code-is-data",
    typeset_run_time_arguments: "03-arguments",
    typeset_typesetting_feedback: "04-typesetting",
    typeset_package_interpreters: "05-packages",
    typeset_unknown_inputs: "06-unknown",
    typeset_termination: "07-termination",
    typeset_global_state: "08-global-state",
    typeset_progressive_recursion: "09-progressive",
    typeset_engine: "10-engine",
    typeset_termination_input_stack: "r1-input-stack",
    typeset_termination_growing_key: "r2-growing-key",
    typeset_unknown_inputs_choice: "r3-choice",
    typeset_code_as_data_self_modifying: "r4-self-modifying",
    typeset_unknown_inputs_token_domain: "r5-token-domain",
    typeset_unknown_inputs_relational: "r6-relational",
    typeset_termination_merge_cost: "r7-merge-cost",
    typeset_typesetting_feedback_hyphenation: "s2-rounded-paragraph",
    typeset_fixpoint: "11-fixpoint",
}

#[test]
fn typeset_node_paragraph_breaks_exactly() {
    typeset_covers("s2-rounded-paragraph", true);
}

#[test]
fn typeset_references_in_nodes_resolve() {
    typeset_covers("s1-tikz-ref", true);
}

#[test]
fn a_section_number_and_its_title_are_apart() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\section{Intro}\nText.\n\\end{document}\n";
    let analysis = analyze_latex(source);
    let rows = satex::queries::query::run(
        &analysis,
        satex::queries::query::Query::Typeset,
        &satex::queries::query::Filter::Always,
    );
    let texts: Vec<&str> = rows.iter().filter_map(|r| r.get("detail").and_then(|d| d.as_str())).collect();
    assert!(texts.contains(&"1 Intro"), "{texts:?}");
}

#[test]
fn a_symbol_reads_as_its_encoding_says() {
    if !crate::support::installed() {
        return;
    }
    let source =
        "\\documentclass{article}\n\\begin{document}\na\\{b\\}c \\char102 \\texttt{\\char92}\n\\end{document}\n";
    let analysis = analyze_latex(source);
    let rows = satex::queries::query::run(
        &analysis,
        satex::queries::query::Query::Typeset,
        &satex::queries::query::Filter::Always,
    );
    let texts: Vec<&str> = rows.iter().filter_map(|r| r.get("detail").and_then(|d| d.as_str())).collect();
    assert!(texts.contains(&"a{b}c f\\"), "{texts:?}");
}

#[test]
fn the_default_encoding_reads_as_printed() {
    if !crate::support::installed() {
        return;
    }
    let source = concat!(
        "\\documentclass{article}\n\\begin{document}\n",
        "Stra\\ss e \\ae\\oe\\o\\O\\i{} a\\textendash b\\textemdash c\\texttt{\\char123 d\\char124 \\ss}\n",
        "\\end{document}\n"
    );
    let analysis = analyze_latex(source);
    let rows = satex::queries::query::run(
        &analysis,
        satex::queries::query::Query::Typeset,
        &satex::queries::query::Filter::Always,
    );
    let texts: Vec<&str> = rows.iter().filter_map(|r| r.get("detail").and_then(|d| d.as_str())).collect();
    assert!(texts.contains(&"Straße æœøØı a–b—c{d|ß"), "{texts:?}");
}

#[test]
fn the_typeset_text_knows_its_fonts() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\nA \\textbf{B} {\\itshape C} \\texttt{D} \\textsf{\\textsc{E}} F\n\\end{document}\n";
    let analysis = analyze_latex(source);
    let rows = satex::queries::query::run(
        &analysis,
        satex::queries::query::Query::Typeset,
        &satex::queries::query::Filter::Always,
    );
    let row = rows.iter().find(|r| r.get("kind").and_then(|k| k.as_str()) == Some("paragraph")).expect("a paragraph");
    let detail: Vec<char> = row["detail"].as_str().unwrap().chars().collect();
    let fonts = row["fonts"].as_array().expect("fonts");
    let style = |at: usize| {
        fonts
            .iter()
            .take_while(|f| f["at"].as_u64().unwrap() as usize <= at)
            .last()
            .map_or("", |f| f["style"].as_str().unwrap())
    };
    let styled: Vec<(char, &str)> =
        detail.iter().enumerate().filter(|(_, c)| c.is_alphabetic()).map(|(i, &c)| (c, style(i))).collect();
    assert_eq!(styled, [('A', ""), ('B', "bf"), ('C', "it"), ('D', "tt"), ('E', "sf sc"), ('F', "")], "{row:?}");
}

#[test]
fn names_one_call_defines_are_defined_together() {
    // the quick jobs' TeX Live has no tcolorbox
    let found = std::process::Command::new("kpsewhich").arg("tcolorbox.sty").output();
    if !found.is_ok_and(|o| !o.stdout.is_empty()) {
        return;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("defined-together");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("t.tex"),
        "\\documentclass{article}\n\\usepackage{tcolorbox}\n\\newcounter{steps}\n\\newtcolorbox{note}{}\n\\NewDocumentCommand\\pick{m}{#1}\n\\begin{document}\nx\n\\end{document}\n",
    )
    .unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "explain", "\\c@steps", "\\note", "\\pick", "--format", "json", "-f", "t.tex"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let field = |name: &str, key: &str| -> Vec<String> {
        rows.iter()
            .filter(|r| r["name"] == name)
            .flat_map(|r| r[key].as_array().cloned().unwrap_or_default())
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect()
    };
    let together = |name: &str| field(name, "together");
    assert!(together("\\c@steps").iter().any(|n| n == "\\thesteps"), "{rows:?}");
    assert!(together("\\note").iter().any(|n| n == "\\endnote"), "{rows:?}");
    // TeX Live 2019's kernel has no `\NewDocumentCommand`, so no `\pick`
    if !crate::support::kernel_has("\\NewDocumentCommand") {
        return;
    }
    assert!(together("\\pick").is_empty(), "{rows:?}");
    assert!(!field("\\pick", "together_internal").is_empty(), "{rows:?}");
}

#[test]
fn text_of_parted_paths_stays_alternatives() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("typeset-parted");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("j.tex"),
        "\\catcode`\\{=1 \\catcode`\\}=2\n\\def\\t{Ax}\\ifodd\\year \\def\\t{By}\\fi\nZ\\t Q\\par\n\\end\n",
    )
    .unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "typeset", "-f", "j.tex", "--format", "json", "--set", "limits.seconds=0"])
        .args(["--set", "engine=tex", "--set", "kernel=plain", "--set", "clock=unknown"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let text: Vec<&str> =
        rows.iter().filter(|r| r["kind"] == "paragraph").filter_map(|r| r["detail"].as_str()).collect();
    assert!(matches!(text[..], ["Z{By|Ax}Q"] | ["Z{Ax|By}Q"]), "{text:?}");
}

/// tex.web § 731: a `\mathchoice` sets only the list its style picks.
#[test]
fn a_math_choice_sets_only_its_picked_list() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("typeset-choice");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("j.tex"),
        "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\$=3\n\\font\\f=cmr10 \\textfont0=\\f \\scriptfont0=\\f \\scriptscriptfont0=\\f \\f\nZ$\\mathchoice{\\hbox{D}}{\\hbox{Ax}}{S}{\\hbox{s}}$Q\\par\n\\end\n",
    )
    .unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "typeset", "-f", "j.tex", "--format", "json", "--set", "limits.seconds=0"])
        .args(["--set", "engine=tex", "--set", "kernel=plain", "--set", "clock=unknown"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let text: Vec<&str> =
        rows.iter().filter(|r| r["kind"] == "paragraph").filter_map(|r| r["detail"].as_str()).collect();
    assert_eq!(text, ["ZAxQ"]);
}

#[test]
fn text_past_an_undecided_arm_is_set_on_every_path() {
    for (i, arm) in [r"\relax", r"\par"].into_iter().enumerate() {
        set_on_every_path(&format!("arm-{i}"), &format!(r"\ifnum\pdfuniformdeviate2=0 {arm}\fi Here."));
    }
}

#[test]
fn text_past_a_par_ending_a_paragraph_on_one_path_is_set_on_every_path() {
    set_on_every_path("par-ends", r"Ab \ifnum\pdfuniformdeviate2=0 \par\fi Here.");
}

fn set_on_every_path(tag: &str, body: &str) {
    let rows = typeset_rows(tag, "", body);
    let text: Vec<&str> =
        rows.iter().filter(|r| r["kind"] == "paragraph").filter_map(|r| r["detail"].as_str()).collect();
    assert!(text.iter().any(|t| t.ends_with("Here.") && !t.contains('|')), "{body}: {text:?}");
}

#[test]
fn text_both_arms_set_is_no_choice() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("typeset-both-arms");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("j.tex"),
        "\\catcode`\\{=1 \\catcode`\\}=2\n\\def\\z{Z}\\ifodd\\year \\z\\else\\z\\fi Q\\par\n\\end\n",
    )
    .unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "typeset", "-f", "j.tex", "--format", "json", "--set", "limits.seconds=0"])
        .args(["--set", "engine=tex", "--set", "kernel=plain", "--set", "clock=unknown"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let text: Vec<&str> =
        rows.iter().filter(|r| r["kind"] == "paragraph").filter_map(|r| r["detail"].as_str()).collect();
    assert_eq!(text, ["ZQ"]);
}

#[test]
fn ligatures_are_marked_where_they_stand() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("typeset-ligatures");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("l.tex"), "\\documentclass{article}\n\\begin{document}\nA fine 10--12.\n\\end{document}\n")
        .unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "typeset", "-f", "l.tex", "--format", "json", "--set", "limits.seconds=0"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let ligatures: Vec<(String, String)> = rows
        .iter()
        .flat_map(|r| r["ligatures"].as_array().cloned().unwrap_or_default())
        .map(|l| (l["from"].as_str().unwrap_or_default().to_string(), l["to"].as_str().unwrap_or_default().to_string()))
        .collect();
    assert!(ligatures.contains(&("fi".into(), "fi".into())), "{ligatures:?}");
    assert!(ligatures.contains(&("--".into(), "–".into())), "{ligatures:?}");
}

#[test]
fn a_use_after_a_join_names_every_definition_it_read() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("explain-one-of");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("j.tex"),
        "\\catcode`\\{=1 \\catcode`\\}=2\n\\def\\t{Ax}\\ifodd\\year \\def\\t{By}\\fi\nZ\\t Q\\par\n\\end\n",
    )
    .unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "explain", "\\t", "--at", "3", "--format", "json", "-f", "j.tex", "--set", "limits.seconds=0"])
        .args(["--set", "engine=tex", "--set", "kernel=plain", "--set", "clock=unknown"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let mut bodies: Vec<&str> =
        rows[0]["one_of"].as_array().into_iter().flatten().filter_map(|a| a["body"].as_str()).collect();
    bodies.sort_unstable();
    assert_eq!(bodies, ["Ax", "By"], "{rows:?}");
}

#[test]
fn a_contents_line_keeps_its_boxes_and_leaders() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("typeset-contents");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("c.tex"),
        "\\documentclass{article}\n\\begin{document}\n\\makeatletter\n\\@dottedtocline{1}{1.5em}{2.3em}{\\numberline{1}Intro}{1}\n\\makeatother\n\\end{document}\n",
    )
    .unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "typeset", "-f", "c.tex", "--format", "json", "--set", "limits.seconds=0"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let marks: Vec<&str> = rows
        .iter()
        .flat_map(|r| r["align"].as_array().into_iter().flatten())
        .filter_map(|m| m["mark"].as_str())
        .collect();
    assert!(
        marks.iter().any(|m| m.starts_with("box ")) && marks.contains(&"boxend") && marks.contains(&"leaders"),
        "{marks:?}"
    );
}

#[test]
fn an_image_stands_where_it_was_read_across_files() {
    if !crate::support::installed() {
        return;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("typeset-image-files");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("part.tex"), "Part words\\par\n").unwrap();
    std::fs::write(dir.join("pic.tex"), "\\includegraphics[width=1cm]{example-image-b}\n").unwrap();
    let body =
        "\\input{part}\nMiddle\\par\n\\includegraphics[width=1cm]{example-image-a}\n\\input{pic}\nLast words\\par";
    let shown: String = typeset_rows("image-files", "\\usepackage{graphicx}", body)
        .iter()
        .filter_map(|r| r["detail"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let at = |text: &str| shown.find(text).unwrap_or_else(|| panic!("{text} in {shown:?}"));
    let order = [at("Part words"), at("Middle"), at("example-image-a"), at("example-image-b"), at("Last words")];
    assert!(order.is_sorted(), "{shown:?}");
}

#[test]
fn the_box_of_leaders_is_no_text_of_the_line() {
    let body = "\\makeatletter\\@dottedtocline{1}{1.5em}{2.3em}{Intro}{7}\\makeatother\nA\\dotfill B\\par\n\\ifodd\\pdfuniformdeviate9 C\\dotfill D\\par\\fi";
    let shown: String = typeset_rows("typeset-leader-box", "", body)
        .iter()
        .filter(|r| r["kind"] == "paragraph")
        .filter_map(|r| r["detail"].as_str())
        .collect();
    assert!(shown.contains("Intro") && shown.contains('7') && !shown.contains('.'), "{shown:?}");
}

#[test]
fn a_box_in_a_formula_goes_with_the_box_around_it() {
    let body = "\\setbox0\\hbox{$\\hbox{lost}$}A\\setbox1\\hbox{$\\hbox{kept}$}\\box1 B$\\hbox{here}$\\par";
    let shown: String = typeset_rows("typeset-formula-box", "", body)
        .iter()
        .filter(|r| r["kind"] == "paragraph")
        .filter_map(|r| r["detail"].as_str())
        .collect();
    assert!(!shown.replace("⟦lost⟧", "").contains("lost"), "{shown:?}");
    assert!(!shown.contains("⟦kept⟧") && !shown.contains("⟦here⟧"), "{shown:?}");
    assert!(["kept", "here"].iter().all(|w| shown.matches(w).count() == 1), "{shown:?}");
}

#[test]
fn a_forced_line_break_is_marked_in_its_paragraph() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("typeset-break");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("b.tex"), "\\documentclass{article}\n\\begin{document}\nOne\\\\\nTwo\n\\end{document}\n")
        .unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "typeset", "-f", "b.tex", "--format", "json", "--set", "limits.seconds=0"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let row = rows.iter().find(|r| r["detail"].as_str().is_some_and(|d| d.contains("One"))).expect("the paragraph");
    let breaks: Vec<u64> = row["align"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["mark"] == "break")
        .filter_map(|m| m["at"].as_u64())
        .collect();
    assert_eq!(breaks, [3], "{row}");
}

fn typeset_rows(tag: &str, preamble: &str, body: &str) -> Vec<serde_json::Value> {
    typeset_doc(
        tag,
        &format!("\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"),
        &[],
    )
}

fn typeset_doc(tag: &str, source: &str, sets: &[&str]) -> Vec<serde_json::Value> {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("typeset-{tag}"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.tex"), source).unwrap();
    let mut args = vec!["query", "typeset", "-f", "t.tex", "--format", "json", "--set", "limits.seconds=0"];
    for set in sets {
        args.extend(["--set", set]);
    }
    let out = crate::support::satex().current_dir(&dir).args(args).output().expect("satex runs");
    serde_json::from_slice(&out.stdout).expect("json")
}

fn paragraph<'a>(rows: &'a [serde_json::Value], text: &str) -> &'a serde_json::Value {
    rows.iter()
        .find(|r| r["kind"] == "paragraph" && r["detail"].as_str().is_some_and(|d| d.contains(text)))
        .unwrap_or_else(|| panic!("a paragraph with {text}: {rows:?}"))
}

fn marks(row: &serde_json::Value) -> Vec<String> {
    row["align"].as_array().into_iter().flatten().filter_map(|m| m["mark"].as_str().map(String::from)).collect()
}

#[test]
fn glue_is_marked_with_its_spec() {
    if !crate::support::installed() {
        return;
    }
    let body = "Left\\hfill Right\n\nA\\hspace{\\fill}B \\hskip 2pt plus 3pt C\n\\vfill\nEnd";
    let rows = typeset_rows("glue", "\\setlength{\\parskip}{1pt plus 2pt}", body);
    assert!(marks(paragraph(&rows, "Left")).contains(&"fill 0.0pt plus 1.0fill".to_string()), "{rows:?}");
    let ab = marks(paragraph(&rows, "AB"));
    assert!(
        ab.contains(&"fill 0.0pt plus 1.0fill".to_string()) && ab.contains(&"hskip 2.0pt plus 3.0pt".to_string()),
        "{ab:?}"
    );
    let all: Vec<String> = rows.iter().flat_map(marks).collect();
    assert!(all.contains(&"vskip 0.0pt plus 1.0fill".to_string()), "{all:?}");
    assert!(all.contains(&"parskip 1.0pt plus 2.0pt".to_string()), "{all:?}");
}

#[test]
fn a_box_set_aside_inside_a_placed_box_is_not_placed() {
    if !crate::support::installed() {
        return;
    }
    let rows = typeset_rows("aside", "", "\\mbox{ab\\setbox0=\\hbox{(}cd} ef");
    let row = paragraph(&rows, "ab");
    let marked = row["marked"].as_str().unwrap();
    assert!(!marked.contains('(') && !marked.contains('⟦'), "the measured ( is lost: {row}");
    assert!(marked.contains("abcd"), "the placed text is set: {row}");
    let body = "x\n\n\\begin{center}\n\\global\\setbox3=\\hbox{kept aside}\n\\end{center}\n\ny";
    let rows = typeset_rows("held", "", body);
    assert_eq!(paragraph(&rows, "kept aside")["held"], true, "{rows:?}");
}

#[test]
fn a_tabular_keeps_its_begin_and_its_column_fills() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\begin{table}\\caption{C}\n\\begin{tabular}{lc}A&B\\\\\\hline x&y\\end{tabular}\\end{table}";
    let rows = typeset_rows("tabular", "", body);
    let table = paragraph(&rows, "A");
    let m = marks(table);
    assert_eq!(m.first().map(String::as_str), Some("begin"), "{table}");
    assert!(table["marked"].as_str().unwrap().contains("―"), "the \\hline rules a row: {table}");
    let row: Vec<&str> = m.iter().map(String::as_str).skip(1).take_while(|&k| k != "row").collect();
    assert_eq!(row, ["fill 0.0pt plus 1.0fil", "cell", "fill 0.0pt plus 1.0fil", "fill 0.0pt plus 1.0fil"], "{table}");
    assert!(!marks(paragraph(&rows, "Table 1")).contains(&"begin".to_string()));
}

#[test]
fn a_shipped_page_is_a_record_between_paragraphs() {
    if !crate::support::installed() {
        return;
    }
    let rows = typeset_rows("pages", "", "One.\\clearpage\nTwo.");
    let kinds: Vec<String> = rows
        .iter()
        .filter(|r| r["kind"] != "assumption")
        .map(|r| format!("{} {}", r["kind"].as_str().unwrap(), r["detail"].as_str().unwrap_or("")))
        .collect();
    assert_eq!(kinds, ["paragraph One.", "page page 1 → 2", "paragraph Two.", "page page 2"]);
}

#[test]
fn text_set_off_the_page_is_hidden() {
    if !crate::support::installed() {
        return;
    }
    let body = "a \\pdfliteral{1 0 0 1 2000 2000 cm}bc\\pdfliteral{1 0 0 1 -2000 -2000 cm} d";
    let rows = typeset_rows("invisible", "", body);
    let row = paragraph(&rows, "bc");
    let at = |k: &str| row["align"].as_array().unwrap().iter().find(|m| m["mark"] == k).and_then(|m| m["at"].as_u64());
    let text = row["detail"].as_str().unwrap();
    assert_eq!(
        (at("hide"), at("show")),
        (text.find("bc").map(|b| b as u64), text.find(" d").map(|b| b as u64)),
        "{row}"
    );
}

#[test]
fn rows_rank_by_where_their_boxes_were_placed() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\setbox1=\\vbox{body text\\par}\\setbox2=\\vbox{the title\\par}\\box2 \\box1";
    let rows = typeset_rows("placed", "", body);
    let rank = |t: &str| paragraph(&rows, t)["placed"].as_u64().expect("placed");
    assert!(rank("the title") < rank("body text"), "{rows:?}");
}

#[test]
fn beamer_pause_covers_text_per_step() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}{Pause}\n  One \\pause two \\pause three\n\\end{frame}\n\\end{document}\n";
    let rows = typeset_doc("pause", source, &["limits.steps=400000000"]);
    let pages = rows.iter().filter(|r| r["kind"] == "page").count();
    assert_eq!(pages, 3, "{rows:?}");
    let shown: Vec<String> = rows
        .iter()
        .filter(|r| r["kind"] == "paragraph" && r["detail"].as_str().is_some_and(|d| d.contains("One")))
        .map(|r| {
            let text: Vec<char> = r["detail"].as_str().unwrap().chars().collect();
            let mut out = String::new();
            let mut hidden = false;
            let ms = r["align"].as_array().cloned().unwrap_or_default();
            for (k, c) in text.iter().enumerate() {
                for m in ms.iter().filter(|m| m["at"].as_u64() == Some(k as u64)) {
                    hidden = m["mark"] == "hide" || (hidden && m["mark"] != "show");
                }
                if !hidden {
                    out.push(*c);
                }
            }
            out.split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .collect();
    assert_eq!(shown, ["One", "One two", "One two three"]);
}

#[test]
fn text_painted_out_of_sight_is_covered() {
    if !crate::support::installed() {
        return;
    }
    let body = "Seen.\n\n\\pdfliteral{q 1 0 0 1 2000 0 cm}far\\pdfliteral{Q}\n\n\\pdfliteral{q n W 0 0 m n}clipped\\pdfliteral{Q}\n\n\\pdfsave\\pdfliteral{1 0 0 1 2000 0 cm}saved\\pdfrestore\n\n\\pdfliteral{q 1 0 0 1 0 900 cm}above\\pdfliteral{Q}\n\n\\pdfliteral{q 1 0 0 1 500 0 cm}beside\\pdfliteral{Q}\n\nhalf \\pdfliteral{1 0 0 1 2000 0 cm}gone\\pdfliteral{1 0 0 1 -2000 0 cm}\n\n\\pdfliteral{q 0 0 9 9 re W n}framed\\pdfliteral{Q} \\pdfliteral{1 0 0 1 20 0 cm}near";
    let rows = typeset_rows("covered", "", body);
    for (text, covered) in [
        ("Seen", serde_json::Value::Null),
        ("far", true.into()),
        ("clipped", true.into()),
        ("saved", true.into()),
        ("above", true.into()),
        ("beside", serde_json::Value::Null),
        ("half", "partly".into()),
        ("framed", serde_json::Value::Null),
    ] {
        assert_eq!(paragraph(&rows, text)["covered"], covered, "{text}: {rows:?}");
    }
}

#[test]
fn xetex_specials_clip_and_restore_text_out_of_sight() {
    if !crate::support::installed() {
        return;
    }
    let code = |ops: &str| ops.split(';').map(|o| format!("\\special{{pdf:code {o}}}")).collect::<String>();
    let source = format!(
        "\\documentclass{{article}}\n\\begin{{document}}\n{}hidden{}\n\nshown\n\\end{{document}}\n",
        code("q;n;W;0.0 0.0 m;n"),
        code("Q")
    );
    let rows = typeset_doc("cover-clip", &source, &["engine=xetex"]);
    assert_eq!(paragraph(&rows, "hidden")["covered"], true, "{rows:?}");
    assert_eq!(paragraph(&rows, "shown")["covered"], serde_json::Value::Null, "{rows:?}");
}

#[test]
fn beamer_covered_items_are_marked_under_each_driver() {
    if !crate::support::installed() {
        return;
    }
    for (engine, class) in [("pdftex", ""), ("xetex", ""), ("pdftex", "[dvips]")] {
        let source = format!(
            "\\documentclass{class}{{beamer}}\n\\begin{{document}}\n\\begin{{frame}}\\begin{{itemize}}\\item<1-> eins\\item<2-> zwei\\end{{itemize}}\\end{{frame}}\n\\end{{document}}\n"
        );
        let set = format!("engine={engine}");
        let rows = typeset_doc(&format!("cover-{engine}{class}"), &source, &[&set, "limits.steps=400000000"]);
        let shown: Vec<bool> = rows
            .iter()
            .filter(|r| r["kind"] == "paragraph" && r["detail"].as_str().is_some_and(|d| d.contains("zwei")))
            .map(|r| r["covered"] == true)
            .collect();
        assert_eq!(shown, [true, false], "{engine}{class}: {rows:?}");
    }
}

#[test]
fn a_paragraph_records_the_source_site_of_its_characters() {
    let rows = typeset_rows("sites", "\\def\\name{Knuth}", "Hello \\name{} and you");
    let row = rows.iter().find(|r| r["detail"].as_str().is_some_and(|d| d.contains("Hello"))).expect("paragraph");
    let body = row["line"].as_u64().unwrap();
    let text: Vec<char> = row["detail"].as_str().unwrap().chars().collect();
    let sites = row["sites"].as_array().expect("sites");
    let site = |at: usize| {
        let s = sites.iter().rev().find(|s| s["at"].as_u64().unwrap() as usize <= at).expect("an entry");
        let step = if s["same"] == true { 0 } else { at - s["at"].as_u64().unwrap() as usize };
        (s["line"].as_u64().unwrap(), s["col"].as_u64().unwrap() + step as u64)
    };
    let find = |w: &str| text.iter().collect::<String>().find(w).map(|b| text_offset(&text, b)).unwrap();
    assert_eq!(site(find("Hello")), (body, 1), "{row}");
    let call = "Hello \\name".len() as u64;
    assert!((0..5).all(|k| site(find("Knuth") + k) == (body, call)), "the macro's text stands at its call: {row}");
    let and = "Hello \\name{} and".find("and").unwrap() as u64 + 1;
    assert_eq!(site(find("and")), (body, and), "{row}");
}

#[test]
fn an_argument_s_letters_stand_at_their_own_columns() {
    let line = "Das ist \\textbf{toooll} und \\x{Quokka} hier.";
    let rows = typeset_rows("arg-sites", "\\def\\x#1{\\textit{#1}}", line);
    let row = rows.iter().find(|r| r["detail"].as_str().is_some_and(|d| d.contains("Das"))).expect("paragraph");
    let body = row["line"].as_u64().unwrap();
    let text: Vec<char> = row["detail"].as_str().unwrap().chars().collect();
    let sites = row["sites"].as_array().expect("sites");
    let site = |at: usize| {
        let s = sites.iter().rev().find(|s| s["at"].as_u64().unwrap() as usize <= at).expect("an entry");
        let step = if s["same"] == true { 0 } else { at - s["at"].as_u64().unwrap() as usize };
        (s["line"].as_u64().unwrap(), s["col"].as_u64().unwrap() + step as u64)
    };
    let plain: String = text.iter().collect();
    for word in ["toooll", "Quokka", "hier"] {
        let at = text_offset(&text, plain.find(word).unwrap());
        let col = line.find(word).unwrap() as u64 + 1;
        let got: Vec<_> = (0..word.len()).map(|k| site(at + k)).collect();
        let want: Vec<_> = (0..word.len() as u64).map(|k| (body, col + k)).collect();
        assert_eq!(got, want, "{word}: {row}");
    }
}

#[test]
fn the_characters_a_macro_sets_share_one_site_mark() {
    let name = "Lorem ipsum dolor sit amet consectetuer";
    let rows = typeset_rows("site-runs", &format!("\\def\\name{{{name}}}"), "Hello \\name{} and \\name{} you");
    let row = rows.iter().find(|r| r["detail"].as_str().is_some_and(|d| d.contains("Hello"))).expect("paragraph");
    let body = row["line"].as_u64().unwrap();
    let text: Vec<char> = row["detail"].as_str().unwrap().chars().collect();
    let sites = row["sites"].as_array().expect("sites");
    let place = |s: &serde_json::Value| (s["line"].as_u64().unwrap(), s["col"].as_u64().unwrap());
    let site = |at: usize| {
        let s = sites.iter().rev().find(|s| s["at"].as_u64().unwrap() as usize <= at).expect("an entry");
        let step = if s["same"] == true { 0 } else { at - s["at"].as_u64().unwrap() as usize };
        (place(s).0, place(s).1 + step as u64)
    };
    let calls = ["Hello \\name".len() as u64, "Hello \\name{} and \\name".len() as u64];
    let plain: String = text.iter().collect();
    let mut from = 0;
    for call in calls {
        let lorem = from + plain[from..].find("Lorem").expect("the macro's text");
        let at = text_offset(&text, lorem);
        assert!((at..at + 20).filter(|&k| text[k].is_alphabetic()).all(|k| site(k) == (body, call)), "{row}");
        from = lorem + 5;
    }
    for call in calls {
        let marks = sites.iter().filter(|s| place(s) == (body, call)).count();
        assert!((1..=2).contains(&marks), "{marks} marks for a use at column {call}: {row}");
    }
    assert_eq!(site(text_offset(&text, plain.rfind("you").unwrap())).0, body, "{row}");
}

#[test]
fn a_picture_is_drawn_from_the_literals_the_run_wrote() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\begin{tikzpicture}\n\\node[draw] (a) {A};\n\\node[draw] (b) at (2,0) [yshift=5mm] {B};\n\\draw[->] (a) -- (b);\n\\end{tikzpicture}";
    let rows = typeset_rows("picture", "\\usepackage{tikz}", body);
    let drawn = |r: &serde_json::Value| {
        r["sketches"].as_array().cloned().unwrap_or_default().into_iter().chain([r["sketch"].clone()])
    };
    let picture = rows.iter().flat_map(drawn).find(|p| p.is_object());
    let picture = picture.unwrap_or_else(|| panic!("a drawn picture: {rows:?}"));
    let paths = picture["paths"].as_array().unwrap();
    assert!(paths.len() >= 4, "two frames, a line and a tip: {picture}");
    assert!(paths.iter().any(|p| p["d"].as_str().unwrap().contains('C')), "the tip is pgf's curve: {picture}");
    let at = |name: &str| {
        let t = picture["texts"].as_array().unwrap().iter().find(|t| t["text"] == name).expect("a text");
        (t["x"].as_f64().unwrap(), t["y"].as_f64().unwrap())
    };
    let ((ax, ay), (bx, by)) = (at("A"), at("B"));
    // 2cm is 56.9pt to the right, 5mm is 14.2pt up, which is negative in SVG's y.
    assert!((bx - ax - 56.9).abs() < 0.5 && (ay - by - 14.2).abs() < 0.5, "{picture}");
    assert_eq!(picture["approximate"], false);
}

#[test]
fn a_pgfpicture_is_drawn_like_a_tikzpicture() {
    if !crate::support::installed() {
        return;
    }
    let body = "Text.\n\n\\begin{pgfpicture}\n\\pgfpathmoveto{\\pgfpointorigin}\\pgfpathlineto{\\pgfpoint{2cm}{1cm}}\n\
                \\pgfusepath{stroke}\n\\end{pgfpicture}\n\n\\begin{quote}\\end{quote}";
    let rows = typeset_rows("pgfpicture", "\\usepackage{tikz}", body);
    let drawn = |r: &serde_json::Value| {
        r["sketches"].as_array().cloned().unwrap_or_default().into_iter().chain([r["sketch"].clone()])
    };
    let pictures: Vec<_> = rows.iter().flat_map(drawn).filter(|p| p.is_object()).collect();
    assert_eq!(pictures.len(), 1, "{rows:?}");
}

fn path_points(p: &serde_json::Value) -> Vec<[f64; 2]> {
    let v: Vec<f64> = p["d"].as_str().unwrap().split(' ').filter_map(|w| w.parse().ok()).collect();
    v.chunks(2).map(|c| [c[0], c[1]]).collect()
}

fn middle(p: &serde_json::Value) -> ([f64; 2], f64) {
    let points = path_points(p);
    let [x, y] = [0, 1].map(|i| {
        let v = points.iter().map(|p| p[i]);
        (v.clone().fold(f64::INFINITY, f64::min) + v.fold(f64::NEG_INFINITY, f64::max)) / 2.0
    });
    ([x, y], points.iter().map(|p| (p[0] - x).hypot(p[1] - y)).fold(0.0, f64::max))
}

#[test]
fn a_posed_nodes_text_stands_in_its_frame() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\begin{tikzpicture}\n\\node[draw, rotate=30] at (3,0) {Turned};\n\\node[draw] at (0,0) {Plain};\n\
                \\node[draw, scale=2] at (7,0) {Scaled};\n\
                \\begin{scope}[rotate=90, shift={(0,-3)}]\\node[draw, transform shape] {Scoped};\\end{scope}\n\\end{tikzpicture}";
    let rows = typeset_rows("posed", "\\usepackage{tikz}", body);
    let pictures: Vec<_> = rows.iter().map(|r| &r["sketch"]).filter(|p| p.is_object()).collect();
    let [picture] = pictures[..] else { panic!("one row draws the picture: {rows:?}") };
    let (texts, paths) = (picture["texts"].as_array().unwrap(), picture["paths"].as_array().unwrap());
    let half = 3f64.sqrt() / 2.0;
    let want = [
        ("Turned", [half, 0.5, -0.5, half]),
        ("Plain", [1.0, 0.0, 0.0, 1.0]),
        ("Scaled", [2.0, 0.0, 0.0, 2.0]),
        ("Scoped", [0.0, 1.0, -1.0, 0.0]),
    ];
    for (k, (name, matrix)) in want.into_iter().enumerate() {
        let t = texts.iter().find(|t| t["text"] == name).unwrap_or_else(|| panic!("{name}: {picture}"));
        let got: Vec<f64> = match t["matrix"].as_array() {
            Some(m) => m.iter().map(|v| v.as_f64().unwrap()).collect(),
            None => vec![1.0, 0.0, 0.0, 1.0],
        };
        assert!(got.iter().zip(matrix).all(|(a, b)| (a - b).abs() < 0.01), "{name}: {got:?}");
        let ([x, y], reach) = middle(&paths[k]);
        let off = (t["x"].as_f64().unwrap() - x).hypot(t["y"].as_f64().unwrap() - y);
        assert!(off < reach && off > reach / 3.0, "{name} {off} pt off a frame reaching {reach}: {picture}");
    }
    assert_eq!(picture["approximate"], false);
}

#[test]
fn a_picture_note_is_no_text_to_compare() {
    let verdict = satex::queries::query::typeset_verdict;
    assert_eq!(verdict("a ▢ tikz, b▢ tikzpicture", "a , b"), "equal");
    assert_eq!(verdict("a ▢ tikz, c", "a , b"), "DIFFERS");
}

#[test]
fn turned_and_scaled_text_names_its_matrix() {
    if !crate::support::installed() {
        return;
    }
    let body = "a \\rotatebox{90}{bc} \\fbox{\\scalebox{2}{d}} \\rotatebox{30}{\\rule{1cm}{1cm}} \\mbox{e}.";
    let rows = typeset_rows("turned-text", "\\usepackage{graphicx}", body);
    let row = rows.iter().find(|r| r["detail"].as_str().is_some_and(|d| d.starts_with("a bc"))).expect("the paragraph");
    let marks = row["align"].as_array().unwrap().iter().map(|a| a["mark"].as_str().unwrap());
    let marks: Vec<_> = marks.filter(|m| m.contains("pose") || m.contains("frame")).collect();
    assert_eq!(marks, ["pose 0 1 -1 0 2", "poseend", "frame", "pose 2 0 0 2 1", "poseend", "frameend"], "{row}");
}

#[test]
fn a_picture_in_a_turned_node_is_drawn_in_its_frame() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\begin{tikzpicture}\n\\node[draw] at (0,0) {A};\n\\node[draw, rotate=45] at (4,1) {\\tikz\\fill[red] (1,1) circle (9pt);};\n\\end{tikzpicture}";
    let rows = typeset_rows("nested-picture", "\\usepackage{tikz}", body);
    let picture = rows.iter().map(|r| &r["sketch"]).find(|p| p.is_object()).expect("a drawn picture");
    let paths = picture["paths"].as_array().unwrap();
    let dot = paths.iter().find(|p| p["fillColor"] == "#ff0000").unwrap_or_else(|| panic!("the dot: {picture}"));
    let ([x, y], _) = middle(dot);
    let off = |p: &&serde_json::Value| (middle(p).0[0] - x).hypot(middle(p).0[1] - y);
    let nearest = paths.iter().filter(|p| p["stroke"] == true).map(|p| off(&p)).fold(f64::INFINITY, f64::min);
    assert!(nearest < 0.5 && x > 100.0, "the dot {nearest} pt off its frame's middle: {picture}");
}

#[test]
fn an_inline_picture_is_drawn_in_its_paragraph() {
    if !crate::support::installed() {
        return;
    }
    let preamble = "\\usepackage{tikz,fancyhdr}\\pagestyle{fancy}\\fancyhf{}\\lhead{\\tikz\\fill[blue] (0,0) circle (3pt);}\n\
                    \\newcommand\\reddot{\\tikz\\fill[red] (0,0) circle (3pt);}\n\
                    \\newcommand\\framed[1]{#1\\tikz\\draw[green] (0,0) rectangle (1,1);}";
    let rows = typeset_rows("inline-picture", preamble, "One \\reddot{} two \\framed{three} four.\n\\clearpage\nFive.");
    let drawn: Vec<_> = rows.iter().flat_map(|r| r["sketches"].as_array().cloned().unwrap_or_default()).collect();
    let [dot] = &drawn[..] else { panic!("the dot alone: {drawn:?}") };
    assert_eq!(dot["paths"][0]["fillColor"], "#ff0000", "{dot}");
}

#[test]
fn a_path_names_its_dash_opacity_and_clip() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\begin{tikzpicture}\n\\draw[dash pattern=on 3pt off 2pt, opacity=.5] (0,0) -- (2,0);\n\
                \\clip (0,0) rectangle (1,1);\n\\fill (0,0) circle (2);\n\\end{tikzpicture}";
    let rows = typeset_rows("path-looks", "\\usepackage{tikz}", body);
    let picture =
        rows.iter().flat_map(|r| r["sketches"].as_array().cloned().unwrap_or_default()).next().expect("drawn");
    let [line, disc] = &picture["paths"].as_array().unwrap()[..] else { panic!("two paths: {picture}") };
    let dash: Vec<f64> = line["dash"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert!((dash[0] - 3.0).abs() < 0.1 && (dash[1] - 2.0).abs() < 0.1 && line["strokeOpacity"] == 0.5, "{line}");
    assert!(line["clips"].is_null() && disc["dash"].is_null() && disc["fillOpacity"].is_null(), "{picture}");
    let (_, reach) = middle(&disc["clips"][0]);
    assert!((reach - 28.35 / 2f64.sqrt()).abs() < 1.0, "a square of 1 cm: {disc}");
}

#[test]
fn a_forest_tree_is_drawn_with_its_nodes_and_edges() {
    if !crate::support::installed() {
        return;
    }
    let rows = typeset_rows("forest", "\\usepackage{forest}", "\\begin{forest}\n[A [B][C]]\n\\end{forest}");
    let tree = rows.iter().map(|r| &r["sketch"]).find(|p| p.is_object());
    let tree = tree.unwrap_or_else(|| panic!("a drawn tree: {rows:?}"));
    let at = |name: &str| {
        let t = tree["texts"].as_array().unwrap().iter().find(|t| t["text"] == name);
        let t = t.unwrap_or_else(|| panic!("node {name}: {tree}"));
        (t["x"].as_f64().unwrap(), t["y"].as_f64().unwrap())
    };
    let ((ax, ay), (bx, by), (cx, cy)) = (at("A"), at("B"), at("C"));
    assert!(by == cy && by > ay && bx < ax && ax < cx, "{tree}");
    let edges = tree["paths"].as_array().unwrap();
    assert_eq!(edges.len(), 2, "an edge to each child: {tree}");
    for e in edges {
        let v: Vec<f64> = e["d"].as_str().unwrap().split(' ').filter_map(|w| w.parse().ok()).collect();
        assert!(v[1] > ay - 1.0 && v[3] < by, "{tree}");
    }
    assert_eq!(tree["approximate"], false);
}

#[test]
fn a_forest_node_frame_moves_with_its_box() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\begin{forest}\nfor tree={draw}\n[A [B][C]]\n\\end{forest}";
    let rows = typeset_rows("forest-frames", "\\usepackage{forest}", body);
    let tree = rows.iter().map(|r| &r["sketch"]).find(|p| p.is_object());
    let tree = tree.unwrap_or_else(|| panic!("a drawn tree: {rows:?}"));
    let numbers = |p: &serde_json::Value| -> Vec<f64> {
        p["d"].as_str().unwrap().split(' ').filter_map(|w| w.parse().ok()).collect()
    };
    let paths = tree["paths"].as_array().unwrap();
    let frames: Vec<Vec<f64>> = paths.iter().filter(|p| p["d"].as_str().unwrap().ends_with('Z')).map(numbers).collect();
    let texts = tree["texts"].as_array().unwrap();
    assert_eq!(frames.len(), texts.len(), "one frame per node: {tree}");
    for t in texts {
        let (x, y) = (t["x"].as_f64().unwrap() + 1.0, t["y"].as_f64().unwrap() - 1.0);
        let around = |f: &&Vec<f64>| {
            let (xs, ys) = (f.iter().step_by(2), f.iter().skip(1).step_by(2));
            let (lo, hi) = (xs.clone().copied().fold(f64::MAX, f64::min), xs.copied().fold(f64::MIN, f64::max));
            let (top, bottom) = (ys.clone().copied().fold(f64::MAX, f64::min), ys.copied().fold(f64::MIN, f64::max));
            lo < x && x < hi && top < y && y < bottom
        };
        assert_eq!(frames.iter().filter(around).count(), 1, "{} in one frame: {tree}", t["text"]);
    }
    assert_eq!(tree["approximate"], false);
}

fn text_offset(text: &[char], b: usize) -> usize {
    let mut bytes = 0;
    text.iter()
        .take_while(|c| {
            bytes += c.len_utf8();
            bytes <= b
        })
        .count()
}

#[test]
fn a_paragraph_records_its_source_lines_and_the_colors_the_run_set() {
    let rows = typeset_rows(
        "lines",
        "\\usepackage{xcolor}\n\\def\\twice#1{#1#1}",
        "\\twice{ab}\n\\textcolor{green}{Hey} {\\color[rgb]{1,0,0}red} plain",
    );
    let row = rows.iter().find(|r| r["detail"].as_str().is_some_and(|d| d.starts_with("abab"))).expect("paragraph");
    let first = row["line"].as_u64().unwrap();
    let (hey, red) = {
        let text = row["detail"].as_str().unwrap();
        (text.find("Hey").unwrap() as u64, text.find("red").unwrap() as u64)
    };
    let lines = row["lines"].as_array().expect("a line change");
    assert_eq!(lines.len(), 1, "{row}");
    assert_eq!((lines[0]["line"].as_u64().unwrap(), lines[0]["at"].as_u64().unwrap()), (first + 1, hey), "{row}");
    let colors: Vec<(&str, u64)> = row["fonts"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| Some((f["color"].as_str()?, f["at"].as_u64()?)))
        .collect();
    assert_eq!(colors, [("#00ff00", hey), ("#ff0000", red)], "{row}");
}

#[test]
fn bold_text_is_the_series_the_run_selected_whatever_selected_it() {
    let rows = typeset_rows(
        "bold",
        "\\let\\strong\\bfseries\n\\def\\loud{\\fontseries{b}\\selectfont}",
        "{\\strong aa} {\\loud bb} cc",
    );
    let row = rows.iter().find(|r| r["detail"].as_str().is_some_and(|d| d.starts_with("aa"))).expect("paragraph");
    let bold: Vec<u64> = row["fonts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["style"].as_str().is_some_and(|s| s.split(' ').any(|x| x == "bf")))
        .filter_map(|f| f["at"].as_u64())
        .collect();
    assert_eq!(bold, [0, 3], "{row}");
}

#[test]
fn a_footnote_follows_its_paragraph() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("typeset-footnote");
    std::fs::create_dir_all(&dir).unwrap();
    let source = "\\documentclass{article}\n\\begin{document}\nMain\\footnote{Aside} text.\n\\end{document}\n";
    std::fs::write(dir.join("f.tex"), source).unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "typeset", "-f", "f.tex", "--format", "json", "--set", "limits.seconds=0"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let detail = |r: &serde_json::Value| r["detail"].as_str().unwrap_or_default().to_string();
    let main = rows.iter().find(|r| detail(r).contains("Main")).expect("the paragraph");
    assert!(!detail(main).contains("Aside"), "{main}");
    let foot = rows.iter().find(|r| r["footnote"] == true).expect("the footnote");
    assert!(detail(foot).contains("Aside"), "{foot}");
}

#[test]
fn a_row_stands_on_the_line_that_writes_its_text() {
    let rows = typeset_rows("foot-line", "", "First.\\footnote{Aside}\n\nNext.");
    let line = |rows: &[serde_json::Value], text: &str| {
        let has = |r: &&serde_json::Value| r["detail"].as_str().is_some_and(|d| d.contains(text));
        rows.iter().find(has).and_then(|r| r["line"].as_u64()).expect(text)
    };
    assert_eq!(line(&rows, "Aside"), line(&rows, "First"), "{rows:?}");
    let preamble = "\\usepackage{environ}\\NewEnviron{kept}{\\BODY}";
    let rows = typeset_rows("body-line", preamble, "\\begin{kept}\nWritten here.\n\nThen this.\n\\end{kept}");
    assert!(line(&rows, "Written") < line(&rows, "Then"), "{rows:?}");
}

#[test]
fn a_page_that_flips_every_run_keeps_the_text_before_it() {
    let rows = typeset_rows(
        "flip",
        "\\usepackage{refcount}",
        "The label was on page \\pageref{x}.\n\\ifnum\\getpagerefnumber{x}=1 \\newpage\\fi\n\\label{x}Here.",
    );
    let texts: Vec<String> = rows.iter().filter_map(|r| r["detail"].as_str()).map(|t| t.replace('·', "")).collect();
    assert!(texts.iter().any(|t| t.contains("The label was on page")), "{texts:?}");
}

#[test]
fn a_framed_box_and_a_rule_keep_their_layout() {
    if !crate::support::installed() {
        return;
    }
    let rows = typeset_rows("frame", "", "See \\fbox{boxed words} and \\rule{2cm}{4pt} here.");
    let row = paragraph(&rows, "boxed");
    let m = marks(row);
    let at = |k: &str| row["align"].as_array().unwrap().iter().find(|x| x["mark"] == k).and_then(|x| x["at"].as_u64());
    let text = row["detail"].as_str().unwrap();
    assert_eq!(at("frame"), text.find("boxed").map(|b| b as u64), "{row}");
    assert_eq!(at("frameend"), text.find(" and").map(|b| b as u64), "{row}");
    assert!(!text.contains('―') && !text.contains('│'), "the frame's rules are the frame: {row}");
    // 2cm and 4pt as TeX scales them, to the hundredth of a point
    let bar = m.iter().find(|k| k.starts_with("bar ")).expect("a bar's size");
    assert_eq!(bar, "bar 56.91 4.00", "{row}");
}

#[test]
fn a_colored_box_is_a_ground_under_its_text() {
    if !crate::support::installed() {
        return;
    }
    for package in ["xcolor", "color"] {
        let body =
            "Say \\colorbox{yellow}{yes\\rule{1cm}{2pt}}\\rule{2cm}{4pt} and \\fcolorbox{red}{green}{framed} now.";
        let rows = typeset_rows(&format!("ground-{package}"), &format!("\\usepackage{{{package}}}"), body);
        let row = paragraph(&rows, "framed");
        let text = row["detail"].as_str().unwrap();
        assert_eq!(text, "Say yes▬▬ and framed now.", "{package}: {row}");
        let m: Vec<String> = marks(row).into_iter().filter(|m| m.contains("ground") || m.contains("frame")).collect();
        let want = ["ground #ffff00", "groundend", "frame", "ground #00ff00", "groundend", "frameend"];
        assert_eq!(m, want, "{package}: {row}");
    }
}

#[test]
fn math_scripts_are_marked() {
    if !crate::support::installed() {
        return;
    }
    let rows = typeset_rows("scripts", "", "$x^2 + y_{ab}$");
    let row = paragraph(&rows, "x");
    let m: Vec<String> = marks(row).into_iter().filter(|k| ["sup", "sub", "scriptend"].contains(&k.as_str())).collect();
    assert_eq!(m, ["sup", "scriptend", "sub", "scriptend"], "{row}");
}

#[test]
fn display_operators_take_limits() {
    if !crate::support::installed() {
        return;
    }
    let body = "Inline $\\sum_{i=1}^{n} a$ and $\\sum\\limits_{j} b$.\n\\[\\sum_{i=1}^{N} x_{\\sum_k} \\quad \\sum\\nolimits_{m} y\\]";
    let rows = typeset_rows("limits", "", body);
    let scripts: Vec<String> = marks(paragraph(&rows, "∑"))
        .into_iter()
        .filter(|k| ["sup", "sub", "over", "under"].contains(&k.as_str()))
        .collect();
    assert_eq!(scripts, ["sub", "sup", "under", "under", "over", "sub", "sub", "sub"]);
    let row = paragraph(&rows, "∑");
    let ops = row["marked"].as_str().unwrap_or("").matches("\u{6}L").count();
    assert_eq!(ops, 2, "the operators with limits are tagged: {row}");
}

#[test]
fn equation_numbers_are_marked() {
    if !crate::support::installed() {
        return;
    }
    for (option, mark) in [("", "eqno"), ("[leqno]", "leqno")] {
        let rows = typeset_rows(
            &format!("eqno{mark}"),
            &format!("\\usepackage{option}{{amsmath}}"),
            "\\begin{equation} c \\end{equation}",
        );
        let row = paragraph(&rows, "(1)");
        let at =
            row["align"].as_array().into_iter().flatten().find(|m| m["mark"] == mark).and_then(|m| m["at"].as_u64());
        assert_eq!(
            at,
            row["detail"].as_str().and_then(|d| d.chars().position(|c| c == '(')).map(|k| k as u64),
            "{mark}: {row}"
        );
    }
}

#[test]
fn boxes_lost_unused_are_not_typeset() {
    if !crate::support::installed() {
        return;
    }
    let body = "A{\\setbox0=\\hbox{lost}}B\\setbox2=\\hbox{gone}\\setbox2=\\hbox{kept}C\n\n\\setbox4=\\hbox{used}{\\setbox4=\\hbox{inner}}\\box4\n\n$\\hat{x}$";
    let rows = typeset_rows("lost-boxes", "\\usepackage{amsmath}", body);
    let text: String = rows.iter().filter(|r| r["kind"] == "paragraph").filter_map(|r| r["detail"].as_str()).collect();
    for lost in ["lost", "gone", "inner", "("] {
        assert!(!text.contains(lost), "{lost} is lost: {text:?}");
    }
    assert!(text.contains("⟦kept⟧") && text.contains("used"), "{text:?}");
    let x = paragraph(&rows, "x");
    assert_eq!(x["detail"].as_str().map(|d| d.matches('x').count()), Some(1), "{x}");
}

#[test]
fn a_key_opening_a_paragraph_is_its_own() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\section{Results}\n\\label{sec:r}\n\n\\ref{sec:r} defines it.\n\nSee\n\\ref{sec:r}.";
    let rows = typeset_rows("key-par", "", body);
    let keys = |row: &serde_json::Value| -> Vec<String> {
        row["keys"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|k| Some(format!("{}:{}", k["kind"].as_str()?, k["key"].as_str()?)))
            .collect()
    };
    assert_eq!(keys(paragraph(&rows, "Results")), ["label:sec:r"]);
    let opening = paragraph(&rows, "defines");
    assert_eq!(keys(opening), ["ref:sec:r"]);
    assert_eq!(opening["keys"][0]["at"], 0, "{opening}");
    assert_eq!(keys(paragraph(&rows, "See")), ["ref:sec:r"]);
}

#[test]
fn title_text_knows_where_it_was_read() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\title{Alpha Beta}\n\\author{Carol}\n\\date{Today}\n\\begin{document}\n\\maketitle\nPlain text.\n\\end{document}\n";
    let rows = typeset_doc("origins", source, &[]);
    for (text, line, col) in [("Alpha", 2, 8), ("Carol", 3, 9), ("Today", 4, 7)] {
        let row = paragraph(&rows, text);
        assert_eq!(row["sites"][0]["at"], 0, "{text}: a site from the row's first character: {row}");
        let at = row["detail"].as_str().and_then(|d| d.find(text)).expect("in detail") as u64;
        let o =
            row["origins"].as_array().into_iter().flatten().rfind(|o| o["at"].as_u64() <= Some(at)).expect("an origin");
        assert_eq!(
            (o["line"].as_u64(), o["col"].as_u64().map(|c| c + at - o["at"].as_u64().unwrap())),
            (Some(line), Some(col)),
            "{text}: {row}"
        );
    }
    assert!(paragraph(&rows, "Plain")["origins"].is_null(), "{rows:?}");
}

#[test]
fn contents_lines_name_the_toc_they_were_read_from() {
    if !crate::support::installed() {
        return;
    }
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("typeset-toc-origin");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.toc"), "\\contentsline {section}{\\numberline {1}Alpha}{1}{section.1}%\n").unwrap();
    let source = "\\documentclass{article}\n\\begin{document}\n\\tableofcontents\n\\section{Alpha}\n\\end{document}\n";
    std::fs::write(dir.join("t.tex"), source).unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["query", "typeset", "-f", "t.tex", "--format", "json", "--set", "limits.seconds=0"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let row = rows
        .iter()
        .find(|r| {
            r["kind"] == "paragraph" && r["line"] == 3 && r["detail"].as_str().is_some_and(|d| d.contains("Alpha"))
        })
        .unwrap_or_else(|| panic!("a contents line: {rows:?}"));
    let builds = row["origins"].as_array().into_iter().flatten().filter(|o| o["source"] == "build").count();
    assert!(builds > 0, "{row}");
}

#[test]
fn library_text_names_its_source_and_math_its_mode() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{amsthm}\n\\begin{document}\n\\begin{abstract}Short.\\end{abstract}\nOn \\today{} \\TeX{} we add $a+b$ and\n\\[ x = y \\]\nafter.\n\\begin{proof}Done.\\end{proof}\n\\end{document}\n";
    let rows = typeset_doc("library-origins", source, &[]);
    let origin_at = |row: &serde_json::Value, at: u64| {
        row["origins"]
            .as_array()
            .into_iter()
            .flatten()
            .rfind(|o| o["at"].as_u64() <= Some(at))
            .cloned()
            .unwrap_or_default()
    };
    let at = |row: &serde_json::Value, w: &str| {
        row["detail"].as_str().and_then(|d| Some(d[..d.find(w)?].chars().count())).expect("in detail") as u64
    };
    let on = paragraph(&rows, "we add");
    // Past the comma, since the day may be the 20th.
    let year = at(on, ", 20") + 2;
    let o = origin_at(on, year);
    assert_eq!((o["source"].as_str(), o["generated"].as_bool()), (Some("class"), Some(true)), "{on}");
    let month = origin_at(on, at(on, "On ") + 3);
    assert_eq!(month["source"], "class", "{on}");
    let tex = origin_at(on, at(on, "TEX"));
    assert_eq!(tex["source"], "kernel", "{on}");
    assert!(month["generated"].is_null(), "a month name is the macro's own text: {on}");
    let abs = paragraph(&rows, "Abstract");
    assert_eq!(origin_at(abs, at(abs, "Abstract"))["source"], "class", "{abs}");
    let proof = paragraph(&rows, "Proof");
    assert_eq!(origin_at(proof, at(proof, "Proof"))["source"], "package", "{proof}");
    let modes: Vec<&str> = rows
        .iter()
        .flat_map(|r| r["math"].as_array().into_iter().flatten())
        .filter_map(|m| m["mode"].as_str())
        .collect();
    assert!(modes.windows(2).any(|w| w == ["inline", ""]), "{modes:?}");
    assert!(modes.contains(&"display"), "{modes:?}");
    let short = paragraph(&rows, "Short");
    assert!(origin_at(short, at(short, "Short")).get("source").is_none_or(|s| s == "document"), "{short}");
}

/// expl3 keeps the token read for a letter already upper-case and makes fresh ones for the rest, so only kept letters
/// name a place.
#[test]
fn amsart_title_block_knows_where_it_was_read() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{amsart}\n\\title{Plain Title}\n\\author{Some Author}\n\\thanks{Thanked words}\n\\date{Some Date}\n\\begin{document}\n\\maketitle\nBody.\n\\end{document}\n";
    let rows = typeset_doc("amsart-origins", source, &[]);
    let origin_at = |row: &serde_json::Value, at: u64| {
        row["origins"]
            .as_array()
            .into_iter()
            .flatten()
            .rfind(|o| o["at"].as_u64() <= Some(at))
            .and_then(|o| Some((o["line"].as_u64()?, o["col"].as_u64()? + at - o["at"].as_u64()?)))
    };
    let author = paragraph(&rows, "SOME AUTHOR");
    assert_eq!(origin_at(author, 0), Some((3, 9)), "{author}");
    assert_eq!(origin_at(author, 5), Some((3, 14)), "{author}");
    let foot = paragraph(&rows, "Thanked");
    assert!(foot["sites"].as_array().is_some_and(|s| !s.is_empty()), "{foot}");
    let detail = foot["detail"].as_str().unwrap_or_default();
    // The first `Date` is amsart's `\datename`.
    let at = |w: &str| detail.rfind(w).expect("in the foot") as u64;
    assert_eq!(origin_at(foot, at("Thanked")), Some((4, 9)), "{foot}");
    assert_eq!(origin_at(foot, at("Date")), Some((5, 12)), "{foot}");
}

#[test]
fn thanks_text_knows_where_it_was_read() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\title{Alpha}\n\\author{Carol\\thanks{Thanked words}}\n\\begin{document}\n\\maketitle\nPlain text.\n\\end{document}\n";
    let rows = typeset_doc("thanks-origins", source, &[]);
    let row = paragraph(&rows, "Thanked");
    assert_eq!(row["footnote"], true, "{row}");
    assert!(row["sites"].as_array().is_some_and(|s| !s.is_empty()), "{row}");
    let detail = row["detail"].as_str().unwrap_or_default();
    let col = source.lines().nth(2).and_then(|l| l.find("Thanked")).unwrap() as u64 + 1;
    for word in ["Thanked", "words"] {
        let at = detail.find(word).expect("in detail") as u64;
        let o = row["origins"].as_array().into_iter().flatten().rfind(|o| o["at"].as_u64() <= Some(at));
        let o = o.unwrap_or_else(|| panic!("{word} has an origin: {row}"));
        let off = source.lines().nth(2).and_then(|l| l.find(word)).unwrap() as u64 + 1 - col;
        assert_eq!(
            (o["line"].as_u64(), o["col"].as_u64().map(|c| c + at - o["at"].as_u64().unwrap())),
            (Some(3), Some(col + off)),
            "{word}: {row}"
        );
    }
}

#[test]
fn macro_text_knows_its_definition() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\newcommand{\\greet}[1]{Hello, #1!}\n\\title{Alpha}\n\\begin{document}\n\\maketitle\n\\greet{world}\n\\end{document}\n";
    let rows = typeset_doc("macro-origins", source, &[]);
    let origin_of = |text: &str| {
        let row = paragraph(&rows, text);
        let at = row["detail"].as_str().and_then(|d| d.find(text)).expect("in detail") as u64;
        row["origins"].as_array().into_iter().flatten().rfind(|o| o["at"].as_u64() <= Some(at)).cloned()
    };
    let def_line = source.lines().position(|l| l.contains("newcommand")).unwrap() as u64 + 1;
    let hello = origin_of("Hello").expect("an origin");
    assert_eq!((hello["def"].as_str(), hello["def_line"].as_u64()), (Some("\\greet"), Some(def_line)), "{hello}");
    assert!(origin_of("world").is_none_or(|o| o["def"].is_null()), "{rows:?}");
    assert!(origin_of("Alpha").is_none_or(|o| o["def"].is_null()), "{rows:?}");
}

#[test]
fn contents_lines_name_the_build_file_they_are_read_from() {
    if !crate::support::installed() {
        return;
    }
    let source =
        "\\documentclass{article}\n\\begin{document}\n\\tableofcontents\n\\section{Alpha beta}\n\\end{document}\n";
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("typeset-toc-origins");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.toc"), "\\contentsline {section}{\\numberline {1}Alpha beta}{1}{section.1}%\n").unwrap();
    let rows = typeset_doc("toc-origins", source, &[]);
    let row = rows
        .iter()
        .find(|r| r["detail"].as_str().is_some_and(|d| d.contains("Alpha beta")) && r["origins"].is_array())
        .expect("a contents row");
    let at = row["detail"].as_str().and_then(|d| d.find("Alpha")).unwrap() as u64;
    let o = row["origins"].as_array().unwrap().iter().rfind(|o| o["at"].as_u64() <= Some(at)).unwrap();
    assert_eq!(o["source"], "build", "{row}");
}

#[test]
fn paragraphs_name_their_environments() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\begin{quote}\nOuter.\n\\begin{center}\nInner.\n\\end{center}\n\\end{quote}";
    let rows = typeset_rows("env-chain", "", body);
    let chain = |text| -> Vec<(String, u64, u64)> {
        paragraph(&rows, text)["envs"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|e| {
                (
                    e["env"].as_str().unwrap_or("").into(),
                    e["line"].as_u64().unwrap_or(0),
                    e["end"].as_u64().unwrap_or(0),
                )
            })
            .collect()
    };
    assert_eq!(chain("Outer"), [("quote".into(), 4, 9)]);
    assert_eq!(chain("Inner"), [("quote".into(), 4, 9), ("center".into(), 6, 8)]);
}

#[test]
fn may_text_names_its_switch() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\ifnum\\pdfuniformdeviate 2=0 Heads\\else Tails\\fi.";
    let rows = typeset_rows("switch", "", body);
    let row = paragraph(&rows, "Heads");
    let choice = row["keys"].as_array().into_iter().flatten().find(|k| k["kind"] == "choice").expect("a choice key");
    let cause =
        row["causes"].as_array().into_iter().flatten().find(|c| c["on"].is_string()).expect("a cause with its switch");
    assert_eq!(choice["key"], cause["on"], "{row}");
    assert!(cause["test"].as_str().is_some_and(|t| t.starts_with("\\ifnum")), "{row}");
    assert_eq!(cause["arms"], serde_json::json!(["Heads", "Tails"]), "{row}");
}

#[test]
fn a_macro_choice_offers_its_texts() {
    if !crate::support::installed() {
        return;
    }
    let body =
        "\\def\\tleapy{not }\\ifnum\\pdfuniformdeviate 2=0 \\def\\tleapy{}\\fi The year is \\tleapy a leap year.";
    let rows = typeset_rows("macro-switch", "", body);
    let row = paragraph(&rows, "The year");
    let cause =
        row["causes"].as_array().into_iter().flatten().find(|c| c["on"].is_string()).expect("a cause with its switch");
    assert_eq!(cause["test"], "", "{row}");
    let mut arms: Vec<&str> = cause["arms"].as_array().into_iter().flatten().filter_map(|a| a.as_str()).collect();
    arms.sort();
    assert_eq!(arms, ["", "not "], "{row}");
}

#[test]
fn a_bottom_rule_stays_inside_its_table() {
    let rows = typeset_rows(
        "bottomrule",
        "\\usepackage{booktabs}",
        "\\begin{tabular}{lr}\\toprule A & 1 \\\\ \\midrule B & 2 \\\\ \\bottomrule\\end{tabular}",
    );
    let row = paragraph(&rows, "A");
    let marked = row["marked"].as_str().unwrap_or_default();
    let (rules, end) = (marked.matches('―').count(), marks(row).iter().filter(|m| *m == "end").count());
    assert_eq!((rules, end), (3, 1), "{row}");
    let last_rule =
        row["align"].as_array().unwrap().iter().filter(|m| m["mark"] == "end").map(|m| m["at"].as_u64()).next();
    assert!(
        last_rule
            .flatten()
            .is_some_and(|at| at as usize >= marked.chars().filter(|c| *c != '\u{e000}' && *c != '\u{e001}').count()),
        "{row}"
    );
}

fn engine_errors(binary: &Path, source: &str, name: &str) -> Vec<String> {
    let directory = scratch();
    let file = directory.join(format!("{name}.tex"));
    std::fs::write(&file, source).expect("writing the document");
    let output = Command::new(binary)
        .current_dir(&directory)
        .args(["-interaction=nonstopmode", "-no-shell-escape"])
        .arg(&file)
        .output()
        .expect("running the engine");
    String::from_utf8_lossy(&output.stdout).lines().filter(|l| l.starts_with("! ")).map(str::to_string).collect()
}

#[test]
fn documents_pdflatex_sets_cleanly_raise_no_error() {
    let Some(binary) = engine() else { return };
    let pre = "\\documentclass{article}\n\\usepackage{pgfplots}\n\\pgfplotsset{compat=1.18}\n";
    let bodies = [
        (
            "legend-entries",
            "\\begin{tikzpicture}\\begin{axis}[legend entries={a}]\\addplot coordinates {(0,0)(1,1)};\\end{axis}\\end{tikzpicture}",
        ),
        (
            "legend-add",
            "\\begin{tikzpicture}\\begin{axis}\\addplot coordinates {(0,0)(1,1)};\\addlegendentry{a}\\end{axis}\\end{tikzpicture}",
        ),
        (
            "legend-image",
            "\\begin{tikzpicture}\\begin{axis}\\addlegendimage{red}\\addlegendentry{a}\\addplot coordinates {(0,0)};\\end{axis}\\end{tikzpicture}",
        ),
        (
            "legend-two",
            "\\begin{tikzpicture}\\begin{axis}[legend pos=north west]\\addplot coordinates {(0,0)(1,1)};\\addplot[only marks] coordinates {(0,1)};\\legend{a,b}\\end{axis}\\end{tikzpicture}",
        ),
        (
            "matrix",
            "\\begin{tikzpicture}\\matrix[draw]{\\node{a}; & \\draw plot coordinates {(0,0) (1,0)};\\\\};\\end{tikzpicture}",
        ),
        (
            "expl3",
            "\\ExplSyntaxOn\\seq_set_from_clist:Nn \\l_tmpa_seq {a,b}\\seq_map_inline:Nn \\l_tmpa_seq {[#1]}\\ExplSyntaxOff",
        ),
    ];
    for (name, body) in bodies {
        for (context, wrapped) in [
            ("plain", body.to_string()),
            ("group", format!("{{{body}}}")),
            ("macro", format!("\\newcommand\\fig{{{body}}}\\fig")),
            ("twice", format!("{body}\n\n{body}")),
        ] {
            let source = format!("{pre}\\begin{{document}}\n{wrapped}\n\\end{{document}}\n");
            let label = format!("clean-{name}-{context}");
            let tex = engine_errors(&binary, &source, &label);
            if !tex.is_empty() {
                continue;
            }
            let directory = scratch();
            let file = directory.join(format!("{label}.tex"));
            std::fs::write(&file, &source).expect("writing the document");
            let analysis = Machine::analyze(&source, Some(&file), &crate::support::discover(&directory));
            let errors: Vec<String> = satex::linter::lint(&analysis)
                .into_iter()
                .filter(|r| r["severity"] == "error")
                .map(|r| format!("{}:{} {}", r["line"], r["col"], r["message"]))
                .collect();
            assert!(errors.is_empty(), "{label}: pdflatex raises none, satex {errors:?}");
        }
    }
}

/// Two of the three texts end alike, so their paths join before the third ends: the end they share is not the third's.
#[test]
fn an_end_two_of_three_texts_share_is_theirs_alone() {
    let body = "\\def\\l{a}\\ifcase\\pdfuniformdeviate3 \\or\\def\\l{ab}\\or\\def\\l{abb}\\fi \\l.";
    let rows = typeset_rows("shared-end", "", body);
    let shown = rows.iter().find_map(|r| r["detail"].as_str().filter(|t| t.ends_with("}.")));
    let texts = shown.and_then(|t| t.strip_prefix('{')?.strip_suffix("}.")).expect("one choice");
    let texts: std::collections::BTreeSet<&str> = texts.split('|').collect();
    assert_eq!(texts, ["a", "ab", "abb"].into(), "{shown:?}");
}

#[test]
fn each_arm_of_an_ifcase_is_a_text_of_its_own() {
    if !crate::support::installed() {
        return;
    }
    let arms = |tag: &str, case: &str| {
        let rows = typeset_rows(tag, "", &format!("Case \\ifcase\\pdfuniformdeviate {case}\\fi."));
        let row = paragraph(&rows, "Case");
        let cause = row["causes"].as_array().into_iter().flatten().find(|c| c["on"].is_string()).cloned();
        cause.unwrap_or_else(|| panic!("a cause with its switch: {row}"))["arms"].clone()
    };
    assert_eq!(arms("case-else", "3 Ada\\or Bob\\else Cleo"), serde_json::json!(["Ada", "Bob", "Cleo"]));
    assert_eq!(arms("case-none", "3 Ada\\or Ada"), serde_json::json!(["Ada", "Ada", ""]));
}

#[test]
fn a_picture_with_text_is_drawn_whatever_its_environment() {
    if !crate::support::installed() {
        return;
    }
    let body = "Text.\n\n\\begin{mine}\n\\pgftext{Hi \\tikz\\draw (0,0) -- (1,1);}\n\
                \\pgfpathcircle{\\pgfpointorigin}{1cm}\\pgfusepath{stroke}\n\\end{mine}";
    let preamble = "\\usepackage{tikz}\n\\newenvironment{mine}{\\begin{pgfpicture}}{\\end{pgfpicture}}";
    let rows = typeset_rows("pgfpicture-text", preamble, body);
    let drawn = |r: &serde_json::Value| {
        r["sketches"].as_array().cloned().unwrap_or_default().into_iter().chain([r["sketch"].clone()])
    };
    assert_eq!(rows.iter().flat_map(drawn).filter(|p| p.is_object()).count(), 1, "{rows:?}");
}

#[test]
fn an_environment_draws_by_the_font_at_its_own_end() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-nullfont-ends"));
    let main = dir.join("main.tex");
    let ends = |body: &str| {
        let source = format!(
            "\\documentclass{{article}}\n\\usepackage{{pgf}}\n\\newenvironment{{x}}{{}}{{}}\n\
             \\begin{{document}}\n{body}\n\\end{{document}}\n"
        );
        std::fs::write(&main, &source).unwrap();
        let config = crate::support::discover(&dir);
        let analysis = satex::analysis::machine::Machine::analyze(&source, Some(&main), &config);
        let ends = analysis.facts.occurrences.iter().filter(|o| {
            o.kind == satex::engine::builtins::OccKind::EndEnvironment && ["x", "pgfpicture"].contains(&o.key.as_str())
        });
        ends.map(|o| (o.key.clone(), o.draws)).collect::<Vec<_>>()
    };
    let end = |name: &str, draws| (name.to_string(), draws);
    assert_eq!(ends("\\begin{pgfpicture}\\end{pgfpicture}"), [end("pgfpicture", true)]);
    assert_eq!(ends("\\begin{x}\\begin{x}\\nullfont\\end{x}a\\end{x}"), [end("x", true), end("x", false)]);
    assert_eq!(ends("\\begin{x}\\nullfont\\begin{x}\\normalfont a\\end{x}\\end{x}"), [end("x", false), end("x", true)]);
    assert_eq!(
        ends("\\begin{x}\\begin{pgfpicture}\\end{pgfpicture}a\\end{x}"),
        [end("pgfpicture", true), end("x", false)]
    );
}
