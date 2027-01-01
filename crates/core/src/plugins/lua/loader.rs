//! What the installed luaotfload sets, read from its files: satex does not run it, but packages ask what it has, and
//! that differs between releases.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::fixed::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Field {
    Absent,
    Maybe,
    Set(String),
}

#[derive(Default)]
pub(super) struct Loader {
    names: HashSet<String>,
    set: HashMap<String, String>,
    pub(super) callbacks: Vec<(String, String)>,
    added: Vec<(String, String)>,
}

impl Loader {
    pub(super) fn field(&self, table: &str, name: &str) -> Field {
        match self.set.get(&format!("{table}.{name}")) {
            Some(kind) => Field::Set(kind.clone()),
            None if self.names.is_empty() || self.names.contains(name) => Field::Maybe,
            None => Field::Absent,
        }
    }

    /// The description the loader adds its function to a callback with, if the files name one alone.
    pub(super) fn description(&self, callback: &str) -> Option<&str> {
        let mut added = self.added.iter().filter(|(name, _)| name == callback).map(|(_, text)| text.as_str());
        added.next().filter(|&text| text != UNREAD && added.next().is_none())
    }

    fn of(lines: &[String]) -> Self {
        let mut loader = Self::default();
        for line in lines {
            match line.split(' ').collect::<Vec<_>>()[..] {
                ["=", name] => _ = loader.names.insert(name.into()),
                ["callback", name, kind] => loader.callbacks.push((name.into(), kind.into())),
                ["added", name, text] => loader.added.push((name.into(), text.into())),
                [field, kind] => _ = loader.set.insert(field.into(), kind.into()),
                _ => {}
            }
        }
        loader
    }

    pub(super) fn installed(dir: &Path, cache: Option<&Path>) -> Arc<Self> {
        static READ: Mutex<Vec<(PathBuf, Arc<Loader>)>> = Mutex::new(Vec::new());
        let mut read = READ.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, loader)) = read.iter().find(|(d, _)| d == dir) {
            return loader.clone();
        }
        let mut files: Vec<PathBuf> =
            std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        files.retain(|f| f.extension().is_some_and(|e| e == "lua"));
        files.sort();
        let mut key = crate::util::digest::Digest::new();
        key.put(&(dir, &files));
        let topic = format!("luaotfload-added-{:08x}", key.0);
        let ask = || {
            let texts = files.iter().filter_map(|f| {
                let text = String::from_utf8_lossy(&crate::util::read(f).ok()?).into_owned();
                Some((f.file_stem()?.to_str()?.to_string(), text))
            });
            lines(&texts.collect::<Vec<_>>())
        };
        let answer = crate::caches::distribution::probed_under("luatex", &topic, cache, || files.clone(), ask);
        let loader = Arc::new(Self::of(&answer));
        read.push((dir.into(), loader.clone()));
        loader
    }
}

/// A description no literal gives.
const UNREAD: &str = "?";

fn is_name(token: &str) -> bool {
    token.starts_with(|c: char| c.is_alphabetic() || c == '_') && token.chars().all(|c| c.is_alphanumeric() || c == '_')
}

fn lines(files: &[(String, String)]) -> Vec<String> {
    let tokens: Vec<Vec<String>> = files.iter().map(|(_, text)| super::lex(text)).collect();
    let mut out: HashSet<String> = HashSet::default();
    let mut set: HashMap<String, Option<String>> = HashMap::default();
    let mut named: HashMap<&str, HashSet<usize>> = HashMap::default();
    for (i, ts) in tokens.iter().enumerate() {
        ts.iter().filter_map(|t| t.strip_prefix('"')).for_each(|t| _ = named.entry(t).or_default().insert(i));
    }
    for (i, ts) in tokens.iter().enumerate() {
        let stem = &files[i].0;
        let short = stem.split_once('-').map_or(stem.as_str(), |(_, rest)| rest);
        let loaded = [stem, short].iter().any(|n| named.get(n).is_some_and(|by| by.iter().any(|&j| j != i)));
        let at = |k: usize| ts.get(k).map_or("", String::as_str);
        let mut depth = 0u32;
        for k in 0..ts.len() {
            let t = at(k);
            match t {
                "function" | "do" | "then" | "repeat" | "{" => depth += 1,
                "end" | "until" | "}" | "elseif" => depth = depth.saturating_sub(1),
                "create_callback" if loaded && at(k + 1) == "(" && at(k + 3) == "," => {
                    if let (Some(name), Some(kind)) = (at(k + 2).strip_prefix('"'), at(k + 4).strip_prefix('"')) {
                        out.insert(format!("callback {name} {kind}"));
                    }
                }
                "add_to_callback" if loaded && at(k + 1) == "(" => {
                    if let Some(name) = at(k + 2).strip_prefix('"') {
                        let text = (is_name(at(k + 4)) && at(k + 5) == ",").then(|| at(k + 6));
                        let text = text.and_then(|t| t.strip_prefix('"')).filter(|t| !t.contains(' '));
                        out.insert(format!("added {name} {}", text.unwrap_or(UNREAD)));
                    }
                }
                _ => {}
            }
            if let Some(text) = t.strip_prefix('"').filter(|t| is_name(t)) {
                out.insert(format!("= {text}"));
            }
            if !is_name(t) || !matches!(at(k + 1), "=" | "," | "(") {
                continue;
            }
            let mut from = k;
            while from >= 2 && matches!(at(from - 1), "." | ":") && is_name(at(from - 2)) {
                from -= 2;
            }
            let function = from > 0 && at(from - 1) == "function";
            if at(k + 1) == "(" && !function || from == k && k > 0 && at(k - 1) == "local" {
                continue;
            }
            out.insert(format!("= {t}"));
            if from == k || at(k + 1) == "," {
                continue;
            }
            let level = depth - u32::from(function);
            let kind = match function {
                true => Some("function".to_string()),
                false => value(ts, k + 2),
            };
            let kind = kind.filter(|_| loaded && level == 0);
            let field = format!("{}.{t}", at(k - 2));
            set.entry(field)
                .and_modify(|before| {
                    *before = match (before.take(), kind.clone()) {
                        (Some(a), Some(b)) => Some(if a == b { a } else { "value".into() }),
                        _ => None,
                    }
                })
                .or_insert(kind);
        }
    }
    out.extend(set.into_iter().filter_map(|(field, kind)| Some(format!("{field} {}", kind?))));
    let mut out: Vec<String> = out.into_iter().collect();
    out.sort();
    out
}

fn value(tokens: &[String], at: usize) -> Option<String> {
    let token = |k: usize| tokens.get(k).map_or("", String::as_str);
    let mut from = at;
    while is_name(token(from)) && token(from + 1) == "." {
        from += 2;
    }
    let from = if is_name(token(from)) && token(from + 1) == "or" { from + 2 } else { at };
    let ends = |kind: &str| (!matches!(token(from + 1), "and" | "or" | "=" | "==")).then(|| kind.to_string());
    match token(from) {
        "{" => Some("table".into()),
        "function" => Some("function".into()),
        "true" | "false" if from != at => ends("value"),
        t @ ("true" | "false") => ends(t),
        t if t.starts_with('"') => ends("string"),
        t if t.starts_with(|c: char| c.is_ascii_digit()) => ends("number"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_tell_which_fields_there_are() {
        let files = [
            (
                "luaotfload-main",
                "loadmodule 'colors' loadmodule 'space'\nlocal pool = nuts.pool\nnuts.flush = direct.flush",
            ),
            (
                "luaotfload-colors",
                "function luaotfload.stack(s) s.inner = 1 end\ncreate_callback('luaotfload.color', 'exclusive', f)\n\
                 if old then luaotfload.legacy = {} end\nfonts['computed'] = 1\nfonts.names = fonts.names or { deep = 1 }\n\
                 add_to_callback('one', f, 'luaotfload.one')\nadd_to_callback('two', f, 'a')\nadd_to_callback('two', g, 'b')",
            ),
            (
                "luaotfload-space",
                "local space = {}\nspace.keep = true\nspace.level = 1\nspace.level = 'x' -- space.gone = 1",
            ),
            ("luaotfload-unused", "luaotfload.unused = {}"),
        ];
        let loader = Loader::of(&lines(&files.map(|(name, text)| (name.to_string(), text.to_string()))));
        let set = |kind: &str| Field::Set(kind.into());
        for (table, name, field) in [
            ("luaotfload", "stack", set("function")),
            ("fonts", "names", set("table")),
            ("space", "keep", set("true")),
            ("space", "level", set("value")),
            ("luaotfload", "legacy", Field::Maybe),
            ("luaotfload", "unused", Field::Maybe),
            ("fonts", "computed", Field::Maybe),
            ("nuts", "flush", Field::Maybe),
            ("space", "gone", Field::Absent),
            ("nuts", "pool", Field::Absent),
            ("luaotfload", "new", Field::Absent),
        ] {
            assert_eq!(loader.field(table, name), field, "{table}.{name}");
        }
        assert_eq!(Loader::default().field("nuts", "pool"), Field::Maybe, "no file was read");
        assert_eq!((loader.description("one"), loader.description("two")), (Some("luaotfload.one"), None));
        assert_eq!(loader.callbacks, [("luaotfload.color".to_string(), "exclusive".to_string())]);
    }
}
