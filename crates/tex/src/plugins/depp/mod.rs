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

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct DeppConfig {
    pub rules: Vec<String>,
    pub renames: BTreeMap<String, String>,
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

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Needed {
    pub package: String,
    pub span: Span,
    pub files: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Declared {
    pub package: String,
    pub directive: Option<String>,
    pub line: usize,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Depp {
    pub loaded: Option<(Span, Vec<String>)>,
    pub needed: Vec<Needed>,
    pub file: Option<PathBuf>,
    pub declared: Vec<Declared>,
    pub ignored: Vec<String>,
    pub binaries: Vec<String>,
}

impl Depp {
    pub fn missing(&self) -> Vec<&Needed> {
        if self.file.is_none() {
            return Vec::new();
        }
        self.needed.iter().filter(|n| !self.declared.iter().any(|d| d.package == n.package)).collect()
    }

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
