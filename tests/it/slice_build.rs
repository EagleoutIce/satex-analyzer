//! A backward slice is itself a working file of the same kind.
//!
//! Every case is a whole file (plain TeX, e-TeX, a LaTeX document, a package,
//! a class) with a probe line that prints what the criterion computes. The
//! slice around the probe is rebuilt, run through the engine that runs the
//! original, and must compile and print the same probe. A slice that drops
//! something the probe depends on prints something else or does not compile.
//!
//! A probe is `\message{SATEX<label|…|SATEX}` (or `\typeout`), found in the log however the engine wraps it.

use std::path::{Path, PathBuf};
use std::process::Command;

use satex::analysis::machine::Machine;
use satex::project::config::Config;
use satex::queries::query::{self, At, Direction};

/// Where the installed engines live; `None` skips the case.
fn engine(name: &str) -> Option<PathBuf> {
    let which = Command::new("kpsewhich").arg("--var-value=SELFAUTOLOC").output().ok()?;
    let directory = PathBuf::from(String::from_utf8(which.stdout).ok()?.trim());
    let binary = directory.join(name);
    binary.is_file().then_some(binary)
}

fn scratch(name: &str) -> PathBuf {
    let directory = crate::support::tmp_root().join("satex-slice-build").join(name);
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("a scratch directory");
    directory
}

/// What a run left behind: whether it stopped cleanly, its probes, and the PDF text if any.
struct Run {
    ok: bool,
    log: String,
    probes: Vec<(String, String)>,
    text: Option<String>,
}

const OPEN: &str = "SATEX<";
const CLOSE: &str = "|SATEX";

fn probes(log: &str) -> Vec<(String, String)> {
    let flat = log.replace('\n', "");
    let mut out = Vec::new();
    let mut rest = flat.as_str();
    while let Some(start) = rest.find(OPEN) {
        rest = &rest[start + OPEN.len()..];
        let Some(bar) = rest.find('|') else { break };
        let Some(end) = rest.find(CLOSE) else { break };
        if end < bar {
            break;
        }
        out.push((rest[..bar].to_string(), rest[bar + 1..end].to_string()));
        rest = &rest[end + CLOSE.len()..];
    }
    out
}

/// Run `binary` on `file` in `directory` as often as cross-references need.
fn compile(binary: &Path, directory: &Path, file: &str, passes: usize) -> Run {
    let stem = Path::new(file).file_stem().unwrap().to_string_lossy().to_string();
    let mut ok = true;
    for _ in 0..passes {
        let status = Command::new(binary)
            .current_dir(directory)
            .env("max_print_line", "100000")
            .args(["-interaction=nonstopmode", "-halt-on-error"])
            .arg(file)
            .output()
            .expect("running the engine");
        ok &= status.status.success();
        if !ok {
            break;
        }
    }
    let log = std::fs::read_to_string(directory.join(format!("{stem}.log"))).unwrap_or_default();
    let pdf = directory.join(format!("{stem}.pdf"));
    let text = (pdf.is_file() && satex::project::paths::which("pdftotext").is_ok())
        .then(|| {
            let out = Command::new("pdftotext").arg(&pdf).arg("-").output().ok()?;
            Some(String::from_utf8_lossy(&out.stdout).to_string())
        })
        .flatten();
    Run { ok, probes: probes(&log), log, text }
}

/// One file of the corpus and the criterion to slice it on.
struct Case {
    name: &'static str,
    engine: &'static str,
    /// The file the slice is taken from: `main.tex`, `mine.sty`, `mine.cls`.
    file: &'static str,
    source: &'static str,
    /// The document that runs the file, when it is a package or class; else the file itself.
    driver: Option<&'static str>,
    /// Names sliced on, besides the position.
    names: &'static [&'static str],
    /// The line the criterion is at, in `file`.
    line: u32,
    /// The probe whose output the slice has to keep.
    probe: &'static str,
    /// A line of the PDF's text that has to come out the same.
    text: Option<&'static str>,
    passes: usize,
    /// Files the document reads besides itself, beside it in both runs.
    files: &'static [(&'static str, &'static str)],
}

impl Case {
    const fn new(name: &'static str, engine: &'static str, source: &'static str, line: u32) -> Case {
        Case {
            name,
            engine,
            file: "main.tex",
            source,
            driver: None,
            names: &[],
            line,
            probe: "a",
            text: None,
            passes: 1,
            files: &[],
        }
    }
}

fn config(directory: &Path) -> Config {
    crate::support::discover(directory)
}

/// The reconstruction for `case`, or why there is none.
fn sliced(case: &Case, directory: &Path) -> String {
    let path = directory.join(case.file);
    std::fs::write(&path, case.source).unwrap();
    let cfg = config(directory);
    let analysis = Machine::analyze(case.source, Some(&path), &cfg);
    let names: Vec<String> = case.names.iter().map(|n| (*n).to_string()).collect();
    let at = At::here(case.line, 1);
    let records = query::slice(&analysis, &names, Some(&at), Direction::Backward);
    query::reconstruct(&analysis, &records, case.source)
}

fn value<'a>(run: &'a Run, probe: &str) -> Option<&'a str> {
    run.probes.iter().find(|(label, _)| label == probe).map(|(_, v)| v.as_str())
}

fn line_with<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    text.lines().find(|line| line.trim_start().starts_with(start))
}

/// The end of a log, where the engine says why it stopped.
fn tail(log: &str) -> String {
    let lines: Vec<&str> = log.lines().collect();
    lines[lines.len().saturating_sub(20)..].join("\n")
}

/// Runs `case` and its slice: the failure message, if the slice does not behave like the original.
fn check(case: &Case) -> Option<String> {
    let binary = engine(case.engine)?;
    let root = scratch(case.name);
    let original = root.join("original");
    let slice = root.join("slice");
    std::fs::create_dir_all(&original).unwrap();
    std::fs::create_dir_all(&slice).unwrap();
    for (name, text) in case.files {
        std::fs::write(original.join(name), text).unwrap();
    }
    let text = sliced(case, &original);
    // A LaTeX document's slice is standalone: it compiles in an empty directory.
    if !text.contains("\\documentclass") {
        for (name, text) in case.files {
            std::fs::write(slice.join(name), text).unwrap();
        }
    }
    std::fs::write(slice.join(case.file), &text).unwrap();
    let run_file = match case.driver {
        Some(driver) => {
            std::fs::write(original.join("driver.tex"), driver).unwrap();
            std::fs::write(slice.join("driver.tex"), driver).unwrap();
            "driver.tex"
        }
        None => case.file,
    };
    let before = compile(&binary, &original, run_file, case.passes);
    assert!(before.ok, "{}: the original does not compile:\n{}", case.name, tail(&before.log));
    let wanted = value(&before, case.probe).map(str::to_string);
    assert!(
        wanted.is_some() || case.text.is_some() || case.probe.is_empty(),
        "{}: the original prints no probe {}",
        case.name,
        case.probe
    );
    let after = compile(&binary, &slice, run_file, case.passes);
    if !after.ok {
        return Some(format!(
            "{}: the slice does not compile with {}:\n--- slice\n{text}--- log\n{}",
            case.name,
            case.engine,
            tail(&after.log)
        ));
    }
    let got = value(&after, case.probe);
    if wanted.is_some() && got != wanted.as_deref() {
        return Some(format!("{}: the probe prints {got:?} instead of {wanted:?}\n--- slice\n{text}", case.name));
    }
    if let Some(start) = case.text {
        let want = before.text.as_deref().and_then(|t| line_with(t, start)).map(str::to_string);
        let got = after.text.as_deref().and_then(|t| line_with(t, start)).map(str::to_string);
        if want.is_some() && want != got {
            return Some(format!("{}: the PDF says {got:?} instead of {want:?}\n--- slice\n{text}", case.name));
        }
    }
    let _ = std::fs::remove_dir_all(&root);
    None
}

fn run_all(cases: &[Case]) {
    if satex::project::paths::which("kpsewhich").is_err() {
        return;
    }
    // Kernels before 2020-02 (TeX Live 2019) preload no expl3.
    let expl = crate::support::kernel_has("\\ExplSyntaxOn");
    let failures: Vec<String> =
        cases.iter().filter(|c| expl || !c.source.contains("\\ExplSyntaxOn")).filter_map(check).collect();
    assert!(
        failures.is_empty(),
        "{} of {} slices misbehave:\n\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n\n")
    );
}

// --- plain TeX and its extensions ----------------------------------------

const PLAIN_CATCODES: &str = r"\catcode`\@=11
\def\p@int{P}
\def\shown{\p@int}
\catcode`\@=12
\def\unused{U}
\newcount\mycount
\mycount=7
\advance\mycount by 3
\message{SATEX<a|\shown:\the\mycount|SATEX}
\bye
";

const PLAIN_ACTIVE: &str = r"\catcode`\~=13
\def~{tilde}
{\catcode`\!=13 \gdef!{bang}}
\def\other{O}
\message{SATEX<a|~|SATEX}
\catcode`\!=13
\message{SATEX<b|!|SATEX}
\bye
";

const PLAIN_GROUPS: &str = r"\def\x{outer}
{\def\x{inner}}
\def\setres{\gdef\res{R}}
{\aftergroup\setres}
\begingroup \def\y{local}\global\let\z\y \endgroup
\message{SATEX<a|\x:\res:\z|SATEX}
\bye
";

const PLAIN_CONDITIONALS: &str = r"\newif\ifdraft
\drafttrue
\ifdraft \def\mode{draft}\else \def\mode{final}\fi
\def\other{O}
\ifx\other\undefined \def\seen{no}\else \def\seen{yes}\fi
\message{SATEX<a|\mode:\seen|SATEX}
\bye
";

const PLAIN_EXPAND: &str = r"\def\a{A}
\edef\b{\a\a}
\expandafter\def\csname built\endcsname{C}
\def\c{\csname built\endcsname}
\let\d\b
\def\a{changed}
\message{SATEX<a|\b:\c:\d|SATEX}
\bye
";

const ETEX: &str = r"\def\n{5}
\edef\m{\the\numexpr\n*3\relax}
\protected\def\p{P}
\def\q{\detokenize{\p}}
\unless\ifdefined\undefinedthing \def\r{fresh}\fi
\message{SATEX<a|\m:\q:\r|SATEX}
\end
";

const PDFTEX: &str = r"\pdfoutput=1
\def\s{abc}
\edef\cmp{\pdfstrcmp{\s}{abd}}
\edef\hash{\pdfmdfivesum{\s}}
\message{SATEX<a|\cmp:\hash|SATEX}
\end
";

const PLAIN_BEGINGROUP: &str = r"\def\unused{U}
\begingroup
\catcode`\~=12
\gdef\tl{~}
\endgroup
\def~{T}
\message{SATEX<a|\tl~|SATEX}
\bye
";

// `\lastpenalty` is 0 at the start of the page, so the engine takes the
// `\else` arm, while satex, which does not model the page, keeps both arms.
const PLAIN_UNDECIDED: &str = r"\def\unused{U}
\ifnum\lastpenalty>0
  \def\when{late}
\else
  \def\when{early}
\fi
\def\other{O}
\message{SATEX<a|\when|SATEX}
\bye
";

const PLAIN_PARAMETERS: &str = r"\tolerance=500
\def\unused{U}
\advance\tolerance by 20
\hsize=100pt
\message{SATEX<a|\the\tolerance|SATEX}
\bye
";

const PLAIN_LOOP: &str = r"\newcount\n
\def\acc{}
\loop
  \edef\acc{\acc x}
  \advance\n by 1
\ifnum\n<3 \repeat
\def\unused{U}
\message{SATEX<a|\acc|SATEX}
\bye
";

#[test]
fn plain_slices_run_like_the_original() {
    run_all(&[
        Case::new("plain-catcodes", "tex", PLAIN_CATCODES, 9),
        Case { probe: "a", ..Case::new("plain-active-a", "tex", PLAIN_ACTIVE, 5) },
        Case { probe: "b", ..Case::new("plain-active-b", "tex", PLAIN_ACTIVE, 7) },
        Case::new("plain-groups", "tex", PLAIN_GROUPS, 6),
        Case::new("plain-conditionals", "tex", PLAIN_CONDITIONALS, 6),
        Case::new("plain-expand", "tex", PLAIN_EXPAND, 7),
        Case::new("etex", "etex", ETEX, 6),
        Case::new("pdftex", "pdftex", PDFTEX, 5),
        Case::new("plain-begingroup", "tex", PLAIN_BEGINGROUP, 7),
        Case::new("plain-undecided", "tex", PLAIN_UNDECIDED, 8),
        Case::new("plain-loop", "tex", PLAIN_LOOP, 8),
        Case::new("plain-parameters", "tex", PLAIN_PARAMETERS, 5),
    ]);
}

// --- LaTeX documents -----------------------------------------------------

const LATEX_MACROS: &str = r"\documentclass{article}
\usepackage{amsmath}
\makeatletter
\def\my@helper{hidden}
\newcommand{\shown}[1][x]{\my@helper-#1}
\makeatother
\newcommand{\unrelated}{U}
\newenvironment{framedtext}[1]{\def\inside{#1}}{}
\begin{document}
Some text \unrelated.
\begin{framedtext}{in}\typeout{SATEX<b|\inside|SATEX}\end{framedtext}
\typeout{SATEX<a|\shown[y]|SATEX}
\end{document}
";

const LATEX_COUNTERS: &str = r"\documentclass{article}
\newcounter{foo}
\newcounter{bar}[foo]
\setcounter{foo}{3}
\newcounter{other}
\begin{document}
\stepcounter{foo}
\addtocounter{bar}{4}
\stepcounter{other}
\typeout{SATEX<a|\thefoo:\thebar:\the\value{foo}|SATEX}
\end{document}
";

const LATEX_REFS: &str = r"\documentclass{article}
\begin{document}
\section{One}
Text.
\section{Two}\label{sec:two}
\subsection{Deep}\label{sec:deep}
\section{Three}
See \ref{sec:two} and \ref{sec:deep} on \pageref{sec:two}.
\end{document}
";

const LATEX_CONDITIONALS: &str = r"\documentclass{article}
\newif\iffinal
\finaltrue
\iffinal
  \newcommand{\state}{final}
\else
  \newcommand{\state}{draft}
\fi
\begin{document}
\typeout{SATEX<a|\state|SATEX}
\end{document}
";

const EXPL3: &str = r"\documentclass{article}
\ExplSyntaxOn
\tl_new:N \l_my_tl
\tl_set:Nn \l_my_tl { expl }
\cs_new:Npn \my_show: { \tl_use:N \l_my_tl - \int_eval:n { 2 * 3 } }
\NewDocumentCommand \showit { } { \my_show: }
\ExplSyntaxOff
\newcommand{\unrelated}{U}
\begin{document}
\typeout{SATEX<a|\showit|SATEX}
\end{document}
";

const TIKZ: &str = r"\documentclass{article}
\usepackage{tikz}
\tikzset{my/.style={red}}
\pgfmathsetmacro{\radius}{2*3}
\newcommand{\unrelated}{U}
\begin{document}
\begin{tikzpicture}\draw[my] (0,0) circle (\radius);\end{tikzpicture}
\typeout{SATEX<a|\radius|SATEX}
\end{document}
";

const LATEX_INPUT: &str = r"\documentclass{article}
\input{part}
\usepackage{mypkg}
\newcommand{\unrelated}{U}
\begin{document}
\typeout{SATEX<a|\frompart:\frompkg|SATEX}
\end{document}
";

const PART: &str = r"\makeatletter
\def\part@helper{inner}
\newcommand{\frompart}{\part@helper}
\makeatother
\newcommand{\alsounrelated}{V}
";

const MYPKG: &str = r"\ProvidesPackage{mypkg}
\newcommand{\frompkg}{pkg}
";

const LATEX_BODY_EXPL: &str = r"\documentclass{article}
\newcommand{\unrelated}{U}
\begin{document}
\ExplSyntaxOn
\tl_const:Nn \c_my_tl { body }
\ExplSyntaxOff
Text \unrelated.
\ExplSyntaxOn
\typeout{SATEX<a|\c_my_tl|SATEX}
\ExplSyntaxOff
\end{document}
";

const LATEX_UNDECIDED: &str = r"\documentclass{article}
\IfFileExists{nowhere-at-all.tex}{%
  \newcommand{\found}{yes}%
}{%
  \newcommand{\found}{no}%
}
\newcommand{\unrelated}{U}
\begin{document}
\typeout{SATEX<a|\found|SATEX}
\end{document}
";

#[test]
fn document_slices_run_like_the_original() {
    run_all(&[
        Case::new("latex-macros", "pdflatex", LATEX_MACROS, 12),
        Case { probe: "b", ..Case::new("latex-environment", "pdflatex", LATEX_MACROS, 11) },
        Case {
            names: &["framedtext"],
            probe: "b",
            ..Case::new("latex-environment-name", "pdflatex", LATEX_MACROS, 11)
        },
        Case::new("latex-counters", "pdflatex", LATEX_COUNTERS, 10),
        Case { text: Some("See"), passes: 2, ..Case::new("latex-refs", "pdflatex", LATEX_REFS, 8) },
        Case::new("latex-conditionals", "pdflatex", LATEX_CONDITIONALS, 10),
        Case::new("expl3", "pdflatex", EXPL3, 10),
        Case::new("tikz", "pdflatex", TIKZ, 8),
        Case::new("lualatex", "lualatex", LATEX_MACROS, 12),
        Case {
            files: &[("part.tex", PART), ("mypkg.sty", MYPKG)],
            ..Case::new("latex-input", "pdflatex", LATEX_INPUT, 6)
        },
        Case::new("latex-body-expl", "pdflatex", LATEX_BODY_EXPL, 9),
        Case::new("latex-undecided", "pdflatex", LATEX_UNDECIDED, 9),
        Case { names: &["\\shown"], probe: "", ..Case::new("latex-name-only", "pdflatex", LATEX_MACROS, 0) },
    ]);
}

// --- packages and classes ------------------------------------------------

const PACKAGE: &str = r"\NeedsTeXFormat{LaTeX2e}
\ProvidesPackage{mine}[2026/01/01 v1.0 test]
\RequirePackage{xcolor}
\newif\ifmine@loud
\DeclareOption{loud}{\mine@loudtrue}
\ProcessOptions\relax
\def\mine@word{word}
\newcommand{\unrelated}{U}
\ifmine@loud
  \newcommand{\mineshout}{\MakeUppercase{\mine@word}}
\else
  \newcommand{\mineshout}{\mine@word}
\fi
\endinput
";

const PACKAGE_DRIVER: &str = r"\documentclass{article}
\usepackage[loud]{mine}
\begin{document}
\typeout{SATEX<a|\meaning\mineshout|SATEX}
\end{document}
";

const CLASS: &str = r"\NeedsTeXFormat{LaTeX2e}
\ProvidesClass{mine}[2026/01/01 v1.0 test]
\LoadClass{article}
\newcommand{\unrelated}{U}
\newcommand*{\@venue}{nowhere}
\newcommand*{\venue}[1]{\renewcommand*{\@venue}{#1}}
\newcommand*{\showvenue}{\@venue}
";

const CLASS_DRIVER: &str = r"\documentclass{mine}
\venue{Here}
\begin{document}
\typeout{SATEX<a|\showvenue|SATEX}
\end{document}
";

#[test]
fn package_and_class_slices_load_like_the_original() {
    run_all(&[
        Case {
            file: "mine.sty",
            driver: Some(PACKAGE_DRIVER),
            names: &["\\mineshout"],
            line: 0,
            ..Case::new("package", "pdflatex", PACKAGE, 0)
        },
        Case {
            file: "mine.cls",
            driver: Some(CLASS_DRIVER),
            names: &["\\showvenue", "\\venue"],
            line: 0,
            ..Case::new("class", "pdflatex", CLASS, 0)
        },
    ]);
}

fn line_of(source: &str, needle: &str) -> u32 {
    source.lines().position(|l| l.contains(needle)).expect("the needle") as u32 + 1
}

// --- standalone -----------------------------------------------------------

/// A one-page PDF `width` by `height` bp, its cross-reference table counted.
fn tiny_pdf(width: u32, height: u32) -> String {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}] >>"),
    ];
    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.push_str(&format!("{} 0 obj\n{object}\nendobj\n", i + 1));
    }
    let xref = pdf.len();
    pdf.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1));
    for offset in offsets {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1));
    pdf
}

/// A graphic the slice does not ship: its stand-in takes the same room.
const LATEX_GRAPHIC: &str = r"\documentclass{article}
\usepackage{graphicx}
\begin{document}
\sbox0{\includegraphics[width=3cm]{pic}}
\typeout{SATEX<a|\the\wd0 x \the\ht0|SATEX}
\end{document}
";

#[test]
fn a_standalone_slice_compiles_in_an_empty_directory() {
    let pic: &'static str = Box::leak(tiny_pdf(200, 50).into_boxed_str());
    let files: &'static [(&str, &str)] = Box::leak(Box::new([("pic.pdf", pic)]));
    let graphic =
        Case { files, ..Case::new("standalone-graphic", "pdflatex", LATEX_GRAPHIC, line_of(LATEX_GRAPHIC, OPEN)) };
    let directory = scratch("standalone-graphic-text");
    std::fs::write(directory.join("pic.pdf"), pic).unwrap();
    let text = sliced(&graphic, &directory);
    assert!(text.contains("example-image"), "the graphic stays:\n{text}");
    let input = Case {
        files: &[("part.tex", PART), ("mypkg.sty", MYPKG)],
        ..Case::new("standalone-input", "pdflatex", LATEX_INPUT, line_of(LATEX_INPUT, OPEN))
    };
    run_all(&[graphic, input]);
}

/// Intuition: a graphic is what the run placed, under any command, and its stand-in goes where the call spells
/// the file. Bug pinned: the text was searched for `\includegraphics{`, so a command of the document kept its
/// file, which an empty directory does not hold.
#[test]
fn a_standalone_slice_swaps_a_graphic_under_any_command() {
    if !crate::support::installed() {
        return;
    }
    const OWN: &str = "\\documentclass{article}\n\\usepackage{graphicx}\n\\newcommand\\fig[1]{\\includegraphics[width=3cm]{#1}}\n\\begin{document}\n\\sbox0{\\fig{pic}}\n\\typeout{SATEX<a|\\the\\wd0|SATEX}\n\\end{document}\n";
    let directory = scratch("standalone-own-graphic");
    std::fs::write(directory.join("pic.pdf"), tiny_pdf(200, 50)).unwrap();
    let text = sliced(&Case::new("standalone-own-graphic", "pdflatex", OWN, line_of(OWN, OPEN)), &directory);
    assert!(text.contains("\\fig{example-image}") && !text.contains("{pic}"), "{text}");
}

/// `slice --out` on nothing fails and says why, which the playground's Slice shows.
#[test]
fn an_empty_slice_with_out_fails_with_its_reason() {
    let directory = scratch("empty-out");
    std::fs::write(directory.join("doc.tex"), "\\relax\n% a note\n").unwrap();
    let output = crate::support::satex()
        // a comment: nothing the run reached. (A line past the end, which this asked before, is an error of
        // its own since every `--at` checks its place: cli_rules::a_place_past_the_end_names_nothing.)
        .args([
            "slice",
            "--at",
            "2:1",
            "--out",
            "slice",
            "-f",
            "doc.tex",
            "--set",
            "engine=tex",
            "--set",
            "kernel=plain",
        ])
        .current_dir(&directory)
        .output()
        .expect("satex runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "an empty slice succeeded: {stderr}");
    assert!(stderr.contains("names nothing the run reached"), "no reason given: {stderr}");
    assert!(!directory.join("slice").exists(), "an empty slice wrote a directory");
}

/// A token stored on its line and run later (a key's value, run by the environment
/// that reads the key) slices from where it runs. The playground's Slice gave an empty slice before.
#[test]
fn a_stored_token_slices_from_where_it_runs() {
    let directory = scratch("stored-token");
    let source = "\\documentclass{article}\n\\usepackage{listings}\n\\lstset{basicstyle=\\ttfamily\\small}\n\
                  \\begin{document}\n\\begin{lstlisting}\nx\n\\end{lstlisting}\n\\end{document}\n";
    std::fs::write(directory.join("doc.tex"), source).unwrap();
    let col = source.lines().nth(2).and_then(|l| l.find("\\small")).expect("the stored token") + 1;
    let output = crate::support::satex()
        .args(["slice", "--at", &format!("3:{col}"), "--out", "slice", "-f", "doc.tex"])
        .current_dir(&directory)
        .output()
        .expect("satex runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "no slice: {stderr}");
    let sliced = std::fs::read_to_string(directory.join("slice/doc.tex")).expect("the sliced file");
    assert!(sliced.contains("\\lstset") && sliced.contains("lstlisting"), "the slice misses its run:\n{sliced}");
}

/// A plain text line holds no construct: Slice keeps the line, read after the
/// construct before it, not an empty slice.
#[test]
fn a_plain_text_line_slices_to_itself() {
    let directory = scratch("plain-line");
    let source = "\\documentclass{article}\n\\begin{document}\n\\textbf{bold and\nplain words here}\n\\end{document}\n";
    std::fs::write(directory.join("doc.tex"), source).unwrap();
    let output = crate::support::satex()
        .args(["slice", "--at", "4:7", "--out", "slice", "-f", "doc.tex"])
        .current_dir(&directory)
        .output()
        .expect("satex runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "no slice: {stderr}");
    let sliced = std::fs::read_to_string(directory.join("slice/doc.tex")).expect("the sliced file");
    assert!(
        sliced.contains("plain words here") && sliced.contains("\\textbf{bold"),
        "the line or its reader is missing:\n{sliced}"
    );
}

/// A line of a macro body runs only at the calls, so Slice on it slices the
/// definition. The magic comment that picks the engine stays (a plain TeX file is no LaTeX file).
#[test]
fn a_macro_body_line_slices_its_definition_with_the_magic_comment() {
    let directory = scratch("body-line");
    let source = "% !TeX program = tex\n\\def\\twice#1{%\n  #1#1%\n}\n\\twice{ab}\n\\bye\n";
    std::fs::write(directory.join("doc.tex"), source).unwrap();
    let output = crate::support::satex()
        .args(["slice", "--at", "3:3", "--out", "slice", "-f", "doc.tex"])
        .current_dir(&directory)
        .output()
        .expect("satex runs");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "no slice: {stderr}");
    let sliced = std::fs::read_to_string(directory.join("slice/doc.tex")).expect("the sliced file");
    assert!(sliced.starts_with("% !TeX program = tex"), "the magic comment is lost:\n{sliced}");
    assert!(sliced.contains("\\def\\twice") && sliced.contains("#1#1"), "the definition is missing:\n{sliced}");
}

// --- the oracle -----------------------------------------------------------

/// The playground's examples, sliced at a few lines each: every slice must typeset its line
/// exactly as the original, pixel for pixel.
#[test]
fn playground_slices_typeset_their_line_like_the_original() {
    if satex::project::paths::which("synctex").is_err() || engine("pdflatex").is_none() {
        return;
    }
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("doc/site/examples");
    let picks: [(&str, &str, &[&str]); 3] = [
        (
            "thesis.tex",
            "chapter.tex",
            &["Figure~\\ref{fig:flow} draws", "\\node (satex)", "Literate programming", "\\caption["],
        ),
        ("slides.tex", "slides.tex", &["\\item<2->", "One \\pause"]),
        ("rerun.tex", "rerun.tex", &["See Section"]),
    ];
    let mut failures = Vec::new();
    for (main, file, needles) in picks {
        let work = scratch(&format!("oracle-{main}"));
        let doc = satex::oracle::slice::Document::prepare(&examples, main, &work).expect("the example builds");
        let source = std::fs::read_to_string(examples.join(file)).unwrap();
        let criteria: Vec<(String, u32)> = needles.iter().map(|n| (file.to_string(), line_of(&source, n))).collect();
        let slices = doc.slice_all(&criteria, true);
        for ((file, line, dir), verdict) in slices.iter().zip(satex::oracle::slice::check_all(&doc, &slices, 4)) {
            if matches!(verdict, satex::oracle::slice::Verdict::Mismatch(_) | satex::oracle::slice::Verdict::Fail(_)) {
                failures.push(format!("{file}:{line}: {verdict:?} ({})", dir.display()));
            }
        }
    }
    assert!(failures.is_empty(), "slices typeset differently:\n{}", failures.join("\n"));
}

/// A document, the label it is sliced on, and what the slice leaves out.
struct Small {
    name: &'static str,
    body: &'static str,
    label: &'static str,
    kept: &'static [&'static str],
    gone: &'static [&'static str],
}

/// A float `kind` with `caption` and `label`.
macro_rules! float {
    ($kind:literal, $body:literal, $caption:literal, $label:literal) => {
        concat!(
            "\\begin{",
            $kind,
            "}[ht]\n  \\centering\n  ",
            $body,
            "\n  \\caption{",
            $caption,
            "}\\label{",
            $label,
            "}\n\\end{",
            $kind,
            "}\n"
        )
    };
}

/// Text and floats of every sort before and after the criterion, and what stays of them.
const SMALL: &[Small] = &[
    Small {
        name: "one-table",
        body: concat!(
            "\\section{Cost}\\label{sec:cost}\nA run of $n$ lines costs\n",
            "\\begin{equation}\\label{eq:cost}\n  T(n, k) = n k\n\\end{equation}\nso Equation~\\ref{eq:cost} bounds it.\n",
            float!(
                "table",
                "\\begin{tabular}{lr}\n    article & 1.6 \\\\\n  \\end{tabular}",
                "Measured runs",
                "tab:runs"
            ),
            "\\section{Discussion}\nThe runs are fast, see Table~\\ref{tab:runs}.\n",
            float!("figure", "Sketch.", "A sketch", "fig:sketch"),
        ),
        label: "tab:runs",
        kept: &["\\begin{tabular}"],
        gone: &["\\section", "equation", "bounds it", "The runs are fast", "figure"],
    },
    Small {
        name: "second-table",
        body: concat!(
            float!("figure", "Sketch.", "A sketch", "fig:sketch"),
            float!("table", "\\begin{tabular}{l}\n    first body \\\\\n  \\end{tabular}", "First", "tab:a"),
            "Text between.\n\n",
            float!("table", "\\begin{tabular}{l}\n    second body \\\\\n  \\end{tabular}", "Second", "tab:b"),
            float!("table", "\\begin{tabular}{l}\n    third body \\\\\n  \\end{tabular}", "Third", "tab:c"),
        ),
        label: "tab:b",
        // the first table counts, its body does not
        kept: &["\\caption{First}", "second body"],
        gone: &["first body", "third body", "Text between", "figure"],
    },
    Small {
        name: "label-after-a-float",
        body: concat!(
            "\\section{One}\nFirst text.\n\n\\section{Two}\n",
            float!("table", "Inside.", "Inner", "tab:in"),
            "Here\\label{sec:two} it stands.\n\n\\section{Three}\nLast text.\n",
        ),
        label: "sec:two",
        kept: &["\\section{One}", "\\section{Two}"],
        gone: &["First text", "\\section{Three}", "Last text"],
    },
    Small {
        name: "equation",
        body: concat!(
            "\\newcommand\\used{u}\n\\newcommand\\unused{v}\n",
            "\\begin{equation}\\label{eq:a}\n  a = 1\n\\end{equation}\nSome words.\n\n",
            "\\begin{equation}\\label{eq:b}\n  b = \\used\n\\end{equation}\nOther words \\unused.\n",
        ),
        label: "eq:b",
        kept: &["\\newcommand\\used", "eq:a"],
        gone: &["\\unused", "Some words", "Other words"],
    },
    Small {
        name: "contents",
        body: concat!(
            "\\tableofcontents\n\\section{Alpha}\\label{sec:alpha}\nAlpha text.\n\n\\section{Beta}\nBeta text.\n",
            float!("figure", "Sketch.", "A sketch", "fig:sketch"),
        ),
        label: "fig:sketch",
        kept: &["A sketch"],
        gone: &["\\tableofcontents", "Alpha", "Beta"],
    },
    Small {
        // From the 16th definition on, a name is scratch state to the graph: the number still counts them all.
        name: "many-sections",
        body: concat!(
            "\\section{A}\\section{B}\\section{C}\\section{D}\\section{E}\\section{F}\n",
            "\\section{G}\\section{H}\\section{I}\\section{J}\\section{K}\\section{L}\n",
            "\\section{M}\\section{N}\\section{O}\\section{P}\\section{Q}\\section{R}\n",
            "Early text.\n\\section{Last}\n\\label{sec:last}\n\\section{After}\nLate text.\n",
        ),
        label: "sec:last",
        kept: &["\\section{A}", "\\section{R}", "\\section{Last}"],
        gone: &["Early text", "\\section{After}", "Late text"],
    },
    Small {
        name: "own-counter",
        body: concat!(
            "\\newcounter{rule}\n\\newcommand\\rul[1]{\\par\\refstepcounter{rule}Rule \\therule: #1\\par}\n",
            "\\newcounter{other}\n",
            "\\rul{First}\\label{r:a}\n\n\\stepcounter{other}\n\nWords between.\n\n\\rul{Second}\\label{r:b}\n\n",
            "\\rul{Third}\\label{r:c}\n",
        ),
        label: "r:b",
        kept: &["\\rul{First}", "\\rul{Second}"],
        gone: &["\\stepcounter{other}", "Words between", "\\rul{Third}"],
    },
    Small {
        name: "group-restores",
        body: concat!(
            "\\newcommand\\unit{s}\n{\\renewcommand\\unit{ms}Inside \\unit.}\n\nMore words.\n\n",
            "\\begin{equation}\\label{eq:u}\n  t = 3\\,\\mathrm{\\unit}\n\\end{equation}\n",
        ),
        label: "eq:u",
        kept: &["\\newcommand\\unit{s}"],
        gone: &["Inside", "More words"],
    },
];

/// Intuition: a slice on a label is what the label's number and its float are made of. A counter's earlier steps
/// stay (an earlier table keeps its caption, not its body), and the text, floats and headings around go. Bug pinned:
/// a line of the `.aux` stood for every call that writes to it, so a label kept each heading, caption and label of
/// the document, and with them all of it.
#[test]
fn a_slice_on_a_label_leaves_out_what_it_does_not_need() {
    if ["synctex", "pdftocairo"].iter().any(|t| satex::project::paths::which(t).is_err())
        || engine("pdflatex").is_none()
    {
        return;
    }
    let mut failures = Vec::new();
    for case in SMALL {
        let root = scratch(&format!("small-{}", case.name));
        let (from, work) = (root.join("from"), root.join("work"));
        std::fs::create_dir_all(&from).unwrap();
        let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{}\\end{{document}}\n", case.body);
        std::fs::write(from.join("main.tex"), &source).unwrap();
        let doc = satex::oracle::slice::Document::prepare(&from, "main.tex", &work).expect("the document builds");
        let line = line_of(&source, &format!("\\label{{{}}}", case.label));
        let (text, verdict) = doc.slice_on(&[case.label], line, Direction::Backward);
        let kept = case.kept.iter().filter(|part| !text.contains(**part)).map(|part| format!("lost {part:?}"));
        let gone = case.gone.iter().filter(|part| text.contains(**part)).map(|part| format!("kept {part:?}"));
        let mut wrong: Vec<String> = kept.chain(gone).collect();
        if verdict != satex::oracle::slice::Verdict::Pass {
            wrong.push(format!("{verdict:?}"));
        }
        if !wrong.is_empty() {
            failures.push(format!("{}: {}\n--- slice\n{text}", case.name, wrong.join(", ")));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// Forwards, a slice holds what the criterion reaches, also through the `.aux`: the sentence that refers to the
/// equation, not the table beside it.
#[test]
fn a_forward_slice_holds_the_references_and_not_the_rest() {
    if !crate::support::installed() {
        return;
    }
    let source = format!("\\documentclass{{article}}\n\\begin{{document}}\n{}\\end{{document}}\n", SMALL[0].body);
    let analysis = Machine::analyze(&source, None, &config(&scratch("forward")));
    let records = query::slice(&analysis, &["eq:cost".into()], None, Direction::Forward);
    let text = query::reconstruct(&analysis, &records, &source);
    assert!(text.contains("\\ref{eq:cost}") && text.contains("T(n, k)"), "{text}");
    for part in ["table", "Discussion", "figure"] {
        assert!(!text.contains(part), "{part} does not depend on the equation:\n{text}");
    }
}

/// Intuition: a conditional is one construct. A slice with a line of an arm may leave the conditional out, as the run
/// took the arm, but its `\else` or `\fi` alone is "Extra \fi" (tex.web § 510) or skips other text. And a file of the
/// installation is no part of the document, also one TeX reads as input: the line that has it read stands for it.
/// Bugs pinned: a paragraph that ran past a `\fi` kept that line without the `\ifdefined` of it, and a slice of a
/// document with `\DocumentMetadata` held 370 lines of latex-lab. Neither compiled.
#[test]
fn a_slice_of_a_document_compiles_as_one() {
    if !crate::support::installed() {
        return;
    }
    let Some(binary) = engine("pdflatex") else { return };
    let conditional = "\\documentclass{article}\n\\begin{document}\n\\section{One}\\label{a}\nText\n\\ifdefined\\undefinedthing\n  one\n\\else\n  two\n\\fi\nand more.\n\\end{document}\n";
    let metadata = "\\DocumentMetadata{lang=en}\n\\documentclass{article}\n\\begin{document}\n\\section{One}\\label{a}\nText.\n\\end{document}\n";
    for (name, source, line) in
        [("conditional", conditional, 4), ("conditional-end", conditional, 9), ("metadata", metadata, 4)]
    {
        let directory = scratch(&format!("whole-{name}"));
        std::fs::write(directory.join("main.tex"), source).unwrap();
        let analysis = Machine::analyze(source, Some(&directory.join("main.tex")), &config(&directory));
        let at = At { file: None, line, col: 1, end: Some((line, u32::MAX)) };
        let records = query::slice(&analysis, &[], Some(&at), Direction::Backward);
        let text = query::reconstruct(&analysis, &records, source);
        assert!(text.lines().all(|l| source.contains(l)), "{name}: a line of another file\n{text}");
        let marks = ["\\ifdefined", "\\else", "\\fi\n"].map(|mark| text.contains(mark));
        assert!(marks == [marks[0]; 3], "{name}: a part of a conditional\n{text}");
        std::fs::write(directory.join("slice.tex"), &text).unwrap();
        let run = compile(&binary, &directory, "slice.tex", 1);
        assert!(run.ok, "{name}: {}\n{text}", tail(&run.log));
    }
}

/// Intuition: who asks for an environment by its `\begin` asks for all of it, and a float's text is a paragraph of
/// its own (tex.web § 1100: an insertion or box is built apart), so the sentence the float stands in is not part of it.
/// Bugs pinned: a slice on a table lost its `\caption`, and one on a line in a float held the text around the float.
#[test]
fn a_slice_on_a_float_holds_the_float_alone() {
    if !crate::support::installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\begin{document}\nWords before\n\\begin{figure}\n\\centering\nInside.\n\\caption{Seen}\n\\end{figure}\nand after.\n\\end{document}\n";
    let analysis = Machine::analyze(source, None, &config(&scratch("float-alone")));
    for (needle, kept) in
        [("\\begin{figure}", &["\\centering", "Inside.", "\\caption"][..]), ("Inside.", &["\\begin{figure}"])]
    {
        let line = line_of(source, needle);
        let at = At { file: None, line, col: 1, end: Some((line, u32::MAX)) };
        let records = query::slice(&analysis, &[], Some(&at), Direction::Backward);
        let text = query::reconstruct(&analysis, &records, source);
        assert!(kept.iter().all(|part| text.contains(part)), "{needle}:\n{text}");
        assert!(!text.contains("Words before") && !text.contains("and after"), "{needle}:\n{text}");
    }
}

/// A slice is a copy beside the project. `slice --out .` wrote the cut-down text over the document it
/// was cut from, and nothing said so: the document was gone. The folder holding the document is refused.
#[test]
fn a_slice_is_never_written_over_its_document() {
    let directory = scratch("slice-over-itself");
    let source = "\\documentclass{article}\n\\newcommand\\keep{kept}\n\\newcommand\\cut{cut}\n\\begin{document}\n\\keep\n\\end{document}\n";
    std::fs::write(directory.join("doc.tex"), source).unwrap();
    let output = crate::support::satex()
        .args(["slice", "\\keep", "--out", ".", "-f", "doc.tex"])
        .current_dir(&directory)
        .output()
        .expect("satex runs");
    assert!(!output.status.success() && String::from_utf8_lossy(&output.stderr).contains("the document itself"));
    assert_eq!(std::fs::read_to_string(directory.join("doc.tex")).unwrap(), source);
}
