//! The command line and `--request` check what they are given the same way, and `lint` ends the same way in every
//! form. See doc/wiki/cli.md and doc/wiki/queries.md.

use std::path::{Path, PathBuf};
use std::process::Stdio;

const DOCUMENT: &str =
    "\\documentclass{article}\n\\newcommand{\\foo}[1]{#1}\n\\begin{document}\nHello \\foo{x}\n\\end{document}\n";
const UNDEFINED: &str = "\\documentclass{article}\n\\begin{document}\n\\undefinedthing\n";

fn folder(tag: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("cli-checks-{tag}")));
    for (name, text) in files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    dir
}

/// Exit code, stdout and stderr of `satex args` in `dir`.
fn satex(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let out = crate::support::satex().args(args).current_dir(dir).stdin(Stdio::null()).output().unwrap();
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (out.status.code().unwrap_or(-1), text(&out.stdout), text(&out.stderr))
}

/// What a command does not take is refused, not passed over. Bug pinned: each of these ran and answered as if
/// the argument were not there, or with an empty success.
#[test]
fn what_a_query_cannot_use_is_an_error() {
    if !crate::support::installed() {
        return;
    }
    let dir = folder("refused", &[("a.tex", DOCUMENT)]);
    for args in [
        &["query", "side-effects", "\\foo"][..],
        &["query", "scope", "\\foo"],
        &["query", "options", "--for", ""],
        &["query", "explain", "--at", "3"],
        &["query", "definitions", "--filter", "arity>x"],
    ] {
        let (code, out, err) = satex(&dir, &[args, &["-f", "a.tex"]].concat());
        assert!(code == 1 && out.is_empty() && err.contains("satex:"), "{args:?}: {code} {out}{err}");
    }
    let (code, _, err) = satex(&dir, &["-f", "a.tex"]);
    assert!(code == 2 && err.contains("satex lint -f a.tex"), "{code} {err}");
    for place in ["preamble", "document"] {
        let (code, out, err) = satex(&dir, &["query", "scope", "--at", place, "-f", "a.tex", "--filter", "name=\\foo"]);
        assert!(code == 0 && out.contains("foo"), "{place}: {code} {out}{err}");
    }
}

/// A request is checked as the command line is. Bug pinned: an unknown filter field, a line past the end and a
/// field of the wrong type each gave records and no error, and a wrong shape a message about something else.
#[test]
fn a_request_is_checked_like_the_command_line() {
    if !crate::support::installed() {
        return;
    }
    let entries = [
        r#"{"type":"definitions","filter":"bogus=1"}"#,
        r#"{"type":"explain","names":["\\foo"],"at":"999"}"#,
        r#"{"type":"keys","prefix":5}"#,
        r#"{"type":"side-effects","names":["\\foo"]}"#,
        r#"{"type":"explain"}"#,
        r#"{"type":"options","name":""}"#,
    ];
    let request = format!(r#"{{"file":"a.tex","queries":[{}]}}"#, entries.join(","));
    let dir = folder(
        "request",
        &[("a.tex", DOCUMENT), ("r.json", &request), ("object.json", r#"{"queries":{}}"#), ("list.json", "[1]")],
    );
    let (code, out, err) = satex(&dir, &["query", "--request", "r.json"]);
    let answers: Vec<serde_json::Value> = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{code} {out}{err}"));
    assert_eq!(answers.len(), entries.len(), "{out}");
    for (entry, answer) in entries.iter().zip(&answers) {
        assert!(answer["error"].is_string() && answer.get("records").is_none(), "{entry}: {answer}");
    }
    for (file, names) in [("object.json", "array"), ("list.json", "object")] {
        let (code, _, err) = satex(&dir, &["query", "--request", file]);
        assert!(code == 1 && err.contains(names), "{file}: {code} {err}");
    }
}

/// `lint` ends the same way with and without `--fix`, in every format. Bug pinned: text `--fix` exited 0 with an
/// error left, printed `no findings` above `fixed 1`, and JSON had no final newline.
#[test]
fn lint_ends_alike_in_every_form() {
    if !crate::support::installed() {
        return;
    }
    let dir = folder("end", &[]);
    let document = dir.join("u.tex");
    for format in ["text", "json"] {
        std::fs::write(&document, UNDEFINED).unwrap();
        let (code, out, err) = satex(&dir, &["lint", "-f", "u.tex", "--format", format, "--fix"]);
        assert!(code == 1 && err.contains("of severity error"), "{format}: {code} {out}{err}");
        assert!(out.ends_with('\n'), "{format}: {out:?}");
    }
    let clean = DOCUMENT.replace("\\end{document}\n", "");
    std::fs::write(&document, clean).unwrap();
    let (code, out, err) = satex(&dir, &["lint", "-f", "u.tex", "--fix"]);
    assert!(code == 0 && out.contains("fixed") && !out.contains("no findings"), "{code} {out}{err}");
}

/// What the verdict calls incomplete fails `--fail-on incomplete`. Bug pinned: an unread package was named
/// `incomplete` and passed.
#[test]
fn the_verdict_decides_fail_on_incomplete() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{nothere}\n\\begin{document}\nx\n\\end{document}\n";
    let dir = folder("incomplete", &[("u.tex", text)]);
    let args = ["lint", "-f", "u.tex", "--fail-on", "incomplete", "--set", "lint_off=[C039,C015]"];
    let (code, out, err) = satex(&dir, &args);
    assert!(out.contains("incomplete") && code == 1, "{code} {out}{err}");
}

/// A file made read-only stays as it is. Bug pinned: `--fix` replaced it by a rename.
#[test]
fn fix_leaves_a_read_only_file() {
    if !crate::support::installed() {
        return;
    }
    let dir = folder("read-only", &[("u.tex", UNDEFINED)]);
    let path = dir.join("u.tex");
    let mut permissions = std::fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&path, permissions).unwrap();
    let (code, out, err) = satex(&dir, &["lint", "-f", "u.tex", "--fix"]);
    assert!(code == 1 && err.contains("read-only"), "{code} {out}{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), UNDEFINED);
}

/// A stream is a document in the current folder, however it is named. Bug pinned: `/dev/stdin` looked for
/// `\input` files in `/dev`, and `<(…)` findings were reported in a file called `63`.
#[cfg(target_os = "linux")]
#[test]
fn a_stream_is_read_from_the_current_folder() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\begin{document}\n\\input{sub}\n\\end{document}\n";
    let dir = folder("stream", &[("b.txt", text), ("sub.tex", "Text \\zz\n")]);
    let lint = |file: &str| {
        let input = std::fs::File::open(dir.join("b.txt")).unwrap();
        let out = crate::support::satex()
            .args(["lint", "--format", "compact", "-f", file])
            .current_dir(&dir)
            .stdin(input)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let dash = lint("-");
    assert!(dash.contains("sub.tex:1:6"), "{dash}");
    for file in ["/dev/stdin", "/dev/fd/0"] {
        assert_eq!(lint(file), dash, "{file}");
    }
}

/// Intuition: a text piped in is the job `texput`, built as often as a file. Bug class pinned: how often a document is
/// built hung on whether it has a path, so a piped one never read back what it wrote (`Figure ??`, `[?]`, no contents)
/// and the rules on its references were silent.
#[test]
fn a_piped_document_is_built_like_a_file() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\begin{document}\n\\section{R}\\label{s}\nSee Figure~\\ref{s}.\\cite{k}\n\
                \\bibliographystyle{plain}\\bibliography{refs}\n\\end{document}\n";
    let bib = "@book{k, author={Al Ni}, title={T}, publisher={P}, year={2000}}\n";
    let dir = folder("piped", &[("texput.tex", text), ("refs.bib", bib)]);
    let run = |command: &[&str], file: &str| {
        let input = std::fs::File::open(dir.join("texput.tex")).unwrap();
        let args = [command, &["-f", file]].concat();
        let out = crate::support::satex().args(args).current_dir(&dir).stdin(input).output().unwrap();
        String::from_utf8_lossy(&out.stdout).replace("texput.tex", "<input>")
    };
    let typeset = ["query", "typeset", "--format", "compact"];
    let piped = run(&typeset, "-");
    assert!(!piped.contains("??") && !piped.contains("[?]"), "{piped}");
    assert_eq!(piped, run(&typeset, "texput.tex"));
    let lint = ["lint", "--format", "compact"];
    let found = run(&lint, "-");
    assert!(found.contains("reference-name-mismatch"), "{found}");
    assert_eq!(found, run(&lint, "texput.tex"));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "the build's files stay in memory");
}

/// A file name is bytes. Bug pinned: a name that is no UTF-8 ended the run in a panic.
#[cfg(target_os = "linux")]
#[test]
fn a_name_that_is_no_utf8_does_not_panic() {
    use std::os::unix::ffi::OsStrExt;
    if !crate::support::installed() {
        return;
    }
    let dir = folder("bytes", &[]);
    let name = std::ffi::OsStr::from_bytes(b"caf\xe9.tex");
    std::fs::write(dir.join(name), DOCUMENT).unwrap();
    for args in [vec!["lint".into(), "-f".into(), name.to_os_string()], vec!["lint".into()]] {
        let out = crate::support::satex().args(&args).current_dir(&dir).stdin(Stdio::null()).output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!err.contains("hit a bug") && !err.contains("panicked"), "{args:?}: {err}");
        assert!(matches!(out.status.code(), Some(0 | 1)), "{args:?}: {err}");
    }
}

/// `--config` reads as a discovered `satex.yaml` does, and a `--set` typo names a path that can be typed. Bug
/// pinned: an unknown key in `--config` ended the run, and `limts.memory` was answered with `lints`.
#[test]
fn settings_are_lenient_in_files_and_exact_in_hints() {
    if !crate::support::installed() {
        return;
    }
    let dir =
        folder("config", &[("a.tex", DOCUMENT), ("k.yaml", "unknown_k: 1\n"), ("t.yaml", "limits:\n\tmemory: 2GiB\n")]);
    let (code, _, err) = satex(&dir, &["lint", "-f", "a.tex", "--config", "k.yaml"]);
    assert!(code == 0 && err.contains("unknown_k"), "{code} {err}");
    let (code, _, err) = satex(&dir, &["lint", "-f", "a.tex", "--config", "t.yaml"]);
    assert!(code == 0 && err.contains("tab"), "{code} {err}");
    for typo in ["limts.memory=8GiB", "limits.memroy=8GiB"] {
        let (code, _, err) = satex(&dir, &["lint", "-f", "a.tex", "--set", typo]);
        assert!(code == 1 && err.contains("`limits.memory`"), "{typo}: {code} {err}");
    }
}
