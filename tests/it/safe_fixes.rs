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

fn triggers() -> Vec<(&'static str, Files)> {
    let entry = "@article{a, author={A. Uthor}, title={T}, journal={J}, year=2001}\n";
    let twice = vec![
        ("doc.tex", article("", "See \\cite{a}.\n\\bibliographystyle{plain}\n\\bibliography{refs,refs}")),
        ("refs.bib", entry.to_string()),
    ];
    let clash = "@article{a, author={A. Uthor}, title={T}, journal={J}, journaltitle={J}, year={2001}}\n";
    let tikz = "\\tikz\\draw[-Stealth] (0,0) -- (1,0);";
    let described = vec![
        (
            "doc.tex",
            "\\DocumentMetadata{lang=en,tagging=on}\n\\documentclass{describing}\n\\begin{document}\nText about ducks.\n\\begin{figure}\n\\includegraphics{example-image-a}\n\\caption{Ducks}\n\\Description{A duck.}\n\\end{figure}\n\\end{document}\n".to_string(),
        ),
        ("describing.cls", include_str!("../fixtures/documents/acmart_description/describing.cls").to_string()),
    ];
    let word = "\\newcommand\\foo{word}\n";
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
        ("raised-error", doc(article(word, "We like \\foo} is here. A \\foo}bar there."))),
        ("raised-error", doc(article("", "Before\n}\nafter."))),
        ("raised-error", doc(article("", "\\\\ Start."))),
        ("raised-error", doc(article("", "One\n\n\\par\\\\ Start."))),
        ("raised-error", doc(article("", "\\\\* Start."))),
        ("raised-error", doc(article(word, "We like \\foo } more."))),
        ("raised-error", doc(article("", "A\\vspace{3}\n\nB"))),
        ("raised-error", doc(article("", "\\csname foo\\relax"))),
        ("raised-error", doc(article("", "$\\left( {a \\right)$"))),
        ("already-defined", doc(article("\\newcommand{\\foo}[1]{(#1)}\n\\newcommand{\\foo}[1]{ (#1) }\n", "\\foo{x}"))),
        ("not-defined", doc(article("\\renewcommand*{\\foo}{a}\n", "\\foo"))),
        ("stray-italic-correction", doc(article("", "a \\textit{word\\/\\/} more."))),
        ("zero-italic-correction", doc(article("", "a \\textrm{word\\/} more."))),
        ("zero-italic-correction", doc(article(word, "We like \\foo\\/ is here."))),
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

fn fix(dir: &Path, files: &Files, keep: &dyn Fn(&Record) -> bool) -> Outcome {
    files.iter().for_each(|(name, text)| std::fs::write(dir.join(name), text).unwrap());
    let path = dir.join("doc.tex");
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(&files[0].1, Some(&path), &cfg);
    crate::support::fixpoint(&analysis, &cfg, keep, false)
}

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
    let was = was?;
    (is.as_ref() != Some(&was)).then(|| format!("the page read {was:?}, now {is:?}\n{texts}"))
}

parts!(a_safe_fix_keeps_what_the_page_reads => safe_fixes_keep);

fn safe_fixes_keep(k: usize) {
    let rows = triggers();
    let safe = satex::linter::all().filter(|r| r.fixes.contains(&Applicability::Safe)).map(|r| r.code.as_str());
    let untried: Vec<&str> = safe.filter(|code| !rows.iter().any(|(rule, _)| rule == code)).collect();
    assert!(untried.is_empty(), "no document for the safe fix of {untried:?}");
    if !crate::support::installed() {
        return;
    }
    let rows: Vec<(usize, (&str, Files))> = crate::part(rows.into_iter().enumerate(), k).collect();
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
    let page = apply::read(&Machine::analyze(&files[0].1, Some(&path), &cfg));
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
        let outcome =
            apply::fixpoint(main, &cfg, apply::Reading { found: planted(text), ..page.clone() }, &|_| true, false);
        assert_eq!(outcome.applied, applied, "{text}");
        assert_eq!(outcome.changed.len(), applied, "{text}");
        assert_eq!(outcome.skipped.len(), 1 - applied, "{text}");
        assert!(outcome.skipped.iter().all(|s| s.why.starts_with("was undone")), "{text}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The `$` TeX inserts before `\sum` also covers a `\frac` after it, whose errors show only once `\sum` is a formula.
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
        assert!(found.found.iter().any(first), "no error at \\sum");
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

fn read_in(name: &str, files: &Files) -> (std::path::PathBuf, Config, apply::Reading) {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-fix-{name}")));
    files.iter().for_each(|(name, text)| std::fs::write(dir.join(name), text).unwrap());
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let read = apply::read(&Machine::analyze(&files[0].1, Some(&dir.join("doc.tex")), &cfg));
    (dir, cfg, read)
}

fn offers(read: &apply::Reading) -> Vec<(String, String, String)> {
    let of = |r: &Record| {
        let others = r.get("alternatives").and_then(|a| a.as_array()).cloned().unwrap_or_default();
        let edits = std::iter::once(r.get("edits").cloned()).chain(others.iter().map(|o| o.get("edits").cloned()));
        let edits: Vec<_> = edits.flatten().flat_map(|e| e.as_array().cloned().unwrap_or_default()).collect();
        let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_string();
        let file = |e: &serde_json::Value| text(&e["path"]).rsplit(['/', '\\']).next().unwrap_or_default().to_string();
        edits.iter().map(|e| (text(&r["code"]), file(e), text(&e["replacement"]))).collect::<Vec<_>>()
    };
    read.found.iter().flat_map(of).collect()
}

#[test]
fn a_fix_that_trades_one_fault_for_another_is_undone() {
    if !crate::support::installed() {
        return;
    }
    let refusing = "\\newcommand{\\refuse}{\\PackageError{mine}{Not here}{}}\n";
    let files = doc(article(refusing, "\\undefinedhere"));
    let (dir, cfg, read) = read_in("trade", &files);
    let error = read.found.iter().find(|r| r["severity"] == "error").expect("an error").clone();
    let path = dir.join("doc.tex");
    let planted = |line: u32, to: u32, text: &str| {
        let at = |col: u32| serde_json::json!({"line": line, "col": col});
        let mut row = error.clone();
        row.insert("applicability".into(), "unsafe".into());
        row.insert(
            "edits".into(),
            serde_json::json!([{"path": path, "start": at(1), "end": at(to), "replacement": text}]),
        );
        apply::Reading { found: vec![row], ..read.clone() }
    };
    let name = "\\undefinedhere".len() as u32 + 1;
    let end = "\\end{document}".len() as u32 + 1;
    for (read, why) in [(planted(4, name, "\\refuse"), "place"), (planted(5, end, ""), "end")] {
        let outcome = apply::fixpoint(path.to_str().unwrap(), &cfg, read, &|_| true, true);
        assert_eq!((outcome.applied, outcome.changed.len()), (0, 0), "{why}");
        assert!(outcome.skipped.iter().any(|s| s.why.starts_with("was undone") && s.why.ends_with(why)), "{why}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_finding_that_follows_from_another_offers_no_fix() {
    if !crate::support::installed() {
        return;
    }
    let included =
        |preamble: &str, text: &str| vec![("doc.tex", article(preamble, "\\input{part}")), ("part.tex", text.into())];
    let rows: Vec<(&str, Files, Option<(&str, &str)>, &str)> = vec![
        (
            "aligned",
            doc(article("", "\\begin{align}\n  a &= b\n\\end{align}")),
            Some(("doc.tex", "\\usepackage{amsmath}\n")),
            "\\&",
        ),
        ("blank", doc(article("", "\\begin{equation}\n  a = b\n\n\\end{equation}")), None, "$"),
        ("text", doc(article("", "Tom & Jerry")), Some(("doc.tex", "\\&")), "\\end"),
        ("quote", included("", "He wrote\n\\begin{quote}\nA quote.\n"), Some(("part.tex", "\\end{quote}\n")), ""),
        (
            "picture",
            included("\\usepackage{tikz}\n", "\\begin{tikzpicture}\n\\node {A};\n"),
            Some(("part.tex", "\\end{tikzpicture}\n")),
            "{}",
        ),
    ];
    for (name, files, wanted, never) in rows {
        let (dir, _, read) = read_in(name, &files);
        let _ = std::fs::remove_dir_all(&dir);
        let offers = offers(&read);
        let has = |file: &str, text: &str| offers.iter().any(|(_, f, t)| f == file && t == text);
        assert!(wanted.is_none_or(|(f, t)| has(f, t)), "{name}: {offers:?}");
        assert!(!offers.iter().any(|(code, _, t)| t == never && code != "csquotes-available"), "{name}: {offers:?}");
    }
}

#[test]
fn what_a_refused_command_leaves_is_no_prose() {
    if !crate::support::installed() {
        return;
    }
    let (dir, _, read) = read_in("refused", &doc(article("", "Text here.\n\\usepackage{graphicx}")));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!read.found.iter().any(|r| r["code"] == "sentence-capital"), "{:?}", offers(&read));
}

#[test]
fn a_package_is_offered_for_the_mode_its_command_runs_in() {
    if !crate::support::installed() {
        return;
    }
    for (name, body, offered) in [("text", "See \\bold{Hi} here.", false), ("math", "See $\\bold{x}$ here.", true)] {
        let (dir, _, read) = read_in(&format!("mode-{name}"), &doc(article("", body)));
        let _ = std::fs::remove_dir_all(&dir);
        let loads = offers(&read).iter().any(|(_, _, text)| text.contains("amsfonts") || text.contains("amssymb"));
        assert_eq!(loads, offered, "{name}: {:?}", offers(&read));
    }
}

parts!(fixing_twice_changes_nothing_more => fixing_twice);

fn fixing_twice(k: usize) {
    if !crate::support::installed() {
        return;
    }
    let named = "\\ExplSyntaxOn\n\\cs_new:Npn \\my_hi: { hi }\n\\cs_new:Npn \\my_ho: { \\my_hi: }\n\\ExplSyntaxOff\n";
    let more: Vec<(&str, Files)> = vec![
        ("named", doc(article(named, "\\ExplSyntaxOn\\my_hi:\\my_ho:\\ExplSyntaxOff"))),
        ("aligned", doc(article("", "\\begin{align}\n  a &= b\n\\end{align}"))),
        ("misspelled", doc(article("\\usepackge{amsmath}\n", "\\begin{align}\n  a &= b\n\\end{align}"))),
        ("included", vec![("doc.tex", article("", "\\input{part}")), ("part.tex", "\\begin{quote}\nOpen\n".into())]),
    ];
    let all = triggers().into_iter().chain(once_changed()).chain(more).enumerate();
    let rows: Vec<(usize, (&str, Files))> = crate::part(all, k).collect();
    crate::support::table(
        &rows,
        |(_, (name, _))| name,
        |(k, (_, files))| {
            if files[0].1.starts_with("\\DocumentMetadata") && !crate::support::tagging_installed() {
                return None;
            }
            let (dir, cfg, read) = read_in(&format!("twice-{k}"), files);
            let main = dir.join("doc.tex");
            let own = |r: &Record| r["origin"] == "document";
            let run = |read| apply::fixpoint(main.to_str().unwrap(), &cfg, read, &own, true);
            let once = run(read);
            apply::write(&once).unwrap();
            let source = std::fs::read_to_string(&main).unwrap();
            let again = run(apply::read(&Machine::analyze(&source, Some(&main), &cfg)));
            let _ = std::fs::remove_dir_all(&dir);
            let diffs = |o: &Outcome| o.changed.iter().map(|(p, (a, b))| apply::unified(p, a, b)).collect::<String>();
            let settled = again.applied == 0 && again.changed.is_empty() && once.rounds < apply::MAX_ROUNDS;
            (!settled).then(|| format!("{} rounds\n{}then\n{}", once.rounds, diffs(&once), diffs(&again)))
        },
    );
}

#[test]
fn a_load_that_clashes_with_the_document_is_not_offered() {
    if !crate::support::installed() {
        return;
    }
    let unit = "\\newcommand{\\unit}[1]{\\,\\mathrm{#1}}\n";
    let rank = "\\usepackage{amsmath}\n\\DeclareMathOperator{\\rank}{rank}\n";
    let rows = [
        ("free", article("", "It is 3\\,km and 5\\,kg."), "siunitx", 2),
        ("unit", article(unit, "It is 3\\,km and 5\\,kg."), "siunitx", 0),
        ("own unit", article("\\newcommand{\\dist}{d}\n", "It is 3\\,km."), "siunitx", 1),
        ("subfloat", "\\documentclass{memoir}\n\\newsubfloat{figure}\n\\begin{document}\n\\chapter{A}\\label{a}\nIn \\cref{a}.\n\\end{document}\n".into(), "cleveref", 1),
        ("rank", article(rank, "$\\rank A = \\tr A$"), "physics", 0),
    ];
    for (name, text, package, loads) in rows {
        let (dir, _, read) = read_in("clash", &doc(text));
        let _ = std::fs::remove_dir_all(&dir);
        let offers = offers(&read);
        assert_eq!(offers.iter().filter(|(.., t)| t.contains(package)).count(), loads, "{name}: {offers:?}");
        let respelled = offers.iter().any(|(c, ..)| c == "undefined-control-sequence") && loads == 0;
        assert!(!respelled, "{name}: {offers:?}");
    }
}

#[test]
fn a_row_that_has_its_end_gets_no_second_one() {
    if !crate::support::installed() {
        return;
    }
    let table = |column: &str, end: &str| {
        let body = format!("\\begin{{tabular}}{{l{column}}}\n  a & b \\\\\n  c & d {end}\n  \\hline\n\\end{{tabular}}");
        doc(article("\\usepackage{array}\n", &body))
    };
    for (column, end, offered) in [("l", "", true), (">{\\centering}p{2cm}", "\\\\", false)] {
        let (dir, _, read) = read_in("row", &table(column, end));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(offers(&read).iter().any(|(.., t)| t == "\\\\ "), offered, "{column}: {:?}", offers(&read));
    }
}

#[test]
fn a_successor_without_a_called_command_is_not_offered() {
    if !crate::support::installed() {
        return;
    }
    let own = "\\usepackage{verbatim}\n\\newenvironment{source}{\\verbatim}{\\endverbatim}\n";
    let rows = [
        ("called", article(own, "\\begin{source}\nx\n\\end{source}"), false),
        ("plain", article("\\usepackage{verbatim}\n", "\\begin{verbatim}\nx\n\\end{verbatim}"), true),
    ];
    for (name, text, offered) in rows {
        let (dir, _, read) = read_in("successor", &doc(text));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(read.found.iter().any(|r| r["code"] == "package-successor"), "{name}");
        assert_eq!(offers(&read).iter().any(|(c, ..)| c == "package-successor"), offered, "{name}");
    }
}

#[test]
fn a_document_that_lists_itself_repeats_nothing() {
    if !crate::support::installed() {
        return;
    }
    let long =
        "A sentence with \\emph{some} words and \\textbf{more} of them, \\textit{long} enough to count as a block.\n";
    let body = format!("{long}\\lstinputlisting{{\\jobname.tex}}");
    let (dir, _, read) = read_in("itself", &doc(article("\\usepackage{listings}\n", &body)));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!read.found.iter().any(|r| r["code"] == "clones"), "{:?}", offers(&read));
}

#[test]
fn a_repair_is_whole_and_where_the_fault_is() {
    if !crate::support::installed() {
        return;
    }
    let notebox = "\\newenvironment{notebox}{\\begin{quote}\\small}{\\end{quote}}\n";
    let rows: [(&str, String, &[&str], &str); 5] = [
        ("pair", article("", "$\\left{ x \\right}$"), &["\\{", "\\}"], ""),
        ("half", article("", "$\\left{ x } \\right)$"), &[], "\\{"),
        (
            "list",
            article("", "\\item[b] second\n{\\large A heading.\\par}\nText."),
            &["\\begin{itemize}\n", "\n\\end{itemize}"],
            "",
        ),
        ("kept name", article("\\newcommand{\\endpoint}{P}\n", "Text."), &[], "\\renewcommand"),
        ("notebox", article(notebox, "\\begin{notebox}\n  Closed.\n\\end{quote}"), &["notebox"], "\\end{notebox}"),
    ];
    for (name, text, wanted, never) in rows {
        let files = doc(text);
        let (dir, cfg, read) = read_in("whole", &files);
        let offers = offers(&read);
        assert!(wanted.iter().all(|w| offers.iter().any(|(.., t)| t == w)), "{name}: {offers:?}");
        assert!(!offers.iter().any(|(.., t)| t == never), "{name}: {offers:?}");
        if !wanted.is_empty() {
            let main = dir.join("doc.tex");
            let fixed = apply::fixpoint(main.to_str().unwrap(), &cfg, read, &|_| true, true);
            let errors = fixed.remaining.iter().filter(|r| r["severity"] == "error").count();
            assert_eq!(errors, 0, "{name}: {:?}", fixed.changed);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
