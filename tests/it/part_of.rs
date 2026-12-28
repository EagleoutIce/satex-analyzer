use std::collections::BTreeMap;

use crate::support::{analyze_latex, installed};
use satex::analysis::machine::Machine;
use satex::queries::query::{self, Filter, Record};

fn rows(code: &str, filter: &str) -> Vec<Record> {
    let analysis = analyze_latex(code);
    let rows = query::run(&analysis, query::Query::Definitions, &Filter::parse(filter).unwrap());
    rows.into_iter().filter(|r| r["origin"] == "document").collect()
}

fn owners(code: &str) -> BTreeMap<String, String> {
    let text = |r: &Record, field: &str| r[field].as_str().unwrap_or_default().to_string();
    rows(code, "tag!=none").iter().map(|r| (text(r, "name"), text(r, "part_of"))).collect()
}

#[track_caller]
fn one_call(code: &str, main: &str, parts: &[&str]) {
    if !installed() {
        return;
    }
    let found = owners(code);
    assert_eq!(found.get(main).map(String::as_str), Some(""), "{found:?}");
    for part in parts {
        assert_eq!(found.get(*part).map(String::as_str), Some(main), "{part}: {found:?}");
    }
    let kept: Vec<_> = rows(code, "part_of=''").iter().map(|r| r["name"].as_str().unwrap().to_string()).collect();
    assert!(kept.iter().any(|n| n == main), "{kept:?}");
    assert!(!kept.iter().any(|n| parts.contains(&n.as_str())), "{kept:?}");
    assert_eq!(kept.len(), found.values().filter(|owner| owner.is_empty()).count(), "{found:?}");
}

#[track_caller]
fn all_main(code: &str, names: &[&str]) {
    if !installed() {
        return;
    }
    let found = owners(code);
    for name in names {
        assert_eq!(found.get(*name).map(String::as_str), Some(""), "{name}: {found:?}");
    }
}

#[test]
fn a_newif_has_two_setters() {
    one_call(r"\newif\ifdraft", r"\ifdraft", &[r"\drafttrue", r"\draftfalse"]);
}

#[test]
fn a_counter_is_its_shortest_new_name() {
    one_call(r"\newcounter{x}", r"\c@x", &[r"\thex", r"\p@x", r"\cl@x"]);
}

#[test]
fn a_counter_within_another_owns_the_reset_list_too() {
    one_call(r"\documentclass{article}\newcounter{step}[section]", r"\c@step", &[r"\thestep", r"\cl@section"]);
}

#[test]
fn an_environment_owns_its_end() {
    one_call(r"\newenvironment{boxed}{a}{b}", r"\boxed", &[r"\endboxed"]);
}

#[test]
fn a_theorem_is_its_environment() {
    one_call(
        // `\newtheorem` looks past its last argument for `[`: at the end of the file that is TeX's stop.
        r"\documentclass{article}\newtheorem{lemma}{Lemma}\relax",
        r"\lemma",
        &[r"\endlemma", r"\c@lemma", r"\thelemma"],
    );
}

#[test]
fn a_document_command_owns_its_code() {
    one_call(r"\NewDocumentCommand\foo{m}{#1}", r"\foo", &[r"\foo code"]);
}

#[test]
fn a_document_environment_owns_its_code() {
    one_call(r"\NewDocumentEnvironment{envv}{m}{#1}{}", r"\envv", &[r"\endenvv", r"\environment envv code"]);
}

#[test]
fn a_robust_command_owns_its_inner_name() {
    one_call(r"\DeclareRobustCommand\bar{b}", r"\bar", &[r"\bar "]);
}

#[test]
fn an_optional_argument_owns_its_inner_name() {
    one_call(r"\newcommand\opt[2][d]{#1#2}", r"\opt", &[r"\\opt"]);
}

#[test]
fn a_conditional_of_expl3_is_one_of_its_variants() {
    one_call(
        r"\ExplSyntaxOn\prg_new_conditional:Npnn \my_if:n #1 {p,T,F,TF} {\prg_return_true:}\ExplSyntaxOff",
        r"\my_if:nT",
        &[r"\my_if_p:n", r"\my_if:nF", r"\my_if:nTF"],
    );
}

#[test]
fn an_expl3_function_and_variable_are_main() {
    all_main(
        r"\ExplSyntaxOn\tl_new:N\l_my_tl\int_new:N\l_my_int\cs_new:Npn\my_fn:n#1{#1}\ExplSyntaxOff",
        &[r"\l_my_tl", r"\l_my_int", r"\my_fn:n"],
    );
}

#[test]
fn a_macro_of_the_document_that_defines_two_names_from_text() {
    one_call(
        r"\def\two#1{\expandafter\def\csname #1a\endcsname{}\expandafter\def\csname #1b\endcsname{}}\two{zz}",
        r"\zza",
        &[r"\zzb"],
    );
}

#[test]
fn every_name_the_call_wrote_is_main() {
    all_main(r"\def\pair#1#2{\def#1{}\def#2{}}\pair\aa\bb", &[r"\pair", r"\aa", r"\bb"]);
}

#[test]
fn a_body_without_arguments_has_no_parts() {
    all_main(r"\def\setup{\def\mya{}\def\myb{}}\setup", &[r"\setup", r"\mya", r"\myb"]);
}

#[test]
fn a_definition_in_a_definition_is_main() {
    all_main(r"\newcommand\outerc{\newcommand\innerc{}}\outerc", &[r"\outerc", r"\innerc"]);
}

#[test]
fn definitions_written_into_an_argument_are_main() {
    all_main(r"\makeatletter\@firstofone{\def\mya{}\def\myb{}}\makeatother", &[r"\mya", r"\myb"]);
}

/// `\advance\n1` reads on past the `\expandafter`, so the name is made with the count before it.
#[test]
fn a_loop_that_writes_no_name_has_no_parts() {
    all_main(
        r"\newcount\n\loop\advance\n1\expandafter\def\csname v\romannumeral\n\endcsname{}\ifnum\n<3 \repeat",
        &[r"\v", r"\vi", r"\vii"],
    );
}

#[test]
fn calls_one_after_another_stay_apart() {
    all_main(r"\def\l#1{\expandafter\def\csname x#1\endcsname{}}\l{one}\l{two}", &[r"\xone", r"\xtwo"]);
}

#[test]
fn let_and_plain_defs_are_main() {
    all_main(r"\let\cc\relax\def\dd{}\edef\ee{x}\newdimen\dmn", &[r"\cc", r"\dd", r"\ee", r"\dmn"]);
}

#[test]
fn a_renewed_command_is_main() {
    all_main(r"\newcommand\z{a}\renewcommand\z{b}", &[r"\z"]);
}

#[test]
fn a_package_makes_its_parts_as_the_document_does() {
    if !installed() {
        return;
    }
    let directory =
        crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-part-of-{}", std::process::id())));
    std::fs::write(directory.join("flags.sty"), "\\newif\\ifflag\n\\newcounter{step}\n").unwrap();
    let document = "\\documentclass{article}\\usepackage{flags}\\begin{document}x\\end{document}";
    let main = directory.join("main.tex");
    std::fs::write(&main, document).unwrap();
    let analysis = Machine::analyze(document, Some(&main), &crate::support::config());
    let rows = query::run(&analysis, query::Query::Definitions, &Filter::parse("package=flags").unwrap());
    let owner = |name: &str| {
        let row = rows.iter().find(|r| r["name"] == name).unwrap_or_else(|| panic!("{name}: {rows:?}"));
        row["part_of"].as_str().unwrap_or_default().to_string()
    };
    assert_eq!(owner("\\ifflag"), "");
    assert_eq!(owner("\\flagtrue"), "\\ifflag");
    assert_eq!(owner("\\flagfalse"), "\\ifflag");
    assert_eq!(owner("\\c@step"), "");
    assert_eq!(owner("\\thestep"), "\\c@step");
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn an_alias_without_a_body_says_what_it_means() {
    if !installed() {
        return;
    }
    let code = "\\let\\stop\\relax\n\\let\\nothing\\undefinedthing\n\\let\\letter=a\n\\let\\later\\relax\n\\let\\later\\hbox\n\\def\\body{x}\\let\\copy\\body\n";
    let found: Vec<(String, Option<String>)> = rows(code, "tag=alias")
        .iter()
        .map(|r| (r["name"].as_str().unwrap().to_string(), r["means"].as_str().map(str::to_string)))
        .collect();
    let expected = [
        ("\\stop", Some("\\relax")),
        ("\\nothing", Some("undefined")),
        ("\\letter", Some("a")),
        ("\\later", None),
        ("\\later", Some("\\hbox")),
        ("\\copy", None),
    ];
    assert_eq!(found, expected.map(|(name, means)| (name.to_string(), means.map(str::to_string))));
}
