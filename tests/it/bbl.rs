//! satex's own `.bbl` (never the one BibTeX or biber wrote) against theirs: `pdftotext` of pdflatex's PDF after
//! `bibtex` (0.99d) or `biber` (2.21) on the same database.

fn typeset(tag: &str, doc: &str, bib: &str) -> Vec<String> {
    typeset_under("pdftex", tag, doc, bib)
}

fn typeset_under(engine: &str, tag: &str, doc: &str, bib: &str) -> Vec<String> {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-bbl-{tag}")));
    std::fs::write(dir.join("main.tex"), doc).unwrap();
    std::fs::write(dir.join("refs.bib"), bib).unwrap();
    typeset_in(engine, &dir)
}

/// The paragraphs of `main.tex` in `dir`.
pub(crate) fn typeset_in(engine: &str, dir: &std::path::Path) -> Vec<String> {
    let engine = format!("engine={engine}");
    let args = ["query", "typeset", "--format", "json", "--set", &engine, "-f", "main.tex"];
    let out = crate::support::satex().args(args).current_dir(dir).output().unwrap();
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

const DATABASE: &str = r#"
@string{press = {A Press}}
@preamble{"\providecommand{\noop}[1]{}"}
@article{jour, author = {Knuth, Donald E. and van der Roe, Pat and de la Vallée Poussin, Charles}, title = {The {\TeX}book: A Look at {\'E}tudes}, journal = "J. of " # press, year = 1998, volume = 3, number = 2, pages = {358--361}, month = jan}
@book{book, editor = {{\"O}zg{\"u}r, Ay{\c s}e and others}, title = {Long Titles Are Not {Short}}, publisher = press, year = {2001}, edition = {Second}, address = {Bonn}}
@inproceedings{in1, author = {Ada Lovelace}, title = {Notes on Engines}, crossref = {Proc}, pages = {1-9}}
@inproceedings{in2, author = {Ada Lovelace and Charles Babbage}, title = {More Notes}, crossref = {Proc}, pages = 12}
@proceedings{Proc, editor = {Charles Babbage}, title = {Proc Engines}, booktitle = {Engine Conf}, year = {1843}, publisher = {Analytical Press}, organization = {Engineers}}
@misc{misc, title = {Anon.}, howpublished = {Online}, note = {See there!}}
@phdthesis{phd, author = {Jean-Paul {de} Sartre, Jr.}, title = {What? A thesis}, school = {Univ.}, year = {1999a}, type = {Diss.}}
@techreport{tech, author = {{The ATLAS Collaboration}}, title = {Report}, institution = {CERN}, number = {7}, year = 2010}
@newtype{odd, author = {A. B. See}, title = {Odd}, year = 2000}
"#;

/// The `.bbl` of satex's run of a style and the one of `bibtex`. Only the white space may differ, since BibTeX
/// breaks long lines.
fn bbl_of(style: &str, dir: &std::path::Path) -> Option<(String, String)> {
    use satex::plugins::bib::{Backend, Entry, bst, database, model};
    let found = std::process::Command::new("kpsewhich").arg(format!("{style}.bst")).output().ok()?;
    let text = std::fs::read(String::from_utf8(found.stdout).ok()?.trim()).ok()?;
    let text = String::from_utf8_lossy(&text);
    let keys = ["jour", "misc", "in1", "book", "phd", "in2", "tech", "odd"];
    let cites: String = keys.iter().map(|key| format!("\\citation{{{key}}}\n")).collect();
    std::fs::write(dir.join("m.aux"), format!("{cites}\\bibdata{{refs}}\n\\bibstyle{{{style}}}\n")).unwrap();
    std::fs::write(dir.join("refs.bib"), DATABASE).unwrap();
    let _ = std::fs::remove_file(dir.join("m.bbl"));
    crate::support::tool_runs("bibtex", &["m"], dir);
    let words = |text: &str| {
        text.replace(satex::engine::tex::UNKNOWN_ANY, "\u{FFFD}").split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let theirs = words(&String::from_utf8_lossy(&std::fs::read(dir.join("m.bbl")).ok()?));
    let (known, preamble) = database([DATABASE], Backend::Bibtex, &model::bst(&text).macros);
    let cited: Vec<Entry> = keys.iter().filter_map(|key| known.iter().find(|e| e.key == *key).cloned()).collect();
    let listed = bst::with_parents(&cited, &known);
    let limits = crate::support::config().limits;
    let ours = bst::bbl(&text, &listed.iter().collect::<Vec<_>>(), &preamble, &limits);
    Some((ours.map_or("not followed".into(), |ours| words(&ours)), theirs))
}

/// Checked against the installed BibTeX. The styles use what the language has, its errors too: values of the wrong
/// kind (`jbact`, `newapave`), names no function has (`IEEJtran`) and text after the last command (`gost2008`).
#[test]
fn a_style_writes_what_bibtex_writes() {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-bbl-styles"));
    let styles = [
        "plain",
        "alpha",
        "abbrv",
        "unsrt",
        "plainnat",
        "apalike",
        "jurabib",
        "IEEEtran",
        "amsalpha",
        "siam",
        "newapave",
        "jbact",
        "IEEJtran",
        "gost2008",
        "plain-fr",
        "ACM-Reference-Format",
    ];
    for style in styles {
        let Some((ours, theirs)) = bbl_of(style, &dir) else { continue };
        assert_eq!(ours, theirs, "{style}");
    }
}

/// Checked with pdflatex and bibtex (TeX Live 2026): no error. The style writes arguments into `\bibitem[…]` that
/// the `\cite` takes apart.
#[test]
fn a_cite_reads_the_label_its_style_wrote() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-bbl-label"));
    let own = r"\documentclass{article}
\usepackage{jurabib}
\begin{document}
A\cite[348, 349]{jour}.
\bibliographystyle{jurabib}
\bibliography{refs}
\end{document}
";
    std::fs::write(dir.join("main.tex"), own).unwrap();
    std::fs::write(dir.join("refs.bib"), DATABASE).unwrap();
    let out = crate::support::satex().args(["lint", "--format", "json", "-f", "main.tex"]).current_dir(&dir).output();
    let findings: Vec<serde_json::Value> = serde_json::from_slice(&out.unwrap().stdout).unwrap();
    let errors: Vec<_> = findings.iter().filter(|finding| finding["category"] == "correctness").collect();
    assert!(errors.is_empty(), "{errors:?}");
}

/// The errors `satex lint` reports for `doc` with `bib`, as `file:line:col message`.
fn errors(tag: &str, doc: &str, bib: &str) -> Vec<String> {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-bbl-errors-{tag}")));
    std::fs::write(dir.join("main.tex"), doc).unwrap();
    std::fs::write(dir.join("refs.bib"), bib).unwrap();
    let args = ["lint", "--no-config", "--format", "json", "--filter", "code=raised-error", "main.tex"];
    let out = crate::support::satex().args(args).current_dir(dir).output().unwrap();
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    let shown = |r: &serde_json::Value| {
        format!("{}:{}:{} {}", r["file"].as_str().unwrap(), r["line"], r["col"], r["message"].as_str().unwrap())
    };
    rows.iter().map(shown).collect()
}

/// biber 2.21 writes the text of a field as it stands: pdflatex then says "Missing $ inserted." for the `_` and
/// "Misplaced alignment tab character &.".
#[test]
fn a_raw_special_character_of_a_field_errs_where_the_field_stands() {
    if crate::support::missing(&["kpsewhich"]) {
        return;
    }
    let entry =
        |field: &str| format!("@book{{a,\n  author = {{Ann Bee}},\n  title = {{T}},\n  year = 2020,\n  {field}\n}}\n");
    let doc = biber("\\cite{a}", "numeric");
    for (tag, field, error) in [
        ("sub", "publisher = {snake_case}", "Missing $ inserted"),
        ("tab", "note = {R & D}", "Misplaced alignment tab character &"),
    ] {
        let found = errors(tag, &doc, &entry(field));
        assert!(found.iter().any(|f| f == &format!("refs.bib:5:3 {error}")), "{field}: {found:?}");
    }
    // escaped, in math, read verbatim, or in a field that biber drops or no style prints
    for (tag, field) in [
        ("escaped", "note = {R \\& D 5\\% \\_x}"),
        ("math", "note = {$a_1$}"),
        ("url", "url = {https://a.org/b_c?d=1&e=2%20}, doi = {10.1/a_b}"),
        ("unknown", "bdsk-url-1 = {a_b}, timestamp = {a & b}"),
        ("abstract", "abstract = {a_b & c}, keywords = {a_b}"),
    ] {
        assert_eq!(errors(tag, &doc, &entry(field)), Vec::<String>::new(), "{field}");
    }
}

/// Only the `.bbl` satex writes for the job tells of an entry: multibib and `\\input` read others. bibtex 0.99e wrote
/// `web.bbl` from an entry with a raw `_`, and pdflatex names its line 5.
#[test]
fn an_error_in_another_bbl_stays_there() {
    if !crate::support::installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("satex-bbl-other"));
    let doc = "\\documentclass{article}\n\\begin{document}\n\\cite{a}\n\\bibliographystyle{plain}\n\\bibliography{refs}\n\
               \\input{web.bbl}\n\\end{document}\n";
    let web = "\\begin{thebibliography}{1}\n\n\\bibitem{w}\nCy Dee.\n\\newblock A snake_case page.\n\n\\end{thebibliography}\n";
    let bib = "@book{a,\n  author = {Ann Bee},\n  title = {T},\n  publisher = {P},\n  year = 2020\n}\n";
    for (name, text) in [("main.tex", doc), ("web.bbl", web), ("refs.bib", bib)] {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let args = ["lint", "--no-config", "--format", "json", "--filter", "code=raised-error", "main.tex"];
    let out = crate::support::satex().args(args).current_dir(dir).output().unwrap();
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    let places: Vec<_> = rows.iter().map(|r| (r["file"].as_str().unwrap(), r["line"].as_u64().unwrap())).collect();
    assert!(places.contains(&("web.bbl", 5)) && places.iter().all(|p| p.0 == "web.bbl"), "{places:?}");
}
