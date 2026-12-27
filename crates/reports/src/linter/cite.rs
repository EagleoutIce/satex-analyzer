//! Citations in running text: names of published sources (`tex.web § 1034`,
//! `The TeXbook, chapter 18`, the e-TeX manual) become markdown links.
//! One pass shared by `satex-doc` (the wiki) and `lint --explain --format json` (the playground).

use std::fmt::Write as _;

use super::{Source, tex_web_section_line};

/// The manuals of eTeX and XeTeX, which have no [`Source`]; `doc/src/wiki/primitive-coverage.md.in` cites the same.
const ETEX_MANUAL_URL: &str = "https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf";
const XETEX_REFERENCE_URL: &str = "https://tug.org/xetex/";

/// SaTeX's own semantics, as the site serves `SEMANTICS.md`.
const SEMANTICS_URL: &str = "https://eagleoutice.github.io/satex-analyzer/SEMANTICS";

/// The sources whose bare name is a citation. `tex.web` and `pdfTeX manual` only name the document.
const BARE: &[Source] = {
    use Source::*;
    &[
        TeXWeb, TeXbook, Source2e, Fntguide, Usrguide, Clsguide, Interface3, L2tabu, Companion, Bibtex, Pdf,
        SiBrochure, TexLive, MikTeX,
    ]
};

/// The sources whose name is an ordinary word too (`xcolor` a color, `chktex` a linter): a citation only with a
/// section or a quoted title.
const QUALIFIED: &[Source] = {
    use Source::*;
    &[
        Siunitx, Microtype, Babel, Biblatex, Amsmath, Hyperref, Latexmk, Arara, Glossaries, Graphics, Lmodern, Pdftex,
        Luatex, Xcolor, Cleveref, Chktex, Csquotes,
    ]
};

/// A name the text may use, with the URL it resolves to and whether it is a citation on its own.
struct Alias {
    name: &'static str,
    url: &'static str,
    always: bool,
}

/// The names of [`BARE`] and [`QUALIFIED`] sources and the other spellings, longest first.
fn source_aliases() -> Vec<Alias> {
    let named = |always| move |s: &Source| Alias { name: s.as_str(), url: s.url(), always };
    let mut aliases: Vec<Alias> = BARE.iter().map(named(true)).chain(QUALIFIED.iter().map(named(false))).collect();
    let spelled = [
        ("pdfTeX manual", Source::Pdftex.url(), true),
        ("LuaTeX manual", Source::Luatex.url(), true),
        ("ChkTeX", Source::Chktex.url(), true),
        ("eTeX manual", ETEX_MANUAL_URL, true),
        ("e-TeX manual", ETEX_MANUAL_URL, true),
        ("etex_man", ETEX_MANUAL_URL, true),
        ("XeTeX reference", XETEX_REFERENCE_URL, true),
        ("SEMANTICS", SEMANTICS_URL, false),
    ];
    aliases.extend(spelled.map(|(name, url, always)| Alias { name, url, always }));
    aliases.sort_by_key(|a| std::cmp::Reverse(a.name.len()));
    aliases
}

/// The anchor a wiki gives a heading: lower case, punctuation dropped, spaces as `-`.
pub fn anchor(heading: &str) -> String {
    heading
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-')
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

/// `SEMANTICS § n`: the anchor of its heading `## n. …`.
fn semantics_section(n: &str) -> Option<String> {
    let prefix = format!("## {n}. ");
    let heading = include_str!(env!("SATEX_SEMANTICS")).lines().find(|l| l.starts_with(&prefix));
    heading.map(|l| anchor(l.trim_start_matches("## ")))
}

/// Links the citations of a page: `tex.web §§ 448–460`, `LuaTeX manual, "Macros"`, a source's bare name, or a bare `§`,
/// citing the heading's last source. Links and code stay, but for a `satex` run's.
pub fn linkify_citations(markdown: &str) -> String {
    let aliases = source_aliases();
    let mut out = String::with_capacity(markdown.len());
    let mut prose = String::new();
    let mut last_url: Option<String> = None;
    let mut in_fence = false;
    let mut is_run_fence = false;
    let mut fence_content = String::new();
    for line in markdown.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            out.push_str(&linkify_prose(&prose, &aliases, &mut last_url));
            prose.clear();
            if in_fence {
                // Closing fence. The opening line is already written. A run transcript
                // gets its `§` citations linked; anything else passes through byte for byte.
                if is_run_fence {
                    let linkified = linkify_prose(&fence_content, &aliases, &mut last_url);
                    out.push_str(&linkified);
                } else {
                    out.push_str(&fence_content);
                }
                out.push_str(line);
                fence_content.clear();
                in_fence = false;
                is_run_fence = false;
            } else {
                // Opening fence
                out.push_str(line);
                in_fence = true;
            }
            continue;
        }
        if in_fence {
            // Check if this is the first line of a run fence
            if fence_content.is_empty() && trimmed.starts_with("$") && trimmed.contains("satex") {
                is_run_fence = true;
            }
            fence_content.push_str(line);
            continue;
        }
        if trimmed.starts_with('#') {
            out.push_str(&linkify_prose(&prose, &aliases, &mut last_url));
            prose.clear();
            last_url = None;
        }
        prose.push_str(line);
    }
    out.push_str(&linkify_prose(&prose, &aliases, &mut last_url));
    out
}

/// The link to a section's line in tex.web; to the file for a number that is no section, as a version may be.
fn tex_web_url(section: u32) -> String {
    match tex_web_section_line(section) {
        Some(line) => format!("{}#L{line}", Source::TeXWeb.url()),
        None => Source::TeXWeb.url().to_string(),
    }
}

/// The sections a tex.web citation names, each with whether a dash joins it to the one before.
fn tex_web_numbers(cite: &str) -> Vec<(u32, bool)> {
    let mut out = Vec::new();
    let mut from = 0;
    for digits in cite.split(|c: char| !c.is_ascii_digit()).filter(|digits| !digits.is_empty()) {
        let at = digits.as_ptr().addr() - cite.as_ptr().addr();
        let is_range = !out.is_empty() && cite[from..at].contains(['-', '\u{2013}']);
        out.extend(digits.parse().ok().map(|n| (n, is_range)));
        from = at + digits.len();
    }
    out
}

/// What `text` has after space, if it starts with any.
fn spaced(text: &str) -> Option<&str> {
    Some(text.trim_start()).filter(|rest| rest.len() < text.len())
}

/// What `text` has after a section number, `12` or `3.1.4`; a full stop behind it is the sentence's.
fn number(text: &str) -> Option<&str> {
    let rest = text.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    let length = text[..text.len() - rest.len()].trim_end_matches('.').len();
    text.starts_with(|c: char| c.is_ascii_digit()).then(|| &text[length..])
}

/// What `text` has after numbers joined as in `448–460, 3.1 and 5`.
fn numbers(text: &str) -> Option<&str> {
    let mut rest = number(text)?;
    loop {
        let next = ["-", "\u{2013}", ",", "and"].iter().find_map(|join| rest.trim_start().strip_prefix(join));
        let Some(next) = next.and_then(|next| number(next.trim_start())) else { break };
        rest = next;
    }
    Some(rest)
}

/// What `text` has after `§ 3.1`, `§§ 448, 450` or `§ word`.
fn section(text: &str) -> Option<&str> {
    let named = text.strip_prefix('§')?.trim_start_matches('§').trim_start();
    numbers(named).or_else(|| {
        let length = named.find(|c: char| c.is_whitespace() || ",).\"".contains(c)).unwrap_or(named.len());
        (length > 0).then(|| &named[length..])
    })
}

/// What `text` has after `, "Macros"` or `, chapter 18`.
fn title(text: &str) -> Option<&str> {
    let named = text.strip_prefix(',')?.trim_start();
    if let Some(quoted) = named.strip_prefix('"') {
        return quoted.split_once('"').filter(|(title, _)| !title.is_empty()).map(|(_, rest)| rest);
    }
    let part = ["chapters", "chapter", "appendices", "appendix"].iter().find_map(|p| named.strip_prefix(p))?;
    let id = spaced(part)?.strip_prefix(|c: char| c.is_ascii_digit() || c.is_ascii_uppercase())?;
    Some(id.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.'))
}

/// What `text` has after an edition and `manual`, as in `ChkTeX 1.7.9 manual`.
fn qualifier(text: &str) -> &str {
    let text = spaced(text).and_then(number).unwrap_or(text);
    let manual = |word: &'static str| spaced(text)?.strip_prefix(word);
    manual("manual").or_else(|| manual("reference")).unwrap_or(text)
}

/// A piece of markdown that is, or may hold, a citation.
enum Token<'a> {
    /// A written link, by where it leads.
    Link(&'a str),
    Code,
    /// A standard's number, `ISO 32000-1`.
    Iso,
    Name(&'a Alias, Option<&'a str>),
    /// A section mark that names no source.
    Mark,
}

/// The token at the start of `here`, and what follows it.
fn token<'a>(here: &'a str, after_word: bool, aliases: &'a [Alias]) -> Option<(Token<'a>, &'a str)> {
    match here.chars().next()? {
        '[' => {
            let (url, rest) = here[1..].split_once(']')?.1.strip_prefix('(')?.split_once(')')?;
            Some((Token::Link(url), rest))
        }
        '`' => {
            // A doubled mark takes single ones inside, on one line.
            let doubled = here.strip_prefix("``").and_then(|inside| {
                let close = inside.match_indices("``").map(|(at, _)| at).find(|&at| at > 0)?;
                (!inside[..close].contains('\n')).then(|| &inside[close + 2..])
            });
            Some((Token::Code, doubled.or_else(|| Some(here[1..].split_once('`')?.1))?))
        }
        '§' => Some((Token::Mark, section(here)?)),
        _ if after_word => None,
        _ => {
            if let Some(rest) = here.strip_prefix("ISO").and_then(spaced).and_then(numbers) {
                return Some((Token::Iso, rest));
            }
            let (alias, rest) = aliases.iter().find_map(|alias| {
                let rest = here.strip_prefix(alias.name).filter(|rest| !rest.starts_with(is_word))?;
                Some((alias, rest))
            })?;
            let rest = qualifier(rest);
            let mark = rest.strip_prefix(',').unwrap_or(rest).trim_start();
            match section(mark).or_else(|| title(rest)) {
                Some(after) => Some((Token::Name(alias, Some(&rest[..rest.len() - after.len()])), after)),
                None => Some((Token::Name(alias, None), rest)),
            }
        }
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// A tex.web citation (`prefix` is `""` for a bare mark) as one link per section.
fn tex_web_citation(prefix: &str, cite: &str) -> Option<String> {
    let numbers = tex_web_numbers(cite);
    let (first, _) = *numbers.first()?;
    let mark = if numbers.len() > 1 { "§§" } else { "§" };
    let mut out = String::new();
    let first_label = if prefix.is_empty() { format!("{mark} {first}") } else { format!("{prefix} {mark} {first}") };
    let _ = write!(out, "[{first_label}]({})", tex_web_url(first));
    for &(n, is_range) in &numbers[1..] {
        out.push_str(if is_range { "\u{2013}" } else { ", " });
        let _ = write!(out, "[{n}]({})", tex_web_url(n));
    }
    Some(out)
}

/// Links the citations of one run of markdown; `last_url` carries the source a bare `§` goes on citing.
fn linkify_prose(text: &str, aliases: &[Alias], last_url: &mut Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    // The link just written, by where it ends: a `§` right after it cites its work (`[csquotes](…) § 3.1`).
    let mut linked: Option<(usize, String)> = None;
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let after_word = text[..at].ends_with(is_word);
        let Some((found, rest)) = token(&text[at..], after_word, aliases) else {
            at += c.len_utf8();
            continue;
        };
        let (start, end) = (at, text.len() - rest.len());
        at = end;
        let matched = &text[start..end];
        out.push_str(&text[last..start]);
        last = end;
        // Between them only space, or an edition in parentheses: `[SI brochure](…) (9th ed., § 5.4.3)`.
        let cites = |gap: &str| {
            let gap = gap.trim();
            gap.is_empty() || gap.starts_with('(') && gap.ends_with(',') && !gap[1..].contains(['(', ')', '[', ']'])
        };
        let after_link = linked.take().filter(|(end, _)| cites(&text[*end..start])).map(|(_, url)| url);
        match found {
            Token::Link(url) => {
                linked = Some((end, url.to_string()));
                // A bare `§` goes on from a link into tex.web only: any other is no citation.
                if url.starts_with(Source::TeXWeb.url()) {
                    *last_url = Some(Source::TeXWeb.url().to_string());
                }
                out.push_str(matched);
            }
            Token::Code => out.push_str(matched),
            Token::Iso => {
                // a standard is no tex.web: its `§` stays plain
                *last_url = Some(String::new());
                out.push_str(matched);
            }
            // after a `/` it is a part of a URL shown as output, `texdoc.org/serve/source2e/0`
            Token::Name(..) if text[..start].ends_with('/') => out.push_str(matched),
            Token::Name(entry, cite) => {
                let tex_web_cite = (entry.name == "tex.web").then_some(cite).flatten().and_then(|cite| {
                    *last_url = Some(entry.url.to_string());
                    tex_web_citation(entry.name, cite)
                });
                if let Some(rendered) = tex_web_cite {
                    out.push_str(&rendered);
                } else if entry.always || cite.is_some() {
                    *last_url = Some(entry.url.to_string());
                    // CTAN's TeXbook page has no anchor per chapter: the chapter
                    // stays in the link text only.
                    let section = cite.and_then(|c| tex_web_numbers(c).first().map(|(n, _)| *n));
                    let url = match (entry.name, section) {
                        ("SEMANTICS", Some(n)) => semantics_section(&n.to_string())
                            .map_or(entry.url.to_string(), |a| format!("{}#{a}", entry.url)),
                        _ => entry.url.to_string(),
                    };
                    out.push_str(&format!("[{matched}]({url})"));
                } else {
                    out.push_str(matched);
                }
            }
            Token::Mark => {
                if let Some(url) = after_link.filter(|u| u.starts_with("http") && !u.starts_with(Source::TeXWeb.url()))
                {
                    out.push_str(&format!("[{matched}]({url})"));
                    continue;
                }
                // A `§` with no source named before it is tex.web's, whose sections are whole numbers. Right after a
                // word it is that word's: a work without an alias (`booktabs § 2`, `PDF reference § 8.9`).
                let before = text[..start].trim_end();
                let word = before.rsplit(|c: char| !c.is_alphanumeric()).next().unwrap_or_default();
                let owned = !word.is_empty() && !["and", "or", "see", "in", "of", "by", "to"].contains(&word);
                if owned || last_url.is_none() && matched.contains('.') {
                    out.push_str(matched);
                } else if last_url.as_deref().is_none_or(|u| u == Source::TeXWeb.url()) {
                    let rendered = tex_web_citation("", matched);
                    out.push_str(rendered.as_deref().unwrap_or(matched));
                } else if let Some(url) = last_url.as_deref().filter(|u| !u.is_empty()) {
                    out.push_str(&format!("[{matched}]({url})"));
                } else {
                    out.push_str(matched);
                }
            }
        }
    }
    out.push_str(&text[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_citation_links_where_it_names_its_source() {
        let pdftex = Source::Pdftex.url();
        for (text, linked) in [
            ("the pdftex engine", "the pdftex engine".to_string()),
            ("(pdftex § 4.2.1).", format!("([pdftex § 4.2.1]({pdftex})).")),
            ("pdfTeX manual, \"Macros\"", format!("[pdfTeX manual, \"Macros\"]({pdftex})")),
            ("`tex.web` and ISO 32000-1 § 2", "`tex.web` and ISO 32000-1 § 2".to_string()),
            ("booktabs § 2", "booktabs § 2".to_string()),
        ] {
            assert_eq!(linkify_citations(text), linked, "{text}");
        }
        let two = linkify_citations("tex.web §§ 448–460");
        assert!(two.starts_with("[tex.web §§ 448](") && two.contains(")–[460]("), "{two}");
    }
}
