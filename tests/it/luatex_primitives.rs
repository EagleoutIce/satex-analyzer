//! LuaTeX's own primitives besides the `\Umath` parameters: each expected value is what `luatex` (1.24, TeX Live 2026)
//! printed for the same input.

use crate::support::installed;
use crate::umath::{read, sizes};
use satex::analysis::machine::Machine;
use satex::plugins::Kernel;
use satex::project::config::{Config, Engine};

fn reads(cases: &[(&str, &str, &str)]) {
    let wrong: Vec<String> = cases
        .iter()
        .map(|(source, shown, want)| (source, shown, want, read(source, shown)))
        .filter(|(.., want, got)| got != *want)
        .map(|(source, shown, want, got)| format!("{source} => {shown}\n  luatex {want}\n  satex  {got}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn an_attribute_is_a_register() {
    reads(&[
        ("", r"\the\attribute5", "-2147483647"),
        (r"\attribute5=7 {\attribute5=8 }", r"\the\attribute5", "7"),
        (r"\attributedef\x=5 {\global\x=8 }", r"\the\attribute5", "8"),
    ]);
}

#[test]
fn token_lists_grow_at_both_ends() {
    reads(&[
        (r"\toks0{b}\toksapp0{c}\tokspre0{a}", r"\the\toks0", "abc"),
        (r"\toks0{b}{\gtoksapp0{c}\toksapp0{d}}", r"\the\toks0", "bc"),
        (r"\def\q{x}\toks0{}\etoksapp0{\q}\def\q{y}", r"\the\toks0", "x"),
        (r"\everypar{a}\toksapp\everypar{zz}", r"\the\everypar", "azz"),
    ]);
}

#[test]
fn a_token_list_joined_from_a_register_drops_the_token_before_its_number() {
    let set = r"\toks0{q}\toks2{U}\toks7{a}\toks8{b}\toks12{T}\everypar{p}";
    let sources = [(r"\toks8 ", "ab"), (r"\everypar ", "ap"), ("12 ", "aU"), (r"\relax{Y}", "aq"), ("X", "aq")];
    for (source, want) in sources {
        assert_eq!(read(&format!("{set}\\toksapp7 {source}"), r"\the\toks7"), want, "{source}");
    }
}

#[test]
fn afterassignment_outlasts_boxdir() {
    reads(&[(
        r"\def\r{0}\def\a{\edef\r{\the\count1}}\count1=5 \setbox7=\hbox{}\afterassignment\a\boxdir7=TRT \count1=6 ",
        r"\r",
        "6",
    )]);
}

#[test]
fn an_expression_leaves_its_order_of_infinity() {
    reads(&[
        (r"\skip8=1pt plus-\glueexpr7pt plus2fil*3/2\relax", r"\the\skip8", "1.0pt plus -10.5fil"),
        (r"\skip8=1pt plus\glueexpr7pt plus2fill+0pt plus 1fil\relax", r"\the\skip8", "1.0pt plus 7.0fil"),
        (r"\skip8=1pt plus\glueexpr7pt plus2fill minus 3pt\relax", r"\the\skip8", "1.0pt plus 7.0pt"),
        (r"\skip7=7pt plus 2fil\skip8=1pt plus\skip7", r"\the\skip8", "1.0pt plus 7.0pt"),
    ]);
}

#[test]
fn a_math_code_is_a_number() {
    reads(&[
        (r"\Umathcode`\B=1 2 7 ", r"\the\Umathcode`\B", "35651591"),
        (r"\Udelcode`\B=1 2 ", r"\the\Udelcode`\B", "1056768"),
        (r"\Udelcode`\B=20 1114111 ", r"\the\Udelcode`\B", "289402880"),
    ]);
}

#[test]
fn afterassignment_outlasts_toksapp() {
    reads(&[(r"\def\r{0}\def\a{\edef\r{\the\count1}}\count1=5 \afterassignment\a\toksapp0{b}\count1=6 ", r"\r", "6")]);
}

#[test]
fn mathstyle_outside_math() {
    reads(&[("", r"\mathstyle", "-1")]);
}

#[test]
fn the_parts_of_a_math_code() {
    reads(&[(r"\Umathcode`a=7 1 97 ", r"\Umathcharclass`a,\Umathcharfam`a,\Umathcharslot`a", "7,1,97")]);
}

#[test]
fn directions_have_names_and_numbers() {
    reads(&[
        ("", r"\the\textdir,\the\textdirection", "TLT,0"),
        (r"\textdir TRT", r"\the\textdir,\the\textdirection", "TRT,1"),
        (r"{\pardir TRT}", r"\the\pardir", "TLT"),
        (r"\linedirection7 ", r"\the\linedirection", "0"),
        (r"\bodydir TRT\setbox1\hbox{}", r"\the\boxdir1", "TRT"),
        (r"\setbox1\hbox dir TRT{}", r"\the\boxdir1", "TRT"),
    ]);
}

#[test]
fn hyphenation_codes_belong_to_a_language() {
    reads(&[
        (r"{\hjcode`a=`b }", r"\the\hjcode`a", "98"),
        (r"\hyphenationmin=4 ", r"\the\hyphenationmin", "4"),
        (r"\hyphenationmin=4 \language3 ", r"\the\hyphenationmin", "-1"),
        (r"{\prehyphenchar=7 \posthyphenchar=8 }", r"\the\prehyphenchar,\the\posthyphenchar", "7,8"),
        (r"\prehyphenchar=7 \language3 ", r"\the\prehyphenchar", "45"),
    ]);
}

#[test]
fn letcharcode_lets_the_active_character() {
    reads(&[(
        r"\catcode`\~=13 \def\x{\begingroup\lccode`\~=65 \lowercase{\endgroup\edef\r{\meaning~}}}\letcharcode65=b \x",
        r"\r",
        "the letter b",
    )]);
}

#[test]
fn assignments_run_in_expansion() {
    reads(&[
        (r"\count1=1 ", r"\immediateassignment\advance\count1 by 4 \the\count1", "5"),
        ("", r"\immediateassigned{\def\q{A}\toks0{tt}\toksapp0{u}}\q\the\toks0", "Attu"),
        ("", r"\immediateassignment\relax\relax\count1=3 x", "x"),
    ]);
}

#[test]
fn ifcondition_counts_only_when_skipped() {
    reads(&[("", r"\ifcondition\iftrue T\else F\fi", "T"), ("", r"\iffalse\ifcondition\fi A\else B\fi C", "BC")]);
}

#[test]
fn luadef_names_a_call() {
    reads(&[
        (r"\luadef\x=1 ", r"\meaning\x", "expandable luacall 1"),
        (r"\protected\luadef\x=1 ", r"\meaning\x", "luacall 1"),
    ]);
}

#[test]
fn a_stopped_function_keeps_the_other_globals() {
    let source = |body: &str| {
        format!(
            r"\directlua{{n=1}}\directlua{{lua.get_functions_table()[1]=function() {body} end}}\luadef\x=1 \setbox1\hbox{{a}}\x "
        )
    };
    let reading = source("local b=tex.getbox(1) if not (b==nil) then local w=b.width end");
    reads(&[(&reading, r"\directlua{tex.sprint(n)}", "1")]);
    // luatex: 327681. The width is not followed, so neither is `n`.
    assert_ne!(read(&source("n=tex.getbox(1).width"), r"\directlua{tex.sprint(n)}"), "1");
}

#[test]
fn what_lua_told_the_engine_is_kept() {
    let found = r#"\directlua{tex.sprint(tostring(callback.find("process_jobname")))}"#;
    let register = r#"\directlua{callback.register("process_jobname", function(n) return n end)}"#;
    assert_ne!(read(register, found), "nil");
    reads(&[
        ("", found, "nil"),
        ("", r#"\directlua{tex.sprint(callback.register("wrapup_run", nil))}"#, "69"),
        ("", r#"\directlua{tex.sprint(select(2, callback.register("x", nil)))}"#, "No such callback exists."),
        (r"\directlua{tex.hsize = 65536}", r"\the\hsize", "1.0pt"),
        (
            r#"\directlua{callback.register("process_jobname", function(n) return n end) tex.count[7]=5}"#,
            r"\the\count7",
            "5",
        ),
        (
            r#"\outputmode=1 \let\outputmode\undefined \directlua{tex.enableprimitives("", {"outputmode"})}"#,
            r"\the\outputmode",
            "1",
        ),
        (r#"\directlua{tex.enableprimitives("my", {"outputmode"})}\outputmode=1 "#, r"\the\myoutputmode", "1"),
        (r"", r#"\directlua{lua.setbytecode(9, function() tex.sprint("b") end) lua.bytecode[9]()}"#, "b"),
    ]);
}

#[test]
fn a_blank_line_in_a_chunk_is_no_error() {
    reads(&[
        (r"\def\x{a\par b}", r#"\directlua{tex.sprint(token.get_macro("x"))}"#, "ab"),
        ("", "\\directlua{local a=1\n\n tex.sprint(a) \\par tex.sprint(2)}", "12"),
        ("", r#"\directlua{tex.sprint(string.len("\luaescapestring{\par}"))}"#, "5"),
    ]);
}

#[test]
fn versions() {
    reads(&[("", r"\the\eTeXversion\eTeXrevision", "2.2")]);
}

#[test]
fn a_saved_box_is_placed_by_number() {
    if !installed() {
        return;
    }
    reads(&[
        ("", r"\the\lastsavedboxresourceindex", "0"),
        (r"\outputmode=1 \setbox1\hbox{a}\saveboxresource1 ", r"\the\lastsavedboxresourceindex,\ifvoid1 V\fi", "1,V"),
    ]);
    sizes(
        Engine::LuaTeX,
        &[
            (
                r"\outputmode=1 \setbox1\hbox{a}\saveboxresource1 \useboxresource\lastsavedboxresourceindex",
                "5.00002pt/4.30554pt/0.0pt",
            ),
            (
                r"\outputmode=1 \setbox1\hbox{a}\saveboxresource1 \useboxresource width 3pt height 20pt 1 ",
                "3.0pt/20.0pt/0.0pt",
            ),
        ],
    );
}

#[test]
fn boxes_and_text() {
    if !installed() {
        return;
    }
    sizes(
        Engine::LuaTeX,
        &[
            (r"\hpack{a}", "5.00002pt/4.30554pt/0.0pt"),
            (r"A\boundary3 V", "13.8889pt/6.83331pt/0.0pt"),
            (r"f\wordboundary i", "5.83336pt/6.94444pt/0.0pt"),
            (r"\gleaders\hbox{ab}\hskip 20pt", "20.0pt/6.94444pt/0.0pt"),
            (r"\novrule height 9pt width 2pt", "2.0pt/9.0pt/0.0pt"),
        ],
    );
}

#[test]
fn a_word_goes_on_over_what_is_no_node() {
    if !installed() {
        return;
    }
    let av = ["A\\clearmarks3 V", "A\\endlocalcontrol V", "A\\toksapp0{x}V", "A\\-V", "A\\relax\\boundary1 V"];
    let mut cases = av.map(|text| (text, "13.8889pt/6.83331pt/0.0pt")).to_vec();
    cases.push((r"f\relax\boundary1 i", "5.83336pt/6.94444pt/0.0pt"));
    sizes(Engine::LuaTeX, &cases);
}

#[test]
fn a_math_character_in_text_is_a_character() {
    if !installed() {
        return;
    }
    sizes(Engine::LuaTeX, &[(r"\mathchardef\zq=65 \zq V", "13.8889pt/6.83331pt/0.0pt")]);
    reads(&[(r"\mathchardef\zq=65 \setbox0\vbox{\zq\xdef\r{\ifhmode H\else M\fi}}", r"\r", "H")]);
}

#[test]
fn math_by_name() {
    if !installed() {
        return;
    }
    sizes(
        Engine::LuaTeX,
        &[
            (r"\mathcode`\+='20053 \Ustartmath a+b\Ustopmath", "21.79968pt/6.94444pt/0.83333pt"),
            (r"$x\Usuperscript 2$", "10.2014pt/8.14003pt/0.0pt"),
            (r"$x\Usuperscript2\Usubscript{ij}$", "12.75812pt/8.14003pt/3.96402pt"),
            (r"$\Uradical 2 112 {x}$", "14.04863pt/8.00272pt/2.39725pt"),
        ],
    );
}

#[test]
fn the_primitives_of_the_sets_are_named() {
    if !installed() {
        return;
    }
    let chunk = r#"\directlua{
    local primitives = tex.extraprimitives("core","tex","etex","luatex")
    local t = { } for _, n in ipairs(primitives) do t[n] = true end
    tex.enableprimitives("", primitives)
    tex.enableprimitives("normal", primitives)
    function tex.enableprimitives() end
    if tex.permitmathobsolete then tex.permitmathobsolete(true) end
    tex.sprint(tostring(t.hbox) .. tostring(t.directlua) .. tostring(t.protected))
}"#;
    reads(&[("", chunk, "truetruetrue")]);
    let sets =
        r#"\directlua{tex.sprint(rawlen(tex.extraprimitives("etex")) .. "," .. rawlen(tex.extraprimitives("omega")))}"#;
    let enable = r#"\directlua{tex.enableprimitives("", {"pagewidth", "hsize"})
    tex.enableprimitives("luatex", {"luatexversion", "luafunction"})}"#;
    let names = r"\meaning\pagewidth,\meaning\hsize,\meaning\luatexluafunction,\meaning\luatexluatexversion";
    reads(&[
        ("", sets, "65,0"),
        (
            &format!(r"\let\pagewidth\undefined\let\hsize\relax{enable}"),
            names,
            r"\pagewidth,\relax,\luafunction,undefined",
        ),
    ]);
}

fn levels(engine: Engine, cases: &[(&str, &str)]) {
    for (formula, want) in cases {
        let source = format!(r"\def\L{{\xdef\l{{\the\currentgrouplevel}}}}\setbox7\hbox{{{formula}\L");
        let analysis = crate::umath::run(engine, &source);
        assert_eq!(crate::support::body(&analysis, "l"), *want, "{formula}");
    }
}

#[test]
fn a_root_reads_its_degree_and_its_radicand() {
    levels(
        Engine::LuaTeX,
        &[
            (r"$\Uroot 0 1 ", "3"),
            (r"$\Uroot 0 1 a", "3"),
            (r"$\Uroot 0 1 {{a}b}", "3"),
            (r"$\Uroot 0 1 ab", "2"),
            (r"$\Uroot 0 1 {a}{b}", "2"),
            (r#"$\Uroot 0 1 \mathchar"41 \mathchar"41 "#, "2"),
            (r"$\Uroot 0 1 {\Uroot 0 1 {a}{b}}", "3"),
            (r"$\Uroot\Uroot", "4"),
        ],
    );
}

#[test]
fn a_unicode_accent_or_radical_takes_an_operand() {
    let accent = [(r"$\Umathaccent 0 0 1 ", "3"), (r"$\Umathaccent 0 0 1 a", "2")];
    levels(Engine::LuaTeX, &accent);
    levels(Engine::XeTeX, &accent);
    levels(Engine::XeTeX, &[(r"$\XeTeXradical 0 1 ", "3"), (r"$\Uradical 0 1 ", "3"), (r"$\Uradical 0 1 a", "2")]);
}

#[test]
fn a_formula_started_in_a_formula_ends_it() {
    levels(Engine::LuaTeX, &[(r"$\Ustartmath", "1"), (r"\Ustartmath\Ustartmath", "1")]);
}

#[test]
fn an_ambiguous_fraction_drops_two_tokens() {
    levels(Engine::LuaTeX, &[(r"${A\over B\Uskewedwithdelims..", "3"), (r"${A\over B\Uskewedwithdelims\relax}{", "3")]);
}

/// LuaTeX keeps one delimiter code, whichever primitive wrote it, family and character masked (textcodes.c).
#[test]
fn delimiter_codes_read_back_packed() {
    reads(&[
        (r"\Udelcode`\B=1 2 ", r"\the\delcode`\B", "1056768"),
        (r"\Udelcodenum`\B=5000 ", r"\the\delcode`\B,\the\Udelcodenum`\B", "20480000,20480000"),
        (r"\Udelcodenum`\B=1056768 ", r"\the\delcode`\B", "33554432"),
        (r"\Udelcodenum`\B=-1 ", r"\the\delcode`\B", "0"),
        (r#"\Udelcodenum`\B="1FFFFFFF "#, r"\the\delcode`\B", "0"),
        (r"\delcode`\B=-1 ", r"\the\delcode`\B", "2100991"),
        (r"\delcode`\B=-1048577 ", r"\the\delcode`\B", "269487871"),
    ]);
}

#[test]
fn a_pdf_variable_keeps_its_value() {
    let level = r"\pdfvariable compresslevel";
    reads(&[
        (&format!("{level}=3 "), &format!("\\the{level}"), "3"),
        (&format!("{{\\global{level} 3 {level} 4 }}"), &format!("\\the{level}"), "3"),
        (&format!("\\advance{level} by 3 "), &format!("\\the{level}"), "3"),
        (r"\pdfvariable horigin 3pt \dimen1=\pdfvariable horigin ", r"\the\dimen1", "3.0pt"),
        (r"\pdfvariable pageattr{ab}", r"\the\pdfvariable pageattr", "ab"),
        ("", r"\the\pdfvariable pageheight", "0ageheight"),
        (r"\setbox0\vbox{\pdfvariable X\xdef\l{\ifhmode H\fi}\par}", r"\l", "H"),
    ]);
}

/// No format sets the backend's token lists. Of its numbers one may.
#[test]
fn a_format_leaves_the_backends_token_lists_empty() {
    if !installed() {
        return;
    }
    let cfg = Config { engine: Some(Engine::LuaTeX), ..crate::support::config() };
    let source = r"\documentclass{article}\edef\zq{[\the\pdfvariable pageattr][\the\pdfvariable pkmode]}\begin{document}\end{document}";
    let analysis = Machine::analyze(source, None, &cfg);
    assert_eq!(crate::support::body(&analysis, "zq"), "[][]");
}

#[test]
fn a_name_of_no_primitive_stays() {
    reads(&[(r"\def\zq{M}", r"[\primitive\zq][\primitive a]", "[M][a]")]);
}

#[test]
fn no_name_leaves_no_last_named_command() {
    let set = r"\expandafter\let\expandafter\x\csname ab\endcsname";
    reads(&[
        (set, r"[\expandafter\string\lastnamedcs]", r"[\ab]"),
        (&format!(r"{set}\setbox0\hbox{{\csname\endcsname}}"), r"[\expandafter\string\lastnamedcs]", "[]"),
    ]);
}

#[test]
fn a_local_penalty_parts_a_kerned_pair() {
    reads(&[(r"\setbox0\hbox{A\localbrokenpenalty=1 V}", r"\the\wd0", "15.00003pt")]);
}

#[test]
fn a_paragraph_end_closes_every_list_of_a_choice() {
    levels(
        Engine::PdfTeX,
        &[
            (r"$\mathchoice\par", "1"),
            (r"$\mathchoice{a\par", "1"),
            (r"$\mathchoice{a}{b\par", "1"),
            (r"$\mathchoice{a}{b}{c}{\par", "1"),
        ],
    );
}

#[test]
fn unless_makes_ifcondition_a_test() {
    let test = r"\unless\ifcondition";
    reads(&[
        (&format!(r"{test}\edef\r{{\the\currentiftype,\the\currentiflevel}}\fi"), r"\r", "-25,1"),
        (&format!(r"{test}\iffalse\def\r{{T}}\else\def\r{{F}}\fi"), r"\r\the\currentiflevel", "F1"),
    ]);
}

#[test]
fn a_chunk_lua_cannot_parse_does_nothing() {
    reads(&[(
        r"\count7=2 \directlua{lua.get_functions_table()[1]=function()tex.count[7]=3end}\luadef\zq=1 \zq",
        r"\the\count7",
        "2",
    )]);
}

/// etex.ch `\lastnodetype`: a character is 0, a ligature 7.
#[test]
fn a_character_uncovered_is_known() {
    let shown = r"\xdef\l{\the\lastnodetype}}";
    for (list, want) in
        [(r"A\kern1pt\unkern", "0"), (r"A\hskip1pt\unskip", "0"), (r"A{ }\unskip", "0"), (r"fi\hskip1pt\unskip", "7")]
    {
        let analysis = crate::umath::run(Engine::PdfTeX, &format!(r"\setbox0\hbox{{{list}{shown}"));
        assert_eq!(crate::support::body(&analysis, "l"), want, "{list}");
    }
}

#[test]
fn a_box_is_packed_with_its_own_boxmaxdepth() {
    let boxes = [
        (r"\vbox{\hbox{A}\boxmaxdepth=5pt\vskip1pt}", "7.83331pt"),
        (r"\vbox{\boxmaxdepth=5pt\hbox{A}}", "6.83331pt"),
        (r"\vbox{\hbox{g}\boxmaxdepth=1pt}", "5.24998pt"),
    ];
    for (list, want) in boxes {
        let analysis = crate::umath::run(Engine::PdfTeX, &format!(r"\setbox0{list}\edef\l{{\the\ht0}}"));
        assert_eq!(crate::support::body(&analysis, "l"), want, "{list}");
    }
}

#[test]
fn a_template_that_ends_in_a_test_is_no_relax() {
    let row = r"\setbox7\vbox{\halign{#\ifcat\relax\cr A\cr}\xdef\l{T}\else\xdef\l{F}\fi";
    assert_eq!(crate::support::body(&crate::umath::run(Engine::LuaTeX, row), "l"), "F");
}

#[test]
fn a_pdf_variable_expands_to_its_parameter() {
    let read = r"\the\pdfvariable compresslevel";
    reads(&[
        (r"\edef\zq{\pdfvariable compresslevel}\zq=4 ", read, "4"),
        (r"\edef\zq{\pdfvariable horigin x}", r"\meaning\zq", "macro:->[internal backend dimension] x"),
        (r"\setbox0\hbox{\noexpand\pdfvariable compresslevel=3 }", read, "0"),
        (r"\begingroup\pdfvariable compresslevel=5 \endgroup", read, "0"),
        (r"\expandafter\let\expandafter\zq\csname\pdfvariable compresslevel=3 \endcsname", read, "0"),
    ]);
}

#[test]
fn a_global_append_grows_the_groups_own_list_in_place() {
    let group = |text: &str| format!(r"\toks8={{c}}\begingroup{text}\endgroup");
    for (text, want) in [
        (r"\gtoksapp8{a}", "ca"),
        (r"\toks8={b}\gtoksapp8{a}", "c"),
        (r"\toks8={b}\gtokspre8{a}", "c"),
        (r"\toks8={}\gtoksapp8{a}", "a"),
        (r"\toks9={a}\toks8={}\gtokspre8\toks9 ", "c"),
        (r"\toks8={b}\toks7=\toks8 \gtoksapp8{d}", "bd"),
        (r"\toks8={b}\begingroup\gtoksapp8{a}\endgroup", "ba"),
    ] {
        reads(&[(&group(text), r"\the\toks8", want)]);
    }
}

#[test]
fn scantextokens_reads_its_text_line_by_line() {
    reads(&[
        (r"\catcode`\@=12 \scantextokens{\catcode`\@=11 \def\a@b{X}\xdef\zq{\a@b}}", r"\zq", "X"),
        (r"\scantextokens{\xdef\zq{\the\inputlineno}}", r"\zq", "1"),
        (r"\def\zz#1.{\def\zq{#1}}\scantextokens{\zz a}b.", r"\zq", "ab"),
        (r"\everyeof{E}\edef\zq{\scantextokens{ab }c}", r"\zq", "abc"),
    ]);
}

#[test]
fn patterns_are_too_late_after_a_second_pass() {
    let run = |before: &str| {
        let text = format!(r"{before}\patterns{{a1b}}");
        crate::umath::run(Engine::PdfTeX, &text).facts.diagnostics.iter().any(|d| d.message.contains("Too late"))
    };
    assert!(!run(""));
    assert!(run(r"\font\zf=cmr10 \setbox1\vbox{\hsize=0pt \zf A B\par}"));
    assert!(run(r"\setbox1\vbox{\parshape=2 1pt 2pt 3pt 4pt \indent\par}"));
    assert!(run(r"\setbox1\vbox{\parshape=2 1pt 2pt 3pt 4pt \nullfont 2 ]\par}"));
}

#[test]
fn a_special_takes_the_keyword_shipout() {
    reads(&[(r"\font\zf=cmr10 \setbox1\hbox{\zf\special shipout{abc}}", r"\the\wd1", "0.0pt")]);
}

#[test]
fn mathoption_ends_the_run_only_where_the_installed_luatex_does() {
    let engine = satex::project::config::Engine::LuaTeX;
    let Some(version) = satex::caches::programs::on_path(engine).map(|r| r.version) else { return };
    let cfg = Config { engine: Some(Engine::LuaTeX), kernel: Some(Kernel::None), ..crate::support::config() };
    let source =
        "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\$=3 \\setbox7=\\hbox{$\\mathoption old 1 $}\\def\\after{}";
    let analysis = Machine::analyze(source, None, &cfg);
    let reached = analysis.interner.lookup("after").is_some_and(|s| analysis.env.is_defined(s));
    assert_eq!(reached, version < 124, "LuaTeX {version}");
}
