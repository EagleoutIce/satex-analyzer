//! How a file's bytes become characters, per engine. `tex` and `pdftex` read bytes (tex.web § 232), so a two-byte
//! UTF-8 character is two category-12 tokens. `xetex` and `luatex` read UTF-8 characters. Every expectation is what
//! `pdftex -ini`, `xetex -ini` and `luatex -ini` print for the same input.

use crate::support::{installed, last_body as body};
use satex::analysis::machine::{Analysis, Machine};
use satex::cli::render::Links;
use satex::cli::{Command, Context, Format, Output};
use satex::engine::source;
use satex::engine::tex::Catcode;
use satex::plugins::Kernel;
use satex::project::config::{Config, Encoding, Engine, Load, Texmf};

/// U+03A4 GREEK CAPITAL LETTER TAU, the bytes `CE A4`.
const TAU: &str = "\u{3a4}";
/// U+2014 EM DASH, the bytes `E2 80 94`.
const DASH: &str = "\u{2014}";

/// Without a format the catcodes are INITEX's (tex.web § 232). Each probe carries this prelude, byte-identical to the real engine's input.
const PRELUDE: &str = "\\catcode`\\{=1 \\catcode`\\}=2 \\catcode`\\#=6 \\catcode`\\^=7 \\catcode`\\%=14 ";

fn run(source: &str, engine: Engine) -> Analysis {
    let cfg = Config {
        engine: Some(engine),
        kernel: Some(Kernel::None),
        load: Load { packages: false, classes: false, inputs: false, format: false, ..Default::default() },
        texmf: Texmf { kpsewhich: false, ..Default::default() },
        ..crate::support::config()
    };
    Machine::analyze(&format!("{PRELUDE}{source}"), None, &cfg)
}

/// Byte `n` of `text` as the engine prints it: a byte outside `' '`..`'~'` shows as `^^xx` (tex.web §§ 47-49).
fn byte(text: &str, n: usize) -> String {
    satex::engine::tex::printable(char::from(text.as_bytes()[n]))
}

/// Every byte of `text` as printed by the engine
fn bytes_of(text: &str) -> String {
    text.bytes().map(|b| satex::engine::tex::printable(char::from(b))).collect()
}

/// What `satex query tokens` prints for `text` under `engine`: each character token with its category and column.
fn tokens(text: &str, engine: Engine) -> Vec<(char, u8, u32)> {
    let analysis = Analysis::empty();
    let context = Context { analysis: &analysis, source: text, format: Format::Json, links: Links(false) };
    let out = source::with(engine.encoding(), || Command::Tokens.run(&context, &mut Vec::new()).unwrap());
    let Output::Records(records) = out else { panic!("`tokens` answers with records") };
    records
        .iter()
        .filter(|r| r["kind"] == "char")
        .map(|r| {
            let name = r["name"].as_str().expect("a character token is named by its character");
            let detail = r["detail"].as_str().expect("a character token carries its category");
            let cat = detail.strip_prefix("cat ").and_then(|n| n.parse().ok()).expect("`cat N`");
            (name.chars().next().expect("one character"), cat, r["col"].as_u64().unwrap() as u32)
        })
        .collect()
}

#[test]
fn the_engines_split_into_eight_bit_and_unicode() {
    assert_eq!(Engine::Tex.encoding(), Encoding::Bytes);
    assert_eq!(Engine::PdfTeX.encoding(), Encoding::Bytes);
    assert_eq!(Engine::XeTeX.encoding(), Encoding::Utf8);
    assert_eq!(Engine::LuaTeX.encoding(), Encoding::Lua);
}

// The engine probe every `loadhyph-*.tex` of hyph-utf8 uses.

/// `\def\testengine#1#2!{\def\secondarg{#2}}\testengine Τ!` leaves `\secondarg` empty on a Unicode engine
/// and holding the second byte on an 8-bit one.
fn engine_probe() -> String {
    format!("\\def\\testengine#1#2!{{\\def\\secondarg{{#2}}}}\\testengine {TAU}!\\relax")
}

#[test]
fn pdftex_takes_the_eight_bit_branch_of_the_hyph_utf8_probe() {
    for engine in [Engine::PdfTeX, Engine::Tex] {
        // pdftex: `\meaning\secondarg` is `macro:->^^a4`, the second byte.
        let analysis = run(&engine_probe(), engine);
        assert_eq!(body(&analysis, "secondarg"), byte(TAU, 1), "{engine:?}");
    }
}

#[test]
fn luatex_and_xetex_take_the_unicode_branch_of_the_hyph_utf8_probe() {
    for engine in [Engine::LuaTeX, Engine::XeTeX] {
        // xetex and luatex: `\meaning\secondarg` is `macro:->`.
        let analysis = run(&engine_probe(), engine);
        assert_eq!(body(&analysis, "secondarg"), "", "{engine:?}");
    }
}

#[test]
fn a_unicode_engine_chardefs_the_largest_code_point() {
    // xetex -ini, luatex -ini: `\number\c` is 1114111, no error.
    for engine in [Engine::LuaTeX, Engine::XeTeX] {
        let analysis = run("\\chardef\\c=1114111 \\edef\\x{\\number\\c}", engine);
        assert_eq!(body(&analysis, "x"), "1114111", "{engine:?}");
    }
}

// Tokens, categories and columns.

#[test]
fn pdftex_reads_a_two_byte_character_as_two_tokens_of_category_twelve() {
    // pdftex -ini: `\the\catcode206` and `\the\catcode164` are both 12. Columns count code points,
    // as every command shows them, so both bytes stand at the character's column.
    let read = tokens(&format!("a{TAU}b"), Engine::PdfTeX);
    assert_eq!(read.len(), 4);
    assert_eq!(read[0], ('a', Catcode::Letter as u8, 1));
    assert_eq!(read[1], ('\u{ce}', Catcode::Other as u8, 2));
    assert_eq!(read[2], ('\u{a4}', Catcode::Other as u8, 2));
    assert_eq!(read[3], ('b', Catcode::Letter as u8, 3));
}

#[test]
fn pdftex_reads_a_three_byte_character_as_three_tokens_of_category_twelve() {
    let read = tokens(&format!("a{DASH}b"), Engine::PdfTeX);
    assert_eq!(read.len(), 5);
    assert_eq!(read[0], ('a', Catcode::Letter as u8, 1));
    assert_eq!(read[1], ('\u{e2}', Catcode::Other as u8, 2));
    assert_eq!(read[2], ('\u{80}', Catcode::Other as u8, 2));
    assert_eq!(read[3], ('\u{94}', Catcode::Other as u8, 2));
    assert_eq!(read[4], ('b', Catcode::Letter as u8, 3));
}

#[test]
fn a_unicode_engine_reads_a_multi_byte_character_as_one_token() {
    for engine in [Engine::LuaTeX, Engine::XeTeX] {
        let read = tokens(&format!("a{TAU}b"), engine);
        assert_eq!(read.len(), 3, "{engine:?}");
        assert_eq!(read[0], ('a', Catcode::Letter as u8, 1), "{engine:?}");
        // Past 255 the LaTeX table makes a letter of what Unicode calls one.
        assert_eq!(read[1], ('\u{3a4}', Catcode::Letter as u8, 2), "{engine:?}");
        assert_eq!(read[2], ('b', Catcode::Letter as u8, 3), "{engine:?}");

        let read = tokens(&format!("a{DASH}b"), engine);
        assert_eq!(read.len(), 3, "{engine:?}");
        assert_eq!(read[1], ('\u{2014}', Catcode::Other as u8, 2), "{engine:?}");
        assert_eq!(read[2], ('b', Catcode::Letter as u8, 3), "{engine:?}");
    }
}

// `\string`, `\detokenize` and `\meaning`.

#[test]
fn string_of_a_non_ascii_character_is_its_bytes_under_pdftex() {
    // pdftex: `\meaning\A` is `macro:->^^ce^^a4`; xetex and luatex print
    // `macro:->Τ`.
    let source = format!("\\edef\\A{{\\string {TAU}}}");
    assert_eq!(body(&run(&source, Engine::PdfTeX), "A"), bytes_of(TAU));
    assert_eq!(body(&run(&source, Engine::XeTeX), "A"), TAU);
    assert_eq!(body(&run(&source, Engine::LuaTeX), "A"), TAU);
}

#[test]
fn detokenize_of_a_non_ascii_character_is_its_bytes_under_pdftex() {
    // pdftex: `\meaning\B` is `macro:->{^^ce^^a4}`.
    let source = format!("\\edef\\B{{\\detokenize{{{TAU}}}}}");
    assert_eq!(body(&run(&source, Engine::PdfTeX), "B"), bytes_of(TAU));
    assert_eq!(body(&run(&source, Engine::XeTeX), "B"), TAU);
    assert_eq!(body(&run(&source, Engine::LuaTeX), "B"), TAU);
}

#[test]
fn meaning_of_a_non_ascii_character_is_its_first_byte_under_pdftex() {
    // pdftex: `\meaning\M` is `macro:->the character ^^ce`; xetex prints
    // `macro:->the character Τ`.
    let source = format!("\\let\\C={TAU}\\edef\\M{{\\meaning\\C}}");
    assert_eq!(body(&run(&source, Engine::PdfTeX), "M"), format!("the character {}", byte(TAU, 0)));
    assert_eq!(body(&run(&source, Engine::XeTeX), "M"), format!("the character {TAU}"));
}

// Argument grabbing.

#[test]
fn an_undelimited_argument_takes_one_byte_under_pdftex() {
    // pdftex: `\two ΤZ` gives `\gotA` = `^^ce` and `\gotB` = `^^a4`, so `Z`
    // is still in the stream; xetex and luatex give `Τ` and `Z`.
    let source = format!("\\def\\two#1#2{{\\def\\gotA{{#1}}\\def\\gotB{{#2}}}}\\two {TAU}Z");
    let analysis = run(&source, Engine::PdfTeX);
    assert_eq!(body(&analysis, "gotA"), byte(TAU, 0));
    assert_eq!(body(&analysis, "gotB"), byte(TAU, 1));
    for engine in [Engine::XeTeX, Engine::LuaTeX] {
        let analysis = run(&source, engine);
        assert_eq!(body(&analysis, "gotA"), TAU, "{engine:?}");
        assert_eq!(body(&analysis, "gotB"), "Z", "{engine:?}");
    }
}

// The per-character code tables.

#[test]
fn the_catcode_of_a_byte_past_127_is_twelve_under_pdftex() {
    // pdftex: `\meaning\R` is `macro:->12^^a4`. The backtick constant takes the first byte, so the second ends the number. xetex prints `macro:->12`.
    let source = format!("\\edef\\R{{\\the\\catcode`{TAU}}}");
    assert_eq!(body(&run(&source, Engine::PdfTeX), "R"), format!("12{}", byte(TAU, 1)));
    assert_eq!(body(&run(&source, Engine::XeTeX), "R"), "12");
}

#[test]
fn an_lccode_set_on_a_byte_past_127_reads_back_under_pdftex() {
    // pdftex: `\lccode206=238 \the\lccode206` is 238.
    let source = "\\lccode206=238 \\edef\\R{\\the\\lccode206}";
    assert_eq!(body(&run(source, Engine::PdfTeX), "R"), "238");
}

#[test]
fn a_backtick_constant_of_a_non_ascii_character_is_its_first_byte_under_pdftex() {
    // pdftex: `\meaning\R` is `macro:->206^^a4`; xetex prints `macro:->932`.
    let source = format!("\\edef\\R{{\\number`{TAU}}}");
    assert_eq!(body(&run(&source, Engine::PdfTeX), "R"), format!("206{}", byte(TAU, 1)));
    assert_eq!(body(&run(&source, Engine::XeTeX), "R"), "932");
}

// Columns.

#[test]
fn a_column_counts_bytes_under_an_eight_bit_engine_and_characters_otherwise() {
    let line = format!("{TAU}x");
    source::with(Encoding::Bytes, || {
        assert_eq!(source::columns(&line), 3);
        assert_eq!(source::byte_of_col(&line, 3), 2);
        assert_eq!(source::col_of_byte(&line, 2), 3);
    });
    source::with(Encoding::Utf8, || {
        assert_eq!(source::columns(&line), 2);
        assert_eq!(source::byte_of_col(&line, 2), 2);
        assert_eq!(source::col_of_byte(&line, 2), 2);
    });
}

// Invalid UTF-8 under a Unicode engine.

#[test]
fn an_invalid_utf8_byte_reads_as_a_replacement_character_and_is_counted() {
    // xetex: `a^^ff^^feb` reads as 97, 65533, 65533, 98: one replacement character per unusable sequence.
    // luatex stops with "String contains an invalid utf-8 sequence", so satex follows XeTeX and records a gap.
    source::with(Encoding::Utf8, || {
        let read = |bytes: &[u8]| {
            let (text, invalid) = source::decode_counted(bytes);
            (text, invalid.map(|i| i.bytes))
        };
        assert_eq!(read(b"a\xff\xfeb"), ("a\u{fffd}\u{fffd}b".into(), Some(2)));
        // xetex: `^^e2^^80x` reads as 65533, 120: the truncated sequence is one replacement character, not two.
        assert_eq!(read(b"\xe2\x80x"), ("\u{fffd}x".into(), Some(2)));
        assert_eq!(read(b"\xc3(y"), ("\u{fffd}(y".into(), Some(1)));
        // xetex takes a sequence by its first byte: a number past U+10FFFF is one replacement character, an overlong
        // form its number, a byte of 80 to BF alone itself. Satex read one replacement character for each byte.
        assert_eq!(read(b"\xf4\x90\x80\x80<"), ("\u{fffd}<".into(), Some(4)));
        assert_eq!(read(b"\xc0\x80<\xc1\xbf<"), ("\0<\u{7f}<".into(), Some(4)));
        assert_eq!(read(b"\xbf<"), ("\u{bf}<".into(), Some(1)));
        assert_eq!(read(b"\xf8\x88<"), ("\u{fffd}\u{88}<".into(), Some(2)));
        // A surrogate is a character no text here holds: any.
        assert_eq!(read(b"\xed\xa0\x80<"), (format!("{}<", satex::engine::tex::UNKNOWN_ANY), Some(3)));
        let (_, invalid) = source::decode_counted(b"\xc3\xa4\n\xc3\xa4 \xff");
        assert_eq!(invalid, Some(source::Invalid { bytes: 1, line: 2, col: 3 }));
    });
    source::with(Encoding::Bytes, || {
        assert_eq!(source::decode_counted(b"a\xff\xfeb"), ("a\u{ff}\u{fe}b".to_string(), None));
    });
}

// The real-world symptom: hyph-utf8 picks a pattern file per engine.

/// Every file the run opened, by its short name.
fn opened(analysis: &Analysis) -> Vec<String> {
    (0..analysis.files.len()).map(|id| analysis.short_name(id as u16).to_string()).collect()
}

fn with_format(engine: Engine) -> Analysis {
    let cfg =
        Config { load: Load { classes: true, ..Default::default() }, engine: Some(engine), ..crate::support::config() };
    Machine::analyze("\\documentclass{article}\\begin{document}x\\end{document}\n", None, &cfg)
}

#[test]
fn hyph_utf8_gives_pdftex_the_eight_bit_greek_patterns() {
    if !installed() {
        return;
    }
    // `loadhyph-grc.tex` runs the engine probe above and inputs
    // `grahyph5.tex` on an 8-bit engine, `hyph-grc.tex` on a Unicode one.
    let files = opened(&with_format(Engine::PdfTeX));
    assert!(files.iter().any(|f| f == "loadhyph-grc.tex"), "{files:?}");
    assert!(files.iter().any(|f| f == "grahyph5.tex"), "{files:?}");
    assert!(!files.iter().any(|f| f == "hyph-grc.tex"), "{files:?}");
}

#[test]
fn hyph_utf8_gives_xetex_the_unicode_greek_patterns() {
    if !installed() {
        return;
    }
    let files = opened(&with_format(Engine::XeTeX));
    assert!(files.iter().any(|f| f == "loadhyph-grc.tex"), "{files:?}");
    assert!(files.iter().any(|f| f == "hyph-grc.tex"), "{files:?}");
    assert!(!files.iter().any(|f| f == "grahyph5.tex"), "{files:?}");
}

/// A document `a b.tex` has the job name `"a b"`, quoted as web2c does, so `\input{\jobname.aux}` names one file.
/// Unquoted, the scan stopped at the space and typeset `b.aux`: "Missing \begin{document}" on every such document.
#[test]
fn a_job_name_with_a_space_is_quoted() {
    let dir = crate::support::tmp_root().join(format!("satex-jobname-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a b.tex");
    let text = format!(
        "{PRELUDE}\\edef\\x{{\\jobname}}\\edef\\y{{\\detokenize{{\"a b\"}}}}\\ifx\\x\\y\\else\\wrongjobname\\fi\n\\end\n"
    );
    std::fs::write(&file, text).unwrap();
    let out = crate::support::satex()
        .args(["lint", "--no-config", "--no-packages", "--no-classes", "--set", "load.format=false", "-f"])
        .arg(&file)
        .output()
        .expect("satex runs");
    let said = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    assert!(!said.contains("wrongjobname") && !said.contains("Undefined"), "{said}");
}

// Names cross the engine's edge: bytes inside an 8-bit engine, text outside.

/// `body` in a document beside `files`, under `engine`, as its errors and warnings say it (`line:col: message`).
fn said_in(tag: &str, files: &[(&str, &str)], job: &str, text: &str, engine: &str) -> String {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(format!("edge-{tag}-{engine}")));
    for (name, text) in files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    std::fs::write(dir.join(job), text).unwrap();
    let out = crate::support::satex()
        .args(["lint", "--format", "compact", "--set", &format!("engine={engine}"), "-f", job])
        .current_dir(&dir)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn latex(preamble: &str, body: &str) -> String {
    format!("\\documentclass{{article}}\n{preamble}\\begin{{document}}\n{body}\n\\end{{document}}\n")
}

/// Intuition: a file is the one its name spells, however the engine holds the name. Every way TeX and LaTeX open a file
/// finds one with an umlaut, composed or decomposed. Pins `\input{Kapitelä}` reported as not installed where pdflatex reads it.
/// The primitives get the name as characters: utf8.def's active bytes end a name they scan.
#[test]
fn a_file_with_an_umlaut_in_its_name_is_found() {
    if !installed() {
        return;
    }
    let files = [
        ("Kapitelä.tex", "\\def\\gelesen{}\n"),
        ("Zerlegtu\u{308}.tex", "\\def\\gelesen{}\n"),
        ("Paketé.sty", "\\ProvidesPackage{Paketé}\\def\\gelesen{}\n"),
        ("Klasseö.cls", "\\ProvidesClass{Klasseö}\\LoadClass{article}\\def\\gelesen{}\n"),
    ];
    let read = "\\ifx\\gelesen\\undefined\\errmessage{UNGELESEN}\\fi";
    let bodies = [
        latex("", &format!("\\input{{Kapitelä}}{read}")),
        latex("", &format!("\\include{{Kapitelä}}{read}")),
        latex("", &format!("\\input{{Zerlegtu\u{308}}}{read}")),
        latex("", &format!("\\makeatletter\\edef\\name{{\\detokenize{{Kapitelä.tex}}}}\\@@input \\name\\relax{read}")),
        latex("", "\\IfFileExists{Kapitelä.tex}{}{\\errmessage{UNGELESEN}}"),
        latex(
            "",
            "\\newread\\strom\\edef\\name{\\detokenize{Kapitelä.tex}}\\openin\\strom=\\name\\relax\\ifeof\\strom\\errmessage{UNGELESEN}\\fi",
        ),
        latex("\\usepackage{Paketé}\n", read),
        format!("\\documentclass{{Klasseö}}\n\\begin{{document}}\n{read}\n\\end{{document}}\n"),
    ];
    for engine in ["pdftex", "xetex", "luatex"] {
        for (i, text) in bodies.iter().enumerate() {
            let said = said_in(&format!("found{i}"), &files, "main.tex", text, engine);
            for wrong in ["not in this installation", "UNGELESEN", "never read"] {
                assert!(!said.contains(wrong), "{engine}: {text}\n{said}");
            }
        }
    }
}

/// Intuition: a name that fits no file is missing, as written and where it stands. `ü` in one character and `u` with
/// a combining mark are two names, as on a Linux disk.
#[test]
fn a_missing_file_with_an_umlaut_is_named_as_written() {
    if !installed() {
        return;
    }
    for engine in ["pdftex", "xetex", "luatex"] {
        let files = [("Zerlegtu\u{308}.tex", "x\n")];
        let said = said_in("missing", &files, "main.tex", &latex("", "\\input{Fehltä}\n\\input{Zerlegtü}"), engine);
        for (place, name) in
            [("main.tex:3:1:", "`Fehltä.tex` is not beside"), ("main.tex:4:1:", "`Zerlegtü.tex` is not beside")]
        {
            assert!(said.lines().any(|l| l.starts_with(place) && l.contains(name)), "{engine}: {said}");
        }
    }
}

/// Intuition: a file written under a name and read back under it holds the text written. The job's name and a written line
/// are bytes inside, text on the disk. Pins the contents list read back with each `ö` as two letters, and `\jobname`
/// with an umlaut unequal to the same letters typed.
#[test]
fn a_name_and_a_text_written_are_read_back() {
    if !installed() {
        return;
    }
    let name = "\\edef\\job{\\jobname}\\edef\\typed{\\detokenize{Jobä}}\\ifx\\job\\typed\\else\\errmessage{ANDERS}\\fi";
    let back = "\\newwrite\\strom\\immediate\\openout\\strom=\\detokenize{Ausä.tex} \\immediate\\write\\strom{\\string\\def\\string\\x{\\detokenize{Grö}}}\
                \\immediate\\closeout\\strom\\input{Ausä}\\edef\\x{\\detokenize\\expandafter{\\x}}\\edef\\y{\\detokenize{Grö}}\
                \\ifx\\x\\y\\else\\errmessage{ANDERS}\\fi";
    let rerun = "\\makeatletter\\AtBeginDocument{\\@ifundefined{r@k}{}{\\edef\\x{\\detokenize\\expandafter\\expandafter\
                 \\expandafter{\\csname r@k\\endcsname}}\\edef\\y{\\detokenize{{Grö}{1}}}\\ifx\\x\\y\\else\\errmessage{ANDERS}\\fi}}\n";
    let label = "\\protected@write\\@auxout{}{\\string\\newlabel{k}{{\\detokenize{Grö}}{1}}}\\ref{k}";
    for engine in ["pdftex", "xetex", "luatex"] {
        for (i, text) in [latex("", name), latex("", back), latex(rerun, label)].iter().enumerate() {
            let said = said_in(&format!("back{i}"), &[], "Jobä.tex", text, engine);
            assert!(!said.contains("ANDERS") && !said.contains("not in this installation"), "{engine}: {text}\n{said}");
        }
    }
}

/// Intuition: the LaTeX kernel makes bytes 128 to 255 active (utf8.def), so under pdfTeX they are the characters it
/// declares. An undeclared character, or a byte that is no UTF-8, is an error. Pins `★` and a Latin-1 part linted
/// without a finding where pdflatex stops.
#[test]
fn the_kernel_reads_utf8_under_pdftex() {
    if !installed() {
        return;
    }
    let fine = said_in("utf8", &[], "main.tex", &latex("", "\\textbf{ü} ä €, \\section{Größe}"), "pdftex");
    assert!(!fine.contains("error"), "{fine}");
    let star = said_in("star", &[], "main.tex", &latex("", "Hier ★ da"), "pdftex");
    assert!(star.contains("main.tex:3:6") && star.contains("Unicode character ★ (U+2605)"), "{star}");
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("edge-latin1"));
    let latin1 = |text: String| text.chars().map(|c| c as u8).collect::<Vec<u8>>();
    std::fs::write(dir.join("part.tex"), latin1("M\u{fc}ller\n".into())).unwrap();
    std::fs::write(dir.join("root.tex"), latex("", "\\input{part}")).unwrap();
    std::fs::write(dir.join("said.tex"), latin1(latex("\\usepackage[latin1]{inputenc}\n", "M\u{fc}ller"))).unwrap();
    for (file, invalid) in [("root.tex", true), ("said.tex", false)] {
        let out = crate::support::satex()
            .args(["lint", "--format", "compact", "-f", file])
            .current_dir(&dir)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        assert_eq!(said.contains("Invalid UTF-8 byte"), invalid, "{file}: {said}");
    }
    // The root's bytes are read once: inputenc's latin1 sees `ü` as one byte, not two.
    let said =
        crate::support::satex().args(["lint", "--format", "compact", "-f", "said.tex"]).current_dir(&dir).output();
    let said = String::from_utf8_lossy(&said.unwrap().stdout).into_owned();
    assert!(!said.contains("error"), "{said}");
    let set = crate::support::satex().args(["query", "typeset", "-f", "said.tex"]).current_dir(&dir).output();
    let set = String::from_utf8_lossy(&set.unwrap().stdout).into_owned();
    assert!(set.contains("Müller"), "{set}");
}

/// Intuition: the text typeset is the text a reader sees, not the bytes read. Pins `satex query typeset` and the hover
/// showing `Ã¼` for `ü`.
#[test]
fn typeset_text_is_shown_as_characters() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("edge-typeset"));
    std::fs::write(dir.join("main.tex"), latex("", "Siehe \\textbf{ü} und ß.")).unwrap();
    let out = crate::support::satex().args(["query", "typeset", "-f", "main.tex"]).current_dir(&dir).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(!said.contains('Ã') && said.contains('ß'), "{said}");
}

/// Intuition: each engine writes its own characters. `pdflatex` (cp227.tcx) shows bytes 128-255, XeTeX and LuaTeX write
/// UTF-8. Pins `ö` in the `.aux` as `^^c3^^b6` or `^^f6`, which another engine reads as a byte that is no UTF-8.
#[test]
fn a_written_umlaut_stands_in_the_file_as_itself() {
    if !installed() {
        return;
    }
    let text = latex("", "\\makeatletter\\immediate\\write\\@auxout{\\string\\typeout{\\detokenize{Grö}}}");
    for engine in [Engine::PdfTeX, Engine::XeTeX, Engine::LuaTeX] {
        let cfg = Config { engine: Some(engine), ..crate::support::config() };
        let analysis = Machine::analyze(&text, Some(std::path::Path::new("main.tex")), &cfg);
        let aux = analysis.written.iter().find(|(name, _)| name == "main.aux").and_then(|(_, t)| t.clone());
        assert!(aux.as_deref().is_some_and(|t| t.contains("{Grö}")), "{engine:?}: {aux:?}");
    }
}

/// The paragraphs `satex query typeset` shows for `body`, marks and trailing space aside.
fn typeset(tag: &str, preamble: &str, body: &str) -> Vec<String> {
    typeset_by(tag, &[], preamble, body)
}

/// [`typeset`] with settings (`--set engine=luatex`).
fn typeset_by(tag: &str, set: &[&str], preamble: &str, body: &str) -> Vec<String> {
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join(tag));
    std::fs::write(dir.join("main.tex"), latex(preamble, body)).unwrap();
    let args = ["query", "typeset", "--format", "json", "-f", "main.tex"];
    let out = crate::support::satex().args(args).args(set).current_dir(&dir).output().unwrap();
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    let paragraphs = rows.iter().filter(|r| r["kind"] == "paragraph");
    paragraphs.map(|r| r["detail"].as_str().unwrap().trim().replace('·', "")).collect()
}

/// Intuition: `\unskip` takes a space off the page, and one set in its place is one space, not two. Texts are those of
/// `pdftotext` on pdflatex's PDF. Pins `a  bold` for `a \textbf{bold}`, where `\sw@slant` takes the space and puts it back.
#[test]
fn a_space_taken_off_and_put_back_is_one_space() {
    if !installed() {
        return;
    }
    let commands = ["textbf", "texttt", "textsc", "textsf", "textrm", "textup", "textmd", "textit", "emph"];
    let body: String = commands.iter().map(|c| format!("a \\{c}{{x}} b\n\n")).collect();
    let body =
        format!("{body}a \\unskip b\n\na \\unskip\\hskip 3pt b\n\na\\hskip 3pt\\unskip b\n\na \\unskip\\unskip{{}} b");
    let mut want = vec!["a x b"; commands.len()];
    want.extend(["ab", "a b", "ab", "a b"]);
    assert_eq!(typeset("edge-unskip", "", &body), want);
}

/// Intuition: an accent over a letter reads as the accented letter, whether the font holds it (T1) or `\accent` builds
/// it (OT1), and an interword space is a space in every encoding. Pins `Gro` for `Grö` under OT1, and `²` for `š` under T1.
#[test]
fn an_accented_letter_is_one_character() {
    if !installed() {
        return;
    }
    let body = "Größe \\\"u \\'e \\`{\\i} \\v{s} \\H o \\=a Ä\n\n\\textbf{Äpfel} \\MakeUppercase{ü}";
    for preamble in ["", "\\usepackage[T1]{fontenc}"] {
        assert_eq!(typeset("edge-accent", preamble, body), ["Größe ü é ì š ő ā Ä", "Äpfel Ü"], "{preamble}");
    }
    let visible = typeset("edge-visible", "\\usepackage[T1]{fontenc}", "a\\char32 b \\l");
    assert_eq!(visible, ["a␣b ł"]);
}

/// Intuition: a symbol of a TS1 font is the character LaTeX says its command stands for: `$` in `\lstinline` is
/// `\textdollar`, slot 36. Its `tuenc.def` says so for all but the commands below, which Unicode or LaTeX has no
/// character for. Pins `$` as U+FFFD where no XeTeX kernel can be built (the browser), and `'` and `` ` `` everywhere.
#[test]
fn every_ts1_symbol_latex_names_a_character_for_is_that_character() {
    if !installed() {
        return;
    }
    const NAMELESS: [&str; 28] = [
        "textcapitalcompwordmark",
        "textascendercompwordmark",
        "textquotestraightbase",
        "textquotestraightdblbase",
        "texttwelveudash",
        "textthreequartersemdash",
        "textdblhyphen",
        "textzerooldstyle",
        "textoneoldstyle",
        "texttwooldstyle",
        "textthreeoldstyle",
        "textfouroldstyle",
        "textfiveoldstyle",
        "textsixoldstyle",
        "textsevenoldstyle",
        "texteightoldstyle",
        "textnineoldstyle",
        "textlbrackdbl",
        "textrbrackdbl",
        "textborn",
        "textdied",
        "textleaf",
        "textdblhyphenchar",
        "textdollaroldstyle",
        "textcentoldstyle",
        "textguarani",
        "textpilcrow",
        "textcopyleft",
    ];
    let of = |file: &str| {
        let found = std::process::Command::new("kpsewhich").arg(file).output().expect("kpsewhich runs");
        std::fs::read_to_string(String::from_utf8(found.stdout).unwrap().trim()).expect("ts1enc.def")
    };
    let slots: Vec<(String, u32)> = of("ts1enc.def")
        .lines()
        .filter_map(|l| l.strip_prefix("\\DeclareTextSymbol{\\")?.split_once("}{TS1}{"))
        .map(|(command, slot)| (command.to_string(), slot[..slot.find('}').unwrap()].parse().unwrap()))
        .collect();
    assert!(slots.len() > 100, "{}", slots.len());
    for family in ["\\rmfamily", "\\sffamily", "\\ttfamily"] {
        let body: String =
            slots.iter().map(|(_, n)| format!("{family}\\fontencoding{{TS1}}\\selectfont\\char{n}\n\n")).collect();
        let shown = typeset("edge-ts1", "", &body);
        assert_eq!(shown.len(), slots.len(), "{shown:?}");
        let unknown =
            slots.iter().zip(&shown).filter(|(_, s)| s.contains('\u{FFFD}')).map(|((command, _), _)| command.as_str());
        assert_eq!(unknown.collect::<Vec<_>>(), NAMELESS, "{family}");
        let shows = |command: &str| shown[slots.iter().position(|(c, _)| c == command).unwrap()].as_str();
        let some = ["textdollar", "textquotesingle", "textasciigrave", "texteuro", "textohm"].map(shows);
        assert_eq!(some, ["$", "'", "`", "€", "\u{2126}"], "{family}");
    }
    let listed = typeset("edge-ts1-listing", "\\usepackage{listings}", "\\lstinline|\\section{x} 100% & $|");
    assert_eq!(listed, ["\\section{x} 100% & $"]);
}

/// Intuition: a bad byte is reported where it stands, in its file, by every engine: pdflatex stops there, xelatex puts
/// U+FFFD, lualatex stops. Pins the error at the `\input` that read the file, and no word at all under XeTeX or, for
/// the document's own file, under any Unicode engine.
#[test]
fn a_byte_that_is_no_utf8_is_named_in_its_own_file() {
    if !installed() {
        return;
    }
    let dir = crate::support::scratch_dir(crate::support::tmp_root().join("edge-place"));
    std::fs::write(dir.join("part.tex"), b"Gut.\n\nM\xfcller\n").unwrap();
    std::fs::write(dir.join("main.tex"), latex("", "Top\n\\input{part}\nEnd \\undefined")).unwrap();
    for (engine, says) in [("pdftex", "Invalid UTF-8 byte \"FC"), ("xetex", "bytes that are not UTF-8 (1)")] {
        let engine = format!("engine={engine}");
        let args = ["lint", "--format", "compact", "--set", &engine, "-f", "main.tex"];
        let out = crate::support::satex().args(args).current_dir(&dir).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        let line = said.lines().find(|l| l.contains(says)).unwrap_or_else(|| panic!("{engine}: {said}"));
        assert!(line.starts_with("part.tex:3:2:"), "{engine}: {line}");
        assert!(said.contains("main.tex:5:"), "the error after it keeps its place: {said}");
    }
    std::fs::write(dir.join("own.tex"), b"\\relax\n M\xfcller\n\\end\n").unwrap();
    for engine in ["engine=luatex", "engine=xetex"] {
        let args = ["lint", "--set", engine, "-f", "own.tex"];
        let out = crate::support::satex().args(args).current_dir(&dir).output().unwrap();
        let said = [out.stdout, out.stderr].map(|o| String::from_utf8_lossy(&o).into_owned()).concat();
        assert!(said.contains("not UTF-8") || said.contains("invalid-utf8"), "{engine}: {said}");
    }
}

/// Intuition: `\the` of a number that may be several values names them, not a bare `⟨?⟩`, and still covers what pdflatex
/// sets. A count a loop advances may wrap past 2147483647 (tex.web § 1238), so it may be any number. Pins `⟨0 or 1⟩`,
/// `⟨0 to 1999⟩` and `⟨any number⟩`.
#[test]
fn a_number_of_several_values_types_them() {
    if !installed() {
        return;
    }
    let pre = "\\newcount\\a \\newcount\\hits\n\\def\\try{\\ifnum\\pdfuniformdeviate 2>0 \\advance\\hits1 \\expandafter\\try\\fi}\n";
    let body = "\\a=\\pdfuniformdeviate 2 A: \\the\\a.\n\n\\a=\\pdfuniformdeviate 2000 B: \\number\\a.\n\n\\try H: \\the\\hits.";
    assert_eq!(typeset("edge-number", pre, body), ["A: ⟨0 or 1⟩.", "B: ⟨0 to 1999⟩.", "H: ⟨any number⟩."]);
    assert_eq!(satex::queries::query::typeset_verdict("A: ⟨0 or 1⟩.", "A: 1."), "covers");
}

/// Intuition: a text symbol's character is on the page whichever way the kernel reaches its slot. Once hyperref's
/// encodings declare the symbol too, the kernel builds the name `\T1\textendash` from the document's token. Pins
/// `AB, q.` for `A–B, “q”.` (pdflatex): the dash of every page range and the quotes of every title in a bibliography.
#[test]
fn a_text_symbol_reached_by_a_built_name_is_set() {
    if !installed() {
        return;
    }
    let body = "A\\textendash B, \\textquotedblleft q\\textquotedblright.";
    let got = typeset("built-symbol", "\\usepackage[T1]{fontenc}\\usepackage{hyperref}", body);
    assert_eq!(got, ["A–B, “q”."], "{got:?}");
}

/// Intuition: LaTeX's Unicode fonts ask for TeX's ligatures as a font feature (`+tlig`, `mapping=tex-text`), not
/// through TFM ligature tables. Read without it, every LuaLaTeX and XeLaTeX document showed ``` ``x'' ``` and `--` where the
/// engines set quotes and dashes. Pins `A “x” – y ’s—z` under both.
#[test]
fn a_unicode_font_sets_tex_ligatures() {
    if !installed() {
        return;
    }
    for engine in ["luatex", "xetex"] {
        let set = format!("engine={engine}");
        let got = typeset_by(&format!("edge-tlig-{engine}"), &["--set", &set], "", "A ``x'' -- y 's---z");
        assert_eq!(got, ["A “x” – y ’s—z"], "{engine}");
    }
}

/// Intuition: text the run cannot know (a token list of unknown content) still stands on the page. Set as nothing, the
/// paragraph read as sure text with the hole silently gone. Pins `A [⟨?⟩] B` under pdfTeX and LuaTeX, where both gave
/// `A [] B`, and that the hole may be empty: it covers `A [] B` as well as `A [xy] B`.
#[test]
fn unknown_text_is_a_hole_not_nothing() {
    if !installed() {
        return;
    }
    let pre = "\\ifdefined\\pdfuniformdeviate\\else\\let\\pdfuniformdeviate\\uniformdeviate\\fi\n";
    let body = "A [\\the\\toks\\pdfuniformdeviate 9] B";
    for engine in ["pdftex", "luatex"] {
        let set = format!("engine={engine}");
        assert_eq!(typeset_by(&format!("edge-hole-{engine}"), &["--set", &set], pre, body), ["A [⟨?⟩] B"], "{engine}");
    }
    for engine_set in ["A [] B", "A [xy] B"] {
        assert_eq!(satex::queries::query::typeset_verdict("A [⟨?⟩] B", engine_set), "covers", "{engine_set}");
    }
}

/// Intuition: after `\ifodd…\tt\fi`-like code the current font is one of two. Read as `\nullfont`, or as the font
/// before, the text claimed one of their ligatures: what the fonts set differently is unknown, what they agree on
/// is not.
#[test]
fn an_unknown_current_font_reads_as_unknown() {
    if !installed() {
        return;
    }
    let preamble = "\\font\\t=cmtt10 \\font\\r=cmr10\n";
    let got = typeset("font-unknown", preamble, "\\r \\ifodd\\pdfuniformdeviate2 \\t\\fi a--b xy");
    assert_eq!(got, ["a\u{FFFD}\u{FFFD}b xy"]);
}

/// Intuition: a raw `\font` switch moves no NFSS macro. Watched by those alone, `\t a--b` kept the font before and
/// claimed the dash cmtt does not set.
#[test]
fn a_raw_font_switch_is_seen() {
    if !installed() {
        return;
    }
    assert_eq!(typeset("font-raw", "\\font\\t=cmtt10\n", "x \\t a--b"), ["x a--b"]);
}

/// Intuition: a command name ends at the first character that is no letter, so a wrong category cuts the name short
/// or makes it too long. Bug pinned: under XeLaTeX `\\définir` was read as `\\d` and `\\LaTeX–based` as one name.
/// The categories are the installed xetex's own.
#[test]
fn xelatex_letters_beyond_ascii_are_the_kernels() {
    if !installed() {
        return;
    }
    let probe = ['é', 'ÿ', 'ª', '×', '«', '–', '„', 'я', '中', '\u{301}', '、', 'ⅷ', '€'];
    let ask: Vec<String> = probe.iter().map(|&c| format!("\\the\\catcode\"{:X}", u32::from(c))).collect();
    let source = format!(
        "\\documentclass{{article}}\\begin{{document}}\\def\\définir{{y}}\\edef\\x{{{},\\définir,\\TeX–}}\\end{{document}}",
        ask.join(",")
    );
    let cfg = Config { engine: Some(Engine::XeTeX), ..crate::support::config() };
    let read = body(&Machine::analyze(&source, None, &cfg), "x");
    let read: Vec<&str> = read.split(',').take(probe.len() + 1).collect();
    let ask = format!("\\edef\\out{{{}}}", ask.join(","));
    let Some(want) = crate::support::engine_out("xetex", &ask) else { return };
    assert_eq!(read[..probe.len()], want.split(',').take(probe.len()).collect::<Vec<_>>()[..]);
    assert_eq!(read[probe.len()], "y", "`\\définir` is one name");
}
