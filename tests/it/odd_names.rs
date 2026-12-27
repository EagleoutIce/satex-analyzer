//! No ending decides what a file is: a chapter and macro files of any name are read, linted, searched for clones,
//! discovered and taken from an archive as `.tex` ones are. The search facts are pdfTeX's.

use std::path::{Path, PathBuf};

use satex::analysis::machine::{Analysis, Machine};
use satex::plugins::discovery;
use satex::project::archive;
use satex::project::config::{Config, Load};

fn config() -> Config {
    Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() }
}

/// A project of `files` in a folder of its own.
fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-names-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (file, text) in files {
        std::fs::write(dir.join(file), text).unwrap();
    }
    dir
}

fn analyze(dir: &Path) -> Analysis {
    let main = dir.join("main.tex");
    Machine::analyze(&std::fs::read_to_string(&main).unwrap(), Some(&main), &config())
}

/// The book with its chapter and macros under the names `chapter` and `macros`.
fn book(chapter: &str, macros: &str) -> PathBuf {
    let figure = |width: &str, image: &str, caption: &str| {
        format!(
            "\\begin{{figure}}[ht]\\centering\\includegraphics[width={width}\\linewidth]{{example-image-{image}}}\
             \\caption{{{caption} results}}\\label{{fig:{image}}}\\end{{figure}}\n"
        )
    };
    let figures = [figure(".8", "a", "Alpha"), figure(".7", "b", "Beta"), figure(".6", "c", "Gamma")].concat();
    let main = format!(
        "\\documentclass{{article}}\n\\usepackage{{graphicx}}\n\\input{{{macros}}}\n\\begin{{document}}\n\
         \\input{{{chapter}}}\n\\used\n\\end{{document}}\n"
    );
    let helpers = "\\newcommand\\used{used}\n\\newcommand\\unused{unused}\n";
    project(chapter, &[("main.tex", &main), (chapter, &figures), (macros, helpers)])
}

/// Every finding as its rule, file (by role) and line.
fn findings(analysis: &Analysis, chapter: &str, macros: &str) -> Vec<String> {
    let mut all: Vec<String> = satex::linter::lint(analysis)
        .into_iter()
        .map(|r| {
            let at = format!("{}:{}:{}", r["code"], r["file"], r["line"]);
            at.replace(chapter, "CHAPTER").replace(macros, "MACROS")
        })
        .collect();
    all.sort();
    all
}

#[test]
fn a_chapter_and_macros_of_any_name_are_analyzed_as_tex_ones() {
    let usual = book("chap.tex", "mac.tex");
    let odd = book("chap.foo", "mac.q7");
    let expected = findings(&analyze(&usual), "chap.tex", "mac.tex");
    assert!(expected.iter().any(|f| f.contains("clones") && f.contains("CHAPTER")), "{expected:?}");
    assert!(expected.iter().any(|f| f.contains("unused") && f.contains("MACROS")), "{expected:?}");
    assert_eq!(findings(&analyze(&odd), "chap.foo", "mac.q7"), expected);
    for dir in [&usual, &odd] {
        let found = discovery::scan_in(dir, &config(), false);
        assert_eq!((found.documents.len(), found.inputs.len()), (1, 2), "{found:?}");
        let package = archive::open(dir, &config()).unwrap().unwrap();
        assert_eq!(package.roots, [dir.join("main.tex")]);
        assert!(package.dirs.contains(dir));
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// A folder scan puts a source of a listed ending by what it says, and lists no other file nothing names.
#[test]
fn a_folder_scan_reads_what_files_say() {
    let dir = project(
        "said",
        &[
            ("main.tex", "\\documentclass{article}\\begin{document}\\input{own.q7}\\end{document}\n"),
            ("own.q7", "\\ProvidesPackage{own}\n\\input{deeper.q8}\n"),
            ("deeper.q8", "text\n"),
            ("notes.txt", "\\documentclass{article}\n"),
        ],
    );
    let found = discovery::scan_in(&dir, &config(), false);
    assert_eq!(found.documents, [dir.join("main.tex")]);
    assert_eq!(found.packages, [dir.join("own.q7")]);
    assert_eq!(found.inputs, [dir.join("deeper.q8")]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// pdfTeX: `\input x` tries `x.tex`, then `x`, never an installed `x.sty`; a name with an ending reads that file,
/// else that name with `.tex`.
#[test]
fn input_searches_as_the_engine_does() {
    let reads = |name: &str, body: &str, files: &[(&str, &str)]| -> Vec<String> {
        let main = format!("\\documentclass{{article}}\\begin{{document}}{body}\\end{{document}}\n");
        let mut all = vec![("main.tex", main.as_str())];
        all.extend_from_slice(files);
        let dir = project(name, &all);
        let analysis = analyze(&dir);
        let read = analysis.files.iter().filter_map(|f| Path::new(&f.path).strip_prefix(&dir).ok());
        let mut read: Vec<String> =
            read.map(|p| p.to_string_lossy().into_owned()).filter(|p| files.iter().any(|(f, _)| f == p)).collect();
        read.sort();
        let _ = std::fs::remove_dir_all(&dir);
        read
    };
    assert_eq!(reads("both", "\\input x ", &[("x.tex", "a"), ("x", "b")]), ["x.tex"]);
    assert_eq!(reads("bare", "\\input x ", &[("x", "b")]), ["x"]);
    assert_eq!(reads("whole", "\\input{odd.xyz}", &[("odd.xyz", "a")]), ["odd.xyz"]);
    assert_eq!(reads("added", "\\input odd2.xyz ", &[("odd2.xyz.tex", "a")]), ["odd2.xyz.tex"]);
    assert_eq!(reads("sty", "\\input{x.sty}", &[("x.sty", "a"), ("x.sty.tex", "b")]), ["x.sty"]);

    // `array` is installed as `array.sty` alone
    let main = "\\documentclass{article}\\begin{document}\\input array \\end{document}\n";
    let dir = project("installed", &[("main.tex", main)]);
    let analysis = analyze(&dir);
    assert!(!analysis.files.iter().any(|f| f.path.ends_with("array.sty")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A scan reads what documents input below its folder, a name without an ending too, and watches what it read.
#[test]
fn a_scan_follows_loads_inside_its_folder_and_watches_them() {
    let outer = project("outer", &[("secret.q7", "text\n")]);
    let absolute = outer.join("secret.q7").display().to_string();
    let main =
        format!("\\documentclass{{article}}\\begin{{document}}\\input{{{absolute}}}\\input{{body}}\\end{{document}}\n");
    let dir = outer.join("project");
    std::fs::create_dir_all(&dir).unwrap();
    for (file, text) in [("main.tex", main.as_str()), ("body", "text\n"), ("own.sty", "\\input{../secret.q7}\n")] {
        std::fs::write(dir.join(file), text).unwrap();
    }
    let found = discovery::scan_in(&dir, &config(), false);
    assert_eq!(found.inputs, [dir.join("body")]);
    let (watched, _) = discovery::surroundings(&dir, &config());
    for file in ["main.tex", "body", "own.sty"] {
        assert!(watched.contains(&dir.join(file)), "{file}: {watched:?}");
    }
    let _ = std::fs::remove_dir_all(&outer);
}

/// A file `\openin` reads is data: its repeated lines are no clones, even where their text is set.
#[test]
fn a_file_read_as_data_is_no_clone_source() {
    let line = "\\textbf{one} and \\emph{two} and \\texttt{three} make \\textsc{four} in \\textit{five}\n";
    let main = "\\documentclass{article}\\begin{document}\\newread\\data\\openin\\data=rows.q7\n\
                \\read\\data to\\first \\first\n\\read\\data to\\second \\second\n\\end{document}\n";
    let rows = line.repeat(2);
    let dir = project("data", &[("main.tex", main), ("rows.q7", &rows)]);
    let found = findings(&analyze(&dir), "rows.q7", "main.tex");
    assert!(!found.iter().any(|f| f.contains("clones")), "{found:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
