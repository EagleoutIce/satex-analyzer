//! Chinese documents run to their end as the engines' do: complete, with no error TeX does not raise.

use satex::analysis::facts::Severity;
use satex::analysis::machine::Machine;
use satex::plugins::Kernel;
use satex::project::config::{Cache, Config, Engine, Load};

fn fresh(engine: Engine) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("satex-cjk-{}-{}", engine.as_str(), std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

const CTEX: &str = "\\documentclass{ctexart}\n\\begin{document}\n";

/// A Chinese page: headings, punctuation set by its glyphs (xeCJK), a kanji defined by a macro, a formula.
/// `most`: the steps past which its run is not done but cut or lost in forks, about twice the measured ones.
fn chinese(engine: Engine, preamble: &str, end: &str, most: u64) {
    complete(engine, &chinese_page(preamble, end), most, &[]);
}

fn chinese_page(preamble: &str, end: &str) -> String {
    format!(
        "{preamble}\\section{{引言}}\n中文排版测试。你好，世界！\\newcommand\\x{{中}}\\x\n\n\
        “引号”、《书名》（括号）与 English 混排，$x+y$。\n{end}\\end{{document}}\n"
    )
}

/// The run of `source` ends within `most` steps, and its errors and warnings are `said`, those of the engine.
fn complete(engine: Engine, source: &str, most: u64, said: &[&str]) {
    if !crate::support::installed() || !crate::support::ships_what_it_loads(std::path::Path::new("."), source) {
        return;
    }
    let cfg = Config {
        engine: Some(engine),
        cache: Cache { dir: Some(fresh(engine)), ..Default::default() },
        load: Load { packages: true, classes: true, ..Default::default() },
        ..crate::support::config()
    };
    crate::support::seed_kernel(&cfg);
    let analysis = Machine::analyze(source, None, &cfg);
    let errors: Vec<_> = analysis
        .facts
        .diagnostics
        .iter()
        .filter(|d| matches!(d.severity, Severity::Warning | Severity::Unsupported))
        .map(|d| (d.code, analysis.file_name(d.span.file).to_string(), d.span.line, d.message.clone()))
        .collect();
    let steps = analysis.steps - analysis.load_steps;
    assert!(errors.is_empty() || !said.is_empty(), "{}: {errors:#?}", engine.as_str());
    let findings: Vec<_> = satex::linter::lint(&analysis)
        .into_iter()
        .filter(|r| ["error", "warning"].iter().any(|s| r["severity"] == *s))
        .map(|r| format!("{} {}", r["code"], r["message"]))
        .collect();
    let as_said = findings.len() == said.len() && findings.iter().zip(said).all(|(f, s)| f.contains(s));
    assert!(as_said, "{}: {findings:#?}", engine.as_str());
    assert!(!analysis.stopped() && steps < most, "{}: {steps} steps, {:?}", engine.as_str(), analysis.limits);
}

/// An unknown glyph bound sent xeCJK's punctuation over every digit a number may start with, and the run into errors.
#[test]
fn ctexart_is_complete_under_xetex() {
    chinese(Engine::XeTeX, CTEX, "", 10_000_000);
}

#[test]
fn ctexart_is_complete_under_luatex() {
    chinese(Engine::LuaHBTeX, CTEX, "", 10_000_000);
}

#[test]
fn cjk_is_complete_under_pdftex() {
    let preamble = "\\documentclass{article}\n\\usepackage{CJKutf8}\n\\begin{document}\n\\begin{CJK*}{UTF8}{gbsn}\n";
    chinese(Engine::PdfTeX, preamble, "\\end{CJK*}\n", 10_000_000);
}

/// `ctexart` under upLaTeX, whose format and kanji tokens are pTeX's. LaTeX warns of the font ctex lacks.
#[test]
fn ctexart_is_complete_under_uptex() {
    complete(Engine::EUpTeX, &chinese_page(CTEX, ""), 10_000_000, &["JY2/zhrm/m/sl"]);
}

const JAPANESE: &str = "\\documentclass{jsarticle}\n\\begin{document}\n";

#[test]
fn jsarticle_is_complete_under_ptex() {
    let page =
        "\\section{はじめに}\nこれは日本語の文書です。「括弧」と、English の混在。漢字\nかな交じり文。$x+y$ の式。\n";
    complete(Engine::EPTeX, &format!("{JAPANESE}{page}\\end{{document}}\n"), 10_000_000, &[]);
}

/// pTeX's characters are those of JIS X 0208: platex stops at these four of the Chinese page (TeX Live 2026).
#[test]
fn a_character_outside_jis_is_an_error_under_ptex() {
    let lost = ["测 (U+6D4B)", "试 (U+8BD5)", "你 (U+4F60)", "书 (U+4E66)"];
    complete(Engine::EPTeX, &chinese_page(JAPANESE, ""), 10_000_000, &lost);
}

/// What `engine` without a format answers to kanji, codes, directions, JFM fonts and the end of a line, as
/// `ptex -ini` and `uptex -ini` do (TeX Live 2026).
fn kanji(engine: Engine, [yoko, tate]: [&str; 2], own: [&str; 4]) {
    if !crate::support::installed() || satex::project::paths::which(engine.as_str()).is_err() {
        return;
    }
    let source = [
        crate::support::PRELUDE,
        r"\font\r=cmr10 \r\jfont\j=",
        yoko,
        r" \j\tfont\t=",
        tate,
        r#" \t
\edef\codes{\jis"2422,\euc"A4A2,\kuten"0402,\tojis`あ,\kansuji1234,\number`漢}
\edef\cats{\the\kcatcode`漢 \the\kcatcode`あ \the\kcatcode`。}
\edef\tests{\string あ\ifx あい=\fi\ifcat あい=\fi\ifcat 漢あ=\fi\if あい=\fi\if ああ=\fi}
\edef\dirs{\ifydir y\fi\iftdir t\fi\ifddir d\fi\ifmdir m\fi\ifjfont\j j\fi\iftfont\j t\fi\iftfont\t T\fi}
\def\漢a{X}\def\漢字{Y}\edef\names{\漢a\漢字}
\setbox4\hbox{漢}\edef\sizes{\the\wd4,\the\ht4,\the\dp4,\ifybox4 y\fi\iftbox4 t\fi}
\edef\lines{漢
字 a
b}
\dimen0=1zw \edef\zw{\the\dimen0}
\setbox2\hbox{\tate \iftdir\global\let\i=T\fi 漢}\edef\turned{\meaning\i,\ifydir y\fi}
\kcatcode`漢=18 \edef\changed{\the\kcatcode`漢 \the\kcatcode`字}
"#,
    ]
    .concat();
    let cfg = Config { engine: Some(engine), kernel: Some(Kernel::None), ..crate::support::config() };
    let analysis = Machine::analyze(&source, None, &cfg);
    let [codes, sizes, zw, changed] = own;
    let rows = [
        ("codes", codes),
        ("cats", "161718"),
        ("tests", "あ=="),
        ("dirs", "yjT"),
        ("names", "XY"),
        ("sizes", sizes),
        ("lines", "漢字 a b"),
        ("zw", zw),
        ("turned", "the letter T,y"),
        ("changed", changed),
    ];
    let got = rows.map(|(name, _)| (name, crate::support::body(&analysis, name)));
    assert_eq!(got, rows.map(|(name, want)| (name, want.to_string())), "{}", engine.as_str());
}

#[test]
fn uptex_reads_kanji_as_unicode() {
    let own = ["12354,12354,12354,9250,一二三四,28450", "10.0pt,8.79999pt,1.2pt,y", "10.0pt", "1818"];
    kanji(Engine::EUpTeX, ["upjisr-h", "upjisr-v"], own);
}

#[test]
fn ptex_reads_kanji_as_euc() {
    let own = ["42146,42146,42146,9250,一二三四,46273", "9.62216pt,7.77588pt,1.38855pt,y", "9.62216pt", "1816"];
    kanji(Engine::EPTeX, ["min10", "tmin10"], own);
}

/// LuaHBTeX is LuaTeX but for its name and the HarfBuzz modules, as `luatex -ini` and `luahbtex -ini` say.
#[test]
fn luahbtex_says_what_it_is() {
    let source = [
        crate::support::PRELUDE,
        r"\directlua{tex.enableprimitives('',tex.extraprimitives())}",
        r"\edef\out{\directlua{tex.write(status.luatex_engine..' '..status.banner:sub(9,14)..' '..type(luaharfbuzz))}}",
    ]
    .concat();
    for (engine, want) in [(Engine::LuaTeX, "luatex LuaTeX nil"), (Engine::LuaHBTeX, "luahbtex LuaHBT table")] {
        let cfg = Config { engine: Some(engine), kernel: Some(Kernel::None), ..crate::support::config() };
        let analysis = Machine::analyze(&source, None, &cfg);
        assert_eq!(crate::support::body(&analysis, "out"), want);
    }
}

/// A document that names no engine runs on the one its class is written for. Pins that jsarticle, ujarticle,
/// utarticle and jlreq were read as pdfLaTeX's, with an error per kanji.
#[test]
fn a_japanese_class_chooses_its_engine() {
    let dir = crate::support::scratch_dir(std::env::temp_dir().join("satex-cjk-classes"));
    for (class, engine) in [
        ("{jsarticle}", Engine::EPTeX),
        ("[uplatex]{jsarticle}", Engine::EUpTeX),
        ("{tarticle}", Engine::EPTeX),
        ("{ujarticle}", Engine::EUpTeX),
        ("{utarticle}", Engine::EUpTeX),
        ("{jlreq}", Engine::EUpTeX),
        ("{article}", Engine::PdfTeX),
    ] {
        let text = if class == "{article}" { "text" } else { "これは日本語の文書です。" };
        let source = format!("\\documentclass{class}\n\\begin{{document}}\n{text}\n\\end{{document}}\n");
        if !crate::support::installed() || !crate::support::ships_what_it_loads(std::path::Path::new("."), &source) {
            continue;
        }
        let cfg = Config {
            engine: None,
            cache: Cache { dir: Some(dir.clone()), ..Default::default() },
            load: Load { packages: true, classes: true, ..Default::default() },
            ..crate::support::config()
        };
        crate::support::seed_kernel(&Config { engine: Some(engine), ..cfg.clone() });
        let analysis = Machine::analyze(&source, None, &cfg);
        assert_eq!(analysis.plugins.engine, engine, "{class}");
        let errors: Vec<_> = satex::linter::lint(&analysis).into_iter().filter(|r| r["severity"] == "error").collect();
        assert!(errors.is_empty(), "{class}: {errors:#?}");
    }
}

/// A finding stands where the reader looks for it, in a run made now and in one read from the cache. Pins
/// that the stored run of a document whose class chose upLaTeX counted columns in bytes: `\ref` stood at 9, not at 23.
#[test]
fn a_stored_japanese_run_keeps_its_columns() {
    let source = "\\documentclass{ujarticle}\n\\begin{document}\n\\section{序論}\\label{s}\n\
                  日本語の文章と English を混ぜる。第\\ref{s}節を見よ。\n\\end{document}\n";
    if !crate::support::installed() || !crate::support::ships_what_it_loads(std::path::Path::new("."), source) {
        return;
    }
    let dir = crate::support::scratch_dir(std::env::temp_dir().join("satex-cjk-stored"));
    std::fs::write(dir.join("doc.tex"), source).expect("doc.tex");
    let columns = || {
        let out = crate::support::satex()
            .args(["query", "occurrences", "--format", "json", "-f", "doc.tex", "--set", "limits.seconds=0"])
            .env("SATEX_CACHE", dir.join("cache"))
            .current_dir(&dir)
            .output()
            .expect("satex runs");
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).expect("rows");
        let of = |kind: &str| rows.iter().find(|r| r["kind"] == kind).and_then(|r| r["col"].as_u64());
        (of("label"), of("ref"))
    };
    assert_eq!((columns(), columns()), ((Some(13), Some(23)), (Some(13), Some(23))));
    let _ = std::fs::remove_dir_all(&dir);
}

/// ptex-base.ch: a direction set in a group is the list's, and the list's end or the alignment entry's gives it back;
/// an entry itself may set none. Each row as eptex writes it.
#[test]
fn a_direction_set_in_a_group_holds_to_the_end_of_its_list() {
    let source = [
        crate::support::PRELUDE,
        r"\catcode38=4 \def\d#1{\expandafter\xdef\csname r#1\endcsname{\iftdir t\fi\ifydir y\fi}}
\setbox1\vbox{\halign{#&#\cr\d a\tate\d b&\d c\cr{\tate\d d}\d e&\d f\cr}\d g}
\setbox1\hbox{\begingroup\tate\endgroup\d h\hbox{\d i\begingroup\yoko\endgroup\d j}\d k}\d l",
    ]
    .concat();
    let cfg = Config { engine: Some(Engine::EPTeX), kernel: Some(Kernel::None), ..crate::support::config() };
    let analysis = Machine::analyze(&source, None, &cfg);
    let got: String =
        ('a'..='l').map(|c| crate::support::body(&analysis, &format!("r{c}"))).collect::<Vec<_>>().concat();
    assert_eq!(got, "yyyttyyttyty");
}

/// PTeX turns a box set in a list of another direction, so its size depends on who asks (ptex-manual.pdf,
/// "Directions"). The values are those of `ptex -ini` (TeX Live 2026). Pins that one `\tate` anywhere made the size
/// and the direction of every box unknown, and that `{\tate}` ended with its group.
#[test]
fn a_box_is_read_in_the_direction_of_the_list_around_it() {
    if !crate::support::installed() || satex::project::paths::which("eptex").is_err() {
        return;
    }
    let source = [
        crate::support::PRELUDE,
        r"\def\mk#1{\setbox0\hbox to10pt{#1}\ht0=3pt \dp0=2pt }
\def\rd#1{\setbox8\hbox{#1\global\edef\x{\the\wd0,\the\ht0,\the\dp0}}}
\def\is{\ifybox0 y\fi\iftbox0 t\fi\ifdbox0 d\fi}
\setbox9\hbox{\tate}
\mk\yoko \edef\yy{\the\wd0,\the\ht0,\the\dp0,\is}\rd\tate\let\yt\x \rd\dtou\let\yd\x
\setbox1\copy0 \edef\copied{\the\wd1,\ifybox1 y\fi}
\setbox0\hbox{\tate\mk\relax\global\setbox2\box0}
\setbox0\hbox to10pt{\tate}\edef\tw{\is,\the\dp0}
\setbox0\hbox{\tate{\yoko}\global\edef\inner{\iftdir t\fi\ifydir y\fi}}
\setbox0\vbox{\tate\hbox{\global\edef\inherited{\iftdir t\fi}}}
\edef\void{\ifybox7 y\fi\iftbox7 t\fi.}
\setbox3\hbox{\hbox to10pt{\dtou}}\edef\holds{\the\ht3,\the\dp3}
{\tate}\edef\main{\iftdir t\fi}
\edef\bytes{\the\kcatcode65 \the\kcatcode226 }",
    ]
    .concat();
    let cfg = Config { engine: Some(Engine::EPTeX), kernel: Some(Kernel::None), ..crate::support::config() };
    let analysis = Machine::analyze(&source, None, &cfg);
    let rows = [
        ("yy", "10.0pt,3.0pt,2.0pt,y"),
        ("yt", "5.0pt,5.0pt,5.0pt"),
        ("yd", "5.0pt,10.0pt,0.0pt"),
        ("copied", "10.0pt,y"),
        ("tw", "t,0.0pt"),
        ("inner", "y"),
        ("inherited", "t"),
        ("void", "."),
        ("holds", "10.0pt,0.0pt"),
        ("main", "t"),
        ("bytes", "1818"),
    ];
    let got = rows.map(|(name, _)| (name, crate::support::body(&analysis, name)));
    assert_eq!(got, rows.map(|(name, want)| (name, want.to_string())));
}
