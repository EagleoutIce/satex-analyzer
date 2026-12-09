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

/// A table and the index of its wide vertices. A copy starts without the index: it is
/// rebuilt per vertex when that vertex is written next.
#[derive(Default)]
struct Out {
    table: Table,
    wide: LookupMap<NodeId, LookupMap<NodeId, u32>>,
}

impl Out {
    /// Adds the edge, or its kind to the edge already there. Only a new edge or kind unshares
    /// the vertex's chunk.
    fn apply(&mut self, (from, to, kind): Item) {
        if from == VERTEX {
            return self.table.push(Vec::new());
        }
        let Some(slot) = self.table.get(from.index()) else { return };
        let (len, at) = match slot.len() < WIDE {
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
                if let Some(index) = self.wide.get_mut(&NodeId::at(from)) {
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

    pub(crate) fn add(&mut self, from: NodeId, to: NodeId, kind: EdgeKind) {
        self.here.apply((from, to, kind));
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
}
