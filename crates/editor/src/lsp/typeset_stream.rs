use super::{handlers, notify_to};
use crate::analysis::machine::{Analysis, RunHooks};
use crossbeam_channel::Sender;
use lsp_server::Notification;
use lsp_types::Uri;
use serde_json::Value as Json;
use std::rc::Rc;

#[derive(Default)]
pub(super) struct TypesetStream {
    pub(super) early: Option<Uri>,
    sent: Option<(Uri, u64, Rc<Vec<handlers::RowAt>>)>,
    serial: u64,
    pub(super) part: usize,
}

impl TypesetStream {
    pub(super) fn new(part: usize) -> Self {
        TypesetStream { part, ..Default::default() }
    }

    pub(super) fn hooks(&self, uri: &Uri, version: Option<i32>, out: &Sender<Notification>) -> RunHooks {
        if self.early.as_ref() != Some(uri) {
            return RunHooks::default();
        }
        let sent = self.sent.as_ref().filter(|(u, ..)| u == uri).map(|(_, serial, rows)| (*serial, rows.clone()));
        let preview = sent.map(|(base, rows)| {
            let (uri, out) = (uri.clone(), out.clone());
            Box::new(move |run: Analysis, path: &str, lo, hi| {
                if let Some(Json::Object(mut patch)) = handlers::typeset_patch(&rows, &run, path, lo, hi) {
                    let fresh = patch.remove("rows").unwrap_or_default();
                    patch.insert("base".into(), base.into());
                    let mut head = head(&uri, version, true);
                    head.insert("patch".into(), patch.into());
                    head.insert("rows".into(), fresh);
                    note(&out, head);
                }
            }) as crate::analysis::machine::Preview
        });
        let (uri, out, part) = (uri.clone(), out.clone(), self.part);
        let provisional: crate::analysis::machine::Lax =
            Box::new(move |run| drop(send(&out, head(&uri, version, true), &run, part, None)));
        RunHooks { preview, provisional: Some(provisional) }
    }

    pub(super) fn finished(
        &mut self,
        uri: &Uri,
        version: Option<i32>,
        analysis: &Analysis,
        out: &Sender<Notification>,
    ) {
        if self.early.as_ref() != Some(uri) {
            return;
        }
        // unique across server runs: a page outliving its server never mixes up bases
        let fresh = || crate::util::unix_now().as_micros() as u64;
        self.serial = if self.serial == 0 { (fresh() & ((1 << 52) - 1)).max(1) } else { self.serial + 1 };
        let mut head = head(uri, version, false);
        head.insert("serial".into(), self.serial.into());
        let base = self.sent.take().filter(|(u, ..)| u == uri).map(|(_, serial, rows)| (serial, rows));
        let rows = send(out, head, analysis, self.part, base.as_ref().map(|(serial, rows)| (*serial, &rows[..])));
        self.sent = Some((uri.clone(), self.serial, Rc::new(rows)));
    }
}

fn head(uri: &Uri, version: Option<i32>, preview: bool) -> serde_json::Map<String, Json> {
    let mut head = serde_json::Map::new();
    head.insert("uri".into(), serde_json::json!(uri));
    head.insert("version".into(), serde_json::json!(version));
    if preview {
        head.insert("preview".into(), Json::Bool(true));
    }
    head
}

fn send(
    out: &Sender<Notification>,
    mut head: serde_json::Map<String, Json>,
    analysis: &Analysis,
    part: usize,
    base: Option<(u64, &[handlers::RowAt])>,
) -> Vec<handlers::RowAt> {
    let (mut rows, mut k, mut at) = (Vec::new(), 0u64, Vec::new());
    let mut keep = base.map(|_| 0usize);
    let mut flush = |rows: &mut Vec<Json>, keep: &mut Option<usize>, more: bool| {
        if let (Some(keep), Some((serial, _))) = (keep.take(), base) {
            head.insert("keep".into(), keep.into());
            head.insert("base".into(), serial.into());
        }
        let mut params = head.clone();
        params.insert("rows".into(), Json::Array(std::mem::take(rows)));
        params.insert("part".into(), k.into());
        params.insert("more".into(), more.into());
        note(out, params);
        k += 1;
    };
    handlers::typeset_each(analysis, |row| {
        at.push(handlers::RowAt::of(&row));
        if let (Some(kept), Some((_, base))) = (keep, base)
            && rows.is_empty()
            && base.get(kept).is_some_and(|was| was.hash == at[kept].hash)
        {
            keep = Some(kept + 1);
            return;
        }
        if part > 0 && rows.len() >= part {
            flush(&mut rows, &mut keep, true);
        }
        rows.push(row);
    });
    flush(&mut rows, &mut keep, false);
    at
}

fn note(out: &Sender<Notification>, params: serde_json::Map<String, Json>) {
    notify_to(out, Notification { method: "satex/typesetRows".into(), params: Json::Object(params) });
}
