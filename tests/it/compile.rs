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
    assert!(listed.iter().all(|c| c.starts_with("doc.tex|")), "{listed:?}");
    assert!(!codes("false").iter().any(|c| c.contains("|wrong-quote-character")), "{:?}", codes("false"));
}

#[test]
fn a_build_without_tex_on_the_path_says_so() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-compile-nopath-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("doc.tex"), "\\documentclass{article}\n\\begin{document}\nA\n\\end{document}\n").unwrap();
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
    // Root (a CI container) writes there all the same, but a file in the folder's place stops it too.
    let root = std::fs::write(dir.join(".satex-build"), "").is_ok();
    let why = if root { "File exists" } else { "Permission denied" };
    let out = crate::support::satex().args(["compile", "-f", "doc.tex"]).current_dir(&dir).output().unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("cannot create ") && stderr.contains(&format!(".satex-build: {why}")), "{stderr}");
    let _ = std::fs::remove_dir_all(&dir);
}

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
    assert!(said.contains("$ pdftex "), "not run by pdftex: {said}");
    assert!(dir.join("doc.pdf").is_file(), "no PDF: {said}");
    let (_, said) = satex_build(&dir, "doc.tex");
    assert!(said.contains("$ pdftex ") && !said.contains("pdflatex"), "{said}");
    std::fs::write(dir.join("bare.tex"), "Hello.\n\\bye\n").unwrap();
    let (_, said) = satex_build(&dir, "bare.tex");
    assert!(said.contains("$ pdftex ") && !said.contains("pdflatex"), "{said}");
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

/// With the suite's kernels linked in: no test here is about building one.
fn own_cache(dir: &std::path::Path) -> std::path::PathBuf {
    crate::support::own_cache(dir.join(".satex-cache"))
}

fn satex_build(dir: &std::path::Path, main: &str) -> (Vec<serde_json::Value>, String) {
    satex_build_under(dir, main, None)
}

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

fn dumped(dir: &std::path::Path, job: &str) {
    let at = std::fs::read_to_string(dir.join(".satex-build").join(format!("{job}.format"))).unwrap();
    let key = std::path::PathBuf::from(at).with_extension("key");
    let until = std::time::Instant::now() + crate::support::under_load(std::time::Duration::from_secs(60));
    while !key.is_file() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(key.is_file(), "no format key after a minute: {}", key.display());
}

fn pdf_text(pdf: &std::path::Path) -> String {
    let out = std::process::Command::new("pdftotext").arg(pdf).arg("-").output().unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// An engine killed, or one that could not write, leaves the last good PDF and nothing the next build takes as done.
#[cfg(unix)]
#[test]
fn a_pass_cut_off_is_not_stored_as_done() {
    use std::os::unix::fs::PermissionsExt as _;
    let Ok(real) = satex::project::paths::which("pdflatex") else { return };
    if !crate::support::installed() || satex::project::paths::which("pdftotext").is_err() {
        return;
    }
    let root = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-cut"));
    let (bin, dir, flag) = (root.join("bin"), root.join("doc"), root.join("cut"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    // The second pass of a build dies as the flag says, after it cut the PDF and the `.aux`. The format made in the
    // background tries itself in a folder of its own, at any time: that is no pass of the build.
    let wrapper = format!(
        "#!/bin/sh\ncase \"$*\" in *-output-directory=*) exec {real} \"$@\";; esac\n[ -e {flag} ] || exec {real} \"$@\"\n\
         [ -e {flag}.second ] || {{ : > {flag}.second; exec {real} \"$@\"; }}\n\
         how=$(cat {flag}); rm {flag} {flag}.second\n: > u.pdf; printf '\\\\relax \\\\newlabel{{' > u.aux\n\
         [ $how = kill ] && kill -9 $$\necho cut > u.log; exit 1\n",
        real = real.display(),
        flag = flag.display()
    );
    std::fs::write(bin.join("pdflatex"), wrapper).unwrap();
    std::fs::set_permissions(bin.join("pdflatex"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths([bin].into_iter().chain(std::env::split_paths(&path))).unwrap();
    std::fs::write(dir.join("satex.yaml"), "compile:\n  warm: false\n  snapshots: off\n").unwrap();
    let write = |title: &str| {
        let text = format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n\\tableofcontents\n\\section{{{title}}}\n\\end{{document}}\n"
        );
        std::fs::write(dir.join("u.tex"), text).unwrap();
    };
    let build = || satex_build_under(&dir, "u.tex", Some(path.clone()));
    for (how, old, new) in [("kill", "Alpha", "Bravo"), ("full", "Bravo", "Delta")] {
        write(old);
        build();
        write(new);
        std::fs::write(&flag, how).unwrap();
        let (rows, said) = build();
        assert!(!flag.exists() && rows.iter().any(|r| r["severity"] == "error"), "{how}: {rows:?}\n{said}");
        assert!(pdf_text(&dir.join("u.pdf")).contains(old), "{how}: the last good PDF is gone: {said}");
        let (rows, said) = build();
        assert!(!said.contains("up to date"), "{how}: {said}");
        assert!(rows.iter().all(|r| r["severity"] != "error"), "{how}: {rows:?}\n{said}");
        assert!(pdf_text(&dir.join("u.pdf")).contains(new), "{how}: {said}");
    }
}

/// An edit while a pass runs is not in the PDF, so the next build runs.
#[cfg(unix)]
#[test]
fn an_edit_during_a_build_is_built_next() {
    use std::os::unix::fs::PermissionsExt as _;
    let Ok(real) = satex::project::paths::which("pdflatex") else { return };
    if !crate::support::installed() || satex::project::paths::which("pdftotext").is_err() {
        return;
    }
    let root = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-during"));
    let (bin, dir, next) = (root.join("bin"), root.join("doc"), root.join("next.tex"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    // saves the next text once the pass has read the old one
    let wrapper = format!(
        "#!/bin/sh\n{real} \"$@\"\ns=$?\ncase \"$*\" in *-output-directory=*) ;; *) [ -e {next} ] && mv {next} u.tex;; esac\nexit $s\n",
        real = real.display(),
        next = next.display()
    );
    std::fs::write(bin.join("pdflatex"), wrapper).unwrap();
    std::fs::set_permissions(bin.join("pdflatex"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths([bin].into_iter().chain(std::env::split_paths(&path))).unwrap();
    std::fs::write(dir.join("satex.yaml"), "compile:\n  warm: false\n  snapshots: off\n").unwrap();
    let text = |word: &str| format!("\\documentclass{{article}}\n\\begin{{document}}\n{word}\n\\end{{document}}\n");
    std::fs::write(dir.join("u.tex"), text("Alpha")).unwrap();
    std::fs::write(&next, text("Bravo")).unwrap();
    let build = || satex_build_under(&dir, "u.tex", Some(path.clone()));
    build();
    let (_, said) = build();
    assert!(!said.contains("up to date") && pdf_text(&dir.join("u.pdf")).contains("Bravo"), "{said}");
}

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
        assert_eq!(dumps, usize::from(step != 1), "step {step}: {said}");
        if step == 1 {
            assert!(said.contains("-fmt="), "the preamble is not read from a format: {said}");
            assert_eq!(said.matches("$ pdflatex").count(), 1, "a body edit is one pass: {said}");
        }
        dumped(&ours, "doc");
    }
}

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

/// As latexmk does, a build without an `.aux` starts from that of a one-page document.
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
    let build = || {
        let satex = crate::support::satex();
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
    let edited = std::time::SystemTime::now();
    std::fs::write(dir.join("doc.tex"), doc("More.\n")).unwrap();
    let (fix, said) = build();
    assert!(fix.contains("\\foo") && fix.ends_with("(from the last build's explanation)"), "{fix}\n{said}");
    explained(edited);
    let (fix, _) = build();
    assert_eq!(fix, found);
}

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
        let cut = said.contains("satex: format: used, preamble cut at line 2: breaks at \\begin{document}");
        assert_eq!(said.contains("-fmt="), build == 1, "build {build}: {said}");
        assert!(build == 0 || cut, "build {build}: {said}");
        let text = pdf_text(&dir.join("m.pdf"));
        assert!(text.contains(["Hi.", "Ho."][build]), "build {build}: {text}\n{said}");
        dumped(&dir, "m");
        std::fs::write(dir.join("m.tex"), doc.replace("Hi.", "Ho.")).unwrap();
    }
    assert!(dir.join("m.glo").is_file());
}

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
    assert!(said.contains("-fmt=") && said.contains("preamble cut at line 2: bad.tex:2:"), "{said}");
    let warned = "\\documentclass{article}\n\\makeatletter\\PackageWarningNoLine{demo}{said in the preamble}\n\
                  \\begin{document}\nHi.\n\\end{document}\n";
    for build in 0..2 {
        std::fs::write(dir.join("warn.tex"), warned.replace("Hi.", ["Hi.", "Ho."][build])).unwrap();
        let (rows, said) = satex_build(&dir, "warn.tex");
        assert_eq!(said.contains("-fmt="), build == 1, "{said}");
        dumped(&dir, "warn");
        let found = rows.iter().any(|r| r["message"].as_str().is_some_and(|m| m.contains("said in the preamble")));
        assert!(found, "build {build}: {rows:?}\n{said}");
    }
}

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
    assert_eq!(a[0], b[0]);
    assert_eq!(a1, b1);
    assert_ne!(a2, b2);
    assert_ne!(a[1], b[1]);
    let _ = std::fs::remove_dir_all(&dir);
}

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
    let _ = std::fs::remove_dir_all(dir.join("fresh"));
    let warm = run(&dir.join("fresh"), true);
    assert!(fresh[0] == warm[0], "the PDF differs");
    assert!(fresh[1] == warm[1], "the SyncTeX data differs");
    let _ = std::fs::remove_dir_all(&dir);
}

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
    let (left, own) = (out.join(format!("hello{engine}.fls")), out.join(format!("notes1{engine}.fls")));
    std::fs::write(&left, "PWD x\n").unwrap();
    std::fs::write(&own, "PWD x\n").unwrap();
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
    let _ = reaper.kill();
    let _ = reaper.wait();
    assert!(ended, "the engine {engine} outlived its minute");
    assert!(!left.exists() && own.exists(), "the recorder's file of the ended engine stays, or a document's went");
}

#[cfg(target_os = "linux")]
fn warm_engine(warm: &std::path::Path) -> u32 {
    loop {
        match std::fs::read_to_string(warm.join("engine")).ok().and_then(|t| t.lines().next()?.parse().ok()) {
            Some(pid) => break pid,
            None => std::thread::sleep(std::time::Duration::from_millis(10)),
        }
    }
}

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
    std::fs::write(dir.join("doc.tex"), doc.replace("PICTURE", "Edited:")).unwrap();
    let (_, said) = satex_build(&dir, "doc.tex");
    assert_eq!(said.matches("$ pdftex").count(), 0, "a picture was compiled again: {said}");
    let mmz = std::fs::read_to_string(dir.join("doc.mmz")).unwrap();
    assert!(!mmz.contains("\\mmzNewExtern") && mmz.matches("\\mmzUsedExtern").count() == 2, "{mmz}");
}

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
    let record = dir.join(".satex-build/warm/engine");
    let waits = || {
        for _ in 0..300 {
            let pid = std::fs::read_to_string(&record).ok().and_then(|r| r.lines().next().map(str::to_string));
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
    std::fs::write(dir.join("doc.tex"), doc(&format!("Edit {i}."))).unwrap();
    let said = build("false");
    assert!(said.contains("$ pdflatex") && !said.contains("(warm)"), "{said}");
    let fresh = wrote();
    let text = pdf_text(&dir.join("doc.pdf"));
    for said in [format!("Edit {i}."), "Shared above.".into(), "Behind a link.".into(), "Named.".into()] {
        assert!(text.contains(&said), "no `{said}`: {text}");
    }
    assert!(warm.0 == fresh.0, "the PDF differs");
    // Up to TeX's memory statistics: the pipe's longer name takes more of the string pool.
    let said = |log: &[u8]| {
        let log = String::from_utf8_lossy(log).into_owned();
        log.split("Here is how much of TeX's memory you used").next().unwrap_or_default().to_string()
    };
    assert_eq!(said(&warm.1), said(&fresh.1), "the log differs");
    assert!(warm.2 == fresh.2 && !fresh.2.is_empty(), "the SyncTeX data differs");
}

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
    let at = watch.wait(at, "Undefined control sequence").max(watch.wait(at, "watch: watching"));
    std::fs::write(dir.join("doc.tex"), doc("Fixed.")).unwrap();
    watch.wait(at, "satex: findings: 0 (+0 new, −1 fixed)");
}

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

/// Explanations made aside take turns on a machine, whatever document they are for.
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
        let at = watch.wait(0, "satex: skips: ready");
        std::fs::write(dir.join("doc.tex"), doc("second")).unwrap();
        let what = if live { "satex: changed: doc.tex" } else { "unchanged output, skipped (comment_edit)" };
        let at = watch.wait(at, what);
        assert!(!watch.said()[..at].contains(if live { "skipped" } else { "satex: changed:" }), "{}", watch.said());
    }
}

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

fn found(files: &[&str]) -> bool {
    files.iter().all(|f| std::process::Command::new("kpsewhich").arg(f).output().is_ok_and(|o| !o.stdout.is_empty()))
}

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

#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn the_snapshot_library_is_built_in() {
    let built = satex::cli::snap::BUILT;
    assert!(built, "crates/cli/src/cli/snap.c does not compile: see build.rs `snap`");
}

#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn a_build_resumed_from_a_snapshot_writes_what_a_fresh_build_writes() {
    if !crate::support::installed() || ["pdflatex", "gzip"].iter().any(|t| satex::project::paths::which(t).is_err()) {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-snap")).join("proj");
    let build = |snapshots: &str| {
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
    let first = said.lines().find(|l| l.starts_with("satex: pass 1: ")).unwrap_or_else(|| panic!("{said}"));
    assert!(!first.contains("resumed at"), "a first build has no snapshot: {said}");
    dumped(&dir, "doc");
    // the log and `.fls` of a run without the format name other files
    std::fs::remove_file(dir.join(".satex-build/snap-doc/session")).unwrap();
    chapters(&dir, ["", "", "Format."], "The end.");
    build("day");
    let steps = [
        (["", "", "Edited."], "The end.", "5/5"),
        (["", "", "Edited."], "The new end.", "5/5"),
        (["Early.", "", "Edited."], "The new end.", "3/5"),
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

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn snap_start(dir: &std::path::Path, sets: &[&str]) {
    snap_build(dir, sets);
    dumped(dir, "doc");
    let _ = std::fs::remove_file(dir.join(".satex-build/doc.done"));
    // so that the second build begins with the format
    let _ = std::fs::remove_file(dir.join(".satex-build/snap-doc/session"));
    snap_build(dir, sets);
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn resumed_at(said: &str) -> Option<(usize, usize)> {
    let at = said.split("resumed at snapshot ").nth(1)?;
    let (k, n) = at.split_whitespace().next()?.split_once('/')?;
    Some((k.parse().ok()?, n.parse().ok()?))
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn plain_pdf(dir: &std::path::Path) -> Vec<u8> {
    let _ = std::fs::remove_file(dir.join(".satex-build/doc.done"));
    let (said, pdf) = snap_build(dir, &["compile.snapshots=off"]);
    assert!(resumed_at(&said).is_none(), "{said}");
    pdf
}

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
    let (before_ch1, before_ch2, pauses) = (3, 4, 4);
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

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn no_tex() -> bool {
    !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() || !found(&["mylatexformat.ltx"])
}

/// Two chapters under a preamble with a package of the project's own.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn packaged(dir: &std::path::Path, own: &str, last: &str) {
    std::fs::create_dir_all(dir).unwrap();
    let write = |name: &str, text: String| std::fs::write(dir.join(name), text).unwrap();
    write("own.sty", format!("\\ProvidesPackage{{own}}\\newcommand\\own{{{own}}}\n"));
    let main =
        "\\documentclass{book}\n\\usepackage{own}\n\\begin{document}\n\\input{ch1}\n\\input{ch2}\n\\end{document}\n";
    write("doc.tex", main.into());
    write("ch1.tex", "\\chapter{One}\nWords of \\own.\n".into());
    write("ch2.tex", format!("\\chapter{{Two}}\n{last} \\own.\n"));
}

/// Pins that snapshots were thrown away whenever the format appeared or went.
#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn a_build_resumes_whether_its_format_came_or_went() {
    if no_tex() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-snap-way")).join("proj");
    packaged(&dir, "Own", "First");
    let (said, _) = snap_build(&dir, &[]);
    assert!(said.contains("full preamble"), "{said}");
    dumped(&dir, "doc");
    let late = |last: &str, own: &str| {
        packaged(&dir, own, last);
        let (said, pdf) = snap_build(&dir, &[]);
        let log = std::fs::read_to_string(dir.join("doc.log")).unwrap();
        assert!(!log.contains("LaTeX Error"), "{log}");
        (resumed_at(&said), said, pdf)
    };
    let (at, said, pdf) = late("Second", "Own");
    assert!(at.is_some_and(|(k, n)| k == n), "the format came: {said}");
    assert!(pdf == plain_pdf(&dir));
    // snapshots of a run that began with the format, which then goes
    let _ = std::fs::remove_dir_all(dir.join(".satex-build/snap-doc"));
    let (_, said, _) = late("Third", "Own");
    assert!(said.contains("-fmt="), "{said}");
    std::fs::remove_dir_all(own_cache(&dir).join("formats")).unwrap();
    let (at, said, pdf) = late("Fourth", "Own");
    assert!(at.is_some_and(|(k, n)| k == n), "the format went: {said}");
    assert!(pdf == plain_pdf(&dir));
    // what only the format read has changed: no snapshot of that run holds
    dumped(&dir, "doc");
    let _ = std::fs::remove_dir_all(dir.join(".satex-build/snap-doc"));
    late("Fifth", "Own");
    std::fs::remove_dir_all(own_cache(&dir).join("formats")).unwrap();
    let (at, said, pdf) = late("Fifth", "New");
    assert!(at.is_none() && said.contains("full preamble"), "{said}");
    assert!(pdf == plain_pdf(&dir));
}

/// Pins that a build of a copied project ended the engines that wait for the project it is from.
#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn a_copy_of_a_project_leaves_the_snapshots_of_the_original() {
    if no_tex() {
        return;
    }
    let root = crate::support::scratch_dir(crate::support::tmp_root().join("satex-snap-copy"));
    let (dir, copy) = (root.join("proj"), root.join("copy"));
    chapters(&dir, ["", "", ""], "The end.");
    snap_start(&dir, &[]);
    let copied = std::process::Command::new("cp").arg("-r").args([&dir, &copy]).status().unwrap();
    assert!(copied.success());
    chapters(&copy, ["", "", "Copied."], "The end.");
    let (said, pdf) = snap_build(&copy, &[]);
    assert!(pdf == plain_pdf(&copy), "{said}");
    chapters(&dir, ["", "", "Edited."], "The end.");
    let (said, _) = snap_build(&dir, &[]);
    assert!(resumed_at(&said).is_some_and(|(k, n)| k == n), "{said}");
}

/// Pins that a pass run again for a changed `.aux` began at the preamble.
#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn a_pass_after_a_changed_aux_starts_past_the_preamble() {
    if no_tex() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-snap-aux")).join("proj");
    chapters(&dir, ["", "", ""], "The end.");
    snap_start(&dir, &[]);
    let more = "\\section{More}\\label{more}";
    chapters(&dir, ["", more, ""], "See \\ref{more}.");
    let (said, pdf) = snap_build(&dir, &[]);
    let second = said.lines().find(|l| l.starts_with("satex: pass 2: ")).unwrap_or_else(|| panic!("{said}"));
    assert!(second.contains("resumed at snapshot 1/"), "{said}");
    assert!(pdf == plain_pdf(&dir));
}

/// Pins that a title only a list shows, written to the `.aux`, cost the next build every snapshot.
#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn an_aux_that_reads_the_same_keeps_the_snapshots() {
    if no_tex() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-snap-writefile")).join("proj");
    let (title, main) = (|t: &str| format!("\\section{{{t}}}"), dir.join("doc.tex"));
    let write = |late: &str, last: &str| {
        chapters(&dir, ["", "", late], last);
        let text = std::fs::read_to_string(&main)
            .unwrap()
            .replace("\\tableofcontents\n", "")
            .replace("\\include{", "\\input{");
        std::fs::write(&main, text).unwrap();
    };
    write(&title("Old"), "The end.");
    snap_start(&dir, &[]);
    write(&title("New"), "The end.");
    let (said, _) = snap_build(&dir, &[]);
    assert_eq!(said.matches("satex: pass ").count(), 1, "{said}");
    for last in ["Another end.", "The last end."] {
        write(&title("New"), last);
        let (said, pdf) = snap_build(&dir, &[]);
        assert!(resumed_at(&said).is_some_and(|(k, n)| k == n), "{said}");
        assert!(pdf == plain_pdf(&dir));
    }
}

/// Pins that a watch overlooked what was saved while it built, and that a build went on for a text no longer there.
#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn an_edit_during_a_watched_build_is_built_next() {
    if no_tex() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-watch-during")).join("proj");
    chapters(&dir, ["", "", ""], "The end.");
    snap_start(&dir, &[]);
    let watch = Watching::start(&dir, &[]);
    let at = watch.wait(0, "satex: watch: ");
    // the pass lasts, so that the edit falls into it, and it writes a new label
    let slow = "\\newcount\\n\\loop\\ifnum\\n<29999999\\advance\\n1 \\repeat\\label{new}";
    chapters(&dir, ["", slow, ""], "The end.");
    let at = watch.wait(at, "satex: changed: ");
    std::thread::sleep(std::time::Duration::from_millis(400));
    chapters(&dir, ["", "\\label{new}", ""], "Newer.");
    let at = watch.wait(at, " s, stopped for a newer edit");
    let at = watch.wait(at, "satex: changed: ");
    watch.wait(at, " s, settled");
    assert!(pdf_text(&dir.join("doc.pdf")).contains("Newer."));
}

/// Pins that a viewer met a PDF still being written.
#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn a_pdf_is_whole_at_every_moment_of_the_next_build() {
    if no_tex() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-snap-pdf")).join("proj");
    chapters(&dir, ["", "", ""], "The end.");
    snap_start(&dir, &[]);
    let (done, pdf) = (std::sync::atomic::AtomicBool::new(false), dir.join("doc.pdf"));
    let torn = std::thread::scope(|s| {
        let reader = s.spawn(|| {
            let mut torn = 0;
            while !done.load(std::sync::atomic::Ordering::SeqCst) {
                let bytes = std::fs::read(&pdf).unwrap_or_default();
                torn += usize::from(!bytes.trim_ascii_end().ends_with(b"%%EOF"));
            }
            torn
        });
        chapters(&dir, ["", "\\section{More}\\label{more}", ""], "See \\ref{more}.");
        snap_build(&dir, &[]);
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        reader.join().unwrap()
    });
    assert_eq!(torn, 0, "a PDF without its end was there");
    assert!(!dir.join("doc.pdf.part").exists());
    assert!(std::fs::read(&pdf).unwrap() == plain_pdf(&dir));
}

/// Pins that a relative `SATEX_CACHE` made each format unusable: its link and its dump looked from other folders.
#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn a_relative_cache_folder_serves_formats() {
    if no_tex() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-relative-cache"));
    let build = |body: &str| {
        let text = format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
        std::fs::write(dir.join("doc.tex"), text).unwrap();
        let mut cmd = crate::support::satex();
        cmd.env("SATEX_CACHE", ".satex-cache").current_dir(&dir);
        let out =
            cmd.args(["compile", "-f", "doc.tex", "--system", "satex", "--set", "compile.explain=false"]).output();
        String::from_utf8_lossy(&out.unwrap().stderr).into_owned()
    };
    build("One.");
    dumped(&dir, "doc");
    let said = build("Two.");
    assert!(said.contains(" s, format, "), "{said}");
}

/// Pins that the formats of other documents pushed out the one a watch uses.
#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn thirty_other_documents_leave_a_watched_format() {
    if no_tex() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-watch-format")).join("proj");
    packaged(&dir, "Own", "First");
    snap_start(&dir, &[]);
    let formats = own_cache(&dir).join("formats");
    let ours = std::fs::read_dir(&formats).unwrap().flatten().next().unwrap().path();
    let watch = Watching::start(&dir, &["--set", "compile.format_size=20MB"]);
    let at = watch.wait(0, "satex: watch: ");
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(1800);
    let aged = |path: &std::path::Path| std::fs::File::open(path).unwrap().set_modified(old).unwrap();
    for i in 0..30 {
        let other = formats.join(format!("{i:016x}-{i:016x}"));
        std::fs::create_dir(&other).unwrap();
        for file in std::fs::read_dir(&ours).unwrap().flatten() {
            std::fs::copy(file.path(), other.join(file.file_name())).unwrap();
        }
    }
    std::fs::create_dir(formats.join(format!("{:016x}-{:016x}", 99, 99))).unwrap();
    for folder in std::fs::read_dir(&formats).unwrap().flatten() {
        std::fs::read_dir(folder.path()).unwrap().flatten().for_each(|f| aged(&f.path()));
        aged(&folder.path());
    }
    let other = dir.join("../other");
    packaged(&other, "Other", "Other");
    let mut cmd = crate::support::satex();
    cmd.env("SATEX_CACHE", own_cache(&dir)).current_dir(&other);
    cmd.args(["compile", "-f", "doc.tex", "--system", "satex", "--set", "compile.explain=false"]);
    assert!(cmd.args(["--set", "compile.format_size=20MB"]).output().unwrap().status.success());
    let left = std::fs::read_dir(&formats).unwrap().count();
    assert!(left < 30 && ours.join("doc.fmt").is_file(), "{left} left");
    assert!(!formats.join(format!("{:016x}-{:016x}", 99, 99)).exists(), "an empty folder stays");
    packaged(&dir, "Own", "Edited");
    let end = watch.wait(at, " s, settled");
    let said = watch.said()[at..end].to_string();
    assert!(said.contains("satex: format: used") || !said.contains("satex: format: "), "{said}");
    assert!(said.contains("resumed at snapshot") && !said.contains("full preamble"), "{said}");
}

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
    let second = holders();
    assert_eq!(second[..2], *left);
    assert!(end(&second));
    write("Another end.");
    let (said, pdf) = snap_build(&dir, &[every]);
    assert!(said.contains(&format!("no snapshot resumed, {} no longer held", second.len())), "{said}");
    assert!(pdf == plain_pdf(&dir), "the PDF differs from a plain build's");
}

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
    let tiny = "compile.snapshot_memory=0.0000000001";
    chapter(1, "Edited.");
    snap_build(&dir, &[tiny]);
    assert_eq!(live(), 0, "holders past the memory budget");
    chapter(chapters, "Edited again.");
    let (said, pdf) = snap_build(&dir, &[tiny]);
    assert!(resumed_at(&said).is_none(), "resumed a dropped holder: {said}");
    assert!(pdf == plain_pdf(&dir), "the PDF differs from a plain build's");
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

/// The tools run in the output directory, and still find the bibliography and the styles beside the document.
#[test]
#[cfg(unix)]
fn tools_find_the_documents_files_from_the_output_directory() {
    let tools = ["pdflatex", "kpsewhich", "biber", "bibtex"];
    if !crate::support::installed()
        || tools.iter().any(|t| satex::project::paths::which(t).is_err())
        || !crate::support::installed_file_has("biblatex.sty", "")
    {
        return;
    }
    let rows = [
        ("biber", "\\usepackage[backend=biber]{biblatex}\n\\addbibresource{refs.bib}\n", "\\printbibliography"),
        ("bibtex", "", "\\bibliographystyle{own}\\bibliography{refs}"),
    ];
    for (tool, head, tail) in rows {
        let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-compile-out-{tool}")));
        let doc = format!(
            "\\documentclass{{article}}\n{head}\\begin{{document}}\nSee \\cite{{knuth}}.\n{tail}\n\\end{{document}}\n"
        );
        std::fs::write(dir.join("doc.tex"), doc).unwrap();
        std::fs::write(dir.join("latexmkrc"), "$pdf_mode = 1;\n$out_dir = 'build';\n").unwrap();
        std::fs::write(dir.join("refs.bib"), "@book{knuth, author={D. Knuth}, title={T}, year={1984}}\n").unwrap();
        let plain = std::process::Command::new("kpsewhich").arg("plain.bst").output().unwrap().stdout;
        std::fs::copy(String::from_utf8_lossy(&plain).trim(), dir.join("own.bst")).unwrap();
        let out = crate::support::satex()
            .env("SATEX_CACHE", own_cache(&dir))
            .args(["compile", "-f", "doc.tex", "--no-tui", "--system", "satex"])
            .args(["--set", "limits.seconds=0", "--set", "compile.explain=false"])
            .current_dir(&dir)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{tool}\n{said}");
        let bbl = std::fs::read_to_string(dir.join("build/doc.bbl")).unwrap_or_default();
        assert!(bbl.contains("knuth"), "{tool}: {bbl}\n{said}");
    }
}
