//! LSP positions are 0-based with UTF-16 columns, satex's [`Pos`] is 1-based with character columns.

use crate::analysis::facts::Code;
use crate::util::ends::{Ends as _, TEX};
use crate::util::lock;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, OnceLock};

use lsp_types::{
    CompletionItem, CompletionItemKind, CompletionItemTag, CompletionResponse, DocumentHighlight,
    DocumentHighlightKind, GotoDefinitionResponse, Hover, HoverContents, InsertTextFormat, Location, MarkupContent,
    MarkupKind, Position, PrepareRenameResponse, Range, SymbolInformation, SymbolKind, TextEdit, Uri, WorkspaceEdit,
};
use regex::Regex;
use serde_json::Value as Json;

use crate::analysis::machine::Analysis;
use crate::analysis::probe::{Probed, leaving_trials};
use crate::caches::exports::Brought;
use crate::engine::tex::{ArgType, Sym};
use crate::linter::fix::Sources;
use crate::queries::preview::{KeyPictures, Stroke};
use crate::queries::query::{self, Filter, Query, Record};
use crate::queries::said::Source;
use crate::text::{Pos, Text};
use crate::util::markdown::{block, code, link, prose};

pub fn to_pos(doc: &Text, position: Position) -> Pos {
    let line = position.line.saturating_add(1);
    Pos::new(line, doc.from_utf16(line, position.character))
}

pub(super) fn to_lsp(doc: &Text, pos: Pos) -> Position {
    match doc.utf16(pos) {
        Some((line, character)) => Position { line, character },
        None => Position { line: pos.line.saturating_sub(1), character: pos.col.saturating_sub(1) },
    }
}

/// An expl3 function name (`\tl_set:Nn`) is one word: its `:` tells it from `\foo_x`.
fn word_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\\[A-Za-z@_]+:[A-Za-z]*|\\[A-Za-z@]+|\\.|[A-Za-z0-9_:.+*-]+").unwrap())
}

pub fn word_at(line: &str, col: u32) -> Option<(String, bool)> {
    word_span(line, col).map(|(name, is_command, _)| (name, is_command))
}

pub fn word_span(line: &str, col: u32) -> Option<(String, bool, u32)> {
    let target = crate::engine::source::byte_of_col(line, col);
    let mut near = word_re().find_iter(line).filter(|m| m.start() <= target && target <= m.end());
    let first = near.next();
    let m = if first.is_some_and(|m| m.end() == target) { near.next().or(first) } else { first };
    m.map(|m| {
        let text = m.as_str();
        (
            crate::engine::tex::bare_name(text).to_string(),
            text.starts_with('\\'),
            crate::engine::source::col_of_byte(line, m.start()),
        )
    })
}

fn code_word(analysis: &Analysis, doc: &Text, path: &str, pos: Pos) -> Option<(String, bool)> {
    let (name, is_command, col) = word_span(doc.line(pos.line), pos.col)?;
    let file = super::type_at::file_of(analysis, path);
    let text = file.is_some_and(|file| {
        super::type_at::read_as_text(analysis, crate::engine::tex::Span { file, line: pos.line, col })
    });
    (!(is_command && text)).then_some((name, is_command))
}

pub fn path_uri(path: &str) -> Uri {
    // Rooted as [`crate::cli::render::file_url`] roots it, so a diagnostic and its file share one URI.
    let absolute = std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path));
    let absolute = VIEW.with_borrow(|view| view.named(&absolute));
    let url = crate::project::paths::file_url(&absolute);
    // an open file keeps the client's spelling, so what is kept under it is found again
    let opened = VIEW.with_borrow(|view| view.1.get(&url).cloned());
    opened.unwrap_or_else(|| url.parse().unwrap_or_else(|_| "file:///".parse().unwrap()))
}

pub fn uri_text(path: &str) -> String {
    path_uri(path).to_string()
}

thread_local! {
    /// Thread-local, so only the engine thread, which makes every URI, may fill and read it.
    pub static VIEW: std::cell::RefCell<ClientView> = std::cell::RefCell::default();
}

/// A client that opened a file through a symlink knows it by the link's name (#17).
#[derive(Default)]
pub struct ClientView(Vec<(PathBuf, PathBuf)>, std::collections::HashMap<String, Uri>);

impl ClientView {
    pub fn opened(&mut self, path: &Path, uri: &Uri) {
        self.add(path);
        let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        self.1.insert(crate::project::paths::file_url(&self.named(&absolute)), uri.clone());
    }

    pub fn add(&mut self, named: &Path) {
        let Ok(resolved) = std::fs::canonicalize(named) else { return };
        if resolved != named && !self.0.iter().any(|(r, _)| *r == resolved) {
            self.0.push((resolved, named.to_path_buf()));
            self.0.sort_by_key(|(r, _)| std::cmp::Reverse(r.components().count()));
        }
    }

    pub fn named(&self, path: &Path) -> PathBuf {
        let resolved = std::fs::canonicalize(path);
        for (from, to) in &self.0 {
            let Some(rest) = resolved.as_deref().unwrap_or(path).strip_prefix(from).ok() else { continue };
            return if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) };
        }
        path.to_path_buf()
    }
}

pub fn uri_to_path(uri: &Uri) -> Option<std::path::PathBuf> {
    match uri.as_str().strip_prefix("untitled:") {
        Some(name) => untitled(name),
        None => crate::project::paths::from_file_url(uri.as_str()),
    }
}

fn untitled(name: &str) -> Option<PathBuf> {
    let plain: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '-' }).collect();
    Some(std::env::current_dir().ok()?.join(format!("satex-untitled-{plain}.tex")))
}

fn record_location(record: &Record, sources: &Sources, word: Option<(&str, bool)>) -> Option<Location> {
    let path = record.get("path").and_then(Json::as_str)?;
    if let Some((name, is_command)) = word
        && let Some((_, range)) = site_range(record, sources, name, is_command)
    {
        return Some(Location { uri: path_uri(path), range });
    }
    let line = record.get("line").and_then(Json::as_u64)? as u32;
    let col = record.get("col").and_then(Json::as_u64).unwrap_or(1) as u32;
    let position = match sources.get(path) {
        Some(text) => to_lsp(&text, Pos::new(line, col)),
        None => Position { line: line.saturating_sub(1), character: col.saturating_sub(1) },
    };
    Some(Location { uri: path_uri(path), range: Range::new(position, position) })
}

pub fn hover(analysis: &Analysis, doc: &Text, path: &str, position: Position) -> Option<Hover> {
    let pos = to_pos(doc, position);
    if let Some(markdown) = super::directive::hover(doc.line(pos.line), pos.col) {
        return Some(markdown_hover(markdown));
    }
    if let Some(markdown) = directive_card(analysis, doc, path, pos) {
        return Some(markdown_hover(markdown));
    }
    if let Some(markdown) = magic_hover(analysis, doc, pos) {
        return Some(markdown_hover(markdown));
    }
    let word = code_word(analysis, doc, path, pos);
    let markdown = match word {
        Some((name, true)) => placed(analysis, command_at(analysis, &name, path, pos)?, &name, path, pos),
        _ => super::argument_hover::typed_hover(analysis, doc, path, pos, || {
            let (name, _) = word.as_ref()?;
            (option_hover(analysis, doc, path, pos))
                .or_else(|| load_hover(analysis, path, pos, name))
                .or_else(|| bib_style_hover(analysis, path, pos, name))
        })?,
    };
    Some(markdown_hover(markdown))
}

pub(super) fn formula_hover(analysis: &Analysis, doc: &Text, path: &str, pos: Pos) -> Option<String> {
    let body = doc.body();
    let at = doc.offset(pos)?;
    let (from, to) = math_delimited(body, at).or_else(|| environment_around(body, at))?;
    let file = query::At { file: Some(path.to_string()), line: 0, col: 0, end: None }.file(analysis)?;
    let (a, b) = (doc.pos(from), doc.pos(to));
    let p = crate::queries::preview::formula(analysis, file, (a.line, a.col), (b.line, b.col))?;
    let text = format!("Formula as the run set it: {}", code(&p.text));
    Some(crate::queries::preview::Preview { text, svg: p.svg }.markdown())
}

fn math_delimited(body: &str, at: usize) -> Option<(usize, usize)> {
    let b = body.as_bytes();
    let (mut i, mut open) = (0, None::<(usize, usize, &str)>);
    while i < b.len() {
        let (tok, len) = match (b[i], b.get(i + 1)) {
            (b'%', _) => {
                i += body[i..].find('\n').unwrap_or(b.len() - i);
                continue;
            }
            (b'\\', Some(b'(')) => ("(", 2),
            (b'\\', Some(b')')) => (")", 2),
            (b'\\', Some(b'[')) => ("[", 2),
            (b'\\', Some(b']')) => ("]", 2),
            (b'\\', _) => {
                i += 2;
                continue;
            }
            (b'$', Some(b'$')) => ("$$", 2),
            (b'$', _) => ("$", 1),
            _ => {
                i += 1;
                continue;
            }
        };
        match open {
            None if matches!(tok, "$" | "$$" | "(" | "[") => {
                if i > at {
                    return None;
                }
                open = Some((i, i + len, tok));
            }
            Some((start, inner, o)) if matches!((o, tok), ("$", "$") | ("$$", "$$") | ("(", ")") | ("[", "]")) => {
                if (start..=i + len).contains(&at) {
                    return Some((inner, i));
                }
                open = None;
            }
            _ => {}
        }
        i += len;
    }
    None
}

fn environment_around(body: &str, at: usize) -> Option<(usize, usize)> {
    static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\(begin|end)\s*\{([^}]*)\}").expect("valid regex"));
    let mut open: Vec<(&str, usize)> = Vec::new();
    for m in MARKS.captures_iter(body) {
        let (whole, name) = (m.get(0)?, m.get(2)?.as_str());
        if &m[1] == "begin" {
            open.push((name, whole.end()));
            continue;
        }
        let Some(k) = open.iter().rposition(|(n, _)| *n == name) else { continue };
        let (_, inner) = open[k];
        open.truncate(k);
        // amsmath sets a collected body at its `\end`: the region holds it
        if name != "document" && inner <= at && at <= whole.start() {
            return Some((inner, whole.end()));
        }
    }
    None
}

fn split_col(line: &str, col: u32) -> (&str, &str) {
    line.split_at(crate::engine::source::byte_of_col(line, col))
}

pub(super) fn key_hover(analysis: &Analysis, line: &str, col: u32) -> Option<String> {
    let at = crate::engine::source::byte_of_col(line, col);
    let open = argument_at(&line[..at])?;
    let from = at - open.inside.len();
    let start = from + open.inside.rfind([',', '{']).map_or(0, |i| i + 1);
    let end = at + line[at..].find(['=', ',', ']', '}']).unwrap_or(line.len() - at);
    if line[start..at].contains('=') {
        return None;
    }
    let key = line[start..end].trim();
    if key.is_empty() || key.contains('\\') {
        return None;
    }
    let arg = argument_at(&line[..start])?;
    let target = key_list_owner(&arg)?;
    let switched = arg.inside.split(',').rev().map(|i| i.split('=').next().unwrap_or_default().trim()).find_map(|k| {
        let dir = k.strip_suffix("/.cd").unwrap_or(k);
        let family = query::stored_keys(analysis, Some(dir)).iter().any(|r| {
            r.get("key").and_then(Json::as_str) == Some(dir)
                && r.get("kind").and_then(Json::as_str) == Some("is family")
        });
        (dir.starts_with('/') && (k.ends_with("/.cd") || family)).then(|| format!("{dir}/{key}"))
    });
    let record = (switched.filter(|_| !key.starts_with('/')))
        .and_then(|full| query::resolve_key(analysis, &target, &full))
        .or_else(|| query::resolve_key(analysis, &target, key))?;
    Some(key_markdown(analysis, &target, key, record))
}

pub(super) fn key_markdown(analysis: &Analysis, target: &str, key: &str, record: Record) -> String {
    let text = |r: &Record, f: &str| r.get(f).and_then(Json::as_str).filter(|v| !v.is_empty()).map(str::to_string);
    let mut markdown =
        format!("### Key {} of {}\n\n", code(key), code(&format!("\\{}", target.trim_start_matches('\\'))));
    let defined = record.get("defined");
    let site = |f: &str| defined.and_then(|d| d.get(f));
    let defined_path = site("path").and_then(Json::as_str).map(str::to_string).or_else(|| text(&record, "path"));
    let family = text(&record, "family");
    if record.contains_key("unknown") {
        let color = analysis.facts.colors.iter().rev().find(|c| c.name == key);
        match color {
            Some(c) => markdown.push_str(&format!(
                "The color {}{}: no key of {} by this name, so its `.unknown` handler takes it as the color to draw and fill with.\n\n",
                code(key),
                c.value.as_ref().and_then(rgba).map(|v| format!(" (rgb {:.2} {:.2} {:.2})", v.red, v.green, v.blue)).unwrap_or_default(),
                code(family.as_deref().unwrap_or_default())
            )),
            None => markdown.push_str(&format!(
                "No key of {} by this name: its `.unknown` handler reads it (a color, an arrow tip, a shape).\n\n",
                code(family.as_deref().unwrap_or_default())
            )),
        }
    }
    // The manual is the owning package's: a key is often defined by a helper's code (keyval's `\define@key`).
    let owner = text(&record, "package").and_then(|p| package_file(analysis, &p));
    let manual_of = owner.or_else(|| defined_path.as_ref().map(PathBuf::from));
    let mined = manual_of.filter(|_| analysis.settings.plugins.docs).and_then(|path| {
        let index = crate::plugins::docs::index(&analysis.settings.docs);
        let path = path.as_path();
        let full = family.as_deref().map(|f| format!("{}/{key}", f.trim_end_matches('/')));
        (full.and_then(|f| index.lookup(path, &f)))
            .or_else(|| index.lookup(path, key))
            .or_else(|| index.lookup(path, &format!("option:{key}")))
    });
    if let Some((m, does)) = mined.as_ref().and_then(|m| Some((m, m.text.as_deref()?))) {
        markdown.push_str(&format!("{} {}\n\n", prose(does), extracted_from_manual(m)));
    }
    if let Some(usage) = mined.as_ref().and_then(|m| m.usage.as_deref()) {
        let from = mined.as_ref().filter(|m| m.text.is_none()).map(|m| format!(" {}", extracted_from_manual(m)));
        markdown.push_str(&format!("{}{}\n\n", code(usage), from.unwrap_or_default()));
    }
    if let Some(m) = &mined {
        markdown.push_str(&example_of(m, key));
    }
    if let Some(comment) = text(&record, "comment") {
        markdown.push_str(&format!("{} {}\n\n", prose(&comment), extracted("from the source comment")));
    }
    if let Some(does) = key_does(&record) {
        markdown.push_str(&format!("{does}\n\n"));
    }
    let default = key_default(&record);
    let kind = text(&record, "kind").filter(|k| k != "code" && k != "initial");
    let initial = (text(&record, "kind").as_deref() == Some("initial"))
        .then(|| text(&record, "value").map(|v| format!("initial {}", code(&v))))
        .flatten();
    let from = text(&record, "package")
        .or_else(|| defined_path.as_ref().map(|p| p.rsplit('/').next().unwrap_or(p).to_string()));
    let facts: Vec<String> = [
        text(&record, "type").map(|t| format!("*{t}* {}", code(&text(&record, "key").unwrap_or_default()))),
        kind,
        initial,
        default,
        family.map(|f| format!("family {}", code(&f))),
        from.map(|p| format!("defined in {}", code(&p))),
    ]
    .into_iter()
    .flatten()
    .collect();
    markdown.push_str(&format!("{}\n\n", facts.join(" · ")));
    if let Some(full) = text(&record, "key").filter(|_| !record.contains_key("unknown")) {
        let choices: Vec<String> = query::stored_keys(analysis, Some(&format!("{full}/")))
            .iter()
            .filter_map(|r| text(r, "key")?.strip_prefix(&format!("{full}/")).map(str::to_string))
            .filter(|c| !c.starts_with('.') && !c.contains('/'))
            .chain(query::key_values(analysis, target, key).accepted)
            .collect();
        if !choices.is_empty() {
            markdown
                .push_str(&format!("Values: {}\n\n", choices.iter().map(|c| code(c)).collect::<Vec<_>>().join(", ")));
        }
    }
    let line = site("line").or_else(|| record.get("line")).and_then(Json::as_u64);
    if let (Some(path), Some(n)) = (defined_path, line) {
        let short = code(&format!("{}:{n}", path.rsplit(['/', '\\']).next().unwrap_or(&path)));
        markdown.push_str(&format!("[{short}]({}#L{n})\n\n", uri_text(&path)));
    }
    if let Some((doc, url)) = mined.and_then(|m| m.link) {
        markdown.push_str(&format!("{}\n\n", link(&doc, &url)));
    }
    markdown
}

fn key_default(r: &Record) -> Option<String> {
    match r.get("default").and_then(Json::as_str) {
        Some(d) if d.contains("pgfkeysvaluerequired") => Some("needs a value".into()),
        Some(d) if query::is_marker(d) => None,
        Some("") => Some("without a value: empty".into()),
        Some(d) => Some(format!("without a value: {}", code(d))),
        None => r.contains_key("store").then(|| "needs a value".into()),
    }
}

fn key_does(r: &Record) -> Option<String> {
    if !matches!(r.get("kind").and_then(Json::as_str).unwrap_or("code"), "code" | "code args") {
        return None;
    }
    let body = r.get("value")?.as_str()?.trim();
    static SET: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\\[gex]?def\s*(\\[A-Za-z@]+)\s*\{#1\}$").expect("valid regex"));
    Some(match SET.captures(body) {
        _ if body.is_empty() => "Its code is empty: the value is read and dropped.".into(),
        Some(c) => format!("Sets {} to the value.", code(&c[1])),
        None => format!("Runs {} on the value `#1`.", code(&crate::util::elide(body, 161))),
    })
}

fn key_detail(r: &Record) -> String {
    let f = |k: &str| r.get(k).and_then(Json::as_str).filter(|v| !v.is_empty() && *v != "code").map(str::to_string);
    let default = key_default(r).map(|d| d.replace('`', ""));
    [f("kind"), default, f("family")].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

fn key_list_owner(arg: &Arg) -> Option<String> {
    Some(match arg.cmd {
        "begin" => arg.groups.trim().trim_start_matches('{').split('}').next()?.to_string(),
        cmd => cmd.to_string(),
    })
}

fn magic_hover(analysis: &Analysis, doc: &Text, pos: Pos) -> Option<String> {
    let magic = crate::plugins::magic::scan_with(doc.line(pos.line), &analysis.settings.magic).into_iter().next()?;
    let what = match magic.key.to_ascii_lowercase().as_str() {
        "tex program" => format!(
            "satex ran this document with the {:?} engine{}.",
            analysis.plugins.engine,
            if analysis.plugins.program.is_empty() {
                String::new()
            } else {
                format!(" ({})", code(&analysis.plugins.program))
            }
        ),
        "tex root" => format!("satex reads this file through its root, {}.", code(&magic.value)),
        "arara" => "satex's build reads this arara directive as one of the build's steps.".into(),
        _ => "satex reads it and does not act on it.".into(),
    };
    Some(format!("**Magic comment** {} = {}\n\n{what}", code(&magic.key), code(&magic.value)))
}

pub(super) fn directive_card(analysis: &Analysis, doc: &Text, path: &str, pos: Pos) -> Option<String> {
    let card = super::directive::name_hover(doc.line(pos.line), pos.col);
    let outcomes = directive_hover(analysis, path, pos);
    let parts: Vec<String> = [card, outcomes].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

fn directive_hover(analysis: &Analysis, path: &str, pos: Pos) -> Option<String> {
    let found: Vec<String> = crate::linter::assertions::verdicts(analysis)
        .into_iter()
        .filter(|(span, ..)| span.line == pos.line && span.col <= pos.col && analysis.file_name(span.file) == path)
        .map(|(_, code, message)| format!("**{}** {}", crate::linter::label(code.as_str()), prose(&message)))
        .collect();
    (!found.is_empty()).then(|| found.join("\n\n"))
}

pub(super) fn heading(kind: &str, key: &str) -> String {
    let mut chars = kind.chars();
    let kind: String = chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default();
    format!("### {kind} {}\n\n", code(key))
}

pub(super) fn cite_hover(analysis: &Analysis, key: &str) -> Option<String> {
    let e = crate::plugins::bib::known(analysis).iter().find(|e| e.key == key.trim())?;
    let field = |names: &[&str]| e.fields.iter().find(|(n, _)| names.contains(&n.as_str())).map(|(_, v)| v.as_str());
    let venue = field(&["journal", "journaltitle", "booktitle", "publisher", "school", "institution", "howpublished"]);
    let mut markdown = format!("{}{}\n\n", heading("citation", &e.key), prose(&e.kind));
    if !e.title.is_empty() {
        markdown.push_str(&format!("**{}**\n\n", prose(&e.title)));
    }
    let line: Vec<&str> =
        [e.author.as_str(), e.year.as_str(), venue.unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect();
    if !line.is_empty() {
        markdown.push_str(&format!("{}\n\n", prose(&line.join(" · "))));
    }
    for (name, value) in &e.fields {
        markdown.push_str(&format!("- {} {}\n", code(name), prose(value)));
    }
    let file = e.file.rsplit(['/', '\\']).next().unwrap_or_default();
    markdown.push_str(&format!("\n{}\n\n", code(&format!("{file}:{}", e.line))));
    Some(markdown)
}

pub fn command_markdown(analysis: &Analysis, name: &str) -> Option<String> {
    command_hover(analysis, name, None)
}

pub fn command_at(analysis: &Analysis, name: &str, path: &str, pos: Pos) -> Option<String> {
    command_hover(analysis, name, active_at(analysis, name, path, pos))
}

pub fn set_anew(analysis: &Analysis, name: &str) -> bool {
    let Some(sym) = analysis.interner.lookup(name) else { return false };
    let (mut meanings, mut own) = (usize::from(analysis.kernel_sites.contains_key(&sym)), false);
    for d in analysis.facts.defs.iter().filter(|d| d.name == sym) {
        meanings += 1;
        own |= analysis.project_file(d.span.file);
    }
    own && meanings > 1
}

fn active_at(analysis: &Analysis, name: &str, path: &str, pos: Pos) -> Option<Record> {
    let at = query::ExplainAt::At(query::At { file: Some(path.to_string()), line: pos.line, col: pos.col, end: None });
    query::explain_at(analysis, &[name.to_string()], false, Some(&at)).ok()?.0.into_iter().next()
}

pub const MORE_DEFINITIONS: &str = "#### More definitions";

const MEANINGS: usize = 4;

pub fn placed(analysis: &Analysis, mut markdown: String, name: &str, path: &str, at: Pos) -> String {
    let first = markdown.find("\n\n").map_or(0, |i| i + 2);
    let mut set = typesets(analysis, name, path, at);
    markdown = text_named(markdown, &mut set, path, at);
    // a box standing for an unset glyph shows nothing
    if set.contains('⬚') {
        set.clear();
    }
    let usage = markdown.find(&format!("\n`\\{name}")).map(|i| i + 1);
    let after = |from: usize| markdown[from..].find("\n\n").map_or(markdown.len(), |i| from + i + 2);
    let from = ["\n\nFrom ", "\n\nDefined in ", "\n\nEngine primitive"].iter().filter_map(|h| markdown.find(h)).min();
    let at_sig = from.map_or_else(|| usage.map_or_else(|| after(first), after), |i| after(i + 2));
    markdown.insert_str(at_sig.min(markdown.len()), &set);
    if let Some(syntax) = crate::knowledge::primitives::syntax(analysis, name, path, at.line, at.col) {
        markdown.insert_str(first, &syntax);
        // the syntax says it all: no second signature
        let after = first + syntax.len();
        if let Some(i) = markdown[after..].find(&format!("`\\{name}")).map(|i| i + after) {
            let end = markdown[i..].find("\n\n").map_or(markdown.len(), |j| i + j + 2);
            markdown.replace_range(i..end, "");
        }
    }
    markdown
}

/// What the call typesets says something only where it is neither what its arguments hold as written
/// nor what stands behind it; an argument nothing names that it typesets is its text.
fn text_named(mut markdown: String, set: &mut String, path: &str, at: Pos) -> String {
    let Ok(source) = crate::project::overlay::read_to_string(Path::new(path)) else { return markdown };
    let line = source.lines().nth(at.line.saturating_sub(1) as usize).unwrap_or_default();
    let before = &line[..crate::engine::source::byte_of_col(line, at.col).min(line.len())];
    let Some(from) = before.rfind('\\') else { return markdown };
    let mut rest = line[from + 1..].trim_start_matches(char::is_alphabetic);
    rest = rest.strip_prefix('*').unwrap_or(rest);
    let mut given = String::new();
    for n in 1..=9 {
        if let Some((_, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            rest = after;
            continue;
        }
        let Some((inner, after)) = rest.strip_prefix('{').and_then(|r| r.split_once('}')) else { break };
        rest = after;
        given.push_str(inner);
        if !inner.is_empty() && inner.chars().all(char::is_alphanumeric) && set.contains(inner) {
            markdown = markdown.replace(&format!("{{⟨arg{n}⟩}}"), "{⟨text⟩}");
        }
    }
    let shown = set.split('`').nth(1).unwrap_or_default().trim();
    // the arguments as written, what stands behind the call, or code the run could not set
    let behind = !shown.is_empty() && (rest.trim_start().starts_with(shown) || shown.len() > 2 && rest.contains(shown));
    // a command that looks ahead sets the source that follows it
    let letters = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let next = source.lines().skip(at.line as usize).take(2).collect::<String>();
    let ahead = letters(shown).len() > 2 && letters(&format!("{rest}{next}")).contains(&letters(shown));
    if !given.is_empty() && shown == given.trim() || behind || ahead || shown.contains('\\') {
        set.clear();
    }
    markdown
}

/// The text of a hover as a client reads it, without what the server notes in it for itself.
pub fn read_as(mut markdown: String) -> String {
    if let Some(from) = markdown.find(NOTE)
        && let Some(end) = markdown[from..].find("-->")
    {
        markdown.replace_range(from..from + end + "-->".len(), "");
        return read_as(markdown);
    }
    markdown
}

const NOTE: &str = "<!--";

pub fn markdown_hover(markdown: String) -> Hover {
    let markdown = read_as(markdown);
    Hover {
        contents: HoverContents::Markup(MarkupContent { kind: MarkupKind::Markdown, value: markdown }),
        range: None,
    }
}

fn chain_line(chain: &Json) -> String {
    let steps = chain.as_array().map_or(&[][..], Vec::as_slice);
    let text = |s: &Json, k: &str| s.get(k).and_then(Json::as_str).unwrap_or_default().to_string();
    let one = |s: &Json| {
        let what = match text(s, "role").as_str() {
            "kernel" => "kernel".to_string(),
            role => {
                let who =
                    if s.get("package").is_some_and(Json::is_string) { text(s, "package") } else { "document".into() };
                format!("{}, {}", prose(&who), if role == "in force" { "in force here" } else { "redefined" })
            }
        };
        let saves = match s.get("saved").and_then(Json::as_array) {
            Some(names) if !names.is_empty() => {
                let names: Vec<&str> = names.iter().filter_map(Json::as_str).collect();
                format!(", saves the old meaning as {}", names.iter().map(|n| code(n)).collect::<Vec<_>>().join(", "))
            }
            _ => String::new(),
        };
        {
            let line = s.get("line").and_then(Json::as_u64).unwrap_or_default();
            format!("{} ({what}{saves})", code(&format!("{}:{line}", text(s, "file"))))
        }
    };
    let keep = steps.len().saturating_sub(2);
    let mut parts: Vec<String> = Vec::new();
    if keep > 0 {
        parts.push(format!("+{keep} earlier"));
    }
    parts.extend(steps[keep..].iter().map(one));
    parts.join(" → ")
}

pub(super) fn command_hover(analysis: &Analysis, name: &str, active: Option<Record>) -> Option<String> {
    hover_of(analysis, name, active, None)
}

/// [`command_hover`] of `name`. Where it is the register keeping `counter`, the hover is headed by the counter and says
/// nothing of how the register is written.
pub(super) fn hover_of(
    analysis: &Analysis,
    name: &str,
    active: Option<Record>,
    counter: Option<&str>,
) -> Option<String> {
    let (mut records, mut left) = query::explain_first(analysis, name, MEANINGS).ok()?;
    let place = |r: &Record| (r.get("path").cloned(), r.get("line").cloned());
    if let Some(mut active) = active {
        match records.iter().position(|r| place(r) == place(&active)) {
            Some(i) => records[..=i].rotate_right(1),
            None => {
                active.insert("when".into(), serde_json::json!("in force here"));
                records.insert(0, active);
                left = left.saturating_sub(1);
            }
        }
    }
    let title = code(
        &analysis
            .interner
            .lookup(name)
            .and_then(|s| query::environment_name(analysis, s))
            .map_or_else(|| format!("\\{name}"), |e| format!("\\begin{{{e}}}")),
    );
    let heading = counter.map_or_else(|| title.clone(), |c| format!("Counter {}", code(c)));
    let about_topics = |records: &[Record]| match counter {
        Some(_) => String::new(),
        None => about(&topics(analysis, name, records)),
    };
    let mut markdown = String::new();
    if records.is_empty() {
        let path = analysis.file_name(analysis.main_file).to_string();
        let sites = super::unreached::sites(analysis, &path, name);
        if sites.is_empty() {
            if analysis.plugins.kernel.is_experimental() {
                let kernel = "Unknown: ConTeXt's kernel is not interpreted.";
                return Some(format!("### {heading}\n\n{kernel}\n\n"));
            }
            let does = query::describe(name)?;
            return Some(format!("### {heading}\n\n{does}\n\n"));
        }
        markdown.push_str(&format!("### {heading}: not reached by the analysis\n\n"));
        for site in &sites {
            let file = site.path.rsplit(['/', '\\']).next().unwrap_or(&site.path);
            let short = code(&format!("{file}:{}", site.pos.line));
            let link = format!("[{short}]({}#L{})", uri_text(&site.path), site.pos.line);
            markdown.push_str(&format!("{link} (source scan)\n\n"));
        }
        markdown.push_str(&about_topics(&records));
    }
    for (n, record) in records.iter().enumerate() {
        if n == 1 {
            markdown.push_str(&about_topics(&records));
            markdown.push_str(&format!("{MORE_DEFINITIONS}\n\n"));
        }
        let text = |key: &str| record.get(key).and_then(Json::as_str);
        // a further meaning says when it holds and where it is from
        if n > 0 && record.get("one_of").is_none() {
            let from = from_line(analysis, record, None);
            match text("when") {
                Some(w) => markdown.push_str(&format!("### {heading}: {}\n\n{from}", prose(w))),
                None => markdown.push_str(&format!("- {}\n", from.trim().replace("\n\n", " "))),
            }
            if let Some(chain) = record.get("chain").filter(|c| owners_differ(c)) {
                markdown.push_str(&format!("Redefined by: {}\n\n", chain_line(chain)));
            }
            continue;
        }
        let at = text("path").zip(record.get("line").and_then(Json::as_u64)).map(|(p, l)| (p, l as usize));
        let found = crate::queries::said::said(analysis, name, at, false);
        match text("when") {
            Some(w) => markdown.push_str(&format!("### {heading}: {}\n\n", prose(w))),
            None => markdown.push_str(&format!("### {heading}\n\n")),
        }
        let internal = found.via.as_ref().is_some_and(|v| v.contains('@') && !name.contains('@'));
        let via = found.via.as_ref().map(|v| format!(" (as {})", code(v))).unwrap_or_default();
        match (text("does").filter(|_| text("does_from").is_none()), found.text.as_ref().filter(|_| !internal)) {
            (Some(does), _) => markdown.push_str(&format!("{}\n\n", prose(does))),
            (None, Some((does, Source::Satex))) => markdown.push_str(&format!("{does}\n\n")),
            // what an environment's name copies, as `\document` does after the preamble, says nothing of it
            (None, Some((does, Source::Manual))) if !compares(does) && (via.is_empty() || !title.contains("begin")) => {
                let from = found.manual.as_ref().map(extracted_from_manual).unwrap_or_default();
                markdown.push_str(&format!("{}{via} {from}\n\n", prose(does)));
            }
            (None, Some((does, Source::Comment))) if !via.is_empty() => {
                markdown.push_str(&format!("{}{via} {}\n\n", prose(does), extracted("from the source comment")));
            }
            _ => {}
        }
        let own = own_definition(analysis, record);
        let types = arg_types(record);
        let absent = left_out(record);
        let signature = found
            .usage
            .clone()
            .or_else(|| text("usage").filter(|u| u.contains('⟨')).map(str::to_string))
            .or_else(|| text("signature").filter(|s| !s.is_empty()).map(|sig| format!("\\{name}{}", usage(sig))));
        let signature = signature.filter(|_| counter.is_none()).map(|sig| if own { sig } else { optional_named(&sig) });
        if let Some(sig) = &signature {
            markdown.push_str(&format!("{}\n\n", code(sig)));
        }
        markdown.push_str(&from_line(analysis, record, found.manual.as_ref()));
        let package = text("package").or_else(|| text("class"));
        if let Some(owner) =
            found.owner.as_deref().filter(|o| package.is_some_and(|p| p != *o) && record.get("chain").is_none())
        {
            markdown.push_str(&format!(
                "Provided by {}. {} redefines it.\n\n",
                code(owner),
                code(package.unwrap_or_default())
            ));
        }
        let same = record.get("same_counter").and_then(Json::as_array);
        let same: Vec<&str> = same.into_iter().flatten().filter_map(Json::as_str).collect();
        if !same.is_empty() {
            markdown.push_str(&format!("This is {}: a step of one steps the other.\n\n", same_counter(&same)));
        }
        if let Some(one_of) = record.get("one_of").and_then(Json::as_array) {
            markdown.push_str("Here it holds one of, by path:\n");
            for alt in one_of {
                let body = alt.get("body").and_then(Json::as_str).unwrap_or_default();
                let line = alt.get("line").and_then(Json::as_u64).unwrap_or_default();
                let shown = if body.is_empty() { "(empty)".to_string() } else { code(body) };
                markdown.push_str(&format!("- {shown} (line {line})\n"));
            }
            markdown.push('\n');
        }
        let chains: Vec<&Json> = match record.get("one_of").and_then(Json::as_array) {
            Some(alts) => alts.iter().filter_map(|a| a.get("chain")).filter(|c| c.is_array()).collect(),
            None => record.get("chain").into_iter().collect(),
        };
        for chain in chains.into_iter().filter(|c| owners_differ(c)) {
            markdown.push_str(&format!("Redefined by: {}\n\n", chain_line(chain)));
        }
        let doc = documented(analysis, record);
        let said = |n: &str| doc.as_ref()?.params.iter().find(|(k, _)| format!("⟨arg{k}⟩") == n).map(|(_, t)| t);
        let mut names = placeholders(signature.as_deref().unwrap_or_default());
        let numbered = |(i, p): (usize, &&str)| p.strip_prefix("arg").is_none_or(|k| k.parse() == Ok(i + 1));
        // a star or a hidden argument shifts the numbers, so no name is taken over
        if signature.as_deref().is_some_and(|sig| sig.contains("*?")) || !names.iter().enumerate().all(numbered) {
            names.clear();
        }
        let named = |n: usize| {
            names.get(n - 1).filter(|p| !unnamed(p)).map_or_else(|| format!("⟨arg{n}⟩"), |p| format!("⟨{p}⟩"))
        };
        for n in 1..=9 {
            let arg = &format!("⟨arg{n}⟩");
            let find = |list: &[(String, String)]| list.iter().find(|(a, _)| a == arg).map(|(_, t)| t.clone());
            let facts: Vec<String> = find(&types).into_iter().chain(find(&absent)).collect();
            // a commented argument keeps its number: the comment is its name
            // where the numbers do not map, the type still finds the signature's name
            let fits =
                facts.first().map(|f| format!("⟨{f}⟩")).filter(|f| signature.as_ref().is_some_and(|s| s.contains(f)));
            let label = if said(arg).is_some() { arg.clone() } else { fits.unwrap_or_else(|| named(n)) };
            // a default alone under a number says less than the names the signature has
            let unplaced = label.starts_with("⟨arg") && types.iter().all(|(a, _)| a != arg);
            if unplaced
                && said(arg).is_none()
                && placeholders(signature.as_deref().unwrap_or_default()).iter().any(|p| !unnamed(p))
            {
                continue;
            }
            // what the name already says is not said again
            if facts.is_empty() || (said(arg).is_none() && facts.iter().all(|f| label == format!("⟨{f}⟩"))) {
                continue;
            }
            let comment = said(arg).map(|t| format!(": {}", prose(t))).unwrap_or_default();
            // a default that is another argument is named like it
            let facts = (1..=9).fold(facts.join(", "), |f, k| f.replace(&format!("`#{k}`"), "the argument behind it"));
            markdown.push_str(&format!("- {} {facts}{comment}\n", code(&label)));
        }
        let untyped: Vec<_> = doc
            .iter()
            .flat_map(|d| &d.params)
            .filter(|(n, _)| !types.iter().chain(&absent).any(|(a, _)| *a == format!("⟨arg{n}⟩")))
            .collect();
        for (n, text) in &untyped {
            markdown.push_str(&format!("- `⟨arg{n}⟩` {}\n", prose(text)));
        }
        if let Some(ty) = text("yields") {
            markdown.push_str(&format!("- yields {ty}\n"));
        }
        if !types.is_empty() || !absent.is_empty() || !untyped.is_empty() || text("yields").is_some() {
            markdown.push('\n');
        }
        if let Some(doc) = &doc {
            let silent = text("does").is_none() && found.text.is_none() || own;
            if silent && doc.text.split_whitespace().filter(|w| w.chars().any(char::is_alphabetic)).count() > 1 {
                markdown.push_str(&format!("{} {}\n\n", prose(&doc.text), extracted("from the source comment")));
            }
            if silent && !doc.example.is_empty() {
                markdown.push_str(&format!("{}\n\n", block(&doc.example.join("\n"))));
            }
        } else if text("body").and_then(|b| b.split_whitespace().next()).is_some_and(|w| w.ends_with("-cmd")) {
            markdown.push_str("A text command: what it sets depends on the font encoding in use.\n\n");
        }
        if doc.as_ref().is_none_or(|d| d.example.is_empty()) || !own {
            markdown.push_str(&expansion(analysis, name, record, own));
        }
        markdown.push_str(&found.manual.as_ref().map(|m| example_of(m, name)).unwrap_or_default());
        // noted, so that it is looked up again once a manual is mined, and not stored
        if text("does").is_none() && found.text.is_none() && doc.as_ref().is_none_or(|d| d.text.is_empty()) {
            markdown.push_str(&format!("{NOTE}{}-->", found.none()));
        }
    }
    if records.len() == 1 {
        markdown.push_str(&about_topics(&records));
    }
    if left > 0 {
        let all = code(&format!("satex query explain {name}"));
        markdown.push_str(&format!("{left} more meanings, listed by {all}.\n\n"));
    }
    Some(markdown)
}

/// A sentence that only likens the command to others, is a usage line, or tells of internal
/// macros says nothing of what the command does.
fn compares(sentence: &str) -> bool {
    let first = sentence.split([' ', ',']).next().unwrap_or_default();
    ["Like", "As", "Similarly", "Similar", "Unlike", "Also", "Likewise"].contains(&first)
        || ["In contrast", "In addition"].iter().any(|o| sentence.starts_with(o))
        || sentence.strip_prefix("`\\").and_then(|s| s.split('`').next()).is_some_and(|c| c.contains(['{', '[']))
        || sentence.split('`').skip(1).step_by(2).any(|code| code.starts_with('\\') && code.contains('@'))
}

/// The first topic's first paragraph.
fn about(names: &[String]) -> String {
    let all = crate::queries::knowledge::about(names);
    let mut parts = all.split("\n\n");
    match (parts.next(), parts.next()) {
        // a line such as "Balanced text of any kind." tells no more than the name
        (Some(head), Some(first)) if first.len() > 40 => format!("{head}\n\n{first}\n\n"),
        _ => String::new(),
    }
}

/// The `⟨…⟩` of a signature, in order.
fn placeholders(sig: &str) -> Vec<&str> {
    sig.split('⟨').skip(1).filter_map(|p| Some(p.split_once('⟩')?.0)).collect()
}

fn unnamed(placeholder: &str) -> bool {
    placeholder.strip_prefix("arg").is_some_and(|n| n.parse::<u8>().is_ok())
}

/// An optional argument nothing names is an option.
fn optional_named(sig: &str) -> String {
    let mut parts = sig.split("[⟨arg");
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        match part.split_once('⟩').filter(|(n, _)| n.parse::<u8>().is_ok()) {
            Some((_, rest)) => out.push_str(&format!("[⟨option⟩{rest}")),
            None => out.push_str(&format!("[⟨arg{part}")),
        }
    }
    out
}

fn file_link(analysis: &Analysis, record: &Record) -> Option<String> {
    let text = |key: &str| record.get(key).and_then(Json::as_str);
    let (file, line) = (text("file")?, record.get("line").and_then(Json::as_u64)?);
    let shown = code(&format!("{file}:{line}"));
    let path = (text("path").map(str::to_string))
        .or_else(|| analysis.file_names().into_iter().map(|f| f.to_string()).find(|f| f.ends_with(file)));
    Some(path.map_or_else(|| shown.clone(), |p| format!("[{shown}]({}#L{line})", uri_text(&p))))
}

/// Whether the definition stands in the document's own files, not in the distribution's.
fn own_definition(analysis: &Analysis, record: &Record) -> bool {
    let text = |key: &str| record.get(key).and_then(Json::as_str);
    let installed = |p: &str| analysis.distribution.roots.iter().any(|r| Path::new(p).starts_with(r));
    text("package") == Some("document") || text("path").is_some_and(|p| !installed(p))
}

/// Where a command is from: its package, class or the kernel, the definition and the documentation.
fn from_line(analysis: &Analysis, record: &Record, manual: Option<&crate::plugins::docs::Entry>) -> String {
    let text = |key: &str| record.get(key).and_then(Json::as_str);
    // a record that names no package is of the file that defines it
    let stem = text("file").and_then(|f| f.strip_suffix(".sty").or_else(|| f.strip_suffix(".cls"))).unwrap_or_default();
    let package = text("class").or_else(|| text("package")).filter(|p| !p.is_empty()).unwrap_or(stem);
    let meaning = text("name").and_then(|n| analysis.interner.lookup(n.trim_start_matches('\\')));
    let primitive = meaning.is_some_and(|s| analysis.env.meaning(s).prim().is_some()) && text("body").is_none();
    let class = analysis.facts.loads.iter().any(|l| l.name == package && !l.kind.is_package());
    let package = if own_definition(analysis, record) { "document" } else { package };
    let from = match package {
        _ if text("tag") == Some("primitive") || primitive => "Engine primitive".to_string(),
        "" => String::new(),
        "document" => "Defined in the document".to_string(),
        _ if text("file").is_some_and(|f| f.ends_with(".ltx")) => "From the LaTeX kernel".to_string(),
        "kernel" => "From the LaTeX kernel".to_string(),
        name => format!("From {} {}", if class { "class" } else { "package" }, code(name)),
    };
    let mut parts: Vec<String> = [from].into_iter().filter(|f| !f.is_empty()).collect();
    parts.extend(file_link(analysis, record));
    let mut after = String::new();
    if let Some((doc, url)) = manual.and_then(|m| m.link.as_ref()) {
        parts.push(link(doc, url));
    } else if let (Some(doc), Some(url)) = (text("documentation"), text("reference")) {
        parts.push(link(doc, url));
    } else if let Some(doc) = text("documentation") {
        after = format!("{}\n\n", prose(doc));
    }
    match parts.is_empty() {
        true => after,
        false => format!("{}\n\n{after}", parts.join(" · ")),
    }
}

/// Whether a chain of redefinitions says more than one package's own steps.
fn owners_differ(chain: &Json) -> bool {
    let steps = chain.as_array().map_or(&[][..], Vec::as_slice);
    let owner = |s: &Json| s.get("package").and_then(Json::as_str).map(str::to_string);
    let first = steps.first().and_then(owner);
    first.is_none() || steps.iter().any(|s| owner(s) != first)
}

/// What a command expands to, where it is the document's own or short. A robust command's wrapper
/// `\protect \x ` is followed to the definition behind it.
fn expansion(analysis: &Analysis, name: &str, record: &Record, own: bool) -> String {
    let text = |key: &str| record.get(key).and_then(Json::as_str);
    let text_command = text("body")
        .and_then(|b| b.split_whitespace().next())
        .is_some_and(|w| w.ends_with("-cmd") || !own && w.starts_with("\\__cmd_"));
    if text("tag") == Some("primitive") || text_command {
        return String::new();
    }
    let pretty = &analysis.settings.type_plugins.pretty;
    if let Some(shown) = text("pretty").filter(|_| own && pretty.enabled) {
        let lines: Vec<&str> = shown.trim().lines().collect();
        if let [line] = lines[..] {
            return format!("Expands to {}\n\n", code(line));
        }
        let cut = match lines.len() > pretty.lines {
            true => format!("\n… {}", crate::util::plural(lines.len() - pretty.lines, "more line")),
            false => String::new(),
        };
        return format!(
            "Expands to\n{}\n\n",
            block(&format!("{}{cut}", lines[..lines.len().min(pretty.lines)].join("\n")))
        );
    }
    let Some(mut body) = text("body").map(str::to_string) else { return String::new() };
    if body.trim_end() == format!("\\protect \\{name}") {
        let inner = query::explain_first(analysis, &format!("{name} "), 1).ok().and_then(|(r, _)| r.into_iter().next());
        body = inner.and_then(|r| Some(r.get("body")?.as_str()?.to_string())).unwrap_or_default();
    }
    if body.is_empty() || body.trim_end() == format!("\\{name}") {
        return String::new();
    }
    if own {
        let (shown, more) = first_lines(&body, pretty.width, pretty.lines);
        if more == 0 && !shown.contains('\n') {
            return format!("Expands to {}\n\n", code(&shown));
        }
        let cut =
            if more > 0 { format!("\n… {}", crate::util::plural(more, "more character")) } else { String::new() };
        return format!("Expands to\n{}\n\n", block(&format!("{shown}{cut}")));
    }
    match body.chars().count() <= analysis.settings.conventions.completion.body && !body.contains('\n') {
        true => format!("Expands to {}\n\n", code(&body)),
        false => String::new(),
    }
}

fn typesets(analysis: &Analysis, name: &str, path: &str, at: Pos) -> String {
    let read = !analysis.plugins.kernel.is_experimental();
    let Some(sym) = analysis.interner.lookup(name).filter(|_| read) else { return String::new() };
    let call = (analysis.facts.expansions.iter())
        .filter(|e| e.name == sym && e.span.line == at.line && e.span.col <= at.col)
        .filter(|e| analysis.file_name(e.span.file) == path && analysis.project_file(e.span.file))
        .map(|e| e.span)
        .max_by_key(|s| (s.file, s.col));
    call.and_then(|call| query::typeset_by(analysis, call))
        .map_or_else(String::new, |set| format!("**Typesets {set} here**\n\n"))
}

fn topics(analysis: &Analysis, name: &str, records: &[Record]) -> Vec<String> {
    let mut out: Vec<String> = std::iter::once(format!("\\{name}"))
        .chain(
            records
                .iter()
                .flat_map(|r| r.get("types").and_then(Json::as_array).into_iter().flatten().filter_map(Json::as_str))
                .filter_map(|t| Some(t.split_once(' ')?.1.to_string())),
        )
        .collect();
    if let Some(meaning) = analysis.interner.lookup(name).map(|s| analysis.env.meaning(s)) {
        // a character stands for a number, which is no argument of it
        let ty = crate::analysis::roles::Ty::of_meaning(&meaning);
        out.extend(ty.filter(|t| *t != crate::analysis::roles::Ty::Number).map(|t| t.to_string()));
        if let Some(crate::engine::builtins::Primitive::Register(k)) = meaning.prim() {
            out.push(k.as_str().to_string());
        }
    }
    out
}

fn arg_types(record: &Record) -> Vec<(String, String)> {
    numbered(record, "types")
}

fn left_out(record: &Record) -> Vec<(String, String)> {
    let say = |holds: String| {
        // how it is read ends in brackets: `{} (={cap})`, `no value (!)`
        let read = holds.strip_suffix(')').and_then(|h| h.rsplit_once(" ("));
        match read.filter(|(_, how)| *how == "!" || how.starts_with("={")) {
            Some((holds, "!")) => format!("{}, no space before it", without(holds)),
            Some((holds, key)) => format!("{}, read as {}", without(holds), code(key)),
            None => without(&holds),
        }
    };
    numbered(record, "left_out").into_iter().map(|(arg, holds)| (arg, say(holds))).collect()
}

fn without(holds: &str) -> String {
    match holds {
        "no value" => "no value when left out, which `\\IfNoValueTF` tells from an empty one".to_string(),
        "{}" => "empty when left out".to_string(),
        text => {
            let text = text.strip_prefix('{').and_then(|t| t.strip_suffix('}')).unwrap_or(text);
            format!("{} when left out", code(text))
        }
    }
}

fn numbered(record: &Record, field: &str) -> Vec<(String, String)> {
    let types = record.get(field).and_then(Json::as_array).into_iter().flatten().filter_map(Json::as_str);
    types
        .filter_map(|t| t.strip_prefix('#')?.split_once(' '))
        .map(|(n, ty)| (format!("⟨arg{n}⟩"), ty.to_string()))
        .collect()
}

fn parameter_items(analysis: &Analysis, doc: &Text, before: &str, pos: Pos) -> Option<Vec<CompletionItem>> {
    let typed =
        before.strip_suffix('#').or_else(|| before.trim_end_matches(|c: char| c.is_ascii_digit()).strip_suffix('#'))?;
    if typed.ends_with('#') {
        return None;
    }
    let path = analysis.file_name(analysis.main_file);
    let def = (analysis.facts.defs.iter())
        .filter(|d| d.span.line <= pos.line && analysis.file_name(d.span.file) == path && d.mac.is_some())
        .max_by_key(|d| (d.span.line, d.span.col))?;
    let arity = def.mac.as_ref()?.parameter_text.arity;
    let name = analysis.interner.name(def.name).to_string();
    let record = query::explain(analysis, std::slice::from_ref(&name), false).ok()?.0.into_iter().next();
    let types = record.as_ref().map(arg_types).unwrap_or_default();
    let comment = record.as_ref().and_then(|r| documented(analysis, r));
    let start = to_lsp(doc, Pos::new(pos.line, pos.col - (before.len() - typed.len()) as u32));
    let range = Range { start, end: to_lsp(doc, pos) };
    let items = (1..=arity).map(|n| {
        let ty = types.iter().find(|(a, _)| *a == format!("⟨arg{n}⟩")).map(|(_, t)| t.clone());
        let about = comment.as_ref().and_then(|d| d.params.iter().find(|(k, _)| *k == n)).map(|(_, t)| t.clone());
        let label = format!("#{n}");
        CompletionItem {
            text_edit: Some(lsp_types::CompletionTextEdit::Edit(TextEdit { range, new_text: label.clone() })),
            detail: Some(
                [ty.clone(), Some(format!("parameter {n} of \\{name}"))]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join("  "),
            ),
            documentation: about.map(lsp_types::Documentation::String),
            kind: Some(CompletionItemKind::VARIABLE),
            sort_text: Some(format!("{n:02}")),
            label,
            ..Default::default()
        }
    });
    Some(items.collect())
}

fn extracted(origin: &str) -> String {
    format!("*({origin})*")
}

fn extracted_from_manual(m: &crate::plugins::docs::Entry) -> String {
    let manual = m.link.as_ref().and_then(|(l, _)| l.strip_prefix("texdoc ")).unwrap_or(&m.from);
    let section =
        m.at.as_ref().and_then(|p| p.section.as_ref()).map(|s| format!(", § {}", prose(s))).unwrap_or_default();
    let origin = match &m.link {
        Some((_, url)) => format!("from the {}{section}", link(&format!("{manual} manual"), url)),
        None => format!("from the {}{section}", prose(&format!("{manual} manual"))),
    };
    extracted(&origin)
}

/// The first of the manual's examples that is short enough for a hover.
fn example_of(m: &crate::plugins::docs::Entry, name: &str) -> String {
    let own = m.at.as_ref().map_or("", |p| p.path.as_str());
    // `\cmd{\x}` in a documentation's prose only names `\x`
    let mentioned = format!("{{\\{name}}}");
    let short = m.examples.iter().filter(|e| e.end.saturating_sub(e.line) < 6);
    let text = short
        .filter_map(|e| e.text(own))
        .find(|t| !t.contains(&mentioned) && !t.contains("{macrocode}") && !t.contains("\n<*"));
    text.map_or_else(String::new, |text| format!("Example from the manual:\n```latex\n{text}\n```\n\n"))
}

fn documented(analysis: &Analysis, record: &Record) -> Option<crate::knowledge::doccomment::DocComment> {
    let path = record.get("path").and_then(Json::as_str)?;
    let line = record.get("line").and_then(Json::as_u64)? as usize;
    crate::knowledge::doccomment::above(
        &crate::project::overlay::read_to_string(std::path::Path::new(path)).ok()?,
        line,
        &analysis.settings.docs.comment_markers,
    )
}

fn argument_of(before: &str) -> Option<(String, u32)> {
    let chars: Vec<char> = before.chars().collect();
    let mut i = chars.len();
    let mut depth = 0;
    loop {
        i = i.checked_sub(1)?;
        match chars[i] {
            '}' | ']' => depth += 1,
            '{' | '[' if depth == 0 => break,
            '{' | '[' => depth -= 1,
            _ => {}
        }
    }
    let mut done = 0;
    loop {
        while i > 0 && chars[i - 1] == ' ' {
            i -= 1;
        }
        let close = *chars.get(i.checked_sub(1)?)?;
        let open = match close {
            '}' => '{',
            ']' => '[',
            _ => break,
        };
        let mut depth = 0;
        loop {
            i = i.checked_sub(1)?;
            if chars[i] == close {
                depth += 1;
            } else if chars[i] == open {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
        }
        done += 1;
    }
    let end = i;
    while i > 0 && (chars[i - 1].is_ascii_alphabetic() || chars[i - 1] == '@' || chars[i - 1] == '*') {
        i -= 1;
    }
    (i > 0 && chars[i - 1] == '\\' && i < end).then(|| (chars[i..end].iter().collect(), done))
}

pub fn signature_help(analysis: &Analysis, doc: &Text, position: Position) -> Option<lsp_types::SignatureHelp> {
    let pos = to_pos(doc, position);
    let line = doc.line(pos.line);
    let (name, done) = argument_of(split_col(line, pos.col).0)?;
    let (records, _) = query::explain(analysis, std::slice::from_ref(&name), false).ok()?;
    let record = records.iter().find(|r| r.get("signature").and_then(Json::as_str).is_some_and(|s| !s.is_empty()))?;
    let label = format!("\\{name}{}", usage(record.get("signature").and_then(Json::as_str)?));
    let comment = documented(analysis, record);
    let types = arg_types(record);
    let absent = left_out(record);
    let mut parameters = Vec::new();
    for n in 1..=9u8 {
        let arg = format!("⟨arg{n}⟩");
        if !label.contains(&arg) {
            break;
        }
        let text = comment.as_ref().and_then(|d| d.params.iter().find(|(k, _)| *k == n)).map(|(_, t)| t.clone());
        let ty = types.iter().find(|(a, _)| *a == arg).map(|(_, t)| t.clone());
        let text = match (ty, text) {
            (Some(ty), Some(text)) => Some(format!("{ty}: {text}")),
            (ty, text) => ty.or(text),
        };
        let holds = absent.iter().find(|(a, _)| *a == arg).map(|(_, t)| t.clone());
        let text = text.into_iter().chain(holds).reduce(|a, b| format!("{a}, {b}"));
        parameters.push(lsp_types::ParameterInformation {
            label: lsp_types::ParameterLabel::Simple(arg),
            documentation: text.map(lsp_types::Documentation::String),
        });
    }
    let documentation = comment.map(|d| d.text).filter(|t| !t.is_empty()).map(lsp_types::Documentation::String);
    Some(lsp_types::SignatureHelp {
        signatures: vec![lsp_types::SignatureInformation {
            label,
            documentation,
            parameters: Some(parameters),
            active_parameter: Some(done),
        }],
        active_signature: Some(0),
        active_parameter: Some(done),
    })
}

pub fn usage(sig: &str) -> String {
    let chars: Vec<char> = sig.chars().collect();
    let (mut out, mut i, mut n) = (String::new(), 0, 0);
    let group = |at: usize| -> usize {
        if chars.get(at) != Some(&'{') {
            return at;
        }
        let mut depth = 0;
        for (j, c) in chars.iter().enumerate().skip(at) {
            depth += match c {
                '{' => 1,
                '}' => -1,
                _ => 0,
            };
            if depth == 0 {
                return j + 1;
            }
        }
        chars.len()
    };
    let mut arg = |open: &str, close: &str| {
        n += 1;
        format!("{open}⟨arg{n}⟩{close}")
    };
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        match c {
            '‹' => {
                let end = chars[i..].iter().position(|c| *c == '›').map_or(chars.len(), |k| i + k);
                out.extend(&chars[i..end]);
                i = end + 1;
            }
            's' => out.push('*'),
            'm' | 'v' => out.push_str(&arg("{", "}")),
            'o' => out.push_str(&arg("[", "]")),
            'O' => {
                out.push_str(&arg("[", "]"));
                i = group(i);
            }
            't' if i < chars.len() => {
                out.push(chars[i]);
                i += 1;
            }
            'd' | 'r' | 'D' | 'R' if i + 1 < chars.len() => {
                out.push_str(&arg(&chars[i].to_string(), &chars[i + 1].to_string()));
                i += 2;
                if c.is_uppercase() {
                    i = group(i);
                }
            }
            'l' => out.push_str(&arg("", "")),
            'u' => {
                let end = group(i);
                let delimiter: String = chars[(i + 1).min(end)..end.saturating_sub(1).max(i + 1)].iter().collect();
                out.push_str(&arg("", &delimiter));
                i = end;
            }
            'e' | 'E' => {
                let end = group(i);
                chars[i..end]
                    .iter()
                    .filter(|c| !"{}".contains(**c))
                    .for_each(|c| out.push_str(&arg(&format!("{c}{{"), "}")));
                i = if c == 'E' { group(end) } else { end };
            }
            '=' if chars.get(i) == Some(&'{') => i = group(i),
            '+' | '!' | '>' => {
                if c == '>' {
                    i = group(i);
                }
            }
            '⟨' | '[' => {
                let close = if c == '⟨' { '⟩' } else { ']' };
                let end = chars[i..].iter().position(|&x| x == close).map_or(chars.len(), |p| i + p + 1);
                out.push(c);
                out.extend(&chars[i..end]);
                i = end;
            }
            other => out.push(other),
        }
    }
    out
}

fn bib_style_hover(analysis: &Analysis, path: &str, pos: Pos, word: &str) -> Option<String> {
    use crate::engine::builtins::OccKind;
    let here = |line: u32, file| line == pos.line && analysis.file_name(file) == path;
    let bibtex = analysis
        .facts
        .occurrences
        .iter()
        .any(|o| o.key == word && o.kind == OccKind::BibStyle && here(o.span.line, o.span.file));
    let kinds = |o: &String| -> &'static [&'static str] {
        match o.split_once('=') {
            Some((k, v)) if v.trim() == word => match k.trim() {
                "style" => &["bbx", "cbx"],
                "bibstyle" => &["bbx"],
                "citestyle" => &["cbx"],
                _ => &[],
            },
            _ => &[],
        }
    };
    let load = analysis.facts.loads.iter().find(|l| {
        l.name == "biblatex" && here(l.span.line, l.span.file) && l.options.iter().any(|o| !kinds(o).is_empty())
    });
    if !bibtex && load.is_none() {
        return None;
    }
    let (what, topic) = if bibtex { ("BibTeX", "bst") } else { ("biblatex", "biblatex style") };
    let exts: BTreeSet<&str> = match load.filter(|_| !bibtex) {
        Some(l) => l.options.iter().flat_map(|o| kinds(o).iter().copied()).collect(),
        None => BTreeSet::from(["bst"]),
    };
    let mut md = heading(&format!("{what} style"), word);
    let own = load.and_then(|l| l.path.as_deref()).and_then(|p| Path::new(p).parent());
    for ext in exts {
        let file = format!("{word}.{ext}");
        let shipped = own.filter(|_| !bibtex).map(|d| d.join(ext).join(&file));
        if let Some(found) = style_file(analysis, path, &file, shipped) {
            md.push_str(&format!("{}\n\n", code(&found.display().to_string())));
        }
    }
    let databases: Vec<&str> = analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| o.kind == OccKind::Bibliography)
        .map(|o| o.key.as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if !databases.is_empty() {
        md.push_str(&format!(
            "It formats the cited entries of {}.\n\n",
            databases.iter().map(|d| code(d)).collect::<Vec<_>>().join(", ")
        ));
    }
    md.push_str(&crate::queries::knowledge::about(&[format!("{topic} {word}")]));
    Some(md)
}

pub(super) use crate::plugins::bib::model::style_file;

fn loads_on_line<'a>(
    analysis: &'a Analysis,
    path: &'a str,
    line: u32,
) -> impl Iterator<Item = &'a crate::analysis::facts::Load> {
    analysis.facts.loads.iter().filter(move |l| l.span.line == line && analysis.file_name(l.span.file) == path)
}

fn option_hover(analysis: &Analysis, doc: &Text, path: &str, pos: Pos) -> Option<String> {
    let found = super::plugins::hover_types(analysis, doc, path, pos);
    let place = found.place.filter(|_| found.hits.iter().any(|h| h.ty == crate::analysis::roles::Ty::Options))?;
    let arg = place.arg();
    if arg.item().contains('=') {
        return None;
    }
    // the place reaches the end of the word under the cursor: the option may go on (`gradient angle`)
    let after = rest_of(doc, pos);
    let tail = after.trim_start_matches(|c| !super::type_at::ENDS.contains(c));
    let option = arg.whole_item(tail, &[',', '=', ']', '}']);
    let option = option.trim();
    // LaTeX hands each option to every package of the list: each that knows it says what it does.
    let packages = loaded_with(&arg, &after);
    let mut said: Vec<(String, bool)> = packages.iter().map(|p| option_markdown(analysis, p, option)).collect();
    if said.iter().any(|(_, known)| *known) {
        said.retain(|(_, known)| *known);
    } else {
        said.truncate(1);
    }
    let said: Vec<String> = said.into_iter().map(|(md, _)| md).collect();
    (!option.is_empty() && !said.is_empty()).then(|| said.join("\n"))
}

/// The code from `pos` on, as far as an argument list reaches.
fn rest_of(doc: &Text, pos: Pos) -> String {
    let mut out = split_col(doc.line(pos.line), pos.col).1.to_string();
    for n in pos.line + 1..=(pos.line + super::type_at::LINES).min(doc.line_count() as u32) {
        out.push('\n');
        out.push_str(doc.line(n));
    }
    out.split('\n').map(uncommented).collect::<Vec<_>>().join("\n")
}

/// The packages or classes the option list `arg` goes to: the names after it (`[side]{footmisc}`,
/// `\PassOptionsToPackage{side}{footmisc}`).
fn loaded_with(arg: &Arg, after: &str) -> Vec<String> {
    let close = if arg.open == '[' { ']' } else { '}' };
    let after = after.find(close).map_or("", |i| &after[i + 1..]);
    let named = crate::analysis::roles::braced_groups(after);
    let names = named.first().into_iter().flat_map(|g| g.trim_matches(['{', '}']).split(','));
    // LaTeX names a package given with its folder (`{lib/pkg}`) by the file alone (`\filename@parse`)
    let own = |n: &str| Some(Path::new(n.trim()).file_name()?.to_str()?.to_string());
    names.filter_map(own).collect()
}

/// The file of the package or class `name`: the one the run loaded, else the one a load would find.
fn package_file(analysis: &Analysis, name: &str) -> Option<PathBuf> {
    // a package given with its folder (`{lib/pkg}`) goes by the file's name
    let own = |l: &str| Path::new(l).file_name().is_some_and(|f| f == name);
    let load = analysis.facts.loads.iter().find(|l| own(&l.name) && l.kind.is_package());
    load.and_then(|l| l.path.clone().map(PathBuf::from))
        .or_else(|| ["sty", "cls"].iter().find_map(|ext| analysis.distribution.tex_file(&format!("{name}.{ext}"))))
}

/// What `option` of the package or class `name` does, and whether it declares or documents it:
/// the one text hover and completion show.
pub(super) fn option_markdown(analysis: &Analysis, name: &str, option: &str) -> (String, bool) {
    let load = analysis.facts.loads.iter().find(|l| l.name == name && l.kind.is_package());
    let path = package_file(analysis, name);
    let mut md = format!("### Option {} of {}\n\n", code(option), code(name));
    let key = |of: &str| of.strip_suffix(option).is_some_and(|head| head.ends_with(['@', '/']));
    let declared = load.and_then(|l| l.file).and_then(|file| {
        let mut own = analysis.facts.defs.iter().filter(|d| d.span.file == file);
        own.find(|d| {
            (d.tag == "option" && d.subject.is_some_and(|s| analysis.interner.name(s) == option))
                || key(analysis.interner.name(d.name))
        })
    });
    // the manual's option of this name may be a key of one of its commands: only the package's own is meant
    let own =
        load.is_none_or(|l| l.file.is_none()) || declared.is_some() || query::accepts_option(analysis, name, option);
    let mined = path
        .filter(|_| own && analysis.settings.plugins.docs)
        .and_then(|p| crate::plugins::docs::index(&analysis.settings.docs).lookup(&p, &format!("option:{option}")));
    if let Some((m, does)) = mined.as_ref().and_then(|m| Some((m, m.text.as_deref()?))) {
        md.push_str(&format!("{} {}\n\n", prose(does), extracted_from_manual(m)));
    }
    let known = declared.is_some() || mined.is_some();
    match declared {
        Some(d) => md.push_str(&format!(
            "declared at {}\n",
            code(&format!("{}:{}", analysis.short_name(d.span.file), d.span.line))
        )),
        None if mined.is_some() || load.is_none() => {}
        None => md.push_str(&match crate::queries::file_options::known(analysis, name).options.get(option) {
            Some(of) => {
                let warns = of.warns.as_ref().map(|text| format!("warns: {}\n\n", prose(text))).unwrap_or_default();
                format!("{warns}{} reads the file {} for it.\n", code(name), code(&of.file))
            }
            None => format!("not declared by {}: passed to its handler for other options\n", code(name)),
        }),
    }
    (md, known)
}

pub(super) fn load_hover(analysis: &Analysis, path: &str, pos: Pos, word: &str) -> Option<String> {
    let load = loads_on_line(analysis, path, pos.line).find(|l| l.name == word)?;
    let mut md = heading(load.kind.as_str(), &load.name);
    let path_of = load.path.as_deref().map(std::path::Path::new);
    if let Some(about) = path_of.and_then(|p| crate::plugins::docs::about(&analysis.settings.docs, p)) {
        md.push_str(&format!("{}\n\n", prose(&about)));
    }
    if let Some(provided) = &load.provided {
        md.push_str(&format!("{}\n\n", prose(provided)));
    }
    let mut lines = Vec::new();
    match query::offered_by(analysis, &load.name) {
        Some(value) => lines.push(format!("**options:** {}", prose(&value))),
        None if !load.options.is_empty() => lines.push(format!("**given:** {}", prose(&load.options.join(", ")))),
        None => {}
    }
    let Some(file) = load.file else {
        md.push_str(&lines.join("\n\n"));
        let found = if load.path.is_some() { "found, not read" } else { "not found" };
        md.push_str(&format!("\n\n{found} · {}\n", package_links(analysis, &load.name, load.path.as_deref())));
        return Some(md);
    };
    let mut defined: Vec<&str> = analysis
        .facts
        .defs
        .iter()
        .filter(|d| d.span.file == file && !matches!(d.tag, "option" | "key"))
        .map(|d| analysis.interner.name(d.name))
        .filter(|n| !n.is_empty() && !analysis.settings.conventions.is_internal(n))
        .filter(|n| n.chars().all(|c| c.is_ascii_alphabetic() || c == '*'))
        .collect();
    defined.sort();
    defined.dedup();
    if !defined.is_empty() {
        let shown: Vec<String> = defined.iter().take(8).map(|n| code(&format!("\\{n}"))).collect();
        let more =
            if defined.len() > shown.len() { format!(", +{}", defined.len() - shown.len()) } else { String::new() };
        lines.push(format!("**defines {}:** {}{more}", defined.len(), shown.join(", ")));
    }
    let mut loads: Vec<&str> =
        analysis.facts.loads.iter().filter(|l| l.span.file == file).map(|l| l.name.as_str()).collect();
    loads.dedup();
    if !loads.is_empty() {
        lines.push(format!("**loads:** {}", prose(&loads.join(", "))));
    }
    let found: Vec<String> = analysis
        .facts
        .diagnostics
        .iter()
        .filter(|d| d.span.file == file)
        .take(3)
        .map(|d| format!("- `{}` {}", d.code, prose(d.message.lines().next().unwrap_or(""))))
        .collect();
    md.push_str(&lines.join("\n\n"));
    if !found.is_empty() {
        md.push_str(&format!("\n\n{}", found.join("\n")));
    }
    let short = code(&format!("{}:1", analysis.short_name(file)));
    let at = load.path.as_deref().map_or_else(|| short.clone(), |p| format!("[{short}]({}#L1)", uri_text(p)));
    md.push_str(&format!("\n\n{at} · {}\n", package_links(analysis, &load.name, load.path.as_deref())));
    Some(md)
}

fn package_links(analysis: &Analysis, name: &str, path: Option<&str>) -> String {
    let manual = link(&format!("texdoc {name}"), &format!("https://texdoc.org/serve/{name}/0"));
    format!("{manual} · {}", link("CTAN", &query::ctan(analysis, name, path)))
}

fn typed_target(analysis: &Analysis, doc: &Text, path: &str, pos: Pos, word: &str) -> Option<Location> {
    let sources = Sources::default();
    let at = |span: crate::engine::tex::Span| record_location(&query::place(analysis, span), &sources, None);
    let line = doc.line(pos.line);
    let before = split_col(line, pos.col).0;
    let arg = argument_at(before);
    if let Some(arg) = arg.as_ref().filter(|a| a.open == '[') {
        let key = arg.whole_item(&line[before.len()..], &[',', '=', ']']);
        let key = key.split('=').next().unwrap_or_default().trim();
        let file = loads_on_line(analysis, path, pos.line).find_map(|l| l.file)?;
        let def = analysis.facts.defs.iter().find(|d| {
            d.span.file == file
                && ((d.tag == "option" && d.subject.is_some_and(|s| analysis.interner.name(s) == key))
                    || (d.tag == "key"
                        && analysis.interner.name(d.name).rsplit('/').next().is_some_and(|last| last == key)))
        })?;
        return at(def.span);
    }
    let found = super::plugins::hover_types(analysis, doc, path, pos);
    if found.hits.iter().any(|h| h.ty == crate::analysis::roles::Ty::Key(crate::analysis::roles::KeyKind::Color)) {
        let def = analysis.facts.colors.iter().rev().find(|c| c.name == word)?;
        return at(def.span);
    }
    arg.filter(|a| a.open == '{' && a.cmd == "begin")?;
    let letter = line[before.len()..].chars().next().filter(|c| c.is_ascii_alphabetic())?;
    let sym = analysis.interner.lookup(&format!("NC@find@{letter}"))?;
    let def = analysis.facts.defs.iter().rev().find(|d| d.name == sym)?;
    at(def.span)
}

fn load_target(analysis: &Analysis, path: &str, pos: Pos, word: &str) -> Option<GotoDefinitionResponse> {
    let candidates: Vec<_> = loads_on_line(analysis, path, pos.line).collect();
    let single = if let [one] = candidates.as_slice() { Some(one) } else { None };
    let load = *candidates.iter().find(|l| l.name == word).or(single)?;
    let uri = path_uri(load.path.as_deref()?);
    Some(GotoDefinitionResponse::Array(vec![Location { uri, range: Range::default() }]))
}

fn file_target(analysis: &Analysis, doc: &Text, pos: Pos) -> Option<GotoDefinitionResponse> {
    let line = doc.line(pos.line);
    let (before, after) = split_col(line, pos.col);
    let arg = argument_at(before).filter(|a| a.open == '{')?;
    let at = crate::analysis::roles::braced_groups(arg.groups).len();
    let roles = crate::analysis::roles::roles(analysis, arg.cmd);
    let ty = roles
        .iter()
        .filter(|r| r.arg == at)
        .map(|r| r.kind.ty())
        .find(|t| matches!(t, crate::analysis::roles::Ty::File(_)))?;
    let name = format!("{}{}", arg.item(), after.split([',', '}']).next().unwrap_or_default().trim_end());
    let (exts, _) = file_exts(analysis, ty)?;
    let main = analysis
        .files
        .get(usize::from(analysis.main_file))
        .map(|f| crate::project::paths::dir_of(std::path::Path::new(&f.path)));
    let dirs = [Some(analysis.project.root.clone()), main];
    let beside = dirs.into_iter().flatten().flat_map(|d| {
        let names = std::iter::once(name.clone()).chain(exts.iter().map(|e| format!("{name}.{e}"))).collect::<Vec<_>>();
        names.into_iter().map(move |n| d.join(n))
    });
    let found = beside
        .chain(crate::plugins::bib::resolve(analysis, &name, None).filter(|_| exts.iter().any(|e| e == "bib")))
        .find(|p| p.is_file())?;
    let uri = path_uri(&found.to_string_lossy());
    Some(GotoDefinitionResponse::Array(vec![Location { uri, range: Range::default() }]))
}

pub fn definition(analysis: &Analysis, doc: &Text, path: &str, position: Position) -> Option<GotoDefinitionResponse> {
    let pos = to_pos(doc, position);
    let (name, is_command) = code_word(analysis, doc, path, pos)?;
    if let Some(target) = typed_target(analysis, doc, path, pos, &name) {
        return Some(GotoDefinitionResponse::Array(vec![target]));
    }
    if let Some(target) = file_target(analysis, doc, pos).or_else(|| load_target(analysis, path, pos, &name)) {
        return Some(target);
    }
    let sources = Sources::default();
    let line = doc.line(pos.line);
    let before = split_col(line, pos.col).0;
    if !is_command && let Some(arg) = argument_at(before) {
        let key = arg.whole_item(&line[before.len()..], &[',', '=', ']', '}']).trim().to_string();
        let resolved = key_list_owner(&arg).and_then(|owner| query::resolve_key(analysis, &owner, &key));
        let found = resolved.or_else(|| {
            query::pgfkeys(analysis, None).into_iter().find(|r| {
                r.get("key").and_then(Json::as_str).is_some_and(|k| {
                    k.rsplit_once('/').is_some_and(|(_, last)| last == key) || k.ends_with(&format!("/{key}"))
                })
            })
        });
        if let Some(at) =
            found.as_ref().and_then(|r| r.get("defined")?.as_object()).and_then(|d| record_location(d, &sources, None))
        {
            return Some(GotoDefinitionResponse::Array(vec![at]));
        }
    }
    // a command around `\ref{sec:#1}` names the key `sec:` and the word
    let name = match is_command {
        false => (super::plugins::hover_types(analysis, doc, path, pos).hits.iter())
            .find(|h| matches!(h.ty, crate::analysis::roles::Ty::Key(_)))
            .map_or_else(|| name.clone(), |h| format!("{}{name}{}", h.prefix, h.suffix)),
        true => name,
    };
    // where a command is defined is known, while its records try its arguments, which takes long
    let places = || {
        let sym = analysis.interner.lookup(&name)?;
        let places: Vec<Record> =
            analysis.defs_of(sym).iter().map(|&i| query::place(analysis, analysis.facts.defs[i].span)).collect();
        (!places.is_empty()).then_some(places)
    };
    let mut records = if is_command {
        match places() {
            Some(places) => places,
            None => query::explain(analysis, std::slice::from_ref(&name), true).ok()?.0,
        }
    } else {
        let keys: Vec<Record> = query::occurrences_with(analysis, &name)
            .into_iter()
            .filter(|r| {
                let kind = r.get("kind").and_then(Json::as_str);
                kind.is_some_and(|k| matches!(k, "label" | "bibitem" | "entry" | "key"))
            })
            .chain(crate::plugins::bib::known(analysis).iter().filter(|e| e.key == name).map(|e| {
                Record::from_iter([("path".into(), Json::from(e.file.as_str())), ("line".into(), Json::from(e.line))])
            }))
            .collect();
        if keys.is_empty() { query::explain(analysis, std::slice::from_ref(&name), true).ok()?.0 } else { keys }
    };
    let expanded: Vec<Record> =
        records.iter().filter_map(|r| r.get("expanded").and_then(Json::as_object).cloned()).collect();
    records.extend(expanded);
    let kernel = analysis.interner.lookup(&name).and_then(|s| analysis.kernel_sites.get(&s));
    records.extend(kernel.map(|span| query::place(analysis, *span)));
    let build = |r: &Record| r.get("path").and_then(Json::as_str).is_some_and(|p| analysis.build_file(Path::new(p)));
    if records.iter().any(|r| !build(r) && r.get("line").is_some()) {
        records.retain(|r| !build(r));
    }
    let mut locations: Vec<Location> = Vec::new();
    for at in records.iter().filter_map(|r| record_location(r, &sources, Some((&name, is_command)))) {
        if !locations.contains(&at) {
            locations.push(at);
        }
    }
    // The run may stop before a later file defines the name, so scan the source.
    if locations.is_empty() && is_command {
        let shown = |site: &super::unreached::Site| {
            super::type_at::file_of(analysis, &site.path).is_some_and(|file| {
                super::type_at::read_as_text(
                    analysis,
                    crate::engine::tex::Span { file, line: site.pos.line, col: site.pos.col },
                )
            })
        };
        for site in super::unreached::sites(analysis, path, &name).into_iter().filter(|s| !shown(s)) {
            crate::util::progress::note!(
                "satex: \\{name} at {}:{} not reached by the analysis (source scan)",
                site.path,
                site.pos.line
            );
            let position = to_lsp(&site.text, site.pos);
            locations.push(Location { uri: path_uri(&site.path), range: Range::new(position, position) });
        }
    }
    if locations.is_empty() {
        let at = |r: &Record| {
            let reference = r.get("reference").and_then(Json::as_str).and_then(|u| u.parse().ok());
            let uri = reference.or_else(|| r.get("path").and_then(Json::as_str).map(path_uri))?;
            Some(Location { uri, range: Range::default() })
        };
        locations.extend(records.iter().filter_map(at));
    }
    (!locations.is_empty()).then_some(GotoDefinitionResponse::Array(locations))
}

fn bound_sites(
    analysis: &Analysis,
    path: &str,
    position: Position,
    name: &str,
    is_command: bool,
    declarations: bool,
) -> (Vec<Record>, bool) {
    if !is_command {
        return (query::occurrences_with(analysis, name), true);
    }
    let (calls, defs) = query::calls_and_definitions_of(analysis, &format!("\\{name}"));
    let binding = |r: &Record| r.get("definition").or_else(|| r.get("node")).and_then(Json::as_u64);
    let sources = Sources::default();
    let here = (position.line, position.character);
    let at_cursor = calls.iter().chain(&defs).find_map(|r| {
        let (p, range) = site_range(r, &sources, name, is_command)?;
        let inside = (range.start.line, range.start.character) <= here && here <= (range.end.line, range.end.character);
        (p == path && inside).then(|| binding(r)).flatten()
    });
    // a use that expands nothing has no binding of its own: only definitions tell meanings apart
    let one = at_cursor.is_none_or(|id| defs.iter().all(|r| binding(r) == Some(id)));
    let all = calls.into_iter().chain(defs.into_iter().filter(|_| declarations));
    (all.filter(|r| at_cursor.is_none_or(|id| binding(r) == Some(id))).collect(), one)
}

/// Every place of the name under the cursor, each once. A register read by `\the` runs nothing the run records, so a
/// command of one meaning is also found where rename finds it spelled.
fn places(
    analysis: &Analysis,
    path: &str,
    position: Position,
    name: &str,
    is_command: bool,
    declarations: bool,
) -> Vec<Location> {
    let sources = Sources::default();
    let (mut sites, one) = bound_sites(analysis, path, position, name, is_command, declarations);
    if !is_command {
        sites.extend(alias_sites(analysis, path, position, name, &sites, &sources));
    }
    let word = |r: &Record| r.get("key").and_then(Json::as_str).filter(|_| !is_command).unwrap_or(name).to_string();
    let mut out: Vec<Location> =
        sites.iter().filter_map(|r| record_location(r, &sources, Some((&word(r), is_command)))).collect();
    if is_command && one {
        let defs = query::calls_and_definitions_of(analysis, &format!("\\{name}")).1;
        let declared: Vec<(String, Range)> =
            (defs.iter().filter(|_| !declarations)).filter_map(|r| site_range(r, &sources, name, true)).collect();
        for site in crate::queries::rename::spellings(analysis, &sources, name) {
            let Some(text) = sources.get(&site.path) else { continue };
            let range = Range { start: to_lsp(&text, site.start), end: to_lsp(&text, site.end) };
            if !declared.iter().any(|(p, r)| *p == site.path && r.start == range.start) {
                out.push(Location { uri: path_uri(&site.path), range });
            }
        }
    }
    let mut seen = crate::fixed::HashSet::default();
    out.retain(|l| seen.insert((l.uri.as_str().to_string(), l.range.start.line, l.range.start.character)));
    out
}

fn alias_sites(
    analysis: &Analysis,
    path: &str,
    position: Position,
    name: &str,
    own: &[Record],
    sources: &Sources,
) -> Vec<Record> {
    let key = |r: &Record| matches!(r.get("kind").and_then(Json::as_str), Some("key" | "key-use"));
    let on = |r: &&Record| {
        site_range(r, sources, name, false).is_some_and(|(p, range)| {
            p == path && range.start.line == position.line && range.start <= position && position <= range.end
        })
    };
    if !own.iter().filter(on).any(key) {
        return Vec::new();
    }
    let counters = crate::analysis::machine::Counters::of(analysis);
    let others = counters.others(name);
    others.iter().flat_map(|n| query::occurrences_with(analysis, n)).filter(key).collect()
}

pub fn references(
    analysis: &Analysis,
    doc: &Text,
    path: &str,
    position: Position,
    declarations: bool,
) -> Option<Vec<Location>> {
    let pos = to_pos(doc, position);
    let (name, is_command) = code_word(analysis, doc, path, pos)?;
    let locations = places(analysis, path, position, &name, is_command, declarations);
    (!locations.is_empty()).then_some(locations)
}

fn site_range(record: &Record, sources: &Sources, name: &str, is_command: bool) -> Option<(String, Range)> {
    let path = record.get("path").and_then(Json::as_str)?;
    let line = record.get("line").and_then(Json::as_u64)? as u32;
    let col = record.get("col").and_then(Json::as_u64).unwrap_or(1) as u32;
    let text = sources.get(path)?;
    let text_line = text.line(line);
    let from = crate::engine::source::byte_of_col(text_line, col);
    let needle = if is_command { format!("\\{name}") } else { name.to_string() };
    let mut search = from;
    if !is_command {
        search += text_line[from..].find('{').map_or(0, |i| i + 1);
    }
    let found = text_line[search..].match_indices(&needle).map(|(i, _)| search + i).find(|&at| {
        let after = text_line[at + needle.len()..].chars().next();
        !(is_command
            && name.chars().all(|c| c.is_ascii_alphabetic() || c == '@')
            && after.is_some_and(|c| c.is_ascii_alphabetic() || c == '@'))
    })?;
    let first = crate::engine::source::col_of_byte(text_line, found) + u32::from(is_command);
    let width = crate::engine::source::columns(name) as u32;
    let range =
        Range { start: to_lsp(&text, Pos::new(line, first)), end: to_lsp(&text, Pos::new(line, first + width)) };
    Some((path.to_string(), range))
}

pub fn highlights(analysis: &Analysis, doc: &Text, path: &str, position: Position) -> Option<Vec<DocumentHighlight>> {
    let pos = to_pos(doc, position);
    let (name, is_command) = code_word(analysis, doc, path, pos)?;
    let here = path_uri(path);
    let out: Vec<DocumentHighlight> = places(analysis, path, position, &name, is_command, true)
        .into_iter()
        .filter(|l| l.uri == here)
        .map(|l| DocumentHighlight { range: l.range, kind: Some(DocumentHighlightKind::TEXT) })
        .collect();
    (!out.is_empty()).then_some(out)
}

/// An editor asks this on every menu, so the sites wait for `rename`.
pub fn prepare_rename(analysis: &Analysis, doc: &Text, position: Position) -> Option<PrepareRenameResponse> {
    let pos = to_pos(doc, position);
    let (name, is_command, col) = word_span(doc.line(pos.line), pos.col)?;
    let key = crate::queries::rename::target(analysis, &name, is_command).ok()?;
    let start = Pos::new(pos.line, col + u32::from(is_command));
    let end = Pos::new(pos.line, start.col + crate::engine::source::columns(&name) as u32);
    Some(PrepareRenameResponse::RangeWithPlaceholder {
        range: Range { start: to_lsp(doc, start), end: to_lsp(doc, end) },
        placeholder: key,
    })
}

pub fn rename(
    analysis: &Analysis,
    doc: &Text,
    path: &str,
    position: Position,
    new_name: &str,
    run: impl FnOnce() -> Option<Analysis>,
) -> Result<(WorkspaceEdit, Option<String>), String> {
    let pos = to_pos(doc, position);
    let (name, is_command, col) = word_span(doc.line(pos.line), pos.col).ok_or("nothing renamable here")?;
    let (sources, at) = (Sources::default(), (path, Pos::new(pos.line, col)));
    let mut changes: std::collections::HashMap<Uri, Vec<TextEdit>> = std::collections::HashMap::new();
    let renamed = crate::queries::rename::rename(analysis, &sources, at, (&name, is_command), new_name, run)?;
    for edit in renamed.edits {
        let text = sources.get(&edit.path).ok_or_else(|| format!("{} cannot be read", edit.path))?;
        let range = Range { start: to_lsp(&text, edit.start), end: to_lsp(&text, edit.end) };
        changes.entry(path_uri(&edit.path)).or_default().push(TextEdit { range, new_text: edit.replacement });
    }
    Ok((WorkspaceEdit { changes: Some(changes), ..Default::default() }, renamed.note))
}

fn symbol_kind(kind: &str) -> Option<SymbolKind> {
    match kind {
        "section" => Some(SymbolKind::NAMESPACE),
        "label" => Some(SymbolKind::CONSTANT),
        "begin-environment" => Some(SymbolKind::MODULE),
        _ => None,
    }
}

#[allow(deprecated)]
fn symbol(name: String, kind: SymbolKind, location: Location) -> SymbolInformation {
    SymbolInformation { name, kind, tags: None, deprecated: None, location, container_name: None }
}

#[allow(deprecated)]
pub fn workspace_symbols(analysis: &Analysis, query_text: &str) -> Vec<SymbolInformation> {
    let needle = query_text.to_lowercase();
    let sources = Sources::default();
    let mut out = Vec::new();
    let mut add = |record: &Record, name: &str, kind: SymbolKind| {
        if !name.is_empty()
            && name.to_lowercase().contains(&needle)
            && let Some(location) = record_location(record, &sources, None)
        {
            out.push(symbol(name.to_string(), kind, location));
        }
    };
    for record in query::run(analysis, Query::Occurrences, &Filter::Always) {
        let Some(kind) = record.get("kind").and_then(Json::as_str).and_then(symbol_kind) else { continue };
        if let Some(key) = record.get("key").and_then(Json::as_str) {
            add(&record, key, kind);
        }
    }
    for record in query::run(analysis, Query::Definitions, &Filter::Always) {
        if record.get("origin").and_then(Json::as_str) == Some("document")
            && let Some(name) = record.get("name").and_then(Json::as_str)
        {
            add(&record, name, SymbolKind::FUNCTION);
        }
    }
    out
}

pub fn completion(analysis: &Analysis, doc: &Text, path: &str, position: Position) -> CompletionResponse {
    let mut out = completion_at(analysis, doc, path, position);
    // a file without a preamble gets no item that needs a load
    let (CompletionResponse::Array(items) | CompletionResponse::List(lsp_types::CompletionList { items, .. })) =
        &mut out;
    let sources = crate::linter::fix::Sources::default();
    sources.open(path, doc.body());
    let edits = crate::linter::fix::Edits { analysis, sources: &sources };
    for it in items.iter_mut() {
        let Some(load) = it.data.as_ref().and_then(|d| d["load"].as_str()).map(str::to_string) else { continue };
        let Some((cmd, lib)) = crate::linter::shared::load_parts(&load) else { continue };
        let planned = edits.load(cmd, &[lib], "").unwrap_or_default();
        let planned: Vec<TextEdit> = (planned.into_iter().filter(|e| e.path == path))
            .map(|e| {
                let at = to_lsp(doc, e.start);
                TextEdit { range: Range { start: at, end: at }, new_text: e.replacement }
            })
            .collect();
        if !planned.is_empty() {
            it.additional_text_edits = Some(planned);
        }
    }
    out
}

fn completion_at(analysis: &Analysis, doc: &Text, path: &str, position: Position) -> CompletionResponse {
    let pos = to_pos(doc, position);
    let line = doc.line(pos.line);
    let (before, after) = split_col(line, pos.col);
    if let Some(items) = super::directive::completion(before) {
        return CompletionResponse::Array(items);
    }
    match super::directive::in_comment(before) {
        Some(super::directive::InComment::Names(mut items)) => {
            let typed = crate::engine::source::columns(before.rsplit('\\').next().unwrap_or_default()) as u32 + 1;
            let range = Range { start: to_lsp(doc, Pos::new(pos.line, pos.col.saturating_sub(typed))), end: position };
            for it in &mut items {
                let new_text = it.insert_text.take().unwrap_or_default();
                it.text_edit = Some(lsp_types::CompletionTextEdit::Edit(TextEdit { range, new_text }));
            }
            return CompletionResponse::Array(items);
        }
        Some(super::directive::InComment::Nothing) => return CompletionResponse::Array(Vec::new()),
        Some(super::directive::InComment::Code) | None => {}
    }
    if let Some(items) = super::directive::relations(before) {
        return CompletionResponse::Array(items);
    }
    if analysis.plugins.kernel.is_experimental()
        && let Some(items) = super::context::completion(doc, before, pos)
    {
        return CompletionResponse::Array(items);
    }
    if let Some(items) = parameter_items(analysis, doc, before, pos) {
        return CompletionResponse::Array(items);
    }
    if let Some(items) = super::dialogs::float_completion(analysis, doc, path, pos) {
        return CompletionResponse::Array(items);
    }
    if let Some(items) = super::plugins::listing::items(analysis, doc, path, pos) {
        return CompletionResponse::Array(items);
    }
    let at = super::type_at::type_at(analysis, doc, path, pos);
    let (items, searched) = typed_items(analysis, doc, path, &at, after, pos);
    match at.place.as_ref() {
        Some(place) if !cs_re().is_match(before) => {
            let arg = place.arg();
            let mut items = items;
            let typed = arg.item();
            if arg.open == '{' && !typed.contains('=') {
                let typed = &at.item.typed;
                let plain = |c: char| c.is_alphanumeric() || ":-_./*".contains(c);
                let mut rest =
                    crate::engine::source::columns(&after[..after.find(|c| !plain(c)).unwrap_or(after.len())]);
                // a file name may hold blanks, so it runs to the next `}` or `,`
                if items.iter().any(|i| i.kind == Some(CompletionItemKind::FILE))
                    && let Some(end) = after.find(['}', ',', '{', '%', '\\'])
                    && after[end..].starts_with(['}', ','])
                {
                    rest = crate::engine::source::columns(after[..end].trim_end());
                }
                let behind = &after[after.char_indices().nth(rest).map_or(after.len(), |(i, _)| i)..];
                // before a comma the list goes on: its brace stands behind the last entry
                let close = if behind.trim_start().starts_with(['}', ',']) { "" } else { "}" };
                let range = Range {
                    start: to_lsp(doc, Pos::new(pos.line, pos.col - crate::engine::source::columns(typed) as u32)),
                    end: to_lsp(doc, Pos::new(pos.line, pos.col + rest as u32)),
                };
                for it in items.iter_mut().filter(|i| i.text_edit.is_none() && i.insert_text.is_none()) {
                    let new_text = format!("{}{close}", it.label);
                    it.text_edit = Some(lsp_types::CompletionTextEdit::Edit(TextEdit { range, new_text }));
                }
            }
            // an editor's word would stop at `-` or `>` and filter the option out
            if arg.open == '[' {
                let typed = typed.rsplit(['=', '\n']).next().unwrap_or_default().trim_start();
                let start = to_lsp(doc, Pos::new(pos.line, pos.col - crate::engine::source::columns(typed) as u32));
                let range = Range { start, end: position };
                for it in items.iter_mut().filter(|i| i.text_edit.is_none()) {
                    let new_text = it.insert_text.take().unwrap_or_else(|| it.label.clone());
                    it.filter_text.get_or_insert_with(|| it.label.clone());
                    it.text_edit = Some(lsp_types::CompletionTextEdit::Edit(TextEdit { range, new_text }));
                }
            }
            CompletionResponse::List(lsp_types::CompletionList { is_incomplete: searched, items })
        }
        _ if !items.is_empty() => CompletionResponse::Array(items),
        _ => {
            let file = super::type_at::file_of(analysis, path).unwrap_or(analysis.main_file);
            let letters = analysis.facts.letters_at(file, pos.line, pos.col);
            // a command completes only where one is being typed: its `\` right before the letters, or a whole
            // control symbol (`\\`, `\,`: a `\` and one non-letter, tex.web §354) as the name typed
            let word = before.chars().rev().take_while(|c| c.is_alphabetic() || letters.contains(c)).count();
            let symbol = control_symbol(before, &letters).map(String::from);
            if symbol.is_none() && before.chars().rev().nth(word) != Some('\\') {
                return CompletionResponse::Array(Vec::new());
            }
            let typed = symbol.as_deref().unwrap_or_else(|| {
                before
                    .rfind('\\')
                    .map(|i| &before[i + 1..])
                    .filter(|t| t.chars().all(|c| c.is_alphabetic() || letters.contains(&c)))
                    .unwrap_or("")
            });
            let math = in_math(doc, pos, &analysis.settings.conventions.completion.math_environments);
            let (mut items, more) = command_items(analysis, file, pos, typed, math);
            // what a package not loaded yet defines goes last. The index is not waited for, the editor asks again.
            let known = crate::linter::shared::exports_ready(analysis);
            if known {
                extend_new(&mut items, unloaded_items(analysis, doc, path, typed, false));
            }
            let more = more || !known;
            if let Some(want) = argument_at(before).and_then(|arg| quantity_wanted(analysis, &arg)) {
                for item in &mut items {
                    let sym = analysis.interner.lookup(&item.label);
                    let ty = sym.and_then(|s| crate::analysis::roles::Ty::of_meaning(&analysis.env.meaning(s)));
                    let register = want == crate::analysis::roles::Ty::Register
                        && matches!(ty, Some(crate::analysis::roles::Ty::Reg(_)));
                    if register || ty.is_some_and(|t| t.leq(want)) {
                        item.sort_text = item.sort_text.take().map(|s| format!("!{s}"));
                    }
                }
            }
            if !math && symbol.is_none() && analysis.settings.conventions.completion.wrap_math {
                wrap_math(analysis, doc, file, pos, typed, &mut items);
            }
            // an editor's word would not hold the symbol, so its items replace from after the `\`
            if symbol.is_some() {
                items.retain(|i| i.label.starts_with(typed));
                let range = Range { start: to_lsp(doc, Pos::new(pos.line, pos.col.saturating_sub(1))), end: position };
                for it in &mut items {
                    let new_text = it.insert_text.take().unwrap_or_else(|| it.label.clone());
                    it.text_edit = Some(lsp_types::CompletionTextEdit::Edit(TextEdit { range, new_text }));
                }
            }
            if symbol.is_none() {
                keep_arguments(doc, pos, typed, after, &mut items);
            }
            CompletionResponse::List(lsp_types::CompletionList { is_incomplete: more, items })
        }
    }
}

fn keep_arguments(doc: &Text, pos: Pos, typed: &str, after: &str, items: &mut [CompletionItem]) {
    let mut end = 0;
    while after[end..].starts_with(['{', '['])
        && let Some(next) = super::tabular::group_end(after, end)
    {
        end = next;
    }
    if end == 0 {
        return;
    }
    let escaped = |given: &str| given.replace('\\', "\\\\").replace('$', "\\$").replace('}', "\\}");
    let column = |c: u32| to_lsp(doc, Pos::new(pos.line, c));
    let start = column(pos.col.saturating_sub(crate::engine::source::columns(typed) as u32));
    for it in items.iter_mut() {
        if let Some(data) = it.data.as_mut().filter(|d| d["fill"] == true) {
            data["fill"] = serde_json::json!(false);
        }
        if it.text_edit.is_some() || it.insert_text_format != Some(InsertTextFormat::SNIPPET) {
            continue;
        }
        let Some(snippet) = it.insert_text.take() else { continue };
        let name = snippet.find(['{', '[', '(', '$']).unwrap_or(snippet.len());
        let (name, mut fields) = snippet.split_at(name);
        // what stands there stays, and an empty group takes the field of its place
        let (mut kept, mut at, mut empty) = (String::new(), 0, false);
        while at < end {
            let Some(next) = super::tabular::group_end(after, at) else { break };
            let given = &after[at..next];
            let brace = given.starts_with('{') && fields.starts_with('{');
            let field = brace.then(|| super::tabular::group_end(fields, 0)).flatten();
            let (this, rest) = fields.split_at(field.unwrap_or(0));
            fields = rest;
            if field.is_some() && given[1..given.len() - 1].trim().is_empty() {
                kept.push_str(this);
                empty = true;
            } else {
                kept.push_str(&escaped(given));
            }
            at = next;
        }
        let missing = empty || fields.starts_with('{') && fields.contains('$');
        let (new_text, upto) = match missing {
            true => (format!("{name}{kept}{fields}"), pos.col + crate::engine::source::columns(&after[..end]) as u32),
            false => (name.to_string(), pos.col),
        };
        let range = Range { start, end: column(upto) };
        it.text_edit = Some(lsp_types::CompletionTextEdit::Edit(TextEdit { range, new_text }));
    }
}

/// The control symbol `before` ends with (`\\`, `\,`), else none (tex.web §354).
fn control_symbol(before: &str, letters: &[char]) -> Option<char> {
    let mut back = before.chars().rev();
    let x = back.next().filter(|c| !c.is_alphabetic() && !c.is_whitespace() && !letters.contains(c))?;
    (back.take_while(|&c| c == '\\').count() % 2 == 1).then_some(x)
}

fn quantity_wanted(analysis: &Analysis, arg: &Arg) -> Option<crate::analysis::roles::Ty> {
    use crate::analysis::roles::Ty;
    let at = crate::analysis::roles::braced_groups(arg.groups).len();
    let roles = crate::analysis::roles::roles(analysis, arg.cmd);
    let (_, ty) = crate::analysis::roles::arg_types(&roles).into_iter().find(|(a, _)| arg.open == '{' && *a == at)?;
    let ty = if matches!(ty, Ty::Reg(_)) { ty.parent() } else { ty };
    (ty.leq(Ty::Quantity) || ty == Ty::Register).then_some(ty)
}

pub(super) fn cs_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\\[A-Za-z@]*$").unwrap())
}

pub(super) struct Arg<'a> {
    pub(super) cmd: &'a str,
    pub(super) open: char,
    pub(super) groups: &'a str,
    pub(super) col: u32,
    pub(super) inside: &'a str,
}

impl Arg<'_> {
    pub(super) fn item(&self) -> &str {
        self.inside.rsplit(',').next().unwrap_or_default().trim_start()
    }

    fn whole_item(&self, after: &str, stops: &[char]) -> String {
        format!("{}{}", self.item(), after.split(stops).next().unwrap_or_default())
    }
}

pub(super) fn argument_at(before: &str) -> Option<Arg<'_>> {
    static HEAD: OnceLock<Regex> = OnceLock::new();
    let head = HEAD
        .get_or_init(|| Regex::new(r"\\([A-Za-z@]+)\*?((?:\s*(?:\[[^\[\]]*\]|\{[^{}]*\}|\([^()]*\)))*)\s*$").unwrap());
    let mut depth = 0u32;
    for (i, c) in before.char_indices().rev() {
        match c {
            '}' | ']' => depth += 1,
            '{' | '[' if depth > 0 => depth -= 1,
            '{' | '[' => {
                let caps = head.captures(&before[..i])?;
                let start = caps.get(0)?.start();
                return Some(Arg {
                    cmd: caps.get(1)?.as_str(),
                    open: c,
                    groups: caps.get(2)?.as_str(),
                    col: crate::engine::source::col_of_byte(before, start),
                    inside: &before[i + 1..],
                });
            }
            _ => {}
        }
    }
    None
}

fn before_word(doc: &Text, pos: Pos) -> u32 {
    let line = doc.line(pos.line);
    let before = split_col(line, pos.col).0;
    before.chars().rev().take_while(|c| c.is_alphanumeric() || *c == '*').count() as u32
}

fn same_counter(names: &[&str]) -> String {
    format!("the same counter as {}", names.iter().map(|n| code(n)).collect::<Vec<_>>().join(", "))
}

fn extend_new(out: &mut Vec<CompletionItem>, items: impl IntoIterator<Item = CompletionItem>) {
    let new: Vec<_> = items.into_iter().filter(|i| !out.iter().any(|o| o.label == i.label)).collect();
    out.extend(new);
}

fn item(label: String, kind: CompletionItemKind, detail: Option<String>, rank: usize) -> CompletionItem {
    CompletionItem {
        sort_text: Some(format!("{rank:05}{label}")),
        label,
        kind: Some(kind),
        detail,
        ..Default::default()
    }
}

fn typed_items(
    analysis: &Analysis,
    doc: &Text,
    path: &str,
    at: &super::type_at::At,
    after: &str,
    pos: Pos,
) -> (Vec<CompletionItem>, bool) {
    use crate::analysis::roles::{KeyKind, Ty};
    use crate::engine::builtins::OccKind;
    let mut out: Vec<CompletionItem> = Vec::new();
    let mut searched = false;
    let shown = analysis.settings.conventions.completion.shown;
    for hit in at.hits.iter().filter(|h| !h.defines) {
        let typed = hit.typed.as_deref().unwrap_or(&at.item.typed);
        let arg = at.place.as_ref().map(super::type_at::Place::arg);
        if let Some(items) = super::plugins::complete(analysis, doc, path, pos, at, hit) {
            let keyed = matches!(hit.ty, Ty::Key(KeyKind::Option | KeyKind::Pgf | KeyKind::Declared));
            let valued = arg.as_ref().is_some_and(|a| {
                a.open != '['
                    && a.inside.rsplit(',').next().is_some_and(|k| k.contains('='))
                    && !query::options(analysis, a.cmd).is_empty()
            });
            if (keyed && valued) || hit.value {
                return (items, false);
            }
            // options not tried yet: the editor asks again
            searched |= hit.ty == Ty::Options && !crate::util::lock(&analysis.sandboxes.packages).is_empty();
            extend_new(&mut out, items);
            continue;
        }
        let items = match (hit.ty, &arg) {
            (Ty::Key(KeyKind::Label), _) => {
                let labels = analysis.facts.occurrences.iter().filter(|o| o.kind == OccKind::Label);
                let labels: std::collections::BTreeMap<&str, _> =
                    labels.filter_map(|o| Some((o.key.strip_prefix(hit.prefix.as_str())?, o))).collect();
                let known = super::labels::Labels::of(analysis);
                let labels = labels.into_iter().filter(|(k, _)| !k.is_empty()).map(|(k, o)| {
                    let about = known.about(o);
                    CompletionItem {
                        label_details: about
                            .map(|a| lsp_types::CompletionItemLabelDetails { detail: None, description: Some(a) }),
                        ..item(k.to_string(), CompletionItemKind::REFERENCE, None, 0)
                    }
                });
                searched = true;
                let mut items = super::search::found(labels.collect(), typed, shown, described);
                items.extend(super::plugins::label_browser(analysis, path, to_lsp(doc, pos), typed));
                items
            }
            (Ty::Key(KeyKind::Cite), _) => {
                searched = true;
                super::search::found(cite_items(analysis, typed), typed, shown, |it| {
                    it.filter_text.clone().unwrap_or_default()
                })
            }
            (Ty::Named(crate::engine::tex::RegKind::Count), _) => {
                let counters = crate::analysis::machine::Counters::of(analysis);
                let names = counters.names().filter(|n| n.starts_with(typed.trim()));
                let shown = names.filter(|n| !analysis.settings.conventions.is_internal(n));
                shown
                    .map(|n| {
                        let same = counters.others(n);
                        let what = if same.is_empty() { "counter".into() } else { same_counter(&same) };
                        item(n.to_string(), CompletionItemKind::VARIABLE, Some(what), 0)
                    })
                    .collect()
            }
            (Ty::Key(KeyKind::Environment), Some(arg)) => {
                let (items, unsure) = environment_items(analysis, doc, path, arg, after, pos);
                searched |= unsure;
                items
            }
            (Ty::File(kind), _) if hit.file && !(hit.prefix.is_empty() && hit.suffix.is_empty()) => {
                let ext = match kind {
                    crate::analysis::roles::FileKind::Sty
                    | crate::analysis::roles::FileKind::Cls
                    | crate::analysis::roles::FileKind::Theme => kind.ext(),
                    _ => None,
                };
                library_items(analysis, &hit.prefix, &hit.suffix, ext.map(|e| format!(".{e}")).as_deref(), typed)
            }
            (ty @ Ty::File(_), _) => {
                searched = true;
                files(analysis, file_exts(analysis, ty).into_iter(), typed.trim())
            }
            (ty @ (Ty::Reg(_) | Ty::Register), Some(arg)) if arg.open == '{' && typed.is_empty() => {
                register_items(analysis, ty)
            }
            _ if !hit.prefix.is_empty() => (defined_with(analysis, &hit.prefix, typed).into_iter())
                .map(|n| {
                    let what = made_at(analysis, &format!("{}{n}", hit.prefix), &n);
                    item(n, CompletionItemKind::REFERENCE, what, 0)
                })
                .collect(),
            _ => Vec::new(),
        };
        extend_new(&mut out, items);
    }
    (out, searched)
}

fn described(it: &CompletionItem) -> String {
    let about = it.label_details.as_ref().and_then(|l| l.description.as_deref());
    [it.detail.as_deref(), about].into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// Said of offered values that may not be all.
const OTHERS: &str = ", others possible";

pub(super) fn package_options(analysis: &Analysis, doc: &Text, arg: &Arg, pos: Pos) -> Vec<CompletionItem> {
    let packages = loaded_with(arg, &rest_of(doc, pos));
    if let Some((key, typed)) = arg.item().split_once('=') {
        let Some(package) = packages.first() else { return Vec::new() };
        let values = query::option_values(analysis, package, key.trim());
        let others = if values.complete { "" } else { OTHERS };
        let mut items: Vec<CompletionItem> = (values.accepted.into_iter())
            .filter(|v| v.starts_with(typed.trim()))
            .map(|v| item(v, CompletionItemKind::VALUE, Some(format!("{} of {package}{others}", key.trim())), 0))
            .collect();
        items.extend(files(analysis, option_files(analysis, package, key.trim()).into_iter(), typed.trim()));
        return items;
    }
    let mut out = Vec::new();
    for package in &packages {
        let detail = |d: Option<String>| {
            d.filter(|d| !d.is_empty()).map_or(package.clone(), |d| format!("without a value: {d}  ({package})"))
        };
        let complaining = query::complaining_options(analysis, package);
        let mut options = query::package_options(analysis, package);
        let named = crate::queries::file_options::known(analysis, package).options.into_iter();
        let named: Vec<_> = named.filter(|(n, _)| options.iter().all(|(o, _)| o != n)).collect();
        let warned = named.iter().filter_map(|(n, of)| Some((n.clone(), of.warns.clone()?)));
        let warned: std::collections::BTreeMap<String, String> = warned.collect();
        options.extend(named.into_iter().map(|(n, _)| (n, None)));
        let options = options.into_iter().filter(|(key, _)| complaining.get(key) != Some(&true));
        extend_new(
            &mut out,
            options.map(|(key, d)| {
                let data = serde_json::json!({ "option": key, "of": packages });
                let warns = complaining.contains_key(&key);
                let warning = warned.get(&key).map(|text| format!("warns: {text}  ({package})"));
                let rank = warns || warning.is_some();
                let detail = warning.unwrap_or_else(|| detail(d));
                let mut it = item(key, CompletionItemKind::PROPERTY, Some(detail), rank.into());
                it.data = Some(data);
                if warns {
                    (it.tags, it.deprecated) = (Some(vec![CompletionItemTag::DEPRECATED]), Some(true));
                }
                it
            }),
        );
    }
    out
}

pub(super) fn reads_keys(analysis: &Analysis, arg: &Arg, behind: &str) -> bool {
    let owner = key_list_owner(arg).unwrap_or_default();
    // an environment's arguments stand after its name
    let groups = match arg.cmd {
        "begin" => arg.groups.trim_start().split_once('}').map_or("", |(_, rest)| rest),
        _ => arg.groups,
    };
    !query::options(analysis, &owner).is_empty()
        && (analysis.interner.lookup(&owner))
            .is_none_or(|sym| crate::analysis::probe::reads_keys(analysis, sym, groups, arg.open, behind))
}

/// The arguments that follow `arg`, from the text `after` the cursor in it.
fn arguments_behind<'a>(arg: &Arg, after: &'a str) -> &'a str {
    let close = if arg.open == '[' { ']' } else { '}' };
    let behind = after.find(close).map_or("", |i| &after[i + 1..]);
    let mut end = 0;
    while behind[end..].starts_with(['{', '['])
        && let Some(next) = super::tabular::group_end(behind, end)
    {
        end = next;
    }
    &behind[..end]
}

pub(super) fn bracket_keys(analysis: &Analysis, doc: &Text, arg: &Arg, pos: Pos) -> Vec<CompletionItem> {
    let target = key_list_owner(arg).unwrap_or_else(|| arg.cmd.to_string());
    let keys = reads_keys(analysis, arg, arguments_behind(arg, &rest_of(doc, pos)));
    if let Some((key, _)) = arg.item().split_once('=').filter(|_| keys) {
        let families = query::options(analysis, &target);
        let mut dirs: Vec<String> =
            families.iter().filter_map(|r| r.get("family")?.as_str()).map(str::to_string).collect();
        dirs.dedup();
        return value_items(analysis, &target, &dirs, key.trim());
    }
    let mut items = if keys { option_items(&KeyPictures::new(analysis), &target) } else { Vec::new() };
    if items.is_empty() && floats(analysis, &target) {
        let typed = arg.inside;
        let letters = super::dialogs::letters(analysis).into_iter().filter(|(c, _)| !typed.contains(*c));
        return letters
            .enumerate()
            .map(|(i, (c, why))| item(c.to_string(), CompletionItemKind::VALUE, Some(why.to_string()), i))
            .collect();
    }
    if items.is_empty()
        && let Some(default) = optional_default(analysis, &target, arg.groups.matches('[').count())
    {
        items.push(item(default.clone(), CompletionItemKind::VALUE, Some("default".into()), 0));
        if default.trim().parse::<u8>().is_ok() {
            items.extend(
                (0..=9u8)
                    .map(|n| n.to_string())
                    .filter(|n| *n != default)
                    .map(|n| item(n, CompletionItemKind::VALUE, None, 1)),
            );
        }
    }
    items
}

fn cite_items(analysis: &Analysis, typed: &str) -> Vec<CompletionItem> {
    use crate::engine::builtins::OccKind;
    let entries = crate::plugins::bib::known(analysis);
    let mut out: Vec<CompletionItem> = entries
        .iter()
        .map(|e| {
            let who = e.author.split(" and ").next().unwrap_or_default();
            let surname = who.split(',').next().unwrap_or(who).split_whitespace().last().unwrap_or_default();
            let detail = match (surname, e.year.as_str()) {
                ("", "") => e.kind.clone(),
                (s, "") => s.to_string(),
                ("", y) => y.to_string(),
                (s, y) => format!("{s} ({y})"),
            };
            CompletionItem {
                filter_text: Some(format!("{} {} {} {}", e.key, e.title, e.author, e.year)),
                label_details: Some(lsp_types::CompletionItemLabelDetails {
                    detail: None,
                    description: Some(
                        format!("{detail} {}", crate::queries::outline::clean(&e.title)).trim().to_string(),
                    ),
                }),
                documentation: (!e.title.is_empty())
                    .then(|| lsp_types::Documentation::String(format!("{}\n{} {}", e.title, e.author, e.year))),
                ..item(e.key.clone(), CompletionItemKind::REFERENCE, Some(detail), 0)
            }
        })
        .collect();
    let known: BTreeSet<&str> = entries.iter().map(|e| e.key.as_str()).collect();
    let occ = analysis.facts.occurrences.iter().filter(|o| matches!(o.kind, OccKind::BibItem | OccKind::Cite));
    let mut other: std::collections::BTreeMap<&str, usize> = Default::default();
    for k in occ.map(|o| o.key.as_str()).filter(|k| !k.is_empty() && !known.contains(k)) {
        *other.entry(k).or_default() += 1;
    }
    let other = other.into_iter().filter(|(k, n)| !(*k == typed && *n == 1));
    out.extend(other.map(|(k, _)| item(k.to_string(), CompletionItemKind::REFERENCE, None, 1)));
    out
}

fn environment_items(
    analysis: &Analysis,
    doc: &Text,
    path: &str,
    arg: &Arg,
    after: &str,
    pos: Pos,
) -> (Vec<CompletionItem>, bool) {
    let mut out = Vec::new();
    let open = open_environments(analysis, (pos.line, arg.col));
    let snippet = arg.cmd == "begin";
    let close = after.starts_with('}');
    let fresh = close || !after.starts_with(|c: char| c.is_alphanumeric() || ":-_./*@".contains(c));
    let here = open.iter().rev().enumerate().filter(|_| !snippet);
    out.extend(here.map(|(i, e)| CompletionItem {
        sort_text: Some(format!("!{i:04}")),
        ..item(e.clone(), CompletionItemKind::MODULE, Some("open here".into()), i)
    }));
    let snippet_edit = |it: &mut CompletionItem, typed: u32, new_text: String| {
        let range = Range {
            start: to_lsp(doc, Pos::new(pos.line, pos.col - typed)),
            end: to_lsp(doc, Pos::new(pos.line, pos.col + close as u32)),
        };
        it.text_edit = Some(lsp_types::CompletionTextEdit::Edit(TextEdit { range, new_text }));
        it.insert_text_format = Some(InsertTextFormat::SNIPPET);
    };
    let tiers = &analysis.settings.conventions.completion.tiers;
    let mut begun: crate::fixed::HashMap<&str, u32> = Default::default();
    for o in &analysis.facts.occurrences {
        if o.kind == crate::engine::builtins::OccKind::BeginEnvironment && o.span.line != pos.line {
            *begun.entry(&*o.key).or_default() += 1;
        }
    }
    let own: crate::fixed::HashSet<_> =
        analysis.facts.defs.iter().filter(|d| analysis.project_file(d.span.file)).map(|d| d.name).collect();
    let uses = |env: &str| {
        let own = analysis.interner.lookup(env).is_some_and(|s| own.contains(&s));
        (begun.get(env).copied().unwrap_or(0), own)
    };
    let ranks = Ranks::of(analysis);
    let envs = environments(analysis, pos);
    let typed = arg.item();
    let counts = match snippet && fresh {
        true => listed_arguments(analysis, &envs, typed),
        false => Default::default(),
    };
    let mut unsure = false;
    for (env, items) in envs.iter().cloned() {
        if !snippet && open.contains(&env) {
            continue;
        }
        let mut it = item(env.clone(), CompletionItemKind::MODULE, None, 100);
        let (count, own) = uses(&env);
        let prior = ranks.prior(if own { tiers.document } else { tiers.package }, count, &env);
        it.sort_text = Some(format!("{prior}{env}"));
        it.data = Some(serde_json::json!({ "prior": prior }));
        if snippet && fresh {
            let body = if items { "\t\\item $0" } else { "\t$0" };
            let written = after[close as usize..].trim_start().starts_with(['{', '[']);
            let new_text = if written {
                let end = Pos::new(pos.line, pos.col + crate::engine::source::columns(after) as u32);
                let at = to_lsp(doc, end);
                it.additional_text_edits =
                    Some(vec![TextEdit { range: Range { start: at, end: at }, new_text: format!("\n\\end{{{env}}}") }]);
                format!("{env}}}")
            } else {
                let had = counts.get(env.as_str()).copied().flatten();
                unsure |= had.is_none() && env.starts_with(typed);
                if had.is_none() {
                    ask_when_taken(&mut it);
                }
                format!("{env}}}{}\n{body}\n\\end{{{env}}}", argument_fields(had.unwrap_or(0)))
            };
            snippet_edit(&mut it, before_word(doc, pos), new_text);
        }
        out.push(it);
    }
    let typed: String = {
        let line = doc.line(pos.line);
        let before = split_col(line, pos.col).0;
        before.rsplit('{').next().unwrap_or_default().to_string()
    };
    for mut it in unloaded_items(analysis, doc, path, &typed, true) {
        let env = it.label.clone();
        if out.iter().any(|o| o.label == env) {
            continue;
        }
        if snippet && fresh {
            let known = it.data.as_ref().and_then(|d| d["args"].as_str()).map(str::to_string);
            if known.is_none() {
                ask_when_taken(&mut it);
            }
            let args = known.unwrap_or_default();
            let args: String = (1..=args.matches('m').count()).map(|i| format!("{{${i}}}")).collect();
            let new_text = format!("{env}}}{args}\n\t$0\n\\end{{{env}}}");
            snippet_edit(&mut it, crate::engine::source::columns(&typed) as u32, new_text);
        }
        out.push(it);
    }
    (out, unsure)
}

fn takes_value(r: &Record) -> bool {
    let f = |k: &str| r.get(k).and_then(Json::as_str).unwrap_or_default();
    match f("kind") {
        _ if !f("default").is_empty() => false,
        "is if" | "is family" | "bool" | "bool_set" | "bool_set_inverse" => false,
        "style" | "code" | "code args" | "" => r.get("value").and_then(Json::as_str).is_none_or(|v| v.contains("#1")),
        _ => true,
    }
}

fn key_item(pictures: &KeyPictures, mut it: CompletionItem, owner: &str, key: &str, r: &Record) -> CompletionItem {
    let analysis = pictures.analysis();
    let path = r.get("key").and_then(Json::as_str);
    if let Some(path) = path {
        it = with_preview(it, pictures.of_key(path, None));
    }
    let named = path.filter(|p| p.starts_with('/')).unwrap_or(key);
    let data = it.data.get_or_insert_with(|| serde_json::json!({}));
    data["key"] = serde_json::json!(named);
    data["owner"] = serde_json::json!(owner);
    if takes_value(r) {
        it.insert_text = Some(format!("{}=$1", key.replace('$', "\\$")));
        it.insert_text_format = Some(InsertTextFormat::SNIPPET);
    }
    if let Some((at, comment)) = path.and_then(|p| own_key(analysis, p)) {
        let kind = r.get("kind").and_then(Json::as_str).filter(|k| !k.is_empty() && *k != "code").unwrap_or("key");
        it.detail = Some(format!("{kind} (defined in {at})"));
        it.sort_text = it.sort_text.take().map(|s| format!("!{s}"));
        if let Some(text) = comment {
            let below = match it.documentation.take() {
                Some(lsp_types::Documentation::MarkupContent(m)) => format!("\n\n{}", m.value),
                Some(lsp_types::Documentation::String(t)) => format!("\n\n{t}"),
                None => String::new(),
            };
            it.documentation = Some(lsp_types::Documentation::MarkupContent(lsp_types::MarkupContent {
                kind: lsp_types::MarkupKind::Markdown,
                value: format!("{}{below}", prose(&text)),
            }));
        }
    }
    it
}

fn own_key(analysis: &Analysis, path: &str) -> Option<(String, Option<String>)> {
    let syms = [format!("pgfk@{path}/.@cmd"), format!("pgfk@{path}")];
    let syms: Vec<_> = syms.iter().filter_map(|n| analysis.interner.lookup(n)).collect();
    let def =
        analysis.facts.defs.iter().rev().find(|d| syms.contains(&d.name) && analysis.project_file(d.span.file))?;
    let file = &analysis.files.get(usize::from(def.span.file))?.path;
    let name = Path::new(file).file_name().map_or(file.clone(), |n| n.to_string_lossy().into_owned());
    let text = crate::project::overlay::read_to_string(Path::new(file)).ok();
    let comment = text
        .and_then(|t| {
            crate::knowledge::doccomment::above(&t, def.span.line as usize, &analysis.settings.docs.comment_markers)
        })
        .map(|c| c.text);
    Some((format!("{name}:{}", def.span.line), comment))
}

fn with_preview(mut it: CompletionItem, preview: Option<crate::queries::preview::Preview>) -> CompletionItem {
    if let Some(p) = preview {
        it.documentation = Some(lsp_types::Documentation::MarkupContent(lsp_types::MarkupContent {
            kind: lsp_types::MarkupKind::Markdown,
            value: p.markdown(),
        }));
        it.data = Some(serde_json::json!({ "preview": p.svg }));
    }
    it
}

const DRAWN: [Stroke; 5] = [Stroke::Arrows, Stroke::Pattern, Stroke::Color, Stroke::Node, Stroke::NodeOf];

fn drawn_items(analysis: &Analysis, path: &str, kinds: &[Stroke]) -> Vec<CompletionItem> {
    let sets = crate::queries::preview::sets(analysis, path);
    let mut out = Vec::new();
    for &kind in kinds.iter().filter(|k| sets.contains(k)) {
        if matches!(kind, Stroke::Node | Stroke::NodeOf) {
            let of = if kind == Stroke::NodeOf { "of " } else { "" };
            let nodes = node_names(analysis, "").into_iter().map(|n| format!("{of}{n}"));
            out.extend(nodes.map(|n| item(n, CompletionItemKind::REFERENCE, Some("node".into()), 0)));
            continue;
        }
        if kind == Stroke::Color {
            out.extend(
                super::plugins::color_items(analysis)
                    .into_iter()
                    .map(|it| CompletionItem { sort_text: Some(format!("{:05}{}", 50_000, it.label)), ..it }),
            );
            continue;
        }
        let (names, what) = match kind {
            Stroke::Arrows => (crate::queries::preview::arrow_specs(analysis), "arrow tips"),
            _ => (crate::queries::preview::pattern_names(analysis), "pattern"),
        };
        out.extend(names.into_iter().map(|n| {
            let it = item(n.clone(), CompletionItemKind::ENUM_MEMBER, Some(what.into()), 50_000);
            with_preview(it, crate::queries::preview::drawn(analysis, kind, &n))
        }));
        if kind == Stroke::Arrows {
            let have: BTreeSet<String> = out.iter().map(|i| i.label.clone()).collect();
            for (tip, load) in crate::linter::shared::library_declared(analysis, "arrow") {
                let label = if tip.contains(char::is_whitespace) { format!("-{{{tip}}}") } else { format!("-{tip}") };
                if have.contains(&label) {
                    continue;
                }
                let mut it = item(label, CompletionItemKind::ENUM_MEMBER, Some(format!("arrow tip of {load}")), 60_000);
                it.data = Some(serde_json::json!({ "load": load }));
                out.push(it);
            }
        }
    }
    out
}

pub(super) fn node_hits(analysis: &Analysis, doc: &Text, pos: Pos) -> Vec<super::type_at::Hit> {
    let hit =
        |prefix: String| super::type_at::Hit { prefix, ..super::type_at::Hit::of(crate::analysis::roles::Ty::Name) };
    let Some(before) = doc.slice(Pos::new(pos.line.saturating_sub(super::type_at::LINES).max(1), 1), pos) else {
        return Vec::new();
    };
    let before: Vec<char> = before.chars().collect();
    let Some(open) = open_paren(&before) else { return Vec::new() };
    let commands = statement_commands(&before[..open]);
    let typed: String = before[open + 1..].iter().collect();
    if let Some((node, anchor)) = typed.split_once('.') {
        let shape = analysis.interner.lookup(&format!("pgf@sh@ns@{}", node.trim()));
        let shape = shape.and_then(|s| {
            let m = analysis.env.meaning(s);
            m.as_macro().map(|m| crate::engine::tex::detokenize(&m.replacement_text, &analysis.interner))
        });
        let anchor =
            |shape| super::type_at::Hit { typed: Some(anchor.to_string()), ..hit(format!("pgf@anchor@{shape}@")) };
        return shape.map(anchor).into_iter().collect();
    }
    let slots: Vec<(Vec<String>, &str)> = (analysis.facts.slots.keys())
        .filter_map(|span| {
            let prefix = analysis.facts.slot(*span)?;
            let at = doc.offset(Pos::new(span.line, span.col))?;
            let body = &doc.body()[..at];
            let from = body.char_indices().rev().nth(WINDOW).map_or(0, |(i, _)| i);
            let text: Vec<char> = body[from..].chars().collect();
            (text.last() == Some(&'(')).then(|| (statement_commands(&text[..text.len() - 1]), prefix))
        })
        .collect();
    for command in &commands {
        let kinds: BTreeSet<&str> = slots.iter().filter(|(c, _)| c.contains(command)).map(|(_, p)| *p).collect();
        if !kinds.is_empty() {
            return kinds.into_iter().map(|p| hit(p.to_string())).collect();
        }
    }
    Vec::new()
}

fn open_paren(before: &[char]) -> Option<usize> {
    let (mut parens, mut braces) = (0usize, 0usize);
    for i in (0..before.len()).rev() {
        match before[i] {
            '(' if braces == 0 && parens == 0 => return Some(i),
            '(' if braces == 0 => parens -= 1,
            ')' if braces == 0 => parens += 1,
            '}' => braces += 1,
            '{' => braces = braces.checked_sub(1)?,
            ',' | ';' | '\n' if braces == 0 => return None,
            _ => {}
        }
    }
    None
}

const WINDOW: usize = 2000;

fn statement_commands(before: &[char]) -> Vec<String> {
    let (mut words, mut depth) = (Vec::new(), 0usize);
    let escaped = |i: usize| before[..i].iter().rev().take_while(|c| **c == '\\').count() % 2 == 1;
    for i in (0..before.len()).rev() {
        match before[i] {
            '}' | ']' | ')' if !escaped(i) => depth += 1,
            '{' | '[' | '(' if !escaped(i) => match depth.checked_sub(1) {
                Some(d) => depth = d,
                None => break,
            },
            ';' if depth == 0 && !escaped(i) => break,
            '\\' if depth == 0 && !escaped(i) => {
                let name: String = before[i + 1..].iter().take_while(|c| c.is_ascii_alphabetic()).collect();
                if !name.is_empty() {
                    words.push(name);
                }
            }
            _ => {}
        }
    }
    words
}

fn made_at(analysis: &Analysis, full: &str, name: &str) -> Option<String> {
    let sym = analysis.interner.lookup(full)?;
    let def = analysis.facts.defs.iter().rev().find(|d| d.name == sym && analysis.project_file(d.span.file))?;
    let path = &analysis.files.get(usize::from(def.span.file))?.path;
    let text = crate::project::overlay::read_to_string(Path::new(path)).ok()?;
    let line = text.lines().nth((def.span.line as usize).checked_sub(1)?)?.trim();
    let content = (line.split_once(&format!("({name})")))
        .and_then(|(_, a)| a.find('{').map(|i| &a[i..]))
        .and_then(|a| super::tabular::group_end(a, 0).map(|e| format!("{{{}}}", a[1..e - 1].trim())));
    let what: String = content.unwrap_or_else(|| line.to_string()).chars().take(40).collect();
    Some(format!("{what} · line {}", def.span.line))
}

/// The registers an argument of type `want` may name, lengths first.
fn register_items(analysis: &Analysis, want: crate::analysis::roles::Ty) -> Vec<CompletionItem> {
    use crate::analysis::roles::Ty;
    let lengths = [Ty::Reg(crate::engine::tex::RegKind::Dimen), Ty::Reg(crate::engine::tex::RegKind::Skip)];
    (0..analysis.interner.len() as u32)
        .map(crate::engine::tex::Sym)
        .filter_map(|s| {
            let ty = Ty::of_meaning(&analysis.env.meaning(s))?;
            let fits = matches!(ty, Ty::Reg(_)) && (want == Ty::Register || ty.leq(want));
            let name = analysis.interner.name(s);
            let typable = !name.is_empty() && name.chars().all(char::is_alphabetic);
            (fits && typable && !analysis.settings.conventions.is_internal(name)).then(|| {
                let rank = usize::from(!lengths.contains(&ty));
                item(format!("\\{name}"), CompletionItemKind::VARIABLE, None, rank)
            })
        })
        .collect()
}

fn defined_with(analysis: &Analysis, prefix: &str, typed: &str) -> BTreeSet<String> {
    (0..analysis.interner.len() as u32)
        .map(crate::engine::tex::Sym)
        .filter(|s| analysis.env.is_defined(*s))
        .filter_map(|s| analysis.interner.name(s).strip_prefix(prefix).map(str::to_string))
        .filter(|n| !n.is_empty() && n.starts_with(typed) && !analysis.settings.conventions.is_internal(n))
        .collect()
}

fn node_names<'a>(analysis: &'a Analysis, typed: &str) -> BTreeSet<&'a str> {
    (analysis.facts.defs.iter())
        .filter(|d| analysis.project_file(d.span.file))
        .filter_map(|d| analysis.interner.name(d.name).strip_prefix("pgf@sh@ns@"))
        .filter(|n| n.starts_with(typed) && !n.is_empty() && !analysis.settings.conventions.is_internal(n))
        .collect()
}

fn keys_below(analysis: &Analysis, dir: &str, depth: usize) -> Vec<(String, Record)> {
    let named = (query::stored_keys(analysis, Some(dir)).into_iter())
        .map(|r| (r.get("key").and_then(Json::as_str).unwrap_or_default()[dir.len()..].to_string(), r));
    let mut out: Vec<_> = named
        .filter(|(n, _)| {
            n.split('/').count() <= depth
                && n.split('/').all(|p| !(p.is_empty() || p.starts_with('.') || p == "unknown"))
        })
        .collect();
    out.sort_by_key(|(n, _)| n.matches('/').count());
    out
}

/// What may follow `key=` in the key list of `owner`, whose keys lie in `dirs`. Never its keys again.
fn value_items(analysis: &Analysis, owner: &str, dirs: &[String], key: &str) -> Vec<CompletionItem> {
    let value = |v: String, of: &str| item(v, CompletionItemKind::ENUM_MEMBER, Some(of.into()), 0);
    let paths = match key.starts_with('/') {
        true => vec![key.to_string()],
        false => dirs.iter().map(|d| format!("{}/{key}", d.trim_end_matches('/'))).collect(),
    };
    let mut out = Vec::new();
    for path in &paths {
        let is = |r: &Record, field: &str, what: &str| r.get(field).and_then(Json::as_str) == Some(what);
        let switch = |r: &Record| is(r, "key", path) && is(r, "kind", "is if");
        if query::stored_keys(analysis, Some(path)).iter().any(switch) {
            out.extend(["true", "false"].map(|v| item(v.into(), CompletionItemKind::ENUM_MEMBER, None, 0)));
        }
        out.extend(keys_below(analysis, &format!("{path}/"), 1).into_iter().map(|(n, _)| value(n, path)));
        out.extend(drawn_items(analysis, path, &DRAWN));
    }
    let values = query::key_values(analysis, owner, key);
    let of = format!("{key}{}", if values.complete { "" } else { OTHERS });
    out.extend(values.accepted.into_iter().map(|v| value(v, &of)));
    out
}

pub(super) fn key_items(analysis: &Analysis, doc: &Text, arg: &Arg, pos: Pos) -> Vec<CompletionItem> {
    let mut items = Vec::new();
    let mut depth = 0u32;
    let mut from = 0;
    for (i, c) in arg.inside.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                items.push(&arg.inside[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    let typed = arg.inside[from..].trim_start();
    let stored = |dir: &str| query::stored_keys(analysis, Some(dir));
    let field = |r: &Record, f: &str| r.get(f).and_then(Json::as_str).unwrap_or_default().to_string();
    let switched = items.iter().rev().find_map(|item| {
        let key = item.split('=').next()?.trim();
        if let Some(dir) = key.strip_suffix("/.cd") {
            return Some(dir.to_string());
        }
        let family = stored(key).into_iter().any(|r| field(&r, "key") == key && field(&r, "kind") == "is family");
        family.then(|| key.to_string())
    });
    let mut dirs: Vec<String> = match &switched {
        Some(dir) => vec![dir.clone()],
        None => query::options(analysis, arg.cmd).iter().map(|r| field(r, "family")).collect(),
    };
    dirs.dedup();
    let below = |dir: &str, depth: usize| keys_below(analysis, dir, depth);
    let owner = key_list_owner(arg).unwrap_or_default();
    let pictures = KeyPictures::new(analysis);
    let entry = |key: &str, r: &Record, rank: usize| {
        let it = item(key.to_string(), CompletionItemKind::PROPERTY, Some(key_detail(r)), rank);
        key_item(&pictures, it, &owner, key, r)
    };
    if let Some((key, _)) = typed.split_once('=') {
        return value_items(analysis, &owner, &dirs, key.trim());
    }
    if typed.starts_with('/') {
        let dir = &typed[..typed.rfind('/').map_or(0, |i| i + 1)];
        let start = to_lsp(doc, Pos::new(pos.line, pos.col - crate::engine::source::columns(typed) as u32));
        let range = Range { start, end: to_lsp(doc, pos) };
        return below(dir, analysis.settings.conventions.completion.key_depth)
            .into_iter()
            .map(|(name, r)| {
                let key = format!("{dir}{name}");
                let mut it = entry(&key, &r, name.matches('/').count());
                let new_text = it.insert_text.take().unwrap_or(key);
                it.text_edit = Some(lsp_types::CompletionTextEdit::Edit(TextEdit { range, new_text }));
                it
            })
            .collect();
    }
    if typed.contains('-') {
        let unknown = |d: &String| format!("{}/.unknown", d.trim_end_matches('/'));
        let tips: Vec<_> = dirs.iter().flat_map(|d| drawn_items(analysis, &unknown(d), &[Stroke::Arrows])).collect();
        if !tips.is_empty() {
            return tips;
        }
    }
    if typed.is_empty() && switched.is_none() && dirs.iter().all(String::is_empty) {
        let mut used: Vec<String> = (items.iter())
            .filter_map(|i| i.split('=').next().map(str::trim).filter(|k| k.starts_with('/')))
            .filter_map(|k| Some(k[..k.rfind('/')? + 1].to_string()))
            .collect();
        used.dedup();
        let absolute = |dir: &str, depth| -> Vec<CompletionItem> {
            (below(dir, depth).into_iter())
                .map(|(name, r)| entry(&format!("{dir}{name}"), &r, name.matches('/').count()))
                .collect()
        };
        if !used.is_empty() {
            let depth = analysis.settings.conventions.completion.key_depth;
            return used.iter().flat_map(|d| absolute(d, depth)).collect();
        }
    }
    if switched.is_none() {
        let mut keys = option_items(&pictures, arg.cmd);
        if keys.iter().all(|k| k.detail.as_deref().is_some_and(|d| d.contains("positional"))) {
            return Vec::new();
        }
        let deeper = dirs.iter().filter(|d| d.starts_with('/')).flat_map(|d| {
            below(&format!("{}/", d.trim_end_matches('/')), analysis.settings.conventions.completion.key_depth)
                .into_iter()
                .filter(|(n, _)| n.contains('/'))
        });
        keys.extend(deeper.map(|(name, r)| entry(&name, &r, 99_999)));
        return keys;
    }
    dirs.iter()
        .flat_map(|d| {
            below(&format!("{}/", d.trim_end_matches('/')), analysis.settings.conventions.completion.key_depth)
        })
        .map(|(name, r)| entry(&name, &r, name.matches('/').count()))
        .collect()
}

fn optional_default(analysis: &Analysis, name: &str, nth: usize) -> Option<String> {
    let sym = analysis.interner.lookup(crate::engine::tex::bare_name(name))?;
    analysis.env.meaning(sym).as_macro()?;
    let spec = query::signature(analysis, sym)?;
    let optional = spec.items.iter().filter_map(|a| match a {
        crate::engine::tex::ArgType::Optional(o) => Some(o),
        crate::engine::tex::ArgType::Delimited { open: '[', optional, .. } => Some(optional),
        _ => None,
    });
    optional.into_iter().nth(nth)?.left_out.text().map(str::to_string)
}

fn option_items(pictures: &KeyPictures, name: &str) -> Vec<CompletionItem> {
    let analysis = pictures.analysis();
    let mut options = query::options(analysis, name);
    let sign = |k: &str| !k.rsplit('/').next().unwrap_or(k).starts_with(char::is_alphabetic);
    options.sort_by_key(|r| r.get("key").and_then(Json::as_str).is_some_and(sign));
    let families: BTreeSet<&str> = options.iter().filter_map(|r| r.get("family")?.as_str()).collect();
    let tips: Vec<CompletionItem> = families
        .iter()
        .filter(|f| f.starts_with('/'))
        .flat_map(|f| {
            drawn_items(analysis, &format!("{}/.unknown", f.trim_end_matches('/')), &[Stroke::Arrows, Stroke::Color])
        })
        .collect();
    // a key of two families is offered once
    let mut offered = BTreeSet::new();
    options
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            let family = r.get("family").and_then(Json::as_str).unwrap_or_default();
            let key = r.get("key")?.as_str()?;
            let key = key.strip_prefix(family).map_or(key, |k| k.trim_start_matches('/'));
            if !offered.insert(key) {
                return None;
            }
            let rank = r.get("rank").and_then(Json::as_u64).unwrap_or(0) as usize * 10_000 + i.min(9_999);
            Some(key_item(
                pictures,
                item(key.to_string(), CompletionItemKind::PROPERTY, Some(key_detail(r)), rank),
                name,
                key,
                r,
            ))
        })
        .chain(tips)
        .collect()
}

type Exts = (Vec<String>, Option<&'static str>);

fn file_exts(analysis: &Analysis, ty: crate::analysis::roles::Ty) -> Option<Exts> {
    use crate::analysis::roles::{FileKind, Ty};
    let Ty::File(kind) = ty else { return None };
    match kind {
        FileKind::Graphic => {
            let occ =
                analysis.facts.occurrences.iter().filter(|o| o.kind == crate::engine::builtins::OccKind::Graphics);
            let tried = crate::linter::shared::macro_text(analysis, "Gin@extensions").unwrap_or_default();
            let tried = tried.split(',').filter_map(|e| Some(e.trim().strip_prefix('.')?.to_string()));
            let exts: BTreeSet<String> =
                occ.filter_map(|o| Some(o.key.rsplit_once('.')?.1.to_string())).chain(tried).collect();
            Some((exts.into_iter().collect(), None))
        }
        // `\input` adds `.tex` only to a name without an extension (tex.web § 537), so any file is offered
        FileKind::Tex => Some((vec![TEX.into(), String::new()], None)),
        k => Some((vec![k.ext()?.to_string()], k.tree())),
    }
}

fn option_files(analysis: &Analysis, package: &str, key: &str) -> Option<Exts> {
    let loads = &analysis.facts.loads;
    let at = loads.iter().position(|l| l.name == package && l.kind == crate::engine::builtins::LoadKind::Package)?;
    let value = loads[at].options.iter().find_map(|o| o.split_once('=').filter(|(k, _)| k.trim() == key))?.1.trim();
    let nested = loads[at + 1..].iter().take_while(|l| l.depth > loads[at].depth);
    let exts: BTreeSet<String> = nested
        .filter_map(|l| l.name.rsplit_once('.').filter(|(stem, _)| *stem == value).map(|(_, ext)| ext.to_string()))
        .collect();
    let tree = exts.first().and_then(|e| crate::analysis::roles::FileKind::of_ext(e)).and_then(|k| k.tree());
    (!exts.is_empty()).then(|| (exts.into_iter().collect(), tree))
}

struct Installed {
    name: String,
    path: PathBuf,
    about: Option<String>,
    entry: super::search::Entry,
    head: OnceLock<(Option<String>, Vec<crate::project::config::Engine>)>,
}

/// Built once per index, so a keystroke only scores.
fn installed(roots: &[PathBuf], ext: &str) -> std::sync::Arc<Vec<Installed>> {
    type Built = (Vec<PathBuf>, String, u64, std::sync::Arc<Vec<Installed>>);
    static BUILT: std::sync::Mutex<Vec<Built>> = std::sync::Mutex::new(Vec::new());
    let id = crate::caches::distribution::index_id(roots);
    let mut built = lock(&BUILT);
    if let Some((.., files)) = built.iter().find(|(r, e, i, _)| r == roots && e == ext && *i == id) {
        return files.clone();
    }
    let catalogues: Vec<_> = roots.iter().map(|r| crate::plugins::docs::catalogue_of(r)).collect();
    let files: Vec<Installed> = crate::caches::distribution::files_with(roots, ext)
        .into_iter()
        .filter_map(|(n, path)| {
            let name = n.strip_suffix(ext)?.to_string();
            let at = roots.iter().position(|r| path.starts_with(r));
            let about = at.and_then(|at| Some(catalogues[at].as_ref()?.line(&path)?.to_string()));
            let entry = super::search::Entry::new(&name, about.as_deref().unwrap_or_default());
            Some(Installed { name, path, about, entry, head: OnceLock::new() })
        })
        .collect();
    let files = std::sync::Arc::new(files);
    built.retain(|(r, e, ..)| !(r == roots && e == ext));
    built.push((roots.to_vec(), ext.to_string(), id, files.clone()));
    files
}

type FileHit = ((super::search::Tier, u32), usize, String, Option<(std::sync::Arc<Vec<Installed>>, usize)>);

fn files(analysis: &Analysis, kinds: impl Iterator<Item = Exts>, typed: &str) -> Vec<CompletionItem> {
    let roots = &analysis.distribution.roots;
    let shown = analysis.settings.conventions.completion.shown;
    let query = super::search::Query::new(typed);
    let mut out = Vec::new();
    for (exts, tree) in kinds {
        let exts: Vec<&str> = exts.iter().map(String::as_str).collect();
        let mut found: Vec<FileHit> = project_files(analysis, &exts)
            .into_iter()
            .filter_map(|n| Some((super::search::Entry::new(&n, "").score(&query)?, 0, n, None)))
            .collect();
        for (ext, dir) in exts.iter().filter_map(|e| Some((e, tree?))) {
            let ext = format!(".{ext}");
            match dir {
                "tex" => {
                    let files = installed(roots, &ext);
                    let scored: Vec<_> = (files.iter().enumerate())
                        .filter_map(|(k, f)| {
                            Some((f.entry.score(&query)?, 1, f.name.clone(), Some((files.clone(), k))))
                        })
                        .collect();
                    found.extend(scored);
                }
                _ => found.extend(
                    crate::caches::distribution::names_with(roots, dir, &ext)
                        .into_iter()
                        .filter_map(|n| Some((super::search::Entry::new(&n, "").score(&query)?, 1, n, None))),
                ),
            }
        }
        found.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
        let mut seen = BTreeSet::new();
        found.retain(|f| seen.insert(f.2.clone()));
        // TeX reads any file, but the document would read itself without end, and a binary file is none to read
        let main = Path::new(analysis.file_name(analysis.main_file));
        let folder = crate::project::paths::dir_of(main);
        let readable = |f: &FileHit| {
            f.3.is_some()
                || f.1 != 0
                || !exts.contains(&"")
                || (main.strip_prefix(&folder).map_or(main, |m| m).with_extension("") != Path::new(&f.2)
                    && !binary(&folder.join(&f.2)))
        };
        let found: Vec<FileHit> = found.into_iter().filter(readable).take(shown).collect();
        let listed: Vec<String> = exts.iter().filter(|e| !e.is_empty()).map(|e| format!(".{e}")).collect();
        let detail = |n: &str| match n.rsplit_once('.').filter(|(_, e)| !e.contains('/')) {
            Some((stem, ext)) => loader(analysis, ext, stem),
            None => Some(listed.join(", ")),
        };
        // Identifying each file is only for a list one can read.
        let identify = found.len() <= analysis.settings.conventions.completion.identified;
        out.extend(found.into_iter().map(|((tier, cost), rank, n, file)| {
            let mut detail = detail(&n);
            let mut it = item(n.clone(), CompletionItemKind::FILE, None, rank);
            let mut last = false;
            if let Some((files, k)) = file {
                let f = &files[k];
                let tree = roots.iter().find(|r| f.path.starts_with(r)).filter(|r| local(analysis, r));
                let tree = tree.and_then(|r| r.file_name()).map(|t| format!("local: {}", t.to_string_lossy()));
                let (version, needs) = match identify {
                    true => f.head.get_or_init(|| {
                        let head = head(&f.path).unwrap_or_default();
                        (provided(&head), crate::queries::compat::engines_needed(&head))
                    }),
                    false => &(None, Vec::new()),
                };
                let other = (!needs.is_empty() && !needs.contains(&analysis.plugins.engine)).then(|| {
                    last = true;
                    let names: Vec<&str> = needs.iter().map(|e| e.def().title).collect();
                    format!("needs {}", names.join(" or "))
                });
                let parts: Vec<String> = [detail.take(), version.clone(), tree, other].into_iter().flatten().collect();
                detail = Some(parts.join(" · "));
                if f.path.is_load_file() {
                    let about = f.about.clone().or_else(|| {
                        identify.then(|| crate::plugins::docs::about(&analysis.settings.docs, &f.path)).flatten()
                    });
                    it.label_details = about
                        .as_ref()
                        .map(|a| lsp_types::CompletionItemLabelDetails { detail: None, description: Some(a.clone()) });
                    let version = version.as_ref().map(|v| code(v));
                    let value = [
                        about.as_deref().map(prose),
                        version,
                        Some(link("documentation", &crate::queries::query::ctan(analysis, &n, f.path.to_str()))),
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join("\n\n");
                    it.documentation = Some(lsp_types::Documentation::MarkupContent(MarkupContent {
                        kind: MarkupKind::Markdown,
                        value,
                    }));
                }
            }
            it.detail = detail;
            let about = it.label_details.as_ref().and_then(|l| l.description.as_deref()).unwrap_or_default();
            it.filter_text = Some(format!("{typed} {n} {about}"));
            it.sort_text = Some(format!("{}{rank}{}{cost:06}{n}", tier as u8, u8::from(last)));
            it
        }));
    }
    out.sort_by(|a, b| a.sort_text.cmp(&b.sort_text));
    let mut seen = BTreeSet::new();
    out.retain(|i| seen.insert(i.label.clone()));
    out
}

fn library_items(
    analysis: &Analysis,
    prefix: &str,
    suffix: &str,
    ext: Option<&str>,
    typed: &str,
) -> Vec<CompletionItem> {
    let ext = ext.unwrap_or_default();
    let all = crate::caches::distribution::files_with(&analysis.distribution.roots, "");
    let names = all.iter().filter_map(|(name, _)| name.strip_prefix(prefix)?.strip_suffix(ext)?.strip_suffix(suffix));
    let names: BTreeSet<&str> = names.filter(|m| !m.is_empty() && m.starts_with(typed)).collect();
    let loads = |m: &str| item(m.to_string(), CompletionItemKind::MODULE, Some(format!("{prefix}{m}{suffix}{ext}")), 0);
    names.into_iter().map(loads).collect()
}

fn local(analysis: &Analysis, root: &std::path::Path) -> bool {
    root.file_name().is_none_or(|n| n != "texmf-dist") && analysis.distribution.bundle.as_deref() != Some(root)
}

fn provided(head: &str) -> Option<String> {
    let (at, expl) =
        ["\\ProvidesExpl", "\\Provides"].iter().find_map(|m| Some((head.find(m)?, m.ends_with("Expl"))))?;
    let rest = &head[at..];
    let after_name = rest.find('}')? + 1;
    let rest = &rest[after_name..];
    let text = if expl {
        let groups: Vec<&str> = rest.split('}').take(2).filter_map(|g| Some(g.split_once('{')?.1.trim())).collect();
        groups.join(" ")
    } else {
        let rest = rest.trim_start().strip_prefix('[')?;
        rest[..rest.find(']')?].split_whitespace().take(2).collect::<Vec<_>>().join(" ")
    };
    (!text.is_empty()).then_some(text)
}

fn head(path: &std::path::Path) -> Option<String> {
    Some(String::from_utf8_lossy(&crate::util::head(path, 16 * 1024).ok()?).into_owned())
}

fn loader(analysis: &Analysis, ext: &str, stem: &str) -> Option<String> {
    let kind = crate::analysis::roles::FileKind::of_ext(ext)?;
    let load = match kind {
        crate::analysis::roles::FileKind::Sty => crate::engine::builtins::LoadKind::Package,
        crate::analysis::roles::FileKind::Cls => crate::engine::builtins::LoadKind::Class,
        _ => return Some(kind.label().to_string()),
    };
    let by = analysis.facts.loads.iter().filter(|l| l.kind == load && l.depth == 0).find_map(|l| l.by);
    Some(match by {
        Some(cs) => format!("{}: \\{}{{{stem}}} loads it", kind.label(), analysis.interner.name(cs)),
        None => kind.label().to_string(),
    })
}

fn binary(path: &Path) -> bool {
    crate::util::head(path, 1024).is_ok_and(|head| crate::util::is_binary(&head))
}

fn project_files(analysis: &Analysis, exts: &[&str]) -> Vec<String> {
    let root = &crate::project::paths::dir_of(Path::new(analysis.file_name(analysis.main_file)));
    let mut out = Vec::new();
    // bound the walk of a huge tree: entries read per directory, directories waiting
    const DIR_ENTRIES: usize = 2_000;
    const DIR_STACK: usize = 64;
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten().take(DIR_ENTRIES) {
            let path = entry.path();
            let hidden = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.'));
            if hidden || path.starts_with(root.join("target")) {
                continue;
            }
            if path.is_dir() {
                if stack.len() < DIR_STACK {
                    stack.push(path);
                }
            } else {
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
                let listed = exts.contains(&ext);
                let shown = if listed { path.with_extension("") } else { path.clone() };
                if (listed || exts.contains(&""))
                    && let Ok(rel) = shown.strip_prefix(root)
                {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    out.sort();
    out
}

fn open_environments(analysis: &Analysis, at: (u32, u32)) -> Vec<String> {
    use crate::engine::builtins::OccKind;
    let mut stack: Vec<String> = Vec::new();
    let mut seen: Vec<_> = analysis
        .facts
        .occurrences
        .iter()
        .filter(|o| o.span.file == analysis.main_file && (o.span.line, o.span.col) < at)
        .filter(|o| matches!(o.kind, OccKind::BeginEnvironment | OccKind::EndEnvironment))
        .collect();
    seen.sort_by_key(|o| (o.span.line, o.span.col));
    seen.dedup_by_key(|o| (o.span.line, o.span.col, o.kind));
    for o in seen {
        if o.kind == OccKind::BeginEnvironment {
            stack.push(o.key.clone());
        } else if let Some(i) = stack.iter().rposition(|e| *e == o.key) {
            stack.truncate(i);
        }
    }
    stack
}

/// LSP linked editing. Pairs by nesting, so the link holds while a name is retyped, and reads the current text, as a run
/// would lag behind the typing. What the last run read verbatim is left out.
pub fn linked_environment(
    text: &str,
    position: Position,
    verbatim: &VerbatimNames,
) -> Option<lsp_types::LinkedEditingRanges> {
    static ENV: OnceLock<Regex> = OnceLock::new();
    let env = ENV.get_or_init(|| Regex::new(r"\\(begin|end)\s*\{([^{}%]*)\}").unwrap());
    let mut open: Vec<Range> = Vec::new();
    let mut inside = None;
    for (line, body) in text.lines().enumerate() {
        let shown = verbatim.blank(body, &mut inside);
        let code = uncommented(&shown);
        for c in env.captures_iter(code) {
            let name = c.get(2)?;
            let at = |b: usize| Position { line: line as u32, character: code[..b].encode_utf16().count() as u32 };
            let range = Range { start: at(name.start()), end: at(name.end()) };
            if &c[1] == "begin" {
                open.push(range);
            } else if let Some(begin) = open.pop()
                && [begin, range].iter().any(|r| r.start <= position && position <= r.end)
            {
                return Some(lsp_types::LinkedEditingRanges { ranges: vec![begin, range], word_pattern: None });
            }
        }
    }
    None
}

/// The environments and commands the last run read verbatim.
#[derive(Default)]
pub struct VerbatimNames {
    pub envs: BTreeSet<String>,
    pub commands: BTreeSet<String>,
}

impl VerbatimNames {
    /// `line` with blanks, as many UTF-16 units, for what is read verbatim. `inside` is the environment still open.
    fn blank(&self, line: &str, inside: &mut Option<String>) -> String {
        let mut out = String::with_capacity(line.len());
        let hide = |out: &mut String, s: &str| out.extend(std::iter::repeat_n(' ', s.encode_utf16().count()));
        let mut rest = line;
        loop {
            if let Some(name) = inside {
                let Some(at) = rest.find(&format!("\\end{{{name}}}")) else {
                    hide(&mut out, rest);
                    return out;
                };
                hide(&mut out, &rest[..at]);
                rest = &rest[at..];
                *inside = None;
            }
            let Some(at) = rest.find(['\\', '%']) else { break };
            if rest[at..].starts_with('%') {
                break;
            }
            let after = &rest[at + 1..];
            let letters = after.find(|c: char| !c.is_ascii_alphabetic() && c != '@').unwrap_or(after.len());
            let length = if letters == 0 { after.chars().next().map_or(0, char::len_utf8) } else { letters };
            let (call, mut tail) = rest.split_at(at + 1 + length);
            let name = &call[at + 1..];
            out.push_str(call);
            if name == "begin" {
                let env = tail.strip_prefix('{').and_then(|t| t.split_once('}')).map(|(env, _)| env);
                if let Some(env) = env.filter(|e| self.envs.contains(*e)) {
                    out.push_str(&tail[..env.len() + 2]);
                    tail = &tail[env.len() + 2..];
                    *inside = Some(env.to_string());
                }
            } else if self.commands.contains(name) {
                let mut start = tail.len() - tail.trim_start_matches(['*', ' ']).len();
                if tail[start..].starts_with('[') {
                    start += tail[start..].find(']').map_or(0, |i| i + 1);
                }
                if let Some(open) = tail[start..].chars().next() {
                    let close = if open == '{' { '}' } else { open };
                    let from = start + open.len_utf8();
                    let end = tail[from..].find(close).map_or(tail.len(), |i| from + i);
                    out.push_str(&tail[..from]);
                    hide(&mut out, &tail[from..end]);
                    tail = &tail[end..];
                    if let Some(c) = tail.chars().next() {
                        out.push(c);
                        tail = &tail[c.len_utf8()..];
                    }
                }
            }
            rest = tail;
        }
        out.push_str(rest);
        out
    }
}

pub(super) use crate::engine::tex::uncommented;

pub(super) fn environments(analysis: &Analysis, pos: Pos) -> Vec<(String, bool)> {
    let later = |sym| {
        let (defs, places) = (&analysis.facts.defs, analysis.defs_of(sym));
        let seen = |&i: &usize| analysis.visible_in(defs[i].span, analysis.main_file, pos.line, pos.col);
        !places.is_empty() && !places.iter().any(seen)
    };
    let list = analysis.interner.lookup("list");
    let mut out = Vec::new();
    for i in 0..analysis.interner.len() as u32 {
        let end = crate::engine::tex::Sym(i);
        let Some(base) = analysis.interner.name(end).strip_prefix("end") else { continue };
        if base.is_empty() || base.contains(['@', ':', '\\']) || base.chars().any(char::is_control) {
            continue;
        }
        let Some(begin) = analysis.interner.lookup(base) else { continue };
        let user = |s| analysis.env.is_defined(s) && analysis.env.meaning(s).prim().is_none();
        // tabularx reads its body up to `\end{tabularx}` and lets `\endtabularx` be `\relax`
        let idle = |s| {
            analysis.env.meaning(s).prim() == Some(crate::engine::builtins::Primitive::Relax)
                && !analysis.defs_of(s).is_empty()
        };
        if !user(begin) || !(user(end) || idle(end)) || later(begin) {
            continue;
        }
        let listed = list.is_some_and(|l| body_reach(analysis, base, REACH, true).contains(&l));
        let (runs, defines) = own_items(analysis, base);
        let items = listed && !runs || defines;
        out.push((base.to_string(), items));
    }
    out.sort();
    out
}

fn own_items(analysis: &Analysis, name: &str) -> (bool, bool) {
    use crate::engine::builtins::Primitive::{Def, Let};
    let [item, list] = ["item", "list"].map(|n| analysis.interner.lookup(n));
    let mut queue: std::collections::VecDeque<_> = analysis.interner.lookup(name).into_iter().collect();
    let mut seen = BTreeSet::new();
    let (mut runs, mut defines) = (false, false);
    while let Some(sym) = queue.pop_front() {
        let Some(mac) = analysis.env.meaning(sym).as_macro().cloned() else { continue };
        let mut assigns = false;
        for cs in mac.replacement_text.iter().filter_map(|t| t.cs()) {
            if Some(cs) == item {
                (runs, defines) = (runs || !assigns, defines || assigns);
            } else if !assigns && Some(cs) != list && seen.len() < 40 && seen.insert(cs) {
                queue.push_back(cs);
            }
            assigns = matches!(analysis.env.meaning(cs).prim(), Some(Def { .. } | Let { .. }));
        }
    }
    (runs, defines)
}

pub(super) const REACH: usize = 400;

/// Breadth-first through the final meanings. A name a body assigns is not reached, an alias called later is.
pub(super) fn body_reach(
    analysis: &Analysis,
    name: &str,
    limit: usize,
    copies: bool,
) -> BTreeSet<crate::engine::tex::Sym> {
    let mut seen = BTreeSet::new();
    let mut queue: std::collections::VecDeque<_> = analysis.interner.lookup(name).into_iter().collect();
    let csname = analysis.interner.lookup("csname");
    let mut expanded = 0;
    while let Some(sym) = queue.pop_front() {
        let Some(mac) = analysis.env.meaning(sym).as_macro().cloned() else { continue };
        expanded += 1;
        if expanded > limit {
            break;
        }
        let toks = &mac.replacement_text;
        let built = |i: usize| {
            let name: String = (toks[i + 1..].iter())
                .map_while(|t| match t.tok {
                    crate::engine::tex::Tok::Chr(c, _) => Some(c),
                    _ => None,
                })
                .collect();
            (!name.is_empty()).then(|| analysis.interner.lookup(&name)).flatten()
        };
        let mut assigned = vec![false; toks.len()];
        for (i, t) in toks.iter().enumerate() {
            use crate::engine::builtins::Primitive::{Def, Let, RegisterDef};
            let names = match t.cs().and_then(|c| analysis.env.meaning(c).prim()) {
                Some(Let { future: false, .. }) if !copies => 2,
                Some(Def { .. } | Let { .. } | RegisterDef(_)) => 1,
                _ => continue,
            };
            let mut k = i + 1;
            for n in 0..names {
                while n > 0 && k < toks.len() && matches!(toks[k].tok, crate::engine::tex::Tok::Chr('=' | ' ', _)) {
                    k += 1;
                }
                if k < toks.len() && toks[k].cs().is_some() {
                    assigned[k] = true;
                }
                k += 1;
            }
        }
        for (i, cs) in toks.iter().enumerate().filter_map(|(i, t)| Some((i, t.cs()?))).filter(|&(i, _)| !assigned[i]) {
            let named = (Some(cs) == csname).then(|| built(i)).flatten();
            for cs in std::iter::once(cs).chain(named) {
                if seen.insert(cs) {
                    queue.push_back(cs);
                }
            }
        }
    }
    seen
}

pub(super) fn material(analysis: &Analysis, name: &str) -> Option<usize> {
    const BUILDERS: [&[&str]; 4] = [&["@mkpream"], &["list"], &["@trivlist"], &["@float", "@dblfloat"]];
    let reach = body_reach(analysis, name, REACH, true);
    BUILDERS
        .iter()
        .position(|names| names.iter().any(|n| analysis.interner.lookup(n).is_some_and(|s| reach.contains(&s))))
}

/// Whether `name` is a float environment: its optional argument is a placement.
pub(super) fn floats(analysis: &Analysis, name: &str) -> bool {
    material(analysis, name) == Some(super::dialogs::FLOAT)
        && (analysis.interner.lookup(name)).is_some_and(|s| crate::analysis::probe::places_float(analysis, s))
}

pub fn warm(analysis: &Analysis, caret: Option<(&str, u32)>) {
    let mut laps = crate::util::progress::Laps::new(analysis.settings.verbose >= 2, "warm");
    crate::analysis::roles::roles(analysis, "documentclass");
    laps.lap("roles");
    crate::util::progress::pause();
    query::scope_named(analysis, None, false, |_| false);
    laps.lap("scope");
    crate::util::progress::pause();
    crate::linter::shared::exports_ready(analysis);
    let (path, line) = caret.unwrap_or_default();
    let file = super::type_at::file_of(analysis, path);
    let line = if file.is_some() { line } else { u32::MAX };
    command_items(analysis, file.unwrap_or(analysis.main_file), Pos::new(line, 1), "", false);
    laps.lap("offers");
}

/// 0 while unknown. What the answer had no time for is left to the idle server.
pub(super) fn environment_arguments(analysis: &Analysis, env: &str) -> u8 {
    use crate::analysis::probe;
    let read = |sym| probe::in_time(analysis, sym, || Some(probe::begun(analysis, sym))).flatten();
    mandatory_before_body(analysis, env, read).unwrap_or(0)
}

fn mandatory_before_body(
    analysis: &Analysis,
    env: &str,
    read: impl FnOnce(Sym) -> Option<Option<Probed>>,
) -> Option<u8> {
    if let Some(&set) = analysis.settings.conventions.completion.environment_arguments.get(env) {
        return Some(set);
    }
    let Some(sym) = analysis.interner.lookup(env) else { return Some(0) };
    let Some(read) = read(sym)?.filter(|p| p.complete) else { return Some(0) };
    let before_body = read.spec.items.iter().take_while(|item| !matches!(item, ArgType::Until(_)));
    Some(before_body.filter(|item| matches!(item, ArgType::Mandatory)).count() as u8)
}

fn argument_fields(count: u8) -> String {
    (1..=count).map(|i| format!("{{${i}}}")).collect()
}

fn ask_when_taken(it: &mut CompletionItem) {
    it.data.get_or_insert_with(|| serde_json::json!({}))["known"] = serde_json::json!(false);
}

pub fn environment_insertion(analysis: &Analysis, env: &str, package: Option<&str>) -> Option<String> {
    let defined = analysis
        .interner
        .lookup(env)
        .is_some_and(|sym| !matches!(analysis.env.meaning(sym), crate::engine::tex::Meaning::Undefined));
    let count = match package.filter(|_| !defined) {
        Some(package) => environment_arguments(&crate::linter::shared::loading(analysis, package)?, env),
        None => environment_arguments(analysis, env),
    };
    Some(argument_fields(count))
}

/// None where unknown. Each count costs a run of the engine, so only the likely ones are asked while the list is long.
fn listed_arguments<'a>(
    analysis: &Analysis,
    envs: &'a [(String, bool)],
    typed: &str,
) -> crate::fixed::HashMap<&'a str, Option<u8>> {
    let likely: crate::fixed::HashSet<Sym> = query::likely_environments(analysis).into_iter().collect();
    let likely = |env: &str| analysis.interner.lookup(env).is_some_and(|sym| likely.contains(&sym));
    let mut listed: Vec<(bool, &str)> =
        (envs.iter()).filter(|(env, _)| env.starts_with(typed)).map(|(env, _)| (likely(env), env.as_str())).collect();
    let short = listed.len() <= analysis.settings.conventions.completion.signatures;
    listed.sort_by_key(|&(likely, _)| !likely);
    let count = |(likely, env): (bool, &'a str)| {
        if likely || short {
            environment_arguments(analysis, env);
        }
        (env, kept_arguments(analysis, env))
    };
    listed.into_iter().map(count).collect()
}

fn kept_arguments(analysis: &Analysis, env: &str) -> Option<u8> {
    mandatory_before_body(analysis, env, |sym| crate::analysis::probe::begun_known(analysis, sym))
}

fn written_by(analysis: &Analysis, record: &crate::queries::query::Record) -> Option<String> {
    let path = record.get("path").and_then(Json::as_str)?;
    let file = analysis.written.iter().find(|(name, _)| path.ends_with(name.as_str()))?;
    let name = std::path::Path::new(&file.0).file_name()?.to_string_lossy().into_owned();
    Some(format!("from {name}, from the second run on"))
}

struct Ranks<'a>(crate::fixed::HashMap<&'a str, usize>);

/// (in text: only contains what was typed; in text: needs math, unless typed in full), then (the typed name itself last,
/// math first in math, not a prefix, another case, the sort text).
type Ranked = ((bool, bool), bool, bool, bool, bool, String);

impl<'a> Ranks<'a> {
    fn of(analysis: &'a Analysis) -> Self {
        let common = &analysis.settings.conventions.completion.common;
        Ranks(common.iter().enumerate().rev().map(|(i, c)| (c.as_str(), i)).collect())
    }

    fn prior(&self, tier: u8, count: u32, name: &str) -> String {
        let seed = self.0.get(name).copied().unwrap_or(self.0.len());
        format!("{tier}{:06}{seed:04}", 999_999u32.saturating_sub(count))
    }
}

fn command_items(
    analysis: &Analysis,
    file: crate::engine::tex::FileId,
    pos: Pos,
    typed: &str,
    math: bool,
) -> (Vec<CompletionItem>, bool) {
    let signature = signature_items(analysis, typed);
    let (cased, typed) = (typed, typed.to_lowercase());
    let letters = analysis.facts.letters_at(file, pos.line, pos.col);
    let tiers = &analysis.settings.conventions.completion.tiers;
    let typeable =
        |label: &str| label.chars().count() < 2 || label.chars().all(|c| c.is_alphabetic() || letters.contains(&c));
    let at = (file, pos.line, pos.col);
    let rows = query::scope_unsorted(analysis, Some(at), true, |name| name.contains(&typed));
    // typed as a command, `\X` of a defined environment X is kernel internals (latex.ltx `\begin`)
    let macros: crate::fixed::HashSet<&str> = (rows.iter().map(|r| r.lean()))
        .filter(|r| r.get("tag").and_then(Json::as_str) != Some("primitive"))
        .filter_map(|r| Some(crate::engine::tex::bare_name(r.get("name")?.as_str()?)))
        .collect();
    let ranks = Ranks::of(analysis);
    let needs_math = |label: &str| {
        let sym = analysis.interner.lookup(label);
        sym.and_then(|sym| crate::analysis::probe::known_math(analysis, sym)) == Some(true)
    };
    let mut ranked: Vec<(Ranked, &query::ScopeRow)> = rows
        .into_iter()
        .filter_map(|row| {
            crate::util::progress::pause();
            let record = row.lean();
            let label = crate::engine::tex::bare_name(record.get("name")?.as_str()?);
            let lower = label.to_lowercase();
            if !lower.contains(&typed) || !typeable(label) {
                return None;
            }
            let tag = record.get("tag").and_then(Json::as_str).unwrap_or("");
            let internal = analysis.settings.conventions.is_internal(crate::engine::tex::bare_name(label))
                || (matches!(tag, "macro" | "alias") && macros.contains(&*format!("end{label}")));
            if label.is_empty() || (internal && !matches!(tag, "macro" | "primitive" | "environment" | "alias")) {
                return None;
            }
            let package = record.get("package").and_then(Json::as_str).unwrap_or("");
            let tier = match (package, internal) {
                ("document", _) => tiers.document,
                (_, true) => tiers.internal,
                _ if tag == "primitive" || !label.chars().any(char::is_alphabetic) => tiers.primitive,
                _ => tiers.package,
            };
            let count = analysis.interner.lookup(label).map_or(0, |sym| query::uses_beside(analysis, sym, at));
            let is_math = needs_math(label);
            let prior = ranks.prior(tier, count, label);
            let lead = if math && is_math { "!" } else { "" };
            let sort_text = format!("{lead}{prior}{label}");
            let whole = label != cased;
            let prefix = lower.starts_with(&typed);
            // the list is cut behind `shown` names: never the one typed
            let place = (!math && !prefix, !math && is_math && whole);
            Some(((place, whole, lead.is_empty(), !prefix, !label.starts_with(cased), sort_text), row))
        })
        .collect();
    let shown = analysis.settings.conventions.completion.shown;
    let more = ranked.len() > shown;
    ranked.sort_by(|(a, _), (b, _)| a.cmp(b));
    ranked.truncate(shown);
    let items = ranked.into_iter().filter_map(|((.., sort_text), row)| {
        let record = row.lean();
        let label = crate::engine::tex::bare_name(record.get("name")?.as_str()?).to_string();
        let is_math = needs_math(&label);
        let pick = analysis.settings.conventions.completion.pick.contains(&label);
        let args = record.get("args").and_then(Json::as_str);
        let insert_text = match pick {
            true => picked(&label),
            false => letters_snippet(&label, args.unwrap_or_default()),
        };
        let format = match insert_text == label {
            true => InsertTextFormat::PLAIN_TEXT,
            false => InsertTextFormat::SNIPPET,
        };
        let prior = sort_text.trim_start_matches('!').strip_suffix(&label);
        let primitive = record.get("tag").and_then(Json::as_str) == Some("primitive");
        let it = CompletionItem {
            kind: Some(if primitive { CompletionItemKind::KEYWORD } else { CompletionItemKind::FUNCTION }),
            detail: Some(record.get("package").and_then(Json::as_str).unwrap_or("").to_string()),
            insert_text: Some(insert_text),
            insert_text_format: Some(format),
            command: pick.then(|| lsp_types::Command {
                title: "pick".into(),
                command: "editor.action.triggerSuggest".into(),
                arguments: None,
            }),
            data: Some(serde_json::json!({ "math": is_math, "args": args, "prior": prior })),
            sort_text: Some(sort_text),
            label,
            ..Default::default()
        };
        Some((it, row))
    });
    let probes = analysis.settings.conventions.completion.signatures;
    let mut left = false;
    // names this answer has no time to probe, the likeliest first: asked while the editor waits for no answer
    let mut unread = Vec::new();
    let mut out: Vec<CompletionItem> = Vec::new();
    let mut others = 0;
    for (mut item, row) in items {
        // the document's own commands are few, and none counts against the budget
        let own = row.lean().get("package").and_then(Json::as_str) == Some("document");
        let probed = own || others < probes;
        others += usize::from(!own);
        crate::util::progress::pause();
        left = left || crate::util::progress::late();
        if left {
            item.detail = item.detail.take().map(|package| format!("  ({package})"));
            if let Some(sym) = analysis.interner.lookup(&item.label).filter(|_| probed) {
                if let Some(read) = query::call_items_before(analysis, sym) {
                    let roles = crate::analysis::roles::roles(analysis, &item.label);
                    with_signature(&mut item, &read, &roles);
                }
                if crate::analysis::probe::taken(analysis, sym).is_none() {
                    unread.push(sym);
                }
            }
            out.push(item);
            continue;
        }
        out.push(item);
        let Some(item) = out.last_mut() else { continue };
        let full = row.full(analysis);
        let effective = full.get("usage").or_else(|| full.get("effective")).and_then(Json::as_str).unwrap_or("");
        let by = written_by(analysis, &full).unwrap_or_else(|| item.detail.take().unwrap_or_default());
        item.detail = Some(format!("{effective}  ({by})"));
        if let (Some(doc), Some(data)) = (full.get("doc"), item.data.as_mut()) {
            data["doc"] = doc.clone();
        }
        let roles = crate::analysis::roles::roles(analysis, &item.label);
        item.detail = item.detail.take().map(|d| typed_usage(&d, &roles));
        let Some(sym) = analysis.interner.lookup(&item.label) else { continue };
        // a probe the answer has no time for is left where it is, as nobody else is answered meanwhile
        let ask = || {
            let math = if probed { crate::analysis::probe::needs_math(analysis, sym) } else { None };
            (query::call_items_least(analysis, sym, probed), math)
        };
        let Some((read, math)) =
            (if probed { crate::analysis::probe::in_time(analysis, sym, ask) } else { Some(ask()) })
        else {
            left = true;
            unread.push(sym);
            item.detail = Some(format!("  ({by})"));
            if let Some(read) = query::call_items_before(analysis, sym) {
                with_signature(item, &read, &roles);
            }
            continue;
        };
        if let (Some(math), Some(data)) = (math, item.data.as_mut()) {
            data["math"] = serde_json::json!(math);
        }
        // past the probes nobody asked, and that is no answer
        if read.is_none() && !probed {
            item.detail = Some(format!("  ({by})"));
            continue;
        }
        let Some(read) = read else {
            let said = "arguments unknown, writes the name only";
            item.detail = item.detail.take().map(|d| match d.rsplit_once("  (") {
                Some((usage, by)) => format!("{usage}, {said}  ({by}"),
                None => format!("{d}, {said}"),
            });
            continue;
        };
        with_signature(item, &read, &roles);
    }
    crate::analysis::probe::leave(analysis, unread);
    extend_new(&mut out, signature);
    (out, more || left)
}

fn with_signature(item: &mut CompletionItem, read: &[ArgType], roles: &[crate::analysis::roles::Role]) {
    if let Some(data) = item.data.as_mut() {
        data["args"] = serde_json::json!(query::letters_of(read));
        data["known"] = serde_json::json!(true);
    }
    if item.command.is_none() {
        item.insert_text = Some(item.label.clone());
        item.insert_text_format = Some(InsertTextFormat::PLAIN_TEXT);
    }
    let Some((signature, snippet)) = signature_snippet(&item.label, read, roles) else { return };
    let split =
        item.detail.as_deref().and_then(|d| d.rsplit_once("  (")).map(|(u, by)| (u.to_string(), by.to_string()));
    let by = split.map(|(usage, by)| {
        if usage == format!("\\{}", item.label) {
            item.detail = Some(format!("{usage}{signature}  ({by}"));
        }
        by.trim_end_matches(')').to_string()
    });
    item.label_details = Some(lsp_types::CompletionItemLabelDetails { detail: Some(signature), description: by });
    if item.command.is_none() {
        item.insert_text = Some(snippet);
        item.insert_text_format = Some(InsertTextFormat::SNIPPET);
        item.command = Some(lsp_types::Command {
            title: "signature".into(),
            command: "editor.action.triggerParameterHints".into(),
            arguments: None,
        });
    }
}

fn unloaded_items(analysis: &Analysis, doc: &Text, path: &str, typed: &str, env: bool) -> Vec<CompletionItem> {
    let cfg = &analysis.settings.conventions.completion;
    let (cased, typed) = (typed, typed.to_lowercase());
    let word = |n: &str| if env { n.trim_end_matches('*').len() } else { n.len() };
    let holds = |n: &str| {
        typed.is_empty() || n.as_bytes().windows(typed.len()).any(|at| at.eq_ignore_ascii_case(typed.as_bytes()))
    };
    let spelled = |n: &str| {
        let w = &n.as_bytes()[..word(n)];
        !w.is_empty() && w.iter().all(u8::is_ascii_alphabetic) && holds(n)
    };
    let undefined = |n: &str| {
        analysis
            .interner
            .lookup(n)
            .is_none_or(|s| matches!(analysis.env.meaning(s), crate::engine::tex::Meaning::Undefined))
    };
    let made = |name: &str, package: &str, args: Option<String>, detail: String| {
        let kind = if env { CompletionItemKind::MODULE } else { CompletionItemKind::FUNCTION };
        let mut it = item(name.to_string(), kind, Some(detail), 0);
        let insertion = letters_snippet(name, args.as_deref().unwrap_or_default());
        if insertion != name && !env {
            it.insert_text = Some(insertion);
            it.insert_text_format = Some(InsertTextFormat::SNIPPET);
        }
        it.data = Some(serde_json::json!({ "package": package, "args": args }));
        // only a shipped index says them: an editor asks once the name is taken
        if args.is_none() && !env {
            ask_when_taken(&mut it);
        }
        it
    };
    let sources = crate::linter::fix::Sources::default();
    sources.open(path, doc.body());
    let brought = crate::linter::shared::brought(analysis, &sources, |n| spelled(n) && undefined(n), env);
    let ranks = Ranks::of(analysis);
    let mut out: Vec<CompletionItem> = Vec::new();
    for Brought { name, package, args } in &brought {
        let mut it = made(name, package, args.clone(), format!("({package})"));
        let prior = ranks.prior(cfg.tiers.package, 0, name);
        it.sort_text = Some(format!("{prior}{name}"));
        it.data.as_mut().expect("set above")["prior"] = serde_json::json!(prior);
        out.push(it);
    }
    if typed.chars().count() < cfg.unloaded_min || cfg.unloaded == 0 {
        return out;
    }
    let new = |n: &str| undefined(n) && !brought.iter().any(|b| b.name == n);
    let rank = |n: &str| (!n.to_lowercase().starts_with(&typed), !n.starts_with(cased));
    let mut found: Vec<(String, String)> =
        crate::linter::shared::offered(analysis, |n| spelled(n) && new(n), env, rank, cfg.unloaded)
            .into_iter()
            .filter(|(_, p)| !crate::linter::shared::loaded(analysis, p))
            .collect();
    let seeded = cfg.unloaded_seed.iter().filter_map(|(key, p)| {
        let n = if env { (!key.starts_with('\\')).then_some(key.as_str())? } else { key.strip_prefix('\\')? };
        let fits = spelled(n) && new(n) && !crate::linter::shared::loaded(analysis, p);
        (fits && crate::linter::shared::installed_package(analysis, p)).then_some((n, p))
    });
    let seeded: Vec<(String, String)> = seeded.map(|(n, p)| (n.to_string(), p.clone())).collect();
    found.retain(|(n, _)| !seeded.iter().any(|(m, _)| m == n));
    found.splice(0..0, seeded);
    let mut found = crate::linter::shared::compatible(analysis, found);
    let had: std::collections::HashSet<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
    let keep = |n: &str| spelled(n) && new(n) && !had.contains(n);
    let mut classes = crate::linter::shared::offered_classes(analysis, keep, env, rank, cfg.unloaded);
    let of_package = found.iter().map(|(n, _)| (rank(n), n.len(), false));
    let mut best: Vec<_> = of_package.chain(classes.iter().map(|b| (rank(&b.name), b.name.len(), true))).collect();
    best.sort();
    best.truncate(cfg.unloaded);
    let packages = best.iter().filter(|(.., class)| !class).count();
    found.truncate(packages);
    classes.truncate(best.len() - packages);
    out.extend(found.into_iter().enumerate().filter_map(|(i, (name, package))| {
        let load = super::plugins::ensure_package(analysis, doc, path, &package, "").ok()?;
        let adds =
            load.as_ref().map_or_else(|| format!("({package})"), |_| format!("(adds \\usepackage{{{package}}})"));
        let args = crate::linter::shared::export_arguments(analysis, &name, &package);
        let mut it = made(&name, &package, args, adds);
        it.sort_text = Some(match cfg.common.contains(&name) && !env {
            true => {
                let prior = ranks.prior(cfg.tiers.package, 0, &name);
                it.data.as_mut().expect("set above")["prior"] = serde_json::json!(prior);
                format!("{prior}{name}")
            }
            false => format!("~{i:04}{name}"),
        });
        it.additional_text_edits = load.map(|l| vec![l]);
        Some(it)
    }));
    out.extend(classes.into_iter().enumerate().map(|(i, Brought { name, package: class, args })| {
        let mut it = made(&name, &class, args.clone(), format!("({class} class)"));
        it.sort_text = Some(format!("~~{i:04}{name}"));
        it.data = Some(serde_json::json!({ "class": class, "args": args }));
        it
    }));
    out
}

pub fn names_offered(analysis: &Analysis, unread: Option<(&str, &str)>, common: bool) -> Vec<Record> {
    use crate::linter::shared;
    let cfg = &analysis.settings.conventions.completion;
    let ranks = Ranks::of(analysis);
    let ranked = |name: &str, tier: u8, row: &mut Record| {
        if ranks.0.contains_key(name) {
            row.insert("prior".into(), serde_json::json!(ranks.prior(tier, 0, name)));
        }
    };
    let ready = shared::exports_ready(analysis);
    let beside = |b: &Brought, load: Option<bool>| {
        let mut row = Record::new();
        row.insert("name".into(), serde_json::json!(format!("\\{}", b.name)));
        b.args.iter().for_each(|a| drop(row.insert("args".into(), serde_json::json!(a))));
        let Some(load) = load else {
            row.insert("class".into(), serde_json::json!(b.package));
            return row;
        };
        row.insert("package".into(), serde_json::json!(b.package));
        row.insert("load".into(), serde_json::json!(load));
        ranked(&b.name, cfg.tiers.package, &mut row);
        row
    };
    let mut rows: Vec<Record> = match unread {
        Some(_) if !ready => Vec::new(),
        Some((path, text)) => {
            let sources = Sources::default();
            sources.open(path, text);
            let new = |n: &str| {
                let sym = analysis.interner.lookup(n);
                !n.is_empty()
                    && n.chars().all(|c| c.is_ascii_alphabetic())
                    && sym.is_none_or(|s| matches!(analysis.env.meaning(s), crate::engine::tex::Meaning::Undefined))
            };
            let files = shared::unread(analysis, &sources);
            let mut called: std::collections::HashMap<String, Option<String>> =
                shared::called(analysis, &files, |n| !new(n)).into_iter().map(|b| (b.name, b.args)).collect();
            let mut rows: Vec<Record> =
                shared::brought(analysis, &sources, new, false).iter().map(|b| beside(b, Some(false))).collect();
            let force = if called.is_empty() { Vec::new() } else { query::scope_lean(analysis, false) };
            rows.extend(force.into_iter().filter_map(|mut row| {
                let args = called.remove(row.get("name")?.as_str()?.trim_start_matches('\\'))?;
                match args {
                    Some(args) => row.insert("args".into(), serde_json::json!(args)),
                    None => row.remove("args"),
                };
                Some(row)
            }));
            rows
        }
        None => query::scope_lean(analysis, false),
    };
    {
        for row in rows.iter_mut().filter(|r| !r.contains_key("load")) {
            let of = |k: &str| row.get(k).and_then(Json::as_str).unwrap_or_default();
            let tier = match (of("package"), of("tag")) {
                ("document", _) => cfg.tiers.document,
                (_, "primitive") => cfg.tiers.primitive,
                _ => cfg.tiers.package,
            };
            let name = crate::engine::tex::bare_name(of("name")).to_string();
            ranked(&name, tier, row);
        }
    }
    if common && ready {
        let known: std::collections::HashSet<String> =
            rows.iter().filter_map(|r| Some(r.get("name")?.as_str()?.trim_start_matches('\\').to_string())).collect();
        let [packages, classes] = shared::common_unloaded(analysis, |n| known.contains(n));
        rows.extend(packages.iter().map(|b| beside(b, Some(true))));
        rows.extend(classes.iter().map(|b| beside(b, None)));
    }
    rows
}

pub(super) fn letters_snippet(name: &str, args: &str) -> String {
    let fields: String = (1..=args.matches('m').count()).map(|i| format!("{{${i}}}")).collect();
    let end = if fields.is_empty() { "" } else { "$0" };
    format!("{name}{fields}{end}")
}

fn picked(name: &str) -> String {
    format!("{name}{{$1}}")
}

pub fn insertion(analysis: &Analysis, name: &str, package: Option<&str>, unread: &[String]) -> Option<String> {
    use crate::linter::shared;
    let defined =
        |sym: &crate::engine::tex::Sym| !matches!(analysis.env.meaning(*sym), crate::engine::tex::Meaning::Undefined);
    if analysis.settings.conventions.completion.pick.iter().any(|p| p == name) {
        return Some(picked(name));
    }
    let mut sym = analysis.interner.lookup(name).filter(defined);
    let mut package = package.map(str::to_string);
    if let Some(told) = shared::called(analysis, unread, |n| n == name).pop() {
        if let Some(args) = told.args {
            return Some(letters_snippet(name, &args));
        }
        (sym, package) = (None, Some(told.package));
    }
    let package = package.as_deref();
    if let Some(read) = sym.and_then(|sym| query::call_items_least(analysis, sym, true)) {
        let roles = crate::analysis::roles::roles(analysis, name);
        return Some(signature_snippet(name, &read, &roles).map_or_else(|| name.to_string(), |(_, snippet)| snippet));
    }
    let stems = unread.iter().filter_map(|f| f.rsplit_once('.')).map(|(stem, _)| stem);
    let shipped = package.into_iter().chain(stems).find_map(|file| shared::export_arguments(analysis, name, file));
    match (shipped, sym) {
        (Some(args), _) => Some(letters_snippet(name, &args)),
        (None, None) => insertion(&shared::loading(analysis, package?)?, name, None, &[]),
        (None, Some(_)) => {
            let class = unread.iter().find_map(|f| f.class_stem())?;
            insertion(&shared::loading(analysis, class)?, name, None, &[])
        }
    }
}

/// Math-only items (`data.math`, tex.web § 1046) typed at `pos` in text write their math's delimiters
/// ([`crate::linter::shared::inline_math`]), the caret inside, and take the `\\` and the name typed
/// (`data.wrap`). `\\sum` in a paragraph would give TeX's `Missing $ inserted`.
fn wrap_math(
    analysis: &Analysis,
    doc: &Text,
    file: crate::engine::tex::FileId,
    pos: Pos,
    typed: &str,
    items: &mut [CompletionItem],
) {
    let start = Pos::new(pos.line, pos.col.saturating_sub(crate::engine::source::columns(typed) as u32 + 1));
    if !text_around(analysis, doc, file, start, pos) {
        return;
    }
    let (open, close) = crate::linter::shared::inline_math(analysis, doc.body());
    let range = Range { start: to_lsp(doc, start), end: to_lsp(doc, pos) };
    for it in items.iter_mut().filter(|i| i.data.as_ref().is_some_and(|d| d["math"] == true)) {
        let body = it.insert_text.take().unwrap_or_else(|| it.label.clone());
        // a second `$0` would be a second caret
        let caret = if body.contains("$0") { "" } else { "$0" };
        let new_text = format!("{open}\\{body}{caret}{close}");
        it.sort_text = it.sort_text.take().map(|s| format!("}}{s}"));
        it.text_edit = Some(lsp_types::CompletionTextEdit::Edit(TextEdit { range, new_text }));
        it.insert_text_format = Some(InsertTextFormat::SNIPPET);
        it.filter_text = Some(format!("\\{}", it.label));
        if let Some(data) = it.data.as_mut() {
            data["wrap"] = serde_json::json!([open, close]);
        }
    }
}

/// Judged by the last character the run set before the command, else the first after it. Not both, as the run may have read
/// the typed command and set the rest of the paragraph in math.
fn text_around(analysis: &Analysis, doc: &Text, file: crate::engine::tex::FileId, start: Pos, pos: Pos) -> bool {
    use crate::engine::mode::Modes;
    let at = |s: &crate::analysis::facts::Spot| (s.span.line, s.span.col);
    let (from, here) = ((start.line, start.col), (pos.line, pos.col));
    let ours = || analysis.facts.text.at.iter().filter(|s| s.span.file == file);
    let before = ours().filter(|s| at(s) < from).max_by_key(|s| at(s));
    let after = ours().filter(|s| at(s) >= here).min_by_key(|s| at(s));
    let near =
        |line: u32| (line.min(pos.line)..=line.max(pos.line)).all(|l| l == pos.line || !doc.line(l).trim().is_empty());
    let text = |s: &crate::analysis::facts::Spot| !s.modes.is_empty() && !s.modes.meets(Modes::ANY_MATH);
    let ended = |s: &crate::analysis::facts::Spot| {
        (s.span.line..=start.line).any(|l| {
            let line = doc.line(l);
            let upto = if l == start.line { start.col.saturating_sub(1) as usize } else { usize::MAX };
            let skip = if l == s.span.line { s.span.col.saturating_sub(1) as usize } else { 0 };
            let between: String = line.chars().take(upto).skip(skip).collect();
            ["$", "\\)", "\\]", "\\end{"].iter().any(|d| between.contains(d))
        })
    };
    match before.filter(|s| near(s.span.line)) {
        Some(s) => text(s) || ended(s),
        None => after.filter(|s| near(s.span.line)).is_none_or(text),
    }
}

/// Read from the text, which the last run may not have seen.
fn in_math(doc: &Text, pos: Pos, environments: &[String]) -> bool {
    // bounds the work per request in a text without blank lines
    const SCAN_LINES: u32 = 200;
    let mut lines = Vec::new();
    for l in (pos.line.saturating_sub(SCAN_LINES).max(1)..=pos.line).rev() {
        let line = doc.line(l);
        let line = if l == pos.line { split_col(line, pos.col).0 } else { line };
        if l != pos.line && line.trim().is_empty() {
            break;
        }
        lines.push(line);
    }
    let code =
        |l: &str| -> usize { l.match_indices('%').find(|(i, _)| !l[..*i].ends_with('\\')).map_or(l.len(), |(i, _)| i) };
    let text: String = lines.into_iter().rev().map(|l| &l[..code(l)]).collect::<Vec<_>>().join("\n");
    let mut open: Option<String> = None;
    let mut rest = text.as_str();
    while let Some(c) = rest.chars().next() {
        let mut step = c.len_utf8();
        let close = |o: &Option<String>, t: &str| o.as_deref() == Some(t);
        if c == '$' {
            let mark = if rest.starts_with("$$") { "$$" } else { "$" };
            step = mark.len();
            open = match &open {
                None => Some(mark.to_string()),
                o if close(o, mark) => None,
                o => o.clone(),
            };
        } else if c == '\\' {
            let word = rest[1..].chars().take_while(|c| c.is_ascii_alphabetic()).count();
            let name = if word == 0 {
                rest[1..].chars().next().map_or("", |c| &rest[1..1 + c.len_utf8()])
            } else {
                &rest[1..1 + word]
            };
            step = 1 + name.len();
            match name {
                "(" | "[" if open.is_none() => open = Some(name.to_string()),
                ")" if close(&open, "(") => open = None,
                "]" if close(&open, "[") => open = None,
                "begin" | "end" => {
                    let arg = rest[step..].strip_prefix('{').and_then(|a| a.split_once('}')).map(|(e, _)| e);
                    if let Some(env) = arg {
                        step += env.len() + 2;
                        let math = environments.iter().any(|m| m == env.trim_end_matches('*'));
                        if name == "begin" && math && open.is_none() {
                            open = Some(env.to_string());
                        } else if name == "end" && open.as_deref() == Some(env) {
                            open = None;
                        }
                    }
                }
                _ => {}
            }
        }
        rest = &rest[step.min(rest.len())..];
    }
    open.is_some()
}

fn signature_items(analysis: &Analysis, typed: &str) -> Vec<CompletionItem> {
    let Some((_, sig)) = typed.split_once(':') else { return Vec::new() };
    if !sig.chars().all(|c| c.is_ascii_alphabetic()) {
        return Vec::new();
    }
    let signatures = &analysis.settings.conventions.signatures;
    signatures
        .iter()
        .enumerate()
        .map(|(i, (letter, about))| {
            let mut it =
                item(format!("{typed}{letter}"), CompletionItemKind::TYPE_PARAMETER, Some(about.clone()), 90_000 + i);
            it.filter_text = Some(format!("{typed}{letter}"));
            it
        })
        .collect()
}

/// Whether letters typed behind `snippet` would join a control word: the command `label` itself, or one of its text.
fn ends_in_word(snippet: &str, label: &str) -> bool {
    let word = snippet.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '@');
    snippet == label || word.len() < snippet.len() && word.ends_with('\\')
}

fn signature_snippet(
    label: &str,
    read: &[ArgType],
    roles: &[crate::analysis::roles::Role],
) -> Option<(String, String)> {
    let types = crate::analysis::roles::arg_types(roles);
    let (mut signature, mut snippet, mut braced, mut stop) = (String::new(), label.to_string(), 0, 0);
    let mut field = |name: &str| {
        stop += 1;
        format!("${{{stop}:{}}}", name.replace(['$', '}', '\\'], ""))
    };
    for (i, item) in read.iter().enumerate() {
        match item {
            ArgType::Star => signature.push('*'),
            ArgType::TokenFlag(c) => signature.push(*c),
            ArgType::Optional(_) => signature.push_str("[⟨options⟩]"),
            ArgType::Mandatory => {
                let name =
                    types.iter().find(|(a, _)| *a == braced).map_or_else(|| "arg".into(), |(_, t)| t.to_string());
                braced += 1;
                signature.push_str(&format!("{{⟨{name}⟩}}"));
                snippet.push_str(&format!("{{{}}}", field(&name)));
            }
            ArgType::Delimited { open, close, required, .. } => {
                signature.push_str(&format!("{open}⟨arg⟩{close}"));
                if *required {
                    snippet.push_str(&format!("{open}{}{close}", field("arg")));
                }
            }
            ArgType::Embellishment(marks) => {
                marks.iter().for_each(|(c, _)| signature.push_str(&format!("{c}{{⟨arg⟩}}")))
            }
            ArgType::Literal(text) => {
                signature.push_str(text);
                snippet.push_str(text);
            }
            // `#{` leaves the `{` to what follows: a field there would take the caret out of the first brace
            ArgType::Until(d) if d == "{" => {
                signature.push_str("⟨arg⟩");
                if !read[i + 1..].iter().any(|a| matches!(a, ArgType::Mandatory)) {
                    if ends_in_word(&snippet, label) {
                        snippet.push(' ');
                    }
                    snippet.push_str(&field("arg"));
                }
            }
            ArgType::Until(d) => {
                signature.push_str(&format!("⟨arg⟩{d}"));
                let glued = ends_in_word(&snippet, label);
                let field = field("arg");
                match glued {
                    true => snippet.push_str(&format!("{{{field}}}{d}")),
                    false => snippet.push_str(&format!("{field}{d}")),
                }
            }
            ArgType::Keyword { .. } | ArgType::Quantity(_) => return None,
        }
    }
    (!signature.is_empty()).then(|| (signature, snippet + "$0"))
}

fn typed_usage(usage: &str, roles: &[crate::analysis::roles::Role]) -> String {
    let types = crate::analysis::roles::arg_types(roles);
    let mut out = String::new();
    let (mut rest, mut braced) = (usage, 0);
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}').map(|c| open + c) else { break };
        let inside = &rest[open + 1..close];
        out.push_str(&rest[..open + 1]);
        out.push_str(inside);
        if !inside.is_empty() && inside.chars().all(|c| c.is_ascii_digit()) {
            if let Some((_, ty)) = types.iter().find(|(a, _)| *a == braced) {
                out.push_str(&format!(": {ty}"));
            }
            braced += 1;
        }
        rest = &rest[close..];
    }
    out + rest
}

pub fn typeset(analysis: &Analysis) -> Vec<Json> {
    let mut rows = Vec::new();
    typeset_each(analysis, |row| rows.push(row));
    rows
}

/// Rows go to `sink` one by one, so all are never held at once.
pub fn typeset_each(analysis: &Analysis, mut sink: impl FnMut(Json)) {
    let at = |r: &query::Record| {
        (r.get("path").and_then(Json::as_str).map(str::to_owned), r.get("line").and_then(Json::as_u64))
    };
    let headings: std::collections::HashMap<_, _> = query::occurrences_of(analysis, |k| k.as_str() == "section")
        .into_iter()
        .filter_map(|r| Some((at(&r), r.get("detail")?.clone())))
        .collect();
    query::typeset_each(analysis, &mut |mut r| {
        if r.get("origin").is_some_and(|o| o != "document")
            || r.get("kind").and_then(Json::as_str) == Some("assumption")
        {
            return;
        }
        if r.remove("kept").is_some() {
            r.insert("heading".into(), headings.get(&at(&r)).cloned().unwrap_or_else(|| Json::from("heading")));
        }
        sink(Json::Object(r));
    });
}

pub struct RowAt {
    path: Option<String>,
    line: Option<u64>,
    placed: Option<Json>,
    pub hash: u64,
}

impl RowAt {
    pub fn of(row: &Json) -> RowAt {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        row.hash(&mut hasher);
        RowAt {
            path: row.get("path").and_then(Json::as_str).map(str::to_owned),
            line: row.get("line").and_then(Json::as_u64),
            placed: row.get("placed").cloned(),
            hash: hasher.finish(),
        }
    }
}

/// A paragraph not shipped yet has no place on a page and keeps that of the row it replaces. None where `old` has no row
/// there.
pub fn typeset_patch(old: &[RowAt], new: &Analysis, path: &str, lo: u32, hi: u32) -> Option<Json> {
    let lines = u64::from(lo)..=u64::from(hi);
    let within = |p: Option<&str>, l: Option<u64>| p == Some(path) && l.is_some_and(|l| lines.contains(&l));
    let drop: Vec<usize> = (0..old.len()).filter(|&k| within(old[k].path.as_deref(), old[k].line)).collect();
    let at = *drop.first()?;
    let mut fresh = Vec::new();
    typeset_each(new, |row| {
        if within(row.get("path").and_then(Json::as_str), row.get("line").and_then(Json::as_u64)) {
            fresh.push(row);
        }
    });
    for (row, &was) in fresh.iter_mut().zip(&drop) {
        if let (Some(row), Some(placed)) = (row.as_object_mut(), &old[was].placed) {
            row.entry("placed").or_insert_with(|| placed.clone());
        }
    }
    Some(serde_json::json!({"at": at, "drop": drop, "rows": fresh}))
}

pub fn document_symbols(analysis: &Analysis, path: &str, doc: &Text) -> Option<Vec<SymbolInformation>> {
    let symbol_at = |name: String, kind: SymbolKind, line: u32, col: u32| {
        let at = to_lsp(doc, Pos::new(line, col));
        symbol(name, kind, Location { uri: path_uri(path), range: Range::new(at, at) })
    };
    let mut out = Vec::new();
    let here = |f| analysis.file_name(f) == path;
    for occ in analysis.facts.occurrences.iter().filter(|o| here(o.span.file)) {
        let Some(kind) = symbol_kind(occ.kind.as_str()) else { continue };
        if !occ.key.is_empty() {
            out.push(symbol_at(occ.key.clone(), kind, occ.span.line, occ.span.col));
        }
    }
    for def in analysis.facts.defs.iter().filter(|d| here(d.span.file)) {
        let name = analysis.interner.name(def.name);
        let line = doc.line(def.span.line);
        let written = line.match_indices(name).any(|(i, _)| {
            line[..i].ends_with(['\\', '{'])
                && !line[i + name.len()..].starts_with(|c: char| c.is_alphabetic() || c == '@')
        });
        if analysis.project_file(def.span.file) && written {
            out.push(symbol_at(analysis.interner.cs(def.name), SymbolKind::FUNCTION, def.span.line, def.span.col));
        }
    }
    (!out.is_empty()).then_some(out)
}

pub fn findings(analysis: &Analysis) -> Vec<Record> {
    shown(analysis, with_products(analysis, crate::linter::lint_document(analysis)))
}

pub fn run_findings(analysis: &Analysis) -> Vec<Record> {
    shown(analysis, leaving_trials(|| crate::linter::lint_document(analysis)))
}

pub fn findings_keeping(
    analysis: &Analysis,
    prior: Option<(&Analysis, &crate::linter::Kept)>,
) -> (Vec<Record>, crate::linter::Kept) {
    let (records, kept) = crate::linter::lint_document_keeping(analysis, prior);
    (shown(analysis, with_products(analysis, records)), kept)
}

fn with_products(analysis: &Analysis, records: Vec<Record>) -> Vec<Record> {
    let main = std::path::Path::new(analysis.file_name(analysis.main_file));
    let Some(source) = analysis.literate.and_then(|_| crate::project::overlay::read_to_string(main).ok()) else {
        return records;
    };
    crate::linter::with_products(analysis, &source, records, crate::linter::lint_document)
}

pub fn prefix_findings(prefix: &Analysis) -> (Vec<Record>, Vec<Record>) {
    let (found, open) =
        leaving_trials(|| crate::linter::lint_prefix(prefix)).into_iter().partition(crate::linter::decided);
    (of_document(found), open)
}

pub fn settled_findings(analysis: &Analysis) -> Vec<Record> {
    of_document(leaving_trials(|| crate::linter::lint_settled(analysis)))
}

pub fn early_findings(
    text: &str,
    path: &std::path::Path,
    cfg: &crate::project::config::Config,
) -> (Analysis, Vec<Record>) {
    let (sketch, records) = crate::linter::early::lint(text, path, cfg);
    (sketch, of_document(records))
}

fn shown(analysis: &Analysis, records: Vec<Record>) -> Vec<Record> {
    let lost = !analysis.facts.unread.is_empty() || !analysis.coverage().ended();
    let gap = |r: &Record| lost && r.get("code").and_then(Json::as_str) == Some(Code::UnreadDocument.as_str());
    let (gaps, rest): (Vec<Record>, Vec<Record>) = records.into_iter().partition(gap);
    let mut records = of_document(rest);
    records.extend(gaps);
    records
}

fn of_document(records: Vec<Record>) -> Vec<Record> {
    records
        .into_iter()
        .filter(|r| r.get("origin").and_then(Json::as_str) == Some("document"))
        .filter(|r| r.get("category").and_then(Json::as_str) != Some("precision"))
        .collect()
}

pub fn document_links(analysis: &Analysis, doc: &Text, path: &str) -> Vec<lsp_types::DocumentLink> {
    let mut out: Vec<lsp_types::DocumentLink> = Vec::new();
    for load in analysis.facts.loads.iter().filter(|l| analysis.file_name(l.span.file) == path) {
        let Some(file) = load.path.as_deref() else { continue };
        let text = doc.line(load.span.line);
        let from = crate::engine::source::byte_of_col(text, load.span.col);
        let name = load.name.as_str();
        let Some(at) = word_before(text, from, name).or_else(|| word_after(text, from, name)) else { continue };
        let col = |b: usize| to_lsp(doc, Pos::new(load.span.line, crate::engine::source::col_of_byte(text, b)));
        let range = Range::new(col(at), col(at + name.len()));
        if out.iter().any(|l| l.range == range) {
            continue;
        }
        out.push(lsp_types::DocumentLink {
            range,
            target: Some(path_uri(file)),
            tooltip: Some(format!("open {}", analysis.short_name(load.file.unwrap_or(analysis.main_file)))),
            data: None,
        });
    }
    out
}

fn words<'a>(text: &'a str, name: &'a str) -> impl Iterator<Item = usize> + 'a {
    let word = |c: char| c.is_alphanumeric() || matches!(c, '.' | '_' | '@' | '/');
    text.match_indices(name).map(|(i, _)| i).filter(move |&i| {
        !text[..i].chars().next_back().is_some_and(word) && !text[i + name.len()..].chars().next().is_some_and(word)
    })
}

pub(super) fn argument_value(text: &str, at: usize, name: &str) -> bool {
    let before = text[..at].trim_end().chars().next_back();
    let after = text[at + name.len()..].trim_start().chars().next();
    matches!(before, Some('{' | '[' | '=' | ',' | '!')) && matches!(after, Some('}' | ']' | ',' | '!' | ';'))
}

pub(super) fn word_before(text: &str, from: usize, name: &str) -> Option<usize> {
    words(text, name).filter(|&i| i < from).last()
}

pub(super) fn word_after(text: &str, from: usize, name: &str) -> Option<usize> {
    words(text, name).find(|&i| i >= from)
}

pub(super) fn rgba(colors: &crate::engine::value::Colors) -> Option<lsp_types::Color> {
    let [red, green, blue] = colors.rgb()?.map(|v| v as f32);
    Some(lsp_types::Color { red, green, blue, alpha: 1.0 })
}

fn first_lines(text: &str, width: usize, most: usize) -> (String, usize) {
    let chars: Vec<char> = text.chars().collect();
    let (mut lines, mut at) = (Vec::new(), 0);
    while at < chars.len() && lines.len() < most {
        let mut end = (at + width.max(1)).min(chars.len());
        if end < chars.len()
            && let Some(space) = chars[at..end].iter().rposition(|c| *c == ' ').filter(|s| *s > width / 2)
        {
            end = at + space + 1;
        }
        lines.push(chars[at..end].iter().collect::<String>().trim_end().to_string());
        at = end;
    }
    (lines.join("\n"), chars.len() - at)
}

#[cfg(test)]
mod signature_tests {
    use super::argument_of;

    #[test]
    fn the_argument_the_cursor_is_in() {
        assert_eq!(argument_of("\\greet{wor"), Some(("greet".into(), 0)));
        assert_eq!(argument_of("x \\frac{a}{b"), Some(("frac".into(), 1)));
        assert_eq!(argument_of("\\cmd[o]{a{b}c}{"), Some(("cmd".into(), 2)));
        assert_eq!(argument_of("plain {text"), None);
    }
}

#[cfg(test)]
mod statement_tests {
    use super::{open_paren, statement_commands};

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn a_typed_node_name_may_hold_braces_and_primes() {
        for (text, typed) in [("\\draw (v_{1}.", "v_{1}."), ("\\draw (n'.", "n'."), ("\\draw ($(a)+(b/c.", "b/c.")] {
            let at = open_paren(&chars(text)).unwrap();
            assert_eq!(&text[at + 1..], typed, "{text}");
        }
        assert_eq!(open_paren(&chars("\\draw (a) -- ")), None);
    }

    #[test]
    fn the_statement_command_is_the_nearest() {
        for text in [
            "\\begin{tikzpicture}\n\\draw ",
            "\\foreach \\i in {1,2} {\\draw (\\i) -- ",
            "x;\\tikzset{a=1}\\draw[->] (0,0) -- (\\r) ",
        ] {
            assert_eq!(statement_commands(&chars(text))[0], "draw", "{text}");
        }
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;
    use lsp_types::Position;

    #[test]
    fn an_argument_begun_a_line_earlier_crashes_nothing() {
        let mut cfg = crate::project::config::Config::default();
        cfg.load.format = false;
        let path = "/nowhere/a.tex";
        for text in ["\\usepackage[a,b\n", "\\usepackage[a=1,b\n"] {
            let analysis = satex_core::analyze(text, Some(std::path::Path::new(path)), &cfg);
            completion(&analysis, &Text::new(text.to_string()), path, Position { line: 1, character: 0 });
        }
    }

    #[test]
    fn no_position_is_too_broken() {
        const OWN: [&str; 24] = [
            "\\begin{tabular}{lc}",
            "\\end{tabular}",
            "\\begin{",
            "\\end{",
            "$",
            "\\[",
            "&",
            "\\\\",
            "\\cite{",
            "\\ref{",
            "\\label{a}",
            "\\usepackage[",
            "\\input{",
            "\\def\\a#1",
            ",",
            "=",
            "\n",
            "\r\n",
            "% satex: ",
            "% !TeX ",
            "\\verb|",
            "😀",
            "\\frac",
            "width=",
        ];
        let mut cfg = crate::project::config::Config::default();
        cfg.load.format = false;
        let (path, uri) = ("/nowhere/a.tex", "file:///nowhere/a.tex");
        let at = |line, character| Position { line, character };
        for (i, text) in crate::util::broken(&OWN, 12, 60).enumerate() {
            let analysis = satex_core::analyze(&text, Some(std::path::Path::new(path)), &cfg);
            let doc = Text::new(text.clone());
            let mut positions = vec![at(u32::MAX, u32::MAX), at(0, u32::MAX), at(u32::MAX, 0), at(10_000, 3)];
            for (line, l) in text.split('\n').enumerate() {
                let units = l.encode_utf16().count() as u32;
                positions.extend((0..=units + 1).step_by(1 + i % 3).map(|c| at(line as u32, c)));
            }
            for p in positions.iter().copied() {
                hover(&analysis, &doc, path, p);
                completion(&analysis, &doc, path, p);
                signature_help(&analysis, &doc, p);
                definition(&analysis, &doc, path, p);
                references(&analysis, &doc, path, p, true);
                highlights(&analysis, &doc, path, p);
                let _ = prepare_rename(&analysis, &doc, p);
                linked_environment(&text, p, &Default::default());
                super::super::dialogs::hover_link(&analysis, &doc, path, uri, p);
                super::super::dialogs::dialog(&analysis, &doc, path, p);
                for end in [at(0, 0), p, at(u32::MAX, u32::MAX)] {
                    super::super::dialogs::actions(&analysis, &doc, path, uri, lsp_types::Range { start: p, end });
                }
            }
            for offset in 0..=text.len() {
                if text.is_char_boundary(offset) {
                    super::super::snapshot::entry(&doc, offset);
                    super::super::snapshot::read(&doc, offset, &[0], true);
                    super::super::snapshot::env(&doc, offset, offset..text.len(), true);
                }
            }
            document_symbols(&analysis, path, &doc);
            document_links(&analysis, &doc, path);
        }
    }
}

#[cfg(test)]
mod environment_tests {
    #[test]
    fn an_environment_takes_the_arguments_its_begin_reads() {
        const DOCUMENT: &str = r"\documentclass{article}
\usepackage{amsmath,amsthm,array,multicol,tabularx,wrapfig}
\newtheorem{theorem}{Theorem}
\newenvironment{zero}{}{}
\newenvironment{one}[1]{#1}{}
\newenvironment{optone}[2][x]{#1#2}{}
\NewDocumentEnvironment{doc}{m o m}{}{}
\begin{document}
\end{document}
";
        let cfg = crate::project::config::Config::default();
        let analysis = satex_core::analyze(DOCUMENT, Some(std::path::Path::new("/nowhere/a.tex")), &cfg);
        if crate::project::paths::which("kpsewhich").is_err() {
            return;
        }
        let none = "align align* gather equation itemize figure theorem proof zero aligned split";
        let one = "array minipage multicols tabular thebibliography one optone alignat alignedat";
        let status = satex_core::analysis::facts::LoadStatus::Read;
        // without a TeX installation nothing defines `wrapfigure`
        let read = analysis.facts.loads.iter().any(|l| l.name == "wrapfig" && l.status == status);
        let two = if read { "tabular* tabularx doc wrapfigure" } else { "tabular* tabularx doc" };
        for (wanted, names) in [none, one, two].into_iter().enumerate() {
            for name in names.split(' ') {
                assert_eq!(usize::from(super::environment_arguments(&analysis, name)), wanted, "{name}");
            }
        }
    }
}
