//! Minimal reproducers for what the user's own libraries (tikzpingus, TeXCHR,
//! xlistings, fancyqr, the lambda-calculus visualizer) exposed. Each test
//! stands alone. The `#[ignore]`d one at the end runs the libraries themselves,
//! when checked out.

use crate::support::PRELUDE;
use crate::support::bare;
use satex::analysis::facts::Code;
use satex::analysis::facts::Severity;
use satex::analysis::machine::{Analysis, Machine};
use satex::engine::tex::Meaning;
use satex::project::config::{Config, Load, Texmf};

fn analyze(source: &str) -> Analysis {
    Machine::analyze(&format!("{PRELUDE}{source}"), None, &bare())
}

/// With the LaTeX kernel, whose `\newcount` and relatives are its own code.
fn analyze_kernel(source: &str) -> Analysis {
    Machine::analyze(
        source,
        None,
        &Config {
            load: Load { format: true, ..Default::default() },
            texmf: Texmf { kpsewhich: true, ..Default::default() },
            ..bare()
        },
    )
}

fn gaps(analysis: &Analysis) -> Vec<String> {
    analysis
        .facts
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Unsupported)
        .map(|d| format!("{}: {}", d.code, d.message))
        .collect()
}

fn body(analysis: &Analysis, name: &str) -> String {
    match analysis.interner.lookup(name).map(|sym| analysis.env.meaning(sym)) {
        Some(Meaning::Macro(m)) => satex::engine::tex::detokenize(&m.replacement_text, &analysis.interner),
        other => format!("{other:?}"),
    }
}

#[test]
fn a_register_is_assigned_from_a_numbered_register() {
    // plain.tex's `\alloc@`: `\allocationnumber=\count11`.
    let analysis = analyze(
        r"\count11=10 \countdef\an=21 \an=\count11
\ifnum\count21=10 \def\ok{yes}\else\def\ok{no}\fi",
    );
    assert!(gaps(&analysis).is_empty(), "{:?}", gaps(&analysis));
    assert_eq!(body(&analysis, "ok"), "yes");
}

#[test]
fn a_countdef_name_and_its_register_are_one_register() {
    // plain.tex's `\countdef\insc@unt=20` after `\count20=255`.
    let analysis = analyze(
        r"\count20=255 \countdef\ins=20 \advance\ins by -1
\ifnum\count20=254 \def\ok{yes}\else\def\ok{no}\fi
\chardef\c=7 \ifnum\c=7 \def\ch{yes}\else\def\ch{no}\fi",
    );
    assert_eq!(body(&analysis, "ok"), "yes");
    assert_eq!(body(&analysis, "ch"), "yes");
}

#[test]
fn newcount_hands_out_the_next_register_number() {
    // supp-pdf.mkii allocates until `\meaning` shows a number above 20.
    let analysis = analyze_kernel(
        r"\newcount\qa \newcount\qb \qa=5
\edef\shown{\meaning\qa|\meaning\qb}
\ifnum\qa=5 \def\ok{yes}\else\def\ok{no}\fi",
    );
    let shown = body(&analysis, "shown");
    let numbers: Vec<u32> = shown.split('|').filter_map(|m| m.strip_prefix(r"\count")?.parse().ok()).collect();
    assert!(numbers.len() == 2 && numbers[1] == numbers[0] + 1 && numbers[0] > 22, "{shown}");
    assert_eq!(body(&analysis, "ok"), "yes");
}

#[test]
fn an_else_that_ends_the_test_of_its_own_conditional_waits_for_it() {
    // supp-pdf.mkii: `\ifnum\expandafter\strip\meaning#2>20\else…\fi`, where
    // the `\else` ends the number (tex.web § 510).
    let analysis = analyze_kernel(
        r"\def\strip#1{\ifnum10<9#1 #1\else\expandafter\strip\fi}
\newcount\qa
\ifnum\expandafter\strip\meaning\qa>20\else\def\bad{}\fi
\ifnum1=1\else\def\bad{}\fi
\ifnum1=2\fi",
    );
    assert!(gaps(&analysis).is_empty(), "{:?}", gaps(&analysis));
    assert!(matches!(
        analysis.interner.lookup("bad").map(|s| analysis.env.meaning(s)),
        None | Some(Meaning::Undefined)
    ));
}

#[test]
fn the_relation_of_ifnum_is_read_with_expansion() {
    // xcolor.sty's `\XC@getmodclr`: the `\fi` of an `\ifcase` stands between
    // the number and the `>` (tex.web § 503).
    let analysis = analyze(r"\def\t#1{\ifnum\ifcase#1 0\or1 \fi>0 \def\r{yes}\else\def\r{no}\fi}\t1");
    assert_eq!(body(&analysis, "r"), "yes");
}

#[test]
fn afterassignment_fires_after_a_named_register_assignment() {
    // `\@defaultunits\@tempdimb=#2pt\relax\@nnil` in xcolor's `\rdivide`.
    let analysis = analyze_kernel(
        r"\def\strip#1\stop{}\newdimen\d
\afterassignment\strip\d=255pt\relax\stop \def\after{yes}",
    );
    assert!(gaps(&analysis).is_empty(), "{:?}", gaps(&analysis));
    assert_eq!(body(&analysis, "after"), "yes");
    assert!(analysis.facts.diagnostics.iter().all(|d| d.code != Code::RunawayArgument));
}

#[test]
fn the_meaning_of_a_let_copy_of_a_primitive_names_the_primitive() {
    // pgfkeys.code.tex compares `\string\expanded` with `\meaning` of its
    // `\let` copy, and stops loading when they differ.
    let analysis = analyze(r"\let\e\expanded \edef\a{\string\expanded}\edef\b{\meaning\e}");
    assert_eq!(body(&analysis, "a"), body(&analysis, "b"));
}

#[test]
fn a_package_sees_its_own_name_and_options() {
    // xkeyval's `\ProcessOptionsX` (FiraSans.sty) reads `\@currname`,
    // `\@currext` and `\opt@⟨name⟩.⟨ext⟩`.
    let directory = crate::support::tmp_root().join(format!("satex-currname-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("cn.sty"),
        "\\edef\\cnname{\\@currname.\\@currext}\\edef\\cnopt{\\csname opt@\\@currname.\\@currext\\endcsname}\n",
    )
    .unwrap();
    let document = directory.join("doc.tex");
    let source = "\\documentclass{article}\\usepackage[a,b]{cn}\\catcode`\\@=11 \\edef\\after{\\@currname}\n";
    std::fs::write(&document, source).unwrap();
    let cfg = Config {
        load: Load { packages: true, format: true, ..Default::default() },
        texmf: Texmf { kpsewhich: true, ..Default::default() },
        ..bare()
    };
    let analysis = Machine::analyze(source, Some(&document), &cfg);
    assert_eq!(body(&analysis, "cnname"), "cn.sty");
    assert_eq!(body(&analysis, "cnopt"), "a,b");
    assert_eq!(body(&analysis, "after"), "");
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn a_macro_whose_expansion_is_over_is_not_re_entered() {
    // pgfmath's `\expandafter\def\expandafter\pgfmathresult\expandafter{…}`
    // run many times in a row: each expansion ends before the next begins.
    let mut source = String::from(r"\def\r{1}\def\step{\expandafter\def\expandafter\r\expandafter{\r}}");
    for _ in 0..100 {
        source.push_str(r"\step");
    }
    let analysis = analyze(&source);
    assert!(
        analysis.facts.diagnostics.iter().all(|d| d.code != Code::RecursionWidened),
        "{:?}",
        analysis.facts.diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
    assert_eq!(body(&analysis, "r"), "1");
}

#[test]
fn an_unknown_dimension_still_prints_its_unit() {
    // pgfsys.code.tex: `\expandafter\Pgf@geT\the\pgf@x` with `\Pgf@geT#1pt`.
    let analysis = analyze_kernel(
        r"{\catcode`\p=12 \catcode`\t=12 \gdef\geT#1pt{#1}}\newdimen\d
\ifnum\pdfuniformdeviate2=0 \d=1pt\else\d=2pt\fi \edef\v{\expandafter\geT\the\d}",
    );
    assert!(analysis.facts.diagnostics.iter().all(|d| d.code != Code::RunawayArgument));
    assert!(gaps(&analysis).is_empty(), "{:?}", gaps(&analysis));
}

#[test]
fn the_pgfkeys_query_lists_every_key_with_its_handler() {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    // pgfkeys.code.tex needs `@` to be a letter (its own header says so);
    // the kernel leaves it `other`, as pdflatex does.
    let source = r"\makeatletter\input pgfkeys.code.tex
\newif\ifdraft
\pgfkeys{/demo/.is family, /demo,
  width/.initial=2cm, color/.style={fill=#1}, color/.default=red,
  draft/.is if=draft, mode/.is choice, mode/fast/.code={}, label/.code 2 args={}}
";
    let cfg = Config { load: Load { inputs: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(source, None, &cfg);
    let keys = satex::queries::query::pgfkeys(&analysis, Some("/demo"));
    let kind = |key: &str| {
        keys.iter()
            .find(|r| r["key"] == key)
            .map(|r| r["kind"].as_str().unwrap_or_default().to_string())
            .unwrap_or_else(|| panic!("{key} missing from {keys:?}"))
    };
    assert_eq!(kind("/demo"), "is family");
    assert_eq!(kind("/demo/width"), "initial");
    assert_eq!(kind("/demo/color"), "style");
    assert_eq!(kind("/demo/draft"), "is if");
    assert_eq!(kind("/demo/mode"), "is choice");
    assert_eq!(kind("/demo/mode/fast"), "code");
    assert_eq!(kind("/demo/label"), "code args");
    let color = keys.iter().find(|r| r["key"] == "/demo/color").unwrap();
    assert_eq!(color["default"], "red");
    assert_eq!(color["line"], 3);
    assert!(keys.iter().all(|r| !r["key"].as_str().unwrap().ends_with("activetrue")));
}

/// A feature model of a pgfkeys family needs each choice key's values and whether a key takes a
/// value at all. `.is choice` keeps its values as keys one level below it, `.is if` takes `true` and
/// `false`, `.value required`/`.value forbidden` constrain the argument. Pins choice keys listed with
/// no values while their values showed up as unrelated keys.
#[test]
fn a_pgf_choice_key_lists_its_values_and_its_argument_rule() {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let source = r"\makeatletter\input pgfkeys.code.tex
\newif\ifdraft
\pgfkeys{/demo/.cd, draft/.is if=draft, mode/.is choice, mode/fast/.code={}, mode/slow/.code={},
  size/.code={}, size/.value required, flag/.code={}, flag/.value forbidden, plain/.code={}}
";
    let cfg = Config { load: Load { inputs: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(source, None, &cfg);
    let keys = satex::queries::query::stored_keys(&analysis, Some("/demo"));
    let field = |key: &str, field: &str| {
        let row = keys.iter().find(|r| r["key"] == key).unwrap_or_else(|| panic!("{key} missing from {keys:?}"));
        row.get(field).cloned().unwrap_or_default()
    };
    assert_eq!(field("/demo/mode", "choices"), serde_json::json!(["fast", "slow"]));
    assert_eq!(field("/demo/draft", "choices"), serde_json::json!(["true", "false"]));
    assert_eq!(field("/demo/size", "argument"), "required");
    assert_eq!(field("/demo/flag", "argument"), "forbidden");
    assert!(field("/demo/plain", "argument").is_null());
}

/// l3keys keep a choice's values as `key code > ⟨path⟩/⟨value⟩`, booleans included, and the value rule
/// as the checker `key check > ⟨path⟩` means. The `keys` query lists these keys as pgf's. Pins
/// l3keys missing from the query and their choices missing from the rows.
#[test]
fn l3keys_show_their_choices_default_and_argument_rule() {
    let analysis = analyze_kernel(
        r"\documentclass{article}
\ExplSyntaxOn
\keys_define:nn {lk} { a .bool_set:N = \l_lk_a_bool, b .choices:nn = {x,y}{}, c .tl_set:N = \l_lk_c_tl,
  c .value_required:n = true, d .code:n = {}, d .default:n = 3 }
\ExplSyntaxOff
\begin{document}\end{document}",
    );
    let keys = satex::queries::query::stored_keys(&analysis, Some("lk/"));
    let field = |key: &str, field: &str| {
        let row = keys.iter().find(|r| r["key"] == key).unwrap_or_else(|| panic!("{key} missing from {keys:?}"));
        row.get(field).cloned().unwrap_or_default()
    };
    assert_eq!(field("lk/a", "choices"), serde_json::json!(["false", "true"]));
    assert_eq!(field("lk/b", "choices"), serde_json::json!(["x", "y"]));
    assert_eq!(field("lk/c", "argument"), "required");
    assert_eq!(field("lk/d", "default"), "3");
}

/// A package's options include those its `\DeclareOption*` passes to another package (graphicx hands
/// `draft` to graphics), and a handler that takes any other option (inputenc's encodings) shows as `*`.
/// Pins `controls` listing graphicx with only its one own option, inputenc with only `utf8x`, and amsmath
/// (loaded by a class) with no `*`.
#[test]
fn offered_options_follow_passed_options_and_show_an_open_handler() {
    let directory = crate::support::tmp_root().join(format!("satex-offers-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let write = |name: &str, text: &str| std::fs::write(directory.join(name), text).unwrap();
    write(
        "pa.sty",
        "\\DeclareOption{one}{}\\DeclareOption*{\\PassOptionsToPackage{\\CurrentOption}{pb}}\\ProcessOptions\\relax\\RequirePackage{pb}\n",
    );
    write("pb.sty", "\\DeclareOption{two}{}\\DeclareOption{three}{}\\ProcessOptions\\relax\n");
    write("pc.sty", "\\DeclareOption{x}{}\\DeclareOption*{\\def\\pcany{\\CurrentOption}}\\ProcessOptions\\relax\n");
    // a class without `\\DeclareOption*`: the kernel's own reset of the handler takes nothing
    write("pk.cls", "\\DeclareOption{y}{}\\ProcessOptions\\relax\\LoadClass{article}\n");
    let source = "\\documentclass{pk}\\usepackage{pa}\\usepackage{pc}\\begin{document}\\end{document}\n";
    let document = directory.join("doc.tex");
    write("doc.tex", source);
    let cfg = Config {
        load: Load { packages: true, format: true, ..Default::default() },
        texmf: Texmf { kpsewhich: true, ..Default::default() },
        ..bare()
    };
    let analysis = Machine::analyze(source, Some(&document), &cfg);
    let rows = satex::queries::query::controls_of(&analysis, &[], true);
    let offers = |package: &str| {
        let row = rows.iter().find(|r| r["tag"] == "offers" && r["name"] == package);
        row.unwrap_or_else(|| panic!("{package} missing from {rows:?}"))["value"].as_str().unwrap().to_string()
    };
    assert_eq!(offers("pa"), "one, three, two");
    assert_eq!(offers("pc"), "x, * (any other)");
    assert_eq!(offers("pk"), "y");
    let _ = std::fs::remove_dir_all(&directory);
}

/// xkeyval's `\define@choicekey` and `\define@boolkey` keep their values in the list their code
/// hands `\XKV@checkchoice`, and `\define@boolkey` also makes the switch `\ifKV@fam@key`, whose
/// setters `\KV@fam@keytrue`/`…false` share the key store's prefix. Pins choice keys with no values
/// and those setters listed as keys `frametrue` and `framefalse`.
#[test]
fn xkeyval_choice_and_bool_keys_list_their_values_and_no_setters() {
    let source = r"\documentclass{article}\usepackage{xkeyval}
\makeatletter
\define@choicekey{fx}{align}{left,center,right}{}
\define@boolkey{fx}{frame}[true]{}
\newcommand\fx[1][]{\setkeys{fx}{#1}}
\makeatother
\begin{document}\fx[align=left]\end{document}
";
    let cfg = Config {
        record_arguments: true,
        load: Load { packages: true, format: true, ..Default::default() },
        texmf: Texmf { kpsewhich: true, ..Default::default() },
        ..bare()
    };
    let analysis = Machine::analyze(source, None, &cfg);
    let rows = satex::queries::query::options(&analysis, "fx");
    let keys: Vec<&str> = rows.iter().filter_map(|r| r["key"].as_str()).collect();
    assert_eq!(keys, ["align", "frame"], "{rows:?}");
    let choices = |key: &str| rows.iter().find(|r| r["key"] == key).unwrap()["choices"].clone();
    assert_eq!(choices("align"), serde_json::json!(["center", "left", "right"]));
    assert_eq!(choices("frame"), serde_json::json!(["false", "true"]));
}

/// `\kvsetkeys` (hyperref's `\hypersetup`) sets keys keyval's `\define@key` stored under `KV@`, not
/// under a prefix spelled after the setter's name. Pins `options --for hypersetup` answering no keys.
#[test]
fn a_keyval_wrapper_finds_the_keys_under_kv() {
    let source = r"\documentclass{article}\usepackage{keyval,kvsetkeys}
\makeatletter
\define@key{hy}{color}{}\define@key{hy}{title}{}
\newcommand\hy[1]{\kvsetkeys{hy}{#1}}
\makeatother
\begin{document}\hy{color=red}\end{document}
";
    let cfg = Config {
        record_arguments: true,
        load: Load { packages: true, format: true, ..Default::default() },
        texmf: Texmf { kpsewhich: true, ..Default::default() },
        ..bare()
    };
    let analysis = Machine::analyze(source, None, &cfg);
    let rows = satex::queries::query::options(&analysis, "hy");
    let keys: Vec<&str> = rows.iter().filter_map(|r| r["key"].as_str()).collect();
    assert_eq!(keys, ["color", "title"], "{rows:?}");
}

/// A key belongs where it was declared: `.initial` and `.store in` define through pgfkeys' own code,
/// and a later `n=7` in the document redefines the value. The declaring file (a TikZ library) is what
/// the `library` query and go-to-definition name, and `initial` keeps the declared value. Pins keys
/// placed at pgfkeys.code.tex or at the document's use, with the declared value lost.
#[test]
fn a_pgf_key_is_placed_where_it_was_declared() {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let directory = crate::support::tmp_root().join(format!("satex-keysite-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("fk.tex"), "\\pgfkeys{/fk/.cd,\n  n/.initial=5,\n  t/.store in=\\fkt}\n").unwrap();
    let source = "\\makeatletter\\input pgfkeys.code.tex\n\\input fk.tex\n\\pgfkeys{/fk/n=7}\n";
    let document = directory.join("doc.tex");
    std::fs::write(&document, source).unwrap();
    let cfg = Config { load: Load { inputs: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(source, Some(&document), &cfg);
    let keys = satex::queries::query::stored_keys(&analysis, Some("/fk"));
    let row = |key: &str| keys.iter().find(|r| r["key"] == key).unwrap_or_else(|| panic!("{key} missing: {keys:?}"));
    for (key, line) in [("/fk/n", 2), ("/fk/t", 3)] {
        assert_eq!(row(key)["defined"]["file"], "fk.tex", "{key}: {:?}", row(key));
        assert_eq!(row(key)["defined"]["line"], line, "{key}");
    }
    assert_eq!(row("/fk/n")["initial"], "5");
    assert_eq!(row("/fk/n")["value"], "7");
    let _ = std::fs::remove_dir_all(&directory);
}

/// A switch nothing in the run was seen to depend on still answers `controls` by any spelling of its
/// name (`my@x`, `ifmy@x`, `\ifmy@x`) with its value, as `controls` without a name lists it. Pins
/// `controls Gin@draft` and `controls if@twoside` answering no rows while the list showed the switch.
#[test]
fn a_named_switch_answers_controls_by_any_spelling() {
    let analysis = analyze_kernel("\\makeatletter\\newif\\ifmy@x \\my@xtrue\n");
    for name in ["my@x", "ifmy@x", "\\ifmy@x"] {
        let rows = satex::queries::query::controls_of(&analysis, &[name.to_string()], false);
        let row = rows.iter().find(|r| r["tag"] == "switch").unwrap_or_else(|| panic!("{name}: {rows:?}"));
        assert_eq!(row["value"], "true", "{name}");
    }
}

/// The value `controls` gives a switch is the one after `\ProcessOptions` on this run: the options given
/// flip their switches, the others keep the package's initial value. pdflatex prints `TFT` for
/// `\ifflip@utf`, `\ifflip@color`, `\ifflip@keep` with `[utf8,nocolor]`.
#[test]
fn switch_values_follow_the_options_given() {
    let directory = crate::support::tmp_root().join(format!("satex-flip-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(
        directory.join("flip.sty"),
        "\\newif\\ifflip@utf \\flip@utffalse\n\\newif\\ifflip@color \\flip@colortrue\n\\newif\\ifflip@keep \\flip@keeptrue\n\
         \\DeclareOption{utf8}{\\flip@utftrue}\n\\DeclareOption{nocolor}{\\flip@colorfalse}\n\\DeclareOption{nokeep}{\\flip@keepfalse}\n\
         \\ProcessOptions\n",
    )
    .unwrap();
    let source = "\\documentclass{article}\n\\usepackage[utf8,nocolor]{flip}\n\\begin{document}x\\end{document}\n";
    let document = directory.join("doc.tex");
    std::fs::write(&document, source).unwrap();
    let cfg = Config {
        load: Load { packages: true, format: true, ..Default::default() },
        texmf: Texmf { kpsewhich: true, ..Default::default() },
        ..bare()
    };
    let analysis = Machine::analyze(source, Some(&document), &cfg);
    let rows = satex::queries::query::controls_of(&analysis, &[], true);
    let value = |name: &str| {
        let row = rows.iter().find(|r| r["tag"] == "switch" && r["name"] == name);
        row.unwrap_or_else(|| panic!("{name} missing"))["value"].as_str().unwrap().to_string()
    };
    assert_eq!([value("\\ifflip@utf"), value("\\ifflip@color"), value("\\ifflip@keep")], ["true", "false", "true"]);
    let _ = std::fs::remove_dir_all(&directory);
}
