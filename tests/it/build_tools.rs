//! The tools a build runs beside the engine, told from what the document writes and asks for.

use satex::analysis::machine::Machine;
use satex::project::config::Config;

fn tools(name: &str, head: &str, body: &str, cfg: &Config) -> Vec<&'static str> {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("build-tools-{name}")));
    std::fs::write(dir.join("r.bib"), "@misc{a, title={T}, author={A}, year=2020}\n").unwrap();
    let source = format!("{head}\n\\begin{{document}}\nx{body}\n\\end{{document}}\n");
    let path = dir.join("m.tex");
    std::fs::write(&path, &source).unwrap();
    Machine::analyze(&source, Some(&path), cfg).plugins.tools.iter().map(|t| t.as_str()).collect()
}

/// Checked with pdflatex (TeX Live 2026): the file each document writes for the tool, and the `No file m.…` of its log.
/// Pins natbib naming BibTeX in a document without a bibliography, and `record` naming makeglossaries beside bib2gls.
#[test]
fn the_files_a_document_writes_and_asks_for_name_its_tools() {
    if !crate::support::installed() {
        return;
    }
    let cite = "\\cite{a}\\printbibliography";
    let entry = "\\newglossaryentry{a}{name=a,description=b}";
    let cases = [
        ("natbib", "\\usepackage{natbib}".into(), "\\citep{a}\\bibliographystyle{plainnat}\\bibliography{r}", "bibtex"),
        ("natbib-unused", "\\usepackage{natbib}".into(), "", ""),
        ("makeidx", "\\usepackage{makeidx}\\makeindex".into(), "\\index{a}\\printindex", "makeindex"),
        ("imakeidx", "\\usepackage[noautomatic]{imakeidx}\\makeindex".into(), "\\index{a}\\printindex", "makeindex"),
        (
            "glossaries",
            format!("\\usepackage{{glossaries}}\\makeglossaries{entry}"),
            "\\gls{a}\\printglossaries",
            "makeglossaries",
        ),
        (
            "record",
            "\\usepackage[record]{glossaries-extra}\\GlsXtrLoadResources[src=r]".into(),
            "\\gls{a}\\printunsrtglossaries",
            "bib2gls",
        ),
        ("biblatex", "\\usepackage{biblatex}\\addbibresource{r.bib}".into(), cite, "biber"),
        ("biblatex-option", "\\usepackage[backend=bibtex]{biblatex}\\addbibresource{r.bib}".into(), cite, "bibtex"),
        (
            "biblatex-passed",
            "\\PassOptionsToPackage{backend=bibtex}{biblatex}\\usepackage{biblatex}\\addbibresource{r.bib}".into(),
            cite,
            "bibtex",
        ),
    ];
    for (name, preamble, body, wanted) in cases {
        assert_eq!(
            tools(name, &format!("\\documentclass{{article}}\n{preamble}"), body, &crate::support::config()).join(" "),
            wanted,
            "{name}"
        );
    }
}

/// A package whose code is not read shows no files: `load.tools` names its tool, biblatex's `bib.backend` and
/// `% !BIB program`.
#[test]
fn a_package_not_read_needs_the_tool_the_settings_name() {
    if !crate::support::installed() {
        return;
    }
    let unread = |settings: &[(&str, &str)], package: &str, before: &str| {
        let mut cfg = crate::support::config();
        for (key, value) in [("load.packages", "false")].iter().chain(settings) {
            cfg.set(key, value).unwrap();
        }
        tools("unread", &format!("{before}\\documentclass{{article}}\n\\usepackage{{{package}}}"), "", &cfg).join(" ")
    };
    assert_eq!(unread(&[], "makeidx", ""), "makeindex");
    assert_eq!(unread(&[("load.tools", "{makeidx: xindy}")], "makeidx", ""), "xindy");
    assert_eq!(unread(&[], "biblatex", ""), "biber");
    assert_eq!(unread(&[("bib.backend", "bibtex")], "biblatex", ""), "bibtex");
    assert_eq!(unread(&[], "biblatex", "% !BIB program = bibtex\n"), "bibtex");
}
