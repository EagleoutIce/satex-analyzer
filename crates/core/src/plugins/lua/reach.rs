//! What Lua that did not run to its end may have done to TeX, told from the text of the functions it reaches. A name
//! reaches what any source gives it, unless local there. A function reached by an unspelled name (`t[k]()`) is not
//! seen.

use super::{block_end, is_name, lex};
use crate::analysis::machine::{LuaKey as Key, LuaSet as Set};
use crate::engine::builtins::CodeTable;
use crate::engine::tex::RegKind;
use crate::fixed::{HashMap, HashSet};
use std::collections::BTreeSet;
use std::ops::Range;
use std::rc::Rc;

struct Given {
    at: Range<usize>,
    local: bool,
    function: bool,
    field: bool,
    value: Option<usize>,
}

enum Bind {
    Argument(Vec<String>, usize),
    Each(usize),
    Untold,
}

enum Target {
    Name { at: usize, kept: bool },
    Field { prefix: Range<usize>, key: Option<Key>, by: Option<usize>, kept: bool },
    Handed { table: usize, key: Option<Key>, kept: bool },
    Any,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub(crate) enum Root {
    Global(String),
    Upvalue(String, String),
    Functions,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub(crate) struct Place {
    pub root: Root,
    pub path: Vec<Option<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub(crate) enum Write {
    Global { name: String, kept: bool },
    Globals,
    Upvalue { source: String, name: String },
    Field { places: Option<Vec<Place>>, key: Option<Key>, kept: bool },
}

pub(super) struct Source {
    tokens: Vec<String>,
    given: HashMap<String, Vec<Given>>,
    fields: HashMap<String, String>,
    defines: HashSet<String>,
    varied: HashSet<String>,
    binds: HashMap<String, Vec<Bind>>,
    locals: HashSet<usize>,
    uses: HashMap<String, Vec<usize>>,
    writes: Vec<(usize, Target)>,
    /// It calls `module`: the names it writes may be fields of that table.
    module: bool,
}

#[derive(Default)]
pub(super) struct Reached {
    pub texts: BTreeSet<String>,
    pub names: BTreeSet<String>,
    pub defines: BTreeSet<String>,
    pub sets: Vec<Set>,
    pub writes: BTreeSet<Write>,
    pub prints: bool,
    pub moves: bool,
}

fn at(t: &[String], k: usize) -> &str {
    t.get(k).map_or("", String::as_str)
}

fn before(t: &[String], k: usize) -> &str {
    k.checked_sub(1).map_or("", |k| at(t, k))
}

/// A key a program spells: `x` in `t["x"]`, 35 in `t[35]`.
fn spelled(token: &str) -> Option<Key> {
    let name = token.strip_prefix('"').map(|name| Key::Name(name.to_string()));
    name.or_else(|| token.parse().ok().map(Key::Number))
}

/// Lua manual § 3.4
fn apart(t: &[String], k: usize) -> bool {
    let operand =
        |s: &str| is_name(s) && !matches!(s, "and" | "or" | "not") || s.starts_with(|c: char| c.is_ascii_digit());
    let last = before(t, k);
    (operand(last) || last.starts_with('"') || matches!(last, ")" | "]" | "}"))
        && (operand(at(t, k)) || at(t, k) == "not")
}

fn value_end(t: &[String], from: usize) -> usize {
    let (mut depth, mut k) = (0usize, from);
    while k < t.len() {
        if depth == 0 && k > from && apart(t, k) {
            return k;
        }
        match t[k].as_str() {
            "function" => k = block_end(t, k).unwrap_or(t.len()),
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" if depth == 0 => return k,
            ")" | "]" | "}" => depth -= 1,
            "," if depth == 0 && is_name(at(t, k + 1)) && at(t, k + 2) == "=" => return k,
            "local" | "if" | "for" | "while" | "repeat" | "return" | "end" | "do" | "until" | "else" | "elseif"
            | "then" | "goto" | "break"
                if depth == 0 =>
            {
                return k;
            }
            _ => {}
        }
        k += 1;
    }
    t.len()
}

/// Lua manual § 3.5
#[derive(Default)]
struct Scopes<'t> {
    open: Vec<Vec<&'t str>>,
    later: Vec<(usize, &'t str)>,
}

impl<'t> Scopes<'t> {
    fn holds(&self, name: &str) -> bool {
        self.open.iter().flatten().any(|n| *n == name)
    }

    fn enter(&mut self, t: &'t [String], k: usize) {
        if self.open.is_empty() {
            self.open.push(Vec::new());
        }
        let from = |k: usize, stop: &[&str]| t[k..].iter().position(|s| stop.contains(&s.as_str())).map(|n| k + n);
        let field = k > 0 && matches!(t[k - 1].as_str(), "." | ":");
        let function = k > 0 && t[k] == "(" && self.later.iter().any(|&(at, name)| at == k && name.is_empty());
        match t[k].as_str() {
            _ if field => {}
            "end" | "until" | "elseif" | "else" if self.open.len() > 1 => _ = self.open.pop(),
            "function" => self.later.extend(from(k, &["("]).map(|at| (at, ""))),
            "for" => {
                let (names, at) = (from(k, &["in", "="]), from(k, &["do"]));
                if let (Some(end), Some(at)) = (names, at) {
                    self.later.extend(t[k + 1..end].iter().map(|n| (at, n.as_str())));
                }
            }
            "local" if t.get(k + 1).is_some_and(|s| s != "function") => {
                let end = t[k + 1..].iter().position(|s| !is_name(s) && s != ",").map_or(t.len(), |n| k + 1 + n);
                let end = (k + 2..end).find(|&j| t[j] != "," && t[j - 1] != ",").unwrap_or(end);
                let given = t.get(end).is_some_and(|s| s == "=") && t.get(end + 1).is_some_and(|s| s == "function");
                let at = if given { block_end(t, end + 1).unwrap_or(t.len()) } else { end };
                self.later.extend(t[k + 1..end].iter().map(|n| (at, n.as_str())));
            }
            "local" => self.later.extend(t.get(k + 2).map(|n| (k + 2, n.as_str()))),
            _ => {}
        }
        if function || !field && matches!(t[k].as_str(), "do" | "then" | "else" | "repeat") {
            self.open.push(Vec::new());
        }
        if function {
            if k >= 2 && t[k - 2] == ":" {
                self.later.push((k, "self"));
            }
            let end = from(k, &[")"]).unwrap_or(t.len());
            self.later.extend(t[k + 1..end].iter().map(|n| (k, n.as_str())));
        }
        let scope = self.open.last_mut().expect("the chunk's");
        self.later.retain(|&(at, name)| {
            if at == k && is_name(name) {
                scope.push(name);
            }
            at > k
        });
    }
}

fn closing(t: &[String], k: usize) -> usize {
    let mut depth = 0usize;
    for (j, s) in t.iter().enumerate().skip(k) {
        match s.as_str() {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return j;
                }
            }
            _ => {}
        }
    }
    t.len()
}

fn listed(t: &[String], from: usize) -> Vec<usize> {
    let (mut starts, mut k) = (vec![from], from);
    while k < t.len() {
        match t[k].as_str() {
            "function" => k = block_end(t, k).unwrap_or(t.len()),
            "(" | "[" | "{" => k = closing(t, k),
            ")" | "]" | "}" | ";" | "=" | "do" | "then" | "end" | "local" | "return" | "if" | "for" | "while" => break,
            "," => starts.push(k + 1),
            _ => {}
        }
        k += 1;
    }
    starts
}

fn bodies(t: &[String], range: &Range<usize>) -> Vec<Range<usize>> {
    let (mut found, mut k) = (Vec::new(), range.start);
    while k < range.end {
        if t[k] == "function" {
            let end = block_end(t, k).unwrap_or(t.len());
            found.push(k + 1..end);
            k = end;
        }
        k += 1;
    }
    found
}

fn arguments(t: &[String], open: usize) -> Vec<usize> {
    match at(t, open) {
        "(" if at(t, open + 1) == ")" => Vec::new(),
        "(" => listed(t, open + 1),
        _ => vec![open],
    }
}

fn calls(t: &[String], k: usize) -> bool {
    matches!(at(t, k), "(" | "{") || at(t, k).starts_with('"')
}

fn target(t: &[String], end: usize) -> Option<(usize, Option<usize>)> {
    let (mut k, mut last) = (end.checked_sub(1)?, None);
    loop {
        if matches!(t[k].as_str(), "]" | ")") {
            let mut depth = 0usize;
            k = (0..=k).rev().find(|&j| {
                match t[j].as_str() {
                    ")" | "]" | "}" => depth += 1,
                    "(" | "[" | "{" => depth -= 1,
                    _ => {}
                }
                depth == 0
            })?;
            if t[k] == "[" {
                last.get_or_insert(k);
            }
            let more = is_name(before(t, k)) && !KEYWORDS.contains(&before(t, k)) || matches!(before(t, k), "]" | ")");
            if !more {
                return Some((k, last));
            }
            k -= 1;
            continue;
        }
        if !is_name(&t[k]) {
            return None;
        }
        if !matches!(before(t, k), "." | ":") {
            return Some((k, last));
        }
        last.get_or_insert(k - 1);
        k = k.checked_sub(2)?;
    }
}

/// Lua manual § 3.1
const KEYWORDS: [&str; 22] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in", "local", "nil",
    "not", "or", "repeat", "return", "then", "true", "until", "while",
];

/// Lua manual §§ 6.1, 6.6
const WRITERS: [(&str, usize); 7] = [
    ("rawset", 0),
    ("setmetatable", 0),
    ("table.insert", 0),
    ("table.remove", 0),
    ("table.sort", 0),
    ("table.move", 0),
    ("table.move", 4),
];

impl Source {
    pub fn read(text: &str) -> Source {
        let t = lex(text);
        let (mut given, mut fields) = (HashMap::<String, Vec<Given>>::default(), HashMap::default());
        let mut varied = HashSet::default();
        let (mut binds, mut uses) = (HashMap::<String, Vec<Bind>>::default(), HashMap::<String, Vec<usize>>::default());
        let (mut locals, mut writes, mut scopes) = (HashSet::default(), Vec::new(), Scopes::default());
        let mut open: Vec<&str> = Vec::new();
        let mut library = HashMap::<String, String>::default();
        let mut functions = HashMap::<usize, Vec<String>>::default();
        for k in 0..t.len() {
            scopes.enter(&t, k);
            match t[k].as_str() {
                "(" | "[" | "{" | "function" | "if" | "do" | "repeat" => open.push(&t[k]),
                ")" | "]" | "}" | "end" | "until" => _ = open.pop(),
                name if is_name(name) => {
                    uses.entry(name.to_string()).or_default().push(k);
                    if !matches!(before(&t, k), "." | ":") && scopes.holds(name) {
                        locals.insert(k);
                    }
                }
                _ => {}
            }
            if any_global(&t, k) {
                writes.push((k, Target::Any));
            }
            if let Some(end) = match t[k].as_str() {
                "function" => Some(")"),
                "for" => Some("in"),
                _ => None,
            } {
                varied.extend(t[k + 1..].iter().take_while(|s| *s != end && *s != "=").cloned());
            }
            if t[k] == "function" && is_name(at(&t, k + 1)) {
                let mut name = k + 1;
                while matches!(at(&t, name + 1), "." | ":") && is_name(at(&t, name + 2)) {
                    name += 2;
                }
                let end = block_end(&t, k).unwrap_or(t.len());
                let local = before(&t, k) == "local";
                let field = name > k + 1;
                functions.entry(k).or_default().push(t[name].clone());
                given.entry(t[name].clone()).or_default().push(Given {
                    at: k..end,
                    local,
                    function: true,
                    field,
                    value: Some(k),
                });
                match field {
                    _ if local => {}
                    true => writes.push((
                        k,
                        Target::Field {
                            prefix: k + 1..name - 1,
                            key: Some(Key::Name(t[name].clone())),
                            by: None,
                            kept: false,
                        },
                    )),
                    false => writes.push((k, Target::Name { at: name, kept: false })),
                }
            }
            if t[k] == "for" {
                bind_loop(&t, k, &mut binds);
            }
            if t[k] != "=" || k == 0 {
                continue;
            }
            if open.last() != Some(&"{") {
                assigned(&t, k, &mut writes);
            }
            let (mut names, mut first) = (Vec::new(), k);
            loop {
                let name = before(&t, first);
                if is_name(name) {
                    names.push((
                        name.to_string(),
                        matches!(before(&t, first - 1), "." | ":") || open.last() == Some(&"{"),
                    ));
                    first -= 1;
                    while first >= 2 && t[first - 1] == "." && is_name(&t[first - 2]) {
                        first -= 2;
                    }
                } else if name == "]" && first >= 3 && t[first - 3] == "[" {
                    names.extend(t[first - 2].strip_prefix('"').map(|name| (name.to_string(), true)));
                    break;
                }
                if first < 2 || t[first - 1] != "," || open.last() == Some(&"{") {
                    break;
                }
                first -= 1;
            }
            let (local, function) = (before(&t, first) == "local", at(&t, k + 1) == "function");
            if let [(name, _)] = &names[..]
                && at(&t, k + 1) == "tex"
                && at(&t, k + 2) == "."
                && !matches!(at(&t, k + 4), "." | "[" | "(")
            {
                fields.insert(name.clone(), at(&t, k + 3).to_string());
            }
            let range = k + 1..value_end(&t, k + 1);
            let values = listed(&t, k + 1);
            for ((name, field), n) in names.into_iter().rev().zip(0..) {
                let value = values.get(n).copied();
                if let Some(v) = value {
                    if t[v..].starts_with(&["table".to_string(), ".".to_string()]) && !calls(&t, v + 3) {
                        library.insert(name.clone(), format!("table.{}", at(&t, v + 2)));
                    } else if matches!(at(&t, v), "rawset" | "setmetatable") && !calls(&t, v + 1) {
                        library.insert(name.clone(), t[v].clone());
                    } else if at(&t, v) == "function" {
                        functions.entry(v).or_default().push(name.clone());
                    }
                }
                given.entry(name).or_default().push(Given { at: range.clone(), local, function, field, value });
            }
        }
        for k in (0..t.len()).filter(|&k| t[k] == "function") {
            let names = functions.remove(&k).unwrap_or_default();
            let Some(open) = (k..t.len()).find(|&j| t[j] == "(") else { continue };
            let method = usize::from(open >= 2 && t[open - 2] == ":");
            let bind = |n| if names.is_empty() { Bind::Untold } else { Bind::Argument(names.clone(), n) };
            if method == 1 {
                binds.entry("self".into()).or_default().push(bind(0));
            }
            let own = t[open + 1..].iter().take_while(|s| *s != ")").filter(|s| is_name(s));
            for (name, n) in own.zip(method..) {
                binds.entry(name.clone()).or_default().push(bind(n));
            }
        }
        for k in 0..t.len() {
            let (name, next) = match t[k].as_str() {
                _ if matches!(before(&t, k), "." | ":") => continue,
                "table" if at(&t, k + 1) == "." => (format!("table.{}", at(&t, k + 2)), k + 3),
                name if locals.contains(&k) => match library.get(name) {
                    Some(name) => (name.clone(), k + 1),
                    None => continue,
                },
                name => (name.to_string(), k + 1),
            };
            if at(&t, next) != "(" {
                continue;
            }
            let handed = arguments(&t, next);
            let kept = name == "table.insert" && handed.len() == 2;
            for (_, n) in WRITERS.iter().filter(|(writer, _)| *writer == name) {
                let key = (handed.get(1).filter(|_| name == "rawset"))
                    .filter(|&&key| at(&t, key + 1) == ",")
                    .and_then(|&key| spelled(&t[key]));
                writes.extend(handed.get(*n).map(|&table| (k, Target::Handed { table, key, kept })));
            }
        }
        writes.sort_by_key(|(at, _)| *at);
        let defines = super::defined_names(&t).into_iter().collect();
        let module = (0..t.len()).any(|k| opens_module(&t, k));
        Source { tokens: t, given, fields, defines, varied, binds, locals, uses, writes, module }
    }

    fn key(&self, k: usize) -> Option<Key> {
        let t = &self.tokens;
        if let Some(key) = spelled(at(t, k)) {
            return Some(key);
        }
        let [one] = &self.given.get(at(t, k)).filter(|_| !self.varied.contains(&t[k]))?[..] else { return None };
        let value = one.at.start + if at(t, one.at.start) == t[k] && at(t, one.at.start + 1) == "or" { 2 } else { 0 };
        let more = at(t, value + 1);
        let whole = more.is_empty() || more == ";" || is_name(more) && !matches!(more, "or" | "and");
        at(t, value).strip_prefix('"').filter(|_| one.local && whole).map(|name| Key::Name(name.to_string()))
    }

    /// Whether the write at `k`, to a field named by the variable `by`, makes a field: `new_luafunction` gives a number
    /// no function has, and clears its place itself.
    fn allocated(&self, k: usize, by: Option<usize>) -> bool {
        let allocator =
            self.given.get("new_luafunction").into_iter().flatten().any(|g| g.function && g.at.contains(&k));
        let Some(k) = by.filter(|_| !allocator) else { return allocator };
        let t = &self.tokens;
        let given = self.given.get(&t[k]).map_or(&[][..], Vec::as_slice);
        let new = |g: &Given| {
            let open = g.value.and_then(|v| (v..t.len()).find(|&j| !is_name(&t[j]) && t[j] != "."));
            open.is_some_and(|open| before(t, open) == "new_luafunction" && calls(t, open))
        };
        !given.is_empty() && !self.varied.contains(&t[k]) && given.iter().all(new)
    }

    fn sets(&self, k: usize) -> Option<Set> {
        let t = &self.tokens;
        let (field, next) = match t[k].as_str() {
            "tex" if at(t, k + 1) == "." => (at(t, k + 2), k + 3),
            name if !matches!(before(t, k), "." | ":") => (self.fields.get(name)?.as_str(), k + 1),
            _ => return None,
        };
        let known = before(t, k) == "=" && k >= 2 && self.fields.get(&t[k - 2]).is_some_and(|f| f == field);
        let handed = !known && at(t, next) != "=";
        let written = |k: usize| matches!(at(t, k), "=" | ",");
        if let Some(kind) = kind(field) {
            return match at(t, next) {
                "." => written(next + 2).then(|| Set::Register(kind, Some(Key::Name(at(t, next + 1).to_string())))),
                "[" => {
                    let mut depth = 0usize;
                    let end = (next..t.len()).find(|&k| {
                        depth = match t[k].as_str() {
                            "[" => depth + 1,
                            "]" => depth - 1,
                            _ => depth,
                        };
                        depth == 0
                    })?;
                    let key = (end == next + 2).then(|| self.key(next + 1)).flatten();
                    written(end + 1).then_some(Set::Register(kind, key))
                }
                _ => handed.then_some(Set::Register(kind, None)),
            };
        }
        if let Some(name) = field.strip_prefix("set").or((field == "scantoks").then_some("toks")) {
            let codes = |table| Some(Set::Codes(table));
            match name {
                "catcode" => return codes(None),
                "lccode" => return codes(Some(CodeTable::Lower)),
                "uccode" => return codes(Some(CodeTable::Upper)),
                "sfcode" => return codes(Some(CodeTable::Space)),
                "mathcode" | "mathcodes" => return codes(Some(CodeTable::Math)),
                "delcode" | "delcodes" => return codes(Some(CodeTable::Delimiter)),
                _ => {}
            }
            let first = next + 1 + if at(t, next + 1) == "\"global" { 2 } else { 0 };
            let key = (at(t, next) == "(" && at(t, first + 1) == ",").then(|| self.key(first)).flatten();
            return match (kind(name), key) {
                (Some(_), _) if at(t, next) != "(" && !handed => None,
                (Some(kind), key) => Some(Set::Register(kind, key)),
                (None, Some(Key::Name(name))) if field == "set" => Some(Set::Parameter(name)),
                _ => None,
            };
        }
        (t[k] == "tex" && at(t, next) == "=").then(|| Set::Parameter(field.to_string()))
    }
}

/// Lua 5.1 manual § 5.3
fn opens_module(t: &[String], k: usize) -> bool {
    t[k] == "module" && !matches!(before(t, k), "." | ":" | "local" | "function") && calls(t, k + 1)
}

fn any_global(t: &[String], k: usize) -> bool {
    let field = matches!(before(t, k), "." | ":");
    match t[k].as_str() {
        "\"_G" | "_ENV" => true,
        "module" => opens_module(t, k),
        "_G" if field => true,
        "_G" if before(t, k) == "=" && k >= 2 && t[k - 2] == "__index" => false,
        "_G" => match at(t, k + 1) {
            "." => !is_name(at(t, k + 2)),
            "[" => !(at(t, k + 2).starts_with('"') && at(t, k + 3) == "]"),
            "," => {
                let by_name = k >= 2 && t[k - 1] == "(" && matches!(t[k - 2].as_str(), "rawset" | "rawget");
                !(by_name && at(t, k + 2).starts_with('"') && matches!(at(t, k + 3), "," | ")"))
            }
            _ => true,
        },
        "loadstring" if !field && !matches!(before(t, k), "local" | "function") => true,
        "load" if !field && !matches!(before(t, k), "local" | "function") => {
            at(t, k + 1) != "(" || arguments(t, k + 1).len() < 4
        }
        _ => false,
    }
}

fn assigned(t: &[String], k: usize, writes: &mut Vec<(usize, Target)>) {
    let (mut found, mut end) = (Vec::new(), k);
    while let Some((start, last)) = target(t, end) {
        found.push((start, last, end));
        if before(t, start) != "," {
            break;
        }
        end = start - 1;
    }
    let Some(&(first, ..)) = found.last() else { return };
    if matches!(before(t, first), "local" | "for") {
        return;
    }
    let one = found.len() == 1;
    for (start, last, end) in found {
        let same = one && t[start..end] == t[k + 1..t.len().min(k + 1 + end - start)];
        let kept = same && at(t, k + 1 + end - start) == "or";
        let what = match last {
            None => Target::Name { at: start, kept },
            Some(last) => {
                let literal = if t[last] == "[" { end == last + 3 } else { true };
                let key = match t[last].as_str() {
                    "[" => spelled(at(t, last + 1)).filter(|_| literal),
                    _ => Some(Key::Name(at(t, last + 1).to_string())),
                };
                let appends = t[last] == "["
                    && at(t, last + 1) == "#"
                    && t.get(last + 2..end - 1)
                        .and_then(|key| key.strip_prefix(&t[start..last]))
                        .is_some_and(|k| k == ["+", "1"]);
                let by = Some(last + 1).filter(|&k| t[last] == "[" && literal && is_name(&t[k]));
                Target::Field { prefix: start..last, key, by, kept: kept || appends }
            }
        };
        writes.push((start, what));
    }
}

fn bind_loop(t: &[String], k: usize, binds: &mut HashMap<String, Vec<Bind>>) {
    let names: Vec<&String> = t[k + 1..].iter().take_while(|s| is_name(s) && *s != "in" || *s == ",").collect();
    let list = k + 1 + names.len();
    if at(t, list) != "in" {
        return;
    }
    let each = match (at(t, list + 1), at(t, list + 2)) {
        ("pairs" | "ipairs", "(") => Some(list + 3),
        ("next", ",") => Some(list + 3),
        _ => None,
    };
    for (name, n) in names.into_iter().filter(|s| *s != ",").zip(0..) {
        let bind = each.filter(|_| n == 1).map_or(Bind::Untold, Bind::Each);
        binds.entry(name.clone()).or_default().push(bind);
    }
}

type Partial = (Vec<Place>, bool, usize, usize);

type Expression = (usize, usize, usize);
const WHOLE: usize = usize::MAX;

struct Tables<'s> {
    sources: &'s [(String, Rc<Source>)],
    library: &'s dyn Fn(&str, &str) -> bool,
    known: HashMap<Expression, (Vec<Place>, bool)>,
    partial: HashMap<Expression, Partial>,
    open: HashMap<Expression, (usize, usize)>,
    back: usize,
    count: usize,
    followed: usize,
    told: bool,
}

const EXPRESSIONS: usize = 1 << 15;
const NESTED: usize = 256;
const PLACES: usize = 64;

impl<'s> Tables<'s> {
    fn new(sources: &'s [(String, Rc<Source>)], library: &'s dyn Fn(&str, &str) -> bool) -> Self {
        let (known, partial, open) = Default::default();
        Tables { sources, library, known, partial, open, back: usize::MAX, count: 0, followed: 0, told: true }
    }

    fn value(&mut self, s: usize, k: usize) -> Vec<Place> {
        self.read((s, k, WHOLE))
    }

    fn read(&mut self, expression: Expression) -> Vec<Place> {
        let (s, k, stop) = expression;
        if let Some((places, told)) = self.known.get(&expression) {
            self.told &= told;
            return places.clone();
        }
        if let Some((places, told, followed, back)) = self.partial.get(&expression) {
            self.told &= *told && *followed == self.followed;
            self.back = self.back.min(*back);
            return places.clone();
        }
        if let Some((depth, followed)) = self.open.get(&expression) {
            self.told &= *followed == self.followed;
            self.back = self.back.min(*depth);
            return Vec::new();
        }
        let depth = self.open.len();
        if self.count >= EXPRESSIONS || depth >= NESTED {
            self.told = false;
            return Vec::new();
        }
        self.count += 1;
        self.open.insert(expression, (depth, self.followed));
        let outer = (std::mem::replace(&mut self.told, true), std::mem::replace(&mut self.back, usize::MAX));
        let source = self.sources[s].1.clone();
        let t = &source.tokens;
        let (mut places, end) = match at(t, k) {
            _ if stop != WHOLE => (self.prefix(s, k, stop).0, t.len()),
            "{" => (Vec::new(), closing(t, k) + 1),
            "function" => (Vec::new(), t.len()),
            "(" => {
                let end = closing(t, k) + 1;
                self.told &= !matches!(at(t, end), "." | "[" | ":" | "(");
                (self.value(s, k + 1), end)
            }
            "nil" | "true" | "false" => (Vec::new(), k + 1),
            "not" | "#" | "-" => (Vec::new(), k + 2),
            name if is_name(name) && !KEYWORDS.contains(&name) => self.prefix(s, k, t.len()),
            literal if literal.starts_with('"') || literal.starts_with(|c: char| c.is_ascii_digit()) => {
                (Vec::new(), k + 1)
            }
            _ => {
                self.told = false;
                (Vec::new(), k + 1)
            }
        };
        if matches!(at(t, end), "or" | "and") {
            places.extend(self.value(s, end + 1));
        }
        places.sort();
        places.dedup();
        if places.len() > PLACES {
            places.clear();
            self.told = false;
        }
        self.open.remove(&expression);
        if self.back >= depth {
            self.known.insert(expression, (places.clone(), self.told));
            self.partial.retain(|_, (.., back)| *back < depth);
            self.back = usize::MAX;
        } else {
            self.partial.insert(expression, (places.clone(), self.told, self.followed, self.back));
        }
        self.told &= outer.0;
        self.back = self.back.min(outer.1);
        places
    }

    fn prefix(&mut self, s: usize, k: usize, stop: usize) -> (Vec<Place>, usize) {
        let source = self.sources[s].1.clone();
        let t = &source.tokens;
        let mut places = self.name(s, k);
        let mut j = k + 1;
        let followed = self.followed;
        let (mut owner, mut called) = ("", at(t, k));
        while j < stop {
            let method = at(t, j) == ":";
            if (at(t, j) == "." || method) && is_name(at(t, j + 1)) {
                (owner, called) = (called, at(t, j + 1));
                j += 2;
                if !method && !calls(t, j) {
                    self.followed += 1;
                    places.iter_mut().for_each(|p| p.path.push(Some(called.to_string())));
                    for given in source.given.get(called).into_iter().flatten().filter(|g| g.field && !g.function) {
                        places.extend(given.value.map(|v| self.value(s, v)).unwrap_or_default());
                    }
                }
            } else if at(t, j) == "[" {
                let end = closing(t, j);
                let key = at(t, j + 1).strip_prefix('"').filter(|_| end == j + 2).map(str::to_string);
                self.followed += 1;
                places.iter_mut().for_each(|p| p.path.push(key.clone()));
                (owner, called) = ("", "");
                j = end + 1;
            } else if calls(t, j) {
                self.followed += 1;
                places = self.call(s, (owner, called), j);
                (owner, called) = ("", "");
                j = if at(t, j).starts_with('"') { j + 1 } else { closing(t, j) + 1 };
            } else {
                break;
            }
        }
        self.followed = followed;
        (places, j)
    }

    fn call(&mut self, s: usize, (owner, name): (&str, &str), open: usize) -> Vec<Place> {
        let handed = arguments(&self.sources[s].1.tokens, open);
        let first = handed.first().copied();
        let literal = first.and_then(|k| at(&self.sources[s].1.tokens, k).strip_prefix('"').map(str::to_string));
        match (owner, name, first) {
            ("lua", "get_functions_table", _) => return vec![Place { root: Root::Functions, path: Vec::new() }],
            ("", "require", Some(_)) if literal.is_some() => {
                return vec![Place {
                    root: Root::Global("package".into()),
                    path: vec![Some("loaded".into()), literal],
                }];
            }
            ("", "setmetatable" | "assert", Some(first)) => return self.value(s, first),
            (owner, name, _) if owner != "table" && (self.library)(owner, name) => return Vec::new(),
            _ => {}
        }
        let sources = self.sources;
        let mut found = Vec::new();
        for (i, (_, source)) in sources.iter().enumerate() {
            let own = source.given.get(name).into_iter().flatten().filter(|g| g.function && (i == s || !g.local));
            found.extend(own.map(|g| (i, g.at.clone())));
        }
        self.told &= !found.is_empty();
        let mut places = Vec::new();
        for (i, body) in found {
            let t = &sources[i].1.tokens;
            for k in body.filter(|&k| t[k] == "return" && at(t, k + 1) != "end") {
                places.extend(self.value(i, k + 1));
            }
        }
        places
    }

    fn name(&mut self, s: usize, k: usize) -> Vec<Place> {
        let sources = self.sources;
        let (file, source) = &sources[s];
        let name = &source.tokens[k];
        let local = source.locals.contains(&k);
        let root = if local { Root::Upvalue(file.clone(), name.clone()) } else { Root::Global(name.clone()) };
        let mut places = vec![Place { root, path: Vec::new() }];
        let given = |i: usize| sources[i].1.given.get(name).into_iter().flatten().filter(|g| !g.field && !g.function);
        for i in if local { s..s + 1 } else { 0..sources.len() } {
            for given in given(i).filter(|g| local || !g.local) {
                if local && given.value.is_some_and(|v| source.tokens[v..].first() == Some(name)) {
                    places.push(Place { root: Root::Global(name.clone()), path: Vec::new() });
                }
                match given.value {
                    Some(value) => places.extend(self.value(i, value)),
                    None => self.told = false,
                }
            }
        }
        for bind in source.binds.get(name).into_iter().flatten().filter(|_| local) {
            match bind {
                Bind::Untold => self.told = false,
                Bind::Each(table) => {
                    self.followed += 1;
                    let mut of = self.value(s, *table);
                    self.followed -= 1;
                    of.iter_mut().for_each(|p| p.path.push(None));
                    places.extend(of);
                }
                Bind::Argument(names, n) => places.extend(self.handed(names, *n)),
            }
        }
        places
    }

    fn handed(&mut self, names: &[String], n: usize) -> Vec<Place> {
        let (sources, mut places, mut called) = (self.sources, Vec::new(), false);
        for name in names {
            for (i, (_, source)) in sources.iter().enumerate() {
                let t = &source.tokens;
                for &k in source.uses.get(name).into_iter().flatten() {
                    if matches!(before(t, k), "function") || at(t, k + 1) == "=" {
                        continue;
                    }
                    let header = (0..k)
                        .rev()
                        .find(|&j| !is_name(&t[j]) && !matches!(t[j].as_str(), "." | ":") || t[j] == "function");
                    if header.is_some_and(|j| t[j] == "function") {
                        continue;
                    }
                    if !calls(t, k + 1) {
                        self.told = false;
                        continue;
                    }
                    called = true;
                    let method = usize::from(before(t, k) == ":");
                    if method > n {
                        match target(t, k - 1) {
                            Some((start, _)) if is_name(&t[start]) => places.extend(self.read((i, start, k - 1))),
                            _ => self.told = false,
                        }
                    } else if let Some(&value) = arguments(t, k + 1).get(n - method) {
                        places.extend(self.value(i, value));
                    }
                }
            }
        }
        self.told &= called;
        places
    }
}

fn written(tables: &mut Tables, s: usize, target: &Target) -> Vec<Write> {
    let sources = tables.sources;
    let (file, source) = &sources[s];
    tables.told = !source.module;
    let (mut places, key, kept) = match target {
        Target::Any => return vec![Write::Globals],
        Target::Name { at, kept } => {
            let name = source.tokens[*at].clone();
            if source.locals.contains(at) {
                return vec![Write::Upvalue { source: file.clone(), name }];
            }
            let field = Write::Field { places: None, key: Some(Key::Name(name.clone())), kept: false };
            return std::iter::once(Write::Global { name, kept: *kept })
                .chain(source.module.then_some(field))
                .collect();
        }
        Target::Field { prefix, key, by, kept } if is_name(&source.tokens[prefix.start]) => {
            let kept = *kept || source.allocated(prefix.start, *by);
            (tables.prefix(s, prefix.start, prefix.end).0, key, kept)
        }
        Target::Field { prefix, key, by, kept } if closing(&source.tokens, prefix.start) + 1 == prefix.end => {
            (tables.value(s, prefix.start + 1), key, *kept || source.allocated(prefix.start, *by))
        }
        Target::Field { key, kept, .. } => {
            tables.told = false;
            (Vec::new(), key, *kept)
        }
        Target::Handed { table, key, kept } => (tables.value(s, *table), key, *kept),
    };
    places.sort();
    places.dedup();
    let whole = |p: &Place, name: &str| p.root == Root::Global(name.into());
    if let [one] = &places[..]
        && whole(one, "_G")
        && one.path.is_empty()
    {
        return vec![match key {
            Some(Key::Name(name)) => Write::Global { name: name.clone(), kept },
            _ => Write::Globals,
        }];
    }
    places.retain(|p| !whole(p, "tex"));
    let any = (!tables.told && matches!(key, Some(Key::Name(_)))).then(|| Write::Field {
        places: None,
        key: key.clone(),
        kept: false,
    });
    let told = (!places.is_empty()).then(|| Write::Field { places: Some(places), key: key.clone(), kept });
    let root = match target {
        Target::Field { prefix, .. } if is_name(&source.tokens[prefix.start]) => Some(prefix.start),
        _ => None,
    };
    let root = root.filter(|at| !source.locals.contains(at));
    let named = root.map(|at| Write::Global { name: source.tokens[at].clone(), kept: true });
    any.into_iter().chain(told).chain(named).collect()
}

fn kind(name: &str) -> Option<RegKind> {
    Some(match name {
        "count" => RegKind::Count,
        "dimen" => RegKind::Dimen,
        "skip" | "glue" => RegKind::Skip,
        "muskip" | "muglue" => RegKind::MuSkip,
        "toks" => RegKind::Toks,
        "attribute" => RegKind::Attribute,
        "box" => RegKind::Box,
        _ => return None,
    })
}

fn is_module(path: &str, name: &str) -> bool {
    let name = name.strip_suffix(".lua").unwrap_or(name);
    let path = path.strip_suffix(".lua").unwrap_or(path);
    !name.is_empty() && (path.ends_with(name) || path.ends_with(&name.replace('.', "/")))
}

pub(super) struct Sources {
    pub all: Vec<(String, Rc<Source>)>,
    pub function: Option<usize>,
    pub loaded: HashSet<String>,
    pub stopped: Vec<String>,
}

pub(super) fn reached(
    Sources { all: sources, function, loaded, stopped }: &Sources,
    library: impl Fn(&str, &str) -> bool,
) -> Reached {
    let mut out = Reached::default();
    let (mut words, mut makes_tokens) = (BTreeSet::new(), false);
    let (mut seen, mut wrote) = (HashSet::default(), HashSet::default());
    let mut todo: Vec<(usize, Range<usize>, bool)> = Vec::new();
    if let Some((_, source)) = sources.first() {
        let tokens = &source.tokens;
        let start = |nth: usize| (0..tokens.len()).filter(|&k| tokens[k] == "function").nth(nth.checked_sub(1)?);
        todo.push(match function.map(start) {
            None => (0, 0..tokens.len(), true),
            Some(Some(k)) => (0, k + 1..block_end(tokens, k).unwrap_or(tokens.len()), true),
            Some(None) => (0, 0..tokens.len(), false),
        });
    }
    todo.extend(
        (sources.iter().enumerate().skip(1))
            .filter(|(_, (path, _))| stopped.contains(path))
            .map(|(i, s)| (i, 0..s.1.tokens.len(), true)),
    );
    let mut tables = Tables::new(sources, &library);
    let mut write = |s: usize, range: &Range<usize>, runs: bool, out: &mut Reached| {
        let source = &sources[s].1;
        let bodies = if runs { vec![range.clone()] } else { bodies(&source.tokens, range) };
        for body in bodies {
            let from = source.writes.partition_point(|(at, _)| *at < body.start);
            let inside = source.writes.iter().enumerate().skip(from).take_while(|(_, (at, _))| *at < body.end);
            for (w, (_, text)) in inside {
                if wrote.insert((s, w)) {
                    out.writes.extend(written(&mut tables, s, text));
                }
            }
        }
    };
    while let Some((s, range, runs)) = todo.pop() {
        if !seen.insert((s, range.clone(), runs)) {
            continue;
        }
        let source = &sources[s].1;
        let t = &source.tokens;
        write(s, &range, runs, &mut out);
        for k in range {
            if let Some(set) = source.sets(k)
                && !out.sets.contains(&set)
            {
                out.sets.push(set);
            }
            makes_tokens |= matches!(t[k].as_str(), "create" | "put_next");
            out.prints |= matches!(t[k].as_str(), "print" | "sprint" | "tprint" | "cprint" | "write");
            out.moves |= t[k] == "chdir";
            let text = t[k].strip_prefix('"');
            if let Some(text) = text {
                if text.contains('\\') {
                    out.texts.insert(text.to_string());
                } else if !text.is_empty() && !text.contains(char::is_whitespace) {
                    words.insert(text.to_string());
                }
                if source.defines.contains(text) {
                    out.defines.insert(text.to_string());
                }
                let loads = k.checked_sub(if before(t, k) == "(" { 2 } else { 1 }).map_or("", |k| at(t, k));
                if matches!(loads, "dofile" | "loadfile") || loads == "require" && !loaded.contains(text) {
                    let files = sources.iter().enumerate().filter(|(_, (path, _))| is_module(path, text));
                    todo.extend(files.map(|(i, (_, source))| (i, 0..source.tokens.len(), true)));
                }
            }
            let keyed = text.filter(|_| before(t, k) == "[" && at(t, k + 1) == "]");
            let field = keyed.is_some() || matches!(before(t, k), "." | ":");
            let Some(name) = keyed.or(Some(t[k].as_str()).filter(|name| is_name(name))) else { continue };
            if matches!(at(t, k + 1), "." | ":") {
                continue;
            }
            if field && k >= 2 && library(&t[k - 2], name) && !(k >= 3 && matches!(t[k - 3].as_str(), "." | ":")) {
                continue;
            }
            let given = |i: usize| sources[i].1.given.get(name).into_iter().flatten().map(move |g| (i, g));
            let mut own = Vec::new();
            if !field {
                own.extend(given(s).map(|(i, g)| (i, g.at.clone())));
            }
            if own.is_empty() {
                let called = matches!(at(t, k + 1), "(" | "{") || at(t, k + 1).starts_with('"');
                let all = (0..sources.len()).flat_map(given).filter(|(_, g)| !g.local && (g.function || called));
                own.extend(all.map(|(i, g)| (i, g.at.clone())));
            }
            todo.extend(own.into_iter().map(|(i, at)| (i, at, false)));
        }
    }
    if makes_tokens {
        out.names = words;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(texts: &[&str]) -> Reached {
        let all =
            (texts.iter().enumerate()).map(|(i, text)| (format!("/m{i}.lua"), Rc::new(Source::read(text)))).collect();
        let loaded = ["done".to_string()].into_iter().collect();
        let sources = Sources { all, function: None, loaded, stopped: Vec::new() };
        reached(&sources, |library, _| matches!(library, "tex" | "token" | "string" | "node"))
    }

    #[test]
    fn a_method_called_on_its_own_receiver_ends() {
        let module = "local T = {}\nfunction T.go(o) o:go() o.next:go() end\nfunction run() T:go() end";
        let printing =
            format!("{module} function T.say(o) o:say() tex.sprint('\\\\yes') end function top() T:say() end");
        of(&["run()", module]);
        assert!(of(&["top()", &printing]).texts.contains("\\yes"), "the rest is still read");
    }

    #[test]
    fn a_call_reaches_the_functions_it_names() {
        let module = r#"m = {}
            local function yes() tex.sprint("\\yes") end
            local t = { no = function() tex.sprint("\\no") end, other = function() tex.sprint("\\other") end }
            function m.check(x) if f(x) then yes() else t.no() end end
            function m.unrelated() tex.sprint("\\unrelated") tex.count[1] = 2 end"#;
        let found = of(&["m.check(1)", module]);
        assert!(found.sets.is_empty(), "{:?}", found.sets);
        assert_eq!(found.texts.into_iter().collect::<Vec<_>>(), ["\\no", "\\yes"]);
        assert!(of(&["m['unrelated']()", module]).texts.contains("\\unrelated"));
        assert!(of(&["require 'm1'", module]).texts.contains("\\unrelated"), "loading a module runs its text");
        let definer = "local function def(name) token.set_macro(name, 'x') end function go() def('a') end def('b')";
        assert_eq!(of(&["go()", definer]).defines.into_iter().collect::<Vec<_>>(), ["a"]);
    }

    #[test]
    fn a_value_ends_where_the_next_statement_begins() {
        let file = r#"local cprint = tex.cprint
            tex.count[1] = 2
            local made = f 'x' .. g { 1 }
            tex.count[2] = 2"#;
        for text in ["cprint(12, 'b')", "print(made)"] {
            let found = of(&[text, file]);
            assert!(found.sets.is_empty(), "{text}: {:?}", found.sets);
        }
        let t = lex("x = f 'x' .. g { 1 } h()");
        assert_eq!(at(&t, value_end(&t, 2)), "h");
    }

    #[test]
    fn what_lua_sets_through_tex() {
        let named = |name: &str| Some(Key::Name(name.into()));
        let cases: &[(&str, &[Set])] = &[
            ("tex.count[3] = 1", &[Set::Register(RegKind::Count, Some(Key::Number(3)))]),
            ("tex.dimen.foo = 1", &[Set::Register(RegKind::Dimen, named("foo"))]),
            ("tex.toks[f(1)] = 'x'", &[Set::Register(RegKind::Toks, None)]),
            ("tex.setcount('global', 'foo', 1)", &[Set::Register(RegKind::Count, named("foo"))]),
            ("local set, n = tex.setcount set(n, 1)", &[Set::Register(RegKind::Count, None)]),
            ("local set = tex.setcount set('foo', 1)", &[Set::Register(RegKind::Count, named("foo"))]),
            ("local n = n or 'foo' tex.setattribute(n, 1)", &[Set::Register(RegKind::Attribute, named("foo"))]),
            ("fill(tex.count)", &[Set::Register(RegKind::Count, None)]),
            ("local count = tex.count local x = count[1] + tex.dimen.foo", &[]),
            ("tex.hsize = 5", &[Set::Parameter("hsize".into())]),
            ("tex.setcatcode(64, 11)", &[Set::Codes(None)]),
            ("if tex.hsize == 5 then tex.print(1) end", &[]),
        ];
        for (text, sets) in cases {
            assert_eq!(of(&[*text]).sets, *sets, "{text}");
        }
    }

    #[test]
    fn only_assignments_name_globals() {
        let globals = |text: &str| -> Vec<(String, bool)> {
            let name = |w| match w {
                Write::Global { name, kept } => Some((name, kept)),
                Write::Globals => Some(("*".into(), false)),
                _ => None,
            };
            of(&[text]).writes.into_iter().filter_map(name).collect()
        };
        let one = |name: &str, kept| vec![(name.to_string(), kept)];
        for (text, name) in [
            ("n = 1", "n"),
            ("function n() end", "n"),
            ("_G.n = 1", "n"),
            ("_G['n'] = 1", "n"),
            ("rawset(_G, 'n', 1)", "n"),
            ("do local n = 1 end n = 2", "n"),
            ("local n = function() n = 1 end", "n"),
            ("local f = function(m) end n = 1", "n"),
            ("local m n = 1", "n"),
            ("_G[k] = 1", "*"),
            ("load(s)()", "*"),
            ("module('m')", "*"),
        ] {
            assert_eq!(globals(text), one(name, false), "{text}");
        }
        assert_eq!(globals("c = c or {}"), one("c", true), "a set value stays");
        assert_eq!(globals("t.v.w = 1"), one("t", true), "a table that is there stays");
        assert_eq!(globals("n, t.v = 1, 2"), [one("n", false), one("t", true)].concat(), "each of a list");
        for text in [
            "local x = pcall(require, 'm') f(module.name, y) local function g(module, z) end",
            "if n == 1 then end",
            "local f = function(n, package) if n then package = 1 else n = 2 end end",
            "local a, b a = 1 for i, v in g() do v = 1 end local function h() b = 2 end",
            "local t = { n = 1, m = 2 }",
            "local x = _G.n",
        ] {
            assert_eq!(globals(text), [], "{text}");
        }
    }

    #[test]
    fn a_field_is_written_in_the_tables_its_text_gives() {
        let global = |path: &[Option<&str>]| Place {
            root: Root::Global("t".into()),
            path: path.iter().map(|f| f.map(str::to_string)).collect(),
        };
        let places = |text: &str| -> Vec<(Option<Vec<Place>>, Option<Key>)> {
            let field = |w| match w {
                Write::Field { places, key, .. } => Some((places, key)),
                _ => None,
            };
            of(&[text]).writes.into_iter().filter_map(field).collect()
        };
        let v = || Some(Key::Name("v".into()));
        for (text, place, key) in [
            ("t.v = 1", global(&[]), v()),
            ("t['v'] = 1", global(&[]), v()),
            ("t[k] = 1", global(&[]), None),
            ("t[35] = 1", global(&[]), Some(Key::Number(35))),
            ("(t)[35] = 1", global(&[]), Some(Key::Number(35))),
            ("t.a.v = 1", global(&[Some("a")]), v()),
            ("t[k].v = 1", global(&[None]), v()),
            ("function t.v() end", global(&[]), v()),
            ("rawset(t, 'v', 1)", global(&[]), v()),
            ("local insert = table.insert insert(t, 1)", global(&[]), None),
            ("lua.get_functions_table()[k] = 1", Place { root: Root::Functions, path: Vec::new() }, None),
            (
                "(lua.get_functions_table())[35] = 1",
                Place { root: Root::Functions, path: Vec::new() },
                Some(Key::Number(35)),
            ),
        ] {
            assert_eq!(places(text), [(Some(vec![place]), key)], "{text}");
        }
        for text in [
            "local u = t u.v = 1",
            "local u = t or {} u.v = 1",
            "local t = t t.v = 1",
            "local function f(x) x.v = 1 end f(t)",
            "local f = function(a, x) x.v = 1 end f(1, t)",
            "local function f() return t end f().v = 1",
            "local m = {} function m:set() self.v = 1 end m.set(t)",
        ] {
            let found = places(text);
            assert!(
                found.iter().any(|(p, k)| *k == v() && p.iter().flatten().any(|p| *p == global(&[]))),
                "{text}: {found:?}"
            );
            assert!(found.iter().all(|(p, _)| p.is_some()), "{text}: every table is told, {found:?}");
        }
        for text in ["module('m') v = 1", "module('m') t.v = 1"] {
            assert!(places(text).contains(&(None, v())), "{text}: a field of the module");
        }
        let kept =
            |text: &str| of(&[text]).writes.iter().any(|w| matches!(w, Write::Field { key: None, kept: true, .. }));
        for text in [
            "t[#t+1] = 1",
            "table.insert(t, 1)",
            "local id = luatexbase.new_luafunction'x' t[id] = f",
            "local function new_luafunction() t[c[n]] = false return c[n] end",
        ] {
            assert!(kept(text), "{text}: a new field");
        }
        for text in ["t[#t] = 1", "table.insert(t, 1, 1)", "local id = 3 t[id] = f"] {
            assert!(!kept(text), "{text}: a field that may be there");
        }
        let each = places("for _, x in pairs(t) do x.v = 1 end");
        assert!(each.iter().any(|(p, _)| p.iter().flatten().any(|p| *p == global(&[None]))), "{each:?}");
        assert!(places("function set(x) x.v = 1 end add(set)").contains(&(None, v())), "a callback's table is any");
        assert!(
            places("local x = node.new('glyph') x.y = 1").iter().all(|(p, _)| p.is_some()),
            "no table of the state"
        );
    }
}
