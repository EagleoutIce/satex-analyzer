//! A use is what the run saw it do: the occurrence it made, the argument that spells its key, the text it set.
//! A wrapper or an alias of a command is then the command, and text a conditional skips is no use at all.

use satex::analysis::facts::Code;
use satex::analysis::machine::{Analysis, Machine};
use satex::engine::builtins::OccKind;
use satex::project::config::{Config, Load};

/// `source` as `doc.tex` in a fresh directory beside `files`, run with the installed kernel under `cfg`.
/// `None` without a TeX installation.
fn run_with(name: &str, source: &str, files: &[(&str, &[u8])], cfg: Config) -> Option<Analysis> {
    if !crate::support::installed() {
        return None;
    }
    let dir = crate::support::tmp_root().join(format!("satex-uses-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (file, bytes) in files {
        std::fs::write(dir.join(file), bytes).unwrap();
    }
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).unwrap();
    Some(Machine::analyze(source, Some(&path), &cfg))
}

fn config() -> Config {
    Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() }
}

fn run(name: &str, source: &str) -> Option<Analysis> {
    run_with(name, source, &[], config())
}

/// How many findings of `code` the lints have.
fn found(analysis: &Analysis, code: &str) -> usize {
    satex::linter::lint(analysis).iter().filter(|r| r["code"] == code).count()
}

fn unread(analysis: &Analysis) -> usize {
    analysis.facts.diagnostics.iter().filter(|d| d.code == Code::FileNotRead).count()
}

const CHAPTER: (&str, &[u8]) = ("ch2.tex", b"\\def\\inch{3}\n");

/// A file is unread only if some run would read it. `\iffalse\input{ch2}\fi` reads nothing in TeX, and
/// the same holds whatever the command is called. Bug pinned: a text scan for `\input{` reported the skipped
/// file in a document without `\end{document}`, and did so only under the name `\input`.
#[test]
fn an_input_a_conditional_skips_is_not_unread() {
    for (name, call) in [("skipped", "\\input"), ("skipped-alias", "\\myinput")] {
        let source = format!(
            "\\documentclass{{article}}\n\\let\\myinput\\input\n\\begin{{document}}\n\\iffalse{call}{{ch2}}\\fi\nx\n"
        );
        let Some(analysis) = run_with(name, &source, &[CHAPTER], config()) else { return };
        assert_eq!(
            unread(&analysis),
            0,
            "{call}: {:?}",
            analysis.facts.diagnostics.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
        assert!(analysis.facts.unread.is_empty(), "{call}");
    }
}

/// Where a run stops, the text it never came to still names files, and the coverage claim must count
/// them: by the commands the run knows to read a file, under any name they were given, and by those
/// `lints.early.inputs` lists. Bug pinned: an alias made with `\let` was invisible, and the setting was not read.
#[test]
fn text_a_stopped_run_never_reached_names_its_inputs() {
    // TeX gives up in the endless `\spin`, and reads nothing after it.
    let source = |call: &str| {
        format!(
            "\\documentclass{{article}}\n\\let\\myinput\\input\n\\begin{{document}}\n\\def\\spin{{\\spin x}}\\spin\n{call}{{ch2}}\n\\end{{document}}\n"
        )
    };
    for (name, call, said) in [("cut", "\\input", 1), ("cut-alias", "\\myinput", 1), ("cut-other", "\\chapterfile", 0)]
    {
        let Some(analysis) = run_with(name, &source(call), &[CHAPTER], config()) else { return };
        assert_eq!(unread(&analysis), said, "{call}");
    }
    let mut listed = config();
    listed.lints.early.inputs.push("chapterfile".to_string());
    let analysis = run_with("cut-listed", &source("\\chapterfile"), &[CHAPTER], listed).unwrap();
    assert_eq!(unread(&analysis), 1, "a listed command reads its file");
}

/// Preamble-only commands all mean `\@notprerr` after the preamble. Bug pinned: one of them that had read a file made
/// all of them readers, `\addbibresource` too, and the unread database withheld every finding about citations.
#[test]
fn a_switched_off_command_is_no_other_name_of_one_that_read() {
    for (name, off) in [
        ("preamble-only", "\\@onlypreamble\\load\\@onlypreamble\\data"),
        ("relaxed", "\\let\\load\\relax\\let\\data\\relax"),
    ] {
        let source = format!(
            "\\documentclass{{article}}\n\\makeatletter\n\\def\\load#1{{\\input{{#1}}}}\\def\\data#1{{}}\n\\load{{ch2}}\\data{{refs.bib}}\n\
             {off}\n\\begin{{document}}\nx\n"
        );
        let Some(analysis) = run_with(name, &source, &[CHAPTER, ("refs.bib", b"")], config()) else { return };
        assert_eq!(unread(&analysis), 0, "{name}");
    }
}

/// A name in text the run never reached reads a file if it means what a command meant when it did, not by what a
/// command of that history means by now. TeX gives up in `\spin`.
#[test]
fn a_reader_is_told_by_what_it_meant_when_it_read() {
    let cut = "\\def\\spin{\\spin x}\\spin\n";
    for (name, before, call, said) in [
        // what read once reads no more
        ("gone", "\\def\\load#1{\\input{#1}}\\load{setup}\\let\\load\\relax\n", "\\load{ch2}", 0),
        // the other way round: the reader was changed, a name kept what it meant
        ("kept", "\\let\\myinput\\input\\myinput{setup}\\def\\myinput{}\\let\\other\\input\n", "\\other{ch2}", 1),
    ] {
        let source =
            format!("\\documentclass{{article}}\n\\begin{{document}}\n{before}{cut}{call}\n\\end{{document}}\n");
        let files = [CHAPTER, ("setup.tex", b"".as_slice())];
        let Some(analysis) = run_with(name, &source, &files, config()) else { return };
        assert_eq!(unread(&analysis), said, "{name}");
    }
}

/// A reader met on one path of an undecided conditional only is a reader after it.
#[test]
fn a_reader_met_on_the_second_path_is_one_after_the_join() {
    // `\spin` is widened, so the check runs; no call of `\never` is made, so `ch2` stays unread
    let source = "\\documentclass{article}\n\\def\\load#1{\\input{#1}}\n\\def\\never{\\load{ch2}}\n\\begin{document}\n\
                  \\ifodd\\pdfuniformdeviate100 x\\else\\load{setup}\\fi\n\\def\\spin{\\spin x}\\spin\n\\end{document}\n";
    let files = [CHAPTER, ("setup.tex", b"".as_slice())];
    let Some(analysis) = run_with("second-path", source, &files, config()) else { return };
    assert_eq!(unread(&analysis), 1);
}

/// A reference by number is one whatever spells it: starred, with a space before its argument, or
/// through a command of the document. The rules about the word before it must see them all alike, and must leave
/// alone a reference that prints something else (a page, a name of its own). Bug pinned: only the exact text
/// `\ref{` was a reference, so `\ref*{…}`, `\ref {…}` and a wrapper lost both findings.
#[test]
fn a_reference_by_number_is_one_under_any_spelling() {
    let head = "\\documentclass{article}\n\\usepackage{hyperref}\n\\newcommand\\rf[1]{\\ref{#1}}\n\\begin{document}\n\
                \\section{One}\\label{sec:one}\n\\newpage\nSome text here. As shown in";
    let tail = ", the result holds for all inputs.\n\\end{document}\n";
    for (name, call, hits) in [
        ("plain", "\\ref{sec:one}", 1),
        ("starred", "\\ref*{sec:one}", 1),
        ("spaced", "\\ref {sec:one}", 1),
        ("wrapped", "\\rf{sec:one}", 1),
        ("named", "\\autoref{sec:one}", 0),
        ("page", "\\pageref{sec:one}", 0),
    ] {
        // a wrong name is the one fault of a reference that has it: no finding says it has none
        for (word, expected) in [(" Figure~", (hits, 0)), ("~", (0, hits))] {
            let Some(analysis) = run(name, &format!("{head}{word}{call}{tail}")) else { return };
            let got = (found(&analysis, "reference-name-mismatch"), found(&analysis, "bare-reference"));
            assert_eq!(got, expected, "{word}{call}");
        }
    }
}

/// A theorem-like environment prints the name the document gave it, so its bare number says too little,
/// whatever the environment is called. A list item has no such name. Fault pinned: every counter whose name starts
/// with `enum` was taken for a list's.
#[test]
fn a_theorem_is_no_list_item_whatever_its_name() {
    for (name, kind) in [("lemma", "lemma"), ("enumeration", "enumeration"), ("item", "enumerate")] {
        let new = if kind == "enumerate" { "" } else { &format!("\\newtheorem{{{kind}}}{{Name}}\n") };
        let item = if kind == "enumerate" { "\\item" } else { "" };
        let source = format!(
            "\\documentclass{{article}}\n{new}\\begin{{document}}\n\\begin{{{kind}}}{item}\\label{{a}} Text.\\end{{{kind}}}\n\\newpage\nWe use~\\ref{{a}} here.\n\\end{{document}}\n"
        );
        let Some(analysis) = run(name, &source) else { return };
        assert_eq!(found(&analysis, "bare-reference"), usize::from(kind != "enumerate"), "{kind}");
    }
}

/// What goes into the table of contents with a number is a heading, so its bare number says too little.
/// Fault pinned: only LaTeX's seven units were headings, not one the document makes.
#[test]
fn a_heading_of_the_document_is_a_heading() {
    let new = "\\newcounter{unit}\n\\newcommand\\unit[1]{\\par\\refstepcounter{unit}\\addcontentsline{toc}{unit}{\\protect\\numberline{\\theunit}#1}\\textbf{#1}\\par}\n";
    for (name, toc, hits) in [("unit", true, 1), ("counter", false, 0)] {
        let new = if toc {
            new.to_string()
        } else {
            new.replace("\\addcontentsline{toc}{unit}", "\\csname @gobble\\endcsname")
        };
        let source = format!(
            "\\documentclass{{article}}\n{new}\\begin{{document}}\n\\unit{{First}}\\label{{a}}\nText.\n\\newpage\nWe use~\\ref{{a}} here.\n\\end{{document}}\n"
        );
        let Some(analysis) = run(name, &source) else { return };
        assert_eq!(found(&analysis, "bare-reference"), hits, "{name}");
    }
}

/// A label without a number is a problem for the references that would print the number, not for one
/// that prints the page, under whatever name. Bug pinned: the rule read the command's name off the source, so a
/// `\pageref` wrapper counted as printing the (empty) number.
#[test]
fn a_page_reference_through_a_wrapper_prints_no_number() {
    let doc = |call: &str| {
        format!(
            "\\documentclass{{article}}\n\\newcommand\\pg[1]{{\\pageref{{#1}}}}\n\\newcommand\\rf[1]{{\\ref{{#1}}}}\n\\begin{{document}}\n\\label{{a}}\nPage {call}.\n\\end{{document}}\n"
        )
    };
    for (name, call, hits) in
        [("pageref", "\\pageref{a}", 0), ("pg", "\\pg{a}", 0), ("ref", "\\ref{a}", 1), ("rf", "\\rf{a}", 1)]
    {
        let Some(analysis) = run(name, &doc(call)) else { return };
        assert_eq!(found(&analysis, "unnumbered-label"), hits, "{call}");
    }
}

/// An author's name typed before a citation is hand-written whatever command cites. Bug pinned: the
/// rule accepted four spelled command names, so a document's own `\mycite` lost the finding.
#[test]
fn an_author_typed_before_a_wrapped_citation_is_reported() {
    let bib: (&str, &[u8]) =
        ("refs.bib", b"@book{knuth, author = {Donald E. Knuth}, title = {The TeXbook}, year = 1984}\n");
    let doc = |call: &str| {
        format!(
            "\\documentclass{{article}}\n\\usepackage{{natbib}}\n\\newcommand\\mycite[1]{{\\cite{{#1}}}}\n\\begin{{document}}\nAs Knuth~{call}{{knuth}} showed.\n\\bibliographystyle{{plain}}\n\\bibliography{{refs}}\n\\end{{document}}\n"
        )
    };
    for (name, call, hits) in [("cite", "\\cite", 1), ("mycite", "\\mycite", 1), ("citet", "\\citet", 0)] {
        let Some(analysis) = run_with(name, &doc(call), &[bib], config()) else { return };
        assert_eq!(found(&analysis, "hand-written-author"), hits, "{call}");
    }
}

/// A rule across a table is what the run set there, so a command of the document that sets `\hline`
/// is the same rule. Bug pinned: the table reader knew rules by seven names, read `\rl` as a cell's text and
/// lost the finding.
#[test]
fn a_rule_through_a_wrapper_is_a_rule() {
    let rows = "a & b \\\\\nc & d \\\\\ne & f \\\\\ng & h \\\\\ni & j \\\\\nk & l \\\\\n";
    let doc = |rule: &str| {
        format!(
            "\\documentclass{{article}}\n\\newcommand\\rl{{\\hline}}\n\\let\\hl\\hline\n\\begin{{document}}\n\\begin{{tabular}}{{ll}}\n{rule}\n{rows}{rule}\n\\end{{tabular}}\n\\end{{document}}\n"
        )
    };
    for (name, rule) in [("hline", "\\hline"), ("wrapped", "\\rl"), ("alias", "\\hl")] {
        let Some(analysis) = run(name, &doc(rule)) else { return };
        assert_eq!(found(&analysis, "table-rules"), 1, "{rule}");
    }
}

/// A tie belongs before a reference, and a command is a reference by what it does. Bug pinned: a
/// document that redefines `\ref` to print plain text was told to tie it.
#[test]
fn a_name_redefined_to_plain_text_is_no_reference() {
    let doc = |preamble: &str| {
        format!(
            "\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\n\\section{{A}}\\label{{sec:a}}\nSee \\ref{{sec:a}}.\n\\end{{document}}\n"
        )
    };
    let Some(plain) = run("ref-kept", &doc("")) else { return };
    assert_eq!(found(&plain, "missing-nonbreaking-space"), 1);
    let redefined = run("ref-redefined", &doc("\\renewcommand\\ref[1]{[#1]}")).unwrap();
    assert_eq!(found(&redefined, "missing-nonbreaking-space"), 0);
}

/// The argument an occurrence's key was read from is where the document's text spells it, at the call
/// that made it, also through a wrapper, in a list and inside another command's argument. Every rewrite of a
/// call rests on this place.
#[test]
fn an_occurrence_knows_where_its_key_stands() {
    let source = "\\documentclass{article}\n\\newcommand\\rf[1]{\\ref{#1}}\n\\begin{document}\n\\section{A}\\label{sec:a}\n\
                  See \\rf{sec:a} and \\textbf{x \\ref {sec:a}}.\n\\end{document}\n";
    let Some(analysis) = run("arg", source) else { return };
    let line = source.lines().find(|l| l.starts_with("See ")).unwrap();
    let mut args: Vec<(u32, u32)> = (analysis.facts.occurrences.iter())
        .filter(|o| o.kind == OccKind::Ref)
        .filter_map(|o| o.arg.map(|(at, close)| (at.col, close.col)))
        .collect();
    args.sort_unstable();
    args.dedup();
    let spelled: Vec<&str> = args.iter().map(|&(at, close)| &line[at as usize - 1..close as usize]).collect();
    assert_eq!(spelled, ["sec:a}", "sec:a}"], "{args:?}");
    let label = analysis.facts.occurrences.iter().find(|o| o.kind == OccKind::Label).and_then(|o| o.arg);
    assert!(label.is_some_and(|(at, close)| at.line == 4 && close.col > at.col), "{label:?}");
}

/// Which rules booktabs replaces is a convention of the document, not a list of names in the program:
/// a rule of the document's own making is left alone until `conventions.tables.plain_rules` names it.
#[test]
fn the_plain_rules_of_a_table_are_a_setting() {
    let rows = "a & b \\\\\nc & d \\\\\ne & f \\\\\ng & h \\\\\ni & j \\\\\nk & l \\\\\n";
    let source = format!(
        "\\documentclass{{article}}\n\\newcommand\\across{{\\noalign{{\\hrule}}}}\n\\begin{{document}}\n\\begin{{tabular}}{{ll}}\n\\across\n{rows}\\across\n\\end{{tabular}}\n\\end{{document}}\n"
    );
    let Some(own) = run("own-rule", &source) else { return };
    assert_eq!(found(&own, "table-rules"), 0);
    let mut listed = config();
    listed.conventions.tables.plain_rules.push("\\across".to_string());
    let listed = run_with("listed-rule", &source, &[], listed).unwrap();
    assert_eq!(found(&listed, "table-rules"), 1);
}

/// How often a word must stand before references to name their kind is the document's convention
/// (`conventions.ties.learned`): a word seen less often is a word of the sentence, and the reference after it bare.
/// The reference tied to a capitalized word amid the sentence is named by any count: a noun in every language.
#[test]
fn how_often_a_tied_word_names_a_kind_is_a_setting() {
    let source = "\\documentclass{article}\n\\usepackage[ngerman]{babel}\n\\begin{document}\n\\section{A}\\label{a}\n\
                  Siehe Abschnitt~\\ref{a} und Abschnitt \\ref{a}.\n\\end{document}\n";
    let Some(learned) = run("learned", source) else { return };
    assert_eq!(found(&learned, "bare-reference"), 0);
    let mut stricter = config();
    stricter.conventions.ties.learned += 1;
    let stricter = run_with("learned-more", source, &[], stricter).unwrap();
    assert_eq!(found(&stricter, "bare-reference"), 1);
}

/// Kpathsea finds `x.tex` or `x` itself for `\input{x}`, as LaTeX's `File `appendix.tex' not found` says
/// next to an installed `appendix.sty`. Bug pinned: the package was read as the document's text, and 36 errors of
/// package code met in a paragraph hid the one missing file.
#[test]
fn an_input_never_reads_a_package_of_its_name() {
    let source = "\\documentclass{article}\n\\begin{document}\n\\input{appendix}\n\\end{document}\n";
    assert!(crate::support::engine_says(source, "File `appendix.tex' not found"));
    let codes = |files: &[(&str, &[u8])]| {
        let analysis = run_with("input-sty", source, files, config())?;
        let records = satex::linter::lint_document(&analysis);
        Some(records.iter().map(|r| r["code"].as_str().unwrap_or_default().to_string()).collect::<Vec<_>>())
    };
    const TEXT: &[u8] = b"A note.\n";
    let Some(missing) = codes(&[("appendix.sty", b"\\ProvidesPackage{appendix}\n\\RequirePackage{array}\n")]) else {
        return;
    };
    let missing: Vec<&str> = missing.iter().map(String::as_str).filter(|c| *c != "analysis-imprecision").collect();
    assert_eq!(missing, ["unresolved-file"], "beside the document or installed, a package is no input");
    for name in ["appendix.tex", "appendix"] {
        assert_eq!(codes(&[(name, TEXT)]), Some(Vec::new()), "{name}");
    }
}

/// A file the document inputs and no folder holds is a part of the document the run lacks, whichever
/// command names it. Its run is not the whole document's, though it goes on to the end. A file only tested for is no
/// part. Bug pinned: `satex lint` ended with "complete: the run reached the end" after a missing chapter.
#[test]
fn a_missing_input_leaves_the_run_incomplete() {
    let part: (&str, &[u8]) = ("part.tex", b"A note.\n");
    for (name, call, lacks) in [
        ("lacks-input", "\\input{part}", true),
        ("lacks-primitive", "\\csname @@input\\endcsname part.tex ", true),
        ("lacks-include", "\\include{part}", true),
        ("lacks-tested", "\\InputIfFileExists{part}{}{}", false),
    ] {
        let source = format!("\\documentclass{{article}}\n\\begin{{document}}\nText.\n{call}\n\\end{{document}}\n");
        let said = |files: &[(&str, &[u8])]| {
            Some(satex::cli::render::incomplete(&run_with(name, &source, files, config())?, 0))
        };
        let Some(alone) = said(&[]) else { return };
        assert_eq!(alone, lacks.then(|| "1 file not read (part.tex)".to_string()), "{call}");
        assert_eq!(said(&[part]), Some(None), "{call} with its file");
    }
}

/// Who reads "a file is missing" asks which. Without `\\begin{document}` LaTeX's `\\end{document}` reads the
/// `.aux` nobody wrote, from the kernel, so no finding of the document names it. Bug pinned: the verdict gave a number.
#[test]
fn the_verdict_names_a_file_only_the_kernel_asks_for() {
    let source = "\\documentclass{article}\n\\section{Plan}\n\\end{document}\n";
    let Some(analysis) = run_with("kernel-asks", source, &[], config()) else { return };
    let said = satex::cli::render::incomplete(&analysis, 0).unwrap_or_default();
    assert!(said.contains(".aux"), "{said}");
}

/// A file is on the disk or it is not, whatever an earlier missing file would have defined. Each missing
/// input is an error of its own. Bug pinned: the gap the first one leaves made a mere suggestion of the second.
#[test]
fn every_missing_input_is_an_error() {
    let source = "\\documentclass{article}\n\\begin{document}\n\\input{one}\n\\input{two}\n\\end{document}\n";
    let Some(analysis) = run_with("two-missing", source, &[], config()) else { return };
    let records = satex::linter::lint(&analysis);
    let missing = records.iter().filter(|r| r["code"] == "unresolved-file");
    let said: Vec<_> = missing.map(|r| (r["line"].as_u64(), r["severity"].as_str())).collect();
    assert_eq!(said, [(Some(3), Some("error")), (Some(4), Some("error"))]);
}

/// "never used", "never cited" and "not defined" are claims about the whole document. A part that was not
/// found may hold the use, so the claim is a precision note that names the part, and nothing offers to delete what
/// the part needs. Each row's part takes the finding back when it is there, so a claim without it is a guess.
/// Bug pinned: `knuth84` "is never cited", with a fix that deletes it, while the chapter citing it was missing.
#[test]
fn nothing_is_absent_while_a_part_is_missing() {
    const BIB: (&str, &[u8]) =
        ("refs.bib", b"@book{knuth84, author = {D. Knuth}, title = {T}, publisher = {P}, year = 1984}\n");
    const NAMES: (&str, &[u8]) = ("names.tex", b"\\newcommand\\one{1}\n\\newcommand\\two{2}\n");
    const RC: (&str, &[u8]) = ("latexmkrc", b"$bibtex_use = 2;\n");
    const LIST: &str = "\\begin{thebibliography}{9}\\bibitem{k} K.\\end{thebibliography}\n";
    // code, preamble, body with `@` where the part is read, the part, files beside
    let rows: [(&str, &str, &str, &str, &[(&str, &[u8])]); 11] = [
        (
            "uncited-bibliography-entry",
            "",
            "@\\bibliographystyle{plain}\\bibliography{refs}",
            "\\cite{knuth84}",
            &[BIB],
        ),
        ("missing-bibliography", "", "\\cite{k}\n@", LIST, &[]),
        (
            "undefined-citation",
            "",
            "\\cite{k}\n@\\begin{thebibliography}{9}\\bibitem{j} J.\\end{thebibliography}",
            LIST,
            &[],
        ),
        (
            "unused-bibitem",
            "",
            &format!("\\cite{{j}}\n@{}", LIST.replace("\\bibitem{k}", "\\bibitem{j} J.\\bibitem{k}")),
            "\\cite{k}",
            &[],
        ),
        ("unused-label", "", "\\section{A}\\label{sec:a}\n@", "\\ref{sec:a}", &[]),
        ("undefined-reference", "", "\\ref{sec:p}\n@", "\\section{P}\\label{sec:p}", &[]),
        ("unused-definition", "\\newcommand\\mine{x}", "@", "\\mine", &[]),
        ("unused-definition", "\\input{names}", "@", "\\one\\two", &[NAMES]),
        ("dead-definition", "", "\\def\\mine{x}\n@\n\\def\\mine{y}\\mine", "\\mine", &[]),
        ("unused-color", "\\usepackage{xcolor}\\definecolor{mine}{rgb}{1,0,0}", "@", "\\textcolor{mine}{x}", &[]),
        ("build-bibliography-unneeded", "", "@", "\\bibliography{refs}", &[RC]),
    ];
    for (i, (code, preamble, body, part, files)) in rows.into_iter().enumerate() {
        let claims = |call: &str, held: bool| {
            let body = body.replace('@', call);
            let source = format!(
                "\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\nText.\n{body}\n\\end{{document}}\n"
            );
            let mut files = files.to_vec();
            files.extend(held.then_some(("part.tex", part.as_bytes())));
            let analysis = run_with(&format!("absent-{i}"), &source, &files, config())?;
            let records = satex::linter::lint(&analysis);
            Some(records.into_iter().filter(|r| r["code"] == code && !r.contains_key("suppressed")).collect::<Vec<_>>())
        };
        let Some(claimed) = claims("", false) else { return };
        assert!(
            claimed.iter().any(|r| r["category"] != "precision"),
            "{code} says so of the whole document: {claimed:?}"
        );
        for call in ["\\input{part}", "\\include{part}"] {
            let held = claims(call, true).unwrap();
            assert!(held.len() < claimed.len(), "{code}: {call} takes it back: {held:?}");
            for r in claims(call, false).unwrap() {
                assert!(
                    r["category"] == "precision" && r["fix"].is_null() && !r.contains_key("edits"),
                    "{call}: {r:?}"
                );
                let said = r["message"].as_str().unwrap_or_default();
                assert!(said.contains("`part.tex` was not found"), "{code} names the part: {said}");
            }
        }
    }
}

/// A file nobody read may have selected a font and set any length, so both are open after it, until the document
/// sets them. pdflatex with article shows `\hsize` 345pt and `\OT1/cmr/m/n/10` in the preamble.
/// Bug pinned: with the class not read, or an input missing, `\nullfont` and the kernel's lengths were certain, and
/// text set there was said to be lost.
#[test]
fn a_file_not_read_leaves_the_font_and_the_lengths_open() {
    let shown = "{[\\the\\hsize][\\the\\parindent][\\fontname\\font][\\the\\fontdimen6\\font]}";
    let rows = [
        ("class", "\\documentclass{article}", false),
        ("package", "\\documentclass{article}\\usepackage{nosuch}", true),
        ("input", "\\input{nosuch}", true),
    ];
    for (tag, load, classes) in rows {
        let source = format!("{load}\n\\edef\\before{shown}\n\\setbox0\\hbox{{A}}\\hsize=3cm \\edef\\after{shown}\n");
        let mut cfg = config();
        cfg.load.classes = classes;
        let Some(analysis) = run_with(&format!("open-{tag}"), &source, &[], cfg) else { return };
        assert_eq!(found(&analysis, "missing-character"), 0, "{tag}: {:?}", analysis.facts.diagnostics);
        let [before, after] = ["before", "after"].map(|name| crate::support::last_body(&analysis, name));
        assert!(before.starts_with('['), "{tag}: {before}");
        for known in ["nullfont", "0.0pt", "345.0pt", "15.0pt", "cmr10"] {
            assert!(!before.contains(known), "{tag}: {before} holds no {known}");
        }
        assert!(after.starts_with("[85.35826pt]"), "{tag}: a length set later is known: {after}");
    }
}

/// A float of a `\newfloat` kind is a float as `figure` is: a reference that names it wrongly is reported.
#[test]
fn a_new_float_kind_is_compared_like_a_figure() {
    for (name, word, hits) in [("wrong", "Table", 1), ("right", "Program", 0)] {
        let source = format!(
            "\\documentclass{{article}}\n\\usepackage{{float}}\n\\newfloat{{program}}{{tbp}}{{lop}}\n\
             \\floatname{{program}}{{Program}}\n\
             \\begin{{document}}\n\\begin{{program}}x\\caption{{One}}\\label{{p}}\\end{{program}}\n\
             See {word}~\\ref{{p}}.\n\\end{{document}}\n"
        );
        let Some(analysis) = run(&format!("newfloat-{name}"), &source) else { return };
        assert_eq!(found(&analysis, "reference-name-mismatch"), hits, "{word}");
    }
}
