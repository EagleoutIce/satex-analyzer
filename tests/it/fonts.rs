//! Font primitives against the engines: each expected value is what
//! `pdftex -ini`, `xetex -ini` answered for the same input (TeX Live 2026).

use crate::support::installed;
use satex::analysis::machine::Machine;
use satex::project::config::{Config, Engine, Load, Texmf};

fn out_in(engine: Engine, source: &str) -> String {
    let cfg = Config {
        engine: Some(engine),
        load: Load { packages: false, classes: false, inputs: false, format: false, ..Default::default() },
        texmf: Texmf { kpsewhich: false, ..Default::default() },
        ..crate::support::config()
    };
    // Without a format the catcodes are INITEX's (tex.web § 232).
    let source = format!("\\catcode`\\{{=1 \\catcode`\\}}=2 \\catcode`\\#=6 \\catcode`\\^=7 {source}");
    let analysis = Machine::analyze(&source, None, &cfg);
    analysis
        .facts
        .defs
        .iter()
        .rev()
        .find(|d| analysis.interner.name(d.name) == "out")
        .and_then(|d| d.mac.as_ref())
        .map(|m| satex::engine::tex::detokenize(&m.replacement_text, &analysis.interner))
        .unwrap_or_default()
}

#[test]
fn fonts_are_shared_by_name_and_size() {
    if !installed() {
        return;
    }
    // pdftex: `YY|cmr10 at 10.00002pt|cmr10`
    assert_eq!(
        out_in(
            Engine::PdfTeX,
            r"\font\w=cmr10 \font\v=cmr10 scaled 1000 \font\u=cmr10 at 10pt \font\z=cmr10 at 10.00001pt
              \edef\out{\ifx\w\v Y\fi\ifx\w\u Y\fi\ifx\w\z Y\fi|\fontname\z|\fontname\u}"
        ),
        "YY|cmr10 at 10.00002pt|cmr10"
    );
}

#[test]
fn a_missing_font_is_the_null_font() {
    if !installed() {
        return;
    }
    // pdftex: `select font nullfont`
    assert_eq!(out_in(Engine::PdfTeX, r"\font\w=nonexistentfont \edef\out{\meaning\w}"), "select font nullfont");
}

#[test]
fn the_space_after_a_font_name_is_consumed() {
    if !installed() {
        return;
    }
    // pdftex: `select font cmr10`, the space not typeset.
    assert_eq!(out_in(Engine::PdfTeX, r"\font\w=cmr10 \edef\out{\meaning\w}"), "select font cmr10");
}

#[test]
fn xetex_queries_of_a_tfm_font_read_no_further() {
    if !installed() {
        return;
    }
    // xetex: `0,0,127|0,01,-11,-11 1|065,0.0pt1 65|-1"wght"|1|0,1,0`
    assert_eq!(
        out_in(
            Engine::XeTeX,
            r#"\font\w=cmr10 \w \edef\out{\the\XeTeXfonttype\w,\the\XeTeXfirstfontchar\w,\the\XeTeXlastfontchar\w|\the\XeTeXcountglyphs\w,\the\XeTeXvariation\w 1,\the\XeTeXfeaturecode\w 1,\the\XeTeXselectorcode\w 1 1|\the\XeTeXcharglyph65,\the\XeTeXglyphbounds1 65|\the\XeTeXfindvariationbyname\w "wght"|\XeTeXvariationname\w 1|\the\XeTeXfonttype\nullfont,\the\XeTeXfirstfontchar\nullfont,\the\XeTeXlastfontchar\nullfont}"#
        ),
        r#"0,0,127|0,01,-11,-11 1|065,0.0pt1 65|-1"wght"|1|0,1,0"#
    );
}

/// Intuition: XeTeX keeps a native font's margin codes per glyph and takes a glyph by number, by name (`/B`) or by its
/// character (`u65`; xetex.web `scan_glyph_number`). A TFM font's stay per character. Only a number was read, so
/// microtype gave a hundred "Missing number" and the run ended at `\begin{document}`.
#[test]
fn xetex_margin_codes_name_a_glyph() {
    if !installed() {
        return;
    }
    // xetex: `7,8,9,6,6,0,0,0`
    assert_eq!(
        out_in(
            Engine::XeTeX,
            r#"\font\f="[lmroman10-regular]" at 10pt \f \lpcode\f U47=7 \lpcode\f u65=8 \lpcode\f /B =9 \lpcode\f\XeTeXcharglyph67=6 \edef\out{\the\lpcode\f\XeTeXcharglyph47 ,\the\lpcode\f\XeTeXcharglyph65 ,\the\lpcode\f\XeTeXglyphindex"B" ,\the\lpcode\f u67 ,\the\lpcode\f /C ,\the\lpcode\f47 ,\the\lpcode\f70000 ,\the\rpcode\f u65 }"#
        ),
        "7,8,9,6,6,0,0,0"
    );
    let source = "\\documentclass{article}\n\\usepackage{microtype}\n\\begin{document}\nA word.\n\\end{document}\n";
    let cfg = Config { engine: Some(Engine::XeTeX), ..crate::support::config() };
    let analysis = Machine::analyze(source, None, &cfg);
    let raised: Vec<_> = satex::linter::lint(&analysis).into_iter().filter(|r| r["code"] == "raised-error").collect();
    assert!(raised.is_empty(), "{raised:?}");
    assert!(analysis.coverage().ended());
}

#[test]
fn xetex_string_utilities_and_characters() {
    // xetex: `-1ABY0.999997` (TeX Live 2025): the version is the installed
    // engine's, 0.999998 where there is none.
    let asked = satex::caches::programs::on_path(satex::project::config::Engine::XeTeX);
    let release = asked.map_or_else(|| "0.999998".into(), |r| format!("0{}", r.revision));
    assert_eq!(
        out_in(
            Engine::XeTeX,
            r"\edef\out{\strcmp{a}{b}\Uchar65\Ucharcat 66 11 \ifprimitive\relax Y\fi\the\XeTeXversion\XeTeXrevision}"
        ),
        format!("-1ABY{release}")
    );
}

#[test]
fn xetex_character_classes_and_their_tokens() {
    // xetex: `ab,3,0`
    assert_eq!(
        out_in(
            Engine::XeTeX,
            r"\XeTeXinterchartoks 1 2 {ab}\XeTeXcharclass`a=3 \edef\out{\the\XeTeXinterchartoks 1 2,\the\XeTeXcharclass`a,\the\XeTeXcharclass`b}"
        ),
        "ab,3,0"
    );
}

#[test]
fn an_installed_font_has_unknown_metrics() {
    if !installed() {
        return;
    }
    // xetex: `"[lmroman10-regular]",3,…`. Without `at` the size is the design
    // size, which satex does not read; its `GSUB` scripts are read.
    let out = out_in(
        Engine::XeTeX,
        r"\font\x=[lmroman10-regular] \edef\out{\fontname\x,\the\XeTeXOTcountscripts\x,\the\fontdimen6\x}",
    );
    assert!(out.starts_with(r#""[lmroman10-regular]",3,"#), "{out}");
    // The unknown `\fontdimen` prints as `⟨digits⟩.⟨digits⟩pt`.
    assert_eq!(out.matches("unknown").count(), 2, "{out}");
    assert!(out.ends_with("pt"), "{out}");
}

/// Intuition: XeTeX asks an OpenType font nothing of AAT, so it answers before it reads the operands, which stay in the
/// text (xetex: `Cannot use \XeTeXfeaturecode with ...; not an AAT font`). Pins: they were read as numbers and a name,
/// and the name took the `}` behind it along.
#[test]
fn an_aat_query_of_an_opentype_font_reads_no_operand() {
    if !installed() {
        return;
    }
    let out = out_in(
        Engine::XeTeX,
        r"\font\x=[lmroman10-regular] \edef\out{\the\XeTeXfindfeaturebyname\x 11,\the\XeTeXselectorcode\x 2 3,\XeTeXfeaturename\x 4,\the\XeTeXcountvariations\x}",
    );
    assert_eq!(out, "-111,-12 3,4,0");
}

/// Parameters, advances and cmap come from the OpenType tables
/// (xetex.web `load_native_font`), as in satex. `\meaning` needs the design
/// size, which satex does not read.
#[test]
fn a_native_font_is_measured_from_its_tables() {
    if !installed() {
        return;
    }
    let out = out_in(
        Engine::XeTeX,
        r#"\font\x="[lmroman10-italic]" at 12pt \edef\out{\the\fontdimen1\x,\the\fontdimen2\x,\the\fontdimen3\x,\the\fontdimen4\x,\the\fontdimen5\x,\the\fontdimen6\x,\the\fontdimen7\x,\the\fontdimen8\x|\the\fontcharwd\x`W,\the\fontcharwd\x"4E00|\iffontchar\x`W Y\else N\fi\iffontchar\x"4E00 Y\else N\fi|\the\XeTeXcountglyphs\x,\the\XeTeXfonttype\x,\the\XeTeXfirstfontchar\x,\the\XeTeXlastfontchar\x}"#,
    );
    assert_eq!(
        out,
        "0.25pt,4.296pt,2.148pt,1.43199pt,5.172pt,12.0pt,1.43199pt,8.196pt|11.988pt,3.36pt|YN|821,2,32,64260"
    );
    let meaning = out_in(Engine::XeTeX, r#"\font\x="[lmroman10-italic]" at 12pt \edef\out{\meaning\x}"#);
    assert_eq!(meaning, r#"select font "[lmroman10-italic]" at 12.0pt"#);
}

/// A native word measures as HarfBuzz shapes it: advances, `GPOS` kerns (`AV`, `Te`),
/// `liga` ligatures (`fi`), rounded once per word, glyph boxes for height and depth.
/// Unknown sizes forked every `\ifdim` of XeTeX TikZ nodes (109 s against 2 s in pdfTeX).
/// Expected values: `xetex` (TeX Live 2026).
#[test]
fn xetex_measures_a_native_word_from_its_glyphs() {
    if !installed() {
        return;
    }
    let out = out_in(
        Engine::XeTeX,
        r#"\XeTeXuseglyphmetrics=1 \font\x="[lmroman10-regular]:mapping=tex-text;" at 10pt \x
        \setbox0\hbox{source}\edef\a{\the\wd0,\the\ht0,\the\dp0}\setbox0\hbox{findings}\edef\b{\the\wd0,\the\ht0,\the\dp0}
        \setbox0\hbox{AVATAR Te}\edef\out{\a|\b|\the\wd0}"#,
    );
    assert_eq!(out, "27.3pt,4.48pt,0.10999pt|33.96pt,7.05pt,2.05998pt|54.86pt");
}

/// `\XeTeXglyph` is a node of the glyph's own size: no kern beside it, its depth rounded by itself.
/// Its unknown width made microtype fork at every character. Expected values: `xetex` (TeX Live 2026).
#[test]
fn xetex_measures_a_glyph_by_its_number() {
    if !installed() {
        return;
    }
    let out = out_in(
        Engine::XeTeX,
        r##"\XeTeXuseglyphmetrics=1 \font\x="[lmroman10-regular]" at 10pt \x \def\g#1{\XeTeXglyph\XeTeXglyphindex"#1" }
        \setbox0\hbox{\g g}\edef\a{\the\wd0,\the\ht0,\the\dp0}\setbox0\hbox{\g A\g V}\edef\b{\the\wd0,\the\ht0,\the\dp0}
        \setbox0\hbox{A\g V}\edef\out{\a|\b|\the\wd0}"##,
    );
    assert_eq!(out, "5.0pt,4.53pt,2.06pt|15.0pt,7.16pt,0.22pt|15.0pt");
}

/// Node shifts `-.5\wd`, `-.5\ht+.5\dp`, `.3333em` of a native box are exact.
/// `\the` gives catcode-12 `pt`, so `\ifx` against a `\def`'d `-13.65pt` is false
/// in XeTeX too, not a wrong shift. Expected values: `xetex -ini '*…'` (TeX Live 2026).
#[test]
fn xetex_node_shift_arithmetic_on_a_native_box_is_exact() {
    if !installed() {
        return;
    }
    let out = out_in(
        Engine::XeTeX,
        r#"\XeTeXuseglyphmetrics=1 \font\x="[lmroman10-regular]:mapping=tex-text;" at 10pt \x
        \setbox0\hbox{source}\dimen0=-.5\wd0 \dimen2=-.5\ht0 \advance\dimen2 by .5\dp0 \dimen4=.3333\fontdimen6\x
        \def\e{-13.65pt}\edef\f{\the\dimen0}\edef\out{\the\dimen0,\the\dimen2,\the\dimen4|\ifx\e\f Y\else N\fi}"#,
    );
    assert_eq!(out, "-13.65pt,-2.185pt,3.33298pt|N");
}

/// LuaTeX with luaotfload measures the same glyphs, each glyph and kern a node
/// rounded on its own. Expected values: `lualatex` (TeX Live 2026).
#[test]
fn luatex_measures_a_native_word_from_its_glyphs() {
    if !installed() {
        return;
    }
    let out = out_in(
        Engine::LuaTeX,
        r#"\expandafter\def\csname ver@luaotfload.sty\endcsname{}\font\x="[lmroman10-regular]:+tlig;" at 10pt \x
        \setbox0\hbox{findings}\edef\out{\the\wd0,\the\ht0,\the\dp0,\the\fontdimen6\x}"#,
    );
    assert_eq!(out, "33.95999pt,7.05pt,2.06pt,10.0pt");
}

/// Intuition: a space below a space factor of 2000 is as wide as the font's space, whatever its stretch and shrink
/// (tex.web § 1044), and luaotfload's space is exact where its stretch is one of a few. Bug pinned: a box with a
/// space had no width under LuaTeX, so a TikZ node of two words made pgf's number parser part and cut, at 30 times
/// the steps of pdftex. Past 2000 the font's extra space is added. Values: `lualatex` (TeX Live 2026).
#[test]
fn a_luatex_space_is_as_wide_as_the_fonts_space() {
    if !installed() {
        return;
    }
    let out = out_in(
        Engine::LuaTeX,
        r#"\expandafter\def\csname ver@luaotfload.sty\endcsname{}\font\x="[lmroman10-regular]:+tlig;" at 10pt \x
        \sfcode`.=3000 \def\m#1#2{\setbox0\hbox{#2}\edef#1{\the\wd0}}
        \m\a{a b}\m\b{a\ b}\m\c{A b}\m\d{\spaceskip2pt plus 1pt a b}\m\e{a. b}\edef\out{\a,\b,\c,\d,\e}"#,
    );
    assert_eq!(out, "13.89pt,13.89pt,16.39pt,12.56pt,17.78pt");
}

/// Intuition: a name one font file answers to is that file, so it has its size and its tables. Pins: LuaLaTeX's
/// `\setmathfont{Latin Modern Math}` read the family as "name", so the sizes and scripts of the font were unknown and
/// `\begin{document}` forked for minutes. The width of `x` is `lualatex`'s (TeX Live 2026).
#[test]
fn a_family_of_one_file_is_that_file() {
    if !installed() {
        return;
    }
    let of = |font: &str| {
        let source = r#"\expandafter\def\csname ver@luaotfload.sty\endcsname{}\font\x="FONT:mode=node;script=math;" at 10pt \x
        \setbox0\hbox{x}\edef\out{\the\wd0,\the\fontdimen5\x}"#;
        out_in(Engine::LuaTeX, &source.replace("FONT", font))
    };
    let named = of("name:Latin Modern Math");
    assert_eq!(named, "5.28pt,4.31pt");
    assert_eq!(named, of("[latinmodern-math.otf]"));
}

/// `\pdfextension` (pgf's `\pgfsys@invoke`) adds a whatsit or nothing, so a box
/// keeps its size. It made every LuaTeX TikZ node unknown and forked pgfmath
/// (`drawing.tex` 300 s → 7 s).
#[test]
fn a_luatex_pdf_extension_adds_no_size() {
    let out = out_in(
        Engine::LuaTeX,
        r"\setbox0\hbox{\pdfextension literal{q}\kern1pt\pdfextension literal{Q}}\edef\out{\the\wd0}",
    );
    assert_eq!(out, "1.0pt");
}

/// Shaping satex does not follow keeps a size unknown, never wrong: `ff` may start
/// `ffi`, `mapping=tex-text` may join `--`. XeTeX: `office` 22.21pt, `x--y` 15.56pt.
#[test]
fn a_native_word_shaping_may_change_is_an_interval() {
    if !installed() {
        return;
    }
    let out = out_in(
        Engine::XeTeX,
        r#"\XeTeXuseglyphmetrics=1 \font\x="[lmroman10-regular]:mapping=tex-text;" at 10pt \x
        \setbox0\hbox{office}\edef\a{\the\wd0}\setbox1\hbox{x--y}
        \edef\out{\ifdim\wd0<22.21pt N\fi\ifdim\wd0>22.21pt N\fi\ifdim\wd1<15.56pt N\fi\ifdim\wd1>15.56pt N\fi|\a}"#,
    );
    // The width is an interval, not one value.
    let (tests, width) = out.split_once('|').expect("both parts");
    assert!(!tests.contains('N') && width.contains("unknown"), "{out}");
}

#[test]
fn a_font_dimension_coerces_to_a_number() {
    if !installed() {
        return;
    }
    // pdftex: `491521,655361,491521`
    assert_eq!(
        out_in(
            Engine::PdfTeX,
            r"\font\w=cmr10 \count0=\fontcharwd\w`A\relax \count1=\fontdimen6\w \def\c{\count2}\c=\fontcharwd\w 65\relax \edef\out{\the\count0,\the\count1,\the\count2}"
        ),
        "491521,655361,491521"
    );
}

#[test]
fn a_character_width_through_macros_is_assigned() {
    if !installed() {
        return;
    }
    // pdftex: `491521,491521,491521`
    assert_eq!(
        out_in(
            Engine::PdfTeX,
            r"\countdef\mc=284 \font\w=cmr10 \w \def\f{\w}\def\ch{65}\mc=\fontcharwd\f\ch\relax
              \count1=\fontcharwd\f 65\relax \count2=\fontcharwd\f\ch\relax
              \edef\out{\the\mc,\the\count1,\the\count2}"
        ),
        "491521,491521,491521"
    );
}

/// Intuition: `\letterspacefont` widens every character by the TFM quad times
/// amount/1000, rounded as pdfTeX rounds. Bug pinned: the amount was dropped, so
/// microtype's small caps measured too narrow (a thesis's `.aux` width 0.9pt off pdflatex).
#[test]
fn a_letterspaced_copy_widens_every_character() {
    if !installed() {
        return;
    }
    // pdftex -etex: `272711,208106,911113,370906,272711,9.30002pt`
    assert_eq!(
        out_in(
            Engine::PdfTeX,
            r"\font\a=cmr10 at 9.3pt \letterspacefont\b\a 53 \letterspacefont\c\a -53
              \setbox0\hbox{\b s}\setbox2\hbox{\c s}\setbox4\hbox{\b AV}\setbox6\hbox{\b fi}
              \edef\out{\number\wd0,\number\wd2,\number\wd4,\number\wd6,\number\fontcharwd\b`s,\the\fontdimen6\b}"
        ),
        "272711,208106,911113,370906,272711,9.30002pt"
    );
}

/// Intuition: a character's metrics, size and `\hyphenchar` come from one record
/// the font's field writes keep. A `\hyphenchar` write between two characters, or
/// two calls of a macro, reaches the next character. Bug pinned: a record kept
/// apart from its fields would break both paragraphs alike.
#[test]
fn a_hyphenchar_write_reaches_the_next_character() {
    if !installed() {
        return;
    }
    // pdftex -etex -ini: `13.66663pt,6.83331pt,13.66663pt,6.83331pt`
    assert_eq!(
        out_in(
            Engine::PdfTeX,
            r"\font\a=cmr10 \a \hsize=30pt \parindent=0pt \pretolerance=-1 \tolerance=10000 \hyphenpenalty=0
              \exhyphenpenalty=0 \def\w{AAAA-BBBB\par}
              \setbox0\vbox{\hyphenchar\a=`\- \w}\setbox2\vbox{\hyphenchar\a=-1 \w}\setbox4\vbox{\hyphenchar\a=`\- \w}
              \setbox6\vbox{\hyphenchar\a=`\- AAAA\hyphenchar\a=-1 -BBBB\par}
              \edef\out{\the\ht0,\the\ht2,\the\ht4,\the\ht6}"
        ),
        "13.66663pt,6.83331pt,13.66663pt,6.83331pt"
    );
}

/// Intuition: a `\hyphenchar` that may or may not be `-` makes a break after `-`
/// possible, so `AAAA-BBBB` may take one line or two. Bug pinned: the hyphen
/// breakpoint was counted on a dropped copy, so where the breaker could not follow
/// the items the paragraph surely had one line.
#[test]
fn a_hyphen_character_that_may_break_leaves_the_line_count_open() {
    if !installed() {
        return;
    }
    // pdftex -etex -ini: `13.66663pt` with `\hyphenchar` 45, `6.83331pt` with -1.
    let out = out_in(
        Engine::PdfTeX,
        r"\font\a=cmr10 \a \hsize=30pt \parindent=0pt \pretolerance=-1 \tolerance=10000 \hyphenpenalty=0
          \exhyphenpenalty=0 \ifnum\pdfuniformdeviate2=0 \hyphenchar\a=`\- \else\hyphenchar\a=-1 \fi
          \setbox0\vbox{AAAA-BBBB\par}\edef\out{\the\ht0}",
    );
    assert_ne!(out, "6.83331pt");
    assert_ne!(out, "13.66663pt");
}

#[test]
fn character_codes_start_at_the_engine_default() {
    if !installed() {
        return;
    }
    // pdftex: `1000,0,1000,1,0`
    assert_eq!(
        out_in(
            Engine::PdfTeX,
            r"\font\w=cmr10 \edef\out{\the\efcode\w`A,\the\lpcode\w`A,\the\efcode\nullfont`A,\the\tagcode\w`A,\the\knbscode\w`A}"
        ),
        "1000,0,1000,1,0"
    );
}

#[test]
fn tag_codes_come_from_the_font_and_assignments_only_clear_them() {
    if !installed() {
        return;
    }
    let source = r"\font\r=cmr10 \font\x=cmex10
        \edef\a{\the\tagcode\r`A,\the\tagcode\r`B,\the\tagcode\r 200,\the\tagcode\nullfont`A,\the\tagcode\x 0,\the\tagcode\x 64}
        \tagcode\r`B=5 \tagcode\x 0=-1 \tagcode\x 1=-5 \tagcode\x 2=-6 \tagcode\x 64=-3 \tagcode\x 65=-4 \tagcode\r`A=-6 \tagcode\r`a=-7
        \edef\out{\a;\the\tagcode\r`B,\the\tagcode\x 0,\the\tagcode\x 1,\the\tagcode\x 2,\the\tagcode\x 64,\the\tagcode\x 65,\the\tagcode\r`A,\the\tagcode\r`a}";
    // pdftex: `1,0,-1,-1,2,4;0,2,2,0,4,0,1,0`
    assert_eq!(out_in(Engine::PdfTeX, source), "1,0,-1,-1,2,4;0,2,2,0,4,0,1,0");
    // luatex (with `\tagcode` enabled): the same, but `-7` leaves the
    // ligature/kerning tag of `a`
    assert_eq!(out_in(Engine::LuaTeX, source), "1,0,-1,-1,2,4;0,2,2,0,4,0,1,1");
}

#[test]
fn a_copy_of_a_character_code_writes_the_primitive_s_table() {
    if !installed() {
        return;
    }
    let source = r"\font\r=cmr10 \let\t\tagcode \let\l\lpcode
        \t\r`A=-1 \lpcode\r`B=7 \l\r`C=9
        \edef\out{\the\tagcode\r`A,\the\t\r`A,\the\l\r`B,\the\lpcode\r`C}";
    // pdftex: `0,0,7,9`
    assert_eq!(out_in(Engine::PdfTeX, source), "0,0,7,9");
}

#[test]
fn unicode_math_codes_pack_class_family_and_slot() {
    // xetex: `0,35771470,0,0,1080037940,0,\Umathchar"4"5"6789,92301193`
    assert_eq!(
        out_in(
            Engine::XeTeX,
            r#"\Umathcode`a="1 "2 "1D44E \Udelcode`b="3 "1234 \Umathchardef\m="4 "5 "6789
               \edef\out{\the\Umathcode`a,\the\Umathcodenum`a,\the\mathcode`a,\the\Udelcode`b,\the\Udelcodenum`b,\the\delcode`b,\meaning\m,\the\m}"#
        ),
        r#"0,35771470,0,0,1080037940,0,\Umathchar"4"5"6789,92301193"#
    );
}

#[test]
fn luatex_names_fonts_by_number() {
    if !installed() {
        return;
    }
    // luatex: `1,2,3,0,select font cmr10|cmr10 at 5.0pt`
    assert_eq!(
        out_in(
            Engine::LuaTeX,
            r"\font\w=cmr10 \font\v=cmr10 at 5pt \copyfont\c\w \setfontid 2
              \edef\out{\fontid\w,\fontid\v,\fontid\c,\fontid\nullfont,\meaning\c|\fontname\font}"
        ),
        "1,2,3,0,select font cmr10|cmr10 at 5.0pt"
    );
}

#[test]
fn a_line_ends_with_the_endlinechar_in_force_when_it_is_read() {
    // etex: `[macro:->abc de f][macro:->g{}h]` (tex.web §§ 362, 483)
    assert_eq!(
        out_in(
            Engine::PdfTeX,
            "\\catcode`\\^^J=12 \\def\\grab#1^^J{\\def\\got{#1}\\grabb}\\def\\grabb#1^^J{\\def\\gotb{#1}\\endlinechar13 }\\endlinechar10 \\grab abc\nde f\ng{}h\n\\edef\\out{[\\meaning\\got][\\meaning\\gotb]}\n"
        ),
        "[macro:->abc de f][macro:->g{}h]"
    );
}

/// XeTeX's OpenType queries (`XeTeX_ext.c`): languages and features come from
/// `GSUB`'s, then `GPOS`'s, at the same script index (LibertinusSans `hebr` is
/// `GSUB`'s fourth script), language 0 the default. Glyph names come from `post`
/// (Andika) or the CFF charset (lmroman).
#[test]
fn opentype_languages_features_and_glyph_names() {
    if !installed() {
        return;
    }
    // xetex: `3,1096434976,26,1835102827|7,0,0,12,1801810542,0|acute.dup,127,space` and `0,201,.`
    let source = r#"\font\x="[LibertinusSans-Italic.otf]" \font\c="[clarar.otf]" \font\l="[lmroman10-regular]" \font\a="[Andika-Regular.ttf]"
\l\edef\out{\the\XeTeXOTcountlanguages\x"68656272,\the\XeTeXOTlanguagetag\x"68656272 0,\the\XeTeXOTcountfeatures\x"44464C54 0,\the\XeTeXOTfeaturetag\x"44464C54 0 25|\the\XeTeXOTcountlanguages\c"6C61746E,\the\XeTeXOTlanguagetag\c"6C61746E 5,\the\XeTeXOTlanguagetag\c"6C61746E 6,\the\XeTeXOTcountfeatures\c"6C61746E "454E4720,\the\XeTeXOTfeaturetag\c"6C61746E "454E4720 9,\the\XeTeXOTcountfeatures\c"6C61746E "64666C74|\XeTeXglyphname\l 1,\the\XeTeXglyphindex "Aacute" ,\XeTeXglyphname\a 3}"#;
    // The installed xetex decides: fonts differ by release (TeX Live 2022's LibertinusSans has no `hebr`).
    let want =
        |source: &str, tl2026: &str| crate::support::engine_out("xetex", source).unwrap_or_else(|| tl2026.into());
    assert_eq!(
        out_in(Engine::XeTeX, source),
        want(source, "3,1096434976,26,1835102827|7,0,0,12,1801810542,0|acute.dup,127,space")
    );
    let source = r#"\font\a="[Andika-Regular.ttf]" \a\edef\out{\the\XeTeXglyphindex "nonexist" ,\the\XeTeXglyphindex "Aacute" ,\XeTeXglyphname\a 99999.}"#;
    assert_eq!(out_in(Engine::XeTeX, source), want(source, "0,201,."));
}

/// xetex.web `not_native_font_error`: `\XeTeXglyphname` of a TFM or failed native
/// font answers empty and leaves the glyph number unread. satex read it, losing a
/// `3` that TeX Live 2019's missing Andika left in the text.
#[test]
fn a_tfm_font_has_no_glyph_names_and_leaves_the_number() {
    assert_eq!(out_in(Engine::XeTeX, r"\edef\out{[\XeTeXglyphname\nullfont 3]}"), "[3]");
}

/// xetex.web `load_native_font`: a `MATH` font has 65 parameters, the ninth their
/// count, the tenth on its constants (`get_ot_math_constant`), percentages unscaled.
#[test]
fn a_math_font_has_its_constants_as_parameters() {
    if !installed() {
        return;
    }
    // xetex: `0.00099pt|0.00107pt|0.00076pt|15.6pt|3.336pt|-6.67198pt|0.00092pt|0.0pt`
    let source = r#"\font\m="[latinmodern-math.otf]" at 12pt \font\r="[lmroman10-regular]"
\edef\out{\the\fontdimen9\m|\the\fontdimen10\m|\the\fontdimen11\m|\the\fontdimen12\m|\the\fontdimen63\m|\the\fontdimen64\m|\the\fontdimen65\m|\the\fontdimen9\r}"#;
    assert_eq!(
        out_in(Engine::XeTeX, source),
        "0.00099pt|0.00107pt|0.00076pt|15.6pt|3.336pt|-6.67198pt|0.00092pt|0.0pt"
    );
}

/// `\lastnodetype` reads the list's tail (etex.ch): ligature 7, character 0, kern 12.
/// EC fonts' boundary characters kern and ligate with a word's ends (tex.web
/// §§ 545, 1034-1040); `\noboundary` suppresses them.
#[test]
fn node_types_and_boundaries_follow_the_font() {
    if !installed() {
        return;
    }
    let source = r"\font\r=ecrm1000 \r
        \setbox0\hbox{fi\xdef\A{\the\lastnodetype}}\setbox0\hbox{a\xdef\B{\the\lastnodetype}}
        \setbox0\hbox{a\kern1pt\xdef\C{\the\lastnodetype}}\setbox0\hbox{AV}\xdef\D{\the\wd0}
        \setbox0\hbox{f\noboundary}\xdef\E{\the\wd0}\setbox0\hbox{.a}\xdef\F{\the\wd0}
        \edef\out{\A,\B,\C,\D,\E,\F}";
    // pdftex -ini -etex: `7,0,12,13.8855pt,3.05481pt,7.77588pt`
    assert_eq!(out_in(Engine::PdfTeX, source), "7,0,12,13.8855pt,3.05481pt,7.77588pt");
}

/// Without the font's metrics nothing about its ligatures is known, so the
/// node type is unknown rather than a guess. Here there is no TeX tree to look in, so
/// satex cannot say that TeX lacks the font: `pdftex -ini -etex` finds `ecrm1000` and gives
/// 7. (A name no installation has is `\nullfont`'s, and gives -1.) LuaTeX's `define_font`
/// callback may find a font no TFM file has.
#[test]
fn a_font_without_metrics_leaves_the_node_type_unknown() {
    let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\font\\r=ecrm1000 \\r\\setbox0\\hbox{fi\\ifnum\\lastnodetype=7 \\gdef\\L{lig}\\else\\gdef\\L{char}\\fi}";
    for engine in [Engine::LuaTeX, Engine::PdfTeX] {
        let cfg = Config {
            engine: Some(engine),
            load: Load { packages: false, classes: false, inputs: false, format: false, ..Default::default() },
            texmf: Texmf { kpsewhich: false, fallback: false, ..Default::default() },
            ..crate::support::config()
        };
        let analysis = Machine::analyze(source, None, &cfg);
        let certain: Vec<bool> =
            analysis.facts.defs.iter().filter(|d| analysis.interner.name(d.name) == "L").map(|d| d.certain).collect();
        assert_eq!(certain, [false, false], "{engine:?}: both arms may run");
        assert!(!analysis.facts.diagnostics.iter().any(|d| d.code == "font-not-loadable"), "{engine:?}");
    }
}

/// luaotfload finds a font by family name and hands out one font per face, size
/// and features; `\fontname` is the first request's name, so two spellings are one
/// font and the bold is another. Expected values: `lualatex` (TeX Live 2022, 2025, 2026).
/// Pins LuaTeX fonts given by name being of unknown existence and name: fontspec's
/// `\ifx\font\nullfont` tests forked without end (`\setmainfont{Libertinus Serif}`).
#[test]
fn luatex_finds_a_font_by_name_and_shares_its_face() {
    if !installed() || !crate::support::installed_file_has("LibertinusSerif-Bold.otf", "") {
        return;
    }
    let out = out_in(
        Engine::LuaTeX,
        r#"\expandafter\def\csname ver@luaotfload.sty\endcsname{}
        \font\a="LibertinusSerif:mode=node;" at 655361sp \font\b="LibertinusSerif/B:mode=node;" at 655361sp
        \font\c="Libertinus Serif:mode=node;" at 655361sp
        \edef\x{\fontname\a}\edef\y{\fontname\c}\edef\z{\fontname\b}
        \edef\out{\ifx\a\nullfont null\else found\fi,\ifx\x\y same\else diff\fi,\ifx\x\z same\else diff\fi}"#,
    );
    assert_eq!(out, "found,same,diff");
}

/// luaotfload's parameters: the space is known, the x-height lies in its interval,
/// and `\fontname` carries the size. `ex` has a sign, so a glue in `ex` keeps it.
/// Expected values: `lualatex` (TeX Live 2026) prints `[lmroman10-regular]:+tlig;
/// at 10.0pt`, 3.33pt, 4.31pt, 10.0pt and `-15.08499pt plus -4.31pt`.
/// Pins `lua_param` multiplying instead of dividing: KOMA headings forked on `\ifdim\@tempskipa<\z@`.
#[test]
fn luatex_font_parameters_and_name_are_known() {
    if !installed() || !crate::support::installed_file_has("lmroman10-regular.otf", "") {
        return;
    }
    let out = out_in(
        Engine::LuaTeX,
        r#"\expandafter\def\csname ver@luaotfload.sty\endcsname{}
        \font\a="[lmroman10-regular]:+tlig;" at 10pt \a
        \skip0\glueexpr-3.5ex plus -1ex\relax
        \edef\out{\fontname\a,\the\fontdimen2\a,\the\fontdimen6\a,\the\fontdimen5\a,\the\skip0}"#,
    );
    assert_eq!(out, "[lmroman10-regular]:+tlig; at 10.0pt,3.33pt,10.0pt,4.31pt,-15.08499pt plus -4.31pt");
}

/// Intuition: a font's space and `ex` stand in its file, so the box of `\TeX`, whose E hangs by `.5ex`, has a known
/// height and depth. Values: `lualatex` (TeX Live 2026); a font of one width has a rigid space, and keeps the extra space where HarfBuzz
/// loads it.
/// Bug pinned: they were ranges, so a TikZ node with `\TeX` in it had no known size and each test of it forked: a
/// picture with rounded corners took more than 100 seconds.
#[test]
fn luatex_font_parameters_are_the_files() {
    if !installed() {
        return;
    }
    let rows = [
        ("[lmroman10-regular.otf]:mode=node;", "3.33pt,1.665pt,1.11pt,4.31pt,1.11pt"),
        ("[lmmono10-regular.otf]:mode=node;", "5.25pt,0.0pt,0.0pt,4.31pt,0.0pt"),
        ("[lmmono10-regular.otf]:mode=harf;", "5.25pt,0.0pt,0.0pt,4.31pt,1.75pt"),
        ("[texgyrepagella-italic.otf]:mode=node;", "2.5pt,1.25pt,0.83333pt,5.28pt,0.83333pt"),
        ("[latinmodern-math.otf]:mode=node;", "3.32pt,1.66pt,1.10667pt,4.31pt,1.10667pt"),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |&(font, expected)| {
            let source = r#"\expandafter\def\csname ver@luaotfload.sty\endcsname{}\font\x="FONT" at 10pt
        \edef\out{\the\fontdimen2\x,\the\fontdimen3\x,\the\fontdimen4\x,\the\fontdimen5\x,\the\fontdimen7\x}"#;
            let out = out_in(Engine::LuaTeX, &source.replace("FONT", font));
            (out != expected).then(|| format!("{out}, lualatex {expected}"))
        },
    );
}

/// Intuition: luaotfload opens one of a family's faces, and `ex` is positive in each of them, so a skip in `ex` has a
/// sign though satex does not follow which face it is. Values: `lualatex` (TeX Live 2026) prints 4.44pt and 10.0pt.
/// Bug pinned: `ex` was any length after `\setmainfont{Latin Modern Roman}`, so the two tests of `\@tempskipa` in
/// `\@sect` and `\@xsect` went opposite ways and `\section` may have used an undefined `\@svsechd`.
#[test]
fn luatex_reads_the_parameters_of_a_font_given_by_name() {
    if !installed() || !crate::support::installed_file_has("lmroman10-regular.otf", "") {
        return;
    }
    let out = out_in(
        Engine::LuaTeX,
        r#"\expandafter\def\csname ver@luaotfload.sty\endcsname{}
        \font\a="name:Latin Modern Roman/B:mode=node;+tlig;" at 10pt \a
        \skip0\glueexpr2.3ex plus .2ex\relax
        \edef\out{\the\fontdimen6\a,\ifdim\fontdimen5\a>3pt \ifdim\fontdimen5\a<6pt x\fi\fi,\ifdim\skip0>0pt pos\fi}"#,
    );
    assert_eq!(out, "10.0pt,x,pos");
}

/// Every glyph of the math fonts the kernel and AMS load (cmr, cmmi, cmsy, cmex,
/// msam, msbm) has a character in the default symbol table. A text font's ASCII
/// slot may stand for itself. Pins `\sqcup` (cmsy slot 0x74) drawn as a missing-glyph
/// box: the table had 130 of 600 glyphs.
#[test]
fn every_glyph_of_the_math_fonts_has_a_character() {
    if !installed() {
        return;
    }
    let table = satex::project::config::default_math_symbols();
    let mut missing = Vec::new();
    for (font, family) in [("cmr10", 0u32), ("cmmi10", 1), ("cmsy10", 2), ("cmex10", 3), ("msam10", 14), ("msbm10", 15)]
    {
        let out = std::process::Command::new("kpsewhich").arg(format!("{font}.tfm")).output().unwrap();
        let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let metrics = satex::engine::tfm::load(std::path::Path::new(&path)).unwrap_or_else(|| panic!("{font}.tfm"));
        let (first, last) = metrics.char_range();
        for slot in first..=last {
            let slot = slot as u32;
            let ascii = family < 2 && (33..127).contains(&slot);
            if metrics.has_char(slot) && !ascii && !table.contains_key(&(family * 256 + slot)) {
                missing.push(format!("{font}:{slot:#x}"));
            }
        }
    }
    assert!(missing.is_empty(), "no character for {missing:?}");
}

/// XeTeX opens a font found by name through fontconfig (`"DejaVu Serif"`), and its
/// OpenType tables are known as for a `[file]` one. Pins them being unknown: fontspec's
/// checks went unknown into the NFSS name, and `\setmainfont{DejaVu Serif}` raised
/// "Missing \begin{document}" (2026-12-17).
#[test]
fn xetex_opens_a_font_fontconfig_finds_by_name() {
    if !installed() || satex::engine::tfm::installed_font("DejaVu Serif") != Some(true) {
        return;
    }
    let out = out_in(
        Engine::XeTeX,
        r#"\font\a="DejaVu Serif" at 10pt
        \edef\out{\the\XeTeXOTcountscripts\a,\the\XeTeXfonttype\a}"#,
    );
    // The installed DejaVu's script count (5 in TeX Live 2026, 4 in older): known, not unknown.
    let (scripts, kind) = out.split_once(',').unwrap_or_default();
    assert!(scripts.parse::<u32>().is_ok_and(|n| n > 0) && kind == "2", "{out}");
}

/// Intuition: a `\font` on one arm of an undecided test leaves the number of fonts unknown, not zero.
/// Read as zero, the fonts loaded before were no longer listed, and an assignment to the
/// `\hyphenchar` of an unknown font left theirs standing.
#[test]
fn a_font_loaded_on_one_arm_keeps_the_others_loaded() {
    if !installed() {
        return;
    }
    let source = format!(
        "{}{}",
        crate::support::PRELUDE,
        r"\font\f=cmr10 at 11.3pt \ifnum\pdfuniformdeviate2=0 \font\g=cmr10 at 12.3pt \fi \font\h=cmr10 at 13.3pt
          \ifnum\pdfuniformdeviate2=0 \let\k=\f \else \let\k=\h \fi \hyphenchar\k=77
          \ifnum\hyphenchar\f=77 \def\changed{}\fi"
    );
    let analysis = Machine::analyze(&source, None, &crate::support::bare());
    let sizes: Vec<_> = analysis.fonts.values().map(|f| f.size).collect();
    // The font of the one arm is known by number only: the other path has no name for it.
    for tenths in [113, 133] {
        let size = tenths * 65536 / 10;
        assert!(sizes.iter().any(|s| (s - size).abs() <= 1), "{tenths}: {sizes:?}");
    }
    assert_eq!(crate::support::presence(&analysis, "changed"), "?", "either font may have it");
}

/// Intuition: XeTeX reads a token list between two characters of different classes, so what xeCJK does there
/// (fonts, glue, groups) is part of the run. Pins which lists are read, and in which order: between two
/// characters, at both ends of a run, across an expansion, `\char`, a `\chardef` name and an ignored character,
/// and again for a character that `\futurelet` in the list gave back. Each used to be skipped in silence.
#[test]
fn xetex_reads_the_lists_between_character_classes() {
    if !installed() {
        return;
    }
    const SETUP: &str = r"\def\log#1{\xdef\out{\out#1,}}\def\out{}\XeTeXinterchartokenstate=1
        \XeTeXcharclass`\a=1 \XeTeXcharclass`\b=2 \XeTeXcharclass`\i=4096 \chardef\cb=`\b \def\e{}\def\mb{b}
        \XeTeXinterchartoks 0 1 {\log{01}}\XeTeXinterchartoks 1 0 {\log{10}}\XeTeXinterchartoks 1 2 {\log{12}}
        \XeTeXinterchartoks 2 2 {\log{22}}\XeTeXinterchartoks 4095 1 {\log{B1}}\XeTeXinterchartoks 4095 2 {\log{B2}}
        \XeTeXinterchartoks 1 4095 {\log{1B}}\XeTeXinterchartoks 2 4095 {\log{2B}}";
    let bodies = [
        r"xabx",
        r"ab a",
        r"bb",
        r"a{b}",
        r"a\relax b",
        r"a\mb",
        r"a\e b",
        r"a\cb",
        r"a\char`\b a",
        r"aib",
        r"ai",
        r"ia",
        r"a\count1=1 b",
        r"a\kern1ptb",
        r"a\noexpand\e b",
        r"a\hbox{b}a",
        r"\XeTeXinterchartokenstate=0 ab\XeTeXinterchartokenstate=1 ab",
        r"\XeTeXinterchartoks 1 2 {\log{P}\futurelet\x\e}ab",
        r"\XeTeXinterchartoks 1 2 {\log{Z}z}ab",
        r"\XeTeXinterchartoks 1 2 {}ab",
        r"\XeTeXinterchartoks 1 2 {\def\y##1{\log{Y}}\y}abb",
    ];
    for body in bodies {
        let source = format!(r"{SETUP}\setbox0\hbox{{{body}}}");
        // What the installed XeTeX leaves in `\out`; skipped without it.
        let Some(truth) = crate::support::engine_out("xetex", &source) else { return };
        assert_eq!(out_in(Engine::XeTeX, &source), truth, "{body}");
    }
}

/// Intuition: XeTeX names a font loaded by file as it was asked for, in quotes, with its size where that is not the
/// design size, which stands in the font's `GPOS` table (12 PostScript points: 12.045pt). Values: xetex (TeX Live 2026).
/// Bug class pinned: only a font asked for without a size had a known name, so expl3's regular expressions ran over
/// unknown text and raised errors no run has (polyglossia).
#[test]
fn xetex_names_a_font_of_a_file_with_its_size() {
    if !installed() || !crate::support::installed_file_has("lmroman12-regular.otf", "") {
        return;
    }
    let named = |font: &str| out_in(Engine::XeTeX, &format!(r"\font\x={font} \edef\out{{\fontname\x}}"));
    let (ten, twelve) = ("[lmroman10-regular.otf]", "[lmroman12-regular.otf]");
    for (font, want) in [
        (format!(r#""{ten}" at 10pt"#), format!(r#""{ten}" at 10.0pt"#)),
        (format!(r#""{ten}:mapping=tex-text;" scaled 1200"#), format!(r#""{ten}:mapping=tex-text;" at 12.045pt"#)),
        (format!(r#""{twelve}" at 12.045pt"#), format!(r#""{twelve}""#)),
        (format!(r#""{twelve}" at 12pt"#), format!(r#""{twelve}" at 12.0pt"#)),
    ] {
        assert_eq!(named(&font), want, "{font}");
    }
}

/// Intuition: luaotfload reads every font of the trees and the system, so a name none of them has makes `\font` fail:
/// LuaTeX's error, or `\nullfont` alone under `\suppressfontnotfounderror`. Bug class pinned: a name not found stayed
/// open, so fontspec's tests of it went both ways and one misspelt font gave dozens of findings and used the budget up.
#[test]
fn a_font_luaotfload_finds_nowhere_is_the_null_font() {
    if !installed() {
        return;
    }
    let loader = r"\expandafter\def\csname ver@luaotfload.sty\endcsname{}";
    for font in [
        "No Such Font Anywhere",
        "[nosuchfontanywhere.otf]",
        "name:No Such Font Anywhere/B:mode=node;",
        "file:nosuchfont:+liga",
    ] {
        let source = format!(r#"{loader}\font\x="{font}" at 10pt \edef\out{{\ifx\x\nullfont N\else F\fi}}"#);
        assert_eq!(out_in(Engine::LuaTeX, &source), "N", "{font}");
    }
    let found = out_in(
        Engine::LuaTeX,
        &format!(r#"{loader}\font\x="[lmroman10-regular.otf]" \edef\out{{\ifx\x\nullfont N\else F\fi}}"#),
    );
    assert_eq!(found, "F");
}
