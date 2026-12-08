//! The graph's outgoing edges, kept here or by one worker thread (`edge_worker` in `satex.yaml`).
//!
//! A run writes edges all the time but reads them only when it compares or stores a graph,
//! and after the run. So the writes can go to a thread of their own, in batches. One worker
//! keeps the tables of every graph of the process, each under its own id. A copy of a graph
//! is one message: the worker copies the table, whose `Arc` chunks the copy shares. A read
//! sends the batch first and waits for the table as every write before it left it, so no
//! reader sees a stale table.

use std::cell::{Cell, OnceCell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, mpsc};

use super::EdgeKind;
use crate::engine::env::NodeId;
use crate::fixed::{Chunked, LookupMap, SharedMap};

type Slot = Vec<(NodeId, EdgeKind)>;
/// Outgoing edges indexed by source vertex. `Arc` chunks: the worker and the run share them.
pub(crate) type Table = Chunked<Slot, Arc<Vec<Slot>>>;
/// An edge, or a new vertex's empty slot (`from` is [`VERTEX`]).
type Item = (NodeId, NodeId, EdgeKind);
const VERTEX: NodeId = NodeId(u32::MAX);
/// A vertex with this many targets gets an index of them: a call that runs a long loop
/// reaches every vertex the loop makes, and finding an edge by scanning would be quadratic.
const WIDE: usize = 32;
/// Items sent to the worker at once, and batches the channel holds before the run waits.
const BATCH: usize = 4096;
const QUEUE: usize = 8;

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

thread_local! {
    /// Whether graphs written on this thread give their edges to the worker (`edge_worker`).
    static ON: Cell<bool> = const { Cell::new(false) };
}

/// Graphs written on this thread from now on use the worker, or not.
pub(crate) fn use_worker(on: bool) {
    ON.set(on);
}

enum Msg {
    Items(u64, Vec<Item>),
    /// A table that was kept here goes to the worker.
    Adopt(u64, Table),
    /// Table `.1` starts as a copy of `.0`.
    Copy(u64, u64),
    /// The table as it stands; `true` also takes it from the worker. `None`: the worker
    /// does not know the id.
    Read(u64, bool, mpsc::SyncSender<Option<Table>>),
    Drop(u64),
}

/// The worker's queue, or `None` when its thread could not start.
fn worker() -> Option<&'static mpsc::SyncSender<Msg>> {
    static SEND: OnceLock<Option<mpsc::SyncSender<Msg>>> = OnceLock::new();
    SEND.get_or_init(|| {
        let (send, take) = mpsc::sync_channel::<Msg>(QUEUE);
        std::thread::Builder::new().name("satex-edges".into()).spawn(move || serve(take)).ok().map(|_| send)
    })
    .as_ref()
}

fn serve(take: mpsc::Receiver<Msg>) {
    let mut all: LookupMap<u64, Out> = LookupMap::default();
    while let Ok(msg) = take.recv() {
        match msg {
            Msg::Items(id, items) => {
                if let Some(out) = all.get_mut(&id) {
                    items.into_iter().for_each(|item| out.apply(item));
                }
            }
            Msg::Adopt(id, table) => {
                all.insert(id, Out { table, ..Out::default() });
            }
            Msg::Copy(from, to) => {
                if let Some(table) = all.get(&from).map(|o| o.table.clone()) {
                    all.insert(to, Out { table, ..Out::default() });
                }
            }
            Msg::Read(id, take, give) => {
                let table = match take {
                    true => all.remove(&id).map(|o| o.table),
                    false => all.get(&id).map(|o| o.table.clone()),
                };
                let _ = give.send(table);
            }
            Msg::Drop(id) => {
                all.remove(&id);
            }
        }
    }
}

/// Set once the worker stopped answering: the graphs it held miss edges from then on.
static LOST: AtomicBool = AtomicBool::new(false);

/// Whether a graph missed edges because the worker stopped.
pub(crate) fn lost() -> bool {
    LOST.load(Ordering::Relaxed)
}

/// Says once that the worker stopped; returns an empty table in place of the lost one.
fn stopped() -> Table {
    if !LOST.swap(true, Ordering::Relaxed) {
        crate::util::progress::note!("satex: the edge worker stopped: the dependency graph misses edges");
    }
    Table::default()
}

/// A table the worker keeps.
struct Remote {
    id: u64,
    batch: RefCell<Vec<Item>>,
    /// The table as the last read found it: unset by every write.
    read: OnceCell<Table>,
}

impl Remote {
    fn new(send: impl FnOnce(u64) -> Msg) -> Option<Remote> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        worker()?.send(send(id)).ok()?;
        Some(Remote { id, batch: RefCell::new(Vec::new()), read: OnceCell::new() })
    }

    fn send(msg: Msg) {
        if worker().is_none_or(|w| w.send(msg).is_err()) {
            stopped();
        }
    }

    fn flush(&self) {
        let batch = std::mem::take(&mut *self.batch.borrow_mut());
        if !batch.is_empty() {
            Remote::send(Msg::Items(self.id, batch));
        }
    }

    fn item(&mut self, item: Item) {
        self.read.take();
        let batch = self.batch.get_mut();
        batch.push(item);
        if batch.len() >= BATCH {
            self.flush();
        }
    }

    /// The table after every item sent: a blocking round trip.
    fn fetch(&self, take: bool) -> Table {
        self.flush();
        let (give, back) = mpsc::sync_channel(1);
        Remote::send(Msg::Read(self.id, take, give));
        back.recv().ok().flatten().unwrap_or_else(stopped)
    }

    fn table(&self) -> &Table {
        self.read.get_or_init(|| self.fetch(false))
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        if let Some(w) = worker() {
            let _ = w.send(Msg::Drop(self.id));
        }
    }
}

/// The edges: here, or with the worker.
#[derive(Default)]
pub(crate) struct Edges {
    here: Out,
    remote: Option<Remote>,
    /// Taken back at the run's end ([`Edges::sync`]): later writes stay here, read at once.
    sealed: bool,
}

impl Edges {
    fn write(&mut self, item: Item) {
        if self.remote.is_none() && !self.sealed && ON.get() {
            let table = std::mem::take(&mut self.here.table);
            let shared = table.clone();
            match Remote::new(|id| Msg::Adopt(id, shared)) {
                Some(r) => (self.remote, self.here) = (Some(r), Out::default()),
                None => self.here.table = table,
            }
        }
        match &mut self.remote {
            Some(r) => r.item(item),
            None => self.here.apply(item),
        }
    }

    pub(crate) fn push_vertex(&mut self) {
        self.write((VERTEX, NodeId(0), EdgeKind::default()));
    }

    pub(crate) fn add(&mut self, from: NodeId, to: NodeId, kind: EdgeKind) {
        self.write((from, to, kind));
    }

    /// Takes the table back from the worker: what reads and writes after the run does so here.
    pub(crate) fn sync(&mut self) {
        self.sealed = true;
        if let Some(r) = self.remote.take() {
            self.here.table = r.fetch(true);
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
        self.sync();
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
        match &self.remote {
            Some(r) => r.table(),
            None => &self.here.table,
        }
    }
}

impl Clone for Edges {
    fn clone(&self) -> Self {
        let sealed = self.sealed;
        let Some(r) = &self.remote else {
            return Edges { here: Out { table: self.here.table.clone(), ..Out::default() }, remote: None, sealed };
        };
        r.flush();
        match Remote::new(|id| Msg::Copy(r.id, id)) {
            Some(copy) => {
                if let Some(t) = r.read.get() {
                    let _ = copy.read.set(t.clone());
                }
                Edges { remote: Some(copy), sealed, ..Edges::default() }
            }
            None => Edges { here: Out { table: stopped(), ..Out::default() }, remote: None, sealed },
        }
    }
}

impl PartialEq for Edges {
    fn eq(&self, other: &Self) -> bool {
        self.table() == other.table()
    }
}

/// Stored as `out` (the slots) then `wide` were before. The index is rebuilt on demand:
/// stored empty, so a graph's bytes do not depend on where its edges were kept.
#[derive(serde::Serialize)]
struct Stored<'a>(#[serde(with = "crate::fixed::flat")] &'a Table, Wide);
#[derive(serde::Deserialize)]
struct Read(#[serde(with = "crate::fixed::flat")] Table, #[allow(dead_code)] Wide);
type Wide = SharedMap<NodeId, std::rc::Rc<LookupMap<NodeId, u32>>>;

impl serde::Serialize for Edges {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        Stored(self.table(), Wide::default()).serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for Edges {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let Read(table, _) = serde::Deserialize::deserialize(d)?;
        Ok(Edges { here: Out { table, ..Out::default() }, ..Edges::default() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Edges kept here and by the worker end in the same table, copies taken mid-way (and
    /// written after) see exactly the writes before them, and the table survives postcard.
    /// A read that skipped the unsent batch, or a copy made before it, would differ here.
    #[test]
    fn a_worker_keeps_what_the_run_keeps() {
        let writes = |on: bool| {
            use_worker(on);
            let mut e = Edges::default();
            let mut copies = Vec::new();
            for v in 0..200u32 {
                e.push_vertex();
                for t in 0..v {
                    e.add(NodeId(v), NodeId((t * 7) % (v + 1)), EdgeKind(1 << (t % 3)));
                }
                if v % 50 == 0 {
                    let mut copy = e.clone();
                    copy.add(NodeId(v), NodeId(0), EdgeKind(8));
                    copies.push(copy);
                }
            }
            assert_eq!(e.remote.is_some(), on && worker().is_some());
            copies.push(e);
            copies
        };
        let (here, there) = (writes(false), writes(true));
        use_worker(false);
        assert!(here == there);
        let bytes = |e: &[Edges]| postcard::to_allocvec(e).expect("encodes");
        assert_eq!(bytes(&here), bytes(&there));
        let back: Vec<Edges> = postcard::from_bytes(&bytes(&there)).expect("decodes");
        assert!(back == here);
        let mut last = there.into_iter().last().expect("kept");
        last.sync();
        assert!(last.remote.is_none() && last.table() == here.last().expect("kept").table());
    }

    /// Intuition: a rerun that joins the last run's end keeps its own edges up to there and
    /// what the last run's rest added. Here the last run read `1` at the meeting point, this run
    /// reads `2` instead (a build file read anew), and the rest then added `3` and a kind to `1`'s
    /// edge. Bug pinned: a rerun whose edges differed from the last run's was refused ("graph")
    /// and ran the whole preamble again; taking the end's edges whole would keep the last run's `1`.
    #[test]
    fn a_splice_keeps_this_runs_edges_and_what_the_rest_added() {
        use_worker(false);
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
