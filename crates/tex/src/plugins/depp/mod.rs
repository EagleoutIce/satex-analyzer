//! depp, the Dependency Printer for TeX Live (<https://gitlab.com/islandoftex/texmf/depp>,
//! `depp.dtx`). depp hooks every file LaTeX reads and names the TeX Live package it belongs to
//! by its TDS-tree position, then writes the packages to a dependency file (`DEPENDS.txt` by
//! default) in TeX Live's format.
//!
//! satex names the same packages with depp's rule and holds them against the project's
//! dependency file: a needed package missing from it is missing, and a listed one that no file
//! of the run comes from is unused.

use crate::engine::tex::Span;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// How files map to TeX Live packages, from `satex.yaml`'s `depp:`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DeppConfig {
    /// Patterns over a file's directory, the last capture naming the package, tried in order.
    /// depp's own: `tex/⟨format⟩/⟨package⟩/` belongs to `⟨package⟩`, and a font file to the last
    /// directory under `fonts/` (depp.dtx, `\_@@_guess_package_from_path:nnn`).
    pub rules: Vec<String>,
    /// Directory names that are not the package's name: `latex/base` is the
    /// `latex` package (depp.dtx, `\_@@_list_deps:`).
    pub renames: BTreeMap<String, String>,
    /// The dependency file, when it is not the one depp's options name. `satex lint --fix` edits it.
    #[serde(serialize_with = "crate::project::config::user_only")]
    pub file: Option<PathBuf>,
}

impl Default for DeppConfig {
    fn default() -> Self {
        DeppConfig {
            rules: vec![".+/tex/[^/]+/([^/]+)".into(), ".+/fonts/.+/([^/]+)".into()],
            renames: [("base".to_string(), "latex".to_string())].into_iter().collect(),
            file: None,
        }
    }
}

impl DeppConfig {
    pub fn compiled(&self) -> Vec<regex::Regex> {
        let read = |rule: &String| {
            let bad = |e| crate::project::config::warn(format!("satex: depp.rules `{rule}` ignored: {e}"));
            regex::Regex::new(rule).map_err(bad).ok()
        };
        self.rules.iter().filter_map(read).collect()
    }

    /// The TeX Live package a file belongs to, when it is in a TDS tree.
    pub fn package_of(&self, path: &str) -> Option<String> {
        package_of(path, &self.compiled(), &self.renames)
    }
}

pub fn package_of(path: &str, rules: &[regex::Regex], renames: &BTreeMap<String, String>) -> Option<String> {
    let path = path.replace('\\', "/");
    let dir = Path::new(&path).parent()?.to_str()?.to_string();
    let found = rules.iter().find_map(|rule| {
        rule.captures(&dir).and_then(|c| c.iter().skip(1).flatten().last().map(|m| m.as_str().to_string()))
    })?;
    Some(renames.get(&found).cloned().unwrap_or(found))
}

/// A package the run needs: where it is first loaded, and which of its
/// files it reads.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Needed {
    pub package: String,
    pub span: Span,
    pub files: Vec<String>,
}

/// One line of TeX Live's `DEPENDS.txt`: an optional `hard` or `soft` directive, package names, `#` comments.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Declared {
    pub package: String,
    pub directive: Option<String>,
    pub line: usize,
}

/// What depp would write, and what the project's dependency file says.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Depp {
    /// Where depp is loaded, with its options, when it is.
    pub loaded: Option<(Span, Vec<String>)>,
    pub needed: Vec<Needed>,
    /// The dependency file and its entries, when it exists.
    pub file: Option<PathBuf>,
    pub declared: Vec<Declared>,
    /// What depp's options leave out, and what they add.
    pub ignored: Vec<String>,
    pub binaries: Vec<String>,
}

impl Depp {
    /// Needed, and not in the dependency file.
    pub fn missing(&self) -> Vec<&Needed> {
        if self.file.is_none() {
            return Vec::new();
        }
        self.needed.iter().filter(|n| !self.declared.iter().any(|d| d.package == n.package)).collect()
    }

    /// In the dependency file, and nothing the run reads comes from it.
    pub fn unused(&self) -> Vec<&Declared> {
        self.declared
            .iter()
            .filter(|d| {
                !self.needed.iter().any(|n| n.package == d.package)
                    && !self.binaries.contains(&d.package)
                    && !self.ignored.contains(&d.package)
            })
            .collect()
    }

    pub fn describe(&self) -> String {
        let mut text = format!("{} TeX Live packages", self.needed.len());
        if let Some(file) = &self.file {
            let name = file.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            text.push_str(&format!(
                ". {name} lists {}, {} missing, {} unused",
                self.declared.len(),
                self.missing().len(),
                self.unused().len()
            ));
        }
        text
    }
}
