//! Lua and LPeg as LuaTeX builds them in, and the digest of the source that makes what this crate caches.

fn main() {
    lua();
    lpeg();
    // the commented reference, in the checkout or packed beside this script (scripts/pack-crates.sh)
    let (name, file) = ("SATEX_REFERENCE", "satex.yaml");
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let found = [here.join("../..").join(file), here.join("embedded").join(file)].into_iter().find(|p| p.is_file());
    let path = found.unwrap_or_else(|| panic!("{file} is neither in the repository nor in the crate"));
    println!("cargo:rerun-if-changed={}", path.display());
    println!("cargo:rustc-env={name}={}", path.display());
    let (src, base) = (std::path::Path::new("src"), std::path::Path::new("../base/src"));
    // From crates.io a crate comes alone. The other is pinned to its version, which then stands for it.
    let below = if base.is_dir() { format!("{:016x}", digest(base)) } else { env!("CARGO_PKG_VERSION").to_string() };
    println!("cargo:rustc-env=SATEX_TEX_GUARD=t{:016x}{below}", digest(src));
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=../base/src");
    println!("cargo:rerun-if-changed=build.rs");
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
    let key = format!("{key}{:016x}", digest(dir));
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

/// FNV-1a over the files under `dir`, in path order.
fn digest(dir: &std::path::Path) -> u64 {
    fn walk(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
        for path in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            match path.is_dir() {
                true => walk(&path, files),
                false => files.push(path),
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, &mut files);
    files.sort();
    let bytes = files.iter().filter_map(|f| std::fs::read(f).ok()).flatten();
    bytes.fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3))
}
