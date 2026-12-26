//! Finds the repository's files this crate embeds: in the checkout, or packed beside this script (scripts/pack-crates.sh).

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    for (name, file) in [
        ("SATEX_SEMANTICS", "SEMANTICS.md"),
        ("SATEX_TEX_WEB_SHA", "doc/src/tex-web-sha.txt"),
        ("SATEX_TEX_WEB_SECTIONS", "doc/src/tex-web-sections.tsv"),
    ] {
        let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let found = [here.join("../..").join(file), here.join("embedded").join(file)].into_iter().find(|p| p.is_file());
        let path = found.unwrap_or_else(|| panic!("{file} is neither in the repository nor in the crate"));
        println!("cargo:rerun-if-changed={}", path.display());
        println!("cargo:rustc-env={name}={}", path.display());
    }
}
