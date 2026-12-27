//! Arithmetic packages compute what TeX computes: one row per case, one paragraph each. Expectations are what pdfTeX
//! and LuaTeX of TeX Live 2022 to 2026 print. `\u` is a register satex cannot know.

use crate::support::installed;

const UNKNOWN: &str = "\\newcount\\u \\u=\\pdfelapsedtime\\relax ";

/// A row is `(setup, expression, printed)`.
type Row = (&'static str, &'static str, &'static str);

/// The paragraphs `satex query typeset` shows for one document holding `rows`.
fn typeset(tag: &str, set: &[&str], preamble: &str, rows: &[Row]) -> Vec<String> {
    let body: String =
        rows.iter().map(|(s, e, _)| format!("\\begingroup {s}\\noindent [{e}]\\par\\endgroup\n")).collect();
    let source = format!("\\documentclass{{article}}{preamble}\\begin{{document}}\n{body}\\end{{document}}\n");
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(tag));
    std::fs::write(dir.join("main.tex"), source).unwrap();
    let args = ["query", "typeset", "--format", "json", "-f", "main.tex"];
    let out = crate::support::satex().args(args).args(set).current_dir(&dir).output().unwrap();
    let found: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    let paragraphs = found.iter().filter(|r| r["kind"] == "paragraph");
    paragraphs.map(|r| r["detail"].as_str().unwrap().trim().replace('·', "")).collect()
}

fn check(tag: &str, set: &[&str], preamble: &str, rows: &[Row]) {
    if !installed() {
        return;
    }
    let got = typeset(tag, set, preamble, rows);
    let want: Vec<String> = rows.iter().map(|(_, _, w)| format!("[{w}]")).collect();
    assert_eq!(got, want, "{tag}");
}

#[test]
fn e_tex_expressions_and_calc() {
    check(
        "math-etex",
        &[],
        "\\usepackage{calc}\\newlength\\x\\newcounter{c}",
        &[
            ("", "\\the\\numexpr 7/2\\relax", "4"),
            ("", "\\the\\numexpr -7/2\\relax", "-4"),
            ("", "\\the\\numexpr 46341*46341/46341\\relax", "46341"),
            ("", "\\the\\dimexpr 1cm+1mm*3\\relax", "36.98853pt"),
            ("", "\\the\\glueexpr (1pt plus 1fil)+(2pt plus 2pt)\\relax", "3.0pt plus 1.0fil"),
            ("\\setlength\\x{10pt*\\ratio{1pt}{3pt}}", "\\the\\x", "3.33328pt"),
            ("\\setlength\\x{10pt*\\real{0.33}}", "\\the\\x", "3.30002pt"),
            ("\\setcounter{c}{-7/2}", "\\thec", "-3"),
            ("\\setlength\\x{\\widthof{xx}}", "\\the\\x", "10.5556pt"),
            (UNKNOWN, "\\the\\numexpr\\u+5\\relax", "⟨0 or more⟩"),
            (UNKNOWN, "\\the\\numexpr 100/(\\u+3)\\relax", "⟨0 to 33⟩"),
        ],
    );
}

#[test]
fn integer_packages() {
    check(
        "math-int",
        &[],
        "\\usepackage{intcalc,bigintcalc}",
        &[
            ("", "\\intcalcDiv{-7}{2}", "-3"),
            ("", "\\intcalcMod{7}{-2}", "-1"),
            ("", "\\intcalcMul{\\intcalcAdd{1}{2}}{\\intcalcPow{2}{3}}", "24"),
            ("\\edef\\y{\\intcalcAdd{40}{2}}", "\\ifnum\\y=42 y\\else n\\fi", "y"),
            ("", "\\bigintcalcPow{2}{100}", "1267650600228229401496703205376"),
            ("", "\\bigintcalcDiv{100000000000000000000}{7}", "14285714285714285714"),
            (UNKNOWN, "\\intcalcAdd{\\the\\u}{5}", "⟨0 or more⟩"),
        ],
    );
}

#[test]
fn expression_packages() {
    check(
        "math-expr",
        &[],
        "\\usepackage{xintexpr,calculator,pgfmath}",
        &[
            ("", "\\xinteval{2**100}", "1267650600228229401496703205376"),
            ("", "\\xinteval{2/3}", "2/3"),
            ("", "\\xinteval{sqrt(2)}", "1.414213562373095"),
            ("", "\\xintiiQuo{-7}{2}", "-4"),
            ("\\DIVIDE{1}{3}\\x", "\\x", "0.33333"),
            ("\\pgfmathparse{veclen(3,4)}", "\\pgfmathresult", "4.99994"),
            ("\\pgfmathtruncatemacro\\x{7/2}", "\\x", "3"),
            ("\\pgfmathsetmacro\\x{6*7}", "\\x", "42.0"),
            ("\\newdimen\\d\\pgfmathsetlength\\d{2pt*3}", "\\the\\d", "6.0pt"),
        ],
    );
}

#[test]
fn expl3_integers_and_floats() {
    check(
        "math-l3",
        &[],
        "\\ExplSyntaxOn\\cs_new_eq:NN\\IE\\int_eval:n\\cs_new_eq:NN\\FE\\fp_eval:n\\ExplSyntaxOff",
        &[
            ("", "\\IE{7/2}", "4"),
            ("", "\\FE{2/3}", "0.6666666666666667"),
            ("", "\\FE{round(-2.5)}", "-2"),
            ("", "\\FE{sqrt(2)}", "1.414213562373095"),
            (UNKNOWN, "\\IE{\\u+5}", "⟨0 or more⟩"),
        ],
    );
}

#[test]
fn lua_arithmetic() {
    check(
        "math-lua",
        &["--set", "engine=luatex"],
        "",
        &[
            ("", "\\directlua{tex.print(-7//2)}", "-4"),
            ("", "\\directlua{tex.print(tex.sp(\"2.5cm\"))}", "4661699"),
            ("", "\\directlua{tex.print(tex.sp(\"-1in\"))}", "-4736286"),
            ("", "\\directlua{tex.print(tex.sp(7.5))}", "8"),
            ("", "\\directlua{tex.print(tex.round(2.5) .. ',' .. tex.scale(-101, 0.5))}", "3,-50"),
            ("", "\\directlua{tex.print(tex.sp(-7.5) .. ',' .. tex.round(-2.5))}", "-7,-2"),
        ],
    );
}
