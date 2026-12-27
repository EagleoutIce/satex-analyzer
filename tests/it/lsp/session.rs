//! The session itself: the server outlives a client's mistakes, ends as the protocol says,
//! and at rest says what a fresh server and `satex lint` say of the same files.

use super::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn folder(tag: &str) -> PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-lsp-session-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

/// What a run needs of a format, set by the document: these tests skip the kernel.
const CATCODES: &str = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\def\\documentclass#1{}\\documentclass{a}\n";

const FAST: [&str; 12] = [
    "--no-packages",
    "--no-classes",
    "--set",
    "load.format=false",
    "--set",
    "texmf.kpsewhich=false",
    "--set",
    "limits.seconds=0",
    "--set",
    "lsp.files_check_ms=50",
    "--set",
    "lsp.ahead_ms=0", // an idle server is at rest
];

fn begun(dir: &Path, capabilities: Value) -> Server {
    let mut server = Server::start_with(&dir.join(".cache"), dir, &FAST);
    let root = fixture_uri(dir);
    let id = server.request("initialize", json!({ "processId": null, "rootUri": root, "capabilities": capabilities }));
    server.response(id);
    server.notify("initialized", json!({}));
    server
}

impl Server {
    fn raw(&mut self, bytes: &[u8]) {
        let stdin = self.stdin.as_mut().expect("stdin is open");
        stdin.write_all(bytes).unwrap();
        stdin.flush().unwrap();
    }

    fn framed(&mut self, body: &str) {
        self.raw(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
    }

    fn open_text(&mut self, path: &Path, text: &str) {
        let doc = json!({ "uri": fixture_uri(path), "languageId": "latex", "version": 1, "text": text });
        self.notify("textDocument/didOpen", json!({ "textDocument": doc }));
    }

    fn change(&mut self, path: &Path, version: i64, text: &str) {
        let doc = json!({ "uri": fixture_uri(path), "version": version });
        self.notify("textDocument/didChange", json!({ "textDocument": doc, "contentChanges": [{ "text": text }] }));
    }

    /// The next message that is an error, whichever request it answers.
    fn error(&mut self) -> (i64, Value) {
        loop {
            let msg = self.read();
            if let Some(code) = msg["error"]["code"].as_i64() {
                return (code, msg["id"].clone());
            }
        }
    }

    /// The exit code once the process ended by itself, and what it said.
    fn ended(mut self) -> (Option<i32>, String) {
        let wait = crate::support::under_load(Duration::from_secs(20));
        let gone = crate::support::poll(wait, || self.child.try_wait().unwrap().is_some());
        assert!(gone, "the server still runs");
        let code = self.child.wait().unwrap().code();
        (code, self.said())
    }

    /// Reads on until the findings of `path` are `wanted`, as `code line` each.
    fn settles(&mut self, path: &Path, wanted: &[&str], why: &str) {
        let uri = fixture_uri(path);
        let until = std::time::Instant::now() + crate::support::under_load(Duration::from_secs(30));
        let mut last = Vec::new();
        while let Some(left) = until.checked_duration_since(std::time::Instant::now()) {
            let Ok(Some(msg)) = self.messages.recv_timeout(left) else { break };
            if msg["method"] == "textDocument/publishDiagnostics" && msg["params"]["uri"] == *uri {
                last = findings(&msg["params"]["diagnostics"]);
                if last == wanted {
                    return;
                }
            }
        }
        panic!("{why}: {last:?}, not {wanted:?}");
    }
}

/// `code line` of each diagnostic, sorted.
fn findings(diagnostics: &Value) -> Vec<String> {
    listed(diagnostics, |d| &d["code"])
}

/// The same with the rules' names, as lint's records have them.
fn rules(diagnostics: &Value) -> Vec<String> {
    listed(diagnostics, |d| &d["data"]["rule"])
}

fn listed(diagnostics: &Value, name: impl Fn(&Value) -> &Value) -> Vec<String> {
    let line = |d: &Value| d["range"]["start"]["line"].as_u64().unwrap() + 1;
    let one = |d: &Value| format!("{} {}", name(d).as_str().unwrap_or_default(), line(d));
    let mut all: Vec<String> = diagnostics.as_array().unwrap().iter().map(one).collect();
    all.sort();
    all
}

/// A skippable frame is the client's mistake, not the end of the session: it gets the
/// protocol's error and the next request is served. Bug pinned: the first bad frame ended the process with code 1.
#[test]
fn a_bad_frame_is_refused_and_the_session_goes_on() {
    let dir = folder("frames");
    let mut server = begun(&dir, json!({}));
    for (body, code, id) in [
        ("{not json!!}", -32700, Value::Null),
        ("[]", -32600, Value::Null),
        (r#"{"jsonrpc":"2.0","id":5000}"#, -32600, json!(5000)),
        (r#"{"jsonrpc":"2.0","id":5001,"method":5}"#, -32600, json!(5001)),
        (r#"{"jsonrpc":"2.0","id":5002,"method":"initialize"}"#, -32600, json!(5002)),
        (r#"{"jsonrpc":"2.0","id":5003,"method":"textDocument/hover"}"#, -32602, json!(5003)),
    ] {
        server.framed(body);
        assert_eq!(server.error(), (code, id), "{body}");
    }
    server.raw(b"content-length:2\r\n\r\n\xff\xff");
    assert_eq!(server.error(), (-32700, Value::Null));
    let id = server.request("workspace/symbol", json!({ "query": "x" }));
    assert!(server.response(id)["error"].is_null(), "the session does not go on");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Without `Content-Length` nobody knows where the next message begins, so the stream is
/// given up, in words a user reads.
#[test]
fn a_stream_without_a_frame_border_ends_with_the_reason() {
    let dir = folder("border");
    let mut server = begun(&dir, json!({}));
    server.raw(b"Garbage-Header: 1\r\n\r\n{}");
    assert_eq!(server.error(), (-32700, Value::Null));
    let (code, said) = server.ended();
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("without Content-Length"), "{said}");
    std::fs::remove_dir_all(dir).ok();
}

/// The protocol's life cycle. A request outside the session gets an error in plain words,
/// and the exit code says whether `shutdown` came first. Bugs pinned: a request after `shutdown` was
/// never answered, `exit` alone gave 0, and an error before `initialize` showed Rust's debug form.
#[test]
fn a_session_begins_and_ends_as_the_protocol_says() {
    let dir = folder("cycle");
    let mut server = Server::start_with(&dir.join(".cache"), &dir, &FAST);
    let id = server.request("textDocument/hover", json!({}));
    let early = server.response(id)["error"].clone();
    assert_eq!(early["code"], json!(-32002));
    assert!(!early["message"].as_str().unwrap().contains('{'), "{early}");
    let id = server.request("initialize", json!({ "processId": null, "rootUri": null, "capabilities": {} }));
    server.response(id);
    let down = server.request("shutdown", Value::Null);
    server.response(down);
    for method in ["textDocument/hover", "shutdown", "nosuch/method"] {
        let id = server.request(method, json!({}));
        assert_eq!(server.response(id)["error"]["code"], json!(-32600), "{method} after shutdown");
    }
    server.notify("exit", Value::Null);
    assert_eq!(server.ended().0, Some(0), "exit after shutdown");

    let mut server = begun(&dir, json!({}));
    server.notify("exit", Value::Null);
    assert_eq!(server.ended().0, Some(1), "exit without shutdown");

    let mut server = begun(&dir, json!({}));
    let down = server.request("shutdown", Value::Null);
    server.response(down);
    drop(server.stdin.take());
    assert_eq!(server.ended().0, Some(0), "the pipe closed after shutdown");

    let mut server = begun(&dir, json!({}));
    drop(server.stdin.take());
    assert_eq!(server.ended().0, Some(0), "the pipe closed");
    std::fs::remove_dir_all(dir).ok();
}

/// A client that can tell of changed files is asked to.
#[test]
fn changed_files_are_asked_for_where_the_client_can_tell() {
    let dir = folder("register");
    let can = json!({ "workspace": { "didChangeWatchedFiles": { "dynamicRegistration": true } } });
    let mut server = begun(&dir, can);
    let asked = server.notification("client/registerCapability");
    assert_eq!(asked["params"]["registrations"][0]["method"], "workspace/didChangeWatchedFiles");
    server.write(&json!({ "jsonrpc": "2.0", "id": asked["id"], "result": null }));
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The settings are an input like any other. Made, changed and deleted while a document
/// is open, `satex.yaml` takes effect without an edit or a restart. Bug it pins: it was read once.
#[test]
fn the_settings_are_followed() {
    let dir = folder("yaml");
    let main = dir.join("main.tex");
    let text = format!("{CATCODES}\\nope\n\\end\n");
    std::fs::write(&main, &text).unwrap();
    let mut server = begun(&dir, json!({}));
    server.open_text(&main, &text);
    server.settles(&main, &["C015 2"], "at first");
    let yaml = dir.join("satex.yaml");
    std::fs::write(&yaml, "lint_off: [undefined-control-sequence]\n").unwrap();
    server.settles(&main, &[], "made");
    std::fs::write(&yaml, "lint_off: []\n").unwrap();
    server.settles(&main, &["C015 2"], "changed");
    std::fs::write(&yaml, "lint_off: [undefined-control-sequence]\n").unwrap();
    server.settles(&main, &[], "changed back");
    std::fs::remove_file(&yaml).unwrap();
    server.settles(&main, &["C015 2"], "deleted");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A root runs under the settings of its own folder, as `satex lint` of it does, not
/// under those of the folder the server started in.
#[test]
fn each_folder_has_its_own_settings() {
    let dir = folder("folders");
    let text = format!("{CATCODES}\\nope\n\\end\n");
    let mains = ["a", "b"].map(|name| {
        std::fs::create_dir_all(dir.join(name)).unwrap();
        std::fs::write(dir.join(name).join("main.tex"), &text).unwrap();
        dir.join(name).join("main.tex")
    });
    std::fs::write(dir.join("a/satex.yaml"), "lint_off: [undefined-control-sequence]\n").unwrap();
    let mut server = begun(&dir, json!({}));
    server.open_text(&mains[0], &text);
    server.settles(&mains[0], &[], "a, with the rule off");
    server.open_text(&mains[1], &text);
    server.settles(&mains[1], &["C015 2"], "b");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A file a run read, or looked for and did not find, is an input. Its edit, deletion,
/// return and renaming are seen without an edit of the document. Bug pinned: only an edit of the reader re-ran it.
#[test]
fn files_on_disk_are_followed() {
    let dir = folder("inputs");
    let (main, part) = (dir.join("main.tex"), dir.join("part.tex"));
    let text = format!("{CATCODES}\\input part \n\\hello\n\\end\n");
    std::fs::write(&main, &text).unwrap();
    std::fs::write(&part, "\\def\\hello{}\n").unwrap();
    let mut server = begun(&dir, json!({}));
    server.open_text(&main, &text);
    server.settles(&main, &[], "at first");
    std::fs::write(&part, "\\def\\other{}\n").unwrap();
    server.settles(&main, &["C015 3"], "edited");
    std::fs::remove_file(&part).unwrap();
    server.settles(&main, &["C015 3", "C039 2"], "deleted");
    std::fs::write(dir.join("late.tex"), "\\def\\hello{}\n").unwrap();
    std::fs::rename(dir.join("late.tex"), &part).unwrap();
    server.settles(&main, &[], "renamed into place");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Where a root's run never finds the document's end (an argument left open), the root
/// says which parts were not read, as `satex lint` does, and an open chapter among them says so too,
/// with no findings of a run apart from its root. A chapter the document skips on purpose is fine.
/// Bug pinned: the root stayed silent and the chapter was told no root reads it, with undefined
/// references to labels of the other chapters.
#[test]
fn a_chapter_its_root_never_came_to_is_not_called_unreachable() {
    let dir = folder("unreached");
    let (main, chapter) = (dir.join("main.tex"), dir.join("chap.tex"));
    let lost = format!("{CATCODES}\\def\\y#1.{{}}\\y a\n\\input{{chap}}\n\\end\n");
    let skipped = format!("{CATCODES}\\iffalse\n\\input{{chap}}\n\\fi\n\\end\n");
    std::fs::write(&main, &lost).unwrap();
    std::fs::write(&chapter, "\\nope\n").unwrap();
    let mut server = begun(&dir, json!({}));
    server.open_text(&main, &lost);
    server.settles(&main, &["A003 3", "C013 2", "C047 4"], "the root");
    server.open_text(&chapter, "\\nope\n");
    server.settles(&chapter, &["unread-document 1"], "its root's run ended before it");
    std::fs::write(&main, &skipped).unwrap();
    server.change(&main, 2, &skipped);
    server.settles(&main, &[], "a chapter left out on purpose");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The findings of every open buffer once `server` is at rest: quiet for longer than its looks at the disk
/// take, and its last status idle. A run says nothing while its rules look up packages for a fix (seconds on
/// a cold cache), so quiet alone is no rest. Pins CI's fresh server reporting what the session had not yet.
fn rest(server: &mut Server, dir: &Path, open: &[(String, String)], last: &mut BTreeMap<String, Vec<String>>) {
    let quiet = crate::support::under_load(Duration::from_millis(700));
    let end = std::time::Instant::now() + crate::support::under_load(Duration::from_secs(60));
    let mut busy = false;
    loop {
        let msg = match server.messages.recv_timeout(quiet) {
            Ok(Some(msg)) => msg,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if busy && std::time::Instant::now() < end => continue,
            _ => break,
        };
        if msg["method"] == "textDocument/publishDiagnostics" {
            let uri = msg["params"]["uri"].as_str().unwrap().to_string();
            last.insert(uri, findings(&msg["params"]["diagnostics"]));
        } else if msg["method"] == "satex/status" {
            busy = !msg["params"]["text"].as_str().is_none_or(str::is_empty);
        }
    }
    last.retain(|uri, _| open.iter().any(|(name, _)| fixture_uri(&dir.join(name)) == *uri));
}

/// What the server says at rest depends on the files and buffers as they are, never on how
/// they came to be so. The oracle: a random walk of edits, openings, and file and settings changes,
/// and after each few steps the same question to a server started fresh. Bugs pinned: build files of
/// an earlier text stayed visible, and settings and files on disk were read once.
fn walk(seed: u64) {
    let dir = folder(&format!("walk-{seed}"));
    let mut random = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut pick = move |n: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random % n as u64) as usize
    };
    // what reads a part, writes a build file, reads one back, and a text that is no document
    let aux = "\\openin3=\\jobname.aux \\ifeof3 \\missing\\else \\there\\fi";
    let write = "\\immediate\\openout4=\\jobname.aux \\immediate\\write4{x}\\immediate\\closeout4";
    let mains = [
        format!("{CATCODES}\\input part \n\\hello\n\\nope\n\\end\n"),
        format!("{CATCODES}{write} \\hello\n\\end\n"),
        format!("{CATCODES}{aux}\n\\end\n"),
        format!("{CATCODES}{aux} {write}\n\\end\n"),
        "\\catcode`\\{=1 \\catcode`\\}=2 \\input \\jobname.aux \\nope\n".to_string(),
        format!("{CATCODES}\\input deep/part \\hello\n\\input part \\end\n"),
    ];
    let parts = ["\\def\\hello{}\n", "\\def\\other{}\n", "\\hello \\stray\n", ""];
    let settings = ["lint_off: [undefined-control-sequence]\n", "lint_off: []\n", "lint_off: [\n"];
    let mut open: Vec<(String, String)> = vec![("main.tex".into(), mains[0].clone())];
    std::fs::create_dir_all(dir.join("deep")).unwrap();
    std::fs::write(dir.join("main.tex"), &mains[0]).unwrap();
    std::fs::write(dir.join("part.tex"), parts[0]).unwrap();
    let mut server = begun(&dir, json!({}));
    server.open_text(&dir.join("main.tex"), &mains[0]);
    let (mut version, mut last, mut steps) = (1, BTreeMap::new(), Vec::new());
    for round in 0..8 {
        for _ in 0..1 + pick(3) {
            let part = ["part.tex", "deep/part.tex"][pick(2)];
            steps.push(match pick(8) {
                0..3 => {
                    let text = &mains[pick(mains.len())];
                    version += 1;
                    server.change(&dir.join("main.tex"), version, text);
                    open[0].1 = text.clone();
                    format!("main is {text:?}")
                }
                3 => {
                    let text = parts[pick(parts.len())];
                    std::fs::write(dir.join(part), text).unwrap();
                    format!("{part} on disk is {text:?}")
                }
                4 => format!("{part} deleted: {:?}", std::fs::remove_file(dir.join(part)).is_ok()),
                5 => {
                    let text = settings[pick(settings.len())];
                    std::fs::write(dir.join("satex.yaml"), text).unwrap();
                    format!("settings {text:?}")
                }
                6 => format!("settings deleted: {:?}", std::fs::remove_file(dir.join("satex.yaml")).is_ok()),
                _ => match open.iter().position(|(name, _)| name == "part.tex") {
                    Some(at) => {
                        open.remove(at);
                        let uri = fixture_uri(&dir.join("part.tex"));
                        server.notify("textDocument/didClose", json!({ "textDocument": { "uri": uri } }));
                        "part.tex closed".into()
                    }
                    None => {
                        let text = parts[pick(parts.len())];
                        open.push(("part.tex".into(), text.into()));
                        server.open_text(&dir.join("part.tex"), text);
                        format!("part.tex open as {text:?}")
                    }
                },
            });
        }
        rest(&mut server, &dir, &open, &mut last);
        let mut fresh = begun(&dir, json!({}));
        for (name, text) in &open {
            fresh.open_text(&dir.join(name), text);
        }
        let mut now = BTreeMap::new();
        rest(&mut fresh, &dir, &open, &mut now);
        assert_eq!(last, now, "seed {seed}, round {round}: the session against a fresh server\n{}", steps.join("\n"));
        fresh.shutdown();
    }
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

parts!(
    /// One walk each.
    a_session_says_what_a_fresh_server_says => walk_part
);

fn walk_part(k: usize) {
    walk(k as u64 + 1);
}

/// The same files on disk, saved buffers: the server and `satex lint` agree, also after a
/// history of edits, with the kernel whose `\end{document}` reads the `.aux` back. Bug pinned: a text
/// edited until it was no document gave one C039 less than a fresh server, as the old `.aux` was still there.
#[test]
fn a_session_says_what_lint_says() {
    let dir = folder("lint");
    let main = dir.join("c.tex");
    let whole = "\\documentclass{article}\n\\begin{document}\nx \\nope\n\\end{document}\n";
    let torn = "\\be gin{document}\n\\nope\n\\end{document}\n";
    let args = ["--set", "limits.seconds=0", "--set", "lsp.files_check_ms=50"];
    let start = |text: &str| {
        let mut server = Server::start_with(&crate::support::test_cache(), &dir, &args);
        let root = json!({ "processId": null, "rootUri": fixture_uri(&dir), "capabilities": {} });
        let id = server.request("initialize", root);
        server.response(id);
        server.notify("initialized", json!({}));
        server.open_text(&main, text);
        server
    };
    std::fs::write(&main, torn).unwrap();
    let mut server = start(whole);
    let first = findings(&server.published()["params"]["diagnostics"]);
    assert!(first.contains(&"C015 3".to_string()), "{first:?}");
    server.change(&main, 2, torn);
    let after = findings(&server.published()["params"]["diagnostics"]);
    let mut fresh = start(torn);
    assert_eq!(after, findings(&fresh.published()["params"]["diagnostics"]), "a fresh server");
    fresh.shutdown();
    server.change(&main, 3, whole);
    let last = server.published();
    assert_eq!(findings(&last["params"]["diagnostics"]), first, "back at the first text");
    std::fs::write(&main, whole).unwrap();
    let out = crate::support::satex().args(["-f", "c.tex", "lint", "--format", "json"]).current_dir(&dir).output();
    let records: Value = serde_json::from_slice(&out.unwrap().stdout).expect("lint's records");
    let mut linted: Vec<String> =
        records.as_array().unwrap().iter().map(|r| format!("{} {}", r["code"].as_str().unwrap(), r["line"])).collect();
    linted.sort();
    assert_eq!(rules(&last["params"]["diagnostics"]), linted, "satex lint");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Findings are shown for open files, so closing one takes its findings back. Bug pinned:
/// a chapter closed and deleted kept its errors for the session.
#[test]
fn a_closed_file_shows_no_findings() {
    let dir = folder("closed");
    let mut server = begun(&dir, json!({}));
    let path = dir.join("a.tex");
    server.open_text(&path, "\\nope\n");
    while server.published()["params"]["diagnostics"] == json!([]) {}
    server.notify("textDocument/didClose", json!({ "textDocument": { "uri": fixture_uri(&path) } }));
    let last = server.published();
    assert_eq!(last["params"]["diagnostics"], json!([]), "{last}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// An editor hides what a server prints, so a `satex.yaml` that does not apply is told as a
/// message, once while it stands. Bug pinned: the fault went to stderr only.
#[test]
fn settings_that_do_not_apply_are_told_in_the_editor() {
    let dir = folder("settings-told");
    std::fs::write(dir.join("satex.yaml"), "no_such_key: 1\n").unwrap();
    let mut server = Server::start_with(&dir.join(".cache"), &dir, &FAST);
    let id =
        server.request("initialize", json!({ "processId": null, "rootUri": fixture_uri(&dir), "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    server.open_text(&dir.join("a.tex"), "\\nope\n");
    let told = server.notification("window/showMessage");
    assert!(told["params"]["message"].as_str().is_some_and(|m| m.contains("no_such_key")), "{told}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A document whose run takes a while after its first definitions, a use of one, and the start of another name.
fn slow_first_run() -> String {
    format!(
        "{CATCODES}\\def\\greet#1{{Hi #1}}\\greet{{a}}\n\\count1=0 \\def\\again{{\\advance\\count1 1 \
         \\ifnum\\count1<200000 \\expandafter\\again\\fi}}\\again\n\\gre"
    )
}

/// A request about a run that is not there yet is answered once it is, not with `null` or an empty list
/// an editor takes for the truth. Bug pinned: hover, definition and completion asked during a document's first run
/// answered at once from no analysis.
#[test]
fn requests_asked_during_the_first_run_wait_for_it() {
    let dir = folder("first-run");
    let main = dir.join("main.tex");
    let text = slow_first_run();
    std::fs::write(&main, &text).unwrap();
    let mut server = begun(&dir, json!({}));
    server.open_text(&main, &text);
    // the first findings go out as the run begins
    server.notification("satex/settled");
    let doc = json!({ "uri": fixture_uri(&main) });
    let col = text.lines().nth(1).unwrap().find("greet").unwrap() as u32 + 2;
    let asks = [("textDocument/hover", 1, col), ("textDocument/definition", 1, col)];
    let ids: Vec<i64> = asks
        .iter()
        .map(|(m, line, character)| {
            let at = json!({ "line": line, "character": character });
            server.request(m, json!({ "textDocument": doc, "position": at }))
        })
        .collect();
    let answers: Vec<Value> = ids.into_iter().map(|id| server.response(id)["result"].clone()).collect();
    let [hover, definition] = &answers[..] else { unreachable!() };
    assert!(hover_md(hover).contains("greet"), "{hover}");
    assert!(definition.as_array().is_some_and(|d| !d.is_empty()), "{definition}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// The names to type never wait for a run, the first one included: until it ends they are the
/// installation's, and the list says that more may come (`isIncomplete`), so no editor takes it for all of them.
/// Bug pinned: a command list asked during a document's first run came when the run ended, seconds later.
#[test]
fn a_command_list_asked_during_the_first_run_comes_at_once_and_says_it_is_not_all() {
    let dir = folder("first-run-offers");
    let main = dir.join("main.tex");
    let text = slow_first_run();
    std::fs::write(&main, &text).unwrap();
    let mut server = begun(&dir, json!({}));
    server.open_text(&main, &text);
    server.notification("satex/settled");
    let ask = json!({ "textDocument": { "uri": fixture_uri(&main) }, "position": { "line": 3, "character": 4 } });
    let greets = |list: &Value| completion_items(list).iter().any(|i| i["label"] == "greet");
    let start = std::time::Instant::now();
    let id = server.request("textDocument/completion", ask.clone());
    let first = server.response(id)["result"].clone();
    let took = start.elapsed();
    // of the run's own names only once it ended (a machine fast enough to end it first)
    assert!(greets(&first) || first["isIncomplete"] == true, "{first}");
    assert!(greets(&first) || took < crate::support::under_load(std::time::Duration::from_secs(1)), "{took:?}");
    if !greets(&first) {
        server.published();
    }
    let id = server.request("textDocument/completion", ask);
    let then = server.response(id)["result"].clone();
    assert!(greets(&then), "{then}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// `\input{` completes the files TeX would find, which are the root document's, wherever the server was
/// started. Bug pinned: it listed the server's working directory.
#[test]
fn file_names_complete_beside_the_root_document() {
    let dir = folder("files");
    let (project, elsewhere) = (dir.join("project"), dir.join("elsewhere"));
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::write(project.join("chapter.tex"), "x\n").unwrap();
    std::fs::write(elsewhere.join("decoy.tex"), "x\n").unwrap();
    let main = project.join("main.tex");
    let text = format!("{CATCODES}\\input{{");
    std::fs::write(&main, &text).unwrap();
    let mut server = Server::start_with(&dir.join(".cache"), &elsewhere, &FAST);
    let id = server
        .request("initialize", json!({ "processId": null, "rootUri": fixture_uri(&project), "capabilities": {} }));
    server.response(id);
    server.notify("initialized", json!({}));
    server.open_text(&main, &text);
    let id = server.request(
        "textDocument/completion",
        json!({ "textDocument": { "uri": fixture_uri(&main) }, "position": { "line": 1, "character": 7 } }),
    );
    let labels: Vec<String> = completion_items(&server.response(id)["result"])
        .iter()
        .filter_map(|i| i["label"].as_str().map(str::to_string))
        .collect();
    assert!(labels.iter().any(|l| l == "chapter") && !labels.iter().any(|l| l == "decoy"), "{labels:?}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A code action is for the place the editor asks about. Bug pinned: every fix and every "ignore" of the
/// file came with any request, so the menu of a clean line listed findings elsewhere.
#[test]
fn code_actions_are_those_of_the_range_asked() {
    let dir = folder("actions");
    let main = dir.join("main.tex");
    let text = format!("{CATCODES}\\def\\y#1.{{}}\\y a\n\\input{{chap}}\n\\end\n");
    std::fs::write(&main, &text).unwrap();
    let mut server = begun(&dir, json!({}));
    server.open_text(&main, &text);
    server.settles(&main, &["C013 2", "C047 4"], "the findings");
    let mut titles = |line: u32, only: Value| -> Vec<String> {
        let at = json!({ "line": line, "character": 0 });
        let end = json!({ "line": line, "character": 200 });
        let context = json!({ "diagnostics": [], "only": only });
        let params = json!({ "textDocument": { "uri": fixture_uri(&main) }, "range": { "start": at, "end": end }, "context": context });
        let id = server.request("textDocument/codeAction", params);
        let all = server.response(id)["result"].clone();
        all.as_array().unwrap().iter().map(|a| a["title"].as_str().unwrap_or_default().to_string()).collect()
    };
    let none = |t: &[String]| !t.iter().any(|t| t.contains("Ignore") || t.contains("Fix all"));
    assert!(none(&titles(0, Value::Null)), "nothing is found on the first line");
    let there = titles(1, Value::Null);
    let here = |t: &[String]| t.iter().filter(|t| t.starts_with("Ignore") && t.ends_with("here")).count();
    assert_eq!(here(&there), 1, "the one finding of the line: {there:?}");
    assert!(none(&titles(1, json!(["refactor"]))), "only refactors were asked for");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A jump or a reference list shows the name's span, as the highlight of the same name does. Bug pinned:
/// definition and references answered ranges of no width.
#[test]
fn locations_span_the_name_as_highlights_do() {
    let dir = folder("spans");
    let main = dir.join("main.tex");
    let text = format!("{CATCODES}\\def\\greet#1{{Hi}}\\greet{{a}}\n\\greet{{b}}\n");
    std::fs::write(&main, &text).unwrap();
    let mut server = begun(&dir, json!({}));
    server.open_text(&main, &text);
    server.published();
    let at = json!({ "line": 2, "character": 2 });
    let doc = json!({ "uri": fixture_uri(&main) });
    let id = server.request("textDocument/documentHighlight", json!({ "textDocument": doc, "position": at }));
    let marked: Vec<Value> =
        server.response(id)["result"].as_array().unwrap().iter().map(|h| h["range"].clone()).collect();
    let context = json!({ "includeDeclaration": true });
    let id =
        server.request("textDocument/references", json!({ "textDocument": doc, "position": at, "context": context }));
    let found: Vec<Value> =
        server.response(id)["result"].as_array().unwrap().iter().map(|l| l["range"].clone()).collect();
    assert_eq!(found, marked, "the same spans");
    let id = server.request("textDocument/definition", json!({ "textDocument": doc, "position": at }));
    let defined = server.response(id)["result"][0]["range"].clone();
    assert!(marked.contains(&defined) && defined["start"] != defined["end"], "{defined}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A rename the document cannot take is the request's failure, not the server's. Bug pinned: the answer
/// was an internal error.
#[test]
fn a_refused_rename_is_a_failed_request() {
    let dir = folder("refused");
    let main = dir.join("main.tex");
    let text = format!("{CATCODES}\\def\\greet#1{{Hi}}\\greet{{a}}\n");
    std::fs::write(&main, &text).unwrap();
    let mut server = begun(&dir, json!({}));
    server.open_text(&main, &text);
    server.published();
    let params = json!({
        "textDocument": { "uri": fixture_uri(&main) }, "position": { "line": 2, "character": 2 }, "newName": "a b"
    });
    let id = server.request("textDocument/rename", params);
    let answer = server.response(id);
    assert_eq!(answer["error"]["code"], -32803, "{answer}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A file nothing else is in sight of is its own root, which is what `satex lint` takes it as. Bug pinned:
/// the editor called it unreachable.
#[test]
fn a_lone_file_is_no_orphan() {
    let dir = folder("lone");
    let path = dir.join("lone.tex");
    std::fs::write(&path, "no root here\n").unwrap();
    let mut server = begun(&dir, json!({}));
    server.open_text(&path, "no root here\n");
    let published = server.published();
    assert!(
        !findings(&published["params"]["diagnostics"]).iter().any(|f| f.starts_with("unreachable-file")),
        "{published}"
    );
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// A package installed while the server runs is there for its documents, as for a new server, though no
/// client says so and no file a run read has changed. Bug pinned: states kept from before the installation
/// answered every later edit with "not in this installation" until the server was restarted.
#[test]
fn a_package_installed_while_the_server_runs_is_found() {
    let dir = folder("install");
    let tree = dir.join("texmf/tex/latex");
    std::fs::create_dir_all(tree.join("base")).unwrap();
    let args = [
        "--set",
        "kernel=none",
        "--set",
        "texmf.kpsewhich=false",
        "--set",
        "texmf.fallback=false",
        "--set",
        "texmf.bundle=texmf",
        "--set",
        "limits.seconds=0",
        "--set",
        "lsp.files_check_ms=50",
    ];
    let mut server = Server::start_with(&dir.join(".cache"), &dir, &args);
    let root = json!({ "processId": null, "rootUri": fixture_uri(&dir), "capabilities": {} });
    let id = server.request("initialize", root);
    server.response(id);
    server.notify("initialized", json!({}));
    let main = dir.join("a.tex");
    server.open_text(&main, &format!("{CATCODES}\\input zzmark \\zzmark\n\\begin{{document}}\n"));
    let said = |server: &mut Server| server.published()["params"]["diagnostics"].to_string();
    while !said(&mut server).contains("zzmark") {}
    std::fs::create_dir_all(tree.join("own")).unwrap();
    std::fs::write(tree.join("own/zzmark.tex"), "\\def\\zzmark{\\zzcame}\n").unwrap();
    // Without an edit or a word from the client. What the package's own text lacks is said in its file, which is not open.
    loop {
        let now = said(&mut server);
        if !now.contains("zzmark") && now.contains("begin") {
            break;
        }
    }
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}

/// Pins L1: a quick fix is offered however the client spells the URI (lower-case escapes, `%3A`): the answer was `[]`
/// where the server escaped the path differently.
#[test]
fn code_actions_keep_the_client_s_spelling_of_a_uri() {
    let dir = folder("spelled");
    let sub = dir.join("x:y ü");
    std::fs::create_dir_all(&sub).unwrap();
    let main = sub.join("m.tex");
    let text = format!("{CATCODES}\\def\\y#1.{{}}\\y a\n\\end\n");
    std::fs::write(&main, &text).unwrap();
    let mut server = begun(&dir, json!({}));
    let uri = fixture_uri(&main).replace("x:y", "x%3Ay").replace("%C3%BC", "%c3%bc");
    assert_ne!(uri, fixture_uri(&main));
    let doc = json!({ "uri": uri, "languageId": "latex", "version": 1, "text": text });
    server.notify("textDocument/didOpen", json!({ "textDocument": doc }));
    assert_eq!(server.published()["params"]["uri"], *uri);
    let at = json!({ "line": 1, "character": 0 });
    let end = json!({ "line": 1, "character": 200 });
    let range = json!({ "start": at, "end": end });
    let params = json!({ "textDocument": { "uri": uri }, "range": range, "context": { "diagnostics": [] } });
    let id = server.request("textDocument/codeAction", params);
    let actions = server.response(id)["result"].clone();
    assert!(actions.as_array().is_some_and(|a| !a.is_empty()), "{actions}");
    server.shutdown();
    std::fs::remove_dir_all(dir).ok();
}
