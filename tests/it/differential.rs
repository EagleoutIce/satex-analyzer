//! Differential testing: satex vs. pdflatex predictions (skipped if no TeX).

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
    // Absolute: the engine runs inside it, so a relative TMPDIR would point elsewhere.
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

/// `Err` names the limits that cut the run: a cut run predicts nothing.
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

/// The Computer Modern math fonts in families 0-3, text and script size.
macro_rules! math_fonts {
    () => {
        concat!(
            r"\font\mi=cmmi10 \font\ms=cmmi7 \font\sy=cmsy10 \font\ss=cmsy7 \font\ex=cmex10 \font\rs=cmr7 \textfont0=\f \scriptfont0=\rs ",
            r"\textfont2=\sy \scriptfont2=\ss \scriptscriptfont2=\ss \textfont3=\ex \scriptfont3=\ex \scriptscriptfont3=\ex ",
        )
    };
}

/// [`math_fonts`] with plain TeX's math codes and delimiter parameters for the letters,
/// digits and delimiters a case uses.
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
    // tex.web § 649 `hpack`: the natural size of the list.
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
    // tex.web §§ 1145, 1199-1205: a display counts as three lines to `\prevgraf`: the line before it,
    // its glue and box. Equal short and normal skips keep the size off `\predisplaysize`.
    (
        "display-in-paragraph",
        concat!(
            math_fonts!(),
            r"\textfont1=\mi \scriptfont1=\ms \catcode`\$=3 \catcode`\^=7 \hsize=100pt \parfillskip=0pt plus 1fil \baselineskip=12pt ",
            r"\abovedisplayskip=10pt \abovedisplayshortskip=10pt \belowdisplayskip=4pt \belowdisplayshortskip=4pt ",
            r"\setbox0=\vbox{a$$x^2$$\par\xdef\p{\the\prevgraf}}\xdef\r{\the\wd0,\the\ht0,\the\dp0,\p}"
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
    // tex.web §§ 749, 756: an operator in text style is a box on the axis; a subscript takes its
    // italic correction away, a superscript sits by the box's drops.
    (
        "math-op-scripts",
        concat!(math_setup!(), r#"\setbox0=\hbox{$\mathchar"1352_1^2x$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#),
    ),
    // § 750: `\limits` stacks the scripts above and below, `big_op_spacing1`-`5` apart.
    (
        "math-op-limits",
        concat!(math_setup!(), r#"\setbox0=\hbox{$\mathchar"1350\limits_1$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#),
    ),
    // § 749: in display style the operator's successor, with limits.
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
    // § 750: the list's box takes limits in display style and after `\limits`; a kern keeps
    // one character a list (amsmath's `\qopname`).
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
    // §§ 760-762: delimiters sized to the list, a script on the inner atom by its drops.
    (
        "math-left-right",
        concat!(math_setup!(), r#"\setbox0=\hbox{$y\left(x^2\right)^2$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#),
    ),
    // §§ 713-714: past the successors an extensible delimiter, built to the list's reach.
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
    // § 738: an accent on a list is a box, which a script sits on by its drops; a wide one
    // takes the largest successor no wider.
    (
        "math-accent-list",
        concat!(
            math_setup!(),
            r#"\setbox0=\hbox{$\mathaccent"705E{xy}^2\mathaccent"7362{xxxxxx}$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#
        ),
    ),
    // § 1186: a group's list is a box a script sits on by its drops; one character alone is
    // the nucleus itself.
    (
        "math-group-scripts",
        concat!(
            math_setup!(),
            r#"\mathcode`g="7167 \setbox0=\hbox{${g}_1{gx}_1^2$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#
        ),
    ),
    // The sample paper's formula, displayed.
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
    // tex.web §§ 863, 889, 1080: a paragraph with no legal break is one line, whatever it holds.
    // A formula satex does not follow (`\radical`) sits in an `\hbox`, set as soul sets a word: `\lastbox` takes the one line.
    // Bug pinned: the line was not known, so every `\ifvoid` after `\lastbox` parted paths.
    (
        "one-line-of-unknown-size-is-one-box",
        concat!(
            math_setup!(),
            r#"\setbox0=\vbox{\hsize=1sp \parfillskip=0pt plus 1fil \noindent\hskip0pt\relax\hbox{$\radical"270370 x$}\par}"#,
            r"\setbox2=\vbox{\unvcopy0 \unskip\unpenalty\global\setbox1=\lastbox}",
            r"\setbox4=\vbox{\unvbox2 \unskip\unpenalty\global\setbox3=\lastbox}",
            r"\xdef\r{\ifvoid1 V\else H\fi\ifvoid3 V\else H\fi,\the\wd1,\the\wd2,\the\ht2}",
            // the engine runs every case in one job: the global boxes are void again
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
    // tex.web § 737 `make_radical`: the sign covers the cramped nucleus and its clearance, hangs from the rule,
    // and the rule is as thick as the sign is high. A radical was once no noad: `$\sqrt{x}$` under soul parted paths per letter.
    (
        "math-radical",
        concat!(math_setup!(), r#"\setbox0=\hbox{$\radical"270370{x}$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#),
    ),
    // § 1163: the operand is one character; scripts sit on the radical's box (§ 756).
    (
        "math-radical-char",
        concat!(math_setup!(), r#"\setbox0=\hbox{$x\radical"270370 y^2_1x$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#),
    ),
    (
        "math-radical-list",
        concat!(math_setup!(), r#"\setbox0=\hbox{$x\radical"270370{xy_1}^2x$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#),
    ),
    // § 737: display style clears a quarter of the x-height more.
    (
        "math-radical-display",
        concat!(
            math_setup!(),
            r#"\setbox0=\hbox{$\displaystyle\radical"270370{x^2}$}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"#
        ),
    ),
    // A radical in a radical takes the next larger sign, one over an operator a larger one still.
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
    // In a script the sign and the rule come from the script fonts.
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

/// Cases satex is not meant to follow exactly: it may answer "I do not
/// know", but never a number the engine does not print.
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
    // An earlier row of an alignment, as wide as the later one made its columns.
    (
        "row-widened-by-a-later-one",
        r"\setbox0\vbox{\halign{#&#\cr a&b\cr ccc&ddd\cr}}\setbox2\vbox{\unvbox0 \setbox1\lastbox\unskip\global\setbox1\lastbox}\xdef\r{\the\wd1}",
    ),
    // tex.web § 679: the interline glue between two boxes is not followed,
    // so only the width of the `\vbox` is.
    ("vbox-two-boxes", r"\setbox0=\vbox{\hbox{a}\hbox{bb}}\xdef\r{\the\wd0}"),
    ("vbox-two-boxes-height", r"\setbox0=\vbox{\hbox{a}\hbox{bb}}\xdef\r{\the\ht0}"),
    // The engine writes the character it has no metrics for off the list;
    // satex widens instead (tex.web § 1034 `char_warning`).
    ("hbox-missing-char", r"\setbox0=\hbox{A\char200}\xdef\r{\the\wd0}"),
    // tex.web § 1119: a `\discretionary`'s third list goes on the enclosing
    // one, which satex does not follow.
    ("hbox-discretionary", r"\setbox0=\hbox{a\discretionary{-}{}{}b}\xdef\r{\the\wd0}"),
    // tex.web § 1146: `\predisplaysize` is not followed, so the display's skips are the normal
    // or the short ones.
    (
        "display-short-skips",
        concat!(
            math_fonts!(),
            r"\textfont1=\mi \scriptfont1=\ms \catcode`\$=3 \catcode`\^=7 \hsize=100pt \parfillskip=0pt plus 1fil \baselineskip=12pt ",
            r"\abovedisplayskip=10pt \abovedisplayshortskip=10pt \belowdisplayskip=4pt \belowdisplayshortskip=4pt ",
            r"\setbox0=\vbox{a$$x$$\par}\xdef\r{\the\wd0,\the\ht0,\the\dp0}"
        ),
    ),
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

/// satex may answer "I do not know", never a number the engine does not
/// print: a wrong `0.0pt` would send `\ifdim\wd0=0pt` down the wrong arm.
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
    // Every case in `TYPESET_CASES` is one satex is meant to follow exactly.
    vague.retain(|name| TYPESET_CASES.iter().any(|(c, _)| c == name));
    assert!(vague.is_empty(), "satex could not follow: {vague:?}");
}

/// The text satex computes for a challenge equals or covers what one pdflatex run set (`.pdflatex.txt`).
/// `DIFFERS` is unsound. With `exact`, only `equal` passes.
fn typeset_covers(stem: &str, exact: bool) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("doc/src/wiki/challenges");
    let engine = std::fs::read_to_string(dir.join(format!("{stem}.pdflatex.txt"))).expect("kept pdflatex text");
    // the first of the texts a build that never settles takes in turn
    let engine = engine.split("\n---\n").next().unwrap_or_default();
    let engine: Vec<&str> = engine.lines().filter(|l| !l.starts_with("! ")).collect();
    // One at a time: racing cold runs on one kernel cache lose the kernel.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let out = crate::support::satex()
        .current_dir(&dir)
        // No wall clock: a busy runner must not cut the kernel build short
        // and turn the comparison into `⟨?⟩`.
        .args(["query", "typeset", "-f", &format!("{stem}.tex"), "--format", "json", "--set", "limits.seconds=0"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    // A run cut short typesets `⟨?⟩`, which covers anything: sound, but it
    // would let a challenge pass without being followed.
    let cut: Vec<&serde_json::Value> = rows.iter().filter(|r| r.get("cut").is_some()).collect();
    assert!(cut.is_empty(), "{stem}: the run was cut short: {cut:?}");
    // Paragraph by paragraph, as the challenges page compares them.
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

/// A kernel read only partly sets nothing sure: without `\documentclass`
/// the class name would read as text pdflatex never sets.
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

/// A page that fills past `\\vsize` breaks there in pdfTeX even where satex assumes pages break
/// only where forced: the rows mark the break and count the pages pdflatex makes.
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

/// The sample paper with `\\drafttrue` and `booktabs` as pdflatex sets it (pdftotext): the title, figure and
/// table fill page 1, so the conclusion's heading opens page 2.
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
        // Page breaks are the point here: no assumed float placement.
        .args(["query", "typeset", "-f", "paper.tex", "--format", "json", "--set", "limits.seconds=0"])
        .args(["--set", "analysis.assume_page_one_arm=false"])
        // The date the paper prints, so its words do not follow the calendar.
        .args(["--set", "clock=2026-11-30"])
        .output()
        .expect("satex runs");
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    // each page record, and each paragraph by its first word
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

/// A page a heading fills breaks before the heading, as pdflatex sets it: TeX breaks at the best
/// legal breakpoint (tex.web § 1005), and none follows a heading (`\\nobreak`). Bug pinned: the
/// break was reported where the page's length passed `\\vsize`, after the heading.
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

/// The page rows of a document, with page breaks the point: no assumed float placement.
fn float_pages(tag: &str, body: &str) -> Vec<String> {
    let rows = typeset_doc(
        tag,
        &format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"),
        &["analysis.assume_page_one_arm=false"],
    );
    rows.iter().filter(|r| r["kind"] == "page").filter_map(|r| r["detail"].as_str().map(String::from)).collect()
}

/// The sample paper's `[ht]` figure: a rule and a caption.
const HERE_FIGURE: &str =
    "\\begin{figure}[ht]\n\\centering\n\\rule{0.4\\linewidth}{0.3pt}\n\\caption{A figure.}\n\\end{figure}";

/// The sample paper's small figure: an `[ht]` rule after a short lead-in fits on page 1, so `\\@addtocurcol`
/// places it here and no float page follows. Rows: a paragraph, a display, and a display with limits, `\\left`/`\\right`
/// and an accent. The displays were red: satex dropped the paragraph's size at a display (`math_shift_token`), so
/// `\\pagetotal` was unknown and the fit test undecided. The limits row needs the formula's sizes, not modelled yet.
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

/// A short document with a footnote, an abstract or a float is one page, and nothing on it lets TeX break
/// earlier. Bug pinned: a footnote took an unknown length from the page, so the next paragraph read "page 1 → 2 maybe by
/// here" and the end "page 1–?"; a `\vadjust` in a list left what `\addvspace` reads there unknown. pdflatex: one page each.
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

/// A page only some paths ship may not exist: its row reads `maybe`, and the page after it
/// counts from one less. They read as sure pages before, a page count no run makes.
#[test]
fn a_page_only_some_paths_ship_reads_maybe() {
    let rows = typeset_rows("maybe-page", "", "A\n\\ifodd\\pdfuniformdeviate 2 \\clearpage\\fi\nB");
    let pages: Vec<&str> = rows.iter().filter(|r| r["kind"] == "page").filter_map(|r| r["detail"].as_str()).collect();
    assert_eq!(pages, ["page 1 → 2 maybe", "page 1–2"], "{rows:?}");
}

/// Rules of unknown height may fill any number of pages: the page count after them has an
/// open upper bound, and the assumption that pages break only where forced is named.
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

/// A loop of an unknown count of tall rules is the same: pdfTeX makes up to hundreds of pages.
#[test]
fn a_loop_of_unknown_length_names_the_forced_breaks_assumption() {
    let body = "\\newcount\\n \\n=\\pdfuniformdeviate 2000 \\relax\n\\loop \\rule{1pt}{100pt}\\par \\advance\\n by -1 \\ifnum\\n>0 \\repeat\n\\clearpage\nB\n\\clearpage\nC";
    let rows = typeset_rows("open-loop", "", body);
    let assumed = rows.iter().any(|r| r["kind"] == "assumption" && r["detail"] == "forced-page-breaks");
    assert!(assumed, "{rows:?}");
    let pages: Vec<&str> = rows.iter().filter(|r| r["kind"] == "page").filter_map(|r| r["detail"].as_str()).collect();
    assert!(!pages.contains(&"page 1 → 2"), "{pages:?}");
}

/// Math atoms a math code names (`\\mathchardef` constants such as `\\alpha` and `\\sum`,
/// `\\delimiter`'s small variant) are typeset with their glyph, inline and displayed.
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

/// A graphic at a float's start is a row of the float, naming the figure (`env`, `envs`), not a row with no
/// environment (the figure example's `\\includegraphics` above the FIGURE chip).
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

/// Capability: typesetting feedback. Table bars (`|`, `\\hline`, `\\rule`) are drawn between the text (tex.web § 463);
/// struts and rules of no width (`\\strut`, `\\@arstrut`) are not. Cells and rows are marked, so a view can draw the grid.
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
    // the table's grid: where it begins, parts its cell and row, and ends
    let marks: Vec<&str> = rows
        .iter()
        .flat_map(|r| r["align"].as_array().into_iter().flatten())
        .filter_map(|m| m["mark"].as_str())
        .filter(|m| matches!(*m, "begin" | "cell" | "row" | "end"))
        .collect();
    assert_eq!(marks, ["begin", "cell", "row", "end"]);
}

/// Capability: typesetting feedback. The hyphenation points are those `\\showhyphens` shows (tex.web § 923), from
/// the format's own `\\patterns` and `\\hyphenation`. The lines are known, so the text has the hyphens TeX's
/// breaker took (§ 903) and no other point stays open.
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
    // pdflatex's lines: dependencies | hyphen- | ation type- | setting | paragraph | analysis | Uncer- | tainty as- | sociate
    assert_eq!(text, ["dependencies hyphen-ation type-setting paragraph analysis Uncer-tainty as-sociate"]);
}

/// Each arm of an undecided conditional is a word of its own: `odd` and `even` side by side were hyphenated as one
/// (`oddeven`), which broke after the first letter of `odd` and before that of `even`.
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

/// Capability: typesetting feedback. Knuth-Plass (tex.web §§ 813-890): a paragraph with all items known breaks into the
/// lines pdflatex makes, so `\ht`, `\dp` and `\prevgraf` of its `\vbox` are exact.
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

/// TeX hyphenates one word after each glue, and gives up when a box, rule or formula follows its characters
/// with nothing between (tex.web §§ 894-899). Set as soul sets a word (`\hsize1sp`, every hyphen a forced break), the
/// lines count the hyphens. A formula satex does not size leaves the count to the breakpoints alone.
/// Bug pinned: every character after glue counted as a breakpoint, so a word with a formula had an unknown line count
/// and soul's `\lastbox` loop parted paths. A word that does hyphenate (a whatsit or kern ends it first) must never read as one line.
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

/// A paragraph end only some paths make leaves the paragraph open: a run
/// that did not break there is covered by it taken with the next one.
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
    // A closed end stays one: nothing goes on past it.
    let closed: Vec<(String, bool)> = computed.iter().map(|(t, _)| (t.clone(), false)).collect();
    let set = vec!["The label was on page 2. Here.".to_string()];
    let pairs = pair_paragraphs(&closed, &set);
    assert!(pairs.iter().all(|(_, r)| r.len() <= 1), "{pairs:?}");
}

/// One test per challenge, named by its capability.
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

/// A paragraph in a tikz node with `text width` has known items, metrics and parameters, so its lines
/// are TeX's and its one hyphen is sure. Bug pinned: every hyphenation point stayed open (`de·pen·den·cies`).
#[test]
fn typeset_node_paragraph_breaks_exactly() {
    typeset_covers("s2-rounded-paragraph", true);
}

/// `\ref`s in a tikz node's math to labels of a list resolve through the build's runs, and the one
/// without a label prints `??`, as pdflatex sets them.
#[test]
fn typeset_references_in_nodes_resolve() {
    typeset_covers("s1-tikz-ref", true);
}

/// `\quad` after a section number is space on the page: the computed text
/// says `1 Intro`, as pdftotext reads it.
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

/// A slot reads as the character its font's encoding puts there: `\{`
/// sets slot 102 of an OMS font, a brace, while `\char102` in OT1 is `f`.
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

/// The default encoding keeps its letters and dashes at slots of its own, and what is
/// typeset must read as printed. Bugs pinned: `Stra\ss e` read "Strae", and `\textendash` was `{`
/// (a nested list's label). In typewriter slot 123 is the brace.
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

/// The typeset text says where its font changes, by the kernel's defaults:
/// `\textbf` is `\bfdefault`, `\itshape` `\itdefault`, and so on.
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

/// Capability: explain. The names one call of the document defines are
/// linked: `\newcounter{steps}` makes `\c@steps` with `\thesteps`, and
/// `\newtcolorbox{note}` makes the environment's `\note` with `\endnote`.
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
    // the code's own partners (`\pick code`) are folded apart, never shown as names to write
    assert!(together("\\pick").is_empty(), "{rows:?}");
    assert!(!field("\\pick", "together_internal").is_empty(), "{rows:?}");
}

/// Paths parting after a conditional or at a name with several meanings each set their own text: the typeset text holds
/// the alternatives side by side, not the characters of both interleaved.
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

/// tex.web § 731: a `\mathchoice` sets only the list its style picks; the other three are
/// built and thrown away. Bug pinned: amsmath's `\text` in math (a `\mathchoice` of four
/// boxes) showed its word four times in the typeset text, "AxAxAxAx".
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

/// Text after an undecided arm with no `\else`: pdflatex sets "Here."
/// either way, so satex keeps it on every path. What the path that
/// skipped to `\fi` sets is that arm's, as the other's is the taken one's.
#[test]
fn text_past_an_undecided_arm_is_set_on_every_path() {
    for (i, arm) in [r"\relax", r"\par"].into_iter().enumerate() {
        set_on_every_path(&format!("arm-{i}"), &format!(r"\ifnum\pdfuniformdeviate2=0 {arm}\fi Here."));
    }
}

/// A `\par` ending a paragraph on one path only: pdflatex sets "Here." on both. The paths join after `\fi` as one list,
/// so "Here." is lost on every path. Red: keeping them apart until their modes agree (`partner`) multiplied paths
/// (budgets, notecolumn).
#[test]
fn text_past_a_par_ending_a_paragraph_on_one_path_is_set_on_every_path() {
    set_on_every_path("par-ends", r"Ab \ifnum\pdfuniformdeviate2=0 \par\fi Here.");
}

/// Some paragraph of `body` that ends in "Here." on every path.
fn set_on_every_path(tag: &str, body: &str) {
    let rows = typeset_rows(tag, "", body);
    let text: Vec<&str> =
        rows.iter().filter(|r| r["kind"] == "paragraph").filter_map(|r| r["detail"].as_str()).collect();
    assert!(text.iter().any(|t| t.ends_with("Here.") && !t.contains('|')), "{body}: {text:?}");
}

/// A character both arms of an undecided conditional set is no choice:
/// `{Z|}` would say a path may lack it.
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

/// Capability: typesetting feedback. The ligatures the font's program
/// sets (tex.web § 1035) are marked where they stand: what it joined and
/// the glyph, so a view can show the join.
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

/// At a use, a name paths defined differently holds one of their texts:
/// `explain --at` lists each definition the use read.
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

/// Capability: typesetting feedback. A table of contents line is its
/// number in a box of the width `\numberline` gives it, the title, leaders
/// and the page number in a box of its own: the marks a view sets it by.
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

/// A picture with no text of its own stands before the first text read after it, in whatever file.
/// An image of the main file after an `\input` follows that file's text, one alone in a file stands where the
/// file was read. Pins file numbers compared as places: the main file's images all before the chapter's heading.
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

/// A leaders box is how the glue after it looks, repeated to fill it. The view draws the whole
/// leader from its mark, so none of the box is text, also where it is set in a box of its own (`\@dottedtocline`)
/// or is one (`\dotfill`), also on a line the run is unsure of (a contents line read back). Pins the box's
/// glyph standing apart between the dots and the page number.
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

/// A formula stands in a list, so a box in it reaches the page only where that list does. Pins a box
/// in a formula shown as plain text although the box around the formula was never used, and one used later standing twice.
#[test]
fn a_box_in_a_formula_goes_with_the_box_around_it() {
    let body = "\\setbox0\\hbox{$\\hbox{lost}$}A\\setbox1\\hbox{$\\hbox{kept}$}\\box1 B$\\hbox{here}$\\par";
    let shown: String = typeset_rows("typeset-formula-box", "", body)
        .iter()
        .filter(|r| r["kind"] == "paragraph")
        .filter_map(|r| r["detail"].as_str())
        .collect();
    // kept in its register, so perhaps used
    assert!(!shown.replace("⟦lost⟧", "").contains("lost"), "{shown:?}");
    assert!(!shown.contains("⟦kept⟧") && !shown.contains("⟦here⟧"), "{shown:?}");
    assert!(["kept", "here"].iter().all(|w| shown.matches(w).count() == 1), "{shown:?}");
}

/// A forced line break (`\\`) stands in the paragraph where it is set: the
/// record marks it between the two lines' characters.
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

/// The typeset record of a document body, run in a scratch directory.
fn typeset_rows(tag: &str, preamble: &str, body: &str) -> Vec<serde_json::Value> {
    typeset_doc(
        tag,
        &format!("\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"),
        &[],
    )
}

/// The typeset record of a whole document, with extra `--set` settings.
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

/// The paragraphs of typeset rows, by their text.
fn paragraph<'a>(rows: &'a [serde_json::Value], text: &str) -> &'a serde_json::Value {
    rows.iter()
        .find(|r| r["kind"] == "paragraph" && r["detail"].as_str().is_some_and(|d| d.contains(text)))
        .unwrap_or_else(|| panic!("a paragraph with {text}: {rows:?}"))
}

/// The marks of a row's alignment channel, in order.
fn marks(row: &serde_json::Value) -> Vec<String> {
    row["align"].as_array().into_iter().flatten().filter_map(|m| m["mark"].as_str().map(String::from)).collect()
}

/// Glue that may stretch or shrink is a mark with its spec where the user's text sets it:
/// `\hfill` and `\hspace{\fill}` fill the line, an `\hskip … plus` stays glue in it,
/// `\vfill` stands between lines, and a `\parskip` with `plus` before each paragraph.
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

/// A box set into a register inside a box that is placed stays off the page
/// (amsmath measures `(` that way in every math size change): lost with the
/// group that set it, it is no text at all; the placed box's own text is.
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
    // text set wholly in a box kept unplaced is kept, marked held (a float the run did not follow)
    let body = "x\n\n\\begin{center}\n\\global\\setbox3=\\hbox{kept aside}\n\\end{center}\n\ny";
    let rows = typeset_rows("held", "", body);
    assert_eq!(paragraph(&rows, "kept aside")["held"], true, "{rows:?}");
}

/// An alignment beginning right where an environment begins belongs to it,
/// with its rules, and each cell says where its infinite glue stood: a `c`
/// column fills on both sides of its text, an `l` column after it.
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
    // the first row: `l` (text, then fill), the cell break, `c` (fill, text, fill)
    let row: Vec<&str> = m.iter().map(String::as_str).skip(1).take_while(|&k| k != "row").collect();
    assert_eq!(row, ["fill 0.0pt plus 1.0fil", "cell", "fill 0.0pt plus 1.0fil", "fill 0.0pt plus 1.0fil"], "{table}");
    assert!(!marks(paragraph(&rows, "Table 1")).contains(&"begin".to_string()));
}

/// A page `\clearpage` ships out stands between the paragraphs it parts, numbered.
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

/// Text set while the driver's literals moved the drawing far off the page
/// (pgf's `\pgfsys@begininvisible`, beamer's covered text) is marked
/// `hide` … `show`: it keeps its place, not its ink.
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

/// The rows of a page keep the order their boxes went onto it: a box made
/// after another but placed above it ranks first (a frame's title).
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

/// beamer's `\pause`: one page per step, the text after a pause covered
/// (set, hidden) on the steps before it: "One", "One two", "One two three".
#[test]
fn beamer_pause_covers_text_per_step() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}{Pause}\n  One \\pause two \\pause three\n\\end{frame}\n\\end{document}\n";
    let rows = typeset_doc("pause", source, &["limits.steps=400000000"]);
    let pages = rows.iter().filter(|r| r["kind"] == "page").count();
    assert_eq!(pages, 3, "{rows:?}");
    // each step's visible words: the text outside `hide` … `show`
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

/// Each typeset character finds its source: a run of source text counts on
/// from its site, a macro's text stands at its call. The PDF marks a
/// finding on only the characters of its range by these.
#[test]
fn a_paragraph_records_the_source_site_of_its_characters() {
    let rows = typeset_rows("sites", "\\def\\name{Knuth}", "Hello \\name{} and you");
    let row = rows.iter().find(|r| r["detail"].as_str().is_some_and(|d| d.contains("Hello"))).expect("paragraph");
    let body = row["line"].as_u64().unwrap();
    let text: Vec<char> = row["detail"].as_str().unwrap().chars().collect();
    let sites = row["sites"].as_array().expect("sites");
    // the site of the character at offset `at`: its entry's column, plus the characters since
    let site = |at: usize| {
        let s = sites.iter().rev().find(|s| s["at"].as_u64().unwrap() as usize <= at).expect("an entry");
        let step = if s["same"] == true { 0 } else { at - s["at"].as_u64().unwrap() as usize };
        (s["line"].as_u64().unwrap(), s["col"].as_u64().unwrap() + step as u64)
    };
    let find = |w: &str| text.iter().collect::<String>().find(w).map(|b| text_offset(&text, b)).unwrap();
    assert_eq!(site(find("Hello")), (body, 1), "{row}");
    // inside the call: the last letter of its name
    let call = "Hello \\name".len() as u64;
    assert!((0..5).all(|k| site(find("Knuth") + k) == (body, call)), "the macro's text stands at its call: {row}");
    let and = "Hello \\name{} and".find("and").unwrap() as u64 + 1;
    assert_eq!(site(find("and")), (body, and), "{row}");
}

/// A macro's argument read on the line it is set on: each letter at its own column, not where
/// reading stood after the argument. Pins the whole-line finding mark of
/// `\textcolor{brown}{\textbf{word}}`: the letters' sites missed the finding's range.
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

/// The characters a macro's use sets all stand at its call: the site is said once for all of them
/// (`same`), not once per character. Pins the rows of a document of generated text (blindtext, 737
/// pages): 99.7 % of its `sites` entries repeated the one before, half of 110 MB of rows, which the
/// playground's worker ran out of memory on.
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
    // every character of both uses at its own call, hyphen marks and blanks aside
    let plain: String = text.iter().collect();
    let mut from = 0;
    for call in calls {
        let lorem = from + plain[from..].find("Lorem").expect("the macro's text");
        let at = text_offset(&text, lorem);
        assert!((at..at + 20).filter(|&k| text[k].is_alphabetic()).all(|k| site(k) == (body, call)), "{row}");
        from = lorem + 5;
    }
    // at most two marks per use: where it begins, and that the rest stays there
    for call in calls {
        let marks = sites.iter().filter(|s| place(s) == (body, call)).count();
        assert!((1..=2).contains(&marks), "{marks} marks for a use at column {call}: {row}");
    }
    assert_eq!(site(text_offset(&text, plain.rfind("you").unwrap())).0, body, "{row}");
}

/// A picture is drawn from what the run wrote for it: its two node frames,
/// the line between them and the arrow tip pgf drew as a curve, with each
/// node's text in its frame and with `yshift` where TikZ put the node.
#[test]
fn a_picture_is_drawn_from_the_literals_the_run_wrote() {
    if !crate::support::installed() {
        return;
    }
    let body = "\\begin{tikzpicture}\n\\node[draw] (a) {A};\n\\node[draw] (b) at (2,0) [yshift=5mm] {B};\n\\draw[->] (a) -- (b);\n\\end{tikzpicture}";
    let rows = typeset_rows("picture", "\\usepackage{tikz}", body);
    // A picture with text is a paragraph's `sketch`, one without a note's in `sketches`.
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
    // 2cm is 56.9pt to the right, 5mm is 14.2pt up, which SVG's y has negative
    assert!((bx - ax - 56.9).abs() < 0.5 && (ay - by - 14.2).abs() < 0.5, "{picture}");
    assert_eq!(picture["approximate"], false);
}

/// A picture is what draws, whatever its environment is called; one that draws nothing is none.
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

/// The numbers of SVG path data as `x, y` pairs.
fn path_points(p: &serde_json::Value) -> Vec<[f64; 2]> {
    let v: Vec<f64> = p["d"].as_str().unwrap().split(' ').filter_map(|w| w.parse().ok()).collect();
    v.chunks(2).map(|c| [c[0], c[1]]).collect()
}

/// The middle of a path's bounds and how far it reaches from there.
fn middle(p: &serde_json::Value) -> ([f64; 2], f64) {
    let points = path_points(p);
    let [x, y] = [0, 1].map(|i| {
        let v = points.iter().map(|p| p[i]);
        (v.clone().fold(f64::INFINITY, f64::min) + v.fold(f64::NEG_INFINITY, f64::max)) / 2.0
    });
    ([x, y], points.iter().map(|p| (p[0] - x).hypot(p[1] - y)).fold(0.0, f64::max))
}

/// A node turned or scaled by a scope is drawn so in the PDF, frame and text alike. Its run picture names its
/// matrix (`a b c d` of PDF's `cm`) so the Typeset view can draw it there; an upright node names none. A scope does not
/// split its picture into two rows. Pins turned or scaled labels drawn at the origin (pgf writes 30° as `0.86603 0.5 …`),
/// and the whole picture drawn again for each scope in it.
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
        // its baseline begins inside its node's frame, the nodes drawn in their order, and off its middle
        let ([x, y], reach) = middle(&paths[k]);
        let off = (t["x"].as_f64().unwrap() - x).hypot(t["y"].as_f64().unwrap() - y);
        assert!(off < reach && off > reach / 3.0, "{name} {off} pt off a frame reaching {reach}: {picture}");
    }
    assert_eq!(picture["approximate"], false);
}

/// A picture's note names what was drawn there. The engine's log lists no text for it, so the
/// comparison leaves it out, and only it. Pins a paragraph with an inline `\tikz` counted as wrong.
#[test]
fn a_picture_note_is_no_text_to_compare() {
    let verdict = satex::queries::query::typeset_verdict;
    assert_eq!(verdict("a ▢ tikz, b▢ tikzpicture", "a , b"), "equal");
    assert_eq!(verdict("a ▢ tikz, c", "a , b"), "DIFFERS");
}

/// `\rotatebox` and `\scalebox` place a box under the matrix `\pdfsetmatrix` sets, so the row
/// marks the box's text with that matrix, within a frame drawn around it. Text after it is upright again, also
/// after a turned box without text. Pins rotated words shown as plain ones in the Typeset view.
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

/// `\node {\tikz\pingu;}` puts a picture without any text into a node. pgf makes it in a box
/// register, uses that register in others and places the last one, so the drawing lands in the node's frame only
/// when the register is followed, turned with the node. Pins the inner picture drawn off its node.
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

/// A picture a command draws in a line (`\tikz`, a macro of it) is part of the paragraph, so the
/// paragraph names its sketch where it stands. A picture the output routine draws for a header belongs to no
/// paragraph, though it runs at the document's `\clearpage`, and a box's frame goes with the text in it.
/// Pins an inline `\tikz` missing from the Typeset view.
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

/// What a viewer draws differently is named with the path: a dash pattern, an opacity, the clip.
/// Pins dashed lines drawn solid and a clipped shape drawn whole.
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

/// A `forest` tree is a picture its package draws, so it is drawn like a `tikzpicture`: its edges and each
/// node's text where the run put the node's box. Pins two bugs: only an environment named `tikzpicture` was drawn, and a
/// box set while another was open took that one's boxes with it, so every node's text moved with each node placed after it.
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
    // the children stand on one line below the root (SVG's y grows down), one each side of it
    assert!(by == cy && by > ay && bx < ax && ax < cx, "{tree}");
    let edges = tree["paths"].as_array().unwrap();
    assert_eq!(edges.len(), 2, "an edge to each child: {tree}");
    // each edge runs from below the root's baseline down to above its child's
    for e in edges {
        let v: Vec<f64> = e["d"].as_str().unwrap().split(' ').filter_map(|w| w.parse().ok()).collect();
        assert!(v[1] > ay - 1.0 && v[3] < by, "{tree}");
    }
    assert_eq!(tree["approximate"], false);
}

/// Forest draws each node into a box first and places the boxes later, so a node's frame goes around its
/// text where the box goes. Pins the bug where `for tree={draw}` drew every frame stacked on the root, where the boxes
/// were made, and no node elsewhere had one.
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
    // a frame is a closed path, an edge an open line
    let frames: Vec<Vec<f64>> = paths.iter().filter(|p| p["d"].as_str().unwrap().ends_with('Z')).map(numbers).collect();
    let texts = tree["texts"].as_array().unwrap();
    assert_eq!(frames.len(), texts.len(), "one frame per node: {tree}");
    // each node's text starts inside exactly one frame (SVG's y grows down, a text's from its baseline up)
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

/// The char offset of byte offset `b` in `text`.
fn text_offset(text: &[char], b: usize) -> usize {
    let mut bytes = 0;
    text.iter()
        .take_while(|c| {
            bytes += c.len_utf8();
            bytes <= b
        })
        .count()
}

/// A paragraph over several source lines says where each line's text starts,
/// and the color the run had selected there is recorded, whatever command
/// selected it.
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

/// Bold comes from the font series the run selected, not from the name of
/// the command that selected it: an alias of `\bfseries` and a macro that
/// sets the series itself both make bold text.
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

/// A footnote's text is set in an insert: it follows its paragraph as a record of its own, not
/// inside the paragraph's text.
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

/// A row is numbered with the line its text is written on: a footnote's text is not the next paragraph's, and a
/// frame's body, which beamer collects and reads again at `\end{frame}`, is not the `\end`'s. Pins both.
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

/// A label whose page flips every run (challenge 11): the build widens its `.aux`, and a run writing one line fewer keeps
/// that text apart instead of reading one unknown line. The text before the flip is still typeset.
#[test]
fn a_page_that_flips_every_run_keeps_the_text_before_it() {
    let rows = typeset_rows(
        "flip",
        "\\usepackage{refcount}",
        "The label was on page \\pageref{x}.\n\\ifnum\\getpagerefnumber{x}=1 \\newpage\\fi\n\\label{x}Here.",
    );
    // `·` marks a place the line may be hyphenated (the page is an interval)
    let texts: Vec<String> = rows.iter().filter_map(|r| r["detail"].as_str()).map(|t| t.replace('·', "")).collect();
    assert!(texts.iter().any(|t| t.contains("The label was on page")), "{texts:?}");
}

/// `\fbox` draws its rules around a box made before: the text is one framed
/// box, its rules no longer notes of their own; `\rule` keeps its size.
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

/// `\colorbox` puts its text on a colored ground. Its rule lies under the text
/// (`\color@block`), so it is that ground and no bar of its own.
/// The hole: the rule was shown as a black block after the text. A `\rule` beside it stays a bar.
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

/// A math script is marked from `^`/`_` to the end of its character or group.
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

/// An operator's scripts are limits over and under it in display math or after `\\limits`, at its
/// side inline or after `\\nolimits` (tex.web §§ 749, 1159); a script of a script is no limit.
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
    // inline: at the side, but under after `\\limits`; displayed: limits, a script's operator and `\\nolimits` at the side
    assert_eq!(scripts, ["sub", "sup", "under", "under", "over", "sub", "sub", "sub"]);
    let row = paragraph(&rows, "∑");
    let ops = row["marked"].as_str().unwrap_or("").matches("\u{6}L").count();
    assert_eq!(ops, 2, "the operators with limits are tagged: {row}");
}

/// `\\eqno` and `\\leqno` mark where an equation's number begins: a view sets it at the margin.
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
        // the number follows the formula
        assert_eq!(
            at,
            row["detail"].as_str().and_then(|d| d.chars().position(|c| c == '(')).map(|k| k as u64),
            "{mark}: {row}"
        );
    }
}

/// A box set and lost unused (amsmath measuring `(` for its strut, a register put back at a group's
/// end) never reaches the page: no `⟦…⟧` of it. A box kept in a register stays maybe-used.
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

/// A key read after the paragraph before ended belongs to the next one: `\\ref` opening a paragraph
/// is not the heading's, a `\\label` after the heading is.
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

/// A character read in the user's file elsewhere than where it is set (`\\title`'s argument, set by
/// `\\maketitle`) names where it was read; text read where it is set names nothing. Every row
/// names its own sites: the date, set by the same call as the author, had none, so the playground
/// placed none of its characters ("not typed here").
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

/// A contents line is read back from the `.toc` the build wrote, and set on the very line it was read
/// from. Its characters still name that origin as a `build` source: the same-line rule that keeps
/// plain text unmarked left them blank, so the Typeset view tinted nothing and a click said "outside
/// your files" instead of opening the heading.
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

/// Text read in library code names who wrote it (`source`: article's `\\today`, the kernel's `\\TeX`,
/// article's `\\abstractname`, amsthm's `\\proofname`) and is `generated` where expanding a primitive made it
/// (`\\number\\year`); the row marks math mode where it starts and ends, inline and display. Pins the
/// facts the playground's origins sub-switches and math layers read (they had none for library text).
#[test]
fn library_text_names_its_source_and_math_its_mode() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{amsthm}\n\\begin{document}\n\\begin{abstract}Short.\\end{abstract}\nOn \\today{} \\TeX{} we add $a+b$ and\n\\[ x = y \\]\nafter.\n\\begin{proof}Done.\\end{proof}\n\\end{document}\n";
    let rows = typeset_doc("library-origins", source, &[]);
    // the origin in force at `at`
    let origin_at = |row: &serde_json::Value, at: u64| {
        row["origins"]
            .as_array()
            .into_iter()
            .flatten()
            .rfind(|o| o["at"].as_u64() <= Some(at))
            .cloned()
            .unwrap_or_default()
    };
    // places count characters, and a month's name may hold hyphenation marks
    let at = |row: &serde_json::Value, w: &str| {
        row["detail"].as_str().and_then(|d| Some(d[..d.find(w)?].chars().count())).expect("in detail") as u64
    };
    let on = paragraph(&rows, "we add");
    // past the comma: the day may be the 20th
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
    // math: `a+b` inline, then out of math, the display's `x = y` display
    let modes: Vec<&str> = rows
        .iter()
        .flat_map(|r| r["math"].as_array().into_iter().flatten())
        .filter_map(|m| m["mode"].as_str())
        .collect();
    assert!(modes.windows(2).any(|w| w == ["inline", ""]), "{modes:?}");
    assert!(modes.contains(&"display"), "{modes:?}");
    // text written where it is set in the document: its origin is none or the document
    let short = paragraph(&rows, "Short");
    assert!(origin_at(short, at(short, "Short")).get("source").is_none_or(|s| s == "document"), "{short}");
}

/// amsart upper-cases its title with `\\MakeUppercase`. expl3 keeps the token read for a letter already upper-case (`S`
/// of `Some`) and makes fresh ones for the rest (`OME`), read nowhere in the files, so only kept letters name a place
/// (the editor matches up to case). Its `\\thanks` and `\\date` go to the foot. Pins the amsart rows whose foot had no
/// sites: every word there was refused.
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
    // the last `Date`: the first is amsart's `\\datename`
    let at = |w: &str| detail.rfind(w).expect("in the foot") as u64;
    assert_eq!(origin_at(foot, at("Thanked")), Some((4, 9)), "{foot}");
    assert_eq!(origin_at(foot, at("Date")), Some((5, 12)), "{foot}");
}

/// A footnote set away from where it is written (`\\thanks` in `\\author`, set by `\\maketitle`) names
/// its sites and where its words were read, as the title's own text does. Pins the footnote rows that
/// carried neither: a click on a `\\thanks` word could not be placed in the source.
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

/// Text a user macro's replacement text sets (`\\greet`'s `Hello`) names that macro and its definition's
/// line, so typing into the output can edit the definition. The argument (`world`) names none. Pins the
/// origins that only gave a place: the editor could not tell a body from an argument.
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
    // \title's argument is the user's text, stored by the class: no definition of the user's
    assert!(origin_of("Alpha").is_none_or(|o| o["def"].is_null()), "{rows:?}");
}

/// Contents lines are read back from the `.toc` the run wrote: their origin names that file as `build`, so the origins
/// layer marks them as read from build files. Pins the screenshot where contents and list-of-figures lines had no such mark.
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

/// A paragraph names every environment of the user's it is set in, outermost first, with the lines
/// it begins and ends on: a view marks where each begins and ends.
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

/// Text an undecided conditional may set names its switch: a `choice` key before its `{`, and the
/// cause with the same node, so a view can show one arm at a time.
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

/// A macro whose meaning paths decided apart is no test: its choice has no
/// `test`, and its arms are the texts its meanings set (`not ` or nothing).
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

/// `\bottomrule` is a `\noalign` of its alignment: the rule comes before the
/// alignment's end, not after the table.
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

/// The errors pdflatex's log names: `! ` lines.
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

/// Small pgfplots, TikZ and expl3 documents pdflatex sets without an error: satex must raise none
/// either. A false error there is an interpreter divergence (a pgfplots legend is a TikZ matrix:
/// a brace miscounted in a cell gave "Missing } inserted" on every plot with a legend). Each
/// construct also runs inside a group, an `\input`-free macro and a second picture, so a
/// divergence that hangs on the context shows too.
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

/// An undecided `\ifcase` (tex.web § 509) sets the text of one arm, or none. Fault pinned: the texts of all arms
/// past the first were shown as one, `{A|BC}`, which no run sets.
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
    // the number may lie past both arms
    assert_eq!(arms("case-none", "3 Ada\\or Ada"), serde_json::json!(["Ada", "Ada", ""]));
}

/// A picture environment draws what it shows, also where it holds text: no environment name says which one is.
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
    // one picture, the `\tikz` inside it part of it
    assert_eq!(rows.iter().flat_map(drawn).filter(|p| p.is_object()).count(), 1, "{rows:?}");
}

/// An end of an environment is a picture's when the font at its own `\end` shows nothing, also where one
/// environment stands in another of the same name.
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
