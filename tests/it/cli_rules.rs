//! The rules every `satex` command follows: where the input comes from, which `--format` applies, what goes to stderr.
//! See doc/wiki/cli.md.

use std::io::Read;
use std::process::Stdio;

/// A project folder with one root document that loads a second file.
fn project(tag: &str) -> std::path::PathBuf {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("cli-rules-{tag}")));
    let root =
        "\\documentclass{article}\n\\newcommand\\rootmacro{x}\n\\begin{document}\n\\input{chap}\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), root).unwrap();
    std::fs::write(dir.join("chap.tex"), "A chapter.\n").unwrap();
    dir
}

/// The files `query files` lists, as JSON text.
fn files_with(dir: &std::path::Path, stdin: Stdio, args: &[&str]) -> (String, String) {
    let out = crate::support::satex()
        .args(["query", "files", "--format", "json"])
        .args(args)
        .current_dir(dir)
        .stdin(stdin)
        .output()
        .unwrap();
    let (stdout, stderr) =
        (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into());
    assert!(out.status.success(), "{stderr}");
    (stdout, stderr)
}

/// An empty stdin (`</dev/null`, as cron, CI and editors start satex) is nothing piped in: the root document is read.
/// Bug pinned: every command analyzed an empty `<input>`, and `lint` reported "0 errors" for a project it never read.
#[test]
fn empty_stdin_reads_the_root() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("empty-stdin");
    let (stdout, _) = files_with(&dir, Stdio::null(), &[]);
    assert!(stdout.contains("main.tex") && stdout.contains("chap.tex"), "{stdout}");
    assert!(!stdout.contains("<input>"), "{stdout}");
}

/// The terminal names what a call takes, as the hover does. Pins the arguments shown by number:
/// `[0][2]{3}` was read as three values of `\newcommand`, though the first is a default.
#[test]
fn explain_names_the_arguments_in_the_terminal() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("explain-names");
    let body =
        "\\documentclass{article}\n\\newcommand\\pair[2][left]{#1#2}\n\\begin{document}\n\\pair{x}\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), body).unwrap();
    let out = crate::support::satex()
        .args(["query", "explain", "\\newcommand", "\\pair", "-f", "main.tex"])
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let pair = text.lines().find(|l| l.contains("\\pair[")).unwrap_or_default();
    assert!(pair.contains("\\pair[⟨") && pair.contains("⟩ = left]{⟨"), "{text}");
    assert!(text.contains(" = 0]") && !text.contains("[0]") && !text.contains("effective"), "{text}");
}

/// `explain` with an empty stdin explains in the root document, not a bare LaTeX one.
/// Bug pinned: it said "nothing was piped in" and did not know the project's macros.
#[test]
fn explain_with_empty_stdin_uses_the_root() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("explain");
    let out = crate::support::satex()
        .args(["query", "explain", "rootmacro"])
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{stderr}");
    assert!(stdout.contains("main.tex"), "{stdout}");
    assert!(!stderr.contains("smallest LaTeX document"), "{stderr}");
}

/// `-f -` names stdin, as `--request -` does: the piped text is the document.
#[test]
fn dash_names_stdin() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("dash");
    let mut child = crate::support::satex()
        .args(["query", "files", "--format", "json", "-f", "-"])
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    child.stdin.take().unwrap().write_all(b"\\documentclass{article}\\begin{document}x\\end{document}").unwrap();
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success());
    assert!(stdout.contains("<input>") && !stdout.contains("chap.tex"), "{stdout}");
}

/// Where the text comes from changes no answer. Pins rules and queries that read the document by name,
/// which stdin has no file for. Only a fix differs, as it edits a file and piped text has none.
#[test]
fn a_piped_document_is_judged_as_its_file() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("cli-rules-piped"));
    // a rule that reads the source (`table-rules`) reads the piped one too
    let table = "\\begin{tabular}{|l|}\\hline\na\\\\\\hline\nb\\\\\\hline\nc\\\\\\hline\n\\end{tabular}\n";
    let text = format!(
        "\\documentclass{{article}}\n\\begin{{document}}\n{table}Hi \\textbf{{never closed\n\nMore.\n\\end{{document}}\n"
    );
    std::fs::write(dir.join("r.tex"), &text).unwrap();
    let of = |name: &str, stdin: Stdio| {
        let out = crate::support::satex()
            .args(["lint", "--format", "json", "--fail-on", "never", "-f", name])
            .current_dir(&dir)
            .stdin(stdin)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let text = String::from_utf8_lossy(&out.stdout).replace(dir.to_str().unwrap(), "").replace("<input>", "r.tex");
        let mut rows: serde_json::Value = serde_json::from_str(&text).unwrap();
        for row in rows.as_array_mut().into_iter().flatten().filter_map(|r| r.as_object_mut()) {
            ["fix", "edits", "applicability"].iter().for_each(|k| drop(row.remove(*k)));
        }
        rows
    };
    let file = of("r.tex", Stdio::null());
    assert_eq!(of("-", std::fs::File::open(dir.join("r.tex")).unwrap().into()), file);
    assert!(["raised-error", "table-rules"].iter().all(|code| file.to_string().contains(code)), "{file}");
}

/// Without `-f` a folder's root documents are the input and stdin is not read: an open pipe must not hold the run.
/// Bug pinned: `(sleep 600) | satex lint` in a project waited for the pipe to close.
#[test]
fn an_open_stdin_never_holds_a_project() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("open-stdin");
    let mut child = crate::support::satex()
        .args(["query", "files", "--format", "json"])
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    // stdin stays open while the run reads the root and ends; closed after a minute, so a run that
    // waits for it fails on its time instead of hanging the suite
    let held = child.stdin.take();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(60));
        drop(held);
    });
    let start = std::time::Instant::now();
    let mut out = String::new();
    child.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    assert!(child.wait().unwrap().success());
    assert!(start.elapsed().as_secs() < 60, "the run waited for stdin to close");
    assert!(out.contains("main.tex"), "{out}");
}

/// A folder with no root reads a document piped in, and a stdin left open and silent there gets one
/// note on stderr instead of an unexplained wait. Bug pinned: a run started from a pipe that never
/// closes hung without a word.
#[test]
fn silent_stdin_gets_a_note() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("cli-rules-silent"));
    let mut child = crate::support::satex()
        .args(["query", "files", "--format", "json"])
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stderr = child.stderr.take().unwrap();
    // the note's first byte, then close stdin
    let mut first = [0u8; 1];
    stderr.read_exact(&mut first).unwrap();
    drop(child.stdin.take());
    let mut rest = String::new();
    stderr.read_to_string(&mut rest).unwrap();
    child.wait().unwrap();
    assert!(rest.contains("reading the document from stdin"), "{rest}");
}

/// `satex cache` and its subcommands never read stdin, so an open pipe does not hold them.
/// Bug pinned: `satex cache` hung on an open stdin, and `cache show`, `prune`, `stop` said "no document named".
#[test]
fn cache_never_reads_stdin() {
    let dir = project("cache-stdin");
    let mut commands = vec![&["cache", "show"][..], &["cache", "prune"]];
    if crate::support::installed() {
        commands.push(&["cache"]);
    }
    for args in commands {
        let mut child = crate::support::satex()
            .args(args)
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // stdin stays open while the command runs
        let held = child.stdin.take();
        let mut stderr = String::new();
        child.stderr.take().unwrap().read_to_string(&mut stderr).unwrap();
        drop(held);
        assert!(child.wait().unwrap().success(), "{args:?}: {stderr}");
        assert!(!stderr.contains("no document named") && !stderr.contains("from stdin"), "{args:?}: {stderr}");
    }
}

/// Before the first run there is no cache directory: commands that look say so and end well.
/// Bug pinned: `cache show` said "No such file or directory", with exit code 1.
#[test]
fn the_cache_commands_work_before_the_first_run() {
    let dir = project("cache-none");
    for args in [&["cache", "show"][..], &["cache", "prune"], &["cache", "clear"], &["cache", "show", "tikz"]] {
        let run = crate::support::satex().args(args).env("SATEX_CACHE", dir.join("none")).current_dir(&dir).output();
        let run = run.unwrap();
        let said = String::from_utf8_lossy(&run.stdout).into_owned();
        assert!(run.status.success(), "{args:?}: {}", String::from_utf8_lossy(&run.stderr));
        let says = match args {
            ["cache", "show"] => "no package cached",
            ["cache", "show", _] => "no cache file for tikz",
            _ => "",
        };
        assert!(said.contains(says), "{args:?}: {said}");
    }
}

/// The one-line package cache summary is on stderr for every command that analyzes a document, not only `lint`.
/// Bug pinned: `query`, `explain` and the others built caches silently.
#[test]
fn every_analysis_names_its_package_caches() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("caches-line");
    for args in [&["query", "files", "-f", "main.tex"][..], &["query", "explain", "rootmacro", "-f", "main.tex"]] {
        let out = crate::support::satex().args(args).current_dir(&dir).stdin(Stdio::null()).output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {stderr}");
        assert!(stderr.contains("package caches:"), "{args:?}: {stderr}");
    }
}

/// A broken satex.yaml is named once, by one path, however the run reaches it.
/// Bug pinned: `lint -f main.tex` warned three times, under three spellings of the path.
#[test]
fn a_broken_config_warns_once() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("broken-config");
    std::fs::write(dir.join("satex.yaml"), "limits:\n  steps: notanumber\n").unwrap();
    let out = crate::support::satex()
        .args(["lint", "-f", "main.tex"])
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(stderr.matches("ignored: invalid type").count(), 1, "{stderr}");
    // in the words of YAML: it said `expected u64`
    assert!(stderr.contains("expected a whole number"), "{stderr}");
}

/// A setting that takes one of a few names says them, whatever else stands there.
/// Bug pinned: `cache.background: false` said `expected a Value::Tagged enum`.
#[test]
fn a_setting_that_takes_a_name_says_the_names() {
    for value in ["false", "3", "nope"] {
        let out = crate::support::satex()
            .args(["lint", "-f", "main.tex", "--set", &format!("cache.background={value}")])
            .current_dir(project("named-config"))
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && !stderr.contains("Tagged"), "{stderr}");
        assert!(["ask", "yes", "no"].iter().all(|name| stderr.contains(name)), "{stderr}");
    }
}

/// A setting of the wrong type is dropped alone, as an unknown key is, and the rest of the file applies.
/// Bug pinned: `limits: {memory: abc, steps: 5}` threw the whole file away, `steps` with it.
#[test]
fn a_setting_of_the_wrong_type_is_named_and_the_rest_applies() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("wrong-type-config");
    std::fs::write(dir.join("satex.yaml"), "limits:\n  memory: abc\n  steps: 7\n").unwrap();
    let out = crate::support::satex()
        .args(["lint", "-f", "main.tex"])
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("`limits.memory` ignored: invalid value"), "{stderr}");
    assert!(stderr.contains("limits.steps = 7"), "the rest of the file applies: {stderr}");
}

/// A `lint_off` naming no rule silences nothing, so a misspelling says so and offers the nearest code.
/// Bug pinned: `lint_off: [unused-labl]` was accepted silently.
#[test]
fn a_misspelled_lint_off_rule_is_warned() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("lint-off-typo");
    std::fs::write(dir.join("satex.yaml"), "lint_off: [unused-labl, unused-label]\n").unwrap();
    let out = crate::support::satex()
        .args(["lint", "-f", "main.tex"])
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("`lint_off` names no rule: `unused-labl`, did you mean `unused-label`?"), "{stderr}");
    assert!(!stderr.contains("names no rule: `unused-label`"), "{stderr}");
}

/// A memory limit under what the kernel needs cannot be kept, and Rust aborts with an allocation failure.
/// The run says so in a sentence instead.
#[test]
fn a_memory_limit_too_small_to_run_is_a_sentence() {
    let dir = project("tiny-memory");
    let out = crate::support::satex()
        .args(["lint", "-f", "main.tex", "--set", "limits.memory=1MiB"])
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("limits.memory = 1.0 MiB is too small to run"), "{stderr}");
}

/// A language client closing stdin before `initialize` gets a sentence, not "disconnected channel".
#[test]
fn lsp_names_a_closed_client() {
    let out = crate::support::satex().arg("lsp").stdin(Stdio::null()).output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("closed the connection before `initialize`"), "{stderr}");
}

/// A lint filter on a field no finding has selects nothing, so it names the fields there are.
/// Pins `lint --filter rule=unused-label` (the rule's name is the field `code`), which printed "no findings" anyway.
#[test]
fn a_lint_filter_on_a_missing_field_names_the_fields() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("cli-rules-filter-field"));
    let doc = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{sec:a}\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), doc).unwrap();
    let run = |filter: &str| {
        let out = crate::support::satex()
            .args(["lint", "-f", "main.tex", "--format", "json", "--filter", filter])
            .current_dir(&dir)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let (ok, stdout, _) = run("code=unused-label");
    assert!(ok && stdout.contains("sec:a"), "{stdout}");
    let (ok, _, stderr) = run("rule=unused-label");
    assert!(!ok && stderr.contains("`rule`") && stderr.contains("code"), "{stderr}");
}

/// A chapter `\input` by a document is read through that document, as the editor does. Alone, `\section`
/// is undefined and every line an error. Pins the 47 false errors on doc/site/examples/chapter.tex: a bare `{#1}` in a
/// sibling document must not count as naming the chapter.
#[test]
fn an_input_file_is_linted_through_its_root() {
    let dir = project("input-root");
    let pad = "% filler line\n".repeat(40);
    std::fs::write(
        dir.join("aside.tex"),
        "\\documentclass{article}\n\\def\\twice#1{#1#1}\n\\begin{document}\nx\n\\end{document}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("main.tex"),
        format!("\\documentclass{{article}}\n{pad}\\begin{{document}}\n\\input{{chapter}}\n\\end{{document}}\n"),
    )
    .unwrap();
    std::fs::write(dir.join("chapter.tex"), "\\section{One}\nText.\n").unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["-f", "chapter.tex", "--no-config", "--set", "limits.seconds=0", "lint"])
        .output()
        .unwrap();
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(stderr.contains("through its root") && stderr.contains("main.tex"), "{stderr}");
    assert!(!stdout.contains("never defined") && !stdout.contains("Missing \\begin{document}"), "{stdout}");
}

/// A slice's `filecontents*` copies are named as the document names its files, relative to its folder.
/// Bug pinned: run from that folder, a local package's copy was also written under its absolute path, overwriting the user's file.
#[test]
fn a_slice_names_its_file_copies_relative_to_the_document() {
    let dir = project("slice-relative");
    std::fs::write(dir.join("mine.sty"), "\\ProvidesPackage{mine}\n\\newcommand\\mine{M}\n").unwrap();
    std::fs::write(
        dir.join("main.tex"),
        "\\documentclass{article}\n\\usepackage{mine}\n\\begin{document}\n\\mine\n\\end{document}\n",
    )
    .unwrap();
    let out = crate::support::satex()
        .current_dir(&dir)
        .args(["-f", "main.tex", "--no-config", "--set", "limits.seconds=0", "slice", "--at", "4"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let copies: Vec<&str> = stdout.lines().filter(|l| l.starts_with("\\begin{filecontents*}")).collect();
    assert!(copies.iter().all(|l| !l.contains('/')) && copies.len() == 1, "{stdout}");
}

/// `--no-config` reads no satex.yaml, also not in the environment block `summary` ends with.
/// Pins that block warning about a key of a file the run was told to ignore.
#[test]
fn summary_with_no_config_reads_no_config_file() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("summary-no-config");
    std::fs::write(dir.join("satex.yaml"), "no_such_key: 1\n").unwrap();
    let out = crate::support::satex()
        .args(["query", "summary", "--no-config", "-f", "main.tex"])
        .current_dir(&dir)
        .output()
        .expect("satex runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("no_such_key"), "{stderr}");
}

/// An empty query result must not look like a query that did not run. The note goes to stderr,
/// and stdout stays what a program reads: nothing for a pipe, `[]` as JSON.
#[test]
fn a_query_without_results_says_so_beside_its_output() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("empty-query");
    std::fs::write(dir.join("main.tex"), "Hello\\bye\n").unwrap();
    let ask = |extra: &[&str]| {
        let args = [&["query", "keys", "-f", "main.tex"], extra].concat();
        let out = crate::support::satex().args(args).current_dir(&dir).stdin(Stdio::null()).output().unwrap();
        (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let (stdout, stderr) = ask(&[]);
    assert!(stdout.is_empty() && stderr.contains("`keys` has no results: the run declared no key"), "{stdout}{stderr}");
    let (stdout, stderr) = ask(&["--format", "json"]);
    assert!(stdout.trim() == "[]" && stderr.contains("no results"), "{stdout}{stderr}");
}

/// A renamed query must not break scripts. `keys` was `pgfkeys` up to 0.2.10, though it lists
/// keyval and l3keys keys too: both names answer alike.
#[test]
fn the_keys_query_still_answers_to_its_old_name() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("keys-query");
    std::fs::write(dir.join("main.tex"), "\\input pgfkeys \\pgfkeys{/demo/a/.code={},/demo/b/.code={}}\\bye\n")
        .unwrap();
    let ask = |args: &[&str]| {
        let out = crate::support::satex().args(args).current_dir(&dir).stdin(Stdio::null()).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
    };
    let query = |name: &str| ask(&["query", name, "-f", "main.tex", "--prefix", "/demo/a", "--format", "json"]);
    assert_eq!(query("keys").as_array().map(Vec::len), Some(1));
    assert_eq!(query("keys"), query("pgfkeys"));
}

/// A flag that does nothing must say so. Bug pinned: `--stats` on a command without an analysis printed nothing.
#[test]
fn accounting_flags_on_a_command_without_analysis_are_told() {
    let out = crate::support::satex().args(["--stats", "--timings", "completions", "bash"]).output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("--stats has no effect") && err.contains("--timings has no effect"), "{err}");
}

/// The reason an answer is empty is for the person, so it stays on stderr in every format.
/// Bug pinned: `--format json` dropped the reason.
#[test]
fn an_empty_slice_says_why_also_in_json() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("empty-json");
    let out = crate::support::satex()
        .args(["slice", "\\nosuchname", "--list", "--format", "json", "-f", "main.tex"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(stderr.contains("names nothing"), "{stderr}");
    assert_eq!(stdout.trim(), "[]", "{stdout}");
}

/// A slice is a document, so `satex slice KEY > part.tex` must not hold a note. Bug pinned: the reason a
/// slice is empty went to stdout in the text format.
#[test]
fn an_empty_slice_writes_nothing_to_stdout() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("empty-text");
    let out = crate::support::satex()
        .args(["slice", "tab:missing", "-f", "main.tex", "--no-config"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(stderr.contains("`tab:missing` names nothing the run reached"), "{stderr}");
    assert_eq!(stdout, "");
}

/// A findings file CI uploads must exist, or the run fails. Bug pinned: a missing folder exited 0.
#[test]
fn lint_output_creates_its_folder_and_fails_when_it_cannot_write() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("lint-output");
    let ok = crate::support::satex()
        .args(["lint", "-f", "main.tex", "--output", "json=out/new/lint.json"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(dir.join("out/new/lint.json").is_file(), "{}", String::from_utf8_lossy(&ok.stderr));
    std::fs::write(dir.join("blocked"), "").unwrap();
    let bad = crate::support::satex()
        .args(["lint", "-f", "main.tex", "--output", "json=blocked/lint.json"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(!bad.status.success(), "{}", String::from_utf8_lossy(&bad.stderr));
}

/// TeX finds what kpathsea finds, and that reads a leading `~` as the home directory. Bug pinned: satex
/// looked for a folder named `~` beside the document, and `\input{~/sub/notes}` was a file not found.
#[test]
fn a_name_that_begins_with_a_tilde_is_in_the_home_directory() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("cli-tilde"));
    let home = crate::support::scratch_dir(dir.join("home"));
    std::fs::create_dir_all(home.join("sub")).unwrap();
    std::fs::write(home.join("sub/notes.tex"), "A note.\n").unwrap();
    std::fs::write(
        dir.join("main.tex"),
        "\\documentclass{article}\n\\begin{document}\n\\input{~/sub/notes}\n\\end{document}\n",
    )
    .unwrap();
    let missing = |home: &std::path::Path| {
        let mut satex = crate::support::satex();
        satex.args(["lint", "-f", "main.tex", "--format", "json"]).env("HOME", home).env("USERPROFILE", home);
        let out = satex.current_dir(&dir).stdin(Stdio::null()).output().unwrap();
        String::from_utf8_lossy(&out.stdout).contains("unresolved-file")
    };
    assert!(!missing(&home), "the file in the home directory is not read");
    assert!(missing(&dir), "no such file in this home directory");
}

/// Satex reads TeX. A MetaPost file named to it gets no findings and no fixes, but the word that it is not
/// analyzed. Bug pinned: it was read as LaTeX and got `Missing \begin{document}` with a fix that breaks it.
#[test]
fn a_source_of_another_program_is_not_read_as_tex() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("cli-metapost"));
    let source = "beginfig(1);\ndraw (0,0)--(1cm,0);\nendfig;\nend\n";
    std::fs::write(dir.join("fig.mp"), source).unwrap();
    let mut satex = crate::support::satex();
    satex.args(["lint", "-f", "fig.mp", "--fix", "--unsafe-fixes"]).current_dir(&dir).stdin(Stdio::null());
    let out = satex.output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && said.contains("MetaPost") && said.contains("not analyze"), "{said}");
    assert!(out.stdout.is_empty(), "{}", String::from_utf8_lossy(&out.stdout));
    assert_eq!(std::fs::read_to_string(dir.join("fig.mp")).unwrap(), source);
}

/// A report must not cost the user a file. Bug pinned: `--output json=main.tex` overwrote the document with
/// exit 0, and so did a second report in the first one's place. `-` made a file named `-`.
#[test]
fn lint_output_spares_the_document_and_an_earlier_report() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("lint-output-over");
    let source = std::fs::read(dir.join("main.tex")).unwrap();
    let run = |outputs: &[&str]| {
        let outputs = outputs.iter().flat_map(|o| ["--output", o]);
        let mut satex = crate::support::satex();
        satex.args(["lint", "-f", "main.tex", "--format", "compact"]).args(outputs).current_dir(&dir).output().unwrap()
    };
    for over in ["json=main.tex", "sarif=./main.tex"] {
        let out = run(&[over]);
        assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("reads this file"), "{out:?}");
        assert_eq!(std::fs::read(dir.join("main.tex")).unwrap(), source, "{over}");
    }
    let out = run(&["json=r", "sarif=./r"]);
    assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("twice"), "{out:?}");
    assert!(std::fs::read_to_string(dir.join("r")).unwrap().starts_with('['), "the first report stays");
    let out = run(&["json=-"]);
    assert!(
        !dir.join("-").exists() && String::from_utf8_lossy(&out.stdout).lines().any(|l| l.starts_with('[')),
        "{out:?}"
    );
}

/// Output that could not be written is no success, and the reason goes to stderr. A reader that has seen
/// enough (`| head`) is no fault. Pins `satex lint --format json > /dev/full`: it exited 0 and said nothing.
#[cfg(target_os = "linux")]
#[test]
fn output_that_cannot_be_written_fails_the_command() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("full");
    let full = || std::fs::OpenOptions::new().write(true).open("/dev/full").unwrap();
    let run = |args: &[&str], out: Stdio| {
        let mut satex = crate::support::satex();
        satex.args(args).current_dir(&dir).stdin(Stdio::null()).stdout(out).stderr(Stdio::piped());
        satex.spawn().unwrap()
    };
    let commands: [&[&str]; 9] = [
        &["--help"],
        &["lint", "-f", "main.tex", "--format", "json"],
        &["lint", "-f", "main.tex"],
        &["query", "files", "-f", "main.tex"],
        &["query", "--list"],
        &["query", "summary", "-f", "main.tex", "--format", "json"],
        &["query", "tokens", "-f", "main.tex"],
        &["cache", "status"],
        &["--version"],
    ];
    for args in commands {
        let out = run(args, full().into()).wait_with_output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{args:?}: {said}");
        assert!(said.contains("No space left on device"), "{args:?}: {said}");
        let mut closed = run(args, Stdio::piped());
        drop(closed.stdout.take());
        let out = closed.wait_with_output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(!said.contains("roken pipe") && !said.contains("panicked"), "{args:?}: {said}");
        assert_eq!(out.status.code(), Some(0), "{args:?}: {said}");
    }
}

/// `--output` to a device or pipe is written to it, never read or replaced by a file. Pins `--output json=/dev/full`,
/// which was read without end, and a FIFO that hung the run.
#[cfg(target_os = "linux")]
#[test]
fn an_output_that_is_no_regular_file_is_only_written_to() {
    use std::os::unix::fs::FileTypeExt;
    if !crate::support::installed() {
        return;
    }
    let dir = project("device");
    let lint = |to: &str| {
        crate::support::satex()
            .args(["lint", "-f", "main.tex", "--output", &format!("json={to}")])
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    // bounded: a satex that reads the device would fill the memory
    let ended = |mut child: std::process::Child| {
        let mut status = None;
        crate::support::poll(std::time::Duration::from_secs(60), || {
            status = child.try_wait().unwrap();
            status.is_some()
        });
        child.kill().ok();
        let mut said = String::new();
        child.stderr.take().unwrap().read_to_string(&mut said).unwrap();
        (status.and_then(|s| s.code()), said)
    };
    // the FIFO first: the fault there is a hang, not memory
    let fifo = dir.join("report");
    assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
    let child = lint("report");
    let (sent, received) = std::sync::mpsc::channel();
    let from = fifo.clone();
    std::thread::spawn(move || sent.send(std::fs::read_to_string(from)));
    let (code, said) = ended(child);
    assert_eq!(code, Some(0), "{said}");
    let text = received.recv_timeout(std::time::Duration::from_secs(10)).unwrap().unwrap();
    assert!(text.starts_with('['), "{text:?}");
    assert!(std::fs::symlink_metadata(&fifo).unwrap().file_type().is_fifo());
    let (code, said) = ended(lint("/dev/null"));
    assert_eq!(code, Some(0), "{said}");
    let (code, said) = ended(lint("/dev/full"));
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("/dev/full: No space left on device"), "{said}");
}

/// A chapter in its own folder is read through the document above it, as an editor reads it.
/// Bug pinned: `satex lint -f chapters/intro.tex` found no root and reported `\section` as undefined.
#[test]
fn a_chapter_in_a_subfolder_is_read_through_its_root() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("chapter-root"));
    std::fs::create_dir_all(dir.join("chapters")).unwrap();
    let main = "\\documentclass{article}\n\\begin{document}\n\\input{chapters/intro}\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    std::fs::write(dir.join("chapters/intro.tex"), "\\section{Intro}\nText.\n").unwrap();
    let out = crate::support::satex()
        .args(["lint", "-f", "chapters/intro.tex", "--format", "json"])
        .current_dir(&dir)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(stderr.contains("read through its root"), "{stderr}");
    assert!(!stdout.contains("never defined") && !stdout.contains("begin{document}"), "{stdout}");
}

/// `satex -f t.tex` in a folder of unrelated trees (`/tmp`) analyzes `t.tex`. Bug pinned: every folder below was
/// walked, and a vignette five folders down became the root as it had the letter `t` in braces.
#[test]
fn a_document_in_a_folder_below_is_no_root_by_a_word_it_has() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("root-below"));
    let text = |body: &str| format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    std::fs::create_dir_all(dir.join("a/b/doc")).unwrap();
    std::fs::write(dir.join("a/b/doc/vignette.Rnw"), text("$\\mathrm{t}$ \\input{t}")).unwrap();
    std::fs::write(dir.join("beside.tex"), text("$\\mathrm{t}$ % \\input{t}")).unwrap();
    std::fs::write(dir.join("t.tex"), "\\relax\n").unwrap();
    let out = crate::support::satex()
        .args(["trace", "-f", "t.tex", "--format", "json"])
        .current_dir(&dir)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(!stderr.contains("its root") && !stderr.contains("not searched"), "{stderr}");
    assert!(stdout.contains("\\\\relax"), "{stdout}");
}

/// A copy of the project in a folder below (a backup, a build copy) names the same files, yet
/// reads its own. Bug pinned: `satex lint -f part.tex` took the copy's document as the root, which
/// does not read this `part.tex`, and gave up on it. The root that spells the file's path from its
/// own folder is the one that reads it.
#[test]
fn an_input_is_read_through_the_root_beside_it_not_through_a_copy_below() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("root-beside"));
    std::fs::create_dir_all(dir.join("backup")).unwrap();
    let main = "\\documentclass{article}\n\\begin{document}\n\\input{part}\n\\end{document}\n";
    for at in ["backup/main.tex", "main.tex"] {
        std::fs::write(dir.join(at), main).unwrap();
    }
    for at in ["backup/part.tex", "part.tex"] {
        std::fs::write(dir.join(at), "\\section{Part}\nText.\n").unwrap();
    }
    let out = crate::support::satex()
        .args(["lint", "-f", "part.tex", "--format", "json"])
        .current_dir(&dir)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("its root ./main.tex") || stderr.contains("its root main.tex"), "{stderr}");
    assert!(!stderr.contains("analyzed alone"), "{stderr}");
}

/// A chapter `\includeonly` leaves out is the one being drafted next. Read alone it has no class, so
/// `\chapter` is undefined; read as its root reads it, it has its preamble. Bug pinned: `satex lint -f
/// chapters/method.tex` gave 11 false findings, `\chapter` never defined among them. Its own fault is still found.
#[test]
fn a_chapter_includeonly_leaves_out_is_read_through_its_root() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("chapter-left-out"));
    std::fs::create_dir_all(dir.join("chapters")).unwrap();
    let main = "\\documentclass{report}\n\\includeonly{chapters/intro}\n\\begin{document}\n\
                \\include{chapters/intro}\n\\include{chapters/method}\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    std::fs::write(dir.join("chapters/intro.tex"), "\\chapter{Intro}\nText.\n").unwrap();
    std::fs::write(dir.join("chapters/method.tex"), "\\chapter{Method}\n\\section{Setup}\n\\nosuchmacro\n").unwrap();
    let out = crate::support::satex()
        .args(["lint", "-f", "chapters/method.tex", "--format", "json"])
        .current_dir(&dir)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(stderr.contains("read as if its \\includeonly listed it"), "{stderr}");
    assert!(!stdout.contains("\\\\chapter") && !stdout.contains("begin{document}"), "{stdout}");
    assert!(stdout.contains("\\\\nosuchmacro"), "{stdout}");
    // the root on disk is as it was
    assert_eq!(std::fs::read_to_string(dir.join("main.tex")).unwrap(), main);
}

/// `satex install` takes package names: a document given there is refused at once, naming the option that fits.
/// Bug pinned: `satex install doc.tex` took the file for a package and read every root of the folder.
#[test]
fn install_refuses_a_document_for_a_package() {
    let out = crate::support::satex().args(["install", "doc.tex"]).stdin(std::process::Stdio::null()).output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && stderr.contains("-f doc.tex"), "{stderr}");
}

/// A file of mostly control bytes and non-UTF-8 bytes is no TeX source, but a file given by mistake.
/// A stray NUL in a text is TeX's to report (`malformed::`). Bug pinned: a PNG was linted into 87 findings quoting its bytes.
#[test]
fn a_binary_file_is_refused() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("binary-input"));
    std::fs::write(dir.join("image.png"), b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").unwrap();
    let out = crate::support::satex()
        .args(["lint", "-f", "image.png"])
        .current_dir(&dir)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && stderr.contains("not a text file"), "{stderr}");
}

/// What `satex lint` exits with for `source`, under `args`, in a project whose `satex.yaml` holds `yaml`.
fn lint_exit(tag: &str, source: &str, yaml: &str, args: &[&str]) -> i32 {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("cli-exit-{tag}")));
    std::fs::write(dir.join("main.tex"), source).unwrap();
    std::fs::write(dir.join("satex.yaml"), yaml).unwrap();
    let out = crate::support::satex()
        .args(["lint", "-f", "main.tex"])
        .args(args)
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    out.status.code().unwrap_or(-1)
}

/// A check that cannot fail a build is not one. `lint` exits 1 on an error finding, and when asked on
/// warnings or on an incomplete run (silence from a run that stopped early proves nothing); `never` restores 0.
/// Bug pinned: findings exited 0, so CI could not gate on them.
#[test]
fn lint_exits_nonzero_on_what_fail_on_names() {
    if !crate::support::installed() {
        return;
    }
    let doc = |body: &str| format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let (clean, warning, error) = (doc("Hello."), doc("See \\ref{nolabel}. \\label{unused}"), doc("\\undefinedmacro"));
    let cut = "limits:\n  steps: 200\nlint_off: [unread-document]\n";
    // switched off by a comment: hidden from the count, whoever wrote it
    let launch = "\\immediate\\pdfobj{<</S/Launch/F(a.exe)>>}";
    let (told, hushed) = (doc(launch), doc(&format!("% satex-disable-next-line pdf-action\n{launch}")));
    let cases: [(&str, &str, &str, &[&str], i32); 15] = [
        ("told-warning", &told, "", &["--fail-on", "warning"], 1),
        ("hushed-warning", &hushed, "", &["--fail-on", "warning"], 0),
        ("clean", &clean, "", &[], 0),
        ("clean-warning", &clean, "", &["--fail-on", "warning"], 0),
        ("warn", &warning, "", &[], 0),
        ("warn-warning", &warning, "", &["--fail-on", "warning"], 1),
        ("warn-yaml", &warning, "lints:\n  fail-on: warning\n", &[], 1),
        ("warn-flag-over-yaml", &warning, "lints:\n  fail-on: warning\n", &["--fail-on", "never"], 0),
        ("error", &error, "", &[], 1),
        ("error-never", &error, "", &["--fail-on", "never"], 0),
        ("error-incomplete", &error, "", &["--fail-on", "incomplete"], 1),
        ("error-json", &error, "", &["--format", "json"], 1),
        ("cut", &clean, cut, &[], 0),
        ("cut-error", &clean, "limits:\n  steps: 200\n", &[], 1),
        ("cut-never", &clean, cut, &["--fail-on", "never"], 0),
    ];
    for (tag, source, yaml, args, expected) in cases {
        assert_eq!(lint_exit(tag, source, yaml, args), expected, "case {tag}");
    }
    assert_eq!(lint_exit("cut-incomplete", &clean, cut, &["--fail-on", "incomplete"]), 1);
}

/// Bytes that are no UTF-8 are the letters of an 8-bit encoding, which TeX reads: a Russian text in
/// KOI8-R is mostly such bytes. Compressed data is told from it by its control bytes. Bug pinned: the text was
/// refused as "not a text file" where pdflatex builds it.
#[test]
fn a_text_in_an_8_bit_encoding_is_read() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("koi8-input"));
    // "Привет, мир " in KOI8-R
    let words = b"\xF0\xD2\xC9\xD7\xC5\xD4, \xCD\xC9\xD2 ".repeat(40);
    let text = [b"\\documentclass{article}\n\\begin{document}\n".as_slice(), &words, b"\n\\end{document}\n"].concat();
    assert!(std::str::from_utf8(&text).is_err(), "the text is no UTF-8");
    std::fs::write(dir.join("koi8.tex"), &text).unwrap();
    // every byte value in turn, as compressed data has them
    let noise: Vec<u8> = (0..text.len()).map(|i| (i * 167 % 256) as u8).collect();
    std::fs::write(dir.join("noise.tex"), noise).unwrap();
    let refused = |name: &str| {
        let out = crate::support::satex()
            .args(["lint", "-f", name])
            .current_dir(&dir)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stderr).contains("not a text file")
    };
    assert!(!refused("koi8.tex"), "an 8-bit text is read");
    assert!(refused("noise.tex"), "bytes of every value are no text");
}

/// `satex lint` of `file` in `dir` with `args`: stdout, stderr.
fn lint_in(dir: &std::path::Path, file: &str, args: &[&str]) -> (String, String) {
    let out = crate::support::satex()
        .args(["lint", "-f", file, "--no-config"])
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// The `unread-document` findings of a JSON lint.
fn gaps(json: &str) -> Vec<serde_json::Value> {
    let records: Vec<serde_json::Value> = serde_json::from_str(json).unwrap_or_default();
    records.into_iter().filter(|r| r["code"] == "unread-document").collect()
}

/// The fix for an undefined command comes from probe runs that load each candidate package. A probe
/// a limit stops says nothing of the package, and the user must see that the check is unfinished: a finding of
/// the gap rule in JSON and SARIF, and an "incomplete" verdict under the text list. Bug pinned: a cut probe
/// dropped its verdict silently, so "no package to load" read the same as "not checked".
#[test]
fn a_provider_probe_a_limit_stops_is_said_unchecked_in_every_format() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("cli-rules-cut-probe"));
    let doc = "\\documentclass{article}\n\\begin{document}\n\\textcolor{red}{x}\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), doc).unwrap();
    let tiny = ["--set", "limits.provider_steps=1000"];
    let (json, stderr) = lint_in(&dir, "main.tex", &[&tiny[..], &["--format", "json"]].concat());
    let found = gaps(&json);
    let cut = found.iter().find(|r| r["message"].as_str().is_some_and(|m| m.contains("undefined-control-sequence")));
    let cut = cut.unwrap_or_else(|| panic!("no gap for the cut probe: {found:?} {stderr}"));
    assert!(cut["message"].as_str().unwrap().contains("limits.provider_steps"), "{cut}");
    assert_eq!(cut["severity"], "warning", "a gap is no error of the document: {cut}");
    let (sarif, _) = lint_in(&dir, "main.tex", &[&tiny[..], &["--format", "sarif"]].concat());
    assert!(sarif.contains("unread-document") && sarif.contains("limits.provider_steps"), "{sarif}");
    let (text, _) = lint_in(&dir, "main.tex", &tiny);
    assert!(text.contains("incomplete") && text.contains("unchecked"), "{text}");
    // with the default limits the probe ends: nothing unchecked, and the verdict is whole
    let (text, _) = lint_in(&dir, "main.tex", &[]);
    assert!(!text.contains("unchecked"), "{text}");
}

/// A lint of a run the document cache serves reads the same facts, so its findings are kept beside
/// that run and served with it (a package's check took half a minute on every warm run). They stand only while
/// every file the lint read holds: an edit, even inside a comment, lints again. Bug pinned: warm runs replayed the
/// run in half a second and then spent the rest in the rules.
#[test]
fn a_served_runs_lint_is_kept_until_a_file_it_read_changes() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("cli-rules-kept-lint"));
    let doc = |comment: &str, body: &str| {
        format!("\\documentclass{{article}}\n% {comment}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
    };
    let kept = "findings kept from the last lint";
    std::fs::write(dir.join("main.tex"), doc("a", "\\undefinedone")).unwrap();
    let (first, stderr) = lint_in(&dir, "main.tex", &["--format", "json", "-v"]);
    assert!(!stderr.contains(kept), "{stderr}");
    let (second, stderr) = lint_in(&dir, "main.tex", &["--format", "json", "-v"]);
    assert!(stderr.contains(kept), "{stderr}");
    assert_eq!(first, second);
    std::fs::write(dir.join("main.tex"), doc("b", "\\undefinedone")).unwrap();
    let (_, stderr) = lint_in(&dir, "main.tex", &["--format", "json", "-v"]);
    assert!(!stderr.contains(kept), "a comment edit lints again: {stderr}");
    std::fs::write(dir.join("main.tex"), doc("b", "\\undefinedtwo")).unwrap();
    let (third, stderr) = lint_in(&dir, "main.tex", &["--format", "json", "-v"]);
    assert!(!stderr.contains(kept) && third.contains("undefinedtwo") && !third.contains("undefinedone"), "{third}");
}

/// Which other documents read a file is no part of the key a lint is kept under, so the offer to
/// delete an entry of a shared `.bib` is decided when the findings are handed out, not stored with them. A second
/// document naming the file withdraws the offer from a lint served from the cache, and removing it restores it,
/// both without linting again. Pins a kept lint offering (or withholding) the deletion it was stored with.
#[test]
fn a_kept_lint_offers_a_deletion_only_while_no_other_document_reads_the_file() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("cli-rules-kept-shared"));
    let doc = |key: &str| {
        format!(
            "\\documentclass{{article}}\n\\begin{{document}}\nSee~\\cite{{{key}}}.\n\\bibliographystyle{{plain}}\n\\bibliography{{refs}}\n\\end{{document}}\n"
        )
    };
    std::fs::write(dir.join("main.tex"), doc("a")).unwrap();
    std::fs::write(dir.join("refs.bib"), "@book{a, title={A}}\n@book{b, title={B}}\n").unwrap();
    // the second document exists from the start, so no new file changes what the run is stored under
    std::fs::write(dir.join("other.tex"), doc("b").replace("{refs}", "{mine}")).unwrap();
    let kept = "findings kept from the last lint";
    let offers = |dir: &std::path::Path| {
        let (json, stderr) = lint_in(dir, "main.tex", &["--format", "json", "-v"]);
        let found: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
        let record = found.iter().find(|r| r["code"] == "uncited-bibliography-entry").expect("`b` is never cited");
        (record.get("edits").is_some(), stderr.contains(kept))
    };
    assert_eq!(offers(&dir), (true, false), "the first lint stores the offer");
    std::fs::write(dir.join("other.tex"), doc("b")).unwrap();
    assert_eq!(offers(&dir), (false, true), "a second document reads the file: no offer, from the kept lint");
    std::fs::write(dir.join("other.tex"), doc("b").replace("{refs}", "{mine}")).unwrap();
    assert_eq!(offers(&dir), (true, true), "the offer returns from the kept lint");
}

/// The readers of a file are the workspace's roots, found where `satex lint` finds roots, not just the
/// folders beside the document. A root in a sibling folder that names the `.bib` withdraws the deletion offer;
/// alone, the document is offered the deletion, as an unsafe fix. Pins a lookup that saw only two folders.
#[test]
fn a_root_in_a_sibling_folder_withdraws_the_deletion_offer() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("cli-rules-sibling-root"));
    let doc = |key: &str, bib: &str| {
        format!(
            "\\documentclass{{article}}\n\\begin{{document}}\nSee~\\cite{{{key}}}.\n\\bibliographystyle{{plain}}\n\\bibliography{{{bib}}}\n\\end{{document}}\n"
        )
    };
    for folder in ["a", "b"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
    }
    std::fs::write(dir.join("a/main.tex"), doc("a", "refs")).unwrap();
    std::fs::write(dir.join("a/refs.bib"), "@book{a, title={A}}\n@book{b, title={B}}\n").unwrap();
    let offer = |dir: &std::path::Path| {
        let (json, _) = lint_in(dir, "a/main.tex", &["--format", "json"]);
        let found: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
        let record = found.iter().find(|r| r["code"] == "uncited-bibliography-entry").expect("`b` is never cited");
        record.get("edits").map(|_| record["applicability"].as_str().unwrap_or_default().to_string())
    };
    assert_eq!(offer(&dir).as_deref(), Some("unsafe"), "alone, the deletion is offered");
    std::fs::write(dir.join("b/other.tex"), doc("b", "../a/refs")).unwrap();
    assert_eq!(offer(&dir), None, "a root in a sibling folder reads the file");
}

/// One rule holds for every file but the main one: a fix that deletes or rewrites text in a file another
/// root reads is not offered, whatever its extension. A chapter two documents `\\input` keeps its unused label; a
/// chapter only one reads is fixed; the main file's own fixes are untouched by the other root.
#[test]
fn a_chapter_two_roots_read_is_never_rewritten() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("cli-rules-shared-chapter"));
    let doc = |input: &str| {
        format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n\\label{{mine}}\n\\input{{{input}}}\n\\end{{document}}\n"
        )
    };
    for folder in ["a", "b"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
    }
    std::fs::write(dir.join("a/main.tex"), doc("chap")).unwrap();
    std::fs::write(dir.join("a/chap.tex"), "Text.\\label{unused}\n").unwrap();
    let offers = |dir: &std::path::Path| {
        let (json, _) = lint_in(dir, "a/main.tex", &["--format", "json"]);
        let found: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
        let has = |file: &str| {
            let found = found
                .iter()
                .filter(|r| r["code"] == "unused-label" && r["path"].as_str().is_some_and(|p| p.ends_with(file)));
            let found: Vec<_> = found.collect();
            assert!(!found.is_empty(), "an unused label in {file}");
            found.iter().all(|r| r.get("edits").is_some())
        };
        (has("a/chap.tex"), has("a/main.tex"))
    };
    assert_eq!(offers(&dir), (true, true), "one root reads the chapter: it keeps its fixes");
    std::fs::write(dir.join("b/other.tex"), doc("../a/chap")).unwrap();
    assert_eq!(offers(&dir), (false, true), "two roots read it: not rewritten; the main file still is");
}

/// A probe loads a candidate package once to see whether it defines a name; its verdict is kept whole.
/// Storing the package's interpreted cache besides doubled the probe's cost, and as there is one such cache per
/// package, it took the place of the document's own. Pins: no package cache of a probed package is written.
#[test]
fn a_provider_probe_stores_no_package_cache() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("cli-rules-probe-cache"));
    let cache = crate::support::own_cache(dir.join("cache"));
    std::fs::write(
        dir.join("main.tex"),
        "\\documentclass{article}\n\\begin{document}\n\\textcolor{red}{x}\n\\end{document}\n",
    )
    .unwrap();
    let out = crate::support::satex()
        .args(["lint", "-f", "main.tex", "--no-config", "--format", "json"])
        .env("SATEX_CACHE", &cache)
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let json = String::from_utf8_lossy(&out.stdout);
    assert!(json.contains("load `xcolor`"), "the probe ran and proposed xcolor: {json}");
    let names: Vec<String> =
        std::fs::read_dir(&cache).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(!names.iter().any(|n| n.starts_with("package-xcolor")), "{names:?}");
}

/// What a package defines does not hang on the project's files, so a probe's verdict serves every document.
/// Bug pinned: the verdict's key listed the project's files, so each new file in the folder ran every probe again
/// (seconds per lint).
#[test]
fn a_provider_probe_is_kept_across_documents() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("cli-rules-probe-kept"));
    let cache = crate::support::own_cache(dir.join("cache"));
    let kept = |file: &str| {
        let text = "\\documentclass{article}\n\\begin{document}\n\\textcolor{red}{x}\n\\end{document}\n";
        std::fs::write(dir.join(file), format!("% {file}\n{text}")).unwrap();
        let out = crate::support::satex()
            .args(["lint", "-f", file, "--no-config", "--format", "json"])
            .env("SATEX_CACHE", &cache)
            .current_dir(&dir)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).contains("load `xcolor`"));
        let names = std::fs::read_dir(&cache).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
        names.filter(|n| n.starts_with("kept-")).collect::<std::collections::BTreeSet<_>>()
    };
    let first = kept("main.tex");
    assert!(!first.is_empty(), "a probe's verdict is kept");
    let second = kept("other.tex");
    assert!(second.is_superset(&first));
    assert_eq!(second.len(), first.len() + 1, "only the second document's own findings are new");
}

/// What a package defines is the same with a document open in an editor, so a server session keeps the
/// probe's verdict for the next as a lint does. Bug pinned: an unsaved text anywhere kept every verdict from the disk,
/// so each visit of the page paid for each probe again.
#[test]
fn a_provider_probe_is_kept_across_sessions() {
    use std::io::{BufRead, BufReader, Write};
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("cli-rules-probe-sessions"));
    let cache = crate::support::own_cache(dir.join("cache"));
    let kept = |word: &str| {
        let text = format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n\\textcolor{{red}}{{x}} {word}\n\\end{{document}}\n"
        );
        std::fs::write(dir.join("main.tex"), &text).unwrap();
        let uri = format!("file://{}", dir.join("main.tex").display());
        let document = serde_json::json!({ "uri": uri, "languageId": "latex", "version": 1, "text": text });
        let messages = [
            serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "processId": null, "rootUri": null, "capabilities": {} } }),
            serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": { "textDocument": document } }),
            serde_json::json!({ "jsonrpc": "2.0", "method": "satex/analyze", "params": { "first": uri } }),
        ];
        let mut child = crate::support::satex()
            .args(["--no-config", "lsp", "--lines"])
            .env("SATEX_CACHE", &cache)
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut said = BufReader::new(child.stdout.take().unwrap()).lines().map(Result::unwrap);
        // the array of replies ends a message
        for message in messages {
            writeln!(stdin, "{message}").unwrap();
            assert!(said.any(|line| line.starts_with('[')), "the server ended");
        }
        drop(stdin);
        child.wait().unwrap();
        let names = std::fs::read_dir(&cache).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
        names.filter(|n| n.starts_with("kept-")).collect::<std::collections::BTreeSet<_>>()
    };
    let first = kept("one");
    assert!(!first.is_empty(), "a probe's verdict is kept beside an open document");
    assert_eq!(kept("two"), first, "the next session asks nothing anew");
}

/// A probe's text is satex's own, so what a package defines is the same from every folder and under every
/// project's lint settings, unless the folder has a file the package's lookups find first. Bug pinned: the verdict's
/// key held the folder, so each new folder paid for every probe again.
#[test]
fn a_provider_probe_is_kept_across_folders() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("cli-rules-probe-folders"));
    let cache = crate::support::own_cache(dir.join("cache"));
    let names = || {
        let names = std::fs::read_dir(&cache).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
        names.filter(|n| n.starts_with("kept-")).collect::<std::collections::BTreeSet<_>>()
    };
    // folder, files beside the document, new values kept (the lint's own is always one)
    type Row = (&'static str, &'static [(&'static str, &'static str)], Option<usize>);
    let rows: [Row; 4] = [
        ("a", &[], None),
        ("b", &[], Some(1)),
        ("c", &[("satex.yaml", "lint_off: [clones]\n")], Some(1)),
        ("d", &[("booktabs.sty", "\\ProvidesPackage{booktabs}\n")], None),
    ];
    let mut first = String::new();
    for (folder, files, new) in rows {
        let here = dir.join(folder);
        std::fs::create_dir_all(&here).unwrap();
        for (name, text) in files {
            std::fs::write(here.join(name), text).unwrap();
        }
        let text = "\\documentclass{article}\n\\begin{document}\n\\toprule\n\\end{document}\n";
        std::fs::write(here.join("main.tex"), text).unwrap();
        let lint = |more: &[&str]| {
            let mut command = crate::support::satex();
            command.args(["lint", "-f", "main.tex", "--format", "json"]).args(more).env("SATEX_CACHE", &cache);
            let out = command.current_dir(&here).stdin(Stdio::null()).output().unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        let before = names();
        let found = lint(&[]);
        if let Some(new) = new {
            assert_eq!(names().difference(&before).count(), new, "{folder}: only the lint's own findings are new");
        }
        assert_eq!(found, lint(&["--set", "cache.document=false"]), "{folder}: as without a kept probe");
        match folder {
            "a" => first = found,
            "d" => assert_ne!(found, first, "the folder's own booktabs defines nothing"),
            _ => assert_eq!(found, first, "{folder}"),
        }
    }
}

/// The commands that became `satex query` names still run for one release, hidden, and say on stderr
/// what to type: scripts keep working and learn the new name. The answer is the query's.
#[test]
fn a_folded_command_runs_and_names_its_query() {
    let dir = project("folded-alias");
    std::fs::write(dir.join("main.tex"), "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n").unwrap();
    let run = |args: &[&str]| {
        crate::support::satex()
            .args(args)
            .args(["-f", "main.tex"])
            .current_dir(&dir)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    let (old, new) = (run(&["tokens"]), run(&["query", "tokens"]));
    assert_eq!(old.stdout, new.stdout);
    assert!(String::from_utf8_lossy(&old.stderr).contains("satex tokens is now `satex query tokens`"));
    assert!(new.stderr.is_empty(), "{}", String::from_utf8_lossy(&new.stderr));
}

/// `satex dependencies` and `satex tlver` were commands of their own: now a format of the dependency-graph
/// query and `cache tlver`. The old names run for one release and say what replaces them.
#[test]
fn the_dependencies_and_tlver_commands_name_their_replacements() {
    let dir = project("folded-dependencies");
    std::fs::write(dir.join("main.tex"), "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n").unwrap();
    let run =
        |args: &[&str]| crate::support::satex().args(args).current_dir(&dir).stdin(Stdio::null()).output().unwrap();
    let old = run(&["dependencies", "-f", "main.tex"]);
    let new = run(&["query", "dependency-graph", "--format", "dot", "-f", "main.tex"]);
    assert_eq!(old.stdout, new.stdout);
    assert!(String::from_utf8_lossy(&old.stderr).contains("`satex query dependency-graph --format dot`"));
    let old = run(&["tlver", "report"]);
    assert!(String::from_utf8_lossy(&old.stderr).contains("`satex cache tlver`"));
    assert!(!String::from_utf8_lossy(&run(&["cache", "tlver", "report"]).stderr).contains("is now"));
}

/// A small slip in what is typed still gets an answer or the next step. `--explain c015`
/// (the number in lower case) said "no rule called", a misspelled code named no near one, and
/// `--set lint_off+=unused-label` refused a single entry because it was not written as a list.
#[test]
fn small_slips_get_an_answer() {
    let explain = |code: &str| {
        let out = crate::support::satex().args(["--no-config", "lint", "--explain", code]).output().unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    assert!(explain("c015").0 && explain("C015").0);
    let (ok, said) = explain("unused-labl");
    assert!(!ok && said.contains("did you mean `unused-label`?") && said.contains("--rules"), "{said}");
    let mut cfg = satex::project::config::Config::default();
    let before = cfg.lint_off.len();
    cfg.set("lint_off+", "unused-label").unwrap();
    cfg.set("lint_off+", "[unused-definition]").unwrap();
    assert_eq!(cfg.lint_off.len(), before + 2);
    assert!(cfg.set("limits.seconds+", "1").is_err(), "only a list takes `+`");
}

/// A place is one thing for every command that takes `--at`: a line its file has. Past the end
/// it names nothing, and the commands say so in one sentence and fail. On a line without a construct (a
/// comment) `explain` answers with what is in force there. Pins three answers to a line past the end
/// (`scope` listed the document's end, `slice` an empty slice with exit 0, `explain` "nothing at"), "nothing
/// at" for a comment line, `FILE:LINE` refused by `scope` and `slice`, and `slice --at 4 name` dropping the name.
#[test]
fn a_place_past_the_end_names_nothing() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("place");
    let text = "\\documentclass{article}\n% a note\n\\newcommand\\rootmacro{x}\n\\begin{document}\n\\input{chap}\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let run = |args: &[&str]| {
        let out = crate::support::satex()
            .args(args)
            .args(["-f", "main.tex", "--no-config"])
            .current_dir(&dir)
            .output()
            .unwrap();
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    for command in [
        &["query", "scope", "--at", "99:1"][..],
        &["slice", "--at", "99:1", "--list"],
        &["query", "explain", "rootmacro", "--at", "99"],
        &["query", "scope", "--at", "99", "--inject", "x"],
    ] {
        let (code, _, said) = run(command);
        assert!(code == Some(1) && said.contains("the file has no line 99"), "{command:?}: {said}");
    }
    let (code, _, said) = run(&["query", "scope", "--at", "chap.tex:9"]);
    assert!(code == Some(1) && said.contains("chap.tex has no line 9"), "{said}");
    // a file's line without a column, a comment's line
    let (code, listed, said) = run(&["query", "scope", "--at", "chap.tex:1", "--format", "json"]);
    assert!(code == Some(0) && listed.contains("rootmacro"), "{said}");
    let (code, before, said) = run(&["query", "explain", "rootmacro", "--at", "2", "--format", "json"]);
    assert!(code == Some(0) && !before.contains("main.tex"), "not defined at the comment before it: {before}{said}");
    let (code, after, said) = run(&["query", "explain", "rootmacro", "--at", "main.tex:4", "--format", "json"]);
    assert!(code == Some(0) && after.contains("main.tex"), "{after}{said}");
    let (code, _, said) = run(&["slice", "--at", "4", "rootmacro"]);
    assert!(code == Some(2) && said.contains("cannot be used with"), "{said}");
}

/// The graph of a whole run has tens of thousands of nodes. A reader gets the document's own, each package
/// summed into one node, and is told what that leaves out. A slice or `--all` shows more, and tools get all of it.
#[test]
fn the_dependency_graph_shows_the_documents_own_and_says_what_it_sums() {
    let dir = project("graph-view");
    std::fs::write(dir.join("mine.sty"), "\\newcommand\\ownmacro{y}\n").unwrap();
    let text = "\\documentclass{article}\n\\usepackage{mine}\n\\newcommand\\rootmacro{\\ownmacro}\n\
        \\begin{document}\n\\rootmacro\\input{chap}\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), text).unwrap();
    let run = |args: &[&str]| {
        let out = crate::support::satex()
            .args(args)
            .args(["-f", "main.tex"])
            .current_dir(&dir)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned())
    };
    // `  n12 [`, not the style line `  node [` nor an edge
    let is_node = |l: &str| l.strip_prefix("  n").is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()));
    let nodes = |dot: &str| dot.lines().filter(|l| is_node(l) && !l.contains(" -> ")).count();
    let (ok, short) = run(&["dependencies"]);
    let (_, all) = run(&["dependencies", "--all"]);
    assert!(ok && nodes(&short) < nodes(&all), "{short}");
    let (end, last) = (short.trim_end().lines().last().unwrap(), short.trim_end().lines().rev().nth(1).unwrap());
    assert!(end == "}" && last.starts_with("  // ") && last.contains("`--all`") && !all.contains("// "), "{last}");
    assert!(short.contains("rootmacro") && short.contains("shape=folder"), "{short}");
    assert_eq!(short, run(&["query", "dependency-graph", "--format", "dot"]).1);
    // every edge ends at a node that is drawn
    let drawn: std::collections::HashSet<&str> =
        short.lines().filter(|l| !l.contains(" -> ")).filter_map(|l| l.split_whitespace().next()).collect();
    for edge in short.lines().filter(|l| l.contains(" -> ")) {
        let mut ends = edge.split_whitespace();
        assert!(drawn.contains(ends.next().unwrap()) && drawn.contains(ends.nth(1).unwrap()), "{edge}");
    }
    for slice in [&["dependencies", "ownmacro"][..], &["dependencies", "--at", "3"], &["dependencies", "chap.tex"]] {
        let (ok, sliced) = run(slice);
        // `chap.tex` is plain text: whether any node stands in it is the run's own matter
        let some = nodes(&sliced) > 0 || slice[1] == "chap.tex";
        assert!(ok && some && nodes(&sliced) < nodes(&all), "{slice:?}: {sliced}");
        assert!(sliced.contains("left out"), "{slice:?}: {sliced}");
    }
    assert!(!run(&["dependencies", "nosuchname"]).0);
    let records = |args: &[&str]| -> Vec<serde_json::Value> {
        serde_json::from_str(&run(args).1).unwrap_or_else(|e| panic!("{args:?}: {e}"))
    };
    let whole = records(&["query", "dependency-graph", "--format", "json"]);
    assert!(whole.iter().all(|r| r["tag"] != "package"));
    assert_eq!(whole.len(), nodes(&all));
    assert!(records(&["query", "dependency-graph", "ownmacro", "--format", "json"]).len() < whole.len());
}

/// `project` says which TeX installation the run used. `distribution`, its older name, keeps its rows.
#[test]
fn the_project_query_names_the_installation() {
    let dir = project("installation");
    let run = |args: &[&str]| -> serde_json::Value {
        let out = crate::support::satex()
            .args(args)
            .args(["-f", "main.tex", "--format", "json"])
            .current_dir(&dir)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{args:?}: {e}"))
    };
    let project = run(&["query", "project"]);
    let found = project.as_array().unwrap().iter().find(|r| r["kind"] == "installation").expect("its row");
    let old = run(&["query", "distribution"]);
    assert_eq!(found["detail"], old[0]["message"]);
    assert_eq!(found["year"], old[0]["year"]);
    let trees = old.as_array().unwrap().iter().filter(|r| r["kind"] == "texmf-tree").count();
    assert_eq!(found["roots"].as_array().unwrap().len(), trees);
    let names = run(&["query", "--list"]);
    assert!(!names.as_array().unwrap().iter().any(|r| r["name"] == "distribution"));
}
