//! The basics that must never crash, hang or stall: `satex lint` over everything the repository ships as an
//! example, in a bundle-only distribution, and in every output format. The wasm counterpart is
//! doc/site/e2e/smoke.mjs (the same documents through the page's engine).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};

/// Far above what one example needs, far below a hang.
const LIMIT: Duration = Duration::from_secs(120);

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn drain(mut pipe: impl Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        bytes
    })
}

/// `satex args` in `dir`, killed past `limit` (scaled by the machine's load). The pipes are drained by
/// threads, so a chatty run cannot block on a full pipe.
fn bounded(dir: &Path, args: &[&str], limit: Duration) -> Output {
    let (start, limit) = (Instant::now(), crate::support::under_load(limit));
    let mut child = crate::support::satex()
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("satex starts");
    let (out, err) = (drain(child.stdout.take().unwrap()), drain(child.stderr.take().unwrap()));
    loop {
        if let Some(status) = child.try_wait().expect("satex runs") {
            return Output { status, stdout: out.join().unwrap(), stderr: err.join().unwrap() };
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            panic!("`satex {}` did not finish within {limit:?}", args.join(" "));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A verdict is exit 0 (no findings) or 1 (findings): 101 is a panic, no code a signal.
fn assert_verdict(what: &str, out: &Output) {
    let code = out.status.code();
    assert!(
        matches!(code, Some(0 | 1)),
        "{what} ended with {code:?}:\n{}",
        String::from_utf8_lossy(&out.stderr).lines().rev().take(8).collect::<Vec<_>>().join("\n")
    );
}

/// Every `.tex` file below `dir` (the project the site and the action ship), in a stable order.
fn tex_files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).expect("a directory").flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(tex_files(&path));
        } else if path.extension().is_some_and(|e| e == "tex") {
            found.push(path);
        }
    }
    found.sort();
    found
}

/// Part `k` of the shipped examples (the site's, the action's), each linted in a copy of its folder so no
/// run writes into the repository: a verdict within the bound, no panic, no abort.
fn examples_never_crash(k: usize) {
    crate::support::warm_suite_kernel();
    let shipped = ["doc/site/examples", "tests/fixtures/action"].map(|d| manifest().join(d));
    let all: Vec<PathBuf> = shipped.iter().flat_map(|d| tex_files(d)).collect();
    assert!(all.len() >= 10, "the shipped examples went missing: {all:?}");
    for file in crate::part(all, k) {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("fundamentals-{name}")));
        for sibling in std::fs::read_dir(file.parent().unwrap()).unwrap().flatten().filter(|e| e.path().is_file()) {
            std::fs::copy(sibling.path(), dir.join(sibling.file_name())).unwrap();
        }
        let out = bounded(&dir, &["lint", "-f", &name, "--set", "limits.seconds=0"], LIMIT);
        assert_verdict(&format!("`satex lint {}`", file.display()), &out);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
// Intuition: the examples are what a visitor sees first, so a panic, an abort or a hang on any of
// them is the worst failure the product has. Guards the whole shipped set, split over the test threads.
parts!(shipped_examples_lint_to_a_verdict => examples_never_crash);

/// Intuition: a distribution that is only a bundle (the playground's: its fetched files, no `kpsewhich`,
/// no fallback to a system TeX, no kernel to interpret) must still lint a real thesis-sized example to a
/// verdict without building a kernel. A rule's sub-run or probe that reaches for a kernel it was not given
/// is what stalled every playground edit: it builds a XeTeX kernel inline.
#[test]
fn a_bundle_only_distribution_builds_no_kernel() {
    for name in ["thesis.tex", "slides.tex"] {
        let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("fundamentals-bundle-{name}")));
        let examples = manifest().join("doc/site/examples");
        for file in [name, "refs.bib"] {
            std::fs::copy(examples.join(file), dir.join(file)).unwrap();
        }
        std::fs::create_dir_all(dir.join("texmf")).unwrap();
        let out = bounded(
            &dir,
            &[
                "-vv",
                "--set",
                "kernel=none",
                "--set",
                "texmf.bundle=texmf",
                "--set",
                "texmf.kpsewhich=false",
                "--set",
                "texmf.fallback=false",
                "--set",
                "limits.seconds=0",
                "lint",
                "-f",
                name,
            ],
            LIMIT,
        );
        assert_verdict(&format!("a bundle-only lint of {name}"), &out);
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(!said.contains("building kernel cache"), "{name} built a kernel:\n{said}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Intuition: where kernels come only with a bundle (the browser playground, `cache.kernel_build` off), a
/// run that misses its kernel cache must not build it inline: minutes in the browser, and every edit waits
/// on it. It goes on with what the kernel defines unknown, so no kernel command is reported undefined, and
/// says once that it is incomplete. Its kept result must not outlive the miss: once the cache is there
/// (a bundle fetched), the next run reads the kernel. Pins the rule sub-runs under another engine (the
/// TU glyph table's XeTeX run) that stalled the playground, and leapyear.tex's plain kernel.
#[test]
fn a_run_that_may_not_build_its_kernel_goes_on_without_it() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("fundamentals-no-kernel-build"));
    let source = "\\documentclass{article}\n\\begin{document}\n\\section{A}\\label{a}\\ref{a}\n\\end{document}\n";
    std::fs::write(dir.join("doc.tex"), source).unwrap();
    let cache = dir.join("cache");
    let set = format!("cache.dir={}", cache.display());
    let lint = || {
        let args =
            ["--set", &set, "--set", "cache.kernel_build=false", "--set", "limits.seconds=0", "lint", "-f", "doc.tex"];
        let out = bounded(&dir, &args, LIMIT);
        assert_verdict("a lint that may not build its kernel", &out);
        let (said, err) = (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr));
        assert!(!err.contains("building kernel cache"), "it built a kernel:\n{err}");
        said
    };
    let said = lint();
    assert_eq!(said.matches("kernel-not-cached").count(), 1, "said once:\n{said}");
    assert!(!said.contains("undefined-control-sequence"), "a kernel command was reported undefined:\n{said}");
    let mut cfg = crate::support::discover(&dir);
    cfg.cache.dir = Some(cache);
    crate::support::seed_kernel(&cfg);
    let said = lint();
    assert!(!said.contains("kernel-not-cached"), "the kept run without a kernel was served:\n{said}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Intuition: the four output formats are four renderers over one set of findings. Each must end with a
/// verdict on a document with a finding, carry that finding (JSON and SARIF are parsed and read by rule code). A renderer
/// that panics on a position or an empty field is found here, not by the first user of that format.
#[test]
fn every_lint_format_reports_the_finding() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("fundamentals-formats"));
    std::fs::write(
        dir.join("doc.tex"),
        "\\documentclass{article}\n\\begin{document}\n\\satexformatundefined\n\\end{document}\n",
    )
    .unwrap();
    for format in ["text", "json", "sarif", "github"] {
        let out = bounded(&dir, &["lint", "-f", "doc.tex", "--format", format, "--set", "limits.seconds=0"], LIMIT);
        assert_verdict(&format!("lint --format {format}"), &out);
        let said = String::from_utf8_lossy(&out.stdout);
        // the machine formats are read as data: the finding's code, not its wording
        let code = "undefined-control-sequence";
        let found = match format {
            "json" => serde_json::from_str::<serde_json::Value>(&said)
                .unwrap_or_else(|e| panic!("json: {e}\n{said}"))
                .as_array()
                .is_some_and(|rows| rows.iter().any(|r| r["code"] == code)),
            // a result names its rule by id, the driver's rule table gives the id its name
            "sarif" => {
                let doc =
                    serde_json::from_str::<serde_json::Value>(&said).unwrap_or_else(|e| panic!("sarif: {e}\n{said}"));
                let run = &doc["runs"][0];
                let ids: Vec<&serde_json::Value> = run["tool"]["driver"]["rules"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|rule| rule["name"] == code)
                    .map(|rule| &rule["id"])
                    .collect();
                run["results"].as_array().is_some_and(|rows| rows.iter().any(|r| ids.contains(&&r["ruleId"])))
            }
            // the line formats are the contract themselves: an annotation command, a report
            "github" => said.lines().any(|l| l.starts_with("::error") || l.starts_with("::warning")),
            _ => !said.trim().is_empty(),
        };
        assert!(found, "{format} lost the finding:\n{said}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
