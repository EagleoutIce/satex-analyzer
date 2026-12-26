//! What Lua text that did not run to its end may have done to TeX, told by the text of the functions it reaches.
//!
//! A name reaches what its source or, unless local there, any source gives it: every function and value of that name.
//! That is more than Lua calls. A function reached by a name the text does not spell (`t[k]()`) is not seen.
//!
//! What the code reached may write of the Lua state is told by [`Write`]: a global, a local that lives on in functions, or
//! a field of the tables its text names ([`Place`]), each found in the state as it stands ([`super::run`]). A table the
//! text does not tell (what a callback is handed) may be any that has the field. A field without a known name of such a
//! table is not followed: the `lua-output` or `lua-function` gap of the run stands for it.

use super::{block_end, is_name, lex};
use crate::analysis::machine::{LuaKey as Key, LuaSet as Set};
use crate::engine::builtins::CodeTable;
use crate::engine::tex::RegKind;
use crate::fixed::{HashMap, HashSet};
use std::collections::BTreeSet;
use std::ops::Range;
use std::rc::Rc;

/// A function or value a source names.
struct Given {
    at: Range<usize>,
    local: bool,
    function: bool,
    /// Given to `t.name`, not to `name`.
    field: bool,
    /// Where the value itself starts, `None` where a call gives several names their values.
    value: Option<usize>,
}

/// Where a parameter or a loop variable gets its value.
enum Bind {
    /// The argument at this place of a call of one of the functions' names.
    Argument(Vec<String>, usize),
    /// A field of the table whose expression starts here (`for _, v in pairs(t)`).
    Each(usize),
    Untold,
}

/// A write in a text, by the tokens that name what is written.
enum Target {
    /// `n = …`: the token. `kept`: `n = n or …` keeps a value that is set.
    Name { at: usize, kept: bool },
    /// `prefix.key = …`: where the prefix starts and ends, and the name that is the key of `t[k] = …`.
    Field { prefix: Range<usize>, key: Option<String>, by: Option<usize>, kept: bool },
    /// `rawset(t, key, …)`, `table.insert(t, …)`: where the argument starts.
    Handed { table: usize, key: Option<String>, kept: bool },
    /// Any global.
    Any,
}

/// The start of a [`Place`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub(crate) enum Root {
    Global(String),
    /// The local `.1` that functions of the source `.0` hold on to.
    Upvalue(String, String),
    /// The table `lua.get_functions_table` returns.
    Functions,
}

/// Tables of the Lua state: the fields to follow from a root, `None` for any field.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub(crate) struct Place {
    pub root: Root,
    pub path: Vec<Option<String>>,
}

/// What Lua code may write of the Lua state. `kept`: a value that is set stays, so a field without a name is a new one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub(crate) enum Write {
    Global {
        name: String,
        kept: bool,
    },
    /// Any global.
    Globals,
    Upvalue {
        source: String,
        name: String,
    },
    /// Field `key` (`None`: any) of the tables at `places`, or of any table that has it.
    Field {
        places: Option<Vec<Place>>,
        key: Option<String>,
        kept: bool,
    },
}

/// A Lua text: its tokens, what it gives names, and its names for fields of `tex` (`local setcount = tex.setcount`).
pub(super) struct Source {
    tokens: Vec<String>,
    given: HashMap<String, Vec<Given>>,
    fields: HashMap<String, String>,
    /// The control sequences it defines through the token library ([`super::defined_names`]).
    defines: HashSet<String>,
    /// The names of parameters and loop variables: any value.
    varied: HashSet<String>,
    binds: HashMap<String, Vec<Bind>>,
    /// The tokens that name a local.
    locals: HashSet<usize>,
    /// Where each name stands.
    uses: HashMap<String, Vec<usize>>,
    /// The writes, by where they stand.
    writes: Vec<(usize, Target)>,
}

/// What the code reached may do.
#[derive(Default)]
pub(super) struct Reached {
    /// The strings that hold a backslash: it may print them.
    pub texts: BTreeSet<String>,
    /// The names it may make tokens of and put back.
    pub names: BTreeSet<String>,
    /// The names it may define through the token library.
    pub defines: BTreeSet<String>,
    pub sets: Vec<Set>,
    /// What it may write of the Lua state.
    pub writes: BTreeSet<Write>,
    /// It may print, or change the directory of the run.
    pub prints: bool,
    pub moves: bool,
}

fn at(t: &[String], k: usize) -> &str {
    t.get(k).map_or("", String::as_str)
}

fn before(t: &[String], k: usize) -> &str {
    k.checked_sub(1).map_or("", |k| at(t, k))
}

/// Whether a new expression begins at `k`: an operand right behind another one (Lua manual § 3.4). A string or a bracket
/// there is a call or an index.
fn apart(t: &[String], k: usize) -> bool {
    let operand =
        |s: &str| is_name(s) && !matches!(s, "and" | "or" | "not") || s.starts_with(|c: char| c.is_ascii_digit());
    let last = before(t, k);
    (operand(last) || last.starts_with('"') || matches!(last, ")" | "]" | "}"))
        && (operand(at(t, k)) || at(t, k) == "not")
}

/// Where the value starting at `from` ends: at the next statement, the next field of the table it stands in, or the end of
/// the block.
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

/// The local names of Lua text where a walk over its tokens stands (Lua manual § 3.5).
#[derive(Default)]
struct Scopes<'t> {
    /// Per open block, innermost last. The chunk's own come first.
    open: Vec<Vec<&'t str>>,
    /// Names whose scope begins at a later token: a function's parameters, a loop's variables with their `do`, and
    /// `local f = function … end`, whose text still reads the global `f`.
    later: Vec<(usize, &'t str)>,
}

impl<'t> Scopes<'t> {
    fn holds(&self, name: &str) -> bool {
        self.open.iter().flatten().any(|n| *n == name)
    }

    /// Walks onto token `k` of `t`.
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
            // The empty name marks where the parameters begin.
            "function" => self.later.extend(from(k, &["("]).map(|at| (at, ""))),
            "for" => {
                let (names, at) = (from(k, &["in", "="]), from(k, &["do"]));
                if let (Some(end), Some(at)) = (names, at) {
                    self.later.extend(t[k + 1..end].iter().map(|n| (at, n.as_str())));
                }
            }
            "local" if t.get(k + 1).is_some_and(|s| s != "function") => {
                let end = t[k + 1..].iter().position(|s| !is_name(s) && s != ",").map_or(t.len(), |n| k + 1 + n);
                // A list without `=` runs into the next statement's first name.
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

/// Where the bracket at `k` closes.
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

/// Where each expression of the list starting at `from` starts.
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

/// The bodies of the outermost functions in `range`, without the name each is given to.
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

/// The arguments of the call whose function's name ends before `open`: a list, or one string or table.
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

/// Where the assignment target that ends before `end` starts, and where its last field does (`.` or `[`).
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
            // `f(x).y`, `t[1][2]`: what is called or indexed stands before.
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

/// Lua manual § 3.1.
const KEYWORDS: [&str; 22] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "goto", "if", "in", "local", "nil",
    "not", "or", "repeat", "return", "then", "true", "until", "while",
];

/// The functions of Lua's library that write to a table they are handed, with the place of that argument
/// (Lua manual §§ 6.1, 6.6).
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
        // The brackets and blocks open: a `=` right in a `{` names a field of the new table.
        let mut open: Vec<&str> = Vec::new();
        // The functions of Lua's library a local is a name for.
        let mut library = HashMap::<String, String>::default();
        // Where each function starts, and its names.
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
            // `function a.b:c(`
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
                        Target::Field { prefix: k + 1..name - 1, key: Some(t[name].clone()), by: None, kept: false },
                    )),
                    false => writes.push((k, Target::Name { at: name, kept: false })),
                }
            }
            if t[k] == "for" {
                bind_loop(&t, k, &mut binds);
            }
            // `a, b.c = …`, `t["a"] = …`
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
                // In a table, what stands before the comma is the last field's value.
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
            // The names were read from the last on.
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
            // `rawset(`, `table.insert(`, or a name for one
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
            // `table.insert(t, v)` appends, with a place it moves the rest.
            let kept = name == "table.insert" && handed.len() == 2;
            for (_, n) in WRITERS.iter().filter(|(writer, _)| *writer == name) {
                let key = (handed.get(1).filter(|_| name == "rawset"))
                    .filter(|&&key| at(&t, key + 1) == ",")
                    .and_then(|&key| t[key].strip_prefix('"').map(str::to_string));
                writes.extend(handed.get(*n).map(|&table| (k, Target::Handed { table, key, kept })));
            }
        }
        writes.sort_by_key(|(at, _)| *at);
        let defines = super::defined_names(&t).into_iter().collect();
        Source { tokens: t, given, fields, defines, varied, binds, locals, uses, writes }
    }

    /// The register the token at `k` names: a number, a string, or a name whose one value here is a string, also after
    /// `x or`, where only this source gives `x` a value.
    fn key(&self, k: usize) -> Option<Key> {
        let t = &self.tokens;
        if let Some(name) = at(t, k).strip_prefix('"') {
            return Some(Key::Name(name.to_string()));
        }
        if let Ok(n) = at(t, k).parse() {
            return Some(Key::Number(n));
        }
        let [one] = &self.given.get(at(t, k)).filter(|_| !self.varied.contains(&t[k]))?[..] else { return None };
        let value = one.at.start + if at(t, one.at.start) == t[k] && at(t, one.at.start + 1) == "or" { 2 } else { 0 };
        let more = at(t, value + 1);
        let whole = more.is_empty() || more == ";" || is_name(more) && !matches!(more, "or" | "and");
        at(t, value).strip_prefix('"').filter(|_| one.local && whole).map(|name| Key::Name(name.to_string()))
    }

    /// Whether the name at `k` holds only numbers `luatexbase.new_luafunction` gave (ltluatex): slots no one else has.
    fn allocated(&self, k: usize) -> bool {
        let t = &self.tokens;
        let given = self.given.get(&t[k]).map_or(&[][..], Vec::as_slice);
        let new = |g: &Given| {
            let open = g.value.and_then(|v| (v..t.len()).find(|&j| !is_name(&t[j]) && t[j] != "."));
            open.is_some_and(|open| before(t, open) == "new_luafunction" && calls(t, open))
        };
        !given.is_empty() && !self.varied.contains(&t[k]) && given.iter().all(new)
    }

    /// What the use of a field of `tex` at `k` sets, by name or through a name for it.
    fn sets(&self, k: usize) -> Option<Set> {
        let t = &self.tokens;
        let (field, next) = match t[k].as_str() {
            "tex" if at(t, k + 1) == "." => (at(t, k + 2), k + 3),
            name if !matches!(before(t, k), "." | ":") => (self.fields.get(name)?.as_str(), k + 1),
            _ => return None,
        };
        // `f(tex.count)`: whoever holds the table may set any. `local count = tex.count` holds it under a name known.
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
            // `tex.setcount("global", key, value)`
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

/// Whether the token at `k` may lead to a write of any global: `_G` or `_ENV` used otherwise than for one field by name or
/// as `__index = _G`, or `load` of a chunk without its own environment.
fn any_global(t: &[String], k: usize) -> bool {
    let field = matches!(before(t, k), "." | ":");
    match t[k].as_str() {
        "\"_G" | "_ENV" => true,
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
        // A chunk `load` makes assigns globals of the environment it is given.
        "load" if !field && !matches!(before(t, k), "local" | "function") => {
            at(t, k + 1) != "(" || arguments(t, k + 1).len() < 4
        }
        _ => false,
    }
}

/// The targets of the assignment whose `=` is at `k`, but for new locals and a loop's variable.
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
        // `x = x or …`
        let same = one && t[start..end] == t[k + 1..t.len().min(k + 1 + end - start)];
        let kept = same && at(t, k + 1 + end - start) == "or";
        let what = match last {
            None => Target::Name { at: start, kept },
            Some(last) => {
                let literal = if t[last] == "[" { end == last + 3 } else { true };
                let key = at(t, last + 1).strip_prefix('"').or((t[last] != "[").then_some(at(t, last + 1)));
                // `t[#t + 1] = …`
                let appends = t[last] == "["
                    && at(t, last + 1) == "#"
                    && t.get(last + 2..end - 1)
                        .and_then(|key| key.strip_prefix(&t[start..last]))
                        .is_some_and(|k| k == ["+", "1"]);
                let by = Some(last + 1).filter(|&k| t[last] == "[" && literal && is_name(&t[k]));
                let key = key.filter(|_| literal).map(str::to_string);
                Target::Field { prefix: start..last, key, by, kept: kept || appends }
            }
        };
        writes.push((start, what));
    }
}

/// What the variables of the loop at `k` hold.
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

/// The places of an expression, whether they are all, the outermost open one it leads back to and the fields followed.
type Partial = (Vec<Place>, bool, usize, usize);

/// An expression: its source, its first token and where it ends at the latest ([`WHOLE`]: where Lua ends it).
type Expression = (usize, usize, usize);
const WHOLE: usize = usize::MAX;

/// What tables an expression gives, over all the sources: every value a name is given, in no order.
struct Tables<'s> {
    sources: &'s [(String, Rc<Source>)],
    library: &'s dyn Fn(&str, &str) -> bool,
    /// The places of each expression, and whether they are all.
    known: HashMap<Expression, (Vec<Place>, bool)>,
    /// Those of expressions that lead back to one still read, with the outermost such and the fields followed there: they
    /// hold while it is read.
    partial: HashMap<Expression, Partial>,
    /// The expressions being read: how deep, and the fields followed on the way there.
    open: HashMap<Expression, (usize, usize)>,
    /// The outermost open expression the present one leads back to.
    back: usize,
    /// The expressions read so far.
    count: usize,
    /// The fields and calls followed on the way to where it stands.
    followed: usize,
    /// All tables the expression may give are told.
    told: bool,
}

/// The expressions read for the tables of one walk at most, and in one another: past them a table is not told.
const EXPRESSIONS: usize = 1 << 15;
const NESTED: usize = 256;
/// The places one expression is told by at most.
const PLACES: usize = 64;

impl<'s> Tables<'s> {
    fn new(sources: &'s [(String, Rc<Source>)], library: &'s dyn Fn(&str, &str) -> bool) -> Self {
        let (known, partial, open) = Default::default();
        Tables { sources, library, known, partial, open, back: usize::MAX, count: 0, followed: 0, told: true }
    }

    /// The tables of the expression at token `k` of source `s`.
    fn value(&mut self, s: usize, k: usize) -> Vec<Place> {
        self.read((s, k, WHOLE))
    }

    /// The tables of an expression. All that lead from one to another come through here, so none is read inside itself.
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
        // `x = x or {}` says nothing new, `x = x.next` any depth.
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
            // What led back to this one was read without all of it.
            self.partial.retain(|_, (.., back)| *back < depth);
            self.back = usize::MAX;
        } else {
            self.partial.insert(expression, (places.clone(), self.told, self.followed, self.back));
        }
        self.told &= outer.0;
        self.back = self.back.min(outer.1);
        places
    }

    /// The tables of the name, its fields and calls from token `k` up to `stop` at the latest, and where that ends.
    fn prefix(&mut self, s: usize, k: usize, stop: usize) -> (Vec<Place>, usize) {
        let source = self.sources[s].1.clone();
        let t = &source.tokens;
        let mut places = self.name(s, k);
        let mut j = k + 1;
        let followed = self.followed;
        // The function a call names: the last name read, and its library.
        let (mut owner, mut called) = ("", at(t, k));
        while j < stop {
            let method = at(t, j) == ":";
            if (at(t, j) == "." || method) && is_name(at(t, j + 1)) {
                (owner, called) = (called, at(t, j + 1));
                j += 2;
                if !method && !calls(t, j) {
                    self.followed += 1;
                    places.iter_mut().for_each(|p| p.path.push(Some(called.to_string())));
                    // What this text gives a field of that name, whichever table's.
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

    /// The tables a call gives: what the functions of that name return.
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
            // They return what they are handed.
            ("", "setmetatable" | "assert", Some(first)) => return self.value(s, first),
            // Lua's `table` hands on what tables hold; what the engine's libraries give is none of the state's tables.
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

    /// The tables the name at token `k` may hold.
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
                // `local t = t`: the one outside.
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

    /// What calls of the functions `names` hand them as argument `n`.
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
                        // Handed on: whoever holds it calls it.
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

/// What the write `target` of source `s` writes.
fn written(tables: &mut Tables, s: usize, target: &Target) -> Vec<Write> {
    let sources = tables.sources;
    let (file, source) = &sources[s];
    tables.told = true;
    let (mut places, key, kept) = match target {
        Target::Any => return vec![Write::Globals],
        Target::Name { at, kept } => {
            let name = source.tokens[*at].clone();
            return vec![match source.locals.contains(at) {
                true => Write::Upvalue { source: file.clone(), name },
                false => Write::Global { name, kept: *kept },
            }];
        }
        Target::Field { prefix, key, by, kept } if is_name(&source.tokens[prefix.start]) => {
            let kept = *kept || by.is_some_and(|by| source.allocated(by));
            (tables.prefix(s, prefix.start, prefix.end).0, key, kept)
        }
        Target::Field { key, kept, .. } => {
            tables.told = false;
            (Vec::new(), key, *kept)
        }
        Target::Handed { table, key, kept } => (tables.value(s, *table), key, *kept),
    };
    places.sort();
    places.dedup();
    // `_G.name = …`; a table that is `tex` or a part of it is TeX's ([`Source::sets`]).
    let whole = |p: &Place, name: &str| p.root == Root::Global(name.into());
    if let [one] = &places[..]
        && whole(one, "_G")
        && one.path.is_empty()
    {
        return vec![key.clone().map_or(Write::Globals, |name| Write::Global { name, kept })];
    }
    places.retain(|p| !whole(p, "tex"));
    // Any table that has the field: a field without a name is the run's gap.
    let any = (!tables.told && key.is_some()).then(|| Write::Field { places: None, key: key.clone(), kept: false });
    let told = (!places.is_empty()).then(|| Write::Field { places: Some(places), key: key.clone(), kept });
    // `t.f = …` of a `t` that is not there: something not seen gives it a value.
    let root = match target {
        Target::Field { prefix, .. } if is_name(&source.tokens[prefix.start]) => Some(prefix.start),
        _ => None,
    };
    let root = root.filter(|at| !source.locals.contains(at));
    let named = root.map(|at| Write::Global { name: source.tokens[at].clone(), kept: true });
    any.into_iter().chain(told).chain(named).collect()
}

/// LuaTeX manual, "Registers": the fields of `tex` that hold registers, and what follows `set` in the functions' names.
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

/// Whether the file at `path` is the module `name`, dots standing for directories.
fn is_module(path: &str, name: &str) -> bool {
    let name = name.strip_suffix(".lua").unwrap_or(name);
    let path = path.strip_suffix(".lua").unwrap_or(path);
    !name.is_empty() && (path.ends_with(name) || path.ends_with(&name.replace('.', "/")))
}

/// The Lua texts a walk may read.
pub(super) struct Sources {
    /// Each with its file's path. The walk starts with the first.
    pub all: Vec<(String, Rc<Source>)>,
    /// The walk starts in this `function` of the first, from 1 (0: any of them may be it), not with the whole text.
    pub function: Option<usize>,
    /// The modules loaded to their end: `require` runs nothing of them again.
    pub loaded: HashSet<String>,
    /// The files whose loading stopped: their text is reached.
    pub stopped: Vec<String>,
}

/// What the first of `sources` reaches. `library`: whether LuaTeX itself has the field (`tex`, `print`), which no
/// source holds.
pub(super) fn reached(
    Sources { all: sources, function, loaded, stopped }: &Sources,
    library: impl Fn(&str, &str) -> bool,
) -> Reached {
    let mut out = Reached::default();
    let (mut words, mut makes_tokens) = (BTreeSet::new(), false);
    let (mut seen, mut wrote) = (HashSet::default(), HashSet::default());
    // What is reached, and whether its own statements run. A value was given before: only the functions in it run.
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
            // LuaTeX manual, "Print functions"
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
            // `t.f`: `f` is what is reached.
            if matches!(at(t, k + 1), "." | ":") {
                continue;
            }
            // `tex.print`, not `my.tex.print`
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

    /// Intuition: a method that calls itself on what it was handed (`o:go()` inside `go(o)`) hands on the table it got,
    /// so asking which table that is leads back to the question. Bug pinned: a method's receiver was read past the guard
    /// against such circles, and pgfplots under LuaTeX overflowed the stack.
    #[test]
    fn a_method_called_on_its_own_receiver_ends() {
        let module = "local T = {}\nfunction T.go(o) o:go() o.next:go() end\nfunction run() T:go() end";
        let printing =
            format!("{module} function T.say(o) o:say() tex.sprint('\\\\yes') end function top() T:say() end");
        of(&["run()", module]);
        assert!(of(&["top()", &printing]).texts.contains("\\yes"), "the rest is still read");
    }

    /// The code a call reaches prints and sets, not the rest of its file.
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

    /// Intuition: a value ends with its expression, not at the next keyword. Pins expl3.lua, where the calls behind
    /// `local cprint = tex.cprint` counted as its value: a function that printed with `cprint` had made half of expl3's
    /// names anew.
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

    /// Intuition: only an assignment names a global, and a local of that name is none, so a stopped run's rest makes
    /// unknown what it would set and nothing it only reads. Pins reads (`pcall(require, …)`, `module.name`, parameters)
    /// taken for writes, which made `require` unknown after luaotfload's load stopped.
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

    /// Intuition: `t.v = 1` writes the table the text gives `t`: the global's, the one a function's local holds on to,
    /// what a call hands over, a loop walks or a function returns. A new table is no state. Bug pinned: a field a stopped
    /// run may have written kept its old value as sure. Each text writes `v` of the table `t` in Lua.
    #[test]
    fn a_field_is_written_in_the_tables_its_text_gives() {
        let global = |path: &[Option<&str>]| Place {
            root: Root::Global("t".into()),
            path: path.iter().map(|f| f.map(str::to_string)).collect(),
        };
        let places = |text: &str| -> Vec<(Option<Vec<Place>>, Option<String>)> {
            let field = |w| match w {
                Write::Field { places, key, .. } => Some((places, key)),
                _ => None,
            };
            of(&[text]).writes.into_iter().filter_map(field).collect()
        };
        let v = || Some("v".to_string());
        for (text, place, key) in [
            ("t.v = 1", global(&[]), v()),
            ("t['v'] = 1", global(&[]), v()),
            ("t[k] = 1", global(&[]), None),
            ("t.a.v = 1", global(&[Some("a")]), v()),
            ("t[k].v = 1", global(&[None]), v()),
            ("function t.v() end", global(&[]), v()),
            ("rawset(t, 'v', 1)", global(&[]), v()),
            ("local insert = table.insert insert(t, 1)", global(&[]), None),
            ("lua.get_functions_table()[k] = 1", Place { root: Root::Functions, path: Vec::new() }, None),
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
        let kept =
            |text: &str| of(&[text]).writes.iter().any(|w| matches!(w, Write::Field { key: None, kept: true, .. }));
        for text in ["t[#t+1] = 1", "table.insert(t, 1)", "local id = luatexbase.new_luafunction'x' t[id] = f"] {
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
