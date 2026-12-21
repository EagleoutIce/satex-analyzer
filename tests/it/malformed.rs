//! Malformed input: any bytes give a located answer, and the same answer
//! wherever they stand. A document's bytes are read by one reader, whether
//! they come as the main file, an `\input` file or stdin, so a NUL, a stray
//! byte, a byte order mark or a cut-off file is reported the same in each.

use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Cache, Config, Load};
use std::path::Path;
use std::time::{Duration, Instant};

/// Documents the mutations start from: a group, an argument, an environment, text.
const SEEDS: [&[u8]; 3] = [
    b"\\documentclass{article}\n\\begin{document}\nHello {\\bfseries world} and \\textbf{x}.\n\\end{document}\n",
    b"\\documentclass{article}\n\\begin{document}\n\\begin{itemize}\n\\item a {b}\n\\end{itemize}\n\\end{document}\n",
    b"\\documentclass{article}\n\\newcommand\\two[2]{#1-#2}\n\\begin{document}\n\\two{a}{b} c\n\\end{document}\n",
];

/// Bytes put into a line of the body: each is an error pdflatex reports.
const INSERTS: [&[u8]; 5] = [b"\0", b"\xFF", b"\xC3", b"}", b"\\endinput "];

/// What main.tex holds to read the body from body.tex: the primitive, as TeX reads it with nothing
/// after it, and LaTeX's `\input`, whose file hooks run after the body and so end a cut-off body
/// another way: only a whole body goes through it.
const WRAPPERS: [&[u8]; 2] = [b"\\csname @@input\\endcsname body %", b"\\input{body}%"];

/// Cut every seed after every `CUT`-th byte.
const CUT: usize = 9;

/// Far above what a run of a seed takes, far below a hang.
const SLOW: Duration = Duration::from_secs(20);

/// The kernel interpreted once, shared by every run here.
fn latex(dir: &Path) -> Config {
    let cfg = Config {
        cache: Cache { dir: Some(dir.join("cache")), document: false, ..Default::default() },
        load: Load { classes: true, ..Default::default() },
        ..crate::support::config()
    };
    crate::support::seed_kernel(&cfg);
    cfg
}

/// The run of `bytes` written as `main.tex`, read the way `satex lint -f main.tex` reads it.
fn run(dir: &Path, cfg: &Config, bytes: &[u8]) -> Analysis {
    let main = dir.join("main.tex");
    std::fs::write(&main, bytes).unwrap();
    Machine::analyze(&satex::engine::source::read_text(bytes.to_vec()), Some(&main), cfg)
}

/// Each error and warning `satex lint` prints, as `code message @ line:col`. The file is named only
/// when it is no document file, and TeX's end of job has no place: the input runs out in main.tex.
fn findings(analysis: &Analysis) -> Vec<String> {
    let mut out: Vec<String> = (satex::linter::lint(analysis).iter())
        .filter(|r| r["severity"] == "error" || r["severity"] == "warning")
        .map(|r| {
            let file = r["file"].as_str().unwrap_or_default();
            let place = match file.ends_with("main.tex") || file.ends_with("body.tex") {
                _ if r["code"] == "missing-end" => String::new(),
                true => format!("{}:{}", r["line"], r["col"]),
                false => file.rsplit('/').next().unwrap_or(file).to_string(),
            };
            let message = r["message"].as_str().unwrap_or_default().replace("body.tex", "main.tex");
            format!("{} {message} @ {place}", r["code"].as_str().unwrap_or_default())
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The mutants and whether pdflatex errs on them: each seed cut short every [`CUT`] bytes, each
/// insert in the middle of its body, and the seed after a byte order mark, which is no text.
fn mutants() -> Vec<(Vec<u8>, bool)> {
    let mut out = Vec::new();
    for seed in SEEDS {
        out.extend((CUT..seed.len()).step_by(CUT).map(|n| (seed[..n].to_vec(), true)));
        let body = seed.windows(17).position(|w| w == b"\\begin{document}\n").unwrap() + 17;
        let at = body + 3;
        out.extend(INSERTS.iter().map(|i| ([&seed[..at], *i, &seed[at..]].concat(), true)));
        out.push(([b"\xEF\xBB\xBF".as_slice(), seed].concat(), false));
    }
    out
}

/// Intuition: TeX reads every file the same, so a body that errs as the main file errs the same,
/// at the same line and column, when the main file only `\input`s it, and errs at all. Bugs pinned:
/// a NUL in the main file stopped the run with "not a text file" while an `\input` file with it went
/// on, and the NUL of an `\input` file was reported at the `\input` line.
#[test]
fn any_bytes_give_the_same_located_findings_in_the_main_file_and_an_input() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("malformed"));
    let cfg = latex(&dir);
    let mut wrong = Vec::new();
    for (bytes, errs) in mutants() {
        let start = Instant::now();
        let alone = findings(&run(&dir, &cfg, &bytes));
        std::fs::write(dir.join("body.tex"), &bytes).unwrap();
        let shown = String::from_utf8_lossy(&bytes).into_owned();
        if alone.is_empty() == errs {
            wrong.push(format!("{} finding: {shown:?} {alone:?}", if errs { "no" } else { "a" }));
        }
        let whole = bytes.ends_with(b"\\end{document}\n");
        for wrapper in WRAPPERS.iter().take(if whole { 2 } else { 1 }) {
            let input = findings(&run(&dir, &cfg, wrapper));
            // `\endinput` ends body.tex only, and main.tex goes on
            if alone != input && !shown.contains("\\endinput") {
                let wrapper = String::from_utf8_lossy(wrapper);
                wrong.push(format!("{shown:?}\n  main:  {alone:?}\n  {wrapper}: {input:?}"));
            }
        }
        if start.elapsed() > SLOW {
            wrong.push(format!("slow ({:?}): {shown:?}", start.elapsed()));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Intuition: TeX names the line it was reading when a byte in it errs, so an error a malformed
/// byte in an `\input` fragment causes stands in that fragment, never at the `\input` that read it.
/// Bug pinned: a NUL in a chapter was reported at the main file's `\input{chapter}` line.
#[test]
fn a_malformed_byte_in_an_input_fragment_is_reported_there() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("malformed-fragment"));
    let cfg = latex(&dir);
    let main = b"\\documentclass{article}\n\\begin{document}\nx\n\\input{body}\n\\end{document}\n";
    let mut wrong = Vec::new();
    for insert in INSERTS.iter().filter(|i| !i.starts_with(b"\\")) {
        std::fs::write(dir.join("body.tex"), [b"in ".as_slice(), insert, b" nul \\textbf{z}\n"].concat()).unwrap();
        let found = findings(&run(&dir, &cfg, main));
        if found.is_empty() || found.iter().any(|f| f.ends_with("@ 4:1")) {
            wrong.push(format!("{:?}: {found:?}", String::from_utf8_lossy(insert)));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Intuition: stdin is one more way to hand satex a document's bytes, so a Latin-1 byte piped in
/// is the same invalid UTF-8 byte LaTeX reports for the file. Bug pinned: stdin was read as UTF-8
/// text, and the run stopped with "stream did not contain valid UTF-8".
#[test]
fn a_latin1_byte_on_stdin_is_reported_as_for_the_file() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("malformed-stdin"));
    let bytes = b"\\documentclass{article}\n\\begin{document}\nM\xFCnchen\n\\end{document}\n";
    std::fs::write(dir.join("doc.tex"), bytes).unwrap();
    let lint = |args: &[&str], stdin: &[u8]| {
        use std::io::Write;
        let mut child = crate::support::satex()
            .args(["lint", "--format", "compact"])
            .args(args)
            .current_dir(&dir)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin).unwrap();
        let out = child.wait_with_output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let errors: Vec<String> = text.lines().filter_map(|l| l.split_once(": ")).map(|(_, f)| f.to_string()).collect();
        (errors, String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let (file, _) = lint(&["-f", "doc.tex"], b"");
    let (piped, stderr) = lint(&["-f", "-"], bytes);
    assert!(file.iter().any(|f| f.contains("Invalid UTF-8 byte \"FC")), "{file:?}");
    assert_eq!(file, piped, "{stderr}");
}

/// Intuition: a byte order mark is no text, so the caret under a finding on line 1 stands under
/// the same character with and without one. Bug pinned: the snippet kept U+FEFF and the caret
/// stood one character left of `\undefinedmacro`.
#[test]
fn a_byte_order_mark_moves_no_caret() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("malformed-bom"));
    let text = b"\\undefinedmacro\n\\documentclass{article}\n\\begin{document}\nx\n\\end{document}\n";
    std::fs::write(dir.join("bom.tex"), [b"\xEF\xBB\xBF".as_slice(), text].concat()).unwrap();
    std::fs::write(dir.join("plain.tex"), text).unwrap();
    let shown = |name: &str| {
        let out = crate::support::satex()
            .args(["lint", "--color", "never", "-f", name])
            .current_dir(&dir)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).replace("bom.tex", "plain.tex")
    };
    assert_eq!(shown("bom.tex"), shown("plain.tex"));
}

/// Intuition: pdflatex sets UTF-8 text under an 8-bit input encoding without a word (`München`
/// comes out `MÃ¼nchen`), so satex says so from what the run set: each byte of the sequence set a
/// character of its own. The same bytes under `utf8`, and Latin-1 bytes under `latin1`, set one
/// character each and are quiet. Bug pinned: UTF-8 under `[latin1]inputenc` gave no finding.
#[test]
fn utf8_under_an_eight_bit_input_encoding_is_reported() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("malformed-mojibake"));
    let cfg = latex(&dir);
    let doc = |encoding: &str, word: &[u8]| {
        let head = format!("\\documentclass{{article}}\n\\usepackage[{encoding}]{{inputenc}}\n\\begin{{document}}\n");
        [head.as_bytes(), word, b"\n\\end{document}\n"].concat()
    };
    let read_as_bytes = |bytes: &[u8]| {
        let found = satex::linter::lint(&run(&dir, &cfg, bytes));
        found
            .iter()
            .filter(|r| r["code"] == "utf8-read-as-bytes")
            .map(|r| (r["line"].clone(), r["col"].clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(read_as_bytes(&doc("latin1", "Gr\u{fc}\u{df}e aus M\u{fc}nchen".as_bytes())), [(4.into(), 3.into())]);
    assert_eq!(read_as_bytes(&doc("utf8", "M\u{fc}nchen".as_bytes())), []);
    assert_eq!(read_as_bytes(&doc("latin1", b"M\xFCnchen")), []);
}
