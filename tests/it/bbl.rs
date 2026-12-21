//! satex's own `.bbl` (it never reads the one BibTeX or biber wrote) against theirs: the texts are
//! `pdftotext` of pdflatex's PDF after `bibtex` (BibTeX 0.99d) or `biber` (2.21) on the same database.

/// The paragraphs `satex query typeset` shows for `doc` beside `refs.bib` = `bib`, spaces collapsed.
fn typeset(tag: &str, doc: &str, bib: &str) -> Vec<String> {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-bbl-{tag}")));
    std::fs::write(dir.join("main.tex"), doc).unwrap();
    std::fs::write(dir.join("refs.bib"), bib).unwrap();
    let args = ["query", "typeset", "--format", "json", "-f", "main.tex"];
    let out = crate::support::satex().args(args).current_dir(&dir).output().unwrap();
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    let paragraphs = rows.iter().filter(|r| r["kind"] == "paragraph");
    let text = |r: &serde_json::Value| r["detail"].as_str().unwrap().replace('·', "");
    paragraphs.map(|r| text(r).split_whitespace().collect::<Vec<_>>().join(" ")).collect()
}

fn bibtex(cites: &str, style: &str) -> String {
    format!(
        "\\documentclass{{article}}\n\\begin{{document}}\n{cites}.\n\\bibliographystyle{{{style}}}\n\\bibliography{{refs}}\n\\end{{document}}\n"
    )
}

fn biber(cites: &str, style: &str) -> String {
    format!(
        "\\documentclass{{article}}\n\\usepackage[backend=biber,style={style}]{{biblatex}}\n\\addbibresource{{refs.bib}}\n\\begin{{document}}\n{cites}.\n\\printbibliography\n\\end{{document}}\n"
    )
}

const THREE: &str = "@book{knuth, author={Donald Knuth}, title={The TeXbook}, year={1984}, publisher={AW}}\n\
                     @article{lamport, author={Leslie Lamport}, title={LaTeX}, journal={J}, year={1986}}\n\
                     @misc{other, author={A. Other}, title={Other}, year={2000}}\n";

/// Intuition: `plain.bst` has a `SORT`, so its list runs by author whatever the citation order, and
/// its `format.title` sets an article's title in sentence case (`"t" change.case$`), a book's not.
/// `unsrt.bst` sorts nothing. Pins `[1] [2] [3]` and `LaTeX` where BibTeX gives `[3] [2] [1]`, `Latex`.
#[test]
fn a_sorting_style_sorts_and_sets_titles_as_it_says() {
    if !crate::support::installed() {
        return;
    }
    let cites = "\\cite{other} \\cite{lamport} \\cite{knuth}";
    let got = typeset("plain", &bibtex(cites, "plain"), THREE);
    assert_eq!(got[0], "[3] [2] [1].", "{got:?}");
    assert!(got[2].starts_with("[1] Donald Knuth. The TeXbook."), "{got:?}");
    assert!(got[3].starts_with("[2] Leslie Lamport. Latex."), "{got:?}");
    assert!(got[4].starts_with("[3] A. Other. Other"), "{got:?}");
    let got = typeset("unsrt", &bibtex(cites, "unsrt"), THREE);
    assert_eq!(got[0], "[1] [2] [3].", "{got:?}");
    assert!(got[2].starts_with("[1] A. Other."), "{got:?}");
}

/// Intuition: an author-year citation prints the label name and year biber names
/// (`labelnamesource`, `labeldatesource`), and two works of one author in one year get `a`, `b`
/// in the list's order (`nyt`: by title), whatever the citation order. Pins an empty `.` citation.
#[test]
fn an_author_year_citation_has_its_name_and_year() {
    if !crate::support::installed() {
        return;
    }
    let bib = "@article{l2, author={Leslie Lamport}, title={Beta}, journal={J}, year={1986}}\n\
               @article{l1, author={Leslie Lamport}, title={Alpha}, journal={J}, year={1986}}\n";
    let got = typeset("authoryear", &biber("\\cite{l2}. \\cite{l1}", "authoryear"), bib);
    assert_eq!(got[0], "Lamport 1986b. Lamport 1986a.", "{got:?}");
    assert_eq!(got[2], "Lamport, Leslie (1986a). “Alpha”. In: J.", "{got:?}");
    // the dash for a repeated name: pdftotext shows a space after it
    assert!(got[3].starts_with('—') && got[3].ends_with("(1986b). “Beta”. In: J."), "{got:?}");
}

/// Intuition: a value is what its `@string` constants and `#` concatenation make of it, in the
/// order the database defines them. Pins `In: jj # Two` printed as written.
#[test]
fn string_constants_and_concatenation_are_expanded() {
    if !crate::support::installed() {
        return;
    }
    let bib = "@string{jj = {J. Stuff}}\n@string{both = jj # \" Two\"}\n\
               @article{e, author={Eve Ford}, title={Strings}, journal=jj # { Two}, year={1999}}\n\
               @article{f, author={Fay Ford}, title={More}, journal=both, year=1999}\n";
    let got = typeset("string", &biber("\\cite{e,f}", "numeric"), bib);
    assert_eq!(got[2], "[1] Eve Ford. “Strings”. In: J. Stuff Two (1999).", "{got:?}");
    assert_eq!(got[3], "[2] Fay Ford. “More”. In: J. Stuff Two (1999).", "{got:?}");
}

const CROSSREF: &str = "@inproceedings{a, author={Ada Lovelace}, title={Notes on Engines}, crossref={p}, pages={1--9}}\n\
                        @proceedings{p, editor={Charles Babbage}, title={Proc Engines}, booktitle={Engine Conf}, year={1843}, publisher={Analytical Press}}\n";

/// Intuition: an entry takes the fields it lacks from its `crossref` parent: every one as it is
/// with BibTeX, under biblatex's inheritance rules with biber (a proceedings' `title` is the
/// child's `booktitle`). Pins `Ada Lovelace. Notes on Engines.` without venue or year.
#[test]
fn a_crossref_child_inherits_its_parents_fields() {
    if !crate::support::installed() {
        return;
    }
    let got = typeset("crossref-bibtex", &bibtex("\\cite{a}", "plain"), CROSSREF);
    assert!(got[2].contains("Engine Conf") && got[2].contains("1843"), "{got:?}");
    let got = typeset("crossref-biber", &biber("\\cite{a}", "numeric"), CROSSREF);
    let want = "[1] Ada Lovelace. “Notes on Engines”. In: Proc Engines. Ed. by Charles Babbage. Analytical Press, 1843, pp. 1–9.";
    assert_eq!(got[2], want, "{got:?}");
}
