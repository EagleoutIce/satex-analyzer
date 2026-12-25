//! ConTeXt documents: what satex says of them, and that it claims nothing it did
//! not read. The fixtures are small documents that `context` (TeX Live 2026, LMTX)
//! typesets without error, except `missing.tex`, whose one command is undefined.

use std::path::{Path, PathBuf};

use satex::analysis::machine::{Analysis, Machine};
use satex::plugins::{Kernel, discovery};
use satex::project::config::Engine;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/context")
}

/// Every fixture, the project's files included, with its text.
fn documents() -> Vec<(PathBuf, String)> {
    let in_dir = |dir: PathBuf| std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path());
    let mut files: Vec<PathBuf> = in_dir(fixtures()).chain(in_dir(fixtures().join("project"))).collect();
    files.retain(|f| f.extension().is_some_and(|e| e == "tex"));
    files.sort();
    files.into_iter().map(|f| (f.clone(), std::fs::read_to_string(f).unwrap())).collect()
}

fn run(path: &Path, source: &str) -> Analysis {
    Machine::analyze(source, Some(path), &crate::support::config())
}

/// ConTeXt's kernel is not read, so satex knows neither what is verbatim (`\starttyping`, Lua,
/// MetaPost) nor what a command does: it reports nothing about the text and says that the run is
/// not whole. Pins: Lua strings were typographic quotes, MetaPost had spaces before `;`, a
/// project's product was a broken LaTeX document, and the run called itself complete.
#[test]
fn a_context_document_gets_no_false_finding_and_is_never_complete() {
    for (path, source) in documents() {
        let analysis = run(&path, &source);
        let name = path.file_name().unwrap().to_string_lossy();
        assert_eq!(analysis.plugins.kernel, Kernel::Context, "{name}");
        assert_eq!(analysis.plugins.engine, Engine::LuaTeX, "{name}");
        assert_eq!(analysis.plugins.program, "context", "{name}");
        let found = satex::linter::lint(&analysis);
        assert!(found.is_empty(), "{name}: {found:?}");
        let end = satex::cli::render::lint_end(&analysis, &found);
        assert!(end.contains("incomplete") && end.contains("context-kernel"), "{name}: {end}");
        // in words, not by the code alone
        assert!(end.contains("ConTeXt's kernel is not interpreted"), "{name}: {end}");
        assert!(crate::support::diagnosed(&analysis, "no-format").is_empty(), "{name}: latex.ltx is not missed");
    }
}

/// A LaTeX document may show ConTeXt code. Pins: `\starttext` anywhere in a file, as in a
/// verbatim, made it ConTeXt, and satex then found nothing in it.
#[test]
fn a_latex_document_that_shows_context_code_stays_latex() {
    let shown = "\\documentclass{article}\n\\begin{document}\n\\begin{verbatim}\n\\starttext\n\\end{verbatim}\n";
    assert_eq!(Kernel::detect(shown), Some(Kernel::Latex));
    assert_eq!(Kernel::detect("The command \\starttext opens a text.\n"), None);
    assert_eq!(Kernel::detect("\\starttexts\n"), None);
    assert_eq!(Kernel::detect("% a comment\n  \\starttext\n\\documentclass\n\\stoptext\n"), Some(Kernel::Context));
}

/// A run without a file name starts from the project's documents: ConTeXt's are its texts and
/// products, and components and environments belong to a product. Pins: none was found.
#[test]
fn a_context_project_starts_from_its_product() {
    let project = discovery::scan(&fixtures().join("project"));
    let names = |files: &[PathBuf]| -> Vec<String> {
        files.iter().map(|f| f.file_stem().unwrap().to_string_lossy().into_owned()).collect()
    };
    assert_eq!(names(&project.documents), ["prd_book"]);
    assert_eq!(names(&project.inputs), ["c_one", "c_two", "env_book", "prj_book"]);
}

/// `satex compile` builds a ConTeXt document with `context` and places its error. Pins: a document
/// without a magic comment was built with pdflatex, and one with it got pdfTeX's options.
#[test]
fn a_context_document_is_built_by_context() {
    if satex::project::paths::which("context").is_err() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-compile-context"));
    let build = |name: &str| {
        std::fs::copy(fixtures().join(name), dir.join(name)).unwrap();
        let out = crate::support::satex()
            .args(["compile", "-f", name, "--format", "json"])
            .current_dir(&dir)
            // ConTeXt's file database and format go there, not to the user's
            .envs(["TEXMFCACHE", "TEXMFVAR"].map(|v| (v, dir.join("var"))))
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .output()
            .unwrap();
        (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
    };
    std::fs::create_dir_all(dir.join("var")).unwrap();
    // a fresh ConTeXt knows its own scripts only after this
    let _ = std::process::Command::new(satex::cli::compile::at_home(satex::project::paths::which("mtxrun").ok()))
        .arg("--generate")
        .envs(["TEXMFCACHE", "TEXMFVAR"].map(|v| (v, dir.join("var"))))
        .current_dir(&dir)
        .output();
    let (_, said) = build("define.tex");
    assert!(dir.join("define.pdf").is_file(), "{said}");
    let (rows, said) = build("missing.tex");
    let rows: Vec<serde_json::Value> = serde_json::from_str(&rows).unwrap_or_else(|e| panic!("{e}: {said}"));
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!((rows[0]["line"].as_u64(), rows[0]["col"].as_u64()), (Some(3), Some(1)), "{rows:?}");
    assert_eq!(rows[0]["code"], "undefined-control-sequence");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The paragraphs `satex query typeset` shows for a fixture, spaces collapsed and joined by a space.
fn typeset_text(name: &str) -> String {
    let path = fixtures().join(name);
    let analysis = run(&path, &std::fs::read_to_string(&path).unwrap());
    let mut rows = Vec::new();
    satex::queries::query::typeset_each(&analysis, &mut |r| rows.push(r));
    let paragraphs = rows.iter().filter(|r| r["kind"] == "paragraph").map(|r| r["detail"].as_str().unwrap_or(""));
    paragraphs
        .map(|p| p.replace('·', "").split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The text `context` puts on the page for a fixture (`pdftotext -raw` of its PDF), `None` where `context` or
/// `pdftotext` is missing. ConTeXt's file database goes to a scratch directory, not the user's.
fn page_text(name: &str) -> Option<String> {
    // One build at a time: the file database and the format are made by the first, and every other reads them.
    static BUILDING: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
    let (context, mtxrun) =
        (satex::project::paths::which("context").ok()?, satex::project::paths::which("mtxrun").ok()?);
    satex::project::paths::which("pdftotext").ok()?;
    let mut generated = BUILDING.lock().unwrap_or_else(|e| e.into_inner());
    let root = crate::support::tmp_root().join("satex-context-text");
    let dir = root.join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(root.join("var")).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(fixtures().join(name), dir.join(name)).unwrap();
    let ctx = |program: PathBuf, args: &[&str]| {
        std::process::Command::new(satex::cli::compile::at_home(Some(program)))
            .args(args)
            .envs(["TEXMFCACHE", "TEXMFVAR"].map(|v| (v, root.join("var"))))
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .current_dir(&dir)
            .output()
            .unwrap()
    };
    if !std::mem::replace(&mut *generated, true) {
        let _ = ctx(mtxrun, &["--generate"]);
    }
    let built = ctx(context, &["--batchmode", name]);
    let pdf = dir.join(name).with_extension("pdf");
    assert!(pdf.is_file(), "{}", String::from_utf8_lossy(&built.stdout));
    let text = ctx(PathBuf::from("pdftotext"), &["-raw", pdf.to_str().unwrap(), "-"]);
    let _ = std::fs::remove_dir_all(&dir);
    Some(String::from_utf8_lossy(&text.stdout).split_whitespace().collect::<Vec<_>>().join(" "))
}

/// ConTeXt's own catcodes (`\ctxcatcodes`, `catc-ctx.mkiv`) rule from the first line: `{…}` groups, and `&`, `_` and
/// `^` are ordinary characters, as the page of `context` shows. Pins: the run started under INITEX's table, where
/// braces were text (`{g}` typeset as `{g}`) and `&` an unread alignment character.
#[test]
fn a_context_document_starts_under_its_own_catcodes() {
    let text = typeset_text("characters.tex");
    assert_eq!(text, "To a & b _ c ^ d g x.");
    if let Some(page) = page_text("characters.tex") {
        assert!(page.ends_with(&text), "context: {page:?}, satex: {text:?}");
    }
}

/// The text in the braces of a layer or an overlay is text: what `context` puts on the page of a fixture stands in the
/// text satex typesets, and the braces of the unread commands around it do not show. Pins: `\setlayer{Layer text}`
/// was typeset with its braces, as INITEX's catcodes read them as characters.
#[test]
fn layer_and_overlay_text_is_typeset_text() {
    for (name, shown) in [("layers.tex", "Layer text"), ("overlays.tex", "Overlay stamp")] {
        let text = typeset_text(name);
        assert!(text.contains(shown) && !text.contains(['{', '}', '\\']), "{name}: {text:?}");
        if let Some(page) = page_text(name) {
            assert!(page.contains(shown), "{name}: {page:?}");
        }
    }
}

/// A name of ConTeXt's unread kernel is unknown, not undefined: the kernel may have defined it, and satex has not
/// looked. `\ifdefined\startbuffer` is true in ConTeXt (`context` sets `Known`), so the text keeps both arms. Pins: the
/// name was undefined, the test false, and the page said `Unknown` with nothing to say it was a guess.
#[test]
fn a_name_of_the_unread_kernel_is_not_undefined() {
    let text = typeset_text("defined.tex");
    assert!(text.contains("Known") && text.contains("Unknown"), "{text:?}");
    if let Some(page) = page_text("defined.tex") {
        assert!(page.contains("Known") && !page.contains("Unknown"), "{page:?}");
    }
}

/// `\startbuffer` stores its body (read under verbatim catcodes by ConTeXt's Lua layer, `buff-ini.lua`) and
/// `\getbuffer` sets it where it is called: `context` sets `Raw 100` after `Before.`, not where the buffer is
/// defined. satex does not run that Lua, so it sets the body where it stands: red until ConTeXt's kernel runs
/// (tests/known-red.txt, owner cx).
#[test]
fn a_buffer_is_set_where_it_is_called_not_where_it_is_defined() {
    let text = typeset_text("buffers.tex");
    let first = |s: &str| text.find(s).unwrap_or_else(|| panic!("{s:?} in {text:?}"));
    assert!(first("Before.") < first("Raw"), "{text:?}");
    if let Some(page) = page_text("buffers.tex") {
        assert!(page.find("Before.") < page.find("Raw"), "{page:?}");
    }
}
