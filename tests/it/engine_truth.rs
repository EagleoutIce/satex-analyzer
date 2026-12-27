//! Engine truth for the classes behind unicode-math under XeTeX: a magic
//! comment's engine brings only its own primitives, `\everyeof` ends an
//! `\input` file, and a name from partly unknown text is known by its prefix
//! and suffix. Expectations are what `pdftex -ini -etex` and `xetex -ini -etex` print.

use crate::support::PRELUDE;
use crate::support::defined;
use satex::analysis::facts::Code;
use satex::analysis::machine::{Analysis, Machine};
use satex::plugins::Kernel;
use satex::project::config::{Config, Engine};

fn run(source: &str, path: Option<&std::path::Path>, engine: Option<Engine>) -> Analysis {
    let cfg = Config { engine, kernel: Some(Kernel::None), ..crate::support::config() };
    Machine::analyze(source, path, &cfg)
}

// `PRELUDE` is the INITEX catcodes (tex.web § 232). Each probe carries it, so
// the probe is byte-identical to what `pdftex`/`xetex -ini -etex` sees.

fn body(analysis: &Analysis, name: &str) -> String {
    let def = analysis.facts.defs.iter().rev().find(|d| analysis.interner.name(d.name) == name).unwrap();
    satex::engine::tex::detokenize(&def.mac.as_ref().unwrap().replacement_text, &analysis.interner)
}

#[test]
fn a_magic_comment_engine_has_only_its_own_primitives() {
    // xetex: `\pdftexversion` is undefined. The magic comment must be the first
    // thing on its line, so the prelude gets its own.
    let source = format!(
        "% !TEX program = xetex\n{PRELUDE}\\ifdefined\\pdftexversion\\def\\bad{{}}\\fi\\ifdefined\\XeTeXversion\\def\\good{{}}\\fi\n"
    );
    let analysis = run(&source, None, None);
    assert_eq!(analysis.plugins.engine, Engine::XeTeX);
    assert!(crate::support::undefined(&analysis, "bad"));
    assert!(defined(&analysis, "good"));
}

#[test]
fn everyeof_is_read_before_an_input_file_ends() {
    // pdftex and xetex: `[macro:->ab ]`.
    let dir = crate::support::tmp_root().join(format!("satex-everyeof-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ef.tex"), "ab\n").unwrap();
    let main = dir.join("main.tex");
    let source = format!(
        "{PRELUDE}\\def\\get#1\\stop{{\\def\\got{{#1}}}}\\everyeof{{\\stop}}\\expandafter\\get\\input ef \\relax\n"
    );
    std::fs::write(&main, &source).unwrap();
    let analysis = run(&source, Some(&main), Some(Engine::PdfTeX));
    assert_eq!(body(&analysis, "got"), "ab ");
    assert!(!analysis.facts.diagnostics.iter().any(|d| d.code == Code::FileEnded));
}

/// `\ifodd` asks the parity of the value it scans (tex.web § 504), and a register drawn from
/// several values has both. The number that names the register is not that value. Bug pinned: the last
/// digit read decided the test, so `\ifodd\count1` was true and `\ifodd\count2` false for any unknown
/// content and the other arm was never analyzed (unsound). pdfTeX takes each arm on some runs.
#[test]
fn the_parity_of_an_unknown_register_is_not_its_numbers() {
    for register in ["\\count1", "\\count2", "\\numexpr\\count1\\relax"] {
        let source = format!(
            "{PRELUDE}\\count1=\\pdfuniformdeviate 4\\relax\\count2=\\count1 \\ifodd{register} \\def\\odd{{}}\\else\\def\\even{{}}\\fi\n"
        );
        let analysis = run(&source, None, Some(Engine::PdfTeX));
        for arm in ["odd", "even"] {
            assert!(crate::support::maybe_defined(&analysis, arm) && !defined(&analysis, arm), "{register}: {arm}");
        }
    }
}

#[test]
fn a_name_from_unknown_text_keeps_its_prefix_and_suffix() {
    // `\pdfuniformdeviate` is unknown to satex, so the name begins `MT@inh@`
    // and ends `@x`: `\zzz` stays undefined, `\MT@inh@3@x` may be defined.
    let source = format!(
        "{PRELUDE}\\catcode`@=11 \\expandafter\\def\\csname MT@inh@\\the\\pdfelapsedtime @x\\endcsname{{}}\
\\ifdefined\\zzz\\def\\bad{{}}\\fi\\ifdefined\\@nil\\def\\bad{{}}\\fi\
\\ifcsname MT@inh@3@x\\endcsname\\def\\maybe{{}}\\fi\n"
    );
    let analysis = run(&source, None, Some(Engine::PdfTeX));
    assert!(crate::support::undefined(&analysis, "bad"), "an unrelated name is still undefined");
    assert!(analysis.facts.diagnostics.iter().any(|d| d.code == Code::UnknownName));
    // Undecided: `\maybe` is defined on one path only.
    assert!(crate::support::maybe_defined(&analysis, "maybe") && !defined(&analysis, "maybe"));
}

#[test]
fn the_last_line_of_a_file_without_a_newline_gets_the_endlinechar() {
    // pdftex and xetex: `[ab ]` whether `ef.tex` ends in a newline or not.
    let dir = crate::support::tmp_root().join(format!("satex-lastline-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for text in ["ab", "ab  ", "ab\n"] {
        std::fs::write(dir.join("ef.tex"), text).unwrap();
        let main = dir.join("main.tex");
        let source = format!(
            "{PRELUDE}\\def\\get#1\\stop{{\\def\\got{{[#1]}}}}\\everyeof{{\\stop}}\\expandafter\\get\\input ef \\relax"
        );
        std::fs::write(&main, &source).unwrap();
        let analysis = run(&source, Some(&main), Some(Engine::PdfTeX));
        assert_eq!(body(&analysis, "got"), "[ab ]", "{text:?}");
    }
    // The main file too: its last line ends in a `^^M` of category 12.
    let source = format!("{PRELUDE}\\catcode13=12 \\def\\y#1{{\\def\\z{{[#1]}}}}\\y");
    let analysis = run(&source, None, Some(Engine::PdfTeX));
    assert_eq!(body(&analysis, "z"), "[^^M]");
}

#[test]
fn a_command_lua_defines_runs_its_function() {
    // luatex -ini: `\a=macro:->10-1:4::`. The shape of expl3.lua: a forwarding
    // `luacmd`, token locals, and a file size from kpathsea and LuaFileSystem.
    let dir = crate::support::tmp_root().join(format!("satex-luacmd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("cmds.lua"),
        "local token = token\nlocal scan_string = token.scanstring or token.scan_string\n\
local put_next = token.put_next\nlocal write = tex.write\n\
local minus_tok = token.new(string.byte'-', 12)\nlocal zero_tok = token.new(string.byte'0', 12)\n\
local one_tok = token.new(string.byte'1', 12)\n\
local kpse_find = (resolvers and resolvers.findfile) or kpse.find_file\n\
local function filesize(name)\n  local file = kpse_find(name, \"tex\", true)\n  if file then\n    return lfs.attributes(file, \"size\")\n  end\nend\n\
local set_lua = token.set_lua\nlocal functions = lua.get_functions_table()\nlocal n = 0\n\
local function luacmd(name, func)\n  n = n + 1\n  set_lua(name, n)\n  functions[n] = func\nend\n\
luacmd('cmp', function()\n  local first = scan_string()\n  local second = scan_string()\n  if first < second then\n    put_next(minus_tok, one_tok)\n  else\n    put_next(first == second and zero_tok or one_tok)\n  end\nend)\n\
luacmd('size', function()\n  local size = filesize(scan_string())\n  if size then write(size) end\nend)\n",
    )
    .unwrap();
    std::fs::write(dir.join("f.tex"), "abc\n").unwrap();
    let main = dir.join("main.tex");
    let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\directlua{require(\"cmds\")}\
\\edef\\a{\\cmp{b}{a}\\cmp{a}{a}\\cmp{a}{b}:\\size{f.tex}:\\size{nofile.tex}:}\n";
    std::fs::write(&main, source).unwrap();
    let analysis = run(source, Some(&main), Some(Engine::LuaTeX));
    assert_eq!(body(&analysis, "a"), "10-1:4::");
}

#[test]
fn an_installed_font_answers_its_opentype_scripts() {
    // xetex: `3:1145457748:0` (`DFLT` first; past the list, 0).
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let source = format!(
        "{PRELUDE}\\font\\f=\"[lmroman10-regular]\"\
\\edef\\a{{\\the\\XeTeXOTcountscripts\\f:\\the\\XeTeXOTscripttag\\f0:\\the\\XeTeXOTscripttag\\f 9}}\n"
    );
    let analysis = run(&source, None, Some(Engine::XeTeX));
    assert_eq!(body(&analysis, "a"), "3:1145457748:0");
}

#[test]
fn a_line_ends_as_its_endlinechar_and_catcode_say() {
    // pdftex and xetex -ini -etex: `\meaning\r` after `\input probe`, with
    // `data.tex` = `a⏎␣␣b␣⏎` open for reading.
    let dir = crate::support::tmp_root().join(format!("satex-lineend-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("data.tex"), "a\n  b \n").unwrap();
    let cases: &[(&str, &str)] = &[
        // `\def^^M` with `^^M` active
        (
            r"\catcode13=13 \def^^M{X}\edef\r{a
b
}\catcode13=5 %
",
            "aXbX",
        ),
        // category 12
        (
            r"\catcode13=12 \def\r{a
  b}\catcode13=5 %
",
            "a^^Mb",
        ),
        // category 10
        (
            r"\catcode13=10 \def\r{a
  b}\catcode13=5 %
",
            "a b",
        ),
        // category 9
        (
            r"\catcode13=9 \def\r{a
  b}\catcode13=5 %
",
            "ab",
        ),
        // category 14
        (
            r"\catcode13=14 \def\r{a
  b}\catcode13=5 %
",
            "ab",
        ),
        // blank lines are `\par`
        (
            r"\def\r{a

  b


c}",
            "a \\par b \\par \\par c",
        ),
        // `\endlinechar` from the next line
        (
            r"\endlinechar=`\X \def\r{a
b
c}\endlinechar=13 %
",
            "a bXc",
        ),
        // `\endlinechar=-1`
        (
            r"\endlinechar=-1 \def\r{a
b
c}\endlinechar=13 %
",
            "a bc",
        ),
        // out of range
        (
            r"\endlinechar=256 \def\r{a
b
c}\endlinechar=13 %
",
            "a bc",
        ),
        // a comment character
        (
            r"\endlinechar=37 \def\r{a
 b 
c}\endlinechar=13 %
",
            "a bc",
        ),
        // active spaces; trailing spaces dropped
        (
            r"\catcode32=13 \def {S}\edef\r{a b  c
  d   
e}\catcode32=10 %
",
            "aSbSSc SSd e",
        ),
        // `\scantokens`
        (
            r"\everyeof{\noexpand}\edef\r{\scantokens{a}}\everyeof{}%
",
            "a ",
        ),
        // `\scantokens`, none appended
        (
            r"\everyeof{\noexpand}\endlinechar=-1 \edef\r{\scantokens{a}}\endlinechar=13 \everyeof{}%
",
            "a",
        ),
        // `\scantokens`, category 12
        (
            r"\everyeof{\noexpand}\catcode13=12 \edef\r{\scantokens{a}}\catcode13=5 \everyeof{}%
",
            "a^^M",
        ),
        // `\scantokens`, two lines
        (
            r"\everyeof{\noexpand}\edef\r{\scantokens{a
b}}\everyeof{}%
",
            "a b ",
        ),
        // a verbatim reader
        (
            r"{\catcode`\^^M=13 \gdef\vb{\catcode`\^^M=13 \def^^M{|}\vbx}\gdef\vbx#1\stopv{\gdef\r{#1}\catcode13=5 }}%
\vb a
b
\stopv
",
            "a^^Mb^^M",
        ),
        // `\obeylines`
        (
            r"{\catcode`\^^M=13 \gdef\obeylines{\catcode`\^^M=13 \let^^M\par}}%
\def\par{P}{\obeylines\xdef\r{a
b
}}
",
            "aPbP",
        ),
        // active, empty line
        (
            r"\catcode13=13 \def^^M{X}\def\r{a

b}\catcode13=5 %
",
            "a^^M^^Mb",
        ),
        // category 10, empty line
        (
            r"\catcode13=10 \def\r{a

b}\catcode13=5 %
",
            "a b",
        ),
        // category 12 after a trailing space
        (
            r"\catcode13=12 \def\r{a 
b}\catcode13=5 %
",
            "a^^Mb",
        ),
        // optional space reads the next line
        (
            r"\endlinechar=`\z %
\def\r{\foo
b}\endlinechar=13 %
",
            "\\foo b",
        ),
        // `\read`
        (
            r"\openin1=data \read1 to\r \closein1 %
",
            "a ",
        ),
        // `\readline`
        (
            r"\openin1=data \readline1 to\r \closein1 %
",
            "a^^M",
        ),
        // `\readline`, none appended
        (
            r"\openin1=data \endlinechar=-1 \readline1 to\x\readline1 to\y\edef\r{\x|\y}\endlinechar=13 \closein1 %
",
            "a|  b",
        ),
        // `\read`, category 12
        (
            r"\openin1=data \catcode13=12 \read1 to\x\read1 to\y\edef\r{\x|\y}\catcode13=5 \closein1 %
",
            "a^^M|b^^M",
        ),
        // `\scantokens`, active
        (
            r"\everyeof{\noexpand}\catcode13=13 \def^^M{X}\edef\r{\scantokens{a
 b}}\catcode13=5 \everyeof{}%
",
            "aXbX",
        ),
        // a letter ends a control word
        (
            r"\endlinechar=122\relax
\def\r{\foo
b}\endlinechar=13 %
",
            "\\fooz b",
        ),
        // `\scantokens` drops trailing spaces
        (
            r"\everyeof{\noexpand}\catcode13=12 \edef\r{\scantokens{a  }}\catcode13=5 \everyeof{}%
",
            "a^^M",
        ),
        // `\ ` at a line end names the `\endlinechar`
        (
            r"\catcode13=12 \def\r{a\ 
}\catcode13=5 %
",
            "a\\^^M",
        ),
        // a line of active spaces is empty
        (
            r"\catcode32=13 \def {S}\def\r{a
   
b}\catcode32=10 %
",
            "a \\par b",
        ),
        // escape at a line end
        (
            r"\endlinechar=122\relax
\def\r{\
b}\endlinechar=13 %
",
            "\\z b",
        ),
    ];
    let main = dir.join("main.tex");
    // The prelude's catcodes reach probe.tex too: catcode changes are not scoped to a file.
    let source = format!("{PRELUDE}\\input probe \\relax\n");
    std::fs::write(&main, &source).unwrap();
    for (probe, expected) in cases {
        std::fs::write(dir.join("probe.tex"), probe).unwrap();
        let analysis = run(&source, Some(&main), Some(Engine::PdfTeX));
        assert_eq!(body(&analysis, "r"), *expected, "{probe:?}");
    }
}

#[test]
fn an_unknown_dimension_prints_as_digits_point_digits_pt() {
    // `\the` of a dimension is `⟨digits⟩.⟨digits⟩pt` (tex.web § 103), so
    // `#1.#2\relax` splits it at the point. With `\dimen0=5pt` for `\wd0`:
    // `\one=5`, `\two=0pt`, `\r=5.0pt`. SaTeX does not typeset, so the width is
    // unknown, but the shape holds and nothing runs away.
    let source = format!(
        "{PRELUDE}\\setbox0\\hbox{{x}}\\dimen0=\\wd0 \\dimen2=\\the\\dimen0 \\edef\\r{{\\the\\dimen2}}\
\\def\\look#1.#2\\relax{{\\def\\one{{#1}}\\def\\two{{#2}}\\count2=#1 \\dimen4=#1.#2\\relax}}\
\\expandafter\\look\\the\\dimen0\\relax\\def\\after{{}}\n"
    );
    let analysis = run(&source, None, Some(Engine::PdfTeX));
    let r = body(&analysis, "r");
    assert!(r.contains('.') && r.ends_with("pt"), "{r}");
    assert!(body(&analysis, "two").ends_with("pt"));
    // `#1` holds no `.` token (a typed digits token's name spells `lo..hi`).
    let one = analysis.facts.defs.iter().rev().find(|d| analysis.interner.name(d.name) == "one").unwrap();
    let point = |t: &satex::engine::tex::Token| matches!(t.tok, satex::engine::tex::Tok::Chr('.', _));
    assert!(!one.mac.as_ref().unwrap().replacement_text.iter().any(point));
    assert!(defined(&analysis, "after"));
    let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(
        !codes.iter().any(|c| ["missing-number", "runaway-argument", "line-budget-cut"].contains(&&**c)),
        "{codes:?}"
    );
}

/// The `[…]` messages `pdftex -ini -etex` prints for `source`, if installed.
fn pdftex_messages(source: &str) -> Option<String> {
    let dir = crate::support::tmp_root().join(format!("satex-truth-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(dir.join("t.tex"), format!("{source}\\end\n")).ok()?;
    let out = std::process::Command::new("pdftex")
        .args(["-ini", "-etex", "-interaction=batchmode", "t.tex"])
        .current_dir(&dir)
        .output()
        .ok()?;
    out.status.success().then_some(())?;
    let log = std::fs::read_to_string(dir.join("t.log")).ok()?;
    let line = log.lines().find(|l| l.starts_with('['))?;
    Some(line.split_whitespace().next()?.to_string())
}

#[test]
fn initex_catcodes_and_unknown_digits_as_characters() {
    // pdftex: `[12,1,12,12][a][B][c]`. Without a format a tab, `$` and `~` are
    // other, and a number's digits are category 12 characters to `\futurelet`,
    // `\ifx`, `\ifcat` and `\if`.
    let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \
\\edef\\A{[\\the\\catcode9,\\the\\catcode`\\{,\\the\\catcode`\\$,\\the\\catcode`\\~]}\
\\count1=\\pdfuniformdeviate 999 \\edef\\x{\\the\\count1}\
\\expandafter\\futurelet\\expandafter\\t\\expandafter\\relax\\x\\relax\
\\ifx\\t\\relax\\def\\B{[A]}\\else\\def\\B{[a]}\\fi\
\\ifcat\\t 1\\def\\C{[B]}\\else\\def\\C{[b]}\\fi\
\\if\\t\\relax\\def\\D{[C]}\\else\\def\\D{[c]}\\fi\
\\message{\\A\\B\\C\\D}";
    let expected = "[12,1,12,12][a][B][c]";
    if let Some(real) = pdftex_messages(source) {
        assert_eq!(real, expected);
    }
    let analysis = run(source, None, Some(Engine::PdfTeX));
    let got: String = ["A", "B", "C", "D"].iter().map(|n| body(&analysis, n)).collect();
    assert_eq!(got, expected);
}

/// The `R:…` log line `pdftex -ini -etex` writes for `source`, if installed.
/// Errors such as "Arithmetic overflow" do not stop it.
fn pdftex_result(source: &str) -> Option<String> {
    pdftex_result_in("arith", source)
}

/// [`pdftex_result`] in its own directory, so parallel probes do not read each other's log.
fn pdftex_result_in(tag: &str, source: &str) -> Option<String> {
    let dir = crate::support::tmp_root().join(format!("satex-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(dir.join("a.tex"), format!("{source}\\end\n")).ok()?;
    std::process::Command::new("pdftex")
        .args(["-ini", "-etex", "-interaction=batchmode", "a.tex"])
        .current_dir(&dir)
        .output()
        .ok()?;
    let log = std::fs::read_to_string(dir.join("a.log")).ok()?;
    Some(log.lines().find_map(|l| l.strip_prefix("R:"))?.to_string())
}

/// TeX's arithmetic at its edges: `\advance` wraps at 32 bits, `\multiply` and
/// `\divide` overflow as in tex.web §§ 105-106, 1238-1240 (an overflow keeps
/// the register), `trap_zero_glue` (§ 1229), `scan_dimen`'s rounding, units,
/// `true`, "Dimension too large" (§§ 102, 448-461), and e-TeX's `\numexpr`,
/// `\dimexpr` and `\glueexpr` (overflow makes the whole expression 0). Each
/// probe sets `\r` to what `pdftex -ini -etex` writes.
const ARITHMETIC: &[(&str, &str)] = &[
    ("\\count1=2147483647 \\advance\\count1 by 1 \\edef\\r{\\the\\count1}", "-2147483648"),
    ("\\count1=-2147483647 \\advance\\count1 by -2 \\edef\\r{\\the\\count1}", "2147483647"),
    ("\\dimen1=16383.99999pt \\advance\\dimen1 by\\dimen1 \\edef\\r{\\the\\dimen1}", "32767.99997pt"),
    (
        "\\dimen1=16383.99999pt \\advance\\dimen1\\dimen1 \\advance\\dimen1\\dimen1 \\edef\\r{\\the\\dimen1}",
        "-16384.00005pt",
    ),
    ("\\count1=65536 \\multiply\\count1 by 32768 \\edef\\r{\\the\\count1}", "65536"),
    ("\\count1=-65536 \\multiply\\count1 by 32768 \\edef\\r{\\the\\count1}", "-65536"),
    ("\\count1=46341 \\multiply\\count1 46340 \\edef\\r{\\the\\count1}", "2147441940"),
    ("\\count1=-2147483647 \\advance\\count1 -1 \\multiply\\count1 1 \\edef\\r{\\the\\count1}", "-2147483648"),
    (
        "\\count1=-2147483647 \\advance\\count1 -1 \\count2=\\count1 \\count3=1 \\multiply\\count3\\count2 \\edef\\r{\\the\\count3}",
        "-2147483648",
    ),
    ("\\dimen1=8192pt \\multiply\\dimen1 2 \\edef\\r{\\the\\dimen1}", "8192.0pt"),
    ("\\dimen1=8191pt \\multiply\\dimen1 -2 \\edef\\r{\\the\\dimen1}", "-16382.0pt"),
    (
        "\\skip1=10000pt plus 1fil minus 2fill \\multiply\\skip1 2 \\edef\\r{\\the\\skip1}",
        "10000.0pt plus 1.0fil minus 2.0fill",
    ),
    (
        "\\skip1=100pt plus 1fil minus -3pt \\multiply\\skip1 -3 \\edef\\r{\\the\\skip1}",
        "-300.0pt plus -3.0fil minus 9.0pt",
    ),
    ("\\skip1=1pt plus 1fil \\multiply\\skip1 0 \\edef\\r{\\the\\skip1,\\the\\gluestretchorder\\skip1}", "0.0pt,0"),
    ("\\count1=-7 \\divide\\count1 2 \\edef\\r{\\the\\count1}", "-3"),
    ("\\count1=7 \\divide\\count1 -2 \\edef\\r{\\the\\count1}", "-3"),
    ("\\count1=5 \\divide\\count1 0 \\edef\\r{\\the\\count1}", "5"),
    ("\\count1=-2147483647 \\advance\\count1 -1 \\divide\\count1 -1 \\edef\\r{\\the\\count1}", "-2147483648"),
    ("\\count1=-2147483647 \\advance\\count1-1 \\divide\\count1 2 \\edef\\r{\\the\\count1}", "-1073741824"),
    ("\\count1=-2147483647 \\advance\\count1-1 \\divide\\count1 -2 \\edef\\r{\\the\\count1}", "-1073741824"),
    (
        "\\count1=-2147483647 \\advance\\count1-1 \\count2=\\count1 \\count3=7 \\multiply\\count3\\count2 \\edef\\r{\\the\\count3}",
        "-2147483648",
    ),
    ("\\count1=-2147483647 \\advance\\count1-1 \\count2=-\\count1 \\edef\\r{\\the\\count2}", "-2147483648"),
    ("\\dimen1=-1sp \\divide\\dimen1 2 \\edef\\r{\\the\\dimen1}", "0.0pt"),
    ("\\dimen1=-3sp \\divide\\dimen1 2 \\edef\\r{\\the\\dimen1}", "-0.00002pt"),
    ("\\dimen1=3pt \\divide\\dimen1 0 \\edef\\r{\\the\\dimen1}", "3.0pt"),
    (
        "\\skip1=10pt plus -7sp minus 3fil \\divide\\skip1 2 \\edef\\r{\\the\\skip1}",
        "5.0pt plus -0.00005pt minus 1.5fil",
    ),
    (
        "\\skip1=1pt plus 2fil \\advance\\skip1 by 3pt plus 4pt minus 1fill \\edef\\r{\\the\\skip1}",
        "4.0pt plus 2.0fil minus 1.0fill",
    ),
    (
        "\\skip1=1pt plus 2fil \\advance\\skip1 by 0pt plus -2fil \\edef\\r{\\the\\skip1,\\the\\gluestretchorder\\skip1}",
        "1.0pt,1",
    ),
    ("\\skip1=1pt plus 0fil \\advance\\skip1 by 0pt plus 2pt \\edef\\r{\\the\\skip1}", "1.0pt plus 2.0pt"),
    ("\\skip1=16383pt \\advance\\skip1 by 16383pt \\advance\\skip1\\skip1 \\edef\\r{\\the\\skip1}", "-4.0pt"),
    ("\\dimen1=16384pt \\edef\\r{\\the\\dimen1}", "16383.99998pt"),
    ("\\dimen1=-16384pt \\edef\\r{\\the\\dimen1}", "-16383.99998pt"),
    ("\\dimen1=16383.99999pt \\edef\\r{\\the\\dimen1}", "16383.99998pt"),
    ("\\dimen1=16383.999999pt \\edef\\r{\\the\\dimen1}", "16383.99998pt"),
    ("\\dimen1=0.00000762939453125pt \\edef\\r{\\number\\dimen1}", "1"),
    ("\\dimen1=0.0000076293945312pt \\edef\\r{\\number\\dimen1}", "0"),
    ("\\dimen1=-0.00002288818359375pt \\edef\\r{\\number\\dimen1}", "-2"),
    ("\\dimen1=0.000000000000000009999pt \\edef\\r{\\number\\dimen1}", "0"),
    (
        "\\dimen1=1in \\dimen2=1cm \\dimen3=1mm \\dimen4=1bp \\edef\\r{\\number\\dimen1,\\number\\dimen2,\\number\\dimen3,\\number\\dimen4}",
        "4736286,1864679,186467,65781",
    ),
    (
        "\\dimen1=1dd \\dimen2=1cc \\dimen3=1pc \\dimen4=1nd \\dimen5=1nc \\edef\\r{\\number\\dimen1,\\number\\dimen2,\\number\\dimen3,\\number\\dimen4,\\number\\dimen5}",
        "70124,841489,786432,69925,839105",
    ),
    (
        "\\dimen1=-1.5cm \\dimen2=0.3mm \\dimen3=226.7in \\dimen4=226.8in \\edef\\r{\\number\\dimen1,\\number\\dimen2,\\number\\dimen3,\\number\\dimen4}",
        "-2797019,55940,1073716184,1073741823",
    ),
    (
        "\\dimen1=600in \\dimen2=16383.5dd \\dimen3=1400cc \\edef\\r{\\number\\dimen1,\\number\\dimen2,\\number\\dimen3}",
        "1073741823,1073741823,1073741823",
    ),
    (
        "\\dimen1=1073741823sp \\dimen2=1073741824sp \\dimen3=-1.9sp \\edef\\r{\\number\\dimen1,\\number\\dimen2,\\number\\dimen3}",
        "1073741823,1073741823,-1",
    ),
    (
        "\\mag=3000 \\dimen1=10truept \\dimen2=1truein \\dimen3=7truesp \\dimen4=-1.3truecm \\edef\\r{\\number\\dimen1,\\number\\dimen2,\\number\\dimen3,\\number\\dimen4}",
        "218453,1578738,2,-808029",
    ),
    ("\\dimen1=3em \\dimen2=-2.5ex \\edef\\r{\\the\\dimen1,\\the\\dimen2}", "0.0pt,0.0pt"),
    ("\\dimen2=-1pt \\dimen1=20000\\dimen2 \\edef\\r{\\the\\dimen1}", "16383.99998pt"),
    ("\\dimen2=1pt \\dimen1=-20000\\dimen2 \\edef\\r{\\the\\dimen1}", "-16383.99998pt"),
    ("\\dimen2=3pt \\dimen1=-.5\\dimen2 \\edef\\r{\\the\\dimen1}", "-1.5pt"),
    ("\\dimen2=-3sp \\dimen1=.5\\dimen2 \\edef\\r{\\number\\dimen1}", "-1"),
    ("\\dimen2=1pt \\dimen1=16384\\dimen2 \\edef\\r{\\the\\dimen1}", "16383.99998pt"),
    ("\\dimen2=1pt \\dimen1=16383.99999\\dimen2 \\edef\\r{\\number\\dimen1}", "1073741823"),
    ("\\count2=-7 \\dimen1=\\count2 sp \\dimen2=-\\count2 pt \\edef\\r{\\number\\dimen1,\\the\\dimen2}", "-7,7.0pt"),
    ("\\count2=-7 \\skip1=-\\count2 pt plus -\\count2 fil \\edef\\r{\\the\\skip1}", "7.0pt plus 7.0fil"),
    (
        "\\skip2=1pt plus 2fil \\dimen1=-\\skip2 \\count1=-\\skip2 \\edef\\r{\\the\\dimen1,\\the\\count1}",
        "-1.0pt,-65536",
    ),
    ("\\skip1=1pt plus 16384fil \\edef\\r{\\the\\skip1}", "1.0pt plus 16383.99998fil"),
    ("\\skip1=1pt plus 1fillll minus 2fIlL \\edef\\r{\\the\\skip1}", "1.0pt plus 1.0filll minus 2.0fill"),
    (
        "\\edef\\r{\\the\\numexpr 7/2\\relax,\\the\\numexpr -7/2\\relax,\\the\\numexpr 7/-2\\relax,\\the\\numexpr 5/2\\relax,\\the\\numexpr -5/2\\relax}",
        "4,-4,-4,3,-3",
    ),
    (
        "\\edef\\r{\\the\\numexpr 2147483647+1\\relax,\\the\\numexpr -2147483647-1\\relax,\\the\\numexpr 2147483647-1+1\\relax}",
        "0,0,2147483647",
    ),
    (
        "\\edef\\r{\\the\\numexpr 7*11/3\\relax,\\the\\numexpr 2147483647*2/2\\relax,\\the\\numexpr (7)/0\\relax,\\the\\numexpr 3*(4-5)/-2\\relax}",
        "26,2147483647,0,2",
    ),
    (
        "\\edef\\r{\\the\\numexpr 65536*32768\\relax,\\the\\numexpr 65536*32768/2\\relax,\\the\\numexpr -65536*32767\\relax,\\the\\numexpr 5*-3/2\\relax}",
        "0,1073741824,-2147418112,-8",
    ),
    (
        "\\edef\\r{\\the\\numexpr 1+(2*3\\relax,\\the\\numexpr (1+2)*(3+4)/5\\relax,\\the\\numexpr 10/4*4\\relax,\\the\\numexpr -9/4/2\\relax}",
        "7,4,12,-1",
    ),
    (
        "\\edef\\r{\\the\\dimexpr 1pt*3/4\\relax,\\the\\dimexpr 1sp*3/2\\relax,\\the\\dimexpr -1sp/2\\relax,\\the\\dimexpr 16383pt+2pt\\relax}",
        "0.75pt,0.00003pt,-0.00002pt,0.0pt",
    ),
    (
        "\\edef\\r{\\the\\dimexpr 1pt*16384\\relax,\\the\\dimexpr 8192pt*2/2\\relax,\\the\\dimexpr 3sp*-1/2\\relax,\\the\\dimexpr 1pt/3*3\\relax}",
        "0.0pt,8192.0pt,-0.00003pt,0.99998pt",
    ),
    (
        "\\edef\\r{\\the\\glueexpr 1pt plus 2fil - 3pt plus 1fill\\relax,\\the\\glueexpr 1pt plus 1fil*3/2\\relax}",
        "-2.0pt plus 1.0fill,1.5pt plus 1.5fil",
    ),
    (
        "\\edef\\r{\\the\\glueexpr 0pt plus 1fil - 0pt plus 1fil\\relax,\\the\\gluestretchorder\\glueexpr 0pt plus 1fil - 0pt plus 1fil\\relax}",
        "0.0pt,0",
    ),
    (
        "\\edef\\r{\\the\\glueexpr 1pt minus 2pt*-1\\relax,\\the\\glueexpr 10pt plus 3sp/2\\relax,\\the\\glueexpr 16383pt plus 1pt*2\\relax}",
        "-1.0pt minus -2.0pt,5.0pt plus 0.00003pt,0.0pt",
    ),
    (
        "\\edef\\r{\\the\\gluestretchorder\\glueexpr 0pt plus 0fil\\relax,\\the\\gluestretchorder\\glueexpr 0pt plus 0fil+0pt\\relax}",
        "1,0",
    ),
    ("\\edef\\r{\\ifodd-3 T\\else F\\fi\\ifodd 0 T\\else F\\fi\\ifodd-2147483647 T\\else F\\fi}", "TFT"),
    (
        "\\edef\\r{\\ifcase -1 a\\or b\\else c\\fi\\ifcase 2 a\\or b\\else c\\fi\\ifcase 1 a\\or b\\else c\\fi\\ifcase 5 a\\or b\\fi.}",
        "ccb.",
    ),
];

#[test]
fn arithmetic_is_texs_at_every_edge() {
    let mut wrong = Vec::new();
    for (probe, expected) in ARITHMETIC {
        let source = format!("{PRELUDE}{probe}\\immediate\\write-1{{R:\\r}}\n");
        // Negating -2^31 overflows in pdftex's C, which compilers resolve differently
        // (clang on macOS: 1073741824 for -2^31/2).
        if let Some(real) = pdftex_result(&source).filter(|_| !probe.contains("-2147483647 \\advance\\count1")) {
            assert_eq!(real, *expected, "pdftex: {probe}");
        }
        let analysis = run(&source, None, Some(Engine::PdfTeX));
        let got = body(&analysis, "r");
        if got != *expected {
            wrong.push(format!("{probe}\n  satex {got}, TeX {expected}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// tex.web § 433 (`scan_four_bit_int`): `\openin`, `\closein` and `\ifeof`
/// take a stream number in 0..15, and "Bad number" names stream 0 instead.
#[test]
fn a_stream_number_outside_the_four_bit_range_names_stream_zero() {
    // pdftex -ini -etex: `[A:EOFFALSE] [B:EOFFALSE] [C:EOFTRUE]`.
    let dir = crate::support::tmp_root().join(format!("satex-fourbit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("probe.tex"), "hello\n").unwrap();
    let main = dir.join("main.tex");
    let source = format!(
        "{PRELUDE}\\openin0=probe \\ifeof99 \\def\\a{{}}\\fi\\ifeof0 \\def\\b{{}}\\fi\
\\closein99 \\ifeof0 \\def\\c{{}}\\fi\n"
    );
    std::fs::write(&main, &source).unwrap();
    let analysis = run(&source, Some(&main), Some(Engine::PdfTeX));
    assert!(crate::support::undefined(&analysis, "a"), "\\ifeof99 asks about stream 0, which is open");
    assert!(crate::support::undefined(&analysis, "b"), "stream 0 is open");
    assert!(defined(&analysis, "c"), "\\closein99 closed stream 0");
}

/// tex.web § 509 (`if_case_code`): while `\ifcase` skips to its arm, a `\fi`
/// of a conditional the number scan left open pops that one, and the skip
/// goes on rather than ending the `\ifcase`. expl3's `\__fp_sanitize:Nw`
/// depends on it: without it, `\fp_set:Nn \l_tmpa_fp {0}` parses as a normal
/// number, not `\c_zero_fp`.
#[test]
fn an_ifcase_pops_the_conditionals_its_number_scan_left_open() {
    // pdftex -ini -etex: `R:three`.
    let probe = concat!(
        r"\ifcase\ifnum1>2 1\else\ifnum1>2 2\else\ifx AA3 \fi\fi\fi0 ",
        r"\def\r{zero}\or\def\r{one}\or\def\r{two}\or\def\r{three}\else\def\r{other}\fi",
    );
    let source = format!("{PRELUDE}{probe}\\immediate\\write-1{{R:\\r}}\n");
    if let Some(real) = pdftex_result_in("ifcase", &source) {
        assert_eq!(real, "three", "pdftex");
    }
    let analysis = run(&source, None, Some(Engine::PdfTeX));
    assert_eq!(body(&analysis, "r"), "three");
}

/// The Unicode engines read `^^^^0041` and `^^^^^^01f600` as one character, an
/// extension of tex.web § 352. pdfTeX does not.
#[test]
fn unicode_engines_read_long_caret_notation() {
    let source = format!("{PRELUDE}\\edef\\R{{\\number`^^^^0041 ,\\number`^^^^^^01f600 ,\\string\\a^^^^0062c}}\n");
    for engine in [Engine::XeTeX, Engine::LuaTeX] {
        assert_eq!(body(&run(&source, None, Some(engine)), "R"), "65,128512,\\abc", "{engine:?}");
    }
    let source = format!("{PRELUDE}\\edef\\R{{\\number`^^^^41 }}\n");
    assert_eq!(body(&run(&source, None, Some(Engine::PdfTeX)), "R"), "30^41 ");
}

/// `px` is `\pdfpxdimen` in pdfTeX and `\pxdimen` in LuaTeX, which also have
/// `nd` and `nc`. XeTeX has none of the three and reads points after an error
/// (tex.web § 459).
#[test]
fn units_are_those_of_the_engine() {
    let source = format!(
        "{PRELUDE}\\dimen0=2px\\edef\\x{{\\the\\dimen0}}\\dimen0=2nd\\edef\\y{{\\the\\dimen0}}\\dimen0=2nc\\edef\\z{{\\the\\dimen0}}\n"
    );
    for (engine, expected, wrong) in [
        (Engine::PdfTeX, ["2.0075pt", "2.13394pt", "25.60747pt"], 0),
        (Engine::XeTeX, ["2.0pt", "2.0pt", "2.0pt"], 3),
        (Engine::LuaTeX, ["2.00748pt", "2.13394pt", "25.60747pt"], 0),
    ] {
        let analysis = run(&source, None, Some(engine));
        assert_eq!(["x", "y", "z"].map(|name| body(&analysis, name)), expected, "{engine:?}");
        assert_eq!(
            analysis.facts.diagnostics.iter().filter(|d| d.code == Code::IllegalUnit).count(),
            wrong,
            "{engine:?}"
        );
    }
}

/// A job name with a space is quoted in `\jobname`, but not by LuaTeX itself.
#[test]
fn luatex_leaves_the_job_name_unquoted() {
    let source = format!("{PRELUDE}\\edef\\R{{\\jobname}}\n");
    for (engine, expected) in [(Engine::PdfTeX, "\"a b\""), (Engine::XeTeX, "\"a b\""), (Engine::LuaTeX, "a b")] {
        assert_eq!(
            body(&run(&source, Some(std::path::Path::new("a b.tex")), Some(engine)), "R"),
            expected,
            "{engine:?}"
        );
    }
}

/// A format is what the installation's file for the engine makes (`fmtutil.cnf`), not `plain.tex` or `latex.ltx` alone:
/// pdftexconfig.tex sets the page and PDF 1.7, etex.src loads the languages, and xetex and luatex read the codes of
/// Unicode's letters. The kernel's file read by itself left INITEX's values, all of them wrong and exact.
/// Expected: what TeX Live 2026's own formats print.
#[test]
fn a_format_is_the_one_the_installation_makes() {
    use satex::plugins::Kernel;
    if !crate::support::installed() {
        return;
    }
    let pdf = r"\the\pdfminorversion,\the\pdfpagewidth,\the\pdfobjcompresslevel,\the\pdfhorigin,\the\pdfpkresolution";
    let codes = r#"\the\lccode"C9,\the\uccode"E9,\the\sfcode"C9"#;
    let names = r"\ifx\uselanguage\undefined U\else D\fi\ifx\eTeX\undefined U\else D\fi";
    for (engine, kernel, show, expected) in [
        (Engine::PdfTeX, Kernel::Plain, pdf, "7,597.50787pt,2,72.26999pt,600"),
        (Engine::PdfTeX, Kernel::Latex, pdf, "7,597.50787pt,2,72.26999pt,600"),
        (Engine::PdfTeX, Kernel::Plain, names, "DD"),
        (Engine::XeTeX, Kernel::Plain, codes, "233,201,999"),
        (Engine::XeTeX, Kernel::Plain, names, "DD"),
        (Engine::XeTeX, Kernel::Latex, r"\ifx\pdfmapfile\undefined U\else D\fi", "D"),
        (Engine::LuaTeX, Kernel::Plain, codes, "233,201,999"),
        // luatexconfig.tex takes the name away, and `tex.enableprimitives` gives it back
        (Engine::LuaTeX, Kernel::Plain, r"\the\pagewidth", "597.50787pt"),
        (Engine::LuaTeX, Kernel::Latex, r"\the\pagewidth,\the\outputmode", "597.50787pt,1"),
        // lualatexquotejobname.lua
        (Engine::LuaTeX, Kernel::Latex, r"\jobname", "\"a b\""),
    ] {
        let cfg =
            satex::project::config::Config { engine: Some(engine), kernel: Some(kernel), ..crate::support::config() };
        let source = format!("\\edef\\R{{{show}}}\n");
        let run = satex::analysis::machine::Machine::analyze(&source, Some(std::path::Path::new("a b.tex")), &cfg);
        assert_eq!(body(&run, "R"), expected, "{engine:?} {kernel:?} {show}");
    }
}

/// `\-` is a discretionary that breaks before the font's `\hyphenchar` (tex.web § 1117), so a paragraph of
/// such words still breaks into known lines: `\hyphenpenalty` prices the breaks where the font has the
/// character, `\exhyphenpenalty` where the pre-break text is empty (§ 869). satex used to drop the
/// paragraph's line list at every `\-`, which left `\prevgraf` and the box's height unknown, and its line
/// breaker took a discretionary priced 10000 as a breakpoint (`\exhyphenpenalty=10000` after `-`).
#[test]
fn explicit_hyphens_keep_the_paragraphs_lines() {
    // `pdftex -ini -etex`: `[lines|\ht0]`.
    // A penalty of 10000 makes the discretionary no breakpoint (§ 831).
    for (hyphenchar, penalty, ex, expected) in [
        ("45", "0", "0", "4|40.30554pt"),
        ("45", "10000", "0", "1|4.30554pt"),
        // no pre-break text, so `\exhyphenpenalty` applies
        ("-1", "10000", "0", "4|40.30554pt"),
        ("-1", "0", "10000", "1|4.30554pt"),
        // a character cmr10 lacks is no node (§ 582)
        ("200", "10000", "0", "4|40.30554pt"),
    ] {
        let source = format!(
            "{PRELUDE}\\font\\x=cmr10 \\x \\hyphenchar\\x={hyphenchar} \\hsize=60pt \\parindent=0pt \
\\parfillskip=0pt plus 1fil \\pretolerance=-1 \\tolerance=10000 \\hyphenpenalty={penalty} \\exhyphenpenalty={ex} \
\\rightskip=0pt plus 100pt \\baselineskip=12pt\n\
\\setbox0\\vbox{{aaa\\-aaa\\-aaa\\-aaa\\-aaa\\-aaa\\-aaa\\-aaa\\-aaa\\-aaa\\-aaa\\par\\xdef\\lines{{\\the\\prevgraf}}}}\
\\edef\\R{{\\lines|\\the\\ht0}}\n"
        );
        assert_eq!(
            body(&run(&source, None, Some(Engine::PdfTeX)), "R"),
            expected,
            "hyphenchar {hyphenchar}, penalties {penalty} {ex}"
        );
    }
}

/// `\vsplit` of a void register or of an hbox splits off nothing and leaves the register as it was; the
/// split marks are emptied first (tex.web § 977). The hbox is an error. satex made both registers unknown,
/// so every later `\ifvoid` of them forked.
#[test]
fn vsplit_of_no_vbox_leaves_the_register() {
    // `pdftex -ini -etex`: `[VV[]HV]` and "! \vsplit needs a \vbox."
    let source = format!(
        "{PRELUDE}\\setbox3\\vbox{{\\mark{{m}}\\hrule height 5pt\\penalty-10000\\mark{{n}}\\hrule}}\\setbox4\\vsplit3 to 10pt\n\
\\setbox1\\vsplit0 to 10pt \\xdef\\R{{\\ifvoid0 V\\fi\\ifvoid1 V\\fi[\\splitfirstmark]}}\n\
\\setbox0\\hbox{{}}\\setbox1\\vsplit0 to 10pt \\xdef\\R{{\\R\\ifhbox0 H\\fi\\ifvoid1 V\\fi}}\n"
    );
    let analysis = run(&source, None, Some(Engine::PdfTeX));
    assert_eq!(body(&analysis, "R"), "VV[]HV");
    assert_eq!(analysis.facts.diagnostics.iter().filter(|d| d.code == Code::MisusedCommand).count(), 1);
}

/// tex.web's `mlist_to_hlist` reads `\nulldelimiterspace`, `\delimiterfactor`, the muskips and their kin
/// when the formula ends (§§ 719-767), not where the atom stands. plain's `\big` sets
/// `\nulldelimiterspace` after its `\right.`: satex had read the old value and gave the box a width
/// TeX never does. A formula whose parameters change after it read them has an unknown size;
/// one that sets them first keeps its exact size.
#[test]
fn a_formula_reads_its_parameters_at_its_end() {
    let fonts = "\\catcode`\\$=3 \\font\\x=cmr10 \\textfont0=\\x \\scriptfont0=\\x \\scriptscriptfont0=\\x \
\\font\\i=cmmi10 \\textfont1=\\i \\scriptfont1=\\i \\scriptscriptfont1=\\i \\font\\s=cmsy10 \\textfont2=\\s \
\\scriptfont2=\\s \\scriptscriptfont2=\\s \\font\\e=cmex10 \\textfont3=\\e \\scriptfont3=\\e \\scriptscriptfont3=\\e \
\\mathcode`x=\"7178 \\mathcode`==\"303D \\mathcode`(=\"4028 \\delcode`(=\"028300 \\nulldelimiterspace=1.2pt \
\\thickmuskip=5mu plus 5mu \\delimiterfactor=901 \\delimitershortfall=5pt\n";
    // `pdftex -ini -etex`: `\wd0`, and whether satex must know it.
    for (formula, width, exact) in [
        ("\\left(x\\right.\\nulldelimiterspace=0pt", "9.60417pt", false),
        ("{\\nulldelimiterspace=0pt\\left(x\\right.}", "10.80417pt", false),
        ("x=x\\thickmuskip=0mu", "19.20834pt", false),
        ("\\nulldelimiterspace=0pt\\left(x\\right.", "9.60417pt", true),
        ("x=x", "24.76376pt", true),
    ] {
        let source = format!(
            "{PRELUDE}{fonts}\\setbox0\\hbox{{${formula}$}}\\edef\\R{{\\the\\wd0}}\\ifdim\\wd0={width}\\def\\good{{}}\\fi\n"
        );
        let analysis = run(&source, None, Some(Engine::PdfTeX));
        assert!(!crate::support::undefined(&analysis, "good"), "{formula}: TeX's width is ruled out");
        if exact {
            assert_eq!(body(&analysis, "R"), width, "{formula}");
        }
    }
}

/// Two characters of one family side by side in a formula are text to TeX. `make_ord`
/// (tex.web §§ 752-753) runs the font's ligature and kerning program on them, so `$fi$` in a roman
/// family is the fi ligature (5.55557pt in cmr10, where `if` is 6.61115pt) and `ffi` is one glyph.
/// Bug pinned: satex followed the kern and gave the formula's size up at a ligature. url.sty sets
/// a URL as a formula, so every `\url` or `\email` with "fi", "ff" or "fl" in a font with ligatures
/// was a box of unknown width: acmart sets them in libertine, and its title page with `\email{fi}`
/// forked 475 times and used up `limits.line_steps` (4 forks with `\email{if}`).
#[test]
fn letters_of_one_family_form_their_ligature_in_math() {
    let fonts = "\\catcode`\\$=3 \\catcode`\\^=7 \\font\\x=cmr10 \\textfont0=\\x \\scriptfont0=\\x \\scriptscriptfont0=\\x \
\\font\\i=cmmi10 \\textfont1=\\i \\scriptfont1=\\i \\scriptscriptfont1=\\i \\font\\s=cmsy10 \\textfont2=\\s \
\\scriptfont2=\\s \\scriptscriptfont2=\\s \\font\\e=cmex10 \\textfont3=\\e \\scriptfont3=\\e \\scriptscriptfont3=\\e \
\\mathcode`f=\"0066 \\mathcode`i=\"0069 \\mathcode`l=\"006C \\mathcode`A=\"0041 \\mathcode`V=\"0056\n";
    // plain `pdftex` with `\fam0`: `\wd0`.
    for (formula, width) in [
        ("fi", "5.55557pt"),
        ("if", "6.61115pt"),
        ("ffi", "8.33336pt"),
        ("fl", "5.55557pt"),
        ("AV", "14.02777pt"),
        // § 752 looks at the next node only: a penalty between two letters ends their text
        ("A\\penalty0 V", "15.1389pt"),
        ("f\\penalty0 i", "6.61115pt"),
    ] {
        let source = format!("{PRELUDE}{fonts}\\setbox0\\hbox{{${formula}$}}\\edef\\R{{\\the\\wd0}}\n");
        let analysis = run(&source, None, Some(Engine::PdfTeX));
        assert_eq!(body(&analysis, "R"), width, "{formula}");
    }
}

/// Relational numbers: a value is a linear form over unknowns that are one value each, so `x - x` is 0
/// (challenge r6), where intervals keep both arms of every test. Where TeX's arithmetic rounds, wraps
/// or overflows, or a draw is new, both arms stay. pdftex over 200 draws: `1` arms always, `?` arms both.
#[test]
fn a_value_minus_itself_is_zero() {
    let source = format!(
        "{PRELUDE}\\dimen0=\\pdfuniformdeviate 1000 sp \\dimen2=-\\dimen0 \\advance\\dimen2\\dimen0
\\ifdim\\dimen2=0pt \\def\\rsixyes{{}}\\else\\def\\rsixno{{}}\\fi
\\count1=\\pdfuniformdeviate 100 \\count2=\\count1 \\multiply\\count2 3 \\advance\\count2 -\\count1
\\ifnum\\count2=\\numexpr2*\\count1\\relax \\def\\linyes{{}}\\else\\def\\linno{{}}\\fi
\\ifdim\\dimexpr\\dimen0*3-\\dimen0-\\dimen0\\relax=\\dimen0 \\def\\expryes{{}}\\else\\def\\exprno{{}}\\fi
\\count2=\\count1 \\divide\\count2 2 \\multiply\\count2 2 \\ifnum\\count2=\\count1 \\def\\divyes{{}}\\else\\def\\divno{{}}\\fi
\\ifdim\\dimexpr\\dimen0/2*2\\relax=\\dimen0 \\def\\roundyes{{}}\\else\\def\\roundno{{}}\\fi
\\count2=\\count1 \\count1=\\pdfuniformdeviate 100\\relax \\ifnum\\count1=\\count2 \\def\\drawyes{{}}\\else\\def\\drawno{{}}\\fi
\\count3=\\pdfuniformdeviate 100\\relax \\ifnum\\count1<50 \\count2=\\count1 \\else\\count2=\\count3 \\fi
\\ifnum\\count2=\\count1 \\def\\joinyes{{}}\\else\\def\\joinno{{}}\\fi
\\ifnum\\count1<50 \\count2=\\count1 \\else\\count2=\\count1 \\fi \\ifnum\\count2=\\count1 \\def\\sameyes{{}}\\else\\def\\sameno{{}}\\fi
\\advance\\count1 1 \\count2=\\count1 \\multiply\\count2 1000000000 \\divide\\count2 1000000000
\\ifnum\\count2=\\count1 \\def\\ovfyes{{}}\\else\\def\\ovfno{{}}\\fi
"
    );
    let analysis = run(&source, None, Some(Engine::PdfTeX));
    let arms = |name: &str| {
        let p = |arm: &str| crate::support::presence(&analysis, &format!("{name}{arm}"));
        format!("{}{}", p("yes"), p("no"))
    };
    let got: Vec<String> =
        ["rsix", "lin", "expr", "div", "round", "draw", "join", "same", "ovf"].iter().map(|n| arms(n)).collect();
    assert_eq!(got, ["10", "10", "10", "??", "??", "??", "??", "10", "??"]);
}

/// tex.web § 1038: the right boundary character only meets a word's last character where the word
/// ends at a space, a box edge or the like. A character the font lacks is looked ahead like any
/// character (§ 1036 drops it after the lookahead), so the word before it ends without the boundary.
/// The font `kb` has `A` kerned by 1em against its boundary character and no `B`; `pdftex -ini`:
/// `\wd0` is 20pt for `A` and for `AC`, and 10pt for `A\char66` (no boundary kern).
#[test]
fn a_missing_character_ends_the_word_before_it_without_the_boundary() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-missing-boundary"));
    // `pltotf kb.pl kb.tfm` made it: small TeX installations have no pltotf.
    std::fs::write(dir.join("kb.tfm"), include_bytes!("../fixtures/fonts/kb.tfm")).expect("the font");
    for (word, width) in [("A", "20.0pt"), ("AC", "20.0pt"), ("A\\char66", "10.0pt"), ("A\\char66 C", "20.0pt")] {
        let source = format!("{PRELUDE}\\font\\f=kb \\f\\setbox0\\hbox{{{word}}}\\edef\\R{{\\the\\wd0}}\n");
        let path = dir.join("doc.tex");
        std::fs::write(&path, &source).expect("the source");
        let analysis = run(&source, Some(&path), Some(Engine::PdfTeX));
        assert_eq!(body(&analysis, "R"), width, "{word}");
    }
}

/// Every error `pdftex -ini -etex` raises for `source`, as (line, message without its full stop). `None` without pdftex.
fn pdftex_errors(tag: &str, source: &str) -> Option<Vec<(u32, String)>> {
    pdftex_result_in(tag, source);
    let dir = crate::support::tmp_root().join(format!("satex-{tag}-{}", std::process::id()));
    let log = String::from_utf8_lossy(&std::fs::read(dir.join("a.log")).ok()?).into_owned();
    let mut out = Vec::new();
    let mut said = None;
    for line in log.lines() {
        if let Some(message) = line.strip_prefix("! ") {
            said = Some(message.trim_end_matches('.').to_string());
        } else if let Some(at) = line.strip_prefix("l.").and_then(|l| l.split(' ').next()?.parse().ok()) {
            out.extend(said.take().map(|message| (at, message)));
        }
    }
    Some(out)
}

/// Every error satex says for sure `source` raises, as [`pdftex_errors`], and those it may raise.
fn satex_errors(source: &str) -> [Vec<(u32, String)>; 2] {
    let cfg = Config { engine: Some(Engine::PdfTeX), kernel: Some(Kernel::None), ..crate::support::config() };
    let analysis = Machine::analyze(source, None, &cfg);
    let messages = analysis.facts.occurrences.iter().filter(|o| o.kind == satex::engine::builtins::OccKind::Message);
    [true, false].map(|sure| {
        let of = messages.clone().filter(|o| o.certain == sure);
        let mut found: Vec<_> = of.map(|o| (o.span.line, o.key.trim_end_matches('.').to_string())).collect();
        found.sort();
        found
    })
}

/// An assignment TeX refuses, or takes with an error, stops a build, so satex must say it in TeX's words.
/// Bugs pinned: `\advance` on a `\chardef` changed the constant. Mixed glue units, an overflow of `\multiply` on glue,
/// and `1fillll` were taken silently (tex.web §§ 408, 454, 1237, 1240).
#[test]
fn a_refused_assignment_raises_what_pdftex_raises() {
    let lines = [
        r"\chardef\q=200 \advance\q by 1",
        r"\mathchardef\m=5 \divide\m by 1",
        r"\advance\relax by 1",
        r"\advance x by 1",
        r"\advance\lastpenalty by 1",
        r"\toks0={a}\advance\toks0 by 1",
        r"\advance\tolerance by 1 \advance\count1 by 1 \advance\hsize by 1pt \advance\parskip by 1pt",
        r"\advance\prevgraf by 1",
        r"\let\p=\pagegoal \advance\p by 1pt",
        r"\multiply\deadcycles by 2",
        r"\advance\spacefactor by 1",
        r"\skip1=2pt \muskip1=3mu",
        r"\skip2=\muskip1",
        r"\muskip2=\skip1",
        r"\advance\muskip1 by \skip1",
        r"\dimen1=\muskip1",
        r"\count1=\muskip1",
        r"\muskip1=2\dimen1",
        r"\dimen1=2\muskip1",
        r"\muskip1=2\count1",
        r"\muskip1=1mu plus 2\muskip2 minus 1fil \skip1=1pt plus 1filll",
        r"\skip0=16000pt \multiply\skip0 by 2",
        r"\skip1=1pt plus 16000pt \multiply\skip1 by 2",
        r"\muskip0=16000mu \multiply\muskip0 by 2",
        r"\skip2=1pt \divide\skip2 by 0",
        r"\skip1=1pt plus -1fillll",
        r"\skip1=1pt plus 1filllll",
        r"\setbox0\vbox{\halign{#\cr a}}",
    ];
    let source = format!("{PRELUDE}\n{}\n", lines.join("\n"));
    let [sure, _] = satex_errors(&source);
    let Some(mut real) = pdftex_errors("refused", &source) else { return };
    real.retain(|(_, message)| !message.contains("not loadable"));
    real.sort();
    assert!(real.len() >= 20, "{real:?}");
    assert_eq!(sure, real);
}

/// Whether an atom has a script already, and whether it is an operator, is a fact of the list, not of its size.
/// Bug pinned: both were read off the followed size, so after `\mathclose{)}`, a box or a style, or in a display behind a
/// line of unknown width, `^2^3` was no error and `\limits` was never one (tex.web §§ 1159, 1176-1177).
#[test]
fn a_formulas_errors_do_not_wait_for_its_size() {
    let fonts: String = (0..4)
        .flat_map(|f| {
            ["textfont", "scriptfont", "scriptscriptfont"].map(|s| format!("\\{s}{f}=\\{}", ["r", "r", "s", "e"][f]))
        })
        .collect();
    let set_up = format!(
        "\\catcode`\\$=3 \\catcode`\\_=8 \\font\\r=cmr10 \\font\\s=cmsy10 \\font\\e=cmex10 {fonts} \\mathchardef\\sum=\"1350 \\mathchardef\\plus=\"202B \
         \\chardef\\c=65 \\mathcode`\\!=\"8000 {{\\catcode`\\!=13 \\global\\def!{{^2}}}} \\let\\bgroup={{"
    );
    let lines = [
        r"$\mathclose{)}^2^3$",
        r"$\mathclose{)}_2_3$",
        r"$\mathopen(a^2!$",
        r"$\left(a\right)^2^3$",
        r"$\hbox{a}^2\hbox{b}^3{}^4$",
        r"$\hbox{a}^2\mkern1mu^3$",
        r"$\hbox{a}^2\begingroup^3\endgroup$",
        r"$\radical1 {a}^2_1^2$",
        r"$\overline{a}^\bgroup1}^3$",
        r"$\mathchoice{a}{b}{c}{d}^2^3$",
        r"$\vcenter{\hbox{a}}^2\nonscript\relax^3$",
        r"$\mathaccent19 a^2^3$",
        r"$\hbox{a}^2\count1=1\relax\unskip^3$",
        r"$\hbox{a}^2\c^3$",
        r"$\hbox{a}^{b^2^3}^2$",
        r"$\hbox{a}\mathclose{b^2^3}^2$",
        r"$\mathclose\relax a^2^3$",
        r"$\hskip\pdfelapsedtime sp a^2^3$",
        r"\hskip\pdfelapsedtime sp $$a^2^3$$",
        r"$a\limits$",
        r"$\limits$",
        r"$\sum\limits_a\nolimits^b$",
        r"$\sum\displaylimits\plus\displaylimits$",
        r"$\mathop{a}\limits^b\limits$",
        r"$\mathop{a\limits}\limits$",
        r"$\sum a\nolimits$",
        r"$\sum\hskip1pt\limits$",
        r"$\sum^2^3\limits$",
    ];
    let source = format!("{PRELUDE}{set_up}\n{}\n", lines.join("\n"));
    let [sure, may] = satex_errors(&source);
    let Some(mut real) = pdftex_errors("noads", &source) else { return };
    real.retain(|(_, message)| !message.contains("not loadable"));
    real.sort();
    assert!(real.len() >= 20, "{real:?}");
    assert_eq!(sure, real);
    assert!(may.is_empty(), "{may:?}");
}

/// TeX reads the `}` it puts in and takes back the one it drops, and a cell ends only where its braces match
/// (tex.web §§ 1064, 1069, 1127).
/// Bug pinned: neither counted, so the cell's `\cr` got a brace TeX does not put there, or none where it does.
#[test]
fn a_brace_tex_puts_in_or_drops_counts_in_a_cell() {
    let lines = [
        r"\setbox0\vbox{\halign{${#}$\cr a\right.\cr b\cr}}",
        r"\setbox0\vbox{\halign{$#$\cr{a\right.\cr b\cr}}",
        r"\setbox0\vbox{\halign{#\cr\begingroup a}b\endgroup\cr c\cr}}",
        r"\setbox0\vbox{\halign{#&#\cr{\begingroup a}\endgroup}&b\cr}}",
    ];
    let set_up = r"\catcode`\$=3 \catcode`\&=4 \catcode`\#=6 \nulldelimiterspace=0pt";
    let source = format!("{PRELUDE}{set_up}\n{}\n", lines.join("\n"));
    // satex also says what the closer stands before
    let texs = |errors: Vec<(u32, String)>| -> Vec<(u32, String)> {
        let plain = |m: String| m.split(" before ").next().unwrap_or_default().replace("\\right.", "\\right");
        errors.into_iter().map(|(line, message)| (line, plain(message))).collect()
    };
    let [sure, may] = satex_errors(&source).map(texs);
    let Some(real) = pdftex_errors("cell-braces", &source) else { return };
    let mut real = texs(real);
    real.retain(|(_, message)| !message.contains("Insufficient"));
    real.sort();
    assert!(real.len() >= 6, "{real:?}");
    assert_eq!(sure, real);
    assert!(may.is_empty(), "{may:?}");
}

/// A random number that may be out of range may stop the build, as one that surely is does.
/// Bug pinned: only a known number was checked, and the run said the document was clean.
#[test]
fn a_number_that_may_be_out_of_range_may_raise_an_error() {
    let source = |top: u32| {
        format!(
            "{PRELUDE}\n\\count1=\\pdfuniformdeviate {top} \\relax\n\\dimen0=\\count1 pt\n\\chardef\\a=\\count1\n\
             \\catcode`\\@=\\count1\n\\skip0=1pt plus \\count1 pt\n"
        )
    };
    let first = 3 + PRELUDE.matches('\n').count() as u32;
    let [sure, may] = satex_errors(&source(20_000));
    assert!(sure.is_empty(), "{sure:?}");
    let lines: Vec<u32> = may.iter().map(|m| m.0).collect();
    assert_eq!(lines, [first, first + 1, first + 2, first + 3], "{may:?}");
    // Each of these takes every number up to 15.
    assert_eq!(satex_errors(&source(16)), [Vec::new(), Vec::new()]);
    // Every one of these numbers is out of range, whichever it is.
    let below = "\\count1=\\pdfuniformdeviate5 \\advance\\count1-9\n\\catcode`\\@=\\count1\n\\count\\count1=1\n";
    let [sure, may] = satex_errors(&format!("{PRELUDE}\n{below}"));
    assert_eq!(sure.iter().map(|m| m.0).collect::<Vec<_>>(), [first, first + 1], "{sure:?}");
    assert!(may.is_empty(), "{may:?}");
}
