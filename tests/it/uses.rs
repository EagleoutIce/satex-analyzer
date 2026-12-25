//! A use is what the run saw it do: the occurrence it made, the argument that spells its key, the text it set.
//! A wrapper or an alias of a command is then the command, and text a conditional skips is no use at all.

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
    analysis.facts.diagnostics.iter().filter(|d| d.code == "file-not-read").count()
}

const CHAPTER: (&str, &[u8]) = ("ch2.tex", b"\\def\\inch{3}\n");

/// Intuition: a file is unread only if some run would read it. `\iffalse\input{ch2}\fi` reads nothing in TeX, and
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

/// Intuition: where a run stops, the text it never came to still names files, and the coverage claim must count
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

/// Intuition: a reference by number is one whatever spells it: starred, with a space before its argument, or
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

/// Intuition: a label without a number is a problem for the references that would print the number, not for one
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

/// Intuition: an author's name typed before a citation is hand-written whatever command cites. Bug pinned: the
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

/// Intuition: a rule across a table is what the run set there, so a command of the document that sets `\hline`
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

/// Intuition: a tie belongs before a reference, and a command is a reference by what it does. Bug pinned: a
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

/// Intuition: the argument an occurrence's key was read from is where the document's text spells it, at the call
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

/// Intuition: which rules booktabs replaces is a convention of the document, not a list of names in the program:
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

/// Intuition: how often a word must stand before references to name their kind is the document's convention
/// (`conventions.ties.learned`): a word seen less often is a word of the sentence, and the reference after it bare.
#[test]
fn how_often_a_tied_word_names_a_kind_is_a_setting() {
    let source = "\\documentclass{article}\n\\usepackage[ngerman]{babel}\n\\begin{document}\n\\section{A}\\label{a}\n\
                  Siehe Abschnitt~\\ref{a} und Abschnitt \\ref{a}.\n\\end{document}\n";
    let Some(learned) = run("learned", source) else { return };
    assert_eq!(found(&learned, "bare-reference"), 0);
    let mut stricter = config();
    stricter.conventions.ties.learned += 1;
    let stricter = run_with("learned-more", source, &[], stricter).unwrap();
    assert_eq!(found(&stricter, "bare-reference"), source.matches("\\ref").count());
}
