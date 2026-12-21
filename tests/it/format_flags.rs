//! Every command should honor `--format`, not just the ones that happened to
//! route through the shared renderer already: `--format json` must parse for
//! every subcommand, and a format a command has no rows for (`--format dot`
//! on `lint`, say) must fail clearly rather than silently falling back to
//! text.

use std::process::Output;

fn run(args: &[&str]) -> Output {
    crate::support::satex()
        .args(args)
        .args(["--set", "limits.seconds=0"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap_or_else(|e| panic!("failed to run satex {args:?}: {e}"))
}

const SAMPLE: &str = "tests/fixtures/project/paper.tex";

/// Every subcommand, with the flags it needs against the sample document,
/// given `--format json`: stdout must be one valid JSON value.
#[test]
fn every_command_honors_format_json() {
    let commands: &[&[&str]] = &[
        &["query", "definitions", "-f", SAMPLE],
        &["query", "--list"],
        &["trace", "-f", SAMPLE],
        &["lint", "-f", SAMPLE],
        &["lint", "--rules"],
        &["lint", "-f", SAMPLE, "--explain", "unguarded-recursion"],
        &["summary", "-f", SAMPLE],
        &["scope", "-f", SAMPLE],
        &["explain", "-f", SAMPLE, "\\usepackage"],
        &["slice", "-f", SAMPLE, "\\ifdraft"],
        &["controls", "-f", SAMPLE],
        &["dependencies", "-f", SAMPLE],
        &["cache", "-f", SAMPLE],
        &["tokens", "-f", SAMPLE],
        &["--version"],
    ];
    for args in commands {
        let mut full: Vec<&str> = args.to_vec();
        full.push("--format");
        full.push("json");
        let output = run(&full);
        assert!(output.status.success(), "{full:?} failed: {}", String::from_utf8_lossy(&output.stderr));
        let stdout = String::from_utf8_lossy(&output.stdout);
        serde_json::from_str::<serde_json::Value>(&stdout)
            .unwrap_or_else(|e| panic!("{full:?} did not print valid JSON ({e}):\n{stdout}"));
    }
}

/// A format that genuinely doesn't apply to a command errors clearly instead
/// of silently printing text (or something else) anyway.
#[test]
fn inapplicable_formats_error_clearly() {
    let cases: &[&[&str]] = &[
        &["tokens", "-f", SAMPLE, "--format", "sarif"],
        &["tokens", "-f", SAMPLE, "--format", "dot"],
        &["summary", "-f", SAMPLE, "--format", "csv"],
        &["summary", "-f", SAMPLE, "--format", "sarif"],
        &["cache", "-f", SAMPLE, "--format", "markdown"],
        &["dependencies", "-f", SAMPLE, "--format", "csv"],
        &["dependencies", "-f", SAMPLE, "--format", "github"],
        &["--version", "--format", "csv"],
        &["lint", "-f", SAMPLE, "--format", "dot"],
        &["lint", "-f", SAMPLE, "--explain", "unguarded-recursion", "--format", "csv"],
        &["slice", "-f", SAMPLE, "\\ifdraft", "--format", "dot"],
        // the cache actions print text or json, as `satex cache` does
        &["cache", "show", "--format", "csv"],
        &["cache", "prune", "--format", "markdown"],
        // a script, a protocol: no records to format
        &["completions", "bash", "--format", "json"],
        &["lsp", "--format", "json"],
    ];
    for args in cases {
        let output = run(args);
        assert!(!output.status.success(), "{args:?} unexpectedly succeeded");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("does not apply"), "{args:?}: expected a clear format error, got: {stderr}");
    }
}

/// `--format github`/`--format sarif` are for diagnostics: `lint` takes
/// them as well as `--format json` (covered above).
#[test]
fn diagnostics_formats_are_accepted_by_lint() {
    for command in ["lint"] {
        for format in ["github", "sarif"] {
            let output = run(&[command, "-f", SAMPLE, "--format", format]);
            assert!(
                output.status.success(),
                "{command} --format {format} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
}

/// `\newcommand` looks for a star (`\@star@or@long`) in front of the control
/// sequence it reads: a star wanted there is an item of its own.
#[test]
fn newcommand_takes_a_star_before_its_name() {
    let output = run(&["explain", "-f", SAMPLE, "\\newcommand", "--format", "json"]);
    let rows: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    let signature = rows[0]["signature"].as_str().unwrap_or_default();
    assert!(signature.starts_with('s'), "{rows}");
}

/// The format's environments (`itemize`, `\endtabular`'s pair) are no run's
/// `\newenvironment`, but `scope` still names them environments: `\X` and
/// `\endX` both macros.
#[test]
fn scope_names_the_format_s_environments() {
    let output = run(&["scope", "-f", SAMPLE, "--format", "json"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    let tag = |name: &str| rows.iter().find(|r| r["name"] == name).map(|r| r["tag"].clone());
    for name in ["\\itemize", "\\enditemize", "\\tabular"] {
        assert_eq!(tag(name), Some(serde_json::json!("environment")), "{name}");
    }
    assert_ne!(tag("\\input"), Some(serde_json::json!("environment")));
}

/// A flag another flag would override is refused, never dropped: `--fix` with a listing
/// (`--rules`, `--explain`, `--chktex`, `--style`) printed the listing and left the file as it
/// was, `--unsafe-fixes` alone changed nothing, `--fix --diff` wrote nothing and `--diff` printed
/// its diff under any `--format`. Each combination fails before a file is touched.
#[test]
fn lint_refuses_flags_that_would_be_ignored() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-lint-flags"));
    let file = dir.join("t.tex");
    let body = "\\documentclass{article}\n\\begin{document}\n$$ a $$\n\\end{document}\n";
    std::fs::write(&file, body).unwrap();
    let path = file.to_str().unwrap();
    for combination in [
        &["--fix", "--rules"][..],
        &["--fix", "--explain", "raised-error"],
        &["--diff", "--chktex"],
        &["--fix", "--style"],
        &["--unsafe-fixes"],
        &["--fix", "--diff"],
        &["--diff", "--format", "json"],
    ] {
        let out = run(&[&["lint", "-f", path][..], combination].concat());
        assert!(!out.status.success(), "{combination:?} succeeded: {}", String::from_utf8_lossy(&out.stdout));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), body, "{combination:?} changed the file");
    }
    assert!(run(&["lint", "-f", path, "--unsafe-fixes", "--diff"]).status.success());
}

/// `dependencies` prints one DOT graph: a note after the closing `}` (what the run could not
/// follow) made it no graph Graphviz reads.
#[test]
fn dependencies_print_nothing_after_the_graph() {
    let out = run(&["dependencies", "-f", SAMPLE]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.trim_end().ends_with('}'), "{text}");
}
