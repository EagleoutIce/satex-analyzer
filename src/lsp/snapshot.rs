//! Snapshots: a source region read losslessly into calls, key lists, environments and text, and
//! the one printer every widget writes through. A view edits a snapshot's values; the printer
//! turns it into minimal edits: untouched bytes stay, a key list keeps its order and style, new
//! nodes print in one canonical form, and the packages they need are loaded.

use lsp_types::{Position, Range};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use super::handlers::to_pos;
use super::plugins::{call_at, ensure_package, item_cut, lines_of, span, unbraced};
use crate::analysis::machine::Analysis;
use crate::text::Text;

/// A key list's item: `key=value`, or a bare `key` (value `None`). The value is unbraced.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Key {
    pub key: String,
    #[serde(default)]
    pub value: Option<String>,
}

/// An argument: its delimiter, its inner bytes in the node's `text` (none: not written), and
/// its content, a key list or text; `drop` removes it with its delimiters.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Arg {
    pub open: char,
    #[serde(default)]
    pub inner: Option<(usize, usize)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<Vec<Key>>,
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub drop: bool,
    /// A `.bib` entry's fields written bare: a number, a constant or a `#` concatenation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bare: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Call,
    Env,
    Text,
    /// A `.bib` entry: its type the name, its key the first argument, its fields the second.
    Entry,
}

/// The package a new node needs when the run does not define it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Package {
    pub name: String,
    #[serde(default)]
    pub options: String,
}

/// A call, an environment or text as written (`range`, `text`), or new (`at`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Node {
    pub kind: Kind,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub star: bool,
    #[serde(default)]
    pub args: Vec<Arg>,
    /// An environment's body, a text node's text.
    #[serde(default)]
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_at: Option<(usize, usize)>,
    #[serde(default)]
    pub range: Option<Range>,
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Position>,
    /// A new node ends its line.
    #[serde(default)]
    pub line: bool,
    #[serde(default)]
    pub drop: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<Package>,
}

impl Node {
    /// A new call at `at`, on a line of its own.
    pub fn new_call(name: &str, args: Vec<Arg>, at: Position) -> Node {
        Node { name: name.into(), args, at: Some(at), line: true, ..Node::default() }
    }
    /// A new call whose required arguments hold `texts`.
    pub fn call(name: &str, texts: &[&str], at: Position) -> Node {
        Node::new_call(name, texts.iter().map(|t| Arg::text('{', t)).collect(), at)
    }
}

impl Arg {
    pub fn keys(open: char, keys: Vec<Key>) -> Arg {
        Arg { open, keys: Some(keys), ..Arg::default() }
    }
    pub fn text(open: char, text: &str) -> Arg {
        Arg { open, text: text.into(), ..Arg::default() }
    }
    fn empty(&self) -> bool {
        self.keys.as_ref().map_or(self.text.is_empty(), Vec::is_empty)
    }
}

/// An item of a key list as written: its bytes (comments and spaces around left out), its key's end, its value's bytes.
struct Item {
    from: usize,
    to: usize,
    key_end: usize,
    value: Option<(usize, usize)>,
}

/// The items of the key list `text[list]`: split at top-level commas, comments skipped.
fn items(text: &str, list: std::ops::Range<usize>, bib: bool) -> Vec<Item> {
    let trim = |s: usize, e: usize| {
        let v = &text[s..e];
        (s + v.len() - v.trim_start().len(), s + v.trim_end().len())
    };
    let (mut out, mut depth, mut i) = (Vec::new(), 0i32, list.start);
    // the item's first code byte, the end of its last, its first top-level `=`
    let (mut first, mut end, mut eq): (Option<usize>, usize, Option<usize>) = (None, 0, None);
    // a `.bib` value in quotes: commas inside it split nothing, `%` comments nothing
    let mut quoted = false;
    loop {
        let c = text.as_bytes().get(i).copied().filter(|_| i < list.end);
        if c.is_none() || (c == Some(b',') && depth == 0 && !quoted) {
            if let Some(from) = first.take() {
                let key_end = trim(from, eq.unwrap_or(end)).1;
                out.push(Item { from, to: end, key_end, value: eq.map(|q| trim(q + 1, end)) });
            }
            eq = None;
            if c.is_none() {
                return out;
            }
            i += 1;
            continue;
        }
        let c = c.unwrap_or_default();
        match c {
            b'%' if !bib => {
                i = text[i..list.end].find('\n').map_or(list.end, |k| i + k);
                continue;
            }
            b'"' if bib && depth == 0 => quoted = !quoted,
            _ if c.is_ascii_whitespace() => {
                i += 1;
                continue;
            }
            b'{' => depth += 1,
            b'}' => depth -= 1,
            b'=' if depth == 0 && eq.is_none() => eq = Some(i),
            _ => {}
        }
        first.get_or_insert(i);
        let len = |at: usize| text[at..].chars().next().map_or(1, char::len_utf8);
        i += if c == b'\\' && i + 1 < list.end { 1 + len(i + 1) } else { len(i) };
        end = i;
    }
}

/// The `key=value` items of a key list written in `text[range]`: each key and the bytes of its
/// value as written (braces kept), top-level commas only.
pub(super) fn key_values(text: &str, range: std::ops::Range<usize>) -> Vec<(String, std::ops::Range<usize>)> {
    items(text, range, false)
        .into_iter()
        .filter_map(|i| Some((text[i.from..i.key_end].to_string(), i.value.map(|(s, e)| s..e)?)))
        .filter(|(k, _)| !k.is_empty() && !k.contains(['{', '}', '\\']))
        .collect()
}

pub(super) fn read_keys(text: &str, from: usize, to: usize) -> Vec<Key> {
    let value = |(s, e): (usize, usize)| unbraced(&text[s..e]).to_string();
    items(text, from..to, false)
        .into_iter()
        .map(|i| Key { key: text[i.from..i.key_end].to_string(), value: i.value.map(value) })
        .collect()
}

/// A `.bib` value as written, as its text: braces or quotes around it dropped, a bare one as it is.
fn bib_decoded(written: &str) -> (String, bool) {
    let w = written.trim();
    match w.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
        Some(inner) if !inner.contains('"') => (inner.to_string(), false),
        _ if w.starts_with('{') && bib_close(w, 0) == Some(w.len() - 1) => (w[1..w.len() - 1].to_string(), false),
        _ => (w.to_string(), true),
    }
}

/// Whether `v` reads as a bare `.bib` value: numbers, constants, quoted or braced parts joined by `#`.
pub fn bib_bare(v: &str) -> bool {
    let mut depth = 0i32;
    let mut parts = vec![String::new()];
    for c in v.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            '#' if depth == 0 => {
                parts.push(String::new());
                continue;
            }
            _ => {}
        }
        if let Some(p) = parts.last_mut() {
            p.push(c);
        }
    }
    let word = |p: &str| {
        p.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && p.chars().all(|c| c.is_ascii_alphanumeric() || "_-:.+/'!?*&;".contains(c))
    };
    depth == 0
        && parts.iter().map(|p| p.trim()).all(|p| {
            !p.is_empty()
                && (p.bytes().all(|b| b.is_ascii_digit())
                    || word(p)
                    || p.len() > 1 && p.starts_with('"') && p.ends_with('"') && !p[1..p.len() - 1].contains('"')
                    || p.starts_with('{') && bib_close(p, 0) == Some(p.len() - 1))
        })
}

/// A `.bib` value written for `k`: bare when marked so and it reads so, in quotes when it was, else braced.
fn bib_value(k: &Key, bare: bool, quoted: bool) -> String {
    let v = k.value.as_deref().unwrap_or_default();
    match () {
        _ if bare && bib_bare(v) => v.to_string(),
        _ if quoted && !v.contains('"') => format!("\"{v}\""),
        _ => format!("{{{v}}}"),
    }
}

/// The byte closing the `.bib` entry opened at `at` (`{` or `(`): braces nest, `%` is text.
fn bib_close(text: &str, at: usize) -> Option<usize> {
    let paren = text[at..].starts_with('(');
    let (mut depth, mut quoted) = (0i32, false);
    for (i, c) in text[at + 1..].bytes().enumerate() {
        match c {
            b'{' => depth += 1,
            b'}' if depth == 0 && !paren => return Some(at + 1 + i),
            b'}' => depth -= 1,
            b'"' if depth == 0 && paren => quoted = !quoted,
            b')' if depth == 0 && paren && !quoted => return Some(at + 1 + i),
            _ => {}
        }
    }
    None
}

/// The `.bib` entry whose `@` is at byte `at`: type, key and fields, each as written.
pub fn entry(doc: &Text, at: usize) -> Option<Node> {
    let text = doc.body();
    let rest = &text[at..];
    let open_at = at + rest.find(['{', '('])?;
    let open = text[open_at..].chars().next()?;
    let close = bib_close(text, open_at)?;
    let name = text[at + 1..open_at].trim().to_string();
    let comma = text[open_at..close].find(',').map_or(close, |i| open_at + i);
    let key = text[open_at + 1..comma].trim();
    let key_from = open_at + 1 + text[open_at + 1..comma].find(key).unwrap_or(0);
    let (mut keys, mut bare) = (Vec::new(), Vec::new());
    for i in items(text, comma + 1..close.max(comma + 1), true) {
        let (value, plain) = i.value.map(|(s, e)| bib_decoded(&text[s..e])).unwrap_or_default();
        let key = text[i.from..i.key_end].to_ascii_lowercase();
        if plain {
            bare.push(key.clone());
        }
        keys.push(Key { key, value: Some(value) });
    }
    let list = if comma < close { comma + 1..close } else { close..close };
    Some(Node {
        kind: Kind::Entry,
        name,
        args: vec![
            Arg { open, inner: Some((key_from - at, key_from + key.len() - at)), text: key.into(), ..Arg::default() },
            Arg { open, inner: Some((list.start - at, list.end - at)), keys: Some(keys), bare, ..Arg::default() },
        ],
        range: Some(span(doc, at, close + 1)),
        text: text[at..close + 1].to_string(),
        ..Node::default()
    })
}

/// The call or environment at byte `at` of `doc`, read with the arguments of index in `keyed`
/// as key lists; `options` gives a call an unwritten `[…]` first when it has none.
pub fn read(doc: &Text, at: usize, keyed: &[usize], options: bool) -> Option<Node> {
    let text = doc.body();
    let (env, end) = match text[at..].strip_prefix("\\begin{") {
        Some(rest) => {
            let name = &rest[..rest.find('}')?];
            (Some(name.to_string()), super::tabular::extent(text, at, name)?.1)
        }
        None => (None, call_at(text, at)?.2),
    };
    let (name_end, groups, args_end) = call_at(text, at)?;
    let mut node = Node {
        range: Some(span(doc, at, end)),
        text: text[at..end].to_string(),
        name: text[at + 1..name_end].trim_end_matches('*').to_string(),
        star: text[..name_end].ends_with('*'),
        ..Node::default()
    };
    let mut groups = groups.into_iter();
    if let Some(name) = env {
        node.kind = Kind::Env;
        node.name = name;
        groups.next();
        let body_start = args_end.max(at + node.name.len() + 8);
        let body_end = end - node.name.len() - 6;
        node.body_at = Some((body_start - at, body_end - at));
        node.body = text[body_start..body_end].to_string();
    }
    for (k, g) in groups.enumerate() {
        let inner = (g.inner.start - at, g.inner.end - at);
        let keys = keyed.contains(&k).then(|| read_keys(text, g.inner.start, g.inner.end));
        node.args.push(Arg {
            open: g.open,
            inner: Some(inner),
            keys,
            text: text[g.inner.clone()].to_string(),
            ..Arg::default()
        });
    }
    if options && node.args.first().is_none_or(|a| a.open != '[') {
        node.args.insert(0, Arg::keys('[', Vec::new()));
    }
    Some(node)
}

/// The environment at byte `at` with the body a plugin found at `body`: no argument read past it;
/// with `options` its `[…]` read as a key list (unwritten when absent).
pub fn env(doc: &Text, at: usize, body: std::ops::Range<usize>, options: bool) -> Option<Node> {
    let mut n = read(doc, at, if options { &[0] } else { &[] }, options)?;
    n.args.retain(|a| a.inner.is_none_or(|(_, e)| at + e < body.start));
    n.body_at = Some((body.start - at, body.end - at));
    n.body = doc.body().get(body)?.to_string();
    Some(n)
}

/// The bytes `from..to` of `doc` as a text node: its body set, they become it.
pub fn text(doc: &Text, from: usize, to: usize) -> Node {
    let t = doc.body()[from..to].to_string();
    let (range, body_at) = (Some(span(doc, from, to)), Some((0, t.len())));
    Node { kind: Kind::Text, range, body_at, body: t.clone(), text: t, ..Node::default() }
}

/// The bytes `from..to` of `doc` becoming the nodes `by`, printed in their one form.
pub fn replaced(doc: &Text, from: usize, to: usize, by: &[Node]) -> Node {
    let body: String = by.iter().map(canonical).collect();
    Node { body: body.trim_end_matches('\n').into(), ..text(doc, from, to) }
}

/// A record's field through the printer: the bytes at each of `places` become its value.
pub fn field(doc: &Text, name: &str, value: &str, places: &[(usize, usize)]) -> Json {
    let nodes: Vec<_> = places.iter().map(|&(a, b)| text(doc, a, b)).collect();
    let fills: Vec<_> = (0..nodes.len()).map(|i| ("value", i, None, None)).collect();
    json!({ "name": name, "value": value, "long": value.len() > 40, "check": ["tex"], "print": form(&nodes, &fills) })
}

/// The keys of `n`'s first key list.
pub fn list(n: &Node) -> &[Key] {
    n.args.iter().find_map(|a| a.keys.as_deref()).unwrap_or_default()
}

/// A new environment at `at` that loads `package` when the run lacks it.
pub fn new_env(name: &str, at: Position, package: &str) -> Node {
    let package = Some(Package { name: package.into(), options: String::new() });
    Node { kind: Kind::Env, name: name.into(), at: Some(at), package, ..Node::default() }
}

fn close(open: char) -> char {
    if open == '[' { ']' } else { '}' }
}

/// A value as a key list writes it: braced when it would split the list or lose its spaces.
fn value_text(v: &str, open: char) -> String {
    let mut depth = 0;
    let splits = v.bytes().any(|c| {
        match c {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        depth == 0 && (c == b',' || c == b'=' || (open == '[' && matches!(c, b'[' | b']')))
    });
    if splits || v.is_empty() || v != v.trim() { format!("{{{v}}}") } else { v.to_string() }
}

fn item_text(k: &Key, open: char) -> String {
    match &k.value {
        Some(v) => format!("{}={}", k.key, value_text(v, open)),
        None => k.key.clone(),
    }
}

fn content(a: &Arg) -> String {
    match &a.keys {
        Some(keys) => keys.iter().map(|k| item_text(k, a.open)).collect::<Vec<_>>().join(", "),
        None => a.text.clone(),
    }
}

/// A `{…}` key list longer than this is printed a key per line.
const LIST_WIDTH: usize = 100;

fn arg_text(a: &Arg) -> String {
    let text = content(a);
    match a.keys.as_deref() {
        Some(keys) if a.open == '{' && keys.len() > 1 && text.len() > LIST_WIDTH => {
            let lines: Vec<String> = keys.iter().map(|k| item_text(k, a.open)).collect();
            format!("{{\n  {}\n}}", lines.join(",\n  "))
        }
        _ => format!("{}{text}{}", a.open, close(a.open)),
    }
}

/// A new node in its one canonical form.
pub fn canonical(n: &Node) -> String {
    let args: String = n.args.iter().filter(|a| !a.drop && (a.open == '{' || !a.empty())).map(arg_text).collect();
    let star = if n.star { "*" } else { "" };
    let out = match n.kind {
        Kind::Call => format!("\\{}{star}{args}", n.name),
        Kind::Env => format!("\\begin{{{}}}{star}{args}\n{}\n\\end{{{}}}", n.name, n.body.trim_matches('\n'), n.name),
        Kind::Text => n.body.clone(),
        Kind::Entry if n.name.eq_ignore_ascii_case("string") => {
            let k = list(n).first();
            format!(
                "@string{{{} = {{{}}}}}\n",
                k.map_or("", |k| k.key.as_str()),
                k.and_then(|k| k.value.as_deref()).unwrap_or_default()
            )
        }
        Kind::Entry => {
            let key = n.args.first().map_or("", |a| a.text.as_str());
            let bare = n.args.get(1).map(|a| a.bare.as_slice()).unwrap_or_default();
            let fields: Vec<String> = list(n)
                .iter()
                .map(|k| format!(",\n  {} = {}", k.key, bib_value(k, bare.contains(&k.key), false)))
                .collect();
            format!("\n@{}{{{key}{}\n}}\n", n.name, fields.concat())
        }
    };
    if n.line { out + "\n" } else { out }
}

/// Where a form's field goes: `(field, node, arg, key)`; no arg: the node's body; a key: its
/// value in that key list, dropped when empty.
pub type Fill<'a> = (&'a str, usize, Option<usize>, Option<&'a str>);

/// A form's snapshots and fills: the view writes each field's value and prints them (`snapshot.js` `fill`).
pub fn form(nodes: &[Node], fills: &[Fill]) -> Json {
    json!({ "nodes": nodes, "fills": fills })
}

/// A byte edit: `from..to` becomes `text`.
pub(super) type Edit = (usize, usize, String);

/// The edits of a key list from `was` (in `text[list]`) to `keys`: values changed in place,
/// removed runs cut with their separator, added keys where they stand in `keys`, in the list's style.
fn key_edits(text: &str, list: std::ops::Range<usize>, a: &Arg, bib: bool) -> Vec<Edit> {
    let (open, keys) = (a.open, a.keys.as_deref().unwrap_or_default());
    let bare = |k: &Key| a.bare.contains(&k.key);
    let was = items(text, list.clone(), bib);
    // a key as written; `.bib` field names in any case
    let named = |item: &Item, k: &Key| match bib {
        true => text[item.from..item.key_end].eq_ignore_ascii_case(&k.key),
        false => text[item.from..item.key_end] == k.key,
    };
    let fresh = |k: &Key| match bib {
        true => format!("{} = {}", k.key, bib_value(k, bare(k), false)),
        false => item_text(k, open),
    };
    let mut used = vec![false; keys.len()];
    let mut out = Vec::new();
    // each item written: the edited key it became, else none
    let mut kept: Vec<Option<usize>> = Vec::new();
    for item in &was {
        let m = (0..keys.len()).find(|&j| !used[j] && named(item, &keys[j]));
        if let Some(j) = m {
            used[j] = true;
            let decoded = item.value.map(|(s, e)| bib_decoded(&text[s..e]));
            let old = match bib {
                true => decoded.as_ref().map(|d| d.0.clone()),
                false => item.value.map(|(s, e)| unbraced(&text[s..e]).to_string()),
            };
            let same_form = !bib || decoded.as_ref().is_none_or(|d| d.1 == bare(&keys[j]));
            match (&keys[j].value, item.value) {
                (new, _) if *new == old && same_form => {}
                (Some(_), Some((s, e))) if bib => {
                    out.push((s, e, bib_value(&keys[j], bare(&keys[j]), text[s..e].starts_with('"'))))
                }
                (Some(v), Some((s, e))) => out.push((s, e, value_text(v, open))),
                (Some(v), None) => out.push((item.to, item.to, format!("={}", value_text(v, open)))),
                (None, _) => out.push((item.key_end, item.to, String::new())),
            }
        }
        kept.push(m);
    }
    // the list's separator: what follows its first comma up to the next item, comments dropped
    let lone = if bib { ",\n  " } else { ", " };
    let sep = was.windows(2).next().map_or(lone.to_string(), |w| {
        let gap = &text[w[0].to..w[1].from];
        gap.split('\n').map(|l| l.split('%').next().unwrap_or_default()).collect::<Vec<_>>().join("\n")
    });
    // kept keys moved (graphicx reads them in order): the list written again in its separator
    let moved = kept.iter().flatten().zip(kept.iter().flatten().skip(1)).any(|(a, b)| a > b);
    if moved || kept.iter().all(Option::is_none) {
        if was.is_empty() && keys.is_empty() {
            return Vec::new();
        }
        let (from, to) = was.first().map_or((list.start, list.end), |f| (f.from, was[was.len() - 1].to));
        let all: Vec<String> = keys.iter().map(fresh).collect();
        return vec![(from, to, all.join(&sep))];
    }
    let mut k = 0;
    while k < was.len() {
        if kept[k].is_some() {
            k += 1;
            continue;
        }
        let run = k;
        while k < was.len() && kept[k].is_none() {
            k += 1;
        }
        // a run at the start goes up to the next kept item, else from the comma before it
        let (from, to) = match run {
            0 => (was[0].from, was[k].from),
            _ => item_cut(text, list.clone(), was[run].from..was[k - 1].to),
        };
        out.push((from, to, String::new()));
    }
    for j in (0..keys.len()).filter(|&j| !used[j]) {
        // after the key before it that is written, else before the first one
        let before = (0..j).rev().find_map(|i| kept.iter().position(|m| *m == Some(i)));
        out.push(match before {
            Some(k) => (was[k].to, was[k].to, format!("{sep}{}", fresh(&keys[j]))),
            None => {
                let first = kept.iter().position(Option::is_some).map_or(list.start, |k| was[k].from);
                (first, first, format!("{}{sep}", fresh(&keys[j])))
            }
        });
    }
    out
}

/// The edits from node `n` as written at `at` (its `text`) to `n` as edited.
fn node_edits(text: &str, at: usize, n: &Node) -> Vec<Edit> {
    let mut out = Vec::new();
    let was = &text[at..at + n.text.len()];
    // where an unwritten argument goes: after the one before it, else after the name
    let mut after = at
        + match n.kind {
            Kind::Env => was.find('}').map_or(0, |k| k + 1),
            _ => 1 + n.name.len() + usize::from(n.star),
        };
    // an environment renamed: its `\begin` and `\end`
    let old = was.get(7..after - at - 1).filter(|_| n.kind == Kind::Env).unwrap_or(&n.name);
    if n.kind == Kind::Entry {
        // a type changed: the bytes between `@` and the delimiter
        let open = was.find(['{', '(']).unwrap_or(1);
        if was[1..open].trim() != n.name {
            out.push((at + 1, at + open, n.name.clone()));
        }
    } else if old != n.name {
        out.push((at + 7, after - 1, n.name.clone()));
        out.push((at + was.len() - 1 - old.len(), at + was.len() - 1, n.name.clone()));
    }
    for a in &n.args {
        let Some((s, e)) = a.inner.map(|(s, e)| (at + s, at + e)) else {
            // as `canonical`: a `{…}` is written even when empty
            if !a.drop && (a.open == '{' || !a.empty()) {
                out.push((after, after, arg_text(a)));
            }
            continue;
        };
        after = e + 1;
        match &a.keys {
            // a dropped argument, an emptied `[…]`, goes with its delimiters
            _ if a.drop => out.push((s - 1, e + 1, String::new())),
            _ if a.open == '['
                && a.empty()
                && a.keys.as_ref().map_or(s < e, |_| !items(text, s..e, false).is_empty()) =>
            {
                out.push((s - 1, e + 1, String::new()))
            }
            Some(_) => out.extend(key_edits(text, s..e, a, n.kind == Kind::Entry)),
            None if text[s..e] != a.text => out.push(tight(text, s, e, &a.text)),
            None => {}
        }
    }
    // a text node is its body: the page counts in UTF-16 units, `body_at` in bytes
    let body_at = if n.kind == Kind::Text { Some((0, n.text.len())) } else { n.body_at };
    if let Some((s, e)) = body_at
        && text[at + s..at + e] != n.body
    {
        out.push(tight(text, at + s, at + e, &n.body));
    }
    out
}

/// `text[s..e]` becoming `new`, cut to the bytes that differ: the rest stays untouched.
fn tight(text: &str, s: usize, e: usize, new: &str) -> Edit {
    let (old, n) = (&text[s..e], new.as_bytes());
    let mut p = old.as_bytes().iter().zip(n).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(p) {
        p -= 1;
    }
    let mut q = old.as_bytes()[p..].iter().rev().zip(n[p..].iter().rev()).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(old.len() - q) {
        q -= 1;
    }
    (s + p, e - q, new[p..new.len() - q].to_string())
}

/// `node` as written, edited to read as `printed`, a text of the same call or environment:
/// arguments matched from the last, those `printed` lacks dropped, its new ones unwritten.
pub fn retarget(node: &Node, printed: &str) -> Option<Node> {
    let fresh = read(&Text::new(printed.to_string()), 0, &[], false)?;
    let mut out = Node { name: fresh.name, star: fresh.star, body: fresh.body, ..node.clone() };
    let mut was = node.args.iter().rev().peekable();
    let mut args: Vec<Arg> = Vec::new();
    for a in fresh.args.iter().rev() {
        let old = was.next_if(|o| o.open == a.open);
        args.push(Arg { inner: old.and_then(|o| o.inner), ..a.clone() });
    }
    // an argument the printed form lacks goes with its delimiters (`tabularx`'s width as a `tblr`)
    args.extend(was.map(|o| Arg { drop: true, ..o.clone() }));
    args.reverse();
    out.args = args;
    Some(out)
}

/// The byte edits that write `n`: none when untouched, its lines when dropped, its canonical
/// form at its place when new (none while its key lists are empty). A node whose range no longer holds its text is refused.
fn edits_of(doc: &Text, n: &Node) -> Result<Vec<Edit>, String> {
    let text = doc.body();
    let byte = |p: Position| doc.offset(to_pos(doc, p)).ok_or("a place outside the text");
    let Some(r) = n.range else {
        let at = byte(n.at.ok_or("a new node without a place")?)?;
        // a new call whose key lists are all empty is a place offered, not yet written
        let offered = n.args.iter().any(|a| a.keys.is_some()) && n.args.iter().all(|a| a.keys.is_none() || a.empty());
        if n.drop || offered {
            return Ok(Vec::new());
        }
        // a new environment on an indented blank line (in a minipage) stands at that indent, its lines alike
        let rest = &text[at..];
        let blanks = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let blank_line = (at == 0 || text.as_bytes()[at - 1] == b'\n')
            && matches!(rest.as_bytes().get(blanks), None | Some(b'\n' | b'\r'));
        if blanks > 0 && blank_line && !n.line {
            let indent = &rest[..blanks];
            let lines: Vec<String> = canonical(n)
                .split('\n')
                .map(|l| if l.is_empty() { String::new() } else { format!("{indent}{l}") })
                .collect();
            return Ok(vec![(at, at + blanks, lines.join("\n"))]);
        }
        return Ok(vec![(at, at, canonical(n))]);
    };
    let (from, to) = (byte(r.start)?, byte(r.end)?);
    if text.get(from..to) != Some(n.text.as_str()) {
        return Err("the text changed since the dialog opened: open it again".into());
    }
    if n.drop {
        let (a, b) = lines_of(text, from, to);
        return Ok(vec![(a, b, String::new())]);
    }
    Ok(node_edits(text, from, n))
}

/// `edits` in order, those that touch joined into one (several at one place keep their order).
fn merged(mut edits: Vec<Edit>) -> Result<Vec<Edit>, String> {
    edits.sort_by_key(|e| (e.0, e.1));
    let mut out: Vec<Edit> = Vec::new();
    for e in edits {
        match out.last_mut() {
            Some(m) if m.1 > e.0 => return Err("two edits overlap".into()),
            Some(m) if m.1 == e.0 => {
                m.1 = e.1;
                m.2.push_str(&e.2);
            }
            _ => out.push(e),
        }
    }
    Ok(out)
}

/// Whether the run defined `\name` anywhere, in a group too (tikzpicture's `\node`).
fn met(analysis: &Analysis, name: &str) -> bool {
    analysis.defined(name)
        || analysis.interner.lookup(name).is_some_and(|s| analysis.facts.defs.iter().any(|d| d.name == s))
}

/// The control sequences and environments `text` writes, in order.
fn names(text: &str) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for (i, _) in text.match_indices('\\') {
        let rest = &text[i + 1..];
        let mut name = &rest[..rest.find(|c: char| !c.is_ascii_alphabetic() && c != '@').unwrap_or(rest.len())];
        if name == "begin" && rest[5..].starts_with('{') {
            name = rest[6..].split('}').next().unwrap_or_default();
        }
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// `text[from..to]` with the `edits` inside it made.
pub(super) fn reads(text: &str, from: usize, to: usize, edits: &[Edit]) -> String {
    let mut out = text[from..to].to_string();
    let mut inside: Vec<&Edit> = edits.iter().rev().filter(|e| from <= e.0 && e.1 <= to).collect();
    // last first, so earlier offsets hold; edits at one place keep their order
    inside.sort_by_key(|e| std::cmp::Reverse((e.0, e.1)));
    for (a, b, t) in inside {
        out.replace_range(a - from..b - from, t);
    }
    out
}

/// The edits that write `nodes`, each as edited, over the text they were read from, and notes.
/// A name a written node adds that the run does not define loads its package: a new node's
/// `package` hint for its own name, else the installation's provider. A written node's hint
/// is loaded too (what the run cannot name, as a column letter).
/// What [`printed`] writes: the edits, the notes, and the loads the root's preamble takes.
pub type Printed = (Vec<Edit>, Vec<String>, Vec<RootLoad>);

pub fn printed(
    analysis: &Analysis,
    doc: &Text,
    file: Option<crate::engine::tex::FileId>,
    nodes: &[Node],
) -> Result<Printed, String> {
    printed_or_later(analysis, doc, file, nodes, false).map(|(p, _)| p)
}

/// The names a write asks the installation for, left to a second request ([`loads_later`]): their
/// providers come from probe runs, which take seconds, and the written text must not wait for them.
/// `chosen`: the packages the write's nodes named; `asked`: each name, whether it is its node's own,
/// and the call it makes.
#[derive(Default, Serialize, Deserialize)]
pub struct Later {
    chosen: Vec<String>,
    asked: Vec<(String, bool, String)>,
}

/// [`printed`]; `defer` leaves the names asked of the installation to [`loads_later`].
fn printed_or_later(
    analysis: &Analysis,
    doc: &Text,
    file: Option<crate::engine::tex::FileId>,
    nodes: &[Node],
    defer: bool,
) -> Result<(Printed, Later), String> {
    let (mut edits, mut notes, mut roots) = (Vec::new(), Vec::new(), Vec::new());
    // packages wanted in order, and names asked of the installation, by the node that wants them
    let (mut wanted, mut asked): (Vec<Package>, Vec<(String, bool, String)>) = Default::default();
    // a name the written text defines itself (`\newcommand{\x}` beside its use, an extract) loads no package: the
    // run's definers read the text as the export index reads a package, once a name is new to the run
    let own_defs = std::cell::OnceCell::new();
    let self_defined = |m: &str| {
        own_defs
            .get_or_init(|| {
                let definers = crate::caches::exports::definers(analysis, &analysis.settings.conventions.definers);
                let text: Vec<String> = nodes.iter().filter(|n| !n.drop).map(canonical).collect();
                crate::caches::exports::defines(&text.join("\n"), &definers.iter().map(String::as_str).collect())
            })
            .iter()
            .any(|d| d == m)
    };
    // libraries new nodes load (`\\usetikzlibrary{matrix}`), by command: they join the preamble's list (preamble_load)
    let mut libs: Vec<(String, Vec<String>)> = Vec::new();
    for n in nodes {
        if let Some(list) = library_node(n) {
            match libs.iter_mut().find(|(c, _)| *c == n.name) {
                Some((_, l)) => l.extend(list),
                None => libs.push((n.name.clone(), list)),
            }
            continue;
        }
        let own = edits_of(doc, n)?;
        // a `.bib` entry loads no package
        if n.kind == Kind::Entry {
            edits.extend(own);
            continue;
        }
        if !own.is_empty() && !n.drop {
            let (was, now) = match n.range.and_then(|r| doc.offset(to_pos(doc, r.start))) {
                Some(at) => (n.text.clone(), reads(doc.body(), at, at + n.text.len(), &own)),
                None => (String::new(), canonical(n)),
            };
            let new = n.range.is_none();
            // a new node the run lacks: the names it writes are its package's to define
            let unknown = new && n.package.is_some() && !analysis.defined(&n.name);
            let fresh = |m: &&str| !names(&was).contains(m) && !met(analysis, m) && !self_defined(m);
            for name in names(&now).into_iter().filter(fresh) {
                match &n.package {
                    Some(p) if new && name == n.name => wanted.push(p.clone()),
                    _ if unknown => {}
                    _ => asked.push((name.to_string(), new && name == n.name, now.clone())),
                }
            }
            wanted.extend(n.package.clone().filter(|_| !new));
        }
        edits.extend(own);
    }
    let mut later = Later { chosen: wanted.iter().map(|p| p.name.clone()).collect(), asked };
    if !defer {
        wanted.extend(resolve(analysis, &std::mem::take(&mut later), &mut notes));
    }
    let mut loads = load_edits(analysis, doc, wanted, &[], &mut notes, &mut roots);
    let run = crate::queries::preview::libraries(analysis);
    for (cmd, list) in &libs {
        // loaded by the run under either command: `\\usetikzlibrary` reads pgf's libraries too
        let new: Vec<&str> = (list.iter().map(String::as_str))
            .filter(|l| !["usetikzlibrary", "usepgflibrary"].iter().any(|c| run.contains(&format!("\\{c}{{{l}}}"))))
            .collect();
        if new.is_empty() {
            continue;
        }
        match crate::linter::shared::preamble_load(doc.body(), cmd, &new, "") {
            Ok(Some((at, text))) => {
                notes.push(format!("loads {} with \\{cmd}", new.join(", ")));
                loads.push((at, at, text));
            }
            Ok(None) => {}
            Err(why) => match root_load(analysis, cmd, &new, "") {
                Ok(Some(load)) => {
                    notes.push(format!("loads {} with \\{cmd} in {}", new.join(", "), load.file));
                    roots.push(load);
                }
                Ok(None) => {}
                Err(()) => notes.push(why),
            },
        }
    }
    // a load goes first where it shares a place
    loads.append(&mut edits);
    let (edits, more) = super::writing::clean(analysis, doc, file, merged(loads)?);
    notes.extend(more);
    Ok(((edits, notes, roots), later))
}

/// The packages `later`'s names need beyond the chosen ones, by probe runs.
fn resolve(analysis: &Analysis, later: &Later, notes: &mut Vec<String>) -> Vec<Package> {
    // each name's usual provider, loaded beside the one probed: a table's call needs all of them
    let usual: Vec<String> =
        later.asked.iter().filter_map(|(name, ..)| crate::linter::shared::provider(analysis, name)).collect();
    let (mut chosen, mut wanted) = (later.chosen.clone(), Vec::new());
    for (name, own, call) in &later.asked {
        // a name a package this write already loads defines while the call runs (`\\node` in the `tikzpicture`
        // tikz is loaded for): no package of its own (the index named pgflibraryplotmarks for `\\node`)
        if crate::linter::shared::defined_by(analysis, &chosen, name, call) {
            continue;
        }
        // the package whose definition takes the call as written (graphicx for `[width=…]`)
        match crate::linter::shared::provider_for(analysis, name, call, &usual) {
            Some(p) => {
                chosen.push(p.clone());
                wanted.push(Package { name: p, options: String::new() });
            }
            None if *own => notes.push(format!("\\{name} is not defined in the run: load its package")),
            None => {}
        }
    }
    wanted
}

/// The second request of a deferred write ([`Later`]): the loads its asked names need, over the text
/// the first one wrote.
pub fn loads_later(
    analysis: &Analysis,
    doc: &Text,
    file: Option<crate::engine::tex::FileId>,
    later: &Later,
) -> Result<Printed, String> {
    let (mut notes, mut roots) = (Vec::new(), Vec::new());
    let wanted = resolve(analysis, later, &mut notes);
    let loads = load_edits(analysis, doc, wanted, &later.chosen, &mut notes, &mut roots);
    let (edits, more) = super::writing::clean(analysis, doc, file, merged(loads)?);
    notes.extend(more);
    Ok((edits, notes, roots))
}

/// The preamble loads of `wanted` (or the root's, `roots`), less those another of them or of `beside` loads.
fn load_edits(
    analysis: &Analysis,
    doc: &Text,
    wanted: Vec<Package>,
    beside: &[String],
    notes: &mut Vec<String>,
    roots: &mut Vec<RootLoad>,
) -> Vec<Edit> {
    let mut loads: Vec<Edit> = Vec::new();
    let mut done: Vec<String> = Vec::new();
    let all: Vec<String> = wanted.iter().map(|p| p.name.clone()).chain(beside.iter().cloned()).collect();
    for p in wanted {
        // one another wanted package loads goes with it (tabularx loads array)
        let by = |q: &String| crate::linter::shared::package_loads(analysis, q, &p.name);
        if done.contains(&p.name) || all.iter().any(by) {
            continue;
        }
        done.push(p.name.clone());
        match ensure_package(analysis, doc, &p.name, &p.options) {
            Ok(Some(e)) => {
                let at = doc.offset(to_pos(doc, e.range.start)).unwrap_or_default();
                notes.push(format!("adds \\usepackage{{{}}}", p.name));
                loads.push((at, at, e.new_text));
            }
            Ok(None) => {}
            // a file the root reads (`\\input{chapter}`) has no preamble: the load goes to the root's, where the run
            // met `\\begin{document}` (else the written code would stop the build at an undefined name)
            Err(why) => match root_load(analysis, "usepackage", &[p.name.as_str()], &p.options) {
                Ok(Some(load)) => {
                    notes.push(format!("adds \\usepackage{{{}}} to {}", p.name, load.file));
                    roots.push(load);
                }
                Ok(None) => {}
                Err(()) => notes.push(why),
            },
        }
    }
    loads
}

/// A load the root document's preamble gets: `text` inserted at `line`, `character` (LSP units) of its file, joining a
/// library list there (`,calc`) or a line of its own before the line where the run met `\\begin{document}`.
#[derive(Debug, serde::Serialize)]
pub struct RootLoad {
    /// The root's file, as the run names it.
    pub file: String,
    /// Its path, for a workspace edit's URI.
    #[serde(skip)]
    pub path: String,
    /// The 0-based line the load goes in.
    pub line: u32,
    pub character: u32,
    pub text: String,
}

thread_local! {
    /// The open buffers a write may also change (the root's, for its preamble), by the run's path: newer than the disk.
    static OPEN: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// `f` with `open` (run path, text) as the buffers [`RootLoad`]s read.
pub fn with_open<T>(open: Vec<(String, String)>, f: impl FnOnce() -> T) -> T {
    let old = OPEN.replace(open);
    let out = f();
    OPEN.set(old);
    out
}

/// The load of `items` by `\\cmd` the root's preamble gets, unless the run loaded the package or the root's text lists
/// them ([`crate::linter::shared::preamble_load`] over its open buffer, else its file); none where the run met no
/// `\\begin{document}` (`Err`). A root whose text is not at hand gets the call on a line before `\\begin{document}`.
fn root_load(analysis: &Analysis, cmd: &str, items: &[&str], options: &str) -> Result<Option<RootLoad>, ()> {
    if cmd == "usepackage" && items.iter().all(|p| crate::linter::shared::loaded(analysis, p)) {
        return Ok(None);
    }
    let begin = crate::linter::shared::document_start(analysis).ok_or(())?;
    let (file, path) = (analysis.short_name(begin.file).to_string(), analysis.file_name(begin.file).to_string());
    let text = OPEN
        .with_borrow(|o| o.iter().find(|(p, _)| *p == path).map(|(_, t)| t.clone()))
        .or_else(|| std::fs::read_to_string(&path).ok());
    if let Some(root) = text
        && let Ok(load) = crate::linter::shared::preamble_load(&root, cmd, items, options)
    {
        let Some((at, text)) = load else { return Ok(None) };
        let t = Text::new(root);
        let p = super::handlers::to_lsp(&t, t.pos(at));
        return Ok(Some(RootLoad { file, path, line: p.line, character: p.character, text }));
    }
    let options = if options.is_empty() { String::new() } else { format!("[{options}]") };
    let text = format!("\\{cmd}{options}{{{}}}\n", items.join(","));
    Ok(Some(RootLoad { file, path, line: begin.line.saturating_sub(1), character: 0, text }))
}

/// The libraries a new `\\usetikzlibrary` or `\\usepgflibrary` node loads: the printer joins them to the preamble's list.
fn library_node(n: &Node) -> Option<Vec<String>> {
    if n.range.is_some()
        || n.drop
        || n.kind != Kind::Call
        || !matches!(n.name.as_str(), "usetikzlibrary" | "usepgflibrary")
    {
        return None;
    }
    let text = canonical(n);
    let (_, list) = crate::linter::shared::load_parts(&text)?;
    Some(list.split(',').map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
}

/// Byte edits as LSP edits.
pub fn lsp_edits(doc: &Text, edits: Vec<Edit>) -> Vec<lsp_types::TextEdit> {
    edits.into_iter().map(|(a, b, t)| lsp_types::TextEdit::new(span(doc, a, b), t)).collect()
}

/// The LSP edits that write `nodes`, none when refused.
pub fn edits(
    analysis: &Analysis,
    doc: &Text,
    file: Option<crate::engine::tex::FileId>,
    nodes: &[Node],
) -> Vec<lsp_types::TextEdit> {
    printed(analysis, doc, file, nodes).map(|(e, ..)| lsp_edits(doc, e)).unwrap_or_default()
}

/// The edits that write `nodes` as LSP edits: `{edits, notes, roots}` (`roots`: package loads for the root's preamble, [`RootLoad`]).
pub fn print(
    analysis: &Analysis,
    doc: &Text,
    file: Option<crate::engine::tex::FileId>,
    nodes: &[Node],
    defer: bool,
) -> Result<Json, String> {
    let ((edits, notes, roots), later) = printed_or_later(analysis, doc, file, nodes, defer)?;
    // each node as it now reads: a view shows it (the class dialog's header line)
    let texts: Vec<String> = nodes
        .iter()
        .map(|n| match n.range.and_then(|r| doc.offset(to_pos(doc, r.start))) {
            Some(at) => reads(doc.body(), at, at + n.text.len(), &edits),
            None => canonical(n),
        })
        .collect();
    let later = (!later.asked.is_empty()).then_some(later);
    Ok(json!({ "edits": lsp_edits(doc, edits), "notes": notes, "roots": roots, "texts": texts, "later": later }))
}

/// `doc`'s text with `nodes` written by the printer alone, no run consulted: a new project's
/// main file (`src/lsp/templates.rs`).
pub fn rewritten(doc: &Text, nodes: &[Node]) -> Result<String, String> {
    let mut edits = Vec::new();
    for n in nodes {
        edits.extend(edits_of(doc, n)?);
    }
    Ok(reads(doc.body(), 0, doc.body().len(), &merged(edits)?))
}

/// A `satex/dialogApply` of kind `snapshot`: the edits that write its `nodes`.
pub fn apply(
    analysis: &Analysis,
    doc: &Text,
    file: Option<crate::engine::tex::FileId>,
    params: &Json,
) -> Result<Json, String> {
    // a bibliography manager's request (src/lsp/plugins/bibliography.rs `op`)
    if params["nodes"].is_object() {
        return super::plugins::bib_op(analysis, &params["nodes"]);
    }
    // the second request of a deferred write: the loads its names need ([`Later`])
    if params["loads"].is_object() {
        let later: Later = serde_json::from_value(params["loads"].clone()).map_err(|e| e.to_string())?;
        let (edits, notes, roots) = loads_later(analysis, doc, file, &later)?;
        return Ok(json!({ "edits": lsp_edits(doc, edits), "notes": notes, "roots": roots }));
    }
    let nodes: Vec<Node> = serde_json::from_value(params["nodes"].clone()).map_err(|e| e.to_string())?;
    // `later`: the text at once, the loads probes choose in a second request
    print(analysis, doc, file, &nodes, params["later"] == true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real option lists, the byte where each call starts, the arguments read as key lists.
    const LISTS: [(&str, &[usize]); 6] = [
        ("\\usepackage[margin=2cm, a4paper]{geometry}", &[0]),
        ("\\documentclass[DIV=10,BCOR=5mm,twoside]{scrartcl}", &[0]),
        ("\\geometry{\n  left=2cm,% inner\n  right={3cm},\n  top=1in\n}", &[0]),
        ("\\usepackage{geometry}", &[0]),
        ("\\begin{tabular}[t]{l|c>{\\bfseries}r@{ }S}\na & b\\\\\n\\end{tabular}", &[0]),
        ("\\KOMAoptions{headsepline=true, footsepline, DIV=calc}", &[0]),
    ];

    fn write(text: &str, edits: &[Edit]) -> String {
        let mut out = text.to_string();
        for (a, b, t) in edits.iter().rev() {
            out.replace_range(*a..*b, t);
        }
        out
    }

    /// Text before and after each list, so a cut cannot reach past it.
    fn doc(call: &str) -> Text {
        Text::new(format!("% before\n{call}\nafter\n"))
    }

    fn opened(call: &str, keyed: &[usize]) -> (Text, Node) {
        let d = doc(call);
        let n = read(&d, 9, keyed, options(call)).expect("a call");
        (d, n)
    }

    /// The loads get an unwritten `[…]`.
    fn options(call: &str) -> bool {
        call.starts_with("\\usepackage") || call.starts_with("\\documentclass")
    }

    fn print_one(d: &Text, n: &Node) -> String {
        write(d.body(), &merged(edits_of(d, n).unwrap()).unwrap())
    }

    #[test]
    fn untouched_is_no_edit() {
        for (call, keyed) in LISTS {
            let (d, n) = opened(call, keyed);
            assert_eq!(edits_of(&d, &n).unwrap(), Vec::new(), "{call}");
        }
    }

    /// A run removed before a changed value: `reads` makes both, the last first; an empty value is braced.
    #[test]
    fn reads_out_of_order_edits() {
        let (d, mut n) = opened(LISTS[1].0, LISTS[1].1);
        let keys = n.args[0].keys.as_mut().unwrap();
        keys.remove(0);
        keys[0].value = Some(String::new());
        let edits = edits_of(&d, &n).unwrap();
        assert_eq!(reads(d.body(), 9, 9 + n.text.len(), &edits), "\\documentclass[BCOR={},twoside]{scrartcl}");
    }

    #[test]
    fn styles_kept() {
        let (d, mut n) = opened(LISTS[2].0, LISTS[2].1);
        let keys = n.args[0].keys.as_mut().unwrap();
        keys.remove(0);
        keys.push(Key { key: "bottom".into(), value: Some("2cm".into()) });
        keys[0].value = Some("4cm".into());
        assert_eq!(print_one(&d, &n), "% before\n\\geometry{\n  right=4cm,\n  top=1in,\n  bottom=2cm\n}\nafter\n");
        let (d, mut n) = opened(LISTS[1].0, LISTS[1].1);
        n.args[0].keys.as_mut().unwrap()[0].value = Some("12".into());
        assert_eq!(print_one(&d, &n), "% before\n\\documentclass[DIV=12,BCOR=5mm,twoside]{scrartcl}\nafter\n");
        // an unwritten `[…]` gains keys, an emptied one goes
        let (d, mut n) = opened(LISTS[3].0, LISTS[3].1);
        n.args[0].keys = Some(vec![Key { key: "pass".into(), value: None }]);
        assert_eq!(print_one(&d, &n), "% before\n\\usepackage[pass]{geometry}\nafter\n");
        let (d, mut n) = opened(LISTS[0].0, LISTS[0].1);
        n.args[0].keys = Some(Vec::new());
        assert_eq!(print_one(&d, &n), "% before\n\\usepackage{geometry}\nafter\n");
        // a value that would split the list is braced
        n.args[0].keys = Some(vec![Key { key: "a".into(), value: Some("1,2".into()) }]);
        assert!(print_one(&d, &n).contains("[a={1,2}]"));
    }

    /// Random adds, removals and changes on real lists: the printed text reads back as edited,
    /// and nothing outside the node moves.
    #[test]
    fn mutations_round_trip() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let pool = ["landscape", "paper=a5paper", "head={1cm, x}", "foot=", "DIV=calc", "left=\\oddsidemargin"];
        for (call, keyed) in LISTS {
            for _ in 0..300 {
                let (d, mut n) = opened(call, keyed);
                let k = n.args.iter().position(|a| a.keys.is_some()).unwrap();
                let keys = n.args[k].keys.as_mut().unwrap();
                let mut edited = Vec::new();
                for key in keys.drain(..) {
                    match next(3) {
                        0 => {}
                        1 => edited.push(Key { value: Some(format!("{}x", next(9))), ..key }),
                        _ => edited.push(key),
                    }
                }
                for _ in 0..next(3) {
                    let (key, value) =
                        pool[next(pool.len())].split_once('=').map_or((pool[0], None), |(k, v)| (k, Some(v)));
                    let value = value.map(|v| unbraced(v).to_string());
                    edited.push(Key { key: key.into(), value });
                }
                *keys = edited.clone();
                let out = print_one(&d, &n);
                assert!(out.starts_with("% before\n") && out.ends_with("\nafter\n"), "{out}");
                let back = read(&Text::new(out.clone()), 9, keyed, options(call)).unwrap();
                // a key added again takes its old place: compared as sets
                let open = n.args[k].open;
                let mut got =
                    back.args.iter().find(|a| a.open == open).and_then(|a| a.keys.clone()).unwrap_or_default();
                let key = |k: &Key| (k.key.clone(), k.value.clone());
                got.sort_by_key(key);
                edited.sort_by_key(key);
                assert_eq!(got, edited, "{call} -> {out}");
                assert_eq!(back.body, n.body, "{out}");
            }
        }
    }

    /// A new environment offered on an indented blank line (inside a minipage) stands at that
    /// indent, its own lines indented alike, no blanks left after its end. Pins the Draw widget's
    /// new picture written at column 0 inside an indented minipage, `\end{tikzpicture}    ` after it.
    #[test]
    fn a_new_env_on_an_indented_blank_line_takes_its_indent() {
        let d = Text::new("\\begin{minipage}{3cm}\n    \n\\end{minipage}\n".to_string());
        let n = Node { body: "\n  \\node {x};\n".into(), ..new_env("tikzpicture", Position::new(1, 0), "tikz") };
        assert_eq!(
            write(d.body(), &edits_of(&d, &n).unwrap()),
            "\\begin{minipage}{3cm}\n    \\begin{tikzpicture}\n      \\node {x};\n    \\end{tikzpicture}\n\\end{minipage}\n"
        );
    }

    #[test]
    fn new_nodes_print_canonically() {
        let d = doc("x");
        let at = Position::new(1, 0);
        let mut n = Node::new_call(
            "newgeometry",
            vec![Arg::keys(
                '{',
                vec![
                    Key { key: "left".into(), value: Some("3cm".into()) },
                    Key { key: "top".into(), value: Some("2cm".into()) },
                ],
            )],
            at,
        );
        let restore = Node::new_call("restoregeometry", Vec::new(), at);
        let edits = merged([edits_of(&d, &n).unwrap(), edits_of(&d, &restore).unwrap()].concat()).unwrap();
        assert_eq!(
            write(d.body(), &edits),
            "% before\n\\newgeometry{left=3cm, top=2cm}\n\\restoregeometry\nx\nafter\n"
        );
        n.drop = true;
        assert!(edits_of(&d, &n).unwrap().is_empty());
        // a long list is printed a key per line: a preset's styles stay readable
        let key = |k: &str| Key { key: format!("{k}/.style"), value: Some(format!("draw, {}", "x".repeat(60))) };
        let long = Node::new_call("forestset", vec![Arg::keys('{', vec![key("a"), key("b")])], at);
        let x = "x".repeat(60);
        assert_eq!(
            canonical(&long),
            format!("\\forestset{{\n  a/.style={{draw, {x}}},\n  b/.style={{draw, {x}}}\n}}\n")
        );
        // an offered call, its key list empty, writes nothing
        let offered = Node::new_call("geometry", vec![Arg::keys('{', Vec::new())], at);
        assert!(edits_of(&d, &offered).unwrap().is_empty());
        // a dropped node takes its line
        let (d, mut n) = opened(LISTS[0].0, LISTS[0].1);
        n.drop = true;
        assert_eq!(print_one(&d, &n), "% before\nafter\n");
    }

    /// The table dialog's text through the printer: one cell changed writes that cell only; an X
    /// column renames the environment and adds its width; the rest of the bytes stay.
    #[test]
    fn a_table_prints_only_its_change() {
        use crate::lsp::tabular;
        let table = "\\begin{tabular}[t]{|l|c|} % keep\n  a  &  b \\\\ \\hline\n  c & d \\\\ % note\n\\end{tabular}";
        let (d, n) = opened(table, &[]);
        let mut t = tabular::parse(table).unwrap();
        assert!(edits_of(&d, &retarget(&n, &tabular::emit(&t)).unwrap()).unwrap().is_empty());
        t.rows[1].cells[1].text = "e".into();
        let edits = edits_of(&d, &retarget(&n, &tabular::emit(&t)).unwrap()).unwrap();
        assert_eq!(edits.iter().map(|e| e.2.as_str()).collect::<Vec<_>>(), ["e"], "{edits:?}");
        t.cols[1].align = "X".into();
        assert!(tabular::to_tabularx(&mut t));
        let out = print_one(&d, &retarget(&n, &tabular::emit(&t)).unwrap());
        assert_eq!(
            out,
            "% before\n\\begin{tabularx}{\\linewidth}[t]{|l|X|} % keep\n  a  &  b \\\\ \\hline\n  c & e \\\\ % note\n\\end{tabularx}\nafter\n"
        );
    }

    /// The float dialog: placement letters replaced, added after the name, dropped with their brackets.
    #[test]
    fn a_float_prints_its_placement() {
        let fig = "\\begin{figure}[ht] % here\n\\centering x\n\\end{figure}";
        let (d, mut n) = opened(fig, &[]);
        n.args[0].text = "tb!".into();
        assert_eq!(print_one(&d, &n), format!("% before\n{}\nafter\n", fig.replace("[ht]", "[tb!]")));
        n.args[0].text = String::new();
        assert_eq!(print_one(&d, &n), format!("% before\n{}\nafter\n", fig.replace("[ht]", "")));
        let (d, mut n) = opened(&fig.replace("[ht]", ""), &[]);
        n.args.insert(0, Arg::text('[', "p"));
        assert_eq!(print_one(&d, &n), format!("% before\n{}\nafter\n", fig.replace("[ht]", "[p]")));
    }

    /// The image dialog: a value changed in place, its list's separator kept; moved keys (graphicx
    /// reads them in order) rewrite the list in that separator.
    #[test]
    fn an_image_prints_its_keys() {
        let img = "\\includegraphics[trim=1cm 2 3 4,clip,angle=90,width=3cm]{fig}";
        let (d, mut n) = opened(img, &[0]);
        n.args[0].keys.as_mut().unwrap()[2].value = Some("180".into());
        assert_eq!(edits_of(&d, &n).unwrap().iter().map(|e| e.2.as_str()).collect::<Vec<_>>(), ["180"]);
        n.args[0].keys.as_mut().unwrap().swap(2, 3);
        assert!(print_one(&d, &n).contains("[trim=1cm 2 3 4,clip,width=3cm,angle=180]{fig}"));
    }

    /// A new key lands where the edited list has it, before or between the written ones: graphicx reads
    /// `angle, width` and `width, angle` as two sizes. Before, every new key went to the end.
    #[test]
    fn a_new_key_stands_where_the_list_has_it() {
        let key = |k: &str, v: &str| Key { key: k.into(), value: Some(v.into()) };
        let (d, mut n) = opened("\\includegraphics[width=3cm,page=2]{fig}", &[0]);
        let keys = n.args[0].keys.as_mut().unwrap();
        keys.insert(1, key("height", "1cm"));
        keys.insert(0, key("angle", "90"));
        keys[1].value = Some("4cm".into());
        assert!(print_one(&d, &n).contains("[angle=90,width=4cm,height=1cm,page=2]{fig}"), "{}", print_one(&d, &n));
        n.args[0].keys.as_mut().unwrap().remove(1);
        assert!(print_one(&d, &n).contains("[angle=90,height=1cm,page=2]{fig}"), "{}", print_one(&d, &n));
    }

    /// The tree dialog: the environment's body set, its bracket tree no argument, only the
    /// bytes that differ written.
    #[test]
    fn a_tree_prints_its_body() {
        let tree = "\\begin{forest}\n  [VP [DP] [V]] % s\n\\end{forest}";
        let d = doc(tree);
        let body = 9 + "\\begin{forest}".len()..9 + tree.len() - "\\end{forest}".len();
        let mut n = env(&d, 9, body, false).unwrap();
        assert!(n.args.is_empty(), "{n:?}");
        n.body = n.body.replace("[V]", "[V [x]]");
        assert_eq!(edits_of(&d, &n).unwrap().iter().map(|e| e.2.as_str()).collect::<Vec<_>>(), [" [x]"]);
        assert_eq!(print_one(&d, &n), format!("% before\n{}\nafter\n", tree.replace("[V]", "[V [x]]")));
    }

    /// Arguments by position: a dropped `{…}` goes with its braces, an unwritten empty `{}` is
    /// written after the argument before it, a renamed environment changes both ends only.
    #[test]
    fn arguments_drop_and_insert_by_position() {
        let tab = "\\begin{tabular}[t]{ll} % keep\na & b\n\\end{tabular}";
        let (d, mut n) = opened(tab, &[]);
        n.name = "center".into();
        n.args.iter_mut().for_each(|a| a.drop = true);
        assert_eq!(print_one(&d, &n), "% before\n\\begin{center} % keep\na & b\n\\end{center}\nafter\n");
        let (d, mut n) = opened(tab, &[]);
        n.name = "tabularx".into();
        n.args[0].drop = true;
        n.args.push(Arg::text('{', ""));
        assert_eq!(print_one(&d, &n), "% before\n\\begin{tabularx}{ll}{} % keep\na & b\n\\end{tabularx}\nafter\n");
        let mut new = Node::call("c", &["x", "y"], Position::new(0, 0));
        new.args[1].drop = true;
        assert_eq!(canonical(&new), "\\c{x}\n");
    }

    /// The color picker: a name in its place as a text node, the command's `[model]` added.
    #[test]
    fn a_color_prints_in_place() {
        let d = doc("\\color{brand} x");
        let name = Node {
            kind: Kind::Text,
            range: Some(span(&d, 16, 21)),
            text: "brand".into(),
            body: "red!40".into(),
            body_at: Some((0, 5)),
            ..Node::default()
        };
        assert_eq!(print_one(&d, &name), "% before\n\\color{red!40} x\nafter\n");
        // letters of several bytes: the whole text goes, whatever the page counted (its tail stayed, 2026-12-19)
        for body_at in [None, Some((0, 6)), Some((0, 1))] {
            let d = doc("\\color{Ärgerü} x");
            let name = Node { range: Some(span(&d, 16, 24)), text: "Ärgerü".into(), body_at, ..name.clone() };
            assert_eq!(print_one(&d, &name), "% before\n\\color{red!40} x\nafter\n");
        }
        let mut own = read(&d, 9, &[], true).unwrap();
        own.args[0] = Arg::text('[', "HTML");
        own.args[1].text = "FF0000".into();
        assert_eq!(print_one(&d, &own), "% before\n\\color[HTML]{FF0000} x\nafter\n");
    }

    /// A `.bib` entry: a value edited keeps its delimiters (quotes, braces), a bare month
    /// stays a constant, a quoted comma splits nothing, `%` is text; a field added follows
    /// the last in the entry's indent, the type and key change in place.
    #[test]
    fn a_bib_entry_prints_through_the_printer() {
        let bib = "@Article{knuth84,\n  author = \"Knuth, D. E.\",\n  title  = {Literate Programming},\n  url    = {http://x.org/a%20b},\n  month  = jan # \" 1\",\n  year   = 1984,\n}\n";
        let d = Text::new(bib.to_string());
        let n = entry(&d, 0).expect("an entry");
        assert_eq!((n.name.as_str(), n.args[0].text.as_str()), ("Article", "knuth84"));
        let keys = list(&n);
        assert_eq!(
            keys.iter().map(|k| k.key.as_str()).collect::<Vec<_>>(),
            ["author", "title", "url", "month", "year"]
        );
        assert_eq!(keys[0].value.as_deref(), Some("Knuth, D. E."));
        assert_eq!(keys[2].value.as_deref(), Some("http://x.org/a%20b"));
        assert_eq!(n.args[1].bare, ["month", "year"]);
        let printed = |n: &Node| {
            let (edits, _) = printed_bib(&d, n);
            write(bib, &edits)
        };
        assert_eq!(printed(&n), bib, "untouched");
        let mut e = n.clone();
        let fields = e.args[1].keys.as_mut().unwrap();
        fields[0].value = Some("Knuth, Donald E.".into());
        fields[1].value = Some("Literate {P}rogramming".into());
        fields[4].value = Some("1986".into());
        fields.remove(2);
        fields.push(Key { key: "pages".into(), value: Some("97--111".into()) });
        e.name = "inproceedings".into();
        e.args[0].text = "knuth86".into();
        assert_eq!(
            printed(&e),
            "@inproceedings{knuth86,\n  author = \"Knuth, Donald E.\",\n  title  = {Literate {P}rogramming},\n  month  = jan # \" 1\",\n  year   = 1986,\n  pages = {97--111},\n}\n"
        );
        // a value no longer bare is braced; a new entry prints whole
        let mut e = n.clone();
        e.args[1].keys.as_mut().unwrap()[4].value = Some("1984a".into());
        assert!(printed(&e).contains("year   = {1984a},"), "{}", printed(&e));
        let mut fresh = Node {
            kind: Kind::Entry,
            name: "misc".into(),
            at: Some(span(&d, bib.len(), bib.len()).start),
            ..Node::default()
        };
        fresh.args = vec![
            Arg::text('{', "new"),
            Arg {
                bare: vec!["month".into()],
                ..Arg::keys(
                    '{',
                    vec![
                        Key { key: "title".into(), value: Some("T".into()) },
                        Key { key: "month".into(), value: Some("feb".into()) },
                    ],
                )
            },
        ];
        assert!(
            printed(&fresh).ends_with("}\n\n@misc{new,\n  title = {T},\n  month = feb\n}\n"),
            "{}",
            printed(&fresh)
        );
    }

    fn printed_bib(d: &Text, n: &Node) -> (Vec<Edit>, Vec<String>) {
        let (mut edits, notes) = (edits_of(d, n).expect("edits"), Vec::new());
        edits.sort();
        (edits, notes)
    }
}
