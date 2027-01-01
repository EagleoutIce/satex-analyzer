//! Manuals in plain LaTeX: a heading or a list item labelled with one
//! command documents it in the prose below (`\subsection{\cs{pdfpagewidth}}`
//! in the pdfTeX manual, `\item[\cs{vskip}]` in TeX by Topic's glossary).

use std::path::Path;

use super::markup::{Places, description, group, implementation, render, unquoted};
use super::{Audience, DocPlugin, Entry, stem};
use crate::project::config::DocsConfig;

pub struct Labels;

/// How many paragraphs below a label its description may start: past a syntax line.
const PARAGRAPHS: usize = 3;

impl DocPlugin for Labels {
    fn mine(&self, config: &DocsConfig, file: &Path, text: &str, out: &mut Vec<Entry>) {
        let from = stem(file);
        let (doc, places) = Places::of(file, text);
        let code = implementation(&doc);
        // what a list of names says of each comes after what is said of one alone
        let mut shared = Vec::new();
        for label in &config.labels {
            let open = format!("\\{label}");
            for at in unquoted(&doc, &open) {
                let rest = &doc[at + open.len()..];
                // `\item` and `\section`, not `\itemsep` or `\sectionmark`
                if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
                    continue;
                }
                let rest = rest.strip_prefix('*').unwrap_or(rest);
                // `\item[label]`, `\section{title}`
                let Some((head, after)) = group(rest, '[', ']').or_else(|| group(rest, '{', '}')) else { continue };
                // a list item labelled with a bare word documents an option (grfguide's `\item[draft]`)
                // and a heading may say so (footmisc's `\subsection{Option \texttt{side}}`)
                let options = || match label.as_str() {
                    "item" => option_words(head),
                    _ => option_heading(head),
                };
                let names = match command(head) {
                    Some(name) => vec![name],
                    None => options().into_iter().map(|word| format!("option:{word}")).collect(),
                };
                // its prose ends at the next label of its kind
                let mut after = after.split(open.as_str()).next().unwrap_or(after);
                // an option's section also ends at an outer heading, and at code
                if label != "item" && names.first().is_some_and(|n| n.starts_with("option:")) {
                    let outer = config.labels.iter().filter(|l| *l != "item").take_while(|l| *l != label);
                    for end in outer.map(|l| format!("\\{l}")).chain(["\\begin{macrocode}".to_string()]) {
                        after = after.split(&end).next().unwrap_or(after);
                    }
                }
                // a label without prose (an option list's `\item[\cs{x}]`) says nothing of it
                let several = names.len() > 1;
                for name in names {
                    let mut prose = untagged(after).to_string();
                    // an item's prose may go on from its label (geometry's `\item[a4paper] specifies …`)
                    if let Some(option) =
                        name.strip_prefix("option:").filter(|o| label == "item" && o.contains(char::is_alphabetic))
                    {
                        let rest = unspaced(&prose);
                        if rest.starts_with(char::is_lowercase) {
                            prose = format!("|{option}| {rest}");
                        }
                    }
                    let Some(text) = paragraphs(&prose, &name) else { continue };
                    // a heading in the implementation part describes the option's code
                    let coded = name.starts_with("option:") && at >= code;
                    let found = if several { &mut shared } else { &mut *out };
                    found.push(Entry {
                        name,
                        usage: None,
                        text: Some(text),
                        audience: if coded { Audience::Code } else { Audience::User },
                        examples: Vec::new(),
                        from: from.clone(),
                        link: None,
                        at: Some(places.at(at)),
                    });
                }
            }
        }
        out.append(&mut shared);
    }
}

/// The options a list item's label names: words of letters, digits and `-`, plain or in typewriter type,
/// one or a list with commas. None if it says anything else.
fn option_words(head: &str) -> Vec<String> {
    let shown = render(head, true);
    let words: Vec<&str> =
        shown.split(',').map(|w| w.trim().trim_matches(['`', '|'])).filter(|w| !w.is_empty()).collect();
    let plain = |w: &&str| w.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if words.iter().all(plain) { words.into_iter().map(str::to_string).collect() } else { Vec::new() }
}

/// `text` past the space after an item's label: `~`, `\\` and its length.
fn unspaced(mut text: &str) -> &str {
    loop {
        text = text.trim_start();
        match text.strip_prefix('~').or_else(|| text.strip_prefix("\\\\")) {
            Some(rest) => text = group(rest, '[', ']').map_or(rest, |(_, after)| after),
            None => return text,
        }
    }
}

/// The options a heading is about and nothing else: `Option \texttt{side}`, `The \opt{lite} option`,
/// `Options |a| and |b|`. A name is marked up, so `The standard option` names none, and a heading that
/// says more (`The code that executes the \texttt{stable} option`) is no option's documentation.
/// `option` names what stands next to it (`\opt{fleqn} option and \cn{mathindent}`), and the `options`
/// of a single name are that name's own (`Package \pkg{fancyhdr} options`).
fn option_heading(head: &str) -> Vec<String> {
    const WORDS: &[&str] = &["the", "using", "package", "class", "and", "or", "option", "options"];
    let (mut names, mut said, mut rest) = (Vec::new(), String::new(), head);
    while let Some(c) = rest.chars().next() {
        let (marked, after) = if let Some(cs) = rest.strip_prefix('\\') {
            let len = cs.chars().take_while(char::is_ascii_alphabetic).count();
            let Some((arg, after)) = group(&cs[len..], '{', '}') else { return Vec::new() };
            // `\cs{footnotelayout}` beside the option is a command
            ((!["cs", "cmd"].contains(&&cs[..len])).then_some(arg), after)
        } else if let Some((arg, after)) = rest.strip_prefix('|').and_then(|r| r.split_once('|')) {
            (Some(arg), after)
        } else {
            said.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        };
        said.push(' ');
        rest = after;
        let Some(name) = marked.map(str::trim) else { continue };
        let word = name.strip_suffix('*').unwrap_or(name);
        if !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            names.push(name.to_string());
            // where the name stood
            said.push_str("\0 ");
        }
    }
    let said = said.to_ascii_lowercase();
    let words: Vec<&str> = said.split([' ', '\n', ',', '~']).filter(|w| !w.is_empty()).collect();
    if !words.iter().all(|w| *w == "\0" || WORDS.contains(w)) {
        return Vec::new();
    }
    let before = |at: usize| words[..at].iter().filter(|w| **w == "\0").count();
    if words.contains(&"options") {
        if names.len() < 2 {
            names.clear();
        }
    } else if let Some(at) = words.windows(2).position(|w| w == ["option", "\0"]) {
        names.drain(..before(at));
    } else {
        names.truncate(words.iter().position(|w| *w == "option").map_or(0, before));
    }
    names
}

/// The command a label is and nothing else, without its backslash: `\cs{x}`, `\verb|\x|`, `|\x|`.
pub(super) fn command(head: &str) -> Option<String> {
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
    let text = text.trim_start_matches([' ', '\n']);
    // each with what follows it, which a colon at its end announces
    let starts = std::iter::once(0).chain(text.match_indices("\n\n").map(|(i, _)| i + 2));
    starts.take(PARAGRAPHS).find_map(|at| description(text[at..].trim_start_matches(' '), Some(name)))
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

    /// geometry.dtx labels one item with every paper name, and its prose goes on from the label.
    #[test]
    fn an_item_of_a_list_of_words_documents_each() {
        let tex = "\\begin{Options}\n\\item[\\onlypre \\vtop{\\hbox{a4paper, a5paper,}\n\\hbox{b5paper}}]~\\\\[1ex]\n specifies paper name.\n\\item[see the list] specifies nothing.\n\\end{Options}\n";
        let mut out = Vec::new();
        Labels.mine(&DocsConfig::default(), Path::new("geometry.tex"), tex, &mut out);
        let said: Vec<_> = out.iter().map(|e| (e.name.as_str(), e.text.as_deref().unwrap_or_default())).collect();
        let text = |n: &str| format!("`{n}` specifies paper name.");
        let (a4, a5, b5) = (text("a4paper"), text("a5paper"), text("b5paper"));
        assert_eq!(said, [("option:a4paper", &*a4), ("option:a5paper", &*a5), ("option:b5paper", &*b5)]);
    }

    /// footmisc heads each option's documentation with it, once for users and once above its code.
    /// Pins `\usepackage[side]{footmisc}`, whose hover showed the comment on the code (2026-12-31).
    #[test]
    fn headings_document_their_options() {
        let names = |h: &str| option_heading(h).join(" ");
        assert_eq!(names("Option \\texttt{side}"), "side");
        assert_eq!(names("The \\texttt{symbol*} option"), "symbol*");
        assert_eq!(names("The \\opt{citation-order} option"), "citation-order");
        assert_eq!(names("Options \\texttt{abovefloats} and |belowfloats|"), "abovefloats belowfloats");
        assert_eq!(names("Option \\texttt{ragged} and \\cs{footnotelayout}"), "ragged");
        assert_eq!(names("The \\opt{fleqn} option and \\cn{mathindent}"), "fleqn");
        assert_eq!(names("\\tkzcname{tkzClip} and the option \\tkzname{space}"), "space");
        assert_eq!(names("Package \\pkg{fancyhdr} options"), "");
        for none in ["The standard option", "The code that executes the \\texttt{stable} option", "\\texttt{side}"] {
            assert_eq!(names(none), "", "{none}");
        }
        let dtx = "% \\subsection{Option \\texttt{side}}\n% This option sets footnotes in the margin.\n%\n% \\MaybeStop{}\n%\n% \\subsection{The \\texttt{side} option}\n% Simply changes a macro.\n";
        let mut out = Vec::new();
        Labels.mine(&DocsConfig::default(), Path::new("footmisc.dtx"), dtx, &mut out);
        let side: Vec<_> = out.iter().map(|e| (e.name.as_str(), e.audience)).collect();
        assert_eq!(side, [("option:side", Audience::User), ("option:side", Audience::Code)]);
        assert_eq!(out[0].text.as_deref(), Some("This option sets footnotes in the margin."));
    }

    /// An option's documentation is the prose of its own section: not of the next one (ccfonts' `boldsans`
    /// heads code only).
    #[test]
    fn an_option_heading_owns_its_section() {
        let dtx = "% \\subsection{Option \\texttt{bold}}\n%    \\begin{macrocode}\n\\DeclareOption{bold}{}\n%    \\end{macrocode}\n% \\subsubsection{Processing options}\n% Note that this must come first.\n% \\subsection{Option \\texttt{lang}}\n% Stored in a boolean.\n%    \\begin{macrocode}\n\\relax\n%    \\end{macrocode}\n% \\subsubsection{Option \\texttt{gold}}\n% \\section{Points}\n% The centers are here.\n";
        let mut out = Vec::new();
        Labels.mine(&DocsConfig::default(), Path::new("a.dtx"), dtx, &mut out);
        let got: Vec<_> = out.iter().map(|e| (e.name.as_str(), e.audience)).collect();
        assert_eq!(got, [("option:lang", Audience::User)]);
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
