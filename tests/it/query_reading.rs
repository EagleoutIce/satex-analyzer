//! What a first reader of `satex query` sees.

use crate::support::{analyze_latex, installed};
use satex::queries::query::{self, Filter, Query};

/// A kernel command run while a package loads (`\\def\\reserved@a`) defines in the kernel, not in the package.
#[test]
fn a_definitions_package_is_that_of_its_file() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex("\\documentclass{article}\\usepackage{geometry}\\begin{document}x\\end{document}");
    let of = |filter: &str| query::run(&analysis, Query::Definitions, &Filter::parse(filter).unwrap());
    let own = of("package=geometry");
    assert!(own.iter().any(|r| r["name"] == "\\geometry"), "{}", own.len());
    let kernel: Vec<_> = own.iter().filter(|r| r["file"] == "latex.ltx").map(|r| r["name"].clone()).collect();
    assert!(kernel.is_empty(), "{kernel:?}");
    assert!(!of("loading=geometry and file=latex.ltx").is_empty());
}

/// A heading's title is moved to the contents: text, not a key.
#[test]
fn a_heading_takes_text() {
    if !installed() {
        return;
    }
    let analysis = analyze_latex("\\documentclass{article}\\begin{document}\\section{Intro}\\end{document}");
    let (records, _) = query::explain(&analysis, &["section".to_string()], false).unwrap();
    let usage = records[0]["usage"].as_str().unwrap_or_default();
    assert!(!usage.contains("⟨key⟩"), "{records:?}");
}

#[test]
fn the_formats_files_are_told_by_name() {
    assert!(query::format_file("/t/tex/latex/base/latex.ltx"));
    assert!(query::format_file("/t/tex/latex/l3kernel/expl3-code.tex"));
    assert!(!query::format_file("/t/tex/latex/geometry/geometry.sty"));
    assert!(!query::format_file("ltx/main.tex"));
}
