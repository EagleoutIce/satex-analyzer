//! Citations in running text: names of published sources (`tex.web § 1034`,
//! `The TeXbook, chapter 18`, the e-TeX manual) become markdown links.
//! One pass shared by `satex-doc` (the wiki) and `lint --explain --format json` (the playground).

use std::fmt::Write as _;
use std::sync::OnceLock;

use regex::Regex;

use super::{Source, tex_web_section_line};

/// A name the generated docs may use for a [`Source`], with the URL it resolves to (always
/// `Source::url()`, never typed by hand). `etex_url` and `xetex_url` cover the two names with
/// no `Source` variant: they reuse the URLs `doc/src/wiki/primitive-coverage.md.in` cites.
struct Alias {
    name: &'static str,
    url: String,
    /// Whether the bare name, with no section or quoted title, is still unambiguously a
    /// citation. `tex.web` and `pdfTeX manual` only name the document; `xcolor` and `chktex`
    /// are also ordinary words (a color, a linter), so they need a section or quote first.
    always: bool,
}

/// eTeX has no [`Source`] variant, so its manual's URL is kept here, as
/// `doc/src/wiki/primitive-coverage.md.in` cites it.
const ETEX_MANUAL_URL: &str = "https://mirrors.ctan.org/systems/doc/etex/etex_man.pdf";
/// Same reasoning as [`ETEX_MANUAL_URL`], for the XeTeX reference.
const XETEX_REFERENCE_URL: &str = "https://tug.org/xetex/";

/// SaTeX's own semantics, as the site serves `SEMANTICS.md`.
const SEMANTICS_URL: &str = "https://eagleoutice.github.io/satex-analyzer/SEMANTICS";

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

/// Every name the generated docs use for a source, built from [`Source::as_str`] and
/// [`Source::url`], so the URL has one origin. A source has several entries when the docs
/// spell it several ways (`pdftex` inline, `pdfTeX manual` in a citation).
fn source_aliases() -> Vec<Alias> {
    let known: &[(&str, Source, bool)] = &[
        ("tex.web", Source::TeXWeb, true),
        ("The TeXbook", Source::TeXbook, true),
        ("source2e", Source::Source2e, true),
        ("fntguide", Source::Fntguide, true),
        ("usrguide", Source::Usrguide, true),
        ("clsguide", Source::Clsguide, true),
        ("interface3", Source::Interface3, true),
        ("l2tabu", Source::L2tabu, true),
        ("The LaTeX Companion", Source::Companion, true),
        ("siunitx", Source::Siunitx, false),
        ("microtype", Source::Microtype, false),
        ("babel", Source::Babel, false),
        ("biblatex", Source::Biblatex, false),
        ("amsmath", Source::Amsmath, false),
        ("hyperref", Source::Hyperref, false),
        ("latexmk", Source::Latexmk, false),
        ("arara", Source::Arara, false),
        ("glossaries", Source::Glossaries, false),
        ("graphics", Source::Graphics, false),
        ("btxdoc", Source::Bibtex, true),
        ("lmodern", Source::Lmodern, false),
        ("pdftex", Source::Pdftex, false),
        ("pdfTeX manual", Source::Pdftex, true),
        ("luatex", Source::Luatex, false),
        ("LuaTeX manual", Source::Luatex, true),
        ("PDF 32000", Source::Pdf, true),
        ("SI brochure", Source::SiBrochure, true),
        ("TeX Live manual", Source::TexLive, true),
        ("MiKTeX manual", Source::MikTeX, true),
        ("xcolor", Source::Xcolor, false),
        ("cleveref", Source::Cleveref, false),
        ("chktex", Source::Chktex, false),
        ("ChkTeX", Source::Chktex, true),
        ("csquotes", Source::Csquotes, false),
    ];
    let mut aliases: Vec<Alias> = known
        .iter()
        .map(|(name, source, always)| Alias { name, url: source.url().to_string(), always: *always })
        .collect();
    aliases.push(Alias { name: "eTeX manual", url: ETEX_MANUAL_URL.to_string(), always: true });
    aliases.push(Alias { name: "e-TeX manual", url: ETEX_MANUAL_URL.to_string(), always: true });
    aliases.push(Alias { name: "etex_man", url: ETEX_MANUAL_URL.to_string(), always: true });
    aliases.push(Alias { name: "XeTeX reference", url: XETEX_REFERENCE_URL.to_string(), always: true });
    aliases.push(Alias { name: "SEMANTICS", url: SEMANTICS_URL.to_string(), always: false });
    aliases
}

/// The `url` an already-rendered `[label](url)` markdown link points to.
fn link_href(link: &str) -> Option<&str> {
    let open = link.find("](")?;
    link[open + 2..].strip_suffix(')')
}

/// Turns a [`Source`] citation into a markdown link in a page's rendered text, so a reader
/// can check the claim on the actual page. Recognizes:
///
/// - `tex.web § 211`, and the double-section mark for more than one:
///   `tex.web §§ 1211, 1`, `tex.web §§ 448–460`, `tex.web §§ 232 and 344`.
/// - a quoted section title instead of a number: `LuaTeX manual, "Macros"`.
/// - a versioned source: `ChkTeX 1.7.9 manual, § 8`.
/// - a bare source name with no section at all (only for a name in
///   [`Alias`] that is unambiguously a citation on its own, `always: true`):
///   `Source: the LuaTeX manual.`
/// - a bare section mark, read as citing the last named source (tex.web if none):
///   `hpack (tex.web § 649) and vpack (§ 668)`. A link to anything but tex.web
///   names no source.
/// - `SEMANTICS § 14`: the heading of SaTeX's own semantics.
///
/// Leaves markdown links and inline code spans as they are. A fenced code block is
/// skipped: a `§` in shown output is no citation. The "last named source" resets at every
/// heading, so a stray `§` cannot pick up a citation several sections back.
pub fn linkify_citations(markdown: &str) -> String {
    let aliases = source_aliases();
    let mut by_len: Vec<&Alias> = aliases.iter().collect();
    by_len.sort_by_key(|a| std::cmp::Reverse(a.name.len()));
    let alias_pattern = by_len.iter().map(|a| regex::escape(a.name)).collect::<Vec<_>>().join("|");

    const NUM: &str = r"[0-9]+(?:\.[0-9]+)*";
    let range = format!(r"{NUM}(?:\s*[-\u{{2013}}]\s*{NUM})?");
    let list = format!(r"{range}(?:\s*(?:,|and)\s*{range})*");
    let word = r#"[^\s,)."]+"#;
    let quoted = r#""[^"]+""#;
    let cite = format!(
        r#"(?:,?\s*§§?\s*(?:{list}|{word}))|(?:,\s*{quoted})|(?:,\s*(?:chapters?|appendix|appendices)\s+[0-9A-Z][0-9.]*)"#
    );
    let master = Regex::new(&format!(
        r#"(?P<link>\[[^\]]*\]\([^)]*\))|(?P<code>``.+?``|`[^`]*`)|(?P<iso>\bISO\s+[0-9]+(?:-[0-9]+)?)|\b(?P<alias>{alias_pattern})\b(?P<qual>(?:\s+[0-9][0-9.]*)?(?:\s+(?:manual|reference))?)(?P<cite>{cite})?|(?P<bare>§§?\s*(?:{list}|{word}))"#
    ))
    .expect("linkify_citations: invalid citation regex");

    let mut out = String::with_capacity(markdown.len());
    let mut prose = String::new();
    let mut last_url: Option<String> = None;
    let mut in_fence = false;
    let mut is_run_fence = false;
    let mut fence_content = String::new();
    for line in markdown.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            out.push_str(&linkify_prose(&prose, &master, &aliases, &mut last_url));
            prose.clear();
            if in_fence {
                // Closing fence. The opening line is already written. A run transcript
                // gets its `§` citations linked; anything else passes through byte for byte.
                if is_run_fence {
                    let linkified = linkify_prose(&fence_content, &master, &aliases, &mut last_url);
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
            out.push_str(&linkify_prose(&prose, &master, &aliases, &mut last_url));
            prose.clear();
            last_url = None;
        }
        prose.push_str(line);
    }
    out.push_str(&linkify_prose(&prose, &master, &aliases, &mut last_url));
    out
}

/// `Source::TeXWeb.url()`, pinned to the section's line via [`tex_web_section_line`] (as
/// `Ref::url()` does for citations found in a `Rule`'s `references`). Falls back to the
/// whole file when the number is no real module (a version number the regex picked up).
fn tex_web_url(section: u32) -> String {
    match tex_web_section_line(section) {
        Some(line) => format!("{}#L{line}", Source::TeXWeb.url()),
        None => Source::TeXWeb.url().to_string(),
    }
}

/// Every `§`-numbered module in a tex.web citation, in the order it was
/// written, with whether it is joined to the previous one by a range dash
/// (`–`/`-`) rather than a comma or "and".
fn tex_web_numbers(cite: &str) -> Vec<(u32, bool)> {
    static NUM: OnceLock<Regex> = OnceLock::new();
    let num_re = NUM.get_or_init(|| Regex::new(r"[0-9]+").expect("valid regex"));
    let mut out = Vec::new();
    let mut last_end = 0;
    for m in num_re.find_iter(cite) {
        let between = &cite[last_end..m.start()];
        let is_range = !out.is_empty() && (between.contains('-') || between.contains('\u{2013}'));
        if let Ok(n) = m.as_str().parse() {
            out.push((n, is_range));
        }
        last_end = m.end();
    }
    out
}

/// Renders a tex.web citation (`prefix` is `"tex.web"` or `""` for a bare
/// continuation) as one reference-style link per module, recording each
/// module used in `refs` so [`linkify_citations`] can emit its definition.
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

/// The citation-linking pass over one run of non-fenced markdown, threading
/// `last_url` through so a bare `§ N` after a real citation resolves to the
/// same source. See [`linkify_citations`] for the forms this handles.
fn linkify_prose(text: &str, master: &Regex, aliases: &[Alias], last_url: &mut Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    // The link just written, by where it ends: a `§` right after it cites its work (`[csquotes](…) § 3.1`).
    let mut linked: Option<(usize, String)> = None;
    for caps in master.captures_iter(text) {
        let m = caps.get(0).expect("regex match always has group 0");
        out.push_str(&text[last..m.start()]);
        last = m.end();
        // Between them only space, or an edition in parentheses: `[SI brochure](…) (9th ed., § 5.4.3)`.
        let cites = |gap: &str| {
            let gap = gap.trim();
            gap.is_empty() || gap.starts_with('(') && gap.ends_with(',') && !gap[1..].contains(['(', ')', '[', ']'])
        };
        let after_link = linked.take().filter(|(end, _)| cites(&text[*end..m.start()])).map(|(_, url)| url);
        if let Some(link) = caps.name("link") {
            linked = link_href(link.as_str()).map(|url| (link.end(), url.to_string()));
            // Only a link into tex.web is a citation a bare `§` continues;
            // any other link (a SaTeX source, a wiki page) is not.
            if link_href(link.as_str()).is_some_and(|url| url.starts_with(Source::TeXWeb.url())) {
                *last_url = Some(Source::TeXWeb.url().to_string());
            }
            out.push_str(link.as_str());
        } else if let Some(code) = caps.name("code") {
            out.push_str(code.as_str());
        } else if let Some(iso) = caps.name("iso") {
            // a standard is no tex.web: its `§` stays plain
            *last_url = Some(String::new());
            out.push_str(iso.as_str());
        } else if let Some(alias) = caps.name("alias") {
            // A `/`-preceded match is a URL path segment shown as output
            // (`https://texdoc.org/serve/source2e/0`), not a citation: a
            // `\b` word boundary alone does not tell those apart.
            if text[..m.start()].ends_with('/') {
                out.push_str(m.as_str());
                continue;
            }
            let entry = aliases.iter().find(|a| a.name == alias.as_str()).expect("matched alias is in the table");
            let tex_web_cite = (alias.as_str() == "tex.web").then(|| caps.name("cite")).flatten().and_then(|cite| {
                *last_url = Some(entry.url.clone());
                tex_web_citation(alias.as_str(), cite.as_str())
            });
            if let Some(rendered) = tex_web_cite {
                out.push_str(&rendered);
            } else if entry.always || caps.name("cite").is_some() {
                *last_url = Some(entry.url.clone());
                // CTAN's TeXbook page has no anchor per chapter: the chapter
                // stays in the link text only.
                let section = caps.name("cite").and_then(|c| tex_web_numbers(c.as_str()).first().map(|(n, _)| *n));
                let url = match (entry.name, section) {
                    ("SEMANTICS", Some(n)) => {
                        semantics_section(&n.to_string()).map_or(entry.url.clone(), |a| format!("{}#{a}", entry.url))
                    }
                    _ => entry.url.clone(),
                };
                out.push_str(&format!("[{}]({url})", m.as_str()));
            } else {
                out.push_str(m.as_str());
            }
        } else if let (Some(bare), Some(url)) =
            (caps.name("bare"), after_link.filter(|u| u.starts_with("http") && !u.starts_with(Source::TeXWeb.url())))
        {
            out.push_str(&format!("[{}]({url})", bare.as_str()));
        } else if let Some(bare) = caps.name("bare") {
            // A `§` with no source named before it is tex.web's, whose sections are whole numbers. Right after a word
            // it is that word's: a work without an alias (`booktabs § 2`, `PDF reference § 8.9`).
            let before = text[..bare.start()].trim_end();
            let word = before.rsplit(|c: char| !c.is_alphanumeric()).next().unwrap_or_default();
            let owned = !word.is_empty() && !["and", "or", "see", "in", "of", "by", "to"].contains(&word);
            if owned || last_url.is_none() && bare.as_str().contains('.') {
                out.push_str(bare.as_str());
            } else if last_url.as_deref().is_none_or(|u| u == Source::TeXWeb.url()) {
                let rendered = tex_web_citation("", bare.as_str());
                out.push_str(rendered.as_deref().unwrap_or(bare.as_str()));
            } else if let Some(url) = last_url.as_deref().filter(|u| !u.is_empty()) {
                out.push_str(&format!("[{}]({url})", bare.as_str()));
            } else {
                out.push_str(bare.as_str());
            }
        }
    }
    out.push_str(&text[last..]);
    out
}
