//! Embeds the pages of `satex gui` and the preload library of the engine snapshots.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    gui_pages();
    snap();
}

/// The pages `satex gui` serves, where `scripts/pack-gui.py` left them: a release packs them, so the
/// binaries and the crate have them. A checkout without the pack serves its `target/site`.
fn gui_pages() {
    // in the checkout, or packed beside this script (scripts/pack-crates.sh)
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let packed = here.join("embedded/gui-pages.zip");
    let pack = if packed.is_file() { packed } else { here.join("../../gui-pages.zip") };
    println!("cargo:rustc-check-cfg=cfg(gui_pages)");
    // Cargo takes a watched file that is missing for changed and would rebuild satex on every call. CI
    // watches it all the same. Elsewhere whoever writes the pack touches this script.
    println!("cargo:rerun-if-env-changed=CI");
    if pack.is_file() || std::env::var_os("CI").is_some() {
        println!("cargo:rerun-if-changed={}", pack.display());
    }
    if pack.is_file() {
        println!("cargo:rustc-cfg=gui_pages");
        println!("cargo:rustc-env=SATEX_GUI_PAGES={}", pack.display());
    }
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
