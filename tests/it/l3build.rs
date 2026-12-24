//! l3build bundles: the `build.lua` is run, and what it configures decides
//! where the package under development is found and which engine runs.

use std::path::{Path, PathBuf};

use crate::support::installed;
use satex::analysis::facts::LoadStatus;
use satex::analysis::machine::Machine;
use satex::project::config::Engine;

/// A bundle in a fresh directory: `build.lua`, a `.dtx` with its `.ins`
/// under `src/`, a document and a test.
fn bundle(name: &str) -> PathBuf {
    let dir = crate::support::tmp_root().join(format!("satex-l3build-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::create_dir_all(dir.join("testfiles")).unwrap();
    let write = |file: &str, text: &str| std::fs::write(dir.join(file), text).unwrap();
    write(
        "build.lua",
        "module = \"demo\"\nsourcefiledir = \"src\"\ntypesetfiles = {\"demo-doc.tex\"}\n\
         typesetexe = \"lualatex\"\ncheckengines = {\"xetex\", \"pdftex\"}\n\
         -- l3build's own functions are stubbed, so this does not stop the run\n\
         uploadconfig = { pkg = module, author = uploadconfig.author }\n",
    );
    write(
        "src/demo.dtx",
        "% \\iffalse\n%<*driver>\n\\documentclass{ltxdoc}\n%</driver>\n% \\fi\n\
         %<*package>\n\\ProvidesPackage{demo}\n\\newcommand\\demo{x}\n%</package>\n\
         %<*other>\n\\newcommand\\notdemo{y}\n%</other>\n",
    );
    write(
        "src/demo.ins",
        "\\input docstrip\n\\generate{\\file{demo.sty}{\\from{demo.dtx}{package}}}\n\\endbatchfile\n",
    );
    write("demo-doc.tex", "\\documentclass{article}\n\\usepackage{demo}\n\\begin{document}\n\\demo\n\\end{document}\n");
    write(
        "testfiles/basic.lvt",
        "\\documentclass{article}\n\\usepackage{demo}\n\\begin{document}\\demo\\end{document}\n",
    );
    dir
}

fn analyze(path: &Path) -> satex::analysis::machine::Analysis {
    let source = std::fs::read_to_string(path).unwrap();
    let cfg = crate::support::config();
    Machine::analyze(&source, Some(path), &cfg)
}

#[test]
fn the_package_under_development_is_read_from_its_dtx() {
    if !installed() {
        return;
    }
    let dir = bundle("dtx");
    let analysis = analyze(&dir.join("demo-doc.tex"));
    let config = analysis.project.l3build.as_ref().expect("build.lua is read");
    assert_eq!(config.string("module"), Some("demo"));
    let load = analysis.facts.loads.iter().find(|l| l.name == "demo").expect("demo is loaded");
    assert_eq!(load.status, LoadStatus::Read);
    assert!(load.path.as_deref().is_some_and(|p| p.ends_with("demo.dtx")), "{:?}", load.path);
    let defined = |name: &str| analysis.interner.lookup(name).is_some_and(|sym| analysis.env.is_defined(sym));
    assert!(defined("demo"), "the `package` guard is extracted");
    assert!(!defined("notdemo"), "the `other` guard is not what demo.ins generates");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn documents_are_typeset_with_typesetexe_and_tests_checked_with_the_first_engine() {
    let dir = bundle("engines");
    let doc = analyze(&dir.join("demo-doc.tex"));
    assert_eq!(doc.plugins.engine, Engine::LuaTeX);
    let test = analyze(&dir.join("testfiles/basic.lvt"));
    // Older l3build (TeX Live 2019) defaults `stdengine` to `pdftex`, not to the first check engine.
    let first = crate::support::installed_file_has("l3build-variables.lua", "checkengines[1]");
    assert_eq!(test.plugins.engine, if first { Engine::XeTeX } else { Engine::PdfTeX });
    let config = test.project.l3build.as_ref().expect("found from a subdirectory");
    assert_eq!(config.check_engines(), vec![Engine::XeTeX, Engine::PdfTeX]);
    assert_eq!(config.tests().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The sketch a build runs on (`satex compile`) reads the build configuration as the run does:
/// both pick `typesetexe`'s engine for a document. Pins the sketch that read only magic
/// comments, so the build ran pdfLaTeX where the analysis ran LuaLaTeX.
#[test]
fn a_build_sketch_picks_the_engine_the_run_picks() {
    let dir = bundle("sketch");
    let path = dir.join("demo-doc.tex");
    let source = std::fs::read_to_string(&path).unwrap();
    let sketch = satex::analysis::machine::Analysis::sketch(
        &source,
        std::slice::from_ref(&path),
        &crate::support::config(),
        Vec::new(),
    );
    assert_eq!(sketch.plugins.engine, Engine::LuaTeX);
    assert_eq!(sketch.plugins.engine, analyze(&path).plugins.engine);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn defaults_come_from_l3build_itself() {
    if satex::project::paths::which("texlua").is_err() || !installed() {
        return;
    }
    let dir = bundle("defaults");
    let config =
        satex::plugins::l3build::L3build::read(&dir, &crate::support::settings(&dir).l3build).expect("build.lua");
    assert_eq!(config.how, "texlua");
    // l3build-variables.lua: `unpackfiles = unpackfiles or {"*.ins"}`.
    assert_eq!(config.list("unpackfiles"), vec!["*.ins".to_string()]);
    assert!(config.batches().iter().any(|batch| batch.ends_with("demo.ins")), "{:?}", config.batches());
    let _ = std::fs::remove_dir_all(&dir);
}

/// `build.lua` is run sandboxed: a file it opens for update (`r+`) or for
/// writing is refused, so reading a bundle never changes a file.
#[test]
fn build_lua_cannot_write_a_file() {
    if !installed() || satex::project::paths::which("texlua").is_err() {
        return;
    }
    let dir = bundle("sandbox");
    let victim = dir.join("victim.txt");
    std::fs::write(&victim, "kept\n").unwrap();
    std::fs::write(
        dir.join("build.lua"),
        "module = \"demo\"\n\
         for _, mode in ipairs({\"r+\", \"w\", \"a\", \"w+\"}) do\n\
           local f = io.open(\"victim.txt\", mode)\n\
           if f and f.write then f:write(\"changed\") end\n\
           if f and f.close then f:close() end\n\
         end\n\
         local r = io.open(\"victim.txt\")\n\
         if r and r.write then r:write(\"changed\") end\n",
    )
    .unwrap();
    let analysis = analyze(&dir.join("demo-doc.tex"));
    assert_eq!(analysis.project.l3build.as_ref().and_then(|c| c.string("module")), Some("demo"));
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "kept\n");
}

/// Intuition: a build file is a program, so it may never end. It gets `l3build.seconds`, is
/// stopped, and its plain assignments are read, once per process however often it is asked.
/// Pins: `while true do end` in a `build.lua` hung `satex lint` and the editor.
#[test]
fn a_build_lua_that_never_ends_is_stopped() {
    let dir = bundle("endless");
    std::fs::write(dir.join("build.lua"), "module = \"endless\"\npcall(function() while true do end end)\n").unwrap();
    let settings = satex::project::config::L3buildConfig { seconds: 1, ..Default::default() };
    let start = crate::support::worked();
    for _ in 0..20 {
        let config = satex::plugins::l3build::L3build::read(&dir, &settings).expect("build.lua is read");
        assert_eq!((config.string("module"), config.how), (Some("endless"), "read"));
    }
    let took = crate::support::worked() - start;
    // run every time, the loop would cost the 20 reads a second each
    assert!(took.as_secs() < 10, "each read ran the loop again: {took:?}");
    let out = crate::support::satex()
        .args(["lint", "-f", "demo-doc.tex", "--set", "l3build.seconds=1", "--set", "kernel=plain"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    if satex::project::paths::which("texlua").is_ok() {
        assert!(said.contains("build.lua: not finished after 1 s"), "{said}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Intuition: a `build.lua` that fails leaves its later settings unread, and the run says so.
/// Pins: a syntax error in `build.lua` was silent: the bundle just looked configured by less.
#[test]
fn a_failing_build_file_is_named() {
    if !installed() || satex::project::paths::which("texlua").is_err() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-l3build-broken"));
    std::fs::write(dir.join("build.lua"), "module = \"demo\"\nthis is not lua (((\n").unwrap();
    std::fs::write(dir.join("m.tex"), "\\documentclass{article}\n\\begin{document}x\\end{document}\n").unwrap();
    let out = crate::support::satex().args(["lint", "-f", "m.tex"]).current_dir(&dir).output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("build.lua:") && stderr.contains("only what it assigns before is used"), "{stderr}");
}
