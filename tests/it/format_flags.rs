//! Every command honors `--format`, not just those routed through the shared renderer. `--format json`
//! must parse for every subcommand, and a format a command has no rows for (`--format dot` on `lint`)
//! must fail clearly rather than fall back to text.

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
        &["lint", "-f", SAMPLE, "--fail-on", "never"],
        &["lint", "--rules"],
        &["lint", "-f", SAMPLE, "--explain", "unguarded-recursion"],
        &["query", "summary", "-f", SAMPLE],
        &["query", "scope", "-f", SAMPLE],
        &["query", "explain", "-f", SAMPLE, "\\usepackage"],
        &["slice", "-f", SAMPLE, "\\ifdraft"],
        &["query", "controls", "-f", SAMPLE],
        &["query", "dependency-graph", "-f", SAMPLE],
        &["cache", "-f", SAMPLE],
        &["query", "tokens", "-f", SAMPLE],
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
        &["query", "tokens", "-f", SAMPLE, "--format", "sarif"],
        &["query", "tokens", "-f", SAMPLE, "--format", "dot"],
        &["query", "summary", "-f", SAMPLE, "--format", "csv"],
        &["query", "summary", "-f", SAMPLE, "--format", "sarif"],
        &["cache", "-f", SAMPLE, "--format", "markdown"],
        &["query", "dependency-graph", "-f", SAMPLE, "--format", "github"],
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
            let output = run(&[command, "-f", SAMPLE, "--format", format, "--fail-on", "never"]);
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
    let output = run(&["query", "explain", "-f", SAMPLE, "\\newcommand", "--format", "json"]);
    let rows: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    let signature = rows[0]["signature"].as_str().unwrap_or_default();
    assert!(signature.starts_with('s'), "{rows}");
}

/// Format environments (`itemize`, `\endtabular`'s pair) are no `\newenvironment`, yet `scope` names
/// them: `\X` and `\endX` are both macros.
#[test]
fn scope_names_the_format_s_environments() {
    let output = run(&["query", "scope", "-f", SAMPLE, "--format", "json"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    let tag = |name: &str| rows.iter().find(|r| r["name"] == name).map(|r| r["tag"].clone());
    for name in ["\\itemize", "\\enditemize", "\\tabular"] {
        assert_eq!(tag(name), Some(serde_json::json!("environment")), "{name}");
    }
    assert_ne!(tag("\\input"), Some(serde_json::json!("environment")));
}

/// A flag another flag would override is refused, never dropped. `--fix` with a listing (`--rules`,
/// `--explain`, `--chktex`, `--style`) printed the listing and left the file as it was, `--unsafe-fixes`
/// alone changed nothing, `--fix --diff` wrote nothing, and `--diff` printed its diff under any
/// `--format`. Each combination fails before a file is touched.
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

/// `query dependency-graph --format dot` prints one DOT graph: a note after the closing `}` (what the run could not
/// follow) made it no graph Graphviz reads.
#[test]
fn dependencies_print_nothing_after_the_graph() {
    let out = run(&["query", "dependency-graph", "-f", SAMPLE, "--format", "dot"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.trim_end().ends_with('}'), "{text}");
}

/// Intuition: `--stats` is where a user looks for why a run was slow, so its headline is the whole
/// command's time with the phases named, not the analysis alone (a lint that took 26 s showed
/// 0.07 s). `--stats-json` must call a run incomplete exactly when the text does: both read one
/// coverage value (it said `"stopped": null` beside "incomplete: limits.steps ... stopped the run").
#[test]
fn the_stats_headline_is_the_whole_command_and_json_agrees_with_the_verdict() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-stats-headline"));
    let doc = "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
    std::fs::write(dir.join("main.tex"), doc).unwrap();
    let out = crate::support::satex()
        .env("SATEX_CACHE", dir.join("cache"))
        .args(["lint", "-f", "main.tex", "--stats", "--stats-json", "--set", "limits.steps=2000"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let (said, text) = (String::from_utf8_lossy(&out.stderr), String::from_utf8_lossy(&out.stdout));
    let headline = said.lines().find(|l| l.contains("(run ")).unwrap_or_else(|| panic!("no phases in\n{said}"));
    assert!(headline.contains("lint ") && headline.contains("write "), "{headline}");
    let json: serde_json::Value =
        serde_json::from_str(said.lines().rev().find(|l| l.starts_with('{')).unwrap()).unwrap();
    let total: f64 = headline.split('s').next().unwrap().trim().parse().unwrap();
    // the headline is rounded to milliseconds
    assert!(total >= json["phases_ms"]["lint"].as_f64().unwrap_or(0.0) / 1000.0 - 0.001, "{headline}");
    assert!(text.contains("incomplete"), "the fixture must end incomplete\n{text}");
    assert!(json["stopped"].is_string(), "text says incomplete, json {}", json["stopped"]);
}

/// Intuition: the per-line step counts and paths exist only where the run was counted (`--stats`).
/// A run without them (served from the stored run, or `--stats-json` alone) must say so in
/// `--stats-json` (`"counted": false`) instead of showing a phase table that looks complete, and a
/// counted run says `true` and prints its hot lines.
#[test]
fn stats_json_says_whether_the_run_was_counted() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-stats-counted"));
    std::fs::write(dir.join("main.tex"), "\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n").unwrap();
    let run = |flags: &[&str]| {
        let out = crate::support::satex()
            .env("SATEX_CACHE", dir.join("cache"))
            .args(["lint", "-f", "main.tex", "--stats-json"])
            .args(flags)
            .current_dir(&dir)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        let json = said.lines().rev().find(|l| l.starts_with('{')).map(|l| serde_json::from_str(l).unwrap());
        (said, json.unwrap_or(serde_json::Value::Null))
    };
    // a plain run stores; the next is served from it and counted nothing
    run(&[]);
    let (said, json) = run(&[]);
    assert_eq!(json["counted"], false, "{said}");
    // `--stats` is served too (document_cache::stats_is_served_from_the_stored_run) and says how to count
    let (said, json) = run(&["--stats"]);
    assert_eq!(json["counted"], false, "{said}");
    assert!(said.contains("cache.document=false"), "{said}");
    // a run that steps counts: its hot lines are there
    let (said, json) = run(&["--stats", "--set", "cache.document=false"]);
    assert_eq!(json["counted"], true, "{said}");
    assert!(said.contains("hot steps"), "{said}");
}
