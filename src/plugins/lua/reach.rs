//! What Lua text that did not run to its end may have done to TeX, told by the text of the functions it reaches.
//!
//! A name reaches what its source or, unless local there, any source gives it: every function and value of that name.
//! That is more than Lua calls. A function reached by a name the text does not spell (`t[k]()`) is not seen.

use super::{block_end, is_name, lex};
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
}

/// The register `tex.count[key]` names: `None` where the text does not tell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Key {
    Name(String),
    Number(i64),
}

/// What Lua sets through `tex`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Set {
    Register(RegKind, Option<Key>),
    Parameter(String),
    /// A code table, `None` for the catcodes.
    Codes(Option<CodeTable>),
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
}

fn at(t: &[String], k: usize) -> &str {
    t.get(k).map_or("", String::as_str)
}

fn before(t: &[String], k: usize) -> &str {
    k.checked_sub(1).map_or("", |k| at(t, k))
}

/// Where the value starting at `from` ends at the latest: at the next statement a keyword starts, the next field of
/// the table it stands in, or the end of the block.
fn value_end(t: &[String], from: usize) -> usize {
    let (mut depth, mut k) = (0usize, from);
    while k < t.len() {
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

impl Source {
    pub fn read(text: &str) -> Source {
        let t = lex(text);
        let (mut given, mut fields) = (HashMap::<String, Vec<Given>>::default(), HashMap::default());
        let mut varied = HashSet::default();
        for k in 0..t.len() {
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
                given.entry(t[name].clone()).or_default().push(Given { at: k..end, local, function: true });
            }
            // `a, b.c = …`, `t["a"] = …`
            if t[k] != "=" || k == 0 {
                continue;
            }
            let (mut names, mut first) = (Vec::new(), k);
            loop {
                let name = before(&t, first);
                if is_name(name) {
                    names.push(name.to_string());
                    first -= 1;
                    while first >= 2 && t[first - 1] == "." && is_name(&t[first - 2]) {
                        first -= 2;
                    }
                } else if name == "]" && first >= 3 && t[first - 3] == "[" {
                    names.extend(t[first - 2].strip_prefix('"').map(str::to_string));
                    break;
                }
                if first < 2 || t[first - 1] != "," {
                    break;
                }
                first -= 1;
            }
            let (local, function) = (before(&t, first) == "local", at(&t, k + 1) == "function");
            if let [name] = &names[..]
                && at(&t, k + 1) == "tex"
                && at(&t, k + 2) == "."
                && !matches!(at(&t, k + 4), "." | "[" | "(")
            {
                fields.insert(name.clone(), at(&t, k + 3).to_string());
            }
            let range = k + 1..value_end(&t, k + 1);
            for name in names {
                given.entry(name).or_default().push(Given { at: range.clone(), local, function });
            }
        }
        let defines = super::defined_names(&t).into_iter().collect();
        Source { tokens: t, given, fields, defines, varied }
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
        if let Some(name) = field.strip_prefix("set").or(Some("toks").filter(|_| field == "scantoks")) {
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
    /// The second is the file the first is a function of: its locals are seen.
    pub home: bool,
    /// The modules loaded to their end: `require` runs nothing of them again.
    pub loaded: HashSet<String>,
}

/// What the first of `sources` reaches. `library`: whether LuaTeX itself has the field (`tex`, `print`), which no
/// source holds.
pub(super) fn reached(
    Sources { all: sources, home, loaded }: &Sources,
    library: impl Fn(&str, &str) -> bool,
) -> Reached {
    let mut out = Reached::default();
    let (mut words, mut makes_tokens) = (BTreeSet::new(), false);
    let mut seen = HashSet::default();
    let mut todo = vec![(0usize, 0..sources.first().map_or(0, |s| s.1.tokens.len()))];
    while let Some((s, range)) = todo.pop() {
        if !seen.insert((s, range.clone())) {
            continue;
        }
        let source = &sources[s].1;
        let t = &source.tokens;
        for k in range {
            if let Some(set) = source.sets(k)
                && !out.sets.contains(&set)
            {
                out.sets.push(set);
            }
            makes_tokens |= matches!(t[k].as_str(), "create" | "put_next");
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
                    todo.extend(files.map(|(i, (_, source))| (i, 0..source.tokens.len())));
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
                if s == 0 && *home {
                    own.extend(given(1).map(|(i, g)| (i, g.at.clone())));
                }
            }
            if own.is_empty() {
                let called = matches!(at(t, k + 1), "(" | "{") || at(t, k + 1).starts_with('"');
                let all = (0..sources.len()).flat_map(given).filter(|(_, g)| !g.local && (g.function || called));
                own.extend(all.map(|(i, g)| (i, g.at.clone())));
            }
            todo.extend(own);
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
        let sources = Sources { all, home: false, loaded: ["done".to_string()].into_iter().collect() };
        reached(&sources, |library, _| matches!(library, "tex" | "token" | "string"))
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
}
