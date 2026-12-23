//! A package's interface: one record of the options and keys it declares, which the `options`,
//! `pgfkeys`, `controls` and `feature-model` queries read, and the effects of setting each.
//!
//! A key is recognized by where the run stored it, as the reader that later looks it up forms the
//! name: `\ds@⟨option⟩` for `\ProcessOptions` (clsguide § 4.5), `⟨store⟩⟨family⟩@⟨key⟩` for
//! keyval's `\setkeys` and the setters built on it (kvoptions, xkeyval, beamer's
//! `\DeclareOptionBeamer`, KOMA's `\DefineFamilyKey`), `\pgfk@⟨path⟩/.@cmd` for `\pgfkeys`, and
//! `key code > ⟨path⟩` for `\keys_set:nn`. No wrapper is known by name.
//!
//! [`effects`] sets each key alone in a sandbox started where the run stood at `\begin{document}`,
//! from a macro body so its value can be unknown text, and its footprint
//! ([`crate::engine::env::Env::watch_begin`]) says what it did: the keys whose code it ran or
//! whose value it stored, the state it wrote, the errors it raised and the packages it asked for.
//! Two keys whose writes meet are set together to find the errors only both raise. A run that
//! guessed says its effects only may happen, and one cut short or not followed says they are
//! unknown: nothing it may do is dropped.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use serde_json::Value as Json;

use crate::analysis::facts::Definition;
use crate::analysis::machine::{Analysis, Machine};
use crate::engine::env::{ReadKind, Touched};
use crate::engine::tex::{MacroDef, Meaning, Span, Sym, detokenize};
use crate::queries::query::{Record, all_keys, option_families, option_handler};

/// The pairs of keys of one package set together to find the errors only both raise.
const PAIRS: usize = 400;

/// A key that does nothing, set during loading in each dialect whose setter is defined: what the
/// setters and the loading prefix themselves write is scratch.
const IDLE: &str = concat!(
    "\\def\\@currname{satexfm}\\def\\@currext{sty}\\def\\CurrentOption{k}",
    "\\ifcsname define@key\\endcsname\\define@key{satexfm}{k}{}\\setkeys{satexfm}{k=v}\\fi",
    "\\ifcsname pgfkeys\\endcsname\\pgfkeys{/satexfm/k/.code={},/satexfm/.cd,k=v}\\fi",
    "\\ifcsname keys_set:nn\\endcsname\\csname keys_define:nn\\endcsname{satexfm}{k.code:n={}}",
    "\\csname keys_set:nn\\endcsname{satexfm}{k=v}\\fi",
);

/// The name a key's text gives its value where it has none of its own: unknown text in the run.
const VALUE: &str = "satexfm@value";

/// How the run stored a key, and so which reader looks it up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dialect {
    /// `\ds@⟨option⟩`, `\default@ds` for `\DeclareOption*`.
    Option,
    /// `⟨store⟩⟨family⟩@⟨key⟩`.
    Keyval,
    /// `\pgfk@⟨path⟩/.@cmd`, or `\pgfk@⟨path⟩` for a value.
    Pgf,
    /// `key code > ⟨path⟩`.
    L3,
    /// A path or family no key names: a node of the tree.
    Group,
}

/// One key or option of a package, or a group of them.
pub struct Key {
    /// Its path: `geometry/a4paper`, `/tikz/draw`, `siunitx/round-mode`, `fmopts/*`.
    pub id: String,
    pub parent: String,
    pub dialect: Dialect,
    /// `option` (a load option), `key`, `choice` (one value of the key above it) or `group`.
    pub kind: &'static str,
    /// `flag`, `bool`, `choice`, `value`, `style` or `group`.
    pub ty: &'static str,
    pub choices: Vec<String>,
    pub default: Option<String>,
    /// `required` or `forbidden` where the key says so.
    pub argument: Option<String>,
    /// Its name has a part with `@` or another internal spelling ([`crate::project::config::Conventions::is_internal`]).
    pub internal: bool,
    pub span: Span,
    /// Where its code is stored, which setting it reads, or for a key that only holds a value, that
    /// value, which setting it writes.
    pub code: Option<Sym>,
    /// The code recorded for `code`: `\ProcessOptions` resets `\default@ds`.
    recorded: Option<Rc<MacroDef>>,
    /// The text that sets it, its value its default, its choice, or [`VALUE`].
    pub set: Option<String>,
    /// Its definition was made on some paths of the run only.
    pub may: bool,
    /// Where the run set it: each place its code ran.
    pub applied: Vec<Span>,
    /// The package's own `\ExecuteOptions` ran it before the document's options (clsguide § 4.4).
    pub initial: bool,
    /// The first code its package gave it, where the package replaced it later (l3keys' `.usage = load`).
    first: Option<Rc<MacroDef>>,
}

fn node(id: String, parent: String) -> Key {
    Key {
        id,
        parent,
        dialect: Dialect::Group,
        kind: "group",
        ty: "group",
        choices: Vec::new(),
        default: None,
        argument: None,
        internal: false,
        span: Span::default(),
        code: None,
        recorded: None,
        set: None,
        may: false,
        applied: Vec::new(),
        initial: false,
        first: None,
    }
}

fn stem(name: &str) -> &str {
    name.trim_end_matches(".sty").trim_end_matches(".cls")
}

/// Whether `def` was made while `package` loaded.
fn owned(analysis: &Analysis, def: &Definition, package: &str) -> bool {
    def.package.is_some_and(|p| stem(analysis.interner.name(p)) == stem(package))
}

/// Whether `def` was made while `file` (`fmpgf.sty`) loaded or in its end hook (`\AtEndOfPackage`, which the
/// kernel runs as `\⟨file⟩-h@@k` once the file is read and the package is no longer current).
pub(crate) fn ends(analysis: &Analysis, def: &Definition, file: &str) -> bool {
    owned(analysis, def, file) || def.via.is_some_and(|v| analysis.interner.name(v) == format!("{file}-h@@k"))
}

/// The keys and options `package` declares, groups included, parents first.
pub fn interface(analysis: &Analysis, package: &str) -> Vec<Key> {
    let root = stem(package).to_string();
    let mut out: BTreeMap<String, Key> = BTreeMap::new();
    let sym = |name: &str| analysis.interner.lookup(name);
    let internal =
        |path: &str| path.split('/').any(|p| p.starts_with('.') || analysis.settings.conventions.is_internal(p));
    // While it loads, a package's `\@currname` is its name: a key of a family named so is a load option.
    let ext = (analysis.facts.loads.iter().find(|l| stem(&l.name) == root).map(|l| l.kind.as_str()))
        .map_or("sty", |kind| if kind.contains("class") { "cls" } else { "sty" });
    let loading = format!("\\def\\@currname{{{root}}}\\def\\@currext{{{ext}}}");
    // `\ds@⟨option⟩`, and `\default@ds` for the options it does not name.
    for def in analysis.facts.defs.iter().filter(|d| owned(analysis, d, package)) {
        let name = analysis.interner.name(def.name);
        let option = match (def.tag, name) {
            ("option", _) => def.subject.map(|s| analysis.interner.name(s).to_string()),
            (_, "default@ds") => Some("*".to_string()),
            _ => None,
        };
        let Some(option) = option.filter(|_| def.mac.is_some()) else { continue };
        let given = if option == "*" { format!("\\{VALUE}") } else { option.clone() };
        let key = Key {
            dialect: Dialect::Option,
            kind: "option",
            ty: "flag",
            internal: internal(&option),
            span: def.span,
            code: Some(def.name),
            recorded: def.mac.clone(),
            set: Some(format!("{loading}\\def\\CurrentOption{{{given}}}\\csname {name}\\endcsname")),
            ..node(format!("{root}/{option}"), root.clone())
        };
        // the code `\DeclareOption` gave: the kernel's `\@use@ption` empties a given option's afterwards
        out.entry(key.id.clone()).or_insert(key);
    }
    // Every key row ([`all_keys`]), the one record the key queries share.
    let rows = all_keys(analysis, None);
    let text = |r: &Record, f: &str| r.get(f).and_then(Json::as_str).map(str::to_string);
    let list = |r: &Record, f: &str| -> Vec<String> {
        r.get(f).and_then(Json::as_array).into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect()
    };
    let flag = |r: &Record, f: &str| r.get(f).and_then(Json::as_bool).unwrap_or(false);
    let mine = |r: &&Record| text(r, "package").is_some_and(|p| stem(&p) == root);
    // keyval: `\⟨store⟩⟨family⟩@⟨key⟩`. A family is the package's options when its load declared or
    // ran them ([`option_families`]), when it is named for the package (KOMA's `KOMA.scrartcl.cls`), or
    // when the package's option handler sets it.
    let (handled, _) = option_handler(analysis, package);
    let declared = option_families(analysis, package);
    for r in rows.iter().filter(mine).filter(|r| text(r, "dialect").as_deref() == Some("keyval")) {
        let (Some(path), Some(store)) = (text(r, "key"), text(r, "store")) else { continue };
        let Some((family, name)) = path.rsplit_once('/') else { continue };
        let Some(code) = sym(&format!("{store}{name}")) else { continue };
        let options = family == root
            || [".sty", ".cls"]
                .iter()
                .any(|e| family == format!("{root}{e}") || family.ends_with(&format!(".{root}{e}")))
            || handled.iter().any(|h| h == family)
            || declared.contains(family);
        let parent = if options { root.clone() } else { format!("{root}/{family}") };
        let body = text(r, "value").unwrap_or_default();
        let choices = list(r, "choices");
        // a marker such as kvoptions' `@VOID@` is no value; `unknown` is a stored default of another shape
        let stored = text(r, "default");
        let marker = stored.as_ref().is_some_and(|d| d.contains('@'));
        let unknown = stored.as_deref() == Some("unknown");
        let default = stored.clone().filter(|_| !marker && !unknown);
        let forbidden = text(r, "argument").as_deref() == Some("forbidden");
        let ty = match (&default, choices.is_empty()) {
            _ if forbidden => "flag",
            (_, false) if choices.iter().eq(["false", "true"].iter()) => "bool",
            (_, false) => "choice",
            (Some(d), _) if d == "true" => "bool",
            // an empty default its code never reads (beamer's options) makes a flag, so does a marker
            (Some(d), _) if d.is_empty() && !body.contains('#') => "flag",
            (Some(_), _) => "value",
            (None, _) if marker => "flag",
            (None, _) if unknown || body.contains('#') => "value",
            (None, _) => "flag",
        };
        // a choice is set to its first value: unknown text is none of them
        let given = default.clone().or_else(|| choices.first().cloned()).unwrap_or_else(|| format!("\\{VALUE}"));
        let during = if options { loading.as_str() } else { "" };
        let def = analysis.facts.defs.iter().find(|d| d.name == code);
        let key = Key {
            dialect: Dialect::Keyval,
            kind: if options { "option" } else { "key" },
            ty,
            choices,
            default: if unknown { stored.clone() } else { default },
            internal: flag(r, "internal"),
            span: def.map_or(Span::default(), |d| d.span),
            code: Some(code),
            // a flag is set as its stored default sets it: `\KV@⟨family⟩@⟨key⟩@default`
            set: Some(match ty == "flag" && sym(&format!("{store}{name}@default")).is_some() {
                true => format!("{during}\\csname {store}{name}@default\\endcsname"),
                false => format!("{during}\\csname {store}{name}\\endcsname{{{given}}}"),
            }),
            ..node(format!("{parent}/{name}"), parent.clone())
        };
        // `\ds@x` beside a key x is one option: the one the load ran stands for it
        let ran = |s: Option<Sym>| analysis.facts.expansions.iter().any(|e| Some(e.name) == s);
        if out.get(&key.id).is_some_and(|o| o.dialect == Dialect::Option && ran(o.code) && !ran(key.code)) {
            continue;
        }
        out.insert(key.id.clone(), key);
    }
    // pgfkeys and l3keys: the path is the key. A choice's values are the keys below it.
    // a `\DeclareOption*` alone is a processor's catch-all (pgfopts'), no option of the package's own
    let declares = out.values().any(|k| k.dialect == Dialect::Option && !k.id.ends_with("/*"));
    let own_list = sym(&format!("opt@{root}.{ext}"));
    // It read its own option list, or marked its options processed as `\ProcessOptions` does
    // (`\let\@unprocessedoptions\relax`, which pgfopts' processor does too).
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
    let mine: Vec<&Record> =
        stored.iter().copied().filter(|r| text(r, "package").is_some_and(|p| stem(&p) == root)).collect();
    // a choice whose values are keys below it (`.is choice`, `.choices:nn`), not a switch (`.is if`)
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
        let (key, value) = match choice {
            true => (up.to_string(), last.to_string()),
            false => (path.clone(), default.clone().unwrap_or_else(|| format!("\\{VALUE}"))),
        };
        // the family a key's users set it from: a style's keys are relative to it
        let first = |key: &str| {
            if l3 {
                key.split('/').next().unwrap_or_default().to_string()
            } else {
                key.split('/').take(2).collect::<Vec<_>>().join("/")
            }
        };
        let family = (families.iter().filter(|f| key.starts_with(&format!("{f}/"))).max_by_key(|f| f.len()).cloned())
            .unwrap_or_else(|| first(&key));
        // l3keys' `\ProcessKeyOptions` reads the module named for the package. A pgf family named for
        // it holds its options where the option handler sets it, or where the package declared no
        // `\DeclareOption` yet processed its own options while loading (pgfopts): `/tikz` is no option.
        let options = match l3 {
            true => family == root,
            false => {
                handled.iter().any(|h| h.trim_matches('/') == family.trim_matches('/'))
                    || (family.trim_start_matches('/') == root && !declares && reads_own)
            }
        };
        let during = if options { loading.as_str() } else { "" };
        let set = match l3 {
            _ if kind == "initial" || choosers.contains(&path) || key.len() <= family.len() => None,
            true => Some(format!(
                "{during}\\csname keys_set:nn\\endcsname{{{family}}}{{{}={value}}}",
                &key[family.len() + 1..]
            )),
            false => Some(format!("{during}\\pgfkeys{{{family}/.cd,{}={value}}}", &key[family.len() + 1..])),
        };
        let code = match (l3, kind.as_str()) {
            (true, _) => sym(&format!("key code > {path}")),
            (false, "initial") => sym(&format!("pgfk@{path}")),
            _ => sym(&format!("pgfk@{path}/.@cmd")),
        };
        let choices = list(r, "choices");
        let ty = match kind.as_str() {
            _ if choice => "value",
            _ if choices.iter().eq(["false", "true"].iter()) || kind == "is if" => "bool",
            _ if !choices.is_empty() => "choice",
            "style" | "style args" => "style",
            _ => "value",
        };
        let parent = if choice || !up.is_empty() { up.to_string() } else { root.clone() };
        let key = Key {
            dialect: if l3 { Dialect::L3 } else { Dialect::Pgf },
            kind: if choice {
                "choice"
            } else if options {
                "option"
            } else {
                "key"
            },
            ty,
            choices,
            default,
            argument: text(r, "argument"),
            internal: flag(r, "internal"),
            span: code.map_or(Span::default(), |s| crate::queries::query::defined_at(analysis, s)),
            code,
            set,
            ..node(path.clone(), parent)
        };
        out.insert(path, key);
    }
    // path prefixes no key names: `/tikz` above `/tikz/draw`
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
    // where each was set, and whether its definition stands on every path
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
            let list = detokenize(list, &analysis.interner);
            list.split(',').filter_map(|o| Some(o.split('=').next()?.trim().to_string())).collect::<Vec<_>>()
        })
        .collect();
    for k in out.values_mut() {
        let Some(code) = k.code else { continue };
        k.applied = applied.remove(&code).unwrap_or_default();
        k.may = analysis.facts.defs.iter().filter(|d| d.name == code).all(|d| !d.certain);
        k.initial = k.kind == "option" && k.id.strip_prefix(&format!("{root}/")).is_some_and(|o| initial.contains(o));
        // the first code of a key its package replaced later (l3keys' `.usage = load` makes it an error)
        let mut made = analysis.facts.defs.iter().filter(|d| d.name == code && owned(analysis, d, package));
        if k.recorded.is_none()
            && let (Some(first), Some(last)) = (made.next(), made.last())
            && let (Some(a), Some(b)) = (&first.mac, &last.mac)
            && a.replacement_text != b.replacement_text
        {
            k.first = Some(a.clone());
        }
    }
    // an internal key's values are internal too
    let hidden: Vec<String> = out.values().filter(|k| k.internal).map(|k| format!("{}/", k.id)).collect();
    for k in out.values_mut() {
        k.internal |= hidden.iter().any(|h| k.id.starts_with(h.as_str()));
    }
    out.into_values().collect()
}

/// What setting each of `keys` alone did, and what setting two together did that neither did alone.
#[derive(Default)]
pub struct Effects {
    /// Per key: the keys whose code its run ran, or whose value it stored.
    pub implies: Vec<BTreeSet<usize>>,
    /// The implied keys it gives a value, as `key=value`: an alias such as `a4paper` for `paper=a4`.
    pub applies: Vec<Vec<String>>,
    /// The keys that write some of the same state to other values: the later one wins.
    pub overrides: Vec<BTreeSet<usize>>,
    /// The keys that raise an error set together with it that neither raises alone.
    pub excludes: Vec<BTreeSet<usize>>,
    /// The switches it sets, as `\ifx=true`.
    pub sets: Vec<Vec<String>>,
    pub loads: Vec<Vec<String>>,
    pub errors: Vec<Vec<String>>,
    /// What it stores in, as `\\name=value` in effect at the run's end (`?` where unknown): the state
    /// its run writes, or the value a key only holds.
    pub values: Vec<Vec<String>>,
    /// `exact`, `may` where the run passed unknown text or approximated, `unknown` where it was cut short,
    /// met code it could not follow or wrote a name it could not tell, `none` without code to run.
    pub how: Vec<&'static str>,
    /// `load` for a key whose code after the load raises an error its load-time code does not.
    pub usage: Vec<Option<&'static str>>,
    /// Keys that write one name, each its own value: after the options run, the last one given holds.
    /// Per group the names, and per key the groups it is in.
    pub groups: Vec<(Vec<String>, BTreeSet<usize>)>,
    pub group_of: Vec<Vec<usize>>,
}

/// What a run left, by name: its value as text ([`fingerprint`]).
type Footprint = BTreeMap<Sym, String>;

/// One run's footprint and what it left.
struct Run {
    touched: Touched,
    /// What each name it wrote for good holds after it, as text to compare.
    held: Footprint,
    errors: Vec<String>,
    loads: Vec<String>,
    how: &'static str,
}

type State = (crate::engine::env::Env, crate::engine::tex::CatcodeTable);

/// [`Effects`] of setting each of `package`'s `keys`.
pub fn effects(analysis: &Analysis, package: &str, keys: &[Key]) -> Effects {
    let n = keys.len();
    let cfg = crate::analysis::probe::sandbox_config(&analysis.settings);
    let at = if analysis.preamble.is_some() {
        crate::analysis::probe::State::Preamble
    } else {
        crate::analysis::probe::State::End
    };
    let Some(mut m) = Machine::sandbox(&cfg, analysis, at) else {
        return Effects { how: vec!["unknown"; n], ..Effects::sized(n) };
    };
    for k in keys {
        if let (Some(code), Some(mac)) = (k.code, &k.recorded) {
            m.env.set(code, crate::engine::env::Binding::builtin(Meaning::Macro(mac.clone())), true);
        }
    }
    let base: State = (m.env.snapshot(), (*m.catcodes).clone());
    let mut runs: Vec<Option<Run>> = keys.iter().map(|k| Some(run(&mut m, &base, k.set.as_ref()?))).collect();
    // A key that errs with the code it ends with, but not with the first code its package gave it, may only
    // be set while the package loads (l3keys' `.usage = load`): its effects are those of its first code.
    let mut usage = vec![None; n];
    for (i, k) in keys.iter().enumerate() {
        let (Some(set), Some(code), Some(first)) = (&k.set, k.code, &k.first) else { continue };
        if runs[i].as_ref().is_none_or(|r| r.errors.is_empty()) {
            continue;
        }
        (m.env, *m.catcodes) = (base.0.snapshot(), base.1.clone());
        m.env.set(code, crate::engine::env::Binding::builtin(Meaning::Macro(first.clone())), true);
        let then: State = (m.env.snapshot(), (*m.catcodes).clone());
        let loading = run(&mut m, &then, set);
        if runs[i].as_ref().is_some_and(|r| r.errors.iter().any(|e| !loading.errors.contains(e))) {
            (runs[i], usage[i]) = (Some(loading), Some("load"));
        }
    }
    let code: BTreeMap<Sym, usize> = keys.iter().enumerate().filter_map(|(i, k)| Some((k.code?, i))).collect();
    let idle: BTreeSet<Sym> = run(&mut m, &base, IDLE).touched.writes.iter().map(|(s, _)| *s).collect();
    // State of the machinery a key is set through is no state of the package: an expl3 private of
    // another module (`\l__keys_…`), or a name whose prefix (`KVO@`, `pgfkeys@`) another package used
    // first, by the convention that a package's internals start with its own prefix.
    let root = stem(package);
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
    // The files of a bundle share its prefix: `beamer@` is beamer's though `beamerbaseoptions` used it first.
    let owner = |name: &str| prefix(name).and_then(|h| first.get(&h).cloned().flatten());
    let foreign = |name: &str| {
        let module = name.split_once("__").and_then(|(_, rest)| rest.split('_').next());
        module.is_some_and(|m| m != root) || owner(name).is_some_and(|p| !p.starts_with(root))
    };
    // A kernel name the run left as it found it (`\protect` after `\PassOptionsToPackage`) is no effect.
    let restored =
        |s: Sym, v: &str| owner(m.out.interner.name(s)).is_none() && fingerprint(&base.0, &m.out.interner, s) == v;
    // A name defined over and over (`\reserved@a`, `\@gtempa`, the dependency graph's scratch names) is read
    // only soon after it is made: no state of the package.
    let scratch = analysis.graph.scratch_names();
    let written: Vec<Option<Footprint>> = (runs.iter())
        .map(|r| {
            let held = r.as_ref()?.held.iter().filter(|(s, _)| !idle.contains(s) && !code.contains_key(s));
            let held = held.filter(|(s, _)| !scratch.contains(s) && !foreign(m.out.interner.name(**s)));
            Some(held.map(|(s, v)| (*s, v.clone())).collect())
        })
        .collect();
    // What it changed: a kernel name it set to the value it had (`10pt` where `\@ptsize` is 0 already) is
    // written, so it overrides other values, but shows no state of its own.
    let states: Vec<Option<Footprint>> = (written.iter())
        .map(|w| Some(w.as_ref()?.iter().filter(|(s, v)| !restored(**s, v)).map(|(s, v)| (*s, v.clone())).collect()))
        .collect();
    // What every key of a family of three or more writes to one value is the family's machinery, not a
    // key's state (KOMA's `\FamilyMemberOfKey`, which its setter writes for each key). Paper sizes all
    // write `\paperheight`, each its own value: that stays.
    let mut shared: BTreeMap<&str, (usize, Option<Footprint>)> = BTreeMap::new();
    // A family is the store its keys' code shares: `KV@KOMA.scrartcl.cls@`, `ds@`.
    let family = |k: &Key| {
        k.code.and_then(|c| Some(analysis.interner.name(c).rsplit_once('@')?.0)).filter(|_| k.kind != "choice")
    };
    for (k, state) in keys.iter().zip(&states) {
        let (Some(state), Some(f)) = (state, family(k)) else { continue };
        let (size, all) = shared.entry(f).or_insert_with(|| (0, Some(state.clone())));
        *size += 1;
        if let Some(all) = all {
            all.retain(|s, v| state.get(s) == Some(v));
        }
    }
    let (mut states, mut written) = (states, written);
    for ((k, state), w) in keys.iter().zip(states.iter_mut()).zip(written.iter_mut()) {
        let machinery = family(k).and_then(|f| shared.get(f).filter(|(size, _)| *size >= 3)?.1.as_ref());
        for state in [state, w] {
            if let (Some(state), Some(machinery)) = (state, machinery) {
                state.retain(|s, _| !machinery.contains_key(s));
            }
        }
    }
    let mut out = Effects::sized(n);
    for (i, k) in keys.iter().enumerate() {
        // a key that only holds a value (`.initial`): what it holds
        if let Some(code) = k.code.filter(|_| k.set.is_none() && k.ty == "value") {
            out.values[i] = vec![fingerprint(&analysis.env, &analysis.interner, code)];
        }
    }
    let below = |i: usize, j: usize| keys[i].id.starts_with(&format!("{}/", keys[j].id));
    for (i, r) in runs.iter().enumerate() {
        let Some(r) = r else {
            out.how[i] = "none";
            continue;
        };
        let ran = (r.touched.reads.iter())
            .filter(|(_, bits)| bits & (ReadKind::Meaning.bit() | ReadKind::Copy.bit()) != 0)
            .filter_map(|(s, _)| code.get(s).copied());
        let stored =
            r.touched.writes.iter().filter_map(|(s, _)| code.get(s).copied()).filter(|&j| keys[j].set.is_none());
        out.implies[i] = ran.chain(stored).filter(|&j| j != i && !below(i, j)).collect();
        let mine = states[i].as_ref().expect("a run has a state");
        // The value it leaves where an implied key's own run stores one name: `paper` stores `\fmkv@paper`.
        out.applies[i] = (out.implies[i].iter())
            .filter_map(|&j| {
                let theirs = states[j].as_ref().filter(|t| t.len() == 1)?;
                let v = mine.get(theirs.keys().next()?)?;
                Some(shown(&format!("{}={}", keys[j].id, v.strip_prefix("if:").unwrap_or(v))))
            })
            .collect();
        out.overrides[i] = (0..n)
            .filter(|&j| j != i && !below(i, j) && !below(j, i))
            // two values of one choice are alternatives already
            .filter(|&j| !(keys[i].kind == "choice" && keys[j].kind == "choice" && keys[i].parent == keys[j].parent))
            .filter(|&j| {
                let (mine, theirs) = (written[i].as_ref().expect("a run has a state"), written[j].as_ref());
                // a list both add to (KOMA's `\scr@kav@…`, `\@filelist`) keeps what each added
                let grown = |s: &Sym, v: &str| {
                    fingerprint(&base.0, &m.out.interner, *s).len().max(1) < v.len()
                        && v.contains(&fingerprint(&base.0, &m.out.interner, *s))
                };
                theirs.is_some_and(|t| {
                    mine.iter().any(|(s, v)| {
                        t.get(s).is_some_and(|w| w != v && v != "?" && w != "?" && !(grown(s, v) && grown(s, w)))
                    })
                })
            })
            .collect();
        // a name the run never made holds nothing at its end
        let end = |s: Sym| match (s.0 as usize) < analysis.interner.len() {
            true => fingerprint(&analysis.env, &analysis.interner, s),
            false => "undefined".into(),
        };
        // a register's slot is named `\u{2}dimen132`
        out.values[i] = mine
            .keys()
            .map(|s| shown(&format!("\\{}={}", m.out.interner.name(*s).trim_start_matches('\u{2}'), end(*s))))
            .collect();
        // a switch it sets to the value the document's load left is set all the same
        out.sets[i] = (written[i].as_ref().expect("a run has a state").iter())
            .filter_map(|(s, v)| Some(format!("\\{}={}", m.out.interner.name(*s), v.strip_prefix("if:")?)))
            .collect();
        (out.loads[i], out.errors[i], out.how[i]) = (r.loads.clone(), r.errors.clone(), r.how);
    }
    out.usage = usage;
    // Keys that write one name to differing values form a group, its last given value holds. Values of one
    // choice are alternatives already.
    let mut writers: BTreeMap<Sym, BTreeMap<&str, BTreeSet<usize>>> = BTreeMap::new();
    for (i, state) in written.iter().enumerate().filter(|(i, _)| keys[*i].kind != "choice") {
        for (s, v) in state.iter().flatten().filter(|(_, v)| v.as_str() != "?") {
            writers.entry(*s).or_default().entry(v.as_str()).or_default().insert(i);
        }
    }
    let mut groups: BTreeMap<BTreeSet<usize>, Vec<String>> = BTreeMap::new();
    for (s, values) in writers.iter().filter(|(_, values)| values.len() >= 2) {
        let members: BTreeSet<usize> = values.values().flatten().copied().collect();
        let name = format!("\\{}", m.out.interner.name(*s).trim_start_matches('\u{2}'));
        groups.entry(members).or_default().push(name);
    }
    for (g, (members, names)) in groups.into_iter().enumerate() {
        members.iter().for_each(|&i| out.group_of[i].push(g));
        out.groups.push((names, members));
    }
    // Set together, `a` then `b`, where `b` reads state `a` writes. A key whose own run was cut short
    // is left out: its effects are unknown already, and its runs are the costly ones. State most keys
    // read (a family's style list, its machinery) ties no two keys: past an eighth of the runs a name
    // ties none. Each key leads its pairs in turn, so the bound does not spend them on the first keys.
    let cut = |i: usize| out.how[i] == "unknown";
    let mut readers: BTreeMap<Sym, usize> = BTreeMap::new();
    for r in runs.iter().flatten() {
        r.touched.reads.iter().for_each(|(s, _)| *readers.entry(*s).or_default() += 1);
    }
    let common = (runs.iter().flatten().count() / 8).max(3);
    let mut led: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
    for (a, state) in states.iter().enumerate().filter(|(a, _)| !cut(*a)) {
        let Some(state) = state else { continue };
        let tie = |s: &Sym| state.contains_key(s) && readers.get(s).is_some_and(|&k| k <= common);
        for (b, r) in runs.iter().enumerate() {
            let Some(r) = r.as_ref().filter(|_| a != b && !cut(b)) else { continue };
            if r.touched.reads.iter().any(|(s, _)| tie(s)) {
                led[a].push((a, b));
            }
        }
    }
    let mut pairs = Vec::new();
    for round in 0..led.iter().map(Vec::len).max().unwrap_or(0) {
        pairs.extend(led.iter().filter_map(|l| l.get(round).copied()));
    }
    pairs.truncate(PAIRS);
    for (a, b) in pairs {
        let (Some(ta), Some(tb)) = (&keys[a].set, &keys[b].set) else { continue };
        let both = run(&mut m, &base, &format!("{ta}{tb}"));
        if both.errors.iter().any(|e| !out.errors[a].contains(e) && !out.errors[b].contains(e)) {
            out.excludes[a].insert(b);
            out.excludes[b].insert(a);
        }
    }
    out
}

impl Effects {
    fn sized(n: usize) -> Effects {
        Effects {
            implies: vec![BTreeSet::new(); n],
            applies: vec![Vec::new(); n],
            overrides: vec![BTreeSet::new(); n],
            excludes: vec![BTreeSet::new(); n],
            sets: vec![Vec::new(); n],
            loads: vec![Vec::new(); n],
            errors: vec![Vec::new(); n],
            values: vec![Vec::new(); n],
            how: vec!["none"; n],
            usage: vec![None; n],
            groups: Vec::new(),
            group_of: vec![Vec::new(); n],
        }
    }
}

/// What running `text` from `base` did. It runs as the body of a macro, where [`VALUE`] stands for
/// the machine's own unknown text: a word of letters and digits, as a user writes one.
fn run(m: &mut Machine, base: &State, text: &str) -> Run {
    use crate::engine::tex::{Catcode, TextClass, Tok, Token};
    (m.env, *m.catcodes) = (base.0.snapshot(), base.1.clone());
    m.out.facts.raised.clear();
    m.catcodes.set('@', Catcode::Letter);
    let value = m.out.interner.intern(VALUE);
    let word = TextClass(TextClass::LETTER.0 | TextClass::DIGIT.0);
    let mut body: Vec<Token> = Vec::new();
    for t in m.tokenize(text) {
        body.push(match t.tok == Tok::Cs(value) {
            true => m.unknown_text(crate::analysis::machine::Unk::Class(word, true, None, &[]), t.span),
            false => t,
        });
    }
    let call = m.out.interner.intern("satexfm@run");
    let mac = MacroDef {
        parameter_text: Default::default(),
        arg_spec: None,
        replacement_text: body.into(),
        long: true,
        outer: false,
        protected: false,
    };
    m.env.set(call, crate::engine::env::Binding::builtin(Meaning::Macro(Rc::new(mac))), true);
    let (loads, gaps, approximations) =
        (m.out.facts.loads.len(), m.out.facts.diagnostics.len(), m.scratch.approximations);
    m.env.watch_reset();
    m.env.watch_begin();
    m.run_line_budget("\\satexfm@run", m.cfg.limits.probe_steps);
    let touched = m.env.watch_end();
    let gap =
        m.out.facts.diagnostics[gaps..].iter().any(|d| d.severity == crate::analysis::facts::Severity::Unsupported);
    // a write to a name built of unknown text may have been to any name
    let typed = |s: &Sym| {
        let name = m.out.interner.name(*s).strip_prefix(crate::analysis::machine::UNKNOWN_NAME);
        name.is_some_and(|n| n.starts_with(crate::analysis::machine::TYPED_TEXT))
    };
    let how = match (
        m.out.exhausted || m.halted || gap || touched.writes.iter().any(|(s, _)| typed(s)),
        m.scratch.approximations != approximations || text.contains(VALUE),
    ) {
        (true, _) => "unknown",
        (_, true) => "may",
        _ => "exact",
    };
    // what it set for good: outside every group, under a name it spelled out (the machine lists
    // the names unknown digits spell beside the unknown one)
    let held = touched
        .kept
        .iter()
        .filter(|(s, _)| !m.out.interner.name(*s).starts_with("\u{2}unknown"))
        .map(|(s, _)| (*s, fingerprint(&m.env, &m.out.interner, *s)))
        .collect();
    let mut errors: Vec<String> = Vec::new();
    for e in m.out.facts.raised.iter() {
        // the message without its help, unknown text as `…`
        let said = shown(e.text.split("\n\n").next().unwrap_or_default());
        if !errors.contains(&said) {
            errors.push(said);
        }
    }
    let loads = m.out.facts.loads[loads..].iter().map(|l| l.name.clone()).collect();
    Run { touched, held, errors, loads, how }
}

/// `text` with the machine's unknown text shown as `…`.
fn shown(text: &str) -> String {
    static UNKNOWN: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let unknown = UNKNOWN.get_or_init(|| regex::Regex::new("\\\\?\u{2}[^ ']*( |$)").expect("valid regex"));
    unknown.replace_all(text, "…").to_string()
}

/// What `sym` holds, as text two equal states share: `if:true` for a switch, `?` unknown.
fn fingerprint(env: &crate::engine::env::Env, interner: &crate::engine::tex::Interner, sym: Sym) -> String {
    use crate::engine::builtins::{Cond, Primitive};
    match env.meaning(sym) {
        // a register's slot (`\dimen132` for `\paperheight`) holds its value under no meaning
        Meaning::Unknown => match env.value(sym) {
            crate::engine::value::Value::Unknown => "?".into(),
            value => format!("{value:?}"),
        },
        Meaning::Undefined => "undefined".into(),
        Meaning::Primitive(Primitive::If(Cond::True)) => "if:true".into(),
        Meaning::Primitive(Primitive::If(Cond::False)) => "if:false".into(),
        Meaning::Macro(mac) => detokenize(&mac.replacement_text, interner),
        meaning => match env.value(sym) {
            crate::engine::value::Value::Unknown if !matches!(meaning, Meaning::Undefined) => format!("{meaning:?}"),
            crate::engine::value::Value::Unknown => "?".into(),
            value => format!("{value:?}"),
        },
    }
}
