//! A project with several roots, files no root reads, and files git ignores.

use std::path::{Path, PathBuf};

use satex::plugins::discovery;

/// Two roots sharing `shared.tex`; `orphan.tex` and `stray.bib` no root
/// reads; `ignored.tex` and `build/` are ignored.
fn project(tag: &str) -> PathBuf {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("roots-{tag}")));
    let root = |more: &str| {
        format!("\\documentclass{{article}}\n\\begin{{document}}\n\\input{{shared}}\n{more}\\end{{document}}\n")
    };
    let files = [
        ("a.tex", root("\\bibliography{refs,more}\n")),
        ("b.tex", root("")),
        ("shared.tex", "Shared text.\n".into()),
        ("refs.bib", "".into()),
        ("more.bib", "".into()),
        ("orphan.tex", "Nobody reads me.\n".into()),
        ("stray.bib", "".into()),
        ("ignored.tex", root("")),
        ("build/out.tex", "Built.\n".into()),
        (".gitignore", "ignored.tex\nbuild/\n".into()),
    ];
    for (name, text) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    dir
}

fn names(paths: &[PathBuf], dir: &Path) -> Vec<String> {
    paths.iter().map(|p| p.strip_prefix(dir).unwrap_or(p).display().to_string()).collect()
}

#[test]
fn each_root_stands_alone_and_unread_files_apart() {
    let dir = project("discovery");
    let found = discovery::scan(&dir);
    assert_eq!(names(&found.roots(), &dir), ["a.tex", "b.tex"]);
    let mut shared = names(&found.candidate_roots(&dir.join("shared.tex")), &dir);
    shared.sort();
    assert_eq!(shared, ["a.tex", "b.tex"], "the shared file belongs to both roots");
    assert_eq!(names(&found.unreachable(), &dir), ["orphan.tex", "stray.bib"]);
    let rows = found.rows();
    let all: Vec<String> = rows.iter().flat_map(|(_, paths)| names(paths, &dir)).collect();
    assert!(!all.iter().any(|n| n.contains("ignored") || n.starts_with("build")), "{all:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn query_project_lists_the_unreachable_files() {
    let dir = project("query");
    let out = crate::support::satex()
        .args(["query", "project", "-f", "a.tex", "--format", "json", "--set", "limits.seconds=0"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stderr)));
    let row =
        |kind: &str| rows.iter().find(|r| r["kind"] == kind).and_then(|r| r["detail"].as_str()).unwrap_or_default();
    assert!(row("unreachable").contains("orphan.tex") && row("unreachable").contains("stray.bib"), "{rows:?}");
    assert!(!row("unreachable").contains("shared") && !row("documents").contains("ignored"), "{rows:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A CI job lints the whole project with one call and a line-per-finding format: each root's lines follow
/// the other's and stay one valid output. Only text ran every root. `compact`, `github` and `texlog` gave
/// "are each a root: name one with -f", so a project with two documents had no annotations at all.
#[test]
fn line_formats_lint_every_root() {
    let dir = project("line-formats");
    for root in ["a.tex", "b.tex"] {
        std::fs::write(dir.join(root), "\\documentclass{article}\n\\begin{document}\n\\nowhere\n\\end{document}\n")
            .unwrap();
    }
    for format in ["compact", "github", "texlog"] {
        let out = crate::support::satex()
            .args(["--no-config", "--color", "never", "lint", "--format", format])
            .current_dir(&dir)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        // a TeX log names the file on a line of its own
        let found =
            |root: &str| said.split(root).skip(1).any(|rest| rest.lines().take(2).any(|l| l.contains("undefined")));
        assert!(found("a.tex") && found("b.tex"), "{format}: a root has no finding in {said}");
    }
    // one JSON document per run stays the rule
    let json =
        crate::support::satex().args(["--no-config", "lint", "--format", "json"]).current_dir(&dir).output().unwrap();
    assert!(!json.status.success() && String::from_utf8_lossy(&json.stderr).contains("name one with -f"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Intuition: the documents of a folder are found under the settings the run itself gets. Pins:
/// without `-f`, the search read the folder's `satex.yaml` whatever the command line said, so
/// `--no-config` still warned about that file, and `--set project.root=…` named no root.
#[test]
fn the_search_for_roots_reads_the_command_lines_settings() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("flags");
    std::fs::write(dir.join("satex.yaml"), "project: {ignore_other_configs: true}\nno_such_setting: 1\n").unwrap();
    let run = |flags: &[&str]| {
        let out = crate::support::satex()
            .args(flags)
            .args(["query", "files", "--format", "json", "--set", "limits.seconds=0"])
            .current_dir(&dir)
            .stdin(std::process::Stdio::null())
            .output()
            .expect("satex runs");
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let (ok, said) = run(&["--no-config"]);
    assert!(!said.contains("no_such_setting"), "--no-config reads no satex.yaml: {said}");
    assert!(!ok && said.contains("each a root"), "two roots, one JSON document: {said}");
    let (ok, said) = run(&["--no-config", "--set", "project.root=b.tex"]);
    assert!(ok, "the root the command line names is the one: {said}");
}
