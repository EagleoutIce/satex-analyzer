//! Records when and from what this binary was built, for `satex --version`,
//! and the cache key's development guard.

use std::process::Command;

fn main() {
    gui_pages();
    lua();
    lpeg();
    snap();
    // The playground's status callback (src/lsp/wasm.rs).
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "emscripten") {
        let lib = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lsp/wasm-status.js");
        println!("cargo:rustc-link-arg-bins=--js-library={}", lib.display());
    }
    // `date` is the one clock available without pulling a crate into the
    // build script; the epoch is the fallback where it is not.
    let stamp = Command::new("date")
        .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs().to_string())
                .unwrap_or_default()
        });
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
    // Caches are keyed on the source digest alone, never on a hand-bumped
    // version: an edit to what a cache holds or how it is encoded changes it,
    // so two builds that differ there never read or overwrite each other's.
    let src = std::path::Path::new("src");
    // `SATEX_CACHE_GUARD=<guard>` at build time pins it (the `d…` part of an earlier
    // build's `cache_key`): a developer who knows an edit (a speed-up, a refactor) leaves
    // every cache's meaning and encoding as they were keeps that build's kernel and package
    // caches. The pin is theirs to drop with the next edit that changes what a cache holds
    // or a type it stores.
    println!("cargo:rerun-if-env-changed=SATEX_CACHE_GUARD");
    let guard = std::env::var("SATEX_CACHE_GUARD")
        .unwrap_or_else(|_| format!("d{:016x}", source_digest(src, REPORTING, code_only)));
    println!("cargo:rustc-env=SATEX_CACHE_GUARD={guard}");
    // Every byte of src: two binaries with one id come from the same source
    // (satex-doc refuses a `satex` built from other source).
    println!("cargo:rustc-env=SATEX_SOURCE_ID={:016x}", source_digest(src, &[], |text| text.to_vec()));
    println!("cargo:rerun-if-changed=src");
}

/// The pages `satex gui` serves, where `scripts/pack-gui.py` left them: a release packs them, so the
/// binaries and the crate have them. A checkout without the pack serves its `target/site`.
fn gui_pages() {
    let pack = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("gui-pages.zip");
    println!("cargo:rustc-check-cfg=cfg(gui_pages)");
    // Cargo takes a watched file that is missing for changed and would rebuild satex on every call. CI
    // watches it all the same. Elsewhere whoever writes the pack touches this script.
    println!("cargo:rerun-if-env-changed=CI");
    if pack.is_file() || std::env::var_os("CI").is_some() {
        println!("cargo:rerun-if-changed={}", pack.display());
    }
    println!("cargo:rerun-if-changed=build.rs");
    if pack.is_file() {
        println!("cargo:rustc-cfg=gui_pages");
    }
}

/// Code that only reports on an analysis — lints, subcommands, rendering —
/// does not change what a cache holds, so editing it keeps the caches.
const REPORTING: &[&str] = &[
    "src/linter",
    "src/cli",
    "src/bin",
    "src/lsp",
    "src/main.rs",
    "src/knowledge",
    "src/text.rs",
    "src/util/progress.rs",
    "src/util/timing.rs",
    "src/queries/query.rs",
    "src/queries/rename.rs",
    "src/data/describe.tsv",
    "src/data/lint-numbers.txt",
    "src/data/knowledge.md",
];

/// FNV-1a over the files under `root` outside `skip`, in path order, each mapped
/// by `keep`: with `REPORTING` and `code_only`, the binary and every test
/// binary built from the same interpreter share one cache.
fn source_digest(root: &std::path::Path, skip: &[&str], keep: fn(&[u8]) -> Vec<u8>) -> u64 {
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
    walk(root, skip, &mut files);
    files.sort();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in files.iter().filter_map(|f| std::fs::read(f).ok()).flat_map(|text| keep(&text)) {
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

/// Lua 5.3 with satex's unknown value made untestable and a run's writes counted
/// (vendor/lua/SATEX.patch).
/// `mlua` runs in `module` mode and links this build, since a `[patch]` on a
/// Lua crate does not survive publishing.
fn lua() {
    let dir = std::path::Path::new("vendor/lua");
    let skip = ["lua.c", "luac.c"];
    let mut build = cc::Build::new();
    build.include(dir).warnings(false);
    let target = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    match target.as_str() {
        "macos" | "ios" => build.define("LUA_USE_MACOSX", None),
        // `mlua`'s `module` mode would declare Lua as a raw-dylib import and
        // duplicate these symbols; `.cargo/config.toml` names this library
        // instead, so nothing here has to force the link through.
        "windows" => &mut build,
        // Lua's errors are setjmp/longjmp; in the browser build they become
        // wasm exceptions, as Rust's panics already are.
        "emscripten" => build.flag("-sSUPPORT_LONGJMP=wasm"),
        _ => build.define("LUA_USE_LINUX", None),
    };
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .expect("vendor/lua")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "c"))
        .filter(|p| !skip.iter().any(|s| p.file_name().is_some_and(|n| n == *s)))
        .collect();
    files.sort();
    compile(build.files(files), "lua53", dir);
    println!("cargo:rerun-if-changed=vendor/lua");
}

/// The engine snapshots' preload library (src/cli/snap.c) as a shared object in `OUT_DIR`, embedded
/// by src/cli/snap.rs under `cfg(satex_snap)`: only for Linux on x86-64 with a C compiler, else the
/// build runs its passes plainly.
fn snap() {
    println!("cargo:rustc-check-cfg=cfg(satex_snap)");
    println!("cargo:rerun-if-changed=src/cli/snap.c");
    let var = |k: &str| std::env::var(k).unwrap_or_default();
    if var("CARGO_CFG_TARGET_OS") != "linux" || var("CARGO_CFG_TARGET_ARCH") != "x86_64" {
        return;
    }
    let out = std::path::PathBuf::from(var("OUT_DIR")).join("satex-snap.so");
    let Ok(cc) = cc::Build::new().try_get_compiler() else { return };
    let built = cc
        .to_command()
        .args(["-O2", "-w", "-shared", "-fPIC", "-o"])
        .arg(&out)
        .arg("src/cli/snap.c")
        .arg("-ldl")
        .status()
        .is_ok_and(|s| s.success());
    if built {
        println!("cargo:rustc-cfg=satex_snap");
    } else {
        println!("cargo:warning=src/cli/snap.c does not compile: builds go without engine snapshots");
    }
}

/// LPeg, which LuaTeX builds in, compiled against the Lua 5.3 headers of
/// the Lua built above.
fn lpeg() {
    let dir = std::path::Path::new("vendor/lpeg");
    let files = ["lpcap.c", "lpcode.c", "lpcset.c", "lpprint.c", "lptree.c", "lpvm.c"];
    compile(cc::Build::new().include(dir).files(files.iter().map(|f| dir.join(f))).warnings(false), "lpeg", dir);
    println!("cargo:rerun-if-changed=vendor/lpeg");
}

/// `build.compile(name)`, skipped when `OUT_DIR` holds a build of the same
/// sources (every file in `dir`), build script and compiler settings: the
/// script reruns on every edit in `src`, and the C does not change then.
fn compile(build: &mut cc::Build, name: &str, dir: &std::path::Path) {
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let target = std::env::var("TARGET").unwrap_or_default();
    // What `cc` reads from the environment (it watches these itself when it compiles).
    let mut vars: Vec<String> =
        ["CC_ENABLE_DEBUG_OUTPUT", "CC_FORCE_DISABLE", "CRATE_CC_NO_DEFAULTS", "OPT_LEVEL", "DEBUG", "PROFILE"]
            .map(String::from)
            .into();
    for base in ["AR", "ARFLAGS", "CC", "CFLAGS"] {
        vars.extend([base.into(), format!("HOST_{base}"), format!("TARGET_{base}"), format!("{base}_{target}")]);
        vars.push(format!("{base}_{}", target.replace('-', "_")));
    }
    let mut key = format!("{target}\n{}\n", std::fs::read_to_string("build.rs").unwrap_or_default());
    for var in &vars {
        key += &format!("{var}={:?}\n", std::env::var_os(var));
    }
    let stamp = out.join(format!("{name}.key"));
    let key = format!("{key}{:016x}", source_digest(dir, &[], |text| text.to_vec()));
    if std::fs::read_to_string(&stamp).is_ok_and(|old| old == key) && out.join(format!("lib{name}.a")).is_file() {
        for var in &vars {
            println!("cargo:rerun-if-env-changed={var}");
        }
        println!("cargo:rustc-link-search=native={}", out.display());
        println!("cargo:rustc-link-lib=static={name}");
        return;
    }
    build.compile(name);
    let _ = std::fs::write(stamp, key);
}
