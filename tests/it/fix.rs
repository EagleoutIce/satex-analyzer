//! Quick-fixes: each mechanical fix applied to a document on disk.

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

pub(crate) fn fix_files(name: &str, files: &[(&str, &str)], code: &str, unsafe_fixes: bool, all: bool) -> Fixed {
    fix_with(crate::support::config(), name, files, code, unsafe_fixes, all)
}

fn fix_with(base: Config, name: &str, files: &[(&str, &str)], code: &str, unsafe_fixes: bool, all: bool) -> Fixed {
    let dir = project(name, files);
    let path = dir.join("doc.tex");
    let source = std::fs::read_to_string(&path).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..base };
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
    missing_end_document_is_appended("missing-end-document", "\\documentclass{article}\n\\begin{document}\nx\n", "missing-end", false, "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n");
    duplicate_package_drops_the_name_from_a_list("duplicate-list", format!(
        "\\documentclass{{article}}\n\\usepackage{{graphicx}}\n\\usepackage{{amsmath,graphicx,amssymb}}\n{BODY}"
    ), "duplicate-package", false, &format!("\\documentclass{{article}}\n\\usepackage{{graphicx}}\n\\usepackage{{amsmath,amssymb}}\n{BODY}"));
    duplicate_package_deletes_a_line_of_its_own("duplicate-line", format!("\\documentclass{{article}}\n\\usepackage{{graphicx}}\n  \\usepackage{{graphicx}} % again\n{BODY}"), "duplicate-package", false, &format!("\\documentclass{{article}}\n\\usepackage{{graphicx}}\n{BODY}"));
}

#[test]
fn a_fix_never_deletes_the_label_a_reference_fix_names() {
    if !installed() {
        return;
    }
    let source = article("\\section{Intro}\\label{sec:intro}\nSee Section~\\ref{sec:inrto}.\n");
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
    check(&fixed, &format!("\\documentclass{{article}}\n{BODY}"));
}

fn reported(name: &str, source: &str, code: &str) -> usize {
    reported_with(name, source, &[], code)
}

fn reported_with(name: &str, source: &str, files: &[(&str, &str)], code: &str) -> usize {
    let dir = project(name, &[&[("doc.tex", source)], files].concat());
    let path = dir.join("doc.tex");
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(source, Some(&path), &cfg);
    satex::linter::lint(&analysis).iter().filter(|r| r.get("code").and_then(|c| c.as_str()) == Some(code)).count()
}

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

#[test]
fn an_unused_package_in_an_incomplete_run_is_only_a_note() {
    if !installed() {
        return;
    }
    // `load.inputs: false` keeps the chapter unread, so it may use the package.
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

#[test]
fn the_documents_first_command_and_its_preamble_are_uses() {
    if installed() {
        let source = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\\includegraphics{x}\n\\end{document}\n";
        assert_eq!(reported("unused-package-first", source, "unused-package"), 0);
        let source = "\\documentclass{article}\n\\usepackage{etoolbox}\n\\AtEndPreamble{\\def\\foo{x}}\n\\begin{document}\\foo\n\\end{document}\n";
        assert_eq!(reported("unused-package-preamble", source, "unused-package"), 0);
    }
}

#[test]
fn the_document_class_is_never_unused() {
    if installed() {
        let source = "\\documentclass{article}\n\\begin{document}\n\\end{document}\n";
        assert_eq!(reported("unused-class", source, "unused-package"), 0);
    }
}

#[test]
fn a_package_that_changes_settings_is_used() {
    if !installed() {
        return;
    }
    let source = format!("\\documentclass{{article}}\n\\usepackage{{parskip}}\n{BODY}");
    assert_eq!(reported("unused-package-parskip", &source, "unused-package"), 0);
}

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
    same_definition_again_becomes_providecommand("already-defined-same", "\\documentclass{article}\n\\newcommand{\\foo}[1]{(#1)}\n\\newcommand{\\foo}[1]{ (#1) }\n\\begin{document}\n\\foo{x}\n\\end{document}\n".to_string(), "already-defined", false, "\\documentclass{article}\n\\newcommand{\\foo}[1]{(#1)}\n\\providecommand{\\foo}[1]{ (#1) }\n\\begin{document}\n\\foo{x}\n\\end{document}\n");
    not_defined_becomes_newcommand("not-defined", "\\documentclass{article}\n\\renewcommand*{\\foo}{a}\n\\begin{document}\n\\foo\n\\end{document}\n", "not-defined", false, "\\documentclass{article}\n\\newcommand*{\\foo}{a}\n\\begin{document}\n\\foo\n\\end{document}\n");
    environment_mismatch_names_the_open_environment("env-mismatch", "\\documentclass{article}\n\\begin{document}\n\\begin{center}\nx\n\\end{flushleft}\n\\end{document}\n", "environment-mismatch", true, "\\documentclass{article}\n\\begin{document}\n\\begin{center}\nx\n\\end{center}\n\\end{document}\n");
    a_solo_end_is_deleted("env-solo", format!("\\documentclass{{article}}\n\\end{{center}}\n{BODY}"), "environment-mismatch", true, &format!("\\documentclass{{article}}\n{BODY}"));
    unused_label_is_deleted_inline_and_as_a_line("unused-label", "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{sec:a}\n\\section{B}\n  \\label{sec:b}\nx\n\\end{document}\n", "unused-label", true, "\\documentclass{article}\n\\begin{document}\n\\section{A}\n\\section{B}\nx\n\\end{document}\n");
    /// amsmath writes `\newlabel` at the end of a display and reads an `align` body as one argument.
    unused_label_is_deleted_inside_a_display("unused-label-display", "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\n\\begin{align}\n  c &= d \\label{eq:a} \\\\\n  e &= f \\label{eq:e}\n\\end{align}\n\\eqref{eq:e}\n\\end{document}\n", "unused-label", true, "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\n\\begin{align}\n  c &= d  \\\\\n  e &= f \\label{eq:e}\n\\end{align}\n\\eqref{eq:e}\n\\end{document}\n");
    dead_definition_before_a_def_is_a_safe_deletion("dead-definition", "\\documentclass{article}\n\\def\\x#1{[#1]}\n\\def\\x#1{(#1)}\n\\begin{document}\n\\x{a}\n\\end{document}\n", "dead-definition", false, "\\documentclass{article}\n\\def\\x#1{(#1)}\n\\begin{document}\n\\x{a}\n\\end{document}\n");
    unused_definition_deletes_the_whole_newcommand("unused-definition", "\\documentclass{article}\n\\newcommand*{\\unused}[2][d]{%\n  #1 and #2%\n}\n\\begin{document}\nx\n\\end{document}\n", "unused-definition", true, &format!("\\documentclass{{article}}\n{BODY}"));
    csname_becomes_the_etoolbox_command_for_its_role("csname", "\\documentclass{article}\n\\usepackage{etoolbox}\n\\expandafter\\def\\csname my@x\\endcsname{X}\n\\expandafter\\let\\csname my@y\\endcsname\\relax\n\\begin{document}\n\\csname my@x\\endcsname \\csname my@x\\endcsname\n\\end{document}\n", "primitive-tex-command", true, "\\documentclass{article}\n\\usepackage{etoolbox}\n\\csdef{my@x}{X}\n\\cslet{my@y}\\relax\n\\begin{document}\n\\csuse{my@x}\\csuse{my@x}%\n\\end{document}\n");
    /// The replacement goes behind the prefixes, since TeX expands after a prefix.
    csname_keeps_the_prefixes_of_its_definition("csname-prefixes", "\\documentclass{article}\n\\usepackage{etoolbox}\n\\expandafter\\protected\\expandafter\\def\\csname my@p\\endcsname{P}\n\\long\\expandafter\\def\\csname my@l\\endcsname#1{#1}\n\\begin{document}\n\\csuse{my@p}\\csuse{my@l}{x}\n\\end{document}\n", "primitive-tex-command", true, "\\documentclass{article}\n\\usepackage{etoolbox}\n\\protected\\csdef{my@p}{P}\n\\long\\csdef{my@l}#1{#1}\n\\begin{document}\n\\csuse{my@p}\\csuse{my@l}{x}\n\\end{document}\n");
    microtype_is_loaded_before_the_document("microtype", format!("\\documentclass{{article}}\n\\begin{{document}}\n{}\n\\end{{document}}\n", PROSE.repeat(150)), "microtype-available", true, &format!("\\documentclass{{article}}\n\\usepackage{{microtype}}\n\\begin{{document}}\n{}\n\\end{{document}}\n", PROSE.repeat(150)));
}

#[test]
fn ot1_accents_load_t1_and_latin_modern() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\n\\\"a\n\\end{document}\n";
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

#[test]
fn computer_modern_in_t1_loads_latin_modern() {
    if !installed() {
        return;
    }
    let head = "\\documentclass{article}\n\\usepackage[T1]{fontenc}\n";
    let source = format!("{head}{BODY}");
    let cfg = crate::support::without_cm_super(crate::support::config());
    let fixed = fix_with(cfg, "cm-t1", &[("doc.tex", &source)], "computer-modern-in-t1", true, false);
    check(&fixed, &format!("{head}\\usepackage{{lmodern}}\n{BODY}"));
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

pub(crate) fn lint_codes(name: &str, source: &str, code: &str) -> (Vec<Record>, PathBuf) {
    lint_files(name, &[("doc.tex", source)], code)
}

pub(crate) fn lint_files(name: &str, files: &[(&str, &str)], code: &str) -> (Vec<Record>, PathBuf) {
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let dir = project(name, files);
    let path = dir.join("doc.tex");
    let analysis = Machine::analyze(&std::fs::read_to_string(&path).unwrap(), Some(&path), &cfg);
    let records = satex::linter::lint(&analysis).into_iter().filter(|r| r["code"] == code).collect();
    (records, dir)
}

fix_cases! {
    /// ltcmd's `\RenewDocumentCommand` leaves an unknown name undefined, so the fix changes the page.
    renewing_an_unknown_document_command_becomes_new("not-defined-ltcmd", "\\documentclass{article}\n\\RenewDocumentCommand{\\foo}{m}{#1}\n\\begin{document}\nx\n\\end{document}\n", "not-defined", true, "\\documentclass{article}\n\\NewDocumentCommand{\\foo}{m}{#1}\n\\begin{document}\nx\n\\end{document}\n");
    stray_space_fires_and_is_fixed_by_appending_percent("stray-space", "\\documentclass{article}\n\\def\\x{a\n\\textbf{b}}\n\\begin{document}\n\\x\n\\end{document}\n", "stray-space", true, "\\documentclass{article}\n\\def\\x{a%\n\\textbf{b}}\n\\begin{document}\n\\x\n\\end{document}\n");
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

/// `\endtrivlist` removes the space before `\end{center}`, so that line end sets nothing.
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

/// siunitx 2 (TeX Live 2019) has `\SI`, not `\qty`.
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

#[test]
fn a_redefined_kernel_command_in_use_keeps_its_package() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\n\\[ x \\]\n\\end{document}\n";
    assert_eq!(reported("unused-package-redefined", source, "unused-package"), 0);
}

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

#[test]
fn math_command_in_plain_tex_takes_dollars() {
    if !installed() {
        return;
    }
    let fixed = fix("err-plain", "% !TeX program = tex\nLook at \\sum here.\n\\bye\n", "raised-error", true);
    assert_eq!(fixed.text, "% !TeX program = tex\nLook at $\\sum$ here.\n\\bye\n");
}

fn article(body: &str) -> String {
    format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n")
}

fix_cases! {
    /// `\dots` before a letter reads on into `\dotsthen`: the control word is delimited, as it is before a space and at
    /// a line's end.
    an_inserted_control_word_is_delimited_before_a_letter("ellipsis-letter", article("Wait...then go.\nFoo... \nBar...\n"), "ellipsis-dots", true, &article("Wait\\dots{}then go.\nFoo\\dots{} \nBar\\dots{}\n"));
    two_displays_on_one_line_are_two_fixes("shift-two", article("So $$ a $$ $$ b $$\n"), "math-shift-dollars", false, &article("So \\[ a \\] \\[ b \\]\n"));
}

fix_cases! {
    runaway_argument_closes_at_the_paragraph_end("err-runaway", article("\\textbf{Note: the cache is warm.\n"), "raised-error", true, &article("\\textbf{Note: the cache is warm.}\n"));
    paragraph_ended_closes_at_the_line_end("err-par", article("\\textbf{Note: the cache\nis warm.\n\nNext.\n"), "raised-error", true, &article("\\textbf{Note: the cache}\nis warm.\n\nNext.\n"));
    runaway_closes_every_open_group("err-nested", article("\\textbf{a \\emph{b % c}\n"), "raised-error", true, &article("\\textbf{a \\emph{b}} % c}\n"));
    extra_brace_is_deleted("err-brace", article("Some text} more.\n"), "raised-error", false, &article("Some text more.\n"));
    math_only_tokens_become_formulas("err-dollar", article("Let x^{10}_i be and \\alpha too.\n"), "raised-error", true, &article("Let \\(x^{10}_i\\) be and \\(\\alpha\\) too.\n"));
    script_inside_a_word_is_escaped("err-underscore", article("The variable my_value is set once.\n"), "raised-error", true, &article("The variable my\\_value is set once.\n"));
    math_command_in_text_becomes_a_formula("err-sum", article("Let's look at an example \\sum here, \\frac{1}{2} too.\n"), "raised-error", true, &article("Let's look at an example \\(\\sum\\) here, \\(\\frac{1}{2}\\) too.\n"));
    math_command_follows_a_dollar_file("err-sum-dollar", article("We have $x$ and \\alpha here.\n"), "raised-error", true, &article("We have $x$ and $\\alpha$ here.\n"));
    math_command_with_unknown_arguments_takes_its_groups("err-sqrt", article("Roots \\sqrt[3]{x} here.\n"), "raised-error", true, &article("Roots \\(\\sqrt[3]{x}\\) here.\n"));
    math_follows_the_files_delimiters("err-paren", article("\\(a\\) and \\(b\\), then x_1.\n"), "raised-error", true, &article("\\(a\\) and \\(b\\), then \\(x_1\\).\n"));
    extra_tab_adds_a_column("err-tab", article("\\begin{tabular}{|l|c|}\na & b & c \\\\\n\\end{tabular}\n"), "raised-error", true, &article("\\begin{tabular}{|l|cc|}\na & b & c \\\\\n\\end{tabular}\n"));
    /// A row without its `\\` before a `\hline` puts the rule's `\noalign` in a cell (tex.web § 1129).
    misplaced_noalign_ends_the_row("err-noalign", article("\\begin{tabular}{ll}\na & b \\\\\nc & d\n\\hline\n\\end{tabular}\n"), "raised-error", true, &article("\\begin{tabular}{ll}\na & b \\\\\nc & d\n\\\\ \\hline\n\\end{tabular}\n"));
    percent_after_a_number_is_escaped("pct", article("The rate rose by 50% in our tests.\n"), "unescaped-percent", true, &article("The rate rose by 50\\% in our tests.\n"));
    misplaced_tab_is_escaped("err-amp", article("Text & here.\n"), "raised-error", true, &article("Text \\& here.\n"));
    missing_begin_document_is_inserted("err-begin", "\\documentclass{article}\nHello.\n\\end{document}\n", "raised-error", true, "\\documentclass{article}\n\\begin{document}\nHello.\n\\end{document}\n");
    lonely_items_get_a_list("err-item", article("\\item a\n\n\\item b\n"), "raised-error", true, &article("\\begin{itemize}\n\\item a\n\n\\item b\n\\end{itemize}\n"));
    no_line_to_end_is_deleted("err-newline", article("\\\\ Start.\n"), "raised-error", false, &article("Start.\n"));
    no_line_to_end_with_space_becomes_vspace("err-newline-space", article("\\\\[1em] Start.\n"), "raised-error", true, &article("\\vspace{1em} Start.\n"));
    illegal_unit_gets_pt("err-unit", article("A\\vspace{3}\n\nB\n"), "raised-error", false, &article("A\\vspace{3pt}\n\nB\n"));
    missing_endcsname_is_inserted("err-csname", article("\\csname foo\\relax\n"), "raised-error", false, &article("\\csname foo\\endcsname\\relax\n"));
    undefined_command_is_respelled("err-undefined", article("\\textbff{x}\n"), "undefined-control-sequence", true, &article("\\textbf{x}\n"));
}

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
    let changes = |a: &serde_json::Value| {
        a["edit"]["changes"].as_object().unwrap().values().next().unwrap().as_array().unwrap().len()
    };
    assert!(actions.iter().filter(|a| !a["data"]["scope"].is_null()).all(|a| changes(a) == 1));
    let _ = std::fs::remove_dir_all(&dir);
}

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
    double_superscript_braces_the_first("err-double-sup", article("$x^{a}^3$ and $\\alpha_1 _2$\n"), "raised-error", true, &article("${x^{a}}^3$ and ${\\alpha_1} _2$\n"));
    extra_tab_copies_a_column_with_its_width("err-tab-p", article("\\begin{tabular}{lp{2cm}}\na & b & c \\\\\n\\end{tabular}\n"), "raised-error", true, &article("\\begin{tabular}{lp{2cm}p{2cm}}\na & b & c \\\\\n\\end{tabular}\n"));
    missing_brace_before_right_closes_the_group("err-right", article("$\\left( {a \\right)$\n"), "raised-error", false, &article("$\\left( {a }\\right)$\n"));
    /// TeX inserts both `{` and `}` here, so a lone `}` would leave pdflatex's "Missing { inserted".
    script_without_argument_gets_an_empty_group("err-sup", article("Let $x^$ be.\n"), "raised-error", true, &article("Let $x^{}$ be.\n"));
    missing_brace_before_end_closes_the_group("err-end-group", article("\\begin{center}\n{\\bfseries x\n\\end{center}\n"), "raised-error", true, &article("\\begin{center}\n{\\bfseries x\n}\\end{center}\n"));
}

/// A display closed by one `$` is TeX's `Display math should end with $$` (tex.web § 1197), as in `\[ x $`. A display
/// closed whole, `$$` from a macro included, is fine.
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
    an_open_list_at_the_document_s_end_is_closed_before_it("env-close", "\\documentclass{article}\n\\begin{document}\nText.\n\\begin{itemize}\n\\item one\n\\end{document}\n", "environment-mismatch", true, "\\documentclass{article}\n\\begin{document}\nText.\n\\begin{itemize}\n\\item one\n\\end{itemize}\n\\end{document}\n");
    a_misspelled_environment_is_renamed("env-typo", "\\documentclass{article}\n\\begin{document}\n\\begin{itemze}\n\\item a\n\\end{itemize}\n\\end{document}\n", "undefined-environment", true, "\\documentclass{article}\n\\begin{document}\n\\begin{itemize}\n\\item a\n\\end{itemize}\n\\end{document}\n");
}

#[test]
fn fixes_of_one_round_that_clash_go_in_one_at_a_time() {
    if !installed() {
        return;
    }
    let dir = project(
        "clash",
        &[(
            "doc.tex",
            "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{s:alpha} text \\ref{s:aplha}\n\\end{document}\n",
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
    assert!(text.contains("\\label{s:alpha}") && text.contains("\\ref{s:alpha}"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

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
    // Preamble cost depends on the installation, so any line that is most of the build counts.
    cfg.lints.build_cost.tokens = 0;
    let analysis = Machine::analyze(&source, Some(&path), &cfg);
    let cost: Vec<Record> =
        satex::linter::lint(&analysis).into_iter().filter(|r| r["code"] == "preamble-cost").collect();
    assert!(!cost.is_empty(), "no preamble-cost finding");
    assert!(cost.iter().all(|r| r["message"].as_str().is_some_and(|m| m.starts_with("2 packages "))), "{cost:?}");
    assert!(cost.iter().all(|r| r.get("edits").is_none_or(|e| e.as_array().is_none_or(Vec::is_empty))), "{cost:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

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
    // graphics defines `\includegraphics` too, but reads `[width=…]` to the end of the file.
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

#[test]
fn no_beamer_theme_is_offered_for_a_theorem() {
    if !installed() {
        return;
    }
    let (records, dir) =
        lint_codes("load-theorem", &article("\\begin{theorem}a\\end{theorem}\n"), "undefined-environment");
    let _ = std::fs::remove_dir_all(dir);
    let record = records.first().expect("an undefined environment");
    assert!(record.get("fix").and_then(|f| f.as_str()).is_none_or(|f| !f.contains("which defines it")), "{record:?}");
}

/// `\toprule` outside a table fails under every package, and still comes from booktabs.
#[test]
fn a_misplaced_use_is_still_offered_its_package() {
    if !installed() {
        return;
    }
    let dir = project("misplaced-use", &[("doc.tex", &article("\\toprule\n"))]);
    let path = dir.join("doc.tex");
    let analysis = Machine::analyze(&article("\\toprule\n"), Some(&path), &crate::support::config());
    let fixes: Vec<_> =
        satex::linter::lint(&analysis).iter().filter_map(|r| r.get("fix")?.as_str().map(String::from)).collect();
    let _ = std::fs::remove_dir_all(dir);
    assert!(fixes.iter().any(|f| f == "load `booktabs`, which defines it"), "{fixes:?}");
}

#[test]
fn every_package_offered_for_a_name_builds_with_pdflatex() {
    if !installed() {
        return;
    }
    let calls = [
        "\\begin{theorem}\na\n\\end{theorem}",
        "\\begin{lemma}\na\n\\end{lemma}",
        "\\begin{proof}\na\n\\end{proof}",
        "\\begin{definition}\na\n\\end{definition}",
        "\\begin{align}\na\n\\end{align}",
        "\\begin{gather}\na\n\\end{gather}",
        "\\begin{multline}\na\n\\end{multline}",
        "\\begin{subequations}\na\n\\end{subequations}",
        "\\begin{algorithm}\na\n\\end{algorithm}",
        "\\begin{tcolorbox}\na\n\\end{tcolorbox}",
        "\\begin{comment}\na\n\\end{comment}",
        "\\begin{sidewaystable}\na\n\\end{sidewaystable}",
        "\\begin{landscape}\na\n\\end{landscape}",
        "\\begin{tasks}\na\n\\end{tasks}",
        "\\begin{mdframed}\na\n\\end{mdframed}",
        "\\begin{framed}\na\n\\end{framed}",
        "\\begin{multicols}{2}\na\n\\end{multicols}",
        "\\begin{spacing}{2}\na\n\\end{spacing}",
        "\\begin{subfigure}{3cm}\na\n\\end{subfigure}",
        "\\begin{wrapfigure}{r}{3cm}\na\n\\end{wrapfigure}",
        "\\begin{tikzpicture}\n\\draw (0,0) -- (1,1);\n\\end{tikzpicture}",
        "\\begin{lstlisting}\nx\n\\end{lstlisting}",
        "\\begin{tabularx}{3cm}{X}\na\n\\end{tabularx}",
        "\\begin{longtable}{l}\na\n\\end{longtable}",
        "\\begin{algorithmic}\n\\State x\n\\end{algorithmic}",
        "$\\begin{cases}\na\n\\end{cases}$",
        "$\\begin{pmatrix}\na\n\\end{pmatrix}$",
        "$\\mathbb{R}$",
        "$\\bm{x}$",
        "$\\sfrac{1}{2}$",
        "$\\cancel{x}$",
        "$a \\coloneqq b$",
        "$\\mathscr{A}$",
        "$\\boldsymbol{x}$",
        "$\\text{a}$",
        "$\\xrightarrow{a}$",
        "$\\binom{n}{k}$",
        "\\textcolor{red}{x}",
        "\\includegraphics[width=1cm]{example-image}",
        "\\url{a.org}",
        "\\href{a.org}{x}",
        "\\SI{1}{\\meter}",
        "\\qty{1}{\\meter}",
        "\\num{1.5}",
        "\\ce{H2O}",
        "\\enquote{x}",
        "\\cref{a}",
        "a\\xspace b",
        "\\lipsum[1]",
        "\\captionof{figure}{x}",
        "\\todo{x}",
        "\\FloatBarrier",
        "\\citet{a}",
        "\\hl{x}",
        "\\sout{x}",
        "\\checkmark",
        "\\adjustbox{scale=2}{x}",
        "\\begin{tabular}{l}\n\\toprule a\n\\end{tabular}",
        "\\begin{tabular}{l}\na\\\\\\midrule b\n\\end{tabular}",
        "\\begin{tabular}{l}\n\\multirow{2}{*}{a}\n\\end{tabular}",
        "\\begin{tabular}{l}\n\\makecell{a}\n\\end{tabular}",
        "\\begin{tabular}{l}\n\\rowcolor{red} a\n\\end{tabular}",
        "\\begin{tabular}{l}\n\\cellcolor{red} a\n\\end{tabular}",
        "\\tikz\\draw (0,0) -- (1,1);",
        "\\begin{tikzpicture}\n\\node {a};\n\\end{tikzpicture}",
        "\\begin{tikzpicture}\n\\fill (0,0) circle (1);\n\\end{tikzpicture}",
        "\\begin{figure}\n\\subcaptionbox{x}{y}\n\\end{figure}",
    ];
    let mut broken = Vec::new();
    for (i, call) in calls.iter().enumerate() {
        let dir = project(&format!("offered-{i}"), &[("doc.tex", &article(&format!("{call}\n")))]);
        let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
        let path = dir.join("doc.tex");
        let analysis = Machine::analyze(&std::fs::read_to_string(&path).unwrap(), Some(&path), &cfg);
        for record in satex::linter::lint(&analysis) {
            let fix = record.get("fix").and_then(|f| f.as_str()).unwrap_or_default();
            let Some(package) = fix.strip_prefix("load `").and_then(|f| f.strip_suffix("`, which defines it")) else {
                continue;
            };
            let text = article(&format!("{call}\n"))
                .replace("\\begin{document}", &format!("\\usepackage{{{package}}}\n\\begin{{document}}"));
            std::fs::write(&path, text).unwrap();
            let status = Command::new("pdflatex")
                .args(["-interaction=batchmode", "-halt-on-error", "doc.tex"])
                .current_dir(&dir)
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
            if !status.success() {
                broken.push(format!("{call}: {package}"));
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }
    assert!(broken.is_empty(), "{broken:#?}");
}

// Kernels before November 2025 define `\newcommand` through `\@yargd@f`, which made it `\long`.
fix_cases! {
    long_newcommand_without_arguments_gets_a_star("long-new", "\\documentclass{article}\n\\makeatletter\\long\\def\\@yargd@f#1#2{\\def\\reserved@a##1#1##2##{\\expandafter\\def\\expandafter#2\\reserved@b##1#1}\\l@ngrel@x\\reserved@a0##1##2##3##4##5##6##7##8##9###1}\\makeatother\n\\newcommand{\\ta}{x}\n\\begin{document}\n\\ta\n\\end{document}\n", "long-without-arguments", false, "\\documentclass{article}\n\\makeatletter\\long\\def\\@yargd@f#1#2{\\def\\reserved@a##1#1##2##{\\expandafter\\def\\expandafter#2\\reserved@b##1#1}\\l@ngrel@x\\reserved@a0##1##2##3##4##5##6##7##8##9###1}\\makeatother\n\\newcommand*{\\ta}{x}\n\\begin{document}\n\\ta\n\\end{document}\n");
    long_def_without_arguments_loses_its_prefix("long-def", "\\documentclass{article}\n\\long\\def\\tb{x}\n\\begin{document}\n\\tb\n\\end{document}\n", "long-without-arguments", false, "\\documentclass{article}\n\\def\\tb{x}\n\\begin{document}\n\\tb\n\\end{document}\n");
}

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
    let branches = "\\ExplSyntaxOn\\cs_new:Npn \\my_if:nTF #1 {\\if_int_odd:w #1~\\exp_after:wN\\use_i:nn\\else:\\exp_after:wN\\use_ii:nn\\fi:}\\ExplSyntaxOff";
    assert_eq!(of("branches", branches), [""; 0]);
}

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

fn told(name: &str, preamble: &str, body: &str, code: &str) -> Vec<(String, String)> {
    let source = format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let (records, dir) = lint_codes(name, &source, code);
    let _ = std::fs::remove_dir_all(&dir);
    let text = |v: Option<&serde_json::Value>| v.and_then(|v| v.as_str()).unwrap_or_default().to_string();
    records.iter().map(|r| (text(r.get("message")), format!("{r:?}"))).collect()
}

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

/// A left-out `o` argument holds `-NoValue-` (usrguide). `\@title` without `\makeatletter` is `\@` and five letters
/// (tex.web § 354).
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

#[test]
fn no_fix_deletes_a_brace_a_runaway_call_left_over() {
    if !installed() {
        return;
    }
    let found = told("runaway-brace", "\\newcommand*\\s[1]{[#1]}\n", "\\s{a\n\nb}", "raised-error");
    assert!(found.iter().any(|(m, _)| m.starts_with("Too many")), "{found:?}");
    assert!(found.iter().all(|(_, r)| !r.contains("closes no group")), "{found:?}");
}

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

#[test]
fn a_later_definition_is_not_called_group_local() {
    if !installed() {
        return;
    }
    let found = told("later-def", "", "\\insec\n\\def\\insec{1}\n\\insec", "undefined-control-sequence");
    assert!(found[0].0.contains("only later, at line 4"), "{found:?}");
}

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
    let revtex =
        "\\documentclass[aps]{revtex4-2}\n\\begin{document}\n\\cite{k}\n\\bibliography{nosuchfile}\n\\end{document}\n";
    let (records, dir) = lint_codes("revtex", revtex, "missing-bibliography-style");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(records.is_empty(), "{records:?}");
}

#[test]
fn an_unknown_renewed_environment_is_not_suggested_for_itself() {
    if !installed() {
        return;
    }
    let found = told("renew-env", "\\renewenvironment{nope}{(}{)}\n", "x", "undefined-environment");
    assert!(!found.is_empty() && found.iter().all(|(_, r)| !r.contains("did you mean `nope`")), "{found:?}");
}

/// pdflatex: "File ended while scanning use of \@footnotetext".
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

#[test]
fn a_long_expl3_function_is_offered_its_nopar_form() {
    if !installed() {
        return;
    }
    let preamble = "\\ExplSyntaxOn\n\\cs_new:Npn \\my_hi: { hi }\n\\ExplSyntaxOff\n";
    let found = told("nopar", preamble, "\\ExplSyntaxOn\\my_hi:\\ExplSyntaxOff", "long-without-arguments");
    assert!(found[0].1.contains("cs_new_nopar:Npn"), "{found:?}");
}

#[test]
fn a_listed_spelling_with_two_runs_of_hyphens_is_kept() {
    if !installed() {
        return;
    }
    let told = |text| told("dashes", "", text, "wrong-dash");
    assert!(!told("The pages 3-7.").is_empty(), "the rule says nothing at all");
    assert!(told("The Birch--Swinnerton-Dyer conjecture.").is_empty());
}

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

#[test]
fn a_redundant_load_in_a_list_points_at_its_name() {
    if !installed() {
        return;
    }
    let found = told("listed", "\\usepackage{tabularx,array}\n", "x", "redundant-package-load");
    assert!(found[0].1.contains("from this list") && found[0].1.contains("Number(22)"), "{found:?}");
}

#[test]
fn an_inserted_dollar_blames_no_written_one() {
    if !installed() {
        return;
    }
    let text = "Costs $5 and $10 in total.\nSee a_b now.";
    assert!(!told("inserted", "", text, "raised-error").is_empty(), "TeX inserts no `$` here");
    let found = told("inserted", "", text, "math-still-open");
    assert!(found.is_empty(), "{found:?}");
    // TeX's `$` opened the formula on the line the paragraph ends on. `\@ undefined` in the preamble opens one that
    // only a package's `\par` ends.
    for (name, preamble, body) in
        [("same-line", "", "See a_b now.\\par"), ("preamble", "\\usepackage{graphicx}\n\\@ifundefined{u}{}{}\n", "x")]
    {
        let found = told(name, preamble, body, "math-still-open");
        assert!(found.is_empty(), "{name}: {found:?}");
    }
}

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
        ("two-marks", "", "He said ``\\emph{one}'' once.".into(), "csquotes-available", &["2 quotation marks by hand"]),
        ("macro-only", "", "The ``\\LaTeX{}'' logo.".into(), "csquotes-available", &["2 quotation marks by hand"]),
        ("possessive", "", "The \\emph{students}' work.".into(), "csquotes-available", &[]),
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
        // pdflatex: `\[` sets another first line than `$$`, so the text moves.
        ("display-start", "", "So\n\n$$ a $$".into(), "math-shift-dollars", &["\"unsafe\""]),
        ("display-in-line", "", "So $$ a $$ on.".into(), "math-shift-dollars", &["\"safe\""]),
        // tex.web §§ 354, 1105: a kern between two spaces, or at a cell's end, keeps a space.
        ("kern-spaces", "", "So a \\/ b.".into(), "zero-italic-correction", &["\"unsafe\""]),
        (
            "kern-cell",
            "",
            "\\begin{tabular}{l}a \\/\\\\\\end{tabular}".into(),
            "zero-italic-correction",
            &["\"unsafe\""],
        ),
        ("kern-before-word", "", "So a \\/b.".into(), "zero-italic-correction", &["\"safe\""]),
        // tex.web § 1034: each period asks its own `\sfcode`.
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

fn found(name: &str, files: &[(&str, &str)]) -> Vec<Record> {
    let path = project(name, files).join("doc.tex");
    let source = std::fs::read_to_string(&path).unwrap();
    satex::linter::lint(&Machine::analyze(&source, Some(&path), &crate::support::config()))
}

#[test]
fn text_a_package_keeps_is_no_stray_space() {
    if !crate::support::installed() {
        return;
    }
    let sty = "\\ProvidesPackage{keeps}\n\\long\\def\\keep#1{\\def\\held{#1}\\held}\n";
    let main = "\\documentclass{article}\n\\usepackage{keeps}\n\\begin{document}\n\\keep{Some words\n  more words.}\n\\end{document}\n";
    assert!(!found("keeps", &[("doc.tex", main), ("keeps.sty", sty)]).iter().any(|c| c["code"] == "stray-space"));
}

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
    a_stray_end_never_ends_the_document("end-stray", "\\documentclass{article}\n\\begin{document}\nA\n\\end{itemize}\nB\n\\end{document}\n", "environment-mismatch", true, "\\documentclass{article}\n\\begin{document}\nA\nB\n\\end{document}\n");
    a_wrong_end_before_the_right_one_goes("end-before", "\\documentclass{article}\n\\begin{document}\n\\begin{itemize}\n\\item a\n\\end{enumerate}\n\\item b\n\\end{itemize}\n\\end{document}\n", "environment-mismatch", true, "\\documentclass{article}\n\\begin{document}\n\\begin{itemize}\n\\item a\n\\item b\n\\end{itemize}\n\\end{document}\n");
    the_later_end_of_an_outer_namesake_is_not_the_inner_one_s("end-outer", "\\documentclass{article}\n\\begin{document}\n\\begin{itemize}\n\\item a\n\\begin{itemize}\n\\item b\n\\end{enumerate}\n\\end{itemize}\n\\end{document}\n", "environment-mismatch", true, "\\documentclass{article}\n\\begin{document}\n\\begin{itemize}\n\\item a\n\\begin{itemize}\n\\item b\n\\end{itemize}\n\\end{itemize}\n\\end{document}\n");
    an_environment_begun_by_code_keeps_the_written_name("end-wrapper", "\\documentclass{article}\n\\newenvironment{col}{\\begin{minipage}{1cm}}{\\end{minipage}}\n\\begin{document}\n\\begin{col}\nx\n\\end{co}\n\\end{document}\n", "environment-mismatch", true, "\\documentclass{article}\n\\newenvironment{col}{\\begin{minipage}{1cm}}{\\end{minipage}}\n\\begin{document}\n\\begin{col}\nx\n\\end{col}\n\\end{document}\n");
    a_misspelled_end_in_a_frame_leaves_the_frame_s_end("end-frame", "\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}\n\\begin{columns}\\begin{column}{1cm}\na\n\\end{colum}\\end{columns}\n\\end{frame}\n\\end{document}\n", "environment-mismatch", true, "\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}\n\\begin{columns}\\begin{column}{1cm}\na\n\\end{column}\\end{columns}\n\\end{frame}\n\\end{document}\n");
}

/// `Gray` counts in fifteen steps and cannot hold the darker color, so the spec is rewritten as `rgb`.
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
