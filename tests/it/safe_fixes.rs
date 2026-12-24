//! What `safe` promises of a fix (`satex lint --fix`): the page keeps its text. Each document is fixed as the command
//! line does it, and where pdflatex is installed the page text (`pdftotext`) before and after is compared.

use std::path::Path;
use std::process::{Command, Stdio};

use satex::analysis::machine::Machine;
use satex::linter::apply::{self, Outcome};
use satex::linter::fix::Applicability;
use satex::project::config::{Config, Load};
use satex::queries::query::Record;

type Files = Vec<(&'static str, String)>;

fn article(preamble: &str, body: &str) -> String {
    format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\n{body}\n\\end{{document}}\n")
}

fn doc(text: impl Into<String>) -> Files {
    vec![("doc.tex", text.into())]
}

/// A document citing `a` of `refs.bib`, read by BibTeX or biber.
fn citing(biblatex: bool, entry: &str) -> Files {
    let source = match biblatex {
        true => article("\\usepackage{biblatex}\n\\addbibresource{refs.bib}\n", "See \\cite{a}.\n\\printbibliography"),
        false => article("", "See \\cite{a}.\n\\bibliographystyle{plain}\n\\bibliography{refs}"),
    };
    vec![("doc.tex", source), ("refs.bib", entry.to_string())]
}

fn tagged(options: &str, body: &str) -> Files {
    doc(format!("\\DocumentMetadata{{{options}}}\n{}", article("\\usepackage{graphicx}\n", body)))
}

/// A document per safe fix, by the rule it is for.
fn triggers() -> Vec<(&'static str, Files)> {
    let entry = "@article{a, author={A. Uthor}, title={T}, journal={J}, year=2001}\n";
    let twice = vec![
        ("doc.tex", article("", "See \\cite{a}.\n\\bibliographystyle{plain}\n\\bibliography{refs,refs}")),
        ("refs.bib", entry.to_string()),
    ];
    let clash = "@article{a, author={A. Uthor}, title={T}, journal={J}, journaltitle={J}, year={2001}}\n";
    let tikz = "\\tikz\\draw[-Stealth] (0,0) -- (1,0);";
    // acmart's `\Description`, without the rest of acmart
    let described = vec![
        (
            "doc.tex",
            "\\DocumentMetadata{lang=en,tagging=on}\n\\documentclass{describing}\n\\begin{document}\nText about ducks.\n\\begin{figure}\n\\includegraphics{example-image-a}\n\\caption{Ducks}\n\\Description{A duck.}\n\\end{figure}\n\\end{document}\n".to_string(),
        ),
        ("describing.cls", include_str!("../fixtures/documents/acmart_description/describing.cls").to_string()),
    ];
    // a control word right before what a fix deletes
    let foo = "\\newcommand\\foo{word}\n";
    let duck = "Text about ducks.\n\n\\includegraphics[alt={A duck}]{example-image-a}";
    vec![
        ("duplicate-bibliography-load", twice),
        (
            "duplicate-bibliography-field",
            citing(
                false,
                "@article{a,\n  author = {A. Uthor},\n  title = {First},\n  journal = {J},\n  year = 2001,\n  title = {Second}\n}\n",
            ),
        ),
        (
            "duplicate-bibliography-field",
            citing(
                true,
                "@article{a,\n  author = {A. Uthor},\n  title = {First},\n  journal = {J},\n  year = 2001,\n  title = {Second}\n}\n",
            ),
        ),
        ("conflicting-bibliography-fields", citing(true, clash)),
        ("missing-end", doc("\\documentclass{article}\n\\begin{document}\nx\n")),
        ("raised-error", doc(article("\\usepackage{tikz}\n", tikz))),
        ("raised-error", doc(article("\\usepackage{cleveref}\n\\usepackage{hyperref}\n", "x"))),
        ("raised-error", doc(article("", "Some text} more."))),
        ("raised-error", doc(article(foo, "We like \\foo} is here. A \\foo}bar there."))),
        ("raised-error", doc(article("", "Before\n}\nafter."))),
        ("raised-error", doc(article("", "\\\\ Start."))),
        ("raised-error", doc(article("", "One\n\n\\par\\\\ Start."))),
        ("raised-error", doc(article("", "\\\\* Start."))),
        ("raised-error", doc(article(foo, "We like \\foo } more."))),
        ("raised-error", doc(article("", "A\\vspace{3}\n\nB"))),
        ("raised-error", doc(article("", "\\csname foo\\relax"))),
        ("raised-error", doc(article("", "$\\left( {a \\right)$"))),
        ("already-defined", doc(article("\\newcommand{\\foo}[1]{(#1)}\n\\newcommand{\\foo}[1]{ (#1) }\n", "\\foo{x}"))),
        ("not-defined", doc(article("\\renewcommand*{\\foo}{a}\n", "\\foo"))),
        ("stray-italic-correction", doc(article("", "a \\textit{word\\/\\/} more."))),
        ("zero-italic-correction", doc(article("", "a \\textrm{word\\/} more."))),
        ("zero-italic-correction", doc(article(foo, "We like \\foo\\/ is here."))),
        ("itemize-numbered", doc(article("", "\\begin{itemize}\n\\item[1.] a\n\\item[2.] b\n\\end{itemize}"))),
        ("math-shift-dollars", doc(article("", "Display $$a+b$$ here."))),
        ("redundant-package-load", doc(article("\\usepackage{tabularx}\n\\usepackage{array}\n", "x"))),
        ("redundant-package-load", doc(article("\\usepackage{tabularx}\n\\usepackage{array}[2020/01/01]\n", "x"))),
        ("duplicate-package", doc(article("\\usepackage{graphicx}\n\\usepackage{graphicx}\n", "x"))),
        ("pdf-string-drops", doc(article("\\usepackage{hyperref}\n", "\\section{The $\\alpha$ case}\nx"))),
        (
            "missing-dependency",
            vec![
                ("doc.tex", article("\\usepackage{graphicx}\n", "x")),
                ("DEPENDS.txt", "hard latex\nhard xcolor\n".into()),
            ],
        ),
        ("double-space", doc(article("", "see Dr.~ Smith now."))),
        ("double-space", doc(article("", "see Dr.\n  ~Smith now."))),
        ("double-space", doc(article("", "see Dr.~  % a note\nSmith now."))),
        ("dead-definition", doc(article("\\def\\a{one}\n\\def\\a{two}\n", "\\a"))),
        ("stray-space", doc(article("\\newcommand{\\spc}{\n  word}\n", "A \\spc\\ B"))),
        ("long-without-arguments", doc(article("\\long\\def\\a{one}\n", "\\a"))),
        ("graphic-without-alt", described),
        ("tagging-without-language", tagged("tagging=on", duck)),
        ("tagging-testphase", tagged("lang=en,testphase=phase-III", "x")),
    ]
}

/// Fixes the project's findings `keep` picks as `satex lint --fix` does, in a folder of its own.
fn fix(dir: &Path, files: &Files, keep: &dyn Fn(&Record) -> bool) -> Outcome {
    files.iter().for_each(|(name, text)| std::fs::write(dir.join(name), text).unwrap());
    let path = dir.join("doc.tex");
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(&files[0].1, Some(&path), &cfg);
    crate::support::fixpoint(&analysis, &cfg, keep, false)
}

/// The page text pdflatex sets of the project in `dir`, None without a PDF, and the errors it names.
fn page(dir: &Path) -> (Option<String>, usize) {
    let run = |tool: &str, args: &[&str]| {
        let command = Command::new(tool).args(args).current_dir(dir).stdin(Stdio::null()).output();
        command.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
    };
    let latex = || run("pdflatex", &["-interaction=nonstopmode", "doc.tex"]);
    let mut said = latex();
    if dir.join("refs.bib").exists() {
        let tool = if dir.join("doc.bcf").exists() { "biber" } else { "bibtex" };
        run(tool, &["doc"]);
        latex();
        said = latex();
    }
    let text = dir.join("doc.pdf").exists().then(|| run("pdftotext", &["doc.pdf", "-"]));
    (text, said.lines().filter(|l| l.starts_with('!')).count())
}

/// Why fixing `files` breaks the promise: the page's text differs, or pdflatex names more errors.
fn breaks(name: &str, files: &Files, keep: &dyn Fn(&Record) -> bool, applies: bool) -> Option<String> {
    let at = |s: &str| {
        let name = format!("satex-safe-{name}-{s}-{}", std::process::id());
        crate::support::scratch_dir(crate::support::tmp_root().join(name))
    };
    let (old, new) = (at("old"), at("new"));
    let outcome = fix(&old, files, keep);
    if applies && outcome.applied == 0 {
        let skipped: Vec<String> = outcome.skipped.iter().map(|s| format!("{} {}", s.code, s.why)).collect();
        return Some(format!("no safe fix: {skipped:?} {:?}", outcome.remaining));
    }
    let tools = ["pdflatex", "pdftotext"].iter().all(|t| satex::project::paths::which(t).is_ok());
    if outcome.changed.is_empty() || !tools {
        return None;
    }
    files.iter().for_each(|(name, text)| std::fs::write(new.join(name), text).unwrap());
    let mut texts = String::new();
    for (path, (_, text)) in &outcome.changed {
        std::fs::write(new.join(Path::new(path).file_name().unwrap()), text).unwrap();
        texts.push_str(text);
    }
    let ((was, old_errors), (is, new_errors)) = std::thread::scope(|s| {
        let is = s.spawn(|| page(&new));
        (page(&old), is.join().unwrap())
    });
    let _ = (std::fs::remove_dir_all(&old), std::fs::remove_dir_all(&new));
    if new_errors > old_errors {
        return Some(format!("{old_errors} errors became {new_errors}\n{texts}"));
    }
    // without a PDF before there was no page to keep
    let was = was?;
    (is.as_ref() != Some(&was)).then(|| format!("the page read {was:?}, now {is:?}\n{texts}"))
}

/// Intuition: `lint --fix` applies safe fixes without a review, so the page must read as before. Each rule that declares
/// a safe fix has a document here on which that fix applies.
/// Pins the sweep of 2026-12-24: fixes called safe deleted words' spaces, a printed link and a space before a mark.
#[test]
fn a_safe_fix_keeps_what_the_page_reads() {
    let rows = triggers();
    let safe = satex::linter::all().filter(|r| r.fixes.contains(&Applicability::Safe)).map(|r| r.code);
    let untried: Vec<&str> = safe.filter(|code| !rows.iter().any(|(rule, _)| rule == code)).collect();
    assert!(untried.is_empty(), "no document for the safe fix of {untried:?}");
    if !crate::support::installed() {
        return;
    }
    let rows: Vec<(usize, (&str, Files))> = rows.into_iter().enumerate().collect();
    crate::support::table(
        &rows,
        |(_, (rule, _))| rule,
        |(k, (rule, files))| {
            let source = &files[0].1;
            if source.starts_with("\\DocumentMetadata") && !crate::support::tagging_installed() {
                return None;
            }
            breaks(&format!("{k}"), files, &|r| r["code"] == *rule, true)
        },
    );
}

/// Documents a safe fix once changed, by finding, under every rule.
fn once_changed() -> Vec<(&'static str, Files)> {
    let probes = "\\usepackage{etoolbox}\n\\makeatletter\n\\newcommand\\chk[1]{\\ifdefined#1yes\\else no\\fi}\n\\newcommand\\chkn[1]{\\ifcsname#1\\endcsname yes\\else no\\fi}\n\\newcommand\\chkx[1]{\\expandafter\\ifx\\csname#1\\endcsname\\relax no\\else yes\\fi}\n\\def\\ca{0}\n\\edef\\caseen{\\chk\\ca}\n\\def\\ca{1}\n\\def\\cb{0}\n\\edef\\cbseen{\\chkn{cb}}\n\\def\\cb{1}\n\\def\\cc{0}\n\\edef\\ccseen{\\chkx{cc}}\n\\def\\cc{1}\n\\def\\cd{0}\n\\ifdef{\\cd}{\\def\\cdseen{yes}}{\\def\\cdseen{no}}\n\\def\\cd{1}\n\\def\\ce{0}\n\\ifcsdef{ce}{\\def\\ceseen{yes}}{\\def\\ceseen{no}}\n\\def\\ce{1}\n\\def\\cf{}\n\\ifdefempty{\\cf}{\\def\\cfseen{empty}}{\\def\\cfseen{full}}\n\\def\\cf{1}\n\\def\\cg{0}\n\\@ifundefined{cg}{\\def\\cgseen{no}}{\\def\\cgseen{yes}}\n\\def\\cg{1}\n\\ExplSyntaxOn\n\\def\\ch{0}\n\\cs_if_exist:NTF \\ch {\\def\\chseen{yes}}{\\def\\chseen{no}}\n\\def\\ch{1}\n\\ExplSyntaxOff\n\\makeatother\n";
    let shown = "\\ca\\cb\\cc\\cd\\ce\\cf\\cg\\ch: \\caseen\\ \\cbseen\\ \\ccseen\\ \\cdseen\\ \\ceseen\\ \\cfseen\\ \\cgseen\\ \\chseen";
    let empty = "\\long\\def\\myempty{}\n\\newcommand\\isempty[1]{\\long\\def\\tmp{#1}\\ifx\\tmp\\myempty EMPTY\\else FULL\\fi}\n";
    let nested =
        "\\begin{itemize}\n\\item[1.] a\n\\item[2.] b\n\\begin{itemize}\n\\item deep\n\\end{itemize}\n\\end{itemize}";
    vec![
        (
            "a load that acts again",
            doc(article(
                "\\usepackage[dvipsnames]{xcolor}\n\\usepackage[table]{xcolor}\n",
                "x \\rowcolors{1}{red}{blue}",
            )),
        ),
        ("a missing comma", citing(false, "@article{a, author={A. Uthor} title={T}, journal={J}, year=2001}\n")),
        (
            "an empty name",
            citing(false, "@article{a, author={A. Uthor and and B. Other}, title={T}, journal={J}, year=2001}\n"),
        ),
        ("tested definitions", doc(article(probes, shown))),
        ("an \\ifx partner", doc(article(empty, "\\isempty{}"))),
        (
            "an \\ifx partner of \\newcommand",
            doc(article("\\newcommand{\\std}{x}\n\\long\\def\\mine{x}\n", "\\ifx\\std\\mine SAME\\else DIFF\\fi")),
        ),
        (
            "spaces between words",
            doc(article("\\newcommand{\\spc}{\n  word\n}\n\\newcommand{\\sep}{,\n}\n", "See\\spc here\\sep there.")),
        ),
        ("a nested itemize", doc(article("", nested))),
        (
            "a bracket after a label",
            doc(article("", "\\begin{itemize}\n\\item[1.] [a] b\n\\item[2.] c\n\\end{itemize}")),
        ),
        (
            "an \\input itemize",
            vec![
                ("doc.tex", article("", "\\begin{itemize}\n\\item[1.] a\n\\item[2.] b\n\\input{in}\n\\end{itemize}")),
                ("in.tex", "\\begin{itemize}\n\\item deep\n\\end{itemize}\n".into()),
            ],
        ),
        ("a formula in a formula", doc(article("", "\\begin{equation} a $b$ \\end{equation}"))),
        ("a kern between letters", doc(article("", "\\textrm{shelf\\/ful} and \\textrm{A\\/V}"))),
        ("spaced dots", doc(article("", "And so on. . . Ok ? \\TeX is \\TeX book."))),
        (
            "printed links",
            citing(
                true,
                "@article{a, author={A. Uthor}, title={T}, journal={J}, year={2001}, doi={10.1000/xyz}, url={https://doi.org/10.1000/xyz}}\n",
            ),
        ),
        (
            "a linked doi",
            citing(
                true,
                "@article{a, author={A. Uthor}, title={T}, journal={J}, year={2001}, doi={https://dx.doi.org/10.1000/XYZ}}\n",
            ),
        ),
        ("a field unread", citing(false, "@article{a, author={A. Uthor}, title={T}, journaltitle={J}, year=2001}\n")),
        (
            "a name's last comma",
            citing(false, "@article{a, author={Uthor, A. and Other, B.,}, title={T}, journal={J}, year=2001}\n"),
        ),
        (
            "a braced month",
            citing(true, "@article{a, author={A. Uthor}, title={T}, journal={J}, year={2001}, month={jan}}\n"),
        ),
    ]
}

/// The findings of the review of 2026-12-24 (L1 to L5, L7, L8) as documents: under every rule at once, `--fix` keeps the
/// page and adds no error.
#[test]
fn documents_a_safe_fix_once_changed_stay() {
    if !crate::support::installed() {
        return;
    }
    let rows: Vec<(usize, (&str, Files))> = once_changed().into_iter().enumerate().collect();
    crate::support::table(
        &rows,
        |(_, (name, _))| name,
        |(k, (_, files))| breaks(&format!("once-{k}"), files, &|r| r["origin"] == "document", false),
    );
}

/// Intuition: a fix is worth keeping only if its finding is gone and TeX names no more errors than before. A round that
/// breaks this is undone, its fix listed and not tried again. Pins `$…$` set around `\end{equation}` once per round
/// (2026-12-24): three errors became more with every round.
#[test]
fn a_fix_that_does_not_help_is_undone() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-safe-undone"));
    let files = doc(article("", "x"));
    files.iter().for_each(|(name, text)| std::fs::write(dir.join(name), text).unwrap());
    let path = dir.join("doc.tex");
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    // A finding no edit removes, one whose edit raises an error, and one whose edit changes the page.
    let page = apply::read(&Machine::analyze(&files[0].1, Some(&path), &cfg)).1;
    let edit = |replacement: &str| {
        let at = serde_json::json!({"line": 3, "col": 1});
        serde_json::json!([{"path": path, "start": at, "end": at, "replacement": replacement}])
    };
    let analysis = Machine::analyze(&files[0].1.replace("\nx", "\n\\undefinedhere x"), Some(&path), &cfg);
    let error = satex::linter::lint(&analysis).into_iter().find(|r| r["severity"] == "error").expect("an error");
    let planted = |text: &str| {
        let mut r = error.clone();
        r.insert("line".into(), 3.into());
        r.insert("applicability".into(), "safe".into());
        r.insert("edits".into(), edit(text));
        vec![r]
    };
    let main = path.to_str().unwrap();
    for (text, applied) in [("\\undefinedhere ", 0), ("\\undefinedhere\\undefinedtoo ", 0), ("y", 0), ("\\relax ", 1)] {
        let outcome = apply::fixpoint(main, &cfg, (planted(text), page.clone()), &|_| true, false);
        assert_eq!(outcome.applied, applied, "{text}");
        assert_eq!(outcome.changed.len(), applied, "{text}");
        assert_eq!(outcome.skipped.len(), 1 - applied, "{text}");
        assert!(outcome.skipped.iter().all(|s| s.why.starts_with("was undone")), "{text}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Intuition: the `$` TeX inserts before a `\sum` in text also covers a `\frac` after it, whose errors show only once
/// `\sum` is a formula. That fix is good if the uncovered errors get fixed too, and is undone if nothing fixes them.
/// Pins both left as they were, since one error became two (2026-12-24).
#[test]
fn a_fix_may_uncover_errors_only_if_they_get_fixed() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-fix-uncovers"));
    let files = doc(article("", "\\sum here, \\frac{1}{2} too."));
    files.iter().for_each(|(name, text)| std::fs::write(dir.join(name), text).unwrap());
    let path = dir.join("doc.tex");
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let main = path.to_str().unwrap();
    let error = |r: &Record| r["severity"] == "error";
    let first = |r: &Record| error(r) && r["line"] == 3 && r["col"] == 1;
    let run = |select: &dyn Fn(&Record) -> bool| {
        let found = apply::read(&Machine::analyze(&files[0].1, Some(&path), &cfg));
        assert!(found.0.iter().any(first), "no error at \\sum");
        apply::fixpoint(main, &cfg, found, select, true)
    };
    let all = run(&error);
    let text = &all.changed.values().next().expect("a change").1;
    assert!(text.contains("\\(\\sum\\) here, \\(\\frac{1}{2}\\) too."), "{text}");
    assert!(all.remaining.is_empty());
    let one = run(&first);
    assert_eq!((one.applied, one.changed.len(), one.remaining.len()), (0, 0, 1));
    assert!(one.skipped.iter().any(|s| s.why.starts_with("was undone") && s.why.ends_with("more")));
    let _ = std::fs::remove_dir_all(&dir);
}
