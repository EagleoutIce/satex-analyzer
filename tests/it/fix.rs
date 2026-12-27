//! Quick-fixes: each mechanical fix applied to a document on disk. The fixed
//! text does what the fix promises: linting again no longer reports the finding,
//! and the result still compiles.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::support::installed;
use satex::analysis::machine::Machine;
use satex::linter::apply;
use satex::project::config::{Config, Load};
use satex::queries::query::Record;

pub(crate) struct Fixed {
    pub(crate) dir: PathBuf,
    pub(crate) text: String,
    pub(crate) remaining: Vec<Record>,
}

impl Drop for Fixed {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(crate) fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-fix-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (file, text) in files {
        std::fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
        std::fs::write(dir.join(file), text).unwrap();
    }
    dir
}

fn select(code: &str, all: bool) -> impl Fn(&Record) -> bool + '_ {
    move |record: &Record| record["code"] == code && (all || record["origin"] == "document")
}

/// Fixes one rule's findings in `doc.tex` of a fresh project, as `satex lint --fix` does, and reads the file back.
pub(crate) fn fix_files(name: &str, files: &[(&str, &str)], code: &str, unsafe_fixes: bool, all: bool) -> Fixed {
    let dir = project(name, files);
    let path = dir.join("doc.tex");
    let source = std::fs::read_to_string(&path).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(&source, Some(&path), &cfg);
    let keep = select(code, all);
    let records: Vec<Record> = satex::linter::lint(&analysis).into_iter().filter(|r| keep(r)).collect();
    assert!(!records.is_empty(), "{code} reports nothing");
    assert!(records.iter().any(|r| r.get("edits").is_some()), "{code} has no edits: {records:?}");
    let outcome = crate::support::fixpoint(&analysis, &cfg, &keep, unsafe_fixes);
    apply::write(&outcome).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    Fixed { dir, text, remaining: outcome.remaining }
}

pub(crate) fn fix(name: &str, source: &str, code: &str, unsafe_fixes: bool) -> Fixed {
    fix_files(name, &[("doc.tex", source)], code, unsafe_fixes, false)
}

/// pdflatex accepts the fixed document, when it is installed.
fn compiles(dir: &Path) {
    if satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    let status = Command::new("pdflatex")
        .args(["-interaction=nonstopmode", "-halt-on-error", "doc.tex"])
        .current_dir(dir)
        .stdout(std::process::Stdio::null())
        .status()
        .expect("pdflatex runs");
    let log = std::fs::read_to_string(dir.join("doc.log")).unwrap_or_default();
    assert!(
        status.success(),
        "pdflatex failed:\n{}",
        log.lines().filter(|l| l.starts_with('!')).collect::<Vec<_>>().join("\n")
    );
}

pub(crate) fn check(fixed: &Fixed, expected: &str) {
    assert_eq!(fixed.text, expected);
    assert!(fixed.remaining.is_empty(), "still reported: {:?}", fixed.remaining);
    compiles(&fixed.dir);
}

/// Fixing `code` in `source` (`unsafe`: with the unsafe fixes too) gives exactly the expected text.
macro_rules! fix_cases {
    ($($(#[$doc:meta])* $name:ident($dir:literal, $source:expr, $code:literal, $unsafe:literal, $want:expr);)*) => {$(
        $(#[$doc])*
        #[test]
        fn $name() {
            if !installed() {
                return;
            }
            let source = $source;
            let fixed = fix($dir, AsRef::<str>::as_ref(&source), $code, $unsafe);
            check(&fixed, $want);
        }
    )*};
}

pub(crate) const BODY: &str = "\\begin{document}\nx\n\\end{document}\n";
const PROSE: &str = "Running text that fills the line. ";

fix_cases! {
    /// A document every path reads to its end, without `\end`, gets its kernel's ending.
    missing_end_document_is_appended("missing-end-document", "\\documentclass{article}\n\\begin{document}\nx\n", "missing-end", false, "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n");
    duplicate_package_drops_the_name_from_a_list("duplicate-list", format!(
        "\\documentclass{{article}}\n\\usepackage{{graphicx}}\n\\usepackage{{amsmath,graphicx,amssymb}}\n{BODY}"
    ), "duplicate-package", false, &format!("\\documentclass{{article}}\n\\usepackage{{graphicx}}\n\\usepackage{{amsmath,amssymb}}\n{BODY}"));
    duplicate_package_deletes_a_line_of_its_own("duplicate-line", format!("\\documentclass{{article}}\n\\usepackage{{graphicx}}\n  \\usepackage{{graphicx}} % again\n{BODY}"), "duplicate-package", false, &format!("\\documentclass{{article}}\n\\usepackage{{graphicx}}\n{BODY}"));
}

/// Fixes of one round each hold for the text before it. A style fix must not hold back a
/// correctness fix it overlaps, and no fix may delete what another one's edit now names. Pins
/// unused-label deleting `\label{sec:intro}` while the `\ref{sec:intro2}` fix that names it waited
/// behind prefer-cleveref.
#[test]
fn a_fix_never_deletes_the_label_a_reference_fix_names() {
    if !installed() {
        return;
    }
    let source = article("\\section{Intro}\\label{sec:intro}\nSee Section~\\ref{sec:intro2}.\n");
    let dir = project("dependent", &[("doc.tex", &source)]);
    let path = dir.join("doc.tex");
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(&source, Some(&path), &cfg);
    let keep = |r: &Record| r["origin"] == "document";
    let outcome = crate::support::fixpoint(&analysis, &cfg, &keep, true);
    let (_, text) = outcome.changed.values().next().expect("a fix applied");
    assert!(text.contains("\\label{sec:intro}") && text.contains("ref{sec:intro}"), "{text}");
    assert!(!outcome.remaining.iter().any(|r| r["code"] == "undefined-reference"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unused_package_is_an_unsafe_fix() {
    if !installed() {
        return;
    }
    let source = format!("\\documentclass{{article}}\n\\usepackage{{amssymb,graphicx}}\n{BODY}");
    let safe = fix("unused-package-safe", &source, "unused-package", false);
    assert_eq!(safe.text, source, "a safe run leaves an unsafe fix alone");
    drop(safe);
    let fixed = fix("unused-package", &source, "unused-package", true);
    // Both unused: their edits overlap, so the second waits a round, then deletes the rest of the line.
    check(&fixed, &format!("\\documentclass{{article}}\n{BODY}"));
}

/// How many findings of `code` the document `source` gets.
fn reported(name: &str, source: &str, code: &str) -> usize {
    reported_with(name, source, &[], code)
}

/// [`reported`], with `files` beside `doc.tex`.
fn reported_with(name: &str, source: &str, files: &[(&str, &str)], code: &str) -> usize {
    let dir = project(name, &[&[("doc.tex", source)], files].concat());
    let path = dir.join("doc.tex");
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(source, Some(&path), &cfg);
    satex::linter::lint(&analysis).iter().filter(|r| r.get("code").and_then(|c| c.as_str()) == Some(code)).count()
}

/// A run stopped by a budget never read the rest, so a reference there is "maybe defined later", not "no `\\label` anywhere"
/// (a macro may make the label). Pins 3 false undefined-reference errors on a 60-section article `limits.seconds` stopped at section 9.
#[test]
fn a_reference_past_a_stopped_run_is_only_a_note() {
    if !installed() {
        return;
    }
    let filler = "\\relax".repeat(4000);
    let head = "\\documentclass{article}\n\\newcommand\\seclabel[1]{\\label{sec:#1}}\n\\begin{document}\nSee \\ref{sec:late}.\n";
    let source = format!("{head}{filler}\n\\section{{Late}}\\seclabel{{late}}\n\\end{{document}}\n");
    let dir = project("reference-stopped", &[("doc.tex", &source)]);
    let mut cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    // past the `\ref`, by what this kernel spends up to it, and well before the filler's end
    cfg.limits.steps = Machine::analyze(head, None, &cfg).steps + 2000;
    let analysis = Machine::analyze(&source, Some(&dir.join("doc.tex")), &cfg);
    assert!(analysis.exhausted, "the budget did not stop the run");
    let found: Vec<serde_json::Value> = (satex::linter::lint(&analysis).into_iter())
        .filter(|r| r["code"] == "undefined-reference")
        .map(|r| serde_json::to_value(r).unwrap())
        .collect();
    assert!(!found.is_empty() && found.iter().all(|r| r["category"] == "precision"), "{found:?}");
}

/// A part `\\includeonly` leaves out keeps the `.aux` of an earlier build, so its labels are "maybe defined there",
/// not "no `\\label` anywhere". Pins a false undefined-reference to a label of a left-out chapter.
#[test]
fn a_reference_into_a_part_includeonly_leaves_out_is_only_a_note() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\includeonly{two}\n\\begin{document}\n\\include{one}\n\\include{two}\n\\end{document}\n";
    let files =
        [("doc.tex", source), ("one.tex", "\\section{One}\\label{sec:one}\n"), ("two.tex", "See \\ref{sec:one}.\n")];
    let dir = project("reference-includeonly", &files);
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(source, Some(&dir.join("doc.tex")), &cfg);
    let found: Vec<serde_json::Value> = (satex::linter::lint(&analysis).into_iter())
        .filter(|r| r["code"] == "undefined-reference")
        .map(|r| serde_json::to_value(r).unwrap())
        .collect();
    assert!(found.iter().all(|r| r["category"] == "precision"), "{found:?}");
}

/// A run that did not read everything may have missed a package's use, so "unused" is only a precision note,
/// with no fix that deletes the load. Pins `xlistings` (used past the line a time limit stopped the run at) offered for deletion.
#[test]
fn an_unused_package_in_an_incomplete_run_is_only_a_note() {
    if !installed() {
        return;
    }
    // the chapter stays unread (`load.inputs: false`): it may use the package
    let source =
        "\\documentclass{article}\n\\usepackage{needspace}\n\\begin{document}\nA\n\\input{chap}\n\\end{document}\n";
    let dir = project("unused-package-unread", &[("doc.tex", source), ("chap.tex", "\\needspace{2\\baselineskip}B\n")]);
    let mut cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    cfg.load.inputs = false;
    let analysis = Machine::analyze(source, Some(&dir.join("doc.tex")), &cfg);
    let found: Vec<serde_json::Value> = (satex::linter::lint(&analysis).into_iter())
        .filter(|r| r["code"] == "unused-package")
        .map(|r| serde_json::to_value(r).unwrap())
        .collect();
    assert!(
        !found.is_empty()
            && found.iter().all(|r| r["category"] == "precision" && r.get("edits").is_none_or(|e| e.is_null())),
        "{found:?}"
    );
}

/// A package setting a font default acts on every character, though no name it defines is called:
/// `\\usepackage[T1]{fontenc}` (the kernel's `\\normalfont` reads `\\encodingdefault`). Pins the false finding on
/// nearly every thesis. Without an option fontenc selects OT1, the default, and is unused.
#[test]
fn a_package_setting_the_text_font_is_used() {
    if !installed() {
        return;
    }
    let doc = |opt: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage{opt}{{fontenc}}\n\\begin{{document}}\nHello.\n\\end{{document}}\n"
        )
    };
    assert_eq!(reported("unused-package-t1", &doc("[T1]"), "unused-package"), 0);
    assert_eq!(reported("unused-package-ot1", &doc(""), "unused-package"), 1);
}

/// A package command called from the text of a macro the document runs is used, through any number of macros,
/// even on paths not taken. A macro nothing runs uses nothing.
#[test]
fn a_package_a_running_macro_calls_is_used() {
    if !installed() {
        return;
    }
    let defs = "\\newif\\ifpic\n\\newcommand\\pic{\\includegraphics{x}}\n\\newcommand\\maybe{\\ifpic\\pic\\fi}\n";
    let head = format!("\\documentclass{{article}}\n\\usepackage{{graphicx}}\n{defs}");
    let used = format!("{head}\\begin{{document}}\n\\maybe\n\\end{{document}}\n");
    assert_eq!(reported("unused-package-called", &used, "unused-package"), 0);
    let idle = format!("{head}{BODY}");
    assert_eq!(reported("unused-package-idle", &idle, "unused-package"), 1);
}

/// A command right after `\begin{document}`, or one in the document's own
/// preamble, is a use of its package.
#[test]
fn the_documents_first_command_and_its_preamble_are_uses() {
    if installed() {
        let source = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\\includegraphics{x}\n\\end{document}\n";
        assert_eq!(reported("unused-package-first", source, "unused-package"), 0);
        let source = "\\documentclass{article}\n\\usepackage{etoolbox}\n\\AtEndPreamble{\\def\\foo{x}}\n\\begin{document}\\foo\n\\end{document}\n";
        assert_eq!(reported("unused-package-preamble", source, "unused-package"), 0);
    }
}

/// The class sets the page (`\textheight`), which the kernel reads for every page.
#[test]
fn the_document_class_is_never_unused() {
    if installed() {
        let source = "\\documentclass{article}\n\\begin{document}\n\\end{document}\n";
        assert_eq!(reported("unused-class", source, "unused-package"), 0);
    }
}

/// A package that only changes settings acts without any of its names
/// being used.
#[test]
fn a_package_that_changes_settings_is_used() {
    if !installed() {
        return;
    }
    let source = format!("\\documentclass{{article}}\n\\usepackage{{parskip}}\n{BODY}");
    assert_eq!(reported("unused-package-parskip", &source, "unused-package"), 0);
}

/// `\\subfile` and `\\import` are calls of the package's commands, and the rule knows them as file loads.
/// Pins both packages offered for deletion, which would leave the document's parts unread.
#[test]
fn a_package_whose_command_reads_a_file_is_used() {
    if !installed() {
        return;
    }
    let chap = "\\documentclass[doc.tex]{subfiles}\n\\begin{document}\nText.\n\\end{document}\n";
    for (package, call, file) in [
        ("subfiles", "\\subfile{chap}", ("chap.tex", chap)),
        ("import", "\\import{parts/}{one}", ("parts/one.tex", "Text.\n")),
    ] {
        let source = format!(
            "\\documentclass{{article}}\n\\usepackage{{{package}}}\n\\begin{{document}}\n{call}\n\\end{{document}}\n"
        );
        assert_eq!(
            reported_with(&format!("unused-package-{package}"), &source, &[file], "unused-package"),
            0,
            "{package}"
        );
    }
}

/// fontenc forgets its load, so LaTeX reads it again with the new options: no clash, no duplicate. Pins the error on
/// a document pdflatex compiles. Control: graphicx, which LaTeX loads once.
#[test]
fn a_package_that_forgets_its_load_may_be_loaded_again() {
    if !installed() {
        return;
    }
    let twice = |package: &str, options: &str| {
        let source = format!(
            "\\documentclass{{article}}\n\\usepackage{{{package}}}\n\\usepackage[{options}]{{{package}}}\n{BODY}"
        );
        reported(&format!("loaded-again-{package}"), &source, "option-clash")
    };
    assert_eq!((twice("fontenc", "T1"), twice("graphicx", "draft")), (0, 1));
}

#[test]
fn option_clash_moves_the_options_to_the_first_load() {
    if !installed() {
        return;
    }
    // The second load is then a plain duplicate, which the next round deletes.
    let source =
        format!("\\documentclass{{article}}\n\\usepackage{{graphicx}}\n\\usepackage[draft]{{graphicx}}\n{BODY}");
    let dir = project("option-clash", &[("doc.tex", &source)]);
    let path = dir.join("doc.tex");
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(&source, Some(&path), &cfg);
    let keep = |r: &Record| {
        matches!(r["code"].as_str(), Some("option-clash" | "duplicate-package")) && r["origin"] == "document"
    };
    let outcome = crate::support::fixpoint(&analysis, &cfg, &keep, true);
    apply::write(&outcome).unwrap();
    let fixed = Fixed { text: std::fs::read_to_string(&path).unwrap(), dir, remaining: outcome.remaining };
    assert_eq!(outcome.rounds, 2);
    check(&fixed, &format!("\\documentclass{{article}}\n\\usepackage[draft]{{graphicx}}\n{BODY}"));
}

fix_cases! {
    package_after_preamble_moves_into_the_preamble("after-preamble", "\\documentclass{article}\n\\begin{document}\n\\usepackage[hyphens]{url}\nx\n\\end{document}\n", "package-after-preamble", true, "\\documentclass{article}\n\\usepackage[hyphens]{url}\n\\begin{document}\nx\n\\end{document}\n");
    already_defined_becomes_renewcommand("already-defined", "\\documentclass{article}\n\\newcommand{\\foo}{a}\n\\newcommand{\\foo}{b}\n\\begin{document}\n\\foo\n\\end{document}\n".to_string(), "already-defined", true, "\\documentclass{article}\n\\newcommand{\\foo}{a}\n\\renewcommand{\\foo}{b}\n\\begin{document}\n\\foo\n\\end{document}\n");
    /// The same definition again needs no `\renew…`: `\providecommand` keeps the first, safely.
    same_definition_again_becomes_providecommand("already-defined-same", "\\documentclass{article}\n\\newcommand{\\foo}[1]{(#1)}\n\\newcommand{\\foo}[1]{ (#1) }\n\\begin{document}\n\\foo{x}\n\\end{document}\n".to_string(), "already-defined", false, "\\documentclass{article}\n\\newcommand{\\foo}[1]{(#1)}\n\\providecommand{\\foo}[1]{ (#1) }\n\\begin{document}\n\\foo{x}\n\\end{document}\n");
    not_defined_becomes_newcommand("not-defined", "\\documentclass{article}\n\\renewcommand*{\\foo}{a}\n\\begin{document}\n\\foo\n\\end{document}\n", "not-defined", false, "\\documentclass{article}\n\\newcommand*{\\foo}{a}\n\\begin{document}\n\\foo\n\\end{document}\n");
    environment_mismatch_names_the_open_environment("env-mismatch", "\\documentclass{article}\n\\begin{document}\n\\begin{center}\nx\n\\end{flushleft}\n\\end{document}\n", "environment-mismatch", true, "\\documentclass{article}\n\\begin{document}\n\\begin{center}\nx\n\\end{center}\n\\end{document}\n");
    a_solo_end_is_deleted("env-solo", format!("\\documentclass{{article}}\n\\end{{center}}\n{BODY}"), "environment-mismatch", true, &format!("\\documentclass{{article}}\n{BODY}"));
    unused_label_is_deleted_inline_and_as_a_line("unused-label", "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{sec:a}\n\\section{B}\n  \\label{sec:b}\nx\n\\end{document}\n", "unused-label", true, "\\documentclass{article}\n\\begin{document}\n\\section{A}\n\\section{B}\nx\n\\end{document}\n");
    /// amsmath writes `\newlabel` at the end of a display and reads an `align` body as one argument, so the
    /// deletion finds the `\label` by its own key. Only a display with no referenced row is `unreferenced-numbered-display`'s.
    unused_label_is_deleted_inside_a_display("unused-label-display", "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\n\\begin{align}\n  c &= d \\label{eq:a} \\\\\n  e &= f \\label{eq:e}\n\\end{align}\n\\eqref{eq:e}\n\\end{document}\n", "unused-label", true, "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\n\\begin{align}\n  c &= d  \\\\\n  e &= f \\label{eq:e}\n\\end{align}\n\\eqref{eq:e}\n\\end{document}\n");
    dead_definition_before_a_def_is_a_safe_deletion("dead-definition", "\\documentclass{article}\n\\def\\x#1{[#1]}\n\\def\\x#1{(#1)}\n\\begin{document}\n\\x{a}\n\\end{document}\n", "dead-definition", false, "\\documentclass{article}\n\\def\\x#1{(#1)}\n\\begin{document}\n\\x{a}\n\\end{document}\n");
    unused_definition_deletes_the_whole_newcommand("unused-definition", "\\documentclass{article}\n\\newcommand*{\\unused}[2][d]{%\n  #1 and #2%\n}\n\\begin{document}\nx\n\\end{document}\n", "unused-definition", true, &format!("\\documentclass{{article}}\n{BODY}"));
    csname_becomes_the_etoolbox_command_for_its_role("csname", "\\documentclass{article}\n\\usepackage{etoolbox}\n\\expandafter\\def\\csname my@x\\endcsname{X}\n\\expandafter\\let\\csname my@y\\endcsname\\relax\n\\begin{document}\n\\csname my@x\\endcsname \\csname my@x\\endcsname\n\\end{document}\n", "primitive-tex-command", true, "\\documentclass{article}\n\\usepackage{etoolbox}\n\\csdef{my@x}{X}\n\\cslet{my@y}\\relax\n\\begin{document}\n\\csuse{my@x}\\csuse{my@x}%\n\\end{document}\n");
    /// Prefixes the `\expandafter` chain passes stay in front of the replacement, as TeX expands after a prefix.
    csname_keeps_the_prefixes_of_its_definition("csname-prefixes", "\\documentclass{article}\n\\usepackage{etoolbox}\n\\expandafter\\protected\\expandafter\\def\\csname my@p\\endcsname{P}\n\\long\\expandafter\\def\\csname my@l\\endcsname#1{#1}\n\\begin{document}\n\\csuse{my@p}\\csuse{my@l}{x}\n\\end{document}\n", "primitive-tex-command", true, "\\documentclass{article}\n\\usepackage{etoolbox}\n\\protected\\csdef{my@p}{P}\n\\long\\csdef{my@l}#1{#1}\n\\begin{document}\n\\csuse{my@p}\\csuse{my@l}{x}\n\\end{document}\n");
    microtype_is_loaded_before_the_document("microtype", format!("\\documentclass{{article}}\n\\begin{{document}}\n{}\n\\end{{document}}\n", PROSE.repeat(150)), "microtype-available", true, &format!("\\documentclass{{article}}\n\\usepackage{{microtype}}\n\\begin{{document}}\n{}\n\\end{{document}}\n", PROSE.repeat(150)));
}

#[test]
fn ot1_accents_load_t1_and_latin_modern() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\\"a\n\\end{document}\n";
    // Whether the run sees the `\\accent` is the rule's business, not the fix's.
    let analysis = Machine::analyze(
        source,
        None,
        &Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() },
    );
    if !satex::linter::lint(&analysis).iter().any(|r| r["code"] == "ot1-font-encoding") {
        return;
    }
    let fixed = fix("ot1", source, "ot1-font-encoding", true);
    check(
        &fixed,
        "\\documentclass{article}\n\\usepackage[T1]{fontenc}\n\\usepackage{lmodern}\n\\begin{document}\n\\\"a\n\\end{document}\n",
    );
}

fix_cases! {
    computer_modern_in_t1_loads_latin_modern("cm-t1", format!("\\documentclass{{article}}\n\\usepackage[T1]{{fontenc}}\n{BODY}"), "computer-modern-in-t1", true, &format!("\\documentclass{{article}}\n\\usepackage[T1]{{fontenc}}\n\\usepackage{{lmodern}}\n{BODY}"));
}

#[test]
fn dependency_file_gains_and_loses_packages() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\nx\n\\end{document}\n";
    let files = [("doc.tex", source), ("DEPENDS.txt", "hard latex\nhard xcolor\n")];
    let fixed = fix_files("depends-missing", &files, "missing-dependency", false, true);
    let depends = std::fs::read_to_string(fixed.dir.join("DEPENDS.txt")).unwrap();
    assert!(depends.starts_with("hard latex\nhard xcolor\nhard graphics\n"), "{depends}");
    assert!(fixed.remaining.is_empty(), "{:?}", fixed.remaining);
    drop(fixed);
    let fixed = fix_files("depends-unused", &files, "unused-dependency", true, true);
    let depends = std::fs::read_to_string(fixed.dir.join("DEPENDS.txt")).unwrap();
    assert_eq!(depends, "hard latex\n");
    assert!(fixed.remaining.is_empty(), "{:?}", fixed.remaining);
}

#[test]
fn edits_outside_the_project_are_never_offered() {
    if !installed() {
        return;
    }
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let dir = project("library", &[("doc.tex", "")]);
    let source = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\nx\n\\end{document}\n";
    let analysis = Machine::analyze(source, Some(&dir.join("doc.tex")), &cfg);
    let project = dir.canonicalize().unwrap();
    for record in satex::linter::lint(&analysis) {
        for edit in record.get("edits").and_then(|e| e.as_array()).into_iter().flatten() {
            let path = PathBuf::from(edit["path"].as_str().unwrap()).canonicalize().unwrap();
            assert!(path.starts_with(&project), "{record:?}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn lsp_positions_count_utf16_code_units() {
    let dir = project("lsp", &[("doc.tex", "é𝄞\\label{x}\n")]);
    let path = dir.join("doc.tex").display().to_string();
    let record: Record = serde_json::from_value(serde_json::json!({
        "code": "unused-label", "severity": "info", "message": "m", "fix": "delete", "path": path,
        "file": "doc.tex", "line": 1, "col": 3, "applicability": "safe",
        "edits": [{ "path": path, "start": { "line": 1, "col": 3 }, "end": { "line": 1, "col": 12 }, "replacement": "" }],
    }))
    .unwrap();
    let out: serde_json::Value = serde_json::from_str(&satex::queries::published::lsp(&[record])).unwrap();
    let action = &out[0]["codeActions"][0];
    let edit = action["edit"]["changes"].as_object().unwrap().values().next().unwrap()[0].clone();
    // `é` is one UTF-16 unit, `𝄞` two.
    assert_eq!(edit["range"]["start"], serde_json::json!({ "line": 0, "character": 3 }));
    assert_eq!(edit["range"]["end"], serde_json::json!({ "line": 0, "character": 12 }));
    assert_eq!(out[0]["diagnostics"][0]["range"]["start"]["character"], 3);
    assert_eq!(action["isPreferred"], true);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two safe fixes of one rule also come as one action applying both, for the rule and the whole file.
#[test]
fn lsp_offers_one_action_for_all_fixes_of_a_rule() {
    let dir = project("lsp-all", &[("doc.tex", "\\label{x}\n\\label{y}\n")]);
    let path = dir.join("doc.tex").display().to_string();
    let record = |line: u32| -> Record {
        serde_json::from_value(serde_json::json!({
            "code": "unused-label", "severity": "info", "message": "m", "fix": "delete", "path": path,
            "file": "doc.tex", "line": line, "col": 1, "applicability": "safe",
            "edits": [{ "path": path, "start": { "line": line, "col": 1 }, "end": { "line": line, "col": 10 }, "replacement": "" }],
        }))
        .unwrap()
    };
    let out: serde_json::Value =
        serde_json::from_str(&satex::queries::published::lsp(&[record(1), record(2)])).unwrap();
    let actions = out[0]["codeActions"].as_array().unwrap();
    let all = actions.iter().find(|a| a["data"]["scope"] == "rule").expect("a fix-all action");
    let edits = all["edit"]["changes"].as_object().unwrap().values().next().unwrap().as_array().unwrap();
    let file = actions.iter().filter(|a| a["data"]["scope"] == "all").count();
    assert_eq!((actions.len(), edits.len(), file), (4, 2, 1));
    let _ = std::fs::remove_dir_all(&dir);
}

/// `satex::linter::lint`'s findings of one `code` in a fresh project holding `doc.tex`. The caller removes the returned directory.
pub(crate) fn lint_codes(name: &str, source: &str, code: &str) -> (Vec<Record>, PathBuf) {
    lint_files(name, &[("doc.tex", source)], code)
}

/// What `code` reports on the `doc.tex` of `files`, and the folder they are in.
pub(crate) fn lint_files(name: &str, files: &[(&str, &str)], code: &str) -> (Vec<Record>, PathBuf) {
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let dir = project(name, files);
    let path = dir.join("doc.tex");
    let analysis = Machine::analyze(&std::fs::read_to_string(&path).unwrap(), Some(&path), &cfg);
    let records = satex::linter::lint(&analysis).into_iter().filter(|r| r["code"] == code).collect();
    (records, dir)
}

fix_cases! {
    /// ltcmd's `\\RenewDocumentCommand` leaves an unknown name undefined, so the fix changes the page and needs a review.
    renewing_an_unknown_document_command_becomes_new("not-defined-ltcmd", "\\documentclass{article}\n\\RenewDocumentCommand{\\foo}{m}{#1}\n\\begin{document}\nx\n\\end{document}\n", "not-defined", true, "\\documentclass{article}\n\\NewDocumentCommand{\\foo}{m}{#1}\n\\begin{document}\nx\n\\end{document}\n");
    stray_space_fires_and_is_fixed_by_appending_percent("stray-space", "\\documentclass{article}\n\\def\\x{a\n\\textbf{b}}\n\\begin{document}\n\\x\n\\end{document}\n", "stray-space", true, "\\documentclass{article}\n\\def\\x{a%\n\\textbf{b}}\n\\begin{document}\n\\x\n\\end{document}\n");
    /// A body whose `}` starts the next line gets it moved up, with trailing blanks.
    stray_space_before_a_closing_brace_moves_the_brace_up("stray-brace", "\\documentclass{article}\n\\def\\x{\\textbf{b}  \n  }\n\\begin{document}\n\\x z\n\\end{document}\n", "stray-space", true, "\\documentclass{article}\n\\def\\x{\\textbf{b}}\n\\begin{document}\n\\x z\n\\end{document}\n");
}

#[test]
fn stray_space_is_not_reported_when_every_line_ends_with_percent() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\newcommand{\\Weird}[3]{%\n  \\texttt{#1: #2}%\n  \\typeout{#3}%\n}\n\\begin{document}\n\\Weird{key}{value}{magic}\n\\end{document}\n";
    let (records, dir) = lint_codes("weird-ok", source, "stray-space");
    assert!(records.is_empty(), "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stray_space_fires_when_a_line_end_is_missing_its_percent() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\newcommand{\\Weird}[3]{%\n  \\texttt{#1: #2}\n  \\typeout{#3}%\n}\n\\begin{document}\n\\Weird{key}{value}{magic} more\n\\end{document}\n";
    let (records, dir) = lint_codes("weird-bad", source, "stray-space");
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0]["line"], 3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stray_space_follows_the_mode_the_space_is_read_in() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\def\\x{a\n\\textbf{b}}\n\\begin{document}\n\\x\n\\end{document}\n";
    let (records, dir) = lint_codes("stray-h", source, "stray-space");
    assert!(records.len() == 1 && records[0]["message"].as_str().unwrap().contains("inserts a space"), "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
    let source = "\\documentclass{article}\n\\def\\x{a\nb}\n\\begin{document}\n$\\x$\n\\end{document}\n";
    let (records, dir) = lint_codes("stray-m", source, "stray-space");
    assert!(records.is_empty(), "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A line end before `\end{center}` sets nothing (`\endtrivlist` `\unskip`s the space, as a `%` would).
/// Before more paragraph text it is a real space.
#[test]
fn stray_space_needs_material_after_it() {
    if !installed() {
        return;
    }
    let env = "\\newenvironment{nb}{%\n\\begin{center}\\fbox{x}}{%\n\\fbox{y}\n\\end{center}\n}\n";
    let doc = |body: &str| format!("\\documentclass{{article}}\n{env}\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let (records, dir) = lint_codes("stray-center", &doc("Text \\begin{nb}\\end{nb} after."), "stray-space");
    assert!(records.is_empty(), "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
    let inline = env.replace("\\begin{center}", "").replace("\\end{center}\n", "");
    let source = format!(
        "\\documentclass{{article}}\n{inline}\\begin{{document}}\nText \\begin{{nb}}\\end{{nb}}after.\n\\end{{document}}\n"
    );
    let (records, dir) = lint_codes("stray-inline", &source, "stray-space");
    let lines: Vec<_> = records.iter().map(|r| r["line"].as_u64().unwrap()).collect();
    assert_eq!(lines, [4], "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A document run with plain TeX (`% !TeX program = tex`) gets no primitive-tex-command; a LaTeX one still does.
#[test]
fn primitive_tex_command_is_latex_advice() {
    if !installed() {
        return;
    }
    let plain = "% !TeX program = tex\n\\def\\x{a\\hskip 1pt b}\\x\n\\end\n";
    crate::support::assert_lint(plain, "primitive-tex-command", 0);
    let latex = "\\documentclass{article}\n\\begin{document}\na\\hskip 1pt b\n\\end{document}\n";
    let found = satex::linter::lint(&crate::support::analyze_latex(latex));
    let hskip = found.iter().filter(|r| r["code"] == "primitive-tex-command" && r["line"] == 3);
    assert_eq!(hskip.count(), 1, "{found:?}");
}

#[test]
fn disable_next_line_suppresses_only_the_line_after_it() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n% satex-disable-next-line unused-label\n\\label{a}\n\\label{b}\nx\n\\end{document}\n";
    let (records, dir) = lint_codes("disable-next", source, "unused-label");
    let lines: Vec<_> = records.iter().map(|r| r["line"].as_u64().unwrap()).collect();
    assert_eq!(lines, vec![5], "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn disable_line_suppresses_only_its_own_trailing_line() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\label{a} % satex-disable-line unused-label\n\\label{b}\nx\n\\end{document}\n";
    let (records, dir) = lint_codes("disable-line", source, "unused-label");
    let lines: Vec<_> = records.iter().map(|r| r["line"].as_u64().unwrap()).collect();
    assert_eq!(lines, vec![4], "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn disable_enable_region_bounds_what_it_suppresses() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n% satex-disable unused-label\n\\label{a}\n% satex-enable unused-label\n\\label{b}\nx\n\\end{document}\n";
    let (records, dir) = lint_codes("disable-region", source, "unused-label");
    let lines: Vec<_> = records.iter().map(|r| r["line"].as_u64().unwrap()).collect();
    assert_eq!(lines, vec![6], "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn disable_file_suppresses_everywhere_in_the_file() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n% satex-disable-file unused-label\n\\begin{document}\n\\label{a}\n\\label{b}\nx\n\\end{document}\n";
    let (records, dir) = lint_codes("disable-file", source, "unused-label");
    assert!(records.is_empty(), "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unknown_suppress_code_is_a_warning() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n% satex-disable-next-line not-a-real-code\n\\label{a}\nx\n\\end{document}\n";
    let (records, dir) = lint_codes("disable-typo", source, "unknown-suppress-code");
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0]["name"], "unknown-suppress-code");
    assert!(records[0]["message"].as_str().unwrap().contains("`not-a-real-code`"), "{records:?}");
    assert_eq!(records[0]["severity"], "warning");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `\verb` and verbatim text do not give a `satex-disable-file` directive. A file printing one keeps its findings.
#[test]
fn a_directive_in_verbatim_or_verb_suppresses_nothing() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\begin{verbatim}\n% satex-disable-file\n\\end{verbatim}\n\\verb|% satex-disable-next-line| \\label{a}\nx\n\\end{document}\n";
    let (records, dir) = lint_codes("disable-verb", source, "unused-label");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(records.len(), 1, "{records:?}");
}

/// A `%` inside `\lstinline` is text: the directive after it on the line still counts.
#[test]
fn a_directive_after_an_inline_percent_counts() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{listings}\n\\begin{document}\n\\lstinline|50%| \\label{a} % satex-disable-line unused-label\nx\n\\end{document}\n";
    let (records, dir) = lint_codes("disable-after-inline", source, "unused-label");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(records.is_empty(), "{records:?}");
}

/// A magic comment counts only in the leading comment block; in the body or verbatim text it picks no engine.
#[test]
fn magic_comments_come_only_from_the_leading_comment_block() {
    use satex::plugins::magic::scan;
    let body = "\\documentclass{article}\n\\begin{document}\n% !TeX program = lualatex\n\\end{document}\n";
    assert!(scan(body).is_empty(), "{:?}", scan(body));
    let verb = "\\begin{verbatim}\n% !TeX program = lualatex\n\\end{verbatim}\n";
    assert!(scan(verb).is_empty());
    let lead = "% a note\n\n% !TeX program = lualatex\n\\documentclass{article}\n";
    assert_eq!(scan(lead).len(), 1);
}

/// Every code after a directive counts, comma or space separated, so none is dropped or left unchecked.
#[test]
fn a_directive_takes_every_code_of_its_list() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n% satex-disable-next-line not-a-code, unused-label\n\\label{a}\nx\n\\end{document}\n";
    let (labels, dir) = lint_codes("disable-list", source, "unused-label");
    assert!(labels.is_empty(), "{labels:?}");
    let (typo, dir2) = lint_codes("disable-list2", source, "unknown-suppress-code");
    let _ = (std::fs::remove_dir_all(&dir), std::fs::remove_dir_all(&dir2));
    assert_eq!(typo.len(), 1, "{typo:?}");
    assert!(typo[0]["message"].as_str().unwrap().contains("not-a-code"), "{typo:?}");
}

/// A separator with no digit after it ends the number: `$N_1,N_2$` lists
/// two names, it sets no `1,` newton.
#[test]
fn a_list_in_math_is_not_a_hand_set_quantity() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n$(N_1,N_2)$ and $(N_4,N_3)$\n\\end{document}\n";
    let (records, dir) = lint_codes("quantity-list", source, "hand-set-quantity");
    let _ = std::fs::remove_dir_all(dir);
    assert!(records.is_empty(), "{records:?}");
}

/// A quantity only some paths set may be one no real run sets, so it is left alone. Outside the conditional it is reported.
#[test]
fn a_quantity_set_on_only_some_paths_is_not_reported() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\ifnum\\pdfelapsedtime>5 a 3cm b\\fi\n\n c 2ms d\n\\end{document}\n";
    let (records, dir) = lint_codes("quantity-paths", source, "hand-set-quantity");
    let _ = std::fs::remove_dir_all(dir);
    assert_eq!(records.len(), 1, "{records:?}");
}

/// `want` as the installed siunitx spells a quantity: siunitx 2 (TeX Live 2019, no
/// `siunitx-v2.sty` beside it) has `\SI`, not `\qty`, so the fix writes that.
fn qty(want: &str) -> String {
    match crate::support::installed_file_has("siunitx-v2.sty", "") || !installed() {
        true => want.to_string(),
        false => want.replace("\\qty{", "\\SI{"),
    }
}

fix_cases! {
    hand_set_quantity_becomes_a_siunitx_call("hand-set-quantity", "\\documentclass{article}\n\\begin{document}\nA delay of 2ms and growth of 5\\%.\n\\end{document}\n", "hand-set-quantity", true, &qty("\\documentclass{article}\n\\usepackage{siunitx}\n\\begin{document}\nA delay of \\qty{2}{\\milli\\second} and growth of \\qty{5}{\\percent}.\n\\end{document}\n"));
    hand_set_quantity_rewrites_a_macro_that_holds_the_unit("hand-set-quantity-macro", "\\documentclass{article}\n\\newcommand{\\ms}{\\,\\mathrm{ms}}\n\\begin{document}\nA delay of \\(3\\ms\\).\n\\end{document}\n", "hand-set-quantity", true, &qty("\\documentclass{article}\n\\usepackage{siunitx}\n\\newcommand{\\ms}{\\,\\mathrm{ms}}\n\\begin{document}\nA delay of \\(\\qty{3}{\\milli\\second}\\).\n\\end{document}\n"));
}

/// Documents for typography lints that could disagree: quotes, dashes, ellipses, spacing, math shifts, italics, units.
/// `satex lint --fix` applies all fixes and re-lints until none is left. A contradiction shows as a fixpoint that
/// never settles (`apply::fixpoint` hits `MAX_ROUNDS`) or a finding still left with an edit.
const TYPOGRAPHY_MWES: &[(&str, &str)] = &[
    (
        "quotes",
        "This is a \"straight quote\" test and a \u{b4}wrong\u{b4} apostrophe.\n\
         He said 'no way to open this' wrongly and ``this closes' wrongly too.\n\
         He said \"it's over,\" she replied.",
    ),
    (
        "dashes-units",
        "Section 12-13 has a range, and pages 5-9 too.\n\
         A distance of 10-20 km and a temperature of -5-5 degrees.\n\
         Sizes are 640x480 and 1920x1080.\n\
         A quantity of 5 km and 3.5 kg.",
    ),
    (
        "ellipsis-math",
        "$$a_1 + a_2 + ... + a_n = b$$\n\
         Also $x = 1 + 2 + ...$ and $y = ...$.",
    ),
    (
        "spacing",
        "He works at the ABC. Next sentence starts here.\n\
         He arrived etc. and stayed the night.\n\
         See Figure 3 for details, and \\cite{foo} too.\n\
         Long words like \\LaTeX and \\TeX are fine.",
    ),
    ("italics", "The word na\\\"ive uses italics like \\textit{slanted} next to upright."),
];

#[test]
fn typography_fixes_introduce_nothing_new() {
    if !installed() {
        return;
    }
    for (name, body) in TYPOGRAPHY_MWES {
        let source =
            format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\cite{{foo}}\n\\end{{document}}\n");
        // `\cite{foo}` with no bibliography is unrelated here. Fixing must converge with no edit left attached.
        let files: &[(&str, &str)] = &[("doc.tex", &source)];
        let dir = project(name, files);
        let path = dir.join("doc.tex");
        let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
        let analysis = Machine::analyze(&source, Some(&path), &cfg);
        let select = |record: &Record| record["origin"] == "document";
        let outcome = crate::support::fixpoint(&analysis, &cfg, &select, true);
        assert!(
            outcome.rounds < apply::MAX_ROUNDS,
            "{name}: fixing never settled in {} rounds, so two rules cycle",
            apply::MAX_ROUNDS
        );
        let stuck: Vec<&Record> = outcome.remaining.iter().filter(|r| r.get("edits").is_some()).collect();
        assert!(stuck.is_empty(), "{name}: a fix left findings still offering an edit: {stuck:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A kernel command a package redefines (amsmath's `\[`) is a use of it
/// where the document writes it.
#[test]
fn a_redefined_kernel_command_in_use_keeps_its_package() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\n\\[ x \\]\n\\end{document}\n";
    assert_eq!(reported("unused-package-redefined", source, "unused-package"), 0);
}

/// A plain TeX document without `\bye` is told so and gets it appended; a
/// chapter, no document of its own, is not.
#[test]
fn missing_bye_is_appended() {
    if !installed() {
        return;
    }
    let (records, dir) = lint_codes("missing-bye", "% !TeX program = tex\nHello.\n", "missing-end");
    let replacement = records.first().and_then(|r| r["edits"][0]["replacement"].as_str().map(str::to_string));
    assert_eq!(replacement.as_deref(), Some("\\bye\n"), "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
    let (records, dir) = lint_codes("missing-bye-chapter", "\\section{Two}\nText.\n", "missing-end");
    assert!(records.is_empty(), "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A rule declares the best its fixes can be, and a finding the run doubts carries a weaker one.
/// Pins: `missing-end` declared a safe fix alone, and the unsafe one of an approximated run broke an invariant:
/// the whole rule stopped, `unread-document` withheld (pdftex runs this file to its `\end`).
#[test]
fn a_doubted_missing_end_keeps_its_rule_running() {
    if !installed() {
        return;
    }
    let source = "\\count2=\\pdfuniformdeviate 256\\relax \\catcode\\count2=\\pdfuniformdeviate 16\\relax\n\\def\\xA{1}\\def\\x#1{2}\\xdef\\out{\\xA|a%b}\n|\\string\\x}\n\\end\n";
    let (stopped, dir) = lint_codes("doubted-end", source, "unread-document");
    assert!(stopped.is_empty(), "a rule stopped: {stopped:?}");
    let _ = std::fs::remove_dir_all(&dir);
    let (doubted, dir) = lint_codes("doubted-end", source, "missing-end");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!doubted.is_empty(), "no `missing-end` to doubt: the rule that stopped did not run");
}

/// ConTeXt's kernel is not read: how its documents end and which category
/// codes they start with are not known, so neither is reported.
#[test]
fn a_context_document_is_not_held_to_latex_conventions() {
    if !installed() {
        return;
    }
    let source = "% !TeX program = context\n\\starttext\nHello\tthere.\n\\stoptext\n";
    for code in ["missing-end", "catcode-escapes-group"] {
        let (records, dir) = lint_codes(&format!("context-{code}"), source, code);
        assert!(records.is_empty(), "{code}: {records:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A category code left changed matters where the character is read later. Bug pinned: every unicode-math document
/// was warned about `⨽`, which the package sets and no document writes. What a package's command sets is what
/// it is for (shortvrb: `\\MakeShortVerb` holds until `\\DeleteShortVerb`), the document's own `\\catcode` is a slip
/// wherever it runs from.
#[test]
fn a_category_code_left_changed_is_reported_where_it_is_read() {
    if !installed() {
        return;
    }
    let own = "\\catcode`\\|=11";
    for (name, set, after, found) in [
        ("read", own, "a|b", 1),
        ("unread", own, "a b", 0),
        ("macro", "\\def\\bar{\\catcode`\\|=11 }\\bar", "a|b", 1),
        ("hook", "\\AtBeginDocument{\\catcode`\\|=11 }", "a|b", 1),
        ("package", "\\usepackage{shortvrb}\\MakeShortVerb{\\|}", "|a|", 0),
        ("wrapped", "\\usepackage{shortvrb}\\newcommand\\bar[1]{\\MakeShortVerb{#1}}\\bar{\\|}", "|a|", 0),
    ] {
        let source = format!("\\documentclass{{article}}\n{set}\n\\begin{{document}}\n{after}\n\\end{{document}}\n");
        let (records, dir) = lint_codes(&format!("catcode-{name}"), &source, "catcode-escapes-group");
        assert_eq!(records.len(), found, "{name}: {records:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A name a package defined is named with the package and its line. The message warns that renewing it changes
/// the package's uses (amsmath's `\text`, which `\newcommand{\text}` most often hits). The fix is one `\renewcommand`
/// action, shown as one button.
#[test]
fn a_package_s_command_is_named_with_its_package() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{amsmath}\n\\newcommand{\\text}[1]{#1}\n\\begin{document}\nx\n\\end{document}\n";
    let dir = project("already-defined-package", &[("doc.tex", source)]);
    let path = dir.join("doc.tex");
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(source, Some(&path), &cfg);
    let record =
        satex::linter::lint(&analysis).into_iter().find(|r| r["code"] == "already-defined").expect("a finding");
    let message = record["message"].as_str().unwrap_or_default();
    assert!(message.starts_with("\\text is already defined by amstext (amstext.sty:"), "{message}");
    assert!(message.contains("changes it where amstext uses it too"), "{message}");
    assert_eq!(record["fix"].as_str().unwrap_or_default(), "use `\\renewcommand{\\text}`", "{record:?}");
}

/// Without a LaTeX kernel (plain TeX has no `\(`) a math-only command in text goes in `$…$`.
/// Pins the fix writing `\(`, undefined there.
#[test]
fn math_command_in_plain_tex_takes_dollars() {
    if !installed() {
        return;
    }
    let fixed = fix("err-plain", "% !TeX program = tex\nLook at \\sum here.\n\\bye\n", "raised-error", true);
    assert_eq!(fixed.text, "% !TeX program = tex\nLook at $\\sum$ here.\n\\bye\n");
}

/// An article whose body is `body`.
fn article(body: &str) -> String {
    format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n")
}

// A replacement the fix writes must not change how the text around it reads.
fix_cases! {
    /// `\dots` before a letter reads on into `\dotsthen`: the control word is delimited, as it is
    /// before a space and at a line's end. Pins `Wait...then` becoming an undefined control sequence.
    an_inserted_control_word_is_delimited_before_a_letter("ellipsis-letter", article("Wait...then go.\nFoo... \nBar...\n"), "ellipsis-dots", true, &article("Wait\\dots{}then go.\nFoo\\dots{} \nBar\\dots{}\n"));
    /// Each `$$ ... $$` has its own opening and closing pair in the run, so two displays on one line become two.
    /// Pins `$$ a $$ $$ b $$` becoming one `\[ a $$ $$ b \]`.
    two_displays_on_one_line_are_two_fixes("shift-two", article("So $$ a $$ $$ b $$\n"), "math-shift-dollars", false, &article("So \\[ a \\] \\[ b \\]\n"));
}

// TeX's own errors, each with the edit that repairs it (`raised-error`): the fixed text runs and pdflatex accepts it.
fix_cases! {
    /// An argument that never closes is closed where its paragraph ends,
    /// before the `\end` that ends it here.
    runaway_argument_closes_at_the_paragraph_end("err-runaway", article("\\textbf{Note: the cache is warm.\n"), "raised-error", true, &article("\\textbf{Note: the cache is warm.}\n"));
    /// The argument is closed at its line's end first; the paragraph's end is the alternative.
    paragraph_ended_closes_at_the_line_end("err-par", article("\\textbf{Note: the cache\nis warm.\n\nNext.\n"), "raised-error", true, &article("\\textbf{Note: the cache}\nis warm.\n\nNext.\n"));
    /// Every group still open there closes, and a `}` in a comment is none.
    runaway_closes_every_open_group("err-nested", article("\\textbf{a \\emph{b % c}\n"), "raised-error", true, &article("\\textbf{a \\emph{b}} % c}\n"));
    /// TeX ignores a `}` that closes no group: deleting it is safe.
    extra_brace_is_deleted("err-brace", article("Some text} more.\n"), "raised-error", false, &article("Some text more.\n"));
    /// A script in text sets its nucleus and argument as a formula, one at a time, in LaTeX's `\(…\)`
    /// where the file has no formula of its own.
    math_only_tokens_become_formulas("err-dollar", article("Let x^{10}_i be and \\alpha too.\n"), "raised-error", true, &article("Let \\(x^{10}_i\\) be and \\(\\alpha\\) too.\n"));
    /// A formula's delimiters never split a word: a script inside one is the character meant as text.
    /// Pins `my_value` rewritten to `m\(y_v\)alue` by `--unsafe-fixes`.
    script_inside_a_word_is_escaped("err-underscore", article("The variable my_value is set once.\n"), "raised-error", true, &article("The variable my\\_value is set once.\n"));
    /// A math-only command in text becomes a formula with the arguments the run reads; the text around stays text.
    /// Pins "Let's look at an example \sum" (pdfTeX's `Missing $ inserted`) and `\frac{1}{2}` wrapped without its arguments.
    math_command_in_text_becomes_a_formula("err-sum", article("Let's look at an example \\sum here, \\frac{1}{2} too.\n"), "raised-error", true, &article("Let's look at an example \\(\\sum\\) here, \\(\\frac{1}{2}\\) too.\n"));
    /// A file that sets its formulas with `$` and never `\(` gets `$`: the project's own style.
    math_command_follows_a_dollar_file("err-sum-dollar", article("We have $x$ and \\alpha here.\n"), "raised-error", true, &article("We have $x$ and $\\alpha$ here.\n"));
    /// A command whose arguments the run cannot tell (`\sqrt` hands on through `\protect`) takes the
    /// `[…]` and `{…}` right after it, for a review. Pins `\(\sqrt\)[3]{x}`, a new error.
    math_command_with_unknown_arguments_takes_its_groups("err-sqrt", article("Roots \\sqrt[3]{x} here.\n"), "raised-error", true, &article("Roots \\(\\sqrt[3]{x}\\) here.\n"));
    /// The file's own spelling of formulas wins.
    math_follows_the_files_delimiters("err-paren", article("\\(a\\) and \\(b\\), then x_1.\n"), "raised-error", true, &article("\\(a\\) and \\(b\\), then \\(x_1\\).\n"));
    /// An `&` past the last column adds a column of the last one's kind.
    extra_tab_adds_a_column("err-tab", article("\\begin{tabular}{|l|c|}\na & b & c \\\\\n\\end{tabular}\n"), "raised-error", true, &article("\\begin{tabular}{|l|cc|}\na & b & c \\\\\n\\end{tabular}\n"));
    /// A row without its `\\` before a `\hline` puts the rule's `\noalign`
    /// in a cell (tex.web § 1129): the row ends before it.
    misplaced_noalign_ends_the_row("err-noalign", article("\\begin{tabular}{ll}\na & b \\\\\nc & d\n\\hline\n\\end{tabular}\n"), "raised-error", true, &article("\\begin{tabular}{ll}\na & b \\\\\nc & d\n\\\\ \\hline\n\\end{tabular}\n"));
    /// A `%` right after a number in prose is the percent sign; TeX read it as a comment
    /// and dropped the rest of the line without a word. Pins `50% in our tests` giving no findings.
    percent_after_a_number_is_escaped("pct", article("The rate rose by 50% in our tests.\n"), "unescaped-percent", true, &article("The rate rose by 50\\% in our tests.\n"));
    /// An `&` in running text is the character.
    misplaced_tab_is_escaped("err-amp", article("Text & here.\n"), "raised-error", true, &article("Text \\& here.\n"));
    /// Text after the preamble, with no `\begin{document}` anywhere, starts the document.
    missing_begin_document_is_inserted("err-begin", "\\documentclass{article}\nHello.\n\\end{document}\n", "raised-error", true, "\\documentclass{article}\n\\begin{document}\nHello.\n\\end{document}\n");
    /// Items outside a list go in an `itemize`, up to the `\end` after them.
    lonely_items_get_a_list("err-item", article("\\item a\n\n\\item b\n"), "raised-error", true, &article("\\begin{itemize}\n\\item a\n\n\\item b\n\\end{itemize}\n"));
    /// `\\` with no line to end: TeX drops it, and so does the fix.
    no_line_to_end_is_deleted("err-newline", article("\\\\ Start.\n"), "raised-error", false, &article("Start.\n"));
    /// The space it asks for is `\vspace`'s.
    no_line_to_end_with_space_becomes_vspace("err-newline-space", article("\\\\[1em] Start.\n"), "raised-error", true, &article("\\vspace{1em} Start.\n"));
    /// A length without a unit gets the `pt` TeX assumes.
    illegal_unit_gets_pt("err-unit", article("A\\vspace{3}\n\nB\n"), "raised-error", false, &article("A\\vspace{3pt}\n\nB\n"));
    /// `\csname` ends where TeX ends it, before the first command that does not expand.
    missing_endcsname_is_inserted("err-csname", article("\\csname foo\\relax\n"), "raised-error", false, &article("\\csname foo\\endcsname\\relax\n"));
    /// An undefined command one edit from a known one is respelled.
    undefined_command_is_respelled("err-undefined", article("\\textbff{x}\n"), "undefined-control-sequence", true, &article("\\textbf{x}\n"));
}

/// An argument that may end at its line or its paragraph gets both fixes: the line's, which `--fix` applies,
/// and the paragraph's as an alternative code action that no fix-all takes.
#[test]
fn runaway_offers_the_line_end_as_an_alternative() {
    if !installed() {
        return;
    }
    let (records, dir) = lint_codes("err-alt", &article("\\textbf{a\nb.\n\nc\n"), "raised-error");
    let record = records.first().expect("a raised error");
    assert!(record["fix"].as_str().unwrap().ends_with("line"), "{record:?}");
    let alternatives = record["alternatives"].as_array().expect("an alternative");
    assert_eq!(alternatives[0]["edits"][0]["start"], serde_json::json!({ "line": 4, "col": 3 }));
    let out: serde_json::Value = serde_json::from_str(&satex::queries::published::lsp(&records)).unwrap();
    let actions = out[0]["codeActions"].as_array().unwrap();
    assert_eq!(actions.iter().filter(|a| a["data"]["alternative"] == true).count(), 1);
    // a fix-all takes the first fix only
    let changes = |a: &serde_json::Value| {
        a["edit"]["changes"].as_object().unwrap().values().next().unwrap().as_array().unwrap().len()
    };
    assert!(actions.iter().filter(|a| !a["data"]["scope"].is_null()).all(|a| changes(a) == 1));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `}` that closes an argument is no runaway, and a verbatim `}` is not stray.
#[test]
fn balanced_and_verbatim_braces_get_no_brace_fix() {
    if !installed() {
        return;
    }
    let (records, dir) = lint_codes("err-verb", &article("\\textbf{a} \\verb|}| and \\texttt{\\}}\n"), "raised-error");
    assert!(records.is_empty(), "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

fix_cases! {
    /// A second script of one kind on a nucleus is TeX's `Double superscript`:
    /// the first scripted nucleus is braced, one reading of the formula.
    double_superscript_braces_the_first("err-double-sup", article("$x^{a}^3$ and $\\alpha_1 _2$\n"), "raised-error", true, &article("${x^{a}}^3$ and ${\\alpha_1} _2$\n"));
    /// The last column is copied with its argument.
    extra_tab_copies_a_column_with_its_width("err-tab-p", article("\\begin{tabular}{lp{2cm}}\na & b & c \\\\\n\\end{tabular}\n"), "raised-error", true, &article("\\begin{tabular}{lp{2cm}p{2cm}}\na & b & c \\\\\n\\end{tabular}\n"));
    /// `\right` inside an open `{`: TeX closes the group right before it.
    missing_brace_before_right_closes_the_group("err-right", article("$\\left( {a \\right)$\n"), "raised-error", false, &article("$\\left( {a }\\right)$\n"));
    /// A script with no argument before `$`: TeX inserts the group's `{` and `}` both, so a lone `}`
    /// (`$x^}$`, once a safe fix) leaves pdflatex's "Missing { inserted"; the pair goes in, for review.
    script_without_argument_gets_an_empty_group("err-sup", article("Let $x^$ be.\n"), "raised-error", true, &article("Let $x^{}$ be.\n"));
    /// `\end` inside an open `{`: closed before the `\end`, which runs the
    /// environment's end code outside the group, so a review.
    missing_brace_before_end_closes_the_group("err-end-group", article("\\begin{center}\n{\\bfseries x\n\\end{center}\n"), "raised-error", true, &article("\\begin{center}\n{\\bfseries x\n}\\end{center}\n"));
}

/// A display closed by one `$` is TeX's `Display math should end with $$` (tex.web § 1197), as in `\[ x $`.
/// A display closed whole, `$$` from a macro included, is fine. Bug pinned: the missing `$` was made up silently, and lint said "no findings".
#[test]
fn a_display_closed_by_one_dollar_is_an_error() {
    if !installed() {
        return;
    }
    let said = |name: &str, body: &str| {
        let (records, dir) = lint_codes(name, &article(body), "raised-error");
        let _ = std::fs::remove_dir_all(&dir);
        records.iter().filter(|r| format!("{r:?}").contains("Display math should end with $$")).count()
    };
    assert_eq!(said("display-bracket", "\\[ x $\nMore.\n"), 1);
    assert_eq!(said("display-dollars", "$$ x $\nMore.\n"), 1);
    assert_eq!(said("display-eqno", "$$ x \\eqno 1 $\nMore.\n"), 1);
    let whole = "\\[ x \\] $$ x $$ $$ x \\eqno 1 $$ \\def\\d{$$}\\d x \\d\n\\begin{equation} x \\end{equation}\n";
    assert_eq!(said("display-whole", whole), 0);
}

/// Scripts of both kinds, a script after `{}`, or after a space-separated
/// atom are no double script.
#[test]
fn single_scripts_per_nucleus_are_no_error() {
    if !installed() {
        return;
    }
    let (records, dir) =
        lint_codes("err-double-none", &article("$x^2_3$ $x_3^2$ $x^2{}^3$ $x^2 y^3$ ${x^2}^3$\n"), "raised-error");
    assert!(records.is_empty(), "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The paragraph-end fix of a runaway stops before a command that ends a paragraph through its own code
/// (`\section`, whose `\@startsection` runs `\par`), so bold text does not take the next heading. Bug pinned: the scan
/// saw only `\par`, unmatched `\end` and `}`. Now the run's `paragraph_enders` fact ends it. The second `\section`
/// never runs: the runaway swallows it, and TeX drops it.
#[test]
fn runaway_paragraph_fix_stops_before_a_heading() {
    if !installed() {
        return;
    }
    let (records, dir) =
        lint_codes("err-heading", &article("x\n\\section{A}\n\\textbf{a\nb\n\\section{B}\nc\n"), "raised-error");
    let record = records.first().expect("a raised error");
    let paragraph = &record["alternatives"][0]["edits"][0]["start"];
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(paragraph, &serde_json::json!({ "line": 6, "col": 2 }), "{record:?}");
}

fix_cases! {
    /// An open `itemize` at `\end{document}`: the fix closes it before the line. Pinned: the fix renamed
    /// `\end{document}` to `\end{itemize}`, and the document lost its end.
    an_open_list_at_the_document_s_end_is_closed_before_it("env-close", "\\documentclass{article}\n\\begin{document}\nText.\n\\begin{itemize}\n\\item one\n\\end{document}\n", "environment-mismatch", true, "\\documentclass{article}\n\\begin{document}\nText.\n\\begin{itemize}\n\\item one\n\\end{itemize}\n\\end{document}\n");
    /// A misspelled environment gets the nearest defined name. Pinned: no suggestion, and the lonely `\item` was wrapped in a new `itemize`.
    a_misspelled_environment_is_renamed("env-typo", "\\documentclass{article}\n\\begin{document}\n\\begin{itemze}\n\\item a\n\\end{itemize}\n\\end{document}\n", "undefined-environment", true, "\\documentclass{article}\n\\begin{document}\n\\begin{itemize}\n\\item a\n\\end{itemize}\n\\end{document}\n");
}

/// All unsafe fixes at once: deleting the unused `\label{s:a}` and turning `\ref{s:b}` into `\ref{s:a}` each hold alone,
/// not together. Pinned: one round applied both and left a dangling reference. A round that adds a new finding is undone,
/// and its gravest fix goes in alone.
#[test]
fn fixes_of_one_round_that_clash_go_in_one_at_a_time() {
    if !installed() {
        return;
    }
    let dir = project(
        "clash",
        &[(
            "doc.tex",
            "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{s:a} text \\ref{s:b}\n\\end{document}\n",
        )],
    );
    let path = dir.join("doc.tex");
    let source = std::fs::read_to_string(&path).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(&source, Some(&path), &cfg);
    let keep = |r: &Record| r["origin"] == "document";
    let outcome = crate::support::fixpoint(&analysis, &cfg, &keep, true);
    apply::write(&outcome).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\\label{s:a}") && text.contains("\\ref{s:a}"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The slow-preamble fix writes a `%&` line only once the format is dumped, since before it names a format TeX cannot find.
/// Pinned: the line went in on every `--fix --unsafe-fixes`. The message counts `\usepackage` lines only, never the class.
#[test]
fn a_format_line_waits_for_its_format() {
    if !installed() {
        return;
    }
    let dir = project(
        "fmt",
        &[(
            "doc.tex",
            "\\documentclass{article}\n\\usepackage{hyperref}\n\\usepackage{cleveref}\n\\begin{document}\nx\n\\end{document}\n",
        )],
    );
    let path = dir.join("doc.tex");
    let source = std::fs::read_to_string(&path).unwrap();
    let mut cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    // Preamble cost is the installation's (TeX Live 2019's hyperref reads fewer files). Any that is most of the build counts.
    cfg.lints.build_cost.tokens = 0;
    let analysis = Machine::analyze(&source, Some(&path), &cfg);
    let cost: Vec<Record> =
        satex::linter::lint(&analysis).into_iter().filter(|r| r["code"] == "preamble-cost").collect();
    assert!(!cost.is_empty(), "no preamble-cost finding");
    // The class is no `\usepackage`. Pinned: the count took it in.
    assert!(cost.iter().all(|r| r["message"].as_str().is_some_and(|m| m.starts_with("2 packages "))), "{cost:?}");
    assert!(cost.iter().all(|r| r.get("edits").is_none_or(|e| e.as_array().is_none_or(Vec::is_empty))), "{cost:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// An undefined name's fix offers the package that defines it, or one that defines all of that and more
/// (`\textcolor`: xcolor, never color). Pins the fix offering color for `\textcolor`, alone and then as a second choice.
#[test]
fn an_undefined_name_offers_the_wider_package_only() {
    if !installed() {
        return;
    }
    let (records, dir) = lint_codes("load-wider", &article("\\textcolor{red}{x}\n"), "undefined-control-sequence");
    let record = records.first().expect("an undefined name");
    assert_eq!(record["fix"], "load `xcolor`, which defines it", "{record:?}");
    assert!(record.get("alternatives").is_none(), "{record:?}");
    let _ = std::fs::remove_dir_all(dir);
    // graphics defines `\includegraphics` too, and reads `[width=…]` to the end of the file
    let (records, dir) = lint_codes(
        "load-call",
        &article("é \\includegraphics[width=1cm]{example-image}\n"),
        "undefined-control-sequence",
    );
    let record = records.first().expect("an undefined name");
    assert_eq!(record["fix"], "load `graphicx`, which defines it", "{record:?}");
    let _ = std::fs::remove_dir_all(dir);
    let (records, dir) = lint_codes("load-one", &article("\\lipsum[1]\n"), "undefined-control-sequence");
    let record = records.first().expect("an undefined name");
    assert_eq!(record["fix"], "load `lipsum`, which defines it", "{record:?}");
    assert!(record.get("alternatives").is_none(), "{record:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// A package offered for an undefined name must define it on load: pdfpages writes `\def\foo` only inside a macro body,
/// which the exports index took for a definition. Pins "load `pdfpages`" for `\foo`, after which pdflatex still failed (2026-12-17).
#[test]
fn an_undefined_name_offers_no_package_that_leaves_it_undefined() {
    if !installed() {
        return;
    }
    let (records, dir) = lint_codes("load-none", &article("\\foo\n"), "undefined-control-sequence");
    let record = records.first().expect("an undefined name");
    assert!(record["fix"].as_str().is_none_or(|f| !f.contains("pdfpages")), "{record:?}");
    let _ = std::fs::remove_dir_all(dir);
}

// A macro without arguments gains nothing from `\long`, but `\ifx` tells the meanings apart. Pins both ways to write one
// and the fix of each: `\long\def`, and `\newcommand` as kernels before November 2025 defined it (`\@yargd@f`), which made it `\long`.
fix_cases! {
    long_newcommand_without_arguments_gets_a_star("long-new", "\\documentclass{article}\n\\makeatletter\\long\\def\\@yargd@f#1#2{\\def\\reserved@a##1#1##2##{\\expandafter\\def\\expandafter#2\\reserved@b##1#1}\\l@ngrel@x\\reserved@a0##1##2##3##4##5##6##7##8##9###1}\\makeatother\n\\newcommand{\\ta}{x}\n\\begin{document}\n\\ta\n\\end{document}\n", "long-without-arguments", false, "\\documentclass{article}\n\\makeatletter\\long\\def\\@yargd@f#1#2{\\def\\reserved@a##1#1##2##{\\expandafter\\def\\expandafter#2\\reserved@b##1#1}\\l@ngrel@x\\reserved@a0##1##2##3##4##5##6##7##8##9###1}\\makeatother\n\\newcommand*{\\ta}{x}\n\\begin{document}\n\\ta\n\\end{document}\n");
    long_def_without_arguments_loses_its_prefix("long-def", "\\documentclass{article}\n\\long\\def\\tb{x}\n\\begin{document}\n\\tb\n\\end{document}\n", "long-without-arguments", false, "\\documentclass{article}\n\\def\\tb{x}\n\\begin{document}\n\\tb\n\\end{document}\n");
}

/// Macros that are not `\long`, take arguments, or are no document definition stay quiet: `\newcommand`
/// and `\newcommand*` (LaTeX News 42: never `\long` without arguments), `\newcommand` with `[1]`, a plain `\def`, a `\let` copy of a long macro, and the packages' own commands.
#[test]
fn long_without_arguments_flags_only_long_argumentless_macros_of_the_document() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{amsmath,hyperref}\n\\newcommand{\\ta}{x}\n\\long\\def\\tb{x}\n\\newcommand*{\\tc}{x}\n\\newcommand{\\td}[1]{#1}\n\\def\\te{x}\n\\let\\tf\\ta\n\\begin{document}\n\\ta\\tb\\tc\\td{x}\\te\\tf\n\\end{document}\n";
    let (records, dir) = lint_codes("long-quiet", source, "long-without-arguments");
    let lines: Vec<_> = records.iter().map(|r| r["line"].as_u64().unwrap()).collect();
    assert_eq!(lines, [4], "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `\\end{documnet}` is a misspelled `\\end{document}`: one fix, the right name. Pins the safe fix that appended
/// a second `\\end{document}` and left the typo, and a fix without "did you mean".
#[test]
fn a_misspelled_end_gets_its_name_back() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\nHello.\n\\end{documnet}\n";
    let (records, dir) = lint_codes("misspelled-end", source, "environment-mismatch");
    let _ = std::fs::remove_dir_all(dir);
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(records[0]["fix"], "did you mean `\\end{document}`?");
    assert!(records[0].contains_key("edits"), "{records:?}");
    let (records, dir) = lint_codes("misspelled-end-missing", source, "missing-end");
    let _ = std::fs::remove_dir_all(dir);
    assert!(records.iter().all(|r| !r.contains_key("edits")), "{records:?}");
}

/// A rule that knows the fix takes TeX's error over, so one fault is one finding, wherever the call stands
/// that raised it: in a macro's body, at the end of a beamer frame, or before the place TeX stops. Each error line
/// is pdflatex's. Pins: ltcmd's quoted `'\\x'`, a request inside a macro and a color in a frame stayed a bare `raised-error`,
/// and a color in an article was reported twice.
#[test]
fn a_specific_rule_takes_over_the_error_it_explains() {
    if !installed() {
        return;
    }
    let doc = |class: &str, preamble: &str, body: &str| {
        format!("\\documentclass{{{class}}}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
    };
    let frame = |body: &str| format!("\\begin{{frame}}{{T}}\n{body}\n\\end{{frame}}");
    for (name, source, line, code) in [
        (
            "ltcmd-new",
            doc("article", "\\NewDocumentCommand{\\ix}{m}{a#1}\\NewDocumentCommand{\\ix}{m}{b#1}", "\\ix{x}"),
            2,
            "already-defined",
        ),
        ("ltcmd-renew", doc("article", "\\RenewDocumentCommand{\\place}{m}{#1}", "x"), 2, "not-defined"),
        (
            "macro-load",
            doc("article", "\\newcommand\\need{\\usepackage{booktabs}}", "\\need"),
            4,
            "package-after-preamble",
        ),
        ("color", doc("article", "\\usepackage{xcolor}", "A \\textcolor{soil}{b}."), 4, "undefined-color"),
        ("frame-color", doc("beamer", "", &frame("A \\textcolor{soil}{b}.")), 5, "undefined-color"),
        ("stored-color", doc("beamer", "\\setbeamercolor{frametitle}{fg=soil}", &frame("A")), 2, "undefined-color"),
    ] {
        let dir = project(&format!("over-{name}"), &[("doc.tex", source.as_str())]);
        let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
        let found = satex::linter::lint(&Machine::analyze(&source, Some(&dir.join("doc.tex")), &cfg));
        let errors = found.iter().filter(|r| r["severity"] == "error");
        let errors: Vec<_> = errors.map(|r| (r["line"].as_u64(), r["code"].as_str())).collect();
        assert_eq!(errors, [(Some(line), Some(code))], "{name}: {found:?}");
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// `\\include` goes on without a missing file, so a chapter is gone and nothing stops. The kernel's `No file x.tex.`
/// is a finding. Pins "no findings" on it. A first run's `.aux` is none.
#[test]
fn a_missing_included_file_is_reported() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\tableofcontents\n\\include{nofile}\n\\end{document}\n";
    let (records, dir) = lint_codes("missing-include", source, "unresolved-file");
    let _ = std::fs::remove_dir_all(dir);
    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!((&records[0]["line"], &records[0]["name"]), (&4.into(), &"nofile.tex".into()), "{records:?}");
}

/// `\\verbatiminput` types `No file run1.log.` and goes on, so the listing is gone from the PDF (pdflatex log).
/// The document named that file, whatever its extension. A `.bbl` or an optional file a package asks for is
/// no gap. Pins: only `.tex` names were reported.
#[test]
fn a_file_the_document_names_is_reported_whatever_its_extension() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{verbatim}\n\\newcommand\\logfile[1]{\\verbatiminput{logs/#1.log}}\n\
                  \\typeout{No file extra.cfg.}\n\\begin{document}\n\\verbatiminput{logs/run1.log}\n\
                  \\logfile{two}\n\\verbatiminput{doc.bbl}\n\\end{document}\n";
    let (records, dir) = lint_codes("missing-listing", source, "unresolved-file");
    let _ = std::fs::remove_dir_all(dir);
    let found: Vec<_> = records.iter().map(|r| (r["line"].as_u64(), r["name"].as_str())).collect();
    assert_eq!(found, [(Some(6), Some("logs/run1.log")), (Some(7), Some("logs/two.log"))], "{records:?}");
}

/// `\cite{}` and `\cite{k,}` look up a key of no name: LaTeX warns, and the rule was silent as no
/// citation had a key to judge. A whole list of keys is fine.
#[test]
fn an_empty_citation_key_is_reported() {
    if !installed() {
        return;
    }
    let body =
        "A \\cite{}.\nB \\cite{k,}.\nC \\cite{k}.\n\\begin{thebibliography}{1}\\bibitem{k} K.\\end{thebibliography}\n";
    let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
    let (records, dir) = lint_codes("empty-cite", &source, "undefined-citation");
    let _ = std::fs::remove_dir_all(dir);
    let lines: Vec<_> = records.iter().map(|r| r["line"].as_u64().unwrap()).collect();
    assert_eq!(lines, [3, 4], "{records:?}");
}

/// mathtools builds `\MT_delim_abs_nostar:` for the document's `\abs`, not the author's fault.
/// A function the document names itself is still judged.
#[test]
fn a_name_a_package_builds_is_not_the_documents_signature() {
    if !installed() {
        return;
    }
    let of = |name: &str, preamble: &str| {
        let source = format!("\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\nA.\n\\end{{document}}\n");
        let (records, dir) = lint_codes(name, &source, "expl3-signature-mismatch");
        let _ = std::fs::remove_dir_all(dir);
        records.iter().map(|r| r["message"].to_string()).collect::<Vec<_>>()
    };
    assert_eq!(of("built-name", "\\usepackage{mathtools}\\DeclarePairedDelimiter\\abs{\\lvert}{\\rvert}"), [""; 0]);
    assert_eq!(of("own-name", "\\ExplSyntaxOn\\cs_new:Npn \\my_f:n #1#2 {#1#2}\\ExplSyntaxOff").len(), 1);
    // a test leaves its branches to `\\use_i:nn`
    let branches = "\\ExplSyntaxOn\\cs_new:Npn \\my_if:nTF #1 {\\if_int_odd:w #1~\\exp_after:wN\\use_i:nn\\else:\\exp_after:wN\\use_ii:nn\\fi:}\\ExplSyntaxOff";
    assert_eq!(of("branches", branches), [""; 0]);
}

/// A one-line preamble (`\documentclass{article}\begin{document}`) once got the package line after `\begin{document}`,
/// where LaTeX refuses it, and each fix round added a copy. The load now goes after the class's group, once.
#[test]
fn a_package_fix_on_a_one_line_preamble_lands_before_begin_document() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\\begin{document}\n\\section{Intro}\\label{sec:a}\nAs Section~\\ref{sec:a} shows.\n\\end{document}\n";
    let fixed = fix("one-line-preamble", source, "prefer-cleveref", true);
    assert_eq!(fixed.text.matches("\\usepackage{cleveref}").count(), 1, "{}", fixed.text);
    let load = fixed.text.find("\\usepackage{cleveref}").unwrap();
    assert!(load < fixed.text.find("\\begin{document}").unwrap(), "{}", fixed.text);
}

/// A file ending in `\bye` whose run does not end there (an unknown format) once gained a `\bye` per fix round.
/// The fix appends nothing the file already ends with.
#[test]
fn missing_end_fix_is_idempotent() {
    if !installed() {
        return;
    }
    let dir = project("bye-twice", &[("doc.tex", "\\hsize=300pt\nSee \\ref{a}.\n\\bye\n")]);
    let path = dir.join("doc.tex");
    let cfg = crate::support::config();
    let analysis = Machine::analyze(&std::fs::read_to_string(&path).unwrap(), Some(&path), &cfg);
    let keep = |_: &Record| true;
    apply::write(&crate::support::fixpoint(&analysis, &cfg, &keep, true)).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(text.matches("\\bye").count() <= 1, "{text}");
}

/// Any quoted name in an error was looked up as a TikZ name: amsmath's `\boxed` clashing with an environment got a
/// safe `\usetikzlibrary{…}`, inserted once per fix round. Only a pgf or TikZ error names a library.
#[test]
fn an_already_defined_error_names_no_tikz_library() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{amsmath}\n\\usepackage{xparse}\n\\NewDocumentEnvironment{boxed}{O{red} m}{#2:}{}\n\\begin{document} x \\end{document}\n";
    let (records, dir) = lint_codes("boxed-library", source, "raised-error");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(records.iter().all(|r| !format!("{r:?}").contains("usetikzlibrary")), "{records:?}");
}

/// `\ref` in a plain TeX file became `\def` through the spelling fix, a definition in place of a reference.
/// Names of three letters are one letter from too many others to guess.
#[test]
fn an_unknown_ref_is_not_renamed_to_def() {
    if !installed() {
        return;
    }
    let (records, dir) =
        lint_codes("ref-def", "% !TeX program = tex\nSee \\ref{a}.\n\\bye\n", "undefined-control-sequence");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!records.is_empty() && records.iter().all(|r| !format!("{r:?}").contains("\\\\def")), "{records:?}");
}

/// Message and fix text of each `code` finding of `body` under `preamble`, in an article.
fn told(name: &str, preamble: &str, body: &str, code: &str) -> Vec<(String, String)> {
    let source = format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let (records, dir) = lint_codes(name, &source, code);
    let _ = std::fs::remove_dir_all(&dir);
    let text = |v: Option<&serde_json::Value>| v.and_then(|v| v.as_str()).unwrap_or_default().to_string();
    records.iter().map(|r| (text(r.get("message")), format!("{r:?}"))).collect()
}

/// Some mistakes end in no error. The log has one warning, as pdflatex writes it for each row, and the
/// page lacks what was asked. Fault pinned: satex's run wrote the same warning and no rule passed it on. The rows
/// without a place have a warning that needs no answer (`b` is set as `bx`, a citation before BibTeX ran), or none.
#[test]
fn a_request_tex_only_warns_about_is_a_finding() {
    if !installed() {
        return;
    }
    let hyperref = "\\documentclass{article}\n\\usepackage{hyperref}\n";
    let tikz = "\\documentclass{article}\n\\usepackage{tikz}\n";
    let own = |provides: &str| {
        format!(
            "\\begin{{filecontents*}}[overwrite]{{ownbox.sty}}\n\\ProvidesPackage{{{provides}}}\n\\end{{filecontents*}}\n\
             \\documentclass{{article}}\n\\usepackage{{ownbox}}\n"
        )
    };
    let rows: [(String, &str, &[(u64, &str)]); 12] = [
        ("\\documentclass[a4,twocolumn]{article}\n".into(), "Text.", &[(1, "[a4]")]),
        // the document's own words
        (
            "\\documentclass{article}\n".into(),
            "\\typeout{LaTeX Font Warning: Font shape `OT1/cmr/bx/sc' undefined, using `OT1/cmr/bx/n' instead}",
            &[],
        ),
        ("\\documentclass[a4paper,twocolumn]{article}\n".into(), "Text~\\cite{later}.", &[]),
        (
            "\\documentclass{article}\n".into(),
            "\\textbf{\\textsc{One}} \\textbf{\\textsc{Two}}",
            &[(3, "`OT1/cmr/bx/sc`")],
        ),
        ("\\documentclass{article}\n\\usepackage[T1]{fontenc}\n".into(), "\\textsf{\\textbf{One}}", &[]),
        (format!("{hyperref}\\hypersetup{{pdfusetitle}}\n"), "Text.", &[(3, "`pdfusetitle'")]),
        (format!("{hyperref}\\hypersetup{{pdfauthor=A}}\n"), "Text.", &[]),
        (
            tikz.into(),
            "\\begin{tikzpicture}\\node[draw](a){A};\\end{tikzpicture}\n\
             \\begin{tikzpicture}\\node[draw](q){Q};\\draw(q)--(a);\\end{tikzpicture}",
            &[(5, "node ``a''"), (5, "node ``q''")],
        ),
        (
            tikz.into(),
            "\\begin{tikzpicture}\\node[draw](a){A};\\node[draw](q)at(2,0){Q};\\draw(q)--(a);\\end{tikzpicture}",
            &[],
        ),
        (own("own-box"), "Text.", &[(5, "`own-box'")]),
        (own("ownbox"), "Text.", &[]),
        // one name quoted twice is no package under another path
        (
            "\\begin{filecontents*}[overwrite]{twice.sty}\n\\PackageWarning{twice}{`twice' after `twice' is ignored}\n\
             \\end{filecontents*}\n\\documentclass{article}\n\\usepackage{twice}\n"
                .into(),
            "Text.",
            &[(5, "`twice' after")],
        ),
    ];
    for (i, (head, body, expected)) in rows.into_iter().enumerate() {
        let source = format!("{head}\\begin{{document}}\n{body}\n\\end{{document}}\n");
        let (found, dir) = lint_codes(&format!("ignored-{i}"), &source, "ignored-request");
        let _ = std::fs::remove_dir_all(&dir);
        let said = |r: &satex::queries::query::Record| {
            (r["line"].as_u64().unwrap_or(0), r["message"].as_str().unwrap_or("").to_string())
        };
        let found: Vec<(u64, String)> = found.iter().map(said).collect();
        let same =
            found.len() == expected.len() && found.iter().zip(expected).all(|(f, e)| f.0 == e.0 && f.1.contains(e.1));
        assert!(same, "row {i}: {found:?}");
    }
}

/// PdfTeX warns `name{atlas} has been referenced but does not exist` only in the log, and the link leads
/// to page 1. Fault pinned: the run read `\\pdfdest` and dropped the name. A target anywhere, a heading's own place
/// and a name another command or key may turn into a place (`\\place{atlas}`) are quiet.
#[test]
fn a_link_to_a_place_nothing_makes_is_reported() {
    if !installed() {
        return;
    }
    let rows = [
        ("See \\hyperlink{atlas}{the atlas note}.", 1),
        ("See \\hyperlink{atlas}{it}. \\hypertarget{atlas}{Here}.", 0),
        ("See \\hyperlink{atls}{it}. \\hypertarget{atlas}{Here}.", 1),
        ("\\section{A} See \\hyperlink{section.1}{it}.", 0),
        ("See \\hyperlink{atlas}{it}. \\place{atlas}.", 0),
        // whichever command makes the link, with a name the document typed
        ("See \\jump{atlas}. \\hypertarget{maps}{Here}.", 1),
        ("See \\jump[y]{atls}. \\hypertarget{atlas}{Here}.", 1),
        ("See \\jump{atlas}. \\hypertarget{atlas}{Here}.", 0),
        ("See \\made{x}. \\hypertarget{maps}{Here}.", 1),
        ("See \\made{x}. \\hypertarget{sec-x}{Here}.", 0),
        ("\\let\\link\\hyperlink See \\link{atlas}{it}. \\hypertarget{maps}{Here}.", 1),
        ("\\label{a} See \\pageref{a}, \\hyperpage{3} and \\ref{a}.", 0),
        ("See \\href{other.pdf}{it}.", 0),
    ];
    for (i, (body, expected)) in rows.into_iter().enumerate() {
        let preamble = "\\usepackage{hyperref}\n\\newcommand\\place[1]{#1}\n\\newcommand\\jump[2][x]{\\hyperlink{#2}{there}}\n\\newcommand\\made[1]{\\hyperlink{sec-#1}{there}}\n";
        let found = told(&format!("anchor-{i}"), preamble, body, "missing-anchor");
        assert_eq!(found.len(), expected, "{body}: {found:?}");
        assert!(expected == 0 || body.contains("atls") == found[0].1.contains("did you mean `atlas`"), "{found:?}");
    }
}

/// A rule that reads TeX's messages must know who wrote them. The same words in the document's own
/// `\typeout`, `\message` or `\PackageWarning` are no fault of the document. Fault pinned: the words alone decided.
#[test]
fn a_message_the_document_types_is_no_finding() {
    if !installed() {
        return;
    }
    let heads = "\\usepackage{hyperref}\n\\usepackage{graphicx}\n\\usepackage{cleveref}\n\\usepackage{glossaries}\n\
                 \\newcommand\\say[1]{\\typeout{#1}}\n";
    let rows = [
        ("undefined-glossary-entry", "Glossary entry `duck' has not been defined.", "\\gls{duck}"),
        ("missing-graphic", "LaTeX Error: File `duck' not found.", "\\includegraphics{duck}"),
        (
            "pdf-string-drops",
            "Token not allowed in a PDF string (Unicode): removing `duck'",
            "\\section{The $\\alpha$ case}",
        ),
        (
            "undefined-cref-format",
            "cref reference format for label type `duck' undefined",
            "\\crefalias{section}{duck}\\section{A}\\label{a}\\cref{a}",
        ),
        ("undefined-environment", "LaTeX Error: Environment duck undefined.", "\\begin{duck}x\\end{duck}"),
    ];
    for (i, (code, words, fault)) in rows.into_iter().enumerate() {
        let bodies = [
            (format!("\\typeout{{{words}}}x"), 0),
            (format!("\\say{{{words}}}x"), 0),
            (format!("\\message{{{words}}}x"), 0),
            (format!("\\PackageWarningNoLine{{mine}}{{{words}}}x"), 0),
            (fault.to_string(), 1),
        ];
        for (body, expected) in bodies {
            let found = told(&format!("typed-message-{i}"), heads, &body, code);
            assert_eq!(!found.is_empty() as usize, expected, "{code} {body}: {found:?}");
        }
    }
}

/// Both faults pass TeX in silence and only show on the page. A left-out `o` argument holds `-NoValue-`
/// (usrguide), which pdflatex prints for `\pair{x}`. `\@title` without `\makeatletter` is `\@` and five letters
/// (tex.web § 354), so the page says `title`. Fault pinned: no rule read either.
#[test]
fn a_marker_or_an_internal_name_on_the_page_is_reported() {
    if !installed() {
        return;
    }
    let pair = "\\NewDocumentCommand{\\pair}{o m}{[#1] #2}\n";
    let tested = "\\NewDocumentCommand{\\pair}{o m}{\\IfNoValueTF{#1}{}{[#1] }#2}\n";
    let rows = [
        ("printed-no-value", pair, "The pair is \\pair{x} here.", 1),
        ("printed-no-value", pair, "The pair is \\pair[y]{x} here.", 0),
        ("printed-no-value", tested, "The pair is \\pair{x} here.", 0),
        ("printed-no-value", "", "The marker is \\texttt{-NoValue-}, or -NoValue- in prose.", 0),
        // a required argument left out prints it too, after TeX's own error
        ("printed-no-value", "\\NewDocumentCommand\\at{r()}{(#1)}", "Read \\at x here.", 0),
        ("at-outside-makeatletter", "\\title{T}\n\\newcommand\\head{\\@title}\n", "The head is \\head.", 1),
        ("at-outside-makeatletter", "\\title{T}\n", "They work at NASA\\@. The title is long.", 0),
        (
            "at-outside-makeatletter",
            "\\title{T}\n\\makeatletter\n\\newcommand\\head{\\@title}\n\\makeatother\n",
            "The head is \\head.",
            0,
        ),
    ];
    for (i, (code, preamble, body, expected)) in rows.into_iter().enumerate() {
        let found = told(&format!("on-the-page-{i}"), preamble, body, code);
        assert_eq!(found.len(), expected, "{code} {preamble}{body}: {found:?}");
    }
}

/// After an abandoned call a `}` may close the argument the author opened: no fix deletes it.
/// Bug: `--fix` removed it.
#[test]
fn no_fix_deletes_a_brace_a_runaway_call_left_over() {
    if !installed() {
        return;
    }
    let found = told("runaway-brace", "\\newcommand*\\s[1]{[#1]}\n", "\\s{a\n\nb}", "raised-error");
    assert!(found.iter().any(|(m, _)| m.starts_with("Too many")), "{found:?}");
    assert!(found.iter().all(|(_, r)| !r.contains("closes no group")), "{found:?}");
}

/// An error a macro raises is no place for a safe edit in the document. `\verb` in an argument ends its group
/// itself, so no `}` belongs before the `_` it read, and a library makes `initial` set its text. Both changed the page
/// of a document of 2026-12-24 as safe fixes.
#[test]
fn an_error_inside_a_macro_gets_no_safe_edit() {
    if !installed() {
        return;
    }
    let verb = told("verb-moving", "", "\\section{By \\verb|a_b|.}", "raised-error");
    assert!(!verb.is_empty(), "no error raised: the `all` below checks nothing");
    assert!(verb.iter().all(|(_, r)| !r.contains("close the group")), "{verb:?}");
    let key = told("tikz-key", "\\usepackage{tikz}\n", "\\tikz\\node[initial] {a};", "raised-error");
    let library = |(_, r): &&(String, String)| r.contains("which declares it");
    assert!(key.iter().filter(library).all(|(_, r)| r.contains("\"unsafe\"")), "{key:?}");
    assert_eq!(key.iter().filter(library).count(), 1, "{key:?}");
}

/// A definition that only comes later is no definition in a group. Bug: a later use was named as one.
#[test]
fn a_later_definition_is_not_called_group_local() {
    if !installed() {
        return;
    }
    let found = told("later-def", "", "\\insec\n\\def\\insec{1}\n\\insec", "undefined-control-sequence");
    assert!(found[0].0.contains("only later, at line 4"), "{found:?}");
}

/// A database that is not there stops BibTeX, and so does a `\bibliography` with no style. Bug: neither was said.
#[test]
fn a_bibliography_the_build_fails_on_is_reported() {
    if !installed() {
        return;
    }
    let body = "\\cite{k}\n\\bibliography{nosuchfile}";
    assert_eq!(told("no-db", "", body, "missing-database").len(), 1);
    assert_eq!(told("no-style", "", body, "missing-bibliography-style").len(), 1);
    let styled = "\\bibliographystyle{plain}\n\\cite{k}\n\\bibliography{nosuchfile}";
    assert!(told("styled", "", styled, "missing-bibliography-style").is_empty());
    // revtex chooses its own, which a `plain` of ours would override
    let revtex =
        "\\documentclass[aps]{revtex4-2}\n\\begin{document}\n\\cite{k}\n\\bibliography{nosuchfile}\n\\end{document}\n";
    let (records, dir) = lint_codes("revtex", revtex, "missing-bibliography-style");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(records.is_empty(), "{records:?}");
}

/// The environment `\renewenvironment` names is no near name of itself.
#[test]
fn an_unknown_renewed_environment_is_not_suggested_for_itself() {
    if !installed() {
        return;
    }
    let found = told("renew-env", "\\renewenvironment{nope}{(}{)}\n", "x", "undefined-environment");
    assert!(!found.is_empty() && found.iter().all(|(_, r)| !r.contains("did you mean `nope`")), "{found:?}");
}

/// In `\\footnote{up by 12% over 2019.}` the comment takes the `}`, so TeX looks for the argument's end up to
/// the end of the file (pdflatex: "File ended while scanning use of \\@footnotetext") and sets nothing. The `%` is the
/// cause and is named beside the runaway. Pins: only a digit the run had set was looked at. A comment in a call that
/// closes, or one of another paragraph, is meant.
#[test]
fn a_percent_that_takes_an_arguments_brace_is_named() {
    if !installed() {
        return;
    }
    for (name, body, lines) in [
        ("foot", "Text.\\footnote{Up by 12% over 2019.}\nMore.", vec![3]),
        ("next", "\\emph{rise by\nsome 12% over 2019} there.", vec![4]),
        ("closed", "\\penalty 100% note}\n\\emph{a}", vec![]),
        ("apart", "\\footnote{a\n\n\\penalty 100% b}", vec![]),
    ] {
        let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
        let (records, dir) = lint_codes(&format!("percent-{name}"), &source, "unescaped-percent");
        let _ = std::fs::remove_dir_all(dir);
        let found: Vec<_> = records.iter().filter_map(|r| r["line"].as_u64()).collect();
        assert_eq!(found, lines, "{name}: {records:?}");
    }
}

/// Declaring a variable and then setting it is how expl3 works, whatever its empty value is.
#[test]
fn an_expl3_declaration_is_no_dead_definition() {
    if !installed() {
        return;
    }
    let body = "\\ExplSyntaxOn\\seq_new:N \\g_a_seq \\seq_gset_split:Nnn \\g_a_seq {,} {a,b}\n\
                \\fp_new:N \\g_a_fp \\fp_gset:Nn \\g_a_fp {2} \\seq_use:Nn \\g_a_seq {;} \\fp_use:N \\g_a_fp\\ExplSyntaxOff";
    let found = told("declared", "", body, "unused-definition");
    assert!(found.iter().all(|(m, _)| !m.contains("redefined")), "{found:?}");
}

/// An expl3 definer is `\long` by its name: the way out is its `_nopar` form, not a `\long` to drop.
#[test]
fn a_long_expl3_function_is_offered_its_nopar_form() {
    if !installed() {
        return;
    }
    let preamble = "\\ExplSyntaxOn\n\\cs_new:Npn \\my_hi: { hi }\n\\ExplSyntaxOff\n";
    let found = told("nopar", preamble, "\\ExplSyntaxOn\\my_hi:\\ExplSyntaxOff", "long-without-arguments");
    assert!(found[0].1.contains("cs_new_nopar:Npn"), "{found:?}");
}

/// A word of `wrong-dash.except` with several hyphens is left alone. Bug: it was compared up to the next one.
#[test]
fn a_listed_spelling_with_two_runs_of_hyphens_is_kept() {
    if !installed() {
        return;
    }
    let told = |text| told("dashes", "", text, "wrong-dash");
    assert!(!told("The pages 3-7.").is_empty(), "the rule says nothing at all");
    assert!(told("The Birch--Swinnerton-Dyer conjecture.").is_empty());
}

/// `Appendix~\ref` names what an appendix label counts, as `Chapter~\ref` does a chapter's.
#[test]
fn an_appendix_reference_is_not_bare() {
    if !installed() {
        return;
    }
    let told = |lead: &str| {
        let body = format!("\\appendix\n\\section{{Extra}}\\label{{a}}\nSee {lead}\\ref{{a}}.");
        told("appendix", "", &body, "bare-reference")
    };
    assert!(!told("").is_empty(), "the rule says nothing at all");
    assert!(told("Appendix~").is_empty());
}

/// A load in a list is reported at its name, and the fix says so.
#[test]
fn a_redundant_load_in_a_list_points_at_its_name() {
    if !installed() {
        return;
    }
    let found = told("listed", "\\usepackage{tabularx,array}\n", "x", "redundant-package-load");
    assert!(found[0].1.contains("from this list") && found[0].1.contains("Number(22)"), "{found:?}");
}

/// The `$` TeX inserted for an earlier error is no written one: no other `$` is blamed for it.
#[test]
fn an_inserted_dollar_blames_no_written_one() {
    if !installed() {
        return;
    }
    let text = "Costs $5 and $10 in total.\nSee a_b now.";
    assert!(!told("inserted", "", text, "raised-error").is_empty(), "TeX inserts no `$` here");
    let found = told("inserted", "", text, "math-still-open");
    assert!(found.is_empty(), "{found:?}");
    // TeX's `$` opened the formula on the line the paragraph ends on; `\@ undefined` in the preamble opens one that
    // only a package's `\par` ends.
    for (name, preamble, body) in
        [("same-line", "", "See a_b now.\\par"), ("preamble", "\\usepackage{graphicx}\n\\@ifundefined{u}{}{}\n", "x")]
    {
        let found = told(name, preamble, body, "math-still-open");
        assert!(found.is_empty(), "{name}: {found:?}");
    }
}

/// `\end{document}` swallowed by an open argument is there: a second one helps nobody.
#[test]
fn a_swallowed_ending_is_not_appended_again() {
    if !installed() {
        return;
    }
    let ran = told("swallowed", "", "$\\frac{1 and text.", "raised-error");
    assert!(!ran.is_empty(), "the argument swallows nothing");
    let found = told("swallowed", "", "$\\frac{1 and text.", "missing-end");
    assert!(found.is_empty(), "{found:?}");
}

/// What a rule says of prose, by body: each part must stand in the only finding, none means the rule is silent.
/// Pins the smaller findings of the review of 2026-12-24: `,,` that T1 sets as `„` was a doubled comma before a word
/// and an unmatched quote, the word before a `\ref` was not seen on the line above, `1 quotation marks`, `$\sin{} x$`,
/// and spaces called safe to delete that keep two words apart. The truth review of the same day: `\frenchspacing` set
/// on the way was judged by its last value, `\O rsta` and `\glqq Wort` lost a space on purpose, `$H_2O$` sets as
/// meant, `1) … 2)` needs no opening bracket, and what a macro hides (a link, a footnote, a space at its end) counts.
#[test]
fn prose_rules_read_ligatures_lines_and_neighbours() {
    if !installed() {
        return;
    }
    let t1 = "\\usepackage[T1]{fontenc}\n\\usepackage{lmodern}\n";
    let fig =
        |before: &str| format!("{before}\\ref{{f:a}}.\n\\begin{{figure}}\\caption{{A}}\\label{{f:a}}\\end{{figure}}");
    let german = "Er sagte ,,deutsch`` und <<franz>> und !`Hola!";
    let spc = "\\newcommand{\\spc}{\n  word}\n";
    let french = "As etc. and so on.\n\n\\frenchspacing\nAs etc. and more.";
    let ngerman = "\\usepackage[T1]{fontenc}\n\\usepackage[ngerman]{babel}\n";
    let org = "\\newcommand\\org{NASA}\n";
    let aside = "\\newcommand\\aside[1]{\\footnote{#1}}\n";
    let badge = "\\newcommand\\badge{new }\n";
    let href = "\\usepackage{hyperref}\n\\newcommand\\site[2]{\\href{#2}{#1}}\n";
    let verbatim = "{\\begin{verbatim}\nx\n\\end{verbatim}}";
    let rows: Vec<(&str, &str, String, &str, &[&str])> = vec![
        ("low-space", t1, german.into(), "space-before-punctuation", &[]),
        ("low-double", t1, german.into(), "doubled-punctuation", &[]),
        ("low-quote", t1, german.into(), "quote-direction", &[]),
        ("ot1-double", "", "Hello,, there.".into(), "doubled-punctuation", &["`,,`"]),
        ("spaced-comma", "", "Hello , there.".into(), "space-before-punctuation", &["unsafe"]),
        ("line-bare", "", fig("In Table\n"), "bare-reference", &[]),
        ("line-name", "", fig("In Table\n"), "reference-name-mismatch", &["\"line\": Number(3)", "\"col\": Number(4)"]),
        ("bare", "", fig("As in "), "bare-reference", &["f:a"]),
        ("one-mark", "", "He said ``one once.".into(), "csquotes-available", &["1 quotation mark by hand"]),
        ("operator", "", "We have $sin x$.".into(), "math-operator-name", &["\"replacement\": String(\"\\\\sin\")"]),
        (
            "operator-joined",
            "",
            "We have $sinx$ and $sin2$.".into(),
            "math-operator-name",
            &["\"replacement\": String(\"\\\\sin\")"],
        ),
        ("apart", spc, "A\\spc{} b".into(), "stray-space", &["unsafe"]),
        ("beside", spc, "A \\spc{} b".into(), "stray-space", &["\"safe\""]),
        // a paragraph's start: `\[` sets another first line than `$$`, so the text moves (pdflatex)
        ("display-start", "", "So\n\n$$ a $$".into(), "math-shift-dollars", &["\"unsafe\""]),
        ("display-in-line", "", "So $$ a $$ on.".into(), "math-shift-dollars", &["\"safe\""]),
        // a kern between two spaces, or at a cell's end, keeps a space (tex.web §§ 354, 1105)
        ("kern-spaces", "", "So a \\/ b.".into(), "zero-italic-correction", &["\"unsafe\""]),
        (
            "kern-cell",
            "",
            "\\begin{tabular}{l}a \\/\\\\\\end{tabular}".into(),
            "zero-italic-correction",
            &["\"unsafe\""],
        ),
        ("kern-before-word", "", "So a \\/b.".into(), "zero-italic-correction", &["\"safe\""]),
        // tex.web § 1034: each period asks its own `\sfcode`
        ("french-later", "", french.into(), "sentence-spacing", &["\"line\": Number(3)"]),
        ("french-group", "", "{\\frenchspacing As etc. and so on.}".into(), "sentence-spacing", &[]),
        ("macro-capitals", org, "We asked \\org. They left.".into(), "sentence-spacing", &["\"line\": Number(4)"]),
        ("macro-capitals-at", org, "We asked \\org\\@. They left.".into(), "sentence-spacing", &[]),
        ("letter-command", "", "In \\O rsta we met.".into(), "command-terminated-space", &[]),
        ("quote-opens", ngerman, "Er sagte \\glqq Wort\\grqq{} dazu.".into(), "command-terminated-space", &[]),
        ("word-command", "", "In \\TeX we trust.".into(), "command-terminated-space", &["\\TeX"]),
        ("script-number", "", "We have $x_12$.".into(), "math-script-braces", &["`_12`", "\"warning\""]),
        ("script-decimal", "", "We have $x^1.5$.".into(), "math-script-braces", &["`^1.5`", "\"warning\""]),
        ("script-letters", "", "We have $x_ij$.".into(), "math-script-braces", &["`_ij`", "\"info\""]),
        ("script-formula", "", "We have $H_2O + x^2y$.".into(), "math-script-braces", &[]),
        ("dash-minus", "", "It was cooled to -40 degrees.".into(), "wrong-dash", &["minus sign"]),
        ("dash-code", "", "The value $-40$, part ab-40, \\texttt{-4} and 1--4.".into(), "wrong-dash", &[]),
        ("factor", "", "It is 2x larger.".into(), "dimension-times", &["`2x`"]),
        ("factor-not", "", "At 0x41, x2 and $2x$ it ends.".into(), "dimension-times", &[]),
        ("german-marks", ngerman, "Das ``Wort'' ist alt.".into(), "wrong-quote-character", &["ngerman opens with"]),
        ("german-right", ngerman, "Das \"`Wort\"' und ,,Wort`` sind alt.".into(), "wrong-quote-character", &[]),
        ("german-abbr", ngerman, "Wir meinen z.B. den Speicher.".into(), "abbreviation-space", &["`z.B.`"]),
        ("german-thin", ngerman, "Wir meinen z.\\,B. den von J.S. Bach.".into(), "abbreviation-space", &[]),
        ("english-abbr", "", "We mean it, e.g. the store.".into(), "abbreviation-space", &[]),
        ("dash-names", "", "The Berlin--Hamburg line.".into(), "wrong-dash", &[]),
        ("dash-words", "", "A well--known line.".into(), "wrong-dash", &["en-dash between letters"]),
        ("t1-double", t1, "Hello,, there.".into(), "doubled-punctuation", &["opening quotation mark"]),
        ("labels", "", "We go 1) up and 2) down.".into(), "unbalanced-brackets", &[]),
        ("one-closer", "", "We go 1) up and down.".into(), "unbalanced-brackets", &["`)`"]),
        ("accent-labels", "", "We go é) up and ê) down.".into(), "unbalanced-brackets", &[]),
        ("accent-closer", "", "We go é) up and down.".into(), "unbalanced-brackets", &["`)`"]),
        ("verbatim-group", "", verbatim.into(), "ignored-verbatim-tail", &[]),
        ("aside", aside, "Word \\aside{x} more.".into(), "space-before-command", &["\\aside"]),
        ("badge", badge, "It is \\badge, yes.".into(), "space-before-punctuation", &["the text of `\\badge` ends"]),
        ("badge-word", badge, "It is \\badge yes.".into(), "space-before-punctuation", &[]),
        ("url-slashes", href, "\\href{http:/example.org}{x}".into(), "malformed-url", &["no `//`"]),
        ("url-passed", href, "\\site{x}{http:/example.org}".into(), "malformed-url", &["\"line\": Number(5)"]),
        ("url-passed-fine", href, "\\site{x}{http://example.org}".into(), "malformed-url", &[]),
    ];
    crate::support::table(
        &rows,
        |r| r.0,
        |(name, preamble, body, code, want)| {
            let found = told(&format!("prose-{name}"), preamble, body, code);
            let ok = found.len() == usize::from(!want.is_empty())
                && want.iter().all(|w| found.iter().all(|(m, r)| m.contains(w) || r.contains(w)));
            (!ok).then(|| format!("{code} wants {want:?}: {found:?}"))
        },
    );
}

/// Two colors of one value are two names: the fix changes the one the text was set in. Pins the unsafe fix of
/// `low-contrast-color` writing the new value into `same`, which only fills a box, and then into `mine` too.
#[test]
fn a_pale_color_is_changed_by_the_name_that_set_it() {
    if !installed() {
        return;
    }
    let source = |mine: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage{{xcolor}}\n\\definecolor{{mine}}{{rgb}}{{{mine}}}\n\\definecolor{{same}}{{rgb}}{{0,1,0}}\n\\begin{{document}}\nText \\textcolor{{mine}}{{m}} \\colorbox{{same}}{{box}}\n\\end{{document}}\n"
        )
    };
    let fixed = fix("pale-name", &source("0,1,0"), "low-contrast-color", true);
    let _ = std::fs::remove_dir_all(&fixed.dir);
    assert_eq!(fixed.text, source("0,0.5412,0"));
    assert!(fixed.remaining.is_empty(), "{:?}", fixed.remaining);
}

/// LaTeX hands the options of a second request to a package that declares keys, so the request does
/// something. Pins `\usepackage[table]{xcolor}` called a duplicate, its options unrecorded, though it loads colortbl
/// (2026-12-24). Without options a second request does nothing.
#[test]
fn a_second_load_whose_options_run_is_no_duplicate() {
    if !installed() || !crate::support::installed_file_has("xcolor.sty", "\\ProcessKeyOptions") {
        return;
    }
    let of = |second: &str, code: &str| {
        let preamble = format!("\\usepackage[dvipsnames]{{xcolor}}\n\\usepackage{second}{{xcolor}}\n");
        told(&format!("again-{}-{code}", second.len()), &preamble, "x", code).len()
    };
    for code in ["duplicate-package", "option-clash", "redundant-package-load"] {
        assert_eq!(of("[table]", code), 0, "{code}");
    }
    assert_eq!(of("", "duplicate-package"), 1);
}

/// LaTeX reads nothing behind `\end{document}` and is silent, so text there is lost without a word. Said
/// once, as a note; comments behind it and an `\end{document}` a condition skips are fine.
#[test]
fn text_after_the_documents_end_is_said_once() {
    if !installed() {
        return;
    }
    let start = "\\documentclass{article}\n\\begin{document}\nText.\n";
    for (name, rest, line) in [
        ("lost", "\\end{document}\n% mine\n\\section{Lost}\nMore.\n", Some(6)),
        ("same-line", "\\end{document} trailing\n", Some(4)),
        ("comment", "\\end{document} % done\n%% more\n\n", None),
        ("skipped", "\\iffalse\\end{document}\\fi\nMore.\n\\end{document}\n", None),
    ] {
        let (records, _) = lint_codes(&format!("after-end-{name}"), &format!("{start}{rest}"), "text-after-end");
        let lines: Vec<_> = records.iter().map(|r| r["line"].as_u64().unwrap()).collect();
        assert_eq!(lines, Vec::from_iter(line), "{name}");
    }
}

/// After an error the run follows TeX's recovery only roughly, so an error on a path it could not decide
/// is no evidence there and is a note. With no error before, the same one stays a warning. Pins the warnings a
/// matrix and a longtable got behind their real error, none of which pdflatex raises.
#[test]
fn an_undecided_error_behind_a_certain_one_is_a_note() {
    if !installed() {
        return;
    }
    for (name, first, want) in [("alone", "", "warning"), ("behind", "\\errmessage{first}\n", "info")] {
        let source = format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n{first}\\ifnum\\pdfuniformdeviate9>4 \\errmessage{{boom}}\\fi\n\\end{{document}}\n"
        );
        let (records, _) = lint_codes(&format!("behind-{name}"), &source, "raised-error");
        let boom = records.iter().find(|r| r["message"].as_str().is_some_and(|m| m.contains("boom"))).unwrap();
        assert_eq!(boom["severity"], want, "{name}: {records:?}");
    }
}

/// The records of `doc.tex` in a fresh project.
fn found(name: &str, files: &[(&str, &str)]) -> Vec<Record> {
    let path = project(name, files).join("doc.tex");
    let source = std::fs::read_to_string(&path).unwrap();
    satex::linter::lint(&Machine::analyze(&source, Some(&path), &crate::support::config()))
}

/// A stray space is a fault of the line a definition's author wrote. A package that keeps the user's
/// text in a macro (beamer's frames) defines nothing the user could put a `%` into.
#[test]
fn text_a_package_keeps_is_no_stray_space() {
    if !crate::support::installed() {
        return;
    }
    let sty = "\\ProvidesPackage{keeps}\n\\long\\def\\keep#1{\\def\\held{#1}\\held}\n";
    let main = "\\documentclass{article}\n\\usepackage{keeps}\n\\begin{document}\n\\keep{Some words\n  more words.}\n\\end{document}\n";
    assert!(!found("keeps", &[("doc.tex", main), ("keeps.sty", sty)]).iter().any(|c| c["code"] == "stray-space"));
}

/// `\footref` sets a mark, raised and small. `\cref` would set a number in the text, so it is no
/// name to write out before a mark.
#[test]
fn a_footnote_mark_takes_no_cleveref_name() {
    if !crate::support::installed() {
        return;
    }
    let main = "\\documentclass{report}\n\\begin{document}\nA table\\footnote{Here.\\label{fn:a}}.\n\n\
                See footnote~\\footref{fn:a}.\n\\end{document}\n";
    assert!(!found("mark", &[("doc.tex", main)]).iter().any(|c| c["code"] == "prefer-cleveref"));
}

fix_cases! {
    /// An `\end` stands for the `\begin` it closes in the run, not for one that stands at the same place, and
    /// what is ended later needs no second end. Bug class pinned: a stray `\end{itemize}` became `\end{document}` in
    /// mid-body, which drops the rest.
    a_stray_end_never_ends_the_document("end-stray", "\\documentclass{article}\n\\begin{document}\nA\n\\end{itemize}\nB\n\\end{document}\n", "environment-mismatch", true, "\\documentclass{article}\n\\begin{document}\nA\nB\n\\end{document}\n");
    /// The list has its own `\end` behind the wrong one.
    a_wrong_end_before_the_right_one_goes("end-before", "\\documentclass{article}\n\\begin{document}\n\\begin{itemize}\n\\item a\n\\end{enumerate}\n\\item b\n\\end{itemize}\n\\end{document}\n", "environment-mismatch", true, "\\documentclass{article}\n\\begin{document}\n\\begin{itemize}\n\\item a\n\\item b\n\\end{itemize}\n\\end{document}\n");
    /// Of two lists one within the other, the later `\end` is the outer one's: the wrong one is the inner one's.
    the_later_end_of_an_outer_namesake_is_not_the_inner_one_s("end-outer", "\\documentclass{article}\n\\begin{document}\n\\begin{itemize}\n\\item a\n\\begin{itemize}\n\\item b\n\\end{enumerate}\n\\end{itemize}\n\\end{document}\n", "environment-mismatch", true, "\\documentclass{article}\n\\begin{document}\n\\begin{itemize}\n\\item a\n\\begin{itemize}\n\\item b\n\\end{itemize}\n\\end{itemize}\n\\end{document}\n");
    /// `col` begins a minipage of its own: the document wrote `col`, and gets that name.
    an_environment_begun_by_code_keeps_the_written_name("end-wrapper", "\\documentclass{article}\n\\newenvironment{col}{\\begin{minipage}{1cm}}{\\end{minipage}}\n\\begin{document}\n\\begin{col}\nx\n\\end{co}\n\\end{document}\n", "environment-mismatch", true, "\\documentclass{article}\n\\newenvironment{col}{\\begin{minipage}{1cm}}{\\end{minipage}}\n\\begin{document}\n\\begin{col}\nx\n\\end{col}\n\\end{document}\n");
    /// A frame runs its body from its own `\begin`: its right `\end{frame}` was rewritten to `\end{minipage}`.
    a_misspelled_end_in_a_frame_leaves_the_frame_s_end("end-frame", "\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}\n\\begin{columns}\\begin{column}{1cm}\na\n\\end{colum}\\end{columns}\n\\end{frame}\n\\end{document}\n", "environment-mismatch", true, "\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}\n\\begin{columns}\\begin{column}{1cm}\na\n\\end{column}\\end{columns}\n\\end{frame}\n\\end{document}\n");
}

/// A model that cannot hold the darker colour (`Gray` counts in fifteen steps) is rewritten with its spec, as `rgb`.
#[test]
fn a_pale_color_of_another_model_is_rewritten_as_rgb() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{xcolor}\n\\definecolor{mine}{Gray}{13}\n\\begin{document}\n\
                  Text \\textcolor{mine}{m}\n\\end{document}\n";
    let fixed = fix("pale-model", source, "low-contrast-color", true);
    let _ = std::fs::remove_dir_all(&fixed.dir);
    assert!(fixed.text.contains("\\definecolor{mine}{rgb}{"), "{}", fixed.text);
    assert!(fixed.remaining.is_empty(), "{:?}", fixed.remaining);
}

/// `\begin{source}` whose verbatim text runs to the end of the file never closes its group: what it set is no slip of
/// the document's, and has no line.
#[test]
fn a_category_changed_in_a_group_that_never_ends_is_no_slip() {
    let source = |body: &str| {
        format!(
            "\\documentclass{{article}}\n\\newenvironment{{source}}{{\\verbatim}}{{\\endverbatim}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
        )
    };
    for (name, body, line) in
        [("open", "\\begin{source}\nx - y\n\\end{source}", None), ("typed", "\\catcode`\\!=13\nx ! y", Some(4))]
    {
        let (records, _dir) = lint_codes(&format!("catcode-group-{name}"), &source(body), "catcode-escapes-group");
        let lines: Vec<_> = records.iter().map(|r| r["line"].as_u64()).collect();
        assert_eq!(lines, line.map(Some).into_iter().collect::<Vec<_>>(), "{body}");
    }
}
