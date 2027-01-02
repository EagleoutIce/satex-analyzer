//! `satex query feature-model`: a package's [`interface`] as a feature model, with the constraints
//! its [`effects`] show, as records, UVL or Graphviz.

use crate::util::ends::Ends as _;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use crate::analysis::machine::{Analysis, Machine};
use crate::caches::document::Kept;
use crate::engine::builtins::LoadKind;
use crate::engine::tex::{Meaning, Sym, UNNUMBERED};
use crate::project::config::Config;
use crate::queries::interface::{
    Again, Dialect, Key, Kind, Tried, Ty, effects, fingerprint, offered_keys, shown, stem, unwritten,
};
use crate::queries::query::{Record, place};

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
    let mut left = analysis.settings.limits.feature_steps;
    for (i, package) in packages.iter().enumerate() {
        let share = left / (packages.len() - i) as u64;
        let mut steps = share;
        out.extend(model(analysis, package, &mut steps)?);
        left -= share - steps;
    }
    Ok(out)
}

const SOURCE: &str = "satex-feature-model.tex";

#[derive(Serialize, Deserialize)]
struct Offered {
    used: u64,
    features: Vec<Feature>,
}

#[derive(Serialize, Deserialize)]
struct Feature {
    record: Record,
    id: String,
    option: bool,
    declared: bool,
    code: Option<String>,
    stores: Vec<String>,
}

fn offered(document: &Analysis, package: &str, steps: u64) -> Result<Offered, String> {
    crate::caches::document::at_noon(|| offered_then(document, package, steps))
}

fn offered_then(document: &Analysis, package: &str, steps: u64) -> Result<Offered, String> {
    let asked = Alone::of(document, package).ok_or_else(|| format!("no package or class `{package}` is found"))?;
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
    let (run, before) = asked.run();
    let took = began.elapsed();
    let tried = asked.tried(&run, &before);
    let text = asked.source(&before, "");
    let (cfg, path) = (asked.cfg.clone(), asked.dir.join(SOURCE));
    let again = move || Machine::analyze(&text, Some(&path), &cfg);
    let mut offered = read_off(&run, stem(package), &tried, steps, Some(Again { run: &again, took }));
    asked.confirm(&run, &before, &mut offered.features);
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

    fn setup(&self) -> u64 {
        let found = Machine::discovered(&self.cfg, &self.dir);
        crate::analysis::machine::setup_key(&self.cfg, "", &self.dir.join(SOURCE), &found)
    }

    fn source(&self, before: &str, options: &str) -> String {
        let load = if self.class { "documentclass" } else { "usepackage" };
        format!("{before}\\{load}{options}{{{}}}\n\\begin{{document}}\n\\end{{document}}\n", self.root)
    }

    fn analyze(&self, before: &str, options: &str) -> Analysis {
        Machine::analyze(&self.source(before, options), Some(&self.dir.join(SOURCE)), &self.cfg)
    }

    /// Loads the package once more with every key that seems to be an option: TeX's own code runs the keys of the
    /// families it reads the options with, and no key of another.
    fn tried(&self, plain: &Analysis, before: &str) -> Tried {
        let keys: Vec<Key> = offered_keys(plain, self.root, &Tried::default());
        let seeming: BTreeSet<&str> = keys.iter().filter_map(|k| Some(k.stored.as_ref()?.0.as_str())).collect();
        if seeming.is_empty() {
            return Tried::default();
        }
        let plainly = |c: char| c.is_alphanumeric() || matches!(c, '-' | '.' | '/' | '@');
        let given: Vec<(&Key, &str, Sym)> = (keys.iter())
            .filter_map(|k| Some((k, k.stored.as_ref()?, k.code?)))
            .filter(|(_, (_, name), _)| name.chars().all(plainly))
            .map(|(k, (family, _), code)| (k, family.as_str(), code))
            .collect();
        let options: Vec<String> = given.iter().filter_map(|(k, ..)| k.as_option()).collect();
        let with = self.analyze(before, &format!("[{}]", options.join(",")));
        let count = |a: &Analysis, code: &str| -> u64 {
            let code = a.interner.lookup(code);
            a.facts.expansions.iter().filter(|e| Some(e.name) == code).map(|e| u64::from(e.count)).sum()
        };
        let ran = |code: Sym| {
            let name = plain.interner.name(code);
            count(&with, name) > count(plain, name)
        };
        let taken: BTreeSet<&str> = given.iter().filter(|(.., code)| ran(*code)).map(|(_, f, _)| *f).collect();
        let whole = crate::queries::verdict::incomplete(&with, 0).is_none();
        let sure = |family: &&str| whole && given.iter().any(|(_, f, _)| f == family);
        let (refused, unsure): (Vec<&str>, Vec<&str>) = seeming.difference(&taken).copied().partition(sure);
        let named = |families: Vec<&str>| families.into_iter().map(str::to_string).collect();
        Tried { refused: named(refused), unsure: named(unsure) }
    }

    /// A trial sets an option after the load, but LaTeX takes it while loading. So an error is claimed only as the
    /// document that gives the option raises it, or as the trial does where that run does not end.
    fn confirm(&self, plain: &Analysis, before: &str, features: &mut [Feature]) {
        let raised = |a: &Analysis| -> BTreeSet<String> {
            let certain = a.facts.raised.iter().filter(|e| e.certain);
            certain.map(|e| shown(e.text.split("\n\n").next().unwrap_or_default())).collect()
        };
        let own = raised(plain);
        for feature in features {
            let erred = feature.record.get("errors").and_then(Json::as_array).is_some_and(|e| !e.is_empty());
            let name = feature.id.strip_prefix(self.root).and_then(|n| n.strip_prefix('/'));
            let Some(name) = name.filter(|_| erred && feature.option) else { continue };
            let with = self.analyze(before, &format!("[{}]", name.replacen('/', "=", 1)));
            if crate::queries::verdict::incomplete(&with, 0).is_none() {
                let errors: Vec<String> = raised(&with).difference(&own).cloned().collect();
                feature.record.insert("errors".into(), json!(errors));
            }
        }
    }

    /// The run, and what stands before the load in its source.
    fn run(&self) -> (Analysis, String) {
        let Alone { root, class, ref dir, ref around, ref under, document, .. } = *self;
        let mut resolver = crate::engine::loader::Resolver::for_project(&document.settings, &document.project);
        let mut is = |name: &str, kind: LoadKind| resolver.resolve(name, kind, dir).is_some();
        let run = |before: &str| (self.analyze(before, ""), before.to_string());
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

fn read_off(analysis: &Analysis, package: &str, tried: &Tried, mut steps: u64, again: Option<Again>) -> Offered {
    let all = steps;
    let keys: Vec<Key> = offered_keys(analysis, package, tried);
    let effects = effects(analysis, package, &keys, tried, &mut steps, again);
    // A switch's values stand below it only where `false` does more than undo `true`.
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
        let of = |&j: &usize| if shown.contains(&j) { keys[j].id.clone() } else { keys[j].parent.clone() };
        json!(set.iter().map(of).collect::<BTreeSet<_>>())
    };
    let whole = crate::queries::verdict::incomplete(analysis, 0).is_none();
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
        let groups = effects.group_of[i].iter().map(|&g| &effects.groups[g]);
        record.insert("group".into(), json!(groups.clone().map(|(names, _)| names.join(" ")).collect::<Vec<_>>()));
        let others: BTreeSet<usize> =
            groups.flat_map(|(_, members)| members.iter().copied()).filter(|&j| j != i).collect();
        record.insert("alternatives".into(), names(&others));
        // Giving it changes nothing: that shows it is on, unless it also loads. A load that did not run to its
        // end shows neither that nor that it is off.
        let option = key.kind == Kind::Option;
        let holds = option && effects.initial[i] && effects.loads[i].is_empty();
        let unknown = option && (key.initial == Some(false) || effects.initial[i] || !whole);
        let initial = match key.initial == Some(true) || (whole && holds) {
            true => json!(true),
            false if unknown => json!("unknown"),
            false => json!(false),
        };
        record.insert("initial".into(), initial);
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
            (key.stored.as_ref().is_some_and(|(family, _)| tried.unsure.contains(family)))
                .then(|| "whether the load takes it as an option is unknown".to_string()),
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

fn held(document: &Analysis, names: &[String]) -> Vec<String> {
    let value = |name: &String| {
        let bare = name.strip_prefix('\\').unwrap_or(name);
        let sym = document.interner.lookup(bare);
        let value = sym.map_or("undefined".into(), |s| match document.env.meaning(s) {
            Meaning::Register(kind, n) if !kind.is_constant() && n != UNNUMBERED => {
                match document.interner.register_named(kind, n.into()) {
                    Some(slot) => fingerprint(document, &document.env, slot),
                    None => unwritten(document, &document.env, kind),
                }
            }
            _ => fingerprint(document, &document.env, s),
        });
        format!("{name}={}", crate::linter::shared::readable(&value))
    };
    names.iter().map(value).collect()
}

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

fn text(r: &Record, f: &str) -> String {
    r.get(f).and_then(Json::as_str).unwrap_or_default().to_string()
}

fn quote(id: &str) -> String {
    format!("\"{}\"", id.replace('\\', "\\\\").replace('"', "\\\""))
}

/// UVL quoted names hold no quote, dot or line end.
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

fn attribute(key: &str, value: &str) -> String {
    match value.is_empty() {
        true => key.to_string(),
        false => format!("{key} '{}'", value.replace('\'', "\u{2019}").replace(['\n', '\r'], " ")),
    }
}

struct Tie {
    from: String,
    to: String,
    rel: &'static str,
    sure: bool,
}

/// Constraints that only may hold are written as comments.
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
    let mut groups: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for r in records {
        for g in list(r, "group") {
            groups.entry(format!("{}/{g}", text(r, "package"))).or_default().insert(text(r, "feature"));
        }
    }
    // `\ProcessOptions` runs the options as declared, so one of them wins however they are given; its star and a
    // key list run them as given
    let declared = |m: &String| records.iter().any(|r| text(r, "feature") == *m && text(r, "wins") == "declared later");
    let beaten =
        |m: &String| records.iter().filter(|r| text(r, "feature") == *m).flat_map(|r| list(r, "beats")).collect();
    for (g, members) in &groups {
        let said: Vec<&str> = members.iter().map(|m| names[m].as_str()).collect();
        let order = match members.iter().all(declared) {
            true => {
                let mut ranked: Vec<&String> = members.iter().collect();
                ranked.sort_by_cached_key(|m| {
                    let under: BTreeSet<String> = beaten(m);
                    std::cmp::Reverse(under.intersection(members).count())
                });
                let order: Vec<&str> = ranked.iter().map(|m| names[*m].as_str()).collect();
                format!("// one holds, in whatever order given ({g}): {}", order.join(" over "))
            }
            false => format!("// one holds, the last set ({g}): {}", said.join(" | ")),
        };
        lines.push(order);
    }
    for r in records {
        let wrong = list(r, "errors");
        if let (Some(error), "exact", id) = (wrong.first(), text(r, "effects").as_str(), text(r, "feature")) {
            lines.push(format!("!{} // {}", names[&id], error.replace(['\n', '\r'], " ")));
        }
    }
    for Tie { from, to, rel, sure } in &ties {
        let (a, b) = (&names[from], &names[to]);
        lines.push(match (*rel, sure) {
            ("=>", true) => format!("{a} => {b}"),
            ("=>", false) => format!("// may: {a} => {b}"),
            ("excludes", true) => format!("!({a} & {b})"),
            ("excludes", false) => format!("// may: !({a} & {b})"),
            _ => format!("// overrides: {a} {b}"),
        });
    }
    lines.extend(passed.iter().map(|(a, b)| format!("// passes: {} {}", names[a], quote(b))));
    let rules = lines.iter().any(|l| !l.starts_with("//"));
    if rules {
        out.push_str("constraints\n");
    }
    for line in &lines {
        let _ = writeln!(out, "    {}", line.replace(['\n', '\r'], " "));
    }
    out
}
