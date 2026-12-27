//! A cache directory carried to another run of a CI job: the checkout, the home folder, the TeX
//! trees and the cache directory itself may each be somewhere else, a file may be edited, part of
//! the cache may be gone. A run on it reports what a run on an empty cache reports, and reuses
//! what the change left valid.

use std::path::{Path, PathBuf};
use std::process::Stdio;

const MAIN: &str = "\\documentclass{article}\n\\usepackage{url}\n\\begin{document}\n\\section{One}\\label{one}\n\
    \\input{part}\n\\end{document}\n";
const PART: &str = "See \\ref{one} and \\url{https://example.org}.\n";

fn scratch(tag: &str) -> PathBuf {
    crate::support::scratch_dir(crate::support::tmp_root().join(format!("cache-ci-{tag}-{}", std::process::id())))
}

fn project(dir: &Path, main: &str) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("main.tex"), main).unwrap();
    std::fs::write(dir.join("part.tex"), PART).unwrap();
    dir.to_path_buf()
}

/// What a run of `project` on `cache` reports, with the project's path left out, and what `-v` says.
fn lint(project: &Path, cache: &Path, env: &[(&str, &Path)]) -> (String, String) {
    let mut command = crate::support::satex();
    command.args(["-v", "lint", "-f", "main.tex", "--format", "json"]).env("SATEX_CACHE", cache);
    command.envs(env.iter().copied());
    let out = command.current_dir(project).stdin(Stdio::null()).output().unwrap();
    let at = project.display().to_string();
    (String::from_utf8_lossy(&out.stdout).replace(&at, "PROJECT"), String::from_utf8_lossy(&out.stderr).into_owned())
}

/// The report of a run on a cache that holds the kernels alone.
fn cold(project: &Path, tag: &str, env: &[(&str, &Path)]) -> String {
    lint(project, &crate::support::own_cache(scratch(tag)), env).0
}

fn document_served(said: &str) -> bool {
    said.contains("cache document: reused")
}

/// The packages `-v` says a run read anew.
fn rebuilt(said: &str) -> Vec<&str> {
    said.lines()
        .filter(|l| l.starts_with("satex: cache ") && l.contains(": rebuilt") && !l.contains(" document:"))
        .collect()
}

/// Where the cache directory lies says nothing about a document, and neither does the
/// checkout's path about a package. Pinned bug: the document cache keyed on `SATEX_CACHE`, so a
/// cache restored to another folder served no stored run. A checkout elsewhere runs the document
/// again (a stored run names its files by their whole paths) from the packages' caches.
#[test]
fn a_moved_cache_and_a_moved_checkout_reuse_what_they_can() {
    if !crate::support::installed() {
        return;
    }
    let root = scratch("moved");
    let here = project(&root.join("here"), MAIN);
    let cache = crate::support::own_cache(root.join("cache"));
    let (first, _) = lint(&here, &cache, &[]);
    assert_eq!(first, cold(&here, "moved-cold", &[]), "the first run is a cold one");
    let (again, said) = lint(&here, &cache, &[]);
    assert!(document_served(&said), "an unchanged rerun is served: {said}");
    assert_eq!(again, first);

    let moved = root.join("restored/cache");
    std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
    std::fs::rename(&cache, &moved).unwrap();
    let (restored, said) = lint(&here, &moved, &[]);
    assert!(document_served(&said), "the cache directory's path is no part of the key: {said}");
    assert_eq!(restored, first);

    let there = project(&root.join("elsewhere/checkout"), MAIN);
    let (elsewhere, said) = lint(&there, &moved, &[]);
    assert_eq!(rebuilt(&said), Vec::<&str>::new(), "every package comes from its cache");
    assert_eq!(elsewhere, first, "the checkout's path changes no finding");
}

/// A served run must be the run of the files as they are now. An edited file and a
/// cache with files missing (restored from an older key) each give the report of a cold run.
#[test]
fn an_edit_and_a_partial_cache_report_as_a_cold_run() {
    if !crate::support::installed() {
        return;
    }
    let root = scratch("edit");
    let dir = project(&root.join("p"), MAIN);
    let cache = crate::support::own_cache(root.join("cache"));
    let (first, _) = lint(&dir, &cache, &[]);

    std::fs::write(dir.join("part.tex"), format!("{PART}\\section{{Two}}\\undefinedhere\n")).unwrap();
    let (edited, said) = lint(&dir, &cache, &[]);
    assert!(!document_served(&said), "an edited file is read again");
    assert_ne!(edited, first);
    assert_eq!(edited, cold(&dir, "edit-cold", &[]), "the edited project as on an empty cache");

    let package = |name: &str| name.starts_with("package-") || name.starts_with("document-");
    let mut dropped = 0;
    for entry in std::fs::read_dir(&cache).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Every other package and the stored run: what an older cache lacks.
        if package(&name) && name.ends_with(".postcard") {
            dropped += 1;
            if dropped % 2 == 1 || name.starts_with("document-") {
                std::fs::remove_file(entry.path()).unwrap();
            }
        }
    }
    assert!(dropped > 1, "the run stored package caches to drop");
    let (partial, said) = lint(&dir, &cache, &[]);
    assert!(!rebuilt(&said).is_empty(), "the missing packages are read again: {said}");
    assert_eq!(partial, edited, "a partial cache changes no finding");
}

/// A personal tree `dir/texmf` with one package, which defines `\fromhome`.
#[cfg(unix)]
fn home_with_tree(dir: &Path, package: bool) -> PathBuf {
    let at = dir.join("texmf/tex/latex/homepkg");
    if package {
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(at.join("homepkg.sty"), "\\ProvidesPackage{homepkg}\n\\newcommand\\fromhome{home}\n").unwrap();
    } else {
        std::fs::create_dir_all(dir).unwrap();
    }
    dir.to_path_buf()
}

/// Kpathsea finds the personal tree by `HOME`, so another user's run reads other
/// trees. Pinned bug: the trees `kpsewhich` named were kept per `kpsewhich` binary alone, and the
/// document cache did not hold `HOME`: with a cache another user filled, a run never saw its own
/// `~/texmf` and reported the other user's findings.
#[cfg(unix)]
#[test]
fn another_home_reads_its_own_trees() {
    if !crate::support::installed() {
        return;
    }
    let root = scratch("home");
    let main = "\\documentclass{article}\n\\IfFileExists{homepkg.sty}{\\usepackage{homepkg}}{}\n\
        \\begin{document}\n\\fromhome\n\\end{document}\n";
    let dir = project(&root.join("p"), main);
    let cache = crate::support::own_cache(root.join("cache"));
    let (bare, with) = (home_with_tree(&root.join("home1"), false), home_with_tree(&root.join("home2"), true));
    // The suite's own `TEXMFHOME` would hide the tree under `HOME`.
    let run = |home: &Path, cache: &Path| {
        let mut command = crate::support::satex();
        command.args(["lint", "-f", "main.tex", "--format", "json"]).env_remove("TEXMFHOME").env("HOME", home);
        let out = command.env("SATEX_CACHE", cache).current_dir(&dir).stdin(Stdio::null()).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let without = run(&bare, &cache);
    assert!(without.contains("fromhome"), "without the tree the command is undefined: {without}");
    let served = run(&with, &cache);
    assert_eq!(served, run(&with, &crate::support::own_cache(scratch("home-cold"))), "as on an empty cache");
    assert_ne!(served, without, "the tree under the new home is read");
}

/// An archive restores a tree with new file times and the same bytes, so times alone
/// must not void a stored run, and bytes must. Pinned bug: a tree's `ls-R` was compared by size
/// and times only, so on a CI runner (a restored TeX Live, a container layer) no stored run was
/// ever served and the trees were indexed on every run.
#[cfg(unix)]
#[test]
fn a_restored_tree_serves_and_a_changed_one_does_not() {
    if !crate::support::installed() {
        return;
    }
    let root = scratch("tree");
    let dir = project(&root.join("p"), MAIN);
    let cache = crate::support::own_cache(root.join("cache"));
    let tree = root.join("tree");
    let listing = "% ls-R -- filename database for kpathsea; do not change this line.\n./tex/latex/own:\nown.sty\n";
    std::fs::create_dir_all(tree.join("tex/latex/own")).unwrap();
    std::fs::write(tree.join("tex/latex/own/own.sty"), "\\ProvidesPackage{own}\n").unwrap();
    std::fs::write(tree.join("ls-R"), listing).unwrap();
    let env = [("TEXMFHOME", tree.as_path())];
    let (first, _) = lint(&dir, &cache, &env);
    // The same bytes under a new time, as unpacking writes them.
    std::fs::remove_file(tree.join("ls-R")).unwrap();
    std::fs::write(tree.join("ls-R"), listing).unwrap();
    let (restored, said) = lint(&dir, &cache, &env);
    assert!(document_served(&said), "the tree holds what it held: {said}");
    assert_eq!(restored, first);
    // A package the document loads now comes from this tree.
    std::fs::create_dir_all(tree.join("tex/latex/url")).unwrap();
    std::fs::write(tree.join("tex/latex/url/url.sty"), "\\ProvidesPackage{url}\n\\newcommand\\url[1]{#1}\n").unwrap();
    std::fs::write(tree.join("ls-R"), format!("{listing}\n./tex/latex/url:\nurl.sty\n")).unwrap();
    let (changed, said) = lint(&dir, &cache, &env);
    assert!(!document_served(&said), "a tree that lists another file is read again");
    assert_eq!(changed, cold(&dir, "tree-cold", &env), "the changed tree as on an empty cache");
}

/// A project with the package `own` beside it.
fn owning(dir: PathBuf, main: &str) -> PathBuf {
    project(&dir, main);
    std::fs::write(dir.join("own.sty"), "\\ProvidesPackage{own}\n\\newcommand\\ownword{word}\n").unwrap();
    dir
}

/// The CI action restores one folder for whatever the next commit brings. Each project
/// is linted on the cache both filled, then after a changed package and changed settings, and
/// reports what a run on an empty cache reports.
#[test]
fn a_shared_cache_reports_as_a_cold_run_after_a_changed_package_or_config() {
    if !crate::support::installed() {
        return;
    }
    let root = scratch("change");
    let cache = crate::support::own_cache(root.join("cache"));
    let main = |package: &str, body: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage{{{package}}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
        )
    };
    let projects = [
        owning(root.join("local"), &main("own", "\\ownword\\input{part}")),
        owning(root.join("url"), &main("url,own", "\\ownword\\url{a}\\undefinedhere")),
    ];
    let same = |dir: &Path, what: &str| {
        let served = lint(dir, &cache, &[]).0;
        let tag = format!("change-{what}-{}", dir.file_name().unwrap().to_string_lossy());
        assert_eq!(served, cold(dir, &tag, &[]), "{what}, {}", dir.display());
        served
    };
    let first = projects.clone().map(|dir| same(&dir, "first"));
    for (dir, before) in projects.iter().zip(&first) {
        assert_eq!(&same(dir, "again"), before);
        // the package loses its command, so the document's use of it is another finding
        std::fs::write(dir.join("own.sty"), "\\ProvidesPackage{own}\n").unwrap();
        assert_ne!(&same(dir, "package"), before, "the changed package is read");
        std::fs::write(dir.join("satex.yaml"), "lint_off: [undefined-control-sequence]\n").unwrap();
        same(dir, "config");
    }
}

/// Another engine and another TeX tree have other kernels, which the restored folder
/// lacks or must not use. Each is told apart by a command only it defines, and the run after goes
/// back to what it reported before.
#[test]
fn another_engine_or_tree_takes_its_own_kernel() {
    if !crate::support::installed() {
        return;
    }
    let root = scratch("kernel");
    let cache = crate::support::own_cache(root.join("cache"));
    let dir = owning(
        root.join("p"),
        "\\documentclass{article}\n\\usepackage{iftex}\n\\begin{document}\n\\fromtree\n\
         \\ifxetex\\fromxetex\\else\\frompdftex\\fi\n\\end{document}\n",
    );
    // A tree whose `texsys.cfg` the kernel reads.
    let tree = root.join("texmf");
    std::fs::create_dir_all(tree.join("tex/latex/local")).unwrap();
    std::fs::write(tree.join("tex/latex/local/texsys.cfg"), "\\def\\fromtree{tree}\n").unwrap();

    let first = lint(&dir, &cache, &[]).0;
    assert!(first.contains("frompdftex") && first.contains("fromtree"), "{first}");
    std::fs::write(dir.join("satex.yaml"), "engine: xetex\n").unwrap();
    let other = lint(&dir, &cache, &[]).0;
    assert!(other.contains("fromxetex") && !other.contains("frompdftex"), "{other}");
    std::fs::remove_file(dir.join("satex.yaml")).unwrap();
    let inside = lint(&dir, &cache, &[("TEXMFHOME", tree.as_path())]).0;
    assert!(!inside.contains("fromtree"), "the kernel of the changed tree is built: {inside}");
    assert_eq!(lint(&dir, &cache, &[]).0, first);
}

/// A release ships kernels as a cache archive. `cache fetch` takes one only under its
/// checksum, and a run then reads no `latex.ltx` and reports what a run that built its own reports.
#[test]
fn a_fetched_kernel_is_checked_and_spares_the_build() {
    use sha2::Digest;
    if !crate::support::installed() {
        return;
    }
    let root = scratch("fetch");
    let dir = project(&root.join("p"), MAIN);
    let built = crate::support::own_cache(root.join("built"));
    let archive = root.join("kernels.bin");
    let satex = |args: &[&std::ffi::OsStr], cache: &Path| {
        let mut command = crate::support::satex();
        command.args(args).env("SATEX_CACHE", cache).current_dir(&root).stdin(Stdio::null()).output().unwrap()
    };
    let out = satex(&["cache".as_ref(), "export".as_ref(), archive.as_ref()], &built);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let sum: String =
        sha2::Sha256::digest(std::fs::read(&archive).unwrap()).iter().map(|b| format!("{b:02x}")).collect();

    let fetched = root.join("fetched");
    let fetch = |sum: &str| {
        let args = ["cache", "fetch", "--url"].map(std::ffi::OsStr::new);
        let args = [&args[..], &[archive.as_ref(), "--sha256".as_ref(), sum.as_ref()]].concat();
        satex(&args, &fetched).status.success()
    };
    assert!(!fetch(&"0".repeat(sum.len())), "another checksum");
    assert!(!fetched.exists(), "nothing is written unverified");
    assert!(fetch(&sum));
    let (report, said) = lint(&dir, &fetched, &[]);
    assert!(!said.contains("building kernel cache"), "{said}");
    assert_eq!(report, cold(&dir, "fetch-cold", &[]));
}

/// A run that stores only its document grows the directory too, so the size bound
/// applies there as after a package. Pinned bug: only a stored package pruned, so one stored run
/// and its checkpoints per document piled up past `limits.cache_size`. What the run uses stays,
/// and `satex cache prune --size` trims on demand.
#[test]
fn stored_runs_stay_within_the_size_bound() {
    if !crate::support::installed() {
        return;
    }
    let root = scratch("size");
    let cache = crate::support::own_cache(root.join("cache"));
    let stored = |cache: &Path| {
        let names = std::fs::read_dir(cache).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
        let mut names: Vec<String> = names.filter(|n| n.starts_with("document-")).collect();
        names.sort();
        names
    };
    let run = |name: &str, bound: Option<u64>| {
        let dir = project(&root.join(name), MAIN);
        let mut command = crate::support::satex();
        command.args(["lint", "-f", "main.tex"]).env("SATEX_CACHE", &cache);
        if let Some(bound) = bound {
            command.args(["--set", &format!("limits.cache_size={bound}B")]);
        }
        assert!(command.current_dir(&dir).stdin(Stdio::null()).output().is_ok());
    };
    run("a", None);
    run("b", None);
    let before = stored(&cache);
    assert_eq!(before.len(), 2, "one stored run per document");
    // As pruning counts: the cache files, a linked kernel by its link.
    let size = |cache: &Path| -> u64 {
        let files = std::fs::read_dir(cache)
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "postcard"));
        files.filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()
    };
    // Room for what is there and no more: the third run's store must drop an older one.
    let bound = size(&cache);
    run("c", Some(bound));
    let after = stored(&cache);
    // each cache file and its size, newest last: which store ran past the bound
    let listing = |cache: &Path| {
        let mut all: Vec<_> = (std::fs::read_dir(cache).unwrap().flatten())
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.file_name(), e.metadata().ok()?.len())))
            .collect();
        all.sort();
        all.into_iter().map(|(_, n, len)| format!("{} {len}", n.to_string_lossy())).collect::<Vec<_>>().join("\n")
    };
    assert!(
        size(&cache) <= bound,
        "the bound holds after a document's store: {} of {bound}\n{}",
        size(&cache),
        listing(&cache)
    );
    assert!(after.iter().any(|n| !before.contains(n)), "the run just stored stays: {after:?}");

    let prune = crate::support::satex()
        .args(["cache", "prune", "--size", "1B"])
        .env("SATEX_CACHE", &cache)
        .current_dir(&root)
        .output()
        .unwrap();
    assert!(prune.status.success(), "{}", String::from_utf8_lossy(&prune.stderr));
    assert_eq!(stored(&cache), Vec::<String>::new(), "`--size` trims below `limits.cache_size`");
}

/// A cache file cut short (a download that ended early, a full disk) must cost a
/// rebuild, never a wrong answer, and CI wants to know before the run. `satex cache verify`
/// removes what does not decode and keeps the rest.
#[test]
fn verify_removes_a_cut_cache_and_keeps_the_sound_ones() {
    if !crate::support::installed() {
        return;
    }
    let root = scratch("verify");
    let dir = project(&root.join("p"), MAIN);
    let cache = crate::support::own_cache(root.join("cache"));
    let (first, _) = lint(&dir, &cache, &[]);
    let files = |cache: &Path| {
        let all = std::fs::read_dir(cache).unwrap().flatten().map(|e| e.path());
        all.filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("package-url-")))
            .collect::<Vec<_>>()
    };
    let verify = || {
        let out = crate::support::satex()
            .args(["cache", "verify", "--format", "json"])
            .env("SATEX_CACHE", &cache)
            .current_dir(&root)
            .output()
            .unwrap();
        serde_json::from_slice::<serde_json::Value>(&out.stdout).expect("a JSON line")
    };
    assert_eq!(verify()["removed"].as_array().map(Vec::len), Some(0), "a cache a run just wrote is sound");
    let package =
        files(&cache).into_iter().find(|p| p.extension().is_some_and(|e| e == "postcard")).expect("url's cache");
    let bytes = std::fs::read(&package).unwrap();
    std::fs::write(&package, &bytes[..bytes.len() / 2]).unwrap();
    let report = verify();
    let removed: Vec<&str> = report["removed"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
    assert_eq!(removed, [package.file_name().unwrap().to_str().unwrap()], "{report}");
    assert!(!package.exists());
    // The stored run read that package's file, which is unchanged: it stands without the cache.
    assert_eq!(lint(&dir, &cache, &[]).0, first);
}

/// A package reads a file whose name it computes, so the load stands in no text that names it. pdfLaTeX stops on the
/// error raised in that file, and the document's `\usepackage` is where it stands, cold and cached.
/// Bug: the load stood at expl3's own `\input`, from which none leads back, and the run was called complete (ctex's fontsets).
#[test]
fn an_error_in_a_file_a_package_computes_stands_at_the_documents_request() {
    if !crate::support::installed() {
        return;
    }
    let root = scratch("deep");
    let tree = root.join("tree");
    let at = tree.join("tex/latex/deep");
    std::fs::create_dir_all(&at).unwrap();
    let raw = "\\cs_new_protected:Npn \\deep_input:n #1 { \\tex_input:D #1 \\scan_stop: }";
    let kernel = "\\cs_new_protected:Npn \\deep_input:n #1 { \\file_input:n {#1} }";
    let latex = "\\cs_new_protected:Npn \\deep_input:n #1 { \\InputIfFileExists {#1} { } { } }";
    let critical = "\\msg_critical:nn { deep } { fault }";
    let rows = [
        ("critical", kernel, critical),
        ("plain", kernel, "\\errmessage{Deep~fault}"),
        ("raw", raw, critical),
        ("latex", latex, critical),
        ("quiet", kernel, "\\bool_if:nT { \\c_false_bool } { \\errmessage{Deep~fault} }"),
    ];
    let env = [("TEXMFHOME", tree.as_path())];
    for (name, input, fault) in rows {
        let package = format!(
            "\\ProvidesExplPackage{{deep{name}}}{{2024-01-01}}{{1.0}}{{}}\n\
             \\msg_new:nnn {{ deep }} {{ fault }} {{ Deep~fault\\\\below }}\n\\tl_new:N \\g_deep_tl\n\
             \\tl_gset:Nn \\g_deep_tl {{ {name} }}\n{input}\n\
             \\cs_new_protected:Npn \\deep_load: {{ \\deep_input:n {{ part- \\g_deep_tl .def }} }}\n\\deep_load:\n"
        );
        std::fs::write(at.join(format!("deep{name}.sty")), package).unwrap();
        std::fs::write(at.join(format!("part-{name}.def")), format!("{fault}\n")).unwrap();
        let main = format!(
            "\\documentclass{{article}}\n\\usepackage{{deep{name}}}\n\\begin{{document}}\nx\n\\end{{document}}\n"
        );
        let dir = project(&root.join(name), &main);
        if let Ok(pdflatex) = satex::project::paths::which("pdflatex") {
            let mut run = std::process::Command::new(pdflatex);
            run.args(["-interaction=nonstopmode", "main.tex"]).env("TEXMFHOME", &tree).current_dir(&dir);
            run.stdin(Stdio::null()).output().unwrap();
            let log = std::fs::read(dir.join("main.log")).unwrap_or_default();
            let stops = String::from_utf8_lossy(&log).lines().any(|l| l.starts_with('!'));
            assert_eq!(stops, name != "quiet", "{name}: pdfLaTeX");
        }
        let cache = crate::support::own_cache(root.join(format!("cache-{name}")));
        for read in ["cold", "cached"] {
            let (json, _) = lint(&dir, &cache, &env);
            let rows: Vec<satex::queries::query::Record> = serde_json::from_str(&json).unwrap();
            let raised: Vec<_> = rows.iter().filter(|r| r["code"] == "raised-error").collect();
            assert_eq!(raised.is_empty(), name == "quiet", "{name}, {read}: {json}");
            assert!(raised.iter().all(|r| !r["message"].as_str().unwrap().contains("(deep)")), "{name}: {raised:?}");
            assert!(raised.iter().all(|r| r["line"] == 2 && r["severity"] == "error"), "{name}, {read}: {raised:?}");
        }
        // the document changed: only the package is served now
        std::fs::write(dir.join("main.tex"), main.replace("\nx\n", "\nxy\n")).unwrap();
        let (json, _) = lint(&dir, &cache, &env);
        assert_eq!(json.contains("raised-error"), name != "quiet", "{name}, served package: {json}");
    }
}
