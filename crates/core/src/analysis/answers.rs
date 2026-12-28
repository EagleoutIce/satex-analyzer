//! What trial calls ([`super::probe`]) found, kept for later runs. An answer is taken only where every name and file
//! its runs read is as it was, whatever the document.

use super::machine::Analysis;
use super::probe::{Probed, Read, State};
use crate::engine::tex::Sym;
use crate::fixed::HashMap;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub(crate) enum Asked {
    Takes,
    Math,
    Bare,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum Said {
    Takes(Option<Probed>, u64),
    Math(bool),
    Bare(Option<String>, u64),
}

type Key = (Asked, u32, Option<u32>);

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Answer {
    world: u64,
    reads: Vec<u32>,
    files: Vec<Read>,
    installation: Option<u64>,
    said: Said,
}

type Bound = (u32, bool, u64);

const KEPT: usize = 4;

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Store {
    names: Vec<String>,
    bound: Vec<Bound>,
    answers: Vec<(Key, Vec<Answer>)>,
    #[serde(skip)]
    at: Places,
    #[serde(skip)]
    grown: usize,
    #[serde(skip)]
    saved: usize,
}

#[derive(Default)]
struct Places {
    names: HashMap<String, u32>,
    bound: HashMap<Bound, u32>,
    answers: HashMap<Key, usize>,
}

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

    fn join(&mut self, other: &Store) {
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
    fn asks_as(&self, other: &Answer) -> bool {
        (self.world, &self.reads, self.installation) == (other.world, &other.reads, other.installation)
    }
}

static STORES: Mutex<Option<HashMap<u64, Store>>> = Mutex::new(None);

type Seen = (std::sync::OnceLock<u64>, Mutex<HashMap<(Sym, bool), u64>>, Mutex<HashMap<u32, Option<Option<Sym>>>>);

#[derive(Default)]
pub(crate) struct Asks {
    key: std::sync::OnceLock<Option<u64>>,
    pub(crate) files: std::sync::OnceLock<(Vec<std::rc::Rc<str>>, Vec<bool>)>,
    states: [Seen; 3],
    missed: Mutex<HashMap<(Asked, Sym, State), usize>>,
}

fn prints(analysis: &Analysis, at: State, syms: &[(Sym, bool)]) -> Option<Vec<u64>> {
    let mut known = crate::util::lock(&analysis.sandboxes.asks.states[at.starts()].1);
    let new: Vec<(Sym, bool)> = syms.iter().copied().filter(|s| !known.contains_key(s)).collect();
    if !new.is_empty() {
        let found = analysis.binding_prints(at.bindings(analysis)?.0, &new);
        known.extend(new.into_iter().zip(found));
    }
    Some(syms.iter().map(|s| known[s]).collect())
}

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

pub fn forget() {
    crate::util::lock(&STORES).take();
}

fn with<T>(analysis: &Analysis, f: impl FnOnce(&mut Store) -> T) -> Option<T> {
    let key = (*analysis.sandboxes.asks.key.get_or_init(|| analysis.answers_key()))?;
    let mut stores = crate::util::lock(&STORES);
    let read = || analysis.answers_kept(key).map(Store::placed).unwrap_or_default();
    Some(f(stores.get_or_insert_default().entry(key).or_insert_with(read)))
}

fn within(analysis: &Analysis, at: State) -> Option<&str> {
    if let State::Within(env) = at { Some(analysis.interner.name(env)) } else { None }
}

pub(crate) struct Found {
    pub(crate) said: Said,
    pub(crate) syms: Vec<Sym>,
    pub(crate) kinds: Vec<Sym>,
    pub(crate) made: Vec<String>,
    pub(crate) files: Vec<Read>,
    pub(crate) asked_installation: bool,
}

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

/// Saving rewrites all answers, so between edits (`few` false) it waits until the new ones are an eighth of the store.
pub fn save(analysis: &Analysis, few: bool) {
    let Some(key) = *analysis.sandboxes.asks.key.get_or_init(|| analysis.answers_key()) else { return };
    let _ = with(analysis, |store| {
        let new = store.grown - store.saved;
        if new == 0 || !few && new * 8 < store.answers.len() {
            return;
        }
        let mut all = Store::default();
        all.join(store);
        if let Some(theirs) = analysis.answers_kept(key) {
            all.join(&theirs.placed());
        }
        analysis.keep_answers(key, &all);
        store.saved = store.grown;
    });
}
