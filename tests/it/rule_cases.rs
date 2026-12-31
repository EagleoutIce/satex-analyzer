use satex::analysis::machine::Machine;
use satex::project::config::{Config, Load};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const MARK: &str = "⟦!⟧";
const LEAST: usize = 25;

struct Case {
    rule: String,
    id: String,
    fires: bool,
    sets: Vec<(String, String)>,
    files: Vec<(String, String)>,
}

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

fn folder() -> PathBuf {
    std::env::var_os("SATEX_RULE_CASES")
        .map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/rules"), PathBuf::from)
}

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

fn rules_speak_where_marked(k: usize) {
    if !crate::support::installed() || none_yet() {
        return;
    }
    let rows: Vec<Case> = crate::part(crate::support::some(all(), "rule case"), k).collect();
    crate::support::table(&rows, |case| &case.id, wrong);
}
parts!(each_rule_speaks_where_its_cases_say => rules_speak_where_marked);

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

fn new_rules_speak_where_marked(k: usize) {
    if !crate::support::installed() {
        return;
    }
    let cases = of(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/it/rules"));
    let rows: Vec<Case> = crate::part(crate::support::some(cases, "new rule case"), k).collect();
    crate::support::table(&rows, |case| &case.id, wrong);
}
parts!(each_new_rule_speaks_where_its_cases_say => new_rules_speak_where_marked);

/// `text` with a record's edits made, whose columns count characters from 1.
fn edited(text: &str, edits: &[serde_json::Value]) -> String {
    let offset = |at: &serde_json::Value| {
        let (line, col) = (at["line"].as_u64().unwrap_or(1) as usize, at["col"].as_u64().unwrap_or(1) as usize);
        let before: usize = text.split_inclusive('\n').take(line - 1).map(str::len).sum();
        let rest = &text[before..];
        before + rest.char_indices().nth(col - 1).map_or(rest.len(), |(byte, _)| byte)
    };
    let mut spans: Vec<_> =
        edits.iter().map(|e| (offset(&e["start"]), offset(&e["end"]), e["replacement"].as_str())).collect();
    spans.sort_unstable_by_key(|s| std::cmp::Reverse(s.0));
    let mut out = text.to_string();
    spans.into_iter().for_each(|(from, to, new)| out.replace_range(from..to, new.unwrap_or_default()));
    out
}

/// The typeset text without quotes, dots, dashes and spaces: what no safe fix may change, whatever its rule.
fn words(analysis: &satex::analysis::machine::Analysis) -> String {
    let mut text = String::new();
    satex::queries::query::typeset_each(analysis, &mut |row| {
        text.extend(row.get("detail").and_then(|d| d.as_str()));
    });
    text.retain(|c| !c.is_whitespace() && !"·\"'`´‘’“”„‚.…-–—~".contains(c));
    text
}

fn changes_words(case: &Case) -> Option<String> {
    let name: String = case.id.split(':').next()?.replace(' ', "-");
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("fix-words").join(name));
    let (files, _) = unmarked(case);
    files.iter().for_each(|(file, text)| {
        std::fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
        std::fs::write(dir.join(file), text).unwrap();
    });
    let cfg = Config { load: Load { classes: true, packages: true, ..Default::default() }, ..crate::support::config() };
    let main = dir.join("main.tex");
    let analyze = |text: &str| Machine::analyze(text, Some(&main), &cfg);
    let before = analyze(&files[0].1);
    let mut wrong = Vec::new();
    for found in satex::linter::lint(&before) {
        let safe = found.get("applicability").is_some_and(|a| a == "safe");
        let Some(edits) = found.get("edits").and_then(|e| e.as_array()).filter(|_| safe) else { continue };
        // the main file alone is rewritten in memory
        if !edits.iter().all(|e| e["path"].as_str().is_some_and(|p| p.ends_with("main.tex"))) {
            continue;
        }
        let after = analyze(&edited(&files[0].1, edits));
        if words(&before) != words(&after) {
            wrong.push(format!("{}: {:?} became {:?}", found["code"], words(&before), words(&after)));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    (!wrong.is_empty()).then(|| wrong.join("; "))
}

/// Every rule that offers a safe fix, on every example of the rules' cases and the fixtures, as written and with
/// hyperref, so a reference has a name to get.
fn safe_fixes_keep_the_words(k: usize) {
    if !crate::support::installed() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut rows: Vec<Case> = of(&root.join("it/rules")).into_iter().filter(|c| c.fires).collect();
    let mut fixtures: Vec<PathBuf> =
        std::fs::read_dir(root.join("fixtures")).expect("fixtures").flatten().map(|e| e.path()).collect();
    fixtures.retain(|p| p.extension().is_some_and(|e| e == "tex"));
    fixtures.sort();
    rows.extend(fixtures.iter().filter_map(|path| {
        let text = std::fs::read_to_string(path).ok().filter(|t| t.contains("\\begin{document}"))?;
        let id = path.file_name()?.to_string_lossy().into_owned();
        Some(Case { rule: String::new(), id, fires: true, sets: Vec::new(), files: vec![("main.tex".into(), text)] })
    }));
    let referring: Vec<Case> = (rows.iter().filter(|c| c.files[0].1.contains("\\ref{")))
        .map(|c| {
            let mut files = c.files.clone();
            files[0].1 = files[0].1.replacen("\\begin{document}", "\\usepackage{hyperref}\n\\begin{document}", 1);
            let id = format!("{} hyperref: ", c.id.split(':').next().unwrap_or_default());
            Case { rule: c.rule.clone(), id, fires: true, sets: Vec::new(), files }
        })
        .collect();
    rows.extend(referring);
    let rows: Vec<Case> = crate::part(rows, k).collect();
    crate::support::table(&rows, |case| &case.id, changes_words);
}
parts!(no_safe_fix_changes_a_word => safe_fixes_keep_the_words);
