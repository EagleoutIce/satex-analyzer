//! The cache key's development guard.

fn main() {
    // Caches are keyed on the source digest alone, never on a hand-bumped
    // version: an edit to what a cache holds or how it is encoded changes it,
    // so two builds that differ there never read or overwrite each other's.
    // `SATEX_CACHE_GUARD=<guard>` at build time pins it (the `d…` part of an earlier
    // build's `cache_key`): a developer who knows an edit (a speed-up, a refactor) leaves
    // every cache's meaning and encoding as they were keeps that build's kernel and package
    // caches. The pin is theirs to drop with the next edit that changes what a cache holds
    // or a type it stores.
    println!("cargo:rerun-if-env-changed=SATEX_CACHE_GUARD");
    let guard = std::env::var("SATEX_CACHE_GUARD").unwrap_or_else(|_| {
        format!("d{:016x}", source_digest(&["src", "../tex/src", "../base/src"], REPORTING, code_only))
    });
    println!("cargo:rustc-env=SATEX_CACHE_GUARD={guard}");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=../tex/src");
    println!("cargo:rerun-if-changed=../base/src");
    println!("cargo:rerun-if-changed=build.rs");
}

/// Code of the core that only reports: editing it keeps the caches.
const REPORTING: &[&str] = &["src/knowledge", "../tex/src/knowledge", "../tex/src/text.rs", "src/util/timing.rs"];

/// FNV-1a over the files under `roots` outside `skip`, in path order, each mapped
/// by `keep`: with `REPORTING` and `code_only`, the binary and every test
/// binary built from the same interpreter share one cache.
fn source_digest(roots: &[&str], skip: &[&str], keep: fn(&[u8]) -> Vec<u8>) -> u64 {
    fn walk(dir: &std::path::Path, skip: &[&str], files: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if skip.iter().any(|skip| path.starts_with(skip)) {
                continue;
            }
            if path.is_dir() {
                walk(&path, skip, files);
            } else {
                files.push(path);
            }
        }
    }
    let mut files = Vec::new();
    roots.iter().for_each(|root| walk(root.as_ref(), skip, &mut files));
    files.sort();
    // From crates.io a crate comes alone. The others are pinned to its version, which then stands for them.
    let alone = roots.iter().any(|root| !std::path::Path::new(root).is_dir());
    let version = if alone { env!("CARGO_PKG_VERSION") } else { "" };
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let texts = files.iter().filter_map(|f| std::fs::read(f).ok()).flat_map(|text| keep(&text));
    for byte in texts.chain(version.bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// The bytes that make up the code: `//` comments and whitespace outside
/// string literals dropped, so a comment or a reformat keeps the caches.
fn code_only(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let (mut i, mut string) = (0, false);
    while i < text.len() {
        let c = text[i];
        if string {
            out.push(c);
            if c == b'\\' && i + 1 < text.len() {
                out.push(text[i + 1]);
                i += 1;
            } else if c == b'"' {
                string = false;
            }
        } else if c == b'/' && text.get(i + 1) == Some(&b'/') {
            while i < text.len() && text[i] != b'\n' {
                i += 1;
            }
            continue;
        } else if c == b'"' && !(i > 0 && text[i - 1] == b'\'' && text.get(i + 1) == Some(&b'\'')) {
            string = true;
            out.push(c);
        } else if !c.is_ascii_whitespace() {
            out.push(c);
        }
        i += 1;
    }
    out
}
