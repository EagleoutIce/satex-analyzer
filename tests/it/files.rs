//! What a document reads outside its project and writes for another program to run (src/linter/files.rs).

use satex::analysis::machine::Machine;
use satex::project::config::{Config, Load};

/// The `foreign-read` and `runnable-write` findings as code, line and message of a document with `body` in
/// `project/`, beside which `outside/` holds `secret`, `.netrc` and `shared.tex`.
fn found(name: &str, body: &str) -> Vec<(String, u64, String)> {
    let root = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-files-{name}")));
    let (project, outside) = (root.join("project"), root.join("outside"));
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    for (file, text) in [("secret", "key\n"), (".netrc", "key\n"), ("shared.tex", "shared\n")] {
        std::fs::write(outside.join(file), text).unwrap();
    }
    std::fs::write(project.join("own"), "own\n").unwrap();
    let body = body.replace("OUTSIDE", &outside.display().to_string());
    let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    let main = project.join("main.tex");
    std::fs::write(&main, &source).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(&source, Some(&main), &cfg);
    let text = |r: &satex::queries::query::Record, k: &str| r[k].as_str().unwrap_or_default().to_string();
    let found = satex::linter::lint(&analysis).into_iter();
    let found = found.filter(|r| r["code"] == "foreign-read" || r["code"] == "runnable-write");
    let out = found.map(|r| (text(&r, "code"), r["line"].as_u64().unwrap_or_default(), text(&r, "message"))).collect();
    let _ = std::fs::remove_dir_all(&root);
    out
}

/// A document can put any file you can read into its PDF. However the file is named (a path, up and over, a name
/// built by a macro) and whatever reads it, the run opened it. Pins such reads going unreported.
#[test]
fn a_read_outside_the_project_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let reads = [
        ("absolute", "x\n\\input{OUTSIDE/secret}"),
        ("relative", "x\n\\input{../outside/.netrc}"),
        ("stream", "\\newread\\f\n\\openin\\f=../outside/secret \\read\\f to\\line \\line"),
        ("built", "\\def\\a{sec}\\def\\b{ret}\n\\input{../outside/\\a\\b}"),
    ];
    for (name, body) in reads {
        let found = found(name, body);
        assert_eq!(found.len(), 1, "{name}: {found:?}");
        assert_eq!(found[0].0, "foreign-read", "{name}");
        assert!(found[0].2.contains("outside"), "{found:?}");
        // the line that names it, or the document's start where no line does
        assert_eq!(found[0].1, if name == "built" { 1 } else { 4 }, "{name}: {found:?}");
    }
}

/// Projects share TeX files, and everything a project or the installation holds is its own: no finding.
#[test]
fn shared_tex_files_and_own_files_are_no_foreign_read() {
    if !crate::support::installed() {
        return;
    }
    let found = found("own", "\\input{../outside/shared}\\input{own}\\input{./own}\\input{missing}");
    assert!(found.is_empty(), "{found:?}");
}

/// `latexmkrc` is Perl that the next `latexmk` runs, so a document that writes it runs a program without shell
/// escape. A data file is none.
#[test]
fn a_written_file_that_programs_run_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let write = |file: &str| {
        format!(
            "\\newwrite\\f\n\\immediate\\openout\\f={file}\\relax \\immediate\\write\\f{{x}}\\immediate\\closeout\\f"
        )
    };
    for file in ["latexmkrc", "run.sh"] {
        let found = found(&file.replace('.', "-"), &write(file));
        assert_eq!(found.iter().map(|f| (f.0.as_str(), f.1)).collect::<Vec<_>>(), [("runnable-write", 4)], "{found:?}");
    }
    let data = found("data", &write("table.dat"));
    assert!(data.is_empty(), "{data:?}");
}
