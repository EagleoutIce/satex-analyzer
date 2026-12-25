//! LuaTeX's own primitives besides the `\Umath` parameters: each expected value is what
//! `luatex` (1.24, TeX Live 2026) printed for the same input.

use crate::support::installed;
use crate::umath::{read, sizes};
use satex::project::config::Engine;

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

/// A code by language is global, and `\hyphenationmin` is -1 where it was never set.
#[test]
fn hyphenation_codes_belong_to_a_language() {
    reads(&[
        (r"{\hjcode`a=`b }", r"\the\hjcode`a", "98"),
        (r"\hyphenationmin=4 ", r"\the\hyphenationmin", "4"),
        (r"\hyphenationmin=4 \language3 ", r"\the\hyphenationmin", "-1"),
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
