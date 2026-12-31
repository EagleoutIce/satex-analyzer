//! The same document gives the same findings however it is handed over.

use std::io::Write as _;
use std::path::Path;
use std::process::Stdio;

const DOCUMENT: &str = "\\documentclass{article}\n\\begin{document}\n% a comment\n\\section{A}\\label{a}\\label{a}\nSee \\ref{nix} \"here\" and $$x$$.\n\\end{document}\n";

/// The findings, without what names the way the document came in.
fn findings(dir: &Path, args: &[&str], piped: Option<&str>) -> Vec<String> {
    let mut run = crate::support::satex();
    run.args(["lint", "--no-config", "--format", "json"]).args(args).current_dir(dir);
    run.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = run.spawn().unwrap();
    child.stdin.take().unwrap().write_all(piped.unwrap_or_default().as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    let json = String::from_utf8_lossy(&out.stdout);
    let records: Vec<serde_json::Value> = serde_json::from_str(&json)
        .unwrap_or_else(|e| panic!("{args:?}: {e}: {}", String::from_utf8_lossy(&out.stderr)));
    let root = if dir.ends_with("other") { dir.parent().unwrap() } else { dir };
    let absolute = format!("{}/", root.display());
    let mut found: Vec<String> = records
        .into_iter()
        .map(|mut record| {
            let map = record.as_object_mut().unwrap();
            ["file", "path"].iter().for_each(|k| _ = map.remove(*k));
            let mut text = record.to_string().replace(&absolute, "");
            for name in ["<input>", "my ümlaut 100%.tex", "main.tex"] {
                text = text.replace(name, "F");
            }
            text
        })
        .collect();
    found.sort();
    found
}

#[test]
fn every_way_to_hand_a_document_over_finds_the_same() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("delivery"));
    std::fs::create_dir_all(dir.join("other")).unwrap();
    let file = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    file("main.tex", DOCUMENT);
    let base = findings(&dir, &["-f", "main.tex"], None);
    assert!(base.iter().any(|f| f.contains("\"edits\"")), "{base:?}");
    let same = |way: &str, found: Vec<String>| assert_eq!(found, base, "{way}");
    same("stdin", findings(&dir, &["-f", "-"], Some(DOCUMENT)));
    let absolute = dir.join("main.tex").display().to_string();
    same("absolute path", findings(&dir.join("other"), &["-f", &absolute], None));
    file("my ümlaut 100%.tex", DOCUMENT);
    same("name", findings(&dir, &["-f", "my ümlaut 100%.tex"], None));
    for (way, text) in [("CRLF", DOCUMENT.replace('\n', "\r\n")), ("CR", DOCUMENT.replace('\n', "\r"))] {
        file("main.tex", &text);
        same(way, findings(&dir, &["-f", "main.tex"], None));
    }
    // TeX ignores a NUL
    file("main.tex", &format!("{DOCUMENT}\0\0\n"));
    same("NUL after the end", findings(&dir, &["-f", "main.tex"], None));
}

#[test]
fn what_cannot_be_taken_is_said() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("delivery-refused"));
    let utf16: Vec<u8> = std::iter::once(0xfeff).chain(DOCUMENT.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    std::fs::write(dir.join("u.tex"), utf16).unwrap();
    std::fs::write(dir.join("a.tex"), DOCUMENT).unwrap();
    for (args, said) in [
        (&["lint", "-f", "u.tex"][..], "save it as UTF-8"),
        (&["query", "definitions", "--installed", "-f", "a.tex"], "`--installed` is for clones"),
        (&["query", "definitions", "--depth", "3", "-f", "a.tex"], "`--depth` is for summary"),
        (&["query", "definitions", "--at", "3:1", "-f", "a.tex"], "`--at` is for explain"),
        (&["lint", "--set", "lints.low-contrast-color.ratio=-1", "-f", "a.tex"], "below 0"),
        (&["lint", "--set", "profiles.package.at_letter=banana", "-f", "a.tex"], "profiles.package"),
    ] {
        let mut run = crate::support::satex();
        let out = run.args(args).arg("--no-config").current_dir(&dir).stdin(Stdio::null()).output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.code() == Some(1) && err.contains(said), "{args:?}: {err}");
    }
    let mut run = crate::support::satex();
    let out =
        run.args(["lint", "--no-config", "--threads", "99999", "-f", "a.tex"]).current_dir(&dir).output().unwrap();
    assert_eq!(out.status.code(), Some(0));
}
