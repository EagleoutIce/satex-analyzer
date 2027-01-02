//! `satex slice`: the part of a document a name depends on, or that depends on it.

use crate::support::{PRELUDE, analyze_kernel};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::support::bare;
use crate::support::installed;
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, Load, Texmf};
use satex::queries::query::{self, At, Direction, Record};

fn analyze(source: &str) -> Analysis {
    Machine::analyze(source, None, &bare())
}

// A hidden prelude would offset the spans, so tests carry `PRELUDE` on line 1 of their own literal.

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

#[test]
fn a_slice_point_takes_the_definition_in_force_and_not_the_last_one() {
    // `\def` neither tests nor keeps the meaning it overwrites, so line 1 cannot reach line 3.
    let analysis = analyze(&format!("{PRELUDE}\\def\\foo{{first}}\n\\def\\foo{{second}}\n\\foo\n"));
    assert_holds(&at(&analysis, 3, 1), &["\\foo@2"], &["\\foo@1"]);
    assert_holds(&backward(&analysis, &["\\foo"]), &["\\foo@1", "\\foo@2"], &[]);
}

#[test]
fn a_redefinition_reads_the_definition_it_replaces() {
    // `\renewcommand` errors unless the name exists, so the earlier definition is a dependency.
    let analysis = analyze_kernel("\\newcommand{\\foo}{first}\n\\renewcommand{\\foo}{second}\n\\foo\n");
    assert_holds(&at(&analysis, 3, 1), &["\\foo@1", "\\foo@2"], &[]);
}

#[test]
fn a_provision_that_does_nothing_is_not_in_the_slice() {
    // `\provide@command` defines a scratch name when the name is taken, so line 2 decides the use on line 3.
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
        // Bodies typeset nothing: preamble text would run `\everypar`, whose `Missing \begin{document}` error reads
        // every definition.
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
    // tex.web § 269: `\begingroup` opens a group as a brace does.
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
    let analysis = analyze(&format!("{PRELUDE}\\def\\m{{a}}\n\\ifnum\\pdfuniformdeviate2=0 \\def\\m{{b}}\\fi\n\\m\n"));
    assert_holds(&at(&analysis, 3, 1), &["\\m@1", "\\m@2", "\\ifnum@2"], &[]);
}

#[test]
fn a_counter_slice_holds_every_assignment_to_it() {
    // `\addtocounter` reads the value and `\setcounter` the declaration.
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

#[test]
fn an_environment_slice_holds_both_halves_of_it() {
    let analysis = analyze_kernel("\\newenvironment{note}{A}{B}\n\\begin{note}\nx\n\\end{note}\n");
    assert_holds(&backward(&analysis, &["note"]), &["\\note@1", "\\endnote@1"], &[]);
}

#[test]
fn an_expl3_name_with_colons_can_be_sliced() {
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
    // `~` names the active character, which is kept apart from the control symbol `\~` (tex.web § 222).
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
    assert_holds(&at(&analysis, 2, 999), &["\\foo@1", "\\foo@2"], &[]);
}

#[test]
fn a_column_picks_the_construct_that_starts_at_or_before_it() {
    let analysis = analyze(&format!("{PRELUDE}\\def\\a{{A}}\n\\def\\b{{B}}\n\\a\\b\n"));
    assert_holds(&at(&analysis, 3, 1), &["\\a@1"], &["\\b@2"]);
    assert_holds(&at(&analysis, 3, 3), &["\\b@2"], &["\\a@1"]);
}

#[test]
fn a_column_inside_an_argument_names_the_call_that_owns_it() {
    // A token in an unexpanded body is no program point, so column 8 belongs to the definition at column 1.
    let analysis = analyze(&format!("{PRELUDE}\\def\\a{{A}}\n\\def\\b{{\\a}}\n"));
    assert_holds(&at(&analysis, 2, 8), &["\\b@2", "\\a@1"], &[]);
}

#[test]
fn a_column_before_everything_on_the_line_names_the_first_construct() {
    let analysis = analyze(&format!("{PRELUDE}\\def\\g{{outer}}\n{{\\def\\g{{inner}}}}\n"));
    assert_holds(&at(&analysis, 2, 1), &["\\g@2"], &[]);
}

#[test]
fn a_position_can_name_a_file_the_run_read() {
    let directory = scratch("input-position");
    std::fs::write(directory.join("part.tex"), "\\def\\shared{S}\n\\def\\other{O}\n").unwrap();
    let main = directory.join("main.tex");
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
    assert_eq!(satex::cli::parse_place("3"), Ok(At::here(3, 1)));
    assert!(satex::cli::parse_place("part.tex:x:7").is_err());
}

#[test]
fn a_forward_slice_from_a_position_reaches_the_uses() {
    let analysis = analyze(&format!("{PRELUDE}\\def\\helper{{H}}\n\\def\\caller{{\\helper}}\n\\caller\n"));
    // The prelude shares line 1, so the position is the column after it.
    let forward = marks(&slice_at(&analysis, &[], Some(At::here(1, PRELUDE.len() as u32 + 1)), Direction::Forward));
    assert_holds(&forward, &["\\helper@1", "\\caller@2", "\\caller@3"], &[]);
}

#[test]
fn a_name_and_a_position_are_sliced_together() {
    let analysis = analyze(&format!("{PRELUDE}\\def\\a{{A}}\n\\def\\b{{B}}\n\\a\n\\b\n"));
    let found = marks(&slice_at(&analysis, &["\\a"], Some(At::here(4, 1)), Direction::Backward));
    assert_holds(&found, &["\\a@1", "\\a@3", "\\b@2", "\\b@4"], &[]);
}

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
    let source = format!("{PRELUDE}\\input{{part}}\n\\shared\n");
    std::fs::write(&main, &source).unwrap();
    let cfg = Config { load: Load { inputs: true, ..Default::default() }, ..bare() };
    let analysis = Machine::analyze(&source, Some(&main), &cfg);
    let records = slice_at(&analysis, &["\\shared"], None, Direction::Backward);
    let text = query::reconstruct(&analysis, &records, &source);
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
    let source = format!("{PRELUDE}\\input{{part}}\n\\shared\n");
    std::fs::write(&main, &source).unwrap();
    let cfg = Config { load: Load { inputs: true, ..Default::default() }, ..bare() };
    let analysis = Machine::analyze(&source, Some(&main), &cfg);
    let found = at(&analysis, 2, 1);
    assert_holds(&found, &["\\shared@1", "\\shared@2"], &[]);
    let _ = std::fs::remove_dir_all(&directory);
}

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

fn pdflatex() -> Option<PathBuf> {
    let which = Command::new("kpsewhich").arg("--var-value=SELFAUTOLOC").output().ok()?;
    let directory = PathBuf::from(String::from_utf8(which.stdout).ok()?.trim());
    let binary = directory.join("pdflatex");
    binary.is_file().then_some(binary)
}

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
    let body = text.rsplit("\\end{filecontents*}").next().unwrap_or_default();
    assert!(
        body.contains("\\usepackage{slicepkg}") && !body.contains("\\newcommand{\\frompackage}"),
        "the reconstruction loads the package rather than copying lines out of it:\n{text}"
    );
    let _ = std::fs::remove_dir_all(&directory);
}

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

#[test]
fn a_preamble_macros_text_pulls_in_no_paragraph_after_the_one_asked_for() {
    let source = "\\documentclass{article}\n\\newcommand\\eins{A}\n\\newcommand\\zwei{B}\n\\begin{document}\n\
                  Hier steht \\eins.\n\nHier steht \\zwei.\n\nEin ganz anderer Absatz.\n\n\\eins\n\\end{document}\n";
    let analysis = analyze_kernel(source);
    let text = reconstruction(&analysis, source, &[], Some(At { line: 5, col: 12, end: None, file: None }));
    assert!(text.contains("Hier steht \\eins."), "{text}");
    assert!(!text.contains("zwei") && !text.contains("anderer"), "{text}");
}

#[test]
fn two_kept_paragraphs_stay_two() {
    let source =
        "\\documentclass{article}\n\\begin{document}\nVorher.\\def\\x{A}\n\nHier steht \\x.\n\\end{document}\n";
    let analysis = analyze_kernel(source);
    let text = reconstruction(&analysis, source, &[], Some(At { line: 5, col: 12, end: None, file: None }));
    assert!(text.contains("Vorher.\\def\\x{A}\n\nHier steht \\x."), "{text}");
}

#[test]
fn a_call_that_writes_a_paragraphs_first_line_stays_in_it() {
    let source = "\\documentclass{article}\n\\newcommand\\eins{A}\n\\begin{document}\n\
                  \\eins\ndann der Rest.\n\\end{document}\n";
    if !installed() {
        return;
    }
    let directory = scratch("first-line-of-a-paragraph");
    let main = directory.join("main.tex");
    std::fs::write(&main, source).unwrap();
    let analysis = Machine::analyze(source, Some(&main), &crate::support::discover(&directory));
    let text = reconstruction(&analysis, source, &[], Some(At { line: 5, col: 1, end: None, file: None }));
    assert!(text.contains("\\eins\ndann der Rest."), "{text}");
}

/// A file read two deep whose text the run itself wrote: no kept line can show it, so a slice that waits for one never ends.
#[test]
fn a_slice_ends_where_a_read_file_writes_what_it_reads() {
    if !installed() {
        return;
    }
    let dir = scratch("written-two-deep");
    let source = "\\documentclass{article}\n\\begin{document}\nx \\input{b}\n\\end{document}\n";
    let written = "\\immediate\\openout3=out.tmp \\immediate\\write3{Hallo}\\immediate\\closeout3 \\input{out.tmp}\n";
    for (name, text) in [("main.tex", source), ("b.tex", "\\input{a}\n"), ("a.tex", written)] {
        std::fs::write(dir.join(name), text).expect("a file");
    }
    let cfg = Config { load: Load { classes: true, inputs: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(source, Some(&dir.join("main.tex")), &cfg);
    let text = reconstruction(&analysis, source, &[], Some(At { line: 3, col: 1, end: None, file: None }));
    assert!(text.contains("\\input{b}") || text.contains("\\openout3"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn sliced_document(body: &str, name: &str) -> Option<String> {
    if !installed() {
        return None;
    }
    let source = format!(
        "\\documentclass{{article}}\n\\newcommand\\eins{{A}}\n\\newcommand\\zwei{{B}}\n{body}\n\\end{{document}}\n"
    );
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(&source, None, &cfg);
    Some(reconstruction(&analysis, &source, &[name], None))
}

#[test]
fn a_slice_of_a_document_leaves_out_what_the_name_does_not_need() {
    let Some(text) = sliced_document("\\begin{document}\nNur Text.\n\n\\zwei\n\n\\eins", "\\eins") else { return };
    let wanted = "\\documentclass{article}\n\\newcommand\\eins{A}\n\\begin{document}\n\\eins\n\\end{document}\n";
    assert_eq!(text, wanted);
}

#[test]
fn a_slice_of_a_document_keeps_the_call_that_set_what_the_name_reads() {
    let body = "\\newcommand\\drei{A\\x}\n\\newcommand\\setze[1]{\\gdef\\x{#1}}\n\\begin{document}\n\\zwei\n\n\
                \\setze{neu}\n\n\\drei";
    let Some(text) = sliced_document(body, "\\drei") else { return };
    assert!(text.contains("\\setze{neu}") && text.contains("\\gdef\\x"), "{text}");
    assert!(!text.contains("zwei"), "{text}");
}

#[test]
fn a_slice_of_a_document_keeps_who_set_the_text_before_each_paragraph() {
    let body = "\\newcommand\\merke[1]{\\everypar{#1}}\n\\begin{document}\n\\zwei\n\n\\merke{z}\n\n\\eins b";
    let Some(text) = sliced_document(body, "\\eins") else { return };
    assert!(text.contains("\\merke{z}"), "{text}");
}

/// What `\begin{document}` and the `.aux` file read is no use of a macro.
#[test]
fn a_forward_slice_from_a_macro_of_the_document_names_its_uses_only() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\newcommand\\eins{A}\n\\newcommand\\zwei{B}\n\\begin{document}\n\
                  \\eins\n\n\\zwei\n\\end{document}\n";
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(source, None, &cfg);
    let found = marks(&slice_at(&analysis, &["\\eins"], None, Direction::Forward));
    assert_eq!(found, ["\\eins@2", "\\eins@5", "\\newcommand@2"]);
}
