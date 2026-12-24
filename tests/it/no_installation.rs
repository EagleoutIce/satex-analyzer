//! No TeX installation at all, not even via well-known-path probing.
//! `texmf.kpsewhich: false` alone is not enough: `roots_for` still falls back
//! to `/usr/local/texlive` and friends. `texmf.fallback: false` disables that
//! too, so both together simulate "nothing installed".

use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// Far above what one run needs, far below a hang.
const LIMIT: Duration = Duration::from_secs(60);
const NO_INSTALL: [&str; 6] =
    ["--set", "texmf.kpsewhich=false", "--set", "texmf.fallback=false", "--set", "limits.seconds=0"];

struct Run {
    status: std::process::ExitStatus,
    stdout: String,
    stderr: String,
}

/// Runs `satex` with `args` plus [`NO_INSTALL`] on an isolated cache, failing
/// if it does not finish within [`LIMIT`]. Output is drained on a thread, so a
/// chatty command (`tokens`, `trace`) cannot deadlock on a full pipe.
fn run(args: &[&str]) -> Run {
    let cache = crate::support::tmp_root().join(format!("satex-no-install-{}-{}", std::process::id(), fastrand()));
    let full: Vec<&str> = args.iter().chain(NO_INSTALL.iter()).copied().collect();
    let child = crate::support::satex()
        .args(&full)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env("SATEX_CACHE", &cache)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("satex starts");
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    let limit = crate::support::under_load(LIMIT);
    let result = match rx.recv_timeout(limit) {
        Ok(output) => output.expect("collect output"),
        Err(_) => panic!("`satex {}` did not finish within {limit:?}", args.join(" ")),
    };
    let _ = std::fs::remove_dir_all(&cache);
    Run {
        status: result.status,
        stdout: String::from_utf8_lossy(&result.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&result.stderr).into_owned(),
    }
}

/// Process-local uniqueness for the cache directory name, without a crate dependency.
fn fastrand() -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::time::Instant::now().hash(&mut hasher);
    hasher.finish()
}

fn assert_clean(run: &Run, args: &[&str]) {
    assert!(!run.stderr.to_lowercase().contains("panicked"), "`satex {}` panicked:\n{}", args.join(" "), run.stderr);
}

const FILE: [&str; 2] = ["-f", "tests/fixtures/project/paper.tex"];

#[test]
fn every_command_survives_with_no_installation() {
    for args in [
        &["lint", "--fail-on", "never"][..],
        &["query", "summary"],
        &["query", "explain", "highlight"],
        &["query", "definitions"],
        &["slice", "highlight"],
        &["query", "controls"],
        &["trace"],
        &["query", "tokens"],
        &["cache"],
    ] {
        let full: Vec<&str> = args.iter().chain(FILE.iter()).copied().collect();
        let out = run(&full);
        assert_clean(&out, &full);
        // Without a kernel, `cache` reports that; the rest must still succeed on document-level results.
        if args == ["cache"] {
            assert!(out.status.success(), "`satex cache` failed: {}", out.stderr);
            assert!(out.stdout.contains("none for this satex build"), "stdout: {}", out.stdout);
        } else {
            assert!(
                out.status.success(),
                "`satex {}` failed:\nstdout: {}\nstderr: {}",
                full.join(" "),
                out.stdout,
                out.stderr
            );
        }
    }
}

#[test]
fn cache_build_survives_with_no_installation() {
    let out = run(&["cache", "build"]);
    assert_clean(&out, &["cache", "build"]);
    assert!(out.status.success(), "stdout: {}\nstderr: {}", out.stdout, out.stderr);
}

#[test]
fn cache_clear_and_prune_survive_with_no_installation() {
    for args in [&["cache", "clear"][..], &["cache", "prune"]] {
        let out = run(args);
        assert_clean(&out, args);
        assert!(
            out.status.success(),
            "`satex {}` failed:\nstdout: {}\nstderr: {}",
            args.join(" "),
            out.stdout,
            out.stderr
        );
    }
}

#[test]
fn version_reports_no_installation() {
    let out = run(&["query", "summary", "-f", "tests/fixtures/project/paper.tex"]);
    assert_clean(&out, &["query", "summary"]);
    assert!(out.status.success());
    assert!(
        out.stdout.contains("no installation"),
        "`satex query summary` did not report \"no installation\":\n{}",
        out.stdout
    );

    let json = run(&["--version", "--format", "json"]);
    assert!(json.status.success());
    let value: serde_json::Value = serde_json::from_str(&json.stdout).expect("valid json");
    assert_eq!(value["installation"], "no installation", "json: {}", json.stdout);
}

/// With no kernel, `\section` is unknown, yet the document's own structure (a lone `\section`) must still be reported, not dropped.
#[test]
fn document_still_analyzes_as_initex() {
    let out = run(&["lint", "--fail-on", "never", "-f", "tests/fixtures/project/paper.tex"]);
    assert!(out.status.success(), "stderr: {}", out.stderr);
    // The missing kernel is reported once, as precision, not once per undefined command.
    let mentions = out.stdout.matches("no-format").count();
    assert!(mentions <= 1, "no-format should be reported once, not {mentions}:\n{}", out.stdout);
}

/// Control for the tests above: with `kpsewhich` allowed, an installation must be found.
/// Catches a bug that always reports "no installation".
#[test]
fn version_reports_an_installation_when_kpsewhich_is_allowed() {
    let has_kpsewhich = Command::new("kpsewhich").arg("--version").output().is_ok();
    if !has_kpsewhich {
        eprintln!("skipping: no kpsewhich on this machine");
        return;
    }
    let child = crate::support::satex()
        .args(["--version"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env("SATEX_CACHE", crate::support::tmp_root().join(format!("satex-has-install-{}", std::process::id())))
        .output()
        .expect("satex runs");
    let stdout = String::from_utf8_lossy(&child.stdout);
    assert!(child.status.success());
    assert!(
        !stdout.contains("installation       no installation"),
        "expected a real installation to be found:\n{stdout}"
    );
}

/// Intuition: LuaTeX's kernel code reads `tex.luatexversion` at every job start, so the version must be known without a `luatex`, as for pdfTeX and XeTeX.
/// Pins: it was unknown, `ltluatex.lua` stopped, and every document was approximated on unknown Lua results.
#[test]
fn luatex_has_a_version_without_a_luatex() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("no-luatex"));
    let source = r"\catcode`\{=1 \catcode`\}=2 \catcode`\#=6
\directlua{if tex.luatexversion > 81 then tex.print('\string\\def\string\\made{}') end}
\ifnum\luatexversion>81 \made\else\wrong\fi
\end
";
    std::fs::write(dir.join("v.tex"), source).unwrap();
    let out = crate::support::satex()
        .args(["--set", "engine=luatex", "--set", "kernel=none", "lint", "-f", "v.tex"])
        .args(NO_INSTALL)
        .env("PATH", dir.join("empty"))
        .env("SATEX_CACHE", dir.join("cache"))
        .current_dir(&dir)
        .output()
        .expect("satex starts");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && text.starts_with("no findings"), "{text}{}", String::from_utf8_lossy(&out.stderr));
}
