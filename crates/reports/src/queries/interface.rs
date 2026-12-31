//! A package's options and keys and what setting each does, for the `options`, `keys`, `controls` and
//! `feature-model` queries. [`effects`] sets each key alone from the state at `\begin{document}`.

use crate::util::ends::{Ends as _, LOADED, STY, package_file};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use serde_json::Value as Json;

use crate::analysis::facts::Definition;
use crate::analysis::machine::{Analysis, Machine};
use crate::engine::builtins::LoadKind;
use crate::engine::env::{ReadKind, Touched};
use crate::engine::tex::{MacroDef, Meaning, RegKind, Span, Sym, Token, detokenize};
use crate::project::config::Config;
use crate::queries::query::{Record, all_keys, declared_handler, option_families, option_handler};

const MACHINERY_FAMILY: usize = 3;

const IDLE: &str = concat!(
    "\\def\\@currname{satexfm}\\def\\@currext{sty}\\def\\CurrentOption{k}",
    "\\ifcsname InputIfFileExists\\endcsname\\InputIfFileExists{null.tex}{}{}\\fi",
    "\\ifcsname define@key\\endcsname\\define@key{satexfm}{k}{}\\setkeys{satexfm}{k=v}\\fi",
    "\\ifcsname pgfkeys\\endcsname\\pgfkeys{/satexfm/k/.code={},/satexfm/.cd,k=v}\\fi",
    "\\ifcsname keys_set:nn\\endcsname\\csname keys_define:nn\\endcsname{satexfm}{k.code:n={}}",
    "\\csname keys_set:nn\\endcsname{satexfm}{k=v}\\fi",
);

const HELPERS: usize = 3;

const VALUE: &str = "satexfm@value";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dialect {
    Option,
    Keyval,
    Pgf,
    L3,
    Group,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Option,
    Key,
    Choice,
    Group,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Ty {
    Flag,
    Bool,
    Choice,
    Value,
    Style,
    Group,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum How {
    Exact,
    May,
    Unknown,
    None,
}

pub struct Key {
    pub id: String,
    pub parent: String,
    pub dialect: Dialect,
    pub kind: Kind,
    pub ty: Ty,
    pub choices: Vec<String>,
    pub default: Option<String>,
    pub argument: Option<String>,
    pub internal: bool,
    pub span: Span,
    pub code: Option<Sym>,
    recorded: Option<Rc<MacroDef>>,
    pub set: Option<String>,
    pub guessed: bool,
    pub may: bool,
    pub applied: Vec<Span>,
    /// The package's own `\ExecuteOptions` ran it before the document's options (clsguide § 4.4).
    pub initial: bool,
    first: Option<Rc<MacroDef>>,
    /// The family and name an option's key has there. A declared option has none.
    pub stored: Option<(String, String)>,
}

/// The option families of a package by what a load given their keys did.
#[derive(Default)]
pub(crate) struct Tried {
    pub refused: BTreeSet<String>,
    pub unsure: BTreeSet<String>,
}

fn node(id: String, parent: String) -> Key {
    Key {
        id,
        parent,
        dialect: Dialect::Group,
        kind: Kind::Group,
        ty: Ty::Group,
        choices: Vec::new(),
        default: None,
        argument: None,
        internal: false,
        span: Span::default(),
        code: None,
        recorded: None,
        set: None,
        guessed: false,
        may: false,
        applied: Vec::new(),
        initial: false,
        first: None,
        stored: None,
    }
}

impl Key {
    /// As it stands in a list of options, with a value where its code asks for one.
    pub(crate) fn as_option(&self) -> Option<String> {
        let (_, name) = self.stored.as_ref()?;
        Some(match (&self.default, self.ty, self.choices.first()) {
            (Some(_), ..) | (None, Ty::Flag | Ty::Bool, _) => name.clone(),
            (None, _, choice) => format!("{name}={{{}}}", choice.map_or("1", String::as_str)),
        })
    }
}

fn values(key: &Key) -> Vec<&str> {
    match key.ty {
        Ty::Bool => vec!["false", "true"],
        Ty::Choice => key.choices.iter().map(String::as_str).collect(),
        _ => Vec::new(),
    }
}

fn valued(key: &Key, value: &str, set: String) -> Key {
    Key {
        dialect: key.dialect,
        kind: Kind::Choice,
        ty: Ty::Value,
        internal: key.internal,
        span: key.span,
        set: Some(set),
        ..node(format!("{}/{value}", key.id), key.id.clone())
    }
}

pub(crate) fn stem(name: &str) -> &str {
    let name = name.rsplit('/').next().unwrap_or(name);
    name.load_stem()
}

fn owned(analysis: &Analysis, def: &Definition, package: &str) -> bool {
    def.package.is_some_and(|p| stem(analysis.interner.name(p)) == stem(package))
}

pub(crate) fn ends(analysis: &Analysis, def: &Definition, file: &str) -> bool {
    owned(analysis, def, file) || def.via.is_some_and(|v| analysis.interner.name(v) == format!("{file}-h@@k"))
}

pub(crate) fn interface(analysis: &Analysis, package: &str, tried: &Tried) -> Vec<Key> {
    let root = stem(package).to_string();
    let mut out: BTreeMap<String, Key> = BTreeMap::new();
    let sym = |name: &str| analysis.interner.lookup(name);
    let internal =
        |path: &str| path.split('/').any(|p| p.starts_with('.') || analysis.settings.conventions.is_internal(p));
    let loaded = analysis.facts.loads.iter().find(|l| stem(&l.name) == root);
    let ext = loaded.and_then(|l| l.kind.ending()).unwrap_or(STY);
    let loading = |code: String| {
        let hook = format!("\\csname {root}.{ext}-h@@k\\endcsname");
        let current = format!("\\def\\@currname{{{root}}}\\def\\@currext{{{ext}}}");
        format!("{current}\\expandafter\\let{hook}\\@empty{code}{hook}\\expandafter\\let{hook}\\@empty")
    };
    let handler = declared_handler(analysis, &root);
    let own = analysis.facts.loads.iter().find(|l| stem(&l.name) == root).and_then(|l| l.file);
    let written = |def: &Definition| {
        let mut code = def.mac.iter().flat_map(|mac| mac.replacement_text.iter()).map(|t| t.span);
        let inside = code.find(|s| Some(s.file) == own && s.line > 0);
        inside.filter(|_| Some(def.span.file) != own).unwrap_or(def.span)
    };
    for def in analysis.facts.defs.iter().filter(|d| owned(analysis, d, package)) {
        let name = analysis.interner.name(def.name);
        let option = match def.tag {
            "option" => def.subject.map(|s| analysis.interner.name(s).to_string()),
            _ => handler.filter(|h| std::ptr::eq(*h, def)).map(|_| "*".to_string()),
        };
        let Some(option) = option.filter(|_| def.mac.is_some()) else { continue };
        let given = if option == "*" { format!("\\{VALUE}") } else { option.clone() };
        let key = Key {
            dialect: Dialect::Option,
            kind: Kind::Option,
            ty: Ty::Flag,
            internal: internal(&option),
            span: written(def),
            code: Some(def.name),
            recorded: def.mac.clone(),
            set: Some(loading(format!("\\def\\CurrentOption{{{given}}}\\csname {name}\\endcsname"))),
            ..node(format!("{root}/{option}"), root.clone())
        };
        // the code `\DeclareOption` gave: the kernel's `\@use@ption` empties a given option's afterwards
        out.entry(key.id.clone()).or_insert(key);
    }
    let rows = all_keys(analysis, None);
    let text = |r: &Record, f: &str| r.get(f).and_then(Json::as_str).map(str::to_string);
    let list = |r: &Record, f: &str| -> Vec<String> {
        r.get(f).and_then(Json::as_array).into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect()
    };
    let flag = |r: &Record, f: &str| r.get(f).and_then(Json::as_bool).unwrap_or(false);
    let mine = |r: &&Record| text(r, "package").is_some_and(|p| stem(&p) == root);
    let (handled, _) = option_handler(analysis, package);
    let declared = option_families(analysis, package);
    for r in rows.iter().filter(mine).filter(|r| text(r, "dialect").as_deref() == Some("keyval")) {
        let (Some(path), Some(store)) = (text(r, "key"), text(r, "store")) else { continue };
        let Some((family, name)) = path.rsplit_once('/') else { continue };
        let Some(code) = sym(&format!("{store}{name}")) else { continue };
        let seems = family == root
            || LOADED.iter().any(|e| family == format!("{root}.{e}") || family.ends_with(&format!(".{root}.{e}")))
            || handled.iter().any(|h| h == family)
            || declared.contains(family);
        let options = seems && !tried.refused.contains(family);
        let alone = family == root && !out.contains_key(&format!("{root}/{name}"));
        let parent = if options || alone { root.clone() } else { format!("{root}/{family}") };
        let body = text(r, "value").unwrap_or_default();
        let mut choices = list(r, "choices");
        let stored = text(r, "default");
        let marker = stored.as_ref().is_some_and(|d| d.contains('@'));
        let unknown = stored.as_deref() == Some("unknown");
        let default = stored.clone().filter(|_| !marker && !unknown);
        let forbidden = text(r, "argument").as_deref() == Some("forbidden");
        let read = choices.len();
        if let Some(d) = default.as_ref().filter(|d| read > 0 && !d.is_empty() && !d.contains(['\\', '{', ','])) {
            let more = [Some(d.as_str()), (d == "true").then_some("false")];
            more.into_iter().flatten().for_each(|v| {
                if !choices.iter().any(|c| c == v) {
                    choices.push(v.to_string());
                }
            });
            choices[..].sort();
        }
        let guessed = choices.len() > read && !list(r, "choices").iter().any(|c| c == "false");
        let ty = match (&default, choices.is_empty()) {
            _ if forbidden => Ty::Flag,
            (_, false) if choices.iter().eq(["false", "true"].iter()) => Ty::Bool,
            (_, false) => Ty::Choice,
            (Some(d), _) if d == "true" => Ty::Bool,
            (Some(d), _) if d.is_empty() && !body.contains('#') => Ty::Flag,
            (Some(_), _) => Ty::Value,
            (None, _) if marker => Ty::Flag,
            (None, _) if unknown || body.contains('#') => Ty::Value,
            (None, _) => Ty::Flag,
        };
        let given = match (&default, ty) {
            (Some(d), _) => Some(d.clone()),
            (None, Ty::Bool) => Some("true".into()),
            (None, Ty::Choice) => None,
            _ => Some(format!("\\{VALUE}")),
        };
        let during = |code: String| if options { loading(code) } else { code };
        let def = analysis.facts.defs.iter().find(|d| d.name == code);
        let set = |value: &str| during(format!("\\csname {store}{name}\\endcsname{{{value}}}"));
        let key = Key {
            dialect: Dialect::Keyval,
            kind: if options { Kind::Option } else { Kind::Key },
            ty,
            choices,
            default: if unknown { stored.clone() } else { default },
            internal: flag(r, "internal"),
            span: def.map_or(Span::default(), |d| d.span),
            code: Some(code),
            set: match ty == Ty::Flag && sym(&format!("{store}{name}@default")).is_some() {
                true => Some(during(format!("\\csname {store}{name}@default\\endcsname"))),
                false => given.as_deref().map(set),
            },
            stored: options.then(|| (family.to_string(), name.to_string())),
            ..node(format!("{parent}/{name}"), parent.clone())
        };
        // `\ds@x` beside a key x is one option: the one the load ran stands for it
        let ran = |s: Option<Sym>| analysis.facts.expansions.iter().any(|e| Some(e.name) == s);
        if out.get(&key.id).is_some_and(|o| o.dialect == Dialect::Option && ran(o.code) && !ran(key.code)) {
            continue;
        }
        for value in values(&key) {
            let one = Key { guessed: guessed && value == "false", ..valued(&key, value, set(value)) };
            out.insert(one.id.clone(), one);
        }
        out.insert(key.id.clone(), key);
    }
    let declares = out.values().any(|k| k.dialect == Dialect::Option && !k.id.ends_with("/*"));
    let own_list = sym(&format!("opt@{root}.{ext}"));
    let processed = sym("@unprocessedoptions");
    let reads_own = (analysis.facts.expansions.iter())
        .any(|e| Some(e.name) == own_list && e.package.is_some_and(|p| stem(analysis.interner.name(p)) == root))
        || analysis.facts.defs.iter().any(|d| Some(d.name) == processed && ends(analysis, d, &format!("{root}.{ext}")));
    let stored: Vec<&Record> = rows.iter().filter(|r| text(r, "dialect").as_deref() != Some("keyval")).collect();
    let families: BTreeSet<String> = stored
        .iter()
        .filter(|r| text(r, "kind").as_deref() == Some("is family"))
        .filter_map(|r| text(r, "key"))
        .collect();
    let mine: Vec<&Record> = stored.iter().copied().filter(mine).collect();
    let paths: BTreeSet<String> = mine.iter().filter_map(|r| text(r, "key")).collect();
    let choosers: BTreeSet<String> = (mine.iter())
        .filter_map(|r| Some((text(r, "key")?, list(r, "choices"))))
        .filter(|(path, choices)| choices.iter().any(|c| paths.contains(&format!("{path}/{c}"))))
        .map(|(path, _)| path)
        .collect();
    for r in &mine {
        let (Some(path), Some(kind)) = (text(r, "key"), text(r, "kind")) else { continue };
        let (up, last) = path.rsplit_once('/').unwrap_or(("", &path));
        if kind == "is family" || path.ends_with('/') || last.starts_with('.') {
            continue;
        }
        let choice = choosers.contains(up);
        // l3keys answers a value its choice lacks with the `unknown` child: an error, no choice
        if choice && last == "unknown" {
            continue;
        }
        let l3 = !path.starts_with('/');
        let default = text(r, "default");
        let choices = list(r, "choices");
        let truth = choices.iter().eq(["false", "true"].iter()) || kind == "is if";
        let (key, value) = match choice {
            true => (up.to_string(), last.to_string()),
            false if truth => (path.clone(), default.clone().unwrap_or_else(|| "true".into())),
            false => (path.clone(), default.clone().unwrap_or_else(|| format!("\\{VALUE}"))),
        };
        let first = |key: &str| {
            if l3 {
                key.split('/').next().unwrap_or_default().to_string()
            } else {
                key.split('/').take(2).collect::<Vec<_>>().join("/")
            }
        };
        let family = (families.iter().filter(|f| key.starts_with(&format!("{f}/"))).max_by_key(|f| f.len()).cloned())
            .unwrap_or_else(|| first(&key));
        let seems = match l3 {
            true => family == root,
            false => {
                handled.iter().any(|h| h.trim_matches('/') == family.trim_matches('/'))
                    || (family.trim_start_matches('/') == root && !declares && reads_own)
            }
        };
        let options = seems && !tried.refused.contains(&family);
        let setter = match l3 {
            true => format!("\\csname keys_set:nn\\endcsname{{{family}}}"),
            false => format!("\\pgfkeys{{{family}/.cd,"),
        };
        let setter = |value: &str| {
            let name = &key[family.len() + 1..];
            let code = match l3 {
                true => format!("{setter}{{{name}={{{value}}}}}"),
                false => format!("{setter}{name}={{{value}}}}}"),
            };
            if options { loading(code) } else { code }
        };
        let settable = kind != "initial" && !choosers.contains(&path) && key.len() > family.len();
        let set = settable.then(|| setter(&value));
        let code = match (l3, kind.as_str()) {
            (true, _) => sym(&format!("key code > {path}")),
            (false, "initial") => sym(&format!("pgfk@{path}")),
            _ => sym(&format!("pgfk@{path}/.@cmd")),
        };
        let ty = match kind.as_str() {
            _ if choice => Ty::Value,
            _ if truth => Ty::Bool,
            _ if !choices.is_empty() => Ty::Choice,
            "style" | "style args" => Ty::Style,
            _ => Ty::Value,
        };
        let parent = if choice || !up.is_empty() { up.to_string() } else { root.clone() };
        let key = Key {
            dialect: if l3 { Dialect::L3 } else { Dialect::Pgf },
            kind: if choice {
                Kind::Choice
            } else if options {
                Kind::Option
            } else {
                Kind::Key
            },
            ty,
            choices,
            default,
            argument: text(r, "argument"),
            internal: flag(r, "internal"),
            span: code.map_or(Span::default(), |s| crate::queries::query::defined_at(analysis, s)),
            code,
            set,
            stored: key.strip_prefix(&format!("{family}/")).filter(|_| options).map(|n| (family.clone(), n.into())),
            ..node(path.clone(), parent)
        };
        for value in values(&key).into_iter().filter(|_| settable) {
            let one = valued(&key, value, setter(value));
            out.insert(one.id.clone(), one);
        }
        out.insert(path, key);
    }
    let mut groups: Vec<Key> = Vec::new();
    for k in out.values() {
        let mut up = k.parent.clone();
        while up != root && !out.contains_key(&up) && !groups.iter().any(|g| g.id == up) {
            let parent = match up.rsplit_once('/') {
                Some((p, _)) if !p.is_empty() => p.to_string(),
                _ => root.clone(),
            };
            groups.push(node(up.clone(), parent.clone()));
            up = parent;
        }
    }
    out.extend(groups.into_iter().map(|g| (g.id.clone(), g)));
    let mut applied: BTreeMap<Sym, Vec<Span>> = BTreeMap::new();
    for e in analysis.facts.expansions.iter() {
        applied.entry(e.name).or_default().push(e.span);
    }
    // What the package's `\ExecuteOptions` ran: its options before the document's (clsguide § 4.4).
    let execute = sym("ExecuteOptions");
    let initial: BTreeSet<String> = (analysis.facts.expansions.iter())
        .filter(|e| Some(e.name) == execute && e.package.is_some_and(|p| stem(analysis.interner.name(p)) == root))
        .filter_map(|e| e.arguments.first())
        .flat_map(|list| {
            let list = analysis.spelled(list);
            list.split(',').filter_map(|o| Some(o.split('=').next()?.trim().to_string())).collect::<Vec<_>>()
        })
        .collect();
    for k in out.values_mut() {
        let Some(code) = k.code else { continue };
        k.applied = applied.remove(&code).unwrap_or_default();
        k.may = analysis.facts.defs.iter().filter(|d| d.name == code).all(|d| !d.certain);
        k.initial =
            k.kind == Kind::Option && k.id.strip_prefix(&format!("{root}/")).is_some_and(|o| initial.contains(o));
        let mut made = analysis.facts.defs.iter().filter(|d| d.name == code && owned(analysis, d, package));
        if k.recorded.is_none()
            && let (Some(first), Some(last)) = (made.next(), made.last())
            && let (Some(a), Some(b)) = (&first.mac, &last.mac)
            && a.replacement_text != b.replacement_text
        {
            k.first = Some(a.clone());
        }
    }
    let hidden: Vec<String> = out.values().filter(|k| k.internal).map(|k| format!("{}/", k.id)).collect();
    for k in out.values_mut() {
        k.internal |= hidden.iter().any(|h| k.id.starts_with(h.as_str()));
    }
    out.into_values().collect()
}

#[derive(Default)]
pub struct Effects {
    pub implies: Vec<BTreeSet<usize>>,
    pub applies: Vec<Vec<String>>,
    pub overrides: Vec<BTreeSet<usize>>,
    pub excludes: Vec<BTreeSet<usize>>,
    pub may_exclude: Vec<BTreeSet<usize>>,
    pub declared_order: Vec<bool>,
    pub beats: Vec<BTreeSet<usize>>,
    pub initial: Vec<bool>,
    pub sets: Vec<Vec<String>>,
    pub changes: Vec<Vec<Change>>,
    pub loads: Vec<Vec<String>>,
    pub passes: Vec<Vec<String>>,
    pub errors: Vec<Vec<String>>,
    pub stores: Vec<Vec<String>>,
    /// `exact`, `may` where the run passed unknown text or approximated, `unknown` where it was cut short,
    /// met code it could not follow or wrote a name it could not tell, `none` without code to run.
    pub how: Vec<How>,
    pub usage: Vec<Option<&'static str>>,
    pub groups: Vec<(Vec<String>, BTreeSet<usize>)>,
    pub group_of: Vec<Vec<usize>>,
    pub governs: Vec<Vec<String>>,
    pub untried: Vec<BTreeSet<usize>>,
    pub unread: Vec<usize>,
    pub cut: Vec<Option<&'static str>>,
    pub undecided: Vec<Option<String>>,
}

#[derive(Clone, serde::Serialize)]
pub struct Change {
    pub name: String,
    pub from: String,
    pub to: String,
}

type Footprint = BTreeMap<Sym, String>;

struct Run {
    touched: Touched,
    held: Footprint,
    errors: BTreeMap<String, bool>,
    loads: Vec<String>,
    how: How,
    cut: bool,
    steps: u64,
}

struct Pair {
    errors: BTreeMap<String, bool>,
    held: Vec<(String, String)>,
    cut: bool,
    steps: u64,
}

fn pair(m: &mut Machine, text: &str, asked: &BTreeSet<String>, steps: u64) -> Pair {
    let ran = run(m, text, steps).0;
    let named = ran.held.into_iter().map(|(s, v)| (m.out.interner.name(s).to_string(), v));
    let held = named.filter(|(name, _)| asked.contains(name)).collect();
    Pair { errors: ran.errors, held, cut: ran.cut, steps: ran.steps.max(1) }
}

type Asked<S> = (usize, Vec<(Sym, S)>);

struct Purse {
    left: u64,
    probe: u64,
}

impl Purse {
    fn share(&self, keep: u64, runs: usize) -> u64 {
        (self.left.saturating_sub(keep) / runs.max(1) as u64).min(self.probe)
    }

    fn pay(&mut self, run: &Run) {
        self.left = self.left.saturating_sub(run.steps.max(1));
    }
}

type Asker<'a, T> = dyn FnMut(&mut dyn FnMut(usize) -> T) + 'a;

/// Runs the trials of `jobs` in order until `keep` steps are left, `None` for the rest. `helpers` threads take jobs,
/// each on its own trial from `join`. Steps are charged in job order, as if run one after another.
fn side_by_side<T: Send>(
    jobs: usize,
    purse: &mut Purse,
    keep: u64,
    helpers: usize,
    steps: impl Fn(&T) -> u64,
    mut own: impl FnMut(usize) -> T,
    join: impl Fn(&mut Asker<T>) + Sync,
) -> Vec<Option<T>> {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let (next, stop) = (AtomicUsize::new(0), AtomicBool::new(false));
    let take = || Some(next.fetch_add(1, Ordering::Relaxed)).filter(|&job| job < jobs);
    let (send, receive) = std::sync::mpsc::channel::<(usize, T)>();
    let mut told: Vec<Option<T>> = (0..jobs).map(|_| None).collect();
    let started = crate::analysis::probe::run_started();
    std::thread::scope(|scope| {
        for _ in 0..helpers.min(jobs) {
            let (send, join, take, stop) = (send.clone(), &join, &take, &stop);
            let help = move || {
                drop(crate::util::guard::caught(|| {
                    crate::analysis::probe::within_run(started, || {
                        join(&mut |trial| {
                            while let Some(job) = (!stop.load(Ordering::Relaxed)).then(take).flatten() {
                                if send.send((job, trial(job))).is_err() {
                                    return;
                                }
                            }
                        });
                    });
                }));
            };
            let stack = crate::project::config::Config::default().limits.stack.as_u64() as usize;
            drop(std::thread::Builder::new().stack_size(stack).spawn_scoped(scope, help));
        }
        drop(send);
        for job in 0..jobs {
            if purse.left <= keep {
                told.truncate(job);
                break;
            }
            while told[job].is_none() {
                if let Ok((other, answer)) = receive.try_recv() {
                    told[other] = Some(answer);
                } else if let Some(other) = take() {
                    told[other] = Some(own(other));
                } else if let Ok((other, answer)) = receive.recv() {
                    told[other] = Some(answer);
                } else {
                    told[job] = Some(own(job));
                }
            }
            purse.left = purse.left.saturating_sub(told[job].as_ref().map_or(0, &steps));
        }
        stop.store(true, Ordering::Relaxed);
    });
    told.resize_with(jobs, || None);
    told
}

/// A trial reads the files an option loads, as LaTeX would. The package asked about stays unread: the run that
/// loads it again only names what any load writes.
fn trial_config(analysis: &Analysis, package: &str) -> Config {
    let mut cfg = crate::analysis::probe::sandbox_config(&analysis.settings);
    (cfg.load.packages, cfg.load.classes, cfg.load.inputs) = (true, true, true);
    let loads = &analysis.facts.loads;
    let asked = loads.iter().find(|l| stem(&l.name) == stem(package));
    let first = loads.iter().find(|l| l.kind == LoadKind::Package && l.file.is_some());
    cfg.load.skip.extend(asked.or(first).map(|l| stem(&l.name).to_string()));
    cfg
}

fn sandboxed<'c>(cfg: &'c Config, analysis: &Analysis, keys: &[Key]) -> Option<Machine<'c>> {
    let at = if analysis.preamble.is_some() {
        crate::analysis::probe::State::Preamble
    } else {
        crate::analysis::probe::State::End
    };
    let mut m = Machine::sandbox(cfg, analysis, at)?;
    m.catcodes.set('@', crate::engine::tex::Catcode::Letter);
    for k in keys {
        if let (Some(code), Some(mac)) = (k.code, &k.recorded) {
            m.env.set(code, crate::engine::env::Binding::builtin(Meaning::Macro(mac.clone())), true);
        }
    }
    Some(m)
}

/// Gives `keys` the code they had while the package loaded.
fn set_load_code<'k>(m: &mut Machine, keys: impl Iterator<Item = &'k Key>) {
    for k in keys {
        if let (Some(code), Some(first)) = (k.code, &k.first) {
            m.env.set(code, crate::engine::env::Binding::builtin(Meaning::Macro(first.clone())), true);
        }
    }
}

pub(crate) fn offered_keys(analysis: &Analysis, package: &str, tried: &Tried) -> Vec<Key> {
    interface(analysis, package, tried).into_iter().filter(|k| !k.internal).collect()
}

pub(crate) struct Again<'a> {
    pub run: &'a (dyn Fn() -> Analysis + Sync),
    pub took: std::time::Duration,
}

/// A name read before the same text defines it, or only defined, is state: later code may read it.
fn temporaries<'t>(analysis: &'t Analysis, texts: impl Iterator<Item = &'t [Token]>) -> BTreeSet<Sym> {
    use crate::engine::builtins::Primitive;
    use crate::engine::tex::{Catcode, Tok};
    let (mut reused, mut read) = (BTreeSet::new(), BTreeSet::new());
    let bodies = analysis.facts.defs.iter().filter_map(|d| Some(&d.mac.as_ref()?.replacement_text[..]));
    for text in bodies.chain(texts) {
        let (mut made, mut depth): (BTreeMap<Sym, i32>, i32) = (BTreeMap::new(), 0);
        let (mut own, mut before): (Option<(Sym, i32)>, Option<bool>) = (None, None);
        for t in text {
            let prim = match t.tok {
                Tok::Cs(sym) => analysis.env.meaning(sym).prim(),
                _ => None,
            };
            match (t.tok, before) {
                // `\edef\x{\x,y}` reads what `\x` held: its text defines it only at its end
                (Tok::Cs(sym), Some(def)) if !made.contains_key(&sym) => {
                    made.insert(sym, depth);
                    own = if def { Some((sym, depth)) } else { own };
                }
                (Tok::Cs(sym), None) => {
                    let known = made.contains_key(&sym) && own.is_none_or(|(s, at)| s != sym || depth <= at);
                    if known { &mut reused } else { &mut read }.insert(sym);
                }
                _ => {}
            }
            match (t.tok, prim) {
                (Tok::Chr(_, Catcode::Begin), _) => depth += 1,
                (_, Some(Primitive::If(_))) if before.is_none() => depth += 1,
                (_, Some(Primitive::Else | Primitive::Or)) => made.retain(|_, at| *at < depth),
                (Tok::Chr(_, Catcode::End), _) | (_, Some(Primitive::Fi)) => {
                    depth -= 1;
                    made.retain(|_, at| *at <= depth);
                    own = own.filter(|(_, at)| *at < depth);
                }
                _ => {}
            }
            before = match prim {
                Some(Primitive::Def { .. }) => Some(true),
                Some(Primitive::Let { .. }) => Some(false),
                Some(Primitive::ExpandAfter) => before,
                _ => None,
            };
        }
    }
    reused.difference(&read).copied().collect()
}

fn reads_value(m: &Machine, key: &Key) -> bool {
    let code = key.code.filter(|_| key.dialect != Dialect::Option);
    let body = code.and_then(|c| m.env.meaning(c).as_macro().map(|mac| mac.replacement_text.clone()));
    body.is_none_or(|body| body.iter().any(|t| matches!(t.tok, crate::engine::tex::Tok::Param(_))))
}

fn consumed<'r>(runs: impl Iterator<Item = &'r Run> + Clone) -> impl Iterator<Item = Sym> {
    let uses = ReadKind::Meaning.bit() | ReadKind::Value.bit() | ReadKind::Copy.bit();
    let names = move |list: &'r [(Sym, u8)]| list.iter().filter(move |(_, bits)| bits & uses != 0).map(|(s, _)| *s);
    let found: BTreeSet<Sym> = runs.clone().flat_map(|r| names(&r.touched.reads)).collect();
    let mut reread: BTreeMap<Sym, usize> = BTreeMap::new();
    runs.flat_map(|r| names(&r.touched.reread)).for_each(|s| *reread.entry(s).or_default() += 1);
    reread.into_iter().filter(move |(s, users)| *users > 1 && !found.contains(s)).map(|(s, _)| s)
}

pub(crate) fn effects(
    analysis: &Analysis,
    package: &str,
    keys: &[Key],
    tried: &Tried,
    steps: &mut u64,
    another: Option<Again>,
) -> Effects {
    let n = keys.len();
    let cfg = trial_config(analysis, package);
    let Some(mut m) = sandboxed(&cfg, analysis, keys) else {
        return Effects { how: vec![How::Unknown; n], ..Effects::sized(n) };
    };
    let began = (std::time::Instant::now(), *steps);
    let mut purse = Purse { left: *steps, probe: analysis.settings.limits.probe_steps };
    let keep = purse.left / 2;
    let mut waiting = keys.iter().filter(|k| k.set.is_some()).count();
    // A key that errs with its final code but not its first may only be set while the package loads.
    let mut usage = vec![None; n];
    let mut cut_by = vec![None; n];
    let mut runs: Vec<Option<Run>> = Vec::with_capacity(n);
    let mut then: Option<Machine> = None;
    for (i, k) in keys.iter().enumerate() {
        let Some(set) = &k.set else {
            runs.push(None);
            continue;
        };
        let may = purse.share(keep, waiting);
        waiting -= 1;
        let mut ran = run(&mut m, set, may).0;
        purse.pay(&ran);
        if k.first.is_some() && !ran.errors.is_empty() {
            let then = then.get_or_insert_with(|| {
                let mut then = m.beside();
                set_load_code(&mut then, keys.iter());
                then
            });
            let body = body(&mut m, set);
            let loading = run_tokens(&mut m, Some(then), body, set.contains(VALUE), may).0;
            purse.pay(&loading);
            if ran.errors.keys().any(|e| !loading.errors.contains_key(e)) {
                (ran, usage[i]) = (loading, Some("load"));
            }
        }
        if ran.cut && ran.steps >= may {
            cut_by[i] = Some(if may < purse.probe { "limits.feature_steps" } else { "limits.probe_steps" });
        }
        runs.push(Some(ran));
    }
    let only_while_loading: Vec<usize> = (0..n).filter(|&i| usage[i].is_some()).collect();
    set_load_code(&mut m, only_while_loading.iter().map(|&i| &keys[i]));
    let code: BTreeMap<Sym, usize> = keys.iter().enumerate().filter_map(|(i, k)| Some((k.code?, i))).collect();
    let root = stem(package);
    let packages = || analysis.facts.loads.iter().filter(|l| l.kind == LoadKind::Package && l.file.is_some());
    let loaded = packages().find(|l| stem(&l.name) == root).or_else(|| packages().next());
    let loaded = loaded.map(|l| package_file(stem(&l.name)));
    let load = loaded.as_ref().map_or(String::new(), |file| {
        let name = stem(file);
        format!(
            "\\ifcsname RequirePackage\\endcsname\\expandafter\\let\\csname ver@{file}\\endcsname\\relax\\RequirePackage{{{name}}}\\relax\\fi"
        )
    });
    let ran = run(&mut m, &format!("{IDLE}{load}"), purse.probe).0;
    purse.pay(&ran);
    let mut idle: BTreeSet<Sym> = ran.touched.writes.iter().map(|(s, _)| *s).collect();
    let ext =
        packages().chain(analysis.facts.loads.iter()).find(|l| stem(&l.name) == root).and_then(|l| l.kind.ending());
    idle.insert(m.out.interner.intern(&format!("{root}.{}-h@@k", ext.unwrap_or(STY))));
    let of_load = |m: &Machine, s: Sym, loads: &[String]| {
        let (name, Some(file)) = (m.out.interner.name(s), &loaded) else { return false };
        loads
            .iter()
            .map(|l| package_file(stem(l)))
            .filter(|l| name.contains(l.as_str()))
            .any(|l| m.out.interner.lookup(&name.replace(&l, file)).is_some_and(|s| idle.contains(&s)))
    };
    // A package's internals start with its own prefix by convention: a prefix another package used first is machinery.
    let prefix = |name: &str| -> Option<String> {
        let head = name.split_once('@')?.0;
        Some(head.strip_prefix("if").unwrap_or(head).to_string()).filter(|h| !h.is_empty())
    };
    let mut first: BTreeMap<String, Option<String>> = BTreeMap::new();
    for d in analysis.facts.defs.iter() {
        if let Some(head) = prefix(analysis.interner.name(d.name)) {
            first.entry(head).or_insert_with(|| d.package.map(|p| stem(analysis.interner.name(p)).to_string()));
        }
    }
    let owner = |name: &str| prefix(name).and_then(|h| first.get(&h).cloned().flatten());
    let foreign = |name: &str| {
        let module = name.split_once("__").and_then(|(_, rest)| rest.split('_').next());
        module.is_some_and(|m| m != root) || owner(name).is_some_and(|p| !p.starts_with(root))
    };
    let was = |m: &Machine, s: Sym| fingerprint(&m.out, &m.env, s);
    // An option also acts through the load: the code after `\ProcessOptions` reads it. So statements reading a
    // changed name run again from the key's state, and differences are the key's effect.
    let keep = purse.left / 2;
    let statements = statements(&mut m, &mut purse, keep, analysis, root);
    let mut scratch: BTreeSet<Sym> = analysis.graph.scratch_names().into_iter().collect();
    scratch.extend(temporaries(analysis, statements.iter().map(|s| &s.body[..])));
    scratch.extend(consumed(runs.iter().flatten().chain(statements.iter().map(|s| &s.alone))));
    // What the engine says of its last box or paragraph (`\badness`, tex.web § 424) nothing stores in.
    let reported = |m: &Machine, s: Sym| {
        use crate::engine::builtins::Primitive;
        matches!(m.env.meaning(s).prim(), Some(Primitive::LastItem(_)))
    };
    let left: Vec<Option<Footprint>> = (runs.iter())
        .map(|r| {
            let held = r.as_ref()?.held.iter().filter(|(s, _)| !idle.contains(s) && !scratch.contains(s));
            let held = held.filter(|(s, _)| !reported(&m, **s));
            Some(held.filter(|(s, v)| was(&m, **s) != **v).map(|(s, v)| (*s, v.clone())).collect())
        })
        .collect();
    let mut written: Vec<Option<Footprint>> = (runs.iter())
        .map(|r| {
            let r = r.as_ref()?;
            let held = r.held.iter().filter(|(s, _)| !idle.contains(s) && !code.contains_key(s));
            let held = held.filter(|(s, _)| !reported(&m, **s) && !of_load(&m, **s, &r.loads));
            let held = held.filter(|(s, _)| !scratch.contains(s) && !foreign(m.out.interner.name(**s)));
            let held = held.filter(|(s, _)| option_list(m.out.interner.name(**s)).is_none());
            Some(held.map(|(s, v)| (*s, v.clone())).collect())
        })
        .collect();
    // What every key of a family writes to the same value is the family's machinery (KOMA's `\FamilyMemberOfKey`),
    // not a key's state. A family is the store its keys share.
    let family = |k: &Key| k.code.and_then(|c| Some(analysis.interner.name(c).rsplit_once('@')?.0));
    let mut shared: BTreeMap<&str, (usize, Footprint)> = BTreeMap::new();
    for (k, state) in keys.iter().zip(&written) {
        let (Some(state), Some(f)) = (state, family(k)) else { continue };
        let (size, all) = shared.entry(f).or_insert_with(|| (0, state.clone()));
        *size += 1;
        all.retain(|s, v| state.get(s) == Some(v));
    }
    let by_id: BTreeMap<&str, usize> = keys.iter().enumerate().map(|(i, k)| (k.id.as_str(), i)).collect();
    for (k, w) in keys.iter().zip(written.iter_mut()) {
        let of = if k.kind == Kind::Choice { by_id.get(k.parent.as_str()).map_or(k, |&p| &keys[p]) } else { k };
        if let (Some(w), Some((_, machinery))) =
            (w, family(of).and_then(|f| shared.get(f)).filter(|(size, _)| *size >= MACHINERY_FAMILY))
        {
            w.retain(|s, v| machinery.get(s) != Some(v));
        }
    }
    let mut out = Effects::sized(n);
    let unknown: Vec<bool> =
        keys.iter().map(|k| k.set.as_ref().is_some_and(|set| set.contains(VALUE)) && reads_value(&m, k)).collect();
    let aliases = crate::queries::debug::register_aliases(analysis);
    let spelled = |m: &Machine, s: Sym| -> Option<String> {
        match m.out.interner.name(s).strip_prefix(crate::analysis::machine::REGISTER_PREFIX) {
            Some(slot) => aliases.get(&format!("\\{slot}")).and_then(|a| a.iter().min()).cloned(),
            None if m.out.interner.own(s) => None,
            None => Some(m.out.interner.cs(s)).filter(|n| !crate::linter::shared::is_bookkeeping(n)).map(|n| shown(&n)),
        }
    };
    let below = |i: usize, j: usize| keys[i].id.starts_with(&format!("{}/", keys[j].id));
    for (i, r) in runs.iter().enumerate() {
        let Some(r) = r else {
            out.how[i] = How::None;
            out.stores[i] =
                keys[i].code.filter(|_| keys[i].ty == Ty::Value).and_then(|c| spelled(&m, c)).into_iter().collect();
            continue;
        };
        let ran = (r.touched.reads.iter())
            .filter(|(_, bits)| bits & (ReadKind::Meaning.bit() | ReadKind::Copy.bit()) != 0)
            .filter_map(|(s, _)| code.get(s).copied());
        let stored =
            r.touched.writes.iter().filter_map(|(s, _)| code.get(s).copied()).filter(|&j| keys[j].set.is_none());
        out.implies[i] = ran.chain(stored).filter(|&j| j != i && !below(i, j)).collect();
        let mine = written[i].as_ref().expect("a run has a state");
        let values = (0..n).filter(|&j| keys[j].kind == Kind::Choice && !below(i, j) && !below(j, i)).filter(|&j| {
            by_id.get(keys[j].parent.as_str()).is_some_and(|p| out.implies[i].contains(p) && keys[*p].code.is_some())
                && written[j].as_ref().is_some_and(|w| !w.is_empty() && w.iter().all(|(s, v)| mine.get(s) == Some(v)))
        });
        let values: Vec<usize> = values.collect();
        out.applies[i] = (out.implies[i].iter())
            .filter(|&&j| !matches!(keys[j].ty, Ty::Flag | Ty::Group) && keys[j].kind != Kind::Choice)
            .filter_map(|&j| {
                if let Some(&v) = values.iter().find(|&&v| keys[v].parent == keys[j].id) {
                    let value = &keys[v].id[keys[j].id.len() + 1..];
                    return Some(format!("{}={value}", keys[j].id));
                }
                let theirs = written[j].as_ref().filter(|t| t.len() == 1)?;
                let v = mine.get(theirs.keys().next()?)?;
                Some(shown(&format!("{}={v}", keys[j].id)))
            })
            .collect();
        out.implies[i].extend(values);
        out.changes[i] = (mine.iter())
            .filter(|(s, v)| owner(m.out.interner.name(**s)).is_some() || was(&m, **s) != **v)
            .filter_map(|(s, v)| Some(Change { name: spelled(&m, *s)?, from: shown(&was(&m, *s)), to: shown(v) }))
            .collect();
        out.stores[i] = out.changes[i].iter().map(|change| change.name.clone()).collect();
        out.initial[i] = !mine.is_empty() && mine.iter().all(|(s, v)| was(&m, *s) == *v);
        out.sets[i] = (mine.iter())
            .filter(|(s, _)| switch(&m.env, **s))
            .filter_map(|(s, v)| Some(format!("{}={v}", spelled(&m, *s)?)))
            .collect();
        for (s, v) in &r.held {
            let Some(file) = option_list(m.out.interner.name(*s)) else { continue };
            let had = was(&m, *s);
            let had: BTreeSet<&str> = had.split(',').map(str::trim).collect();
            let new: Vec<&str> = v.split(',').map(str::trim).filter(|o| !o.is_empty() && !had.contains(o)).collect();
            let pass = shown(&format!("{}: {}", stem(file), new.join(", ")));
            if !new.is_empty() && stem(file) != root && !out.passes[i].contains(&pass) {
                out.passes[i].push(pass);
            }
        }
        (out.loads[i], out.how[i]) = (r.loads.clone(), r.how);
        match unknown[i] {
            true => out.undecided[i] = r.errors.keys().next().cloned(),
            false => out.errors[i] = r.errors.keys().cloned().collect(),
        }
    }
    (out.usage, out.cut) = (usage, cut_by);

    let grown = |m: &Machine, s: Sym, v: &str| {
        let had = was(m, s);
        had.len().max(1) < v.len() && v.contains(&had)
    };
    let mut again: BTreeMap<Asked<String>, Rc<Run>> = BTreeMap::new();
    let mut acted = vec![Vec::<(usize, Rc<Run>)>::new(); statements.len()];
    let keep = purse.left / 2;
    // An option acts where the file processes its options.
    let processed = ["@fileswith@pti@ns", "@unprocessedoptions"].map(|name| m.out.interner.intern(name));
    let marks = |s: &Statement| s.alone.touched.writes.iter().any(|(name, _)| processed.contains(name));
    let after_options = statements.iter().rposition(|s| !s.hook && marks(s)).map_or(0, |at| at + 1);
    let mut replaced: Vec<(usize, usize, String)> = Vec::new();
    for (i, k) in keys.iter().enumerate() {
        let (Some(set), Some(delta)) = (&k.set, &left[i]) else { continue };
        if out.how[i] == How::Unknown || delta.is_empty() {
            continue;
        }
        let floor = purse.left - purse.left.saturating_sub(keep) / (n - i) as u64;
        let mut delta = delta.clone();
        let (mut state, mut due): (Option<Machine>, Vec<usize>) = (None, Vec::new());
        for (at, statement) in statements.iter().enumerate() {
            if !statement.hook && k.kind != Kind::Option && !(k.kind == Kind::Choice && of_option(keys, &by_id, k)) {
                continue;
            }
            if !statement.hook && at < after_options {
                continue;
            }
            let read = statement.reads(&statement.alone, &delta);
            if read.is_empty() {
                continue;
            }
            let key = (at, read);
            if !again.contains_key(&key) {
                if statement.alone.cut || purse.left <= floor {
                    out.unread[i] += 1;
                    continue;
                }
                let mut from = state.take().unwrap_or_else(|| {
                    let (ran, end) = run(&mut m, set, purse.probe);
                    purse.pay(&ran);
                    end
                });
                for &earlier in &due {
                    let (ran, end) = statements[earlier].run(&mut m, Some(&from), purse.probe);
                    purse.pay(&ran);
                    from = end;
                }
                due.clear();
                let (ran, end) = statement.run(&mut m, Some(&from), purse.probe);
                purse.pay(&ran);
                state = Some(end);
                again.insert(key.clone(), Rc::new(ran));
            } else {
                due.push(at);
            }
            let (ran, alone) = (again[&key].clone(), &statement.alone);
            out.unread[i] += usize::from(ran.cut);
            for l in ran.loads.iter().filter(|l| !alone.loads.contains(l)) {
                if !out.loads[i].contains(l) {
                    out.loads[i].push(l.clone());
                }
            }
            for e in ran.errors.keys().filter(|e| !alone.errors.contains_key(*e)) {
                if unknown[i] {
                    out.undecided[i].get_or_insert_with(|| e.clone());
                } else if !out.errors[i].contains(e) {
                    out.errors[i].push(e.clone());
                }
            }
            let lost_loads = alone.loads.iter().filter(|l| !ran.cut && !ran.loads.contains(l));
            replaced.extend(lost_loads.map(|l| (i, at, l.clone())));
            let lost = statement.makes.iter().filter(|s| !ran.cut && !ran.held.contains_key(*s));
            let lost = lost.filter(|s| alone.held.contains_key(*s)).map(|s| (*s, "undefined".to_string()));
            // another register number from the allocator, or a list each run appends to, says nothing of the key
            let moot = |s: Sym, v: &str| {
                let had = alone.held.get(&s);
                had.is_some_and(|had| register(had).is_some_and(|kind| register(v) == Some(kind)))
                    || had.is_some_and(|had| grown(&m, s, had) && grown(&m, s, v))
            };
            let changed = ran.held.iter().filter(|(s, v)| alone.held.get(s) != Some(v) && !moot(**s, v));
            let changed = changed.filter(|(s, v)| was(&m, **s) != **v);
            for (s, v) in changed.map(|(s, v)| (*s, v.clone())).chain(lost) {
                let s = &s;
                delta.insert(*s, v);
                let name = m.out.interner.name(*s);
                if idle.contains(s) || scratch.contains(s) || code.contains_key(s) || foreign(name) {
                    continue;
                }
                if reported(&m, *s) || of_load(&m, *s, &ran.loads) {
                    continue;
                }
                if let Some(name) = spelled(&m, *s).filter(|n| !out.governs[i].contains(n)) {
                    out.governs[i].push(name);
                }
            }
            if ran.how == How::Unknown && alone.how != How::Unknown && out.how[i] == How::Exact {
                out.how[i] = How::May;
            }
            acted[at].push((i, ran));
        }
        if out.unread[i] > 0 && out.how[i] == How::Exact {
            out.how[i] = How::May;
        }
    }

    // Sets two keys in turn. The second depends only on what it reads before writing, so it runs once per such
    // state. Cut keys are skipped. Lists that many keys add to are ignored.
    let mut growers: BTreeMap<Sym, usize> = BTreeMap::new();
    for (s, v) in left.iter().flatten().flatten() {
        *growers.entry(*s).or_default() += usize::from(grown(&m, *s, v));
    }
    let many = (n / 8).max(3);
    // `\ProcessOptions` runs options in the order they were declared, `\ProcessOptions*` and setters as given.
    let given = analysis.facts.expansions.iter().any(|e| {
        e.package.is_some_and(|p| stem(analysis.interner.name(p)) == root)
            && analysis.interner.name(e.name) == "@xprocess@ptions"
    });
    let mut place: BTreeMap<usize, usize> = BTreeMap::new();
    for (at, d) in analysis.facts.defs.iter().enumerate() {
        if let Some(&i) = code.get(&d.name).filter(|&&i| !given && keys[i].dialect == Dialect::Option) {
            place.entry(i).or_insert(if keys[i].id.ends_with("/*") { usize::MAX } else { at });
        }
    }
    let follows = |a: usize, b: usize| match (place.get(&a), place.get(&b)) {
        (Some(x), Some(y)) => x < y,
        _ => true,
    };
    let cut = |i: usize| out.how[i] == How::Unknown;
    let mut both: BTreeMap<Asked<&str>, Option<Pair>> = BTreeMap::new();
    let mut after: BTreeMap<(usize, usize), Vec<(Sym, &str)>> = BTreeMap::new();
    let mut due: Vec<(u64, usize, usize)> = Vec::new();
    for (b, r) in runs.iter().enumerate().filter(|(b, _)| !cut(*b)) {
        let Some(r) = r else { continue };
        for (a, state) in left.iter().enumerate().filter(|(a, _)| *a != b && !cut(*a) && follows(*a, b)) {
            let Some(state) = state.as_ref().filter(|_| !below(a, b) && !below(b, a)) else { continue };
            let read = (r.touched.reads.iter())
                .filter(|(s, _)| growers.get(s).is_none_or(|&g| g <= many))
                .filter_map(|(s, _)| Some((*s, state.get(s)?.as_str())));
            let read: Vec<(Sym, &str)> = read.collect();
            if read.is_empty() {
                continue;
            }
            if let std::collections::btree_map::Entry::Vacant(new) = both.entry((b, read.clone())) {
                due.push((r.steps + runs[a].as_ref().map_or(0, |r| r.steps), a, b));
                new.insert(None);
            }
            after.insert((a, b), read);
        }
    }
    let both_set =
        |a: usize, b: usize| [&keys[a].set, &keys[b].set].into_iter().flatten().map(String::as_str).collect::<String>();
    due.sort_unstable();
    let keep = if acted.iter().any(|a| a.len() > 1) { purse.left / 4 } else { 0 };
    let texts: Vec<String> = due.iter().map(|&(_, a, b)| both_set(a, b)).collect();
    let asked: BTreeSet<String> =
        written.iter().flatten().flat_map(|w| w.keys()).map(|&s| m.out.interner.name(s).to_string()).collect();
    let probe = purse.probe;
    let expected: u64 = due.iter().map(|d| d.0).sum::<u64>().min(purse.left.saturating_sub(keep));
    let helpers = another.as_ref().map_or(0, |another| {
        let per_step = began.0.elapsed().as_secs_f64() / (began.1 - purse.left).max(1) as f64;
        let worth = (expected as f64 * per_step / another.took.as_secs_f64().max(per_step)) as usize;
        let limits = &analysis.settings.limits;
        match limits.threads {
            0 => limits.workers(HELPERS + 1).saturating_sub(1).min(worth),
            _ => limits.workers(usize::MAX) - 1,
        }
    });
    let join = |help: &mut Asker<Pair>| {
        let Some(another) = &another else { return };
        let analysis = (another.run)();
        let cfg = trial_config(&analysis, package);
        let keys = offered_keys(&analysis, package, tried);
        let Some(mut m) = sandboxed(&cfg, &analysis, &keys) else { return };
        set_load_code(&mut m, only_while_loading.iter().map(|&i| &keys[i]));
        help(&mut |job| pair(&mut m, &texts[job], &asked, probe));
    };
    let own = |job: usize| pair(&mut m, &texts[job], &asked, probe);
    let told = side_by_side(due.len(), &mut purse, keep, helpers, |p: &Pair| p.steps, own, join);
    for (&(_, a, b), pair) in due.iter().zip(told) {
        let Some(pair) = pair else { break };
        both.insert((b, after[&(a, b)].clone()), Some(pair).filter(|r| !r.cut));
    }
    let ran = |a: usize, b: usize| after.get(&(a, b)).map(|read| &both[&(b, read.clone())]);
    for &(a, b) in after.keys().filter(|(a, b)| !unknown[*a] && !unknown[*b]) {
        let Some(Some(r)) = ran(a, b) else {
            out.untried[a].insert(b);
            out.untried[b].insert(a);
            continue;
        };
        let new = r.errors.iter().filter(|(e, _)| !out.errors[a].contains(e) && !out.errors[b].contains(e));
        let (mut any, mut sure) = (false, false);
        new.for_each(|(_, certain)| (any, sure) = (true, sure || *certain));
        if any {
            let list = if sure { &mut out.excludes } else { &mut out.may_exclude };
            list[a].insert(b);
            list[b].insert(a);
        }
    }
    let mut met: BTreeMap<Asked<String>, Option<Rc<Run>>> = BTreeMap::new();
    for (at, acts) in acted.iter().enumerate() {
        for (x, (a, ran_a)) in acts.iter().enumerate() {
            for (b, ran_b) in &acts[x + 1..] {
                let (a, b) = (*a, *b);
                let (Some(da), Some(db)) = (&left[a], &left[b]) else { continue };
                if unknown[a] || unknown[b] || below(a, b) || below(b, a) {
                    continue;
                }
                if keys[a].kind == Kind::Choice && keys[a].parent == keys[b].parent {
                    continue;
                }
                let statement = &statements[at];
                if statement.reads(ran_a, db).is_empty() && statement.reads(ran_b, da).is_empty() {
                    continue;
                }
                let mut state = da.clone();
                state.extend(db.iter().map(|(s, v)| (*s, v.clone())));
                let mut read = statement.reads(ran_a, &state);
                read.extend(statement.reads(ran_b, &state));
                read.sort();
                read.dedup();
                let key = (at, read);
                if !met.contains_key(&key) {
                    let (Some(ta), Some(tb)) = (&keys[a].set, &keys[b].set) else { continue };
                    let ran = (purse.left > 0).then(|| {
                        let (both, from) = run(&mut m, &format!("{ta}{tb}"), purse.probe);
                        purse.pay(&both);
                        let ran = statement.run(&mut m, Some(&from), purse.probe).0;
                        purse.pay(&ran);
                        Some(Rc::new(ran)).filter(|r| !both.cut && !r.cut)
                    });
                    met.insert(key.clone(), ran.flatten());
                }
                let Some(ran) = &met[&key] else {
                    out.untried[a].insert(b);
                    out.untried[b].insert(a);
                    continue;
                };
                let known = |e: &String| [ran_a, ran_b].iter().any(|r| r.errors.contains_key(e));
                let known = |e: &String| known(e) || statement.alone.errors.contains_key(e);
                let mut new = ran.errors.iter().filter(|(e, _)| !known(e)).peekable();
                if new.peek().is_some() {
                    let list = if new.any(|(_, sure)| *sure) { &mut out.excludes } else { &mut out.may_exclude };
                    list[a].insert(b);
                    list[b].insert(a);
                }
            }
        }
    }
    for (may, sure) in out.may_exclude.iter_mut().zip(&out.excludes) {
        may.retain(|j| !sure.contains(j));
    }
    let wins = |a: usize, b: usize, s: Sym, v: &str| match ran(a, b) {
        Some(Some(r)) => {
            let name = m.out.interner.name(s);
            r.held.iter().any(|(held, h)| held == name && h == v)
        }
        _ => !follows(a, b) || written[b].as_ref().is_some_and(|w| w.contains_key(&s)),
    };
    let transforms = |i: usize, s: Sym| {
        let read = |r: &Run| r.touched.reads.iter().any(|&(name, bits)| name == s && bits & ReadKind::Value.bit() != 0);
        runs[i].as_ref().is_some_and(read)
    };
    let rivals = |a: usize, b: usize, s: Sym| {
        let of = |i: usize| written[i].as_ref().and_then(|w| w.get(&s)).filter(|v| v.as_str() != "?");
        let (Some(x), Some(y)) = (of(a), of(b)) else { return false };
        !unknown[a]
            && !unknown[b]
            && x != y
            && !transforms(a, s)
            && !transforms(b, s)
            && wins(a, b, s, y)
            && wins(b, a, s, x)
    };
    let mut writers: BTreeMap<Sym, BTreeSet<usize>> = BTreeMap::new();
    for (i, state) in written.iter().enumerate() {
        for (s, _) in state.iter().flatten() {
            writers.entry(*s).or_default().insert(i);
        }
    }
    let mut groups: BTreeMap<BTreeSet<usize>, Vec<String>> = BTreeMap::new();
    for (&s, keyed) in &writers {
        let siblings = |a: usize, b: usize| {
            below(a, b) || below(b, a) || (keys[a].kind == Kind::Choice && keys[a].parent == keys[b].parent)
        };
        let mut members: BTreeSet<usize> = BTreeSet::new();
        for &a in keyed {
            for &b in keyed.range(a + 1..) {
                if !siblings(a, b) && rivals(a, b, s) {
                    out.overrides[a].insert(b);
                    out.overrides[b].insert(a);
                    members.extend([a, b].into_iter().filter(|&i| keys[i].kind != Kind::Choice));
                }
            }
        }
        let values = |i: usize| written[i].as_ref().and_then(|w| w.get(&s));
        let fits = |a: usize, b: usize| a == b || values(a) == values(b) || rivals(a, b, s);
        let members: BTreeSet<usize> =
            members.iter().copied().filter(|&a| members.iter().all(|&b| fits(a, b))).collect();
        if let Some(name) = spelled(&m, s).filter(|_| members.len() >= 2) {
            groups.entry(members).or_default().push(name);
        }
    }
    for i in 0..n {
        out.beats[i] = out.overrides[i].iter().copied().filter(|&j| place.contains_key(&i) && follows(j, i)).collect();
        out.declared_order[i] = place.contains_key(&i);
    }
    for (g, (members, names)) in groups.into_iter().enumerate() {
        members.iter().for_each(|&i| out.group_of[i].push(g));
        out.groups.push((names, members));
    }
    for (i, at, file) in replaced {
        for j in out.group_of[i].iter().flat_map(|&g| out.groups[g].1.iter().copied()).collect::<BTreeSet<_>>() {
            if acted[at].iter().all(|(acting, _)| *acting != j) && !out.loads[j].contains(&file) {
                out.loads[j].push(file.clone());
            }
        }
    }
    *steps = purse.left;
    out
}

fn of_option(keys: &[Key], by_id: &BTreeMap<&str, usize>, k: &Key) -> bool {
    by_id.get(k.parent.as_str()).is_some_and(|&p| keys[p].kind == Kind::Option)
}

struct Statement {
    body: Vec<Token>,
    hook: bool,
    makes: Vec<Sym>,
    alone: Run,
}

impl Statement {
    fn run<'c>(&self, m: &mut Machine<'c>, from: Option<&Machine<'c>>, steps: u64) -> (Run, Machine<'c>) {
        again(m, from, &self.body, &self.makes, steps)
    }

    fn reads(&self, ran: &Run, delta: &Footprint) -> Vec<(Sym, String)> {
        let read = ran.touched.reads.iter().filter(|(s, _)| !self.makes.contains(s));
        read.filter_map(|(s, _)| Some((*s, delta.get(s)?.clone()))).collect()
    }
}

fn again<'c>(
    m: &mut Machine<'c>,
    from: Option<&Machine<'c>>,
    body: &[Token],
    makes: &[Sym],
    steps: u64,
) -> (Run, Machine<'c>) {
    let mut from = from.unwrap_or(&*m).beside();
    for s in makes {
        from.env.set(*s, crate::engine::env::Binding::builtin(Meaning::Undefined), true);
    }
    run_tokens(m, Some(&from), body.to_vec(), false, steps)
}

fn gives_name(m: &Machine, command: Sym) -> bool {
    use crate::engine::builtins::Primitive;
    use crate::engine::tex::Tok;
    let names = |s: Sym| matches!(m.env.meaning(s).prim(), Some(Primitive::Let { .. } | Primitive::Def { .. }));
    let meaning = m.env.meaning(command);
    let body = meaning.as_macro().map(|mac| &mac.replacement_text[..]);
    names(command)
        || body.is_some_and(|body| {
            body.windows(2).any(|pair| pair[0].cs().is_some_and(names) && matches!(pair[1].tok, Tok::Param(_)))
        })
}

/// The statements of `package`'s file, each a command starting a line outside all groups and conditionals. Each runs
/// with the package current, within `purse` beyond `keep`.
fn statements(m: &mut Machine, purse: &mut Purse, keep: u64, analysis: &Analysis, package: &str) -> Vec<Statement> {
    use crate::engine::builtins::Primitive;
    use crate::engine::tex::{Catcode, Tok};
    let load = analysis.facts.loads.iter().find(|l| stem(&l.name) == package && l.path.is_some());
    let Some(load) = load else { return Vec::new() };
    let path = load.path.as_deref().unwrap_or_default();
    let Ok(text) = crate::project::overlay::read_to_string(std::path::Path::new(path)) else { return Vec::new() };
    let (cats, mut expl) = ((*m.catcodes).clone(), None::<crate::engine::tex::CatcodeTable>);
    let mut bodies: Vec<(u32, Vec<Token>)> = Vec::new();
    let (mut start, mut open): (u32, Vec<Token>) = (1, Vec::new());
    let (mut depth, mut ended) = (0i32, false);
    for (line, at) in text.lines().zip(1..) {
        *m.catcodes = expl.clone().unwrap_or_else(|| cats.clone());
        let tokens = m.tokenize(&format!("{line}{}\n", if expl.is_some() { "%" } else { "" }));
        if depth <= 0 && matches!(tokens.first().map(|t| t.tok), Some(Tok::Cs(_))) && !open.is_empty() {
            bodies.push((start, std::mem::take(&mut open)));
            (start, depth) = (at, 0);
        }
        let mut before = None;
        for t in tokens {
            let sym = if let Tok::Cs(s) = t.tok { Some(s) } else { None };
            let prim = |s: Option<Sym>| s.and_then(|s| m.env.meaning(s).prim());
            let named = before.is_some_and(|b| gives_name(m, b));
            match (t.tok, prim(sym)) {
                (Tok::Chr(_, Catcode::Begin), _) => depth += 1,
                (Tok::Chr(_, Catcode::End), _) => depth -= 1,
                (_, Some(Primitive::If(_) | Primitive::BeginGroup)) if !named => depth += 1,
                (_, Some(Primitive::Fi | Primitive::EndGroup)) if !named => depth -= 1,
                _ => {}
            }
            match sym.map(|s| m.out.interner.name(s)) {
                Some(name) if name == "ExplSyntaxOn" || name.starts_with("ProvidesExpl") => {
                    let mut on = cats.clone();
                    [(':', Catcode::Letter), ('_', Catcode::Letter), ('~', Catcode::Space), (' ', Catcode::Ignored)]
                        .into_iter()
                        .for_each(|(c, cat)| on.set(c, cat));
                    expl = Some(on);
                }
                Some("ExplSyntaxOff") => expl = None,
                Some("endinput") if depth <= 0 => ended = true,
                _ => {}
            }
            if ended {
                break;
            }
            open.push(t);
            before = sym;
        }
        if ended {
            break;
        }
    }
    bodies.push((start, open));
    *m.catcodes = cats;
    let mut met = BTreeSet::new();
    let mut makes: BTreeMap<u32, Vec<Sym>> = BTreeMap::new();
    for d in analysis.facts.defs.iter().filter(|d| met.insert(d.name)).filter(|d| Some(d.span.file) == load.file) {
        let at = bodies.partition_point(|(start, _)| *start <= d.span.line).saturating_sub(1);
        makes.entry(bodies[at].0).or_default().push(d.name);
    }
    let file = load.kind.file(package).unwrap_or_else(|| package_file(package));
    let (name, ext) = file.rsplit_once('.').expect("a file has an extension");
    let before = m.tokenize(&format!("\\def\\@currname{{{name}}}\\def\\@currext{{{ext}}}"));
    let after = m.tokenize(&format!("\\ifcsname {file}-h@@k\\endcsname\\csname {file}-h@@k\\endcsname\\fi"));
    let hook = m.tokenize("\\ifcsname UseHook\\endcsname\\UseHook{begindocument}\\else\\@begindocumenthook\\fi");
    let whole = |(start, body): (u32, Vec<Token>)| {
        let body = before.iter().copied().chain(body).chain(after.iter().copied()).collect();
        (body, false, makes.get(&start).cloned().unwrap_or_default())
    };
    let bodies: Vec<(Vec<Token>, bool, Vec<Sym>)> = bodies
        .into_iter()
        .filter(|b| b.1.iter().any(|t| matches!(t.tok, Tok::Cs(_))))
        .map(whole)
        .chain([(hook, true, Vec::new())])
        .collect();
    let mut waiting = bodies.len();
    let run = |(body, hook, makes): (Vec<Token>, bool, Vec<Sym>)| {
        let alone = again(m, None, &body, &makes, purse.share(keep, waiting)).0;
        purse.pay(&alone);
        waiting -= 1;
        Statement { alone, body, hook, makes }
    };
    bodies.into_iter().map(run).collect()
}

fn register(value: &str) -> Option<&str> {
    let name = value.strip_prefix('\\')?;
    let kind = name.trim_end_matches(|c: char| c.is_ascii_digit());
    (kind.len() < name.len() && ["count", "dimen", "skip", "muskip", "toks"].contains(&kind)).then_some(kind)
}

fn option_list(name: &str) -> Option<&str> {
    let file = name.strip_prefix("@raw@").unwrap_or(name).strip_prefix("opt@")?;
    file.is_load_file().then_some(file)
}

fn switch(env: &crate::engine::env::Env, sym: Sym) -> bool {
    use crate::engine::builtins::{Cond, Primitive};
    matches!(env.meaning(sym), Meaning::Primitive(Primitive::If(Cond::True | Cond::False)))
}

impl Effects {
    fn sized(n: usize) -> Effects {
        Effects {
            implies: vec![BTreeSet::new(); n],
            applies: vec![Vec::new(); n],
            overrides: vec![BTreeSet::new(); n],
            excludes: vec![BTreeSet::new(); n],
            may_exclude: vec![BTreeSet::new(); n],
            sets: vec![Vec::new(); n],
            changes: vec![Vec::new(); n],
            declared_order: vec![false; n],
            initial: vec![false; n],
            beats: vec![BTreeSet::new(); n],
            loads: vec![Vec::new(); n],
            passes: vec![Vec::new(); n],
            errors: vec![Vec::new(); n],
            stores: vec![Vec::new(); n],
            how: vec![How::None; n],
            usage: vec![None; n],
            groups: Vec::new(),
            group_of: vec![Vec::new(); n],
            governs: vec![Vec::new(); n],
            untried: vec![BTreeSet::new(); n],
            unread: vec![0; n],
            cut: vec![None; n],
            undecided: vec![None; n],
        }
    }
}

/// The text runs as a macro body, where [`VALUE`] stands for the machine's unknown text.
fn run<'c>(m: &mut Machine<'c>, text: &str, steps: u64) -> (Run, Machine<'c>) {
    let body = body(m, text);
    run_tokens(m, None, body, text.contains(VALUE), steps)
}

fn body(m: &mut Machine, text: &str) -> Vec<Token> {
    use crate::engine::tex::{TextClass, Tok};
    let value = m.out.interner.intern(VALUE);
    let word = TextClass(TextClass::LETTER.0 | TextClass::DIGIT.0);
    (m.tokenize(text).into_iter())
        .map(|t| match t.tok == Tok::Cs(value) {
            true => m.unknown_text(crate::analysis::machine::Unk::Class(word, true, None, &[]), t.span),
            false => t,
        })
        .collect()
}

/// Runs `body` for at most `steps` on a copy of the machine at `from` or the document start. `guessed` if `body`
/// holds unknown text. `m` only learns the names met.
fn run_tokens<'c>(
    m: &mut Machine<'c>,
    from: Option<&Machine<'c>>,
    body: Vec<Token>,
    guessed: bool,
    steps: u64,
) -> (Run, Machine<'c>) {
    let names = m.out.interner.clone();
    let mut on = from.unwrap_or(&*m).beside();
    on.out.interner = names;
    on.out.facts.raised.clear();
    let call = on.out.interner.intern("satexfm@run");
    let mac = MacroDef {
        parameter_text: Default::default(),
        arg_spec: None,
        replacement_text: body.into(),
        long: true,
        outer: false,
        protected: false,
    };
    on.env.set(call, crate::engine::env::Binding::builtin(Meaning::Macro(Rc::new(mac))), true);
    let (loads, gaps, approximations) =
        (on.out.facts.loads.len(), on.out.facts.diagnostics.len(), on.scratch.approximations);
    on.env.watch_reset();
    on.env.watch_begin();
    // A share of nothing runs nothing: a short run ends before the budget is looked at, and would count as whole.
    // `\RequirePackage{x}` looks ahead for its date: with no token to compare it would never load
    if steps > 0 {
        on.run_line_budget("\\satexfm@run\\relax", steps);
    }
    let mut touched = on.env.watch_end();
    touched.kept.retain(|(s, _)| *s != call);
    m.out.interner = on.out.interner.clone();
    let mut done = done(&on, touched, (loads, gaps, approximations), guessed);
    if steps == 0 {
        (done.cut, done.how, done.steps) = (true, How::Unknown, 0);
    }
    (done, on)
}

fn done(m: &Machine, touched: Touched, (loads, gaps, approximations): (usize, usize, u64), guessed: bool) -> Run {
    let gap =
        m.out.facts.diagnostics[gaps..].iter().any(|d| d.severity == crate::analysis::facts::Severity::Unsupported);
    let typed = |s: &Sym| {
        let name = m.out.interner.name(*s).strip_prefix(crate::analysis::machine::UNKNOWN_NAME);
        name.is_some_and(|n| n.starts_with(crate::analysis::machine::TYPED_TEXT))
    };
    let how = match (
        m.out.exhausted || m.halted || gap || touched.writes.iter().any(|(s, _)| typed(s)),
        m.scratch.approximations != approximations || guessed,
    ) {
        (true, _) => How::Unknown,
        (_, true) => How::May,
        _ => How::Exact,
    };
    let held = touched
        .kept
        .iter()
        .filter(|(s, _)| !m.out.interner.name(*s).starts_with("\u{2}unknown"))
        .map(|(s, _)| (*s, fingerprint(&m.out, &m.env, *s)))
        .collect();
    let mut errors: BTreeMap<String, bool> = BTreeMap::new();
    for e in m.out.facts.raised.iter() {
        *errors.entry(shown(e.text.split("\n\n").next().unwrap_or_default())).or_default() |= e.certain;
    }
    let loads = m.out.facts.loads[loads..].iter().map(|l| l.name.clone()).collect();
    Run { touched, held, errors, loads, how, cut: m.out.exhausted, steps: m.out.steps }
}

pub(crate) fn shown(text: &str) -> String {
    crate::linter::shared::readable(text)
}

pub(crate) fn fingerprint(run: &Analysis, env: &crate::engine::env::Env, sym: Sym) -> String {
    use crate::engine::builtins::{Cond, Primitive};
    use crate::engine::value::Value;
    let value = |else_: &dyn Fn() -> String| match env.value(sym) {
        Value::Unknown => else_(),
        Value::Toks(tokens) => detokenize(&tokens, &run.interner),
        value => value.render(),
    };
    match env.meaning(sym) {
        Meaning::Unknown => value(&|| "?".into()),
        Meaning::Undefined => match run.interner.register_kind(sym) {
            Some(kind) => unwritten(run, env, kind),
            None => "undefined".into(),
        },
        Meaning::Primitive(Primitive::If(Cond::True)) => "true".into(),
        Meaning::Primitive(Primitive::If(Cond::False)) => "false".into(),
        Meaning::Macro(mac) => detokenize(&mac.replacement_text, &run.interner),
        Meaning::Char(c, _) => c.to_string(),
        Meaning::Register(kind, n) if !kind.is_constant() => format!("\\{}{n}", kind.as_str()),
        Meaning::Register(_, n) => value(&|| n.to_string()),
        Meaning::Primitive(p) => value(&|| primitive(run, env, sym, p)),
    }
}

pub(crate) fn primitive(
    run: &Analysis,
    env: &crate::engine::env::Env,
    sym: Sym,
    p: crate::engine::builtins::Primitive,
) -> String {
    let name = crate::engine::exec::primitive_name(run.plugins.engine, p);
    format!("\\{}", name.as_deref().unwrap_or_else(|| run.interner.name(env.identity(sym))))
}

/// What a register of `kind` holds that no assignment names: unknown where one of an unknown number may have met it.
pub(crate) fn unwritten(run: &Analysis, env: &crate::engine::env::Env, kind: RegKind) -> String {
    let any = run.interner.register_named(kind, crate::engine::env::ANY_REGISTER);
    match any.is_some_and(|any| env.slot(any).is_some()) {
        true => "?".into(),
        false => crate::engine::value::Value::unassigned(kind).render(),
    }
}

#[cfg(test)]
mod statement_splitting {
    use super::*;

    #[test]
    fn a_switch_declared_in_an_argument_opens_no_conditional() {
        let dir = crate::util::TestDir::new("statements");
        let package = "\\RequirePackage{etoolbox}\n\
                       \\ifcsundef{ifclassica}{\\newif\\ifclassica \\classicafalse}{}\n\
                       \\DeclareOption{a}{\\classicatrue}\n\
                       \\DeclareOption{b}{\\classicafalse}\n\
                       \\ProcessOptions\\relax\n\
                       \\ifclassica \\def\\first{A}\\fi\n\
                       \\def\\second{B}\n";
        std::fs::write(dir.join("classica.sty"), package).unwrap();
        let source = "\\documentclass{article}\n\\usepackage{classica}\n\\begin{document}\n\\end{document}\n";
        let main = dir.join("main.tex");
        std::fs::write(&main, source).unwrap();
        let cfg = Config::discover(&dir);
        let analysis = Machine::analyze(source, Some(&main), &cfg);
        if analysis.facts.loads.iter().all(|l| l.path.is_none()) {
            return;
        }
        let sandbox = crate::analysis::probe::sandbox_config(&analysis.settings);
        let mut machine = sandboxed(&sandbox, &analysis, &[]).expect("a sandbox");
        let mut purse = Purse { left: u64::MAX / 2, probe: analysis.settings.limits.probe_steps };
        let found = statements(&mut machine, &mut purse, 0, &analysis, "classica");
        assert!(found.len() >= 7, "{}", found.len());
    }
}
