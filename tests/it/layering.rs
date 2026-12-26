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
    &["cli", "bin", "main", "lib", "mutant", "mutate", "rows", "session", "shrink", "slice", "truth"],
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

/// Every folder satex is built from.
const SOURCES: [&str; 9] = [
    "src",
    "crates/base/src",
    "crates/tex/src",
    "crates/core/src",
    "crates/reports/src",
    "crates/rules/src",
    "crates/editor/src",
    "crates/cli/src",
    "crates/oracle/src",
];

/// The source files, each with its path inside its crate.
fn sources() -> Vec<(String, std::path::PathBuf)> {
    let mut out = Vec::new();
    for src in SOURCES.map(|src| Path::new(env!("CARGO_MANIFEST_DIR")).join(src)) {
        let mut paths = Vec::new();
        files(&src, &mut paths);
        out.extend(paths.into_iter().map(|p| (p.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/"), p)));
    }
    out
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
    let (mut found, mut uses) = (BTreeSet::new(), 0);
    for (rel, path) in sources() {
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

/// What each crate uses of the ones below it, by module: a new line there couples two crates more closely.
const INTERFACES: &str = include_str!("interfaces.txt");

/// The crates, lowest first: name, folder, the top-level modules it holds, the crates it may depend on.
/// `tex` and `core` hold the same modules, `core` what needs the interpreter.
/// `rules` and `editor` stand side by side, so that an edit in one rebuilds none of the other.
const CRATES: [(&str, &str, &[&str], &[&str]); 9] = [
    ("base", "crates/base", &["fixed", "util"], &[]),
    (
        "tex",
        "crates/tex",
        &["analysis", "caches", "engine", "knowledge", "plugins", "project", "text", "tlver"],
        &["base"],
    ),
    (
        "core",
        "crates/core",
        &["analysis", "caches", "engine", "knowledge", "plugins", "project", "text", "tlver"],
        &["base", "tex"],
    ),
    ("reports", "crates/reports", &["linter", "queries"], &["core"]),
    ("rules", "crates/rules", &[], &["core", "reports"]),
    ("editor", "crates/editor", &["lsp"], &["core", "reports"]),
    ("oracle", "crates/oracle", &[], &["core", "reports", "rules"]),
    ("cli", "crates/cli", &["cli"], &["base", "core", "editor", "reports"]),
    ("program", "", &["bin", "main"], &["base", "cli", "core", "editor", "reports", "rules"]),
];

/// A new dependency between crates makes an edit in one rebuild the other: it is a decision, taken here.
#[test]
fn the_crates_depend_only_as_listed() {
    for (name, folder, _, may) in CRATES {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join(folder).join("Cargo.toml");
        let text = std::fs::read_to_string(&manifest).unwrap();
        let of = text.split("\n[dependencies]\n").nth(1).unwrap_or_default().split("\n[").next().unwrap();
        let found: BTreeSet<&str> =
            of.lines().filter_map(|l| l.strip_prefix("satex-")?.split(|c: char| !c.is_alphanumeric()).next()).collect();
        assert_eq!(found, may.iter().copied().collect(), "{name}");
    }
}

/// The wiki's picture of the crates shows their real dependencies: following its arrows from a crate reaches those it
/// may use, no more and no fewer.
#[test]
fn the_picture_of_the_crates_shows_what_each_needs() {
    let map = include_str!("../../doc/src/wiki/how/crates.map");
    let words = |kind: &str| -> Vec<Vec<&str>> {
        map.lines().map(|l| l.split(' ').collect::<Vec<_>>()).filter(|w| w[0] == kind).collect()
    };
    let numbers = |w: &[&str]| -> Vec<f32> { w.iter().map(|n| n.parse().unwrap()).collect() };
    let boxes: Vec<(&str, Vec<f32>)> = words("box").iter().map(|w| (w[1], numbers(&w[3..7]))).collect();
    let at = |x: f32, y: f32| {
        let near = |v: f32, from: f32, long: f32| v >= from - 3.0 && v <= from + long + 3.0;
        let hit = boxes.iter().find(|(_, b)| near(x, b[0], b[2]) && near(y, b[1], b[3]));
        hit.unwrap_or_else(|| panic!("an arrow ends in no box at {x} {y}")).0
    };
    let arrows: Vec<(&str, &str)> =
        words("arrow").iter().map(|w| numbers(&w[1..5])).map(|a| (at(a[0], a[1]), at(a[2], a[3]))).collect();
    let reached = |from: &str| {
        let (mut seen, mut open) = (BTreeSet::new(), vec![from.to_string()]);
        while let Some(one) = open.pop() {
            open.extend(arrows.iter().filter(|(a, b)| *a == one && seen.insert(*b)).map(|(_, b)| b.to_string()));
        }
        seen
    };
    for (name, _, _, may) in CRATES {
        // what a crate uses, and what those use in turn
        let mut all: BTreeSet<&str> = may.iter().copied().collect();
        while let Some(more) = CRATES.iter().filter(|c| all.contains(c.0)).flat_map(|c| c.3).find(|d| !all.contains(*d))
        {
            all.insert(more);
        }
        assert_eq!(reached(if name == "program" { "analyzer" } else { name }), all, "{name}");
    }
}

/// `module::item` of each `crate::module::item`, or `satex::` as a binary writes it, `*` for a module as a whole.
fn uses(code: &str) -> BTreeSet<String> {
    let path = regex::Regex::new(r"\b(?:crate|satex)::([a-z_0-9]+)(?:::([a-zA-Z_0-9]+))?").unwrap();
    path.captures_iter(code).map(|c| format!("{}::{}", &c[1], c.get(2).map_or("*", |m| m.as_str()))).collect()
}

#[test]
fn the_crates_meet_only_in_the_listed_modules() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = BTreeSet::new();
    for (own, (name, folder, _, _)) in CRATES.iter().enumerate() {
        let mut paths = Vec::new();
        files(&root.join(folder).join("src"), &mut paths);
        for path in paths {
            let text = std::fs::read_to_string(&path).unwrap();
            // a test may look inside
            let code = text.split("\n#[cfg(test)]\nmod ").next().unwrap();
            let code: String =
                code.lines().filter(|l| !l.trim_start().starts_with("//")).flat_map(|l| [l, "\n"]).collect();
            for used in uses(&code) {
                let module = used.split("::").next().unwrap();
                if CRATES[own].2.contains(&module) {
                    continue;
                }
                let Some(of) = CRATES.iter().rposition(|(_, _, holds, _)| holds.contains(&module)) else { continue };
                assert!(of <= own, "{} uses `{used}` of the crate `{}` above it", path.display(), CRATES[of].0);
                // the rules' own files, merged into `linter`
                let rule = used
                    .strip_prefix("linter::")
                    .map(|m| root.join(folder).join(format!("crates/rules/src/linter/{m}.rs")));
                if of < own && !(*name == "rules" && rule.is_some_and(|p| p.is_file())) {
                    found.insert(format!("{name} {used}"));
                }
            }
        }
    }
    let listed: BTreeSet<String> = INTERFACES.lines().filter(|l| !l.is_empty()).map(String::from).collect();
    let missing: Vec<_> = found.difference(&listed).collect();
    let gone: Vec<_> = listed.difference(&found).collect();
    assert!(
        missing.is_empty() && gone.is_empty(),
        "tests/it/interfaces.txt lists what a crate uses of those below it.\nNot listed: {missing:#?}\nNo longer used: {gone:#?}"
    );
}

/// A crate installed from crates.io comes alone: a file it embeds from elsewhere goes through its build script, which finds
/// the copy packed with it. Pins `satex.yaml`, read by a path, with which `cargo install` failed.
#[test]
fn a_crate_embeds_no_file_from_outside_by_path() {
    let include = regex::Regex::new(r#"include(?:_str|_bytes)?!\(\s*"([^"]+)""#).expect("a pattern");
    let mut outside = Vec::new();
    for (_, folder, ..) in CRATES.iter().filter(|c| c.1 != ".") {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join(folder).join("src");
        let mut all = Vec::new();
        files(&source, &mut all);
        for file in all {
            let text = std::fs::read_to_string(&file).expect("readable");
            let code = text.split("#[cfg(test)]\nmod ").next().expect("the code before the tests");
            let depth = file.strip_prefix(&source).expect("below").components().count();
            for path in include.captures_iter(code).map(|c| c.get(1).expect("a path").as_str()) {
                if path.split('/').take_while(|part| *part == "..").count() > depth {
                    outside.push(format!("{}: {path}", file.display()));
                }
            }
        }
    }
    assert!(outside.is_empty(), "name them in the crate's build.rs: {outside:#?}");
}

/// Intuition: `as_int` has no answer for a value a join left as several, so a default put in its place is a guess that
/// runs on as certain. Bug: `\newlinechar`, `\lefthyphenmin` and `\catcodetable` read so took one arm's answer for both.
/// Engine code asks `Machine::int_parameter`, or says what an open value means.
#[test]
fn an_open_value_is_never_a_default_number() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates");
    let mut paths = Vec::new();
    for of in ["tex/src", "core/src"] {
        ["engine", "analysis", "plugins"].iter().for_each(|dir| files(&src.join(of).join(dir), &mut paths));
    }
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
const OWN: [&str; 7] = [
    "util/mod.rs",
    "caches/",
    "cli/cache/",
    "analysis/machine/package_cache.rs",
    "analysis/machine/checkpoint/",
    "tlver/",
    "bin/",
];

/// Intuition: a file of a project may be a named pipe, and opening one waits for its writer for ever. So each is opened
/// by `satex::util` (`open`, `read`, `read_to_string`, `read_whole`, `head`, `copy`), which asks first. Pins reads that
/// went around it: a pipe called `doc.aux` held `satex lint` up for good. `/proc` and `/dev` are the system's.
#[test]
fn a_file_of_a_project_is_opened_by_util() {
    let direct = regex::Regex::new(r"\b(fs::read|fs::read_to_string|File::open|fs::copy)\b").unwrap();
    let (mut found, mut way_in) = (Vec::new(), 0);
    let oracle = concat!(env!("CARGO_MANIFEST_DIR"), "/crates/oracle");
    for (rel, path) in sources() {
        let text = std::fs::read_to_string(&path).unwrap();
        let code = text.split("\n#[cfg(test)]\nmod ").next().unwrap();
        way_in += code.matches("util::read").count();
        if OWN.iter().any(|own| rel.starts_with(own)) || path.starts_with(oracle) {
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

/// The rules are given to the lower crates at a program's start. The oracle did not, and stopped at its first lint.
#[test]
fn every_program_brings_the_rules() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let crates = std::fs::read_dir(root.join("crates")).unwrap().flatten().map(|d| d.path().join("src"));
    let mut mains = vec![];
    for src in crates.chain([root.join("src")]) {
        let bins = std::fs::read_dir(src.join("bin")).into_iter().flatten().flatten().map(|f| f.path());
        mains.extend(bins.chain([src.join("main.rs")]).filter(|f| f.is_file()));
    }
    assert!(mains.len() > 2, "{mains:?}");
    for file in mains {
        let code = std::fs::read_to_string(&file).unwrap();
        let main = code.split("\nfn main()").nth(1).unwrap_or_default().split("\n}").next().unwrap();
        assert!(main.contains("::install()"), "{} never calls `install`", file.display());
    }
}
