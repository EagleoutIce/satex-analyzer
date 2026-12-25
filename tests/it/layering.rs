//! Layering: a module may use only modules of its own layer or below. Existing
//! violations are listed: a new one fails, a fixed one must leave the list.

use std::collections::BTreeSet;
use std::path::Path;

/// Layer of a top-level module, lowest first. `lsp/plugins` counts as `lsp`.
const LAYERS: &[&[&str]] = &[
    &["fixed", "text", "util"],
    &["engine"],
    &["analysis"],
    &["caches", "project", "plugins", "tlver"],
    &["knowledge"],
    &["linter", "queries"],
    &["lsp"],
    &["cli", "oracle", "bin", "main", "lib"],
];

/// (file, module it uses upward), as of the introduction of this test.
const KNOWN: &str = include_str!("layering.txt");

fn layer(module: &str) -> Option<usize> {
    LAYERS.iter().position(|names| names.contains(&module))
}

/// The modules named by `crate::` in `text`: `crate::m::x`, and each item of a group
/// `crate::{m, n::{x, y}}`, also one written over several lines.
fn used(text: &str) -> Vec<&str> {
    let ident = |s: &str| s.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(s.len());
    let mut out = Vec::new();
    for (at, _) in text.match_indices("crate::") {
        let rest = &text[at + 7..];
        let Some(group) = rest.strip_prefix('{') else {
            out.push(&rest[..ident(rest)]);
            continue;
        };
        let (mut depth, mut start) = (0, 0);
        for (i, c) in group.char_indices() {
            let item = || group[start..i].trim();
            match c {
                '{' => depth += 1,
                '}' if depth > 0 => depth -= 1,
                ',' | '}' if depth == 0 => {
                    let item = item();
                    if !item.is_empty() {
                        out.push(&item[..ident(item)]);
                    }
                    start = i + 1;
                    if c == '}' {
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// A group's every item counts, over lines and nested braces: a line-wise scan saw only the
/// first line of `use crate::{\n    lsp::x,\n    queries::y,\n};`, so such uses went unchecked.
#[test]
fn a_use_group_names_each_module() {
    let text = "use crate::{\n    fixed::A,\n    lsp::{x, y},\n    queries::z,\n};\nlet v = crate::cli::run();";
    assert_eq!(used(text), ["fixed", "lsp", "queries", "cli"]);
}

fn files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn modules_use_only_their_own_layer_or_below() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut paths = Vec::new();
    files(&src, &mut paths);
    let (mut found, mut uses) = (BTreeSet::new(), 0);
    for path in paths {
        let rel = path.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
        let top = rel.split('/').next().unwrap().trim_end_matches(".rs");
        let Some(own) = layer(top) else { panic!("src/{rel}: top-level module `{top}` has no layer in LAYERS") };
        let text = std::fs::read_to_string(&path).unwrap();
        let code: String = text.lines().filter(|l| !l.trim_start().starts_with("//")).flat_map(|l| [l, "\n"]).collect();
        for module in used(&code) {
            uses += 1;
            if layer(module).is_some_and(|l| l > own) {
                found.insert(format!("{rel} {module}"));
            }
        }
    }
    // the scan sees the code: thousands of `crate::` paths, not none
    assert!(uses > 1000, "only {uses} uses of `crate::` found");
    let known: BTreeSet<String> = KNOWN.lines().filter(|l| !l.trim().is_empty()).map(String::from).collect();
    let new: Vec<_> = found.difference(&known).collect();
    let fixed: Vec<_> = known.difference(&found).collect();
    assert!(
        new.is_empty(),
        "new upward uses (file, module):\n{}",
        new.iter().map(|s| s.to_string()).collect::<Vec<_>>().join("\n")
    );
    assert!(
        fixed.is_empty(),
        "fixed, remove from tests/it/layering.txt:\n{}",
        fixed.iter().map(|s| s.to_string()).collect::<Vec<_>>().join("\n")
    );
}

/// Intuition: `as_int` has no answer for a value a join left as several, so a default put in its place is a guess that
/// runs on as certain. Bug: `\newlinechar`, `\lefthyphenmin` and `\catcodetable` read so took one arm's answer for both.
/// Engine code asks `Machine::int_parameter`, or says what an open value means.
#[test]
fn an_open_value_is_never_a_default_number() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut paths = Vec::new();
    ["engine", "analysis", "plugins"].iter().for_each(|dir| files(&src.join(dir), &mut paths));
    let (mut guesses, mut reads) = (Vec::new(), 0);
    for path in paths {
        let code: String = std::fs::read_to_string(&path).unwrap().split_whitespace().collect();
        for (at, _) in code.match_indices("env.value(") {
            let read = &code[at..];
            let Some((_, rest)) = read.split_once(").as_").filter(|(sym, _)| !sym["env.value(".len()..].contains('('))
            else {
                continue;
            };
            let Some(rest) = rest.strip_prefix("int()").or(rest.strip_prefix("dimen()")) else { continue };
            reads += 1;
            let number = |r: &str| r.starts_with(|c: char| c.is_ascii_digit() || c == '-');
            if rest.starts_with(".unwrap_or") || rest.strip_prefix(".map_or(").is_some_and(number) {
                let place = path.strip_prefix(&src).unwrap().display();
                guesses.push(format!("{place}: {}", read.chars().take(60).collect::<String>()));
            }
        }
    }
    assert!(reads > 10, "only {reads} numbers read from `env.value` found: the scan no longer sees them");
    assert!(guesses.is_empty(), "a value that may be one of several is read as a number:\n{}", guesses.join("\n"));
}

/// The folders whose files no project brings: satex's own caches, the TeX Live database, and what only its developers
/// run. `util` holds the way in.
const OWN: [&str; 8] = [
    "util/mod.rs",
    "caches/",
    "cli/cache/",
    "analysis/machine/package_cache.rs",
    "analysis/machine/checkpoint/",
    "tlver/",
    "oracle/",
    "bin/",
];

/// Intuition: a file of a project may be a named pipe, and opening one waits for its writer for ever. So each is opened
/// by `satex::util` (`open`, `read`, `read_to_string`, `read_whole`, `head`, `copy`), which asks first. Pins reads that
/// went around it: a pipe called `doc.aux` held `satex lint` up for good. `/proc` and `/dev` are the system's.
#[test]
fn a_file_of_a_project_is_opened_by_util() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut paths = Vec::new();
    files(&src, &mut paths);
    let direct = regex::Regex::new(r"\b(fs::read|fs::read_to_string|File::open|fs::copy)\b").unwrap();
    let (mut found, mut way_in) = (Vec::new(), 0);
    for path in paths {
        let rel = path.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(&path).unwrap();
        let code = text.split("\n#[cfg(test)]\nmod ").next().unwrap();
        way_in += code.matches("util::read").count();
        if OWN.iter().any(|own| rel.starts_with(own)) {
            continue;
        }
        for (n, line) in code.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//")) {
            if direct.is_match(line) && !line.contains("\"/proc/") && !line.contains("\"/dev/") {
                found.push(format!("src/{rel}:{}: {}", n + 1, line.trim()));
            }
        }
    }
    assert!(way_in > 50, "only {way_in} reads through `util` found");
    assert!(found.is_empty(), "opened directly, a pipe there is waited for:\n{}", found.join("\n"));
}

/// Intuition: a workflow token does what its job needs and no more, and no job
/// runs code changed since review. The holes: release builds could write to the
/// repository, the site build ran a script from another project's branch, and
/// released binaries skipped the lock file.
#[test]
fn workflows_have_least_rights_and_run_fixed_code() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(".github/workflows");
    for file in std::fs::read_dir(dir).unwrap().flatten() {
        let (name, text) = (file.file_name(), std::fs::read_to_string(file.path()).unwrap());
        // the workflow's own block: a key at the margin and the lines indented under it
        let rights = text.split("\npermissions:\n").nth(1).unwrap_or_else(|| panic!("{name:?}: no permissions"));
        for right in rights.lines().take_while(|l| l.starts_with(' ')) {
            assert!(right.ends_with(": read"), "{name:?} gives every job `{}`", right.trim());
        }
        for line in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
            let piped = ["| sh", "| bash", "| tar"].iter().any(|p| line.contains(p));
            assert!(!(line.contains("curl") && piped), "{name:?} runs a download unchecked: {}", line.trim());
            // an action by its commit: a tag can be moved to other code
            let used =
                line.split("uses: ").nth(1).and_then(|u| u.split('@').nth(1)).map(|r| r.split(' ').next().unwrap());
            let fixed = |r: &str| r.len() == 40 && r.chars().all(|c| c.is_ascii_hexdigit());
            assert!(used.is_none_or(fixed), "{name:?} uses an action by a name: {}", line.trim());
            let build = ["cargo build", "cross build", "cargo publish"].iter().any(|b| line.contains(b));
            assert!(!build || line.contains("--locked"), "{name:?} builds without the lock file: {}", line.trim());
        }
    }
}
