//! `satex query feature-model`: a package's [`interface`] as a feature model, with the constraints
//! its [`effects`] show, as records, UVL or Graphviz.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde_json::{Value as Json, json};

use crate::analysis::machine::Analysis;
use crate::queries::interface::{Key, effects, interface};
use crate::queries::query::{Record, place};

/// `satex query feature-model PKG…`: one record per feature of each named package, or of the
/// packages the main file loads (the main file itself when it is one).
pub fn feature_model(analysis: &Analysis, names: &[String]) -> Vec<Record> {
    let packages: Vec<String> = match names {
        [] => {
            let main = analysis.main_file;
            let own = analysis.file_name(main);
            let stem = std::path::Path::new(own).file_stem().and_then(|s| s.to_str()).unwrap_or_default();
            if own.ends_with(".sty") || own.ends_with(".cls") {
                vec![stem.to_string()]
            } else {
                let loads = analysis.facts.loads.iter().filter(|l| l.span.file == main && l.file.is_some());
                let mut seen = BTreeSet::new();
                loads.map(|l| l.name.clone()).filter(|n| seen.insert(n.clone())).collect()
            }
        }
        names => names.to_vec(),
    };
    let mut out = Vec::new();
    for package in packages {
        out.extend(model(analysis, &package));
    }
    out
}

/// The records of `package`'s model: its keys, internal ones aside, with their [`effects`].
fn model(analysis: &Analysis, package: &str) -> Vec<Record> {
    let keys: Vec<Key> = interface(analysis, package).into_iter().filter(|k| !k.internal).collect();
    let effects = effects(analysis, package, &keys);
    let names = |set: &BTreeSet<usize>| json!(set.iter().map(|&j| keys[j].id.clone()).collect::<Vec<_>>());
    let mut records = Vec::new();
    for (i, key) in keys.iter().enumerate() {
        let mut record = place(analysis, key.span);
        record.insert("package".into(), json!(package));
        record.insert("feature".into(), json!(key.id));
        record.insert("parent".into(), json!(key.parent));
        record.insert("kind".into(), json!(key.kind));
        record.insert("type".into(), json!(key.ty));
        record.insert("default".into(), key.default.as_ref().map_or(Json::Null, |d| json!(d)));
        record.insert("choices".into(), json!(key.choices));
        record.insert("implies".into(), names(&effects.implies[i]));
        record.insert("applies".into(), json!(effects.applies[i]));
        record.insert("overrides".into(), names(&effects.overrides[i]));
        record.insert("excludes".into(), names(&effects.excludes[i]));
        // the groups it is in, by the names their keys write, and the keys of those groups
        let groups = effects.group_of[i].iter().map(|&g| &effects.groups[g]);
        record.insert("group".into(), json!(groups.clone().map(|(names, _)| names.join(" ")).collect::<Vec<_>>()));
        let others: BTreeSet<usize> =
            groups.flat_map(|(_, members)| members.iter().copied()).filter(|&j| j != i).collect();
        record.insert("alternatives".into(), names(&others));
        record.insert("initial".into(), json!(key.initial));
        record.insert("usage".into(), effects.usage[i].map_or(Json::Null, |u| json!(u)));
        record.insert("sets".into(), json!(effects.sets[i]));
        let (governs, loads) = governed(analysis, &effects.sets[i]);
        let mut all_loads = effects.loads[i].clone();
        all_loads.extend(loads.into_iter().filter(|l| !effects.loads[i].contains(l)));
        record.insert("loads".into(), json!(all_loads));
        record.insert("governs".into(), json!(governs));
        record.insert("errors".into(), json!(effects.errors[i]));
        record.insert("effects".into(), json!(effects.how[i]));
        record.insert("value".into(), json!(effects.values[i]));
        record.insert("applied".into(), json!(key.applied.iter().map(|&at| place(analysis, at)).collect::<Vec<_>>()));
        record.insert("may".into(), json!(key.may));
        records.push(record);
    }
    records
}

/// What the package's code does in the arms the switches a feature `sets` take (`\\ifx=true`): the names
/// it defines there and the packages it loads. pka's `draft` sets `\\ifpkadraft` true, under which the
/// package defines `\\pkamode` and loads xcolor. The run decided those conditionals at load and keeps no
/// dependency on them, so the arms are read off the switch's file: from each `\\ifx` to its `\\else` and
/// `\\fi` (tex.web § 498), conditionals nested inside counted. Code a decided arm skipped defines nothing
/// the run saw, so only the arm the document took names any.
fn governed(analysis: &Analysis, sets: &[String]) -> (Vec<String>, Vec<String>) {
    let (mut names, mut loads) = (Vec::new(), Vec::new());
    for (switch, taken) in sets.iter().filter_map(|s| {
        let (name, value) = s.strip_prefix('\\')?.split_once('=')?;
        Some((name, value == "true"))
    }) {
        let Some(sym) = analysis.interner.lookup(switch) else { continue };
        let Some(file) = analysis.facts.defs.iter().find(|d| d.name == sym).map(|d| d.span.file) else { continue };
        let Ok(text) = crate::project::overlay::read_to_string(std::path::Path::new(analysis.file_name(file))) else {
            continue;
        };
        let arms = arms(&text, switch, taken);
        let inside = |span: crate::engine::tex::Span| {
            span.file == file && arms.iter().any(|(from, to)| (*from..*to).contains(&(span.line, span.col)))
        };
        for d in analysis.facts.defs.iter().filter(|d| d.name != sym && inside(d.span)) {
            let name = analysis.interner.cs(d.name);
            if !names.contains(&name) {
                names.push(name);
            }
        }
        for l in analysis.facts.loads.iter().filter(|l| inside(l.span)) {
            if !loads.contains(&l.name) {
                loads.push(l.name.clone());
            }
        }
    }
    (names, loads)
}

/// The places (line, column, from 1) of `text`'s arms of `\\switch` its value `taken` selects: after the
/// test to the `\\else` (or `\\fi`), or after the `\\else` to the `\\fi`. Comments are skipped, and the
/// switch's own `\\newif` is no test.
fn arms(text: &str, switch: &str, taken: bool) -> Vec<((u32, u32), (u32, u32))> {
    let mut words: Vec<(String, (u32, u32))> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line
            .char_indices()
            .find(|&(i, c)| c == '%' && !line[..i].ends_with('\\'))
            .map_or(line, |(i, _)| &line[..i]);
        let mut chars = line.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            if c != '\\' {
                continue;
            }
            let mut end = i + 1;
            while let Some(&(j, d)) = chars.peek() {
                if !(d.is_ascii_alphabetic() || d == '@') {
                    break;
                }
                end = j + d.len_utf8();
                chars.next();
            }
            if end > i + 1 {
                words.push((line[i + 1..end].to_string(), (n as u32 + 1, i as u32 + 1)));
            }
        }
    }
    let mut out = Vec::new();
    for (at, (word, from)) in words.iter().enumerate() {
        if word != switch || at > 0 && words[at - 1].0 == "newif" {
            continue;
        }
        let (mut depth, mut start, mut arm) = (0, taken.then_some(*from), None);
        for (word, place) in &words[at + 1..] {
            match word.as_str() {
                w if w.starts_with("if") && w != "ifthenelse" => depth += 1,
                "fi" if depth > 0 => depth -= 1,
                "else" if depth == 0 => {
                    arm = start.map(|s| (s, *place));
                    start = (!taken).then_some(*place);
                }
                "fi" => {
                    out.extend(arm.or(start.map(|s| (s, *place))));
                    break;
                }
                _ => {}
            }
        }
    }
    out
}

/// The model as UVL (the Universal Variability Language) or Graphviz: the tree of features with
/// their types, and the constraints whose runs were exact. Those that only may hold are comments.
pub fn render(records: &[Record], dot: bool) -> String {
    let text = |r: &Record, f: &str| r.get(f).and_then(Json::as_str).unwrap_or_default().to_string();
    let list = |r: &Record, f: &str| -> Vec<String> {
        r.get(f).and_then(Json::as_array).into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect()
    };
    let mut children: BTreeMap<String, Vec<&Record>> = BTreeMap::new();
    let mut roots: Vec<String> = Vec::new();
    for r in records {
        children.entry(text(r, "parent")).or_default().push(r);
        let package = text(r, "package");
        if !roots.contains(&package) {
            roots.push(package);
        }
    }
    let quote = |id: &str| format!("\"{}\"", id.replace('"', "'"));
    let mut out = String::new();
    let mut constraints: Vec<(String, String, &str, bool)> = Vec::new();
    for r in records {
        let exact = text(r, "effects") == "exact";
        for (field, rel) in [("implies", "=>"), ("excludes", "excludes"), ("overrides", "overrides")] {
            for other in list(r, field) {
                // a symmetric relation once
                if rel != "=>" && other < text(r, "feature") {
                    continue;
                }
                constraints.push((text(r, "feature"), other, rel, exact || rel == "excludes"));
            }
        }
    }
    if dot {
        // not prose: Graphviz statements
        out.push_str("digraph features {\n  rankdir=LR;\n  node [shape=box, fontname=\"monospace\"];\n");
        for root in &roots {
            let _ = writeln!(out, "  {} [shape=folder];", quote(root)); // not prose: Graphviz
        }
        for r in records {
            let id = text(r, "feature");
            let label = format!("{}\\n{}", id.rsplit('/').next().unwrap_or(&id), text(r, "type"));
            let style = if text(r, "effects") == "unknown" { ", style=dashed" } else { "" };
            let _ = writeln!(out, "  {} [label={}{style}];", quote(&id), quote(&label)); // not prose: Graphviz
            let _ = writeln!(out, "  {} -> {};", quote(&text(r, "parent")), quote(&id)); // not prose: Graphviz
        }
        for (a, b, rel, sure) in constraints {
            let (color, dir) = match rel {
                "=>" => ("blue", "forward"),
                "excludes" => ("red", "none"),
                _ => ("orange", "none"),
            };
            let style = if sure { "solid" } else { "dashed" };
            let _ = writeln!(
                out,
                "  {} -> {} [color={color}, dir={dir}, style={style}, label=\"{rel}\"];", // not prose: Graphviz
                quote(&a),
                quote(&b)
            );
        }
        out.push_str("}\n");
        return out;
    }
    fn tree(out: &mut String, children: &BTreeMap<String, Vec<&Record>>, id: &str, depth: usize) {
        let Some(kids) = children.get(id) else { return };
        let text = |r: &Record, f: &str| r.get(f).and_then(Json::as_str).unwrap_or_default().to_string();
        let choice = kids.iter().all(|k| text(k, "kind") == "choice");
        let _ = writeln!(out, "{}{}", "    ".repeat(depth), if choice { "alternative" } else { "optional" });
        for k in kids {
            let id = text(k, "feature");
            let typed = match text(k, "type").as_str() {
                "value" | "style" => "String ",
                _ => "",
            };
            let mut attributes = Vec::new();
            if let Some(d) = k.get("default").and_then(Json::as_str) {
                attributes.push(format!("default '{}'", d.replace('\'', "\\'")));
            }
            if k.get("initial").and_then(Json::as_bool) == Some(true) {
                attributes.push("initial true".into());
            }
            if let Some(u) = k.get("usage").and_then(Json::as_str) {
                attributes.push(format!("usage '{u}'"));
            }
            if text(k, "effects") == "unknown" {
                attributes.push("unknown".into());
            }
            let attrs = if attributes.is_empty() { String::new() } else { format!(" {{{}}}", attributes.join(", ")) };
            let _ = writeln!(out, "{}{typed}\"{}\"{attrs}", "    ".repeat(depth + 1), id.replace('"', "'"));
            tree(out, children, &id, depth + 2);
        }
    }
    out.push_str("features\n");
    match roots.as_slice() {
        [one] => {
            let _ = writeln!(out, "    {}", quote(one));
            tree(&mut out, &children, one, 2);
        }
        many => {
            out.push_str("    document\n        optional\n");
            for root in many {
                let _ = writeln!(out, "            {}", quote(root));
                tree(&mut out, &children, root, 4);
            }
        }
    }
    // the groups of keys the last given of holds, once each
    let mut groups: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for r in records {
        for g in list(r, "group") {
            groups.entry(format!("{}/{g}", text(r, "package"))).or_default().insert(text(r, "feature"));
        }
    }
    if !constraints.is_empty() || !groups.is_empty() {
        out.push_str("constraints\n");
    }
    for (g, members) in &groups {
        let members: Vec<String> = members.iter().map(|m| quote(m)).collect();
        let _ = writeln!(out, "    // one holds, the last set ({g}): {}", members.join(" | "));
    }
    if !constraints.is_empty() {
        for (a, b, rel, sure) in constraints {
            // two keys that override each other may both be given: no constraint, the later one wins
            let rule = match rel {
                "=>" => format!("{} => {}", quote(&a), quote(&b)),
                "excludes" => format!("!({} & {})", quote(&a), quote(&b)),
                _ => format!("// overrides: {} {}", quote(&a), quote(&b)),
            };
            let _ = match (sure, rel) {
                (_, "overrides") => writeln!(out, "    {rule}"),
                (true, _) => writeln!(out, "    {rule}"),
                (false, _) => writeln!(out, "    // may: {rule}"),
            };
        }
    }
    out
}
