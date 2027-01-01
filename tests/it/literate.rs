use satex::analysis::facts::Code;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::support::{definition, installed};
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, Load};
use satex::project::literate::{Product, unpack};

fn scratch(name: &str) -> PathBuf {
    let directory = crate::support::tmp_root().join("satex-literate-test").join(name);
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("a scratch directory");
    directory
}

fn analyze(directory: &Path, name: &str, source: &str) -> Analysis {
    let file = directory.join(name);
    std::fs::write(&file, source).expect("writing the source");
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    Machine::analyze(source, Some(&file), &cfg)
}

fn occurrences(analysis: &Analysis) -> Vec<satex::queries::query::Record> {
    satex::queries::query::run(
        analysis,
        satex::queries::query::Query::Occurrences,
        &satex::queries::query::Filter::Always,
    )
}

const TWO_GUARDS: &str = r"% \iffalse meta-comment
%<*package>
%    \begin{macrocode}
\def\fromthepackage{1}
%    \end{macrocode}
%</package>
%<*driver>
\documentclass{ltxdoc}
\begin{document}
\DocInput{two.dtx}
\end{document}
%</driver>
% \fi
";

const TWO_INS: &str = "\\input docstrip\n\\generate{\\file{two.sty}{\\from{two.dtx}{package}}}\n\\endbatchfile\n";

fn reading(name: &str) -> Config {
    let base = crate::support::config();
    Config { load: Load { product: name.into(), ..base.load.clone() }, ..base }
}

fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let directory = scratch(name);
    for (file, text) in files {
        std::fs::write(directory.join(file), text).expect("a project file");
    }
    directory
}

fn package_ins(name: &str) -> String {
    format!("\\input docstrip\n\\generate{{\\file{{{name}.sty}}{{\\from{{{name}.dtx}}{{package}}}}}}\n\\endbatchfile\n")
}

#[test]
fn a_product_is_read_as_extracted_and_the_dtx_as_written() {
    if !installed() {
        return;
    }
    let directory = project("two-guards", &[("two.ins", TWO_INS), ("two.dtx", TWO_GUARDS)]);
    let file = directory.join("two.dtx");
    let analysis = Machine::analyze(TWO_GUARDS, Some(&file), &reading("two.sty"));
    let def = definition(&analysis, "fromthepackage").expect("the guarded definition");
    let line = TWO_GUARDS.lines().position(|l| l.contains("\\def\\fromthepackage")).expect("the line") as u32 + 1;
    assert_eq!((def.span.file, def.span.line), (analysis.main_file, line), "the span points into the .dtx");
    assert!(
        !analysis.facts.loads.iter().any(|load| load.name == "ltxdoc"),
        "the driver is guarded `driver`, so the package holds no \\documentclass"
    );
    let documentation = Machine::analyze(TWO_GUARDS, Some(&file), &crate::support::config());
    assert!(
        documentation.facts.loads.iter().any(|load| load.name == "ltxdoc"),
        "`latex two.dtx` reads the driver as written"
    );
    assert_eq!(
        satex::queries::query::identity(&documentation).kind,
        "documented source (.dtx): its documentation, and each file docstrip makes of it"
    );
}

const RIVALS: &str = r"% \iffalse meta-comment
%<*driver>
\documentclass{ltxdoc}
\begin{document}
\DocInput{rivals.dtx}
\end{document}
%</driver>
% \fi
% \section{Code}
%    \begin{macrocode}
%<*alpha>
\ProvidesPackage{alpha}
\newcommand\choice{a}
%</alpha>
%<*beta>
\ProvidesPackage{beta}
\newcommand\choice{b}
%</beta>
%    \end{macrocode}
";

fn lint_dtx(directory: &Path, name: &str, source: &str) -> Vec<satex::queries::query::Record> {
    let file = directory.join(name);
    std::fs::write(&file, source).expect("the source");
    let cfg = crate::support::config();
    satex::linter::lint_products(
        &Machine::analyze(source, Some(&file), &cfg),
        source,
        &satex::queries::query::Filter::Always,
    )
}

fn errors(found: &[satex::queries::query::Record]) -> Vec<String> {
    found.iter().filter(|r| r["severity"] == "error").map(|r| format!("{}: {}", r["code"], r["message"])).collect()
}

fn products(directory: &Path, name: &str, source: &str) -> Vec<String> {
    Machine::products(&directory.join(name), source, &crate::support::config()).into_keys().collect()
}

#[test]
fn products_are_linted_apart_and_the_driver_ends() {
    if !installed() {
        return;
    }
    let ins = "\\input docstrip\n\\generate{\\file{alpha.sty}{\\from{rivals.dtx}{alpha}}\n\
               \\file{beta.sty}{\\from{rivals.dtx}{beta}}}\n\\endbatchfile\n";
    let directory = project("rivals", &[("rivals.ins", ins)]);
    let found = lint_dtx(&directory, "rivals.dtx", RIVALS);
    assert_eq!(errors(&found), Vec::<String>::new());
    assert!(!found.iter().any(|r| r["message"].as_str().is_some_and(|m| m.contains("ends without"))), "{found:?}");
    assert_eq!(products(&directory, "rivals.dtx", RIVALS), ["alpha.sty", "beta.sty"]);
}

#[test]
fn a_product_nothing_reads_is_named_as_unchecked() {
    if !installed() {
        return;
    }
    let ins = "\\input docstrip\n\\generate{\\file{hdr.sty}{\\from{hdr.dtx}{package}}\n\
               \\file{hdr.def}{\\from{hdr.dtx}{def}}\n\\file{hdr.pro}{\\from{hdr.dtx}{header}}}\n\\endbatchfile\n";
    let directory = project("unread-products", &[("hdr.ins", ins)]);
    let dtx = "% \\iffalse meta-comment\n%<*driver>\n\\documentclass{ltxdoc}\n\\begin{document}\\DocInput{hdr.dtx}\
               \\end{document}\n%</driver>\n% \\fi\n%    \\begin{macrocode}\n%<package>\\ProvidesPackage{hdr}\n\
               %<package>\\input{hdr.def}\n%<def>\\def\\hdrdef{}\n%<header>/hdr { } def\n%    \\end{macrocode}\n\
               % \\endinput\n";
    let found = lint_dtx(&directory, "hdr.dtx", dtx);
    let notes: Vec<&str> = found
        .iter()
        .filter_map(|r| r["message"].as_str())
        .filter(|m| m.contains("hdr.pro") || m.contains("hdr.def"))
        .collect();
    assert_eq!(notes.len(), 1, "one note: {found:?}");
    assert!(notes[0].contains("`hdr.pro`") && !notes[0].contains("hdr.def"), "{notes:?}");
}

#[test]
fn a_generated_batch_file_names_the_products() {
    if !installed() {
        return;
    }
    let source = format!(
        "{RIVALS}% \\iffalse\n%<*extract>\n\\def\\pkg#1{{\\file{{#1.sty}}{{\\from{{rivals.dtx}}{{#1}}}}}}\n\
         \\generate{{\\pkg{{alpha}}\\pkg{{beta}}}}\n%</extract>\n% \\fi\n"
    );
    let ins = "\\input docstrip\n\\generate{\\file{rivals.lox}{\\from{rivals.dtx}{extract}}}\n\
               \\batchinput{rivals.lox}\n\\endbatchfile\n";
    let directory = project("generated-batch", &[("rivals.dtx", &source), ("rivals.ins", ins)]);
    assert_eq!(products(&directory, "rivals.dtx", &source), ["alpha.sty", "beta.sty"]);
    assert_eq!(errors(&lint_dtx(&directory, "rivals.dtx", &source)), Vec::<String>::new());
}

#[test]
fn a_dropped_line_is_no_paragraph_end() {
    if !installed() {
        return;
    }
    let source = r"%<*package>
%    \begin{macrocode}
\ProvidesPackage{span}
\def\keep#1{\gdef\kept{#1}}
\keep{a%
%    \end{macrocode}
% Between the two code blocks.
%    \begin{macrocode}
b}
%    \end{macrocode}
%</package>
";
    let directory = project("dropped", &[("span.ins", &package_ins("span")), ("span.dtx", source)]);
    let analysis = Machine::analyze(source, Some(&directory.join("span.dtx")), &reading("span.sty"));
    assert_eq!(crate::support::body(&analysis, "kept"), "ab", "the argument goes on past the dropped lines");
}

#[test]
fn the_documentation_is_not_code() {
    if !installed() {
        return;
    }
    let directory = scratch("documentation");
    let analysis = analyze(
        &directory,
        "prose.dtx",
        r"% \section{What this does}
% \begin{macro}{\real}
% Writing \def\notcode{oops} in the documentation explains the macro
% below; \begin{verbatim}\newcommand\alsonot{}\end{verbatim} does too.
%    \begin{macrocode}
\def\real{1}
%    \end{macrocode}
% \end{macro}
",
    );
    assert!(definition(&analysis, "real").is_some(), "the macrocode line is code");
    for name in ["notcode", "alsonot"] {
        assert!(definition(&analysis, name).is_none(), "\\{name} is prose, not code");
    }
}

#[test]
fn a_percent_inside_the_code_stays_in_the_code() {
    if !installed() {
        return;
    }
    let directory = scratch("percent");
    let analysis = analyze(
        &directory,
        "percent.dtx",
        r"%    \begin{macrocode}
\def\share{50\% of it}% the rest of this line is a comment
\def\after{1}
%    \end{macrocode}
",
    );
    let def = definition(&analysis, "share").expect("the definition");
    let body = def
        .mac
        .as_ref()
        .map(|mac| satex::engine::tex::detokenize(&mac.replacement_text, &analysis.interner))
        .unwrap_or_default();
    assert!(body.contains("\\%"), "the escaped percent is part of the body: {body}");
    assert!(definition(&analysis, "after").is_some(), "the comment ends with its line");
}

#[test]
fn an_ignored_percent_stops_being_a_comment() {
    if !installed() {
        return;
    }
    let cfg = crate::support::config();
    let analysis =
        Machine::analyze("\\catcode`\\%=9 %\\def\\shown{1}\n\\catcode`\\%=14 %\\def\\hidden{2}\n", None, &cfg);
    assert!(definition(&analysis, "shown").is_some(), "an ignored percent is not a comment");
    assert!(definition(&analysis, "hidden").is_none(), "a comment percent still hides its line");
}

#[test]
fn a_batch_file_records_what_it_generates() {
    if !installed() {
        return;
    }
    let directory =
        project("batch", &[("demo.dtx", "%<*package>\n\\def\\a{1}\n%</package>\n%<*extra>\n\\def\\b{2}\n%</extra>\n")]);
    let analysis = analyze(
        &directory,
        "demo.ins",
        r"\input docstrip
\keepsilent
\askforoverwritefalse
\usedir{tex/latex/demo}
\preamble
This file was generated from demo.dtx.
\endpreamble
\generate{\file{demo.sty}{\from{demo.dtx}{package}}
          \file{demo-extra.sty}{\from{demo.dtx}{extra,!package}}}
\endbatchfile
",
    );
    let generated: Vec<_> = occurrences(&analysis).into_iter().filter(|record| record["kind"] == "generate").collect();
    assert_eq!(generated.len(), 2, "one record per file generated: {generated:?}");
    let keys: Vec<_> = generated.iter().map(|record| record["key"].as_str().unwrap_or_default()).collect();
    assert!(keys.contains(&"demo.sty") && keys.contains(&"demo-extra.sty"), "{keys:?}");
    assert_eq!(generated[0]["detail"], "from demo.dtx");
    assert_eq!(satex::queries::query::identity(&analysis).kind, "docstrip installation script (.ins)");
}

#[test]
fn a_batch_file_ends_the_job_itself() {
    if !installed() {
        return;
    }
    let directory = scratch("batch-end");
    let source = "\\ifx\\documentclass\\undefined\n\\message{Use LaTeX}\\expandafter\\end\n\\else\n\\input docstrip\n\\keepsilent\n\\fi\n\\endbatchfile\n";
    let analysis = analyze(&directory, "guarded.ins", source);
    assert_eq!(crate::support::diagnosed(&analysis, "missing-end"), Vec::<String>::new());
}

#[test]
fn a_batch_file_without_its_end_never_ends_the_job() {
    if !installed() {
        return;
    }
    let analysis = analyze(&scratch("batch-cut"), "cut.ins", "\\input docstrip\n\\keepsilent\n");
    let said = crate::support::diagnosed(&analysis, "missing-end");
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("\\endbatchfile"), "{said:?}");
}

#[test]
fn a_batch_file_docstrip_runs_itself_ends_with_docstrip() {
    if !installed() {
        return;
    }
    let source = "\\def\\batchfile{old.ins}\n\\input docstrip\n\\keepsilent\n";
    let analysis = analyze(&scratch("batch-old"), "old.ins", source);
    assert_eq!(crate::support::diagnosed(&analysis, "missing-end"), Vec::<String>::new());
    let late = "\\input docstrip\n\\def\\batchfile{late.ins}\n\\keepsilent\n";
    let analysis = analyze(&scratch("batch-late"), "late.ins", late);
    assert_eq!(crate::support::diagnosed(&analysis, "missing-end").len(), 1);
}

#[test]
fn a_preamble_that_never_ends_is_an_error() {
    if !installed() {
        return;
    }
    let source = "\\input docstrip\n\\preamble\nA line of the preamble.\n";
    let analysis = analyze(&scratch("batch-preamble"), "open.ins", source);
    let raised: Vec<&str> = analysis.facts.raised.iter().map(|e| e.text.as_str()).collect();
    assert!(raised.iter().any(|text| text.contains("File ended while scanning")), "{raised:?}");
}

#[test]
fn a_nested_batch_file_ends_only_itself() {
    if !installed() {
        return;
    }
    let directory = scratch("batch-nested");
    // real docstrip writes nothing from a source it cannot find: both sources are there
    for name in ["inner", "outer"] {
        std::fs::write(directory.join(format!("{name}.dtx")), "%<*package>\n\\def\\x{1}\n%</package>\n")
            .expect("a source");
    }
    let inner = "\\generate{\\file{inner.sty}{\\from{inner.dtx}{package}}}\n\\endbatchfile\n";
    std::fs::write(directory.join("inner.ins"), inner).expect("the inner batch file");
    let outer = "\\input docstrip\n\\batchinput{inner.ins}\n\\generate{\\file{outer.sty}{\\from{outer.dtx}{package}}}\n\\endbatchfile\n";
    let analysis = analyze(&directory, "outer.ins", outer);
    let generated: Vec<String> = (occurrences(&analysis).into_iter())
        .filter(|record| record["kind"] == "generate")
        .filter_map(|record| record["key"].as_str().map(str::to_string))
        .collect();
    assert_eq!(generated, ["inner.sty", "outer.sty"]);
}

fn unpacked(directory: &Path, dtx: &Path, options: &str) -> Option<String> {
    let name = dtx.file_stem()?.to_str()?.to_string();
    std::fs::copy(dtx, directory.join(format!("{name}.dtx"))).ok()?;
    let batch = format!(
        "\\input docstrip\n\\keepsilent\n\\askforoverwritefalse\n\\nopreamble\\nopostamble\n\
         \\generate{{\\file{{{name}.sty}}{{\\from{{{name}.dtx}}{{{options}}}}}}}\n\\endbatchfile\n"
    );
    std::fs::write(directory.join("unpack.ins"), batch).ok()?;
    let status = Command::new("tex").current_dir(directory).arg("unpack.ins").output().ok()?;
    status
        .status
        .success()
        .then_some(())
        .and_then(|()| std::fs::read_to_string(directory.join(format!("{name}.sty"))).ok())
}

fn made(directory: &Path, name: &str) -> std::sync::Arc<Product> {
    let made = unpack(&directory.join("unpack.ins"), None, &crate::support::config());
    made.get(name).unwrap_or_else(|| panic!("{name} is made: {:?}", made.keys().collect::<Vec<_>>())).clone()
}

#[test]
fn the_product_is_what_docstrip_writes() {
    if !installed() || satex::project::paths::which("tex").is_err() {
        return;
    }
    let Ok(found) = Command::new("kpsewhich").arg("array.dtx").output() else { return };
    let dtx = PathBuf::from(String::from_utf8_lossy(&found.stdout).trim().to_string());
    if !dtx.is_file() {
        return;
    }
    let directory = scratch("docstrip");
    let Some(extracted) = unpacked(&directory, &dtx, "package,ncols") else { return };
    std::fs::remove_file(directory.join("array.sty")).expect("the file tex wrote");
    let product = made(&directory, "array.sty");
    assert_eq!(product.text, extracted, "satex writes what docstrip writes");
    let source = std::fs::read_to_string(&dtx).expect("the documented source");
    let lines: Vec<&str> = source.lines().collect();
    for (written, &(file, line, col)) in product.text.lines().zip(&product.origins) {
        assert!(product.sources[file].ends_with("array.dtx"), "{written:?} comes from {:?}", product.sources[file]);
        // An empty line has no first character: only its line is known.
        if written.is_empty() {
            continue;
        }
        let from: String = lines[line as usize - 1].chars().skip(col as usize - 1).collect();
        // docstrip rewrites `@@`, so such a line is no plain copy.
        if from.contains("@@") {
            continue;
        }
        assert_eq!(written, from.trim_end(), "line {line} of the source, from column {col}");
    }
}

#[test]
fn a_documented_source_defines_what_the_package_does() {
    if !installed() || satex::project::paths::which("tex").is_err() {
        return;
    }
    let Ok(found) = Command::new("kpsewhich").arg("array.dtx").output() else { return };
    let dtx = PathBuf::from(String::from_utf8_lossy(&found.stdout).trim().to_string());
    if !dtx.is_file() {
        return;
    }
    let directory = scratch("comparison");
    if unpacked(&directory, &dtx, "package,ncols").is_none() {
        return;
    }
    let cfg = reading("array.sty");
    let source = std::fs::read_to_string(&dtx).expect("the documented source");
    let sty = std::fs::read_to_string(directory.join("array.sty")).expect("what docstrip wrote");
    std::fs::rename(directory.join("array.sty"), directory.join("written.sty")).expect("moving what tex wrote");
    let from_dtx = Machine::analyze(&source, Some(&directory.join("array.dtx")), &cfg);
    std::fs::write(directory.join("array.sty"), &sty).expect("what docstrip wrote");
    let extracted = directory.join("array.sty");
    let from_sty = Machine::analyze(&sty, Some(&extracted), &cfg);

    let names = |analysis: &Analysis, file: &str| -> Vec<String> {
        analysis
            .facts
            .defs
            .iter()
            .filter(|def| analysis.file_name(def.span.file).ends_with(file))
            .map(|def| analysis.interner.name(def.name).to_string())
            .collect()
    };
    let in_dtx = names(&from_dtx, "array.dtx");
    let in_sty = names(&from_sty, "array.sty");
    assert!(!in_sty.is_empty(), "the extracted package defines something");
    for name in &in_sty {
        assert!(in_dtx.contains(name), "\\{name} is defined in the .dtx as well");
    }
    let own: Vec<_> =
        from_dtx.facts.defs.iter().filter(|def| from_dtx.file_name(def.span.file).ends_with("array.dtx")).collect();
    assert!(!own.is_empty(), "the documented source defines something of its own");
    for def in own {
        let name = from_dtx.interner.name(def.name);
        let line = source.lines().nth(def.span.line as usize - 1).unwrap_or_default();
        let written = line.chars().nth(def.span.col as usize - 1).is_some_and(|c| name.contains(c));
        assert!(line.contains(name) || written, "line {} of the .dtx defines \\{name}: {line}", def.span.line);
    }
}

const PRE_DTX: &str = r"% \iffalse meta-comment
%<*package>
%    \begin{macrocode}
\@ifpackagelater{pre}{2023/01/01}{\def\recent{1}}{\def\stale{1}}
%    \end{macrocode}
%</package>
";

const PRE_INS: &str = "\\input docstrip\n\\def\\version{2024/05/05}\n\
    \\def\\head{\\defaultpreamble^^J\\MetaPrefix^^J\\string\\ProvidesPackage{pre}^^J [\\version\\space v1 text]}\n\
    \\usepreamble\\head\n\\generate{\\file{pre.sty}{\\from{pre.dtx}{package}}}\n\\endbatchfile\n";

#[test]
fn the_preamble_of_a_product_is_part_of_it() {
    if !installed() {
        return;
    }
    let directory = project("preamble", &[("pre.ins", PRE_INS), ("pre.dtx", PRE_DTX)]);
    let analysis = Machine::analyze(PRE_DTX, Some(&directory.join("pre.dtx")), &reading("pre.sty"));
    assert!(definition(&analysis, "recent").is_some(), "the preamble's \\ProvidesPackage dates the package");
    assert!(definition(&analysis, "stale").is_none());
    let line = PRE_DTX.lines().position(|l| l.contains("\\def\\recent")).expect("the line") as u32 + 1;
    assert_eq!(definition(&analysis, "recent").map(|d| d.span.line), Some(line), "the code keeps its line in the .dtx");
    let made = Machine::products(&directory.join("pre.dtx"), PRE_DTX, &crate::support::config());
    let product = &made["pre.sty"];
    let at = product.text.lines().position(|l| l.contains("\\ProvidesPackage")).expect("the preamble's line");
    let from = &product.sources[product.origins[at].0];
    assert!(from.ends_with("pre.ins"), "\\ProvidesPackage stands in the batch file: {from:?}");
}

#[test]
fn a_written_preamble_is_comments() {
    if !installed() {
        return;
    }
    let ins = "\\input docstrip\n\\preamble\n\\def\\inpreamble{1}\n\\endpreamble\n\
               \\generate{\\file{pre.sty}{\\from{pre.dtx}{package}}}\n\\endbatchfile\n";
    let directory = project("comment-preamble", &[("pre.ins", ins), ("pre.dtx", PRE_DTX)]);
    let analysis = Machine::analyze(PRE_DTX, Some(&directory.join("pre.dtx")), &reading("pre.sty"));
    assert!(definition(&analysis, "inpreamble").is_none(), "docstrip writes it behind `%%`");
    assert!(definition(&analysis, "stale").is_some(), "no \\ProvidesPackage: the package has no date");
}

#[test]
fn a_dropped_line_stays_nothing_when_percent_is_a_character() {
    if !installed() {
        return;
    }
    let source = "%<*package>\n%    \\begin{macrocode}\n\\catcode`\\%=12\n\\def\\keep#1{\\gdef\\kept{#1}}\n\\keep{a\n\
        %    \\end{macrocode}\n% Between the two code blocks.\n%    \\begin{macrocode}\nb}\n%    \\end{macrocode}\n%</package>\n";
    let directory = project("dropped-other", &[("span.ins", &package_ins("span")), ("span.dtx", source)]);
    let analysis = Machine::analyze(source, Some(&directory.join("span.dtx")), &reading("span.sty"));
    assert_eq!(crate::support::body(&analysis, "kept"), "a b", "the dropped lines add no `%`");
}

fn texlive(test: &str, name: &str, with: &[&str]) -> Option<(PathBuf, String)> {
    let found = Command::new("kpsewhich").arg(name).output().ok()?;
    let dtx = PathBuf::from(String::from_utf8_lossy(&found.stdout).trim().to_string());
    let directory = scratch(test);
    for file in [name].iter().chain(with) {
        std::fs::copy(dtx.with_file_name(file), directory.join(file)).ok()?;
    }
    let source = std::fs::read_to_string(directory.join(name)).ok()?;
    Some((directory.join(name), source))
}

fn texlive_errors(test: &str, name: &str, with: &[&str], product: &str) -> Option<Vec<String>> {
    let (file, source) = texlive(test, name, with)?;
    let run = Machine::analyze(&source, Some(&file), &reading(product));
    Some(errors(&satex::linter::lint(&run)))
}

#[test]
fn a_test_file_of_xcolor_is_dated_by_its_preamble() {
    if !installed() {
        return;
    }
    let Some(found) = texlive_errors("xcolor2", "xcolor.dtx", &["xcolor.ins"], "xcolor2.tex") else { return };
    let old: Vec<_> = found.into_iter().filter(|e| e.contains("too old")).collect();
    assert_eq!(old, Vec::<String>::new());
}

#[test]
fn packages_of_tex_live_load_as_docstrip_makes_them() {
    if !installed() {
        return;
    }
    for (name, ins, product) in
        [("xcolor.dtx", "xcolor.ins", "xcolor.sty"), ("l3keys2e.dtx", "l3keys2e.ins", "l3keys2e.sty")]
    {
        let test = format!("tl-{product}");
        let Some(found) = texlive_errors(&test, name, &[ins], product) else { continue };
        assert_eq!(found, Vec::<String>::new(), "{product}");
    }
}

const PERCENT: &str = r"% \iffalse meta-comment
%<*driver>
\documentclass{ltxdoc}
\begin{document}\DocInput{pct.dtx}\end{document}
%</driver>
% \fi
% \section{Code}
%    \begin{macrocode}
%<*package>
\ProvidesPackage{pct}
\begingroup
\catcode`\%=12
%    \end{macrocode}
% The percent sign is an ordinary character in this group.
%    \begin{macrocode}
\gdef\pctsign{%}
\endgroup
%</package>
%    \end{macrocode}
% \endinput
";

#[test]
fn a_dropped_line_is_nothing_whatever_category_the_percent_sign_has() {
    if !installed() {
        return;
    }
    let directory = project("percent-other", &[("pct.ins", &package_ins("pct"))]);
    assert_eq!(errors(&lint_dtx(&directory, "pct.dtx", PERCENT)), Vec::<String>::new());
}

fn part(name: &str, code: &str) -> String {
    format!(
        "% \\iffalse meta-comment\n%<*driver>\n\\documentclass{{ltxdoc}}\n\\begin{{document}}\\DocInput{{{name}}}\
         \\end{{document}}\n%</driver>\n% \\fi\n%    \\begin{{macrocode}}\n%<*package>\n{code}\n%</package>\n\
         %    \\end{{macrocode}}\n% \\endinput\n"
    )
}

#[test]
fn a_product_of_two_sources_is_not_judged_by_its_first() {
    if !installed() {
        return;
    }
    let second = part("twob.dtx", "\\def\\twosecond{\\relax}\n\\twothird");
    let directory = project("two-sources", &[("two.ins", TWO_FROM), ("twob.dtx", &second)]);
    let first = part("two.dtx", "\\ProvidesPackage{two}\n\\AtBeginDocument{\\twosecond}");
    let found = lint_dtx(&directory, "two.dtx", &first);
    let undefined: Vec<_> = errors(&found).into_iter().filter(|e| e.contains("twosecond")).collect();
    assert_eq!(undefined, Vec::<String>::new());
    assert_eq!(products(&directory, "twob.dtx", &second), ["two.sty"], "the product is the second source's too");
    let third = found.iter().find(|r| r["message"].as_str().is_some_and(|m| m.contains("twothird")));
    let third = third.unwrap_or_else(|| panic!("the second part's error is found: {found:?}"));
    assert!(
        third["file"].as_str().is_some_and(|f| f.ends_with("twob.dtx")),
        "it stands in the second source: {third:?}"
    );
}

const TWO_FROM: &str = "\\input docstrip\n\\generate{\\file{two.sty}{\\from{two.dtx}{package}\\from{twob.dtx}{package}}}\n\
                        \\endbatchfile\n";

#[test]
fn a_batch_run_is_run_again_once_a_source_it_missed_appears() {
    if !installed() {
        return;
    }
    let first = part("two.dtx", "\\ProvidesPackage{two}");
    let directory = project("source-appears", &[("two.ins", TWO_FROM), ("two.dtx", &first)]);
    let second = || {
        let made = unpack(&directory.join("two.ins"), None, &crate::support::config());
        made.get("two.sty").expect("two.sty is made").sources.iter().any(|s| s.ends_with("twob.dtx"))
    };
    assert!(!second(), "no second source yet");
    std::fs::write(directory.join("twob.dtx"), part("twob.dtx", "\\def\\twosecond{}")).expect("the second source");
    assert!(second(), "the product holds the second source once it is there");
}

#[test]
fn the_second_source_sees_what_the_first_defines() {
    if !installed() {
        return;
    }
    let first = part("two.dtx", "\\ProvidesPackage{two}\n\\def\\twofirst{\\relax}");
    let directory = project("from-second", &[("two.ins", TWO_FROM), ("two.dtx", &first)]);
    let second = part("twob.dtx", "\\AtBeginDocument{\\twofirst}");
    assert_eq!(errors(&lint_dtx(&directory, "twob.dtx", &second)), Vec::<String>::new());
}

#[test]
fn a_document_loads_a_product_of_two_sources_whole() {
    if !installed() {
        return;
    }
    let first = part("two.dtx", "\\ProvidesPackage{two}\n\\def\\twofirst{\\twosecond}");
    let second = part("twob.dtx", "\\def\\twosecond{\\relax}");
    let document = "\\documentclass{article}\n\\usepackage{two}\n\\begin{document}\n\\twofirst\n\\end{document}\n";
    let files =
        [("build.lua", "module = \"two\"\n"), ("two.ins", TWO_FROM), ("two.dtx", &first), ("twob.dtx", &second)];
    let directory = project("load-two-sources", &files);
    let analysis = analyze(&directory, "main.tex", document);
    let found = satex::linter::lint(&analysis);
    assert_eq!(errors(&found), Vec::<String>::new());
    for (name, source) in [("twofirst", "two.dtx"), ("twosecond", "twob.dtx")] {
        let at = definition(&analysis, name).unwrap_or_else(|| panic!("\\{name} is defined"));
        assert!(analysis.file_name(at.span.file).ends_with(source), "\\{name} stands in {source}");
    }
}

const SELF: &str = r"% \iffalse meta-comment
%<*batchfile>
\input docstrip.tex
\keepsilent
\generate{\file{selfx.sty}{\from{selfx.dtx}{package}}}
\endbatchfile
%</batchfile>
% \fi
%    \begin{macrocode}
%<*package>
\ProvidesPackage{selfx}[2026/01/01 v1 test]
\newcommand\selfxhello{hello}
\selfxundefinedmacro
%</package>
%    \end{macrocode}
\endinput
";

fn undefined_in_selfx(found: &[satex::queries::query::Record]) -> Option<u64> {
    let hit = found.iter().find(|r| r["message"].as_str().is_some_and(|m| m.contains("selfxundefinedmacro")))?;
    hit["line"].as_u64()
}

#[test]
fn a_source_that_unpacks_itself_is_checked_as_its_package() {
    if !installed() {
        return;
    }
    let line = SELF.lines().position(|l| l.contains("\\selfxundefinedmacro")).expect("the line") as u64 + 1;
    let alone = project("self-extracting", &[]);
    assert_eq!(undefined_in_selfx(&lint_dtx(&alone, "selfx.dtx", SELF)), Some(line));
    assert_eq!(products(&alone, "selfx.dtx", SELF), ["selfx.sty"]);
    let beside = project("self-extracting-ins", &[("selfx.ins", &package_ins("selfx"))]);
    assert_eq!(undefined_in_selfx(&lint_dtx(&beside, "selfx.dtx", SELF)), Some(line));
}

#[test]
fn a_source_no_batch_file_unpacks_is_read_under_a_named_assumption() {
    if !installed() {
        return;
    }
    let source = part("lone.dtx", "\\ProvidesPackage{lone}\n\\loneundefinedmacro");
    let directory = project("no-batch", &[]);
    let file = directory.join("lone.dtx");
    std::fs::write(&file, &source).expect("the source");
    assert_eq!(products(&directory, "lone.dtx", &source), ["lone.sty"]);
    let found = lint_dtx(&directory, "lone.dtx", &source);
    assert!(found.iter().any(|r| r["message"].as_str().is_some_and(|m| m.contains("loneundefinedmacro"))), "{found:?}");
    let run = Machine::analyze(&source, Some(&file), &reading("lone.sty"));
    let noted = run.facts.diagnostics.iter().any(|d| d.code == Code::ProductAssumed);
    assert!(noted, "the assumption is said: {:?}", run.facts.diagnostics);
}

const SELF_EXTRACTING: (&str, &str) = ("pdf14.dtx", "pdf14.sty");

#[test]
fn a_self_extracting_source_of_tex_live_makes_its_package() {
    if !installed() {
        return;
    }
    let Some((file, source)) = texlive("tl-self", SELF_EXTRACTING.0, &[]) else { return };
    let made = Machine::products(&file, &source, &crate::support::config());
    assert!(made.contains_key(SELF_EXTRACTING.1), "{:?}", made.keys().collect::<Vec<_>>());
    assert!(!made[SELF_EXTRACTING.1].assumed, "the source's own batch part makes it");
}

#[test]
fn a_setting_a_profile_cannot_use_is_said_and_the_product_still_linted() {
    if !installed() {
        return;
    }
    let yaml = "profiles:\n  package:\n    limits:\n      seconds: soon\n";
    let directory = project("bad-profile", &[("two.ins", TWO_INS), ("two.dtx", TWO_GUARDS), ("satex.yaml", yaml)]);
    let out = crate::support::satex().args(["lint", "-f", "two.dtx"]).current_dir(&directory).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("`profiles.package.limits.seconds` ignored"), "{said}");
    let found = String::from_utf8_lossy(&out.stdout);
    assert!(found.contains("\\fromthepackage is never used"), "{found}");
}
