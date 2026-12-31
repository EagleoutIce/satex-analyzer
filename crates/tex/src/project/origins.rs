//! Where each setting in effect came from, for `query config`.

use super::config::{Config, global_config_file};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// What the settings were merged from.
#[derive(Debug, Default, PartialEq)]
pub struct Given {
    /// The `satex.yaml` files that apply, in the order they are merged, the `--config` file last.
    pub files: Vec<PathBuf>,
    /// The `--config` file.
    pub named: Option<PathBuf>,
    /// The `--set` assignments.
    pub sets: Vec<String>,
}

#[derive(Debug, PartialEq)]
pub struct Row {
    /// `file`, `setting` or `refused`.
    pub kind: &'static str,
    pub name: String,
    pub value: String,
    pub from: String,
}

/// The leaves below `value`, by their dotted keys. A list is a leaf.
fn leaves(key: &str, value: &Value, out: &mut Vec<(String, Value)>) {
    match value {
        Value::Object(map) if !map.is_empty() => {
            for (name, value) in map {
                let name = name.strip_suffix('+').unwrap_or(name);
                let key = if key.is_empty() { name.to_string() } else { format!("{key}.{name}") };
                leaves(&key, value, out);
            }
        }
        value => out.push((key.to_string(), value.clone())),
    }
}

fn flat(value: impl serde::Serialize) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    leaves("", &serde_json::to_value(value).unwrap_or_default(), &mut out);
    out
}

/// Whether setting `outer` is `key` or holds it.
fn covers(outer: &str, key: &str) -> bool {
    key.strip_prefix(outer).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// The line of dotted `key` in a YAML text, or of its nearest written parent.
fn line_of(text: &str, key: &str) -> usize {
    let mut above: Vec<(usize, &str)> = Vec::new();
    let mut best = (0, 1);
    for (number, line) in text.lines().enumerate() {
        let name = line.trim_start();
        let Some((name, _)) = name.split_once(':').filter(|_| !name.starts_with(['#', '-'])) else { continue };
        let indent = line.len() - line.trim_start().len();
        above.retain(|(i, _)| *i < indent);
        above.push((indent, name.trim().trim_matches(['"', '\'']).trim_end_matches('+')));
        let path = above.iter().map(|(_, n)| *n).collect::<Vec<_>>().join(".");
        if covers(&path, key) && path.len() > best.0 {
            best = (path.len(), number + 1);
        }
    }
    best.1
}

/// A file's leaves and its text.
fn read(path: &Path) -> Option<(Vec<(String, Value)>, String)> {
    let text = crate::util::read_to_string(path).ok()?;
    let value: Value = serde_yaml_ng::from_str(&text).ok()?;
    Some((flat(value), text))
}

fn shown(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_string)
}

/// The files that apply, each setting that differs from the built-in default with the place that set it, and what an
/// untrusted project's file asks for in vain.
pub fn rows(cfg: &Config) -> Vec<Row> {
    let given = &cfg.given;
    let full = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()).display().to_string();
    let global = global_config_file();
    let kind_of = |p: &Path| match () {
        _ if given.named.as_deref() == Some(p) => "--config",
        _ if global.as_deref() == Some(p) => "your own",
        _ => "project",
    };
    let row = |kind, name: &str, value: String, from: String| Row { kind, name: name.into(), value, from };
    let mut out: Vec<Row> =
        given.files.iter().map(|p| row("file", &full(p), String::new(), kind_of(p).into())).collect();
    let read: Vec<_> = given.files.iter().filter_map(|p| Some((p, read(p)?))).collect();
    let defaults = flat(Config::default());
    let default = |key: &str| defaults.iter().find(|(k, _)| k == key).map(|(_, v)| v);
    let now = flat(cfg);
    let set = |key: &str| {
        let sets = given.sets.iter().filter_map(|s| s.split_once('='));
        sets.map(|(k, _)| k.trim().trim_end_matches('+')).any(|k| covers(k, key))
    };
    let written = |key: &str, named: bool| {
        let mut files = read.iter().rev().filter(|(p, _)| (given.named.as_ref() == Some(*p)) == named);
        files.find_map(|(p, (leaves, text))| {
            leaves.iter().any(|(k, _)| covers(k, key)).then(|| format!("{}:{}", full(p), line_of(text, key)))
        })
    };
    let profile = cfg.profile.map(|p| (p, flat(cfg.profiles.get(p))));
    let profiled = |key: &str| {
        let (p, leaves) = profile.as_ref()?;
        leaves.iter().any(|(k, _)| covers(k, key)).then(|| format!("profile {}", p.as_str()))
    };
    for (key, value) in now.iter().filter(|(k, v)| default(k) != Some(v)) {
        if key.starts_with("profiles.") {
            continue;
        }
        let from = set(key)
            .then(|| "--set".to_string())
            .or_else(|| written(key, true))
            .or_else(|| profiled(key))
            .or_else(|| written(key, false))
            .unwrap_or_else(|| "detected, or a command-line option".to_string());
        out.push(row("setting", key, shown(value), from));
    }
    for (path, (leaves, text)) in read.iter().filter(|(p, _)| kind_of(p) == "project") {
        // As the settings spell the file's values (`128MiB` is `128.0 MiB`), with all of them allowed.
        let mut allowed = Config::default();
        if allowed.merge(path).is_err() {
            continue;
        }
        let allowed = flat(allowed);
        for (key, written_value) in leaves {
            let asked = allowed.iter().find(|(k, _)| k == key).map_or(written_value, |(_, v)| v);
            let kept = now.iter().find(|(k, _)| k == key).map(|(_, v)| v);
            let vain = kept.is_some_and(|kept| kept != asked && default(key) == Some(kept));
            if vain && !set(key) && written(key, true).is_none() && profiled(key).is_none() {
                let from = format!("{}:{}, the project is not trusted", full(path), line_of(text, key));
                out.push(row("refused", key, shown(written_value), from));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_key_is_found_on_its_line() {
        let text = "# a: b\nlint_off+: [x]\nlimits:\n  steps: 5\n  paths: 2\n";
        assert_eq!(super::line_of(text, "limits.paths"), 5);
        assert_eq!(super::line_of(text, "lint_off"), 2);
        assert_eq!(super::line_of(text, "limits.seconds"), 3);
    }
}
