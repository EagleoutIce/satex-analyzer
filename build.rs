//! Records when and from what this binary was built, for `satex --version`.

use std::process::Command;

fn main() {
    // The playground's status callback (crates/editor/src/lsp/wasm.rs).
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "emscripten") {
        let lib = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/editor/src/lsp/wasm-status.js");
        println!("cargo:rustc-link-arg-bins=--js-library={}", lib.display());
    }
    // `date` is the one clock available without pulling a crate into the
    // build script; the epoch is the fallback where it is not.
    // SOURCE_DATE_EPOCH (reproducible-builds.org) stands for now: the same commit then gives the same text.
    let epoch = std::env::var("SOURCE_DATE_EPOCH").ok().filter(|s| s.parse::<u64>().is_ok());
    let format = "+%Y-%m-%dT%H:%M:%SZ";
    let asked = match &epoch {
        // GNU, then BSD
        Some(at) => vec![
            vec!["-u".into(), "-d".into(), format!("@{at}"), format.into()],
            vec!["-u".into(), "-r".into(), at.clone(), format.into()],
        ],
        None => vec![vec!["-u".to_string(), format.into()]],
    };
    let stamp = asked
        .iter()
        .find_map(|args| Command::new("date").args(args).output().ok().filter(|out| out.status.success()))
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .or(epoch)
        .unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs().to_string())
                .unwrap_or_default()
        });
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    println!("cargo:rustc-env=SATEX_BUILD_TIME={stamp}");
    let commit = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .unwrap_or_default();
    // A working tree with changes is not that commit: say so.
    let dirty = Command::new("git")
        .args(["status", "--porcelain", "--untracked-files=no"])
        .output()
        .ok()
        .is_some_and(|out| out.status.success() && !out.stdout.is_empty());
    let commit = if dirty && !commit.is_empty() { format!("{commit}+changes") } else { commit };
    println!("cargo:rustc-env=SATEX_COMMIT={commit}");
    // Every byte of src: two binaries with one id come from the same source
    // (satex-doc refuses a `satex` built from other source).
    println!("cargo:rustc-env=SATEX_SOURCE_ID={:016x}", source_digest(SOURCES));
    for folder in SOURCES {
        println!("cargo:rerun-if-changed={folder}");
    }
}

/// Every folder satex is built from.
const SOURCES: &[&str] = &[
    "src",
    "crates/base/src",
    "crates/cli/src",
    "crates/core/src",
    "crates/editor/src",
    "crates/reports/src",
    "crates/rules/src",
    "crates/tex/src",
];

/// FNV-1a over the files under `roots`, in path order.
fn source_digest(roots: &[&str]) -> u64 {
    fn walk(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
        for path in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            match path.is_dir() {
                true => walk(&path, files),
                false => files.push(path),
            }
        }
    }
    let mut files = Vec::new();
    roots.iter().for_each(|root| walk(root.as_ref(), &mut files));
    files.sort();
    // From crates.io a crate comes alone. The others are pinned to its version, which then stands for them.
    let alone = roots.iter().any(|root| !std::path::Path::new(root).is_dir());
    let version = if alone { env!("CARGO_PKG_VERSION") } else { "" };
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in files.iter().filter_map(|f| std::fs::read(f).ok()).flatten().chain(version.bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}
