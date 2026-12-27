//! `satex lsp`: a synchronous LSP facade over the queries and lints of [`crate::cli`]. It has no analysis logic of its own.
//!
//! One engine thread owns the interpreter and every [`Analysis`]. `Machine` uses `Rc` (see [`crate::project::overlay`]), so an `Analysis` cannot cross threads. The engine answers every request and sends back only `Send` values. The connection thread (stdio or TCP) frames JSON-RPC and forwards it.
//!
//! `didOpen`/`didChange`/`didSave` mark a document dirty. The engine re-analyzes it after `lsp.debounce_ms` of quiet. An edit during the debounce replaces the pending text, so a stale run never starts.
//!
//! An input file is analyzed through its root: the `% !TeX root` line, else the first candidate root (`Discovery::candidate_roots`) whose run reads it. A root's run is reused while the open buffers' texts are those it read.

// Uri's interior mutability is a cache, not part of Eq/Hash: safe as a map key.
#![allow(clippy::mutable_key_type)]

use crate::analysis::facts::Code;
mod argument_hover;
mod batch;
mod bib;
#[cfg(not(target_os = "emscripten"))]
pub use batch::lines;
mod context;
mod dialogs;
mod directive;
mod disk;
mod frames;
mod graphic;
mod handlers;
pub use disk::Configure;
pub use handlers::{completion, environment_insertion, insertion, names_offered};
mod labels;
mod offers;
pub mod plugins;
pub mod registry;
mod search;
pub(crate) mod snapshot;
pub mod templates;
pub use plugins::{INTEGRATIONS, list as type_plugins, plugin_features, works_in};
mod missing;
pub mod store;
mod stream;
mod tabular;
mod tblr;
mod type_at;
mod typeset_stream;
mod unreached;
#[cfg(target_os = "emscripten")]
mod wasm;
mod writing;

use crate::fixed::HashMap;
use crate::plugins::discovery;
use crate::queries::{published, request};
use crate::util::ends::Ends as _;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TryRecvError, select};
use frames::{Client, In, Out};
use lsp_server::{ErrorCode, Message, Notification, Request, Response};
use lsp_types::{
    CodeActionParams, CodeActionProviderCapability, CompletionOptions, CompletionParams, DidChangeTextDocumentParams,
    DidCloseTextDocumentParams, DidOpenTextDocumentParams, DidSaveTextDocumentParams, DocumentHighlightParams,
    DocumentSymbolParams, ExecuteCommandOptions, ExecuteCommandParams, GotoDefinitionParams, Hover, HoverParams,
    HoverProviderCapability, Location, OneOf, Position, PublishDiagnosticsParams, ReferenceParams, RenameOptions,
    RenameParams, ServerCapabilities, TextDocumentSyncCapability, TextDocumentSyncKind, Uri,
};
use serde_json::Value as Json;

use crate::analysis::machine::{Analysis, Machine, RunHooks};
use crate::project::config::Config;
use crate::text::Text;

/// The `workspace/executeCommand` for queries: one argument, a `satex query --request` body (`doc/wiki/queries.md`),
/// without `file` when it means the sending document.
const EXECUTE_COMMAND: &str = "satex/query";

/// The answer to a style prompt, `{code, answer}` with `answer` `off` or
/// `keep`, recorded in the project's `satex.yaml`.
const STYLE_COMMAND: &str = "satex/style";

/// A new project (`crates/editor/src/lsp/templates.rs` `request`): `{template, options}` or `{from}`, written into `dir` when given,
/// else answered with its files. `satex/templates` lists the templates.
const NEW_COMMAND: &str = "satex/newDocument";

/// The prompt's answers, as `window/showMessageRequest` offers them.
const STYLE_ANSWERS: [(&str, Option<crate::project::config::StyleChoice>); 4] = [
    ("Yes, turn it off", Some(crate::project::config::StyleChoice::Off)),
    (SHOW_FIRST, None),
    ("No", None),
    ("Never ask", Some(crate::project::config::StyleChoice::Keep)),
];

/// Hovers of control sequences by document and name (`None` if none). Shared with the connection thread, which answers
/// from them while the engine analyzes. Filled on demand, and while idle for the most used names.
type Hovers = std::sync::Arc<Kept>;

#[derive(Default)]
struct Kept {
    hovers: std::sync::Mutex<HashMap<(Uri, String), Option<String>>>,
    /// Set while the engine analyzes: the connection thread then answers from kept hovers, without the cursor's part.
    analyzing: std::sync::atomic::AtomicBool,
    /// Texts opened or changed, counted as they arrive and as the engine takes them. A run that started with fewer
    /// taken is stale.
    edits: std::sync::atomic::AtomicU64,
    /// What a completion lists where the engine does not answer in time.
    offers: std::sync::Mutex<offers::Offers>,
}

impl std::ops::Deref for Kept {
    type Target = std::sync::Mutex<HashMap<(Uri, String), Option<String>>>;
    fn deref(&self) -> &Self::Target {
        &self.hovers
    }
}

/// How many lines around the last edit or question the commands stand on whose hovers are computed ahead.
const NEAR: u32 = 8;

/// Exits once the editor is gone: the `processId` from `initialize`, else the starting parent. A hard-killed editor
/// closes no pipe, so its servers would live on.
fn watch_client(params: &serde_json::Value, every_ms: u64) {
    #[cfg(unix)]
    {
        let given = params.get("processId").and_then(|p| p.as_u64()).and_then(|p| u32::try_from(p).ok());
        let parent = std::os::unix::process::parent_id();
        if every_ms == 0 {
            return;
        }
        let _ = std::thread::Builder::new().name("client-watch".into()).spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(every_ms));
                if !client_alive(given, parent) {
                    std::process::exit(0);
                }
            }
        });
    }
    #[cfg(not(unix))]
    let _ = (params, every_ms);
}

/// The editor runs: its given process exists, or without one the parent did not change.
#[cfg(unix)]
fn client_alive(given: Option<u32>, parent: u32) -> bool {
    match given {
        Some(pid) => process_exists(pid),
        None => std::os::unix::process::parent_id() == parent,
    }
}

/// Whether process `pid` exists: a signal 0 to it is delivered or only refused.
#[cfg(unix)]
fn process_exists(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else { return false };
    // SAFETY: signal 0 sends nothing; kill only checks that the process exists.
    unsafe { libc::kill(pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) }
}

#[cfg_attr(target_os = "emscripten", allow(unreachable_code))]
pub fn serve(cfg: Config, configure: Configure, root: PathBuf, main: Option<PathBuf>) -> Result<(), String> {
    #[cfg(target_os = "emscripten")]
    wasm::serve(cfg, configure, root, main);
    let given = std::env::var(TOKEN_VAR).ok().filter(|t| !t.is_empty());
    // every client on TCP knows a secret, one of this start where none is given
    let token = cfg.lsp.port.map(|_| {
        given.clone().unwrap_or_else(|| {
            let minted = crate::project::trust::token();
            eprintln!("satex lsp: the client sends this as `initializationOptions.token`: {minted}");
            minted
        })
    });
    let client = frames::open(cfg.lsp.port.map(|port| (cfg.lsp.host.as_str(), port)), given.is_some())?;
    let params = match initialize(&client, token.as_deref()) {
        Ok(params) => params,
        Err(why) => {
            client.close();
            return Err(why);
        }
    };
    // Answer under the folder's spelling as the client opened it, so a symlinked folder keeps its symlink (#17).
    watch_client(&params, cfg.lsp.client_check_ms);
    let named = client_roots(&params);
    let root = named.first().cloned().unwrap_or(root);
    let (engine_tx, engine_rx) = crossbeam_channel::unbounded::<EngineMsg>();
    let (outbox, outbox_rx) = crossbeam_channel::unbounded::<Notification>();
    // Status for the editor's status bar (`satex/status`, empty `text` when idle). Sent in order with the diagnostics,
    // so a run's end follows its findings.
    let status = outbox.clone();
    let hearing = crate::util::progress::listen(Box::new(move |now: &crate::util::progress::Status| {
        let _ = status.send(Notification::new("satex/status".into(), now));
    }));

    // First start: the background build question, as the terminal asks it.
    let setup = cfg.clone();
    if let Some(ask) = setup_prompt(&setup) {
        let _ = client.out.send(Message::Request(ask).into());
    }
    let debounce = Duration::from_millis(cfg.lsp.debounce_ms.max(1));
    let hovers = Hovers::default();
    let engine_hovers = hovers.clone();
    // Mined package docs: their names' hovers are asked again.
    let weak = std::sync::Arc::downgrade(&hovers);
    crate::plugins::docs::index(&cfg.docs).subscribe(Box::new(move |names| {
        let names: std::collections::HashSet<&String> = names.iter().collect();
        // Also hovers citing a mined name, e.g. aliases ("of `\\xspace`").
        let names_one =
            |m: &Option<String>| m.as_ref().is_some_and(|m| names.iter().any(|n| m.contains(&format!("`\\{n}`"))));
        if let Some(hovers) = weak.upgrade() {
            crate::util::lock(&hovers).retain(|(_, n), m| !names.contains(n) && !names_one(m));
        }
    }));
    crate::plugins::discovery::set_workspace(named.clone());
    let engine = std::thread::Builder::new()
        .stack_size(cfg.limits.stack.as_u64() as usize)
        .spawn(move || {
            handlers::VIEW.with_borrow_mut(|view| named.iter().for_each(|r| view.add(r)));
            let engine = Engine::new(cfg, configure, root, main, outbox).with_hovers(engine_hovers).with_folders(named);
            engine_loop(engine_rx.clone(), Engine { inbox: Some(engine_rx), ..engine }, debounce)
        })
        .map_err(|e| e.to_string())?;

    let result = main_loop(&client, &engine_tx, &outbox_rx, &hovers, &params, &setup);
    crate::analysis::probe::stop_all();
    let _ = engine_tx.send(EngineMsg::Shutdown);
    let _ = engine.join();
    drop(hearing);
    client.close();
    result
}

fn server_capabilities() -> ServerCapabilities {
    ServerCapabilities {
        text_document_sync: Some(TextDocumentSyncCapability::Kind(TextDocumentSyncKind::INCREMENTAL)),
        hover_provider: Some(HoverProviderCapability::Simple(true)),
        definition_provider: Some(OneOf::Left(true)),
        references_provider: Some(OneOf::Left(true)),
        document_symbol_provider: Some(OneOf::Left(true)),
        document_highlight_provider: Some(OneOf::Left(true)),
        color_provider: Some(lsp_types::ColorProviderCapability::Simple(true)),
        document_link_provider: Some(lsp_types::DocumentLinkOptions {
            resolve_provider: Some(false),
            work_done_progress_options: Default::default(),
        }),
        linked_editing_range_provider: Some(lsp_types::LinkedEditingRangeServerCapabilities::Simple(true)),
        workspace_symbol_provider: Some(OneOf::Left(true)),
        rename_provider: Some(OneOf::Right(RenameOptions {
            prepare_provider: Some(true),
            work_done_progress_options: Default::default(),
        })),
        signature_help_provider: Some(lsp_types::SignatureHelpOptions {
            trigger_characters: Some(vec!["{".into(), "[".into()]),
            retrigger_characters: Some(vec!["}".into(), "]".into()]),
            work_done_progress_options: Default::default(),
        }),
        completion_provider: Some(CompletionOptions {
            // a key list's next item opens with nothing typed: after `{`, `[`, `,` and `=`
            trigger_characters: Some(["\\", "{", "[", ",", "="].map(String::from).to_vec()),
            resolve_provider: Some(true),
            ..Default::default()
        }),
        code_action_provider: Some(CodeActionProviderCapability::Simple(true)),
        code_lens_provider: Some(lsp_types::CodeLensOptions { resolve_provider: Some(false) }),
        inlay_hint_provider: Some(OneOf::Left(true)),
        execute_command_provider: Some(ExecuteCommandOptions {
            commands: vec![EXECUTE_COMMAND.to_string(), STYLE_COMMAND.to_string(), NEW_COMMAND.to_string()],
            ..Default::default()
        }),
        experimental: Some(serde_json::json!({ "satex": registry::registry() })),
        ..Default::default()
    }
}

// --- connection thread: frames JSON-RPC, forwards to the engine --------

/// The error a request gets outside the session: before `initialize`, after `shutdown`.
fn refused(req: Request, code: ErrorCode, when: &str) -> Out {
    Message::Response(Response::new_err(req.id, code as i32, format!("`{}` {when}", req.method))).into()
}

const NO_SHUTDOWN: &str = "the language client sent `exit` without `shutdown`";

/// Waits for `initialize` and answers it: its params.
fn initialize(client: &Client, token: Option<&str>) -> Result<Json, String> {
    loop {
        match client.incoming.recv() {
            Ok(In::Message(Message::Request(req))) if req.method == "initialize" => {
                if token.is_some_and(|token| req.params["initializationOptions"]["token"] != token) {
                    let why = format!("`initializationOptions.token` is not {TOKEN_VAR}");
                    let error = Response::new_err(req.id, ErrorCode::InvalidRequest as i32, why.clone());
                    let _ = client.out.send(Message::Response(error).into());
                    return Err(why);
                }
                let result = serde_json::json!({ "capabilities": server_capabilities() });
                let _ = client.out.send(Message::Response(Response::new_ok(req.id, result)).into());
                return Ok(req.params);
            }
            Ok(In::Message(Message::Request(req))) => {
                let _ = client.out.send(refused(req, ErrorCode::ServerNotInitialized, "came before `initialize`"));
            }
            Ok(In::Message(Message::Notification(not))) if not.method == "exit" => return Err(NO_SHUTDOWN.into()),
            Ok(In::Message(_)) => {}
            Ok(In::Refused(error)) => drop(client.out.send(Out::Refused(error))),
            Ok(In::End(Some(why))) => return Err(why),
            Ok(In::End(None)) | Err(_) => {
                return Err("the language client closed the connection before `initialize`".into());
            }
        }
    }
}

/// The secret a client on TCP gives in its `initializationOptions`.
const TOKEN_VAR: &str = "SATEX_LSP_TOKEN";

/// How long the server waits for `exit` after `shutdown`.
const EXIT_WAIT: Duration = Duration::from_secs(30);

/// After `shutdown`: refuses every request until `exit`, or until the client is gone.
fn await_exit(client: &Client) -> Result<(), String> {
    loop {
        match client.incoming.recv_timeout(EXIT_WAIT) {
            Ok(In::Message(Message::Request(req))) => {
                let _ = client.out.send(refused(req, ErrorCode::InvalidRequest, "came after `shutdown`"));
            }
            Ok(In::Message(Message::Notification(not))) if not.method == "exit" => return Ok(()),
            Ok(In::Message(_)) => {}
            Ok(In::Refused(error)) => drop(client.out.send(Out::Refused(error))),
            Ok(In::End(_)) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Err(RecvTimeoutError::Timeout) => return Err("the language client sent no `exit` after `shutdown`".into()),
        }
    }
}

fn main_loop(
    client: &Client,
    engine_tx: &Sender<EngineMsg>,
    outbox: &Receiver<Notification>,
    hovers: &Hovers,
    params: &Json,
    setup: &Config,
) -> Result<(), String> {
    let refreshes = refreshes(params);
    let say = |m: Message| drop(client.out.send(m.into()));
    // The open documents' text, to find the name under a hover here.
    let mut texts: HashMap<Uri, String> = HashMap::default();
    let mut prompts: HashMap<lsp_server::RequestId, Json> = HashMap::default();
    let mut findings: Findings = HashMap::default();
    let mut refreshed = 0u64;
    let mut missing = missing::Missing::new(setup);
    let then = || {
        let out = client.out.clone();
        let say = move |text: &str| {
            let params = serde_json::json!({ "type": 3, "message": format!("satex: {text}") });
            let _ = out.send(Message::Notification(Notification::new("window/showMessage".into(), params)).into());
        };
        missing::Then { say: Box::new(say), arrived: engine_tx.clone() }
    };
    loop {
        select! {
            recv(client.incoming) -> msg => {
                let msg = match msg {
                    Ok(In::Message(msg)) => msg,
                    Ok(In::Refused(error)) => {
                        let _ = client.out.send(Out::Refused(error));
                        continue;
                    }
                    Ok(In::End(why)) => return why.map_or(Ok(()), Err),
                    Err(_) => return Ok(()),
                };
                match msg {
                    Message::Request(req) => {
                        match req.method.as_str() {
                            "shutdown" => {
                                say(Message::Response(Response::new_ok(req.id, ())));
                                // nothing asks for the run under way any more
                                crate::analysis::probe::stop_all();
                                return await_exit(client);
                            }
                            "initialize" => {
                                let _ = client.out.send(refused(req, ErrorCode::InvalidRequest, "came twice"));
                                continue;
                            }
                            _ => {}
                        }
                        let cards = rule_cards(&req, &findings);
                        if let Some(hover) = kept_hover(&req, &texts, hovers).or_else(|| linked(&req, |uri| texts.get(uri))) {
                            say(Message::Response(with_cards(Response::new_ok(req.id, hover), cards)));
                            continue;
                        }
                        // Each request is answered on its own thread: one the engine holds until its run ends (a code
                        // action) must not block the requests behind it.
                        let (handed, reached) = crossbeam_channel::bounded::<()>(1);
                        let (engine, out) = (engine_tx.clone(), client.out.clone());
                        let within = Duration::from_millis(setup.lsp.answer_ms);
                        let waited = (!within.is_zero() && WAITED_FOR.contains(&req.method.as_str()))
                            .then(|| (hovers.clone(), asked_text(&req, &texts), std::time::Instant::now() + within));
                        std::thread::spawn(move || {
                            let mut handed = Some(handed);
                            let mut send = |m| {
                                let sent = to_engine(&engine, m);
                                handed.take().map(|h| h.send(()));
                                sent
                            };
                            let response = match waited {
                                Some((hovers, text, until)) => {
                                    respond(&mut Asker { send: &mut send, until: Some(until) }, req, |method, params| {
                                        known(method, params, &text, &hovers)
                                    })
                                }
                                None => respond(&mut Asker { send: &mut send, until: None }, req, |_, _| Ok(Json::Null)),
                            };
                            let _ = out.send(Message::Response(with_cards(response, cards)).into());
                        });
                        // The request reaches the engine before the next edit does: it is of the text it saw.
                        let _ = reached.recv();
                    }
                    Message::Notification(not) if not.method == "exit" => return Err(NO_SHUTDOWN.into()),
                    Message::Notification(not) if not.method == "initialized" => {
                        if watches(params) {
                            say(Message::Request(watch_files()));
                        }
                    }
                    Message::Notification(not) => {
                        if let Some(m) = notification(not, |uri| texts.get(uri).map(String::as_str)) {
                            match &m {
                                EngineMsg::Open(uri, _, text, _) | EngineMsg::Change(uri, text, _) => {
                                    texts.insert(uri.clone(), text.clone());
                                    hovers.edits.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                }
                                EngineMsg::Close(uri) => {
                                    texts.remove(uri);
                                }
                                _ => {}
                            }
                            to_engine(engine_tx, m);
                        }
                    }
                    Message::Response(answer) if answer.id == SETUP_ID.to_string().into() => {
                        setup_answered(setup, answer_title(&answer));
                    }
                    Message::Response(answer) if answer.id == missing::ID.to_string().into() => {
                        missing.answered(answer_title(&answer), then());
                    }
                    Message::Response(answer) => {
                        if let Some(candidate) = prompts.remove(&answer.id) {
                            if answer_title(&answer) == Some(SHOW_FIRST) {
                                let first = &candidate["first"];
                                let at = |k: &str| first[k].as_u64().unwrap_or(1).saturating_sub(1) as u32;
                                let pos = serde_json::json!({ "line": at("line"), "character": at("col") });
                                let uri = handlers::path_uri(first["path"].as_str().unwrap_or_default());
                                let params = serde_json::json!({ "uri": uri, "takeFocus": true, "selection": { "start": pos, "end": pos } });
                                let id = lsp_server::RequestId::from(format!("satex-show-{}", prompts.len()));
                                say(Message::Request(Request::new(id, "window/showDocument".into(), params)));
                                let id = lsp_server::RequestId::from(format!("satex-style-{}-again", answer.id));
                                say(Message::Request(style_prompt(id.clone(), &candidate)));
                                prompts.insert(id, candidate);
                            } else if let Some(choice) = style_choice(&answer) {
                                let code = candidate["code"].as_str().unwrap_or_default().to_string();
                                to_engine(engine_tx, EngineMsg::Style(code, choice, crossbeam_channel::bounded(1).0));
                            }
                        }
                    }
                }
            }
            recv(outbox) -> note => match note {
                Ok(note) if note.method == REFRESH => {
                    for method in &refreshes {
                        refreshed += 1;
                        let id = lsp_server::RequestId::from(format!("satex-refresh-{refreshed}"));
                        say(Message::Request(Request::new(id, method.to_string(), Json::Null)));
                    }
                }
                Ok(note) if note.method == missing::NOTE => {
                    if let Some(ask) = missing.lacked(&note, then()) {
                        say(Message::Request(ask));
                    }
                }
                Ok(note) if note.method == STYLE_NOTIFICATION => {
                    for candidate in note.params["candidates"].as_array().into_iter().flatten() {
                        let id = lsp_server::RequestId::from(format!("satex-style-{}", prompts.len()));
                        prompts.insert(id.clone(), candidate.clone());
                        say(Message::Request(style_prompt(id, candidate)));
                    }
                }
                Ok(note) => {
                    if note.method == "textDocument/publishDiagnostics"
                        && let Ok(params) = serde_json::from_value::<PublishDiagnosticsParams>(note.params.clone())
                    {
                        let rules = params.diagnostics.iter().filter_map(|d| Some((d.range, d.data.as_ref()?.get("rule")?.as_str()?.to_string())));
                        findings.insert(params.uri.clone(), rules.collect());
                    }
                    say(Message::Notification(note));
                }
                Err(_) => {}
            }
        }
    }
}

/// A question with a button for each of `answers`.
fn question(id: &str, message: &str, answers: &[&str]) -> Request {
    let actions: Vec<Json> = answers.iter().map(|title| serde_json::json!({ "title": title })).collect();
    let params = serde_json::json!({ "type": 3, "message": message, "actions": actions });
    Request::new(id.to_string().into(), "window/showMessageRequest".into(), params)
}

/// The id of the background build question.
const SETUP_ID: &str = "satex-setup";

/// The build question as `window/showMessageRequest`, asked when `cache.background` is `ask`. `yes` starts the builder
/// instead.
fn setup_prompt(cfg: &Config) -> Option<Request> {
    use crate::caches::background;
    use crate::project::config::Consent;
    if background::opted_out(|name| std::env::var_os(name)) {
        return None;
    }
    let dir = crate::caches::format::enabled_cache_dir(cfg)?;
    match cfg.cache.background {
        Consent::Ask => {
            let global = crate::project::config::global_config_file();
            Some(question(SETUP_ID, &background::question(cfg, &dir, global.as_deref()), &["Yes", "No"]))
        }
        Consent::Yes => {
            setup_answered(cfg, Some("Yes"));
            None
        }
        Consent::No => None,
    }
}

/// Records the answer to [`setup_prompt`] and starts the builder on yes. A dismissed question records nothing and is
/// asked again.
fn setup_answered(cfg: &Config, title: Option<&str>) {
    use crate::project::config::Consent;
    let choice = match title {
        Some("Yes") => Consent::Yes,
        Some("No") => Consent::No,
        _ => return,
    };
    if cfg.cache.background == Consent::Ask
        && let Some(file) = crate::project::config::global_config_file()
        && let Err(why) = crate::caches::background::record(&file, choice)
    {
        crate::util::progress::note!("satex: {why}");
    }
    if choice == Consent::Yes
        && let (Some(dir), Ok(exe)) = (crate::caches::format::enabled_cache_dir(cfg), std::env::current_exe())
    {
        let _ = crate::caches::background::start(cfg, &dir, &exe);
    }
}

/// The answer that opens the rule's first finding and asks again.
const SHOW_FIRST: &str = "Show first";

/// The engine's notification of a new analysis: the client re-asks what it asked before (lenses, inlay hints).
const REFRESH: &str = "satex/refresh";

/// The names in force at a run's end (`file`: its root; `records`: [`crate::queries::query::scope_lean`]; `loaded`:
/// the packages it loaded; `verbatim`: [`crate::linter::verbatim::called`]; `config`: the environments the settings
/// name), sent when they changed; before a document's first run those of no document (`file` null), and those the
/// class and packages its text names bring (`unread`, [`names_offered`]). A record with `load` true is not in force:
/// its package is loaded with it. The page offers them after a `\\` itself: an offer never waits for this thread.
const NAMES: &str = "satex/names";

/// The refresh requests the client takes (`workspace/{codeLens,inlayHint}/refresh`).
fn refreshes(params: &Json) -> Vec<&'static str> {
    let takes = |feature: &str| params["capabilities"]["workspace"][feature]["refreshSupport"] == true;
    [("codeLens", "workspace/codeLens/refresh"), ("inlayHint", "workspace/inlayHint/refresh")]
        .into_iter()
        .filter_map(|(feature, method)| takes(feature).then_some(method))
        .collect()
}

/// Whether the client tells of changed files once asked to (`client/registerCapability`).
fn watches(params: &Json) -> bool {
    params["capabilities"]["workspace"]["didChangeWatchedFiles"]["dynamicRegistration"] == true
}

/// Asks the client to report every changed file, since a run may read any. The server also looks itself
/// ([`Engine::look`]). This makes it look at once.
fn watch_files() -> Request {
    let method = "workspace/didChangeWatchedFiles";
    let options = serde_json::json!({ "watchers": [{ "globPattern": "**/*" }] });
    let params =
        serde_json::json!({ "registrations": [{ "id": "satex-files", "method": method, "registerOptions": options }] });
    Request::new("satex-files".to_string().into(), "client/registerCapability".into(), params)
}

/// Findings of an unfinished run that no later run changes: `{uri, diagnostics, version, actions}`, the actions as
/// `textDocument/codeAction` gives them, which answers for no run before its end. `publishDiagnostics` stays for
/// complete results, so old clients keep those.
const SETTLED_NOTIFICATION: &str = "satex/settled";

/// The parameters of [`SETTLED_NOTIFICATION`] with what each finding can be answered with. A fix of a whole scope waits
/// for the run's end: it would miss the findings still to come.
fn settled_params(p: &PublishDiagnosticsParams, fixes: &HashMap<Uri, Fixes>) -> Json {
    let mut params = serde_json::to_value(p).unwrap_or_default();
    let actions = fixes.get(&p.uri).map(Fixes::actions).unwrap_or_default();
    params["actions"] = actions.iter().filter(|a| a["data"]["scope"].is_null()).cloned().collect();
    params
}

/// The engine's notification naming the rules that may be the project's style.
const STYLE_NOTIFICATION: &str = "satex/styleCandidates";

/// One style candidate, asked as `window/showMessageRequest`.
fn style_prompt(id: lsp_server::RequestId, candidate: &Json) -> Request {
    let actions: Vec<Json> = STYLE_ANSWERS.iter().map(|(title, _)| serde_json::json!({ "title": title })).collect();
    let params = serde_json::json!({ "type": 3, "message": candidate["question"], "actions": actions });
    Request::new(id, "window/showMessageRequest".into(), params)
}

/// The two exits from a finding: "ignore here" writes `% satex-disable-next-line CODE` above its line, "ignore rule"
/// turns the rule off in `satex.yaml` ([`STYLE_COMMAND`], `off`).
fn ignore_actions<'d>(uri: &Uri, diagnostics: impl Iterator<Item = &'d Json>) -> Vec<Json> {
    let (mut seen, mut ruled) = (HashSet::new(), HashSet::new());
    let mut out = Vec::new();
    for d in diagnostics {
        // The rule name reads in a comment (`hand-set-quantity`), else the number.
        let Some(code) = d["data"]["rule"].as_str().or(d["code"].as_str()) else { continue };
        let line = d["range"]["start"]["line"].as_u64().unwrap_or_default();
        if !seen.insert((code, line)) {
            continue;
        }
        let at = lsp_types::Position { line: line as u32, character: 0 };
        let edit = serde_json::json!({ "range": { "start": at, "end": at }, "newText": format!("% satex-disable-next-line {code}\n") });
        out.push(serde_json::json!({
            "title": format!("Ignore {code} here"),
            "kind": "quickfix",
            "diagnostics": [d],
            "data": { "ignore": true },
            "edit": { "changes": { uri.as_str(): [edit] } },
        }));
        if ruled.insert(code) {
            out.push(serde_json::json!({
                "title": format!("Ignore rule {code} in this project"),
                "kind": "quickfix",
                "diagnostics": [d],
                "data": { "ignore": true },
                "command": { "title": "Ignore rule", "command": STYLE_COMMAND, "arguments": [{ "code": code, "answer": "off" }] },
            }));
        }
    }
    out
}

/// What the answer to [`style_prompt`] records. `None` for no.
fn style_choice(answer: &Response) -> Option<crate::project::config::StyleChoice> {
    let title = answer_title(answer)?;
    STYLE_ANSWERS.iter().find(|(t, _)| *t == title)?.1
}

/// The action a client's answer picked.
fn answer_title(answer: &Response) -> Option<&str> {
    answer.response_result.as_ref().ok()?.get("title")?.as_str()
}

/// Where a document's hovers are kept between sessions: one file per satex build and set of read installation files
/// (path, size, time). A hover of another meaning is never read back.
fn hover_store(cfg: &Config, analysis: &Analysis, own: &Path) -> Option<std::path::PathBuf> {
    let dir = crate::caches::format::enabled_cache_dir(cfg)?;
    let mut hash = crate::caches::format::Digest::new();
    hash.write(crate::caches::format::cache_key().as_bytes());
    for name in analysis.file_names().iter().filter(|f| !crate::project::paths::within(own, Path::new(f))) {
        let meta = std::fs::metadata(name).ok();
        hash.put(&(name, meta.as_ref().map(|m| m.len()), meta.and_then(|m| m.modified().ok())));
    }
    Some(dir.join(format!("hovers-{:016x}.postcard", hash.0)))
}

/// A hover answered from what the engine kept, without waiting for it.
fn kept_hover(req: &Request, texts: &HashMap<Uri, String>, hovers: &Hovers) -> Option<Json> {
    if req.method != "textDocument/hover" || !hovers.analyzing.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let p: HoverParams = serde_json::from_value(req.params.clone()).ok()?;
    let at = p.text_document_position_params;
    let text = texts.get(&at.text_document.uri)?;
    hover_known(at.text_document.uri, at.position, text, hovers)
}

/// The kept hover of the control sequence at `at` of `text`, without the cursor's part.
fn hover_known(uri: Uri, at: Position, text: &str, hovers: &Hovers) -> Option<Json> {
    let text = read(text);
    let pos = handlers::to_pos(&text, at);
    let (name, true) = handlers::word_at(text.line(pos.line), pos.col)? else { return None };
    // Primitives: the engine adds the syntax the name still means, so it answers.
    if crate::knowledge::primitives::positional(&name) {
        return None;
    }
    let kept = crate::util::lock(hovers).get(&(uri, name))?.clone();
    Some(serde_json::to_value(kept.map(handlers::markdown_hover)).unwrap_or(Json::Null))
}

/// Linked editing, answered from the text alone: it follows the typing.
fn linked<'a>(req: &Request, text: impl FnOnce(&Uri) -> Option<&'a String>) -> Option<Json> {
    if req.method != "textDocument/linkedEditingRange" {
        return None;
    }
    let p: lsp_types::LinkedEditingRangeParams = serde_json::from_value(req.params.clone()).ok()?;
    let at = p.text_document_position_params;
    let ranges = text(&at.text_document.uri).and_then(|text| handlers::linked_environment(text, at.position));
    Some(serde_json::to_value(ranges).unwrap_or(Json::Null))
}

/// The rule of each published finding, by where it stands.
type Findings = HashMap<Uri, Vec<(lsp_types::Range, String)>>;

/// For a hover over findings, their rules' cards ([`crate::linter::rule_markdown`]).
fn rule_cards(req: &Request, findings: &Findings) -> Option<String> {
    if req.method != "textDocument/hover" {
        return None;
    }
    let at: lsp_types::TextDocumentPositionParams = serde_json::from_value(req.params.clone()).ok()?;
    let mut codes: Vec<&str> = findings
        .get(&at.text_document.uri)?
        .iter()
        .filter(|(range, _)| range.start <= at.position && at.position <= range.end)
        .map(|(_, code)| code.as_str())
        .collect();
    codes.dedup();
    let cards: Vec<String> =
        codes.iter().filter_map(|c| crate::linter::explanation(c)).map(crate::linter::rule_markdown).collect();
    (!cards.is_empty()).then(|| cards.join("\n\n---\n\n"))
}

/// A hover's answer with the findings' `cards` first, then what the hover of the text says.
fn with_cards(mut response: Response, cards: Option<String>) -> Response {
    let (Some(cards), Ok(result)) = (cards, response.response_result.as_mut()) else { return response };
    match result.pointer_mut("/contents/value").and_then(|v| v.as_str().map(str::to_string).zip(Some(v))) {
        Some((text, value)) => *value = Json::String(format!("{cards}\n\n---\n\n{text}")),
        None => *result = serde_json::json!({ "contents": { "kind": "markdown", "value": cards } }),
    }
    response
}

/// Hands `msg` to the engine, which stops the probes it runs in the background for it.
fn to_engine(engine_tx: &Sender<EngineMsg>, msg: EngineMsg) -> bool {
    crate::analysis::probe::WANTED.store(true, std::sync::atomic::Ordering::Relaxed);
    engine_tx.send(msg).is_ok()
}

/// Why a request has no result: the protocol's code for it, and the reason.
struct Failure(ErrorCode, String);

impl From<String> for Failure {
    fn from(why: String) -> Failure {
        Failure(ErrorCode::InternalError, why)
    }
}

/// A request's parameters, read as `T`.
fn params_of<T: serde::de::DeserializeOwned>(params: Json) -> Result<T, Failure> {
    serde_json::from_value(params).map_err(|e| Failure(ErrorCode::InvalidParams, format!("wrong parameters: {e}")))
}

/// `req` answered by the engine, or by `known` (of its method and parameters) where the engine does not in time.
fn respond(engine: &mut Asker<'_>, req: Request, known: impl FnOnce(&str, Json) -> Result<Json, Failure>) -> Response {
    let Request { id, method, params } = req;
    let asked = engine.until.map(|_| params.clone());
    let answer = match (dispatch(engine, &method, params), asked) {
        (Err(Failure(ErrorCode::ServerCancelled, _)), Some(params)) => known(&method, params),
        (answer, _) => answer,
    };
    match answer {
        // Moves the value in: `new_ok` would build a second copy.
        Ok(value) => Response { id, response_result: Ok(value) },
        Err(Failure(code, why)) => Response::new_err(id, code as i32, format!("{method}: {why}")),
    }
}

/// The text of the document `req` asks about, empty when it is not open.
fn asked_text(req: &Request, texts: &HashMap<Uri, String>) -> String {
    let uri = req.params.pointer("/textDocument/uri").and_then(Json::as_str).and_then(|u| u.parse::<Uri>().ok());
    uri.and_then(|uri| texts.get(&uri).cloned()).unwrap_or_default()
}

/// The questions a person waits on: each is answered within `lsp.answer_ms`, by the engine or else by [`known`]. No
/// lock, cache or build the engine waits for holds one longer.
const WAITED_FOR: &[&str] = &[
    "textDocument/completion",
    "completionItem/resolve",
    "textDocument/hover",
    "textDocument/signatureHelp",
    "textDocument/definition",
    "textDocument/codeAction",
    "textDocument/prepareRename",
];

/// What is known of a question of [`WAITED_FOR`] without the engine: a part that holds for `text`, or nothing. An edit is
/// never among it.
fn known(method: &str, params: Json, text: &str, hovers: &Hovers) -> Result<Json, Failure> {
    let at = |p: lsp_types::TextDocumentPositionParams| (p.text_document.uri, p.position);
    Ok(match method {
        "textDocument/completion" => {
            let (uri, pos) = at(params_of(params)?);
            serde_json::to_value(crate::util::lock(&hovers.offers).known(&uri, text, pos)).unwrap_or_default()
        }
        "textDocument/hover" => {
            let (uri, pos) = at(params_of(params)?);
            hover_known(uri, pos, text, hovers).unwrap_or_default()
        }
        // as it was listed
        "completionItem/resolve" => params,
        "textDocument/codeAction" => Json::Array(Vec::new()),
        // nothing would say that the name cannot be renamed
        "textDocument/prepareRename" => {
            return Err(Failure(ErrorCode::RequestFailed, "the document is still being analyzed".into()));
        }
        _ => Json::Null,
    })
}

/// The engine as one request asks it: `send` hands it a message (a channel to its thread, or the engine itself), and
/// the request waits for answers until `until`, if not for ever.
struct Asker<'a> {
    send: &'a mut dyn FnMut(EngineMsg) -> bool,
    until: Option<std::time::Instant>,
}

impl Asker<'_> {
    /// Hands the engine a message. Its answers come through the receiver: the engine answers from its own thread, so
    /// this is the only way to read its `Analysis`.
    fn send<T>(&mut self, build: impl FnOnce(Sender<T>) -> EngineMsg) -> Result<Receiver<T>, Failure> {
        // two: what is known at once, then all of it (a code action)
        let (reply, answers) = crossbeam_channel::bounded(2);
        let msg = match self.until {
            Some(until) => EngineMsg::Until(until, Box::new(build(reply))),
            None => build(reply),
        };
        if (self.send)(msg) { Ok(answers) } else { Err(stopped()) }
    }

    /// The next answer, or a [`ErrorCode::ServerCancelled`] once `until` has passed.
    fn next<T>(&self, answers: &Receiver<T>) -> Result<T, Failure> {
        let Some(until) = self.until else { return answers.recv().map_err(|_| stopped()) };
        answers.recv_deadline(until).map_err(|e| match e {
            RecvTimeoutError::Timeout => Failure(ErrorCode::ServerCancelled, "not answered in time".into()),
            // a message whose time was up is dropped, too
            RecvTimeoutError::Disconnected if std::time::Instant::now() >= until => {
                Failure(ErrorCode::ServerCancelled, "not answered in time".into())
            }
            RecvTimeoutError::Disconnected => stopped(),
        })
    }
}

fn stopped() -> Failure {
    "the analysis engine has stopped".to_string().into()
}

/// The engine's answer to the message `build` makes.
fn ask<T>(engine: &mut Asker<'_>, build: impl FnOnce(Sender<T>) -> EngineMsg) -> Result<T, Failure> {
    let answers = engine.send(build)?;
    engine.next(&answers)
}

/// A request with just a document: `{textDocument: {uri}}`.
#[derive(serde::Deserialize)]
struct DocParams {
    #[serde(rename = "textDocument")]
    doc: lsp_types::TextDocumentIdentifier,
}

/// `params` read as `P`, `msg` asked of the engine, its answer as JSON.
fn call<P: serde::de::DeserializeOwned, T: serde::Serialize>(
    engine_tx: &mut Asker<'_>,
    params: Json,
    msg: impl FnOnce(P, Sender<T>) -> EngineMsg,
) -> Result<Json, Failure> {
    let p = params_of(params)?;
    Ok(serde_json::to_value(ask(engine_tx, |reply| msg(p, reply))?).unwrap())
}

/// The requests that only read the texts, which the page's worker drops once a newer text came
/// (`read_only` in `batch.rs`).
const READ_ONLY: &[&str] = &[
    "textDocument/completion",
    "textDocument/hover",
    "textDocument/codeLens",
    "textDocument/documentColor",
    "textDocument/inlayHint",
    "textDocument/codeAction",
    "textDocument/documentSymbol",
    "textDocument/documentHighlight",
    "textDocument/documentLink",
    "textDocument/foldingRange",
    "textDocument/signatureHelp",
    "satex/typeset",
    "satex/written",
    "satex/caches",
];

fn dispatch(engine_tx: &mut Asker<'_>, method: &str, params: Json) -> Result<Json, Failure> {
    let wrong = |why: &str| Failure(ErrorCode::InvalidParams, why.to_string());
    match method {
        // What the document's paragraphs set, as `satex query typeset` has it.
        "satex/typeset" => call(engine_tx, params, |p: DocParams, r| EngineMsg::Typeset(p.doc.uri, r)),
        // Typesetting plugins (`crate::plugins::typeset`), from the last finished run; never waits for a run.
        "satex/hyphenate" | "satex/break" | "satex/mathwidths" | "satex/commandText" | "satex/fontAt" => {
            let p: DocParams = params_of(params.clone())?;
            let method = method.to_string();
            Ok(ask(engine_tx, |reply| EngineMsg::Typesetting(p.doc.uri, method, params, reply))?)
        }
        // Written files (`null` where not known) and the caches the last analysis reused or rebuilt.
        "satex/written" => call(engine_tx, params, |p: DocParams, r| EngineMsg::Written(p.doc.uri, r)),
        // Whether a build of the document as it was (`built`) gives what a build of its current text (`now`) gives.
        // `null` where no incremental plugin proves it. `file`, not `textDocument`: it is asked as keys come, so it
        // sends no text ahead.
        "satex/holds" => {
            let uri: Uri = params_of(params["file"].clone())?;
            let texts = params_of(params.clone())?;
            Ok(ask(engine_tx, |reply| EngineMsg::Holds(uri, texts, reply))?)
        }
        // The cache report of the last analysis: which kernel, class and package caches it reused or rebuilt.
        "satex/caches" => call(engine_tx, params, |p: DocParams, r| EngineMsg::Caches(p.doc.uri, r)),
        "textDocument/hover" => call(engine_tx, params, |p: HoverParams, r| {
            let q = p.text_document_position_params;
            EngineMsg::Hover(q.text_document.uri, q.position, r)
        }),
        "textDocument/definition" => call(engine_tx, params, |p: GotoDefinitionParams, r| {
            let q = p.text_document_position_params;
            EngineMsg::Definition(q.text_document.uri, q.position, r)
        }),
        "textDocument/references" => call(engine_tx, params, |p: ReferenceParams, r| {
            let q = p.text_document_position;
            EngineMsg::References(q.text_document.uri, q.position, p.context.include_declaration, r)
        }),
        "textDocument/signatureHelp" => call(engine_tx, params, |p: lsp_types::SignatureHelpParams, r| {
            let q = p.text_document_position_params;
            EngineMsg::SignatureHelp(q.text_document.uri, q.position, r)
        }),
        "textDocument/completion" => call(engine_tx, params, |p: CompletionParams, r| {
            let q = p.text_document_position;
            EngineMsg::Completion(q.text_document.uri, q.position, r)
        }),
        "completionItem/resolve" => {
            call(engine_tx, params, |item: lsp_types::CompletionItem, r| EngineMsg::Resolve(Box::new(item), r))
        }
        "textDocument/documentSymbol" => {
            call(engine_tx, params, |p: DocumentSymbolParams, r| EngineMsg::DocumentSymbol(p.text_document.uri, r))
        }
        "textDocument/documentHighlight" => call(engine_tx, params, |p: DocumentHighlightParams, r| {
            let q = p.text_document_position_params;
            EngineMsg::Highlight(q.text_document.uri, q.position, r)
        }),
        "textDocument/documentColor" => {
            call(engine_tx, params, |p: lsp_types::DocumentColorParams, r| EngineMsg::Colors(p.text_document.uri, r))
        }
        "textDocument/documentLink" => {
            call(engine_tx, params, |p: lsp_types::DocumentLinkParams, r| EngineMsg::Links(p.text_document.uri, r))
        }
        "textDocument/colorPresentation" => call(engine_tx, params, |p: lsp_types::ColorPresentationParams, r| {
            EngineMsg::Presentation(p.text_document.uri, p.range, p.color, r)
        }),
        "textDocument/inlayHint" => {
            call(engine_tx, params, |p: lsp_types::InlayHintParams, r| EngineMsg::Inlays(p.text_document.uri, r))
        }
        "textDocument/codeLens" => {
            call(engine_tx, params, |p: lsp_types::CodeLensParams, r| EngineMsg::Lenses(p.text_document.uri, r))
        }
        // A type plugin's dialogs at a position ([`plugins::views`]).
        "satex/view" => {
            // `plugin` without `position`: that plugin's manager, as a sidebar opens it
            #[derive(serde::Deserialize)]
            struct ViewParams {
                #[serde(rename = "textDocument")]
                doc: lsp_types::TextDocumentIdentifier,
                #[serde(default)]
                position: Option<Position>,
                #[serde(default)]
                plugin: Option<String>,
            }
            let p: ViewParams = params_of(params)?;
            Ok(Json::Array(ask(engine_tx, |reply| EngineMsg::View(p.doc.uri, p.position, p.plugin, reply))?))
        }
        "textDocument/prepareRename" => call(engine_tx, params, |p: lsp_types::TextDocumentPositionParams, r| {
            EngineMsg::PrepareRename(p.text_document.uri, p.position, r)
        }),
        "textDocument/rename" => {
            let p: RenameParams = params_of(params)?;
            let uri = p.text_document_position.text_document.uri;
            let pos = p.text_document_position.position;
            let edit = ask(engine_tx, |reply| EngineMsg::Rename(uri, pos, p.new_name, reply))?;
            // a name that cannot be renamed is the client's request that fails, not the server
            Ok(serde_json::to_value(edit.map_err(|why| Failure(ErrorCode::RequestFailed, why))?).unwrap())
        }
        "workspace/symbol" => {
            call(engine_tx, params, |p: lsp_types::WorkspaceSymbolParams, r| EngineMsg::WorkspaceSymbol(p.query, r))
        }
        "textDocument/codeAction" => {
            let p: CodeActionParams = params_of(params)?;
            let uri = p.text_document.uri;
            let answers = engine_tx.send(|reply| EngineMsg::CodeAction(uri.clone(), p.range.start, reply))?;
            let first = engine_tx.next(&answers)?;
            // answered while the engine looks for the loads the second answer adds
            let dialogs = ask(engine_tx, |reply| EngineMsg::Dialog(Ask::Actions(uri, p.range), reply));
            let dialogs = match dialogs {
                Err(Failure(ErrorCode::ServerCancelled, _)) => Json::Null,
                dialogs => dialogs??,
            };
            let (fixes, typed) = engine_tx.next(&answers).unwrap_or(first);
            let actions = fixes.iter().chain(&typed).chain(dialogs.as_array().into_iter().flatten());
            Ok(Json::Array(actions.filter_map(|a| action_for(a, &p.range, &p.context)).collect()))
        }
        // The table and image dialogs (`dialogs.rs`): their state, the text they write.
        "satex/dialog" => {
            let uri: Uri = params_of(params["textDocument"]["uri"].clone())?;
            let pos: Position = params_of(params["position"].clone())?;
            Ok(ask(engine_tx, |reply| EngineMsg::Dialog(Ask::Open(uri, pos), reply))??)
        }
        "satex/dialogApply" => {
            let uri: Uri = params_of(params["textDocument"]["uri"].clone())?;
            Ok(ask(engine_tx, |reply| EngineMsg::Dialog(Ask::Apply(uri, params), reply))??)
        }
        "satex/templates" => Ok(crate::lsp::templates::listing()),
        NEW_COMMAND => Ok(ask(engine_tx, |reply| EngineMsg::NewDocument(params, reply))??),
        "workspace/executeCommand" => {
            let p: ExecuteCommandParams = params_of(params)?;
            if p.command == NEW_COMMAND {
                let arg = p.arguments.into_iter().next().unwrap_or_default();
                return Ok(ask(engine_tx, |reply| EngineMsg::NewDocument(arg, reply))??);
            }
            if p.command == STYLE_COMMAND {
                let arg = p.arguments.first().cloned().unwrap_or_default();
                let code = arg["code"].as_str().ok_or_else(|| wrong("expected `{code, answer}`"))?.to_string();
                let choice = match arg["answer"].as_str() {
                    Some("off") => crate::project::config::StyleChoice::Off,
                    Some("keep") => crate::project::config::StyleChoice::Keep,
                    _ => return Err(wrong("`answer` is `off` or `keep`")),
                };
                return Ok(ask(engine_tx, |reply| EngineMsg::Style(code, choice, reply))??);
            }
            if p.command != EXECUTE_COMMAND {
                return Err(wrong(&format!("unknown command `{}`", p.command)));
            }
            let body = p.arguments.into_iter().next();
            let body = body.ok_or_else(|| wrong("expected one argument: a `satex query --request` body"))?;
            Ok(Json::Array(ask(engine_tx, |reply| EngineMsg::ExecuteCommand(body, reply))??))
        }
        _ => Err(Failure(ErrorCode::MethodNotFound, "this server has no such method".into())),
    }
}

/// `action` as a request for `range` with `context` gets it, or `None`. A fix is offered where a finding it answers
/// touches the range or the client lists it. A fix-all (`data.scope`) names the findings it fixes, so it follows the
/// same rule, and is a `source.fixAll` where the client asks for source actions. One without findings (a refactor at
/// the cursor) is offered as is.
fn action_for(action: &Json, range: &lsp_types::Range, context: &lsp_types::CodeActionContext) -> Option<Json> {
    let only = context.only.as_deref().unwrap_or_default();
    if action["data"]["scope"].is_string() && only.iter().any(|k| k.as_str().starts_with("source")) {
        let mut action = action.clone();
        action["kind"] = "source.fixAll".into();
        return Some(action);
    }
    let listed = |d: &Json| {
        let at = <lsp_types::Range as serde::Deserialize>::deserialize(&d["range"]).ok()?;
        let listed = |c: &lsp_types::Diagnostic| {
            c.range == at && serde_json::to_value(&c.code).ok().as_ref() == Some(&d["code"])
        };
        (at.start <= range.end && range.start <= at.end || context.diagnostics.iter().any(listed)).then_some(())
    };
    if action["diagnostics"].as_array().is_some_and(|found| !found.iter().any(|d| listed(d).is_some())) {
        return None;
    }
    let kind = action["kind"].as_str().unwrap_or_default();
    let wanted = |k: &lsp_types::CodeActionKind| {
        kind == k.as_str() || kind.strip_prefix(k.as_str()).is_some_and(|r| r.starts_with('.'))
    };
    (only.is_empty() || only.iter().any(wanted)).then(|| action.clone())
}

/// The engine message for a notification, `None` if ignored. Edits arrive as ranges (incremental sync), applied to
/// `text_of`, and leave as the whole new text.
fn notification<'a>(not: Notification, text_of: impl Fn(&Uri) -> Option<&'a str>) -> Option<EngineMsg> {
    match not.method.as_str() {
        "textDocument/didOpen" => serde_json::from_value::<DidOpenTextDocumentParams>(not.params).ok().and_then(|p| {
            let uri = p.text_document.uri;
            let path = handlers::uri_to_path(&uri)?;
            Some(EngineMsg::Open(uri, path, p.text_document.text, p.text_document.version))
        }),
        "textDocument/didChange" => serde_json::from_value::<DidChangeTextDocumentParams>(not.params).ok().map(|p| {
            let (uri, version) = (p.text_document.uri, p.text_document.version);
            let mut text = text_of(&uri).unwrap_or_default().to_string();
            for change in p.content_changes {
                match change.range {
                    Some(range) => {
                        let (start, end) = (offset(&text, range.start), offset(&text, range.end));
                        text.replace_range(start..end.max(start), &change.text);
                    }
                    None => text = change.text,
                }
            }
            EngineMsg::Change(uri, text, Some(version))
        }),
        "textDocument/didSave" => serde_json::from_value::<DidSaveTextDocumentParams>(not.params)
            .ok()
            .and_then(|p| p.text.map(|text| EngineMsg::Change(p.text_document.uri, text, None))),
        "workspace/didChangeWatchedFiles" => Some(EngineMsg::Files),
        "textDocument/didClose" => serde_json::from_value::<DidCloseTextDocumentParams>(not.params)
            .ok()
            .map(|p| EngineMsg::Close(p.text_document.uri)),
        _ => None,
    }
}

/// Byte offset of an LSP position: lines split at `\n`, columns in UTF-16 units, clamped to the line end.
fn offset(text: &str, at: Position) -> usize {
    let mut start = 0;
    for _ in 0..at.line {
        match text[start..].find('\n') {
            Some(i) => start += i + 1,
            None => return text.len(),
        }
    }
    let line = text[start..].split('\n').next().unwrap_or_default();
    let mut units = 0;
    for (i, c) in line.char_indices() {
        if units >= at.character as usize {
            return start + i;
        }
        units += c.len_utf16();
    }
    start + line.len()
}

// --- engine thread: owns every Analysis, never sends one out -----------

enum EngineMsg {
    /// A document opened, its text and version.
    Open(Uri, PathBuf, String, i32),
    /// A document's new text, with the version an edit gives it (a save gives none).
    Change(Uri, String, Option<i32>),
    Close(Uri),
    /// The client saw files change on disk.
    Files,
    Hover(Uri, Position, Sender<Option<Hover>>),
    Definition(Uri, Position, Sender<Option<lsp_types::GotoDefinitionResponse>>),
    References(Uri, Position, bool, Sender<Option<Vec<Location>>>),
    Completion(Uri, Position, Sender<lsp_types::CompletionResponse>),
    /// A completion item's documentation, asked once it is selected.
    Resolve(Box<lsp_types::CompletionItem>, Sender<lsp_types::CompletionItem>),
    SignatureHelp(Uri, Position, Sender<Option<lsp_types::SignatureHelp>>),
    DocumentSymbol(Uri, Sender<Option<lsp_types::DocumentSymbolResponse>>),
    Highlight(Uri, Position, Sender<Option<Vec<lsp_types::DocumentHighlight>>>),
    Colors(Uri, Sender<Vec<lsp_types::ColorInformation>>),
    Links(Uri, Sender<Vec<lsp_types::DocumentLink>>),
    PrepareRename(Uri, Position, Sender<Option<lsp_types::PrepareRenameResponse>>),
    Rename(Uri, Position, String, Sender<Result<lsp_types::WorkspaceEdit, String>>),
    WorkspaceSymbol(String, Sender<Vec<lsp_types::SymbolInformation>>),
    /// The lint fixes of a document, and the type plugins' actions at a position. Answered twice: with those known, then
    /// with the loads missing names need among them.
    CodeAction(Uri, Position, Sender<(std::sync::Arc<Vec<Json>>, Vec<Json>)>),
    Dialog(Ask, Sender<Result<Json, String>>),
    View(Uri, Option<Position>, Option<String>, Sender<Vec<Json>>),
    Presentation(Uri, lsp_types::Range, lsp_types::Color, Sender<Vec<lsp_types::ColorPresentation>>),
    Inlays(Uri, Sender<Vec<lsp_types::InlayHint>>),
    Lenses(Uri, Sender<Vec<lsp_types::CodeLens>>),
    ExecuteCommand(Json, Sender<Result<Vec<Json>, String>>),
    /// A style prompt's answer for a rule: the path of the `satex.yaml` written.
    Style(String, crate::project::config::StyleChoice, Sender<Result<Json, String>>),
    /// `satex/newDocument`'s params: the project, written when they name a folder.
    NewDocument(Json, Sender<Result<Json, String>>),
    Typeset(Uri, Sender<Vec<Json>>),
    /// A typesetting plugin's request and its params: `null` before a first run.
    Typesetting(Uri, String, Json, Sender<Json>),
    Written(Uri, Sender<Vec<Json>>),
    Caches(Uri, Sender<Vec<String>>),
    /// A build's texts against the document's: `satex/holds`.
    Holds(Uri, Holds, Sender<Json>),
    /// A message whose asker goes on without it at the time given ([`WAITED_FOR`]): dropped after it, so those behind it
    /// wait for nothing.
    Until(std::time::Instant, Box<EngineMsg>),
    Shutdown,
}

/// What a dialog request asks ([`dialogs`]).
enum Ask {
    Actions(Uri, lsp_types::Range),
    Open(Uri, Position),
    /// `{textDocument, kind, range, state}`.
    Apply(Uri, Json),
}

impl Ask {
    fn uri(&self) -> &Uri {
        let (Ask::Actions(uri, _) | Ask::Open(uri, _) | Ask::Apply(uri, _)) = self;
        uri
    }

    /// Whether the answer waits for trial documents: the second request of a write ([`snapshot::Later`]).
    fn trials(&self) -> bool {
        matches!(self, Ask::Apply(_, p) if p["kind"] == "snapshot" && p["loads"].is_object())
    }
}

#[derive(Clone)]
struct Doc {
    text: String,
    /// The client's version of `text`, named by published diagnostics.
    version: i32,
    path: PathBuf,
    analysis: Option<Rc<Analysis>>,
    /// The text `analysis` read: an incremental plugin judges an edit against it.
    analyzed: Option<String>,
    /// How an edit moved the line the run was kept for. Whole-document results are made from `analyzed` and moved by
    /// it.
    shift: Option<plugins::incremental::Shift>,
}

/// What `satex/holds` compares: a document's text as built and now, every other file by path.
#[derive(serde::Deserialize)]
struct Holds {
    built: String,
    now: String,
    #[serde(default)]
    others: std::collections::BTreeMap<String, String>,
}

/// `text` with its lines, made once for the requests that ask of the same text.
fn read(text: &str) -> Rc<Text> {
    thread_local! {
        static LAST: std::cell::RefCell<Option<Rc<Text>>> = const { std::cell::RefCell::new(None) };
    }
    LAST.with_borrow_mut(|last| match last {
        Some(kept) if kept.body() == text => kept.clone(),
        _ => last.insert(Rc::new(Text::new(text.to_string()))).clone(),
    })
}

/// What picks the run a text is read by: an edit that changes it is no edit of one run.
fn route(path: &Path, text: &str) -> String {
    let profile = crate::project::config::Profile::of_name(Some(path));
    format!("{:?}", (discovery::is_document(text), discovery::declared_root(path, text), profile))
}

/// Incremental plugin: a build of `texts.built` gives the output a build of `texts.now` gives, for `uri`'s two texts,
/// every other file as sent. Judged by the last finished run (a run under way answers at its pauses): both texts must
/// be edits it holds for ([`Reuse::Fresh`] or [`Reuse::Shifted`]), so no read tokenized what they change (tex.web §
/// 347). The project files it read must be the client's.
fn holds(docs: &HashMap<Uri, Doc>, uri: &Uri, texts: &Holds) -> Option<&'static str> {
    let doc = docs.get(uri)?;
    let (analysis, read) = (doc.analysis.as_deref()?, doc.analyzed.as_deref()?);
    // Every other project file the run read must be the client's, as read (the client checks it alike in both builds).
    // Matched by base name: two files of one name must both be alike.
    let base = |p: &str| Path::new(p).file_name().map(|n| n.to_os_string());
    for file in analysis.files.iter().filter(|f| Path::new(&f.path) != doc.path) {
        let sent: Vec<&String> =
            texts.others.iter().filter(|(k, _)| base(k) == base(&file.path)).map(|(_, t)| t).collect();
        if sent.is_empty() {
            continue;
        }
        let read = match docs.values().find(|d| d.path == Path::new(&file.path)) {
            Some(d) => d.analyzed.clone(),
            None => crate::project::overlay::read_to_string(Path::new(&file.path)).ok(),
        };
        if read.is_none_or(|r| sent.iter().any(|t| **t != r)) {
            return None;
        }
    }
    output_holds(analysis, &doc.path, read, &[&texts.built, &texts.now])
}

/// Incremental plugin: pdfTeX runs alike on each of `texts` of `path` as on `read`, the text `analysis` read (every
/// other file alike). Each must be an edit the run holds for ([`Reuse::Fresh`] or [`Reuse::Shifted`]), so no read
/// tokenized what it changes (tex.web § 347). `satex/holds` and `satex compile`'s skip ask it.
pub fn output_holds(analysis: &Analysis, path: &Path, read: &str, texts: &[&str]) -> Option<&'static str> {
    output_reuse(analysis, path, read, texts, false)
}

/// Whether `analysis` stands for `text` of `path` as for `read`, the rules reading `text` ([`Reuse::Fresh`]): no read
/// tokenized what differs. `satex lint`'s document cache asks it.
pub fn output_fresh(analysis: &Analysis, path: &Path, read: &str, text: &str) -> bool {
    output_reuse(analysis, path, read, &[text], true).is_some()
}

fn output_reuse(analysis: &Analysis, path: &Path, read: &str, texts: &[&str], fresh: bool) -> Option<&'static str> {
    use plugins::incremental::{Edit, Reuse, decide};
    // A file read past the mouth (`\openin`, `\pdfmdfivesum file`, noted in `Facts::found`) may show any byte in the
    // PDF, comments too. `\IfFileExists` opens each `\input` file so: coarse, only the main file's edits then skip. A
    // report holds what the run read, not what it shows: an opened file is no read of its text. Lua reads any file by
    // its own means.
    let raw = if fresh { &analysis.facts.raw_read } else { &analysis.facts.found };
    if (fresh && analysis.plugins.engine.has_luatex())
        || analysis.facts.found.len() >= analysis.settings.limits.facts
        || raw.len() >= analysis.settings.limits.facts
        || raw.iter().any(|p| Path::new(p).file_name() == path.file_name())
    {
        return None;
    }
    let name = path.display().to_string();
    let mut by = "same";
    for text in texts {
        if *text == read {
            continue;
        }
        if route(path, read) != route(path, text) {
            return None;
        }
        match decide(&Edit::new(analysis, &name, read, text)?)? {
            (_, Reuse::Provisional) => return None,
            (_, Reuse::Shifted) if fresh => return None,
            (plugin, _) => by = plugin,
        }
    }
    Some(by)
}

/// One run of a root: the open buffers' texts it read (by hash) and its files.
struct Run {
    texts: u64,
    analysis: Rc<Analysis>,
    reads: HashSet<PathBuf>,
    /// What it read outside the open texts ([`crate::caches::document::reads_of`]). `None` when unlogged: it stands
    /// only while each still holds.
    outside: Option<Vec<crate::project::overlay::Read>>,
    cfg: &'static Config,
}

/// The workspace folders the client named, else its root.
fn client_roots(params: &Json) -> Vec<PathBuf> {
    let uri = |v: &Json| v.as_str().and_then(|s| s.parse::<Uri>().ok()).and_then(|u| handlers::uri_to_path(&u));
    let folders: Vec<PathBuf> = params
        .get("workspaceFolders")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|f| f.get("uri").and_then(uri))
        .collect();
    if !folders.is_empty() {
        return folders;
    }
    params
        .get("rootUri")
        .and_then(uri)
        .or_else(|| params.get("rootPath").and_then(Json::as_str).map(PathBuf::from))
        .into_iter()
        .collect()
}

/// The analysis state: open documents, their analyses and quick fixes.
struct Engine {
    docs: HashMap<Uri, Doc>,
    actions: HashMap<Uri, Fixes>,
    dirty: Vec<Uri>,
    /// When the last analysis began: an edit after a quiet spell runs at once.
    flushed: Option<std::time::Instant>,
    /// The server's own settings. A root runs under its own ([`Engine::settings_of`]).
    cfg: &'static Config,
    configure: Configure,
    /// What [`Self::cfg`] stands on.
    own: disk::Settings,
    /// Each root's settings, by its [`canonical`] path.
    settings: HashMap<PathBuf, disk::Settings>,
    /// Every settings in use so far, by their text. Leaked: the checkpoints of a run hold them.
    configs: HashMap<String, &'static Config>,
    /// What the folders of the open documents hold.
    around: HashMap<PathBuf, disk::Around>,
    /// When the installation may be asked again ([`Engine::look`]).
    trees_due: Option<std::time::Instant>,
    /// Files changed, as the client says: [`Engine::look`] is due.
    unlooked: bool,
    root: PathBuf,
    /// The folders the client opened (none if it named none). A file of another repository is taken as given.
    folders: Vec<PathBuf>,
    /// The root `satex lsp -f` names, tried first for an input file.
    main: Option<PathBuf>,
    /// The last run of each root an open document is answered from.
    runs: HashMap<PathBuf, Run>,
    /// The run before each root's last one. It answers an edit taken back, as no step has to run again.
    past: HashMap<PathBuf, Run>,
    /// The root a run was seen to read each file from.
    owners: HashMap<PathBuf, PathBuf>,
    /// The inputs no root's run was seen to read.
    orphans: HashSet<PathBuf>,
    /// Those of them a root names, though its run never came to them: that root.
    unreached: HashMap<PathBuf, PathBuf>,
    /// Where the engine's notifications go: diagnostics, style candidates.
    outbox: Sender<Notification>,
    /// The files a run lacked and said so ([`Self::tell_missing`]).
    lacked: HashSet<String>,
    /// The rules a style prompt was sent for, asked once per session.
    asked: HashSet<String>,
    /// The rules turned off by a style prompt in this session.
    silenced: Vec<String>,
    hovers: Hovers,
    /// The names whose hover the engine computes while it is idle.
    prefill: std::collections::VecDeque<(Uri, String)>,
    /// Whether the run being installed is its document's last one apart from typeset text ([`Analysis::carry`]).
    carried: bool,
    /// What idle trials may still cost, since the last file opened: names (`lsp.probe_names`), time (`lsp.probe_ms`).
    probes_left: (usize, Duration),
    /// When the disk was looked at last.
    looked: std::time::Instant,
    /// The time the hovers computed ahead since the last run took (`lsp.ahead_ms`).
    ahead: Duration,
    /// Each document's loads when its hovers were last kept. The kernel's and packages' names mean the same while these
    /// hold.
    preambles: HashMap<Uri, Vec<String>>,
    /// Each document's text before `\begin{document}` at its last run.
    preamble_texts: HashMap<Uri, String>,
    /// Where each document's hovers are kept between sessions. Names it defines itself are never kept there.
    stores: HashMap<Uri, (std::path::PathBuf, std::collections::HashSet<String>)>,
    /// Each document root's checkpoints, from which its next run resumes.
    checkpoints: HashMap<PathBuf, crate::analysis::machine::Checkpoints<'static>>,
    /// Where messages arrive while a run goes on, and those that wait for its end.
    inbox: Option<Receiver<EngineMsg>>,
    /// Replaced runs, dropped once the newer one's results went out ([`Engine::rest`]). Freeing one took a twentieth of
    /// an edit in the browser.
    buried: Vec<Rc<Analysis>>,
    deferred: Rc<std::cell::RefCell<std::collections::VecDeque<EngineMsg>>>,
    /// Texts opened or changed that the engine took ([`Kept::edits`]).
    taken: u64,
    /// The last run stopped for a newer text.
    cancelled: bool,
    /// The Typeset view's rows, sent while a run goes on and once it ends.
    typeset: typeset_stream::TypesetStream,
    /// A run of no document, with the format: what completions answer before a document's first run ends (the
    /// installation's commands, classes and packages).
    blank: Option<Rc<Analysis>>,
    /// Diagnostics last published per file, with their run. A run reused for a newer version of the same texts
    /// publishes them again under it.
    published: HashMap<Uri, (std::rc::Weak<Analysis>, PublishDiagnosticsParams)>,
    /// What the prefixes of the run going on sent ([`stream`]).
    streamed: stream::Sent,
    /// When each document was last edited: typing pauses after it.
    edited: HashMap<Uri, std::time::Instant>,
    /// When the engine last took a message: the hovers computed ahead wait for a pause after it.
    heard: Option<std::time::Instant>,
    /// The caret line last asked about (action, highlight, completion). The next edit is likely there, so its
    /// checkpoints are placed while idle ([`Engine::place_ahead`]).
    caret: Option<(Uri, u32)>,
    /// The caret line last placed for, and the run it was placed in.
    placed: Option<(Uri, u32, std::rc::Weak<Analysis>)>,
    /// The run whose findings went out last. What requests read of it is built while idle ([`Engine::settle`]).
    settle: Option<Rc<Analysis>>,
    /// The runs whose findings went out before the packages for their missing names were tried, each with the file it
    /// was asked for ([`Engine::search`]).
    searches: Vec<(PathBuf, Rc<Analysis>)>,
    /// Per root, the run linted last and what its lint leaves for the next ([`crate::linter::Kept`]).
    lints: HashMap<PathBuf, (Rc<Analysis>, crate::linter::Kept)>,
    /// Per root (empty: no document), a hash of the names last sent ([`NAMES`]).
    named: HashMap<PathBuf, u64>,
    /// The run whose names an installed document listed last, and whether the index was there ([`Self::install`]).
    listed: Option<(std::rc::Weak<Analysis>, bool)>,
    /// Per document no run has read, what its root's preamble loads as its names were last sent ([`Self::send_unread`]).
    unread: HashMap<PathBuf, Vec<String>>,
    /// Such documents with their root and its text whose names wait for the index a thread builds.
    unnamed: Vec<(Uri, PathBuf, String)>,
}

impl EngineMsg {
    /// The document a request asks about.
    fn uri(&self) -> Option<&Uri> {
        match self {
            EngineMsg::Hover(uri, ..)
            | EngineMsg::Definition(uri, ..)
            | EngineMsg::References(uri, ..)
            | EngineMsg::SignatureHelp(uri, ..)
            | EngineMsg::Completion(uri, ..)
            | EngineMsg::DocumentSymbol(uri, ..)
            | EngineMsg::Typeset(uri, ..)
            | EngineMsg::Typesetting(uri, ..)
            | EngineMsg::Written(uri, ..)
            | EngineMsg::Caches(uri, ..)
            | EngineMsg::Holds(uri, ..) => Some(uri),
            EngineMsg::Dialog(ask, _) => Some(ask.uri()),
            EngineMsg::Until(_, msg) => msg.uri(),
            _ => None,
        }
    }
}

impl Engine {
    fn new(
        cfg: Config,
        configure: Configure,
        root: PathBuf,
        main: Option<PathBuf>,
        outbox: Sender<Notification>,
    ) -> Self {
        crate::util::progress::pause_every(cfg.lsp.pause_ms, cfg.verbose >= 2);
        let part = cfg.lsp.rows_per_message;
        // One spelling per file: a run cached under a canonical key keeps its start name, so a relative `-f` would
        // leave the open document unmatched.
        let absolute = |p: PathBuf| std::path::absolute(&p).unwrap_or(p);
        let (root, main) = (absolute(root), main.map(absolute));
        let cfg: &'static Config = Box::leak(Box::new(cfg));
        let mut engine = Engine {
            docs: HashMap::default(),
            actions: HashMap::default(),
            dirty: Vec::new(),
            flushed: None,
            cfg,
            configure,
            own: disk::Settings::unread(cfg),
            settings: HashMap::default(),
            configs: HashMap::default(),
            around: HashMap::default(),
            unlooked: false,
            trees_due: None,
            folders: vec![root.clone()],
            root,
            main,
            runs: HashMap::default(),
            past: HashMap::default(),
            owners: HashMap::default(),
            orphans: HashSet::new(),
            unreached: HashMap::default(),
            outbox,
            asked: HashSet::new(),
            lacked: HashSet::new(),
            silenced: Vec::new(),
            hovers: Hovers::default(),
            prefill: Default::default(),
            carried: false,
            probes_left: (0, Duration::ZERO),
            looked: std::time::Instant::now(),
            ahead: Duration::ZERO,
            preambles: HashMap::default(),
            preamble_texts: HashMap::default(),
            stores: HashMap::default(),
            checkpoints: HashMap::default(),
            inbox: None,
            buried: Vec::new(),
            deferred: Default::default(),
            taken: 0,
            cancelled: false,
            typeset: typeset_stream::TypesetStream::new(part),
            blank: None,
            published: HashMap::default(),
            streamed: Default::default(),
            edited: HashMap::default(),
            heard: None,
            caret: None,
            placed: None,
            settle: None,
            searches: Vec::new(),
            lints: HashMap::default(),
            named: HashMap::default(),
            listed: None,
            unread: HashMap::default(),
            unnamed: Vec::new(),
        };
        engine.cfg = engine.settled_on(cfg.clone());
        engine
    }

    /// Keeps the hovers in `hovers`, which another thread reads.
    fn with_hovers(self, hovers: Hovers) -> Self {
        Engine { hovers, ..self }
    }

    fn with_folders(self, folders: Vec<PathBuf>) -> Self {
        Engine { folders, ..self }
    }

    /// Analyzes `uri` through its root, then publishes the new run's diagnostics once its hovers are the run's, so a
    /// later hover never gets an older one. A run of the same texts is reused.
    fn analyze(&mut self, uri: &Uri) {
        struct Analyzing(Hovers);
        impl Drop for Analyzing {
            fn drop(&mut self) {
                self.0.analyzing.store(false, std::sync::atomic::Ordering::Relaxed);
            }
        }
        if self.reuse(uri) {
            return;
        }
        self.hovers.analyzing.store(true, std::sync::atomic::Ordering::Relaxed);
        let _analyzing = Analyzing(self.hovers.clone());
        let Some(doc) = self.docs.get(uri) else { return };
        let (path, text) = (doc.path.clone(), doc.text.clone());
        // Versions the run reads. Its diagnostics name these.
        self.survey(self.searched(&path));
        let versions = self.versions();
        // Every open buffer is read for its file, so an `\input` sees its unsaved text too (`crate::project::overlay`).
        for doc in self.docs.values() {
            crate::project::overlay::set(&doc.path, doc.text.clone());
        }
        self.cancelled = false;
        // -vv: what each part of serving the edit took, the run aside.
        let mut phases = crate::util::progress::Laps::new(self.cfg.verbose >= 2, "served");
        self.send_early(&path, &text);
        phases.lap("early findings");
        let mut hooks = self.typeset.hooks(uri, version_of(&versions, uri), &self.outbox);
        let started = std::time::Instant::now();
        let (analysis, fresh) = self.run_for(&path, &text, &mut hooks);
        phases.lap("run");
        // How incremental the run was, for the status line: where it resumed, the steps it took itself.
        if fresh && let Some(c) = self.checkpoints.get(&path).or_else(|| self.checkpoints.values().next()) {
            let info = serde_json::json!({
                "uri": uri, "version": version_of(&versions, uri), "ms": started.elapsed().as_millis() as u64,
                "resumedLine": c.resumed.as_ref().map(|r| r.1), "ranSteps": c.ran.0, "steps": c.ran.1,
                "placedSteps": c.placed, "runs": analysis.build_runs,
            });
            self.notify_now(Notification::new("satex/runInfo".into(), info));
        }
        // A newer text came while it ran: it stopped silently. Its run follows.
        if self.cancelled {
            crate::util::progress::note!("satex: a run stopped for a newer text");
            self.mark_dirty(uri);
            return;
        }
        self.dirty.retain(|d| d != uri);
        let Some(doc) = self.docs.get_mut(uri) else { return };
        let changed = !doc.analysis.as_ref().is_some_and(|a| Rc::ptr_eq(a, &analysis));
        let preamble = text
            [..crate::engine::tex::uncommented_text(&text).find("\\begin{document}").unwrap_or(text.len())]
            .to_string();
        let same = self.preamble_texts.insert(uri.clone(), preamble.clone()).is_some_and(|p| p == preamble);
        self.carried = changed && doc.analysis.as_ref().is_some_and(|old| analysis.carry(old));
        if changed
            && !self.carried
            && let Some(old) = &doc.analysis
        {
            crate::analysis::probe::carry_ends(old, &analysis);
            if same {
                carry_probes(old, &analysis);
            }
        }
        if let Some(old) = doc.analysis.as_ref().filter(|_| changed) {
            crate::analysis::probe::carry_left(old, &analysis);
        }
        let prior = changed.then(|| doc.analysis.clone()).flatten();
        // The `satex/typeset` rows of this run, sent before the rules run.
        let kept = !(analysis.stopped() && doc.analysis.as_ref().is_some_and(|a| !a.stopped()));
        if fresh && kept {
            self.typeset.finished(uri, version_of(&versions, uri), &analysis, &self.outbox);
        }
        phases.lap("rows");
        if fresh {
            // Findings first: the user waits for them. What completions and hovers read of the whole run
            // ([`handlers::warm`]) is built once idle ([`Engine::settle`]) or by the first request reading it. the run
            // whose findings `uri` showed until now
            let before = self.published.get(uri).and_then(|(run, _)| run.upgrade());
            self.install(uri, &analysis, &text, changed);
            self.install_beside(uri, &analysis);
            phases.lap("install");
            // A newer text ends the rules at the next one, so no run waits for findings no editor shows. The run stays
            // installed; the newer text's findings follow.
            let stale = self.newer_text();
            let published = crate::analysis::probe::abandonable(stale, || {
                self.publish_run(&analysis, &path, &versions, None);
            });
            phases.lap("findings");
            self.streamed_end(&analysis);
            if published.is_none() {
                crate::util::progress::note!("satex: findings stopped for a newer text");
                self.cancelled = true;
                self.mark_dirty(uri);
                return;
            }
            self.settle = Some(analysis.clone());
            if self.cfg.verbose >= 2 {
                let slow: Vec<String> = (analysis.timings.rules().iter().take(SLOW_RULES))
                    .map(|(code, took, _)| format!("{code} {:.2}s", took.as_secs_f64()))
                    .collect();
                crate::util::progress::note!("satex: slowest rules: {}", slow.join(", "));
            }
            // An open file this run no longer reads keeps its findings until it runs again, through another root or
            // none. A run cut short read only part of the document, so it says nothing of the rest.
            if let Some(before) = before.filter(|b| !Rc::ptr_eq(b, &analysis) && !analysis.stopped()) {
                let unread: Vec<Uri> = (self.published.iter())
                    .filter(|(u, (run, _))| *u != uri && run.upgrade().is_some_and(|r| Rc::ptr_eq(&r, &before)))
                    .map(|(u, _)| u.clone())
                    .filter(|u| self.docs.contains_key(u) && !self.dirty.contains(u))
                    .collect();
                self.dirty.extend(unread);
            }
            // completion rows come from the last run where they can: built anew they are the first key's wait
            if let Some(prior) = &prior {
                self.serving(|_| crate::queries::query::carry_scope(prior, &analysis));
            }
            // a server between messages frees the replaced run after this one's results went out
            if self.inbox.is_none() {
                self.buried.extend(prior);
            }
        } else if !self
            .published
            .get(uri)
            .is_some_and(|(run, _)| run.upgrade().is_some_and(|r| Rc::ptr_eq(&r, &analysis)))
        {
            // A kept run without diagnostics for the document (closed, then reopened) is linted, unless a cut-short run
            // gave way to the last whole one.
            self.install(uri, &analysis, &text, changed);
            if self.docs.get(uri).and_then(|d| d.analysis.as_ref()).is_some_and(|a| Rc::ptr_eq(a, &analysis)) {
                self.publish_run(&analysis, &path, &versions, None);
            }
        } else {
            self.install(uri, &analysis, &text, changed);
            // the same texts under newer versions: the same diagnostics, of these versions
            let again: Vec<PublishDiagnosticsParams> = (self.published.values_mut())
                .filter(|(run, _)| run.upgrade().is_some_and(|r| Rc::ptr_eq(&r, &analysis)))
                .filter_map(|(_, p)| {
                    let now = version_of(&versions, &p.uri);
                    (now != p.version).then(|| {
                        p.version = now;
                        p.clone()
                    })
                })
                .collect();
            self.send_diagnostics(again);
        }
        crate::util::progress::idle();
    }

    /// Publishes `uri`'s installed run where its findings never went out. A run stopped before its rules ended (the
    /// page's counter moved while they ran) left the page waiting for findings no later run sends. Its texts are that
    /// run's (slides.tex in the playground, user 2026-11-21).
    pub(super) fn publish_installed(&mut self, uri: &Uri) {
        let Some(doc) = self.docs.get(uri) else { return };
        let Some(analysis) = doc.analysis.clone() else { return };
        let out =
            self.published.get(uri).is_some_and(|(run, _)| run.upgrade().is_some_and(|r| Rc::ptr_eq(&r, &analysis)));
        if out || self.dirty.contains(uri) {
            return;
        }
        let path = doc.path.clone();
        let versions = self.versions();
        self.publish_run(&analysis, &path, &versions, None);
    }

    /// The `analysis` of `text` that answers `uri`'s requests. A run a budget stopped read only part of the document,
    /// so the last whole run keeps answering.
    fn install(&mut self, uri: &Uri, analysis: &Rc<Analysis>, text: &str, changed: bool) {
        let Some(doc) = self.docs.get_mut(uri) else { return };
        if analysis.stopped() && doc.analysis.as_ref().is_some_and(|a| !a.stopped()) {
            return;
        }
        doc.analysis = Some(analysis.clone());
        (doc.analyzed, doc.shift) = (Some(text.to_string()), None);
        self.runs.retain(|_, run| Rc::strong_count(&run.analysis) > 1);
        self.past.retain(|root, _| self.runs.contains_key(root));
        if changed {
            self.refresh_hovers(uri);
            let _ = self.outbox.send(Notification::new(REFRESH.into(), Json::Null));
        }
        // a run's names are its root's: listed for the first file it answers for, again once the index brings more
        let ready = self.inbox.is_none() && crate::linter::shared::exports_ready(analysis);
        let same = |(run, had): &(std::rc::Weak<Analysis>, bool)| *had == ready && run.as_ptr() == Rc::as_ptr(analysis);
        if !self.listed.as_ref().is_some_and(same) {
            self.listed = Some((Rc::downgrade(analysis), ready));
            self.send_names(analysis, Some(analysis.main_path()));
        }
    }

    /// [`NAMES`] of `analysis`, the run of `root` (none: of no document), unless the same went out last. Only to the
    /// page (one thread, [`Self::serving`]): an editor asks a request, answered at the run's pauses.
    fn send_names(&mut self, analysis: &Analysis, root: Option<&Path>) {
        use std::hash::{Hash, Hasher};
        if self.inbox.is_some() || analysis.stopped() {
            return;
        }
        // (of no document: which names are missing, its text says)
        let records = names_offered(analysis, None, root.is_some());
        let loaded: std::collections::BTreeSet<&str> =
            (analysis.facts.loads.iter()).filter(|l| l.kind.is_package()).map(|l| l.name.as_str()).collect();
        let settings = &analysis.settings;
        let params = serde_json::json!({ "file": root, "records": records, "loaded": loaded,
            "verbatim": crate::linter::verbatim::called(analysis),
            "config": { "math_environments": settings.conventions.completion.math_environments,
                "verbatim": settings.lints.early.verbatim } });
        let mut hash = std::hash::DefaultHasher::new();
        params.to_string().hash(&mut hash);
        if self.named.insert(root.map(Path::to_path_buf).unwrap_or_default(), hash.finish()) != Some(hash.finish()) {
            let _ = self.outbox.send(Notification::new(NAMES.into(), params));
        }
    }

    /// The names in force in `analysis`, for the completions that do not wait ([`offers`]): of the documents it answers
    /// for, or of every document where none does (the installation's). The page keeps its own ([`Self::send_names`]).
    /// `told`: with the arguments their calls read, in idle time.
    fn keep_names(&self, analysis: &Analysis, told: bool) {
        if self.inbox.is_none() || analysis.stopped() {
            return;
        }
        let runs = |d: &Doc| d.analysis.as_ref().is_some_and(|a| std::ptr::eq(&**a, analysis));
        let of: Vec<Uri> = self.docs.iter().filter(|(_, d)| runs(d)).map(|(uri, _)| uri.clone()).collect();
        let mut names = crate::queries::query::scope_names(analysis);
        names.retain(|n| n.chars().all(|c| c.is_alphabetic() || c == '@'));
        let rows = if told { names_offered(analysis, None, false) } else { Vec::new() };
        let mut args: HashMap<String, Option<String>> = names_with_arguments(&rows).into_iter().collect();
        let names = names.into_iter().map(|n| (args.remove(&n).flatten(), n)).map(|(args, n)| (n, args));
        let names = std::sync::Arc::new(names.collect::<Vec<_>>());
        let mut offers = crate::util::lock(&self.hovers.offers);
        match of.is_empty() {
            true => offers.named(None, names),
            false => of.into_iter().for_each(|uri| offers.named(Some(uri), names.clone())),
        }
    }

    /// What the installation gives every document: an empty one's run, made for the first text no run has read.
    fn blank(&mut self) -> Rc<Analysis> {
        if let Some(blank) = &self.blank {
            return blank.clone();
        }
        // Not stored: the kernel's names written and packed take longer than this run.
        let mut cfg = self.cfg.clone();
        cfg.cache.document = false;
        let blank = Rc::new(Machine::analyze("", None, &cfg));
        self.send_names(&blank, None);
        self.keep_names(&blank, false);
        self.blank = Some(blank.clone());
        blank
    }

    /// Whether the run that reads `uri` is the one the last session kept, as all it read stands: it takes no step, so
    /// its names come before an empty document's would.
    fn read_before(&mut self, uri: &Uri) -> bool {
        let Some(doc) = self.docs.get(uri) else { return false };
        // the run is of the texts typed, the last session's was of the files
        if crate::project::overlay::peek(&doc.path).as_ref() != Some(&doc.text) {
            return false;
        }
        let (root, text) = self.unread_root(doc);
        let cfg = self.settings_of(&root, &text);
        discovery::is_document(&text) && self.states(&root, cfg).stands(&text, &root)
    }

    /// The states a build of the document `root` under `cfg` starts from. The first in a session starts from the
    /// states and files the last session's left.
    fn states(&mut self, root: &Path, cfg: &'static Config) -> &mut crate::analysis::machine::Checkpoints<'static> {
        let key = canonical(root);
        // other settings: nothing made under the last ones stands
        if self.checkpoints.get(&key).is_some_and(|c| !std::ptr::eq(c.cfg(), cfg)) {
            self.checkpoints.remove(&key);
        }
        self.checkpoints.entry(key.clone()).or_insert_with(|| {
            let mut new = crate::analysis::machine::Checkpoints::from_disk(cfg, &key);
            new.pending = crate::caches::document::left_build(cfg, root).map(|left| (None, left));
            new
        })
    }

    /// Whether what a taken command writes is known by its document's text alone, which no run has read: the answer does
    /// not wait for that run.
    fn told(&self, msg: &EngineMsg) -> bool {
        let EngineMsg::Resolve(item, _) = msg else { return false };
        let of = item.data.as_ref().filter(|d| d["fill"] == true).and_then(|d| d["uri"].as_str()?.parse::<Uri>().ok());
        let doc = of.and_then(|uri| self.docs.get(&uri)).filter(|d| d.analysis.is_none());
        let (Some(doc), Some(blank)) = (doc, &self.blank) else { return false };
        let sources = crate::linter::fix::Sources::default();
        sources.open(&doc.path.to_string_lossy(), &doc.text);
        let (files, name) = (crate::linter::shared::unread(blank, &sources), item.label.trim_start_matches('\\'));
        crate::linter::shared::called(blank, &files, |n| n == name).iter().any(|told| told.args.is_some())
    }

    /// The names of a document no run has read, by the class and packages its root's text loads, again when these
    /// change: to the page ([`NAMES`]), else for the completions that do not wait ([`offers`]).
    fn send_unread(&mut self, uri: &Uri) {
        if self.docs.get(uri).is_none_or(|d| d.analysis.is_some()) || self.blank.is_none() && self.read_before(uri) {
            return;
        }
        let blank = self.blank();
        let Some(doc) = self.docs.get(uri) else { return };
        let (root, text) = self.unread_root(doc);
        if !crate::linter::shared::exports_ready(&blank) {
            self.unnamed.retain(|(waits, ..)| waits != uri);
            self.unnamed.push((uri.clone(), root, text));
            return;
        }
        let last = self.unread.get(&doc.path);
        let Some((listed, records)) = unread_names(&blank, &root, &text, last) else { return };
        self.unread.insert(doc.path.clone(), listed);
        if self.inbox.is_some() {
            crate::util::lock(&self.hovers.offers).unread(uri, names_with_arguments(&records));
            return;
        }
        let params = serde_json::json!({ "file": root, "records": records, "unread": true });
        let _ = self.outbox.send(Notification::new(NAMES.into(), params));
    }

    /// The document whose class and packages `doc` has before a run says who reads it, and its text: the first of
    /// [`Self::roots_of`], as the run tries them, else its own.
    fn unread_root(&self, doc: &Doc) -> (PathBuf, String) {
        let text = |root: &PathBuf| crate::project::overlay::read_to_string(root).ok();
        let roots = self.roots_of(&doc.path, &doc.text).1.into_iter();
        let own = canonical(&doc.path);
        let mut roots = roots.filter(|root| canonical(root) != own).filter_map(|root| Some((text(&root)?, root)));
        let root = roots.find(|(text, _)| discovery::is_document(text)).map(|(text, root)| (root, text));
        root.unwrap_or_else(|| (doc.path.clone(), doc.text.clone()))
    }

    /// The roots through which `path` may be read, in the order a run tries them: the one its `% !TeX root` line names,
    /// else for an input (the first item) its last owner, the project's main file and those that name it.
    fn roots_of(&self, path: &Path, text: &str) -> (bool, Vec<PathBuf>) {
        // A file that is no document (an input, a package part) is read through the document that reads it. Literate
        // sources are their own.
        let literate = crate::project::literate::Literate::of(path).is_some();
        let input = !literate && !discovery::is_document(text);
        let mut roots: Vec<PathBuf> = match (discovery::declared_root(path, text), input) {
            (Some(root), _) => vec![root],
            (None, true) => self.owners.get(&canonical(path)).into_iter().chain(&self.main).cloned().collect(),
            (None, false) => Vec::new(),
        };
        if input {
            let folder = self.searched(path);
            let cfg = crate::project::config::Config::discover(&folder);
            roots.extend(discovery::around(&folder, 1, &cfg).candidate_roots(path));
        }
        (input, roots)
    }

    /// `analysis`, run for an edit in `uri`, also answers the other open files of its root. They hold the run before
    /// the edit, whose places in `uri` are gone. A file edited since has its own run coming.
    fn install_beside(&mut self, uri: &Uri, analysis: &Rc<Analysis>) {
        let root = analysis.file_name(analysis.main_file);
        let beside: Vec<(Uri, String)> = (self.docs.iter())
            .filter(|(u, d)| {
                *u != uri && !self.dirty.contains(u) && analysis.files.iter().any(|f| Path::new(&f.path) == d.path)
            })
            .filter(|(_, d)| {
                d.analysis.as_ref().is_some_and(|a| !Rc::ptr_eq(a, analysis) && a.file_name(a.main_file) == root)
            })
            .map(|(u, d)| (u.clone(), d.text.clone()))
            .collect();
        for (u, text) in beside {
            self.install(&u, analysis, &text, true);
        }
    }

    /// [`Self::publish_lint`]. Trial documents (which package gives a missing name) take seconds: the names are marked
    /// without them, and [`Self::search`] adds what they say. A server of one thread (the page's, `satex gui`'s) sends one
    /// answer per message: it has both at once.
    fn publish_run(
        &mut self,
        analysis: &Rc<Analysis>,
        path: &Path,
        versions: &[(PathBuf, i32)],
        shift: Option<plugins::incremental::Shift>,
    ) {
        if self.inbox.is_none() {
            return self.publish_lint(analysis, path, versions, shift);
        }
        let left = crate::linter::shared::left();
        crate::analysis::probe::leaving_trials(|| self.publish_lint(analysis, path, versions, shift));
        self.searches.retain(|(p, _)| p != path);
        if crate::linter::shared::left() != left {
            self.searches.push((path.to_path_buf(), analysis.clone()));
        }
    }

    /// Makes the trials a run's findings wait for ([`Self::searches`]) and publishes the findings again, now with the
    /// packages to load. Stops for a message the engine must take itself, a newer text first of all; the trials made
    /// stand, and it goes on once idle. Whether another may follow.
    fn search(&mut self) -> bool {
        if !self.dirty.is_empty() {
            return false;
        }
        let Some((path, analysis)) = self.searches.pop() else { return false };
        let current = |d: &&Doc| d.path == path && d.analysis.as_ref().is_some_and(|a| Rc::ptr_eq(a, &analysis));
        let Some(doc) = self.docs.values().find(current) else { return true };
        // the text the run's places are of, as in [`Self::reuse`]
        let (new, shift) = (doc.text.clone(), doc.shift);
        let read = doc.analyzed.clone().filter(|old| shift.is_some() && *old != new);
        let versions = self.versions();
        let (queue, had, newer) = (self.deferred.clone(), self.deferred.borrow().len(), self.newer_text());
        let waits = move || queue.borrow().len() > had || newer();
        let read = read.map(|old| {
            crate::project::overlay::set(&path, new);
            crate::project::overlay::placed(crate::project::overlay::set, [(path.as_path(), old)])
        });
        // the findings of the same run again: no new analysis
        let done = crate::analysis::probe::abandonable(Box::new(waits), || {
            crate::util::progress::trial(|| self.publish_lint(&analysis, &path, &versions, shift));
        });
        drop(read);
        if done.is_none() {
            self.searches.push((path, analysis));
        }
        done.is_some()
    }

    /// Lints `analysis`, publishing its diagnostics under `versions`, moved by `shift` in `path` when a kept run
    /// crossed an edit there.
    fn publish_lint(
        &mut self,
        analysis: &Rc<Analysis>,
        path: &Path,
        versions: &[(PathBuf, i32)],
        shift: Option<plugins::incremental::Shift>,
    ) {
        // Requests that only read are answered while the rules run.
        let orphan = self.orphans.contains(&canonical(path));
        // A file no root reads runs in a root's preamble. The other open files it reads are context; their findings
        // belong to their own root's run.
        let open: Vec<PathBuf> = if orphan { Vec::new() } else { self.open_paths() };
        let open: Vec<&Path> = open.iter().map(PathBuf::as_path).collect();
        // the lint of the run this one may be apart from an edit: its findings stand where the edit left them
        let root = canonical(analysis.main_path());
        // what the rules read of the disk, the findings stand on too
        let recorder = crate::project::overlay::Recorder::start();
        let (mut published, candidates) = self.serving(|engine| {
            let mut laps = crate::util::progress::Laps::new(engine.cfg.verbose >= 2, "findings");
            let last = engine.lints.get(&root).map(|(run, kept)| (&**run, kept));
            let (records, kept) = handlers::findings_keeping(analysis, last);
            if engine.cfg.verbose >= 2 {
                crate::util::progress::note!("satex: findings kept from the last run: {}", kept.stood.join(", "));
            }
            engine.lints.insert(root.clone(), (analysis.clone(), kept));
            let records = unsilenced(&engine.silenced, records);
            laps.lap("rules");
            let candidates = crate::linter::style_candidates(&records, &analysis.settings.lints.style_prompt);
            laps.lap("style");
            let published = publish(&mut engine.actions, analysis, records, path, &open);
            laps.lap("diagnostics");
            (published, candidates)
        });
        let read = recorder.reads();
        if let Some(outside) =
            self.runs.get_mut(&root).filter(|r| Rc::ptr_eq(&r.analysis, analysis)).and_then(|r| r.outside.as_mut())
        {
            outside.extend(read);
            crate::caches::document::distinct(outside);
        }
        let own = handlers::path_uri(&path.display().to_string());
        // Which files a document reads, and what it does, is not known without its kernel (ConTeXt).
        // Nor what a file without a document rests on.
        let unread = analysis.facts.diagnostics.iter().find(|d| d.code == Code::ContextKernel);
        let unread = unread.or(analysis.preamble_unknown());
        let note = match unread {
            Some(d) => Some((d.code, d.message.to_string())),
            None => orphan.then(|| match self.unreached.get(&canonical(path)) {
                Some(root) => {
                    let root = root.file_name().unwrap_or_default().to_string_lossy();
                    (Code::UnreadDocument, format!("{root} names this file, but its analysis never came to it."))
                }
                None => (Code::UnreachableFile, "No root document reads this file.".to_string()),
            }),
        };
        if let Some((own, (code, message))) = published.iter_mut().find(|p| p.uri == own).zip(note) {
            // read apart from its root, it lacks what comes before it there: nothing found so is said
            if code == Code::UnreadDocument {
                own.diagnostics.clear();
                self.actions.remove(&own.uri);
            }
            own.diagnostics.push(lsp_types::Diagnostic {
                severity: Some(lsp_types::DiagnosticSeverity::INFORMATION),
                code: Some(lsp_types::NumberOrString::String(code.to_string())),
                source: Some("satex".into()),
                message,
                ..Default::default()
            });
        }
        // one closed while the rules ran shows nothing any more
        published.retain(|p| self.docs.values().any(|d| handlers::path_uri(&d.path.display().to_string()) == p.uri));
        published.retain_mut(|p| {
            if let Some(shift) = shift.filter(|_| p.uri == own) {
                let mut moved = serde_json::to_value(&p.diagnostics).unwrap_or_default();
                shift.apply(&mut moved);
                p.diagnostics = serde_json::from_value(moved).unwrap_or_default();
                self.actions.get_mut(&own).into_iter().for_each(|f| f.shift(shift));
            }
            if analysis.stopped() {
                keep_unfinished(p, self.published.get(&p.uri).map(|(_, last)| last));
            }
            p.version = version_of(versions, &p.uri);
            // a second lint of the run ([`Self::search`]) sends what it changed
            let last = self.published.insert(p.uri.clone(), (Rc::downgrade(analysis), p.clone()));
            !last.is_some_and(|(run, last)| last == *p && run.upgrade().is_some_and(|r| Rc::ptr_eq(&r, analysis)))
        });
        self.send_diagnostics(published);
        if !analysis.stopped() {
            self.tell_missing(analysis);
        }
        // the project's style is asked of its root's run, not of another document in the folder
        let named = self.main.clone().or_else(|| self.cfg.project.root.as_ref().map(|r| self.root.join(r)));
        if !analysis.stopped() && named.is_none_or(|main| canonical(&main) == root) {
            self.ask_style(candidates);
        }
    }

    /// Keeps `uri`'s last run across the edits since, when an incremental plugin ([`plugins::incremental`]) takes them,
    /// and publishes its results for the new text. `false` when a run must follow.
    fn reuse(&mut self, uri: &Uri) -> bool {
        use plugins::incremental::{Edit, Reuse};
        // Another document's edit may change the same run.
        if self.dirty.iter().any(|d| d != uri) {
            return false;
        }
        let Some(doc) = self.docs.get(uri) else { return false };
        let (Some(analysis), Some(old)) = (doc.analysis.clone(), doc.analyzed.clone()) else { return false };
        let (path, new) = (doc.path.clone(), doc.text.clone());
        // a file it stands on changed ([`Engine::look`])
        if self.runs.values().any(|r| Rc::ptr_eq(&r.analysis, &analysis) && r.outside.is_none()) {
            return false;
        }
        if route(&path, &old) != route(&path, &new) {
            return false;
        }
        let name = path.display().to_string();
        let Some(edit) = Edit::new(&analysis, &name, &old, &new) else { return false };
        let Some((plugin, how)) = plugins::incremental::decide(&edit) else { return false };
        let shift = edit.shift();
        if how == Reuse::Provisional {
            // Only an engine with its own clock waits for the pause.
            let pause = Duration::from_millis(analysis.settings.type_plugins.typing.pause_ms);
            if self.inbox.is_none() || self.edited.get(uri).is_none_or(|t| t.elapsed() >= pause) {
                return false;
            }
            if doc.shift == Some(shift) {
                self.mark_dirty(uri);
                return true;
            }
        }
        let versions = self.versions();
        // The run no longer stands for its texts: back at them, it runs again.
        self.runs.values_mut().filter(|r| Rc::ptr_eq(&r.analysis, &analysis)).for_each(|r| r.texts = 0);
        // The rules read the text the run's positions are of, then everything the new one.
        let read = if how == Reuse::Fresh { &new } else { &old };
        crate::project::overlay::set(&path, new.clone());
        let read = crate::project::overlay::placed(crate::project::overlay::set, [(path.as_path(), read.clone())]);
        self.publish_run(&analysis, &path, &versions, (how != Reuse::Fresh).then_some(shift));
        drop(read);
        if let Some(doc) = self.docs.get_mut(uri) {
            match how {
                Reuse::Fresh => (doc.analyzed, doc.shift) = (Some(new), None),
                _ => doc.shift = Some(shift),
            }
        }
        // A provisional result stays dirty: [`Engine::flush`] took it off the list.
        self.dirty.retain(|d| d != uri);
        if how == Reuse::Provisional {
            self.dirty.push(uri.clone());
        }
        plugins::incremental::count(plugin);
        let text = format!("{}: {plugin}", if how == Reuse::Provisional { "provisional" } else { "reused" });
        crate::util::progress::note!("satex: {text}");
        crate::util::progress::tell(crate::util::progress::Status { text, ..Default::default() });
        true
    }

    /// Drops the runs replaced since the last rest ([`Engine::buried`], [`Checkpoints::rest`]), between messages, once
    /// their replacements went out.
    fn rest_buried(&mut self) {
        self.buried.clear();
        self.checkpoints.values_mut().for_each(crate::analysis::machine::Checkpoints::rest);
    }

    /// Keeps the states of each document's last run for the next session (`satex/keep`), as the command line does after
    /// a run of `limits.checkpoint_disk_steps`. Asked for, never done between edits: writing them takes a run's time.
    fn keep_states(&self) {
        for (root, checkpoints) in &self.checkpoints {
            let long = |a: &Analysis| !a.stopped() && a.tex_steps() >= checkpoints.cfg().limits.checkpoint_disk_steps;
            if self.runs.get(root).is_some_and(|run| long(&run.analysis)) {
                checkpoints.to_disk(root, crate::analysis::machine::Packing::Small);
            }
            self.runs.get(root).into_iter().for_each(|run| crate::analysis::answers::save(&run.analysis, true));
        }
    }

    /// Whether a newer text, of any open file, came since the one taken last. It makes a run or a question about the
    /// older one stale.
    fn newer_text(&self) -> Box<dyn Fn() -> bool> {
        #[cfg(not(target_os = "emscripten"))]
        {
            let (kept, taken) = (self.hovers.clone(), self.taken);
            Box::new(move || kept.edits.load(std::sync::atomic::Ordering::Relaxed) > taken)
        }
        #[cfg(target_os = "emscripten")]
        Box::new(wasm::cancelled)
    }

    /// What a build tells the editor between its runs ([`SETTLED_NOTIFICATION`]): the findings no later run changes.
    /// With `lsp.provisional`, after `lsp.provisional_after_ms` of a run, all of them. A finding of a rule that reads
    /// more than the text is provisional: this run read build files the next one reads changed, and a rule's facts
    /// cover the whole run, so none is known to stand.
    fn between_runs(&self, root: &Path, cfg: &Config, shows: stream::Shows) -> crate::analysis::machine::BetweenRuns {
        let (outbox, silenced, root) = (self.outbox.clone(), self.silenced.clone(), root.to_path_buf());
        let open = self.open_paths();
        let versions = self.versions();
        let (lsp, runs) = (&self.cfg.lsp, cfg.limits.build_runs);
        let (wanted, after) = (lsp.provisional, std::time::Duration::from_millis(lsp.provisional_after_ms));
        let since = std::cell::Cell::new(std::time::Instant::now());
        Box::new(move |analysis| {
            let all = wanted && since.get().elapsed() >= after;
            let records = if all {
                let mut records = handlers::run_findings(analysis);
                for r in records.iter_mut() {
                    if !r
                        .get("code")
                        .and_then(Json::as_str)
                        .is_some_and(|c| c.parse().is_ok_and(crate::linter::settled))
                    {
                        r.insert("provisional".into(), Json::Bool(true));
                    }
                }
                records
            } else {
                handlers::settled_findings(analysis)
            };
            let records = unsilenced(&silenced, records);
            let open: Vec<&Path> = open.iter().map(PathBuf::as_path).collect();
            let mut fixes = HashMap::default();
            for mut params in publish(&mut fixes, analysis, records, &root, &open) {
                params.version = version_of(&versions, &params.uri);
                // what the file shows while the next run reads on ([`stream`])
                if all && let Some(shown) = shows.borrow_mut().get_mut(&params.uri) {
                    shown.1 = params.diagnostics.clone();
                } else if all {
                    shows.borrow_mut().insert(params.uri.clone(), (true, params.diagnostics.clone()));
                }
                let mut params = settled_params(&params, &fixes);
                if all {
                    params["run"] = analysis.build_runs.into();
                    params["runs"] = runs.into();
                }
                notify_to(&outbox, Notification::new(SETTLED_NOTIFICATION.into(), params));
            }
            since.set(std::time::Instant::now());
        })
    }

    /// Early findings of `text` at `path` ([`crate::linter::early`]), sent as settled before its run. A file with
    /// nothing published yet gets them as provisional diagnostics, which the run's own replace.
    fn send_early(&mut self, path: &Path, text: &str) {
        // the settings of the document that reads the file, where one is known
        let root = self.owners.get(&canonical(path)).cloned();
        let cfg = match root.and_then(|r| Some((crate::project::overlay::peek(&r)?, r))) {
            Some((source, root)) => self.settings_of(&root, &source),
            None => self.settings_of(path, text),
        };
        if !cfg.lints.early.enabled {
            return;
        }
        let (sketch, records) = handlers::early_findings(text, path, cfg);
        let records = unsilenced(&self.silenced, records);
        let open: Vec<&Path> = self.docs.values().map(|d| d.path.as_path()).collect();
        let mut fixes = HashMap::default();
        for params in publish(&mut fixes, &sketch, records, path, &open) {
            if !params.diagnostics.is_empty() && !self.published.contains_key(&params.uri) {
                let _ = self.outbox.send(Notification::new("textDocument/publishDiagnostics".into(), params.clone()));
                // what a budget-stopped run keeps ([`keep_unfinished`]): it cannot retract them
                self.published.insert(params.uri.clone(), (std::rc::Weak::new(), params.clone()));
            }
            let _ = self.outbox.send(Notification::new(SETTLED_NOTIFICATION.into(), settled_params(&params, &fixes)));
        }
    }

    /// The engine rests. After a stopped run a newer one follows, so the findings stay held back.
    fn rest(&self) {
        if self.cancelled && !self.dirty.is_empty() {
            crate::util::progress::tell(crate::util::progress::Status {
                text: "analysis follows".into(),
                phase: "pending".into(),
                ..Default::default()
            });
        } else {
            crate::util::progress::idle();
        }
    }

    /// `note` to the client now: the browser's server hands it over mid-message, the others through the outbox.
    fn notify_now(&self, note: Notification) {
        notify_to(&self.outbox, note);
    }

    fn versions(&self) -> Vec<(PathBuf, i32)> {
        self.docs.values().map(|d| (d.path.clone(), d.version)).collect()
    }

    fn open_paths(&self) -> Vec<PathBuf> {
        self.docs.values().map(|d| d.path.clone()).collect()
    }

    /// Queues `uri` for a run.
    fn mark_dirty(&mut self, uri: &Uri) {
        if !self.dirty.contains(uri) {
            self.dirty.push(uri.clone());
        }
    }

    fn send_diagnostics(&self, published: Vec<PublishDiagnosticsParams>) {
        for params in published {
            let _ = self.outbox.send(Notification::new("textDocument/publishDiagnostics".into(), params));
        }
    }

    /// Says which files a run lacked, each once a session.
    fn tell_missing(&mut self, analysis: &Analysis) {
        // a page has no folder of its own to download into
        if cfg!(target_os = "emscripten") {
            return;
        }
        let files = crate::plugins::packages::lacking(analysis).into_iter();
        let new: Vec<String> = files.filter(|f| self.lacked.insert(f.clone())).collect();
        if !new.is_empty() {
            let _ = self.outbox.send(Notification::new(missing::NOTE.into(), serde_json::json!({ "files": new })));
        }
    }

    /// Sends the style candidates not asked about yet in this session.
    fn ask_style(&mut self, candidates: Vec<crate::queries::query::Record>) {
        let asked = &mut self.asked;
        let new: Vec<_> = candidates
            .into_iter()
            .filter(|c| asked.insert(c.get("code").and_then(Json::as_str).unwrap_or_default().to_string()))
            .collect();
        if !new.is_empty() {
            let _ = self
                .outbox
                .send(Notification::new(STYLE_NOTIFICATION.into(), serde_json::json!({ "candidates": new })));
        }
    }

    /// Records a style prompt's answer. A rule turned off clears the open documents' diagnostics at once, not at the
    /// next start.
    fn answer_style(&mut self, code: String, choice: crate::project::config::StyleChoice) -> Result<Json, String> {
        // the code goes into a YAML list as it is
        crate::linter::explanation(&code).ok_or_else(|| format!("no rule `{code}`"))?;
        let path = crate::project::config::record_style_choice(&self.root, &code, choice)?;
        if choice == crate::project::config::StyleChoice::Off {
            self.silenced.push(code);
            let open = self.open_paths();
            let open: Vec<&Path> = open.iter().map(PathBuf::as_path).collect();
            let analyzed: Vec<(PathBuf, Rc<Analysis>)> =
                self.docs.values().filter_map(|d| Some((d.path.clone(), d.analysis.clone()?))).collect();
            let versions = self.versions();
            for (path, analysis) in analyzed {
                let records = unsilenced(&self.silenced, handlers::findings(&analysis));
                let mut published = publish(&mut self.actions, &analysis, records, &path, &open);
                for p in &mut published {
                    p.version = version_of(&versions, &p.uri);
                    self.published.insert(p.uri.clone(), (Rc::downgrade(&analysis), p.clone()));
                }
                self.send_diagnostics(published);
            }
        }
        Ok(serde_json::json!(path.display().to_string()))
    }

    /// The analysis answering for `path`: that of the root its `% !TeX root` line names, else for an input file the
    /// first candidate root whose run reads it, else its own. The second item says whether it is a new run.
    fn run_for(&mut self, path: &Path, text: &str, hooks: &mut RunHooks) -> (Rc<Analysis>, bool) {
        use crate::project::config::Profile;
        let key = canonical(path);
        let package = matches!(Profile::of_name(Some(path)), Some(Profile::Package | Profile::Class));
        // A package or class named as the root is analyzed as itself, as `lint -f` takes it, whoever loads it.
        if package && self.main.as_deref().is_some_and(|m| canonical(m) == key) {
            self.orphans.remove(&key);
            self.owners.remove(&key);
            return self.run(path, hooks);
        }
        let (input, candidates) = self.roots_of(path, text);
        let mut tried = Vec::new();
        // The first root whose run began the document. An input no root reads is read after its preamble, as that root
        // would read it.
        let mut preamble: Option<PathBuf> = None;
        // Else the first root that names the file.
        let mut named: Option<PathBuf> = None;
        for root in candidates {
            let root_key = canonical(&root);
            if root_key == key || tried.contains(&root_key) {
                continue;
            }
            let run = self.run(&root, hooks);
            if self.cancelled {
                return run;
            }
            // A root that read the file before, and stopped at a budget this time, stays its owner: run alone, the
            // file's references are all undefined.
            let stopped = |a: &Analysis| a.exhausted || a.limits.iter().any(|h| matches!(h.key, "seconds" | "memory"));
            let owner = self.owners.get(&key).is_some_and(|o| canonical(o) == root_key);
            if self.runs.get(&root_key).is_some_and(|r| r.reads.contains(&key) || owner && stopped(&r.analysis)) {
                self.orphans.remove(&key);
                self.owners.insert(key, root);
                return run;
            }
            if preamble.is_none() && crate::linter::shared::document_start(&run.0).is_some() {
                preamble = Some(root.clone());
            }
            if named.is_none() && run.0.facts.unread.contains(&key) {
                named = Some(root.clone());
            }
            // A root that does not read the file is dropped.
            drop(run);
            self.runs.retain(|_, run| Rc::strong_count(&run.analysis) > 1);
            tried.push(root_key);
        }
        if input {
            match named {
                Some(root) => self.unreached.insert(key.clone(), root),
                None => self.unreached.remove(&key),
            };
            // With no root in sight the file is the project's only one, as `lint -f` takes it.
            if !tried.is_empty() {
                self.orphans.insert(key);
            }
        }
        // A part of a package the project provides is read where the package puts it: after loading it, as its own
        // code.
        if input && let Some(owner) = discovery::scan(&crate::project::paths::dir_of(path)).package_owners(path).first()
        {
            let stem = owner.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
            let (load, class) = match owner.is_class_file() {
                true => (String::new(), stem.to_string()),
                false => (format!("\\usepackage{{{stem}}}"), "article".to_string()),
            };
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or_default();
            let root = crate::project::paths::dir_of(path).join(format!(".satex-part-{stem}.tex"));
            let text = format!(
                "\\documentclass{{{class}}}{load}\\makeatletter\\input{{{name}}}\\makeatother\\begin{{document}}\\end{{document}}\n"
            );
            crate::project::overlay::set(&root, text);
            return self.run(&root, hooks);
        }
        // A package or class no root reads is analyzed as itself, as with `-f`: read into a body, its `@` names and
        // preamble commands would fail.
        if package {
            return self.run(path, hooks);
        }
        // LaTeX's own hook reads it once the root's preamble is done.
        if input && let Some(root) = preamble {
            let dir = crate::project::paths::dir_of(&root);
            let name = |p: &Path| p.strip_prefix(&dir).unwrap_or(p).with_extension("").display().to_string();
            let stem = root.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
            let part = dir.join(format!(".satex-part-{stem}.tex"));
            let text =
                format!("\\AddToHook{{begindocument/end}}{{\\input{{{}}}}}\\input{{{}}}\n", name(path), name(&root));
            crate::project::overlay::set(&part, text);
            return self.run(&part, hooks);
        }
        self.run(path, hooks)
    }

    /// `root` analyzed for the open buffers' texts, reused while they match its last run.
    fn run(&mut self, root: &Path, hooks: &mut RunHooks) -> (Rc<Analysis>, bool) {
        let texts = {
            let mut docs: Vec<(&PathBuf, &String)> = self.docs.values().map(|d| (&d.path, &d.text)).collect();
            docs.sort();
            let mut hasher = std::hash::DefaultHasher::new();
            docs.hash(&mut hasher);
            hasher.finish()
        };
        let key = canonical(root);
        let cfg = self.settings_of(root, &crate::project::overlay::peek(root).unwrap_or_default());
        let stands = |run: &&Run| {
            run.texts == texts
                && std::ptr::eq(run.cfg, cfg)
                && run.outside.as_ref().is_some_and(|o| o.iter().all(crate::project::overlay::Read::holds))
        };
        if let Some(run) = self.runs.get(&key).filter(stands) {
            return (run.analysis.clone(), false);
        }
        // the installation is looked at only when idle ([`Engine::look`]): a run of before is asked here
        let back = |run: &&Run| stands(run) && run.analysis.distribution.installation.stands();
        if self.past.get(&key).as_ref().is_some_and(back)
            && let Some(run) = self.past.remove(&key)
        {
            let analysis = run.analysis.clone();
            self.keep_run(key.clone(), run);
            if let Some(checkpoints) = self.checkpoints.get_mut(&key) {
                checkpoints.answered();
            }
            return (analysis, true);
        }
        let mut phases = crate::util::progress::Laps::new(self.cfg.verbose >= 2, "served");
        // The files not open are read from disk: logged, as the document cache does.
        let recorder = crate::project::overlay::Recorder::start();
        let source = crate::project::overlay::read_to_string(root).unwrap_or_default();
        let stale = self.newer_text();
        let shows = self.shows();
        let (between_runs, stream) = (self.between_runs(root, cfg, shows.clone()), self.stream(root, cfg, shows));
        if self.runs.get(&key).is_some_and(|r| !std::ptr::eq(r.cfg, cfg)) {
            self.lints.remove(&key);
        }
        let (analysis, cancelled) = crate::analysis::probe::cancellable(stale, || {
            self.serving(|engine| {
                match discovery::is_document(&source) {
                    // The build's files (`.aux`, the `.bbl`) stay for the next run.
                    true => {
                        let alone = engine.inbox.is_none();
                        let checkpoints = engine.states(root, cfg);
                        checkpoints.between_runs = Some(between_runs);
                        checkpoints.defer_drops = alone;
                        checkpoints.hooks = std::mem::take(hooks);
                        let build = || Machine::build(checkpoints, &source, root, cfg, true);
                        let analysis = crate::analysis::machine::streaming(stream, build);
                        *hooks = std::mem::take(&mut checkpoints.hooks);
                        if let Some((None, left)) = checkpoints.pending.as_ref().filter(|_| !analysis.stopped()) {
                            crate::caches::document::leave_build(cfg, root, left);
                        }
                        analysis
                    }
                    false => {
                        let last = engine.runs.get(&key).map(|r| &r.analysis.interner);
                        Machine::analyze_after(&source, Some(root), cfg, last)
                    }
                }
            })
        });
        phases.lap("build");
        let outside = Some(crate::caches::document::reads_of(&analysis, recorder.reads()));
        phases.lap("reads");
        let analysis = Rc::new(analysis);
        if cancelled {
            self.cancelled = true;
            return (analysis, false);
        }
        // The server's stderr is the client's log.
        for note in analysis.limit_notes() {
            crate::util::progress::note!("satex: {note}");
        }
        let reads: HashSet<PathBuf> = analysis.file_names().iter().map(|f| canonical(Path::new(f))).collect();
        // A document's run says which root each file it reads belongs to.
        if discovery::is_document(&source) {
            for file in &reads {
                self.owners.entry(file.clone()).or_insert_with(|| root.to_path_buf());
            }
        }
        phases.lap("owners");
        self.keep_run(key, Run { texts, analysis: analysis.clone(), reads, outside, cfg });
        let runs = &self.runs;
        self.past.retain(|root, _| runs.contains_key(root));
        self.checkpoints.retain(|root, _| runs.contains_key(root));
        self.lints.retain(|root, _| runs.contains_key(root));
        self.settings.retain(|root, _| runs.contains_key(root));
        (analysis, true)
    }

    /// Answers what the page's mailbox holds from the analyses there are, never from a run it starts. One thread: read
    /// at a run's pauses, or at the page's nudge (`satex/mail`) when no run takes it.
    #[cfg(target_os = "emscripten")]
    fn mail(&self) -> impl FnMut() + use<> {
        let (mut docs, hovers, blank) = (self.docs.clone(), self.hovers.clone(), self.blank.clone());
        move || {
            while let Some(req) = wasm::mail() {
                let id = req.id.clone();
                // A question that brings its text (the page's offers) is of that text, as a native server's
                // pause reads the changes that came meanwhile.
                let uri = req.params.pointer("/textDocument/uri").and_then(Json::as_str);
                if let Some(text) = req.params.get("text").and_then(Json::as_str)
                    && let Some(doc) = uri.and_then(|u| u.parse::<Uri>().ok()).and_then(|u| docs.get_mut(&u))
                {
                    doc.text = text.to_string();
                }
                // As a native server's pause: whatever only reads is answered from the analyses there are.
                let mut send = |msg| {
                    crate::analysis::probe::apart(|| match msg {
                        EngineMsg::ExecuteCommand(body, reply) => {
                            if let Some(found) = held_query(&docs, &body) {
                                let _ = reply.send(Ok(found));
                            }
                        }
                        msg => drop(answer(&docs, &hovers, blank.as_deref(), msg)),
                    });
                    true
                };
                let out = respond(&mut Asker { send: &mut send, until: None }, req, |_, _| Ok(Json::Null));
                // What needs the engine itself is asked again in the worker's order.
                wasm::reply(&match out.response_result {
                    Ok(_) => out,
                    Err(_) => Response::new_err(id, ErrorCode::RequestCanceled as i32, "not during a run".into()),
                });
            }
        }
    }

    /// `f`'s run. Requests that only read are answered from the analyses there are (none before a document's first run,
    /// never a wait). Others wait for the run's end.
    fn serving<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        #[cfg(target_os = "emscripten")]
        if self.inbox.is_none() {
            return crate::util::progress::pausing(Box::new(self.mail()), || f(self));
        }
        let Some(inbox) = self.inbox.clone() else { return f(self) };
        let (mut docs, hovers, blank) = (self.docs.clone(), self.hovers.clone(), self.blank.clone());
        // shared with the pause: work that unwinds for a newer text ([`probe::abandonable`]) loses none
        let waiting = self.deferred.clone();
        let mut unnamed = std::mem::take(&mut self.unnamed);
        let mut looked = std::time::Instant::now();
        let pause = Box::new(move || {
            while let Ok(msg) = inbox.try_recv() {
                match msg {
                    EngineMsg::Change(ref uri, ref text, _) => {
                        if let Some(doc) = docs.get_mut(uri) {
                            doc.text = text.clone();
                        }
                        waiting.borrow_mut().push_back(msg);
                    }
                    // What is asked of it next is answered from the documents that read it.
                    EngineMsg::Open(ref uri, ref path, ref text, version) => {
                        let (text, path) = (text.clone(), path.clone());
                        docs.insert(
                            uri.clone(),
                            Doc { text, version, path, analysis: None, analyzed: None, shift: None },
                        );
                        waiting.borrow_mut().push_back(msg);
                    }
                    EngineMsg::Dialog(ref ask, _) if ask.trials() => waiting.borrow_mut().push_back(msg),
                    msg if awaits_run(&docs, blank.is_some(), &msg) => waiting.borrow_mut().push_back(msg),
                    msg => {
                        let answered = crate::analysis::probe::apart(|| answer(&docs, &hovers, blank.as_deref(), msg));
                        if let Some(msg) = answered {
                            waiting.borrow_mut().push_back(msg);
                        }
                    }
                }
            }
            const LOOK: Duration = Duration::from_millis(50);
            if let Some(blank) = blank.as_deref().filter(|_| !unnamed.is_empty() && looked.elapsed() > LOOK) {
                looked = std::time::Instant::now();
                if crate::linter::shared::exports_ready(blank) {
                    crate::analysis::probe::apart(|| {
                        for (uri, root, text) in unnamed.drain(..) {
                            if let Some((_, records)) = unread_names(blank, &root, &text, None) {
                                crate::util::lock(&hovers.offers).unread(&uri, names_with_arguments(&records));
                            }
                        }
                    });
                }
            }
            crate::analysis::probe::abandon_if_stale();
        });
        crate::util::progress::pausing(pause, || f(self))
    }

    /// After `uri` was analyzed: drop its hovers of names it defines, or all of them when its loads changed. The names
    /// near the author's line are queued for the idle engine.
    fn refresh_hovers(&mut self, uri: &Uri) {
        let Some(analysis) = self.docs.get(uri).and_then(|d| d.analysis.as_ref()) else { return };
        let name = |sym| analysis.interner.name(sym).to_string();
        let loads: Vec<String> = analysis.facts.loads.iter().map(|l| l.name.clone()).collect();
        let same = self.preambles.insert(uri.clone(), loads.clone()).is_some_and(|before| before == loads);
        let dir = crate::project::paths::dir_of(analysis.main_path());
        // The project's own names: defined in the document or a project file (a written `.aux` among them), whatever
        // package read it.
        let own: std::collections::HashSet<String> = analysis
            .facts
            .defs
            .iter()
            .filter(|d| {
                d.package.is_none() || crate::project::paths::within(&dir, Path::new(analysis.file_name(d.span.file)))
            })
            .map(|d| name(d.name))
            .collect();
        let path = self.docs.get(uri).map(|d| d.path.clone()).unwrap_or_default();
        let file = analysis.files.iter().position(|f| Path::new(&f.path) == path);
        let edited = analysis.since.as_ref().and_then(|s| s.window).filter(|w| Some(usize::from(w.0)) == file);
        let asked = || self.caret.iter().map(|c| (&c.0, c.1)).chain(self.placed.iter().map(|p| (&p.0, p.1)));
        let line = edited.map(|w| w.2).or_else(|| asked().find(|(u, _)| *u == uri).map(|(_, line)| line));
        let near = |s: &crate::engine::tex::Span| {
            Some(usize::from(s.file)) == file && line.is_some_and(|l| l.abs_diff(s.line) <= NEAR)
        };
        // The commands the document's own files call, not the kernel's inner ones, and those near the author.
        let mut owned: HashMap<crate::engine::tex::FileId, bool> = HashMap::default();
        let mut called: std::collections::HashSet<crate::engine::tex::Sym> = Default::default();
        let mut used: HashMap<crate::engine::tex::Sym, u32> = HashMap::default();
        for e in &analysis.facts.expansions {
            let file = e.span.file;
            if *owned
                .entry(file)
                .or_insert_with(|| crate::project::paths::within(&dir, Path::new(analysis.file_name(file))))
            {
                called.insert(e.name);
                if near(&e.span) {
                    *used.entry(e.name).or_default() += e.count.max(1);
                }
            }
        }
        let mut used: Vec<(u32, String)> = used.into_iter().map(|(sym, n)| (n, name(sym))).collect();
        let called: std::collections::HashSet<String> = called.into_iter().map(name).collect();
        used.sort_by(|a, b| b.cmp(a));
        // A run that is the last one apart from an edit read the installation's files as that
        // one did ([`crate::analysis::machine::Since`]): the store named after them stands.
        let known = self.stores.get(uri).filter(|_| same && analysis.since.is_some()).map(|(path, _)| path.clone());
        let store = known.or_else(|| hover_store(self.cfg, analysis, &dir));
        let docs = crate::plugins::docs::index(&self.cfg.docs);
        let mut dirs = std::collections::HashSet::new();
        for file in analysis.file_names().iter().map(Path::new).filter(|_| self.cfg.plugins.docs) {
            if dirs.insert(file.parent()) {
                docs.request(file);
            }
        }
        let mut hovers = crate::util::lock(&self.hovers);
        // A called name's hover says what the run's calls showed of it: it stands where the calls do.
        let carried = std::mem::take(&mut self.carried);
        hovers.retain(|(u, n), _| u != uri || same && !own.contains(n) && (carried || !called.contains(n)));
        // What an earlier session kept for these same loads.
        if !same && let Some(path) = &store {
            let kept: HashMap<String, Option<String>> = crate::caches::kept(path).unwrap_or_default();
            // A name a manual mined since documents may have been kept without it.
            for (name, markdown) in kept.into_iter().filter(|(name, markdown)| {
                let none = markdown.as_ref().is_some_and(|m| m.contains(crate::queries::said::NONE));
                !own.contains(name) && !called.contains(name) && !docs.knows(name) && !none
            }) {
                hovers.entry((uri.clone(), name)).or_insert(markdown);
            }
        }
        match store {
            Some(path) => self.stores.insert(uri.clone(), (path, own.clone())),
            None => self.stores.remove(uri),
        };
        self.prefill.retain(|(u, _)| u != uri);
        self.ahead = Duration::ZERO;
        for (_, n) in used {
            if !hovers.contains_key(&(uri.clone(), n.clone())) {
                self.prefill.push_back((uri.clone(), n));
            }
        }
    }

    /// Writes `uri`'s hovers of kernel and package names where the next session reads them.
    fn store_hovers(&self, uri: &Uri) {
        let Some((path, own)) = self.stores.get(uri) else { return };
        let hovers = crate::util::lock(&self.hovers);
        let kept: std::collections::BTreeMap<&String, &Option<String>> = (hovers.iter())
            .filter(|((u, n), _)| u == uri && !own.contains(n))
            // one that found no documentation may find it once a manual is mined: not kept for later
            .filter(|(_, m)| !m.as_ref().is_some_and(|m| m.contains(crate::queries::said::NONE)))
            .map(|((_, n), m)| (n, m))
            .collect();
        crate::caches::keep(path, &kept);
    }

    /// How long queued hovers wait: until the editor is quiet for the typing pause. One in progress stops only at its
    /// probes, so a request asked meanwhile would wait for it.
    fn prefill_waits(&self) -> Option<Duration> {
        let pause = Duration::from_millis(self.cfg.type_plugins.typing.pause_ms);
        let rest = pause.checked_sub(self.heard?.elapsed())?;
        (!self.prefill.is_empty() && !rest.is_zero()).then_some(rest)
    }

    /// Idle work after a run's findings went out: what completions and hovers read of the whole run
    /// ([`handlers::warm`]), then the arguments of the names offered first. Stops at its next pause for a message the
    /// engine must take itself, or a newer text where one thread serves, and is tried again; a finished part stays. A
    /// run replaced meanwhile is not built for.
    fn settle(&mut self) {
        let Some(analysis) = self.settle.take() else { return };
        if !self.docs.values().any(|d| d.analysis.as_ref().is_some_and(|a| Rc::ptr_eq(a, &analysis))) {
            return;
        }
        let waits = self.interrupts();
        let done = crate::analysis::probe::abandonable(waits, || {
            self.serving(|engine| {
                let caret = engine.caret_place();
                handlers::warm(&analysis, caret.as_ref().map(|(path, line)| (path.as_str(), *line)));
                engine.actions.values().for_each(|fixes| drop(fixes.actions()));
            });
        });
        if done.is_none() || !self.probe_idle(&analysis) {
            self.settle = Some(analysis);
            return;
        }
        let waits = self.interrupts();
        let done = crate::analysis::probe::abandonable(waits, || {
            self.serving(|engine| {
                // the page's first key may need the whole index: read while it is quiet, not at the start
                if engine.inbox.is_none() && crate::linter::shared::exports_ready(&analysis) {
                    drop(crate::linter::shared::exports(&analysis));
                }
                engine.send_names(&analysis, Some(analysis.main_path()));
                engine.keep_names(&analysis, true);
            });
        });
        if done.is_none() {
            self.settle = Some(analysis);
        }
    }

    /// Whether idle work stops: for a message the engine must take itself, or a newer text where one thread serves.
    fn interrupts(&self) -> Box<dyn Fn() -> bool> {
        let (queue, had) = (self.deferred.clone(), self.deferred.borrow().len());
        #[cfg(not(target_os = "emscripten"))]
        let newer = self.inbox.is_none().then(|| self.newer_text());
        #[cfg(target_os = "emscripten")]
        let newer = Some(wasm::waits);
        Box::new(move || queue.borrow().len() > had || newer.as_ref().is_some_and(|newer| newer()))
    }

    /// The file and line the author is at.
    fn caret_place(&self) -> Option<(String, u32)> {
        let caret = (self.caret.as_ref().map(|(uri, line)| (uri, *line)))
            .or(self.placed.as_ref().map(|(uri, line, _)| (uri, *line)));
        caret.and_then(|(uri, line)| Some((self.docs.get(uri)?.path.display().to_string(), line)))
    }

    /// The idle trials of `analysis`, within what the last opened file left of `lsp.probe_names` and `probe_ms`; a
    /// change on disk is looked for between them. `false`: to be gone on with.
    fn probe_idle(&mut self, analysis: &Rc<Analysis>) -> bool {
        let (mut names, time) = self.probes_left;
        if names == 0 || time.is_zero() {
            return true;
        }
        let started = std::time::Instant::now();
        let until = started + time;
        let look = self.cfg.lsp.files_check_ms;
        // not so often that no trial ever ends
        let look = (look > 0).then(|| started + Duration::from_millis(look.max(1000)));
        let message = Rc::new(self.interrupts());
        let waits = {
            let message = message.clone();
            move || {
                let now = std::time::Instant::now();
                message() || now >= until || look.is_some_and(|at| now >= at)
            }
        };
        let done = crate::analysis::probe::abandonable(Box::new(waits), || {
            self.serving(|engine| {
                crate::queries::query::probe_left(analysis);
                let caret = engine.caret_place();
                let near = caret.and_then(|(path, line)| Some((type_at::file_of(analysis, &path)?, line)));
                crate::queries::query::probe_used(analysis, near, &mut names);
            });
        });
        self.probes_left = (names, time.saturating_sub(started.elapsed()));
        crate::analysis::answers::save(analysis, true);
        done.is_some() || self.probes_left.1.is_zero()
    }

    /// Idle work for the next edit: places the checkpoints an edit on the caret's line resumes from
    /// ([`crate::analysis::machine::Checkpoints::place_at`]), so the first word typed there runs its paragraph, not the
    /// text from the last checkpoint before it. Stops for any message and is tried again.
    fn place_ahead(&mut self) {
        let Some((uri, line)) = self.caret.take() else { return };
        let Some(doc) = self.docs.get(&uri) else { return };
        let Some(analysis) = doc.analysis.clone().filter(|_| doc.analyzed.as_ref() == Some(&doc.text)) else { return };
        let same = |p: &(Uri, u32, std::rc::Weak<Analysis>)| {
            p.0 == uri && p.1 == line && p.2.upgrade().is_some_and(|a| Rc::ptr_eq(&a, &analysis))
        };
        if self.placed.as_ref().is_some_and(same) || !self.dirty.is_empty() {
            return;
        }
        let file = doc.path.clone();
        let key = canonical(&file);
        let root = match self.checkpoints.contains_key(&key) {
            true => Some(key),
            false => self.owners.get(&key).map(|root| canonical(root)).filter(|r| self.checkpoints.contains_key(r)),
        };
        let Some(root) = root else { return };
        for doc in self.docs.values() {
            crate::project::overlay::set(&doc.path, doc.text.clone());
        }
        let source = crate::project::overlay::read_to_string(&root).unwrap_or_default();
        let done = self.serving(|engine| {
            let checkpoints = engine.checkpoints.get_mut(&root)?;
            crate::analysis::probe::background(|| {
                crate::util::progress::because("checkpoints placed at the caret", || {
                    checkpoints.place_at(&source, &file, line)
                })
            })
        });
        match done {
            Some(_) => self.placed = Some((uri, line, Rc::downgrade(&analysis))),
            // A message came first: placed once the engine is idle again.
            None => self.caret = self.caret.take().or(Some((uri, line))),
        }
    }

    /// One queued hover, computed and kept. When a document's queue is done, its hovers are stored for the next
    /// session.
    fn prefill_one(&mut self) {
        self.serving(Self::prefill_next);
    }

    fn prefill_next(&mut self) {
        // The rest is computed when asked for.
        if self.ahead >= Duration::from_millis(self.cfg.lsp.ahead_ms) {
            let left: std::collections::HashSet<Uri> = self.prefill.drain(..).map(|(uri, _)| uri).collect();
            left.iter().for_each(|uri| self.store_hovers(uri));
            return;
        }
        let Some((uri, name)) = self.prefill.pop_front() else { return };
        let last = !self.prefill.iter().any(|(u, _)| *u == uri);
        let began = std::time::Instant::now();
        let markdown = crate::analysis::probe::background(|| {
            crate::util::progress::because("hover computed ahead", || {
                with_doc(&self.docs, &uri, |analysis, _| handlers::command_markdown(analysis, &name))
            })
        });
        self.ahead += began.elapsed();
        let Some(markdown) = markdown else {
            // A request came first: asked again once the engine is idle.
            self.prefill.push_front((uri, name));
            return;
        };
        if let Some(markdown) = markdown {
            crate::util::lock(&self.hovers).insert((uri.clone(), name), markdown);
        }
        if last {
            self.store_hovers(&uri);
        }
    }

    /// `uri` analyzed for what it is now, where an answer edits its text. An edit still waiting in another open file
    /// its run reads counts as one of its own.
    fn fresh(&mut self, uri: &Uri) {
        let run = self.docs.get(uri).and_then(|d| d.analysis.clone());
        let reads = |d: &Uri| {
            let at = self.docs.get(d).map(|d| &d.path);
            run.as_ref().zip(at).is_some_and(|(run, at)| run.files.iter().any(|f| Path::new(&f.path) == at))
        };
        if self.dirty.iter().any(|d| d == uri || reads(d)) || self.docs.contains_key(uri) && run.is_none() {
            self.analyze(uri);
        }
    }

    /// [`Self::fresh`] for an answer that only shows. The page says when a text runs (`satex/analyze`), and asks again
    /// then: until it does, its questions are answered from the last run, as at a pause of one ([`Self::serving`]).
    fn shown(&mut self, uri: &Uri) {
        if self.inbox.is_some() || self.docs.get(uri).is_none_or(|d| d.analysis.is_none()) {
            self.fresh(uri);
        }
    }

    /// The run of `root` where every open file it read shows it, none edited since but as it holds for
    /// ([`Self::reuse`]): the texts it began with need not be those there are now.
    fn shows_all(&self, root: &Path) -> Option<Rc<Analysis>> {
        let run = self.runs.get(root).filter(|run| run.outside.is_some())?;
        let of = |d: &Doc| d.analysis.as_ref().is_some_and(|a| Rc::ptr_eq(a, &run.analysis));
        let mut read = self.docs.iter().filter(|(_, d)| run.reads.contains(&canonical(&d.path))).peekable();
        read.peek()?;
        read.all(|(uri, d)| of(d) && !self.dirty.contains(uri)).then(|| run.analysis.clone())
    }

    /// [`EngineMsg::CodeAction`]'s answer from the runs there are.
    fn fixes(&self, uri: &Uri, pos: Position) -> (std::sync::Arc<Vec<Json>>, Vec<Json>) {
        let fixes = self.actions.get(uri).map(Fixes::actions).unwrap_or_default();
        let path = path_of(&self.docs, uri);
        let docs = &self.docs;
        let typed = with_doc(docs, uri, |analysis, text| {
            snapshot::with_open(root_open(docs, analysis, &path), || {
                plugins::actions(analysis, text, &path, handlers::to_pos(text, pos))
            })
        });
        let typed = typed.into_iter().flatten().map(|a| serde_json::to_value(a).unwrap_or_default());
        (fixes, typed.collect())
    }

    /// `uri` to run next: the document last opened, edited or shown goes first.
    fn first(&mut self, uri: &Uri) {
        self.dirty.retain(|d| d != uri);
        self.dirty.push(uri.clone());
    }

    /// Analyzes every document edited since the last call, latest first ([`Self::first`]). One the project takes as
    /// given (a submodule's, another repository's, `project.frozen`) waits until a request asks for it.
    fn flush(&mut self) {
        self.flush_some(usize::MAX);
    }

    /// [`Self::flush`], at most `most` documents: the rest stays edited.
    fn flush_some(&mut self, most: usize) {
        // the browser's page says when files changed: asking its file system costs more than a run
        if self.unlooked || !cfg!(target_os = "emscripten") {
            self.look(false);
        }
        self.flushed = Some(std::time::Instant::now());
        let frozen = crate::linter::Frozen::new(&self.cfg.project, &self.folders);
        let mut dirty = std::mem::take(&mut self.dirty);
        self.cancelled = false;
        let mut ran = 0;
        while let Some(uri) = dirty.pop() {
            // after a stopped run the rest waits, in its order, behind the stopped one and the newer text
            if self.cancelled || ran == most {
                dirty.push(uri);
                dirty.retain(|d| !self.dirty.contains(d));
                dirty.append(&mut self.dirty);
                self.dirty = dirty;
                return;
            }
            if self.docs.get(&uri).is_some_and(|d| d.analysis.is_some() || !frozen.holds(&d.path)) {
                self.analyze(&uri);
                ran += 1;
            }
        }
    }

    /// Files outside the documents changed (a package bundle landed). A run stands where all it read and looked for is
    /// as it was; its rules look again, as a missing name may have its package now ([`Self::searches`]). The documents
    /// of every other run go again at the next [`Self::flush`], from the last checkpoint that stands.
    fn outside_changed(&mut self) {
        // the files an older run looked for in vain are not known
        self.past.clear();
        let ends: HashSet<PathBuf> =
            self.checkpoints.iter_mut().filter_map(|(root, c)| c.outside_changed().then(|| root.clone())).collect();
        self.runs.retain(|root, run| {
            let holds = |reads: &Vec<_>| reads.iter().all(crate::project::overlay::Read::holds);
            ends.contains(root) && run.outside.as_ref().is_some_and(holds)
        });
        for (uri, doc) in &self.docs {
            let Some(analysis) = doc.analysis.as_ref().filter(|_| !self.dirty.contains(uri)) else { continue };
            match self.runs.values().any(|run| Rc::ptr_eq(&run.analysis, analysis)) {
                true => {
                    self.searches.retain(|(path, _)| *path != doc.path);
                    self.searches.push((doc.path.clone(), analysis.clone()));
                }
                false => self.dirty.push(uri.clone()),
            }
        }
    }

    /// Analyzes `uri` at once if it has no [`Analysis`] yet, so the first request after `didOpen` need not wait out the
    /// debounce.
    fn ensure(&mut self, uri: &Uri) {
        if self.docs.get(uri).is_some_and(|d| d.analysis.is_some()) {
            return;
        }
        self.analyze(uri);
    }

    /// `run` becomes `root`'s run, the one it replaces the run of before ([`Engine::past`]). A run a budget stopped
    /// read only part of the document and answers no later text.
    fn keep_run(&mut self, root: PathBuf, run: Run) {
        match self.runs.insert(root.clone(), run) {
            Some(last) if !last.analysis.stopped() => _ = self.past.insert(root, last),
            _ => {}
        }
    }

    /// One message. A panic ends that message, not the server: it is reported, the asker gets an error (its reply
    /// channel is dropped), and the next message is served from the engine's state.
    fn step(&mut self, msg: EngineMsg) {
        if let Err(bug) = crate::util::guard::caught(|| self.serve(msg)) {
            eprintln!("{}", bug.message("serving a message"));
        }
    }

    fn serve(&mut self, msg: EngineMsg) {
        self.heard = Some(std::time::Instant::now());
        if let EngineMsg::Until(until, msg) = msg {
            if let Some(due) = due(until) {
                crate::util::progress::due(due, || self.serve(*msg));
            }
            return;
        }
        if let EngineMsg::CodeAction(uri, at, _)
        | EngineMsg::Highlight(uri, at, _)
        | EngineMsg::Completion(uri, at, ..)
        | EngineMsg::SignatureHelp(uri, at, _) = &msg
        {
            self.caret = Some((uri.clone(), at.line.saturating_add(1)));
        }
        if matches!(msg, EngineMsg::Open(..) | EngineMsg::Change(..)) {
            self.taken += 1;
        }
        match msg {
            EngineMsg::Shutdown | EngineMsg::Until(..) => {}
            EngineMsg::Files => self.unlooked = true,
            EngineMsg::Open(uri, path, text, version) => {
                handlers::VIEW.with_borrow_mut(|view| view.opened(&path, &uri));
                self.probes_left = (self.cfg.lsp.probe_names, Duration::from_millis(self.cfg.lsp.probe_ms));
                self.docs.insert(uri.clone(), Doc { text, version, path, analysis: None, analyzed: None, shift: None });
                self.send_unread(&uri);
                self.first(&uri);
            }
            EngineMsg::Change(uri, text, version) => {
                // The last analysis answers until the next replaces it, so a request never waits out a run.
                if let Some(doc) = self.docs.get_mut(&uri) {
                    self.edited.insert(uri.clone(), std::time::Instant::now());
                    // A document is its own root: one emptied, then written again, is no orphan, whichever way its
                    // findings come next (a run, or the last run reused for the edit).
                    if discovery::is_document(&text) {
                        self.orphans.remove(&canonical(&doc.path));
                    }
                    doc.text = text;
                    doc.version = version.unwrap_or(doc.version);
                    self.send_unread(&uri);
                    self.first(&uri);
                }
            }
            EngineMsg::Close(uri) => {
                // Findings show for open files only: no later run would take these back.
                if self.published.remove(&uri).is_some_and(|(_, last)| !last.diagnostics.is_empty()) {
                    self.send_diagnostics(vec![PublishDiagnosticsParams {
                        uri: uri.clone(),
                        diagnostics: Vec::new(),
                        version: None,
                    }]);
                }
                self.edited.remove(&uri);
                crate::util::lock(&self.hovers.offers).close(&uri);
                self.store_hovers(&uri);
                self.stores.remove(&uri);
                let closed = self.docs.remove(&uri).map(|d| d.path);
                // a file's root is the one an open document showed, not one closed since
                let docs = &self.docs;
                let roots: HashSet<PathBuf> =
                    (docs.values()).filter_map(|d| d.analysis.as_ref()).map(|a| canonical(a.main_path())).collect();
                self.owners.retain(|_, root| roots.contains(&canonical(root)));
                self.actions.remove(&uri);
                self.dirty.retain(|d| d != &uri);
                self.preambles.remove(&uri);
                self.preamble_texts.remove(&uri);
                self.prefill.retain(|(u, _)| u != &uri);
                crate::util::lock(&self.hovers).retain(|(u, _), _| u != &uri);
                // A closed buffer is read from disk again: discarded unsaved text changes what other documents' runs
                // read.
                if let Some(path) = closed {
                    let unsaved = crate::project::overlay::text(&path)
                        .is_some_and(|text| crate::util::read_to_string(&path).ok().as_deref() != Some(text.as_str()));
                    crate::project::overlay::remove(&path);
                    if unsaved {
                        self.runs.clear();
                        self.outside_changed();
                    }
                }
            }
            // Seconds of trials: requests are answered meanwhile, and a newer text ends it, which its edits
            // would miss. `again`: the asker asks once more.
            EngineMsg::Dialog(ask, reply) if ask.trials() => {
                self.ensure(ask.uri());
                let stale = self.newer_text();
                let done = crate::analysis::probe::abandonable(stale, || {
                    self.serving(|engine| {
                        answer(
                            &engine.docs,
                            &engine.hovers,
                            engine.blank.as_deref(),
                            EngineMsg::Dialog(ask, reply.clone()),
                        );
                    });
                });
                if done.is_none() {
                    let _ = reply.send(Ok(serde_json::json!({ "again": true })));
                }
            }
            msg @ (EngineMsg::Hover(..)
            | EngineMsg::Definition(..)
            | EngineMsg::References(..)
            | EngineMsg::SignatureHelp(..)
            | EngineMsg::Completion(..)
            | EngineMsg::Resolve(..)
            | EngineMsg::DocumentSymbol(..)
            | EngineMsg::Typeset(..)
            | EngineMsg::Typesetting(..)
            | EngineMsg::Written(..)
            | EngineMsg::Caches(..)
            | EngineMsg::Holds(..)
            | EngineMsg::Dialog(..)
            | EngineMsg::View(..)
            | EngineMsg::Colors(..)
            | EngineMsg::Inlays(..)
            | EngineMsg::Lenses(..)
            | EngineMsg::Links(..)
            | EngineMsg::Presentation(..)
            | EngineMsg::WorkspaceSymbol(..)) => {
                // Views and decorations never wait for a run: they had none before a first run either.
                if !matches!(
                    msg,
                    EngineMsg::Holds(..)
                        | EngineMsg::Typesetting(..)
                        | EngineMsg::View(..)
                        | EngineMsg::Colors(..)
                        | EngineMsg::Inlays(..)
                        | EngineMsg::Lenses(..)
                        | EngineMsg::Links(..)
                        | EngineMsg::Presentation(..)
                ) && let Some(uri) = msg.uri().or_else(|| self.docs.keys().next()).cloned()
                {
                    // A file a document read is asked of that document's run, not of one of its own.
                    let read =
                        matches!(msg, EngineMsg::Hover(..) | EngineMsg::Definition(..) | EngineMsg::References(..))
                            && readers(&self.docs, &uri).next().is_some();
                    if !read && !self.told(&msg) {
                        self.ensure(&uri);
                    }
                }
                answer(&self.docs, &self.hovers, self.blank.as_deref(), msg);
                // what the answer had no time for is worked out before the next one
                let left = |a: &&Rc<Analysis>| !crate::util::lock(&a.sandboxes.left).is_empty();
                let next = || self.docs.values().filter_map(|d| d.analysis.as_ref()).find(left).cloned();
                self.settle = self.settle.take().or_else(next);
            }
            EngineMsg::Highlight(uri, pos, reply) => {
                self.shown(&uri);
                let path = path_of(&self.docs, &uri);
                let result =
                    with_doc(&self.docs, &uri, |analysis, text| handlers::highlights(analysis, text, &path, pos));
                let _ = reply.send(result.flatten());
            }
            EngineMsg::PrepareRename(uri, pos, reply) => {
                self.fresh(&uri);
                let _ = reply.send(prepared(&self.docs, &uri, pos));
            }
            EngineMsg::Rename(uri, pos, new_name, reply) => {
                self.fresh(&uri);
                let path = path_of(&self.docs, &uri);
                let result = with_doc(&self.docs, &uri, |analysis, text| {
                    handlers::rename(analysis, text, &path, pos, &new_name)
                })
                .unwrap_or_else(|| Err("document is not open".to_string()));
                let _ = reply.send(result);
            }
            EngineMsg::CodeAction(uri, pos, reply) => {
                self.shown(&uri);
                let _ = reply.send(crate::util::progress::trial(|| self.fixes(&uri, pos)));
                if !self.searches.is_empty() {
                    while self.search() {}
                    let _ = reply.send(crate::util::progress::trial(|| self.fixes(&uri, pos)));
                }
            }
            EngineMsg::Style(code, choice, reply) => {
                let _ = reply.send(self.answer_style(code, choice));
            }
            EngineMsg::NewDocument(params, reply) => {
                let _ = reply.send(crate::lsp::templates::request(&params, &self.cfg.templates));
            }
            EngineMsg::ExecuteCommand(body, reply) => {
                // An open document's own analysis answers; another file is run.
                let file = body.get("file").and_then(Json::as_str).map(PathBuf::from);
                let open = self.docs.iter().find(|(_, d)| file.as_ref().is_none_or(|f| *f == d.path));
                let held = open.map(|(uri, _)| uri.clone()).and_then(|uri| {
                    self.shown(&uri);
                    with_doc(&self.docs, &uri, |a, text| request::answer_request(&body, a, text.body()))?
                });
                // A root no buffer shows: its run for the open buffers' texts, kept or resumed.
                let plain = body.get("config").is_none() && body.get("inject").is_none();
                let source = file
                    .as_deref()
                    .filter(|_| held.is_none() && plain)
                    .and_then(|f| crate::project::overlay::read_to_string(f).ok());
                let held = match (held, file.as_deref(), source) {
                    (None, Some(root), Some(source)) if discovery::is_document(&source) => {
                        // the edited buffers' runs first: the root's run for their texts is among them. The page's
                        // are due when it says ([`Self::shown`])
                        let key = canonical(root);
                        let held = self.runs.get(&key).filter(|_| self.inbox.is_none()).map(|r| r.analysis.clone());
                        let analysis = held.or_else(|| {
                            self.flush();
                            let kept = self.shows_all(&key).filter(|_| !self.cancelled);
                            kept.or_else(|| {
                                let (analysis, _) = self.run(root, &mut RunHooks::default());
                                (!self.cancelled).then_some(analysis)
                            })
                        });
                        analysis.and_then(|a| request::answer_request(&body, &a, &source))
                    }
                    (held, ..) => held,
                };
                // a trace of lines: from the root's last checkpoint before them
                let traced = || {
                    let checkpoints = self.checkpoints.get(&canonical(file.as_deref()?))?;
                    request::answer_traced(&body, checkpoints.cfg(), checkpoints)
                };
                let held = held.or_else(traced);
                let active = self.docs.values().next().map(|d| d.path.clone()).unwrap_or_else(|| self.root.clone());
                let result = held.map_or_else(
                    || {
                        let asked = file.as_deref().unwrap_or(&active);
                        let text = crate::project::overlay::peek(asked).unwrap_or_default();
                        let cfg = self.settings_of(asked, &text);
                        request::run_request_value(&body, cfg, Some(&active))
                    },
                    Ok,
                );
                let _ = reply.send(result);
            }
        }
    }
}

/// A `satex/query` about an open document, from its analysis: the last finished run's while another goes on. `None` if
/// no open document's analysis answers it.
#[cfg(target_os = "emscripten")]
fn held_query(docs: &HashMap<Uri, Doc>, body: &Json) -> Option<Vec<Json>> {
    let file = body.get("file").and_then(Json::as_str).map(PathBuf::from);
    let (uri, _) = docs.iter().find(|(_, d)| file.as_ref().is_none_or(|f| *f == d.path))?;
    with_doc(docs, uri, |a, text| request::answer_request(body, a, text.body()))?
}

/// Whether `msg` reads the run of a document that has none yet (the first one is under way): it waits for it, as it
/// does when asked while the engine is idle, not answering `null` or an empty list. A file another document read is
/// answered from that document's run. A completion never waits where the installation's names are known (`blank`):
/// they are in force in every document, and the list says that it is not all of them.
fn awaits_run(docs: &HashMap<Uri, Doc>, blank: bool, msg: &EngineMsg) -> bool {
    if let EngineMsg::Until(_, msg) = msg {
        return awaits_run(docs, blank, msg);
    }
    matches!(
        msg,
        EngineMsg::Hover(..)
            | EngineMsg::Definition(..)
            | EngineMsg::References(..)
            | EngineMsg::SignatureHelp(..)
            | EngineMsg::DocumentSymbol(..)
    ) | (matches!(msg, EngineMsg::Completion(..)) && !blank)
        && msg.uri().is_some_and(|uri| {
            docs.get(uri).is_some_and(|d| d.analysis.is_none()) && readers(docs, uri).next().is_none()
        })
}

/// What the `text` of `root`, a document no run has read, loads, and the names a completion offers for it
/// ([`names_offered`]). None where it loads nothing or these loads are `last`'s.
fn unread_names(
    blank: &Analysis,
    root: &Path,
    text: &str,
    last: Option<&Vec<String>>,
) -> Option<(Vec<String>, Vec<crate::queries::query::Record>)> {
    let path = root.to_string_lossy();
    let sources = crate::linter::fix::Sources::default();
    sources.open(&path, text);
    let listed = crate::linter::shared::unread(blank, &sources);
    if listed.is_empty() || last == Some(&listed) {
        return None;
    }
    Some((listed, names_offered(blank, Some((&*path, text)), true)))
}

/// The commands among `rows` ([`names_offered`]) that need no load, each with its arguments where they are known.
fn names_with_arguments(rows: &[crate::queries::query::Record]) -> Vec<offers::Name> {
    let free = rows.iter().filter(|r| r.get("load") != Some(&Json::Bool(true)) && !r.contains_key("class"));
    let field = |r: &crate::queries::query::Record, k: &str| r.get(k).and_then(Json::as_str).map(str::to_string);
    free.filter_map(|r| Some((field(r, "name")?.trim_start_matches('\\').to_string(), field(r, "args")))).collect()
}

/// The path of the open document `uri`, empty when it is not open.
fn path_of(docs: &HashMap<Uri, Doc>, uri: &Uri) -> String {
    docs.get(uri).map(|d| d.path.display().to_string()).unwrap_or_default()
}

/// When what an answer can do without ends ([`crate::util::progress::late`]) for an asker that waits until `until`: a
/// quarter of the time left, as others wait behind it. `None` once that is over.
fn due(until: std::time::Instant) -> Option<std::time::Instant> {
    let now = std::time::Instant::now();
    Some(now + until.checked_duration_since(now).filter(|left| !left.is_zero())? / 4)
}

/// [`EngineMsg::PrepareRename`]'s answer from the run there is.
fn prepared(docs: &HashMap<Uri, Doc>, uri: &Uri, pos: Position) -> Option<lsp_types::PrepareRenameResponse> {
    let path = path_of(docs, uri);
    with_doc(docs, uri, |analysis, text| handlers::prepare_rename(analysis, text, &path, pos)).flatten()
}

/// Answers `msg` from the analyses in `docs` if it only reads; any other message comes back.
fn answer(docs: &HashMap<Uri, Doc>, hovers: &Hovers, blank: Option<&Analysis>, msg: EngineMsg) -> Option<EngineMsg> {
    match msg {
        // an asker that has gone on hears nothing: what only reads is not made for it
        EngineMsg::Until(until, msg) => {
            let left = crate::util::progress::due(due(until)?, || answer(docs, hovers, blank, *msg));
            return left.map(|msg| EngineMsg::Until(until, Box::new(msg)));
        }
        // its key may lie with the place, so only of the text the run read
        EngineMsg::PrepareRename(uri, pos, reply)
            if docs.get(&uri).is_none_or(|d| d.analysis.is_some() && d.analyzed.as_ref() == Some(&d.text)) =>
        {
            let _ = reply.send(prepared(docs, &uri, pos));
        }
        EngineMsg::Hover(uri, pos, reply) => {
            let path = path_of(docs, &uri);
            let result = with_readers(docs, &uri, |analysis, text| {
                let at = handlers::to_pos(text, pos);
                // a directive's name is no control sequence: its card
                if directive::name_hover(text.line(at.line), at.col).is_some()
                    && let Some(card) = handlers::directive_card(analysis, text, &path, at)
                {
                    return Some(handlers::markdown_hover(card));
                }
                // the formula the cursor stands in, as the run set it, above the rest
                let formula = handlers::formula_hover(analysis, text, &path, at);
                // A control sequence's hover is kept for next time, and placed where asked.
                if let Some((name, true)) = handlers::word_at(text.line(at.line), at.col) {
                    let because = |f: &dyn Fn() -> Option<String>| crate::util::progress::because("hover", f);
                    let markdown = if handlers::set_anew(analysis, &name) {
                        because(&|| handlers::command_at(analysis, &name, &path, at))
                    } else {
                        let key = (uri.clone(), name.clone());
                        let kept = crate::util::lock(hovers).get(&key).cloned();
                        kept.unwrap_or_else(|| {
                            let markdown = because(&|| handlers::command_markdown(analysis, &name));
                            crate::util::lock(hovers).insert(key, markdown.clone());
                            markdown
                        })
                    };
                    // what a type plugin adds for the name's type (a length register's value in every unit)
                    let typed = plugins::command_hover(analysis, text, &path, at, &name);
                    let markdown = match (markdown, typed) {
                        (Some(m), Some(t)) => Some(format!("{m}\n\n{t}")),
                        (m, t) => m.or(t),
                    };
                    let link = with_link(dialogs::hover_link(analysis, text, &path, uri.as_str(), pos), formula);
                    let markdown = markdown.map(|m| handlers::placed(analysis, m, &name, &path, at));
                    return with_link(markdown, link).map(handlers::markdown_hover);
                }
                let link = with_link(dialogs::hover_link(analysis, text, &path, uri.as_str(), pos), formula);
                match (handlers::hover(analysis, text, &path, pos), link) {
                    (Some(mut h), Some(link)) => {
                        if let lsp_types::HoverContents::Markup(m) = &mut h.contents {
                            m.value = format!("{link}\n\n---\n\n{}", m.value);
                        }
                        Some(h)
                    }
                    (h, link) => h.or_else(|| link.map(handlers::markdown_hover)),
                }
            });
            let _ = reply.send(result.flatten());
        }
        EngineMsg::Definition(uri, pos, reply) => {
            let path = path_of(docs, &uri);
            let result = with_readers(docs, &uri, |analysis, text| handlers::definition(analysis, text, &path, pos));
            let _ = reply.send(result.flatten());
        }
        EngineMsg::References(uri, pos, decls, reply) => {
            let path = path_of(docs, &uri);
            let result =
                with_readers(docs, &uri, |analysis, text| handlers::references(analysis, text, &path, pos, decls));
            let _ = reply.send(result.flatten());
        }
        EngineMsg::SignatureHelp(uri, pos, reply) => {
            let result = crate::util::progress::because("signature help", || {
                with_doc(docs, &uri, |analysis, text| handlers::signature_help(analysis, text, pos))
            });
            let _ = reply.send(result.flatten());
        }
        EngineMsg::Completion(uri, pos, reply) => {
            let path = path_of(docs, &uri);
            let result = crate::util::progress::because("completion", || {
                with_doc_or(docs, blank, &uri, |analysis, text| {
                    match bib::completion(analysis, text, &path, handlers::to_pos(text, pos)) {
                        Some(items) => lsp_types::CompletionResponse::Array(items),
                        None => handlers::completion(analysis, text, &path, pos),
                    }
                })
            });
            // Each item says which document it came from, for its resolve.
            let mut result = result.unwrap_or(lsp_types::CompletionResponse::Array(Vec::new()));
            // from the installation's names alone (no run of this document yet): asked again with the next key
            if docs.get(&uri).is_some_and(|d| d.analysis.is_none()) {
                result = lsp_types::CompletionResponse::List(lsp_types::CompletionList {
                    is_incomplete: true,
                    items: match result {
                        lsp_types::CompletionResponse::Array(items) => items,
                        lsp_types::CompletionResponse::List(list) => list.items,
                    },
                });
            }
            let items = match &mut result {
                lsp_types::CompletionResponse::Array(items) => items,
                lsp_types::CompletionResponse::List(list) => &mut list.items,
            };
            for item in items.iter_mut() {
                let data = item.data.get_or_insert_with(|| serde_json::json!({}));
                if data.is_object() && data.get("uri").is_none() {
                    data["uri"] = serde_json::json!(uri.as_str());
                }
            }
            if !cfg!(target_os = "emscripten")
                && let Some(doc) = docs.get(&uri)
            {
                crate::util::lock(&hovers.offers).keep(&uri, &doc.text, pos, items);
            }
            let _ = reply.send(result);
        }
        EngineMsg::Resolve(mut item, reply) => {
            // A command's documentation is its hover, kept or made from the last analysis.
            let uri = item.data.as_ref().and_then(|d| d["uri"].as_str()).and_then(|u| u.parse::<Uri>().ok());
            let name = item.label.trim_start_matches('\\').to_string();
            // only a command's item has a command's documentation: the colour `.` is not the accent `\.`
            use lsp_types::CompletionItemKind as Kind;
            let command = matches!(item.kind, None | Some(Kind::FUNCTION | Kind::KEYWORD | Kind::MODULE));
            // a key's documentation is its key hover
            let field = |f: &str| item.data.as_ref().and_then(|d| d[f].as_str()).map(str::to_string);
            let keyed = field("owner").zip(field("key"));
            // An item whose arguments its list did not know (no `args`), asked as it is taken: `data.insert` is what
            // it writes, absent where nothing says.
            if item.data.as_ref().is_some_and(|d| d["fill"] == true) {
                let (package, kind) = (field("package"), item.kind);
                let loads = item.data.as_ref().is_some_and(|d| d["load"] == true);
                let (insert, load) = uri
                    .and_then(|uri| {
                        let (bare, path) = (item.label.trim_start_matches('\\'), path_of(docs, &uri));
                        with_doc_or(docs, blank, &uri, |analysis, text| {
                            crate::util::progress::because("the arguments of an offer", || {
                                let load = |p| plugins::ensure_package(analysis, text, &path, p, "").ok().flatten();
                                let load = package.as_deref().filter(|_| loads).and_then(load);
                                let sources = crate::linter::fix::Sources::default();
                                sources.open(&path, text.body());
                                let unread = crate::linter::shared::unread(analysis, &sources);
                                let insert = match kind {
                                    Some(Kind::MODULE) => {
                                        handlers::environment_insertion(analysis, bare, package.as_deref())
                                    }
                                    _ => handlers::insertion(analysis, bare, package.as_deref(), &unread),
                                };
                                (insert, load)
                            })
                        })
                    })
                    .unwrap_or_default();
                if let (Some(insert), Some(data)) = (insert, item.data.as_mut()) {
                    data["insert"] = serde_json::json!(insert);
                }
                // the package's load, where the text now has none
                item.additional_text_edits = load.map(|l| vec![l]);
                let _ = reply.send(*item);
                return None;
            }
            let markdown = uri.and_then(|uri| {
                if let Some((owner, key)) = &keyed {
                    return with_doc(docs, &uri, |analysis, _| {
                        let record = crate::queries::query::resolve_key(analysis, owner, key)?;
                        Some(handlers::key_markdown(analysis, owner, key.rsplit('/').next().unwrap_or(key), record))
                    });
                }
                if !command {
                    return None;
                }
                let key = (uri.clone(), name.clone());
                let kept = crate::util::lock(hovers).get(&key).cloned();
                kept.or_else(|| {
                    with_doc(docs, &uri, |analysis, _| {
                        crate::util::progress::because("completion docs", || {
                            handlers::command_markdown(analysis, &name)
                        })
                    })
                })
            });
            if let Some(Some(markdown)) = markdown {
                item.documentation = Some(lsp_types::Documentation::MarkupContent(lsp_types::MarkupContent {
                    kind: lsp_types::MarkupKind::Markdown,
                    value: markdown,
                }));
            }
            let _ = reply.send(*item);
        }
        EngineMsg::DocumentSymbol(uri, reply) => {
            let path = docs.get(&uri).map(|d| d.path.display().to_string());
            let result = match path {
                Some(path) => with_doc_moved(docs, &uri, |analysis, text| {
                    handlers::document_symbols(analysis, &path, text).map(lsp_types::DocumentSymbolResponse::Flat)
                })
                .flatten(),
                None => None,
            };
            let _ = reply.send(result);
        }
        EngineMsg::WorkspaceSymbol(query, reply) => {
            let result = docs
                .keys()
                .next()
                .cloned()
                .and_then(|u| with_doc(docs, &u, |analysis, _| handlers::workspace_symbols(analysis, &query)))
                .unwrap_or_default();
            let _ = reply.send(result);
        }
        EngineMsg::Typeset(uri, reply) => {
            let result = with_doc(docs, &uri, |analysis, _| handlers::typeset(analysis));
            let _ = reply.send(result.unwrap_or_default());
        }
        EngineMsg::Typesetting(uri, method, params, reply) => {
            let path = handlers::uri_to_path(&uri).map(|p| p.display().to_string()).unwrap_or_default();
            let out = with_doc(docs, &uri, |a, _| crate::plugins::typeset::answer(a, &method, &path, &params));
            let _ = reply.send(out.unwrap_or_default());
        }
        EngineMsg::Written(uri, reply) => {
            let or = format!("{}\n", crate::engine::tex::TEXT_OR);
            let files = |a: &Analysis| {
                let texts = |t: &String| t.split(or.as_str()).map(str::to_owned).collect::<Vec<_>>();
                a.written
                    .iter()
                    .map(|(name, text)| {
                        // each run's texts too: how the build got there
                        let runs: Vec<_> = (a.written_runs.iter())
                            .map(|run| run.iter().find(|(n, _)| n == name).and_then(|(_, t)| t.as_ref().map(texts)))
                            .collect();
                        serde_json::json!({"name": name, "texts": text.as_ref().map(texts), "runs": runs})
                    })
                    .collect()
            };
            let _ = reply.send(with_doc(docs, &uri, |analysis, _| files(analysis)).unwrap_or_default());
        }
        EngineMsg::Holds(uri, texts, reply) => {
            let _ = reply.send(Json::from(holds(docs, &uri, &texts)));
        }
        EngineMsg::Caches(uri, reply) => {
            // The run's size first, then what it reused: what the playground's timing pop-up shows.
            let report = |a: &Analysis| {
                let run = format!(
                    "run {} steps ({} loading), {} forks, {} peak paths, {} files, {} lines",
                    a.steps,
                    a.load_steps,
                    a.forks,
                    a.peak_paths,
                    a.files.len(),
                    a.lines
                );
                let files = a.timings.by_file();
                let total: f64 = files.iter().map(|(_, t, _)| t.as_secs_f64()).sum();
                let slow = files.into_iter().take(5).map(move |(id, t, _)| {
                    format!(
                        "slow {:.0} {:.0} {}",
                        t.as_secs_f64() * 1000.0,
                        100.0 * t.as_secs_f64() / total.max(1e-9),
                        a.file_name(id)
                    )
                });
                let limits = a.limits.iter().map(|l| format!("limit {} {} ({}×)", l.key, l.shown(), l.count));
                // the main file's tokens per line, and each lint rule's time (µs) and findings
                let heat = std::iter::once(format!("heat {}", a.file_name(a.main_file)))
                    .chain(a.timings.main_heat().map(|(line, n)| format!("line {line} {n}")));
                let rules =
                    a.timings.rules().into_iter().map(|(code, t, n)| format!("rule {code} {} {n}", t.as_micros()));
                std::iter::once(run)
                    .chain(slow)
                    .chain(limits)
                    .chain(heat)
                    .chain(rules)
                    .chain(a.cache_report())
                    .chain(plugins::incremental::counts())
                    .collect::<Vec<_>>()
            };
            let _ = reply.send(with_doc(docs, &uri, |analysis, _| report(analysis)).unwrap_or_default());
        }
        EngineMsg::Dialog(ask, reply) => {
            let uri = ask.uri().clone();
            let path = path_of(docs, &uri);
            let result = with_doc(docs, &uri, |analysis, text| {
                let answer = || match ask {
                    Ask::Actions(_, range) => {
                        Ok(Json::Array(dialogs::actions(analysis, text, &path, uri.as_str(), range)))
                    }
                    Ask::Open(_, pos) => Ok(dialogs::dialog(analysis, text, &path, pos).unwrap_or(Json::Null)),
                    Ask::Apply(_, p) if p["kind"] == "snapshot" => {
                        snapshot::apply(analysis, text, type_at::file_of(analysis, &path), &p)
                    }
                    Ask::Apply(_, p) if p["kind"] == "columns" => Ok(dialogs::widths(analysis, text, &path)),
                    Ask::Apply(_, p) => {
                        let range = serde_json::from_value(p["range"].clone()).map_err(|e| e.to_string())?;
                        let kind = p["kind"].as_str().unwrap_or_default();
                        dialogs::apply(
                            analysis,
                            text,
                            type_at::file_of(analysis, &path),
                            kind,
                            range,
                            &p["state"],
                            p["op"].as_str(),
                        )
                    }
                };
                crate::util::progress::trial(|| snapshot::with_open(root_open(docs, analysis, &path), answer))
            });
            let _ = reply.send(result.unwrap_or(Ok(Json::Null)));
        }
        EngineMsg::Colors(uri, reply) => {
            let path = path_of(docs, &uri);
            let result = with_doc_moved(docs, &uri, |analysis, text| plugins::colors(analysis, text, &path));
            let _ = reply.send(result.unwrap_or_default());
        }
        EngineMsg::Inlays(uri, reply) => {
            let path = path_of(docs, &uri);
            let result = with_doc_moved(docs, &uri, |analysis, text| plugins::inlays(analysis, text, &path));
            let _ = reply.send(result.unwrap_or_default());
        }
        EngineMsg::Lenses(uri, reply) => {
            let path = path_of(docs, &uri);
            let result = with_doc_moved(docs, &uri, |analysis, text| plugins::lenses(analysis, text, &path));
            let _ = reply.send(result.unwrap_or_default());
        }
        EngineMsg::Presentation(uri, range, color, reply) => {
            let path = path_of(docs, &uri);
            let result = with_doc(docs, &uri, |analysis, text| {
                plugins::color_presentations(analysis, text, &path, range, color)
            });
            let _ = reply.send(result.unwrap_or_default());
        }
        EngineMsg::View(uri, pos, plugin, reply) => {
            let path = path_of(docs, &uri);
            let result = with_doc(docs, &uri, |analysis, text| match (pos, plugin) {
                (None, Some(name)) => plugins::manager(analysis, text, &path, &name).into_iter().collect(),
                (pos, _) => plugins::views(analysis, text, &path, handlers::to_pos(text, pos.unwrap_or_default())),
            });
            let _ = reply.send(result.unwrap_or_default());
        }
        EngineMsg::Links(uri, reply) => {
            let path = path_of(docs, &uri);
            let result = with_doc(docs, &uri, |analysis, text| handlers::document_links(analysis, text, &path));
            let _ = reply.send(result.unwrap_or_default());
        }
        msg => return Some(msg),
    }
    None
}

/// A hover's text with the dialog's link first.
fn with_link(markdown: Option<String>, link: Option<String>) -> Option<String> {
    match (markdown, link) {
        (Some(m), Some(l)) => Some(format!("{l}\n\n---\n\n{m}")),
        (m, l) => m.or(l),
    }
}

fn engine_loop(rx: Receiver<EngineMsg>, mut engine: Engine, debounce: Duration) {
    loop {
        if engine.unlooked && rx.is_empty() {
            engine.look(true);
        }
        let deferred = engine.deferred.borrow_mut().pop_front();
        let received = if let Some(msg) = deferred {
            Ok(msg)
        } else if !engine.dirty.is_empty() {
            // Only the rest of the window since the last run: typing after a pause runs at once.
            rx.recv_timeout(debounce.saturating_sub(engine.flushed.map_or(debounce, |t| t.elapsed())))
        } else if engine.caret.is_some() || engine.settle.is_some() || !engine.searches.is_empty() {
            // Idle: the caret's checkpoints, as the next key may come soon, then the last run's data for requests, then
            // the packages of missing names, unless a message waits. Each stops for the next message; the first key may come soon.
            crate::analysis::probe::WANTED.store(false, std::sync::atomic::Ordering::Relaxed);
            match rx.try_recv() {
                Ok(msg) => Ok(msg),
                Err(TryRecvError::Empty) => {
                    let every = Duration::from_millis(engine.cfg.lsp.files_check_ms);
                    if !every.is_zero() && engine.looked.elapsed() >= every {
                        engine.look(true);
                    }
                    match (engine.caret.is_some(), engine.settle.is_some()) {
                        (true, _) => engine.place_ahead(),
                        (_, true) => engine.settle(),
                        _ => _ = engine.search(),
                    }
                    if engine.prefill.is_empty() {
                        crate::util::progress::idle();
                    }
                    continue;
                }
                Err(TryRecvError::Disconnected) => Err(RecvTimeoutError::Disconnected),
            }
        } else if let Some(rest) = engine.prefill_waits() {
            // Typing or asking: a hover computed ahead would hold the next request.
            match rx.recv_timeout(rest) {
                Err(RecvTimeoutError::Timeout) => continue,
                other => other,
            }
        } else if !engine.prefill.is_empty() {
            // Idle: one more hover, unless a message waits.
            crate::analysis::probe::WANTED.store(false, std::sync::atomic::Ordering::Relaxed);
            match rx.try_recv() {
                Ok(msg) => Ok(msg),
                Err(TryRecvError::Empty) => {
                    engine.prefill_one();
                    if engine.prefill.is_empty() {
                        crate::util::progress::idle();
                    }
                    continue;
                }
                Err(TryRecvError::Disconnected) => Err(RecvTimeoutError::Disconnected),
            }
        } else {
            let wait = match (engine.docs.is_empty(), engine.cfg.lsp.files_check_ms) {
                (true, _) | (_, 0) => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                (false, ms) => rx.recv_timeout(Duration::from_millis(ms)),
            };
            if matches!(wait, Err(RecvTimeoutError::Timeout)) {
                engine.look(true);
                continue;
            }
            wait
        };
        match received {
            Ok(EngineMsg::Shutdown) | Err(RecvTimeoutError::Disconnected) => return,
            Ok(msg) => engine.step(msg),
            Err(RecvTimeoutError::Timeout) => engine.flush(),
        }
        engine.rest();
    }
}

/// How many rules the `-vv` note after a run names, slowest first.
const SLOW_RULES: usize = 8;

/// [`Engine::notify_now`] through `outbox`.
fn notify_to(outbox: &Sender<Notification>, note: Notification) {
    #[cfg(target_os = "emscripten")]
    {
        let _ = outbox;
        wasm::notify(&note);
    }
    #[cfg(not(target_os = "emscripten"))]
    let _ = outbox.send(note);
}

/// The version of the open document at `uri` among `versions`.
fn version_of(versions: &[(PathBuf, i32)], uri: &Uri) -> Option<i32> {
    let path = handlers::uri_to_path(uri)?;
    versions.iter().find(|(p, _)| crate::project::paths::same_file(p, &path)).map(|(_, v)| *v)
}

fn unsilenced(
    silenced: &[String],
    mut records: Vec<crate::queries::query::Record>,
) -> Vec<crate::queries::query::Record> {
    records.retain(|r| !silenced.iter().any(|c| r.get("code").and_then(Json::as_str) == Some(c)));
    records
}

/// The source of findings a budget-stopped run stands behind: they may still change.
const UNFINISHED: &str = "satex · unfinished run";

/// What a budget-stopped run publishes: its findings and those `last` showed, which the unread part may still hold.
/// Only a whole run replaces them.
fn keep_unfinished(new: &mut PublishDiagnosticsParams, last: Option<&PublishDiagnosticsParams>) {
    let same = |a: &lsp_types::Diagnostic, b: &lsp_types::Diagnostic| {
        (a.range, &a.code, &a.message) == (b.range, &b.code, &b.message)
    };
    let kept: Vec<_> = (last.iter().flat_map(|l| &l.diagnostics))
        .filter(|old| !new.diagnostics.iter().any(|d| same(d, old)))
        .cloned()
        .collect();
    new.diagnostics.extend(kept);
    new.diagnostics.iter_mut().for_each(|d| d.source = Some(UNFINISHED.into()));
}

/// The lint fixes of a file, built when first asked for: a key replaces most before any request.
struct Fixes {
    uri: Uri,
    /// The findings and their diagnostics as first published, and the texts they stand in.
    found: Vec<(crate::queries::query::Record, Json)>,
    render: Rc<published::Published<'static>>,
    /// Where edits since moved them ([`plugins::incremental`]).
    shifts: Vec<plugins::incremental::Shift>,
    built: std::cell::OnceCell<std::sync::Arc<Vec<Json>>>,
    /// What the run read a character as: its columns count those.
    encoding: crate::text::Encoding,
}

impl Fixes {
    fn shift(&mut self, by: plugins::incremental::Shift) {
        self.shifts.push(by);
        self.built = Default::default();
    }

    /// The `CodeAction`s, unfiltered.
    fn actions(&self) -> std::sync::Arc<Vec<Json>> {
        let build = || {
            let mut out = self.render.actions(self.found.iter().map(|(r, d)| (r, d)));
            out.extend(ignore_actions(&self.uri, self.found.iter().map(|(_, d)| d)));
            self.shifts.iter().for_each(|by| out.iter_mut().for_each(|a| by.apply(a)));
            out.into()
        };
        self.built.get_or_init(|| crate::engine::source::with(self.encoding, build)).clone()
    }
}

/// The diagnostics of `analysis` in the shown files, with an empty list for `own` and each open file it reads that has
/// none, clearing what an earlier run found there. Keeps what makes their quick fixes for `textDocument/codeAction`.
fn publish(
    fixes: &mut HashMap<Uri, Fixes>,
    analysis: &Analysis,
    records: Vec<crate::queries::query::Record>,
    own: &Path,
    open: &[&Path],
) -> Vec<PublishDiagnosticsParams> {
    let names = analysis.file_names();
    let read = |p: &&Path| names.iter().any(|f| crate::project::paths::same_file(Path::new(f), p));
    let render = Rc::new(published::Published::under(&handlers::uri_text));
    // Findings of the file worked on and of the other open files it reads. The rest of the run is context.
    let mut shown: Vec<(String, Vec<_>)> = Vec::new();
    for path in std::iter::once(own).chain(open.iter().copied().filter(read)) {
        let uri = render.uri(&path.display().to_string());
        if !shown.iter().any(|(u, _)| *u == uri) {
            shown.push((uri, Vec::new()));
        }
    }
    for record in records {
        let Some(uri) = record.get("path").and_then(Json::as_str).map(|p| render.uri(p)) else { continue };
        if let Some((_, found)) = shown.iter_mut().find(|(u, _)| *u == uri) {
            let diagnostic = render.diagnostic(&record);
            found.push((record, diagnostic));
        }
    }
    let mut published = Vec::new();
    for (uri, found) in shown {
        let Ok(uri) = uri.parse::<Uri>() else { continue };
        use serde::Deserialize;
        let diagnostics = found.iter().filter_map(|(_, d)| lsp_types::Diagnostic::deserialize(d).ok()).collect();
        let (render, encoding) = (render.clone(), crate::engine::source::encoding());
        let (shifts, built) = Default::default();
        fixes.insert(uri.clone(), Fixes { uri: uri.clone(), found, render, shifts, built, encoding });
        published.push(PublishDiagnosticsParams { uri, diagnostics, version: None });
    }
    published
}

/// The root's open buffer when `path` is another file of its run (an `\\input` one), by the run's path: a write's root
/// loads read it ([`snapshot::with_open`]), not the disk's older text.
fn root_open(docs: &HashMap<Uri, Doc>, analysis: &Analysis, path: &str) -> Vec<(String, String)> {
    let Some(begin) = crate::linter::shared::document_start(analysis) else { return Vec::new() };
    let root = analysis.file_name(begin.file);
    if Path::new(root) == Path::new(path) {
        return Vec::new();
    }
    docs.values().filter(|d| d.path == Path::new(root)).take(1).map(|d| (root.to_string(), d.text.clone())).collect()
}

/// Runs `f` against `uri`'s [`Analysis`] and a [`Text`] of its current
/// buffer, or `None` when the document is not open or has no analysis yet.
fn with_doc<T>(docs: &HashMap<Uri, Doc>, uri: &Uri, f: impl FnOnce(&Analysis, &Text) -> T) -> Option<T> {
    with_doc_or(docs, None, uri, f)
}

/// [`with_doc`] for a result of the whole document: made from the text the run read
/// and moved as the edits since moved it ([`Doc::shift`]).
fn with_doc_moved<T: serde::Serialize + serde::de::DeserializeOwned>(
    docs: &HashMap<Uri, Doc>,
    uri: &Uri,
    f: impl FnOnce(&Analysis, &Text) -> T,
) -> Option<T> {
    let doc = docs.get(uri)?;
    let (Some(shift), Some(analyzed)) = (doc.shift, &doc.analyzed) else { return with_doc(docs, uri, f) };
    let analysis = doc.analysis.as_deref()?;
    let text = read(analyzed);
    let out = crate::engine::source::with(analysis.plugins.engine.encoding(), || f(analysis, &text));
    let mut value = serde_json::to_value(out).ok()?;
    shift.apply(&mut value);
    serde_json::from_value(value).ok()
}

/// [`with_doc`], else the runs of the other documents that read the file: a package or the
/// kernel opened by a jump to a definition means what the document's run made of it, not what
/// a run of its own as a document makes.
fn with_readers<T>(
    docs: &HashMap<Uri, Doc>,
    uri: &Uri,
    f: impl Fn(&Analysis, &Text) -> Option<T>,
) -> Option<Option<T>> {
    if let Some(found) = with_doc(docs, uri, &f).flatten() {
        return Some(Some(found));
    }
    let text = read(&docs.get(uri)?.text);
    let found =
        readers(docs, uri).find_map(|a| crate::engine::source::with(a.plugins.engine.encoding(), || f(a, &text)));
    Some(found)
}

/// The runs of the other documents that read the file open as `uri`.
fn readers<'a>(docs: &'a HashMap<Uri, Doc>, uri: &'a Uri) -> impl Iterator<Item = &'a Analysis> {
    let key = docs.get(uri).map(|d| canonical(&d.path));
    let read = move |a: &&Analysis| {
        // the name first: a canonical path only where it may match
        key.as_ref().is_some_and(|key| {
            a.files
                .iter()
                .any(|f| Path::new(&f.path).file_name() == key.file_name() && canonical(Path::new(&f.path)) == *key)
        })
    };
    docs.iter().filter(move |(u, _)| *u != uri).filter_map(|(_, d)| d.analysis.as_deref()).filter(read)
}

/// [`with_doc`], with `blank` standing in for a document not analyzed yet.
fn with_doc_or<T>(
    docs: &HashMap<Uri, Doc>,
    blank: Option<&Analysis>,
    uri: &Uri,
    f: impl FnOnce(&Analysis, &Text) -> T,
) -> Option<T> {
    let doc = docs.get(uri)?;
    let analysis = doc.analysis.as_deref().or(blank)?;
    let text = read(&doc.text);
    // Columns count what this document's engine reads, not what was analyzed last on this thread
    // (`crate::engine::source`).
    Some(crate::engine::source::with(analysis.plugins.engine.encoding(), || f(analysis, &text)))
}

/// What `old` probed of names the package code defines, carried into `new` (same preamble and loads). Such a name means
/// at the preamble's end and at the start what it meant there. Probes at the end, and of names the document defines,
/// stay as `new` has them.
fn carry_probes(old: &Analysis, new: &Analysis) {
    let loads = |a: &Analysis| a.facts.loads.iter().map(|l| l.name.clone()).collect::<Vec<_>>();
    if loads(old) != loads(new) {
        return;
    }
    let own: HashSet<&str> =
        new.facts.defs.iter().filter(|d| d.package.is_none()).map(|d| new.interner.name(d.name)).collect();
    let Some(standing) = crate::analysis::probe::Standing::between(old, new) else { return };
    let (from, mut to) = (crate::util::lock(&old.probes), crate::util::lock(&new.probes));
    for (&(sym, at), probed) in from.iter() {
        let name = old.interner.name(sym);
        if crate::analysis::probe::EARLIER.contains(&at)
            && !own.contains(name)
            && standing.holds(probed)
            && let Some(sym) = new.interner.lookup(name)
        {
            to.entry((sym, at)).or_insert_with(|| probed.clone());
        }
    }
}

/// `path` with symlinks resolved, where it exists: the key of a file.
fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}
