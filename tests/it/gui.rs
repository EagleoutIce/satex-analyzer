//! `satex gui` on a project, driven as the page's worker drives it (`doc/site/worker.js`, `LocalEngine`).

use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};

struct Gui {
    child: Child,
    port: u16,
    token: String,
    dir: PathBuf,
    root: PathBuf,
}

impl Drop for Gui {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Gui {
    /// A server on a fresh project holding `files`, with a site of one page.
    fn start(name: &str, files: &[(&str, &str)]) -> Gui {
        Gui::with(name, files, &[])
    }

    /// The same with `flags` before `gui`.
    fn with(name: &str, files: &[(&str, &str)], flags: &[&str]) -> Gui {
        let root = crate::support::scratch_dir(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("target/scratch/gui-test")
                .join(format!("{}-{name}", std::process::id())),
        );
        let (dir, site) = (root.join("project"), root.join("site"));
        // the checkout's own satex.yaml stays out of the project's cascade
        std::fs::write(root.join("satex.yaml"), "project: {ignore_other_configs: true}\n").unwrap();
        for (file, text) in files {
            std::fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
            std::fs::write(dir.join(file), text).unwrap();
        }
        std::fs::create_dir_all(site.join("play")).unwrap();
        let page = r#"<main><script id="satex-play" type="application/json">{"packages":[{"id":"x"}]}</script></main>"#;
        std::fs::write(site.join("play/index.html"), page).unwrap();
        let mut child = crate::support::satex()
            // the server's builds, its log and the folders it remembers: never the user's
            .env("XDG_CACHE_HOME", root.join("cache-home"))
            .args(flags)
            .arg("gui")
            .arg(&dir)
            .arg("--site")
            .arg(&site)
            .args(["--no-open", "--port", "0"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("satex gui starts");
        let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
        let mut url = String::new();
        while !url.contains("token=") {
            url.clear();
            assert!(out.read_line(&mut url).unwrap() > 0, "satex gui printed no address");
        }
        let url = url.trim();
        let port = url["http://127.0.0.1:".len()..].split('/').next().unwrap().parse().unwrap();
        let token = url.rsplit_once("token=").unwrap().1.to_string();
        Gui { child, port, token, dir: dir.canonicalize().unwrap(), root }
    }

    /// One request: the status line, the headers and the body.
    fn ask(&self, method: &str, target: &str, headers: &str, body: &str) -> (String, String) {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        let head = format!("{method} {target} HTTP/1.1\r\n{headers}Content-Length: {}\r\n\r\n", body.len());
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(body.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        let (head, body) = answer.split_once("\r\n\r\n").unwrap_or((&answer, ""));
        (head.to_string(), body.to_string())
    }

    /// A request as the page sends it: its own host, the token's cookie.
    fn page(&self, method: &str, target: &str, body: &str) -> (String, String) {
        let headers = format!("Host: 127.0.0.1:{}\r\nCookie: satex-gui={}\r\n", self.port, self.token);
        self.ask(method, target, &headers, body)
    }

    /// One language server message: the notifications of runs that ended
    /// meanwhile, in order, then its replies. Status lines left out.
    fn lsp(&self, message: serde_json::Value) -> Vec<serde_json::Value> {
        let (head, body) = self.page("POST", "/__satex/lsp?s=t", &message.to_string());
        assert!(head.starts_with("HTTP/1.1 200"), "{head}");
        let last = body.lines().last().unwrap_or_default();
        let replies: Vec<serde_json::Value> =
            serde_json::from_str(last).unwrap_or_else(|_| panic!("no replies: {body}"));
        let streamed = body.lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok());
        streamed.filter(|m| m.is_object() && m["method"] != "satex/status").chain(replies).collect()
    }
}

#[test]
fn gui_serves_only_its_own_browser() {
    let gui = Gui::start("token", &[("main.tex", "hello\\bye\n")]);
    let host = format!("Host: 127.0.0.1:{}\r\n", gui.port);
    // no cookie, a wrong one, another host name (DNS rebinding): refused
    assert!(gui.ask("GET", "/__satex/local", &host, "").0.contains("403"));
    assert!(gui.ask("GET", "/__satex/local", &format!("{host}Cookie: satex-gui=0\r\n"), "").0.contains("403"));
    let rebound = format!("Host: evil.example:{}\r\nCookie: satex-gui={}\r\n", gui.port, gui.token);
    assert!(gui.ask("GET", "/__satex/local", &rebound, "").0.contains("403"));
    // the printed address sets the cookie
    let (head, _) = gui.ask("GET", &format!("/play/?token={}", gui.token), &host, "");
    assert!(
        head.contains("303") && head.contains(&format!("satex-gui={}; HttpOnly; SameSite=Strict", gui.token)),
        "{head}"
    );
    let (_, local) = gui.page("GET", "/__satex/local", "");
    let local: serde_json::Value = serde_json::from_str(&local).unwrap();
    assert_eq!(local["dir"], gui.dir.to_string_lossy().as_ref());
    assert_eq!(local["files"][0][0], "main.tex");
    // the page says it is local and fetches no package
    let (_, page) = gui.page("GET", "/play/", "");
    assert!(page.contains("\"local\"") && page.contains("\"packages\":[]"), "{page}");
}

#[test]
fn gui_reads_and_writes_inside_the_project_only() {
    let gui = Gui::start("guard", &[("main.tex", "hello\\bye\n"), ("crlf.tex", "a\r\nb\r\n")]);
    let file = |p: &Path| format!("/__satex/file?path={}", p.to_string_lossy());
    let outside = gui.dir.parent().unwrap().join("outside.tex");
    std::fs::write(&outside, "secret").unwrap();
    assert!(gui.page("GET", &file(&gui.dir.join("main.tex")), "").1.contains("hello"));
    assert!(gui.page("GET", &file(&outside), "").0.contains("404"));
    assert!(gui.page("GET", &file(&gui.dir.join("../outside.tex")), "").0.contains("404"));
    assert!(gui.page("PUT", &file(&outside), "changed").0.contains("404"));
    assert_eq!(std::fs::read_to_string(&outside).unwrap(), "secret");
    // a link inside the project to a file outside leads nowhere
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, gui.dir.join("link.tex")).unwrap();
        assert!(gui.page("GET", &file(&gui.dir.join("link.tex")), "").0.contains("404"));
        assert!(gui.page("PUT", &file(&gui.dir.join("link.tex")), "changed").0.contains("404"));
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "secret");
        // deleting a link deletes the link, never its target (it deleted the target, 2026-12-17)
        std::fs::write(gui.dir.join("target.tex"), "kept").unwrap();
        std::os::unix::fs::symlink(gui.dir.join("target.tex"), gui.dir.join("alias.tex")).unwrap();
        assert!(gui.page("DELETE", &file(&gui.dir.join("alias.tex")), "").0.contains("200"));
        assert!(gui.dir.join("alias.tex").symlink_metadata().is_err());
        assert_eq!(std::fs::read_to_string(gui.dir.join("target.tex")).unwrap(), "kept");
        // a write through a dangling link is refused: it replaced the link by a plain file
        std::os::unix::fs::symlink(gui.dir.join("gone.tex"), gui.dir.join("dangling.tex")).unwrap();
        assert!(gui.page("PUT", &file(&gui.dir.join("dangling.tex")), "x").0.contains("404"));
        assert!(gui.dir.join("dangling.tex").symlink_metadata().unwrap().file_type().is_symlink());
    }
    // a chunked body, read as none, emptied the file: refused
    let chunked =
        format!("Host: 127.0.0.1:{}\r\nCookie: satex-gui={}\r\nTransfer-Encoding: chunked\r\n", gui.port, gui.token);
    assert!(gui.ask("PUT", &file(&gui.dir.join("main.tex")), &chunked, "").0.contains("411"));
    assert!(std::fs::read_to_string(gui.dir.join("main.tex")).unwrap().contains("hello"));
    // a decoded line break in a redirect's path stays encoded: no header of the asker's
    let (head, _) = gui.ask(
        "GET",
        &format!("/x%0D%0AX-Evil:%201?token={}", gui.token),
        &format!("Host: 127.0.0.1:{}\r\n", gui.port),
        "",
    );
    assert!(head.contains("303") && !head.lines().any(|l| l.starts_with("X-Evil")), "{head}");
    // a new file in a new folder, and an edit that keeps the file's line ends
    assert!(gui.page("PUT", &file(&gui.dir.join("sub/new.tex")), "new").0.contains("200"));
    assert_eq!(std::fs::read_to_string(gui.dir.join("sub/new.tex")).unwrap(), "new");
    gui.page("PUT", &file(&gui.dir.join("crlf.tex")), "a\nc\n");
    assert_eq!(std::fs::read_to_string(gui.dir.join("crlf.tex")).unwrap(), "a\r\nc\r\n");
}

#[test]
fn gui_language_server_answers_through_the_page_transport() {
    let gui = Gui::start("lsp", &[("main.tex", "\\undefinedname\\bye\n")]);
    let uri = format!("file://{}", gui.dir.join("main.tex").to_string_lossy());
    let flags = ["--no-packages", "--no-classes", "--set", "load.format=false", "--set", "texmf.kpsewhich=false"];
    let args = [&flags[..], &["-f", "main.tex"][..]].concat();
    let reset = serde_json::json!({ "args": args, "cwd": gui.dir });
    assert!(gui.page("POST", "/__satex/lsp/reset?s=t", &reset.to_string()).0.contains("204"));
    let init = gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
    assert!(init[0]["result"]["capabilities"].is_object(), "{init:?}");
    let text = "\\undefinedname\\bye\n";
    let open = serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen",
        "params": { "textDocument": { "uri": uri, "languageId": "latex", "version": 1, "text": text } } });
    // nothing runs on an open: only the installation's names go out
    assert!(gui.lsp(open).iter().all(|m| m["method"] == "satex/names"));
    let out = gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "method": "satex/analyze", "params": {} }));
    let published = out
        .iter()
        .find(|m| m["method"] == "textDocument/publishDiagnostics" && m["params"]["uri"] == uri.as_str())
        .unwrap_or_else(|| panic!("no diagnostics for {uri}: {out:?}"));
    let said = published["params"]["diagnostics"].to_string();
    assert!(said.contains("undefinedname"), "{said}");
}

/// Files landing outside the documents (a package bundle) keep the checkpoints whose lookups they leave alone.
/// A name looked for and missed is looked for again, so an `\\input` of a file that came since reads it.
/// Pins the checkpoint reuse after a bundle lands, which used to rerun the preamble after each fetch.
#[test]
fn gui_reads_a_file_that_landed_since_the_last_run() {
    let text = "\\input late\n\\latemacro\n";
    let gui = Gui::start("landed", &[("main.tex", text)]);
    let uri = format!("file://{}", gui.dir.join("main.tex").to_string_lossy());
    let flags = ["--no-packages", "--no-classes", "--set", "load.format=false", "--set", "texmf.kpsewhich=false"];
    let args = [&flags[..], &["-f", "main.tex"][..]].concat();
    gui.page("POST", "/__satex/lsp/reset?s=t", &serde_json::json!({ "args": args, "cwd": gui.dir }).to_string());
    gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
    gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen",
        "params": { "textDocument": { "uri": uri, "languageId": "latex", "version": 1, "text": text } } }));
    let said = |params: serde_json::Value| {
        let out = gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "method": "satex/analyze", "params": params }));
        let published = out.iter().filter(|m| m["method"] == "textDocument/publishDiagnostics");
        published.map(|m| m["params"]["diagnostics"].to_string()).collect::<String>()
    };
    let before = said(serde_json::json!({ "first": uri }));
    assert!(before.contains("latemacro"), "{before}");
    std::fs::write(gui.dir.join("late.tex"), "\\let\\latemacro\\relax\n").unwrap();
    let after = said(serde_json::json!({ "first": uri, "files": true }));
    assert!(!after.contains("latemacro"), "{after}");
}

/// Bug: an edit of the preamble ran twice in the playground, once for the edit and once for each package that landed
/// meanwhile, asked for or not.
#[test]
fn gui_runs_once_when_files_land_that_no_run_asked_for() {
    let text = "\\undefinedname\n\\input late\n\\bye\n";
    let gui = Gui::start("landed-beside", &[("main.tex", text)]);
    let uri = format!("file://{}", gui.dir.join("main.tex").to_string_lossy());
    let flags = ["--no-packages", "--no-classes", "--set", "load.format=false", "--set", "texmf.kpsewhich=false"];
    // beside the project, as the installation is: what lands in the project's own folder may be a new root
    let tree = gui.dir.with_extension("tree");
    std::fs::create_dir_all(&tree).unwrap();
    let search = format!("search_paths=[{}]", tree.display());
    let args = [&flags[..], &["--set", &search, "-f", "main.tex"][..]].concat();
    gui.page("POST", "/__satex/lsp/reset?s=t", &serde_json::json!({ "args": args, "cwd": gui.dir }).to_string());
    gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
    gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen",
        "params": { "textDocument": { "uri": uri, "languageId": "latex", "version": 1, "text": text } } }));
    // the runs an analysis made, and the findings it sent last
    let analyzed = |params: serde_json::Value| {
        let out = gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "method": "satex/analyze", "params": params }));
        let runs = out.iter().filter(|m| m["method"] == "satex/runInfo").count();
        let found = out.iter().rfind(|m| m["method"] == "textDocument/publishDiagnostics");
        (runs, found.map(|m| m["params"]["diagnostics"].clone()).unwrap_or_default())
    };
    let (runs, before) = analyzed(serde_json::json!({ "first": uri }));
    assert!(runs == 1 && before.to_string().contains("undefinedname"), "{runs} {before}");
    std::fs::write(tree.join("beside.tex"), "\\relax\n").unwrap();
    assert_eq!(analyzed(serde_json::json!({ "first": uri, "files": true })), (0, before.clone()));
    std::fs::write(tree.join("late.tex"), "\\let\\undefinedname\\relax\\nowundefined\n").unwrap();
    let (runs, after) = analyzed(serde_json::json!({ "first": uri, "files": true }));
    let _ = std::fs::remove_dir_all(&tree);
    assert!(runs == 1 && after != before, "{runs} {after}");
}

/// Bug: a question sent with a new text (the fixes of findings just shown, the marks at the caret, a listing) ran the
/// whole document before it answered, unseen by the page, which took no key's question meanwhile.
#[test]
fn gui_questions_start_no_run() {
    let text = |name: &str| {
        format!("\\catcode`\\{{=1 \\catcode`\\}}=2 \\def\\{name}{{\\relax}}\\{name}\n\\undefinedname\n\\bye\n")
    };
    let gui = Gui::start("questions", &[("main.tex", &text("one"))]);
    let path = gui.dir.join("main.tex");
    let uri = format!("file://{}", path.to_string_lossy());
    let flags = ["--no-packages", "--no-classes", "--set", "load.format=false", "--set", "texmf.kpsewhich=false"];
    let args = [&flags[..], &["-f", "main.tex"][..]].concat();
    gui.page("POST", "/__satex/lsp/reset?s=t", &serde_json::json!({ "args": args, "cwd": gui.dir }).to_string());
    gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
    let runs = |out: &[serde_json::Value]| out.iter().filter(|m| m["method"] == "satex/runInfo").count();
    let analyze = || {
        let params = serde_json::json!({ "first": uri });
        runs(&gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "method": "satex/analyze", "params": params })))
    };
    gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen",
        "params": { "textDocument": { "uri": uri, "languageId": "latex", "version": 1, "text": text("one") } } }));
    assert_eq!(analyze(), 1);
    gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didChange",
        "params": { "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": text("two") }] } }));
    let (doc, at) = (serde_json::json!({ "uri": uri }), serde_json::json!({ "line": 1, "character": 3 }));
    let query = serde_json::json!({ "file": path, "queries": [{ "type": "definitions" }] });
    let questions = [
        (
            "textDocument/codeAction",
            serde_json::json!({ "textDocument": doc, "range": { "start": at, "end": at }, "context": { "diagnostics": [] } }),
        ),
        ("textDocument/documentHighlight", serde_json::json!({ "textDocument": doc, "position": at })),
        ("textDocument/completion", serde_json::json!({ "textDocument": doc, "position": at })),
        ("workspace/executeCommand", serde_json::json!({ "command": "satex/query", "arguments": [query] })),
    ];
    for (id, (method, params)) in questions.iter().enumerate() {
        let out = gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "id": id + 2, "method": method, "params": params }));
        let reply = out.iter().find(|m| m["id"] == id + 2).unwrap_or_else(|| panic!("{method}: {out:?}"));
        assert!(runs(&out) == 0 && reply["error"].is_null(), "{method}: {out:?}");
    }
    assert_eq!(analyze(), 1, "the edit's own run");
    let out =
        gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "id": 9, "method": questions[3].0, "params": questions[3].1 }));
    assert!(serde_json::json!(out).to_string().contains("two"), "{out:?}");
}

#[test]
fn gui_runs_the_shown_document_first_and_no_other_unasked() {
    // Documents that sort before `main.tex`: a folder of them must not run them all, nor start from the first.
    // `main.tex` has the longest name in its text, so it is the longest document.
    let doc = |n: &str| {
        let stem = n.trim_end_matches(".tex");
        format!("\\documentclass{{article}}\\begin{{document}}\\undefined{stem}\\end{{document}}\n")
    };
    let names = ["a.tex", "b.tex", "c.tex", "d.tex", "main.tex"];
    let texts: Vec<String> = names.iter().map(|n| doc(n)).collect();
    let files: Vec<(&str, &str)> = names.iter().zip(&texts).map(|(n, t)| (*n, t.as_str())).collect();
    let gui = Gui::start("order", &files);
    let local: serde_json::Value = serde_json::from_str(&gui.page("GET", "/__satex/local", "").1).unwrap();
    assert_eq!(local["root"], "main.tex", "the root is the one the command line would take");
    let flags = ["--no-packages", "--no-classes", "--set", "load.format=false", "--set", "texmf.kpsewhich=false"];
    let args = [&flags[..], &["-f", "main.tex"][..]].concat();
    let reset = serde_json::json!({ "args": args, "cwd": gui.dir });
    gui.page("POST", "/__satex/lsp/reset?s=t", &reset.to_string());
    gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
    let uri = |n: &str| format!("file://{}", gui.dir.join(n).to_string_lossy());
    let open = |n: &str| {
        let doc = serde_json::json!({ "uri": uri(n), "languageId": "latex", "version": 1, "text": doc(n) });
        gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": { "textDocument": doc } }));
    };
    // The files published, in the order their runs ended: streamed lines first, then the replies.
    // `satex/more` says other files wait: the page asks for them apart, so the shown file's findings never wait
    // for an input no root reads any more (a minute in the browser).
    let analyze = |first: &str| -> Vec<String> {
        let mut all = gui
            .lsp(serde_json::json!({ "jsonrpc": "2.0", "method": "satex/analyze", "params": { "first": uri(first) } }));
        if all.iter().any(|m| m["method"] == "satex/more") {
            all.extend(gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "method": "satex/analyze", "params": {} })));
        }
        let published = all.iter().filter(|m| m["method"] == "textDocument/publishDiagnostics");
        published
            .filter_map(|m| m["params"]["uri"].as_str())
            .map(|u| u.rsplit('/').next().unwrap().to_string())
            .collect()
    };
    open("main.tex");
    assert_eq!(analyze("main.tex"), ["main.tex"], "only the opened document runs");
    // Nothing to run (the page went back to a file): its findings come again, ending the page's run.
    // Without them the status said "Analyzing" for 10 s after a file switch.
    assert_eq!(analyze("main.tex"), ["main.tex"], "a run with nothing to do still answers the shown file");
    // opened in turn, the shown one named: it runs first, then the latest opened
    for n in ["a.tex", "b.tex", "c.tex"] {
        open(n);
    }
    assert_eq!(analyze("a.tex"), ["a.tex", "c.tex", "b.tex"]);
}

/// What a `\\` offers never waits for a run: the page holds the names in force and offers them itself. The server
/// sends them unasked (`satex/names`): those of no document when the first file opens, before any run, then each
/// run's, only when they changed. Asked per `\\`, the list came after the run (seconds; user 2026-12-24).
#[test]
fn gui_sends_the_names_in_force_before_the_first_run_and_when_they_change() {
    let text = |extra: &str, body: &str| {
        format!(
            // no format gives these characters their meaning
            "\\catcode`\\{{=1 \\catcode`\\}}=2 \\catcode`\\#=6 \\documentclass{{article}}\n\\def\\quokka#1{{#1}}{extra}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
        )
    };
    let first = text("", "x");
    let gui = Gui::start("names", &[("main.tex", &first)]);
    let flags = ["--no-packages", "--no-classes", "--set", "load.format=false", "--set", "texmf.kpsewhich=false"];
    let args = [&flags[..], &["-f", "main.tex"][..]].concat();
    gui.page("POST", "/__satex/lsp/reset?s=t", &serde_json::json!({ "args": args, "cwd": gui.dir }).to_string());
    gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
    let uri = format!("file://{}", gui.dir.join("main.tex").to_string_lossy());
    // The `satex/names` among a message's notifications: (its file, its names).
    let names = |out: Vec<serde_json::Value>| -> Vec<(serde_json::Value, Vec<String>)> {
        let sent = out.into_iter().filter(|m| m["method"] == "satex/names");
        sent.map(|m| {
            let records = m["params"]["records"].as_array().cloned().unwrap_or_default();
            (
                m["params"]["file"].clone(),
                records.iter().filter_map(|r| Some(r["name"].as_str()?.to_string())).collect(),
            )
        })
        .collect()
    };
    let doc = serde_json::json!({ "uri": uri, "languageId": "latex", "version": 1, "text": first });
    let opened = names(gui.lsp(
        serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": { "textDocument": doc } }),
    ));
    assert_eq!(opened.len(), 1, "one list when the file opens, before any run");
    assert!(opened[0].0.is_null(), "of no document: {}", opened[0].0);
    let has = |list: &[String], name: &str| list.iter().any(|n| n == name);
    assert!(has(&opened[0].1, "\\par") && !has(&opened[0].1, "\\quokka"), "the installation's names only");
    let analyze =
        || gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "method": "satex/analyze", "params": { "first": uri } }));
    let ran = names(analyze());
    assert_eq!(ran.len(), 1, "one list per run");
    assert!(ran[0].0.as_str().is_some_and(|f| f.ends_with("main.tex")), "of the run's root: {}", ran[0].0);
    assert!(has(&ran[0].1, "\\quokka") && has(&ran[0].1, "\\par"), "the document's names and the installation's");
    let change = |version: u32, text: String| {
        let params = serde_json::json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text }] });
        gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didChange", "params": params }));
        names(analyze())
    };
    // natively another thread builds the installation's index: its common names come with a later run's list, once
    let since = std::time::Instant::now();
    let mut version = 2;
    while !change(version, text("", &format!("x {version}"))).is_empty() {
        assert!(since.elapsed().as_secs() < 60, "a run that defines the same names sends none");
        std::thread::sleep(std::time::Duration::from_millis(200));
        version += 1;
    }
    let more = change(version + 1, text("\\def\\wombat{}", "x y"));
    assert!(more.len() == 1 && has(&more[0].1, "\\wombat"), "a new name: the list again");
}

/// The page's editors leave alone what the run read verbatim and load nothing it has: `satex/names` says both, so
/// neither is a list of names in the page.
#[test]
fn gui_names_say_what_was_loaded_and_read_verbatim() {
    if !crate::support::installed() {
        return;
    }
    let main = "\\documentclass{article}\n\\usepackage{fancyvrb,url,mathtools,alltt}\n\\usepackage[most]{tcolorbox}\n\\newenvironment{mine}{\\verbatim}{\\endverbatim}\n\\begin{document}\n\\section{S}\nA \\Verb|a{b| B \\url{a%b} C \\textbf{d}\n\\begin{mine}\n\\foo{\n\\end{mine}\n\\begin{tcblisting}{}\n\\foo{\n\\end{tcblisting}\n\\begin{alltt}\na\n\\end{alltt}\n\\end{document}\n";
    let gui = Gui::start("verbatim", &[("main.tex", main)]);
    gui.page("POST", "/__satex/lsp/reset?s=t", &serde_json::json!({ "args": [], "cwd": gui.dir }).to_string());
    gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
    let uri = format!("file://{}", gui.dir.join("main.tex").to_string_lossy());
    let doc = serde_json::json!({ "uri": uri, "languageId": "latex", "version": 1, "text": main });
    let open =
        serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": { "textDocument": doc } });
    gui.lsp(open);
    // the page asks for the run itself
    let ran = gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "method": "satex/analyze", "params": { "first": uri } }));
    let of_run = |m: &&serde_json::Value| m["method"] == "satex/names" && m["params"]["loaded"].is_array();
    let sent = ran.iter().find(of_run).expect("the run's names")["params"].clone();
    let has = |list: &serde_json::Value, name: &str| list.as_array().is_some_and(|l| l.iter().any(|n| n == name));
    assert!(has(&sent["loaded"], "amsmath") && has(&sent["loaded"], "mathtools"), "{}", sent["loaded"]);
    let (envs, commands) = (&sent["verbatim"]["envs"], &sent["verbatim"]["commands"]);
    assert!(has(envs, "mine") && has(envs, "tcblisting") && !has(envs, "document"), "{envs}");
    let lines = &sent["verbatim"]["lines"];
    assert!(has(lines, "alltt") && !has(lines, "document"), "{lines}");
    assert!(has(commands, "Verb") && !has(commands, "section") && !has(commands, "textbf"), "{commands}");
}

/// A chapter opened alone is offered what its root's text loads, before any run, under the root's name, where the page
/// looks. Bug pinned: its own text loads nothing, so the page had the kernel's names only.
#[test]
fn gui_names_a_chapter_by_its_root_before_a_run() {
    if !crate::support::installed() {
        return;
    }
    let main = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\input{part}\n\\end{document}\n";
    let gui = Gui::start("chapter", &[("main.tex", main), ("part.tex", "text\n")]);
    let reset = serde_json::json!({ "args": [], "cwd": gui.dir });
    gui.page("POST", "/__satex/lsp/reset?s=t", &reset.to_string());
    gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
    let uri = format!("file://{}", gui.dir.join("part.tex").to_string_lossy());
    let doc = serde_json::json!({ "uri": uri, "languageId": "latex", "version": 1, "text": "text\n" });
    let open =
        serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": { "textDocument": doc } });
    let unread = |out: Vec<serde_json::Value>| {
        out.into_iter().find(|m| m["method"] == "satex/names" && m["params"]["unread"] == true)
    };
    let mut sent = unread(gui.lsp(open));
    // natively another thread builds the index: the next edit asks again
    let since = std::time::Instant::now();
    for version in 2.. {
        if sent.is_some() || since.elapsed().as_secs() > 60 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        let params = serde_json::json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": format!("text {version}\n") }] });
        sent = unread(
            gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didChange", "params": params })),
        );
    }
    let sent = sent.expect("names before a run");
    assert!(sent["params"]["file"].as_str().is_some_and(|f| f.ends_with("main.tex")), "{}", sent["params"]["file"]);
    let records = sent["params"]["records"].as_array().unwrap();
    for name in ["\\subsection", "\\includegraphics"] {
        assert!(records.iter().any(|r| r["name"] == name && r["load"] == false), "{name}");
    }
}

/// In the first moment of a page, no run made, a kernel command is offered and written with the arguments the shipped
/// index says a call reads under the text's class (`~caption`), unless a package the text loads defines it itself. Bug
/// pinned: the names sent for the text left the kernel's out and a taken one was tried without the class first, so
/// `\\captio`, Tab, `Q` wrote `\\captionQ`. `mm` is what no trial of `\\label` says: the answer is the index's, no run's.
#[test]
fn gui_says_what_kernel_commands_take_before_a_run() {
    if !crate::support::installed() {
        return;
    }
    let index =
        "article.cls#1\t=section#som\t~caption#om\t~label#mm\ncaption.sty#1\t=caption#som\nodd.sty#1\t=caption\n";
    // the installation's trees beside it: the bundle holds no kernel
    let installed = satex::analysis::machine::Machine::analyze("", None, &crate::support::config());
    let roots = serde_json::json!(installed.distribution.roots);
    for (loads, takes) in [("", Some("om")), ("\\usepackage{caption}\n", Some("som")), ("\\usepackage{odd}\n", None)] {
        let text = format!("\\documentclass{{article}}\n{loads}\\begin{{document}}\nx\n\\end{{document}}\n");
        let gui = Gui::start("kernel-first", &[("main.tex", &text), ("texmf.bundle/exports.tsv", index)]);
        let bundle = format!("texmf.bundle={}", gui.dir.join("texmf.bundle").display());
        let reset =
            serde_json::json!({ "args": ["--set", format!("texmf.roots={roots}"), "--set", bundle], "cwd": gui.dir });
        gui.page("POST", "/__satex/lsp/reset?s=t", &reset.to_string());
        gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
        let uri = format!("file://{}", gui.dir.join("main.tex").to_string_lossy());
        let doc = serde_json::json!({ "uri": uri, "languageId": "latex", "version": 1, "text": text });
        let sent = gui.lsp(
            serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": { "textDocument": doc } }),
        );
        let unread = |m: &&serde_json::Value| m["method"] == "satex/names" && m["params"]["unread"] == true;
        let names = sent.iter().find(unread).expect("the names the text brings")["params"]["records"].clone();
        let rows = |name: &str| names.as_array().unwrap().iter().filter(|r| r["name"] == name).collect::<Vec<_>>();
        for (name, args) in [("\\caption", takes), ("\\label", Some("mm"))] {
            let said: Vec<_> = rows(name).iter().map(|r| r["args"].as_str()).collect();
            assert_eq!(said, [args], "{name} after {loads:?}");
        }
        let taken = |label: &str| {
            let params = serde_json::json!({ "label": label, "data": { "fill": true, "uri": uri } });
            let asked =
                serde_json::json!({ "jsonrpc": "2.0", "id": 7, "method": "completionItem/resolve", "params": params });
            gui.lsp(asked).iter().find(|m| m["id"] == 7).expect("an answer")["result"]["data"]["insert"].clone()
        };
        assert_eq!(taken("label"), "label{$1}{$2}$0", "after {loads:?}");
        if takes.is_some() {
            assert_eq!(taken("caption"), "caption{$1}$0", "after {loads:?}");
        }
    }
}

/// The arguments of the names offered first reach the page: not with the run's findings, whose names go out at once,
/// but in the round `satex/more` asks for once the page is quiet. Bug pinned: the server of one thread never did its
/// idle work, so `\\includegraphics` and `\\subsection` were written without braces in the browser alone.
#[test]
fn gui_sends_the_arguments_of_commands_once_the_page_is_quiet() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\nx\n\\end{document}\n";
    let gui = Gui::start("arguments", &[("main.tex", text)]);
    let reset = serde_json::json!({ "args": ["-f", "main.tex"], "cwd": gui.dir });
    gui.page("POST", "/__satex/lsp/reset?s=t", &reset.to_string());
    gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
    let uri = format!("file://{}", gui.dir.join("main.tex").to_string_lossy());
    let doc = serde_json::json!({ "uri": uri, "languageId": "latex", "version": 1, "text": text });
    gui.lsp(
        serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": { "textDocument": doc } }),
    );
    // asked as an item is taken, before a run: from the kernel, and from a load of the item's package
    let taken = |label: &str, package: Option<&str>| {
        let params = serde_json::json!({ "label": label, "data": { "fill": true, "uri": uri, "package": package } });
        let out = gui.lsp(
            serde_json::json!({ "jsonrpc": "2.0", "id": 7, "method": "completionItem/resolve", "params": params }),
        );
        let answer = out.iter().find(|m| m["id"] == 7).expect("an answer");
        answer["result"]["data"]["insert"].as_str().unwrap_or_default().matches('{').count()
            - answer["result"]["data"]["insert"].as_str().unwrap_or_default().matches("${").count()
    };
    assert_eq!(taken("newcommand", None), 2);
    assert_eq!(taken("subsection", Some("article")), 1);
    assert_eq!(taken("includegraphics", Some("graphicx")), 1);
    // an environment (`CompletionItemKind.Module`) gets its braces the same way
    let params = serde_json::json!({ "label": "tabular", "kind": 9, "data": { "fill": true, "uri": uri } });
    let out =
        gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "id": 8, "method": "completionItem/resolve", "params": params }));
    assert_eq!(out.iter().find(|m| m["id"] == 8).expect("an answer")["result"]["data"]["insert"], "{$1}");
    let analyze = |params: serde_json::Value| {
        gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "method": "satex/analyze", "params": params }))
    };
    let ran = analyze(serde_json::json!({ "first": uri }));
    assert!(ran.iter().any(|m| m["method"] == "satex/more"), "the idle work waits for a quiet page");
    let quiet = analyze(serde_json::json!({}));
    // tried ahead: what an author can type, not the thousands of names inside expl3 (it kept a core busy for minutes)
    let tried =
        quiet.iter().filter(|m| m["params"]["why"] == "its arguments").filter_map(|m| m["params"]["probe"].as_str());
    let untyped: Vec<&str> = tried.filter(|n| !satex::linter::shared::writable(n.trim_start_matches('\\'))).collect();
    assert!(untyped.is_empty(), "{untyped:?}");
    let names = quiet.iter().find(|m| m["method"] == "satex/names").expect("the names again, with their arguments");
    let records = names["params"]["records"].as_array().unwrap();
    for (name, want) in [("\\includegraphics", 1), ("\\subsection", 1), ("\\newcommand", 2), ("\\usepackage", 1)] {
        let row = records.iter().find(|r| r["name"] == name).expect(name);
        assert_eq!(row["args"].as_str().map(|a| a.matches('m').count()), Some(want), "{row}");
    }
    let again = analyze(serde_json::json!({}));
    assert!(!again.iter().any(|m| m["method"] == "satex/more"), "done once: {again:?}");
}

/// The Typeset view does not wait for the lints: `satex/analyze` with `typeset` sends `satex/typesetRows`, of the text's version, before the findings,
/// equal to what `satex/typeset` answers after the run.
/// The rows must be the run's own, not a guess, and come before publishDiagnostics (2026-11-17).
#[test]
fn gui_sends_the_typeset_rows_before_the_findings() {
    // no format is loaded: until a font is chosen, `\\nullfont` has none of the words (tex.web § 232)
    let text = "\\font\\f=cmr10 \\f\\documentclass{article}\\begin{document}\nSome words\\undefinedname{} here.\n\\end{document}\n";
    let gui = Gui::start("rows", &[("main.tex", text)]);
    let uri = format!("file://{}", gui.dir.join("main.tex").to_string_lossy());
    let flags = ["--no-packages", "--no-classes", "--set", "load.format=false", "--set", "texmf.kpsewhich=false"];
    let args = [&flags[..], &["-f", "main.tex"][..]].concat();
    let reset = serde_json::json!({ "args": args, "cwd": gui.dir });
    gui.page("POST", "/__satex/lsp/reset?s=t", &reset.to_string());
    gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
    let open = serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen",
        "params": { "textDocument": { "uri": uri, "languageId": "latex", "version": 7, "text": text } } });
    gui.lsp(open);
    let out = gui.lsp(
        serde_json::json!({ "jsonrpc": "2.0", "method": "satex/analyze", "params": { "first": uri, "typeset": uri } }),
    );
    let at = |method: &str| out.iter().position(|m| m["method"] == method && m["params"]["uri"] == uri.as_str());
    let (rows, published) =
        (at("satex/typesetRows").expect("early rows"), at("textDocument/publishDiagnostics").unwrap());
    assert!(rows < published, "{out:?}");
    assert_eq!(out[rows]["params"]["version"], 7);
    let asked = gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "id": 2, "method": "satex/typeset",
        "params": { "textDocument": { "uri": uri } } }));
    let answer = asked.iter().find(|m| m["id"] == 2).unwrap();
    assert_eq!(out[rows]["params"]["rows"], answer["result"]);
    assert!(answer["result"].to_string().contains("Some words"), "{answer:?}");
}

/// Rows go out in parts of `lsp.rows_per_message`, whole with the last one, a paragraph preview as a patch, and the next
/// run's rows without those before the edit: no message holds the document's rows, none resends them per key.
/// Pins the playground's out-of-memory at 737 pages (2026-11-21): one message held every row (copied twice, 4.5 GB), and each preview resent them all.
#[test]
fn gui_sends_the_typeset_rows_in_parts_and_a_preview_as_a_patch() {
    if !crate::support::installed() {
        return;
    }
    const PART: usize = 2;
    let text = "\\documentclass{article}\n\\begin{document}\nA first paragraph with a few words in it.\n\nA second \
                paragraph that the edits change.\n\nA third paragraph that follows it.\n\nA fourth paragraph.\n\nA \
                fifth paragraph, the last one.\n\\end{document}\n";
    let gui = Gui::start("parts", &[("main.tex", text)]);
    let uri = format!("file://{}", gui.dir.join("main.tex").to_string_lossy());
    let part = format!("lsp.rows_per_message={PART}");
    let reset = serde_json::json!({ "args": ["--set", part, "--set", "clock=2026-11-20T12:00", "-f", "main.tex"], "cwd": gui.dir });
    gui.page("POST", "/__satex/lsp/reset?s=t", &reset.to_string());
    gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
    let analyze = |method: &str, version: u32, text: &str| {
        let doc = match method {
            "textDocument/didOpen" => {
                serde_json::json!({ "textDocument": { "uri": uri, "languageId": "latex", "version": version, "text": text } })
            }
            _ => {
                serde_json::json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text }] })
            }
        };
        gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "method": method, "params": doc }));
        let all = gui.lsp(
            serde_json::json!({ "jsonrpc": "2.0", "method": "satex/analyze", "params": { "first": uri, "typeset": uri } }),
        );
        let rows = all.into_iter().filter(|m| m["method"] == "satex/typesetRows" && m["params"]["uri"] == uri.as_str());
        rows.map(|m| m["params"].clone()).collect::<Vec<_>>()
    };
    let rows_of = |m: &serde_json::Value| m["rows"].as_array().cloned().unwrap_or_default();
    // the final rows of the messages `sent`: parts in turn, none over the limit, the last one says so
    let whole = |sent: &[serde_json::Value]| -> (u64, Vec<serde_json::Value>) {
        let parts: Vec<_> = sent.iter().filter(|m| m["preview"].is_null()).collect();
        assert!(parts.len() > 1, "more rows than one part holds: {sent:?}");
        for (k, m) in parts.iter().enumerate() {
            assert_eq!((m["part"].as_u64(), m["more"].as_bool()), (Some(k as u64), Some(k + 1 < parts.len())), "{m}");
            assert!(rows_of(m).len() <= PART && m["serial"] == parts[0]["serial"], "{m}");
        }
        (parts[0]["serial"].as_u64().expect("a serial"), parts.iter().flat_map(|m| rows_of(m)).collect())
    };
    let asked = |id: u32| {
        let out = gui.lsp(serde_json::json!({ "jsonrpc": "2.0", "id": id, "method": "satex/typeset",
            "params": { "textDocument": { "uri": uri } } }));
        out.iter().find(|m| m["id"] == id).unwrap()["result"].clone()
    };
    let (serial, base) = whole(&analyze("textDocument/didOpen", 1, text));
    assert_eq!(serde_json::Value::Array(base.clone()), asked(2), "the parts are the run's rows");
    // a word typed in the second paragraph: its rows come first, as a patch of the rows above
    let edited = text.replacen("the edits change", "an edit changed", 1);
    let sent = analyze("textDocument/didChange", 2, &edited);
    let patch = sent.iter().find(|m| !m["patch"].is_null()).unwrap_or_else(|| panic!("no patch: {sent:?}"));
    let (at, fresh) = (patch["patch"]["at"].as_u64().unwrap() as usize, rows_of(patch));
    let drop: Vec<usize> =
        patch["patch"]["drop"].as_array().unwrap().iter().map(|k| k.as_u64().unwrap() as usize).collect();
    assert_eq!((patch["patch"]["base"].as_u64(), patch["preview"].as_bool()), (Some(serial), Some(true)), "{patch}");
    assert!(
        fresh.len() < base.len() / 2 && fresh.iter().any(|r| r["detail"].to_string().contains("an edit changed")),
        "{patch}"
    );
    assert!(
        !drop.is_empty()
            && drop.contains(&at)
            && drop.iter().all(|&k| base[k]["detail"].to_string().contains("second")),
        "{patch}"
    );
    // laid over the base it gives the edited run's own rows (the preview's run shipped none)
    let unplaced = |rows: Vec<serde_json::Value>| -> Vec<serde_json::Value> {
        let strip = |mut r: serde_json::Value| {
            r.as_object_mut().map(|o| o.remove("placed"));
            r
        };
        rows.into_iter().map(strip).collect()
    };
    let kept = base[at..].iter().enumerate().filter(|(k, _)| !drop.contains(&(at + k))).map(|(_, r)| r.clone());
    let patched: Vec<_> = base[..at].iter().cloned().chain(fresh).chain(kept).collect();
    // the edited run's own rows: those before the edit stand (`keep` of the rows `base`), the rest come
    let (next, rest) = whole(&sent);
    let last = sent.iter().find(|m| m["preview"].is_null()).unwrap();
    let keep = last["keep"].as_u64().expect("rows kept") as usize;
    assert_eq!((next, last["base"].as_u64()), (serial + 1, Some(serial)), "each final set has its own serial: {last}");
    assert!(keep >= 1 && keep <= at, "the rows before the edited paragraph stand: {keep}, edit at row {at}");
    let now: Vec<_> = base[..keep].iter().cloned().chain(rest).collect();
    assert_eq!(serde_json::Value::Array(now.clone()), asked(3), "kept rows and sent rows are the run's rows");
    assert_eq!(unplaced(patched), unplaced(now), "{sent:?}");
}

/// A gui build copies what TeX may read, ignored files too: a generated, `.gitignore`d style went missing
/// and the build stopped at "File `lib/gen.sty' not found" while the analysis found it.
/// Hidden folders and ignored build files stay out; a tracked `.bbl` stays in.
#[test]
fn gui_builds_copy_ignored_inputs_but_no_build_files() {
    let dir = crate::support::scratch_dir(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target/scratch/gui-test")
            .join(format!("{}-inputs", std::process::id())),
    );
    let files = [
        ".git/config",
        ".gitignore",
        ".latexmkrc",
        ".satex-build/state",
        "main.tex",
        "main.bbl",
        "lib/gen.sty",
        "fig/plot.pdf",
        "out/main.aux",
        "out/main.log",
        "out/main.synctex.gz",
    ];
    for f in files {
        std::fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
        std::fs::write(dir.join(f), "x").unwrap();
    }
    std::fs::write(dir.join(".gitignore"), "lib/gen.sty\n*.pdf\nout/\n").unwrap();
    let mut got: Vec<String> = satex::cli::gui::compile::inputs(&dir).into_iter().map(|(_, n)| n).collect();
    got.sort();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(got, [".gitignore", ".latexmkrc", "fig/plot.pdf", "lib/gen.sty", "main.bbl", "main.tex"]);
}

/// A build runs what a project's files say (a `latexmkrc` is a Perl program), so a folder builds only on the user's first click,
/// which is remembered.
/// Otherwise a page with automatic builds would run any project the moment it was opened.
#[test]
fn the_first_build_of_a_folder_needs_the_users_click() {
    let sets = ["--set", "compile.max_request=1MiB"];
    let gui = Gui::with("trust", &[("main.tex", "\\documentclass{article}\n")], &sets);
    let build = |asked: bool| {
        // no main file: past the question, the build ends before any TeX runs
        let ask = serde_json::json!({ "files": {}, "asked": asked });
        gui.page("POST", "/__satex/compile", &ask.to_string()).1
    };
    let page = || gui.page("GET", "/play/", "").1;
    assert!(build(false).contains("Click Compile"), "{}", build(false));
    assert!(page().contains("\"trusted\":false"), "{}", page());
    assert!(build(true).contains("no main file"), "{}", build(true));
    assert!(build(false).contains("no main file"), "{}", build(false));
    assert!(page().contains("\"trusted\":true"), "{}", page());
}

/// A build that gives no PDF must not pass an earlier build's pages off as its own.
/// TeX that dies or sets no page leaves the old PDF in place, and the page showed it as this build's.
#[test]
fn a_build_without_pages_does_not_show_the_folders_pdf() {
    let gui = Gui::start("fatal", &[("main.tex", ""), ("main.pdf", "%PDF-1.4 of last week")]);
    let build = |body: &str| -> serde_json::Value {
        let text = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
        let files = serde_json::json!({ "main.tex": text });
        let ask = serde_json::json!({ "main": "main.tex", "files": files, "asked": true, "pages": false });
        let answer = gui.page("POST", "/__satex/compile", &ask.to_string()).1;
        let last = answer.lines().rev().find(|l| l.contains("\"records\"")).unwrap_or_else(|| panic!("{answer}"));
        serde_json::from_str(last).unwrap_or_else(|e| panic!("{e}: {last}"))
    };
    for (body, says) in [("\\input{gone}", "no output PDF file produced"), ("", "No pages of output.")] {
        let none = build(body);
        assert!(none["log"].as_str().unwrap().contains(says), "{}", none["log"]);
        assert!(none["pdf"].is_null() && none["words"].is_null(), "{} {}", none["pdf"], none["words"]);
        // it is offered as what it is
        assert_eq!(none["older"], "main.pdf");
    }
    let one = build("one");
    assert!(one["pdf"] == "main.pdf" && one["older"].is_null(), "{} {}", one["pdf"], one["older"]);
}

/// The two page servers run programs, so each answers its own page only, through the one door `accept`.
/// Otherwise the playground took a build from any web page the developer had open, and either server reserved memory for any length a request named.
#[test]
fn a_page_server_refuses_other_pages_and_oversized_requests() {
    use satex::cli::gui::http;
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            if let Ok(Some(req)) = http::accept(&mut stream, port, 1000, |_| true) {
                let _ = http::status(&mut stream, "200 OK", "");
                if req.path == "/quit" {
                    return;
                }
            }
        }
    });
    let ask = |target: &str, headers: &str, body: &str| {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.set_read_timeout(Some(std::time::Duration::from_secs(15))).unwrap();
        let _ = stream.write_all(format!("POST {target} HTTP/1.1\r\n{headers}\r\n{body}").as_bytes());
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
        answer
    };
    let host = format!("Host: 127.0.0.1:{port}\r\n");
    assert!(ask("/", &host, "").contains("200 OK"), "a program of this machine");
    for page in [format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}")] {
        assert!(ask("/", &format!("{host}Origin: {page}\r\n"), "").contains("200 OK"), "{page}");
    }
    for page in ["https://evil.example", "null", "http://127.0.0.1:1", "http://localhost.evil.example"] {
        // refused by its head: the body it announces is not waited for, nor kept
        assert!(ask("/", &format!("{host}Origin: {page}\r\nContent-Length: 900\r\n"), "").contains("403"), "{page}");
    }
    assert!(ask("/", &format!("Host: evil.example:{port}\r\n"), "").contains("403"));
    assert!(ask("/", "", "").contains("403"), "no host");
    assert!(ask("/", &format!("{host}Content-Length: 999999999999\r\n"), "").contains("413"));
    assert!(ask("/", &format!("{host}Content-Length: 99999999999999999999999\r\n"), "").contains("413"));
    assert!(ask("/", &format!("{host}X: {}\r\n", "x".repeat(70_000)), "").contains("431"), "a head without end");
    assert!(ask("/quit", &format!("{host}Content-Length: 2\r\n"), "ab").contains("200 OK"));
    server.join().unwrap();
}

/// A build's files keep the names and the text the project gave them, on the page's own address. Opened there they show,
/// and run nothing: no page, no script, no picture that is a page. The page's own HTML takes no handler from a text.
/// Pins an HTML file of a build that opened as a page of the server, with its cookie.
#[test]
fn a_file_of_a_build_is_no_page_of_the_server() {
    use satex::cli::gui::http;
    let served = |name: &str, body: &[u8], build: bool| {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let mut asks = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut stream, _) = listener.accept().unwrap();
        match build {
            true => http::inert(&mut stream, "GET", name, body.to_vec()).unwrap(),
            false => http::send_fresh(&mut stream, "GET", name, body.to_vec()).unwrap(),
        }
        drop(stream);
        let mut answer = Vec::new();
        asks.read_to_end(&mut answer).unwrap();
        String::from_utf8_lossy(&answer).split("\r\n\r\n").next().unwrap().to_string()
    };
    let files: [(&str, &[u8], &str); 7] = [
        ("a.html", b"<script>1</script>", "text/plain"),
        ("a.js", b"1", "text/plain"),
        ("a.xhtml", b"<html/>", "text/plain"),
        ("a.svg", b"<svg/>", "image/svg+xml"),
        ("a.log", b"This is TeX", "text/plain"),
        ("a.html", b"\xff<script>", "application/octet-stream"),
        ("a.png", b"\x89PNG", "image/png"),
    ];
    for (name, body, kind) in files {
        let head = served(name, body, true);
        assert!(head.contains(&format!("Content-Type: {kind}")) && head.contains("nosniff"), "{name}: {head}");
        assert!(head.contains("Content-Security-Policy: sandbox;"), "{name}: {head}");
    }
    assert!(served("a.pdf", b"%PDF-", true).contains("Content-Type: application/pdf"));
    let page = served("index.html", b"<main>", false);
    assert!(page.contains("Content-Type: text/html") && page.contains("script-src-attr 'none'"), "{page}");
}

/// Connections that say nothing cost a thread each, so there is an end to them.
/// Pins a server that held 500 threads for 500 silent connections.
#[test]
fn a_page_server_holds_so_many_connections() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let at = listener.local_addr().unwrap();
    static HELD: AtomicUsize = AtomicUsize::new(0);
    std::thread::spawn(move || {
        satex::cli::gui::http::serve(&listener, |mut stream| {
            HELD.fetch_add(1, SeqCst);
            let _ = stream.read(&mut [0; 1]);
            HELD.fetch_sub(1, SeqCst);
        })
    });
    let mut asks: Vec<_> = (0..300).map(|_| std::net::TcpStream::connect(at).unwrap()).collect();
    // the last one is closed by the server, the first ones wait for a word
    let last = asks.last_mut().unwrap();
    last.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
    assert!(!matches!(last.read(&mut [0; 1]), Ok(1..)) && HELD.load(SeqCst) < 300);
    drop(asks);
    assert!(crate::support::poll(std::time::Duration::from_secs(20), || HELD.load(SeqCst) == 0));
    let mut again = std::net::TcpStream::connect(at).unwrap();
    assert!(crate::support::poll(std::time::Duration::from_secs(20), || HELD.load(SeqCst) == 1), "served again");
    again.write_all(b"x").unwrap();
}

/// The page's console runs `satex` too, so it is no way around the click: until the folder's first build it runs what
/// reads the document, and nothing that builds.
#[test]
fn the_console_builds_only_where_the_user_did() {
    let gui = Gui::start("console", &[("main.tex", "\\def\\a{b}\\a\\end\n")]);
    let run = |args: &[&str]| {
        gui.page("POST", "/__satex/run", &serde_json::json!({ "args": args, "cwd": gui.dir }).to_string()).1
    };
    let read = ["query", "definitions", "-f", "main.tex", "--set", "engine=tex", "--set", "kernel=plain"];
    for build in [
        &["compile", "none.tex"][..],
        &["new", "folder", "-t", "none"],
        &["--set", "engine=tex", "compile", "none.tex"],
    ] {
        assert!(run(build).contains("Click Compile"), "{build:?}: {}", run(build));
    }
    assert!(run(&read).contains("\\\\a") && !gui.dir.join("folder").exists(), "{}", run(&read));
    gui.page("POST", "/__satex/compile", &serde_json::json!({ "files": {}, "asked": true }).to_string());
    assert!(!run(&["compile", "none.tex"]).contains("Click Compile"), "{}", run(&["compile", "none.tex"]));
}

/// One `cargo playground` in a checkout serves `satex gui`, wherever its own binary was built.
/// Pins an installed satex that searched only its own build folder for the pages.
#[test]
fn gui_finds_the_site_the_last_playground_build_left() {
    // the checkout's own site goes first
    if Path::new(env!("CARGO_MANIFEST_DIR")).join("target/site/play/index.html").is_file() {
        return;
    }
    let root = crate::support::scratch_dir(crate::support::tmp_root().join("satex-gui-last-site"));
    let (cache, site) = (root.join("cache"), root.join("elsewhere/site"));
    for dir in [&cache, &site.join("play"), &root.join("project")] {
        std::fs::create_dir_all(dir).unwrap();
    }
    // an older satex made it open to others
    std::fs::create_dir_all(cache.join("satex-gui")).unwrap();
    std::fs::write(site.join("play/index.html"), "<main></main>").unwrap();
    std::fs::write(root.join("project/main.tex"), "hello\\bye\n").unwrap();
    let start = || {
        let mut child = crate::support::satex()
            .env("XDG_CACHE_HOME", &cache)
            .arg("gui")
            .arg(root.join("project"))
            .args(["--no-open", "--port", "0"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("satex gui starts");
        let lines = std::io::BufReader::new(child.stdout.take().unwrap()).lines();
        let served = lines.map_while(Result::ok).any(|l| l.contains("token="));
        let _ = child.kill();
        let _ = child.wait();
        served
    };
    assert!(!start(), "no site is there yet");
    std::fs::write(cache.join("satex-gui.site"), site.display().to_string()).unwrap();
    assert!(start(), "the site of the last build is not found");
    #[cfg(target_os = "linux")]
    {
        let mode = std::os::unix::fs::PermissionsExt::mode(&cache.join("satex-gui").metadata().unwrap().permissions());
        assert_eq!(mode & 0o777, 0o700, "it holds copies of the documents");
    }
}

/// "Set as root" is kept in the project's `satex.yaml`, comments left alone, and the next load starts there.
/// Only a file of the project can be one. Pins a root the page forgot on reload.
#[test]
fn gui_keeps_the_chosen_root_in_the_projects_config() {
    let document = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
    let gui = Gui::start("root", &[("main.tex", document), ("other.tex", document)]);
    let root = |gui: &Gui| {
        serde_json::from_str::<serde_json::Value>(&gui.page("GET", "/__satex/local", "").1).unwrap()["root"].clone()
    };
    assert_eq!(root(&gui), "main.tex");
    let yaml = gui.dir.join("satex.yaml");
    let set = |name: &str| gui.page("POST", "/__satex/root", &serde_json::json!({ "root": name }).to_string()).1;
    assert!(set("other.tex").contains("satex.yaml"));
    assert_eq!(root(&gui), "other.tex");
    let named = crate::support::settings(&gui.dir).project.root;
    assert_eq!(named.as_deref(), Some(std::path::Path::new("other.tex")));
    std::fs::write(&yaml, "# mine\nproject:\n  root: other.tex  # old\nlint_off: [S026]\n").unwrap();
    set("main.tex");
    assert_eq!(std::fs::read_to_string(&yaml).unwrap(), "# mine\nproject:\n  root: main.tex\nlint_off: [S026]\n");
    for outside in ["../elsewhere.tex", "none.tex", ""] {
        assert!(set(outside).contains("error"), "{outside}");
    }
    assert_eq!(root(&gui), "main.tex");
    // a `satex.yaml` that is a link out of the project is some other file of the user
    #[cfg(unix)]
    {
        let theirs = gui.root.join("theirs.yaml");
        std::fs::write(&theirs, "a: 1\n").unwrap();
        std::fs::remove_file(&yaml).unwrap();
        std::os::unix::fs::symlink(&theirs, &yaml).unwrap();
        assert!(set("other.tex").contains("error") && std::fs::read_to_string(&theirs).unwrap() == "a: 1\n");
    }
}

/// A save is of the text the page read: a file another editor changed since is never overwritten.
/// The save is refused (409) with the disk's text, and later saves go through once the page has it.
/// Pins the J22 data loss: an autosave overwrote a line written on disk outside the gui (2026-12-17).
#[test]
fn gui_never_saves_over_a_file_changed_on_disk() {
    let gui = Gui::start("disk-changed", &[("chap.tex", "Hello.\n")]);
    let path = gui.dir.join("chap.tex");
    let file = format!("/__satex/file?path={}", path.to_string_lossy());
    assert!(gui.page("GET", &file, "").1.contains("Hello."));
    assert!(gui.page("PUT", &file, "Hello. GUI\n").0.contains("200"));
    std::fs::write(&path, "Hello. GUI\nEXTERNAL\n").unwrap();
    let (head, body) = gui.page("PUT", &file, "Hello. GUI more\n");
    assert!(head.contains("409") && body.contains("EXTERNAL"), "{head}\n{body}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "Hello. GUI\nEXTERNAL\n");
    // the page shows the disk's text, and saves on top of it
    assert!(gui.page("PUT", &file, "Hello. GUI\nEXTERNAL\nnext\n").0.contains("200"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "Hello. GUI\nEXTERNAL\nnext\n");
}

/// A file that cannot be written (not UTF-8) is refused with the reason, which the page shows: it failed in silence.
#[test]
fn gui_says_why_a_file_is_not_saved() {
    let gui = Gui::start("latin1", &[("main.tex", "x\n")]);
    let path = gui.dir.join("main.tex");
    std::fs::write(&path, b"gr\xfc\n").unwrap();
    let (head, body) = gui.page("PUT", &format!("/__satex/file?path={}", path.to_string_lossy()), "grü more\n");
    assert!(head.contains("422") && body.contains("not UTF-8"), "{head}\n{body}");
    assert_eq!(std::fs::read(&path).unwrap(), b"gr\xfc\n");
}
