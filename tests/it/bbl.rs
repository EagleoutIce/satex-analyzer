//! satex's own `.bbl` (never the one BibTeX or biber wrote) against theirs: `pdftotext` of pdflatex's PDF after
//! `bibtex` (0.99d) or `biber` (2.21) on the same database.

fn typeset(tag: &str, doc: &str, bib: &str) -> Vec<String> {
    typeset_under("pdftex", tag, doc, bib)
}

fn typeset_under(engine: &str, tag: &str, doc: &str, bib: &str) -> Vec<String> {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-bbl-{tag}")));
    std::fs::write(dir.join("main.tex"), doc).unwrap();
    std::fs::write(dir.join("refs.bib"), bib).unwrap();
    let engine = format!("engine={engine}");
    let args = ["query", "typeset", "--format", "json", "--set", &engine, "-f", "main.tex"];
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
    // pdftotext shows a space after the dash for a repeated name.
    assert!(got[3].starts_with('—') && got[3].ends_with("(1986b). “Beta”. In: J."), "{got:?}");
}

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

#[test]
fn a_crossref_child_inherits_its_parents_fields() {
    if !crate::support::installed() {
        return;
    }
    let got = typeset("crossref-bibtex", &bibtex("\\cite{a}", "plain"), CROSSREF);
    assert!(got[2].contains("Engine Conf") && got[2].contains("1843"), "{got:?}");
    let got = typeset("crossref-biber", &biber("\\cite{a}", "numeric"), CROSSREF);
    // pdflatex ends the first line at `Bab-`, so the set hyphen stays.
    let want = "[1] Ada Lovelace. “Notes on Engines”. In: Proc Engines. Ed. by Charles Bab-bage. Analytical Press, 1843, pp. 1–9.";
    assert_eq!(got[2], want, "{got:?}");
}

#[test]
fn a_citation_number_follows_bibers_name_order() {
    if !crate::support::installed() {
        return;
    }
    let bib = "@misc{cut, author={Wa, Jo and Ku, Ty and Li, Li and Ze, An}, title={A}, year={2021}}\n\
               @misc{full, author={Wa, Jo and Li, Li and Ze, An}, title={B}, year={2020}}\n\
               @misc{von, author={Oe de Mo}, title={C}, year={2000}}\n\
               @misc{n, author={Al Ni}, title={D}, year={2000}}\n";
    let got = typeset("biber-order", &biber("\\cite{cut} \\cite{full} \\cite{von} \\cite{n}", "numeric"), bib);
    assert_eq!(got[0], "[4] [3] [1] [2].", "{got:?}");
    assert!(got[2].starts_with("[1] Oe de Mo."), "{got:?}");
}

#[test]
fn a_key_that_is_a_word_of_a_fonts_name_is_cited() {
    if !crate::support::installed() {
        return;
    }
    for key in ["n", "m", "cmr", "it"] {
        let bib = format!("@misc{{{key}, author={{Al Ni}}, title={{D}}, year={{2000}}}}\n");
        let got = typeset(&format!("font-{key}"), &biber(&format!("\\textit{{See \\cite{{{key}}}}}"), "numeric"), &bib);
        assert_eq!(got[0], "See [1].", "{key}: {got:?}");
    }
}

#[test]
fn and_others_is_et_al() {
    if !crate::support::installed() {
        return;
    }
    let bib = "@misc{a, author={Jane Doe and others}, title={Filler}, year={2020}}\n";
    let got = typeset("others", &biber("\\citeauthor{a} \\cite{a}", "numeric"), bib);
    assert_eq!(got[0], "Doe et al. [1].", "{got:?}");
    assert_eq!(got[2], "[1] Jane Doe et al. Filler. 2020.", "{got:?}");
}

#[test]
fn the_bibtex_backends_list_is_the_one_the_document_reads() {
    if !crate::support::installed() {
        return;
    }
    let bib = "@misc{a, author={Al Ni}, title={A}, year={2000}}\n@misc{b, author={Bo Zed}, title={B}, year={2001}}\n";
    let doc = biber("\\cite{b} and \\cite{a}", "numeric,sorting=none").replace("backend=biber", "backend=bibtex");
    let got = typeset("blx-control", &doc, bib);
    assert_eq!(got[0], "[1] and [2].", "{got:?}");
    assert!(got[2].starts_with("[1] Bo Zed."), "{got:?}");
}

#[test]
fn both_backends_give_author_year_citations_their_dates() {
    if !crate::support::installed() {
        return;
    }
    let bib = "@book{a, author={Al Ni}, title={Fine}, year={2018}}\n@article{b, author={Bo Zed}, title={One}, date={2019-03-04}}\n\
               @misc{c, author={Cy Oh}, title={None}}\n";
    for backend in ["biber", "bibtex"] {
        let doc = biber("\\cite{a}. \\cite{b}. \\cite{c}", "authoryear");
        let doc = doc.replace("backend=biber", &format!("backend={backend}"));
        let got = typeset(&format!("dates-{backend}"), &doc, bib);
        assert_eq!(got[0], "Ni 2018. Zed 2019. Oh n.d.", "{backend}: {got:?}");
    }
}

#[test]
fn a_build_file_is_there_for_lua_too() {
    if !crate::support::installed() {
        return;
    }
    let doc = biber(r"\cite{lamport} \cite{knuth} \IfFileExists{\jobname.bbl}{there}{absent}", "numeric");
    let got = typeset_under("luatex", "lua-build-file", &doc, THREE);
    assert_eq!(got[0], "[2] [1] there.", "{got:?}");
    assert!(got.iter().any(|p| p.starts_with("[1] Donald Knuth. The TeXbook.")), "{got:?}");
}

#[test]
fn the_last_runs_files_are_there_for_lua_too() {
    if !crate::support::installed() {
        return;
    }
    let doc = "\\documentclass{article}\n\\begin{document}\n\\tableofcontents\n\\section{First}\\label{a}\nSee \\ref{b}.\n\\section{Second}\\label{b}\nSee \\ref{a}.\n\\end{document}\n";
    let got = typeset_under("luatex", "lua-aux", doc, "");
    assert!(got.iter().any(|p| p == "See 2.") && got.iter().any(|p| p == "See 1."), "{got:?}");
    assert!(got.iter().any(|p| p.starts_with("1First")), "the contents: {got:?}");
}

#[cfg(unix)]
#[test]
fn an_unreadable_database_leaves_its_citations_unknown() {
    use std::os::unix::fs::PermissionsExt;
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-bbl-unreadable"));
    std::fs::write(dir.join("main.tex"), bibtex("\\cite{knuth}", "plain")).unwrap();
    let bib = dir.join("refs.bib");
    std::fs::write(&bib, "@book{knuth, title={T}}\n").unwrap();
    std::fs::set_permissions(&bib, std::fs::Permissions::from_mode(0o200)).unwrap();
    // Where the permission does not bind (root) the file reads and there is nothing to test.
    if std::fs::read(&bib).is_ok() {
        return;
    }
    let ask = |what: &str| {
        let args = ["query", what, "--format", "json", "-f", "main.tex"];
        let out = crate::support::satex().args(args).current_dir(&dir).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let (diagnostics, typeset) = (ask("diagnostics"), ask("typeset"));
    std::fs::set_permissions(&bib, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(diagnostics.contains("bib-unreadable"), "{diagnostics}");
    assert!(!typeset.contains("\"detail\": \"See [1]."), "a citation of an unreadable database is not sure: {typeset}");
}

#[test]
fn a_longer_control_entry_is_read_by_what_writes_it() {
    if !crate::support::installed() {
        return;
    }
    let bib = "@book{a, author={Al Ni}, title={Fine}, year={2018}}\n";
    let doc = biber("\\cite{a}", "authoryear").replace("backend=biber", "backend=bibtex").replace(
        "\\begin{document}",
        "\\usepackage{etoolbox}\n\\makeatletter\n\
         \\patchcmd\\blx@ctrl{\\iftoggle}{0:\\iftoggle}{}{\\fail}\n\\makeatother\n\\begin{document}",
    );
    let got = typeset("longer-control", &doc, bib);
    assert_eq!(got[0], "Ni 2018.", "{got:?}");
}
