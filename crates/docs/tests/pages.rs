//! The README and wiki pages `satex-doc` generates from doc/src must be up to date.

#[test]
fn generated_docs_are_up_to_date() {
    // no configuration of the user's
    let config = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("no-config");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_satex-doc"))
        .arg("--check")
        .env("XDG_CONFIG_HOME", &config)
        .env("APPDATA", &config)
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .output()
        .expect("failed to run satex-doc");
    assert!(
        output.status.success(),
        "README.md and doc/wiki/*.md are stale. Regenerate with `cargo run --release -p satex-docs`\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
