//! The table and figure dialogs: where they open (code lens, action, hover),
//! what they show (`satex/dialog`) and what they write (`satex/dialogApply`).
//! A table is an environment whose code reaches `\@array`; a figure is a file graphicx read.

use lsp_types::{CodeLens, Command, Position, Range};
use serde_json::{Value as Json, json};

use super::handlers::{to_lsp, to_pos};
use super::registry::Cmd;
use super::snapshot::{self, Arg, Key, Package};
use super::{graphic, tabular, tblr};
use crate::analysis::machine::Analysis;
use crate::engine::builtins::OccKind;
use crate::text::{Pos, Text};
use crate::util::markdown::{code, prose};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Table,
    Image,
    Float,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Table => "table",
            Kind::Image => "image",
            Kind::Float => "float",
        }
    }
}

/// A table or figure in the text: its kind, byte extent, environment name or resolved file.
#[derive(Clone)]
struct Target {
    kind: Kind,
    start: usize,
    end: usize,
    detail: Option<String>,
    /// A table without a column spec: a math alignment (`align`), whose cells its `&` and `\\\\` make.
    math: bool,
}

thread_local! {
    /// The targets found inside [`scoped`]: one request asks for them once per lens kind.
    static SCOPE: std::cell::RefCell<Option<Option<Vec<Target>>>> = const { std::cell::RefCell::new(None) };
}

/// Runs `f` so every [`targets`] call in it shares one scan, for one request on one document.
pub(super) fn scoped<R>(f: impl FnOnce() -> R) -> R {
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            SCOPE.with(|s| *s.borrow_mut() = None);
        }
    }
    SCOPE.with(|s| *s.borrow_mut() = Some(None));
    let _clear = Clear;
    f()
}

/// Every table and figure of the file at `path` the run met.
fn targets(analysis: &Analysis, doc: &Text, path: &str) -> Vec<Target> {
    if let Some(found) = SCOPE.with(|s| s.borrow().as_ref().and_then(Clone::clone)) {
        return found;
    }
    let found = scan(analysis, doc, path, None);
    SCOPE.with(|s| {
        if let Some(slot) = s.borrow_mut().as_mut() {
            *slot = Some(found.clone());
        }
    });
    found
}

/// With `on`, only those that begin on that line.
fn scan(analysis: &Analysis, doc: &Text, path: &str, on: Option<u32>) -> Vec<Target> {
    let file = super::type_at::file_of(analysis, path);
    let mine = |i: u16| file == Some(i);
    let cfg = &analysis.settings.type_plugins;
    let text = doc.body();
    let at = |line: u32, col: u32| doc.offset(Pos::new(line, col)).or_else(|| doc.offset(Pos::new(line, 1)));
    let mut out: Vec<Target> = Vec::new();
    let mut tables: std::collections::HashMap<String, bool> = Default::default();
    let calls = tabular::Calls::default();
    for (begin, _, name) in crate::queries::query::environments(analysis) {
        if !mine(begin.file) || on.is_some_and(|line| line != begin.line) {
            continue;
        }
        // a float: the `\begin{…}[placement]` of an environment whose code reaches `\@float`
        if cfg.float.enabled && super::handlers::material(analysis, &name) == Some(FLOAT) {
            if let Some(start) = at(begin.line, begin.col).and_then(|o| tabular::extent(text, o, &name)).map(|(s, _)| s)
            {
                let head = start + format!("\\begin{{{name}}}").len();
                let Ok(written) = placement(&text[head..]) else { continue };
                out.push(Target {
                    kind: Kind::Float,
                    start,
                    end: head + written.map_or(0, |(_, n)| n),
                    detail: Some(name),
                    math: false,
                });
            }
            continue;
        }
        if !cfg.table.enabled {
            continue;
        }
        let table = *tables.entry(name.clone()).or_insert_with(|| tabular::is_table(analysis, &name, &calls));
        let Some((start, end)) =
            table.then(|| at(begin.line, begin.col)).flatten().and_then(|o| tabular::extent(text, o, &name))
        else {
            continue;
        };
        // `\@array` alone is no table (amsmath's `equation`): it needs a column spec
        // (`{lr}` after `\begin{tabular}`) or cells or rows in its body (`align`).
        let spec = spec_follows(&text[start..end], &name);
        if !spec && !splits(&text[start..end]) {
            continue;
        }
        out.push(Target { kind: Kind::Table, start, end, detail: Some(name), math: !spec });
    }
    // a figure is a call naming a file the graphics read: the driver reads a file once, so
    // a second call of that name is found by name, not by an occurrence of its own.
    let read: Vec<(&str, Option<&String>)> = (analysis.facts.occurrences.iter())
        .filter(|o| cfg.image.enabled && o.kind == OccKind::Graphics && mine(o.span.file))
        .map(|o| (o.key.as_str(), o.detail.as_ref()))
        .collect();
    let calls: Vec<usize> = match read.is_empty() {
        true => Vec::new(),
        false => figure_calls(text, &analysis.settings.lints.early.graphics)
            .filter(|&at| on.is_none_or(|line| doc.pos(at).line == line))
            .collect(),
    };
    let ran = file.filter(|_| !calls.is_empty()).map(|f| super::type_at::ran(analysis, doc, f)).unwrap_or_default();
    for start in calls.into_iter().filter(|at| ran.contains(at)) {
        let Some((img, len)) = graphic::parse(&text[start..], None) else { continue };
        let name = img.file.trim();
        let Some((_, detail)) =
            read.iter().find(|(k, _)| *k == name || k.rsplit_once('.').is_some_and(|(stem, _)| stem == name))
        else {
            continue;
        };
        out.push(Target { kind: Kind::Image, start, end: start + len, detail: detail.cloned(), math: false });
    }
    out.sort_by_key(|t| (t.start, t.end));
    out.dedup_by_key(|t| t.start);
    out
}

/// Where a graphics command of `names` is called (`lints.early.graphics`).
fn figure_calls<'a>(text: &'a str, names: &'a [String]) -> impl Iterator<Item = usize> + 'a {
    let named = |at: usize| {
        let rest = &text[at + 1..];
        let len = rest.find(|c: char| !(c.is_ascii_alphabetic() || c == '@')).unwrap_or(rest.len());
        names.iter().any(|n| n == &rest[..len])
    };
    text.match_indices('\\').map(|(at, _)| at).filter(move |&at| named(at))
}

/// Whether `\begin{name}` at the start of `env` is followed on its line by a braced column spec
/// (after an optional `[…]`). A line break ends the head: `align`'s first cell may open with a group.
/// A count (`alignat{2}`) is no spec.
fn spec_follows(env: &str, name: &str) -> bool {
    let blank = |s: &str| s.trim_start_matches([' ', '\t']).to_owned();
    let rest = blank(env.get(format!("\\begin{{{name}}}").len()..).unwrap_or_default());
    let rest = match rest.strip_prefix('[') {
        Some(r) => blank(r.split_once(']').map_or("", |(_, r)| r)),
        None => rest,
    };
    let arg = rest.strip_prefix('{').and_then(|r| r.split_once('}'));
    arg.is_some_and(|(a, _)| a.is_empty() || !a.chars().all(|c| c.is_ascii_digit()))
}

/// Whether environment text `env` holds `&` or `\\` of its own, outside nested environments and comments.
fn splits(env: &str) -> bool {
    let (b, mut depth, mut i) = (env.as_bytes(), 0usize, 0);
    while i < b.len() {
        match b[i] {
            b'%' => i = env[i..].find('\n').map_or(b.len(), |n| i + n),
            b'\\' if env[i..].starts_with("\\begin{") => depth += 1,
            b'\\' if env[i..].starts_with("\\end{") => depth = depth.saturating_sub(1),
            b'\\' if depth == 1 && b.get(i + 1) == Some(&b'\\') => return true,
            b'\\' => i += 1,
            b'&' if depth == 1 => return true,
            _ => {}
        }
        i += 1;
    }
    false
}

fn lsp_range(doc: &Text, start: usize, end: usize) -> Range {
    Range::new(to_lsp(doc, doc.pos(start)), to_lsp(doc, doc.pos(end)))
}

fn open_command(t: &Target, uri: &str, at: Position) -> Command {
    let title = match t.kind {
        Kind::Table if t.math => "Edit alignment…",
        Kind::Table => "Edit table…",
        Kind::Image => "Edit image…",
        Kind::Float => "Edit placement…",
    };
    Cmd::OpenDialog.command(title, vec![json!({ "uri": uri, "position": at })])
}

/// A code lens above each table or figure of `kind`: the dialog's entry.
pub(super) fn lenses(analysis: &Analysis, doc: &Text, path: &str, kind: Kind) -> Vec<CodeLens> {
    let uri = super::handlers::path_uri(path);
    let uri = uri.as_str();
    targets(analysis, doc, path)
        .into_iter()
        .filter(|t| t.kind == kind)
        .map(|t| {
            let range = lsp_range(doc, t.start, t.start);
            CodeLens { range, command: Some(open_command(&t, uri, range.start)), data: None }
        })
        .collect()
}

/// The innermost table or figure around `pos`. One ending at `pos` is left, so the tabular after
/// `\begin{table}[h]` is the one its lens opens.
fn target_at(analysis: &Analysis, doc: &Text, path: &str, pos: Position) -> Option<Target> {
    let at = doc.offset(to_pos(doc, pos))?;
    targets(analysis, doc, path).into_iter().filter(|t| t.start <= at && at < t.end).min_by_key(|t| t.end - t.start)
}

/// A hover's link to the dialog, on the first line of a table or figure.
pub fn hover_link(analysis: &Analysis, doc: &Text, path: &str, uri: &str, pos: Position) -> Option<String> {
    let place = to_pos(doc, pos);
    let at = doc.offset(place)?;
    // the innermost around the caret begins on its line where any does
    let t = (scan(analysis, doc, path, Some(place.line)).into_iter())
        .filter(|t| t.start <= at && at < t.end && doc.pos(t.start).line == place.line)
        .min_by_key(|t| t.end - t.start)?;
    let c = open_command(&t, uri, to_lsp(doc, doc.pos(t.start)));
    let tip = format!("Open the {} dialog", t.kind.name());
    let link = Cmd::OpenDialog.link_tip(&c.title, c.arguments.unwrap_or_default(), &tip);
    Some(match t.kind {
        Kind::Float => format!("{}\n\n{link}", float_card(analysis, doc, uri, &t)),
        _ => link,
    })
}

/// [`super::handlers::material`]'s index of a float.
pub(super) const FLOAT: usize = 3;

/// The placement `[…]` at the start of `s` and the bytes up to its `]`. `Err` for brackets with
/// more than `\@xfloat`'s letters (latex.ltx), a key list like tcolorbox's `[title=Hi]`.
fn placement(s: &str) -> Result<Option<(String, usize)>, ()> {
    let lead = s.len() - s.trim_start().len();
    let Some(rest) = s[lead..].strip_prefix('[') else { return Ok(None) };
    let close = rest.find(']').ok_or(())?;
    let spec = &rest[..close];
    match spec.chars().all(|c| "htbpH! ".contains(c)) {
        true => Ok(Some((spec.to_string(), lead + close + 2))),
        false => Err(()),
    }
}

/// The placement letters `\@xfloat` tests (latex.ltx) and what each lets LaTeX do. `H` appears when
/// the run defined float.sty's `\@float@HH`. A seed table: the meanings are prose, not run data.
pub(super) fn letters(analysis: &Analysis) -> Vec<(char, &'static str)> {
    let mut out = vec![
        ('h', "here, where it stands, if it fits there (a lone `h` becomes `ht`)"),
        ('t', "at the top of a page, at most `topnumber` floats taking at most `\\topfraction` of it"),
        ('b', "at the bottom of a page, at most `bottomnumber` floats taking at most `\\bottomfraction`"),
        ('p', "on a page of floats only, which they fill to at least `\\floatpagefraction`"),
        ('!', "ignore the limits above for this float, once"),
    ];
    if analysis
        .interner
        .lookup("@float@HH")
        .is_some_and(|s| !matches!(analysis.env.meaning(s), crate::engine::tex::Meaning::Undefined))
    {
        out.push(('H', "exactly here, never floating (float package). No other letter with it"));
    }
    out
}

/// Why the letters' order is lost: `\@xfloat` (latex.ltx) adds one bit per letter to the float's count.
const ORDER: &str = "The order of the letters does not matter: `\\@xfloat` (latex.ltx, source2e) turns each into a bit, and LaTeX always tries here, top, bottom, then a float page.";

/// The placement card: a toggle per letter (a link writing the brackets with it switched), what
/// each does, and the limits `\@xfloat` weighed when the run ended.
fn float_card(analysis: &Analysis, doc: &Text, uri: &str, t: &Target) -> String {
    let env = t.detail.as_deref().unwrap_or("float");
    let head = t.start + format!("\\begin{{{env}}}").len();
    let written = placement(&doc.body()[head..t.end]).ok().flatten();
    let spec = written.as_ref().map(|(p, _)| p.trim().to_string()).filter(|s| !s.is_empty() && s != "!");
    let default = crate::linter::shared::macro_text(analysis, &format!("fps@{env}"));
    let shown = spec.clone().or(default.clone()).unwrap_or_default();
    // the brackets, or the place they go
    let rest = &doc.body()[head..];
    let from = if written.is_some() { head + rest.len() - rest.trim_start().len() } else { t.end };
    let range = lsp_range(doc, from, t.end);
    let known = letters(analysis);
    let mut md = match (&spec, &default) {
        (Some(s), _) => format!("### Placement {}: LaTeX may put this {}\n\n", code(&format!("[{s}]")), prose(env)),
        (_, Some(d)) => format!(
            "### Placement: this {} takes the default {} ({})\n\n",
            prose(env),
            code(d),
            code(&format!("\\fps@{env}"))
        ),
        _ => format!("### Placement: LaTeX may put this {}\n\n", prose(env)),
    };
    // one line per letter: the checkmark switches it, then what it means
    for (c, what) in &known {
        let on = shown.contains(*c);
        let next = toggled(&shown, *c);
        let text = if next.is_empty() { String::new() } else { format!("[{next}]") };
        let args = vec![json!(uri), json!(range), json!(text), Json::Null];
        let (mark, state) = if on { ("✓", "**on**") } else { ("○", "off") };
        md.push_str(&format!("- {} {state}: {what}\n", Cmd::ApplyEdit.link(&format!("{mark} `{c}`"), args)));
    }
    for c in shown.chars().filter(|c| !known.iter().any(|(k, _)| k == c)) {
        md.push_str(&format!("- {}: unknown. LaTeX reports an error and uses `p`\n", code(&c.to_string())));
    }
    md.push_str(&format!("\n{ORDER}\n"));
    if let Some(limits) = limits(analysis) {
        md.push_str(&format!("\n{limits}"));
    }
    md
}

/// `spec` with `c` switched: `H` stands alone (float.sty).
fn toggled(spec: &str, c: char) -> String {
    match (spec.contains(c), c) {
        (true, _) => spec.replace(c, ""),
        (false, 'H') => "H".into(),
        (false, _) => format!("{}{c}", spec.replace('H', "")),
    }
}

/// The counters and fractions `\@xfloat` and the output routine weigh, as the run ended (latex.ltx).
fn limits(analysis: &Analysis) -> Option<String> {
    let count = |n: &str| {
        super::plugins::register_value(analysis, &format!("c@{n}")).filter(|v| v.lo == v.hi).map(|v| v.lo.to_string())
    };
    let frac = |n: &str| crate::linter::shared::macro_text(analysis, n);
    let cells: Vec<(String, String)> = [
        ("topnumber", count("topnumber")),
        ("\\topfraction", frac("topfraction")),
        ("bottomnumber", count("bottomnumber")),
        ("\\bottomfraction", frac("bottomfraction")),
        ("totalnumber", count("totalnumber")),
        ("\\textfraction", frac("textfraction")),
        ("\\floatpagefraction", frac("floatpagefraction")),
    ]
    .into_iter()
    .filter_map(|(n, v)| Some((format!("`{n}`"), v?)))
    .collect();
    if cells.is_empty() {
        return None;
    }
    let line: Vec<String> = cells.iter().map(|(n, v)| format!("{n} {}", prose(v))).collect();
    Some(format!("Limits as the run ended: {}\n", line.join(" · ")))
}

/// Placement letters to complete inside a float's `[…]` at the cursor, `]` typed or not.
pub fn float_completion(
    analysis: &Analysis,
    doc: &Text,
    path: &str,
    pos: Pos,
) -> Option<Vec<lsp_types::CompletionItem>> {
    let at = doc.offset(pos)?;
    let body = doc.body();
    let t = targets(analysis, doc, path).into_iter().rev().find(|t| t.kind == Kind::Float && t.start <= at)?;
    let head = t.start + format!("\\begin{{{}}}", t.detail.as_deref()?).len();
    let open = head + body[head..].find('[').filter(|&k| body[head..head + k].trim().is_empty())? + 1;
    let known = letters(analysis);
    let written = body[open..].split(|c: char| !known.iter().any(|(k, _)| *k == c)).next().unwrap_or_default();
    if at < open || at > open + written.len() {
        return None;
    }
    let range = lsp_range(doc, at, at);
    Some(
        known
            .into_iter()
            .filter(|(c, _)| !written.contains(*c))
            .enumerate()
            .map(|(k, (c, what))| lsp_types::CompletionItem {
                label: c.to_string(),
                kind: Some(lsp_types::CompletionItemKind::ENUM_MEMBER),
                detail: Some(what.replace('`', "")),
                documentation: Some(lsp_types::Documentation::MarkupContent(lsp_types::MarkupContent {
                    kind: lsp_types::MarkupKind::Markdown,
                    value: format!("`{c}`: {what}\n\n{ORDER}"),
                })),
                sort_text: Some(format!("{k}")),
                text_edit: Some(lsp_types::CompletionTextEdit::Edit(lsp_types::TextEdit::new(range, c.to_string()))),
                ..Default::default()
            })
            .collect(),
    )
}

/// The packages the run loaded: the dialog offers what they allow (booktabs' rules, siunitx's columns).
fn context(analysis: &Analysis) -> Json {
    let loaded: std::collections::BTreeSet<&str> =
        (analysis.facts.loads.iter()).filter(|l| l.kind.is_package()).map(|l| l.name.as_str()).collect();
    json!({ "loaded": loaded })
}

/// The figure's natural size in bp, as the engine reads the file.
fn natural(file: Option<&str>, page: i64) -> Option<[f64; 2]> {
    let path = std::path::PathBuf::from(file?);
    let bytes = crate::project::overlay::read_bytes(&path).ok()?;
    let (w, h) = natural_sp(&bytes, page)?;
    let bp = |sp: i64| sp as f64 / 65536.0 * 72.0 / 72.27;
    Some([bp(w), bp(h)])
}

/// The size in sp of a figure, by what the file is, not by its name.
fn natural_sp(bytes: &[u8], page: i64) -> Option<(i64, i64)> {
    use crate::engine::pdfbox::{eps_page_size, page_box, raster_size};
    if bytes.starts_with(b"%PDF") {
        page_box(bytes, "crop", page)
    } else if bytes.starts_with(b"%!") || bytes.starts_with(b"\xC5\xD0\xD3\xC6") {
        eps_page_size(bytes)
    } else {
        raster_size(bytes, 72)
    }
}

fn page(img: &graphic::Image) -> i64 {
    img.keys.iter().find(|(k, _)| k == "page").and_then(|(_, v)| v.trim().parse().ok()).unwrap_or(1)
}

/// The figures of the file: each call's byte extent and the file the run read for it.
pub(super) fn figures(analysis: &Analysis, doc: &Text, path: &str) -> Vec<(usize, usize, String)> {
    let figure = |t: Target| (t.kind == Kind::Image).then(|| (t.start, t.end, t.detail.unwrap_or_default()));
    targets(analysis, doc, path).into_iter().filter_map(figure).collect()
}

/// The tables of the file: where each `\begin` stands and its environment.
pub(super) fn tables(analysis: &Analysis, doc: &Text, path: &str) -> Vec<(usize, String)> {
    let table = |t: Target| (t.kind == Kind::Table).then(|| (t.start, t.detail.unwrap_or_default()));
    targets(analysis, doc, path).into_iter().filter_map(table).collect()
}

/// The dialog of the table or figure at `pos`: `{kind, range, state, context}`.
pub fn dialog(analysis: &Analysis, doc: &Text, path: &str, pos: Position) -> Option<Json> {
    let t = target_at(analysis, doc, path, pos)?;
    let text = &doc.body()[t.start..t.end];
    let state = match t.kind {
        Kind::Table => serde_json::to_value(tabular::parse_with(text, &spec_key(analysis))?).ok()?,
        Kind::Image => {
            let (img, _) = graphic::parse(text, None)?;
            let natural = natural(t.detail.as_deref(), page(&img));
            serde_json::to_value(graphic::parse(text, natural)?.0).ok()?
        }
        Kind::Float => {
            let env = t.detail.clone()?;
            let head = format!("\\begin{{{env}}}").len();
            json!({ "env": env, "spec": placement(&text[head..]).ok().flatten().map(|(p, _)| p) })
        }
    };
    let mut ctx = context(analysis);
    if t.kind == Kind::Table {
        // a math alignment: the dialog is titled like its lens
        ctx["math"] = json!(t.math);
    }
    if t.kind == Kind::Image {
        ctx["path"] = json!(t.detail);
        // the graphics driver the run loaded, and whether it reads `decodearray` (it sets `\Gin@decode`)
        ctx["driver"] = json!(crate::linter::shared::macro_text(analysis, "Gin@driver"));
        ctx["decode"] = json!(crate::linter::shared::macro_text(analysis, "Gin@decode").is_some());
        // graphicx's `alt` key, where the run defines it (latex-lab, recent graphicx), and whether tagging reads it
        ctx["alt"] = json!(analysis.defined("KV@Gin@alt"));
        ctx["tagging"] = json!(crate::analysis::tagging::of(analysis).is_some_and(|t| t.active() != Some(false)));
    }
    if t.kind == Kind::Float {
        let env = t.detail.as_deref().unwrap_or_default();
        ctx["letters"] =
            json!(letters(analysis).iter().map(|(c, what)| json!([c.to_string(), what])).collect::<Vec<_>>());
        ctx["order"] = json!(ORDER);
        ctx["default"] = json!(crate::linter::shared::macro_text(analysis, &format!("fps@{env}")));
    }
    Some(json!({ "kind": t.kind.name(), "range": lsp_range(doc, t.start, t.end), "state": state, "context": ctx }))
}

/// Each table's lines and widths a view may drag (`satex/dialogApply`, kind `columns`): each
/// column's width and the table's own (`tabularx`'s) as text to rewrite, plus `\linewidth` and the
/// column paddings in pt when the run ended with one value each.
pub fn widths(analysis: &Analysis, doc: &Text, path: &str) -> Json {
    let text = doc.body();
    let line = |o: usize| text[..o].matches('\n').count() + 1;
    let tables = targets(analysis, doc, path).into_iter().filter(|t| t.kind == Kind::Table).filter_map(|t| {
        let (width, cols) = tabular::widths(&text[t.start..t.end])?;
        let node = |(a, b): tabular::Span| snapshot::text(doc, t.start + a, t.start + b);
        // `spec`: the letter with its width, what a change of alignment rewrites
        let cols: Vec<Json> = cols
            .into_iter()
            .map(|(c, at, spec)| json!({ "align": c.align, "width": c.arg, "node": at.map(node), "spec": node(spec) }))
            .collect();
        Some(json!({ "env": t.detail, "lines": [line(t.start), line(t.end)], "width": width.map(node), "cols": cols }))
    });
    let pt = |name: &str| {
        super::plugins::register_value(analysis, name).filter(|w| w.lo == w.hi).map(|w| w.lo as f64 / 65536.0)
    };
    // the column padding as the run ended (array's `\tabcolsep`, `\arraycolsep`)
    let seps = json!({ "tabcolsep": pt("tabcolsep"), "arraycolsep": pt("arraycolsep") });
    json!({ "tables": tables.collect::<Vec<_>>(), "linewidth": pt("linewidth"), "seps": seps })
}

/// What the table dialog writes beyond the kernel, with its package: the installation's provider
/// wins, this name is the fallback where the index is missing (the browser). A conversion or merge
/// never writes a command nothing loads.
const WRITES: [(&str, &str); 11] = [
    ("toprule", "booktabs"),
    ("midrule", "booktabs"),
    ("bottomrule", "booktabs"),
    ("cmidrule", "booktabs"),
    ("multirow", "multirow"),
    ("cellcolor", "colortbl"),
    ("rowcolor", "colortbl"),
    ("tabularx", "tabularx"),
    ("longtable", "longtable"),
    ("tblr", "tabularray"),
    ("longtblr", "tabularray"),
];

/// The package a command or environment the written table uses needs that the run lacks.
fn writes(analysis: &Analysis, t: &tabular::Table, emitted: &str) -> Option<Package> {
    let uses = |name: &str| {
        let cs = format!("\\{name}");
        t.env == name
            || emitted
                .match_indices(&cs)
                .any(|(at, _)| !emitted[at + cs.len()..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '@'))
    };
    let (name, hint) = WRITES.iter().find(|(name, _)| uses(name) && !analysis.defined(name))?;
    let name = crate::linter::shared::provider(analysis, name).unwrap_or_else(|| hint.to_string());
    Some(Package { name, options: String::new() })
}

/// The package a table's columns need that the run lacks: a letter (or `>`, `<`) that neither
/// `\@testpach` tests nor a `\newcolumntype` made. The column's hint, else the provider of `\@testpach`.
fn columns(analysis: &Analysis, t: &tabular::Table) -> Option<Package> {
    let pach = analysis.interner.lookup("@testpach").map(|s| match analysis.env.meaning(s) {
        crate::engine::tex::Meaning::Macro(m) => {
            crate::engine::tex::detokenize(&m.replacement_text, &analysis.interner)
        }
        _ => String::new(),
    });
    let tested = |c: char| {
        [format!("#1{c}"), format!("\\@nextchar {c}")].iter().any(|t| pach.as_ref().is_some_and(|p| p.contains(t)))
    };
    let lacks = |c: char| !tested(c) && !analysis.defined(&format!("NC@find@{c}"));
    let wants = |c: &&tabular::Col| {
        c.align.chars().next().is_some_and(lacks)
            || (!c.pre.is_empty() && lacks('>'))
            || (!c.post.is_empty() && lacks('<'))
    };
    t.cols.iter().find(wants)?;
    let name = (t.cols.iter().filter(wants).find_map(|c| c.package.clone()))
        .or_else(|| crate::linter::shared::provider(analysis, "@testpach"))?;
    Some(Package { name, options: String::new() })
}

/// Whether a table spec's first item is a key of the family holding `colspec` (tabularray's inner spec),
/// per the l3keys the run defined: `{hlines}` is a key list, `{lcr}` a column spec.
fn spec_key(analysis: &Analysis) -> impl Fn(&str) -> bool + use<> {
    let paths: Vec<String> = (0..analysis.interner.len() as u32)
        .filter_map(|i| {
            analysis.interner.name(crate::engine::tex::Sym(i)).strip_prefix("key code > ").map(str::to_string)
        })
        .collect();
    let families: std::collections::BTreeSet<&str> = paths.iter().filter_map(|p| p.strip_suffix("/colspec")).collect();
    let names: std::collections::BTreeSet<String> = (paths.iter())
        .filter_map(|p| p.rsplit_once('/').filter(|(f, _)| families.contains(f)).map(|(_, k)| k.to_string()))
        .collect();
    move |k: &str| names.contains(k)
}

/// Tabularray libraries a written table needs but the run did not load (`\UseTblrLibrary{booktabs}`).
/// They join the file's `\UseTblrLibrary` call, else a new one after `\usepackage{tabularray}` or at
/// `\begin{document}`; a note where the file has no preamble.
fn libraries(analysis: &Analysis, doc: &Text, libs: &[&str], notes: &mut Vec<String>) -> Vec<snapshot::Node> {
    let cmd = "UseTblrLibrary";
    let loaded: Vec<String> = (analysis.facts.expansions.iter())
        .filter(|e| analysis.interner.name(e.name) == cmd)
        .filter_map(|e| e.arguments.first())
        .flat_map(|a| {
            crate::engine::tex::detokenize(a, &analysis.interner)
                .split(',')
                .map(|l| l.trim().to_string())
                .collect::<Vec<_>>()
        })
        .collect();
    let wanted: Vec<&str> = libs.iter().copied().filter(|l| !loaded.iter().any(|x| x == l)).collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let text = doc.body();
    let code = |at: usize| {
        super::handlers::uncommented(&text[text[..at].rfind('\n').map_or(0, |n| n + 1)..at]).len()
            == at - text[..at].rfind('\n').map_or(0, |n| n + 1)
    };
    // one line loads them all: a written call takes the new ones
    if let Some((at, _)) = text.match_indices(&format!("\\{cmd}{{")).find(|(at, _)| code(*at))
        && let Some(mut n) = snapshot::read(doc, at, &[], false)
        && let Some(arg) = n.args.iter_mut().find(|a| a.open == '{')
    {
        arg.text =
            std::iter::once(arg.text.trim()).chain(wanted).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(",");
        return vec![n];
    }
    let begin = text.match_indices("\\begin{document}").find(|(at, _)| code(*at)).map(|(at, _)| at);
    let line_end = |at: usize| text[at..].find('\n').map_or(text.len(), |n| at + n + 1);
    let after_load = text
        .match_indices("{tabularray}")
        .find(|(at, _)| code(*at) && begin.is_none_or(|b| *at < b))
        .map(|(at, _)| line_end(at));
    let Some(at) = after_load.or(begin.map(|b| text[..b].rfind('\n').map_or(0, |n| n + 1))) else {
        notes.push(format!("needs \\{cmd}{{{}}} in the preamble", wanted.join(",")));
        return Vec::new();
    };
    let mut n = snapshot::Node::call(cmd, &[&wanted.join(",")], super::handlers::to_lsp(doc, doc.pos(at)));
    n.package = Some(Package { name: "tabularray".into(), options: String::new() });
    vec![n]
}

/// The edits a dialog's `state` makes to the text in `range`, via the snapshot printer: `{edits, notes,
/// text}` (`text`: the range as written then). With `op` (`booktabs`, `siunitx`) the table is rewritten
/// first, and its new `state` returned.
pub fn apply(
    analysis: &Analysis,
    doc: &Text,
    file: Option<crate::engine::tex::FileId>,
    kind: &str,
    range: Range,
    state: &Json,
    op: Option<&str>,
) -> Result<Json, String> {
    let (start, end) = (
        doc.offset(to_pos(doc, range.start)).ok_or("range outside the text")?,
        doc.offset(to_pos(doc, range.end)).ok_or("range outside the text")?,
    );
    let written = |keyed: &[usize], options| snapshot::read(doc, start, keyed, options).ok_or("no call here");
    let mut notes = Vec::new();
    let mut more: Vec<snapshot::Node> = Vec::new();
    let (node, table) = match kind {
        "table" => {
            let mut t: tabular::Table = serde_json::from_value(state.clone()).map_err(|e| e.to_string())?;
            match op {
                Some("booktabs") => tabular::booktabs(&mut t),
                Some("siunitx") if t.inner.is_some() => {
                    return Err("S columns in a tblr need \\UseTblrLibrary{siunitx}: not written here".into());
                }
                Some("siunitx") if !tabular::siunitx(&mut t) => return Err("no column holds only numbers".into()),
                Some("tblr") => t = tblr::to_tblr(&t)?,
                Some("tabular") => t = tblr::to_tabular(&t)?,
                _ => {}
            }
            let mut switched = false;
            // a tabularray table's columns and cells are tabularray's to read
            if t.inner.is_none() {
                // an S column's text cells braced, however the column became S
                tabular::protect_s(&mut t);
                switched = tabular::to_tabularx(&mut t);
            }
            if switched {
                notes.push("X columns: written as tabularx, \\linewidth wide".to_string());
            }
            let emitted = tabular::emit(&t);
            let mut n = snapshot::retarget(&written(&[], false)?, &emitted).ok_or("no table here")?;
            let own = if t.inner.is_none() { columns(analysis, &t) } else { None };
            n.package = own.or_else(|| writes(analysis, &t, &emitted));
            let libs = if t.inner.is_some() { tblr::libraries(&t) } else { Vec::new() };
            more = libraries(analysis, doc, &libs, &mut notes);
            (n, (switched || op.is_some()).then_some(t))
        }
        "image" => {
            let img: graphic::Image = serde_json::from_value(state.clone()).map_err(|e| e.to_string())?;
            let texts = [Some(&img.file), img.width.as_ref(), img.height.as_ref(), img.alt.as_ref()];
            if let Some(t) = texts.into_iter().flatten().find(|t| !super::writing::balanced(t)) {
                return Err(format!("the braces {{ }} do not match: {t}"));
            }
            let mut n = written(&[0], true)?;
            let was = n.args[0].keys.clone().unwrap_or_default();
            // a key written `key=` stays so while its value stays empty
            let set = |(key, v): (String, String)| {
                let value = (!v.is_empty() || was.iter().any(|w| w.key == key && w.value.is_some())).then_some(v);
                Key { key, value }
            };
            n.args[0].keys = Some(graphic::options(&img).into_iter().map(set).collect());
            if let Some(file) = n.args.iter_mut().find(|a| a.open == '{') {
                file.text = img.file;
            }
            (n, None)
        }
        "float" => {
            let spec = state["spec"].as_str().unwrap_or_default().trim();
            let known: Vec<char> = letters(analysis).iter().map(|(c, _)| *c).collect();
            if let Some(c) = spec.chars().find(|c| !known.contains(c)) {
                return Err(format!("`{c}` is no placement here: {}", known.iter().collect::<String>()));
            }
            let mut n = written(&[], false)?;
            match n.args.first_mut().filter(|a| a.open == '[') {
                Some(a) => a.text = spec.into(),
                None => n.args.insert(0, Arg::text('[', spec)),
            }
            (n, None)
        }
        k => return Err(format!("no dialog `{k}`")),
    };
    let nodes: Vec<snapshot::Node> = std::iter::once(node).chain(more).collect();
    let (edits, more, roots) = snapshot::printed(analysis, doc, file, &nodes)?;
    notes.extend(more);
    let text = snapshot::reads(doc.body(), start, end, &edits);
    let edits = snapshot::lsp_edits(doc, edits);
    let state = table.map(|t| serde_json::to_value(t).unwrap_or_default());
    Ok(json!({ "edits": edits, "notes": notes, "roots": roots, "state": state, "text": text }))
}

/// Code actions on the tables and figures `range` touches: open the dialog,
/// and what a client without dialogs can do at once.
pub fn actions(analysis: &Analysis, doc: &Text, path: &str, uri: &str, range: Range) -> Vec<Json> {
    let (Some(a), Some(b)) = (doc.offset(to_pos(doc, range.start)), doc.offset(to_pos(doc, range.end))) else {
        return Vec::new();
    };
    let (mut out, mut refused) = (Vec::new(), Vec::new());
    if analysis.plugins.kernel.is_experimental() {
        out.extend(super::context::describe(analysis, doc, uri, a, b));
    }
    for t in targets(analysis, doc, path).into_iter().filter(|t| t.start <= b && a <= t.end) {
        let at = to_lsp(doc, doc.pos(t.start));
        let cmd = open_command(&t, uri, at);
        out.push(json!({ "title": cmd.title, "kind": "refactor", "command": cmd }));
        let text = &doc.body()[t.start..t.end];
        let r = lsp_range(doc, t.start, t.end);
        let mut edit = |title: &str, state: Json, kind: &str| {
            if let Ok(e) = apply(analysis, doc, super::type_at::file_of(analysis, path), kind, r, &state, None) {
                let notes: Vec<String> = e["notes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|n| n.as_str().map(str::to_string))
                    .collect();
                let title = match notes.is_empty() {
                    true => title.to_string(),
                    false => format!("{title} ({})", notes.join(", ")),
                };
                out.push(
                    json!({ "title": title, "kind": "refactor.rewrite", "edit": { "changes": { uri: e["edits"] } } }),
                );
            }
        };
        match t.kind {
            Kind::Table => {
                let Some(table) = tabular::parse_with(text, &spec_key(analysis)) else { continue };
                // the other table form: written, or refused with the reason (LSP's `disabled`)
                let other = tblr::other_form(&table.env);
                let (title, conv): (&str, tblr::Conversion) = match other {
                    Some("tblr" | "longtblr") => ("Convert table to tabularray (tblr)", tblr::to_tblr),
                    _ => ("Convert table to tabular", tblr::to_tabular),
                };
                match conv(&table) {
                    Ok(c) => edit(title, serde_json::to_value(&c).unwrap_or_default(), "table"),
                    Err(why) if other.is_some() => refused
                        .push(json!({ "title": title, "kind": "refactor.rewrite", "disabled": { "reason": why } })),
                    Err(_) => {}
                }
                let mut b = table.clone();
                tabular::booktabs(&mut b);
                if b != table {
                    edit("Convert table to booktabs", serde_json::to_value(&b).unwrap_or_default(), "table");
                }
                let mut s = table.clone();
                if tabular::siunitx(&mut s) {
                    edit("Align numbers with siunitx S columns", serde_json::to_value(&s).unwrap_or_default(), "table");
                }
            }
            Kind::Float => {}
            Kind::Image => {
                let Some((img, _)) = graphic::parse(text, None) else { continue };
                let mut r = img.clone();
                r.angle = Some((img.angle.unwrap_or(0.0) + 90.0) % 360.0);
                edit("Rotate image by 90°", serde_json::to_value(&r).unwrap_or_default(), "image");
                if img.width.as_deref() != Some("\\linewidth") {
                    let mut w = img.clone();
                    (w.width, w.height, w.scale) = (Some("\\linewidth".into()), None, None);
                    edit("Fit image to the line width", serde_json::to_value(&w).unwrap_or_default(), "image");
                }
            }
        }
    }
    out.extend(refused);
    out
}

#[cfg(test)]
mod spec_tests {
    use super::spec_follows;

    /// A column spec stands on the `\begin` line, a count is no spec. Pins that `\begin{alignat}{2}`
    /// and an `align` whose next line opens with a group are no tables ('Edit table' on a math alignment).
    #[test]
    fn a_spec_is_a_braced_argument_on_the_begin_line() {
        for (env, name, want) in [
            ("\\begin{tabular}{lc}\nx\\end{tabular}", "tabular", true),
            ("\\begin{tabular}[t] {lc}", "tabular", true),
            ("\\begin{tabularx}{\\linewidth}{lX}", "tabularx", true),
            ("\\begin{alignat}{2}\na&b", "alignat", false),
            ("\\begin{align}\n  {a} &= b", "align", false),
            ("\\begin{align}\na &= b", "align", false),
        ] {
            assert_eq!(spec_follows(env, name), want, "{env}");
        }
    }
}
