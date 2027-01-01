use satex::analysis::facts::Code;
use std::path::{Path, PathBuf};

use crate::support::{defined, installed};
use satex::analysis::facts::Severity;
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, Load};

fn fixture(name: &str) -> PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-paths-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("libs/sub")).unwrap();
    std::fs::write(dir.join("libs/sub/foolocal.sty"), "\\ProvidesPackage{foolocal}\n").unwrap();
    dir
}

fn resolves_foolocal(dir: &Path, cfg: &Config) -> bool {
    let doc = dir.join("x.tex");
    let source = "\\documentclass{article}\n\\usepackage{foolocal}\n\\begin{document}hi\\end{document}\n";
    std::fs::write(&doc, source).unwrap();
    let analysis = Machine::analyze(source, Some(&doc), cfg);
    analysis.files.iter().any(|f| f.path.ends_with("foolocal.sty"))
}

#[test]
fn latexmkrc_ensure_path_recurses_into_a_subdirectory() {
    if !installed() {
        return;
    }
    let dir = fixture("latexmkrc");
    std::fs::write(dir.join("latexmkrc"), "$pdf_mode = 1;\nensure_path('TEXINPUTS', './libs//');\n").unwrap();
    assert!(
        resolves_foolocal(
            &dir,
            &Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() }
        ),
        "ensure_path('TEXINPUTS', './libs//') should reach libs/sub/foolocal.sty"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn makefile_export_texinputs_is_read() {
    if !installed() {
        return;
    }
    let dir = fixture("makefile");
    std::fs::write(dir.join("Makefile"), "export TEXINPUTS=./libs//\nall:\n\tpdflatex x.tex\n").unwrap();
    assert!(
        resolves_foolocal(
            &dir,
            &Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() }
        ),
        "export TEXINPUTS=./libs// should reach libs/sub/foolocal.sty"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn set_paths_texinputs_reaches_a_configured_directory() {
    if !installed() {
        return;
    }
    let dir = fixture("set");
    let mut cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    cfg.set("paths.texinputs", "[\"./libs//\"]").unwrap();
    assert!(resolves_foolocal(&dir, &cfg), "--set paths.texinputs=[./libs//] should reach libs/sub/foolocal.sty");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn environment_variable_outranks_latexmkrc() {
    let dir = fixture("env");
    std::fs::write(dir.join("latexmkrc"), "ensure_path('TEXINPUTS', './other//');\n").unwrap();
    let output = crate::support::satex()
        .args(["--version", "--format", "json"])
        .current_dir(&dir)
        .env("TEXINPUTS", "./libs//")
        .output()
        .expect("satex runs");
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid json");
    let texinputs = json["paths"]
        .as_array()
        .expect("paths array")
        .iter()
        .find(|p| p["variable"] == "TEXINPUTS")
        .expect("TEXINPUTS entry");
    assert_eq!(texinputs["source"], "environment");
    let dirs: Vec<&str> = texinputs["dirs"].as_array().unwrap().iter().map(|d| d.as_str().unwrap()).collect();
    // Compared by components: the reported path is `\`-separated on Windows.
    assert!(dirs.iter().any(|d| Path::new(d).ends_with("libs/sub")), "{dirs:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn gaps(analysis: &Analysis) -> Vec<(&'static str, u32)> {
    analysis
        .facts
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Unsupported)
        .map(|d| (d.code.as_str(), d.count))
        .collect()
}

fn template_tree(name: &str) -> PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-template-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("doc")).unwrap();
    std::fs::create_dir_all(dir.join("template")).unwrap();
    std::fs::write(
        dir.join("template").join("mycls.cls"),
        "\\ProvidesClass{mycls}\n\\LoadClass{article}\n\\newif\\ifexam \\examtrue\n",
    )
    .unwrap();
    dir
}

fn analyze_in(dir: &Path, name: &str, source: &str) -> Analysis {
    let doc = dir.join("doc").join(name);
    std::fs::write(&doc, source).unwrap();
    Machine::analyze(
        source,
        Some(&doc),
        &Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() },
    )
}

#[test]
fn a_class_named_by_a_relative_path_is_read_and_defines_its_commands() {
    if !installed() {
        return;
    }
    let dir = template_tree("relative");
    let analysis = analyze_in(
        &dir,
        "a.tex",
        "\\documentclass{../template/mycls}\n\\begin{document}\n\\ifexam\\clearpage\\fi\nx\n\\end{document}\n",
    );
    let wanted = dir.join("doc").join("../template/mycls.cls");
    let read: Vec<&str> = analysis.files.iter().map(|f| f.path.as_str()).collect();
    // compared as paths: Windows spells one file with `\` and `/`
    assert!(read.iter().any(|r| std::path::Path::new(r) == wanted), "read {}, not {read:?}", wanted.display());
    assert!(defined(&analysis, "ifexam"), "the class defines \\ifexam");
    assert_eq!(gaps(&analysis), Vec::new(), "the class is read, so \\fi has its \\if");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_class_found_through_an_if_file_exists_probe_is_read() {
    if !installed() {
        return;
    }
    let dir = template_tree("probe");
    let analysis = analyze_in(
        &dir,
        "b.tex",
        "\\IfFileExists{../template/mycls.cls}{\\def\\templatepath{../template/}}{\\def\\templatepath{}}\n\
         \\documentclass{\\templatepath mycls}\n\\begin{document}\n\\ifexam\\clearpage\\fi\nx\n\\end{document}\n",
    );
    assert!(defined(&analysis, "ifexam"), "the class defines \\ifexam");
    assert_eq!(gaps(&analysis), Vec::new());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_if_file_exists_probe_that_finds_nothing_leaves_no_gap() {
    if !installed() {
        return;
    }
    let dir = template_tree("absent");
    let analysis = analyze_in(
        &dir,
        "c.tex",
        "\\documentclass{../template/mycls}\n\
         \\IfFileExists{nowhere.sty}{\\def\\found{}}{\\def\\missing{}}\n\
         \\InputIfFileExists{nowhere.sty}{}{}\n\\begin{document}\nx\n\\end{document}\n",
    );
    assert!(defined(&analysis, "missing"), "the probe took its second arm");
    assert_eq!(gaps(&analysis), Vec::new());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_class_that_cannot_be_found_is_recorded_as_a_gap() {
    if !installed() {
        return;
    }
    let dir = template_tree("missing");
    let analysis =
        analyze_in(&dir, "d.tex", "\\documentclass{../template/nosuchcls}\n\\begin{document}\nx\n\\end{document}\n");
    assert_eq!(gaps(&analysis), vec![("unresolved-class", 1)]);
    let message = analysis
        .facts
        .diagnostics
        .iter()
        .find(|d| d.code == Code::UnresolvedClass)
        .map(|d| d.message.clone())
        .unwrap_or_default();
    assert!(message.contains("nosuchcls.cls"), "{message}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_package_that_cannot_be_found_is_recorded_as_a_gap() {
    if !installed() {
        return;
    }
    let dir = template_tree("missing-package");
    let analysis = analyze_in(
        &dir,
        "e.tex",
        "\\documentclass{../template/mycls}\n\\usepackage{nosuchpkg}\n\\begin{document}\nx\n\\end{document}\n",
    );
    assert_eq!(gaps(&analysis), vec![("unresolved-package", 1)]);
    let _ = std::fs::remove_dir_all(&dir);
}

fn aux_fixture(name: &str, build_file: &str, text: &str) -> (PathBuf, Analysis) {
    let dir = crate::support::tmp_root().join(format!("satex-outdir-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("build")).unwrap();
    std::fs::write(dir.join("x.aux"), "\\relax\n\\gdef\\stalemark{1}\n").unwrap();
    std::fs::write(dir.join("build/x.aux"), "\\relax\n\\gdef\\freshmark{1}\n").unwrap();
    if !build_file.is_empty() {
        std::fs::write(dir.join(build_file), text).unwrap();
    }
    let doc = dir.join("x.tex");
    let source = "\\documentclass{article}\n\\begin{document}hi\\end{document}\n";
    std::fs::write(&doc, source).unwrap();

    let cfg = Config {
        load: satex::project::config::Load { build_files: true, ..Default::default() },
        ..crate::support::config()
    };
    let analysis = Machine::analyze(source, Some(&doc), &cfg);
    (dir, analysis)
}

fn read_aux(analysis: &Analysis) -> Vec<String> {
    analysis.files.iter().filter(|f| f.path.ends_with("x.aux")).map(|f| f.path.clone()).collect()
}

#[test]
fn latexmkrc_out_dir_makes_the_build_aux_the_one_read() {
    if !installed() {
        return;
    }
    let (dir, analysis) = aux_fixture("latexmkrc", "latexmkrc", "$out_dir = 'build';\n");
    let aux = read_aux(&analysis);
    assert!(aux.iter().any(|p| p.contains("build")) && !aux.iter().any(|p| !p.contains("build")), "{aux:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn latexmkrc_aux_dir_outranks_out_dir() {
    if !installed() {
        return;
    }
    let (dir, analysis) = aux_fixture("auxdir", "latexmkrc", "$out_dir = 'elsewhere';\n$aux_dir = 'build';\n");
    assert!(read_aux(&analysis).iter().all(|p| p.contains("build")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_build_file_left_in_the_output_directory_is_not_read() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-outdir-test-left-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("build")).unwrap();
    std::fs::write(dir.join("build/x.aux"), "\\relax\n\\gdef\\stalemark{1}\n").unwrap();
    std::fs::write(dir.join("latexmkrc"), "$aux_dir = 'build';\n").unwrap();
    let doc = dir.join("x.tex");
    let source = "\\documentclass{article}\n\\begin{document}hi\\end{document}\n";
    std::fs::write(&doc, source).unwrap();
    let analysis = Machine::analyze(source, Some(&doc), &crate::support::config());
    assert!(!read_aux(&analysis).iter().any(|p| p.contains("build")), "{:?}", read_aux(&analysis));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn makefile_output_directory_flag_is_read() {
    if !installed() {
        return;
    }
    let (dir, analysis) = aux_fixture("make", "Makefile", "all:\n\tpdflatex -output-directory=build x.tex\n");
    assert!(read_aux(&analysis).iter().all(|p| p.contains("build")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn config_output_directory_is_the_fallback() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-outdir-test-config-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("build")).unwrap();
    std::fs::write(dir.join("x.aux"), "\\relax\n").unwrap();
    std::fs::write(dir.join("build/x.aux"), "\\relax\n").unwrap();
    let doc = dir.join("x.tex");
    let source = "\\documentclass{article}\n\\begin{document}hi\\end{document}\n";
    std::fs::write(&doc, source).unwrap();
    let mut cfg = crate::support::config();
    cfg.paths.output_directory = "build".into();
    cfg.load.build_files = true;
    let analysis = Machine::analyze(source, Some(&doc), &cfg);
    assert!(read_aux(&analysis).iter().all(|p| p.contains("build")));
    let _ = std::fs::remove_dir_all(&dir);
}

fn analyze_beside(name: &str, files: &[(&str, &str)], source: &str, cfg: Config) -> Analysis {
    let dir = satex::util::TestDir::new(&format!("beside-{name}"));
    for (file, text) in files {
        std::fs::write(dir.join(file), text).unwrap();
    }
    let doc = dir.join("doc.tex");
    let source = format!("{}{source}", crate::support::PRELUDE);
    std::fs::write(&doc, &source).unwrap();
    Machine::analyze(&source, Some(&doc), &cfg)
}

/// tex.web § 526: `_` does not end a file name.
#[test]
fn a_file_name_does_not_end_at_an_underscore() {
    let cfg = Config { load: Load { inputs: true, ..crate::support::bare().load }, ..crate::support::bare() };
    let source = "\\catcode`\\_=8 \\input part_two.tex \\relax\n";
    let analysis = analyze_beside("underscore", &[("part_two.tex", "\\def\\found{}\n")], source, cfg);
    assert!(defined(&analysis, "found"), "part_two.tex is read");
}

#[test]
fn a_shell_escape_conversion_makes_its_output_file() {
    let probe = "\\immediate\\write18{PROG --outfile=out.pdf in.eps}\n\
                 \\expandafter\\ifx\\expandafter\\relax\\pdffilesize{out.pdf}\\relax\\def\\missing{}\\else\\def\\made{}\\fi\n";
    for (name, program, input, made) in [
        ("restricted", "repstopdf", true, true),
        ("no-input", "repstopdf", false, false),
        ("not-allowed", "epstopdf", true, false),
    ] {
        let files: &[(&str, &str)] = if input { &[("in.eps", "%!PS\n")] } else { &[] };
        let analysis = analyze_beside(name, files, &probe.replace("PROG", program), crate::support::bare());
        assert_eq!((defined(&analysis, "made"), defined(&analysis, "missing")), (made, !made), "{name}");
    }
}

#[test]
fn the_newer_of_two_files_is_known_by_their_dates() {
    let probe = "\\ifnum\\pdfstrcmp{\\pdffilemoddate{a.eps}}{\\pdffilemoddate{b.pdf}}>0 \\def\\newer{}\\else\\def\\older{}\\fi\n";
    let day = std::time::Duration::from_secs(24 * 60 * 60);
    let now = std::time::SystemTime::now();
    for (name, eps_at, newer) in [("newer", now - day, true), ("older", now - 3 * day, false)] {
        let dir = satex::util::TestDir::new(&format!("dated-{name}"));
        for (file, at) in [("a.eps", eps_at), ("b.pdf", now - 2 * day)] {
            std::fs::write(dir.join(file), "%!\n").unwrap();
            std::fs::File::options().write(true).open(dir.join(file)).unwrap().set_modified(at).unwrap();
        }
        let doc = dir.join("doc.tex");
        let source = format!("{}{probe}", crate::support::PRELUDE);
        std::fs::write(&doc, &source).unwrap();
        let analysis = Machine::analyze(&source, Some(&doc), &crate::support::bare());
        assert_eq!((defined(&analysis, "newer"), defined(&analysis, "older")), (newer, !newer), "{name}");
    }
}

#[test]
fn a_file_a_program_of_the_run_wrote_is_no_document_code() {
    let root =
        crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-built-{}", std::process::id())));
    let doc = root.join("doc");
    for dir in ["doc/made", "doc/sub", "texmf"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    let lib = "\\immediate\\write18{tool --outfile=gen.tex}\n\\immediate\\write18{tool}\n\\input made/style\n";
    for (file, text) in [
        ("texmf/lib.tex", lib),
        ("doc/mine.tex", "\\def\\mine{}\n"),
        ("doc/made/style.tex", "\\def\\style{}\n"),
        ("doc/gen.tex", "\\def\\gen{}\n"),
        ("doc/sub/gen.tex", "\\def\\sub{}\n"),
    ] {
        std::fs::write(root.join(file), text).unwrap();
    }
    let source = format!(
        "{}\\input mine\n\\input ../texmf/lib\n\\input sub/gen\n\\input gen\n\\relax\n",
        crate::support::PRELUDE
    );
    let shell = Some(satex::project::config::ShellEscape::Full);
    let cfg = Config {
        shell_escape: shell,
        load: Load { inputs: true, ..crate::support::bare().load },
        ..crate::support::bare()
    };
    let main = doc.join("doc.tex");
    std::fs::write(&main, &source).unwrap();
    let analysis = Machine::analyze(&source, Some(&main), &cfg);
    let _ = std::fs::remove_dir_all(&root);
    for name in ["mine", "style", "gen", "sub"] {
        assert!(defined(&analysis, name), "{name} is read");
    }
    let origin = |file: &str| {
        let id = analysis.files.iter().position(|f| Path::new(&f.path).ends_with(file)).expect(file);
        satex::queries::query::origin(&analysis, id as _)
    };
    let found: Vec<_> = ["doc/mine.tex", "made/style.tex", "doc/gen.tex", "sub/gen.tex"].map(|f| (f, origin(f))).into();
    let want = [
        ("doc/mine.tex", "document"),
        ("made/style.tex", "library"),
        ("doc/gen.tex", "library"),
        ("sub/gen.tex", "document"),
    ];
    assert_eq!(found, want);
}

/// pdfTeX 1.40.29 types `A:0:B:` for it, and nothing for the folder `/dev`.
#[test]
#[cfg(not(windows))]
fn the_null_device_is_there_and_empty() {
    let text = "\\edef\\null{\\pdffilesize{/dev/null}}\\edef\\folder{\\pdffilesize{/dev}}\n";
    let analysis = crate::support::analyze_plain(text);
    assert_eq!(crate::support::body(&analysis, "folder"), "", "a folder has no size");
    assert_eq!(crate::support::body(&analysis, "null"), "0");
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_is_not_an_absent_one() {
    use std::os::unix::fs::PermissionsExt;
    let dir = satex::util::TestDir::new("refused");
    std::fs::create_dir_all(dir.join("paper")).unwrap();
    let locked = dir.join("locked.dat");
    std::fs::write(&locked, "data\n").unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o200)).unwrap();
    // Where the permission does not bind (root), the file reads and there is nothing to pin.
    let binds = std::fs::read(&locked).is_err();
    let probe = "\\def\\empty{}\\edef\\Size{\\pdffilesize{NAME}}\\ifx\\Size\\empty \\def\\absent{}\\fi\n";
    let seen = |name: &str| {
        let source = format!("{}{}", crate::support::PRELUDE, probe.replace("NAME", name));
        let doc = dir.join("paper/doc.tex");
        std::fs::write(&doc, &source).unwrap();
        let analysis = Machine::analyze(&source, Some(&doc), &crate::support::bare());
        crate::support::presence(&analysis, "absent")
    };
    let (refused, missing) = (seen("../locked.dat"), seen("../missing.dat"));
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(missing, "1", "a missing file has no size");
    if binds {
        assert_ne!(refused, "1", "a refused file is not surely absent");
    }
}

#[test]
fn a_file_that_is_one_of_two_absent_ones_is_absent() {
    let dir = satex::util::TestDir::new("one-of");
    std::fs::write(dir.join("partB.dat"), "data\n").unwrap();
    let seen = |name: &str| {
        let source = format!(
            r"{}\def\empty{{}}\count1=\pdfuniformdeviate 2 \edef\n{{{name}\ifnum\count1=0 A\else B\fi.dat}}
              \edef\Size{{\pdffilesize{{\n}}}}\ifx\Size\empty \def\absent{{}}\fi",
            crate::support::PRELUDE
        );
        let doc = dir.join("doc.tex");
        std::fs::write(&doc, &source).unwrap();
        crate::support::presence(&Machine::analyze(&source, Some(&doc), &crate::support::bare()), "absent")
    };
    let (gone, part) = (seen("gone"), seen("part"));
    assert_eq!((gone, part), ("1", "?"));
}

#[test]
fn a_file_of_an_unknown_name_may_be_absent() {
    let dir = satex::util::TestDir::new("any-of");
    std::fs::write(dir.join("there.dat"), "data\n").unwrap();
    let run = |name: &str, code: &str| {
        let source = format!(
            r"{}\def\empty{{}}\count1=\pdfuniformdeviate 100000 \edef\n{{{name}.dat}}{code}",
            crate::support::PRELUDE
        );
        let doc = dir.join("doc.tex");
        std::fs::write(&doc, &source).unwrap();
        Machine::analyze(&source, Some(&doc), &crate::support::bare())
    };
    let mut wrong = Vec::new();
    for of in [r"\pdffilesize", r"\pdffilemoddate", r"\pdfmdfivesum file"] {
        let arms = r"\def\absent{}\else\def\there{}\fi";
        let stored = format!(r"\edef\S{{{of}{{\n}}}}");
        for test in [
            format!(r"{stored}\ifx\S\empty{arms}"),
            format!(r"{stored}\expandafter\ifx\expandafter\relax\S\relax{arms}"),
            format!(r"\expandafter\ifx\expandafter\relax{of}{{\n}}\relax{arms}"),
        ] {
            let either = r"\ifnum\count1<9 there\else\the\count1\fi";
            for (name, want) in [(r"\the\count1", ("?", "?")), (either, ("?", "?")), ("there", ("0", "1"))] {
                let analysis = run(name, &test);
                let seen = |name| crate::support::presence(&analysis, name);
                let got = (seen("absent"), seen("there"));
                if got != want {
                    wrong.push(format!("{name} in {test}: absent {}, there {}", got.0, got.1));
                }
                if name == "there" && analysis.forks > 0 {
                    wrong.push(format!("{name} in {test}: {} forks", analysis.forks));
                }
            }
        }
        let forks = run(r"\the\count1", &stored).forks;
        if forks > 0 {
            wrong.push(format!("{stored}: {forks} forks"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[cfg(unix)]
#[test]
fn a_projects_search_path_ends_at_its_limit() {
    let dir = fixture("bounded");
    let outside = fixture("bounded-outside");
    for i in 0..40 {
        std::fs::create_dir_all(outside.join(format!("d{i:02}"))).unwrap();
    }
    std::fs::write(outside.join("d39/last.tex"), "\\relax\n").unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("shared")).unwrap();
    std::fs::write(dir.join("main.tex"), "\\input last \\relax\n").unwrap();
    let rc = dir.join("latexmkrc");
    let lint = |entries: &str, own: Option<&str>| {
        let mut command = crate::support::satex();
        command.current_dir(&dir).env_remove("TEXINPUTS").envs(own.map(|own| ("TEXINPUTS", own)));
        command.args(["lint", "-f", "main.tex", "--set", "kernel=plain", "--set"]);
        let out = command.arg(format!("limits.search_entries={entries}")).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr)
    };
    std::fs::write(&rc, "ensure_path('TEXINPUTS', './shared//');\n").unwrap();
    let said = lint("10", None);
    assert!(said.contains("limits.search_entries") && said.contains("last"), "{said}");
    for (entries, own) in [("100000", None), ("0", None)] {
        assert!(!lint(entries, own).contains("limits.search_entries"), "{entries}");
    }
    // few entries, but more folders than each lookup may try
    for i in 40..4100 {
        std::fs::create_dir_all(outside.join(format!("e{i:04}"))).unwrap();
    }
    let said = lint("100000", None);
    assert!(said.contains("limits.search_entries"), "{said}");
    std::fs::remove_file(&rc).unwrap();
    assert!(!lint("10", Some("./shared//")).contains("limits.search_entries"));
    for dir in [dir, outside] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// What the document reads as text is its author's, wherever it lies; what a TeX tree holds is not.
#[cfg(unix)]
#[test]
fn a_file_read_from_beside_the_project_is_the_authors() {
    let root = crate::support::scratch_dir(crate::support::tmp_root().join("satex-authored"));
    let said = "See \\ref{NAME} \"here\".\n";
    let files = [
        ("main/x", ""),
        ("shared/up.tex", "\\input{../shared/deeper}\n"),
        ("shared/deeper.tex", "nested"),
        ("shared/abs.tex", "absolute"),
        ("shared/found.tex", "searched"),
        ("shared/inc.tex", "included"),
        ("shared/mine.sty", "\\setbox0\\hbox{\\ref{package}}\n"),
        ("elsewhere/linked.tex", "linked"),
        ("texmf/tex/tree.tex", "tree"),
    ];
    for (file, text) in files {
        let text = match text {
            t if t.starts_with('\\') || t.is_empty() => t.to_string(),
            name => said.replace("NAME", name),
        };
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), text).unwrap();
    }
    std::os::unix::fs::symlink("../elsewhere", root.join("shared/link")).unwrap();
    let main = format!(
        "\\documentclass{{article}}\n\\usepackage{{../shared/mine}}\n\\begin{{document}}\n\\input{{../shared/up}}\n\
         \\input{{{}}}\n\\input{{found}}\n\\include{{../shared/inc}}\n\\input{{../shared/link/linked}}\n\
         \\input{{tree}}\n\\end{{document}}\n",
        root.join("shared/abs").display()
    );
    std::fs::write(root.join("main/main.tex"), main).unwrap();
    let run = |args: &[&str]| {
        let out = crate::support::satex()
            .args(["lint", "--no-config", "-f", "main.tex"])
            .args(args)
            .env("TEXINPUTS", "../shared:../texmf/tex:")
            .current_dir(root.join("main"))
            .output()
            .expect("satex runs");
        String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned()
    };
    let found = run(&["--format", "json"]);
    for name in ["nested", "absolute", "searched", "included", "linked"] {
        assert!(found.contains(&format!("\"{name}\"")), "{name}: {found}");
    }
    assert!(!found.contains("\"tree\"") && !found.contains("\"package\""), "{found}");
    let shown = run(&[]);
    assert!(shown.contains("in library files not shown"), "{shown}");
    // shown, but not rewritten
    run(&["--fix", "--unsafe-fixes"]);
    assert_eq!(std::fs::read_to_string(root.join("shared/abs.tex")).unwrap(), said.replace("NAME", "absolute"));
}

/// TeX counts the bytes of an 8-bit file and reads past a byte order mark: a fix lands where the finding is, and the
/// file stays as it was encoded.
#[test]
fn a_fix_counts_columns_as_the_file_is_encoded() {
    let root = crate::support::scratch_dir(crate::support::tmp_root().join("satex-columns"));
    let line = b"\xfc\xfc\xfc {\\bf fett} \"Zitat\" $$y$$ Ende.\n";
    let latin = [
        b"\\documentclass{article}\n\\usepackage[latin1]{inputenc}\n\\begin{document}\n\\input{mark}\n".as_slice(),
        line,
        b"\\end{document}\n",
    ]
    .concat();
    std::fs::write(root.join("main.tex"), latin).unwrap();
    std::fs::write(root.join("mark.tex"), b"\xef\xbb\xbfText \"Wort\" hier.\n").unwrap();
    let run = |args: &[&str]| {
        let out = crate::support::satex()
            .args(["lint", "--no-config", "-f", "main.tex"])
            .args(args)
            .current_dir(&root)
            .output()
            .expect("satex runs");
        String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned()
    };
    let found = run(&["--format", "compact"]);
    assert!(found.contains("mark.tex:1:6"), "{found}");
    run(&["--fix", "--unsafe-fixes"]);
    let has = |file: &str, want: &[u8]| {
        let bytes = std::fs::read(root.join(file)).unwrap();
        assert!(bytes.windows(want.len()).any(|w| w == want), "{}", String::from_utf8_lossy(&bytes));
    };
    has("main.tex", b"\xfc\xfc\xfc {\\bf fett} ``Zitat'' \\[y\\] Ende.");
    has("mark.tex", b"\xef\xbb\xbfText ``Wort'' hier.");
}
