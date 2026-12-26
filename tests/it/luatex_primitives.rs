//! LuaTeX's own primitives besides the `\Umath` parameters: each expected value is what
//! `luatex` (1.24, TeX Live 2026) printed for the same input.

use crate::support::installed;
use crate::umath::{read, sizes};
use satex::analysis::machine::Machine;
use satex::plugins::Kernel;
use satex::project::config::{Config, Engine};

/// Each text expands, after its source, to what luatex printed.
fn reads(cases: &[(&str, &str, &str)]) {
    let wrong: Vec<String> = cases
        .iter()
        .map(|(source, shown, want)| (source, shown, want, read(source, shown)))
        .filter(|(.., want, got)| got != *want)
        .map(|(source, shown, want, got)| format!("{source} => {shown}\n  luatex {want}\n  satex  {got}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// An attribute is a `\count` whose unset value is -"7FFFFFFF, and groups undo it.
#[test]
fn an_attribute_is_a_register() {
    reads(&[
        ("", r"\the\attribute5", "-2147483647"),
        (r"\attribute5=7 {\attribute5=8 }", r"\the\attribute5", "7"),
        (r"\attributedef\x=5 {\global\x=8 }", r"\the\attribute5", "8"),
    ]);
}

/// `\toksapp` and relatives add at either end, and the `e` forms expand a braced text only.
#[test]
fn token_lists_grow_at_both_ends() {
    reads(&[
        (r"\toks0{b}\toksapp0{c}\tokspre0{a}", r"\the\toks0", "abc"),
        (r"\toks0{b}{\gtoksapp0{c}\toksapp0{d}}", r"\the\toks0", "bc"),
        (r"\def\q{x}\toks0{}\etoksapp0{\q}\def\q{y}", r"\the\toks0", "x"),
        (r"\everypar{a}\toksapp\everypar{zz}", r"\the\everypar", "azz"),
    ]);
}

/// What `\toksapp0` takes is a text, a token parameter, or a register: LuaTeX drops the token where the register's
/// number should begin, and reads the number behind it. Fault pinned: `\toksapp7\toks8` ended satex's reading of the line.
#[test]
fn a_token_list_joined_from_a_register_drops_the_token_before_its_number() {
    let set = r"\toks0{q}\toks2{U}\toks7{a}\toks8{b}\toks12{T}\everypar{p}";
    let sources = [(r"\toks8 ", "ab"), (r"\everypar ", "ap"), ("12 ", "aU"), (r"\relax{Y}", "aq"), ("X", "aq")];
    for (source, want) in sources {
        assert_eq!(read(&format!("{set}\\toksapp7 {source}"), r"\the\toks7"), want, "{source}");
    }
}

/// `\boxdir` leaves `\afterassignment`'s token to the next assignment. Fault pinned: the token ran behind it.
#[test]
fn afterassignment_outlasts_boxdir() {
    reads(&[(
        r"\def\r{0}\def\a{\edef\r{\the\count1}}\count1=5 \setbox7=\hbox{}\afterassignment\a\boxdir7=TRT \count1=6 ",
        r"\r",
        "6",
    )]);
}

/// The order of infinity is the last one read, also inside an expression (tex.web § 447, `cur_order`). Fault pinned:
/// `plus\glueexpr7pt plus2fil\relax` stretched by 7pt.
#[test]
fn an_expression_leaves_its_order_of_infinity() {
    reads(&[
        (r"\skip8=1pt plus-\glueexpr7pt plus2fil*3/2\relax", r"\the\skip8", "1.0pt plus -10.5fil"),
        (r"\skip8=1pt plus\glueexpr7pt plus2fill+0pt plus 1fil\relax", r"\the\skip8", "1.0pt plus 7.0fil"),
        (r"\skip8=1pt plus\glueexpr7pt plus2fill minus 3pt\relax", r"\the\skip8", "1.0pt plus 7.0pt"),
        (r"\skip7=7pt plus 2fil\skip8=1pt plus\skip7", r"\the\skip8", "1.0pt plus 7.0pt"),
    ]);
}

/// LuaTeX reads `\Umathcode` as a number. Fault pinned: XeTeX's "Can't use \Umathcode as a number", and 0.
#[test]
fn a_math_code_is_a_number() {
    reads(&[
        (r"\Umathcode`\B=1 2 7 ", r"\the\Umathcode`\B", "35651591"),
        (r"\Udelcode`\B=1 2 ", r"\the\Udelcode`\B", "1056768"),
        (r"\Udelcode`\B=20 1114111 ", r"\the\Udelcode`\B", "289402880"),
    ]);
}

/// `\toksapp` is no assignment: `\afterassignment` waits for the next one.
#[test]
fn afterassignment_outlasts_toksapp() {
    reads(&[(r"\def\r{0}\def\a{\edef\r{\the\count1}}\count1=5 \afterassignment\a\toksapp0{b}\count1=6 ", r"\r", "6")]);
}

/// `\mathstyle` is the style's number, -1 outside a formula.
#[test]
fn mathstyle_outside_math() {
    reads(&[("", r"\mathstyle", "-1")]);
}

/// The parts of a math code: class, family and slot.
#[test]
fn the_parts_of_a_math_code() {
    reads(&[(r"\Umathcode`a=7 1 97 ", r"\Umathcharclass`a,\Umathcharfam`a,\Umathcharslot`a", "7,1,97")]);
}

/// A direction is one of four, by name or number, and any other number is 0.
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

/// A code by language is global, and `\hyphenationmin` is -1 where it was never set. Fault pinned: `\prehyphenchar`
/// was a parameter a group's end took back, the same for every language.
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

/// `\letcharcode` lets the active character, within the group.
#[test]
fn letcharcode_lets_the_active_character() {
    reads(&[(
        r"\catcode`\~=13 \def\x{\begingroup\lccode`\~=65 \lowercase{\endgroup\edef\r{\meaning~}}}\letcharcode65=b \x",
        r"\r",
        "the letter b",
    )]);
}

/// Assignments run while a text expands, and leave nothing in it.
#[test]
fn assignments_run_in_expansion() {
    reads(&[
        (r"\count1=1 ", r"\immediateassignment\advance\count1 by 4 \the\count1", "5"),
        ("", r"\immediateassigned{\def\q{A}\toks0{tt}\toksapp0{u}}\q\the\toks0", "Attu"),
        ("", r"\immediateassignment\relax\relax\count1=3 x", "x"),
    ]);
}

/// `\ifcondition` is nothing where it is read, and a conditional where one is skipped.
#[test]
fn ifcondition_counts_only_when_skipped() {
    reads(&[("", r"\ifcondition\iftrue T\else F\fi", "T"), ("", r"\iffalse\ifcondition\fi A\else B\fi C", "BC")]);
}

/// `\luadef` names a call, and only a protected one does not expand.
#[test]
fn luadef_names_a_call() {
    reads(&[
        (r"\luadef\x=1 ", r"\meaning\x", "expandable luacall 1"),
        (r"\protected\luadef\x=1 ", r"\meaning\x", "luacall 1"),
    ]);
}

/// A function satex cannot finish makes unknown what its own text may set, not all of Lua.
/// Bug pinned: LaTeX's `\__shipout_finalize_box:` is such a function, and microtype's Lua no
/// longer ran after it.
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

/// A chunk satex stops has still told LuaTeX what it told it before: a callback registered is found, by the engine's
/// own number, and a parameter set through `tex` is TeX's. Bugs pinned:
/// `callback.register` ended the run before it kept the name, so `callback.find` gave nil as sure, its numbers
/// counted from 1, and `tex.hsize = 65536` wrote a Lua field and left `\hsize`.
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
        // A callback that names the job as satex does changes nothing, so the chunk goes on.
        (
            r#"\directlua{callback.register("process_jobname", function(n) return n end) tex.count[7]=5}"#,
            r"\the\count7",
            "5",
        ),
        // The value is the parameter's, not the name's.
        (
            r#"\outputmode=1 \let\outputmode\undefined \directlua{tex.enableprimitives("", {"outputmode"})}"#,
            r"\the\outputmode",
            "1",
        ),
        (r#"\directlua{tex.enableprimitives("my", {"outputmode"})}\outputmode=1 "#, r"\the\myoutputmode", "1"),
        (r"", r#"\directlua{lua.setbytecode(9, function() tex.sprint("b") end) lua.bytecode[9]()}"#, "b"),
    ]);
}

/// LuaTeX leaves each `\par` out of the string it hands Lua, so a chunk may hold blank lines, and
/// `\luaescapestring` keeps it. Bug: luatexbase.sty's chunk with blank lines was a syntax error, the names it
/// assigns became unknown, `require` with them, and the run broke at `\begin{document}`.
#[test]
fn a_blank_line_in_a_chunk_is_no_error() {
    reads(&[
        (r"\def\x{a\par b}", r#"\directlua{tex.sprint(token.get_macro("x"))}"#, "ab"),
        ("", "\\directlua{local a=1\n\n tex.sprint(a) \\par tex.sprint(2)}", "12"),
        ("", r#"\directlua{tex.sprint(string.len("\luaescapestring{\par}"))}"#, "5"),
    ]);
}

/// LuaTeX's eTeX is 2.2 (pdfTeX's 2.6).
#[test]
fn versions() {
    reads(&[("", r"\the\eTeXversion\eTeXrevision", "2.2")]);
}

/// Saved boxes are numbered, and one is placed with its size, scaled to a length given.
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

/// The box commands by their LuaTeX names, and material that only LuaTeX has.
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

/// LuaTeX kerns and ligates when a list is packed, so whatever puts no node there leaves the word whole, a boundary
/// stops its ligatures alone, and a kern goes over `\-`. Fault pinned: `\clearmarks` and a boundary behind a command
/// cut the word off, and `\explicitdiscretionary` made the width unknown.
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

/// LuaTeX sets a math character in text without an error, in its family's font. Fault pinned: "Missing $ inserted".
#[test]
fn a_math_character_in_text_is_a_character() {
    if !installed() {
        return;
    }
    sizes(Engine::LuaTeX, &[(r"\mathchardef\zq=65 \zq V", "13.8889pt/6.83331pt/0.0pt")]);
    reads(&[(r"\mathchardef\zq=65 \setbox0\vbox{\zq\xdef\r{\ifhmode H\else M\fi}}", r"\r", "H")]);
}

/// The characters of math by name build what the characters build, and `\Uleft` with no
/// keyword is `\left`.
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

/// `tex.extraprimitives` names the primitives of the sets asked for, and ConTeXt's first Lua chunk (syst-ini.mkiv) asks
/// for `core`, `tex`, `etex` and `luatex`, enables them under two prefixes, replaces `tex.enableprimitives` and calls
/// `tex.permitmathobsolete`, all of which luatex 1.24 has (`hbox`, `directlua` and `protected` are in the set). Pins:
/// the call and `tex.permitmathobsolete` were unknown, so that chunk, and every `\ctxlua` after it, ran as unknown output.
/// `luatex -ini`: 65 names in `etex`, none in `omega`. A primitive is enabled where the name means nothing, so a
/// `\let` name keeps its meaning, and a name that starts with the prefix gets no second one.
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

/// The group level behind each start of a formula, which a "Missing { inserted" raises. `\L` keeps it in `\l`.
fn levels(engine: Engine, cases: &[(&str, &str)]) {
    for (formula, want) in cases {
        let source = format!(r"\def\L{{\xdef\l{{\the\currentgrouplevel}}}}\setbox7\hbox{{{formula}\L");
        let analysis = crate::umath::run(engine, &source);
        assert_eq!(crate::support::body(&analysis, "l"), *want, "{formula}");
    }
}

/// `\Uroot` reads a degree, then a radicand, each a character or a group, "Missing {" where there is none. Fault pinned:
/// the radicand was never asked for.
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

/// `\Umathaccent` and XeTeX's radicals take an operand as `\mathaccent` and `\radical` do. Fault pinned: none was asked
/// for, so no `{` was put in.
#[test]
fn a_unicode_accent_or_radical_takes_an_operand() {
    let accent = [(r"$\Umathaccent 0 0 1 ", "3"), (r"$\Umathaccent 0 0 1 a", "2")];
    levels(Engine::LuaTeX, &accent);
    levels(Engine::XeTeX, &accent);
    levels(Engine::XeTeX, &[(r"$\XeTeXradical 0 1 ", "3"), (r"$\Uradical 0 1 ", "3"), (r"$\Uradical 0 1 a", "2")]);
}

/// `\Ustartmath` in a formula is an error, and ends the formula as a stop does. Fault pinned: the formula went on.
#[test]
fn a_formula_started_in_a_formula_ends_it() {
    levels(Engine::LuaTeX, &[(r"$\Ustartmath", "1"), (r"\Ustartmath\Ustartmath", "1")]);
}

/// The second fraction of a list ("Ambiguous") drops two tokens for its delimiters: here a `}` and a `{`. Fault pinned:
/// it read three delimiters, each with an error.
#[test]
fn an_ambiguous_fraction_drops_two_tokens() {
    levels(Engine::LuaTeX, &[(r"${A\over B\Uskewedwithdelims..", "3"), (r"${A\over B\Uskewedwithdelims\relax}{", "3")]);
}

/// LuaTeX keeps one delimiter code, whichever primitive wrote it, family and character masked (textcodes.c). Fault
/// pinned: `\delcode` read 0 behind `\Udelcode`, and `\Udelcodenum` stored a TeX82 code.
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

/// `\pdfvariable` sets and reads the variable its name says, and leaves a name of none in the input. Fault pinned: any
/// letters were taken for a name, and no value was kept.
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

/// `\primitive` before a name of no primitive leaves it ("Missing primitive name"). Fault pinned: the name was gone.
#[test]
fn a_name_of_no_primitive_stays() {
    reads(&[(r"\def\zq{M}", r"[\primitive\zq][\primitive a]", "[M][a]")]);
}

/// `\csname\endcsname` names nothing for `\lastnamedcs`. Fault pinned: it gave `\csname\endcsname` itself.
#[test]
fn no_name_leaves_no_last_named_command() {
    let set = r"\expandafter\let\expandafter\x\csname ab\endcsname";
    reads(&[
        (set, r"[\expandafter\string\lastnamedcs]", r"[\ab]"),
        (&format!(r"{set}\setbox0\hbox{{\csname\endcsname}}"), r"[\expandafter\string\lastnamedcs]", "[]"),
    ]);
}

/// `\localbrokenpenalty` puts a node into the line, past which no kern goes: `AV` is not kerned.
#[test]
fn a_local_penalty_parts_a_kerned_pair() {
    reads(&[(r"\setbox0\hbox{A\localbrokenpenalty=1 V}", r"\the\wd0", "15.00003pt")]);
}

/// A `\par` in a `\mathchoice` list closes each list left ("Missing } inserted"), then the formula and its box (tex.web
/// §§ 1047, 1064, 1174). Fault pinned: the second list stayed open.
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

/// `\unless` before `\ifcondition` makes it a true test of its own: `\fi` closes one conditional, the other stays.
/// Fault pinned: both arms were read.
#[test]
fn unless_makes_ifcondition_a_test() {
    let test = r"\unless\ifcondition";
    reads(&[
        (&format!(r"{test}\edef\r{{\the\currentiftype,\the\currentiflevel}}\fi"), r"\r", "-25,1"),
        (&format!(r"{test}\iffalse\def\r{{T}}\else\def\r{{F}}\fi"), r"\r\the\currentiflevel", "F1"),
    ]);
}

/// A Lua chunk that does not parse runs nothing, and LuaTeX goes on. Fault pinned: what it might have done was unknown.
#[test]
fn a_chunk_lua_cannot_parse_does_nothing() {
    reads(&[(
        r"\count7=2 \directlua{lua.get_functions_table()[1]=function()tex.count[7]=3end}\luadef\zq=1 \zq",
        r"\the\count7",
        "2",
    )]);
}

/// What `\unskip` and `\unkern` uncover is the character it was (etex.ch `\lastnodetype`: 0, a ligature 7).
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

/// `\boxmaxdepth` set in a box is the one it is packed with (tex.web § 1086). Fault pinned: such a box's size was unknown.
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

/// In LuaTeX the end of a `v` part is a command no token's category equals: `\ifcat\relax` is false there.
#[test]
fn a_template_that_ends_in_a_test_is_no_relax() {
    let row = r"\setbox7\vbox{\halign{#\ifcat\relax\cr A\cr}\xdef\l{T}\else\xdef\l{F}\fi";
    assert_eq!(crate::support::body(&crate::umath::run(Engine::LuaTeX, row), "l"), "F");
}

/// `\pdfvariable ⟨name⟩` expands to a token that is the parameter: an `\edef` keeps it, `\noexpand` stops it. Fault
/// pinned: it ran as a command, so the text held `\pdfvariable` and the letters.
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

/// `\gtoksapp` and `\gtokspre` grow a list where it stands if the group itself set it and no other register shares it:
/// the group's end undoes that. Fault pinned: they always wrote globally.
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

/// `\scantextokens` reads its text as it goes: a category it sets holds for its rest, and line 1 is its first. Its end
/// ends no argument and reads no `\everyeof`. Fault pinned: the whole text was made tokens first.
#[test]
fn scantextokens_reads_its_text_line_by_line() {
    reads(&[
        (r"\catcode`\@=12 \scantextokens{\catcode`\@=11 \def\a@b{X}\xdef\zq{\a@b}}", r"\zq", "X"),
        (r"\scantextokens{\xdef\zq{\the\inputlineno}}", r"\zq", "1"),
        (r"\def\zz#1.{\def\zq{#1}}\scantextokens{\zz a}b.", r"\zq", "ab"),
        (r"\everyeof{E}\edef\zq{\scantextokens{ab }c}", r"\zq", "abc"),
    ]);
}

/// tex.web §§ 891, 960: once a paragraph needed its second pass, `\patterns` is too late and skips its text. Fault
/// pinned: the patterns were taken still.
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

/// `\special` takes the keyword `shipout` before its text. Fault pinned: the keyword and the text were typeset.
#[test]
fn a_special_takes_the_keyword_shipout() {
    reads(&[(r"\font\zf=cmr10 \setbox1\hbox{\zf\special shipout{abc}}", r"\the\wd1", "0.0pt")]);
}

/// LuaTeX 1.22 reads `old⟨number⟩` and typesets any other text, 1.24 ends the run.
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
