//! Findings of the author's files that a root reads and the client has not open.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use lsp_types::{Diagnostic, PublishDiagnosticsParams, Uri};

#[derive(Default)]
pub(super) struct Beside {
    /// Per file, what each root's last run found there.
    found: HashMap<Uri, BTreeMap<PathBuf, Vec<Diagnostic>>>,
    /// What the client was last sent, only non-empty lists.
    told: HashMap<Uri, Vec<Diagnostic>>,
}

impl Beside {
    /// What `root`'s run found. A run that stopped early (`!whole`) takes nothing back.
    pub fn run(&mut self, root: &Path, run: Vec<PublishDiagnosticsParams>, whole: bool) -> Vec<Uri> {
        let mut touched = Vec::new();
        if whole {
            for (uri, roots) in &mut self.found {
                if !run.iter().any(|p| p.uri == *uri) && roots.remove(root).is_some() {
                    touched.push(uri.clone());
                }
            }
        }
        for p in run {
            if whole || !p.diagnostics.is_empty() {
                self.found.entry(p.uri.clone()).or_default().insert(root.to_path_buf(), p.diagnostics);
                touched.push(p.uri);
            }
        }
        touched
    }

    /// Takes back what roots no longer open found.
    pub fn keep_roots(&mut self, live: impl Fn(&Path) -> bool) -> Vec<Uri> {
        let mut touched = Vec::new();
        for (uri, roots) in &mut self.found {
            let before = roots.len();
            roots.retain(|root, _| live(root));
            if roots.len() != before {
                touched.push(uri.clone());
            }
        }
        touched
    }

    /// Whether the client holds a list from here, which it now stops doing.
    pub fn forget(&mut self, uri: &Uri) -> bool {
        self.told.remove(uri).is_some()
    }

    /// The lists to send for `uris`: each finding once, and only where the client holds another.
    pub fn news(&mut self, uris: Vec<Uri>, open: impl Fn(&Uri) -> bool) -> Vec<PublishDiagnosticsParams> {
        let mut out = Vec::new();
        for uri in uris {
            if open(&uri) {
                continue;
            }
            let mut all: Vec<Diagnostic> = Vec::new();
            for d in self.found.get(&uri).into_iter().flat_map(BTreeMap::values).flatten() {
                if !all.contains(d) {
                    all.push(d.clone());
                }
            }
            if all.as_slice() == self.told.get(&uri).map_or(&[][..], Vec::as_slice) {
                continue;
            }
            if all.is_empty() {
                self.told.remove(&uri);
            } else {
                self.told.insert(uri.clone(), all.clone());
            }
            out.push(PublishDiagnosticsParams { uri, diagnostics: all, version: None });
        }
        out
    }
}
