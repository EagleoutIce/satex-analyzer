//! `satex trace --lines FROM:TO` / `--steps FROM:TO`: only the events in
//! range are recorded, a line range keeps what the calls on its lines do,
//! and a malformed range is an error.

use std::process::Output;

fn trace(dir: &std::path::Path, range: &[&str]) -> Output {
    crate::support::satex()
        .args(["--no-config", "--no-classes", "--no-packages", "--set", "limits.seconds=0", "trace", "-f"])
        .arg(dir.join("main.tex"))
        .args(range)
        .args(["--format", "json"])
        .output()
        .unwrap()
}

/// `(name, file, line)` of every event.
fn events(dir: &std::path::Path, range: &[&str]) -> Vec<(String, String, u64)> {
    let output = trace(dir, range);
    assert!(output.status.success(), "{range:?}: {}", String::from_utf8_lossy(&output.stderr));
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    rows.iter()
        .map(|r| (r["name"].as_str().unwrap().into(), r["file"].as_str().unwrap().into(), r["line"].as_u64().unwrap()))
        .collect()
}

fn document(tag: &str) -> std::path::PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-trace-range-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("child.tex"), "\\def\\x{\\relax}\n").unwrap();
    std::fs::write(dir.join("main.tex"), "\\def\\a{\\relax}\n\\def\\b{\\a}\n\\b\n\\a\n\\input child \\x\n").unwrap();
    dir
}

fn has(events: &[(String, String, u64)], name: &str, file: &str, line: u64) -> bool {
    events.iter().any(|(n, f, l)| n == name && f == file && *l == line)
}

#[test]
fn a_line_range_keeps_its_lines_and_what_their_calls_do() {
    let dir = document("lines");
    let line3 = events(&dir, &["--lines", "3:3"]);
    // `\b` on line 3, then `\a` and `\relax` from the bodies on lines 1–2.
    assert!(has(&line3, "\\b", "main.tex", 3));
    assert!(has(&line3, "\\a", "main.tex", 2));
    assert!(has(&line3, "\\relax", "main.tex", 1));
    assert!(!line3.iter().any(|(n, _, l)| n == "\\def" || *l == 4), "{line3:?}");
    // The bodies on lines 1–2 run from lines 3 and 4: not part of `:2`.
    let head = events(&dir, &["--lines", ":2"]);
    assert_eq!(head.iter().filter(|(n, ..)| n == "\\def").count(), 2);
    assert!(!head.iter().any(|(n, ..)| n == "\\relax"), "{head:?}");
    // A file read on line 5 is part of that line.
    let line5 = events(&dir, &["--lines", "5:"]);
    assert!(has(&line5, "\\def", "child.tex", 1));
    assert!(has(&line5, "\\relax", "child.tex", 1));
    assert!(!line5.iter().any(|(_, f, l)| f == "main.tex" && (1..5).contains(l)), "{line5:?}");
}

#[test]
fn a_step_range_keeps_only_those_steps() {
    let dir = document("steps");
    let all = events(&dir, &[]);
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&trace(&dir, &[]).stdout).unwrap();
    let index = |i: usize| rows[i]["index"].to_string();
    let some = events(&dir, &["--steps", &format!("{}:", index(2))]);
    let first = events(&dir, &["--steps", &format!(":{}", index(1))]);
    assert!(!first.is_empty() && !some.is_empty());
    assert!(first.len() + some.len() <= all.len());
    assert_eq!(&all[..first.len()], &first[..]);
    assert_eq!(&all[all.len() - some.len()..], &some[..]);
}

/// A step's `index` is its number in the whole run, so `--steps N:N` finds the row the full trace numbers N, and a
/// range does not number its rows anew. u09 saw `--steps 678:678` miss the row labelled 678.
#[test]
fn a_step_keeps_its_number_under_a_step_range() {
    let dir = document("numbers");
    let rows = |range: &[&str]| -> Vec<(u64, String)> {
        let output = trace(&dir, range);
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
        rows.iter().map(|r| (r["index"].as_u64().unwrap(), r["name"].as_str().unwrap().to_string())).collect()
    };
    let all = rows(&[]);
    assert!(all.len() > 3, "{all:?}");
    for (index, name) in &all {
        let n = index.to_string();
        assert_eq!(rows(&["--steps", &format!("{n}:{n}")]), [(*index, name.clone())]);
    }
    let (from, to) = (all[1].0, all[all.len() - 2].0);
    let inner: Vec<_> = all.iter().filter(|(i, _)| (from..=to).contains(i)).cloned().collect();
    assert_eq!(rows(&["--steps", &format!("{from}:{to}")]), inner);
}

/// A line range numbers no step anew, so a number read under `--lines` names the same step under `--steps`.
/// Pins the same expansion numbered 0 under `--lines 6:6` and 58845 without it.
#[test]
fn a_step_keeps_its_number_under_a_line_range() {
    let dir = document("line-numbers");
    let rows = |range: &[&str]| -> Vec<(u64, u64)> {
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&trace(&dir, range).stdout).unwrap();
        rows.iter().map(|r| (r["index"].as_u64().unwrap(), r["line"].as_u64().unwrap())).collect()
    };
    let all = rows(&[]);
    let kept = rows(&["--lines", "4:4"]);
    assert!(!kept.is_empty() && kept.iter().all(|row| all.contains(row)), "{kept:?} of {all:?}");
}

/// `trace --format compact` picks the steps the other formats do, and an undefined command is one of them. Pins
/// `--filter` passed over, and no line at all for `\unknowncmd`.
#[test]
fn a_compact_trace_is_filtered_and_shows_an_undefined_command() {
    let dir = document("compact");
    std::fs::write(dir.join("main.tex"), "\\def\\a{x}\n\\def\\b{y}\n\\a\n\\b\nsee \\unknowncmd.\n").unwrap();
    let compact = |args: &[&str]| -> String {
        let output = crate::support::satex()
            .args(["--no-config", "--no-classes", "--no-packages", "trace", "--format", "compact", "-f"])
            .arg(dir.join("main.tex"))
            .args(args)
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    let all = compact(&[]);
    assert!(all.contains("\\a ⇒ x") && all.contains("\\unknowncmd ⇒ undefined"), "{all}");
    let some = compact(&["--filter", "name=\\b"]);
    assert!(some.contains("\\b ⇒ y") && !some.contains("\\a ⇒"), "{some}");
    let line = compact(&["--lines", "5:5"]);
    assert!(line.contains("undefined") && !line.contains("⇒ x"), "{line}");
}

/// An empty trace says why. Pins "`trace` has no results here" for a range past the end, a step past the last,
/// lines nothing runs on and a filter that accepts nothing.
#[test]
fn an_empty_trace_says_why() {
    let dir = document("why");
    let said = |args: &[&str]| String::from_utf8(trace(&dir, args).stderr).unwrap();
    for (args, why) in [
        (["--lines", "90:91"], "main.tex has 5 lines"),
        (["--steps", "90000:90001"], "the run has no step 90000:90001"),
        (["--filter", "name=nothing"], "no step matches the filter"),
    ] {
        let said = said(&args);
        assert!(said.contains(why), "{args:?}: {said}");
    }
}

/// A body a call collects and runs later (a `frame`'s) is part of the lines it is written on. Pins
/// `--lines` of two lines inside a `frame` showing nothing of the second.
#[test]
fn a_line_range_keeps_a_collected_body_on_its_own_lines() {
    let dir = document("collected");
    let main = "\\def\\x{X}\n\\long\\def\\body#1\\stop{#1}\n\\body\n\\relax\n\\x\n\\stop\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    let line = main.lines().position(|l| l == "\\x").unwrap() + 1;
    let kept = events(&dir, &["--lines", &format!("{line}:{line}")]);
    assert!(has(&kept, "\\x", "main.tex", line as u64), "{kept:?}");
    assert!(!kept.iter().any(|(n, ..)| n == "\\relax"), "{kept:?}");
}

#[test]
fn a_malformed_range_is_an_error() {
    let dir = document("bad");
    for range in [["--lines", "a:b"], ["--steps", "1:x"], ["--lines", "5:3"]] {
        let output = trace(&dir, &range);
        assert!(!output.status.success(), "{range:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("range"), "{range:?}");
    }
}

/// `trace --interactive`, fed `input` on stdin: `(line, name)` of every
/// event header printed.
fn stepped(dir: &std::path::Path, input: &str) -> Vec<(u64, String)> {
    stepped_with(dir, &[], input)
}

fn stepped_with(dir: &std::path::Path, args: &[&str], input: &str) -> Vec<(u64, String)> {
    use std::io::Write;
    let mut child = crate::support::satex()
        .args(["--no-config", "--no-classes", "--no-packages", "--set", "limits.seconds=0", "trace", "-i", "-f"])
        .arg(dir.join("main.tex"))
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    out.lines()
        .filter(|l| l.starts_with('['))
        .filter_map(|l| {
            let mut words = l.split_whitespace().skip(2);
            let name = words.next()?.to_string();
            let line = words.next()?.rsplit(':').nth(1)?.parse().ok()?;
            Some((line, name))
        })
        .collect()
}

#[test]
fn interactive_l_goes_to_the_next_main_file_line() {
    let dir = document("line");
    let all = stepped(&dir, "");
    assert!(all.iter().any(|(l, n)| *l == 3 && n == "\\b"), "{all:?}");
    let steps = stepped(&dir, "\nl\nl\nq\n");
    let main_lines: Vec<u64> = steps.iter().map(|(l, _)| *l).collect();
    // Enter reaches the second event, each `l` then leaves the line it is on.
    assert_eq!(steps.len(), 4, "{steps:?}");
    assert!(main_lines[2] != main_lines[1] && main_lines[3] != main_lines[2], "{steps:?}");
}

#[test]
fn interactive_s_skips_to_a_line() {
    let dir = document("skip");
    let steps = stepped(&dir, "s 3\nq\n");
    assert_eq!(steps.first().map(|(l, _)| *l), Some(1), "{steps:?}");
    assert_eq!(steps.get(1), Some(&(3, "\\b".to_string())), "{steps:?}");
    // A line past the end runs the trace out.
    assert_eq!(stepped(&dir, "s 99\nq\n").len(), 1);
}

#[test]
fn interactive_o_steps_over_a_call() {
    let dir = crate::support::tmp_root().join(format!("satex-trace-range-over-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), "\\def\\a{\\relax}\n\\def\\b{\\a\\relax}\n\\b\n\\a\n").unwrap();
    let into = stepped(&dir, "s 3\n\nq\n");
    assert_eq!(into.get(2), Some(&(2, "\\a".to_string())), "{into:?}");
    // Over `\b` skips `\a` and `\relax` from its body and lands on line 4.
    let over = stepped(&dir, "s 3\no\nq\n");
    assert_eq!(over.get(1), Some(&(3, "\\b".to_string())), "{over:?}");
    assert_eq!(over.get(2), Some(&(4, "\\a".to_string())), "{over:?}");
}

/// A key the line stepper does not know steps nowhere: it says so with the keys, and `?` lists them.
#[test]
fn interactive_an_unknown_key_says_so_and_does_not_step() {
    let dir = document("keys");
    assert_eq!(stepped(&dir, "x\n?\nq\n").len(), 1);
    let mut child = crate::support::satex()
        .args(["--no-config", "--no-classes", "--no-packages", "--set", "limits.seconds=0", "trace", "-i", "-f"])
        .arg(dir.join("main.tex"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    std::io::Write::write_all(&mut child.stdin.take().unwrap(), b"x\n?\nq\n").unwrap();
    let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    assert!(out.contains("unknown key, one of:") && out.contains("keys:"), "{out}");
}

#[test]
fn ranges_can_name_a_file() {
    let dir = document("file");
    // `child.tex` holds line 1 only; `\x` on line 5 of main.tex reads it.
    let rows = |args: &[&str]| events(&dir, args);
    let in_child = rows(&["--lines", "child.tex:1:1"]);
    assert!(in_child.iter().any(|(n, f, l)| n == "\\def" && f == "child.tex" && *l == 1), "{in_child:?}");
    assert!(in_child.iter().all(|(_, f, _)| f == "child.tex"), "{in_child:?}");
    // Without the extension, and as positions.
    assert_eq!(rows(&["--lines", "child:1:1"]), in_child);
    let from = rows(&["--from", "child.tex:1", "--to", "child.tex:1"]);
    assert_eq!(from, in_child);
    // Two files in one range are an error.
    let output = trace(&dir, &["--from", "child.tex:1", "--to", "main.tex:3"]);
    assert!(!output.status.success());
}

#[test]
fn interactive_l_and_s_follow_the_named_file() {
    let dir = document("ifile");
    let steps = stepped_with(&dir, &["--from", "child.tex:1"], "l\nq\n");
    assert!(!steps.is_empty(), "{steps:?}");
}

#[test]
fn trace_shows_only_the_documents_own_files_unless_asked() {
    let dir = document("internal");
    let files = |extra: &[&str]| -> std::collections::BTreeSet<String> {
        events(&dir, extra).into_iter().map(|(_, f, _)| f).collect()
    };
    let own = files(&[]);
    assert!(own.iter().all(|f| f == "main.tex" || f == "child.tex"), "{own:?}");
    assert!(files(&["--include-internal"]).contains("latex.ltx"));
}

#[test]
fn interactive_reports_skipped_internal_steps_and_the_output_of_a_range() {
    let dir = crate::support::tmp_root().join(format!("satex-trace-range-out-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.tex"), "\\documentclass{article}\n\\def\\a{world}\nhello \\a\n").unwrap();
    let text = |args: &[&str]| -> String {
        use std::io::Write;
        let mut child = crate::support::satex()
            .args(["--no-config", "--no-classes", "--no-packages", "--set", "limits.seconds=0", "trace", "-i", "-f"])
            .arg(dir.join("main.tex"))
            .args(args)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(b"c\n").unwrap();
        String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
    };
    let hidden = text(&[]);
    assert!(hidden.contains("internal steps skipped (use --include-internal)"), "{hidden}");
    assert!(hidden.contains("-- end of the trace"), "{hidden}");
    // No range, no output line; a range gets the text its lines typeset.
    assert!(!hidden.contains("output:"), "{hidden}");
    let ranged = text(&["--from", "3"]);
    assert!(ranged.contains("output:\nhello world"), "{ranged}");
    assert!(!text(&["--include-internal"]).contains("internal steps skipped"));
}

/// `--inject TEXT --at [FILE:]LINE[:COL]`: the text is read there as if it
/// stood in the file, with the definitions in force at that point, and the
/// trace keeps what it does; the files on disk stay as they were.
#[test]
fn an_injected_text_is_traced_where_it_is_put() {
    let dir = document("inject");
    // `\b` is defined on line 2: put after it, it runs `\a` and `\relax`.
    let after = events(&dir, &["--inject", "\\b", "--at", "3"]);
    assert!(has(&after, "\\b", "main.tex", 3), "{after:?}");
    assert!(has(&after, "\\a", "main.tex", 2), "{after:?}");
    assert!(!after.iter().any(|(n, _, l)| n == "\\def" || *l == 4), "{after:?}");
    // In a file `\input` reads, at a column: the name is defined there.
    let child = events(&dir, &["--inject", "\\x", "--at", "child.tex:1:15"]);
    assert!(has(&child, "\\x", "child.tex", 1), "{child:?}");
    assert_eq!(std::fs::read_to_string(dir.join("child.tex")).unwrap(), "\\def\\x{\\relax}\n");
    // The main file named by its name is the main file.
    let named = events(&dir, &["--inject", "\\b", "--at", "main.tex:3"]);
    assert!(has(&named, "\\b", "main.tex", 3), "{named:?}");
    // A line past the end is an error, not an empty trace.
    assert!(!trace(&dir, &["--inject", "\\b", "--at", "40"]).status.success());
}

fn request(dir: &std::path::Path, body: serde_json::Value) -> serde_json::Value {
    use std::io::Write;
    let mut child = crate::support::satex()
        .args(["--no-config", "--no-classes", "--no-packages", "--set", "limits.seconds=0", "query", "--request", "-"])
        .current_dir(dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(body.to_string().as_bytes()).unwrap();
    serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap()
}

/// A trace step says how a call got its text: the definition's parameters
/// and body, the arguments, and what that inserts; and `trace_stop` ends the
/// run at a step, so a query in the same request sees the state there.
#[test]
fn a_trace_step_shows_its_call_and_a_stop_shows_the_state_there() {
    let dir = crate::support::tmp_root().join(format!("satex-trace-stop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = "\\def\\v{old}\n\\def\\twice#1{#1#1\\def\\v{new}}\n\\twice{ab}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    let line = main.lines().position(|l| l.starts_with("\\twice")).unwrap() + 1;
    let config = |stop: Option<u32>| {
        let mut c = serde_json::json!({ "trace": "true", "trace_lines": format!("[{line}, {line}]") });
        if let Some(stop) = stop {
            c["trace_stop"] = serde_json::json!(stop.to_string());
        }
        c
    };
    let ask = |stop| {
        let body = serde_json::json!({ "file": dir.join("main.tex"), "config": config(stop),
            "queries": [{ "type": "trace" }, { "type": "explain", "names": ["\\v"] }] });
        request(&dir, body)
    };
    let full = ask(None);
    let call = full[0]["records"].as_array().unwrap().iter().find(|r| r["name"] == "\\twice").cloned().unwrap();
    assert_eq!(call["parameters"], "#1", "{call}");
    assert_eq!(call["arguments"], serde_json::json!(["ab"]), "{call}");
    assert!(call["body"].as_str().unwrap().starts_with("#1#1"), "{call}");
    assert!(call["inserts"].as_str().unwrap().starts_with("abab"), "{call}");
    assert!(full[1].to_string().contains("new"), "{full}");
    let index = call["index"].as_u64().unwrap() as u32;
    let stopped = ask(Some(index));
    assert!(stopped[1].to_string().contains("old") && !stopped[1].to_string().contains("new"), "{stopped}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A traced call shows its own arguments, not those of the first call at the same site: a
/// macro's body is one site for every call. Pins the trace widget's arguments, which came from
/// the site's first call (a call from a package's load) and, once the traced run replayed
/// package caches (no arguments kept), from none.
#[test]
fn a_traced_call_shows_its_own_arguments() {
    let dir = crate::support::tmp_root().join(format!("satex-trace-own-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = "\\def\\inner#1{#1}\n\\def\\outer#1{\\inner{#1}}\n\\outer{first}\n\\outer{second}\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    let line = main.lines().position(|l| l.contains("second")).unwrap() + 1;
    let body = serde_json::json!({ "file": dir.join("main.tex"),
        "config": { "trace": "true", "trace_lines": format!("[{line}, {line}]") }, "queries": [{ "type": "trace" }] });
    let out = request(&dir, body);
    let rows = out[0]["records"].as_array().unwrap();
    let inner = rows.iter().find(|r| r["name"] == "\\inner").cloned().unwrap();
    assert_eq!(inner["arguments"], serde_json::json!(["second"]), "{inner}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A register a trace step names by number carries the names the run
/// allocated to it: `\newcount` gave `\@tempcnta` its count.
#[test]
fn a_register_in_the_trace_carries_its_allocated_name() {
    if !crate::support::installed() {
        return;
    }
    let source =
        "\\documentclass{article}\n\\begin{document}\n\\makeatletter\\@tempcnta=5 \\makeatother\n\\end{document}\n";
    let cfg = satex::project::config::Config { trace: true, ..crate::support::config() };
    let analysis = satex::analysis::machine::Machine::analyze(source, None, &cfg);
    let rows = satex::queries::query::run(
        &analysis,
        satex::queries::query::Query::Trace,
        &satex::queries::query::Filter::Always,
    );
    let named = rows.iter().filter_map(|r| r.get("aliases")?.as_object()).flatten().any(|(register, names)| {
        register.starts_with("\\count") && names.as_array().is_some_and(|n| n.iter().any(|n| n == "\\@tempcnta"))
    });
    assert!(named, "no step names \\@tempcnta's count");
}

/// The playground's plain-TeX leap-year example, traced: each assignment
/// carries the register's value (an `\advance`-style one the value before
/// it too), each `\ifnum` the branch TeX takes. 1900 is no leap year (4
/// and 100 divide it, 400 does not), 1990 none, 1996 and 2000 are.
#[test]
fn the_leap_year_trace_records_values_and_branches() {
    let source = include_str!("../../doc/site/examples/leapyear.tex");
    let cfg = satex::project::config::Config {
        engine: Some(satex::project::config::Engine::Tex),
        kernel: Some(satex::plugins::Kernel::Plain),
        trace: true,
        ..crate::support::config()
    };
    let analysis = satex::analysis::machine::Machine::analyze(source, None, &cfg);
    let rows = satex::queries::query::run(
        &analysis,
        satex::queries::query::Query::Trace,
        &satex::queries::query::Filter::Always,
    );
    let of = |step: &str, name: &str| -> Vec<String> {
        rows.iter()
            .filter(|r| r["step"] == step && r["name"] == name)
            .filter_map(|r| r["detail"].as_str().map(str::to_owned))
            .collect()
    };
    let years = ["1900", "1990", "1996", "2000", "2004"];
    assert_eq!(of("assign", "\\count10")[..years.len()], years, "{rows:?}");
    // \divide\count1 by 4 after \count1=1900
    assert_eq!(of("assign", "\\count1").get(1).map(String::as_str), Some("1900 → 475"));
    let compared = of("branch", "\\ifnum");
    // \ifnum\count1=\count10 for 1900: 1900 is 4 · 475
    assert_eq!(compared.first().map(String::as_str), Some("1900 = 1900: true"), "{compared:?}");
    let branches: Vec<&str> = compared.iter().filter_map(|d| d.rsplit(": ").next()).collect();
    let expected = ["true", "true", "false", "false", "true", "false", "true", "true", "true"];
    assert_eq!(branches[..expected.len()], expected, "{branches:?}");
    assert_eq!(of("define", "\\tleapy").first().map(String::as_str), Some("macro:->not "));
    assert!(
        rows.iter().filter(|r| r["step"] == "open-group").all(|r| r["name"] == "{"),
        "a group's step names its brace"
    );
}

/// Dev mode (`trace --state`): each step carries the abstract state it ran
/// in. An undecided `\ifnum` shows its choice, the conditional stack, two
/// live paths and an interval; CSV holds the state as one JSON cell, and a
/// run without `--state` carries none.
#[test]
fn a_dev_mode_trace_carries_each_steps_state() {
    let dir = crate::support::tmp_root().join(format!("satex-trace-state-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let main = "\\count1=\\time\n\\ifnum\\count1>600 \\def\\x{a}\\else\\def\\x{b}\\fi\n\\x\n";
    std::fs::write(dir.join("main.tex"), main).unwrap();
    let run = |format: &str, state: bool| {
        let out = crate::support::satex()
            .args(["--no-config", "--no-classes", "--no-packages", "--set", "clock=unknown", "trace", "-f"])
            .arg(dir.join("main.tex"))
            .args(state.then_some("--state"))
            .args(["--format", format])
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    };
    let rows: Vec<serde_json::Value> = serde_json::from_str(&run("json", true)).unwrap();
    let states: Vec<&serde_json::Value> = rows.iter().map(|r| &r["state"]).collect();
    assert!(states.iter().all(|s| s.is_object()), "{rows:?}");
    let line = main.lines().position(|l| l.starts_with("\\ifnum")).unwrap() + 1;
    let at_if = format!("main.tex:{line}:1");
    assert!(states.iter().any(|s| s["choices"][0]["by"] == "\\ifnum" && s["choices"][0]["at"] == at_if.as_str()));
    assert!(states.iter().any(|s| s["conditionals"][0]["at"] == at_if.as_str()));
    assert!(states.iter().any(|s| s["paths"]["live"].as_u64() > Some(1)), "no step saw both arms");
    let defined = rows.iter().find(|r| r["step"] == "define" && r["name"] == "\\x").unwrap();
    assert_eq!(defined["state"]["bindings"][0]["certain"], false, "an arm's definition is not certain");
    let interval = |s: &&serde_json::Value| {
        s["bindings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["value"]["type"] == "number" && b["value"]["interval"].is_array())
    };
    assert!(states.iter().any(interval), "\\time gives an interval");
    let csv = run("csv", true);
    let header = csv.lines().next().unwrap();
    assert!(header.ends_with(",state"), "{header}");
    assert!(csv.contains("\"{\"\"bindings\"\""), "{csv}");
    let plain: Vec<serde_json::Value> = serde_json::from_str(&run("json", false)).unwrap();
    assert!(plain.iter().all(|r| r.get("state").is_none()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file step names the package or file, never a control sequence: `open-file` of article.cls read
/// `\article` and the close of a file without a package read `\`. Pins a backslash put before a
/// package name and an empty name for the closing of a data file.
#[test]
fn a_file_step_names_the_file_without_a_backslash() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
    let cfg = satex::project::config::Config { trace: true, ..crate::support::config() };
    let analysis = satex::analysis::machine::Machine::analyze(source, None, &cfg);
    let rows = satex::queries::query::run(
        &analysis,
        satex::queries::query::Query::Trace,
        &satex::queries::query::Filter::Always,
    );
    let files: Vec<&str> = rows
        .iter()
        .filter(|r| r["step"] == "open-file" || r["step"] == "close-file")
        .filter_map(|r| r["name"].as_str())
        .collect();
    assert!(files.contains(&"article"), "{files:?}");
    assert!(files.iter().all(|n| !n.is_empty() && !n.starts_with('\\')), "{files:?}");
}

/// Intuition: who steps through a loop wants the counter's value. A register named by its number is in
/// no name's binding, so the state said nothing of `\\count1`.
#[test]
fn the_state_tells_a_numbered_registers_value() {
    let file = crate::support::tmp_root().join(format!("satex-numbered-{}.tex", std::process::id()));
    std::fs::write(&file, "\\count1=3 \\advance\\count1 by-1 \\ifnum\\count1>0 a\\fi \\bye\n").unwrap();
    let out = crate::support::satex()
        .args(["trace", "--state", "--format", "json", "--profile", "plain", "-f"])
        .arg(&file)
        .output()
        .expect("satex runs");
    let steps: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("json");
    let held = |name: &str| {
        let step = steps.iter().find(|r| r["name"] == name).unwrap_or_else(|| panic!("{name}"));
        let all = step["state"]["bindings"].as_array().unwrap();
        all.iter().find(|b| b["name"] == "\\count1").map(|b| b["value"]["exact"].clone())
    };
    assert_eq!(held("\\advance"), Some("3".into()));
    assert_eq!(held("\\ifnum"), Some("2".into()));
    let _ = std::fs::remove_file(&file);
}

/// Intuition: a widening loop head says what it held, what the pass brought and what it holds now, so
/// a reader sees which bound stayed. A counter the loop only advances keeps its lower end and loses the
/// upper one, to 2147483647. Pins `count10 0..2 ∇ 1..3 = 0..2147483647`.
#[test]
fn a_loop_head_widening_is_traced_with_the_bound_it_keeps() {
    let dir = crate::support::tmp_root().join(format!("satex-trace-widen-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let body = "\\def\\try{\\ifnum\\pdfuniformdeviate 2>0 \\advance\\hits1 \\expandafter\\try\\fi}\n\\try\n\\end\n";
    std::fs::write(dir.join("main.tex"), format!("\\countdef\\hits=10 \\hits=0\n{body}")).unwrap();
    let output = trace(&dir, &[]);
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    let widen = rows.iter().find(|r| r["step"] == "widen").and_then(|r| r["detail"].as_str()).expect("a widen event");
    let (held, now) = widen.strip_prefix("count10 ").and_then(|w| w.split_once(" ∇ ")).expect("held ∇ pass");
    let now = now.split_once(" = ").expect("= now").1;
    let lo = held.split("..").next().unwrap();
    assert_eq!(now, format!("{lo}..2147483647"), "{widen}");
}
