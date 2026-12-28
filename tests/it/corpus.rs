use satex::analysis::facts::Code;
use std::path::{Path, PathBuf};
use std::process::Command;

use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, Load};

fn texmf() -> Option<PathBuf> {
    let output = Command::new("kpsewhich").arg("-var-value=TEXMFDIST").output().ok()?;
    let path = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim().to_string());
    path.is_dir().then_some(path)
}

fn sample(directory: &Path, extension: &str, count: usize) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = walkdir::WalkDir::new(directory)
        .max_depth(4)
        .into_iter()
        .flatten()
        .map(|entry| entry.path().to_path_buf())
        .filter(|path| path.extension().is_some_and(|e| e == extension))
        .collect();
    found.sort();
    found.truncate(count);
    found
}

fn analyze(path: &Path) -> Option<Analysis> {
    let source = std::fs::read_to_string(path).ok()?;
    let cfg = Config {
        load: Load { packages: false, classes: false, inputs: false, ..Default::default() },
        limits: satex::project::config::Limits { steps: 2_000_000, ..crate::support::config().limits },
        ..crate::support::config()
    };
    Some(Machine::analyze(&source, Some(path), &cfg))
}

fn check(paths: &[PathBuf]) {
    for path in paths {
        let Some(analysis) = analyze(path) else { continue };
        if analysis.exhausted {
            assert!(
                analysis
                    .facts
                    .diagnostics
                    .iter()
                    .any(|d| d.severity == satex::analysis::facts::Severity::Imprecision
                        || d.code == Code::BudgetExhausted),
                "{}: the run stopped early without saying so",
                path.display()
            );
        }
    }
}

#[test]
fn plain_tex_macro_files() {
    let Some(texmf) = texmf() else { return };
    check(&sample(&texmf.join("tex/plain"), "tex", 40));
}

fn classes_and_packages(k: usize) {
    let Some(texmf) = texmf() else { return };
    let files = [sample(&texmf.join("tex/latex"), "cls", 30), sample(&texmf.join("tex/latex"), "sty", 60)];
    check(&crate::part(files.concat(), k).collect::<Vec<_>>());
}
parts!(latex_classes_and_packages => classes_and_packages);

fn documented(k: usize) {
    let Some(texmf) = texmf() else { return };
    let files = [sample(&texmf.join("source/latex"), "dtx", 20), sample(&texmf.join("source/latex"), "ins", 20)];
    check(&crate::part(files.concat(), k).collect::<Vec<_>>());
}
parts!(documented_sources => documented);

fn generic_and_context(k: usize) {
    let Some(texmf) = texmf() else { return };
    let files = [
        sample(&texmf.join("tex/generic"), "tex", 40),
        sample(&texmf.join("tex/context"), "mkiv", 20),
        sample(&texmf.join("tex/context"), "mkxl", 20),
    ];
    check(&crate::part(files.concat(), k).collect::<Vec<_>>());
}
parts!(generic_and_context_sources => generic_and_context);
