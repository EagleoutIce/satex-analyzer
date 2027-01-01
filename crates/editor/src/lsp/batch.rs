//! The server without a thread of its own, one message at a time, for the playground and `satex lsp --lines`. An edit only
//! updates the text, so questions are answered from the last analysis until `satex/analyze`.

use lsp_server::{Message, Notification, Response};

use super::frames::Out;

use super::{Engine, notification, respond, server_capabilities};

pub(super) struct Batch {
    pub(super) engine: Engine,
    pub(super) outbox: crossbeam_channel::Receiver<Notification>,
}

impl Batch {
    pub(super) fn new(
        cfg: crate::project::config::Config,
        configure: super::Configure,
        root: std::path::PathBuf,
        main: Option<std::path::PathBuf>,
    ) -> Self {
        let (tx, outbox) = crossbeam_channel::unbounded();
        Batch { engine: Engine::new(cfg, configure, root, main, tx), outbox }
    }

    pub(super) fn message(&mut self, text: &str) -> Vec<Out> {
        let engine = &mut self.engine;
        // Buried results are freed before a question, never before the next text's run.
        let message = match super::frames::parse(text.as_bytes()) {
            Ok(message) => message,
            Err(error) => return vec![Out::Refused(error)],
        };
        let edit = |m: &str| matches!(m, "textDocument/didChange" | "textDocument/didOpen" | "satex/analyze");
        if !matches!(&message, Message::Notification(n) if edit(&n.method)) || engine.buried.len() > 2 {
            engine.rest_buried();
        }
        let mut out = match message {
            Message::Request(req) => vec![Message::Response(match req.method.as_str() {
                "initialize" => Response::new_ok(req.id, serde_json::json!({"capabilities": server_capabilities()})),
                "shutdown" => Response::new_ok(req.id, ()),
                "textDocument/linkedEditingRange" => {
                    let found = super::linked(&req, |uri| engine.docs.get(uri).map(|d| &d.text), &engine.hovers);
                    Response::new_ok(req.id, found.unwrap_or(serde_json::Value::Null))
                }
                _ if read_only(&req) => {
                    let (id, stale) = (req.id.clone(), engine.newer_text());
                    let answer = crate::analysis::probe::abandonable(stale, || answer(engine, req));
                    answer.unwrap_or_else(|| Response::new_ok(id, serde_json::Value::Null))
                }
                _ => answer(engine, req),
            })],
            // `first`: analyzed before the others, or an unread input would answer a minute late.
            Message::Notification(not) if not.method == "satex/analyze" => {
                engine.typeset.early = not.params.get("typeset").and_then(|f| f.as_str()).and_then(|f| f.parse().ok());
                if not.params.get("files").is_some_and(|f| f.as_bool() == Some(true)) {
                    engine.outside_changed();
                    engine.unlooked = true;
                }
                let first: Option<lsp_types::Uri> = not.params.get("first").and_then(|f| f.as_str()?.parse().ok());
                // a file the document had left is shown again
                if let Some(f) = first.as_ref().filter(|f| engine.left.remove(f) && engine.docs.contains_key(f)) {
                    engine.mark_dirty(f);
                }
                if let Some(first) = first.as_ref().filter(|f| engine.dirty.contains(f)) {
                    engine.first(first);
                }
                // the page waits for the shown file's findings to end its run, so they are sent again
                let last = |e: &super::Engine| {
                    let f = first.as_ref().filter(|f| !e.dirty.contains(f))?;
                    let (run, p) = e.published.get(f)?;
                    let doc = e.docs.get(f)?;
                    let current =
                        run.upgrade().zip(doc.analysis.as_ref()).is_some_and(|(r, a)| std::rc::Rc::ptr_eq(&r, a));
                    current.then(|| (p.clone(), doc.version))
                };
                let before = last(engine).map(|(p, _)| p);
                // with none left to run the page is quiet: the idle work runs here
                let quiet = first.is_none() && engine.dirty.is_empty();
                let alone = first.as_ref().is_some_and(|f| engine.dirty.contains(f));
                engine.flush_some(if alone { 1 } else { usize::MAX });
                if quiet {
                    engine.settle();
                }
                let files = alone && !engine.dirty.is_empty();
                if !engine.cancelled && (files || engine.settle.is_some()) {
                    let more = lsp_server::Notification::new("satex/more".into(), serde_json::Value::Null);
                    let _ = engine.outbox.send(more);
                }
                if let Some(f) = first.as_ref() {
                    engine.publish_installed(f);
                }
                while engine.search() {}
                if let Some((mut again, version)) = last(engine).filter(|(now, _)| Some(now) == before.as_ref()) {
                    again.version = Some(version);
                    engine.send_diagnostics(vec![again]);
                }
                vec![]
            }
            #[cfg(target_os = "emscripten")]
            Message::Notification(not) if not.method == "satex/mail" => {
                engine.mail()();
                vec![]
            }
            Message::Notification(not) if not.method == "satex/keep" => {
                engine.keep_states();
                vec![]
            }
            Message::Notification(not) => {
                if let Some(m) = notification(not, |uri| engine.docs.get(uri).map(|d| d.text.as_str())) {
                    engine.step(m);
                }
                vec![]
            }
            Message::Response(_) => vec![],
        };
        out.extend(self.outbox.try_iter().map(Message::Notification));
        out.into_iter().map(Out::from).collect()
    }
}

fn answer(engine: &mut super::Engine, req: lsp_server::Request) -> Response {
    let mut send = |m| {
        engine.step(m);
        true
    };
    respond(&mut super::Asker { send: &mut send, until: None }, req, |_, _| Ok(serde_json::Value::Null))
}

/// Must match `readOnly` in doc/site/worker.ts.
fn read_only(req: &lsp_server::Request) -> bool {
    super::READ_ONLY.contains(&req.method.as_str())
        || req.method == "workspace/executeCommand"
            && req.params.get("command").and_then(|c| c.as_str()) == Some("satex/query")
}

#[cfg(not(target_os = "emscripten"))]
const CANCEL: &str = "{\"cancel\"";

/// `{"cancel":true}` or a closed stdin stops the run under way, as a newer text does.
#[cfg(not(target_os = "emscripten"))]
pub fn lines(
    cfg: crate::project::config::Config,
    configure: super::Configure,
    root: std::path::PathBuf,
    main: Option<std::path::PathBuf>,
) {
    use std::io::{BufRead, Write};
    use std::sync::atomic::Ordering::Relaxed;
    let mut batch = Batch::new(cfg, configure, root, main);
    let (tx, rx) = crossbeam_channel::unbounded::<String>();
    let reader = batch.engine.hovers.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let method = serde_json::from_str::<serde_json::Value>(&line).ok().map(|m| m["method"].clone());
            let edit = method
                .as_ref()
                .and_then(|m| m.as_str())
                .is_some_and(|m| m == "textDocument/didOpen" || m == "textDocument/didChange");
            if edit || line.starts_with(CANCEL) {
                reader.edits.fetch_add(1, Relaxed);
            }
            if tx.send(line).is_err() {
                break;
            }
        }
        reader.edits.fetch_add(1, Relaxed);
    });
    fn say(line: String) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{line}").and_then(|()| out.flush());
    }
    let outbox = batch.outbox.clone();
    let _hearing = crate::util::progress::listen(Box::new(move |now: &crate::util::progress::Status| {
        for note in outbox.try_iter() {
            say(serde_json::to_string(&note).unwrap_or_default());
        }
        say(serde_json::to_string(&Notification::new("satex/status".into(), now)).unwrap_or_default());
    }));
    for line in rx {
        if line.starts_with(CANCEL) {
            batch.engine.taken += 1;
            continue;
        }
        say(serde_json::to_string(&batch.message(&line)).unwrap_or_else(|_| "[]".into()));
    }
}
