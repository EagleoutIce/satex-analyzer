//! `satex compile`: the build's errors and warnings, each where TeX says it
//! arose and explained by satex's finding there.

#[test]
fn the_build_log_is_explained_where_it_arose() {
    if !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-compile-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("doc.tex"),
        "\\documentclass{article}\n\\begin{document}\nSee \\ref{nope}.\n\\input{part}\n\\end{document}\n",
    )
    .unwrap();
    std::fs::write(dir.join("part.tex"), "Some \\foo text.\n").unwrap();
    let out = crate::support::satex()
        .args(["compile", "-f", "doc.tex", "--format", "json", "--set", "limits.seconds=0"])
        .args(["--set", "compile.wait=true"])
        .current_dir(&dir)
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .output()
        .unwrap();
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stderr)));
    let find = |code: &str| rows.iter().find(|r| r["code"] == code).unwrap_or_else(|| panic!("no {code}: {rows:?}"));
    let undefined = find("undefined-control-sequence");
    assert_eq!((undefined["file"].as_str(), undefined["line"].as_u64()), (Some("part.tex"), Some(1)));
    assert!(undefined["fix"].as_str().is_some_and(|f| f.contains("\\foo")), "{undefined:?}");
    let reference = find("undefined-reference");
    assert_eq!((reference["file"].as_str(), reference["line"].as_u64()), (Some("doc.tex"), Some(3)));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug: the build showed the analysis only where it explained a log message.
#[test]
fn the_build_lists_the_lint_findings() {
    if !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-lint"));
    std::fs::write(
        dir.join("doc.tex"),
        "\\documentclass{article}\n\\begin{document}\nShe said \"hello\".\n\\end{document}\n",
    )
    .unwrap();
    let codes = |lint: &str| {
        let out = crate::support::satex()
            .args(["compile", "-f", "doc.tex", "--format", "json", "--set", "limits.seconds=0"])
            .args(["--set", "compile.wait=true", "--set", &format!("compile.lint={lint}")])
            .current_dir(&dir)
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .output()
            .unwrap();
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stderr)));
        let text = |r: &serde_json::Value, k: &str| r[k].as_str().unwrap_or_default().to_string();
        rows.iter().map(|r| format!("{}|{}:{}", text(r, "file"), text(r, "code"), r["line"])).collect::<Vec<_>>()
    };
    let listed = codes("true");
    assert!(listed.contains(&"doc.tex|wrong-quote-character:3".to_string()), "{listed:?}");
    // only the document's own, as `satex lint` lists them: nothing in the kernel or a package
    assert!(listed.iter().all(|c| c.starts_with("doc.tex|")), "{listed:?}");
    assert!(!codes("false").iter().any(|c| c.contains("|wrong-quote-character")), "{:?}", codes("false"));
}

/// Bug: `satex compile` printed `cannot run pdflatex: No such file or directory`.
#[test]
fn a_build_without_tex_on_the_path_says_so() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-compile-nopath-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("doc.tex"), "\\documentclass{article}\n\\begin{document}\nA\n\\end{document}\n").unwrap();
    // a tree with no programs beside it: an installation satex found would be built with, `PATH` or not
    std::fs::create_dir_all(dir.join("tree")).unwrap();
    let tree = format!("texmf.roots=[{}]", dir.join("tree").display());
    let out = crate::support::satex()
        .args(["compile", "-f", "doc.tex", "--set", "limits.seconds=0", "--set", &tree])
        .current_dir(&dir)
        .env("PATH", dir.join("none"))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("pdflatex not found: is a TeX distribution on the PATH?"), "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug: it was the bare `<dir>/.satex-build: Permission denied`.
#[cfg(unix)]
#[test]
fn a_read_only_folder_says_what_it_could_not_create() {
    use std::os::unix::fs::PermissionsExt;
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-compile-readonly-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("doc.tex"), "\\documentclass{article}\n\\begin{document}\nA\n\\end{document}\n").unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    // root (a CI container) writes there all the same: a file in the folder's place stops it too
    let root = std::fs::write(dir.join(".satex-build"), "").is_ok();
    let why = if root { "File exists" } else { "Permission denied" };
    let out = crate::support::satex().args(["compile", "-f", "doc.tex"]).current_dir(&dir).output().unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("cannot create ") && stderr.contains(&format!(".satex-build: {why}")), "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug: an unknown `--system` left the build's lock and owner in the project.
#[test]
fn a_refused_build_leaves_no_file() {
    let dir = crate::support::tmp_root().join(format!("satex-compile-refused-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("doc.tex"), "\\documentclass{article}\n\\begin{document}\nA\n\\end{document}\n").unwrap();
    let out = crate::support::satex()
        .args(["compile", "-f", "doc.tex", "--system", "nonsense"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown build system"));
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left, ["doc.tex"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A plain TeX file (`% !TeX program = tex`) is built by pdfTeX with the plain format, not with
/// latexmk's LaTeX: the playground's leapyear example and its slices.
#[test]
fn a_plain_tex_file_builds_with_pdftex() {
    if !crate::support::installed() || satex::project::paths::which("pdftex").is_err() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-compile-plain-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("doc.tex"), "% !TeX program = tex\nHello.\n\\bye\n").unwrap();
    let out = crate::support::satex()
        .args(["compile", "-f", "doc.tex", "--format", "json", "--set", "limits.seconds=0"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {said}"));
    assert!(rows.iter().all(|r| r["severity"] != "error"), "{rows:?}");
    // pdfTeX runs the plain format and writes the PDF a viewer shows
    assert!(said.contains("$ pdftex "), "not run by pdftex: {said}");
    assert!(dir.join("doc.pdf").is_file(), "no PDF: {said}");
    // satex's own build without an analysis reads the kernel from the source too
    let (_, said) = satex_build(&dir, "doc.tex");
    assert!(said.contains("$ pdftex ") && !said.contains("pdflatex"), "{said}");
    // `\bye` alone says plain TeX too
    std::fs::write(dir.join("bare.tex"), "Hello.\n\\bye\n").unwrap();
    let (_, said) = satex_build(&dir, "bare.tex");
    assert!(said.contains("$ pdftex ") && !said.contains("pdflatex"), "{said}");
    // a file that never ends is TeX's fatal error, said as one
    std::fs::write(dir.join("open.tex"), "% !TeX program = tex\nHello.\n").unwrap();
    let out = crate::support::satex()
        .args(["compile", "-f", "open.tex", "--format", "json", "--set", "limits.seconds=0"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap_or_default();
    assert!(rows.iter().any(|r| r["message"].as_str().is_some_and(|m| m.contains("no legal \\end found"))), "{rows:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Directives in the main file pick arara, as `arara` reads them. `satex compile` runs arara, not
/// latexmk. An unknown build system is an error naming the known ones.
#[test]
fn arara_directives_pick_arara_and_unknown_systems_are_named() {
    if !crate::support::installed()
        || satex::project::paths::which("arara").is_err()
        || satex::project::paths::which("pdflatex").is_err()
    {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-arara"));
    std::fs::write(
        dir.join("doc.tex"),
        "% arara: pdflatex\n\\documentclass{article}\n\\begin{document}\nHi.\n\\end{document}\n",
    )
    .unwrap();
    if !crate::support::tool_runs("arara", &["doc.tex"], &dir) {
        return;
    }
    let _ = std::fs::remove_file(dir.join("doc.pdf"));
    let run = |extra: &[&str]| {
        crate::support::satex()
            .args(["compile", "-f", "doc.tex", "--set", "limits.seconds=0"])
            .args(extra)
            .current_dir(&dir)
            .output()
            .unwrap()
    };
    let out = run(&["--set", "compile.trust=true"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("$ arara"), "{stderr}");
    assert!(dir.join("doc.pdf").is_file(), "{stderr}");
    let out = run(&["--system", "nonsense"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && stderr.contains("latexmk, arara, tectonic"), "{stderr}");
}

/// The project's own cache beside its keep, gone with the project. Its formats are made anew each
/// test run, since the suite's cache would keep them across runs.
fn own_cache(dir: &std::path::Path) -> std::path::PathBuf {
    dir.join(".satex-cache")
}

/// satex's own build (`--system satex`) in `dir`, explained by rules only: its findings and stderr.
fn satex_build(dir: &std::path::Path, main: &str) -> (Vec<serde_json::Value>, String) {
    satex_build_under(dir, main, None)
}

/// [`satex_build`], with `path` as its `PATH` where given.
fn satex_build_under(
    dir: &std::path::Path,
    main: &str,
    path: Option<std::ffi::OsString>,
) -> (Vec<serde_json::Value>, String) {
    let out = crate::support::satex()
        .env("SATEX_CACHE", own_cache(dir))
        .envs(path.map(|p| ("PATH", p)))
        .args(["compile", "-f", main, "--format", "json", "--system", "satex"])
        .args(["--set", "limits.seconds=0", "--set", "compile.explain=false"])
        .current_dir(dir)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    (serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {said}")), said)
}

/// Waits until the format a build of `job` in `dir` dumped aside has its key, written once the dump
/// and its proof are done. Builds do not wait for it: a test that wants the next build to read the
/// format waits here.
fn dumped(dir: &std::path::Path, job: &str) {
    // the build names its format's place (satex's cache) in the keep
    let at = std::fs::read_to_string(dir.join(".satex-build").join(format!("{job}.format"))).unwrap();
    let key = std::path::PathBuf::from(at).with_extension("key");
    let until = std::time::Instant::now() + crate::support::under_load(std::time::Duration::from_secs(60));
    while !key.is_file() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(key.is_file(), "no format key after a minute: {}", key.display());
}

/// The text of a PDF, page by page (form feeds between pages).
fn pdf_text(pdf: &std::path::Path) -> String {
    let out = std::process::Command::new("pdftotext").arg(pdf).arg("-").output().unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// satex's own build reads the preamble from a format dumped aside once per preamble, reruns only
/// while the build files move, and runs BibTeX and makeindex where their inputs changed. Its PDF
/// must equal latexmk's, also after an edit of the body or of a file the preamble reads (the format
/// is dumped again then, by the build that reads the preamble itself).
/// Pins: an incremental build that is faster but different, and a build that waits for a dump.
#[test]
fn the_satex_build_equals_latexmk_across_edits() {
    let tools = ["pdflatex", "latexmk", "bibtex", "makeindex", "pdftotext"];
    if !crate::support::installed()
        || tools.iter().any(|t| satex::project::paths::which(t).is_err())
        || std::process::Command::new("kpsewhich")
            .arg("mylatexformat.ltx")
            .output()
            .map_or(true, |o| o.stdout.is_empty())
    {
        return;
    }
    let root = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-own"));
    let (ours, theirs) = (root.join("ours"), root.join("theirs"));
    let doc = "\\documentclass{article}\n\\usepackage{amsmath}\n\\usepackage{makeidx}\n\\input{macros}\n\\makeindex\n\
               \\begin{document}\n\\section{One}\\label{one}\n\\greet{world}, see \\ref{two} and \\cite{knuth}\\index{tex}.\n\
               \\section{Two}\\label{two}\nBODY\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\\printindex\n\\end{document}\n";
    let bib = "@book{knuth, author={Donald Knuth}, title={The TeXbook}, year={1984}, publisher={AW}}\n";
    let write = |dir: &std::path::Path, body: &str, greet: &str| {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("doc.tex"), doc.replace("BODY", body)).unwrap();
        std::fs::write(dir.join("macros.tex"), format!("\\newcommand{{\\greet}}[1]{{{greet}, #1!}}\n")).unwrap();
        std::fs::write(dir.join("refs.bib"), bib).unwrap();
    };
    let latexmk = |dir: &std::path::Path| {
        let _ = std::fs::remove_dir_all(dir.join("x"));
        let status = std::process::Command::new("latexmk")
            .args(["-pdf", "-interaction=nonstopmode", "-f", "-pv-", "-pvc-", "-gg", "doc.tex"])
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(dir.join("doc.pdf").is_file(), "{}", String::from_utf8_lossy(&status.stdout));
        pdf_text(&dir.join("doc.pdf"))
    };
    for (step, (body, greet)) in
        [("First text.", "Hello"), ("Edited text.", "Hello"), ("Edited text.", "Howdy")].into_iter().enumerate()
    {
        write(&ours, body, greet);
        write(&theirs, body, greet);
        let (rows, said) = satex_build(&ours, "doc.tex");
        assert!(rows.iter().all(|r| r["severity"] != "error"), "{rows:?}\n{said}");
        assert_eq!(pdf_text(&ours.join("doc.pdf")), latexmk(&theirs), "step {step}: {said}");
        let dumps = said.matches("building in background").count();
        // dumped at the start and after the preamble's file changed, reused for a body edit
        assert_eq!(dumps, usize::from(step != 1), "step {step}: {said}");
        if step == 1 {
            assert!(said.contains("-fmt="), "the preamble is not read from a format: {said}");
            assert_eq!(said.matches("$ pdflatex").count(), 1, "a body edit is one pass: {said}");
        }
        dumped(&ours, "doc");
    }
}

/// Two documents in one folder share no bibliography. Bug pinned: building the second ran BibTeX on
/// the first one's `.aux` and rewrote its `.bbl`.
#[test]
fn a_build_leaves_another_documents_bibliography_alone() {
    if !crate::support::installed() || ["pdflatex", "bibtex"].iter().any(|t| satex::project::paths::which(t).is_err()) {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-two"));
    let write = |name: &str, body: &str| {
        let text = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
        std::fs::write(dir.join(name), text).unwrap();
    };
    std::fs::write(dir.join("refs.bib"), "@misc{k, title={T}, year={2001}}\n").unwrap();
    write("cites.tex", "\\cite{k}\\bibliographystyle{plain}\\bibliography{refs}");
    write("plain.tex", "Text.");
    satex_build(&dir, "cites.tex");
    let bbl = dir.join("cites.bbl");
    assert!(bbl.is_file(), "its own build runs BibTeX");
    std::fs::remove_file(&bbl).unwrap();
    let (_, said) = satex_build(&dir, "plain.tex");
    assert!(!bbl.exists() && !said.contains("bibtex"), "{said}");
}

/// Bug: satex's own build never ran makeglossaries, so `\printglossaries` stayed empty.
#[test]
fn the_satex_build_runs_the_glossary_tool_beside_bibtex() {
    let tools = ["pdflatex", "bibtex", "pdftotext"];
    let glossary = ["makeglossaries", "makeglossaries-lite"].iter().any(|t| satex::project::paths::which(t).is_ok());
    if !crate::support::installed() || !glossary || tools.iter().any(|t| satex::project::paths::which(t).is_err()) {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-glossary"));
    let doc = "\\documentclass{article}\n\\usepackage{glossaries}\n\\makeglossaries\n\
               \\newglossaryentry{tex}{name={TeX},description={a typesetting program}}\n\
               \\begin{document}\n\\gls{tex} and \\cite{knuth}.\n\\printglossaries\n\
               \\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n";
    std::fs::write(dir.join("doc.tex"), doc).unwrap();
    let bib = "@book{knuth, author={Donald Knuth}, title={The TeXbook}, year={1984}, publisher={AW}}\n";
    std::fs::write(dir.join("refs.bib"), bib).unwrap();
    let (rows, said) = satex_build(&dir, "doc.tex");
    assert!(rows.iter().all(|r| r["severity"] != "error"), "{rows:?}\n{said}");
    let text = pdf_text(&dir.join("doc.pdf"));
    assert!(text.contains("a typesetting program") && text.contains("TeXbook"), "{text}\n{said}");
}

/// Bug: satex's own build ran makeindex for the main index only, so a nomenclature and a second index stayed empty.
#[test]
fn the_satex_build_runs_nomencl_and_every_index() {
    let tools = ["pdflatex", "makeindex", "pdftotext"];
    if !crate::support::installed() || tools.iter().any(|t| satex::project::paths::which(t).is_err()) {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-indexes"));
    let doc = "\\documentclass{article}\n\\usepackage{nomencl}\n\\makenomenclature\n\
               \\usepackage{imakeidx}\n\\makeindex\n\\makeindex[name=names,title=Names]\n\
               \\begin{document}\nText\\nomenclature{$c$}{speed of light}\\index{alpha}\\index[names]{Knuth}.\n\
               \\printnomenclature\n\\printindex\n\\printindex[names]\n\\end{document}\n";
    std::fs::write(dir.join("doc.tex"), doc).unwrap();
    let (rows, said) = satex_build(&dir, "doc.tex");
    assert!(rows.iter().all(|r| r["severity"] != "error"), "{rows:?}\n{said}");
    let text = pdf_text(&dir.join("doc.pdf"));
    for set in ["speed of light", "alpha", "Knuth"] {
        assert!(text.contains(set), "{set}: {text}\n{said}");
    }
}

/// A build without an `.aux` starts from the `.aux` of a one-page document without references, as
/// latexmk does: a pass that rewrites that file is at rest, so such a document takes one pass, and
/// one with a table of contents takes more. The pass writes its SyncTeX data uncompressed; satex
/// compresses it beside the pass. Pins: a second pass that can change nothing, a first build that
/// stops before its references rest, and SyncTeX data cut short or left in two files.
#[test]
fn a_fresh_build_passes_once_where_nothing_is_referred_to() {
    let tools = ["pdflatex", "pdftotext", "gzip"];
    if !crate::support::installed() || tools.iter().any(|t| satex::project::paths::which(t).is_err()) {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-seed"));
    let doc = |body: &str| format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    std::fs::write(dir.join("one.tex"), doc("Just text.")).unwrap();
    std::fs::write(dir.join("toc.tex"), doc("\\tableofcontents\n\\section{Listed}\nText.")).unwrap();
    let passes = |said: &str| said.matches("$ pdflatex").count();
    let (rows, said) = satex_build(&dir, "one.tex");
    assert!(rows.is_empty(), "{rows:?}\n{said}");
    assert_eq!(passes(&said), 1, "{said}");
    assert!(pdf_text(&dir.join("one.pdf")).contains("Just text."), "{said}");
    // the whole data, compressed, in one file
    let unpacked = std::process::Command::new("gzip").arg("-dc").arg(dir.join("one.synctex.gz")).output().unwrap();
    let data = String::from_utf8_lossy(&unpacked.stdout).into_owned();
    assert!(
        unpacked.status.success() && data.starts_with("SyncTeX Version:") && data.contains("Post scriptum:"),
        "{data}"
    );
    assert!(!dir.join("one.synctex").exists() && !dir.join("one.synctex.gz.next").exists());
    let (_, said) = satex_build(&dir, "toc.tex");
    assert!(passes(&said) >= 2, "the table of contents needs its second pass: {said}");
    assert!(pdf_text(&dir.join("toc.pdf")).matches("Listed").count() == 2, "{said}");
}

/// XeTeX hands its pages to xdvipdfmx, a third to a half of a pass. satex keeps the pages of every
/// pass (`-no-pdf`) and runs the driver once after the last, as latexmk does. An edit builds the PDF
/// again, and a missing PDF is built again though no source changed. Pins: a driver run per pass,
/// and a build that calls itself up to date without its PDF.
#[test]
fn the_satex_build_drives_xetex_pages_once() {
    let tools = ["xelatex", "xdvipdfmx", "latexmk", "pdftotext"];
    if !crate::support::installed() || tools.iter().any(|t| satex::project::paths::which(t).is_err()) {
        return;
    }
    let root = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-xetex"));
    let (ours, theirs) = (root.join("ours"), root.join("theirs"));
    let doc = |body: &str| {
        format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n\\tableofcontents\n\\section{{Listed}}\n{body}\n\\end{{document}}\n"
        )
    };
    let build = |dir: &std::path::Path| {
        let out = crate::support::satex()
            .args(["compile", "-f", "doc.tex", "--format", "json", "--system", "satex", "--set", "engine=xetex"])
            .args(["--set", "limits.seconds=0", "--set", "compile.explain=false"])
            .env("SOURCE_DATE_EPOCH", "1700000000")
            .env("FORCE_SOURCE_DATE", "1")
            .current_dir(dir)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    for body in ["First text.", "Edited text."] {
        for dir in [&ours, &theirs] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("doc.tex"), doc(body)).unwrap();
        }
        let said = build(&ours);
        assert_eq!(said.matches("$ xdvipdfmx").count(), 1, "{said}");
        assert!(said.contains("$ xelatex") && said.contains("-no-pdf"), "{said}");
        let made = std::process::Command::new("latexmk")
            .args(["-xelatex", "-interaction=nonstopmode", "doc.tex"])
            .current_dir(&theirs)
            .output()
            .unwrap();
        assert!(theirs.join("doc.pdf").is_file(), "{}", String::from_utf8_lossy(&made.stdout));
        assert_eq!(pdf_text(&ours.join("doc.pdf")), pdf_text(&theirs.join("doc.pdf")), "{said}");
    }
    let said = build(&ours);
    assert!(said.contains("up to date"), "{said}");
    std::fs::remove_file(ours.join("doc.pdf")).unwrap();
    let said = build(&ours);
    assert!(ours.join("doc.pdf").is_file() && !said.contains("up to date"), "{said}");
}

/// A build whose read files, searched directories and clock are as the last rested build left them
/// runs no pass, as latexmk skips one. A file the document looked for and did not find is in no
/// `.fls`, so its appearing must rebuild. Pins: a skip that keeps a PDF a plain build would not give,
/// and a resumed snapshot that lost an `\input` to a descriptor the build was started with.
#[test]
fn the_satex_build_skips_only_what_cannot_change() {
    if !crate::support::installed()
        || satex::project::paths::which("pdflatex").is_err()
        || satex::project::paths::which("pdftotext").is_err()
    {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-skip"));
    let doc = "\\documentclass{article}\n\\begin{document}\nMain.\n\\IfFileExists{sub/extra.tex}{\\input{sub/extra}}{}\n\\end{document}\n";
    std::fs::write(dir.join("doc.tex"), doc).unwrap();
    // a fixed clock: the builds of this test fall in one minute or not, the skip may not tell
    let build = || {
        let satex = crate::support::satex();
        // a descriptor of the caller's, as `flock` or `make -j` hands one on
        let mut command = std::process::Command::new(if cfg!(unix) { "sh".as_ref() } else { satex.get_program() });
        if cfg!(unix) {
            command.args(["-c", "exec \"$0\" \"$@\" 9<&0"]).arg(satex.get_program());
        }
        for (name, value) in satex.get_envs() {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        let out = command
            .args(["compile", "-f", "doc.tex", "--format", "json", "--system", "satex"])
            .args(["--set", "limits.seconds=0", "--set", "compile.explain=false"])
            .env("SOURCE_DATE_EPOCH", "1700000000")
            .env("FORCE_SOURCE_DATE", "1")
            .current_dir(&dir)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        (said.contains("$ pdflatex"), pdf_text(&dir.join("doc.pdf")), said)
    };
    let (ran, text, said) = build();
    assert!(ran && text.contains("Main."), "{said}");
    let (ran, _, said) = build();
    assert!(!ran && said.contains("up to date"), "nothing changed, yet a pass ran: {said}");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/extra.tex"), "Extra.\n").unwrap();
    let (ran, text, said) = build();
    assert!(ran && text.contains("Extra."), "a file that was missing appeared: {said}");
    std::fs::write(dir.join("sub/extra.tex"), "Other.\n").unwrap();
    let (ran, text, said) = build();
    assert!(ran && text.contains("Other."), "a read file changed: {said}");
    let (ran, _, said) = build();
    assert!(!ran, "{said}");
}

/// An explained build whose logs, source, settings and analysed files are unchanged reuses that
/// build's records; an edit of an `\input` file explains anew. Pins: a stored explanation served
/// past a change it depends on.
#[test]
fn an_unchanged_build_reuses_its_explanation_only() {
    if !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-explained-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("doc.tex"),
        "\\documentclass{article}\n\\begin{document}\n\\input{part}\n\\end{document}\n",
    )
    .unwrap();
    std::fs::write(dir.join("part.tex"), "Some \\foo text.\n").unwrap();
    let build = || {
        let out = crate::support::satex()
            .args(["compile", "-f", "doc.tex", "--format", "json", "--system", "satex", "--set", "limits.seconds=0"])
            .args(["--set", "compile.wait=true"])
            .current_dir(&dir)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        let rows: Vec<serde_json::Value> =
            serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {said}"));
        (rows, said.contains("explained as the last build was"))
    };
    let fix = |rows: &[serde_json::Value]| {
        let row = rows.iter().find(|r| r["code"] == "undefined-control-sequence");
        let row = row.unwrap_or_else(|| panic!("no undefined name: {rows:?}"));
        row["fix"].as_str().unwrap_or_default().to_string()
    };
    let (first, reused) = build();
    assert!(!reused && fix(&first).contains("\\foo"), "{first:?}");
    let (second, reused) = build();
    assert!(reused && second == first, "{second:?}");
    std::fs::write(dir.join("part.tex"), "Some \\baz text.\n").unwrap();
    let (third, reused) = build();
    assert!(!reused && fix(&third).contains("\\baz"), "{third:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `satex compile` returns with the PDF: its messages are explained by rule at once, and a detached
/// satex analyzes the document and stores its findings. The next call with the same text gets those
/// records. After an edit that leaves a message as it was, the call repeats the last analysis' words
/// for it, marked as of an earlier text, while a new analysis runs. Pins: a build that waits for the
/// analysis, an explanation that never arrives, and one of an earlier text passed off as this one's.
#[test]
fn a_build_returns_before_its_explanation_and_shows_it_later() {
    if !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-aside"));
    let doc = |end: &str| {
        format!("\\documentclass{{article}}\n\\begin{{document}}\nSome \\foo text.\n{end}\\end{{document}}\n")
    };
    std::fs::write(dir.join("doc.tex"), doc("")).unwrap();
    let build = || {
        let out = crate::support::satex()
            .args(["compile", "-f", "doc.tex", "--format", "json", "--system", "satex", "--set", "limits.seconds=0"])
            .current_dir(&dir)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        let rows: Vec<serde_json::Value> =
            serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {said}"));
        let row = rows.iter().find(|r| r["code"] == "undefined-control-sequence");
        let fix = row.unwrap_or_else(|| panic!("no undefined name: {rows:?}"))["fix"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        (fix, said)
    };
    // The explanation of the current text: its key is written last. The aside runs at the lowest
    // priority and may wait long on a busy machine, so the test waits while it lives (its pid in
    // `doc.explaining`) and fails once it ended without explaining.
    let explained = |since: std::time::SystemTime| {
        let (key, pid) = (dir.join(".satex-build/doc.explained"), dir.join(".satex-build/doc.explaining"));
        let fresh = || std::fs::metadata(&key).and_then(|m| m.modified()).is_ok_and(|t| t >= since);
        let mine = || std::fs::metadata(&pid).and_then(|m| m.modified()).is_ok_and(|t| t >= since);
        let alive = || {
            let id = std::fs::read_to_string(&pid).unwrap_or_default();
            let ok = |o: std::process::Output| o.status.success();
            mine() && std::process::Command::new("kill").args(["-0", id.trim()]).output().is_ok_and(ok)
        };
        let begun = std::time::Instant::now();
        // backstops: the aside never seen, and one that never ends
        let (unseen, never) = (std::time::Duration::from_secs(600), std::time::Duration::from_secs(1800));
        let mut seen = false;
        while !fresh() && begun.elapsed() < never {
            // where no process can be asked (Windows), only the backstops end the wait
            if cfg!(unix) {
                let live = alive();
                if seen && !live {
                    break;
                }
                seen |= live;
            }
            if !seen && !mine() && begun.elapsed() > unseen {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // the key is written last: an aside that just ended may have written it
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(fresh(), "no explanation: the satex aside ended without one, or never started");
    };
    let start = std::time::SystemTime::now();
    let (fix, said) = build();
    assert!(!fix.contains("\\foo") && said.contains("explains the messages aside"), "{fix}\n{said}");
    explained(start);
    let (found, said) = build();
    assert!(found.contains("\\foo") && said.contains("explained as the last build was"), "{found}\n{said}");
    // an edit elsewhere: the message is the same, what was said of it is repeated and marked
    let edited = std::time::SystemTime::now();
    std::fs::write(dir.join("doc.tex"), doc("More.\n")).unwrap();
    let (fix, said) = build();
    assert!(fix.contains("\\foo") && fix.ends_with("(said by the analysis of an earlier text)"), "{fix}\n{said}");
    explained(edited);
    let (fix, _) = build();
    assert_eq!(fix, found);
}

/// mylatexformat replays the preamble's `\\openout`s at `\\begin{document}`. A `\\makeglossaries`
/// before another package breaks that replay ("Extra \\fi" in `\\MYLATEX@opens`), though a plain run
/// has no error. The dump proves its format on an empty body; the format then holds the lines before
/// the breaking one, and the passes read on from there. The board says where and why. Pins: the
/// format build reporting errors pdflatex has not, a pass lost to finding out, and a preamble whose
/// format is all or nothing.
#[test]
fn a_preamble_the_format_breaks_is_read_by_the_run() {
    let tools = ["pdflatex", "kpsewhich"];
    if !crate::support::installed()
        || tools.iter().any(|t| satex::project::paths::which(t).is_err())
        || ["mylatexformat.ltx", "glossaries.sty", "cleveref.sty"]
            .iter()
            .any(|f| std::process::Command::new("kpsewhich").arg(f).output().map_or(true, |o| o.stdout.is_empty()))
    {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-mylatex"));
    let doc = "\\documentclass{book}\n\\usepackage{glossaries}\\makeglossaries\\usepackage{cleveref}\n\
               \\begin{document}\n\\frontmatter\nHi.\n\\end{document}\n";
    std::fs::write(dir.join("m.tex"), doc).unwrap();
    for build in 0..2 {
        let (rows, said) = satex_build(&dir, "m.tex");
        assert!(rows.iter().all(|r| r["severity"] != "error"), "build {build}: {rows:?}\n{said}");
        // the proof found the break of the whole preamble: the format is its first line, the board says so
        let cut = said.contains("satex: format: used, preamble cut at line 2: breaks at \\begin{document}");
        assert_eq!(said.contains("-fmt="), build == 1, "build {build}: {said}");
        assert!(build == 0 || cut, "build {build}: {said}");
        let text = pdf_text(&dir.join("m.pdf"));
        assert!(text.contains(["Hi.", "Ho."][build]), "build {build}: {text}\n{said}");
        dumped(&dir, "m");
        std::fs::write(dir.join("m.tex"), doc.replace("Hi.", "Ho.")).unwrap();
    }
    // the passes still ran the cut-off lines: the glossary file is written
    assert!(dir.join("m.glo").is_file());
}

/// A preamble may end with `@` as a letter, also when a file it reads does, so the text can say
/// `\\@title`. The format reads such text as the preamble left it. Pins: a `\\makeatother` before the
/// dump, after which the PDF said "title" in math where its title belongs.
#[test]
fn a_format_keeps_the_at_sign_as_the_preamble_left_it() {
    let tools = ["pdflatex", "pdftotext", "kpsewhich"];
    if !crate::support::installed()
        || tools.iter().any(|t| satex::project::paths::which(t).is_err())
        || !found(&["mylatexformat.ltx", "glossaries.sty", "cleveref.sty"])
    {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-at-letter"));
    std::fs::write(dir.join("p.tex"), "\\title{My Own}\\makeatletter\n").unwrap();
    let cut = "\\usepackage{glossaries}\\makeglossaries\\usepackage{cleveref}\n";
    for (job, more) in [("whole", ""), ("cut", cut)] {
        let doc = format!(
            "\\documentclass{{article}}\n\\input{{p}}\n{more}\\begin{{document}}\\@title\\ Hi.\n\\end{{document}}\n"
        );
        for build in 0..2 {
            let name = format!("{job}.tex");
            std::fs::write(dir.join(&name), doc.replace("Hi.", ["Hi.", "Ho."][build])).unwrap();
            let (rows, said) = satex_build(&dir, &name);
            assert!(rows.iter().all(|r| r["severity"] != "error"), "{job} {build}: {rows:?}\n{said}");
            assert_eq!(said.contains("-fmt="), build == 1, "{job} {build}: {said}");
            let text = pdf_text(&dir.join(format!("{job}.pdf")));
            assert!(text.contains(["My Own Hi.", "My Own Ho."][build]), "{job} {build}: {text}\n{said}");
            dumped(&dir, job);
        }
    }
}

/// A page built on the format is the page LaTeX sets, with the same places and colors. The first
/// build reads the preamble, the second the format. Pins: the empty line and fill TeX adds to a page
/// before a dump, which moved an `[h]` figure down, and a preamble color held back until the first float.
#[test]
fn a_page_built_on_the_format_is_the_page_latex_sets() {
    let tools = ["pdflatex", "pdftoppm", "kpsewhich"];
    if !crate::support::installed()
        || tools.iter().any(|t| satex::project::paths::which(t).is_err())
        || !found(&["mylatexformat.ltx", "xcolor.sty"])
    {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-same-page"));
    let figure = "\\begin{figure}[h]\\rule{1cm}{2cm}\\caption{A}\\end{figure}";
    for (job, body) in [("float", figure), ("plain", "")] {
        let doc = format!(
            "\\documentclass{{article}}\n\\usepackage{{xcolor}}\\color{{blue}}\n\\begin{{document}}\n{body}\nHi.\n\\end{{document}}\n"
        );
        let name = format!("{job}.tex");
        let pages = [0, 1].map(|build| {
            // a comment is an edit, so the second build runs
            std::fs::write(dir.join(&name), format!("{doc}% {build}\n")).unwrap();
            let (_, said) = satex_build(&dir, &name);
            assert_eq!(said.contains("-fmt="), build == 1, "{job} {build}: {said}");
            dumped(&dir, job);
            let pdf = dir.join(format!("{job}.pdf"));
            std::process::Command::new("pdftoppm").args(["-r", "40"]).arg(pdf).output().unwrap().stdout
        });
        assert!(!pages[0].is_empty() && pages[0] == pages[1], "{job}: the format sets another page");
    }
}

/// A preamble error and warning are reported even when the preamble comes from a format: the error
/// keeps the format unused, the warning is read from the dump's log, also in later builds that reuse
/// it. Pins: messages lost to the format.
#[test]
fn the_satex_build_reports_what_the_preamble_says() {
    if !crate::support::installed()
        || satex::project::paths::which("pdflatex").is_err()
        || std::process::Command::new("kpsewhich")
            .arg("mylatexformat.ltx")
            .output()
            .map_or(true, |o| o.stdout.is_empty())
    {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-own-preamble"));
    std::fs::write(
        dir.join("bad.tex"),
        "\\documentclass{article}\n\\newcommand{\\section}{Oops}\n\\begin{document}\nHi.\n\\end{document}\n",
    )
    .unwrap();
    let (rows, said) = satex_build(&dir, "bad.tex");
    assert!(rows.iter().any(|r| r["severity"] == "error" && r["line"] == 2), "{rows:?}\n{said}");
    dumped(&dir, "bad");
    std::fs::write(dir.join("bad.tex"), std::fs::read_to_string(dir.join("bad.tex")).unwrap().replace("Hi.", "Ho."))
        .unwrap();
    let (rows, said) = satex_build(&dir, "bad.tex");
    assert!(rows.iter().any(|r| r["severity"] == "error" && r["line"] == 2), "{rows:?}\n{said}");
    // the format ends before the line with the error, which each pass reads and reports itself
    assert!(said.contains("-fmt=") && said.contains("preamble cut at line 2: bad.tex:2:"), "{said}");
    let warned = "\\documentclass{article}\n\\makeatletter\\PackageWarningNoLine{demo}{said in the preamble}\n\
                  \\begin{document}\nHi.\n\\end{document}\n";
    for build in 0..2 {
        // another body each build: an unchanged one is not built again
        std::fs::write(dir.join("warn.tex"), warned.replace("Hi.", ["Hi.", "Ho."][build])).unwrap();
        let (rows, said) = satex_build(&dir, "warn.tex");
        // the first build reads the preamble itself, the second the format dumped meanwhile
        assert_eq!(said.contains("-fmt="), build == 1, "{said}");
        dumped(&dir, "warn");
        let found = rows.iter().any(|r| r["message"].as_str().is_some_and(|m| m.contains("said in the preamble")));
        assert!(found, "build {build}: {rows:?}\n{said}");
    }
}

/// The playground keeps a page's image across builds while its key (`pagekeys`) is unchanged.
/// Pins: equal keys draw equal pixels (pdftocairo), and a changed page gets another key: two pages
/// of rules (INITEX has no font map), the second widened.
#[test]
fn a_page_keeps_its_key_only_while_it_draws_alike() {
    let tools = ["pdftex", "qpdf", "pdftocairo"];
    if tools.iter().any(|t| satex::project::paths::which(t).is_err()) {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-pagekeys-{}", std::process::id()));
    let build = |name: &str, second: &str| {
        let at = dir.join(name);
        std::fs::create_dir_all(&at).unwrap();
        let page = |text: &str| format!("\\shipout\\hbox{{{text}}}\n");
        let text = format!(
            "\\catcode`\\{{=1 \\catcode`\\}}=2 \\pdfoutput=1 \\pdfpagewidth=200pt \\pdfpageheight=200pt\n{}{}\\end\n",
            page("\\vrule width 30pt height 20pt"),
            page(second)
        );
        std::fs::write(at.join("p.tex"), text).unwrap();
        let status = std::process::Command::new("pdftex")
            .args(["-ini", "-interaction=nonstopmode", "p.tex"])
            .current_dir(&at)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
        let pdf = at.join("p.pdf");
        let png = |n: u32| {
            let out = std::process::Command::new("pdftocairo")
                .args(["-png", "-singlefile", "-f", &n.to_string(), "-l", &n.to_string()])
                .arg(&pdf)
                .arg(at.join(format!("page{n}")))
                .status()
                .unwrap();
            assert!(out.success());
            std::fs::read(at.join(format!("page{n}.png"))).unwrap()
        };
        (satex::cli::gui::compile::pagekeys(&pdf), png(1), png(2))
    };
    let (a, a1, a2) = build("a", "\\vrule width 10pt height 20pt");
    let (b, b1, b2) = build("b", "\\vrule width 40pt height 20pt");
    assert_eq!((a.len(), b.len()), (2, 2), "{a:?} {b:?}");
    // the first page draws alike: one key
    assert_eq!(a[0], b[0]);
    assert_eq!(a1, b1);
    // the second does not: another key
    assert_ne!(a2, b2);
    assert_ne!(a[1], b[1]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A warm engine (pre-started on its format, blocked opening the main file) is pdfTeX started on a
/// named pipe in the main file's place. Fed the text when a build asks, it writes the PDF, SyncTeX
/// and log a fresh run writes, byte for byte. Pins that the pipe leaves no trace: TeX opens the name
/// it was given (tex.web § 537), and the real file takes the pipe's place before TeX reads a line,
/// for any later open by name.
#[cfg(unix)]
#[test]
fn an_engine_fed_through_a_pipe_writes_what_a_fresh_one_writes() {
    let tools = ["pdftex", "mkfifo"];
    if tools.iter().any(|t| satex::project::paths::which(t).is_err()) {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-warm-{}", std::process::id()));
    let text = "\\catcode`\\{=1 \\catcode`\\}=2 \\pdfoutput=1 \\pdfpagewidth=200pt \\pdfpageheight=200pt\n\
                \\shipout\\hbox{\\vrule width 30pt height 20pt}\n\\end\n";
    let run = |at: &std::path::Path, warm: bool| {
        std::fs::create_dir_all(at).unwrap();
        let main = at.join("w.tex");
        let mut engine = std::process::Command::new("pdftex");
        engine
            .args(["-ini", "-interaction=nonstopmode", "-synctex=-1", "w.tex"])
            .current_dir(at)
            .env("SOURCE_DATE_EPOCH", "1")
            .env("FORCE_SOURCE_DATE", "1")
            .stdout(std::process::Stdio::null());
        if !warm {
            std::fs::write(&main, text).unwrap();
            assert!(engine.status().unwrap().success());
        } else {
            assert!(std::process::Command::new("mkfifo").arg(&main).status().unwrap().success());
            let mut child = engine.spawn().unwrap();
            // the engine waits in the open; the writer's open ends that wait
            let mut pipe = std::fs::OpenOptions::new().write(true).open(&main).unwrap();
            std::fs::write(at.join("w.next"), text).unwrap();
            std::fs::rename(at.join("w.next"), &main).unwrap();
            std::io::Write::write_all(&mut pipe, text.as_bytes()).unwrap();
            drop(pipe);
            assert!(child.wait().unwrap().success());
        }
        ["w.pdf", "w.synctex"].map(|f| std::fs::read(at.join(f)).unwrap())
    };
    let fresh = run(&dir.join("fresh"), false);
    // the same directory name: SyncTeX names the input by its full path
    let _ = std::fs::remove_dir_all(dir.join("fresh"));
    let warm = run(&dir.join("fresh"), true);
    assert!(fresh[0] == warm[0], "the PDF differs");
    assert!(fresh[1] == warm[1], "the SyncTeX data differs");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A run by hand in a `satex gui` build directory finds the warm engine's pipe where the main file
/// was (crates/cli/src/cli/warm.rs): it must not wait on it forever. Pins that the kept text goes back in
/// place and the run reads it.
#[cfg(target_os = "linux")]
#[test]
fn a_run_by_hand_never_waits_on_the_warm_engines_pipe() {
    if satex::project::paths::which("mkfifo").is_err() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-warm-pipe-{}", std::process::id()));
    let warm = dir.join(".satex-build").join("warm");
    std::fs::create_dir_all(&warm).unwrap();
    let text = "\\relax\n";
    std::fs::write(warm.join("source"), text).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(dir.join("main.tex")).status().unwrap().success());
    let mut run = crate::support::satex()
        .args(["--format", "json", "query", "tokens", "-f", "main.tex"])
        .current_dir(&dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // a run that waits on the pipe is stopped by the test, not left behind
    let deadline = std::time::Instant::now() + crate::support::under_load(std::time::Duration::from_secs(60));
    while run.try_wait().unwrap().is_none() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let done = run.try_wait().unwrap().is_some();
    if !done {
        let _ = run.kill();
    }
    assert!(done, "the run waited on the pipe");
    assert_eq!(std::fs::read_to_string(dir.join("main.tex")).unwrap(), text);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Pins the reaper giving up once the engine's record vanished with a removed `.satex-build` (test builds left pdflatex
/// waiting on its pipe for days), and a thousand `hello⟨pid⟩.fls` of ended engines copied with every build of `satex
/// gui`. `cat` waits in the open of the pipe, as pdfTeX does.
#[cfg(target_os = "linux")]
#[test]
fn a_warm_engine_whose_build_directory_is_removed_still_ends() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-warm-orphan"));
    let (keep, out) = (dir.join("keep"), dir.join("out"));
    let warm = keep.join("warm");
    std::fs::create_dir_all(&warm).unwrap();
    std::fs::create_dir_all(&out).unwrap();
    let pipe = warm.join("pipe");
    assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    let command = format!("cat\n--\n{}\n-output-directory={}", pipe.display(), out.display());
    std::fs::write(warm.join("spec"), format!("{}\n{command}", dir.display())).unwrap();
    let mut reaper = crate::support::satex().arg("--warm-reap").arg(&keep).spawn().unwrap();
    let engine = warm_engine(&warm);
    // the recorder's first file, and a document's own, which ends in the same digits
    let (left, own) = (out.join(format!("hello{engine}.fls")), out.join(format!("notes1{engine}.fls")));
    std::fs::write(&left, "PWD x\n").unwrap();
    std::fs::write(&own, "PWD x\n").unwrap();
    // the reaper has read the record before its keep goes
    crate::support::settled(reaper.id(), std::time::Duration::from_millis(500));
    std::fs::remove_dir_all(&keep).unwrap();
    let deadline = std::time::Instant::now() + crate::support::under_load(std::time::Duration::from_secs(70));
    let ended = loop {
        match reaper.try_wait().unwrap() {
            Some(_) => break true,
            None if std::time::Instant::now() > deadline => break false,
            None => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    };
    // the engine dies with its reaper
    let _ = reaper.kill();
    let _ = reaper.wait();
    assert!(ended, "the engine {engine} outlived its minute");
    assert!(!left.exists() && own.exists(), "the recorder's file of the ended engine stays, or a document's went");
}

/// The process the reaper of `warm` started.
#[cfg(target_os = "linux")]
fn warm_engine(warm: &std::path::Path) -> u32 {
    loop {
        match std::fs::read_to_string(warm.join("engine")).ok().and_then(|t| t.lines().next()?.parse().ok()) {
            Some(pid) => break pid,
            None => std::thread::sleep(std::time::Duration::from_millis(10)),
        }
    }
}

/// memoize in satex's own build: `extract=no` is set before the document, and the build extracts
/// each new extern with memoize's own TeX method between passes. No shell escape and no Perl or
/// Python module is needed. The PDF shows each picture once and no extern page; the next build
/// includes every extern and compiles no picture again. Pins: a TeX Live without Perl's PDF::API2
/// errors on every pdflatex run with memoize's default `extract=perl`, and pictures were compiled on
/// every build.
#[test]
fn the_satex_build_extracts_memoize_externs_itself() {
    let tools = ["pdflatex", "pdftex", "pdftotext", "kpsewhich"];
    if !crate::support::installed()
        || tools.iter().any(|t| satex::project::paths::which(t).is_err())
        || std::process::Command::new("kpsewhich").arg("memoize.sty").output().map_or(true, |o| o.stdout.is_empty())
    {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-memoize"));
    let doc = "\\documentclass{article}\n\\usepackage{memoize}\n\\usepackage{tikz}\n\\begin{document}\nPICTURE\n\
               \\begin{tikzpicture}\\node{first};\\end{tikzpicture}\n\
               \\begin{tikzpicture}\\node{second};\\end{tikzpicture}\n\\end{document}\n";
    let pages = |text: &str| text.matches('\u{c}').count();
    // the first build compiles both pictures, extracts both, and its last pass includes them
    std::fs::write(dir.join("doc.tex"), doc.replace("PICTURE", "Pictures:")).unwrap();
    let (rows, said) = satex_build(&dir, "doc.tex");
    assert!(rows.iter().all(|r| r["severity"] != "error"), "{rows:?}\n{said}");
    assert_eq!(said.matches("$ pdftex").count(), 2, "one extraction per picture: {said}");
    let text = pdf_text(&dir.join("doc.pdf"));
    assert_eq!((pages(&text), text.matches("first").count()), (1, 1), "an extern page is left: {text}");
    let externs = |dir: &std::path::Path| {
        let memo = std::fs::read_dir(dir.join("doc.memo.dir")).unwrap().flatten();
        memo.filter(|e| e.path().extension().is_some_and(|x| x == "pdf")).count()
    };
    assert_eq!(externs(&dir), 2);
    // an edit beside the pictures: both are read from their memos, none extracted again
    std::fs::write(dir.join("doc.tex"), doc.replace("PICTURE", "Edited:")).unwrap();
    let (_, said) = satex_build(&dir, "doc.tex");
    assert_eq!(said.matches("$ pdftex").count(), 0, "a picture was compiled again: {said}");
    let mmz = std::fs::read_to_string(dir.join("doc.mmz")).unwrap();
    assert!(!mmz.contains("\\mmzNewExtern") && mmz.matches("\\mmzUsedExtern").count() == 2, "{mmz}");
}

/// `compile.warm` from the command line: the next build's pass goes to the engine the last one left
/// waiting on a pipe under `.satex-build`, given the main file's place. The engine runs in the
/// project's directory, so names mean what they mean to a fresh engine: `\input{../shared}`, a file
/// behind a symbolic link, the main file opened by its own name. The main file is never a pipe. With
/// the clock fixed, the PDF, log (but its memory statistics) and SyncTeX data of a warm pass are a
/// fresh pass's, byte for byte. Pins: a warm build in a copy of the project that found no
/// `../shared.tex`, the CLI stopping its own warm engine, the pipe's name left in the log or SyncTeX
/// data, and an engine started under another `TEXINPUTS` taken for the one a pass would start.
#[test]
#[cfg(target_os = "linux")]
fn a_warm_build_writes_what_a_fresh_build_writes() {
    let tools = ["pdflatex", "gzip", "mkfifo"];
    if !crate::support::installed() || tools.iter().any(|t| satex::project::paths::which(t).is_err()) {
        return;
    }
    let root = crate::support::scratch_dir(crate::support::tmp_root().join("satex-warm-cli"));
    let dir = root.join("proj");
    for d in ["proj", "real"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    std::fs::write(root.join("shared.tex"), "Shared above.\n").unwrap();
    std::fs::write(root.join("real/a.tex"), "Behind a link.\n").unwrap();
    std::os::unix::fs::symlink("../real", dir.join("sub")).unwrap();
    let doc = |body: &str| {
        format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\input{{../shared}}\\input{{sub/a}}\n\
             \\IfFileExists{{doc.tex}}{{\\newread\\r\\openin\\r=doc.tex \\read\\r to\\first\\closein\\r Named.}}{{}}\n\
             \\end{{document}}\n"
        )
    };
    let build_under = |warm: &str, texinputs: &str| {
        let out = crate::support::satex()
            .args(["compile", "-f", "doc.tex", "--format", "json", "--system", "satex"])
            .args(["--set", "limits.seconds=0", "--set", "compile.explain=false", "--set"])
            .arg(format!("compile.warm={warm}"))
            .args(["--set", "compile.snapshots=off"])
            .env("TEXINPUTS", texinputs)
            .env("SOURCE_DATE_EPOCH", "1700000000")
            .env("FORCE_SOURCE_DATE", "1")
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(std::fs::symlink_metadata(dir.join("doc.tex")).unwrap().is_file(), "the project's file is no pipe");
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    let build = |warm: &str| build_under(warm, ".:");
    let wrote = || {
        let synctex = std::process::Command::new("gzip").arg("-dc").arg(dir.join("doc.synctex.gz")).output().unwrap();
        (std::fs::read(dir.join("doc.pdf")).unwrap(), std::fs::read(dir.join("doc.log")).unwrap(), synctex.stdout)
    };
    std::fs::write(dir.join("doc.tex"), doc("First text.")).unwrap();
    assert!(!build("true").contains("(warm)"), "a first build has no engine waiting");
    dumped(&dir, "doc");
    // An edit each time, so no build is skipped. The engine reads the clock's minute as it starts.
    // Under load it may still load its format: wait until it is seen in its open.
    let record = dir.join(".satex-build/warm/engine");
    let waits = || {
        for _ in 0..300 {
            let pid = std::fs::read_to_string(&record).ok().and_then(|r| r.lines().next().map(str::to_string));
            // No engine, one gone, or one waiting: nothing to wait for.
            let Some(wchan) = pid.and_then(|p| std::fs::read_to_string(format!("/proc/{p}/wchan")).ok()) else {
                return;
            };
            if wchan.trim() == "wait_for_partner" {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    };
    let mut warm = None;
    for i in 0..4 {
        waits();
        std::fs::write(dir.join("doc.tex"), doc(&format!("Edit {i}."))).unwrap();
        if build("true").contains("(warm)") {
            warm = Some((i, wrote()));
            break;
        }
    }
    // the engine waiting now started under this search path: a build under another starts its own
    if warm.is_some() {
        std::fs::write(dir.join("doc.tex"), doc("Elsewhere.")).unwrap();
        let said = build_under("true", ".:..:");
        assert!(said.contains("$ pdflatex") && !said.contains("(warm)"), "{said}");
    }
    if let Some(pid) = std::fs::read_to_string(&record).ok().and_then(|r| r.lines().next().map(str::to_string)) {
        let _ = std::process::Command::new("kill").arg(pid).status();
    }
    let (i, warm) = warm.expect("no pass went to the waiting engine");
    // the same text by a fresh engine
    std::fs::write(dir.join("doc.tex"), doc(&format!("Edit {i}."))).unwrap();
    let said = build("false");
    assert!(said.contains("$ pdflatex") && !said.contains("(warm)"), "{said}");
    let fresh = wrote();
    let text = pdf_text(&dir.join("doc.pdf"));
    for said in [format!("Edit {i}."), "Shared above.".into(), "Behind a link.".into(), "Named.".into()] {
        assert!(text.contains(&said), "no `{said}`: {text}");
    }
    assert!(warm.0 == fresh.0, "the PDF differs");
    // up to TeX's memory statistics: the pipe's longer name takes more of the string pool
    let said = |log: &[u8]| {
        let log = String::from_utf8_lossy(log).into_owned();
        log.split("Here is how much of TeX's memory you used").next().unwrap_or_default().to_string()
    };
    assert_eq!(said(&warm.1), said(&fresh.1), "the log differs");
    assert!(warm.2 == fresh.2 && !fresh.2.is_empty(), "the SyncTeX data differs");
}

/// Off a terminal the board says each step as `satex: label: text`: the plan, the format's state,
/// and every pass. The format lives in satex's cache, keyed by project and preamble. A fresh one is
/// dumped aside and used; a preamble edit dumps another beside it (a switched-back preamble finds
/// its own). Each pass's output counts are stored for the next progress bar.
/// Pins a format said to be used where it is not, one shared by two preambles, and lost stats.
#[test]
fn the_board_says_the_formats_state_build_by_build() {
    if !crate::support::installed()
        || satex::project::paths::which("pdflatex").is_err()
        || std::process::Command::new("kpsewhich")
            .arg("mylatexformat.ltx")
            .output()
            .map_or(true, |o| o.stdout.is_empty())
    {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-board"));
    let doc = |preamble: &str, body: &str| {
        format!("\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
    };
    let format = || std::fs::read_to_string(dir.join(".satex-build/doc.format")).unwrap();
    std::fs::write(dir.join("doc.tex"), doc("", "First.")).unwrap();
    let (_, said) = satex_build(&dir, "doc.tex");
    for line in ["satex: plan: pdflatex doc.tex", "satex: format: building in background", "satex: pass 1: "] {
        assert!(said.contains(line), "no `{line}`: {said}");
    }
    let passes = said.matches("satex: pass ").count();
    let stats = std::fs::read_to_string(dir.join(".satex-build/doc.stats")).unwrap();
    assert_eq!(stats.lines().count(), passes, "one line of counts per pass: {stats}");
    assert!(format().starts_with(own_cache(&dir).join("formats").to_str().unwrap()), "{}", format());
    dumped(&dir, "doc");
    std::fs::write(dir.join("doc.tex"), doc("", "Second.")).unwrap();
    let (_, said) = satex_build(&dir, "doc.tex");
    assert!(said.contains("satex: format: used") && said.contains("-fmt="), "{said}");
    let first = format();
    std::fs::write(dir.join("doc.tex"), doc("\\usepackage{amsmath}", "Second.")).unwrap();
    let (_, said) = satex_build(&dir, "doc.tex");
    assert!(said.contains("satex: format: building in background"), "{said}");
    assert_ne!(format(), first, "another preamble, another format");
    assert!(std::path::Path::new(&first).with_extension("fmt").is_file(), "the last preamble's format is kept");
    dumped(&dir, "doc");
}

/// A `satex compile --watch` started in `dir` with `args`, its stderr and stdout read as they come.
struct Watching {
    child: std::process::Child,
    said: std::sync::Arc<std::sync::Mutex<String>>,
}

impl Watching {
    fn start(dir: &std::path::Path, args: &[&str]) -> Watching {
        let mut child = crate::support::satex()
            .args(["compile", "-f", "doc.tex", "--watch", "--no-tui", "--system", "satex"])
            .args(["--set", "compile.explain=false"])
            .args(args)
            .current_dir(dir)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let said = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        for stream in [
            Box::new(child.stderr.take().unwrap()) as Box<dyn std::io::Read + Send>,
            Box::new(child.stdout.take().unwrap()),
        ] {
            let said = said.clone();
            std::thread::spawn(move || {
                let mut stream = stream;
                let mut chunk = [0u8; 4096];
                while let Ok(n @ 1..) = stream.read(&mut chunk) {
                    said.lock().unwrap().push_str(&String::from_utf8_lossy(&chunk[..n]));
                }
            });
        }
        Watching { child, said }
    }

    /// Waits until what it said past `from` holds `what`: the end of that, for the next wait.
    fn wait(&self, from: usize, what: &str) -> usize {
        let until = std::time::Instant::now() + crate::support::under_load(std::time::Duration::from_secs(120));
        loop {
            let said = self.said.lock().unwrap().clone();
            if let Some(at) = said.get(from..).and_then(|s| s.find(what)) {
                return from + at + what.len();
            }
            assert!(std::time::Instant::now() < until, "no `{what}` after {from}: {said}");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    fn said(&self) -> String {
        self.said.lock().unwrap().clone()
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

use std::io::Read as _;

/// A watch survives a build that fails and builds again at the edit that fixes it, saying what
/// came and went. Pins a watch that ends at the first TeX error or misses the fix.
#[test]
fn a_watch_recovers_from_a_failing_build() {
    if !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-watch"));
    let doc = |body: &str| format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    std::fs::write(dir.join("doc.tex"), doc("Fine.")).unwrap();
    let watch = Watching::start(&dir, &[]);
    let at = watch.wait(0, "watch: watching");
    std::fs::write(dir.join("doc.tex"), doc("Broken \\undefinedcommand.")).unwrap();
    // The first rebuild shows its findings and the status. Two streams: either may come first.
    let at = watch.wait(at, "Undefined control sequence").max(watch.wait(at, "watch: watching"));
    std::fs::write(dir.join("doc.tex"), doc("Fixed.")).unwrap();
    watch.wait(at, "satex: findings: 0 (+0 new, −1 fixed)");
}

/// The satex a watch starts aside explains one build and ends. Nothing else ends it: it is out of the
/// terminal's Ctrl+C. Pins a helper that took the watch's `--watch` and kept building after the watch
/// closed, one more per watch.
#[cfg(unix)]
#[test]
fn what_a_watch_starts_aside_ends_by_itself() {
    if !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-watch-aside"));
    let doc = "\\documentclass{article}\n\\begin{document}\nSome \\foo text.\n\\end{document}\n";
    std::fs::write(dir.join("doc.tex"), doc).unwrap();
    let watch = Watching::start(&dir, &["--set", "compile.explain=true"]);
    let bound = std::time::Duration::from_secs(60);
    let pid = || std::fs::read_to_string(dir.join(".satex-build/doc.explaining")).ok().filter(|p| !p.trim().is_empty());
    let explained = || dir.join(".satex-build/doc.explained").exists();
    assert!(crate::support::poll(bound, || pid().is_some() && explained()), "no explanation: {}", watch.said());
    let pid = pid().unwrap();
    let kill =
        |how: &str| std::process::Command::new("kill").args([how, pid.trim()]).output().unwrap().status.success();
    let ended = crate::support::poll(bound, || !kill("-0"));
    if !ended {
        kill("-9");
    }
    assert!(ended, "the satex aside ({pid}) still runs: {}", watch.said());
}

/// Explanations made aside take turns on a machine, whatever document they are for. Pins one for each
/// of 25 documents compiled at once: eleven analyses side by side took more than 6 GB.
#[test]
fn an_explanation_aside_waits_for_its_turn() {
    if !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-turn"));
    let doc = "\\documentclass{article}\n\\begin{document}\nSome \\foo text.\n\\end{document}\n";
    std::fs::write(dir.join("doc.tex"), doc).unwrap();
    let turn = std::fs::File::create(dir.join("machine.aside")).unwrap();
    turn.lock().unwrap();
    let out = crate::support::satex()
        .args(["compile", "-f", "doc.tex", "--system", "satex", "--set", "limits.seconds=0"])
        .env("SATEX_BACKGROUND_LOCK", dir.join("machine.run"))
        .current_dir(&dir)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(said.contains("explains the messages aside"), "{said}");
    let explained = || dir.join(".satex-build/doc.explained").exists();
    std::thread::sleep(std::time::Duration::from_secs(5));
    assert!(!explained(), "explained while another one had the turn");
    drop(turn);
    assert!(crate::support::poll(std::time::Duration::from_secs(120), explained), "no explanation in its turn");
}

/// A watch skips the build of an edit pdfTeX cannot read: inside a comment, by the analysis'
/// incremental plugins (`comment_edit`). After a `\catcode` makes `%` a character, the same edit
/// is text and is built. Pins a skip that keeps a stale PDF and a watch that builds for comments.
#[test]
fn a_watch_skips_only_edits_pdftex_cannot_read() {
    if !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    for (live, body) in [(false, "Text. % NOTE\n"), (true, "\\catcode`\\%=12\nText % NOTE\n")] {
        let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-compile-skip-{live}")));
        let doc = |note: &str| {
            format!(
                "\\documentclass{{article}}\n\\begin{{document}}\n{}\\end{{document}}\n",
                body.replace("NOTE", note)
            )
        };
        std::fs::write(dir.join("doc.tex"), doc("first")).unwrap();
        let watch = Watching::start(&dir, &[]);
        // the run that judges edits is made aside: the watch builds every edit until it is there
        let at = watch.wait(0, "satex: skips: ready");
        std::fs::write(dir.join("doc.tex"), doc("second")).unwrap();
        let what = if live { "satex: changed: doc.tex" } else { "unchanged output, skipped (comment_edit)" };
        let at = watch.wait(at, what);
        assert!(!watch.said()[..at].contains(if live { "skipped" } else { "satex: changed:" }), "{}", watch.said());
    }
}

/// On a terminal one writer draws at a time: while a build runs, the analysis' progress rows stay
/// away, and latexmk's build says its passes as satex's own does. Pins "reading the project" drawn
/// into latexmk's output, over the build's lines and over the full screen.
#[test]
#[cfg(target_os = "linux")]
fn a_build_has_the_terminal_to_itself() {
    let tools = ["pdflatex", "latexmk", "script"];
    if !crate::support::installed() || tools.iter().any(|t| satex::project::paths::which(t).is_err()) {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-one-writer"));
    std::fs::write(dir.join("doc.tex"), "\\documentclass{article}\n\\begin{document}\nHi.\n\\end{document}\n").unwrap();
    for system in ["latexmk", "satex"] {
        let set = "--set compile.explain=false";
        let command = format!("{} compile -f doc.tex --no-tui --system {system} {set}", env!("CARGO_BIN_EXE_satex"));
        let out = std::process::Command::new("script")
            .args(["-qfec", &command, "/dev/null"])
            .env("SATEX_CACHE", crate::support::test_cache())
            .env("SATEX_NO_SETUP", "1")
            .env("XDG_CONFIG_HOME", crate::support::user_config())
            .current_dir(&dir)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout).into_owned();
        let build = said.find("build").and_then(|at| Some(&said[at..at + said[at..].find("done")?]));
        let build = build.unwrap_or_else(|| panic!("{system}: no build from start to end: {said}"));
        assert!(build.contains("pass 1") || build.contains("up to date"), "{system}: {build}");
        for other in ["reading the project", "\x1b[?2026h", "This is pdfTeX", "Latexmk:"] {
            assert!(!build.contains(other), "{system}: {other:?} in {build}");
        }
    }
}

/// `satex compile --tui` takes the alternate screen and gives it back at `q`. Run in a
/// pseudo-terminal (`script`, which reports no size), the screen shows its header and the output ends
/// on the main screen. Pins a terminal left in raw mode or on the alternate screen.
#[test]
#[cfg(target_os = "linux")]
fn the_full_screen_gives_the_terminal_back_at_q() {
    if !crate::support::installed() || ["pdflatex", "script"].iter().any(|t| satex::project::paths::which(t).is_err()) {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-tui"));
    std::fs::write(dir.join("doc.tex"), "\\documentclass{article}\n\\begin{document}\nHi.\n\\end{document}\n").unwrap();
    let command =
        format!("{} compile -f doc.tex --tui --system satex --set compile.explain=false", env!("CARGO_BIN_EXE_satex"));
    let mut child = std::process::Command::new("script")
        .args(["-qfec", &command, "/dev/null"])
        .env("SATEX_CACHE", crate::support::test_cache())
        // a container sets none, and without one no terminal takes a full screen
        .env("TERM", "xterm-256color")
        .env("SATEX_NO_SETUP", "1")
        .env("XDG_CONFIG_HOME", crate::support::user_config())
        .current_dir(&dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = child.stdout.take().unwrap();
    let (enter, leave) = ("\x1b[?1049h", "\x1b[?1049l");
    let mut seen = Vec::new();
    let mut chunk = [0u8; 4096];
    // The output file on screen (redraws change cells only, so a longer text is not one run), then q
    while !String::from_utf8_lossy(&seen).contains("doc.pdf") {
        let n = out.read(&mut chunk).unwrap();
        assert!(n > 0, "the screen ended early: {}", String::from_utf8_lossy(&seen));
        seen.extend_from_slice(&chunk[..n]);
    }
    std::io::Write::write_all(child.stdin.as_mut().unwrap(), b"q").unwrap();
    out.read_to_end(&mut seen).unwrap();
    let status = child.wait().unwrap();
    let seen = String::from_utf8_lossy(&seen);
    let (opened, closed) = (seen.find(enter), seen.rfind(leave));
    assert!(status.success(), "{seen}");
    assert!(opened.zip(closed).is_some_and(|(o, c)| o < c), "the screen was not left: {seen}");
    assert!(seen.contains("satex compile") && seen.contains("doc.tex"), "{seen}");
}

/// Whether `kpsewhich` finds each of `files`: the tests of the format need mylatexformat.
fn found(files: &[&str]) -> bool {
    files.iter().all(|f| std::process::Command::new("kpsewhich").arg(f).output().is_ok_and(|o| !o.stdout.is_empty()))
}

/// Waits until a format of `job` under `dir`'s own cache has its key: the dump and its proof are
/// done. The latexmk build names no format in its keep, so the cache is searched.
fn dumped_in_cache(dir: &std::path::Path, job: &str) -> String {
    let until = std::time::Instant::now() + crate::support::under_load(std::time::Duration::from_secs(60));
    loop {
        let key = std::fs::read_dir(own_cache(dir).join("formats"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path().join(format!("{job}.key")))
            .find(|k| k.is_file());
        if let Some(key) = key {
            return std::fs::read_to_string(key).unwrap();
        }
        assert!(std::time::Instant::now() < until, "no format key after a minute");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// A latexmkrc's `ensure_path('TEXINPUTS', …)` finds a package of the project's own, and the dump runs
/// in latexmk's environment, so the format holds the package. Each latexmk pass asks for the format
/// as it starts (`--compile-format`). The passes write to an aux directory; `-progname` keeps web2c
/// from naming the program after the format's path, whose recorder file under `-output-directory`
/// could not be opened. Pins: the dump failing on `File … not found` where latexmk's passes find it
/// (a bare "dump failed"), a format used only from the build after the one that saw it done, and a
/// pass lost to the recorder.
#[test]
fn a_latexmk_build_dumps_with_its_rc_paths_and_asks_for_the_format_each_pass() {
    if !crate::support::installed()
        || ["pdflatex", "latexmk", "pdftotext"].iter().any(|t| satex::project::paths::which(t).is_err())
        || !found(&["mylatexformat.ltx"])
    {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-latexmk-fmt"));
    std::fs::create_dir_all(dir.join("lib/own")).unwrap();
    std::fs::write(
        dir.join(".latexmkrc"),
        "use Cwd;\nensure_path('TEXINPUTS', getcwd() . '/lib/own');\n$aux_dir = 'build';\n$out_dir = '.';\n",
    )
    .unwrap();
    std::fs::write(dir.join("lib/own/ownpkg.sty"), "\\ProvidesPackage{ownpkg}\\newcommand\\own{Own}\n").unwrap();
    let doc = |body: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage{{ownpkg}}\n\\begin{{document}}\n\\own{{}} {body}\n\\end{{document}}\n"
        )
    };
    let build = || {
        let out = crate::support::satex()
            .env("SATEX_CACHE", own_cache(&dir))
            .args(["compile", "-f", "doc.tex", "--format", "json", "--system", "latexmk"])
            .args(["--set", "limits.seconds=0", "--set", "compile.explain=false", "--set", "compile.trust=true"])
            .current_dir(&dir)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    std::fs::write(dir.join("doc.tex"), doc("First.")).unwrap();
    let said = build();
    assert!(said.contains(satex::cli::compile::FORMAT), "the passes never ask for the format: {said}");
    let key = dumped_in_cache(&dir, "doc");
    assert!(!key.contains("unusable") && !key.contains("cut"), "{key}");
    std::fs::write(dir.join("doc.tex"), doc("Second.")).unwrap();
    let said = build();
    let log = std::fs::read_to_string(dir.join("build/doc.log")).unwrap();
    assert!(log.contains("(mylatexformat)Info: start reading document"), "no pass read the format: {said}\n{log}");
    assert!(pdf_text(&dir.join("doc.pdf")).contains("Own Second."), "{said}");
}

/// A main file with a space in its name: TeX takes a file name only up to a space unless it is
/// quoted, so mylatexformat was given `m` and the dump failed. Pins the quoted name.
#[test]
fn a_main_file_with_a_space_dumps_its_format() {
    if !crate::support::installed()
        || satex::project::paths::which("pdflatex").is_err()
        || !found(&["mylatexformat.ltx"])
    {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-space"));
    let doc = |body: &str| {
        format!("\\documentclass{{article}}\n\\usepackage{{amsmath}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
    };
    std::fs::write(dir.join("my doc.tex"), doc("One.")).unwrap();
    satex_build(&dir, "my doc.tex");
    let key = dumped_in_cache(&dir, "my doc");
    assert!(!key.contains("unusable") && !key.contains("cut"), "{key}");
    std::fs::write(dir.join("my doc.tex"), doc("Two.")).unwrap();
    let (rows, said) = satex_build(&dir, "my doc.tex");
    assert!(rows.iter().all(|r| r["severity"] != "error") && said.contains("-fmt="), "{rows:?}\n{said}");
}

/// A format is the image of one engine: TeX stops on another's before it opens a log. A format the
/// engine refuses costs the build one pass, never its PDF, and another `pdftex` in `PATH` (a second
/// TeX Live) has formats of its own. Pins the build that gave neither PDF nor log after a change of
/// TeX Live, whose files the old format's key still found unchanged.
#[test]
#[cfg(unix)]
fn a_format_of_another_engine_never_costs_the_build() {
    if !crate::support::installed()
        || ["pdflatex", "pdftotext"].iter().any(|t| satex::project::paths::which(t).is_err())
        || !found(&["mylatexformat.ltx"])
    {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-engine"));
    let doc = |body: &str| format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
    std::fs::write(dir.join("e.tex"), doc("One.")).unwrap();
    satex_build(&dir, "e.tex");
    dumped_in_cache(&dir, "e");
    for format in std::fs::read_dir(own_cache(&dir).join("formats")).unwrap().flatten() {
        std::fs::write(format.path().join("e.fmt"), "no format of this engine").unwrap();
    }
    std::fs::write(dir.join("e.tex"), doc("Two.")).unwrap();
    let (rows, said) = satex_build(&dir, "e.tex");
    assert!(said.contains("-fmt=") && rows.iter().all(|r| r["severity"] != "error"), "{rows:?}\n{said}");
    assert!(pdf_text(&dir.join("e.pdf")).contains("Two."), "{said}");
    // another engine in front of the first: none of its formats is there yet
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let real = satex::project::paths::which("pdftex").unwrap();
    std::fs::write(bin.join("pdftex"), format!("#!/bin/sh\nexec '{}' \"$@\"\n", real.display())).unwrap();
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(bin.join("pdftex"), mode).unwrap();
    std::fs::write(dir.join("e.tex"), doc("Three.")).unwrap();
    let path = std::env::join_paths(
        std::iter::once(bin).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())),
    );
    let (_, said) = satex_build_under(&dir, "e.tex", Some(path.unwrap()));
    assert!(!said.contains("-fmt=") && !said.contains("unusable"), "{said}");
}

/// A preamble's `filecontents` writes its file with an `\\immediate\\openout`, which mylatexformat
/// defers to the job: the dump fails ("Missing number"). The format holds the lines before it, the
/// passes write the file, and the board names the first error and its line, while the dump's log
/// stays beside the format. Pins the bare "dump failed" and a log overwritten by the next dump.
#[test]
fn a_preamble_that_does_not_dump_whole_dumps_its_prefix() {
    if !crate::support::installed()
        || ["pdflatex", "pdftotext"].iter().any(|t| satex::project::paths::which(t).is_err())
        || !found(&["mylatexformat.ltx"])
    {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-prefix"));
    let doc = |body: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage{{amsmath}}\n\\begin{{filecontents}}[overwrite]{{loc.sty}}\n\
             \\ProvidesPackage{{loc}}\\newcommand\\loc{{Loc}}\n\\end{{filecontents}}\n\\usepackage{{loc}}\n\
             \\begin{{document}}\n\\loc{{}} {body}\n\\end{{document}}\n"
        )
    };
    std::fs::write(dir.join("p.tex"), doc("One.")).unwrap();
    satex_build(&dir, "p.tex");
    let key = dumped_in_cache(&dir, "p");
    assert!(key.contains("cut: cut at line 3: p.tex:"), "{key}");
    std::fs::write(dir.join("p.tex"), doc("Two.")).unwrap();
    let (rows, said) = satex_build(&dir, "p.tex");
    assert!(rows.iter().all(|r| r["severity"] != "error"), "{rows:?}\n{said}");
    assert!(said.contains("satex: format: used, preamble cut at line 3: p.tex:") && said.contains("-fmt="), "{said}");
    assert!(pdf_text(&dir.join("p.pdf")).contains("Loc Two."), "{said}");
    let logs = std::fs::read_dir(own_cache(&dir).join("formats")).unwrap().flatten();
    assert!(logs.into_iter().any(|e| e.path().join("p.failed.log").is_file()), "the failed dump's log is gone");
}

/// The `\\@writefile` lines of the `.aux` go to their lists (`.toc`, `.lof`) when the pass reads its
/// own `.aux` at its end; the next pass's read writes nothing (no list is open then). A caption edit
/// in a document without a list of figures changes only such a line, so the build rests after one
/// pass. Its `.aux` and PDF are byte for byte those of a full latexmk build (dates fixed; a `%&` line
/// keeps the preamble format out, whose preloaded fonts number the PDF's font resources otherwise).
/// Pins a second pass for a change no pass reads, and a rest the full build would not reach.
#[test]
fn a_change_only_the_writing_pass_reads_needs_no_second_pass() {
    if !crate::support::installed() || ["pdflatex", "latexmk"].iter().any(|t| satex::project::paths::which(t).is_err())
    {
        return;
    }
    let root = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-unread"));
    let (ours, theirs) = (root.join("ours"), root.join("theirs"));
    let doc = |caption: &str| {
        format!(
            "%&pdflatex\n\\documentclass{{article}}\n\\begin{{document}}\n\\section{{One}}\\label{{one}}\nSee \\ref{{one}}.\n\
             \\begin{{figure}}\\centering x\\caption{{{caption}}}\\end{{figure}}\n\\end{{document}}\n"
        )
    };
    let fixed = [("SOURCE_DATE_EPOCH", "1700000000"), ("FORCE_SOURCE_DATE", "1")];
    let build = |caption: &str| {
        std::fs::write(ours.join("doc.tex"), doc(caption)).unwrap();
        let out = crate::support::satex()
            .env("SATEX_CACHE", own_cache(&ours))
            .envs(fixed)
            .args(["compile", "-f", "doc.tex", "--format", "json", "--system", "satex"])
            .args(["--set", "limits.seconds=0", "--set", "compile.explain=false", "--set", "compile.warm=false"])
            .current_dir(&ours)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    std::fs::create_dir_all(&ours).unwrap();
    std::fs::create_dir_all(&theirs).unwrap();
    build("First caption.");
    let said = build("Second caption.");
    assert_eq!(said.matches("$ pdflatex").count(), 1, "a caption no list prints needs one pass: {said}");
    std::fs::write(theirs.join("doc.tex"), doc("Second caption.")).unwrap();
    let out = std::process::Command::new("latexmk")
        .args(["-pdf", "-interaction=nonstopmode", "-gg", "doc.tex"])
        .envs(fixed)
        .current_dir(&theirs)
        .output()
        .unwrap();
    assert!(theirs.join("doc.pdf").is_file(), "{}", String::from_utf8_lossy(&out.stdout));
    let read = |dir: &std::path::Path, ext: &str| std::fs::read(dir.join(format!("doc.{ext}"))).unwrap();
    assert_eq!(read(&ours, "aux"), read(&theirs, "aux"));
    assert!(read(&ours, "pdf") == read(&theirs, "pdf"), "the PDFs differ: {said}");
}

/// A book of three `\include`d chapters, its main file's text after the last `\include` as `tail`.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn chapters(dir: &std::path::Path, edits: [&str; 3], tail: &str) {
    std::fs::create_dir_all(dir).unwrap();
    let main = format!(
        "\\documentclass{{book}}\n\\begin{{document}}\n\\tableofcontents\n\\include{{c1}}\n\\include{{c2}}\n\\include{{c3}}\n{tail}\n\\end{{document}}\n"
    );
    std::fs::write(dir.join("doc.tex"), main).unwrap();
    for (i, edit) in edits.iter().enumerate() {
        let words = "Some words that fill a page of this chapter. ".repeat(120);
        let text = format!("\\chapter{{Part {i}}}\\label{{c{i}}}\n{words}\n{edit} See page~\\pageref{{c2}}.\n");
        std::fs::write(dir.join(format!("c{}.tex", i + 1)), text).unwrap();
    }
}

/// Pins `snap.c` failing to compile (`rename` defined twice), where build.rs left it out and the tests below went with
/// it, unnoticed.
#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn the_snapshot_library_is_built_in() {
    let built = satex::cli::snap::BUILT;
    assert!(built, "crates/cli/src/cli/snap.c does not compile: see build.rs `snap`");
}

/// Engine snapshots (`compile.snapshots`, crates/cli/src/cli/snap.rs): a build after an edit resumes the engine
/// forked as it opened the edited chapter's `.aux` (its `\include`), or the last `.aux` before an edit
/// of the main file, and restores what the pass had written there. With the clock fixed, its PDF, log
/// (up to the memory statistics) and SyncTeX data match a fresh build's, byte for byte. Pins: an input
/// resumed at the wrong length, a snapshot resumed past a changed file, chapters saved again with the
/// same text taken as changed, and holders keeping a caller's descriptor (a `flock` lock held for hours).
#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn a_build_resumed_from_a_snapshot_writes_what_a_fresh_build_writes() {
    if !crate::support::installed() || ["pdflatex", "gzip"].iter().any(|t| satex::project::paths::which(t).is_err()) {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-snap")).join("proj");
    let build = |snapshots: &str| {
        // the build holds descriptor 7 open, as `flock` does for its command
        let satex = crate::support::satex();
        let out = std::process::Command::new("sh")
            .args(["-c", "exec 7>>../held; exec \"$@\"", "sh"])
            .arg(satex.get_program())
            .envs(satex.get_envs().filter_map(|(k, v)| Some((k, v?))))
            .env("SATEX_CACHE", own_cache(&dir))
            .args(["compile", "-f", "doc.tex", "--format", "json", "--system", "satex"])
            .args(["--set", "limits.seconds=0", "--set", "compile.explain=false", "--set"])
            .arg(format!("compile.snapshots={snapshots}"))
            .env("SOURCE_DATE_EPOCH", "1700000000")
            .env("FORCE_SOURCE_DATE", "1")
            .current_dir(&dir)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    let wrote = || {
        let synctex = std::process::Command::new("gzip").arg("-dc").arg(dir.join("doc.synctex.gz")).output().unwrap();
        let log = String::from_utf8_lossy(&std::fs::read(dir.join("doc.log")).unwrap()).into_owned();
        let log = log.split("Here is how much of TeX's memory you used").next().unwrap_or_default().to_string();
        (std::fs::read(dir.join("doc.pdf")).unwrap(), log, synctex.stdout)
    };
    chapters(&dir, ["", "", ""], "The end.");
    let said = build("day");
    assert!(!said.contains("resumed at"), "a first build has no snapshot: {said}");
    // the passes on the preamble's format are another command: their snapshots start anew
    dumped(&dir, "doc");
    chapters(&dir, ["", "", "Format."], "The end.");
    build("day");
    // (edits, tail, the snapshot to resume of `\begin{document}` and three `\include`s)
    let steps = [
        (["", "", "Edited."], "The end.", "4/4"),
        (["", "", "Edited."], "The new end.", "4/4"),
        (["Early.", "", "Edited."], "The new end.", "2/4"),
    ];
    for (edits, tail, at) in steps {
        chapters(&dir, edits, tail);
        let said = build("day");
        assert!(said.contains(&format!("resumed at snapshot {at}")), "{said}");
        let resumed = wrote();
        let _ = std::fs::remove_file(dir.join(".satex-build/doc.done"));
        let said = build("off");
        assert!(!said.contains("resumed at"), "{said}");
        let fresh = wrote();
        assert!(resumed.0 == fresh.0, "the PDF differs at {tail}");
        assert_eq!(resumed.1, fresh.1, "the log differs");
        assert!(resumed.2 == fresh.2 && !fresh.2.is_empty(), "the SyncTeX data differs");
        assert!(pdf_text(&dir.join("doc.pdf")).contains(tail));
    }
    let held = dir.join("../held").canonicalize().unwrap();
    let holders = std::fs::read_dir("/proc").unwrap().flatten().filter(|p| {
        let env = std::fs::read(p.path().join("environ")).unwrap_or_default();
        String::from_utf8_lossy(&env).contains(&format!("SX_SNAP_DIR={}", dir.display()))
    });
    for p in holders.collect::<Vec<_>>() {
        let fds = std::fs::read_dir(p.path().join("fd")).into_iter().flatten().flatten();
        assert!(
            fds.into_iter().all(|f| std::fs::read_link(f.path()).ok() != Some(held.clone())),
            "a holder keeps the caller's descriptor"
        );
    }
}

/// A `satex` build of `doc.tex` in `dir` with the clock fixed and `sets` set: its stderr (the
/// `resumed at snapshot K/N` line) and the PDF.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn snap_build(dir: &std::path::Path, sets: &[&str]) -> (String, Vec<u8>) {
    let mut cmd = crate::support::satex();
    cmd.env("SATEX_CACHE", own_cache(dir)).env("SOURCE_DATE_EPOCH", "1700000000").env("FORCE_SOURCE_DATE", "1");
    cmd.args(["compile", "-f", "doc.tex", "--format", "json", "--system", "satex"]);
    cmd.args(["--set", "limits.seconds=0", "--set", "compile.explain=false"]);
    for s in sets {
        cmd.args(["--set", s]);
    }
    let out = cmd.current_dir(dir).output().unwrap();
    (String::from_utf8_lossy(&out.stderr).into_owned(), std::fs::read(dir.join("doc.pdf")).unwrap_or_default())
}

/// A first build, and one on the format it dumps: the passes on the format are another command,
/// whose snapshots start anew.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn snap_start(dir: &std::path::Path, sets: &[&str]) {
    snap_build(dir, sets);
    dumped(dir, "doc");
    let _ = std::fs::remove_file(dir.join(".satex-build/doc.done"));
    snap_build(dir, sets);
}

/// The snapshot a build resumed, of how many (`resumed at snapshot K/N`).
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn resumed_at(said: &str) -> Option<(usize, usize)> {
    let at = said.split("resumed at snapshot ").nth(1)?;
    let (k, n) = at.split_whitespace().next()?.split_once('/')?;
    Some((k.parse().ok()?, n.parse().ok()?))
}

/// The PDF of a build without snapshots, its build files as the snapshot build left them.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn plain_pdf(dir: &std::path::Path) -> Vec<u8> {
    let _ = std::fs::remove_file(dir.join(".satex-build/doc.done"));
    let (said, pdf) = snap_build(dir, &["compile.snapshots=off"]);
    assert!(resumed_at(&said).is_none(), "{said}");
    pdf
}

/// Bug: a file reopened by a resumed run and closed before a later pause never compared again, a pause at an `\input`
/// resumed past its edit, and the recorder's `.fls` written under its old name after web2c renamed it (the skip then
/// missed files read after the pause).
#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn an_input_chapter_edit_resumes_at_the_pause_before_it() {
    if !crate::support::installed()
        || ["pdflatex", "pdftotext"].iter().any(|t| satex::project::paths::which(t).is_err())
    {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-snap-input")).join("proj");
    std::fs::create_dir_all(&dir).unwrap();
    let main = "\\documentclass{book}\n\\begin{document}\n\\input{ch1}\n\\input{ch2}\n\\end{document}\n";
    std::fs::write(dir.join("doc.tex"), main).unwrap();
    let chapter = |i: usize, edit: &str| {
        let words = "Words that fill a page of this chapter.\n".repeat(60);
        std::fs::write(dir.join(format!("ch{i}.tex")), format!("\\chapter{{Part {i}}}\n{words}{edit}\n")).unwrap();
    };
    chapter(1, "");
    chapter(2, "");
    snap_start(&dir, &[]);
    // pauses: `\begin{document}`'s `.aux`, then one before each `\input`
    let (before_ch1, before_ch2, pauses) = (2, 3, 3);
    let steps = [(2, "Edited.", before_ch2), (1, "Early.", before_ch1), (2, "Again.", before_ch2)];
    for (i, edit, at) in steps {
        chapter(i, edit);
        let (said, pdf) = snap_build(&dir, &[]);
        let (k, n) = resumed_at(&said).unwrap_or_else(|| panic!("not resumed after an edit of ch{i}: {said}"));
        assert!(k <= at && n == pauses, "an edit of ch{i} resumed at {k}/{n}, the pause before it is {at}");
        assert!(k == at, "an edit of ch{i} resumed at {k}, earlier than the pause before it ({at})");
        assert!(pdf_text(&dir.join("doc.pdf")).contains(edit));
        let fls = || std::fs::read_to_string(dir.join("doc.fls")).unwrap();
        let resumed_fls = fls();
        assert!(pdf == plain_pdf(&dir), "the PDF differs from a plain build's after an edit of ch{i}");
        assert_eq!(resumed_fls, fls(), "the recorder's files differ after an edit of ch{i}");
    }
}

/// Bug: line pauses resumed with stale read-ahead of the main file.
#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn a_long_main_file_edited_near_its_end_resumes_late() {
    if !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-snap-lines")).join("proj");
    std::fs::create_dir_all(&dir).unwrap();
    let (every, lines) = (50, 400);
    let every_set = format!("compile.snapshot_lines={every}");
    let write = |last: &str| {
        let body: String = (0..lines).map(|l| format!("Line {l} of the text.\n")).collect();
        let main = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}{last}\n\\end{{document}}\n");
        std::fs::write(dir.join("doc.tex"), main).unwrap();
    };
    // The system ends snapshots where memory runs short: then the build says so, and one more try counts.
    const TRIES: usize = 5;
    let resumed_last = || {
        write("");
        snap_start(&dir, &[&every_set]);
        write("The new end.");
        snap_build(&dir, &[&every_set])
    };
    let (mut said, mut pdf) = resumed_last();
    for _ in 1..TRIES {
        if !said.contains("no longer held") {
            break;
        }
        (said, pdf) = resumed_last();
    }
    let (k, n) = resumed_at(&said).unwrap_or_else(|| panic!("not resumed: {said}"));
    assert!(n > lines / every && 2 * k > n, "{said}");
    assert!(pdf == plain_pdf(&dir), "the PDF differs from a plain build's");
}

/// The system ends snapshots where memory runs short: the build resumes one of those left and says so.
#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn a_build_says_that_later_snapshots_are_gone() {
    if !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-snap-gone")).join("proj");
    std::fs::create_dir_all(&dir).unwrap();
    let write = |last: &str| {
        let body = "A line of the text.\n".repeat(200);
        let main = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}{last}\n\\end{{document}}\n");
        std::fs::write(dir.join("doc.tex"), main).unwrap();
    };
    let every = "compile.snapshot_lines=50";
    write("");
    snap_start(&dir, &[every]);
    let holders = || -> Vec<String> {
        let log = std::fs::read_to_string(dir.join(".satex-build/snap-doc/log")).unwrap();
        log.lines().filter_map(|l| Some(l.strip_prefix("P\t")?.split('\t').nth(1)?.to_string())).collect()
    };
    let first = holders();
    let (left, gone) = first.split_at(2);
    let end = |pids: &[String]| std::process::Command::new("kill").arg("-KILL").args(pids).status().unwrap().success();
    assert!(end(gone));
    write("The new end.");
    let (said, pdf) = snap_build(&dir, &[every]);
    assert!(said.contains(&format!("resumed at snapshot 2/{}", first.len())), "{said}");
    assert!(said.contains(&format!(", {} after it no longer held", gone.len())), "{said}");
    assert!(pdf == plain_pdf(&dir), "the PDF differs from a plain build's");
    // the build that resumed made the later ones anew
    let second = holders();
    assert_eq!(second[..2], *left);
    assert!(end(&second));
    write("Another end.");
    let (said, pdf) = snap_build(&dir, &[every]);
    assert!(said.contains(&format!("no snapshot resumed, {} no longer held", second.len())), "{said}");
    assert!(pdf == plain_pdf(&dir), "the PDF differs from a plain build's");
}

/// Bug: holders kept past the budget, a dropped holder resumed, one that waited on after its folder was deleted and
/// made anew (2026-12-24).
#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn snapshot_holders_stay_within_their_count_and_memory() {
    if !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-snap-budget")).join("proj");
    std::fs::create_dir_all(&dir).unwrap();
    let chapters = 6;
    let inputs: String = (1..=chapters).map(|i| format!("\\input{{ch{i}}}\n")).collect();
    std::fs::write(
        dir.join("doc.tex"),
        format!("\\documentclass{{book}}\n\\begin{{document}}\n{inputs}\\end{{document}}\n"),
    )
    .unwrap();
    let chapter = |i: usize, edit: &str| {
        std::fs::write(dir.join(format!("ch{i}.tex")), format!("\\chapter{{Part {i}}}\nWords.\n{edit}\n")).unwrap();
    };
    (1..=chapters).for_each(|i| chapter(i, ""));
    let live = || {
        let ours = format!("SX_SNAP_DIR={}", dir.join(".satex-build/snap-doc").canonicalize().unwrap().display());
        let procs = std::fs::read_dir("/proc").unwrap().flatten().filter(|p| {
            let comm = std::fs::read_to_string(p.path().join("comm")).unwrap_or_default();
            let env = std::fs::read(p.path().join("environ")).unwrap_or_default();
            comm.starts_with("satex-snap-") && String::from_utf8_lossy(&env).contains(&format!("{ours}\0"))
        });
        procs.count()
    };
    let max = 2;
    let count = format!("compile.snapshot_holders={max}");
    snap_start(&dir, &[&count]);
    assert!(live() <= max, "{} holders, {max} at most", live());
    chapter(chapters, "Edited.");
    let (said, pdf) = snap_build(&dir, &[&count]);
    assert!(resumed_at(&said).is_some(), "the last holders kept: {said}");
    assert!(live() <= max, "{} holders, {max} at most", live());
    assert!(pdf == plain_pdf(&dir), "the PDF differs from a plain build's");
    // a budget no holder fits: all end, the next build runs plainly
    let tiny = "compile.snapshot_memory=0.0000000001";
    chapter(1, "Edited.");
    snap_build(&dir, &[tiny]);
    assert_eq!(live(), 0, "holders past the memory budget");
    chapter(chapters, "Edited again.");
    let (said, pdf) = snap_build(&dir, &[tiny]);
    assert!(resumed_at(&said).is_none(), "resumed a dropped holder: {said}");
    assert!(pdf == plain_pdf(&dir), "the PDF differs from a plain build's");
    // the folder made anew under its old name: the holders of the old one end
    snap_start(&dir, &[&count]);
    assert!(live() > 0, "no holder to test");
    let control = dir.join(".satex-build/snap-doc");
    std::fs::rename(&control, dir.join("old")).unwrap();
    std::fs::create_dir(&control).unwrap();
    let end = std::time::Instant::now() + crate::support::under_load(std::time::Duration::from_secs(10));
    while live() > 0 && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_eq!(live(), 0, "holders that outlived their folder");
}

/// Bug: the reaper killed by SIGKILL (a test run's cleanup) left its engine in the open for days.
#[cfg(target_os = "linux")]
#[test]
fn a_warm_engine_dies_with_its_reaper() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-warm-owner"));
    let warm = dir.join("keep").join("warm");
    std::fs::create_dir_all(&warm).unwrap();
    let pipe = warm.join("pipe");
    assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    // `cat` blocks in the open of the pipe, as the engine does
    std::fs::write(warm.join("spec"), format!("{}\ncat\n{}", dir.display(), pipe.display())).unwrap();
    let mut reaper = crate::support::satex().arg("--warm-reap").arg(dir.join("keep")).spawn().unwrap();
    let engine = warm_engine(&warm);
    let alive = || std::fs::read_to_string(format!("/proc/{engine}/stat")).is_ok_and(|s| !s.contains(") Z "));
    assert!(alive(), "the engine runs while its reaper does");
    reaper.kill().unwrap();
    reaper.wait().unwrap();
    let end = std::time::Instant::now() + crate::support::under_load(std::time::Duration::from_secs(5));
    while alive() && std::time::Instant::now() < end {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(!alive(), "the engine {engine} outlived its reaper");
}

/// Bug: Biber's exit status was ignored, so a broken `.bib` gave an empty bibliography and no finding (2026-12-17). The
/// error stands at the `.bib` line Biber names, in its words: pins "biber failed" at the document with no place
/// (2026-12-21).
#[test]
fn a_failing_tool_is_an_error_of_the_build() {
    let tools = ["pdflatex", "biber"];
    if !crate::support::installed() || tools.iter().any(|t| satex::project::paths::which(t).is_err()) {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-toolfail"));
    let doc = "\\documentclass{article}\n\\usepackage{biblatex}\n\\addbibresource{refs.bib}\n\
               \\begin{document}\n\\cite{knuth}\n\\printbibliography\n\\end{document}\n";
    std::fs::write(dir.join("doc.tex"), doc).unwrap();
    std::fs::write(dir.join("refs.bib"), "@book{knuth,\n title = {No end\n").unwrap();
    let (rows, said) = satex_build(&dir, "doc.tex");
    let failed = rows.iter().find(|r| r["message"].as_str().is_some_and(|m| m.starts_with("biber: syntax error")));
    assert!(
        failed.is_some_and(|r| r["severity"] == "error" && r["file"] == "refs.bib" && r["line"] == 3),
        "{rows:?}\n{said}"
    );
}

/// Bug: the stamp of the first good run made it "unchanged", and the build kept the failed run's `.bbl`, which lacks an
/// entry, for good.
#[test]
fn a_restored_database_is_run_again_after_a_failure() {
    let tools = ["pdflatex", "bibtex"];
    if !crate::support::installed() || tools.iter().any(|t| satex::project::paths::which(t).is_err()) {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-bib-restored"));
    let doc = "\\documentclass{article}\n\\begin{document}\n\\cite{knuth} \\cite{lamport}\n\
               \\bibliographystyle{plain}\n\\bibliography{refs}\n\\end{document}\n";
    let good = "@book{knuth, title = {The TeXbook}, author = {K}, publisher = {A}, year = 1984}\n\
                @book{lamport, title = {LaTeX}, author = {L}, publisher = {A}, year = 1994}\n";
    let broken = good.replace("year = 1984}\n", "year = 1984\n");
    assert_ne!(good, broken);
    std::fs::write(dir.join("doc.tex"), doc).unwrap();
    let bbl = || std::fs::read_to_string(dir.join("doc.bbl")).unwrap_or_default();
    let build = |bib: &str| {
        std::fs::write(dir.join("refs.bib"), bib).unwrap();
        satex_build(&dir, "doc.tex")
    };
    build(good);
    let first = bbl();
    assert!(first.contains("knuth") && first.contains("lamport"), "{first}");
    build(&broken);
    assert_ne!(bbl(), first, "the failed run left the .bbl alone: this test shows nothing");
    let (rows, said) = build(good);
    assert_eq!(bbl(), first, "{said}");
    assert!(rows.iter().all(|r| r["severity"] != "error"), "{rows:?}\n{said}");
}

/// Bug: two findings, both with the hint "file not installed".
#[test]
fn a_missing_image_is_one_error() {
    if !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-image"));
    let doc = "\\documentclass{article}\n\\usepackage{graphicx}\n\\begin{document}\n\
               \\includegraphics{flow-chart.png}\n\\end{document}\n";
    std::fs::write(dir.join("doc.tex"), doc).unwrap();
    let about = |rows: &[serde_json::Value]| -> Vec<serde_json::Value> {
        rows.iter().filter(|r| r["message"].as_str().is_some_and(|m| m.contains("flow-chart.png"))).cloned().collect()
    };
    let (rows, said) = satex_build(&dir, "doc.tex");
    let [row] = &about(&rows)[..] else { panic!("{rows:?}\n{said}") };
    assert!(row["severity"] == "error" && row["line"] == 4, "{row}");
    assert!(row["fix"].as_str().is_some_and(|f| !f.contains("installed")), "{row}");
}

/// A watch whose main file is moved away waits for it, builds nothing and leaves no `texput.*`, then
/// builds again when it is back. Pins a watch that ran pdfTeX on the vanished file: raw TeX
/// failure lines, `texput.log` in the project, stale findings shown as current (2026-12-17).
#[test]
fn a_watch_waits_for_a_main_file_moved_away() {
    if !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-watch-gone"));
    let doc = "\\documentclass{article}\n\\begin{document}\nFine.\n\\end{document}\n";
    std::fs::write(dir.join("doc.tex"), doc).unwrap();
    let watch = Watching::start(&dir, &[]);
    let at = watch.wait(0, "watch: watching");
    std::fs::rename(dir.join("doc.tex"), dir.join("moved.tex")).unwrap();
    let at = watch.wait(at, "doc.tex is gone, the watch waits for it");
    std::fs::write(dir.join("doc.tex"), doc.replace("Fine", "Back")).unwrap();
    watch.wait(at, "watch: watching");
    assert!(!dir.join("texput.log").exists(), "{}", watch.said());
}

/// A build cut off mid-pass leaves its mark and half-written outputs: the next build removes what
/// it was writing and builds cleanly, and never a file the user writes. Pins a truncated `.aux`
/// (`\@writefile` ending mid-group) breaking every later build until deleted by hand (2026-12-17).
#[test]
fn a_build_cut_off_is_made_anew() {
    if !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-cutoff"));
    let doc = "\\documentclass{article}\n\\begin{document}\n\\tableofcontents\n\\section{One}\nx\n\\end{document}\n";
    std::fs::write(dir.join("doc.tex"), doc).unwrap();
    std::fs::write(dir.join("doc.notes"), "mine").unwrap();
    let (rows, said) = satex_build(&dir, "doc.tex");
    assert!(rows.iter().all(|r| r["severity"] != "error"), "{rows:?}\n{said}");
    // the cut: the mark stays, and the pass was writing the .aux when it stopped
    std::fs::write(dir.join(".satex-build").join("doc.building"), "").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(dir.join("doc.aux"), "\\relax\n\\@writefile{toc}{\\contentsline {section}{\\numberline {1}")
        .unwrap();
    std::fs::write(dir.join("doc.notes"), "mine, edited").unwrap();
    let (rows, said) = satex_build(&dir, "doc.tex");
    assert!(rows.iter().all(|r| r["severity"] != "error"), "{rows:?}\n{said}");
    assert_eq!(std::fs::read_to_string(dir.join("doc.notes")).unwrap(), "mine, edited");
    assert!(!dir.join(".satex-build").join("doc.building").exists());
}

/// Bug: a missing package ended pdfLaTeX with "no output PDF file produced", and `satex compile` said "settled",
/// "complete" and exited 0.
#[test]
fn a_failed_build_says_failed_and_exits_non_zero() {
    if !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-compile-fail-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let doc = "\\documentclass{article}\n\\usepackage{nosuchpackagexyz}\n\\begin{document}\nHi\n\\end{document}\n";
    std::fs::write(dir.join("b.tex"), doc).unwrap();
    let out = crate::support::satex()
        .env("SATEX_CACHE", own_cache(&dir))
        .args(["compile", "-f", "b.tex", "--no-tui", "--set", "limits.seconds=0", "--set", "compile.explain=false"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(!dir.join("b.pdf").exists(), "{stderr}");
    assert!(!out.status.success(), "{stdout}{stderr}");
    assert!(stderr.contains("the build failed") && !stderr.contains("settled"), "{stderr}");
    assert!(!stdout.contains("complete"), "{stdout}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Bug: an edited `.bst` and an edited `smith.2019.bib` (looked up as `smith.bib`) left the `.bbl` stale, and an index
/// emptied of its last entry kept the old `.ind`.
#[test]
fn the_satex_build_reruns_a_tool_on_any_file_it_reads() {
    let tools = ["pdflatex", "bibtex", "makeindex", "kpsewhich"];
    if !crate::support::installed() || tools.iter().any(|t| satex::project::paths::which(t).is_err()) {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-tool-inputs"));
    let found = std::process::Command::new("kpsewhich").arg("plain.bst").output().unwrap();
    let plain = std::fs::read_to_string(String::from_utf8_lossy(&found.stdout).trim()).unwrap();
    std::fs::write(dir.join("own.bst"), &plain).unwrap();
    let bib = |title: &str| format!("@misc{{k, author={{Jane Smith}}, title={{{title}}}, year={{2001}}}}\n");
    std::fs::write(dir.join("smith.2019.bib"), bib("Last Title")).unwrap();
    let doc = |index: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage{{makeidx}}\n\\makeindex\n\\begin{{document}}\n\
             \\cite{{k}}{index}\n\\bibliographystyle{{own}}\n\\bibliography{{smith.2019}}\n\\printindex\n\\end{{document}}\n"
        )
    };
    std::fs::write(dir.join("doc.tex"), doc("\\index{alpha}")).unwrap();
    satex_build(&dir, "doc.tex");
    let read = |ext: &str| std::fs::read_to_string(dir.join(format!("doc.{ext}"))).unwrap_or_default();
    assert!(read("bbl").contains("Last title") && read("ind").contains("alpha"), "{}{}", read("bbl"), read("ind"));
    std::fs::write(dir.join("own.bst"), plain.replace("\"\\bibitem{\"", "\"\\bibitem[ZZ]{\"")).unwrap();
    std::fs::write(dir.join("smith.2019.bib"), bib("Edited Title")).unwrap();
    std::fs::write(dir.join("doc.tex"), doc("")).unwrap();
    let (_, said) = satex_build(&dir, "doc.tex");
    let bbl = read("bbl");
    assert!(bbl.contains("Edited title") && bbl.contains("\\bibitem[ZZ]{k}"), "{bbl}\n{said}");
    assert!(!read("ind").contains("alpha"), "{}\n{said}", read("ind"));
}

/// A build names the product it made: one `wrote:` line with the PDF and its pages, taken from the
/// engine's own report, and none when the build failed. Pins: a compile that only showed the log
/// left the user to find out whether and where a PDF came out.
#[test]
fn a_build_names_the_pdf_it_wrote_and_a_failed_one_none() {
    if !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-wrote"));
    std::fs::write(
        dir.join("m.tex"),
        "\\documentclass{article}\n\\begin{document}\nOne.\\newpage Two.\n\\end{document}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("bad.tex"),
        "\\documentclass{article}\n\\begin{document}\n\\undefinedmacro\n\\end{document}\n",
    )
    .unwrap();
    let said = |file: &str, system: &str| {
        let out = crate::support::satex()
            .args(["compile", "-f", file, "--format", "json", "--no-tui", "--system", system])
            .args(["--set", "limits.seconds=0", "--set", "compile.explain=false"])
            .current_dir(&dir)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    let engine = said("m.tex", "engine");
    assert!(engine.contains("satex: wrote: m.pdf (2 pages)"), "{engine}");
    let failed = said("bad.tex", "engine");
    assert!(!failed.contains("satex: wrote:"), "{failed}");
    if satex::project::paths::which("latexmk").is_ok() {
        let mk = said("m.tex", "latexmk");
        assert!(mk.contains("satex: wrote: m.pdf"), "{mk}");
    }
}

/// Bug: `satex compile` exited 0 after biber failed and ran the failing biber once per pass.
#[test]
#[cfg(unix)]
fn a_failed_tool_fails_the_build_and_is_not_rerun_on_the_same_input() {
    let tools = ["pdflatex", "kpsewhich"];
    if !crate::support::installed()
        || tools.iter().any(|t| satex::project::paths::which(t).is_err())
        || !crate::support::installed_file_has("biblatex.sty", "")
    {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-tool-fails"));
    let doc = "\\documentclass{article}\n\\usepackage[backend=biber]{biblatex}\n\\addbibresource{refs.bib}\n\
               \\begin{document}\nSee \\cite{knuth}.\n\\printbibliography\n\\end{document}\n";
    std::fs::write(dir.join("doc.tex"), doc).unwrap();
    std::fs::write(dir.join("refs.bib"), "@book{knuth, author={D. Knuth}, title={T}, year={1984}}\n").unwrap();
    // a biber that always fails, counting its runs
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let fake = bin.join("biber");
    std::fs::write(&fake, "#!/bin/sh\necho run >> \"$(dirname \"$0\")/count\"\necho 'ERROR - broken' >&2\nexit 2\n")
        .unwrap();
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::join_paths(
        std::iter::once(bin.clone()).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())),
    )
    .unwrap();
    let out = crate::support::satex()
        .env("SATEX_CACHE", own_cache(&dir))
        .env("PATH", path)
        .args(["compile", "-f", "doc.tex", "--no-tui", "--system", "satex"])
        .args(["--set", "limits.seconds=0", "--set", "compile.explain=false"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "a failed biber must fail the build\n{said}");
    let runs = std::fs::read_to_string(bin.join("count")).unwrap_or_default().lines().count();
    assert_eq!(runs, 1, "biber reran on unchanged input\n{said}");
}

/// PTeX's formats write DVI, so the PDF is dvipdfmx's work, whichever of satex's builds runs. Pins that a
/// pLaTeX document "failed: no PDF" though platex ended well, and that an `ujarticle` was built with pdflatex.
#[test]
fn a_japanese_document_builds_through_dvipdfmx() {
    if !crate::support::installed() || !["platex", "uplatex", "dvipdfmx"].iter().all(|p| which(p)) {
        return;
    }
    for (class, system) in [("jsarticle", "satex"), ("ujarticle", "satex"), ("utarticle", "engine")] {
        let source =
            format!("\\documentclass{{{class}}}\n\\begin{{document}}\n日本語の文書です。\n\\end{{document}}\n");
        if !crate::support::ships_what_it_loads(std::path::Path::new("."), &source) {
            continue;
        }
        let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-compile-{class}")));
        std::fs::write(dir.join("doc.tex"), source).unwrap();
        let out = crate::support::satex()
            .args(["compile", "-f", "doc.tex", "--set", "limits.seconds=0", "--set", "compile.wait=true"])
            .args(["--set", &format!("compile.system={system}")])
            .current_dir(&dir)
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success() && dir.join("doc.pdf").is_file(), "{class}: {said}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

fn which(program: &str) -> bool {
    satex::project::paths::which(program).is_ok()
}
