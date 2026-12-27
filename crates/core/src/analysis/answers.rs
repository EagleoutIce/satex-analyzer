//! What trial calls ([`super::probe`]) found, for any later run: this process's, or another's that reads the store the
//! last one kept. An answer is held with every name its runs read and a digest of what each was bound to, and with the
//! files they looked for. It is taken where all of these are as they were, whatever the document, and asked anew where
//! one is not. So no list says for whom it holds, and nothing needs to be thrown away for being old: a redefined
//! `\caption` is another name bound, and finds no answer.

use super::machine::Analysis;
use super::probe::{Probed, Read, State};
use crate::engine::tex::Sym;
use crate::fixed::HashMap;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

/// What is asked of a name.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub(crate) enum Asked {
    /// What its call reads ([`super::probe::probe`]).
    Takes,
    /// Whether it needs math ([`super::probe::needs_math`]).
    Math,
    /// What a call with nothing after it raises.
    Bare,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum Said {
    /// With the tokens its runs read.
    Takes(Option<Probed>, u64),
    Math(bool),
    /// The error, and the tokens the run read.
    Bare(Option<String>, u64),
}

/// The question, its name and the environment the call stood in, as places in [`Store::names`].
type Key = (Asked, u32, Option<u32>);

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Answer {
    /// All a sandbox starts from beside its names ([`world`]).
    world: u64,
    /// Places in [`Store::bound`], in order.
    reads: Vec<u32>,
    /// The files its runs read or looked for, under the roots' tags.
    files: Vec<Read>,
    /// The installation it asked for a file, a folder or a release.
    installation: Option<u64>,
    said: Said,
}

type Bound = (u32, bool, u64);

/// Answers of a question kept: one more, of names bound yet otherwise, puts the oldest out.
const KEPT: usize = 4;

/// The answers under one engine and one set of settings ([`key`]).
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Store {
    names: Vec<String>,
    /// A name, by its place, whether only its kind was read, and the digest of what it was bound to, or of that kind.
    bound: Vec<Bound>,
    /// The newest answer last.
    answers: Vec<(Key, Vec<Answer>)>,
    #[serde(skip)]
    at: Places,
    /// Answers added in this process, and how many of them its file has.
    #[serde(skip)]
    grown: usize,
    #[serde(skip)]
    saved: usize,
}

/// Where [`Store`]'s names, bindings and questions stand.
#[derive(Default)]
struct Places {
    names: HashMap<String, u32>,
    bound: HashMap<Bound, u32>,
    answers: HashMap<Key, usize>,
}

/// The place of `value` in `all`, added where it is new.
fn place<T: Clone + Eq + std::hash::Hash>(all: &mut Vec<T>, at: &mut HashMap<T, u32>, value: T) -> u32 {
    *at.entry(value).or_insert_with_key(|value| {
        all.push(value.clone());
        all.len() as u32 - 1
    })
}

impl Store {
    fn placed(mut self) -> Store {
        self.at.names = self.names.iter().cloned().zip(0..).collect();
        self.at.bound = self.bound.iter().copied().zip(0..).collect();
        self.at.answers = self.answers.iter().map(|a| a.0).zip(0..).collect();
        self
    }

    fn key(&self, asked: Asked, name: &str, within: Option<&str>) -> Option<Key> {
        let at = |n: &str| self.at.names.get(n).copied();
        Some((asked, at(name)?, within.map(at).map_or(Some(None), |at| at.map(Some))?))
    }

    fn name(&mut self, name: &str) -> u32 {
        match self.at.names.get(name) {
            Some(at) => *at,
            None => place(&mut self.names, &mut self.at.names, name.to_string()),
        }
    }

    fn bound(&mut self, bound: Bound) -> u32 {
        place(&mut self.bound, &mut self.at.bound, bound)
    }

    /// Adds `answer`, whose reads are in order; the newest puts the oldest out where there are [`KEPT`].
    fn add(&mut self, key: Key, answer: Answer) {
        let answers = &mut self.answers;
        let at = *self.at.answers.entry(key).or_insert_with(|| {
            answers.push((key, Vec::new()));
            answers.len() - 1
        });
        let of = &mut self.answers[at].1;
        of.retain(|a| !a.asks_as(&answer));
        if of.len() == KEPT {
            of.remove(0);
        }
        of.push(answer);
        self.grown += 1;
    }

    /// Takes over the answers of `other` that it has none of, under its own places.
    fn join(&mut self, other: &Store) {
        // where a place of `other` is here, made when an answer first needs it
        let (mut names, mut bound) = (vec![None; other.names.len()], vec![None; other.bound.len()]);
        for ((asked, name, within), answers) in &other.answers {
            let mut name_at =
                |s: &mut Store, n: u32| *names[n as usize].get_or_insert_with(|| s.name(&other.names[n as usize]));
            let key = (*asked, name_at(self, *name), within.map(|w| name_at(self, w)));
            for answer in answers {
                let mut answer = answer.clone();
                for r in &mut answer.reads {
                    let (name, kind, print) = other.bound[*r as usize];
                    let had = bound[*r as usize];
                    let here = had.unwrap_or_else(|| {
                        let name = name_at(self, name);
                        self.bound((name, kind, print))
                    });
                    // `r` is still its place there
                    bound[*r as usize] = Some(here);
                    *r = here;
                }
                answer.reads.sort_unstable();
                let had = self.at.answers.get(&key).map(|at| &self.answers[*at].1);
                if had.is_none_or(|had| had.len() < KEPT && !had.iter().any(|a| a.asks_as(&answer))) {
                    self.add(key, answer);
                }
            }
        }
    }
}

impl Answer {
    /// Whether both stand on the same: then one is enough.
    fn asks_as(&self, other: &Answer) -> bool {
        (self.world, &self.reads, self.installation) == (other.world, &other.reads, other.installation)
    }
}

static STORES: Mutex<Option<HashMap<u64, Store>>> = Mutex::new(None);

/// Of one state of a run: its [`world`], the digests of what names are bound to, and which of [`Store::bound`] hold,
/// each with its name here, if it has one.
type Seen = (std::sync::OnceLock<u64>, Mutex<HashMap<(Sym, bool), u64>>, Mutex<HashMap<u32, Option<Option<Sym>>>>);

/// What a run asks its answers by, made once a run.
#[derive(Default)]
pub(crate) struct Asks {
    /// [`key`]; none where nothing is kept.
    key: std::sync::OnceLock<Option<u64>>,
    /// The run's files as a digest names them, and whether each is the project's.
    pub(crate) files: std::sync::OnceLock<(Vec<std::rc::Rc<str>>, Vec<bool>)>,
    /// By state ([`State::starts`]).
    states: [Seen; 3],
    /// Questions no answer stood for, while the store held this many.
    missed: Mutex<HashMap<(Asked, Sym, State), usize>>,
}

/// The digests of what `syms` are bound to at `at`, or of its kind alone.
fn prints(analysis: &Analysis, at: State, syms: &[(Sym, bool)]) -> Option<Vec<u64>> {
    let mut known = crate::util::lock(&analysis.sandboxes.asks.states[at.starts()].1);
    let new: Vec<(Sym, bool)> = syms.iter().copied().filter(|s| !known.contains_key(s)).collect();
    if !new.is_empty() {
        let found = analysis.binding_prints(at.bindings(analysis)?.0, &new);
        known.extend(new.into_iter().zip(found));
    }
    Some(syms.iter().map(|s| known[s]).collect())
}

/// All a sandbox starts from beside its names: the category codes, the groups open and the document's.
fn world(analysis: &Analysis, at: State) -> Option<u64> {
    let (env, codes) = at.bindings(analysis)?;
    let make = || {
        let mut digest = crate::util::digest::Digest::new();
        digest.word(codes.print());
        digest.put(&(analysis.document_depth, env.group_stack().count()));
        digest.0
    };
    Some(*analysis.sandboxes.asks.states[at.starts()].0.get_or_init(make))
}

/// Leaves what this process holds of the stores, as a new one starts: their files are what is asked next.
pub fn forget() {
    crate::util::lock(&STORES).take();
}

/// `f` on the store of `analysis`, read from its file when first asked for; `None` where the run keeps no cache.
fn with<T>(analysis: &Analysis, f: impl FnOnce(&mut Store) -> T) -> Option<T> {
    let key = (*analysis.sandboxes.asks.key.get_or_init(|| analysis.answers_key()))?;
    let mut stores = crate::util::lock(&STORES);
    let read = || analysis.answers_kept(key).map(Store::placed).unwrap_or_default();
    Some(f(stores.get_or_insert_default().entry(key).or_insert_with(read)))
}

fn within(analysis: &Analysis, at: State) -> Option<&str> {
    if let State::Within(env) = at { Some(analysis.interner.name(env)) } else { None }
}

/// An answer, and what it stands on: the names it read, those of them the analysis does not have, and the files.
pub(crate) struct Found {
    pub(crate) said: Said,
    pub(crate) syms: Vec<Sym>,
    /// Those read by their kind alone.
    pub(crate) kinds: Vec<Sym>,
    pub(crate) made: Vec<String>,
    pub(crate) files: Vec<Read>,
    /// Whether its runs asked the installation.
    pub(crate) asked_installation: bool,
}

/// The answer to `asked` of `sym` at `at` where all it read is as it was.
pub(crate) fn find(analysis: &Analysis, asked: Asked, sym: Sym, at: State) -> Option<Found> {
    let missed = &analysis.sandboxes.asks.missed;
    let found = with(analysis, |store| {
        if crate::util::lock(missed).get(&(asked, sym, at)) == Some(&store.grown) {
            return None;
        }
        let key = store.key(asked, analysis.interner.name(sym), within(analysis, at));
        let answers = key.and_then(|key| store.at.answers.get(&key)).map(|at| &store.answers[*at].1);
        let stands = |a: &&Answer| {
            Some(a.world) == world(analysis, at)
                && a.installation.is_none_or(|i| i == analysis.answers_installation())
                && hold(analysis, at, store, &a.reads)
        };
        let found = answers.and_then(|all| {
            all.iter().rev().filter(stands).find_map(|a| {
                let back = |r: &Read| analysis.answers_file(r.clone(), false);
                let files: Vec<Read> = a.files.iter().map(back).collect();
                files.iter().all(Read::holds).then_some((a, files))
            })
        });
        let Some((answer, files)) = found else {
            crate::util::lock(missed).insert((asked, sym, at), store.grown);
            return None;
        };
        let held = crate::util::lock(&analysis.sandboxes.asks.states[at.starts()].2);
        let (mut syms, mut kinds) = (Vec::new(), Vec::new());
        for r in &answer.reads {
            let of = if store.bound[*r as usize].1 { &mut kinds } else { &mut syms };
            of.extend(held[r].flatten());
        }
        let unnamed = answer.reads.iter().filter(|r| held[r] == Some(None));
        let made = unnamed.map(|r| store.names[store.bound[*r as usize].0 as usize].clone()).collect();
        Some(Found {
            said: answer.said.clone(),
            syms,
            kinds,
            made,
            files,
            asked_installation: answer.installation.is_some(),
        })
    });
    found.flatten()
}

/// Whether each of `reads`, places in [`Store::bound`], is bound here as it says. Compared once a run.
fn hold(analysis: &Analysis, at: State, store: &Store, reads: &[u32]) -> bool {
    let state = &analysis.sandboxes.asks.states[at.starts()];
    let new: Vec<(u32, Option<Sym>)> = {
        let held = crate::util::lock(&state.2);
        let of = |r: &u32| (*r, analysis.interner.lookup(&store.names[store.bound[*r as usize].0 as usize]));
        reads.iter().filter(|r| !held.contains_key(r)).map(of).collect()
    };
    let syms: Vec<(Sym, bool)> =
        new.iter().filter_map(|(r, sym)| Some(((*sym)?, store.bound[*r as usize].1))).collect();
    let Some(prints) = prints(analysis, at, &syms) else { return false };
    let mut prints = prints.into_iter();
    let mut held = crate::util::lock(&state.2);
    for (r, sym) in new {
        let is = if sym.is_some() { prints.next() } else { Some(analysis.unbound_print(store.bound[r as usize].1)) };
        held.insert(r, (is == Some(store.bound[r as usize].2)).then_some(sym));
    }
    reads.iter().all(|r| held[r].is_some())
}

/// Keeps what was `said` of `sym`, asked at `at`, for the runs to come.
pub(crate) fn add(analysis: &Analysis, asked: Asked, (sym, at): (Sym, State), found: Found) {
    if at == State::Inside {
        return;
    }
    let whole = found.syms.iter().map(|s| (*s, false));
    let syms: Vec<(Sym, bool)> = whole.chain(found.kinds.iter().map(|s| (*s, true))).collect();
    let (Some(said), Some(world)) = (prints(analysis, at, &syms), world(analysis, at)) else { return };
    let names = syms.iter().map(|(s, kind)| (analysis.interner.name(*s), *kind)).zip(said);
    let unbound = found.made.iter().map(|n| ((n.as_str(), false), analysis.unbound_print(false)));
    let files = found.files.into_iter().map(|r| analysis.answers_file(r, true)).collect();
    let installation = found.asked_installation.then(|| analysis.answers_installation());
    let _ = with(analysis, |store| {
        let bind = |((name, kind), print)| {
            let name = store.name(name);
            store.bound((name, kind, print))
        };
        let mut reads: Vec<u32> = names.chain(unbound).map(bind).collect();
        reads.sort_unstable();
        let key = (asked, store.name(analysis.interner.name(sym)), within(analysis, at).map(|env| store.name(env)));
        store.add(key, Answer { world, reads, files, installation, said: found.said });
    });
}

/// Writes the store of `analysis` where it has answers its file lacks, with those other processes added meanwhile. A
/// write takes them all, so between edits (`few` false) it waits until they are an eighth of the store.
pub fn save(analysis: &Analysis, few: bool) {
    let Some(key) = *analysis.sandboxes.asks.key.get_or_init(|| analysis.answers_key()) else { return };
    let _ = with(analysis, |store| {
        let new = store.grown - store.saved;
        if new == 0 || !few && new * 8 < store.answers.len() {
            return;
        }
        // only what an answer still names
        let mut all = Store::default();
        all.join(store);
        if let Some(theirs) = analysis.answers_kept(key) {
            all.join(&theirs.placed());
        }
        analysis.keep_answers(key, &all);
        store.saved = store.grown;
    });
}
