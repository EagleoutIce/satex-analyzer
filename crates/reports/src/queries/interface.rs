//! A package's interface: one record of the options and keys it declares, which the `options`,
//! `keys`, `controls` and `feature-model` queries read, and the effects of setting each.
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

use crate::util::ends::{Ends as _, LOADED, STY, package_file};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use serde_json::Value as Json;

use crate::analysis::facts::Definition;
use crate::analysis::machine::{Analysis, Machine};
use crate::engine::builtins::LoadKind;
use crate::engine::env::{ReadKind, Touched};
use crate::engine::tex::{MacroDef, Meaning, Span, Sym, Token, detokenize};
use crate::project::config::Config;
use crate::queries::query::{Record, all_keys, declared_handler, option_families, option_handler};

/// Keys a family needs before the state they all share counts as its machinery.
const MACHINERY_FAMILY: usize = 3;

/// A key that does nothing, set during loading in each dialect whose setter is defined: what the
/// setters and the loading prefix themselves write is scratch.
const IDLE: &str = concat!(
    "\\def\\@currname{satexfm}\\def\\@currext{sty}\\def\\CurrentOption{k}",
    // what reading any file writes
    "\\ifcsname InputIfFileExists\\endcsname\\InputIfFileExists{null.tex}{}{}\\fi",
    "\\ifcsname define@key\\endcsname\\define@key{satexfm}{k}{}\\setkeys{satexfm}{k=v}\\fi",
    "\\ifcsname pgfkeys\\endcsname\\pgfkeys{/satexfm/k/.code={},/satexfm/.cd,k=v}\\fi",
    "\\ifcsname keys_set:nn\\endcsname\\csname keys_define:nn\\endcsname{satexfm}{k.code:n={}}",
    "\\csname keys_set:nn\\endcsname{satexfm}{k=v}\\fi",
);

/// The most threads that run trials of two keys beside the caller's: each holds a run of the package of its own.
const HELPERS: usize = 3;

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

/// What a key of a package is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A load option.
    Option,
    Key,
    /// One value of the key above it.
    Choice,
    Group,
}

/// What value a key takes.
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

/// How much is known of what a key does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum How {
    Exact,
    May,
    Unknown,
    /// No run of it was made.
    None,
}

/// One key or option of a package, or a group of them.
pub struct Key {
    /// Its path: `geometry/a4paper`, `/tikz/draw`, `siunitx/round-mode`, `fmopts/*`.
    pub id: String,
    pub parent: String,
    pub dialect: Dialect,
    pub kind: Kind,
    pub ty: Ty,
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
    /// A value no code of the key names: one only where its run raises no error.
    pub guessed: bool,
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
    }
}

/// The values of a key that are features below it: a switch's two, a choice's.
fn values(key: &Key) -> Vec<&str> {
    match key.ty {
        Ty::Bool => vec!["false", "true"],
        Ty::Choice => key.choices.iter().map(String::as_str).collect(),
        _ => Vec::new(),
    }
}

/// The feature "`key` set to `value`" by the text `set`.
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

/// The name a package goes by: without the folder and extension of its file.
pub(crate) fn stem(name: &str) -> &str {
    let name = name.rsplit('/').next().unwrap_or(name);
    name.load_stem()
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
    let loaded = analysis.facts.loads.iter().find(|l| stem(&l.name) == root);
    let ext = loaded.and_then(|l| l.kind.ending()).unwrap_or(STY);
    // A load option runs while the file loads, where `\AtEndOfPackage` code runs at its end (ltclass).
    let loading = |code: String| {
        let hook = format!("\\csname {root}.{ext}-h@@k\\endcsname");
        let current = format!("\\def\\@currname{{{root}}}\\def\\@currext{{{ext}}}");
        format!("{current}\\expandafter\\let{hook}\\@empty{code}{hook}\\expandafter\\let{hook}\\@empty")
    };
    // `\ds@⟨option⟩`, and `\default@ds` for the options it does not name.
    let handler = declared_handler(analysis, &root);
    // The kernel stores `\DeclareOption*`'s code from a line of its own: it stands where the package wrote it.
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
            || LOADED.iter().any(|e| family == format!("{root}.{e}") || family.ends_with(&format!(".{root}.{e}")))
            || handled.iter().any(|h| h == family)
            || declared.contains(family);
        let parent = if options { root.clone() } else { format!("{root}/{family}") };
        let body = text(r, "value").unwrap_or_default();
        let mut choices = list(r, "choices");
        // a marker such as kvoptions' `@VOID@` is no value; `unknown` is a stored default of another shape
        let stored = text(r, "default");
        let marker = stored.as_ref().is_some_and(|d| d.contains('@'));
        let unknown = stored.as_deref() == Some("unknown");
        let default = stored.clone().filter(|_| !marker && !unknown);
        let forbidden = text(r, "argument").as_deref() == Some("forbidden");
        // The words its own code compares are not all it takes: KOMA's `titlepage` names `firstiscover` and hands
        // the rest on. Its default is one, and beside a default `true` most likely `false`: tried, then kept.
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
            // an empty default its code never reads (beamer's options) makes a flag, so does a marker
            (Some(d), _) if d.is_empty() && !body.contains('#') => Ty::Flag,
            (Some(_), _) => Ty::Value,
            (None, _) if marker => Ty::Flag,
            (None, _) if unknown || body.contains('#') => Ty::Value,
            (None, _) => Ty::Flag,
        };
        // a choice without a default is set through its values, each a feature below it: unknown text is none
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
            // a flag is set as its stored default sets it: `\KV@⟨family⟩@⟨key⟩@default`
            set: match ty == Ty::Flag && sym(&format!("{store}{name}@default")).is_some() {
                true => Some(during(format!("\\csname {store}{name}@default\\endcsname"))),
                false => given.as_deref().map(set),
            },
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
    let mine: Vec<&Record> = stored.iter().copied().filter(mine).collect();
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
        let choices = list(r, "choices");
        let truth = choices.iter().eq(["false", "true"].iter()) || kind == "is if";
        let (key, value) = match choice {
            true => (up.to_string(), last.to_string()),
            false if truth => (path.clone(), default.clone().unwrap_or_else(|| "true".into())),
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
            ..node(path.clone(), parent)
        };
        for value in values(&key).into_iter().filter(|_| settable) {
            let one = valued(&key, value, setter(value));
            out.insert(one.id.clone(), one);
        }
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
    /// Per key: the keys whose code its run ran, or whose value it stored, and the values of those it gave.
    pub implies: Vec<BTreeSet<usize>>,
    /// The implied keys it gives a value, as `key=value`: an alias such as `a4paper` for `paper=a4`.
    pub applies: Vec<Vec<String>>,
    /// The keys that write some of the same state to other values: the later one wins.
    pub overrides: Vec<BTreeSet<usize>>,
    /// The keys that raise an error set together with it that neither raises alone, and those that may.
    pub excludes: Vec<BTreeSet<usize>>,
    pub may_exclude: Vec<BTreeSet<usize>>,
    /// Whether the order the package declares it in decides against those, not the order given (`\ProcessOptions`),
    /// and then those it beats.
    pub declared_order: Vec<bool>,
    pub beats: Vec<BTreeSet<usize>>,
    /// Whether all it writes holds already without it: given or not, the load ends the same.
    pub initial: Vec<bool>,
    /// The switches it sets, as `\ifx=true`.
    pub sets: Vec<Vec<String>>,
    /// What it leaves in what it stores: each name with what it held and what it holds then.
    pub changes: Vec<Vec<Change>>,
    pub loads: Vec<Vec<String>>,
    /// The options it hands to other packages, as `babel: ngerman`.
    pub passes: Vec<Vec<String>>,
    pub errors: Vec<Vec<String>>,
    /// The names it stores in: the state its run writes, or the name of the value a key only holds.
    pub stores: Vec<Vec<String>>,
    /// `exact`, `may` where the run passed unknown text or approximated, `unknown` where it was cut short,
    /// met code it could not follow or wrote a name it could not tell, `none` without code to run.
    pub how: Vec<How>,
    /// `load` for a key whose code after the load raises an error its load-time code does not.
    pub usage: Vec<Option<&'static str>>,
    /// Keys that write one name, each its own value: after the options run, the last one given holds.
    /// Per group the names, and per key the groups it is in.
    pub groups: Vec<(Vec<String>, BTreeSet<usize>)>,
    pub group_of: Vec<Vec<usize>>,
    /// What the package's own load defines otherwise once the key is given ([`Statement`]).
    pub governs: Vec<Vec<String>>,
    /// The keys it was not set together with to the end, as the steps ran out.
    pub untried: Vec<BTreeSet<usize>>,
    /// Statements of the load that read what it left and did not run again to their end.
    pub unread: Vec<usize>,
    /// The limit that cut its own run short.
    pub cut: Vec<Option<&'static str>>,
    /// An error its run raised with unknown text for its value: the value may be the cause, so it claims none.
    pub undecided: Vec<Option<String>>,
}

/// What a key does to one name.
#[derive(Clone, serde::Serialize)]
pub struct Change {
    pub name: String,
    pub from: String,
    pub to: String,
}

/// What a run left, by name: its value as text ([`fingerprint`]).
type Footprint = BTreeMap<Sym, String>;

/// One run's footprint and what it left.
struct Run {
    touched: Touched,
    /// What each name it wrote for good holds after it, as text to compare.
    held: Footprint,
    /// The errors it raised, each with whether it surely does.
    errors: BTreeMap<String, bool>,
    loads: Vec<String>,
    how: How,
    /// Its steps ran out: what it did after them is not known.
    cut: bool,
    steps: u64,
}

/// What a run of two keys one after the other says. It names what it names by text, which every run of the
/// package reads alike, where a [`Sym`] is one run's own.
struct Pair {
    errors: BTreeMap<String, bool>,
    /// Of the names asked about, what each holds.
    held: Vec<(String, String)>,
    cut: bool,
    steps: u64,
}

/// [`Pair`] of setting the keys `text` sets, telling what it leaves in the `asked` names.
fn pair(m: &mut Machine, text: &str, asked: &BTreeSet<String>, steps: u64) -> Pair {
    let ran = run(m, text, steps).0;
    let named = ran.held.into_iter().map(|(s, v)| (m.out.interner.name(s).to_string(), v));
    let held = named.filter(|(name, _)| asked.contains(name)).collect();
    Pair { errors: ran.errors, held, cut: ran.cut, steps: ran.steps.max(1) }
}

/// A statement or key, and what it read of the others: each name with its state.
type Asked<S> = (usize, Vec<(Sym, S)>);

/// The steps the runs of a model may still take: what bounds a query over many keys.
struct Purse {
    left: u64,
    /// `limits.probe_steps`: the most one run takes.
    probe: u64,
}

impl Purse {
    /// What the next of `runs` may take: an even share of what is left beyond `keep`, so the first cannot
    /// starve the last, and what one does not use the later ones have.
    fn share(&self, keep: u64, runs: usize) -> u64 {
        (self.left.saturating_sub(keep) / runs.max(1) as u64).min(self.probe)
    }

    fn pay(&mut self, run: &Run) {
        self.left = self.left.saturating_sub(run.steps.max(1));
    }
}

/// Hands a trial, which answers a job by its number, to who asks for jobs.
type Asker<'a, T> = dyn FnMut(&mut dyn FnMut(usize) -> T) + 'a;

/// What each of `jobs` trials says, in their order, while more than `keep` steps are left: `None` for the jobs
/// past that. No trial's run depends on another's, so `helpers` threads take jobs beside the caller, each on
/// the trial `join` gives it (a run of the package of its own: nothing is shared). The steps are paid, and end
/// the trials, in the jobs' order, as if run one after another by `own`, which runs what no thread answers.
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
                // a thread that fails leaves its job to the caller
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
            // where no thread starts (a browser), the caller does all of it
            drop(std::thread::Builder::new().stack_size(stack).spawn_scoped(scope, help));
        }
        drop(send);
        for job in 0..jobs {
            if purse.left <= keep {
                told.truncate(job);
                break;
            }
            // the caller takes further jobs while another thread has this one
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

/// A machine where `analysis`, the run of the package, stands at `\begin{document}`, its recorded `keys` set.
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

/// The keys of `package` a model is of: internal ones aside.
pub(crate) fn offered_keys(analysis: &Analysis, package: &str) -> Vec<Key> {
    interface(analysis, package).into_iter().filter(|k| !k.internal).collect()
}

/// Another run of the package, to try keys on a second thread, and how long the first one took.
pub(crate) struct Again<'a> {
    pub run: &'a (dyn Fn() -> Analysis + Sync),
    pub took: std::time::Duration,
}

/// Temporaries (`\def\Hy@tempa{…}\ifx\Hy@tempa…`): names some text defines and then reads, and none of `texts`
/// or the run's macro bodies reads before it defines them. What a key leaves in one is no state. A name
/// only ever defined, or read where nothing in the same text defined it, is state: an option stores there
/// what later code or the document reads.
fn temporaries<'t>(analysis: &'t Analysis, texts: impl Iterator<Item = &'t [Token]>) -> BTreeSet<Sym> {
    use crate::engine::builtins::Primitive;
    use crate::engine::tex::{Catcode, Tok};
    let (mut reused, mut read) = (BTreeSet::new(), BTreeSet::new());
    let bodies = analysis.facts.defs.iter().filter_map(|d| Some(&d.mac.as_ref()?.replacement_text[..]));
    for text in bodies.chain(texts) {
        // the names defined so far, each with the depth of groups and conditionals it holds in, and the one
        // whose text is read now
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
            // What one arm or a group defines does not hold after it.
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
                // `\expandafter\def\expandafter\x` defines `\x`
                Some(Primitive::ExpandAfter) => before,
                _ => None,
            };
        }
    }
    reused.difference(&read).copied().collect()
}

/// Whether what `key` does can depend on its value: its code names a parameter, or it is `\DeclareOption*`'s, which
/// reads `\CurrentOption`. Code that fetches the value by name (`\pgfkeyscurrentvalue`) is missed.
fn reads_value(m: &Machine, key: &Key) -> bool {
    let code = key.code.filter(|_| key.dialect != Dialect::Option);
    let body = code.and_then(|c| m.env.meaning(c).as_macro().map(|mac| mac.replacement_text.clone()));
    body.is_none_or(|body| body.iter().any(|t| matches!(t.tok, crate::engine::tex::Tok::Param(_))))
}

/// Scratch registers (`\count@`, `\@tempdima`): names that several runs each write and read back, and none reads
/// before writing. What a key leaves in one, the next use overwrites unread.
fn consumed<'r>(runs: impl Iterator<Item = &'r Run> + Clone) -> impl Iterator<Item = Sym> {
    let uses = ReadKind::Meaning.bit() | ReadKind::Value.bit() | ReadKind::Copy.bit();
    let names = move |list: &'r [(Sym, u8)]| list.iter().filter(move |(_, bits)| bits & uses != 0).map(|(s, _)| *s);
    let found: BTreeSet<Sym> = runs.clone().flat_map(|r| names(&r.touched.reads)).collect();
    let mut reread: BTreeMap<Sym, usize> = BTreeMap::new();
    runs.flat_map(|r| names(&r.touched.reread)).for_each(|s| *reread.entry(s).or_default() += 1);
    reread.into_iter().filter(move |(s, users)| *users > 1 && !found.contains(s)).map(|(s, _)| s)
}

/// [`Effects`] of setting each of `package`'s `keys`, in runs of at most `steps` steps together, which it takes off.
pub(crate) fn effects(
    analysis: &Analysis,
    package: &str,
    keys: &[Key],
    steps: &mut u64,
    another: Option<Again>,
) -> Effects {
    let n = keys.len();
    let cfg = crate::analysis::probe::sandbox_config(&analysis.settings);
    let Some(mut m) = sandboxed(&cfg, analysis, keys) else {
        return Effects { how: vec![How::Unknown; n], ..Effects::sized(n) };
    };
    let began = (std::time::Instant::now(), *steps);
    let mut purse = Purse { left: *steps, probe: analysis.settings.limits.probe_steps };
    // Half for each key alone, the rest for what follows from it.
    let keep = purse.left / 2;
    let mut waiting = keys.iter().filter(|k| k.set.is_some()).count();
    // A key that errs with the code it ends with, but not with the first code its package gave it, may only
    // be set while the package loads (l3keys' `.usage = load`): its effects are those of its first code.
    let mut usage = vec![None; n];
    let mut cut_by = vec![None; n];
    let mut runs: Vec<Option<Run>> = Vec::with_capacity(n);
    for (i, k) in keys.iter().enumerate() {
        let Some(set) = &k.set else {
            runs.push(None);
            continue;
        };
        let may = purse.share(keep, waiting);
        waiting -= 1;
        let mut ran = run(&mut m, set, may).0;
        purse.pay(&ran);
        if let (Some(code), Some(first), false) = (k.code, &k.first, ran.errors.is_empty()) {
            let mut then = m.beside();
            then.env.set(code, crate::engine::env::Binding::builtin(Meaning::Macro(first.clone())), true);
            let body = body(&mut m, set);
            let loading = run_tokens(&mut m, Some(&then), body, set.contains(VALUE), may).0;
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
    let code: BTreeMap<Sym, usize> = keys.iter().enumerate().filter_map(|(i, k)| Some((k.code?, i))).collect();
    let root = stem(package);
    // A load the document made, made again: what the kernel writes for every load is idle too.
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
    // the hook a load option leaves its end-of-file code in
    let ext =
        packages().chain(analysis.facts.loads.iter()).find(|l| stem(&l.name) == root).and_then(|l| l.kind.ending());
    idle.insert(m.out.interner.intern(&format!("{root}.{}-h@@k", ext.unwrap_or(STY))));
    // `\ver@fmdep.sty` where `\ver@⟨the package loaded again⟩.sty` is idle
    let of_load = |m: &Machine, s: Sym, loads: &[String]| {
        let (name, Some(file)) = (m.out.interner.name(s), &loaded) else { return false };
        loads
            .iter()
            .map(|l| package_file(stem(l)))
            .filter(|l| name.contains(l.as_str()))
            .any(|l| m.out.interner.lookup(&name.replace(&l, file)).is_some_and(|s| idle.contains(&s)))
    };
    // State of the machinery a key is set through is no state of the package: an expl3 private of
    // another module (`\l__keys_…`), or a name whose prefix (`KVO@`, `pgfkeys@`) another package used
    // first, by the convention that a package's internals start with its own prefix.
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
    let was = |m: &Machine, s: Sym| fingerprint(&m.out, &m.env, s);
    // An option acts through the package's load too: the code after `\ProcessOptions` reads what the option
    // stored. Each statement of the file that reads a name the key left otherwise runs again from the state
    // the key left, once per state, and what it does otherwise than without the key is the key's doing.
    let keep = purse.left / 2;
    let statements = statements(&mut m, &mut purse, keep, analysis, root);
    // A name defined over and over (`\reserved@a`, `\@gtempa`, the dependency graph's scratch names) is read
    // only soon after it is made: no state of the package.
    let mut scratch: BTreeSet<Sym> = analysis.graph.scratch_names().into_iter().collect();
    scratch.extend(temporaries(analysis, statements.iter().map(|s| &s.body[..])));
    scratch.extend(consumed(runs.iter().flatten().chain(statements.iter().map(|s| &s.alone))));
    // What the engine says of its last box or paragraph (`\badness`, tex.web § 424) nothing stores in.
    let reported = |m: &Machine, s: Sym| {
        use crate::engine::builtins::Primitive;
        matches!(m.env.meaning(s).prim(), Some(Primitive::LastItem(_)))
    };
    // What each run left other than it found it, a family's own machinery included: what the next key may read.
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
    // What every key of a family writes to one value is the family's machinery, not a
    // key's state (KOMA's `\FamilyMemberOfKey`, which its setter writes for each key). Paper sizes all
    // write `\paperheight`, each its own value: that stays.
    // A family is the store its keys' code shares: `KV@KOMA.scrartcl.cls@`, `ds@`.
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
        // a value's code is its key's
        let of = if k.kind == Kind::Choice { by_id.get(k.parent.as_str()).map_or(k, |&p| &keys[p]) } else { k };
        if let (Some(w), Some((_, machinery))) =
            (w, family(of).and_then(|f| shared.get(f)).filter(|(size, _)| *size >= MACHINERY_FAMILY))
        {
            w.retain(|s, v| machinery.get(s) != Some(v));
        }
    }
    let mut out = Effects::sized(n);
    // Where the key reads unknown text, its run proves neither an error nor that it rivals another key.
    let unknown: Vec<bool> =
        keys.iter().map(|k| k.set.as_ref().is_some_and(|set| set.contains(VALUE)) && reads_value(&m, k)).collect();
    let aliases = crate::queries::debug::register_aliases(analysis);
    let spelled = |m: &Machine, s: Sym| -> Option<String> {
        match m.out.interner.name(s).strip_prefix(crate::analysis::machine::REGISTER_PREFIX) {
            // a register shows by the name the package or kernel gave it, one it allocated nothing for by none
            Some(slot) => aliases.get(&format!("\\{slot}")).and_then(|a| a.iter().min()).cloned(),
            None if m.out.interner.own(s) => None,
            None => Some(m.out.interner.cs(s)).filter(|n| !crate::linter::shared::is_bookkeeping(n)).map(|n| shown(&n)),
        }
    };
    let below = |i: usize, j: usize| keys[i].id.starts_with(&format!("{}/", keys[j].id));
    for (i, r) in runs.iter().enumerate() {
        let Some(r) = r else {
            out.how[i] = How::None;
            // a key that only holds a value (`.initial`)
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
        // The value it gives an implied key: the one whose own run leaves nothing else than this run did.
        let values = (0..n).filter(|&j| keys[j].kind == Kind::Choice && !below(i, j) && !below(j, i)).filter(|&j| {
            by_id.get(keys[j].parent.as_str()).is_some_and(|p| out.implies[i].contains(p) && keys[*p].code.is_some())
                && written[j].as_ref().is_some_and(|w| !w.is_empty() && w.iter().all(|(s, v)| mine.get(s) == Some(v)))
        });
        let values: Vec<usize> = values.collect();
        // The value it leaves where an implied key's own run stores one name: `paper` stores `\fmkv@paper`.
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
        // What it changed: a kernel name it set to the value it had (`10pt` where `\@ptsize` is 0 already) is
        // written, so it overrides other values, but shows no state of its own.
        out.changes[i] = (mine.iter())
            .filter(|(s, v)| owner(m.out.interner.name(**s)).is_some() || was(&m, **s) != **v)
            .filter_map(|(s, v)| Some(Change { name: spelled(&m, *s)?, from: shown(&was(&m, *s)), to: shown(v) }))
            .collect();
        out.stores[i] = out.changes[i].iter().map(|change| change.name.clone()).collect();
        out.initial[i] = !mine.is_empty() && mine.iter().all(|(s, v)| was(&m, *s) == *v);
        // a switch it sets to the value the package's load left is set all the same
        out.sets[i] = (mine.iter())
            .filter(|(s, _)| switch(&m.env, **s))
            .filter_map(|(s, v)| Some(format!("{}={v}", spelled(&m, *s)?)))
            .collect();
        // Options for another package's list (`\opt@babel.sty`, clsguide's `\PassOptionsToPackage`).
        for (s, v) in &r.held {
            let Some(file) = option_list(m.out.interner.name(*s)) else { continue };
            let had = was(&m, *s);
            let had: BTreeSet<&str> = had.split(',').map(str::trim).collect();
            let new: Vec<&str> = v.split(',').map(str::trim).filter(|o| !o.is_empty() && !had.contains(o)).collect();
            // the kernel keeps the list twice (`\@raw@opt@babel.sty`)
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
    // Per statement, the keys it ran again for, each with what it read of them.
    let mut acted = vec![Vec::<(usize, Rc<Run>)>::new(); statements.len()];
    let keep = purse.left / 2;
    // An option acts where the file processes its options: what stands before has run by then.
    // `\ProcessOptions` hands `\@fileswith@pti@ns` back when done, pgfopts and l3keys mark `\@unprocessedoptions`.
    let processed = ["@fileswith@pti@ns", "@unprocessedoptions"].map(|name| m.out.interner.intern(name));
    let marks = |s: &Statement| s.alone.touched.writes.iter().any(|(name, _)| processed.contains(name));
    let after_options = statements.iter().rposition(|s| !s.hook && marks(s)).map_or(0, |at| at + 1);
    // Per key: the files a statement loads without it and not with it.
    let mut replaced: Vec<(usize, usize, String)> = Vec::new();
    for (i, k) in keys.iter().enumerate() {
        let (Some(set), Some(delta)) = (&k.set, &left[i]) else { continue };
        if out.how[i] == How::Unknown || delta.is_empty() {
            continue;
        }
        // what this key may leave for the later ones
        let floor = purse.left - purse.left.saturating_sub(keep) / (n - i) as u64;
        let mut delta = delta.clone();
        // where the key and the statements run so far end, made when one has to run
        let (mut state, mut due): (Option<Machine>, Vec<usize>) = (None, Vec::new());
        for (at, statement) in statements.iter().enumerate() {
            // what is no load option is set after the load: only what runs at `\begin{document}` sees it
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
            // what it defines only without the key counts as well, unless it did not come that far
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

    // Two keys set one after the other. What the second does depends on the state the first left in the names
    // the second reads before it writes them: where there is none, it does what it does alone, and equal
    // such states make equal runs. So each second key is run once per state, and no pair is left out. A key
    // whose own run was cut short is: its effects are unknown already.
    // A list many keys add to (KOMA's `\scr@kav@…`) holds something else after each of them and ties none.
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
    // Per pair (first, second): the state the second read of the first, none where the second ran as alone.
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
    // The cheapest first, so the steps try the most pairs. A part is left for the statements below.
    due.sort_unstable();
    let keep = if acted.iter().any(|a| a.len() > 1) { purse.left / 4 } else { 0 };
    let texts: Vec<String> = due.iter().map(|&(_, a, b)| both_set(a, b)).collect();
    // What a pair leaves is asked about only where a single key left something.
    let asked: BTreeSet<String> =
        written.iter().flatten().flat_map(|w| w.keys()).map(|&s| m.out.interner.name(s).to_string()).collect();
    let probe = purse.probe;
    // A thread is worth its own run of the package only for trials that take longer than that run: by the
    // time a step of the trials so far took, for the steps these are expected to take. A set
    // `limits.threads` is the number whatever the work.
    let expected: u64 = due.iter().map(|d| d.0).sum::<u64>().min(purse.left.saturating_sub(keep));
    let helpers = another.as_ref().map_or(0, |another| {
        let per_step = began.0.elapsed().as_secs_f64() / (began.1 - purse.left).max(1) as f64;
        let worth = (expected as f64 * per_step / another.took.as_secs_f64().max(per_step)) as usize;
        let limits = &analysis.settings.limits;
        match limits.threads {
            0 => limits.workers(HELPERS + 1).saturating_sub(1).min(worth),
            set => set - 1,
        }
    });
    let join = |help: &mut Asker<Pair>| {
        let Some(another) = &another else { return };
        let analysis = (another.run)();
        let cfg = crate::analysis::probe::sandbox_config(&analysis.settings);
        let Some(mut m) = sandboxed(&cfg, &analysis, &offered_keys(&analysis, package)) else { return };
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
    // The same for the load's statements: one that reads the state of two options may err only for both.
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
                // The first option's run does not read the second's state, nor the other way round: as alone.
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
    // Whether `b` set after `a` leaves in `s` what it leaves alone: a key that adds to the name does not.
    let wins = |a: usize, b: usize, s: Sym, v: &str| match ran(a, b) {
        Some(Some(r)) => {
            let name = m.out.interner.name(s);
            r.held.iter().any(|(held, h)| held == name && h == v)
        }
        _ => !follows(a, b) || written[b].as_ref().is_some_and(|w| w.contains_key(&s)),
    };
    // A key that reads what `s` holds transforms it (a swap): it replaces nothing.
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
    // Keys that write one name, each replacing the others' values, form a group: its last given value holds.
    // Values of one choice are alternatives already.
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
        // a member that adds to what another wrote is no alternative of the group's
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
    // Of a group, the members that leave the statement as it is load what the others replace (`10pt`, bk10.clo).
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

/// Whether the key `k` is a value of is a load option.
fn of_option(keys: &[Key], by_id: &BTreeMap<&str, usize>, k: &Key) -> bool {
    by_id.get(k.parent.as_str()).is_some_and(|&p| keys[p].kind == Kind::Option)
}

/// A statement of the package's file, or what it left to run at `\begin{document}` (`hook`).
struct Statement {
    body: Vec<Token>,
    hook: bool,
    /// The names its lines were the first to define: undefined when it runs, as at the load, where
    /// `\newcommand` refuses a name that is taken.
    makes: Vec<Sym>,
    /// What it does run again without any option.
    alone: Run,
}

impl Statement {
    /// What it does run again from `from`, or where the document began, and where it ends.
    fn run<'c>(&self, m: &mut Machine<'c>, from: Option<&Machine<'c>>, steps: u64) -> (Run, Machine<'c>) {
        again(m, from, &self.body, &self.makes, steps)
    }

    /// What its run `ran` read, before it wrote it, of the state `delta`.
    fn reads(&self, ran: &Run, delta: &Footprint) -> Vec<(Sym, String)> {
        let read = ran.touched.reads.iter().filter(|(s, _)| !self.makes.contains(s));
        read.filter_map(|(s, _)| Some((*s, delta.get(s)?.clone()))).collect()
    }
}

/// A run of `body` where `makes` are still undefined.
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

/// Whether `command` takes the token after it as a name: `\let`, `\def`, or a macro handing its argument
/// to one (`\newif`).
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

/// The statements of `package`'s own file: from a command that starts a line outside every group and
/// conditional to the next. Each runs with the package current and its `\AtEndOfPackage` code after it, all
/// of them within what `purse` holds beyond `keep`.
fn statements(m: &mut Machine, purse: &mut Purse, keep: u64, analysis: &Analysis, package: &str) -> Vec<Statement> {
    use crate::engine::builtins::Primitive;
    use crate::engine::tex::{Catcode, Tok};
    let load = analysis.facts.loads.iter().find(|l| stem(&l.name) == package && l.path.is_some());
    let Some(load) = load else { return Vec::new() };
    let path = load.path.as_deref().unwrap_or_default();
    let Ok(text) = crate::project::overlay::read_to_string(std::path::Path::new(path)) else { return Vec::new() };
    let (cats, mut expl) = ((*m.catcodes).clone(), None::<crate::engine::tex::CatcodeTable>);
    // each with the line it starts on
    let mut bodies: Vec<(u32, Vec<Token>)> = Vec::new();
    let (mut start, mut open): (u32, Vec<Token>) = (1, Vec::new());
    // groups and conditionals open
    let (mut depth, mut ended) = (0i32, false);
    for (line, at) in text.lines().zip(1..) {
        *m.catcodes = expl.clone().unwrap_or_else(|| cats.clone());
        // expl3 reads the end of a line as a space, which it ignores
        let tokens = m.tokenize(&format!("{line}{}\n", if expl.is_some() { "%" } else { "" }));
        if depth <= 0 && matches!(tokens.first().map(|t| t.tok), Some(Tok::Cs(_))) && !open.is_empty() {
            bodies.push((start, std::mem::take(&mut open)));
            (start, depth) = (at, 0);
        }
        let mut before = None;
        for t in tokens {
            let sym = if let Tok::Cs(s) = t.tok { Some(s) } else { None };
            let prim = |s: Option<Sym>| s.and_then(|s| m.env.meaning(s).prim());
            // `\newif\ifx`, `\let\ifx\iftrue`: a name given, not a test
            let named = before.is_some_and(|b| gives_name(m, b));
            match (t.tok, prim(sym)) {
                (Tok::Chr(_, Catcode::Begin), _) => depth += 1,
                (Tok::Chr(_, Catcode::End), _) => depth -= 1,
                (_, Some(Primitive::If(_) | Primitive::BeginGroup)) if !named => depth += 1,
                (_, Some(Primitive::Fi | Primitive::EndGroup)) if !named => depth -= 1,
                _ => {}
            }
            match sym.map(|s| m.out.interner.name(s)) {
                // the kernel's switches to expl3's catcodes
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
    // the names the file was the first to define, by the line of its statement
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

/// The kind of register `value` names (`\skip47`).
fn register(value: &str) -> Option<&str> {
    let name = value.strip_prefix('\\')?;
    let kind = name.trim_end_matches(|c: char| c.is_ascii_digit());
    (kind.len() < name.len() && ["count", "dimen", "skip", "muskip", "toks"].contains(&kind)).then_some(kind)
}

/// The file whose option list `name` is: `babel.sty` of `\opt@babel.sty` (ltclass).
fn option_list(name: &str) -> Option<&str> {
    let file = name.strip_prefix("@raw@").unwrap_or(name).strip_prefix("opt@")?;
    file.is_load_file().then_some(file)
}

/// Whether `sym` is a switch: `\iftrue` or `\iffalse`.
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

/// What running `text` where the document began did, and where it ends. It runs as the body of a macro, where
/// [`VALUE`] stands for the machine's own unknown text: a word of letters and digits, as a user writes one.
fn run<'c>(m: &mut Machine<'c>, text: &str, steps: u64) -> (Run, Machine<'c>) {
    let body = body(m, text);
    run_tokens(m, None, body, text.contains(VALUE), steps)
}

/// `text` as tokens, with unknown text for [`VALUE`].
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

/// What running `body` for at most `steps` steps from `from`, or where the document began (`m`), did, and the
/// machine at its end. `guessed` where `body` holds unknown text. It runs on a copy, so nothing hangs on what
/// ran before it: `m` stays where it is and learns only the names met, which every copy then shares.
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

/// What the run that ended in `m` did, since the counts `(loads, gaps, approximations)`.
fn done(m: &Machine, touched: Touched, (loads, gaps, approximations): (usize, usize, u64), guessed: bool) -> Run {
    let gap =
        m.out.facts.diagnostics[gaps..].iter().any(|d| d.severity == crate::analysis::facts::Severity::Unsupported);
    // a write to a name built of unknown text may have been to any name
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
    // what it set for good: outside every group, under a name it spelled out (the machine lists
    // the names unknown digits spell beside the unknown one)
    let held = touched
        .kept
        .iter()
        .filter(|(s, _)| !m.out.interner.name(*s).starts_with("\u{2}unknown"))
        .map(|(s, _)| (*s, fingerprint(&m.out, &m.env, *s)))
        .collect();
    let mut errors: BTreeMap<String, bool> = BTreeMap::new();
    for e in m.out.facts.raised.iter() {
        // the message without its help
        *errors.entry(shown(e.text.split("\n\n").next().unwrap_or_default())).or_default() |= e.certain;
    }
    let loads = m.out.facts.loads[loads..].iter().map(|l| l.name.clone()).collect();
    Run { touched, held, errors, loads, how, cut: m.out.exhausted, steps: m.out.steps }
}

/// `text` with what the machine does not know shown as `…`.
fn shown(text: &str) -> String {
    crate::linter::shared::readable(text)
}

/// What `sym` holds in `env`, as text two equal states share: `true` for a switch, `?` unknown.
pub(crate) fn fingerprint(run: &Analysis, env: &crate::engine::env::Env, sym: Sym) -> String {
    use crate::engine::builtins::{Cond, Primitive};
    use crate::engine::value::Value;
    let value = |else_: &dyn Fn() -> String| match env.value(sym) {
        Value::Unknown => else_(),
        Value::Toks(tokens) => detokenize(&tokens, &run.interner),
        value => value.render(),
    };
    match env.meaning(sym) {
        // a register's slot (`\dimen132` for `\paperheight`) holds its value under no meaning
        Meaning::Unknown => value(&|| "?".into()),
        Meaning::Undefined => "undefined".into(),
        Meaning::Primitive(Primitive::If(Cond::True)) => "true".into(),
        Meaning::Primitive(Primitive::If(Cond::False)) => "false".into(),
        Meaning::Macro(mac) => detokenize(&mac.replacement_text, &run.interner),
        Meaning::Char(c, _) => c.to_string(),
        Meaning::Register(kind, n) if !kind.is_constant() => format!("\\{}{n}", kind.as_str()),
        Meaning::Register(_, n) => value(&|| n.to_string()),
        Meaning::Primitive(p) => value(&|| {
            let name = crate::engine::exec::primitive_name(run.plugins.engine, p);
            format!("\\{}", name.as_deref().unwrap_or_else(|| run.interner.name(env.identity(sym))))
        }),
    }
}

#[cfg(test)]
mod statement_splitting {
    use super::*;

    /// A `\newif` in an argument declares its switch there too: the statements after it stay apart.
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
        // one a line that starts outside every conditional
        assert!(found.len() >= 7, "{}", found.len());
    }
}
