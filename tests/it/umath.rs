//! LuaTeX's `\Umath` parameters. Expected values are what `luatex` (1.24, TeX Live 2026) printed.

use crate::support::{PRELUDE, body, installed};
use satex::analysis::facts::Code;
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, Engine, Load, Texmf};

/// The math fonts and spacing of plain TeX, in its order.
pub(crate) const PLAIN: &str = r"\font\tenrm=cmr10 \font\sevenrm=cmr7 \font\fiverm=cmr5
  \font\teni=cmmi10 \font\seveni=cmmi7 \font\fivei=cmmi5
  \font\tensy=cmsy10 \font\sevensy=cmsy7 \font\fivesy=cmsy5 \font\tenex=cmex10
  \textfont0=\tenrm \scriptfont0=\sevenrm \scriptscriptfont0=\fiverm
  \textfont1=\teni \scriptfont1=\seveni \scriptscriptfont1=\fivei
  \textfont2=\tensy \scriptfont2=\sevensy \scriptscriptfont2=\fivesy
  \textfont3=\tenex \scriptfont3=\tenex \scriptscriptfont3=\tenex \tenrm
  \thinmuskip=3mu \medmuskip=4mu plus 2mu minus 4mu \thickmuskip=5mu plus 5mu
  \nulldelimiterspace=1.2pt \scriptspace=0.5pt \delimiterfactor=901 \delimitershortfall=5pt
  \mathcode`\=='30075 \catcode`\$=3 \catcode`\_=8 ";

pub(crate) fn run(engine: Engine, source: &str) -> Analysis {
    let cfg = Config {
        engine: Some(engine),
        kernel: Some(satex::plugins::Kernel::None),
        load: Load { packages: false, classes: false, inputs: false, format: false, ..Default::default() },
        texmf: Texmf { kpsewhich: false, ..Default::default() },
        ..crate::support::config()
    };
    Machine::analyze(&format!("{PRELUDE}{PLAIN}{source}"), None, &cfg)
}

/// The text `expression` expands to after `source`.
pub(crate) fn read(source: &str, expression: &str) -> String {
    body(&run(Engine::LuaTeX, &format!("{source}\\edef\\out{{{expression}}}")), "out")
}

/// The size of `\hbox{⟨source⟩}` for each case, all in one run.
pub(crate) fn sizes(engine: Engine, cases: &[(&str, &str)]) {
    let name = |i: usize| format!("S{}{}", (b'a' + (i / 26) as u8) as char, (b'a' + (i % 26) as u8) as char);
    let text: String = cases
        .iter()
        .enumerate()
        .map(|(i, (f, _))| format!("\\setbox0\\hbox{{{f}}}\\xdef\\{}{{\\the\\wd0/\\the\\ht0/\\the\\dp0}}", name(i)))
        .collect();
    let analysis = run(engine, &text);
    let wrong: Vec<String> = cases
        .iter()
        .enumerate()
        .map(|(i, (f, want))| (f, want, body(&analysis, &name(i))))
        .filter(|(_, want, got)| got != *want)
        .map(|(f, want, got)| format!("{f}\n  luatex {want}\n  satex  {got}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Every parameter in every style reads as `umath.txt` has it, after `fonts`.
fn table(section: &str, fonts: &str) {
    let text = include_str!("umath.txt");
    let rows = text.split_once(&format!("[{section}]\n")).expect("the section").1.lines();
    let rows: Vec<&str> = rows.take_while(|l| !l.starts_with('[')).collect();
    assert_eq!(rows.len(), 49);
    let styles = ["displaystyle", "textstyle", "scriptstyle", "scriptscriptstyle"];
    let styles: Vec<String> = styles.iter().flat_map(|s| [format!("\\{s}"), format!("\\cramped{s}")]).collect();
    let read_all: String = rows
        .iter()
        .map(|r| {
            let name = r.split(' ').next().unwrap();
            let values: String = styles.iter().map(|s| format!("\\s\\number\\Umath{name}{s}")).collect();
            format!("{name}{values};")
        })
        .collect();
    // A space after a style command would be skipped with it.
    let got = read(&format!("\\def\\s{{ }}{fonts}"), &read_all);
    let got: Vec<&str> = got.split(';').map(str::trim).filter(|l| !l.is_empty()).collect();
    assert_eq!(got, rows);
}

/// mlist.c `fixup_math_parameters`: old-kind family 2 and 3 fonts give their `\fontdimen`s,
/// and values made of them, to the parameters of their size's styles. Values `luatex` printed
/// for plain TeX's fonts.
#[test]
fn old_math_fonts_give_the_parameters_their_fontdimens() {
    if installed() {
        table("plain", "");
    }
}

/// A font luaotfload loads with `script=math` gives its `MATH` constants, in any family; one
/// without it, and one of another script, changes nothing. Values `luatex` printed.
#[test]
fn an_opentype_math_font_gives_its_constants() {
    if !installed() {
        return;
    }
    table(
        "opentype",
        r#"\expandafter\def\csname ver@luaotfload.sty\endcsname{}
        \font\x="[latinmodern-math.otf]:script=latn" at 12pt \textfont6=\x
        \font\lm="[latinmodern-math.otf]:mode=base;script=math;" at 10pt \textfont7=\lm "#,
    );
}

/// A parameter is assigned as a register is: in its group, outside with `\global`, with or
/// without `=`. It is a number, a dimension or a muglue to whoever reads it, and a style
/// command its style's number. Values `luatex` printed.
#[test]
fn a_parameter_is_assigned_and_read_as_a_quantity() {
    if !installed() {
        return;
    }
    let q = r"\the\Umathquad\textstyle";
    assert_eq!(read(r"\Umathquad\textstyle=20pt {\Umathquad\textstyle 30pt}", q), "20.0pt");
    assert_eq!(read(r"{\global\Umathquad\textstyle=31pt}", q), "31.0pt");
    assert_eq!(read(r"\Umathquad\textstyle=20pt \textfont2=\tensy", q), "10.00002pt");
    assert_eq!(read(r"\fontdimen6\tensy=99pt ", q), "10.00002pt");
    assert_eq!(
        read(r"\Umathquad\textstyle=7pt \dimen0=\dimexpr\Umathquad\textstyle*2\relax", r"\the\dimen0"),
        "14.0pt"
    );
    assert_eq!(read(r"\count255=\crampedscriptstyle", r"\the\count255 \number\textstyle"), "52");
    assert_eq!(read(r"\Umathradicaldegreeraise\scriptstyle 12 ", r"\the\Umathradicaldegreeraise\scriptstyle"), "12");
}

/// The space between atoms starts as TeX's table (tex.web § 764), by the muskips as they are;
/// an assignment copies the value, so a later `\thickmuskip` does not change it. Values
/// `luatex` printed.
#[test]
fn a_spacing_parameter_follows_the_muskips_until_assigned() {
    if !installed() {
        return;
    }
    let s = |style: &str| format!("\\the\\Umathordrelspacing{style}");
    assert_eq!(read("", &s(r"\textstyle")), "5.0mu plus 5.0mu");
    assert_eq!(read("", &s(r"\scriptstyle")), "0.0mu");
    assert_eq!(read(r"\thickmuskip=3mu", &s(r"\textstyle")), "3.0mu");
    assert_eq!(
        read(r"\Umathordrelspacing\textstyle=\thickmuskip \thickmuskip=3mu", &s(r"\textstyle")),
        "5.0mu plus 5.0mu"
    );
    assert_eq!(read("", r"\the\Umathordopspacing\scriptstyle,\the\Umathordinnerspacing\scriptstyle"), "3.0mu,0.0mu");
}

/// An assignment in a style satex cannot name may have changed any parameter; a token that is
/// no style command is put back, with the error LuaTeX raises, and stands for `\displaystyle`.
#[test]
fn an_unknown_style_leaves_every_parameter_unknown() {
    if !installed() {
        return;
    }
    let unknown = r"\ifnum\pdfuniformdeviate2=0 \let\s=\textstyle\else\let\s=\scriptstyle\fi ";
    let unknown = unknown.replace("\\pdfuniformdeviate", "\\uniformdeviate");
    let value = read(&format!("{unknown}\\Umathquad\\s=3pt "), r"\the\Umathquad\textstyle");
    assert_ne!(value, "10.00002pt");
    assert_ne!(value, "3.0pt");
    let source = r"\Umathquad 3pt \relax";
    let analysis = run(Engine::LuaTeX, source);
    assert!(analysis.facts.diagnostics.iter().any(|d| d.code == Code::MisusedCommand));
    assert_eq!(read(source, r"\the\Umathquad\displaystyle"), "3.0pt");
}

/// A formula is set with the parameters, not with the fonts' `\fontdimen`s. Sizes `luatex`
/// printed.
#[test]
fn a_formula_is_set_with_its_parameters() {
    if !installed() {
        return;
    }
    sizes(
        Engine::LuaTeX,
        &[
            (r#"$x^2$"#, "10.2014pt/8.14003pt/0.0pt"),
            (r#"\Umathsupshiftup\textstyle=8pt $x^2$"#, "10.2014pt/12.51111pt/0.0pt"),
            (r#"\Umathsupshiftup\textstyle=8pt $x_1^2$"#, "10.2014pt/12.51111pt/2.47217pt"),
            (r#"\Umathsubshiftdown\textstyle=7pt $x_1$"#, "10.2014pt/4.30554pt/7.0pt"),
            (r#"\Umathsubsupvgap\textstyle=9pt $x_1^2$"#, "10.2014pt/8.14003pt/9.88219pt"),
            (r#"\Umathordrelspacing\textstyle=18mu $a=b$"#, "30.13281pt/6.94444pt/0.0pt"),
            (r#"\Umathquad\textstyle=36pt $a=b$"#, "37.35535pt/6.94444pt/0.0pt"),
            (r#"\Umathquad\displaystyle=36pt $a=b$"#, "22.91077pt/6.94444pt/0.0pt"),
            (r#"\Umathfractionnumup\textstyle=12pt ${1\over 2}$"#, "6.38612pt/16.51111pt/3.44841pt"),
            (r#"\Umathfractionrule\textstyle=3pt ${1\over 2}$"#, "6.38612pt/8.91109pt/3.91109pt"),
            (r#"\Umathstackvgap\textstyle=9pt ${1\atop2}$"#, "6.38612pt/11.76111pt/6.26111pt"),
            (r#"\Umathaxis\textstyle=5pt ${1\over 2}$"#, "6.38612pt/10.11108pt/3.44841pt"),
            (r#"\Umathspaceafterscript\textstyle=4pt $x^2$"#, "13.7014pt/8.14003pt/0.0pt"),
            (r#"\Umathradicalrule\textstyle=2pt $\radical"270370  x$"#, "14.04863pt/8.80273pt/1.59723pt"),
            (r#"\Umathradicalkern\textstyle=2pt $\radical"270370  x$"#, "14.04863pt/9.60274pt/2.39725pt"),
            (r#"\Umathradicalvgap\textstyle=2pt $\radical"270370  x$"#, "14.04863pt/8.75273pt/1.64723pt"),
            (r#"$\radical"270370  x$"#, "14.04863pt/8.00272pt/2.39725pt"),
            (r#"$\displaystyle\radical"270370  x$"#, "14.04863pt/8.49092pt/1.90904pt"),
            (
                r#"\Umathlimitabovebgap\displaystyle=9pt $\displaystyle\mathchar'11520^n_1$"#,
                "14.44447pt/23.51395pt/12.67783pt",
            ),
            (
                r#"\Umathlimitbelowkern\displaystyle=9pt $\displaystyle\mathchar'11520 _1$"#,
                "14.44447pt/10.50006pt/20.67783pt",
            ),
            (r#"$\displaystyle\mathchar'11520^n_1$"#, "14.44447pt/16.51393pt/12.67783pt"),
            (r#"$\mathchar'11520^n_1$"#, "15.99892pt/8.04175pt/3.00005pt"),
            (r#"$\displaystyle x^2$"#, "10.2014pt/8.64003pt/0.0pt"),
            (r#"\Umathsubshiftdrop\textstyle=3pt $\mathchar'11520 _1$"#, "15.04172pt/7.50006pt/5.50006pt"),
            (r#"\Umathsupshiftdrop\textstyle=-5pt $\mathchar'11520^1$"#, "15.04172pt/17.01117pt/2.50006pt"),
            (r#"\Umathordordspacing\textstyle=18mu $xyz$"#, "36.06668pt/4.30554pt/1.94444pt"),
            (r#"\Umathordordspacing\textstyle=18mu $x1{y}z$"#, "51.06645pt/6.44444pt/1.94444pt"),
            (r#"\Umathopordspacing\scriptstyle=18mu $x^{\mathchar'11520  x}$"#, "29.50002pt/11.0765pt/0.0pt"),
            (r#"$x^{\mathchar'11520  x}$"#, "22.67133pt/11.0765pt/0.0pt"),
            (r#"$x^{x\mathinner{y}z}$"#, "19.16443pt/6.6428pt/0.0pt"),
            (r#"$x\mathinner{y}z$"#, "19.40042pt/4.30554pt/1.94444pt"),
            (r#"$x^{\mathinner{y}\mathchar'11520  z}$"#, "27.91676pt/11.0765pt/0.0pt"),
            (r#"$x^{a\mathop{y}z}$"#, "21.69882pt/7.5664pt/0.0pt"),
            (r#"$\crampedtextstyle x^2$"#, "10.2014pt/7.4pt/0.0pt"),
            (r#"$\vcenter{\hbox{x}}$"#, "5.2778pt/4.65277pt/0.0pt"),
            (r#"$x^{\vcenter{\hbox{x}}}$"#, "11.49307pt/7.5317pt/0.0pt"),
            (r#"\Umathaxis\scriptstyle=5pt $x^{\vcenter{\hbox{x}}}$"#, "11.49307pt/10.7817pt/0.0pt"),
            (r#"\textfont2=\sevensy $x^2$"#, "10.2014pt/7.5289pt/0.0pt"),
            (r#"$\scriptspace=3pt x^2$"#, "10.2014pt/8.14003pt/0.0pt"),
        ],
    );
}

/// tex.web §§ 764, 766: an operator keeps its thin space beside an ordinary atom in a script,
/// an inner atom does not. Sizes `tex` and `luatex` print alike.
#[test]
fn a_script_keeps_the_space_of_an_operator_alone() {
    if !installed() {
        return;
    }
    for engine in [Engine::Tex, Engine::LuaTeX] {
        sizes(
            engine,
            &[
                (r"$x^{\mathchar'11520 x}$", "22.67133pt/11.0765pt/0.0pt"),
                (r"$x^{x\mathinner{y}z}$", "19.16443pt/6.6428pt/0.0pt"),
                (r"$x^{a\mathop{y}z}$", "21.69882pt/7.5664pt/0.0pt"),
                (r"$x\mathinner{y}z$", "19.40042pt/4.30554pt/1.94444pt"),
            ],
        );
    }
}

/// mlist.c `finalize_math_parameters`: the first formula fixes `\Umathspaceafterscript` at
/// `\scriptspace`, and later changes of it do nothing. Values `luatex` printed.
#[test]
fn the_first_formula_fixes_the_space_after_scripts() {
    if !installed() {
        return;
    }
    let after = r"\the\Umathspaceafterscript\textstyle";
    assert_eq!(read("", after), "16383.99998pt");
    assert_eq!(read(r"\setbox0\hbox{\scriptspace=3pt $x$}", after), "3.0pt");
    assert_eq!(read(r"\setbox0\hbox{\scriptspace=3pt $x$}\setbox0\hbox{$x^2$}", r"\the\wd0"), "12.7014pt");
    assert_eq!(read(r"\setbox0\hbox{$\scriptspace=3pt x^2$}\setbox0\hbox{$x^2$}", r"\the\wd0"), "12.7014pt");
}

/// mlist.c: after a style command the muskips take that style's `\Umathquad`, else that of the
/// size. satex does not tell the two apart, so where they differ the width is unknown, never
/// the wrong one. `luatex` prints 22.91077pt.
#[test]
fn a_quad_of_one_style_alone_leaves_the_width_unknown() {
    if installed() {
        let width = read(r"\Umathquad\textstyle=36pt \setbox0\hbox{$\displaystyle a=b$}", r"\the\wd0");
        assert!(width.contains("unknown"), "{width}");
    }
}
