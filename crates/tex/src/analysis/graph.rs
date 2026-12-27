//! The dependency graph: vertices, edges, data and control dependencies.

use crate::fixed::HashMap;
use std::rc::Rc;

pub mod charges;
pub mod edges;

use serde::Serialize;

use crate::engine::env::{Made, NodeId};
use crate::engine::tex::{FileId, Interner, Span, Sym};
use crate::util::seen::{self, Seen};

named_enum! {
    /// A program point: a value, a use, a macro call, or a variable or macro definition.
    #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, serde::Deserialize)]
    #[serde(rename_all = "kebab-case")]
    pub enum VertexTag {
        Value => "value",
        Use => "use",
        MacroCall => "macro-call",
        VariableDefinition => "variable-definition",
        MacroDefinition => "macro-definition",
    }
}

/// How one [`Vertex`] depends on another, as a bit set: parallel edges collapse
/// into one. [`DependencyGraph::slice_until`] filters a walk by kind.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Serialize, serde::Deserialize)]
pub struct EdgeKind(pub u16);

impl EdgeKind {
    pub const READS: EdgeKind = EdgeKind(1 << 0);
    pub const DEFINED_BY: EdgeKind = EdgeKind(1 << 1);
    pub const EXPANDS: EdgeKind = EdgeKind(1 << 2);
    pub const ARGUMENT: EdgeKind = EdgeKind(1 << 3);
    pub const SIDE_EFFECT_ON_CALL: EdgeKind = EdgeKind(1 << 4);
    pub const CONTROL: EdgeKind = EdgeKind(1 << 5);
    /// With `READS` to [`DependencyGraph::edge`]: a name a macro body mentions
    /// without reading it, so no call that made the name is charged. Never stored.
    pub const MENTION: EdgeKind = EdgeKind(1 << 15);

    const NAMES: [(EdgeKind, &'static str); 6] = [
        (EdgeKind::READS, "reads"),
        (EdgeKind::DEFINED_BY, "defined-by"),
        (EdgeKind::EXPANDS, "expands"),
        (EdgeKind::ARGUMENT, "argument"),
        (EdgeKind::SIDE_EFFECT_ON_CALL, "side-effect-on-call"),
        (EdgeKind::CONTROL, "control-dependency"),
    ];

    #[inline]
    pub fn intersects(self, other: EdgeKind) -> bool {
        self.0 & other.0 != 0
    }

    pub fn names(self) -> Vec<&'static str> {
        Self::NAMES.iter().filter(|(k, _)| self.intersects(*k)).map(|(_, n)| *n).collect()
    }

    pub fn parse(name: &str) -> Option<EdgeKind> {
        Self::NAMES.iter().find(|(_, n)| *n == name).map(|(k, _)| *k)
    }
}

impl std::ops::BitOr for EdgeKind {
    type Output = EdgeKind;
    fn bitor(self, rhs: EdgeKind) -> EdgeKind {
        EdgeKind(self.0 | rhs.0)
    }
}

impl std::ops::BitOrAssign for EdgeKind {
    fn bitor_assign(&mut self, rhs: EdgeKind) {
        self.0 |= rhs.0;
    }
}

/// One branch a [`Vertex`] depends on: the vertex `on` that decided it, and the number of the `arm` this path took, from
/// 0 (tex.web § 509 counts `\or`s; `\else` is the last arm). Recorded for each arm of an undecided conditional.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, serde::Deserialize)]
pub struct ControlDep {
    pub on: NodeId,
    pub arm: u32,
}

impl ControlDep {
    /// Whether what stands in the arms `a` and what stands in the arms `b` can be in one run: no conditional they both
    /// depend on took different arms.
    pub fn meet(a: &[Self], b: &[Self]) -> bool {
        !a.iter().any(|x| b.iter().any(|y| x.on == y.on && x.arm != y.arm))
    }

    /// The arm as a row names it: `true` the first, `false` the second, as of a two-armed test.
    pub fn arm_name(&self) -> String {
        match self.arm {
            0 => "true".into(),
            1 => "false".into(),
            n => format!("arm {n}"),
        }
    }
}

/// A node of the [`DependencyGraph`]: a control sequence or key, with its [`VertexTag`] and [`Span`].
#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Vertex {
    pub tag: VertexTag,
    pub name: Sym,
    pub key: bool,
    pub span: Span,
    pub cds: Vec<ControlDep>,
    /// Enclosing macro definition, if made while expanding one (flowR's `subflow`).
    pub within: Option<NodeId>,
}

/// The vertices reached, each with the one it was reached within, and their order.
type Touched = (HashMap<NodeId, Option<NodeId>>, Vec<NodeId>);

/// Vertices for definitions, calls and uses, joined by [`EdgeKind`] edges.
/// `satex slice` walks it with [`DependencyGraph::slice_until`].
#[derive(PartialEq, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct DependencyGraph {
    /// Shared in chunks by checkpoints and forks, stored as a plain list.
    #[serde(with = "crate::util::seen::flat")]
    pub vertices: Seen<crate::fixed::Chunked<Vertex>, { seen::VERTICES }>,
    /// `limits.vertices` (0: none): past it, a new site shares one overflow vertex.
    pub cap: usize,
    overflow: Option<NodeId>,
    /// Outgoing edges by source vertex ([`edges::Edges`]).
    edges: Seen<edges::Edges, { seen::EDGES }>,
    /// One vertex per source site. A macro body read several times (a package under
    /// both arms of an undecided conditional, or an unrolled loop) is one program point.
    sites: crate::fixed::HotMap<(Span, Sym, VertexTag), NodeId>,
    /// Last line reached by a construct whose arguments ran past its own line.
    extents: HashMap<Span, u32>,
    /// The call read from a file whose expansion last ran a definition site.
    /// The definition vertex stands for its site, so its readers read that call now.
    made_by: Dense<NodeId, NodeId>,
    /// Number of definitions of each name so far, counting every run of a definition site.
    defs_of: Dense<Sym, u32>,
    /// The call read from a file whose expansion is running, if any: what it reads
    /// is charged to that call. Set through [`DependencyGraph::set_reader`].
    pub reader: Option<NodeId>,
    /// For each call that was [`DependencyGraph::reader`], the vertex count when it
    /// stopped being it. Later vertices were not readable by its expansion.
    ends: HashMap<NodeId, NodeId>,
    /// While a package cache is captured: the vertices reached, new or not, in first-reached order.
    /// With the vertex each was then reached within: what a run without it so far makes it with.
    touched: Option<Touched>,
    /// The call read from a file when each touched vertex was first reached, in the same order.
    touched_readers: Vec<Option<NodeId>>,
    /// While a package cache is captured: every edge added in order, with the call a read
    /// was charged to, `made_by` entries as edges of no kind, and every extent noted.
    log: Option<GraphLog>,
    /// Vertices only, no edges, extents or makers. For a kernel graph dropped once cached.
    #[serde(skip)]
    pub vertices_only: bool,
    #[serde(skip)]
    rows: CallRows,
    /// What the calls being recorded add ([`charges`]).
    #[serde(skip)]
    pub calls: charges::CallLog,
    /// In a build's rerun: the last run's vertices not made yet ([`DependencyGraph::seed`]).
    seed: Option<Box<Seed>>,
}

/// A rerun's table seeded with the last run's vertices, each keeping its number so states
/// compare as before; new ones come after. A seeded vertex stands for nothing until made.
/// Numbers no longer give creation order, a stamp does ([`DependencyGraph::stamp`]).
#[derive(PartialEq, Clone, Default, serde::Serialize, serde::Deserialize)]
struct Seed {
    /// The first vertex made out of order.
    lo: u32,
    /// One past the last run's last vertex.
    hi: u32,
    /// For each vertex from `lo`, how many were made before it; [`UNMADE`] if not yet made.
    #[serde(with = "crate::fixed::flat")]
    stamps: crate::fixed::Chunked<u32>,
    /// How many vertices were made.
    made: u32,
    /// Unmade build-file vertices by file, name and tag, in the last run's order, with how
    /// many this run took. Lines move between runs, so a vertex is the k-th of its kind.
    loose: HashMap<(FileId, Sym, VertexTag), (Vec<u32>, usize)>,
    /// The edited lines, where a word typed moves what follows it: loose as a build file, and alone in their file.
    lines: Option<(FileId, u32, u32)>,
}

/// Whether `span` stands on `lines` of a file.
fn on((file, lo, hi): (FileId, u32, u32), span: &Span) -> bool {
    span.file == file && (lo..=hi).contains(&span.line)
}

/// Tells who asks ([`crate::util::seen`]) of what hangs on more than the vertices.
fn noted() {
    seen::note(seen::EDGES);
}

/// The stamp of a vertex not made yet ([`Seed::stamps`]).
const UNMADE: u32 = u32::MAX;

/// What a macro call did when last met at a site ([`DependencyGraph::call`]), where that
/// is the same for every reading file: the site, the enclosing name, the definitions read,
/// and the call's vertex. Then the forgotten-callee count ([`DependencyGraph::callees_forgotten`])
/// and the call record with the name's last write time ([`charges::CallLog`]).
type CallRow = ((Span, Sym, VertexTag, Option<Sym>, [NodeId; 2], usize), NodeId, u64, (u64, u64));

/// One [`CallRow`] per site, found in one probe, plus the forgotten-callee count.
/// Not part of a graph's value: all are equal, a copy starts empty, none is stored.
#[derive(Default)]
struct CallRows(Vec<Option<CallRow>>, u64);

/// A table keyed by a name or vertex number: one slot each, no hashing. A slot holds the
/// value plus one, 0 for none. Stored as entries, since another run numbers them differently.
#[derive(Clone, PartialEq)]
struct Dense<K, V>(crate::fixed::Chunked<u32>, std::marker::PhantomData<(K, V)>);

/// What a [`Dense`] table holds by number.
trait Number: Copy {
    fn number(self) -> u32;
    fn of(n: u32) -> Self;
}

impl Number for NodeId {
    fn number(self) -> u32 {
        self.0
    }
    fn of(n: u32) -> Self {
        NodeId(n)
    }
}

impl Number for Sym {
    fn number(self) -> u32 {
        self.0
    }
    fn of(n: u32) -> Self {
        Sym(n)
    }
}

impl Number for u32 {
    fn number(self) -> u32 {
        self
    }
    fn of(n: u32) -> Self {
        n
    }
}

impl<K: Number, V: Number> Dense<K, V> {
    fn get(&self, k: K) -> Option<V> {
        self.0.get(k.number() as usize).and_then(|v| v.checked_sub(1)).map(V::of)
    }

    fn set(&mut self, k: K, v: V) {
        let i = k.number() as usize;
        if self.0.len() <= i {
            self.0.resize(i + 1, 0);
        }
        self.0[i] = v.number() + 1;
    }

    fn iter(&self) -> impl Iterator<Item = (K, V)> + '_ {
        (0..).zip(&self.0).filter_map(|(i, v)| Some((K::of(i), V::of(v.checked_sub(1)?))))
    }
}

impl<K: Number> Dense<K, u32> {
    fn add(&mut self, k: K, n: u32) {
        self.set(k, self.get(k).unwrap_or(0) + n);
    }
}

impl<K, V> Default for Dense<K, V> {
    fn default() -> Self {
        Dense(Default::default(), std::marker::PhantomData)
    }
}

impl<K: Number + serde::Serialize, V: Number + serde::Serialize> serde::Serialize for Dense<K, V> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(self.iter().collect::<Vec<_>>())
    }
}

impl<'de, K: Number + serde::Deserialize<'de>, V: Number + serde::Deserialize<'de>> serde::Deserialize<'de>
    for Dense<K, V>
{
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut table = Dense::default();
        Vec::<(K, V)>::deserialize(d)?.into_iter().for_each(|(k, v)| table.set(k, v));
        Ok(table)
    }
}

/// Rows a graph keeps: a power of two.
const CALL_ROWS: usize = 1 << 12;

impl Clone for CallRows {
    fn clone(&self) -> CallRows {
        CallRows::default()
    }
}

impl PartialEq for CallRows {
    fn eq(&self, _: &CallRows) -> bool {
        true
    }
}

thread_local! {
    /// Whether graphs written on this thread keep call rows (`call_rows` in `satex.yaml`).
    static ROWS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Graphs written on this thread from now on keep call rows, or not.
pub fn use_call_rows(on: bool) {
    ROWS.set(on);
}

#[derive(PartialEq, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct GraphLog {
    pub edges: Vec<(NodeId, NodeId, EdgeKind, Option<NodeId>)>,
    /// Reads linked to a name's definition, not to vertices: position among the edges,
    /// source, name, charged call.
    pub links: Vec<(usize, NodeId, Sym, Option<NodeId>, EdgeKind)>,
    /// Set while such a read's own edges are made. Those are not logged.
    pub linking: bool,
    pub extents: Vec<(Span, u32)>,
}

impl Vertex {
    /// `\foo` for a control sequence, the bare text for a key.
    pub fn render(&self, it: &Interner) -> String {
        if self.key { it.name(self.name).to_string() } else { it.cs(self.name) }
    }
}

/// Limits a slice: a last vertex, and the files whose calls a body vertex answers to.
pub struct SliceBound {
    pub limit: NodeId,
    pub home: crate::fixed::HashSet<FileId>,
    /// Calls reached only through what they define, never whole: a load is used via its file's definitions.
    pub opaque: crate::fixed::HashSet<NodeId>,
}

/// Definitions after which a name counts as scratch state.
const SCRATCH_DEFS: u32 = 16;

/// Whether a read as `kind` says depends on the call that made what it found: a body's mention of a name does not.
fn charges(kind: EdgeKind) -> bool {
    kind.intersects(EdgeKind::READS) && !kind.intersects(EdgeKind::MENTION)
}

impl DependencyGraph {
    /// After an edit: `self`, the last run's graph, takes this run's vertices up to where the
    /// runs met (`new`), and the last run's own vertices there (`at`). They match except where
    /// an `edited` line moved a vertex. Edges may differ: the end takes this run's, plus what
    /// the rest added ([`edges::Edges::splice`]). Returns `false`, with `self` unchanged, otherwise.
    ///
    /// `sites` and `wide` are not compared: both follow from the vertices ([`DependencyGraph::push_site`]).
    /// Only differing vertices are touched, so the cost is the edit's, not the graph's.
    pub fn splice(&mut self, new: &Self, at: &Self, edited: impl Fn(&Span) -> bool) -> bool {
        let moved =
            |a: &Vertex, b: &Vertex| edited(&a.span) && edited(&b.span) && Vertex { span: b.span, ..a.clone() } == *b;
        let n = at.vertices.len();
        if new.vertices.len() != n || self.vertices.len() < n {
            return false;
        }
        let moves = new.vertices.differing(&at.vertices, |a, b| a == b);
        let extents =
            |a: &HashMap<Span, u32>, b: &HashMap<Span, u32>| a.iter().all(|(k, v)| edited(k) || b.get(k) == Some(v));
        let alike =
            moves.iter().all(|&i| moved(&new.vertices[i], &at.vertices[i]) && self.vertices[i] == at.vertices[i])
                && (new.cap, new.overflow, new.reader) == (at.cap, at.overflow, at.reader)
                && new.made_by == at.made_by
                && new.defs_of == at.defs_of
                && new.touched == at.touched
                && new.touched_readers == at.touched_readers
                && new.log == at.log
                && new.extents.len() == at.extents.len()
                && extents(&new.extents, &at.extents)
                && extents(&at.extents, &new.extents);
        if !alike {
            return false;
        }
        let site = |v: &Vertex| (v.span, v.name, v.tag);
        for &i in &moves {
            self.sites.remove(&site(&at.vertices[i]));
        }
        // a row names the vertex that stood where its call is
        self.rows = CallRows::default();
        for i in moves {
            self.vertices[i].span = new.vertices[i].span;
            self.sites.insert_mut(site(&new.vertices[i]), NodeId::at(i));
        }
        // Edges and read ends: this run's, plus what the last run's rest added.
        self.edges.splice(&new.edges, &at.edges);
        let rest: Vec<(NodeId, NodeId)> =
            self.ends.iter().filter(|(k, v)| at.ends.get(*k) != Some(*v)).map(|(k, v)| (*k, *v)).collect();
        self.ends = new.ends.clone();
        self.ends.extend(rest);
        self.extents.retain(|k, _| !edited(k));
        self.extents.extend(new.extents.iter().filter(|(k, _)| edited(k)).map(|(k, v)| (*k, *v)));
        true
    }

    /// Maps each vertex of `t`, made from `c` on, to its number here. `c` was numbered apart.
    /// A vertex is its site, so the same site matches. In a `loose` file (one the build writes,
    /// whose lines move) it is the k-th of its name and tag. A wrong match only makes states differ.
    /// Vertices made since follow in order. A vertex of `c` with no match here maps to `u32::MAX`,
    /// and any state naming it refuses later. `None` where two map to one, or a new vertex has a site here.
    pub fn renumbering(&self, c: &Self, t: &Self, loose: impl Fn(FileId) -> bool) -> Option<Vec<u32>> {
        let n = c.vertices.len();
        if t.vertices.len() < n || [self, c, t].iter().any(|g| g.overflow.is_some()) {
            return None;
        }
        let site = |v: &Vertex| (v.span, v.name, v.tag);
        let kin = |v: &Vertex| (v.span.file, v.name, v.tag);
        let mut here: HashMap<_, Vec<u32>> = HashMap::default();
        for (a, v) in self.vertices.iter().enumerate().filter(|(_, v)| loose(v.span.file)) {
            here.entry(kin(v)).or_default().push(a as u32);
        }
        let mut seen: HashMap<_, usize> = HashMap::default();
        let mut taken = vec![false; self.vertices.len()];
        let mut map = Vec::with_capacity(t.vertices.len());
        for v in c.vertices.iter() {
            let a = match loose(v.span.file) {
                true => {
                    let k = seen.entry(kin(v)).or_default();
                    *k += 1;
                    here.get(&kin(v)).and_then(|h| h.get(*k - 1)).copied()
                }
                false => self.sites.get(&site(v)).map(|s| s.0),
            };
            let Some(a) = a else {
                map.push(u32::MAX);
                continue;
            };
            if std::mem::replace(&mut taken[a as usize], true) {
                return None;
            }
            map.push(a);
        }
        for (k, v) in t.vertices.iter_from(n).enumerate() {
            if self.sites.get(&site(v)).is_some() {
                return None;
            }
            map.push((self.vertices.len() + k) as u32);
        }
        Some(map)
    }

    /// This graph at `c`'s state, with the stretch from `c` to `t` added under the numbers
    /// `map` gives ([`DependencyGraph::renumbering`]). `None` where the stretch changed a vertex
    /// held otherwise, or ends a read before `c`'s last vertex.
    pub fn rejoined(&self, c: &Self, t: &Self, map: &[u32]) -> Option<Self> {
        let n = c.vertices.len();
        if !self.quiet(c, t) {
            return None;
        }
        let get = |b: NodeId| map.get(b.index()).copied().filter(|&a| a != u32::MAX).map(NodeId);
        let vertex = |v: &Vertex| {
            let cds = v.cds.iter().map(|d| Some(ControlDep { on: get(d.on)?, ..*d })).collect::<Option<_>>()?;
            let within = match v.within {
                Some(w) => Some(get(w)?),
                None => None,
            };
            Some(Vertex { cds, within, ..v.clone() })
        };
        let mut end = self.clone();
        for v in t.vertices.iter_from(n) {
            end.push_vertex(vertex(v)?);
        }
        // A site met again keeps only the branches every visit had.
        for b in t.vertices.differing(&c.vertices, |x, y| x == y).into_iter().filter(|&b| b < n) {
            let a = get(NodeId::at(b))?.index();
            if Some(&end.vertices[a]) != vertex(&c.vertices[b]).as_ref() {
                return None;
            }
            end.vertices[a] = vertex(&t.vertices[b])?;
        }
        for (from, to, kind) in Self::gained(c, t) {
            end.edges.add(get(from)?, get(to)?, kind);
        }
        end.add_counts(c, t);
        for (k, v) in t.made_by.iter().filter(|&(k, v)| c.made_by.get(k) != Some(v)) {
            end.made_by.set(get(k)?, get(v)?);
        }
        // Ends count made vertices: one past `c`'s last is one past this graph's.
        let count = |v: NodeId| (v.index() >= n).then(|| NodeId::at(self.vertices.len() + v.index() - n));
        for (k, v) in t.ends.iter().filter(|(k, v)| c.ends.get(*k) != Some(*v)) {
            end.ends.insert(get(*k)?, count(*v)?);
        }
        end.reader = match t.reader {
            Some(r) => Some(get(r)?),
            None => None,
        };
        Some(end)
    }

    /// [`DependencyGraph::rejoined`] for a graph seeded from the run `c` and `t` are states of
    /// ([`DependencyGraph::holds`]). All three number vertices alike, so no map is needed. Each
    /// vertex `t` made that this graph lacks is made here as `t` holds it, in `t`'s making order.
    /// `None` where the stretch changed a vertex held otherwise, or ends a read before `c`'s last.
    pub fn rejoined_alike(&self, c: &Self, t: &Self) -> Option<Self> {
        if !self.quiet(c, t) || !self.holds(t) {
            return None;
        }
        let made_at = |g: &Self, i: usize| g.is_made(NodeId::at(i));
        let mut end = self.clone();
        // A site met again keeps only the branches every visit had ([`DependencyGraph::push_site`]).
        for b in t.vertices.differing(&c.vertices, |x, y| x == y) {
            if made_at(c, b) && made_at(t, b) && end.is_made(NodeId::at(b)) {
                if end.vertices[b] != c.vertices[b] {
                    return None;
                }
                end.vertices[b] = t.vertices[b].clone();
            }
        }
        // Made by the stretch: met twice where this run made it too, else new here. A vertex `c` held and this run
        // never made stays unmade: nothing names it, and what would is refused below.
        let made = c.made() as u32;
        let (met, mut fresh): (Vec<_>, Vec<_>) = (0..t.vertices.len())
            .map(|i| (t.stamp(NodeId::at(i)), i))
            .filter(|&(s, _)| s != UNMADE && s >= made)
            .partition(|&(_, i)| end.is_made(NodeId::at(i)));
        for (_, i) in met {
            end.keep_shared(i, &t.vertices[i].cds);
        }
        fresh.sort_unstable();
        let base = end.made() as u32;
        for &(_, i) in &fresh {
            // A site holds one vertex: this run made another there (a build file's lines moved).
            let v = &t.vertices[i];
            if end.sites.get(&(v.span, v.name, v.tag)).is_some_and(|&id| end.is_made(id)) {
                return None;
            }
            end.make(NodeId::at(i), v.clone());
        }
        for &(_, i) in &fresh {
            let v = &end.vertices[i];
            if !v.within.is_none_or(|w| end.is_made(w)) || !v.cds.iter().all(|d| end.is_made(d.on)) {
                return None;
            }
        }
        for (from, to, kind) in Self::gained(c, t) {
            if !end.is_made(from) || !end.is_made(to) {
                return None;
            }
            end.edges.add(from, to, kind);
        }
        end.add_counts(c, t);
        for (k, v) in t.made_by.iter().filter(|&(k, v)| c.made_by.get(k) != Some(v)) {
            if !end.is_made(k) || !end.is_made(v) {
                return None;
            }
            end.made_by.set(k, v);
        }
        // Ends count made vertices: `c`'s last maps past `base`. A stretch vertex already made here leaves a gap.
        for (k, v) in t.ends.iter().filter(|(k, v)| c.ends.get(*k) != Some(*v)) {
            end.ends.insert(*k, NodeId(base + v.0.checked_sub(made)?));
        }
        if t.reader.is_some_and(|r| !end.is_made(r)) {
            return None;
        }
        end.reader = t.reader;
        Some(end)
    }

    /// Whether this graph, `c` and `t` all keep no log and share one cap, as a rejoin needs.
    fn quiet(&self, c: &Self, t: &Self) -> bool {
        [self, c, t].iter().all(|g| g.touched.is_none() && g.log.is_none() && !g.vertices_only && g.cap == self.cap)
    }

    /// The kinds `t`'s edges gained over `c`'s, in `t`'s numbers: an edge only ever gains kinds
    /// ([`edges::Edges::splice`]).
    fn gained(c: &Self, t: &Self) -> Vec<(NodeId, NodeId, EdgeKind)> {
        let (te, ce) = (t.edges.table(), c.edges.table());
        let mut added = Vec::new();
        for b in te.differing(ce, |x, y| x == y) {
            let (Some(slot), was) = (te.get(b), ce.get(b)) else { continue };
            for &(to, kind) in slot {
                let had = was.and_then(|w| w.iter().find(|(x, _)| *x == to)).map_or(0, |(_, k)| k.0);
                if kind.0 & !had != 0 {
                    added.push((NodeId::at(b), to, EdgeKind(kind.0 & !had)));
                }
            }
        }
        added
    }

    /// Adds the extents and definition counts the stretch from `c` to `t` changed.
    fn add_counts(&mut self, c: &Self, t: &Self) {
        for (k, v) in t.extents.iter().filter(|(k, v)| c.extents.get(*k) != Some(*v)) {
            self.extents.insert(*k, *v);
        }
        for (s, k) in t.defs_of.iter() {
            self.defs_of.add(s, k.saturating_sub(c.defs_of.get(s).unwrap_or(0)));
        }
    }

    /// For a seeded graph: each vertex's stamp, its number among the made ones in making order;
    /// `u32::MAX` if never made. `None` outside a seeded run, where numbers already give that order.
    pub fn compaction(&self) -> Option<Vec<u32>> {
        self.seed.as_ref()?;
        Some((0..self.vertices.len()).map(|i| self.stamp(NodeId::at(i))).collect())
    }

    /// The graph of a run that made every vertex in the last run's order: numbered as [`DependencyGraph::compacted`]
    /// would, it only is seeded no more.
    pub fn unseeded(&mut self) {
        self.seed = None;
    }

    /// The graph with vertex `i` numbered `map[i]` ([`DependencyGraph::compaction`]); dropped
    /// vertices go with what names them. Ends count made vertices, as stamps do.
    pub fn compacted(&self, map: &[u32]) -> Self {
        let get = |id: NodeId| map.get(id.index()).copied().filter(|&a| a != u32::MAX).map(NodeId);
        let mut order: Vec<(u32, usize)> =
            map.iter().enumerate().filter(|(_, a)| **a != u32::MAX).map(|(i, a)| (*a, i)).collect();
        order.sort_unstable();
        let mut g = Self { cap: self.cap, vertices_only: self.vertices_only, ..Default::default() };
        for &(_, i) in &order {
            let v = &self.vertices[i];
            let cds = v.cds.iter().filter_map(|d| Some(ControlDep { on: get(d.on)?, ..*d })).collect();
            let v = Vertex { cds, within: v.within.and_then(get), ..v.clone() };
            g.sites.insert_mut((v.span, v.name, v.tag), NodeId::at(g.vertices.len()));
            g.edges.push_vertex();
            g.vertices.push(v);
        }
        let table = self.edges.table();
        for &(_, i) in &order {
            for &(to, kind) in table.get(i).into_iter().flatten() {
                if let (Some(from), Some(to)) = (get(NodeId::at(i)), get(to)) {
                    g.edges.add(from, to, kind);
                }
            }
        }
        g.extents = self.extents.clone();
        for (k, v) in self.made_by.iter() {
            if let (Some(k), Some(v)) = (get(k), get(v)) {
                g.made_by.set(k, v);
            }
        }
        g.defs_of = self.defs_of.clone();
        g.ends = self.ends.iter().filter_map(|(k, v)| Some((get(*k)?, *v))).collect();
        g.reader = self.reader.and_then(get);
        g.overflow = self.overflow.and_then(get);
        g
    }

    /// [`DependencyGraph::compacted`], from `done`, which it gave with the same `map` for `was`: only what differs from
    /// `was` is written, with how many rows. `done` holds [`DependencyGraph::own_sites`]. `None` where the graph would
    /// not, or a row went that `done` has.
    pub fn compacted_after(&self, map: &[u32], was: &Self, done: &Self) -> Option<(Self, usize)> {
        let get = |id: NodeId| map.get(id.index()).copied().filter(|&a| a != u32::MAX).map(NodeId);
        let alike = self.vertices.len() == was.vertices.len()
            && self.edges.table().len() == was.edges.table().len()
            && (self.cap, self.vertices_only) == (done.cap, done.vertices_only);
        if !alike {
            return None;
        }
        let mut g = done.clone();
        let site = |v: &Vertex| (v.span, v.name, v.tag);
        let differing = |i: &usize| get(NodeId::at(*i)).map(|a| (*i, a));
        let vertices = self.vertices.differing(&was.vertices, |x, y| x == y);
        let vertices: Vec<(usize, NodeId)> = vertices.iter().filter_map(differing).collect();
        for &(_, a) in &vertices {
            g.sites.remove(&site(&g.vertices[a.index()]));
        }
        for &(i, a) in &vertices {
            let v = &self.vertices[i];
            let cds = v.cds.iter().filter_map(|d| Some(ControlDep { on: get(d.on)?, ..*d })).collect();
            let v = Vertex { cds, within: v.within.and_then(get), ..v.clone() };
            if g.sites.get(&site(&v)).is_some() {
                return None;
            }
            g.sites.insert_mut(site(&v), a);
            g.vertices[a.index()] = v;
        }
        let table = self.edges.table();
        let edges = table.differing(was.edges.table(), |x, y| x == y);
        let edges: Vec<(usize, NodeId)> = edges.iter().filter_map(differing).collect();
        for &(i, a) in &edges {
            g.edges.put(a.index(), table[i].iter().filter_map(|&(to, kind)| Some((get(to)?, kind))).collect());
        }
        g.extents = self.extents.clone();
        let makers = self.made_by.0.differing(&was.made_by.0, |x, y| x == y);
        for &(i, k) in &makers.iter().filter_map(differing).collect::<Vec<_>>() {
            g.made_by.set(k, get(self.made_by.get(NodeId::at(i))?)?);
        }
        g.defs_of = self.defs_of.clone();
        g.ends = self.ends.iter().filter_map(|(k, v)| Some((get(*k)?, *v))).collect();
        g.reader = self.reader.and_then(get);
        g.overflow = self.overflow.and_then(get);
        Some((g, vertices.len() + edges.len() + makers.len()))
    }

    /// Whether each site names its own vertex.
    pub fn own_sites(&self) -> bool {
        let own = |(i, v): (usize, &Vertex)| self.sites.get(&(v.span, v.name, v.tag)) == Some(&NodeId::at(i));
        self.vertices.iter().enumerate().all(own)
    }

    /// Whether all but the vertices is `old`'s, by vertex number. Who reads any of it reads [`EDGES`].
    pub fn edges_alike(&self, old: &Self) -> bool {
        let seeds = |g: &Self| g.seed.as_ref().map(|s| (s.lo, s.hi, s.made));
        self.edges == old.edges
            && self.extents == old.extents
            && (&self.made_by, &self.defs_of) == (&old.made_by, &old.defs_of)
            && (&self.ends, self.overflow, seeds(self)) == (&old.ends, old.overflow, seeds(old))
            && (self.seed.as_ref().map(|s| &s.stamps)) == old.seed.as_ref().map(|s| &s.stamps)
    }

    /// Whether the graph is `old` apart from where a vertex stands: the same vertices and edges.
    pub fn alike_but_places(&self, old: &Self) -> bool {
        let moved = |i: usize| Vertex { span: old.vertices[i].span, ..self.vertices[i].clone() } == old.vertices[i];
        self.vertices.len() == old.vertices.len()
            && self.vertices.differing(&old.vertices, |a, b| a == b).into_iter().all(moved)
            && self.edges == old.edges
    }

    pub fn push(
        &mut self,
        tag: VertexTag,
        name: Sym,
        span: Span,
        within: Option<NodeId>,
        cds: &[ControlDep],
    ) -> NodeId {
        self.push_named(tag, name, false, span, within, cds)
    }

    /// A vertex whose name is a key rather than a control sequence.
    pub fn push_key(
        &mut self,
        tag: VertexTag,
        name: Sym,
        span: Span,
        within: Option<NodeId>,
        cds: &[ControlDep],
    ) -> NodeId {
        self.push_named(tag, name, true, span, within, cds)
    }

    fn push_named(
        &mut self,
        tag: VertexTag,
        name: Sym,
        key: bool,
        span: Span,
        within: Option<NodeId>,
        cds: &[ControlDep],
    ) -> NodeId {
        let id = self.push_site(tag, name, key, span, within, cds);
        self.touch(id, within);
        id
    }

    /// A vertex a replayed segment reached: reached by a recording around it too.
    pub fn reach(&mut self, id: NodeId, within: Option<NodeId>) {
        self.touch(id, within);
    }

    /// The vertex `id` was first reached within while recording, else the one it was made within.
    pub fn reached_within(&self, id: NodeId) -> Option<NodeId> {
        let noted = self.touched.as_ref().and_then(|(seen, _)| seen.get(&id).copied());
        noted.unwrap_or_else(|| self.vertex(id).and_then(|v| v.within))
    }

    fn touch(&mut self, id: NodeId, within: Option<NodeId>) {
        if let Some((seen, order)) = &mut self.touched
            && let std::collections::hash_map::Entry::Vacant(first) = seen.entry(id)
        {
            first.insert(within);
            order.push(id);
            self.touched_readers.push(self.reader);
        }
    }

    /// Start or stop the log of edges, `made_by` and extents.
    pub fn record_log(&mut self, on: bool) {
        self.log = on.then(GraphLog::default);
    }

    pub fn log(&self) -> Option<&GraphLog> {
        self.log.as_ref()
    }

    /// The vertices reached so far while recording, in order.
    pub fn touches(&self) -> &[NodeId] {
        self.touched.as_ref().map_or(&[][..], |(_, order)| &order[..])
    }

    /// The call read from a file when each of [`DependencyGraph::touches`]
    /// was first reached.
    pub fn touch_readers(&self) -> &[Option<NodeId>] {
        &self.touched_readers
    }

    /// Start recording the vertices reached, or stop and hand them back.
    pub fn record_touches(&mut self, on: bool) -> Vec<NodeId> {
        self.touched_readers.clear();
        let previous = std::mem::replace(&mut self.touched, on.then(Default::default));
        previous.map(|(_, order)| order).unwrap_or_default()
    }

    /// The vertex for a site, made as given if there is none yet. No edges: a package
    /// cache replays those itself ([`DependencyGraph::push`]).
    pub fn push_vertex(&mut self, vertex: Vertex) -> NodeId {
        let site = (vertex.span, vertex.name, vertex.tag);
        if let Some(id) = self.site_id(site) {
            if !self.is_made(id) {
                self.make(id, vertex);
            }
            return id;
        }
        self.append(vertex)
    }

    /// A new vertex at its site, without edges.
    fn append(&mut self, vertex: Vertex) -> NodeId {
        let id = NodeId::at(self.vertices.len());
        self.sites.insert_mut((vertex.span, vertex.name, vertex.tag), id);
        self.edges.push_vertex();
        self.vertices.push(vertex);
        self.stamp_new();
        id
    }

    /// `id`, a seeded vertex, made now as `vertex` at its site.
    fn make(&mut self, id: NodeId, vertex: Vertex) {
        let seed = self.seed.as_mut().expect("a seeded vertex");
        let at = id.index() - seed.lo as usize;
        seed.stamps[at] = seed.made;
        seed.made += 1;
        let site = |v: &Vertex| (v.span, v.name, v.tag);
        let was = site(&self.vertices[id.index()]);
        if was != site(&vertex) && self.sites.get(&was) == Some(&id) {
            self.sites.remove(&was);
        }
        // Also where it stood: a build file's site may name another unmade one.
        self.sites.insert_mut(site(&vertex), id);
        self.vertices[id.index()] = vertex;
    }

    /// The vertex standing for `site`: one made there, else in a seeded rerun the next unmade
    /// one of its kind in a build file ([`Seed::loose`]), else the one seeded at the site.
    fn site_id(&mut self, site: (Span, Sym, VertexTag)) -> Option<NodeId> {
        let found = self.sites.get(&site).copied();
        if found.is_some_and(|id| self.is_made(id)) {
            return found;
        }
        self.loose_placeholder(site).or(found)
    }

    /// The next unmade seeded vertex of `site`'s kind in a build file, if any.
    fn loose_placeholder(&mut self, (span, name, tag): (Span, Sym, VertexTag)) -> Option<NodeId> {
        let seed = self.seed.as_mut().filter(|s| s.lines.is_none_or(|w| w.0 != span.file || on(w, &span)))?;
        let (ids, taken) = seed.loose.get_mut(&(span.file, name, tag))?;
        while let Some(&id) = ids.get(*taken) {
            *taken += 1;
            if seed.stamps[(id - seed.lo) as usize] == UNMADE {
                return Some(NodeId(id));
            }
        }
        None
    }

    /// A vertex just pushed is made now.
    fn stamp_new(&mut self) {
        if let Some(seed) = &mut self.seed {
            seed.stamps.push(seed.made);
            seed.made += 1;
        }
    }

    /// When vertex `id` was made: how many were made before it. [`UNMADE`] if a seeded one is
    /// not made yet. Outside a seeded rerun, its number.
    pub fn stamp(&self, id: NodeId) -> u32 {
        noted();
        match &self.seed {
            Some(seed) if id.0 >= seed.lo => seed.stamps.get((id.0 - seed.lo) as usize).copied().unwrap_or(UNMADE),
            _ => id.0,
        }
    }

    /// Whether vertex `id` was made: a seeded one stands for nothing until it is.
    pub fn is_made(&self, id: NodeId) -> bool {
        id.index() < self.vertices.len() && self.stamp(id) != UNMADE
    }

    /// How many vertices were made: the stamp the next one gets.
    pub fn made(&self) -> usize {
        noted();
        self.seed.as_ref().map_or(self.vertices.len(), |s| s.made as usize)
    }

    /// Seeds a build rerun's graph, at the state it resumed from, with the vertices of the last
    /// run's `end` past that state. Each keeps its number, unmade until made at its site, or as
    /// the k-th of its kind in a `loose` file ([`Seed::loose`]). Refused, with nothing seeded,
    /// unless this graph is where `end` began. `lines`: the edited ones, for an edited text's run ([`Seed::lines`]).
    pub fn seed(
        &mut self,
        end: &Self,
        loose: impl Fn(FileId) -> bool,
        lines: Option<(FileId, u32, u32)>,
    ) -> Result<(), &'static str> {
        let n = self.vertices.len();
        let site = |v: &Vertex| (v.span, v.name, v.tag);
        // A build file's vertex may sit elsewhere at `end` (made later, at another line).
        let kin = |v: &Vertex| (v.span.file, v.name, v.tag);
        if end.vertices.len() < n {
            return Err("the end holds fewer vertices");
        }
        if end.overflow.is_some() || self.overflow.is_some() {
            return Err("a graph overflowed");
        }
        if !self.vertices.differing(&end.vertices, |a, b| a.is_none() || a.map(kin) == b.map(kin)).is_empty() {
            return Err("the resumed vertices are not the end's first");
        }
        let mut seed = self.seed.take().map_or_else(
            || Box::new(Seed { lo: n as u32, made: n as u32, ..Default::default() }),
            |mut s| {
                s.loose.clear();
                s
            },
        );
        // Unmade ones stand for what the last run made at their site last.
        for i in seed.lo as usize..n {
            let (was, v) = (site(&self.vertices[i]), &end.vertices[i]);
            if seed.stamps[i - seed.lo as usize] == UNMADE && was != site(v) && self.sites.get(&site(v)).is_none() {
                // A made one may stand there by now: it keeps the site.
                if self.sites.get(&was) == Some(&NodeId::at(i)) {
                    self.sites.remove(&was);
                }
                self.sites.insert_mut(site(v), NodeId::at(i));
                self.vertices[i] = v.clone();
            }
        }
        // A later vertex's site may name an existing one. In a build file the last run made an
        // unmade one at another line, then a new one where it stood ([`DependencyGraph::make`]).
        // An unmade one gives up the site; a made one keeps it.
        for (k, v) in end.vertices.iter_from(n).enumerate() {
            let made =
                |id: NodeId| id.0 < seed.lo || seed.stamps.get((id.0 - seed.lo) as usize).is_none_or(|&s| s != UNMADE);
            if !self.sites.get(&site(v)).is_some_and(|&id| made(id)) {
                self.sites.insert_mut(site(v), NodeId::at(n + k));
            }
            self.edges.push_vertex();
            self.vertices.push(v.clone());
            seed.stamps.push(UNMADE);
        }
        seed.hi = end.vertices.len() as u32;
        // In a build file each unmade one by its kind, in the order the last run made them.
        let mut order: Vec<(u32, u32)> = (seed.lo..self.vertices.len() as u32)
            .filter(|&i| {
                let at = &self.vertices[i as usize].span;
                seed.stamps[(i - seed.lo) as usize] == UNMADE && (loose(at.file) || lines.is_some_and(|w| on(w, at)))
            })
            .map(|i| (end.stamp(NodeId(i)), i))
            .collect();
        order.sort_unstable();
        for (_, i) in order {
            let v = &self.vertices[i as usize];
            seed.loose.entry((v.span.file, v.name, v.tag)).or_default().0.push(i);
        }
        seed.lines = lines.filter(|w| !loose(w.0));
        self.seed = Some(seed);
        Ok(())
    }

    /// Whether this graph numbers `other`'s vertices as `other` does: seeded with the vertices of
    /// the run `other` is a state of ([`DependencyGraph::seed`]).
    pub fn holds(&self, other: &Self) -> bool {
        self.seed.as_ref().is_some_and(|s| other.vertices.len() <= s.hi as usize)
    }

    /// An edited text's run goes on from this state of the last run, whose later states number every
    /// vertex here alike ([`DependencyGraph::holds`]), up to its `end`: where the edit before made vertices of
    /// its own there, they keep their numbers ([`DependencyGraph::seed`]). `lines`: the edited ones, where each stands
    /// for one of the last text's. Without them only a graph seeded before goes on.
    pub fn goes_on(&mut self, end: &Self, loose: impl Fn(FileId) -> bool, lines: Option<(FileId, u32, u32)>) {
        if self.seed.is_none() && lines.is_none() || self.seed(end, loose, lines).is_ok() {
            return;
        }
        let n = self.vertices.len() as u32;
        if let Some(seed) = &mut self.seed {
            seed.hi = n;
        }
    }

    fn push_site(
        &mut self,
        tag: VertexTag,
        name: Sym,
        key: bool,
        span: Span,
        within: Option<NodeId>,
        cds: &[ControlDep],
    ) -> NodeId {
        let found = match self.seed {
            Some(_) => self.site_id((span, name, tag)),
            None => self.sites.get(&(span, name, tag)).copied(),
        };
        // past the cap one vertex stands for every new site
        let found = found.or(self.overflow);
        if let Some(id) = found.filter(|&id| !self.is_made(id)) {
            self.make(id, Vertex { tag, name, key, span, cds: cds.to_vec(), within });
            self.new_edges(id, within, cds);
            return id;
        }
        if let Some(id) = found {
            self.keep_shared(id.index(), cds);
            if let Some(reader) = self.reader.filter(|reader| *reader != id) {
                self.add_edge(reader, id, EdgeKind::EXPANDS);
            }
            return id;
        }
        if self.cap > 0 && self.vertices.len() + 1 >= self.cap {
            self.overflow = Some(NodeId::at(self.vertices.len()));
        }
        let id = self.append(Vertex { tag, name, key, span, cds: cds.to_vec(), within });
        self.new_edges(id, within, cds);
        id
    }

    /// Vertex `at` was met again under `cds`: it keeps the conditions both visits had.
    fn keep_shared(&mut self, at: usize, cds: &[ControlDep]) {
        // Only a change unshares the vertex's chunk.
        if self.vertices[at].cds == cds {
            return;
        }
        let vertex = &mut self.vertices[at];
        // Past this many, a set: `contains` scans `cds` once per condition of the vertex.
        const SCANNED: usize = 16;
        if cds.len() > SCANNED {
            let keep: crate::fixed::HashSet<(NodeId, u32)> = cds.iter().map(|c| (c.on, c.arm)).collect();
            vertex.cds.retain(|c| keep.contains(&(c.on, c.arm)));
        } else {
            vertex.cds.retain(|c| cds.contains(c));
        }
    }

    /// The edges a vertex gets when it is made.
    fn new_edges(&mut self, id: NodeId, within: Option<NodeId>, cds: &[ControlDep]) {
        // A control dependency is an ordinary edge, so slicing needs one walk per direction.
        for cd in cds {
            self.edge(id, cd.on, EdgeKind::CONTROL);
        }
        // An expansion's product belongs to the call read from the file, not to
        // the macro: its vertex stands for every expansion of its site.
        if let Some(parent) = within {
            self.add_edge(self.reader.unwrap_or(parent), id, EdgeKind::EXPANDS);
        }
    }

    /// Charge what follows to `reader`, noting when the one before stopped.
    pub fn set_reader(&mut self, reader: Option<NodeId>) {
        if let Some(old) = self.reader.filter(|old| reader != Some(*old)) {
            let now = NodeId::at(self.made());
            let end = self.ends.entry(old).or_insert(now);
            *end = (*end).max(now);
        }
        self.calls.turn += u64::from(self.reader != reader);
        self.reader = reader;
        if let Some(reader) = reader {
            self.edges.begin(reader);
        }
    }

    /// Record that the construct beginning at `span` reads as far as `line`.
    pub fn note_extent(&mut self, span: Span, line: u32) {
        if line <= span.line || self.vertices_only {
            return;
        }
        if let Some(log) = &mut self.log {
            log.extents.push((span, line));
        }
        let slot = self.extents.entry(span).or_insert(line);
        *slot = (*slot).max(line);
    }

    /// The last line of the construct at `span`, if it ran past its first line.
    pub fn extent(&self, span: Span) -> Option<u32> {
        noted();
        self.extents.get(&span).copied()
    }

    pub fn extents(&self) -> &HashMap<Span, u32> {
        noted();
        &self.extents
    }

    /// Moves the recent sites into the shared table, before a checkpoint copies the graph.
    pub fn settle(&mut self) {
        self.sites.settle();
    }

    /// The vertex already standing for this source site, if any.
    pub fn find(&self, span: Span, name: Sym, tag: VertexTag) -> Option<NodeId> {
        self.sites.get(&(span, name, tag)).copied().filter(|&id| self.is_made(id))
    }

    /// The call read from a file whose expansion last ran `def`.
    pub fn maker(&self, def: NodeId) -> Option<NodeId> {
        noted();
        self.made_by.get(def)
    }

    /// Record that `call`'s expansion has just run the definition `def`.
    pub fn made_by(&mut self, def: NodeId, call: NodeId) {
        self.made_by_times(def, call, 1);
    }

    /// [`DependencyGraph::made_by`], `times` in a row.
    fn made_by_times(&mut self, def: NodeId, call: NodeId, times: u32) {
        if self.vertices_only {
            return;
        }
        if let Some(log) = &mut self.log {
            // In edge order: reads after it are charged to this call, earlier ones to the previous.
            log.edges.push((def, call, EdgeKind::default(), None));
        }
        self.calls.maker(def, times);
        if let Some(v) = self.vertices.get(def.index()) {
            self.defs_of.add(v.name, times);
        }
        self.made_by.set(def, call);
    }

    /// The vertex of a macro call or use (`tag`) of `name` at `span` reading `defs`: a
    /// [`DependencyGraph::push`] plus a read edge to each. If the site, the caller's name and
    /// the definitions match its last time, the site's row answers in one probe and only the
    /// reader's edges are added. Not while edges or vertices are logged (a log keeps every
    /// repeat), nor under a control dependency (the vertex keeps their intersection). While calls
    /// are recorded, the innermost record gets the call's additions once ([`charges::CallLog`]).
    ///
    /// Also whether the row answered with no callee forgotten since: the call was met before in
    /// the same context, so its notes are already in place.
    pub fn call(
        &mut self,
        tag: VertexTag,
        name: Sym,
        span: Span,
        within: Option<(Sym, NodeId)>,
        cds: &[ControlDep],
        (defs, written): (&[Made], u64),
    ) -> (NodeId, bool) {
        let rows = ROWS.get() && cds.is_empty() && defs.len() <= 2 && !self.vertices_only;
        let rows = rows && self.log.is_none() && self.touched.is_none();
        let mut read = [NodeId(0); 2];
        if rows {
            read.iter_mut().zip(defs).for_each(|(to, def)| *to = def.site);
        }
        let key = (span, name, tag, within.map(|w| w.0), read, defs.len());
        let at = (span.line.wrapping_mul(0x9e37) ^ span.col.wrapping_mul(0x85eb) ^ name.0.wrapping_mul(0xc2b3))
            as usize
            ^ usize::from(span.file);
        let at = at & (CALL_ROWS - 1);
        if rows
            && let Some(Some((row, node, forgot, met))) = self.rows.0.get_mut(at)
            && *row == key
        {
            let (node, again) = (*node, *forgot == self.rows.1);
            let unheld = self.calls.record().filter(|&r| met.0 < r || met.1 != written);
            if let Some(record) = unheld {
                *met = (record, written);
                self.calls.link(node, name, EdgeKind::READS, written, defs);
            }
            if let Some(reader) = self.reader.filter(|&r| r != node) {
                if unheld.is_some() {
                    self.calls.edge(reader, node, EdgeKind::EXPANDS);
                }
                self.edges.add(reader, node, EdgeKind::EXPANDS);
            }
            for &def in defs {
                self.charge_maker(self.reader.unwrap_or(node), def);
            }
            return (node, again);
        }
        let node = self.push(tag, name, span, within.map(|w| w.1), cds);
        self.link(node, name, defs, EdgeKind::READS, written);
        if rows {
            self.rows.0.resize(CALL_ROWS, None);
            let met = (self.calls.record().unwrap_or(0), written);
            self.rows.0[at] = Some((key, node, self.rows.1, met));
        }
        (node, false)
    }

    /// `from` reads `name`, last `written` then, whose definitions are `defs`.
    pub fn link(&mut self, from: NodeId, name: Sym, defs: &[Made], kind: EdgeKind, written: u64) {
        let log = self.calls.record().is_some() && !self.vertices_only;
        if log {
            self.calls.link(from, name, kind, written, defs);
        }
        for def in defs {
            self.read_as(from, *def, kind, !log);
        }
    }

    /// What some name calls was forgotten (a redefinition): a call met again is noted again.
    pub fn callees_forgotten(&mut self) {
        self.rows.1 += 1;
    }

    pub fn edge(&mut self, from: NodeId, to: NodeId, kind: EdgeKind) {
        self.edge_as(from, to, kind, true);
    }

    /// `from` reads the definition `def`, and so depends on the call that made it.
    pub fn read(&mut self, from: NodeId, def: Made, kind: EdgeKind) {
        self.read_as(from, def, kind, true);
    }

    fn read_as(&mut self, from: NodeId, def: Made, kind: EdgeKind, own: bool) {
        if charges(kind) {
            self.charge_maker(self.reader.unwrap_or(from), def);
        }
        self.edge_as(from, def.site, kind, own);
    }

    /// [`DependencyGraph::edge`], `own` where the call records log it as an edge, not a link.
    fn edge_as(&mut self, from: NodeId, to: NodeId, kind: EdgeKind, own: bool) {
        if self.vertices_only {
            return;
        }
        // Logged as given: a replayed mention charges no maker either.
        self.log_edge(from, to, kind);
        if own {
            self.calls.edge(from, to, kind);
        }
        self.edges.add(from, to, EdgeKind(kind.0 & !EdgeKind::MENTION.0));
    }

    /// `reader` read the definition `def`. A macro-body vertex stands for every expansion, so the
    /// dependency on the call that made `def` goes to the call of the file being read.
    pub fn charge_maker(&mut self, reader: NodeId, def: Made) {
        if let Some(call) = def.by()
            && call != reader
        {
            // The call records log the read: a replay's read charges again.
            self.log_edge(reader, call, EdgeKind::SIDE_EFFECT_ON_CALL);
            self.edges.add(reader, call, EdgeKind::SIDE_EFFECT_ON_CALL);
        }
    }

    /// An edge as it is given, without what [`DependencyGraph::edge`] infers.
    pub fn add_raw_edge(&mut self, from: NodeId, to: NodeId, kind: EdgeKind) {
        self.add_edge(from, to, kind);
    }

    /// Record a read linked to whatever defines `name`. Edges made for it until
    /// [`DependencyGraph::end_link`] are not logged.
    pub fn begin_link(&mut self, from: NodeId, name: Sym, kind: EdgeKind) {
        let reader = self.reader;
        if let Some(log) = &mut self.log {
            log.links.push((log.edges.len(), from, name, reader, kind));
            log.linking = true;
        }
    }

    pub fn end_link(&mut self) {
        if let Some(log) = &mut self.log {
            log.linking = false;
        }
    }

    fn add_edge(&mut self, from: NodeId, to: NodeId, kind: EdgeKind) {
        if self.vertices_only {
            return;
        }
        self.log_edge(from, to, kind);
        self.calls.edge(from, to, kind);
        self.edges.add(from, to, kind);
    }

    fn log_edge(&mut self, from: NodeId, to: NodeId, kind: EdgeKind) {
        if let Some(log) = &mut self.log
            && !log.linking
        {
            log.edges.push((from, to, kind, self.reader));
        }
    }

    pub fn len(&self) -> usize {
        self.vertices.len()
    }

    /// An empty graph that stops growing at `cap` vertices (0: never).
    pub fn with_cap(cap: usize) -> Self {
        Self { cap, ..Default::default() }
    }

    /// An empty graph under the same configured limits.
    pub fn cleared(&self) -> Self {
        Self::with_cap(self.cap)
    }

    /// The graph of a run starting from this one's bindings ([`Machine::sandbox`]). It keeps this
    /// one's numbers, so a binding's definitions are the same vertices and new ones never reuse
    /// a number. Vertices only, as no report reads it.
    ///
    /// [`Machine::sandbox`]: crate::analysis::machine::Machine::sandbox
    pub fn beside(&self) -> Self {
        let cap = if self.cap == 0 { 0 } else { self.vertices.len() + self.cap };
        Self { vertices: self.vertices.clone(), vertices_only: true, ..Self::with_cap(cap) }
    }

    /// Whether the graph reached [`DependencyGraph::cap`].
    pub fn full(&self) -> bool {
        noted();
        self.overflow.is_some()
    }

    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }

    pub fn vertex(&self, id: NodeId) -> Option<&Vertex> {
        self.vertices.get(id.index())
    }

    pub fn outgoing(&self, id: NodeId) -> &[(NodeId, EdgeKind)] {
        self.edges.table().get(id.index()).map(|v| &v[..]).unwrap_or(&[])
    }

    pub fn edge_count(&self) -> usize {
        self.edges.table().iter().map(|v| v.len()).sum()
    }

    /// The graph with every edge reversed, built on demand.
    fn transposed(&self) -> Vec<Vec<(NodeId, EdgeKind)>> {
        let mut out = vec![Vec::new(); self.vertices.len()];
        for (from, targets) in self.edges.table().iter().enumerate() {
            for (to, kind) in targets {
                out[to.index()].push((NodeId::at(from), *kind));
            }
        }
        out
    }

    /// How often each name was defined so far.
    pub fn definitions(&self) -> impl Iterator<Item = (Sym, u32)> + '_ {
        noted();
        self.defs_of.iter()
    }

    /// Names defined over and over, like `\toks@`: a definition of one is read only soon after it is made.
    pub fn scratch_names(&self) -> crate::fixed::HashSet<Sym> {
        self.definitions().filter(|&(_, n)| n >= SCRATCH_DEFS).map(|(name, _)| name).collect()
    }

    /// Backward: what the criteria depend on. Forward: what depends on them. Both walk one
    /// relation. Vertices past `bound.limit` are not followed: a body vertex stands for every
    /// expansion, so its edges reach calls that ran after the criterion.
    ///
    /// Each criterion comes with the call its run is asked for ([`DependencyGraph::entry`]), if one alone is.
    pub fn slice_until(
        &self,
        criteria: impl IntoIterator<Item = (NodeId, Option<NodeId>)>,
        kinds: EdgeKind,
        forward: bool,
        bound: &SliceBound,
    ) -> Vec<NodeId> {
        let transposed = forward.then(|| self.transposed());
        let mut kept = vec![false; self.vertices.len()];
        // Each vertex travels with the home-file call it was reached from: only that call made what it defines.
        let scratch = self.scratch_names();
        let is_scratch = |id: NodeId| scratch.contains(&self.vertices[id.index()].name);
        let file_of = |id: NodeId| self.vertices[id.index()].span.file;
        // Each vertex also travels with the last vertex it may be: what an expansion read was
        // made before it ended (`ends`). The highest bound first meets each vertex once per call.
        let mut open: std::collections::BinaryHeap<(NodeId, NodeId, Option<NodeId>)> =
            criteria.into_iter().map(|(c, entry)| (bound.limit, c, entry)).collect();
        let mut seen: crate::fixed::HashSet<(NodeId, Option<NodeId>)> = Default::default();
        let runs = self.runs(|v| bound.home.contains(&v.span.file));
        while let Some((last, node, entry)) = open.pop() {
            let index = node.index();
            if index >= kept.len() || node > last || !seen.insert((node, entry)) {
                continue;
            }
            kept[index] = true;
            let at_home = |id: NodeId| bound.home.contains(&self.vertices[id.index()].span.file);
            let next = match &transposed {
                Some(incoming) => &incoming[index],
                None => self.outgoing(node),
            };
            for (other, kind) in next.iter() {
                let kind = &match !forward && bound.opaque.contains(other) {
                    true => EdgeKind(kind.0 & !EdgeKind::SIDE_EFFECT_ON_CALL.0),
                    false => *kind,
                };
                if !kind.intersects(kinds) {
                    continue;
                }
                let made_by = kind.intersects(EdgeKind(EdgeKind::DEFINED_BY.0 | EdgeKind::SIDE_EFFECT_ON_CALL.0));
                if !forward
                    && made_by
                    && !at_home(node)
                    && at_home(*other)
                    && self.vertices[other.index()].tag == VertexTag::MacroCall
                    && entry.is_some_and(|e| e != *other)
                {
                    continue;
                }
                // Scratch state is rewritten all the time, so one file's reads say nothing about
                // the file that wrote it last. An edge touching the sliced file may be the only
                // way to its writer (`\DeclareOption`).
                if !forward
                    && kind.intersects(EdgeKind(EdgeKind::READS.0 | EdgeKind::DEFINED_BY.0))
                    && (is_scratch(node) || is_scratch(*other))
                    && file_of(node) != file_of(*other)
                    && !at_home(node)
                    && !at_home(*other)
                {
                    continue;
                }
                // Only an expansion runs a call's body: what a home vertex reads
                // was made by whichever call made it.
                let expands = at_home(node) && kind.intersects(EdgeKind::EXPANDS);
                // A body vertex reads what each of its calls found there: this call's only.
                if let (false, false, true, Some(call)) = (forward, at_home(node), at_home(*other), entry)
                    && self.vertices[other.index()].tag != VertexTag::MacroCall
                    && !self.reached(call, *other, &runs)
                {
                    continue;
                }
                // Forwards, a body vertex that reads what `node` holds answers to the calls that read it there.
                if let (true, false, true, Some(read)) = (forward, at_home(node), at_home(*other), entry)
                    && !self.reached(*other, read, &runs)
                {
                    continue;
                }
                let entry = match (at_home(node), expands) {
                    _ if forward => {
                        if at_home(node) {
                            Some(node)
                        } else {
                            entry
                        }
                    }
                    // A call in a body of the document's own charges nothing: the call that ran the body does.
                    (true, true) if self.entry(node, &bound.home).is_some() => entry,
                    (true, true) => Some(node),
                    (true, false) => None,
                    (false, _) => entry,
                };
                let last = match self.ends.get(&node) {
                    Some(&end) if expands && !forward => last.min(NodeId(end.0.saturating_sub(1))),
                    _ => last,
                };
                open.push((last, *other, entry));
            }
        }
        (0..kept.len()).map(NodeId::at).filter(|&id| kept[id.index()]).collect()
    }

    /// The call read from a `home` file whose expansion first met `id`: what it reads is charged to this one.
    pub fn entry(&self, id: NodeId, home: &crate::fixed::HashSet<FileId>) -> Option<NodeId> {
        std::iter::successors(self.vertices[id.index()].within, |w| self.vertices.get(w.index())?.within)
            .filter(|w| self.vertices.get(w.index()).is_some_and(|v| home.contains(&v.span.file)))
            .last()
    }

    /// Whether the call, or a call that ran the definition, `at` in the document read what `read` there holds: it is
    /// charged with the call that made it.
    fn reached(&self, at: NodeId, read: NodeId, runs: &HashMap<NodeId, Vec<NodeId>>) -> bool {
        let of = |id: NodeId| runs.get(&id).map_or(&[][..], |calls| &calls[..]);
        let readers = match self.vertices[at.index()].tag {
            VertexTag::MacroCall => std::slice::from_ref(&at),
            _ => of(at),
        };
        let made = of(read);
        let charged =
            |reader: NodeId| made.contains(&reader) || self.outgoing(reader).iter().any(|e| made.contains(&e.0));
        // What no call made or ran is told apart by nothing.
        readers.is_empty() || made.is_empty() || readers.iter().any(|&reader| charged(reader))
    }

    /// The calls in `home` files that ran each definition site.
    fn runs(&self, home: impl Fn(&Vertex) -> bool) -> HashMap<NodeId, Vec<NodeId>> {
        let mut runs: HashMap<NodeId, Vec<NodeId>> = HashMap::default();
        for (from, targets) in self.edges.table().iter().enumerate() {
            if self.vertices[from].tag != VertexTag::MacroCall || !home(&self.vertices[from]) {
                continue;
            }
            let made = targets.iter().filter(|e| e.1.intersects(EdgeKind::EXPANDS)).map(|e| e.0);
            for site in made.filter(|site| {
                matches!(self.vertices[site.index()].tag, VertexTag::MacroDefinition | VertexTag::VariableDefinition)
            }) {
                runs.entry(site).or_default().push(NodeId::at(from));
            }
        }
        // A register set in a body stands at the place of the call that set it.
        let calls: HashMap<Span, NodeId> = (0..self.vertices.len())
            .rev()
            .filter(|&i| self.vertices[i].tag == VertexTag::MacroCall && home(&self.vertices[i]))
            .map(|i| (self.vertices[i].span, NodeId::at(i)))
            .collect();
        for (i, vertex) in self.vertices.iter().enumerate() {
            if vertex.tag == VertexTag::VariableDefinition
                && home(vertex)
                && let Some(&call) = calls.get(&vertex.span)
            {
                runs.entry(NodeId::at(i)).or_insert_with(|| vec![call]);
            }
        }
        runs
    }

    /// What `view` draws between its nodes (the graph's own edges without one): parallel edges are one.
    /// Edges between two summed groups are not drawn.
    pub fn view_edges(&self, view: Option<&View>) -> std::collections::BTreeMap<(usize, usize), EdgeKind> {
        let mut out = std::collections::BTreeMap::<(usize, usize), EdgeKind>::new();
        for (from, targets) in self.edges.table().iter().enumerate() {
            for (to, kind) in targets {
                let ends = match view {
                    Some(view) => view.drawn(from, to.index()),
                    None => Some((from, to.index())),
                };
                if let Some(ends) = ends {
                    let at = out.entry(ends).or_default();
                    at.0 |= kind.0;
                }
            }
        }
        out
    }

    /// The control dependencies `view` draws: from a node, on a node, the arm's name.
    fn view_controls(&self, view: Option<&View>) -> Vec<(usize, usize, String)> {
        let mut out = Vec::new();
        for (i, v) in self.vertices.iter().enumerate() {
            for cd in &v.cds {
                let ends = match view {
                    Some(view) => view.drawn(i, cd.on.index()),
                    None => Some((i, cd.on.index())),
                };
                if let Some((from, on)) = ends {
                    out.push((from, on, cd.arm_name().to_string()));
                }
            }
        }
        if view.is_some() {
            out.sort_unstable();
            out.dedup();
        }
        out
    }

    /// The graph as DOT, cut down as `view` says.
    pub fn to_dot(&self, it: &Interner, files: &[String], view: Option<&View>) -> String {
        let mut s = String::from("digraph satex {\n  rankdir=LR;\n  node [shape=box, fontname=\"monospace\"];\n"); // not prose
        for (i, v) in self.vertices.iter().enumerate() {
            if view.is_some_and(|view| view.node[i] != Some(i)) {
                continue;
            }
            let (shape, color) = match v.tag {
                VertexTag::VariableDefinition => ("box", "#1f77b4"),
                VertexTag::MacroDefinition => ("box3d", "#2ca02c"),
                VertexTag::MacroCall => ("ellipse", "#d62728"),
                VertexTag::Use => ("ellipse", "#7f7f7f"),
                VertexTag::Value => ("note", "#9467bd"),
            };
            let file = files.get(v.span.file as usize).map(String::as_str).unwrap_or("?");
            s.push_str(&format!(
                "  n{i} [label=\"{}\\n{}\\n{}:{}\", shape={shape}, color=\"{color}\"];\n", // not prose
                v.tag.as_str(),
                escape(&v.render(it)),
                escape(file),
                v.span,
            ));
        }
        for (g, (name, count)) in view.iter().flat_map(|view| view.groups.iter().enumerate()) {
            let id = self.vertices.len() + g;
            s.push_str(&format!("  n{id} [label=\"{}\\n{count} nodes\", shape=folder];\n", escape(name))); // not prose
        }
        for (from, on, arm) in self.view_controls(view) {
            s.push_str(&format!("  n{from} -> n{on} [style=dashed, color=\"#ff7f0e\", label=\"cd:{arm}\"];\n")); // not prose
        }
        for ((from, to), kind) in self.view_edges(view) {
            s.push_str(&format!("  n{from} -> n{to} [label=\"{}\"];\n", kind.names().join(","))); // not prose
        }
        s.push_str("}\n");
        s
    }

    /// The graph as JSON, cut down as `view` says: a group is a vertex tagged `package`, and `cds` and
    /// `within` name the node standing for theirs.
    pub fn to_json(&self, it: &Interner, files: &[String], view: Option<&View>) -> serde_json::Value {
        let stands = |id: NodeId| match view {
            Some(view) => view.node[id.index()].map(NodeId::at),
            None => Some(id),
        };
        let mut vertices: Vec<_> = self
            .vertices
            .iter()
            .enumerate()
            .filter(|&(i, _)| view.is_none_or(|view| view.node[i] == Some(i)))
            .map(|(i, v)| {
                let cds: Vec<_> =
                    v.cds.iter().filter_map(|cd| Some(ControlDep { on: stands(cd.on)?, arm: cd.arm })).collect();
                serde_json::json!({
                    "id": i,
                    "tag": v.tag.as_str(),
                    "name": v.render(it),
                    "file": files.get(v.span.file as usize),
                    "line": v.span.line,
                    "col": v.span.col,
                    "cds": cds,
                    "within": v.within.and_then(stands),
                })
            })
            .collect();
        for (g, (name, count)) in view.iter().flat_map(|view| view.groups.iter().enumerate()) {
            let id = self.vertices.len() + g;
            vertices.push(serde_json::json!({ "id": id, "tag": "package", "name": name, "count": count }));
        }
        let edges: Vec<_> = self
            .view_edges(view)
            .into_iter()
            .map(|((from, to), k)| serde_json::json!({ "from": from, "to": to, "types": k.names() }))
            .collect();
        serde_json::json!({ "vertices": vertices, "edges": edges })
    }
}

/// A graph cut down for reading: the node that stands for each vertex.
pub struct View {
    /// Per vertex: itself, the node `vertices.len() + g` of the group `g` it is summed into, or none.
    pub node: Vec<Option<usize>>,
    /// Each group's name and how many vertices it sums.
    pub groups: Vec<(String, usize)>,
}

impl View {
    /// The nodes an edge of the graph runs between here: none where an end is left out, or both are groups.
    pub fn drawn(&self, from: usize, to: usize) -> Option<(usize, usize)> {
        let (a, b) = (self.node[from]?, self.node[to]?);
        let vertices = self.node.len();
        (a < vertices || b < vertices).then_some((a, b))
    }
}

/// What each name calls, numbered as names are met. The part of a [`CallGraph`] a format
/// brings, stored as read and shared by every copy.
#[derive(Default, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(from = "(Vec<Sym>, Vec<u32>, Vec<u32>)", into = "(Vec<Sym>, Vec<u32>, Vec<u32>)")]
pub struct Calls {
    nodes: Vec<Sym>,
    /// Per node, where its calls end in `to`.
    ends: Vec<u32>,
    /// The nodes called, ascending per caller.
    to: Vec<u32>,
    /// Per name, by its number, its node ([`CallGraph::NONE`] for none).
    index: Vec<u32>,
}

impl Clone for Calls {
    fn clone(&self) -> Self {
        (self.nodes.clone(), self.ends.clone(), self.to.clone()).into()
    }
}

impl From<(Vec<Sym>, Vec<u32>, Vec<u32>)> for Calls {
    fn from((nodes, ends, to): (Vec<Sym>, Vec<u32>, Vec<u32>)) -> Self {
        let mut index = vec![CallGraph::NONE; nodes.iter().map(|s| s.0 as usize + 1).max().unwrap_or(0)];
        nodes.iter().enumerate().for_each(|(i, s)| index[s.0 as usize] = i as u32);
        Calls { nodes, ends, to, index }
    }
}

impl From<Calls> for (Vec<Sym>, Vec<u32>, Vec<u32>) {
    fn from(c: Calls) -> Self {
        (c.nodes, c.ends, c.to)
    }
}

impl Calls {
    /// What the texts of `macros` name.
    pub fn of<'t>(macros: impl Iterator<Item = (Sym, &'t [crate::engine::tex::Token])>) -> Calls {
        let mut graph = CallGraph::default();
        macros.for_each(|(name, text)| graph.define(name, text.iter().filter_map(|t| t.cs())));
        graph.finish();
        let (mut ends, mut to) = (Vec::new(), Vec::new());
        for i in 0..graph.len() {
            to.extend_from_slice(graph.calls(i));
            ends.push(to.len() as u32);
        }
        (graph.nodes.iter().copied().collect(), ends, to).into()
    }

    /// With each name's number as `to` gives it.
    pub fn renamed(&self, to: impl Fn(u32) -> u32) -> Calls {
        (self.nodes.iter().map(|s| Sym(to(s.0))).collect(), self.ends.clone(), self.to.clone()).into()
    }

    pub fn names(&self) -> &[Sym] {
        &self.nodes
    }

    fn get(&self, s: Sym) -> Option<usize> {
        self.index.get(s.0 as usize).filter(|&&i| i != CallGraph::NONE).map(|&i| i as usize)
    }

    /// The nodes `name`'s text names.
    pub fn called_by(&self, name: Sym) -> Option<&[u32]> {
        self.get(name).map(|i| self.calls(i))
    }

    fn calls(&self, i: usize) -> &[u32] {
        let from = if i == 0 { 0 } else { self.ends[i - 1] };
        &self.to[from as usize..self.ends[i] as usize]
    }
}

/// Calls between control-sequence names, from macro bodies rather than the [`DependencyGraph`],
/// so never-invoked macros are covered too. [`crate::analysis::machine::Analysis::calls`] holds a run's.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CallGraph {
    /// The format's: its nodes come first.
    #[serde(with = "crate::fixed::shared")]
    base: Rc<Calls>,
    /// The names past the base's.
    #[serde(with = "crate::fixed::flat")]
    nodes: crate::fixed::Chunked<Sym>,
    /// Per name, by its number, where its node past the base's stands ([`CallGraph::NONE`] for
    /// none): an array read, not a hash probe, on every call.
    #[serde(with = "crate::fixed::flat")]
    index: crate::fixed::Chunked<u32>,
    /// The calls of the nodes past the base's, in their order.
    #[serde(with = "crate::fixed::flat")]
    edges: crate::fixed::Chunked<Vec<u32>>,
    /// Per node of the base, where `anew` holds its calls ([`CallGraph::NONE`] if unchanged).
    /// Empty until one changes.
    #[serde(with = "crate::fixed::flat")]
    changed: crate::fixed::Chunked<u32>,
    #[serde(with = "crate::fixed::flat")]
    anew: crate::fixed::Chunked<Vec<u32>>,
    /// Per node, the [`CallGraph::turn`] its calls were last forgotten at ([`CallGraph::clear`]); 0 and past the end
    /// never. Not compared: it tells a name defined again to what it was from one left alone ([`CallGraph::spliced`]).
    #[serde(with = "crate::fixed::flat")]
    cleared: crate::fixed::Chunked<u32>,
    /// How often a name's calls were forgotten.
    turn: u32,
    /// While a package cache is captured: each distinct `node` and `add` since the last
    /// `clear` of its name, and every `clear`, in order.
    log: Option<(crate::fixed::LookupSet<CallEvent>, Vec<CallEvent>)>,
}

/// Equal where names are numbered alike and call alike. The lists skip chunks two copies share.
impl PartialEq for CallGraph {
    fn eq(&self, other: &Self) -> bool {
        if self.len() != other.len() || self.log != other.log {
            return false;
        }
        let one = Rc::ptr_eq(&self.base, &other.base);
        one && (&self.nodes, &self.edges, &self.changed, &self.anew)
            == (&other.nodes, &other.edges, &other.changed, &other.anew)
            || (0..self.len()).all(|i| self.name(i) == other.name(i) && self.calls(i) == other.calls(i))
    }
}

/// One change to a [`CallGraph`], as a package cache replays it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, serde::Deserialize)]
pub enum CallEvent {
    Node(Sym),
    Edge(Sym, Sym),
    Clear(Sym),
}

impl CallGraph {
    const NONE: u32 = u32::MAX;

    /// One that begins with a format's calls.
    pub fn over(base: Rc<Calls>) -> CallGraph {
        CallGraph { base, ..CallGraph::default() }
    }

    /// The calls of the format it began with.
    pub fn base(&self) -> &Calls {
        &self.base
    }

    pub fn len(&self) -> usize {
        self.base.nodes.len() + self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The name of node `i`.
    #[inline]
    pub fn name(&self, i: usize) -> Sym {
        match self.base.nodes.get(i) {
            Some(&s) => s,
            None => self.nodes[i - self.base.nodes.len()],
        }
    }

    /// Every node's name, in order.
    pub fn names(&self) -> impl Iterator<Item = Sym> + '_ {
        self.base.nodes.iter().chain(self.nodes.iter()).copied()
    }

    /// The nodes node `i` calls.
    #[inline]
    pub fn calls(&self, i: usize) -> &[u32] {
        match i.checked_sub(self.base.nodes.len()) {
            Some(own) => &self.edges[own],
            None => match self.changed.get(i) {
                Some(&at) if at != Self::NONE => &self.anew[at as usize],
                _ => self.base.calls(i),
            },
        }
    }

    /// Every call: who makes it and what it calls.
    pub fn edges(&self) -> impl Iterator<Item = (Sym, Sym)> + '_ {
        (0..self.len()).flat_map(move |i| self.calls(i).iter().map(move |&j| (self.name(i), self.name(j as usize))))
    }

    /// The names that call otherwise than in the format, in order, with what they call.
    pub fn own(&self) -> impl Iterator<Item = (Sym, Vec<Sym>)> + '_ {
        let n = self.base.nodes.len();
        let named = |i: usize| self.calls(i).iter().map(|&j| self.name(j as usize)).collect();
        (0..self.len())
            .filter(move |&i| i >= n || self.calls(i) != self.base.calls(i))
            .map(move |i| (self.name(i), named(i)))
    }

    /// Whether the run, not the format, gave node `i` its calls.
    pub fn changed(&self, i: usize) -> bool {
        i >= self.base.nodes.len() || self.changed.get(i).is_some_and(|&at| at != Self::NONE)
    }

    /// [`CallGraph::calls`] to change.
    fn calls_mut(&mut self, i: usize) -> &mut Vec<u32> {
        let n = self.base.nodes.len();
        if i >= n {
            return &mut self.edges[i - n];
        }
        if self.changed.is_empty() {
            self.changed.resize(n, Self::NONE);
        }
        if self.changed[i] == Self::NONE {
            self.changed[i] = self.anew.len() as u32;
            self.anew.push(self.base.calls(i).to_vec());
        }
        &mut self.anew[self.changed[i] as usize]
    }

    /// What has been recorded so far, in order.
    pub fn recorded(&self) -> &[CallEvent] {
        self.log.as_ref().map_or(&[][..], |(_, order)| &order[..])
    }

    /// Start recording, or stop and hand back what was recorded.
    pub fn record(&mut self, on: bool) -> Vec<CallEvent> {
        let previous = std::mem::replace(&mut self.log, on.then(Default::default));
        previous.map(|(_, order)| order).unwrap_or_default()
    }

    fn note(&mut self, event: CallEvent) {
        if let Some((seen, order)) = &mut self.log
            && (matches!(event, CallEvent::Clear(_)) || seen.insert(event))
        {
            order.push(event);
        }
    }

    /// Forget what `s` calls: a redefinition replaces it.
    pub fn clear(&mut self, s: Sym) {
        if let Some(i) = self.get(s) {
            if let Some((mut seen, order)) = self.log.take() {
                for &t in self.calls(i) {
                    seen.remove(&CallEvent::Edge(s, self.name(t as usize)));
                }
                self.log = Some((seen, order));
            }
            // Keeps the list's room for the new calls.
            if !self.calls(i).is_empty() {
                self.calls_mut(i).clear();
            }
            self.turn += 1;
            self.cleared.resize(i + 1, 0);
            self.cleared[i] = self.turn;
        }
        self.note(CallEvent::Clear(s));
    }

    pub fn turn(&self) -> u32 {
        self.turn
    }

    /// What `s` calls, where its calls were forgotten after `turn`.
    pub fn anew_since(&self, s: Sym, turn: u32) -> Option<Box<[Sym]>> {
        let i = self.get(s).filter(|&i| self.cleared.get(i).is_some_and(|&at| at > turn))?;
        Some(self.called_by(i))
    }

    /// The names `s` calls.
    pub fn callees(&self, s: Sym) -> Box<[Sym]> {
        self.get(s).map_or_else(Default::default, |i| self.called_by(i))
    }

    fn called_by(&self, i: usize) -> Box<[Sym]> {
        self.calls(i).iter().map(|&j| self.name(j as usize)).collect()
    }

    /// `s` was defined anew: it calls `callees` and nothing else.
    pub fn define(&mut self, s: Sym, callees: impl Iterator<Item = Sym>) {
        let from = self.node(s);
        self.clear(s);
        for callee in callees {
            self.add_to(from, s, callee);
        }
    }

    /// Apply a recorded change.
    pub fn replay(&mut self, event: CallEvent) {
        match event {
            CallEvent::Node(s) => {
                self.node(s);
            }
            CallEvent::Edge(from, to) => self.add(from, to),
            CallEvent::Clear(s) => self.clear(s),
        }
    }

    /// Room for the names below `n`: a copy grows no index.
    pub fn fit(&mut self, n: usize) {
        self.index.resize(self.index.len().max(n), Self::NONE);
    }

    pub fn node(&mut self, s: Sym) -> usize {
        self.note(CallEvent::Node(s));
        if let Some(i) = self.get(s) {
            return i;
        }
        let i = self.nodes.len();
        self.nodes.push(s);
        if self.index.len() <= s.0 as usize {
            self.index.resize(s.0 as usize + 1, Self::NONE);
        }
        self.index[s.0 as usize] = u32::try_from(i).expect("nodes fit u32");
        self.edges.push(Vec::new());
        self.base.nodes.len() + i
    }

    /// Whether `from` calls `to` already and no log waits for the edge.
    pub fn has(&self, from: Sym, to: Sym) -> bool {
        self.log.is_none() && self.links(from, to)
    }

    pub fn links(&self, from: Sym, to: Sym) -> bool {
        self.get(from).zip(self.get(to)).is_some_and(|(a, b)| self.calls(a).contains(&(b as u32)))
    }

    pub fn add(&mut self, from: Sym, to: Sym) {
        let a = self.node(from);
        self.add_to(a, from, to);
    }

    /// [`Self::add`] for `from`, whose node is `a`.
    fn add_to(&mut self, a: usize, from: Sym, to: Sym) {
        self.note(CallEvent::Edge(from, to));
        let b = self.node(to) as u32;
        // Called once per expansion: a repeated edge would grow without bound.
        if !self.calls(a).contains(&b) {
            self.calls_mut(a).push(b);
        }
    }

    /// This graph, with a run from `new` instead of `at` applied: `new`'s calls, plus what the
    /// run since `at` did to each name it touched. Names are only added and calls only cleared
    /// or grown, so the first `at.len()` names are `at`'s. A name the run cleared has the calls it left it,
    /// whatever it called before. `None` where the run added to a name whose calls `new` and `at` hold otherwise.
    pub fn spliced(&self, new: &CallGraph, at: &CallGraph) -> Option<CallGraph> {
        if new == at && new.turn == at.turn {
            return Some(self.clone());
        }
        let n = at.len();
        if self.len() < n || !self.names().take(n).eq(at.names()) {
            return None;
        }
        let mut out = new.clone();
        let log = out.log.take();
        // The names the run made, in the order it made them.
        for s in self.names().skip(n) {
            out.node(s);
        }
        for (i, s) in self.names().enumerate() {
            let cleared = self.cleared.get(i).and_then(|t| t.checked_sub(at.turn)).filter(|&t| t > 0);
            if i < n && cleared.is_none() && self.calls(i) == at.calls(i) {
                continue;
            }
            if cleared.is_none() && new.callees(s) != at.callees(s) {
                return None;
            }
            let to: Vec<u32> = self.called_by(i).iter().map(|&t| out.node(t) as u32).collect();
            let a = out.node(s);
            if out.calls(a) != to {
                *out.calls_mut(a) = to;
            }
            if let Some(after) = cleared {
                out.cleared.resize(a + 1, 0);
                out.cleared[a] = new.turn + after;
            }
        }
        out.turn = new.turn + (self.turn - at.turn);
        out.log = log;
        Some(out)
    }

    /// Collapse parallel edges once, after the run. The base's are.
    pub fn finish(&mut self) {
        for targets in self.edges.iter_mut().chain(self.anew.iter_mut()) {
            targets.sort_unstable();
            targets.dedup();
        }
    }

    pub fn get(&self, s: Sym) -> Option<usize> {
        self.base.get(s).or_else(|| {
            let own = *self.index.get(s.0 as usize).filter(|&&i| i != Self::NONE)?;
            Some(self.base.nodes.len() + own as usize)
        })
    }

    /// Directly or mutually recursive names: the strongly connected components that
    /// form a cycle of macros calling one another.
    pub fn recursive(&self) -> Vec<(Sym, Vec<Sym>)> {
        let mut out = Vec::new();
        strongly_connected(
            self,
            0..self.len(),
            |_| true,
            |component| {
                if self.cyclic(component) {
                    let cycle: Vec<Sym> = component.iter().map(|&node| self.name(node)).collect();
                    out.extend(component.iter().map(|&node| (self.name(node), cycle.clone())));
                }
            },
        );
        out
    }

    /// [`CallGraph::recursive`], only cycles whose names are all in `names`. The walk enters
    /// the format's graph only where those call one another in a circle.
    pub fn recursive_among(&self, names: impl Iterator<Item = Sym>) -> Vec<(Sym, Vec<Sym>)> {
        let inner: crate::fixed::LookupSet<Sym> = names.collect();
        let mut any = false;
        let roots = inner.iter().filter_map(|&s| self.get(s));
        strongly_connected(self, roots, |i| inner.contains(&self.name(i)), |component| any |= self.cyclic(component));
        let mut out = if any { self.recursive() } else { Vec::new() };
        out.retain(|(_, cycle)| cycle.iter().all(|s| inner.contains(s)));
        out
    }

    /// Whether the nodes of a strongly connected component call in a circle.
    fn cyclic(&self, component: &[usize]) -> bool {
        match *component {
            [only] => self.calls(only).contains(&(only as u32)),
            _ => true,
        }
    }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Tarjan's strongly connected components of the `inside` nodes reached from `roots`, each
/// handed to `each` before the components that reach it. Iterative, so a long call chain
/// cannot overflow the stack. One buffer serves all: a vector per component cost the lint
/// rule most of its browser time.
fn strongly_connected(
    graph: &CallGraph,
    roots: impl Iterator<Item = usize>,
    inside: impl Fn(usize) -> bool,
    mut each: impl FnMut(&[usize]),
) {
    const NONE: usize = usize::MAX;
    let n = graph.len();
    let (mut index, mut low, mut on) = (vec![NONE; n], vec![0; n], vec![false; n]);
    let (mut next, mut stack, mut frames, mut component) = (0, Vec::new(), Vec::new(), Vec::new());
    for root in roots {
        if index[root] != NONE {
            continue;
        }
        // A frame: the node and how many of its edges are done.
        frames.push((root, 0));
        (index[root], low[root], next) = (next, next, next + 1);
        stack.push(root);
        on[root] = true;
        while let Some(&mut (v, ref mut done)) = frames.last_mut() {
            if let Some(w) = graph.calls(v).get(*done).map(|&w| w as usize) {
                *done += 1;
                if !inside(w) {
                    continue;
                }
                if index[w] == NONE {
                    (index[w], low[w], next) = (next, next, next + 1);
                    stack.push(w);
                    on[w] = true;
                    frames.push((w, 0));
                } else if on[w] {
                    low[v] = low[v].min(index[w]);
                }
                continue;
            }
            frames.pop();
            if let Some(&(parent, _)) = frames.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if low[v] == index[v] {
                component.clear();
                while let Some(w) = stack.pop() {
                    on[w] = false;
                    component.push(w);
                    if w == v {
                        break;
                    }
                }
                each(&component);
            }
        }
    }
}

use crate::engine::tex::codec::{Packed, Packer, Unpacker};

impl Packed for CallEvent {
    fn pack(&self, to: &mut Packer) {
        let (kind, sym) = match *self {
            CallEvent::Node(sym) => (0, sym),
            CallEvent::Edge(sym, _) => (1, sym),
            CallEvent::Clear(sym) => (2, sym),
        };
        let n = to.sym(sym) << 2 | kind;
        to.num(n);
        if let CallEvent::Edge(_, callee) = self {
            callee.pack(to);
        }
    }
    #[inline]
    fn unpack(from: &mut Unpacker) -> Option<CallEvent> {
        let n = from.num()?;
        let sym = from.sym(n >> 2);
        Some(match n & 3 {
            0 => CallEvent::Node(sym),
            1 => CallEvent::Edge(sym, Sym::unpack(from)?),
            _ => CallEvent::Clear(sym),
        })
    }
}

#[cfg(test)]
mod scc_tests {
    #[test]
    fn components_close_before_what_reaches_them() {
        // 0 -> 1 <-> 2, 3 -> 3, 4 alone.
        let mut graph = super::CallGraph::default();
        (0..5).for_each(|s| _ = graph.node(crate::engine::tex::Sym(s)));
        for (from, to) in [(0, 1), (1, 2), (2, 1), (3, 3)] {
            graph.add(crate::engine::tex::Sym(from), crate::engine::tex::Sym(to));
        }
        let mut found: Vec<Vec<usize>> = Vec::new();
        super::strongly_connected(&graph, 0..5, |_| true, |c| found.push(c.to_vec()));
        found.iter_mut().for_each(|c| c.sort());
        assert_eq!(found, [vec![1, 2], vec![0], vec![3], vec![4]]);
    }
}

#[cfg(test)]
mod vertices_only_tests {
    use super::{DependencyGraph, EdgeKind, VertexTag};
    use crate::engine::tex::{Span, Sym};

    /// A kernel build keeps only vertices, as its graph is dropped once cached. Ids must
    /// match a full graph's, since the run keeps them, while no edge is stored.
    #[test]
    fn a_vertices_only_graph_numbers_vertices_as_a_full_one_and_keeps_no_edges() {
        let build = |vertices_only| {
            let mut g = DependencyGraph { vertices_only, ..Default::default() };
            let at = |line| Span { file: 1, line, col: 0 };
            let a = g.push(VertexTag::MacroCall, Sym(1), at(1), None, &[]);
            g.set_reader(Some(a));
            let b = g.push(VertexTag::MacroCall, Sym(2), at(2), Some(a), &[]);
            let again = g.push(VertexTag::MacroCall, Sym(2), at(2), Some(a), &[]);
            g.edge(a, b, EdgeKind::READS);
            g.made_by(b, a);
            g.note_extent(at(1), 5);
            ((a, b, again, g.len()), g.edge_count(), g.maker(b))
        };
        let (full, lean) = (build(false), build(true));
        assert_eq!(full.0, lean.0);
        assert!(full.1 > 0 && full.2.is_some());
        assert_eq!((lean.1, lean.2), (0, None));
    }
}

#[cfg(test)]
mod call_splice_tests {
    use super::{CallGraph, Calls};
    use crate::engine::tex::Sym;

    /// A graph from `(from, to)` calls, in order.
    fn graph(calls: &[(u32, u32)]) -> CallGraph {
        let mut g = CallGraph::default();
        calls.iter().for_each(|&(a, b)| g.add(Sym(a), Sym(b)));
        g
    }

    /// A rerun resuming at a later state takes its start's calls plus the last run's rest.
    /// Pins that the splice need not see both starts equal: a build file missing in the
    /// first run left a macro calling an unknown name, so no rerun went on from it.
    #[test]
    fn a_spliced_call_graph_keeps_this_runs_start_and_the_rests_calls() {
        let (at, new) = (graph(&[(1, 2), (3, 9)]), graph(&[(1, 2)]));
        let mut rest = at.clone();
        rest.add(Sym(4), Sym(1));
        rest.add(Sym(1), Sym(5));
        let spliced = rest.spliced(&new, &at).expect("the rest left 3 alone");
        let mut full = new.clone();
        full.add(Sym(4), Sym(1));
        full.add(Sym(1), Sym(5));
        assert!(spliced == full, "the splice is the graph the run from `new` makes");
        // The rest adds to a name both starts recorded otherwise: unknown here, so refused.
        rest.add(Sym(3), Sym(1));
        assert!(rest.spliced(&new, &at).is_none());
    }

    /// What the rest defines anew calls what it was given there, whatever either start had it call.
    /// Bug pinned: a name the rest defined again to just what it was before (a font selected last) counted as left
    /// alone, so after an edit it kept the calls of the edit's start.
    #[test]
    fn a_spliced_call_graph_takes_what_the_rest_defined_again() {
        let (at, new) = (graph(&[(1, 2), (3, 9)]), graph(&[(1, 5), (3, 9)]));
        let mut rest = at.clone();
        rest.define(Sym(1), [Sym(2)].into_iter());
        assert!(rest == at, "defined again to what it was");
        let spliced = rest.spliced(&new, &at).expect("the rest's own definition stands");
        assert_eq!(spliced.edges().collect::<Vec<_>>(), [(Sym(1), Sym(2)), (Sym(3), Sym(9))]);
        // a state after the splice still tells the name was defined since
        let onto = spliced.spliced(&graph(&[(1, 9), (3, 9)]), &new).expect("its own definition stands again");
        assert_eq!(onto.edges().collect::<Vec<_>>(), [(Sym(1), Sym(2)), (Sym(3), Sym(9))]);
    }

    /// A graph over a format's shared calls equals one that made them itself, after any change.
    /// Pins that the shared base stays untouched.
    #[test]
    fn a_graph_over_a_formats_calls_is_one_that_made_them_itself() {
        use crate::engine::tex::{Span, Tok, Token};
        let text = |names: &[u32]| -> Vec<Token> {
            names.iter().map(|&n| Token::new(Tok::Cs(Sym(n)), Span::default())).collect()
        };
        // 7 and 8 call each other, 9 calls itself.
        let macros =
            [(Sym(7), text(&[8, 2, 8])), (Sym(8), text(&[7])), (Sym(9), text(&[9, 1])), (Sym(3), text(&[2, 7]))];
        let calls = || macros.iter().map(|(name, text)| (*name, &text[..]));
        let base = std::rc::Rc::new(Calls::of(calls()));
        let mut own = CallGraph::default();
        calls().for_each(|(name, text)| own.define(name, text.iter().filter_map(|t| t.cs())));
        own.finish();
        let mut over = CallGraph::over(base.clone());
        assert!(over == own, "the start");
        type Change = fn(&mut CallGraph);
        let changes: [(&str, Change); 6] = [
            ("a call more", |g| g.add(Sym(3), Sym(9))),
            ("a known call", |g| g.add(Sym(7), Sym(8))),
            ("a new name", |g| g.add(Sym(20), Sym(3))),
            ("a circle through a new name", |g| g.add(Sym(2), Sym(20))),
            ("redefined", |g| g.define(Sym(8), [Sym(30), Sym(1)].into_iter())),
            ("forgotten", |g| g.clear(Sym(9))),
        ];
        for (what, change) in changes {
            let before = (over.clone(), own.clone());
            [&mut over, &mut own].into_iter().for_each(change);
            assert!(over == own, "{what}");
            assert_eq!(over.recursive(), own.recursive(), "{what}");
            let spliced = over.spliced(&before.0, &before.0).expect("the same start");
            assert!(spliced == own, "{what}, spliced");
            for s in 0..40 {
                assert_eq!(over.get(Sym(s)), own.get(Sym(s)), "{what}: {s}");
            }
        }
        [&mut over, &mut own].into_iter().for_each(CallGraph::finish);
        assert!(over == own, "finished");
        let kept: CallGraph = postcard::from_bytes(&postcard::to_allocvec(&over).unwrap()).unwrap();
        assert!(kept == own && kept.get(Sym(20)) == own.get(Sym(20)), "stored");
        assert!(CallGraph::over(base) == CallGraph::over(Calls::of(calls()).into()), "the shared calls are untouched");
    }

    /// Circles among some names equal the whole graph's circles filtered to them. A circle
    /// leaving the asked names is none of theirs.
    #[test]
    fn circles_among_some_names_are_the_whole_graphs_that_stay_within_them() {
        let g = graph(&[(1, 2), (2, 1), (2, 3), (3, 4), (4, 3), (5, 5), (6, 1), (4, 5)]);
        for asked in 0u32..1 << 7 {
            let within = |s: &Sym| asked >> s.0 & 1 == 1;
            let mut whole = g.recursive();
            whole.retain(|(_, cycle)| cycle.iter().all(within));
            assert_eq!(g.recursive_among((0..7).map(Sym).filter(within)), whole, "{asked:b}");
        }
    }

    /// Nodes are found by name number through the dense index. A name never added is no node,
    /// whether below or past the highest added one.
    #[test]
    fn a_call_graph_finds_its_nodes_by_name_number() {
        let g = graph(&[(3000, 2), (2, 3000)]);
        assert_eq!((g.get(Sym(3000)), g.get(Sym(2))), (Some(0), Some(1)));
        assert_eq!((g.get(Sym(5)), g.get(Sym(5000))), (None, None));
        assert!(g.has(Sym(2), Sym(3000)) && !g.has(Sym(2), Sym(5)));
    }
}

#[cfg(test)]
mod seeded {
    use super::*;

    /// A stored table is mapped by what its numbers mean, as names and vertices renumber on
    /// read. Bug pinned: storing bare slots counted one name's definitions for another after a resume.
    #[test]
    fn a_table_by_number_is_stored_by_what_its_numbers_mean() {
        let (mut made, mut defs) = (Dense::<NodeId, NodeId>::default(), Dense::<Sym, u32>::default());
        made.set(NodeId(0), NodeId(2));
        made.set(NodeId(2), NodeId(1));
        defs.add(Sym(3), 2);
        defs.add(Sym(3), 1);
        assert_eq!(postcard::to_allocvec(&defs), postcard::to_allocvec(&vec![(Sym(3), 3u32)]));
        let bytes = crate::engine::env::renumbered(vec![5, 6, 4], || postcard::to_allocvec(&made)).expect("all mapped");
        let back: Dense<NodeId, NodeId> = postcard::from_bytes(&bytes.expect("encodes")).expect("decodes");
        assert_eq!(back.iter().collect::<Vec<_>>(), [(NodeId(4), NodeId(6)), (NodeId(5), NodeId(4))]);
    }

    fn at(file: FileId, line: u32) -> Span {
        Span { file, line, col: 1 }
    }

    fn call(g: &mut DependencyGraph, file: FileId, line: u32, name: u32) -> NodeId {
        g.push(VertexTag::MacroCall, Sym(name), at(file, line), None, &[])
    }

    /// A seeded vertex made during a capture counts as made there, though its number is low.
    /// Bug pinned: the capture judged by number (`id >= first_new`), so it stored such a
    /// vertex as pre-load, and a replay would then miss it and its edges.
    #[test]
    fn a_seeded_vertex_made_during_a_capture_counts_as_made_there() {
        let mut end = DependencyGraph::default();
        let (a, b, c) = (call(&mut end, 1, 1, 1), call(&mut end, 1, 2, 2), call(&mut end, 1, 3, 3));
        let mut g = DependencyGraph::default();
        assert_eq!(call(&mut g, 1, 1, 1), a);
        assert!(g.seed(&end, |_| false, None).is_ok());
        assert_eq!((g.len(), g.made()), (3, 1));
        assert_eq!(g.find(at(1, 2), Sym(2), VertexTag::MacroCall), None, "a seeded vertex stands for nothing yet");
        let d = call(&mut g, 1, 9, 4);
        assert_eq!(d, NodeId::at(3), "a new vertex comes after the seeded ones");
        // A capture begins here: what it makes is stamped from here on.
        let first_new = g.made() as u32;
        let len_then = g.len();
        assert_eq!(call(&mut g, 1, 3, 3), c, "a seeded site keeps its number");
        assert!(c.index() < len_then, "its number is below the capture's start");
        assert!(g.stamp(c) >= first_new, "made during the capture");
        assert!(g.stamp(a) < first_new && g.stamp(d) < first_new);
        // Compacted, the made ones are numbered in the order they were made; `b` never was.
        let map = g.compaction().expect("seeded");
        assert_eq!(map, vec![0, u32::MAX, 2, 1]);
        let compact = g.compacted(&map);
        assert_eq!(compact.len(), 3);
        assert_eq!(compact.find(at(1, 3), Sym(3), VertexTag::MacroCall), Some(NodeId::at(2)));
        let _ = b;
        // A later run with the same numbers: only what it holds otherwise is written, and the graph is the same.
        let mut next = g.clone();
        next.edge(d, c, EdgeKind::READS);
        next.vertices[c.index()].span = at(1, 4);
        next.sites.remove(&(at(1, 3), Sym(3), VertexTag::MacroCall));
        next.sites.insert_mut((at(1, 4), Sym(3), VertexTag::MacroCall), c);
        let (after, rows) = next.compacted_after(&map, &g, &compact).expect("the same numbers");
        assert!(after == next.compacted(&map) && after != compact);
        assert_eq!(rows, 2, "a vertex and the edges of another");
    }

    /// Build-file vertices match by kind and order, not place: the k-th call of a name is the
    /// last run's k-th, as [`DependencyGraph::renumbering`]. Bug pinned: matching by place
    /// alone, one more `.aux` line numbered every later one apart.
    #[test]
    fn a_seeded_vertex_in_a_build_file_is_taken_by_kind_and_order() {
        let mut end = DependencyGraph::default();
        let first = call(&mut end, 7, 1, 5);
        let second = call(&mut end, 7, 2, 5);
        let mut g = DependencyGraph::default();
        assert!(g.seed(&end, |f| f == 7, None).is_ok());
        let new_line = call(&mut g, 7, 1, 6);
        assert_eq!(new_line, NodeId::at(2), "another name is new");
        assert_eq!(call(&mut g, 7, 2, 5), first, "the first of its kind, moved a line down");
        assert_eq!(call(&mut g, 7, 3, 5), second);
        assert_eq!(g.find(at(7, 2), Sym(5), VertexTag::MacroCall), Some(first));
        assert_eq!(g.made(), 3);
    }

    /// A site made after an unmade vertex of its kind named that one must name the made vertex.
    /// Bug pinned: the stale site made a later rejoin make the unmade one too, so one site held two vertices.
    #[test]
    fn a_site_names_the_vertex_made_there_though_another_stood_there() {
        let mut first = DependencyGraph::default();
        call(&mut first, 7, 4, 5);
        call(&mut first, 7, 5, 5);
        let mut end = DependencyGraph::default();
        assert!(end.seed(&first, |f| f == 7, None).is_ok());
        let a = call(&mut end, 7, 5, 5);
        assert_eq!(a, NodeId::at(0), "the first of its kind, a line down");
        let mut g = DependencyGraph::default();
        assert!(g.seed(&end, |f| f == 7, None).is_ok());
        assert_eq!(call(&mut g, 7, 5, 5), a);
        assert_eq!(g.find(at(7, 5), Sym(5), VertexTag::MacroCall), Some(a));
        assert_eq!(call(&mut g, 7, 5, 5), a, "met again: the same vertex");
        assert_eq!(g.made(), 1);
    }

    /// Seeding hands a site, named by an unmade vertex at the resumed state, to the end's new
    /// vertex there. Bug pinned: such a site refused the whole seed, so a thesis's fourth run
    /// fell back to renumbering and was refused as too big.
    #[test]
    fn a_seed_takes_a_site_an_unmade_vertex_named_at_the_resumed_state() {
        let mut before = DependencyGraph::default();
        let x = call(&mut before, 7, 4, 5);
        let mut end = DependencyGraph::default();
        assert!(end.seed(&before, |f| f == 7, None).is_ok());
        let resumed = end.clone();
        assert_eq!(call(&mut end, 7, 3, 5), x, "the first of its kind, a line up");
        let y = call(&mut end, 7, 4, 5);
        assert_eq!(y, NodeId::at(1), "its old line is new");
        let mut g = resumed;
        assert_eq!(g.seed(&end, |f| f == 7, None), Ok(()));
        assert_eq!(g.len(), 2);
        assert_eq!(call(&mut g, 7, 3, 5), x);
        assert_eq!(call(&mut g, 7, 4, 5), y, "numbered as the last run did");
        assert_eq!(g.made(), 2);
    }

    /// Edits are typed one after another, each run from an earlier state of the run before, whose vertices it
    /// numbers alike. Bug pinned: the first edit's own vertices were not among them, so the second edit gave their
    /// numbers to others, met no state of the last run and ran to the document's end.
    #[test]
    fn an_edits_run_numbers_what_the_edit_before_made() {
        let mut first = DependencyGraph::default();
        let (x, y) = (call(&mut first, 1, 1, 5), call(&mut first, 1, 9, 5));
        let mut state = DependencyGraph::default();
        assert!(state.seed(&first, |_| false, None).is_ok());
        let mut end = state.clone();
        assert_eq!(call(&mut end, 1, 1, 5), x);
        let own = call(&mut end, 1, 2, 5);
        assert_eq!(call(&mut end, 1, 9, 5), y);
        let mut next = state;
        next.goes_on(&end, |_| false, None);
        assert_eq!(call(&mut next, 1, 4, 5), NodeId::at(3), "a new one comes after them");
        assert_eq!(call(&mut next, 1, 2, 5), own);
        assert!(next.holds(&end));
    }

    fn under(g: &mut DependencyGraph, line: u32, on: &[(NodeId, u32)]) -> NodeId {
        let cds: Vec<ControlDep> = on.iter().map(|&(on, arm)| ControlDep { on, arm }).collect();
        g.push(VertexTag::MacroCall, Sym(line), at(1, line), None, &cds)
    }

    /// Past the cap one vertex stands for every new site, so only what all of them depend on is its
    /// condition, and each caller has an edge to it. Bug pinned: it kept the first site's conditions, and two things
    /// that can be in one run looked as if they could not.
    #[test]
    fn the_vertex_past_the_cap_stands_for_every_site_it_is_given_for() {
        let mut g = DependencyGraph::with_cap(3);
        let (test, caller) = (under(&mut g, 1, &[]), under(&mut g, 2, &[]));
        let shared = under(&mut g, 3, &[(test, 0)]);
        assert!(g.full());
        g.set_reader(Some(caller));
        assert_eq!(under(&mut g, 4, &[]), shared);
        assert_eq!(g.vertex(shared).expect("made").cds, []);
        assert!(g.outgoing(caller).iter().any(|e| e.0 == shared && e.1.intersects(EdgeKind::EXPANDS)));
    }

    /// A graph renumbered for its file still stands for all sites past the cap by one vertex, and says it is
    /// not whole. Bug pinned: a rerun's stored graph said it was.
    #[test]
    fn a_compacted_graph_that_was_full_stays_full() {
        let mut g = DependencyGraph::with_cap(2);
        assert!(g.seed(&DependencyGraph::with_cap(2), |_| false, None).is_ok());
        (1..4).for_each(|line| _ = under(&mut g, line, &[]));
        assert!(g.full());
        assert!(g.compacted(&g.compaction().expect("seeded")).full());
    }

    /// A run that takes over a stretch of the last one ends as if it had run it: a vertex it made before and
    /// the stretch made too was met twice, and keeps the conditions both visits had. Bug pinned: it kept its own.
    #[test]
    fn a_vertex_made_here_and_in_the_stretch_taken_over_keeps_what_both_visits_depend_on() {
        let mut last = DependencyGraph::default();
        let test = under(&mut last, 1, &[]);
        under(&mut last, 2, &[]);
        let mut c = DependencyGraph::default();
        under(&mut c, 1, &[]);
        assert!(c.seed(&last, |_| false, None).is_ok());
        let (mut here, mut t) = (c.clone(), c.clone());
        let met = under(&mut here, 2, &[(test, 0)]);
        assert_eq!(under(&mut t, 2, &[]), met);
        let end = here.rejoined_alike(&c, &t).expect("alike");
        assert_eq!(end.vertex(met).expect("made").cds, []);
    }

    /// After an edit moved a call, a call at its old place is another one. Bug pinned: the row of the old
    /// place still answered, with the vertex that stands elsewhere now.
    #[test]
    fn a_call_where_a_moved_one_stood_is_a_new_vertex() {
        let ask =
            |g: &mut DependencyGraph, line| g.call(VertexTag::MacroCall, Sym(1), at(1, line), None, &[], (&[], 0)).0;
        let (mut end, mut new) = (DependencyGraph::default(), DependencyGraph::default());
        let moved = ask(&mut end, 1);
        let before = end.clone();
        assert_eq!(ask(&mut new, 2), moved);
        assert!(end.splice(&new, &before, |_| true));
        assert_eq!(ask(&mut end, 2), moved);
        assert_ne!(ask(&mut end, 1), moved);
    }

    /// An unmade vertex that moves to a new site leaves its old site to the made one there.
    #[test]
    fn an_unmade_vertex_that_moves_leaves_its_old_site_to_the_made_one() {
        let mut before = DependencyGraph::default();
        let (x, y) = (call(&mut before, 7, 3, 5), call(&mut before, 7, 4, 5));
        let mut end = DependencyGraph::default();
        assert!(end.seed(&before, |f| f == 7, None).is_ok());
        assert_eq!(call(&mut end, 7, 4, 5), x, "the first of its kind, a line down");
        let mut g = end.clone();
        assert_eq!(call(&mut end, 7, 6, 5), y);
        assert_eq!(g.seed(&end, |f| f == 7, None), Ok(()));
        assert_eq!(g.find(at(7, 4), Sym(5), VertexTag::MacroCall), Some(x));
        assert_eq!(call(&mut g, 7, 6, 5), y);
    }
}
