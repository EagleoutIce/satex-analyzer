//! `tests/reports.yaml`: every fault a user reported, with the tests that act as the user did.
//!
//! Completing `\usepackage` without its braces was reported four times. Each report got a test for the one command it
//! named, or none, and the red ones sat in a known-red list. Here an entry without a test, with a test that is gone,
//! or with one a known-red list excuses is a failure, so a reported fault can only be fixed.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Report {
    id: String,
    /// The first and the last day it was reported.
    seen: [String; 2],
    times: u32,
    /// What must hold, in one sentence.
    must: String,
    /// Scenarios of `doc/site/e2e`.
    #[serde(default)]
    e2e: Vec<String>,
    /// Tests of this binary.
    #[serde(default)]
    it: Vec<String>,
}

fn read(path: impl AsRef<Path>) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn reports() -> Vec<Report> {
    let reports: Vec<Report> = serde_yaml_ng::from_str(&read("tests/reports.yaml")).unwrap();
    crate::support::some(reports, "report in tests/reports.yaml")
}

/// The names in `doc/site/e2e/scenarios`, as patterns: a name built in a loop has a `${…}` that stands for anything.
/// `run.mjs` holds the reported names against the real list.
fn scenarios() -> regex::RegexSet {
    let name = regex::Regex::new(r#"\bname: *(?:'([^']+)'|"([^"]+)"|`([^`]+)`)"#).unwrap();
    let hole = regex::Regex::new(r"\\\$\\\{.*?\\\}").unwrap();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("doc/site/e2e/scenarios");
    let mut patterns = BTreeSet::new();
    for file in std::fs::read_dir(dir).unwrap() {
        let source = read(file.unwrap().path());
        for c in name.captures_iter(&source) {
            let written = c.iter().skip(1).flatten().next().unwrap().as_str();
            patterns.insert(format!("^{}$", hole.replace_all(&regex::escape(written), ".+")));
        }
    }
    regex::RegexSet::new(patterns).unwrap()
}

/// The tests of this binary, as libtest lists them.
fn tests() -> BTreeSet<String> {
    let out = Command::new(std::env::current_exe().unwrap()).arg("--list").output().unwrap();
    let list = String::from_utf8(out.stdout).unwrap();
    list.lines().filter_map(|l| l.strip_suffix(": test").map(str::to_string)).collect()
}

/// Every name a known-red list excuses, on any TeX Live.
fn excused() -> BTreeSet<String> {
    let ledger: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(&read("doc/site/e2e/known-red.json")).unwrap();
    let mut names: BTreeSet<String> = ledger.into_iter().map(|(name, _)| name).collect();
    for file in std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")).unwrap() {
        let path = file.unwrap().path();
        if path.file_name().unwrap().to_string_lossy().starts_with("known-red") {
            names.extend(read(path).lines().filter(|l| !l.starts_with('#') && !l.is_empty()).map(str::to_string));
        }
    }
    names
}

/// Fails with one line per fault.
fn none(faults: Vec<String>, what: &str) {
    assert!(faults.is_empty(), "tests/reports.yaml, {what}:\n  {}", faults.join("\n  "));
}

#[test]
fn every_reported_fault_has_a_test_that_exists() {
    let (scenarios, tests) = (scenarios(), tests());
    let (mut faults, mut ids) = (Vec::new(), BTreeSet::new());
    for r in reports() {
        let id = &r.id;
        if !ids.insert(id.clone()) {
            faults.push(format!("{id}: two entries, one with the count of both is meant"));
        }
        if r.times == 0 || r.seen[0] > r.seen[1] || r.must.is_empty() {
            faults.push(format!("{id}: say how often, from when to when, and what must hold"));
        }
        if r.e2e.is_empty() && r.it.is_empty() {
            faults.push(format!("{id}: no test ({})", r.must));
        }
        faults.extend(r.e2e.iter().filter(|n| !scenarios.is_match(n)).map(|n| format!("{id}: no scenario {n}")));
        faults.extend(r.it.iter().filter(|n| !tests.contains(*n)).map(|n| format!("{id}: no test {n}")));
    }
    none(faults, "a fault without its test comes back unseen");
}

/// What this names is what a release waits for: fix it, no entry leaves the list for being red.
#[test]
fn no_reported_fault_is_a_known_red() {
    let excused = excused();
    let faults = reports()
        .iter()
        .flat_map(|r| r.e2e.iter().chain(&r.it).map(move |n| (&r.id, n)))
        .filter(|(_, n)| excused.contains(*n))
        .map(|(id, n)| format!("{id}: {n}"))
        .collect();
    none(faults, "a reported fault is fixed, never excused");
}

/// `scripts/release.sh` stops on a tree without a green browser run, whatever else is ready, and passes that point
/// once the tree has its stamp. A later commit needs its own; a rewritten changelog does not.
#[cfg(unix)]
#[test]
fn a_release_needs_the_green_run_of_its_tree() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("release-stamp");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    for script in ["release.sh", "e2e-stamp.sh"] {
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts").join(script),
            dir.join("scripts").join(script),
        )
        .unwrap();
    }
    std::fs::write(dir.join("CHANGELOG.md"), "## Unreleased\n").unwrap();
    std::fs::write(dir.join("code"), "1\n").unwrap();
    // The hooks and signing of the machine's own git are not this repository's.
    let run = |program: &str, args: &[&str]| {
        let out = Command::new(program)
            .args(args)
            .current_dir(&dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env_remove("GIT_DIR")
            .output()
            .unwrap();
        (out.status.success(), String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned())
    };
    let commit = || {
        assert!(run("git", &["add", "-A"]).0);
        let (done, said) =
            run("git", &["-c", "user.name=t", "-c", "user.email=t@example.org", "commit", "-q", "-m", "test: x"]);
        assert!(done, "{said}");
    };
    let stopped = || {
        let (done, said) = run("sh", &["scripts/release.sh", "patch", "T"]);
        assert!(!done, "this repository has nothing to release: {said}");
        said.contains("no green e2e run")
    };
    assert!(run("git", &["init", "-q"]).0);
    commit();
    assert!(stopped(), "released without a browser run");
    let (_, tree) = run("sh", &["scripts/e2e-stamp.sh", "tree"]);
    assert!(run("sh", &["scripts/e2e-stamp.sh", "write", tree.trim(), "code"]).0);
    assert!(!stopped(), "the stamped tree is refused");
    std::fs::write(dir.join("CHANGELOG.md"), "## Unreleased\n\ntext\n").unwrap();
    commit();
    assert!(!stopped(), "a changelog edit asks for a second run");
    std::fs::write(dir.join("code"), "2\n").unwrap();
    commit();
    assert!(stopped(), "changed code passes on the last tree's run");
}
