//! Findings while a run goes on (`stream:` in `satex.yaml`): each prefix is linted, findings the rest of the document may
//! still change are provisional, and the final publish replaces all.

use super::{Engine, SETTLED_NOTIFICATION, handlers, notify_to, publish, settled_params, unsilenced, version_of};
use crate::analysis::machine::{Analysis, Stream};
use crate::fixed::HashMap;
use lsp_server::Notification;
use lsp_types::{Diagnostic, Uri};
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub(super) type Sent = Rc<std::cell::RefCell<HashMap<Uri, Vec<Diagnostic>>>>;

pub(super) type Shows = Rc<std::cell::RefCell<HashMap<Uri, (bool, Vec<Diagnostic>)>>>;

fn same(a: &Diagnostic, b: &Diagnostic) -> bool {
    (a.range, &a.code) == (b.range, &b.code)
}

fn provisional(mut d: Diagnostic, all: bool) -> Diagnostic {
    let data = d.data.get_or_insert_with(|| serde_json::json!({}));
    if data.is_object() && (all || data.get("settled").is_none()) {
        data["provisional"] = true.into();
    }
    d
}

impl Engine {
    pub(super) fn shows(&self) -> Shows {
        let none = std::rc::Weak::new();
        let shows =
            self.published.iter().map(|(uri, (run, p))| (uri.clone(), (run.ptr_eq(&none), p.diagnostics.clone())));
        Rc::new(std::cell::RefCell::new(shows.collect()))
    }

    pub(super) fn stream(&self, root: &Path, cfg: &crate::project::config::Config, last: Shows) -> Stream {
        let (outbox, silenced, root) = (self.outbox.clone(), self.silenced.clone(), root.to_path_buf());
        let open: Vec<PathBuf> = self.docs.values().map(|d| d.path.clone()).collect();
        let versions: Vec<(PathBuf, i32)> = self.docs.values().map(|d| (d.path.clone(), d.version)).collect();
        let (sent, runs) = (self.streamed.clone(), cfg.limits.build_runs);
        sent.borrow_mut().clear();
        Box::new(move |prefix: Analysis| {
            crate::project::overlay::aside(|| {
                let (found, may) = handlers::prefix_findings(&prefix);
                let records = unsilenced(&silenced, found);
                let may: Vec<(&str, u64)> =
                    (may.iter()).filter_map(|r| Some((r.get("code")?.as_str()?, r.get("line")?.as_u64()?))).collect();
                let undecided = |d: &Diagnostic| {
                    let rule = d.data.as_ref().and_then(|data| data["rule"].as_str()).unwrap_or_default();
                    may.contains(&(rule, u64::from(d.range.start.line) + 1))
                        || crate::linter::explanation(rule).is_some_and(|r| !crate::linter::prefix_reads(&prefix, r))
                };
                let open: Vec<&Path> = open.iter().map(PathBuf::as_path).collect();
                let mut fixes = HashMap::default();
                for mut p in publish(&mut fixes, &prefix, records, &root, &open) {
                    p.diagnostics =
                        std::mem::take(&mut p.diagnostics).into_iter().map(|d| provisional(d, false)).collect();
                    p.version = version_of(&versions, &p.uri);
                    let mut sent = sent.borrow_mut();
                    let all = sent.entry(p.uri.clone()).or_default();
                    let new: Vec<_> =
                        p.diagnostics.iter().filter(|d| !all.iter().any(|s| same(s, d))).cloned().collect();
                    all.extend(new);
                    drop(sent);
                    let last = last.borrow();
                    let (fresh, shown) = last.get(&p.uri).map_or((true, &[][..]), |(fresh, shown)| (*fresh, shown));
                    let names = prefix.file_names();
                    let named = handlers::uri_to_path(&p.uri).and_then(|path| {
                        names.iter().map(|f| Path::new(f.as_str())).find(|f| crate::project::paths::same_file(f, &path))
                    });
                    let silent = crate::linter::silent(&prefix);
                    let unread = |d: &&Diagnostic| {
                        let read = named.is_some_and(|path| prefix.read_line(path, d.range.start.line + 1));
                        silent || !read || undecided(d)
                    };
                    let kept: Vec<_> = (shown.iter().filter(unread))
                        .filter(|d| !p.diagnostics.iter().any(|new| same(new, d)))
                        .map(|d| provisional(d.clone(), false))
                        .collect();
                    p.diagnostics.extend(kept);
                    if fresh && !p.diagnostics.is_empty() {
                        let mut all = p.clone();
                        all.diagnostics = all.diagnostics.into_iter().map(|d| provisional(d, true)).collect();
                        notify_to(&outbox, Notification::new("textDocument/publishDiagnostics".into(), all));
                    }
                    let mut params = settled_params(&p, &fixes);
                    params["run"] = crate::util::progress::run().into();
                    params["runs"] = runs.into();
                    params["partial"] = true.into();
                    notify_to(&outbox, Notification::new(SETTLED_NOTIFICATION.into(), params));
                }
            })
        })
    }

    /// a run cut short takes none back, as what it did not read may hold them
    pub(super) fn streamed_end(&self, analysis: &Analysis) {
        let sent = std::mem::take(&mut *self.streamed.borrow_mut());
        if analysis.stopped() {
            return;
        }
        let stands = |uri: &Uri, d: &Diagnostic| {
            self.published.get(uri).is_some_and(|(_, p)| p.diagnostics.iter().any(|now| same(now, d)))
        };
        let (mut all, mut back) = (0, Vec::new());
        for (uri, d) in sent.iter().flat_map(|(uri, ds)| ds.iter().map(move |d| (uri, d))) {
            all += 1;
            if !stands(uri, d) {
                let file = handlers::uri_to_path(uri).unwrap_or_default();
                let file = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let rule = d.data.as_ref().and_then(|data| data["rule"].as_str()).unwrap_or_default();
                back.push(format!("{file}:{} {rule}", d.range.start.line + 1));
            }
        }
        if !back.is_empty() {
            crate::util::progress::note!(
                "satex: of {all} findings shown while the run went on, its end took back {}: {}",
                back.len(),
                back.join(", ")
            );
        }
    }
}
