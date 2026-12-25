//! Rare corners of TeX's semantics. Each case was run through pdflatex first: the values and the
//! errors are what TeX printed.

use crate::support::{analyze_latex, installed};
use satex::analysis::machine::Analysis;
use satex::engine::builtins::OccKind;

/// What `\typeout`, `\message` and `\write` printed as `@name=value`, in order.
fn printed(analysis: &Analysis) -> Vec<&str> {
    let messages = analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Message);
    messages.filter_map(|o| o.key.strip_prefix('@')).collect()
}

/// The errors TeX raises in the document's own lines, as `satex lint` words them.
fn errors(analysis: &Analysis) -> Vec<String> {
    let found = satex::linter::lint(analysis);
    let raised = found.iter().filter(|r| r["code"] == "raised-error");
    raised.map(|r| r["message"].as_str().unwrap_or_default().to_string()).collect()
}

fn run(body: &str) -> Analysis {
    analyze_latex(&format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"))
}

/// Intuition: a global assignment is the value every open group returns to (tex.web §§ 279, 283),
/// so a later local set is undone to it, not to the value before the group. Category codes follow suit.
#[test]
fn a_global_value_outlives_the_local_one_after_it() {
    if !installed() {
        return;
    }
    let analysis = run(r"{\global\catcode`\!=13 \catcode`\!=12 }\typeout{@A=\the\catcode`\!}
{\catcode`\?=13 {\global\catcode`\?=11 }}\typeout{@B=\the\catcode`\?}
{\globaldefs=1 \catcode`\*=7 }\typeout{@C=\the\catcode`\*}
{\global\tolerance=8 \tolerance=3 }\typeout{@D=\the\tolerance}
{\global\parindent=8pt \parindent=3pt }\typeout{@E=\the\parindent}
{\globaldefs=-1 \global\catcode`\+=7 }\typeout{@F=\the\catcode`\+}");
    assert_eq!(printed(&analysis), ["A=13", "B=11", "C=7", "D=8", "E=8.0pt", "F=12"]);
}

/// Intuition: TeX prints a token list as text (tex.web § 292): a name that does not expand keeps
/// its backslash and a space, braces stay, and `#` is doubled.
#[test]
fn written_text_shows_its_tokens() {
    if !installed() {
        return;
    }
    let analysis = run(r"\protected\def\P{x}\def\D{{a}{b}}
\typeout{@A=[\string\foo\relax b]}
\typeout{@B=[\P z]}
\typeout{@C=[{a}b\D]}
\typeout{@D=[##]}
\immediate\write16{@E=[\noexpand\foo\noexpand\bar1]}
\message{@F=[{a}\P z##]}");
    let shown =
        ["A=[\\foo\\relax b]", "B=[\\P z]", "C=[{a}b{a}{b}]", "D=[####]", "E=[\\foo \\bar 1]", "F=[{a}\\P z####]"];
    assert_eq!(printed(&analysis), shown);
}

/// Intuition: `\noexpand` makes the next token read as `\relax` once (tex.web § 358), also where
/// `\the` and `\csname` look for something to expand. Expanding it there again looped for ever, so
/// `\the\c@page` without `\makeatletter` (`\c` is an accent) was reported as "never returns".
#[test]
fn a_protected_name_is_not_expanded_by_the_or_csname() {
    if !installed() {
        return;
    }
    let analysis = run(r"\typeout{@A=\the\c@page}
\def\x{y}\edef\q{\csname relax\noexpand\x\endcsname}
\typeout{@B=on}");
    assert_eq!(printed(&analysis), ["A=0@page", "B=on"]);
    let raised = errors(&analysis);
    assert!(raised.iter().any(|e| e.contains("after \\the")), "{raised:?}");
    assert!(raised.iter().any(|e| e.contains("Missing \\endcsname")), "{raised:?}");
}

/// Intuition: TeX goes on after each error, so a silent run hides a broken build. One line per
/// error, each raised by pdflatex. `\message` shows it went on: `\typeout` writes to stream 0,
/// which the bad `\openout` opens.
#[test]
fn rare_errors_are_raised() {
    if !installed() {
        return;
    }
    for (line, error) in [
        (r"\def 1{a}", "Missing control sequence inserted"),
        (r"$a\right)$", "Extra \\right"),
        (r"a\leqno", "You can't use `\\leqno' in horizontal mode"),
        (r"\font\f=cmr10 at 3000pt", "Improper `at' size (3000.0pt), replaced by 10pt"),
        (r"\font\g=cmr10 scaled 40000", "Illegal magnification has been changed to 1000 (40000)"),
        (r"\long\let\h=a", "You can't use `\\long' or `\\outer'"),
        (r"\global\openin5=nofile", "You can't use a prefix with `\\openin'"),
        (r"\immediate\openout200=qq", "Bad number (200)"),
        (r"\immediate\write16{@A=x\iffalse{\fi}y}", "Unbalanced write command"),
    ] {
        let analysis = run(&format!("{line}\n\\message{{@Z=on}}"));
        let raised = errors(&analysis);
        assert!(raised.iter().any(|e| e.contains(error)), "{line}: {raised:?}");
        assert_eq!(printed(&analysis).last(), Some(&"Z=on"), "{line}: TeX goes on");
    }
}

/// Intuition: a `\write` text is expanded in no mode (tex.web § 1370), so it cannot see the current
/// list. `\message` expands in place and does.
#[test]
fn a_write_sees_no_list() {
    if !installed() {
        return;
    }
    let analysis = run(r"\prevgraf=7 \immediate\write16{@A=\the\prevgraf}\message{@B=\the\prevgraf}
\setbox0\vbox{\kern3pt \immediate\write16{@C=\the\lastkern}\message{@D=\the\lastkern}}");
    assert_eq!(printed(&analysis), ["A=0", "B=7", "C=0.0pt", "D=3.0pt"]);
}

/// Intuition: an alignment tells its own `&` from one inside braces by counting them (tex.web § 785).
/// A `\write` in a cell expands between braces of its own, so the count after it is the one before.
#[test]
fn a_write_in_a_cell_leaves_the_alignment_its_tabs() {
    if !installed() {
        return;
    }
    let analysis = run(r"\setbox0\vbox{\halign{#&#\cr \immediate\write16{@A=x}a&bb\cr c\immediate\write16{@B=y}&d\cr}}
\message{@C=\the\wd0/\the\ht0}");
    assert_eq!(printed(&analysis), ["A=x", "B=y", "C=16.11116pt/18.94444pt"]);
    assert!(errors(&analysis).is_empty(), "{:?}", errors(&analysis));
}

/// Intuition: a prefix belongs to the next command alone (tex.web § 1211). One left over after a
/// command that has no use for it (`\pdfpageresources`) blamed the character behind it.
#[test]
fn a_prefix_ends_with_its_command() {
    if !installed() {
        return;
    }
    for fine in [r"{\global\pdfpageresources={/A}}", r"\global  \relax \count1=3 ", r"\long\relax\def\q{}"] {
        assert!(errors(&run(fine)).is_empty(), "{fine}: {:?}", errors(&run(fine)));
    }
    for (line, name) in [(r"\global\immediate\openout3=q", "`\\immediate'"), (r"\global\hskip1pt", "`\\hskip'")] {
        let raised = errors(&run(line));
        assert!(raised.iter().any(|e| e.contains(&format!("a prefix with {name}"))), "{line}: {raised:?}");
    }
}

/// Intuition: TeX reads every number with one procedure and goes on with 0 past its range
/// (tex.web §§ 433-437). Commands that checked alone, or not at all, missed the error and used
/// a register no document can name.
#[test]
fn every_command_checks_its_number() {
    if !installed() {
        return;
    }
    for (line, error) in [
        (r"\marks32768{a}", "Bad register code (32768)"),
        (r"\setbox40000\hbox{}", "Bad register code (40000)"),
        (r"\unhbox-1", "Bad register code (-1)"),
        (r"\copy40000", "Bad register code (40000)"),
        (r"\wd40000=1pt", "Bad register code (40000)"),
        (r"\setbox1\vsplit40000 to 1pt", "Bad register code (40000)"),
        (r"\insert256{a}", "Bad register code (256)"),
        (r"\insert255{a}", "You can't \\insert255"),
        (r"\textfont16=\nullfont", "Bad number (16)"),
        (r#"$\mathaccent"8000 a$"#, "Bad mathchar (32768)"),
        (r#"$\mathchar"8000$"#, "Bad mathchar (32768)"),
        (r"$\radical-1 a$", "Bad delimiter code (-1)"),
        (r"$\delimiter-1$", "Bad delimiter code (-1)"),
        (r"\accent256 a", "Bad character code (256)"),
        (r"\lpcode\font256=1", "Bad character code (256)"),
        (r"\iffontchar\font256 \fi", "Bad character code (256)"),
    ] {
        let raised = errors(&run(line));
        assert!(raised.iter().any(|e| e.contains(error)), "{line}: {raised:?}");
    }
    let analysis = run(r"\count0=7 \toks0={Q}\setbox0\hbox{a}\openin0=article.cls
\toks1=\toks40000 \message{@A=\the\toks1}
\message{@B=\the\count40000}
\message{@C=\ifvoid-1 V\else N\fi\ifhbox-1 H\fi}
\message{@D=\the\wd-1}
\message{@E=\ifeof16 E\else N\fi}
\message{@F=\the\catcode-5,\the\lccode256}
\message{@G=\the\textfont16}");
    assert_eq!(printed(&analysis), ["A=Q", "B=7", "C=NH", "D=5.00002pt", "E=N", "F=15,0", "G=\\nullfont "]);
    assert_eq!(errors(&analysis).iter().filter(|e| e.contains("Bad ")).count(), 9, "{:?}", errors(&analysis));
}

/// Intuition: without a relation TeX compares by `=` and says so (tex.web § 503). The branch was
/// decided alike, so only the missing error gave the broken `\ifnum` away.
#[test]
fn a_missing_relation_is_an_error() {
    if !installed() {
        return;
    }
    let analysis = run(r"\count1=3 \message{@A=\ifnum\count1 3 a\else b\fi}\message{@B=\ifdim1pt 2pt a\else b\fi}
\message{@C=\ifnum1=1a\else b\fi\ifnum1 =1 a\fi\ifdim1pt<2pt c\fi}");
    assert_eq!(printed(&analysis), ["A=a", "B=b", "C=aac"]);
    let raised = errors(&analysis);
    let missing: Vec<_> = raised.iter().filter(|e| e.contains("Missing = inserted for ")).collect();
    assert!(matches!(missing[..], [a, b] if a.contains("\\ifnum") && b.contains("\\ifdim")), "{raised:?}");
}

/// Intuition: only the font loaded last grows by a `\fontdimen` past its end (tex.web § 580). On
/// any other the write is lost, and both the write and a read say so.
#[test]
fn a_fontdimen_past_the_end_is_an_error() {
    if !installed() {
        return;
    }
    let grown = run(r"\font\f=cmr10 at 11.3pt \fontdimen9\f=2pt
\message{@A=\the\fontdimen9\f,\the\fontdimen8\f,\the\fontdimen-1\f}");
    assert_eq!(printed(&grown), ["A=2.0pt,0.0pt,0.0pt"]);
    let said = |a: &Analysis, n| errors(a).iter().filter(|e| e.contains(&format!("has only {n} fontdimen"))).count();
    assert_eq!(said(&grown, 9), 1, "{:?}", errors(&grown));
    let lost = run(r"\font\f=cmr10 at 11.3pt \font\g=cmr10 at 12.3pt \fontdimen9\f=2pt
\message{@A=\the\fontdimen9\f}");
    assert_eq!(printed(&lost), ["A=0.0pt"]);
    assert_eq!(said(&lost, 7), 2, "{:?}", errors(&lost));
}

/// Intuition: a `\cr` inside braces of its cell first gets the missing `}`. Farther in, or outside
/// any alignment, it is dropped (tex.web §§ 1127-1128). It was obeyed or ignored silently.
#[test]
fn a_cr_out_of_place_is_an_error() {
    if !installed() {
        return;
    }
    let inserted = ["Missing } inserted", "Misplaced \\cr", "Too many }'s"];
    for (line, raised, width) in [
        (r"\vbox{\halign{#\cr {a\cr}\cr}}", &inserted[..], "5.00002pt"),
        (r"\vbox{\halign{#\cr \hbox{a\cr}\cr}}", &inserted[..], "5.00002pt"),
        (r"\vbox{\halign{#\cr {{{a\cr}}}\cr}}", &inserted[1..2], "5.00002pt"),
        (r"\hbox{a\cr b}", &inserted[1..2], "10.55559pt"),
        (r"\hbox{a\crcr b\span}", &["Misplaced \\crcr", "Misplaced \\span"][..], "10.55559pt"),
        (r"\vbox{\halign{#&#\cr {a}&\hbox{b}\cr}}", &[][..], "10.55559pt"),
        // The cell's first token is its brace: read before the count began, it hid the `\cr`.
        (r"\vbox{\halign{#\cr {a}\cr {b}\cr}}", &[][..], "5.55557pt"),
        // in the `v` part the count is far off (§ 791), so what its macros bring ends no cell: it ended this one again
        // and again, up to the hundredth error
        (r"\vbox{\def\|{\cr}\halign{#\|[]\cr A\cr}}", &inserted[1..2], "13.05559pt"),
        (r"\vbox{\def\|{\span}\halign{#\|[]\cr A\cr}}", &["Misplaced \\span"][..], "13.05559pt"),
        // a name `\let` to a space is a space before a cell (§ 785), so `\omit` still opens it
        (r"\vbox{\def\|{\let\sp= }\| \halign{#\cr \sp\omit b\cr}}", &[][..], "5.55557pt"),
    ] {
        let analysis = run(&format!("\\setbox0{line}\\message{{@Z=\\the\\wd0}}"));
        let found = errors(&analysis);
        assert!(raised.iter().all(|r| found.iter().any(|e| e.contains(r))), "{line}: {found:?}");
        assert_eq!(found.len(), raised.len(), "{line}: {found:?}");
        assert_eq!(printed(&analysis), [format!("Z={width}")], "{line}");
    }
}

/// Intuition: a cell is a restricted horizontal list (tex.web § 787) whatever stands around its alignment, so math
/// material in it lacks a `$` unless the cell's template opened one. What a cell leaves open is closed before its end
/// (§§ 1046, 1131 `do_endv`). No cell was checked at all, and a row after an open formula lost its templates.
#[test]
fn math_material_in_a_cell_needs_its_dollar() {
    if !installed() {
        return;
    }
    let script = ["Missing $ inserted", "Missing $ inserted before the cell's end"];
    let latex = [script[0], "Extra }, or forgotten $", script[1], "Missing } inserted before the cell's end"];
    for (line, raised) in [
        (r"\vbox{\halign{#\cr a_b\cr c\cr}}", &script[..]),
        (r"\vbox{\halign{#\cr \alpha\cr}}", &script[..]),
        (r"\vbox{\halign{$#$\cr \omit a_b\cr}}", &script[..]),
        (r"\vbox{\halign{#\cr $a\cr b\cr}}", &script[1..]),
        (r"\vbox{\halign{{#}\cr $a\cr b\cr}}", &latex[1..]),
        (r"\vbox{\halign{#&#\cr \bgroup a&b\cr c\cr}}", &latex[3..]),
        (r"\vbox{\halign{#&#\cr \begingroup a&b\cr c\cr}}", &["Missing \\endgroup inserted"][..]),
        (r"\vbox{\halign{#\cr $\left(a\cr b\cr}}", &[script[1], "Missing \\right."][..]),
        (r"\begin{tabular}{l}x_y\\ $z_1$\end{tabular}", &latex[..]),
        // formulas by the template, by a nested alignment's and inside a box of a cell
        (r"\vbox{\halign{$#$\cr a_b\cr \hbox{$a_b$}\cr}}", &[][..]),
        (r"\vbox{\halign{#\cr \vbox{\halign{$#$\cr a_b\cr}}\cr $a_b$\cr}}", &[][..]),
        (r"$\begin{array}{l}a_1\\ \mbox{b}\end{array}$", &[][..]),
    ] {
        let found = errors(&run(line));
        assert!(raised.iter().all(|r| found.iter().any(|e| e.contains(r))), "{line}: {found:?}");
        assert_eq!(found.len(), raised.len(), "{line}: {found:?}");
    }
    let boxed = errors(&run(r"\vbox{\halign{$#$\cr \hbox{a_b}\cr}}"));
    assert!(boxed.iter().any(|e| e.starts_with("Missing $ inserted")), "{boxed:?}");
}
