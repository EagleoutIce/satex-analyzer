//! depp: the TeX Live packages a run reads from, named by depp's rule, held
//! against the project's dependency file.

use std::path::PathBuf;

use crate::support::installed;
use satex::analysis::machine::{Analysis, Machine};

fn project(name: &str, depends: &str) -> (PathBuf, Analysis) {
    let dir = crate::support::tmp_root().join(format!("satex-depp-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("DEPENDS.txt"), depends).unwrap();
    let path = dir.join("doc.tex");
    let source =
        "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\\includegraphics{x}\n\\end{document}\n";
    std::fs::write(&path, source).unwrap();
    let analysis = Machine::analyze(source, Some(&path), &crate::support::config());
    (dir, analysis)
}

fn codes(analysis: &Analysis, code: &str) -> Vec<String> {
    satex::linter::lint(analysis)
        .into_iter()
        .filter(|record| record["code"] == code)
        .map(|record| record["name"].as_str().unwrap_or_default().to_string())
        .collect()
}

#[test]
fn missing_and_unused_dependencies_are_reported() {
    if !installed() {
        return;
    }
    let (dir, analysis) = project("lint", "# depp\nhard latex\nhard xcolor\n");
    let depp = analysis.plugins.depp.as_ref().expect("the dependency file is read");
    assert!(depp.needed.iter().any(|n| n.package == "graphics"), "graphicx lives in tex/latex/graphics");
    // graphicx pulls in graphics-cfg, kvoptions and the rest, all missing.
    let missing = codes(&analysis, "missing-dependency");
    assert!(missing.contains(&"graphics".to_string()), "{missing:?}");
    assert!(!missing.contains(&"latex".to_string()), "{missing:?}");
    assert_eq!(codes(&analysis, "unused-dependency"), vec!["xcolor".to_string()]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_dependencies_query_names_the_texlive_package() {
    if !installed() {
        return;
    }
    let (dir, analysis) = project("query", "latex graphics\n");
    let records = satex::queries::query::run(
        &analysis,
        satex::queries::query::Query::Dependencies,
        &satex::queries::query::Filter::Always,
    );
    let graphicx = records.iter().find(|r| r["name"] == "graphicx").expect("graphicx is a dependency");
    assert_eq!(graphicx["texlive"], "graphics");
    assert!(!codes(&analysis, "missing-dependency").contains(&"graphics".to_string()));
    let row = analysis.plugins.rows().into_iter().find(|(kind, _, _)| *kind == satex::plugins::Kind::Depp);
    assert!(row.is_some_and(|(_, text, _)| text.contains("DEPENDS.txt lists 2")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_load_under_an_undecided_conditional_is_not_certain() {
    let dir = crate::support::tmp_root().join(format!("satex-depp-certain-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.tex"), "\\def\\a{}\n").unwrap();
    std::fs::write(dir.join("b.tex"), "\\def\\b{}\n").unwrap();
    let path = dir.join("doc.tex");
    let source = "\\input a\n\\ifnum\\pdfuniformdeviate2=0 \\input b \\fi\n\\bye\n";
    std::fs::write(&path, source).unwrap();
    let analysis = Machine::analyze(source, Some(&path), &crate::support::config());
    let records = satex::queries::query::run(
        &analysis,
        satex::queries::query::Query::Dependencies,
        &satex::queries::query::Filter::Always,
    );
    let certain = |name: &str| records.iter().find(|r| r["name"] == name).map(|r| r["certain"].clone());
    assert_eq!(certain("a"), Some(true.into()), "{records:?}");
    assert_eq!(certain("b"), Some(false.into()), "{records:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_distribution_query_lists_the_indexed_directories() {
    if !installed() {
        return;
    }
    let (dir, analysis) = project("dirs", "");
    let records = satex::queries::query::run(
        &analysis,
        satex::queries::query::Query::Distribution,
        &satex::queries::query::Filter::Always,
    );
    let graphics =
        records.iter().find(|r| r.get("kind").is_some_and(|k| k == "directory") && r["name"] == "tex/latex/graphics");
    // graphics.sty and graphicx.sty at least
    assert!(graphics.is_some_and(|r| r["count"].as_u64() >= Some(2)), "{graphics:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Intuition: the document's depp option names the dependency file, so it may name any file of
/// the user's. `--fix` edits it in the document's folder only, links resolved, and says so
/// otherwise. Pins: nothing tested that a fix stays inside, and the finding gave no reason.
#[test]
fn a_dependency_file_outside_the_documents_folder_is_left_alone() {
    if !installed() {
        return;
    }
    let root = crate::support::scratch_dir(crate::support::tmp_root().join("satex-depp-outside"));
    let dir = root.join("project");
    std::fs::create_dir_all(&dir).unwrap();
    let outside = root.join("outside.txt");
    // where depp is not installed its options would stay unread
    std::fs::write(dir.join("depp.sty"), "\\ProvidesPackage{depp}\n\\DeclareOption*{}\n\\ProcessOptions\\relax\n")
        .unwrap();
    let fixed = |name: &str| {
        std::fs::write(&outside, "hard latex\n").unwrap();
        let text = format!(
            "\\documentclass{{article}}\n\\usepackage[dependency-file={name}]{{depp}}\n\\usepackage{{graphicx}}\n\\begin{{document}}x\\end{{document}}\n"
        );
        std::fs::write(dir.join("doc.tex"), text).unwrap();
        let out = crate::support::satex()
            .args(["lint", "-f", "doc.tex", "--fix", "--filter", "code=missing-dependency"])
            .current_dir(&dir)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr)
    };
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, dir.join("link.txt")).unwrap();
    let links = cfg!(unix).then(|| "link.txt".to_string());
    for name in ["../outside.txt".to_string(), crate::support::tex_path(&outside)].into_iter().chain(links) {
        // (the terminal's width wraps the hint wherever the path's length puts it)
        let said = fixed(&name).split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(said.contains("it is not in the document's folder"), "{name}: {said}");
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "hard latex\n", "{name}");
    }
    std::fs::write(dir.join("inside.txt"), "hard latex\n").unwrap();
    fixed("inside.txt");
    assert!(std::fs::read_to_string(dir.join("inside.txt")).unwrap().contains("graphics"), "its own is edited");
}

/// Intuition: depp rewrites its file in each TeX run, the user's file is the one `--fix` edits: a package
/// is added once. Pins: the build's version hid the edit, so each round of fixes added every package again.
#[test]
fn a_missing_package_is_added_once() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-depp-once"));
    std::fs::write(dir.join("DEPENDS.txt"), "hard latex\n").unwrap();
    std::fs::write(
        dir.join("doc.tex"),
        "\\documentclass{article}\n\\usepackage{depp}\n\\usepackage{graphicx}\n\\begin{document}x\\end{document}\n",
    )
    .unwrap();
    let out = crate::support::satex()
        .args(["lint", "-f", "doc.tex", "--fix", "--filter", "code=missing-dependency"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let text = std::fs::read_to_string(dir.join("DEPENDS.txt")).unwrap();
    let mut lines: Vec<&str> = text.lines().collect();
    assert!(lines.contains(&"hard graphics"), "{text}\n{}", String::from_utf8_lossy(&out.stderr));
    let all = lines.len();
    lines.sort_unstable();
    lines.dedup();
    assert_eq!(lines.len(), all, "{text}");
}

/// Intuition: in a dependency file, the lines from `package NAME` on belong to another package.
/// Pins: `--fix` appended the document's missing package at the end of the file, under that one.
#[test]
fn a_missing_package_is_added_before_another_packages_lines() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-depp-sections"));
    std::fs::write(dir.join("DEPENDS.txt"), "hard latex\npackage other\nhard foo\n").unwrap();
    std::fs::write(
        dir.join("doc.tex"),
        "\\documentclass{article}\n\\usepackage{depp}\n\\usepackage{graphicx}\n\\begin{document}x\\end{document}\n",
    )
    .unwrap();
    let out = crate::support::satex()
        .args(["lint", "-f", "doc.tex", "--fix", "--filter", "code=missing-dependency"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let text = std::fs::read_to_string(dir.join("DEPENDS.txt")).unwrap();
    let (own, other) = text.split_once("package other").unwrap();
    assert!(own.contains("hard graphics\n"), "{text}\n{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(other, "\nhard foo\n", "{text}");
}
