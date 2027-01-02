//! Arithmetic packages compute what TeX computes: one row per case, one paragraph each.

use crate::support::installed;

const UNKNOWN: &str = "\\newcount\\u \\u=\\pdfelapsedtime\\relax ";

type Row = (&'static str, &'static str, &'static str);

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

/// The rows of a document whose date is unknown, each as `kind detail`.
fn undated(tag: &str, body: &str) -> Option<Vec<String>> {
    if !installed() {
        return None;
    }
    let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(tag));
    std::fs::write(dir.join("main.tex"), source).unwrap();
    let args = ["query", "typeset", "--format", "json", "-f", "main.tex", "--set", "clock=unknown"];
    let out = crate::support::satex().args(args).current_dir(&dir).output().unwrap();
    let found: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    let text = |r: &serde_json::Value, field: &str| r[field].as_str().unwrap_or_default().to_string();
    Some(found.iter().map(|r| format!("{} {}", text(r, "kind"), text(r, "detail"))).collect())
}

#[test]
fn a_choice_of_short_texts_fills_no_page() {
    let Some(rows) = undated("undated-short", "\\ifnum\\month=12 a\\else c\\fi") else { return };
    assert_eq!(rows, ["paragraph {a|c}", "page page 1"]);
}

#[test]
fn a_paragraph_of_a_choice_alone_ends_at_its_blank_line() {
    let Some(rows) = undated("undated-alone", "\\ifnum\\month=12 a\\else c\\fi\n\nEnde.") else { return };
    assert_eq!(rows, ["paragraph {a|c}", "paragraph Ende.", "page page 1"]);
}

/// The two arms are one text, set on different pages.
#[test]
fn a_text_after_a_page_break_of_one_arm_is_one_paragraph() {
    let body = "Vor.\n\\ifnum\\month=12 \\newpage\\fi\nHier.";
    let Some(rows) = undated("undated-page", body) else { return };
    assert_eq!(rows.iter().filter(|r| r.contains("Hier")).collect::<Vec<_>>(), ["paragraph Hier."], "{rows:?}");
}

/// A font one arm loads is the same font when the next paragraph asks for it again.
#[test]
fn a_font_one_arm_loaded_has_its_sizes_in_the_next_paragraph() {
    let body = "Ein \\ifnum\\month=12 \\emph{Token}.\\else Token.\\fi\n\n\
                Ein \\ifnum\\month=12 \\emph{Token} \\else\\fi Token.";
    let Some(rows) = undated("undated-font", body) else { return };
    assert_eq!(rows, ["paragraph Ein Token.", "paragraph Ein {Token |}Token.", "page page 1"]);
}

/// `\textbf` takes the space before it off and puts it back (`\unskip`, `\hskip`): the line holds it once.
#[test]
fn a_space_an_arm_takes_off_and_puts_back_stands_once() {
    let body = "Ein \\ifnum\\month=12 \\textbf{a} \\else\\fi b";
    let Some(rows) = undated("undated-space", body) else { return };
    assert_eq!(rows, ["paragraph Ein {a |}b", "page page 1"]);
}
