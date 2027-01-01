use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Cache, Config, Load};
use std::path::Path;

const SEEDS: [&[u8]; 3] = [
    b"\\documentclass{article}\n\\begin{document}\nHello {\\bfseries world} and \\textbf{x}.\n\\end{document}\n",
    b"\\documentclass{article}\n\\begin{document}\n\\begin{itemize}\n\\item a {b}\n\\end{itemize}\n\\end{document}\n",
    b"\\documentclass{article}\n\\newcommand\\two[2]{#1-#2}\n\\begin{document}\n\\two{a}{b} c\n\\end{document}\n",
];

const INSERTS: [&[u8]; 5] = [b"\0", b"\xFF", b"\xC3", b"}", b"\\endinput "];

const WRAPPERS: [&[u8]; 2] = [b"\\csname @@input\\endcsname body %", b"\\input{body}%"];

const CUT: usize = 9;

/// Far above what any mutant takes, far below a loop that only `limits.steps` ends.
const STEPS: u64 = 1_200_000;

fn latex(dir: &Path) -> Config {
    let cfg = Config {
        cache: Cache { dir: Some(dir.join("cache")), document: false, ..Default::default() },
        load: Load { classes: true, ..Default::default() },
        ..crate::support::config()
    };
    crate::support::seed_kernel(&cfg);
    cfg
}

fn run(dir: &Path, cfg: &Config, bytes: &[u8]) -> Analysis {
    let main = dir.join("main.tex");
    std::fs::write(&main, bytes).unwrap();
    Machine::analyze(&satex::engine::source::read_text(bytes.to_vec()), Some(&main), cfg)
}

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

fn mutants() -> Vec<(Vec<u8>, bool)> {
    let mut out = Vec::new();
    for seed in SEEDS {
        out.extend((CUT..seed.len()).step_by(CUT).map(|n| (seed[..n].to_vec(), true)));
        let open: &[u8] = b"\\begin{document}\n";
        let body = seed.windows(open.len()).position(|w| w == open).unwrap() + open.len();
        let at = body + 3;
        out.extend(INSERTS.iter().map(|i| ([&seed[..at], *i, &seed[at..]].concat(), true)));
        out.push(([b"\xEF\xBB\xBF".as_slice(), seed].concat(), false));
    }
    out
}

#[test]
fn any_bytes_give_the_same_located_findings_in_the_main_file_and_an_input() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("malformed"));
    let cfg = latex(&dir);
    // else the first document builds it, and counts as slow
    crate::support::warm_suite_kernel();
    let mut wrong = Vec::new();
    for (bytes, errs) in mutants() {
        let analysis = run(&dir, &cfg, &bytes);
        let (alone, steps) = (findings(&analysis), analysis.steps);
        std::fs::write(dir.join("body.tex"), &bytes).unwrap();
        let shown = String::from_utf8_lossy(&bytes).into_owned();
        if alone.is_empty() == errs {
            wrong.push(format!("{} finding: {shown:?} {alone:?}", if errs { "no" } else { "a" }));
        }
        let whole = bytes.ends_with(b"\\end{document}\n");
        for wrapper in WRAPPERS.iter().take(if whole { 2 } else { 1 }) {
            let input = findings(&run(&dir, &cfg, wrapper));
            if alone != input && !shown.contains("\\endinput") {
                let wrapper = String::from_utf8_lossy(wrapper);
                wrong.push(format!("{shown:?}\n  main:  {alone:?}\n  {wrapper}: {input:?}"));
            }
        }
        if steps > STEPS {
            wrong.push(format!("{steps} steps: {shown:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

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

#[test]
fn a_character_a_listing_splits_is_not_blamed_on_the_encoding() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("malformed-listing"));
    let doc = |head: &str, body: &str| {
        format!("\\documentclass{{article}}\n{head}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
    };
    let said = |text: String| {
        let found = satex::linter::lint(&run(&dir, &latex(&dir), text.as_bytes()));
        let of = |r: &satex::queries::query::Record| {
            (r["code"] == "utf8-read-as-bytes").then(|| r["message"].as_str().unwrap_or_default().to_string())
        };
        found.iter().filter_map(of).collect::<Vec<_>>()
    };
    let listing = said(doc(
        "\\usepackage{listings}",
        "Gr\u{f6}\u{df}e\n\\begin{lstlisting}\n# Gr\u{f6}\u{df}e\n\\end{lstlisting}",
    ));
    assert!(listing.len() == 1 && listing[0].contains("what reads this text takes its 2 bytes"), "{listing:?}");
    let encoding = said(doc("\\usepackage[latin1]{inputenc}", "Gr\u{f6}\u{df}e"));
    assert!(encoding.len() == 1 && encoding[0].contains("the input encoding in force reads"), "{encoding:?}");
}

const ERRORS: [&str; 22] = [
    "\\count1=2147483648 x",
    "\\dimen0=16384pt x",
    "a \\undefinedzz{} b",
    "a x^2 b",
    "\\def\\a#1{}\\a{x\n\nz}",
    "\\errmessage{boom}",
    "\\dimen0=1\nx",
    "\\count1=\n\\relax",
    "\\begin{itemize}\\item a\n\\end{enumerate}",
    "\\item x",
    "a & b",
    "a } b",
    "$x\n\ny$",
    "\\newcommand\\bad{}",
    "a \\fi b",
    "a \\endgroup b",
    "\\char300 ",
    "\\penalty x",
    "a # b",
    "\\textbf{a\n\\undefinedzz}",
    "x\n\\bad\ny",
    "a\\hskip 1pt minus\n\\undefinedzz",
];

const IN_DEFINITION: &str = "x\n\\bad\ny";

fn pdflatex_first_error(dir: &Path) -> Option<(String, u64)> {
    let pdflatex = satex::project::paths::which("pdflatex").ok()?;
    std::process::Command::new(pdflatex)
        .args(["-interaction=nonstopmode", "-file-line-error", "main.tex"])
        .current_dir(dir)
        .output()
        .ok()?;
    let log = String::from_utf8_lossy(&std::fs::read(dir.join("main.log")).ok()?).into_owned();
    log.lines().find_map(|l| {
        let (file, rest) = l.strip_prefix("./")?.split_once(".tex:")?;
        Some((file.to_string(), rest.split(':').next()?.parse().ok()?))
    })
}

fn satex_first_error(analysis: &Analysis) -> Option<(String, u64)> {
    let lint = satex::linter::lint(analysis);
    let mut found: Vec<(String, u64)> = (lint.iter())
        .filter(|r| r["severity"] == "error")
        .filter_map(|r| {
            Some((r["file"].as_str()?.rsplit('/').next()?.strip_suffix(".tex")?.to_string(), r["line"].as_u64()?))
        })
        .collect();
    found.sort_by_key(|(file, line)| (file == "main" && *line > 4, *line));
    found.into_iter().next()
}

#[test]
fn an_error_stands_at_its_command_in_the_file_pdflatex_names() {
    if !crate::support::installed() || satex::project::paths::which("pdflatex").is_err() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("malformed-lines"));
    let cfg = latex(&dir);
    let doc = |body: &str| {
        format!(
            "\\documentclass{{article}}\n\\newcommand\\bad{{\\undefinedzz}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
        )
    };
    let mut wrong = Vec::new();
    for body in ERRORS {
        let mut lines = Vec::new();
        for (main, input, first) in [(doc(body), None, 4), (doc("\\input{body}"), Some(format!("{body}\n")), 1)] {
            if let Some(input) = &input {
                std::fs::write(dir.join("body.tex"), input).unwrap();
            }
            std::fs::write(dir.join("main.tex"), &main).unwrap();
            let tex = pdflatex_first_error(&dir);
            let got = satex_first_error(&run(&dir, &cfg, main.as_bytes()));
            let fine = match (&tex, &got) {
                _ if body == IN_DEFINITION => got == Some(("main".into(), 2)),
                (Some((file, line)), Some((at, n))) => file == at && (first..=*line).contains(n),
                _ => false,
            };
            if !fine {
                wrong.push(format!(
                    "{body:?}{}: pdflatex {tex:?}, satex {got:?}",
                    if input.is_some() { " (input)" } else { "" }
                ));
            }
            // a line above the body (the definition's) has no offset in it
            lines.push(got.and_then(|(_, n)| (n + 1).checked_sub(first)));
        }
        if body != IN_DEFINITION && lines[0] != lines[1] {
            wrong.push(format!("{body:?}: body line {:?} as the main file, {:?} as an input", lines[0], lines[1]));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
