//! Audit 2026-12-22 of sv.patch (glyph decoder read from the run's own `\u8:` macros and
//! `\<enc>\<command>` slots). Red on HEAD+sv, green on HEAD.
//! Add as `mod audit_sv_glyphs;` in tests/it/main.rs (or move the tests into chktex.rs).

use satex::analysis::machine::Machine;
use satex::project::config::{Config, Engine, Load};

/// The paragraphs satex says the document typesets, spaces collapsed.
fn typeset_of(name: &str, source: &str) -> Vec<String> {
    typeset_and_lint(name, source).0
}

/// [`typeset_of`] and the `(line, col)` of each `missing-character` finding.
fn typeset_and_lint(name: &str, source: &str) -> (Vec<String>, Vec<(i64, i64)>) {
    let (paragraphs, lost) = typeset_under(name, source, None);
    (paragraphs, lost.into_iter().map(|(line, col, _)| (line, col)).collect())
}

/// [`typeset_and_lint`] under `engine`, each finding with its message.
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

/// Intuition: `\nullfont` lacks every character, but what satex does not know is no character the document has. Pins
/// 675 findings over LuaLaTeX documents that lacked satex's own mark for unknown text.
#[test]
fn an_unknown_character_is_never_a_missing_one() {
    if !crate::support::installed() {
        return;
    }
    let source = document("", "{\\nullfont\\number\\pdfuniformdeviate 9 }\n\n{\\nullfont a}");
    assert_eq!(typeset_and_lint("unknown-lost", &source).1, [(5, 12)]);
}

/// Intuition: a symbol command whose character is ASCII has no `\u8:` macro (inputenc declares none
/// for U+0000..U+007F), so a decoder that learns "command to character" from those macros alone knows
/// nothing about `\textbraceleft`, `\textbar` or `\textbackslash`. OT1 takes them from the OMS font,
/// where they sit in the slots of `f`, `j` and `n`. Pinned: the default article set `\{w\}` as `fwg`
/// and `\textbar v` as `jv` (pdftotext: `{w}`, `|v`); every rule and hover that reads the typeset text
/// read a wrong word.
#[test]
fn ascii_symbols_taken_from_the_oms_font_read_as_themselves() {
    if !crate::support::installed() {
        return;
    }
    let source = document("", "\\texttt{\\{w\\}} and \\textbar v and \\textbackslash n.");
    assert_eq!(typeset_of("oms", &source), ["{w} and |v and \\n."]);
}

/// Intuition: several characters may name one text command. inputenc maps U+02DC (small tilde) to
/// `\textasciitilde` and U+02C6 to `\textasciicircum`, the ASCII characters themselves have no
/// `\u8:` macro, so "the character whose macro names the command" is the modifier letter. T1 slot 126
/// is the ASCII tilde. Pinned: `a\textasciitilde b`, `\char126` and a tilde in `\texttt` were shown
/// as `˜` (U+02DC), a circumflex as `ˆ` (U+02C6); pdftotext gives `~` and `^`.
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

/// Intuition: a document may declare a Unicode character as text of its own, also as a non-ASCII
/// letter (`\DeclareUnicodeCharacter{2603}{ö}`, or `\newunicodechar`). The decoder reads the parts
/// of every `\u8:` macro as "accent command, base" and cuts the first byte off each part, which is
/// inside a multi-byte character. Pinned: `satex query typeset` panicked (exit 101, "start byte index 1 is
/// not a char boundary") on a document pdflatex sets without error.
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

/// Intuition: a document without text ships no page, so its typeset text is empty. The body was taken
/// for a picture holding no character, as an empty `tikzpicture` is, and the query answered a paragraph
/// "▢ document" that no PDF has. A real empty picture inside the body still shows as its box.
#[test]
fn an_empty_document_typesets_nothing() {
    assert_eq!(typeset_of("empty-body", &document("", "\\relax")), Vec::<String>::new());
    let boxed = typeset_of("empty-picture", &document("", "\\begin{picture}(1,1)\\end{picture}"));
    assert_eq!(boxed, ["▢ picture"]);
}

/// Intuition: a font that lacks a character sets nothing for it (tex.web § 1036: `char_warning`, no
/// node), where satex widened the line and set the character as if it were there. Plain TeX reads the
/// UTF-8 bytes of `Grüße` as 8-bit characters, and cmr10 has only 128 of them. pdftex with
/// `\tracinglostchars=1` logs four `Missing character: There is no ^^c3 in font cmr10!` (the bytes
/// C3 BC C3 9F) and the PDF text is `Gre ok`; satex printed `GrÃ¼Ãe ok` and said nothing. One finding
/// stands at the first of the four bytes and counts them.
#[test]
fn a_character_the_font_lacks_is_not_set_and_is_reported() {
    let (text, lost) = typeset_under("lost", "Gr\u{fc}\u{df}e ok\n\\bye\n", None);
    assert_eq!(text, ["Gre ok"]);
    let [(1, 3, message)] = &lost[..] else { panic!("{lost:?}") };
    assert!(message.contains("4 characters") && message.contains("doc.tex:1:6"), "{message}");
}

/// Intuition: a chapter pasted above `\documentclass` is one mistake, not one per letter. The kernel leaves
/// `\nullfont` in force until a class chooses a font, and that font has no character (tex.web § 552), so TeX logs
/// `There is no H in font nullfont!` for each of them. Bug pinned: satex repeated that log, about 70 warnings on
/// three lines, and never said that no font was chosen.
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

/// Intuition: what is set between two gaps parts them, a space does not. cmr10 drops the bytes of `é è` (one
/// stretch over a space), sets `x`, and drops `à`. A macro that drops a character counts for the place that wrote
/// it, however often it runs. Bug pinned: a place was told apart from the last four lost characters alone, so a
/// macro of five came again with each call.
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

/// Intuition: stray text in a picture is dropped on purpose, pgf sets `\nullfont` there. A font was chosen before,
/// so the finding names `\nullfont` and does not send the author to `\documentclass`.
#[test]
fn text_under_an_explicit_nullfont_names_it() {
    if !crate::support::installed() {
        return;
    }
    let (_, lost) = typeset_under("lost-nullfont", &document("", "Set. {\\nullfont gone}"), None);
    let [(.., message)] = &lost[..] else { panic!("{lost:?}") };
    assert!(message.contains("`\\nullfont`") && !message.contains("chosen"), "{message}");
}

/// Intuition: the same decision for `\char`. pdftex on `\char"C3 x\char"41` in cmr10 gives `xA` (one
/// missing character logged). The lost character is no text and the ones after it still are.
#[test]
fn a_char_the_font_lacks_is_dropped() {
    let (text, lost) = typeset_and_lint("lost-char", "\\char\"C3 x\\char\"41\n\\bye\n");
    assert_eq!(text, ["xA"]);
    assert_eq!(lost.len(), 1);
}

/// Intuition: the check follows the font in force, not the character. pdflatex with T1 sets `\char"C3`
/// as `Ã` (no log entry), and with the default OT1 drops it (`x ab` for `\char"C3 x \textbf{a\char"C3 b}`,
/// two missing characters, in cmr10 and cmbx10).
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

/// Intuition: XeTeX and LuaTeX look a character up in the OpenType font's own map, and Latin Modern, their default,
/// has no Greek or Hebrew. xelatex and lualatex log `Missing character: There is no \u{3bc} (U+03BC) in font
/// [lmroman10-regular]` for each letter, and the word is not in the PDF. Fault pinned: only TFM fonts were asked.
/// One word is one finding. Accented Latin letters, dashes, a soft hyphen and typed quotes are all set.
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
