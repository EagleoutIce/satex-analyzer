use satex::queries::query::{Filter, Query, run};

fn outline(name: &str, files: &[(&str, &str)]) -> Vec<String> {
    let dir = crate::support::tmp_root().join(format!("outline-{name}"));
    for (file, text) in files {
        let path = dir.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let main = dir.join(files[0].0);
    let a = satex::analysis::machine::Machine::analyze(files[0].1, Some(&main), &crate::support::config());
    let rows = run(&a, Query::Outline, &Filter::Always);
    rows.iter()
        .map(|r| {
            let s = |k: &str| r.get(k).and_then(|v| v.as_str()).unwrap_or("-").to_string();
            let at = format!("{}:{}", s("file"), r["line"]);
            [s("kind"), s("number"), s("title"), s("page"), s("label"), at].join("|")
        })
        .collect()
}

fn body(class: &str, text: &str) -> String {
    format!("\\documentclass{{{class}}}\n\\begin{{document}}\n{text}\n\\end{{document}}\n")
}

/// pdflatex writes the figure's line before the section's, since the float is shipped first.
#[test]
fn headings_captions_and_labels_in_reading_order() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\section{One}\\label{s:one}\nText.\n\\begin{figure}x\\caption{A fig}\\label{f:a}\\end{figure}\n\\subsection{Two}\\label{s:two}\nMore.";
    let rows = outline("order", &[("m.tex", &body("article", text))]);
    assert_eq!(
        rows,
        ["section|1|One|1|s:one|m.tex:3", "figure|1|A fig|1|f:a|m.tex:5", "subsection|1.1|Two|1|s:two|m.tex:6",]
    );
}

#[test]
fn added_lines_and_starred_headings() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\section*{Preface}\n\\addcontentsline{toc}{section}{Extra}\nText.\n\n\\addtocontents{toc}{\\protect\\vspace{1em}}\n\\section{One}\nMore.";
    let rows = outline("added", &[("m.tex", &body("article", text))]);
    assert_eq!(
        rows,
        [
            "unlisted|-|Preface|-|-|m.tex:3",
            "section|-|Extra|1|-|m.tex:4",
            "added|-|\\vspace{1em}|-|-|m.tex:7",
            "section|1|One|1|-|m.tex:8",
        ]
    );
}

#[test]
fn spacing_a_class_writes_is_no_entry() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\newcommand\\gap{\\addtocontents{toc}{\\protect\\bigskip}}\n\\chapter{A}\nx\n\\gap\n\\chapter{B}\ny";
    let rows = outline("class", &[("m.tex", &body("report", text))]);
    assert_eq!(rows, ["chapter|1|A|1|-|m.tex:4", "added|-|\\bigskip|-|-|m.tex:6", "chapter|2|B|2|-|m.tex:7"]);
}

#[test]
fn equal_titles_in_included_files_keep_their_numbers() {
    if !crate::support::installed() {
        return;
    }
    let main = body("report", "\\include{z}\n\\include{a}\n\\chapter{End}\nx");
    let part = |t: &str| format!("\\chapter{{{t}}}\n\\section{{Summary}}\\label{{s:{t}}}\nText.\n");
    let rows = outline("include", &[("m.tex", &main), ("z.tex", &part("Z")), ("a.tex", &part("A"))]);
    assert_eq!(
        rows,
        [
            "chapter|1|Z|1|-|z.tex:1",
            "section|1.1|Summary|1|s:Z|z.tex:2",
            "chapter|2|A|2|-|a.tex:1",
            "section|2.1|Summary|2|s:A|a.tex:2",
            "chapter|3|End|3|-|m.tex:5",
        ]
    );
}

#[test]
fn a_table_of_contents_repeats_no_entry() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\tableofcontents\n\\section{One}\nText.\n\\begin{table}\\caption[Short]{A long one}\\end{table}";
    let rows = outline("toc", &[("m.tex", &body("article", text))]);
    assert_eq!(rows, ["unlisted|-|Contents|-|-|m.tex:3", "section|1|One|1|-|m.tex:4", "table|1|Short|1|-|m.tex:6"]);
}

#[test]
fn nothing_is_made_up() {
    if !crate::support::installed() {
        return;
    }
    assert!(outline("none", &[("m.tex", &body("article", "Only text, see \\textbf{bold words}."))]).is_empty());
    let text = "\\setcounter{section}{\\pdfuniformdeviate 9}\n\\section{Any}\nText.";
    let rows = outline("unknown", &[("m.tex", &body("article", text))]);
    assert_eq!(rows, ["section|-|Any|1|-|m.tex:4"]);
}

#[test]
fn packages_that_change_the_entries() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\section{One}\\label{s:one}\nText.\n\\addsec{Plain}\nMore.";
    let source = body("scrartcl", text).replace("\\begin{document}", "\\usepackage{hyperref}\\begin{document}");
    let rows = outline("koma", &[("m.tex", &source)]);
    assert_eq!(rows, ["section|1|One|1|s:one|m.tex:3", "section|-|Plain|1|-|m.tex:5"]);
}

/// pdfTeX reads `ü` as two active bytes.
#[test]
fn titles_keep_umlauts_math_and_fonts() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\chapter{Über \\& unter}\n\\section{\\texttt{code} here}\nText.\n\\section{Two~words}\nText.\n\\section*{Übrig}\nText.";
    let rows = outline("titles", &[("m.tex", &body("report", text))]);
    assert_eq!(
        rows,
        [
            "chapter|1|Über & unter|1|-|m.tex:3",
            "section|1.1|code here|1|-|m.tex:4",
            "section|1.2|Two words|1|-|m.tex:6",
            "unlisted|-|Übrig|-|-|m.tex:8",
        ]
    );
}

#[test]
fn beamer_sections_have_their_titles() {
    if !crate::support::installed() {
        return;
    }
    let text = "\\section{Intro}\n\\subsection{Sub}\n\\begin{frame}{Title}x\\end{frame}";
    let rows = outline("beamer", &[("m.tex", &body("beamer", text))]);
    let rows: Vec<&str> = rows.iter().map(String::as_str).filter(|r| !r.starts_with("unlisted")).collect();
    assert_eq!(rows, ["section|-|Intro|-|-|m.tex:3", "subsection|-|Sub|-|-|m.tex:4"]);
}

#[test]
fn a_page_number_behind_a_full_page_is_a_least_one() {
    if !crate::support::installed() {
        return;
    }
    let sections: String = (0..70).map(|i| format!("\\section{{Part {i}}}\nSome words.\n\n")).collect();
    let rows = outline("filled", &[("m.tex", &body("article", &sections))]);
    let page = |row: &String| row.split('|').nth(3).unwrap().to_string();
    assert_eq!((page(&rows[0]), page(&rows[69])), ("1".to_string(), "1+".to_string()), "{rows:?}");
}

/// `\thepart` stands before `\hspace {1em}` in the contents line, without `\numberline`.
#[test]
fn a_number_is_known_by_its_counter_and_not_by_the_command_around_it() {
    if !crate::support::installed() {
        return;
    }
    let rows = outline("part", &[("m.tex", &body("book", "\\part{Theory}\n\\chapter{Basics}\nx"))]);
    assert_eq!(rows, ["part|I|Theory|1|-|m.tex:3", "chapter|1|Basics|3|-|m.tex:4"]);
    let rows = outline("bare", &[("m.tex", &body("book", "\\chapter{Basics}"))]);
    assert_eq!(rows, ["chapter|1|Basics|1|-|m.tex:3"], "the heading ends the document");
    let own = "\\newcommand\\mynumber[1]{\\hbox to 2em{#1\\hfil}}\n\\newcounter{unit}\\stepcounter{unit}\n";
    let line = "\\addcontentsline{toc}{unit}{\\protect\\mynumber{\\theunit}Opening}\nx";
    let rows = outline("own", &[("m.tex", &body("article", &format!("{own}{line}")))]);
    assert_eq!(rows, ["unit|1|Opening|1|-|m.tex:5"]);
    let rows = outline(
        "word",
        &[("m.tex", &body("article", "\\section*{A}\n\\addcontentsline{toc}{section}{Re \\emph{al}}\nx"))],
    );
    assert!(rows.contains(&"section|-|Re al|1|-|m.tex:4".to_string()), "{rows:?}");
}

/// beamer writes `\@writefile{snm}{\beamer@slide {fr:two}{1}}` for a label.
#[test]
fn only_contents_lines_of_a_list_file_are_entries() {
    if !crate::support::installed() || !crate::support::installed_file_has("beamer.cls", "") {
        return;
    }
    let slide = body("beamer", "\\begin{frame}\\label{fr:two}x\\end{frame}");
    assert_eq!(outline("list", &[("m.tex", &slide)]), Vec::<String>::new());
}

/// The page of the material counts, not where the run stood when it read the command: a float waits for the page that
/// ships it, and a heading may be the first thing past a full page.
#[test]
fn a_page_is_stated_only_where_the_material_is_shipped() {
    if !crate::support::installed() {
        return;
    }
    let float =
        |at: &str, n: u8| format!("\\begin{{figure}}[{at}]\\centering x\\caption{{C}}\\label{{f{n}}}\\end{{figure}}\n");
    let words = format!(
        "{}\n\n",
        "Lorem ipsum dolor sit amet, consetetur sadipscing elitr, sed diam nonumy eirmod. ".repeat(20)
    );
    let last = |name: &str, text: &str| {
        let rows = outline(name, &[("m.tex", &body("article", text))]);
        rows.last().unwrap().split('|').nth(3).unwrap().to_string()
    };
    assert_eq!(last("below", &format!("{}{}Text.", float("b", 1), float("htbp", 2))), "2");
    assert_eq!(last("own-page", &format!("Text.\n{}", float("p", 1))), "2");
    let heading = last("heading", &format!("{}\\section{{Last}}", words.repeat(4)));
    assert!(["1+", "2"].contains(&heading.as_str()), "{heading}");
    assert_eq!(last("here", &format!("Text.\n{}\\section{{S}}", float("h", 1))), "1");
}

/// `pages.txt` part as LaTeX, with the label `l⟨n⟩`.
fn part(n: usize, part: &str) -> String {
    let lorem = "Lorem ipsum dolor sit amet, consetetur sadipscing elitr, sed diam nonumy eirmod tempor invidunt ut labore et dolore magna aliquyam erat. ";
    let label = format!("\\label{{l{n}}}");
    let words: Vec<&str> = part.split(' ').collect();
    match words[..] {
        [kind @ ("figure" | "table"), at, size] => format!(
            "\\begin{{{kind}}}[{at}]\\centering x\\rule{{1pt}}{{{size}cm}}\\caption{{Cap {n}}}{label}\\end{{{kind}}}"
        ),
        ["equation"] => format!("\\begin{{equation}}a={n}{label}\\end{{equation}}"),
        ["itemize"] => format!("\\begin{{itemize}}\\item One{label}\\item {}\\end{{itemize}}", lorem.repeat(2)),
        ["footnote"] => format!("Text\\footnote{{{lorem}}} goes on.{label}"),
        ["text", ref sizes @ ..] => {
            let paragraphs = sizes.iter().map(|k| lorem.repeat(k.parse().unwrap()).trim().to_string());
            paragraphs.collect::<Vec<_>>().join("\n\n")
        }
        [heading] if heading.ends_with("section") => format!("\\{heading}{{Title {n}}}{label}"),
        _ => format!("\\{part}"),
    }
}

#[test]
fn the_real_page_is_always_within_the_stated_one() {
    if !crate::support::installed() {
        return;
    }
    let lines: Vec<&str> = include_str!("pages.txt").lines().filter(|l| !l.starts_with('#')).collect();
    let judge = |d: usize| {
        let [options, parts, pages] = lines[d].split('|').map(str::trim).collect::<Vec<_>>()[..] else {
            panic!("{}", lines[d])
        };
        let parts: Vec<String> = parts.split(", ").enumerate().map(|(n, p)| part(n, p)).collect();
        let labels = parts.iter().enumerate().filter(|(n, p)| p.contains(&format!("\\label{{l{n}}}")));
        let real: Vec<(String, u32)> =
            labels.zip(pages.split(' ')).map(|((n, _), page)| (format!("l{n}"), page.parse().unwrap())).collect();
        let text = format!(
            "\\documentclass[{options}]{{article}}\n\\begin{{document}}\n{}\n\\end{{document}}\n",
            parts.join("\n\n")
        );
        let (mut wrong, mut exact, mut open) = (Vec::new(), 0, 0);
        for row in outline(&format!("pages-{d}"), &[("m.tex", &text)]) {
            let row: Vec<&str> = row.split('|').collect();
            let Some((label, real)) = real.iter().find(|(label, _)| label == row[4]) else { continue };
            let within = match (row[3], row[3].strip_suffix('+')) {
                ("-", _) => true,
                (_, Some(least)) => least.parse::<u32>().unwrap() <= *real,
                (page, None) => page.parse::<u32>().unwrap() == *real,
            };
            *(if row[3].ends_with(|c: char| c.is_ascii_digit()) { &mut exact } else { &mut open }) += 1;
            if !within {
                wrong.push(format!("{d} {label}: {} is {real}", row[3]));
            }
        }
        (wrong, exact, open)
    };
    let (judge, count) = (&judge, lines.len());
    let found: Vec<_> = std::thread::scope(|s| {
        let work = |from: usize| s.spawn(move || (from..count).step_by(4).map(judge).collect::<Vec<_>>());
        let threads: Vec<_> = (0..4).map(work).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    let (mut wrong, mut exact, mut open) = (Vec::new(), 0, 0);
    for (w, e, o) in found {
        wrong.extend(w);
        (exact, open) = (exact + e, open + o);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(exact >= 53, "{exact} pages exact, {open} open");
}
