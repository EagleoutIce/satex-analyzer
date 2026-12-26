//! Preloaded formats: the `.fmt` files a build starts from instead of the
//! stock `latex`, such as the ones `mylatexformat` dumps from a document's own preamble.

use std::path::{Path, PathBuf};

/// A format file the build preloads and how satex learned of it: a `%&⟨format⟩`
/// line (web2c manual, "Format files"), `-fmt=` in the build configuration, or
/// `preload:` in it. `source` is the dumped preamble, which satex interprets in place of the `.fmt`.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Preload {
    pub name: String,
    #[serde(with = "crate::fixed::leaked")]
    pub how: crate::fixed::Str,
    pub source: Option<PathBuf>,
}

/// The `%&⟨format⟩` line: TeX honors it only as the file's very first line, before any other character.
pub fn requested(text: &str) -> Option<String> {
    let first = text.lines().next()?;
    let name = first.strip_prefix("%&")?.trim();
    // `%&latex -translate-file=…`: the format is the first word.
    let name = name.split_whitespace().next()?;
    (!name.is_empty()).then(|| name.to_string())
}

/// The `-fmt=⟨format⟩` a build configuration passes to the engine.
pub fn from_command(command: &str) -> Option<String> {
    command
        .split_whitespace()
        .find_map(|word| word.strip_prefix("-fmt=").or_else(|| word.strip_prefix("--fmt=")))
        .map(str::to_string)
}

/// Where a format dumped by `mylatexformat` stops: everything before the dump
/// point went into the `.fmt`, the rest is the document. `mylatexformat` ends
/// the preamble at `\endofdump`, a format dumped by hand at `\dump` (The
/// TeXbook, appendix A). A preamble with neither ends where the body begins.
pub fn dumped_part(text: &str) -> &str {
    // Offsets stand: a comment is blanked, not cut.
    let read = crate::engine::tex::uncommented_text(text);
    // `\dumpfile` is no `\dump`.
    let whole = |marker: &str, at: usize| {
        marker.ends_with('}') || !read[at + marker.len()..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '@')
    };
    let end = ["\\endofdump", "\\dump", "\\begin{document}"]
        .iter()
        .filter_map(|marker| read.match_indices(marker).map(|(at, _)| at).find(|&at| whole(marker, at)))
        .min();
    match end {
        Some(at) => &text[..at],
        None => text,
    }
}

impl Preload {
    /// The format to start from: what the source asks for, else what the build configuration passes.
    pub fn detect(text: &str, engine_command: Option<&str>, base: &Path, found: &super::Discovery) -> Option<Preload> {
        let (name, how) = match requested(text) {
            Some(name) => (name, "%& line"),
            None => (from_command(engine_command?)?, "build configuration"),
        };
        // Stock formats are already interpreted from `latex.ltx`; only the project's own need their source.
        if matches!(name.as_str(), "latex" | "pdflatex" | "lualatex" | "xelatex" | "tex" | "pdftex") {
            return None;
        }
        // The dumped preamble is the project file named after the format, beside the document or where the walk found it.
        let source = ["tex", "ltx"]
            .iter()
            .map(|extension| base.join(&name).with_extension(extension))
            .find(|path| path.is_file())
            .or_else(|| {
                found
                    .documents
                    .iter()
                    .chain(&found.inputs)
                    .find(|path| path.file_stem().is_some_and(|stem| stem == name.as_str()))
                    .cloned()
            });
        Some(Preload { name, how, source })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_nothing_for_a_stock_format() {
        let found = super::super::Discovery::default();
        assert!(Preload::detect("%&latex\n", None, Path::new("."), &found).is_none());
    }

    #[test]
    fn reads_the_format_line() {
        assert_eq!(requested("%&mypreamble\n\\section{a}\n").as_deref(), Some("mypreamble"));
        assert_eq!(requested("\n%&mypreamble\n"), None);
    }

    #[test]
    fn reads_the_engine_flag() {
        assert_eq!(from_command("pdflatex -fmt=mypreamble %S").as_deref(), Some("mypreamble"));
        assert_eq!(from_command("pdflatex %S"), None);
    }

    #[test]
    fn cuts_the_preamble_at_the_dump_point() {
        assert_eq!(dumped_part("\\usepackage{a}\n\\endofdump\n\\rest"), "\\usepackage{a}\n");
        assert_eq!(dumped_part("\\usepackage{a}\n\\begin{document}x"), "\\usepackage{a}\n");
    }

    #[test]
    fn cuts_at_the_first_marker_whichever_it_is() {
        assert_eq!(dumped_part("\\usepackage{a}\n\\begin{document}\\dump"), "\\usepackage{a}\n");
    }

    /// Intuition: TeX dumps where it reads `\dump`, not where a comment names it or a longer name
    /// begins with it. A cut there lost the macros after it, reported undefined in the document.
    #[test]
    fn a_comment_or_a_longer_name_is_no_dump_point() {
        for before in ["% then \\dump\n\\def\\a{}\n", "\\dumpfile\n", "\\%\\relax % \\begin{document}\n"] {
            assert_eq!(dumped_part(&format!("{before}\\dump\nrest")), before);
        }
    }
}
