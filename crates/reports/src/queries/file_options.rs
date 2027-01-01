//! Options that name a file their package reads: an encoding of fontenc, a language of babel. No list of them exists
//! in the package, so installed files of the form it looks up are tried: the option is offered if the package loads
//! with it, the document begins without an error, and the package says nothing it says of an invented option too.
//!
//! A trial takes a while and hardly ever changes, so an idle server runs them, and the results are kept for the package
//! and the installation. Each holds as long as the files its trial read.

use crate::analysis::facts::{LoadStatus, MeaningKind};
use crate::analysis::machine::{Analysis, Machine};
use crate::analysis::probe::State;
use crate::caches::distribution::{Installation, files_with};
use crate::caches::format;
use crate::engine::builtins::{LoadKind, OccKind};
use crate::project::config::Config;
use crate::project::overlay::{Read, logged};
use crate::util::digest::Digest;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// An option no package knows. Mixed case shows a package that looks the name up in lower case.
const INVENTED: &str = "SxOption";

const SAVED_EVERY: usize = 16;

#[derive(Default)]
pub struct FileOptions {
    pub options: BTreeMap<String, Named>,
    pub complete: bool,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Named {
    pub file: String,
    /// What the package warns of when it gets the option.
    pub warns: Option<String>,
}

/// The text before and after the option in the name of a file, and whether that name is in lower case.
type Form = (String, String, bool);

/// What the trial of an invented option showed.
#[derive(Clone, Serialize, Deserialize)]
struct Invented {
    forms: BTreeSet<Form>,
    said: BTreeSet<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Tried<T> {
    found: T,
    reads: Vec<Read>,
}

/// An option and what the package warns of when it gets it.
type Accepted = (String, Option<String>);

#[derive(Clone, Default, Serialize, Deserialize)]
struct Store {
    invented: Option<Tried<Invented>>,
    files: BTreeMap<String, Tried<Vec<Accepted>>>,
    /// Set once all files of this installation are tried.
    done: Option<Installation>,
}

impl Store {
    fn holding(mut self) -> Store {
        let holds = |reads: &[Read]| reads.iter().all(Read::holds);
        if self.invented.as_ref().is_some_and(|invented| !holds(&invented.reads)) {
            return Store::default();
        }
        let before = self.files.len();
        self.files.retain(|_, tried| holds(&tried.reads));
        self.done = self.done.filter(|all| self.files.len() == before && all.stands());
        self
    }
}

thread_local! {
    static STORES: RefCell<BTreeMap<u64, Store>> = const { RefCell::new(BTreeMap::new()) };
    /// A document that loads nothing, to run the trials in, and the key of its settings.
    static PLAIN: RefCell<Option<(u64, Rc<Analysis>)>> = const { RefCell::new(None) };
}

struct Asked<'a> {
    package: &'a str,
    /// The folder of the package, not of the document: results serve every document.
    dir: PathBuf,
    installed: bool,
    /// The document its options are tried in.
    main: PathBuf,
    cfg: Config,
    source: String,
    key: u64,
}

impl<'a> Asked<'a> {
    fn of(analysis: &Analysis, package: &'a str) -> Option<Self> {
        let mut resolver = crate::engine::loader::Resolver::for_project(&analysis.settings, &analysis.project);
        let from = Machine::base_of(Some(analysis.main_path()));
        let file = resolver.resolve(package, LoadKind::Package, &from)?;
        let mut cfg = analysis.settings.clone();
        (cfg.engine, cfg.record_arguments, cfg.trace) = (Some(analysis.plugins.engine), false, false);
        cfg.limits.build_runs = 1;
        let class = if cfg.load.alone.is_empty() { "article" } else { &cfg.load.alone };
        let source = format!("\\documentclass{{{class}}}\n\\begin{{document}}\n\\end{{document}}\n");
        let mut key = Digest::new();
        key.put(&(crate::util::program_id(), crate::caches::ambient(), cfg.analysis_key(), &source));
        key.put(&(&file, package));
        let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
        let installed = analysis.distribution.roots.iter().any(|root| dir.starts_with(root));
        // An installed package is tried from an empty folder: what lies beside it (babel's `hyphen.cfg`) is not beside a
        // document, and would count as the document's own and replace the kernel's.
        let from = if installed { dir.join("satex-options") } else { dir.clone() };
        Some(Asked { package, dir, installed, main: from.join("main.tex"), cfg, source, key: key.0 })
    }

    fn file(&self) -> Option<PathBuf> {
        let dir = format::enabled_cache_dir(&self.cfg).filter(|_| self.cfg.cache.document)?;
        Some(dir.join(format!("kept-{:016x}.postcard", self.key)))
    }

    fn known<T>(&self, f: impl FnOnce(&mut Store) -> T) -> T {
        let held = STORES.with_borrow(|stores| stores.contains_key(&self.key));
        if !held {
            let kept = self.file().and_then(|file| crate::caches::kept::<Store>(&file));
            let kept = kept.map(Store::holding).unwrap_or_default();
            STORES.with_borrow_mut(|stores| stores.insert(self.key, kept));
        }
        STORES.with_borrow_mut(|stores| f(stores.entry(self.key).or_default()))
    }

    fn save(&self) {
        let Some(file) = self.file() else { return };
        self.known(|store| crate::caches::keep(&file, store));
        file.parent().into_iter().for_each(|dir| _ = format::prune_caches(dir, self.cfg.eviction()));
    }

    /// The files beside a package that is not installed.
    fn beside(&self) -> Vec<(String, PathBuf)> {
        if self.installed {
            return Vec::new();
        }
        let named = |path: PathBuf| Some((path.file_name()?.to_str()?.to_string(), path));
        crate::project::overlay::names(&self.dir).into_iter().filter_map(named).collect()
    }

    fn plain(&self) -> Rc<Analysis> {
        let key = self.cfg.analysis_key();
        let key = crate::util::digest::bytes_hash(format!("{key} {} {:?}", self.source, self.main).as_bytes());
        if let Some(run) = PLAIN.with_borrow(|held| held.as_ref().filter(|h| h.0 == key).map(|h| h.1.clone())) {
            return run;
        }
        let run = Rc::new(Machine::analyze(&self.source, Some(&self.main), &self.cfg));
        PLAIN.set(Some((key, run.clone())));
        run
    }
}

/// The options known by now. Those not tried yet are left to [`work`].
pub fn known(analysis: &Analysis, package: &str) -> FileOptions {
    let Some(asked) = Asked::of(analysis, package) else {
        return FileOptions { complete: true, ..FileOptions::default() };
    };
    let found = asked.known(|store| {
        let named = store.files.iter().flat_map(|(file, tried)| {
            let named = |warns: &Option<String>| Named { file: file.clone(), warns: warns.clone() };
            tried.found.iter().map(move |(option, warns)| (option.clone(), named(warns)))
        });
        FileOptions { options: named.collect(), complete: store.done.as_ref().is_some_and(Installation::stands) }
    });
    if !found.complete {
        let mut left = crate::util::lock(&analysis.sandboxes.packages);
        left.retain(|p| p != package);
        left.push(package.to_string());
    }
    found
}

/// Tries what [`known`] left, until `due` after a trial: false if some are left. Abandoned at any point, it goes on from
/// there when called again.
pub fn work(analysis: &Analysis, due: &dyn Fn() -> bool) -> bool {
    let next = || crate::util::lock(&analysis.sandboxes.packages).last().cloned();
    while let Some(package) = next() {
        if Asked::of(analysis, &package).is_some_and(|asked| !try_files(&asked, due)) {
            return false;
        }
        crate::util::lock(&analysis.sandboxes.packages).retain(|p| *p != package);
    }
    PLAIN.set(None);
    true
}

struct Trial {
    clean: bool,
    absent: Vec<String>,
    /// The names it made.
    names: Vec<String>,
    /// The messages that name the option, with [`INVENTED`] in its place.
    said: BTreeSet<String>,
}

impl Trial {
    fn warning(&self, option: &str) -> Option<String> {
        let (_, text) = self.said.iter().find_map(|text| text.split_once(" Warning: "))?;
        let lines = text.lines().map(|line| {
            let margin = line.starts_with('(').then(|| line.split_once(')')).flatten();
            margin.map_or(line, |(_, rest)| rest).trim()
        });
        let text = lines.collect::<Vec<_>>().join(" ").replace(INVENTED, option);
        // the line is one of the package
        Some(text.split(" on input line ").next().unwrap_or_default().to_string())
    }
}

fn try_files(asked: &Asked, due: &dyn Fn() -> bool) -> bool {
    let plain = asked.plain();
    let cfg = crate::caches::document::probing(&asked.cfg);
    let Some(mut base) = Machine::sandbox(&cfg, &plain, State::Preamble) else { return true };
    base.out.distribution = plain.distribution.clone();
    let trial = |option: &str, refusal: &BTreeSet<String>| {
        crate::util::progress::pause();
        logged(|| {
            let mut machine = base.beside();
            let mut said = BTreeSet::new();
            // `\relax`: `\usepackage` looks past the name for a date
            let load = format!("\\usepackage[{option}]{{{}}}\\relax", asked.package);
            let clean = [load.as_str(), "\\begin{document}"].iter().all(|line| {
                machine.run_line_budget(line, cfg.limits.steps);
                let facts = &machine.out.facts;
                // what goes to the log alone (stream -1) informs
                let messages = facts.occurrences.iter().filter(|o| o.kind == OccKind::Message);
                let shown = messages.filter(|o| o.detail.as_deref() != Some("stream -1"));
                said.extend(shown.filter_map(|o| naming(&o.key, option)));
                let failed = facts.raised.iter().any(|e| e.certain)
                    || facts.expansions.iter().any(|e| e.meaning == MeaningKind::Undefined)
                    || facts.loads.iter().any(|l| matches!(l.status, LoadStatus::NotFound));
                !machine.out.exhausted && !failed && said.is_disjoint(refusal)
            });
            let names = &machine.out.interner;
            let made = plain.interner.len() as u32..names.len() as u32;
            let names = made.map(|i| names.name(crate::engine::tex::Sym(i)).to_string()).collect();
            Trial { clean, absent: machine.out.facts.absent.iter().cloned().collect(), names, said }
        })
    };
    let beside = asked.beside();
    let invented = asked.known(|store| store.invented.clone()).unwrap_or_else(|| {
        let (trial, mut reads) = trial(INVENTED, &BTreeSet::new());
        // a file that comes to a project's own package is another option of it
        reads.extend(logged(|| asked.beside()).1);
        let forms = trial.absent.iter().filter_map(|name| form(name)).collect();
        let invented = Tried { found: Invented { forms, said: trial.said }, reads };
        asked.known(|store| store.invented = Some(invented.clone()));
        invented
    });
    let Invented { forms, said } = &invented.found;
    let mut installed = if forms.is_empty() { Vec::new() } else { files_with(&plain.distribution.roots, "") };
    installed.extend(beside);
    let mut files: Vec<(bool, &str, &str, bool)> = Vec::new();
    for (prefix, suffix, lower) in forms {
        for (file, path) in &installed {
            let stem = file.strip_prefix(prefix.as_str()).and_then(|f| f.strip_suffix(suffix.as_str()));
            let plainly = |s: &&str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
            if let Some(stem) = stem.filter(plainly) {
                files.push((path.parent() != Some(&asked.dir), file, stem, *lower));
            }
        }
    }
    // those next to the package are its own, most likely
    files.sort_unstable();
    let mut stems = BTreeSet::new();
    files.retain(|(_, _, stem, _)| stems.insert(*stem));
    let mut new = 0;
    for (_, file, stem, lower) in files {
        if asked.known(|store| store.files.contains_key(file)) {
            continue;
        }
        let mut reads = Vec::new();
        let mut accepts = |option: &str| {
            let (trial, read) = trial(option, said);
            reads.extend(read);
            (trial.clean.then(|| (option.to_string(), trial.warning(option))), trial.names)
        };
        let (first, names) = accepts(stem);
        let mut found: Vec<_> = first.into_iter().collect();
        if lower && found.is_empty() {
            // the file says how the name is written: `\DeclareFontEncoding{T1}` in t1enc.def
            found = spellings(&names, stem).iter().filter_map(|written| accepts(written).0).collect();
        }
        crate::caches::document::distinct(&mut reads);
        reads.retain(|r| !invented.reads.contains(r));
        asked.known(|store| store.files.insert(file.to_string(), Tried { found, reads }));
        new += 1;
        if new % SAVED_EVERY == 0 {
            asked.save();
        }
        if due() {
            return false;
        }
    }
    asked.known(|store| store.done = Some(plain.distribution.installation.clone()));
    asked.save();
    true
}

/// `text` with [`INVENTED`] for each `option` that stands in it as a word, in any case, where there is one.
fn naming(text: &str, option: &str) -> Option<String> {
    let inner = |c: char| c.is_alphanumeric() || c == '-';
    let (mut out, mut rest, mut before) = (String::new(), text, None);
    let option = option.to_ascii_lowercase();
    while let Some(at) = rest.to_ascii_lowercase().find(&option) {
        let (head, found) = rest.split_at(at);
        let (own, tail) = found.split_at(option.len());
        let word = !head.chars().next_back().or(before).is_some_and(inner) && !tail.starts_with(inner);
        out += head;
        out += if word { INVENTED } else { own };
        (rest, before) = (tail, option.chars().next_back());
    }
    out += rest;
    out.contains(INVENTED).then_some(out)
}

fn form(name: &str) -> Option<Form> {
    let at = name.to_ascii_lowercase().find(&INVENTED.to_ascii_lowercase())?;
    let (before, rest) = name.split_at(at);
    let (option, after) = rest.split_at(INVENTED.len());
    Some((before.to_string(), after.to_string(), option != INVENTED))
}

/// How `names` write `stem` in other case.
fn spellings(names: &[String], stem: &str) -> BTreeSet<String> {
    let found = names.iter().filter(|name| name.is_ascii()).flat_map(|name| {
        let low = name.to_ascii_lowercase();
        let at: Vec<usize> = low.match_indices(stem).map(|(at, _)| at).collect();
        at.into_iter().map(|at| name[at..at + stem.len()].to_string())
    });
    found.filter(|written| written != stem).collect()
}
