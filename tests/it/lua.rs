use crate::support::{analyze_latex, defined, installed, undefined};
use satex::analysis::facts::Code;
use satex::analysis::machine::{Analysis, Machine};
use satex::engine::builtins::{LoadKind, OccKind};
use satex::plugins::Kernel;
use satex::project::config::{Config, Engine};

fn primitives(source: &str) -> Analysis {
    let cfg = Config { engine: Some(Engine::LuaTeX), kernel: Some(Kernel::None), ..crate::support::config() };
    // initex has no grouping characters.
    let source = format!("\\catcode`\\{{=1 \\catcode`\\}}=2 {source}");
    Machine::analyze(&source, None, &cfg)
}

#[test]
fn a_printed_literal_is_read_back() {
    let analysis = primitives(
        // An undefined `\\` would expand to nothing, as in LuaTeX, so `\string` writes the backslash into Lua.
        r"\directlua{tex.print('\string\\def\string\\hello{world}') tex.sprint('\string\\def\string\\two{2}')}
\hello",
    );
    assert!(defined(&analysis, "hello"));
    assert!(defined(&analysis, "two"));
    let chunk = analysis.facts.occurrences.iter().find(|o| o.kind == OccKind::Lua).expect("recorded");
    assert!(chunk.key.starts_with("tex.print"), "{}", chunk.key);
}

#[test]
fn an_extension_reads_its_general_texts() {
    let analysis = primitives(
        r"\outputmode=1 \pdfextension glyphtounicode{A}{0041}\pdfextension info{/T (x)}\ifvmode\def\stays{}\fi",
    );
    assert!(defined(&analysis, "stays"));
}

#[test]
fn a_conditional_print_is_a_gap_not_a_guess() {
    let analysis = primitives(r"\directlua{if os.clock() > 1 then tex.print('\string\\def\string\\a{}') end}");
    assert!(!undefined(&analysis, "a") && !defined(&analysis, "a"));
}

/// A box's node is known to be there and to be itself, and nothing else of it is known.
#[test]
fn a_box_lua_only_hands_on_stays_as_it_was() {
    let after = |code: &str| {
        let analysis = primitives(&format!(
            r"\setbox1\hbox{{a}}\directlua{{local n, void = tex.getbox(1), tex.box[2] {code} tex.sprint('\string\\def\string\\a{{}}')}}"
        ));
        defined(&analysis, "a")
    };
    assert!(after("local m = (function(...) return ... end)(n) if not (m == n) or void then tex.setbox(1, m) end"));
    for unsure in ["if tex.getbox(1) == n then end", "n.width = 1", "tex.box[1] = nil"] {
        assert!(!after(unsure), "{unsure}");
    }
}

/// Nil for a key that is not there changes nothing, so a run may do it after a test of an unknown.
#[test]
fn a_nil_for_a_missing_key_ends_no_run() {
    let after = |code: &str| {
        let ends = r"tex.sprint('\string\\def\string\\a{}')";
        defined(
            &primitives(&format!(r"\directlua{{t = {{}}}}\directlua{{if os.clock() > 1 then end {code} {ends}}}")),
            "a",
        )
    };
    assert!(after("t.x = nil"));
    assert!(!after("t.x = 1"));
}

/// LaTeX hands each page to a Lua callback: with none registered the page and its breaks stay known.
#[test]
fn a_page_lualatex_ships_out_is_followed() {
    if !installed() {
        return;
    }
    let cfg = Config { engine: Some(Engine::LuaHBTeX), ..crate::support::config() };
    let source = r"\documentclass{article}\begin{document}Text.\end{document}";
    let analysis = Machine::analyze(source, None, &cfg);
    assert_eq!(analysis.forks, 0);
}

#[test]
fn a_stopped_run_leaves_the_functions_it_does_not_write() {
    let source = |write: &str| {
        format!(
            r"\directlua{{lua.get_functions_table()[1] = function() tex.sprint('\string\\def\string\\old{{}}') end}}
\directlua{{local t = lua.get_functions_table() if os.clock() > 1 then end {write} end}}
\luafunction1 "
        )
    };
    let kept = ["t[2] = print", "(t)[2] = print", "(lua.get_functions_table())[2] = print"];
    for write in kept {
        let analysis = primitives(&source(&format!("do {write}")));
        assert!(defined(&analysis, "old"), "{write}");
    }
    for write in ["do t[1] = print", "do local k = tex.count[1] t[k] = print", "for k = 1, 2 do t[k] = print end do"] {
        let analysis = primitives(&source(write));
        assert!(!defined(&analysis, "old"), "{write}");
    }
}

#[test]
fn a_function_number_ltluatex_hands_out_is_no_other_function() {
    let analysis = primitives(
        r"\directlua{lua.get_functions_table()[1] = function() tex.sprint('\string\\def\string\\old{}') end}
\directlua{local last = 1
  local function new_luafunction() last = last + 1 lua.get_functions_table()[last] = false return last end
  if os.clock() > 1 then end
  local new = new_luafunction() lua.get_functions_table()[new] = print}
\luafunction1 ",
    );
    assert!(defined(&analysis, "old"));
}

#[test]
fn a_font_lua_makes_takes_the_next_number() {
    if !crate::support::installed() {
        return;
    }
    let cfg = Config { engine: Some(Engine::LuaHBTeX), ..crate::support::config() };
    let source = r"\documentclass{article}\directlua{made = font.define{name = 'x'}}\font\later=cmr9\relax
\directlua{if font.id('later') == made + 1 then tex.sprint('\string\\def\string\\after{}') end}\begin{document}\end{document}";
    let analysis = Machine::analyze(source, None, &cfg);
    assert!(defined(&analysis, "after"));
}

#[test]
fn what_only_makes_a_value_of_an_unknown_one_runs_on() {
    let ends = |code: &str| {
        let analysis = primitives(&format!(r"\directlua{{{code} tex.sprint('\string\\def\string\\end{{}}')}}"));
        defined(&analysis, "end")
    };
    for code in [
        "local s = string.format('at', os.clock())",
        "local a, b = string.find(tostring(os.clock()), ':', 1, true)",
        "local s = status.filename .. tostring(os.clock())",
        "node.write(node.new('whatsit', 'special'))",
        "local r = status.readstate or status",
        "local r = string.match(tostring(os.clock()), 'x')",
    ] {
        assert!(ends(code), "{code}");
    }
    let tested = "if string.find(tostring(os.clock()), 'x') then tex.sprint('\\string\\\\def\\string\\\\a{}') end";
    let analysis = primitives(&format!(r"\directlua{{{tested}}}"));
    assert!(!defined(&analysis, "a") && !undefined(&analysis, "a"));
    assert!(!ends("local t = {string.find(tostring(os.clock()), 'x')}"), "how many values is unknown");
}

#[test]
fn a_file_is_found_by_the_format_lua_names() {
    if !crate::support::installed() {
        return;
    }
    let analysis = primitives(
        r"\directlua{local f = io.open(kpse.find_file('tex.pro', 'PostScript header')) or os.exit(1)
  if f:read('a'):find('TeXDict') then tex.sprint('\string\\def\string\\read{}') end
  if not kpse.find_file('tex.pro') then tex.sprint('\string\\def\string\\input{}') end}
\directlua{if kpse.find_file('no-such-file', 'map') then tex.sprint('\string\\def\string\\map{}') end}",
    );
    assert!(defined(&analysis, "read") && defined(&analysis, "input"));
    assert!(!defined(&analysis, "map") && !undefined(&analysis, "map"), "maps have folders of their own");
}

#[test]
fn lua_reads_no_file_outside_through_the_tex_tree() {
    if !crate::support::installed() {
        return;
    }
    // Not in the temporary directory: on Windows it may be on another drive, where no `..` leads.
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/it/lua.rs");
    assert!(file.is_file());
    let outside = crate::support::tex_path(&file);
    let outside = outside.split_once(":/").map_or(outside.trim_start_matches('/'), |(_, path)| path);
    let analysis = primitives(&format!(
        r"\directlua{{local tree = kpse.find_file('tex.pro', 'PostScript header'):match('.*/')
  local f = io.open(tree .. tree:gsub('[^/]+', '..'):sub(2) .. '{outside}')
  tex.sprint(f and '\string\\def\string\\read{{}}' or '\string\\def\string\\none{{}}')}}"
    ));
    assert!(!defined(&analysis, "read") && !defined(&analysis, "none"), "whether it is there stays unknown");
}

#[test]
fn a_run_is_not_safer() {
    let analysis =
        primitives(r"\directlua{if status.safer_option == 0 then tex.print('\string\\def\string\\a{}') end}");
    assert!(defined(&analysis, "a"));
}

#[test]
fn the_argument_is_expanded_first() {
    let analysis = primitives("\\def\\name{greet}\\directlua{local s = \"\\name\"}");
    let chunk = analysis.facts.occurrences.iter().find(|o| o.kind == OccKind::Lua).unwrap();
    assert_eq!(chunk.key, "local s = \"greet\"");
}

#[test]
fn required_modules_are_dependencies() {
    let dir = crate::support::tmp_root().join(format!("satex-lua-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("mylib.lua"), "local helper = require('myhelper')\nreturn {}\n").unwrap();
    std::fs::write(dir.join("myhelper.lua"), "return 1\n").unwrap();
    let path = dir.join("doc.tex");
    let source = "\\catcode`\\{=1 \\catcode`\\}=2 \\directlua{require(\"mylib\") local lpeg = require('lpeg')}";
    std::fs::write(&path, source).unwrap();
    let cfg = Config { engine: Some(Engine::LuaTeX), kernel: Some(Kernel::None), ..crate::support::config() };
    let analysis = Machine::analyze(source, Some(&path), &cfg);
    let lua: Vec<(&str, bool)> = analysis
        .facts
        .loads
        .iter()
        .filter(|l| l.kind == LoadKind::Lua)
        .map(|l| (l.name.as_str(), l.path.is_some()))
        .collect();
    assert!(lua.contains(&("mylib", true)));
    assert!(lua.contains(&("myhelper", true)), "followed into mylib.lua: {lua:?}");
    assert!(!lua.iter().any(|(name, _)| *name == "lpeg"), "lpeg is built in");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn catcode_tables_switch_the_regime_locally() {
    let analysis = primitives(
        "\\catcode`\\@=12 \\catcode`\\@=11 \\savecatcodetable 7 \\catcode`\\@=12 \
         \\begingroup\\catcodetable 7 \\gdef\\my@name{}\\endgroup",
    );
    assert!(defined(&analysis, "my@name"), "table 7 has @ as a letter");
}

#[test]
fn luaescapestring_escapes_for_a_lua_string() {
    let analysis = primitives("\\directlua{local s = \"\\luaescapestring{a\"b}\"}");
    let chunk = analysis.facts.occurrences.iter().find(|o| o.kind == OccKind::Lua).unwrap();
    assert_eq!(chunk.key, "local s = \"a\\\"b\"");
}

#[test]
fn luacode_environments_keep_the_stream_in_step() {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let source = "% !TeX program = lualatex\n\\documentclass{article}\n\\usepackage{luacode}\n\
\\begin{luacode}\nlocal x = \"{}\"\ntex.print(\"\\\\gdef\\\\fromlua{1}\")\n\\end{luacode}\n\
\\begin{luacode*}\nlocal y = \"}{\" -- % braces and percent are other here\ntex.print(\"\\\\gdef\\\\starred{2}\")\n\\end{luacode*}\n\
\\begin{document}\n\\fromlua\n\\end{document}\n";
    let analysis = analyze_latex(source);
    assert_eq!(analysis.plugins.engine, Engine::LuaTeX);
    // `tex.print` runs inside the environment's group, hence `\gdef`.
    assert!(defined(&analysis, "fromlua"));
    assert!(defined(&analysis, "starred"), "the comment ends at the line end the body keeps");
    let mismatched: Vec<_> = analysis
        .facts
        .diagnostics
        .iter()
        .filter(|d| d.span.file == analysis.main_file)
        .filter(|d| matches!(d.code.as_str(), "environment-mismatch" | "unbalanced-argument" | "unbalanced-file"))
        .map(|d| d.message.clone())
        .collect();
    assert!(mismatched.is_empty(), "{mismatched:?}");
}

#[test]
fn scantextokens_has_no_end_of_line_or_file() {
    // luatex: `abXcd|abXcdXE`
    let analysis = primitives(
        "\\everyeof{E}\\endlinechar`X \\newlinechar`| \\edef\\a{\\scantextokens{ab|cd}}\\edef\\b{\\scantokens{ab|cd}}\\endlinechar13 \\edef\\out{\\a|\\b}",
    );
    let out = analysis.facts.defs.iter().rev().find(|d| analysis.interner.name(d.name) == "out").unwrap();
    let text = satex::engine::tex::detokenize(&out.mac.as_ref().unwrap().replacement_text, &analysis.interner);
    assert_eq!(text, "abXcd|abXcdXE");
}

#[test]
fn module_makes_the_table_a_chunk_writes_its_globals_to() {
    // lualatex: `foo.bar,foo.,1,true,1,false,name conflict for module 'string.format'|nil,2,nil,true`
    let analysis = primitives(
        r"\directlua{module('foo.bar', package.seeall) x = 1
            local ok, e = pcall(module, 'string.format')
            tex.sprint('\string\\def\string\\first{' .. table.concat({_NAME, _PACKAGE, foo.bar.x,
                tostring(package.loaded['foo.bar'] == _M), x, tostring(ok), e}, ',') .. '}')}
          \directlua{local print = tex.sprint module('baz') y = 2
            print('\string\\def\string\\inner{' .. y .. '}')}
          \directlua{tex.sprint('\string\\def\string\\second{' .. table.concat({tostring(x), baz.y, tostring(baz.tex),
                tostring(foo.bar.tex == tex)}, ',') .. '}')}",
    );
    let text = |name: &str| {
        let def = analysis.facts.defs.iter().rev().find(|d| analysis.interner.name(d.name) == name).unwrap();
        satex::engine::tex::detokenize(&def.mac.as_ref().unwrap().replacement_text, &analysis.interner)
    };
    assert_eq!(text("first"), "foo.bar,foo.,1,true,1,false,name conflict for module 'string.format'");
    assert_eq!(text("inner"), "2");
    assert_eq!(text("second"), "nil,2,nil,true");
}

#[test]
fn a_control_character_in_a_printed_string_ends_no_line() {
    // lualatex: `a^^Jb`, and `a d`, as the character 13 has category 5.
    for (print, expected) in [("a\\string\\nb}", "a^^Jb"), ("a\\string\\rb}", "a d")] {
        for call in ["tex.sprint", "tex.print"] {
            let analysis = primitives(&format!("\\directlua{{{call}('\\string\\\\def\\string\\\\x{{{print}')}}d}}"));
            let x = analysis.facts.defs.iter().rev().find(|d| analysis.interner.name(d.name) == "x").unwrap();
            let text = satex::engine::tex::detokenize(&x.mac.as_ref().unwrap().replacement_text, &analysis.interner);
            assert_eq!(text, expected, "{call}");
        }
    }
}

#[test]
fn the_token_library_defines_what_lua_runs() {
    let analysis = primitives(
        "\\directlua{local set_lua = token.setlua or token.set_lua \
         local functions = lua.get_functions_table() \
         local function luacmd(name, id, func) if not token.is_defined(name) then set_lua(name, id) end functions[id] = func end \
         luacmd('texfilesize', 1, function() local n = token.scan_string() end) \
         luacmd('relax', 2, function() end) \
         token.set_macro(\"direct\", \"x\")}\
         \\edef\\out{\\texfilesize{a}b}",
    );
    let meaning = |name: &str| analysis.env.meaning(analysis.interner.lookup(name).expect("interned"));
    assert!(matches!(meaning("direct"), satex::engine::tex::Meaning::Macro(_)));
    assert!(matches!(
        meaning("texfilesize"),
        satex::engine::tex::Meaning::Primitive(satex::engine::builtins::Primitive::LuaCall { id: 1, .. })
    ));
    assert!(!matches!(
        meaning("relax"),
        satex::engine::tex::Meaning::Primitive(satex::engine::builtins::Primitive::LuaCall { .. })
    ));
    let out = analysis.facts.defs.iter().rev().find(|d| analysis.interner.name(d.name) == "out").unwrap();
    let text = satex::engine::tex::detokenize(&out.mac.as_ref().unwrap().replacement_text, &analysis.interner);
    assert_eq!(text, "b");
}

#[test]
fn a_chunk_runs_loops_tables_and_string_format() {
    let analysis = primitives(
        "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\%=12 \\directlua{local t = {} for i = 1, 3 do t[#t + 1] = string.format('%d', i * i) end \
         tex.sprint('\\string\\\\def\\string\\\\squares{' .. table.concat(t, ',') .. '}')}",
    );
    let out = analysis.facts.defs.iter().rev().find(|d| analysis.interner.name(d.name) == "squares").expect("defined");
    let text = satex::engine::tex::detokenize(&out.mac.as_ref().unwrap().replacement_text, &analysis.interner);
    assert_eq!(text, "1,4,9");
}

#[test]
fn a_test_of_an_unknown_value_is_unknown() {
    let analysis =
        primitives("\\directlua{local t = type(os.getenv('SATEX_HIDDEN')) if t then tex.sprint(t) end}\\edef\\out{x}");
    assert!(analysis.facts.diagnostics.iter().any(|d| d.code == Code::LuaOutput));
    let source = |test: &str| {
        format!(
            "\\directlua{{if {test} then tex.print('\\string\\\\gdef\\string\\\\a{{}}') else tex.print('\\string\\\\gdef\\string\\\\b{{}}') end}}"
        )
    };
    assert!(defined(&primitives(&source("1 > 0")), "a"));
    let analysis = primitives(&source("type(os.clock()) == 'number'"));
    for name in ["a", "b"] {
        assert!(!undefined(&analysis, name) && !defined(&analysis, name), "\\{name}");
    }
    assert!(analysis.facts.diagnostics.iter().any(|d| d.code == Code::LuaOutput));
    for test in ["os.clock() + 1", "os.clock() == 0", "not os.clock()", "os.clock() < 2", "status.cs_count"] {
        let analysis = primitives(&source(test));
        for name in ["a", "b"] {
            assert!(!undefined(&analysis, name) && !defined(&analysis, name), "{test}: \\{name}");
        }
    }
}

#[test]
fn a_file_a_program_may_have_written_is_not_surely_missing() {
    let run = |before: &str| {
        let source = format!(
            "\\catcode`\\{{=1 \\catcode`\\}}=2 {before}\\directlua{{if kpse.find_file('no-such-file.tex') then tex.print('\\string\\\\gdef\\string\\\\a{{}}') else tex.print('\\string\\\\gdef\\string\\\\b{{}}') end}}"
        );
        let shell = Some(satex::project::config::ShellEscape::Full);
        let (engine, kernel) = (Some(Engine::LuaTeX), Some(Kernel::None));
        let cfg = Config { engine, kernel, shell_escape: shell, ..crate::support::config() };
        Machine::analyze(&source, None, &cfg)
    };
    let analysis = run("");
    assert!(undefined(&analysis, "a") && defined(&analysis, "b"));
    let analysis = run("\\immediate\\write18{make-files}");
    assert!(!defined(&analysis, "b"), "the program may have made the file");
}

#[test]
fn the_code_tables_are_written_from_lua() {
    let analysis = primitives(
        r"\directlua{tex.setlccode(65, 66) tex.setuccode('global', 66, 67, 68) tex.setsfcode(65, 1234)
tex.setmathcode(65, {7, 1, 120}) tex.setdelcode(40, 0, 40, 3, 0) tex.sprint('\string\\def\string\\ran{}')}
\ifnum\lccode65=66 \def\a{}\fi \ifnum\uccode66=67 \def\b{}\fi \ifnum\lccode66=68 \def\c{}\fi
\ifnum\sfcode65=1234 \def\d{}\fi \ifnum\Umathcodenum65=31457400 \def\e{}\fi
\ifnum\delcode40=164608 \def\f{}\fi",
    );
    for name in ["ran", "a", "b", "c", "d", "e", "f"] {
        assert!(defined(&analysis, name), "{name}");
    }
}

#[test]
fn md5_sums() {
    let analysis = primitives(
        r"\directlua{local s = md5.sum('a') if string.len(s) == 16 and string.byte(s) == 12 then tex.print('\string\\def\string\\a{}') end}",
    );
    assert!(defined(&analysis, "a"));
}

#[test]
fn a_library_function_satex_lacks_is_not_an_error_pcall_catches() {
    for call in ["tex.linebreak", "pdf.getpos", "font.getfont, 1"] {
        let source = format!(
            "\\directlua{{if pcall({call}) then tex.print('\\string\\\\gdef\\string\\\\a{{}}') else tex.print('\\string\\\\gdef\\string\\\\b{{}}') end}}"
        );
        let analysis = primitives(&source);
        for name in ["a", "b"] {
            assert!(!undefined(&analysis, name) && !defined(&analysis, name), "{call}: \\{name}");
        }
        assert!(analysis.facts.diagnostics.iter().any(|d| d.code == Code::LuaOutput), "{call}");
    }
    let analysis =
        primitives("\\directlua{if node.no_such_field == nil then tex.print('\\string\\\\gdef\\string\\\\c{}') end}");
    assert!(defined(&analysis, "c"));
}

#[test]
fn an_upper_case_magic_comment_selects_the_engine() {
    for magic in ["% !TEX program = xelatex", "% !TeX TS-program = XeLaTeX"] {
        let source = format!("{magic}\n\\relax\n");
        let engine = satex::plugins::Plugins::sniff_engine(&crate::support::config(), &source);
        assert_eq!(engine, Engine::XeTeX, "{magic}");
    }
}

/// LuaTeX has 65536 registers of each kind (LuaTeX manual § 2.4).
#[test]
fn a_register_number_past_etex_names_one_register() {
    let analysis = primitives(
        r"\count0=0 \count10=272 \global\count65501=1000
\ifnum\count65501=1000 \def\ok{}\fi
\ifnum\count0=0 \def\zero{}\fi
\ifnum\count10=272 \def\kept{}\fi",
    );
    assert!(defined(&analysis, "ok"));
    assert!(defined(&analysis, "zero"));
    assert!(defined(&analysis, "kept"));
    assert!(!analysis.facts.diagnostics.iter().any(|d| d.code == Code::BadRegisterCode));
}

/// LuaTeX's case codes reach all of Unicode (LuaTeX manual § 2.2).
#[test]
fn a_case_code_past_255_is_valid_under_luatex() {
    let analysis = primitives(
        r"\lccode256=256 \ifnum\lccode256=256 \def\ok{}\fi \lccode`\A=`\a \ifnum\lccode`\A=`\a \def\still{}\fi",
    );
    assert!(defined(&analysis, "ok"));
    assert!(defined(&analysis, "still"));
    let codes: Vec<&str> = analysis.facts.diagnostics.iter().map(|d| d.code.as_str()).collect();
    assert!(!codes.contains(&"invalid-code"), "{codes:?}");
}

#[test]
fn lua_run_off_leaves_the_output_unknown() {
    let source = "\\directlua{tex.print('\\string\\\\gdef\\string\\\\a{}')}";
    assert!(defined(&primitives(source), "a"));
    let mut cfg = Config { engine: Some(Engine::LuaTeX), kernel: Some(Kernel::None), ..crate::support::config() };
    cfg.lua.run = false;
    let analysis = Machine::analyze(&format!("\\catcode`\\{{=1 \\catcode`\\}}=2 {source}"), None, &cfg);
    assert!(!undefined(&analysis, "a") && !defined(&analysis, "a"), "it may define it");
    assert!(analysis.facts.diagnostics.iter().any(|d| d.code == Code::LuaOutput));
}

#[test]
fn what_a_stopped_run_may_have_set_is_not_the_old_value() {
    let old = |body: &str, test: &str, change: &dyn Fn(&mut Config)| {
        let mut cfg = Config { engine: Some(Engine::LuaTeX), kernel: Some(Kernel::None), ..crate::support::config() };
        change(&mut cfg);
        let source = format!(
            r"\catcode`\{{=1 \catcode`\}}=2 \def\yes{{\let\flag\iftrue}}\let\flag\iffalse
\count5=1 \dimen5=1pt \toks5={{a}}\countdef\n=6 \n=1 \skip5=1pt \attribute5=1 \hsize=1pt
\directlua{{local function yes() tex.sprint('\string\\yes') end m = {{}}
function m.ask() if tex.linebreak() then yes() end end
function m.set() local g = tex.linebreak() tex.count[5] = 2 tex.count.n = 2 end
lua.get_functions_table()[1] = function() m.ask() end}}
\luadef\ask=1 {body} {test}\def\old{{}}\fi"
        );
        defined(&Machine::analyze(&source, None, &cfg), "old")
    };
    let as_is = |_: &mut Config| {};
    let stop = "local g = tex.linebreak()";
    for (body, test) in [
        (r"\directlua{m.ask()}".to_string(), r"\flag\else"),
        (r"\ask".to_string(), r"\flag\else"),
        (r"\directlua{m['ask']()}".to_string(), r"\flag\else"),
        (r"\directlua{m.set()}".to_string(), r"\ifnum\count5=1 "),
        (r"\directlua{m.set()}".to_string(), r"\ifnum\n=1 "),
        (format!(r"\directlua{{{stop} tex.setcount('global', 'n', 2)}}"), r"\ifnum\n=1 "),
        (format!(r"\directlua{{{stop} for i = 1, 9 do tex.dimen[i] = 2 end}}"), r"\ifdim\dimen5=1pt "),
        (format!(r"\directlua{{{stop} tex.setattribute(5, 2)}}"), r"\ifnum\attribute5=1 "),
        (format!(r"\directlua{{{stop} tex.hsize = 2}}"), r"\ifdim\hsize=1pt "),
        (format!(r"\directlua{{{stop} tex.setcatcode(64, 11)}}"), r"\ifnum\catcode`\@=12 "),
    ] {
        assert!(!old(&body, test, &as_is), "{body} {test}");
    }
    let reasons: [(&str, &str, &dyn Fn(&mut Config)); 4] = [
        ("run", "", &|cfg| cfg.lua.run = false),
        ("depth", "", &|cfg| cfg.lua.depth = 0),
        ("steps", "for i = 1, 100000000 do end", &|cfg| cfg.lua.steps = 1000),
        ("memory", "local s = string.rep('a', 100000000)", &|cfg| cfg.lua.memory = bytesize::ByteSize::mib(8)),
    ];
    for (name, work, change) in reasons {
        let body = format!(r"\directlua{{{work} tex.count[5] = 2 tex.sprint('\string\\yes')}}");
        for test in [r"\ifnum\count5=1 ", r"\flag\else"] {
            assert!(!old(&body, test, change), "{name}: {test}");
        }
    }
    assert!(old(r"\directlua{m.ask()}", r"\ifnum\count5=1 ", &as_is), "m.set is not reached");
    assert!(old(&format!(r"\directlua{{{stop} if tex.count[5] == 3 then end}}"), r"\ifnum\count5=1 ", &as_is));
}

#[test]
fn a_global_one_arm_sets_is_not_what_the_other_path_reads() {
    let analysis = primitives(
        r"\directlua{x = 0}
\ifodd\uniformdeviate 7 \directlua{x = 1}\fi
\ifnum\directlua{tex.print(x)}=1 \def\one{}\else\def\zero{}\fi",
    );
    assert!(!defined(&analysis, "one"), "x is 0 where the arm did not run");
    assert!(!undefined(&analysis, "zero"), "x is 0 where the arm did not run");
}

#[test]
fn an_arm_does_not_read_what_its_sibling_arm_set() {
    let analysis = primitives(
        r"\directlua{x = 0}
\ifodd\uniformdeviate 7 \directlua{x = 1}\else
\ifnum\directlua{tex.print(x)}=0 \def\zero{}\else\def\wrong{}\fi\fi",
    );
    assert!(!undefined(&analysis, "zero"), "the arm that sets nothing reads the 0 from before the choice");
}

#[test]
fn a_counter_stepped_on_each_path_is_not_their_sum() {
    let analysis = primitives(
        r"\directlua{n = 0}
\ifodd\uniformdeviate 7 \directlua{n = n + 1}\else\directlua{n = n + 1}\fi
\ifnum\directlua{tex.print(n)}=2 \def\two{}\fi
\ifnum\directlua{tex.print(n)}=1 \def\one{}\fi",
    );
    assert!(!defined(&analysis, "two"), "no run steps twice");
    assert!(!undefined(&analysis, "one"), "every run steps once");
}

#[test]
fn a_run_without_choices_keeps_its_lua_state_exact() {
    let analysis = primitives(
        r"\directlua{n = 0}\directlua{n = n + 1}\ifnum\directlua{tex.print(n)}=1 \def\one{}\fi
\ifodd\uniformdeviate 7 \def\a{}\fi
\directlua{n = n + 1}\ifnum\directlua{tex.print(n)}=2 \def\two{}\fi",
    );
    assert!(defined(&analysis, "one"));
    assert!(defined(&analysis, "two"), "a choice that runs no Lua leaves the state exact");
}

#[test]
fn a_run_that_writes_nothing_keeps_forked_paths_in_step() {
    let analysis = primitives(
        r"\directlua{cmp = {} function cmp.eq(a, b) tex.print(a == b and 1 or 0) end n = 0}
\ifodd\uniformdeviate 7 \ifnum\directlua{cmp.eq('a', 'a')}=1 \fi\else\ifnum\directlua{cmp.eq('a', 'b')}=0 \fi\fi
\directlua{local t = {} t.v = 1 n = n + t.v}\ifnum\directlua{tex.print(n)}=1 \def\one{}\fi",
    );
    assert!(defined(&analysis, "one"), "the pure compares left both paths in step");
}

#[test]
fn node_and_mode_numbers_are_the_engines() {
    let analysis = primitives(
        r"\directlua{local w, t = node.whatsits(), node.types()
local ok = w[node.subtype('late_lua')] == 'late_lua' and w[node.subtype('pdf_start_link')] == 'pdf_start_link'
  and t[node.id('glyph')] == 'glyph' and w[node.subtype('late_special')] == 'late_special'
local horizontal for k, v in pairs(tex.getmodevalues()) do if v == 'horizontal' then horizontal = k end end
if ok and horizontal then tex.print('\string\\gdef\string\\ok{}') end}",
    );
    assert!(defined(&analysis, "ok"));
}

#[test]
fn a_run_that_fails_before_writing_keeps_forked_paths_in_step() {
    let analysis = primitives(
        r"\directlua{n = 0}
\ifodd\uniformdeviate 7 \directlua{tex.print(status.list().x)}\fi
\directlua{n = n + 1}\ifnum\directlua{tex.print(n)}=1 \def\one{}\fi",
    );
    assert!(defined(&analysis, "one"), "the failed run wrote nothing: both paths stay in step");
}

#[test]
fn a_run_that_writes_then_fails_puts_the_other_path_out_of_step() {
    let analysis = primitives(
        r"\directlua{n = 0}
\ifodd\uniformdeviate 7 \directlua{n = 1 tex.print(status.list().x)}\fi
\ifnum\directlua{tex.print(n)}=1 \def\one{}\else\def\zero{}\fi",
    );
    assert!(!defined(&analysis, "one"), "n is 0 where the arm did not run");
    assert!(!undefined(&analysis, "zero"), "n is 0 where the arm did not run");
}

#[test]
fn every_kind_of_lua_write_puts_the_other_path_out_of_step() {
    let cases = [
        ("local c = 0 function bump() c = 1 end function get() return c end", "bump()", "get()"),
        ("t = {v = 0}", "rawset(t, 'v', 1)", "t.v"),
        ("t = {}", "t.v = 1", "t.v or 0"),
        ("t = {}", "setmetatable(t, {__index = function() return 1 end})", "t.v or 0"),
        (
            "co = coroutine.create(function() coroutine.yield() end)",
            "coroutine.resume(co) coroutine.resume(co)",
            "coroutine.status(co) == 'dead' and 1 or 0",
        ),
        ("", "string.extra = 1", "string.extra or 0"),
        ("", "pcall(function() x = 1 error('e') end)", "x or 0"),
        ("t = {0}", "table.sort(t, function() return false end) t[1] = 1", "t[1]"),
    ];
    let missed: Vec<&str> = cases
        .iter()
        .filter(|(setup, write, read)| {
            let analysis = primitives(&format!(
                "\\directlua{{{setup}}}\n\\ifodd\\uniformdeviate 7 \\directlua{{{write}}}\\fi\n\
                 \\ifnum\\directlua{{tex.print({read})}}=1 \\def\\one{{}}\\else\\def\\zero{{}}\\fi"
            ));
            defined(&analysis, "one") || undefined(&analysis, "zero")
        })
        .map(|(_, write, _)| *write)
        .collect();
    assert!(missed.is_empty(), "writes read as certain on both paths: {missed:?}");
}

#[test]
fn a_test_of_an_unknown_value_in_a_run_that_writes_nothing_has_each_outcome() {
    let analysis = primitives(
        r"\edef\x{\uniformdeviate 9 }\directlua{local s = token.scan_string() if s == 'a' then tex.sprint('\string\\def\string\\same{}') else tex.sprint('\string\\def\string\\other{}') end}{\x}\def\after{}",
    );
    assert!(!undefined(&analysis, "same") && !defined(&analysis, "same"), "the test may hold");
    assert!(!undefined(&analysis, "other") && !defined(&analysis, "other"), "the test may fail");
    assert!(defined(&analysis, "after"), "the text was scanned once");
}

#[test]
fn a_comparison_of_unknown_strings_puts_back_one_of_its_results() {
    let analysis = primitives(
        r"\edef\x{\uniformdeviate 9 }\directlua{local minus, zero, one = token.new(45, 12), token.new(48, 12), token.new(49, 12)
function cmp() local a, b = token.scan_string(), token.scan_string() if a < b then token.put_next(minus, one) else token.put_next(a == b and zero or one) end end}
\ifcase\numexpr 1+\directlua{cmp()}{\x}{5}\relax \def\less{}\or \def\same{}\or \def\more{}\else \def\none{}\fi",
    );
    for name in ["less", "same", "more"] {
        assert!(!undefined(&analysis, name) && !defined(&analysis, name), "\\{name} is one of the results");
    }
    assert!(undefined(&analysis, "none"), "a comparison gives -1, 0 or 1");
}

#[test]
fn a_write_after_a_test_of_an_unknown_value_is_no_outcome() {
    let writes = [
        ("n = 0", "n = 1", "n"),
        ("t = {v = 0}", "t.v = 1", "t.v"),
        ("t = {}", "t.v = 1", "t.v or 0"),
        ("t = {v = 0}", "rawset(t, 'v', 1)", "t.v"),
        ("local c = 0 function bump() c = 1 end function get() return c end", "bump()", "get()"),
        ("t = {}", "setmetatable(t, {__index = function() return 1 end})", "t.v or 0"),
    ];
    for (setup, write, read) in writes {
        let analysis = primitives(&format!(
            "\\edef\\x{{\\uniformdeviate 9 }}\\directlua{{{setup}}}\\directlua{{local s = token.scan_string() if s == 'a' then {write} end}}{{\\x}}\n\
             \\ifnum\\directlua{{tex.print({read})}}=1 \\def\\one{{}}\\fi"
        ));
        assert!(!defined(&analysis, "one"), "{write}: only one outcome writes it");
    }
    let defines = primitives(
        r"\edef\x{\uniformdeviate 9 }\directlua{local s = token.scan_string() if s == 'a' then token.set_macro('made', 'x') end}{\x}",
    );
    assert!(!defined(&defines, "made"), "only one outcome defines it");
}

#[test]
fn a_run_that_stops_before_a_write_leaves_the_written_value_unknown() {
    let analysis = primitives(
        r"\directlua{n = 0}\directlua{if type(os.clock()) == 'number' then n = 1 end}
\ifnum\directlua{tex.print(n)}=0 \def\zero{}\fi",
    );
    assert!(!defined(&analysis, "zero"), "TeX prints 1");
}

#[test]
fn a_value_set_between_two_runs_that_stop_alike_is_unknown_after_both() {
    let stop = r"\directlua{if type(os.clock()) == 'number' then bump() end}";
    let zero = |between: &str| {
        let analysis = primitives(&format!(
            "\\directlua{{local c = 0 function bump() c = c + 1 end function put(n) c = n end function get() return c end}}\n\
             {stop}{stop}{between}\n\\ifnum\\directlua{{tex.print(get())}}=0 \\def\\zero{{}}\\fi"
        ));
        defined(&analysis, "zero")
    };
    assert!(!zero(""), "TeX prints 2");
    assert!(zero(r"\directlua{put(0)}"), "set for sure");
    assert!(!zero(&format!(r"\directlua{{put(0)}}{stop}")), "TeX prints 1");
}

#[test]
fn runs_that_stop_alike_look_through_the_memory_once() {
    let cut = |between: &str| {
        let stop = r"\directlua{if type(os.clock()) == 'number' then bump() end}";
        let source = format!(
            "\\catcode`\\{{=1 \\catcode`\\}}=2 \\directlua{{local c = 0 function bump() c = c + 1 end function put(n) c = n end \
             heap = {{}} for i = 1, 100000 do heap[i] = {{}} end}}\n{}\n",
            format!("{stop}{between}").repeat(200)
        );
        let mut cfg = Config { engine: Some(Engine::LuaTeX), kernel: Some(Kernel::None), ..crate::support::config() };
        cfg.limits.line_steps = 500_000;
        let analysis = Machine::analyze(&source, None, &cfg);
        analysis.facts.diagnostics.iter().any(|d| d.code == Code::LineBudgetCut && d.span.line == 2)
    };
    assert!(!cut(""), "nothing was written between them");
    assert!(cut(r"\directlua{put(0)}"), "each look is paid");
}

#[test]
fn what_a_stopped_run_calls_may_have_written_is_not_the_old_value() {
    let setup = "n = 0 t = {v = 0, d = 0, sub = {v = 0}} list = {} u = t local c = 0 \
        function set() n = 1 end function field() t.v = 1 end function bump() c = 1 end function get() return c end \
        function via(x) x.v = 1 end function dyn(k) t[k] = 1 end function alias() local w = u w.v = 1 end \
        function walk() for _, s in pairs(t.w or t) do if s == t.sub then s.v = 1 end end end \
        function add() list[\\string#list + 1] = 1 end function raw() rawset(t, 'new', 1) end";
    let cases = [
        ("set()", "n"),
        ("field()", "t.v"),
        ("bump()", "get()"),
        ("via(t)", "t.v"),
        ("dyn('d')", "t.d"),
        ("alias()", "t.v"),
        ("walk()", "t.sub.v"),
        ("add()", "\\string#list"),
        ("add()", "list[1] or 0"),
        ("add()", "list"),
        ("raw()", "t.new or 0"),
        ("raw()", "rawget(t, 'new') or 0"),
    ];
    let old = |call: &str, read: &str| {
        let analysis = primitives(&format!(
            "\\catcode`\\#=12 \\directlua{{{setup}}}\\directlua{{if type(os.clock()) == 'number' then {call} end}}\n\
             \\ifnum\\directlua{{tex.print({read})}}=0 \\def\\old{{}}\\fi"
        ));
        defined(&analysis, "old")
    };
    for (call, read) in cases {
        assert!(!old(call, read), "{call} may have run: {read} is 1 in LuaTeX");
    }
    for (call, read) in [("field()", "n"), ("set()", "t.v"), ("bump()", "t.d"), ("field()", "t.sub.v")] {
        assert!(old(call, read), "{call} leaves {read} alone");
    }
}

#[test]
fn an_allocated_function_slot_leaves_the_others() {
    let analysis = primitives(
        r"\directlua{luatexbase = { new_luafunction = function() return 2 end }
lua.get_functions_table()[1] = function() tex.sprint('7') end}\luadef\seven=1 \luadef\later=2
\directlua{local id = luatexbase.new_luafunction('x') tex.linebreak() lua.get_functions_table()[id] = function() end}
\ifnum\seven=7 \def\kept{}\fi \edef\x{\later}",
    );
    assert!(defined(&analysis, "kept"));
    assert!(analysis.facts.diagnostics.iter().any(|d| d.code == Code::LuaFunction), "the new one is not known");
}

#[test]
fn a_stopped_function_leaves_what_registered_it() {
    let analysis = primitives(
        r"\directlua{local t = lua.get_functions_table() function cmd(id, f) t[id] = f end
cmd(1, function() tex.sprint('7') end) cmd(2, function() tex.linebreak() end)}\luadef\seven=1 \luadef\stops=2
\stops \ifnum\seven=7 \def\kept{}\fi",
    );
    assert!(defined(&analysis, "kept"));
}

/// `\latelua` runs at shipout (LuaTeX manual).
#[test]
fn late_lua_acts_at_shipout() {
    let old = |body: &str, test: &str| {
        let analysis = primitives(&format!(
            r"\count5=1 \directlua{{n = 1 function late() tex.count[5] = 2 n = 2 end lua.get_functions_table()[1] = late}} {body}
{test}\def\old{{}}\fi"
        ));
        defined(&analysis, "old")
    };
    let (count, global) = (r"\ifnum\count5=1 ", r"\ifnum\directlua{tex.print(n)}=1 ");
    for late in [r"\latelua{tex.count[5] = 2 n = 2}", r"\latelua{late()}", r"\lateluafunction1 "] {
        for test in [count, global] {
            assert!(old(&format!(r"\setbox1=\hbox{{{late}}}"), test), "{late} waits");
            assert!(!old(&format!(r"\shipout\hbox{{{late}}}"), test), "{late} ran");
            assert!(
                !old(&format!(r"\setbox1=\hbox{{{late}}}\shipout\hbox{{}}\count5=1 \shipout\box1 "), test),
                "{late}"
            );
        }
    }
    let printed = r"\shipout\hbox{\latelua{tex.sprint('1')}}";
    let seven = r"\ifnum\directlua{tex.sprint(7)}=7 ";
    assert!(old("", seven) && !old(printed, seven), "17 in LuaTeX");
}

#[test]
#[cfg(unix)]
fn files_after_a_change_of_directory_are_not_known() {
    let dir =
        crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-lua-chdir-{}", std::process::id())));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("which.tex"), "\\def\\top{}\\endinput\n").unwrap();
    std::fs::write(dir.join("sub/which.tex"), "\\def\\below{}\\endinput\n").unwrap();
    std::fs::write(dir.join("sub/only.tex"), "\\endinput\n").unwrap();
    let cfg = Config { engine: Some(Engine::LuaTeX), kernel: Some(Kernel::None), ..crate::support::config() };
    let run = |lua: &str| {
        let source = format!(
            "\\catcode`\\{{=1 \\catcode`\\}}=2 \\directlua{{{lua}}}\\openin3=only.tex \\ifeof3 \\def\\missing{{}}\\fi\n\\input which.tex \n"
        );
        Machine::analyze(&source, Some(&dir.join("main.tex")), &cfg)
    };
    let stays = run("lfs.chdir('.')");
    assert!(defined(&stays, "top") && defined(&stays, "missing"));
    let moves = ["lfs.chdir('sub')", "if type(os.clock()) == 'number' then lfs.chdir('sub') end"];
    for lua in moves {
        let analysis = run(lua);
        assert!(!defined(&analysis, "top") && !defined(&analysis, "missing"), "{lua}");
        assert!(analysis.facts.diagnostics.iter().any(|d| d.code == Code::LuaDirectory), "{lua}: says so");
    }
}

#[test]
fn luaotfloads_callbacks_are_not_known() {
    if !crate::support::installed() || !crate::support::installed_file_has("luaotfload-main.lua", "") {
        return;
    }
    let cfg = Config { engine: Some(Engine::LuaTeX), ..crate::support::config() };
    let source = r"\documentclass{article}\begin{document}
\directlua{if not luatexbase.in_callback('hpack_filter', 'luaotfload.node_processor') then tex.sprint('\string\\gdef\string\\none{}') end}
\directlua{if not luatexbase.in_callback('process_input_buffer', 'mine') then tex.sprint('\string\\gdef\string\\free{}') end}
\end{document}";
    let analysis = Machine::analyze(source, None, &cfg);
    assert!(!defined(&analysis, "none"));
    assert!(defined(&analysis, "free"));
}

#[test]
fn a_printed_unknown_value_is_unknown_text_and_the_chunk_goes_on() {
    let prints = ["tex.sprint(s)", "tex.print(s)", "tex.write(s)", "tex.cprint(12, s)", "tex.sprint({'a', s})"];
    for print in prints {
        let analysis = primitives(&format!(
            r"\directlua{{local s = os.clock() .. '' tex.sprint('\string\\def\string\\before{{}}\string\\def\string\\text{{') {print} tex.sprint('}}') n = 1}}
\ifnum\directlua{{tex.print(n)}}=1 \def\after{{}}\fi"
        ));
        assert!(defined(&analysis, "before") && defined(&analysis, "after"), "{print}");
        assert!(analysis.facts.diagnostics.iter().any(|d| d.code == Code::LuaOutput), "{print}: a gap is told");
    }
    let analysis = primitives(r"\directlua{local s = os.clock() .. '\string\\def\string\\made{}' tex.sprint(s)}");
    assert!(!undefined(&analysis, "made"));
}

#[test]
fn a_stopped_function_did_not_run_the_call_that_registered_it() {
    let dir = crate::support::scratch_dir(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/it-lua-registered"),
    );
    let module = "local function register(name, f)\n  tex.setcount('global', next_free(), 3)\n  token.set_lua(name, 5)\n  \
                  lua.get_functions_table()[5] = f\nend\nregister('stops', function()\n  if type(os.clock()) == 'number' then tex.count[8] = 4 end\nend)\n";
    std::fs::write(dir.join("registers.lua"), module).unwrap();
    let source = r"\catcode`\{=1 \catcode`\}=2 \directlua{function next_free() return 7 end require('registers')}
\count7=1 \count8=1 \stops \ifnum\count7=1 \def\kept{}\fi \ifnum\count8=1 \def\same{}\fi";
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).unwrap();
    let cfg = Config { engine: Some(Engine::LuaTeX), kernel: Some(Kernel::None), ..crate::support::config() };
    let analysis = Machine::analyze(source, Some(&path), &cfg);
    let meaning = analysis.env.meaning(analysis.interner.lookup("stops").expect("named"));
    assert!(matches!(meaning, satex::engine::tex::Meaning::Primitive(_)), "{meaning:?}");
    assert!(defined(&analysis, "kept"), "the stopped function sets register 8 at most");
    assert!(!defined(&analysis, "same"), "it may have set that");
}

#[test]
fn printed_characters_have_the_category_and_the_order_told() {
    let analysis = primitives(
        r"\def\b{\directlua{tex.cprint(13, '\string~')}}\catcode`\~=13 \def~{\def\active{}}\b
\def\c{\directlua{if token.create(126).active then tex.sprint('\string\\def\string\\created{}') end}}\c
\edef\d{\directlua{tex.sprint({'a', token.create('relax'), 'b'})}}",
    );
    assert!(defined(&analysis, "active") && defined(&analysis, "created"));
    assert_eq!(crate::support::body(&analysis, "d"), r"a\relax b");
}

#[test]
fn a_token_of_a_lua_function_calls_it() {
    let analysis = primitives(
        r"\directlua{lua.get_functions_table()[7] = function() tex.sprint('\string\\def\string\\seven{}') end
local t = token.new(7, token.command_id'lua_call') token.put_next(t)
if t.csname == nil then token.set_macro('nameless', '') end}",
    );
    assert!(defined(&analysis, "seven") && defined(&analysis, "nameless"));
}

#[test]
fn printed_strings_are_lines_and_the_last_has_no_end() {
    let printed = [
        (r#"tex.print("a")"#, "a"),
        (r#"tex.print("a", "b")"#, "a b"),
        (r#"tex.print("a", "")"#, "a "),
        (r#"tex.print("a ") tex.print("  b ")"#, "a b"),
        (r#"tex.print("") tex.print("b")"#, r"\par b"),
        (r#"tex.sprint({"\string\\b", "a"})"#, "Ba"),
        (r#"tex.sprint("\string\\b ", " a")"#, "Ba"),
        (r#"tex.sprint("a", " b")"#, "a b"),
        (r#"tex.sprint(" a")"#, " a"),
        (r#"tex.print("a") tex.sprint(" b")"#, "a  b"),
        (r#"tex.print(-2, "a ") tex.print(-2, " b ")"#, "ab"),
        (r#"tex.sprint(-2, "a  ") tex.sprint(-2, "  b ")"#, "a b "),
    ];
    for (lua, text) in printed {
        let analysis = primitives(&format!(r"\def\b{{B}}\def\ba{{BA}}\edef\x{{\directlua{{{lua}}}}}"));
        assert_eq!(crate::support::body(&analysis, "x"), text, "{lua}");
    }
}

/// tex.web § 1054
#[test]
fn output_directlua_ends() {
    let run = |routine: &str, most: u64| {
        let mut cfg = Config { engine: Some(Engine::LuaTeX), kernel: Some(Kernel::None), ..crate::support::config() };
        cfg.limits.steps = most;
        let source = format!(
            "\\catcode`\\{{=1 \\catcode`\\}}=2\n\\output={{\\global\\setbox1=\\box255 {routine}}}\\hbox{{}}\\penalty-10000\n\\end"
        );
        Machine::analyze(&source, None, &cfg)
    };
    let plain = run(r"\relax", u64::MAX).tex_steps();
    let rows = [
        ("output directlua", r"\directlua{}"),
        ("output directlua that prints", r"\directlua{tex.print('\string\\relax')}"),
        ("output directlua that stops", r"\directlua{node.write(node.new('penalty'))}"),
    ];
    let most = plain * plain;
    crate::support::table(
        &rows,
        |r| r.0,
        |&(_, routine)| {
            let analysis = run(routine, most);
            (analysis.tex_steps() >= most || !analysis.coverage().ended())
                .then(|| format!("{} steps of at most {most}", analysis.tex_steps()))
        },
    );
}

#[test]
fn the_format_tells_whether_harfbuzz_is_there() {
    if !crate::support::installed() {
        return;
    }
    let analysis = analyze_latex(
        "% !TeX program = lualatex\n\\documentclass{article}\n\\ExplSyntaxOn\\str_if_eq:VnT\\c_sys_engine_exec_str{luahbtex}{\\gdef\\hb{}}\
\\ExplSyntaxOff\n\\begin{document}\n\\directlua{if pcall(require, 'luaharfbuzz') then tex.print('\\string\\\\gdef\\string\\\\module{}') end}\\end{document}\n",
    );
    assert!(defined(&analysis, "hb") && defined(&analysis, "module"));
}

#[test]
fn a_lualatex_job_starts_with_all_its_lua_run() {
    if !crate::support::installed() {
        return;
    }
    let analysis = analyze_latex(
        "% !TeX program = lualatex\n\\documentclass{article}\n\\begin{document}\n\\def\\body{}\n\
         \\directlua{if nodes.nuts and not nodes.nuts.pool and luatexbase.in_callback('input_level_string', 'tracingstacklevels') and luaotfload.set_transparent_colorstack and not luaotfload.letterspace.no_such_field and luaotfload.letterspace.keepligature == true then tex.print('\\string\\\\gdef\\string\\\\pool{}') end}\\end{document}\n",
    );
    assert!(defined(&analysis, "body") && defined(&analysis, "pool"), "{:?}", crate::support::codes(&analysis));
}

#[test]
fn a_fonts_scripts_do_not_hang_on_its_features() {
    if !crate::support::installed() || !crate::support::installed_file_has("latinmodern-math.otf", "") {
        return;
    }
    let analysis = analyze_latex(
        "% !TeX program = lualatex\n\\documentclass{article}\n\
         \\font\\x=\"name:Latin Modern Math:mode=base;script=math;mathfontdimen=xetex;\" at 10pt\n\
         \\directlua{local has = luaotfload.aux.provides_script\n\
         if has(font.id('x'), 'math') and not has(font.id('x'), 'dflt') then tex.print('\\string\\\\gdef\\string\\\\known{}') end}\n\
         \\begin{document}\\end{document}\n",
    );
    assert!(defined(&analysis, "known"), "{:?}", crate::support::codes(&analysis));
}

/// `lualatex` answers so: HarfBuzz falls back to other scripts and languages where luaotfload's own reader does not.
#[test]
fn a_font_shaped_by_harfbuzz_is_asked_as_harfbuzz_answers() {
    if !crate::support::installed() || !crate::support::installed_file_has("lmroman10-regular.otf", "") {
        return;
    }
    for (mode, expected) in [("harf", "11011011110"), ("node", "11011010010")] {
        let analysis = analyze_latex(&format!(
            "% !TeX program = lualatex\n\\documentclass{{article}}\n\\font\\x=\"[lmroman10-regular.otf]:mode={mode};\" at 10pt\n\
             \\directlua{{local a, out = luaotfload.aux, {{}}\n\
             for _, q in ipairs{{{{'latn'}},{{'dflt'}},{{'grek'}},{{'latn','DFLT'}},{{'latn','ROM'}},{{'latn','XXX'}},\
             {{'latn','dflt','liga'}},{{'grek','DFLT','+liga'}},{{'latn','XXX','liga'}},{{'latn','ROM','locl'}},\
             {{'latn','DFLT','nope'}}}} do\n\
             local has = q[3] and a.provides_feature or q[2] and a.provides_language or a.provides_script\n\
             table.insert(out, has(font.id('x'), table.unpack(q)) and 1 or 0) end\n\
             tex.print('\\string\\\\gdef\\string\\\\answers{{' .. table.concat(out) .. '}}')}}\n\\begin{{document}}\\end{{document}}\n",
        ));
        assert_eq!(crate::support::body(&analysis, "answers"), expected, "{mode}");
    }
}

/// Slots as `lualatex` answers them: a character, one of the private plane, and none. The regular face of a family is
/// not its semibold one, though both are named regular.
#[test]
fn a_glyphs_name_has_the_slot_luaotfload_gives_it() {
    let slots = |font: &str, asked: &str| {
        let analysis = analyze_latex(&format!(
            "% !TeX program = lualatex\n\\documentclass{{article}}\n\\font\\x=\"{font}\" at 10pt \\x\n\
             \\directlua{{local function slot(name) return tostring(luaotfload.aux.slot_of_name(font.current(), name, true)) end\n\
             tex.print('\\string\\\\gdef\\string\\\\slots{{' .. {asked} .. '}}')}}\n\\begin{{document}}\\end{{document}}\n",
        ));
        crate::support::body(&analysis, "slots")
    };
    if crate::support::installed() && crate::support::installed_file_has("lmroman10-regular.otf", "") {
        let asked = "slot('quoteright') .. ',' .. slot('ncedilla') .. ',' .. slot('nope') \
                     .. ',' .. tostring(luaotfload.aux.font_has_glyph(font.current(), 398)) \
                     .. ',' .. tostring(luaotfload.aux.font_has_glyph(font.current(), 1488))";
        assert_eq!(slots("[lmroman10-regular.otf]:mode=node;", asked), "8217,983057,false,true,false");
        let more = format!("{asked} .. ',' .. slot('hyphen') .. ',' .. slot('Omega')");
        assert_eq!(slots("[lmroman10-regular.otf]:mode=harf;", &more), "8217,1179665,false,true,false,45,937");
    }
    if crate::support::installed() && crate::support::installed_file_has("LibertinusSerif-Semibold.otf", "") {
        let file = slots("[LibertinusSerif-Regular.otf]:mode=node;", "slot('f_i')");
        assert_eq!(slots("name:Libertinus Serif:mode=node;", "slot('f_i')"), file);
        assert!(file.starts_with("98"), "{file}");
    }
}

#[test]
fn a_fonts_scripts_are_those_of_the_face_its_style_opens() {
    if !crate::support::installed() || !crate::support::installed_file_has("FreeSerif.otf", "") {
        return;
    }
    let analysis = analyze_latex(
        "% !TeX program = lualatex\n\\documentclass{article}\n\
         \\font\\r=\"name:FreeSerif:mode=node;\" at 10pt \\font\\b=\"name:FreeSerif/B:mode=node;\" at 10pt\n\
         \\font\\i=\"name:FreeSerif/I:mode=node;\" at 10pt \\font\\z=\"name:FreeSerif/BI:mode=node;\" at 10pt\n\
         \\directlua{local function has(f) return luaotfload.aux.provides_script(font.id(f), 'grek') end\n\
         if has('r') and has('b') and has('z') and not has('i') then tex.print('\\string\\\\gdef\\string\\\\known{}') end}\n\
         \\begin{document}\\end{document}\n",
    );
    assert!(defined(&analysis, "known"), "{:?}", crate::support::codes(&analysis));
}

#[test]
fn more_outcomes_than_runs_allowed_is_unknown() {
    let analysis = primitives(
        r"\edef\x{\uniformdeviate 9 }\directlua{local s, n = token.scan_string(), 0 for i = 1, 20 do if s == i then n = n + 1 end end tex.sprint('\string\\def\string\\done{}')}{\x}",
    );
    assert!(!defined(&analysis, "done"), "the run was given up");
}

#[test]
#[cfg(unix)]
fn a_package_beside_a_lualatex_document_is_found_from_another_directory() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(
        crate::support::tmp_root().join(format!("satex-lua-beside-{}", std::process::id())),
    );
    std::fs::write(dir.join("besidedoc.sty"), "\\ProvidesPackage{besidedoc}\n\\newcommand\\beside{x}\n").unwrap();
    let source = "\\documentclass{article}\n\\usepackage{besidedoc}\n\\begin{document}\n\\beside\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), source).unwrap();
    let here = std::env::current_dir().unwrap();
    let up: std::path::PathBuf = here.components().skip(1).map(|_| "..").collect();
    let main = up.join(dir.strip_prefix("/").unwrap()).join("main.tex");
    let mut cfg = Config { engine: Some(Engine::LuaTeX), ..crate::support::config() };
    cfg.load.classes = true;
    let analysis = Machine::analyze(source, Some(&main), &cfg);
    let load = analysis.facts.loads.iter().find(|l| l.name == "besidedoc").expect("the load");
    assert_eq!(load.status, satex::analysis::facts::LoadStatus::Read);
    assert!(defined(&analysis, "beside"));
}

#[test]
fn a_format_keeps_the_lua_registers_its_dump_filled() {
    let cfg = Config { engine: Some(Engine::LuaTeX), ..crate::support::config() };
    let source = r"\documentclass{article}\begin{document}\ExplSyntaxOn
\int_compare:nNnT { \intarray_count:N \g__regex_state_active_intarray } > { 0 } { \gdef\kept{} }
\intarray_gset:Nnn \g__regex_state_active_intarray { 5 } { 7 }
\edef\x{ \__kernel_intarray_range_to_clist:Nnn \g__regex_state_active_intarray { 4 } { 6 } }
\str_if_eq:VnT \x { 0,7,0 } { \gdef\read{} }
\ExplSyntaxOff\end{document}";
    let analysis = Machine::analyze(source, None, &cfg);
    assert!(defined(&analysis, "kept"), "the kernel's array is empty");
    assert!(defined(&analysis, "read"), "{:?}", crate::support::codes(&analysis));
}

#[test]
fn tex_parameters_settoks_and_the_file_name_are_known() {
    let analysis = primitives(
        r"\outputmode=1 \toksdef\t=4
\directlua{if tex.outputmode > 0 then tex.print('\string\\def\string\\pdf{}') end}
\directlua{tex.settoks('t', 'a b') if status.filename then tex.settoks(5, status.filename) end}
\edef\one{\the\t}\edef\two{\the\toks5}",
    );
    assert!(defined(&analysis, "pdf"));
    assert_eq!(crate::support::body(&analysis, "one"), "a b");
    assert!(crate::support::body(&analysis, "two").starts_with("./"), "{}", crate::support::body(&analysis, "two"));
}

#[test]
fn a_package_with_blank_lines_in_its_lua_leaves_the_run_whole() {
    if !crate::support::installed() {
        return;
    }
    let cfg = Config { engine: Some(Engine::LuaTeX), ..crate::support::config() };
    let source = "\\documentclass{article}\n\\usepackage{luatexbase}\n\\begin{document}\nA \\foox.\n\\end{document}\n";
    let analysis = Machine::analyze(source, None, &cfg);
    let broken: Vec<_> =
        analysis.facts.diagnostics.iter().filter(|d| d.code.as_str().starts_with("missing-")).collect();
    assert!(broken.is_empty(), "{broken:?}");
    let lints = satex::linter::lint(&analysis);
    let errors: Vec<_> = lints.iter().filter(|r| r["severity"] == "error").map(|r| &r["code"]).collect();
    assert_eq!(errors, ["undefined-control-sequence"], "{lints:?}");
}

#[test]
fn an_error_in_the_documents_lua_is_reported_through_a_packages_command() {
    if !crate::support::installed() {
        return;
    }
    let errors = |body: &str| -> Vec<(u32, String)> {
        let source = format!(
            "\\documentclass{{article}}\n\\usepackage{{luacode}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
        );
        let cfg = Config { engine: Some(Engine::LuaTeX), ..crate::support::config() };
        let found = satex::linter::lint(&satex::analysis::machine::Machine::analyze(&source, None, &cfg));
        let raised = found.iter().filter(|r| r["code"] == "raised-error");
        raised.map(|r| (r["line"].as_u64().unwrap() as u32, r["message"].as_str().unwrap().to_string())).collect()
    };
    for (body, line, want) in [
        ("\\luaexec{x = = 1}", 4, "unexpected symbol near '='"),
        ("\\begin{luacode*}\nerror(\"boom\")\n\\end{luacode*}", 5, "boom"),
    ] {
        let got = errors(body);
        assert!(got.len() == 1 && got[0].1.contains(want), "{body}: {got:?}");
        assert!((line..=line + 1).contains(&got[0].0), "{body}: {got:?}");
    }
    assert_eq!(errors("\\luaexec{x = 1}"), []);
}

#[test]
fn a_module_reads_strings_with_luatexs_library() {
    let dir = crate::support::scratch_dir(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/scratch/it-lua-strings"),
    );
    let module = "#!/usr/bin/env texlua\nlocal t = {}\n\
        for a, b in string.bytepairs('abc') do t[#t + 1] = tostring(a) .. tostring(b) end\n\
        for c in string.utfcharacters('é1') do t[#t + 1] = c end\n\
        for _, s in ipairs { string.utflength('aé'), string.utfcharacter(233, 98), string.utfvalue('é') } do t[#t + 1] = s end\n\
        for _, s in ipairs { string.explode('a  b,c'), string.explode('a,,b', ',') } do t[#t + 1] = table.concat(s, '|') end\n\
        t[#t + 1] = loadstring('return x', nil, 't', { x = 5 })()\nt[#t + 1] = select(2, pcall(function() error('x') end)):match(':(%d+): x')\n\
        return table.concat(t, ' ')\n";
    std::fs::write(dir.join("hashed.lua"), module).unwrap();
    let source = r"\catcode`\{=1 \catcode`\}=2 \directlua{if require('hashed') == '9798 99nil é 1 2 éb 233 a|b,c a||b 5 8' then tex.count[7] = 1 end}
\ifnum\count7=1 \def\kept{}\fi";
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).unwrap();
    let cfg = Config { engine: Some(Engine::LuaTeX), kernel: Some(Kernel::None), ..crate::support::config() };
    assert!(defined(&Machine::analyze(source, Some(&path), &cfg), "kept"));
}

fn forked(before: &str, left: &str, right: &str, after: &str) -> Analysis {
    primitives(&format!(
        r"\catcode`\#=6 \def\same#1#2{{\directlua{{tex.sprint([[#1]] == [[#2]] and 1 or 0)}}}}
\directlua{{{before}}}
\ifnum\directlua{{tex.print(os.time())}}>1 \directlua{{{left}}}\def\side{{l}}\else \directlua{{{right}}}\def\side{{r}}\fi
{after}"
    ))
}

#[test]
fn a_path_reads_what_no_other_path_wrote() {
    let compare = r"\ifnum\same{a}{a}=1 \def\yes{}\fi \ifnum\same{a}{b}=1 \else\def\no{}\fi";
    for (left, right) in [("t = 1", "t = 2"), ("t = 1", ""), ("u.x = 1", "u.y = {}"), ("lua.name = 1", "f = print")] {
        let analysis = forked("u = {}", left, right, compare);
        assert!(defined(&analysis, "yes") && defined(&analysis, "no"), "{left} | {right}");
    }
}

#[test]
fn a_path_does_not_read_what_another_wrote() {
    let before = "u, l = {a = 1, b = 1}, {1, 2} local n = 1 function get() return n end function set() n = 2 end";
    let cases = [
        ("t = 1", "t == 1"),
        ("u.a = 2", "u.a == 1"),
        ("u.c = 2", "u.c == nil"),
        ("u.a = nil", "u.a == 1"),
        ("l[1] = 2", "l[1] == 1"),
        ("l[3] = 2", "rawlen(l) == 2"),
        ("set()", "get() == 1"),
        ("setmetatable(u, {__index = function() return 3 end})", "u.c == nil"),
    ];
    for (write, test) in cases {
        let after = format!(
            r"\directlua{{if {test} then tex.sprint('\string\\def\string\\yes{{}}') else tex.sprint('\string\\def\string\\no{{}}') end}}"
        );
        let analysis = forked(before, write, "", &after);
        assert!(!defined(&analysis, "yes") && !defined(&analysis, "no"), "{write}: {test}");
        let analysis =
            forked(before, write, "", r"\directlua{if u.b == 1 then tex.sprint('\string\\def\string\\yes{}') end}");
        let whole = write.starts_with("setmetatable");
        assert_eq!(defined(&analysis, "yes"), !whole, "{write} leaves u.b");
    }
}

#[test]
fn a_write_on_a_path_behind_is_unknown_to_it() {
    let analysis = primitives(
        r"\catcode`\#=6 \def\yes#1{\string\def\string#1{}}
\directlua{a, b = 1, 1}
\ifnum\directlua{tex.print(os.time())}>1 \directlua{c = 1}\else
  \directlua{a = 2}\directlua{if a == 1 then tex.sprint([[\yes\stale]]) end if a == 2 then tex.sprint([[\yes\kept]]) end}
  \directlua{if b == 1 then tex.sprint([[\yes\other]]) end}
\fi",
    );
    assert!(!defined(&analysis, "stale") && !defined(&analysis, "kept"));
    assert!(!undefined(&analysis, "other"));
}

#[test]
fn a_document_with_tagpdf_ends() {
    if !crate::support::installed_file_has("tagpdf.lua", "") {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{tagpdf}\n\\begin{document}\nText.\n\\end{document}\n";
    let steps = |engine| {
        let analysis = Machine::analyze(source, None, &Config { engine: Some(engine), ..crate::support::config() });
        assert!(!analysis.stopped(), "{engine:?} ends");
        analysis.steps
    };
    let (lua, pdf) = (steps(Engine::LuaTeX), steps(Engine::PdfTeX));
    assert!(lua < 10 * pdf, "{lua} steps, pdfLaTeX {pdf}");
}

/// tex.web § 232: a register never assigned holds zero.
#[test]
fn a_register_never_assigned_is_zero_in_lua() {
    let cfg = Config { engine: Some(Engine::LuaTeX), ..crate::support::config() };
    let source = r"\documentclass{article}\newcount\mine\newdimen\size
\directlua{if tex.count.mine + tex.getcount('mine') + tex.dimen.size + tex.count[1000] == 0 then tex.sprint('\string\\def\string\\yes{}') else tex.sprint('\string\\def\string\\no{}') end}
\begin{document}\end{document}";
    let analysis = Machine::analyze(source, None, &cfg);
    assert!(defined(&analysis, "yes") && undefined(&analysis, "no"));
}

#[test]
fn the_command_line_is_text_in_lua() {
    let cfg = Config { engine: Some(Engine::LuaTeX), ..crate::support::config() };
    let source = r"\documentclass{article}
\directlua{local dir = '' for _, a in ipairs(arg) do dir = string.match(a, '-output-directory=(.*)') or dir end
if dir == '' then tex.sprint('\string\\def\string\\yes{}') else tex.sprint('\string\\def\string\\no{}') end}
\begin{document}\end{document}";
    let analysis = Machine::analyze(source, None, &cfg);
    assert!(defined(&analysis, "yes") && undefined(&analysis, "no"));
}

#[test]
fn packages_with_a_lua_module_load_without_an_error() {
    for (package, module, has) in [
        ("luacolor", "luacolor.lua", ""),
        ("lua-ul", "lua-ul.lua", ""),
        ("luamplib", "luamplib.lua", "return cachedir"),
        // Its Lua runs PostScript from a header file, and paths explode where that stops.
        ("pst-key", "luapstricks.lua", "'PostScript header'"),
    ] {
        if !crate::support::installed_file_has(module, has) {
            continue;
        }
        let cfg = Config { engine: Some(Engine::LuaHBTeX), ..crate::support::config() };
        let source = format!(
            "\\documentclass{{article}}\n\\usepackage{{{package}}}\n\\begin{{document}}\nText.\n\\end{{document}}\n"
        );
        let analysis = Machine::analyze(&source, None, &cfg);
        assert!(!analysis.stopped(), "{package}");
        let codes = crate::support::codes(&analysis);
        assert!(!codes.iter().any(|c| c == "raised-error" || c == "unresolved-file"), "{package}: {codes:?}");
    }
}

/// Checked with `lualatex` (TeX Live 2025 and 2026).
#[test]
fn the_libraries_answer_what_packages_ask_first() {
    for (what, code) in [
        ("a callback on lists", "callback.register('hpack_filter', function(h) return h end)"),
        ("taken back", "callback.register('hpack_filter', nil)"),
        ("the properties", "assert(node.direct.get_properties_table() == node.get_properties_table())"),
        ("a subtype", "assert(node.subtypes('kern')[3] == 'italiccorrection')"),
        ("a subtype by number", "assert(node.subtypes(node.id('kern'))[3] == 'italiccorrection')"),
        ("another program's search", "local mp = kpse.new('luatex', 'mpost')"),
        ("a seed of the clock", "math.randomseed(os.time())"),
    ] {
        let end = r"tex.sprint('\string\\def\string\\ended{}')";
        let analysis = primitives(&format!(r"\directlua{{{code} {end}}}"));
        assert!(defined(&analysis, "ended"), "{what}");
    }
    let analysis = primitives(
        r"\directlua{math.randomseed(os.time()) if math.random(2) == 1 then tex.sprint('\string\\def\string\\one{}') end}
\count1=1 \directlua{callback.register('hpack_filter', function(h) tex.setcount(1, 2) return h end)}
\ifnum\count1=1 \def\same{}\fi",
    );
    assert!(!defined(&analysis, "one") && !undefined(&analysis, "one"));
    assert!(!defined(&analysis, "same") && !undefined(&analysis, "same"));
}

#[test]
fn status_list_holds_what_status_does() {
    let analysis = primitives(
        r"\directlua{local all = status.list()
if all.development_id == status.development_id and all.development_id > 7000 and all.luatex_version == status.luatex_version
  and all.list == nil and all['no such field'] == nil then tex.print('\string\\gdef\string\\ok{}') end}
\ifnum\directlua{tex.print(status.list()['development_id'])} >7560 \def\late{}\fi",
    );
    assert!(defined(&analysis, "ok") && defined(&analysis, "late"));
}

/// A number one of many, which TeX and Lua hand each other as digits.
#[test]
fn a_number_not_known_stays_a_number_through_lua() {
    let analysis = primitives(
        r#"\directlua{tex.enableprimitives('',tex.extraprimitives())}\countdef\nn=20 \nn=\uniformdeviate 1000\relax
\directlua{local t = token.scan_int() held = t}\nn
\edef\given{\directlua{tex.cprint(12, tostring(held))}}
\edef\counted{\directlua{tex.print(tex.count[20])}}
\edef\passed{\directlua{local t = { a = "\the\nn 0 R", b = \the\nn} tex.print('c')}}
\ifnum\given>5 \def\size{big}\else\def\size{small}\fi \def\after{}"#,
    );
    for (name, digits) in [("given", "unknown digits:0.."), ("counted", "unknown digits:")] {
        let text = crate::support::body(&analysis, name);
        assert!(text.contains(digits), "{name}: {text}");
    }
    assert_eq!(crate::support::body(&analysis, "passed"), "c");
    assert!(defined(&analysis, "after"));
    let raised: Vec<_> = analysis.facts.diagnostics.iter().filter(|d| d.code == Code::RaisedError).collect();
    assert!(raised.is_empty(), "{raised:?}");
}

#[test]
fn text_with_an_unknown_number_stays_text_in_lua() {
    let analysis = primitives(
        r#"\directlua{tex.enableprimitives('',tex.extraprimitives())}\countdef\nn=20 \nn=\uniformdeviate 1000\relax
\directlua{pdf.setpageresources("/F " .. tex.count[20] .. " 0 R") held = pdf.getpageresources()}
\edef\kind{\directlua{tex.print(type(held))}}
\edef\same{\directlua{tex.print((held == 1 or tex.count[20] == "1") and "yes" or "no")}}
\edef\truth{\directlua{tex.print(held and "yes" or "no")}}
\outputmode=1
\immediate\pdfextension obj useobjnum \nn uncompressed stream attr{/Type /X} {abc}\def\after{}"#,
    );
    for (name, text) in [("kind", "string"), ("same", "no"), ("truth", "yes")] {
        assert_eq!(crate::support::body(&analysis, name).trim_end(), text, "{name}");
    }
    let raised: Vec<_> = analysis.facts.diagnostics.iter().filter(|d| d.code == Code::RaisedError).collect();
    assert!(raised.is_empty() && defined(&analysis, "after"), "{raised:?}");
}

/// In TeX Live 2026 the list of `pre_linebreak_filter` is `luaotfload.node_processor` alone.
#[test]
fn a_callback_of_the_font_loader_is_not_one_of_a_package() {
    let source = r#"\documentclass{article}
\edef\there{\directlua{tex.print(luatexbase.in_callback("pre_linebreak_filter", "mine") and "yes" or "no")}}
\directlua{luatexbase.add_to_callback("pre_linebreak_filter", function(h) return h end, "mine")}
\edef\added{\directlua{tex.print(luatexbase.in_callback("pre_linebreak_filter", "mine") and "yes" or "no")}}
\begin{document}\end{document}
"#;
    let cfg = Config { engine: Some(Engine::LuaHBTeX), ..crate::support::config() };
    let analysis = Machine::analyze(source, None, &cfg);
    assert_eq!(crate::support::body(&analysis, "there").trim_end(), "no");
    assert!(crate::support::body(&analysis, "added").contains("yes"));
}

/// `\textasciigrave` asks `tex.nest.top.mode`, and in vertical mode comes again after `tex.forcehmode`.
/// The modes as lualatex 1.24 prints them.
#[test]
fn lua_knows_the_mode_and_starts_a_paragraph() {
    let source = r#"\documentclass{article}
\newcommand\Mode[1]{\xdef#1{\directlua{tex.sprint(tex.nest.top.mode)}}}
\begin{document}
\Mode\Vert
\everypar{\gdef\Par{started}}\textasciigrave\ifhmode\gdef\After{horizontal}\fi\Mode\Hor
\setbox0\hbox{\Mode\Inner$\Mode\Math$}$$\Mode\Display$$
\setbox0\vbox{\Mode\InnerVert}
\end{document}
"#;
    let cfg = Config { engine: Some(Engine::LuaHBTeX), ..crate::support::config() };
    let analysis = Machine::analyze(source, None, &cfg);
    let wanted = [
        ("Vert", "1"),
        ("Par", "started"),
        ("After", "horizontal"),
        ("Hor", "134"),
        ("Inner", "-134"),
        ("Math", "-267"),
        ("Display", "267"),
        ("InnerVert", "-1"),
    ];
    for (name, body) in wanted {
        assert_eq!(crate::support::body(&analysis, name).trim_end(), body, "{name}");
    }
    assert!(analysis.facts.diagnostics.iter().all(|d| d.code != Code::UnknownTextRun));
}

#[test]
fn a_tagged_lualatex_document_is_wholly_analyzed() {
    for first in ["\\DocumentMetadata{}", "\\RequirePackage{pdfmanagement-testphase}\\DocumentMetadata{}"] {
        if first.contains("testphase") && !crate::support::installed_file_has("pdfmanagement-testphase.sty", "") {
            continue;
        }
        let source = format!("{first}\n\\documentclass{{article}}\n\\begin{{document}}\nx\n\\end{{document}}\n");
        let cfg = Config { engine: Some(Engine::LuaHBTeX), ..crate::support::config() };
        let analysis = Machine::analyze(&source, None, &cfg);
        let wrong: Vec<_> = (analysis.facts.diagnostics.iter())
            .filter(|d| {
                matches!(
                    d.code,
                    Code::RaisedError | Code::UnknownTextRun | Code::UnbalancedGroup | Code::RepeatedFailure
                )
            })
            .collect();
        // LaTeX 2026-11-01 loads the management itself: loaded before it, LuaLaTeX ends at its 100th error too.
        let twice = first.contains("testphase")
            && crate::support::installed_file_has("documentmetadata-support.ltx", "{pdfmanagement-init}");
        assert_eq!(analysis.stopped.is_empty(), !twice, "{first}: stopped {:?}", analysis.stopped);
        assert!(wrong.is_empty() || twice, "{first}: {wrong:?}");
    }
}

#[test]
fn a_tagged_document_leaves_no_group_open_in_lualatex() {
    let source =
        "\\DocumentMetadata{}\n\\documentclass{article}\n\\usepackage{array}\n\\begin{document}\nx\n\\end{document}\n";
    let cfg = Config { engine: Some(Engine::LuaHBTeX), ..crate::support::config() };
    let analysis = Machine::analyze(source, None, &cfg);
    let raised: Vec<_> = analysis.facts.diagnostics.iter().filter(|d| d.code == Code::RaisedError).collect();
    assert!(raised.is_empty(), "{raised:?}");
}

/// fontawesome5 makes one macro per glyph name of its font and then renews some (`\faDice`), as LuaTeX does without error.
#[test]
fn a_macro_per_glyph_name_is_there_to_renew() {
    if !crate::support::installed() {
        return;
    }
    let cfg = Config { engine: Some(Engine::LuaHBTeX), ..crate::support::config() };
    let source = r"\documentclass{article}\usepackage{fontawesome5}\begin{document}\faDice\end{document}";
    let analysis = Machine::analyze(source, None, &cfg);
    let raised: Vec<_> = analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| o.kind == OccKind::Message && o.key.contains("faDice"))
        .map(|o| &o.key)
        .collect();
    assert!(raised.is_empty(), "{raised:?}");
}
