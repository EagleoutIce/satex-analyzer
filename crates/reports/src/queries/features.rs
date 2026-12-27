//! `satex query feature-model`: a package's [`interface`] as a feature model, with the constraints
//! its [`effects`] show, as records, UVL or Graphviz.

use crate::util::ends::Ends as _;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use crate::analysis::machine::{Analysis, Machine, REGISTER_PREFIX};
use crate::caches::document::Kept;
use crate::engine::builtins::LoadKind;
use crate::engine::tex::Meaning;
use crate::project::config::Config;
use crate::queries::interface::{Again, Dialect, Key, Kind, Ty, effects, fingerprint, offered_keys, stem};
use crate::queries::query::{Record, place};

/// `satex query feature-model PKG…`: one record per feature of each named package, or of the
/// packages the main file loads (the main file itself when it is one). Fails for a name no package or class has.
pub fn feature_model(analysis: &Analysis, names: &[String]) -> Result<Vec<Record>, String> {
    let packages: Vec<String> = match names {
        [] => {
            let main = analysis.main_file;
            let own = analysis.file_name(main);
            if own.is_load_file() {
                vec![own.to_string()]
            } else {
                let loads = analysis.facts.loads.iter().filter(|l| l.span.file == main && l.file.is_some());
                let loads = loads.filter(|l| l.kind.is_package() || l.kind == LoadKind::Class);
                let mut seen = BTreeSet::new();
                loads.map(|l| l.name.clone()).filter(|n| seen.insert(n.clone())).collect()
            }
        }
        names => names.to_vec(),
    };
    let mut out = Vec::new();
    // One budget for the query: each package has an even share of what the ones before it left.
    let mut left = analysis.settings.limits.feature_steps;
    for (i, package) in packages.iter().enumerate() {
        let share = left / (packages.len() - i) as u64;
        let mut steps = share;
        out.extend(model(analysis, package, &mut steps)?);
        left -= share - steps;
    }
    Ok(out)
}

/// The file name the run of a package alone goes by.
const SOURCE: &str = "satex-feature-model.tex";

/// What a package's model says whatever document asks, kept on disk: its records without `value` and
/// `applied`, each with what those read of the key.
#[derive(Serialize, Deserialize)]
struct Offered {
    /// The steps its runs took off the query's budget.
    used: u64,
    features: Vec<Feature>,
}

#[derive(Serialize, Deserialize)]
struct Feature {
    record: Record,
    id: String,
    /// A load option the load can give, and whether only the load can (`\DeclareOption`).
    option: bool,
    declared: bool,
    code: Option<String>,
    stores: Vec<String>,
}

/// [`Offered`] by the run that loads `package` [`Alone`], or as an earlier query kept it: served while the
/// settings, the installation's trees and every file that run read or looked for are unchanged.
fn offered(document: &Analysis, package: &str, steps: u64) -> Result<Offered, String> {
    let asked = Alone::of(document, package).ok_or_else(|| format!("no package or class `{package}` is found"))?;
    // all the runs are made from, besides the files they read
    let source = format!(
        "feature-model {package} {steps} {:?}",
        (asked.class, &asked.around, &asked.under, asked.cfg.engine, &asked.dir, asked.setup())
    );
    let kept = match Kept::find::<String>(&source, &asked.cfg, None) {
        Ok((text, _)) => match serde_json::from_str(&text) {
            Ok(offered) => return Ok(offered),
            Err(_) => None,
        },
        Err(kept) => kept,
    };
    document.timings.made("feature-model packages run");
    let began = std::time::Instant::now();
    let (run, text) = asked.run();
    let took = began.elapsed();
    let (cfg, path) = (asked.cfg.clone(), asked.dir.join(SOURCE));
    let again = move || Machine::analyze(&text, Some(&path), &cfg);
    let offered = read_off(&run, stem(package), steps, Some(Again { run: &again, took }));
    // a run the clock or a newer text stopped is not what the files give
    if let Some(kept) = kept
        && crate::analysis::probe::whole(&asked.cfg)
    {
        kept.keep(&run, &serde_json::to_string(&offered).map_err(|e| e.to_string())?);
    }
    Ok(offered)
}

/// The run of a document that loads `package` alone, without options: what a package offers and how its
/// features act is the package's, the same for every document. `None` where no such file is found.
///
/// A file that uses names it never defines (a beamer theme) is loaded after what defines them, as
/// `load.expect_detect` does for a file analyzed itself, or under the document's class where that defines them.
struct Alone<'d> {
    document: &'d Analysis,
    root: &'d str,
    class: bool,
    dir: PathBuf,
    cfg: Config,
    /// The class a package is loaded under, and the document's own where it differs.
    around: String,
    under: Option<String>,
}

impl<'d> Alone<'d> {
    fn of(document: &'d Analysis, package: &'d str) -> Option<Self> {
        let root = stem(package);
        let load = document.facts.loads.iter().find(|l| stem(&l.name) == root && l.file.is_some());
        let mut resolver = crate::engine::loader::Resolver::for_project(&document.settings, &document.project);
        let dir = Machine::base_of(Some(document.main_path()));
        let mut is = |name: &str, kind: LoadKind| resolver.resolve(name, kind, &dir).is_some();
        let class = match load.map(|l| l.kind) {
            Some(kind) => kind == LoadKind::Class,
            None if package.is_class_file() => true,
            None => !is(root, LoadKind::Package) && !package.is_package_file(),
        };
        if !is(root, if class { LoadKind::Class } else { LoadKind::Package }) {
            return None;
        }
        let mut cfg = document.settings.clone();
        (cfg.engine, cfg.record_arguments, cfg.trace) = (Some(document.plugins.engine), true, false);
        cfg.limits.build_runs = 1;
        let around = match cfg.load.alone.is_empty() {
            true => "article".to_string(),
            false => cfg.load.alone.clone(),
        };
        let own = document.facts.loads.iter().find(|l| l.kind == LoadKind::Class && l.name != around);
        let under = own.filter(|_| load.is_some()).map(|l| l.name.clone());
        Some(Alone { document, root, class, dir, cfg, around, under })
    }

    /// What the project around the run holds for it.
    fn setup(&self) -> u64 {
        let found = Machine::discovered(&self.cfg, &self.dir);
        crate::analysis::machine::setup_key(&self.cfg, "", &self.dir.join(SOURCE), &found)
    }

    /// The run, and the text it is of.
    fn run(&self) -> (Analysis, String) {
        let Alone { root, class, ref dir, ref cfg, ref around, ref under, document, .. } = *self;
        let mut resolver = crate::engine::loader::Resolver::for_project(&document.settings, &document.project);
        let mut is = |name: &str, kind: LoadKind| resolver.resolve(name, kind, dir).is_some();
        let run = |before: &str| {
            let source = match class {
                true => format!("{before}\\documentclass{{{root}}}\n\\begin{{document}}\n\\end{{document}}\n"),
                false => format!("{before}\\usepackage{{{root}}}\n\\begin{{document}}\n\\end{{document}}\n"),
            };
            (Machine::analyze(&source, Some(&dir.join(SOURCE)), cfg), source)
        };
        let of = |class: &str| format!("\\documentclass{{{class}}}\n");
        let missing = |a: &Analysis| -> Vec<String> {
            let undefined = a.facts.expansions.iter().filter(|e| e.meaning.undefined() && e.cds.is_empty());
            let own = undefined.filter(|e| e.package.is_some_and(|p| stem(a.interner.name(p)) == root));
            own.map(|e| a.interner.name(e.name).to_string()).collect::<BTreeSet<_>>().into_iter().collect()
        };
        let mut best = run(&if class { String::new() } else { of(around) });
        let mut names = missing(&best.0);
        if names.is_empty() || class {
            return best;
        }
        for text in under.iter().map(|c| of(c)) {
            let second = run(&text);
            let left = missing(&second.0);
            if left.len() < names.len() {
                (best, names) = (second, left);
            }
        }
        if names.is_empty() {
            return best;
        }
        let own = |a: &Analysis| a.facts.loads.iter().find(|l| stem(&l.name) == root).and_then(|l| l.file);
        let mut source = String::new();
        let met = Machine::expecting(&best.0, own, class, |files| {
            let first = files.first().filter(|f| is(f, LoadKind::Class));
            let packages = files.iter().skip(first.is_some().into()).map(|p| format!("\\RequirePackage{{{p}}}\n"));
            let (second, text) = run(&(of(first.unwrap_or(around)) + &packages.collect::<String>()));
            source = text;
            second
        });
        if let Some((second, _)) = met.filter(|(second, _)| missing(second).len() < names.len()) {
            best = (second, source);
        }
        best
    }
}

/// The records of `package`'s model: what it [`offered`], with the `value` and `applied` of `document`.
/// Its runs take their steps off `steps`.
fn model(document: &Analysis, package: &str, steps: &mut u64) -> Result<Vec<Record>, String> {
    let Offered { used, features } = offered(document, package, *steps)?;
    *steps -= used;
    let package = stem(package);
    let used = document.facts.loads.iter().find(|l| stem(&l.name) == package && l.file.is_some());
    let records = features.into_iter().map(|mut feature| {
        let mut record = std::mem::take(&mut feature.record);
        record.insert("value".into(), json!(used.map_or_else(Vec::new, |_| held(document, &feature.stores))));
        record.insert("applied".into(), json!(applied(document, package, &feature)));
        record
    });
    Ok(records.collect())
}

/// What the run `analysis` that loads `package` [`Alone`] says of its keys, internal ones aside, with their
/// [`effects`], in at most `steps` steps.
fn read_off(analysis: &Analysis, package: &str, mut steps: u64, again: Option<Again>) -> Offered {
    let all = steps;
    let keys: Vec<Key> = offered_keys(analysis, package);
    let effects = effects(analysis, package, &keys, &mut steps, again);
    // A switch's two values stand below it only where setting it to `false` does more than undo `true`.
    let by_id: BTreeMap<&str, usize> = keys.iter().enumerate().map(|(i, k)| (k.id.as_str(), i)).collect();
    let acts = |i: usize| {
        let (e, id) = (&effects, &keys[i].id);
        !(e.implies[i].is_empty() && e.excludes[i].is_empty() && e.may_exclude[i].is_empty())
            || !(e.loads[i].is_empty() && e.passes[i].is_empty() && e.errors[i].is_empty())
            || by_id.keys().any(|k| k.starts_with(&format!("{id}/")))
    };
    let wrong = |i: usize| keys[i].guessed && !effects.errors[i].is_empty();
    let shown = |i: &usize| {
        let k = &keys[*i];
        if wrong(*i) {
            return false;
        }
        let up = by_id.get(k.parent.as_str()).filter(|&&p| k.kind == Kind::Choice && keys[p].ty == Ty::Bool);
        up.is_none_or(|_| by_id.get(format!("{}/false", k.parent).as_str()).is_some_and(|&f| acts(f)))
    };
    let shown: BTreeSet<usize> = (0..keys.len()).filter(shown).collect();
    let names = |set: &BTreeSet<usize>| {
        // the value of a switch shown as one feature is the switch
        let of = |&j: &usize| if shown.contains(&j) { keys[j].id.clone() } else { keys[j].parent.clone() };
        json!(set.iter().map(of).collect::<BTreeSet<_>>())
    };
    let mut features = Vec::new();
    for (i, key) in keys.iter().enumerate().filter(|(i, _)| shown.contains(i)) {
        let mut record = place(analysis, key.span);
        let taken = |c: &&String| by_id.get(format!("{}/{c}", key.id).as_str()).is_none_or(|&v| !wrong(v));
        let choices: Vec<&String> = key.choices.iter().filter(taken).collect();
        record.insert("package".into(), json!(package));
        record.insert("feature".into(), json!(key.id));
        record.insert("parent".into(), json!(key.parent));
        record.insert("kind".into(), json!(key.kind));
        record.insert("type".into(), json!(key.ty));
        record.insert("default".into(), key.default.as_ref().map_or(Json::Null, |d| json!(d)));
        record.insert("value_required".into(), json!(key.argument.as_deref() == Some("required")));
        record.insert("choices".into(), json!(choices));
        record.insert("implies".into(), names(&effects.implies[i]));
        record.insert("applies".into(), json!(effects.applies[i]));
        record.insert("overrides".into(), names(&effects.overrides[i]));
        let order = if effects.declared_order[i] { "declared later" } else { "given later" };
        let ranked = !effects.overrides[i].is_empty();
        record.insert("wins".into(), if ranked { json!(order) } else { Json::Null });
        record.insert("beats".into(), names(&effects.beats[i]));
        record.insert("excludes".into(), names(&effects.excludes[i]));
        record.insert("may_exclude".into(), names(&effects.may_exclude[i]));
        // the groups it is in, by the names their keys write, and the keys of those groups
        let groups = effects.group_of[i].iter().map(|&g| &effects.groups[g]);
        record.insert("group".into(), json!(groups.clone().map(|(names, _)| names.join(" ")).collect::<Vec<_>>()));
        let others: BTreeSet<usize> =
            groups.flat_map(|(_, members)| members.iter().copied()).filter(|&j| j != i).collect();
        record.insert("alternatives".into(), names(&others));
        let holds = key.kind == Kind::Option && effects.initial[i] && effects.loads[i].is_empty();
        record.insert("initial".into(), json!(key.initial || holds));
        record.insert("usage".into(), effects.usage[i].map_or(Json::Null, |u| json!(u)));
        record.insert("sets".into(), json!(effects.sets[i]));
        record.insert("changes".into(), json!(effects.changes[i]));
        record.insert("loads".into(), json!(effects.loads[i]));
        record.insert("passes".into(), json!(effects.passes[i]));
        record.insert("governs".into(), json!(effects.governs[i]));
        record.insert("errors".into(), json!(effects.errors[i]));
        record.insert("effects".into(), json!(effects.how[i]));
        let (untried, unread) = (effects.untried[i].len(), effects.unread[i]);
        let left_out = [
            effects.cut[i].map(|limit| format!("its own run was cut short (`{limit}`)")),
            (unread > 0).then(|| {
                format!("{unread} statements of the load not run to the end with it (`limits.feature_steps`)")
            }),
            (untried > 0).then(|| format!("not tried together with {untried} others (`limits.feature_steps`)")),
            effects.undecided[i].as_ref().map(|error| format!("not decided for an unknown value: {error}")),
        ];
        let said: Vec<String> = left_out.into_iter().flatten().collect();
        if !said.is_empty() {
            record.insert("note".into(), json!(said.join(", ")));
        }
        record.insert("may".into(), json!(key.may));
        features.push(Feature {
            record,
            id: key.id.clone(),
            option: key.kind == Kind::Option,
            declared: key.dialect == Dialect::Option,
            code: key.code.map(|c| analysis.interner.name(c).to_string()),
            stores: effects.stores[i].clone(),
        });
    }
    Offered { used: all - steps, features }
}

/// `\name=value` for each of `names` as `document` leaves it.
fn held(document: &Analysis, names: &[String]) -> Vec<String> {
    let value = |name: &String| {
        let bare = name.strip_prefix('\\').unwrap_or(name);
        let sym = document.interner.lookup(bare);
        // a register's name stands for the slot that holds its value
        let slot = sym.and_then(|s| match document.env.meaning(s) {
            Meaning::Register(kind, n) if !kind.is_constant() => {
                document.interner.lookup(&format!("{REGISTER_PREFIX}{}{n}", kind.as_str()))
            }
            _ => Some(s),
        });
        let value = slot.map_or("undefined".into(), |s| fingerprint(document, &document.env, s));
        format!("{name}={}", crate::linter::shared::readable(&value))
    };
    names.iter().map(value).collect()
}

/// The places `document` sets `key`: the load that gave the option, and each call outside the package's own
/// files that ran its code.
fn applied(document: &Analysis, package: &str, key: &Feature) -> Vec<Json> {
    let option = key.id.strip_prefix(&format!("{package}/")).filter(|_| key.option);
    let loads = (document.facts.loads.iter()).filter(|l| {
        // a class's options are global: every package that declares one takes it (clsguide § 4.4)
        stem(&l.name) == package || l.kind == LoadKind::Class && key.declared
    });
    let given = loads.filter(|l| {
        l.options.iter().any(|o| option.is_some_and(|name| o.split('=').next().is_some_and(|o| o.trim() == name)))
    });
    let mut places: Vec<_> = given.map(|l| l.call.unwrap_or(l.span)).collect();
    let code = key.code.as_ref().and_then(|c| document.interner.lookup(c));
    let own = document.facts.loads.iter().find(|l| stem(&l.name) == package).and_then(|l| l.file);
    let calls = document.facts.expansions.iter().filter(|e| Some(e.name) == code && !key.declared);
    places.extend(calls.map(|e| e.span).filter(|s| document.project_file(s.file) && own != Some(s.file)));
    let mut seen = BTreeSet::new();
    places.retain(|s| seen.insert((s.file, s.line, s.col)));
    places.into_iter().map(|at| json!(place(document, at))).collect()
}

/// The text of field `f`, empty where it is none.
fn text(r: &Record, f: &str) -> String {
    r.get(f).and_then(Json::as_str).unwrap_or_default().to_string()
}

/// `id` as a quoted name of Graphviz.
fn quote(id: &str) -> String {
    format!("\"{}\"", id.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The names of the features in UVL, whose quoted names hold no quote, dot or line end (the grammar's
/// `ID_NOT_STRICT`): those become `_`, told apart by a number where two features would be one.
fn uvl_names(ids: impl Iterator<Item = String>) -> BTreeMap<String, String> {
    let mut used = BTreeSet::new();
    let mut out = BTreeMap::new();
    for id in ids {
        let name = id.replace(['"', '.', '\n', '\r'], "_");
        let unique = std::iter::once(name.clone()).chain((2..).map(|n| format!("{name}_{n}")));
        let name = unique.into_iter().find(|n| !used.contains(n)).expect("numbers do not end");
        used.insert(name.clone());
        out.entry(id).or_insert(format!("\"{name}\""));
    }
    out
}

/// `key` with `value` as a UVL attribute. Its strings hold no quote and are not empty: an empty one is the bare key.
fn attribute(key: &str, value: &str) -> String {
    match value.is_empty() {
        true => key.to_string(),
        false => format!("{key} '{}'", value.replace('\'', "\u{2019}").replace(['\n', '\r'], " ")),
    }
}

/// How two features are tied, and whether surely.
struct Tie {
    from: String,
    to: String,
    rel: &'static str,
    sure: bool,
}

/// The model as UVL (the Universal Variability Language) or Graphviz: the tree of features with
/// their types, and the constraints whose runs were exact. Those that only may hold are comments.
pub fn render(records: &[Record], dot: bool) -> String {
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
    let ids: BTreeSet<String> = records.iter().map(|r| text(r, "feature")).collect();
    let mut ties: Vec<Tie> = Vec::new();
    // what it hands a package the model does not cover, or an option that package does not declare
    let mut passed: Vec<(String, String)> = Vec::new();
    for r in records {
        let (from, exact) = (text(r, "feature"), text(r, "effects") == "exact");
        for (field, rel, sure) in [
            ("implies", "=>", exact),
            ("excludes", "excludes", true),
            ("may_exclude", "excludes", false),
            ("overrides", "overrides", exact),
        ] {
            for to in list(r, field) {
                // a symmetric relation once, and none to a feature a filter left out
                if (rel != "=>" && to < from) || !ids.contains(&to) {
                    continue;
                }
                ties.push(Tie { from: from.clone(), to, rel, sure });
            }
        }
        for pass in list(r, "passes") {
            let Some((package, options)) = pass.split_once(": ") else { continue };
            for option in options.split(", ") {
                let to = format!("{package}/{option}");
                match ids.contains(&to) {
                    true => ties.push(Tie { from: from.clone(), to, rel: "=>", sure: exact }),
                    false => passed.push((from.clone(), to)),
                }
            }
        }
    }
    if dot {
        // not prose: Graphviz statements
        let mut out = String::from("digraph features {\n  rankdir=LR;\n  node [shape=box, fontname=\"monospace\"];\n");
        for root in &roots {
            let _ = writeln!(out, "  {} [shape=folder];", quote(root)); // not prose: Graphviz
        }
        for r in records {
            let id = text(r, "feature");
            let last = id.strip_prefix(&format!("{}/", text(r, "parent"))).unwrap_or(&id);
            let last = quote(last);
            let label = format!("{}\\n{}\"", &last[..last.len() - 1], text(r, "type"));
            let style = if text(r, "effects") == "unknown" { ", style=dashed" } else { "" };
            let _ = writeln!(out, "  {} [label={label}{style}];", quote(&id)); // not prose: Graphviz
            let _ = writeln!(out, "  {} -> {};", quote(&text(r, "parent")), quote(&id)); // not prose: Graphviz
        }
        for Tie { from, to, rel, sure } in ties {
            let (color, dir) = match rel {
                "=>" => ("blue", "forward"),
                "excludes" => ("red", "none"),
                _ => ("orange", "none"),
            };
            // overriding is no constraint: both may be given
            let style = if sure && rel != "overrides" { "solid" } else { "dashed" };
            let _ = writeln!(
                out,
                "  {} -> {} [color={color}, dir={dir}, style={style}, label=\"{rel}\"];", // not prose: Graphviz
                quote(&from),
                quote(&to)
            );
        }
        out.push_str("}\n");
        return out;
    }
    let names = uvl_names(roots.iter().cloned().chain(records.iter().map(|r| text(r, "feature"))));
    fn tree(
        out: &mut String,
        children: &BTreeMap<String, Vec<&Record>>,
        names: &BTreeMap<String, String>,
        id: &str,
        depth: usize,
    ) {
        // the values of a key are alternatives, the keys below it are options
        let (values, keys): (Vec<&Record>, Vec<&Record>) =
            children.get(id).into_iter().flatten().copied().partition(|k| text(k, "kind") == "choice");
        for (kids, word) in [(values, "alternative"), (keys, "optional")] {
            if !kids.is_empty() {
                let _ = writeln!(out, "{}{word}", "    ".repeat(depth));
            }
            for k in kids {
                let id = text(k, "feature");
                let typed = match (text(k, "type").as_str(), text(k, "kind").as_str()) {
                    (_, "choice") => "",
                    ("value" | "style", _) => "String ",
                    _ => "",
                };
                let mut attributes = Vec::new();
                let name = &names[&id];
                if name[1..name.len() - 1] != id {
                    attributes.push(attribute("name", &id));
                }
                if let Some(d) = k.get("default").and_then(Json::as_str) {
                    attributes.push(attribute("default", d));
                }
                if k.get("initial").and_then(Json::as_bool) == Some(true) {
                    attributes.push("initial true".into());
                }
                if let Some(u) = k.get("usage").and_then(Json::as_str) {
                    attributes.push(attribute("usage", u));
                }
                if text(k, "effects") == "unknown" {
                    attributes.push("unknown".into());
                }
                let attrs =
                    if attributes.is_empty() { String::new() } else { format!(" {{{}}}", attributes.join(", ")) };
                let _ = writeln!(out, "{}{typed}{name}{attrs}", "    ".repeat(depth + 1));
                tree(out, children, names, &id, depth + 2);
            }
        }
    }
    let mut out = String::from("features\n");
    match roots.as_slice() {
        [one] => {
            let _ = writeln!(out, "    {}", names[one]);
            tree(&mut out, &children, &names, one, 2);
        }
        many => {
            out.push_str("    document\n");
            if !many.is_empty() {
                out.push_str("        optional\n");
            }
            for root in many {
                let _ = writeln!(out, "            {}", names[root]);
                tree(&mut out, &children, &names, root, 4);
            }
        }
    }
    let mut lines: Vec<String> = Vec::new();
    // the groups of keys the last given of holds, once each
    let mut groups: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for r in records {
        for g in list(r, "group") {
            groups.entry(format!("{}/{g}", text(r, "package"))).or_default().insert(text(r, "feature"));
        }
    }
    for (g, members) in &groups {
        let members: Vec<&str> = members.iter().map(|m| names[m].as_str()).collect();
        lines.push(format!("// one holds, the last set ({g}): {}", members.join(" | ")));
    }
    for r in records {
        // what always errs is no choice a document has
        let wrong = list(r, "errors");
        if let (Some(error), "exact", id) = (wrong.first(), text(r, "effects").as_str(), text(r, "feature")) {
            lines.push(format!("!{} // {}", names[&id], error.replace(['\n', '\r'], " ")));
        }
    }
    for Tie { from, to, rel, sure } in &ties {
        let (a, b) = (&names[from], &names[to]);
        // two keys that override each other may both be given: no constraint, the later one wins
        lines.push(match (*rel, sure) {
            ("=>", true) => format!("{a} => {b}"),
            ("=>", false) => format!("// may: {a} => {b}"),
            ("excludes", true) => format!("!({a} & {b})"),
            ("excludes", false) => format!("// may: !({a} & {b})"),
            _ => format!("// overrides: {a} {b}"),
        });
    }
    lines.extend(passed.iter().map(|(a, b)| format!("// passes: {} {}", names[a], quote(b))));
    // a section of comments alone is empty, which the grammar has none of
    let rules = lines.iter().any(|l| !l.starts_with("//"));
    if rules {
        out.push_str("constraints\n");
    }
    for line in &lines {
        // a name may hold a line end (`^^J`), which would start a statement of its own
        let _ = writeln!(out, "    {}", line.replace(['\n', '\r'], " "));
    }
    out
}
