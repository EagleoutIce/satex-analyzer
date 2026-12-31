//! Data a run needs and cannot read is said once: a finding, never a clean document.

use std::path::{Path, PathBuf};
use std::process::Stdio;

fn project(tag: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("missing-data-{tag}")));
    for (name, bytes) in files {
        std::fs::write(dir.join(name), bytes).expect("a project file");
    }
    dir
}

fn document(preamble: &str, body: &str) -> String {
    format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\n{body}\n\\end{{document}}\n")
}

fn said(dir: &Path, cache: Option<&Path>) -> String {
    let mut satex = crate::support::satex();
    if let Some(cache) = cache {
        satex.env("SATEX_CACHE", cache);
    }
    satex.args(["lint", "-f", "main.tex", "--format", "json"]).current_dir(dir).stdin(Stdio::null());
    String::from_utf8_lossy(&satex.output().expect("satex runs").stdout).into_owned()
}

/// pdfTeX dies on each of these, so a lint without a finding would mislead.
#[test]
fn an_image_pdftex_cannot_read_is_an_error() {
    if !crate::support::installed() {
        return;
    }
    const POINTER: &[u8] = b"version https://git-lfs.github.com/spec/v1\n";
    let cases: [(&str, &[u8]); 5] = [
        ("a.png", POINTER),
        ("a.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"),
        ("a.jpg", POINTER),
        ("a.jpg", b"\xff\xd8\xff\xe0"),
        ("a.pdf", POINTER),
    ];
    for (at, (name, bytes)) in cases.into_iter().enumerate() {
        let source = document("\\usepackage{graphicx}\n", &format!("\\includegraphics{{{name}}}"));
        let dir = project(&format!("image-{at}"), &[("main.tex", source.as_bytes()), (name, bytes)]);
        let out = said(&dir, None);
        assert_eq!(out.matches(&format!("reading image {name} failed")).count(), 1, "{at}: {out}");
    }
    let png: &[u8] = include_bytes!("../../doc/site/showcase/fixtures/dusk.png");
    let source = document("\\usepackage{graphicx}\n", "\\includegraphics{a.png}");
    let out = said(&project("image-good", &[("main.tex", source.as_bytes()), ("a.png", png)]), None);
    assert!(!out.contains("reading image"), "{out}");
}

#[test]
fn a_named_bibliography_style_that_is_not_there_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let bib: &[u8] = b"@book{a, author={A}, title={T}, year={2000}, publisher={P}}\n";
    for (style, lost) in [("nosuchstyle", true), ("plain", false)] {
        let body = format!("x~\\cite{{a}}\\bibliographystyle{{{style}}}\\bibliography{{r}}");
        let dir = project(style, &[("main.tex", document("", &body).as_bytes()), ("r.bib", bib)]);
        let out = said(&dir, None);
        assert_eq!(out.contains("`nosuchstyle.bst` is not found"), lost, "{out}");
    }
}

#[test]
fn an_index_style_that_is_not_there_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let source = document("\\usepackage{makeidx}\\makeindex\n", "A\\index{a}\n\\printindex");
    let rc: &[u8] = b"$makeindex = 'makeindex -s nosuch.ist %O -o %D %S';\n";
    let out = said(&project("index-style", &[("main.tex", source.as_bytes()), ("latexmkrc", rc)]), None);
    assert!(out.contains("index style nosuch.ist is not found"), "{out}");
}

/// A database of an older satex, or a cut download, is not the same as none.
#[test]
fn a_version_database_that_cannot_be_read_says_why() {
    if !crate::support::installed() {
        return;
    }
    let source = document("", "x");
    let yaml: &[u8] = b"texlive:\n  min: 2023\n";
    let dir = project("version-database", &[("main.tex", source.as_bytes()), ("satex.yaml", yaml)]);
    let cache = crate::support::own_cache(dir.join("cache"));
    std::fs::create_dir_all(cache.join("tlver")).expect("a cache folder");
    std::fs::write(cache.join("tlver/db.tlv"), "cut off").expect("a damaged database");
    let out = said(&dir, Some(&cache));
    assert!(out.contains("corrupt TeX Live version database"), "{out}");
}

/// Falling back to a guessed installation is not the same as `kpsewhich` naming it.
#[cfg(unix)]
#[test]
fn a_kpsewhich_that_fails_is_said() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("kpsewhich", &[("main.tex", document("", "x").as_bytes())]);
    let path = crate::support::broken_tool(&dir, "kpsewhich");
    let mut satex = crate::support::satex();
    satex.args(["lint", "-f", "main.tex"]).current_dir(&dir).env("PATH", path).stdin(Stdio::null());
    let out = satex.output().expect("satex runs");
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!(said.matches("kpsewhich failed: the TeX installation is guessed").count(), 1, "{said}");
}
