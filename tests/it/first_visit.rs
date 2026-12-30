//! A first visit to the command line and the language server: each main use answers, and in time.
use crate::lsp::Server;
use crate::support;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

// Each is three times the median of five runs (2026-12-30, 32 threads at a load of 45: no idle machine was
// to be had), rounded up; `support::limit` stretches them by the load of the run.
const COLD_LINT: Duration = Duration::from_secs(120);
const LINT: Duration = Duration::from_secs(10);
/// beamer reads hundreds of files.
const DECK: Duration = Duration::from_secs(40);
const BUILD: Duration = Duration::from_secs(20);
/// Without arguments satex looks for the installation before it says what it has.
const VERSION: Duration = Duration::from_secs(10);
const HELP: Duration = Duration::from_secs(1);
const OPEN: Duration = Duration::from_secs(8);
const ANSWER: Duration = Duration::from_secs(3);
const EDIT: Duration = Duration::from_secs(4);

const ARTICLE: &str = "\\documentclass{article}\n\\usepackage{amsmath}\n\\begin{document}\n\\section{Intro}\nHello \\textbf{world}.\n\\begin{equation*}\na = b\n\\end{equation*}\n\\end{document}\n";

fn folder(tag: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = support::scratch_dir(support::tmp_root().join(format!("first-visit-{tag}")));
    for (name, text) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

/// `satex args` in `dir`: its exit, stdout and stderr, ended within `limit` and without a panic.
fn run(mut satex: std::process::Command, dir: &Path, args: &[&str], limit: Duration) -> (i32, String, String) {
    let began = Instant::now();
    let out = satex.args(args).current_dir(dir).stdin(Stdio::null()).output().expect("satex runs");
    let took = began.elapsed();
    eprintln!("TIME {args:?} {}", took.as_millis());
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let (out_, err) = (text(&out.stdout), text(&out.stderr));
    assert!(!err.contains("panicked"), "`satex {args:?}` panicked:\n{err}");
    assert!(took <= support::limit(limit), "`satex {args:?}` took {took:?}, over {limit:?}\n{err}");
    (out.status.code().unwrap_or(-1), out_, err)
}

/// A new build of satex reads the kernel once, which [`the_first_lint_of_a_new_user_answers`] bounds.
fn warm() {
    static WARM: std::sync::Once = std::sync::Once::new();
    WARM.call_once(|| {
        let dir = folder("warm", &[("a.tex", ARTICLE)]);
        run(support::satex(), &dir, &["lint", "-f", "a.tex"], COLD_LINT);
    });
}

fn lint(dir: &Path, main: &str, limit: Duration) -> (i32, Vec<Value>, String) {
    warm();
    let (code, out, err) = run(support::satex(), dir, &["lint", "-f", main, "--format", "json"], limit);
    let rows = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {code} {out}{err}"));
    (code, rows, err)
}

fn codes(rows: &[Value]) -> Vec<String> {
    let text = |r: &Value, k: &str| r[k].as_str().unwrap_or_default().to_string();
    rows.iter().map(|r| format!("{}|{}:{}", text(r, "file"), text(r, "code"), r["line"])).collect()
}

/// The very first run: no cache yet, the kernel is read.
#[test]
fn the_first_lint_of_a_new_user_answers() {
    if !support::installed() {
        return;
    }
    let dir = folder("cold", &[("a.tex", ARTICLE)]);
    let mut satex = support::satex();
    satex.env("SATEX_CACHE", dir.join("cache"));
    let (code, out, err) = run(satex, &dir, &["lint", "-f", "a.tex"], COLD_LINT);
    assert!(code == 0 && out.contains("no findings"), "{code} {out}{err}");
}

#[test]
fn lint_of_a_small_article_names_the_typo_at_its_place() {
    if !support::installed() {
        return;
    }
    let typo = ARTICLE.replace("\\end{document}", "\\secton{More}\n\\end{document}");
    let dir = folder("article", &[("a.tex", ARTICLE), ("typo.tex", &typo)]);
    let (code, rows, err) = lint(&dir, "a.tex", LINT);
    assert!(code == 0 && rows.is_empty(), "{code} {rows:?} {err}");
    let (code, rows, err) = lint(&dir, "typo.tex", LINT);
    assert!(code == 1, "{code} {err}");
    assert_eq!(codes(&rows), ["typo.tex|undefined-control-sequence:9"], "{rows:?}");
}

#[test]
fn lint_of_a_thesis_names_the_chapter_of_each_finding() {
    if !support::installed() {
        return;
    }
    let dir = folder(
        "thesis",
        &[
            (
                "thesis.tex",
                "\\documentclass{report}\n\\begin{document}\n\\tableofcontents\n\\include{chapters/one}\n\\include{chapters/two}\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n",
            ),
            ("chapters/one.tex", "\\chapter{One}\\label{ch:one}\nAs shown~\\cite{knuth}, Chapter~\\ref{ch:two}.\n"),
            ("chapters/two.tex", "\\chapter{Two}\\label{ch:two}\nSee~\\ref{ch:one}.\n\\notdefined\n"),
            (
                "refs.bib",
                "@book{knuth, author={Knuth, Donald E.}, title={The {\\TeX}book}, year={1984}, publisher={Addison-Wesley}}\n",
            ),
        ],
    );
    let (code, rows, err) = lint(&dir, "thesis.tex", LINT);
    let found = codes(&rows);
    assert!(
        code == 1 && found.contains(&"chapters/two.tex|undefined-control-sequence:3".to_string()),
        "{found:?} {err}"
    );
    assert!(!found.iter().any(|f| f.contains("undefined-reference") || f.contains("undefined-citation")), "{found:?}");
}

#[test]
fn lint_of_a_beamer_deck_finds_no_error() {
    if !support::installed() {
        return;
    }
    let dir = folder(
        "beamer",
        &[(
            "deck.tex",
            "\\documentclass{beamer}\n\\title{Talk}\n\\begin{document}\n\\begin{frame}\n\\titlepage\n\\end{frame}\n\\begin{frame}{One}\n\\begin{itemize}\n\\item<1-> first\n\\item<2-> then \\alert{this}\n\\end{itemize}\n\\end{frame}\n\\end{document}\n",
        )],
    );
    let (code, rows, err) = lint(&dir, "deck.tex", DECK);
    assert!(code == 0 && !rows.iter().any(|r| r["severity"] == "error"), "{code} {rows:?} {err}");
}

#[test]
fn lint_says_which_file_is_missing() {
    let dir = folder("missing", &[]);
    let (code, out, err) = run(support::satex(), &dir, &["lint", "-f", "nothere.tex"], LINT);
    assert!(code == 1 && out.is_empty() && err.contains("nothere.tex: No such file"), "{code} {out}{err}");
}

#[test]
fn lint_of_an_empty_file_says_how_it_ends() {
    if !support::installed() {
        return;
    }
    let dir = folder("empty", &[("empty.tex", "")]);
    let (code, rows, err) = lint(&dir, "empty.tex", LINT);
    assert_eq!((code, codes(&rows)), (1, vec!["empty.tex|missing-end:1".to_string()]), "{err}");
}

#[test]
fn lint_without_an_installation_still_answers() {
    let dir = folder("notex", &[("a.tex", "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n")]);
    let mut satex = support::satex();
    satex.env("SATEX_CACHE", dir.join("cache"));
    let none = ["lint", "-f", "a.tex", "--set", "texmf.kpsewhich=false", "--set", "texmf.fallback=false"];
    let (code, out, err) = run(satex, &dir, &none, LINT);
    // the reader has to be told why `\documentclass` is unknown
    assert!(out.contains("no TeX installation found") && code == 1, "{code} {out}{err}");
    // one cause, and nothing that only follows from it
    assert!(!out.contains("never defined") && !out.contains("no font"), "{out}");
}

#[test]
fn compile_of_a_fresh_article_writes_the_pdf() {
    if !support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    warm();
    let dir = folder("compile", &[("a.tex", ARTICLE)]);
    let mut satex = support::satex();
    satex.env_remove("DISPLAY").env_remove("WAYLAND_DISPLAY");
    let args = ["compile", "-f", "a.tex", "--set", "compile.wait=true"];
    let (code, out, err) = run(satex, &dir, &args, BUILD);
    assert!(code == 0, "{out}{err}");
    let pdf = std::fs::read(dir.join("a.pdf")).unwrap_or_else(|e| panic!("no a.pdf: {e}\n{out}{err}"));
    assert!(pdf.starts_with(b"%PDF"));
}

#[test]
fn no_arguments_and_help_tell_what_there_is() {
    let dir = folder("help", &[]);
    let (code, out, err) = run(support::satex(), &dir, &[], VERSION);
    assert!(code == 0 && out.starts_with("satex ") && out.contains("plugins:"), "{code} {out}{err}");
    let (code, out, _) = run(support::satex(), &dir, &["--help"], HELP);
    assert!(code == 0 && ["lint", "compile", "query", "lsp", "gui"].iter().all(|c| out.contains(c)), "{out}");
}

fn timed<T>(what: &str, limit: Duration, f: impl FnOnce() -> T) -> T {
    let began = Instant::now();
    let out = f();
    let took = began.elapsed();
    eprintln!("TIME {what} {}", took.as_millis());
    assert!(took <= support::limit(limit), "{what} took {took:?}, over {limit:?}");
    out
}

/// An editor: open, type a wrong command, see it, take the completion, hover, fix.
#[test]
fn an_editor_session_answers_from_open_to_fix() {
    if !support::installed() {
        return;
    }
    warm();
    let text = "\\documentclass{article}\n\\newcommand{\\greet}[1]{Hello #1}\n\\begin{document}\n\\greet{world}\n\n\\end{document}\n";
    let dir = folder("lsp", &[("a.tex", text)]);
    let uri = format!("file://{}", dir.join("a.tex").display());
    let mut command = support::satex();
    command.args(["lsp", "--set", "lsp.answer_ms=0"]).current_dir(&dir);
    let mut server = Server::spawn(command);
    let at = |line: u32, character: u32| json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } });
    let ask = |server: &mut Server, method: &str, params: Value| {
        let id = server.request(method, params);
        server.response(id)["result"].clone()
    };
    let start = json!({ "processId": null, "rootUri": null, "capabilities": {} });
    ask(&mut server, "initialize", start);
    server.notify("initialized", json!({}));
    let open = json!({ "textDocument": { "uri": uri, "languageId": "latex", "version": 1, "text": text } });
    let found = timed("open", OPEN, || {
        server.notify("textDocument/didOpen", open);
        server.published()
    });
    assert_eq!(found["params"]["diagnostics"], json!([]), "a clean document has findings");

    let typed = text.replace("\n\n\\end", "\n\\grete\n\\end");
    let change = |version: u32, text: &str| json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [{ "text": text }] });
    let found = timed("typing", EDIT, || {
        server.notify("textDocument/didChange", change(2, &typed));
        server.published()
    });
    let wrong = found["params"]["diagnostics"].as_array().cloned().unwrap_or_default();
    let undefined = wrong.iter().find(|d| {
        d["code"].to_string().contains("undefined") || d["message"].as_str().is_some_and(|m| m.contains("\\grete"))
    });
    let undefined = undefined.unwrap_or_else(|| panic!("the typed command is not reported: {wrong:?}")).clone();
    assert_eq!(undefined["range"]["start"]["line"], json!(4), "{undefined:?}");

    let items = timed("completion", ANSWER, || ask(&mut server, "textDocument/completion", at(4, 4)));
    let items = items.as_array().or_else(|| items["items"].as_array()).cloned().unwrap_or_default();
    assert!(items.iter().any(|i| i["label"] == json!("greet")), "completion of \\gre does not offer greet: {items:?}");

    let hover = timed("hover", ANSWER, || ask(&mut server, "textDocument/hover", at(3, 3)));
    let said = hover["contents"]["value"].as_str().unwrap_or_default();
    assert!(said.contains("greet{⟨arg1⟩}"), "hover: {hover}");

    let actions = timed("fix", ANSWER, || {
        let params = json!({ "textDocument": { "uri": uri }, "range": undefined["range"], "context": { "diagnostics": [undefined] } });
        ask(&mut server, "textDocument/codeAction", params)
    });
    let edits = actions.as_array().into_iter().flatten().find_map(|a| {
        let edits = a["edit"]["changes"][uri.as_str()].as_array()?;
        edits.iter().any(|e| e["newText"].as_str().is_some_and(|t| t.contains("greet"))).then(|| edits.clone())
    });
    assert!(edits.is_some(), "no fix writes \\greet: {actions}");
    server.shutdown();
}
