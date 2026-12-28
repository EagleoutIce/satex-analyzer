//! What a distribution says of its packages, in the terms of no single one.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::Provider;
use crate::project::overlay;

pub struct PackageList {
    provider: Provider,
    pub file: PathBuf,
}

impl PackageList {
    /// The one of the installation `root`, if it has one satex reads.
    pub fn of(root: &Path) -> Option<Self> {
        Provider::ALL.iter().find_map(|&provider| {
            let file = provider.package_list(root).filter(|file| overlay::is_file(file))?;
            Some(Self { provider, file })
        })
    }

    /// Its packages, none where it is damaged.
    pub fn read(&self) -> Vec<Package> {
        let text = crate::util::read_to_string(&self.file).ok();
        text.and_then(|text| self.provider.packages(&text)).unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FileKind {
    Run,
    Doc,
    Src,
    Bin,
}

/// Where a file is installed: its path below the installation, `texmf-dist/tex/latex/a/a.sty`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    path: String,
    /// Where the part below the main TeX tree begins.
    inside: Option<usize>,
}

impl Installed {
    pub(super) fn in_main_tree(tree: &str, inside: &str) -> Self {
        Self { path: format!("{tree}{inside}"), inside: Some(tree.len()) }
    }

    pub(super) fn elsewhere(path: &str) -> Self {
        Self { path: path.to_string(), inside: None }
    }

    pub fn as_str(&self) -> &str {
        &self.path
    }

    /// The path below the main TeX tree, `None` for a file outside of it.
    pub fn in_tree(&self) -> Option<&str> {
        self.inside.map(|at| &self.path[at..])
    }
}

/// What an entry of a list stands for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    #[default]
    Package,
    /// Settings of the release: every installation of it has the same.
    Release,
    /// Settings of one installation, or the programs of its system.
    Machine,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub kind: FileKind,
    pub path: Installed,
    pub details: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub role: Role,
    pub category: String,
    pub revision: u32,
    pub shortdesc: String,
    pub longdesc: Vec<String>,
    /// The packages it needs. TeX Live's `00texlive.config` has settings of the list instead: `release/2026`.
    pub needs: Vec<String>,
    /// Whether it has programs. Each system's are in a package of their own, `NAME.SYSTEM`.
    pub programs: bool,
    /// Bytes of its archive, and of the one with its documentation.
    pub size: Option<u64>,
    pub doc_size: Option<u64>,
    pub sha512: Option<String>,
    /// Its entry in the TeX Catalogue, and what that says: `version`, `license`, `contact-home`.
    pub catalogue: Option<String>,
    pub catalogued: BTreeMap<String, String>,
    /// How many blocks of 4 KiB the files of each list take.
    pub blocks: BTreeMap<FileKind, u64>,
    pub files: Vec<File>,
}
