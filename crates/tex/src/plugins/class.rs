//! The engine a document's class runs on, for a document that names none itself.

use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

use crate::engine::tex::uncommented_text;
use crate::project::config::Engine;

/// A `filecontents` body, which is another file.
static CARRIED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)\\begin\{filecontents\*?\}.*?\\end\{filecontents\*?\}").expect("a pattern"));
static LOAD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\documentclass\s*(?:\[([^\]]*)\])?\s*\{\s*([^{}\\]+?)\s*\}").expect("a pattern"));
/// A program's name as a declared option, or as a key of `\DeclareKeys`.
static OPTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\Declare\w*Option\w*\*?\s*(?:\[[^\]]*\])?\s*\{(\w*latex)\}|^\s*(\w*latex)\s*\.[a-z_]+:[a-zA-Z]+")
        .expect("a pattern")
});

/// The class of `\documentclass` in `source` and its options.
pub fn named(source: &str) -> Option<(String, Vec<String>)> {
    // a carried file may be a document
    let preamble = source.split("\\begin{document}").next().filter(|p| !p.contains("{filecontents"));
    let code = uncommented_text(preamble.unwrap_or(source));
    let code = CARRIED.replace_all(&code, "");
    let found = LOAD.captures(&code)?;
    let options = found.get(1).map_or("", |o| o.as_str()).split(',').map(|o| o.trim().to_string()).collect();
    Some((found[2].to_string(), options))
}

/// The program that runs a document of this class where its author says so: an option that is a program's name
/// (`[uplatex]`), the format folder the class is in (TDS § 3.1, `tex/platex/`), the format its text needs
/// (`\NeedsTeXFormat{pLaTeX2e}`), or the first of the programs it declares options for, if pdfLaTeX is none of them.
pub fn program(options: &[String], path: &Path, text: &str) -> Option<(&'static str, Engine)> {
    let latex = |name: &str| Engine::named(name).filter(|(p, _)| p.contains("latex"));
    let other = |(_, engine): &(&str, Engine)| *engine != Engine::PdfTeX;
    if let Some(asked) = options.iter().find_map(|o| latex(o)) {
        return Some(asked);
    }
    let folders: Vec<&str> = path.iter().filter_map(|p| p.to_str()).collect();
    let format = folders.iter().rposition(|f| *f == "tex").and_then(|i| folders.get(i + 1));
    let folder = format.and_then(|f| Engine::named(f)).filter(|(_, e)| !matches!(e, Engine::PdfTeX | Engine::Tex));
    if let Some((_, engine)) = folder {
        return latex(engine.program());
    }
    let code = uncommented_text(text);
    let needs = code.lines().find_map(|l| l.split_once("\\NeedsTeXFormat")?.1.trim_start().strip_prefix('{'));
    let needs = needs.and_then(|n| latex(n.split_once('}')?.0.trim().trim_end_matches("2e"))).filter(other);
    needs.or_else(|| {
        let lines = code.lines().filter(|l| l.contains("latex"));
        let mut declared =
            lines.filter_map(|l| OPTION.captures(l).and_then(|c| latex(c.get(1).or_else(|| c.get(2))?.as_str())));
        let first = declared.next()?;
        std::iter::once(first).chain(declared).all(|p| other(&p)).then_some(first)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Japanese class runs on one family of engines, and its author says so in one of four places.
    /// Pins that pdfLaTeX was taken for `jsarticle`, `utarticle` and `jlreq`, with an error per character.
    #[test]
    fn a_class_says_which_program_runs_it() {
        let on = |options: &[&str], path: &str, text: &str| {
            let options: Vec<String> = options.iter().map(|o| o.to_string()).collect();
            program(&options, Path::new(path), text).map(|(p, _)| p)
        };
        let kernel = "\\NeedsTeXFormat{LaTeX2e}\n";
        let ptex = "%\\NeedsTeXFormat{LaTeX2e}\n\\NeedsTeXFormat{pLaTeX2e}\n\\DeclareOption{uplatex}{}\n";
        assert_eq!(on(&[], "/t/tex/platex/jsclasses/jsarticle.cls", ptex), Some("platex"));
        assert_eq!(on(&["a4paper", "uplatex"], "/t/tex/platex/jsclasses/jsarticle.cls", ptex), Some("uplatex"));
        assert_eq!(on(&[], "/t/tex/uplatex/base/utarticle.cls", ptex), Some("uplatex"));
        assert_eq!(on(&[], "/t/tex/luatex/luatexja/ltjsarticle.cls", kernel), Some("lualatex"));
        assert_eq!(on(&[], "/home/a/jsarticle.cls", ptex), Some("platex"));
        let keys = "  uplatex .code:n = { },\n  platex .code:n = { },\n  lualatex .code:n = { },\n";
        assert_eq!(on(&[], "/t/tex/latex/jlreq/jlreq.cls", keys), Some("uplatex"));
        let any = "\\DeclareOption{platex}{}\n\\DeclareOption{pdflatex}{}\n";
        assert_eq!(on(&[], "/t/tex/latex/bxjscls/bxjsarticle.cls", any), None);
        assert_eq!(on(&["12pt"], "/t/tex/latex/base/article.cls", kernel), None);
    }

    #[test]
    fn the_class_is_the_one_the_document_loads() {
        let source = "\\begin{filecontents*}{b.tex}\n\\documentclass{book}\n\\end{filecontents*}\n\
                      % \\documentclass{report}\n\\documentclass[a4paper,\n  uplatex]\n  {jsarticle}\n";
        let (class, options) = named(source).expect("a class");
        assert_eq!((class.as_str(), options), ("jsarticle", vec!["a4paper".to_string(), "uplatex".to_string()]));
        assert_eq!(named("\\documentclass{\\myclass}\n"), None);
    }
}
