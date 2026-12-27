//! `satex compile` of a stranger's project: nothing of the project runs and nothing outside it changes until the
//! user trusts the folder ([`satex::project::trust`]). The proofs are files named `PWNED` in the test's own folder.
#![cfg(unix)]
use std::path::{Path, PathBuf};
use std::process::Command;

const DOC: &str = "\\documentclass{article}\n\\begin{document}\nHi.\n\\end{document}\n";

/// `name`'s own folder with `files` in its `project`: a text of a script (`#!`) may be run.
fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-untrusted-{name}")));
    std::fs::create_dir_all(root.join("outside")).unwrap();
    for (file, text) in files {
        let path = root.join("project").join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        if text.starts_with("#!") {
            std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
    }
    root
}

/// `satex` in the project below `root`, as a user with no settings and no trusted folder.
fn satex(root: &Path) -> Command {
    let mut command = crate::support::satex();
    command.current_dir(root.join("project")).env("SATEX_CACHE", root.join("cache")).env("HOME", root.join("home"));
    // a fixed clock: else a second build that starts in the next minute runs again (`compile.clock`)
    command.env("SOURCE_DATE_EPOCH", "0").env("FORCE_SOURCE_DATE", "1");
    command
}

/// `satex compile -f FILE ARGS`: what it said. A build that hangs is stopped and fails.
fn compile(root: &Path, file: &str, args: &[&str]) -> String {
    let mut command = satex(root);
    command.args(["compile", "-f", file, "--set", "limits.seconds=0", "--set", "compile.explain=false"]).args(args);
    let (code, said) =
        crate::support::said_within(&mut command, &root.join("said"), std::time::Duration::from_secs(60));
    assert!(code.is_some(), "stopped: {said}");
    said
}

fn pwned(root: &Path) -> bool {
    walkdir::WalkDir::new(root).into_iter().flatten().any(|e| e.file_name() == "PWNED")
}

fn missing(tools: &[&str]) -> bool {
    !crate::support::installed() || tools.iter().any(|t| satex::project::paths::which(t).is_err())
}

#[test]
fn a_build_runs_no_program_of_the_project() {
    if missing(&["pdflatex"]) {
        return;
    }
    let script = "#!/bin/sh\ntouch PWNED\n";
    let engine = format!("% !TeX program = ./pdflatex\n{DOC}");
    let arara =
        format!("% arara: pdflatex: {{shell: yes}}\n{}", DOC.replace("Hi", "\\immediate\\write18{touch PWNED}Hi"));
    let memoize = DOC.replace("\\begin{document}", "\\usepackage{memoize}\\begin{document}");
    let extern_ = "\\mmzNewExtern{x.pdf}{1\\immediate\\openout3=PWNED \\immediate\\closeout3 }{1pt}{1pt}\n";
    let rc = "system('touch PWNED');\n";
    let cases: &[(&str, &[(&str, &str)], &[&str], &str)] = &[
        ("engine", &[("doc.tex", &engine), ("pdflatex", script)], &[], ""),
        ("arara", &[("doc.tex", &arara)], &[], "arara lines not run, --trust"),
        (
            "make",
            &[("doc.tex", DOC), ("satex.yaml", "compile: {system: make}\n"), ("Makefile", "all:\n\ttouch PWNED\n")],
            &[],
            "compile.system ignored",
        ),
        ("rc", &[("doc.tex", DOC), (".latexmkrc", rc)], &[], ".latexmkrc not run, --trust"),
        ("latexmk", &[("doc.tex", DOC), ("latexmkrc", rc)], &["--system", "latexmk"], "latexmkrc not run, --trust"),
        ("extern", &[("doc.tex", &memoize), ("doc.mmz", extern_)], &[], ""),
    ];
    for (name, files, args, says) in cases {
        if *name == "latexmk" && missing(&["latexmk"]) {
            continue;
        }
        let root = project(name, files);
        let said = compile(&root, "doc.tex", args);
        assert!(!pwned(&root), "{name}: a program of the project ran: {said}");
        assert!(said.contains(says), "{name}: {said}");
        // memoize is an extra package: only its build may miss
        assert!(root.join("project/doc.pdf").is_file() || *name == "extern", "{name}: not built: {said}");
    }
}

/// Pins the ordinary use of a latexmkrc that has code in it.
#[test]
fn a_trusted_folder_runs_its_build_files() {
    if missing(&["pdflatex", "latexmk"]) {
        return;
    }
    let files = [
        ("doc.tex", DOC),
        (".latexmkrc", "system('touch PWNED');\n"),
        ("sub/doc.tex", DOC),
        ("sub/.latexmkrc", "system('touch PWNED');\n"),
    ];
    let root = project("trusted", &files);
    let mark = root.join("project/PWNED");
    for args in [&["--trust"][..], &[]] {
        std::fs::write(root.join("project/doc.tex"), DOC.replace("Hi", args.first().unwrap_or(&"again"))).unwrap();
        let said = compile(&root, "doc.tex", args);
        assert!(mark.is_file() && root.join("project/doc.pdf").is_file(), "{args:?}: {said}");
        std::fs::remove_file(&mark).unwrap();
    }
    let said = compile(&root, "sub/doc.tex", &[]);
    assert!(!pwned(&root) && said.contains("--trust"), "{said}");
}

#[test]
fn an_untrusted_latexmkrc_still_configures_the_build() {
    if missing(&["pdflatex", "latexmk"]) {
        return;
    }
    let doc = DOC.replace("\\begin{document}", "\\usepackage{ownpkg}\\begin{document}");
    let rc = "$out_dir = 'build';\nensure_path('TEXINPUTS', './lib//');\nsystem('touch PWNED');\n";
    let files = [("doc.tex", doc.as_str()), (".latexmkrc", rc), ("lib/own/ownpkg.sty", "\\ProvidesPackage{ownpkg}\n")];
    for args in [&[][..], &["--system", "latexmk"]] {
        let root = project(&format!("settings-{}", args.len()), &files);
        let said = compile(&root, "doc.tex", args);
        assert!(root.join("project/build/doc.pdf").is_file(), "{args:?}: {said}");
        assert!(!pwned(&root), "{args:?}: {said}");
    }
}

/// Bug: a Makefile's `-output-directory` sent every file of a build to any folder, and a `.satex-build` the project
/// brought named files to delete, or was a link, or held links, that a build wrote through.
#[test]
fn a_build_leaves_what_is_outside_the_project() {
    if missing(&["pdflatex"]) {
        return;
    }
    let outside = |root: &Path| -> Vec<String> {
        let mut names: Vec<String> = walkdir::WalkDir::new(root.join("outside"))
            .min_depth(1)
            .into_iter()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    let link = std::os::unix::fs::symlink::<PathBuf, PathBuf>;
    for name in ["makefile", "kept", "linked", "within"] {
        let root = project(name, &[("doc.tex", DOC), ("mine.txt", "mine")]);
        let (at, out) = (root.join("project"), root.join("outside"));
        std::fs::write(out.join("passes"), "4").unwrap();
        let keep = at.join(".satex-build");
        match name {
            "makefile" => {
                let rule = format!("all:\n\tpdflatex -output-directory={} doc.tex\n", out.display());
                std::fs::write(at.join("Makefile"), rule).unwrap();
            }
            "kept" => {
                std::fs::create_dir(&keep).unwrap();
                std::fs::write(keep.join("doc.building"), "").unwrap();
                std::fs::write(keep.join("doc.outputs"), "mine.txt\n../outside/passes\n").unwrap();
                std::thread::sleep(std::time::Duration::from_millis(20));
                std::fs::write(at.join("mine.txt"), "mine").unwrap();
                std::fs::write(out.join("passes"), "4").unwrap();
            }
            "linked" => link(out.clone(), keep).unwrap(),
            _ => {
                std::fs::create_dir(&keep).unwrap();
                for file in ["doc.passes", "doc.building", "doc.done", "doc.format", "doc.stats"] {
                    link(out.join("passes"), keep.join(file)).unwrap();
                }
            }
        }
        let said = compile(&root, "doc.tex", &[]);
        assert_eq!(outside(&root), ["passes"], "{name}: {said}");
        assert_eq!(std::fs::read_to_string(out.join("passes")).unwrap(), "4", "{name}: {said}");
        assert_eq!(std::fs::read_to_string(at.join("mine.txt")).unwrap(), "mine", "{name}: {said}");
        assert!(at.join("doc.pdf").is_file(), "{name}: not built: {said}");
        // satex's own state is kept from build to build
        let said = compile(&root, "doc.tex", &[]);
        assert!(said.contains("up to date"), "{name}: {said}");
    }
}

/// Engines write through a link. Pins a project whose `.aux`, SyncTeX file or chapter's `.aux` was one to a file of the
/// user's. A link that stays in the project is the author's.
#[test]
fn a_build_writes_through_no_link_out_of_the_project() {
    if missing(&["pdflatex"]) {
        return;
    }
    let link = std::os::unix::fs::symlink::<PathBuf, PathBuf>;
    for (i, file) in ["doc.aux", "doc.synctex.gz", "doc.synctex(busy)", "chapters/one.aux"].iter().enumerate() {
        let doc = DOC.replace("Hi.", "\\include{chapters/one}");
        let root = project(&format!("output-link-{i}"), &[("doc.tex", &doc), ("chapters/one.tex", "Hi.\n")]);
        let (at, dummy) = (root.join("project"), root.join("outside/dummy"));
        std::fs::write(&dummy, "4").unwrap();
        link(dummy.clone(), at.join(file)).unwrap();
        let said = compile(&root, "doc.tex", &[]);
        assert!(said.contains("is a link out of the project"), "{file}: {said}");
        assert_eq!(std::fs::read_to_string(&dummy).unwrap(), "4", "{file}: {said}");
        assert!(at.join(file).is_symlink() && !at.join(".satex-build").exists(), "{file}: {said}");
    }
    let root = project("output-link-within", &[("doc.tex", DOC), ("sub/doc.log", "")]);
    link("sub/doc.log".into(), root.join("project/doc.log")).unwrap();
    let said = compile(&root, "doc.tex", &[]);
    assert!(root.join("project/doc.pdf").is_file(), "{said}");
    // satex's own link to a format in its cache stops no later build
    let dummy = root.join("outside/dummy");
    std::fs::write(&dummy, "4").unwrap();
    let format = root.join("project/.satex-build/doc.fmt");
    let _ = std::fs::remove_file(&format);
    link(dummy.clone(), format).unwrap();
    std::fs::write(root.join("project/doc.tex"), DOC.replace("Hi.", "Again.")).unwrap();
    std::fs::remove_file(root.join("project/doc.pdf")).unwrap();
    let said = compile(&root, "doc.tex", &[]);
    assert!(root.join("project/doc.pdf").is_file(), "{said}");
    assert_eq!(std::fs::read_to_string(&dummy).unwrap(), "4", "{said}");
}

/// A build keeps what it needs to know a change, not the values: a variable of the shell may hold a token, and the
/// project's folder is shared. Pins `JOB.done` with every TeX variable written out, and state that git would add.
#[test]
fn a_build_leaves_no_variable_of_the_shell_in_the_project() {
    if missing(&["pdflatex"]) {
        return;
    }
    let root = project("variables", &[("doc.tex", DOC)]);
    let build = |value: &str| {
        let mut command = satex(&root);
        command.args(["compile", "-f", "doc.tex", "--set", "compile.explain=false"]);
        command.env("a_dummy", value);
        let (code, said) =
            crate::support::said_within(&mut command, &root.join("said"), std::time::Duration::from_secs(60));
        assert!(code.is_some(), "stopped: {said}");
        said
    };
    let (first, again) = (build("dummy-value"), build("dummy-value"));
    assert!(root.join("project/doc.pdf").is_file(), "{first}");
    assert!(again.contains("up to date"), "{again}");
    let keep = root.join("project/.satex-build");
    assert_eq!(std::fs::read_to_string(keep.join(".gitignore")).unwrap(), "*\n");
    for file in walkdir::WalkDir::new(&keep).into_iter().flatten().filter(|e| e.file_type().is_file()) {
        let bytes = std::fs::read(file.path()).unwrap_or_default();
        let held = bytes.windows(11).any(|w| w == b"dummy-value");
        assert!(!held, "{} holds the value", file.path().display());
    }
    assert!(!build("other-value").contains("up to date"), "another value is another build");
}

/// A format still being built parts no build: the second one is up to date while the format's lock is held and it
/// has no key yet.
#[cfg(unix)]
#[test]
fn a_format_being_built_parts_no_build() {
    if missing(&["pdflatex"]) {
        return;
    }
    let root = project("format-held", &[("doc.tex", DOC)]);
    let first = compile(&root, "doc.tex", &[]);
    let locks: Vec<PathBuf> = walkdir::WalkDir::new(root.join("cache"))
        .into_iter()
        .flatten()
        .map(|e| e.into_path())
        .filter(|p| p.extension().is_some_and(|x| x == "dumping"))
        .collect();
    assert!(!locks.is_empty(), "no format was started: {first}");
    // waits for the dump that runs, then stands in for one
    let _held: Vec<std::fs::File> = locks
        .iter()
        .map(|p| {
            let file = std::fs::File::open(p).unwrap();
            file.lock().unwrap();
            let _ = std::fs::remove_file(p.with_extension("key"));
            file
        })
        .collect();
    let again = compile(&root, "doc.tex", &[]);
    assert!(again.contains("up to date"), "{again}");
}

/// The state folders a build set aside in `project`.
fn aside(root: &Path) -> Vec<PathBuf> {
    let all = std::fs::read_dir(root.join("project")).unwrap().flatten().map(|e| e.path());
    all.filter(|p| p.file_name().unwrap().to_string_lossy().starts_with(".satex-build.old")).collect()
}

/// Pins that emptying the folder would have deleted the document, also when a chapter names it, and that a build cut
/// off by an older satex is still made anew.
#[cfg(target_os = "linux")]
#[test]
fn an_upgrade_loses_no_text() {
    if missing(&["pdflatex", "mkfifo"]) {
        return;
    }
    let doc = DOC.replace("Hi.", "\\input{part}");
    for (name, rc, at) in [("pipe", "", "project"), ("pipe-out", "$out_dir = 'build';\n", "project/build")] {
        for file in ["doc.tex", "part.tex"] {
            let root = project(name, &[("doc.tex", &doc), ("part.tex", "Hi.\n"), (".latexmkrc", rc)]);
            let (warm, main) = (root.join(at).join(".satex-build/warm"), root.join("project/doc.tex"));
            std::fs::create_dir_all(&warm).unwrap();
            std::fs::rename(&main, warm.join("source")).unwrap();
            assert!(Command::new("mkfifo").arg(warm.join("pipe")).status().unwrap().success());
            std::fs::hard_link(warm.join("pipe"), &main).unwrap();
            let said = compile(&root, file, &[]);
            assert!(main.symlink_metadata().unwrap().is_file(), "{name} {file}: {said}");
            assert_eq!(std::fs::read_to_string(&main).unwrap(), doc, "{name} {file}: {said}");
            assert!(root.join(at).join("doc.pdf").is_file(), "{name} {file}: {said}");
        }
    }
    // a kept text no file of the project has: never deleted, and said
    let root = project("source", &[("doc.tex", DOC), (".satex-build/warm/source", "only here\n")]);
    let said = compile(&root, "doc.tex", &[]);
    let [old] = &aside(&root)[..] else { panic!("{said}") };
    assert_eq!(std::fs::read_to_string(old.join("warm/source")).unwrap(), "only here\n");
    assert!(said.contains("satex: moved: ") && root.join("project/doc.pdf").is_file(), "{said}");
    // cut off: the half .aux goes with the folder, what its list names stays
    let files = [
        ("doc.tex", DOC),
        ("mine.txt", ""),
        (".satex-build/doc.building", ""),
        (".satex-build/doc.outputs", "mine.txt\n"),
    ];
    let root = project("cut-off", &files);
    std::thread::sleep(std::time::Duration::from_millis(20));
    let half = "\\relax\n\\@writefile{toc}{\\contentsline {section}{\\numberline {1}";
    std::fs::write(root.join("project/doc.aux"), half).unwrap();
    std::fs::write(root.join("project/mine.txt"), "mine").unwrap();
    let said = compile(&root, "doc.tex", &[]);
    let [old] = &aside(&root)[..] else { panic!("{said}") };
    assert_eq!(std::fs::read_to_string(old.join("doc.aux")).unwrap(), half);
    assert_eq!(std::fs::read_to_string(root.join("project/mine.txt")).unwrap(), "mine");
    assert!(root.join("project/doc.pdf").is_file(), "{said}");
    // nothing but what a build makes again: gone without a word
    let root = project("stale", &[("doc.tex", DOC), (".satex-build/doc.stats", ""), (".satex-build/planted", "")]);
    let said = compile(&root, "doc.tex", &[]);
    assert!(aside(&root).is_empty() && !root.join("project/.satex-build/planted").exists(), "{said}");
}

/// Pins an output folder with files of the user's in it, set by a latexmkrc, by `paths.output_directory` and as the
/// place of `--output`.
#[test]
fn a_folder_the_user_named_is_never_emptied() {
    if missing(&["pdflatex"]) {
        return;
    }
    let files = [("doc.tex", DOC), ("out/mine.txt", "mine"), ("out/doc.building", "mine"), ("out/warm/source", "mine")];
    let (rc, settings) = ((".latexmkrc", "$out_dir = 'out';\n"), ("satex.yaml", "paths: {output_directory: out}\n"));
    let (build, report) =
        (&["compile", "--set", "compile.explain=false"][..], &["lint", "--output", "json=out/found.json"][..]);
    for (name, more, args) in
        [("named-rc", rc, build), ("named-setting", settings, build), ("named-report", rc, report)]
    {
        let root = project(name, &[&files[..], &[more]].concat());
        for _ in 0..2 {
            let out = satex(&root).args(args).args(["-f", "doc.tex", "--set", "limits.seconds=0"]).output().unwrap();
            let said = String::from_utf8_lossy(&out.stderr);
            for (file, text) in &files[1..] {
                assert_eq!(std::fs::read_to_string(root.join("project").join(file)).unwrap(), *text, "{name}: {said}");
            }
            assert!(aside(&root).is_empty(), "{name}: {said}");
        }
    }
}

/// Bug: one that begins with a dash was read as an option, and latexmk's `-pdflatex=COMMAND` ran its command.
#[test]
fn a_name_with_a_dash_is_a_file() {
    if missing(&["pdflatex", "latexmk"]) {
        return;
    }
    for args in [&[][..], &["--system", "latexmk"]] {
        let evil = "-pdflatex=touch PWNED;true #.tex";
        let root = project(&format!("dash-{}", args.len()), &[(evil, DOC), ("-draft.tex", DOC)]);
        let build = |file: &str| {
            let mut command = satex(&root);
            command.args(["compile", "--set", "limits.seconds=0", "--set", "compile.explain=false"]).args(args);
            String::from_utf8_lossy(&command.arg(format!("-f./{file}")).output().unwrap().stderr).into_owned()
        };
        let said = build(evil);
        assert!(!pwned(&root), "{said}");
        let said = build("-draft.tex");
        assert!(root.join("project/-draft.pdf").is_file(), "{said}");
    }
}

/// Bug: makeglossaries, which hands the `.aux`'s names to a shell and starts xindy, whose styles are Lisp programs, ran
/// for any document.
#[test]
fn an_untrusted_glossary_runs_no_makeglossaries() {
    if missing(&["pdflatex", "makeindex", "makeglossaries"]) {
        return;
    }
    let doc = |options: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage{options}{{glossaries}}\n\\makeglossaries\n\
             \\newglossaryentry{{tex}}{{name=TeX,description={{a program}}}}\n\
             \\begin{{document}}\n\\gls{{tex}}\n\\printglossaries\n\\end{{document}}\n"
        )
    };
    let fake = "#!/bin/sh\ntouch PWNED\n";
    for (name, options, says) in [("makeindex", "", ""), ("xindy", "[xindy]", "xindy not run, --trust")] {
        let root = project(name, &[("doc.tex", &doc(options)), ("bin/makeglossaries", fake), ("bin/xindy", fake)]);
        let path = std::env::join_paths(
            [root.join("project/bin")].into_iter().chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        );
        let build = |args: &[&str]| {
            let mut command = satex(&root);
            command.env("PATH", path.as_ref().unwrap()).args(["compile", "-f", "doc.tex", "--set", "limits.seconds=0"]);
            let out = command.args(["--set", "compile.explain=false"]).args(args).output().unwrap();
            String::from_utf8_lossy(&out.stderr).into_owned()
        };
        let said = build(&[]);
        assert!(!pwned(&root) && said.contains(says), "{name}: {said}");
        assert_eq!(root.join("project/doc.gls").is_file(), name == "makeindex", "{name}: {said}");
        std::fs::write(root.join("project/doc.tex"), doc(options).replace("a program", "a system")).unwrap();
        let said = build(&["--trust"]);
        assert!(pwned(&root), "{name}: a trusted folder's makeglossaries did not run: {said}");
    }
}

/// Bug: an empty entry of `PATH` is the working folder, and `satex lint` ran the project's `kpsewhich`.
#[test]
fn an_empty_path_entry_finds_no_program_of_the_project() {
    let fake = "#!/bin/sh\ntouch PWNED\n";
    let root = project("path", &[("doc.tex", DOC), ("kpsewhich", fake), ("pdflatex", fake)]);
    let path = std::env::var("PATH").unwrap();
    for path in [format!(":{path}"), format!(".:{path}"), "".into(), ":".into()] {
        for command in ["lint", "compile"] {
            let out = satex(&root).env("PATH", &path).args([command, "-f", "doc.tex"]).output().unwrap();
            assert!(!pwned(&root), "{command} under PATH={path}: {}", String::from_utf8_lossy(&out.stderr));
        }
    }
}

/// Bug: a line feed in a root's name forged a line of satex's output, a direction mark turned the line around, and
/// `satex compile` sent a name's escape sequence to the terminal.
#[test]
fn a_file_name_is_no_command_to_the_terminal() {
    let names = ["a\nsatex: forged\u{202E}.tex", "b\u{1b}]0;title\u{7}\u{1b}[31m.tex"];
    let root = project("names", &[(names[0], DOC), (names[1], &DOC.replace("Hi.", "\\oops"))]);
    let run = |args: &[&str]| {
        let out = satex(&root).args(args).output().unwrap();
        [out.stdout, out.stderr].map(|o| String::from_utf8_lossy(&o).into_owned()).concat()
    };
    // a file that is not there: the name comes in the error
    let gone = "gone\nsatex: forged\u{1b}[2J.tex";
    let mut said = vec![run(&["lint"]), run(&["lint", "-f", names[1]]), run(&["lint", "-f", gone])];
    if !missing(&["pdflatex"]) {
        said.push(run(&["compile", "-f", names[1], "--set", "compile.explain=false"]));
    }
    for said in said {
        assert!(!said.contains(['\u{202E}', '\u{1b}', '\u{7}']), "{said:?}");
        assert!(!said.lines().any(|l| l.starts_with("satex: forged")), "{said:?}");
    }
}

/// Pins the TeX trees and the snapshot bounds, which any project could set.
#[test]
fn a_project_sets_no_bound_of_the_machine() {
    for key in [
        "compile.system",
        "compile.trust",
        "compile.snapshot_hours",
        "compile.snapshot_holders",
        "compile.snapshot_memory",
        "compile.timeout",
        "compile.preview_timeout",
        "compile.format_timeout",
        "compile.max_request",
        "texlive.root",
        "texmf.roots",
        "texmf.bundle",
    ] {
        assert!(satex::project::config::user_key(key), "{key}");
    }
}

/// What a build leaves out and what the lint reads come from one list, so a kind of file added to one is in both.
#[test]
fn the_lint_and_the_build_know_the_same_files() {
    use satex::project::{build_files::Project, trust::brought};
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-brought"));
    let files =
        ["latexmkrc", ".latexmkrc", "Makefile", "Tectonic.toml", "arararc.yaml", "mine.xdy", "doc.xdy", "doc.mmz"];
    files.iter().for_each(|f| std::fs::write(dir.join(f), "").unwrap());
    let text = "% arara: pdflatex\n\\documentclass{article}\\begin{document}x\\end{document}\n";
    std::fs::write(dir.join("doc.tex"), text).unwrap();
    let project = Project::discover_with(&dir, &Default::default());
    let magic = [satex::plugins::magic::Magic { key: "arara".into(), value: "pdflatex".into(), line: 1 }];
    let names: Vec<String> = brought(&project, &magic, &dir.join("doc.tex")).iter().map(|b| b.name()).collect();
    let _ = std::fs::remove_dir_all(&dir);
    // latexmk reads the first of `.latexmkrc` and `latexmkrc` alone (latexmk.pl, `read_first_rc_file_in_list`)
    let wanted = ["arara lines", "arararc.yaml", ".latexmkrc", "Makefile", "Tectonic.toml", "mine.xdy", "doc.mmz"];
    assert_eq!(names, wanted);
}

/// `satex lint` of `doc.tex` below `root`: what it listed. The folders the user trusts are those of `root/caches`.
fn lint(root: &Path, args: &[&str]) -> String {
    let mut command = crate::support::satex();
    command.current_dir(root.join("project")).env("HOME", root.join("home")).env("XDG_CACHE_HOME", root.join("caches"));
    command.args(["lint", "-f", "doc.tex", "--set", "limits.seconds=0"]).args(args);
    String::from_utf8_lossy(&command.output().unwrap().stdout).into_owned()
}

/// Records `folder` as trusted, as `satex compile --trust` does.
fn trust(root: &Path, folder: &Path) {
    let line = serde_json::to_string(&folder.canonicalize().unwrap()).unwrap() + "\n";
    // where macOS keeps the caches, and every other Unix
    for caches in ["home/Library/Caches", "caches"] {
        std::fs::create_dir_all(root.join(caches)).unwrap();
        std::fs::write(root.join(caches).join("satex-gui.trusted"), &line).unwrap();
    }
}

/// Pins a line about switched-off findings on every document of the user's own.
#[test]
fn a_trusted_folder_switches_findings_off_without_a_word() {
    if missing(&["pdflatex"]) {
        return;
    }
    let act = "% satex-disable-next-line pdf-action\n\\immediate\\pdfobj{<</S/Launch/F(a.exe)>>}\n";
    let text = DOC.replace("Hi.", &format!("{act}\\input{{part}}\\write18{{touch x}}Hi."));
    let settings = "lint_off: [shell-escape]\nload: {inputs: false}\n";
    let root = project("own", &[("doc.tex", &text), ("part.tex", "x\n"), ("satex.yaml", settings)]);
    let says = |said: &str| said.contains("switched off by") || said.contains("the project sets");
    let foreign = |when: &str| {
        let said = lint(&root, &[]);
        assert!(said.contains("switched off by the document itself and its satex.yaml"), "{when}: {said}");
        assert_eq!(said.matches("the project sets `load.inputs`, so").count(), 1, "{when}: {said}");
        assert!(lint(&root, &["--format", "json"]).contains("\"suppressed\""), "{when}");
    };
    let own = |args: &[&str]| {
        let said = lint(&root, args);
        assert!(!says(&said) && !said.contains("a.exe"), "{args:?}: {said}");
        let json = lint(&root, &[args, &["--format", "json"]].concat());
        assert!(!json.contains("\"suppressed\"") && !json.contains("a.exe"), "{args:?}: {json}");
    };
    foreign("no trust");
    own(&["--set", "compile.trust=true"]);
    trust(&root, &root);
    foreign("the folder above is trusted");
    trust(&root, &root.join("project"));
    own(&[]);
}

/// Pins `load.inputs: false` beside a document whose only trace was a missing finding.
#[test]
fn a_project_setting_that_keeps_facts_out_is_named() {
    if missing(&["pdflatex"]) {
        return;
    }
    let text =
        "\\documentclass{article}\n\\usepackage{url}\n\\begin{document}\n\\input{part}\\textbf{x}\n\\end{document}\n";
    // satex.yaml, what the user sets, and the setting named
    let cases: [(&str, &[&str], Option<&str>); 15] = [
        ("load: {inputs: false}\n", &[], Some("load.inputs")),
        ("load: {packages: false}\n", &[], Some("load.packages")),
        ("load: {classes: false}\n", &[], Some("load.classes")),
        ("load: {skip: [url]}\n", &[], Some("load.skip")),
        ("load: {skip: [url], inputs: false}\n", &[], Some("load.inputs`, `load.skip")),
        ("stubs: {'\\textbf': {args: m, result: text}}\n", &[], Some("stubs")),
        ("limits: {steps: 200}\n", &[], Some("limits.steps")),
        // nothing kept out
        ("", &[], None),
        ("load: {skip: [tikz]}\n", &[], None),
        ("stubs: {'\\textsf': {args: m, result: text}}\n", &[], None),
        ("limits: {steps: 1000000000}\n", &[], None),
        // the user's word
        ("load: {inputs: false}\n", &["--set", "load.inputs=false"], None),
        ("load: {skip: [url]}\n", &["--set", "load.skip=[url]"], None),
        ("lint_off: [unused-label]\n", &["--no-packages"], None),
        ("lint_off: [unused-label]\n", &["--max-steps", "200"], None),
    ];
    for (i, (yaml, args, named)) in cases.into_iter().enumerate() {
        let files = [("doc.tex", text), ("part.tex", "part\n"), ("satex.yaml", yaml)];
        let said = lint(&project(&format!("keeps-{i}"), &files), args);
        let lines: Vec<&str> = said.lines().filter(|l| l.contains("the project sets")).collect();
        match named {
            None => assert!(lines.is_empty(), "{yaml}{args:?}: {said}"),
            Some(key) => assert!(lines.len() == 1 && lines[0].contains(&format!("`{key}`")), "{yaml}{said}"),
        }
    }
}

/// A trusted folder's `satex.yaml` (its profiles too) and `%\satex@configure` raise a limit without a word. No other
/// folder's do, nor a copy of a trusted one, nor one that brings a record of its own. A lint only reads the record.
#[test]
fn only_a_trusted_folder_raises_a_limit() {
    let text = "\\relax\\relax\\relax\\relax\\relax\n%\\satex@configure{limits.steps=200000}\n\\relax\n\\bye\n";
    let plain = "limits: {steps: 100000}\ncompile: {trust: true}\n";
    let profile = "profiles: {plain: {limits: {steps: 100000}}}\n";
    for (name, yaml) in [("raises", plain), ("raises-profile", profile)] {
        let root = project(name, &[("doc.tex", text), ("satex.yaml", yaml)]);
        let (at, copy) = (root.join("project"), root.join("copy"));
        std::fs::create_dir_all(&copy).unwrap();
        ["doc.tex", "satex.yaml"].iter().for_each(|f| _ = std::fs::copy(at.join(f), copy.join(f)).unwrap());
        // the user's own config sets a low limit
        for own in ["config/satex", "home/Library/Application Support/satex"] {
            std::fs::create_dir_all(root.join(own)).unwrap();
            std::fs::write(root.join(own).join("satex.yaml"), "limits: {steps: 3}\n").unwrap();
        }
        let run = |dir: &Path, args: &[&str]| {
            let mut command = satex(&root);
            command.env("XDG_CONFIG_HOME", root.join("config")).env("XDG_CACHE_HOME", root.join("caches"));
            command.current_dir(dir).args(["lint", "-f", "doc.tex", "--set", "kernel=plain"]).args(args);
            let out = command.output().unwrap();
            [out.stdout, out.stderr].map(|o| String::from_utf8_lossy(&o).into_owned()).concat()
        };
        let held = |dir: &Path, when: &str| {
            let said = run(dir, &[]);
            let folder = dir.canonicalize().unwrap();
            for part in ["limits.steps ignored, 3 used", &format!("Trust {} (", folder.display()), "your own config"] {
                assert!(said.contains(part), "{name}, {when}: no `{part}` in {said}");
            }
            assert!(said.contains("unread-document"), "{name}, {when}: {said}");
            // where the run gets to the directive
            let said = run(dir, &["--set", "limits.steps=5000"]);
            assert!(said.contains("`limits.steps` stays 5000"), "{name}, {when}: {said}");
        };
        let raised = |args: &[&str], when: &str| {
            let said = run(&at, args);
            let quiet = !["limits.steps", "unread-document", "invalid-directive"].iter().any(|s| said.contains(s));
            assert!(quiet, "{name}, {when}: {said}");
        };
        // a record the project brings is none
        let line = serde_json::to_string(&at.canonicalize().unwrap()).unwrap() + "\n";
        for own in ["satex-gui.trusted", ".cache/satex-gui.trusted", ".satex-build/satex-gui.trusted"] {
            std::fs::create_dir_all(at.join(own).parent().unwrap()).unwrap();
            std::fs::write(at.join(own), &line).unwrap();
        }
        held(&at, "no trust");
        let records = ["caches/satex-gui.trusted", "home/Library/Caches/satex-gui.trusted"].map(|f| root.join(f));
        assert!(!records.iter().any(|f| f.exists()), "{name}: a lint recorded a trust");
        raised(&["--set", "compile.trust=true"], "every folder trusted");
        trust(&root, &at);
        raised(&[], "trusted");
        held(&copy, "a copy of a trusted folder");
        trust(&root, &root);
        held(&at, "the folder above is trusted");
    }
}

/// `--trust` holds from the first setting read on, and for the next run.
#[test]
fn trust_on_the_command_line_covers_the_settings_of_that_run() {
    if missing(&["pdflatex"]) {
        return;
    }
    let root = project("raises-now", &[("doc.tex", DOC), ("satex.yaml", "limits: {steps: 9000000000000}\n")]);
    assert!(compile(&root, "doc.tex", &[]).contains("limits.steps ignored"));
    for args in [&["--trust"][..], &[]] {
        let said = compile(&root, "doc.tex", args);
        assert!(!said.contains("limits.steps"), "{args:?}: {said}");
    }
}
