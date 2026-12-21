//! The rules every `satex` command follows the same way: where the input
//! comes from, which `--format` applies, what goes to stderr. See
//! doc/wiki/cli.md.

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

/// An empty stdin (`</dev/null`, as cron, CI and editors start satex) is
/// nothing piped in: the folder's root document is read, the same as from a
/// terminal. Bug pinned: every command analyzed an empty `<input>` instead,
/// and `lint` reported "0 errors" for a project it never read.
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

/// Intuition: the terminal names what a call takes, as the hover does. Pins the arguments shown by
/// number, where `[0][2]{3}` was read as three values of `\newcommand` (the first is a default).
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
        .args(["explain", "\\newcommand", "\\pair", "-f", "main.tex"])
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let pair = text.lines().find(|l| l.contains("\\pair[")).unwrap_or_default();
    assert!(pair.contains("\\pair[⟨") && pair.contains("⟩ = left]{⟨"), "{text}");
    assert!(text.contains(" = 0]") && !text.contains("[0]") && !text.contains("effective"), "{text}");
}

/// `explain` with an empty stdin explains in the root document too, never in
/// the smallest LaTeX document. Bug pinned: it said "nothing was piped in"
/// and did not know the project's own macros.
#[test]
fn explain_with_empty_stdin_uses_the_root() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("explain");
    let out =
        crate::support::satex().args(["explain", "rootmacro"]).current_dir(&dir).stdin(Stdio::null()).output().unwrap();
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

/// Intuition: where the text comes from changes no answer. Pins rules and queries that read the document again
/// by its name, which stdin had no file for: an argument left open was an error of latex.ltx there.
/// A fix alone differs: it edits a file, and piped text has none.
#[test]
fn a_piped_document_is_judged_as_its_file() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("cli-rules-piped"));
    let text = "\\documentclass{article}\n\\begin{document}\nHi \\textbf{never closed\n\nMore.\n\\end{document}\n";
    std::fs::write(dir.join("r.tex"), text).unwrap();
    let of = |name: &str, stdin: Stdio| {
        let out = crate::support::satex()
            .args(["lint", "--format", "json", "-f", name])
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
    assert!(file.to_string().contains("raised-error"), "{file}");
}

/// A stdin left open and silent gets one note on stderr instead of an
/// unexplained wait, and closing it then reads the root. Bug pinned: a run
/// started from a pipe that never closes hung without a word.
#[test]
fn silent_stdin_gets_a_note() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("silent");
    let mut child = crate::support::satex()
        .args(["query", "files", "--format", "json"])
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stderr = child.stderr.take().unwrap();
    // stdout drains on its own thread: a child blocked writing a full pipe
    // would never close stderr, and reading stderr to its end would hang
    let mut stdout = child.stdout.take().unwrap();
    let drained = std::thread::spawn(move || {
        let mut out = String::new();
        stdout.read_to_string(&mut out).map(|_| out)
    });
    // the note's first byte, then close stdin
    let mut first = [0u8; 1];
    stderr.read_exact(&mut first).unwrap();
    drop(child.stdin.take());
    let mut rest = String::new();
    stderr.read_to_string(&mut rest).unwrap();
    child.wait().unwrap();
    let out = drained.join().unwrap().unwrap();
    assert!(rest.contains("reading the document from stdin"), "{rest}");
    assert!(out.contains("main.tex"));
}

/// `satex cache` and its subcommands never read stdin, so an open pipe does
/// not hold them, and they print no note about a missing document. Bug
/// pinned: `satex cache` hung on an open stdin, and `cache show`, `prune`,
/// `stop` said "no document named (nothing was piped in)".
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

/// Before the first run there is no cache directory: every command that looks says so and ends
/// well. Bug pinned: `cache show` said "No such file or directory", with exit code 1.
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

/// The one-line package cache summary is on stderr for every command that
/// analyzes a document, not only `lint`. Bug pinned: `query`, `explain` and
/// the others built caches without saying so.
#[test]
fn every_analysis_names_its_package_caches() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("caches-line");
    for args in [&["query", "files", "-f", "main.tex"][..], &["explain", "rootmacro", "-f", "main.tex"]] {
        let out = crate::support::satex().args(args).current_dir(&dir).stdin(Stdio::null()).output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {stderr}");
        assert!(stderr.contains("package caches:"), "{args:?}: {stderr}");
    }
}

/// A broken satex.yaml is named once, by one path, however the run reaches
/// it. Bug pinned: `lint -f main.tex` warned three times, as `satex.yaml`,
/// `./satex.yaml` and the absolute path.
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

/// Intuition: a setting of the wrong type names itself and is dropped alone, as an unknown key is;
/// the rest of the file still applies. Bug pinned: `limits: {memory: abc, steps: 5}` said only
/// `invalid value: string "abc"` and threw the whole file away, `steps` with it.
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

/// Intuition: `lint_off` naming no rule silences nothing, so a misspelling says so and offers the
/// nearest code. Bug pinned: `lint_off: [unused-labl]` was accepted silently.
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

/// Intuition: a memory limit under what the kernel needs cannot be kept, and Rust aborts with
/// "memory allocation of 6 bytes failed". The run says so in a sentence instead.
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

/// A language client that closes stdin before `initialize` gets a sentence,
/// not the channel library's "disconnected channel".
#[test]
fn lsp_names_a_closed_client() {
    let out = crate::support::satex().arg("lsp").stdin(Stdio::null()).output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("closed the connection before `initialize`"), "{stderr}");
}

/// Intuition: a lint filter on a field no finding has selects nothing, so it says which fields
/// there are instead of "no findings". Pins `lint --filter rule=unused-label` (the rule's name is
/// the field `code`), which printed "no findings" while unused-label findings stood.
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

/// Intuition: `satex -f chapter.tex lint` on a chapter a document `\input`s reads it through that
/// document, as the editor does: alone, `\section` reads as undefined and every line is an error.
/// Pins the 47 false errors on doc/site/examples/chapter.tex; the root sits below the head of its
/// file, and a macro's bare `{#1}` in a sibling document must not count as naming the chapter.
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

/// Intuition: a slice's `filecontents*` copies are named as the document names its files, relative to
/// its folder. Run from that folder (`-f main.tex`, the folder `""`), the copy of a local package was
/// also written under its absolute path: compiling a stale slice would overwrite the user's file.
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

/// `--no-config` means no satex.yaml is read, also by the environment block `summary` ends with.
/// Pins that block discovering the configuration again and warning about a key of a file the
/// run had been told to ignore.
#[test]
fn summary_with_no_config_reads_no_config_file() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("summary-no-config");
    std::fs::write(dir.join("satex.yaml"), "no_such_key: 1\n").unwrap();
    let out = crate::support::satex()
        .args(["summary", "--no-config", "-f", "main.tex"])
        .current_dir(&dir)
        .output()
        .expect("satex runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("no_such_key"), "{stderr}");
}

/// Intuition: a query that finds nothing looked like one that did not run. It says so on stderr,
/// and stdout stays what a program reads: nothing for a pipe, `[]` as JSON.
#[test]
fn a_query_without_results_says_so_beside_its_output() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("empty-query");
    std::fs::write(dir.join("main.tex"), "Hello\\bye\n").unwrap();
    let ask = |extra: &[&str]| {
        let args = [&["query", "pgfkeys", "-f", "main.tex"], extra].concat();
        let out = crate::support::satex().args(args).current_dir(&dir).stdin(Stdio::null()).output().unwrap();
        (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let (stdout, stderr) = ask(&[]);
    assert!(stdout.is_empty() && stderr.contains("`pgfkeys` has no results here"), "{stdout}{stderr}");
    let (stdout, stderr) = ask(&["--format", "json"]);
    assert!(stdout.trim() == "[]" && stderr.contains("no results"), "{stdout}{stderr}");
}

/// Intuition: a flag that does nothing must not do it silently. Bug pinned: `--stats` on a command
/// without an analysis printed nothing at all.
#[test]
fn accounting_flags_on_a_command_without_analysis_are_told() {
    let out = crate::support::satex().args(["--stats", "--timings", "completions", "bash"]).output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("--stats has no effect") && err.contains("--timings has no effect"), "{err}");
}

/// Intuition: the reason an answer is empty is for the person, so it stays on stderr in every
/// format and stdout stays the empty JSON list. Bug pinned: `--format json` dropped the reason.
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

/// Intuition: a findings file CI uploads must exist, or the run fails. Bug pinned: a missing
/// folder printed one line and exited 0.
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

/// Intuition: a report must not cost the user a file. Bug pinned: `--output json=main.tex` put the
/// report in the document's place, with exit 0, and so did a second report in the first one's; `-`,
/// standard input elsewhere, made a file of that name.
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

/// Intuition: output that could not be written is no success, in any command and format, and the reason is on stderr.
/// A reader that has seen enough (`| head`) is no fault. Pins `satex lint --format json > /dev/full`: exit 0, nothing
/// written, nothing said, so a CI step kept an empty report.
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
        &["summary", "-f", "main.tex", "--format", "json"],
        &["tokens", "-f", "main.tex"],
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

/// Intuition: `--output` to a device or a pipe is written to it: it is never read, and never replaced by a file. Pins
/// `--output json=/dev/full`, read without end until the machine ended satex, and a FIFO that hung the run.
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

/// A chapter in a folder of its own is read through the document above it, as an editor reads it.
/// Bug pinned: `satex lint -f chapters/intro.tex` scanned only `chapters/`, found no root, and
/// reported `\section` as undefined and a missing `\begin{document}`.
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

/// `satex install` takes package names: a document given there is refused at once with the option
/// that names it. Bug pinned: `satex install doc.tex` took the file for a package and read every
/// root of the folder, two minutes in the satex repository.
#[test]
fn install_refuses_a_document_for_a_package() {
    let out = crate::support::satex().args(["install", "doc.tex"]).stdin(std::process::Stdio::null()).output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && stderr.contains("-f doc.tex"), "{stderr}");
}

/// Intuition: a file mostly of control bytes and bytes that are no UTF-8 is no TeX source, but a file given by
/// mistake; a stray NUL in a text is TeX's to report (`malformed::`). Bug pinned: a PNG was linted into 87
/// findings that quoted its bytes, and the run exited 0.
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
