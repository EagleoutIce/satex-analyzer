//! Manuals in plain LaTeX: a heading or a list item labelled with one
//! command documents it in the prose below (`\subsection{\cs{pdfpagewidth}}`
//! in the pdfTeX manual, `\item[\cs{vskip}]` in TeX by Topic's glossary).

use std::path::Path;

use super::markup::{Places, description, group, quoted, render};
use super::{Audience, DocPlugin, Entry};
use crate::project::config::DocsConfig;

pub struct Labels;

/// How many paragraphs below a label its description may start: past a syntax line.
const PARAGRAPHS: usize = 3;

impl DocPlugin for Labels {
    fn mine(&self, config: &DocsConfig, file: &Path, text: &str, out: &mut Vec<Entry>) {
        let from = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let (doc, places) = Places::of(file, text);
        for label in &config.labels {
            let open = format!("\\{label}");
            for (at, _) in doc.match_indices(&open).filter(|(at, _)| !quoted(&doc, *at)) {
                let rest = &doc[at + open.len()..];
                // `\item` and `\section`, not `\itemsep` or `\sectionmark`
                if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
                    continue;
                }
                let rest = rest.strip_prefix('*').unwrap_or(rest);
                // `\item[label]`, `\section{title}`
                let Some((head, after)) = group(rest, '[', ']').or_else(|| group(rest, '{', '}')) else { continue };
                // a list item labelled with a bare word documents an option (grfguide's `\item[draft]`)
                let name = match command(head) {
                    Some(name) => name,
                    None if label == "item" => match option_word(head) {
                        Some(word) => format!("option:{word}"),
                        None => continue,
                    },
                    None => continue,
                };
                // its prose ends at the next label of its kind
                let after = after.split(open.as_str()).next().unwrap_or(after);
                // a label without prose (an option list's `\item[\cs{x}]`) says nothing of it
                let Some(text) = paragraphs(untagged(after), &name) else { continue };
                out.push(Entry {
                    name,
                    usage: None,
                    text: Some(text),
                    audience: Audience::User,
                    from: from.clone(),
                    link: None,
                    at: Some(places.at(at)),
                });
            }
        }
    }
}

/// The option a list item's label names: one word of letters, digits and `-`, plain or in typewriter type.
fn option_word(head: &str) -> Option<String> {
    let word = render(head, true).trim().trim_matches(['`', '|']).to_string();
    let plain = !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    plain.then_some(word)
}

/// The command a label is and nothing else, without its backslash: `\cs{x}`, `\verb|\x|`, `|\x|`.
fn command(head: &str) -> Option<String> {
    // a heading in typewriter type spells the backslash out (xstring: `\ttfamily\textbackslash IfSubStr`)
    let plain = head.replace("\\textbackslash ", "\\").replace("\\textbackslash", "\\");
    let plain = ["family", "series", "shape"].iter().fold(plain, |h, end| {
        let at = h.find(&format!("{end}\\")).map(|i| i + end.len());
        let font = at.and_then(|at| h[..at].rfind('\\').map(|s| (s, at)));
        font.map_or(h.clone(), |(s, at)| format!("{}{}", &h[..s], &h[at..]))
    });
    let shown = if plain.trim().starts_with('\\') && plain != head { plain } else { render(head, true) };
    let name = shown.trim().strip_prefix('\\')?;
    let word = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphabetic() || c == '@');
    let symbol = name.chars().count() == 1 && !name.starts_with(char::is_alphanumeric);
    (word || symbol).then(|| name.to_string())
}

/// `text` past a leading tag with one argument (TeX by Topic's `\gr{primitive command}`).
fn untagged(text: &str) -> &str {
    let t = text.trim_start();
    let Some(cs) = t.strip_prefix('\\') else { return text };
    let len = cs.chars().take_while(char::is_ascii_alphabetic).count();
    match (len, group(&cs[len..], '{', '}')) {
        (1.., Some((_, rest))) if !rest.trim_start().is_empty() => rest,
        _ => text,
    }
}

/// The first of the paragraphs below a label that reads as a description of `name`.
fn paragraphs(text: &str, name: &str) -> Option<String> {
    text.trim_start_matches([' ', '\n'])
        .split("\n\n")
        .take(PARAGRAPHS)
        .find_map(|p| description(p.trim_start_matches(' '), Some(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// grfguide lists a package's options as `\item[draft]` with prose: each is an option's
    /// documentation. Pins `\usepackage[draft]{graphicx}`, whose option had no hover (2026-12-17).
    #[test]
    fn items_of_one_word_document_an_option() {
        let tex = "\\begin{description}\n\\item[draft] Suppress all the `special' features.\n\\item[final] The opposite of |draft|.\n\\end{description}\n";
        let mut out = Vec::new();
        Labels.mine(&DocsConfig::default(), Path::new("grfguide.tex"), tex, &mut out);
        let text = |n: &str| out.iter().find(|e| e.name == n).and_then(|e| e.text.clone());
        assert!(text("option:draft").is_some_and(|t| t.starts_with("Suppress all")), "{out:?}");
        assert!(text("option:final").is_some(), "{out:?}");
    }

    /// pdfTeX's manual heads each primitive with it and a syntax line; TeX
    /// by Topic's glossary labels items with it and a grammar tag. Both
    /// describe it in the prose after.
    #[test]
    fn headings_and_items_document_their_command() {
        let tex = "\\subsection{\\cs{pdfpagewidth}}\n\\pdftexprimitive{\\Syntax{\\cs{pdfpagewidth} \\Whatever{dimen}}}\n\nThis dimension parameter specifies the page width. More.\n\n\\section{Document info}\n\\begin{description}\n\\item [\\cs{vskip}]\n  \\gr{vertical command}\n  Skip vertically.\n\\item[\\cs{-}] Discretionary hyphen.\n\\item[two words] Not a command.\n\\itemsep\n\\end{description}\n";
        let mut out = Vec::new();
        Labels.mine(&DocsConfig::default(), Path::new("manual.tex"), tex, &mut out);
        let text = |n: &str| out.iter().find(|e| e.name == n).and_then(|e| e.text.clone());
        assert_eq!(text("pdfpagewidth").as_deref(), Some("This dimension parameter specifies the page width."));
        assert_eq!(text("vskip").as_deref(), Some("Skip vertically."));
        assert_eq!(text("-").as_deref(), Some("Discretionary hyphen."));
        // a heading of words names no command
        assert_eq!(out.len(), 3, "{out:?}");
    }

    /// xstring's manual heads a command with `\ttfamily\textbackslash name`:
    /// the font switch and the spelled-out backslash still name the command.
    #[test]
    fn headings_in_typewriter_type_name_their_command() {
        assert_eq!(command("\\ttfamily\\textbackslash IfSubStrBefore").as_deref(), Some("IfSubStrBefore"));
        assert_eq!(command("\\bfseries\\ttfamily\\textbackslash x").as_deref(), Some("x"));
        assert_eq!(command("\\ttfamily Introduction"), None);
    }
}
