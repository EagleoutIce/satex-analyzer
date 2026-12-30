//! Guards against blow-ups: small documents that combine features as theses do (`tests/fixtures/blowup`) run to
//! their end, and their counters stay near the ones recorded beside each. Counters, never seconds.
//! Renew after a change that is meant to cost more: `SATEX_RENEW_BOUNDS=1 scripts/t.sh budgets::documents`.
//! `SATEX_GATE_BIN=path` asks another satex.

use std::path::Path;
use std::process::Command;

/// The name, and what may be added to half again of the recorded count.
const COUNTERS: [(&str, u64); 4] = [("steps", 0), ("forks", 8), ("choices at one site", 2), ("body line steps", 0)];

/// The largest `satex: <what> N at file:line` of `-vv` whose place passes.
fn largest(said: &str, what: &str, keep: impl Fn(&str, usize) -> bool) -> (u64, String) {
    let row = |l: &str| {
        let (n, at) = l.strip_prefix("satex: ")?.strip_prefix(what)?.trim_start().split_once(" at ")?;
        let (file, line) = at.rsplit_once(':')?;
        keep(file, line.parse().ok()?).then(|| Some((n.parse::<u64>().ok()?, at.to_string())))?
    };
    said.lines().filter_map(row).max().unwrap_or((0, "-".into()))
}

fn check(name: &str) {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/blowup");
    let source = std::fs::read_to_string(fixtures.join(format!("{name}.tex"))).expect("the document");
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("blowup").join(name));
    if !crate::support::installed() || !crate::support::ships_what_it_loads(&dir, &source) {
        return;
    }
    std::fs::write(dir.join("main.tex"), &source).expect("the document");
    let mut command = crate::support::satex();
    if let Some(other) = std::env::var_os("SATEX_GATE_BIN") {
        let mut swapped = Command::new(other);
        swapped.envs(command.get_envs().filter_map(|(k, v)| Some((k, v?))));
        command = swapped;
    }
    // A cache of its own: what packages cost does not hang on which test ran first.
    command.env("SATEX_CACHE", crate::support::own_cache(dir.join("cache")));
    let args = ["-vv", "lint", "--no-config", "--stats-json", "--set", "limits.seconds=0", "-f", "main.tex"];
    let out = command.args(args).current_dir(&dir).output().expect("satex runs");
    let said = String::from_utf8_lossy(&out.stderr);
    let stats = said.lines().rfind(|l| l.starts_with('{')).unwrap_or_else(|| panic!("{name}: no stats: {said}"));
    let stats: serde_json::Value = serde_json::from_str(stats).expect("--stats-json");
    let complete = stats["stopped"].is_null() && stats["exhausted"] == false && stats["limits_hit"] == 0;
    let found = String::from_utf8_lossy(&out.stdout);
    assert!(complete && out.status.success(), "{name}: not run to its end: {}\n{found}", stats["stopped"]);

    let count = |key: &str| stats[key].as_u64().unwrap_or_else(|| panic!("{name}: no {key}"));
    let begin = 1 + source.lines().position(|l| l.starts_with(r"\begin{document}")).expect("a body");
    let (line, line_at) = largest(&said, "line steps", |file, line| file == "main.tex" && line > begin);
    let (choices, choices_at) = largest(&said, "choices", |_, _| true);
    assert!(line > 0, "{name}: `-vv` told no line steps");
    let now = [count("steps") - count("load_steps"), count("forks"), choices, line];

    let record = fixtures.join(format!("{name}.bounds"));
    if std::env::var_os("SATEX_RENEW_BOUNDS").is_some() {
        std::fs::write(record, now.map(|n| n.to_string()).join(" ") + "\n").expect("the bounds");
        return;
    }
    let before = std::fs::read_to_string(&record).unwrap_or_else(|e| panic!("{}: {e}", record.display()));
    let before: Vec<u64> = before.split_whitespace().map(|n| n.parse().expect("a count")).collect();
    assert_eq!(before.len(), COUNTERS.len(), "{name}: bounds to renew");
    let grown: Vec<String> = (COUNTERS.iter().zip(before).zip(now))
        .filter(|(((_, slack), before), now)| *now > before * 3 / 2 + slack)
        .map(|(((what, _), before), now)| format!("{name}: {what} {before} -> {now}"))
        .collect();
    let text = line_at.rsplit_once(':').and_then(|(_, l)| source.lines().nth(l.parse::<usize>().ok()? - 1));
    assert!(
        grown.is_empty(),
        "{}\n  most choices at {choices_at}\n  heaviest body line {line_at}: {}\n  meant to cost more: SATEX_RENEW_BOUNDS=1",
        grown.join("\n"),
        text.unwrap_or_default()
    );
}

macro_rules! documents {
    ($($test:ident: $file:literal),*) => {$(
        #[test]
        fn $test() {
            check($file);
        }
    )*};
}

documents!(
    fit_around_ragged_boxes: "fit-ragged",
    fit_around_justified_boxes: "fit-justified",
    compared_box_heights: "box-heights",
    formulas_that_stretch_in_boxes: "math-stretch",
    tables_of_measured_columns: "tables",
    footnotes_and_margin_notes: "notes",
    references_over_build_runs: "refs",
    a_bibliography: "biblatex",
    listings: "listings",
    expl3_loops: "expl3-loops",
    a_plot_in_a_figure: "pgfplots",
    floats_and_wrapped_figures: "floats",
    first_math_alphabets_in_nodes: "math-alphabet",
    a_first_math_alphabet_in_a_diagram: "tikz-cd",
    hyphens_inside_ligatures: "ligatures",
    nodes_of_a_set_width_in_lualatex: "lua-nodes"
);
