use std::path::PathBuf;
use std::process::Command;

use satex::analysis::machine::Machine;

struct Row {
    file: &'static str,
    error: Option<&'static str>,
    code: Option<&'static str>,
}

const ERRORS: [&str; 5] =
    ["undefined-control-sequence", "raised-error", "math-still-open", "unresolved-file", "file-ended"];

const ROWS: [Row; 5] = [
    Row { file: "xetex-classes", error: None, code: None },
    Row {
        file: "xetex-undefined",
        error: Some("Undefined control sequence"),
        code: Some("undefined-control-sequence"),
    },
    Row { file: "luatex-lua", error: None, code: None },
    Row { file: "lualatex-math", error: None, code: None },
    Row { file: "xelatex-polyglossia", error: None, code: None },
];

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/formats/unicode").join(format!("{name}.tex"))
}

fn program(source: &str) -> String {
    source.lines().next().and_then(|l| l.rsplit('=').next()).unwrap_or("").trim().to_string()
}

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
    if !dir.join(path.with_extension("log").file_name().unwrap()).is_file() {
        eprintln!("{program} did not run {}: {}", path.display(), said.lines().take(3).collect::<Vec<_>>().join(" / "));
        return Err(());
    }
    Ok(said.lines().find_map(|l| l.strip_prefix("! ").map(str::to_string)))
}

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

#[test]
fn an_optex_document_agrees_with_the_real_engine() {
    let Some((truth, codes, ended)) = both("optex-doc") else { return };
    assert_eq!(truth, None, "the recorded engine outcome");
    assert!(ended);
    assert!(codes.is_empty(), "satex raised errors the engine does not: {codes:?}");
}
