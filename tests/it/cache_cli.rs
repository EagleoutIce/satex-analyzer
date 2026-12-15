//! `satex cache` and its subcommands as a user runs them in a project folder.

use std::process::Stdio;

/// A project folder with one root document and the suite's cache.
fn project(tag: &str) -> std::path::PathBuf {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("cache-cli-{tag}")));
    std::fs::write(
        dir.join("thesis.tex"),
        "\\documentclass{article}\n\\begin{document}\nThesis text.\n\\end{document}\n",
    )
    .unwrap();
    dir
}

/// `satex cache` and `satex cache status` report the kernel and the caches;
/// a project's own document is never read for that. Bug pinned: in a thesis
/// folder `satex cache` analyzed the whole thesis first, and `cache status`
/// failed with "no format was read".
#[test]
fn cache_status_never_reads_the_project() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("status");
    for args in [&["cache"][..], &["cache", "status"]] {
        let out = crate::support::satex().args(args).current_dir(&dir).stdin(Stdio::null()).output().unwrap();
        let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "{args:?}: {stderr}");
        assert!(stdout.contains("kernel"), "{args:?}: {stdout}");
        assert!(
            !stderr.contains("thesis.tex") && !stdout.contains("thesis.tex"),
            "{args:?} read the project: {stderr}"
        );
    }
}

/// `satex cache status` only reports: with no kernel cache for this build it
/// says so and builds none. Bug pinned: status interpreted the kernel to show
/// it, so an empty cache made `satex cache status` build the kernel cache.
#[test]
fn cache_status_builds_no_kernel_cache() {
    let dir = project("status-empty");
    let cache = dir.join("cache");
    let out = crate::support::satex()
        .args(["cache", "status"])
        .env("SATEX_CACHE", &cache)
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{stderr}");
    assert!(stdout.contains("none for this satex build"), "{stdout}");
    assert!(!stderr.contains("building kernel cache"), "{stderr}");
    let built = std::fs::read_dir(&cache).into_iter().flatten().flatten();
    assert!(built.filter(|e| e.file_name().to_string_lossy().starts_with("format-")).count() == 0);
}

/// `satex cache status` names the kernel caches it finds by their file names: those of this
/// build, with their size, in text and in JSON, and no kernel of another build. Bug pinned:
/// status described the kernel the run had interpreted, so it said nothing of what the
/// directory held and built what it lacked. The files here are stand-ins: status must not
/// open them.
#[test]
fn cache_status_lists_the_kernel_caches_of_this_build_by_file_name() {
    let dir = project("status-found");
    let cache = dir.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let key = satex::caches::format::cache_key();
    let stand_in = |name: String, bytes: usize| std::fs::write(cache.join(name), vec![0u8; bytes]).unwrap();
    stand_in(format!("format-pdftex-2026-{key}-1.postcard"), 2048);
    stand_in(format!("format-pdftex-2026-{key}x-2.postcard"), 4096);
    let status = |args: &[&str]| {
        let out = crate::support::satex()
            .args(args)
            .env("SATEX_CACHE", &cache)
            .current_dir(&dir)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let text = status(&["cache", "status"]);
    assert!(text.contains("pdftex-2026") && text.contains("cached"), "{text}");
    assert!(!text.contains("none for this satex build"), "{text}");
    let json: serde_json::Value = serde_json::from_str(&status(&["cache", "status", "--format", "json"])).unwrap();
    assert_eq!(json["kernels"], serde_json::json!([{ "name": "pdftex-2026", "bytes": 2048 }]), "{json}");
    assert_eq!(json["key"], key);
}

/// Intuition: asking for a package that has no cache says so once, about that package. Bug pinned:
/// `satex cache show nopkg` first said "no package cached" while other packages were cached.
#[test]
fn cache_show_of_a_missing_package_names_only_it() {
    let dir = project("show-missing");
    let out = crate::support::satex()
        .args(["cache", "show", "nopkg-here"])
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("no cache file for nopkg-here"), "{stdout}");
    assert!(!stdout.contains("no package cached"), "{stdout}");
}

/// `satex cache show` without a package lists every package cache, never an
/// empty "no cache file for" line.
#[test]
fn cache_show_without_a_package_lists_them_all() {
    let dir = project("show");
    let out = crate::support::satex().args(["cache", "show"]).current_dir(&dir).stdin(Stdio::null()).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success());
    assert!(!stdout.contains("no cache file for \n") && !stdout.trim().is_empty(), "{stdout}");
}

/// The other commands still find the folder's root document: `lint` reads it.
#[test]
fn lint_still_reads_the_project() {
    if !crate::support::installed() {
        return;
    }
    let dir = project("lint");
    let out = crate::support::satex().args(["lint", "-f", "thesis.tex"]).current_dir(&dir).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("package caches:"), "{stderr}");
}
