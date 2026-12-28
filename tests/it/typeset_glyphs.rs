use satex::analysis::machine::Machine;
use satex::project::config::{Config, Engine, Load};

fn typeset_of(name: &str, source: &str) -> Vec<String> {
    typeset_and_lint(name, source).0
}

fn typeset_and_lint(name: &str, source: &str) -> (Vec<String>, Vec<(i64, i64)>) {
    let (paragraphs, lost) = typeset_under(name, source, None);
    (paragraphs, lost.into_iter().map(|(line, col, _)| (line, col)).collect())
}

fn typeset_under(name: &str, source: &str, engine: Option<Engine>) -> (Vec<String>, Vec<(i64, i64, String)>) {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("satex-audit-sv-{name}")));
    let path = dir.join("doc.tex");
    std::fs::write(&path, source).expect("the source");
    let cfg = Config { engine, load: Load { classes: true, ..Default::default() }, ..crate::support::config() };
    let analysis = Machine::analyze(source, Some(&path), &cfg);
    let mut rows = Vec::new();
    satex::queries::query::typeset_each(&analysis, &mut |r| rows.push(r));
    let text = |r: &satex::queries::query::Record| r["detail"].as_str().unwrap_or("").replace('·', "");
    let paragraphs = (rows.iter().filter(|r| r["kind"] == "paragraph"))
        .map(|r| text(r).split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    let lost = satex::linter::lint(&analysis)
        .iter()
        .filter(|r| r["code"] == "missing-character")
        .map(|r| {
            let message = r["message"].as_str().unwrap_or("").to_string();
            (r["line"].as_i64().unwrap_or(0), r["col"].as_i64().unwrap_or(0), message)
        })
        .collect();
    (paragraphs, lost)
}

fn document(preamble: &str, body: &str) -> String {
    format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\n{body}\n\\end{{document}}\n")
}

#[test]
fn an_unknown_character_is_never_a_missing_one() {
    if !crate::support::installed() {
        return;
    }
    let source = document("", "{\\nullfont\\number\\pdfuniformdeviate 9 }\n\n{\\nullfont a}");
    assert_eq!(typeset_and_lint("unknown-lost", &source).1, [(5, 12)]);
}

#[test]
fn ascii_symbols_taken_from_the_oms_font_read_as_themselves() {
    if !crate::support::installed() {
        return;
    }
    let source = document("", "\\texttt{\\{w\\}} and \\textbar v and \\textbackslash n.");
    assert_eq!(typeset_of("oms", &source), ["{w} and |v and \\n."]);
}

#[test]
fn a_t1_tilde_and_circumflex_are_the_ascii_characters() {
    if !crate::support::installed() {
        return;
    }
    let source = document(
        "\\usepackage[T1]{fontenc}\n",
        "a\\textasciitilde b\\textasciicircum c \\char126 d\\char94 e \\texttt{f\\char126 g}",
    );
    assert_eq!(typeset_of("t1-tilde", &source), ["a~b^c ~d^e f~g"]);
}

#[test]
fn a_unicode_character_declared_as_a_non_ascii_letter_does_not_crash_the_decoder() {
    if !crate::support::installed() {
        return;
    }
    let source = document(
        "\\usepackage[T1]{fontenc}\n\\DeclareUnicodeCharacter{2603}{ö}\n",
        "Schnee ☃ und Gr\\\"o\\ss e, a -- b.",
    );
    assert_eq!(typeset_of("declared-letter", &source), ["Schnee ö und Größe, a – b."]);
}

#[test]
fn an_empty_document_typesets_nothing() {
    assert_eq!(typeset_of("empty-body", &document("", "\\relax")), Vec::<String>::new());
    let boxed = typeset_of("empty-picture", &document("", "\\begin{picture}(1,1)\\end{picture}"));
    assert_eq!(boxed, ["▢ picture"]);
}

/// tex.web § 1036: a font that lacks a character sets nothing for it.
#[test]
fn a_character_the_font_lacks_is_not_set_and_is_reported() {
    let (text, lost) = typeset_under("lost", "Gr\u{fc}\u{df}e ok\n\\bye\n", None);
    assert_eq!(text, ["Gre ok"]);
    let [(1, 3, message)] = &lost[..] else { panic!("{lost:?}") };
    assert!(message.contains("4 characters") && message.contains("doc.tex:1:6"), "{message}");
}

#[test]
fn text_before_any_font_is_one_finding_that_says_so() {
    if !crate::support::installed() {
        return;
    }
    let source = format!("He said so.\n\nAnd left.\n{}", document("", "Set."));
    let (_, lost) = typeset_under("lost-no-font", &source, None);
    let [(1, 1, message)] = &lost[..] else { panic!("{lost:?}") };
    let letters = "Hesaidso.Andleft.".len();
    assert!(message.contains("no font is chosen yet"), "{message}");
    assert!(message.contains(&format!("{letters} characters")) && message.contains("doc.tex:3:9"), "{message}");
}

#[test]
fn a_stretch_ends_where_a_character_is_set() {
    let source = "\\def\\five{\\char200\\char201\\char202\\char203\\char204 }\n\u{e9} \u{e8} x\u{e0} z\n\n\\five y\\five\n\\bye\n";
    let (_, lost) = typeset_under("lost-stretch", source, None);
    let counted = |n: usize, at: (i64, i64)| {
        lost.iter().any(|(line, col, m)| (*line, *col) == at && m.contains(&format!("{n} characters")))
    };
    assert_eq!(lost.len(), 3, "{lost:?}");
    // two bytes each
    assert!(counted(4, (2, 1)) && counted(2, (2, 8)) && counted(5, (1, 11)), "{lost:?}");
}

#[test]
fn text_under_an_explicit_nullfont_names_it() {
    if !crate::support::installed() {
        return;
    }
    let (_, lost) = typeset_under("lost-nullfont", &document("", "Set. {\\nullfont gone}"), None);
    let [(.., message)] = &lost[..] else { panic!("{lost:?}") };
    assert!(message.contains("`\\nullfont`") && !message.contains("chosen"), "{message}");
}

/// pdftex on `\char"C3 x\char"41` in cmr10 gives `xA` with one missing character logged.
#[test]
fn a_char_the_font_lacks_is_dropped() {
    let (text, lost) = typeset_and_lint("lost-char", "\\char\"C3 x\\char\"41\n\\bye\n");
    assert_eq!(text, ["xA"]);
    assert_eq!(lost.len(), 1);
}

/// pdflatex with T1 sets `\char"C3` as `Ã`, and with the default OT1 drops it.
#[test]
fn a_font_that_has_the_character_sets_it() {
    if !crate::support::installed() {
        return;
    }
    let (text, lost) =
        typeset_and_lint("lost-t1", &document("\\usepackage[T1]{fontenc}\n", "\\char\"C3 x \\textit{\\char\"C3}"));
    assert_eq!(text, ["Ãx Ã"]);
    assert!(lost.is_empty());
    let (text, lost) = typeset_and_lint("lost-ot1", &document("", "\\char\"C3 x \\textbf{a\\char\"C3 b}"));
    assert_eq!(text, ["x ab"]);
    assert_eq!(lost.len(), 2);
}

#[test]
fn a_word_the_opentype_font_lacks_is_one_finding() {
    if !crate::support::installed_file_has("lmroman10-regular.otf", "") {
        return;
    }
    let body = "The \\emph{\u{3bc}\u{3b5}\u{3c4}\u{3b1}} way.\n\nNa\u{ef}ve \u{142}\u{f3}d\u{17a}, co\u{ad}op -- `ok' \u{2013} \u{201c}so\u{201d}.";
    for engine in [Engine::XeTeX, Engine::LuaTeX] {
        let (_, lost) = typeset_under(&format!("lost-native-{engine:?}"), &document("", body), Some(engine));
        let [(3, 11, message)] = &lost[..] else { panic!("{engine:?}: {lost:?}") };
        assert!(message.contains("`\u{3bc}\u{3b5}\u{3c4}\u{3b1}`"), "{engine:?}: {message}");
    }
}
