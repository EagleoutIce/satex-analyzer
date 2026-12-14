//! The graph's outgoing edges, indexed by source vertex. A run writes them all the time and
//! reads them when it compares or stores a graph, and after the run.

use super::EdgeKind;
use crate::engine::env::NodeId;
use crate::fixed::{Chunked, LookupMap};

type Slot = Vec<(NodeId, EdgeKind)>;
/// Outgoing edges indexed by source vertex.
pub(crate) type Table = Chunked<Slot>;
/// An edge, or a new vertex's empty slot (`from` is [`VERTEX`]).
type Item = (NodeId, NodeId, EdgeKind);
const VERTEX: NodeId = NodeId(u32::MAX);
/// A vertex with this many targets gets an index of them: a call that runs a long loop
/// reaches every vertex the loop makes, and finding an edge by scanning would be quadratic.
const WIDE: usize = 32;

/// A table and the indexes of its targets. A copy starts without them: they are
/// rebuilt per vertex when that vertex is written next.
#[derive(Default)]
struct Out {
    table: Table,
    wide: LookupMap<NodeId, LookupMap<NodeId, u32>>,
    /// The vertex whose edges are all in `stamps`: the call being read for, which most new edges
    /// leave ([`Out::begin`]).
    from: Option<NodeId>,
    /// By target: the last `from` with an edge to it, and that edge's place in its slot.
    stamps: Vec<(NodeId, u32)>,
}

impl Out {
    /// The edges written next leave `from`: while it has few, its targets are stamped, and from
    /// then on an edge is found by its target alone.
    fn begin(&mut self, from: NodeId) {
        if self.from == Some(from) {
            return;
        }
        self.from = None;
        let Some(slot) = self.table.get(from.index()).filter(|s| s.len() < WIDE) else { return };
        let slot: smallvec::SmallVec<[NodeId; WIDE]> = slot.iter().map(|(to, _)| *to).collect();
        for (i, to) in (0..).zip(slot) {
            self.stamp(to, from, i);
        }
        self.from = Some(from);
    }

    fn stamp(&mut self, to: NodeId, from: NodeId, at: u32) {
        if self.stamps.len() <= to.index() {
            self.stamps.resize(self.table.len().max(to.index() + 1), (VERTEX, 0));
        }
        self.stamps[to.index()] = (from, at);
    }

    /// Adds the edge, or its kind to the edge already there. Only a new edge or kind unshares
    /// the vertex's chunk.
    fn apply(&mut self, (from, to, kind): Item) {
        if from == VERTEX {
            return self.table.push(Vec::new());
        }
        let Some(slot) = self.table.get(from.index()) else { return };
        let stamped = self.from == Some(from);
        let (len, at) = match slot.len() < WIDE {
            _ if stamped => {
                let stamp = self.stamps.get(to.index()).filter(|s| s.0 == from);
                (slot.len(), stamp.map(|s| s.1 as usize))
            }
            true => (slot.len(), slot.iter().position(|(t, _)| *t == to)),
            false => {
                let index = self
                    .wide
                    .entry(from)
                    .or_insert_with(|| slot.iter().enumerate().map(|(i, (t, _))| (*t, i as u32)).collect());
                (slot.len(), index.get(&to).map(|&i| i as usize))
            }
        };
        let from = from.index();
        match at {
            Some(i) if self.table[from][i].1 | kind == self.table[from][i].1 => {}
            Some(i) => self.table[from][i].1 |= kind,
            None => {
                if stamped {
                    self.stamp(to, NodeId::at(from), len as u32);
                } else if let Some(index) = self.wide.get_mut(&NodeId::at(from)) {
                    index.insert(to, len as u32);
                }
                self.table[from].push((to, kind));
            }
        }
    }
}

/// The edges.
#[derive(Default)]
pub(crate) struct Edges {
    here: Out,
}

impl Edges {
    pub(crate) fn push_vertex(&mut self) {
        self.here.apply((VERTEX, NodeId(0), EdgeKind::default()));
    }

    /// Most edges written next leave `from`.
    pub(crate) fn begin(&mut self, from: NodeId) {
        self.here.begin(from);
    }

    pub(crate) fn add(&mut self, from: NodeId, to: NodeId, kind: EdgeKind) {
        self.here.apply((from, to, kind));
    }

    /// [`Self::add`] for all of `to`, each another vertex.
    pub(crate) fn add_all(&mut self, from: NodeId, to: &[(NodeId, EdgeKind)]) {
        let stamped = self.here.from == Some(from);
        let Some(slot) = self.here.table.get(from.index()) else { return };
        let had = slot.len();
        if !stamped && had >= WIDE {
            return to.iter().for_each(|&(t, k)| self.add(from, t, k));
        }
        let find = |slot: &Slot, stamps: &[(NodeId, u32)], t: NodeId| match stamped {
            true => stamps.get(t.index()).filter(|s| s.0 == from).map(|s| s.1 as usize),
            false => slot[..had].iter().position(|e| e.0 == t),
        };
        let has =
            |&(t, k): &(NodeId, EdgeKind)| find(slot, &self.here.stamps, t).is_some_and(|i| slot[i].1 | k == slot[i].1);
        let Some(new) = to.iter().position(|e| !has(e)) else { return };
        // Past every target, so a stamp only writes.
        if let Some(last) = to.iter().map(|e| e.0).max().filter(|_| stamped) {
            let len = self.here.stamps.len().max(last.index() + 1);
            self.here.stamps.resize(len, (VERTEX, 0));
        }
        let Out { table, stamps, .. } = &mut self.here;
        let slot = &mut table[from.index()];
        slot.reserve(to.len() - new);
        for &(t, k) in &to[new..] {
            match find(slot, stamps, t) {
                Some(i) => slot[i].1 |= k,
                None => {
                    if stamped {
                        stamps[t.index()] = (from, slot.len() as u32);
                    }
                    slot.push((t, k));
                }
            }
        }
    }

    /// After a run joined the last one's end (`self`): where its edges (`new`) differ from the
    /// last run's at the same place (`at`), its own, plus what the last run added since. A
    /// vertex's edges are only added or given kinds, so that is the edge or the kind bits its
    /// end has and `at` had not.
    pub(crate) fn splice(&mut self, new: &Edges, at: &Edges) {
        let (n, a) = (new.table(), at.table());
        let changed = n.differing(a, |x, y| x == y);
        if changed.is_empty() {
            return;
        }
        let out = &mut self.here;
        for i in changed {
            let (Some(mine), Some(was), Some(end)) = (n.get(i), a.get(i), out.table.get(i)) else { continue };
            let mut slot = mine.clone();
            for &(to, kind) in end {
                let had = was.iter().find(|(t, _)| *t == to).map_or(0, |(_, k)| k.0);
                let added = EdgeKind(kind.0 & !had);
                if added == EdgeKind::default() {
                    continue;
                }
                match slot.iter_mut().find(|(t, _)| *t == to) {
                    Some((_, k)) => *k |= added,
                    None => slot.push((to, added)),
                }
            }
            out.table[i] = slot;
            out.wide.remove(&NodeId::at(i));
            (out.from, out.stamps) = (None, Vec::new());
        }
    }

    /// The table as every write so far left it.
    pub(crate) fn table(&self) -> &Table {
        &self.here.table
    }
}

/// A copy starts without the index of wide vertices: rebuilt per vertex when written next.
impl Clone for Edges {
    fn clone(&self) -> Self {
        Edges { here: Out { table: self.here.table.clone(), ..Out::default() } }
    }
}

impl PartialEq for Edges {
    fn eq(&self, other: &Self) -> bool {
        self.table() == other.table()
    }
}

/// Stored as the slots, then the index as an empty map: rebuilt on demand, so a graph's bytes
/// do not depend on which vertices were written since a copy.
#[derive(serde::Serialize)]
struct Stored<'a>(#[serde(with = "crate::fixed::flat")] &'a Table, Wide);
#[derive(serde::Deserialize)]
struct Read(#[serde(with = "crate::fixed::flat")] Table, #[allow(dead_code)] Wide);
/// An empty map's bytes.
type Wide = Vec<()>;

impl serde::Serialize for Edges {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        Stored(self.table(), Wide::default()).serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for Edges {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let Read(table, _) = serde::Deserialize::deserialize(d)?;
        Ok(Edges { here: Out { table, ..Out::default() } })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Intuition: a rerun that joins the last run's end keeps its own edges up to there and
    /// what the last run's rest added. Here the last run read `1` at the meeting point, this run
    /// reads `2` instead (a build file read anew), and the rest then added `3` and a kind to `1`'s
    /// edge. Bug pinned: a rerun whose edges differed from the last run's was refused ("graph")
    /// and ran the whole preamble again; taking the end's edges whole would keep the last run's `1`.
    #[test]
    fn a_splice_keeps_this_runs_edges_and_what_the_rest_added() {
        let (r, x) = (EdgeKind::READS, EdgeKind::EXPANDS);
        let graph = |edges: &[(u32, u32, EdgeKind)]| {
            let mut e = Edges::default();
            (0..4).for_each(|_| e.push_vertex());
            edges.iter().for_each(|&(f, t, k)| e.add(NodeId(f), NodeId(t), k));
            e
        };
        let (at, new) = (graph(&[(0, 1, r)]), graph(&[(0, 2, r)]));
        let mut end = graph(&[(0, 1, r), (0, 1, x), (0, 3, x), (2, 3, r)]);
        end.splice(&new, &at);
        assert!(end == graph(&[(0, 2, r), (0, 1, x), (0, 3, x), (2, 3, r)]));
    }

    /// Intuition: edges of the call being read for are found by a stamp on their target, others
    /// by a look through the slot or its index. The three must add alike, however often the call
    /// being read for changes, past the width an index begins at, and after a splice replaced
    /// slots. Bug pinned: a stamp left by an earlier stretch that names an edge no longer there
    /// loses the edge or gives its kind to another.
    #[test]
    fn stamped_edges_are_the_ones_looked_up() {
        const VERTICES: u32 = 3 * WIDE as u32;
        let fill = |begins: bool| {
            let mut e = Edges::default();
            (0..VERTICES).for_each(|_| e.push_vertex());
            let at = e.clone();
            let mut x = 1u32;
            for i in 0..40 * VERTICES {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let from = NodeId(i / 50 % 4);
                if begins {
                    e.begin(from);
                }
                e.add(from, NodeId(x >> 16 & 63 | x >> 20 & 1), EdgeKind(1 << (x >> 28 & 3)));
                // To a vertex not made yet, as a stored package's edges are read.
                e.add(NodeId(x >> 8 & 3), NodeId(VERTICES + i % 5), EdgeKind::READS);
                if i == 500 {
                    e.splice(&at, &e.clone());
                }
            }
            e
        };
        assert!(fill(true) == fill(false));
    }
}
