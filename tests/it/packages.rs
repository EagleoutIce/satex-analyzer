use crate::support::{codes, marks};
use satex::analysis::facts::Code;

use crate::support::{defined, installed, last_body as body};
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, Load};

fn analyze(source: &str) -> Analysis {
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    Machine::analyze(source, None, &cfg)
}

fn package_of(analysis: &Analysis, name: &str) -> Option<String> {
    analysis
        .facts
        .defs
        .iter()
        .rev()
        .find(|def| analysis.interner.name(def.name) == name)
        .and_then(|def| def.package)
        .map(|sym| analysis.interner.name(sym).to_string())
}

#[test]
fn enumitem_defines_its_interface_and_the_lists_it_is_asked_for() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\usepackage{enumitem}
\newlist{steps}{enumerate}{3}
\setlist[steps,1]{label=Step \arabic*.}
\begin{document}
\begin{steps}\item one\end{steps}
\begin{itemize}[label=--]\item two\end{itemize}
\end{document}",
    );
    for name in ["setlist", "newlist", "SetEnumitemKey", "SetLabelAlign"] {
        assert!(defined(&analysis, name), "enumitem defines \\{name}");
    }
    assert_eq!(package_of(&analysis, "setlist").as_deref(), Some("enumitem"));
    for name in ["steps", "endsteps"] {
        assert!(defined(&analysis, name), "\\newlist creates \\{name}");
    }
}

#[test]
fn a_package_that_redefines_a_kernel_command_keeps_the_observed_meaning() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\usepackage{hyperref}
\begin{document}
\section{One}\label{sec:one}
\end{document}",
    );
    let labels = satex::queries::query::run(
        &analysis,
        satex::queries::query::Query::Occurrences,
        &satex::queries::query::Filter::Always,
    );
    assert!(
        labels.iter().any(|record| record.get("key").is_some_and(|k| k == "sec:one")),
        "the label survives hyperref redefining \\label"
    );
}

#[test]
fn expl3_code_keeps_its_names_and_its_catcodes() {
    if !crate::support::kernel_has("\\NewDocumentCommand") {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\ExplSyntaxOn
\tl_new:N \l_demo_text_tl
\int_new:N \g_demo_count_int
\int_gincr:N \g_demo_count_int
\cs_new_protected:Npn \demo_show:n #1 { \tl_use:N #1 }
\NewDocumentCommand \DemoShow { m } { \demo_show:n {#1} }
\ExplSyntaxOff
\begin{document}\DemoShow{\l_demo_text_tl}\end{document}",
    );
    for name in ["l_demo_text_tl", "g_demo_count_int", "demo_show:n", "DemoShow"] {
        assert!(defined(&analysis, name), "expl3 defines \\{name}");
    }
    let findings = satex::linter::lint(&analysis);
    let codes: Vec<&str> = findings.iter().filter_map(|f| f.get("code").and_then(|c| c.as_str())).collect();
    assert!(!codes.contains(&"expl-syntax-left-on"), "\\ExplSyntaxOff ends it: {codes:?}");
    assert!(!codes.contains(&"catcode-left-changed"), "the catcodes go back: {codes:?}");
}

#[test]
fn verbatim_text_is_not_read_as_code() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\begin{document}
\begin{verbatim}
\notacommand{x} #$%^&_
\end{verbatim}
\label{after}
\end{document}",
    );
    assert!(
        !analysis.facts.expansions.iter().any(|e| analysis.interner.name(e.name) == "notacommand"),
        "the verbatim body is text"
    );
}

#[test]
fn an_image_is_looked_for_where_graphicspath_says_and_in_what_the_driver_reads() {
    if !installed() {
        return;
    }
    let directory = crate::support::tmp_root().join(format!("satex-graphics-test-{}", std::process::id()));
    let figures = directory.join("figs");
    std::fs::create_dir_all(&figures).unwrap();
    std::fs::write(figures.join("tree.png"), b"").unwrap();
    let source = directory.join("doc.tex");
    std::fs::write(
        &source,
        r"\documentclass{article}
\usepackage{graphicx}
\graphicspath{{figs/}}
\def\figname{tree}
\begin{document}
\includegraphics{\figname}
\includegraphics{nowhere}
\end{document}",
    )
    .unwrap();
    let text = std::fs::read_to_string(&source).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(&text, Some(&source), &cfg);

    let found: Vec<_> = analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| o.kind == satex::engine::builtins::OccKind::Graphics)
        .map(|o| (o.key.clone(), o.detail.is_some()))
        .collect();
    // pdflatex's log: `<figs/tree.png, id=1, ...>` and
    // `! LaTeX Error: File `nowhere' not found.`
    // TeX Live 2022's graphics joins `figs/` and the name with one more `/`, and its
    // pdflatex logs `<figs//tree.png, …>` too.
    assert!(found.iter().any(|(k, d)| k.replace("//", "/") == "figs/tree.png" && *d), "{found:?}");
    let missing: Vec<String> = satex::linter::lint(&analysis)
        .iter()
        .filter(|f| f.get("code").and_then(|c| c.as_str()) == Some("missing-graphic"))
        .filter_map(|f| f.get("name").and_then(|c| c.as_str()).map(str::to_string))
        .collect();
    assert_eq!(missing, ["nowhere"], "{found:?}");
    let _ = std::fs::remove_dir_all(&directory);
}

fn occurrences(analysis: &Analysis, kind: satex::engine::builtins::OccKind) -> Vec<String> {
    analysis.facts.occurrences.iter().filter(|o| o.kind == kind).map(|o| o.key.clone()).collect()
}

#[test]
fn glossaries_uses_come_from_the_lines_it_writes_and_its_errors() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\usepackage[acronym]{glossaries}
\makeglossaries
\newglossaryentry{tex}{name=TeX,description={a typesetting system}}
\newacronym{api}{API}{application programming interface}
\begin{document}
\gls{tex} \acrshort{api} \gls{missing}
\end{document}",
    );
    // pdflatex writes `\glossaryentry{TeX?\glossentry{tex}|…}` to the
    // `.glo` and `api` to the `.acn`, and stops with `Glossary entry
    // `missing' has not been defined`.
    use satex::engine::builtins::OccKind;
    let mut declared = occurrences(&analysis, OccKind::Key);
    declared.sort();
    assert_eq!(declared, ["api", "tex"]);
    // `\gls{missing}` reads a name of an entry's shape no call declared.
    let mut used = occurrences(&analysis, OccKind::KeyUse);
    used.sort();
    used.dedup();
    assert_eq!(used, ["api", "missing", "tex"]);
    let missing: Vec<String> = satex::linter::lint(&analysis)
        .iter()
        .filter(|f| f.get("code").and_then(|c| c.as_str()) == Some("undefined-glossary-entry"))
        .filter_map(|f| f.get("name").and_then(|c| c.as_str()).map(str::to_string))
        .collect();
    assert_eq!(missing, ["missing"]);
}

#[test]
fn the_acronym_package_declares_its_entries() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\usepackage{acronym}
\begin{document}
\begin{acronym}
\acro{ci}[CI]{continuous integration}
\end{acronym}
\ac{ci}
\end{document}",
    );
    // `\acro` exists only inside the `acronym` environment; pdflatex writes
    // `\newacro{ci}…` and `\acronymused{ci}` to the `.aux`.
    // Read back, `\newacro{ci}` defines `\fn@ci`, which `\ac{ci}` reads.
    use satex::engine::builtins::OccKind;
    assert_eq!(occurrences(&analysis, OccKind::Label), ["ci"]);
    let mut used = occurrences(&analysis, OccKind::Ref);
    used.dedup();
    assert_eq!(used, ["ci"]);
}

#[test]
fn listings_and_minted_keep_their_bodies_out_of_the_analysis() {
    if !installed() {
        return;
    }
    for (package, environment) in [("listings", "lstlisting"), ("minted", "minted")] {
        let source = format!(
            "\\documentclass{{article}}\n\\usepackage{{{package}}}\n\\begin{{document}}\n\
             \\begin{{{environment}}}{}\n\\undefinedinlisting\n\\end{{{environment}}}\n\
             \\label{{after}}\n\\end{{document}}",
            if environment == "minted" { "{text}" } else { "" }
        );
        let analysis = analyze(&source);
        assert!(
            !analysis.facts.expansions.iter().any(|e| analysis.interner.name(e.name) == "undefinedinlisting"),
            "{package}: the body of {environment} is text, not code"
        );
    }
}

#[test]
fn etoolbox_document_hooks_are_the_kernel_hooks() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\usepackage{etoolbox}
\AtEndPreamble{\newcommand{\fromendpreamble}{1}\typeout{mark endpreamble}}
\AtBeginDocument{\newcommand{\frombegin}{2}\typeout{mark begin}}
\AfterPreamble{\newcommand{\fromafterpreamble}{3}\typeout{mark afterpreamble}}
\AfterEndPreamble{\newcommand{\fromafterendpreamble}{4}\typeout{mark afterendpreamble}}
\AtEndDocument{\typeout{mark enddocument}}
\AfterEndDocument{\typeout{mark afterenddocument}}
\begin{document}
\fromendpreamble\frombegin\fromafterpreamble\fromafterendpreamble
\end{document}",
    );
    // etoolbox defines these in terms of `begindocument…` and `enddocument…`
    // from LaTeX 2020-10-01 on, so they run where those hooks run.
    assert_eq!(
        marks(&analysis),
        [
            "mark endpreamble",
            "mark begin",
            "mark afterpreamble",
            "mark afterendpreamble",
            "mark enddocument",
            "mark afterenddocument",
        ]
    );
    for (name, text) in
        [("fromendpreamble", "1"), ("frombegin", "2"), ("fromafterpreamble", "3"), ("fromafterendpreamble", "4")]
    {
        assert_eq!(body(&analysis, name), text, "\\{name}");
    }
    assert!(!codes(&analysis).contains(&"undefined-control-sequence".to_string()));
}

#[test]
fn etoolbox_environment_hooks_are_the_generic_env_hooks() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\usepackage{etoolbox}
\BeforeBeginEnvironment{quote}{\newcommand{\beforequote}{b}\typeout{mark before}}
\AtBeginEnvironment{quote}{\typeout{mark begin}}
\AtEndEnvironment{quote}{\typeout{mark end}}
\AfterEndEnvironment{quote}{\newcommand{\afterquote}{a}\typeout{mark after}}
\begin{document}\begin{quote}x\end{quote}\beforequote\afterquote\end{document}",
    );
    assert_eq!(marks(&analysis), ["mark before", "mark begin", "mark end", "mark after"]);
    // Both hooks run outside the environment's group, so their definitions stay for the body.
    for (name, text) in [("beforequote", "b"), ("afterquote", "a")] {
        assert_eq!(body(&analysis, name), text, "\\{name}");
    }
    assert!(!codes(&analysis).contains(&"undefined-control-sequence".to_string()));
}

#[test]
fn at_end_of_package_runs_when_the_package_it_was_called_in_closes() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\AddToHook{package/color/after}{\typeout{mark after-color}}
\usepackage{color}
\usepackage{graphicx}
\begin{document}\end{document}",
    );
    assert_eq!(marks(&analysis), ["mark after-color"]);
}

#[test]
fn cleveref_and_hyperref_references_are_observed_from_the_names_they_test() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\usepackage{hyperref}
\usepackage{cleveref}
\begin{document}
\section{Intro}\label{sec:intro}
\cref{sec:gone} \Cref{sec:intro} \crefrange{sec:intro}{sec:end}
\autoref{sec:intro} \nameref{sec:missing}
\end{document}",
    );
    // pdflatex, first run: `Reference `⟨key⟩' on page 1 undefined` for
    // exactly these keys.
    let mut refs = occurrences(&analysis, satex::engine::builtins::OccKind::Ref);
    refs.sort();
    refs.dedup();
    assert_eq!(refs, ["sec:end", "sec:gone", "sec:intro", "sec:missing"], "{refs:?}");
}

#[test]
fn cleveref_reads_every_label_of_a_list() {
    if !installed() {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\usepackage{cleveref}
\begin{document}
\cref{a,b}\cref{c}
\end{document}",
    );
    let mut refs = occurrences(&analysis, satex::engine::builtins::OccKind::Ref);
    refs.sort();
    refs.dedup();
    assert_eq!(refs, ["a", "b", "c"], "{refs:?}");
}

/// Biblatex's control file names the databases in `bcf:datasource` alone. Bug pinned: its data model
/// lists the field `library`, and beside a `library.bib` that element was read as a database the document names.
#[test]
fn biblatex_citations_and_resources_are_observed_from_what_it_writes() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-bcf-elements"));
    std::fs::write(dir.join("library.bib"), "").expect("library.bib");
    let source = r"\documentclass{article}
\usepackage[backend=biber]{biblatex}
\addbibresource{refs.bib}
\begin{document}
\autocite{knuth} \parencite[p.~3]{knuth,missing} \textcite{knuth}
\printbibliography
\end{document}";
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::discover(&dir) };
    let analysis = Machine::analyze(source, Some(&dir.join("main.tex")), &cfg);
    use satex::engine::builtins::OccKind;
    // pdflatex writes `\abx@aux@cite{0}{knuth}` and `{0}{missing}` to the
    // `.aux`, and `refs.bib` as the datasource of the `.bcf`.
    let mut cites = occurrences(&analysis, OccKind::Cite);
    cites.sort();
    cites.dedup();
    assert_eq!(cites, ["knuth", "missing"], "{cites:?}");
    assert_eq!(occurrences(&analysis, OccKind::Bibliography), ["refs.bib"]);
}

#[test]
fn acro_acronyms_are_observed_from_what_acro_writes_and_its_errors() {
    if !crate::support::installed_file_has("acro2.sty", "") {
        return;
    }
    let analysis = analyze(
        r"\documentclass{article}
\usepackage{acro}
\DeclareAcronym{ci}{short=CI,long=continuous integration}
\DeclareAcronym{cd}{short=CD,long=continuous delivery}
\begin{document}
\ac{ci} \acs{ci} \acl{xx}
\end{document}",
    );
    use satex::engine::builtins::OccKind;
    // pdflatex writes `\ACRO{recordpage}{ci}…` for each use of `ci` and
    // stops with `Package acro Error: You've requested acronym `xx'`.
    let mut declared = occurrences(&analysis, OccKind::Key);
    declared.sort();
    assert_eq!(declared, ["cd", "ci"]);
    let mut used = occurrences(&analysis, OccKind::KeyUse);
    used.sort();
    used.dedup();
    assert_eq!(used, ["ci", "xx"]);
    let missing: Vec<String> = satex::linter::lint(&analysis)
        .iter()
        .filter(|f| f.get("code").and_then(|c| c.as_str()) == Some("undefined-glossary-entry"))
        .filter_map(|f| f.get("name").and_then(|c| c.as_str()).map(str::to_string))
        .collect();
    assert_eq!(missing, ["xx"]);
}

/// A document on disk, so that `\input` reads real files.
fn analyze_in(dir: &std::path::Path, source: &str) -> Analysis {
    let main = dir.join("doc.tex");
    std::fs::write(&main, source).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    Machine::analyze(source, Some(&main), &cfg)
}

fn loaded(analysis: &Analysis, name: &str) -> bool {
    analysis.facts.loads.iter().any(|load| load.name == name)
}

#[test]
fn a_load_at_the_very_end_of_an_input_file_still_happens() {
    if !installed() {
        return;
    }
    // `\usepackage` and `\documentclass` end in `\@ifnextchar[`, whose `\futurelet` looks past the file's end.
    // tex.web §§ 336-339 end only a scan in progress, so the look-ahead reads on in the file that opened
    // this one. pdflatex loads the package in every shape below: `\meaning\numberwithin` is amsmath's
    // `\protected macro:->\__cmd_start:nNNnnn …`.
    let dir = crate::support::tmp_root().join(format!("satex-endload-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let document = "\\documentclass{article}\n\\input{cfg.tex}\n\\begin{document}\\end{document}\n";
    for (shape, text) in [
        ("the only line of the file", "\\usepackage{amsmath}\n"),
        ("no final newline", "\\usepackage{amsmath}"),
        ("an optional argument", "\\usepackage[intlimits]{amsmath}\n"),
    ] {
        std::fs::write(dir.join("cfg.tex"), text).unwrap();
        let analysis = analyze_in(&dir, document);
        assert!(loaded(&analysis, "amsmath"), "{shape}: {:?}", names(&analysis));
        assert!(defined(&analysis, "numberwithin"), "{shape}: amsmath did not run");
    }
    // A nested `\input` that is itself the last line.
    std::fs::write(dir.join("cfg.tex"), "\\input{deeper.tex}").unwrap();
    std::fs::write(dir.join("deeper.tex"), "\\usepackage{amsmath}").unwrap();
    let analysis = analyze_in(&dir, document);
    assert!(loaded(&analysis, "amsmath"), "nested: {:?}", names(&analysis));
    assert!(defined(&analysis, "numberwithin"), "nested: amsmath did not run");
    // The same for a class, which is what makes the rest of the document
    // readable at all.
    std::fs::write(dir.join("cls.tex"), "\\documentclass{article}").unwrap();
    let analysis = analyze_in(&dir, "\\input{cls.tex}\n\\begin{document}\\end{document}\n");
    assert!(loaded(&analysis, "article"), "class: {:?}", names(&analysis));
    assert!(defined(&analysis, "section"), "class: article did not run");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The names of everything the run loaded, for a failure message.
fn names(analysis: &Analysis) -> Vec<String> {
    analysis.facts.loads.iter().map(|load| load.name.clone()).collect()
}

/// A beamer theme read on its own uses beamer's names: the packages on disk
/// say beamer defines them, so the file is read after it, and says so.
#[test]
fn a_theme_is_read_after_the_class_it_expects() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(
        crate::support::tmp_root().join(format!("satex-expect-theme-{}", std::process::id())),
    );
    let path = dir.join("beamerthemeplain.sty");
    let source =
        "\\mode<presentation>\n\\setbeamertemplate{navigation symbols}{}\n\\usecolortheme{whale}\n\\mode<all>\n";
    std::fs::write(&path, source).unwrap();
    let undefined = |a: &Analysis| {
        a.facts.expansions.iter().filter(|e| e.meaning == satex::analysis::facts::MeaningKind::Undefined).count()
    };
    let cfg = crate::support::config();
    let found = Machine::analyze(source, Some(&path), &cfg);
    assert_eq!(undefined(&found), 0);
    assert!(found.facts.diagnostics.iter().any(|d| d.code == Code::ExpectedLoad && d.message.contains("beamer")));
    let off = Config { load: Load { expect_detect: false, ..cfg.load.clone() }, ..cfg };
    assert!(undefined(&Machine::analyze(source, Some(&path), &off)) > 0);
}

/// The run of the installed package `name` alone, and what it was read after.
#[cfg(test)]
fn alone(name: &str) -> Option<(Analysis, Vec<String>)> {
    let request = crate::support::config().distribution_request();
    let kind = satex::engine::builtins::LoadKind::Package;
    let path =
        satex::engine::loader::Resolver::new(Vec::new(), request).resolve(name, kind, std::path::Path::new("."))?;
    let source = satex::engine::source::decode(&std::fs::read(&path).ok()?);
    let mut cfg = crate::support::config();
    cfg.apply_profile(satex::project::config::Profile::Package).unwrap();
    let analysis = Machine::analyze(&source, Some(&path), &cfg);
    let said = analysis.facts.diagnostics.iter().filter(|d| d.code == Code::ExpectedLoad);
    let said = said.map(|d| d.message.clone()).collect();
    Some((analysis, said))
}

/// The classes `analysis` loaded.
#[cfg(test)]
fn classes(analysis: &Analysis) -> Vec<&str> {
    let class = |l: &&satex::analysis::facts::Load| l.kind == satex::engine::builtins::LoadKind::Class;
    analysis.facts.loads.iter().filter(class).map(|l| l.name.as_str()).collect()
}

/// That a class loads a package is no need of the package: hu-berlin-letter loads fontspec and with it luaotfload,
/// unigrazpub loads doclicense, and fancyslides loads tikz, whose commands tikz-3dplot uses.
#[test]
fn a_package_is_not_read_under_a_class_that_only_loads_it() {
    if !installed() {
        return;
    }
    for name in ["luamplib", "luaotfload", "luakeys", "doclicense", "tikz-3dplot"] {
        let Some((analysis, said)) = alone(name) else { continue };
        assert_eq!(classes(&analysis), ["article"], "{name}: {said:?}");
        match name {
            "tikz-3dplot" => assert!(said.iter().any(|m| m.starts_with("read after tikz,")), "{name}: {said:?}"),
            "doclicense" => assert!(said.is_empty(), "{name}: {said:?}"),
            // `\directlua` is no name a file defines
            _ => assert!(
                said.iter().all(|m| m.starts_with("read with lualatex,")) && !said.is_empty(),
                "{name}: {said:?}"
            ),
        }
    }
}

/// envlab raises an error unless `\makelabels` is defined, and the error names a letter class.
#[test]
fn a_package_that_stops_without_a_class_is_read_under_it() {
    if !installed() {
        return;
    }
    let Some((analysis, said)) = alone("envlab") else { return };
    assert_eq!(classes(&analysis), ["letter"], "{said:?}");
    assert!(said.iter().any(|m| m.contains("raises an error")), "{said:?}");
}

/// A test with an error behind it needs what it tests, and one without does not.
#[test]
fn a_test_needs_a_class_only_where_an_error_follows() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(
        crate::support::tmp_root().join(format!("satex-expect-test-{}", std::process::id())),
    );
    let read = |source: &str| {
        let path = dir.join("needsdemo.sty");
        std::fs::write(&path, source).unwrap();
        Machine::analyze(source, Some(&path), &crate::support::config())
    };
    let error = "\\PackageError{needsdemo}{Load another class}{}";
    let chapters = read(&format!("\\ifx\\chapter\\undefined{error}\\fi\n"));
    assert!(defined(&chapters, "chapter"), "{:?}", classes(&chapters));
    let said = chapters.facts.diagnostics.iter().find(|d| d.code == Code::ExpectedLoad).map(|d| d.message.as_str());
    assert!(said.is_some_and(|m| m.contains("It may also be")), "{said:?}");
    assert_eq!(classes(&read(&format!("\\@ifclassloaded{{memoir}}{{}}{{{error}}}\n"))), ["memoir"]);
    assert_eq!(classes(&read("\\ifx\\chapter\\undefined\\def\\needsdemo{}\\fi\n")), ["article"]);
    assert_eq!(classes(&read("\\@ifclassloaded{memoir}{\\def\\needsdemo{}}{}\n")), ["article"]);
}

/// A package analyzed alone is read as a document loads it (`load.alone`): under a class, by `\usepackage`,
/// before an empty body. Read bare, it ran outside every package, which LaTeX never does: `\ProcessOptions`
/// and `\@currname` had no package (todonotes: `Unknown option \opt@.`), no class set the page (geometry:
/// `\paperwidth (0.0pt) too short`), and expl3 syntax stayed on at the file's end (siunitx: `expl-syntax-left-on`).
/// The file stays the run's own: its definitions are no package's, its findings are reported.
#[test]
fn a_package_alone_is_read_as_a_document_loads_it() {
    if !installed() {
        return;
    }
    let dir =
        crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-alone-{}", std::process::id())));
    let path = dir.join("alonedemo.sty");
    let source = "\\ProvidesExplPackage{alonedemo}{2024-01-01}{1.0}{demo}
\\DeclareOption*{\\PackageWarning{alonedemo}{Unknown~option~`\\CurrentOption'}}
\\ProcessOptions\\relax
\\RequirePackage{geometry}
\\tl_const:Nx \\c__alonedemo_name_tl { \\@currname . \\@currext }
\\cs_new:Npn \\__alonedemo_orphan: { }
";
    std::fs::write(&path, source).unwrap();
    let mut cfg = crate::support::config();
    cfg.apply_profile(satex::project::config::Profile::Package).unwrap();
    let errors = |a: &Analysis| -> Vec<String> {
        let wrong = |r: &&satex::queries::query::Record| {
            r["severity"] == "error" || r["code"] == "expl-syntax-left-on" || r["code"] == "catcode-escapes-group"
        };
        satex::linter::lint(a).iter().filter(wrong).map(|r| format!("{} {}", r["code"], r["message"])).collect()
    };
    let loaded = Machine::analyze(source, Some(&path), &cfg);
    assert_eq!(errors(&loaded), Vec::<String>::new());
    let name = loaded.interner.lookup("c__alonedemo_name_tl").and_then(|s| loaded.env.meaning(s).as_macro().cloned());
    let text = name.map(|m| satex::engine::tex::detokenize(&m.replacement_text, &loaded.interner));
    assert_eq!(text.as_deref(), Some("alonedemo.sty"));
    let own = loaded.facts.defs.iter().find(|d| loaded.interner.name(d.name) == "__alonedemo_orphan:").unwrap();
    assert_eq!((own.package, own.span.file), (None, loaded.main_file));
    // By itself, as before: no document, no package.
    let bare = Config { load: Load { alone: String::new(), ..cfg.load.clone() }, ..cfg };
    assert!(!errors(&Machine::analyze(source, Some(&path), &bare)).is_empty());
}

/// A package using a command it never loads is read again with the package on disk that defines it,
/// found by the names definers define, which the kernel's own definitions are written with (satex finds them itself).
#[test]
fn an_unloaded_package_is_found_by_what_it_defines() {
    if !installed() {
        return;
    }
    let dir = crate::support::tmp_root().join(format!("satex-expect-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("rules.sty");
    let source = "\\ProvidesPackage{rules}\n\\newcommand\\rules{\\toprule\\midrule\\bottomrule}\n\\rules\n";
    std::fs::write(&path, source).unwrap();
    let analysis = Machine::analyze(source, Some(&path), &crate::support::config());
    let loads: Vec<&str> = analysis.facts.loads.iter().map(|l| l.name.as_str()).collect();
    assert!(loads.contains(&"booktabs"), "{loads:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// soul spaces text word by word, reading `\textbackslash` as one token (soul.sty `\SOUL@splittoken`). pdflatex: no error.
#[test]
fn soul_spaces_a_text_with_a_command_in_it() {
    if !crate::support::installed() {
        return;
    }
    crate::support::assert_clean(
        "\\documentclass{article}\\usepackage{soul}\\begin{document}\\so{\\textbackslash ab}\\end{document}",
    );
}

/// Soul sets each word at `\hsize1sp` and takes its lines apart with `\lastbox`, so it needs
/// the word's lines. A named operator is a `\mathop{…}` group, a box like any other (tex.web § 749).
/// pdflatex: no error.
/// Bug: an unknown-size `\mathop{…}` left the word's lines unknown, so soul's `\lastbox` and `\ifdim`
/// parted paths (1.5k forks for one word, "Reconstruction failed" on some), and a thesis line in `\min`
/// hit its step limit.
#[test]
fn soul_underlines_a_named_operator_on_one_path() {
    if !crate::support::installed() {
        return;
    }
    let analysis = crate::support::analyze_latex(
        "\\documentclass{article}\\usepackage{amsmath,soul}\\begin{document}Some \\ul{$\\min$} end.\\end{document}",
    );
    assert_eq!(analysis.forks, 0);
    let raised: Vec<_> = analysis.facts.diagnostics.iter().filter(|d| d.code == Code::RaisedError).collect();
    assert!(raised.is_empty(), "{raised:?}");
}

/// Soul counts a word's lines with `\lastbox`. Math in the word is one `\hbox`, which no line
/// break splits, so the word is one line whatever the formula's size (tex.web § 863). satex need not size
/// a radical or a list: the one line is known. pdflatex: no error.
/// Bug: a formula of unknown size left the word's lines unknown, so every `\lastbox`/`\ifvoid` round parted
/// paths (about 1.5k forks per word).
#[test]
fn soul_underlines_a_formula_it_cannot_size_in_a_few_paths() {
    if !crate::support::installed() {
        return;
    }
    for word in ["$\\sqrt{x}$", "$\\operatorname{argmaximum}_x$", "see $\\sqrt{x}$, then"] {
        let analysis = crate::support::analyze_latex(&format!(
            "\\documentclass{{article}}\\usepackage{{amsmath,soul}}\\begin{{document}}Some \\ul{{{word}}} end.\\end{{document}}"
        ));
        assert!(analysis.forks <= SOUL_FEW_FORKS, "{word}: {} forks", analysis.forks);
        let gaps: Vec<_> = analysis.facts.diagnostics.iter().filter(|d| d.rest().is_some()).collect();
        assert!(gaps.is_empty(), "{word}: {gaps:?}");
    }
}

/// Soul sets each token of a word alone and adds widths until they equal the syllable's
/// (`\ifdim\SOUL@syllwidth=\SOUL@syllgoal`). Both sides hold the formula's width, so the test decides only
/// where that width is a number: a radical is sized as TeX sizes it (tex.web § 737). pdflatex: no error.
/// Bug: `\sqrt` left its formula of unknown size, so the test parted paths at every letter beside it
/// (612 and 1k forks, runs cut short), and "Reconstruction failed" stayed possible.
#[test]
fn soul_underlines_letters_around_a_radical_on_one_path() {
    if !crate::support::installed() {
        return;
    }
    for word in ["abc$\\sqrt{x}$defgh", "a$\\sqrt{x}$b", "$\\sqrt{x}$"] {
        let analysis = crate::support::analyze_latex(&format!(
            "\\documentclass{{article}}\\usepackage{{amsmath,soul}}\\begin{{document}}Some \\ul{{{word}}} end.\\end{{document}}"
        ));
        assert_eq!(analysis.forks, 0, "{word}");
        let raised: Vec<_> = analysis.facts.diagnostics.iter().filter(|d| d.code == Code::RaisedError).collect();
        assert!(raised.is_empty(), "{word}: {raised:?}");
    }
}

/// soul's width test stays undecided once per token and once at the word's end: far below the bug's 1.5k forks.
#[cfg(test)]
const SOUL_FEW_FORKS: u64 = 32;

/// Only a heading is a section: an index or glossary line written onward has no level and is none
/// (`\mark` is a primitive, so an empty level would always find its running head).
#[test]
fn index_and_glossary_lines_are_no_sections() {
    let analysis = crate::support::analyze_latex(
        "\\documentclass{article}\n\\usepackage{makeidx}\\makeindex\n\\usepackage{glossaries}\\makenoidxglossaries\n\\newglossaryentry{tex}{name={TeX},description={a system}}\n\\begin{document}\n\\section{Terms}\n\\gls{tex} and \\index{macro}a macro.\n\\printnoidxglossaries\n\\end{document}\n",
    );
    let sections: Vec<&str> = analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| o.kind == satex::engine::builtins::OccKind::Section)
        .map(|o| o.key.as_str())
        .collect();
    assert!(sections.contains(&"Terms"), "{sections:?}");
    assert!(!sections.contains(&"page"), "{sections:?}");
}

/// The document's findings for `source`, which reads `package` from a tree outside the project, as an installed
/// package is.
fn with_library_package(tag: &str, package: (&str, &str), source: &str) -> Vec<satex::queries::query::Record> {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(tag));
    let (project, library) = (dir.join("project"), dir.join("library/tex/latex").join(package.0));
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&library).unwrap();
    std::fs::write(project.join("latexmkrc"), "ensure_path('TEXINPUTS', '../library//');\n").unwrap();
    std::fs::write(library.join(format!("{}.sty", package.0)), package.1).unwrap();
    let main = project.join("main.tex");
    std::fs::write(&main, source).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(source, Some(&main), &cfg);
    satex::linter::lint(&analysis).into_iter().filter(|r| r["origin"] == "document").collect()
}

/// The one error among `found`: its rule, line and message.
fn only_error(found: &[satex::queries::query::Record]) -> (String, u64, String) {
    let errors: Vec<_> = found.iter().filter(|r| r["severity"] == "error").collect();
    assert_eq!(errors.len(), 1, "{errors:?}");
    let text = |key: &str| errors[0][key].as_str().unwrap_or_default().to_string();
    (text("code"), errors[0]["line"].as_u64().unwrap_or_default(), text("message"))
}

/// The line of `source` that starts with `text`, counted from one.
fn line_of(source: &str, text: &str) -> u64 {
    source.lines().position(|line| line.starts_with(text)).expect("the line") as u64 + 1
}

/// An error is the author's wherever the document's own code caused it. A package loaded by
/// `\AtBeginDocument` code is read while the kernel's `\begin{document}` runs: no line of the document asks for
/// it there, so its load stands in latex.ltx. Bug pinned (hyperref loaded from the hook, nameref's "Sorting rule
/// applied too late"): the error counted as library code's and the list was clean where LaTeX stops. Such a load
/// is none after the preamble either: LaTeX still takes it there.
#[test]
fn an_error_of_a_package_a_hook_loads_stands_at_the_document_s_call() {
    if !installed() || !crate::support::kernel_has("DeclareHookRule") {
        return;
    }
    let package = "\\ProvidesPackage{zzrule}\n\\DeclareHookRule{begindocument}{zzrule}{before}{other}\n";
    let source = "\\documentclass{article}\n\\AtBeginDocument{\\RequirePackage{zzrule}}\n\\begin{document}\nText.\n\\end{document}\n";
    let (code, line, message) = only_error(&with_library_package("hook-load", ("zzrule", package), source));
    assert_eq!((code.as_str(), line), ("raised-error", line_of(source, "\\begin{document}")));
    assert!(message.contains("applied too late"), "{message}");
}

/// LaTeX stops at a missing file whoever asks for it, so a file an installed package needs and the
/// installation lacks is the document's error, at the line that loads the package. Bug pinned (a class whose
/// helper package was not installed): the finding stood in the library file and the list showed no error.
#[test]
fn a_file_a_package_misses_is_missing_at_the_document_s_load() {
    if !installed() {
        return;
    }
    let package = "\\ProvidesPackage{zzneeds}\n\\RequirePackage{zzabsentfromanytree}\n\\def\\zzneeded{}\n";
    let source = "\\documentclass{article}\n\\usepackage{zzneeds}\n\\begin{document}\nText.\n\\end{document}\n";
    let (code, line, message) = only_error(&with_library_package("needs-missing", ("zzneeds", package), source));
    assert_eq!((code.as_str(), line), ("unresolved-file", line_of(source, "\\usepackage")));
    assert!(message.starts_with("reading zzneeds: ") && message.contains("zzabsentfromanytree"), "{message}");
}

/// What `load.expect` reads first is no request the file's text makes, so an error raised in it has no
/// line of the author's to stand at. Bug pinned (a `.dtx` whose detected class needs another engine): the error
/// stood at a line of the document satex makes for a package alone, a file that does not exist.
#[test]
fn an_error_of_what_the_file_expects_is_not_the_file_s() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("expects-missing"));
    let (project, library) = (dir.join("project"), dir.join("library/tex/latex/zzneeds"));
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&library).unwrap();
    std::fs::write(project.join("latexmkrc"), "ensure_path('TEXINPUTS', '../library//');\n").unwrap();
    let package = "\\ProvidesPackage{zzneeds}\n\\RequirePackage{zzabsentfromanytree}\n\\def\\zzneeded{}\n";
    std::fs::write(library.join("zzneeds.sty"), package).unwrap();
    std::fs::write(project.join("mine.sty"), "\\ProvidesPackage{mine}\n\\def\\mine{\\zzneeded}\n").unwrap();
    let out = crate::support::satex()
        .args(["lint", "-f", "mine.sty", "--no-config", "--set", "load.expect=[zzneeds]", "--format", "json"])
        .current_dir(&project)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let found: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("the findings as JSON");
    let made_up: Vec<_> = found.iter().filter(|f| f["file"] != "mine.sty").collect();
    assert!(made_up.is_empty(), "{made_up:?}");
}

/// `expl-syntax-left-on` judges the kernel's own `\ExplSyntaxOn` flag at the run's end. A lone
/// `\catcode`\_=11` leaves `_` a letter without expl3 syntax on, which `catcode-left-changed` already reports. Bug
/// pinned: the rule read the catcode of `_` and blamed `\ExplSyntaxOn` for it.
#[test]
fn a_lone_underscore_catcode_is_no_expl_syntax() {
    let run = |body: &str| {
        let analysis = analyze(&format!("\\documentclass{{article}}\n{body}\n\\begin{{document}}x\\end{{document}}"));
        let findings = satex::linter::lint(&analysis);
        findings.iter().filter_map(|f| f["code"].as_str().map(str::to_string)).collect::<Vec<_>>()
    };
    assert!(!run("\\catcode`\\_=11").contains(&"expl-syntax-left-on".to_string()));
    assert!(run("\\ExplSyntaxOn").contains(&"expl-syntax-left-on".to_string()));
    assert!(!run("\\ExplSyntaxOn\\ExplSyntaxOff").contains(&"expl-syntax-left-on".to_string()));
}

/// A `\span` puts nothing on its cell's list, so a rule row (`\multispan…\unskip\leaders\hrule`) is as
/// wide as its glue, and longtable reads its column widths off the chunk's last row.
///
/// Bug: an item of unknown kind stood for the `\span`, the `\unskip` made the cell's width unknown, and longtable's
/// saved row ran as unknown text: "floats and marginpars not allowed in a longtable" on a correct table.
#[test]
fn a_rule_row_leaves_the_widths_of_a_longtable_known() {
    if !installed() {
        return;
    }
    let source = "\\documentclass{article}\n\\usepackage{booktabs,longtable}\n\\begin{document}\n\
                  \\begin{longtable}{lrr} G & N & S \\\\ \\endhead \\midrule \\endfoot \\bottomrule \\endlastfoot \
                  S & 98 & 0 \\\\ \\end{longtable}\n\\end{document}\n";
    let analysis = analyze(source);
    let raised: Vec<_> = analysis.facts.diagnostics.iter().filter(|d| d.code == Code::RaisedError).collect();
    assert!(raised.is_empty(), "{raised:?}");
}
