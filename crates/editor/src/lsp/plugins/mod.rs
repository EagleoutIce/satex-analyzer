//! Type plugins: editor features triggered by a lattice type at a position
//! ([`super::type_at`]), never by a command's name or a text pattern. Each feature is
//! optional: hover, completion, code actions, a view (a dialog as JSON, rendered by the
//! playground and the VS Code webview), document colors and inlay hints. `satex.yaml`'s
//! `type_plugins.<name>` tunes each; `satex query type-plugins` lists them.

/// The six identity methods of a plugin: `name` is its config field, which holds its switch.
macro_rules! meta {
    ($name:ident, $category:literal, $types:expr, $features:expr, $about:literal) => {
        fn name(&self) -> &'static str {
            stringify!($name)
        }
        fn about(&self) -> &'static str {
            $about
        }
        fn category(&self) -> &'static str {
            $category
        }
        fn types(&self) -> &'static [$crate::analysis::roles::Ty] {
            $types
        }
        fn features(&self) -> &'static [&'static str] {
            $features
        }
        fn enabled(&self, cfg: &$crate::project::config::TypePlugins) -> bool {
            cfg.$name.enabled
        }
    };
}

mod bibliography;
mod class;
pub(super) use bibliography::op as bib_op;
mod color;
mod environment;
mod float;
mod font;
mod forest;
mod frame;
mod glossary;
mod history;
mod image;
pub(super) mod incremental;
mod index;
mod information;
mod keys;
mod labelled;
mod language;
pub(super) mod listing;
mod overlay;
mod page;
mod pretty;
mod savebox;
mod sections;
mod styles;
mod table;
mod tagging;
mod theorem;
mod tikz;
mod units;
pub(super) use units::register_value;

use super::registry::Cmd;
use super::type_at::{At, Hit};
use crate::analysis::facts::Occurrence;
use crate::analysis::machine::Analysis;
use crate::analysis::roles::Ty;
use crate::project::config::TypePlugins;
use crate::text::{Pos, Text};
use lsp_types::{CodeAction, CodeLens, ColorInformation, CompletionItem, InlayHint, Range, TextEdit};
use serde_json::{Value as Json, json};

/// What a feature sees: the run, the document and the types at the position.
pub(super) struct Cx<'a> {
    pub analysis: &'a Analysis,
    pub doc: &'a Text,
    pub path: &'a str,
    pub pos: Pos,
    pub at: &'a At,
}

impl Cx<'_> {
    pub fn cfg(&self) -> &TypePlugins {
        &self.analysis.settings.type_plugins
    }

    /// The run's id of the document's file: what run facts about it are keyed by.
    pub fn file(&self) -> Option<crate::engine::tex::FileId> {
        super::type_at::file_of(self.analysis, self.path)
    }

    /// The LSP URI of the document, for edits.
    pub fn uri(&self) -> lsp_types::Uri {
        super::handlers::path_uri(self.path)
    }
}

/// A plugin. Every feature has a default that adds nothing.
pub(super) trait TypePlugin: Sync {
    /// Its key under `type_plugins:`.
    fn name(&self) -> &'static str;
    /// One line for `satex query type-plugins` and the wiki.
    fn about(&self) -> &'static str;
    /// What it is for, a name of [`CATEGORIES`]: settings and lists group by it.
    fn category(&self) -> &'static str;
    /// The types of the lattice it triggers on; none: the run's place triggers it (an
    /// environment the run met), asked with a [`Ty::Bottom`] hit.
    fn types(&self) -> &'static [Ty];
    /// The features it implements: hover, complete, actions, view, colors, inlay.
    fn features(&self) -> &'static [&'static str];
    fn enabled(&self, cfg: &TypePlugins) -> bool;
    /// The trigger: whether `hit` is text of one of its types.
    fn wants(&self, hit: &Hit) -> bool {
        self.types().contains(&hit.ty)
    }
    fn hover(&self, _cx: &Cx, _hit: &Hit) -> Option<String> {
        None
    }
    /// A widget's link that ends any hover at the position, after the first plugin's card.
    fn entry(&self, _cx: &Cx, _hit: &Hit) -> Option<String> {
        None
    }
    /// `None` leaves the hit to the next plugin or the core.
    fn complete(&self, _cx: &Cx, _hit: &Hit) -> Option<Vec<CompletionItem>> {
        None
    }
    fn actions(&self, _cx: &Cx, _hit: &Hit) -> Vec<CodeAction> {
        Vec::new()
    }
    /// A dialog, in the view JSON of `doc/wiki/writing-type-plugins.md`.
    fn view(&self, _cx: &Cx, _hit: &Hit) -> Option<Json> {
        None
    }
    /// The commands whose hover and first call's lens offer its manager, and the offer's title.
    fn opened_by(&self) -> Option<(&'static [&'static str], &'static str)> {
        None
    }
    /// The lines of the open file that use a name this manager lists: each gets the manager's lens.
    fn use_lines(&self, _cx: &Cx) -> Vec<u32> {
        Vec::new()
    }
    /// What its manager lists, as menus name it: `Some` exactly for a plugin with a manager,
    /// the only ones [`manager`] opens and clients offer ([`registry`]).
    fn manages(&self) -> Option<&'static str> {
        None
    }
    /// A manager of the whole document's names of its kind, opened without a position (a sidebar).
    fn manage(&self, _cx: &Cx) -> Option<Json> {
        None
    }
    /// Whether [`Self::manage`] has something to show, without building it: what a lens, hover
    /// link or action tests. Must agree with `manage(cx).is_some()`.
    fn has_manager(&self, cx: &Cx) -> bool {
        self.manage(cx).is_some()
    }
    /// Whole-document features: colors (`textDocument/documentColor`).
    fn colors(&self, _analysis: &Analysis, _doc: &Text, _path: &str) -> Vec<ColorInformation> {
        Vec::new()
    }
    fn inlays(&self, _analysis: &Analysis, _doc: &Text, _path: &str) -> Vec<InlayHint> {
        Vec::new()
    }
    fn lenses(&self, _analysis: &Analysis, _doc: &Text, _path: &str) -> Vec<CodeLens> {
        Vec::new()
    }
    /// An incremental plugin: whether the run still holds after `edit`.
    fn reuse(&self, _edit: &incremental::Edit) -> Option<incremental::Reuse> {
        None
    }
}

/// The categories plugins group by, in the order lists show them, each with its purpose.
pub const CATEGORIES: [(&str, &str); 6] = [
    ("widget", "dialogs, pickers and managers that edit the source"),
    ("hover", "what text of a type means, shown where it stands"),
    ("completion", "the names and values a position takes"),
    ("lint", "findings on text of a type"),
    ("incremental", "whether an edit needs a new run"),
    ("build", "how a project is read and compiled"),
];

/// Every plugin, in the order they answer.
pub(super) static PLUGINS: &[&dyn TypePlugin] = &[
    &keys::Keys,
    &units::Units,
    &color::Color,
    &language::Language,
    &listing::Listing,
    &environment::Environment,
    &table::Table,
    &image::Image,
    &float::Float,
    &tikz::Tikz,
    &forest::Forest,
    &savebox::Savebox,
    &history::History,
    &glossary::Glossary,
    &bibliography::Bibliography,
    &index::Index,
    &theorem::Theorem,
    &labelled::Labelled,
    &overlay::Overlay,
    &frame::Frame,
    &page::Page,
    &font::Font,
    &pretty::Pretty,
    &tagging::Tagged,
    &information::Information,
    &class::Class,
    &incremental::CommentEdit,
    &incremental::WhitespaceEdit,
    &incremental::Typing,
];

/// The hit a plugin without types is asked with.
static PLACE: std::sync::LazyLock<Hit> = std::sync::LazyLock::new(|| Hit::of(Ty::Bottom));

/// The enabled plugins.
fn on(analysis: &Analysis) -> impl Iterator<Item = &'static dyn TypePlugin> + '_ {
    PLUGINS.iter().copied().filter(|p| p.enabled(&analysis.settings.type_plugins))
}

/// Each enabled plugin that wants a hit at `cx`, with the hit, the most precise type first; then
/// those the run's place triggers.
fn triggered<'a>(cx: &'a Cx<'a>) -> impl Iterator<Item = (&'static dyn TypePlugin, &'a Hit)> + 'a {
    let typed = cx.at.hits.iter().flat_map(move |h| on(cx.analysis).filter(move |p| p.wants(h)).map(move |p| (p, h)));
    typed.chain(on(cx.analysis).filter(|p| p.types().is_empty()).map(|p| (p, &*PLACE)))
}

/// What a feature at `pos` sees.
fn context<'a>(analysis: &'a Analysis, doc: &'a Text, path: &'a str, pos: Pos, at: &'a At) -> Cx<'a> {
    Cx { analysis, doc, path, pos, at }
}

/// The first plugin hover at `pos`, and the links beside it: `at` from [`super::type_at::type_at`] at the word's end.
pub(super) fn hover(
    analysis: &Analysis,
    doc: &Text,
    path: &str,
    pos: Pos,
    at: &At,
) -> (Option<String>, Option<String>) {
    let cx = context(analysis, doc, path, pos, at);
    let card = triggered(&cx).find_map(|(p, h)| p.hover(&cx, h));
    let mut links: Vec<String> = Vec::new();
    for l in triggered(&cx).filter_map(|(p, h)| p.entry(&cx, h)) {
        if !links.contains(&l) {
            links.push(l);
        }
    }
    (card, (!links.is_empty()).then(|| links.join(" · ")))
}

/// The plugin items for `hit`, `None` when no enabled plugin takes it.
pub(super) fn complete(
    analysis: &Analysis,
    doc: &Text,
    path: &str,
    pos: Pos,
    at: &At,
    hit: &Hit,
) -> Option<Vec<CompletionItem>> {
    let cx = context(analysis, doc, path, pos, at);
    on(analysis).filter(|p| p.wants(hit)).find_map(|p| p.complete(&cx, hit))
}

/// Every plugin's actions at `pos`, deduplicated by title.
pub(super) fn actions(analysis: &Analysis, doc: &Text, path: &str, pos: Pos) -> Vec<CodeAction> {
    let at = hover_types(analysis, doc, path, pos);
    let cx = context(analysis, doc, path, pos, &at);
    let mut out: Vec<CodeAction> = Vec::new();
    for (p, h) in triggered(&cx) {
        for a in p.actions(&cx, h) {
            if !out.iter().any(|o| o.title == a.title) {
                out.push(a);
            }
        }
    }
    // the outline's moves and an \input inlined, on a heading's or a call's line
    for a in sections::actions(&cx) {
        if !out.iter().any(|o| o.title == a.title) {
            out.push(a);
        }
    }
    // a manager's command under the cursor: its manager opens (a button on the hover, VS Code's light bulb)
    if let Some((name, true)) = super::handlers::word_at(doc.line(pos.line), pos.col) {
        for p in on(analysis) {
            let Some((_, title)) = p.opened_by().filter(|(names, _)| names.contains(&name.as_str())) else { continue };
            if out.iter().any(|o| o.title == title) || !p.has_manager(&cx) {
                continue;
            }
            let args = vec![json!(cx.uri().as_str()), json!(super::handlers::to_lsp(doc, pos)), json!(p.name())];
            let command = Cmd::OpenView.command(title, args);
            out.push(CodeAction { title: title.into(), command: Some(command), ..Default::default() });
        }
    }
    out
}

/// `satex/view`: the views at `pos`, each `{plugin, title, range, sections}`.
pub(super) fn views(analysis: &Analysis, doc: &Text, path: &str, pos: Pos) -> Vec<Json> {
    // a color's spec opens the views of the color it defines (its swatch stands there)
    let pos = color::named_at(analysis, doc, path, pos).unwrap_or(pos);
    let at = hover_types(analysis, doc, path, pos);
    let cx = context(analysis, doc, path, pos, &at);
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for (p, h) in triggered(&cx) {
        if seen.contains(&p.name()) {
            continue;
        }
        if let Some(mut v) = p.view(&cx, h) {
            v["plugin"] = json!(p.name());
            seen.push(p.name());
            out.push(v);
        }
    }
    out
}

/// What a feature asked at no typed place sees.
fn no_types() -> At {
    At { hits: Vec::new(), place: None, item: super::type_at::Item { typed: String::new(), col: 1 } }
}

/// `satex/view` with a plugin and no position: its manager.
pub(super) fn manager(analysis: &Analysis, doc: &Text, path: &str, name: &str) -> Option<Json> {
    let at = no_types();
    let cx = context(analysis, doc, path, Pos::new(1, 1), &at);
    let mut v = on(analysis).find(|p| p.name() == name && p.manages().is_some())?.manage(&cx)?;
    v["plugin"] = json!(name);
    Some(v)
}

pub(super) fn colors(analysis: &Analysis, doc: &Text, path: &str) -> Vec<ColorInformation> {
    on(analysis).flat_map(|p| p.colors(analysis, doc, path)).collect()
}

pub(super) fn inlays(analysis: &Analysis, doc: &Text, path: &str) -> Vec<InlayHint> {
    on(analysis).flat_map(|p| p.inlays(analysis, doc, path)).collect()
}

pub(super) fn lenses(analysis: &Analysis, doc: &Text, path: &str) -> Vec<CodeLens> {
    let mut out: Vec<CodeLens> =
        super::dialogs::scoped(|| on(analysis).flat_map(|p| p.lenses(analysis, doc, path)).collect());
    // a manager's commands: a lens on the first call of each, when the manager has something to show
    for p in on(analysis) {
        let Some((names, title)) = p.opened_by() else { continue };
        let at = no_types();
        if !p.has_manager(&context(analysis, doc, path, Pos::new(1, 1), &at)) {
            continue;
        }
        let text = doc.body();
        let mut lines: Vec<u32> = names
            .iter()
            .filter_map(|n| page::calls(text, n, 0, text.len()).first().map(|(at, ..)| doc.pos(*at).line))
            .collect();
        // every line using a name of the manager too: a line may hold uses of several managers
        let at = no_types();
        lines.extend(p.use_lines(&context(analysis, doc, path, Pos::new(1, 1), &at)));
        lines.sort_unstable();
        lines.dedup();
        out.extend(lines.into_iter().map(|l| lens(doc, path, (l, 1), title, p.name())));
    }
    out
}

/// The link that opens `plugin`'s view at `cx`.
pub(super) fn open_link(cx: &Cx, title: &str, plugin: &str) -> String {
    Cmd::OpenView.link(title, vec![json!(cx.uri()), json!(super::handlers::to_lsp(cx.doc, cx.pos)), json!(plugin)])
}

/// The `\begin` and `\end` occurrences of each `name` environment the run met in `path`,
/// matched by nesting, in the order they close.
pub(super) fn pairs<'a>(analysis: &'a Analysis, path: &str, name: &str) -> Vec<(&'a Occurrence, &'a Occurrence)> {
    use crate::engine::builtins::OccKind;
    let Some(file) = super::type_at::file_of(analysis, path) else { return Vec::new() };
    let mut ends: Vec<&Occurrence> = (analysis.facts.occurrences.iter())
        .filter(|o| matches!(o.kind, OccKind::BeginEnvironment | OccKind::EndEnvironment))
        .filter(|o| o.key == name && o.span.file == file)
        .collect();
    ends.sort_by_key(|o| (o.span.line, o.span.col));
    ends.dedup_by_key(|o| (o.span.line, o.span.col, o.kind));
    let mut open = Vec::new();
    let mut out = Vec::new();
    for o in ends {
        if o.kind == OccKind::BeginEnvironment {
            open.push(o);
        } else if let Some(b) = open.pop() {
            out.push((b, o));
        }
    }
    out
}

/// An environment's body: its lines and the range between `\begin{env}` (with its `[…]`
/// options when it takes them) and `\end{env}`.
pub(super) struct Body {
    pub lines: (u32, u32),
    /// The run's ids of `\begin` and `\end`: what the run made in between, in its order.
    pub ids: (crate::engine::env::NodeId, crate::engine::env::NodeId),
    pub range: Range,
}

/// The body of the innermost `env` the run met around `line`.
pub(super) fn body(analysis: &Analysis, doc: &Text, path: &str, line: u32, env: &str, options: bool) -> Option<Body> {
    let (b, e) = pairs(analysis, path, env)
        .into_iter()
        .filter(|(b, e)| b.span.line <= line && line <= e.span.line)
        .min_by_key(|(b, e)| e.span.line - b.span.line)?;
    let text = doc.body();
    let begin = format!("\\begin{{{env}}}");
    let from = doc.offset(Pos::new(b.span.line, 1))?;
    let mut start = from + text[from..].find(&begin)? + begin.len();
    let rest = &text[start..];
    let ws = rest.len() - rest.trim_start().len();
    if options && rest[ws..].starts_with('[') {
        let mut depth = 0;
        for (i, c) in rest[ws..].char_indices() {
            match c {
                '[' | '{' => depth += 1,
                ']' | '}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                start += ws + i + 1;
                break;
            }
        }
    }
    let to = doc.offset(Pos::new(e.span.line, 1))?;
    let end = to + text[to..].find(&format!("\\end{{{env}}}"))?;
    let lsp = |o: usize| super::handlers::to_lsp(doc, doc.pos(o));
    (start <= end).then(|| Body {
        lines: (b.span.line, e.span.line),
        ids: (b.node, e.node),
        range: Range { start: lsp(start), end: lsp(end) },
    })
}

/// The text of `r`.
pub(super) fn slice(doc: &Text, r: Range) -> String {
    let at = |p: lsp_types::Position| doc.offset(super::handlers::to_pos(doc, p)).unwrap_or(0);
    doc.body()[at(r.start)..at(r.end)].to_string()
}

/// A new environment's place: the blank line at the cursor in the document body, outside any
/// `env`, and `\usepackage{package}` before `\begin{document}` when the run has no `env`.
pub(super) struct New {
    pub at: Range,
    pub preamble: Option<TextEdit>,
}

/// The edit that loads `name` (with `options`) for code a widget writes: none when the run loaded it, else
/// `\\usepackage[options]{name}` where [`crate::linter::fix::Edits::load`] puts it. `Err` names the load when it
/// belongs to another file than `doc`'s (an `\\input` file has no preamble) or the run met no preamble.
pub(super) fn ensure_package(
    analysis: &Analysis,
    doc: &Text,
    path: &str,
    name: &str,
    options: &str,
) -> Result<Option<TextEdit>, String> {
    let sources = crate::linter::fix::Sources::default();
    sources.open(path, doc.body());
    let edits = crate::linter::fix::Edits { analysis, sources: &sources };
    let needs = || format!("needs \\usepackage{{{name}}} in the preamble");
    let mut planned = edits.load("usepackage", &[name], options).ok_or_else(needs)?;
    let Some(edit) = planned.pop() else { return Ok(None) };
    if edit.path != path {
        return Err(needs());
    }
    let p = super::handlers::to_lsp(doc, edit.start);
    Ok(Some(TextEdit { range: Range { start: p, end: p }, new_text: edit.replacement }))
}

/// Whether the run read `file` in the document's body: an `\input` after `\begin{document}`,
/// itself or through a file that reads it (a chapter's blank line takes a new picture as the root's body does).
fn read_in_body(analysis: &Analysis, file: crate::engine::tex::FileId) -> bool {
    let Some(begin) = crate::linter::shared::document_start(analysis) else { return false };
    let mut f = file;
    // loads form a tree: at most one step per file
    for _ in 0..analysis.files.len() {
        let Some(load) = analysis.facts.loads.iter().find(|l| l.file == Some(f) && l.span.file != f) else {
            return false;
        };
        if load.span.file == begin.file {
            return (load.span.line, load.span.col) > (begin.line, begin.col);
        }
        f = load.span.file;
    }
    false
}

pub(super) fn blank(cx: &Cx, env: &str, package: &str) -> Option<New> {
    let line = cx.pos.line;
    let inside = |(b, e): &(&Occurrence, &Occurrence)| b.span.line < line && line < e.span.line;
    let documents = pairs(cx.analysis, cx.path, "document");
    let body = documents.iter().any(inside)
        || (documents.is_empty() && cx.file().is_some_and(|f| read_in_body(cx.analysis, f)));
    if !body {
        return None;
    }
    if !cx.doc.line(line).trim().is_empty() || pairs(cx.analysis, cx.path, env).iter().any(inside) {
        return None;
    }
    let point = |l: u32| {
        let p = super::handlers::to_lsp(cx.doc, Pos::new(l, 1));
        Range { start: p, end: p }
    };
    let loaded = cx.analysis.defined(env);
    let preamble = if loaded { None } else { ensure_package(cx.analysis, cx.doc, cx.path, package, "").ok().flatten() };
    let end =
        super::handlers::to_lsp(cx.doc, Pos::new(line, crate::engine::source::columns(cx.doc.line(line)) as u32 + 1));
    Some(New { at: Range { start: point(line).start, end }, preamble })
}

/// A lens `title` on each `env` the run met, opening `plugin`'s view.
pub(super) fn env_lenses(
    analysis: &Analysis,
    doc: &Text,
    path: &str,
    env: &str,
    title: &str,
    plugin: &str,
) -> Vec<CodeLens> {
    pairs(analysis, path, env).into_iter().map(|(b, _)| lens(doc, path, (b.span.line, 1), title, plugin)).collect()
}

/// A lens `title` on `line`, opening `plugin`'s view at its column `col`.
pub(super) fn lens(doc: &Text, path: &str, (line, col): (u32, u32), title: &str, plugin: &str) -> CodeLens {
    let at = super::handlers::to_lsp(doc, Pos::new(line, col));
    let args = vec![json!(super::handlers::path_uri(path).as_str()), json!(at), json!(plugin)];
    let command = Cmd::OpenView.command(title, args);
    CodeLens { range: Range { start: at, end: at }, command: Some(command), data: None }
}

/// The types of the whole word at `pos`, asked at its end, as hover asks.
pub(super) fn hover_types(analysis: &Analysis, doc: &Text, path: &str, pos: Pos) -> At {
    let line = doc.line(pos.line);
    let at = crate::engine::source::byte_of_col(line, pos.col).min(line.len());
    let stop = line[at..].find(|c| super::type_at::ENDS.contains(c)).map_or(line.len(), |i| at + i);
    let rest = crate::engine::source::columns(&line[at..stop]) as u32;
    let mut found = super::type_at::type_at(analysis, doc, path, Pos::new(pos.line, pos.col + rest));
    // a control sequence's name: the name a definition made (type_at reads no names)
    if let Some((name, true)) = super::handlers::word_at(line, pos.col) {
        found.hits.push(Hit { typed: Some(name), ..Hit::of(Ty::Cs) });
    }
    found
}

/// The integrations and what each renders of a feature kind: one letter per integration in
/// this order, `f` full, `p` partial, `n` none. IntelliJ (LSP4IJ, `editors/intellij`) has no
/// webview, and its lens commands (`satex.openView`) are client-side: lenses show and do
/// nothing. A plain LSP client has no dialog: code actions and hovers stand in. Features not
/// listed (`reuse`, `build`) are not the editor's.
pub const INTEGRATIONS: &[(&str, &str)] = &[
    ("playground", "Playground"),
    ("gui", "satex gui"),
    ("vscode", "VS Code"),
    ("intellij", "IntelliJ"),
    ("lsp", "Neovim / LSP"),
];
const RENDERS: &[(&str, &str)] = &[
    ("hover", "fffff"),
    ("complete", "fffff"),
    ("actions", "fffff"),
    ("colors", "ffffp"),
    ("inlay", "ffffp"),
    ("lens", "fffpp"),
    ("view", "fffpp"),
    ("dialog", "fffpp"),
    ("manage", "fffnn"),
];

/// Per integration, how much of a plugin it renders: `full`, `partial`, `none`, or `-` for a plugin
/// with no editor feature. Full when every feature is, none when no feature is, else partial.
pub fn works_in(features: &[&str]) -> Vec<(&'static str, &'static str)> {
    let levels: Vec<&str> =
        features.iter().filter_map(|f| RENDERS.iter().find(|(k, _)| k == f).map(|(_, l)| *l)).collect();
    (0..INTEGRATIONS.len())
        .map(|i| {
            let at: Vec<u8> = levels.iter().map(|l| l.as_bytes()[i]).collect();
            let level = match () {
                _ if at.is_empty() => "-",
                _ if at.iter().all(|&c| c == b'f') => "full",
                _ if at.iter().all(|&c| c == b'n') => "none",
                _ => "partial",
            };
            (INTEGRATIONS[i].0, level)
        })
        .collect()
}

/// A plugin's identity, known without a run; `plugin` is none for the build plugin `l3build`.
struct Ident {
    name: &'static str,
    category: &'static str,
    features: &'static [&'static str],
    about: &'static str,
    manages: Option<&'static str>,
    plugin: Option<&'static dyn TypePlugin>,
}

/// Every plugin's identity, the build plugins (`plugins.l3build`) last.
fn idents() -> impl Iterator<Item = Ident> {
    let of = |p: &'static dyn TypePlugin| Ident {
        name: p.name(),
        category: p.category(),
        features: p.features(),
        about: p.about(),
        manages: p.manages(),
        plugin: Some(p),
    };
    let l3build = Ident {
        name: "l3build",
        category: "build",
        features: &["build"],
        about: "the bundle's build.lua: module, test files and engines",
        manages: None,
        plugin: None,
    };
    PLUGINS.iter().copied().map(of).chain([l3build])
}

impl Ident {
    /// Its record: what clients take instead of lists of their own, and what `list` extends.
    fn record(&self) -> crate::queries::query::Record {
        let mut r = crate::queries::query::Record::new();
        r.insert("name".into(), json!(self.name));
        r.insert("category".into(), json!(self.category));
        r.insert("features".into(), json!(self.features));
        r.insert("about".into(), json!(self.about));
        if let Some(m) = self.manages {
            r.insert("manages".into(), json!(m));
        }
        r
    }
}

/// Each plugin's name and features, as `list` reports them, without a run.
pub fn plugin_features() -> Vec<(&'static str, &'static [&'static str])> {
    idents().map(|i| (i.name, i.features)).collect()
}

/// Each plugin's identity record, for [`super::registry`].
pub(super) fn registry() -> Vec<crate::queries::query::Record> {
    idents().map(|i| i.record()).collect()
}

/// `satex query type-plugins`: one record per plugin, grouped by category, then the build
/// plugins (`plugins.l3build`). `places` counts the lenses, swatches and inlay hints it has for
/// the run's main file, switched on or not: where a client shows it.
pub fn list(analysis: &Analysis) -> Vec<crate::queries::query::Record> {
    let cfg = &analysis.settings;
    let path = analysis.file_name(analysis.main_file);
    let doc = crate::project::overlay::read_to_string(std::path::Path::new(path)).ok().map(Text::new);
    let mut out: Vec<_> = idents()
        .map(|i| {
            let mut r = i.record();
            let purpose = CATEGORIES.iter().find(|(c, _)| *c == i.category).map(|(_, p)| *p);
            r.insert("purpose".into(), json!(purpose));
            let works: std::collections::BTreeMap<_, _> = works_in(i.features).into_iter().collect();
            r.insert("works_in".into(), json!(works));
            let Some(p) = i.plugin else {
                r.insert("enabled".into(), json!(cfg.l3build.enabled));
                r.insert("types".into(), json!([]));
                r.insert("places".into(), json!(0));
                return r;
            };
            let mut types: Vec<String> = p.types().iter().map(Ty::to_string).collect();
            if types.is_empty() && p.category() != "incremental" {
                types.push("environment the run met".into());
            }
            let places = doc.as_ref().map_or(0, |d| {
                p.lenses(analysis, d, path).len()
                    + p.colors(analysis, d, path).len()
                    + p.inlays(analysis, d, path).len()
            });
            r.insert("enabled".into(), json!(p.enabled(&cfg.type_plugins)));
            r.insert("types".into(), json!(types));
            r.insert("places".into(), json!(places));
            r
        })
        .collect();
    let rank = |r: &crate::queries::query::Record| {
        CATEGORIES.iter().position(|(c, _)| r.get("category").and_then(Json::as_str) == Some(c))
    };
    out.sort_by_key(rank);
    out
}

/// A code action that replaces `range` of the document with `text`.
pub(super) fn rewrite(cx: &Cx, title: String, edits: Vec<lsp_types::TextEdit>) -> CodeAction {
    let mut changes = std::collections::HashMap::new();
    changes.insert(cx.uri(), super::writing::clean_lsp(cx.analysis, cx.doc, cx.file(), edits));
    CodeAction {
        title,
        kind: Some(lsp_types::CodeActionKind::REFACTOR_REWRITE),
        edit: Some(lsp_types::WorkspaceEdit { changes: Some(changes), ..Default::default() }),
        ..Default::default()
    }
}

/// [`rewrite`] that also writes the root's preamble loads (`roots`, [`snapshot::RootLoad`]): a picture inserted in an
/// `\\input` file loads its package in the root, which the action's workspace edit changes too.
pub(super) fn rewrite_rooted(
    cx: &Cx,
    title: String,
    edits: Vec<lsp_types::TextEdit>,
    roots: Vec<super::snapshot::RootLoad>,
) -> CodeAction {
    let mut action = rewrite(cx, title, edits);
    if let Some(changes) = action.edit.as_mut().and_then(|e| e.changes.as_mut()) {
        for r in roots {
            let at = lsp_types::Position::new(r.line, r.character);
            let edit = TextEdit { range: Range { start: at, end: at }, new_text: r.text };
            changes.entry(super::handlers::path_uri(&r.path)).or_default().push(edit);
        }
    }
    action
}

/// A view's button: an action's title and its edits, as the view JSON writes them.
pub(super) fn button(action: &CodeAction) -> Json {
    let edits = action.edit.as_ref().and_then(|e| e.changes.as_ref()).and_then(|c| c.values().next().cloned());
    json!({ "title": action.title, "edits": edits.unwrap_or_default() })
}

/// Where a record is used, as the views' uses list reads it: `file` and `line` of each place, once.
pub(super) fn sites<'a>(places: impl IntoIterator<Item = (&'a str, u32)>) -> Json {
    let mut out: Vec<(&str, u32)> = Vec::new();
    for p in places {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    Json::Array(out.into_iter().map(|(file, line)| json!({ "file": file, "line": line })).collect())
}

/// A WorkspaceEdit of `edits` on the file `path`, as views write them.
pub(super) fn edit_of(path: &str, edits: Vec<lsp_types::TextEdit>) -> Json {
    json!({ "changes": { super::handlers::path_uri(path).as_str(): edits } })
}

/// The LSP range of characters `from..to` (columns from 1) of line `line`.
pub(super) fn range(doc: &Text, line: u32, from: u32, to: u32) -> lsp_types::Range {
    lsp_types::Range {
        start: super::handlers::to_lsp(doc, Pos::new(line, from)),
        end: super::handlers::to_lsp(doc, Pos::new(line, to)),
    }
}

/// "Browse all labels…" for a reference's key at `pos`, when the labels plugin is on.
pub(super) fn label_browser(
    analysis: &Analysis,
    path: &str,
    pos: lsp_types::Position,
    typed: &str,
) -> Option<CompletionItem> {
    let on = analysis.settings.type_plugins.labels.enabled;
    on.then(|| labelled::browse(super::handlers::path_uri(path).as_str(), pos, typed))
}

/// Every color the run defined, for a key's value: none when the color plugin is off.
pub(super) fn color_items(analysis: &Analysis) -> Vec<CompletionItem> {
    let on = analysis.settings.type_plugins.color.enabled;
    if on { color::items(analysis, "", Pos::new(u32::MAX, u32::MAX)) } else { Vec::new() }
}

pub(super) fn color_presentations(
    analysis: &Analysis,
    doc: &Text,
    path: &str,
    range: lsp_types::Range,
    color: lsp_types::Color,
) -> Vec<lsp_types::ColorPresentation> {
    color::presentations(analysis, doc, path, range, color)
}

/// What a plugin adds to a control sequence's hover, by the type of its meaning: a length
/// register's value in every unit.
pub(super) fn command_hover(analysis: &Analysis, doc: &Text, path: &str, pos: Pos, name: &str) -> Option<String> {
    let bare = crate::engine::tex::bare_name(name);
    let typed = analysis.interner.lookup(bare).map(|sym| {
        let hits = Ty::of_meaning(&analysis.env.meaning(sym))
            .into_iter()
            .chain([Ty::Cs])
            .map(|ty| Hit { typed: Some(name.to_string()), ..Hit::of(ty) })
            .collect();
        let at = At { hits, place: None, item: super::type_at::Item { typed: name.to_string(), col: pos.col } };
        hover(analysis, doc, path, pos, &at)
    });
    // the managers this command belongs to
    let none =
        At { hits: Vec::new(), place: None, item: super::type_at::Item { typed: name.to_string(), col: pos.col } };
    let cx = context(analysis, doc, path, pos, &none);
    let managers: Vec<String> = on(analysis)
        .filter_map(|p| {
            let (_, title) = p.opened_by().filter(|(n, _)| n.contains(&bare))?;
            p.has_manager(&cx).then(|| open_link(&cx, title, p.name()))
        })
        .collect();
    let (card, links) = typed.unwrap_or_default();
    let managers = (!managers.is_empty()).then(|| managers.join(" · "));
    let parts: Vec<String> = [card, links, managers].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// One argument of a call as written: its delimiter and the bytes inside it.
#[derive(Clone, Debug)]
pub(super) struct Group {
    pub open: char,
    pub inner: std::ops::Range<usize>,
}

/// The call whose `\` stands at byte `at` of `text`: the end of its name, its `[…]`/`{…}`
/// groups as written (spaces, one line end and comments between them), and its end.
pub(super) fn call_at(text: &str, at: usize) -> Option<(usize, Vec<Group>, usize)> {
    let b = text.as_bytes();
    if b.get(at) != Some(&b'\\') {
        return None;
    }
    let mut i = at + 1;
    while b.get(i).is_some_and(|c| c.is_ascii_alphabetic() || *c == b'@') {
        i += 1;
    }
    if b.get(i) == Some(&b'*') {
        i += 1;
    }
    let name_end = i;
    let mut groups = Vec::new();
    let mut end = i;
    loop {
        let mut j = end;
        let mut breaks = 0;
        while let Some(&c) = b.get(j) {
            match c {
                b' ' | b'\t' => j += 1,
                b'\n' if breaks == 0 => (breaks, j) = (1, j + 1),
                b'%' => j = text[j..].find('\n').map_or(b.len(), |k| j + k),
                _ => break,
            }
        }
        let open = match b.get(j) {
            Some(b'{') => '{',
            Some(b'[') => '[',
            _ => break,
        };
        let close = closing(text, j, open)?;
        groups.push(Group { open, inner: j + 1..close });
        end = close + 1;
    }
    Some((name_end, groups, end))
}

/// The byte of the delimiter closing the group opened at `at` (`{` nests, `[` ends at the
/// first `]` outside braces), skipping escaped characters and comments.
pub(super) fn closing(text: &str, at: usize, open: char) -> Option<usize> {
    let b = text.as_bytes();
    let mut depth = 0i32;
    let mut i = at + 1;
    while let Some(&c) = b.get(i) {
        match c {
            b'\\' => i += 1,
            b'%' => i = text[i..].find('\n').map_or(b.len(), |k| i + k),
            b'{' => depth += 1,
            b'}' if depth == 0 && open == '{' => return Some(i),
            b'}' => depth -= 1,
            b']' if depth == 0 && open == '[' => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}

pub(super) use super::snapshot::key_values;

/// The bytes a key list item drops when it goes: from the comma before it to its value's end,
/// else (the first item) up to and with the comma after it.
pub(super) fn item_cut(text: &str, list: std::ops::Range<usize>, value: std::ops::Range<usize>) -> (usize, usize) {
    let (mut depth, mut prev, mut next) = (0i32, None, None);
    for (i, c) in text[list.clone()].bytes().enumerate().map(|(i, c)| (list.start + i, c)) {
        match c {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            b',' if depth == 0 && i < value.start => prev = Some(i),
            b',' if depth == 0 && i >= value.end && next.is_none() => next = Some(i),
            _ => {}
        }
    }
    match (prev, next) {
        (Some(p), _) => (p, value.end),
        (None, Some(n)) => (list.start, n + 1 + text[n + 1..list.end].len() - text[n + 1..list.end].trim_start().len()),
        (None, None) => (list.start, list.end),
    }
}

/// Every key of the keyval family that defined all of `written` (the store `\KV@⟨family⟩@` the
/// run filled): what a key list of the same command takes.
pub(super) fn family_keys(analysis: &Analysis, written: &[String]) -> Vec<String> {
    let Some(first) = written.first() else { return Vec::new() };
    let names: std::collections::HashSet<&str> =
        analysis.facts.defs.iter().map(|d| analysis.interner.name(d.name)).collect();
    let mut best: Vec<String> = Vec::new();
    for p in names.iter().filter_map(|n| n.strip_suffix(first.as_str())).filter(|p| p.len() > 1 && p.ends_with('@')) {
        if written.iter().all(|k| names.contains(format!("{p}{k}").as_str())) {
            let keys: Vec<String> = crate::queries::query::keyval_keys(analysis, p).into_iter().map(|k| k.0).collect();
            if keys.len() > best.len() {
                best = keys;
            }
        }
    }
    best
}

/// A value without the one pair of braces around all of it.
pub(super) fn unbraced(value: &str) -> &str {
    let v = value.trim();
    match v.strip_prefix('{').and_then(|r| r.strip_suffix('}')) {
        Some(inner) if closing(v, 0, '{') == Some(v.len() - 1) => inner,
        _ => v,
    }
}

/// The LSP range of bytes `from..to` of `doc`.
pub(super) fn span(doc: &Text, from: usize, to: usize) -> lsp_types::Range {
    lsp_types::Range {
        start: super::handlers::to_lsp(doc, doc.pos(from)),
        end: super::handlers::to_lsp(doc, doc.pos(to)),
    }
}

/// An edit of bytes `from..to` of `doc`.
pub(super) fn put(doc: &Text, from: usize, to: usize, text: impl Into<String>) -> lsp_types::TextEdit {
    lsp_types::TextEdit { range: span(doc, from, to), new_text: text.into() }
}

/// The bytes of `from..to` widened to whole lines when nothing else stands on them: what a
/// deletion removes.
pub(super) fn lines_of(text: &str, from: usize, to: usize) -> (usize, usize) {
    let start = text[..from].rfind('\n').map_or(0, |i| i + 1);
    let end = text[to..].find('\n').map_or(text.len(), |i| to + i + 1);
    let alone = text[start..from].trim().is_empty() && text[to..end].trim().is_empty();
    if alone { (start, end) } else { (from, to) }
}

/// The byte of the occurrence at `span` in `doc`, when it stands in the file at `path`.
pub(super) fn byte_of(cx: &Cx, s: crate::engine::tex::Span) -> Option<usize> {
    (super::type_at::file_of(cx.analysis, cx.path) == Some(s.file)).then(|| cx.doc.offset(Pos::new(s.line, s.col)))?
}

/// A record's `fields` entry: a name, its value as written and the edit that writes a new one.
pub(super) fn field(cx: &Cx, name: &str, value: &str, from: usize, to: usize, template: &str) -> Json {
    // the value is TeX in running text: the client refuses what breaks it (doc/site/dialogs.js `check`)
    json!({ "name": name, "value": value, "long": value.len() > super::snapshot::LONG_VALUE, "check": ["tex"], "edit": edit_of(cx.path, vec![put(cx.doc, from, to, template)]) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plugin with commands of its own (`opened_by`) shows a lens, a hover link and a manager,
    /// so it lists all three: the wiki's support table and `satex query type-plugins` read the list.
    /// The glossary left out its lens and its hover, tagging its hover.
    #[test]
    fn a_manager_with_commands_lists_its_lens_and_hover() {
        for p in PLUGINS.iter().filter(|p| p.opened_by().is_some()) {
            for f in ["lens", "hover", "manage"] {
                assert!(p.features().contains(&f), "{} does not list {f}", p.name());
            }
        }
    }

    /// A plugin lists the `manage` feature exactly when it names what its manager lists: clients
    /// build their manager menus from that label, so a manager without one is offered nowhere.
    /// The accessibility manager once was in no client's menu.
    #[test]
    fn a_manager_names_what_it_lists() {
        for p in PLUGINS {
            assert_eq!(p.features().contains(&"manage"), p.manages().is_some(), "{}", p.name());
        }
    }

    /// Every listed feature is one the support table knows, or it counts for no editor.
    #[test]
    fn every_listed_feature_is_rated() {
        for (name, features) in plugin_features() {
            for f in features.iter().filter(|f| !["reuse", "build"].contains(f)) {
                assert!(RENDERS.iter().any(|(k, _)| k == f), "{name}: {f} is not in RENDERS");
            }
        }
    }
}
