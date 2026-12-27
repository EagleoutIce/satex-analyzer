//! satex must survive any TeX it is pointed at.
//!
//! The corpus is the installation: plain TeX macros, LaTeX classes and packages,
//! documented sources, expl3 code and ConTeXt modules. Each file is analyzed with
//! a bounded budget. The run must end without panicking and report what it gave
//! up on, never silently produce nothing.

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

/// The first `count` files with this extension under `directory`, in a fixed
/// order so a failure names the same file on every machine.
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

/// A run bounded tightly enough that the whole corpus stays quick: the point
/// is that satex copes, not that it reads every file to the end.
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
        // Whatever it could not follow, it says so: a run that stops early
        // carries an imprecision, never silence.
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

/// Part `k` of the sampled LaTeX classes and packages.
fn classes_and_packages(k: usize) {
    let Some(texmf) = texmf() else { return };
    let files = [sample(&texmf.join("tex/latex"), "cls", 30), sample(&texmf.join("tex/latex"), "sty", 60)];
    check(&crate::part(files.concat(), k).collect::<Vec<_>>());
}
parts!(latex_classes_and_packages => classes_and_packages);

/// Part `k` of the sampled documented sources.
fn documented(k: usize) {
    let Some(texmf) = texmf() else { return };
    let files = [sample(&texmf.join("source/latex"), "dtx", 20), sample(&texmf.join("source/latex"), "ins", 20)];
    check(&crate::part(files.concat(), k).collect::<Vec<_>>());
}
parts!(documented_sources => documented);

/// Part `k` of the sampled generic and ConTeXt sources.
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
