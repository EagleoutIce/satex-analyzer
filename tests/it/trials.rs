//! The trial documents a rule runs to learn which package gives a missing command: how many, and that running them
//! together tells what running each alone tells.

use crate::support::{installed, own_cache, scratch_dir, tmp_root};

/// What a lint of `body` says of its missing commands, sorted, and what it notes at `-v`.
fn lint(dir: &std::path::Path, cache: &std::path::Path, body: &str, threads: usize) -> (Vec<String>, String) {
    let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\\end{{document}}\n");
    std::fs::write(dir.join("main.tex"), source).unwrap();
    let out = crate::support::satex()
        .args(["lint", "-f", "main.tex", "--format", "json", "-v", "--filter", "code=undefined-control-sequence"])
        .args(["--set", &format!("limits.threads={threads}"), "--set", "cache.document=false"])
        .env("SATEX_CACHE", cache)
        .current_dir(dir)
        .output()
        .unwrap();
    let found: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("a list of findings");
    let said = |r: &serde_json::Value| format!("{} {} {}", r["message"], r["fix"], r["help"]);
    let mut said: Vec<String> = found.iter().map(said).collect();
    said.sort();
    (said, String::from_utf8_lossy(&out.stderr).into_owned())
}

/// Intuition: which package to load for a missing command is asked of trial documents. All a lint needs are known
/// before it writes: they run package by package, a package loaded once for all its questions, packages side by side.
/// The findings are those of a document per command, whatever the order and the threads. Bug pinned: each command cost
/// a whole document per package it might come from, one after the other, and a call with an option one more.
#[test]
fn missing_commands_are_asked_of_each_package_once() {
    if !installed() {
        return;
    }
    let lines = [
        "\\includegraphics[width=1cm]{a}\n",
        "\\toprule\n",
        "\\textcolor{red}{x}\n",
        "\\rotatebox[origin=c]{90}{x}\n",
        "\\url{a}\n",
        "\\multirow{2}{*}{a}\n",
    ];
    let dir = scratch_dir(tmp_root().join("trials"));
    let cache = own_cache(dir.join("cache"));
    let (together, notes) = lint(&dir, &cache, &lines.concat(), 3);
    assert_eq!(together.len(), lines.len(), "{together:?}");
    // the document's own runs, and one load of each package tried
    let runs = notes.lines().filter(|l| l.ends_with("reading <input>")).count();
    let made = notes.lines().find(|l| l.contains("trials of packages made ahead")).expect("a note").to_string();
    let numbers: Vec<usize> = made.split_whitespace().filter_map(|w| w.parse().ok()).collect();
    let [trials, loads] = numbers[..] else { panic!("{made}") };
    assert_eq!(runs, loads, "no trial is left to the rule: {made}");
    assert!(trials > loads, "calls with an option share their package's load: {made}");
    for (order, threads) in [([5, 4, 3, 2, 1, 0], 1), ([2, 0, 4, 1, 5, 3], 1), ([3, 5, 0, 2, 4, 1], 4)] {
        let body: String = order.iter().map(|&i| lines[i]).collect();
        assert_eq!(lint(&dir, &cache, &body, threads).0, together, "in the order {order:?} on {threads} threads");
    }
    let mut alone: Vec<String> = lines.iter().flat_map(|line| lint(&dir, &cache, line, 1).0).collect();
    alone.sort();
    assert_eq!(alone, together);
    let _ = std::fs::remove_dir_all(&dir);
}
