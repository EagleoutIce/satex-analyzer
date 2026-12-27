//! Every lint rule against 50 and more small documents (`tests/rules/RULE.txt`): where it must report, at the place
//! marked `⟦!⟧`, and where it must stay quiet. Each case is one document, so no case hides another's finding.

use satex::analysis::machine::Machine;
use satex::project::config::{Config, Load};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Where a finding starts.
const MARK: &str = "⟦!⟧";
/// Cases of each kind a rule needs at least: fewer leave a kind of place untried.
const LEAST: usize = 25;

struct Case {
    rule: String,
    /// The rule, the case's number in its file, and what is special in it.
    id: String,
    fires: bool,
    sets: Vec<(String, String)>,
    /// The main document first, as `main.tex`.
    files: Vec<(String, String)>,
}

/// `text` as a whole document: a class and a body are put around what has none.
fn whole(text: &str) -> String {
    if text.contains("\\documentclass") || text.contains("\\bye") {
        return text.into();
    }
    match text.contains("\\begin{document}") {
        true => format!("\\documentclass{{article}}\n{text}"),
        false => format!("\\documentclass{{article}}\n\\begin{{document}}\n{}\n\\end{{document}}\n", text.trim_end()),
    }
}

/// The cases of one file: `### fire|quiet KEY=VALUE… : WHY`, the document, then `--- NAME` before each further file.
fn cases(rule: &str, text: &str) -> Vec<Case> {
    let mut out: Vec<Case> = Vec::new();
    for line in text.lines() {
        if let Some(head) = line.strip_prefix("### ") {
            let (kind, why) = head.split_once(" : ").unwrap_or_else(|| panic!("{rule}: no ` : ` in `{line}`"));
            let mut words = kind.split_whitespace();
            let fires = match words.next() {
                Some("fire") => true,
                Some("quiet") => false,
                _ => panic!("{rule}: neither fire nor quiet: `{line}`"),
            };
            let set = |w: &str| w.split_once('=').map(|(k, v)| (k.to_string(), v.to_string()));
            let sets = words.map(|w| set(w).unwrap_or_else(|| panic!("{rule}: `{w}` is no KEY=VALUE"))).collect();
            let id = format!("{rule} {}: {why}", out.len() + 1);
            out.push(Case { rule: rule.into(), id, fires, sets, files: vec![("main.tex".into(), String::new())] });
        } else if let Some(case) = out.last_mut() {
            match line.strip_prefix("--- ") {
                Some(name) => case.files.push((name.trim().into(), String::new())),
                None => *case.files.last_mut().map(|(_, text)| text).unwrap() += &format!("{line}\n"),
            }
        }
    }
    out.iter_mut().for_each(|case| case.files[0].1 = whole(&case.files[0].1));
    out
}

/// The files of `case` without their marks, and each mark's file, line and column.
fn unmarked(case: &Case) -> (Vec<(&str, String)>, BTreeSet<(String, u64, u64)>) {
    let mut places = BTreeSet::new();
    let mut files = Vec::new();
    for (name, text) in &case.files {
        for (n, line) in text.lines().enumerate() {
            let mut before = 0;
            for part in line.split(MARK).collect::<Vec<_>>().split_last().map_or(&[][..], |(_, marked)| marked) {
                before += part.chars().count();
                places.insert((name.clone(), n as u64 + 1, before as u64 + 1));
            }
        }
        files.push((name.as_str(), text.replace(MARK, "")));
    }
    (files, places)
}

/// What is wrong with satex's answer to `case`, if anything.
fn wrong(case: &Case) -> Option<String> {
    let name: String = case.id.split(':').next()?.replace(' ', "-");
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("rule-cases").join(name));
    let (files, places) = unmarked(case);
    for (file, text) in &files {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent()?).ok()?;
        std::fs::write(path, text).ok()?;
    }
    let mut cfg =
        Config { load: Load { classes: true, packages: true, ..Default::default() }, ..crate::support::config() };
    // a rule that is off unless asked for is asked for
    let number = satex::linter::all().find(|r| case.rule == r.code).map_or("", |r| r.number());
    cfg.lint_off.retain(|off| *off != case.rule && *off != number);
    for (key, value) in &case.sets {
        if let Err(why) = cfg.set(key, value) {
            return Some(format!("{key}={value}: {why}"));
        }
    }
    let analysis = Machine::analyze(&files[0].1, Some(&dir.join("main.tex")), &cfg);
    let found: BTreeSet<_> = (satex::linter::lint(&analysis).iter())
        .filter(|r| r["code"] == *case.rule && r["origin"] != "library")
        .map(|r| {
            let file = Path::new(r["path"].as_str().unwrap_or_default());
            let file = file.strip_prefix(&dir).unwrap_or(file).display().to_string();
            (file, r["line"].as_u64().unwrap_or(0), r["col"].as_u64().unwrap_or(0))
        })
        .collect();
    let _ = std::fs::remove_dir_all(&dir);
    if case.fires && places.is_empty() {
        return Some("a case that fires marks no place".into());
    }
    (found != places).then(|| format!("expected at {places:?}, found at {found:?}"))
}

/// `tests/rules`, or the folder `SATEX_RULE_CASES` names: cases not accepted yet.
fn folder() -> PathBuf {
    std::env::var_os("SATEX_RULE_CASES")
        .map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/rules"), PathBuf::from)
}

/// No case is accepted yet, so there is no `tests/rules` and nothing to check.
fn none_yet() -> bool {
    std::env::var_os("SATEX_RULE_CASES").is_none() && !folder().exists()
}

fn all() -> Vec<Case> {
    of(&folder())
}

fn of(folder: &Path) -> Vec<Case> {
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(folder).expect("the rules' cases").flatten().map(|e| e.path()).collect();
    files.sort();
    let read = |path: &PathBuf| {
        let rule = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        cases(&rule, &std::fs::read_to_string(path).expect("a rule's cases"))
    };
    files.iter().filter(|p| p.extension().is_some_and(|e| e == "txt")).flat_map(read).collect()
}

/// A rule is right when it speaks at the mistake and is quiet at what only looks like it.
/// Pinned: for each rule, the places it must report and the look-alikes it must not.
fn rules_speak_where_marked(k: usize) {
    if !crate::support::installed() || none_yet() {
        return;
    }
    let rows: Vec<Case> = crate::part(crate::support::some(all(), "rule case"), k).collect();
    crate::support::table(&rows, |case| &case.id, wrong);
}
parts!(each_rule_speaks_where_its_cases_say => rules_speak_where_marked);

/// A rule without cases is a rule nobody checks.
/// Pinned: each rule has at least [`LEAST`] cases that report and as many that do not, and no two are the same.
#[test]
fn each_rule_has_its_cases() {
    if none_yet() {
        return;
    }
    let all = all();
    let mut lacking = Vec::new();
    for rule in satex::linter::all().map(|r| r.code) {
        let of: Vec<&Case> = all.iter().filter(|c| c.rule == rule).collect();
        let fires = of.iter().filter(|c| c.fires).count();
        let texts: BTreeSet<_> = of.iter().map(|c| (&c.files, &c.sets)).collect();
        if fires < LEAST || of.len() - fires < LEAST || texts.len() < of.len() {
            lacking.push(format!(
                "{rule}: {fires} report, {} quiet, {} the same",
                of.len() - fires,
                of.len() - texts.len()
            ));
        }
    }
    assert!(lacking.is_empty(), "{} rules lack cases:\n{}", lacking.len(), lacking.join("\n"));
}

/// As [`rules_speak_where_marked`], for the rules whose cases are accepted before the others' are.
/// Pinned: `hand-set-ordinal`, `comment-eats-space`, `footnote-before-punctuation` and `count-mismatch`.
fn new_rules_speak_where_marked(k: usize) {
    if !crate::support::installed() {
        return;
    }
    let cases = of(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/it/rules"));
    let rows: Vec<Case> = crate::part(crate::support::some(cases, "new rule case"), k).collect();
    crate::support::table(&rows, |case| &case.id, wrong);
}
parts!(each_new_rule_speaks_where_its_cases_say => new_rules_speak_where_marked);
