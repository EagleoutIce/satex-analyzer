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

fn satex(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let out = crate::support::satex().args(args).current_dir(dir).stdin(Stdio::null()).output().unwrap();
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (out.status.code().unwrap_or(-1), text(&out.stdout), text(&out.stderr))
}

#[test]
fn what_a_query_cannot_use_is_an_error() {
    if !crate::support::installed() {
        return;
    }
    let dir = folder("refused", &[("a.tex", DOCUMENT)]);
    for args in [
        &["query", "plugins", "nothing-is-called-so", "--filter", "arity>x"][..],
        &["query", "options", "--for", ""],
        &["query", "options"],
        &["query", "produces"],
        &["query", "exprots"],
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

/// An example of [`Query::examples`] is what a person types first. `trace=true` and the like stand in it too.
#[test]
fn every_example_of_a_query_runs() {
    if !crate::support::installed() {
        return;
    }
    const PICTURE: &str = "\\documentclass{article}\n\\usepackage{geometry,graphicx,tikz}\n\\begin{document}\n\
        \\begin{tikzpicture}\n  \\draw (0,0) -- (1,1);\n\\end{tikzpicture}\n\\section{A}\nFigure 1\n\\end{document}\n";
    let dir = folder("examples", &[("main.tex", PICTURE)]);
    let queries: Vec<_> = satex::queries::query::Query::listed().collect();
    let check = |(name, query): (&str, satex::queries::query::Query)| {
        let (code, help, err) = satex(&dir, &["query", name, "--help"]);
        assert!(code == 0 && help.lines().count() < 25, "{name}: {err}{help}");
        for example in query.examples() {
            assert!(help.contains(&format!("satex query {example}")), "{name}: {help}");
            let mut words = vec!["query".to_string()];
            words.extend(example.split('\'').enumerate().flat_map(|(i, part)| match i % 2 {
                1 => vec![part.to_string()],
                _ => part.split_whitespace().map(str::to_string).collect(),
            }));
            // Their data is another year's or the network's.
            if ["updates", "tlver", "clones"].contains(&name) {
                continue;
            }
            if query.reads_document() {
                words.extend(["-f".into(), "main.tex".into()]);
            }
            let (code, _, err) = satex(&dir, &words.iter().map(String::as_str).collect::<Vec<_>>());
            assert_eq!(code, 0, "satex {}: {err}", words.join(" "));
        }
    };
    // The first one fills the caches the others share.
    let (first, others) = queries.split_at(1);
    check(first[0]);
    std::thread::scope(|s| {
        for part in others.chunks(others.len().div_ceil(4)) {
            s.spawn(|| part.iter().copied().for_each(&check));
        }
    });
}

#[test]
fn a_name_after_a_query_keeps_the_rows_about_it() {
    if !crate::support::installed() {
        return;
    }
    let dir = folder("rows_about", &[("a.tex", DOCUMENT)]);
    let ask = |query: &str, name: &str| {
        let (code, out, err) = satex(&dir, &["query", query, name, "-f", "a.tex", "--format", "json"]);
        assert_eq!(code, 0, "{query} {name}: {err}");
        serde_json::from_str::<Vec<serde_json::Value>>(&out).unwrap_or_default()
    };
    for name in ["\\toprule", "toprule"] {
        let rows = ask("exports", name);
        assert!(rows.iter().any(|r| r["file"] == "booktabs.sty"), "{name}: {rows:?}");
        assert!(rows.iter().all(|r| r["name"] == "toprule"), "{name}: {rows:?}");
    }
    for package in ["booktabs", "booktabs.sty"] {
        let rows = ask("exports", package);
        assert!(rows.iter().any(|r| r["name"] == "toprule"), "{package}: {rows:?}");
        assert!(rows.iter().all(|r| r["file"] == "booktabs.sty"), "{package}: {rows:?}");
    }
    assert_eq!(ask("tokens", "\\foo").len(), 2, "its definition and its call");
    assert!(ask("scope", "\\foo").iter().all(|r| r["name"] == "\\foo"));
    let draw = ask("exports", "\\draw");
    assert!(draw[0]["file"] == "tikz.sty" && draw[0]["role"] == "first", "{draw:?}");
    let mut files: Vec<_> = draw.iter().map(|r| r["file"].as_str()).collect();
    files.sort_unstable();
    files.dedup();
    assert_eq!(files.len(), draw.len(), "one row a file: {draw:?}");
    let nothing = ["query", "exports", "nothing-is-called-so", "-f", "a.tex", "--format", "json"];
    let (code, out, _) = satex(&dir, &nothing);
    assert_eq!((code, out.trim()), (1, "[]"));
}

#[test]
fn a_copy_of_a_primitive_does_what_the_primitive_does() {
    if !crate::support::installed() {
        return;
    }
    let dir = folder("primitive_copy", &[("a.tex", DOCUMENT)]);
    let name = r"name=\tex_aftergroup:D";
    let args = ["query", "scope", "--all", "-f", "a.tex", "--filter", name, "--format", "json"];
    let (code, out, err) = satex(&dir, &args);
    assert!(code == 0 && out.contains("after the current group"), "{code} {out}{err}");
}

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

#[test]
fn many_names_are_told_the_key_families_their_argument_reads() {
    if !crate::support::installed() {
        return;
    }
    let document = "\\documentclass{article}\n\\usepackage{keyval}\n\\makeatletter\n\
        \\define@key{Fam}{width}{}\n\\newcommand\\boxed@[1][]{\\setkeys{Fam}{#1}}\n\\let\\put\\boxed@\n\
        \\newcommand\\plain[1]{#1}\n\\begin{document}\n\\end{document}\n";
    let request = r#"{"queries":[{"type":"options","names":["\\put","\\plain","\\nothing"]}]}"#;
    let dir = folder("families", &[("a.tex", document), ("r.json", request)]);
    let (code, out, err) = satex(&dir, &["query", "--request", "r.json", "-f", "a.tex"]);
    let answers: serde_json::Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{code} {out}{err}"));
    assert_eq!(answers[0]["records"], serde_json::json!([{"for": "\\put", "family": "Fam"}]), "{out}");
}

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

#[test]
fn lint_takes_an_installed_package_by_name() {
    if !crate::support::installed() {
        return;
    }
    let dir = folder("by-name", &[]);
    let (code, out, err) = satex(&dir, &["lint", "gettitlestring", "--format", "json"]);
    assert!(code < 2 && err.contains("gettitlestring.sty"), "{code} {out}{err}");
    let (code, _, err) = satex(&dir, &["lint", "no-such-package-here"]);
    assert!(code == 1 && err.contains("name of an installed package or class"), "{code} {err}");
    // a file of that name wins
    std::fs::write(dir.join("gettitlestring"), UNDEFINED).unwrap();
    let (_, out, err) = satex(&dir, &["lint", "gettitlestring"]);
    assert!(out.contains("undefinedthing") && !err.contains("gettitlestring.sty"), "{out}{err}");
}

#[test]
fn a_held_limit_is_said_once_and_only_for_a_run() {
    let project = "limits:\n  build_runs: 200\n  build_widen_after: 200\n";
    let dir = folder("held", &[("satex.yaml", project), ("a.tex", DOCUMENT)]);
    for args in [&["-V"][..], &["--help"], &["lint", "--explain", "unused-label"], &["lint", "--rules"]] {
        let (_, _, err) = satex(&dir, args);
        assert!(!err.contains("ignored"), "{args:?}: {err}");
    }
    let (_, _, err) = satex(&dir, &["lint", "-f", "a.tex", "--set", "kernel=plain"]);
    let said: Vec<&str> = err.lines().filter(|l| l.contains("ignored")).collect();
    assert_eq!(said.len(), 1, "{err}");
    assert!(said[0].contains("limits.build_runs") && said[0].contains("limits.build_widen_after"), "{err}");
}

#[test]
fn the_text_names_severities_and_formats_as_the_rest_does() {
    let text = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{sec:unused}\n\\end{document}\n";
    let dir = folder("words", &[("a.tex", text)]);
    let (_, out, err) = satex(&dir, &["lint", "-f", "a.tex", "--format", "dot"]);
    assert!(err.contains("query dependency-graph"), "{out}{err}");
    if !crate::support::installed() {
        return;
    }
    let (_, out, _) = satex(&dir, &["lint", "-f", "a.tex"]);
    assert!(out.contains(" info") && !out.contains("suggestion"), "{out}");
}

#[test]
fn an_ot1_accent_is_named_where_it_is_written() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\begin{document}\n\\section{Grüße}\n\\end{document}\n";
    let dir = folder("accent", &[("a.tex", text)]);
    let (_, out, err) = satex(&dir, &["lint", "-f", "a.tex", "--format", "json"]);
    assert!(out.contains("first at a.tex:3:12"), "{out}{err}");
}

#[test]
fn stats_count_the_lines_read_of_each_file() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\begin{document}\n\\section{A}\n\\end{document}\n";
    let dir = folder("lines", &[("a.tex", text)]);
    let (_, _, err) = satex(&dir, &["lint", "-f", "a.tex", "--stats-json"]);
    let stats = err.lines().find_map(|l| serde_json::from_str::<serde_json::Value>(l).ok());
    let lines = stats.as_ref().and_then(|s| s["lines"].as_u64()).unwrap_or_else(|| panic!("{err}"));
    assert!((4..10_000_000).contains(&lines), "{lines}");
}

/// The `.aux` and `.toc` lines the run replays are texts of its own, no files read.
#[test]
fn verbose_names_only_files_as_read() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\begin{document}\n\\tableofcontents\n\\section{A}\\label{a} \\ref{a}\n\
                \\end{document}\n";
    let dir = folder("verbose-reading", &[("a.tex", text)]);
    let args = ["lint", "-v", "-f", "a.tex"];
    let out = crate::support::satex().args(args).current_dir(&dir).stdin(std::process::Stdio::null()).output().unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    let odd: Vec<&str> = said.lines().filter(|l| l.contains('\u{fffd}') || l.contains('\u{2}')).collect();
    assert!(said.contains("satex: reading a.tex") && odd.is_empty(), "{odd:?}\n{said}");
}

/// A run cut short gives the same findings and exit code in every format, and each says it was cut.
#[test]
fn a_stopped_run_is_not_clean_in_any_format() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\includegraphics{nofile.png}\n\
                \\newcount\\turns\\loop\\ifnum\\turns<200000 \\advance\\turns1 \\repeat\n\\end{document}\n";
    let dir = folder("stopped", &[("a.tex", text)]);
    let run = |format: &str| {
        let args = ["lint", "-f", "a.tex", "--set", "limits.steps=300000", "--set", "cache.document=false"];
        satex(&dir, &[&args[..], &["--format", format]].concat())
    };
    let (code, out, err) = run("text");
    assert!(code == 1 && out.contains("missing-graphic") && out.contains("incomplete: "), "{code} {out}{err}");
    for format in ["json", "sarif", "compact", "github", "csv"] {
        let (other, out, err) = run(format);
        assert_eq!(other, code, "{format}: {out}{err}");
        assert!(out.contains("missing-graphic") || out.contains("C009"), "{format}: {out}");
        assert!(out.contains("incomplete: "), "{format}: {out}");
        assert_eq!(format == "sarif", out.contains("\"executionSuccessful\": false"), "{format}: {out}");
    }
}

/// A file that is there and cannot be read (here: over `limits.file`) is not an empty one: a stream on it holds
/// unknown lines, and what errs after a class that was left out is not sure.
#[test]
fn a_file_that_is_not_read_is_not_an_empty_file() {
    if !crate::support::installed() {
        return;
    }
    let big = "%".repeat(5 << 20);
    let (data, class) = (format!("5\n{big}\n"), format!("\\def\\fromclass{{}}\n{big}\n"));
    let read = "\\documentclass{article}\n\\begin{document}\n\\openin3=data.txt \\read3 to\\line \
                \\count1=\\line\\relax\n\\end{document}\n";
    let loaded = "\\documentclass{big}\n\\begin{document}\n\\fromclass\n\\end{document}\n";
    let files = [("data.txt", &data[..]), ("big.cls", &class), ("read.tex", read), ("class.tex", loaded)];
    let dir = folder("unread", &files);
    for main in ["read.tex", "class.tex"] {
        let args = ["lint", "-f", main, "--set", "limits.file=4MiB", "--format", "json"];
        let (_, out, err) = satex(&dir, &args);
        let found: Vec<serde_json::Value> = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}{err}"));
        // The one sure error is that the file is not read.
        let sure: Vec<_> =
            found.iter().filter(|r| r["severity"] == "error" && r["code"] != "unread-document").collect();
        assert!(sure.is_empty(), "{main}: {sure:?}");
    }
}

/// The `satex …` lines of a page: those of its code blocks and those in backticks.
fn shown_commands(page: &str) -> Vec<String> {
    let mut fenced = false;
    let mut found = Vec::new();
    for line in page.lines().map(str::trim) {
        if line.starts_with("```") {
            fenced = !fenced;
        } else if fenced {
            found.push(line.strip_prefix("$ ").unwrap_or(line));
        } else {
            found.extend(line.split('`').skip(1).step_by(2));
        }
    }
    // `satex cache: …` is what satex says, not what one types.
    found.retain(|l| l.strip_prefix("satex ").is_some_and(|rest| !rest.split(' ').next().unwrap().ends_with(':')));
    found.into_iter().map(str::to_string).collect()
}

/// The words a shell passes on: quotes group, a `#` after a blank starts a comment.
fn words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    for (i, part) in command.split('\'').enumerate() {
        if i % 2 == 1 {
            words.push(part.to_string());
            continue;
        }
        let (part, comment) = part.split_once(" #").map_or((part, false), |(p, _)| (p, true));
        words.extend(part.split_whitespace().map(str::to_string));
        if comment {
            break;
        }
    }
    words
}

/// Shown commands that a test cannot run, by their first words (a whole line where one ends in `$`), each with why.
const NOT_RUN: &[(&str, &str)] = &[
    ("satex query$", "without a name it only says to give one"),
    ("satex query explain$", "needs a name of the reader's choosing"),
    ("satex slice$", "needs a name or a place in the reader's document"),
    ("satex query package-list", "stands for a package list of the reader's distribution"),
    ("satex lsp", "a server: it runs until the editor ends it"),
    ("satex gui", "a server: it runs until it is stopped"),
    ("satex install", "writes into the TeX installation"),
    ("satex completions install", "writes into the shell's configuration"),
    ("satex cache build", "analyzes every package it is given: minutes, and one needs an archive of its own"),
    ("satex cache fetch", "needs the network"),
    ("satex cache tlver", "needs the network or a whole TeX tree"),
    ("satex query tlver", "needs the fetched version database"),
    ("satex query updates", "needs the network"),
    ("satex query compat -f main.tex --texlive", "needs the fetched version database"),
    ("satex query compat -f pkg.tar.gz", "stands for an archive of the reader's"),
    ("satex trace -i", "reads commands from a terminal"),
    ("satex trace -f main.tex -i", "reads commands from a terminal"),
    ("satex new", "without a template or --from there is nothing to write"),
    ("satex slice NAME", "a name of the reader's own document"),
    ("satex query --request", "stands for a request file of the reader's"),
];

/// What a placeholder of a usage line stands for here.
fn filled(word: &str, after_query: bool) -> Option<String> {
    let word = word.trim_end_matches('…').trim_end_matches("...");
    Some(
        match word {
            "FILE" => "main.tex",
            "NAME" if after_query => "files",
            "NAME" => "foo",
            "PKG" => "geometry",
            "LIST" => "list.txt",
            "limits.<name>=<value>" => "limits.steps=1000000",
            "" => return None,
            other => other,
        }
        .to_string(),
    )
}

/// A page shows what a person types: every such line must still work.
#[test]
fn every_command_the_documentation_shows_runs() {
    if !crate::support::installed() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut pages = vec![root.join("README.md")];
    pages.extend(satex::project::paths::below(&root.join("doc/src/wiki"), |_| ()));
    pages.retain(|p| p.to_str().is_some_and(|p| p.ends_with(".md") || p.ends_with(".md.in")));
    let mut commands: Vec<String> =
        pages.iter().flat_map(|p| shown_commands(&std::fs::read_to_string(p).expect("a page"))).collect();
    commands.sort();
    commands.dedup();
    assert!(commands.len() > 50, "the pages were not read: {commands:?}");

    let filler = "Text.\n\n".repeat(30);
    let main = format!(
        "\\documentclass{{article}}\n\\usepackage{{booktabs}}\n\\newif\\iffoo\n\\newcommand{{\\foo}}{{x}}\n\\def\\gap{{y}}\n\
         \\begin{{document}}\n\\section{{A}}\n\\foo\n{filler}\\end{{document}}\n"
    );
    let shipped = ["doc/src/readme/typo.tex", "doc/src/wiki/how/example.tex"]
        .map(|p| (p, std::fs::read_to_string(root.join(p)).expect("a document a page names")));
    let mut used = vec![false; NOT_RUN.len()];
    let mut broken = Vec::new();
    for command in &commands {
        if let Some(at) = NOT_RUN.iter().position(|(start, _)| match start.strip_suffix('$') {
            Some(whole) => command == whole,
            None => command.starts_with(start),
        }) {
            used[at] = true;
            continue;
        }
        if command.contains("--watch") {
            continue;
        }
        let mut args = Vec::new();
        // `[..]` is optional.
        let mut optional = 0;
        for word in words(command).into_iter().skip(1) {
            optional += word.matches('[').count();
            if optional == 0 {
                args.extend(filled(&word, args.last().is_some_and(|a| a == "query")));
            }
            optional -= word.matches(']').count().min(optional);
        }
        let dir = folder("shown", &[("main.tex", &main), ("list.txt", "booktabs\n")]);
        for (path, text) in shipped.iter().filter(|(path, _)| command.contains(path)) {
            std::fs::create_dir_all(dir.join(path).parent().unwrap()).unwrap();
            std::fs::write(dir.join(path), text).unwrap();
        }
        if command.contains("mypackage/") {
            std::fs::create_dir_all(dir.join("mypackage")).unwrap();
            std::fs::write(dir.join("mypackage/mine.sty"), "\\ProvidesPackage{mine}\n").unwrap();
        }
        let (code, out, err) = satex(&dir, &args.iter().map(String::as_str).collect::<Vec<_>>());
        // A lint that finds something says so with its exit.
        if code != 0 && !(code == 1 && err.contains("lints.fail-on")) {
            broken.push(format!("{command}: {code} {}{}", out.lines().last().unwrap_or_default(), err.trim()));
        }
    }
    assert!(broken.is_empty(), "shown but broken:\n{}", broken.join("\n"));
    let stale: Vec<_> = NOT_RUN.iter().zip(&used).filter(|(_, used)| !**used).map(|((start, _), _)| start).collect();
    assert!(stale.is_empty(), "no page shows these any more: {stale:?}");
}
