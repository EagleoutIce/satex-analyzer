//! The dependency graph: vertices, edges, data and control dependencies.

use crate::fixed::{HashMap, LookupMap};

pub(crate) mod edges;

use serde::Serialize;

use crate::engine::env::NodeId;
use crate::engine::tex::{FileId, Interner, Span, Sym};

named_enum! {
    /// What kind of program point a [`Vertex`] stands for: a value, a use, a
    /// macro call, or the definition of a variable or macro.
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

/// How one [`Vertex`] depends on another, as a bit set so that parallel edges
/// between the same two vertices collapse into one. [`DependencyGraph::slice_until`]
/// filters a walk by which kinds it follows.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Serialize, serde::Deserialize)]
pub struct EdgeKind(pub u16);

impl EdgeKind {
    pub const READS: EdgeKind = EdgeKind(1 << 0);
    pub const DEFINED_BY: EdgeKind = EdgeKind(1 << 1);
    pub const EXPANDS: EdgeKind = EdgeKind(1 << 2);
    pub const ARGUMENT: EdgeKind = EdgeKind(1 << 3);
    pub const SIDE_EFFECT_ON_CALL: EdgeKind = EdgeKind(1 << 4);
    pub const CONTROL: EdgeKind = EdgeKind(1 << 5);
    /// Given to [`DependencyGraph::edge`] with `READS`: a name a macro body
    /// mentions, which it depends on without reading it when it is made,
    /// so no call that made the name is charged.  Never stored.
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

/// One branch a [`Vertex`] depends on: the vertex `on` that decided it, and
/// whether this path was the one `taken`. Recorded when a conditional is
/// undecided and every arm is analyzed in turn.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, serde::Deserialize)]
pub struct ControlDep {
    pub on: NodeId,
    pub taken: bool,
}

/// One node of the [`DependencyGraph`]: a control sequence or key, tagged with
/// a [`VertexTag`], at the [`Span`] it was seen.
#[derive(PartialEq, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Vertex {
    pub tag: VertexTag,
    pub name: Sym,
    pub key: bool,
    pub span: Span,
    pub cds: Vec<ControlDep>,
    /// Enclosing macro definition, if the vertex was created while expanding
    /// one; the analogue of flowR's `subflow`.
    pub within: Option<NodeId>,
}

/// The program's dependency graph: [`Vertex`]es for definitions, calls and
/// uses, connected by [`EdgeKind`] edges. [`DependencyGraph::slice_until`] is what
/// `satex slice` walks.
#[derive(PartialEq, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct DependencyGraph {
    /// Shared in chunks by checkpoints and forks, stored as a plain list.
    #[serde(with = "crate::fixed::flat")]
    pub vertices: crate::fixed::Chunked<Vertex>,
    /// `limits.vertices` (0: none): past it a new site shares one overflow vertex, so
    /// the graph stops growing while the analysis goes on.
    pub cap: usize,
    overflow: Option<NodeId>,
    /// Outgoing edges, indexed by source vertex, kept here or by a worker ([`edges::Edges`]).
    edges: edges::Edges,
    /// One vertex per source site.  A macro body that is read several times —
    /// because a package is analyzed under both arms of an undecided
    /// conditional, or because a loop is unrolled — describes the same
    /// program point every time.
    sites: crate::fixed::HotMap<(Span, Sym, VertexTag), NodeId>,
    /// The last line a construct that began at a span reached, for the ones
    /// whose arguments ran past their own line.  Only spans that reach
    /// further than their own line are in here.
    extents: HashMap<Span, u32>,
    /// The call read from a file whose expansion last ran a definition site.
    /// A definition vertex stands for its site in every expansion that runs
    /// it, so what reads the definition reads the call that made it now.
    made_by: LookupMap<NodeId, NodeId>,
    /// How many times each name has been defined so far, counting every run of a
    /// definition site.
    defs_of: LookupMap<Sym, u32>,
    /// The call read from a file whose expansion is running, if any: what
    /// it reads is read on behalf of that call.  Set through
    /// [`DependencyGraph::set_reader`].
    pub reader: Option<NodeId>,
    /// For each call that was [`DependencyGraph::reader`]: how many vertices
    /// there were when it last stopped being it.  A vertex made later is
    /// nothing its expansion can have read.
    ends: HashMap<NodeId, NodeId>,
    /// While a package cache is being captured: the vertices it reached, new
    /// or not, in the order it first reached them.
    touched: Option<(crate::fixed::HashSet<NodeId>, Vec<NodeId>)>,
    /// The call read from a file when each touched vertex was first
    /// reached, in the same order.
    touched_readers: Vec<Option<NodeId>>,
    /// While a package cache is being captured: every edge added, in order,
    /// with the call a read was charged to, and each `made_by` among them
    /// as an edge of no kind; every extent noted.
    log: Option<GraphLog>,
    /// Vertices only, no edges, extents or makers: set while building a
    /// kernel whose graph is dropped once it is cached, which reads none of them.
    #[serde(skip)]
    pub vertices_only: bool,
    #[serde(skip)]
    rows: CallRows,
}

/// What a macro call did to the graph when it was last met at a site ([`DependencyGraph::call`]):
/// the site, the call being read for, the definitions read, the count of maker changes, and
/// the call's vertex.
type CallRow = ((Span, Sym, Option<NodeId>, [NodeId; 2], usize, u64), NodeId);

/// One [`CallRow`] per site, found by the site in one probe, and the count of maker changes
/// ([`DependencyGraph::made_by`]). No part of what a graph is: every two are equal, a copy
/// starts empty, none is stored.
#[derive(Default)]
struct CallRows(Vec<Option<CallRow>>, u64);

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
pub(crate) fn use_call_rows(on: bool) {
    ROWS.set(on);
}

#[derive(PartialEq, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct GraphLog {
    pub edges: Vec<(NodeId, NodeId, EdgeKind, Option<NodeId>)>,
    /// Reads linked to whatever defines a name, not to particular vertices:
    /// where among the edges, from what, which name, charged to which call.
    pub links: Vec<(usize, NodeId, Sym, Option<NodeId>, EdgeKind)>,
    /// Set while such a read's own edges are made, which are not logged.
    pub linking: bool,
    pub extents: Vec<(Span, u32)>,
}

impl DependencyGraph {
    pub fn probe(&self) -> Vec<(&'static str, usize)> {
        crate::probe_sz!("g.vertices" => self.vertices, "g.edges" => self.edges, "g.sites" => self.sites, "g.extents" => self.extents, "g.made_by" => self.made_by, "g.defs_of" => self.defs_of, "g.ends" => self.ends, "g.touched" => self.touched, "g.touched_readers" => self.touched_readers, "g.log" => self.log)
    }
}

impl Vertex {
    /// How the name should be written: `\foo` for a control sequence, the
    /// bare text for a key.
    pub fn render(&self, it: &Interner) -> String {
        if self.key { it.name(self.name).to_string() } else { it.cs(self.name) }
    }
}

/// What keeps a slice from following every edge: a last vertex, and the file
/// whose calls a body vertex answers to.
pub struct SliceBound {
    pub limit: NodeId,
    pub home: Option<crate::engine::tex::FileId>,
    /// Calls reached only through what they define, never as a whole: a
    /// load is used by way of its file's definitions.
    pub opaque: crate::fixed::HashSet<NodeId>,
}

/// Definitions after which a name counts as scratch state.
const SCRATCH_DEFS: u32 = 16;

impl DependencyGraph {
    /// After an edit: `self`, the last run's graph at its end, takes this run's vertices up
    /// to where both runs met (`new`) for the ones the last run had there (`at`). The runs made
    /// the same vertices up to there, apart from where on the `edited` lines a vertex sits, and
    /// the rest changed none of those. `false`, with `self` unchanged, otherwise. Edges may
    /// differ (a build file read anew links its reads otherwise): the end takes this run's and
    /// what the rest added ([`edges::Edges::splice`]).
    ///
    /// `sites` and `wide` are not compared: both follow from what is. A site is its vertex's
    /// span, name and tag ([`DependencyGraph::push_site`], vertices are never removed or renamed),
    /// so the sites differ exactly where the vertices do; `wide` indexes `out`. Only the
    /// vertices that differ are read and written, so the cost is the edit's, not the graph's.
    pub(crate) fn splice(&mut self, new: &Self, at: &Self, edited: impl Fn(&Span) -> bool) -> bool {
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
        for i in moves {
            self.vertices[i].span = new.vertices[i].span;
            self.sites.insert_mut(site(&new.vertices[i]), NodeId::at(i));
        }
        // Edges and the reads' ends: this run's, and what the last run's rest added to them.
        self.edges.splice(&new.edges, &at.edges);
        let rest: Vec<(NodeId, NodeId)> =
            self.ends.iter().filter(|(k, v)| at.ends.get(*k) != Some(*v)).map(|(k, v)| (*k, *v)).collect();
        self.ends = new.ends.clone();
        self.ends.extend(rest);
        self.extents.retain(|k, _| !edited(k));
        self.extents.extend(new.extents.iter().filter(|(k, _)| edited(k)).map(|(k, v)| (*k, *v)));
        true
    }

    /// Each vertex of `t`, which a run made from `c` on, by the number this graph's run gives it.
    /// That run met `c`'s state numbered apart. A vertex is its site, so one `c` holds is the one
    /// here at its site. In a `loose` file (one the build writes, whose lines move from run to
    /// run) it is the one of its name and tag there that comes as often before, where both runs
    /// made as many of them. One made since is made anew past this graph's, in the same order.
    /// A vertex of `c` with none here maps to `u32::MAX`: any state or edge naming it refuses
    /// later. `None` where two have one, or one made since has a site here.
    pub(crate) fn renumbering(&self, c: &Self, t: &Self, loose: impl Fn(FileId) -> bool) -> Option<Vec<u32>> {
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
        let mut there: HashMap<_, usize> = HashMap::default();
        for v in c.vertices.iter().filter(|v| loose(v.span.file)) {
            *there.entry(kin(v)).or_default() += 1;
        }
        let mut seen: HashMap<_, usize> = HashMap::default();
        let mut taken = vec![false; self.vertices.len()];
        let mut map = Vec::with_capacity(t.vertices.len());
        for v in c.vertices.iter() {
            let a = match loose(v.span.file) {
                true => {
                    let k = seen.entry(kin(v)).or_default();
                    *k += 1;
                    let mine = here.get(&kin(v)).filter(|h| h.len() == there[&kin(v)]);
                    mine.map(|h| h[*k - 1])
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

    /// This graph, at the state a run met numbered apart (`c`), with what the run went on to
    /// make from `c` to `t` added under the numbers `map` gives ([`DependencyGraph::renumbering`]).
    /// A vertex, edge kind, maker or end the stretch added is added here. `None` where the
    /// stretch changed a vertex this graph holds otherwise, or ends a read before `c`'s last vertex.
    pub(crate) fn rejoined(&self, c: &Self, t: &Self, map: &[u32]) -> Option<Self> {
        let n = c.vertices.len();
        let quiet = |g: &Self| g.touched.is_none() && g.log.is_none() && !g.vertices_only && g.cap == self.cap;
        if ![c, t].iter().all(|g| quiet(g)) || !quiet(self) {
            return None;
        }
        let get = |b: NodeId| map.get(b.index()).copied().filter(|&a| a != u32::MAX).map(NodeId);
        let vertex = |v: &Vertex| {
            let cds =
                v.cds.iter().map(|d| Some(ControlDep { on: get(d.on)?, taken: d.taken })).collect::<Option<_>>()?;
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
        // A site met again keeps only the branches every visit had ([`DependencyGraph::push_site`]).
        for b in t.vertices.differing(&c.vertices, |x, y| x == y).into_iter().filter(|&b| b < n) {
            let a = get(NodeId::at(b))?.index();
            if Some(&end.vertices[a]) != vertex(&c.vertices[b]).as_ref() {
                return None;
            }
            end.vertices[a] = vertex(&t.vertices[b])?;
        }
        // An edge only ever gains kinds ([`edges::Edges::splice`]).
        let (te, ce) = (t.edges.table(), c.edges.table());
        let mut added = Vec::new();
        for b in te.differing(ce, |x, y| x == y) {
            let (Some(slot), was) = (te.get(b), ce.get(b)) else { continue };
            let from = get(NodeId::at(b))?;
            for &(to, kind) in slot {
                let had = was.and_then(|w| w.iter().find(|(x, _)| *x == to)).map_or(0, |(_, k)| k.0);
                if kind.0 & !had != 0 {
                    added.push((from, get(to)?, EdgeKind(kind.0 & !had)));
                }
            }
        }
        for (from, to, kind) in added {
            end.edges.add(from, to, kind);
        }
        for (k, v) in t.extents.iter().filter(|(k, v)| c.extents.get(*k) != Some(*v)) {
            end.extents.insert(*k, *v);
        }
        for (k, v) in t.made_by.iter().filter(|(k, v)| c.made_by.get(*k) != Some(*v)) {
            end.made_by.insert(get(*k)?, get(*v)?);
        }
        for (s, k) in t.defs_of.iter() {
            *end.defs_of.entry(*s).or_default() += k.saturating_sub(c.defs_of.get(s).copied().unwrap_or(0));
        }
        // An end counts the vertices made by then: one past `c`'s last is one past this graph's.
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
        self.touch(id);
        id
    }

    /// A vertex a replayed segment reached: reached by a recording around it too.
    pub fn reach(&mut self, id: NodeId) {
        self.touch(id);
    }

    fn touch(&mut self, id: NodeId) {
        if let Some((seen, order)) = &mut self.touched
            && seen.insert(id)
        {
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

    /// The vertex for a site, made as it is given when there is none yet,
    /// without the edges [`DependencyGraph::push`] adds: a package cache
    /// replays those itself.
    pub fn push_vertex(&mut self, vertex: Vertex) -> NodeId {
        if let Some(&id) = self.sites.get(&(vertex.span, vertex.name, vertex.tag)) {
            return id;
        }
        let id = NodeId::at(self.vertices.len());
        self.sites.insert_mut((vertex.span, vertex.name, vertex.tag), id);
        self.edges.push_vertex();
        self.vertices.push(vertex);
        id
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
        if let Some(id) = self.sites.get_mut(&(span, name, tag)).map(|id| *id) {
            // Only a change unshares the vertex's chunk.
            if self.vertices[id.index()].cds != cds {
                let vertex = &mut self.vertices[id.index()];
                if cds.len() > 16 {
                    let keep: crate::fixed::HashSet<(NodeId, bool)> = cds.iter().map(|c| (c.on, c.taken)).collect();
                    vertex.cds.retain(|c| keep.contains(&(c.on, c.taken)));
                } else {
                    vertex.cds.retain(|c| cds.contains(c));
                }
            }
            if let Some(reader) = self.reader.filter(|reader| *reader != id) {
                self.add_edge(reader, id, EdgeKind::EXPANDS);
            }
            return id;
        }
        if let Some(id) = self.overflow {
            return id;
        }
        let id = NodeId::at(self.vertices.len());
        if self.cap > 0 && self.vertices.len() + 1 >= self.cap {
            self.overflow = Some(id);
        }
        self.sites.insert_mut((span, name, tag), id);
        self.edges.push_vertex();
        self.vertices.push(Vertex { tag, name, key, span, cds: cds.to_vec(), within });
        // A control dependency is an edge like any other, so that slicing is
        // one walk in each direction rather than a walk plus a special case.
        for cd in cds {
            self.edge(id, cd.on, EdgeKind::CONTROL);
        }
        // What an expansion produced is part of what the call read from the
        // file depends on.  Not of the macro it was produced in: that vertex
        // stands for every expansion of its site, before and after this one.
        if let Some(parent) = within {
            self.add_edge(self.reader.unwrap_or(parent), id, EdgeKind::EXPANDS);
        }
        id
    }

    /// Charge what follows to `reader`, noting when the one before stopped.
    pub fn set_reader(&mut self, reader: Option<NodeId>) {
        if let Some(old) = self.reader.filter(|old| reader != Some(*old)) {
            let now = NodeId::at(self.vertices.len());
            let end = self.ends.entry(old).or_insert(now);
            *end = (*end).max(now);
        }
        self.reader = reader;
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

    /// The last line of the construct that began at `span`, when it ran past
    /// the line it started on.
    pub fn extent(&self, span: Span) -> Option<u32> {
        self.extents.get(&span).copied()
    }

    pub fn extents(&self) -> &HashMap<Span, u32> {
        &self.extents
    }

    /// Takes the edges back from their worker: what writes them after the run writes them here.
    pub fn sync_edges(&mut self) {
        self.edges.sync();
    }

    /// Moves the recent sites into the shared table, before a checkpoint copies the graph.
    pub fn settle(&mut self) {
        self.sites.settle();
    }

    /// The vertex already standing for this source site, if any.
    pub fn find(&self, span: Span, name: Sym, tag: VertexTag) -> Option<NodeId> {
        self.sites.get(&(span, name, tag)).copied()
    }

    /// The call read from a file whose expansion last ran `def`.
    pub fn maker(&self, def: NodeId) -> Option<NodeId> {
        self.made_by.get(&def).copied()
    }

    /// Record that `call`'s expansion has just run the definition `def`.
    pub fn made_by(&mut self, def: NodeId, call: NodeId) {
        if self.vertices_only {
            return;
        }
        if let Some(log) = &mut self.log {
            // In the order of the edges too: a read after it is charged to
            // this call, one before it to the one before.
            log.edges.push((def, call, EdgeKind::default(), None));
        }
        if let Some(v) = self.vertices.get(def.index()) {
            *self.defs_of.entry(v.name).or_default() += 1;
        }
        if self.made_by.insert(def, call) != Some(call) {
            self.rows.1 += 1;
        }
    }

    /// The vertex of a macro call of `name` at `span` that reads the definitions `defs`:
    /// [`DependencyGraph::push`] and a read edge to each.
    ///
    /// A call met again does nothing new when the site, the call being read for, the
    /// definitions and their makers are the ones of its last time: the vertex is there,
    /// its edges are there, and an edge is added once. Then the site's row answers, one
    /// probe in place of one per table. Not while edges or vertices are logged (a log
    /// keeps every repeat), nor under a control dependency (the vertex keeps their
    /// intersection).
    pub fn call(
        &mut self,
        name: Sym,
        span: Span,
        within: Option<NodeId>,
        cds: &[ControlDep],
        defs: &[NodeId],
    ) -> NodeId {
        let rows = ROWS.get() && cds.is_empty() && defs.len() <= 2 && !self.vertices_only;
        let rows = rows && self.log.is_none() && self.touched.is_none();
        let mut read = [NodeId(0); 2];
        if rows {
            read[..defs.len()].copy_from_slice(defs);
        }
        let key = (span, name, self.reader, read, defs.len(), self.rows.1);
        let at = (span.line.wrapping_mul(0x9e37) ^ span.col.wrapping_mul(0x85eb) ^ name.0.wrapping_mul(0xc2b3))
            as usize
            ^ usize::from(span.file);
        let at = at & (CALL_ROWS - 1);
        if rows
            && let Some(Some((row, node))) = self.rows.0.get(at)
            && *row == key
        {
            return *node;
        }
        let node = self.push(VertexTag::MacroCall, name, span, within, cds);
        for def in defs {
            self.edge(node, *def, EdgeKind::READS);
        }
        if rows {
            self.rows.0.resize(CALL_ROWS, None);
            self.rows.0[at] = Some((key, node));
        }
        node
    }

    pub fn edge(&mut self, from: NodeId, to: NodeId, kind: EdgeKind) {
        if self.vertices_only {
            return;
        }
        let mention = kind.intersects(EdgeKind::MENTION);
        let logged = kind;
        let kind = EdgeKind(kind.0 & !EdgeKind::MENTION.0);
        // A vertex inside a macro body stands for every expansion of it, so
        // the dependency on the call that made the definition belongs to the
        // call from the file this read is part of.
        let reader = self.reader.unwrap_or(from);
        if kind.intersects(EdgeKind::READS)
            && !mention
            && let Some(&call) = self.made_by.get(&to)
            && call != reader
            && self.defs_of.get(&self.vertices[to.index()].name).copied().unwrap_or(0) < SCRATCH_DEFS
        {
            self.add_edge(reader, call, EdgeKind::SIDE_EFFECT_ON_CALL);
        }
        // Logged as given: a replayed mention charges no maker either.
        self.log_edge(from, to, logged);
        self.edges.add(from, to, kind);
    }

    /// An edge as it is given, without what [`DependencyGraph::edge`] infers.
    pub fn add_raw_edge(&mut self, from: NodeId, to: NodeId, kind: EdgeKind) {
        self.add_edge(from, to, kind);
    }

    /// Record a read linked to whatever defines `name`; the edges made for
    /// it until [`DependencyGraph::end_link`] are not logged.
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

    /// Whether the graph reached [`DependencyGraph::cap`], or lost edges with their worker.
    pub fn full(&self) -> bool {
        self.overflow.is_some() || edges::lost()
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

    /// The names the run defines over and over, like `\toks@` or `\reserved@a`:
    /// a definition of one is only ever read soon after it is made.
    fn scratch_names(&self) -> crate::fixed::HashSet<Sym> {
        self.defs_of.iter().filter(|&(_, &n)| n >= SCRATCH_DEFS).map(|(&name, _)| name).collect()
    }

    /// Backward: what the criteria depend on.  Forward: what depends on them.
    /// The two are exact transposes because they walk the same relation.
    /// Vertices past `bound.limit` are not followed.  A body vertex stands for
    /// every expansion of its macro, so its edges reach calls that ran after
    /// the criterion and cannot have influenced it.
    pub fn slice_until(&self, criteria: &[NodeId], kinds: EdgeKind, forward: bool, bound: &SliceBound) -> Vec<NodeId> {
        let transposed = forward.then(|| self.transposed());
        let mut kept = vec![false; self.vertices.len()];
        // Each vertex travels with the call of the home file it was reached
        // from: a body vertex stands for every expansion, and only the call
        // this one came through made what it defines.
        let scratch = self.scratch_names();
        let is_scratch = |id: NodeId| scratch.contains(&self.vertices[id.index()].name);
        let file_of = |id: NodeId| self.vertices[id.index()].span.file;
        // Each vertex also travels with the last vertex it may be: what an
        // expansion read was made before it ended (`ends`), and a body
        // vertex's edges from later expansions point past that.
        let mut stack: Vec<(NodeId, Option<NodeId>, NodeId)> =
            criteria.iter().map(|&c| (c, None, bound.limit)).collect();
        let mut seen: crate::fixed::HashMap<(NodeId, Option<NodeId>), NodeId> = Default::default();
        while let Some((node, entry, last)) = stack.pop() {
            let index = node.index();
            if index >= kept.len() || node > last || seen.get(&(node, entry)).is_some_and(|&l| l >= last) {
                continue;
            }
            seen.insert((node, entry), last);
            kept[index] = true;
            let at_home = |id: NodeId| bound.home.is_some_and(|h| self.vertices[id.index()].span.file == h);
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
                // Scratch state is rewritten all the time, so what one file
                // reads of it says nothing about the file that wrote it last.
                // An edge that touches the file being sliced is its own, and
                // may be the only way to what wrote it (`\DeclareOption`).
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
                let entry = match (at_home(node), expands) {
                    (true, true) => Some(node),
                    (true, false) => None,
                    (false, _) => entry,
                };
                let last = match self.ends.get(&node) {
                    Some(&end) if expands && !forward => last.min(NodeId(end.0.saturating_sub(1))),
                    _ => last,
                };
                stack.push((*other, entry, last));
            }
        }
        (0..kept.len()).map(NodeId::at).filter(|&id| kept[id.index()]).collect()
    }

    pub fn to_dot(&self, it: &Interner, files: &[String]) -> String {
        let mut s = String::from("digraph satex {\n  rankdir=LR;\n  node [shape=box, fontname=\"monospace\"];\n"); // not prose
        for (i, v) in self.vertices.iter().enumerate() {
            let (shape, color) = match v.tag {
                VertexTag::VariableDefinition => ("box", "#1f77b4"),
                VertexTag::MacroDefinition => ("box3d", "#2ca02c"),
                VertexTag::MacroCall => ("ellipse", "#d62728"),
                VertexTag::Use => ("ellipse", "#7f7f7f"),
                VertexTag::Value => ("note", "#9467bd"),
            };
            let file = files.get(v.span.file as usize).map(String::as_str).unwrap_or("?");
            s.push_str(&format!(
                "  n{i} [label=\"{}\\n{}\\n{file}:{}\", shape={shape}, color=\"{color}\"];\n", // not prose
                v.tag.as_str(),
                escape(&v.render(it)),
                v.span,
            ));
            for cd in &v.cds {
                s.push_str(&format!(
                    "  n{i} -> n{} [style=dashed, color=\"#ff7f0e\", label=\"cd:{}\"];\n", // not prose
                    cd.on, cd.taken
                ));
            }
        }
        for (from, targets) in self.edges.table().iter().enumerate() {
            for (to, kind) in targets {
                s.push_str(&format!("  n{from} -> n{to} [label=\"{}\"];\n", kind.names().join(","))); // not prose
            }
        }
        s.push_str("}\n");
        s
    }

    pub fn to_json(&self, it: &Interner, files: &[String]) -> serde_json::Value {
        let vertices: Vec<_> = self
            .vertices
            .iter()
            .enumerate()
            .map(|(i, v)| {
                serde_json::json!({
                    "id": i,
                    "tag": v.tag.as_str(),
                    "name": v.render(it),
                    "file": files.get(v.span.file as usize),
                    "line": v.span.line,
                    "col": v.span.col,
                    "cds": v.cds,
                    "within": v.within,
                })
            })
            .collect();
        let edges: Vec<_> = self
            .edges
            .table()
            .iter()
            .enumerate()
            .flat_map(|(from, ts)| {
                ts.iter().map(move |(to, k)| serde_json::json!({ "from": from, "to": to, "types": k.names() }))
            })
            .collect();
        serde_json::json!({ "vertices": vertices, "edges": edges })
    }
}

/// A call graph over control-sequence names, derived from the bodies of macro
/// definitions rather than from the [`DependencyGraph`], so that macros that
/// are never invoked are still covered. [`crate::analysis::machine::Analysis::calls`]
/// holds the one for a run.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CallGraph {
    #[serde(with = "crate::fixed::flat")]
    pub nodes: crate::fixed::Chunked<Sym>,
    index: crate::fixed::SharedMap<Sym, usize>,
    /// The nodes looked up lately, one table probe each (the trie takes about five
    /// pointers, twice per macro call). `index` never drops a name, so an entry holds.
    #[serde(skip)]
    front: Front,
    #[serde(with = "crate::fixed::flat")]
    pub edges: crate::fixed::Chunked<Vec<usize>>,
    /// While a package cache is being captured: every distinct `node` and
    /// `add` since the last `clear` of its name, and every `clear`, in order.
    log: Option<(crate::fixed::LookupSet<CallEvent>, Vec<CallEvent>)>,
}

/// [`CallGraph::index`] entries in front of it. No part of the graph: a copy starts
/// without, and any two are equal.
#[derive(Default)]
struct Front(crate::fixed::LookupMap<Sym, usize>);

/// Entries [`Front`] holds before it starts over.
const FRONT: usize = 1 << 12;

impl Clone for Front {
    fn clone(&self) -> Self {
        Front::default()
    }
}

impl PartialEq for Front {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// `index` says where each of `nodes` stands ([`CallGraph::node`], the only writer of both):
/// equal nodes have equal indices, and the lists skip the chunks two copies share.
impl PartialEq for CallGraph {
    fn eq(&self, other: &Self) -> bool {
        self.nodes == other.nodes && self.edges == other.edges && self.log == other.log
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
    /// Where `s` is, if it is a node.
    fn at(&mut self, s: Sym) -> Option<usize> {
        if let Some(&i) = self.front.0.get(&s) {
            return Some(i);
        }
        let i = *self.index.get(&s)?;
        if self.front.0.len() >= FRONT {
            self.front.0.clear();
        }
        self.front.0.insert(s, i);
        Some(i)
    }

    pub fn clear(&mut self, s: Sym) {
        if let Some(i) = self.at(s) {
            let targets = std::mem::take(&mut self.edges[i]);
            if let Some((seen, _)) = &mut self.log {
                for t in targets {
                    seen.remove(&CallEvent::Edge(s, self.nodes[t]));
                }
            }
        }
        self.note(CallEvent::Clear(s));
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

    pub fn node(&mut self, s: Sym) -> usize {
        self.note(CallEvent::Node(s));
        if let Some(i) = self.at(s) {
            return i;
        }
        let i = self.nodes.len();
        self.nodes.push(s);
        self.index.insert_mut(s, i);
        self.edges.push(Vec::new());
        i
    }

    /// Whether `from` calls `to` already and no log waits for the edge.
    pub fn has(&mut self, from: Sym, to: Sym) -> bool {
        self.log.is_none() && self.at(from).zip(self.at(to)).is_some_and(|(a, b)| self.edges[a].contains(&b))
    }

    pub fn add(&mut self, from: Sym, to: Sym) {
        self.note(CallEvent::Edge(from, to));
        let (a, b) = (self.node(from), self.node(to));
        // Called once per expansion: a repeated edge would grow without bound.
        if !self.edges[a].contains(&b) {
            self.edges[a].push(b);
        }
    }

    /// This graph, which a run made from `at` on, as a run from `new` instead makes it: `new`'s
    /// calls, and what the run since `at` did to each name it touched. Names are only ever added
    /// and a name's calls are only cleared or grown, so the first `at.nodes` are `at`'s.
    /// `None` where the run touched a name whose calls `new` and `at` hold otherwise.
    pub fn spliced(&self, new: &CallGraph, at: &CallGraph) -> Option<CallGraph> {
        if new == at {
            return Some(self.clone());
        }
        let n = at.nodes.len();
        if self.nodes.len() < n || !self.nodes.iter().take(n).eq(at.nodes.iter()) {
            return None;
        }
        let calls = |g: &CallGraph, i: usize| -> Vec<Sym> { g.edges[i].iter().map(|&j| g.nodes[j]).collect() };
        let of = |g: &CallGraph, s: Sym| g.get(s).map_or_else(Vec::new, |i| calls(g, i));
        let mut out = new.clone();
        let log = out.log.take();
        // The names the run made, in the order it made them.
        for &s in self.nodes.iter().skip(n) {
            out.node(s);
        }
        for (i, &s) in self.nodes.iter().enumerate() {
            if i < n && self.edges[i] == at.edges[i] {
                continue;
            }
            if of(new, s) != of(at, s) {
                return None;
            }
            let to: Vec<usize> = calls(self, i).into_iter().map(|t| out.node(t)).collect();
            let a = out.node(s);
            out.edges[a] = to;
        }
        out.log = log;
        Some(out)
    }

    /// Collapse parallel edges once, after the run.
    pub fn finish(&mut self) {
        for targets in self.edges.iter_mut() {
            targets.sort_unstable();
            targets.dedup();
        }
    }

    pub fn get(&self, s: Sym) -> Option<usize> {
        self.index.get(&s).copied()
    }

    /// Names that are directly or mutually recursive: the strongly
    /// connected components of the call graph, one of more than one name
    /// being a cycle of macros calling one another.
    pub fn recursive(&self) -> Vec<(Sym, Vec<Sym>)> {
        let mut out = Vec::new();
        strongly_connected(&self.edges, |component| match *component {
            [only] if self.edges[only].contains(&only) => out.push((self.nodes[only], vec![self.nodes[only]])),
            [_] => {}
            _ => {
                let cycle: Vec<Sym> = component.iter().map(|&node| self.nodes[node]).collect();
                out.extend(component.iter().map(|&node| (self.nodes[node], cycle.clone())));
            }
        });
        out
    }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The strongly connected components of `edges` (Tarjan), each handed to `each` (in the order
/// its nodes leave the stack) before the ones that reach it, iteratively so a long chain of
/// calls cannot overflow the stack. One buffer for all of them: most components are one node,
/// and a vector each cost the lint rule reading them most of its time in the browser.
fn strongly_connected(edges: &crate::fixed::Chunked<Vec<usize>>, mut each: impl FnMut(&[usize])) {
    const NONE: usize = usize::MAX;
    let n = edges.len();
    let (mut index, mut low, mut on) = (vec![NONE; n], vec![0; n], vec![false; n]);
    let (mut next, mut stack, mut frames, mut component) = (0, Vec::new(), Vec::new(), Vec::new());
    for root in 0..n {
        if index[root] != NONE {
            continue;
        }
        // A frame: the node and how many of its edges are done.
        frames.push((root, 0));
        (index[root], low[root], next) = (next, next, next + 1);
        stack.push(root);
        on[root] = true;
        while let Some(&mut (v, ref mut done)) = frames.last_mut() {
            if let Some(&w) = edges[v].get(*done) {
                *done += 1;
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

#[cfg(test)]
mod scc_tests {
    #[test]
    fn components_close_before_what_reaches_them() {
        // 0 -> 1 <-> 2, 3 -> 3, 4 alone.
        let edges = vec![vec![1], vec![2], vec![1], vec![3], vec![]];
        let mut found: Vec<Vec<usize>> = Vec::new();
        super::strongly_connected(&edges.into(), |c| found.push(c.to_vec()));
        found.iter_mut().for_each(|c| c.sort());
        assert_eq!(found, [vec![1, 2], vec![0], vec![3], vec![4]]);
    }
}

#[cfg(test)]
mod vertices_only_tests {
    use super::{DependencyGraph, EdgeKind, VertexTag};
    use crate::engine::tex::{Span, Sym};

    /// A kernel build keeps only vertices: its graph is dropped once the kernel is
    /// cached. The ids must be the ones a full graph hands out, since the run keeps
    /// them (open calls, control dependencies), while no edge is stored.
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
    use super::CallGraph;
    use crate::engine::tex::Sym;

    /// A graph from `(from, to)` calls, in order.
    fn graph(calls: &[(u32, u32)]) -> CallGraph {
        let mut g = CallGraph::default();
        calls.iter().for_each(|&(a, b)| g.add(Sym(a), Sym(b)));
        g
    }

    /// Intuition: a rerun that goes on from the last run's state at a later place takes the
    /// calls its own start recorded and what the last run's rest added. A name whose calls
    /// the two starts recorded otherwise keeps this run's, where the rest left it alone.
    /// Bug pinned: the splice wanted both starts' graphs equal. A build file missing in the
    /// first run left a macro calling an unknown name there, so no rerun went on from it.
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
        // The rest adds to the name both starts recorded otherwise: what the run makes is unknown here.
        rest.add(Sym(3), Sym(1));
        assert!(rest.spliced(&new, &at).is_none());
    }
}
