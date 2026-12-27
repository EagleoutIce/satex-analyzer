//! Lua under LuaTeX: `\directlua` is read as the Lua it hands the engine,
//! what it prints of literals is read back, the modules it loads are
//! dependencies, and catcode tables switch the regime.

use crate::support::{analyze_latex, defined, undefined};
use satex::analysis::facts::Code;
use satex::analysis::machine::{Analysis, Machine};
use satex::engine::builtins::{LoadKind, OccKind};
use satex::plugins::Kernel;
use satex::project::config::{Config, Engine};

/// The LuaTeX primitives and nothing else.
fn primitives(source: &str) -> Analysis {
    let cfg = Config { engine: Some(Engine::LuaTeX), kernel: Some(Kernel::None), ..crate::support::config() };
    // initex has no grouping characters.
    let source = format!("\\catcode`\\{{=1 \\catcode`\\}}=2 {source}");
    Machine::analyze(&source, None, &cfg)
}

#[test]
fn a_printed_literal_is_read_back() {
    let analysis = primitives(
        // An undefined `\\` would expand to nothing, as in LuaTeX; `\string`
        // is how a document writes a backslash into Lua.
        r"\directlua{tex.print('\string\\def\string\\hello{world}') tex.sprint('\string\\def\string\\two{2}')}
\hello",
    );
    assert!(defined(&analysis, "hello"));
    assert!(defined(&analysis, "two"));
    let chunk = analysis.facts.occurrences.iter().find(|o| o.kind == OccKind::Lua).expect("recorded");
    assert!(chunk.key.starts_with("tex.print"), "{}", chunk.key);
}

/// `\pdfextension glyphtounicode` reads its two general texts (LuaTeX
/// manual, "PDF extensions"): they set nothing, so vertical mode stays.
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
    // one run per outcome of the test: defined on one, not on the other
    assert!(!undefined(&analysis, "a") && !defined(&analysis, "a"));
}

/// luaotfload.lua stops the run when `status.safer_option` is not 0; an unknown value
/// left every LuaTeX document without luaotfload, so fonts and tagging went unknown.
/// Pins: the value is that of a run without `--safer`.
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
fn the_token_library_defines_what_lua_runs() {
    // expl3.lua's shape: a function defining a name only while it is
    // undefined, and functions registered in `lua.get_functions_table()`.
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
    let analysis = primitives("\\directlua{local t = type(os.name) if t then tex.sprint(t) end}\\edef\\out{x}");
    assert!(analysis.facts.diagnostics.iter().any(|d| d.code == Code::LuaOutput));
    // The clock is unknown: neither `a` nor `b` is printed for sure, and
    // neither `==` nor `type` tells.
    let source = |test: &str| {
        format!(
            "\\directlua{{if {test} then tex.print('\\string\\\\gdef\\string\\\\a{{}}') else tex.print('\\string\\\\gdef\\string\\\\b{{}}') end}}"
        )
    };
    assert!(defined(&primitives(&source("1 > 0")), "a"));
    // Its type cannot be asked: the run stops, a gap. Its text prints one or the other.
    let analysis = primitives(&source("type(os.clock()) == 'number'"));
    for name in ["a", "b"] {
        assert!(!undefined(&analysis, name) && !defined(&analysis, name), "\\{name}");
    }
    assert!(analysis.facts.diagnostics.iter().any(|d| d.code == Code::LuaOutput));
    // A test of it has both outcomes, a run each (`status.cs_count` is not known either).
    for test in ["os.clock() + 1", "os.clock() == 0", "not os.clock()", "os.clock() < 2", "status.cs_count"] {
        let analysis = primitives(&source(test));
        for name in ["a", "b"] {
            assert!(!undefined(&analysis, name) && !defined(&analysis, name), "{test}: \\{name}");
        }
    }
}

/// Pins `kpse.find_file` answering nil for sure: the `else` arm ran as the only one.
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

/// Pins the digest of `a`: 16 bytes, the first `0C`. `tex.setmathcode` and its siblings were not there, so a module
/// that declares its math characters (lua-unicode-math) stopped in its main chunk and was reported missing.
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
    // `tex.linebreak` exists in LuaTeX; `pcall` must not take the error branch.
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
    // A field LuaTeX does not have is nil, as there.
    let analysis =
        primitives("\\directlua{if node.no_such_field == nil then tex.print('\\string\\\\gdef\\string\\\\c{}') end}");
    assert!(defined(&analysis, "c"));
}

#[test]
fn an_upper_case_magic_comment_selects_the_engine() {
    // TeXworks and TeXShop read `% !TEX program` and `% !TEX TS-program` alike. The engine a
    // comment names is read from the source before any kernel runs: a full run would build a
    // XeTeX kernel only to ask.
    for magic in ["% !TEX program = xelatex", "% !TeX TS-program = XeLaTeX"] {
        let source = format!("{magic}\n\\relax\n");
        let engine = satex::plugins::Plugins::sniff_engine(&crate::support::config(), &source);
        assert_eq!(engine, Engine::XeTeX, "{magic}");
    }
}

/// LuaTeX has 65536 registers of each kind (LuaTeX manual § 2.4): a number
/// e-TeX rejects names one register here, so `\newinsert` past 32767 in
/// the LaTeX kernel writes that register alone.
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

/// LuaTeX's case codes reach the whole of Unicode (LuaTeX manual § 2.2),
/// so the kernel's `load-unicode-data` sets `\lccode` past 255 without an
/// "Invalid code".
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

/// `lua.run: false`: no chunk runs, so what it prints is unknown.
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

/// Bug: fontspec asks luaotfload whether a font has a script, SaTeX stopped the chunk, and the flag the answer sets
/// kept its old value as exact.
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
    // Every reason to stop: not run at all, too deep, out of steps, out of memory.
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
    // Code not reached sets nothing, and what stands before stays.
    assert!(old(r"\directlua{m.ask()}", r"\ifnum\count5=1 ", &as_is), "m.set is not reached");
    assert!(old(&format!(r"\directlua{{{stop} if tex.count[5] == 3 then end}}"), r"\ifnum\count5=1 ", &as_is));
}

/// One Lua state serves every path. A global one arm of an undecided conditional sets is not
/// what the run without that arm reads: after the join `x` is 0 or 1, so neither test of it
/// is decided. Pins: the sibling path and the joined path read the arm's `x = 1` as certain.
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

/// The arm that does not set the global reads it while the other arm's run is already in the
/// one state. Pins: the `\else` arm read `x = 1`, which only the first arm's run holds.
#[test]
fn an_arm_does_not_read_what_its_sibling_arm_set() {
    let analysis = primitives(
        r"\directlua{x = 0}
\ifodd\uniformdeviate 7 \directlua{x = 1}\else
\ifnum\directlua{tex.print(x)}=0 \def\zero{}\else\def\wrong{}\fi\fi",
    );
    assert!(!undefined(&analysis, "zero"), "the arm that sets nothing reads the 0 from before the choice");
}

/// A path that waits at its `\fi` while its sibling runs is no longer inside the conditional
/// when it goes on. Two choices in a row: the second one's arms each start from a state the
/// first one's arms both ran in. Pins: a counter stepped on every path read as their sum.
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

/// Without any undecided choice the one state is the run's own: nothing is given up.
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

/// A run that writes no state it found leaves the state's identity alone, so the paths of an
/// undecided choice stay in step: both arms call a pure compare in an old table (as expl3's
/// `\str_if_eq` calls `l3kernel.strcmp`), and the run after the join still runs.
/// Pins: every run, even a pure one, advanced the state's last run, so after the first arm's
/// compare its sibling and the joined path were out of step and every later run was unknown.
#[test]
fn a_run_that_writes_nothing_keeps_forked_paths_in_step() {
    let analysis = primitives(
        r"\directlua{cmp = {} function cmp.eq(a, b) tex.print(a == b and 1 or 0) end n = 0}
\ifodd\uniformdeviate 7 \ifnum\directlua{cmp.eq('a', 'a')}=1 \fi\else\ifnum\directlua{cmp.eq('a', 'b')}=0 \fi\fi
\directlua{local t = {} t.v = 1 n = n + t.v}\ifnum\directlua{tex.print(n)}=1 \def\one{}\fi",
    );
    assert!(defined(&analysis, "one"), "the pure compares left both paths in step");
}

/// Node type, whatsit subtype and mode numbers are the engine's own tables: `node.id`,
/// `node.subtype` agree with `node.types()`, `node.whatsits()`, and `tex.getmodevalues()` names
/// `horizontal`. lualinksplit (loaded by every `\DocumentMetadata` under LuaTeX) asks for
/// `pdf_start_link` and the modes. Pins: a hand-written whatsit table knew 7 subtypes, with
/// `save_pos`, `late_lua`, `user_defined` one off (LuaHBTeX 1.24 has `late_special` at 4), and the
/// three functions were unknown, so loading lualinksplit failed.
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

/// A run that fails on something unknown before it writes leaves the state as it was, so the
/// paths of an undecided choice stay in step: one arm's run stops at `status.list()`, and the
/// runs after the join still run. The VM counts the write mlua makes when it raises the error
/// (the metatable of a pooled error userdata), which is not the run's.
/// Pins: every failed run counted as a change of the state; expl3 under LuaTeX then lost the
/// state on all but one path after the first failed `\directlua`, and every later string
/// compare (`l3kernel.strcmp`) was unknown there: 60k forks and no tagging facts in a tagged
/// LuaLaTeX document.
#[test]
fn a_run_that_fails_before_writing_keeps_forked_paths_in_step() {
    let analysis = primitives(
        r"\directlua{n = 0}
\ifodd\uniformdeviate 7 \directlua{tex.print(status.list().x)}\fi
\directlua{n = n + 1}\ifnum\directlua{tex.print(n)}=1 \def\one{}\fi",
    );
    assert!(defined(&analysis, "one"), "the failed run wrote nothing: both paths stay in step");
}

/// The sound side of the test above: a run that writes and then fails changed the state, so
/// the path without it does not read its write. Pins: the write count taken where the run
/// failed must not drop the writes made before that point.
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

/// Every way Lua code writes state it found counts as a write: an upvalue, a raw set, a new
/// key, a metatable, a coroutine resumed, a library table. One arm of an
/// undecided choice writes; after the join the read is undecided, never the arm's value.
/// Pins: a write tracking that misses a channel keeps both paths in step on a state only one
/// of them changed, and the read is the arm's value as certain.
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
            // The path without the write reads 0: `\one` is not certain, `\zero` may be defined.
            defined(&analysis, "one") || undefined(&analysis, "zero")
        })
        .map(|(_, write, _)| *write)
        .collect();
    assert!(missed.is_empty(), "writes read as certain on both paths: {missed:?}");
}

/// A run that stops at a test of an unknown value and wrote nothing runs once per outcome
/// (the VM takes the outcomes the host gives, `satex_choose`), and what the runs print is one
/// of their texts. Up to the test the later runs get what the first run's library calls
/// returned, so the machine reads the scanned text once. Pins: expl3's `\tex_strcmp:D` under
/// LuaTeX (`scan_string` twice, `<`, `==`, `put_next`) on an unknown string was unknown text,
/// so every `\str_if_eq:nnTF` of unknown text ran garbage (tagpdf's namespace loop).
#[test]
fn a_test_of_an_unknown_value_in_a_run_that_writes_nothing_has_each_outcome() {
    let analysis = primitives(
        r"\edef\x{\uniformdeviate 9 }\directlua{local s = token.scan_string() if s == 'a' then tex.sprint('\string\\def\string\\same{}') else tex.sprint('\string\\def\string\\other{}') end}{\x}\def\after{}",
    );
    assert!(!undefined(&analysis, "same") && !defined(&analysis, "same"), "the test may hold");
    assert!(!undefined(&analysis, "other") && !defined(&analysis, "other"), "the test may fail");
    assert!(defined(&analysis, "after"), "the text was scanned once");
}

/// The three results of a string comparison written as expl3 writes it for LuaTeX: tokens put
/// back after two tests. `\ifnum` over them is undecided, each arm live, nothing else read.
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

/// The sound side: a run per outcome is a reading without a guess only while it changes
/// nothing. Past a test that was given an outcome the VM stops a run before it stores into
/// state it found (`satex_guard`), and the host refuses calls that act on the machine
/// (`token.set_macro`): the result is unknown, as when the run stopped at the test.
/// Pins: an outcome's write must never be what a later run reads as certain.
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

/// A run that stops on something unknown did not do what its rest does: a value that rest
/// writes is unknown afterwards. TeX runs `n = 1` here (`os.clock()` is a number).
/// Pins: the stopped run left the state as it found it, and a later run read the old value
/// as certain, since only globals that were missing became unknown (`taint`).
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

/// Bug: every stopped run looked again, unpaid, and two tagged paragraphs under LuaTeX ran over 110 s.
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

/// Bug: only globals the stopped chunk itself assigns became unknown, so each of these printed its old 0 for sure.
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
    // What the call does not write stays as it was.
    for (call, read) in [("field()", "n"), ("set()", "t.v"), ("bump()", "t.d"), ("field()", "t.sub.v")] {
        assert!(old(call, read), "{call} leaves {read} alone");
    }
}

/// A new slot of a table leaves the others: a package that stops before it stores the function it allocated
/// (`luatexbase.new_luafunction`) does not take the functions stored before with it. Pins: every Lua command of the
/// document, the kernel's string comparison among them, was unknown after such a package.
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

/// The statement a function stands in ran before it: `luacmd('tex_Ucharcat:D', function() … end)` of expl3.lua makes a
/// command, a call of the command does not. Pins: a stopped character command left every Lua command of LuaLaTeX unknown,
/// and building the kernel took minutes.
#[test]
fn a_stopped_function_leaves_what_registered_it() {
    let analysis = primitives(
        r"\directlua{local t = lua.get_functions_table() function cmd(id, f) t[id] = f end
cmd(1, function() tex.sprint('7') end) cmd(2, function() tex.linebreak() end)}\luadef\seven=1 \luadef\stops=2
\stops \ifnum\seven=7 \def\kept{}\fi",
    );
    assert!(defined(&analysis, "kept"));
}

/// `\latelua` runs at shipout (LuaTeX manual), so what it reaches may be done from there on and not before; in a box
/// register it waits for any shipout, one after the other. What it prints is read before the output of the next Lua that
/// prints. `luatex` prints 2 for each register after its shipout, and `P7`. Bug pinned: it changed nothing.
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

/// `lfs.chdir` moves the run: `\input` reads the file of the new directory. Bug pinned: the file beside the document was
/// read for sure, and one only the new directory has was missing for sure.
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

/// luaotfload has its own functions in the callbacks (`luatexbase.in_callback('hpack_filter',
/// 'luaotfload.node_processor')` is true in LuaLaTeX, TeX Live 2026). SaTeX has its own fonts instead, so what the
/// lists hold is not known, a callback luaotfload leaves alone is. Bug pinned: false for sure.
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
    // The text may be any the chunk may print.
    let analysis = primitives(r"\directlua{local s = os.clock() .. '\string\\def\string\\made{}' tex.sprint(s)}");
    assert!(!undefined(&analysis, "made"));
}

/// Pins `\__tl_analysis_a_type:w`: once expl3.lua's function for `\Ucharcat` stopped, its first line
/// `luacmd('tex_Ucharcat:D', function()` counted as run, so the command had no known meaning and every register
/// `luacmd` may set no known value. LuaLaTeX's kernel then forked until `limits.format_line_steps`.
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

/// Bug: 13 stopped the chunk, as the number 13 is another command in `token.new`, and a table's tokens came before its
/// strings.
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

/// Bug: a command that is no character stopped the chunk.
#[test]
fn a_token_of_a_lua_function_calls_it() {
    let analysis = primitives(
        r"\directlua{lua.get_functions_table()[7] = function() tex.sprint('\string\\def\string\\seven{}') end
local t = token.new(7, token.command_id'lua_call') token.put_next(t)
if t.csname == nil then token.set_macro('nameless', '') end}",
    );
    assert!(defined(&analysis, "seven") && defined(&analysis, "nameless"));
}

/// Bug: a last `tex.print` ended its line, so expl3 named the engine `luahb tex`, and a name could go on in the next
/// string.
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

/// `\end` runs the output routine until the page is empty and `\deadcycles` is 0 (tex.web § 1054), and TeX ships the
/// page itself after `\maxdeadcycles` runs that shipped nothing (§ 1024). Bug: any `\directlua` in the routine made
/// what it leaves unknown, each page break that may be there fired the routine again, and the paths doubled at every
/// one of the 25 rounds. Checked with `luatex -ini`: "Output loop", one page.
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
    // Rounds times ways is less than the rounds' work squared, and far less than the ways of all rounds.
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

/// Pins `pcall(require, 'luaharfbuzz')`, which stopped the kernel's chunk that names the engine.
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

/// Bug: `nodes` was unknown, so `require 'expl3'` stopped at each job's start, expl3's string test meant anything and
/// no word of any LuaLaTeX document was read. `input_level_string` counted as luaotfload's callback too, where only
/// latex.ltx's own is in it (`callback_descriptions`, TeX Live 2026), and adding that stopped.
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

/// Bug: unicode-math loads `name:Latin Modern Math:…;mathfontdimen=xetex;`, a feature satex's shaping does not follow,
/// and asks for the script `math`. The answer was unknown, so `\begin{document}` forked over all that fontspec sets up
/// by it. Checked with `lualatex` (TeX Live 2026): it has `math` and not `dflt`.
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

/// Bug: of FreeSerif's four faces only the italic lacks Greek, so `Script=Greek` was unknown for the upright one,
/// `\newfontfamily\greekfont{FreeSerif}[Script=Greek]` forked and raised errors in a correct document. Checked with
/// `lualatex` (TeX Live 2026).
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

/// More tests of unknown values than `lua.outcomes` runs can follow: the result is unknown,
/// as before, never the text of some of the outcomes.
#[test]
fn more_outcomes_than_runs_allowed_is_unknown() {
    let analysis = primitives(
        r"\edef\x{\uniformdeviate 9 }\directlua{local s, n = token.scan_string(), 0 for i = 1, 20 do if s == i then n = n + 1 end end tex.sprint('\string\\def\string\\done{}')}{\x}",
    );
    assert!(!defined(&analysis, "done"), "the run was given up");
}

/// LuaLaTeX looks a package up with `kpse.find_file` and reads the path it gets back. The run's
/// directory is the document's, so a file found there is named from there. Named from satex's
/// own directory it was looked for at `dir/dir/foo.sty`: `satex -f dir/main.tex lint` gave
/// "`foo.sty` is not in this installation" for a package beside the document, and only under
/// LuaTeX and only from another directory.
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
    // The document by a relative path: up to the root, then down.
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

/// LuaTeX's `\dump` keeps no Lua state but the `lua.bytecode` registers, which the
/// `pre_dump` callback fills: expl3 stores the kernel's integer arrays there and
/// `\everyjob` reads them back. Dropped, every kernel array was empty in the job, so
/// l3regex read nil ("Missing number") and forked on unknown text
/// (`benches/docs/expl3_doc.tex`: 500M steps for 1.5M). Pins: an array the kernel made
/// has its size in the document, and an entry written there reads back among zeros.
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

/// LuaTeX's `tex.<name>` gives an integer parameter's value (LuaTeX manual, "The tex
/// library"), `tex.settoks` sets a token register to a string's characters and
/// `status.filename` names the file read as kpathsea found it. iftex reads
/// `tex.outputmode` for `\ifpdf`: unknown, `\ifpdf` stayed false and bookmark loaded its
/// dvips driver under LuaLaTeX, whose level loop forked 8.5k times on three sections;
/// bookmark's `srcfile` (`tex.settoks('toks@', status.filename)`) was unknown text, which
/// split every bookmark line written to the `.aux`.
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

/// Bug class pinned: whose Lua it is was read off the file `\\directlua` stands in, so errors in `luacode*` and
/// `\\luaexec` were silent.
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

/// Bug: `require 'lualibs'` stopped at each of them, so all of LuaTeX-ja's functions were unknown.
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

/// The text of `\r` on every path: what two sides of an undecided test leave.
fn forked(before: &str, left: &str, right: &str, after: &str) -> Analysis {
    primitives(&format!(
        r"\catcode`\#=6 \def\same#1#2{{\directlua{{tex.sprint([[#1]] == [[#2]] and 1 or 0)}}}}
\directlua{{{before}}}
\ifnum\directlua{{tex.print(os.time())}}>1 \directlua{{{left}}}\def\side{{l}}\else \directlua{{{right}}}\def\side{{r}}\fi
{after}"
    ))
}

/// One Lua state serves every path. Where another path's run changed it, what that run did not write is still this path's.
/// Pins: such a path ran no Lua at all, so expl3's string comparison was undecided on it and the paths multiplied
/// without end (`\usepackage{tagpdf}` under LuaLaTeX).
#[test]
fn a_path_reads_what_no_other_path_wrote() {
    let compare = r"\ifnum\same{a}{a}=1 \def\yes{}\fi \ifnum\same{a}{b}=1 \else\def\no{}\fi";
    for (left, right) in [("t = 1", "t = 2"), ("t = 1", ""), ("u.x = 1", "u.y = {}"), ("lua.name = 1", "f = print")] {
        let analysis = forked("u = {}", left, right, compare);
        assert!(defined(&analysis, "yes") && defined(&analysis, "no"), "{left} | {right}");
    }
}

/// What the other path's run wrote is unknown here: a global, a field, an entry of a list, its length, a key it removed,
/// a function's local, a metatable.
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
        // the path that wrote knows, the other does not
        let analysis = forked(before, write, "", &after);
        assert!(!defined(&analysis, "yes") && !defined(&analysis, "no"), "{write}: {test}");
        let analysis =
            forked(before, write, "", r"\directlua{if u.b == 1 then tex.sprint('\string\\def\string\\yes{}') end}");
        let whole = write.starts_with("setmetatable");
        assert_eq!(defined(&analysis, "yes"), !whole, "{write} leaves u.b");
    }
}

/// A path that lacks the state's last runs changes none of it: what it may have written is unknown to it, and still known
/// to the path that has them all.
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

/// A document that only loads tagpdf under LuaLaTeX ends. Pins: past the first two paths no Lua ran, so each comparison
/// doubled them. The bound is ten times what pdfLaTeX needs of the same document, in steps.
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

/// tex.web § 232: a register never assigned holds zero. Pins: under a name an allocator gave it, Lua read it as unknown,
/// so tagpdf's Lua stopped at its first call.
#[test]
fn a_register_never_assigned_is_zero_in_lua() {
    let cfg = Config { engine: Some(Engine::LuaTeX), ..crate::support::config() };
    let source = r"\documentclass{article}\newcount\mine\newdimen\size
\directlua{if tex.count.mine + tex.getcount('mine') + tex.dimen.size + tex.count[1000] == 0 then tex.sprint('\string\\def\string\\yes{}') else tex.sprint('\string\\def\string\\no{}') end}
\begin{document}\end{document}";
    let analysis = Machine::analyze(source, None, &cfg);
    assert!(defined(&analysis, "yes") && undefined(&analysis, "no"));
}

/// `arg` is the command line: strings, the document its last. Pins: each entry was a function, so hyperxmp's look for the
/// output directory stopped, and the size of the last PDF was unknown.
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

/// Packages whose Lua registers callbacks on typeset lists or asks for what satex does not follow load to their end.
/// Bugs pinned: the run of the module stopped there, all it had set was unknown, and luacolor's own check then said
/// "Wrong version of lua module", lua-ul and luamplib ended in errors of names no one knew. An older luamplib looks for its
/// cache folder while it loads, whose place is not known.
#[test]
fn packages_with_a_lua_module_load_without_an_error() {
    for (package, module, has) in [
        ("luacolor", "luacolor.lua", ""),
        ("lua-ul", "lua-ul.lua", ""),
        ("luamplib", "luamplib.lua", "return cachedir"),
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

/// Checked with `lualatex` (TeX Live 2025 and 2026): each of these runs to its end and answers so. Bug pinned: each
/// stopped the chunk.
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
    // What follows an unknown seed is unknown, and what a callback may do to TeX may have been done.
    let analysis = primitives(
        r"\directlua{math.randomseed(os.time()) if math.random(2) == 1 then tex.sprint('\string\\def\string\\one{}') end}
\count1=1 \directlua{callback.register('hpack_filter', function(h) tex.setcount(1, 2) return h end)}
\ifnum\count1=1 \def\same{}\fi",
    );
    assert!(!defined(&analysis, "one") && !undefined(&analysis, "one"));
    assert!(!defined(&analysis, "same") && !undefined(&analysis, "same"));
}
