//! `.dtx` and `.ins` files: satex runs docstrip itself, so what it reads of a documented source is what
//! docstrip writes, each line standing where the source holds it.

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

/// The batch file that makes `two.sty` of [`TWO_GUARDS`].
const TWO_INS: &str = "\\input docstrip\n\\generate{\\file{two.sty}{\\from{two.dtx}{package}}}\n\\endbatchfile\n";

/// `cfg` reading the product `name` of a `.dtx`.
fn reading(name: &str) -> Config {
    let base = crate::support::config();
    Config { load: Load { product: name.into(), ..base.load.clone() }, ..base }
}

/// Writes `files` into a fresh directory and returns it.
fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let directory = scratch(name);
    for (file, text) in files {
        std::fs::write(directory.join(file), text).expect("a project file");
    }
    directory
}

/// A batch file that makes `{name}.sty` of `{name}.dtx` with the guard `package`.
fn package_ins(name: &str) -> String {
    format!("\\input docstrip\n\\generate{{\\file{{{name}.sty}}{{\\from{{{name}.dtx}}{{package}}}}}}\n\\endbatchfile\n")
}

/// A `.dtx` is two programs: the package docstrip makes of it, and the documentation `latex` makes
/// of it as written. Each is read as itself, positions in the `.dtx`.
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

/// Two products that define one name differently. Run as one program they clash ("already
/// defined"); docstrip never puts them in one file.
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

/// The findings `satex lint` gives on a `.dtx`, every product and the documentation.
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

/// A `.dtx` with a driver is a document that ends: no "ends without \end{document}". Its products
/// are run apart, so two that define one name do not clash.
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

/// Intuition: a file docstrip makes that no run reads and that is no program of its own (a dvips header) is not
/// checked, and the lint says so once; one a product reads (a `.def` the package inputs) is checked there.
/// Pinned: such products were skipped in silence.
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

/// docstrip runs what `\generate` holds, so a macro may spell `\file`, and a batch file may read
/// back one it generated (`\batchinput`). That one is the batch program's, no product.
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

/// docstrip drops the documentation between two code blocks, so an argument may run on across it.
/// Read as an empty line, the dropped line was a `\par` and ended the argument (xcolor.dtx).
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
    // doc.sty makes `%` catcode 9 (`\MakePercentIgnore`), so a documentation line's
    // leading `%` disappears rather than hiding the line. satex reads the catcode
    // table per character it tokenizes, so the change takes effect where made.
    let cfg = crate::support::config();
    let analysis =
        Machine::analyze("\\catcode`\\%=9 %\\def\\shown{1}\n\\catcode`\\%=14 %\\def\\hidden{2}\n", None, &cfg);
    assert!(definition(&analysis, "shown").is_some(), "an ignored percent is not a comment");
    assert!(definition(&analysis, "hidden").is_none(), "a comment percent still hides its line");
}

/// A batch run names each file it made and the sources it copied lines from: what an `.ins` is for.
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

/// Intuition: docstrip's `\endbatchfile` ends the job in the batch file TeX was started on, so a batch file
/// needs no document's end. Bug pinned: it was read as `\endinput`, and a batch file that tests
/// `\documentclass` to send plain TeX away was told to append `\end{document}`.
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

/// Intuition: TeX started on a batch file waits at the terminal once the file ends without `\endbatchfile`,
/// and stops where it cannot ask. Bug pinned: a batch file cut short had no finding at all.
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

/// Intuition: docstrip loaded with `\batchfile` defined reads that file itself and then ends the job, so the
/// old form of a batch file needs no `\endbatchfile`. Bug pinned: such a file was said to never end.
#[test]
fn a_batch_file_docstrip_runs_itself_ends_with_docstrip() {
    if !installed() {
        return;
    }
    let source = "\\def\\batchfile{old.ins}\n\\input docstrip\n\\keepsilent\n";
    let analysis = analyze(&scratch("batch-old"), "old.ins", source);
    assert_eq!(crate::support::diagnosed(&analysis, "missing-end"), Vec::<String>::new());
    // named only after the load, docstrip never ran it
    let late = "\\input docstrip\n\\def\\batchfile{late.ins}\n\\keepsilent\n";
    let analysis = analyze(&scratch("batch-late"), "late.ins", late);
    assert_eq!(crate::support::diagnosed(&analysis, "missing-end").len(), 1);
}

/// Intuition: docstrip reads a preamble as one argument up to `\endpreamble`, so a file that ends first is a
/// runaway argument to TeX. Bug pinned: the model read on to the end of the input and said nothing.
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

/// Intuition: a batch file another one runs by `\batchinput` ends only itself (docstrip's
/// `\iftopbatchfile`), so what the outer one generates after it still counts. docstrip runs for real, so each
/// file it makes needs its source: a `generate` names a file made of lines it read.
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

/// What docstrip itself writes, for the comparison below.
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

/// What satex's own run of the batch file `unpack.ins` in `directory` makes as `name`.
fn made(directory: &Path, name: &str) -> std::sync::Arc<Product> {
    let made = unpack(&directory.join("unpack.ins"), None, &crate::support::config());
    made.get(name).unwrap_or_else(|| panic!("{name} is made: {:?}", made.keys().collect::<Vec<_>>())).clone()
}

/// satex runs docstrip.tex itself, so the file it reads is the file `tex` writes, to the character. Each line
/// knows the line of the source it was copied from: that line holds the same text.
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
    // `tex` wrote array.sty beside the source: satex's run must not read it back as its own.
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
        // docstrip rewrites `@@` (the module's name, or one `@@` for two): such a line is no plain copy.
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
    // `unpack.ins` makes `array.sty` of the copy: the run reads that product.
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
    // A definition made by the documented source itself points into the
    // `.dtx`, at the line the code stands on.  Definitions the rollback
    // releases bring in belong to those files, not to this one.
    let own: Vec<_> =
        from_dtx.facts.defs.iter().filter(|def| from_dtx.file_name(def.span.file).ends_with("array.dtx")).collect();
    assert!(!own.is_empty(), "the documented source defines something of its own");
    for def in own {
        let name = from_dtx.interner.name(def.name);
        let line = source.lines().nth(def.span.line as usize - 1).unwrap_or_default();
        // A name built from characters (`\csname`, or any macro that ends in
        // one) stands where the first of its characters that this line wrote
        // stands: that character is part of the name.
        let written = line.chars().nth(def.span.col as usize - 1).is_some_and(|c| name.contains(c));
        assert!(line.contains(name) || written, "line {} of the .dtx defines \\{name}: {line}", def.span.line);
    }
}

/// The package of [`PRE_INS`]: it asks which version of itself is loaded, which only the preamble says.
const PRE_DTX: &str = r"% \iffalse meta-comment
%<*package>
%    \begin{macrocode}
\@ifpackagelater{pre}{2023/01/01}{\def\recent{1}}{\def\stale{1}}
%    \end{macrocode}
%</package>
";

/// The batch file puts `\ProvidesPackage` into the preamble the way xcolor.ins does: `\usepreamble` names a macro that
/// spells docstrip's header and the package line, with `^^J` for a line end.
const PRE_INS: &str = "\\input docstrip\n\\def\\version{2024/05/05}\n\
    \\def\\head{\\defaultpreamble^^J\\MetaPrefix^^J\\string\\ProvidesPackage{pre}^^J [\\version\\space v1 text]}\n\
    \\usepreamble\\head\n\\generate{\\file{pre.sty}{\\from{pre.dtx}{package}}}\n\\endbatchfile\n";

/// docstrip writes the preamble before the code, and a batch file may make it code (xcolor.ins puts `\ProvidesPackage` there).
/// Without it the product read as a package that never says which version it is, and a package checking its own date, as
/// pstricks checks xcolor's, found it too old.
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
    // The preamble's line stands in the batch file that spells it.
    let made = Machine::products(&directory.join("pre.dtx"), PRE_DTX, &crate::support::config());
    let product = &made["pre.sty"];
    let at = product.text.lines().position(|l| l.contains("\\ProvidesPackage")).expect("the preamble's line");
    let from = &product.sources[product.origins[at].0];
    assert!(from.ends_with("pre.ins"), "\\ProvidesPackage stands in the batch file: {from:?}");
}

/// `\preamble` text is written as comments (docstrip.tex, `\declarepreamble`), so what looks like code in it is none.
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

/// A dropped line is no line at all, whatever `%` means by then: code that makes `%` an ordinary character
/// (verbatim-like packages do) must not find one in the text between two code blocks.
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

/// A copy of the TeX Live source `name` with the batch file beside it, in a fresh directory. `None` where it is not installed.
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

/// The error findings of the product `product` of the TeX Live source `name`.
fn texlive_errors(test: &str, name: &str, with: &[&str], product: &str) -> Option<Vec<String>> {
    let (file, source) = texlive(test, name, with)?;
    let run = Machine::analyze(&source, Some(&file), &reading(product));
    Some(errors(&satex::linter::lint(&run)))
}

/// xcolor.ins writes `\ProvidesFile` into the preamble of its test files, and pstricks asks for a date of xcolor that
/// the package's own preamble gives. Without the preamble, the test document read as "your xcolor.sty is too old".
#[test]
fn a_test_file_of_xcolor_is_dated_by_its_preamble() {
    if !installed() {
        return;
    }
    let Some(found) = texlive_errors("xcolor2", "xcolor.dtx", &["xcolor.ins"], "xcolor2.tex") else { return };
    let old: Vec<_> = found.into_iter().filter(|e| e.contains("too old")).collect();
    assert_eq!(old, Vec::<String>::new());
}

/// Real packages as their batch files make them: a package TeX Live ships loads without an error. xcolor.ins
/// builds its preambles from macros and reads back a batch file it generated; l3keys2e.ins is the expl3 style.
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

/// A package that makes `%` an ordinary character for a few lines, with documentation between them.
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

/// Intuition: docstrip writes no line at all for a line it drops, so the product never holds the
/// documentation between two code blocks. A view that kept one line per `.dtx` line wrote a dropped one
/// as a lone `%`, which is nothing only while `%` is a comment character. Pinned: a definite
/// `Missing \begin{document}` at the dropped line, on a package pdflatex loads without any error.
#[test]
fn a_dropped_line_is_nothing_whatever_category_the_percent_sign_has() {
    if !installed() {
        return;
    }
    let directory = project("percent-other", &[("pct.ins", &package_ins("pct"))]);
    assert_eq!(errors(&lint_dtx(&directory, "pct.dtx", PERCENT)), Vec::<String>::new());
}

/// The driver and one guarded block of package code.
fn part(name: &str, code: &str) -> String {
    format!(
        "% \\iffalse meta-comment\n%<*driver>\n\\documentclass{{ltxdoc}}\n\\begin{{document}}\\DocInput{{{name}}}\
         \\end{{document}}\n%</driver>\n% \\fi\n%    \\begin{{macrocode}}\n%<*package>\n{code}\n%</package>\n\
         %    \\end{{macrocode}}\n% \\endinput\n"
    )
}

/// Intuition: a `\file` may list several `\from`, and docstrip writes them one after the other into
/// the one product. A product read from its first source alone lacks what the later sources define,
/// so a name the first part only uses later (`\AtBeginDocument`) looks undefined. Pinned: a definite
/// "`\twosecond` is never defined in this run" for `two.sty`, which pdflatex loads without error.
/// The product is of both sources: each lists it, and a finding in the second part stands there.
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

/// The batch file that makes `two.sty` of two sources, one after the other.
const TWO_FROM: &str = "\\input docstrip\n\\generate{\\file{two.sty}{\\from{two.dtx}{package}\\from{twob.dtx}{package}}}\n\
                        \\endbatchfile\n";

/// Intuition: a batch run stands on every file it read and every file it looked for and missed, as a stored
/// document run does. Pinned: the process kept a run by the texts of the files it read, so a source a `\from`
/// names that appeared later (an editor creating it beside the batch file) left the product without it.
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

/// Intuition: the source the run starts from need not be the first. Run from the second source, the
/// first one is still read, so what it defines is not missing.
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

/// Intuition: a document of the project loads the package its batch file makes, and that is the whole
/// product, not the code of the source named first. Pinned: the load of a product of several `\from`
/// read the first source alone, so what the second defines was missing in the document. Each
/// definition keeps its place in the source that spells it.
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

/// A `.dtx` that unpacks itself: the batch part stands in the file, no `.ins` beside it.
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

/// The error `\selfxundefinedmacro` leaves in the findings, with its line.
fn undefined_in_selfx(found: &[satex::queries::query::Record]) -> Option<u64> {
    let hit = found.iter().find(|r| r["message"].as_str().is_some_and(|m| m.contains("selfxundefinedmacro")))?;
    hit["line"].as_u64()
}

/// Intuition: products are what running the batch program writes, whoever holds it. A `.dtx` whose batch part
/// stands in the file itself has no `.ins`: looking only beside it gave no product, the package code was never
/// run, and the answer was "no findings, complete". Pinned: the package's undefined macro is found, at its line
/// of the `.dtx`, with and without a batch file beside it.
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

/// Intuition: where no batch program makes anything of a `.dtx`, its code is still read, under a named
/// assumption the findings show: all code but the driver's is one package. Unread code must never pass as
/// "no findings, complete".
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
    let noted = run.facts.diagnostics.iter().any(|d| d.code == "product-assumed");
    assert!(noted, "the assumption is said: {:?}", run.facts.diagnostics);
}

/// A self-extracting source of TeX Live and a file it makes.
const SELF_EXTRACTING: (&str, &str) = ("pdf14.dtx", "pdf14.sty");

/// A source of TeX Live that unpacks itself only under plain TeX (`tex pdf14.dtx`) and typesets its documentation
/// under LaTeX: the batch run is the plain one, so its package is made by its own batch part, not assumed.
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

/// Intuition: a product whose profile block does not fit was linted with the base settings, so its findings
/// silently ignored what `profiles.package` says. It is named instead.
#[test]
fn a_profile_that_does_not_apply_is_said() {
    if !installed() {
        return;
    }
    let yaml = "profiles:\n  package:\n    limits:\n      seconds: soon\n";
    let directory = project("bad-profile", &[("two.ins", TWO_INS), ("two.dtx", TWO_GUARDS), ("satex.yaml", yaml)]);
    let out = crate::support::satex().args(["lint", "-f", "two.dtx"]).current_dir(&directory).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("two.sty not linted: profiles.package"), "{said}");
}
