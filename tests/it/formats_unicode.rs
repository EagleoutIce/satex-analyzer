//! Documents for the Unicode engines (XeTeX, LuaTeX) and their formats, each run once through the
//! real engine (TeX Live 2026): the table holds what it did, and satex must agree on whether the
//! run ends, on the errors, and on the text it typesets. A row is skipped where its engine is absent.

use std::path::PathBuf;
use std::process::Command;

use satex::analysis::machine::Machine;

/// One document: its fixture, the engine's first error (`None` when it ran clean, recorded from
/// TeX Live 2026), and the lint code satex must raise for it (`None`: none of [`ERRORS`]).
struct Row {
    file: &'static str,
    error: Option<&'static str>,
    code: Option<&'static str>,
}

/// The lint codes that stand for an error the engine would print.
const ERRORS: [&str; 5] =
    ["undefined-control-sequence", "raised-error", "math-still-open", "unresolved-file", "file-ended"];

/// Each row pins a distinct property of the engine or format.
const ROWS: [Row; 5] = [
    // XeTeX primitives: charclass, interchar tokens, `[file]` font syntax, \XeTeXrevision.
    Row { file: "xetex-classes", error: None, code: None },
    // The engine reports the undefined name and still reads to \end.
    Row {
        file: "xetex-undefined",
        error: Some("Undefined control sequence"),
        code: Some("undefined-control-sequence"),
    },
    // \directlua inside a macro argument and \luaescapestring in plain LuaTeX.
    Row { file: "luatex-lua", error: None, code: None },
    // fontspec + unicode-math + luacode on LuaLaTeX.
    Row { file: "lualatex-math", error: None, code: None },
    // polyglossia on XeLaTeX with two languages and a font by file name.
    Row { file: "xelatex-polyglossia", error: None, code: None },
];

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/formats/unicode").join(format!("{name}.tex"))
}

/// The program the fixture's magic comment names.
fn program(source: &str) -> String {
    source.lines().next().and_then(|l| l.rsplit('=').next()).unwrap_or("").trim().to_string()
}

/// The first `! ` error line the real engine prints on `path`; `Err` when the engine is absent or cannot run the
/// file (no format: `I can't find the format file`). Such a run prints no error line either, and once read as the
/// engine's verdict "no error" (CI's container, xetex without `xetex.fmt`).
fn engine_error(program: &str, path: &PathBuf) -> Result<Option<String>, ()> {
    satex::project::paths::which(program).map_err(|_| ())?;
    let dir = crate::support::scratch_dir(
        crate::support::tmp_root().join(format!("formats-unicode-{program}-{}", std::process::id())),
    );
    let out = Command::new(program)
        .args(["-interaction=nonstopmode", "-output-directory"])
        .arg(&dir)
        .arg(path)
        .current_dir(path.parent().unwrap())
        .output()
        .map_err(|_| ())?;
    let said = String::from_utf8_lossy(&out.stdout);
    // the engine read the file when it wrote its log
    if !dir.join(path.with_extension("log").file_name().unwrap()).is_file() {
        eprintln!("{program} did not run {}: {}", path.display(), said.lines().take(3).collect::<Vec<_>>().join(" / "));
        return Err(());
    }
    Ok(said.lines().find_map(|l| l.strip_prefix("! ").map(str::to_string)))
}

/// Runs `file` through the real engine and satex; the engine's first error and the error lint
/// codes satex raised, or `None` without the engine or TeX Live.
fn both(file: &str) -> Option<(Option<String>, Vec<String>, bool)> {
    if !crate::support::installed() {
        return None;
    }
    let path = fixture(file);
    let source = std::fs::read_to_string(&path).unwrap();
    let program = program(&source);
    let truth = match engine_error(&program, &path) {
        Ok(t) => t,
        Err(()) => {
            eprintln!("no {program}; skipping {file}");
            return None;
        }
    };
    let analysis = Machine::analyze(&source, Some(&path), &crate::support::discover(path.parent().unwrap()));
    let mut codes: Vec<String> = satex::linter::lint(&analysis)
        .iter()
        .filter_map(|r| r["code"].as_str().filter(|c| ERRORS.contains(c)).map(str::to_string))
        .collect();
    codes.dedup();
    Some((truth, codes, analysis.coverage().ended()))
}

/// Intuition: the Unicode engines add primitives, Lua and fontspec on top of TeX. satex must not stop
/// early on them, must not invent errors, and must raise the one the engine raises. Pins: the real
/// engine's verdict is the truth for the end reached and for the error set. Typeset text is not
/// compared: the analysis does not expose it.
#[test]
fn unicode_engine_documents_agree_with_the_real_engine() {
    for row in ROWS {
        let Some((truth, codes, ended)) = both(row.file) else { continue };
        assert_eq!(
            truth.as_deref().map(|e| e.trim_end_matches('.')),
            row.error,
            "{}: the recorded engine outcome",
            row.file
        );
        assert!(ended, "{}: satex stopped before the end", row.file);
        assert_eq!(codes, row.code.map(str::to_string).into_iter().collect::<Vec<_>>(), "{}", row.file);
    }
}

/// Intuition: OpTeX is a format of its own (`\fontfam`, `\chap`, `\maketoc` come from `optex.fmt`),
/// so satex must read it or say it cannot. Pins: the engine runs the document clean while satex
/// reports its macros undefined (known red: the OpTeX format is not loaded).
#[test]
fn an_optex_document_agrees_with_the_real_engine() {
    let Some((truth, codes, ended)) = both("optex-doc") else { return };
    assert_eq!(truth, None, "the recorded engine outcome");
    assert!(ended);
    assert!(codes.is_empty(), "satex raised errors the engine does not: {codes:?}");
}
