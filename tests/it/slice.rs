//! `satex slice`: the part of a document a name depends on, or that depends
//! on it.
//!
//! A backward slice holds every definition and call that can decide what the
//! sliced name means at the slice point. The source it rebuilds is balanced TeX
//! giving that name the same meaning. Keeping what cannot matter is imprecision;
//! dropping what can is a bug.

use crate::support::{PRELUDE, analyze_kernel};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::support::bare;
use crate::support::installed;
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, Load, Texmf};
use satex::queries::query::{self, At, Direction, Record};

/// No format, no packages: the primitives are enough for documents whose
/// answer is decidable by hand.
fn analyze(source: &str) -> Analysis {
    Machine::analyze(source, None, &bare())
}

// `PRELUDE` (INITEX catcodes, tex.web § 232) stays out of `analyze()`/`bare()`:
// a hidden prelude would offset every span read back against the `source` a test
// passed. Tests carry it in their own literal, on line 1, so line numbers stay put
// (on a line of its own where the test's position names line 1).

fn scratch(name: &str) -> PathBuf {
    let directory = crate::support::tmp_root().join("satex-slice-test").join(name);
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("a scratch directory");
    directory
}

fn slice_at(analysis: &Analysis, names: &[&str], at: Option<At>, direction: Direction) -> Vec<Record> {
    let names: Vec<String> = names.iter().map(|n| (*n).to_string()).collect();
    query::slice(analysis, &names, at.as_ref(), direction)
}

/// `\name@line` per vertex the slice keeps: enough to tell definition sites in from out.
fn marks(records: &[Record]) -> Vec<String> {
    let mut out: Vec<String> = records
        .iter()
        .map(|record| {
            format!("{}@{}", record["name"].as_str().unwrap_or_default(), record["line"].as_u64().unwrap_or_default())
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

fn backward(analysis: &Analysis, names: &[&str]) -> Vec<String> {
    marks(&slice_at(analysis, names, None, Direction::Backward))
}

fn at(analysis: &Analysis, line: u32, col: u32) -> Vec<String> {
    marks(&slice_at(analysis, &[], Some(At::here(line, col)), Direction::Backward))
}

fn holds(found: &[String], wanted: &str) -> bool {
    found.iter().any(|m| m == wanted)
}

fn assert_holds(found: &[String], wanted: &[&str], missing: &[&str]) {
    for mark in wanted {
        assert!(holds(found, mark), "{mark} belongs in the slice: {found:?}");
    }
    for mark in missing {
        assert!(!holds(found, mark), "{mark} cannot affect the slice: {found:?}");
    }
}

// --- what the slice point decides --------------------------------------

#[test]
fn a_slice_point_takes_the_definition_in_force_and_not_the_last_one() {
    // `\def` neither tests nor keeps the meaning it overwrites, so line 1 cannot reach line 3.
    let analysis = analyze(&format!("{PRELUDE}\\def\\foo{{first}}\n\\def\\foo{{second}}\n\\foo\n"));
    assert_holds(&at(&analysis, 3, 1), &["\\foo@2"], &["\\foo@1"]);
    // Sliced by name, every site of that name is a criterion, so both are in.
    assert_holds(&backward(&analysis, &["\\foo"]), &["\\foo@1", "\\foo@2"], &[]);
}

#[test]
fn a_redefinition_reads_the_definition_it_replaces() {
    // `\renewcommand` goes through `\@ifundefined`, which errors unless the name
    // exists: the earlier definition is a dependency of the later one.
    let analysis = analyze_kernel("\\newcommand{\\foo}{first}\n\\renewcommand{\\foo}{second}\n\\foo\n");
    assert_holds(&at(&analysis, 3, 1), &["\\foo@1", "\\foo@2"], &[]);
}

#[test]
fn a_provision_that_does_nothing_is_not_in_the_slice() {
    // `\provide@command` defines a scratch name when the name is taken, so line 2
    // decides the use on line 3 and line 3's body never takes effect. The bodies typeset nothing: text in the
    // preamble runs LaTeX's `Missing \\begin{document}` error, whose code reads names line 2 wrote.
    let analysis = analyze_kernel("\\newcommand{\\p}{\\relax}\n\\providecommand{\\p}{\\relax\\relax}\n\\p\n");
    assert_holds(&at(&analysis, 3, 1), &["\\p@1"], &["\\p@2", "\\providecommand@2"]);
}

#[test]
fn a_provision_of_a_free_name_defines_it() {
    let analysis = analyze_kernel("\\providecommand{\\q}{only}\n\\q\n");
    assert_holds(&at(&analysis, 2, 1), &["\\q@1"], &[]);
}

#[test]
fn a_let_chain_reaches_the_definition_at_the_end_of_it() {
    let analysis = analyze(&format!("{PRELUDE}\\def\\base{{B}}\n\\let\\alias\\base\n\\let\\second\\alias\n\\second\n"));
    assert_holds(&at(&analysis, 4, 1), &["\\base@1", "\\alias@2", "\\second@3"], &[]);
}

#[test]
fn every_definition_dialect_reaches_its_use() {
    let analysis = analyze_kernel(concat!(
        // Bodies typeset nothing: preamble text would run `\\everypar`, whose
        // `Missing \\begin{document}` error reads every definition.
        "\\def\\plain{\\relax}\n",
        "\\newcommand{\\fresh}{\\relax}\n",
        "\\DeclareRobustCommand{\\robust}{\\relax}\n",
        "\\plain\\fresh\\robust\n",
    ));
    assert_holds(&at(&analysis, 4, 1), &["\\plain@1"], &["\\fresh@2", "\\robust@3"]);
    assert_holds(&at(&analysis, 4, 7), &["\\fresh@2"], &["\\plain@1", "\\robust@3"]);
    assert_holds(&at(&analysis, 4, 13), &["\\robust@3"], &["\\plain@1", "\\fresh@2"]);
}

#[test]
fn a_definition_rolled_back_with_its_group_is_not_in_a_later_slice() {
    // TeXbook § 275: a local assignment ends with its group, so line 3 sees the outer meaning.
    let analysis = analyze(&format!("{PRELUDE}\\def\\g{{outer}}\n{{\\def\\g{{inner}}\\g}}\n\\g\n"));
    assert_holds(&at(&analysis, 3, 1), &["\\g@1"], &["\\g@2"]);
    assert_holds(&at(&analysis, 2, 15), &["\\g@2"], &["\\g@1"]);
}

#[test]
fn a_definition_rolled_back_with_begingroup_is_not_in_a_later_slice() {
    // `\begingroup` opens a group like a brace does (tex.web § 269), so the
    // inner definition cannot reach line 5.
    let analysis = analyze(&format!("{PRELUDE}\\def\\g{{outer}}\n\\begingroup\n\\def\\g{{inner}}\n\\endgroup\n\\g\n"));
    assert_holds(&at(&analysis, 5, 1), &["\\g@1"], &["\\g@3"]);
    assert_holds(&at(&analysis, 3, 1), &["\\g@3"], &[]);
}

#[test]
fn a_global_definition_inside_a_group_survives_it() {
    let analysis = analyze(&format!("{PRELUDE}\\def\\g{{outer}}\n{{\\global\\def\\g{{inner}}}}\n\\g\n"));
    assert_holds(&at(&analysis, 3, 1), &["\\g@2"], &["\\g@1"]);
}

#[test]
fn both_arms_of_an_undecided_condition_are_in_the_slice() {
    // The random test is undecided, so either definition may be in force at line 6:
    // keep both, and the test.
    let analysis =
        analyze(&format!("{PRELUDE}\\ifnum\\pdfuniformdeviate2=0\n\\def\\m{{a}}\n\\else\n\\def\\m{{b}}\n\\fi\n\\m\n"));
    assert_holds(&at(&analysis, 6, 1), &["\\m@2", "\\m@4", "\\ifnum@1"], &[]);
}

#[test]
fn an_undecided_condition_keeps_the_definition_it_may_not_replace() {
    // No `\else`: the arm may not run, so the earlier definition stays possible.
    let analysis = analyze(&format!("{PRELUDE}\\def\\m{{a}}\n\\ifnum\\pdfuniformdeviate2=0 \\def\\m{{b}}\\fi\n\\m\n"));
    assert_holds(&at(&analysis, 3, 1), &["\\m@1", "\\m@2", "\\ifnum@2"], &[]);
}

// --- registers ---------------------------------------------------------

#[test]
fn a_counter_slice_holds_every_assignment_to_it() {
    // `\addtocounter` reads the value and `\setcounter` the declaration: line 3 depends on both.
    let analysis = analyze_kernel("\\newcounter{step}\n\\setcounter{step}{3}\n\\addtocounter{step}{2}\n");
    assert_holds(&at(&analysis, 3, 1), &["\\c@step@1", "\\c@step@2", "\\c@step@3"], &[]);
}

#[test]
fn a_length_slice_holds_setlength_and_addtolength() {
    let analysis = analyze_kernel("\\newlength{\\gap}\n\\setlength{\\gap}{1pt}\n\\addtolength{\\gap}{2pt}\n");
    assert_holds(&at(&analysis, 3, 1), &["\\gap@1", "\\gap@2", "\\gap@3"], &[]);
}

#[test]
fn reading_a_register_depends_on_what_was_assigned_to_it() {
    // `\the\gap` uses the register (tex.web § 465): its slice holds the assignments that set it.
    let analysis =
        analyze_kernel("\\newlength{\\gap}\n\\setlength{\\gap}{1pt}\n\\addtolength{\\gap}{2pt}\n\\the\\gap\n");
    assert_holds(&at(&analysis, 4, 1), &["\\gap@1", "\\gap@2", "\\gap@3", "\\gap@4"], &[]);
}

#[test]
fn a_forward_slice_from_a_declaration_reaches_the_assignments() {
    let analysis = analyze_kernel("\\newlength{\\gap}\n\\setlength{\\gap}{1pt}\n\\the\\gap\n");
    let forward = marks(&slice_at(&analysis, &[], Some(At::here(1, 1)), Direction::Forward));
    assert_holds(&forward, &["\\gap@1", "\\gap@2", "\\gap@3"], &[]);
}

// --- names that are not plain control words ----------------------------

#[test]
fn an_environment_slice_holds_both_halves_of_it() {
    // `\newenvironment{note}` defines `\note` and `\endnote`: the slice reaches both.
    let analysis = analyze_kernel("\\newenvironment{note}{A}{B}\n\\begin{note}\nx\n\\end{note}\n");
    assert_holds(&backward(&analysis, &["note"]), &["\\note@1", "\\endnote@1"], &[]);
}

#[test]
fn an_expl3_name_with_colons_can_be_sliced() {
    // expl3 is `expl3-code.tex`, which only the (cached) kernel brings.
    let cfg = Config {
        load: Load { format: true, ..Default::default() },
        texmf: Texmf { kpsewhich: true, ..Default::default() },
        ..bare()
    };
    let analysis = Machine::analyze(
        concat!(
            "\\ExplSyntaxOn\n",
            "\\cs_new:Npn \\my_helper:n #1 { [#1] }\n",
            "\\cs_new:Npn \\my_wrap:n #1 { \\my_helper:n {#1} }\n",
            "\\ExplSyntaxOff\n",
        ),
        None,
        &cfg,
    );
    assert_holds(&backward(&analysis, &["\\my_wrap:n"]), &["\\my_helper:n@2", "\\my_wrap:n@3"], &[]);
}

#[test]
fn an_active_character_can_be_sliced() {
    // `~` names the active character, which is kept apart from the control
    // symbol `\~` (tex.web § 222).
    let analysis = analyze(&format!("{PRELUDE}\\def\\sub{{S}}\n\\catcode`\\~=13\n\\def~{{\\sub}}\na~b\n"));
    assert_holds(&backward(&analysis, &["~"]), &["\\sub@1", "~@3"], &[]);
}

#[test]
fn a_name_built_with_csname_can_be_sliced() {
    let analysis = analyze(&format!(
        "{PRELUDE}{}",
        concat!("\\expandafter\\def\\csname built\\endcsname{D}\n", "\\csname built\\endcsname\n",)
    ));
    assert_holds(&backward(&analysis, &["\\built"]), &["\\built@1", "\\built@2"], &[]);
}

// --- criteria that name nothing ----------------------------------------

#[test]
fn a_name_that_is_nowhere_slices_to_nothing() {
    let analysis = analyze("\\def\\foo{A}\n\\foo\n");
    assert!(slice_at(&analysis, &["\\nowhere"], None, Direction::Backward).is_empty());
    assert!(slice_at(&analysis, &["\\nowhere"], None, Direction::Forward).is_empty());
}

#[test]
fn a_position_past_the_end_of_the_file_slices_to_nothing() {
    let analysis = analyze(&format!("{PRELUDE}\\def\\foo{{A}}\n\\foo\n"));
    assert!(slice_at(&analysis, &[], Some(At::here(999, 1)), Direction::Backward).is_empty());
    // A column past the end of a line that does hold something still names it.
    assert_holds(&at(&analysis, 2, 999), &["\\foo@1", "\\foo@2"], &[]);
}

// --- what a column means -----------------------------------------------

#[test]
fn a_column_picks_the_construct_that_starts_at_or_before_it() {
    let analysis = analyze(&format!("{PRELUDE}\\def\\a{{A}}\n\\def\\b{{B}}\n\\a\\b\n"));
    assert_holds(&at(&analysis, 3, 1), &["\\a@1"], &["\\b@2"]);
    assert_holds(&at(&analysis, 3, 3), &["\\b@2"], &["\\a@1"]);
}

#[test]
fn a_column_inside_an_argument_names_the_call_that_owns_it() {
    // A token in an unexpanded body is no program point: column 8 belongs to the
    // definition at column 1, which already reads what its body names.
    let analysis = analyze(&format!("{PRELUDE}\\def\\a{{A}}\n\\def\\b{{\\a}}\n"));
    assert_holds(&at(&analysis, 2, 8), &["\\b@2", "\\a@1"], &[]);
}

#[test]
fn a_column_before_everything_on_the_line_names_the_first_construct() {
    // The opening brace is no vertex: the position names the definition after it.
    let analysis = analyze(&format!("{PRELUDE}\\def\\g{{outer}}\n{{\\def\\g{{inner}}}}\n"));
    assert_holds(&at(&analysis, 2, 1), &["\\g@2"], &[]);
}

#[test]
fn a_position_can_name_a_file_the_run_read() {
    let directory = scratch("input-position");
    std::fs::write(directory.join("part.tex"), "\\def\\shared{S}\n\\def\\other{O}\n").unwrap();
    let main = directory.join("main.tex");
    // The prelude's catcodes reach part.tex too.
    let source = format!("{PRELUDE}\\input{{part}}\n\\shared\n");
    std::fs::write(&main, &source).unwrap();
    let cfg = Config { load: Load { inputs: true, ..Default::default() }, ..bare() };
    let analysis = Machine::analyze(&source, Some(&main), &cfg);
    let place = At { file: Some("part.tex".into()), line: 2, col: 1, end: None };
    let found = marks(&slice_at(&analysis, &[], Some(place), Direction::Backward));
    assert_holds(&found, &["\\other@2"], &["\\shared@1"]);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn a_position_in_a_file_the_run_never_read_names_nothing() {
    let analysis = analyze("\\def\\foo{A}\n\\foo\n");
    let place = At { file: Some("nowhere.tex".into()), line: 1, col: 1, end: None };
    assert!(slice_at(&analysis, &[], Some(place), Direction::Backward).is_empty());
}

#[test]
fn a_position_parses_with_and_without_a_file() {
    assert_eq!(satex::cli::parse_place("3:7"), Ok(At::here(3, 7)));
    assert_eq!(
        satex::cli::parse_place("part.tex:3:7"),
        Ok(At { file: Some("part.tex".into()), line: 3, col: 7, end: None })
    );
    assert_eq!(
        satex::cli::parse_place("/a/b/part.tex:3:7"),
        Ok(At { file: Some("/a/b/part.tex".into()), line: 3, col: 7, end: None })
    );
    assert_eq!(
        satex::cli::parse_place("part-a.tex:45:1-48"),
        Ok(At { file: Some("part-a.tex".into()), line: 45, col: 1, end: Some((48, u32::MAX)) })
    );
    assert_eq!(satex::cli::parse_place("4:2-5:3").map(|at| at.end), Ok(Some((5, 3))));
    // a bare line is its first column (`slice --at 40`)
    assert_eq!(satex::cli::parse_place("3"), Ok(At::here(3, 1)));
    assert!(satex::cli::parse_place("part.tex:x:7").is_err());
}

#[test]
fn a_forward_slice_from_a_position_reaches_the_uses() {
    let analysis = analyze(&format!("{PRELUDE}\\def\\helper{{H}}\n\\def\\caller{{\\helper}}\n\\caller\n"));
    // The prelude shares line 1: the position is the column after it (tex.web § 232's catcodes stay off line 1).
    let forward = marks(&slice_at(&analysis, &[], Some(At::here(1, PRELUDE.len() as u32 + 1)), Direction::Forward));
    assert_holds(&forward, &["\\helper@1", "\\caller@2", "\\caller@3"], &[]);
}

#[test]
fn a_name_and_a_position_are_sliced_together() {
    let analysis = analyze(&format!("{PRELUDE}\\def\\a{{A}}\n\\def\\b{{B}}\n\\a\n\\b\n"));
    let found = marks(&slice_at(&analysis, &["\\a"], Some(At::here(4, 1)), Direction::Backward));
    assert_holds(&found, &["\\a@1", "\\a@3", "\\b@2", "\\b@4"], &[]);
}

// --- reconstruction ----------------------------------------------------

/// Brace depth over a text: `\x` escapes the next character, `%` ends the line.
/// A reconstruction that ends at zero and never goes below is group-balanced.
fn brace_balance(text: &str) -> i32 {
    let mut depth = 0;
    for line in text.lines() {
        let mut chars = line.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    chars.next();
                }
                '%' => break,
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
            assert!(depth >= 0, "a closing brace with nothing open in {text:?}");
        }
    }
    depth
}

fn reconstruction(analysis: &Analysis, source: &str, names: &[&str], at: Option<At>) -> String {
    let records = slice_at(analysis, names, at, Direction::Backward);
    query::reconstruct(analysis, &records, source)
}

#[test]
fn a_reconstruction_keeps_a_multi_line_definition_whole() {
    let source = "\\newcommand{\\multi}{%\n  one\n  two\n}\n\\multi\n";
    let analysis = analyze_kernel(source);
    let text = reconstruction(&analysis, source, &["\\multi"], None);
    assert_eq!(brace_balance(&text), 0, "unbalanced reconstruction:\n{text}");
    for line in ["\\newcommand{\\multi}{%", "  one", "  two", "}"] {
        assert!(text.contains(line), "{line:?} is missing from\n{text}");
    }
}

#[test]
fn a_reconstruction_is_balanced_for_every_shape_of_definition() {
    let cases: &[(&str, &str, &str)] = &[
        ("one line", "\\def\\a{A}\n\\a\n", "\\a"),
        ("nested braces", "\\def\\a{{A}{B}}\n\\a\n", "\\a"),
        ("body over lines", "\\newcommand{\\a}{%\n  {A}\n  {B}\n}\n\\a\n", "\\a"),
        ("argument over lines", "\\newenvironment{env}\n  {before}\n  {after}\n\\begin{env}x\\end{env}\n", "env"),
        ("group over lines", "\\def\\a{A}\n{%\n  \\def\\a{B}\n}\n\\a\n", "\\a"),
        ("escaped braces", "\\def\\a{\\{A\\}}\n\\a\n", "\\a"),
    ];
    for (what, source, name) in cases {
        let analysis = analyze(source);
        let text = reconstruction(&analysis, source, &[name], None);
        assert_eq!(brace_balance(&text), 0, "{what}: unbalanced\n{text}");
    }
}

#[test]
fn a_reconstruction_gives_the_name_the_same_meaning() {
    let cases: &[(&str, &str)] = &[
        ("\\def\\foo{first}\n\\def\\foo{second}\n\\foo\n", "foo"),
        ("\\newcommand{\\foo}{first}\n\\renewcommand{\\foo}{second}\n\\foo\n", "foo"),
        ("\\def\\base{B}\n\\let\\alias\\base\n\\alias\n", "alias"),
        ("\\def\\g{outer}\n{\\def\\g{inner}}\n\\g\n", "g"),
        ("\\newcommand{\\multi}{%\n  one\n  two\n}\n\\multi\n", "multi"),
        ("\\def\\inner{I}\n\\def\\outer{\\inner}\n\\outer\n", "outer"),
    ];
    for (source, name) in cases {
        let analysis = analyze_kernel(source);
        let text = reconstruction(&analysis, source, &[&format!("\\{name}")], None);
        let again = analyze_kernel(&text);
        assert_eq!(
            meaning(&analysis, name),
            meaning(&again, name),
            "the reconstruction changes what \\{name} means:\n{text}"
        );
    }
}

/// What `satex query explain` says the name finally means: its body and call shape.
fn meaning(analysis: &Analysis, name: &str) -> (String, String) {
    let record = query::explain(analysis, &[name.to_string()], false)
        .unwrap_or_else(|e| panic!("\\{name} did not explain: {e}"))
        .0
        .into_iter()
        .next_back()
        .unwrap_or_else(|| panic!("\\{name} did not explain"));
    let field = |key: &str| record.get(key).and_then(serde_json::Value::as_str).unwrap_or_default().to_string();
    (field("body"), field("effective"))
}

#[test]
fn a_reconstruction_puts_an_input_file_before_the_lines_that_use_it() {
    let directory = scratch("input-order");
    std::fs::write(directory.join("part.tex"), "\\def\\shared{S}\n").unwrap();
    let main = directory.join("main.tex");
    // The prelude's catcodes reach part.tex too.
    let source = format!("{PRELUDE}\\input{{part}}\n\\shared\n");
    std::fs::write(&main, &source).unwrap();
    let cfg = Config { load: Load { inputs: true, ..Default::default() }, ..bare() };
    let analysis = Machine::analyze(&source, Some(&main), &cfg);
    let records = slice_at(&analysis, &["\\shared"], None, Direction::Backward);
    let text = query::reconstruct(&analysis, &records, &source);
    // A file kept whole is read by its own `\input` line.
    let definition = (text.find("\\def\\shared").or_else(|| text.find("\\input{part}")))
        .unwrap_or_else(|| panic!("the definition is kept:\n{text}"));
    let use_site = text.find("\n\\shared").expect("the use is kept");
    assert!(definition < use_site, "the definition has to come first:\n{text}");
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn a_slice_reaches_into_an_input_file() {
    let directory = scratch("input-reach");
    std::fs::write(directory.join("part.tex"), "\\def\\shared{S}\n").unwrap();
    let main = directory.join("main.tex");
    // The prelude's catcodes reach part.tex too.
    let source = format!("{PRELUDE}\\input{{part}}\n\\shared\n");
    std::fs::write(&main, &source).unwrap();
    let cfg = Config { load: Load { inputs: true, ..Default::default() }, ..bare() };
    let analysis = Machine::analyze(&source, Some(&main), &cfg);
    let found = at(&analysis, 2, 1);
    assert_holds(&found, &["\\shared@1", "\\shared@2"], &[]);
    let _ = std::fs::remove_dir_all(&directory);
}

/// A slice is a document of its own: it keeps `\begin{document}` and leaves the `.aux` to its build.
/// `\begin{document}` once was taken for an `\input` of the `.aux`, so nothing compiled. The search
/// also met each vertex once per rising bound, and did not end within a minute here.
#[test]
fn a_slice_of_a_built_document_keeps_its_begin_document() {
    if !installed() {
        return;
    }
    let directory = scratch("built");
    let main = directory.join("main.tex");
    let source = "\\documentclass{article}\n\\usepackage{xcolor}\\usepackage{hyperref}\n\\newcommand\\hi[1]{Hi #1}\n\
        \\begin{document}\n\\section{One}\\label{s}\n\\hi{you} \\ref{s} \\ref{nope}\n\
        \\begin{itemize}\\item a\\end{itemize}\n\\end{document}\n";
    std::fs::write(&main, source).unwrap();
    let analysis = Machine::analyze_build(source, Some(&main), &crate::support::config());
    let records = slice_at(&analysis, &["\\hi"], None, Direction::Backward);
    let text = query::reconstruct(&analysis, &records, source);
    assert!(text.contains("\\begin{document}\n") && text.contains("\\hi{you}"), "{text}");
    assert!(!text.contains("newlabel") && !text.contains("% from"), "{text}");
    let _ = std::fs::remove_dir_all(&directory);
}

// --- the real engine ---------------------------------------------------

fn pdflatex() -> Option<PathBuf> {
    let which = Command::new("kpsewhich").arg("--var-value=SELFAUTOLOC").output().ok()?;
    let directory = PathBuf::from(String::from_utf8(which.stdout).ok()?.trim());
    let binary = directory.join("pdflatex");
    binary.is_file().then_some(binary)
}

/// What pdflatex reports for `\meaning\foo`, taken from the log.
fn engine_meaning(binary: &Path, directory: &Path, name: &str, source: &str) -> String {
    let file = directory.join(format!("{name}.tex"));
    std::fs::write(&file, source).expect("writing the document");
    let output = Command::new(binary)
        .current_dir(directory)
        .args(["-interaction=nonstopmode", "-halt-on-error", "-no-shell-escape"])
        .arg(&file)
        .output()
        .expect("running the engine");
    let log = String::from_utf8_lossy(&output.stdout).replace('\n', "");
    let start = log.find("[SATEX:").unwrap_or_else(|| panic!("no probe in the log of {name}:\n{log}"));
    let rest = &log[start + "[SATEX:".len()..];
    rest[..rest.find(']').expect("a closed probe")].to_string()
}

#[test]
fn pdflatex_agrees_that_the_reconstruction_preserves_the_meaning() {
    if !installed() {
        return;
    }
    let Some(binary) = pdflatex() else { return };
    let directory = scratch("engine");
    // The probe goes before `\end{document}` in both documents.
    let body = concat!("\\newcommand{\\foo}{first}\n", "\\renewcommand{\\foo}{%\n", "  second\n", "}\n", "\\foo\n",);
    let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(&source, None, &cfg);
    let records = slice_at(&analysis, &["\\foo"], None, Direction::Backward);
    let text = query::reconstruct(&analysis, &records, &source);
    assert_eq!(brace_balance(&text), 0, "unbalanced reconstruction:\n{text}");
    let probe = "\\message{[SATEX:\\meaning\\foo]}\n\\end{document}";
    let wrap = |document: &str| document.replacen("\\end{document}", probe, 1);
    let original = engine_meaning(&binary, &directory, "original", &wrap(&source));
    let sliced = engine_meaning(&binary, &directory, "sliced", &wrap(&text));
    assert_eq!(original, sliced, "the reconstruction changes \\foo:\n{text}");
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn a_macro_from_a_package_is_sliced_back_to_the_package() {
    if !installed() {
        return;
    }
    let directory = scratch("package");
    std::fs::write(directory.join("slicepkg.sty"), "\\ProvidesPackage{slicepkg}\n\\newcommand{\\frompackage}{P}\n")
        .unwrap();
    let main = directory.join("main.tex");
    let source = concat!(
        "\\documentclass{article}\n",
        "\\usepackage{slicepkg}\n",
        "\\begin{document}\n",
        "\\frompackage\n",
        "\\end{document}\n",
    );
    std::fs::write(&main, source).unwrap();
    let cfg = crate::support::discover(&directory);
    let analysis = Machine::analyze(source, Some(&main), &cfg);
    let records = slice_at(&analysis, &["\\frompackage"], None, Direction::Backward);
    assert!(
        records.iter().any(|record| record["path"].as_str().is_some_and(|path| path.ends_with("slicepkg.sty"))
            && record["line"].as_u64() == Some(2)),
        "the package's definition belongs in the slice: {:?}",
        marks(&records)
    );
    let text = query::reconstruct(&analysis, &records, source);
    // A standalone slice carries the package whole, as `filecontents*`.
    let body = text.rsplit("\\end{filecontents*}").next().unwrap_or_default();
    assert!(
        body.contains("\\usepackage{slicepkg}") && !body.contains("\\newcommand{\\frompackage}"),
        "the reconstruction loads the package rather than copying lines out of it:\n{text}"
    );
    let _ = std::fs::remove_dir_all(&directory);
}

/// One file that compiles alone holds what the files inside it read, and no picture's bytes: `filecontents`
/// writes text, and the call names `example-image` by then.
/// Bug pinned: a picture was copied in as text wherever the document had a letter of its name, and the file a local
/// package reads and the bibliography style were missing.
#[test]
fn a_standalone_slice_holds_every_text_file_and_no_picture() {
    if !installed() {
        return;
    }
    let directory = scratch("alone-files");
    let png: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\x02\x08\x02\0\0\0\xfd\xd4\x9as";
    std::fs::write(directory.join("p.png"), png).unwrap();
    std::fs::write(directory.join("near.sty"), "\\ProvidesPackage{near}\n\\input{deeper}\n").unwrap();
    std::fs::write(directory.join("deeper.tex"), "\\def\\deep{D}\n").unwrap();
    std::fs::write(directory.join("own.bst"), "ENTRY{}{}{}\nREAD\n").unwrap();
    std::fs::write(directory.join("refs.bib"), "@misc{k, title = {T}}\n").unwrap();
    let main = directory.join("main.tex");
    let source = "\\documentclass{article}\n\\usepackage{graphicx,near}\n\\begin{document}\nA \\deep{} \\cite{k}\n\n\\includegraphics{p}\n\\bibliographystyle{own}\\bibliography{refs}\n\\end{document}\n";
    std::fs::write(&main, source).unwrap();
    let analysis = Machine::analyze(source, Some(&main), &crate::support::discover(&directory));
    let records = slice_at(&analysis, &["document"], None, Direction::Backward);
    let text = query::reconstruct(&analysis, &records, source);
    let mut copies: Vec<&str> =
        text.lines().filter_map(|l| l.strip_prefix("\\begin{filecontents*}[overwrite]")).collect();
    copies.sort_unstable();
    assert_eq!(copies, ["{deeper.tex}", "{near.sty}", "{own.bst}", "{refs.bib}"], "{text}");
    assert!(text.contains("{example-image}") && !text.contains("PNG"), "{text}");
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn place_range_start_column_optional() {
    let at = satex::cli::parse_place("45-48").unwrap();
    assert_eq!((at.line, at.col, at.end), (45, 1, Some((48, u32::MAX))));
    let at = satex::cli::parse_place("p.tex:45-48").unwrap();
    assert_eq!((at.file.as_deref(), at.line, at.col), (Some("p.tex"), 45, 1));
}

/// What a kept call reads in its body is part of the slice: `\maketitle` needs `\title`. Bug: the line was dropped.
#[test]
fn a_reconstruction_keeps_what_a_kept_call_reads() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\def\\x{1}\n\n\\title{T}\n\\begin{document}\n\\maketitle\n\
                  \\section{M}\\label{sec:m}\n\\end{document}\n";
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(source, None, &cfg);
    let text = reconstruction(&analysis, source, &["sec:m"], None);
    assert!(text.contains("\\title{T}"), "{text}");
}

/// The stand-in of a picture is sized after the file the run found, here on `\graphicspath`.
#[test]
fn a_standalone_slice_sizes_the_picture_the_run_found() {
    if !installed() {
        return;
    }
    let directory = scratch("alone-graphicspath");
    let png: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x02\0\0\0\x02\x08\x02\0\0\0\xfd\xd4\x9as";
    std::fs::create_dir_all(directory.join("img")).unwrap();
    std::fs::write(directory.join("img/p.png"), png).unwrap();
    let main = directory.join("main.tex");
    let source = "\\documentclass{article}\n\\usepackage{graphicx}\n\\graphicspath{{img/}}\n\
                  \\begin{document}\n\\includegraphics{p}\n\\end{document}\n";
    std::fs::write(&main, source).unwrap();
    let analysis = Machine::analyze(source, Some(&main), &crate::support::discover(&directory));
    let records = slice_at(&analysis, &["document"], None, Direction::Backward);
    let text = query::reconstruct(&analysis, &records, source);
    assert!(text.contains("{example-image}") && text.contains("bb=0 0"), "{text}");
    let _ = std::fs::remove_dir_all(&directory);
}
