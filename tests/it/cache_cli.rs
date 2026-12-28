use std::process::Stdio;

fn project(tag: &str) -> std::path::PathBuf {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("cache-cli-{tag}")));
    std::fs::write(
        dir.join("thesis.tex"),
        "\\documentclass{article}\n\\begin{document}\nThesis text.\n\\end{document}\n",
    )
    .unwrap();
    dir
}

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

#[test]
fn cache_show_without_a_package_lists_them_all() {
    let dir = project("show");
    let out = crate::support::satex().args(["cache", "show"]).current_dir(&dir).stdin(Stdio::null()).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success());
    assert!(!stdout.contains("no cache file for \n") && !stdout.trim().is_empty(), "{stdout}");
}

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
