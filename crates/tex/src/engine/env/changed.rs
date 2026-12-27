//! The slots a path changed since a fork: a persistent trie on the name's
//! bits. A snapshot is a pointer copy. A path resumed from another, or a
//! join started from one side, shares every node it did not write, so a
//! walk over two such maps skips their shared subtrees ([`Changed::pairs`]).

use std::cell::Cell;
use std::rc::Rc;

use super::Binding;

pub type Entry = (Option<Binding>, u32);

/// Entries walked since [`Walked::take`]: joins, comparisons and resumes, which read no token
/// (`Machine::charge` pays them). A copy starts at 0, so each machine pays its own.
/// The second field counts texts opened by walks ([`Walked::spend`]).
#[derive(Default)]
pub struct Walked(Cell<u64>, Cell<u64>);

impl Walked {
    pub fn add(&self, n: usize) {
        self.0.set(self.0.get() + n as u64);
    }

    /// Charges `n` texts a walk opens (macro bodies, one-of members): whether this step's walks stay
    /// within `cap`. A walk past it stops and over-approximates.
    pub fn spend(&self, n: usize, cap: u64) -> bool {
        let spent = self.1.get() + n as u64;
        self.1.set(spent);
        spent <= cap
    }

    /// The entries walked since the last call.
    pub fn take(&self) -> u64 {
        self.0.replace(0) + self.1.replace(0)
    }
}

impl Clone for Walked {
    fn clone(&self) -> Self {
        Self::default()
    }
}

const BITS: u32 = 5;
/// A node's [`Node::summary`] not computed since it last changed.
const DIRTY: u32 = u32::MAX;
/// Summary bit: some entry below is not [`self_joins`].
const MOVES: u32 = 1 << 31;

struct Leaf {
    key: u32,
    entry: Entry,
    /// [`self_joins`] of `entry`, once known: 0 not yet, 1 no, 2 yes.
    joins: Cell<u8>,
}

#[derive(Clone)]
enum Kid {
    Leaf(Rc<Leaf>),
    Node(Rc<Node>),
}

#[derive(Clone, Default)]
struct Node {
    /// Which of the 32 child positions are taken.
    bits: u32,
    kids: Vec<Kid>,
    /// Highest group level below, with [`MOVES`]. [`DIRTY`] when unknown. Kept while shared,
    /// as nothing can change it then.
    summary: Cell<u32>,
}

fn at(key: u32, depth: u32) -> u32 {
    key.checked_shr(BITS * depth).unwrap_or(0) & 31
}

/// Whether joining `slot` with itself gives `slot` again (`super::join`): one meaning (or a set
/// of one), definitions sorted and each once, and an equal value. Then joins of paths sharing
/// it keep it.
fn self_joins(slot: &Option<Binding>) -> bool {
    let Some(b) = slot else { return true };
    b.may.as_ref().is_none_or(|m| m.len() == 1)
        && b.defs.windows(2).all(|w| w[0] < w[1])
        && super::identical(slot, slot)
}

impl Leaf {
    fn joins(&self) -> bool {
        if self.joins.get() == 0 {
            self.joins.set(1 + u8::from(self_joins(&self.entry.0)));
        }
        self.joins.get() == 2
    }
}

impl Node {
    fn summary(&self) -> u32 {
        if self.summary.get() == DIRTY {
            let s = self.kids.iter().fold(0, |s, kid| match kid {
                Kid::Leaf(l) => both(s, leaf_summary(l)),
                Kid::Node(n) => both(s, n.summary()),
            });
            self.summary.set(s);
        }
        self.summary.get()
    }

    fn pos(&self, i: u32) -> usize {
        (self.bits & ((1 << i) - 1)).count_ones() as usize
    }

    fn kid(&self, i: u32) -> Option<&Kid> {
        (self.bits & (1 << i) != 0).then(|| &self.kids[self.pos(i)])
    }
}

/// Mutable access to a node, unshared first; its summary is then unknown.
fn own(node: &mut Rc<Node>) -> &mut Node {
    let n = Rc::make_mut(node);
    n.summary.set(DIRTY);
    n
}

fn insert(node: &mut Rc<Node>, depth: u32, key: u32, entry: Entry) -> bool {
    let n = own(node);
    let i = at(key, depth);
    let pos = n.pos(i);
    let leaf = |key, entry| Kid::Leaf(Rc::new(Leaf { key, entry, joins: Cell::new(0) }));
    if n.bits & (1 << i) == 0 {
        n.bits |= 1 << i;
        n.kids.insert(pos, leaf(key, entry));
        return true;
    }
    match &mut n.kids[pos] {
        Kid::Node(c) => insert(c, depth + 1, key, entry),
        Kid::Leaf(l) if l.key == key => {
            *l = Rc::new(Leaf { key, entry, joins: Cell::new(0) });
            false
        }
        Kid::Leaf(l) => {
            let old = l.clone();
            let mut c = Rc::new(Node { summary: Cell::new(DIRTY), ..Node::default() });
            let j = at(old.key, depth + 1);
            own(&mut c).bits = 1 << j;
            own(&mut c).kids.push(Kid::Leaf(old));
            insert(&mut c, depth + 1, key, entry);
            n.kids[pos] = Kid::Node(c);
            true
        }
    }
}

fn remove(node: &mut Rc<Node>, depth: u32, key: u32) -> bool {
    let i = at(key, depth);
    let Some(kid) = node.kid(i) else { return false };
    let found = match kid {
        Kid::Leaf(l) => l.key == key,
        Kid::Node(c) => c.get(depth + 1, key).is_some(),
    };
    if !found {
        return false;
    }
    let n = own(node);
    let pos = n.pos(i);
    if let Kid::Node(c) = &mut n.kids[pos] {
        remove(c, depth + 1, key);
        // A node left with one leaf becomes that leaf.
        let single = match &c.kids[..] {
            [Kid::Leaf(l)] => Some(l.clone()),
            _ => None,
        };
        if let Some(l) = single {
            n.kids[pos] = Kid::Leaf(l);
        }
    } else {
        n.kids.remove(pos);
        n.bits &= !(1 << i);
    }
    true
}

impl Node {
    fn get(&self, depth: u32, key: u32) -> Option<&Entry> {
        match self.kid(at(key, depth))? {
            Kid::Leaf(l) => (l.key == key).then_some(&l.entry),
            Kid::Node(c) => c.get(depth + 1, key),
        }
    }
}

/// One name of [`Changed::pairs`]: its entry in each map, if any.
pub type Pair<'a> = (u32, Option<&'a Entry>, Option<&'a Entry>);

fn pairs<'a>(x: Option<&'a Kid>, y: Option<&'a Kid>, skip: &dyn Fn(u32) -> bool, out: &mut Vec<Pair<'a>>) {
    match (x, y) {
        (Some(Kid::Node(p)), Some(Kid::Node(q))) if Rc::ptr_eq(p, q) && skip(p.summary()) => {}
        (Some(Kid::Node(p)), Some(Kid::Node(q))) => pairs_nodes(p, q, skip, out),
        (Some(Kid::Leaf(l)), Some(Kid::Leaf(m))) if Rc::ptr_eq(l, m) && skip(leaf_summary(l)) => {}
        // A leaf beside a deeper one is skipped as two side by side are: what is walked must not depend on where the
        // numbers of the names split the maps.
        (Some(Kid::Leaf(l)), y) => {
            let other = y.and_then(|y| with(y, l.key, false, out));
            if !(other.is_some_and(|o| std::ptr::eq(o, &l.entry)) && skip(leaf_summary(l))) {
                out.push((l.key, Some(&l.entry), other));
            }
        }
        (x, Some(Kid::Leaf(m))) => {
            let mine = x.and_then(|x| with(x, m.key, true, out));
            if !(mine.is_some_and(|o| std::ptr::eq(o, &m.entry)) && skip(leaf_summary(m))) {
                out.push((m.key, mine, Some(&m.entry)));
            }
        }
        (Some(Kid::Node(p)), None) => p.kids.iter().for_each(|k| pairs(Some(k), None, skip, out)),
        (None, Some(Kid::Node(q))) => q.kids.iter().for_each(|k| pairs(None, Some(k), skip, out)),
        (None, None) => {}
    }
}

fn pairs_nodes<'a>(p: &'a Node, q: &'a Node, skip: &dyn Fn(u32) -> bool, out: &mut Vec<Pair<'a>>) {
    for i in 0..32 {
        if (p.bits | q.bits) & (1 << i) != 0 {
            pairs(p.kid(i), q.kid(i), skip, out);
        }
    }
}

/// Pushes every entry under `kid` but `key`'s, on the side `mine` says,
/// and returns `key`'s entry there.
fn with<'a>(kid: &'a Kid, key: u32, mine: bool, out: &mut Vec<Pair<'a>>) -> Option<&'a Entry> {
    match kid {
        Kid::Leaf(l) if l.key == key => Some(&l.entry),
        Kid::Leaf(l) => {
            out.push(if mine { (l.key, Some(&l.entry), None) } else { (l.key, None, Some(&l.entry)) });
            None
        }
        Kid::Node(n) => n.kids.iter().fold(None, |found, k| with(k, key, mine, out).or(found)),
    }
}

/// The summary of two subtrees together.
fn both(s: u32, t: u32) -> u32 {
    ((s | t) & MOVES) | (s & !MOVES).max(t & !MOVES)
}

fn leaf_summary(l: &Leaf) -> u32 {
    (if l.joins() { 0 } else { MOVES }) | super::top_level(l.entry.1).min(MOVES - 1)
}

#[derive(Clone)]
pub struct Changed {
    root: Rc<Node>,
    size: usize,
}

impl Default for Changed {
    fn default() -> Self {
        Changed { root: Rc::new(Node { summary: Cell::new(DIRTY), ..Node::default() }), size: 0 }
    }
}

impl Changed {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, key: &u32) -> Option<&Entry> {
        self.root.get(0, *key)
    }

    pub fn contains_key(&self, key: &u32) -> bool {
        self.get(key).is_some()
    }

    pub fn insert_mut(&mut self, key: u32, entry: Entry) {
        self.size += usize::from(insert(&mut self.root, 0, key, entry));
    }

    pub fn remove_mut(&mut self, key: &u32) -> bool {
        let gone = remove(&mut self.root, 0, *key);
        self.size -= usize::from(gone);
        gone
    }

    pub fn size(&self) -> usize {
        self.size
    }

    pub fn is_empty(&self) -> bool {
        self.size == 0
    }

    /// Every entry, paid to `walked`.
    pub fn iter<'a>(&'a self, walked: &Walked) -> impl Iterator<Item = (&'a u32, &'a Entry)> + use<'a> {
        walked.add(self.size);
        self.entries()
    }

    pub fn keys<'a>(&'a self, walked: &Walked) -> impl Iterator<Item = &'a u32> + use<'a> {
        self.iter(walked).map(|(k, _)| k)
    }

    fn entries(&self) -> Iter<'_> {
        Iter { stack: vec![self.root.kids.iter()] }
    }

    /// The map of `entries`, paid to `walked`.
    pub fn collect(entries: impl IntoIterator<Item = (u32, Entry)>, walked: &Walked) -> Changed {
        let mut map = Changed::new();
        for (k, e) in entries {
            map.insert_mut(k, e);
        }
        walked.add(map.size);
        map
    }

    /// Every name either map holds, with both entries. Names in a subtree both share, whose
    /// summary `skip` accepts, are left out: there the entries are one. `skip` gets the highest
    /// group level, with bit 31 set when an entry there does not join with itself. Paid to `walked`.
    pub fn pairs<'a>(&'a self, other: &'a Changed, skip: impl Fn(u32) -> bool, walked: &Walked) -> Vec<Pair<'a>> {
        let mut out = Vec::new();
        if Rc::ptr_eq(&self.root, &other.root) && skip(self.root.summary()) {
            return out;
        }
        pairs_nodes(&self.root, &other.root, &skip, &mut out);
        walked.add(out.len());
        out
    }

    /// Whether every entry of a subtree with `summary` joins with itself, at a level of at most `depth`.
    pub fn settled(summary: u32, depth: u32) -> bool {
        summary & MOVES == 0 && summary <= depth
    }
}

struct Iter<'a> {
    stack: Vec<std::slice::Iter<'a, Kid>>,
}

impl<'a> Iterator for Iter<'a> {
    type Item = (&'a u32, &'a Entry);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            match self.stack.last_mut()?.next() {
                None => {
                    self.stack.pop();
                }
                Some(Kid::Leaf(l)) => return Some((&l.key, &l.entry)),
                Some(Kid::Node(n)) => self.stack.push(n.kids.iter()),
            }
        }
    }
}

impl serde::Serialize for Changed {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        crate::fixed::seq(self.entries(), s)
    }
}

impl<'de> serde::Deserialize<'de> for Changed {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Changed::collect(Vec::<(u32, Entry)>::deserialize(d)?, &Walked::default()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// What two paths are charged for does not depend on the numbers of the names, which differ between two runs of
    /// one document.
    #[test]
    fn a_comparison_walks_as_much_under_other_numbers() {
        let walked = |number: &dyn Fn(u32) -> u32| {
            let mut base = Changed::new();
            for k in 0..200 {
                base.insert_mut(number(k), (None, 0));
            }
            let (mut a, mut b) = (base.clone(), base.clone());
            (200..260).for_each(|k| a.insert_mut(number(k), (None, 0)));
            (0..20).for_each(|k| b.insert_mut(number(7 * k), (None, 1)));
            let walked = Walked::default();
            a.pairs(&b, |s| Changed::settled(s, u32::MAX), &walked);
            walked.take()
        };
        assert_eq!(walked(&|k| k), 80);
        assert_eq!(walked(&|k| 1000 + 3 * k), 80);
        assert_eq!(walked(&|k| k.wrapping_mul(2_654_435_761)), 80);
    }

    /// Copies that share nodes agree with a plain map, and `pairs` names every key either side
    /// holds. With skipping on, no key whose entries differ is dropped. Keys over all 32 bits
    /// split at the deepest level.
    #[test]
    fn shared_copies_agree_with_a_plain_map() {
        let mut seed = 7u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as u32
        };
        let (mut maps, mut models) = (vec![Changed::new()], vec![BTreeMap::new()]);
        for step in 0..20_000 {
            let n = next() as usize % maps.len();
            if step % 50 == 0 {
                maps.push(maps[n].clone());
                models.push(models[n].clone());
                continue;
            }
            let r = next();
            let key = if r % 3 == 0 { r } else { r % 300 };
            if next() % 4 == 0 {
                assert_eq!(maps[n].remove_mut(&key), models[n].remove(&key).is_some());
            } else {
                let level = next() % 9;
                maps[n].insert_mut(key, (None, level));
                models[n].insert(key, level);
            }
        }
        for (map, model) in maps.iter().zip(&models) {
            assert_eq!(map.size(), model.len());
            let got: BTreeMap<u32, u32> = map.entries().map(|(k, e)| (*k, e.1)).collect();
            assert_eq!(&got, model);
        }
        for (a, b) in [(0, 1), (3, 4), (10, 11), (5, 30)] {
            let all = maps[a].pairs(&maps[b], |_| false, &Walked::default());
            let mut keys: Vec<u32> = all.iter().map(|p| p.0).collect();
            keys.sort_unstable();
            let union: Vec<u32> = models[a]
                .keys()
                .chain(models[b].keys())
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            assert_eq!(keys, union);
            for (k, x, y) in &all {
                assert_eq!(x.map(|e| e.1), models[a].get(k).copied());
                assert_eq!(y.map(|e| e.1), models[b].get(k).copied());
            }
            let some: Vec<u32> = maps[a].pairs(&maps[b], |_| true, &Walked::default()).iter().map(|p| p.0).collect();
            for k in union {
                if models[a].get(&k) != models[b].get(&k) {
                    assert!(some.contains(&k), "{k} differs but was skipped");
                }
            }
        }
    }
}
