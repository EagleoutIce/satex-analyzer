//! The engine of a document that names none is found by running it.

use crate::support::{installed, installed_file_has, scratch_dir, tmp_root};
use satex::analysis::facts::Code;
use satex::analysis::machine::{Analysis, Machine};
use satex::project::config::{Config, Engine};

fn run_with(name: &str, source: &str, cfg: &Config) -> Analysis {
    let dir = scratch_dir(tmp_root().join(format!("satex-engine-choice-{name}-{}", std::process::id())));
    let path = dir.join("main.tex");
    std::fs::write(&path, source).unwrap();
    Machine::analyze(source, Some(&path), cfg)
}

fn run(name: &str, source: &str) -> Analysis {
    run_with(name, source, &crate::support::config())
}

fn said(a: &Analysis) -> Vec<&str> {
    a.facts.diagnostics.iter().filter(|d| d.code == Code::ExpectedLoad).map(|d| d.message.as_str()).collect()
}

fn failed(a: &Analysis) -> bool {
    !a.stopped.is_empty() || a.facts.raised.iter().any(|r| r.certain)
}

fn document(preamble: &str, body: &str) -> String {
    format!("\\documentclass{{article}}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
}

#[track_caller]
fn chosen(name: &str, needs: &str, source: &str, engine: Engine) {
    if !installed() || !installed_file_has(needs, "") {
        return;
    }
    let a = run(name, source);
    assert_eq!(a.plugins.engine, engine, "{name}: {:?}", said(&a));
    assert!(!failed(&a), "{name}: {:?}", a.facts.raised.iter().map(|r| &r.text).collect::<Vec<_>>());
    let line = format!("% !TeX program = {}", engine.program());
    assert!(said(&a).iter().any(|m| m.contains(&line)), "{name}: {:?}", said(&a));
}

#[test]
fn a_font_package_is_read_with_xelatex() {
    chosen("fontspec", "fontspec.sty", &document("\\usepackage{fontspec}", "Hello."), Engine::XeTeX);
}

#[test]
fn a_language_package_is_read_with_xelatex() {
    let preamble = "\\usepackage{polyglossia}\n\\setmainlanguage{french}";
    chosen("polyglossia", "polyglossia.sty", &document(preamble, "Bonjour."), Engine::XeTeX);
}

#[test]
fn a_math_font_package_is_read_with_xelatex() {
    chosen("unicode-math", "unicode-math.sty", &document("\\usepackage{unicode-math}", "$x$"), Engine::XeTeX);
}

#[test]
fn a_package_for_xetex_alone_is_read_with_xelatex() {
    chosen("xecjk", "xeCJK.sty", &document("\\usepackage{xeCJK}", "Hello."), Engine::XeTeX);
}

#[test]
fn a_package_for_luatex_alone_is_read_with_lualatex() {
    let body = "\\begin{luacode}\ntex.sprint(\"a\")\n\\end{luacode}";
    chosen("luacode", "luacode.sty", &document("\\usepackage{luacode}", body), Engine::LuaTeX);
}

#[test]
fn a_primitive_of_another_engine_decides() {
    chosen("directlua", "article.cls", &document("", "\\directlua{tex.sprint(\"b\")}"), Engine::LuaTeX);
}

/// Both engines load fontspec, the primitive in the text then decides.
#[test]
fn what_follows_decides_between_two_engines() {
    let source = document("\\usepackage{fontspec}", "\\directlua{tex.sprint(\"b\")}");
    chosen("later", "fontspec.sty", &source, Engine::LuaTeX);
}

#[test]
fn a_document_for_every_engine_stays_with_the_default() {
    if !installed() {
        return;
    }
    let preamble = "\\usepackage{iftex}\n\\ifpdftex\\usepackage[T1]{fontenc}\\else\\usepackage{fontspec}\\fi\n\
                    \\ifdefined\\directlua\\directlua{x=1}\\fi";
    let a = run("every", &document(preamble, "Hello."));
    assert_eq!((a.plugins.engine, said(&a), failed(&a)), (Engine::PdfTeX, vec![], false));
}

#[test]
fn an_engine_the_user_names_is_kept_with_its_error() {
    if !installed() || !installed_file_has("fontspec.sty", "") {
        return;
    }
    let source = document("\\usepackage{fontspec}", "Hello.");
    let a = run("wrong-comment", &format!("% !TeX program = pdflatex\n{source}"));
    assert_eq!(a.plugins.engine, Engine::PdfTeX);
    assert!(failed(&a));
    assert!(said(&a).iter().any(|m| m.contains("xelatex") && m.contains("magic comment")), "{:?}", said(&a));
    let cfg = Config { engine: Some(Engine::PdfTeX), ..crate::support::config() };
    let a = run_with("wrong-setting", &source, &cfg);
    assert_eq!((a.plugins.engine, failed(&a)), (Engine::PdfTeX, true));
}

#[test]
fn an_error_of_every_engine_stays_the_default_s() {
    if !installed() {
        return;
    }
    for (name, preamble) in [
        ("fatal", "\\ExplSyntaxOn\n\\msg_new:nnn {my}{no}{Nothing~works}\n\\msg_fatal:nn {my}{no}\n\\ExplSyntaxOff"),
        ("error", "\\PackageError{my}{Nothing works}{}"),
    ] {
        let a = run(name, &document(preamble, "Hello."));
        assert_eq!((a.plugins.engine, said(&a), failed(&a)), (Engine::PdfTeX, vec![], true), "{name}");
    }
}

/// The choice is kept only while what decided stands.
/// LaTeX refuses the load in a group under every engine, and pdfTeX only has more to say after it.
#[test]
fn a_line_that_fails_under_every_engine_is_no_engine_s() {
    if !installed() {
        return;
    }
    let a = run("group", &document("\\begingroup\\usepackage{xcolor}\\endgroup", "x"));
    assert!(failed(&a));
    assert_eq!((a.plugins.engine, said(&a)), (Engine::PdfTeX, vec![]));
    // where pdfTeX stops at the package, the error before it decides nothing
    let both = document("\\nosuchcommand\n\\usepackage{polyglossia}\n\\setmainlanguage{french}", "x");
    if installed_file_has("polyglossia.sty", "") {
        assert_eq!(run("both", &both).plugins.engine, Engine::XeTeX);
    }
}

#[test]
fn a_choice_ends_with_its_cause() {
    if !installed() || !installed_file_has("fontspec.sty", "") {
        return;
    }
    let dir = scratch_dir(tmp_root().join(format!("satex-engine-choice-edit-{}", std::process::id())));
    let path = dir.join("main.tex");
    let cfg = crate::support::config();
    let engine = |source: String| {
        std::fs::write(&path, &source).unwrap();
        Machine::analyze(&source, Some(&path), &cfg).plugins.engine
    };
    let font = "\\usepackage{fontspec}";
    assert_eq!(engine(document(font, "Hello.")), Engine::XeTeX);
    assert_eq!(engine(document(font, "Hello again.")), Engine::XeTeX);
    assert_eq!(engine(document("", "Hello.")), Engine::PdfTeX);
    assert_eq!(engine(document("", "\\directlua{}")), Engine::LuaTeX);
    assert_eq!(engine(document("", "Hello.")), Engine::PdfTeX);
    assert_eq!(engine(format!("% !TeX program = pdflatex\n{}", document("", "\\directlua{}"))), Engine::PdfTeX);
}

/// `satex compile` builds with the engine that `satex lint` reads the document with.
#[test]
fn a_build_that_fails_is_built_with_the_engine_found() {
    if crate::support::missing(&["pdflatex", "xelatex"]) || !installed_file_has("fontspec.sty", "") {
        return;
    }
    let dir = scratch_dir(tmp_root().join(format!("satex-engine-choice-compile-{}", std::process::id())));
    std::fs::write(dir.join("main.tex"), document("\\usepackage{fontspec}", "Hello.")).unwrap();
    let out = crate::support::satex()
        .args(["--set", "compile.system=engine", "--set", "compile.wait=true", "compile", "main.tex"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{said}");
    assert!(dir.join("main.pdf").is_file(), "{said}");
    assert!(std::fs::read_to_string(dir.join("main.log")).unwrap().starts_with("This is XeTeX"), "{said}");
}

/// The advice beside a named engine goes with the error.
#[test]
fn the_advice_goes_with_the_error() {
    if !installed() || !installed_file_has("fontspec.sty", "") {
        return;
    }
    let dir = scratch_dir(tmp_root().join(format!("satex-engine-choice-advice-{}", std::process::id())));
    let (path, cfg) = (dir.join("main.tex"), crate::support::config());
    let advice = |preamble: &str| {
        let source = format!("% !TeX program = pdflatex\n{}", document(preamble, "Hello."));
        said(&Machine::analyze(&source, Some(&path), &cfg)).len()
    };
    assert_eq!((advice("\\usepackage{fontspec}"), advice("")), (1, 0));
}

/// A newer text cuts the runs at any point: the next run still finds the engine.
#[test]
fn a_cut_search_is_no_verdict() {
    if !installed() || !installed_file_has("fontspec.sty", "") {
        return;
    }
    let dir = scratch_dir(tmp_root().join(format!("satex-engine-choice-cut-{}", std::process::id())));
    let cfg = crate::support::config();
    let source = document("\\usepackage{fontspec}", "Hello.");
    // warm caches first, so that the cuts fall into the runs
    run("cut-warm", &source);
    for polls in [1u32, 30, 300, 3000, 30000] {
        let path = dir.join(format!("cut{polls}.tex"));
        std::fs::write(&path, &source).unwrap();
        let left = std::cell::Cell::new(polls);
        let stale = move || {
            left.set(left.get().saturating_sub(1));
            left.get() == 0
        };
        satex::analysis::probe::cancellable(Box::new(stale), || Machine::analyze(&source, Some(&path), &cfg));
        let whole = Machine::analyze(&source, Some(&path), &cfg);
        assert_eq!(whole.plugins.engine, Engine::XeTeX, "cut after {polls} polls");
    }
}

/// The playground starts again for each engine it tries.
#[test]
fn only_a_stop_or_a_missing_primitive_doubts_the_engine() {
    if !installed() || !installed_file_has("fontspec.sty", "") {
        return;
    }
    let mut cfg = crate::support::config();
    cfg.engine = Some(Engine::PdfTeX);
    let others = |name: &str, source: &str| {
        let doubt = satex::analysis::machine::Doubt::of(&run_with(name, source, &cfg), source);
        doubt.map(|d| d.others)
    };
    assert_eq!(others("doubt-own", &document("\\newcommand\\section{x}", "Hello.")), Some(vec![]));
    assert_eq!(others("doubt-none", &document("", "Hello.")), None);
    assert_eq!(others("doubt-stop", &document("\\usepackage{fontspec}", "Hello.")).map(|o| o.len()), Some(2));
    assert_eq!(others("doubt-name", &document("", "\\directlua{}")).map(|o| o.len()), Some(1));
}
