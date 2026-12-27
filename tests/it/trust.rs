//! What a reader of the repository is told about it stays true: where the code is `unsafe`, which programs it starts and
//! whom it talks to (doc/wiki/what-satex-does.md), and where the files no one can read come from.

use std::collections::BTreeSet;
use std::path::Path;

use regex::Regex;
use sha2::{Digest, Sha256};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// Every Rust source that ships, as `(path, text)`.
fn sources() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut dirs = vec![Path::new(ROOT).join("src"), Path::new(ROOT).join("crates")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap().filter_map(Result::ok) {
            let path = entry.path();
            let name = path.strip_prefix(ROOT).unwrap().to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                // the generators of the docs and of the tests' expectations ship to no one
                if !["crates/docs", "crates/oracle"].contains(&name.as_str()) && !name.ends_with("/vendor") {
                    dirs.push(path);
                }
            } else if name.ends_with(".rs") && name.contains("src/") {
                out.push((name, std::fs::read_to_string(&path).unwrap()));
            }
        }
    }
    out
}

/// The sources with a line of code matching `pattern`.
fn files_with(pattern: &str) -> BTreeSet<String> {
    let pattern = Regex::new(pattern).unwrap();
    let code = |text: &str| text.lines().any(|l| !l.trim_start().starts_with("//") && pattern.is_match(l));
    sources().into_iter().filter(|(_, text)| code(text)).map(|(name, _)| name).collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(ToString::to_string).collect()
}

/// Where `unsafe` is, all of it calls into C (libc, Lua, Emscripten), the global allocator, or one of two places that
/// save a copy (`machine.rs`, `tex.rs`, `package_cache.rs`).
const UNSAFE: &[&str] = &[
    "crates/base/src/util/keys.rs",
    "crates/base/src/util/mod.rs",
    "crates/base/src/util/process.rs",
    "crates/cli/src/cli/compile.rs",
    "crates/cli/src/cli/group.rs",
    "crates/cli/src/cli/gui/mod.rs",
    "crates/cli/src/cli/screen.rs",
    "crates/cli/src/cli/warm.rs",
    "crates/cli/src/cli/watch.rs",
    "crates/core/src/analysis/alloc_sites.rs",
    "crates/core/src/analysis/budget.rs",
    "crates/core/src/analysis/machine.rs",
    "crates/core/src/analysis/machine/package_cache.rs",
    "crates/core/src/caches/background.rs",
    "crates/core/src/plugins/lua/run.rs",
    "crates/editor/src/lsp/mod.rs",
    "crates/editor/src/lsp/wasm.rs",
    "crates/tex/src/engine/tex.rs",
    "crates/tex/src/plugins/lua/run.rs",
    "crates/tex/src/project/paths.rs",
];

/// `unsafe` stays where it is listed, each use says what upholds it, and every crate without any forbids it.
#[test]
fn unsafe_is_listed_and_explained() {
    let site = r"\bunsafe\s*(\{|impl\b|extern\b|fn\b)|#\[unsafe\(";
    assert_eq!(files_with(site), set(UNSAFE));
    let block = Regex::new(r"\bunsafe\s*(\{|impl\b|extern\b)|#\[unsafe\(").unwrap();
    for (name, text) in sources() {
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            if !line.trim_start().starts_with("//") && block.is_match(line) {
                let above = &lines[i.saturating_sub(8)..=i];
                assert!(above.iter().any(|l| l.contains("SAFETY")), "{name}:{}: no SAFETY comment", i + 1);
            }
        }
    }
    let roots = [
        "src/lib.rs",
        "src/bin/satex-playground.rs",
        "src/bin/satex-vscode.rs",
        "crates/reports/src/lib.rs",
        "crates/rules/src/lib.rs",
    ];
    for root in roots {
        let text = std::fs::read_to_string(Path::new(ROOT).join(root)).unwrap();
        assert!(text.contains("\n#![forbid(unsafe_code)]") || text.starts_with("#![forbid(unsafe_code)]"), "{root}");
    }
}

/// The files that start a program. A new one is a new line of doc/wiki/what-satex-does.md.
const STARTS: &[&str] = &[
    "crates/base/src/util/process.rs",
    "crates/cli/src/cli/board.rs",
    "crates/cli/src/cli/compile.rs",
    "crates/cli/src/cli/group.rs",
    "crates/cli/src/cli/gui/compile.rs",
    "crates/cli/src/cli/gui/http.rs",
    "crates/cli/src/cli/gui/mod.rs",
    "crates/cli/src/cli/screen.rs",
    "crates/cli/src/cli/snap.rs",
    "crates/cli/src/cli/tlver.rs",
    "crates/cli/src/cli/warm.rs",
    "crates/core/src/caches/background.rs",
    "crates/core/src/plugins/bib/model.rs",
    "crates/core/src/plugins/packages/mod.rs",
    "crates/core/src/tlver/extract.rs",
    "crates/editor/src/lsp/plugins/font.rs",
    "crates/editor/src/lsp/templates.rs",
    "crates/reports/src/queries/languages.rs",
    "crates/reports/src/queries/preview.rs",
    "crates/rules/src/linter/correctness.rs",
    "crates/tex/src/caches/distribution.rs",
    "crates/tex/src/engine/builtins/probe.rs",
    "crates/tex/src/engine/tfm.rs",
    "crates/tex/src/plugins/l3build/mod.rs",
    "crates/tex/src/plugins/links.rs",
    "crates/tex/src/plugins/memoize/mod.rs",
    "crates/tex/src/plugins/provider/mod.rs",
    "src/bin/satex-playground.rs",
    "src/bin/satex-vscode.rs",
];

/// The files that listen or connect.
const SOCKETS: &[&str] = &[
    "crates/cli/src/cli/gui/compile.rs",
    "crates/cli/src/cli/gui/http.rs",
    "crates/cli/src/cli/gui/mod.rs",
    "crates/editor/src/lsp/frames.rs",
    "src/bin/satex-playground.rs",
];

/// The files that run `curl`, the one way satex reaches another machine.
const DOWNLOADS: &[&str] =
    &["crates/cli/src/cli/tlver.rs", "crates/editor/src/lsp/templates.rs", "crates/tex/src/plugins/links.rs"];

#[test]
fn programs_and_network_are_listed() {
    assert_eq!(files_with(r"Command::new\("), set(STARTS), "programs");
    assert_eq!(files_with(r"\b(Tcp|Udp|Unix)(Listener|Stream|Socket|Datagram)\b"), set(SOCKETS), "sockets");
    assert_eq!(files_with(r#"Command::new\("curl"\)"#), set(DOWNLOADS), "downloads");
    // no HTTP client of its own
    let lock = std::fs::read_to_string(Path::new(ROOT).join("Cargo.lock")).unwrap();
    for client in ["reqwest", "ureq", "hyper", "curl", "isahc", "attohttpc", "tokio"] {
        assert!(!lock.contains(&format!("name = \"{client}\"\n")), "{client}: say so on the page");
    }
}

/// The tracked files that are no text, by where they come from. Each with the SHA-256 it has: a changed one needs its
/// source named again.
const BINARIES: &[(&str, &str)] = &[
    // Gradle 8.10's wrapper, the sum gradle.org publishes for it
    (
        "editors/intellij/gradle/wrapper/gradle-wrapper.jar",
        "2db75c40782f5e8ba1fc278a5574bab070adccb2d21ca5a6e5ed840888448046",
    ),
];

/// Folders whose binary files are data a test or a page shows, never code: pictures, videos, fonts and their metrics
/// (copies of TeX Live's; `kb.tfm` is `pltotf kb.pl`), sample PDFs and archives.
const DATA: &[&str] = &["doc/", "editors/vscode/icon.png", "tests/compliance/files/", "tests/fixtures/"];

/// What a data folder may hold: no format a machine runs.
const INERT: &[&str] = &["png", "webm", "gif", "pdf", "eps", "tfm", "otf", "zip"];

#[test]
fn binary_files_have_a_source() {
    let git = std::process::Command::new("git").args(["ls-files", "-z"]).current_dir(ROOT).output();
    // a checkout without git (a container that downloads the tree) has no list of its files
    let Some(git) = git.ok().filter(|o| o.status.success()) else { return };
    for name in String::from_utf8_lossy(&git.stdout).split_terminator('\0') {
        let Ok(bytes) = std::fs::read(Path::new(ROOT).join(name)) else { continue };
        if !bytes.contains(&0) && std::str::from_utf8(&bytes).is_ok() {
            continue;
        }
        if let Some((_, sum)) = BINARIES.iter().find(|(file, _)| *file == name) {
            let now: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(&now, sum, "{name}");
        } else {
            let kind = name.rsplit_once('.').map_or("", |(_, kind)| kind);
            assert!(DATA.iter().any(|d| name.starts_with(d)) && INERT.contains(&kind), "{name}: where is it from?");
        }
    }
}

/// The documents a release is profiled on (release.yml) are there.
#[test]
fn profiled_documents_exist() {
    let list = std::fs::read_to_string(Path::new(ROOT).join("benches/pgo.txt")).unwrap();
    for doc in list.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
        assert!(Path::new(ROOT).join(doc).is_file(), "{doc}");
    }
}
