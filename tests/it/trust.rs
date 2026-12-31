use std::collections::BTreeSet;
use std::path::Path;

use regex::Regex;
use sha2::{Digest, Sha256};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn sources() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut dirs = vec![Path::new(ROOT).join("src"), Path::new(ROOT).join("crates")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap().filter_map(Result::ok) {
            let path = entry.path();
            let name = path.strip_prefix(ROOT).unwrap().to_string_lossy().replace('\\', "/");
            if path.is_dir() {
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

fn files_with(pattern: &str) -> BTreeSet<String> {
    let pattern = Regex::new(pattern).unwrap();
    let code = |text: &str| text.lines().any(|l| !l.trim_start().starts_with("//") && pattern.is_match(l));
    sources().into_iter().filter(|(_, text)| code(text)).map(|(name, _)| name).collect()
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(ToString::to_string).collect()
}

const UNSAFE: &[&str] = &[
    "crates/base/src/util/keys.rs",
    "crates/base/src/util/mod.rs",
    "crates/base/src/util/process.rs",
    "crates/cli/src/cli/compile.rs",
    "crates/cli/src/cli/group.rs",
    "crates/cli/src/cli/gui/mod.rs",
    "crates/cli/src/cli/gui/opened.rs",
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
    "src/main.rs",
];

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

const SOCKETS: &[&str] = &[
    "crates/cli/src/cli/gui/compile.rs",
    "crates/cli/src/cli/gui/http.rs",
    "crates/cli/src/cli/gui/mod.rs",
    "crates/editor/src/lsp/frames.rs",
    "src/bin/satex-playground.rs",
];

const DOWNLOADS: &[&str] =
    &["crates/cli/src/cli/tlver.rs", "crates/editor/src/lsp/templates.rs", "crates/tex/src/plugins/links.rs"];

#[test]
fn programs_and_network_are_listed() {
    assert_eq!(files_with(r"Command::new\("), set(STARTS), "programs");
    assert_eq!(files_with(r"\b(Tcp|Udp|Unix)(Listener|Stream|Socket|Datagram)\b"), set(SOCKETS), "sockets");
    assert_eq!(files_with(r#"Command::new\("curl"\)"#), set(DOWNLOADS), "downloads");
    let lock = std::fs::read_to_string(Path::new(ROOT).join("Cargo.lock")).unwrap();
    for client in ["reqwest", "ureq", "hyper", "curl", "isahc", "attohttpc", "tokio"] {
        assert!(!lock.contains(&format!("name = \"{client}\"\n")), "{client}: say so on the page");
    }
}

/// A changed SHA-256 needs the file's source named again.
const BINARIES: &[(&str, &str)] = &[
    // Gradle 8.10's wrapper, the sum gradle.org publishes for it
    (
        "editors/intellij/gradle/wrapper/gradle-wrapper.jar",
        "ad16bca46cb71bb5887c546860d93992aeee35c1fdaf4a242b0a612375d937e0",
    ),
];

const DATA: &[&str] = &["doc/", "editors/vscode/icon.png", "tests/compliance/files/", "tests/fixtures/"];

const INERT: &[&str] = &["png", "webm", "gif", "pdf", "eps", "tfm", "otf", "zip"];

#[test]
fn binary_files_have_a_source() {
    let git = std::process::Command::new("git").args(["ls-files", "-z"]).current_dir(ROOT).output();
    // a checkout without git (a container that downloads the tree) has no list of its files
    let Some(git) = git.ok().filter(|o| o.status.success()) else { return };
    let numbered = regex::Regex::new(r"-\d+").unwrap();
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
            // packed data says what it is in the README of its folder
            let (dir, file) = name.rsplit_once('/').unwrap_or((".", name));
            let readme = std::fs::read_to_string(Path::new(ROOT).join(dir).join("README.md")).unwrap_or_default();
            let written = [file.into(), numbered.replace(file, "-NN")];
            let named = kind == "xz" && written.iter().any(|name| readme.contains(&format!("`{name}`")));
            let inert = named || INERT.contains(&kind);
            assert!(DATA.iter().any(|d| name.starts_with(d)) && inert, "{name}: where is it from?");
        }
    }
}

#[test]
fn profiled_documents_exist() {
    let list = std::fs::read_to_string(Path::new(ROOT).join("benches/pgo.txt")).unwrap();
    for doc in list.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
        assert!(Path::new(ROOT).join(doc).is_file(), "{doc}");
    }
}
