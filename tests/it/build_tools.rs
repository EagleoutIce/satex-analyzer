use satex::analysis::machine::Machine;
use satex::project::config::Config;

fn tools(name: &str, head: &str, body: &str, cfg: &Config) -> Vec<&'static str> {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("build-tools-{name}")));
    std::fs::write(dir.join("r.bib"), "@misc{a, title={T}, author={A}, year=2020}\n").unwrap();
    let source = format!("{head}\n\\begin{{document}}\nx{body}\n\\end{{document}}\n");
    let path = dir.join("m.tex");
    std::fs::write(&path, &source).unwrap();
    Machine::analyze(&source, Some(&path), cfg).plugins.tools.iter().map(|t| t.as_str()).collect()
}

/// Checked with pdflatex (TeX Live 2026): the file each document writes and its log's `No file m.…` line.
#[test]
fn the_files_a_document_writes_and_asks_for_name_its_tools() {
    if !crate::support::installed() {
        return;
    }
    let cite = "\\cite{a}\\printbibliography";
    let entry = "\\newglossaryentry{a}{name=a,description=b}";
    let cases = [
        ("natbib", "\\usepackage{natbib}".into(), "\\citep{a}\\bibliographystyle{plainnat}\\bibliography{r}", "bibtex"),
        ("natbib-unused", "\\usepackage{natbib}".into(), "", ""),
        ("makeidx", "\\usepackage{makeidx}\\makeindex".into(), "\\index{a}\\printindex", "makeindex"),
        ("imakeidx", "\\usepackage[noautomatic]{imakeidx}\\makeindex".into(), "\\index{a}\\printindex", "makeindex"),
        (
            "glossaries",
            format!("\\usepackage{{glossaries}}\\makeglossaries{entry}"),
            "\\gls{a}\\printglossaries",
            "makeglossaries",
        ),
        (
            "record",
            "\\usepackage[record]{glossaries-extra}\\GlsXtrLoadResources[src=r]".into(),
            "\\gls{a}\\printunsrtglossaries",
            "bib2gls",
        ),
        ("biblatex", "\\usepackage{biblatex}\\addbibresource{r.bib}".into(), cite, "biber"),
        ("biblatex-option", "\\usepackage[backend=bibtex]{biblatex}\\addbibresource{r.bib}".into(), cite, "bibtex"),
        (
            "biblatex-passed",
            "\\PassOptionsToPackage{backend=bibtex}{biblatex}\\usepackage{biblatex}\\addbibresource{r.bib}".into(),
            cite,
            "bibtex",
        ),
    ];
    for (name, preamble, body, wanted) in cases {
        assert_eq!(
            tools(name, &format!("\\documentclass{{article}}\n{preamble}"), body, &crate::support::config()).join(" "),
            wanted,
            "{name}"
        );
    }
}

#[test]
fn a_package_not_read_needs_the_tool_the_settings_name() {
    if !crate::support::installed() {
        return;
    }
    let unread = |settings: &[(&str, &str)], package: &str, before: &str| {
        let mut cfg = crate::support::config();
        for (key, value) in [("load.packages", "false")].iter().chain(settings) {
            cfg.set(key, value).unwrap();
        }
        tools("unread", &format!("{before}\\documentclass{{article}}\n\\usepackage{{{package}}}"), "", &cfg).join(" ")
    };
    assert_eq!(unread(&[], "makeidx", ""), "makeindex");
    assert_eq!(unread(&[("load.tools", "{makeidx: xindy}")], "makeidx", ""), "xindy");
    assert_eq!(unread(&[], "biblatex", ""), "biber");
    assert_eq!(unread(&[("bib.backend", "bibtex")], "biblatex", ""), "bibtex");
    assert_eq!(unread(&[], "biblatex", "% !BIB program = bibtex\n"), "bibtex");
}

/// Every entry under every style and set of options, as satex and as makeindex sort and write them. Only the white
/// space may differ, since makeindex breaks long lines.
#[test]
fn the_index_is_the_one_makeindex_makes() {
    use satex::engine::tex::UNKNOWN_ANY;
    use satex::plugins::tool::makeindex::{Options, Style, ind};
    if crate::untrusted::missing(&["makeindex"]) {
        return;
    }
    const PIECES: [&str; 26] = [
        "\\\"U", "\"!", "\"@", "\"\"", "\\\\\"!", "\"|", "!", "@", "|", "a", "B", "b", "Z", "é", "7", "12", "*", " ",
        "+!", "=", ">", "\\b{} ", "{x}", "textbf", "|(", "|)",
    ];
    const PAGES: [&str; 16] =
        ["1", "2", "3", "4", "9", "10", "i", "ii", "iv", "c", "d", "A", "1-1", "1-2", "2-1", "A-3"];
    let styles = [
        "",
        "quote '+'\nactual '='\nlevel '>'\n",
        "headings_flag 1\nheading_prefix \"{\\\\bf \"\nheading_suffix \"}\\n\"\nitem_01 \"\\n \\\\first \"\n",
        "suffix_2p \"f.\"\nsuffix_mp \"ff.\"\ndelim_t \".\"\n% a comment\npage_precedence \"nrRaA\"\nescape '*'\n",
    ];
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("build-tools-makeindex"));
    let mut state = 1_u64;
    let mut below = |n: usize| {
        state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize % n
    };
    for round in 0..8 {
        let mut idx = String::new();
        for _ in 0..500 {
            let entry: String = (0..=below(5)).map(|_| PIECES[below(PIECES.len())]).collect();
            idx += &format!("\\indexentry{{{entry}}}{{{}}}\n", PAGES[below(PAGES.len())]);
        }
        let style = styles[round % styles.len()];
        std::fs::write(dir.join("own.ist"), style).unwrap();
        // with -l makeindex reads past the end of a key that ends in a space
        let inner_spaces = idx.replace(' ', "x y");
        for (options, idx) in [("", &idx), ("-c", &idx), ("-l", &inner_spaces), ("-r", &idx), ("-g", &idx)] {
            std::fs::write(dir.join("m.idx"), idx).unwrap();
            let _ = std::fs::remove_file(dir.join("m.ind"));
            let command = format!("-q -s own.ist {options} m.idx");
            crate::support::tool_runs("makeindex", &command.split_whitespace().collect::<Vec<_>>(), &dir);
            let made = std::fs::read(dir.join("m.ind")).unwrap_or_default();
            let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
            // of a letter `é` makeindex writes the first byte as the heading, which satex says it does not know
            let made = words(&String::from_utf8_lossy(&made)).replace('\u{FFFD}', &UNKNOWN_ANY.to_string());
            let ours = ind(idx, &Style::read(style), &Options::read(&command)).unwrap_or_default();
            assert_eq!(words(&ours), made, "{command}\n{style}\n{idx}");
        }
    }
}

/// Checked with pdflatex and `makeindex` (TeX Live 2026), run as each `latexmkrc` says: no error, and this index.
#[test]
fn an_index_is_read_back_as_the_styles_marks_say() {
    if !crate::support::installed() {
        return;
    }
    let german = "quote '+'\nactual '='\n";
    let cases = [
        (
            "default",
            "",
            "",
            r#"\index{\"Uber}\index{x\"Uber|textbf}\index{a"!b!c@d}"#,
            &["Über, 1", "a!b", "d, 1", "xÜber, 1"][..],
        ),
        (
            "named",
            "$makeindex = 'makeindex -s g.ist %O -o %D %S';\n",
            "g.ist",
            r#"\index{\"Uber!x}"#,
            &["Über", "x, 1"],
        ),
        ("beside", "", "main.mst", r#"\index{a+!b=c}"#, &["c, 1"]),
    ];
    for (name, latexmkrc, style, index, wanted) in cases {
        let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("build-tools-index-{name}")));
        std::fs::write(dir.join("latexmkrc"), latexmkrc).unwrap();
        if !style.is_empty() {
            std::fs::write(dir.join(style), german).unwrap();
        }
        let source = format!(
            "\\documentclass{{article}}\n\\usepackage{{makeidx}}\\makeindex\n\\begin{{document}}\nA{index}\n\\printindex\n\\end{{document}}\n"
        );
        std::fs::write(dir.join("main.tex"), &source).unwrap();
        let paragraphs = crate::bbl::typeset_in("pdftex", &dir);
        assert_eq!(paragraphs[2..], *wanted, "{name}");
    }
}
