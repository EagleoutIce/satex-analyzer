use std::io::Write as _;
use std::path::Path;
use std::process::Command;

const PROMISED: [&str; 4] = ["kpsewhich", "tex", "pdftex", "pdflatex"];

/// An upper bound: some tests in these files need no program.
fn gated() -> (std::collections::BTreeSet<String>, usize) {
    let (mut programs, mut tests) = (std::collections::BTreeSet::new(), 0);
    let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/it")];
    while let Some(folder) = folders.pop() {
        for path in std::fs::read_dir(&folder).expect("the tests' folder").flatten().map(|e| e.path()) {
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|x| x == "rs") {
                let text = std::fs::read_to_string(&path).expect("a test file");
                let probed =
                    text.split("which(\"").skip(1).filter_map(|t| t.split_once("\")")).map(|(name, _)| name.into());
                let before = programs.len();
                programs.extend(probed.filter(|name: &String| name.bytes().all(|b| b.is_ascii_alphanumeric())));
                if programs.len() > before || text.contains("installed()") || text.contains("which(\"") {
                    tests += text.matches("#[test]").count();
                }
            }
        }
    }
    (programs, tests)
}

#[test]
fn the_gates_are_found() {
    let (programs, tests) = gated();
    assert!(PROMISED.iter().all(|p| programs.contains(*p)) && tests > 100, "{programs:?}, {tests} tests");
}

#[test]
fn the_promised_distribution_is_there() {
    if !std::env::var("SATEX_REQUIRE_TEX").is_ok_and(|v| v != "0") {
        return;
    }
    let missing: Vec<_> = PROMISED.iter().filter(|p| satex::project::paths::which(p).is_err()).collect();
    assert!(missing.is_empty(), "SATEX_REQUIRE_TEX is set, but these are not on PATH: {missing:?}");
    let found = Command::new("kpsewhich").arg("latex.ltx").output().expect("kpsewhich latex.ltx");
    let path = String::from_utf8_lossy(&found.stdout);
    assert!(
        found.status.success() && !path.trim().is_empty(),
        "kpsewhich runs but resolves no latex.ltx: the tree is empty, so the gated suites would all skip"
    );
}

#[test]
fn report_the_distribution_gate() {
    let (programs, tests) = gated();
    let missing: Vec<_> = programs.into_iter().filter(|p| satex::project::paths::which(p).is_err()).collect();
    let verdict = if missing.is_empty() {
        "Every program the tests look for is here.".to_string()
    } else {
        format!("Not here: {}. What needs them returned early, among {tests} tests.", missing.join(", "))
    };
    let report = format!("### Distribution gate ({})\n\n{verdict}\n", os());
    eprintln!("{report}");

    if let Some(summary) = std::env::var_os("GITHUB_STEP_SUMMARY")
        && let Ok(mut file) = std::fs::OpenOptions::new().append(true).create(true).open(summary)
    {
        let _ = file.write_all(report.as_bytes());
    }
}

fn os() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}
