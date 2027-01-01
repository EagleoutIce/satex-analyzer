use crate::support::installed;
use satex::analysis::machine::Machine;
use satex::project::config::{Config, Load};
use satex::queries::query::Record;

const CODES: [&str; 3] = ["overfull-line", "overfull-box", "wider-than-line"];

fn records(name: &str, body: &str) -> Vec<Record> {
    records_with(name, "", body)
}

fn records_with(name: &str, preamble: &str, body: &str) -> Vec<Record> {
    let directory = crate::support::tmp_root().join("satex-layout").join(format!("{name}-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let document = format!(
        "\\documentclass{{article}}\n\\usepackage{{graphicx}}{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n"
    );
    let main = directory.join("main.tex");
    std::fs::write(&main, &document).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(&document, Some(&main), &cfg);
    let out = satex::linter::lint(&analysis)
        .into_iter()
        .filter(|r| CODES.contains(&r["code"].as_str().unwrap_or_default()))
        .collect();
    let _ = std::fs::remove_dir_all(&directory);
    out
}

fn found(name: &str, body: &str) -> Vec<String> {
    let mut out: Vec<String> = records(name, body)
        .iter()
        .map(|r| format!("{} {}: {}", r["code"].as_str().unwrap(), r["line"], r["message"].as_str().unwrap()))
        .collect();
    out.sort();
    out
}

/// Shrink is taken off first (tex.web § 664).
#[test]
fn an_hbox_too_narrow_for_its_material_is_reported_by_its_excess() {
    if !installed() {
        return;
    }
    let (to, kern, glue, shrink) = (20, 30, 5, 3);
    let excess = kern + glue - shrink - to;
    let body = format!("\\hbox to {to}pt{{\\kern {kern}pt\\hskip {glue}pt minus {shrink}pt}}");
    assert_eq!(
        found("hbox", &body),
        [format!("overfull-box 4: the box closed here is {excess}.0pt too wide for its {to}.0pt width")]
    );
}

/// tex.web §§ 1199-1202: the box of a formula alone on its lines is packed to `\displaywidth` only when it passes it.
/// pdflatex says the same excess for each.
#[test]
fn a_display_wider_than_its_line_is_reported_by_its_excess() {
    if !installed() {
        return;
    }
    let sum = "a+b+c+d+e+f+g+h+i+j+k+l+m+n+o+p+q+r+s+t+u+v+w+x+y+z+a+b+c+d+e+f+g+h+i+j+k";
    for (name, body, excess) in [
        ("brackets", "\\[\\hbox to 500pt{}\\]".to_string(), "155.0"),
        ("dollars", format!("$${sum}$$"), "123.7493"),
        ("equation", format!("\\begin{{equation}}{sum}\\end{{equation}}"), "123.7493"),
        ("sum", format!("\\[{sum}+l+m+n\\]"), "165.04576"),
    ] {
        let said = format!("overfull-box 4: the box closed here is {excess}pt too wide for its 345.0pt width");
        assert_eq!(found(&format!("display-{name}"), &body), [said], "{body}");
    }
    for (name, body) in [
        ("fits", "\\[a+b\\hbox to 300pt{}\\]"),
        ("just", "\\[\\hbox to 345pt{}\\]"),
        ("shrinks", "\\[\\hbox to 300pt{}\\hskip 100pt minus 1fil b\\]"),
        ("number", "\\begin{equation}\\hbox to 340pt{}\\end{equation}"),
    ] {
        assert_eq!(found(&format!("display-{name}"), body), Vec::<String>::new(), "{body}");
    }
}

#[test]
fn boxes_tex_does_not_report_are_quiet() {
    if !installed() {
        return;
    }
    for (name, body) in [
        ("hss", "\\hbox to 20pt{\\hss\\kern 30pt\\hss}"),
        ("fuzz", "\\hfuzz=11pt \\hbox to 20pt{\\kern 30pt}"),
        ("fits", "\\hbox to 20pt{\\kern 22pt\\hskip 1pt minus 3pt}"),
        ("makebox", "\\noindent\\makebox[\\linewidth]{\\kern 1.5\\linewidth}"),
    ] {
        assert_eq!(found(name, body), Vec::<String>::new(), "{name}");
    }
}

#[test]
fn a_rule_wider_than_the_line_is_reported_once() {
    if !installed() {
        return;
    }
    let rule = found("rule", "\\noindent\\rule{\\dimexpr\\linewidth+12pt}{1pt}\n");
    assert_eq!(rule, ["wider-than-line 4: this is 12.0pt wider than the 345.0pt line and sticks out into the margin"]);
    let kern = found("kern", "\\noindent\\kern\\dimexpr\\linewidth+12pt\\relax\n");
    assert_eq!(kern, ["overfull-line 5: a line of the paragraph ending here is 12.0pt too wide for its 345.0pt line"]);
}

#[test]
fn shaped_paragraphs_report_only_what_is_followed() {
    if !installed() {
        return;
    }
    let shaped = [
        ("\\parshape 1 20pt 100pt \\noindent\\kern112pt\\par", Some("12.0pt too wide for its 100.0pt line")),
        ("\\hangindent 30pt \\hangafter 1 \\noindent\\kern 350pt\\par", None),
        ("\\parshape 2 0pt 100pt 0pt 200pt \\noindent\\kern 150pt\\par", None),
        ("\\noindent\\kern 350pt\\hss\\par", Some("5.0pt too wide for its 345.0pt line")),
        ("\\noindent\\kern 350pt\\hss x\\par", Some("9.2778pt too wide for its 345.0pt line")),
    ];
    for (body, want) in shaped {
        let found = found("shape", body);
        match want {
            Some(w) => assert!(found.len() == 1 && found[0].ends_with(w), "{body}: {found:?}"),
            None => assert_eq!(found, Vec::<String>::new(), "{body}"),
        }
    }
}

/// tex.web § 863: TeX hyphenates a long word on its second pass, so pdflatex logs nothing.
#[test]
fn a_word_tex_hyphenates_is_quiet() {
    if !installed() {
        return;
    }
    let body = "Some text with an unbreakable word: Donaudampfschifffahrtsgesellschaftskapitaenswitwenrentenversicherungsanstaltsgebaeude and more text here to fill the line.\n";
    assert_eq!(found("hyphen", body), Vec::<String>::new());
}

/// tex.web §§ 1376-1377: `\verb` sets another language, which its words alone are hyphenated by.
#[test]
fn a_line_with_words_of_two_languages_is_overfull_by_what_tex_says() {
    if !installed() {
        return;
    }
    let long = "Donaudampfschifffahrtsgesellschaftskapitansmutzenabzeichenverordnungsuberwachungsbeamtenanwarter";
    let more = "a".repeat(25);
    for (k, (tail, excess)) in [
        (format!("\\verb|{}|", "a".repeat(16)), "195.8613"),
        ("\\verb|a|".into(), "117.11198"),
        (format!("\\hbox{{}}{{\\ttfamily\\language\\csname l@nohyphenation\\endcsname {more}}}"), "243.11089"),
        (format!("{{\\language\\csname l@nohyphenation\\endcsname {more}}}"), "236.86241"),
        (format!(" \\verb|{}| b", "a".repeat(24)), "111.86203"),
    ]
    .iter()
    .enumerate()
    {
        let said = found(&format!("language-{k}"), &format!("\\noindent {long}{tail}\n"));
        assert!(said.len() == 1 && said[0].contains(&format!("is {excess}pt too wide")), "{tail}: {said:?}");
    }
}

/// tex.web § 664
#[test]
fn a_negative_hfuzz_reports_no_box_that_fits() {
    if !installed() {
        return;
    }
    let body = "{\\hfuzz=-1pt \\hbox to 20pt{\\hss\\kern 30pt\\hss}\\hbox to -5pt{}}";
    assert_eq!(found("fuzz", body), Vec::<String>::new());
}

#[test]
fn overfull_facts_survive_the_cache_encoding() {
    if !installed() {
        return;
    }
    let directory = crate::support::tmp_root().join("satex-layout").join(format!("cache-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let document = "\\documentclass{article}\n\\begin{document}\n\\hbox to 1pt{\\kern 2pt}\n\\end{document}\n";
    let main = directory.join("main.tex");
    std::fs::write(&main, document).unwrap();
    let cfg = Config { load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(document, Some(&main), &cfg);
    let facts = &*analysis.facts.overfull;
    assert!(facts.values().any(|o| o.count == 1 && !o.unsure), "{facts:?}");
    let bytes = postcard::to_allocvec(facts).unwrap();
    let back: satex::fixed::HashMap<_, satex::analysis::facts::Overfull> = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(&back, facts);
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn unknown_widths_are_never_guessed() {
    if !installed() {
        return;
    }
    for (name, body) in [
        ("random", "\\hbox to 20pt{\\kern \\pdfuniformdeviate 100pt}"),
        ("arm", "\\hbox to 20pt{\\ifnum\\pdfuniformdeviate 2=0 \\kern 30pt\\else\\kern 5pt\\fi}"),
        ("line", "\\noindent\\rule{\\dimexpr\\linewidth+\\pdfuniformdeviate 100pt}{1pt}\n"),
    ] {
        assert_eq!(found(name, body), Vec::<String>::new(), "{name}");
    }
}

#[test]
fn a_too_wide_picture_gets_linewidth() {
    if !installed() {
        return;
    }
    let image = std::process::Command::new("kpsewhich").arg("example-image.pdf").output().unwrap();
    if image.stdout.is_empty() {
        return;
    }
    let width = "1.5\\linewidth";
    let wide = records("picture", &format!("\\noindent\\includegraphics[width={width}]{{example-image}}\n"));
    let pic = wide.iter().find(|r| r["code"] == "wider-than-line").expect("reported");
    let edit = &pic["edits"][0];
    assert_eq!(edit["replacement"], "\\linewidth");
    let start = edit["start"]["col"].as_u64().unwrap();
    let end = edit["end"]["col"].as_u64().unwrap();
    assert_eq!(end - start, width.len() as u64, "{edit}");
    for options in ["angle=0,", "xscale=1,", "% height=1cm\n"] {
        let body = format!("\\noindent\\includegraphics[{options}width={width}]{{example-image}}\n");
        let turned = records("turned", &body);
        let pic = turned.iter().find(|r| r["code"] == "wider-than-line").expect("reported");
        assert!(pic.get("edits").is_none(), "{options}: {pic:?}");
    }
}

#[test]
fn a_word_wider_than_the_line_is_overfull_under_microtype_too() {
    if !installed() {
        return;
    }
    let word = "averyveryverylongidentifierwithoutanybreakpointsinsideofitthatgoesonandonandonpastthemargin";
    let body = format!("Some words of ordinary text and then a long identifier\n\\texttt{{{word}}} follows.\n");
    let wide = records_with("stuck", "\\usepackage{microtype}", &body);
    let [one] = &wide[..] else { panic!("{wide:?}") };
    let message = one["message"].as_str().unwrap();
    assert!(one["code"] == "overfull-line" && message.contains("is at least "), "{message}");
    // 91 characters of 5.24998pt, 2% narrower, less what hangs out, on a 345pt line: about 123pt.
    let least: f64 = message.split("at least ").nth(1).and_then(|m| m.split("pt").next()).unwrap().parse().unwrap();
    assert!((90.0..374.55951).contains(&least), "{message}");
    let short = "Some words and \\texttt{averyveryverylongidentifierwithoutanybreakpoints} follows.\n";
    assert!(records_with("fits", "\\usepackage{microtype}", short).is_empty());
    assert_eq!(found("exact", &body).len(), 1, "without microtype the line is reported exactly");
}

#[test]
fn a_formula_breaks_around_its_braced_parts() {
    if !installed() {
        return;
    }
    let line = |math: &str| format!("\\noindent\\hbox to 323pt{{x\\hfil}} ${math}$\n");
    for math in [
        "R = {}12345678",
        "R \\mathrel{=} 12345678",
        "R \\begingroup= 1\\endgroup2345678",
        "R + \\mathrm{12345678}",
        "R +\\left(1234567\\right)",
    ] {
        assert_eq!(found("math-breaks", &line(math)), Vec::<String>::new(), "{math}");
    }
    for math in ["R {=} 12345678", "{R +} 12345678"] {
        let got = found("math-kept", &line(math));
        assert!(got.len() == 1 && got[0].starts_with("overfull-line"), "{math}: {got:?}");
    }
}

/// The kernel of LaTeX 2026-11-01 reserves thousands of PDF objects as a LuaLaTeX run starts, before any paragraph.
#[test]
fn whatsits_in_a_row_fill_no_paragraph() {
    let run = |body: &str| {
        let mut cfg = Config {
            engine: Some(satex::engine::engines::Engine::PdfTeX),
            kernel: Some(satex::engine::Kernel::None),
            ..crate::support::config()
        };
        cfg.limits.paragraph_items = 50;
        let source = format!(
            "\\catcode`\\{{=1 \\catcode`\\}}=2 \\catcode`\\#=6 \\pdfoutput=1\n\\count1=0 \\def\\x{{{body}\\advance\\count1 1 \\ifnum\\count1<60 \\expandafter\\x\\fi}}\n\\setbox0=\\vbox{{\\x}}\n\\end"
        );
        let analysis = Machine::analyze(&source, None, &cfg);
        analysis.facts.diagnostics.iter().any(|d| d.code == satex::analysis::facts::Code::LimitReached)
    };
    assert!(run("\\kern1pt"), "the limit counts kerns");
    assert!(!run("\\pdfobj reserveobjnum "), "whatsits in a row stand for one");
}
