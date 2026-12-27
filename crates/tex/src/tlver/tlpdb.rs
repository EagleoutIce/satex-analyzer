//! TeX Live's package database `tlpkg/texlive.tlpdb`: blocks of `key value`
//! lines split by blank lines; a file list (`runfiles`, `docfiles`, ...) is
//! followed by its files, each on a line of its own that starts with a space.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Run,
    Doc,
    Src,
    Bin,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub revision: u32,
    pub shortdesc: String,
    pub catalogue_version: String,
    /// Paths as listed: below the installation (`texmf-dist/tex/...`) or `RELOC/`.
    pub files: Vec<(FileKind, String)>,
}

pub fn parse(text: &str) -> Vec<Package> {
    let mut out: Vec<Package> = Vec::new();
    let mut list = None;
    for line in text.lines() {
        if line.trim().is_empty() {
            list = None;
            continue;
        }
        if let Some(file) = line.strip_prefix(' ') {
            if let (Some(kind), Some(p)) = (list, out.last_mut()) {
                p.files.push((kind, file.split(' ').next().unwrap_or(file).to_string()));
            }
            continue;
        }
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        if key == "name" {
            out.push(Package { name: value.to_string(), ..Package::default() });
            list = None;
            continue;
        }
        let Some(p) = out.last_mut() else { continue };
        list = match key {
            "runfiles" => Some(FileKind::Run),
            "docfiles" => Some(FileKind::Doc),
            "srcfiles" => Some(FileKind::Src),
            "binfiles" => Some(FileKind::Bin),
            _ => None,
        };
        match key {
            "revision" => p.revision = value.trim().parse().unwrap_or(0),
            "shortdesc" => p.shortdesc = value.trim().to_string(),
            "catalogue-version" => p.catalogue_version = value.trim().to_string(),
            _ => {}
        }
    }
    out
}

/// Where the installation `root` keeps its database. It lies outside the TeX trees, so kpathsea has no format for it.
pub fn file(root: &Path) -> PathBuf {
    root.join("tlpkg/texlive.tlpdb")
}

/// The database of the installation `root` (the directory holding `tlpkg`).
pub fn read(root: &Path) -> Option<Vec<Package>> {
    std::fs::read_to_string(file(root)).ok().map(|t| parse(&t))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// File lists end at the next key, not only at a blank line: a `longdesc`
    /// or `docfiles` after `runfiles` must not count as run files, and a
    /// second block starts its own package.
    #[test]
    fn blocks_and_file_lists() {
        let text = "name a\nrevision 12\nshortdesc A thing\nrunfiles size=1\n texmf-dist/tex/latex/a/a.sty\n texmf-dist/tex/latex/a/a.cfg details=\"x\"\ndocfiles size=2\n texmf-dist/doc/latex/a/a.pdf\ncatalogue-version 1.2\n\nname b\nbinfiles arch=x86_64-linux size=1\n bin/x86_64-linux/b\n";
        let p = parse(text);
        assert_eq!(p.len(), 2);
        assert_eq!((p[0].revision, p[0].shortdesc.as_str(), p[0].catalogue_version.as_str()), (12, "A thing", "1.2"));
        let runs: Vec<&str> = p[0].files.iter().filter(|f| f.0 == FileKind::Run).map(|f| f.1.as_str()).collect();
        assert_eq!(runs, ["texmf-dist/tex/latex/a/a.sty", "texmf-dist/tex/latex/a/a.cfg"]);
        assert_eq!(p[1].files, [(FileKind::Bin, "bin/x86_64-linux/b".to_string())]);
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    /// A cut or garbled `texlive.tlpdb` gives the packages it can, and ends nothing.
    #[test]
    fn no_package_database_is_too_broken() {
        const OWN: [&str; 12] = [
            "name ",
            "revision ",
            "runfiles ",
            "docfiles",
            "shortdesc ",
            "catalogue-version ",
            "\n",
            "\n ",
            "\n\n",
            "RELOC/",
            "/",
            " details=\"",
        ];
        for text in crate::util::broken(&OWN, 20, 8000) {
            parse(&text);
        }
    }
}
