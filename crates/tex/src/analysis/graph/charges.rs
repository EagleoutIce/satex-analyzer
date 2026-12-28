//! The edges a recorded call's run makes, so that a kept effect makes them again.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{ControlDep, DependencyGraph, EdgeKind, Vertex, VertexTag, charges};
use crate::engine::env::{Made, NodeId};
use crate::engine::tex::{Span, Sym};

const CALLER: NodeId = NodeId(u32::MAX);

const OWN: NodeId = NodeId(u32::MAX - 1);

/// The call the run's own was made in, if another: a global assignment at the run's end is its
/// effect.
const OUTER: NodeId = NodeId(u32::MAX - 2);

type Charge = (NodeId, NodeId, EdgeKind);

#[derive(Debug, Clone, PartialEq)]
enum Found {
    Few([Made; 2], u8),
    Many(Rc<[Made]>),
}

impl Found {
    fn new(defs: &[Made]) -> Found {
        let mut few = [Made::new(NodeId(0), None); 2];
        match few.get_mut(..defs.len()) {
            Some(to) => {
                to.copy_from_slice(defs);
                Found::Few(few, defs.len() as u8)
            }
            None => Found::Many(defs.into()),
        }
    }

    fn all(&self) -> &[Made] {
        match self {
            Found::Few(few, n) => &few[..usize::from(*n)],
            Found::Many(defs) => defs,
        }
    }
}

type Link = (NodeId, Sym, EdgeKind, u64, Found);

type Reading = Rc<Vec<(u64, Found)>>;

type Reads = (Rc<Names>, usize, Reading);

#[derive(Debug)]
struct Names {
    links: Rc<[(NodeId, Sym, EdgeKind)]>,
    ends: Box<[u32]>,
}

impl Names {
    fn of(&self, i: usize) -> &[(NodeId, Sym, EdgeKind)] {
        let from = i.checked_sub(1).map_or(0, |i| self.ends[i]);
        &self.links[from as usize..self.ends[i] as usize]
    }
}

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct Edges {
    own: RefCell<Rc<[Charge]>>,
    place: Span,
    parts: Box<[Part]>,
    depth: u32,
    side: bool,
    #[serde(skip)]
    sorted: OnceCell<Sorted>,
    #[serde(skip)]
    charged: Cell<Turn>,
    #[serde(skip)]
    again: OnceCell<Option<Again>>,
}

#[derive(Debug)]
struct Sorted {
    /// Those hanging on no caller first, so a graph needs them once, then the others, then those of a vertex made at the caller's place ([`Edges::place`]).
    own: Rc<[Charge]>,
    ends: [u32; 2],
    spots: u64,
    rest: Option<Part>,
}

#[derive(Debug)]
struct Again {
    out: Box<[(NodeId, EdgeKind)]>,
    into: Box<[Charge]>,
    here: Box<[Charge]>,
}

const SHARED: usize = 8;

type Turn = (u64, u64, Span);

const DEEPEST: u32 = 24;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct Part(#[serde(with = "crate::fixed::shared")] Rc<Edges>);

impl Part {
    fn alike(&self, other: &Part, graph: &DependencyGraph) -> bool {
        let (a, b) = (&self.0, &other.0);
        let set = |e: &Edges| {
            let mut all = Vec::new();
            e.flat(&mut all);
            all.sort_unstable_by_key(|e| (e.0, e.1, e.2.0));
            all.dedup();
            all
        };
        let placed = || a.place == b.place && a.all_at(a.place) && b.all_at(b.place);
        Rc::ptr_eq(a, b) || set(a) == set(b) && (placed() || !a.any_here(graph) && !b.any_here(graph))
    }
}

fn spot(place: Span, at: Span) -> u64 {
    const LINE_BITS: u32 = 60;
    match at.file == place.file {
        true => 1 << (at.line % LINE_BITS),
        false => 1 << (LINE_BITS as usize + usize::from(at.file) % (u64::BITS - LINE_BITS) as usize),
    }
}

fn in_classes<T: Copy, const N: usize>(all: &[T], mut class: impl FnMut(&T) -> usize) -> (Vec<T>, [usize; N]) {
    let of: Vec<u8> = all.iter().map(|x| class(x) as u8).collect();
    let mut out = Vec::with_capacity(all.len());
    let ends = std::array::from_fn(|c| {
        out.extend(all.iter().zip(&of).filter(|(_, of)| usize::from(**of) == c).map(|(x, _)| *x));
        out.len()
    });
    (out, ends)
}

fn moved<T: FromIterator<Charge>>(edges: &[Charge], end: &mut dyn FnMut(NodeId) -> Option<NodeId>) -> Option<T> {
    edges.iter().map(|&(a, b, kind)| Some((end(a)?, end(b)?, kind))).collect()
}

impl Edges {
    fn new(own: Vec<Charge>, parts: Vec<Part>, place: Span) -> Edges {
        let depth = parts.iter().map(|p| p.0.depth + 1).max().unwrap_or(0);
        let side = |e: &Charge| e.1 == CALLER && e.2.intersects(EdgeKind::SIDE_EFFECT_ON_CALL);
        let side = own.iter().any(side) || parts.iter().any(|p| p.0.side);
        Edges { own: RefCell::new(own.into()), place, parts: parts.into(), depth, side, ..Edges::default() }
    }

    fn sorted(&self, graph: &DependencyGraph) -> &Sorted {
        self.sorted.get_or_init(|| {
            let place = self.place;
            let span = |v: NodeId| graph.vertex(v).filter(|_| v != CALLER).map(|v| v.span);
            let all = self.own.borrow().clone();
            let mut spots = [0, 0];
            let class = |e: &Charge| {
                let at = [span(e.0), span(e.1)];
                let away = || at.into_iter().flatten().filter(|at| *at != place);
                let other = usize::from(!away().any(|at| at.file == place.file));
                spots[other] = away().fold(spots[other], |all, at| all | spot(place, at));
                let hangs = match () {
                    () if at.contains(&Some(place)) => 2,
                    () if e.0 == CALLER || e.1 == CALLER => 1,
                    () => 0,
                };
                3 * other + hangs
            };
            let (by, ends): (_, [usize; 6]) = in_classes(&all, class);
            let apart = ends[2] > 0 && by.len() - ends[2] >= SHARED;
            let (own, ends, spot, rest) = if apart {
                let rest = Edges::new(by[ends[2]..].to_vec(), Vec::new(), place);
                let sorted = [ends[3] - ends[2], ends[4] - ends[2]].map(|n| n as u32);
                let sorted = Sorted { own: rest.own.borrow().clone(), ends: sorted, spots: spots[1], rest: None };
                let _ = rest.sorted.set(sorted);
                (Rc::from(&by[..ends[2]]), [ends[0], ends[1]], spots[0], Some(Part(Rc::new(rest))))
            } else {
                let rows = [0..ends[0], ends[2]..ends[3], ends[0]..ends[1], ends[3]..ends[4]];
                let rows = rows.into_iter().chain([ends[1]..ends[2], ends[4]..ends[5]]);
                let own: Rc<[Charge]> = rows.flat_map(|at| &by[at]).copied().collect();
                *self.own.borrow_mut() = own.clone();
                let first = ends[0] + ends[3] - ends[2];
                (own, [first, ends[1] + ends[4] - ends[2]], spots[0] | spots[1], None)
            };
            let ends = ends.map(|n| n as u32);
            let of = |p: &Part| if p.0.place.file == place.file { p.0.sorted(graph).spots } else { !0 };
            let spots = self.parts.iter().chain(&rest).fold(spot, |all, p| all | of(p));
            Sorted { own, ends, spots, rest }
        })
    }

    fn moved(&self, end: &mut dyn FnMut(NodeId) -> Option<NodeId>) -> Option<Edges> {
        let parts = self.parts.iter().map(|p| Some(Part(Rc::new(p.0.moved(end)?)))).collect::<Option<_>>()?;
        let (own, place, depth, side) =
            (RefCell::new(moved(&self.own.borrow(), end)?), self.place, self.depth, self.side);
        Some(Edges { own, place, parts, depth, side, ..Edges::default() })
    }

    fn all_at(&self, place: Span) -> bool {
        self.place == place && self.parts.iter().all(|p| p.0.all_at(place))
    }

    fn any_here(&self, graph: &DependencyGraph) -> bool {
        let here = |v: NodeId| graph.vertex(v).is_some_and(|v| v.span == self.place);
        self.own.borrow().iter().any(|e| here(e.0) || here(e.1)) || self.parts.iter().any(|p| p.0.any_here(graph))
    }

    fn hanging(&self, graph: &DependencyGraph, [here, into, out]: [&mut Vec<Charge>; 3]) {
        let sorted = self.sorted(graph);
        let [first, last] = sorted.ends.map(|n| n as usize);
        here.extend(&sorted.own[last..]);
        for e in &sorted.own[first..last] {
            if e.1 == CALLER {
                into.push(*e);
            } else {
                out.push(*e);
            }
        }
        let parts = self.parts.iter().chain(&sorted.rest);
        parts.for_each(|p| p.0.hanging(graph, [&mut *here, &mut *into, &mut *out]));
    }

    fn again(&self, graph: &DependencyGraph) -> Option<&Again> {
        let new = || {
            let mut all = <[Vec<Charge>; 3]>::default();
            self.hanging(graph, all.each_mut());
            let [here, into, out] = all.map(|mut edges| {
                edges.sort_unstable_by_key(|e| (e.0, e.1, e.2.0));
                edges.dedup();
                edges
            });
            let mut row: Vec<(NodeId, EdgeKind)> = Vec::with_capacity(out.len());
            for (_, to, kind) in out {
                let kind = EdgeKind(kind.0 & !EdgeKind::MENTION.0);
                match row.last_mut() {
                    Some(last) if last.0 == to => last.1 |= kind,
                    _ => row.push((to, kind)),
                }
            }
            Again { here: here.into(), into: into.into(), out: row.into() }
        };
        self.again.get_or_init(|| self.all_at(self.place).then(new)).as_ref()
    }

    fn flat(&self, into: &mut Vec<Charge>) {
        into.extend(&self.own.borrow()[..]);
        self.parts.iter().for_each(|p| p.0.flat(into));
    }
}

#[derive(Debug, Default, Clone)]
struct LastRead(Turn, Reading);

#[derive(Debug, Clone)]
struct Heads {
    names: Rc<Names>,
    hang: [usize; 2],
    makers: Rc<[(NodeId, u32)]>,
    here: u32,
    spots: u64,
}

#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct CallEdges {
    /// The names read before written: a replay reads the definitions in force at its own place (equal values are not one definition).
    links: RefCell<Rc<[(NodeId, Sym, EdgeKind)]>>,
    makers: RefCell<Rc<[(NodeId, u32)]>>,
    #[serde(skip)]
    sorted: OnceCell<Heads>,
    edges: Part,
    mine: Box<[Charge]>,
    one: [bool; 2],
    #[serde(skip)]
    found: RefCell<LastRead>,
}

impl CallEdges {
    pub fn alike(&self, other: &CallEdges, graph: &DependencyGraph) -> bool {
        let links = |e: &CallEdges| {
            let mut all = e.links.borrow().to_vec();
            all.sort_unstable_by_key(|l| (l.0, l.1, l.2.0));
            all.dedup();
            all
        };
        let makers = |e: &CallEdges| {
            let mut all = std::collections::BTreeMap::new();
            e.makers.borrow().iter().for_each(|m| *all.entry(m.0).or_insert(0u64) += u64::from(m.1));
            all
        };
        (self.links == other.links || links(self) == links(other))
            && (self.makers == other.makers || makers(self) == makers(other))
            && (&self.mine, self.one) == (&other.mine, other.one)
            && (self.edges.0.place == other.edges.0.place || !self.any_here(graph) && !other.any_here(graph))
            && self.edges.alike(&other.edges, graph)
    }

    fn any_here(&self, graph: &DependencyGraph) -> bool {
        let here = |v: NodeId| graph.vertex(v).is_some_and(|v| v.span == self.edges.0.place);
        self.links.borrow().iter().any(|l| here(l.0)) || self.makers.borrow().iter().any(|m| here(m.0))
    }

    pub fn bytes(&self) -> usize {
        let edges = &self.edges.0;
        size_of_val(&self.links.borrow()[..])
            + size_of_val(&self.makers.borrow()[..])
            + size_of::<Edges>()
            + size_of_val(&self.mine[..])
            + size_of_val(&edges.own.borrow()[..])
            + size_of_val(&edges.parts[..])
    }

    pub fn fits(&self, one: [bool; 2]) -> bool {
        !self.edges.0.side || self.one == one
    }

    pub fn moved(&self, mut at: impl FnMut(NodeId) -> Option<NodeId>) -> Option<CallEdges> {
        let mut end = |v: NodeId| if v >= OUTER { Some(v) } else { at(v) };
        let edges = self.edges.0.moved(&mut end)?;
        let mine = moved(&self.mine, &mut end)?;
        let links =
            self.links.borrow().iter().map(|&(v, name, kind)| Some((end(v)?, name, kind))).collect::<Option<_>>()?;
        let makers = self.makers.borrow().iter().map(|&(d, n)| Some((at(d)?, n))).collect::<Option<_>>()?;
        let (edges, one) = (Part(Rc::new(edges)), self.one);
        let (links, makers) = (RefCell::new(links), RefCell::new(makers));
        Some(CallEdges { links, makers, edges, mine, one, ..CallEdges::default() })
    }

    fn sorted(&self, graph: &DependencyGraph) -> &Heads {
        self.sorted.get_or_init(|| {
            let place = self.edges.0.place;
            let span = |v: NodeId| graph.vertex(v).map(|v| v.span);
            let (makers, [here, _]) = in_classes(&self.makers.borrow(), |m| usize::from(span(m.0) == Some(place)));
            let (mut links, [first, last, _]) = in_classes(&self.links.borrow(), |l| match span(l.0) {
                Some(at) if at.file != place.file => 0,
                Some(at) if at != place => 1,
                _ => 2,
            });
            let mut ends = Vec::new();
            let hang = [0..first, first..last, last..links.len()].map(|class| {
                let start = class.start;
                links[class.clone()].sort_unstable_by_key(|l| (l.1, l.0, l.2.0));
                let rows = links[class].chunk_by(|a, b| a.1 == b.1);
                ends.extend(rows.scan(start, |at, row| {
                    *at += row.len();
                    Some(*at as u32)
                }));
                ends.len()
            });
            let held = links.iter().map(|l| l.0).chain(makers.iter().map(|m| m.0));
            let spots = held.filter_map(span).filter(|at| *at != place).fold(0, |all, at| all | spot(place, at));
            let names = Rc::new(Names { links: links.into(), ends: ends.into() });
            let heads = Heads { names, hang: [hang[0], hang[1]], makers: makers.into(), here: here as u32, spots };
            *self.links.borrow_mut() = heads.names.links.clone();
            *self.makers.borrow_mut() = heads.makers.clone();
            heads
        })
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct LogMark {
    graph: u64,
    record: u64,
    at: [usize; 5],
}

const LATELY: usize = 1 << 10;

#[derive(Debug)]
pub struct CallLog {
    on: bool,
    graph: u64,
    pub turn: u64,
    opened: u64,
    inner: LogMark,
    edges: Vec<(NodeId, NodeId, EdgeKind)>,
    links: Vec<Link>,
    makers: Vec<(NodeId, u32)>,
    parts: Vec<Part>,
    reads: Vec<Reads>,
    lately: [Vec<u32>; 3],
}

impl Default for CallLog {
    fn default() -> CallLog {
        static GRAPHS: AtomicU64 = AtomicU64::new(1);
        CallLog {
            on: false,
            graph: GRAPHS.fetch_add(1, Ordering::Relaxed),
            turn: 0,
            opened: 0,
            inner: LogMark::default(),
            edges: Vec::new(),
            links: Vec::new(),
            makers: Vec::new(),
            parts: Vec::new(),
            reads: Vec::new(),
            lately: Default::default(),
        }
    }
}

impl Clone for CallLog {
    fn clone(&self) -> CallLog {
        CallLog::default()
    }
}

impl PartialEq for CallLog {
    fn eq(&self, _: &CallLog) -> bool {
        true
    }
}

fn logged<'a, T>(
    log: &'a mut Vec<T>,
    lately: &mut Vec<u32>,
    key: [u32; 3],
    floor: usize,
    alike: impl Fn(&T) -> bool,
    x: impl FnOnce() -> T,
) -> &'a mut T {
    lately.resize(LATELY, 0);
    let h = key.iter().fold(0u32, |h, k| (h ^ k).wrapping_mul(0x9E37_79B1).rotate_left(15));
    let slot = &mut lately[h as usize % LATELY];
    let mut at = *slot as usize;
    if at < floor || !log.get(at).is_some_and(alike) {
        at = log.len();
        *slot = at as u32;
        log.push(x());
    }
    &mut log[at]
}

impl CallLog {
    pub fn record(&self) -> Option<u64> {
        self.on.then_some(self.inner.record)
    }

    pub fn open(&mut self) -> LogMark {
        self.on = true;
        self.opened += 1;
        let at = [self.edges.len(), self.links.len(), self.makers.len(), self.parts.len(), self.reads.len()];
        self.inner = LogMark { graph: self.graph, record: self.opened, at };
        self.inner
    }

    pub fn back_to(&mut self, mark: LogMark) {
        if mark.graph == self.graph {
            self.inner = mark;
        }
    }

    pub fn pause(&mut self, off: bool) {
        self.on = !off;
    }

    pub fn close(&mut self) {
        self.on = false;
        self.edges.clear();
        self.links.clear();
        self.makers.clear();
        self.parts.clear();
        self.reads.clear();
    }

    pub fn edge(&mut self, from: NodeId, to: NodeId, kind: EdgeKind) {
        if self.on {
            let x = (from, to, kind);
            logged(
                &mut self.edges,
                &mut self.lately[0],
                [from.0, to.0, u32::from(kind.0)],
                self.inner.at[0],
                |e| *e == x,
                || x,
            );
        }
    }

    pub fn link(&mut self, from: NodeId, name: Sym, kind: EdgeKind, written: u64, defs: &[Made]) {
        let alike = |l: &Link| (l.0, l.1, l.2, l.3) == (from, name, kind, written) && l.4.all() == defs;
        let new = || (from, name, kind, written, Found::new(defs));
        logged(&mut self.links, &mut self.lately[1], [from.0, name.0, u32::from(kind.0)], self.inner.at[1], alike, new);
    }

    pub fn maker(&mut self, def: NodeId, times: u32) {
        if self.on {
            let new = || (def, 0);
            let made =
                logged(&mut self.makers, &mut self.lately[2], [def.0, 0, 0], self.inner.at[2], |m| m.0 == def, new);
            made.1 = made.1.saturating_add(times);
        }
    }

    fn read(&mut self, reads: Reads) {
        let open = &self.reads[self.inner.at[4].min(self.reads.len())..];
        let same = |r: &Reads| Rc::ptr_eq(&r.0, &reads.0) && Rc::ptr_eq(&r.2, &reads.2);
        if self.on && reads.1 > 0 && !open.iter().rev().take(8).any(same) {
            self.reads.push(reads);
        }
    }

    fn part(&mut self, part: &Part) {
        let open = &self.parts[self.inner.at[3].min(self.parts.len())..];
        let empty = part.0.own.borrow().is_empty() && part.0.parts.is_empty();
        if self.on && !empty && !open.iter().rev().take(8).any(|p| Rc::ptr_eq(&p.0, &part.0)) {
            self.parts.push(part.clone());
        }
    }

    pub fn since(
        &mut self,
        mark: LogMark,
        reader: Option<NodeId>,
        began: u64,
        calls: [Option<NodeId>; 2],
        place: Span,
    ) -> Option<CallEdges> {
        let LogMark { graph: of, at: [edge, link, maker, part, read], .. } = mark;
        if !self.on || of != self.graph {
            return None;
        }
        let [call, outer] = calls;
        let [is_reader, is_call, is_outer] = [reader, call, outer].map(|v| v.unwrap_or(CALLER));
        let end = |v: NodeId| match v {
            v if v == is_reader => CALLER,
            v if v == is_call => OWN,
            v if v == is_outer => OUTER,
            _ => v,
        };
        let one = calls.map(|c| c.is_some() && c == reader);
        let mut edges: Vec<Charge> = self.edges.get(edge..)?.iter().map(|&(a, b, k)| (end(a), end(b), k)).collect();
        let mut parts = self.parts.get(part..)?.to_vec();
        let (own, reads) = (self.links.get(link..)?, self.reads.get(read..)?);
        let many = |(names, n, _): &Reads| n.checked_sub(1).map_or(0, |i| names.ends[i] as usize);
        let mut links = Vec::with_capacity(own.len() + reads.iter().map(many).sum::<usize>());
        // What a run reads of its own is its own. Where its write may not have reached the name, or it gave the name back,
        // the read finds what the name has at the replay.
        let mut own_of = |from: NodeId, defs: &Found, kind: EdgeKind| {
            let mine = |d: &&Made| d.by().is_none_or(|by| [is_reader, is_call].contains(&by));
            edges.extend(defs.all().iter().filter(mine).map(|d| (end(from), end(d.site), kind)));
            !defs.all().iter().all(|d| mine(&d))
        };
        for &(from, name, kind, written, ref defs) in own {
            if written <= began || own_of(from, defs, kind) {
                links.push((end(from), name, kind));
            }
        }
        for (names, n, found) in reads {
            for (i, (written, defs)) in found[..*n].iter().enumerate() {
                let row = names.of(i).iter();
                let here = row.filter(|l| *written <= began || own_of(l.0, defs, l.2));
                links.extend(here.map(|l| (end(l.0), l.1, l.2)));
            }
        }
        let deep = |p: &Part| p.0.depth >= DEEPEST;
        if parts.iter().any(|p| deep(p) && !p.0.all_at(place)) {
            return None;
        }
        parts.iter().filter(|p| deep(p)).for_each(|p| p.0.flat(&mut edges));
        parts.retain(|p| !deep(p));
        let makers = self.makers.get(maker..)?;
        let mine: Box<[Charge]> =
            edges.extract_if(.., |e| [e.0, e.1].iter().any(|v| [OWN, OUTER].contains(v))).collect();
        let edges = Part(Rc::new(Edges::new(edges, parts, place)));
        edges.0.charged.set((self.graph, self.turn, place));
        if self.edges.len() - edge >= SHARED {
            self.edges.truncate(edge);
            let raw = |v: NodeId| match v {
                CALLER => reader.unwrap_or(v),
                OWN => call.unwrap_or(v),
                OUTER => outer.unwrap_or(v),
                _ => v,
            };
            self.edges.extend(mine.iter().map(|e| (raw(e.0), raw(e.1), e.2)));
            self.parts.truncate(part);
            self.parts.push(edges.clone());
        }
        let (links, makers) = (RefCell::new(links.into()), RefCell::new(makers.into()));
        Some(CallEdges { links, makers, edges, mine, one, ..CallEdges::default() })
    }
}

impl DependencyGraph {
    pub fn charge_again<'e>(
        &mut self,
        kept: &CallEdges,
        call: NodeId,
        cds: &[ControlDep],
        moved: Arrived,
        defs: impl Fn(Sym) -> (&'e [Made], u64),
    ) {
        if self.vertices_only {
            return;
        }
        let to = self.stands(kept, call, cds, moved);
        let mut calls = Vec::new();
        let unmade = self.link_again(kept, &to, defs, &mut calls);
        let heads = kept.sorted(self);
        for (i, &(def, times)) in heads.makers.iter().enumerate() {
            let Some(reader) = to.reader else { break };
            let stays = i < heads.here as usize && heads.spots & to.mask == 0;
            let def = if stays { def } else { self.there(def, &to) };
            self.made_by_times(def, reader, times);
        }
        self.charge_part(&kept.edges, &to, &unmade, true);
        if let Some(reader) = to.reader {
            self.edges.add_all(reader, &calls);
        }
        for &(a, b, kind) in kept.mine.iter() {
            let (a, b) = (self.there(a, &to), self.there(b, &to));
            self.edge_as(a, b, kind, true);
        }
    }

    fn link_again<'e>(
        &mut self,
        kept: &CallEdges,
        to: &There,
        defs: impl Fn(Sym) -> (&'e [Made], u64),
        calls: &mut Vec<(NodeId, EdgeKind)>,
    ) -> Vec<NodeId> {
        let mut unmade = Vec::new();
        let heads = kept.sorted(self);
        let now = (self.calls.graph, self.calls.turn, to.moved.place);
        let mut found = kept.found.borrow_mut();
        let last = std::mem::replace(&mut found.0, now);
        let names = &heads.names;
        let known = last.0 == now.0 && found.1.len() == names.ends.len();
        let log = self.calls.record().is_some();
        let moves = heads.spots & to.mask != 0;
        if !known {
            found.1 = Rc::default();
        }
        let stay = match moves {
            false => heads.hang[1],
            true if to.mask >> 60 == 0 => heads.hang[0],
            true => 0,
        };
        for i in 0..names.ends.len() {
            let row = names.of(i);
            let (defs, written) = defs(row[0].1);
            let hangs = i >= stay;
            if defs.is_empty() {
                let used = |v: &NodeId| self.vertices.get(v.index()).is_some_and(|v| v.tag == VertexTag::Use);
                unmade.extend(row.iter().map(|l| l.0).filter(used));
            }
            let moves = moves && hangs;
            let same = known && !moves && found.1[i].1.all() == defs;
            let met = same && last == now && found.1[i].0 == written;
            if same && log && found.1[i].0 != written {
                Rc::make_mut(&mut found.1)[i].0 = written;
            }
            let there = same && (last == now || !hangs);
            for &(from, name, kind) in row.iter().filter(|_| !there || !met && to.reader.is_none() || log && hangs) {
                let from = if hangs { self.there(from, to) } else { from };
                if log && hangs {
                    self.calls.link(from, name, kind, written, defs);
                }
                match there {
                    false => defs.iter().for_each(|&d| self.read_as(from, d, kind, false)),
                    true if !met && to.reader.is_none() && charges(kind) => {
                        defs.iter().for_each(|&d| self.charge_maker(from, d));
                    }
                    true => {}
                }
            }
            if there {
                if let Some(reader) = to.reader.filter(|_| !met && row.iter().any(|l| charges(l.2))) {
                    self.charge_makers(reader, defs, calls);
                }
                continue;
            }
            let here = (written, if moves { Found::new(&[]) } else { Found::new(defs) });
            let found = Rc::make_mut(&mut found.1);
            match known {
                true => found[i] = here,
                false => found.push(here),
            }
        }
        if log {
            self.calls.read((names.clone(), stay, found.1.clone()));
        }
        unmade
    }

    fn charge_makers(&mut self, reader: NodeId, defs: &[Made], calls: &mut Vec<(NodeId, EdgeKind)>) {
        for &def in defs {
            let Some(call) = def.by() else { continue };
            if call != reader && !calls.iter().rev().any(|c| c.0 == call) {
                self.log_edge(reader, call, EdgeKind::SIDE_EFFECT_ON_CALL);
                calls.push((call, EdgeKind::SIDE_EFFECT_ON_CALL));
            }
        }
    }

    pub fn def_there(&mut self, kept: &CallEdges, def: Made, call: NodeId, cds: &[ControlDep], moved: Arrived) -> Made {
        let heads = kept.sorted(self);
        let from = if !moved.was.is_empty() { 0 } else { heads.here as usize };
        let site = match heads.makers[from..].iter().any(|m| m.0 == def.site) {
            true => self.there(def.site, &self.stands(kept, call, cds, moved)),
            false => def.site,
        };
        def.again(site, self.reader)
    }

    fn stands<'a>(&self, kept: &CallEdges, own: NodeId, cds: &'a [ControlDep], moved: Arrived<'a>) -> There<'a> {
        let call = self.reader.unwrap_or(own);
        There { own, call, reader: self.reader, was: Span::default(), cds, moved, mask: 0 }.of(&kept.edges.0)
    }

    fn there(&mut self, v: NodeId, to: &There) -> NodeId {
        match v {
            CALLER => return to.call,
            OWN => return to.own,
            OUTER => return to.moved.outer,
            _ => {}
        }
        let site = &self.vertices[v.index()];
        let at = match site.span == to.was && to.was != Span::default() {
            true => to.moved.place,
            false if to.mask == 0 => site.span,
            false => (to.moved.at)(site.span),
        };
        if at == site.span {
            return v;
        }
        if let Some(v) = self.find(at, site.name, site.tag) {
            return v;
        }
        let Vertex { tag, name, key, within, .. } = site.clone();
        let within = match within {
            Some(w) if w != v => Some(self.there(w, to)),
            w => w,
        };
        self.push_site(tag, name, key, at, within, to.cds)
    }

    fn charge_part(&mut self, part: &Part, to: &There, unmade: &[NodeId], log: bool) {
        let to = &to.of(&part.0);
        let moves = to.mask != 0 && part.0.sorted(self).spots & to.mask != 0;
        if log && !moves {
            self.calls.part(part);
        }
        let (part, now) = (&part.0, (self.calls.graph, self.calls.turn, to.moved.place));
        let last = if moves { Turn::default() } else { part.charged.replace(now) };
        if last == now {
            return;
        }
        let sorted = part.sorted(self);
        let known = last.0 == now.0;
        if known
            && to.reader.is_some()
            && let Some(again) = part.again(self)
            && unmade.iter().all(|v| !again.out.iter().any(|e| e.0 == *v))
        {
            self.edges.add_all(to.call, &again.out);
            for &(a, _, kind) in &again.into {
                self.edges.add(a, to.call, EdgeKind(kind.0 & !EdgeKind::MENTION.0));
            }
            for &(a, b, kind) in again.here.iter().filter(|e| !unmade.contains(&e.1)) {
                let (a, b) = (self.there(a, to), self.there(b, to));
                self.edges.add(a, b, EdgeKind(kind.0 & !EdgeKind::MENTION.0));
            }
            return;
        }
        let from = if known { sorted.ends[0] as usize } else { 0 };
        for (i, &(a, b, kind)) in sorted.own.iter().enumerate().skip(from) {
            if unmade.contains(&b) {
                continue;
            }
            let (a, b) = match i < sorted.ends[1] as usize && !moves {
                true => (if a == CALLER { to.call } else { a }, if b == CALLER { to.call } else { b }),
                false => (self.there(a, to), self.there(b, to)),
            };
            if moves {
                self.calls.edge(a, b, kind);
            }
            self.edges.add(a, b, EdgeKind(kind.0 & !EdgeKind::MENTION.0));
        }
        part.parts.iter().chain(&sorted.rest).for_each(|p| self.charge_part(p, to, unmade, log && moves));
    }
}

#[derive(Clone, Copy)]
pub struct Arrived<'a> {
    pub outer: NodeId,
    pub place: Span,
    pub was: &'a [Span],
    pub at: &'a dyn Fn(Span) -> Span,
}

#[derive(Clone, Copy)]
struct There<'a> {
    own: NodeId,
    call: NodeId,
    reader: Option<NodeId>,
    was: Span,
    cds: &'a [ControlDep],
    moved: Arrived<'a>,
    mask: u64,
}

impl There<'_> {
    fn of(&self, part: &Edges) -> Self {
        let was = part.place;
        let mask = match was.file == self.was.file && self.was != Span::default() {
            true => self.mask,
            false => self.moved.was.iter().fold(0, |all, &at| all | spot(was, at)),
        };
        There { was, mask, ..*self }
    }
}
