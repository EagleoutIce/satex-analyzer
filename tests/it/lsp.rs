//! Drives `satex lsp` over real stdio pipes with hand-framed JSON-RPC, as an editor does: `initialize`, `didOpen`,
//! then a request per feature. The document skips the kernel (`load.format: false`, as `tests/it/engine.rs`) so runs
//! take milliseconds, not a `latex.ltx` load.

use satex::analysis::facts::Code;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{Value, json};

mod session;

// Without a format the catcodes are INITEX's (tex.web § 232); prepended with
// no newline so line/column positions below stay on their original lines.
const FIXTURE: &str = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\catcode`\\^=7 \\def\\greet#1{Hello, #1!}\n\\greet{world}\n\\def\\unused{\\greet{x}}\n\\let\\alias\\greet\n";

/// The longest a test waits for one message: a server that stops answering
/// fails its test instead of hanging the suite.
const SILENCE: Duration = Duration::from_secs(600);

pub(crate) struct Server {
    child: Child,
    stdin: Option<ChildStdin>,
    /// The framed messages, read on a thread; `None` once stdout closed.
    messages: mpsc::Receiver<Option<Value>>,
    /// Everything the server says on stderr, drained on a thread so a full pipe never blocks it.
    stderr: Option<std::thread::JoinHandle<String>>,
    next_id: i64,
    /// Responses that came before they were waited for: a server answers in any order.
    early: std::collections::HashMap<i64, Value>,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// One framed message from `stdout`, `None` at its end.
fn read_message(stdout: &mut impl BufRead) -> Option<Value> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if stdout.read_line(&mut line).ok()? == 0 {
            return None;
        }
        if line == "\r\n" {
            break;
        }
        if let Some(rest) = line.strip_prefix("Content-Length:") {
            length = rest.trim().parse::<usize>().ok();
        }
    }
    let mut body = vec![0u8; length.expect("a Content-Length header")];
    stdout.read_exact(&mut body).ok()?;
    Some(serde_json::from_slice(&body).expect("valid JSON-RPC"))
}

impl Server {
    fn start(cache: &std::path::Path) -> Server {
        Server::start_in(cache, std::path::Path::new(env!("CARGO_MANIFEST_DIR")))
    }

    fn start_in(cache: &std::path::Path, cwd: &std::path::Path) -> Server {
        Server::start_with(
            cache,
            cwd,
            &[
                "--no-packages",
                "--no-classes",
                "--set",
                "load.format=false",
                "--set",
                "texmf.kpsewhich=false",
                "--set",
                "limits.seconds=0",
            ],
        )
    }

    /// Like [`Server::start_in`], with the caller's flags instead of the defaults
    /// `--no-packages --no-classes --set load.format=false --set texmf.kpsewhich=false`.
    /// `\usepackage`/`\documentclass` goto-definition needs the real kernel and search.
    fn start_with(cache: &std::path::Path, cwd: &std::path::Path, args: &[&str]) -> Server {
        let mut command = crate::support::satex();
        // what a list holds is asked here, not how soon: a loaded machine would get the short one (`lsp.answer_ms`)
        command.args(["lsp", "--set", "lsp.answer_ms=0"]).args(args).current_dir(cwd).env("SATEX_CACHE", cache);
        Server::spawn(command)
    }

    /// `satex lsp` as `command` says, on pipes.
    pub(crate) fn spawn(mut command: std::process::Command) -> Server {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("satex lsp starts");
        let stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let (send, messages) = mpsc::channel();
        std::thread::spawn(move || {
            loop {
                let msg = read_message(&mut stdout);
                let end = msg.is_none();
                if send.send(msg).is_err() || end {
                    break;
                }
            }
        });
        let mut pipe = child.stderr.take().unwrap();
        let stderr = Some(std::thread::spawn(move || {
            let mut text = String::new();
            let _ = pipe.read_to_string(&mut text);
            text
        }));
        Server { child, stdin: Some(stdin), messages, stderr, next_id: 1, early: Default::default() }
    }

    /// What the server said on stderr, once it has exited.
    fn said(&mut self) -> String {
        self.stderr.take().map(|t| t.join().unwrap()).unwrap_or_default()
    }

    pub(crate) fn write(&mut self, value: &Value) {
        let body = serde_json::to_vec(value).unwrap();
        let stdin = self.stdin.as_mut().expect("stdin is open");
        write!(stdin, "Content-Length: {}\r\n\r\n", body.len()).unwrap();
        stdin.write_all(&body).unwrap();
        stdin.flush().unwrap();
    }

    pub(crate) fn notify(&mut self, method: &str, params: Value) {
        self.write(&json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    pub(crate) fn request(&mut self, method: &str, params: Value) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        self.write(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        id
    }

    /// The next framed JSON-RPC message, whichever it is; the caller knows
    /// from context whether to expect a response or a notification.
    fn read(&mut self) -> Value {
        match self.messages.recv_timeout(SILENCE) {
            Ok(Some(msg)) => msg,
            Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                let _ = self.child.kill();
                panic!("satex lsp closed stdout: {}", self.said())
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let _ = self.child.kill();
                panic!("satex lsp sent nothing for {SILENCE:?}: {}", self.said())
            }
        }
    }

    /// Reads messages until one matches `id`, the way a client ignores
    /// notifications interleaved with the response it is waiting for.
    pub(crate) fn response(&mut self, id: i64) -> Value {
        if let Some(msg) = self.early.remove(&id) {
            return msg;
        }
        loop {
            let msg = self.read();
            if msg.get("id").and_then(Value::as_i64) == Some(id) {
                return msg;
            }
            self.keep_early(msg);
        }
    }

    fn keep_early(&mut self, msg: Value) {
        if let (Some(id), None) = (msg.get("id").and_then(Value::as_i64), msg.get("method")) {
            self.early.insert(id, msg);
        }
    }

    /// Reads messages until one is the named notification.
    pub(crate) fn notification(&mut self, method: &str) -> Value {
        loop {
            let msg = self.read();
            if msg.get("method").and_then(Value::as_str) == Some(method) {
                return msg;
            }
            self.keep_early(msg);
        }
    }

    /// The next diagnostics a run published: an early set comes first on a file's first open
    /// and is passed over ([`provisional`]).
    fn published(&mut self) -> Value {
        loop {
            let msg = self.notification("textDocument/publishDiagnostics");
            if !provisional(&msg) {
                return msg;
            }
        }
    }

    /// Shuts the server down and returns what it said on stderr.
    pub(crate) fn shutdown(mut self) -> String {
        let id = self.request("shutdown", Value::Null);
        let resp = self.response(id);
        assert!(resp.get("error").is_none(), "shutdown failed: {resp:?}");
        self.notify("exit", Value::Null);
        drop(self.stdin.take());
        if crate::support::poll(Duration::from_secs(5), || self.child.try_wait().expect("satex lsp runs").is_some()) {
            return self.said();
        }
        let _ = self.child.kill();
        panic!("satex lsp did not exit after `exit`");
    }
}

/// Whether a `publishDiagnostics` is the early set of a first open: every finding provisional.
fn provisional(msg: &Value) -> bool {
    let all = msg["params"]["diagnostics"].as_array().cloned().unwrap_or_default();
    !all.is_empty() && all.iter().all(|d| d["data"]["provisional"] == true)
}

fn fixture_uri(path: &std::path::Path) -> String {
    satex::project::paths::file_url(path)
}

#[test]
fn stdio_session_drives_the_feature_set() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("greet.tex");
    std::fs::write(&file, FIXTURE).unwrap();
    let uri = fixture_uri(&file);

    let mut server = Server::start(&dir);

    let init_id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    let init = server.response(init_id);
    let capabilities = &init["result"]["capabilities"];
    assert_eq!(capabilities["hoverProvider"], json!(true));
    assert_eq!(capabilities["completionProvider"]["triggerCharacters"], json!(["\\", "{", "[", ",", "="]));
    server.notify("initialized", json!({}));

    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": FIXTURE } }),
    );

    // `didOpen` always analyzes and publishes, even with nothing to report,
    // so a fixed diagnostic is cleared instead of lingering (see `analyze`).
    let published = server.published();
    assert_eq!(published["params"]["uri"], json!(uri));

    // Hover over `\greet` on line 2 (`\greet{world}`, 0-based line 1).
    let hover_id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 3 } }),
    );
    let hover = server.response(hover_id);
    let text = hover["result"]["contents"]["value"].as_str().unwrap_or_default();
    assert!(text.contains("greet"), "hover did not mention `\\greet`: {text}");
    assert!(text.contains("greet.tex"), "hover did not point at its definition site: {text}");
    assert!(text.contains("`\\greet{⟨arg1⟩}`") && !text.contains("signature"), "hover shows no usage line: {text}");

    // Completion right after the leading `\` of `\greet` offers it back.
    let completion_id = server.request(
        "textDocument/completion",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 1 } }),
    );
    let completion = server.response(completion_id);
    let items = completion_items(&completion["result"]);
    assert!(items.iter().any(|item| item["label"] == json!("greet")), "completion did not offer `greet`: {items:?}");

    let definition_id = server.request(
        "textDocument/definition",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 3 } }),
    );
    let definition = server.response(definition_id);
    let definition = definition["result"].as_array().cloned().unwrap_or_default();
    assert!(
        definition.iter().any(|l| l["uri"].as_str().is_some_and(|u| u.ends_with("greet.tex"))),
        "definition did not point at greet.tex: {definition:?}"
    );

    let references_id = server.request(
        "textDocument/references",
        json!({
            "textDocument": { "uri": uri },
            "position": { "line": 1, "character": 3 },
            "context": { "includeDeclaration": true }
        }),
    );
    let references = server.response(references_id);
    assert!(
        references["result"].as_array().is_some_and(|r| !r.is_empty()),
        "references found no use of `\\greet`: {references:?}"
    );

    let highlight_id = server.request(
        "textDocument/documentHighlight",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 3 } }),
    );
    let highlight = server.response(highlight_id);
    assert!(
        highlight["result"].as_array().is_some_and(|h| h.len() >= 2),
        "highlight missed the definition or the use: {highlight:?}"
    );

    let rename_id = server.request(
        "textDocument/rename",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 3 }, "newName": "hello" }),
    );
    let rename = server.response(rename_id);
    let edits = rename["result"]["changes"][uri.as_str()].as_array().cloned().unwrap_or_default();
    assert!(
        edits.len() >= 3 && edits.iter().all(|e| e["newText"] == json!("hello")),
        "rename did not edit both sites: {rename:?}"
    );
    assert!(
        edits.iter().any(|e| e["range"]["start"]["line"] == json!(2)),
        "rename missed the use in an unexpanded body: {rename:?}"
    );
    assert!(
        edits.iter().any(|e| e["range"]["start"]["line"] == json!(3) && e["range"]["start"]["character"] == json!(11)),
        "rename missed the name `\\let` copies: {rename:?}"
    );

    // `\hello` is free, `\alias` is not: renaming onto a name the document
    // already holds would change what it means.
    let clash_id = server.request(
        "textDocument/rename",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 3 }, "newName": "alias" }),
    );
    let clash = server.response(clash_id);
    assert!(clash["error"]["message"].as_str().is_some_and(|m| m.contains("already defined")), "{clash:?}");
    assert!(
        edits
            .iter()
            .any(|e| e["range"]
                == json!({ "start": { "line": 1, "character": 1 }, "end": { "line": 1, "character": 6 } })),
        "rename range missed the use of `\\greet`: {edits:?}"
    );

    let workspace_id = server.request("workspace/symbol", json!({ "query": "gre" }));
    let workspace = server.response(workspace_id);
    assert!(
        workspace["result"].as_array().is_some_and(|s| s.iter().any(|s| s["name"] == json!("\\greet"))),
        "workspace/symbol did not find `\\greet`: {workspace:?}"
    );

    let symbols_id = server.request("textDocument/documentSymbol", json!({ "textDocument": { "uri": uri } }));
    let symbols = server.response(symbols_id);
    let symbols = symbols["result"].as_array().cloned().unwrap_or_default();
    assert!(
        symbols.iter().any(|s| s["name"] == json!("\\greet")),
        "documentSymbol did not list `\\greet`: {symbols:?}"
    );

    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Opens `text` as `name` in a fresh directory whose file on disk says
/// something else, the way the playground's buffers differ from its files.
fn open_unsaved(tag: &str, text: &str) -> (Server, String, Value, std::path::PathBuf) {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.tex");
    std::fs::write(&file, "% the saved text differs\n").unwrap();
    let uri = fixture_uri(&file);
    let mut server = Server::start(&dir);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
    );
    let published = server.published();
    (server, uri, published, dir)
}

/// Another repository's file is judged by the folders the client opened, not by the server's start
/// directory, so a document in a workspace's second folder keeps its findings. Bug pinned: the server sent
/// nothing for such a document.
#[test]
fn a_document_of_another_repository_has_its_findings() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-repository-{}", std::process::id()));
    let (first, second) = (dir.join("first"), dir.join("second"));
    for d in [&first, &second] {
        std::fs::create_dir_all(d.join(".git")).unwrap();
    }
    let file = second.join("main.tex");
    std::fs::write(&file, FIXTURE).unwrap();
    let folder = |d: &std::path::Path| json!({ "uri": fixture_uri(d), "name": "folder" });
    for folders in [json!(null), json!([folder(&first), folder(&second)])] {
        let mut server = Server::start_in(&dir, &first);
        let params = json!({ "processId": null, "rootUri": null, "workspaceFolders": folders, "capabilities": {} });
        let id = server.request("initialize", params);
        server.response(id);
        server.notify("initialized", json!({}));
        server.notify(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": fixture_uri(&file), "languageId": "tex", "version": 1, "text": FIXTURE } }),
        );
        let published = server.published();
        assert!(published["params"]["diagnostics"].as_array().is_some_and(|d| !d.is_empty()), "{published:?}");
        server.shutdown();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The findings of the buffer are `satex lint`'s, info ones included,
/// though the file on disk differs.
#[test]
fn unsaved_buffer_reports_unused_definition_as_info() {
    let (server, _, published, dir) = open_unsaved("unused", FIXTURE);
    let diagnostics = published["params"]["diagnostics"].as_array().cloned().unwrap_or_default();
    let unused = diagnostics.iter().find(|d| d["data"]["rule"] == "unused-definition");
    assert!(
        unused.is_some_and(|d| d["severity"] == 3 && d["message"].as_str().unwrap().contains("\\unused")),
        "{published:?}"
    );
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Hover shows a primitive's syntax only where the name still means it.
#[test]
fn hover_shows_primitive_syntax_only_while_it_is_the_primitive() {
    let text = format!("{FIXTURE}\\let\\def\\relax\n\\def\n");
    let (mut server, uri, _, dir) = open_unsaved("prim", &text);
    let mut hover = |line: u32, character: u32| {
        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } }),
        );
        server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string()
    };
    let first = FIXTURE.find("\\def").unwrap() as u32 + 2;
    let before = hover(0, first);
    assert!(
        before.contains("\\def⟨control sequence⟩⟨parameter text⟩{⟨replacement text⟩}")
            && before.contains("TeX primitive"),
        "{before}"
    );
    let after = hover(5, 2);
    assert!(!after.contains("⟨control sequence⟩") && !after.contains("TeX primitive"), "{after}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// `\\` is the control symbol LaTeX defines as a line break, never the
/// null control sequence; its hover explains it, and a glue parameter's
/// hover explains glue.
#[test]
fn hover_explains_the_line_break_and_glue() {
    let text = "\\documentclass{article}\n\\begin{document}\nA\\\\ B \\setlength{\\parskip}{1pt}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_unsaved("linebreak", text);
    let mut hover = |character: u32| {
        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": 2, "character": character } }),
        );
        server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string()
    };
    let newline = hover(2);
    assert!(newline.contains("#### About `\\\\`") && !newline.contains("null control sequence"), "{newline}");
    let glue = hover(18);
    assert!(glue.contains("#### About *glue*"), "{glue}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A hover is kept, and a defined name's is asked again once an edit redefined it. The edit's diagnostics come
/// after.
#[test]
fn a_kept_hover_follows_the_document_s_own_definition() {
    let catcodes = "\\catcode`\\{=1 \\catcode`\\}=2 ";
    let (mut server, uri, _, dir) = open_unsaved("kept", &format!("{catcodes}\\def\\foo{{x}}\n\\foo\n"));
    let hover = |server: &mut Server, line: u32| {
        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": 2 } }),
        );
        server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string()
    };
    let first = hover(&mut server, 1);
    assert!(first.contains("main.tex:1"), "{first}");
    assert_eq!(hover(&mut server, 1), first);
    server.notify(
        "textDocument/didChange",
        json!({
            "textDocument": { "uri": uri, "version": 2 },
            "contentChanges": [{ "text": format!("{catcodes}\n\\def\\foo{{y}}\n\\foo\n") }],
        }),
    );
    server.published();
    let after = hover(&mut server, 2);
    assert!(after.contains("main.tex:2"), "{after}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Hovers of names the document does not define are kept in the cache for the next session and answered from
/// there.
#[test]
fn hovers_are_kept_between_sessions() {
    let text = "\\catcode`\\{=1 \\catcode`\\}=2 \\def\\x{\\hfil}\n\\hfil\n";
    let (mut server, uri, _, dir) = open_unsaved("store", text);
    let hover = |server: &mut Server, uri: &str| {
        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 2 } }),
        );
        server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string()
    };
    let first = hover(&mut server, &uri);
    assert!(first.contains("\\hfil"), "{first}");
    server.notify("textDocument/didClose", json!({ "textDocument": { "uri": uri } }));
    server.shutdown();
    let stored: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("hovers-")))
        .filter_map(|p| std::fs::read(p).ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
        .collect();
    // A name is stored behind its length.
    let holds = |s: &str, name: &str| s.contains(&format!("{}{name}", char::from(name.len() as u8)));
    assert!(stored.iter().any(|s| holds(s, "hfil") && !holds(s, "x")), "{stored:?}");
    let (mut again, uri, _, dir) = open_unsaved("store", text);
    assert_eq!(hover(&mut again, &uri), first);
    again.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder opened through a symlink is answered under the symlink, though the server's working directory is the
/// resolved folder (#17), and an input file is analyzed with the document that reads it.
#[cfg(unix)]
#[test]
fn a_folder_opened_through_a_symlink_keeps_its_name() {
    let base = crate::support::tmp_root().join(format!("satex-lsp-link-{}", std::process::id()));
    let (real, link) = (base.join("real"), base.join("link"));
    std::fs::create_dir_all(&real).unwrap();
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let main = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\input sub\n\\greet{world}\n";
    let sub = "\\def\\greet#1{Hello, #1!}\n";
    std::fs::write(real.join("main.tex"), main).unwrap();
    std::fs::write(real.join("sub.tex"), sub).unwrap();
    let uri = fixture_uri(&link.join("sub.tex"));

    let mut server = Server::start_in(&base, &real);
    let init_id =
        server.request("initialize", json!({ "processId": null, "rootUri": fixture_uri(&link), "capabilities": {} }));
    server.response(init_id);
    server.notify("initialized", json!({}));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": sub } }),
    );
    let published = server.published();
    let named = fixture_uri(&link);
    assert!(published["params"]["uri"].as_str().is_some_and(|u| u.starts_with(&named)), "{published:?}");

    let rename_id = server.request(
        "textDocument/rename",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 0, "character": 6 }, "newName": "salute" }),
    );
    let rename = server.response(rename_id);
    let changes = rename["result"]["changes"].as_object().cloned().unwrap_or_default();
    let mut files: Vec<&String> = changes.keys().collect();
    files.sort();
    assert_eq!(files, [&fixture_uri(&link.join("main.tex")), &uri], "{rename:?}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&base);
}

/// #5: goto-definition on `\input`, `\include` and `\usepackage` opens the file the run resolved, at its
/// start ([`satex::analysis::facts::Load::path`]). It used to point back at the `\input` line itself.
mod goto_definition_on_loads {
    use super::*;

    fn kpsewhich_installed() -> bool {
        satex::project::paths::which("kpsewhich").is_ok()
    }

    fn definition_at(server: &mut Server, uri: &str, line: u32, character: u32) -> Value {
        let id = server.request(
            "textDocument/definition",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } }),
        );
        server.response(id)
    }

    fn first_uri(def: &Value) -> Option<&str> {
        def["result"].as_array()?.first()?["uri"].as_str()
    }

    #[test]
    fn input_with_and_without_extension_opens_the_resolved_file() {
        let dir = crate::support::tmp_root().join(format!("satex-lsp-input-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let prelude = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\catcode`\\^=7\n";
        let main_text = format!("{prelude}\\input{{chapter}}\n\\input{{chapter.tex}}\n");
        let main = dir.join("main.tex");
        std::fs::write(&main, &main_text).unwrap();
        let chapter = dir.join("chapter.tex");
        std::fs::write(&chapter, "").unwrap();
        let uri = fixture_uri(&main);
        let chapter_uri = fixture_uri(&chapter);

        let mut server = Server::start(&dir);
        let init_id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
        server.response(init_id);
        server.notify("initialized", json!({}));
        server.notify(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": main_text } }),
        );
        server.published();

        // `chapter` in `\input{chapter}`, line 1 (0-based), no extension.
        let def = definition_at(&mut server, &uri, 1, 9);
        assert_eq!(first_uri(&def), Some(chapter_uri.as_str()), "{def:?}");
        assert_eq!(def["result"][0]["range"]["start"], json!({ "line": 0, "character": 0 }), "{def:?}");

        // `\input` itself, same site.
        let def = definition_at(&mut server, &uri, 1, 3);
        assert_eq!(first_uri(&def), Some(chapter_uri.as_str()), "{def:?}");

        // `chapter.tex`, extension spelled out, line 2 (0-based).
        let def = definition_at(&mut server, &uri, 2, 9);
        assert_eq!(first_uri(&def), Some(chapter_uri.as_str()), "{def:?}");

        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The run stops at `\endinput`, so it never reads `parts/later.tex`. Go-to-definition still finds `\deep` two
    /// loads further by scanning the source, and hover says the analysis did not reach it.
    #[test]
    fn definition_falls_back_to_a_source_scan_past_where_the_run_stopped() {
        let dir = crate::support::tmp_root().join(format!("satex-lsp-unreached-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("parts")).unwrap();
        let prelude = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6\n";
        let main_text = format!("{prelude}\\endinput\n\\input{{parts/later}}\n\\deep\n");
        let main = dir.join("main.tex");
        std::fs::write(&main, &main_text).unwrap();
        std::fs::write(dir.join("parts/later.tex"), "\\input parts/deep\n").unwrap();
        let deep = dir.join("parts/deep.tex");
        std::fs::write(&deep, "% deep\n\\def\\deep{x}\n").unwrap();
        let uri = fixture_uri(&main);

        let mut server = Server::start(&dir);
        let init_id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
        server.response(init_id);
        server.notify("initialized", json!({}));
        server.notify(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": main_text } }),
        );
        server.published();

        let def = definition_at(&mut server, &uri, 3, 2);
        assert_eq!(first_uri(&def), Some(fixture_uri(&deep).as_str()), "{def:?}");
        assert_eq!(def["result"][0]["range"]["start"], json!({ "line": 1, "character": 4 }), "{def:?}");

        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": 3, "character": 2 } }),
        );
        let hover = server.response(id);
        let text = hover["result"]["contents"]["value"].as_str().unwrap_or_default();
        assert!(text.contains("not reached by the analysis") && text.contains("deep.tex:2"), "{hover:?}");

        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `\usepackage`/`\include` are macros, so this needs the real kernel and a real `kpsewhich` search for
    /// `article.cls`. `satex lsp` has no file to detect a profile from and defaults to `plain`, which follows
    /// no packages or classes (see `Profiles::default`).
    #[test]
    fn usepackage_and_include_open_the_resolved_file() {
        if !kpsewhich_installed() {
            return;
        }
        let dir = crate::support::tmp_root().join(format!("satex-lsp-load-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let main_text = "\\documentclass{article}\n\\usepackage[draft]{mypkg}\n\\begin{document}\n\\include{intro}\n\\end{document}\n";
        let main = dir.join("main.tex");
        std::fs::write(&main, main_text).unwrap();
        let pkg = dir.join("mypkg.sty");
        std::fs::write(
            &pkg,
            "\\ProvidesPackage{mypkg}[2024/01/01 v1.0 test]\n\\DeclareOption{draft}{}\n\\DeclareOption{final}{}\n\\ProcessOptions\\relax\n\\RequirePackage{keyval}\n\\newcommand\\mycmd{x}\n",
        )
        .unwrap();
        let intro = dir.join("intro.tex");
        std::fs::write(&intro, "Intro text.\n").unwrap();
        let uri = fixture_uri(&main);
        let pkg_uri = fixture_uri(&pkg);
        let intro_uri = fixture_uri(&intro);

        let mut server = Server::start_with(
            &crate::support::test_cache(),
            &dir,
            &["--set", "load.packages=true", "--set", "load.classes=true", "--set", "limits.seconds=0"],
        );
        let init_id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
        server.response(init_id);
        server.notify("initialized", json!({}));
        server.notify(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": main_text } }),
        );
        server.published();

        // `mypkg` in `\usepackage[draft]{mypkg}`, line 1 (0-based).
        let def = definition_at(&mut server, &uri, 1, 21);
        assert_eq!(first_uri(&def), Some(pkg_uri.as_str()), "{def:?}");

        // Hover on the same name: what the run knows about the package.
        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 21 } }),
        );
        let hover = server.response(id);
        let text = hover["result"]["contents"]["value"].as_str().unwrap_or_default();
        for part in ["mypkg", "2024/01/01", "draft (given)", "final", "mycmd", "keyval", "mypkg.sty"] {
            assert!(text.contains(part), "package hover lacks {part}: {text}");
        }
        assert_eq!(first_uri(&def), Some(pkg_uri.as_str()), "{def:?}");

        // `intro` in `\include{intro}`, line 3 (0-based).
        let def = definition_at(&mut server, &uri, 3, 11);
        assert_eq!(first_uri(&def), Some(intro_uri.as_str()), "{def:?}");

        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

const COMPLETE: &str = "\\documentclass{article}
\\usepackage[shortlabels]{enumitem}
\\usepackage{pgfkeys}
\\newenvironment{myenv}{}{}
\\pgfkeys{/fa/.cd, width/.initial=1, wide/.initial=2}
\\pgfkeys{/fb/.cd, wild/.initial=3}
\\pgfkeys{/fc/.cd, wimp/.initial=4}
\\pgfkeys{/fa/.search also={/fb}}
\\def\\fa[#1]{\\pgfkeys{/fa/.cd,#1}}
\\begin{document}
\\section{A}\\label{s}
\\begin{itemize}[label=x]
\\item \\ref{s} \\fa[width=2]
\\begin{myenv}
\\end{myenv}
\\end{itemize}
\\end{document}
\\begin{}
";

/// Options of commands that read them through a key family or a default,
/// with nothing else on the line to go by.
const COMPLETE_OPTIONS: &str = "\\documentclass{article}
\\usepackage{tikz}
\\newcommand{\\x}[]{x}
\\begin{document}
\\begin{tikzpicture}[]
\\draw[] (0,0) -- (1,1);
\\end{tikzpicture}
\\end{document}
";

/// What an optional argument takes comes from the run: `\newcommand`'s count from its numeric default, TikZ
/// keys for a picture and a path, never the keys of an unrelated package the call graph also reaches (xcolor's
/// color models through scratch macros).
#[test]
fn completion_offers_what_an_optional_argument_takes() {
    let (mut server, uri, _, dir) = open_loaded("options", COMPLETE_OPTIONS);
    let count = complete(&mut server, &uri, 2, 16);
    assert_eq!(labels(&count).first(), Some(&"0"), "{:?}", labels(&count));
    assert!((1..=9).all(|n| labels(&count).contains(&n.to_string().as_str())), "{:?}", labels(&count));
    for (line, character) in [(4, 20), (5, 6)] {
        let keys = complete(&mut server, &uri, line, character);
        let names = labels(&keys);
        assert!(names.contains(&"thick") && names.contains(&"scale"), "{line}: {names:?}");
        assert!(!names.contains(&"natural"), "{line}: {names:?}");
    }
    drop(server);
    std::fs::remove_dir_all(dir).ok();
}

/// `\includegraphics{}` offers the project's images in the formats graphics
/// tries (`\Gin@extensions`), even before the document has any graphic.
#[test]
fn completion_offers_images_graphics_can_read() {
    let text =
        "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\includegraphics{}\n\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-images-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["plot.png", "notes.txt"] {
        std::fs::write(dir.join(name), "x").unwrap();
    }
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let mut server = serve(&dir, true);
    let (uri, _) = open_file(&mut server, &dir, "main.tex");
    let items = complete(&mut server, &uri, 3, "\\includegraphics{".len() as u32);
    let names = labels(&items);
    assert!(names.iter().any(|n| n.starts_with("plot")), "{names:?}");
    assert!(!names.iter().any(|n| n.starts_with("notes")), "{names:?}");
    drop(server);
    std::fs::remove_dir_all(dir).ok();
}

/// `\input{}` and `\include{}` list the project's own files before the installation's, so a chapter does not
/// hide behind `binhex.tex`. Bug pinned: an `\input{chapter}` the run saw (key `chapter.tex`) made `.tex` a
/// library suffix, and only the installation's files were offered.
#[test]
fn completion_lists_project_files_first_for_input() {
    let text = "\\documentclass{article}\n\\newcommand\\take[1]{\\input{#1}}\n\\input{chapter}\\take{chapter}\n\\begin{document}\n\\end{document}\n\\input{}\n\\include{}\n\\take{}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-inputs-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("chapter.tex"), "x").unwrap();
    std::fs::write(dir.join("sub/deep.tex"), "x").unwrap();
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let mut server = serve(&dir, true);
    let (uri, _) = open_file(&mut server, &dir, "main.tex");
    for (line, open) in [(5, "\\input{"), (6, "\\include{"), (7, "\\take{")] {
        let items = complete(&mut server, &uri, line, open.len() as u32);
        let names = labels(&items);
        let first: Vec<_> = names.iter().take(3).collect();
        assert!(
            first.iter().any(|n| n.starts_with("chapter")) && first.iter().any(|n| n.contains("deep")),
            "{open}: {names:?}"
        );
    }
    drop(server);
    std::fs::remove_dir_all(dir).ok();
}

/// TikZ draws with what its keys hand pgf: `thick` a width, `densely dashed`
/// a dash pattern, `-Stealth` a tip and `pattern=` a fill TeX draws. Each
/// item carries its picture.
#[test]
fn completion_pictures_what_tikz_keys_draw() {
    let text = COMPLETE_OPTIONS
        .replace("\\usepackage{tikz}", "\\usepackage{tikz}\n\\usetikzlibrary{arrows.meta,patterns}")
        .replace("\\end{tikzpicture}", "\\fill[pattern=] (0,0) circle (1);\n\\end{tikzpicture}");
    let (mut server, uri, _, dir) = open_loaded("pictures", &text);
    let draw = "\\draw[".len() as u32;
    let find = |items: &[Value], label: &str| items.iter().find(|i| i["label"] == label).cloned();
    let items = complete(&mut server, &uri, 6, draw);
    // tikz's keys of a sign (`'`, `>`) are offered after the ones a word names, the list opened with them
    assert!(items[0]["label"].as_str().is_some_and(|l| l.starts_with(char::is_alphabetic)), "{}", items[0]);
    assert!(find(&items, ">").is_some(), "`>` stays offered");
    let thick = find(&items, "thick").expect("thick offered");
    assert!(thick["documentation"]["value"].as_str().unwrap_or("").contains("0.8pt"), "{thick}");
    assert!(thick["data"]["preview"].as_str().is_some_and(|s| s.starts_with("<svg")), "{thick}");
    let dashed = find(&items, "densely dashed").expect("densely dashed offered");
    assert!(dashed["documentation"]["value"].as_str().unwrap_or("").contains("on 3pt off 2pt"), "{dashed}");
    assert!(dashed["data"]["preview"].as_str().is_some_and(|s| s.contains("stroke-dasharray")), "{dashed}");
    // TeX draws tips and patterns in the background: a later completion has them.
    let mut pictured = |line: u32, character: u32, label: &str| {
        crate::support::poll(std::time::Duration::from_secs(60), || {
            let found = find(&complete(&mut server, &uri, line, character), label);
            let found = found.unwrap_or_else(|| panic!("{label} offered"));
            found["data"]["preview"].as_str().is_some_and(|s| s.contains("<svg"))
        })
    };
    assert!(pictured(6, draw, "-Stealth"), "no picture of -Stealth");
    assert!(pictured(7, "\\fill[pattern=".len() as u32, "north east lines"), "no picture of north east lines");
    drop(server);
    std::fs::remove_dir_all(dir).ok();
}

/// A tip's picture in the completion list and gallery holds the whole tip. Bug pinned: a tip declared the old
/// way (`\\pgfarrowsdeclare`: `diamond`, `hooks`, `latex'`) adds nothing to the bounding box, so its sprite was
/// the line alone (viewBox 0.8 pt high, nothing drawn).
#[test]
fn an_old_style_tip_s_picture_holds_the_tip() {
    if !crate::support::installed() {
        return;
    }
    let text =
        "\\documentclass{article}\n\\usepackage{tikz}\n\\usetikzlibrary{arrows}\n\\begin{document}\n\\end{document}\n";
    let analysis = crate::support::analyze_latex(text);
    let sheet = satex::queries::preview::sheet(&analysis);
    let height = |key: &str| {
        let svg = sheet.get(key).unwrap_or_else(|| panic!("no {key} of {}", sheet.len()));
        let view = svg.split("viewBox='").nth(1).and_then(|v| v.split('\'').next()).unwrap_or_default();
        view.split_whitespace().nth(3).and_then(|h| h.parse::<f64>().ok()).unwrap_or_default()
    };
    // `diamond` reaches 2.5 pt above and below a thick line
    for tip in ["arrow:diamond-", "arrow:hooks-", "arrow:latex'-"] {
        assert!(height(tip) > 5.0, "{tip}: {} pt high", height(tip));
    }
    // the sheet is the run's cache's, never the user's (`~/.cache/satex`): a stale one there held cut tips
    let dir = analysis.settings.cache.dir.clone().expect("the tests' cache");
    let mut sheets = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
    assert!(sheets.any(|n| n.starts_with("previews-v4-") && n.ends_with(".json")), "no sheet in {}", dir.display());
}

/// The pictures of a project's tips come from a TeX run on names the project chose, so it may start no program
/// and must end. The hole: it ran without `-no-shell-escape` and was waited for without a limit.
#[test]
#[cfg(unix)]
fn a_preview_run_starts_no_program_and_ends() {
    use std::os::unix::fs::PermissionsExt;
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-preview-run-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    // a TeX that never ends on the project's tip, and draws nothing else
    let log = dir.join("log");
    let tex = format!(
        "#!/bin/sh\necho \"$@\" >> '{}'\ngrep -q satexprobe previews.tex && exec sleep 300\nexit 1\n",
        log.display()
    );
    for name in ["latex", "xelatex", "dvisvgm"] {
        std::fs::write(dir.join("bin").join(name), &tex).unwrap();
        std::fs::set_permissions(dir.join("bin").join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let text = "\\documentclass{article}\n\\usepackage{tikz}\n\\pgfarrowsdeclare{satexprobe}{satexprobe}{}{}\n\
                \\begin{document}\n\\end{document}\n";
    std::fs::write(dir.join("doc.tex"), text).unwrap();
    let path = format!("{}:{}", dir.join("bin").display(), std::env::var("PATH").unwrap_or_default());
    let start = std::time::Instant::now();
    let run = crate::support::satex()
        .args(["--set", "compile.preview_timeout=1", "query", "previews", "-f", "doc.tex"])
        .env("PATH", path)
        .current_dir(&dir)
        .output()
        .unwrap();
    let asked = std::fs::read_to_string(&log).unwrap_or_default();
    let runs: Vec<_> = asked.lines().filter(|l| l.contains("previews.tex")).collect();
    assert!(!runs.is_empty() && runs.iter().all(|l| l.contains("-no-shell-escape")), "{asked}{run:?}");
    // a hang guard, far above the preview timeout of 1 s
    assert!(start.elapsed().as_secs() < 250, "{:?}", start.elapsed());
    std::fs::remove_dir_all(dir).ok();
}

/// A package whose command opens a picture of its own.
const BADGE: &str = r"\RequirePackage{tikz}
\pgfqkeys{/badge}{heavy/.code={\tikzset{line width=3pt}}, idle/.code={}, side/.code={\def\badgeside{#1}}}
\newcommand\badge[1][]{\begin{tikzpicture}\pgfqkeys{/badge}{#1}\path[draw] (0,0) rectangle (1,1);\end{tikzpicture}}";

/// A package whose command is set inside a picture.
const SPOT: &str = r"\RequirePackage{tikz}
\pgfkeys{/spot/.cd, big/.code={\def\spotradius{8pt}}, small/.code={\def\spotradius{2pt}}}
\newcommand\spot[1][]{\def\spotradius{4pt}\pgfkeys{/spot/.cd,#1}\path[fill] (0,0) circle[radius=\spotradius];}";

/// A fresh folder holding both packages.
fn drawing_packages(name: &str) -> std::path::PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (package, content) in [("satexbadge.sty", BADGE), ("satexspot.sty", SPOT)] {
        std::fs::write(dir.join(package), content).unwrap();
    }
    dir
}

fn loading(packages: &str) -> String {
    format!("\\documentclass{{article}}\n\\usepackage{{{packages}}}\n\\begin{{document}}\n\\end{{document}}\n")
}

/// A key of a command that hands its option to a family of its own and draws is shown by the command drawing
/// with it, whatever the package, unless the picture is that of the bare command; and anew once the package changes.
#[test]
fn a_key_of_a_drawing_command_is_shown_by_the_command() {
    if !crate::support::installed() {
        return;
    }
    let dir = drawing_packages("painted");
    std::fs::write(dir.join("doc.tex"), loading("satexbadge,satexspot")).unwrap();
    // the rows of `query previews`, and the name and picture of a key's row
    let drawn = || -> Vec<serde_json::Value> {
        let run = crate::support::satex()
            .args(["--format", "json", "query", "previews", "-f", "doc.tex"])
            .env("TEXINPUTS", format!("{}:", dir.display()))
            .current_dir(&dir)
            .output()
            .unwrap();
        serde_json::from_slice(&run.stdout).unwrap_or_else(|e| panic!("{e}: {run:?}"))
    };
    let row = |rows: &[serde_json::Value], path: &str| -> (String, String) {
        let prefix = format!("key:{path}@");
        let found = rows.iter().find(|r| r["name"].as_str().is_some_and(|n| n.starts_with(&prefix)));
        let text = |field: &str| found.and_then(|r| r[field].as_str()).unwrap_or_default().to_string();
        (text("name"), text("svg"))
    };
    let rows = drawn();
    for path in ["/badge/heavy", "/spot/big", "/spot/small"] {
        assert!(row(&rows, path).1.starts_with("<svg"), "{path}: {rows:?}");
    }
    assert!(row(&rows, "/spot/big").1 != row(&rows, "/spot/small").1);
    // a key that changes nothing, and one that needs a value
    assert!(row(&rows, "/badge/idle").1.is_empty() && row(&rows, "/badge/side").1.is_empty(), "{rows:?}");

    std::fs::write(dir.join("satexbadge.sty"), BADGE.replace("line width=3pt", "line width=6pt")).unwrap();
    let (before, after) = (row(&rows, "/badge/heavy"), row(&drawn(), "/badge/heavy"));
    assert!(before.0 != after.0 && before.1 != after.1, "{before:?} {after:?}");
    std::fs::remove_dir_all(dir).ok();
}

/// The key pictures of a list are those of its own document, also for one analysed after another was freed.
#[test]
fn each_document_s_key_pictures_are_its_own() {
    if !crate::support::installed() {
        return;
    }
    let dir = drawing_packages("own-pictures");
    let paths = |package: &str| -> Vec<String> {
        let main = dir.join(format!("{package}.tex"));
        let source = loading(package);
        std::fs::write(&main, &source).unwrap();
        let analysis = satex::analysis::machine::Machine::analyze(&source, Some(&main), &crate::support::config());
        satex::queries::preview::KeyPictures::new(&analysis).paths().map(str::to_string).collect()
    };
    assert_eq!(paths("satexbadge"), ["/badge/heavy", "/badge/idle"]);
    assert_eq!(paths("satexspot"), ["/spot/big", "/spot/small"]);
    std::fs::remove_dir_all(dir).ok();
}

/// `\draw[-Ki`: a key TikZ reads as arrows offers the tips of a library not
/// loaded yet, and picking one loads it.
#[test]
fn arrow_tips_of_unloaded_libraries() {
    let text = COMPLETE_OPTIONS.replace("\\draw[]", "\\draw[-Ki]");
    let (mut server, uri, _, dir) = open_loaded("tips", &text);
    let items = complete(&mut server, &uri, 5, "\\draw[-Ki".len() as u32);
    let kite = items.iter().find(|i| i["label"] == "-Kite").unwrap_or_else(|| panic!("{:?}", labels(&items)));
    assert!(kite["additionalTextEdits"].to_string().contains("\\\\usetikzlibrary{arrows.meta}"), "{kite}");
    // the edit covers the `-` typed, which an editor's word would leave out
    assert_eq!(kite["textEdit"]["range"]["start"]["character"], "\\draw[".len(), "{kite}");
    drop(server);
    std::fs::remove_dir_all(dir).ok();
}

/// A completion result's items, an array or a list (LSP `CompletionList`).
fn completion_items(result: &Value) -> Vec<Value> {
    result.as_array().or_else(|| result["items"].as_array()).cloned().unwrap_or_default()
}

/// The completion items at 0-based `line`:`character`, ordered as a client
/// orders them: by `sortText`, then label.
fn complete(server: &mut Server, uri: &str, line: u32, character: u32) -> Vec<Value> {
    let id = server.request(
        "textDocument/completion",
        json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } }),
    );
    let mut items = completion_items(&server.response(id)["result"]);
    let key =
        |v: &Value| (v["sortText"].as_str().unwrap_or("").to_string(), v["label"].as_str().unwrap_or("").to_string());
    items.sort_by_key(key);
    items
}

fn labels(items: &[Value]) -> Vec<&str> {
    items.iter().filter_map(|i| i["label"].as_str()).collect()
}

/// A command that reads no argument takes no keys, however long it runs: the braces behind it are a group of their
/// own. The bug pinned: `\Blinddocument{` offered `lang`, `locale`, `words`, the keys its body sets, because the
/// call ran out of steps before it could show that it read nothing.
#[test]
fn no_keys_are_offered_behind_a_command_that_reads_no_argument() {
    let text =
        "\\documentclass{article}\n\\usepackage{blindtext}\n\\begin{document}\n\\Blinddocument{}\n\\end{document}\n";
    let (mut server, uri, _, _) = open_loaded("no-argument", text);
    let line = text.lines().nth(3).unwrap();
    let inside = line.find('{').unwrap() + 1;
    let offered = complete(&mut server, &uri, 3, inside as u32);
    assert_eq!(labels(&offered), Vec::<&str>::new());
}

/// [`labels`] of a reference's completion without its "Browse all labels…" entry, which opens a
/// view instead of naming a key.
fn ref_keys(items: &[Value]) -> Vec<&str> {
    let keys = items.iter().filter(|i| i["command"]["command"] != "satex.openView");
    keys.filter_map(|i| i["label"].as_str()).collect()
}

/// [`open_unsaved`] with the real kernel, classes and packages, on a cache
/// the completion tests share.
fn open_loaded(tag: &str, text: &str) -> (Server, String, Value, std::path::PathBuf) {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let mut server = serve(&dir, true);
    let (uri, published) = open_file(&mut server, &dir, "main.tex");
    (server, uri, published, dir)
}

/// `text` with a widget's LSP `edits` applied (ASCII text: characters are UTF-16 units), built with pdflatex in a
/// fresh directory: `Err` with the log's first error lines when the build fails. `None` without pdflatex.
/// A widget's write must leave a document that builds (the package it needs loaded in the same write).
fn builds_with_pdflatex(tag: &str, text: &str, edits: &Value) -> Option<Result<(), String>> {
    satex::project::paths::which("pdflatex").ok()?;
    let starts: Vec<usize> = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
    let at = |p: &Value| starts[p["line"].as_u64().unwrap() as usize] + p["character"].as_u64().unwrap() as usize;
    let mut edits: Vec<(usize, usize, String)> = (edits.as_array()?.iter())
        .map(|e| {
            (at(&e["range"]["start"]), at(&e["range"]["end"]), e["newText"].as_str().unwrap_or_default().to_string())
        })
        .collect();
    edits.sort_by_key(|e| std::cmp::Reverse(e.0));
    let mut out = text.to_string();
    for (a, b, now) in edits {
        out.replace_range(a..b, &now);
    }
    let dir = crate::support::tmp_root().join(format!("satex-widget-build-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("w.tex"), &out).unwrap();
    let run = std::process::Command::new("pdflatex")
        .args(["-interaction=nonstopmode", "-halt-on-error", "w.tex"])
        .current_dir(&dir)
        .output()
        .ok()?;
    let log = std::fs::read_to_string(dir.join("w.log")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    let errors: Vec<&str> = log.lines().filter(|l| l.starts_with('!')).take(3).collect();
    Some(if run.status.success() && errors.is_empty() { Ok(()) } else { Err(format!("{errors:?} in:\n{out}")) })
}

/// An initialized server over `dir`: with the LaTeX format, classes and
/// packages when `loaded`, else plain TeX only.
fn serve(dir: &std::path::Path, loaded: bool) -> Server {
    let mut server = match loaded {
        true => Server::start_with(&crate::support::test_cache(), dir, &["--set", "limits.seconds=0"]),
        false => Server::start(dir),
    };
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    server
}

/// `name` in `dir` opened, with the diagnostics published for it.
fn open_file(server: &mut Server, dir: &std::path::Path, name: &str) -> (String, Value) {
    let uri = fixture_uri(&dir.join(name));
    let text = std::fs::read_to_string(dir.join(name)).unwrap();
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
    );
    let published = server.published();
    (uri, published)
}

/// Without ConTeXt's kernel the server knows only `\section`'s name, and says so. Bug pinned: the hover told
/// LaTeX's `\section` and that it typesets `[`, a component showed as read by no document, and the editor never
/// said the document was not understood.
#[test]
fn a_context_document_is_told_what_is_unknown() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-context-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), "\\starttext\n\\section[sec:a]{One}\n\\stoptext\n").unwrap();
    std::fs::write(dir.join("part.tex"), "\\startcomponent part\nText.\n\\stopcomponent\n").unwrap();
    for name in ["main.tex", "part.tex"] {
        let mut server = serve(&dir, false);
        let (uri, published) = open_file(&mut server, &dir, name);
        let found = published["params"]["diagnostics"].as_array().unwrap();
        let codes: Vec<&str> = found.iter().filter_map(|d| d["code"].as_str()).collect();
        assert_eq!(codes, ["context-kernel"], "{name}: {found:?}");
        if name == "main.tex" {
            let at = json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 2 } });
            let id = server.request("textDocument/hover", at);
            let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
            assert!(hover.contains("Not known") && !hover.contains("Typesets"), "{hover}");
        }
        server.shutdown();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `\begin{` completion adds its `\end` when only a comment or a word after a space follows the cursor.
#[test]
fn begin_completion_closes_before_trailing_text() {
    let text =
        "\\documentclass{article}\n\\begin{document}\n\\begin{ite % later\n\\begin{ite and more\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("beginend", text);
    for line in [2, 3] {
        let items = complete(&mut server, &uri, line, 10);
        let new_text = items
            .iter()
            .find(|i| i["label"] == "itemize")
            .map(|i| i["textEdit"]["newText"].as_str().unwrap_or_default().to_string());
        assert_eq!(
            new_text.as_deref(),
            Some("itemize}\n\t\\item $0\n\\end{itemize}"),
            "line {line}: {:?}",
            labels(&items)
        );
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The first list after a run writes the braces of what its author likely begins: `tabular` reads one argument, `align`
/// none, though `\align` alone would grab two.
#[test]
fn begin_completion_writes_the_braces_an_environment_reads() {
    let text = "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\n\\begin{tab\n\\begin{ali\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("beginargs", text);
    for (line, env, head) in [(3, "tabular", "tabular}{$1}\n"), (4, "align", "align}\n")] {
        let items = complete(&mut server, &uri, line, 10);
        let item = items.iter().find(|i| i["label"] == env);
        let new_text = item.and_then(|i| i["textEdit"]["newText"].as_str()).unwrap_or_default();
        assert!(new_text.starts_with(head), "{new_text:?}: {:?}", labels(&items));
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pins V9 and V10: a file name with a blank is replaced whole, and arguments behind the cursor are not written
/// again, only the missing ones.
#[test]
fn completion_replaces_the_file_name_and_keeps_the_arguments() {
    let text = "\\documentclass{article}\n\\newcommand{\\hallo}[1]{#1}\n\\newcommand{\\zwei}[2]{#1#2}\n\\begin{document}\n\\input{kapitel zwei}\n\\hal{x}\n\\zwe{x}\n\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-keeps-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("kapitel zwei.tex"), "x\n").unwrap();
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let mut server = serve(&dir, true);
    let (uri, _) = open_file(&mut server, &dir, "main.tex");
    let taken = |items: &[Value], label: &str| {
        let item = items.iter().find(|i| i["label"] == label).unwrap_or_else(|| panic!("{label}: {:?}", labels(items)));
        item["textEdit"].clone()
    };
    let file = complete(&mut server, &uri, 4, "\\input{kap".len() as u32);
    if crate::support::installed() {
        let edit = taken(&file, "kapitel zwei");
        assert_eq!(edit["range"]["end"]["character"], json!("\\input{kapitel zwei}".len() - 1), "{edit}");
        assert_eq!(edit["newText"], "kapitel zwei");
    }
    let hallo = taken(&complete(&mut server, &uri, 5, 4), "hallo");
    assert_eq!((hallo["newText"].as_str(), hallo["range"]["end"]["character"].as_u64()), (Some("hallo"), Some(4)));
    let zwei = taken(&complete(&mut server, &uri, 6, 4), "zwei");
    assert_eq!(zwei["newText"], "zwei{x\\}{${2:arg}}$0", "{zwei}");
    assert_eq!(zwei["range"]["end"]["character"], 7);
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pins V12: the outline keeps an umlaut under OT1, and lists no name a definer makes beside the one written.
#[test]
fn the_outline_names_what_is_written() {
    let text =
        "\\documentclass{article}\n\\newcounter{step}\n\\begin{document}\n\\section{Einführung}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("outline-written", text);
    let id = server.request("textDocument/documentSymbol", json!({ "textDocument": { "uri": uri } }));
    let symbols = server.response(id)["result"].to_string();
    if crate::support::installed() {
        assert!(symbols.contains("Einführung") && !symbols.contains("c@step"), "{symbols}");
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// ConTeXt's pictures: `alt` does nothing there (TeX Live 2026), so both of its keys are offered and written.
#[test]
fn a_context_picture_is_described_without_alt() {
    let text = "\\setuptagging[state=start]\n\\starttext\n\\externalfigure[cow]\n\\externalfigure[cow][]\n\\stoptext\n";
    let (mut server, uri, _, dir) = open_loaded("context-alt", text);
    let keys = complete(&mut server, &uri, 3, "\\externalfigure[cow][".len() as u32);
    assert_eq!(labels(&keys), ["alternativetext", "descriptiontext"]);
    let at = json!({ "line": 2, "character": 0 });
    let id = server.request(
        "textDocument/codeAction",
        json!({ "textDocument": { "uri": uri }, "range": { "start": at, "end": at }, "context": { "diagnostics": [] } }),
    );
    let actions = server.response(id)["result"].clone();
    let written = actions.to_string();
    assert!(written.contains("[descriptiontext={}, alternativetext={}]"), "{written}");
    assert!(!written.contains("alt="), "{written}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Inside an argument the list comes from what the run saw the command do.
#[test]
fn completion_knows_the_argument_it_is_in() {
    let (mut server, uri, _, dir) = open_loaded("args", COMPLETE);
    let classes = complete(&mut server, &uri, 0, 15);
    assert!(labels(&classes).contains(&"article"), "{:?}", labels(&classes));
    let options = complete(&mut server, &uri, 1, 12);
    assert!(labels(&options).contains(&"shortlabels"), "{:?}", labels(&options));
    let begin = complete(&mut server, &uri, 17, 7);
    let snippet = |name: &str| {
        let item = begin.iter().find(|i| i["label"] == name).unwrap_or_else(|| panic!("{name} not offered"));
        item["textEdit"]["newText"].as_str().unwrap_or_default().to_string()
    };
    assert_eq!(snippet("myenv"), "myenv}\n\t$0\n\\end{myenv}");
    assert_eq!(snippet("itemize"), "itemize}\n\t\\item $0\n\\end{itemize}");
    // Mandatory arguments the begin command reads through an internal macro.
    assert_eq!(snippet("tabular"), "tabular}{$1}\n\t$0\n\\end{tabular}");
    assert_eq!(snippet("minipage"), "minipage}{$1}\n\t$0\n\\end{minipage}");
    let end = complete(&mut server, &uri, 14, 5);
    assert_eq!(labels(&end).first(), Some(&"myenv"), "{:?}", labels(&end));
    assert_eq!(labels(&end).get(1), Some(&"itemize"), "{:?}", labels(&end));
    let keys = complete(&mut server, &uri, 11, 16);
    assert!(["label", "leftmargin"].iter().all(|k| labels(&keys).contains(k)), "{:?}", labels(&keys));
    let refs = complete(&mut server, &uri, 12, 11);
    assert_eq!(ref_keys(&refs), vec!["s"]);
    // `.search also` adds /fb after /fa; /fc is not searched.
    let pgf = labels(&complete(&mut server, &uri, 12, 18)).join(" ");
    assert!(pgf.starts_with("wide width wild"), "{pgf}");
    assert!(!pgf.contains("wimp"), "{pgf}");
    // A document author's commands before the kernel's internals, which a
    // list cut to the best may not reach; what is typed narrows it.
    let commands = complete(&mut server, &uri, 10, 1);
    let at = |name: &str| labels(&commands).iter().position(|l| *l == name);
    assert!(at("section").is_some_and(|s| at("@startsection").is_none_or(|i| s < i)), "{:?}", labels(&commands));
    // `\begin` opens its braces and asks again: the environment list.
    let begin = commands.iter().find(|i| i["label"] == "begin").expect("begin offered");
    assert_eq!(begin["insertText"], "begin{$1}");
    assert_eq!(begin["command"]["command"], "editor.action.triggerSuggest");
    let typed = complete(&mut server, &uri, 10, 3);
    assert!(labels(&typed).iter().all(|l| l.to_lowercase().contains("se")), "{:?}", labels(&typed));
    assert!(labels(&typed).contains(&"section"), "{:?}", labels(&typed));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The first `\ref{` of a document, still unclosed, offers the labels
/// the run recorded, a macro's among them.
#[test]
fn first_ref_offers_labels() {
    let text = "\\documentclass{article}\n\\newcommand{\\greet}[1]{\\label{foo:#1}Hello, #1!}\n\\begin{document}\n\\greet{world}\n\\ref{\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("firstref", text);
    let refs = complete(&mut server, &uri, 4, 5);
    assert_eq!(ref_keys(&refs), vec!["foo:world"]);
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Without enumitem, `itemize` takes no keys.
#[test]
fn list_keys_need_enumitem() {
    let text = COMPLETE.replace("\\usepackage[shortlabels]{enumitem}\n", "").replace("[label=x]", "[]");
    let (mut server, uri, _, dir) = open_loaded("noenum", &text);
    let keys = complete(&mut server, &uri, 10, 16);
    assert!(!labels(&keys).contains(&"leftmargin"), "{:?}", labels(&keys));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A finding underlines the call it is about, not one character: the
/// command with its arguments.
#[test]
fn a_finding_covers_its_call() {
    let text = "\\documentclass{article}\n\\newcommand{\\section}{x}\n\\begin{document}\n\\end{document}\n";
    let (server, _, published, dir) = open_loaded("range", text);
    let diagnostics = published["params"]["diagnostics"].as_array().cloned().unwrap_or_default();
    let found = diagnostics.iter().find(|d| d["data"]["rule"] == "already-defined").expect("already-defined");
    let range = &found["range"];
    assert_eq!(range["start"], json!({ "line": 1, "character": 0 }), "{found}");
    assert_eq!(range["end"], json!({ "line": 1, "character": 24 }), "{found}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The comment above a definition documents it: in the hover, and per
/// argument in the signature help while that argument is being typed.
#[test]
fn comments_above_a_definition_document_its_arguments() {
    let text = "\\documentclass{article}\n% Greets someone.\n% #1: who is greeted\n% #2: the greeting\n\\newcommand{\\greet}[2]{#2, #1!}\n\\begin{document}\n\\greet{world}{He\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("sig", text);
    let id = server.request(
        "textDocument/signatureHelp",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 6, "character": 16 } }),
    );
    let help = server.response(id)["result"].clone();
    let signature = &help["signatures"][0];
    assert_eq!(signature["label"], "\\greet{⟨arg1⟩}{⟨arg2⟩}", "{help}");
    assert_eq!(signature["documentation"], "Greets someone.");
    assert_eq!(help["activeParameter"], 1);
    assert_eq!(signature["parameters"][1]["documentation"], "the greeting");
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 6, "character": 3 } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(
        hover.contains("Greets someone. *(from the source comment)*") && hover.contains("`⟨arg1⟩` who is greeted"),
        "{hover}"
    );
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// An input file is analyzed through the root that reads it, never alone.
mod roots {
    use super::*;

    const PRELUDE: &str =
        "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\def\\documentclass#1{}\\documentclass{article}\n";

    /// A project of `files` in a fresh directory, served from there with
    /// `open` opened and its diagnostics waited out.
    fn project(tag: &str, files: &[(&str, &str)], open: &str) -> (Server, String, std::path::PathBuf) {
        project_with(tag, files, open, false)
    }

    fn project_with(
        tag: &str,
        files: &[(&str, &str)],
        open: &str,
        loaded: bool,
    ) -> (Server, String, std::path::PathBuf) {
        let dir = crate::support::tmp_root().join(format!("satex-lsp-roots-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in files {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let mut server = serve(&dir, loaded);
        let (uri, _) = open_file(&mut server, &dir, open);
        (server, uri, dir)
    }

    /// Where `\greet` on the last line of `uri` is defined.
    fn greet_defined_in(server: &mut Server, uri: &str) -> String {
        let path = satex::project::paths::from_file_url(uri).unwrap();
        let line = std::fs::read_to_string(path).unwrap().lines().count() - 1;
        let id = server.request(
            "textDocument/definition",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": 2 } }),
        );
        let def = server.response(id);
        def["result"][0]["uri"].as_str().unwrap_or_else(|| panic!("no definition: {def:?}")).to_string()
    }

    /// A widget's write in a file the root `\\input`s (a column dragged in chapter.tex) that needs a package the
    /// run lacks (`>{\\raggedleft\\arraybackslash}p{…}` needs array) loads it in the root's preamble, before the
    /// run's `\\begin{document}`. The included file has none, and the build stopped at "Undefined control
    /// sequence" (user report 2026-11-21 13:26).
    #[test]
    fn a_write_in_an_included_file_loads_its_package_in_the_root() {
        if !crate::support::installed() {
            return;
        }
        let main = "\\documentclass{article}\n\\begin{document}\n\\input{chap}\n\\end{document}\n".to_string();
        let chap = "\\begin{tabular}{lr}\na & 1\\\\\n\\end{tabular}\n";
        let dir = crate::support::tmp_root().join("satex-lsp-root-load");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.tex"), &main).unwrap();
        std::fs::write(dir.join("chap.tex"), chap).unwrap();
        // the kernel loaded: the run meets `\\begin{document}`
        let mut server = serve(&dir, true);
        let (uri, _) = open_file(&mut server, &dir, "chap.tex");
        let range = json!({ "start": { "line": 0, "character": 16 }, "end": { "line": 0, "character": 18 } });
        let node = json!({ "kind": "text", "name": "", "star": false, "args": [], "range": range, "text": "lr", "body_at": [0, 2],
            "body": "l>{\\raggedleft\\arraybackslash}p{2cm}", "package": { "name": "array", "options": "" } });
        let id = server.request(
            "satex/dialogApply",
            json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": [node] }),
        );
        let out = server.response(id)["result"].clone();
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
        let roots = out["roots"].as_array().cloned().unwrap_or_default();
        assert_eq!(roots.len(), 1, "{out}");
        assert_eq!(roots[0]["file"], "main.tex", "{out}");
        assert_eq!(roots[0]["text"], "\\usepackage{array}\n", "{out}");
        let begin = main.lines().position(|l| l.contains("\\begin{document}")).unwrap();
        assert_eq!(roots[0]["line"], begin, "{out}");
    }

    /// A project of `main.tex` reading `chap.tex` after `\\begin{document}`, served with the kernel loaded and `open` opened.
    fn rooted(tag: &str, main: &str, chap: &str, open: &str) -> (Server, String, std::path::PathBuf) {
        let dir = crate::support::tmp_root().join(format!("satex-lsp-rooted-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("main.tex"), main).unwrap();
        std::fs::write(dir.join("chap.tex"), chap).unwrap();
        let mut server = serve(&dir, true);
        let (uri, _) = open_file(&mut server, &dir, open);
        (server, uri, dir)
    }

    /// A root whose `\\usetikzlibrary` is a no-op (the printer reads the text, not TikZ): `{calc}` on line 2.
    const LIBS: &str = "\\documentclass{article}\n\\newcommand\\usetikzlibrary[1]{}\n\\usetikzlibrary{calc}\n\\begin{document}\n\\input{chap}\n\\end{document}\n";

    /// A widget's new `\\usetikzlibrary` node, as the drawing view sends it.
    fn library_node(libs: &str) -> Value {
        json!({ "kind": "call", "name": "usetikzlibrary", "args": [{ "open": "{", "text": libs }], "at": { "line": 0, "character": 0 }, "line": true })
    }

    /// A TikZ library a widget needs joins the preamble's `\\usetikzlibrary` list, comma-separated, without
    /// repeats. A write from an `\\input` file joins the root's list (user 2026-11-21: one line, not one per write).
    #[test]
    fn a_library_joins_the_root_s_list() {
        if !crate::support::installed() {
            return;
        }
        let (mut server, uri, dir) = rooted("lib", LIBS, "Text.\n", "chap.tex");
        let id = server.request(
            "satex/dialogApply",
            json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": [library_node("calc,positioning,matrix,positioning")] }),
        );
        let out = server.response(id)["result"].clone();
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(out["edits"].as_array().is_some_and(Vec::is_empty), "nothing written into chap.tex: {out}");
        let roots = out["roots"].as_array().cloned().unwrap_or_default();
        assert_eq!(roots.len(), 1, "{out}");
        let line = LIBS.lines().position(|l| l.starts_with("\\usetikzlibrary")).unwrap();
        assert_eq!(roots[0]["line"], line, "{out}");
        assert_eq!(roots[0]["character"], LIBS.lines().nth(line).unwrap().len() - 1, "before the list's `}}`: {out}");
        assert_eq!(roots[0]["text"], ",positioning,matrix", "{out}");
    }

    /// The same rule in the root itself: the edit joins the list there, and a library listed already
    /// writes nothing (no second `\\usetikzlibrary{calc}`).
    #[test]
    fn a_library_joins_the_file_s_own_list() {
        if !crate::support::installed() {
            return;
        }
        let (mut server, uri, dir) = rooted("own", LIBS, "Text.\n", "main.tex");
        let ask = |server: &mut Server, libs: &str| {
            let nodes = json!([library_node(libs)]);
            let id = server.request(
                "satex/dialogApply",
                json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": nodes }),
            );
            server.response(id)["result"].clone()
        };
        let (fresh, listed) = (ask(&mut server, "positioning"), ask(&mut server, "calc"));
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
        let edits = fresh["edits"].as_array().cloned().unwrap_or_default();
        assert_eq!(edits.len(), 1, "{fresh}");
        assert_eq!(edits[0]["newText"], ",positioning", "{fresh}");
        assert!(
            listed["edits"].as_array().is_some_and(Vec::is_empty)
                && listed["roots"].as_array().is_some_and(Vec::is_empty),
            "{listed}"
        );
    }

    /// "Insert tikzpicture" on a blank line of an `\\input` file read in the body is offered, and its edit loads
    /// tikz in the root's preamble. Before: no action, since the body test only knew the root's
    /// `\\begin{document}`, and a write would have stopped the build at `\\begin{tikzpicture}`.
    #[test]
    fn inserting_a_picture_in_an_included_file_loads_tikz_in_the_root() {
        if !crate::support::installed() {
            return;
        }
        let main = "\\documentclass{article}\n\\begin{document}\n\\input{chap}\n\\end{document}\n";
        let (mut server, uri, dir) = rooted("pic", main, "Text.\n\n\nMore.\n", "chap.tex");
        let p = json!({ "line": 1, "character": 0 });
        let id = server.request(
            "textDocument/codeAction",
            json!({ "textDocument": { "uri": uri }, "range": { "start": p, "end": p }, "context": { "diagnostics": [] } }),
        );
        let actions = server.response(id)["result"].clone();
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
        let pic = actions
            .as_array()
            .into_iter()
            .flatten()
            .find(|a| a["title"].as_str().is_some_and(|t| t.starts_with("Insert tikzpicture")));
        let changes = &pic.unwrap_or_else(|| panic!("no picture action: {actions}"))["edit"]["changes"];
        let root =
            changes.as_object().and_then(|c| c.iter().find(|(u, _)| u.ends_with("/main.tex"))).map(|(_, e)| e.clone());
        let root = root.unwrap_or_else(|| panic!("no edit of main.tex: {changes}"));
        assert_eq!(root[0]["newText"], "\\usepackage{tikz}\n", "{changes}");
        assert_eq!(root[0]["range"]["start"]["line"], 1, "before `\\begin{{document}}`: {changes}");
    }

    /// A file no root reads says so; one a root reads does not.
    #[test]
    fn a_file_no_root_reads_is_marked() {
        let main = format!("{PRELUDE}\\input{{chap}}\n");
        let files = [
            ("main.tex", main.as_str()),
            ("chap.tex", "x\n"),
            ("orphan.tex", "y\n"),
            ("plain.tex", "% !TeX program = tex\nHello\n\\bye\n"),
        ];
        let marked = |open: &str| {
            let dir = crate::support::tmp_root().join(format!("satex-lsp-orphan-{open}"));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            files.iter().for_each(|(name, text)| std::fs::write(dir.join(name), text).unwrap());
            let mut server = serve(&dir, false);
            let (_, published) = open_file(&mut server, &dir, open);
            server.shutdown();
            let _ = std::fs::remove_dir_all(&dir);
            published.to_string().contains("unreachable-file")
        };
        assert!(marked("orphan.tex"));
        assert!(!marked("chap.tex"));
        // a plain TeX root is a document of its own
        assert!(!marked("plain.tex"));
    }

    /// A chapter opened with no document in sight reads as `satex lint -f` reads it: in the body of a
    /// document that is not known, said once at the top. Bug pinned: each letter was marked, "the font nullfont has
    /// no character", and the quotes were not.
    #[test]
    fn a_chapter_opened_alone_is_read_in_a_body() {
        if !crate::support::installed() {
            return;
        }
        let chapter = "\\section{Intro}\nHe said \"hello\" , and left \\thetool{fast}.\n";
        let (mut server, uri, dir) = project_with("chapter-alone", &[("chap.tex", chapter)], "chap.tex", true);
        let changed = chapter.replace("left", "went");
        server.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": changed }] }),
        );
        let published = server.published();
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
        let marks = published["params"]["diagnostics"].as_array().cloned().unwrap_or_default();
        let count = |code: &str| marks.iter().filter(|d| d.to_string().contains(code)).count();
        assert_eq!(count("wrong-quote-character"), 2, "{published}");
        assert_eq!(count("missing-character"), 0, "{published}");
        assert_eq!(count(Code::PreambleUnknown.as_str()), 1, "{published}");
        let error = lsp_types::DiagnosticSeverity::ERROR;
        assert!(marks.iter().all(|d| d["severity"] != serde_json::to_value(error).unwrap()), "{published}");
    }

    /// A package no root loads is analyzed as a package: its `@` names are
    /// names and its preamble commands raise nothing.
    #[test]
    fn a_package_no_root_loads_is_its_own_run() {
        if !crate::support::installed() {
            return;
        }
        let sty = "\\ProvidesPackage{mine}\n\\newif\\ifmy@draft\n\\DeclareOption{draft}{\\my@drafttrue}\n\\ProcessOptions\\relax\n";
        let dir = crate::support::tmp_root().join("satex-lsp-unloaded-package");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let main = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
        std::fs::write(dir.join("main.tex"), main).unwrap();
        std::fs::write(dir.join("mine.sty"), sty).unwrap();
        let mut server = serve(&dir, true);
        let (_, published) = open_file(&mut server, &dir, "mine.sty");
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
        let text = published.to_string();
        assert!(!text.contains("only in preamble") && !text.contains("undefined-control-sequence"), "{text}");
    }

    /// A package named as the root is analyzed as a package even where a document in the folder never reads it
    /// (the playground's example after a restart was marked "No root document reads this file").
    #[test]
    fn a_package_named_as_the_root_is_no_orphan() {
        if !crate::support::installed() {
            return;
        }
        let dir = crate::support::tmp_root().join("satex-lsp-root-package");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let main = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n% \\usepackage{mine}\n";
        std::fs::write(dir.join("main.tex"), main).unwrap();
        std::fs::write(dir.join("mine.sty"), "\\ProvidesPackage{mine}\n").unwrap();
        let args = ["--set", "limits.seconds=0", "-f", "mine.sty"];
        let mut server = Server::start_with(&crate::support::test_cache(), &dir, &args);
        let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
        server.response(id);
        server.notify("initialized", json!({}));
        let (_, published) = open_file(&mut server, &dir, "mine.sty");
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!published.to_string().contains("unreachable-file"), "{published}");
    }

    /// A package the root loads is read with `@` a letter, so completion in it uses that file's letters at the
    /// caret, not the root's: `\\my@` offers the package's `\\my@a`. Pins `letters_at` being asked of the main
    /// file only.
    #[test]
    fn a_loaded_package_completes_its_at_names() {
        if !crate::support::installed() {
            return;
        }
        let main = "\\documentclass{article}\n\\usepackage{mine}\n\\begin{document}\nx\n\\end{document}\n";
        let sty = "\\ProvidesPackage{mine}\n\\def\\my@a{a}\n\\my@\n";
        let (mut server, uri, dir) =
            project_with("sty-letters", &[("main.tex", main), ("mine.sty", sty)], "mine.sty", true);
        let items = super::complete(&mut server, &uri, 2, 4);
        assert!(super::labels(&items).contains(&"my@a"), "{:?}", super::labels(&items));
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A root emptied (Ctrl+A, Backspace) is no document for a while, so no root reads it. Written again it is its
    /// own root. Pins the playground flagging the root "No root document reads this file" (unreachable-file)
    /// for good after clearing and pasting (user 2026-11-21, u-root-from-scratch).
    #[test]
    fn a_root_cleared_and_written_again_is_no_orphan() {
        let main = format!("{PRELUDE}Hi there.\n");
        let (mut server, uri, dir) = project("refill", &[("main.tex", &main)], "main.tex");
        for (version, text) in [(2, String::new()), (3, main.clone())] {
            server.notify(
                "textDocument/didChange",
                json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text }] }),
            );
            let published = server.published();
            if version == 3 {
                assert!(!published.to_string().contains("unreachable-file"), "{published}");
            }
        }
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_input_file_is_read_through_its_root() {
        let main = format!("{PRELUDE}\\def\\greet#1{{Hello, #1!}}\n\\input{{chap}}\n");
        let (mut server, uri, dir) =
            project("input", &[("main.tex", &main), ("chap.tex", "\\greet{world}\n")], "chap.tex");
        assert_eq!(greet_defined_in(&mut server, &uri), fixture_uri(&dir.join("main.tex")));
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A root whose run never reaches the file (here it ends first) still
    /// lends it its preamble: the file is read after it, so what the
    /// preamble defines is defined there.
    #[test]
    fn an_input_no_root_reaches_is_read_after_its_root_s_preamble() {
        let main = "\\documentclass{article}\n\\newcommand\\greet[1]{Hello, #1!}\n\\begin{document}\nx\n\\end{document}\n\\input{chap}\n";
        let (mut server, uri, dir) =
            project_with("unreached", &[("main.tex", main), ("chap.tex", "\\greet{world}\n")], "chap.tex", true);
        assert_eq!(greet_defined_in(&mut server, &uri), fixture_uri(&dir.join("main.tex")));
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `satex/query` answers from the open buffer's analysis, not the
    /// file on disk: the playground's explain panel asks it on hover.
    #[test]
    fn a_query_answers_from_the_open_buffer() {
        let main = format!("{PRELUDE}\\def\\greet{{disk}}\n");
        let (mut server, uri, dir) = project("query", &[("main.tex", &main)], "main.tex");
        let text = format!("{PRELUDE}\\def\\greet{{buffer}}\n");
        server.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": text }] }),
        );
        let file = dir.join("main.tex").display().to_string();
        let request = json!({ "file": file, "queries": [{ "type": "explain", "names": ["\\greet"] }] });
        let id =
            server.request("workspace/executeCommand", json!({ "command": "satex/query", "arguments": [request] }));
        let reply = server.response(id);
        assert!(reply["result"][0].to_string().contains("buffer"), "{reply}");
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A query about a root no buffer shows (the playground's outline while an included file is open) is
    /// answered from the run of the open buffers' texts, resumed from a checkpoint after an edit. Pins the
    /// outline's query, which ran the whole preamble again after every edit in an included file and answered
    /// from the file on disk while the edit waited.
    #[test]
    fn a_query_about_the_root_answers_from_the_included_file_s_run() {
        if !crate::support::installed() {
            return;
        }
        let main = "\\documentclass{article}\n\\begin{document}\n\\input{chap}\n\\end{document}\n";
        let (mut server, uri, dir) =
            project_with("root-query", &[("main.tex", main), ("chap.tex", "\\label{disk}\n")], "chap.tex", true);
        server.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": "\\label{buffer}\n" }] }),
        );
        let request =
            json!({ "file": dir.join("main.tex").display().to_string(), "queries": [{ "type": "occurrences" }] });
        let id =
            server.request("workspace/executeCommand", json!({ "command": "satex/query", "arguments": [request] }));
        let reply = server.response(id);
        server.shutdown();
        assert!(reply["result"][0].to_string().contains("buffer"), "{reply}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An answer about a document is of the texts as they stand, those of the open files it reads included.
    /// Pins a query about the open root right after a key in its open included file: the key's run still waited for
    /// the debounce, and the answer came from the run before it.
    #[test]
    fn a_query_about_the_open_root_sees_an_edit_waiting_in_an_included_file() {
        if !crate::support::installed() {
            return;
        }
        let main = "\\documentclass{article}\n\\begin{document}\n\\input{chap}\n\\end{document}\n";
        let (mut server, _, dir) =
            project_with("root-waiting", &[("main.tex", main), ("chap.tex", "\\label{disk}\n")], "main.tex", true);
        let (uri, _) = open_file(&mut server, &dir, "chap.tex");
        for (n, key) in ["one", "two", "three"].into_iter().enumerate() {
            let text = format!("\\label{{{key}}}\n");
            server.notify(
                "textDocument/didChange",
                json!({ "textDocument": { "uri": uri, "version": n + 2 }, "contentChanges": [{ "text": text }] }),
            );
            let request =
                json!({ "file": dir.join("main.tex").display().to_string(), "queries": [{ "type": "occurrences" }] });
            let id =
                server.request("workspace/executeCommand", json!({ "command": "satex/query", "arguments": [request] }));
            let reply = server.response(id);
            assert!(reply["result"][0].to_string().contains(key), "{key}: {reply}");
        }
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Spaces before the first command move its finding. The run ended inside the first line (`\bye`), which
    /// counted as a line no read reached. Pins a finding left at the line's start.
    #[test]
    fn spaces_before_the_first_command_move_its_finding() {
        if !crate::support::installed() {
            return;
        }
        let (mut server, uri, dir) = project_with("first-line", &[("main.tex", "\\nope \\bye\n")], "main.tex", true);
        let start = json!({ "line": 0, "character": 0 });
        server.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": 2 },
                "contentChanges": [{ "range": { "start": start, "end": start }, "text": "    " }] }),
        );
        let found = loop {
            let said = server.published();
            if said["params"]["version"] == 2 && !provisional(&said) {
                break said;
            }
        };
        let all = found["params"]["diagnostics"].as_array().unwrap();
        let nope = all.iter().find(|d| d["message"].as_str().is_some_and(|m| m.contains("nope"))).unwrap();
        assert_eq!((&nope["range"]["start"]["character"], &nope["range"]["end"]["character"]), (&json!(4), &json!(9)));
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An edit in an included file moves what the root's open tab points at: the next answer comes from the
    /// run after the edit, though the root's text is the same. Pins a definition given at its old place after
    /// lines were added above it, until the root was edited.
    #[test]
    fn an_open_root_answers_from_the_run_of_the_included_file_s_edit() {
        if !crate::support::installed() {
            return;
        }
        let main = "\\documentclass{article}\n\\input{part}\n\\begin{document}\n\\hello\n\\end{document}\n";
        let files = [("main.tex", main), ("part.tex", "\\newcommand{\\hello}{Hi}\n")];
        let (mut server, root, dir) = project_with("root-beside", &files, "main.tex", true);
        let (part, _) = open_file(&mut server, &dir, "part.tex");
        let defined = |server: &mut Server| {
            let id = server.request(
                "textDocument/definition",
                json!({ "textDocument": { "uri": root }, "position": { "line": 3, "character": 2 } }),
            );
            server.response(id)["result"][0]["range"]["start"]["line"].clone()
        };
        assert_eq!(defined(&mut server), 0);
        for (version, text, line) in [
            (2, "\n\n\n\\newcommand{\\hello}{Hi}\n", json!(3)),
            (3, "\n\\newcommand{\\hello}{Hi}\n", json!(1)),
            (4, "\n", Value::Null),
        ] {
            server.notify(
                "textDocument/didChange",
                json!({ "textDocument": { "uri": part, "version": version }, "contentChanges": [{ "text": text }] }),
            );
            // the edit's run is over once its findings are there
            while server.published()["params"]["version"] != version {}
            assert_eq!(defined(&mut server), line, "after the edit to {text:?}");
        }
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The playground's trace of a call: `\begin{document}` after a package,
    /// one there and one missing, still runs and records its steps.
    #[test]
    fn a_trace_of_begin_document_records_its_steps() {
        for package in ["xcolor", "nosuchpackage"] {
            let main = format!(
                "\\documentclass{{article}}\n\\usepackage{{{package}}}\n\\begin{{document}}\nx\n\\end{{document}}\n"
            );
            let (mut server, _, dir) = project_with("trace-begin", &[("main.tex", &main)], "main.tex", true);
            let line = main.lines().position(|l| l.starts_with("\\begin{document}")).unwrap() + 1;
            let config = json!({ "trace": "true", "trace_document_only": "false", "trace_lines": format!("[{line}, {line}]"),
                                 "trace_col": "1", "trace_file": "main.tex" });
            let request = json!({ "file": dir.join("main.tex").display().to_string(), "config": config, "queries": [{ "type": "trace" }] });
            let id =
                server.request("workspace/executeCommand", json!({ "command": "satex/query", "arguments": [request] }));
            let reply = server.response(id);
            let records = reply["result"][0]["records"].as_array().cloned().unwrap_or_default();
            assert!(records.len() > 1, "{package}: {reply}");
            server.shutdown();
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// The trace widget's trace of a line runs from the open run's last checkpoint before it and records what
    /// a run from the start records, but for each step's number in the whole run: the open run counted none, and a wrong
    /// one would name another step to `--steps` (39 for step 62531 once). Pins opening the trace, which ran the whole
    /// preamble again (14 s in the browser on the thesis example).
    #[test]
    fn a_trace_from_a_checkpoint_is_the_trace_from_the_start() {
        if !crate::support::installed() {
            return;
        }
        let body: String = (0..40).map(|i| format!("\\twice{{line {i}}}\n")).collect();
        let main = format!(
            "\\documentclass{{article}}\n\\newcommand\\twice[1]{{#1#1}}\n\\begin{{document}}\n{body}\\twice{{traced}}\n\\end{{document}}\n"
        );
        let (mut server, _, dir) = project_with("trace-checkpoint", &[("main.tex", &main)], "main.tex", true);
        let line = main.lines().position(|l| l.contains("traced")).unwrap() + 1;
        let config = json!({ "trace": "true", "trace_document_only": "false", "trace_lines": format!("[{line}, {line}]"),
                             "trace_col": "1", "trace_file": "main.tex" });
        let request = json!({ "file": dir.join("main.tex").display().to_string(), "config": config, "queries": [{ "type": "trace" }] });
        let id =
            server.request("workspace/executeCommand", json!({ "command": "satex/query", "arguments": [request] }));
        let reply = server.response(id);
        let said = server.shutdown();
        assert!(said.contains("trace from the checkpoint at"), "{said}");
        let fresh = {
            use std::io::Write;
            let mut child = crate::support::satex()
                .env("SATEX_CACHE", crate::support::test_cache())
                .args(["--set", "limits.seconds=0", "query", "--request", "-"])
                .current_dir(&dir)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(request.to_string().as_bytes()).unwrap();
            serde_json::from_slice::<Value>(&child.wait_with_output().unwrap().stdout).unwrap()
        };
        let records = &reply["result"][0]["records"];
        assert!(records.as_array().is_some_and(|r| r.iter().any(|e| e["arguments"] == json!(["traced"]))), "{reply}");
        assert!(records.as_array().unwrap().iter().all(|r| r["index"].is_null()), "{records}");
        let mut from_start = fresh[0]["records"].clone();
        for r in from_start.as_array_mut().unwrap() {
            assert!(r["index"].is_u64(), "{r}");
            r["index"] = Value::Null;
        }
        assert_eq!(records, &from_start);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `a.tex` names the file but does not read it; of `b.tex` and `c.tex`,
    /// which both read it, the likelier one answers, and keeps answering.
    #[test]
    fn of_two_roots_sharing_a_file_the_one_seen_reading_it_answers() {
        let a = format!("{PRELUDE}% \\input{{shared}}\n\\def\\greet#1{{a}}\n");
        let b = format!("{PRELUDE}\\def\\greet#1{{b}}\n\\input{{shared}}\n");
        let c = format!("{PRELUDE}\\def\\greet#1{{c}}\n\\input{{shared}}\n");
        let files = [("a.tex", a.as_str()), ("b.tex", &b), ("c.tex", &c), ("shared.tex", "\\greet{world}\n")];
        let (mut server, uri, dir) = project("shared", &files, "shared.tex");
        let b_uri = fixture_uri(&dir.join("b.tex"));
        assert_eq!(greet_defined_in(&mut server, &uri), b_uri);
        server.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": "\\greet{you}\n" }] }),
        );
        server.published();
        assert_eq!(greet_defined_in(&mut server, &uri), b_uri);
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A part a package inputs by a name with a parameter
    /// (`\input{parts-#1.code}`) is read through the document that loads
    /// the package, not as a document of its own.
    #[test]
    fn a_package_part_is_read_through_the_document_using_the_package() {
        let main = format!("{PRELUDE}\\input{{parts.sty}}\n");
        let sty = "\\def\\greet#1{Hello, #1!}\n\\def\\load#1{\\input{parts-#1.code}}\n\\load{one}\n";
        let files = [("main.tex", main.as_str()), ("parts.sty", sty), ("parts-one.code", "\\greet{world}\n")];
        let (mut server, uri, dir) = project("parts", &files, "parts-one.code");
        assert_eq!(greet_defined_in(&mut server, &uri), fixture_uri(&dir.join("parts.sty")));
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Without a document that reads it, a package's part is read after
    /// the package is loaded, as its own code.
    #[test]
    fn a_package_part_without_a_document_is_read_after_its_package() {
        if !crate::support::installed() {
            return;
        }
        let sty = "\\ProvidesPackage{parts}\n\\def\\greet#1{Hello, #1!}\n\\def\\load#1{\\input{parts-#1.code}}\n";
        let files = [("parts.sty", sty), ("parts-one.code", "\\greet{world}\n")];
        let (mut server, uri, dir) = project("partsonly", &files, "parts-one.code");
        assert_eq!(greet_defined_in(&mut server, &uri), fixture_uri(&dir.join("parts.sty")));
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_magic_root_comment_wins() {
        let b = format!("{PRELUDE}\\def\\greet#1{{b}}\n\\input{{shared}}\n");
        let c = format!("{PRELUDE}\\def\\greet#1{{c}}\n\\input{{shared}}\n");
        let shared = "% !TeX root = c.tex\n\\greet{world}\n";
        let files = [("b.tex", b.as_str()), ("c.tex", &c), ("shared.tex", shared)];
        let (mut server, uri, dir) = project("magic", &files, "shared.tex");
        assert_eq!(greet_defined_in(&mut server, &uri), fixture_uri(&dir.join("c.tex")));
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The same text sent again runs nothing: no diagnostics arrive before
    /// the answer to a request sent after the debounce.
    #[test]
    fn the_same_text_again_does_not_run_again() {
        let main = format!("{PRELUDE}\\def\\greet#1{{Hello, #1!}}\n\\def\\unused{{}}\n");
        let (mut server, uri, dir) = project("same", &[("main.tex", &main)], "main.tex");
        let change = |server: &mut Server, version: i64, text: &str| {
            server.notify(
                "textDocument/didChange",
                json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text }] }),
            )
        };
        // no run: at most the last run's findings again, now of the newest version
        let mut last: Option<Value> = None;
        let mut quiet = |server: &mut Server, newest: i64| {
            std::thread::sleep(Duration::from_millis(800));
            let id = server.request("textDocument/documentSymbol", json!({ "textDocument": { "uri": uri } }));
            loop {
                let msg = server.read();
                if msg["method"] == "textDocument/publishDiagnostics" {
                    assert_eq!(msg["params"]["version"], newest, "ran again: {msg:?}");
                    let found = &msg["params"]["diagnostics"];
                    assert!(last.as_ref().is_none_or(|l| l == found), "ran again: {msg:?}");
                    last = Some(found.clone());
                }
                if msg["id"] == id {
                    break;
                }
            }
        };
        for version in 2..5 {
            change(&mut server, version, &main);
        }
        quiet(&mut server, 4);
        // An edit and its undo before the debounce ends: the text analyzed.
        change(&mut server, 5, "% edited\n");
        change(&mut server, 6, &main);
        quiet(&mut server, 6);
        change(&mut server, 7, "% edited\n");
        server.published();
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Keys complete inside a key list: a `/path` lists the keys under it, and a
/// command that hands its argument to `\pgfkeys` offers its family's keys.
#[test]
fn completion_offers_keys_in_key_lists() {
    let text = "\\documentclass{article}\n\\usepackage{pgfkeys}\n\\pgfkeys{/demo/.is family, /demo,\n  width/.initial=2cm,\n  mode/.is choice, mode/fast/.code={}, mode/safe/.code={},\n}\n\\newcommand\\demo[1]{\\pgfkeys{/demo/.cd,#1}}\n\\begin{document}\n\\pgfkeys{/demo/}\n\\demo{}\n\\demo{width=1cm}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("keys", text);
    let paths = complete(&mut server, &uri, 8, 15);
    assert!(labels(&paths).contains(&"/demo/width"), "{:?}", labels(&paths));
    assert!(labels(&paths).contains(&"/demo/mode"), "{:?}", labels(&paths));
    let family = complete(&mut server, &uri, 9, 6);
    assert!(labels(&family).contains(&"width"), "{:?}", labels(&family));
    // Subkeys come a few levels deep, to be found by any part of their path.
    assert!(labels(&paths).contains(&"/demo/mode/fast"), "{:?}", labels(&paths));
    assert!(labels(&family).contains(&"mode/safe"), "{:?}", labels(&family));
    std::fs::remove_dir_all(dir).ok();
}

/// Inside `\cite{` the databases' entries are offered, found by a word of
/// the title as well as by key, with author and year beside the key.
#[test]
fn citation_keys_come_from_the_databases() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\cite{}\n\\bibliography{refs}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("cite", text);
    std::fs::write(
        dir.join("refs.bib"),
        "@article{knuth84, author = {Donald E. Knuth}, title = {Literate Programming}, year = 1984}\n",
    )
    .unwrap();
    let items = complete(&mut server, &uri, 2, 6);
    let entry = items.iter().find(|i| i["label"] == "knuth84").unwrap_or_else(|| panic!("{:?}", labels(&items)));
    assert_eq!(entry["detail"], "Knuth (1984)");
    assert!(entry["filterText"].as_str().unwrap_or_default().contains("Literate Programming"), "{entry}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Which argument names an entry is what the command does with it, not its name: natbib's `\citep`, never called yet,
/// completes the keys, and `\citestyle`, which names a style, does not. Any defined name with "cite" in it did.
#[test]
fn a_style_command_named_after_citing_completes_no_keys() {
    if !crate::support::installed_file_has("natbib.sty", "") {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{natbib}\n\\begin{document}\n\\citep{}\n\\citestyle{}\n\\bibliography{refs}\n\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-citestyle-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), text).unwrap();
    // there before the run, which keeps the entries it read
    std::fs::write(dir.join("refs.bib"), "@article{knuth84, author = {Donald E. Knuth}, title = {T}, year = 1984}\n")
        .unwrap();
    let mut server = serve(&dir, true);
    let (uri, _) = open_file(&mut server, &dir, "main.tex");
    assert!(labels(&complete(&mut server, &uri, 3, 7)).contains(&"knuth84"));
    assert!(!labels(&complete(&mut server, &uri, 4, 11)).contains(&"knuth84"));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// What an argument is comes with the command ([`satex::analysis::roles`]): a
/// wrapper that hands its first argument to `\ref` behind a prefix
/// completes labels there, without the prefix, and not in its second.
#[test]
fn a_ref_wrapper_completes_labels_in_its_reference_argument_only() {
    let text = "\\documentclass{article}\n\\newcommand\\secref[2]{#2 \\ref{sec:#1}}\n\\begin{document}\n\\section{A}\\label{sec:intro}\n\\secref{}{}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("refwrap", text);
    let first = complete(&mut server, &uri, 4, 8);
    assert!(labels(&first).contains(&"intro"), "{:?}", labels(&first));
    let second = complete(&mut server, &uri, 4, 10);
    assert!(!labels(&second).iter().any(|l| l.contains("intro")), "{:?}", labels(&second));
    std::fs::remove_dir_all(dir).ok();
}

/// A `\ref` the document redefined is what its new body says: no labels.
#[test]
fn a_redefined_ref_completes_no_labels() {
    let text = "\\documentclass{article}\n\\renewcommand\\ref[1]{#1}\n\\begin{document}\n\\section{A}\\label{intro}\n\\ref{}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("refnew", text);
    let items = complete(&mut server, &uri, 4, 5);
    assert!(!labels(&items).contains(&"intro"), "{:?}", labels(&items));
    std::fs::remove_dir_all(dir).ok();
}

/// What TeX reads each argument as ([`satex::analysis::roles::Ty`]) comes with the
/// signature: the hover lists it per argument, the signature help per
/// parameter.
#[test]
fn hover_and_signature_help_show_argument_types() {
    let text = "\\documentclass{article}\n\\newlength\\mylen\n\\newcommand\\setw[1]{\\setlength{\\mylen}{#1}}\n\\begin{document}\n\\setw{3pt}\n\\setw{1em}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("types", text);
    let id = server.request(
        "textDocument/signatureHelp",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 5, "character": 7 } }),
    );
    let help = server.response(id)["result"].clone();
    assert_eq!(help["signatures"][0]["parameters"][0]["documentation"], "glue", "{help}");
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 4, "character": 2 } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(hover.contains("- `⟨arg1⟩` glue"), "{hover}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A command's hover says what the call at the cursor typesets, under the
/// signature: other calls belong to their own hovers.
#[test]
fn hover_shows_what_the_call_typesets() {
    let text = "\\documentclass{article}\n\\newcommand\\hi[1]{Hello #1}\n\\begin{document}\nGar\\c{c}on \\hi{you}.\n\\hi{me} \\hi{you}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("typesets", text);
    let hover = |server: &mut Server, character: u32| {
        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": 3, "character": character } }),
        );
        server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string()
    };
    let hi = hover(&mut server, 12);
    assert!(hi.contains("**Typesets `Hello you` here**") && !hi.contains("Hello me"), "{hi}");
    assert!(hi.find("`\\hi") < hi.find("Typesets"), "the signature leads: {hi}");
    let c = hover(&mut server, 4);
    assert!(c.contains("Typesets `") && c.contains(" here**"), "{c}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// After an edit, a call's hover says what the new run typesets, not what
/// the run before set.
#[test]
fn a_call_hover_follows_the_edit() {
    let text = "\\documentclass{article}\n\\begin{document}\nSee \\ref{a}.\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("typesets-edit", text);
    let hover = |server: &mut Server| {
        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": 2, "character": 6 } }),
        );
        server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string()
    };
    let before = hover(&mut server);
    assert!(before.contains("Typesets `??`"), "{before}");
    let labelled = text.replace("\\begin{document}\n", "\\begin{document}\n\\section{A}\\label{a}\n");
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": labelled }] }),
    );
    server.published();
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 3, "character": 6 } }),
    );
    let after = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(after.contains("Typesets `1`"), "{after}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

const BIB: &str = "@book{lamport94,\n  title = {{\\LaTeX}: A System},\n  year = 1994,\n}\n\n@\n\n@article{k,\n  \n  title = {x \\},\n}\n";

/// A `.bib` file the document reads, opened beside it.
fn open_bib(tag: &str) -> (Server, String, std::path::PathBuf) {
    let text = "\\documentclass{article}\n\\begin{document}\nSee \\cite{lamport94}.\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n";
    let (mut server, _, _, dir) = open_loaded(tag, text);
    std::fs::write(dir.join("refs.bib"), BIB).unwrap();
    let (uri, _) = open_file(&mut server, &dir, "refs.bib");
    (server, uri, dir)
}

/// A command in a `.bib` field hovers as it does in a `.tex` file.
#[test]
fn hover_works_in_a_bib_field() {
    let (mut server, uri, dir) = open_bib("bibhover");
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 14 } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(hover.contains("LaTeX"), "{hover}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// After `@` the entry types of the bibliography style, inside an entry its fields.
#[test]
fn completion_in_a_bib_file_offers_types_and_fields() {
    let (mut server, uri, dir) = open_bib("bibcomplete");
    let types = complete(&mut server, &uri, 5, 1);
    assert!(["article", "book", "inproceedings"].iter().all(|t| labels(&types).contains(t)), "{:?}", labels(&types));
    let fields = complete(&mut server, &uri, 8, 2);
    assert!(["author", "title", "year"].iter().all(|t| labels(&fields).contains(t)), "{:?}", labels(&fields));
    let commands = complete(&mut server, &uri, 9, 14);
    assert!(labels(&commands).contains(&"cite"), "{:?}", labels(&commands));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A command with several definitions shows the one in force at the cursor,
/// the others folded under a heading; each usage line carries its own types.
#[test]
fn hover_shows_the_active_definition_and_folds_the_others() {
    let text = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("active", text);
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 0, "character": 4 } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    let (main, more) = hover.split_once("#### More definitions").unwrap_or((&hover, ""));
    assert!(main.contains(": preamble"), "{hover}");
    assert!(main.contains("- `⟨arg1⟩` options") && main.contains("- `⟨arg2⟩` class (.cls)"), "{hover}");
    assert!(more.contains(": document") && !more.contains(": preamble"), "{hover}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A name set anew in each of many environments (a loop's variable) has as many meanings. The hover shows
/// a few and counts the rest, for `explain` to list.
/// Set anew in one kind of environment they are one chain of definitions. Either way the value where the cursor is
/// leads.
/// Bugs pinned: the hover on a `\\foreach` variable built a card per value: seconds, and 112 KB. The card kept for a name
/// answered every place, so each `\\each` showed the last value.
#[test]
fn a_hover_counts_the_meanings_it_does_not_show() {
    for (name, envs, counted) in
        [("meanings", ["center", "quote"], "26 more meanings"), ("meaning", ["center"; 2], "+28 earlier")]
    {
        let set = |n: usize| format!("\\begin{{{0}}}\\def\\each{{value {n}}}\\each\\end{{{0}}}\n", envs[n % 2]);
        let set: String = (0..30).map(set).collect();
        let text = format!("\\documentclass{{article}}\n\\begin{{document}}\n{set}\\end{{document}}\n");
        let (mut server, uri, _, dir) = open_loaded(name, &text);
        // the last one first: its card is not the answer for the others
        for (line, value) in [(31, "`value 29`"), (5, "`value 3`")] {
            let id = server.request(
                "textDocument/hover",
                json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": 20 } }),
            );
            let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
            let leads = hover.split("#### ").next().unwrap_or_default();
            assert!(leads.contains(value), "{hover}");
            assert!(hover.contains(counted) || line == 31, "{hover}");
            assert!(hover.len() < 8000, "{} bytes", hover.len());
        }
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// What a quantity is, from the knowledge base, under the hover of a command
/// that reads one; the completion detail of a command carries the types.
#[test]
fn hover_explains_quantities_and_completion_types_arguments() {
    let text = "\\documentclass{article}\n\\newlength\\mylen\n\\begin{document}\n\\setlength{\\mylen}{3pt}\n\\setle\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("about", text);
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 3, "character": 3 } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(hover.contains("#### About *glue*") && hover.contains("plus"), "{hover}");
    let items = complete(&mut server, &uri, 4, 6);
    let detail = items.iter().find(|i| i["label"] == "setlength").and_then(|i| i["detail"].as_str());
    assert!(detail.is_some_and(|d| d.contains("{⟨skip register⟩}{⟨glue⟩}")), "{detail:?}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The style a `\bibliographystyle` names is hovered with what it does.
#[test]
fn hover_shows_the_bibliography_style() {
    let text = "\\documentclass{article}\n\\begin{document}\nx\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("bst", text);
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 3, "character": 20 } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(hover.contains("BibTeX style") && hover.contains("sorted by author"), "{hover}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// biblatex's `citestyle=` is hovered with its `.cbx`, not a `.bbx` that does not exist.
#[test]
fn hover_shows_the_citation_style_file() {
    let text = "\\documentclass{article}\n\\usepackage[citestyle=numeric-comp,bibstyle=authoryear]{biblatex}\n\\begin{document}\nx\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("blxcite", text);
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 26 } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(hover.contains("numeric-comp.cbx") && !hover.contains("numeric-comp.bbx"), "{hover}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// biblatex's `style=` option is hovered like a BibTeX style.
#[test]
fn hover_shows_the_biblatex_style() {
    let text = "\\documentclass{article}\n\\usepackage[style=authoryear]{biblatex}\n\\addbibresource{refs.bib}\n\\begin{document}\nx\n\\printbibliography\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("blxstyle", text);
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 22 } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(hover.contains("biblatex style") && hover.contains("author-year"), "{hover}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file argument completes the files of its extension, those that start
/// with what is typed first: the project's databases, the installation's styles.
#[test]
fn file_arguments_complete_their_files_by_extension() {
    let text = "\\documentclass{article}\n\\begin{document}\nx\n\\bibliographystyle{pl}\n\\bibliography{re}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("bibfiles", text);
    for name in ["refs", "rest", "other"] {
        std::fs::write(dir.join(format!("{name}.bib")), "").unwrap();
    }
    let bibs = complete(&mut server, &uri, 4, 16);
    assert!(["refs", "rest"].iter().all(|n| labels(&bibs).contains(n)), "{:?}", labels(&bibs));
    assert!(prefix_first(&bibs, "re"), "{:?}", labels(&bibs));
    let styles = complete(&mut server, &uri, 3, 21);
    assert!(labels(&styles).contains(&"plain"), "{:?}", labels(&styles));
    assert!(prefix_first(&styles, "pl"), "{:?}", labels(&styles));
    server.shutdown();
    let blx =
        "\\documentclass{article}\n\\usepackage[style=authoryear]{biblatex}\n\\begin{document}\nx\n\\end{document}\n";
    let (mut server, uri, _, dir2) = open_loaded("bbxfiles", blx);
    let bbx = complete(&mut server, &uri, 1, 20);
    assert!(["authoryear", "authortitle"].iter().all(|n| labels(&bbx).contains(n)), "{:?}", labels(&bbx));
    assert!(prefix_first(&bbx, "au"), "{:?}", labels(&bbx));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

/// Whether the items whose label starts with `typed` all come before the others (found by a part or a typo).
fn prefix_first(items: &[Value], typed: &str) -> bool {
    let starts = |i: &Value| i["label"].as_str().is_some_and(|l| l.starts_with(typed));
    let first_other = items.iter().position(|i| !starts(i)).unwrap_or(items.len());
    first_other > 0 && items[first_other..].iter().all(|i| !starts(i))
}

/// An installed package completes with its date and version, as its
/// identification line says, and a link to its documentation.
#[test]
fn packages_complete_with_their_version_and_documentation() {
    let Ok(path) = satex::project::paths::which("kpsewhich").map_err(|_| ()).and_then(|k| {
        let out = std::process::Command::new(k).arg("amsmath.sty").output().map_err(|_| ())?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }) else {
        return;
    };
    let text =
        "\\documentclass{article}\n\\usepackage{amsm}\n\\usepackage{fonts}\n\\begin{document}\nx\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("pkgversions", text);
    let items = complete(&mut server, &uri, 1, "\\usepackage{amsm".len() as u32);
    let amsmath = items.iter().find(|i| i["label"] == "amsmath").cloned().unwrap_or_default();
    // the date the file names in `\ProvidesPackage{amsmath}[…]`
    let source = std::fs::read_to_string(&path).unwrap_or_default();
    let date =
        source.split("\\ProvidesPackage{amsmath}[").nth(1).and_then(|r| r.split_whitespace().next()).unwrap_or("?");
    assert!(amsmath["detail"].as_str().is_some_and(|d| d.contains(date)), "{amsmath}");
    assert!(amsmath["documentation"].to_string().contains("ctan.org/pkg/amsmath"), "{amsmath}");
    assert!(!amsmath["detail"].to_string().contains("needs"), "{amsmath}");
    // fontspec says it "requires either XeTeX or LuaTeX": under pdfTeX it says so, and comes last
    // among the names that start with what was typed
    let items = complete(&mut server, &uri, 2, "\\usepackage{fonts".len() as u32);
    let items: Vec<Value> =
        items.into_iter().filter(|i| i["label"].as_str().is_some_and(|l| l.starts_with("fonts"))).collect();
    let needs = |i: &Value| i["detail"].as_str().is_some_and(|d| d.contains("needs XeTeX or LuaTeX"));
    if let Some(at) = items.iter().position(|i| i["label"] == "fontspec") {
        assert!(needs(&items[at]), "{}", items[at]);
        assert!(items[at..].iter().all(needs), "{:?}", labels(&items));
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A library argument completes the library names the installation has:
/// the run saw `\\usetikzlibrary{calc}` load `tikzlibrarycalc.code.tex`, so
/// its argument names what stands between that prefix and suffix.
#[test]
fn library_arguments_complete_their_libraries() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{tikz}\n\\usetikzlibrary{calc,posi}\n\\begin{document}\nx\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("libraries", text);
    let items = complete(&mut server, &uri, 2, "\\usetikzlibrary{calc,posi".len() as u32);
    assert!(labels(&items).contains(&"positioning"), "{:?}", labels(&items));
    assert!(labels(&items).iter().all(|l| l.starts_with("posi")), "{:?}", labels(&items));
    // each says the file it loads, never the pattern its name stands in
    let detail = items.iter().find(|i| i["label"] == "positioning").map(|i| i["detail"].clone());
    assert_eq!(detail, Some("tikzlibrarypositioning.code.tex".into()), "{items:?}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
    // the first call, empty: what the argument loads is known all the same, no pgf keys
    let text =
        "\\documentclass{article}\n\\usepackage{tikz}\n\\usetikzlibrary{}\n\\begin{document}\nx\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("libraries-empty", text);
    let items = complete(&mut server, &uri, 2, "\\usetikzlibrary{".len() as u32);
    assert!(labels(&items).contains(&"positioning"), "{:?}", labels(&items));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A value the run writes into a build file another tool reads takes that
/// tool's input type: biblatex's `\addbibresource` and a user wrapper of
/// `\bibliography` complete databases, with no command named.
#[test]
fn databases_complete_by_the_build_file_they_reach() {
    let wrap = "\\documentclass{article}\n\\newcommand\\mybib[1]{\\bibliography{#1}}\n\\begin{document}\nx\n\\mybib{re}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("bibwrap", wrap);
    std::fs::write(dir.join("refs.bib"), "").unwrap();
    let items = complete(&mut server, &uri, 4, 9);
    assert!(labels(&items).contains(&"refs"), "{:?}", labels(&items));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
    if !crate::support::installed() {
        return;
    }
    let blx = "\\documentclass{article}\n\\usepackage{biblatex}\n\\addbibresource{re}\n\\begin{document}\nx\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("bibresource", blx);
    std::fs::write(dir.join("refs.bib"), "").unwrap();
    let items = complete(&mut server, &uri, 2, 18);
    assert!(labels(&items).iter().any(|l| l.starts_with("refs")), "{:?}", labels(&items));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Files of two kinds join to a file of no kind, and a file is a name.
#[test]
fn file_kinds_join_to_a_file() {
    use satex::analysis::roles::{FileKind as F, KeyKind as K, Ty};
    assert_eq!(Ty::File(F::Bib).join(Ty::File(F::Tex)), Ty::File(F::Any));
    assert_eq!(Ty::File(F::Bib).join(Ty::File(F::Bib)), Ty::File(F::Bib));
    assert_eq!(Ty::File(F::Bib).join(Ty::Key(K::Any)), Ty::Name);
    assert_eq!(Ty::Key(K::Label).join(Ty::Key(K::Cite)), Ty::Key(K::Any));
    assert_eq!(Ty::Key(K::Label).to_string(), "label");
    assert!(Ty::File(F::Bst).leq(Ty::File(F::Any)));
    assert_eq!(Ty::File(F::Bib).to_string(), "bibliography database (.bib)");
    assert_eq!(Ty::File(F::Any).to_string(), "file");
}

/// A reference takes labels, a citation takes entries: the signature says
/// which, and neither completion offers the other's keys.
#[test]
fn keys_are_labels_or_citations() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{sec:intro}\\cite{a} \\ref{} \\cite{}\n\\begin{thebibliography}{9}\\bibitem{knuth} K.\\end{thebibliography}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("keykinds", text);
    let at = text.lines().nth(2).unwrap();
    let col = |pat: &str| (at.find(pat).unwrap() + pat.len()) as u32;
    let refs = complete(&mut server, &uri, 2, col("\\ref{"));
    assert!(labels(&refs).contains(&"sec:intro") && !labels(&refs).contains(&"knuth"), "{:?}", labels(&refs));
    let cites = complete(&mut server, &uri, 2, col("\\ref{} \\cite{"));
    assert!(labels(&cites).contains(&"knuth") && !labels(&cites).contains(&"sec:intro"), "{:?}", labels(&cites));
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 2, "character": col("\\ref") - 2 } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(hover.contains("- `⟨arg1⟩` label") && hover.contains("#### About *label*"), "{hover}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file argument leads to its file: the `\input` to `.tex`, the database
/// to `.bib`, by the argument's type and not the command's name.
#[test]
fn definition_on_a_file_argument_opens_the_file() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\bibliography{refs}\n\\input{chapter}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("filedef", text);
    std::fs::write(dir.join("chapter.tex"), "x\n").unwrap();
    std::fs::write(dir.join("refs.bib"), "").unwrap();
    for (line, col, file) in [(3, 9, "chapter.tex"), (2, 16, "refs.bib")] {
        let id = server.request(
            "textDocument/definition",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": col } }),
        );
        let result = server.response(id)["result"].clone();
        assert!(result.to_string().contains(file), "{file}: {result}");
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A TikZ key in an option list leads to where its library defines it.
#[test]
fn definition_on_a_tikz_key_opens_its_library() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{tikz}\n\\begin{document}\n\\tikz\\draw[above] (0,0) -- (1,1);\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("tikzkey", text);
    let id = server.request(
        "textDocument/definition",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 3, "character": 14 } }),
    );
    let result = server.response(id)["result"].to_string();
    assert!(result.contains("tikz.code.tex"), "{result}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A key in `\\draw[…]` resolves to the `\\tikzset` line that defines it: hover shows its comment
/// and lattice type, go-to-definition opens the key's own line, a key no family stores is the
/// family's `.unknown` handler's.
#[test]
fn a_tikz_key_resolves_to_its_definition_and_comment() {
    if !crate::support::installed() {
        return;
    }
    let lines = [
        "\\documentclass{article}",
        "\\usepackage{tikz}",
        "% A thick red line.",
        "\\tikzset{wire/.style={thick,red}}",
        "\\tikzset{",
        "  % The arrow at the end.",
        "  tip/.style={->},",
        "}",
        "\\begin{document}",
        "\\tikz\\draw[wire, tip, blue] (0,0) -- (1,1);",
        "\\end{document}",
    ];
    let (mut server, uri, _, dir) = open_loaded("tikzkeydoc", &(lines.join("\n") + "\n"));
    let use_line = lines.iter().position(|l| l.contains("draw[")).unwrap() as u32;
    let mut ask = |method: &str, word: &str| {
        let character = (lines[use_line as usize].find(word).unwrap() + 1) as u32;
        let id = server.request(
            method,
            json!({ "textDocument": { "uri": uri }, "position": { "line": use_line, "character": character } }),
        );
        server.response(id)["result"].clone()
    };
    let hover = |r: Value| r["contents"]["value"].as_str().unwrap_or_default().to_string();
    let wire = hover(ask("textDocument/hover", "wire"));
    assert!(
        wire.contains("A thick red line. *(from the source comment)*") && wire.contains("*pgf key* `/tikz/wire`"),
        "{wire}"
    );
    assert!(hover(ask("textDocument/hover", "tip")).contains("The arrow at the end."));
    assert!(hover(ask("textDocument/hover", "blue")).contains("`.unknown` handler"));
    let at = ask("textDocument/definition", "tip");
    let tip_line = lines.iter().position(|l| l.contains("tip/.style")).unwrap();
    assert_eq!(at[0]["range"]["start"]["line"], tip_line, "{at}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A pgf-style block a blank line above a definition: its parameters and example show on hover.
#[test]
fn a_block_a_blank_line_above_documents_with_its_example() {
    let lines = [
        "\\documentclass{article}",
        "% Return a point",
        "%",
        "% #1 = x-coordinate",
        "%",
        "% Example:",
        "%",
        "% \\point{2pt}",
        "",
        "\\newcommand\\point[1]{(#1)}",
        "\\begin{document}",
        "\\point{1pt}",
        "\\end{document}",
    ];
    let (mut server, uri, _, dir) = open_loaded("pgfdoc", &(lines.join("\n") + "\n"));
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 11, "character": 3 } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(hover.contains("Return a point *(from the source comment)*"), "{hover}");
    assert!(hover.contains("`⟨arg1⟩` x-coordinate") && hover.contains("```tex\n\\point{2pt}\n```"), "{hover}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A braced name closes its brace unless one follows, and replaces the rest
/// of the word under the cursor.
#[test]
fn a_completed_name_closes_its_brace() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{sec:intro}\n\\ref{sec:in\n\\ref{sec:in}\n\\ref{sec:inxx}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("closing", text);
    let edit = |server: &mut Server, line, col| {
        let items = complete(server, &uri, line, col);
        let it = items.iter().find(|i| i["label"] == "sec:intro").unwrap_or_else(|| panic!("{:?}", labels(&items)));
        (
            it["textEdit"]["newText"].as_str().unwrap_or_default().to_string(),
            it["textEdit"]["range"]["end"]["character"].clone(),
        )
    };
    assert_eq!(edit(&mut server, 3, 11).0, "sec:intro}");
    assert_eq!(edit(&mut server, 4, 11).0, "sec:intro");
    assert_eq!(edit(&mut server, 5, 11), ("sec:intro".to_string(), json!(13)));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Database and style arguments show as files in the usage, by the build
/// file the run writes them to.
#[test]
fn bibliography_arguments_are_typed_as_files() {
    let text = "\\documentclass{article}\n\\begin{document}\nx\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("bibtypes", text);
    for line in [3, 4] {
        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": 5 } }),
        );
        let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
        let kind = if line == 3 { "bibliography style (.bst)" } else { "bibliography database (.bib)" };
        assert!(hover.contains(&format!("- `⟨arg1⟩` {kind}")) && !hover.contains("#### About *key*"), "{hover}");
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// An argument TeX reads as a length narrows what a name there may be:
/// the length registers come before the rest.
#[test]
fn a_length_argument_completes_lengths_first() {
    let text = "\\documentclass{article}\n\\newlength\\zlen\n\\newcommand\\zcmd{}\n\\begin{document}\n\\zcmd\\zcmd\\zcmd\\setlength{\\zlen}{1pt}\n\\setlength{\\z}{2pt}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("lengths", text);
    let items = complete(&mut server, &uri, 5, 13);
    assert_eq!(labels(&items).first(), Some(&"zlen"), "{:?}", labels(&items));
    assert!(labels(&items).contains(&"zcmd"), "{:?}", labels(&items));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A pgfkeys list completes keys and values from the keys the run stored:
/// a `/path` the keys under it, `key=` a choice key's choices or a switch's
/// `true`/`false`, a family named before the keys under it.
#[test]
fn key_lists_complete_paths_choices_and_family_keys() {
    let text = "\\documentclass{article}\n\\usepackage{pgfkeys}\n\\newif\\ifdemodraft\n\\pgfkeys{/demo/.is family, /demo,\n  width/.initial=2cm,\n  color/.style={},\n  draft/.is if=demodraft,\n  mode/.is choice, mode/fast/.code={}, mode/safe/.code={},\n  label/.code 2 args={},\n}\n\\begin{document}\n\\pgfkeys{/demo/mode=fast, /demo/}\n\\pgfkeys{/demo/.cd, mode=}\n\\pgfkeys{/demo/draft=}\n\\pgfkeys{/demo, wi}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("keylist", text);
    let paths = complete(&mut server, &uri, 11, 32);
    for key in ["/demo/width", "/demo/color", "/demo/draft", "/demo/mode", "/demo/label"] {
        assert!(labels(&paths).contains(&key), "{key}: {:?}", labels(&paths));
    }
    // Subkeys follow, after the keys of the directory itself.
    let order = |key: &str| paths.iter().find(|i| i["label"] == key).map(|i| i["sortText"].to_string());
    assert!(order("/demo/mode/fast") > order("/demo/width"), "{paths:?}");
    assert_eq!(paths[0]["textEdit"]["range"]["start"]["character"], 26, "{}", paths[0]);
    // A key that takes a value ends in `=` with the cursor after it; a switch does not.
    let inserted = |key: &str| paths.iter().find(|i| i["label"] == key).map(|i| i["textEdit"]["newText"].clone());
    assert_eq!(inserted("/demo/width"), Some(json!("/demo/width=$1")), "{paths:?}");
    assert_eq!(inserted("/demo/draft"), Some(json!("/demo/draft")), "{paths:?}");
    let choices = complete(&mut server, &uri, 12, 25);
    assert_eq!(labels(&choices), ["fast", "safe"]);
    let switch = complete(&mut server, &uri, 13, 21);
    assert_eq!(labels(&switch), ["false", "true"]);
    let family = complete(&mut server, &uri, 14, 18);
    assert!(labels(&family).contains(&"width"), "{:?}", labels(&family));
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Hovering a key in an argument that cites shows its database entry, in
/// `\cite` and in a wrapper that hands its argument on.
#[test]
fn hovering_a_citation_shows_its_entry() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-citehover-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("refs.bib"),
        "@article{knuth84, author = {Donald E. Knuth}, title = {Literate Programming}, journal = {The Computer Journal}, year = 1984}\n",
    )
    .unwrap();
    let text = "\\documentclass{article}\n\\newcommand\\mycite[1]{see \\cite{#1}}\n\\begin{document}\n\\cite{x, knuth84} and \\mycite{knuth84}\n\\bibliography{refs}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("citehover", text);
    let hover = |server: &mut Server, character: u32| {
        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": 3, "character": character } }),
        );
        server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string()
    };
    let cite = hover(&mut server, 12);
    assert!(cite.contains("**Literate Programming**"), "{cite}");
    assert!(cite.contains("Donald E. Knuth · 1984 · The Computer Journal"), "{cite}");
    assert!(cite.contains("- `journal` The Computer Journal"), "{cite}");
    assert!(cite.contains("`refs.bib:1`"), "{cite}");
    let wrapped = hover(&mut server, 33);
    assert!(wrapped.contains("**Literate Programming**"), "{wrapped}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A card quotes the document, it does not obey it. The hole: a definition's comment, a bibliography field and a
/// body with a backtick went into the hover as Markdown, so a document could hold a link that runs an editor
/// command or loads an image.
#[test]
fn a_hover_quotes_the_document_s_text() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-quoted-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let link = "[docs](command:satex.applyEdit?%5B%5D)";
    std::fs::write(
        dir.join("refs.bib"),
        format!("@misc{{k, title = {{T {link}}}, note = {{![i](http://e.example/i)}}}}\n"),
    )
    .unwrap();
    let text = format!(
        "\\documentclass{{article}}\n% Sets `#1` twice. {link} <img src=x>\n% #1: the text {link}\n\\newcommand\\twice[1]{{#1#1}}\n\
         \\newcommand\\tick{{` [docs](command:x)}}\n\\begin{{document}}\n\\twice{{a}} \\tick \\cite{{k}}\n\\bibliography{{refs}}\n\\end{{document}}\n"
    );
    let (mut server, uri, _, dir) = open_loaded("quoted", &text);
    let mut hover = |character: u32| {
        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": 6, "character": character } }),
        );
        server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string()
    };
    let (twice, tick, cite) = (hover(2), hover(12), hover(22));
    let quoted = "\\[docs\\](command:satex.applyEdit?%5B%5D)";
    assert!(twice.contains(&format!("twice. {quoted} \\<img src=x>")), "{twice}");
    assert!(twice.contains(&format!("the text {quoted}")), "{twice}");
    assert!(tick.contains("`` ` [docs](command:x) ``"), "{tick}");
    assert!(cite.contains(&format!("**T {quoted}**")) && cite.contains("!\\[i\\](http://e.example/i)"), "{cite}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A runaway in package code over an argument the document leaves open is
/// the document's error, at the call that opens it.
#[test]
fn an_unclosed_argument_is_the_document_s_error() {
    let text =
        "\\documentclass{article}\n\\usepackage{pgfkeys}\n\\begin{document}\n\\pgfkeys{/demo/a=1,\n\\end{document}\n";
    let (server, _, published, dir) = open_loaded("unclosed", text);
    let diagnostics = published["params"]["diagnostics"].as_array().cloned().unwrap_or_default();
    assert!(!diagnostics.iter().any(|d| d["data"]["rule"] == "caused-library-error"), "{published}");
    let own = diagnostics.iter().find(|d| d["data"]["rule"] == "raised-error").unwrap_or_else(|| panic!("{published}"));
    assert!(
        own["message"]
            .as_str()
            .unwrap_or_default()
            .contains("the argument of `\\pgfkeys` opened here never closes, the file ends inside it"),
        "{own}"
    );
    assert_eq!(own["range"]["start"]["line"], 3, "{own}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// l3keys keys complete the same way: a command handing its argument to
/// `\keys_set:nn` offers its module's keys, and a choice key its choices.
#[test]
fn l3keys_complete_keys_and_choices() {
    if !crate::support::kernel_has("\\ExplSyntaxOn") {
        return;
    }
    let text = "\\documentclass{article}\n\\ExplSyntaxOn\n\\keys_define:nn {zmod} { size .choice:, size/big .code:n = {}, size/small .code:n = {}, width .tl_set:N = \\l_tmpa_tl }\n\\NewDocumentCommand\\zset{m}{\\keys_set:nn{zmod}{#1}}\n\\ExplSyntaxOff\n\\begin{document}\n\\zset{width=1}\n\\zset{}\n\\zset{size=}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("l3keys", text);
    let keys = complete(&mut server, &uri, 7, 6);
    assert!(labels(&keys).contains(&"width") && labels(&keys).contains(&"size"), "{:?}", labels(&keys));
    assert!(!labels(&keys).iter().any(|k| k.contains('/')), "{:?}", labels(&keys));
    let choices = complete(&mut server, &uri, 8, 11);
    assert_eq!(labels(&choices), ["big", "small"]);
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Hovering a key of an option list names its module, type and choices.
#[test]
fn hovering_a_key_shows_its_definition() {
    if !crate::support::kernel_has("\\ExplSyntaxOn") {
        return;
    }
    let text = "\\documentclass{article}\n\\ExplSyntaxOn\n\\keys_define:nn {zmod} { size .choice:, size/big .code:n = {}, size/small .code:n = {}, width .tl_set:N = \\l_tmpa_tl }\n\\NewDocumentCommand\\zset{m}{\\keys_set:nn{zmod}{#1}}\n\\ExplSyntaxOff\n\\begin{document}\n\\zset{width=1, size=big} size\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("keyhover", text);
    let mut hover = |character: u32| {
        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": 6, "character": character } }),
        );
        server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string()
    };
    let size = hover(15);
    assert!(size.contains("Key `size` of `\\zset`") && size.contains("`big`") && size.contains("`small`"), "{size}");
    assert!(hover(12).is_empty() || !hover(12).contains("` of `"), "a value is no key");
    // after the list closed, a word is no key of it
    assert!(!hover(27).contains("Key `"), "outside the list");
    // the first key of a list has no comma before it
    assert!(hover(8).contains("` of `\\zset`"), "{}", hover(8));
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The rows of `satex/typeset` for a root with an `\input` file and a bibliography.
fn typeset_of_a_root(tag: &str) -> Vec<Value> {
    typeset_after_edit(tag, None, "A Title")
}

/// [`typeset_of_a_root`], the root's text then replaced by `edit`; asked until a row holds `until`.
fn typeset_after_edit(tag: &str, edit: Option<&str>, until: &str) -> Vec<Value> {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-typeset-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let text = "\\documentclass{article}\n\\begin{document}\n\\input{chapter}\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n";
    let main = dir.join("main.tex");
    std::fs::write(&main, text).unwrap();
    std::fs::write(dir.join("chapter.tex"), "\\section{Intro}\nChapter text \\cite{a}.\n").unwrap();
    std::fs::write(dir.join("refs.bib"), "@book{a, author={Doe, J.}, title={A Title}, year={2020}, publisher={P}}\n")
        .unwrap();
    let uri = fixture_uri(&main);
    let mut server = Server::start_with(&crate::support::test_cache(), &dir, &["--set", "limits.seconds=0"]);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
    );
    server.published();
    if let Some(text) = edit {
        server.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": text }] }),
        );
        server.published();
    }
    let mut rows = Vec::new();
    for _ in 0..20 {
        let id = server.request("satex/typeset", json!({ "textDocument": { "uri": uri } }));
        rows = server.response(id)["result"].as_array().cloned().unwrap_or_default();
        if rows.iter().any(|r| r["detail"].as_str().is_some_and(|d| d.contains(until))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
    rows
}

/// The paragraphs of an `\input` file come with the file they are set in.
#[test]
fn typeset_of_a_root_lists_an_input_file() {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let rows = typeset_of_a_root("input");
    assert!(rows.iter().any(|r| r["path"].as_str().is_some_and(|p| p.ends_with("chapter.tex"))), "{rows:?}");
}

/// A bibliography's heading and each entry are paragraphs of their own: the
/// `\par` of an empty paragraph (LaTeX's `\everypar` runs one) ends none.
/// The starred `\section*` it sets is a heading.
#[test]
fn typeset_of_a_root_splits_the_bibliography() {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let rows = typeset_of_a_root("bibliography-split");
    let details: Vec<&str> = rows.iter().filter_map(|r| r["detail"].as_str()).collect();
    // a heading: no page break may part it from what follows
    assert!(
        rows.iter().any(|r| r["detail"].as_str().is_some_and(|d| d.trim() == "References") && r["heading"].is_string()),
        "{rows:?}"
    );
    assert!(details.iter().any(|d| d.contains("A Title") && !d.contains("References")), "{details:?}");
    assert!(details.iter().any(|d| d.trim() == "1 Intro"), "{details:?}");
    // a citation stands where it is set: before its `[1]`
    let cited = rows.iter().find(|r| r["detail"].as_str().is_some_and(|d| d.starts_with("Chapter text")));
    let detail = cited.and_then(|r| r["detail"].as_str()).unwrap_or_default();
    let mark = detail.find("[1]").map(|i| detail[..i].chars().count() as u64);
    let key = cited.and_then(|r| r["keys"].as_array()).and_then(|k| k.first()).cloned().unwrap_or_default();
    assert_eq!(
        (key["kind"].as_str(), key["key"].as_str(), key["at"].as_u64()),
        (Some("cite"), Some("a"), mark),
        "{cited:?}"
    );
}

/// A paragraph set by a sectioning command says which.
#[test]
fn typeset_of_a_root_marks_headings() {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let rows = typeset_of_a_root("heading");
    assert!(
        rows.iter().any(|r| r["heading"] == "section" && r["detail"].as_str().is_some_and(|d| d.contains("Intro"))),
        "{rows:?}"
    );
}

/// The server runs the build (`Machine::build`), so the .bbl the bibliography
/// tool would make is typeset in the root, as `satex query typeset` has it.
#[test]
fn typeset_of_a_root_lists_the_bibliography() {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let rows = typeset_of_a_root("bibliography");
    assert!(
        rows.iter().any(|r| r["file"] == "main.tex" && r["detail"].as_str().is_some_and(|d| d.contains("A Title"))),
        "{rows:?}"
    );
}

/// A `\tableofcontents` added after the first analysis sets the entries:
/// the `.toc` the run looked for was empty, so its new text sends the
/// build round again, though the run never expanded `\contentsline`.
#[test]
fn typeset_of_a_root_sets_a_table_of_contents_added_later() {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    let text = "\\documentclass{article}\n\\begin{document}\n\\tableofcontents\n\\input{chapter}\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n";
    let rows = typeset_after_edit("toc", Some(text), "Intro");
    let toc_line = 3;
    assert!(
        rows.iter().any(|r| r["file"] == "main.tex"
            && r["line"] == toc_line
            && r["detail"].as_str().is_some_and(|d| d.contains("Intro"))),
        "{rows:?}"
    );
}

/// A `\begin` name and its `\end` name are edited together. They pair by
/// nesting, so the link holds while a name is retyped, and a commented
/// `\end` is no partner.
#[test]
fn environment_names_are_linked_by_nesting() {
    let (mut server, uri, _, dir) = open_unsaved("linked", "\\begin{a}\n");
    let text = "\\begin{ite}\n\\begin{b}\n% \\end{x}\n\\end{b}\n\\end{itemize}\n";
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": text }] }),
    );
    let lines: Vec<&str> = text.lines().collect();
    let name = |line: usize, name: &str| {
        let start = lines[line].find(&format!("{{{name}}}")).unwrap() + 1;
        json!({ "start": { "line": line, "character": start }, "end": { "line": line, "character": start + name.len() } })
    };
    let id = server.request(
        "textDocument/linkedEditingRange",
        json!({ "textDocument": { "uri": uri }, "position": name(0, "ite")["end"] }),
    );
    let linked = server.response(id);
    assert_eq!(linked["result"]["ranges"], json!([name(0, "ite"), name(4, "itemize")]), "{linked:?}");
    let id = server.request(
        "textDocument/linkedEditingRange",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 2, "character": 0 } }),
    );
    assert_eq!(server.response(id)["result"], Value::Null);
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// `\documentclass[` offers the options of the class named after the
/// cursor, not of every class or package.
#[test]
fn class_options_are_the_named_class_s() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass[]{article}\n\\usepackage[]{graphicx}\n\\begin{document}\nx\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("classopts", text);
    let class = complete(&mut server, &uri, 0, "\\documentclass[".len() as u32);
    let class = labels(&class);
    assert!(class.contains(&"twocolumn") && !class.contains(&"hiresbb"), "{class:?}");
    let package = complete(&mut server, &uri, 1, "\\usepackage[".len() as u32);
    let package = labels(&package);
    assert!(package.contains(&"hiresbb") && !package.contains(&"twocolumn"), "{package:?}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A class's and a package's key=value options: the keys inside `[…]`,
/// and after `key=` the values that key takes (KOMA's `paper=`, geometry's).
#[test]
fn key_value_options_offer_keys_and_values() {
    if !crate::support::installed() {
        return;
    }
    let text =
        "\\documentclass[paper=]{scrartcl}\n\\usepackage[paper=]{geometry}\n\\begin{document}\nx\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("kvopts", text);
    let at = |line: &str| line.find('=').unwrap() as u32;
    let lines: Vec<&str> = text.lines().collect();
    let class_keys = complete(&mut server, &uri, 0, "\\documentclass[".len() as u32);
    assert!(labels(&class_keys).iter().any(|l| l.starts_with("paper")), "{:?}", labels(&class_keys));
    assert!(labels(&class_keys).iter().any(|l| l.starts_with("fontsize")), "{:?}", labels(&class_keys));
    let paper = complete(&mut server, &uri, 0, at(lines[0]) + 1);
    assert!(labels(&paper).contains(&"a4"), "{:?}", labels(&paper));
    let package_keys = complete(&mut server, &uri, 1, "\\usepackage[".len() as u32);
    assert!(labels(&package_keys).iter().any(|l| l.starts_with("margin")), "{:?}", labels(&package_keys));
    let geometry = complete(&mut server, &uri, 1, at(lines[1]) + 1);
    assert!(labels(&geometry).contains(&"a4paper"), "{:?}", labels(&geometry));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A name with `@` is offered only where `@` is a letter: after
/// `\makeatletter`, not in the document's own text before it.
#[test]
fn completion_offers_at_names_only_where_at_is_a_letter() {
    let text =
        "\\documentclass{article}\n\\begin{document}\n\\@ifn\n\\makeatletter\n\\@ifn\n\\makeatother\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("at-letter", text);
    let at = |server: &mut Server, line: usize| {
        let items = complete(server, &uri, line as u32, 4);
        labels(&items).iter().any(|l| l.starts_with("@") && l.len() > 1)
    };
    let lines: Vec<&str> = text.lines().collect();
    let first = lines.iter().position(|l| *l == "\\@ifn").unwrap();
    let inside = lines.iter().rposition(|l| *l == "\\@ifn").unwrap();
    assert!(!at(&mut server, first), "@ names offered where @ is not a letter");
    assert!(at(&mut server, inside), "no @ names after \\makeatletter");
    drop(server);
    std::fs::remove_dir_all(dir).ok();
}

/// The name typed at the caret ends where the catcodes there say (tex.web §356), and only names typeable there
/// are offered. In the body `_` is a subscript (catcode 8): after `\(\sum_` nothing completes, and `\c` offers
/// no name with `_`, `:`, `@` or `/`. Under `\ExplSyntaxOn` `_` and `:` are letters, so `\c__` offers expl3
/// internals, still none with `/`. Pins the playground listing `\c__socket_tagsupport/mc_args_int` after
/// `\(\sum_`.
#[test]
fn a_name_ends_where_the_catcodes_say() {
    let lines = [
        "\\documentclass{article}",
        "\\begin{document}",
        "\\(\\sum_ \\)",
        "\\c x",
        "\\ExplSyntaxOn",
        "\\c__",
        "\\ExplSyntaxOff",
        "\\end{document}",
    ];
    let text = lines.join("\n") + "\n";
    let (mut server, uri, _, dir) = open_loaded("catcode-word", &text);
    let row = |s: &str| lines.iter().position(|l| *l == s).unwrap() as u32;
    let sub = complete(&mut server, &uri, row("\\(\\sum_ \\)"), "\\(\\sum_".len() as u32);
    assert!(sub.is_empty(), "after `\\sum_` no name is typed: {:?}", labels(&sub));
    let body = complete(&mut server, &uri, row("\\c x"), 2);
    assert!(!body.is_empty(), "`\\c` completes in the body");
    let odd: Vec<&str> =
        labels(&body).into_iter().filter(|l| l.len() > 1 && l.contains(['_', ':', '@', '/'])).collect();
    assert!(odd.is_empty(), "names not typeable in the body: {odd:?}");
    let expl = complete(&mut server, &uri, row("\\c__"), 4);
    assert!(
        labels(&expl).iter().any(|l| l.starts_with("c__")),
        "expl3 names under \\ExplSyntaxOn: {:?}",
        labels(&expl)
    );
    assert!(!labels(&expl).iter().any(|l| l.contains('/')), "`/` is no letter there either: {:?}", labels(&expl));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// `\\usepackage` completes with its braces and the caret in them, as `\\textbf` does: the snippet holds the
/// mandatory `{…}` (options as an optional field). Pins the playground writing a bare `\\usepackage` after
/// `\\usepa` + Enter (user 2026-11-21).
#[test]
fn usepackage_completes_with_its_braces() {
    let text = "\\documentclass{article}\n\\usepa\n\\begin{document}\n\\textb\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("usepackage-snippet", text);
    let items = complete(&mut server, &uri, 1, 6);
    let it = items.iter().find(|i| i["label"] == "usepackage").cloned().unwrap_or_default();
    let body = it["insertText"].as_str().or(it["textEdit"]["newText"].as_str()).unwrap_or_default().to_string();
    assert!(body.contains('{') && it["insertTextFormat"] == 2, "{it}");
    let bf = complete(&mut server, &uri, 3, 6);
    eprintln!("textb: {:?}", labels(&bf).iter().take(5).collect::<Vec<_>>());
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Among equally close names, the document's uses rank first, then the commands authors type most
/// (`completion.common`), and the rank travels with each item (`data.prior`). Pins `\\textb` in a paper that
/// never uses `\\textbf` listing `textbackslash`, `textbaht`, `textbar` first (e2e u-textb-first).
#[test]
fn a_common_command_leads_among_equally_close_names() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\textb\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("common-first", text);
    let items = complete(&mut server, &uri, 2, 6);
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        labels(&items).first().copied(),
        Some("textbf"),
        "{:?}",
        labels(&items).iter().take(5).collect::<Vec<_>>()
    );
    let prior =
        |l: &str| items.iter().find(|i| i["label"] == l).and_then(|i| i["data"]["prior"].as_str()).map(str::to_string);
    assert!(
        prior("textbf").is_some() && prior("textbf") < prior("textbar"),
        "{:?} {:?}",
        prior("textbf"),
        prior("textbar")
    );
}

/// A hover shows what the defining package's manual says (crates/core/src/plugins/docs), mined in the background, so a
/// later hover shows it. Kernel internals link to source2e, expl3 to interface3, a package to its own PDF,
/// each with the section and source line; environments too.
#[test]
fn hover_shows_the_mined_manual() {
    let lines = [
        "\\documentclass{article}",
        "\\usepackage{ifthen,xspace,alltt}",
        "\\xspaceaddexceptions{\\relax}",
        "\\makeatletter\\def\\oops{\\@latex@error{a}{b}}\\makeatother",
        "\\ExplSyntaxOn \\tl_set:Nn \\l_tmpa_tl {x} \\ExplSyntaxOff",
        "\\begin{document}",
        "\\ifthenelse{1=1}{a}{b}",
        "\\begin{alltt}x\\end{alltt}",
        "\\end{document}",
    ];
    let (mut server, uri, _, dir) = open_loaded("mined", &(lines.join("\n") + "\n"));
    let at = |name: &str| {
        let line = lines.iter().position(|l| l.contains(name)).unwrap();
        (line as u32, (lines[line].find(name).unwrap() + 2) as u32)
    };
    let mut until = |name: &str, wanted: &[&str]| {
        let (line, character) = at(name);
        let mut last = String::new();
        let found = crate::support::poll(Duration::from_secs(30), || {
            let id = server.request(
                "textDocument/hover",
                json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } }),
            );
            last = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
            wanted.iter().all(|w| last.contains(w))
        });
        if found {
            return;
        }
        panic!("{name}: {wanted:?} not in\n{last}");
    };
    if !documented_sources_installed() {
        // Without `texmf-dist/source` (TeX Live's docker image) nothing is mined: the usage and source link stay.
        until("\\@latex@error", &["`\\@latex@error{⟨arg1⟩}{⟨arg2⟩}`", "[The LaTeX2e sources, source2e]"]);
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    until(
        "\\@latex@error",
        &[
            "for use in the LaTeX core. *(from the [source2e manual](https://texdoc.org/serve/source2e/0), § General commands)* `",
            "lterror.dtx:",
            "[texdoc source2e](https://texdoc.org/serve/source2e/0)",
        ],
    );
    until("\\tl_set:Nn", &["Sets ⟨tl var⟩ to contain ⟨tokens⟩", "texdoc interface3"]);
    let package = ["you can add new commands", "*(from the [xspace manual](https://texdoc.org/", "[texdoc xspace]"];
    until("\\xspaceaddexceptions", &package);
    // An authored description stays first: the manual adds the link.
    until("\\ifthenelse", &["Tests a condition and chooses code.\n", "[texdoc ifthen]"]);
    until("{alltt}", &["*(from the [alltt manual]", "§ Introduction)*", "alltt.dtx:"]);
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Hover documentation falls back along one chain (crates/reports/src/queries/said.rs): an alias speaks with the manual of
/// what it copies, a name only another package's `\\let` touches with the manual that documents it (TikZ's
/// `\\draw`, aliased by tikz-timing), a user macro with its comment, and an undocumented name says which
/// sources were tried.
#[test]
fn hover_documentation_falls_back_along_one_chain() {
    let lines = [
        "\\documentclass{article}",
        "\\usepackage{xspace,tikz,tikz-timing}",
        "% Prints a fancy dash.",
        "\\newcommand\\fancydash{--}",
        "\\let\\samedash\\fancydash",
        "\\let\\myspace\\xspace",
        "\\newcommand\\plain{x}",
        "\\begin{document}",
        "\\samedash \\myspace \\plain \\draw",
        "\\end{document}",
    ];
    let (mut server, uri, _, dir) = open_loaded("said", &(lines.join("\n") + "\n"));
    let mut until = |name: &str, wanted: &[&str]| {
        let line = lines.iter().rposition(|l| l.contains(name)).unwrap();
        let character = (lines[line].find(name).unwrap() + 2) as u32;
        let mut last = String::new();
        let found = crate::support::poll(Duration::from_secs(30), || {
            last = hover_md(&at(&mut server, &uri, "textDocument/hover", line as u32, character));
            wanted.iter().all(|w| last.contains(w))
        });
        if found {
            return;
        }
        panic!("{name}: {wanted:?} not in\n{last}");
    };
    until("\\samedash", &["Prints a fancy dash. (as `\\fancydash`) *(from the source comment)*"]);
    until(
        "\\plain",
        &["No documentation found (tried ", "the comment above its definition). Defined at `main.tex:7`."],
    );
    let pgf = std::process::Command::new("kpsewhich").args(["-var-value", "TEXMFDIST"]).output();
    let pgf = pgf.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    if documented_sources_installed() {
        until("\\myspace", &["(as `\\xspace`) *(from the [xspace manual]", "[texdoc xspace]"]);
    }
    if std::path::Path::new(&pgf).join("doc/generic/pgf/pgfmanual-en-tikz-actions.tex").is_file() {
        until(
            "\\draw",
            &[
                "abbreviation for `\\path[draw]`",
                "*(from the [pgfmanual manual]",
                "Provided by `tikz`. `tikz-timing` redefines it.",
            ],
        );
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whether the installation ships the kernel's documented sources to mine.
fn documented_sources_installed() -> bool {
    let out = std::process::Command::new("kpsewhich").args(["-var-value", "TEXMFDIST"]).output();
    let root = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    std::path::Path::new(&root).join("source/latex/base/lterror.dtx").is_file()
}

/// A server over `dir` with `args`, `main.tex` written there and opened.
fn open_styled(tag: &str, args: &[&str]) -> (Server, std::path::PathBuf) {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), crate::style_prompt::hskips(12)).unwrap();
    let args = [&["--set", "limits.seconds=0"], args].concat();
    let mut server = Server::start_with(&crate::support::test_cache(), &dir, &args);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    open_file(&mut server, &dir, "main.tex");
    (server, dir)
}

/// A rule the new project breaks often is asked about once. Yes writes it
/// into the project's satex.yaml and takes its findings off at once.
#[test]
fn yes_to_the_style_prompt_turns_the_rule_off() {
    let (mut server, dir) = open_styled("style-yes", &[]);
    let prompt = server.notification("window/showMessageRequest");
    let message = prompt["params"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("hskip") && message.contains("primitive-tex-command"), "{message}");
    server.write(&json!({ "jsonrpc": "2.0", "id": prompt["id"], "result": { "title": "Yes, turn it off" } }));
    let published = server.published();
    let rules: Vec<&str> = published["params"]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["data"]["rule"].as_str())
        .collect();
    assert!(!rules.contains(&"primitive-tex-command"), "{rules:?}");
    let written = std::fs::read_to_string(dir.join("satex.yaml")).unwrap_or_default();
    assert!(written.contains("lint_off+: [primitive-tex-command]"), "{written}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// "Show first" opens the rule's first finding and asks again.
#[test]
fn show_first_opens_the_first_finding_and_asks_again() {
    let (mut server, dir) = open_styled("style-show", &[]);
    let prompt = server.notification("window/showMessageRequest");
    let titles: Vec<&str> =
        prompt["params"]["actions"].as_array().unwrap().iter().filter_map(|a| a["title"].as_str()).collect();
    assert!(titles.contains(&"Show first"), "{titles:?}");
    server.write(&json!({ "jsonrpc": "2.0", "id": prompt["id"], "result": { "title": "Show first" } }));
    let show = server.notification("window/showDocument");
    assert!(show["params"]["uri"].as_str().unwrap_or_default().ends_with("main.tex"), "{show}");
    let first = crate::style_prompt::hskips(12).lines().position(|l| l.contains("\\hskip")).unwrap();
    assert_eq!(show["params"]["selection"]["start"]["line"], json!(first), "{show}");
    let again = server.notification("window/showMessageRequest");
    assert_eq!(again["params"]["message"], prompt["params"]["message"]);
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A project's style is its root document's. Bug pinned: `satex gui` ran another document of the folder
/// beside the chosen root, and asked whether that document's pale colors were the project's style.
#[test]
fn another_document_of_the_folder_is_not_asked_about() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("target/scratch/lsp-style-other-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("other.tex"), crate::style_prompt::hskips(12)).unwrap();
    std::fs::write(dir.join("main.tex"), crate::style_prompt::hskips(0)).unwrap();
    let args = ["--set", "limits.seconds=0", "-f", "main.tex"];
    let mut server = Server::start_with(&crate::support::test_cache(), &dir, &args);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    open_file(&mut server, &dir, "other.tex");
    let id = server.request("workspace/symbol", json!({ "query": "" }));
    loop {
        let msg = server.read();
        assert_ne!(msg["method"], "window/showMessageRequest", "{msg}");
        if msg["id"] == id {
            break;
        }
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// With `style_prompt.enabled` off, nothing is asked.
#[test]
fn no_style_prompt_when_it_is_off() {
    let (mut server, dir) = open_styled("style-off", &["--set", "lints.style-prompt.enabled=false"]);
    let id = server.request("workspace/symbol", json!({ "query": "" }));
    loop {
        let msg = server.read();
        assert_ne!(msg["method"], "window/showMessageRequest", "{msg}");
        if msg["id"] == id {
            break;
        }
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A hover over a finding shows its rule's card.
#[test]
fn a_hover_over_a_finding_shows_its_rule() {
    let (mut server, dir) = open_styled("rule-card", &["--set", "lints.style-prompt.enabled=false"]);
    let uri = fixture_uri(&dir.join("main.tex"));
    let line = crate::style_prompt::hskips(1).lines().position(|l| l.contains("hskip")).unwrap() as u32;
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": 3 } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    let number = satex::linter::number("primitive-tex-command").unwrap();
    assert!(hover.contains("primitive-tex-command") && hover.contains(number), "{hover}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Hovers kept between sessions never carry one project's names into another: a name defined in a project file
/// (a `.aux` the run writes, a style file beside the document) is that project's own.
#[test]
fn kept_hovers_stay_with_their_project() {
    let base = crate::support::tmp_root().join(format!("satex-lsp-projects-{}", std::process::id()));
    let cache = base.join("cache");
    let hover = |dir: &std::path::Path, line_of_def: usize| -> String {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("lib.sty"), format!("{}\\def\\shared{{x}}\n", "\n".repeat(line_of_def - 1))).unwrap();
        let text = "\\catcode`\\{=1 \\catcode`\\}=2 \\input lib.sty\n\\shared\n";
        std::fs::write(dir.join("main.tex"), text).unwrap();
        let uri = fixture_uri(&dir.join("main.tex"));
        let mut server = Server::start_in(&cache, dir);
        let id =
            server.request("initialize", json!({ "processId": null, "rootUri": fixture_uri(dir), "capabilities": {} }));
        server.response(id);
        server.notify("initialized", json!({}));
        server.notify(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
        );
        server.published();
        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 2 } }),
        );
        let card = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
        server.notify("textDocument/didClose", json!({ "textDocument": { "uri": uri } }));
        server.shutdown();
        card
    };
    let first = hover(&base.join("a"), 1);
    assert!(first.contains("lib.sty:1"), "{first}");
    let second = hover(&base.join("b"), 3);
    assert!(second.contains("lib.sty:3") && !second.contains("lib.sty:1"), "{second}");
    let _ = std::fs::remove_dir_all(&base);
}

/// An expl3 name typed up to its signature offers each signature letter
/// with what it means, from `conventions.signatures`.
#[test]
fn an_expl3_signature_completes_its_letters() {
    let text =
        "\\documentclass{article}\n\\ExplSyntaxOn\n\\tl_set:N\n\\ExplSyntaxOff\n\\begin{document}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("signature", text);
    let items = complete(&mut server, &uri, 2, 9);
    let letter = items.iter().find(|i| i["label"] == "tl_set:Nn");
    assert!(letter.is_some(), "{:?}", labels(&items));
    // a letter no defined name ends with yet says what it means
    let w = items.iter().find(|i| i["label"] == "tl_set:Nw").map(|i| i["detail"].to_string()).unwrap_or_default();
    assert!(w.contains("delimiter"), "{w}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Inside a TikZ path the names of the picture's nodes complete.
#[test]
/// The editor closes the paren as `(` is typed: the run formed the name there.
fn a_tikz_path_completes_node_names() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{tikz}\n\\begin{document}\n\\begin{tikzpicture}\n\\node (alpha) {a};\\node (beta) at (1,0) {b};\n\\draw (al);\n\\end{tikzpicture}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("nodes", text);
    let items = complete(&mut server, &uri, 5, 9);
    assert!(labels(&items).contains(&"alpha"), "{:?}", labels(&items));
    // what the node holds and where, never the name pgf keeps it under (`pgf@sh@ns@…`)
    let alpha = items.iter().find(|i| i["label"] == "alpha").unwrap();
    assert_eq!(alpha["detail"], "{a} · line 5", "{alpha}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// `\tableofcontents` typesets every line of the contents, read from the
/// `.toc` file, not only the last one.
#[test]
fn a_contents_hover_shows_every_line() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\tableofcontents\n\\section{Alpha}\n\\section{Beta}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("typesets-toc", text);
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 2, "character": 3 } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(hover.contains("Alpha") && hover.contains("Beta"), "{hover}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// After `key=` of a keyval key whose handler selects among macros or cases, the choices are
/// offered and no command names: listings' `columns` (`\csname lst@column@#1\endcsname`).
#[test]
fn key_values_come_from_the_handler() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{listings}\n\\begin{document}\n\\lstset{basicstyle=\\ttfamily\\small, columns=, aboveskip=}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("keyvalues", text);
    let line = text.lines().nth(3).unwrap();
    let items = complete(&mut server, &uri, 3, (line.find("columns=").unwrap() + "columns=".len()) as u32);
    let got = labels(&items);
    for v in ["fixed", "flexible", "fullflexible", "spaceflexible"] {
        assert!(got.contains(&v), "{v} missing: {got:?}");
    }
    assert!(got.iter().all(|l| !l.chars().next().is_some_and(|c| c.is_uppercase())), "{got:?}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same for a document's own keyval family: the macros named by `\csname fam@mode@#1\endcsname`.
#[test]
fn key_values_are_the_macros_a_csname_selects() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{keyval}\n\\makeatletter\n\\define@key{fam}{mode}{\\csname fam@mode@#1\\endcsname}\n\\def\\fam@mode@draft{}\\def\\fam@mode@final{}\n\\newcommand\\famset[1]{\\setkeys{fam}{#1}}\n\\makeatother\n\\begin{document}\n\\famset{mode=}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("keyvalues-own", text);
    let line = text.lines().nth(8).unwrap();
    let items = complete(&mut server, &uri, 8, line.len() as u32 - 1);
    assert_eq!(labels(&items), ["draft", "final"], "{:?}", labels(&items));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The hover over the typed argument at `line`/`character` of `text`.
fn argument_hover(tag: &str, text: &str, line: u32, character: u32) -> String {
    let (mut server, uri, _, dir) = open_loaded(tag, text);
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
    hover
}

const TYPED: &str = "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\n\\begin{itemize}\n\\item a\n\\end{itemize}\n\\input{chapter}\n\\end{document}\n";

#[test]
fn hover_names_the_class() {
    let hover = argument_hover("hclass", TYPED, 0, 18);
    assert!(hover.contains("article") && hover.to_lowercase().contains("class"), "{hover}");
}

#[test]
fn hover_names_the_package() {
    let hover = argument_hover("hpkg", TYPED, 1, 14);
    assert!(hover.contains("amsmath") && hover.to_lowercase().contains("package"), "{hover}");
}

#[test]
fn hover_pairs_begin_and_end() {
    let hover = argument_hover("henv", TYPED, 5, 8);
    assert!(hover.contains("itemize") && hover.to_lowercase().contains("environment"), "{hover}");
    assert!(hover.contains("`\\begin` on line 4, `\\end` on line 6"), "{hover}");
    let document = argument_hover("hdoc", TYPED, 2, 10);
    // the environment heads as the `\begin` that opens it
    assert!(document.contains("`\\begin{document}`"), "{document}");
}

#[test]
fn hover_resolves_the_input_file() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-hinput-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), TYPED).unwrap();
    std::fs::write(dir.join("chapter.tex"), "Hello.\n").unwrap();
    let mut server = serve(&dir, true);
    let (uri, _) = open_file(&mut server, &dir, "main.tex");
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 6, "character": 9 } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(hover.contains("chapter.tex"), "{hover}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// `textDocument/documentColor` gives a swatch to a named color a color command
/// uses and to one the document defines, each with the value the run gave it.
#[test]
fn document_colors_cover_named_and_defined_colors() {
    let text = "\\documentclass{article}\n\\usepackage{xcolor}\n\\definecolor{mine}{rgb}{0,0,1}\n\\begin{document}\n\\color{red} \\textcolor{mine}{x}\n\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-colors-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    std::fs::write(&main, text).unwrap();
    let uri = fixture_uri(&main);
    let mut server = Server::start_with(&crate::support::test_cache(), &dir, &["--set", "limits.seconds=0"]);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
    );
    server.published();
    let id = server.request("textDocument/documentColor", json!({ "textDocument": { "uri": uri } }));
    let found = server.response(id)["result"].clone();
    let at = |line: u64, name: &str| {
        let start = text.lines().nth(line as usize).unwrap().find(name).unwrap() as u64;
        found
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["range"]["start"] == json!({ "line": line, "character": start }))
            .cloned()
    };
    let red = at(4, "red").unwrap_or_else(|| panic!("red has a color: {found}"));
    assert_eq!((red["color"]["red"].as_f64(), red["color"]["blue"].as_f64()), (Some(1.0), Some(0.0)), "{found}");
    let mine = at(4, "mine").unwrap_or_else(|| panic!("mine has a color: {found}"));
    assert_eq!((mine["color"]["red"].as_f64(), mine["color"]["blue"].as_f64()), (Some(0.0), Some(1.0)), "{found}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A swatch covers all the document wrote for a color: a definition's spec (`0B3D91`, `0.1,0.2,0.3`) and a used
/// expression (`accent!50`) with its mix, and the spec opens the color's widget. Pins the swatch only on the
/// name, and the spec's `0` read as a number.
#[test]
fn document_colors_cover_specs_and_expressions() {
    let lines = [
        "\\documentclass{article}",
        "\\usepackage{xcolor}",
        "\\definecolor{accent}{HTML}{0B3D91}",
        "\\definecolor{soft}{rgb}{0.1,0.2,0.3}",
        "\\begin{document}",
        "\\textcolor{accent!50}{x}",
        "\\end{document}",
        "",
    ];
    let text = lines.join("\n");
    let dir = crate::support::tmp_root().join(format!("satex-lsp-colors3-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    std::fs::write(&main, &text).unwrap();
    let uri = fixture_uri(&main);
    let mut server = Server::start_with(&crate::support::test_cache(), &dir, &["--set", "limits.seconds=0"]);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
    );
    server.published();
    let id = server.request("textDocument/documentColor", json!({ "textDocument": { "uri": uri } }));
    let found = server.response(id)["result"].clone();
    // the color over exactly `word` on line `line`
    let over = |line: usize, word: &str| {
        let start = lines[line].find(word).unwrap() as u64;
        let range = json!({ "start": { "line": line, "character": start }, "end": { "line": line, "character": start + word.len() as u64 } });
        found.as_array().unwrap().iter().find(|c| c["range"] == range).map(|c| c["color"].clone())
    };
    let hex = over(2, "0B3D91").unwrap_or_else(|| panic!("the HTML spec has its swatch: {found}"));
    assert_eq!(hex["blue"].as_f64().map(|b| (b * 255.0).round()), Some(f64::from(0x91)), "{found}");
    let rgb = over(3, "0.1,0.2,0.3").unwrap_or_else(|| panic!("the rgb spec has its swatch: {found}"));
    assert!((rgb["green"].as_f64().unwrap() - 0.2).abs() < 1e-3, "{found}");
    let mix = over(5, "accent!50").unwrap_or_else(|| panic!("the mix has one swatch over it all: {found}"));
    // half accent, half white
    let half = (f64::from(0x91) / 255.0 + 1.0) / 2.0;
    assert!((mix["blue"].as_f64().unwrap() - half).abs() < 1e-3, "{found}");
    // the swatch on a spec opens the color's widget, as the one on its name does
    let character = lines[2].find("0B3D91").unwrap() + 1;
    let id = server.request(
        "satex/view",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 2, "character": character } }),
    );
    let views = server.response(id)["result"].clone();
    assert!(
        views.as_array().is_some_and(|v| v.iter().any(|v| v["plugin"] == "color")),
        "a color view on the spec: {views}"
    );
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A swatch sits on a word the run used as a color, never on an anchor
/// (`satex.north`) or a key, which a color test only asked about.
#[test]
fn document_colors_skip_words_only_tested() {
    let text = "\\documentclass{article}\n\\usepackage{tikz}\n\\begin{document}\n\\begin{tikzpicture}[every node/.style={draw}]\n\\node[fill=red] (satex) {a};\n\\node at (satex.north) {b};\n\\end{tikzpicture}\n\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-colors2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    std::fs::write(&main, text).unwrap();
    let uri = fixture_uri(&main);
    let mut server = Server::start_with(&crate::support::test_cache(), &dir, &["--set", "limits.seconds=0"]);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
    );
    server.published();
    let id = server.request("textDocument/documentColor", json!({ "textDocument": { "uri": uri } }));
    let found = server.response(id)["result"].clone();
    let words: Vec<&str> = found
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let (l, s, e) = (
                c["range"]["start"]["line"].as_u64(),
                c["range"]["start"]["character"].as_u64(),
                c["range"]["end"]["character"].as_u64(),
            );
            &text.lines().nth(l.unwrap() as usize).unwrap()[s.unwrap() as usize..e.unwrap() as usize]
        })
        .collect();
    assert!(words.contains(&"red"), "red is a color the run used: {words:?}");
    assert!(words.iter().all(|w| *w == "red"), "only colors get a swatch: {words:?}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The optional argument after the class or package is a release date: the
/// kernel compares it with the date the file provides, which the hover and
/// the signature help say, from the loader's own body.
#[test]
fn a_loading_commands_last_optional_argument_is_a_release_date() {
    let text = "\\documentclass{article}\n\\usepackage{xcolor}\n\\begin{document}\nx\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("release", text);
    for line in [0, 1] {
        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": 4 } }),
        );
        let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
        assert!(hover.contains("- `⟨arg3⟩` date, at least"), "line {line}: {hover}");
        assert!(hover.contains("- `⟨arg1⟩` options"), "{hover}");
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// In an argument the run looked a color up for (`\textcolor{…}`), completion offers the defined colors, each a
/// color item whose documentation is its `#rrggbb` value. For a command never called, one probe call shows which
/// argument looks up a color.
#[test]
fn a_color_argument_completes_before_any_call() {
    let text = "\\documentclass{article}\n\\usepackage{xcolor}\n\\definecolor{mine}{rgb}{0,0,1}\n\\begin{document}\nx\n\\end{document}\n\\textcolor{}{}\n";
    let (mut server, uri, _, dir) = open_loaded("color-probe", text);
    let first = complete(&mut server, &uri, 6, 11);
    assert!(first.iter().any(|i| i["label"] == "mine" && i["kind"] == 16), "{:?}", labels(&first));
    let second = complete(&mut server, &uri, 6, 13);
    assert!(second.iter().all(|i| i["kind"] != 16), "{:?}", labels(&second));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_color_argument_completes_colors_with_their_values() {
    let text = "\\documentclass{article}\n\\usepackage{xcolor}\n\\definecolor{mine}{rgb}{0,0,1}\n\\newenvironment{boxed}{\\color{mine}}{}\n\\begin{document}\n\\textcolor{mine}{x} \\textcolor{}{y}\n\\begin{boxed}x\\end{boxed} \\begin{}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("color-items", text);
    let items = complete(&mut server, &uri, 5, 31);
    let mine = items.iter().find(|i| i["label"] == "mine").unwrap_or_else(|| panic!("{:?}", labels(&items)));
    assert_eq!(mine["kind"], 16, "{mine}");
    assert_eq!(mine["documentation"], "#0000ff", "{mine}");
    // `boxed` sets a color, but `\begin`'s argument names an environment
    let environments = complete(&mut server, &uri, 6, 33);
    assert!(environments.iter().all(|i| i["kind"] != 16), "{:?}", labels(&environments));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A comment completes no command, except the directive names after
/// `\satex@`, and code inside a directive's braces.
#[test]
fn a_comment_completes_only_directives_and_their_code() {
    let text = "\\documentclass{article}\n\\begin{document}\n% \\sec\n% \\satex@a\n% \\satex@assert{\\thepa}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("comment-completion", text);
    let prose = complete(&mut server, &uri, 2, 6);
    assert!(prose.is_empty(), "{:?}", labels(&prose));
    let names = complete(&mut server, &uri, 3, 10);
    assert_eq!(labels(&names), ["\\satex@assert", "\\satex@assume"]);
    let code = complete(&mut server, &uri, 4, 22);
    assert!(code.iter().any(|i| i["label"] == "thepage"), "{:?}", labels(&code));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// After the first operand of `\ifnum` and a space, the relations TeX
/// reads; a directive's condition adds `<=`, `>=`, `!=` and `==`.
#[test]
fn a_comparison_completes_its_relations() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\ifnum\\value{page} \\fi\n% \\satex@assert{\\value{page} }\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("relations", text);
    let tex = complete(&mut server, &uri, 2, 19);
    assert_eq!(labels(&tex), ["<", "=", ">"]);
    let directive = complete(&mut server, &uri, 3, 29);
    assert_eq!(labels(&directive), ["<", "=", ">", "<=", ">=", "!=", "=="]);
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A directive's name shows its usage line and the grammar of its argument,
/// from the table its parser reads.
#[test]
fn a_directive_hover_shows_its_signature() {
    let text = "\\documentclass{article}\n\\begin{document}\n%\\satex@assert{\\thepage < 5}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("directive-hover", text);
    let h = hover_at(&mut server, &uri, text, 2, "\\satex@assert", 3);
    assert!(h.contains("`\\satex@assert{⟨condition⟩}`"), "{h}");
    assert!(h.contains("`⟨relation⟩` one of `<` `=` `>` `<=`"), "{h}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// After `clock=` in a configure directive, the values the schema names.
#[test]
fn a_configure_directive_completes_clock_values() {
    let text = "\\documentclass{article}\n\\begin{document}\n%\\satex@configure{clock=}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("directive-clock", text);
    let items = complete(&mut server, &uri, 2, 24);
    assert_eq!(labels(&items), ["now", "unknown"]);
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Node names complete after `(` (the node itself too: a self loop is
/// fine), after a key whose code takes a node (`right of=`), after
/// positioning's `of`, and after `name.` its shape's anchors.
#[test]
fn node_names_complete_where_a_node_is_named() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{tikz}\n\\usetikzlibrary{positioning}\n\\begin{document}\n\\begin{tikzpicture}\n\\node (tex) {a};\n\\node (out) [right of=] {b};\n\\node (x) [right=] {c};\n\\draw (tex) -- (;\n\\draw (tex.no;\n\\end{tikzpicture}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("node-names", text);
    let paren = complete(&mut server, &uri, 8, 16);
    assert!(["tex", "out", "x"].iter().all(|n| labels(&paren).contains(n)), "{:?}", labels(&paren));
    let of = complete(&mut server, &uri, 6, 22);
    assert!(labels(&of).contains(&"tex"), "{:?}", labels(&of));
    let placed = complete(&mut server, &uri, 7, 17);
    assert!(labels(&placed).contains(&"of tex"), "{:?}", labels(&placed));
    // after `name.` the anchors of its shape, as pgf declared them
    let anchors = complete(&mut server, &uri, 9, 13);
    assert!(labels(&anchors).contains(&"north") && !labels(&anchors).contains(&"south"), "{:?}", labels(&anchors));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// After `#` in a body: the macro's parameters, with what the comment above
/// the definition says of each.
#[test]
fn a_parameter_completes_with_its_comment() {
    let text = "\\documentclass{article}\n% Says it thrice.\n% #1 is the text\n\\newcommand{\\thrice}[1]{#1#1#1 #}\n\\begin{document}\n\\thrice{ab}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("parameters", text);
    let items = complete(&mut server, &uri, 3, 32);
    assert_eq!(labels(&items), ["#1"]);
    assert!(items[0]["documentation"].to_string().contains("the text"), "{items:?}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Where the run formed a name from the text at the cursor, the names
/// defined with the same prefix complete: labels in `\ref{`, from the
/// `.aux` too.
#[test]
fn a_name_the_run_formed_completes_its_kind() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{sec:a}\n\\section{B}\\label{sec:b}\nSee \\ref{se}.\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("slots", text);
    let items = complete(&mut server, &uri, 4, 11);
    assert!(labels(&items).contains(&"sec:a") && labels(&items).contains(&"sec:b"), "{:?}", labels(&items));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// No `\` typed, no command: a `(` or a word in prose completes nothing.
#[test]
fn prose_completes_no_commands() {
    let text = "\\documentclass{article}\n\\begin{document}\nSee (\nwor\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("prose", text);
    assert!(complete(&mut server, &uri, 2, 5).is_empty(), "after a paren in prose");
    assert!(complete(&mut server, &uri, 3, 3).is_empty(), "a word in prose");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A tikz key whose code sets a color (`fill=`) takes the run's colors, and
/// so does a bare word, which tikz's `.unknown` handler tries as a color.
#[test]
fn a_tikz_color_key_completes_colors() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{tikz}\n\\definecolor{mine}{rgb}{0,0,1}\n\\begin{document}\n\\tikz\\node[fill=] {x};\n\\tikz\\node[] {y};\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("tikz-colors", text);
    let valued = complete(&mut server, &uri, 4, 16);
    assert!(valued.iter().any(|i| i["label"] == "mine" && i["kind"] == 16), "{:?}", labels(&valued));
    let bare = complete(&mut server, &uri, 5, 11);
    let rank = |label: &str| {
        bare.iter().find(|i| i["label"] == label).and_then(|i| i["sortText"].as_str().map(str::to_string))
    };
    let (color, key) = (rank("mine"), rank("draw"));
    assert!(color.is_some() && key.is_some() && key < color, "{:?}", labels(&bare));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The name being typed is no use of itself: `\\t` in `\\t|` made the tie accent the document's
/// own favourite, and it beat `\\textbf`. A use elsewhere still counts.
#[test]
fn a_half_typed_name_does_not_rank_itself() {
    if !crate::support::installed() {
        return;
    }
    let before = |name: &str, body: &str| {
        let text = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\t\n\\end{{document}}\n");
        let (mut server, uri, _, dir) = open_loaded(name, &text);
        let items = complete(&mut server, &uri, 3, 2);
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
        let at = |label: &str| items.iter().position(|i| i["label"] == label).expect(label);
        at("textbf") < at("t")
    };
    assert!(before("rank-typing", "Hello."));
    assert!(!before("rank-used", "Hello \\t oo."));
}

/// Go to definition answers every place that defines a name (a redefinition, the kernel's and the document's), a
/// primitive with its documentation, and an environment name with its command's places. An environment's hover is
/// its command's.
#[test]
fn definition_answers_every_place_primitives_and_environments() {
    if !crate::support::installed() {
        return;
    }
    let lines = [
        "\\documentclass{article}",
        "\\usepackage{listings}",
        "\\newcommand\\twice{a}",
        "\\renewcommand\\twice{b}",
        "\\renewcommand\\today{now}",
        "\\begin{document}",
        "\\twice \\romannumeral 4 \\today",
        "\\begin{lstlisting}",
        "x",
        "\\end{lstlisting}",
        "\\end{document}",
    ];
    let (mut server, uri, _, dir) = open_loaded("everydef", &(lines.join("\n") + "\n"));
    let mut ask = |method: &str, word: &str| {
        let line = lines.iter().rposition(|l| l.contains(word)).unwrap();
        let character = (lines[line].find(word).unwrap() + 2) as u32;
        let id = server.request(
            method,
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } }),
        );
        server.response(id)["result"].clone()
    };
    let at_lines = |r: &Value| -> Vec<u64> {
        r.as_array().into_iter().flatten().filter_map(|l| l["range"]["start"]["line"].as_u64()).collect()
    };
    let twice = ask("textDocument/definition", "twice");
    let defining = |w: &str| lines.iter().position(|l| l.starts_with(w)).unwrap() as u64;
    let wanted = [defining("\\newcommand"), defining("\\renewcommand")];
    assert!(wanted.iter().all(|l| at_lines(&twice).contains(l)), "{twice}");
    let primitive = ask("textDocument/definition", "romannumeral");
    assert!(primitive[0]["uri"].as_str().is_some_and(|u| u.contains("romannumeral")), "{primitive}");
    let today = ask("textDocument/definition", "today");
    let files: Vec<&str> = today.as_array().into_iter().flatten().filter_map(|l| l["uri"].as_str()).collect();
    assert!(files.iter().any(|u| u.ends_with("main.tex")) && files.iter().any(|u| u.ends_with(".ltx")), "{today}");
    let env = ask("textDocument/definition", "lstlisting}");
    assert!(env.to_string().contains("listings"), "{env}");
    let hover = ask("textDocument/hover", "lstlisting}");
    let hover = hover["contents"]["value"].as_str().unwrap_or_default();
    assert!(hover.contains("`\\begin{lstlisting}`") && hover.contains("listings"), "{hover}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// How long a completion may take while a run goes on: far below a run of
/// the kernel, generous for a loaded machine.
const COMPLETION_BOUND: Duration = Duration::from_secs(3);

/// A completion at `line`:`character`, how long it took, and whether a run published its findings before the answer came:
/// an answer before that was given while the run went on, however slow a loaded machine made it.
fn timed_complete(server: &mut Server, uri: &str, line: u32, character: u32) -> (Vec<Value>, Duration, bool) {
    let start = std::time::Instant::now();
    let id = server.request(
        "textDocument/completion",
        json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } }),
    );
    let mut published = false;
    let answer = loop {
        let msg = server.read();
        if msg.get("id").and_then(Value::as_i64) == Some(id) {
            break msg;
        }
        published |= msg.get("method").and_then(Value::as_str) == Some("textDocument/publishDiagnostics");
    };
    (completion_items(&answer["result"]), start.elapsed(), published)
}

/// A completion never waits for a run: during the first one the
/// installation's classes and packages answer, during a later one the last
/// run answers each kind of place.
#[test]
fn completion_answers_while_a_run_goes_on() {
    if !crate::support::installed() {
        return;
    }
    let lines = [
        "\\documentclass[]{article}",
        "\\usepackage{amsmath}",
        "\\usepackage[]{amsmath}",
        "\\begin{document}",
        "\\begin{ite",
        "\\sec",
        "\\end{document}",
        "\\documentclass{art",
        "\\usepackage{ams",
    ];
    let text = lines.join("\n") + "\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-running-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), &text).unwrap();
    let mut server = serve(&dir, true);
    let uri = fixture_uri(&dir.join("main.tex"));
    let at = |prefix: &str| {
        let line = lines.iter().rposition(|l| l.starts_with(prefix)).unwrap();
        let character = lines[line].find("[]").map_or(lines[line].len(), |i| i + 1);
        (line as u32, character as u32)
    };
    // (where, an item it offers)
    let places = [
        (at("\\documentclass{"), "article"),
        (at("\\usepackage{ams"), "amsmath"),
        (at("\\documentclass["), "11pt"),
        (at("\\usepackage["), "fleqn"),
        (at("\\begin{ite"), "itemize"),
        (at("\\sec"), "section"),
    ];
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
    );
    // the first run reads the kernel: the installation answers meanwhile
    let mut ran = false;
    for ((line, character), wanted) in &places[..2] {
        let (items, took, published) = timed_complete(&mut server, &uri, *line, *character);
        // never queued behind the run: answered before it published, or fast once it had
        assert!(!published || took < crate::support::under_load(COMPLETION_BOUND), "{wanted}: {took:?} after the run");
        ran |= published;
        assert!(labels(&items).contains(wanted), "{wanted}: {:?}", labels(&items));
    }
    if !ran {
        server.published();
    }
    // an edit, then the run it starts once the debounce is over
    let edited = text.replace("\\begin{document}", "\\usepackage{array}\n\\begin{document}");
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": edited }] }),
    );
    std::thread::sleep(Duration::from_millis(satex::project::config::LspConfig::default().debounce_ms) * 2);
    for ((line, character), wanted) in places {
        let line = if line >= 3 { line + 1 } else { line };
        let (items, took, published) = timed_complete(&mut server, &uri, line, character);
        assert!(!published || took < crate::support::under_load(COMPLETION_BOUND), "{wanted}: {took:?} after the run");
        assert!(labels(&items).contains(&wanted), "{wanted}: {:?}", labels(&items));
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A list that comes late is worth nothing, so a completion never waits for the engine past
/// `lsp.answer_ms`, whatever holds it. Here all of it does: an empty cache means a kernel to build, no name index and no
/// run. The text's own names answer meanwhile, and the list says it is not all. Bug pinned: the first questions after a
/// document opened waited up to 33 s for the kernel.
#[test]
fn a_completion_never_waits_for_a_cold_start() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\begin{document}\n\\section{One}\\label{sec:one}\n\\sec\n\\ref{sec\n\\ref{sec:two}\n\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-cold-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let wait = Duration::from_millis(satex::project::config::LspConfig::default().answer_ms);
    let set = ["--set", "limits.seconds=0", "--set", &format!("lsp.answer_ms={}", wait.as_millis())];
    let mut server = Server::start_with(&dir.join(".cache"), &dir, &set);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    let uri = fixture_uri(&dir.join("main.tex"));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
    );
    for (line, wanted) in [(3u32, "section"), (4, "sec:two"), (3, "section")] {
        let character = text.lines().nth(line as usize).unwrap().len();
        let start = std::time::Instant::now();
        let id = server.request(
            "textDocument/completion",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } }),
        );
        let list = server.response(id)["result"].clone();
        let took = start.elapsed();
        assert!(took < crate::support::under_load(Duration::from_secs(1)), "{wanted}: {took:?}");
        assert_eq!(list["isIncomplete"], true, "{wanted}: the rest is still to come");
        let items = completion_items(&list);
        assert!(labels(&items).contains(&wanted), "{wanted}: {:?}", labels(&items));
    }
    // the kernel is still being built: the server ends with it
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whatever a person waits on answers in time, with a part that holds or with nothing, and the engine drops
/// the question its asker gave up. Here an empty cache holds the engine with the kernel. A rename says why it cannot
/// start: an empty answer would say that the name cannot be renamed. Bug pinned: only completions had a bound, so a
/// hover or the light bulb's code actions waited out the kernel's build, one behind the other.
#[test]
fn no_question_waits_for_a_cold_start() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\newcommand{\\own}[1]{#1}\n\\begin{document}\n\\own{x}\n\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-cold-all-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let wait = Duration::from_millis(300);
    let set = ["--set", "limits.seconds=0", "--set", &format!("lsp.answer_ms={}", wait.as_millis())];
    let mut server = Server::start_with(&dir.join(".cache"), &dir, &set);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    let uri = fixture_uri(&dir.join("main.tex"));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
    );
    let at = json!({ "line": 3, "character": 2 });
    let place = json!({ "textDocument": { "uri": uri }, "position": at });
    let action = json!({ "textDocument": { "uri": uri }, "range": { "start": at, "end": at }, "context": { "diagnostics": [] } });
    let item = json!({ "label": "own", "data": { "uri": uri } });
    let asked = [
        ("textDocument/hover", &place, Value::Null),
        ("textDocument/signatureHelp", &place, Value::Null),
        ("textDocument/definition", &place, Value::Null),
        ("textDocument/prepareRename", &place, Value::Null),
        ("textDocument/codeAction", &action, json!([])),
        ("completionItem/resolve", &item, item.clone()),
    ];
    let start = std::time::Instant::now();
    let ids: Vec<i64> = asked.iter().map(|(method, params, _)| server.request(method, (*params).clone())).collect();
    // each on its own thread: their answers come in any order
    let mut answers = std::collections::HashMap::new();
    while answers.len() < ids.len() {
        let msg = server.read();
        if let Some(id) = msg["id"].as_i64().filter(|id| ids.contains(id)) {
            answers.insert(id, msg);
        }
    }
    let took = start.elapsed();
    assert!(took < crate::support::under_load(Duration::from_secs(1)), "{took:?}");
    for (id, (method, _, known)) in ids.iter().zip(&asked) {
        let answer = &answers[id];
        if *method == "textDocument/prepareRename" {
            let why = answer["error"]["message"].as_str().unwrap_or_default();
            assert!(why.contains("still being analyzed"), "{method}: {answer}");
        } else {
            assert_eq!(answer["result"], *known, "{method}: {answer}");
        }
    }
    // the kernel is still being built: the server ends with it
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A request the engine holds until the run ends (a code action: its edits are of the new text) never holds the
/// requests sent after it: a widget list and a completion asked meanwhile answer from the last finished run. Bug
/// pinned: the connection thread waited for each answer in turn, so "Open widget" and every completion waited for the
/// run behind the code action VS Code asks on each cursor move.
#[test]
fn a_held_request_does_not_hold_the_ones_after_it() {
    if !crate::support::installed() {
        return;
    }
    // a long body: an edit at its start reruns all of it
    let body: String = (0..400).map(|i| format!("\\section{{S{i}}}Text \\textbf{{b}} \\color{{accent}}x.\n")).collect();
    let text = format!(
        "\\documentclass{{article}}\n\\usepackage{{xcolor}}\n\\definecolor{{accent}}{{HTML}}{{0B3D91}}\n\\begin{{document}}\nStart\n{body}\\end{{document}}\n"
    );
    let dir = crate::support::tmp_root().join(format!("satex-lsp-held-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), &text).unwrap();
    let mut server = serve(&dir, true);
    let uri = fixture_uri(&dir.join("main.tex"));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
    );
    server.published();
    let edited = text.replacen("Start", "Started", 1);
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": edited }] }),
    );
    let at = |line: u32, character: u32| json!({ "line": line, "character": character });
    let zero = json!({ "start": at(5, 0), "end": at(5, 0) });
    let held = server.request(
        "textDocument/codeAction",
        json!({ "textDocument": { "uri": uri }, "range": zero, "context": { "diagnostics": [] } }),
    );
    // on the `accent` of the first section line
    let column = edited.lines().nth(5).unwrap().find("accent").unwrap() as u32 + 1;
    let view = server.request("satex/view", json!({ "textDocument": { "uri": uri }, "position": at(5, column) }));
    let completion =
        server.request("textDocument/completion", json!({ "textDocument": { "uri": uri }, "position": at(5, 2) }));
    let mut answered = Vec::new();
    let asked = [held, view, completion];
    while answered.len() < asked.len() {
        let msg = server.read();
        if let Some(id) = msg.get("id").and_then(Value::as_i64).filter(|id| asked.contains(id)) {
            answered.push(id);
            if id == view {
                assert!(msg["result"].as_array().is_some_and(|v| v.iter().any(|v| v["plugin"] == "color")), "{msg}");
            }
        }
    }
    assert_eq!(answered.last(), Some(&held), "the code action waits for the run, the others do not: {answered:?}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A document with one site of each type of name, for [`completion_follows_the_type_at_the_cursor`].
const TYPED_SITES: &str = r"\documentclass{article}
\usepackage{xcolor}
\usepackage{tikz}
\definecolor{brand}{HTML}{336699}
\begin{document}
\section{One}\label{sec:one}
\textcolor{brand}{x} \ref{sec:one} \cite{knuth}
\begin{tikzpicture}\node (alpha) {a}; \draw (alpha) -- (alpha.north);\end{tikzpicture}
\begin{verbatim}
\ref{
\end{verbatim}
% \ref{
\textbf{see \ref{} and \ref{sec:one} x}
\label{}
\color{}
\vspace{2c}
page 2c and more
\cite{knuth, }
\iffalse\colorbox{}\fi
\begin{thebibliography}{9}\bibitem{knuth} K.\end{thebibliography}
\input{part}
\end{document}
";

/// The column just after the `nth` (from 0) occurrence of `marker` on line `line` of `text`.
fn after(text: &str, line: usize, marker: &str, nth: usize) -> u32 {
    let l = text.lines().nth(line).unwrap();
    let at = l.match_indices(marker).nth(nth).unwrap_or_else(|| panic!("{marker} on {l}")).0;
    l[..at + marker.len()].encode_utf16().count() as u32
}

/// The completion items' labels at `line` after the `nth` `marker`.
fn names_after(server: &mut Server, uri: &str, text: &str, line: usize, marker: &str, nth: usize) -> Vec<String> {
    let items = complete(server, uri, line as u32, after(text, line, marker, nth));
    labels(&items).into_iter().map(str::to_string).collect()
}

/// Completion offers the names of the type at the cursor: labels, citations, colors, nodes and anchors, units.
/// None where the text defines a name, in a comment, in verbatim, after the argument closed, or in prose. A command
/// the run never called is probed, and another file of the project is typed the same.
#[test]
fn completion_follows_the_type_at_the_cursor() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-lsp-typed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), TYPED_SITES).unwrap();
    let part = "See \\ref{}.\n";
    std::fs::write(dir.join("part.tex"), part).unwrap();
    let mut server = serve(&dir, true);
    let (uri, _) = open_file(&mut server, &dir, "main.tex");
    let mut at = |line: usize, marker: &str, nth: usize| names_after(&mut server, &uri, TYPED_SITES, line, marker, nth);
    let has = |names: &[String], name: &str| names.iter().any(|n| n == name);
    // labels: an empty argument, nested in another group
    let refs = at(12, "\\ref{", 0);
    assert!(has(&refs, "sec:one") && !has(&refs, "brand") && !has(&refs, "knuth"), "{refs:?}");
    // a name being defined, a closed group before the cursor: no labels
    let defining = at(13, "\\label{", 0);
    assert!(!has(&defining, "sec:one"), "{defining:?}");
    let closed = at(12, " x", 0);
    assert!(!has(&closed, "sec:one"), "{closed:?}");
    // a comment, verbatim text
    assert!(at(11, "\\ref{", 0).is_empty(), "comment");
    let verbatim = at(9, "\\ref{", 0);
    assert!(!has(&verbatim, "sec:one"), "verbatim: {verbatim:?}");
    // colors, a command the run called and one it never called
    let colors = at(14, "\\color{", 0);
    assert!(has(&colors, "brand") && has(&colors, "red") && !has(&colors, "sec:one"), "{colors:?}");
    let probed = at(18, "\\colorbox{", 0);
    assert!(has(&probed, "brand"), "never called: {probed:?}");
    // a citation after a list's comma
    let cites = at(17, "knuth, ", 0);
    assert!(has(&cites, "knuth") && !has(&cites, "sec:one"), "{cites:?}");
    // nodes and a node's anchors
    let nodes = at(7, "-- (", 0);
    assert!(has(&nodes, "alpha"), "{nodes:?}");
    let anchors = at(7, "(alpha.", 0);
    assert!(has(&anchors, "north") && !has(&anchors, "alpha"), "{anchors:?}");
    // a unit after a number where a length goes, none in prose
    let units = at(15, "2c", 0);
    assert!(has(&units, "cm") && !has(&units, "pt"), "{units:?}");
    let prose = at(16, "2c", 0);
    assert!(!has(&prose, "cm"), "{prose:?}");
    // another file of the project, read through the document
    let (part_uri, _) = open_file(&mut server, &dir, "part.tex");
    let other = names_after(&mut server, &part_uri, part, 0, "\\ref{", 0);
    assert!(has(&other, "sec:one"), "{other:?}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Hover names what the text is by the same types: a color's value, a label's place.
#[test]
fn hover_follows_the_type_at_the_cursor() {
    if !crate::support::installed() {
        return;
    }
    let (mut server, uri, _, dir) = open_loaded("typed-hover", TYPED_SITES);
    let mut hover = |line: usize, marker: &str| {
        let character = after(TYPED_SITES, line, marker, 0) + 1;
        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } }),
        );
        server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string()
    };
    let color = hover(6, "\\textcolor{");
    assert!(color.contains("Color `brand`") && color.contains("| rgb | `0.2,0.4,0.6` |"), "{color}");
    let label = hover(6, "\\ref{");
    assert!(label.contains("Label `sec:one`"), "{label}");
    // the same word in prose is no label
    assert!(!hover(16, "page ").contains(": label"));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The text around a completion site varies (spaces, a line break, a
/// comment, an optional argument, a list before it): the candidates stay
/// the same.
#[test]
fn completion_candidates_survive_mutations_of_their_site() {
    if !crate::support::installed() {
        return;
    }
    let base = "\\documentclass{article}\n\\begin{document}\n\\section{One}\\label{sec:one}\\label{sec:two}\nSITE\n\\nocite{knuth,lamport}\n\\begin{thebibliography}{9}\\bibitem{knuth} K.\\bibitem{lamport} L.\\end{thebibliography}\n\\end{document}\n";
    // `|` marks the cursor
    let sites: [(&str, &[&str]); 2] = [
        (
            "\\ref{|}",
            &[
                "\\ref{|}",
                "\\ref {|}",
                "\\ref{ |}",
                "\\ref{%\n|}",
                "\\ref{\n  |}",
                "x\\ref{|} y",
                "\\ref{|}% c",
                "\\textbf{\\ref{|}}",
            ],
        ),
        (
            "\\cite{|}",
            &[
                "\\cite[p.~3]{|}",
                "\\cite{knuth, |}",
                "\\cite{knuth,% c\n|}",
                "\\cite {|}",
                "\\cite{lamport,\n|}",
                "\\emph{\\cite{|}}",
            ],
        ),
    ];
    let (mut server, uri, _, dir) = open_loaded("mutations", &base.replace("SITE", ""));
    let mut version = 1;
    let mut names = |site: &str| {
        let text = base.replace("SITE", &site.replace('|', ""));
        let offset = base.find("SITE").unwrap() + site.find('|').unwrap();
        let line = text[..offset].matches('\n').count() as u32;
        let character = text[..offset].rsplit('\n').next().unwrap().encode_utf16().count() as u32;
        version += 1;
        server.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text }] }),
        );
        server.published();
        let items = complete(&mut server, &uri, line, character);
        let mut found: Vec<String> = labels(&items).into_iter().map(str::to_string).collect();
        found.sort();
        found
    };
    for (first, variants) in sites {
        let expected = names(first);
        assert!(!expected.is_empty(), "{first}");
        for variant in variants {
            assert_eq!(names(variant), expected, "{variant} against {first}");
        }
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Published diagnostics name the version of the text they are of; an
/// edit back to text already analyzed publishes them again for its version,
/// so a client can drop those of a text it no longer has.
#[test]
fn diagnostics_name_the_version_they_are_of() {
    let text = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
    let (mut server, uri, published, dir) = open_unsaved("versions", text);
    assert_eq!(published["params"]["version"], 1, "{published}");
    let change = |server: &mut Server, version: i32, text: &str| {
        server.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text }] }),
        );
        server.published()
    };
    let broken = text.replace("x\n", "\\usetikzlib\n");
    let two = change(&mut server, 2, &broken);
    assert_eq!(two["params"]["version"], 2, "{two}");
    // the same text again: the same run, its findings now of version 3
    let three = change(&mut server, 3, &broken);
    assert_eq!(three["params"]["version"], 3, "{three}");
    assert_eq!(three["params"]["diagnostics"], two["params"]["diagnostics"]);
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

// --- type plugins (crates/editor/src/lsp/plugins) ---

/// [`open_loaded`] with `--set` flags for the server.
fn open_set(tag: &str, text: &str, sets: &[&str]) -> (Server, String, std::path::PathBuf) {
    open_with(tag, text, &[], sets)
}

/// [`open_set`] with more files beside `main.tex`.
fn open_with(tag: &str, text: &str, files: &[(&str, &str)], sets: &[&str]) -> (Server, String, std::path::PathBuf) {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), text).unwrap();
    for (name, body) in files {
        std::fs::write(dir.join(name), body).unwrap();
    }
    let mut args = vec!["--set", "limits.seconds=0"];
    for s in sets {
        args.extend(["--set", s]);
    }
    let mut server = Server::start_with(&crate::support::test_cache(), &dir, &args);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    let (uri, _) = open_file(&mut server, &dir, "main.tex");
    // the first findings may come before the run settles: wait out a debounce
    crate::support::pause(
        std::time::Duration::from_millis(satex::project::config::LspConfig::default().debounce_ms) * 2,
    );
    (server, uri, dir)
}

/// The result of `method` at 0-based `line`:`character`.
fn at(server: &mut Server, uri: &str, method: &str, line: u32, character: u32) -> Value {
    let p = json!({ "line": line, "character": character });
    let params = match method {
        "textDocument/codeAction" => {
            json!({ "textDocument": { "uri": uri }, "range": { "start": p, "end": p }, "context": { "diagnostics": [] } })
        }
        _ => json!({ "textDocument": { "uri": uri }, "position": p }),
    };
    let id = server.request(method, params);
    server.response(id)["result"].clone()
}

fn hover_md(v: &Value) -> String {
    v["contents"]["value"].as_str().unwrap_or_default().to_string()
}

/// The column of the first `needle` on 0-based `line` of `text`, plus `off`.
fn col(text: &str, line: usize, needle: &str, off: usize) -> u32 {
    (text.lines().nth(line).unwrap().find(needle).unwrap() + off) as u32
}

/// `em` and `ex` of the font in force where the length is read: `12pt` in an article at 10pt is
/// 1.2 em, and 12 / the x-height of cmr10 ex.
#[test]
fn units_hover_gives_em_and_ex_of_the_font_in_force() {
    // cmr10's x-height (`\fontdimen5`) in pt, as cmr10.tfm stores it
    const XHEIGHT: f64 = 4.30554;
    let text = "\\documentclass{article}\n\\begin{document}\nText \\vspace{12pt} and\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("units-font", text, &[]);
    let md = hover_md(&at(&mut server, &uri, "textDocument/hover", 2, col(text, 2, "12pt", 1)));
    let ex = format!("{:.2}", 12.0 / XHEIGHT);
    assert!(md.contains(&format!("≈ 1.2 em ≈ {ex} ex in cmr10 at 10pt")), "{md}");
    assert!(!md.contains("depend on the font"), "{md}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A length in the source: hover in every unit with the sp, each value a link that writes it
/// and says whether it is exact, a converter view; `\textwidth` shows its value when the run ended.
#[test]
fn units_plugin_converts_lengths() {
    let text = "\\documentclass{article}\n\\begin{document}\nText \\vspace{12pt} and \\hspace{24pt} \\the\\textwidth\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("units", text, &["type_plugins.units.units=[pt,cm,pc]"]);
    let c = col(text, 2, "12pt", 1);
    let md = hover_md(&at(&mut server, &uri, "textDocument/hover", 2, c));
    // everyday units in the headline (≈ where inexact), a to-scale bar, TeX's own units in a grid
    assert!(md.starts_with("### `12pt` ≈ [0.42 cm](command:satex.applyEdit?"), "{md}");
    assert!(md.contains("% of `\\textwidth`") && md.contains("| pc |") && md.contains("[786432]("), "{md}");
    assert!(!md.contains("TeX stores"), "{md}");
    // a grid row never makes the card scroll sideways
    assert!(md.lines().filter(|l| l.contains("---:")).all(|l| l.matches("---:").count() <= 5), "{md}");
    // a share of the widths the document sizes by, as links that write it
    assert!(md.contains("0.035`\\linewidth`](command:satex.applyEdit?") && md.contains("`\\columnwidth`"), "{md}");
    // each value is the action: no separate convert buttons
    let actions = at(&mut server, &uri, "textDocument/codeAction", 2, c);
    let titles: Vec<&str> = actions.as_array().unwrap().iter().filter_map(|a| a["title"].as_str()).collect();
    assert!(!titles.iter().any(|t| t.starts_with("Convert")), "{titles:?}");
    // 24pt is exactly 2pc (a pica is 12pt): its link writes `2pc`, marked exact
    let pica = hover_md(&at(&mut server, &uri, "textDocument/hover", 2, col(text, 2, "24pt", 2)));
    assert!(pica.contains("%222pc%22%2Ctrue%5D"), "{pica}");
    let views = at(&mut server, &uri, "satex/view", 2, c);
    assert_eq!(views[0]["plugin"], "units", "{views}");
    assert_eq!(views[0]["sections"][0]["kind"], "converter");
    assert_eq!(views[0]["sections"][0]["lo"], 786432);
    // a length register: its value when the run ended
    let md = hover_md(&at(&mut server, &uri, "textDocument/hover", 2, col(text, 2, "textwidth", 2)));
    assert!(
        md.contains("### `\\textwidth` at the end of the run = 345 pt ≈ 12.13 cm")
            && md.contains("100% of `\\textwidth`"),
        "{md}"
    );
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    // switched off: none of it
    let (mut server, uri, dir) = open_set("units-off", text, &["type_plugins.units.enabled=false"]);
    assert!(!hover_md(&at(&mut server, &uri, "textDocument/hover", 2, c)).contains("| cm |"));
    // (every finding still offers its two ignore actions; no conversion)
    let acts = at(&mut server, &uri, "textDocument/codeAction", 2, c);
    assert!(acts.as_array().unwrap().iter().all(|a| a["data"]["ignore"] == true), "{acts}");
    assert_eq!(at(&mut server, &uri, "satex/view", 2, c), json!([]));
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// TeX reads `2.5 cm` as one length: the hover converts it; `2 in` in prose is none.
#[test]
fn units_read_a_blank_before_the_unit() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\hspace{2.5 cm} and 2 in the box\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("units-blank", text, &[]);
    let md = hover_md(&at(&mut server, &uri, "textDocument/hover", 2, col(text, 2, "cm", 1)));
    assert!(md.starts_with("### `2.5 cm`"), "{md}");
    let prose = at(&mut server, &uri, "textDocument/hover", 2, col(text, 2, "in the", 1));
    assert!(!prose.to_string().contains("### `2 in`"), "{prose}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A page style another package sets (titleps) is not answered by offering fancyhdr over it.
#[test]
fn page_view_refuses_another_header_system() {
    let text = "\\documentclass{article}\n\\usepackage{titleps}\n\\newpagestyle{main}{\\sethead{A}{}{\\thepage}}\n\\pagestyle{main}\n\\begin{document}\nText\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("page-titleps", text, &[]);
    let views = at(&mut server, &uri, "satex/view", 0, 2);
    let s = &views.as_array().unwrap().iter().find(|v| v["plugin"] == "page").expect("a page view")["sections"][0];
    assert!(s["header"]["refuse"].as_str().is_some_and(|r| r.starts_with("titleps")), "{}", s["header"]);
    assert!(s["header"]["load"].is_null(), "{}", s["header"]);
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The index and bibliography managers open from the commands that belong to them: the hover of
/// `\printindex`, `\index`, `\makeindex`, `\bibliography` and `\cite`, and a lens on each first call.
#[test]
fn managers_open_from_their_commands() {
    let text = "\\documentclass{article}\n\\usepackage{makeidx}\n\\makeindex\n\\begin{document}\nSee\\index{graph} \\cite{k1}.\n\\printindex\n\\bibliography{refs}\n\\end{document}\n";
    let bib = "@book{k1, author={A. Author}, title={T}, year={2020}}\n";
    let (mut server, uri, dir) = open_with("managers", text, &[("refs.bib", bib)], &[]);
    let linked = |server: &mut Server, line: usize, needle: &str, title: &str, plugin: &str| {
        let md = hover_md(&at(server, &uri, "textDocument/hover", line as u32, col(text, line, needle, 1)));
        assert!(md.contains(&format!("[{title}](command:satex.openView?")) && md.contains(plugin), "{needle}: {md}");
    };
    linked(&mut server, 2, "makeindex", "Manage index…", "index");
    linked(&mut server, 4, "index", "Manage index…", "index");
    linked(&mut server, 5, "printindex", "Manage index…", "index");
    linked(&mut server, 4, "cite", "Manage bibliography…", "bibliography");
    linked(&mut server, 6, "bibliography", "Manage bibliography…", "bibliography");
    // the light bulb and the playground's hover button: a command that opens the manager
    let acts = at(&mut server, &uri, "textDocument/codeAction", 5, col(text, 5, "printindex", 1));
    assert!(
        acts.as_array()
            .unwrap()
            .iter()
            .any(|a| a["title"] == "Manage index…" && a["command"]["arguments"][2] == "index"),
        "{acts}"
    );
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses = server.response(id)["result"].clone();
    let on = |plugin: &str| -> Vec<u64> {
        let mut l: Vec<u64> = lenses
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["command"]["arguments"][2] == plugin)
            .map(|l| l["range"]["start"]["line"].as_u64().unwrap())
            .collect();
        l.sort_unstable();
        l
    };
    assert_eq!(on("index"), [2, 4, 5], "{lenses}");
    assert_eq!(on("bibliography"), [4, 6], "{lenses}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A line holding an `\index` call and a `\gls` use offers both managers: the gutter's mark is a choice of the
/// line's lenses, and a glossary key use is a place to open the glossary from, not only its print command. Bug
/// pinned: a line with `\index` showed the index alone.
#[test]
fn a_line_with_two_managers_offers_both() {
    let text = GLOSSARY
        .replace("\\end{document}", "\\printindex\nA \\gls{tree}\\index{x}.\n\\end{document}")
        .replace("\\usepackage{glossaries}", "\\usepackage{glossaries,makeidx}\n\\makeindex");
    let (mut server, uri, dir) = open_set("two-managers", &text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 7, 9);
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses = server.response(id)["result"].clone();
    let line = text.lines().position(|l| l.starts_with("A \\gls{tree}")).unwrap() as u64;
    let on = |plugin: &str| {
        lenses
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["command"]["arguments"][2] == plugin && l["range"]["start"]["line"] == line)
    };
    assert!(on("glossary") && on("index"), "line {line}: {lenses}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Without geometry the run's paper is still a named one: the papers geometry knows are offered.
#[test]
fn page_papers_without_geometry() {
    let text = "\\documentclass{article}\n\\begin{document}\nText\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("page-papers", text, &[]);
    let views = at(&mut server, &uri, "satex/view", 0, 2);
    let s = views.as_array().unwrap().iter().find(|v| v["plugin"] == "page").expect("a page view").clone();
    let names: Vec<&str> =
        s["sections"][0]["papers"].as_array().unwrap().iter().filter_map(|p| p["name"].as_str()).collect();
    for n in ["a4paper", "a5paper", "b5paper", "letterpaper", "legalpaper", "executivepaper"] {
        assert!(names.contains(&n), "{n} in {names:?}");
    }
    let letter =
        s["sections"][0]["papers"].as_array().unwrap().iter().find(|p| p["name"] == "letterpaper").unwrap().clone();
    assert_eq!(letter["w"], s["sections"][0]["run"]["paperwidth"][0], "{s}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The paper is named from the class's own options (`\ds@letterpaper`), not only geometry's
/// list: the browser has no geometry.sty. A class's own paper geometry does not know names it too.
#[test]
fn page_names_the_paper_from_class_options() {
    let page = |server: &mut Server, uri: &str| {
        let views = at(server, uri, "satex/view", 0, 2);
        views.as_array().unwrap().iter().find(|v| v["plugin"] == "page").expect("a page view")["sections"][0].clone()
    };
    let text = "\\documentclass[letterpaper]{article}\n\\begin{document}\nText\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("page-letter", text, &[]);
    let s = page(&mut server, &uri);
    // ANSI A is the same size: both names stand
    assert_eq!(s["paper"][0], "letterpaper", "the class's own name first: {} of {}", s["paper"], s["papers"]);
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    let cls = "\\LoadClass{article}\n\\DeclareOption{tallpaper}{\\setlength\\paperheight{30cm}\\setlength\\paperwidth{20cm}}\n\\ProcessOptions\n";
    let text = "\\documentclass[tallpaper]{tall}\n\\begin{document}\nText\n\\end{document}\n";
    let (mut server, uri, dir) = open_with("page-tall", text, &[("tall.cls", cls)], &[]);
    let s = page(&mut server, &uri);
    assert_eq!(s["paper"], json!(["tallpaper"]), "{}", s["papers"]);
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The page view says whether tagging is on and the tagging status of each package its edits
/// may load, from the installation's status file, loaded or not.
#[test]
fn page_tagging_statuses_of_its_packages() {
    if !crate::support::tagging_installed() {
        return;
    }
    let text = "\\DocumentMetadata{tagging=on}\n\\documentclass{article}\n\\begin{document}\nText\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("page-tagging", text, &[]);
    let views = at(&mut server, &uri, "satex/view", 1, 2);
    let s =
        views.as_array().unwrap().iter().find(|v| v["plugin"] == "page").expect("a page view")["sections"][0].clone();
    let t = &s["tagging"];
    assert_eq!(t["active"], true, "{t}");
    for p in ["geometry", "fancyhdr", "scrlayer-scrpage", "typearea"] {
        assert!(t["status"][p].is_string(), "{p} in {t}");
    }
    // the installation's list says geometry and fancyhdr are compatible
    assert_eq!(
        (t["status"]["geometry"].clone(), t["status"]["fancyhdr"].clone()),
        (json!("compatible"), json!("compatible")),
        "{t}"
    );
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// What the page style in force prints: plain puts the page number in the foot's centre,
/// fancyhdr's fields are its own.
#[test]
fn page_current_header_and_footer() {
    let page = |server: &mut Server, uri: &str| {
        let views = at(server, uri, "satex/view", 0, 2);
        views.as_array().unwrap().iter().find(|v| v["plugin"] == "page").expect("a page view")["sections"][0].clone()
    };
    let text = "\\documentclass{article}\n\\pagestyle{plain}\n\\begin{document}\nText\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("page-plain", text, &[]);
    let st = page(&mut server, &uri)["styles"].clone();
    assert_eq!(st["foot"]["odd"]["center"], "\\thepage", "{st}");
    assert_eq!((st["head"]["odd"]["left"].clone(), st["fancy"].clone()), (json!(""), json!(false)), "{st}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    let text = "\\documentclass{article}\n\\usepackage{fancyhdr}\n\\pagestyle{fancy}\n\\fancyhf{}\n\\fancyhead[L]{Left}\n\\fancyfoot[R]{\\thepage}\n\\begin{document}\nText\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("page-fancy", text, &[]);
    let st = page(&mut server, &uri)["styles"].clone();
    assert_eq!(st["fancy"], true, "{st}");
    assert_eq!(
        (st["head"]["odd"]["left"].clone(), st["foot"]["odd"]["right"].clone()),
        (json!("Left"), json!("\\thepage")),
        "{st}"
    );
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Page layout: the view gets the page geometry the run computed, geometry's options as written,
/// and with a KOMA class typearea's `DIV` and `BCOR`; lenses on the class and geometry, a link on its keys.
#[test]
fn page_plugin_reads_the_run_geometry() {
    let text = "\\documentclass{article}\n\\usepackage[margin=2cm]{geometry}\n\\begin{document}\nText\n\n\\section{One}\nMore\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("page", text, &[]);
    let page = |server: &mut Server, line, c| {
        let views = at(server, &uri, "satex/view", line, c);
        views.as_array().unwrap().iter().find(|v| v["plugin"] == "page").map(|v| v["sections"][0].clone())
    };
    let s = page(&mut server, 1, col(text, 1, "margin", 1)).expect("a page view on geometry's load");
    let len = |k: &str| s["run"][k][0].as_i64().unwrap();
    let cm2 = satex::engine::value::parse_dimen("2cm").unwrap();
    assert!((len("paperwidth") - 2 * cm2 - len("textwidth")).abs() < 8, "{s}");
    assert_eq!(s["geometry"]["global"]["args"][0]["keys"], json!([{ "key": "margin", "value": "2cm" }]), "{s}");
    assert_eq!(s["koma"], json!(null));
    assert!(s["papers"].as_array().unwrap().iter().any(|p| p["name"] == "a4paper"), "{s}");
    // a sectioning command and a blank line open it, other text not
    assert!(page(&mut server, 5, 1).is_some() && page(&mut server, 4, 0).is_some());
    assert!(page(&mut server, 3, 1).is_none());
    let md = hover_md(&at(&mut server, &uri, "textDocument/hover", 1, col(text, 1, "margin", 1)));
    assert!(md.contains("[Page layout…](command:satex.openView?"), "{md}");
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses = server.response(id)["result"].clone();
    let lines: Vec<u64> = lenses
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["command"]["arguments"][2] == "page")
        .map(|l| l["range"]["start"]["line"].as_u64().unwrap())
        .collect();
    assert_eq!(lines, [0, 1], "{lenses}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    let text = "\\documentclass[DIV=10,BCOR=5mm]{scrartcl}\n\\begin{document}\nText\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("page-koma", text, &[]);
    let views = at(&mut server, &uri, "satex/view", 0, 2);
    let s = views.as_array().unwrap().iter().find(|v| v["plugin"] == "page").expect("a page view").clone();
    let s = &s["sections"][0];
    assert_eq!(s["koma"]["div"], 10, "{s}");
    assert_eq!(s["koma"]["bcor"], satex::engine::value::parse_dimen("5mm").unwrap(), "{s}");
    assert_eq!(s["koma"]["args"][0]["text"], "DIV=10,BCOR=5mm", "{s}");
    assert_eq!(s["geometry"]["loaded"], false);
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The page view's snapshots printed by the server: `\usepackage{geometry}` suggested and written for a basic
/// class and memoir, typearea's `DIV` and `BCOR` kept as class options in KOMA, `\newgeometry` around a part loading
/// geometry with `pass`, a stale snapshot refused.
#[test]
fn page_snapshots_print_per_class_family() {
    let page = |server: &mut Server, uri: &str| {
        let views = at(server, uri, "satex/view", 0, 2);
        views.as_array().unwrap().iter().find(|v| v["plugin"] == "page").expect("a page view")["sections"][0].clone()
    };
    let print = |server: &mut Server, uri: &str, nodes: Value| {
        let id = server.request(
            "satex/dialogApply",
            json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": nodes }),
        );
        server.response(id)["result"].clone()
    };
    let write =
        |text: &str, uri: &str, out: &Value| applied(text, uri, &json!({ "changes": { uri: out["edits"] } }), &[]);
    let set = |node: &Value, keys: Value| {
        let mut n = node.clone();
        let k = n["args"].as_array().unwrap().iter().position(|a| a["keys"].is_array()).unwrap();
        n["args"][k]["keys"] = keys;
        n
    };
    let body = "\\begin{document}\nText\n\n\\section{One}\nMore\n\\end{document}\n";
    for class in ["article", "memoir"] {
        let text = format!("\\documentclass{{{class}}}\n{body}");
        let (mut server, uri, dir) = open_set(&format!("page-{class}"), &text, &[]);
        let s = page(&mut server, &uri);
        assert_eq!(s["family"], if class == "memoir" { "memoir" } else { "basic" }, "{s}");
        assert_eq!((s["koma"].clone(), s["geometry"]["global"]["range"].clone()), (Value::Null, Value::Null), "{s}");
        assert!(s["geometry"]["global"]["note"].as_str().is_some_and(|n| n.contains("geometry")), "suggested: {s}");
        // untouched, nothing written
        let out = print(&mut server, &uri, json!([s["geometry"]["global"]]));
        assert_eq!(out["edits"], json!([]), "{out}");
        let global = set(&s["geometry"]["global"], json!([{ "key": "margin", "value": "2cm" }, { "key": "a4paper" }]));
        let out = print(&mut server, &uri, json!([global]));
        let written = write(&text, &uri, &out);
        assert!(written.contains("\\usepackage[margin=2cm, a4paper]{geometry}\n\\begin{document}"), "{written}");
        // a part: \newgeometry at the section, \restoregeometry before the end, geometry loaded with `pass`
        let new = |name: &str, line: u32, keys: Value| {
            json!({ "kind": "call", "name": name, "args": if keys.is_null() { json!([]) } else { json!([{ "open": "{", "keys": keys }]) },
                "at": { "line": line, "character": 0 }, "line": true, "package": s["geometry"]["package"] })
        };
        let nodes = json!([
            new("newgeometry", 4, json!([{ "key": "left", "value": "3cm" }])),
            new("restoregeometry", 6, Value::Null)
        ]);
        let written = write(&text, &uri, &print(&mut server, &uri, nodes));
        assert!(written.contains("\\usepackage[pass]{geometry}\n\\begin{document}"), "{written}");
        assert!(
            written.contains("\n\\newgeometry{left=3cm}\n\\section{One}\nMore\n\\restoregeometry\n\\end{document}"),
            "{written}"
        );
        // fancyhdr for header fields, loaded before \pagestyle
        let fancy = |name: &str, args: Value| json!({ "kind": "call", "name": name, "args": args, "at": s["header"]["insert"], "line": true, "package": s["header"]["load"] });
        let nodes = json!([
            fancy("pagestyle", json!([{ "open": "{", "text": "fancy" }])),
            fancy("fancyhead", json!([{ "open": "[", "text": "R" }, { "open": "{", "text": "\\thepage" }]))
        ]);
        let written = write(&text, &uri, &print(&mut server, &uri, nodes));
        assert!(
            written
                .contains("\\usepackage{fancyhdr}\n\\pagestyle{fancy}\n\\fancyhead[R]{\\thepage}\n\\begin{document}"),
            "{written}"
        );
        server.shutdown();
        std::fs::remove_dir_all(dir).ok();
    }
    let text = format!("\\documentclass[DIV=10,BCOR=5mm]{{scrartcl}}\n{body}");
    let (mut server, uri, dir) = open_set("page-scrartcl", &text, &[]);
    let s = page(&mut server, &uri);
    assert_eq!((&s["class"], &s["family"]), (&json!("scrartcl"), &json!("koma")), "{s}");
    let koma = set(&s["koma"], json!([{ "key": "DIV", "value": "12" }, { "key": "BCOR", "value": "5mm" }]));
    let out = print(&mut server, &uri, json!([koma]));
    assert_eq!(out["edits"].as_array().map(Vec::len), Some(1), "only DIV's value: {out}");
    assert!(
        write(&text, &uri, &out).starts_with("\\documentclass[DIV=12,BCOR=5mm]{scrartcl}\n\\begin{document}"),
        "{out}"
    );
    // a snapshot of text that changed since is refused
    let mut stale = koma.clone();
    stale["text"] = json!("\\documentclass[DIV=9]{scrartcl}");
    assert!(print(&mut server, &uri, json!([stale])).is_null());
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Page options and heading styles: what the run ends with per level (KOMA's fonts, titlesec's or the class's
/// `\@startsection` format), the preamble call a change edits, `secnumdepth`, `\pagecolor` with the defined colors,
/// columns. Classes with their own headings are refused, and the printer loads titlesec and xcolor for what it
/// writes.
#[test]
fn page_styles_read_the_run_and_print() {
    let page = |server: &mut Server, uri: &str| {
        let views = at(server, uri, "satex/view", 0, 2);
        views.as_array().unwrap().iter().find(|v| v["plugin"] == "page").expect("a page view")["sections"][0].clone()
    };
    let print = |server: &mut Server, uri: &str, nodes: Value| {
        let id = server.request(
            "satex/dialogApply",
            json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": nodes }),
        );
        server.response(id)["result"].clone()
    };
    let write =
        |text: &str, uri: &str, out: &Value| applied(text, uri, &json!({ "changes": { uri: out["edits"] } }), &[]);
    let level =
        |s: &Value, n: &str| s["headings"]["levels"].as_array().unwrap().iter().find(|l| l["name"] == n).cloned();
    let body = "\\begin{document}\n\\section{One}\nText\n\\end{document}\n";
    // KOMA: the font is disposition then the element, the last \addtokomafont is edited
    let text = format!(
        "\\documentclass{{scrreprt}}\n\\usepackage{{xcolor}}\n\\addtokomafont{{section}}{{\\rmfamily}}\n{body}"
    );
    let (mut server, uri, dir) = open_set("styles-koma", &text, &[]);
    let s = page(&mut server, &uri);
    let h = &s["headings"];
    assert_eq!(h["scheme"], "koma", "{h}");
    let sec = level(&s, "section").expect("section");
    assert!(
        sec["font"].as_str().is_some_and(|f| f.contains("\\bfseries") && f.trim_end().ends_with("\\rmfamily")),
        "{sec}"
    );
    assert_eq!(sec["call"]["args"][1]["text"], "\\rmfamily", "{sec}");
    assert_eq!((sec["level"].clone(), level(&s, "chapter").unwrap()["level"].clone()), (json!(1), json!(0)), "{h}");
    assert_eq!(level(&s, "chapter").unwrap()["call"], Value::Null);
    assert!(h["ragged"]["raggedsection"]["text"].is_string(), "{h}");
    // the element's own font follows the disposition: `\\size@chapter` is `\\huge` here, a section's is not
    let ch = level(&s, "chapter").unwrap();
    assert!(ch["font"].as_str().is_some_and(|f| f.contains("\\huge")), "{ch}");
    assert!(!sec["font"].as_str().unwrap().contains("\\huge"), "{sec}");
    assert_eq!(h["secnumdepth"]["value"], 2, "scrreprt numbers down to subsections: {h}");
    assert!(h["switches"]["family"].as_array().is_some_and(|f| f.len() == 3), "{h}");
    assert!(s["pagecolor"]["colors"].as_array().unwrap().iter().any(|c| c["name"] == "red"), "xcolor's colors");
    assert_eq!(s["columns"]["two"], false);
    // an edited call and new ones: the printer writes them where they belong
    let mut call = sec["call"].clone();
    call["args"][1]["text"] = json!("\\rmfamily\\color{red}");
    let new = |s: &Value, name: &str, args: Value| json!({ "kind": "call", "name": name, "args": args, "at": s["headings"]["insert"], "line": true });
    let nodes = json!([call, new(&s, "pagecolor", json!([{ "open": "{", "text": "yellow" }]))]);
    let written = write(&text, &uri, &print(&mut server, &uri, nodes));
    assert!(
        written.contains("\\addtokomafont{section}{\\rmfamily\\color{red}}\n\\pagecolor{yellow}\n\\begin{document}"),
        "{written}"
    );
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    // article: the class's format, titlesec and xcolor loaded for a new \titleformat*
    let text = format!("\\documentclass{{article}}\n{body}");
    let (mut server, uri, dir) = open_set("styles-article", &text, &[]);
    let s = page(&mut server, &uri);
    assert_eq!(s["headings"]["scheme"], "titlesec", "{s}");
    assert!(level(&s, "chapter").is_none());
    let sec = level(&s, "section").expect("section");
    assert_eq!(
        (sec["font"].as_str().map(|f| f.split_whitespace().collect::<String>()), sec["level"].clone()),
        (Some("\\normalfont\\Large\\bfseries".into()), json!(1)),
        "{sec}"
    );
    assert_eq!(s["pagecolor"]["defined"], false);
    let mut n = new(
        &s,
        "titleformat",
        json!([{ "open": "{", "text": "\\section" }, { "open": "{", "text": "\\normalfont\\Large\\bfseries\\color{blue}" }]),
    );
    n["star"] = json!(true);
    let out = print(&mut server, &uri, json!([n]));
    let written = write(&text, &uri, &out);
    assert!(
        written.contains("\\titleformat*{\\section}{\\normalfont\\Large\\bfseries\\color{blue}}\n\\begin{document}"),
        "{written}"
    );
    assert!(written.contains("\\usepackage{titlesec}") && written.contains("color}"), "{written}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    // titlesec loaded: its stored format; book's chapter head stays the class's
    let text =
        format!("\\documentclass{{book}}\n\\usepackage{{titlesec}}\n\\titleformat*{{\\section}}{{\\itshape}}\n{body}");
    let (mut server, uri, dir) = open_set("styles-titlesec", &text, &[]);
    let s = page(&mut server, &uri);
    let sec = level(&s, "section").expect("section");
    assert_eq!(
        (sec["font"].as_str().map(str::trim), sec["call"]["args"][1]["text"].clone()),
        (Some("\\itshape"), json!("\\itshape")),
        "{sec}"
    );
    let ch = level(&s, "chapter").expect("chapter");
    assert!(ch["font"].is_string() || ch["refuse"].is_string(), "{ch}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    // memoir (also with titlesec loaded) and beamer: refused
    for (class, more) in [("memoir", ""), ("memoir", "\\usepackage{titlesec}\n"), ("beamer", "")] {
        let text = format!("\\documentclass{{{class}}}\n{more}{body}");
        let (mut server, uri, dir) = open_set(&format!("styles-{class}{}", more.len()), &text, &[]);
        let s = page(&mut server, &uri);
        assert!(s["headings"]["refuse"].is_string(), "{class}: {}", s["headings"]);
        server.shutdown();
        std::fs::remove_dir_all(dir).ok();
    }
}

/// A write that adds a name the run lacks loads the package whose definition takes the call as written.
/// `\includegraphics[width=…]` needs graphicx: graphics defines the command and is the most loaded, but its
/// `[llx,lly]` reads to the document's end for a comma (the playground's Insert ▸ Figure built with 2 errors). A
/// plain `\includegraphics{x}` keeps graphics.
#[test]
fn snapshot_load_follows_the_call_shape() {
    let text = "\\documentclass{article}\n\\begin{document}\nHello.\n\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("provider-shape", text, &[]);
    let views = at(&mut server, &uri, "satex/view", 2, 0);
    assert!(views.is_array(), "{views}");
    let keyed = snapshot_write(&mut server, &uri, text, "\\includegraphics[width=0.8\\linewidth]{example-image}\n");
    assert!(keyed.contains("\\usepackage{graphicx}\n"), "{keyed}");
    let plain = snapshot_write(&mut server, &uri, text, "\\includegraphics{example-image}\n");
    assert!(plain.contains("\\usepackage{graphics}\n"), "{plain}");
    // a graphic no tree holds (the playground's bundle before it fetched `example-image`): the
    // call's keys still decide, not the missing file
    let missing = snapshot_write(&mut server, &uri, text, "\\includegraphics[width=1cm]{no-such-graphic-anywhere}\n");
    assert!(missing.contains("\\usepackage{graphicx}\n"), "{missing}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The playground's Insert ▸ Figure writes into a document whose preamble holds definitions only (the e2e
/// scenario `ins-figure-toolbar`): the package goes on the line after `\\documentclass`, never nowhere.
#[test]
fn snapshot_load_in_a_preamble_of_definitions() {
    let text = "\\documentclass{article}\n\\newcommand{\\greet}[1]{Hello, #1!}\n\\newcommand{\\section}{Oops}\n\\begin{document}\n\\greet{world}\n\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("provider-defs", text, &[]);
    let views = at(&mut server, &uri, "satex/view", 4, 0);
    assert!(views.is_array(), "{views}");
    let out = snapshot_write_at(&mut server, &uri, text, "\\includegraphics[width=0.8\\linewidth]{example-image}\n", 5);
    assert!(out.starts_with("\\documentclass{article}\n\\usepackage{graphicx}\n"), "{out}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// One planner places every package load ([`satex::linter::fix::Edits::load`]), from the run's loads: after
/// the last `\\usepackage` or `\\RequirePackage` of the document whatever list form they use, after
/// `\\documentclass[options]` when none, never twice. Pins the text planner's cases it replaced.
#[test]
fn snapshot_load_places_follow_the_runs_loads() {
    let tail = "\\begin{document}\nHello.\n\n\\end{document}\n";
    let write = |tag: &str, head: &str, files: &[(&str, &str)]| {
        let text = format!("{head}{tail}");
        let (mut server, uri, dir) = open_with(tag, &text, files, &[]);
        let line = head.matches('\n').count() as u32 + 2;
        assert!(at(&mut server, &uri, "satex/view", line, 0).is_array());
        let out = snapshot_write_at(&mut server, &uri, &text, "\\includegraphics[width=1cm]{example-image}\n", line);
        server.shutdown();
        std::fs::remove_dir_all(dir).ok();
        out
    };
    let lists = write(
        "load-lists",
        "\\documentclass[a4paper]{article}\n\\usepackage[T1]{fontenc}\n\\usepackage{amsmath, array} % math\n\\RequirePackage{xcolor}\n\\newcommand{\\a}{b}\n",
        &[],
    );
    assert!(lists.contains("\\RequirePackage{xcolor}\n\\usepackage{graphicx}\n\\newcommand"), "{lists}");
    let class = write("load-class", "\\documentclass[a4paper]{article}\n\\newcommand{\\a}{b}\n", &[]);
    assert!(class.starts_with("\\documentclass[a4paper]{article}\n\\usepackage{graphicx}\n\\newcommand"), "{class}");
    let loaded = write("load-twice", "\\documentclass{article}\n\\usepackage{amsmath,graphicx}\n", &[]);
    assert_eq!(loaded.matches("graphicx").count(), 1, "{loaded}");
}

/// prepareRename answers from the name under the cursor alone (the editor asks it on every menu, the sites wait
/// for the rename): the word's range and key, nothing for a word the project neither declares nor spells as a key.
/// Pins the editor menu waiting a second on a thesis (sweep 2026-11-19).
#[test]
fn prepare_rename_is_the_word_and_its_key() {
    let line = "\\section{A}\\label{seca} Hello \\greet{x} and \\ref{seca}.";
    let text = format!(
        "\\documentclass{{article}}\n\\newcommand{{\\greet}}[1]{{Hi #1}}\n\\begin{{document}}\n{line}\n\\end{{document}}\n"
    );
    let (mut server, uri, dir) = open_set("prepare-rename", &text, &[]);
    let col = |w: &str| line.find(w).unwrap() as u32;
    let greet = at(&mut server, &uri, "textDocument/prepareRename", 3, col("\\greet") + 2);
    assert_eq!(greet["placeholder"], "greet", "{greet}");
    let (from, to) = (col("\\greet") + 1, col("\\greet") + 6);
    assert_eq!(
        greet["range"],
        json!({ "start": { "line": 3, "character": from }, "end": { "line": 3, "character": to } })
    );
    let key = at(&mut server, &uri, "textDocument/prepareRename", 3, col("seca}.") + 1);
    assert_eq!(key["placeholder"], "seca", "{key}");
    let word = at(&mut server, &uri, "textDocument/prepareRename", 3, col("Hello") + 1);
    assert!(word.is_null(), "{word}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Writes `body` as a snapshot at line 3 of `text` and returns the document after the edits.
fn snapshot_write(server: &mut Server, uri: &str, text: &str, body: &str) -> String {
    snapshot_write_at(server, uri, text, body, 3)
}

/// [`snapshot_write`] at `line`.
fn snapshot_write_at(server: &mut Server, uri: &str, text: &str, body: &str, line: u32) -> String {
    let range = json!({ "start": { "line": line, "character": 0 }, "end": { "line": line, "character": 0 } });
    let node = json!({ "kind": "text", "name": "", "star": false, "args": [], "range": range, "text": "", "body_at": [0, 0], "body": body });
    let id = server
        .request("satex/dialogApply", json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": [node] }));
    let out = server.response(id)["result"].clone();
    applied(text, uri, &json!({ "changes": { uri: out["edits"] } }), &[])
}

/// A write that defines a name itself (Extract to \newcommand writes the definition and its use) loads no package
/// for it though the run lacks the name: the run's definers read the written text. Pins `\usepackage{cclicenses}`
/// written above an extracted `\newcommand{\nd}` (sweep 2026-11-19). Control: the same call alone loads its
/// package.
#[test]
fn snapshot_loads_nothing_for_a_name_it_defines() {
    let text = "\\documentclass{article}\n\\begin{document}\nHello.\n\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("provider-own", text, &[]);
    let views = at(&mut server, &uri, "satex/view", 2, 0);
    assert!(views.is_array(), "{views}");
    let used = snapshot_write(&mut server, &uri, text, "\\includegraphics{x}\n");
    assert!(used.contains("\\usepackage{graphics}\n"), "{used}");
    let defined =
        snapshot_write(&mut server, &uri, text, "\\newcommand{\\includegraphics}[1]{#1}\n\\includegraphics{x}\n");
    assert!(!defined.contains("\\usepackage"), "{defined}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Page numbering: the page view lists where numbering may restart (`\frontmatter`, `\mainmatter`, each
/// `\pagenumbering`) and whether `page` restarts per chapter. A new style goes on the line after its mark, which sets
/// its own first, and the chapter reset goes in the preamble.
#[test]
fn page_numbering_points_and_print() {
    let text = "\\documentclass{book}\n\\begin{document}\n\\frontmatter\n\\pagenumbering{alph}\nFront\n\\mainmatter\n\\chapter{One}\nText\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("page-numbering", text, &[]);
    let views = at(&mut server, &uri, "satex/view", 0, 2);
    let s =
        views.as_array().unwrap().iter().find(|v| v["plugin"] == "page").expect("a page view")["sections"][0].clone();
    let n = &s["numbering"];
    let names: Vec<_> =
        n["marks"].as_array().unwrap().iter().map(|m| m["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["frontmatter", "mainmatter"], "{n}");
    assert_eq!(n["calls"][0]["node"]["args"][0]["text"], "alph", "{n}");
    assert_eq!((n["chapters"].clone(), n["per_chapter"].clone()), (json!(true), json!(false)), "{n}");
    let main = &n["marks"][1];
    let nodes = json!([
        { "kind": "call", "name": "pagenumbering", "args": [{ "open": "{", "text": "Roman" }], "at": main["at"], "line": true },
        { "kind": "call", "name": "counterwithin", "star": true, "args": [{ "open": "{", "text": "page" }, { "open": "{", "text": "chapter" }], "at": n["insert"], "line": true },
    ]);
    let id = server
        .request("satex/dialogApply", json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": nodes }));
    let out = server.response(id)["result"].clone();
    let written = applied(text, &uri, &json!({ "changes": { uri.clone(): out["edits"] } }), &[]);
    assert!(written.contains("\\mainmatter\n\\pagenumbering{Roman}\n\\chapter{One}"), "{written}");
    assert!(written.contains("\\counterwithin*{page}{chapter}\n\\begin{document}"), "{written}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Colors with xcolor: items with their hex, hover in every model, mixed expressions, a picker writing
/// `[model]{spec}` into `\color`, `\definecolor` in a TikZ-like key, VS Code's presentation, and `\definecolor` model
/// conversions.
#[test]
fn color_plugin_with_xcolor() {
    let text = "\\documentclass{article}\n\\usepackage{xcolor}\n\\definecolor{brand}{rgb}{0,0.5,0.5}\n\\begin{document}\n\\color{brand} \\textcolor{red!40!blue}{x} \\color{}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("color", text, &[]);
    // a hover waits for the run, a completion does not
    let c = col(text, 4, "brand", 1);
    let md = hover_md(&at(&mut server, &uri, "textDocument/hover", 4, c));
    assert!(md.contains("| HTML | `008080` |") && md.contains("| cmyk | `1,0,0,0.5` |"), "{md}");
    let items = complete(&mut server, &uri, 4, col(text, 4, "{}", 1));
    let brand = items.iter().find(|i| i["label"] == "brand").expect("brand offered");
    assert_eq!(brand["detail"], "#008080");
    let mixed = hover_md(&at(&mut server, &uri, "textDocument/hover", 4, col(text, 4, "red!40", 1)));
    assert!(mixed.contains("`660099`"), "{mixed}");
    let views = at(&mut server, &uri, "satex/view", 4, c);
    let color = &views[0]["sections"][0];
    assert_eq!(color["kind"], "color", "{views}");
    assert_eq!(color["models"][0], "HTML");
    // the command's snapshot: the view fills `[model]{spec}`, the printer writes it
    let mut own = color["apply"]["nodes"]["own"].clone();
    assert_eq!(own["name"], "color", "{color}");
    (own["args"][0]["text"], own["args"][1]["text"]) = (json!("HTML"), json!("FF0000"));
    let id = server
        .request("satex/dialogApply", json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": [own] }));
    let out = server.response(id)["result"].clone();
    let written = applied(text, &uri, &json!({ "changes": { &uri: out["edits"] } }), &[]);
    assert!(written.contains("\n\\color[HTML]{FF0000} \\textcolor"), "{out}");
    let group = |name: &str| {
        color["defined"].as_array().unwrap().iter().find(|d| d["name"] == name).map(|d| d["group"].clone())
    };
    // each color names who defined it: the document's own, else the package file
    // (TeX Live 2019's expl3 defines no `red`: its `expl3-code.tex` has no such `\color_set:nnn`)
    let red = match crate::support::installed_file_has("expl3-code.tex", "\\color_set:nnn { red }") {
        true => "kernel",
        false => "xcolor",
    };
    assert_eq!((group("brand"), group("red")), (Some(json!("document")), Some(json!(red))), "{color}");
    let id = server.request(
        "textDocument/colorPresentation",
        json!({ "textDocument": { "uri": uri }, "color": { "red": 1.0, "green": 0.0, "blue": 0.0, "alpha": 1.0 },
                "range": { "start": { "line": 4, "character": c - 1 }, "end": { "line": 4, "character": c + 4 } } }),
    );
    let shown = server.response(id)["result"].clone();
    assert_eq!(shown[0]["textEdit"]["newText"], "[HTML]{FF0000}", "{shown}");
    let id = server.request("textDocument/documentColor", json!({ "textDocument": { "uri": uri } }));
    let colors = server.response(id)["result"].clone();
    assert!(colors.as_array().is_some_and(|c| !c.is_empty()), "{colors}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A color is named as its file writes it, also under an engine that reads bytes. Pins `Käse` shown grey as
/// `KÃ¤se`, and one click that wrote the grey over the author's color.
#[test]
fn a_color_s_name_with_an_umlaut_is_the_written_one() {
    let text = "\\documentclass{article}\n\\usepackage{xcolor}\n\\definecolor{Käse}{rgb}{0,0.5,0.5}\n\\begin{document}\n\\textcolor{Käse}{x}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("color-umlaut", text, &[]);
    for line in [2, 4] {
        let view =
            at(&mut server, &uri, "satex/view", line, col(text, line as usize, "Käse", 1))[0]["sections"][0].clone();
        let names: Vec<&str> =
            view["defined"].as_array().into_iter().flatten().filter_map(|d| d["name"].as_str()).collect();
        assert!(names.contains(&"Käse"), "{names:?}");
        assert_eq!((&view["name"], view["rgb"][1].as_f64()), (&json!("Käse"), Some(0.5)), "line {line}: {view}");
    }
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The picker changes the color and nothing else. On a definition it rewrites model and spec, never the name
/// (every use would point at an undefined color), and at a use the colored text stays. Pins
/// `\definecolor[rgb]{…}{}{}` and `\textcolor[rgb]{…}{}`, both written by an Apply of 2026-12-19.
#[test]
fn color_plugin_keeps_what_it_does_not_change() {
    let text = "\\documentclass{article}\n\\usepackage{xcolor}\n\\definecolor{brand}{rgb}{0,0.5,0.5}\n\\colorlet{soft}{brand!40}\n\\begin{document}\n\\textcolor{brand}{words}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("color-keeps", text, &[]);
    let mut view = |line: usize, name: &str| {
        at(&mut server, &uri, "satex/view", line as u32, col(text, line, name, 1))[0]["sections"][0].clone()
    };
    let (def, let_, used) = (view(2, "brand"), view(3, "soft"), view(5, "brand"));
    // a definition: the name is no place for another color's name
    assert!(def["pick"].is_null() && let_["pick"].is_null() && !used["pick"].is_null(), "{def} {let_} {used}");
    // `\colorlet`'s value is an expression: nothing to write `{model}{spec}` into
    assert!(let_["apply"].is_null(), "{let_}");
    let mut write = |mut node: Value, first: usize| {
        (node["args"][first]["text"], node["args"][first + 1]["text"]) = (json!("HTML"), json!("FF0000"));
        let id = server.request(
            "satex/dialogApply",
            json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": [node] }),
        );
        let out = server.response(id)["result"].clone();
        applied(text, &uri, &json!({ "changes": { &uri: out["edits"] } }), &[])
    };
    let defined = write(def["apply"]["nodes"]["def"].clone(), 2);
    assert_eq!(defined, text.replace("{rgb}{0,0.5,0.5}", "{HTML}{FF0000}"));
    let own = used["apply"]["nodes"]["own"].clone();
    assert_eq!(own["args"][2]["text"], "words", "the view keeps it: {own}");
    assert_eq!(write(own, 0), text.replace("\\textcolor{brand}", "\\textcolor[HTML]{FF0000}"));
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A `\definecolor`'s spec converts to another model. Red: the name a `\definecolor` defines
/// has no color type at the cursor yet (no slot, no use), so no plugin triggers there.
#[test]
fn color_plugin_converts_a_definition() {
    let text = "\\documentclass{article}\n\\usepackage{xcolor}\n\\definecolor{brand}{rgb}{0,0.5,0.5}\n\\begin{document}\n\\color{brand} x\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("color-def", text, &[]);
    // the definition's spec in another model: a link on the hover's value
    let md = hover_md(&at(&mut server, &uri, "textDocument/hover", 2, col(text, 2, "brand", 1)));
    assert!(md.contains("%7BHTML%7D%7B008080%7D"), "{md}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Without xcolor the picker defines a color in a model the color package reads; switched off,
/// no items, swatches or views.
#[test]
fn color_plugin_without_xcolor_and_off() {
    let text = "\\documentclass{article}\n\\usepackage{color}\n\\definecolor{brand}{rgb}{0,0.5,0.5}\n\\begin{document}\n\\color{brand} x\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("color-plain", text, &[]);
    let c = col(text, 4, "brand", 1);
    let views = at(&mut server, &uri, "satex/view", 4, c);
    let color = &views[0]["sections"][0];
    assert_eq!(color["models"], json!(["rgb", "cmyk", "gray"]), "{views}");
    // a definition before `\begin{document}` and the fresh name in place; color defines \definecolor
    let nodes = &color["apply"]["nodes"];
    assert_eq!(color["apply"]["name"], "mycolor");
    let mut define = nodes["define"].clone();
    assert_eq!((define["name"].as_str(), define["at"]["line"].as_u64()), (Some("definecolor"), Some(3)), "{color}");
    for (k, t) in ["mycolor", "rgb", "1,0,0"].into_iter().enumerate() {
        define["args"][k]["text"] = json!(t);
    }
    let mut name = nodes["name"].clone();
    name["body"] = json!("mycolor");
    let id = server.request(
        "satex/dialogApply",
        json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": [define, name] }),
    );
    let out = server.response(id)["result"].clone();
    let written = applied(text, &uri, &json!({ "changes": { &uri: out["edits"] } }), &[]);
    assert!(written.contains("\\definecolor{mycolor}{rgb}{1,0,0}\n\\begin{document}\n\\color{mycolor} x"), "{out}");
    assert!(!written.contains("xcolor"), "color defines \\definecolor: {out}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    let (mut server, uri, dir) = open_set("color-off", text, &["type_plugins.color.enabled=false"]);
    // the core's names a `\csname` formed stay; the plugin's color items (kind 16) go
    assert!(complete(&mut server, &uri, 4, c).iter().all(|i| i["kind"] != 16));
    assert_eq!(at(&mut server, &uri, "satex/view", 4, c), json!([]));
    let id = server.request("textDocument/documentColor", json!({ "textDocument": { "uri": uri } }));
    assert_eq!(server.response(id)["result"], json!([]));
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// After a switch in a key list, `, ` offers the family's keys and no units (a length written
/// before is no number at the cursor); after a choice key's `=` its choices, not the keys.
#[test]
fn key_list_after_a_switch_offers_keys_not_units() {
    let text = "\\documentclass{article}\n\\usepackage{pgfkeys}\n\\newif\\ifdemodraft\n\\pgfkeys{/demo/.is family, /demo,\n  width/.initial=6bp,\n  draft/.is if=demodraft,\n  mode/.is choice, mode/fast/.code={}, mode/safe/.code={},\n}\n\\begin{document}\n\\pgfkeys{/demo/mode=fast, /demo/draft, }\n\\pgfkeys{/demo/width=6bp, /demo/mode=}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("keys-switch", text, &[]);
    let after = complete(&mut server, &uri, 9, col(text, 9, ", }", 2));
    assert!(!after.iter().any(|i| i["kind"] == 11), "units offered: {:?}", labels(&after));
    assert!(labels(&after).iter().any(|l| l.starts_with("/demo/width")), "{:?}", labels(&after));
    let values = complete(&mut server, &uri, 10, col(text, 10, "}", 0));
    assert_eq!(labels(&values), ["fast", "safe"]);
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Hovering in a formula shows it as the run set it, a user macro expanded: on a letter and on
/// the macro's own name.
#[test]
fn hovering_inline_math_shows_the_formula_set() {
    let text = "\\documentclass{article}\n\\usepackage{amsmath}\n\\newcommand\\norm[1]{\\lVert#1\\rVert}\n\\begin{document}\nSo $\\norm{x}^2$ holds.\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("math-hover", text, &[]);
    for (needle, off) in [("x}", 0), ("\\norm", 2)] {
        let md = hover_md(&at(&mut server, &uri, "textDocument/hover", 4, col(text, 4, needle, off)));
        assert!(md.contains("`‖x‖^2`") && md.contains("data:image/svg+xml"), "{needle}: {md}");
    }
    // plain text has no formula
    let md = hover_md(&at(&mut server, &uri, "textDocument/hover", 4, col(text, 4, "holds", 1)));
    assert!(!md.contains("Formula"), "{md}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A symbol of the kernel's or AMS math fonts shows as its character in the run's formula, never as the
/// missing-glyph box. Pins `\sqcup` and `\sqcap` (cmsy slots 0x74, 0x75, missing from the default symbol table)
/// drawn as a box in the hover and Typeset view, and an AMS symbol (`\lessdot`, msbm) whose family number the
/// document decides.
#[test]
fn hovering_a_formula_shows_every_font_symbol() {
    let text = "\\documentclass{article}\n\\usepackage{amssymb}\n\\begin{document}\n$p \\sqcup q \\sqcap r \\lessdot s \\circlearrowleft t \\mathbb{R}$\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("math-symbols", text, &[]);
    let md = hover_md(&at(&mut server, &uri, "textDocument/hover", 3, col(text, 3, "sqcup", 1)));
    assert!(md.contains("`p⊔q⊓r⋖s↺tℝ`"), "{md}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Keys of a keyval family (graphicx's `Gin`) show their docs on hover, with or without a value.
#[test]
fn hovering_a_graphics_key_shows_it() {
    if !crate::support::installed_file_has("graphicx.sty", "{Gin}{alt}") {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\includegraphics[width=1cm, alt={a plot}, clip]{example-image}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("gin-hover", text, &[]);
    for key in ["width", "alt", "clip"] {
        let md = hover_md(&at(&mut server, &uri, "textDocument/hover", 3, col(text, 3, key, 1)));
        assert!(md.contains(&format!("Key `{key}`")), "{key}: {md}");
    }
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A graphics key's item says in words what it takes, and resolves to docs read off its code.
#[test]
fn graphics_key_items_explain_themselves() {
    if !crate::support::installed_file_has("graphicx.sty", "{Gin}{alt}") {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\includegraphics[]{example-image}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("gin-complete", text, &[]);
    let items = complete(&mut server, &uri, 3, col(text, 3, "]", 0));
    let find = |label: &str| items.iter().find(|i| i["label"] == label).cloned().expect(label);
    let alt = find("alt");
    assert!(alt["detail"].as_str().is_some_and(|d| d.starts_with("needs a value") && d.ends_with("Gin")), "{alt}");
    let clip = find("clip");
    assert!(clip["detail"].as_str().is_some_and(|d| d.starts_with("default true")), "{clip}");
    let docs = |item: Value, server: &mut Server| {
        let id = server.request("completionItem/resolve", item);
        server.response(id)["result"]["documentation"]["value"].as_str().unwrap_or_default().to_string()
    };
    let width = docs(find("width"), &mut server);
    assert!(width.contains("Sets `\\Gin@ewidth` to the value") && width.contains("graphicx.sty:"), "{width}");
    let alt = docs(alt, &mut server);
    assert!(alt.contains("Key `alt`") && alt.contains("needs a value") && alt.contains("code is empty"), "{alt}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Key lists: completion with nothing typed after `,`, a family that goes on with its keys, hover
/// docs on a family; switched off, no key items.
#[test]
fn keys_plugin_completes_and_documents_keys() {
    let text = "\\documentclass{article}\n\\usepackage{pgfkeys}\n% /demo is a good family\n\\pgfkeys{/demo/.is family}\n\\pgfkeys{/demo,\n  mode/.is choice, mode/fast/.code={}, mode/safe/.code={},\n  width/.initial=2cm,\n}\n\\begin{document}\n\\pgfkeys{/demo/mode=fast, /demo}\n\\pgfkeys{/demo/mode=fast, }\n\\pgfkeys{/de}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("keys", text, &[]);
    let empty = complete(&mut server, &uri, 10, col(text, 10, ", }", 2));
    assert!(labels(&empty).iter().any(|l| l.starts_with("/demo")), "{:?}", labels(&empty));
    let family = complete(&mut server, &uri, 11, col(text, 11, "}", 0));
    let demo = family.iter().find(|i| i["label"] == "/demo").expect("the family offered");
    assert_eq!(demo["textEdit"]["newText"], "/demo/", "{demo}");
    assert_eq!(demo["command"]["command"], "editor.action.triggerSuggest");
    let md = hover_md(&at(&mut server, &uri, "textDocument/hover", 9, col(text, 9, ", /demo", 4)));
    assert!(md.contains("is family") && md.contains("good family"), "{md}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    let (mut server, uri, dir) = open_set("keys-off", text, &["type_plugins.keys.enabled=false"]);
    let family = complete(&mut server, &uri, 11, col(text, 11, "}", 0));
    assert!(!labels(&family).contains(&"/demo"), "{:?}", labels(&family));
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The text `range` (an LSP range) covers in `text`.
fn ranged(text: &str, range: &Value) -> String {
    let at = |p: &Value| {
        let line = p["line"].as_u64().unwrap() as usize;
        let start: usize = text.split_inclusive('\n').take(line).map(str::len).sum();
        start + p["character"].as_u64().unwrap() as usize
    };
    text[at(&range["start"])..at(&range["end"])].to_string()
}

/// A float's placement: the hover says what each letter lets LaTeX do (the class default when none is written),
/// completion offers the letters not yet written, float.sty adds `H`, and the dialog writes the brackets back,
/// dropped when empty, an unknown letter refused.
#[test]
fn a_float_placement_hovers_completes_and_writes() {
    let text = "\\documentclass{article}\n\\usepackage{float}\n\\begin{document}\n\\begin{figure}[ht]\nx\n\\end{figure}\n\\begin{table}\ny\n\\end{table}\n\\end{document}\n";
    let (mut server, uri, _, _) = open_loaded("float", text);
    let (fig, tab) = (3, 6);
    let ask = |server: &mut Server, method: &str, params: Value| {
        let id = server.request(method, params);
        server.response(id)["result"].clone()
    };
    let at = |line: u32, character: u32| json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } });
    let hover = ask(&mut server, "textDocument/hover", at(fig, 15));
    let md = hover["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(
        md.contains("Placement `[ht]`")
            && md.contains("[✓ `h`](command:satex.applyEdit?")
            && md.contains("**on**: here")
            && md.contains("**on**: at the top"),
        "{md}"
    );
    assert!(
        md.contains("[○ `b`](command:satex.applyEdit?") && md.contains(") off: at the bottom"),
        "every letter, the written ones on: {md}"
    );
    // each toggle is a link that writes the brackets with its letter switched
    let writes: Vec<String> = md
        .match_indices("command:satex.applyEdit?")
        .map(|(k, m)| {
            let arg = &md[k + m.len()..];
            let arg = &arg[..arg.find(')').unwrap()];
            let (mut bytes, mut i) = (Vec::new(), 0);
            while i < arg.len() {
                let hex = (arg.as_bytes()[i] == b'%').then(|| u8::from_str_radix(&arg[i + 1..i + 3], 16).unwrap());
                bytes.push(hex.unwrap_or(arg.as_bytes()[i]));
                i += if hex.is_some() { 3 } else { 1 };
            }
            serde_json::from_slice::<Value>(&bytes).unwrap()[2].as_str().unwrap().to_string()
        })
        .collect();
    assert_eq!(writes, ["[t]", "[h]", "[htb]", "[htp]", "[ht!]", "[H]"], "{md}");
    assert!(
        md.contains("Limits as the run ended: `topnumber` 2 · `\\topfraction` .7"),
        "the limits as the run ended: {md}"
    );
    let md = ask(&mut server, "textDocument/hover", at(tab, 3))["contents"]["value"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        md.contains("default `tbp`") && md.contains("`p`](command:satex.applyEdit?"),
        "the class's \\fps@table: {md}"
    );
    assert!(md.contains("does not matter"), "the order is lost: {md}");
    let items = complete(&mut server, &uri, fig, 16);
    assert_eq!(labels(&items), ["b", "p", "!", "H"], "the letters not written, H from float.sty");
    assert_eq!(items[0]["textEdit"]["range"]["start"]["character"], 16, "inserted at the cursor: {}", items[0]);
    assert!(items[0]["documentation"]["value"].as_str().is_some_and(|d| d.contains("does not matter")));
    assert!(!labels(&complete(&mut server, &uri, fig, 18)).contains(&"H"), "no letters after the `]`");
    let lenses = ask(&mut server, "textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let float = lenses.as_array().unwrap().iter().find(|l| l["command"]["title"] == "Edit placement…").unwrap();
    assert!(float["command"]["arguments"][0]["letters"].is_null(), "no inline chips: the card toggles: {float}");
    let view = ask(&mut server, "satex/dialog", at(fig, 2));
    assert_eq!((view["kind"].as_str(), view["state"]["spec"].as_str()), (Some("float"), Some("ht")), "{view}");
    let mut apply = |spec: &str| {
        let state = json!({ "env": "figure", "spec": spec });
        ask(
            &mut server,
            "satex/dialogApply",
            json!({ "textDocument": { "uri": uri }, "kind": "float", "range": view["range"], "state": state }),
        )
    };
    // the printer writes the brackets' letters only
    let out = apply("tb!");
    assert_eq!(
        (out["text"].as_str(), out["edits"][0]["newText"].as_str()),
        (Some("\\begin{figure}[tb!]"), Some("tb!"))
    );
    assert_eq!(apply("")["text"], "\\begin{figure}");
    assert!(apply("x").is_null(), "an unknown letter is refused");
}

/// array's column injections: a spec's `>{…}` and `<{…}` reach the dialog's state, edited ones are
/// written back into the spec, and `\usepackage{array}` is added when the run lacks it.
#[test]
fn a_table_column_keeps_and_writes_its_injections() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\begin{tabular}{>{\\bfseries}l c}\na & b \\\\\n\\end{tabular}\n\\end{document}\n";
    let (mut server, uri, _, _) = open_loaded("inject", text);
    let mut ask = |method: &str, params: Value| {
        let id = server.request(method, params);
        server.response(id)["result"].clone()
    };
    let view =
        ask("satex/dialog", json!({ "textDocument": { "uri": uri }, "position": { "line": 2, "character": 2 } }));
    assert_eq!(view["state"]["cols"][0]["pre"], ">{\\bfseries}", "{view}");
    let mut state = view["state"].clone();
    state["cols"][1]["pre"] = json!(">{$}");
    state["cols"][1]["post"] = json!("<{$}");
    let out = ask(
        "satex/dialogApply",
        json!({ "textDocument": { "uri": uri }, "kind": "table", "range": view["range"], "state": state }),
    );
    let written = out["text"].as_str().unwrap_or_default();
    assert!(written.contains(">{\\bfseries}l") && written.contains(">{$}c<{$}}"), "{out}");
    let loads: Vec<&Value> =
        out["edits"].as_array().unwrap().iter().filter(|e| e["newText"] == "\\usepackage{array}\n").collect();
    assert_eq!(loads.len(), 1, "array is added, the run's \\@testpach lacks `>`: {out}");
    if let Some(built) = builds_with_pdflatex("inject", text, &out["edits"]) {
        built.unwrap();
    }
}

/// The dialog's booktabs conversion loads booktabs in the same edit when the run lacks it, once. Pins the
/// conversion that wrote `\toprule` with nothing loading it (the browser has no package index, so the dialog's own
/// hint loads it).
#[test]
fn a_booktabs_conversion_loads_booktabs() {
    for (tag, pre, loads) in [("bt-none", "", 1), ("bt-have", "\\usepackage{booktabs}\n", 0)] {
        let text = format!(
            "\\documentclass{{article}}\n{pre}\\begin{{document}}\n\\begin{{tabular}}{{ll}}\n\\hline\na & b \\\\\n\\hline\n\\end{{tabular}}\n\\end{{document}}\n"
        );
        let (mut server, uri, _, _) = open_loaded(tag, &text);
        let mut ask = |method: &str, params: Value| {
            let id = server.request(method, params);
            server.response(id)["result"].clone()
        };
        let line = if pre.is_empty() { 2 } else { 3 };
        let view = ask(
            "satex/dialog",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": 2 } }),
        );
        let out = ask(
            "satex/dialogApply",
            json!({ "textDocument": { "uri": uri }, "kind": "table", "range": view["range"], "state": view["state"], "op": "booktabs" }),
        );
        assert!(out["text"].as_str().unwrap_or_default().contains("\\toprule"), "{out}");
        let n = out["edits"].as_array().unwrap().iter().filter(|e| e["newText"] == "\\usepackage{booktabs}\n").count();
        assert_eq!(n, loads, "{tag}: {out}");
        if let Some(built) = builds_with_pdflatex(tag, &text, &out["edits"]) {
            built.unwrap();
        }
    }
}

/// A column made S however (the type menu, not the Numbers → S rewrite) braces its text cells, which
/// siunitx would read as numbers, and loads siunitx once, on its own line before `\begin{document}`.
#[test]
fn an_s_column_braces_its_text_and_loads_siunitx() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\begin{tabular}{lc}\nMethod & Score \\\\\nOurs & 0.92 \\\\\n\\end{tabular}\n\\end{document}\n";
    let (mut server, uri, _, _) = open_loaded("scolumn", text);
    let mut ask = |method: &str, params: Value| {
        let id = server.request(method, params);
        server.response(id)["result"].clone()
    };
    let view =
        ask("satex/dialog", json!({ "textDocument": { "uri": uri }, "position": { "line": 2, "character": 2 } }));
    let mut state = view["state"].clone();
    // the type menu names the letter's package: the run without siunitx cannot
    state["cols"][1]["align"] = json!("S");
    state["cols"][1]["package"] = json!("siunitx");
    let out = ask(
        "satex/dialogApply",
        json!({ "textDocument": { "uri": uri }, "kind": "table", "range": view["range"], "state": state }),
    );
    let written = out["text"].as_str().unwrap_or_default();
    assert!(written.contains("{lS}") && written.contains("{Score}") && written.contains("& 0.92"), "{out}");
    let loads: Vec<&Value> = out["edits"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["newText"].as_str().unwrap().contains("usepackage"))
        .collect();
    assert_eq!(loads.len(), 1, "{out}");
    assert_eq!(loads[0]["newText"], "\\usepackage{siunitx}\n", "{out}");
    assert_eq!(loads[0]["range"]["start"], json!({ "line": 1, "character": 0 }), "before \\begin{{document}}: {out}");
    if let Some(built) = builds_with_pdflatex("scolumn", text, &out["edits"]) {
        built.unwrap();
    }
}

/// The image dialog's answer is the document's next text. graphicx applies keys in order, so turning a figure
/// with a `width` must write `angle` before it, and a figure with sizes on both sides of the angle stays as it is
/// until edited. Bug pinned: the new `angle` went to the end of the list, the next Apply moved it again, and a lone
/// `}` broke the document.
#[test]
fn the_image_dialog_writes_the_order_it_shows_and_no_lone_brace() {
    let text = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\includegraphics[width=0.6\\linewidth]{example-image}\n\\includegraphics[width=5cm, angle=90,height=4cm]{example-image}\n\\end{document}\n";
    let (mut server, uri, _, _) = open_loaded("image-order", text);
    let mut ask = |method: &str, params: Value| {
        let id = server.request(method, params);
        server.response(id)
    };
    let mut edit = |line: u64, change: &dyn Fn(&mut Value)| {
        let at = json!({ "line": line, "character": 2 });
        let view = ask("satex/dialog", json!({ "textDocument": { "uri": uri }, "position": at }))["result"].clone();
        let mut state = view["state"].clone();
        change(&mut state);
        ask(
            "satex/dialogApply",
            json!({ "textDocument": { "uri": uri }, "kind": "image", "range": view["range"], "state": state }),
        )
    };
    let out = edit(3, &|s| (s["angle"], s["width"]) = (json!(90), json!("5cm")));
    assert_eq!(out["result"]["text"], "\\includegraphics[angle=90, width=5cm]{example-image}", "{out}");
    let out = edit(4, &|_| {});
    assert_eq!(out["result"]["edits"], json!([]), "{out}");
    let out = edit(3, &|s| s["width"] = json!("\\linewidth}"));
    assert!(out.to_string().contains("braces") && out["result"]["edits"].is_null(), "{out}");
}

/// A table and each figure get a code lens and a hover link to their dialog. The dialog's unchanged state writes
/// the text it came from. Code actions rewrite the table for booktabs and siunitx, adding the missing packages, and
/// rotate or fit the figure.
#[test]
fn tables_and_figures_open_dialogs_that_write_them_back() {
    let text = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\begin{tabular}{|l|c|}\n  \\hline\n  Method & Score \\\\ \\hline\n  Ours & 0.92 \\\\ % best\n  \\multicolumn{2}{c}{a {&} b} \\\\\n  Base & 11.5 \\\\\n  \\hline\n\\end{tabular}\n\\includegraphics[trim=1cm 2 3 4,clip,angle=90,width=3cm]{fig}\n\\includegraphics[viewport=0 0 100 50, clip]{fig}\n\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-dialogs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let banner = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/documents/includegraphics/title-banner-image.pdf");
    std::fs::copy(banner, dir.join("fig.pdf")).unwrap();
    let mut server = serve(&dir, true);
    let (uri, _) = open_file(&mut server, &dir, "main.tex");
    let mut ask = |method: &str, params: Value| {
        let id = server.request(method, params);
        server.response(id)["result"].clone()
    };
    let lenses = ask("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses: Vec<(u64, &str)> = (lenses.as_array().unwrap().iter())
        .map(|l| (l["range"]["start"]["line"].as_u64().unwrap(), l["command"]["title"].as_str().unwrap()))
        .filter(|(_, t)| {
            !t.starts_with("Page layout")
                && !t.starts_with("Font and size")
                && !t.starts_with("Class options")
                && !t.starts_with("Document information")
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|(line, t)| (line, if t.contains("table") { "table" } else { "image" }))
        .collect();
    let (table, figure) = (3, 11);
    assert_eq!(lenses, [(table, "table"), (figure, "image"), (figure + 1, "image")]);
    let hover = ask(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": table, "character": 3 } }),
    );
    assert!(hover["contents"]["value"].as_str().unwrap().contains("command:satex.openDialog"), "{hover}");
    for line in [table, figure, figure + 1] {
        let view = ask(
            "satex/dialog",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": 1 } }),
        );
        let applied = ask(
            "satex/dialogApply",
            json!({ "textDocument": { "uri": uri }, "kind": view["kind"], "range": view["range"], "state": view["state"] }),
        );
        assert_eq!(
            (applied["edits"].clone(), applied["text"].as_str()),
            (json!([]), Some(ranged(text, &view["range"]).as_str())),
            "{view}"
        );
        if view["kind"] == "image" {
            assert!(view["state"]["natural"].is_array(), "the engine's size of the file: {view}");
            // the run's graphics driver, and that it reads `decodearray` (pdftex.def sets `\Gin@decode`)
            let ctx = &view["context"];
            assert_eq!((ctx["driver"].as_str(), ctx["decode"].as_bool()), (Some("pdftex.def"), Some(true)), "{view}");
            // the packages the run loaded, which the dialog asks by name
            assert!(ctx["loaded"].as_array().unwrap().contains(&json!("graphicx")), "{ctx}");
        }
        if line == figure + 1 {
            assert_eq!(view["state"]["viewport"], true, "{view}");
        }
    }
    // an X column switches to tabularx; a \multirow cell and the X column add their packages, with notes
    let view =
        ask("satex/dialog", json!({ "textDocument": { "uri": uri }, "position": { "line": table, "character": 1 } }));
    let mut state = view["state"].clone();
    state["cols"][1]["align"] = json!("X");
    state["rows"][1]["cells"][0]["text"] = json!("\\multirow{2}{*}{Ours}");
    let applied = ask(
        "satex/dialogApply",
        json!({ "textDocument": { "uri": uri }, "kind": "table", "range": view["range"], "state": state }),
    );
    let new = applied["text"].as_str().unwrap();
    assert!(new.starts_with("\\begin{tabularx}{\\linewidth}{|l|X|}") && new.ends_with("\\end{tabularx}"), "{applied}");
    assert!(new.contains("\\multirow{2}{*}{Ours} & 0.92"), "{new}");
    // the packages from the installation's index: \\tabularx and \\multirow are undefined in the run
    assert_eq!(applied["edits"][0]["newText"], "\\usepackage{tabularx}\n\\usepackage{multirow}\n", "{applied}");
    assert_eq!(applied["state"]["env"], "tabularx", "{applied}");
    let at = |line: u64| json!({ "start": { "line": line, "character": 0 }, "end": { "line": line, "character": 0 } });
    let actions = ask(
        "textDocument/codeAction",
        json!({ "textDocument": { "uri": uri }, "range": at(table + 2), "context": { "diagnostics": [] } }),
    );
    let titled =
        |t: &str| actions.as_array().unwrap().iter().find(|a| a["title"].as_str().unwrap().starts_with(t)).cloned();
    assert!(titled("Edit table").is_some_and(|a| a["command"]["command"] == "satex.openDialog"), "{actions}");
    let booktabs = titled("Convert table to booktabs").expect("a booktabs rewrite");
    assert!(booktabs["title"].as_str().unwrap().contains("\\usepackage{booktabs}"), "{booktabs}");
    let new = self::applied(text, &uri, &booktabs["edit"], &[]);
    let new = &new[new.find("\\begin{tabular}").unwrap()..new.find("\\includegraphics").unwrap()];
    assert!(
        new.starts_with(
            "\\begin{tabular}{lc}\n  \\toprule\n  Method & Score \\\\ \\midrule\n  Ours & 0.92 \\\\ % best\n"
        ),
        "{new}"
    );
    assert!(new.ends_with("  \\bottomrule\n\\end{tabular}\n"), "{new}");
    assert_eq!(booktabs["edit"]["changes"][&uri][0]["newText"], "\\usepackage{booktabs}\n");
    let siunitx = titled("Align numbers with siunitx").expect("an S column rewrite");
    let new = self::applied(text, &uri, &siunitx["edit"], &[]);
    assert!(
        new[new.find("\\begin{tabular}").unwrap()..]
            .starts_with("\\begin{tabular}{|l|S[table-format=2.2]|}\n  \\hline\n  Method & {Score} \\\\"),
        "{new}"
    );
    let actions = ask(
        "textDocument/codeAction",
        json!({ "textDocument": { "uri": uri }, "range": at(figure), "context": { "diagnostics": [] } }),
    );
    let rotate =
        (actions.as_array().unwrap().iter()).find(|a| a["title"] == "Rotate image by 90°").expect("a rotation");
    let rotated = self::applied(text, &uri, &rotate["edit"], &[]);
    assert!(rotated.contains("\n\\includegraphics[trim=1cm 2 3 4,clip,angle=180,width=3cm]{fig}\n"), "{rotate}");
    assert_eq!(rotate["edit"]["changes"][&uri][0]["newText"], "180", "only the angle is written: {rotate}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Switched off, the table and image plugins offer no lens, hover link or action.
#[test]
fn switched_off_dialog_plugins_offer_nothing() {
    let text = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\begin{tabular}{l}\na \\\\\n\\end{tabular}\n\\includegraphics{example-image}\n\\end{document}\n";
    let off = [
        "type_plugins.table.enabled=false",
        "type_plugins.image.enabled=false",
        "type_plugins.page.enabled=false",
        "type_plugins.font.enabled=false",
        "type_plugins.class.enabled=false",
        "type_plugins.information.enabled=false",
    ];
    let (mut server, uri, dir) = open_set("dialogs-off", text, &off);
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    assert_eq!(server.response(id)["result"], json!([]));
    let range = json!({ "start": { "line": 3, "character": 0 }, "end": { "line": 6, "character": 0 } });
    let id = server.request(
        "textDocument/codeAction",
        json!({ "textDocument": { "uri": uri }, "range": range, "context": { "diagnostics": [] } }),
    );
    let actions = server.response(id)["result"].clone();
    assert!(!actions.to_string().contains("satex.openDialog"), "{actions}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// tabularray's tables are tables to the widget though no `\@array` runs: the run's calls from `\tblr` reach the
/// code splitting its body at `&`. The dialog reads the key-list spec's `colspec`, and conversions write tabularray
/// and back through the printer: booktabs' rules get one `\UseTblrLibrary` line after the package, `X[r]` becomes
/// tabularx's ragged `X`. Pins the tblr lens and dialog (none before: no `\@array`) and both conversions' text.
#[test]
fn tblr_tables_open_the_dialog_and_convert() {
    if !crate::support::installed_file_has("tabularray.sty", "") {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{booktabs}\n\\usepackage{tabularray}\n\\begin{document}\n\\begin{tblr}{colspec={lX[r]}, hlines}\na & b \\\\\nc & d \\\\\n\\end{tblr}\n\n\\begin{tabular}{lr}\n\\toprule\nx & 1 \\\\\n\\midrule\ny & 2 \\\\\n\\bottomrule\n\\end{tabular}\n\\end{document}\n";
    let (tblr, tabular) = (4, 9);
    let (mut server, uri, dir) = open_set("tblr-dialog", text, &[]);
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses = server.response(id)["result"].clone();
    let lines: Vec<u64> = (lenses.as_array().unwrap().iter())
        .filter(|l| l["command"]["command"] == "satex.openDialog")
        .map(|l| l["range"]["start"]["line"].as_u64().unwrap())
        .collect();
    assert_eq!(lines, [tblr, tabular], "{lenses}");
    let id = server.request(
        "satex/dialog",
        json!({ "textDocument": { "uri": uri }, "position": { "line": tblr, "character": 1 } }),
    );
    let view = server.response(id)["result"].clone();
    let cols: Vec<(&str, &str)> = (view["state"]["cols"].as_array().unwrap().iter())
        .map(|c| (c["align"].as_str().unwrap(), c["arg"].as_str().unwrap()))
        .collect();
    assert_eq!(cols, [("l", ""), ("X", "r")], "{view}");
    let rewrite = |server: &mut Server, line: u64, title: &str| {
        let range = json!({ "start": { "line": line, "character": 0 }, "end": { "line": line, "character": 0 } });
        let id = server.request(
            "textDocument/codeAction",
            json!({ "textDocument": { "uri": uri }, "range": range, "context": { "diagnostics": [] } }),
        );
        let actions = server.response(id)["result"].clone();
        let a = (actions.as_array().unwrap().iter()).find(|a| a["title"].as_str().unwrap().starts_with(title));
        applied(text, &uri, &a.unwrap_or_else(|| panic!("{title}: {actions}"))["edit"], &[])
    };
    let back = rewrite(&mut server, tblr, "Convert table to tabular");
    assert!(
        back.contains(
            "\\begin{tabularx}{\\linewidth}{l>{\\raggedleft\\arraybackslash}X}\n\\hline\na & b \\\\\n\\hline\nc & d"
        ),
        "{back}"
    );
    let to = rewrite(&mut server, tabular, "Convert table to tabularray");
    assert!(to.contains("\\usepackage{tabularray}\n\\UseTblrLibrary{booktabs}\n\\begin{document}"), "{to}");
    assert!(to.contains("\\begin{tblr}{colspec={lr}}\n\\toprule\nx & 1 \\\\\n\\midrule"), "{to}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// `satex query type-plugins` counts where each plugin shows on the run's main file (the site's
/// tiles take a plugin's demo from it), and nothing where no plugin applies.
#[test]
fn type_plugins_count_their_places_in_the_main_file() {
    let dir =
        crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-tp-places-{}", std::process::id())));
    let table = "\\begin{tabular}{l}\na \\\\\n\\end{tabular}\n";
    let places = |name: &str, body: &str| {
        std::fs::write(
            dir.join("doc.tex"),
            format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n"),
        )
        .unwrap();
        let out = crate::support::satex()
            .args(["query", "type-plugins", "--format", "json", "-f", "doc.tex"])
            .current_dir(&dir)
            .output()
            .unwrap();
        let records: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert!(records.as_array().unwrap().iter().all(|r| r["purpose"].is_string()), "{records}");
        let of = |n: &str| records.as_array().unwrap().iter().find(|r| r["name"] == n).map(|r| r["places"].clone());
        (of(name), of("image"))
    };
    assert_eq!(places("table", &format!("{table}{table}")), (Some(json!(2)), Some(json!(0))));
    assert_eq!(places("table", "text\n"), (Some(json!(0)), Some(json!(0))));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Inside a finding's range the hover shows the finding first, then the hover of the word under
/// the cursor: the macro's card on `\label`, the label's card on its key.
#[test]
fn a_finding_s_hover_keeps_the_word_s_hover() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{sec:x} text\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("finding-hover", text, &[]);
    let card = |md: &str| md.find("unused-label");
    let on_cs = hover_md(&at(&mut server, &uri, "textDocument/hover", 2, col(text, 2, "\\label", 2)));
    let macro_at = on_cs.find("\\label").filter(|_| on_cs.contains("---"));
    assert!(card(&on_cs).is_some() && macro_at.is_some(), "{on_cs}");
    assert!(card(&on_cs) < on_cs.rfind("---"), "the finding comes first: {on_cs}");
    // the macro's full card: its signature with typed arguments
    assert!(on_cs.contains("`\\label{⟨"), "the signature: {on_cs}");
    let on_key = hover_md(&at(&mut server, &uri, "textDocument/hover", 2, col(text, 2, "sec:x", 2)));
    let key_at = on_key.find("Label `sec:x`");
    assert!(card(&on_key).is_some() && key_at.is_some() && card(&on_key) < key_at, "{on_key}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A command item carries its signature beside the label, optional argument included, and a tab stop per
/// mandatory argument (the optional one is left to the writer, so no `[options]` text stays). Accepting it opens the
/// signature help, and it resolves to its card.
#[test]
fn command_items_carry_their_signature() {
    let text = "\\documentclass{article}\n\\newcommand\\greet[2][hi]{#1 #2}\n\\begin{document}\n\\greet{you}\n\\gre\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("signature-items", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 3, 2);
    let items = complete(&mut server, &uri, 4, 4);
    let greet = items.iter().find(|i| i["label"] == "greet").expect("greet offered");
    let signature = greet["labelDetails"]["detail"].as_str().unwrap_or_default();
    assert!(signature.starts_with("[⟨") && signature.matches('⟨').count() == 2, "{greet}");
    // the snippet writes what a call needs: the optional argument stays out, the caret takes the mandatory one
    let snippet = greet["insertText"].as_str().unwrap_or_default();
    assert!(snippet.starts_with("greet{${1:") && !snippet.contains('[') && snippet.ends_with("}$0"), "{snippet}");
    assert_eq!(greet["command"]["command"], "editor.action.triggerParameterHints");
    let id = server.request("completionItem/resolve", greet.clone());
    let resolved = server.response(id)["result"].clone();
    let card = resolved["documentation"]["value"].as_str().unwrap_or_default();
    assert!(card.contains("\\greet"), "{resolved}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A kernel command's item carries a tab stop per mandatory argument though the document defines nothing:
/// `\\emph` takes its text in braces. Bug pinned: kernel and package commands had no definition fact, so `\\emph`
/// came without braces and a typed `{` was text.
#[test]
fn kernel_command_items_carry_their_braces() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\em\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("kernel-braces", text, &[]);
    let items = complete(&mut server, &uri, 2, 3);
    let emph = items.iter().find(|i| i["label"] == "emph").expect("emph offered");
    let snippet = emph["insertText"].as_str().unwrap_or_default();
    assert!(snippet.starts_with("emph{$") || snippet.starts_with("emph${1:{"), "{snippet}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// "Change environment": one view on a `\\begin` name listing only environments making the same
/// kind of material (no flat actions); center → flushright edits that pair's two names only.
#[test]
fn change_environment_edits_both_ends_only() {
    let text = "\\documentclass{article}\n\\usepackage{longtable,tabularx}\n\\begin{document}\n\\begin{center}\nA\n\\end{center}\n\\begin{flushright}B\\end{flushright}\n\\begin{tabular}{l}x\\end{tabular}\n\\begin{itemize}\\item a\\end{itemize}\n\\begin{figure}F\\end{figure}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("change-env", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 3, 9);
    let actions = at(&mut server, &uri, "textDocument/codeAction", 3, 9);
    let flat =
        actions.as_array().unwrap().iter().any(|a| a["title"].as_str().is_some_and(|t| t.starts_with("Change ")));
    assert!(!flat, "{actions}");
    let items = |line: u32, col: u32, server: &mut Server| -> Vec<Value> {
        let views = at(server, &uri, "satex/view", line, col);
        let view = views.as_array().into_iter().flatten().find(|v| v["plugin"] == "environment");
        view.map(|v| v["sections"][0]["items"].as_array().cloned().unwrap_or_default()).unwrap_or_default()
    };
    let names =
        |items: &[Value]| -> Vec<String> { items.iter().map(|i| i["title"].as_str().unwrap().to_string()).collect() };
    let center = items(3, 9, &mut server);
    let to = center.iter().find(|i| i["title"] == "flushright").expect("flushright offered");
    let lines: Vec<u64> =
        to["edits"].as_array().unwrap().iter().map(|e| e["range"]["start"]["line"].as_u64().unwrap()).collect();
    assert_eq!(lines, [3, 5], "{to}");
    let center = names(&center);
    assert!(!center.iter().any(|n| ["itemize", "tabular", "figure", "document"].contains(&n.as_str())), "{center:?}");
    let write =
        |item: Option<&Value>| applied(text, &uri, &json!({ "changes": { &uri: item.unwrap()["edits"] } }), &[]);
    assert!(write(Some(to)).contains("\\begin{flushright}\nA\n\\end{flushright}\n\\begin{flushright}B"));
    // the printer adjusts the arguments: kept where both take them, an empty one added
    let tabular = items(7, 9, &mut server);
    let star = write(tabular.iter().find(|i| i["title"] == "tabular*"));
    assert!(star.contains("\n\\begin{tabular*}{l}{}x\\end{tabular*}\n"), "{star}");
    let tabular = names(&tabular);
    for want in ["array", "tabular*", "longtable"] {
        assert!(tabular.iter().any(|n| n == want), "{want} missing from {tabular:?}");
    }
    for not in ["center", "document", "equation", "figure", "table", "itemize"] {
        assert!(!tabular.iter().any(|n| n == not), "{not} offered for a tabular: {tabular:?}");
    }
    let itemize = names(&items(8, 9, &mut server));
    assert!(itemize.iter().any(|n| n == "enumerate") && !itemize.iter().any(|n| n == "center"), "{itemize:?}");
    let figure = names(&items(9, 9, &mut server));
    assert!(figure.iter().any(|n| n == "table") && !figure.iter().any(|n| n == "tabular"), "{figure:?}");
    assert!(items(2, 9, &mut server).is_empty(), "document is switched to nothing");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A relative `-f` root, run first for an input it reads: the root's own lens still finds its
/// table (the run cached under the canonical key keeps the name it was started with).
#[test]
fn lenses_of_a_relative_root_run_through_its_input() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-relroot-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = "\\documentclass{article}\n\\input{part}\n\\begin{document}\n\\begin{tabular}{l}\nx\n\\end{tabular}\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    std::fs::write(dir.join("part.tex"), "\\newcommand\\x{y}\n").unwrap();
    let mut server =
        Server::start_with(&crate::support::test_cache(), &dir, &["--set", "limits.seconds=0", "-f", "main.tex"]);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    let _ = open_file(&mut server, &dir, "part.tex");
    let (uri, _) = open_file(&mut server, &dir, "main.tex");
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses = server.response(id)["result"].clone();
    assert!(lenses.as_array().unwrap().iter().any(|l| l["command"]["title"] == "Edit table…"), "{lenses}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Each widget target has its lens: the figure's placement, its image, and a table (an environment whose code
/// reaches `\@array`). The tabular in a float gets the table lens, the tikzpicture only the drawing's, though its code
/// saves amsmath's `\matrix` (`\let\tikz@origmatrix=\matrix`).
#[test]
fn table_lens_marks_tables_not_drawings() {
    let text = "\\documentclass{article}\n\\usepackage{listings}\n\\usepackage{tikz}\n\\usepackage{glossaries}\n\\usepackage{graphicx}\n\\begin{document}\n\\begin{figure}[h]\n\\includegraphics{example-image}\n\\end{figure}\n\\begin{table}[ht]\\begin{tabular}{lc}\na & b \\\\\n\\end{tabular}\n\\end{table}\n\\begin{tikzpicture}[node distance=2cm, every node/.style={draw}]\n\\node (a) {x};\n\\end{tikzpicture}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("table-vs-tikz", text, &[]);
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses = server.response(id)["result"].clone();
    let titles = |line: u64| -> Vec<String> {
        (lenses.as_array().unwrap().iter())
            .filter(|l| l["range"]["start"]["line"] == line)
            .map(|l| l["command"]["title"].as_str().unwrap().to_string())
            .collect()
    };
    let line = |s: &str| text.lines().position(|l| l.contains(s)).unwrap() as u64;
    assert!(titles(line("\\begin{tabular}")).contains(&"Edit table…".to_string()), "{lenses}");
    // the float and its tabular share a line: each lens opens its own dialog
    for lens in lenses.as_array().unwrap().iter().filter(|l| l["command"]["command"] == "satex.openDialog") {
        let id = server
            .request("satex/dialog", json!({ "textDocument": { "uri": uri }, "position": lens["range"]["start"] }));
        let kind = match lens["command"]["title"].as_str() {
            Some("Edit table…") => "table",
            Some("Edit image…") => "image",
            _ => "float",
        };
        assert_eq!(server.response(id)["result"]["kind"], kind, "{lens}");
    }
    assert_eq!(titles(line("\\begin{figure}")), ["Edit placement…"], "{lenses}");
    assert_eq!(titles(line("\\includegraphics")), ["Edit image…"], "{lenses}");
    let tikz = titles(line("\\begin{tikzpicture}"));
    assert!(!tikz.iter().any(|t| t.contains("table")) && !tikz.is_empty(), "{lenses}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The way VS Code asks: lenses right at `didOpen`, before any analysis, then again on
/// `workspace/codeLens/refresh`, which the server sends once the run is in. Table, figure placement, image and
/// drawing get theirs without an edit. An `equation` gets no table lens though amsmath's code reaches `\@array` (user
/// 2026-11-22): its body has no cells, an `align`'s has.
#[test]
fn lenses_asked_before_the_run_come_with_its_refresh() {
    let text = "\\documentclass{article}\n\\usepackage{amsmath}\n\\usepackage{tikz}\n\\usepackage{graphicx}\n\\begin{document}\n\\begin{equation}\nx = 1\n\\end{equation}\n\\begin{align}\na &= b\n\\end{align}\n\\begin{figure}[ht]\n\\includegraphics{example-image}\n\\end{figure}\n\\begin{tabular}{lr}\na & b \\\\\n\\end{tabular}\n\\begin{tikzpicture}\n\\node (a) {x};\n\\end{tikzpicture}\n\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-lens-refresh-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let mut server = Server::start_with(&crate::support::test_cache(), &dir, &["--set", "limits.seconds=0"]);
    let caps = json!({ "workspace": { "codeLens": { "refreshSupport": true } } });
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": caps }));
    server.response(id);
    server.notify("initialized", json!({}));
    let uri = fixture_uri(&dir.join("main.tex"));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "latex", "version": 1, "text": text } }),
    );
    server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    // the refresh, a request from the server, comes before the run's diagnostics
    let refresh = loop {
        let msg = server.read();
        match msg["method"].as_str() {
            Some("workspace/codeLens/refresh") => break msg,
            Some("textDocument/publishDiagnostics") if !provisional(&msg) => {
                panic!("the run is in, the lenses asked before it stay empty")
            }
            _ => {}
        }
    };
    server.write(&json!({ "jsonrpc": "2.0", "id": refresh["id"], "result": null }));
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses = server.response(id)["result"].clone();
    let line = |s: &str| text.lines().position(|l| l.contains(s)).unwrap() as u64;
    let titles = |at: &str| -> Vec<&str> {
        (lenses.as_array().unwrap().iter())
            .filter(|l| l["range"]["start"]["line"] == line(at))
            .filter_map(|l| l["command"]["title"].as_str())
            .collect()
    };
    assert_eq!(titles("\\begin{tabular}"), ["Edit table…"], "{lenses}");
    assert!(!titles("\\begin{equation}").contains(&"Edit table…"), "{lenses}");
    assert_eq!(titles("\\begin{figure}"), ["Edit placement…"], "{lenses}");
    assert_eq!(titles("\\includegraphics"), ["Edit image…"], "{lenses}");
    assert!(!titles("\\begin{tikzpicture}").is_empty(), "{lenses}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

const TREE: &str = "\\documentclass{article}\n\\usepackage{forest}\n\\begin{document}\n\\begin{forest}\n  for tree={draw}\n  [VP [DP, name=dp] [V]]\n\\end{forest}\n\n\\end{document}\n";

/// "Edit tree…": a lens on the tree, a view with its body and the nodes forest made, in
/// bracket order with their content; a blank line offers a new tree.
#[test]
fn forest_plugin_shows_the_runs_nodes() {
    let (mut server, uri, dir) = open_set("forest", TREE, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 5, 3);
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses = server.response(id)["result"].clone();
    let lens = lenses.as_array().unwrap().iter().find(|l| l["command"]["arguments"][2] == "forest").cloned();
    assert_eq!(lens.expect("a tree lens")["range"]["start"]["line"], 3, "{lenses}");
    let views = at(&mut server, &uri, "satex/view", 5, 3);
    let tree = &views.as_array().unwrap().iter().find(|v| v["plugin"] == "forest").expect("a tree")["sections"][0];
    assert_eq!(tree["kind"], "forest");
    let body = TREE.split_once("\\begin{forest}").unwrap().1.split_once("\\end{forest}").unwrap().0;
    assert_eq!(tree["body"], body);
    let contents: Vec<&str> = tree["nodes"].as_array().unwrap().iter().filter_map(|n| n["content"].as_str()).collect();
    assert_eq!(contents, ["VP", "DP", "V"], "{tree}");
    assert_eq!(tree["nodes"][1]["name"], "dp", "{tree}");
    let actions = at(&mut server, &uri, "textDocument/codeAction", 7, 0);
    assert!(actions.as_array().unwrap().iter().any(|a| a["title"] == "Insert forest tree"), "{actions}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Without forest the new tree loads it; `enabled: false` takes lens, view and action away.
#[test]
fn forest_plugin_new_tree_and_off() {
    let text = "\\documentclass{article}\n\\begin{document}\nText\n\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("forest-new", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 2, 1);
    let actions = at(&mut server, &uri, "textDocument/codeAction", 3, 0);
    let new =
        actions.as_array().unwrap().iter().find(|a| a["title"] == "Insert forest tree (adds \\usepackage{forest})");
    let edits = new.expect("a new tree")["edit"]["changes"][&uri].as_array().unwrap().clone();
    // printed: the load first, then the tree on the blank line
    assert_eq!(edits[0]["newText"], "\\usepackage{forest}\n");
    assert!(edits[1]["newText"].as_str().unwrap().starts_with("\\begin{forest}\n  [root"), "{edits:?}");
    let views = at(&mut server, &uri, "satex/view", 3, 0);
    assert!(views.as_array().unwrap().iter().any(|v| v["plugin"] == "forest" && v["title"] == "New tree"), "{views}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    let (mut server, uri, dir) = open_set("forest-off", TREE, &["type_plugins.forest.enabled=false"]);
    let _ = at(&mut server, &uri, "textDocument/hover", 5, 3);
    assert!(!at(&mut server, &uri, "satex/view", 5, 3).as_array().unwrap().iter().any(|v| v["plugin"] == "forest"));
    let actions = at(&mut server, &uri, "textDocument/codeAction", 7, 0);
    assert!(!actions.as_array().unwrap().iter().any(|a| a["title"].as_str().unwrap_or_default().contains("forest")));
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses = server.response(id)["result"].clone();
    assert!(!lenses.as_array().unwrap().iter().any(|l| l["command"]["arguments"][2] == "forest"), "{lenses}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// In a tree: each node's level as forest computed it, the anchors of its nodes' shape (never pgf's own
/// `border`), and "Strut every node" adding TikZ's strut key to the tree's `for tree` once. Pins the edge editor's
/// anchor list and level styles coming from the run, not a table.
#[test]
fn forest_plugin_levels_anchors_and_strut() {
    let (mut server, uri, dir) = open_set("forest-strut", TREE, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 5, 3);
    let views = at(&mut server, &uri, "satex/view", 5, 3);
    let tree = &views.as_array().unwrap().iter().find(|v| v["plugin"] == "forest").expect("a tree")["sections"][0];
    let levels: Vec<i64> = tree["nodes"].as_array().unwrap().iter().filter_map(|n| n["level"].as_i64()).collect();
    assert_eq!(levels, [0, 1, 1], "{tree}");
    let anchors: Vec<&str> = tree["anchors"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(
        anchors.contains(&"north") && anchors.contains(&"south east") && !anchors.contains(&"border"),
        "{anchors:?}"
    );
    assert_eq!(tree["strut"], "execute at begin node=\\strut", "{tree}");
    let actions = at(&mut server, &uri, "textDocument/codeAction", 5, 3);
    let strut = actions.as_array().unwrap().iter().find(|a| a["title"] == "Strut every node").expect("a strut action");
    let now = applied(TREE, &uri, &strut["edit"], &[]);
    assert!(now.contains("for tree={draw, execute at begin node=\\strut}\n  [VP"), "{now}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    // a tree without a preamble gets a `for tree` line; a strutted one is offered nothing
    let bare = TREE.replace("  for tree={draw}\n", "");
    let (mut server, uri, dir) = open_set("forest-strut-bare", &bare, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 4, 3);
    let actions = at(&mut server, &uri, "textDocument/codeAction", 4, 3);
    let strut = actions.as_array().unwrap().iter().find(|a| a["title"] == "Strut every node").expect("a strut action");
    let now = applied(&bare, &uri, &strut["edit"], &[]);
    assert!(now.contains("\\begin{forest}\n  for tree={execute at begin node=\\strut}\n  [VP"), "{now}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    let (mut server, uri, dir) = open_set("forest-strut-done", &now, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 5, 3);
    let actions = at(&mut server, &uri, "textDocument/codeAction", 5, 3);
    assert!(!actions.as_array().unwrap().iter().any(|a| a["title"] == "Strut every node"), "{actions}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A feature model's styles are found by name in the run: abstract, mandatory, optional, or and alternative from
/// the document's `\\forestset` (prefixed or not), none of forest's own keys, nothing for a role no style names
/// (concrete). Pins the widget's toggles coming from the document's styles, not one preset's table.
#[test]
fn forest_plugin_finds_feature_styles() {
    let text = "\\documentclass{article}\n\\usepackage{forest}\n\\forestset{fm abstract/.style={fill=black!8}, mandatory/.style={edge={thick}}, fm optional/.style={edge={dashed}}, or/.style={}, fm alternative/.style={}}\n\\begin{document}\n\\begin{forest}\n  [Car, fm abstract [Body, mandatory] [Extras, fm optional, or [Radio] [Navigation]]]\n\\end{forest}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("forest-features", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 5, 3);
    let views = at(&mut server, &uri, "satex/view", 5, 3);
    let tree = &views.as_array().unwrap().iter().find(|v| v["plugin"] == "forest").expect("a tree")["sections"][0];
    let want = json!({ "abstract": "fm abstract", "mandatory": "mandatory", "optional": "fm optional", "or": "or", "alternative": "fm alternative" });
    assert_eq!(tree["features"], want, "{tree}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// "Strut every node" in a picture: TikZ's strut key in its `every node` style, the options kept.
#[test]
fn tikz_plugin_struts_every_node() {
    let (mut server, uri, dir) = open_set("tikz-strut", PICTURE, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 4, 3);
    let actions = at(&mut server, &uri, "textDocument/codeAction", 4, 3);
    let strut = actions.as_array().unwrap().iter().find(|a| a["title"] == "Strut every node").expect("a strut action");
    let now = applied(PICTURE, &uri, &strut["edit"], &[]);
    assert!(
        now.contains("\\begin{tikzpicture}[x=1cm, every node/.append style={execute at begin node=\\strut}]"),
        "{now}"
    );
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

const PICTURE: &str = "\\documentclass{article}\n\\usepackage{tikz}\n\\begin{document}\n\\begin{tikzpicture}[x=1cm]\n  \\node[draw] (a) at (0,0) {Start};\n  \\node[draw, circle] (b) at (3,1) {End};\n  \\draw[->] (a) -- (b);\n  \\foreach \\i in {1,2} { \\node (c\\i) at (\\i,-2) {\\i}; }\n\\end{tikzpicture}\n\n\\end{document}\n";

/// "Edit drawing…": a lens on the picture, a view with its body and the nodes the run made,
/// with where pgf put them (the loop's too); a blank line offers a new picture.
#[test]
fn tikz_plugin_shows_the_runs_nodes() {
    let (mut server, uri, dir) = open_set("tikz", PICTURE, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 4, 3);
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses = server.response(id)["result"].clone();
    assert_eq!(lenses[0]["range"]["start"]["line"], 3, "{lenses}");
    assert_eq!(lenses[0]["command"]["arguments"][2], "tikz", "{lenses}");
    let views = at(&mut server, &uri, "satex/view", 5, 3);
    let draw = &views.as_array().unwrap().iter().find(|v| v["plugin"] == "tikz").expect("a drawing")["sections"][0];
    assert_eq!(draw["kind"], "drawing");
    let body = PICTURE.split_once("[x=1cm]").unwrap().1.split_once("\\end{tikzpicture}").unwrap().0;
    assert_eq!(draw["body"], body);
    let node =
        |name: &str| draw["nodes"].as_array().unwrap().iter().find(|n| n["name"] == name).cloned().unwrap_or_default();
    assert_eq!(
        (node("a")["shape"].as_str(), node("b")["shape"].as_str()),
        (Some("rectangle"), Some("circle")),
        "{draw}"
    );
    let near = |n: &Value, x: f64, y: f64| {
        (n["x"].as_f64().unwrap() - x).abs() < 0.01 && (n["y"].as_f64().unwrap() - y).abs() < 0.01
    };
    assert!(near(&node("b"), 3.0, 1.0) && near(&node("c2"), 2.0, -2.0), "{draw}");
    let actions = at(&mut server, &uri, "textDocument/codeAction", 9, 0);
    let titles: Vec<&Value> = actions.as_array().unwrap().iter().map(|a| &a["title"]).collect();
    assert!(titles.iter().any(|t| **t == "Insert tikzpicture"), "{titles:?}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The drawing's run facts carry the document's text macros: a node labelled `{\net}` shows
/// "Grosse-Net" on the canvas, not an empty box (the canvas dropped every command it did not know).
#[test]
fn tikz_plugin_sends_the_documents_text_macros() {
    let text = "\\documentclass{article}\n\\usepackage{tikz}\n\\newcommand{\\net}{Grosse-Net}\n\\begin{document}\n\\begin{tikzpicture}\n  \\node[draw] (a) at (0,0) {\\net};\n\\end{tikzpicture}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("tikz-macros", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 5, 3);
    let views = at(&mut server, &uri, "satex/view", 5, 3);
    let draw = &views.as_array().unwrap().iter().find(|v| v["plugin"] == "tikz").expect("a drawing")["sections"][0];
    assert_eq!(draw["run"]["macros"]["net"], "Grosse-Net", "{}", draw["run"]);
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Nodes placed relative to others (`right of=`, `right=of`): the run's centers and sizes for
/// each, the picture's options for the canvas (`every node/.style`, `node distance`).
#[test]
fn tikz_plugin_places_relative_nodes() {
    let text = "\\documentclass{article}\n\\usepackage{tikz}\n\\usetikzlibrary{positioning}\n\\begin{document}\n\\begin{tikzpicture}[node distance=2.4cm, every node/.style={draw, rounded corners}]\n  \\node (tex) {\\TeX{} file};\n  \\node (satex) [right of=tex] {SaTeX};\n  \\node (out) [right=of satex] {findings};\n  \\draw[->] (tex) -- (satex);\n\\end{tikzpicture}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("tikz-rel", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 5, 3);
    let views = at(&mut server, &uri, "satex/view", 6, 3);
    let draw = &views.as_array().unwrap().iter().find(|v| v["plugin"] == "tikz").expect("a drawing")["sections"][0];
    let options = json!([{ "key": "node distance", "value": "2.4cm" }, { "key": "every node/.style", "value": "draw, rounded corners" }]);
    assert_eq!(draw["node"]["args"][0]["keys"], options, "{draw}");
    let node = |name: &str| draw["nodes"].as_array().unwrap().iter().find(|n| n["name"] == name).cloned();
    let get = |name: &str| node(name).unwrap_or_else(|| panic!("{name}: {draw}"));
    let (tex, satex, out) = (get("tex"), get("satex"), get("out"));
    let x = |n: &Value| n["x"].as_f64().unwrap();
    let w = |n: &Value| n["w"].as_f64().unwrap();
    // `right of`: centers a node distance apart; `right=of`: borders a node distance apart
    assert!(x(&tex).abs() < 0.01 && (x(&satex) - 2.4).abs() < 0.01, "{draw}");
    assert!((x(&out) - w(&out) / 2.0 - x(&satex) - w(&satex) / 2.0 - 2.4).abs() < 0.01, "{draw}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// What the canvas offers comes from the run: the arrow tips declared, the shapes, the layers in
/// pgf's order, the keys that open a layer, the libraries loaded; and where the options stand.
#[test]
fn tikz_plugin_offers_what_the_run_declared() {
    let text = "\\documentclass{article}\n\\usepackage{tikz}\n\\usetikzlibrary{arrows.meta,backgrounds,shapes.geometric}\n\\pgfdeclarelayer{fore}\n\\pgfsetlayers{background,main,fore}\n\\begin{document}\n\\begin{tikzpicture}[node distance=2cm]\n  \\node[draw] (a) {A};\n  \\begin{pgfonlayer}{fore}\\node[right of=a] (b) {B};\\end{pgfonlayer}\n  \\draw[-Stealth] (a.north) -- (b);\n\\end{tikzpicture}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("tikz-facts", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 7, 3);
    let views = at(&mut server, &uri, "satex/view", 7, 3);
    let draw = &views.as_array().unwrap().iter().find(|v| v["plugin"] == "tikz").expect("a drawing")["sections"][0];
    let run = &draw["run"];
    let names = |v: &Value, key: &str| -> Vec<String> {
        v.as_array().unwrap().iter().map(|t| t[key].as_str().or(t.as_str()).unwrap_or_default().to_string()).collect()
    };
    let tips = names(&run["tips"], "name");
    assert!(["Stealth", "Latex", ">", "Circle"].iter().all(|t| tips.iter().any(|x| x == t)), "{tips:?}");
    let shapes = names(&run["shapes"], "name");
    assert!(["rectangle", "circle", "diamond", "ellipse"].iter().all(|t| shapes.iter().any(|x| x == t)), "{shapes:?}");
    assert_eq!(run["layers"]["order"], json!(["background", "main", "fore"]), "{run}");
    let declared = names(&run["layers"]["declared"], "");
    assert!(declared.contains(&"fore".to_string()) && declared.contains(&"background".to_string()), "{declared:?}");
    assert_eq!(run["layer_keys"]["on background layer"], "background", "{run}");
    let libs = names(&run["libraries"], "");
    assert!(libs.contains(&"backgrounds".to_string()) && !libs.contains(&"matrix".to_string()), "{libs:?}");
    assert_eq!(run["load_at"]["line"], 5, "before \\begin{{document}}");
    assert!(run["colors"].as_array().unwrap().iter().any(|c| c["name"] == "red" && c["hex"] == "#ff0000"), "{run}");
    assert!(!run["colors"].as_array().unwrap().iter().any(|c| c["name"] == "."), "not the current color: {run}");
    // the picture as a snapshot: its `[node distance=2cm]` a key list the canvas sets
    assert_eq!(draw["node"]["range"]["start"]["line"], 6, "{draw}");
    assert_eq!(draw["node"]["args"][0]["keys"], json!([{ "key": "node distance", "value": "2cm" }]), "{draw}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Every shape pgf knows: the run's (`pgf@sh@s@⟨name⟩`), each with the `/pgf/` keys its code reads that
/// `rectangle`'s does not and the run's value, then the installation's library shapes with the load each needs,
/// which the printer writes before `\\begin{document}`.
#[test]
fn tikz_plugin_offers_every_shape() {
    let text = "\\documentclass{article}\n\\usepackage{tikz}\n\\usetikzlibrary{shapes.geometric}\n\\begin{document}\n\\begin{tikzpicture}\n  \\node[draw, star] (a) {A};\n\\end{tikzpicture}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("tikz-shapes", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 5, 3);
    let views = at(&mut server, &uri, "satex/view", 5, 3);
    let draw = &views.as_array().unwrap().iter().find(|v| v["plugin"] == "tikz").expect("a drawing")["sections"][0];
    let shapes = draw["run"]["shapes"].as_array().unwrap();
    let shape = |name: &str| shapes.iter().find(|s| s["name"] == name).unwrap_or_else(|| panic!("{name}: {shapes:?}"));
    let keys = |name: &str| -> Vec<(String, String)> {
        let list = shape(name)["keys"].as_array().cloned().unwrap_or_default();
        list.iter()
            .map(|k| (k["name"].as_str().unwrap().to_string(), k["default"].as_str().unwrap().to_string()))
            .collect()
    };
    // pgf's defaults: five sides, five points
    assert!(
        keys("regular polygon").contains(&("regular polygon sides".into(), "5".into())),
        "{:?}",
        keys("regular polygon")
    );
    assert!(keys("star").iter().any(|(k, v)| k == "star points" && v == "5"), "{:?}", keys("star"));
    assert!(keys("rectangle").is_empty() && shape("star")["load"].is_null(), "loaded: {}", shape("star"));
    // a shape of a library the document does not load, and its load joined to the preamble's `\\usetikzlibrary` list
    let cloud = shape("cloud");
    assert_eq!(cloud["load"], "\\usetikzlibrary{shapes.symbols}", "{cloud}");
    let lib = cloud["load"].as_str().unwrap().strip_prefix("\\usetikzlibrary{").unwrap().trim_end_matches('}');
    let tikz = json!({ "name": "tikz", "options": "" });
    let call = json!({ "kind": "call", "name": "usetikzlibrary", "args": [{ "open": "{", "keys": [{ "key": lib, "value": null }] }], "at": draw["run"]["load_at"], "line": true, "package": tikz });
    let id = server
        .request("satex/dialogApply", json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": [call] }));
    let out = server.response(id)["result"].clone();
    let written = applied(text, &uri, &json!({ "changes": { uri.clone(): out["edits"] } }), &[]);
    assert!(written.contains("\\usetikzlibrary{shapes.geometric,shapes.symbols}\n\\begin{document}"), "{written}");
    assert_eq!(written.matches("\\usetikzlibrary").count(), 1, "one list, no second line: {written}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The property editor's keys come from the run: each `/tikz/` key with the value type its handler and code give,
/// choices with their values, and a document style with its body and the snapshot of its defining call.
#[test]
fn tikz_plugin_offers_the_runs_keys_and_styles() {
    let text = "\\documentclass{article}\n\\usepackage{tikz}\n\\tikzset{box/.style={draw, rounded corners}, hot/.style={fill=red!20}}\n\\tikzset{pace/.is choice, pace/fast/.code={}, pace/slow/.code={}}\n\\begin{document}\n\\begin{tikzpicture}\n  \\node[box] (a) {A};\n\\end{tikzpicture}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("tikz-keys", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 6, 3);
    let views = at(&mut server, &uri, "satex/view", 6, 3);
    let draw = &views.as_array().unwrap().iter().find(|v| v["plugin"] == "tikz").expect("a drawing")["sections"][0];
    let keys = draw["run"]["keys"].as_array().unwrap();
    let key = |name: &str| keys.iter().find(|k| k["name"] == name).unwrap_or_else(|| panic!("{name}: {keys:?}"));
    for (name, ty) in
        [("fill", "color"), ("line width", "length"), ("thick", "flag"), ("pace", "choice"), ("box", "flag")]
    {
        assert_eq!(key(name)["type"], ty, "{name}: {}", key(name));
    }
    assert_eq!(key("fill")["default"], "", "fill alone fills: {}", key("fill"));
    assert!(key("line width")["default"].is_null(), "line width needs a value: {}", key("line width"));
    assert_eq!(key("pace")["choices"], json!(["fast", "slow"]), "{}", key("pace"));
    assert!(!keys.iter().any(|k| k["name"].as_str().unwrap().contains(['@', '/'])), "no internals, no subkeys");
    assert_eq!(key("box")["body"], "draw, rounded corners");
    assert_eq!(key("box")["style"], json!({ "def": 0, "key": "box/.style" }));
    assert_eq!(key("hot")["style"], json!({ "def": 0, "key": "hot/.style" }), "one snapshot per defining call");
    assert_eq!(key("hot")["body"], "fill=red!20");
    let def = &draw["run"]["defs"][0];
    assert_eq!((def["name"].as_str(), def["range"]["start"]["line"].as_u64()), (Some("tikzset"), Some(2)), "{def}");
    assert!(key("thick")["style"].is_null(), "TikZ's own styles are no document styles");
    assert!(key("thick")["body"].as_str().unwrap().starts_with("line width"), "{}", key("thick"));
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The canvas writes through the snapshot printer: the picture's options and body, a document style edited or
/// removed in its `\\tikzset`, a library and a style added before `\\begin{document}`. Untouched text stays byte for
/// byte.
#[test]
fn tikz_plugin_prints_through_snapshots() {
    let text = "\\documentclass{article}\n\\usepackage{tikz}\n\\tikzset{box/.style={draw}, % boxes\n  hot/.style={fill=red!20}}\n\\begin{document}\n\\begin{tikzpicture}[x=1cm, % wide\n  y=1cm]\n  \\node[box] (a) {A};\n\\end{tikzpicture}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("tikz-print", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 7, 3);
    let views = at(&mut server, &uri, "satex/view", 7, 3);
    let draw = &views.as_array().unwrap().iter().find(|v| v["plugin"] == "tikz").expect("a drawing")["sections"][0];
    let run = &draw["run"];
    // a style on the call's second line is found too
    let hot = run["keys"].as_array().unwrap().iter().find(|k| k["name"] == "hot").cloned().unwrap_or_default();
    assert_eq!(hot["style"], json!({ "def": 0, "key": "hot/.style" }), "{hot}");
    let mut pic = draw["node"].clone();
    pic["args"][0]["keys"] =
        json!([{ "key": "x", "value": "2cm" }, { "key": "y", "value": "1cm" }, { "key": "scale", "value": null }]);
    pic["body"] = json!(draw["body"].as_str().unwrap().replace("{A}", "{Alpha}"));
    let mut def = run["defs"][0].clone();
    def["args"][0]["keys"] = json!([{ "key": "hot/.style", "value": "fill=blue!20" }]);
    let tikz = json!({ "name": "tikz", "options": "" });
    let call = |name: &str, keys: Value| json!({ "kind": "call", "name": name, "args": [{ "open": "{", "keys": keys }], "at": run["load_at"], "line": true, "package": tikz });
    let lib = call("usetikzlibrary", json!([{ "key": "positioning", "value": null }]));
    let made = call("tikzset", json!([{ "key": "cold/.style", "value": "" }]));
    let id = server.request(
        "satex/dialogApply",
        json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": [pic, def, lib, made] }),
    );
    let response = server.response(id);
    let out = response["result"].clone();
    let written = applied(text, &uri, &json!({ "changes": { uri.clone(): out["edits"] } }), &[]);
    // the list's separator is its first one without the comment
    let want = "\\documentclass{article}\n\\usepackage{tikz}\n\\tikzset{hot/.style={fill=blue!20}}\n\\usetikzlibrary{positioning}\n\\tikzset{cold/.style={}}\n\\begin{document}\n\\begin{tikzpicture}[x=2cm, % wide\n  y=1cm, \n  scale]\n  \\node[box] (a) {Alpha};\n\\end{tikzpicture}\n\\end{document}\n";
    assert_eq!(written, want, "{response}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The canvas's matrix of nodes (`views.js` `toMatrix`): steps between origins from the anchor
/// node keep every node where it stood, as the run computes them.
#[test]
fn tikz_plugin_matrix_keeps_the_nodes_places() {
    let text = "\\documentclass{article}\n\\usepackage{tikz}\n\\usetikzlibrary{matrix}\n\\begin{document}\n\\begin{tikzpicture}[every node/.style={draw}]\n  \\matrix (m) [matrix of nodes, row sep={2cm,between origins}, column sep={3cm,between origins}, matrix anchor=a.center] at (1,2) {\n    |(a)| A & |[circle] (b)| Bee \\\\\n     & |(c)| C \\\\\n  };\n  \\draw[->] (a) -- (c);\n\\end{tikzpicture}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("tikz-matrix", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 5, 3);
    let views = at(&mut server, &uri, "satex/view", 5, 3);
    let draw = &views.as_array().unwrap().iter().find(|v| v["plugin"] == "tikz").expect("a drawing")["sections"][0];
    let node = |name: &str| {
        let n = draw["nodes"].as_array().unwrap().iter().find(|n| n["name"] == name).cloned();
        let n = n.unwrap_or_else(|| panic!("{name}: {draw}"));
        (n["x"].as_f64().unwrap(), n["y"].as_f64().unwrap())
    };
    let near = |(x, y): (f64, f64), (ex, ey): (f64, f64)| (x - ex).abs() < 0.01 && (y - ey).abs() < 0.01;
    // the anchor node at `at`, the others whole steps from it
    let (step_x, step_y) = (3.0, 2.0);
    let a = (1.0, 2.0);
    assert!(near(node("a"), a), "{draw}");
    assert!(near(node("b"), (a.0 + step_x, a.1)), "{draw}");
    assert!(near(node("c"), (a.0 + step_x, a.1 - step_y)), "{draw}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Without tikz the new picture loads it; `enabled: false` takes lens, view and action away.
#[test]
fn tikz_plugin_new_drawing_and_off() {
    let text = "\\documentclass{article}\n\\begin{document}\nText\n\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("tikz-new", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 2, 1);
    let actions = at(&mut server, &uri, "textDocument/codeAction", 3, 0);
    let titles: Vec<&Value> = actions.as_array().unwrap().iter().map(|a| &a["title"]).collect();
    let new = actions.as_array().unwrap().iter().find(|a| a["title"] == "Insert tikzpicture (adds \\usepackage{tikz})");
    let out = applied(text, &uri, &new.unwrap_or_else(|| panic!("{titles:?}"))["edit"], &[]);
    assert!(
        out.contains("\\usepackage{tikz}\n\\begin{document}\nText\n\\begin{tikzpicture}\n  \\node[draw] (a)"),
        "{out}"
    );
    assert_eq!(at(&mut server, &uri, "satex/view", 3, 0)[0]["title"], "New drawing");
    assert_eq!(at(&mut server, &uri, "satex/view", 2, 1), json!([]), "not on a line with text");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    let (mut server, uri, dir) = open_set(
        "tikz-off",
        PICTURE,
        &[
            "type_plugins.tikz.enabled=false",
            "type_plugins.page.enabled=false",
            "type_plugins.font.enabled=false",
            "type_plugins.class.enabled=false",
            "type_plugins.history.enabled=false",
            "type_plugins.information.enabled=false",
        ],
    );
    let _ = at(&mut server, &uri, "textDocument/hover", 4, 3);
    assert_eq!(at(&mut server, &uri, "satex/view", 5, 3), json!([]));
    let actions = at(&mut server, &uri, "textDocument/codeAction", 9, 0);
    assert!(
        !actions.as_array().unwrap().iter().any(|a| a["title"].as_str().unwrap_or_default().contains("tikzpicture"))
    );
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    assert_eq!(server.response(id)["result"], json!([]));
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A primitive, or a name that stands for itself, has no "Expands to" line.
#[test]
fn a_primitive_never_expands_to_itself() {
    for (tag, text) in [
        ("par-plain", "\\par\n\\bye\n"),
        ("par-latex", "\\documentclass{article}\n\\begin{document}\n\\par\n\\end{document}\n"),
    ] {
        let line = text.lines().position(|l| l == "\\par").unwrap() as u32;
        let (mut server, uri, _, dir) = open_unsaved(tag, text);
        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": 2 } }),
        );
        let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
        assert!(!hover.contains("Expands to `\\par`"), "{tag}: {hover}");
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A hover shows a body as TeX prints it, never more than its first four
/// lines: a long definition must not fill the screen. The rest is counted.
#[test]
fn a_hover_shows_at_most_four_lines_of_a_body() {
    let long = ["lorem ipsum dolor"; 40].join(" ");
    let catcodes = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 ";
    let text = format!("{catcodes}\\def\\longbody#1{{#1 {long}}}\n\\longbody{{a}}\n");
    let (mut server, uri, _, dir) = open_unsaved("hover-long-body", &text);
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 2 } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    let block = hover.split("```tex\n").nth(1).and_then(|b| b.split("\n```").next()).unwrap_or_default();
    let lines: Vec<&str> = block.lines().collect();
    // four lines of the body and the count of the rest
    assert!(lines.len() <= 4 + 1, "{hover}");
    assert!(lines.last().is_some_and(|l| l.contains("more characters")), "{hover}");
    assert!(lines[0].starts_with("#1 lorem"), "the body as TeX prints it: {hover}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A cursor on the `\` of a command is on that command, also right after
/// another one (`\aa|\bb`): the hover is of `\bb`. It was of `\aa`,
/// whose match ends where the cursor stands, so the card left the command.
#[test]
fn a_cursor_on_the_backslash_is_on_its_command() {
    let catcodes = "\\catcode`\\{=1 \\catcode`\\}=2 ";
    let text = format!("{catcodes}\\def\\aa{{first}}\\def\\bb{{second}}\n\\aa\\bb\n");
    let (mut server, uri, _, dir) = open_unsaved("hover-backslash", &text);
    let at = "\\aa".len();
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": at } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(hover.contains("bb") && !hover.contains("\\aa"), "{hover}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Applies the WorkspaceEdit `edit` (with `${name}` templates filled from `vars`) to `text`,
/// the file `uri`: what the view renderer does.
fn applied(text: &str, uri: &str, edit: &Value, vars: &[(&str, &str)]) -> String {
    let mut edits: Vec<(usize, usize, String)> = edit["changes"][uri]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|e| {
            let off = |p: &Value| {
                let line = p["line"].as_u64().unwrap() as usize;
                let start: usize = text.split_inclusive('\n').take(line).map(str::len).sum();
                start + p["character"].as_u64().unwrap() as usize
            };
            let mut t = e["newText"].as_str().unwrap().to_string();
            // `${?k}…${/k}`: kept when `k` has a value, as the client fills it
            while let Some(a) = t.find("${?") {
                let k = t[a + 3..].split('}').next().unwrap().to_string();
                let close = format!("${{/{k}}}");
                let b = t.find(&close).unwrap();
                let filled = vars.iter().any(|(n, v)| *n == k && !v.trim().is_empty());
                let body = if filled { t[a + k.len() + 4..b].to_string() } else { String::new() };
                t.replace_range(a..b + close.len(), &body);
            }
            for (k, v) in vars {
                t = t.replace(&format!("${{{k}}}"), v);
            }
            (off(&e["range"]["start"]), off(&e["range"]["end"]), t)
        })
        .collect();
    edits.sort_by_key(|e| std::cmp::Reverse(e.0));
    let mut out = text.to_string();
    for (a, b, t) in edits {
        out.replace_range(a..b, &t);
    }
    out
}

/// A form's snapshots (`print`) filled with `vars` as `snapshot.js` `fill` fills them, printed by
/// the server and written into `text`.
fn print_form(server: &mut Server, text: &str, uri: &str, print: &Value, vars: &[(&str, &str)]) -> String {
    let mut nodes = print["nodes"].clone();
    for f in print["fills"].as_array().unwrap() {
        let v = vars.iter().find(|(n, _)| f[0] == *n).map_or("", |(_, v)| *v);
        let node = &mut nodes[f[1].as_u64().unwrap() as usize];
        let Some(a) = f[2].as_u64() else {
            node["body"] = json!(v);
            continue;
        };
        let arg = &mut node["args"][a as usize];
        let Some(k) = f[3].as_str() else {
            arg["text"] = json!(v);
            continue;
        };
        let keys = arg["keys"].as_array_mut().unwrap();
        match keys.iter().position(|x| x["key"] == k) {
            Some(i) if v.trim().is_empty() => drop(keys.remove(i)),
            Some(i) => keys[i]["value"] = json!(v),
            None if v.trim().is_empty() => {}
            None => keys.push(json!({ "key": k, "value": v })),
        }
    }
    let params = json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": nodes });
    let id = server.request("satex/dialogApply", params);
    let out = server.response(id)["result"].clone();
    applied(text, uri, &json!({ "changes": { uri: out["edits"] } }), &[])
}

/// The manager `plugin` opens without a position, as a sidebar asks.
fn manager(server: &mut Server, uri: &str, plugin: &str) -> Value {
    let id = server.request("satex/view", json!({ "textDocument": { "uri": uri }, "plugin": plugin }));
    server.response(id)["result"][0].clone()
}

fn record<'a>(view: &'a Value, title: &str) -> &'a Value {
    view["sections"][0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["title"] == title)
        .unwrap_or_else(|| panic!("{title}: {view}"))
}

fn field_of<'a>(record: &'a Value, name: &str) -> &'a Value {
    record["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == name)
        .unwrap_or_else(|| panic!("{name}: {record}"))
}

const GLOSSARY: &str = "\\documentclass{article}\n\\usepackage{glossaries}\n\\newglossaryentry{graph}{name={graph},description={a set of nodes and edges},plural={graphs}}\n\\newglossaryentry{tree}{name=tree,description={a connected acyclic graph}}\n\\newacronym{cfg}{CFG}{control flow graph}\n\\begin{document}\nA \\gls{graph} and \\glspl{graph}, a \\gls{cfg}.\n\\end{document}\n";

/// A key-value family a document sets up (`\pgfkeys{/demo/.cd, width/.initial=2cm}`) is an option path for the
/// key tools, no glossary entry. Bug pinned: the glossary manager listed `/demo` as an unused entry and offered to
/// edit its `.code` handlers (2026-12-17).
#[test]
fn a_key_family_is_no_glossary_entry() {
    let doc = "\\documentclass{article}\n\\usepackage{tikz}\n\\usepackage{glossaries}\n\\makeglossaries\n\
               \\newglossaryentry{graph}{name={graph},description={a set of nodes}}\n\
               \\pgfkeys{/demo/.cd, width/.initial=2cm, color/.style={fill=#1}}\n\
               \\begin{document}\n\\gls{graph}\n\\end{document}\n";
    let (mut server, uri, _dir) = open_set("keyfamily", doc, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 7, 2);
    let view = manager(&mut server, &uri, "glossary");
    let text = view.to_string();
    assert!(text.contains("graph") && !text.contains("/demo"), "{text}");
}

/// TikZ nodes and libraries are names the document declares, but no list of terms. Pins the
/// "Edit glossary" icon beside every `\\node` line and the manager listing `alpha` and `positioning` (2026-12-19).
#[test]
fn tikz_nodes_are_no_glossary_entries() {
    let doc = "\\documentclass{article}\n\\usepackage{tikz}\n\\usetikzlibrary{positioning}\n\\usepackage{glossaries}\n\\makeglossaries\n\
               \\newglossaryentry{graph}{name={graph},description={a set of nodes}}\n\\newacronym{cfg}{CFG}{control flow graph}\n\
               \\begin{document}\n\\gls{graph}\n\\begin{tikzpicture}\n\\node[draw] (alpha) at (0,0) {Alpha};\n\
               \\end{tikzpicture}\n\\end{document}\n";
    let (mut server, uri, _dir) = open_set("tikz-keys", doc, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 8, 2);
    let text = manager(&mut server, &uri, "glossary").to_string();
    assert!(text.contains("graph") && text.contains("cfg"), "{text}");
    assert!(!text.contains("alpha") && !text.contains("positioning"), "{text}");
}

/// The glossary manager: every declared key with its fields, uses and the run's stored forms. Editing a field
/// writes the call, a new entry is made like the document's, and deleting refuses while used unless the uses are
/// replaced first.
#[test]
fn glossary_manager_round_trips() {
    let (mut server, uri, dir) = open_set("glossary", GLOSSARY, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 6, 9);
    let view = manager(&mut server, &uri, "glossary");
    let graph = record(&view, "graph");
    assert_eq!(graph["badge"], Value::Null, "{graph}");
    assert_eq!(record(&view, "tree")["badge"], "unused");
    // one line: name, short description; the uses as places, no stored internals
    assert_eq!(graph["detail"], "graph · a set of nodes and edges", "{graph}");
    let uses = graph["uses"].as_str().unwrap_or_default();
    assert!(
        uses.contains("main.tex:3`") && uses.contains("Used at `") && uses.matches("main.tex:7`").count() == 1,
        "one place per line: {uses}"
    );
    assert!(graph["table"].is_null() && !graph.to_string().contains("@gls@"), "{graph}");
    let cfg = &record(&view, "cfg")["detail"];
    assert!(
        cfg.as_str().is_some_and(|d| d.starts_with("CFG · control flow graph") && !d.contains("main")),
        "the default type unsaid: {cfg}"
    );
    // a field: the description, written back in braces
    let desc = field_of(graph, "description");
    assert_eq!(desc["value"], "a set of nodes and edges");
    let out = applied(GLOSSARY, &uri, &desc["edit"], &[("value", "nodes, edges")]);
    assert!(out.contains("description={nodes, edges},plural"), "{out}");
    // the acronym's groups are named by the fields the run stored their text in
    let cfg = record(&view, "cfg");
    let names: Vec<&str> = cfg["fields"].as_array().unwrap().iter().filter_map(|f| f["name"].as_str()).collect();
    assert!(names.contains(&"short") && names.contains(&"long"), "{names:?}");
    // delete: refused while used, allowed when unused
    let used = &graph["actions"][0];
    assert!(used["disabled"].as_str().is_some_and(|r| r.contains("Used 2 times")), "{used}");
    let tree = record(&view, "tree");
    assert_eq!(tree["actions"][0]["disabled"], Value::Null);
    let out = applied(GLOSSARY, &uri, &tree["actions"][0]["edit"], &[]);
    assert!(!out.contains("{tree}") && out.contains("{cfg}"), "{out}");
    // replace the uses of graph by tree, then delete graph
    let replace = &graph["forms"][0];
    let out = applied(GLOSSARY, &uri, &replace["edit"], &[("key", "tree")]);
    assert!(out.contains("A \\gls{tree} and \\glspl{tree}") && !out.contains("{graph}"), "{out}");
    // add: a call like the document's own
    let kinds = view["sections"][0]["add"]["kinds"].as_array().unwrap();
    let new = kinds.iter().find(|k| k["name"] == "\\newglossaryentry").expect("newglossaryentry kind");
    let vars = [("key", "dag"), ("name", "DAG"), ("description", "a directed acyclic graph"), ("plural", "DAGs")];
    let out = print_form(&mut server, GLOSSARY, &uri, &new["print"], &vars);
    // a new node prints in the printer's one form
    assert!(
        out.contains("\\newglossaryentry{dag}{name=DAG, description=a directed acyclic graph, plural=DAGs}\n"),
        "{out}"
    );
    // every key of the family the run defined: a field to add, an optional one to remove
    let names = graph["more"]["names"].to_string();
    assert!(names.contains("\"symbol\"") && names.contains("\"first\"") && !names.contains("\"plural\""), "{names}");
    let out = applied(GLOSSARY, &uri, &graph["more"]["edit"], &[("name", "symbol"), ("value", "G")]);
    assert!(out.contains("plural={graphs},symbol={G}}"), "{out}");
    let out = applied(GLOSSARY, &uri, &field_of(graph, "plural")["remove"], &[]);
    assert!(out.contains("description={a set of nodes and edges}}\n"), "{out}");
    assert!(field_of(graph, "name")["remove"].is_null(), "every entry writes a name: {graph}");
    // a new entry writes only the fields given
    let short = [("key", "dag"), ("name", "DAG"), ("description", "d")];
    let out = print_form(&mut server, GLOSSARY, &uri, &new["print"], &short);
    assert!(out.contains("\\newglossaryentry{dag}{name=DAG, description=d}\n"), "{out}");
    let symbol = new["fields"].as_array().unwrap().iter().find(|f| f["name"] == "symbol").expect("symbol from the run");
    assert_eq!(symbol["more"], true, "{symbol}");
    // the view at a use focuses that key
    let views = at(&mut server, &uri, "satex/view", 6, 9);
    let mine = views.as_array().unwrap().iter().find(|v| v["plugin"] == "glossary").expect("glossary view at \\gls");
    assert_eq!(mine["sections"][0]["focus"], "graph");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn managers_switch_off() {
    // one server with every manager off: each switch is read on its own, one run is enough
    let plugins = ["glossary", "theorem", "bibliography", "index"];
    let sets: Vec<String> = plugins.iter().map(|p| format!("type_plugins.{p}.enabled=false")).collect();
    let sets: Vec<&str> = sets.iter().map(String::as_str).collect();
    let (mut server, uri, dir) = open_set("off-managers", GLOSSARY, &sets);
    for plugin in plugins {
        assert_eq!(manager(&mut server, &uri, plugin), Value::Null, "{plugin}");
    }
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    let (mut server, uri, dir) = open_set("off-savebox", SAVEBOX, &["type_plugins.savebox.enabled=false"]);
    let actions = at(&mut server, &uri, "textDocument/codeAction", 4, 9);
    assert!(!actions.to_string().contains("in a box"), "{actions}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

const REFS: &str = "@book{knuth,\n  author = {Donald E. Knuth},\n  title = {The {\\TeX}book},\n  year = 1984,\n  publisher = {Addison-Wesley}\n}\n\n@article{lamport,\n  author = {Leslie Lamport},\n  title = {Time, Clocks},\n  journal = {CACM},\n  year = {1978}\n}\n";
const CITES: &str = "\\documentclass{article}\n\\usepackage{makeidx}\n\\makeindex\n\\begin{document}\nText \\cite{knuth} \\index{graph} \\index{graph!directed} \\index{tree}.\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n";

/// A bibliography manager's request (`satex/dialogApply` of kind snapshot with an object).
fn bib_op(server: &mut Server, uri: &str, payload: Value) -> Value {
    let id = server
        .request("satex/dialogApply", json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": payload }));
    let r = server.response(id);
    assert!(r["error"].is_null(), "{r}");
    r["result"].clone()
}

/// The bibliography manager as a reference manager: each entry's snapshot printed back (a value, a new field, a
/// renamed key with its `\cite`s, a deletion), datatype checks, a type converted with fields mapped, references
/// imported (new from RIS, an update matched by title keeping local values), a constant made and renamed. The index
/// manager: terms with subentries, rename.
#[test]
fn bibliography_and_index_managers_round_trip() {
    let (mut server, uri, dir) = open_with("bibmgr", CITES, &[("refs.bib", REFS)], &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 4, 12);
    let view = manager(&mut server, &uri, "bibliography");
    let refs = &view["sections"][0];
    assert_eq!(refs["kind"], "references", "{view}");
    let item = |key: &str| {
        refs["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["key"] == key)
            .cloned()
            .unwrap_or_else(|| panic!("{key}: {refs}"))
    };
    let knuth = item("knuth");
    assert!(knuth["places"].as_str().is_some_and(|u| u.contains("main.tex:5`")), "{knuth}");
    assert_eq!((knuth["cited"].as_u64(), item("lamport")["cited"].as_u64()), (Some(1), Some(0)));
    assert_eq!(knuth["author"], "Knuth");
    assert!(
        refs["checks"]["author"].to_string().contains("names") && refs["checks"]["pages"].to_string().contains("pages"),
        "{}",
        refs["checks"]
    );
    let article =
        refs["types"].as_array().unwrap().iter().find(|t| t["name"] == "article").expect("article from plain.bst");
    assert!(article["required"].to_string().contains("journal"), "{article}");
    let file = knuth["file"].as_str().unwrap().to_string();
    let print = |server: &mut Server, node: Value| {
        bib_op(server, &uri, json!({ "bib": "print", "file": file, "nodes": [node] }))
    };
    let bib_uri = |r: &Value| {
        r["edits"]["changes"].as_object().unwrap().keys().find(|k| k.ends_with("refs.bib")).cloned().unwrap()
    };
    // a value, a new field: printed into the entry as written
    let mut node = knuth["node"].clone();
    node["args"][1]["keys"][2]["value"] = json!("1986");
    node["args"][1]["keys"].as_array_mut().unwrap().push(json!({ "key": "address", "value": "Reading" }));
    let r = print(&mut server, node);
    let out = applied(REFS, &bib_uri(&r), &r["edits"], &[]);
    assert!(
        out.contains("year = 1986,") && out.contains("publisher = {Addison-Wesley},\n  address = {Reading}\n}"),
        "{out}"
    );
    // a renamed key rewrites its citations
    let mut node = knuth["node"].clone();
    node["args"][0]["text"] = json!("knuth84");
    let r = print(&mut server, node);
    assert!(applied(REFS, &bib_uri(&r), &r["edits"], &[]).starts_with("@book{knuth84,"));
    assert!(applied(CITES, &uri, &r["edits"], &[]).contains("Text \\cite{knuth84} \\index"), "{r}");
    // an uncited entry deletes
    let mut node = item("lamport")["node"].clone();
    node["drop"] = json!(true);
    let r = print(&mut server, node);
    let out = applied(REFS, &bib_uri(&r), &r["edits"], &[]);
    assert!(!out.contains("lamport") && out.contains("knuth"), "{out}");
    // article to inproceedings: the journal is the booktitle now (each the one field the other requires)
    let r = bib_op(&mut server, &uri, json!({ "bib": "convert", "key": "lamport", "to": "inproceedings" }));
    let out = applied(REFS, &bib_uri(&r), &r["edits"], &[]);
    assert!(
        out.contains("@inproceedings{lamport,") && out.contains("booktitle = {CACM}") && !out.contains("journal"),
        "{out}"
    );
    assert!(r["notes"].to_string().contains("journal becomes booktitle"), "{r}");
    // import: a new reference from RIS with a made key; an update by title keeps local values unasked
    let ris = "TY  - JOUR\nTI  - Literate Programming\nAU  - Knuth, Donald E.\nT2  - The Computer Journal\nPY  - 1984\nSP  - 97\nEP  - 111\nER  - \n";
    let r = bib_op(&mut server, &uri, json!({ "bib": "import", "text": ris, "file": file, "keys": "new" }));
    let row = &r["rows"][0];
    assert_eq!((row["key"].as_str(), row["match"].is_null()), (Some("knuth1984literate"), true), "{r}");
    let w = print(&mut server, row["node"].clone());
    let out = applied(REFS, &bib_uri(&w), &w["edits"], &[]);
    assert!(out.ends_with("}\n\n@article{knuth1984literate,\n  title = {Literate Programming},\n  author = {Knuth, Donald E.},\n  journal = {The Computer Journal},\n  year = 1984,\n  pages = {97--111}\n}\n"), "{out}");
    let update = "@book{other, title = {The {\\TeX}book}, author = {Donald E. Knuth}, year = 1984, publisher = {AW}, isbn = {0-201-13447-0}}";
    let r = bib_op(&mut server, &uri, json!({ "bib": "import", "text": update, "file": file, "keys": "keep" }));
    let row = &r["rows"][0];
    assert_eq!(row["match"], "knuth", "{r}");
    let fields = row["fields"].as_array().unwrap();
    assert!(fields.iter().any(|f| f["name"] == "isbn" && f["old"].is_null()), "{r}");
    assert!(
        fields.iter().any(|f| f["name"] == "publisher" && f["old"] == "Addison-Wesley"),
        "the client asks before a local value goes: {r}"
    );
    // a constant made from a value, then renamed with its uses
    let r =
        bib_op(&mut server, &uri, json!({ "bib": "constant", "make": "Addison-Wesley", "name": "aw", "file": file }));
    let out = applied(REFS, &bib_uri(&r), &r["edits"], &[]);
    assert!(
        out.starts_with("@string{aw = {Addison-Wesley}}\n@book{knuth,") && out.contains("publisher = aw\n"),
        "{out}"
    );
    let with = "@string{aw = {Addison-Wesley}}\n".to_string() + REFS.replace("{Addison-Wesley}", "aw").as_str();
    std::fs::write(dir.join("refs.bib"), &with).unwrap();
    let r = bib_op(&mut server, &uri, json!({ "bib": "constant", "name": "aw", "rename": "addwes", "file": file }));
    let out = applied(&with, &bib_uri(&r), &r["edits"], &[]);
    assert!(out.starts_with("@string{addwes = {Addison-Wesley}}") && out.contains("publisher = addwes\n"), "{out}");
    let refused = server.request("satex/dialogApply", json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": { "bib": "constant", "name": "aw", "delete": true } }));
    assert!(server.response(refused)["error"].to_string().contains("used by knuth"));
    let index = manager(&mut server, &uri, "index");
    let graph = record(&index, "graph");
    assert!(graph["table"]["rows"].to_string().contains("directed"), "{graph}");
    let out = applied(CITES, &uri, &graph["forms"][0]["edit"], &[("entry", "network"), ("sort", "")]);
    assert!(out.contains("\\index{network} \\index{network!directed} \\index{tree}"), "{out}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

const INDEX: &str = "\\documentclass{article}\n\\usepackage{makeidx}\n\\makeindex\n\\begin{document}\nA\\index{alpha!beta} B\\index{x@$x$|seealso{alpha}} C\\index{eps|see{alpha}}\nD\\index{Beta@\\textbf{Beta}} E\\index{zeta|(} F\\index{zeta|)} G\\index{delta|textbf}\n\\printindex\n\\end{document}\n";

/// Every index entry path is a record with levels, sort key, page format and cross reference as fields.
/// Subentries, `@` keys and `|see` edit too, an emptied format goes with its `|`, a range keeps its parentheses, and
/// deleting removes the calls.
#[test]
fn index_manager_edits_every_part() {
    let (mut server, uri, dir) = open_set("idxmgr", INDEX, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 4, 3);
    let view = manager(&mut server, &uri, "index");
    let titles: Vec<&str> =
        view["sections"][0]["items"].as_array().unwrap().iter().filter_map(|r| r["title"].as_str()).collect();
    assert!(
        titles.contains(&"alpha › beta") && titles.contains(&"\\textbf{Beta}") && titles.contains(&"$x$"),
        "{titles:?}"
    );
    let edit =
        |title: &str, vars: &[(&str, &str)]| applied(INDEX, &uri, &record(&view, title)["forms"][0]["edit"], vars);
    // a subentry: its own level only
    let out = edit("alpha › beta", &[("entry", "gamma"), ("sort", "")]);
    assert!(out.contains("\\index{alpha!gamma}"), "{out}");
    // a parent renames its subentries' level too
    let out = edit("alpha", &[("entry", "omega"), ("sort", "")]);
    assert!(out.contains("\\index{omega!beta}"), "{out}");
    // a sort key: kept, changed, dropped
    let beta = record(&view, "\\textbf{Beta}");
    assert_eq!(field_of(&beta["forms"][0], "sort")["value"], "Beta");
    let out = edit("\\textbf{Beta}", &[("entry", "\\textbf{Beta}"), ("sort", "")]);
    assert!(out.contains("\\index{\\textbf{Beta}}"), "{out}");
    // cross references
    let out = edit("$x$", &[("entry", "$x$"), ("sort", "x"), ("seealso", "beta")]);
    assert!(out.contains("\\index{x@$x$|seealso{beta}}"), "{out}");
    let out = edit("eps", &[("entry", "eps"), ("sort", ""), ("see", "omega")]);
    assert!(out.contains("\\index{eps|see{omega}}"), "{out}");
    // page formats: a range keeps `(` and `)`, an emptied format drops its `|`
    let out = edit("zeta", &[("entry", "zeta"), ("sort", ""), ("format", "textit")]);
    assert!(out.contains("\\index{zeta|(textit} F\\index{zeta|)}"), "{out}");
    let out = edit("delta", &[("entry", "delta"), ("sort", ""), ("format", "")]);
    assert!(out.contains("G\\index{delta}\n"), "{out}");
    let out = applied(INDEX, &uri, &record(&view, "zeta")["actions"][0]["edit"], &[]);
    assert!(out.contains("E F G"), "{out}");
    // a new call is written at the cursor: a template the client fills
    let page = &view["sections"][0]["add"]["kinds"][0]["insert"];
    assert_eq!(
        page,
        "\\index{${?sort}${sort}@${/sort}${entry}${?subentry}!${subentry}${/subentry}${?format}|${format}${/format}}"
    );
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

const BIBITEMS: &str = "\\documentclass{article}\n\\begin{document}\nSee \\cite{knuth84} and \\cite{lamport94,knuth84}.\n\\begin{thebibliography}{9}\n\\bibitem{knuth84} D.~E. Knuth.\n\\newblock Literate programming.\n\\newblock {\\em The Computer Journal}, 27(2):97--111, 1984.\n\\bibitem[Lam94]{lamport94} Leslie Lamport. {\\LaTeX}: A Document Preparation System. Addison-Wesley, 1994.\n\\bibitem{old} U. Nused. Text.\n\\end{thebibliography}\n\\end{document}\n";

/// Without a `.bib` file the manager lists `thebibliography`'s items: label, text and key edit in place (the key
/// in its `\\cite`s too), a new item goes before `\\end`, and converting writes a database of guessed `@misc` entries
/// and `\\bibliography` in the list's place.
#[test]
fn bibliography_manager_reads_thebibliography() {
    let (mut server, uri, dir) = open_set("bibitems", BIBITEMS, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 2, 6);
    let view = manager(&mut server, &uri, "bibliography");
    let knuth = record(&view, "knuth84");
    assert!(knuth["uses"].as_str().is_some_and(|u| u.contains("main.tex:3`")), "{knuth}");
    assert!(
        knuth["actions"][0]["disabled"].is_string() && record(&view, "old")["actions"][0]["disabled"].is_null(),
        "{view}"
    );
    let out = applied(BIBITEMS, &uri, &field_of(knuth, "key")["edit"], &[("value", "knuth")]);
    assert!(out.contains("\\cite{knuth} and \\cite{lamport94,knuth}") && out.contains("\\bibitem{knuth} D."), "{out}");
    let lamport = record(&view, "lamport94");
    assert_eq!(field_of(lamport, "label")["value"], "Lam94");
    let out = applied(BIBITEMS, &uri, &field_of(lamport, "label")["edit"], &[("value", "")]);
    assert!(out.contains("\\bibitem{lamport94} Leslie"), "{out}");
    let out = applied(BIBITEMS, &uri, &field_of(knuth, "label")["edit"], &[("value", "K84")]);
    assert!(out.contains("\\bibitem[K84]{knuth84} D."), "{out}");
    let out = applied(BIBITEMS, &uri, &field_of(lamport, "text")["edit"], &[("value", "L. Lamport. LaTeX. 1994.")]);
    assert!(out.contains("{lamport94} L. Lamport. LaTeX. 1994.\n\\bibitem{old}"), "{out}");
    let kinds = view["sections"][0]["add"]["kinds"].as_array().unwrap();
    let item = kinds.iter().find(|k| k["name"] == "\\bibitem").expect("a \\bibitem kind");
    let out = applied(
        BIBITEMS,
        &uri,
        &item["edit"],
        &[("citekey", "new"), ("label", ""), ("text", "A. Author. A title. 2001.")],
    );
    assert!(out.contains("Text.\n\\bibitem{new} A. Author. A title. 2001.\n\\end{thebibliography}"), "{out}");
    // convert: a database and \bibliography in the list's place
    let action = &view["sections"][2]["items"][0];
    assert_eq!(action["title"], "Convert to a .bib file");
    let changes = action["edits"]["documentChanges"].as_array().unwrap();
    assert_eq!(changes[0]["kind"], "create");
    let bib = changes[1]["edits"][0]["newText"].as_str().unwrap();
    assert!(
        bib.contains("@misc{knuth84,\n  author       = {D.~E. Knuth},\n  title        = {Literate programming},")
            && bib.contains("year         = {1984}"),
        "{bib}"
    );
    assert!(bib.contains("@misc{lamport94,\n  author       = {Leslie Lamport},\n  title        = {{\\LaTeX}: A Document Preparation System},"), "{bib}");
    assert!(bib.contains("@misc{old,\n  author = {U. Nused},\n  title  = {Text},\n}"), "{bib}");
    let tex_uri = changes[2]["textDocument"]["uri"].as_str().unwrap();
    let edit = json!({ "changes": { tex_uri: changes[2]["edits"] } });
    let out = applied(BIBITEMS, tex_uri, &edit, &[]);
    assert!(out.contains("knuth84}.\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}"), "{out}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

const THEOREMS: &str = "\\documentclass{article}\n\\usepackage{amsthm}\n\\newtheorem{theorem}{Theorem}[section]\n\\newtheorem{lemma}[theorem]{Lemma}\n\\theoremstyle{definition}\n\\newtheorem{definition}{Definition}\n\\begin{document}\n\\section{A}\n\\begin{theorem}\\label{thm:a}\nX.\n\\end{theorem}\n\\begin{lemma}\nY.\n\\end{lemma}\nSee \\ref{thm:a}.\n\\end{document}\n";

/// The theorem manager: the kinds the run defined with a number, their counters, instances with labels and
/// references. Renaming rewrites the definition, both ends and the kinds sharing the counter, and numbering writes
/// the group the document's own calls use.
#[test]
fn theorem_manager_round_trips() {
    let (mut server, uri, dir) = open_set("thmmgr", THEOREMS, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 8, 9);
    let view = manager(&mut server, &uri, "theorem");
    let theorem = record(&view, "theorem");
    assert!(theorem["detail"].as_str().unwrap().contains("within section"), "{theorem}");
    assert!(record(&view, "lemma")["detail"].as_str().unwrap().contains("shares theorem"), "{view}");
    assert_eq!(record(&view, "definition")["badge"], "unused");
    let rows = theorem["table"]["rows"].to_string();
    assert!(rows.contains("thm:a") && rows.contains("15"), "{rows}");
    let out = print_form(&mut server, THEOREMS, &uri, &field_of(theorem, "environment")["print"], &[("value", "thm")]);
    assert!(out.contains("\\newtheorem{thm}{Theorem}[section]\n\\newtheorem{lemma}[thm]{Lemma}"), "{out}");
    assert!(out.contains("\\begin{thm}\\label{thm:a}\nX.\n\\end{thm}"), "{out}");
    // definition: numbered within section, in the slot \newtheorem's calls use
    let numbering = |env: &str, choice: &str| {
        let r = record(&view, env);
        let f = r["forms"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["title"] == "Set numbering")
            .unwrap_or_else(|| panic!("{r}"));
        applied(THEOREMS, &uri, &f["edits"][choice], &[])
    };
    assert!(numbering("definition", "within section").contains("\\newtheorem{definition}{Definition}[section]"));
    // one numbering at a time: the other slot is cleared, a later kind is no counter to share
    assert!(numbering("lemma", "within section").contains("\\newtheorem{lemma}{Lemma}[section]\n"));
    assert!(numbering("theorem", "own counter").contains("\\newtheorem{theorem}{Theorem}\n"));
    let form = &theorem["forms"][0];
    assert_eq!(form["fields"][0]["value"], "within section", "{form}");
    let choices = form["fields"][0]["choices"].to_string();
    assert!(!choices.contains("shares definition") && !choices.contains('@'), "{choices}");
    assert!(record(&view, "definition")["forms"][0]["fields"][0]["choices"].to_string().contains("shares theorem"));
    // instances are places to open
    assert!(theorem["uses"].as_str().is_some_and(|u| u.contains("main.tex:9` (thm:a)")), "{theorem}");
    // a new kind: like the document's call, numbered as chosen
    let new = &view["sections"][0]["add"]["kinds"][0];
    let vars = [("env", "prop"), ("title", "Proposition")];
    let out = print_form(&mut server, THEOREMS, &uri, &new["prints"]["shares theorem"], &vars);
    assert!(out.contains("{Definition}\n\\newtheorem{prop}[theorem]{Proposition}\n\\begin{document}"), "{out}");
    let out = print_form(&mut server, THEOREMS, &uri, &new["prints"]["within section"], &vars);
    assert!(out.contains("\\newtheorem{prop}{Proposition}[section]\n"), "{out}");
    let out = print_form(&mut server, THEOREMS, &uri, &new["prints"]["own counter"], &vars);
    assert!(out.contains("\\newtheorem{prop}{Proposition}\n"), "{out}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The gutter marks a widget where a lens stands, so each theorem kind's definition and each instance's `\\begin`
/// gets one, at the kind's name, opening the manager there. Bug pinned: amsthm documents had no lens, so the
/// manager had no way in from the editor.
#[test]
fn theorem_lenses_mark_definitions_and_instances() {
    let (mut server, uri, dir) = open_set("thmlens", THEOREMS, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 8, 9);
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses = server.response(id)["result"].clone();
    let mine: Vec<&Value> =
        (lenses.as_array().unwrap().iter()).filter(|l| l["command"]["arguments"][2] == "theorem").collect();
    let places: Vec<(u64, u64)> = (mine.iter())
        .map(|l| (l["range"]["start"]["line"].as_u64().unwrap(), l["range"]["start"]["character"].as_u64().unwrap()))
        .collect();
    let lines: Vec<&str> = THEOREMS.lines().collect();
    // each place is the `{` of its line's kind name plus one
    for &(line, col) in &places {
        assert_eq!(&lines[line as usize][col as usize - 1..col as usize], "{", "{line}:{col} {lenses}");
    }
    let mut on: Vec<u64> = places.iter().map(|p| p.0).collect();
    on.sort();
    let want: Vec<u64> = (lines.iter().enumerate())
        .filter(|(_, l)| {
            l.starts_with("\\newtheorem") || l.starts_with("\\begin{theorem}") || l.starts_with("\\begin{lemma}")
        })
        .map(|(i, _)| i as u64)
        .collect();
    assert_eq!(on, want, "{lenses}");
    // an instance's lens opens the theorem view there, on its kind and the instance
    let (line, col) = *places.iter().find(|p| lines[p.0 as usize].starts_with("\\begin{theorem}")).unwrap();
    let views = at(&mut server, &uri, "satex/view", line as u32, col as u32);
    let view = views.as_array().unwrap().iter().find(|v| v["plugin"] == "theorem");
    assert!(view.is_some_and(|v| v["sections"][0]["focus"] == "theorem"), "{views}");
    assert!(view.is_some_and(|v| v["sections"][1]["focus"].as_str().is_some_and(|f| f.contains("1.1"))), "{views}");
    // the counter and the one resetting it are two facets
    let view = manager(&mut server, &uri, "theorem");
    assert_eq!(record(&view, "theorem")["facets"], json!({ "counter": "own counter", "within": "within section" }));
    assert_eq!(record(&view, "lemma")["facets"], json!({ "counter": "shares theorem" }));
    // every instance, numbered as typeset, at its place and where it is referenced
    let instances = &view["sections"][1]["items"];
    let titles: Vec<&str> = instances.as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Theorem 1.1", "Lemma 1.2"], "{instances}");
    let sites: Vec<u64> =
        instances[0]["sites"].as_array().unwrap().iter().map(|s| s["line"].as_u64().unwrap()).collect();
    assert_eq!(sites, [9, 15], "the \\begin, then the \\ref: {instances}");
    assert_eq!(instances[0]["detail"], "thm:a");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A reference's completion ends with "Browse all labels…", which opens the labels
/// view at the reference; each label there says what it points at and writes itself into
/// the reference's braces.
#[test]
fn reference_completion_browses_labels() {
    let (mut server, uri, dir) = open_set("labelbrowse", THEOREMS, &[]);
    let line = THEOREMS.lines().position(|l| l.starts_with("See \\ref{")).unwrap() as u32;
    let items = complete(&mut server, &uri, line, 9);
    let browse = items.iter().find(|i| i["label"] == "Browse all labels…").unwrap_or_else(|| panic!("{items:?}"));
    assert_eq!(browse["command"]["arguments"][2], "labels", "{browse}");
    let views = at(&mut server, &uri, "satex/view", line, 9);
    let view = views.as_array().unwrap().iter().find(|v| v["plugin"] == "labels").unwrap_or_else(|| panic!("{views}"));
    let thm = &view["sections"][0]["items"][0];
    assert_eq!(thm["title"], "thm:a", "{view}");
    assert!(thm["detail"].as_str().unwrap().contains("theorem 1.1"), "{thm}");
    let edit = &thm["actions"][0]["edit"]["changes"][&uri][0];
    assert_eq!(
        (edit["newText"].as_str(), edit["range"]["start"]["character"].as_u64()),
        (Some("thm:a"), Some(9)),
        "{thm}"
    );
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

const SAVEBOX: &str = "\\documentclass{article}\n\\usepackage{tikz}\n\\usepackage{listings}\n\\begin{document}\n\\begin{tikzpicture}\n\\draw (0,0) -- (1,1);\n\\end{tikzpicture}\n\\begin{tikzpicture}\n\\draw (0,0) -- (1,1);\n\\end{tikzpicture}\n\\begin{lstlisting}\nx = {a % b}\n\\end{lstlisting}\n\\begin{tikzpicture}\n\\node {\\thepage};\n\\end{tikzpicture}\n\\begin{minipage}{2cm}Hi\\end{minipage}\n\\end{document}\n";

/// "Store in a box": a picture moves to the preamble in an `lrbox` (tikz changes catcodes), identical copies
/// share one box, a listing gets a minipage, a picture reading `\thepage` is refused, and plain text goes through
/// `\sbox`.
#[test]
fn savebox_stores_and_refuses() {
    let (mut server, uri, dir) = open_set("savebox", SAVEBOX, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 4, 9);
    let actions = at(&mut server, &uri, "textDocument/codeAction", 4, 9);
    let find = |title: &str| {
        actions.as_array().unwrap().iter().find(|a| a["title"].as_str().is_some_and(|t| t.starts_with(title))).cloned()
    };
    let one = find("Store tikzpicture in a box").unwrap_or_else(|| panic!("{actions}"));
    let out = applied(SAVEBOX, &uri, &one["edit"], &[]);
    // tikz makes `&` a character at its `\\begin`: the body is read as the environment reads it
    assert!(
        out.contains("\\newsavebox{\\tikzpicturebox}\n\\begin{lrbox}{\\tikzpicturebox}\n\\begin{tikzpicture}"),
        "{out}"
    );
    assert!(out.contains("\\begin{document}\n\\usebox{\\tikzpicturebox}\n\\begin{tikzpicture}"), "{out}");
    let both = find("Store 2 identical tikzpicture").unwrap_or_else(|| panic!("{actions}"));
    let out = applied(SAVEBOX, &uri, &both["edit"], &[]);
    assert_eq!(out.matches("\\usebox{\\tikzpicturebox}").count(), 2, "{out}");
    let hover = hover_md(&at(&mut server, &uri, "textDocument/hover", 4, 9));
    assert!(hover.contains("Storable in a box"), "{hover}");
    // the listing: verbatim, so through lrbox
    let listing = at(&mut server, &uri, "textDocument/codeAction", 10, 9);
    let store = listing
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["title"].as_str().is_some_and(|t| t.contains("in a box")))
        .cloned();
    let out = applied(SAVEBOX, &uri, &store.unwrap_or_else(|| panic!("{listing}"))["edit"], &[]);
    assert!(out.contains("\\begin{lrbox}{\\lstlistingbox}\n\\begin{minipage}"), "{out}");
    // \thepage reads where it stands
    let page = hover_md(&at(&mut server, &uri, "textDocument/hover", 13, 9));
    assert!(page.contains("Not storable") && page.contains("thepage"), "{page}");
    let none = at(&mut server, &uri, "textDocument/codeAction", 13, 9);
    assert!(!none.to_string().contains("in a box"), "{none}");
    let plain = at(&mut server, &uri, "textDocument/codeAction", 16, 9);
    let store =
        plain.as_array().unwrap().iter().find(|a| a["title"].as_str().is_some_and(|t| t.contains("in a box"))).cloned();
    let out = applied(SAVEBOX, &uri, &store.unwrap_or_else(|| panic!("{plain}"))["edit"], &[]);
    assert!(out.contains("\\sbox{\\minipagebox}{%\n\\begin{minipage}{2cm}Hi\\end{minipage}%\n}"), "{out}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

// --- incremental plugins (crates/editor/src/lsp/plugins/incremental.rs) ---

/// INITEX with braces and parameters, a definition, a used name and an
/// undefined one: each case edits one place of it.
const INC: &str = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\def\\greet#1{Hello, #1!}\\def\\nopes{}\n\\greet{world}  x % a note\n% a comment line\n  \\greet{you}\n\\nope\n{\\catcode`\\%=12 y % not a comment}\n\\end\n";

/// The diagnostics after editing `INC` into `new`, the reuse lines of
/// `satex/caches`, and the diagnostics a server that opens `new` publishes.
fn edit_inc(tag: &str, new: &str) -> (Value, Vec<String>, Value) {
    let (mut server, uri, _, dir) = open_unsaved(tag, INC);
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": new }] }),
    );
    let after = loop {
        let p = server.published();
        if p["params"]["version"] == 2 {
            break p["params"]["diagnostics"].clone();
        }
    };
    let id = server.request("satex/caches", json!({ "textDocument": { "uri": uri } }));
    let lines = server.response(id)["result"].as_array().cloned().unwrap_or_default();
    let reused = lines.iter().filter_map(Value::as_str).filter(|l| l.starts_with("reused ")).map(String::from);
    let reused = reused.collect();
    server.shutdown();
    let (server, _, fresh, dir2) = open_unsaved(tag, new);
    server.shutdown();
    assert_eq!(dir, dir2);
    let _ = std::fs::remove_dir_all(&dir);
    (after, reused, fresh["params"]["diagnostics"].clone())
}

/// Each edit a plugin takes keeps the run, and the results equal a fresh run's.
#[test]
fn incremental_edits_keep_the_run_and_equal_a_fresh_one() {
    let cases = [
        ("comment", INC.replace("% a comment line", "% a longer comment line"), "comment_edit"),
        ("trailing-comment", INC.replace("% a note", "% a notebook"), "comment_edit"),
        ("skipped-space", INC.replace("}  x", "}   x"), "whitespace_edit"),
        ("indent", INC.replace("  \\greet{you}", "    \\greet{you}"), "whitespace_edit"),
    ];
    for (tag, new, plugin) in cases {
        let (after, reused, fresh) = edit_inc(&format!("inc-{tag}"), &new);
        assert_eq!(reused, [format!("reused {plugin} 1")], "{tag}");
        assert_eq!(after, fresh, "{tag}: the kept run's results differ from a fresh run's");
    }
}

/// INITEX that ships one page: a comment after text, a comment line, skipped spaces and a `%` of
/// category 12, each a place `satex/holds` judges an edit at.
const SHIP: &str = "\\catcode`\\{=1 \\catcode`\\}=2 \\pdfoutput=1 \\pdfpagewidth=200pt \\pdfpageheight=50pt\n\\font\\f=cmr10 \\f\n\\shipout\\hbox{Hello  world % a note\n% a comment line\n  again {\\catcode`\\%=12 y % not a comment}}\n\\end\n";

/// What `satex/holds` answers for a build of `built` once the editor holds `new`: asked at once,
/// from the run of `built` while the run of `new` is still to come, and again after it.
fn holds_after(tag: &str, built: &str, new: &str) -> Value {
    let (mut server, uri, _, dir) = open_unsaved(tag, built);
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": new }] }),
    );
    let params = json!({ "file": uri, "built": built, "now": new });
    let id = server.request("satex/holds", params.clone());
    // the run of `new` may publish while the answer is on its way
    let (mut early, mut ran) = (None, false);
    while early.is_none() {
        let msg = server.read();
        if msg.get("id").and_then(Value::as_i64) == Some(id) {
            early = Some(msg["result"].clone());
        } else if msg["method"] == "textDocument/publishDiagnostics"
            && msg["params"]["version"] == 2
            && !provisional(&msg)
        {
            ran = true;
        }
    }
    while !ran && server.published()["params"]["version"] != 2 {}
    let id = server.request("satex/holds", params);
    let (early, late) = (early.unwrap_or_default(), server.response(id)["result"].clone());
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(early, late, "{tag}: the last run and the next one judge alike");
    early
}

/// pdfTeX's PDF of `text` (INITEX), dated alike so two builds of one text are equal bytes.
fn ship(dir: &std::path::Path, text: &str) -> Vec<u8> {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("ship.tex"), text).unwrap();
    let status = std::process::Command::new("pdftex")
        .args(["-ini", "-interaction=nonstopmode", "ship.tex"])
        .current_dir(dir)
        .env("SOURCE_DATE_EPOCH", "1")
        .env("FORCE_SOURCE_DATE", "1")
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "{text}");
    std::fs::read(dir.join("ship.pdf")).unwrap()
}

/// The playground skips a build when `satex/holds` names a plugin: the edit lies where no read of the run
/// tokenized it. Pins that each such edit gives pdfTeX's very PDF, and that edits it refuses (a `%` of category 12, a
/// changed word, a new paragraph, a file read by `\openin`) are refused, two of them changing the PDF, so the
/// comparison bites.
#[test]
fn a_build_is_skipped_only_where_pdftex_gives_the_same_pdf() {
    let skipped = [
        ("note", SHIP.replace("% a note", "% a notebook"), "comment_edit"),
        ("comment-line", SHIP.replace("% a comment line", "% a longer comment line"), "comment_edit"),
        ("skipped-space", SHIP.replace("Hello  world", "Hello   world"), "whitespace_edit"),
        ("indent", SHIP.replace("  again", "    again"), "whitespace_edit"),
    ];
    let built = [
        ("catcode", SHIP.replace("y % not a comment", "y % not a comment!"), true),
        ("word", SHIP.replace("world", "earth"), true),
        ("blank-line", SHIP.replace("Hello  world", "Hello\n\n world"), false),
    ];
    for (tag, new, plugin) in &skipped {
        assert_eq!(holds_after(&format!("holds-{tag}"), SHIP, new), json!(plugin), "{tag}");
    }
    for (tag, new, _) in &built {
        assert_eq!(holds_after(&format!("holds-no-{tag}"), SHIP, new), Value::Null, "{tag}");
    }
    // a file the run opened with `\openin` may be read past the mouth, its comments too: no skip
    let raw = SHIP.replace("\\end", "\\openin1=main.tex \\end");
    assert_eq!(holds_after("holds-no-openin", &raw, &raw.replace("% a note", "% a notebook")), Value::Null);
    if !crate::support::installed() || satex::project::paths::which("pdftex").is_err() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-holds-pdf-{}", std::process::id()));
    let base = ship(&dir.join("base"), SHIP);
    for (tag, new, _) in &skipped {
        assert!(ship(&dir.join(tag), new) == base, "{tag}: the skipped build would show another PDF");
    }
    for (tag, new, differs) in &built {
        assert_eq!(ship(&dir.join(tag), new) != base, *differs, "{tag}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Edits no plugin may take run again: a `%` of category 12, a new blank
/// line, a directive, a name typed into a defined one.
#[test]
fn incremental_edits_that_must_run_again() {
    let cases = [
        ("catcode", INC.replace("y % not a comment", "y % not a comment!")),
        // the run read the line of `\end` to its end: the new lines may be read
        ("tail", format!("{INC}\n\n")),
        ("blank-line", INC.replace("\\greet{world}  x", "\\greet{world}\n\n x")),
        ("directive", INC.replace("% a comment line", "%\\satex@assert{1 < 2}")),
        ("becomes-defined", INC.replace("\\nope\n", "\\nopes\n")),
        ("defined-name", INC.replace("\\nope", "\\greet")),
    ];
    for (tag, new) in cases {
        let (after, reused, fresh) = edit_inc(&format!("inc-no-{tag}"), &new);
        assert!(reused.is_empty(), "{tag}: {reused:?}");
        assert_eq!(after, fresh, "{tag}");
    }
}

/// Letters typed into a name the run met undefined: the results stand,
/// provisional, and the run follows once typing pauses, as a fresh one.
#[test]
fn incremental_typing_an_undefined_name_waits_for_the_pause() {
    let new = INC.replace("\\nope\n", "\\nopex\n");
    let (mut server, uri, _, dir) = open_unsaved("inc-typing", INC);
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": new }] }),
    );
    let mut published = Vec::new();
    while published.is_empty() {
        let p = server.published();
        if p["params"]["version"] == 2 {
            published.push(p["params"]["diagnostics"].clone());
        }
    }
    let id = server.request("satex/caches", json!({ "textDocument": { "uri": uri } }));
    let lines = server.response(id)["result"].clone();
    assert!(lines.as_array().unwrap().iter().any(|l| l == "reused typing 1"), "{lines}");
    while published.len() < 2 {
        let p = server.published();
        if p["params"]["version"] == 2 {
            published.push(p["params"]["diagnostics"].clone());
        }
    }
    server.shutdown();
    let (server, _, fresh, _) = open_unsaved("inc-typing", &new);
    server.shutdown();
    assert_eq!(published[1], fresh["params"]["diagnostics"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `-f main.tex` names the root the editor opens as an absolute URI: one root, one set of checkpoints, so a body
/// edit after an input file's first run resumes past the preamble (the playground passes `-f` and opened the input
/// first: every edit ran the preamble).
#[test]
fn a_root_named_relative_resumes_after_a_body_edit() {
    let dir =
        crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-lsp-root-{}", std::process::id())));
    let main = "\\documentclass{article}\n\\input{part}\n\\begin{document}\nOne.\n\nTwo.\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    std::fs::write(dir.join("part.tex"), "\\def\\x{x}\n").unwrap();
    let mut server = Server::start_with(
        &crate::support::test_cache(),
        &dir,
        &["-vv", "-f", "main.tex", "--set", "limits.seconds=0"],
    );
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    open_file(&mut server, &dir, "part.tex");
    let (uri, _) = open_file(&mut server, &dir, "main.tex");
    let edited = main.replace("Two.", "Two more.");
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": edited }] }),
    );
    server.published();
    let said = server.shutdown();
    // the edit's run: `resuming at` precedes its `resume …, run …` line
    let runs: Vec<&str> = said.lines().filter(|l| l.starts_with("satex: resum")).collect();
    assert!(
        runs.len() >= 2 && runs[runs.len() - 2].starts_with("satex: resuming at"),
        "the edit ran from the start: {runs:?}"
    );
}

#[test]
fn hover_shows_the_redefinition_chain() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-chain-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("chain.tex");
    let source = "\\catcode`\\{=1 \\catcode`\\}=2 \n\\def\\a{1}\n\\def\\a{2}\n\\a\n";
    std::fs::write(&file, source).unwrap();
    let uri = fixture_uri(&file);
    let mut server = Server::start(&dir);
    let init_id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(init_id);
    server.notify("initialized", json!({}));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": source } }),
    );
    server.published();
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 3, "character": 1 } }),
    );
    let hover = server.response(id);
    let text = hover["result"]["contents"]["value"].as_str().unwrap_or_default();
    assert!(
        text.contains("Redefined by: `chain.tex:2` (document, redefined) → `chain.tex:3` (document, in force here)"),
        "{text}"
    );
}

/// A run under way when a newer text comes stops: only the newer text's
/// findings are published, never the stopped run's.
#[test]
fn a_run_stops_for_a_newer_text_and_publishes_only_its_findings() {
    let dir =
        crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-lsp-stop-{}", std::process::id())));
    let body = |tail: &str| {
        format!("\\documentclass{{article}}\n\\newcount\\n\n\\begin{{document}}\n{tail}\n\\end{{document}}\n")
    };
    let slow = body("\\loop\\advance\\n1 \\ifnum\\n<3000000 \\repeat\n\\undefinedfirst");
    std::fs::write(dir.join("main.tex"), &slow).unwrap();
    let mut server = Server::start_with(&crate::support::test_cache(), &dir, &["--set", "limits.seconds=0"]);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    let uri = fixture_uri(&dir.join("main.tex"));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": slow } }),
    );
    // the run is under way
    server.notification("satex/status");
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": body("\\undefinedsecond") }] }),
    );
    let published = server.published();
    let said = published["params"].to_string();
    assert_eq!(published["params"]["version"], 2, "{said}");
    assert!(said.contains("undefinedsecond") && !said.contains("undefinedfirst"), "{said}");
    server.shutdown();
}

/// Slides: two frames, the second labelled; overlays absolute, nested, incremental and trailing.
const SLIDES: &str = "\\documentclass{beamer}\n\\usetheme{default}\n\\begin{document}\n\\begin{frame}{Steps}\n  \\only<2>{Two.}\n  \\uncover<3>{Three.}\n  \\only<2-3>{Outer \\uncover<3>{inner}}\n  \\alt<2>{Alt}{Main}\n  \\only{Trail}<1>\n\\end{frame}\n\\begin{frame}[t,label=inc]{Inc}\n  \\begin{itemize}\n    \\item<+-> Ant\n    \\item<+-> Bee\n  \\end{itemize}\n\\end{frame}\n\\begin{frame}[t]{Opt}\n  Body\n\\end{frame}\n\\end{document}\n";

fn hover_at(server: &mut Server, uri: &str, text: &str, line: usize, needle: &str, off: usize) -> String {
    hover_md(&at(server, uri, "textDocument/hover", line as u32, col(text, line, needle, off)))
}

/// The hover of `\only`, `\uncover`, `\onslide`, `\visible` and `\alt` shows the overlay
/// specification `<…>` and the bodies.
#[test]
fn beamer_signatures_show_the_overlay_and_bodies() {
    // the usage lines come from beamer's manual: an installation without documentation has none
    let dist = std::process::Command::new("kpsewhich").args(["-var-value", "TEXMFDIST"]).output();
    let manual = dist.ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    if !manual.is_some_and(|d| std::path::Path::new(&d).join("doc/latex/beamer").is_dir()) {
        return;
    }
    let (mut server, uri, dir) = open_set("bmrsig", SLIDES, &[]);
    for (line, cmd) in [(4, "\\only"), (5, "\\uncover"), (7, "\\alt")] {
        let h = hover_at(&mut server, &uri, SLIDES, line, cmd, 2);
        assert!(h.contains(&format!("{cmd}<")) && h.contains(">{"), "{cmd}: {h}");
    }
    let alt = hover_at(&mut server, &uri, SLIDES, 7, "\\alt", 2);
    assert!(alt.matches('{').count() >= 2, "{alt}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// An overlay's hover lists the slides its material shows on, from the pages the run shipped:
/// absolute, covered (`\uncover`), nested, trailing and incremental (`<+->`) specifications.
#[test]
fn overlay_hover_lists_the_slides_material_shows_on() {
    let (mut server, uri, dir) = open_set("bmrovl", SLIDES, &[]);
    let h = |s: &mut Server, line, needle, off| hover_at(s, &uri, SLIDES, line, needle, off);
    assert!(h(&mut server, 4, "<2>", 1).contains("slide 2 of 3"), "{}", h(&mut server, 4, "<2>", 1));
    assert!(h(&mut server, 5, "<3>", 1).contains("slide 3 of 3"), "{}", h(&mut server, 5, "<3>", 1));
    assert!(h(&mut server, 6, "<2-3>", 1).contains("slides 2, 3 of 3"), "{}", h(&mut server, 6, "<2-3>", 1));
    assert!(h(&mut server, 6, "<3>", 1).contains("slide 3 of 3"), "{}", h(&mut server, 6, "<3>", 1));
    assert!(h(&mut server, 8, "<1>", 1).contains("slide 1 of 3"), "{}", h(&mut server, 8, "<1>", 1));
    assert!(h(&mut server, 12, "<+->", 1).contains("slides 1, 2 of 2"), "{}", h(&mut server, 12, "<+->", 1));
    assert!(h(&mut server, 13, "<+->", 1).contains("slide 2 of 2"), "{}", h(&mut server, 13, "<+->", 1));
    // the steps of the frame, not of another
    let steps = labels(&complete(&mut server, &uri, 4, col(SLIDES, 4, "<2>", 1))).join(" ");
    assert_eq!(steps, "1 1- 2 2- 3 3-");
    let steps = labels(&complete(&mut server, &uri, 12, col(SLIDES, 12, "<+->", 1))).join(" ");
    assert_eq!(steps, "1 1- 2 2-");
    // `<` that is no overlay: math
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The text's own look is no proof of a call: a heading in a skipped arm or a listing, an image there, and a
/// length the run set as words are text. Pins "Move section down" swapping with a `\section` inside `\iffalse`, the
/// image dialog on a figure in a listing, and the unit converter on "(5in)".
#[test]
fn widgets_open_only_on_what_ran() {
    let text = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\section{One}\n(5in) wide.\n\\iffalse\n\\section{Off}\n\\includegraphics{example-image-a}\n\\fi\n\\section{Two}\n\\includegraphics{example-image-a}\n\\hspace{3cm}\n\\begin{verbatim}\n\\section{Verb}\n\\includegraphics{example-image-a}\n\\end{verbatim}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("widgetsran", text, &[]);
    let line = |what: &str, from: usize| from + text.lines().skip(from).position(|l| l.contains(what)).expect("a line");
    let (two, shown) = (line("{Two}", 0), line("\\includegraphics", line("{Two}", 0)));
    let acts = |server: &mut _, l: usize| at(server, &uri, "textDocument/codeAction", l as u32, 2).to_string();
    let first = at(&mut server, &uri, "textDocument/codeAction", 3, 2);
    let down = (first.as_array().unwrap().iter()).find(|a| a["title"] == "Move section down").expect("a move").clone();
    let out = applied(text, &uri, &down["edit"], &[]);
    assert!(out.find("{Two}") < out.find("{One}") && out.find("{One}") < out.find("{Off}"), "{out}");
    assert!(!acts(&mut server, line("{Off}", 0)).contains("Move section"), "a skipped heading");
    assert!(!acts(&mut server, line("{Verb}", 0)).contains("Move section"), "a listed heading");
    assert!(acts(&mut server, two).contains("Move section up"));
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses = server.response(id)["result"].clone();
    let figures: Vec<u64> = (lenses.as_array().unwrap().iter())
        .filter_map(|l| l["range"]["start"]["line"].as_u64())
        .filter(|l| text.lines().nth(*l as usize).is_some_and(|t| t.contains("includegraphics")))
        .collect();
    assert_eq!(figures, [shown as u64], "{lenses}");
    let converter = |server: &mut _, l: usize, c: u32| {
        at(server, &uri, "satex/view", l as u32, c).to_string().contains("\"converter\"")
    };
    assert!(converter(&mut server, line("hspace", 0), 10), "a length the run read");
    assert!(!converter(&mut server, 4, 3), "a length in words");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// "Compile only this frame": a lens per frame; the setup adds `\includeonlyframes` before
/// `\begin{document}`, and a label to a frame without one; a labelled frame keeps its own.
#[test]
fn compile_only_this_frame() {
    let (mut server, uri, dir) = open_set("bmrframe", SLIDES, &[]);
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses = server.response(id)["result"].clone();
    let frames: Vec<u64> = (lenses.as_array().unwrap().iter())
        .filter(|l| l["command"]["title"] == "Compile only this frame")
        .map(|l| l["range"]["start"]["line"].as_u64().unwrap())
        .collect();
    assert_eq!(frames, [3, 10, 16], "{lenses}");
    let views = at(&mut server, &uri, "satex/view", 4, 3);
    let view = views.as_array().unwrap().iter().find(|v| v["plugin"] == "frame").expect("frame view").clone();
    // the lens opens this view: one title for both, so a menu lists it once
    assert_eq!(view["title"], "Compile only this frame", "{view}");
    assert_eq!(view["compile"]["label"], "frame1", "{view}");
    let out = applied(SLIDES, &uri, &view["compile"]["edit"], &[]);
    assert!(out.contains("\\includeonlyframes{frame1}\n\\begin{document}"), "{out}");
    assert!(out.contains("\\begin{frame}[label=frame1]{Steps}"), "{out}");
    let actions = at(&mut server, &uri, "textDocument/codeAction", 12, 5);
    let act = (actions.as_array().unwrap().iter())
        .find(|a| a["title"].as_str().is_some_and(|t| t.starts_with("Add \\includeonlyframes")))
        .unwrap_or_else(|| panic!("{actions}"))
        .clone();
    let out = applied(SLIDES, &uri, &act["edit"], &[]);
    assert!(out.contains("\\includeonlyframes{inc}\n\\begin{document}"), "{out}");
    assert!(out.contains("\\begin{frame}[t,label=inc]{Inc}"), "{out}");
    // options without a label: one is added to them
    let actions = at(&mut server, &uri, "textDocument/codeAction", 17, 3);
    let act = (actions.as_array().unwrap().iter())
        .find(|a| a["title"].as_str().is_some_and(|t| t.starts_with("Add \\includeonlyframes")))
        .unwrap_or_else(|| panic!("{actions}"))
        .clone();
    let out = applied(SLIDES, &uri, &act["edit"], &[]);
    assert!(
        out.contains("\\begin{frame}[t,label=frame3]{Opt}") && out.contains("\\includeonlyframes{frame3}"),
        "{out}"
    );
    // outside any frame: nothing
    let preamble = at(&mut server, &uri, "textDocument/codeAction", 1, 2);
    assert!(!preamble.to_string().contains("Compile only"), "{preamble}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Switched off, neither plugin answers; in an article no frame lens appears.
#[test]
fn overlay_and_frame_plugins_switch_off() {
    let sets = ["type_plugins.overlay.enabled=false", "type_plugins.frame.enabled=false"];
    let (mut server, uri, dir) = open_set("bmroff", SLIDES, &sets);
    let h = hover_at(&mut server, &uri, SLIDES, 4, "<2>", 1);
    assert!(!h.contains("Overlay"), "{h}");
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses = server.response(id)["result"].to_string();
    assert!(!lenses.contains("Compile only"), "{lenses}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    let article = "\\documentclass{article}\n\\begin{document}\nA $a<b$ \\begin{itemize}\\item x\\end{itemize}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("bmrart", article, &[]);
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses = server.response(id)["result"].to_string();
    assert!(!lenses.contains("Compile only"), "{lenses}");
    let h = hover_md(&at(&mut server, &uri, "textDocument/hover", 2, 5));
    assert!(!h.contains("Overlay"), "{h}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A code language completes where listings reads one (`language=`, dialects written `[LaTeX]TeX`, a language
/// the document defines) and where minted reads one (Pygments' lexers, or the seed without Pygments). Hover says where
/// it is defined, and listings' unknown name is a finding.
#[test]
fn code_languages_complete_hover_and_lint() {
    // minted 3 (`latexminted`): minted 2 runs `pygmentize`, which needs `-shell-escape`.
    if !crate::support::installed_file_has("minted.sty", "latexminted") {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{listings}\n\\usepackage{minted}\n\\lstdefinelanguage{MyLang}{morekeywords={foo}}\n\\lstset{language=Python}\n\\begin{document}\n\\begin{lstlisting}[language=]\nx\n\\end{lstlisting}\n\\begin{lstlisting}[language=Nope]\nx\n\\end{lstlisting}\n\\mintinline{}{x}\n\\end{document}\n";
    let (mut server, uri, published, dir) = open_loaded("codelang", text);
    let line = |n: usize| text.lines().nth(n).unwrap();
    let after = |n: usize, s: &str| u32::try_from(line(n).find(s).unwrap() + s.len()).unwrap();
    let listings = complete(&mut server, &uri, 6, after(6, "language="));
    for name in ["Python", "[LaTeX]TeX", "MyLang", "C"] {
        assert!(labels(&listings).contains(&name), "{name}: {:?}", labels(&listings));
    }
    // the document's languages first, each with where it is defined
    assert!(labels(&listings)[..3].contains(&"Python"), "{:?}", labels(&listings));
    let python = listings.iter().find(|i| i["label"] == "Python").unwrap();
    assert!(python["detail"].as_str().is_some_and(|d| d.ends_with(".sty")), "{python}");
    let minted = complete(&mut server, &uri, 12, after(12, "\\mintinline{"));
    assert!(labels(&minted).contains(&"python"), "{:?}", labels(&minted));
    assert!(!labels(&minted).contains(&"[LaTeX]TeX"), "{:?}", labels(&minted));
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 4, "character": after(4, "language=P") } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(hover.contains("Code language `Python`") && hover.contains("Defined in lstlang"), "{hover}");
    let diagnostics = published["params"]["diagnostics"].as_array().cloned().unwrap_or_default();
    let unknown: Vec<&Value> = diagnostics.iter().filter(|d| d["data"]["rule"] == "unknown-code-language").collect();
    assert_eq!(unknown.len(), 1, "{diagnostics:?}");
    assert_eq!(unknown[0]["range"]["start"], json!({ "line": 9, "character": after(9, "language=") }), "{unknown:?}");
    assert_eq!(unknown[0]["severity"], 2, "a warning: {unknown:?}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// In a listing's body only its `literate=` sequences complete, each with what it becomes; inside
/// `escapeinside` and `mathescape` escapes TeX runs, so a `\ref` completes its labels there only.
#[test]
fn a_listing_completes_literate_outside_and_latex_inside_its_escapes() {
    let text = "\\documentclass{article}\n\\usepackage{listings}\n\\lstset{literate={:yields:}{{$\\Rightarrow$}}1 {->}{{$\\to$}}2, escapeinside={(*}{*)}, mathescape}\n\\begin{document}\n\\section{A}\\label{sec:a}\n\\begin{lstlisting}\nx :y\ny (*\\ref{sec:a}*) \\ref{sec:a}\nz = $\\ref{sec:a}$\n\\end{lstlisting}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("listing", text);
    let line = |n: usize| text.lines().nth(n).unwrap();
    let after =
        |n: usize, s: &str, k: usize| u32::try_from(line(n).match_indices(s).nth(k).unwrap().0 + s.len()).unwrap();
    let literate = complete(&mut server, &uri, 6, after(6, ":y", 0));
    assert_eq!(labels(&literate), [":yields:"], "{literate:?}");
    assert!(literate[0]["detail"].as_str().is_some_and(|d| d.contains("\\Rightarrow")), "{literate:?}");
    let escaped = complete(&mut server, &uri, 7, after(7, "\\ref{", 0));
    assert!(labels(&escaped).contains(&"sec:a"), "{:?}", labels(&escaped));
    let outside = complete(&mut server, &uri, 7, after(7, "\\ref{", 1));
    assert!(!labels(&outside).contains(&"sec:a"), "{:?}", labels(&outside));
    let math = complete(&mut server, &uri, 8, after(8, "\\ref{", 0));
    assert!(labels(&math).contains(&"sec:a"), "{:?}", labels(&math));
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn every_plugin_has_integration_support() {
    use satex::lsp::{INTEGRATIONS, plugin_features, works_in};
    let known =
        ["hover", "complete", "actions", "colors", "inlay", "lens", "view", "dialog", "manage", "reuse", "build"];
    let plugins = plugin_features();
    assert!(plugins.len() > 10);
    for (name, features) in plugins {
        assert!(
            features.iter().all(|f| known.contains(f)),
            "{name}: a feature no integration table knows: {features:?}"
        );
        let w = works_in(features);
        assert_eq!(
            w.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
            INTEGRATIONS.iter().map(|i| i.0).collect::<Vec<_>>(),
            "{name}"
        );
        let editor = features.iter().any(|f| !["reuse", "build"].contains(f));
        assert_eq!(w.iter().all(|(_, l)| *l == "-"), !editor, "{name}");
        assert!(w.iter().all(|(k, l)| *k != "playground" || *l != "none"), "{name}");
    }
    assert_eq!(works_in(&["hover"]).iter().find(|(k, _)| *k == "intellij").unwrap().1, "full");
    assert_eq!(works_in(&["view"]).iter().find(|(k, _)| *k == "intellij").unwrap().1, "partial");
}

/// Each `publishDiagnostics` of a run of `uri` until the one of `version` and a while without another, as
/// `(rule, message, source)` per finding. The early set of a first open ([`Server::published`]) is passed over.
fn publishes(server: &mut Server, uri: &str, version: i64) -> Vec<Vec<(String, String, String)>> {
    const QUIET: Duration = Duration::from_secs(2);
    let mut sequence = Vec::new();
    // a run says so (`satex/runInfo`) right before its findings; one answered from the kept run does not
    let (mut ran, mut reached) = (false, false);
    // what idle work says in between (`satex/status`) goes on for minutes and is no finding
    let mut since = std::time::Instant::now();
    loop {
        let quiet = if ran { QUIET } else { crate::support::under_load(QUIET) };
        let wait = if reached { quiet.saturating_sub(since.elapsed()) } else { SILENCE };
        let msg = match server.messages.recv_timeout(wait) {
            Ok(Some(msg)) => msg,
            Err(mpsc::RecvTimeoutError::Timeout) if reached => return sequence,
            other => panic!("the server ended or went silent: {other:?}"),
        };
        ran |= msg["method"] == "satex/runInfo" && msg["params"]["version"] == version;
        if msg["method"] != "textDocument/publishDiagnostics" || msg["params"]["uri"] != uri || provisional(&msg) {
            continue;
        }
        since = std::time::Instant::now();
        reached |= msg["params"]["version"] == version;
        let text = |d: &Value, k: &str| d[k].as_str().unwrap_or_default().to_string();
        let findings = msg["params"]["diagnostics"].as_array().unwrap();
        let rule = |d: &Value| d["data"]["rule"].as_str().unwrap_or_default().to_string();
        sequence.push(findings.iter().map(|d| (rule(d), text(d, "message"), text(d, "source"))).collect());
    }
}

/// A finding of `sequence` that leaves a publish and comes back in a later one, if any.
fn returning(sequence: &[Vec<(String, String, String)>]) -> Option<String> {
    let has = |set: &[(String, String, String)], f: &(String, String, String)| {
        set.iter().any(|g| (&g.0, &g.1) == (&f.0, &f.1))
    };
    sequence.iter().enumerate().find_map(|(i, set)| {
        set.iter().find_map(|f| {
            let gone = sequence[i + 1..].iter().position(|later| !has(later, f))? + i + 1;
            sequence[gone + 1..].iter().any(|later| has(later, f)).then(|| f.1.clone())
        })
    })
}

/// The build runs like latexmk: `\ref{later}` is undefined on pass 1 and fine on pass 2, and the editor hears
/// only the settled pass. Bug pinned: a finding flickering across passes in the publishes.
#[test]
fn a_multi_pass_document_never_drops_a_finding_it_publishes_again() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\tableofcontents\n\\section{One}\nSee \\S~\\ref{later} and \\ref{never}.\n\\section{Two}\\label{later}\n";
    let end = "\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-passes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), format!("{text}{end}")).unwrap();
    let mut server = serve(&dir, true);
    let uri = fixture_uri(&dir.join("main.tex"));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": format!("{text}{end}") } }),
    );
    let mut sequence = publishes(&mut server, &uri, 1);
    assert_eq!(sequence.len(), 1, "one analysis, one publish: {sequence:?}");
    let messages = || sequence[0].iter().map(|f| f.1.as_str());
    assert!(messages().clone().any(|m| m.contains("`never`")), "{sequence:?}");
    assert!(!messages().clone().any(|m| m.contains("{later}")), "a forward reference of pass 1: {sequence:?}");
    // Before the end, so the positions stay: only the rerun can move a finding.
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": format!("{text}More words.\n{end}") }] }),
    );
    sequence.extend(publishes(&mut server, &uri, 2));
    assert_eq!(returning(&sequence), None, "{sequence:?}");
    assert!(sequence.iter().all(|set| set.iter().any(|f| f.1.contains("`never`"))), "{sequence:?}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

/// A build's unfinished run already knows what no later pass changes, so that comes early on its own channel.
/// `publishDiagnostics` stays complete and a run's end follows its findings. Bug pinned: the status overtook the
/// findings, so the old set came back before the new one.
#[test]
fn settled_findings_come_early_and_the_end_comes_after_the_findings() {
    let text = "\\documentclass{article}\n\\begin{document}\n% TODO note\n\\tableofcontents\n\\section{One}\n\\ref{never}\n\\end{document}\n";
    let (mut server, uri, _, dir) =
        open_loaded("settled", "\\documentclass{article}\n\\begin{document}\n\\end{document}\n");
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": text }] }),
    );
    let mut early: Option<Value> = None;
    let published = loop {
        let msg = server.read();
        if msg["method"] == "satex/settled" && msg["params"]["uri"] == uri.as_str() {
            let actions = msg["params"]["actions"].as_array().expect("what each finding can be answered with");
            for d in msg["params"]["diagnostics"].as_array().unwrap() {
                let ignores = |a: &&Value| a["data"]["ignore"] == true && a["diagnostics"][0]["code"] == d["code"];
                assert!(actions.iter().any(|a| ignores(&a)), "no way to ignore {d} before the run's end");
            }
            early = Some(msg["params"]["diagnostics"].clone());
        } else if msg["method"] == "textDocument/publishDiagnostics" && msg["params"]["version"] == 2 {
            break msg["params"]["diagnostics"].clone();
        } else if msg["method"] == "satex/status" && msg["params"]["text"].as_str().is_none_or(str::is_empty) {
            assert!(early.is_none(), "the run's end before its findings: {msg}");
        }
    };
    let early = early.expect("a second pass follows the first");
    assert!(early.to_string().contains("TODO") && !early.to_string().contains("`never`"), "{early}");
    let of = |needle: &str| {
        published.as_array().unwrap().iter().find(|d| d["message"].to_string().contains(needle)).cloned()
    };
    assert_eq!(of("TODO").expect("the marker")["data"]["settled"], true, "{published}");
    assert!(of("`never`").expect("the reference")["data"].get("settled").is_none(), "{published}");
    let _ = server.notification("satex/status");
    server.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

/// With `lsp.provisional`, each run another follows sends all its findings on the settled channel (`run`), the
/// ones a later run may change (a `\ref` to a label not yet read) marked provisional. `publishDiagnostics` then
/// brings the last run's set. Bug pinned: a 700-page document showed nothing for the minutes of four runs.
#[test]
fn a_build_publishes_each_run_provisionally_then_the_final_set() {
    let text = "\\documentclass{article}\n\\begin{document}\n% TODO note\n\\tableofcontents\n\\section{One}\nSee \\ref{later} and \\ref{never}.\n\\section{Two}\\label{later}\n\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-provisional-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let uri = fixture_uri(&dir.join("main.tex"));
    let run = |provisional: bool| {
        let set = ["--set", "limits.seconds=0", "--set", "lsp.provisional_after_ms=0", "--set"];
        let on = format!("lsp.provisional={provisional}");
        let mut server = Server::start_with(&crate::support::test_cache(), &dir, &[&set[..], &[on.as_str()]].concat());
        let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
        server.response(id);
        server.notify("initialized", json!({}));
        server.notify(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
        );
        let mut runs = Vec::new();
        let last = loop {
            let msg = server.read();
            // a slow machine's run also sends what it found so far (`stream`): `partial`
            let whole = msg["params"]["run"].is_u64() && msg["params"]["partial"].is_null();
            if msg["method"] == "satex/settled" && msg["params"]["uri"] == uri.as_str() && whole {
                runs.push(msg["params"].clone());
            } else if msg["method"] == "textDocument/publishDiagnostics"
                && msg["params"]["uri"] == uri.as_str()
                && msg["params"]["diagnostics"].as_array().unwrap().iter().all(|d| d["data"]["provisional"].is_null())
            {
                break msg["params"]["diagnostics"].clone();
            }
        };
        server.shutdown();
        (runs, last)
    };
    let (runs, last) = run(true);
    let (none, before) = run(false);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(none.is_empty(), "provisional off sends none: {none:?}");
    assert_eq!(last, before, "the final set is the one a single publish sent");
    let first = runs.first().unwrap_or_else(|| panic!("a second run follows the first: {last}"));
    assert_eq!(first["run"], 1, "{first}");
    let find = |set: &Value, needle: &str| {
        set.as_array().unwrap().iter().find(|d| d["message"].to_string().contains(needle)).cloned()
    };
    let diagnostics = &first["diagnostics"];
    let marker = find(diagnostics, "TODO").unwrap_or_else(|| panic!("{diagnostics}"));
    assert!(marker["data"]["provisional"].is_null() && marker["data"]["settled"] == true, "{marker}");
    let reference = find(diagnostics, "`never`").unwrap_or_else(|| panic!("{diagnostics}"));
    assert_eq!(reference["data"]["provisional"], true, "{reference}");
    for d in diagnostics.as_array().unwrap() {
        assert!(d["data"]["settled"] == true || d["data"]["provisional"] == true, "neither settled nor marked: {d}");
    }
}

/// While a run goes on, the server sends the findings of the lines read so far on the settled channel (`stream`,
/// `partial` and `run`), each marked provisional. A diagnostics-only client gets the first such set too, and the
/// run's own publish replaces them. Bug pinned: a 700-page document showed nothing for minutes, though its first
/// page's error was known after a second.
#[test]
fn a_run_sends_the_findings_of_the_lines_it_read_while_it_goes_on() {
    let text = "\\documentclass{article}\n\\begin{document}\nOne \\undefinedone.\n\nTwo.\n\nThree \\undefinedtwo.\n\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-stream-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let uri = fixture_uri(&dir.join("main.tex"));
    let run = |stream: bool| {
        let on = format!("stream.enabled={stream}");
        let set = ["--set", "stream.after_ms=0", "--set", "stream.every_ms=0", "--set", "stream.share_percent=100"];
        let mut server =
            Server::start_with(&crate::support::test_cache(), &dir, &[&set[..], &["--set", on.as_str()]].concat());
        let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
        server.response(id);
        server.notify("initialized", json!({}));
        server.notify(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
        );
        let (mut partial, mut early) = (Vec::new(), 0);
        let last = loop {
            let msg = server.read();
            let own = msg["params"]["uri"] == uri.as_str();
            if msg["method"] == "satex/settled" && own && msg["params"]["partial"] == true {
                partial.push(msg["params"].clone());
            } else if msg["method"] == "textDocument/publishDiagnostics" && own && provisional(&msg) {
                early += 1;
            } else if msg["method"] == "textDocument/publishDiagnostics" && own {
                break msg["params"]["diagnostics"].clone();
            }
        };
        server.shutdown();
        (partial, early, last)
    };
    let (partial, early, last) = run(true);
    let (none, _, before) = run(false);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(none.is_empty(), "stream off sends none: {none:?}");
    assert_eq!(last, before, "the final set is the one a server sends that streams nothing");
    let has = |set: &Value, name: &str| set.as_array().unwrap().iter().any(|d| d["message"].to_string().contains(name));
    assert!(has(&last, "undefinedone") && has(&last, "undefinedtwo"), "{last}");
    let first = (partial.iter().find(|p| has(&p["diagnostics"], "undefinedone")))
        .unwrap_or_else(|| panic!("a partial set with the first error: {partial:?}"));
    assert!(first["run"].is_u64(), "{first}");
    assert!(!has(&first["diagnostics"], "undefinedtwo"), "its line was not read yet: {first}");
    assert!(early > 0, "a client that reads only diagnostics gets the first partial set");
    for d in partial.iter().flat_map(|p| p["diagnostics"].as_array().unwrap()) {
        assert_eq!(d["data"]["provisional"], true, "a finding of a run going on is marked: {d}");
    }
}

/// An error on a line just edited shows as soon as the run read the line, not after `stream.after_ms`, and the run's end
/// keeps it. An edit that errs nowhere gets no such set. A finding of a rule that such a set does not ask (only those
/// of errors) stands in it. Bugs pinned: `\\usepack` typed in a thesis was marked seconds later; then each key of such a
/// name waited for every rule on the text before it.
#[test]
fn an_error_on_an_edited_line_shows_before_the_run_ends() {
    let text = "\\documentclass{article}\n\\newcommand{\\idle}{x}\n\\begin{document}\nOne.\n\nTwo.\n\nThree.\n\nFour.\n\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-stream-edited-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let uri = fixture_uri(&dir.join("main.tex"));
    // no set comes for its time alone
    let set = ["--set", "stream.after_ms=600000", "--set", "lsp.provisional=false"];
    let mut server = Server::start_with(&crate::support::test_cache(), &dir, &set);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
    );
    let has = |set: &Value| set.as_array().unwrap().iter().any(|d| d["message"].to_string().contains("usepack"));
    let ended = |server: &mut Server, version: i64| {
        let mut partial = Vec::new();
        loop {
            let msg = server.read();
            let own = msg["params"]["uri"] == uri.as_str() && msg["params"]["version"] == version;
            if msg["method"] == "satex/settled" && own && msg["params"]["partial"] == true {
                partial.push(msg["params"]["diagnostics"].clone());
            } else if msg["method"] == "textDocument/publishDiagnostics" && own && !provisional(&msg) {
                return (partial, msg["params"]["diagnostics"].clone());
            }
        }
    };
    ended(&mut server, 1);
    let edit = |server: &mut Server, version: i64, text: String| {
        server.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text }] }),
        );
        ended(server, version)
    };
    let (partial, last) = edit(&mut server, 2, text.replace("Two.", "Two \\usepack."));
    let (calm, _) = edit(&mut server, 3, text.replace("Two.", "Two more."));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(partial.first().is_some_and(has) && has(&last), "{partial:?} then {last}");
    let idle = |set: &Value| set.as_array().unwrap().iter().any(|d| d["data"]["rule"] == "unused-definition");
    assert!(idle(&last) && partial.first().is_some_and(idle), "{partial:?} then {last}");
    assert!(calm.is_empty(), "{calm:?}");
}

/// On lines a running run has not reached, the last run's findings stand, marked provisional. On lines it read,
/// its own replace the old ones. Bug pinned: the first cut sent only the prefix's findings, so an edit at the top of
/// a long document dropped every finding below until the run reached it.
#[test]
fn findings_of_lines_not_read_yet_stand_while_the_run_goes_on() {
    let text = "\\documentclass{article}\n\\begin{document}\nOne \\undefinedone.\n\nTwo.\n\nThree.\n\nFour.\n\nFive \\undefinedtwo.\n\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-stream-kept-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let uri = fixture_uri(&dir.join("main.tex"));
    let set = ["--set", "stream.after_ms=0", "--set", "stream.every_ms=0", "--set", "stream.share_percent=100"];
    let mut server = Server::start_with(&crate::support::test_cache(), &dir, &set);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
    );
    let has = |set: &Value, name: &str| set.as_array().unwrap().iter().any(|d| d["message"].to_string().contains(name));
    let ended = |server: &mut Server, version: i64| {
        let mut partial = Vec::new();
        loop {
            let msg = server.read();
            let own = msg["params"]["uri"] == uri.as_str() && msg["params"]["version"] == version;
            if msg["method"] == "satex/settled" && own && msg["params"]["partial"] == true {
                partial.push(msg["params"]["diagnostics"].clone());
            } else if msg["method"] == "textDocument/publishDiagnostics" && own && !provisional(&msg) {
                return (partial, msg["params"]["diagnostics"].clone());
            }
        }
    };
    let (_, first) = ended(&mut server, 1);
    assert!(has(&first, "undefinedone") && has(&first, "undefinedtwo"), "{first}");
    let fixed = text.replace("\\undefinedone", "fine");
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": fixed }] }),
    );
    let (partial, last) = ended(&mut server, 2);
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!has(&last, "undefinedone") && has(&last, "undefinedtwo"), "{last}");
    assert!(!partial.is_empty(), "the rerun sends what it found so far");
    for set in &partial {
        assert!(has(set, "undefinedtwo"), "the last line's finding stands until the run reads it: {set}");
    }
    let read = partial.last().unwrap();
    assert!(!has(read, "undefinedone"), "once the fixed line was read, its old finding is gone: {read}");
}

/// A build's second run keeps what the first found further down until it reads those lines, and what only the
/// whole document decides (a name never used) until its end. The list only grows more certain. Bug pinned: on a
/// 2000-page document run 2's first set dropped the list from 8 findings to the preamble's 2.
#[test]
fn a_later_run_of_the_build_keeps_the_earlier_run_s_findings_on_unread_lines() {
    let text = "\\documentclass{article}\n\\newcommand\\unusedhere{x}\n\\begin{document}\n\\tableofcontents\n\\section{One}\\label{one}\nOne.\n\nTwo.\n\nThree \\undefinedlast.\n\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-stream-runs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let uri = fixture_uri(&dir.join("main.tex"));
    let set = ["--set", "stream.after_ms=0", "--set", "stream.every_ms=0", "--set", "stream.share_percent=100"];
    let all = [&set[..], &["--set", "lsp.provisional_after_ms=0"]].concat();
    let mut server = Server::start_with(&crate::support::test_cache(), &dir, &all);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
    );
    let mut second = Vec::new();
    loop {
        let msg = server.read();
        let own = msg["params"]["uri"] == uri.as_str();
        if msg["method"] == "satex/settled" && own && msg["params"]["partial"] == true && msg["params"]["run"] == 2 {
            second.push(msg["params"]["diagnostics"].clone());
        } else if msg["method"] == "textDocument/publishDiagnostics" && own && !provisional(&msg) {
            break;
        }
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!second.is_empty(), "the table of contents asks for a second run, which sends what it found so far");
    for set in &second {
        let has = |name: &str| set.as_array().unwrap().iter().any(|d| d["message"].to_string().contains(name));
        assert!(has("undefinedlast"), "run 1 found it, run 2 has not read its line yet or found it again: {set}");
        assert!(has("unusedhere"), "only the run's end says whether the name is used: run 1's word stands: {set}");
    }
}

/// A finding of a running run can still fall: the first run has no `.aux`, so a name the `.aux` defines is
/// undefined in it. Such sets are provisional, the build's end replaces them, and the log names each finding the end
/// took back. Guards the one way a streamed finding can be wrong.
#[test]
fn a_finding_sent_while_the_run_went_on_and_taken_back_is_named() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\makeatletter\n\\ifcsname r@two\\endcsname\\else\\onlyinthefirstrun\\fi\n\nText.\n\n\\section{Two}\\label{two}\n\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-stream-back-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let uri = fixture_uri(&dir.join("main.tex"));
    let set = ["--set", "stream.after_ms=0", "--set", "stream.every_ms=0", "--set", "stream.share_percent=100"];
    let mut server = Server::start_with(&crate::support::test_cache(), &dir, &set);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
    );
    let has =
        |set: &Value| set.as_array().unwrap().iter().any(|d| d["message"].to_string().contains("onlyinthefirstrun"));
    let mut partial = Vec::new();
    let last = loop {
        let msg = server.read();
        let own = msg["params"]["uri"] == uri.as_str();
        if msg["method"] == "satex/settled" && own && msg["params"]["partial"] == true {
            partial.push(msg["params"].clone());
        } else if msg["method"] == "textDocument/publishDiagnostics" && own && !provisional(&msg) {
            break msg["params"]["diagnostics"].clone();
        }
    };
    let said = server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
    let first = partial.iter().find(|p| has(&p["diagnostics"])).unwrap_or_else(|| panic!("run 1 says it: {partial:?}"));
    assert_eq!(first["run"], 1, "{first}");
    assert!(!has(&last), "the build's end has the label: {last}");
    let back = said.lines().find(|l| l.contains("took back")).unwrap_or_else(|| panic!("named in the log: {said}"));
    assert!(back.contains("main.tex:4 undefined-control-sequence"), "{back}");
}

/// LaTeX finds the `.aux` and `.toc` of the last build beside the document, so a second session needs
/// one run, not the several a first build takes to settle them. What it says is what a session that builds from
/// nothing says, also after an edit that moves a label: the kept files are a start, never an answer.
#[test]
fn a_second_session_builds_on_from_the_files_the_last_one_left() {
    if !crate::support::installed() {
        return;
    }
    let text = |label: &str| {
        format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n\\tableofcontents\nSee~\\ref{{{label}}}.\n\\section{{Two}}\\label{{two}}\n\\end{{document}}\n"
        )
    };
    let dir = crate::support::tmp_root().join(format!("satex-lsp-left-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("fresh")).unwrap();
    let session = |dir: &std::path::Path, text: &str| {
        std::fs::write(dir.join("main.tex"), text).unwrap();
        let uri = fixture_uri(&dir.join("main.tex"));
        let mut server = Server::start_with(&crate::support::test_cache(), dir, &["-v", "--set", "limits.seconds=0"]);
        let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
        server.response(id);
        server.notify("initialized", json!({}));
        server.notify(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
        );
        let found = server.published()["params"]["diagnostics"].clone();
        let said = server.shutdown();
        (found, said.contains("build run 2"))
    };
    let (first, again) = session(&dir, &text("two"));
    assert!(again, "a build from nothing runs again to settle its files");
    assert_eq!(session(&dir, &text("two")), (first, false), "the files left stand: one run, the same findings");
    let moved = text("three");
    // another path is another document: no build of it was left
    let fresh = session(&dir.join("fresh"), &moved).0;
    assert_eq!(session(&dir, &moved).0, fresh, "files of another text change no finding");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A page that ships what a session kept opens as if the reader had been there before. The next session
/// answers an unchanged document without a step, and an edit runs from the state before it. Both say what a session
/// from nothing says. States of another text, of other settings or of a damaged file are a start at most, never an
/// answer: the preamble's edit runs whole. Bug pinned: an empty document ran at each start for the names to offer
/// before the first run's, also where that run took no step.
#[test]
fn a_session_goes_on_from_the_states_the_last_one_kept() {
    if !crate::support::installed() {
        return;
    }
    const FILLER: usize = 40;
    let text = |class: &str, label: &str| {
        let body = "Some words of a paragraph.\n\n".repeat(FILLER);
        format!(
            "\\documentclass{{{class}}}\n\\begin{{document}}\n\\section{{One}}\\label{{one}}\n{body}See~\\ref{{{label}}}.\n\\end{{document}}\n"
        )
    };
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-lsp-kept"));
    let session = |cache: &std::path::Path, text: &str, set: &str| {
        let uri = fixture_uri(&dir.join("main.tex"));
        std::fs::write(dir.join("main.tex"), text).unwrap();
        let document = json!({ "uri": uri, "languageId": "latex", "version": 1, "text": text });
        let messages = [
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "processId": null, "rootUri": null, "capabilities": {} } }),
            json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": { "textDocument": document } }),
            json!({ "jsonrpc": "2.0", "method": "satex/analyze", "params": { "first": uri } }),
            json!({ "jsonrpc": "2.0", "method": "satex/keep", "params": {} }),
        ];
        let mut child = crate::support::satex()
            .args(["-v", "--set", "limits.seconds=0", "--set", "limits.checkpoint_disk_steps=0"])
            .args(["--set", "limits.checkpoint_steps=2000", "--set", set, "lsp", "--lines"])
            .current_dir(&dir)
            .env("SATEX_CACHE", cache)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("satex lsp starts");
        // read from the start: a full pipe would stop the server
        let mut stderr = child.stderr.take().unwrap();
        let log = std::thread::spawn(move || {
            let mut said = String::new();
            stderr.read_to_string(&mut said).map(|_| said)
        });
        let mut stdin = child.stdin.take().unwrap();
        // the reply to `satex/keep` ends the session: a closed stdin would stop the run under way
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut found = Value::Null;
        // whether the names every document has came first, for a text no run has read
        let mut unread = false;
        for message in messages {
            writeln!(stdin, "{message}").unwrap();
            loop {
                let mut line = String::new();
                assert!(stdout.read_line(&mut line).unwrap() > 0, "the server ended");
                let said: Value = serde_json::from_str(&line).unwrap();
                let end = said.is_array();
                for m in said.as_array().cloned().unwrap_or_else(|| vec![said]) {
                    unread |= m["method"] == "satex/names" && m["params"]["file"].is_null();
                    if m["method"] == "textDocument/publishDiagnostics" && !provisional(&m) {
                        found = m["params"]["diagnostics"].clone();
                    }
                }
                if end {
                    break;
                }
            }
        }
        drop(stdin);
        let said = log.join().unwrap().unwrap();
        child.wait().unwrap();
        let run = |l: &str| l.split_once(" of ")?.0.rsplit('(').next()?.parse::<u64>().ok();
        let steps: Vec<u64> = said.lines().filter(|l| l.contains(" steps run, ")).filter_map(run).collect();
        assert!(!steps.is_empty() && !found.is_null(), "{said}");
        assert_eq!(unread, steps[0] > 0, "an empty document runs before a run that takes steps, else never: {steps:?}");
        (found, steps)
    };
    let same = "limits.build_runs=5";
    let [kept, fresh] = ["cache", "fresh"].map(|name| crate::support::own_cache(dir.join(name)));
    // twice: the second is served the packages the first stored, as the shipped states are
    for cache in [&kept, &fresh] {
        session(cache, &text("article", "one"), "cache.document=false");
        session(cache, &text("article", "one"), "cache.document=false");
    }
    let whole = |text: &str| session(&fresh, text, "cache.document=false");
    let (first, ran) = session(&kept, &text("article", "one"), same);
    assert!(ran.len() > 1, "a build from nothing settles its files: {ran:?}");
    assert_eq!(
        session(&kept, &text("article", "one"), same),
        (first.clone(), vec![0]),
        "nothing changed, nothing runs"
    );
    // a reference at the end: only what follows the last state before it runs
    let edited = text("article", "two");
    let (found, ran) = session(&kept, &edited, same);
    let (expected, from_nothing) = whole(&edited);
    assert_eq!(found, expected, "after an edit");
    assert_ne!(found, first, "the edit breaks a reference");
    assert!(ran[0] > 0 && ran[0] < from_nothing[0] / 2, "{ran:?} of {from_nothing:?}");
    // the class is read first: no state stands before it
    let other = text("report", "one");
    let (found, ran) = session(&kept, &other, same);
    let (expected, from_nothing) = whole(&other);
    assert_eq!(found, expected, "another class");
    assert!(ran[0] > from_nothing[0] / 2, "{ran:?} of {from_nothing:?}");
    // a damaged file is no file
    let states = || std::fs::read_dir(&kept).unwrap().flatten().map(|e| e.path());
    let states: Vec<_> = states().filter(|p| p.to_string_lossy().contains("/checkpoints-")).collect();
    assert_eq!(states.len(), 1, "one per document and settings: {states:?}");
    let mut bytes = std::fs::read(&states[0]).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::write(&states[0], bytes).unwrap();
    let (found, ran) = session(&kept, &other, same);
    assert_eq!(found, expected, "a damaged file");
    assert!(ran[0] > from_nothing[0] / 2, "{ran:?} of {from_nothing:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Rules that need no run report on a sketch before the run starts, provisional on the settled channel. The run's
/// `publishDiagnostics` then repeats them unmarked, so the editor swaps once. Bug pinned: nothing showed until the
/// run ended, minutes on a thesis.
#[test]
fn early_findings_come_before_the_run_s() {
    let text = "\\documentclass{article}\n\\begin{document}\n% TODO early\n\\newcommand\\unused{x}\n\\end{document}\n";
    let (mut server, uri, _, dir) =
        open_loaded("early", "\\documentclass{article}\n\\begin{document}\n\\end{document}\n");
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": text }] }),
    );
    let mut first: Option<Value> = None;
    let published = loop {
        let msg = server.read();
        if msg["method"] == "satex/settled" && msg["params"]["uri"] == uri.as_str() && first.is_none() {
            first = Some(msg["params"]["diagnostics"].clone());
        } else if msg["method"] == "textDocument/publishDiagnostics" && msg["params"]["version"] == 2 {
            break msg["params"]["diagnostics"].clone();
        }
    };
    let first = first.expect("early findings before the run's");
    let marker =
        |all: &Value| all.as_array().unwrap().iter().find(|d| d["message"].to_string().contains("TODO")).cloned();
    let early = marker(&first).unwrap_or_else(|| panic!("{first}"));
    assert_eq!(early["data"]["provisional"], true, "{early}");
    assert!(!first.to_string().contains("unused"), "a rule that needs the run came early: {first}");
    let last = marker(&published).unwrap_or_else(|| panic!("{published}"));
    assert!(last["data"].get("provisional").is_none(), "{last}");
    assert_eq!((&early["range"], &early["message"]), (&last["range"], &last["message"]));
    server.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

/// A file opened for the first time gets its early findings as diagnostics at once, each provisional, replaced by
/// the run's. A generic client sees them without knowing `satex/settled`. Bug pinned: nothing showed for minutes on a
/// thesis's first open.
#[test]
fn a_first_open_publishes_the_early_findings_first() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-first-early-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let text = "\\documentclass{article}\n\\begin{document}\n% TODO first\n\\ref{never}\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let mut server = serve(&dir, true);
    let uri = fixture_uri(&dir.join("main.tex"));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": text } }),
    );
    // A run longer than `stream.after_ms` (any first open on a loaded machine) publishes its prefixes' sets first,
    // all provisional. The test took the second set for the run's and failed 9 of 10.
    let provisional = |set: &[Value]| set.iter().all(|d| d["data"]["provisional"] == true);
    let mut sets: Vec<Vec<Value>> = Vec::new();
    while sets.last().is_none_or(|set| provisional(set)) {
        let msg = server.notification("textDocument/publishDiagnostics");
        if msg["params"]["uri"] == uri.as_str() {
            sets.push(msg["params"]["diagnostics"].as_array().cloned().unwrap_or_default());
        }
    }
    let marker = |set: &[Value]| set.iter().find(|d| d["message"].to_string().contains("TODO")).cloned();
    let early = marker(&sets[0]).unwrap_or_else(|| panic!("{sets:?}"));
    assert!(sets.len() > 1, "the first set was the run's, not the early findings: {sets:?}");
    let last = marker(sets.last().expect("the run's set")).unwrap_or_else(|| panic!("{sets:?}"));
    assert!(last["data"].get("provisional").is_none(), "{last}");
    assert_eq!((&early["range"], &early["message"]), (&last["range"], &last["message"]));
    server.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

/// A run a budget stopped knows nothing of the rest. The whole run before it keeps its findings, marked
/// unfinished, and the views stay its. The next whole run replaces all. Bug pinned: a stopped run's short list
/// replaced the findings, which came back on the next edit.
#[test]
fn a_stopped_run_keeps_the_findings_of_the_last_whole_one() {
    const FACTS: usize = 200;
    let dir = crate::support::tmp_root().join(format!("satex-lsp-stopped-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let body = |before: &str| format!("{before}\\nope\n\\def\\kept{{}}\n\\bye\n");
    std::fs::write(dir.join("main.tex"), body("")).unwrap();
    let facts = format!("limits.facts={FACTS}");
    let flags = [
        "--no-packages",
        "--no-classes",
        "--set",
        "load.format=false",
        "--set",
        "texmf.kpsewhich=false",
        "--set",
        &facts,
    ];
    let mut server = Server::start_with(&crate::support::test_cache(), &dir, &flags);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    let (uri, first) = open_file(&mut server, &dir, "main.tex");
    assert!(first["params"]["diagnostics"].to_string().contains("nope"), "{first}");
    let change = |server: &mut Server, version: i64, text: String| {
        let edit = json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text }] });
        server.notify("textDocument/didChange", edit);
    };
    let found = |p: &[(String, String, String)]| p.iter().any(|f| f.1.contains("nope"));
    // Past the budget before it reaches `\nope`. Braces first: iniTeX has none, and a hundred
    // undefined `\a`s would end the run at TeX's hundredth error instead.
    let long: String = std::iter::once("\\catcode`\\{=1 \\catcode`\\}=2\n".to_string())
        .chain((0..FACTS).map(|i| format!("\\def\\a{i}{{}}\\a{i}\n")))
        .collect();
    change(&mut server, 2, body(&long));
    let stopped = publishes(&mut server, &uri, 2);
    let last = stopped.last().unwrap();
    assert!(found(last), "the whole run's finding stays: {stopped:?}");
    assert!(last.iter().all(|f| f.2 == "satex · unfinished run"), "never as final: {stopped:?}");
    // `\kept` stands past the stop: only the whole run knows it.
    let line = long.lines().count() + 1;
    let at = json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": "\\def\\k".len() } });
    let id = server.request("textDocument/definition", at);
    let definition = server.response(id);
    assert!(!definition["result"].is_null(), "the views answer from the whole run: {definition}");
    change(&mut server, 3, body(""));
    let whole = publishes(&mut server, &uri, 3);
    let last = whole.last().unwrap();
    assert!(found(last) && last.iter().all(|f| f.2 == "satex"), "a whole run replaces it: {whole:?}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(dir);
}

/// `text` once the completion item `label` offered at `line`:`character` is accepted: its text edit
/// and additional edits applied, snippet stops removed.
fn accept(server: &mut Server, uri: &str, text: &str, line: u32, character: u32, label: &str) -> String {
    let items = complete(server, uri, line, character);
    let item = items
        .iter()
        .find(|i| i["label"] == label)
        .unwrap_or_else(|| panic!("{label} not offered: {:?}", labels(&items)));
    let lines: Vec<&str> = text.split('\n').collect();
    let offset = |p: &Value| {
        lines[..p["line"].as_u64().unwrap() as usize].iter().map(|s| s.len() + 1).sum::<usize>()
            + p["character"].as_u64().unwrap() as usize
    };
    let mut edits: Vec<(usize, usize, String)> = item["additionalTextEdits"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(item["textEdit"].as_object().map(|_| &item["textEdit"]))
        .map(|e| (offset(&e["range"]["start"]), offset(&e["range"]["end"]), e["newText"].as_str().unwrap().to_string()))
        .collect();
    edits.sort_by_key(|e| std::cmp::Reverse(e.0));
    let stops = regex::Regex::new(r"\$(\d|\{\d\})").unwrap();
    let mut out = text.to_string();
    for (from, to, new) in edits {
        out.replace_range(from..to, &stops.replace_all(&new, ""));
    }
    out
}

/// Accepting an environment name never loses what surrounds it. Closing: `\end{ta` after `\begin{tabular}{ll}`
/// keeps `{ll}` (also `[ht]`, `{5cm}`). Opening: `\begin{tab}` with `{ll}` written gets its `\end` behind those
/// arguments. Bug pinned: `{ll}` was left on the `\end{tabular}` line and the `\begin` lost its specification.
#[test]
fn accepting_an_environment_keeps_what_was_typed() {
    let head = "\\documentclass{article}\n\\begin{document}\n";
    let tail = "\n\\end{document}\n";
    // (the lines, the cursor's line within them and its column, the item, the lines after accepting)
    let cases: [(&str, u32, u32, &str, &str); 9] = [
        ("\\begin{tabular}{ll}\n\\end{ta", 1, 7, "tabular", "\\begin{tabular}{ll}\n\\end{tabular}"),
        ("\\begin{tabular}{ll}\n\\end{", 1, 5, "tabular", "\\begin{tabular}{ll}\n\\end{tabular}"),
        ("\\begin{tabular}{ll}\n\\end{ta}", 1, 7, "tabular", "\\begin{tabular}{ll}\n\\end{tabular}"),
        ("\\begin{minipage}{5cm}\n\\end{mi", 1, 7, "minipage", "\\begin{minipage}{5cm}\n\\end{minipage}"),
        ("\\begin{table}[ht]\n\\end{ta", 1, 7, "table", "\\begin{table}[ht]\n\\end{table}"),
        ("\\begin{center}\n\\end{ce", 1, 7, "center", "\\begin{center}\n\\end{center}"),
        ("\\begin{tab}{ll}", 0, 10, "tabular", "\\begin{tabular}{ll}\n\\end{tabular}"),
        ("\\begin{min}{5cm}", 0, 10, "minipage", "\\begin{minipage}{5cm}\n\\end{minipage}"),
        ("\\begin{tab}[ht]", 0, 10, "table", "\\begin{table}[ht]\n\\end{table}"),
    ];
    for (body, row, col, label, want) in cases {
        let text = format!("{head}{body}{tail}");
        let (mut server, uri, _, dir) = open_loaded("keepargs", &text);
        let line = head.matches('\n').count() as u32 + row;
        let out = accept(&mut server, &uri, &text, line, col, label);
        assert_eq!(out, format!("{head}{want}{tail}"), "{body:?}");
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// An empty tabular is the time to want the grid: `\begin{tabular}{ll}`, a blank line, `\end{tabular}`
/// still has a lens, a dialog and a hover link. Pins "where is the table widget?" on a table without rows.
#[test]
fn an_empty_table_has_its_widget() {
    let text =
        "\\documentclass{article}\n\n\\begin{document}\n\\begin{tabular}{ll}\n\n\\end{tabular}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("empty-table", text, &[]);
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses = server.response(id)["result"].clone();
    let lens = (lenses.as_array().unwrap().iter()).find(|l| l["command"]["title"] == "Edit table…");
    let lens = lens.unwrap_or_else(|| panic!("{lenses}"));
    assert_eq!(lens["range"]["start"]["line"], 3);
    let id =
        server.request("satex/dialog", json!({ "textDocument": { "uri": uri }, "position": lens["range"]["start"] }));
    let view = server.response(id)["result"].clone();
    assert_eq!(view["kind"], "table", "{view}");
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 3, "character": 3 } }),
    );
    let hover = server.response(id)["result"].clone();
    assert!(hover["contents"]["value"].as_str().unwrap().contains("command:satex.openDialog"), "{hover}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Go to definition works on a package command and on the key it takes, and opens the glossary's list from its
/// print command. `\gls` has no definition site when only the package's file defines it, and the key `graph` must
/// reach its `\newglossaryentry`. The print command carries the index's lens, whose gutter icon is the list.
#[test]
fn definition_reaches_a_package_command_and_its_key() {
    let text = GLOSSARY.replace("\\end{document}", "\\printnoidxglossaries\n\\end{document}");
    let (mut server, uri, dir) = open_set("glsdef", &text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 6, 9);
    let place =
        |r: &Value| r[0]["uri"].as_str().unwrap_or_default().to_string() + &r[0]["range"]["start"]["line"].to_string();
    let cmd = at(&mut server, &uri, "textDocument/definition", 6, 4);
    assert!(place(&cmd).contains("glossaries.sty"), "{cmd}");
    let key = at(&mut server, &uri, "textDocument/definition", 6, 8);
    assert!(place(&key).ends_with("main.tex2"), "{key}");
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    let lenses = server.response(id)["result"].clone();
    assert!(
        lenses
            .as_array()
            .into_iter()
            .flatten()
            .any(|l| l["command"]["title"] == "Manage glossary…" && l["command"]["arguments"][2] == "glossary"),
        "{lenses}"
    );
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The PDF's column handles (`doc/site/pdfedit.ts`): `columns` names each table's widths as text snapshots, with
/// array.sty loaded (its `\@tabarray` calls `\@array` as `\@@array`) and for `tabularx`. A nested table is no column
/// of the outer and a table of its own:
/// the view keeps its boxes out of the outer's columns (`pdfedit.ts`, `place`). Dragged widths, retyped column letters and typed text print through the snapshot printer as edits
/// of those bytes alone, and a node whose text moved is refused.
#[test]
fn pdf_widths_and_typing_print_through_snapshots() {
    let text = "\\documentclass{article}\n\\usepackage{tabularx}\n\\begin{document}\nSome words here.\n\\begin{tabular}{lp{3.26cm}|p{\\dimexpr 2cm+1pt}}\na & \\begin{tabular}{p{1cm}}x\\end{tabular} & y \\\\\n\\end{tabular}\n\\begin{tabularx}{.9\\linewidth}{lX}\nc & d \\\\\n\\end{tabularx}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("pdf-widths", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 3, 1);
    let id = server.request("satex/dialogApply", json!({ "textDocument": { "uri": uri }, "kind": "columns" }));
    let got = server.response(id)["result"].clone();
    let tables = got["tables"].as_array().cloned().unwrap_or_default();
    let shape: Vec<(Value, Vec<Value>)> = tables
        .iter()
        .map(|t| {
            (t["lines"].clone(), t["cols"].as_array().unwrap().iter().map(|c| c["node"]["text"].clone()).collect())
        })
        .collect();
    assert_eq!(
        shape,
        [
            (json!([5, 7]), vec![Value::Null, json!("3.26cm"), json!("\\dimexpr 2cm+1pt")]),
            (json!([6, 6]), vec![json!("1cm")]),
            (json!([8, 10]), vec![Value::Null, Value::Null]),
        ],
        "{got}"
    );
    assert_eq!(tables[2]["width"]["text"], ".9\\linewidth");
    // each column's letter with its width: what the PDF's alignment buttons rewrite
    let specs: Vec<Value> = tables[0]["cols"].as_array().unwrap().iter().map(|c| c["spec"]["text"].clone()).collect();
    assert_eq!(specs, [json!("l"), json!("p{3.26cm}"), json!("p{\\dimexpr 2cm+1pt}")], "{got}");
    assert!(got["linewidth"].as_f64().is_some_and(|w| w > 300.0), "{got}");
    let print = |server: &mut Server, nodes: Value| {
        let id = server.request(
            "satex/dialogApply",
            json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": nodes }),
        );
        server.response(id)
    };
    let mut wide = tables[0]["cols"][1]["node"].clone();
    wide["body"] = json!("4cm");
    let out = print(&mut server, json!([wide]));
    let written = applied(text, &uri, &json!({ "changes": { uri.clone(): out["result"]["edits"] } }), &[]);
    assert_eq!(written, text.replace("p{3.26cm}", "p{4cm}"), "{out}");
    let mut centered = tables[0]["cols"][0]["spec"].clone();
    centered["body"] = json!("c");
    let out = print(&mut server, json!([centered]));
    let written = applied(text, &uri, &json!({ "changes": { uri.clone(): out["result"]["edits"] } }), &[]);
    assert_eq!(written, text.replace("{lp{3.26cm}", "{cp{3.26cm}"), "{out}");
    // typing at a caret: a text node of nothing becoming the typed text, at the end of a line too
    let range = json!({ "start": { "line": 3, "character": 16 }, "end": { "line": 3, "character": 16 } });
    let typed = json!([{ "kind": "text", "range": range, "text": "", "body_at": [0, 0], "body": " More" }]);
    let out = print(&mut server, typed);
    let written = applied(text, &uri, &json!({ "changes": { uri.clone(): out["result"]["edits"] } }), &[]);
    assert_eq!(written, text.replace("here.\n", "here. More\n"), "{out}");
    // a node whose bytes no longer hold its text is refused, not written elsewhere
    let mut stale = tables[0]["cols"][1]["node"].clone();
    stale["text"] = json!("3.25cm");
    stale["body"] = json!("5cm");
    let refused = print(&mut server, json!([stale]));
    assert!(refused["error"].is_object(), "{refused}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A table typed into the editor, never saved, has its columns: environments are checked against the open
/// buffer, not the disk. Bug pinned: the playground's files keep their opened text, so the PDF's column layer found
/// no table in an edited document.
#[test]
fn an_unsaved_table_has_columns() {
    let (mut server, uri, dir) =
        open_set("pdf-unsaved-table", "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n", &[]);
    let text = "\\documentclass{article}\n\\begin{document}\n\\begin{tabular}{lr}\na & b \\\\\n\\end{tabular}\n\\end{document}\n";
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": text }] }),
    );
    server.published();
    let id = server.request("satex/dialogApply", json!({ "textDocument": { "uri": uri }, "kind": "columns" }));
    let got = server.response(id)["result"].clone();
    let aligns: Vec<Value> =
        got["tables"][0]["cols"].as_array().into_iter().flatten().map(|c| c["align"].clone()).collect();
    assert_eq!(aligns, [json!("l"), json!("r")], "{got}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A table is an environment that runs `\@array`'s code: with `\@array` undefined, an environment
/// that only reaches an undefined name is no table (both undefined once compared equal).
#[test]
fn an_undefined_array_makes_no_environment_a_table() {
    let text = "\\documentclass{article}\n\\makeatletter\\let\\@array\\@undefined\n\\newenvironment{foo}{\\@nothing}{}\\makeatother\n\\begin{document}\n\\begin{foo}x\\end{foo}\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("pdf-undefined-array", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 4, 1);
    let id = server.request("satex/dialogApply", json!({ "textDocument": { "uri": uri }, "kind": "columns" }));
    let got = server.response(id)["result"].clone();
    assert_eq!(got["tables"], json!([]), "{got}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The editor gets the first-start question once, as a `window/showMessageRequest`, and the answer lands in the
/// user's global config, so neither editor nor terminal asks again. No starts nothing.
#[test]
fn the_editor_asks_the_setup_question_and_records_no() {
    let dir = crate::support::scratch_dir(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/scratch/lsp-setup-{}", std::process::id())),
    );
    let config = dir.join("config");
    let mut command = crate::support::satex();
    command
        .args(["lsp", "--no-packages", "--no-classes", "--set", "load.format=false"])
        .current_dir(&dir)
        .env_remove("SATEX_NO_SETUP")
        .env_remove("CI")
        .env("HOME", &dir)
        .env("XDG_CONFIG_HOME", &config)
        .env("APPDATA", &config)
        .env("SATEX_CACHE", dir.join("cache"));
    let mut server = Server::spawn(command);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    let prompt = server.notification("window/showMessageRequest");
    assert_eq!(prompt["id"], json!("satex-setup"), "{prompt}");
    assert!(prompt["params"]["message"].as_str().unwrap_or_default().contains("in the background"), "{prompt}");
    server.write(&json!({ "jsonrpc": "2.0", "id": prompt["id"], "result": { "title": "No" } }));
    // A request answered after the answer was taken.
    let id = server.request("workspace/symbol", json!({ "query": "" }));
    server.response(id);
    let written = std::fs::read_to_string(config.join("satex/satex.yaml")).unwrap_or_default();
    assert!(written.contains("cache:\n  background: no\n"), "{written}");
    assert!(!dir.join("cache/background.log").exists(), "no builder");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Yes in the editor: the answer lands in the global config and the
/// builder starts, detached from the server, and prepares the caches; the
/// server goes on answering meanwhile.
#[test]
fn yes_in_the_editor_records_yes_and_starts_the_builder() {
    let dir = crate::support::scratch_dir(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/scratch/lsp-setup-yes-{}", std::process::id())),
    );
    crate::cache_background::tree(&dir);
    let config = dir.join("config");
    std::fs::create_dir_all(config.join("satex")).unwrap();
    std::fs::write(config.join("satex/satex.yaml"), crate::cache_background::global(&dir, "ask")).unwrap();
    let cache = dir.join("cache");
    let mut command = crate::support::satex();
    command
        .args(["lsp", "--no-packages", "--no-classes", "--set", "load.format=false"])
        .current_dir(&dir)
        .env_remove("SATEX_NO_SETUP")
        .env_remove("CI")
        .env("HOME", &dir)
        .env("XDG_CONFIG_HOME", &config)
        .env("APPDATA", &config)
        .env("SATEX_CACHE", &cache);
    let mut server = Server::spawn(command);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    let prompt = server.notification("window/showMessageRequest");
    server.write(&json!({ "jsonrpc": "2.0", "id": prompt["id"], "result": { "title": "Yes" } }));
    let id = server.request("workspace/symbol", json!({ "query": "" }));
    server.response(id);
    let written = std::fs::read_to_string(config.join("satex/satex.yaml")).unwrap_or_default();
    assert!(written.contains("background: yes"), "{written}");
    // The server starts the builder on a thread of its own: it may not hold its lock yet.
    let deadline = std::time::Instant::now() + crate::support::under_load(std::time::Duration::from_secs(60));
    while satex::cli::cache::background::status(&cache).0 == "not started" && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_eq!(crate::cache_background::settle(&cache), "done");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The description TeX Live's catalogue (`tlpkg/texlive.tlpdb`) gives the run file `file` kpsewhich finds, if installed:
/// the block that lists that very path.
fn catalogued(file: &str) -> Option<String> {
    let kpsewhich = satex::project::paths::which("kpsewhich").ok()?;
    let ask = |args: &[&str]| std::process::Command::new(&kpsewhich).args(args).output().ok();
    let dist = std::path::PathBuf::from(String::from_utf8_lossy(&ask(&["-var-value", "TEXMFDIST"])?.stdout).trim());
    let found = std::path::PathBuf::from(String::from_utf8_lossy(&ask(&[file])?.stdout).trim());
    let rel = found.strip_prefix(dist.parent()?).ok()?.to_string_lossy().into_owned();
    let tlpdb = std::fs::read_to_string(dist.parent()?.join("tlpkg/texlive.tlpdb")).ok()?;
    tlpdb.split("\n\n").find_map(|block| {
        let desc = block.lines().find_map(|l| l.strip_prefix("shortdesc "))?;
        let lists = block.lines().any(|l| l.starts_with(' ') && l.split_whitespace().next() == Some(rel.as_str()));
        lists.then(|| desc.trim().to_string())
    })
}

/// A package is found by a word of its description, or a typo of it: `amsmath` is offered with its catalogue
/// line. A name starting with the typed text still ranks before description matches, and the editor asks again as
/// more is typed.
#[test]
fn packages_are_found_by_their_description() {
    let Some(about) = catalogued("amsmath.sty") else { return };
    // the longest word of the description that the name does not contain
    let word = about
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !"amsmath".contains(&w.to_lowercase()))
        .max_by_key(|w| w.len())
        .unwrap()
        .to_lowercase();
    assert!(word.len() >= 7, "{about}");
    let typo = format!("{}{}{}", &word[..2], &word[3..4], &word[2..3]) + &word[4..];
    let text = format!(
        "\\documentclass{{article}}\n\\usepackage{{{word}}}\n\\usepackage{{{typo}}}\n\\usepackage{{amsm}}\n\\begin{{document}}\nx\n\\end{{document}}\n"
    );
    let (mut server, uri, _, dir) = open_loaded("pkgsearch", &text);
    for (line, typed) in [(1, &word), (2, &typo)] {
        let id = server.request(
            "textDocument/completion",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": "\\usepackage{".len() + typed.len() } }),
        );
        let result = server.response(id)["result"].clone();
        assert_eq!(result["isIncomplete"], true, "{typed}");
        let items = completion_items(&result);
        let found =
            items.iter().find(|i| i["label"] == "amsmath").unwrap_or_else(|| panic!("{typed}: {:?}", labels(&items)));
        assert_eq!(found["labelDetails"]["description"], about.as_str());
        // the editor keeps it: its filter text starts with what was typed
        assert!(found["filterText"].as_str().is_some_and(|f| f.starts_with(typed.as_str())), "{found}");
    }
    let items = complete(&mut server, &uri, 3, "\\usepackage{amsm".len() as u32);
    assert!(prefix_first(&items, "amsm"), "{:?}", labels(&items));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A label shows what it points at, from what the run wrote: a figure's kind, number and caption, a section's
/// number and heading, an equation's number. A word of the caption, or a typo of it, finds the label.
#[test]
fn labels_show_and_are_found_by_what_they_point_at() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\section{Introduction}\\label{sec:a}\n\\begin{figure}\\centering x\\caption{Delivery routes}\\label{fig:b}\\end{figure}\n\\begin{equation}x\\label{eq:c}\\end{equation}\n\\ref{}\n\\ref{delivery}\n\\ref{delivrey}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("labelsabout", text);
    let items = complete(&mut server, &uri, 5, 5);
    let about = |items: &[Value], key: &str| {
        let it = items.iter().find(|i| i["label"] == key).unwrap_or_else(|| panic!("{key}: {:?}", labels(items)));
        it["labelDetails"]["description"].as_str().unwrap_or_default().to_string()
    };
    assert_eq!(about(&items, "sec:a"), "§1: Introduction");
    assert_eq!(about(&items, "fig:b"), "figure 1: Delivery routes");
    assert_eq!(about(&items, "eq:c"), "equation 1");
    for line in [6, 7] {
        let items = complete(&mut server, &uri, line, "\\ref{delivery".len() as u32);
        assert_eq!(ref_keys(&items), ["fig:b"], "line {line}");
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A citation is found by an author's name, typo and all, and shows its
/// title; the entry whose key starts with what was typed comes first.
#[test]
fn citations_are_found_by_author_and_show_their_title() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\cite{knuht}\n\\cite{lamp}\n\\bibliography{refs}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("citesearch", text);
    std::fs::write(
        dir.join("refs.bib"),
        "@article{lp84, author = {Donald E. Knuth}, title = {Literate {P}rogramming}, year = 1984}\n\
         @book{lamport94, author = {Leslie Lamport}, title = {LaTeX}, year = 1994}\n\
         @book{other, author = {Ann Lampe}, title = {Lamps}, year = 2000}\n",
    )
    .unwrap();
    let items = complete(&mut server, &uri, 2, "\\cite{knuht".len() as u32);
    assert_eq!(labels(&items), ["lp84"]);
    assert_eq!(items[0]["labelDetails"]["description"], "Knuth (1984) Literate Programming");
    let items = complete(&mut server, &uri, 3, "\\cite{lamp".len() as u32);
    assert_eq!(labels(&items).first(), Some(&"lamport94"), "{:?}", labels(&items));
    assert!(labels(&items).contains(&"other"), "{:?}", labels(&items));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A chapter `\input` by the main file completes from the main file's run: labels after `\ref{`, environments
/// after `\begin{`, listings keys after `\begin{lstlisting}[`. Bug pinned: the playground's thesis chapter got empty
/// lists.
#[test]
fn an_input_chapter_completes_refs_environments_and_listing_keys() {
    let main =
        "\\documentclass{article}\n\\usepackage{listings}\n\\begin{document}\n\\input{chapter}\n\\end{document}\n";
    let (mut server, _, _, dir) = open_loaded("chapter-complete", main);
    std::fs::write(
        dir.join("chapter.tex"),
        "\\section{Background}\\label{sec:background}\nSee \\ref{sec:background}.\n\\begin{ite}\n\\begin{lstlisting}[lan]\nx\n\\end{lstlisting}\n",
    )
    .unwrap();
    let (uri, _) = open_file(&mut server, &dir, "chapter.tex");
    let refs = complete(&mut server, &uri, 1, 9);
    assert!(labels(&refs).iter().any(|l| l.contains("background")), "ref: {:?}", labels(&refs));
    let envs = complete(&mut server, &uri, 2, 10);
    assert!(labels(&envs).iter().any(|l| l.starts_with("itemize")), "begin: {:?}", labels(&envs));
    let keys = complete(&mut server, &uri, 3, 21);
    assert!(labels(&keys).iter().any(|l| l.starts_with("language")), "lstlisting: {:?}", labels(&keys));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A float's `[…]` is a placement, not a key list: `h`, `t`, `b`, `p`, `!` are
/// offered, each letter once. Pins: `\begin{table}[ht]` completed nothing.
#[test]
fn a_float_placement_completes_the_letters_not_yet_typed() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\begin{table}[ht]\nx\n\\end{table}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("placement", text);
    let items = complete(&mut server, &uri, 2, 16);
    let got = labels(&items);
    assert!(got.contains(&"b") && got.contains(&"p") && got.contains(&"!"), "{got:?}");
    assert!(!got.contains(&"h") && !got.contains(&"t"), "{got:?}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The `result` of `method` at 0-based `line`:`character`.
fn ask_at(server: &mut Server, method: &str, uri: &str, line: u32, character: u32) -> Value {
    let id = server.request(
        method,
        json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } }),
    );
    server.response(id)["result"].clone()
}

/// A citation key is defined by its database entry; the `.bbl`
/// `\bibitem` is derived from it by the build. Pins: go to definition on
/// `\cite{knuth86}` landed only in the `.bbl` the run wrote.
#[test]
fn a_citation_s_definition_is_its_database_entry_not_the_bbl() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\cite{knuth86}\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-citedef-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("refs.bib"),
        "% refs\n@book{knuth86, author = {Donald E. Knuth}, title = {The TeXbook}, year = 1986}\n",
    )
    .unwrap();
    let (mut server, uri, _, dir) = open_loaded("citedef", text);
    let def = ask_at(&mut server, "textDocument/definition", &uri, 2, 8);
    let at: Vec<(&str, u64)> = def
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| Some((l["uri"].as_str()?, l["range"]["start"]["line"].as_u64()?)))
        .collect();
    let entry_line = 1;
    assert_eq!(at.len(), 1, "{def}");
    assert!(at[0].0.ends_with("refs.bib") && at[0].1 == entry_line, "{def}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// `\gls[⟨options⟩]{⟨label⟩}` takes glslink keys in `[…]` and an
/// entry label in `{…}`. Pins: `\gls{` offered the glslink keys
/// (`format=`, `hyper`) instead of the `\newglossaryentry` labels.
#[test]
fn gls_completes_entries_in_braces_and_keys_in_brackets() {
    let text = "\\documentclass{article}\n\\usepackage{glossaries}\n\\newglossaryentry{tex}{name={TeX}, description={a system}}\n\\begin{document}\n\\gls{}\n\\gls[]{tex}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("glsentry", text);
    let entries = complete(&mut server, &uri, 4, 5);
    assert!(labels(&entries).contains(&"tex"), "{:?}", labels(&entries));
    assert!(
        !labels(&entries).iter().any(|l| l.starts_with("hyper") || l.starts_with("format")),
        "{:?}",
        labels(&entries)
    );
    let keys = complete(&mut server, &uri, 5, 5);
    assert!(labels(&keys).iter().any(|l| l.starts_with("hyper")), "{:?}", labels(&keys));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Inside a verbatim body (`lstlisting`) a backslash word is text: it neither defines nor uses anything. Bug
/// pinned: go to definition on `\twice` in a listing jumped to the `\def` shown one line above in it.
#[test]
fn verbatim_text_is_neither_definition_nor_use() {
    let lines = [
        "\\documentclass{article}",
        "\\usepackage{listings}",
        "\\begin{document}",
        "\\begin{lstlisting}",
        "\\def\\twice#1{#1#1}",
        "\\twice{ab}",
        "\\end{lstlisting}",
        "\\end{document}",
    ];
    let (mut server, uri, _, dir) = open_loaded("verbdef", &(lines.join("\n") + "\n"));
    let call = lines.iter().position(|l| l.starts_with("\\twice")).unwrap() as u32;
    let def = ask_at(&mut server, "textDocument/definition", &uri, call, 2);
    assert!(def.as_array().is_none_or(Vec::is_empty), "{def}");
    let shown = lines.iter().position(|l| l.starts_with("\\def")).unwrap() as u32;
    let refs = ask_at(&mut server, "textDocument/references", &uri, shown, 6);
    assert!(refs.as_array().is_none_or(Vec::is_empty), "{refs}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// `satex/hyphenate` (the PDF echo's hyphenation of typed words): each word's points are those the run's
/// `mark_hyphens` marks in a set paragraph (the `·` of its typeset row), from the same patterns, exceptions and
/// hyphen mins. Pins a client hyphenating differently from pdfTeX: the build then lands with a jump. The width is
/// unknown, so no line is known and every point stays marked (known lines show only the hyphens they set).
#[test]
fn hyphenate_gives_the_points_the_run_marks() {
    let words =
        ["cassowary", "lyrebird,", "kookaburra", "Uncertainty", "associate", "emu", "dependencies", "(bandicoot)"];
    let text = format!(
        "\\documentclass{{article}}\n\\begin{{document}}\n\\hsize=\\dimexpr 1cm+\\pdfuniformdeviate 2sp\\relax\n{}\n\\end{{document}}\n",
        words.join(" ")
    );
    let (mut server, uri, dir) = open_set("hyphenate", &text, &[]);
    let id = server.request("satex/typeset", json!({ "textDocument": { "uri": uri } }));
    let rows = server.response(id)["result"].as_array().cloned().unwrap_or_default();
    let detail =
        rows.iter().filter_map(|r| r["detail"].as_str()).find(|d| d.contains("cas")).unwrap_or_default().to_string();
    // a row's word with a `·` before each point: the offsets of its points
    let marked: Vec<Vec<u64>> = detail
        .split_whitespace()
        .map(|t| {
            t.split('·')
                .scan(0, |at, p| {
                    *at += p.chars().count() as u64;
                    Some(*at)
                })
                .collect::<Vec<_>>()
        })
        .map(|mut cuts| {
            cuts.pop();
            cuts
        })
        .collect();
    assert_eq!(marked.len(), words.len(), "{detail}");
    assert!(!marked[0].is_empty(), "the run marks cassowary: {detail}");
    let id = server.request("satex/hyphenate", json!({ "textDocument": { "uri": uri }, "words": words }));
    let got: Vec<Vec<u64>> = serde_json::from_value(server.response(id)["result"].clone()).expect("points");
    assert_eq!(got, marked, "{detail}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// `satex/mathwidths` (the PDF echo's typed math): a symbol's box comes from the run's math fonts through its math
/// code (`a`: family 1, cmmi10), a `\mathchardef` (`\alpha`, `\le`) and the family's `\textfont`. cmmi10's `a` is
/// 0.52859 em wide, `=` in cmr10 0.77779 em. A non-math name (`\frac`) and an active math code have none. Pins a
/// fallback font wider than cmmi10 breaking a formula a part early (e2e math-break-inline).
#[test]
fn mathwidths_reads_the_run_s_math_fonts() {
    let text = "\\documentclass{article}\n\\begin{document}\nSo $a=\\alpha\\le b$ holds.\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("mathwidths", text, &[]);
    let id = server.request("satex/typeset", json!({ "textDocument": { "uri": uri } }));
    let _ = server.response(id);
    let id = server.request(
        "satex/mathwidths",
        json!({ "textDocument": { "uri": uri }, "symbols": ["a", "=", "\\alpha", "\\le", "\\frac", "'"], "size": 0 }),
    );
    let got = server.response(id)["result"].clone();
    let w = |i: usize| got[i][0].as_f64();
    let near = |x: Option<f64>, want: f64| x.is_some_and(|x| (x - want).abs() < 1e-3);
    assert!(near(w(0), 0.52859), "a: {got}");
    assert!(near(w(1), 0.77779), "=: {got}");
    assert!(w(2).is_some_and(|x| x > 0.5 && x < 0.7), "alpha: {got}");
    assert!(w(3).is_some_and(|x| x > 0.7 && x < 0.8), "le: {got}");
    assert!(got[4].is_null() && got[5].is_null(), "no math character: {got}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// `satex/fontAt` (the PDF echo's font of letters typed in an argument): the font the run set the character
/// before the place in. `\textbf{Quokka}` is bold and a user's `\kw{…}` as its definition sets it, which no source
/// model knows. A place with no such character is `null`, so the echo falls back to the source's font model.
#[test]
fn font_at_reads_the_run_s_font_before_a_place() {
    let text = "\\documentclass{article}\n\\newcommand\\kw[1]{\\textsf{\\textit{#1}}}\n\\begin{document}\nSome \\textbf{Quokka} and \\kw{Wombat} here.\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("fontat", text, &[]);
    let id = server.request("satex/typeset", json!({ "textDocument": { "uri": uri } }));
    let _ = server.response(id);
    let line = text.lines().position(|l| l.starts_with("Some")).unwrap();
    let row = text.lines().nth(line).unwrap();
    // after the word's `k`: the place right of its second letter from the end
    let mut at = |word: &str, back: usize, c: &str| {
        let col = row.find(word).unwrap() + word.len() - back;
        let id = server.request(
            "satex/fontAt",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": col }, "char": c }),
        );
        server.response(id)["result"].clone()
    };
    let bold = at("Quokka", 1, "k");
    assert_eq!(bold["style"], "bf", "{bold}");
    let kw = at("Wombat", 0, "t");
    assert_eq!(kw["style"], "sf it", "{kw}");
    assert_eq!(at("here", 0, "e")["style"], "", "the defaults");
    assert!(at("Quokka", 1, "x").is_null(), "another character than the run set there");
    assert!(at("\\textbf", 6, "\\").is_null(), "nothing set there: a command's name");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// `satex/commandText` (the PDF echo of a typed command): what a control word sets alone, from a sandbox of the
/// run. `\TeX` is T, a kern back, an E lowered half an ex in an `\hbox`, X (latex.ltx). `\LaTeX`'s A is set smaller
/// in a `\vbox` as high as T, and a user's logo `\Me` raises its second letter. `\textbf` reads an argument and
/// `\relax` sets nothing: none. Pins the echo dropping every text macro until the build.
#[test]
fn command_text_sets_a_logo_with_its_kerns_and_shifts() {
    let text =
        "\\documentclass{article}\n\\newcommand\\Me{M\\raise1ex\\hbox{e}}\n\\begin{document}\nHi.\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("commandtext", text, &[]);
    let id = server.request("satex/typeset", json!({ "textDocument": { "uri": uri } }));
    let _ = server.response(id);
    let id = server.request(
        "satex/commandText",
        json!({ "textDocument": { "uri": uri }, "names": ["TeX", "Me", "textbf", "relax", "LaTeX"] }),
    );
    let got = server.response(id)["result"].clone();
    let glyphs = |i: usize| got[i]["g"].as_array().cloned().unwrap_or_default();
    let letters = |i: usize| glyphs(i).iter().map(|g| g[0].as_str().unwrap_or("").to_string()).collect::<String>();
    let x = |i: usize, k: usize| glyphs(i)[k][1].as_f64().unwrap();
    let y = |i: usize, k: usize| glyphs(i)[k][2].as_f64().unwrap();
    assert_eq!(letters(0), "TEX", "{got}");
    let (te, ee, xe) = (x(0, 0), x(0, 1), x(0, 2));
    assert!(te == 0.0 && ee > 0.4 && xe > ee, "TeX's letters in order: {got}");
    assert!(y(0, 1) < -0.1 && y(0, 0) == 0.0 && y(0, 2) == 0.0, "the E lowered alone: {got}");
    assert!(got[0]["w"].as_f64().is_some_and(|w| w > xe), "{got}");
    assert_eq!(letters(1), "Me", "{got}");
    assert!(y(1, 1) > 0.3, "the e raised by an ex: {got}");
    assert!(got[2].is_null() && got[3].is_null(), "an argument read, nothing set: {got}");
    assert_eq!(letters(4), "LATEX", "{got}");
    let small_a = &glyphs(4)[1];
    assert!(y(4, 1) > 0.1 && small_a[3].as_f64().is_some_and(|s| s < 0.9), "LaTeX's A raised and smaller: {got}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// `satex/break` (the PDF echo's line breaking): the thesis example's paragraphs break where pdfTeX broke them
/// (doc/site/tests/fixtures/thesis-paragraphs.json). The breaker is the run's Knuth–Plass over its TFM widths,
/// ligatures, kerns, interword glue by space factor and the paragraph's own parameters. Pins a breaker drifting from
/// TeX: the build then lands with a jump.
#[test]
fn break_puts_the_thesis_paragraphs_where_pdftex_did() {
    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("doc/site/examples");
    let read = |name: &str| std::fs::read_to_string(examples.join(name)).unwrap();
    let chapter = read("chapter.tex");
    let fixture: Value =
        serde_json::from_str(&read("../tests/fixtures/thesis-paragraphs.json")).expect("the fixture is JSON");
    let (mut server, uri, dir) =
        open_with("break", &read("thesis.tex"), &[("chapter.tex", &chapter), ("refs.bib", &read("refs.bib"))], &[]);
    let id = server.request("satex/typeset", json!({ "textDocument": { "uri": uri } }));
    server.response(id);
    let path = dir.join("chapter.tex").display().to_string();
    let paragraphs = fixture["paragraphs"].as_array().expect("paragraphs");
    assert!(paragraphs.len() >= 2, "the fixture holds paragraphs");
    for p in paragraphs {
        let rows: Vec<Vec<String>> = p["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r.as_array().unwrap().iter().map(|w| w[0].as_str().unwrap().to_string()).collect())
            .collect();
        let words: Vec<String> = rows.concat();
        // the source line the paragraph's first word stands on
        let line = chapter.lines().position(|l| l.split_whitespace().next() == Some(words[0].as_str())).expect("line");
        let indent = ((p["width"].as_f64().unwrap() - p["first"].as_f64().unwrap()) * 65536.0 * 72.27 / 72.0) as i64;
        let params =
            json!({ "textDocument": { "uri": uri }, "path": path, "line": line, "words": words, "indent": indent });
        let id = server.request("satex/break", params);
        let got = server.response(id)["result"].clone();
        let lines = got["lines"].as_array().unwrap_or_else(|| panic!("lines for {:?}: {got}", words[0]));
        // pdfTeX's rows as line ends: the word each next row starts with, none hyphenated
        let mut want: Vec<(u64, u64)> = Vec::new();
        for r in &rows[..rows.len() - 1] {
            want.push((want.last().map_or(0, |w| w.0) + r.len() as u64, 0));
        }
        want.push((words.len() as u64, 0));
        let ends: Vec<(u64, u64)> =
            lines.iter().map(|l| (l["word"].as_u64().unwrap(), l["at"].as_u64().unwrap())).collect();
        assert_eq!(ends, want, "{:?}: {got}", words[0]);
        // every line but the last justified within its glue, the last at its natural width
        for l in &lines[..lines.len() - 1] {
            assert!(l["ratio"].as_f64().unwrap().abs() <= 1.0 && l["order"] == 0, "{l}");
        }
        assert!(lines.last().unwrap()["order"].as_u64().unwrap() > 0, "the last line takes \\parfillskip's fil");
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// `satex/break` over paragraphs pdfTeX hyphenated: tests/fixtures/linebreak/narrow.tex at 180pt, against
/// `pdftotext -layout` rows of pdfTeX's PDF (narrow.json; a row ending in `-` broke inside a word). Each unhyphenated
/// paragraph must break at the same words and hyphens: second pass with the run's patterns, ligatures (`fi`, `ff`,
/// `ffl`) and kerns in the widths, first line after `\parindent`.
#[test]
fn break_hyphenates_where_pdftex_did() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/linebreak");
    let source = std::fs::read_to_string(fixtures.join("narrow.tex")).unwrap();
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(fixtures.join("narrow.json")).unwrap()).unwrap();
    let (mut server, uri, dir) = open_set("break-narrow", &source, &[]);
    let id = server.request("satex/typeset", json!({ "textDocument": { "uri": uri } }));
    server.response(id);
    for p in fixture["paragraphs"].as_array().unwrap() {
        let rows: Vec<&str> = p["rows"].as_array().unwrap().iter().map(|r| r.as_str().unwrap()).collect();
        // the words as the source has them, and pdfTeX's line ends: (word, letters before the hyphen)
        let (mut words, mut want): (Vec<String>, Vec<(u64, u64)>) = (Vec::new(), Vec::new());
        let mut cut = String::new();
        for r in &rows {
            let mut ws: Vec<String> = r.split_whitespace().map(str::to_string).collect();
            ws[0] = std::mem::take(&mut cut) + &ws[0];
            if let Some(part) = ws.last().and_then(|w| w.strip_suffix('-')).map(str::to_string) {
                ws.pop();
                want.push(((words.len() + ws.len()) as u64, part.chars().count() as u64));
                cut = part;
            } else {
                want.push(((words.len() + ws.len()) as u64, 0));
            }
            words.extend(ws);
        }
        let params = json!({ "textDocument": { "uri": uri }, "line": p["line"], "words": words, "indent": true });
        let id = server.request("satex/break", params);
        let got = server.response(id)["result"].clone();
        let lines = got["lines"].as_array().unwrap_or_else(|| panic!("lines for {}: {got}", rows[0]));
        let ends: Vec<(u64, u64)> =
            lines.iter().map(|l| (l["word"].as_u64().unwrap(), l["at"].as_u64().unwrap())).collect();
        assert_eq!(ends, want, "{}: {got}", rows[0]);
        assert!(
            lines.iter().all(|l| l["hyphen"] == (l["at"] != 0)),
            "a line ends inside a word only at a hyphen: {got}"
        );
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The run's own lines: narrow.tex's paragraphs as the typeset rows' `linebreaks`, made by the run's breaker while
/// setting them, against pdfTeX's rows (narrow.json). A paragraph whose list, fonts and parameters the run knows
/// breaks as pdfTeX does, hyphens included, and the view reads those lines. Pins line ends on the wrong characters (a
/// ligature's letters, a hyphen point, the appended `\parfillskip`) and missing lines.
#[test]
fn typeset_rows_carry_the_lines_pdftex_set() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/linebreak");
    let source = std::fs::read_to_string(fixtures.join("narrow.tex")).unwrap();
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(fixtures.join("narrow.json")).unwrap()).unwrap();
    let (mut server, uri, dir) = open_set("lines-narrow", &source, &[]);
    let id = server.request("satex/typeset", json!({ "textDocument": { "uri": uri } }));
    let rows = server.response(id)["result"].clone();
    let rows = rows.as_array().unwrap_or_else(|| panic!("rows: {rows}"));
    for p in fixture["paragraphs"].as_array().unwrap() {
        // the fixture counts lines from 0, the rows from 1
        let line = p["line"].as_u64().unwrap() + 1;
        let row = rows.iter().find(|r| r["kind"] == "paragraph" && r["line"] == line);
        let row = row.unwrap_or_else(|| panic!("a row at line {line}"));
        assert_eq!(row["linebreaks"], p["rows"], "line {line}: {}", row["detail"]);
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The lean scope a busy playground completes from: `\textbf` reads one braced argument (`args` `m`, through its
/// robust partner), `\frac` two, math commands carry `math` and text ones do not, and a math character constant is
/// listed. A row with a full record carries its short `doc`. Pins `\emph` inserted without braces and `\sum`
/// missing (a `\mathchardef` is no macro), so `\sum` in math offered `\NeedsDocumentMetadata` first.
#[test]
fn lean_scope_records_carry_arguments_math_and_doc() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\(x \\su \\)\n\\tex\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("lean-fields", text);
    // a completion makes the shown rows' full records: `\textbf` gets its doc
    let _ = complete(&mut server, &uri, 3, 4);
    let file = dir.join("main.tex").display().to_string();
    let request = json!({ "file": file, "queries": [{ "type": "scope", "all": false, "lean": true }] });
    let find = |records: &[Value], name: &str| records.iter().find(|r| r["name"] == name).cloned();
    // whether a macro needs math is worked out by the idle server
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let records = loop {
        let asked = json!({ "command": "satex/query", "arguments": [request.clone()] });
        let id = server.request("workspace/executeCommand", asked);
        let records = server.response(id)["result"][0]["records"].as_array().cloned().unwrap_or_default();
        let known = find(&records, "\\frac").is_some_and(|r| r.get("math").is_some());
        if known || std::time::Instant::now() > until {
            break records;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    let row = |name: &str| find(&records, name).unwrap_or_else(|| panic!("{name} listed"));
    assert_eq!(row("\\textbf")["args"], "m", "{}", row("\\textbf"));
    assert_eq!(row("\\emph")["args"], "m", "{}", row("\\emph"));
    assert_eq!(row("\\frac")["args"], "mm", "{}", row("\\frac"));
    for math in ["\\sum", "\\alpha", "\\frac", "\\leq"] {
        assert_eq!(row(math)["math"], true, "{}", row(math));
    }
    // An older kernel has no `\NeedsDocumentMetadata` to list.
    let metadata = crate::support::installed_file_has("latex.ltx", "\\NeedsDocumentMetadata");
    let texts = ["\\textbf", "\\section", "\\NeedsDocumentMetadata"];
    for text in texts.into_iter().filter(|t| metadata || *t != "\\NeedsDocumentMetadata") {
        assert!(row(text).get("math").is_none(), "{}", row(text));
    }
    let doc = row("\\textbf")["doc"].as_str().map(str::to_string).unwrap_or_default();
    assert!(!doc.is_empty() && doc.chars().count() <= satex::queries::query::DOC_CHARS + 1, "{}", row("\\textbf"));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A command is wrapped in `\(…\)` only where TeX says so: its call in a paragraph raises an error, and the
/// same call in a formula none. What its text holds says nothing: `\dag` and `\ldots` ask for the mode, `\maketitle`
/// numbers its notes by `\@fnsymbol`. Bug pinned: `\maketitle` completed as `\(\maketitle\)`.
#[test]
fn only_what_text_mode_refuses_is_math() {
    if !crate::support::installed() {
        return;
    }
    let analysis = crate::support::analyze_latex(
        "\\documentclass{article}\n\\usepackage{amsmath,amssymb}\n\\begin{document}\nx\n\\end{document}\n",
    );
    let math = |name: &&str| {
        let sym = analysis.interner.lookup(name).unwrap_or_else(|| panic!("\\{name} met"));
        satex::analysis::probe::needs_math(&analysis, sym) == Some(true)
    };
    let text = [
        "maketitle",
        "footnote",
        "thanks",
        "title",
        "dag",
        "ddag",
        "ldots",
        "dots",
        "pounds",
        "copyright",
        "S",
        "LaTeX",
        "textbf",
        "emph",
        "section",
        "item",
        "caption",
        "ref",
        "eqref",
        "cite",
        "label",
        "newcommand",
        "usepackage",
        "tableofcontents",
        "ensuremath",
        "underline",
        "par",
        "today",
        "hspace",
        "quad",
    ];
    let wrapped: Vec<_> = text.iter().filter(|n| math(n)).collect();
    assert!(wrapped.is_empty(), "text taken for math: {wrapped:?}");
    let only = [
        "alpha",
        "sum",
        "int",
        "frac",
        "leq",
        "mathbb",
        "mathcal",
        "mathrm",
        "sqrt",
        "left",
        "times",
        "infty",
        "cdot",
        "prod",
        "rightarrow",
    ];
    let missed: Vec<_> = only.iter().filter(|n| !math(n)).collect();
    assert!(missed.is_empty(), "math not known as such: {missed:?}");
}

/// In math, command items rank math commands first and carry `math`. `\textbf` brings its braces and a short
/// `doc`. Pins `\sum` in `\( … \)` listing `\NeedsDocumentMetadata` first and `\textbf` accepted without its
/// argument (its robust definition takes none itself).
#[test]
fn command_items_rank_math_first_in_math_and_carry_braces() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\(x - \\s \\)\n\\textb\n\\begin{equation}\n\\s\n\\end{equation}\n$x$ 50\\% $y - \\s$\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("math-rank", text);
    // a math environment is math, an escaped `%` is no comment, text after a closed formula is text
    let lead = |items: &[Value]| items[0]["sortText"].as_str().unwrap_or_default().starts_with('!');
    assert!(lead(&complete(&mut server, &uri, 5, 2)), "in equation");
    assert!(lead(&complete(&mut server, &uri, 7, 16)), "in $y - \\s$ after 50\\%");
    assert!(!lead(&complete(&mut server, &uri, 3, 2)), "\\t in text");
    let items = complete(&mut server, &uri, 2, 8);
    let first = &items[0];
    assert_eq!(first["data"]["math"], true, "{:?}", &labels(&items)[..10.min(items.len())]);
    let sum = labels(&items).iter().position(|l| *l == "sum").expect("sum offered");
    let section = labels(&items).iter().position(|l| *l == "section").unwrap_or(usize::MAX);
    assert!(sum < section, "{:?}", &labels(&items)[..20.min(items.len())]);
    let items = complete(&mut server, &uri, 3, 6);
    let bf = items.iter().find(|i| i["label"] == "textbf").expect("textbf offered");
    let snippet = bf["insertText"].as_str().unwrap_or_default();
    assert!(snippet.starts_with("textbf{$") || snippet.starts_with("textbf${1:{"), "{bf}");
    assert_eq!(bf["data"]["args"], "m", "{bf}");
    assert!(bf["data"]["doc"].as_str().is_some_and(|d| !d.is_empty()), "{bf}");
    // outside math a text command is not pushed down
    assert_ne!(bf["data"]["math"], true, "{bf}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The edit of the item `label` completed at `line`:`col` (0-based), with the column its range starts at.
fn completed_edit(server: &mut Server, uri: &str, line: u32, col: u32, label: &str) -> (String, u64) {
    let items = complete(server, uri, line, col);
    let it = items.iter().find(|i| i["label"] == label).unwrap_or_else(|| panic!("{label}: {:?}", labels(&items)));
    let edit = &it["textEdit"];
    let text = edit["newText"].as_str().or(it["insertText"].as_str()).unwrap_or_default().to_string();
    (text, edit["range"]["start"]["character"].as_u64().unwrap_or(u64::MAX))
}

/// A math-only command completed where the run set text gets math's delimiters, caret inside: `\(…\)`, its edit
/// taking the typed `\`. A text command, a command in a formula, in a math environment only the run knows (a
/// `\newenvironment` over `\[`), or right after a typed `$` is left alone. Pins "Let's look at an example \sum"
/// giving pdfTeX's `Missing $ inserted`.
#[test]
fn a_math_command_completed_in_text_is_set_in_math() {
    let text = "\\documentclass{article}\n\\newenvironment{eq}{\\[}{\\]}\n\\begin{document}\nLet's look at an example \\su then \\fr\n\n\\(x + \\su\\)\n\n\\begin{eq}\nx = \\su\n\\end{eq}\n\nAn \\text and $\\su\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("wrap-math", text);
    let typed = "Let's look at an example \\su";
    let (sum, start) = completed_edit(&mut server, &uri, 3, typed.len() as u32, "sum");
    assert_eq!(sum, "\\(\\sum$0\\)");
    assert_eq!(start, typed.len() as u64 - 3, "the edit takes the `\\`");
    let (frac, _) = completed_edit(&mut server, &uri, 3, format!("{typed} then \\fr").len() as u32, "frac");
    assert!(frac.starts_with("\\(\\frac{") && frac.ends_with("$0\\)"), "{frac}");
    let (bf, _) = completed_edit(&mut server, &uri, 11, "An \\text".len() as u32, "textbf");
    assert!(!bf.contains("\\("), "{bf}");
    for (line, at) in [(5, "\\(x + \\su"), (8, "x = \\su"), (11, "An \\text and $\\su")] {
        let (sum, _) = completed_edit(&mut server, &uri, line, at.len() as u32, "sum");
        assert_eq!(sum, "sum", "{at}");
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A math command typed whole in text is still set in math: TeX's inserted `$` set it and the rest of the
/// paragraph in math, which says nothing of where it was typed. Nor does a formula that ended before it.
#[test]
fn a_math_command_typed_whole_in_text_is_set_in_math() {
    let lines = ["Let's look at \\sum and more", "In \\(x\\) the \\sum", "Then \\(y\\) \\sum"];
    let text = format!("\\documentclass{{article}}\n\\begin{{document}}\n{}\n\\end{{document}}\n", lines.join("\n\n"));
    let (mut server, uri, _, dir) = open_loaded("wrap-whole", &text);
    for (i, line) in lines.iter().enumerate() {
        let col = line.find("\\sum").unwrap() + "\\sum".len();
        let (sum, _) = completed_edit(&mut server, &uri, 2 + 2 * i as u32, col as u32, "sum");
        assert_eq!(sum, "\\(\\sum$0\\)", "{line}");
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Plain TeX defines no `\(`, and a LaTeX file that sets formulas with `$` alone keeps to it: a math command is
/// completed in `$…$`. `completion.wrap_math: false` leaves it as typed. Pins the LaTeX spelling written into plain
/// TeX, where it is undefined.
#[test]
fn a_math_command_in_text_follows_the_kernel_and_the_file() {
    let plain = "% !TeX program = tex\nLook at \\su\n\\bye\n";
    let (mut server, uri, _, dir) = open_loaded("wrap-plain", plain);
    assert_eq!(completed_edit(&mut server, &uri, 1, "Look at \\su".len() as u32, "sum").0, "$\\sum$0$");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
    let dollars = "\\documentclass{article}\n\\begin{document}\nWe have $x$ and \\su\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("wrap-dollar", dollars);
    assert_eq!(completed_edit(&mut server, &uri, 2, "We have $x$ and \\su".len() as u32, "sum").0, "$\\sum$0$");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
    let (mut server, uri, dir) = open_with("wrap-off", dollars, &[], &["conventions.completion.wrap_math=false"]);
    let (sum, _) = completed_edit(&mut server, &uri, 2, "We have $x$ and \\su".len() as u32, "sum");
    assert!(!sum.contains('$'), "{sum}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A name a not yet loaded package defines is offered below those in scope, names the package and loads it when
/// taken: `\begin{tikzpic` offers `tikzpicture` with `\usepackage{tikz}` before `\begin{document}`, from the
/// installation's index. Pins `\begin{tikzpic}` offering nothing without tikz (user 2026-11-19).
#[test]
fn names_of_packages_not_loaded_are_offered_with_their_load() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\begin{tikzpic}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("unloaded", text);
    let items = complete(&mut server, &uri, 2, 14);
    let tikz = items.iter().find(|i| i["label"] == "tikzpicture").unwrap_or_else(|| panic!("{:?}", labels(&items)));
    assert_eq!(tikz["detail"], "(adds \\usepackage{tikz})", "{tikz}");
    let load = tikz["additionalTextEdits"][0].clone();
    assert_eq!(load["newText"], "\\usepackage{tikz}\n", "{tikz}");
    assert_eq!(load["range"]["start"]["line"], 1, "before \\begin{{document}}: {tikz}");
    assert!(tikz["textEdit"]["newText"].as_str().is_some_and(|t| t.contains("\\end{tikzpicture}")), "{tikz}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A package the preamble loads that the last run has not read (edit since, run under way) brings its names:
/// `\textcolor` is offered without loading a package beside the `xcolor` just added. With none loaded it loads xcolor,
/// which has all of color. Pins `\usepackage{color}` written beside a fresh `\usepackage{xcolor}`.
#[test]
fn a_package_the_text_loads_already_is_not_added_again() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\textcol\n\\end{document}\n";
    let (mut server, uri, dir) = open_with("stale-load", text, &[], &["lsp.debounce_ms=60000"]);
    let loads = |items: &[Value]| -> Vec<String> {
        let found = items.iter().find(|i| i["label"] == "textcolor");
        found
            .and_then(|i| i["additionalTextEdits"][0]["newText"].as_str())
            .unwrap_or_default()
            .to_string()
            .lines()
            .map(str::to_string)
            .collect()
    };
    // no answer waits for the installation's index: a list made without it says it is incomplete
    let since = std::time::Instant::now();
    let before = loop {
        let items = complete(&mut server, &uri, 2, 8);
        if labels(&items).contains(&"textcolor") || since.elapsed().as_secs() > 60 {
            break items;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    assert_eq!(loads(&before), ["\\usepackage{xcolor}"], "{:?}", labels(&before));
    let edited = text.replace("\\begin{document}", "\\usepackage{xcolor}\n\\begin{document}");
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": edited }] }),
    );
    let after = complete(&mut server, &uri, 3, 8);
    assert!(loads(&after).is_empty(), "{:?}", loads(&after));
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// An environment a package defines with `\newenvironment{align}` (amsmath) is in the installation's index: it
/// learns `newenvironment` and its `end` partner from runs, so `\begin{alig` offers `align` with
/// `\usepackage{amsmath}`. Pins the index knowing only amstex's `\def\align`, whose load is an error (user
/// 2026-11-19).
#[test]
fn an_environment_of_a_package_not_loaded_loads_the_package_that_defines_it() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\begin{alig}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("unloaded-align", text);
    let items = complete(&mut server, &uri, 2, 11);
    let align = items.iter().find(|i| i["label"] == "align").unwrap_or_else(|| panic!("{:?}", labels(&items)));
    assert_eq!(align["detail"], "(adds \\usepackage{amsmath})", "{align}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// After a whole control symbol the name typed is that symbol: `\\` at a row's end offers the kernel's forced line
/// break `\\` (its one-character name was read as internal), replacing the character after its `\`, and no other
/// command. Pins `\\` offering every command with `\greet` first.
#[test]
fn a_control_symbol_is_the_name_typed() {
    let text = "\\documentclass{article}\n\\newcommand{\\greet}[1]{Hello, #1!}\n\\begin{document}\n\\begin{tabular}{ll}\na & b \\\\\n\\end{tabular}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("control-symbol", text);
    let items = complete(&mut server, &uri, 4, 8);
    assert_eq!(labels(&items).first().copied(), Some("\\"), "{:?}", labels(&items));
    assert!(items.iter().all(|i| i["label"].as_str().is_some_and(|l| l.starts_with('\\'))), "{:?}", labels(&items));
    assert_eq!(items[0]["textEdit"]["range"]["start"]["character"], 7, "{}", items[0]);
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A command typed char by char into the preamble, with runs in between: the last version's run resumes from a
/// checkpoint before the edit and must read the line as it is now. Pins a resume that kept the half-typed `\use` and
/// set the rest as text.
#[test]
fn typing_a_command_ends_with_the_fresh_run_s_findings() {
    let text = |line3: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage{{tikz}}\n{line3}\n\\begin{{document}}\nSome text.\n\\begin{{tikzpicture}}\n  \\draw[->] (0,0) -- (1,0);\n\\end{{tikzpicture}}\n\\end{{document}}\n"
        )
    };
    let typed = "\\usetikzlibrary{arrows.meta}";
    let (mut server, uri, _, dir) = open_loaded("typing", &text(""));
    let change = |server: &mut Server, version: i64, line3: &str| {
        server.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text(line3) }] }),
        )
    };
    let settle = |server: &mut Server, version: i64| loop {
        let msg = server.published();
        if msg["params"]["version"] == version {
            return msg["params"]["diagnostics"].clone();
        }
    };
    let mut version = 1;
    for n in 1..=typed.len() {
        version += 1;
        change(&mut server, version, &typed[..n]);
        if matches!(n, 4 | 6 | 13) {
            settle(&mut server, version);
        }
    }
    let last = settle(&mut server, version);
    server.shutdown();
    let (_, _, fresh, dir2) = open_loaded("typing-fresh", &text(typed));
    let messages = |d: &Value| d.as_array().unwrap().iter().map(|d| d["message"].clone()).collect::<Vec<_>>();
    assert_eq!(messages(&last), messages(&fresh["params"]["diagnostics"]));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

/// A mistake typed into an open document and taken back leaves what was published when it was opened, and
/// while it stands the editor shows what it shows for the same text just opened. Each run says how much of the
/// document it ran, never more than all of it.
/// Guards the way of an edit through the server (the mutants of `incremental.rs` skip it): versions, debounce, kept findings.
#[test]
fn a_mistake_typed_and_taken_back_publishes_what_opening_does() {
    if !crate::support::installed() {
        return;
    }
    const TEXT: &str = "\\documentclass{article}\n\\usepackage{amsmath}\n\\newcommand\\norm[1]{\\lVert #1\\rVert}\n\\begin{document}\n\\section{One}\\label{one}\n\
        See \\ref{one} for $\\norm{x}$.\nA second line of it.\n\n\\begin{align}\n  a &= b\\label{eq}\n\\end{align}\nThen \\eqref{eq}.\n\\end{document}\n";
    let mistakes = [
        ("\\ref{one}", "\\ref{ones}"),
        ("$\\norm{x}$", "$\\norm{x}"),
        ("\\end{align}", ""),
        ("\\usepackage{amsmath}\n", ""),
        ("second line", "second\\undefined line"),
        ("\\label{eq}", "\\label{one}"),
    ];
    let shown = |published: &Value| {
        let rows = published["params"]["diagnostics"].as_array().unwrap().clone();
        let mut rows: Vec<String> =
            rows.iter().map(|d| format!("{} {} {}", d["range"], d["code"], d["message"])).collect();
        rows.sort();
        rows
    };
    let (mut server, uri, opened, dir) = open_loaded("mistakes", TEXT);
    let opened = shown(&opened);
    let mut version = 1;
    let mut show = |server: &mut Server, text: &str| {
        version += 1;
        server.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text }] }),
        );
        loop {
            let msg = server.read();
            if msg["method"] == "satex/runInfo" {
                let (ran, all) = (msg["params"]["ranSteps"].as_u64(), msg["params"]["steps"].as_u64());
                assert!(ran <= all, "ran {ran:?} of {all:?} steps");
            }
            if msg["method"] == "textDocument/publishDiagnostics"
                && !provisional(&msg)
                && msg["params"]["version"] == version
            {
                break shown(&msg);
            }
        }
    };
    for (n, (from, to)) in mistakes.into_iter().enumerate() {
        let text = TEXT.replacen(from, to, 1);
        assert_ne!(text, TEXT);
        let typed = show(&mut server, &text);
        let (other, _, fresh, fresh_dir) = open_loaded(&format!("mistakes-{n}"), &text);
        other.shutdown();
        let _ = std::fs::remove_dir_all(&fresh_dir);
        assert_eq!(typed, shown(&fresh), "{from:?} becomes {to:?}");
        assert_eq!(show(&mut server, TEXT), opened, "{from:?} becomes {to:?}, and back");
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// An edit taken back asks for what was just computed, so no step runs again, and the answer is what a
/// fresh server says of the text. An edit that changed a build file (a heading in the table of contents) is not
/// answered so: what the older run read is gone.
/// Pins the server running the whole edit again for every undo.
#[test]
fn an_edit_taken_back_runs_no_step_again() {
    if !crate::support::installed() {
        return;
    }
    let text = |word: &str| {
        format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n\\tableofcontents\n\\section{{One}}\nA {word} line, see \\ref{{x}}.\n\\end{{document}}\n"
        )
    };
    let (mut server, uri, opened, dir) = open_loaded("undo", &text("plain"));
    let mut version = 1;
    let mut show = |server: &mut Server, text: &str| {
        version += 1;
        server.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text }] }),
        );
        let mut ran = None;
        loop {
            let msg = server.read();
            if msg["method"] == "satex/runInfo" && msg["params"]["version"] == version {
                ran = msg["params"]["ranSteps"].as_u64();
            }
            if msg["method"] == "textDocument/publishDiagnostics"
                && !provisional(&msg)
                && msg["params"]["version"] == version
            {
                break (msg["params"]["diagnostics"].clone(), ran);
            }
        }
    };
    let (_, edited) = show(&mut server, &text("other"));
    assert!(edited.is_none_or(|ran| ran > 0), "the edit ran: {edited:?}");
    let (back, ran) = show(&mut server, &text("plain"));
    assert_eq!(ran, Some(0), "the edit taken back ran again");
    assert_eq!(back, opened["params"]["diagnostics"]);
    // and forth again: the run before the undo is the older one now
    assert_eq!(show(&mut server, &text("other")).1, Some(0));
    // a new heading changes the contents file the older run read: it runs
    let (_, ran) = show(&mut server, &text("plain").replace("{One}", "{Two}"));
    assert!(ran.is_some_and(|ran| ran > 0), "a new heading: {ran:?}");
    let (back, ran) = show(&mut server, &text("plain"));
    assert!(ran.is_some_and(|ran| ran > 0), "the contents changed since: {ran:?}");
    assert_eq!(back, opened["params"]["diagnostics"]);
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// In a chapter the run before the edit read the chapter's open text, which the edit changed and the undo
/// gives back. Nothing on disk changed, so the older run stands.
/// Pins the look at the disk dropping it: the run of the edit read other text than the buffer now has.
#[test]
fn an_edit_taken_back_in_an_input_runs_no_step_again() {
    if !crate::support::installed() {
        return;
    }
    const PART: &str = "A plain line.\n";
    let dir = crate::support::tmp_root().join(format!("satex-lsp-undo-input-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = "\\documentclass{article}\n\\begin{document}\n\\input{part}\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    std::fs::write(dir.join("part.tex"), PART).unwrap();
    let mut server = serve(&dir, true);
    open_file(&mut server, &dir, "main.tex");
    let (uri, _) = open_file(&mut server, &dir, "part.tex");
    let mut version = 1;
    let mut ran = |text: &str| {
        version += 1;
        server.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text }] }),
        );
        let mut ran = None;
        loop {
            let msg = server.read();
            if msg["method"] == "satex/runInfo" && msg["params"]["version"] == version {
                ran = msg["params"]["ranSteps"].as_u64();
            }
            if msg["method"] == "textDocument/publishDiagnostics"
                && !provisional(&msg)
                && msg["params"]["version"] == version
            {
                break ran;
            }
        }
    };
    assert!(ran("A plain line \\relax.\n").is_none_or(|ran| ran > 0));
    assert_eq!(ran(PART), Some(0), "the edit taken back ran again");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A stray `}` after an environment raises TeX's "Too many }'s": the LSP
/// publishes it as `satex lint` reports it, opened with it and typed in.
/// Pins a publish that dropped it.
#[test]
fn a_stray_brace_is_published() {
    let text = |brace: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage{{tikz}}\n\n\\begin{{document}}\nSome text.\n\\begin{{tikzpicture}}\n  \\draw[->] (0,0) -- (1,0);\n\\end{{tikzpicture}}{brace}\n\\end{{document}}\n"
        )
    };
    let (server, _, opened, dir) = open_loaded("stray", &text("}"));
    server.shutdown();
    assert!(opened.to_string().contains("Too many }'s"), "{opened}");
    let (mut server, uri, _, dir2) = open_loaded("stray-typed", &text(""));
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": text("}") }] }),
    );
    let typed = loop {
        let msg = server.published();
        if msg["params"]["version"] == 2 {
            break msg;
        }
    };
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
    assert!(typed.to_string().contains("Too many }'s"), "{typed}");
}

/// A TikZ option list offers the document's own styles first, with where they are defined and the comment above
/// them. Pins `\draw[` listing `myline` among TikZ's hundreds of keys with no hint it is the document's.
#[test]
fn own_tikz_styles_come_first_with_their_place_and_comment() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{tikz}\n% A thick red line.\n\\tikzset{myline/.style={thick, red}}\n\\begin{document}\n\\tikz\\draw[my] (0,0) -- (1,0);\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("own-styles", text);
    let items = complete(&mut server, &uri, 5, 13);
    let own = items.iter().find(|i| i["label"] == "myline").unwrap_or_else(|| panic!("{:?}", labels(&items)));
    assert_eq!(own["detail"], "style (defined in main.tex:4)", "{own}");
    assert!(own["documentation"]["value"].as_str().is_some_and(|d| d.starts_with("A thick red line.")), "{own}");
    assert_eq!(labels(&items)[0], "myline", "{:?}", &labels(&items)[..5.min(items.len())]);
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Words a LaTeX user can follow: `\document` is environment `document`'s own code (`\enddocument` pairs with
/// it), so a bare `\` does not offer it first. `\t`'s hover names an encoding-specific text command, not the kernel's
/// dispatch `\?-cmd \t \?\t`. Pinned: both showed kernel internals (cex3 typing sessions).
#[test]
fn completion_and_hover_speak_latex_not_kernel_internals() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\t{oo} \\\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("internals", text);
    let first: Vec<String> =
        labels(&complete(&mut server, &uri, 2, 8)).into_iter().take(8).map(str::to_string).collect();
    assert!(!first.iter().any(|l| l == "document"), "{first:?}");
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 2, "character": 1 } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(hover.contains("font encoding") && !hover.contains("-cmd"), "{hover}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// The font view of a section `title` at the `\documentclass` line.
fn font_section(server: &mut Server, uri: &str, title: &str) -> Value {
    let views = at(server, uri, "satex/view", 0, 1);
    let view = views.as_array().unwrap().iter().find(|v| v["plugin"] == "font").expect("a font view").clone();
    view["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["title"] == title)
        .unwrap_or_else(|| panic!("{view}"))
        .clone()
}

/// The item `title` of a font view section, written into `text`.
fn font_pick(text: &str, uri: &str, section: &Value, title: &str) -> String {
    let item = section["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["title"] == title)
        .unwrap_or_else(|| panic!("{section}"));
    applied(text, uri, &json!({ "changes": { uri: item["edits"] } }), &[])
}

/// The font view marks what the run set, not what a regex finds: 11pt from `\f@size` (10.95), Pagella from the
/// loaded package. A new font replaces the old one's load in place and adds the T1 encoding pdfLaTeX fonts want, and
/// a size rewrites the class's option. Pins base size and font read from the run and written through the printer,
/// the offers being the installed packages, and each offer's sample set (the preview sheet).
#[test]
fn font_view_reads_the_run_and_writes_packages() {
    let text = "\\documentclass[11pt]{article}\n\\usepackage{tgpagella}\n\\begin{document}\nText\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("font-pdf", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 3, 1);
    let sizes = font_section(&mut server, &uri, "Base size");
    let on: Vec<&Value> =
        sizes["items"].as_array().unwrap().iter().filter(|i| i["on"] == true).map(|i| &i["title"]).collect();
    assert_eq!(on, [&json!("11pt")], "{sizes}");
    assert!(font_pick(text, &uri, &sizes, "12pt").starts_with("\\documentclass[12pt]{article}\n"));
    let fonts = font_section(&mut server, &uri, "Font");
    let on: Vec<&Value> =
        fonts["items"].as_array().unwrap().iter().filter(|i| i["on"] == true).map(|i| &i["title"]).collect();
    assert_eq!(on, [&json!("TeX Gyre Pagella")], "{fonts}");
    let out = font_pick(text, &uri, &fonts, "Libertinus");
    assert!(out.contains("\\usepackage{libertinus}\n\\usepackage[T1]{fontenc}\n\\begin{document}"), "{out}");
    assert!(!out.contains("tgpagella"), "{out}");
    // a sans main font: its package and the default family
    let out = font_pick(text, &uri, &fonts, "TeX Gyre Heros");
    assert!(
        out.contains("\\usepackage{tgheros}") && out.contains("\\renewcommand{\\familydefault}{\\sfdefault}"),
        "{out}"
    );
    // pdfLaTeX offers the installed packages, those with no OpenType counterpart too
    let titles = |s: &Value| s["items"].as_array().unwrap().iter().map(|i| i["title"].clone()).collect::<Vec<_>>();
    if crate::support::installed() {
        assert!(titles(&fonts).contains(&json!("Kp Fonts")), "{fonts}");
    }
    // each offer's sample, set by TeX in the background: a later view has it
    if crate::support::installed() && std::process::Command::new("dvisvgm").arg("--version").output().is_ok() {
        let sampled = crate::support::poll(std::time::Duration::from_secs(60), || {
            let fonts = font_section(&mut server, &uri, "Font");
            let item = fonts["items"].as_array().unwrap().iter().find(|i| i["title"] == "Libertinus").cloned();
            item.is_some_and(|i| i["svg"].as_str().is_some_and(|s| s.starts_with("<svg") && s.contains("<path")))
        });
        assert!(sampled, "no sample of Libertinus");
    }
    // the same choices as code actions on the class line, the current ones left out
    let actions = at(&mut server, &uri, "textDocument/codeAction", 0, 1);
    let titles: Vec<&str> = actions.as_array().unwrap().iter().filter_map(|a| a["title"].as_str()).collect();
    assert!(titles.contains(&"Font: Libertinus") && titles.contains(&"Base size: 10pt"), "{titles:?}");
    assert!(!titles.contains(&"Base size: 11pt"), "{titles:?}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The font view's math fonts come from the installation: on pdfLaTeX the packages declaring math symbol fonts
/// (newtxmath, eulervm), loaded beside the document's (a text font's package stays). With unicode-math, OpenType
/// fonts with a `MATH` table, one per family, written as `\setmathfont`. Pins the playground's math Font ▸ Custom…
/// (user 2026-11-25).
#[test]
fn font_view_offers_the_installation_s_math_fonts() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{lmodern}\n\\usepackage{eulervm}\n\\begin{document}\n$x$\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("font-math", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 4, 1);
    let math = font_section(&mut server, &uri, "Math font");
    let titles: Vec<&str> = math["items"].as_array().unwrap().iter().filter_map(|i| i["title"].as_str()).collect();
    assert!(titles.contains(&"newtxmath") && titles.contains(&"eulervm"), "{titles:?}");
    assert!(!titles.contains(&"amsmath") && !titles.contains(&"article"), "no package without math fonts: {titles:?}");
    let on: Vec<&Value> =
        math["items"].as_array().unwrap().iter().filter(|i| i["on"] == true).map(|i| &i["title"]).collect();
    assert_eq!(on, [&json!("eulervm")], "{math}");
    let out = font_pick(text, &uri, &math, "newtxmath");
    assert!(out.contains("\\usepackage{lmodern}") && out.contains("\\usepackage{newtxmath}"), "{out}");
    assert!(!out.contains("fontenc"), "a math font wants no text encoding: {out}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    let text = "% !TeX program = lualatex\n\\documentclass{article}\n\\usepackage{unicode-math}\n\\setmathfont{latinmodern-math.otf}\n\\begin{document}\n$x$\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("font-math-otf", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 5, 1);
    let views = at(&mut server, &uri, "satex/view", 1, 1);
    let view = views.as_array().unwrap().iter().find(|v| v["plugin"] == "font").expect("a font view").clone();
    let math = view["sections"].as_array().unwrap().iter().find(|s| s["title"] == "Math font").expect("math").clone();
    let items = math["items"].as_array().unwrap();
    let on: Vec<&Value> = items.iter().filter(|i| i["on"] == true).map(|i| &i["title"]).collect();
    assert_eq!(on, [&json!("Latin Modern Math")], "{math}");
    let stix = items.iter().find(|i| i["title"] == "STIX Two Math").expect("STIX Two Math");
    // the font's file as this installation names it (TeX Live 2019 ships `STIX2Math.otf`)
    let file = ["STIXTwoMath-Regular.otf", "STIX2Math.otf"]
        .into_iter()
        .find(|f| crate::support::installed_file_has(f, ""))
        .expect("STIX Two Math installed");
    let set = format!("\\setmathfont{{{file}}}");
    assert_eq!(stix["detail"], set.as_str(), "{stix}");
    assert!(!items.iter().any(|i| i["title"] == "newtxmath"), "unicode-math sets OpenType fonts: {math}");
    let out = font_pick(text, &uri, &math, "STIX Two Math");
    assert!(out.contains(&format!("{set}\n")) && !out.contains("latinmodern-math"), "{out}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// KOMA-Script takes the size as `fontsize=`, LuaLaTeX a font as fontspec's `\setmainfont`: the current font is
/// the run's main family (`LibertinusSerif(0)`) and the new one edits that call. `enabled: false` removes lens and
/// view.
#[test]
fn font_view_koma_and_fontspec() {
    let text = "% !TeX program = lualatex\n\\documentclass{scrartcl}\n\\usepackage{fontspec}\n\\setmainfont{Libertinus Serif}\n\\begin{document}\nText\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("font-lua", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 5, 1);
    let views = at(&mut server, &uri, "satex/view", 1, 1);
    let view = views.as_array().unwrap().iter().find(|v| v["plugin"] == "font").expect("a font view").clone();
    let section = |t: &str| view["sections"].as_array().unwrap().iter().find(|s| s["title"] == t).unwrap().clone();
    let (sizes, fonts) = (section("Base size"), section("Font"));
    let on = |s: &Value| s["items"].as_array().unwrap().iter().find(|i| i["on"] == true).map(|i| i["title"].clone());
    assert_eq!(on(&fonts), Some(json!("Libertinus")), "{fonts}");
    assert_eq!(on(&sizes), Some(json!("11pt")), "KOMA-Script's default: {sizes}");
    assert!(font_pick(text, &uri, &sizes, "12pt").contains("\\documentclass[fontsize=12pt]{scrartcl}"));
    let out = font_pick(text, &uri, &fonts, "TeX Gyre Pagella");
    assert!(out.contains("\\setmainfont{TeX Gyre Pagella}\n") && !out.contains("Libertinus"), "{out}");
    // fontspec offers fonts by name: a pdfLaTeX-only package is none
    assert!(!fonts["items"].as_array().unwrap().iter().any(|i| i["title"] == "Kp Fonts"), "{fonts}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    let (mut server, uri, dir) = open_set("font-off", text, &["type_plugins.font.enabled=false"]);
    let _ = at(&mut server, &uri, "textDocument/hover", 5, 1);
    let views = at(&mut server, &uri, "satex/view", 1, 1);
    assert!(!views.as_array().unwrap().iter().any(|v| v["plugin"] == "font"), "{views}");
    let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
    assert!(!server.response(id)["result"].to_string().contains("Font and size"));
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// What the printer writes reuses the document's commands, decided by run facts: an inserted `TinyNet`, the whole
/// body of `\model`, becomes `\model` only where plain text leads back to a character the run typeset as word prose
/// (a sentence, `\textbf`'s argument). It stays in verbatim, a URL (typewriter), math, a comment, an argument the run
/// never typeset (`\label`), and where it already stood. Pins the source-shape scan that rewrote all of these.
#[test]
fn printer_writes_the_documents_macros() {
    let lines = [
        "We use Old here.",
        "\\textbf{Bold Old here}.",
        "\\url{a Old b}",
        "\\verb|a Old b|",
        "$a Old b$",
        "% a Old b",
        "\\label{a Old b}",
        "\\drop{a Old b}",
        "\\begin{verbatim}\na Old b\n\\end{verbatim}",
        "TinyNet and Old.",
    ];
    let text = format!(
        "\\documentclass{{article}}\n\\usepackage{{url}}\n\\newcommand{{\\model}}{{TinyNet}}\n\\newcommand{{\\drop}}[1]{{}}\n\\begin{{document}}\n{}\n\\end{{document}}\n",
        lines.join("\n\n")
    );
    let (mut server, uri, dir) = open_set("writing-macros", &text, &["conventions.writing.macros=true"]);
    let _ = at(&mut server, &uri, "textDocument/hover", 5, 1);
    let line = |l: usize, c: usize| json!({ "line": l, "character": c });
    // each `Old` written as `TinyNet` (on the last line the edit spans the `TinyNet` before it
    // too): the line it then reads as
    let mut written = Vec::new();
    for (l, src) in text.lines().enumerate().filter(|(_, l)| l.contains("Old")) {
        let end = src.find("Old").unwrap() + 3;
        let start = if src.starts_with("TinyNet") { 0 } else { end - 3 };
        let (was, body) = (&src[start..end], src[start..end].replace("Old", "TinyNet"));
        let node = json!({ "kind": "text", "range": { "start": line(l, start), "end": line(l, end) }, "text": was, "body_at": [0, was.len()], "body": body });
        let id = server.request(
            "satex/dialogApply",
            json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": [node] }),
        );
        let out = server.response(id)["result"].clone();
        let all = applied(&text, &uri, &json!({ "changes": { uri.clone(): out["edits"] } }), &[]);
        written.push(all.lines().nth(l).unwrap().to_string());
    }
    let want = [
        "We use \\model{} here.",
        "\\textbf{Bold \\model{} here}.",
        "\\url{a TinyNet b}",
        "\\verb|a TinyNet b|",
        "$a TinyNet b$",
        "% a TinyNet b",
        "\\label{a TinyNet b}",
        "\\drop{a TinyNet b}",
        "a TinyNet b",
        "TinyNet and \\model.",
    ];
    assert_eq!(written, want);
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    // off by default
    let (mut server, uri, dir) = open_set("writing-macros-off", &text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 5, 1);
    let node = json!({ "kind": "text", "range": { "start": line(5, 7), "end": line(5, 10) }, "text": "Old", "body_at": [0, 3], "body": "TinyNet" });
    let id = server
        .request("satex/dialogApply", json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": [node] }));
    let out = server.response(id)["result"].clone();
    assert_eq!(out["edits"][0]["newText"], "TinyNet", "{out}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A command with a letter beyond ASCII is written back too.
#[test]
fn printer_writes_macros_beyond_ascii() {
    let text = "\\documentclass{article}\n\\newcommand{\\Stadt}{Universität Ulm}\n\\begin{document}\nIn Old we are.\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("writing-umlaut", text, &["conventions.writing.macros=true"]);
    let _ = at(&mut server, &uri, "textDocument/hover", 3, 1);
    let line = |c: usize| json!({ "line": 3, "character": c });
    let node = json!({ "kind": "text", "range": { "start": line(3), "end": line(6) }, "text": "Old", "body_at": [0, 3], "body": "Universität Ulm" });
    let id = server
        .request("satex/dialogApply", json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": [node] }));
    let out = server.response(id)["result"].clone();
    assert_eq!(out["edits"][0]["newText"], "\\Stadt{}", "{out}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A written call that then stands a second time gets a note offering to extract it, a short
/// one or one standing once does not. Pins widgets duplicating a snippet without a word.
#[test]
fn printer_notes_a_written_repeat() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\textbf{Important result}\nOld\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("writing-repeat", text, &[]);
    let _ = at(&mut server, &uri, "textDocument/hover", 3, 1);
    let print = |server: &mut Server, body: &str| {
        let line = |l: u32, c: u32| json!({ "line": l, "character": c });
        let node = json!({ "kind": "text", "range": { "start": line(3, 0), "end": line(3, 3) }, "text": "Old", "body_at": [0, 3], "body": body });
        let id = server.request(
            "satex/dialogApply",
            json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": [node] }),
        );
        server.response(id)["result"]["notes"].clone()
    };
    let notes = print(&mut server, "\\textbf{Important result} again");
    assert!(notes.to_string().contains("`\\\\textbf{Important result}` now stands 2 times"), "{notes}");
    assert_eq!(print(&mut server, "\\textbf{Other result} once"), json!([]));
    assert_eq!(print(&mut server, "\\emph{x} \\emph{x}"), json!([]), "shorter than repeat_min");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Closing a buffer without saving discards its text, so runs of documents reading the file read the disk again.
/// Bug pinned: the overlay kept the closed buffer, so `\foo` stayed defined by text the editor had thrown away and a
/// fresh run's finding went missing.
#[test]
fn closing_an_unsaved_buffer_reads_the_file_from_disk_again() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-close-unsaved-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = "\\documentclass{article}\n\\input{chap}\n\\begin{document}\n\\foo\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    std::fs::write(dir.join("chap.tex"), "% nothing yet\n").unwrap();
    let mut server = serve(&dir, true);
    let (uri, first) = open_file(&mut server, &dir, "main.tex");
    let undefined = |p: &Value| p["params"]["diagnostics"].to_string().contains("\\\\foo");
    assert!(undefined(&first), "{first}");
    let chap = fixture_uri(&dir.join("chap.tex"));
    open_file(&mut server, &dir, "chap.tex");
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": chap, "version": 2 }, "contentChanges": [{ "text": "\\def\\foo{}\n" }] }),
    );
    // the trials of the run before may publish it once more, for the text before
    let main_until = |server: &mut Server, wanted: bool| loop {
        let p = server.published();
        if p["params"]["uri"] == uri && undefined(&p) == wanted {
            return;
        }
    };
    // the unsaved buffer defines `\foo`
    main_until(&mut server, false);
    server.notify("textDocument/didClose", json!({ "textDocument": { "uri": chap } }));
    // the disk's chap.tex defines nothing
    main_until(&mut server, true);
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A document closed and reopened with the same text gets its diagnostics again, even when the run is the kept
/// one. Bug pinned: the kept-run path republished only diagnostics it had sent before, and close dropped them.
#[test]
fn a_reopened_document_gets_its_diagnostics_again() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\foo\n\\end{document}\n";
    let (mut server, uri, first, dir) = open_loaded("reopen-same", text);
    assert!(first["params"]["diagnostics"].to_string().contains("\\\\foo"), "{first}");
    server.notify("textDocument/didClose", json!({ "textDocument": { "uri": uri } }));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 2, "text": text } }),
    );
    assert_eq!(server.published()["params"]["diagnostics"], json!([]), "a closed file shows none");
    let again = server.published();
    assert_eq!(again["params"]["version"], 2, "{again}");
    assert_eq!(again["params"]["diagnostics"], first["params"]["diagnostics"]);
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A finished run kept for the open texts stands only while the files it read from disk stand. Bug pinned: the run
/// memo keyed by open texts alone: `chap.tex` lost `\def\foo{}` on disk and the reopened document got the old run,
/// missing the `\foo` finding a fresh run reports.
#[test]
fn a_kept_run_reads_a_file_changed_on_disk_again() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-kept-disk-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = "\\documentclass{article}\n\\input{chap}\n\\begin{document}\n\\foo\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    std::fs::write(dir.join("chap.tex"), "\\def\\foo{}\n").unwrap();
    let mut server = serve(&dir, true);
    let (uri, first) = open_file(&mut server, &dir, "main.tex");
    let undefined = |p: &Value| p["params"]["diagnostics"].to_string().contains("\\\\foo");
    assert!(!undefined(&first), "{first}");
    std::fs::write(dir.join("chap.tex"), "% gone\n").unwrap();
    server.notify("textDocument/didClose", json!({ "textDocument": { "uri": uri } }));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 2, "text": main } }),
    );
    let again = server.published();
    assert!(undefined(&again), "chap.tex on disk no longer defines \\foo: {again}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A run that looked for a file and did not find it stands only while the file stays missing. Bug pinned: the kept
/// run checked only files it read, so `chap.tex` appearing with `\def\foo{}` left the old run, whose `\IfFileExists`
/// took the missing branch.
#[test]
fn a_kept_run_looks_again_for_a_file_now_there() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-kept-absent-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = "\\documentclass{article}\n\\IfFileExists{chap.tex}{\\input{chap}}{}\n\\begin{document}\n\\foo\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    let mut server = serve(&dir, true);
    let (uri, first) = open_file(&mut server, &dir, "main.tex");
    let undefined = |p: &Value| p["params"]["diagnostics"].to_string().contains("\\\\foo");
    assert!(undefined(&first), "{first}");
    std::fs::write(dir.join("chap.tex"), "\\def\\foo{}\n").unwrap();
    server.notify("textDocument/didClose", json!({ "textDocument": { "uri": uri } }));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 2, "text": main } }),
    );
    let again = server.published();
    assert!(!undefined(&again), "chap.tex now defines \\foo: {again}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A reopen with nothing changed, the open texts nor the files
/// read from disk, gets the kept run back: checking the reads costs a stat
/// per file, no analysis. Pins the check of the reads rerunning every reopen.
#[test]
fn an_unchanged_reopen_runs_nothing() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-kept-same-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = "\\documentclass{article}\n\\input{chap}\n\\begin{document}\n\\foo\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    std::fs::write(dir.join("chap.tex"), "\\def\\foo{}\n").unwrap();
    let mut server = serve(&dir, true);
    let (uri, _) = open_file(&mut server, &dir, "main.tex");
    server.notify("textDocument/didClose", json!({ "textDocument": { "uri": uri } }));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 2, "text": main } }),
    );
    // A run sends `satex/runInfo` before its diagnostics, the kept one none.
    let ran = loop {
        let msg = server.read();
        match msg.get("method").and_then(Value::as_str) {
            Some("satex/runInfo") => break true,
            Some("textDocument/publishDiagnostics") if !provisional(&msg) => break false,
            _ => {}
        }
    };
    assert!(!ran, "nothing changed, yet the reopen ran again");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// An open file the document stops reading (its `\input` is commented out) is no longer that run's: it runs again
/// as no root's, as a fresh server sees it. Bug pinned: the file kept the findings of the last run that read it, a
/// stale set no fresh run publishes.
#[test]
fn an_open_file_the_document_stops_reading_runs_again() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-unread-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = "\\documentclass{article}\n\\begin{document}\n\\input{chap}\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    std::fs::write(dir.join("chap.tex"), "Some text.\n").unwrap();
    let mut server = serve(&dir, true);
    let (uri, _) = open_file(&mut server, &dir, "main.tex");
    let chap = fixture_uri(&dir.join("chap.tex"));
    let (_, read) = open_file(&mut server, &dir, "chap.tex");
    let unreachable = |p: &Value| p["params"]["diagnostics"].to_string().contains("unreachable-file");
    assert!(!unreachable(&read), "{read}");
    let commented = main.replace("\\input{chap}", "%\\input{chap}");
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": commented }] }),
    );
    let after = loop {
        let p = server.published();
        if p["params"]["uri"] == chap {
            break p;
        }
    };
    assert!(unreachable(&after), "no root reads chap.tex now: {after}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A chapter's root that read it before and stops at a budget this time (a long loop before `\input{chap}`) still
/// owns the chapter. Bug pinned: the session ran the chapter alone in a made-up document without `.aux` and published
/// a certain undefined reference for `\ref{sec:a}` (lspsync).
#[test]
fn a_chapter_whose_root_stopped_at_a_budget_keeps_its_root() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-stopped-root-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main =
        "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{sec:a}\n\\input{chap}\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    std::fs::write(dir.join("chap.tex"), "See \\ref{sec:a}.\n").unwrap();
    let mut server = Server::start_with(
        &crate::support::test_cache(),
        &dir,
        &["--set", "limits.seconds=0", "--set", "limits.steps=40000000"],
    );
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    let (uri, first) = open_file(&mut server, &dir, "main.tex");
    assert!(!first["params"]["diagnostics"].to_string().contains("budget"), "the root runs to its end: {first}");
    let chap = fixture_uri(&dir.join("chap.tex"));
    let text = "See \\ref{sec:a}.\n";
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": chap, "languageId": "tex", "version": 1, "text": text } }),
    );
    let undefined = |p: &Value| p["params"]["diagnostics"].to_string().contains("undefined-reference");
    loop {
        let p = server.published();
        if p["params"]["uri"] == chap {
            assert!(!undefined(&p), "{p}");
            break;
        }
    }
    let slow = main.replace(
        "\\input{chap}",
        "\\count255=0 \\loop\\advance\\count255 1 \\ifnum\\count255<1000000000 \\repeat\n\\input{chap}",
    );
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": slow }] }),
    );
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": chap, "version": 2 }, "contentChanges": [{ "text": "See  \\ref{sec:a}.\n" }] }),
    );
    let id = server.request("textDocument/documentSymbol", json!({ "textDocument": { "uri": chap } }));
    loop {
        let msg = server.read();
        if msg.get("id").and_then(Value::as_i64) == Some(id) {
            break;
        }
        let chap_set = msg["method"] == "textDocument/publishDiagnostics" && msg["params"]["uri"] == chap;
        assert!(!chap_set || !undefined(&msg), "the chapter is not run alone: {msg}");
    }
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A file no root reads runs inside a root, read where the root's preamble ends, so that run's findings of the root
/// are not the root's. Bug pinned: the run published them for the root too: `loose.tex` defines `\foo` there, and the
/// root's undefined `\foo` went missing.
#[test]
fn a_file_no_root_reads_publishes_only_its_own_findings() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-orphan-own-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = "\\documentclass{article}\n\\begin{document}\n\\foo\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    std::fs::write(dir.join("loose.tex"), "\\gdef\\foo{}\n").unwrap();
    let mut server = serve(&dir, true);
    let (uri, first) = open_file(&mut server, &dir, "main.tex");
    let undefined = |p: &Value| p["params"]["diagnostics"].to_string().contains("\\\\foo");
    assert!(undefined(&first), "{first}");
    let loose = fixture_uri(&dir.join("loose.tex"));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": loose, "languageId": "tex", "version": 1, "text": "\\gdef\\foo{}\n" } }),
    );
    loop {
        let p = server.published();
        assert!(p["params"]["uri"] != uri || undefined(&p), "the root's findings come from its own run: {p}");
        if p["params"]["uri"] == loose {
            break;
        }
    }
    // the rest of that run's publishes come before the answer to a later request
    let id = server.request("textDocument/documentSymbol", json!({ "textDocument": { "uri": uri } }));
    loop {
        let msg = server.read();
        if msg.get("id").and_then(Value::as_i64) == Some(id) {
            break;
        }
        let main_set = msg["method"] == "textDocument/publishDiagnostics" && msg["params"]["uri"] == uri;
        assert!(!main_set || undefined(&msg), "the root's findings come from its own run: {msg}");
    }
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The editor's build runs bibtex again when an open `.bib` changes, as latexmk does: an entry removed there
/// leaves its `\cite` undefined. Bug pinned: the build kept the last `.bbl`, so the session reported the new entry
/// uncited but not `knuth` undefined, which a fresh `satex lint` reports.
#[test]
fn an_entry_removed_from_an_open_bib_file_leaves_its_citation_undefined() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-bib-edit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = "\\documentclass{article}\n\\begin{document}\nSee \\cite{knuth}.\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n";
    let bib = "@book{knuth, author={D. Knuth}, title={T}, year={1984}}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    std::fs::write(dir.join("refs.bib"), bib).unwrap();
    let mut server = serve(&dir, true);
    let (uri, first) = open_file(&mut server, &dir, "main.tex");
    let undefined = |p: &Value| p["params"]["diagnostics"].to_string().contains("undefined-citation");
    assert!(!undefined(&first), "{first}");
    let refs = fixture_uri(&dir.join("refs.bib"));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": refs, "languageId": "bibtex", "version": 1, "text": bib } }),
    );
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": refs, "version": 2 }, "contentChanges": [{ "text": bib.replace("knuth", "lamport") }] }),
    );
    // the first set of main that sees the new entry (uncited) is of the edited `.bib`
    let after = loop {
        let p = server.published();
        if p["params"]["uri"] == uri && p["params"]["diagnostics"].to_string().contains("uncited-bibliography-entry") {
            break p;
        }
    };
    assert!(undefined(&after), "no entry knuth in refs.bib: {after}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// An `\include` commented out no longer brings its chapter's `.aux` in, so a reference to a label there is
/// undefined, as a fresh `satex lint` says. Bug pinned: the build kept the last build's files, so the label stayed
/// defined (big40: 32 undefined references missing).
#[test]
fn an_include_commented_out_leaves_its_labels_undefined() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-include-off-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = "\\documentclass{article}\n\\begin{document}\nSee \\ref{sec:ch}.\n\\include{ch}\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    std::fs::write(dir.join("ch.tex"), "\\section{Ch}\\label{sec:ch}\n").unwrap();
    let mut server = serve(&dir, true);
    let (uri, first) = open_file(&mut server, &dir, "main.tex");
    let undefined = |p: &Value| p["params"]["diagnostics"].to_string().contains("undefined-reference");
    assert!(!undefined(&first), "{first}");
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": main.replace("\\include", "%\\include") }] }),
    );
    let after = loop {
        let p = server.published();
        if p["params"]["uri"] == uri {
            break p;
        }
    };
    assert!(undefined(&after), "ch.tex is no longer included: {after}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A definition history names the `\let` copy a package keeps of the meaning it replaces, whether the package ran
/// or was replayed from its cache. Bug pinned: the copy was found by pointer identity only, so a fresh server's hover
/// of `\maketitle` lost "saves the old meaning as `\HyOrg@maketitle`".
#[test]
fn a_definition_history_names_the_saved_copy_from_a_cached_package() {
    let text = "\\documentclass{article}\n\\usepackage{hyperref}\n\\begin{document}\n\\maketitle\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("saved-copy", text);
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 3, "character": 2 } }),
    );
    let hover = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(hover.contains("saves the old meaning as `\\HyOrg@maketitle`"), "{hover}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// In the page's server (`satex lsp --lines`, the browser's one thread) a question about the text gives way to a
/// newer text. Pins `probe::abandonable`: a scope query of a replaced text answers `null` (begun, it would unwind at
/// its next pause and hold the next keystroke's run up to 0.3 s), and the same query after the newest text's run
/// answers in full.
#[test]
fn a_question_gives_way_to_a_newer_text_in_the_page_server() {
    let dir = crate::support::tmp_root().join("lsp-abandoned-question");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.tex");
    let text = |word: &str| format!("\\def\\greet{{{word}}}\n\\greet\n\\bye\n");
    std::fs::write(&main, text("hi")).unwrap();
    let mut child = crate::support::satex()
        .args(["lsp", "--lines", "--no-packages", "--no-classes", "--set", "load.format=false"])
        .args(["--set", "texmf.kpsewhich=false"])
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("satex lsp --lines starts");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    // one JSON array of replies per line sent, after its status lines
    let mut replies = || loop {
        let mut line = String::new();
        assert!(stdout.read_line(&mut line).unwrap() > 0, "the server ended");
        if let Ok(Value::Array(out)) = serde_json::from_str::<Value>(&line) {
            return out;
        }
    };
    let uri = format!("file://{}", main.display());
    let lines = |messages: &[Value]| messages.iter().map(|m| format!("{m}\n")).collect::<String>();
    let query = |id: i64| {
        let arguments = json!([{ "file": main.display().to_string(), "queries": [{ "type": "scope", "all": true }] }]);
        json!({ "jsonrpc": "2.0", "id": id, "method": "workspace/executeCommand", "params": { "command": "satex/query", "arguments": arguments } })
    };
    let open = json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": { "textDocument": { "uri": uri, "languageId": "latex", "version": 1, "text": text("hi") } } });
    let analyze = json!({ "jsonrpc": "2.0", "method": "satex/analyze", "params": { "first": uri } });
    let change = |version: i64, word: &str| json!({ "jsonrpc": "2.0", "method": "textDocument/didChange", "params": { "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text(word) }] } });
    stdin
        .write_all(
            lines(&[
                json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "capabilities": {} } }),
                open,
                analyze.clone(),
            ])
            .as_bytes(),
        )
        .unwrap();
    stdin.flush().unwrap();
    (0..3).for_each(|_| _ = replies());
    // an edit's run, a question about its text and a newer text, sent together: the newer text is
    // counted while the run goes (and stops it), so the question is stale before it is taken
    stdin.write_all(lines(&[change(2, "ho"), analyze.clone(), query(2), change(3, "hu")]).as_bytes()).unwrap();
    stdin.flush().unwrap();
    (0..2).for_each(|_| _ = replies());
    let abandoned = replies();
    let answer = |out: &[Value], id: i64| out.iter().find(|m| m["id"] == id).map(|m| m["result"].clone());
    assert_eq!(answer(&abandoned, 2), Some(Value::Null), "{abandoned:?}");
    replies();
    stdin.write_all(lines(&[analyze, query(3)]).as_bytes()).unwrap();
    stdin.flush().unwrap();
    replies();
    let full = answer(&replies(), 3).unwrap_or_default();
    let records = full[0]["records"].as_array().map_or(0, Vec::len);
    assert!(records > 0, "{full}");
    drop(stdin);
    let _ = child.wait();
    std::fs::remove_dir_all(dir).ok();
}

/// The shape beside a command's name and its snippet, for the `completion` items of each line of `text`
/// that ends in a name typed (`\\secti`): the label's item's `labelDetails.detail` and `insertText`.
fn shapes_of(tag: &str, text: &str, labels: &[&str]) -> Vec<(String, String)> {
    let (mut server, uri, dir) = open_set(tag, text, &[]);
    let lines: Vec<&str> = text.lines().collect();
    let found = labels
        .iter()
        .map(|label| {
            let line = lines.iter().position(|l| l.starts_with('\\') && label.starts_with(&l[1..]) && l.len() > 2);
            let line = line.unwrap_or_else(|| panic!("a line typing {label}"));
            let items = complete(&mut server, &uri, line as u32, lines[line].len() as u32);
            let item = items.iter().find(|i| i["label"] == *label).unwrap_or_else(|| panic!("{label} offered"));
            let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
            (text(&item["labelDetails"]["detail"]), text(&item["insertText"]))
        })
        .collect();
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
    found
}

/// `\\section` reads its `*`, `[…]` and `{…}` only later, through `\\@startsection`, `\\secdef` and `\\@dblarg`:
/// its item shows that whole shape and writes the braces with the caret inside. Bug pinned: the signature came from
/// the macro's own empty parameter text, so `\\section` came bare while `\\sectionmark{⟨arg⟩}` had one (screenshot of
/// 2026-11-21).
#[test]
fn sectioning_items_carry_star_optional_and_title() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\secti\n\\subsecti\n\\end{document}\n";
    let found = shapes_of("shape-section", text, &["section", "subsection"]);
    for ((signature, snippet), label) in found.iter().zip(["section", "subsection"]) {
        assert_eq!(signature, "*[⟨options⟩]{⟨arg⟩}", "{label}");
        assert_eq!(snippet, &format!("{label}{{${{1:arg}}}}$0"), "{label}");
    }
}

/// graphicx's `\\includegraphics` takes a star and two optional arguments (keys, or graphics' lower-left/upper-right
/// pair) before its file: all shown, and the snippet writes the file argument, named by its role in the run. Bug
/// pinned: the optional items were lost with the hand-off to `\\Gin@ii`.
#[test]
fn includegraphics_item_carries_its_optional_arguments() {
    let text = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\includegr\n\\end{document}\n";
    let found = shapes_of("shape-graphics", text, &["includegraphics"]);
    let (signature, snippet) = &found[0];
    assert!(signature.starts_with("*[⟨options⟩][⟨options⟩]{⟨") && signature.matches('{').count() == 1, "{signature}");
    assert!(snippet.starts_with("includegraphics{${1:") && !snippet.contains('['), "{snippet}");
}

/// An ltcmd command's arguments show each kind in its own brackets: `s O{…} m d() r<>` is
/// `*[⟨options⟩]{⟨arg⟩}(⟨arg⟩)<⟨arg⟩>`, and the snippet writes the mandatory and required delimited ones. Bug pinned:
/// the probe took `d()`'s `(` for a flag (`t(`), since alone it reads to the text's end.
#[test]
fn document_command_items_carry_their_delimiters() {
    if !crate::support::kernel_has("\\NewDocumentCommand") {
        return;
    }
    let text = "\\documentclass{article}\n\\NewDocumentCommand\\qx{s O{d} m d() r<>}{#3}\n\\begin{document}\n\\qx\n\\end{document}\n";
    let found = shapes_of("shape-ltcmd", text, &["qx"]);
    assert_eq!(found[0], ("*[⟨options⟩]{⟨arg⟩}(⟨arg⟩)<⟨arg⟩>".to_string(), "qx{${1:arg}}<${2:arg}>$0".to_string()));
}

/// A `\\def` with delimiters reads exactly its parameter text: the item shows `(⟨arg⟩,⟨arg⟩)` and writes the
/// parentheses and comma, a tab stop per argument. Bug pinned: a delimited usage had no signature and the snippet
/// was `pt{$1}{$2}`, braces the macro never reads.
#[test]
fn delimited_def_items_write_their_delimiters() {
    let text = "\\documentclass{article}\n\\def\\pt(#1,#2){#1#2}\n\\begin{document}\n\\pt\n\\end{document}\n";
    let found = shapes_of("shape-def", text, &["pt"]);
    assert_eq!(found[0], ("(⟨arg⟩,⟨arg⟩)".to_string(), "pt(${1:arg},${2:arg})$0".to_string()));
}

/// `\\caption` outside a float errors and gobbles its arguments, so a probe at the run's end sees it read nothing,
/// while inside a figure it reads `[…]{…}`. Its item should show that shape. Red (owner complshape): the probe's
/// environments (`candidate_environments`, by call-graph overlap) never include `figure`, and the observed call
/// shape ends at `\\refstepcounter`'s definition (`Machine::define` calls `finish_shape`) before `\\@dblarg` reads.
#[test]
fn caption_item_carries_its_shape() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\begin{figure}\\caption[s]{x}\\end{figure}\n\\capti\n\\end{document}\n";
    let found = shapes_of("shape-caption", text, &["caption"]);
    assert_eq!(found[0].0, "[⟨options⟩]{⟨arg⟩}");
}

/// The class dialog offers what the class's code declares (`\DeclareOption`), says the version its file gives, and
/// shows the header line the snapshot printer writes. Written, the class runs with the option. Pins the round trip
/// options in, header line out, class seeing them (crates/editor/src/lsp/plugins/class.rs).
#[test]
fn class_options_round_trip() {
    if !crate::support::installed() {
        return;
    }
    let cls = "\\ProvidesClass{demo}[2026/01/01 v1.0 a demo class]\n\\newif\\ifdemo@review\n\
               \\DeclareOption{review}{\\demo@reviewtrue}\n\\DeclareOption{anonymous}{}\n\\ProcessOptions\\relax\n\
               \\LoadClass{article}\n\\ifdemo@review\\def\\demostate{under review}\\else\\def\\demostate{final}\\fi\n";
    let text = "\\documentclass{demo}\n\\begin{document}\nText\n\\end{document}\n";
    let (mut server, uri, dir) = open_with("class-options", text, &[("demo.cls", cls)], &[]);
    let views = at(&mut server, &uri, "satex/view", 0, 2);
    let v = views.as_array().unwrap().iter().find(|v| v["plugin"] == "class").expect("a class view").clone();
    let s = &v["sections"][1];
    let offered: Vec<&str> = s["offered"].as_array().unwrap().iter().filter_map(|o| o["name"].as_str()).collect();
    assert!(offered.contains(&"review") && offered.contains(&"anonymous"), "{offered:?}");
    assert!(v["sections"][0]["markdown"].as_str().unwrap().contains("v1.0 a demo class"), "{v}");
    let mut node = s["node"].clone();
    node["args"][0]["keys"] = json!([{ "key": "review", "value": null }]);
    let id = server
        .request("satex/dialogApply", json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "nodes": [node] }));
    let printed = server.response(id)["result"].clone();
    let header = printed["texts"][0].as_str().unwrap().to_string();
    assert_eq!(header, "\\documentclass[review]{demo}", "{printed}");
    let written = text.replacen("\\documentclass{demo}", &header, 1);
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": written }] }),
    );
    let request = json!({ "file": dir.join("main.tex").display().to_string(), "queries": [{ "type": "explain", "names": ["\\demostate"] }] });
    let id = server.request("workspace/executeCommand", json!({ "command": "satex/query", "arguments": [request] }));
    let reply = server.response(id);
    assert!(reply["result"][0].to_string().contains("under review"), "{reply}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// An editor's New document command lists the templates, prints the header line for chosen options with the
/// snapshot printer, and writes the project where told. Pins `satex/templates` and `satex/newDocument` (request and
/// executed command).
#[test]
fn new_document_command() {
    if !crate::support::installed() {
        return;
    }
    let (mut server, _uri, dir) = open_set("new-document", "\\documentclass{article}\n", &[]);
    let id = server.request("satex/templates", json!({}));
    let list = server.response(id)["result"].clone();
    let ieee = list.as_array().unwrap().iter().find(|t| t["id"] == "ieee-conference").expect("IEEE").clone();
    assert_eq!(ieee["header"], "\\documentclass[conference]{IEEEtran}", "{ieee}");
    let id = server
        .request("satex/newDocument", json!({ "template": "ieee-conference", "options": ["conference", "a4paper"] }));
    let made = server.response(id)["result"].clone();
    assert_eq!(made["header"], "\\documentclass[conference, a4paper]{IEEEtran}", "{made}");
    assert!(made["files"]["main.tex"].as_str().unwrap().starts_with("\\documentclass[conference, a4paper]{IEEEtran}"));
    let target = dir.join("paper");
    let args = json!({ "template": "ieee-conference", "dir": target.display().to_string() });
    let id = server.request("workspace/executeCommand", json!({ "command": "satex/newDocument", "arguments": [args] }));
    let wrote = server.response(id)["result"].clone();
    assert_eq!(wrote["written"], target.join("main.tex").display().to_string(), "{wrote}");
    assert!(target.join("references.bib").is_file());
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The caret tells where the next edit comes. A request at the caret (a code action, as an editor sends on
/// moving) has the idle server place that line's checkpoints, so the first word typed there runs none of the text
/// before it (`placedSteps` of `satex/runInfo` is 0). Without it the same edit first runs from the last checkpoint.
/// Pins the first edit at a place paying for that run while the user waited (5 s on a thesis).
#[test]
fn a_request_at_the_caret_places_the_checkpoints_of_the_next_edit() {
    let words = "Some words that fill a paragraph of text across a few lines on the page here";
    let body: String = (0..40).map(|i| format!("Paragraph {i}. {words}, {words}, {words}.\n\n")).collect();
    let text = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
    let (mut server, uri, dir) = open_set("caret", &text, &[]);
    let line_of = |text: &str, part: &str| text.lines().position(|l| l.starts_with(part)).unwrap() as u64;
    // the run of one edit: (`resumedLine`, `placedSteps`)
    let mut version = 1;
    let mut edit = |server: &mut Server, text: &str| {
        version += 1;
        server.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text }] }),
        );
        loop {
            let msg = server.read();
            if msg.get("method").and_then(Value::as_str) == Some("satex/runInfo") {
                let p = &msg["params"];
                break (p["resumedLine"].as_u64(), p["placedSteps"].as_u64());
            }
        }
    };
    // no request first: the edit's run places them itself
    let first = text.replacen("Paragraph 12.", "Paragraph 12, typed.", 1);
    let (resumed, placed) = edit(&mut server, &first);
    assert_eq!(resumed, Some(line_of(&first, "Paragraph 12,") + 1));
    assert!(placed.is_some_and(|steps| steps > 0), "the first edit placed {placed:?} steps");
    // the caret moves on, and the server is idle for a while
    let line = line_of(&first, "Paragraph 30.");
    at(&mut server, &uri, "textDocument/codeAction", line as u32, 0);
    crate::support::pause(
        std::time::Duration::from_millis(satex::project::config::LspConfig::default().debounce_ms) * 20,
    );
    let second = first.replacen("Paragraph 30.", "Paragraph 30, typed.", 1);
    let (resumed, placed) = edit(&mut server, &second);
    assert_eq!((resumed, placed), (Some(line + 1), Some(0)), "the edit at the caret (resumed line, placed steps)");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A column spec with `>{…}` (array's per-column code) and a paragraph column is still a table: the editor offers
/// "Edit table…". Pins the lens missing on `l>{\centering\arraybackslash}p{.45\linewidth}` (user 2026-11-22).
#[test]
fn a_table_with_array_column_code_has_the_table_lens() {
    for array in ["\\usepackage{array}\n", ""] {
        let text = "\\documentclass{article}\nARRAY\\begin{document}\n\\begin{table}[ht]\n\\centering\n\\begin{tabular}{l>{\\centering\\arraybackslash}p{.45\\linewidth}}\nMethod & Score \\\\ \\hline\nOurs & 0.92 \\\\\n & \\\\\n\\end{tabular}\n\\end{table}\n\\end{document}\n".replace("ARRAY", array);
        let (mut server, uri, _dir) = open_set(&format!("table-array-spec{}", array.len()), &text, &[]);
        let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
        let lenses = server.response(id)["result"].clone();
        let line = text.lines().position(|l| l.contains("\\begin{tabular}")).unwrap() as u64;
        let titles: Vec<&str> = (lenses.as_array().unwrap().iter())
            .filter(|l| l["range"]["start"]["line"] == line)
            .filter_map(|l| l["command"]["title"].as_str())
            .collect();
        assert!(titles.contains(&"Edit table…"), "{array:?}: {lenses}");
    }
}

/// The names of one write are resolved together. `\node` and `\draw` exist only inside the `tikzpicture` tikz is
/// loaded for: the call runs clean under tikz, so they load nothing of their own. Pins Insert ▸ TikZ picture loading
/// `pgflibraryplotmarks` beside tikz after seconds of probes for `\node` alone.
#[test]
fn snapshot_load_of_a_picture_is_its_package_only() {
    let text = "\\documentclass{article}\n\\begin{document}\nHello.\n\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("provider-picture", text, &[]);
    let views = at(&mut server, &uri, "satex/view", 2, 0);
    assert!(views.is_array(), "{views}");
    let body = "\\begin{tikzpicture}\n  \\node[draw] (a) at (0,0) {A};\n  \\node[draw] (b) at (3,0) {B};\n  \\draw[->] (a) -- (b);\n\\end{tikzpicture}\n";
    let written = snapshot_write(&mut server, &uri, text, body);
    let loads: Vec<&str> = written.lines().filter(|l| l.starts_with("\\usepackage")).collect();
    assert_eq!(loads, ["\\usepackage{tikz}"], "{written}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// An insert's text never waits for probe runs. With `later`, the printer writes the picture at once and returns
/// the names it would ask the installation for, and a second request chooses their loads by the same probes. Pins
/// Insert ▸ TikZ picture writing nothing for 3-9 s in the playground while `provider_for` ran tikz with the call,
/// twice.
#[test]
fn snapshot_later_writes_the_text_before_its_probed_loads() {
    let text = "\\documentclass{article}\n\\begin{document}\nHello.\n\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("provider-later", text, &[]);
    let views = at(&mut server, &uri, "satex/view", 2, 0);
    assert!(views.is_array(), "{views}");
    let body =
        "\\begin{tikzpicture}\n  \\node[draw] (a) at (0,0) {A};\n  \\draw[->] (a) -- (1,0);\n\\end{tikzpicture}\n";
    let range = json!({ "start": { "line": 3, "character": 0 }, "end": { "line": 3, "character": 0 } });
    let node = json!({ "kind": "text", "name": "", "star": false, "args": [], "range": range, "text": "", "body_at": [0, 0], "body": body });
    let params = json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "later": true, "nodes": [node] });
    let id = server.request("satex/dialogApply", params);
    let out = server.response(id)["result"].clone();
    let written = applied(text, &uri, &json!({ "changes": { &uri: out["edits"] } }), &[]);
    assert!(written.contains(body) && !written.contains("\\usepackage"), "the text alone first: {written}");
    let asked: Vec<&str> = out["later"]["asked"].as_array().unwrap().iter().filter_map(|a| a[0].as_str()).collect();
    assert!(asked.contains(&"tikzpicture"), "{out}");
    server.notify(
        "textDocument/didChange",
        json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": written }] }),
    );
    let params = json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "loads": out["later"] });
    let id = server.request("satex/dialogApply", params);
    let out = server.response(id)["result"].clone();
    let after = applied(&written, &uri, &json!({ "changes": { &uri: out["edits"] } }), &[]);
    let loads: Vec<&str> = after.lines().filter(|l| l.starts_with("\\usepackage")).collect();
    assert_eq!(loads, ["\\usepackage{tikz}"], "{after}");
    assert!(after.contains(body), "{after}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A server that says on stderr what it runs, on a cache that knows no package yet, with `text` open.
fn open_untried(tag: &str, text: &str, sets: &[&str]) -> (Server, String, std::path::PathBuf) {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(tag));
    let cache = crate::support::own_cache(dir.join("cache"));
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let args = [&["-v", "--set", "limits.seconds=0"][..], sets].concat();
    let mut server = Server::start_with(&cache, &dir, &args);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    let (uri, _) = open_file(&mut server, &dir, "main.tex");
    (server, uri, dir)
}

/// The document's text, changed to `text`.
fn change(server: &mut Server, uri: &str, version: i64, text: &str) {
    let changes = json!([{ "text": text }]);
    let params = json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": changes });
    server.notify("textDocument/didChange", params);
}

/// The loads of packages all trial documents noted in `said` took.
fn trial_loads(said: &str) -> Vec<usize> {
    let notes = said.lines().filter(|l| l.contains("trials of packages made ahead"));
    notes.filter_map(|l| l.split_whitespace().rev().nth(1)?.parse().ok()).collect()
}

/// A pasted name is marked as missing at once; which package gives it takes trial documents, seconds of
/// them, so that follows once the server is idle and gives way to every newer edit. The trials of all names are made
/// together, as `satex lint` makes them, and those made before an edit are not made again. Bug pinned: no mark showed,
/// and none of a newer edit, until every trial of every pasted name had run.
#[test]
fn pasted_names_are_marked_before_their_packages_are_tried() {
    if !crate::support::installed() {
        return;
    }
    let document = |body: &str| format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
    let (mut server, uri, dir) = open_untried("lsp-pasted", &document("Text.\n"), &[]);
    // the names marked in the next findings of `version`, each with the fix it shows
    let marks = |server: &mut Server, version: i64| -> Vec<Option<String>> {
        loop {
            let msg = server.published();
            if msg["params"]["version"] == version {
                let all = msg["params"]["diagnostics"].as_array().unwrap().clone();
                let missing = all.iter().filter(|d| d["data"]["rule"] == "undefined-control-sequence");
                return missing.map(|d| d["data"]["fix"].as_str().map(str::to_string)).collect();
            }
        }
    };
    let loads = |fix: &Option<String>| fix.as_ref().is_some_and(|f| f.starts_with("load `"));
    let pasted = "\\textcolor{red}{x}\n\\includegraphics{a}\n\\toprule\n";
    change(&mut server, &uri, 2, &document(pasted));
    let first = marks(&mut server, 2);
    assert!(first.len() == 3 && !first.iter().any(loads), "marked at once, no package yet: {first:?}");
    let position = json!({ "textDocument": { "uri": uri }, "position": { "line": 2, "character": 3 } });
    let id = server.request("textDocument/completion", position);
    assert!(server.response(id)["result"].is_object(), "completed while they are tried");
    // a newer edit then: marked at once too
    let newer = document(&format!("{pasted}\\lipsum\n"));
    change(&mut server, &uri, 3, &newer);
    let mut now = marks(&mut server, 3);
    assert!(now.len() == 4 && !loads(&now[3]), "the newer edit waits for no trial: {now:?}");
    while !now.iter().all(loads) {
        now = marks(&mut server, 3);
        assert_eq!(now.len(), 4, "{now:?}");
    }
    let made: usize = trial_loads(&server.shutdown()).iter().sum();
    // the same names in one lint
    std::fs::write(dir.join("main.tex"), &newer).unwrap();
    let out = crate::support::satex()
        .args(["lint", "-f", "main.tex", "-v", "--set", "cache.document=false"])
        .env("SATEX_CACHE", crate::support::own_cache(dir.join("alone")))
        .current_dir(&dir)
        .output()
        .unwrap();
    let alone: usize = trial_loads(&String::from_utf8_lossy(&out.stderr)).iter().sum();
    assert!(alone > 0 && made <= alone, "{made} loads in the editor, {alone} in a lint");
    std::fs::remove_dir_all(dir).ok();
}

/// The packages a write needs are asked for together: one document with the usual package of every name says
/// whether the write runs, and each package is loaded once more to see what it defines for the others. A newer edit
/// ends the choice, which is then asked for again (`again`). Bug pinned: N names in one write cost a document per name
/// and one per package chosen before it, one after the other, while the server took no edit.
#[test]
fn a_write_of_several_names_tries_each_package_once() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\begin{document}\nHello.\n\n\\end{document}\n";
    let (mut server, uri, dir) = open_untried("lsp-write", text, &["--set", "lint_off=[undefined-control-sequence]"]);
    let body = "\\textcolor{red}{x}\\xspace{} \\lipsum[1]\n";
    let range = json!({ "start": { "line": 3, "character": 0 }, "end": { "line": 3, "character": 0 } });
    let node = json!({ "kind": "text", "name": "", "star": false, "args": [], "range": range, "text": "", "body_at": [0, 0], "body": body });
    let params = json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "later": true, "nodes": [node] });
    let id = server.request("satex/dialogApply", params);
    let out = server.response(id)["result"].clone();
    let asked = out["later"]["asked"].as_array().map_or(0, Vec::len);
    assert_eq!(asked, 3, "{out}");
    let mut written = applied(text, &uri, &json!({ "changes": { &uri: out["edits"] } }), &[]);
    change(&mut server, &uri, 2, &written);
    let params = json!({ "textDocument": { "uri": uri }, "kind": "snapshot", "loads": out["later"] });
    // an edit right behind the question
    let id = server.request("satex/dialogApply", params.clone());
    written.push_str("% typed\n");
    change(&mut server, &uri, 3, &written);
    let mut out = server.response(id)["result"].clone();
    while out["again"] == true {
        let id = server.request("satex/dialogApply", params.clone());
        out = server.response(id)["result"].clone();
    }
    let after = applied(&written, &uri, &json!({ "changes": { &uri: out["edits"] } }), &[]);
    let loads: Vec<&str> = after.lines().filter(|l| l.starts_with("\\usepackage")).collect();
    // hyperref changes `\\xspace` for its bookmarks and is loaded more: no name comes from there
    let own = ["\\usepackage{lipsum}", "\\usepackage{xspace}"];
    assert!(loads.len() == asked && own.iter().all(|l| loads.contains(l)), "{after}");
    let made: usize = trial_loads(&server.shutdown()).iter().sum();
    assert!(made <= asked, "{made} loads for {asked} names");
    std::fs::remove_dir_all(dir).ok();
}

/// The document information manager edits the title page and the PDF's properties in one place. A field edits
/// the last call of its command, and a missing command gets a new call before `\begin{document}`: here the date and a
/// `\hypersetup` that loads hyperref. Empty PDF properties show what the run's metadata gives.
#[test]
fn information_manager_writes_the_title_page_and_the_pdf_properties() {
    let text = "\\documentclass{article}\n\\title{Old}\n\\author{A. Name}\n\\begin{document}\n\\maketitle\nText\n\\end{document}\n";
    let (mut server, uri, dir) = open_set("information", text, &[]);
    let view = manager(&mut server, &uri, "information");
    let page = record(&view, "Title page");
    assert_eq!(field_of(&page["forms"][0], "title")["value"], "Old", "{page}");
    let vars = [("title", "New"), ("author", "A. Name"), ("date", "\\today")];
    let out = print_form(&mut server, text, &uri, &page["forms"][0]["print"], &vars);
    assert!(out.contains("\\title{New}") && !out.contains("Old"), "{out}");
    assert!(out.contains("\\date{\\today}\n\\begin{document}"), "{out}");
    let pdf = record(&view, "PDF properties");
    let out = print_form(&mut server, text, &uri, &pdf["forms"][0]["print"], &[("pdfsubject", "Static analysis")]);
    assert!(
        out.contains("\\usepackage{hyperref}") && out.contains("\\hypersetup{pdfsubject=Static analysis}"),
        "{out}"
    );
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The accessibility manager's record of a graphic in a figure with acmart's `\Description`
/// (`tests/fixtures/documents/acmart_description`): the description, which never reaches the tagged PDF, shows in the
/// detail, and an action writes it as the call's `alt`. A figure without one offers no such action. Before, the
/// record said only "no alternative text".
#[test]
fn tagging_manager_offers_the_description_as_alt_text() {
    if !crate::support::tagging_installed() {
        return;
    }
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/documents/acmart_description");
    let read = |f: &str| std::fs::read_to_string(fixture.join(f)).unwrap();
    let text = read("main.tex");
    let dir = crate::support::tmp_root().join(format!("satex-lsp-described-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(fixture.join("a.png"), dir.join("a.png")).unwrap();
    let (mut server, uri, dir) = open_with("described", &text, &[("describing.cls", &read("describing.cls"))], &[]);
    let view = manager(&mut server, &uri, "tagging");
    let use_it = |r: &Value| {
        r["actions"]
            .as_array()
            .and_then(|a| a.iter().find(|a| a["title"] == "Use the \\Description as alt text"))
            .cloned()
    };
    let first = record(&view, "a · line 6");
    assert!(first["detail"].as_str().unwrap_or_default().contains("A duck swimming on a pond"), "{first}");
    let action = use_it(first).unwrap_or_else(|| panic!("{first}"));
    let out = applied(&text, &uri, &action["edit"], &[]);
    let line = out.lines().find(|l| l.contains("\\includegraphics[")).unwrap_or_default();
    assert!(line.contains("alt=") && line.contains("A duck swimming on a pond") && line.contains("width=2cm"), "{out}");
    assert_eq!(use_it(record(&view, "a · line 12")), None);
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A server whose editor is gone exits by itself though its input pipe stays open (an editor killed hard, or a
/// window whose extension host outlived it). Bug pinned: stale `satex lsp` processes of closed editors lived for days
/// and held gigabytes of swap.
#[cfg(unix)]
#[test]
fn a_server_exits_when_its_editor_is_gone() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-client-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut editor = std::process::Command::new("sleep").arg("60").spawn().expect("sleep starts");
    let mut server = Server::start_with(
        &dir,
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")),
        &["--no-packages", "--no-classes", "--set", "load.format=false", "--set", "lsp.client_check_ms=20"],
    );
    let id = server.request("initialize", json!({ "processId": editor.id(), "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    let check = Duration::from_millis(20);
    std::thread::sleep(check * 10);
    assert!(server.child.try_wait().unwrap().is_none(), "the server ended while its editor ran");
    editor.kill().unwrap();
    editor.wait().unwrap();
    let gone = (0..250).any(|_| {
        std::thread::sleep(check);
        server.child.try_wait().unwrap().is_some()
    });
    assert!(gone, "the server outlived its editor");
    std::fs::remove_dir_all(&dir).ok();
}

/// A request for a method the server lacks gets the protocol's `MethodNotFound` (-32601), not
/// `InternalError` (-32603): a client may probe optional methods and treats -32603 as a server bug.
/// The document sits in a folder with a space and an umlaut, its URI percent-encoded as editors send it.
#[test]
fn an_unknown_method_is_method_not_found_and_odd_paths_open() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp odd ü-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("ok ü.tex");
    std::fs::write(&file, FIXTURE).unwrap();
    let uri = fixture_uri(&file);
    let mut server = Server::start(&dir);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "tex", "version": 1, "text": FIXTURE } }),
    );
    server.published();
    let id = server.request("nosuch/method", json!({}));
    assert_eq!(server.response(id)["error"]["code"], json!(-32601));
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 3 } }),
    );
    let text = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(text.contains("greet"), "no hover for a path with a space and a umlaut: {text}");
    server.shutdown();
}

/// A macro the document defines with a comment after its body: hover shows that comment. A name
/// only a written file holds (`\indexentry`) gets satex's line, and a macro no source documents says
/// which sources were asked.
#[test]
fn hover_shows_the_comment_of_the_documents_own_macro() {
    let catcodes = "\\catcode`\\{=1 \\catcode`\\}=2 ";
    let text = format!(
        "{catcodes}\\def\\tleapy{{}}% Special leap year.\n\\tleapy\n\\indexentry\n\\def\\bare#1{{#1}}\n\\bare{{x}}\n"
    );
    let (mut server, uri, _, dir) = open_unsaved("owncomment", &text);
    let mut card = |line: u32, character: u32| {
        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } }),
        );
        server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string()
    };
    let leap = card(1, 3);
    assert!(leap.contains("Special leap year."), "{leap}\n---\n{}\n---\n{}", card(2, 4), card(4, 3));
    let entry = card(2, 4);
    assert!(entry.contains("raw index file"), "{entry}");
    let bare = card(4, 3);
    assert!(bare.contains("No documentation found (tried"), "{bare}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A jump into the kernel opens `latex.ltx` as a document of its own, and a jump from there means what the
/// document's run made of the name. Bug pinned: every Ctrl+click inside `latex.ltx` found nothing, as the file was
/// asked of its own run (2026-12-17). Also, opened mid-run it was unknown to answers given meanwhile, and between
/// runs the jump waited nearly two minutes for a run of `latex.ltx` as a document.
#[test]
fn a_definition_inside_a_file_the_document_read_jumps_on() {
    let doc = "\\documentclass{article}\n\\begin{document}\n\\textbf{b}\n\\end{document}\n";
    let (mut server, uri, _dir) = open_set("readerjump", doc, &[]);
    let first = at(&mut server, &uri, "textDocument/definition", 2, 2);
    let Some(target) = first.as_array().and_then(|a| a.first()) else { panic!("no definition of \\textbf: {first}") };
    let kernel = target["uri"].as_str().unwrap_or_default().to_string();
    let line = target["range"]["start"]["line"].as_u64().unwrap_or_default() as u32;
    let path = kernel.strip_prefix("file://").unwrap_or_default();
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let row = text.lines().nth(line as usize).unwrap_or_default();
    // the font switch `\textbf` is declared with: `\DeclareTextFontCommand{\textbf}{\bfseries}`
    let col = row.find("\\bfseries").unwrap_or_else(|| panic!("{row}")) as u32 + 1;
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": kernel, "languageId": "latex", "version": 1, "text": text } }),
    );
    let next = at(&mut server, &kernel, "textDocument/definition", line, col);
    assert!(next.as_array().is_some_and(|a| !a.is_empty()), "\\bfseries from {kernel}:{line}: {next}");
}

/// Brackets after `\begin{…}` are a placement only when they hold `\@xfloat`'s letters. A key list (tcolorbox's
/// `[title=Hi, colframe=red]`, a float only with `float`) gets no placement card, so no toggle rewrites it. Bug
/// pinned: the `h` toggle wrote `[title=i, colframe=redh]` (2026-12-17).
#[test]
fn a_key_list_after_a_float_begin_is_no_placement() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\begin{figure}[title=Hi, colframe=red]\nx\n\\end{figure}\n\\end{document}\n";
    let (mut server, uri, _, _) = open_loaded("float-keys", text);
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 2, "character": 20 } }),
    );
    let md = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
    assert!(!md.contains("Placement") && !md.contains("satex.applyEdit"), "{md}");
}

/// A package option is declared by any of LaTeX's option mechanisms: `\DeclareOption`, a keyval key processed as
/// options (hyperref's `\KV@Hyp@colorlinks`) or an l3keys key (xcolor's `xcolor/dvipsnames`). Bug pinned: hovers on
/// real options said "not declared by hyperref: passed to its handler" (2026-12-17).
#[test]
fn an_option_declared_as_a_key_is_declared() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage[dvipsnames]{xcolor}\n\\usepackage[colorlinks]{hyperref}\n\\begin{document}\nx\n\\end{document}\n";
    let (mut server, uri, _, _) = open_loaded("option-keys", text);
    for (line, character) in [(1, 15), (2, 15)] {
        let id = server.request(
            "textDocument/hover",
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } }),
        );
        let md = server.response(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_string();
        assert!(md.contains("### Option") && !md.contains("not declared"), "{md}");
    }
}

/// One document for `columns_case`: a umlaut and a character outside the BMP stand before each
/// name the answers point at. Line 0 sets the engine.
fn columns_text(engine: &str) -> String {
    format!(
        "% !TeX program = {engine}\n\\documentclass{{article}}\n\\newcommand{{\\x}}{{Ö😀}}\\usepackage{{xcolor}}\n\\newcommand{{\\greet}}[2]{{#2, #1!}}\n\\begin{{document}}\n\\section{{A}}\\label{{Größe}}\n😀 Größe \\textcolor{{red}}{{x}}\n😀 \\ref{{Grö}}\n\\greet{{a}}{{Hi}}\n\\end{{document}}\n"
    )
}

/// UTF-16 units of `s`: what an LSP column counts.
fn units(s: &str) -> u64 {
    s.encode_utf16().count() as u64
}

/// satex columns are bytes under pdfLaTeX and characters under XeTeX and LuaTeX, an LSP column counts UTF-16
/// units. Bug pinned: the document link, colour swatch and label completion after an umlaut and an emoji were
/// shifted by the difference, and signature help with the caret before a closing brace was empty.
fn columns_case(engine: &str) {
    let text = columns_text(engine);
    let (mut server, uri, _, dir) = open_loaded(&format!("cols-{engine}"), &text);
    let line = |n: usize| text.lines().nth(n).unwrap();
    let before = |n: usize, what: &str| units(&line(n)[..line(n).find(what).unwrap()]);
    let id = server.request("textDocument/documentLink", json!({ "textDocument": { "uri": uri } }));
    let links = server.response(id)["result"].clone();
    let want = json!({ "line": 2, "character": before(2, "xcolor") });
    assert!(links.as_array().unwrap().iter().any(|l| l["range"]["start"] == want), "{engine}: {want} in {links}");
    let id = server.request("textDocument/documentColor", json!({ "textDocument": { "uri": uri } }));
    let colors = server.response(id)["result"].clone();
    let want = json!({ "line": 6, "character": before(6, "red") });
    assert!(colors.as_array().unwrap().iter().any(|c| c["range"]["start"] == want), "{engine}: {want} in {colors}");
    let caret = before(7, "}");
    let items = complete(&mut server, &uri, 7, caret as u32);
    let item = items.iter().find(|i| i["label"] == "Größe").unwrap_or_else(|| panic!("{engine}: {:?}", labels(&items)));
    let range = &item["textEdit"]["range"];
    assert_eq!(range["start"], json!({ "line": 7, "character": before(7, "Grö") }), "{engine}: {item}");
    assert_eq!(range["end"]["character"], caret, "{engine}: {item}");
    let id = server.request(
        "textDocument/signatureHelp",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 8, "character": line(8).len() - 1 } }),
    );
    let help = server.response(id)["result"].clone();
    assert_eq!(help["activeParameter"], 1, "{engine}: {help}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn columns_after_non_ascii_text_under_pdflatex() {
    columns_case("pdflatex");
}

#[test]
fn columns_after_non_ascii_text_under_lualatex() {
    columns_case("lualatex");
}

/// A manager's lens, hover link and action promise a manager with something in it, and the cheap test behind
/// them (`has_manager`) must agree with the manager itself. Bug pinned: an index lens on `\printindex` with no
/// `\index` entry, and the lens missing with one.
#[test]
fn a_manager_lens_agrees_with_the_manager() {
    let doc = |body: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage{{makeidx}}\n\\makeindex\n\\begin{{document}}\n{body}\\printindex\n\\end{{document}}\n"
        )
    };
    for (body, offered) in [("Text.\n", false), ("Text\\index{a}.\n", true)] {
        let (mut server, uri, _, dir) = open_loaded(&format!("mgr-{offered}"), &doc(body));
        let id = server.request("textDocument/codeLens", json!({ "textDocument": { "uri": uri } }));
        let lenses = server.response(id)["result"].clone();
        let has = lenses.as_array().unwrap().iter().any(|l| l["command"]["title"] == "Manage index…");
        let id = server.request("satex/view", json!({ "textDocument": { "uri": uri }, "plugin": "index" }));
        let manager = server.response(id)["result"].as_array().is_some_and(|v| !v.is_empty());
        assert_eq!((has, manager), (offered, offered), "{lenses}");
        server.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// `\begin`'s argument is an environment's name however a `\newenvironment` also declared it:
/// the hover names the type so, not as a bare key.
#[test]
fn begin_hover_names_an_environment() {
    let text = "\\documentclass{article}\n\\newenvironment{mybox}{[}{]}\n\\begin{document}\n\\begin{mybox}x\\end{mybox}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("begin-env-type", text);
    let h = hover_at(&mut server, &uri, text, 3, "\\begin", 2);
    assert!(h.contains("`\\begin{⟨environment name⟩}`") && h.contains("About *environment name*"), "{h}");
    assert!(!h.contains("⟨key⟩") && !h.contains("About *key*"), "{h}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// An environment's name heads its hover as the `\begin` that opens it, once, not as its
/// inner command `\mybox`.
#[test]
fn environment_hover_heads_as_begin() {
    let text = "\\documentclass{article}\n\\newenvironment{mybox}[1]{[#1}{]}\n\\begin{document}\n\\begin{mybox}{a}x\\end{mybox}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("env-heading", text);
    let h = hover_at(&mut server, &uri, text, 3, "mybox", 2);
    assert!(h.starts_with("### `\\begin{mybox}`"), "{h}");
    assert_eq!(h.matches("### ").count(), 1, "{h}");
    assert!(!h.contains("`\\mybox`"), "{h}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `.dtx` open in the editor is its documentation and the package docstrip makes of it, and the
/// editor reports both, as `satex lint` does. Pinned: the server linted the documentation alone, where the
/// package code is verbatim, so an error in the package showed only on the command line.
#[test]
fn an_open_documented_source_shows_the_findings_of_its_package() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-lsp-dtx-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dtx = "% \\iffalse meta-comment\n%<*driver>\n\\documentclass{ltxdoc}\n\\begin{document}\\DocInput{pkg.dtx}\
               \\end{document}\n%</driver>\n% \\fi\n%    \\begin{macrocode}\n%<*package>\n\\ProvidesPackage{pkg}\n\
               \\pkgnowheredefined\n%</package>\n%    \\end{macrocode}\n% \\endinput\n";
    std::fs::write(dir.join("pkg.dtx"), dtx).unwrap();
    let ins = "\\input docstrip\n\\generate{\\file{pkg.sty}{\\from{pkg.dtx}{package}}}\n\\endbatchfile\n";
    std::fs::write(dir.join("pkg.ins"), ins).unwrap();
    let mut server = serve(&dir, true);
    let (_, published) = open_file(&mut server, &dir, "pkg.dtx");
    assert!(published["params"]["diagnostics"].to_string().contains("pkgnowheredefined"), "{published}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Pins V14: a document never saved got no findings, hover or completion, and the editor said nothing.
#[test]
fn an_unsaved_document_gets_findings_under_its_own_uri() {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-untitled-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut server = serve(&dir, true);
    let uri = "untitled:Untitled-1";
    let text = "\\documentclass{article}\n\\begin{document}\n\\undefinedthing\n\\end{document}\n";
    server.notify(
        "textDocument/didOpen",
        json!({ "textDocument": { "uri": uri, "languageId": "latex", "version": 1, "text": text } }),
    );
    let published = loop {
        let p = server.published();
        if p["params"]["diagnostics"].to_string().contains("undefinedthing") {
            break p;
        }
    };
    assert_eq!(published["params"]["uri"], uri);
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// `\newaliascnt{twin}{main}` makes two names of one counter, so who asks where the counter is used wants
/// both. Pins that hover and completion named no alias and that the references held only the one name.
#[test]
fn a_counter_alias_is_one_counter_to_the_editor() {
    let text = "\\documentclass{article}\n\\usepackage{aliascnt}\n\\newcounter{main}\n\\newaliascnt{twin}{main}\n\
                \\begin{document}\n\\stepcounter{main}\\stepcounter{twin}\\thetwin\n\\end{document}\n";
    if !crate::support::ships_what_it_loads(std::path::Path::new("."), text) {
        return;
    }
    let (mut server, uri, _, dir) = open_loaded("counter-alias", text);
    for (line, character, other) in [(5, 14, "twin"), (5, 32, "main"), (3, 20, "twin")] {
        let hover = ask_at(&mut server, "textDocument/hover", &uri, line, character);
        let hover = hover["contents"]["value"].as_str().unwrap_or_default().to_string();
        assert!(hover.contains(&format!("the same counter as `{other}`")), "{line}:{character}: {hover}");
    }
    let items = ask_at(&mut server, "textDocument/completion", &uri, 5, 13);
    let items = items["items"].as_array().or(items.as_array()).cloned().unwrap_or_default();
    let twin = items.iter().find(|i| i["label"] == "twin").unwrap_or_else(|| panic!("{items:?}"));
    assert!(twin["detail"].as_str().is_some_and(|d| d.contains("the same counter as `main`")), "{twin}");
    let id = server.request(
        "textDocument/references",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 5, "character": 14 },
                "context": { "includeDeclaration": true } }),
    );
    let found = server.response(id)["result"].clone();
    let mut at: Vec<(u64, u64)> = (found.as_array().into_iter().flatten())
        .map(|l| &l["range"]["start"])
        .map(|p| (p["line"].as_u64().unwrap_or(99), p["character"].as_u64().unwrap_or(99)))
        .collect();
    at.sort_unstable();
    at.dedup();
    assert_eq!(at, [(2, 12), (3, 13), (3, 19), (5, 13), (5, 31)], "{found}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pins V13: `\begin{abstract}` came with an `\item`, as `quotation` makes it a list that sets its own item.
#[test]
fn only_a_list_the_author_fills_comes_with_an_item() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\newenvironment{steps}{\\list{-}{}}{\\endlist}\n\\begin{document}\nx\n\\begin{\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("list-items", text);
    let items = complete(&mut server, &uri, 4, "\\begin{".len() as u32);
    let body = |name: &str| {
        let item = items.iter().find(|i| i["label"] == name).unwrap_or_else(|| panic!("{name}: {:?}", labels(&items)));
        item["textEdit"]["newText"].as_str().unwrap_or_default().contains("\\item")
    };
    for name in ["itemize", "enumerate", "description", "steps"] {
        assert!(body(name), "{name} is a list");
    }
    for name in ["abstract", "quotation", "center"] {
        assert!(!body(name), "{name} sets its own item");
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pins V13: behind a model the argument is that model's value, and color names were offered in it.
#[test]
fn a_value_behind_a_color_model_completes_no_names() {
    let text = "\\documentclass{article}\n\\usepackage{xcolor}\n\\definecolor{mine}{rgb}{0,0,1}\n\\begin{document}\n\\textcolor[HTML]{}{a}\n\\textcolor[named]{}{b}\n\\textcolor{}{c}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("color-model", text);
    let mut offers = |line: u32, before: &str| {
        complete(&mut server, &uri, line, before.len() as u32).iter().any(|i| i["label"] == "mine")
    };
    if crate::support::installed() {
        assert!(!offers(4, "\\textcolor[HTML]{"), "a value, not a name");
        assert!(offers(5, "\\textcolor[named]{"), "the named model takes names");
        assert!(offers(6, "\\textcolor{"), "no model: a name");
    }
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pins V12: under OT1 the hover's "Typesets" lost the umlaut `\accent` builds.
#[test]
fn a_hover_shows_the_letter_an_accent_builds() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\begin{document}\n\\section{Einführung}\n\\end{document}\n";
    let (mut server, uri, _, dir) = open_loaded("hover-accent", text);
    let id = server.request(
        "textDocument/hover",
        json!({ "textDocument": { "uri": uri }, "position": { "line": 2, "character": 4 } }),
    );
    let shown = server.response(id)["result"].to_string();
    assert!(shown.contains("1 Einführung"), "{shown}");
    server.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}
