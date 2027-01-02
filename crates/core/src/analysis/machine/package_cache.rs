//! Package caches: what a load did, stored in segments so that a later run replays each segment whose reads
//! agree with its state and reads the file on from the first that does not. Names, files and registers are
//! renumbered on replay. Start at [`Recorder`].

use crate::analysis::facts::Code;
use crate::fixed::{HashMap, HashSet};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde::{Deserialize, Serialize};

use super::{Carried, CarriedDelta, Frame, LimitHit, Machine, Metadata, RECENT_FILE_SPANS, Site};
use crate::analysis::facts::{
    ColorDef, ColorStack, ColorUse, CsnameRole, Definition, Diagnostic, Expansion, ListItem, Literal, Load, LoadStatus,
    MeaningKind, Occurrence, RaisedError, StackOp, Typed, Wrote,
};
use crate::analysis::graph::{CallEvent, ControlDep, EdgeKind, Vertex, VertexTag};
use crate::caches::format::{Digest, SEVERITIES, leak};
use crate::engine::builtins::{DefMode, LoadKind, OccKind};
use crate::engine::env::{Amb, Binding, Expr, Guard, Hole, Made, NodeId, ReadKind, Src, Touched};
use crate::engine::tex::codec::{self, Mode, Packed, Packer, Unpacker};
use crate::engine::tex::{
    Body, CatcodeTable, EndLineChar, FileId, LineMark, MacroDef, Meaning, Mouth, RegKind, Span, Sym, Texts, Token,
};
use crate::engine::value::Value;

const LOAD_SITE: FileId = FileId::MAX;

/// Stands for where the main file stood, which differs per document.
const STANDS: Span = Span { file: LOAD_SITE, line: 1, col: 0 };
const UNREAD: FileId = FileId::MAX - 1;
const MAX_NODES: usize = 200_000;
const MAX_TREES: usize = 8;
const MAIN: &str = "<main>";
const SITE: &str = "<site>";

const TAGS: [VertexTag; 5] =
    [VertexTag::Value, VertexTag::Use, VertexTag::MacroCall, VertexTag::VariableDefinition, VertexTag::MacroDefinition];
const STATUSES: [LoadStatus; 9] = [
    LoadStatus::Read,
    LoadStatus::NotFollowed,
    LoadStatus::Skipped,
    LoadStatus::AlreadyLoaded,
    LoadStatus::Reconfigured,
    LoadStatus::TooDeep,
    LoadStatus::NotFound,
    LoadStatus::Unreadable,
    LoadStatus::CaseMismatch { on_disk: Sym(0) },
];
const STACK_OPS: [StackOp; 4] = [StackOp::Push, StackOp::Pop, StackOp::Set, StackOp::Current];
const REGISTERS: [RegKind; 12] = [
    RegKind::Count,
    RegKind::Dimen,
    RegKind::Skip,
    RegKind::MuSkip,
    RegKind::Toks,
    RegKind::Box,
    RegKind::Read,
    RegKind::Write,
    RegKind::Char,
    RegKind::MathChar,
    RegKind::UMathChar,
    RegKind::Attribute,
];

fn index_of<T: PartialEq>(all: &[T], item: &T) -> u8 {
    all.iter().position(|x| x == item).unwrap_or(0) as u8
}

/// `index_of` compares by value, so `CaseMismatch` would miss the placeholder in `STATUSES` and be coded `Read`.
fn status_index(item: &LoadStatus) -> u8 {
    STATUSES.iter().position(|x| std::mem::discriminant(x) == std::mem::discriminant(item)).unwrap_or(0) as u8
}

/// Tells a later store that a node is still the one the replay stopped at.
fn node_id(node: &Node) -> u64 {
    let mut hash = Digest::new();
    // The effect holds places in `names` and `paths`: two recordings may differ in these alone.
    hash.put(&(node.end, node.last, node.steps, &node.names, &node.paths));
    hash.write(&node.reads);
    hash.write(&node.effect);
    hash.0
}

const DEGRADED: &str = "the run lowered its precision to finish";
const REWRITTEN: &str = "not stored: another instance rewrote it first";

/// A root part no segment of a tree depends on. Real hashes are never 0.
const ANY: u64 = 0;
type StreamText = (Vec<String>, usize, usize);

fn relocated(lines: &[String], path: impl Fn(&str) -> String) -> Vec<String> {
    let moved = |line: &String| line.strip_prefix('\n').map_or_else(|| line.clone(), |p| format!("\n{}", path(p)));
    lines.iter().map(moved).collect()
}

/// Its own part: one stream left open by the document would otherwise key every later package.
pub(super) const STREAMS: &str = "open read streams";
const OUTER_CALLS: &str = "outer enclosing expansions";
const RECENT_SITES: &str = "recent call sites";
const SHELL_ESCAPE: &str = "shell escape";
/// A file asked for by name keys its segment alone (`Node::written`).
pub(super) const WRITTEN: &str = "files written";
pub(super) const HELD_WRITES: &str = "deferred writes";
const OPEN_CONDS: &str = "the conditionals open";
const ARGUMENTS: &str = "arguments";
/// In the order of `Machine::open_counts`.
const OPENABLE: [&str; 7] = [STREAMS, OUTER_CALLS, RECENT_SITES, SHELL_ESCAPE, WRITTEN, HELD_WRITES, OPEN_CONDS];

/// A tree serves a load whose state is `root` if every part is equal or left open.
fn fits(stored: &[(String, u64)], root: &[(String, u64)]) -> bool {
    stored.len() == root.len() && stored.iter().zip(root).all(|(s, r)| s.0 == r.0 && (s.1 == r.1 || s.1 == ANY))
}

/// A chain to continue takes the tree still holding its node.
fn tree_for(file: &CacheFile, root: &[(String, u64)], parent: Option<u32>, parent_id: Option<u64>) -> Option<usize> {
    let holds = |t: &Tree| parent.is_none_or(|k| t.nodes.get(k as usize).map(node_id) == parent_id);
    let open = |t: &Tree| t.root.iter().filter(|part| part.1 == ANY).count();
    let fitting = file.trees.iter().enumerate().filter(|(_, t)| fits(&t.root, root) && holds(t));
    fitting.min_by_key(|(_, t)| open(t)).map(|(i, _)| i)
}

/// Another process may have moved or dropped trees since this run read the file, so the kept index is not trusted.
fn append_target(
    file: &mut CacheFile,
    root: &[(String, u64)],
    open: &[&str],
    parent: Option<u32>,
    parent_id: Option<u64>,
) -> Option<(usize, Option<u32>)> {
    let keyed: Vec<(String, u64)> =
        root.iter().map(|(n, v)| (n.clone(), if open.contains(&n.as_str()) { ANY } else { *v })).collect();
    let found = tree_for(file, root, parent, parent_id);
    let reads_open = |t: usize| file.trees[t].root.iter().zip(&keyed).any(|(s, k)| s.1 == ANY && k.1 != ANY);
    let (nodes, root) = match found {
        None if parent.is_some() => return None,
        // If the open tree this state reads leaves open only what the chain did not read, the chain goes there: a tree of its own would hide that tree's chains.
        Some(t) if !reads_open(t) => return Some((t, parent)),
        // A copy of the open tree's nodes, so its other branches stay served when the keyed tree is found first.
        Some(t) if reads_open(t) => {
            let tree = &file.trees[t];
            let root = tree.root.iter().zip(&keyed).map(|(s, k)| (k.0.clone(), if s.1 == ANY { k.1 } else { s.1 }));
            (tree.nodes.clone(), root.collect())
        }
        _ => (Vec::new(), keyed),
    };
    file.trees.insert(0, Tree { root, nodes });
    file.trees.truncate(MAX_TREES);
    Some((0, parent))
}

/// Time spent building a shared cache is not counted towards `limits.seconds`, but at most the limit again, so an endless load still stops.
fn counted(elapsed: std::time::Duration, built: std::time::Duration, seconds: u64) -> std::time::Duration {
    let free = match seconds {
        0 => built,
        _ => built.min(std::time::Duration::from_secs(seconds)),
    };
    elapsed.saturating_sub(free)
}

#[cfg(test)]
pub(super) type Rewrite = Box<dyn Fn(&Path) + Send>;

#[cfg(test)]
pub(super) type Decided = (String, Option<u32>, Option<usize>, usize);

thread_local! {
    pub(super) static LIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(super) static SERVED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    pub(super) static BEFORE_STORE: std::cell::RefCell<Option<Rewrite>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn rewrite_before_store(path: &Path) {
    BEFORE_STORE.with_borrow(|hook| {
        if let Some(hook) = hook.as_ref() {
            hook(path);
        }
    });
}

#[cfg(not(test))]
fn rewrite_before_store(_path: &Path) {}

#[cfg(test)]
thread_local! {
    pub(super) static LAST_APPEND: std::cell::RefCell<Vec<Decided>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
fn note_append(name: &str, parent: Option<u32>, target: Option<usize>, chain: usize) {
    LAST_APPEND.with_borrow_mut(|v| v.push((name.to_string(), parent, target, chain)));
}

#[cfg(not(test))]
fn note_append(_name: &str, _parent: Option<u32>, _target: Option<usize>, _chain: usize) {}

#[cfg(test)]
thread_local! {
    pub(super) static LOAD_ENDS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub(super) fn note_load_end(carried: &Carried, guarded_lines: usize, names: impl std::fmt::Debug) {
    let state = format!("{:?} lines {guarded_lines} names {names:?}", carried.delta(&Carried::default()));
    LOAD_ENDS.with_borrow_mut(|v| v.push(state));
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum VRef {
    Table(u32),
    Before(Sym),
}

impl Packed for VRef {
    fn pack(&self, to: &mut Packer) {
        let n = match *self {
            VRef::Table(i) => u64::from(i) << 1,
            VRef::Before(sym) => to.sym(sym) << 1 | 1,
        };
        to.num(n);
    }
    #[inline]
    fn unpack(from: &mut Unpacker) -> Option<VRef> {
        let n = from.num()?;
        Some(match n & 1 {
            0 => VRef::Table((n >> 1) as u32),
            _ => VRef::Before(from.sym(n >> 1)),
        })
    }
}

type CachedEdge = (VRef, VRef, u16, Option<VRef>);

impl Packed for CachedVertex {
    fn pack(&self, to: &mut Packer) {
        let flags = [self.key, self.new, self.reader].iter().fold(0, |n, &flag| n << 1 | u64::from(flag));
        to.num(u64::from(self.tag) << 3 | flags);
        self.name.pack(to);
        to.span(self.span);
        to.list(&self.cds);
        self.within.pack(to);
    }
    fn unpack(from: &mut Unpacker) -> Option<CachedVertex> {
        let flags = from.num()?;
        Some(CachedVertex {
            tag: (flags >> 3) as u8,
            key: flags & 4 != 0,
            new: flags & 2 != 0,
            reader: flags & 1 != 0,
            name: Sym::unpack(from)?,
            span: from.span()?,
            cds: from.list()?,
            within: Packed::unpack(from)?,
        })
    }
}

impl Packed for CachedExpansion {
    fn pack(&self, to: &mut Packer) {
        self.name.pack(to);
        to.span(self.span);
        self.fact.pack(to);
        to.num(self.count.into());
        to.num(u64::from(self.mode.bits()) << 1 | u64::from(self.current));
        to.num(self.repeats.into());
        to.list(&self.cds);
        to.num(self.also.len() as u64);
        for (meaning, n) in &self.also {
            to.num(meaning.0.into());
            meaning.1.pack(to);
            to.num((*n).into());
        }
    }
    fn unpack(from: &mut Unpacker) -> Option<CachedExpansion> {
        let (name, span, fact, count) = (Sym::unpack(from)?, from.span()?, Packed::unpack(from)?, from.num()? as u32);
        let mode = from.num()?;
        Some(CachedExpansion {
            name,
            span,
            fact,
            count,
            mode: crate::engine::mode::Modes::of_bits((mode >> 1) as u8),
            repeats: from.num()? as u32,
            current: mode & 1 != 0,
            cds: from.list()?,
            also: (0..from.num()?)
                .map(|_| Some(((from.num()? as u8, Packed::unpack(from)?), from.num()? as u32)))
                .collect::<Option<_>>()?,
        })
    }
}

impl Packed for CachedFact {
    fn pack(&self, to: &mut Packer) {
        self.package.pack(to);
        self.node.pack(to);
        to.num(self.meaning.0.into());
        self.meaning.1.pack(to);
        self.within.pack(to);
        to.num(self.arguments.len() as u64);
        self.arguments.iter().for_each(|text| to.list(text));
        to.num(u64::from(self.depth) << 1 | u64::from(self.tokenized));
    }
    fn unpack(from: &mut Unpacker) -> Option<CachedFact> {
        let mut fact = CachedFact {
            package: Packed::unpack(from)?,
            node: Packed::unpack(from)?,
            meaning: (from.num()? as u8, Packed::unpack(from)?),
            within: Packed::unpack(from)?,
            arguments: (0..from.num()?).map(|_| from.list().map(Into::into)).collect::<Option<_>>()?,
            depth: 0,
            tokenized: false,
        };
        let last = from.num()?;
        (fact.depth, fact.tokenized) = ((last >> 1) as u16, last & 1 != 0);
        Some(fact)
    }
}

#[derive(Clone)]
struct CachedVertex {
    tag: u8,
    name: Sym,
    key: bool,
    new: bool,
    reader: bool,
    span: Span,
    cds: Vec<(VRef, u32)>,
    within: Option<VRef>,
}

#[derive(Serialize, Deserialize)]
struct CachedBinding {
    meaning: Meaning,
    value: Value,
    defs: Vec<VRef>,
    certain: bool,
    global: bool,
    local: bool,
    splice: Option<u32>,
    edit: Option<(u32, u32, u64)>,
    may: Option<Vec<Meaning>>,
    amb: Option<Amb>,
}

#[derive(Serialize, Deserialize)]
struct CachedDefinition {
    relative: bool,
    name: Sym,
    by: Sym,
    tag: String,
    subject: Option<Sym>,
    mode: DefMode,
    span: Span,
    key: Span,
    call: Option<Span>,
    wrote: Wrote,
    package: Option<Sym>,
    node: VRef,
    mac: Option<Rc<MacroDef>>,
    splice: Option<u32>,
    edit: Option<(u32, u32, u64)>,
    holes: Vec<Hole>,
    depth: u16,
    global: bool,
    redefines: bool,
    certain: bool,
    cds: Vec<(VRef, u32)>,
    context: Vec<Sym>,
    via: Option<Sym>,
    own: (bool, bool),
}

struct CachedExpansion {
    name: Sym,
    span: Span,
    fact: Option<CachedFact>,
    count: u32,
    mode: crate::engine::mode::Modes,
    cds: Vec<(VRef, u32)>,
    repeats: u32,
    current: bool,
    also: Vec<(CachedMeaning, u32)>,
}

/// A [`MeaningKind`] with its definition by vertex.
type CachedMeaning = (u8, Option<VRef>);

struct CachedFact {
    package: Option<Sym>,
    node: Option<VRef>,
    meaning: CachedMeaning,
    within: Option<Sym>,
    arguments: Vec<Box<[Token]>>,
    depth: u16,
    tokenized: bool,
}

#[derive(Serialize, Deserialize)]
struct CachedLoad {
    name: String,
    kind: LoadKind,
    options: Vec<String>,
    span: Span,
    by: Option<Sym>,
    path: Option<String>,
    status: u8,
    required: Option<String>,
    provided: Option<String>,
    depth: u16,
    certain: bool,
    case_mismatch_on_disk: Option<Sym>,
    call: Option<Span>,
}

#[derive(Serialize, Deserialize)]
struct CachedOccurrence {
    kind: OccKind,
    key: String,
    detail: Option<String>,
    span: Span,
    package: Option<Sym>,
    node: VRef,
    section: Option<String>,
    certain: bool,
    expanded: Option<Span>,
    call: Option<(Sym, Span)>,
    site: Option<(Sym, Span)>,
    written: Box<[Span]>,
    typed: Typed,
    #[serde(default)]
    arg: Option<(Span, Span)>,
    #[serde(default)]
    draws: bool,
    #[serde(default)]
    number: Option<String>,
    #[serde(default)]
    possible: bool,
}

#[derive(Serialize, Deserialize, Default)]
struct Reads {
    bindings: Vec<(Sym, u8, u64)>,
    places: Vec<Span>,
    /// The places the effect names that only a segment before it in the load read: `\CurrentOption` is set by one, with
    /// the option's own place.
    earlier: Vec<Place>,
    gaps: Vec<(Code, Sym)>,
    copies: Vec<(Sym, u32, i64)>,
    guards: Vec<Guard>,
    flows: Vec<Rc<Expr>>,
}

#[derive(Serialize, Deserialize, Default)]
struct Scalars {
    /// Counted since the load began, so a served load leaves the counts a read leaves.
    steps: u64,
    forks: u64,
    progress: u64,
    assignments: u64,
    recent: Vec<Sym>,
    after_assignment: Option<Token>,
    last_file: Option<Span>,
    file_call: Option<(Sym, Span)>,
    identifying: Option<i64>,
    call_shape: Option<(Sym, Span, String, usize)>,
    finished_call: bool,
    reader: bool,
    reader_vertex: Option<VRef>,
    limits: Vec<LimitHit>,
    last_named_cs: Option<Sym>,
    recent_file_spans: Vec<Span>,
    /// A replay requires only the lists the load looked at to start alike.
    builder: (super::ListsState, super::ListsState),
    /// `None`, not an unknown value, where there are none: no unknown value equals another.
    pages: (Option<Value>, Option<Value>),
    names: NameCounters,
    /// The count at the segment's end: the hundredth error ends the job.
    errors: u32,
    page: (u64, u64, Option<u64>),
}

/// Steps count from the load's start.
type NameCounters = (Option<(u64, Span, u64)>, Option<(u64, u32)>);

/// The keyed lists and `loaded` hold only what changed since the load began (`None`: removed).
#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
struct Lists {
    catcodes: Vec<(char, crate::engine::tex::Cats)>,
    end_line: i32,
    loaded: Vec<String>,
    readers: Vec<(crate::engine::tex::Meaning, LoadKind)>,
    class_options: Vec<String>,
    verbatim: Keyed<String, ()>,
    section: Option<String>,
    lua: Vec<PathBuf>,
    streams: Keyed<i64, Vec<StreamText>>,
    outputs: Keyed<String, Option<String>>,
    pending: Vec<Vec<super::Whatsit>>,
    held: Option<Vec<super::Whatsit>>,
    aliases: Keyed<Sym, Sym>,
    wild: crate::analysis::machine::Wild,
}

type Keyed<K, V> = Vec<(K, Option<V>)>;

fn keyed<K: Ord, V>(entries: impl IntoIterator<Item = (K, V)>) -> Keyed<K, V> {
    let mut all: Vec<_> = entries.into_iter().map(|(k, v)| (k, Some(v))).collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

fn changed<K: Ord + Clone, V: PartialEq + Clone>(from: &Keyed<K, V>, now: &Keyed<K, V>) -> Keyed<K, V> {
    let from: std::collections::BTreeMap<_, _> = from.iter().cloned().collect();
    let mut out: Keyed<K, V> = now.iter().filter(|(k, v)| from.get(k) != Some(v)).cloned().collect();
    let gone = |k: &K| now.binary_search_by(|e| e.0.cmp(k)).is_err();
    out.extend(from.into_iter().filter(|(k, v)| v.is_some() && gone(k)).map(|(k, _)| (k, None)));
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn patched<K: Ord + Clone, V: Clone>(from: &Keyed<K, V>, changes: &Keyed<K, V>) -> Vec<(K, V)> {
    let mut all: std::collections::BTreeMap<_, _> = from.iter().cloned().collect();
    all.extend(changes.iter().cloned());
    all.into_iter().filter_map(|(k, v)| Some((k, v?))).collect()
}

impl Lists {
    fn changed_since(mut self, from: &Lists) -> Lists {
        self.loaded = self.loaded.split_off(from.loaded.len().min(self.loaded.len()));
        self.readers = self.readers.split_off(from.readers.len().min(self.readers.len()));
        self.verbatim = changed(&from.verbatim, &self.verbatim);
        self.streams = changed(&from.streams, &self.streams);
        self.outputs = changed(&from.outputs, &self.outputs);
        self.aliases = changed(&from.aliases, &self.aliases);
        self.held = added(&from.pending, &self.pending);
        if self.held.is_some() {
            self.pending.clear();
        }
        self
    }
}

fn added<T: PartialEq + Clone>(from: &[Vec<T>], now: &[Vec<T>]) -> Option<Vec<T>> {
    let none = [Vec::new()];
    let from = if from.is_empty() { &none[..] } else { from };
    let now = if now.is_empty() { &none[..] } else { now };
    let mut rests = now.iter().zip(from).map(|(now, from)| now.strip_prefix(&from[..]));
    let first = rests.next()??;
    (now.len() == from.len() && rests.all(|rest| rest == Some(first))).then(|| first.to_vec())
}

/// The last two count the segment's occurrences and expansions before it. A row only refuted paths raised counts but
/// is not reported.
type CachedDiagnostic = (u8, Code, String, Span, Option<(Code, Sym)>, u32, bool, (u32, u32));

#[derive(Serialize, Deserialize)]
struct CachedColorDef {
    name: String,
    alias: bool,
    value: Option<crate::engine::value::Colors>,
    declared: Option<(crate::engine::value::Model, String)>,
    spec_span: Option<Span>,
    span: Span,
    via: Option<Sym>,
    package: Option<Sym>,
    certain: bool,
}

#[derive(Serialize, Deserialize)]
struct CachedColorUse {
    name: String,
    role: (u8, bool, bool),
    defined: bool,
    span: Span,
    call: Option<Span>,
    via: Option<Sym>,
    package: Option<Sym>,
    certain: bool,
}

type CachedColorStack = (Option<i64>, u8, Span, bool);

/// Sorted, so the stored bytes do not depend on hashing.
pub(crate) trait Delta {
    type Change;
    fn delta(&self, before: &Self) -> Self::Change;
    fn apply(&mut self, change: &Self::Change);
}

impl<T: std::hash::Hash + Ord + Clone, S: std::hash::BuildHasher> Delta for std::collections::HashSet<T, S> {
    type Change = Vec<(T, bool)>;
    fn delta(&self, before: &Self) -> Self::Change {
        let mut change: Vec<_> = self.symmetric_difference(before).map(|t| (t.clone(), self.contains(t))).collect();
        change.sort();
        change
    }
    fn apply(&mut self, change: &Self::Change) {
        for (t, added) in change {
            if *added {
                self.insert(t.clone())
            } else {
                self.remove(t)
            };
        }
    }
}

impl<K: std::hash::Hash + Ord + Clone, V: PartialEq + Clone, S: std::hash::BuildHasher> Delta
    for std::collections::HashMap<K, V, S>
{
    type Change = Vec<(K, Option<V>)>;
    fn delta(&self, before: &Self) -> Self::Change {
        let keys = self.keys().chain(before.keys().filter(|k| !self.contains_key(*k)));
        let mut change: Vec<_> =
            keys.filter(|k| self.get(*k) != before.get(*k)).map(|k| (k.clone(), self.get(k).cloned())).collect();
        change.sort_by(|a, b| a.0.cmp(&b.0));
        change
    }
    fn apply(&mut self, change: &Self::Change) {
        for (k, v) in change {
            if let Some(v) = v {
                self.insert(k.clone(), v.clone())
            } else {
                self.remove(k)
            };
        }
    }
}

impl<K: std::hash::Hash + Ord + Clone, V: PartialEq + Clone> Delta for crate::fixed::HotMap<K, V> {
    type Change = Vec<(K, Option<V>)>;
    fn delta(&self, before: &Self) -> Self::Change {
        let mut change: Vec<_> =
            self.differing(before).into_iter().map(|k| (k.clone(), self.get(&k).cloned())).collect();
        change.sort_by(|a, b| a.0.cmp(&b.0));
        change
    }
    fn apply(&mut self, change: &Self::Change) {
        for (k, v) in change {
            match v {
                Some(v) => self.insert_mut(k.clone(), v.clone()),
                None => self.remove(k),
            }
        }
    }
}

macro_rules! scalar_delta {
    ($($ty:ty),*) => {$(
        impl Delta for $ty {
            type Change = Option<Self>;
            fn delta(&self, before: &Self) -> Self::Change {
                (self != before).then(|| self.clone())
            }
            fn apply(&mut self, change: &Self::Change) {
                if let Some(value) = change {
                    *self = value.clone();
                }
            }
        }
    )*};
}
scalar_delta!(u32, Option<Span>, Option<(i64, usize, usize, u64)>);

#[derive(Deserialize)]
struct EffectHead {
    names: Vec<Sym>,
    files: Vec<(String, LoadKind, Option<Span>)>,
    moved: Vec<(u8, i64, i64, Vec<VRef>)>,
    origins: Vec<((RegKind, u16), u8)>,
}

#[derive(Serialize, Deserialize, Default)]
struct Effect {
    names: Vec<Sym>,
    files: Vec<(String, LoadKind, Option<Span>)>,
    moved: Vec<(u8, i64, i64, Vec<VRef>)>,
    origins: Vec<((RegKind, u16), u8)>,
    #[serde(skip)]
    vertices: Vec<CachedVertex>,
    reached: Vec<(u32, Option<VRef>)>,
    #[serde(skip)]
    edges: Vec<CachedEdge>,
    extents: Vec<(Span, u32)>,
    #[serde(with = "codec::packed")]
    calls: Vec<CallEvent>,
    #[serde(with = "codec::packed")]
    observed: Vec<CallEvent>,
    bindings: Vec<(Sym, Option<CachedBinding>, u8)>,
    #[serde(skip)]
    definitions: Vec<CachedDefinition>,
    #[serde(skip)]
    expansions: Vec<CachedExpansion>,
    loads: Vec<CachedLoad>,
    identifications: Vec<(i64, Option<String>)>,
    occurrences: Vec<CachedOccurrence>,
    colors: Vec<CachedColorDef>,
    color_uses: Vec<CachedColorUse>,
    color_stack: Vec<CachedColorStack>,
    facts: FactsAdded,
    diagnostics: Vec<CachedDiagnostic>,
    metadata: Vec<(String, String, String)>,
    csnames: Vec<(Span, u8, bool, bool)>,
    name_reads: Vec<Sym>,
    left: Option<(crate::analysis::observe::Left, Vec<VRef>)>,
    shapes: Vec<(Sym, String)>,
    gaps: Vec<(Code, Sym)>,
    scalars: Scalars,
    lists: Option<Lists>,
    carried: CarriedDelta,
    children: Vec<(String, String)>,
    touched: (Touched, Vec<(Span, Touched)>),
    lua: Option<(LuaHome, Vec<Rc<crate::plugins::lua::run::LuaRun>>)>,
}

#[derive(Serialize, Deserialize)]
struct Sections<'a> {
    #[serde(borrow, with = "serde_bytes")]
    rest: Cow<'a, [u8]>,
    #[serde(borrow)]
    vertices: Vec<&'a serde_bytes::Bytes>,
    #[serde(borrow)]
    edges: Vec<&'a serde_bytes::Bytes>,
    #[serde(borrow)]
    definitions: Vec<&'a serde_bytes::Bytes>,
    #[serde(borrow)]
    expansions: Vec<&'a serde_bytes::Bytes>,
}

const PARALLEL_BYTES: usize = 1 << 20;
const MAX_THREADS: usize = 8;

struct Moved(Option<Chunk>);
// SAFETY: a chunk's `Rc`s are made by the thread that decodes it and reach no other value. That thread is
// joined before the chunk is touched, so no count is shared. One type only: this holds for no other value.
unsafe impl Send for Moved {}

fn chunked<T: Serialize>(items: &[T], per: usize) -> Result<Vec<Vec<u8>>, postcard::Error> {
    items.chunks(per).map(postcard::to_allocvec).collect()
}

fn packed<T: Packed>(items: &[T], per: usize) -> Vec<Vec<u8>> {
    items.chunks(per).map(codec::pack).collect()
}

fn encode_effect(e: &Effect) -> Result<Vec<u8>, postcard::Error> {
    let rest = postcard::to_allocvec(e)?;
    let (vertices, edges) = (packed(&e.vertices, 8192), packed(&e.edges, 131_072));
    let (definitions, expansions) = (chunked(&e.definitions, 1024)?, packed(&e.expansions, 4096));
    fn of(v: &[Vec<u8>]) -> Vec<&serde_bytes::Bytes> {
        v.iter().map(|b| serde_bytes::Bytes::new(b)).collect()
    }
    postcard::to_allocvec(&Sections {
        rest: Cow::Owned(rest),
        vertices: of(&vertices),
        edges: of(&edges),
        definitions: of(&definitions),
        expansions: of(&expansions),
    })
}

type Relocated = std::sync::Arc<HashMap<Span, Span>>;

/// A place in the project's text by the name that held it, its rank there, and which of the texts it held that was.
pub(crate) type Place = ((Sym, u32, u32), Span);

/// What a fitting segment read, for [`Machine::tell_clock`].
type Told = (Vec<(Sym, u8)>, Vec<crate::engine::env::Guard>);

fn decoded<T>(syms: &[Sym], files: &[FileId], moved: &Relocated, read: impl FnOnce() -> Option<T>) -> Option<T> {
    codec::with(Mode::Decode { syms: syms.to_vec(), files: files.to_vec(), moved: moved.clone() }, read).0
}

/// A definition maker between two edges changes what `DependencyGraph` makes of them, so only copies without one between are dropped.
fn dedup_edges(edges: &mut Vec<CachedEdge>) {
    let mut makers = 0u64;
    let mut seen: HashMap<CachedEdge, u64> = HashMap::default();
    edges.retain(|e| {
        let kind = EdgeKind(e.2);
        if kind == EdgeKind::default() {
            makers += 1;
            return true;
        }
        let epoch = if kind.intersects(EdgeKind::READS) { makers } else { 0 };
        seen.insert(*e, epoch) != Some(epoch)
    });
}

enum Chunk {
    Vertices(Vec<CachedVertex>),
    Edges(Vec<CachedEdge>),
    Definitions(Vec<CachedDefinition>),
    Expansions(Vec<CachedExpansion>),
}

fn decode_chunk(kind: u8, bytes: &[u8], syms: &[Sym], files: &[FileId], moved: &Relocated) -> Option<Chunk> {
    decoded(syms, files, moved, || {
        Some(match kind {
            0 => Chunk::Vertices(codec::unpack(bytes)?),
            1 => Chunk::Edges(codec::unpack(bytes)?),
            2 => Chunk::Definitions(postcard::from_bytes(bytes).ok()?),
            _ => Chunk::Expansions(codec::unpack(bytes)?),
        })
    })
}

fn decode_effect(bytes: &[u8], syms: &[Sym], files: &[FileId], moved: &Relocated, workers: usize) -> Option<Effect> {
    let s: Sections = postcard::from_bytes(bytes).ok()?;
    let mut e: Effect = decoded(syms, files, moved, || postcard::from_bytes(&s.rest).ok())?;
    let jobs: Vec<(u8, &[u8])> = [&s.vertices, &s.edges, &s.definitions, &s.expansions]
        .iter()
        .enumerate()
        .flat_map(|(kind, list)| list.iter().map(move |b| (kind as u8, &***b)))
        .collect();
    let run = crate::analysis::budget::Run::current();
    let done =
        crate::util::parallel(if bytes.len() < PARALLEL_BYTES { 1 } else { workers }, &jobs, |&(kind, bytes)| {
            let _entered = run.as_ref().map(crate::analysis::budget::Run::enter);
            Moved(decode_chunk(kind, bytes, syms, files, moved))
        });
    for Moved(chunk) in done {
        match chunk? {
            Chunk::Vertices(v) => e.vertices.extend(v),
            Chunk::Edges(v) => e.edges.extend(v),
            Chunk::Definitions(v) => e.definitions.extend(v),
            Chunk::Expansions(v) => e.expansions.extend(v),
        }
    }
    Some(e)
}

#[derive(Clone, Serialize, Deserialize)]
struct Node<'a> {
    parent: Option<u32>,
    resume: Option<u32>,
    end: LineMark,
    last: bool,
    steps: u64,
    stamps: Vec<(String, u64)>,
    lookups: Vec<(String, LoadKind, Option<PathBuf>)>,
    names: Texts,
    paths: Vec<String>,
    written: Vec<(String, u64)>,
    pseudo: u16,
    /// Via `serde_bytes` for bulk copy (postcard's derived visit is per-byte).
    #[serde(borrow, with = "serde_bytes")]
    reads: Cow<'a, [u8]>,
    #[serde(borrow, with = "serde_bytes")]
    effect: Cow<'a, [u8]>,
}

#[derive(Serialize, Deserialize)]
struct Tree<'a> {
    root: Vec<(String, u64)>,
    #[serde(borrow)]
    nodes: Vec<Node<'a>>,
}

#[derive(Serialize, Deserialize)]
struct CacheFile<'a> {
    #[serde(borrow)]
    trees: Vec<Tree<'a>>,
}

/// A site and what its row counted before the segment: all uses and those of other kinds.
type Base = ((Span, Sym), u32, Vec<(MeaningKind, u32)>);

#[derive(Clone, Default)]
pub(super) struct Log {
    pub(super) definitions: Vec<(Definition, bool)>,
    pub(super) defined_at: HashMap<(Sym, Span), Vec<usize>>,
    children: Vec<(String, String)>,
    pub(super) touched: HashMap<(Span, Sym), (Expansion, u32)>,
    sites: Vec<Base>,
    pub(super) conditionals: (Vec<crate::analysis::facts::Conditional>, crate::fixed::LookupMap<Span, usize>),
    /// With whether the meaning the first use met is the one from before the segment.
    site_modes: HashMap<(Span, Sym), (crate::engine::mode::Modes, Vec<ControlDep>, bool)>,
    first_seen: HashSet<(Span, Sym)>,
    pub(super) shapes: Vec<(Sym, String)>,
    pub(super) gaps_seen: Vec<(Code, Sym)>,
    pub(super) gaps_new: Vec<(Code, Sym, usize)>,
    rows: Vec<(usize, u32)>,
    rows_seen: HashSet<usize>,
    csnames: Vec<(Span, CsnameRole)>,
    csname_spans: HashSet<Span>,
    /// Another run may lack the error from before the load, so a replay raises these again.
    repeated: Vec<RaisedError>,
    origins: Vec<((RegKind, u16), u8)>,
    identifications: Vec<(usize, Option<String>)>,
    opened: Vec<String>,
    written: std::cell::RefCell<std::collections::BTreeSet<String>>,
    spoiled: Option<&'static str>,
    def_splices: HashMap<usize, (usize, usize)>,
    def_holes: HashMap<usize, Vec<crate::engine::env::Hole>>,
}

impl Log {
    pub(super) fn define(&mut self, fact: Definition, relative: bool) {
        self.defined_at.entry((fact.name, fact.span)).or_default().push(self.definitions.len());
        self.definitions.push((fact, relative));
    }

    pub(super) fn back_to(&mut self, was: Self) {
        let now = std::mem::replace(self, was);
        (self.opened, self.written, self.spoiled) = (now.opened, now.written, now.spoiled);
    }
}

#[derive(Clone)]
struct Before {
    slots: crate::fixed::Chunked<Option<Binding>>,
    aliases: HashMap<Sym, Sym>,
    lists: Lists,
    def_owner: std::cell::OnceCell<Rc<HashMap<NodeId, Sym>>>,
    vertices: usize,
    raised: usize,
    loads: usize,
    counters: Vec<(u8, Option<i64>)>,
    steps: u64,
    forks: u64,
    progress: u64,
    assignments: u64,
    page: (u64, u64),
    names: (super::LineSeq, super::DigitsMade),
    recent_file_spans: Vec<Span>,
    reader: Option<NodeId>,
    limits: Vec<LimitHit>,
    builder: super::ListsState,
    carried: Carried,
    facts: FactMaps,
}

#[derive(Clone)]
struct FactMaps {
    absent: std::collections::BTreeSet<String>,
    found: std::collections::BTreeSet<String>,
    raw_read: std::collections::BTreeSet<String>,
    later_lines: std::collections::BTreeSet<(String, u32)>,
    written_files: std::collections::BTreeSet<String>,
    types: crate::fixed::LookupMap<Span, crate::analysis::roles::Ty>,
    slots: HashMap<Span, crate::analysis::facts::Slots>,
    length_fonts: crate::fixed::LookupMap<Span, Vec<u16>>,
    lines: HashMap<(FileId, u32), crate::engine::tex::LineRead>,
    spaces: crate::fixed::HotMap<Span, crate::engine::mode::Modes>,
    kept_spaces: crate::fixed::HotMap<Span, ()>,
    paragraph_enders: HashSet<Sym>,
    overfull: HashMap<(Span, crate::analysis::facts::Wide), crate::analysis::facts::Overfull>,
}

fn ends(text: &crate::analysis::facts::Text) -> [usize; 4] {
    [text.closed.len(), text.pars.len(), text.open.len(), text.kept.len()]
}

#[derive(Serialize, Deserialize, Default)]
struct FactsAdded {
    absent: Vec<String>,
    #[serde(default)]
    found: Vec<String>,
    #[serde(default)]
    raw_read: Vec<String>,
    written_files: Vec<String>,
    types: Vec<(Span, Option<crate::analysis::roles::Ty>)>,
    slots: Vec<(Span, Option<crate::analysis::facts::Slots>)>,
    length_fonts: Vec<(Span, Option<Vec<crate::analysis::facts::FontState>>)>,
    /// Keyed by a span, since a replay renumbers files in spans only.
    lines: Vec<(Span, Option<crate::engine::tex::LineRead>)>,
    vars: Vec<crate::analysis::facts::VarUse>,
    letters: Vec<(Span, char, bool)>,
    groups: Vec<(Span, Span)>,
    spaces: Vec<(Span, Option<crate::engine::mode::Modes>)>,
    kept_spaces: Vec<(Span, Option<()>)>,
    paragraph_enders: Vec<(Sym, bool)>,
    overfull: Vec<((Span, crate::analysis::facts::Wide), Option<crate::analysis::facts::Overfull>)>,
    conditionals: Vec<crate::analysis::facts::Conditional>,
    ends: [bool; 4],
    literals: Vec<(Span, String)>,
    drawn: bool,
    raised: Vec<crate::analysis::facts::RaisedError>,
    items: Vec<crate::analysis::facts::ListItem>,
    label_counters: Vec<(String, String, bool)>,
    skips: Vec<usize>,
}

impl Before {
    fn def_owner(&self) -> &HashMap<NodeId, Sym> {
        self.def_owner.get_or_init(|| {
            let mut owner = HashMap::default();
            for (i, slot) in self.slots.iter().enumerate() {
                for def in slot.iter().flat_map(|b| b.defs.iter()) {
                    owner.entry(def.site).or_insert(Sym(i as u32));
                }
            }
            Rc::new(owner)
        })
    }
}

#[derive(Default, Clone)]
struct Marks {
    names: usize,
    reached: usize,
    edges: usize,
    links: usize,
    extents: usize,
    calls: usize,
    observed: usize,
    definitions: usize,
    shapes: usize,
    gaps_seen: usize,
    gaps_new: usize,
    csnames: usize,
    name_reads: usize,
    left: [usize; 3],
    origins: usize,
    identifications: usize,
    opened: usize,
    loads: usize,
    occurrences: usize,
    colors: usize,
    color_uses: usize,
    color_stack: usize,
    vars: usize,
    letters: usize,
    groups: usize,
    diagnostics: usize,
    literals: usize,
    raised: usize,
    items: usize,
    label_counters: usize,
    skips: usize,
    touched: usize,
    quantities: usize,
    text: usize,
    ends: [usize; 4],
    metadata: Vec<Metadata>,
    files: usize,
    children: usize,
    steps: u64,
    lua: (usize, u64),
}

#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
struct Rest {
    input: usize,
    depth: usize,
    conds: usize,
    cds: usize,
    testing: usize,
    prefixes: (bool, bool, bool, bool),
    long_argument: bool,
    runaway: crate::analysis::machine::Runaway,
    within: usize,
    held: usize,
    edef_depth: usize,
    scanning: usize,
    scan_undecided: bool,
    pdf_string: bool,
    def_body_depth: Option<usize>,
    noexpanded: bool,
    choices: usize,
    scans: usize,
    packages: usize,
    file_depth: u16,
    aux: (bool, usize),
    pinned: usize,
    budget: Option<u64>,
    forking: bool,
    halted: bool,
    command_level: bool,
    held_tokens: usize,
    reader: bool,
    /// tex.web § 282.
    after: usize,
    /// A replay sets these without the save stack, so the group's end must not see a change.
    local: Option<(Vec<(char, crate::engine::tex::Cats)>, i32)>,
    /// A line it wrote or a name it read is in `Effect::left`, so it ends no stretch at rest.
    own: bool,
    read_as: Vec<crate::engine::source::Reading>,
}

/// The stamp of such a path is the size class, not a content hash.
const ONLY_SIZE: char = '\0';
/// The stamp of such a path is the file's time.
const ONLY_DATE: char = '\u{1}';

fn stamp_asked(path: &str) -> Option<u64> {
    use crate::project::overlay::{dated, sized, stamp_of};
    match path.strip_suffix(ONLY_SIZE) {
        Some(path) => Some(sized(Path::new(path))),
        None => path.strip_suffix(ONLY_DATE).map(|path| stamp_of(dated(Path::new(path)))),
    }
}

#[derive(Clone)]
pub(super) struct Recorder {
    pub(super) file: FileId,
    pub(super) expansions_start: usize,
    pub(super) log: Log,
    frame: usize,
    name: String,
    cache: PathBuf,
    site: Span,
    root: Vec<(String, u64)>,
    parent: Option<u32>,
    parent_id: Option<u64>,
    before: Before,
    rest: Rest,
    marks: Marks,
    last_line: u32,
    label: String,
    started: std::time::Instant,
    chain: Vec<Node<'static>>,
    read_from: u64,
    lists: Option<Lists>,
    lookups: usize,
    seg_gaps: HashSet<(Code, Sym)>,
    seg_vertices: NodeId,
    seg_outputs: super::Outputs,
    seg_looks: [u64; 2],
    conds: Rc<Vec<super::CondFrame>>,
    pub(super) seg_call: Option<(Sym, Span)>,
    seg_call_finished: bool,
    seg_start: HashMap<Sym, Option<Binding>>,
    seg_prior: HashMap<Sym, Option<Binding>>,
    seg_assigned: Vec<Sym>,
    seg_copies: HashMap<Sym, (usize, i64)>,
    served: u64,
    kind: LoadKind,
    resume: Option<u32>,
    /// Only request lines before this one are stored again.
    until: Option<u32>,
    open_from: [u64; OPENABLE.len()],
    progress: u64,
    pub(super) stream_writes_from: u64,
}

#[derive(Default)]
pub(super) struct Rehearsals<'a>(Vec<Rehearsal<'a>>);

impl Clone for Rehearsals<'_> {
    fn clone(&self) -> Self {
        Self::default()
    }
}

pub(super) struct Rehearsal<'a> {
    parent: FileId,
    /// Files open where it was asked, if the main loop made the copy, on one path.
    open: Option<u16>,
    /// Steps where the asked file had ended.
    ended: Option<u64>,
    run: Box<Machine<'a>>,
    asked: super::Asked,
}

/// A run that reads what another run has read.
#[derive(Clone, Copy)]
pub(super) struct Following {
    parent: FileId,
    stored: bool,
    /// It follows until no more files are open.
    pub(super) until: Option<u16>,
}

#[derive(Clone)]
pub(super) struct Suspended {
    pub(super) file: FileId,
    frame: usize,
    name: String,
    kind: LoadKind,
    cache: PathBuf,
    site: Span,
    root: Vec<(String, u64)>,
    rest: Rest,
    pub(super) parent: Option<u32>,
    pub(super) parent_id: Option<u64>,
    started: std::time::Instant,
}

impl Suspended {
    fn of(rec: &Recorder) -> Self {
        Suspended {
            file: rec.file,
            frame: rec.frame,
            name: rec.name.clone(),
            kind: rec.kind,
            cache: rec.cache.clone(),
            site: rec.site,
            root: rec.root.clone(),
            rest: rec.rest.clone(),
            parent: None,
            parent_id: None,
            started: rec.started,
        }
    }
}

const STALE: &str = "stale: ";

fn held(name: &str, kind: LoadKind) -> String {
    if kind == LoadKind::Class { format!("{name}.cls") } else { name.to_string() }
}

fn family(name: &str) -> String {
    let safe: String =
        name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '_' }).collect();
    format!("package-{safe}")
}

pub struct TreeSize {
    pub root: Vec<(String, u64)>,
    pub segments: usize,
    pub steps: u64,
    pub reads: usize,
    pub effect: usize,
    pub sections: [usize; 5],
}

pub fn tree_sizes(path: &Path) -> Option<Vec<TreeSize>> {
    let bytes = std::fs::read(path).ok()?;
    let file: CacheFile = postcard::from_bytes(crate::caches::unsealed(path, &bytes).ok()?).ok()?;
    Some(
        file.trees
            .iter()
            .map(|t| TreeSize {
                root: t.root.clone(),
                segments: t.nodes.len(),
                steps: t.nodes.iter().map(|n| n.steps).sum(),
                reads: t.nodes.iter().map(|n| n.reads.len()).sum(),
                effect: t.nodes.iter().map(|n| n.effect.len()).sum(),
                sections: t.nodes.iter().filter_map(|n| postcard::from_bytes::<Sections>(&n.effect).ok()).fold(
                    [0; 5],
                    |mut sum, s| {
                        let lists = [&s.vertices, &s.edges, &s.definitions, &s.expansions];
                        sum[0] += s.rest.len();
                        for (i, list) in lists.iter().enumerate() {
                            sum[i + 1] += list.iter().map(|b| b.len()).sum::<usize>();
                        }
                        sum
                    },
                ),
            })
            .collect(),
    )
}

pub fn served(state: &str) -> bool {
    state == "cached" || state.ends_with(PARTLY) || (state.ends_with(EXTENDED) && !state.contains(" ("))
}

const EXTENDED: &str = "% cached, rest stored";

const PARTLY: &str = "% cached, rest read";

pub fn prune(dir: &Path, keep: crate::caches::format::Keep) -> crate::caches::format::Pruned {
    crate::caches::format::prune_caches(dir, keep)
}

fn cache_file(dir: &Path, name: &str, key: u64) -> PathBuf {
    dir.join(format!("{}-{}-{key:016x}.postcard", family(name), crate::caches::format::cache_key()))
}

fn moved_keys<V>(change: Vec<(Span, Option<V>)>, at: impl Fn(Span) -> Span) -> Vec<(Span, Option<V>)> {
    change.into_iter().map(|(k, v)| (at(k), v)).collect()
}

fn span_out(span: Span, site: Span) -> Span {
    if span == site { Span::new(LOAD_SITE, 0, 0) } else { span }
}

fn own_syms(node: &Node) -> Vec<Sym> {
    (0..node.names.len() as u32).map(Sym).collect()
}

fn renumbered(known: &[((RegKind, u16), u8)], shift: &HashMap<u8, i64>, kind: RegKind, index: i64) -> i64 {
    match origin_of(known, kind, index) {
        Some(counter) => index + shift.get(&counter).copied().unwrap_or(0),
        None => index,
    }
}

fn span_in(span: Span, site: Span) -> Span {
    if span.file == LOAD_SITE { site } else { span }
}

fn role_out(role: CsnameRole) -> (u8, bool, bool) {
    match role {
        CsnameRole::Use => (0, false, false),
        CsnameRole::Define { global, expand } => (1, global, expand),
        CsnameRole::Let => (2, false, false),
        CsnameRole::LetTo => (3, false, false),
        CsnameRole::Test => (4, false, false),
    }
}

fn role_in(kind: u8, global: bool, expand: bool) -> CsnameRole {
    match kind {
        1 => CsnameRole::Define { global, expand },
        2 => CsnameRole::Let,
        3 => CsnameRole::LetTo,
        4 => CsnameRole::Test,
        _ => CsnameRole::Use,
    }
}

fn binding_digest(binding: Option<&Binding>, alias: Option<&str>, kinds: u8) -> u64 {
    let mut hash = Digest::new();
    if kinds & MEANING != 0 {
        match binding {
            Some(b) if b.meaning != Meaning::Undefined => hash.put(&b.meaning),
            _ => hash.write(&[0]),
        }
        hash.put(&alias);
    }
    if kinds & VALUE != 0 {
        hash.put(&binding.map_or(&Value::Unknown, |b| &b.value));
    }
    if kinds & DEFS != 0 {
        hash.put(&binding.is_some_and(|b| !b.defs.is_empty()));
    }
    if kinds & SKIP != 0 {
        hash.put(&crate::analysis::machine::CondDepth::role(binding.and_then(|b| b.meaning.prim())));
    }
    if kinds & DEFINED != 0 {
        hash.put(&binding.is_some_and(|b| b.meaning != Meaning::Undefined));
    }
    if kinds & SHAPE != 0 {
        match binding.map(|b| &b.meaning) {
            Some(Meaning::Macro(_)) => hash.write(&[1]),
            Some(meaning) if *meaning != Meaning::Undefined => {
                hash.put(meaning);
                hash.put(&alias);
            }
            _ => hash.write(&[0]),
        }
    }
    if kinds & COPY != 0 {
        hash.put(&binding.is_some_and(|b| crate::engine::env::copied_text(&b.meaning).is_some()));
    }
    // Assigning a value turns an empty slot into a new register slot.
    if kinds & KEPT != 0 {
        let (meaning, certain) = binding.map_or((&Meaning::Unknown, true), |b| (&b.meaning, b.certain));
        hash.put(&(meaning, certain));
    }
    hash.0
}

#[derive(Serialize, Deserialize)]
struct LuaHome {
    trees: u64,
    folder: Option<PathBuf>,
}

const MEANING: u8 = 1;
const VALUE: u8 = 2;
const KEPT: u8 = 4;
const DEFINED: u8 = 8;
const SKIP: u8 = 16;
const DEFS: u8 = 32;
const COPY: u8 = 64;
const SHAPE: u8 = 128;

const KINDS: [&str; 8] =
    ["meaning", "value", "kept part", "definedness", "conditional role", "definition sites", "copied text", "shape"];

fn plain() -> Mode {
    Mode::Encode { syms: HashMap::default(), sym_order: Vec::new(), files: HashMap::default(), file_order: Vec::new() }
}

/// A name, the rank of a place in what it holds, and the place.
type Ranked = (Sym, u32, Span);

/// Adds the places the hash mode met since the last call, all held by `sym`.
fn ranked(mode: &Mode, sym: Sym, places: &mut Vec<Ranked>) {
    let Mode::Hash { seen, .. } = mode else { unreachable!("the hash mode comes back") };
    places.extend(seen[places.len()..].iter().zip(0..).map(|(at, rank)| (sym, rank, *at)));
}

fn hold(known: &mut Vec<Place>, places: Vec<Ranked>) {
    for (sym, rank, at) in places {
        let same = known.iter().filter(|((s, r, _), _)| (*s, *r) == (sym, rank));
        let (nth, held) = same.fold((0, false), |(n, held), (_, is)| (n + 1, held || *is == at));
        if !held {
            known.push(((sym, rank, nth), at));
        }
    }
}

/// Those of `places` that `effect` names: read back with each in a file of its own, its files tell.
fn named_of(effect: &Effect, mut places: Vec<Place>) -> Option<Vec<Place>> {
    if places.is_empty() {
        return Some(places);
    }
    let (bytes, Mode::Encode { sym_order, file_order, .. }) = codec::with(plain(), || encode_effect(effect)) else {
        return None;
    };
    places.retain(|(_, at)| file_order.contains(&at.file));
    let mut spots: Vec<Span> = places.iter().map(|(_, at)| *at).collect();
    spots.sort_unstable();
    spots.dedup();
    let syms: Vec<Sym> = sym_order.into_iter().map(Sym).collect();
    let mut named: HashSet<Span> = HashSet::default();
    for spots in spots.chunks(64) {
        let apart = |i: usize| LOAD_SITE - 1 - i as FileId;
        let moved = spots.iter().enumerate().map(|(i, at)| (*at, Span::new(apart(i), 1, 1))).collect();
        let read = decode_effect(bytes.as_ref().ok()?, &syms, &file_order, &Relocated::new(moved), 1)?;
        let (_, Mode::Encode { file_order, .. }) = codec::with(plain(), || encode_effect(&read)) else { return None };
        named.extend(spots.iter().enumerate().filter(|(i, _)| file_order.contains(&apart(*i))).map(|(_, at)| *at));
    }
    places.retain(|(_, at)| named.contains(at));
    Some(places)
}

fn hash_mode(m: &Machine, placeless: bool) -> Mode {
    let (names, own) = &*hash_names(m);
    let n = m.out.files.len();
    let own = if placeless { own[..n].to_vec() } else { Vec::new() };
    Mode::Hash { names: m.out.interner.names(), files: names[..n].to_vec(), own, seen: Vec::new() }
}

pub(super) fn hash_names<'m>(m: &'m Machine) -> std::cell::Ref<'m, (Vec<Rc<str>>, Vec<bool>)> {
    let mut known = m.hash_files.borrow_mut();
    let (names, own) = &mut *known;
    if names.len() < m.out.files.len() {
        let roots = m.cache_roots();
        for i in names.len()..m.out.files.len() {
            names.push(match i as FileId == m.out.main_file {
                true => Rc::from(MAIN),
                false => Rc::from(roots.canonical(&m.out.files[i].path)),
            });
            own.push(m.out.project_file(i as FileId));
        }
    }
    drop(known);
    m.hash_files.borrow()
}

impl super::Analysis {
    fn answer_roots(&self) -> crate::caches::format::Roots {
        let (d, dir) = (&self.distribution, self.main_dir());
        crate::caches::format::Roots::new(&d.roots, d.bundle.as_deref(), Some(&dir))
    }

    pub(crate) fn binding_prints(&self, env: &crate::engine::env::Env, syms: &[(Sym, bool)]) -> Vec<u64> {
        let named = || {
            let roots = self.answer_roots();
            let name = |(i, f): (usize, &super::FileInfo)| match i as FileId == self.main_file {
                true => (Rc::from(MAIN), true),
                false => (Rc::from(roots.canonical(&f.path)), self.project_file(i as FileId)),
            };
            self.files.iter().enumerate().map(name).unzip()
        };
        let (files, own): &(Vec<Rc<str>>, Vec<bool>) = self.sandboxes.asks.files.get_or_init(named);
        let mode =
            Mode::Hash { names: self.interner.names(), files: files.clone(), own: own.clone(), seen: Vec::new() };
        let print = |(sym, kind): &(Sym, bool)| {
            let alias = env.aliases.get(sym).map(|a| self.interner.name(*a));
            Self::slot_print(env.peek(sym.0), alias, *kind)
        };
        codec::with(mode, || syms.iter().map(print).collect()).0
    }

    fn slot_print(binding: Option<&Binding>, alias: Option<&str>, kind: bool) -> u64 {
        let mut hash = Digest::new();
        if let Some(kind) = crate::engine::env::kind_of(binding).filter(|_| kind) {
            hash.put(&kind);
            return hash.0;
        }
        hash.word(binding_digest(binding, alias, MEANING | VALUE));
        hash.put(&binding.is_none_or(|b| b.certain));
        hash.put(&binding.and_then(|b| b.may.as_deref()));
        hash.0
    }

    pub(crate) fn unbound_print(&self, kind: bool) -> u64 {
        Self::slot_print(None, None, kind)
    }

    /// Answers are shared across installations, so one that depends on an installation records it.
    pub(crate) fn answers_key(&self) -> Option<u64> {
        crate::caches::format::enabled_cache_dir(&self.settings).filter(|_| self.settings.cache.answers)?;
        let (roots, cfg) = (self.answer_roots(), crate::analysis::probe::sandbox_config(&self.settings));
        let local = |p: &PathBuf| PathBuf::from(roots.canonical(&p.display().to_string()));
        let limits = &self.settings.limits;
        let mut hash = Digest::new();
        hash.put(&(self.plugins.format_engine(), limits.probe_steps, limits.probe_contexts));
        let mut settings = cfg.interpretation(&local, self.plugins.shell_escape());
        settings.texlive.year = None;
        hash.write(serde_json::to_string(&settings).unwrap_or_default().as_bytes());
        Some(hash.0)
    }

    fn answers_at(&self, key: u64) -> Option<PathBuf> {
        let name = format!(
            "answers-{}-{}-{key:016x}.postcard",
            self.plugins.format_engine(),
            crate::caches::format::cache_key()
        );
        Some(crate::caches::format::enabled_cache_dir(&self.settings)?.join(name))
    }

    pub(crate) fn answers_kept(&self, key: u64) -> Option<crate::analysis::answers::Store> {
        crate::caches::kept(&self.answers_at(key)?)
    }

    pub(crate) fn keep_answers(&self, key: u64, answers: &crate::analysis::answers::Store) {
        self.answers_at(key).into_iter().for_each(|file| _ = crate::caches::keep(&file, answers));
    }

    pub(crate) fn answers_file(
        &self,
        mut read: crate::project::overlay::Read,
        out: bool,
    ) -> crate::project::overlay::Read {
        use crate::project::overlay::Asked;
        if !matches!(read.asked, Asked::Variable | Asked::Zone) {
            let (roots, path) = (self.answer_roots(), read.path.display().to_string());
            read.path = if out { roots.encode(&path) } else { roots.decode(&path) }.into();
        }
        read
    }

    pub(crate) fn answers_installation(&self) -> u64 {
        let mut hash = Digest::new();
        hash.put(&(crate::caches::distribution::index_id(&self.distribution.roots), self.distribution.year));
        hash.0
    }
}

pub(super) fn kernel_paths(m: &Machine, n: usize) -> Option<u64> {
    let (names, own) = &*hash_names(m);
    let mut hash = Digest::new();
    names.get(1..=n)?.iter().for_each(|name| hash.put(&**name));
    (!own[1..=n].contains(&true)).then_some(hash.0)
}

const ALLOCATION_COUNTERS: std::ops::RangeInclusive<i64> = 10..=19;

fn allocates(counter: u8) -> &'static [RegKind] {
    match counter {
        10 => &[RegKind::Count],
        11 => &[RegKind::Dimen],
        12 => &[RegKind::Skip],
        13 => &[RegKind::MuSkip],
        14 => &[RegKind::Box, RegKind::Char],
        15 => &[RegKind::Toks],
        16 => &[RegKind::Read, RegKind::Char],
        17 => &[RegKind::Write, RegKind::Char],
        18 => &[RegKind::Char],
        _ => &[RegKind::Box, RegKind::Count, RegKind::Dimen, RegKind::Skip, RegKind::Char],
    }
}

fn relocate_text(text: &str, relocate: &dyn Fn(RegKind, i64) -> i64) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('\\') {
        out.push_str(&rest[..=at]);
        rest = &rest[at + 1..];
        let Some(kind) =
            REGISTERS[..6].iter().copied().filter(|k| rest.starts_with(k.as_str())).max_by_key(|k| k.as_str().len())
        else {
            continue;
        };
        let digits = rest[kind.as_str().len()..].bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            continue;
        }
        let end = kind.as_str().len() + digits;
        let index: i64 = rest[kind.as_str().len()..end].parse().unwrap_or(0);
        out.push_str(kind.as_str());
        out.push_str(&relocate(kind, index).to_string());
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

pub(super) fn storage_register(name: &str) -> Option<(RegKind, i64)> {
    let rest = name.strip_prefix(super::REGISTER)?;
    REGISTERS.iter().find_map(|kind| {
        let digits = rest.strip_prefix(kind.as_str())?;
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some((*kind, digits.parse().ok()?))
    })
}

impl Machine<'_> {
    fn text_digest(&self, text: &[Token]) -> u64 {
        let names = self.out.interner.names();
        codec::text_digest(text, &names, &hash_names(self).0, &[], &mut Vec::new())
    }

    pub(crate) fn cache_roots(&self) -> crate::caches::format::Roots {
        crate::caches::format::Roots::new(
            &self.out.distribution.roots,
            self.out.distribution.bundle.as_deref(),
            Some(&self.base),
        )
    }

    fn trees(&self) -> u64 {
        let mut hash = Digest::new();
        hash.put(&(&self.out.distribution.roots, &self.out.distribution.bundle));
        hash.0
    }

    fn traced_load(&self) -> bool {
        let inside = crate::engine::tex::Span { file: crate::engine::tex::FileId::MAX, line: 0, col: 0 };
        self.cfg.trace_lines.is_none() || self.cfg.trace_steps.is_some() || self.in_trace_range(inside)
    }

    fn cacheable_text(&self, file: FileId) -> bool {
        self.cfg.cache.files
            && self.out.document_depth.is_some()
            && self.project_file(file)
            && !self.out.file_path(file).is_some_and(|p| self.out.build_file(p))
    }

    /// Below the top level a replay reads only the file, and a suspended outer load resumes once its file is on top
    /// again at rest.
    fn cacheable_at_push(&self, kind: LoadKind, name: &str, file: FileId) -> bool {
        let reason = if !(matches!(kind, LoadKind::Package | LoadKind::Class)
            || kind == LoadKind::Input && self.cacheable_text(file))
            || !self.cfg.cache.enabled
            || self.budget.is_some()
        {
            return false;
        } else if self.cfg.trace
            // A file whose steps are numbered is run, whatever `--lines` keeps.
            && (kind == LoadKind::Input || self.traced_load())
        {
            "the run traces"
        } else if !self.cfg.opaque_conditionals.is_empty() && self.project_file(file) {
            "its switches are left undecided"
        } else if self.beside_paths() || !self.cds.is_empty() || self.conds.iter().any(|c| c.dep) {
            "it is loaded under a conditional"
        } else if self.mode != crate::engine::mode::Modes::VERTICAL {
            "it is loaded inside a paragraph or a box"
        } else if !self.held.is_empty() || self.edef_depth != 0 || self.scanning != 0 {
            "it is loaded from inside an expansion"
        } else if !self.testing.is_empty() || self.pdf_string {
            "it is loaded while a test is read"
        } else if self.halted || self.out.exhausted {
            "the analysis ran out of budget"
        } else if self.pressure > 0 {
            DEGRADED
        } else {
            return true;
        };
        if self.cfg.verbose >= 1 || reason == DEGRADED {
            crate::util::progress::note!(
                "satex: {name} is not cached: {reason} ({} conditionals open, {} undecided, branch depth {})",
                self.conds.len(),
                self.cds.len(),
                self.env.forking()
            );
        }
        false
    }

    fn open_counters(&self) -> [&std::cell::Cell<u64>; OPENABLE.len()] {
        let used = &self.state_used;
        [
            &self.streams_used,
            &self.outer_calls_used,
            &self.recent_sites_used,
            &self.shell_escape_used,
            &used.outputs,
            &used.pending,
            &used.conds,
        ]
    }

    pub(crate) fn recording_load(&self) -> bool {
        self.package_capture.is_some()
    }

    pub(crate) fn note_outputs(&self) {
        self.state_used.outputs.set(self.state_used.outputs.get() + 1);
    }

    pub(crate) fn note_written(&self, name: &str) {
        if let Some(rec) = &self.package_capture {
            let mut written = rec.log.written.borrow_mut();
            if !written.contains(name) {
                written.insert(name.to_string());
            }
        }
    }

    pub(super) fn note_held_writes(&self) {
        self.state_used.pending.set(self.state_used.pending.get() + 1);
    }

    pub(crate) fn note_conds(&self, last: bool) {
        if self.package_capture.as_ref().is_some_and(|rec| !last || self.conds.len() <= rec.conds.len()) {
            self.state_used.conds.set(self.state_used.conds.get() + 1);
        }
    }

    pub(super) fn note_parted(
        &self,
        a: &super::Outputs,
        b: &super::Outputs,
        held: &super::Pending,
        other: &super::Pending,
    ) {
        if self.package_capture.is_none() {
            return;
        }
        if !Rc::ptr_eq(a, b) {
            a.keys().chain(b.keys()).filter(|n| a.get(*n) != b.get(*n)).for_each(|n| self.note_written(n));
        }
        if !Rc::ptr_eq(held, other) && held != other {
            self.note_held_writes();
        }
    }

    fn written_digest(&self, outputs: &super::Outputs, name: &str) -> u64 {
        let mut hash = Digest::new();
        hash.put(&(self.entry_in(outputs, name), Self::may_have_made(outputs, name)));
        hash.0
    }

    pub(crate) fn list_looks(&self) -> [u64; 2] {
        [
            self.natural.looks() + self.natural.ends() + self.material.looks(),
            self.main_tail.looks() + self.main_depth.looks(),
        ]
    }

    pub(super) fn list_set_aside(&mut self, looks: u64) {
        let now = self.list_looks()[0];
        if let Some(rec) = self.package_capture.as_mut().filter(|rec| rec.seg_looks[0] == looks) {
            rec.seg_looks[0] = now;
        }
    }

    pub(crate) fn shell_escape(&self) -> crate::project::config::ShellEscape {
        self.shell_escape_used.set(self.shell_escape_used.get() + 1);
        self.out.plugins.shell_escape()
    }

    fn open_counts(&self) -> [u64; OPENABLE.len()] {
        self.open_counters().map(|c| c.get())
    }

    fn pseudo_levels(&self) -> u16 {
        self.expanding.get(self.pseudo_file.0 as usize).copied().unwrap_or(0)
    }

    pub(super) fn fixed_state(&self, site: Span) -> Vec<(String, u64)> {
        let (digest, _) = codec::with(hash_mode(self, false), || {
            let mut parts: Vec<(String, u64)> = Vec::new();
            let mut hash = Digest::new();
            hash.put(&(crate::caches::format::cache_key(), self.out.plugins.format_engine()));
            parts.push(("engine".into(), std::mem::replace(&mut hash, Digest::new()).0));
            let roots = self.cache_roots();
            let local = |p: &PathBuf| PathBuf::from(roots.canonical(&p.display().to_string()));
            let settings = self.cfg.interpretation(&local, Default::default());
            hash.write(serde_json::to_string(&settings).unwrap_or_default().as_bytes());
            parts.push(("configuration".into(), std::mem::replace(&mut hash, Digest::new()).0));
            hash.put(&(SHELL_ESCAPE, self.out.plugins.shell_escape().level()));
            parts.push((SHELL_ESCAPE.into(), std::mem::replace(&mut hash, Digest::new()).0));
            hash.put(&self.cfg.record_arguments);
            parts.push((ARGUMENTS.into(), std::mem::replace(&mut hash, Digest::new()).0));
            hash.put(&(self.prefixes.global, self.prefixes.long, self.prefixes.outer, self.prefixes.protected));
            hash.put(&self.after_assignment);
            hash.put(&(self.long_argument, self.runaway, self.out.document_depth));
            // tex.web § 82.
            hash.put(&self.tex_errors);
            parts.push(("prefixes and flags".into(), std::mem::replace(&mut hash, Digest::new()).0));
            hash.put(&self.section.as_deref());
            parts.push(("section".into(), std::mem::replace(&mut hash, Digest::new()).0));
            hash.put(&self.stream_texts());
            parts.push((STREAMS.into(), std::mem::replace(&mut hash, Digest::new()).0));
            let job = format!("{}.", self.job_name());
            let named = |n: &str| n.strip_prefix(&job).map_or(n.to_string(), |rest| format!("\\jobname.{rest}"));
            let mut outputs: Vec<_> = self.outputs.iter().map(|(n, t)| (named(n), t)).collect();
            outputs.sort();
            let mut streams: Vec<_> = self.stream_files.iter().map(|(n, file)| (*n, named(file))).collect();
            streams.sort();
            hash.put(&(outputs, streams));
            parts.push((WRITTEN.into(), std::mem::replace(&mut hash, Digest::new()).0));
            hash.put(&super::plain_pending(&self.pending));
            parts.push((HELD_WRITES.into(), std::mem::replace(&mut hash, Digest::new()).0));
            // Keyed by name, since a replay changes the order symbols are interned in.
            let name = |sym: &Sym| self.out.interner.name(*sym);
            let mut pinned: Vec<Sym> = self.pinned.iter().copied().collect();
            pinned.sort_by_key(name);
            hash.put(&pinned);
            parts.push(("pinned names".into(), std::mem::replace(&mut hash, Digest::new()).0));
            let (outer, last) = self.within.split_at(self.within.len().saturating_sub(1));
            hash.put(&last.iter().map(|(sym, _)| *sym).collect::<Vec<Sym>>());
            parts.push(("enclosing expansion".into(), std::mem::replace(&mut hash, Digest::new()).0));
            hash.put(&outer.iter().map(|(sym, _)| *sym).collect::<Vec<Sym>>());
            parts.push((OUTER_CALLS.into(), std::mem::replace(&mut hash, Digest::new()).0));
            let mut recent: Vec<_> = self
                .expansion_sites
                .iter()
                .filter(|(_, s)| s.progress == self.site_progress())
                .map(|((span, sym), s)| (span_out(*span, site), *sym, s.repeats))
                .collect();
            let file = |f: FileId| self.out.files.get(f as usize).map(|f| f.path.to_string());
            recent.sort_by_cached_key(|(span, sym, _)| (file(span.file), span.line, span.col, name(sym).to_string()));
            hash.put(&recent);
            parts.push((RECENT_SITES.into(), std::mem::replace(&mut hash, Digest::new()).0));
            let conds: Vec<(u8, Option<i8>, Span)> =
                self.conds.iter().map(|c| (c.limit as u8, c.kind, span_out(c.at, site))).collect();
            hash.put(&conds);
            parts.push((OPEN_CONDS.into(), std::mem::replace(&mut hash, Digest::new()).0));
            hash.put(&self.wild);
            parts.push(("the wild names".into(), std::mem::replace(&mut hash, Digest::new()).0));
            parts
        });
        digest
    }

    fn root_state(
        &self,
        site: Span,
        path: &str,
        own: bool,
        read_as: &[crate::engine::source::Reading],
    ) -> Vec<(String, u64)> {
        let mut parts = self.fixed_state(site);
        let mut hash = Digest::new();
        hash.put(&(self.catcodes.changes(&CatcodeTable::latex()), self.end_line.0, self.name(self.par)));
        parts.push(("category codes".into(), hash.0));
        // tex.web § 283: locals and the save stack hold only at the group level they were read at.
        let mut hash = Digest::new();
        hash.put(&self.env.depth());
        parts.push(("the group level".into(), hash.0));
        let mut special: Vec<(&str, bool, bool)> = (self.env.special_kinds(self.out.interner.len()).into_iter())
            .map(|(sym, outer, param)| (self.name(sym), outer, param))
            .collect();
        special.sort_unstable();
        let mut hash = Digest::new();
        hash.put(&special);
        parts.push(("the \\outer and parameter names".into(), hash.0));
        let roots = self.cache_roots();
        let mut hash = Digest::new();
        hash.put(&(roots.canonical(path), crate::caches::format::content_hash(Path::new(path))));
        parts.push(("the package file".into(), hash.0));
        let mut hash = Digest::new();
        for frame in self.input.iter().filter(|_| own) {
            if let Frame::File { mouth, .. } = frame {
                hash.put(&crate::caches::format::content_hash(Path::new(&self.out.files[mouth.file as usize].path)));
            }
        }
        parts.push(("the files it is read from".into(), hash.0));
        let mut hash = Digest::new();
        let lua: Vec<String> = self.lua.files().iter().map(|f| roots.canonical(&f.display().to_string())).collect();
        hash.put(&lua);
        parts.push(("the Lua files read".into(), hash.0));
        let mut hash = Digest::new();
        hash.put(&read_as);
        parts.push(("the encoding it is read in".into(), hash.0));
        // What it defines is then recorded beside what other paths may have defined.
        if self.on_paths() {
            parts.push(("a path that ended before".into(), 1));
        }
        parts
    }

    fn stream_texts(&self) -> Keyed<i64, Vec<StreamText>> {
        let roots = self.cache_roots();
        let text = |a: &super::At| (relocated(&a.lines, |path| roots.encode(path)), a.lo, a.hi);
        keyed(self.streams.iter().map(|(n, texts)| (*n, texts.iter().map(text).collect())))
    }

    fn lists(&self) -> Lists {
        let roots = self.cache_roots();
        Lists {
            catcodes: self.catcodes.changes(&CatcodeTable::latex()),
            end_line: self.end_line.0,
            loaded: self.loaded.to_vec(),
            readers: self.readers.to_vec(),
            class_options: self.class_options.clone(),
            wild: self.wild.clone(),
            verbatim: keyed(self.verbatim_environments.iter().map(|n| (n.clone(), ()))),
            section: self.section.as_deref().map(str::to_string),
            lua: self.lua.files().iter().map(|f| PathBuf::from(roots.encode(&f.display().to_string()))).collect(),
            streams: self.stream_texts(),
            outputs: keyed(self.outputs.iter().map(|(n, t)| (n.clone(), t.clone()))),
            pending: super::plain_pending(&self.pending),
            held: None,
            aliases: keyed(self.env.aliases.iter().map(|(k, v)| (*k, *v))),
        }
    }

    fn before_state(&self) -> Before {
        let noting = self.env.touched.noting(false);
        let slots = self.env.bindings(self.out.interner.len());
        self.env.touched.noting(noting);
        let graph = &self.out.graph;
        let counters = ALLOCATION_COUNTERS
            .map(|n| {
                (n as u8, self.register_sym_peek(n).and_then(|sym| self.env.get(sym)).and_then(|b| b.value.as_int()))
            })
            .collect();
        Before {
            slots,
            aliases: self.env.aliases.clone(),
            lists: self.lists(),
            def_owner: std::cell::OnceCell::new(),
            vertices: graph.made(),
            reader: graph.reader,
            limits: self.out.limits.clone(),
            builder: self.lists_state(),
            loads: self.out.facts.loads.len(),
            raised: self.out.facts.raised.len(),
            counters,
            steps: self.out.steps,
            forks: self.out.forks,
            progress: self.source_progress,
            assignments: self.env.assignments,
            page: (self.pages, self.lines_read),
            names: (self.line_seq, self.digits_made),
            recent_file_spans: (*self.recent_file_spans).clone(),
            carried: self.carried.clone(),
            facts: FactMaps {
                absent: self.out.facts.absent.clone(),
                found: self.out.facts.found.clone(),
                raw_read: self.out.facts.raw_read.clone(),
                later_lines: self.out.facts.later_lines.clone(),
                written_files: self.out.facts.written_files.clone(),
                types: (*self.out.facts.types).clone(),
                slots: (*self.out.facts.slots).clone(),
                length_fonts: (*self.out.facts.length_fonts).clone(),
                lines: (*self.out.facts.lines).clone(),
                spaces: (*self.out.facts.spaces).clone(),
                kept_spaces: (*self.out.facts.kept_spaces).clone(),
                paragraph_enders: (*self.out.facts.paragraph_enders).clone(),
                overfull: (*self.out.facts.overfull).clone(),
            },
        }
    }

    fn facts_added(&self, before: &FactMaps, m: &Marks, site: Span) -> Option<FactsAdded> {
        let f = &self.out.facts;
        let crate::analysis::facts::Facts {
            defs: _,
            touched: _,
            job_ended: _,
            expansions: _,
            loads: _,
            occurrences,
            diagnostics: _,
            shapes: _,
            csnames: _,
            colors: _,
            color_uses: _,
            color_stack: _,
            conditionals: _,
            written_files: _,
            absent: _,
            later_lines,
            found: _,
            unread: _,
            raw_read: _,
            types: _,
            slots: _,
            length_fonts: _,
            vars: _,
            letters: _,
            groups: _,
            ended: _,
            spaces: _,
            kept_spaces: _,
            paragraph_enders: _,
            overfull: _,
            lines: _,
            reads: _,
            literals,
            raised,
            items,
            label_counters,
            skips,
            quantities,
            text,
        } = f;
        let ended = ends(text);
        let set = text.len() + text.marks() - ended.iter().sum::<usize>() != m.text - m.ends.iter().sum::<usize>();
        let fill = &self.text_fill;
        let ruled = matches!(fill, Some(crate::analysis::observe::Fill::Rule(..)));
        let own = self.package_capture.as_ref().is_some_and(|rec| rec.kind == LoadKind::Input);
        if *later_lines != before.later_lines
            || !own && (set || ruled || text.page_drawn || quantities.len() != m.quantities)
        {
            return None;
        }
        let out = |span: Span| span_out(span, site);
        let stands = self.main_place();
        let fonts = |rows: Vec<u16>| rows.iter().map(|&r| self.out.font_states[usize::from(r)].clone()).collect();
        Some(FactsAdded {
            absent: f.absent.difference(&before.absent).cloned().collect(),
            found: f.found.difference(&before.found).cloned().collect(),
            raw_read: f.raw_read.difference(&before.raw_read).cloned().collect(),
            written_files: f.written_files.difference(&before.written_files).cloned().collect(),
            types: moved_keys(f.types.delta(&before.types), out),
            slots: moved_keys(f.slots.delta(&before.slots), out),
            length_fonts: f
                .length_fonts
                .delta(&before.length_fonts)
                .into_iter()
                .map(|(k, v)| (out(k), v.map(fonts)))
                .collect(),
            lines: f
                .lines
                .delta(&before.lines)
                .into_iter()
                .map(|((file, line), r)| (Span::new(file, line, 0), r))
                .collect(),
            vars: f.vars[m.vars.min(f.vars.len())..]
                .iter()
                .map(|v| crate::analysis::facts::VarUse { span: out(v.span), ..v.clone() })
                .collect(),
            letters: (f.letters[m.letters.min(f.letters.len())..].iter())
                .map(|&(s, c, l)| (if Some(s) == stands { STANDS } else { out(s) }, c, l))
                .collect(),
            groups: f.groups[m.groups.min(f.groups.len())..].iter().map(|&(a, b)| (out(a), out(b))).collect(),
            spaces: f.spaces.delta(&before.spaces),
            kept_spaces: f.kept_spaces.delta(&before.kept_spaces),
            paragraph_enders: f.paragraph_enders.delta(&before.paragraph_enders),
            overfull: f.overfull.delta(&before.overfull),
            conditionals: self.package_capture.as_ref().map_or(Vec::new(), |rec| rec.log.conditionals.0.clone()),
            ends: std::array::from_fn(|i| ended[i] > m.ends[i]),
            literals: literals.iter_from(m.literals).map(|l| (out(l.at), l.text.clone())).collect(),
            drawn: fill.is_some() && occurrences.iter_from(m.occurrences).any(|o| o.kind == OccKind::Pdf),
            raised: self
                .package_capture
                .as_ref()
                .map_or(&[][..], |rec| &rec.log.repeated)
                .iter()
                .chain(&raised[m.raised..])
                .map(|r| RaisedError { span: out(r.span), ..r.clone() })
                .collect(),
            items: items[m.items..].iter().map(|i| ListItem { span: out(i.span), ..i.clone() }).collect(),
            label_counters: label_counters[m.label_counters..].to_vec(),
            skips: skips[m.skips..].iter().map(|at| at - m.occurrences).collect(),
        })
    }

    fn main_place(&self) -> Option<Span> {
        self.input.iter().rev().find_map(|frame| match frame {
            Frame::File { mouth, .. } => Some(mouth.here()).filter(|at| at.file == self.out.main_file),
            _ => None,
        })
    }

    fn replay_facts_added(&mut self, added: &FactsAdded, from: usize, site: Span) {
        let at = |span: Span| span_in(span, site);
        let stands = self.main_place().unwrap_or(site);
        let exact = self.exact();
        if added.drawn {
            self.text_fill = Some(crate::analysis::observe::Fill::Drawn);
        }
        let fonts: Vec<_> = added
            .length_fonts
            .iter()
            .map(|(k, v)| (at(*k), v.as_ref().map(|v| v.iter().map(|s| self.font_state_row(s.clone())).collect())))
            .collect();
        let f = &mut self.out.facts;
        f.absent.extend(added.absent.iter().cloned());
        f.found.extend(added.found.iter().cloned());
        f.raw_read.extend(added.raw_read.iter().cloned());
        f.written_files.extend(added.written_files.iter().cloned());
        f.types.apply(&moved_keys(added.types.clone(), at));
        f.slots.apply(&moved_keys(added.slots.clone(), at));
        f.length_fonts.apply(&fonts);
        let lines: Vec<_> = added.lines.iter().map(|(at, r)| ((at.file, at.line), *r)).collect();
        f.lines.apply(&lines);
        f.vars.extend(added.vars.iter().map(|v| crate::analysis::facts::VarUse { span: at(v.span), ..v.clone() }));
        f.letters.extend(added.letters.iter().map(|&(s, c, l)| (if s == STANDS { stands } else { at(s) }, c, l)));
        f.groups.extend(added.groups.iter().map(|&(a, b)| (at(a), at(b))));
        f.spaces.apply(&added.spaces);
        f.kept_spaces.apply(&added.kept_spaces);
        f.paragraph_enders.apply(&added.paragraph_enders);
        f.overfull.apply(&added.overfull);
        let chars = f.text.len() as u32;
        let once = |list: &mut Vec<u32>| (list.last() != Some(&chars)).then(|| list.push(chars)).is_some();
        let [overhang, paragraph, open, kept] = added.ends;
        if overhang {
            once(&mut f.text.closed);
        }
        if paragraph && once(&mut f.text.pars) && (open || !exact) {
            once(&mut f.text.open);
        }
        if kept && f.text.pars.last() == Some(&chars) {
            once(&mut f.text.kept);
        }
        f.literals.extend(added.literals.iter().map(|(s, text)| Literal {
            at: at(*s),
            text: text.clone(),
            chars,
            page: false,
        }));
        let item = |i: &ListItem| ListItem { span: at(i.span), certain: i.certain && exact, ..i.clone() };
        f.items.extend(added.items.iter().map(item));
        f.label_counters.extend(added.label_counters.iter().cloned());
        f.skips.extend(added.skips.iter().map(|n| from + n));
        for r in &added.raised {
            self.raise_once(RaisedError { span: at(r.span), certain: r.certain && exact, ..r.clone() });
        }
        for met in &added.conditionals {
            self.on_conditional(met.name, met.at, |fact| fact.merge(met));
        }
    }

    fn rest_state(&self, input: usize, own: bool, read_as: &[crate::engine::source::Reading]) -> Rest {
        let Machine {
            carried: _,
            streams_used: _,
            streams_read: _,
            outer_calls_used: _,
            recent_sites_used: _,
            shell_escape_used: _,
            state_used: _,
            stream_writes: _,
            streams_written: _,
            output_uses: _,
            scratch: _,
            cfg: _,
            settings_scopes: _,
            base_cfg: _,
            checkpoints: _,
            limits: _,
            load_start: _,
            pressure: _,
            hyph_cache: _,
            name_index: _,
            one_of_open: _,
            kp: _,
            degraded_at: _,
            base: _,
            resolver: _,
            asked_installation: _,
            dont_expand: _,
            par: _,
            end_template: _,
            unknown: _,
            call_runs: _,
            memos: _,
            memo_codes: _,
            memo_seen: _,
            memo_carry: _,
            memo_stats: _,
            memo_said: _,
            memo_ops: _,
            memo_uses: _,
            memo_uses_open: _,
            memo_uses_base: _,
            memo_use_parts: _,
            memo_use_recent: _,
            memo_uses_count: _,
            side_effects: _,
            mints: _,
            file_writes: _,
            call_recs: _,
            learn_forks: _,
            guard_seen: _,
            job_ended: _,
            ran_off: _,
            alone: _,
            path_id: _,
            path_ids: _,
            checked_at: _,
            walked: _,
            unknown_digits: _,
            unknown_more: _,
            cut_texts: _,
            typed_syms: _,
            kind_constants: _,
            minted: _,
            clock: _,
            clock_read_at: _,
            clock_uses: _,
            stubs: _,
            stub_said: _,
            out: _,
            color_specs: _,
            env,
            definition_sites: _,
            site_one_ofs: _,
            expansion_sites: _,
            site_writes: _,
            shape_memo: _,
            spare_tokens: _,
            spare_start: _,
            cond_sites: _,
            catcodes: _,
            lua: _,
            end_line: _,
            after_assignment: _,
            verbatim_environments: _,
            wild: _,
            section: _,
            streams: _,
            outputs: _,
            pending: _,
            loaded: _,
            readers: _,
            class_options: _,
            identifying: _,
            last_named_cs: _,
            name_slot: _,
            font_watch: _,
            source_progress: _,
            pages: _,
            doc_mark: _,
            lines_read: _,
            parted_by: _,
            call_shape: _,
            gaps: _,
            last_file: _,
            read: _,
            may_have_ended: _,
            recent_file_spans: _,
            file_call: _,
            project_site: _,
            project_call: _,
            typed_at: _,
            text_site: _,
            text_depth: _,
            lent: _,
            built_name: _,
            file_calls: _,
            name_token: _,
            def_command: _,
            own_files: _,
            build_ids: _,
            test_at: _,
            asked: _,
            named: _,
            looked: _,
            hash_files: _,
            file_ids: _,
            read_marks: _,
            digits_made: _,
            line_seq: _,
            gaps_raised: _,
            tex_errors: _,
            join_commands: _,
            join_hooks: _,
            at_join: _,
            fi_mark: _,
            mode_split: _,
            dropping: _,
            dropping_possible: _,
            dropping_breaks: _,
            dropping_nested: _,
            keep_errors: _,
            approximated: _,
            stack_cut: _,
            blind: _,
            on_joined: _,
            arm: _,
            enclosing_unknown_arm: _,
            read_outside: _,
            cut_taint: _,
            gap_depth: _,
            expanding: _,
            input: _,
            prefixes,
            long_argument,
            runaway,
            scan_abandoned: _,
            scan_fuzzy: _,
            delimiter_met: _,
            arm_assumed: _,
            read_at: _,
            reading: _,
            unknown_chars: _,
            cds,
            conds,
            testing,
            testing_kind: _,
            mode: _,
            list: _,
            material: _,
            page_touched: _,
            page_grew: _,
            natural: _,
            main_tail: _,
            main_depth: _,
            pinned,
            within,
            env_stack: _,
            packages,
            file_depth,
            choices,
            scans,
            unit: _,
            lone: _,
            script: _,
            runs: _,
            replayable: _,
            fate: _,
            undo: _,
            undo_mark: _,
            undo_kept: _,
            waiting: _,
            loop_cut: _,
            loop_watch: _,
            fast_loop: _,
            fast: _,
            apart: _,
            parted: _,
            abs: _,
            abs_exact: _,
            abs_odd: _,
            graph_full_noted: _,
            abs_parts: _,
            abs_from: _,
            abs_lin: _,
            amb: _,
            amb_base: _,
            compared: _,
            abs_whole: _,
            abs_spell: _,
            spell_owner: _,
            read_whole: _,
            ranged: _,
            narrowing: _,
            relating: _,
            halted,
            budget,
            format_progress: _,
            building_kernel: _,
            opened_names: _,
            unrecorded: _,
            region: _,
            guard: _,
            scan_starts: _,
            scan_cut: _,
            scan_stop: _,
            cached_lines: _,
            progress_next: _,
            lines_seen: _,
            stream_lines: _,
            align_state: _,
            cell_base: _,
            uncounted: _,
            noted: _,
            reread: _,
            held_tokens,
            noexpanded,
            def_body_depth,
            edef_depth,
            scanning,
            scan_undecided,
            pdf_string,
            written_lines,
            name_reads: _,
            line_sandbox: _,
            line_defined,
            stream_files,
            call_parts: _,
            nullfont_ends: _,
            body: _,
            spare_args: _,
            key_names,
            held,
            command_level: _,
            package_capture: _,
            suspended: _,
            rehearsals: _,
            rehearsal: _,
            asked_load: _,
            copy_target: _,
            copies: _,
            holes: _,
            moving: _,
            popping_in_read: _,
            reading_command: _,
            head_call: _,
            trace_full: _,
            traced: _,
            started: _,
            step_depth: _,
            read_depth: _,
            quantity_depth: _,
            stack_base: _,
            scanner: _,
            pseudo_file: _,
            output_sym: _,
            call_in_library: _,
            ending_output: _,
            probe: _,
            probe_cap: _,
            command_text: _,
            cacheable_load: _,
            watched: _,
            served_inside: _,
            building: _,
            par_kept: _,
            open_spaces: _,
            taken_space: _,
            inserted: _,
            par_inserted: _,
            diag_seen: _,
            diag_raised: _,
            diag_raised_base: _,
            raise_marks: _,
            row_logged_at: _,
            last_raised: _,
            diag_live: _,
            quantity: _,
            text_broken: _,
            box_chars: _,
            box_saves: _,
            box_inexact: _,
            fetched: _,
            carried_chars: _,
            aside: _,
            script_pending: _,
            math_operand: _,
            script_groups: _,
            redefines_hint: _,
            text_apart: _,
            text_breaks: _,
            text_fill: _,
            text_pose: _,
            skip_log: _,
            missing_prompt: _,
            kernel_lacks: _,
            letters_depth: _,
            currenvir: _,
        } = self;
        Rest {
            input,
            depth: env.depth(),
            conds: conds.len(),
            cds: cds.len(),
            testing: testing.len(),
            prefixes: (prefixes.global, prefixes.long, prefixes.outer, prefixes.protected),
            long_argument: *long_argument,
            runaway: *runaway,
            within: within.len(),
            held: held.len(),
            edef_depth: *edef_depth,
            scanning: *scanning,
            scan_undecided: *scan_undecided,
            pdf_string: *pdf_string,
            def_body_depth: *def_body_depth,
            noexpanded: noexpanded.is_some(),
            choices: choices.len(),
            scans: scans.len(),
            packages: packages.len(),
            file_depth: *file_depth,
            aux: (
                line_defined.is_some(),
                stream_files.len() + if own { 0 } else { written_lines.len() + key_names.len() },
            ),
            pinned: pinned.len(),
            budget: *budget,
            forking: env.forking(),
            halted: *halted,
            command_level: false,
            held_tokens: *held_tokens,
            reader: self.out.graph.reader.is_some(),
            after: env.after_len(),
            local: (env.depth() != 0).then(|| (self.catcodes.changes(&CatcodeTable::latex()), self.end_line.0)),
            own,
            read_as: read_as.to_vec(),
        }
    }

    fn live_below(&self, n: usize) -> usize {
        self.input.iter().take(n).filter(|f| super::explore::place(f).is_some()).count()
    }

    fn file_on_top(&self, below: usize) -> bool {
        matches!(self.input.last(), Some(Frame::File { .. })) && self.live_below(self.input.len() - 1) == below
    }

    pub(super) fn recording_package(&self) -> Option<(&str, usize)> {
        let rec = self.package_capture.as_deref()?;
        let file = rec.file;
        let at = self.input.iter().rposition(|f| matches!(f, Frame::File { mouth, .. } if mouth.file == file));
        Some((&rec.label, at.unwrap_or(self.input.len())))
    }

    fn stores_packages(&self) -> bool {
        self.cfg.cache.index.auto || self.cfg.cache.index.building
    }

    pub(super) fn open_package(
        &mut self,
        mut mouth: Mouth,
        lines: u64,
        name: &str,
        kind: LoadKind,
        span: Span,
    ) -> Mouth {
        let id = mouth.file;
        if !self.cacheable_at_push(kind, name, id) {
            return mouth;
        }
        // Only an outermost load waits for another process building its cache, so that no two processes wait on each other.
        let outermost = self.package_capture.is_none() && self.suspended.is_empty() && self.building.is_none();
        self.drop_call_recs();
        let parent = self.package_capture.as_ref().map(|rec| rec.file);
        let around = parent.or_else(|| self.suspended.last().map(|load| load.file));
        if around.is_some() && self.cacheable_load == around {
            self.unnoted(Self::end_cacheable_load);
        }
        self.cacheable_load = Some(id);
        self.guard.held = (std::mem::take(&mut self.guard.lines), std::mem::take(&mut self.guard.forks));
        let Some(dir) = self.cache_dir() else { return mouth };
        let path = self.out.files[id as usize].path.clone();
        if kind == LoadKind::Class {
            self.out.class_caches.insert(name.to_string());
        }
        crate::caches::format::load_hashes(&dir);
        let roots = self.cache_roots();
        let mut key = Digest::new();
        key.put(&(crate::caches::format::cache_key(), name, kind, roots.canonical(&path)));
        let frame = self.live_below(self.input.len());
        let load = Suspended {
            started: std::time::Instant::now(),
            file: id,
            frame,
            name: name.to_string(),
            kind,
            cache: {
                let cache = cache_file(&dir, &held(name, kind), key.0);
                // A run that stores nothing takes no lock, or others would wait for a cache that never comes.
                if outermost
                    && self.stores_packages()
                    && !self.cfg.cache.index.background
                    && !cache.exists()
                    && let Some(lock) = crate::caches::format::build_lock(
                        &cache,
                        std::time::Duration::from_secs(self.cfg.limits.lock_seconds),
                    )
                {
                    self.building = Some((id, std::rc::Rc::new(lock)));
                }
                cache
            },
            site: span,
            root: self.root_state(span, &path, kind == LoadKind::Input, &mouth.readings),
            rest: self.rest_state(frame + 1, kind == LoadKind::Input, &mouth.readings),
            parent: None,
            parent_id: None,
        };
        let end = self.replay_from(load, None, lines);
        if let Some(parent) = parent
            && self.package_capture.as_ref().is_some_and(|rec| rec.file == parent)
        {
            self.served_inside = Some((id, parent));
        }
        if let Some((mark, _)) = end {
            mouth.seek(mark);
        }
        mouth
    }

    pub(super) fn end_nested_load(&mut self, file: FileId) {
        match self.served_inside.take() {
            Some((nested, parent))
                if nested == file && self.package_capture.as_ref().is_some_and(|r| r.file == parent) =>
            {
                self.unnoted(Self::end_cacheable_load);
            }
            other => {
                self.served_inside = other.filter(|(nested, _)| *nested != file);
                self.end_cacheable_load();
            }
        }
    }

    pub(crate) fn untracked<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let noting = self.env.stop_noting();
        let r = f(self);
        self.env.resume_noting(noting);
        r
    }

    /// Bookkeeping inside a recording must not count as a read of the recorded load.
    fn unnoted<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let paused = self.env.pause_reads(true);
        let r = f(self);
        self.env.pause_reads(paused);
        r
    }

    fn suspend_recording(&mut self) {
        let Some(rec) = self.package_capture.as_ref() else { return };
        let load = Suspended::of(rec);
        let file = load.file;
        let stored = self.finish_recording(true);
        if self.cacheable_load == Some(file) {
            self.end_cacheable_load();
        }
        if let Some((parent, parent_id)) = stored {
            self.suspended.push(Suspended { parent, parent_id, ..load });
        }
    }

    pub(super) fn rehearsable(&self) -> bool {
        self.package_capture.is_some()
            && self.rehearsal.is_none()
            && crate::plugins::lua::in_step(self)
            && !self.input.iter().any(|f| matches!(f, Frame::Boundary))
    }

    pub(super) fn copied(&self) -> Box<Self> {
        let mut copy = Box::new(self.clone());
        copy.env.watch_apart();
        crate::plugins::lua::run::part(&mut copy);
        copy
    }

    pub(super) fn keep_rehearsal(&mut self, copy: Box<Self>, asked: super::Asked, main: bool) {
        let Some(parent) = copy.package_capture.as_ref().map(|rec| rec.file) else { return };
        let cut = self.package_capture.as_ref().is_none_or(|rec| rec.file != parent)
            && self.suspended.last().is_some_and(|s| s.file == parent);
        if cut {
            self.rehearsals.0.retain(|r| r.parent != parent);
            let open = main.then_some(copy.file_depth);
            self.rehearsals.0.push(Rehearsal { parent, open, ended: None, run: copy, asked });
        }
    }

    pub(super) fn may_take_over(&self) -> bool {
        self.rehearsals.0.last().is_some_and(|r| r.ended.is_some())
    }

    pub(super) fn rehearsals_at_end(&mut self) {
        let (depth, steps) = (self.file_depth, self.out.steps);
        let over = |r: &&mut Rehearsal| r.ended.is_none() && r.open.is_some_and(|open| depth <= open);
        self.rehearsals.0.iter_mut().filter(over).for_each(|r| r.ended = Some(steps));
    }

    /// The load is stored now, so the copy made before it is served the load and has the parent's
    /// recording still open. It goes on in place of this run, which read the load live, and
    /// nothing after the load is read twice.
    pub(super) fn take_over(&mut self) -> bool {
        if !self.may_take_over() {
            return false;
        }
        let Some(Rehearsal { parent, open: Some(open), ended, mut run, asked }) = self.rehearsals.0.pop() else {
            return false;
        };
        // Resumed already, or cut otherwise.
        if self.suspended.last().is_none_or(|s| s.file != parent) || self.package_capture.is_some() {
            return false;
        }
        let name = asked.0.clone();
        run.rehearsal = Some(Following { parent, stored: false, until: Some(open) });
        (run.asked_load, run.step_depth, run.replayable) = (Some(Box::new(asked)), 0, false);
        crate::plugins::lua::run::follow(&mut run, self);
        run.drive(super::Unit::Command, |_| false);
        run.rehearsal = None;
        crate::plugins::lua::run::hand_over(&mut run, self);
        if self.cfg.verbose >= 3 {
            crate::util::progress::note!(
                "satex: {name}: {} goes on from its cache: {} at {:?} steps, {ended:?} read live",
                self.out.file_name(parent),
                run.file_depth == open && !run.halted && !run.out.exhausted,
                run.out.steps
            );
        }
        if run.file_depth != open || run.halted || run.out.exhausted {
            return false;
        }
        std::mem::swap(self, &mut run);
        let mut old = run;
        self.env.note_uses_like(&old.env, self.out.interner.len(), self.out.steps);
        self.checkpoints = std::mem::take(&mut old.checkpoints);
        self.rehearsals = std::mem::take(&mut old.rehearsals);
        (self.script, self.choices) = (std::mem::take(&mut old.script), std::mem::take(&mut old.choices));
        (self.runs, self.replayable, self.unit, self.lone) = (old.runs, old.replayable, old.unit, old.lone);
        (self.step_depth, self.stack_base, self.waiting) = (old.step_depth, old.stack_base, old.waiting);
        (self.cached_lines, self.progress_next) = (old.cached_lines, old.progress_next);
        let was = std::mem::replace(&mut self.out.timings, std::mem::take(&mut old.out.timings));
        self.out.timings.leave_to(&was);
        self.out.hot = old.out.hot.take();
        self.out.package_caches = std::mem::take(&mut old.out.package_caches);
        self.out.cached_files = std::mem::take(&mut old.out.cached_files);
        (self.out.served_steps, self.out.caching) = (old.out.served_steps, old.out.caching);
        true
    }

    pub(super) fn rehearse(&mut self, parent: FileId, node: Option<u32>, node_id: Option<u64>) {
        let Some(at) = self.rehearsals.0.iter().rposition(|r| r.parent == parent) else { return };
        let Rehearsal { mut run, asked: (name, kind, span, options, required), .. } = self.rehearsals.0.remove(at);
        let Some(rec) = run.package_capture.as_mut() else { return };
        if !rec.chain.is_empty() {
            rec.chain.clear();
            (rec.parent, rec.parent_id, rec.resume) = (node, node_id, None);
        }
        run.rehearsal = Some(Following { parent, stored: false, until: None });
        run.load_file(&name, kind, span, options, required);
        (run.step_depth, run.replayable) = (0, false);
        let written = |m: &Machine| m.package_capture.as_ref().is_some_and(|r| r.file == parent && !r.chain.is_empty());
        run.drive(super::Unit::Command, |m| m.rehearsal.is_some_and(|r| r.stored) || written(m) || m.halted);
    }

    /// Every run does this, recording or not.
    pub(super) fn unpeek_line(&mut self) {
        let Some(file) = self.package_capture.as_ref().map(|rec| rec.file).or(self.suspended.last().map(|l| l.file))
        else {
            return;
        };
        let Some(live) = self.input.iter().rposition(|f| super::explore::place(f).is_some()) else { return };
        let at = |i: usize| self.input.get(i);
        let keep = match (at(live), live.checked_sub(1).and_then(at)) {
            (Some(Frame::File { mouth, .. }), _) if mouth.file == file => live + 1,
            (Some(Frame::Returned(_)), Some(Frame::File { mouth, .. })) if mouth.file == file => live + 1,
            _ => return,
        };
        while self.input.len() > keep {
            if !self.call_recs.is_empty() {
                self.end_call_recs();
                if matches!(self.input.last(), Some(Frame::File { .. } | Frame::Pseudo { .. })) {
                    self.leak_call_recs();
                }
            }
            self.end_input_frame();
        }
        let below = self.input.len().wrapping_sub(2);
        let (Some(Frame::File { mouth, .. }), Some(Frame::Returned(back))) =
            (self.input.get(below), self.input.get(below + 1))
        else {
            return;
        };
        let toks: Vec<Token> = back.iter().rev().copied().collect();
        if !toks.iter().all(|t| self.recent_file_spans.contains(&t.span)) {
            return;
        }
        let Some(start) = mouth.unpeeked(&toks, &self.catcodes, &mut self.out.interner, self.end_line) else { return };
        self.source_progress = self.source_progress.saturating_sub(toks.len() as u64);
        self.recent_file_spans.retain(|s| toks.iter().all(|t| t.span != *s));
        self.pop_frame();
        if let Some(Frame::File { mouth, .. }) = self.input.last_mut() {
            Rc::make_mut(mouth).rewind(start);
        }
    }

    fn at_rest(&self, frame: usize, rest: &Rest) -> bool {
        let Some(Frame::File { mouth, .. }) = self.input.last() else { return false };
        let now = self.rest_state(frame, rest.own, &mouth.readings);
        now == *rest || (rest.reader && Rest { reader: true, ..now } == *rest)
    }

    fn holds_list(&self, rec: &Recorder) -> bool {
        self.list_looks()[0] != rec.seg_looks[0]
            && [rec.before.builder, self.lists_state()].iter().any(|state| self.page_apart(*state).is_none())
    }

    fn page_apart(&self, (modes, mut list, tail): super::ListsState) -> Option<(super::ListsState, Option<Value>)> {
        use crate::engine::linebreak::{Kp, list_value};
        let items = (list.as_mut()).and_then(|(_, n)| n.as_mut()?.para.items.as_mut()).filter(|items| **items > 0);
        let Some(items) = items else { return Some(((modes, list, tail), None)) };
        let held = self.kp_held(*items).filter(|_| modes.0 == crate::engine::mode::Modes::VERTICAL)?;
        if held.iter().any(|k| matches!(k, Kp::Moved(Some(_)))) {
            return None;
        }
        *items = 0;
        Some(((modes, list, tail), Some(list_value(Some(self.vlist(held))))))
    }

    pub(super) fn maybe_resume(&mut self) {
        let Some(load) = self.suspended.last() else { return };
        let Some(Frame::File { mouth, .. }) = self.input.last() else { return };
        let Some(mark) = mouth.quiet_line_mark(&self.catcodes).filter(|m| !m.ended && mouth.file == load.file) else {
            return;
        };
        if !self.file_on_top(load.frame) || !self.at_rest(load.frame + 1, &load.rest) {
            return;
        }
        let Some(load) = self.suspended.pop() else { return };
        self.rehearse(load.file, load.parent, load.parent_id);
        if !self.cacheable_at_push(load.kind, &load.name, load.file) {
            self.suspended.push(load);
            return;
        }
        if self.cacheable_load != Some(load.file) {
            self.cacheable_load = Some(load.file);
            self.guard.held = (std::mem::take(&mut self.guard.lines), std::mem::take(&mut self.guard.forks));
        }
        if let Some((end, _)) = self.replay_from(load, Some(mark.line), 0)
            && let Some(Frame::File { mouth, .. }) = self.input.last_mut()
        {
            Rc::make_mut(mouth).seek(end);
        }
    }

    fn replay_from(&mut self, load: Suspended, resume: Option<u32>, lines: u64) -> Option<(LineMark, bool)> {
        // Nothing the cache reads to choose segments may count as a read of the load.
        self.watch_flush();
        let quiet = self.env.watch_quiet(true);
        let (cache, clock) = (load.cache.clone(), std::time::Instant::now());
        self.settle_clock();
        let end = self.replay_chain(load, resume, lines);
        self.clock_told();
        self.out.timings.served(&cache, clock.elapsed());
        self.env.watch_quiet(quiet);
        end
    }

    fn stale_noted(&self, name: &str, cache: &str) -> bool {
        self.out.package_caches.iter().any(|(n, c, s)| n == name && c == cache && s.starts_with(STALE))
    }

    fn replay_chain(&mut self, load: Suspended, resume: Option<u32>, lines: u64) -> Option<(LineMark, bool)> {
        let Suspended {
            file: id,
            frame,
            name,
            kind,
            cache,
            site: span,
            root,
            rest,
            parent,
            parent_id: start_id,
            started: began,
        } = load;
        let name = name.as_str();
        let started = std::time::Instant::now();
        let mut before = self.unnoted(|m| m.before_state());
        if parent.is_none() && resume.is_none() {
            self.scratch.load_places.remove(&id);
        }
        let base = self.base.clone();
        let mut at: Option<u32> = parent;
        let mut parent_id: Option<u64> = start_id;
        let mut end: Option<(LineMark, bool)> = None;
        let mut served = 0;
        let mut reason: Option<String> = None;
        let mut gap: Option<u32> = None;
        let mut written: Vec<(Sym, u8)> = Vec::new();
        let mut origins: Vec<((RegKind, u16), u8)> = Vec::new();
        let mut carried: Vec<Sym> = Vec::new();
        let mut ambs: HashMap<Sym, Amb> = HashMap::default();
        let replaying = !self.cfg.cache.rebuild && !self.cfg.cache.index.refresh && !LIVE.get();
        if LIVE.get() && parent.is_none() && resume.is_none() {
            let _ = std::fs::remove_file(&cache);
        }
        let bytes = replaying.then(|| std::fs::read(&cache).ok()).flatten();
        match bytes.as_deref().map(|bytes| decode(&cache, bytes)) {
            None | Some(Err(None)) => {}
            Some(Err(Some(why))) => reason = Some(why),
            Some(Ok(file)) => match tree_for(&file, &root, parent, start_id) {
                None if file.trees.is_empty() || resume.is_some() => {}
                None => {
                    let differs = file.trees[0]
                        .root
                        .iter()
                        .zip(&root)
                        .find(|(a, b)| a != b && a.1 != ANY)
                        .map_or("its root", |(a, _)| a.0.as_str());
                    let path = &self.out.files[id as usize].path;
                    reason = Some(match differs {
                        "the package file" => format!("content changed: {path}"),
                        _ => format!("root differs: {differs}"),
                    });
                }
                Some(t) => {
                    SERVED.set(true);
                    let tree = &file.trees[t];
                    let mut children: HashMap<Option<u32>, Vec<u32>> = HashMap::default();
                    let mut resuming: HashMap<u32, Vec<u32>> = HashMap::default();
                    for (i, node) in tree.nodes.iter().enumerate() {
                        children.entry(node.parent).or_default().push(i as u32);
                        if let Some(line) = node.resume {
                            resuming.entry(line).or_default().push(i as u32);
                        }
                    }
                    let mut want = resume;
                    // Two runs storing at once leave such copies.
                    let mut alike: Vec<Option<u32>> = vec![at];
                    let adopting = self.package_capture.is_some();
                    for (part, used) in OPENABLE.iter().zip(self.open_counters()) {
                        if tree.root.iter().any(|(p, v)| p == part && *v != ANY) {
                            used.set(used.get() + 1);
                        }
                    }
                    'chain: loop {
                        // A child that fails before it changed anything gives way to its siblings.
                        let below = alike.iter().filter_map(|k| children.get(k)).flatten();
                        let own = below.filter(|&&k| tree.nodes[k as usize].resume == want);
                        let line = want.or(at.map(|k| tree.nodes[k as usize].end.line));
                        let resumes = line.and_then(|l| resuming.get(&l)).into_iter().flatten().rev();
                        let resumes = resumes.filter(|&&k| {
                            let node = &tree.nodes[k as usize];
                            !(want.is_some() && node.parent == at)
                                && line.is_some_and(|l| node.end.line > l || node.last)
                        });
                        let candidates: Vec<u32> = own.rev().chain(resumes).copied().collect();
                        if candidates.is_empty() {
                            break;
                        }
                        let mut chosen = None;
                        // A node that resumed a recording is keyed by the state where it resumed.
                        let mut resumed: Option<Before> = None;
                        let restarts = |node: &Node| node.resume.is_some() && at != parent;
                        for (i, &k) in candidates.iter().enumerate() {
                            let node = &tree.nodes[k as usize];
                            let restart = restarts(node);
                            if restart && resumed.is_none() {
                                resumed = Some(self.unnoted(|m| m.before_state()));
                            }
                            let from = if restart { resumed.as_ref().unwrap_or(&before) } else { &before };
                            let fits = self.try_segment(node, &base, id);
                            let (moved, places) = match fits {
                                Ok(fits) => fits,
                                Err(why) => {
                                    reason.get_or_insert(why);
                                    continue;
                                }
                            };
                            // What the served path wrote and allocated holds only for a chain hanging below it.
                            let (mut fresh_origins, mut fresh_carried, mut fresh_ambs) = Default::default();
                            let (o, c, a) = if restart {
                                (&mut fresh_origins, &mut fresh_carried, &mut fresh_ambs)
                            } else {
                                (&mut origins, &mut carried, &mut ambs)
                            };
                            if adopting {
                                self.adopt_keys(node, &base, &moved, from, o);
                            }
                            if self.out.steps + node.steps >= self.cfg.limits.steps {
                                reason = Some("the run could not afford it within its budgets".into());
                                break 'chain;
                            }
                            let same = |j: &u32| {
                                let other = &tree.nodes[*j as usize];
                                children.contains_key(&Some(*j))
                                    && (other.end, restarts(other)) == (node.end, restart)
                                    && self.try_segment(other, &base, id).is_ok()
                            };
                            let beside: Vec<u32> = candidates[i + 1..].iter().copied().filter(same).collect();
                            let files = self.out.files.len();
                            let applied = self.unnoted(|m| m.apply_segment(node, span, &moved, from, o, c, a));
                            match applied {
                                Ok(marks) => {
                                    if restart && let Some(fresh) = resumed.take() {
                                        before = fresh;
                                        (origins, carried, ambs) = (fresh_origins, fresh_carried, fresh_ambs);
                                        written.clear();
                                    }
                                    written.extend(marks);
                                    hold(self.scratch.load_places.entry(id).or_default(), places);
                                    alike = std::iter::once(k).chain(beside).map(Some).collect();
                                    chosen = Some(k);
                                    break;
                                }
                                Err((why, false)) => {
                                    self.forget_files(files);
                                    reason.get_or_insert(why.into());
                                }
                                Err((why, true)) => {
                                    reason = Some(why.into());
                                    break 'chain;
                                }
                            }
                        }
                        let Some(k) = chosen else { break };
                        want = None;
                        reason = None;
                        let node = &tree.nodes[k as usize];
                        served += node.steps;
                        at = Some(k);
                        parent_id = Some(node_id(node));
                        end = Some((node.end, node.last));
                        if node.last {
                            break;
                        }
                    }
                    let line = want.or(at.map(|k| tree.nodes[k as usize].end.line)).or(Some(0));
                    gap = line.and_then(|l| {
                        let later = alike.iter().filter_map(|k| children.get(k)).flatten();
                        later.filter_map(|&k| tree.nodes[k as usize].resume.filter(|&r| r > l)).min()
                    });
                }
            },
        }
        let from = u64::from(resume.unwrap_or(0));
        if served > 0 {
            self.out.served_steps += served;
            self.out.timings.credit_tokens(id, served);
            self.out.cached_files.insert(id);
            self.cached_lines += match end {
                Some((mark, false)) => u64::from(mark.line),
                Some((mark, true)) => lines.max(u64::from(mark.line)),
                None => from,
            }
            .saturating_sub(from);
        }
        let cache_text = cache.display().to_string();
        if end.is_some_and(|(_, last)| last) {
            if self.cfg.verbose >= 1 {
                crate::util::progress::note!("satex: {name} from its cache in {:?}", started.elapsed());
            }
            if let Some(rec) = self.package_capture.as_mut() {
                rec.log.children.push((name.to_string(), cache_text.clone()));
            }
            let stale = resume.is_some() && self.stale_noted(name, &cache_text);
            if !stale {
                self.out.package_caches.push((name.to_string(), cache_text, "cached".into()));
            }
            crate::util::progress::package(&cache, name, None);
            return end;
        }
        self.suspend_recording();
        // Neither case means the load is stale.
        if gap.is_some() && reason.is_none() {
            if self.cfg.verbose >= 2 {
                let line = end.map_or(from as u32, |(mark, _)| mark.line).max(1);
                crate::util::progress::note!("satex: {name}: no part of its cache is over line {line}, which is read");
            }
            let (file, name, site) = (id, name.to_string(), span);
            self.suspended.push(Suspended {
                file,
                frame,
                name,
                kind,
                cache,
                site,
                root,
                rest,
                parent: at,
                parent_id,
                started: began,
            });
            return end;
        }
        if let Some(why) = reason.as_ref().filter(|_| gap.is_none()) {
            if self.cfg.verbose >= 1 {
                let line = end.map_or(from as u32, |(mark, _)| mark.line).max(1);
                crate::util::progress::note!(
                    "satex: {name}: {served} tokens from its cache; {why}, so it is read on from line {line}"
                );
            }
            if !self.stale_noted(name, &cache_text) {
                self.out.package_caches.push((name.to_string(), cache_text.clone(), format!("{STALE}{why}")));
            }
        }
        if !self.stores_packages() {
            return end;
        }
        let lookups = self.resolver.asked();
        let marks = Marks { steps: self.out.steps, ..Marks::default() };
        let mut recorder = Recorder {
            file: id,
            expansions_start: self.out.facts.expansions.len(),
            log: Log::default(),
            frame,
            name: name.to_string(),
            cache,
            site: span,
            root,
            parent: at,
            parent_id,
            before,
            rest,
            marks,
            last_line: end.map_or(from as u32, |(mark, _)| mark.line),
            label: format!("{} {name}", if kind == LoadKind::Class { "class" } else { "package" }),
            started: began,
            chain: Vec::new(),
            read_from: self.out.steps,
            lists: None,
            lookups,
            seg_gaps: self.gaps.clone(),
            seg_vertices: NodeId(0),
            seg_outputs: self.outputs.clone(),
            seg_looks: self.list_looks(),
            conds: Rc::clone(&self.conds),
            seg_call: None,
            seg_call_finished: false,
            seg_start: HashMap::default(),
            seg_prior: HashMap::default(),
            seg_assigned: written.iter().map(|(sym, _)| *sym).collect(),
            seg_copies: HashMap::default(),
            served,
            kind,
            resume: resume.filter(|_| at == parent),
            until: gap,
            open_from: self.open_counts(),
            progress: if resume.is_some() { u64::MAX } else { self.site_progress() },
            stream_writes_from: self.stream_writes,
        };
        recorder.log.origins = origins;
        self.package_capture = Some(Box::new(recorder));
        self.env.track_reads(true);
        for (sym, bits) in written {
            self.env.mark_written(sym, bits);
        }
        for sym in carried {
            self.env.note_carrying(sym);
        }
        for (sym, amb) in ambs {
            self.env.restore_amb(sym, amb);
        }
        self.out.interner.record_touches(true);
        self.out.graph.record_touches(true);
        self.out.graph.record_log(true);
        self.out.calls.record(true);
        self.out.observed.record(true);
        self.start_segment();
        end
    }

    fn try_segment(&mut self, node: &Node, base: &Path, load: FileId) -> Result<(Relocated, Vec<Ranked>), String> {
        let (moved, places, (read, guards)) =
            self.unnoted(|m| crate::project::overlay::tried(|| m.segment_fits(node, base, load)))?;
        self.tell_clock(read.into_iter(), &guards);
        Ok((moved, places))
    }

    fn segment_fits(&self, node: &Node, base: &Path, load: FileId) -> Result<(Relocated, Vec<Ranked>, Told), String> {
        let roots = self.cache_roots();
        for (path, hash) in &node.stamps {
            let path = roots.decode(path);
            let same = match stamp_asked(&path) {
                Some(now) => now == *hash,
                None => crate::caches::format::content_hash(Path::new(&path)) == Some(*hash),
            };
            if !same {
                return Err(format!("content changed: {path}"));
            }
            if !path.ends_with([ONLY_SIZE, ONLY_DATE]) {
                crate::project::overlay::noted(Path::new(&path));
            }
        }
        if node.pseudo != self.pseudo_levels() {
            return Err("the \\scantokens levels open differ".into());
        }
        for (looked, kind, found) in &node.lookups {
            let found = found.as_ref().map(|f| PathBuf::from(roots.decode(&f.display().to_string())));
            if self.resolver.search_uncached(looked, *kind, base) != found {
                return Err(format!("lookup changed: {looked}"));
            }
        }
        if let Some((name, _)) = node.written.iter().find(|(n, was)| self.written_digest(&self.outputs, n) != *was) {
            return Err(format!("the run wrote otherwise: {name}"));
        }
        let reads = self.decode_reads(node).map_err(|e| format!("cannot decode it: {e}"))?;
        let here = |sym: Sym| node.names.get(sym.0 as usize).and_then(|n| self.out.interner.lookup(n));
        for (code, sym) in &reads.gaps {
            let sym = here(*sym);
            if !self.gaps.iter().any(|(c, s)| c == code && Some(*s) == sym) {
                return Err("a gap it relied on being reported is not".into());
            }
        }
        let (mut mode, mut seen) = (hash_mode(self, true), Vec::new());
        for (sym, kinds, digest) in &reads.bindings {
            let sym = here(*sym);
            let binding = sym.and_then(|sym| self.env.get(sym));
            let alias = sym.and_then(|sym| self.env.aliases.get(&sym)).map(|a| self.out.interner.name(*a));
            let now;
            (now, mode) = codec::with(mode, || binding_digest(binding, alias, *kinds));
            if now != *digest {
                let name = sym.map_or_else(|| "a name".to_string(), |sym| self.out.interner.cs(sym));
                let read: Vec<&str> =
                    KINDS.iter().enumerate().filter(|(bit, _)| kinds >> bit & 1 != 0).map(|(_, k)| *k).collect();
                return Err(format!("digest changed: {name} (its {} was read)", read.join(", ")));
            }
            sym.into_iter().for_each(|sym| ranked(&mode, sym, &mut seen));
        }
        let mut moved: HashMap<Span, Span> = reads.places.iter().copied().zip(seen.iter().map(|p| p.2)).collect();
        let known = self.scratch.load_places.get(&load).map_or(&[][..], |known| known);
        for &((sym, rank, nth), was) in &reads.earlier {
            let held = known.iter().find(|((s, r, n), _)| Some(*s) == here(sym) && (*r, *n) == (rank, nth));
            let Some((_, is)) = held else {
                return Err("it names a place read before it, which is not known here".into());
            };
            moved.insert(was, *is);
        }
        moved.retain(|was, is| was != is);
        // Tests on values the segment did not key on must come out the same here.
        let leaf = |sym: Sym| here(sym).and_then(|sym| self.env.slot(sym)).and_then(|b| b.value.as_int());
        for (a, relation, b, out) in &reads.guards {
            let holds = a.eval(&leaf).zip(b.eval(&leaf)).map(|(a, b)| match relation {
                '<' => a < b,
                '>' => a > b,
                _ => a == b,
            });
            if holds != Some(*out) {
                return Err("a test on a value it passes on comes out differently".into());
            }
        }
        let renamed = |e: &Expr| e.renamed(&here);
        let guards = reads.guards.iter().filter_map(|(a, r, b, out)| Some((renamed(a)?, *r, renamed(b)?, *out)));
        let read = reads.bindings.iter().filter_map(|(sym, bits, _)| Some((here(*sym)?, *bits))).collect();
        let told: Told = (read, guards.collect());
        if reads.flows.iter().any(|e| e.eval(&leaf).is_none()) {
            return Err("a value it passes on is unknown here".into());
        }
        for (sym, len, room) in &reads.copies {
            let Some(sym) = here(*sym) else { return Err("a text it copied is gone".into()) };
            let Some(text) = self.env.slot(sym).and_then(|b| crate::engine::env::copied_text(&b.meaning)) else {
                return Err("a text it copied is gone".into());
            };
            if text.len() as i64 - i64::from(*len) > *room {
                return Err(format!("{} is too long to copy", self.out.interner.cs(sym)));
            }
        }
        Ok((Relocated::new(moved), seen, told))
    }

    fn adopt_keys(
        &mut self,
        node: &Node,
        base: &Path,
        moved: &Relocated,
        from: &Before,
        origins: &[((RegKind, u16), u8)],
    ) {
        let roots = self.cache_roots();
        for (path, _) in &node.stamps {
            self.note_opened(&roots.decode(path));
        }
        for (looked, kind, _) in &node.lookups {
            let _ = self.resolver.resolve(looked, *kind, base);
        }
        node.written.iter().for_each(|(name, _)| drop(self.written_entry(name)));
        let Ok(reads) = self.decode_reads(node) else {
            return self.spoil_recording("a nested segment cannot be decoded");
        };
        // A read of an unknown name keys on it being undefined, so a name the segment reads first is made here.
        let Ok((.., syms)) = self.segment_syms(node, moved, from, origins) else { return };
        let here = |_: &Self, sym: Sym| syms.get(sym.0 as usize).copied();
        const PARTS: [ReadKind; 8] = [
            ReadKind::Meaning,
            ReadKind::Value,
            ReadKind::Kept,
            ReadKind::Defined,
            ReadKind::Skip,
            ReadKind::Defs,
            ReadKind::Copy,
            ReadKind::Shape,
        ];
        for (sym, kinds, _) in &reads.bindings {
            let Some(sym) = here(self, *sym) else { continue };
            for (bit, kind) in PARTS.iter().enumerate() {
                if kinds >> bit & 1 != 0 {
                    self.env.note_read(sym, *kind);
                }
            }
        }
        for (code, sym) in &reads.gaps {
            if let (Some(sym), Some(rec)) = (here(self, *sym), self.package_capture.as_mut()) {
                rec.log.gaps_seen.push((*code, sym));
            }
        }
        let mut exact = Vec::new();
        let mut open = |m: &Self, exprs: &[&Rc<Expr>]| -> Option<Vec<Rc<Expr>>> {
            let mut leaves = Vec::new();
            exprs.iter().for_each(|e| e.leaves(&mut leaves));
            let here: Vec<Sym> = leaves.iter().filter_map(|sym| here(m, *sym)).collect();
            if here.len() == leaves.len() && here.iter().all(|sym| !m.env.written_part(*sym, ReadKind::Value)) {
                let rename = |sym: Sym| syms.get(sym.0 as usize).copied();
                return exprs.iter().map(|e| e.renamed(&rename)).collect();
            }
            exact.extend(here);
            None
        };
        for (a, relation, b, out) in &reads.guards {
            if let Some(ab) = open(self, &[a, b]) {
                self.env.guard((ab[0].clone(), *relation, ab[1].clone(), *out));
            }
        }
        for e in &reads.flows {
            if let Some(e) = open(self, &[e]) {
                self.env.keep(e[0].clone());
            }
        }
        exact.into_iter().for_each(|sym| self.env.note_read(sym, ReadKind::Value));
        for (sym, len, room) in &reads.copies {
            let Some(sym) = here(self, *sym) else { continue };
            let kept = !self.env.written_part(sym, ReadKind::Meaning)
                || self.env.splice(sym).is_some() && self.env.carries(sym) && !self.on_paths();
            match self.package_capture.as_mut() {
                Some(rec) if kept => {
                    let entry = rec.seg_copies.entry(sym).or_insert((*len as usize, *room));
                    entry.1 = entry.1.min(*room);
                }
                _ => self.env.note_read(sym, ReadKind::Meaning),
            }
        }
    }

    /// The names may not exist in this run, so they are looked up, not interned.
    fn decode_reads(&self, node: &Node) -> Result<Reads, postcard::Error> {
        let mode =
            Mode::Decode { syms: own_syms(node), files: self.lookup_files(&node.paths), moved: Relocated::default() };
        codec::with(mode, || postcard::from_bytes::<Reads>(&node.reads)).0
    }

    fn lookup_files(&self, paths: &[String]) -> Vec<FileId> {
        let roots = self.cache_roots();
        paths
            .iter()
            .map(|p| match p.as_str() {
                SITE => LOAD_SITE,
                MAIN => self.out.main_file,
                path => {
                    let path = roots.decode(path);
                    self.file_index(&path).map_or(UNREAD, |i| i as FileId)
                }
            })
            .collect()
    }

    fn register_sym_peek(&self, n: i64) -> Option<Sym> {
        self.out.interner.lookup(&format!("{}{}{n}", super::REGISTER, RegKind::Count.as_str()))
    }
}

impl Machine<'_> {
    #[allow(clippy::too_many_arguments)]
    /// Keying a served segment uses the same order, so warm and cold runs key alike.
    #[allow(clippy::type_complexity)]
    fn segment_syms(
        &mut self,
        node: &Node,
        moved: &Relocated,
        before: &Before,
        origins: &[((RegKind, u16), u8)],
    ) -> Result<(EffectHead, HashMap<u8, i64>, Vec<((RegKind, u16), u8)>, Vec<Sym>), (&'static str, bool)> {
        let mode = Mode::Decode { syms: own_syms(node), files: self.lookup_files(&node.paths), moved: moved.clone() };
        let (provisional, _) = codec::with(mode, || {
            postcard::from_bytes::<Sections>(&node.effect)
                .and_then(|s| postcard::take_from_bytes::<EffectHead>(&s.rest).map(|(head, _)| head))
        });
        let provisional = provisional.map_err(|_| ("a segment cannot be decoded", false))?;
        let mut shift: HashMap<u8, i64> = HashMap::default();
        for (counter, from, ..) in &provisional.moved {
            let now = before
                .counters
                .iter()
                .find(|(c, _)| c == counter)
                .and_then(|(_, v)| *v)
                .ok_or(("an allocation counter is unknown", false))?;
            shift.insert(*counter, now - from);
        }
        let mut known = origins.to_vec();
        known.extend(provisional.origins.iter().copied());
        let relocate = |kind: RegKind, index: i64| renumbered(&known, &shift, kind, index);
        let names: Vec<Cow<str>> = node
            .names
            .iter()
            .map(|n| match storage_register(n) {
                Some((kind, index)) => format!("{}{}{}", super::REGISTER, kind.as_str(), relocate(kind, index)).into(),
                None if !n.contains('\\') => n.into(),
                None => relocate_text(n, &relocate).into(),
            })
            .collect();
        let mut syms: Vec<Option<Sym>> = vec![None; names.len()];
        for local in &provisional.names {
            let i = local.0 as usize;
            if let Some(name) = names.get(i) {
                syms[i] = Some(self.out.interner.intern(name));
            }
        }
        let syms: Vec<Sym> = syms
            .into_iter()
            .enumerate()
            .map(|(i, s)| s.unwrap_or_else(|| self.out.interner.intern(&names[i])))
            .collect();
        Ok((provisional, shift, known, syms))
    }

    /// The unknown numbers a segment names and does not bind: made by the segment before it, or by this load on a path
    /// taken back, since a rewind keeps them. A segment may be served without the one before it, and a number no one
    /// bound is an undefined command.
    fn unbound_digits(&self, named: &[u32], effect: &Effect) -> Vec<(Sym, Option<CachedBinding>, u8)> {
        let bound: HashSet<Sym> = effect.bindings.iter().map(|(sym, ..)| *sym).collect();
        let digits = named.iter().map(|&i| Sym(i)).filter(|sym| self.typed_digits_of(*sym).is_some());
        let mut all: Vec<Sym> =
            digits.flat_map(|sym| [Some(sym), self.typed_slice(sym).map(|s| s.0)]).flatten().collect();
        all.sort();
        all.dedup();
        let made = |sym: Sym| {
            let b = self.env.slot(sym)?;
            let binding = CachedBinding {
                meaning: b.meaning.clone(),
                value: b.value.clone(),
                defs: Vec::new(),
                certain: b.certain,
                global: true,
                local: false,
                splice: None,
                edit: None,
                may: None,
                amb: None,
            };
            Some((sym, Some(binding), ReadKind::Meaning.bit() | ReadKind::Value.bit()))
        };
        all.into_iter().filter(|sym| !bound.contains(sym)).filter_map(made).collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_segment(
        &mut self,
        node: &Node,
        site: Span,
        moved: &Relocated,
        before: &Before,
        origins: &mut Vec<((RegKind, u16), u8)>,
        carried: &mut Vec<Sym>,
        ambs: &mut HashMap<Sym, Amb>,
    ) -> Result<Vec<(Sym, u8)>, (&'static str, bool)> {
        let (provisional, shift, known, syms) = self.segment_syms(node, moved, before, origins)?;
        let relocate = |kind: RegKind, index: i64| renumbered(&known, &shift, kind, index);
        let roots = self.cache_roots();
        for (path, kind, _) in &provisional.files {
            self.register_file(roots.decode(path), *kind);
        }
        let files = self.lookup_files(&node.paths);
        let mut st = decode_effect(&node.effect, &syms, &files, moved, self.cfg.limits.workers(MAX_THREADS))
            .ok_or(("a segment cannot be decoded", false))?;
        self.env.watch_add(&st.touched.0);
        self.watch_flush();
        self.out.facts.touched.extend(std::mem::take(&mut st.touched.1).into_iter().map(|(at, t)| (at.file, t)));
        if !st.children.is_empty() {
            self.leave_load();
        }
        // A load that kept a text this one was handed keeps it where this one kept it.
        let mut outer: HashMap<Sym, (usize, usize)> = HashMap::default();
        if self.package_capture.is_some() {
            if !self.on_paths() {
                for (sym, b, _) in &st.bindings {
                    if b.as_ref().is_some_and(|b| b.splice.is_some())
                        && let Some(text) =
                            self.env.slot(*sym).and_then(|b| crate::engine::env::copied_text(&b.meaning))
                        && let Some(splice) = self.env.splice_of(*sym, text.len())
                    {
                        outer.insert(*sym, splice);
                    }
                }
                let apart = |d: &&CachedDefinition| d.splice.is_none() && d.mac.is_some();
                st.definitions.iter().filter(apart).for_each(|d| _ = outer.remove(&d.name));
            }
            let spliced = st
                .bindings
                .iter()
                .filter_map(|(sym, b, _)| b.as_ref().filter(|b| b.splice.is_some() || b.edit.is_some()).map(|_| *sym));
            let defined = st.definitions.iter().filter(|d| d.splice.is_some() || d.edit.is_some()).map(|d| d.name);
            let texts: Vec<Sym> = spliced.chain(defined).collect();
            let paused = self.env.pause_reads(false);
            let read = texts.into_iter().filter(|sym| !outer.contains_key(sym));
            read.for_each(|sym| self.env.note_read(sym, ReadKind::Meaning));
            self.env.pause_reads(paused);
        }
        let (modes, list, tail) = st.scalars.builder.0;
        let (now, page) = self.page_apart(before.builder).unwrap_or((before.builder, None));
        if modes != now.0
            || list.is_some() && (list, &st.scalars.pages.0) != (now.1, &page)
            || tail.is_some() && tail != now.2
        {
            return Err(("the lists differ", false));
        }
        let mut origs: HashMap<Sym, Body> = HashMap::default();
        let spliced =
            st.bindings.iter().filter(|(_, b, _)| b.as_ref().is_some_and(|b| b.splice.is_some())).map(|(sym, ..)| *sym);
        for sym in spliced.chain(st.definitions.iter().filter(|d| d.splice.is_some()).map(|d| d.name)) {
            let text = self
                .env
                .slot(sym)
                .and_then(|b| crate::engine::env::copied_text(&b.meaning))
                .cloned()
                .ok_or(("a copied text differs", false))?;
            origs.insert(sym, text);
        }
        let mut bases: HashMap<Sym, Rc<[Token]>> = HashMap::default();
        let edits = st.bindings.iter().filter_map(|(sym, b, _)| Some((*sym, b.as_ref()?.edit?)));
        for (sym, (head, tail, digest)) in edits.chain(st.definitions.iter().filter_map(|d| Some((d.name, d.edit?)))) {
            let sym = &sym;
            let base = self
                .env
                .slot(*sym)
                .and_then(|b| b.meaning.as_macro())
                .map(|m| m.replacement_text.rc())
                .ok_or(("an edited text differs", false))?;
            let fits = match (head, tail, digest) == PUSHED {
                true => !base.is_empty(),
                false => base.len() >= (head + tail) as usize && self.text_digest(&base) == digest,
            };
            if !fits {
                return Err(("an edited text differs", false));
            }
            bases.insert(*sym, base);
        }
        let leaf = |sym: Sym| self.env.slot(sym).and_then(|b| b.value.as_int());
        let source =
            |sym: Sym| self.env.peek(sym.0).and_then(|b| b.meaning.as_macro()).map(|m| m.replacement_text.rc());
        let unknown = ("a value it passes on is unknown here", false);
        let mut values: HashMap<Sym, i64> = HashMap::default();
        let mut texts: HashMap<Sym, (Rc<[Token]>, Vec<Hole>)> = HashMap::default();
        for (sym, b, _) in &st.bindings {
            if let Some(amb) = b.as_ref().and_then(|b| b.amb.as_ref()) {
                self.pass_clock(*sym, amb);
            }
            match b.as_ref().and_then(|b| Some((b, b.amb.as_ref()?))) {
                Some((_, Amb::Int(expr))) => _ = values.insert(*sym, expr.eval(&leaf).ok_or(unknown)?),
                Some((b, Amb::Text(holes))) => {
                    let text = b.meaning.as_macro().ok_or(unknown)?;
                    texts.insert(*sym, fill(&text.replacement_text, holes, &leaf, &source).ok_or(unknown)?);
                }
                None => {}
            }
        }
        let mut def_texts: Vec<Option<Rc<[Token]>>> = Vec::with_capacity(st.definitions.len());
        for d in &st.definitions {
            def_texts.push(match (&d.mac, d.holes.is_empty()) {
                (Some(mac), false) => Some(fill(&mac.replacement_text, &d.holes, &leaf, &source).ok_or(unknown)?.0),
                _ => None,
            });
        }
        // Lua may hold and print a register's number or a file's place, which a replay cannot move.
        if let Some((home, runs)) = &st.lua {
            let same = home.trees == self.trees() && home.folder.as_ref().is_none_or(|f| *f == self.base);
            if !same || shift.values().any(|by| *by != 0) {
                return Err(("its Lua may hold register numbers or paths that moved", false));
            }
            if !crate::plugins::lua::run::replay(self, runs) {
                return Err(("its Lua ran another way", false));
            }
        }
        origins.extend(st.origins.iter().copied());
        if let Some(rec) = self.package_capture.as_mut() {
            // By the numbers this load gave: what it says of them moves again where the recording is served.
            let given = |&((kind, index), counter): &((RegKind, u16), u8)| {
                let index = i64::from(index) + shift.get(&counter).copied().unwrap_or(0);
                Some(((kind, u16::try_from(index).ok()?), counter))
            };
            rec.log.origins.extend(st.origins.iter().filter_map(given));
        }
        for (path, _, entry) in &st.files {
            let path = roots.decode(path);
            if let Some(id) = self.file_index(&path)
                && let Some(slot) = self.out.entry.get_mut(id)
            {
                *slot = entry.map(|s| span_in(s, site));
            }
        }

        let pending = self.call_shape.as_deref().map(|(sym, span, ..)| (*sym, *span));
        if st.scalars.finished_call {
            self.finish_shape();
        }
        let around = self.package_capture.is_some().then(|| st.definitions.iter().filter(|d| d.relative));
        let settled: HashSet<Sym> =
            around.into_iter().flatten().map(|d| d.name).filter(|&name| self.env.meaning_written(name)).collect();
        let mut ids: Vec<Option<NodeId>> = vec![None; st.vertices.len()];
        // Argument vertices exist only in runs that record arguments.
        let value = |i: u32| TAGS[st.vertices[i as usize].tag as usize] == VertexTag::Value;
        let made_here = |(i, _): &&(u32, _)| self.cfg.record_arguments || !value(*i);
        let order: Vec<_> = st.reached.iter().filter(made_here).collect();
        let reached: HashSet<u32> = order.iter().map(|(i, _)| *i).collect();
        for (i, reader) in order {
            let reader = reader.and_then(|r| self.resolve_one(&st, &mut ids, &reached, before, site, r));
            let charged = self.out.graph.reader;
            self.out.graph.set_reader(reader);
            self.resolve_vertex(&st, &mut ids, &reached, before, site, VRef::Table(*i), 0);
            self.out.graph.set_reader(charged);
            // A vertex that hangs on this one names it before its turn, so vertices are reached in the order of the read.
            let recorded = self.package_capture.is_some().then(|| &st.vertices[*i as usize]).filter(|v| !v.reader);
            if let (Some(v), Some(id)) = (recorded, ids[*i as usize]) {
                let within = v.within.and_then(|w| self.resolve_one(&st, &mut ids, &reached, before, site, w));
                self.out.graph.reach(id, within);
            }
        }
        fn made(ids: &[Option<NodeId>], r: &VRef) -> Option<NodeId> {
            match r {
                VRef::Table(i) => ids.get(*i as usize).copied().flatten(),
                VRef::Before(_) => None,
            }
        }
        for (from, to, kind, reader) in &st.edges {
            let (many_from, many_to);
            let one_from;
            let froms: &[NodeId] = match made(&ids, from) {
                Some(id) => {
                    one_from = [id];
                    &one_from
                }
                None => {
                    many_from = self.resolve_vertex(&st, &mut ids, &reached, before, site, *from, 0);
                    &many_from
                }
            };
            let one_to;
            let tos: &[Made] = match made(&ids, to) {
                Some(id) => {
                    one_to = [Made::new(id, self.out.graph.maker(id))];
                    &one_to
                }
                None => {
                    many_to = self.resolve_defs(&st, &mut ids, &reached, before, site, *to);
                    &many_to
                }
            };
            let kind = EdgeKind(*kind);
            if kind == EdgeKind::default() {
                for d in froms {
                    if let Some(c) = tos.first() {
                        self.out.graph.made_by(*d, c.site);
                    }
                }
                continue;
            }
            if kind.intersects(EdgeKind::READS) {
                let reader = reader.and_then(|r| {
                    made(&ids, &r).or_else(|| self.resolve_one(&st, &mut ids, &reached, before, site, r))
                });
                let charged = self.out.graph.reader;
                self.out.graph.set_reader(reader);
                for f in froms {
                    for t in tos {
                        self.out.graph.read(*f, *t, kind);
                    }
                }
                self.out.graph.set_reader(charged);
            } else {
                for f in froms {
                    for t in tos {
                        self.out.graph.add_raw_edge(*f, t.site, kind);
                    }
                }
            }
        }
        for (span, line) in &st.extents {
            self.out.graph.note_extent(span_in(*span, site), *line);
        }
        for event in &st.observed {
            self.out.observed.replay(*event);
        }
        for event in &st.calls {
            self.out.calls.replay(*event);
        }

        let ahead: HashSet<Sym> = match self.package_capture.is_some() {
            true => st.expansions.iter().map(|e| e.name).filter(|&name| !self.env.meaning_written(name)).collect(),
            false => HashSet::default(),
        };
        let lasts: Vec<(i64, i64)> =
            st.moved.iter().map(|(c, _, after, _)| (*after, shift.get(c).copied().unwrap_or(0))).collect();
        let mut written = Vec::with_capacity(st.bindings.len());
        for (sym, binding, bits) in &st.bindings {
            written.push((*sym, *bits));
            let Some(b) = binding else {
                ambs.remove(sym);
                continue;
            };
            let mut meaning = match (b.splice, origs.get(sym), b.edit, bases.get(sym)) {
                (Some(at), Some(orig), ..) => with_text(&b.meaning, |text| splice_in(text, at as usize, orig))
                    .ok_or(("a copied text differs", true))?,
                (_, _, Some(edit), Some(base)) => {
                    with_text(&b.meaning, |text| edit_in(edit, text, base)).ok_or(("an edited text differs", true))?
                }
                _ => b.meaning.clone(),
            };
            if b.splice.is_some() {
                carried.push(*sym);
            }
            match (&b.amb, b.amb.as_ref().and_then(|_| texts.remove(sym))) {
                (Some(Amb::Text(_)), Some((text, holes))) => {
                    meaning =
                        with_text(&meaning, |_| Some(text)).ok_or(("a value it passes on is unknown here", true))?;
                    ambs.insert(*sym, Amb::Text(holes));
                }
                (Some(amb), _) => _ = ambs.insert(*sym, amb.clone()),
                (None, _) => _ = ambs.remove(sym),
            }
            let known = values.get(sym).filter(|_| b.amb.is_some());
            let mut value = known.map_or_else(|| b.value.clone(), |v| Value::Int(*v));
            if let Meaning::Register(kind, index) = meaning {
                let new = relocate(kind, i64::from(index));
                if let Value::Int(v) = value
                    && v == i64::from(index)
                {
                    value = Value::Int(new);
                }
                meaning = Meaning::Register(kind, u16::try_from(new).map_err(|_| ("a register past the last", true))?);
            } else if !values.contains_key(sym)
                && let (Some((RegKind::Count, _)), Value::Int(v)) =
                    (storage_register(self.out.interner.name(*sym)), &value)
                && let [(after, delta)] = lasts.iter().filter(|(after, _)| after == v).copied().collect::<Vec<_>>()[..]
            {
                value = Value::Int(after + delta);
            }
            let mut defs = crate::engine::env::Defs::new();
            for d in &b.defs {
                defs.extend(self.resolve_defs(&st, &mut ids, &reached, before, site, *d));
            }
            let binding = Binding {
                meaning,
                value,
                defs,
                certain: b.certain,
                global: b.global,
                may: b.may.clone().map(Into::into),
            };
            self.env.set(*sym, binding, !b.local);
            if self.package_capture.is_some()
                && let Some(amb) = &b.amb
            {
                self.adopt_amb(*sym, amb.clone());
            }
        }
        for (counter, _, after, defs) in &st.moved {
            let sym = self.register_sym(RegKind::Count, i64::from(*counter));
            let mut binding = self.env.get(sym).cloned().unwrap_or_else(|| Binding::builtin(Meaning::Unknown));
            binding.value = Value::Int(after + shift.get(counter).copied().unwrap_or(0));
            let mut resolved = crate::engine::env::Defs::new();
            for d in defs {
                let at = self.resolve_vertex(&st, &mut ids, &reached, before, site, *d, 0);
                resolved.extend(at.into_iter().map(|id| Made::new(id, self.out.graph.maker(id))));
            }
            binding.defs = resolved;
            ambs.remove(&sym);
            self.env.set(sym, binding, true);
        }

        for (d, text) in st.definitions.iter().zip(def_texts) {
            let mac = match (d.splice, &d.mac, origs.get(&d.name)) {
                _ if text.is_some() => d.mac.as_ref().and_then(|mac| with_body(mac, |_| text.clone())),
                (Some(at), Some(mac), Some(orig)) => {
                    let text = with_body(mac, |text| splice_in(text, at as usize, orig));
                    Some(text.ok_or(("a copied text differs", true))?)
                }
                (None, Some(mac), _) if d.edit.is_some() => {
                    let differs = ("an edited text differs", true);
                    let (edit, base) = d.edit.zip(bases.get(&d.name)).ok_or(differs)?;
                    Some(with_body(mac, |text| edit_in(edit, text, base)).ok_or(differs)?)
                }
                _ => d.mac.clone(),
            };
            let Some(node_id) = self.resolve_one(&st, &mut ids, &reached, before, site, d.node) else {
                continue;
            };
            let (span, key) = (span_in(d.span, site), span_in(d.key, site));
            let def_site = (key, d.name, d.package, super::nest_id(&d.context));
            let cds = self.resolve_cds(&st, &mut ids, &reached, before, site, &d.cds);
            let held = || before.slots.get(d.name.0 as usize).and_then(|b| b.as_ref()).is_some_and(surely_defined);
            let fact = Definition {
                key,
                call: d.call.map(|at| span_in(at, site)),
                wrote: d.wrote,
                name: d.name,
                by: d.by,
                tag: leak(&d.tag),
                subject: d.subject,
                mode: d.mode,
                span,
                package: d.package,
                node: node_id,
                mac,
                depth: d.depth,
                global: d.global,
                redefines: if d.relative { held() } else { d.redefines },
                certain: d.certain,
                spelled: d.own.0,
                stated: d.own.1,
                lent: false,
                cds,
                context: Rc::from(d.context.clone()),
                via: d.via,
            };
            let existing = self.definition_sites.get(&def_site).copied();
            if self.package_capture.is_some() {
                let holes = existing.is_none() && !d.holes.is_empty() && self.env.amb(d.name).is_some();
                let Some(rec) = self.package_capture.as_mut() else { unreachable!("checked") };
                rec.log.define(fact.clone(), d.relative && !settled.contains(&d.name));
                if holes {
                    rec.log.def_holes.insert(rec.log.definitions.len() - 1, d.holes.clone());
                }
                if let (Some(at), Some((from, len))) = (d.splice, outer.get(&d.name)) {
                    rec.log.def_splices.insert(rec.log.definitions.len() - 1, (at as usize + from, *len));
                }
            }
            match existing {
                Some(i) => {
                    Definition::outlast(&mut self.out.facts.defs, i, fact.depth, fact.global);
                    self.definition_again(i, fact.certain, fact.mac, Rc::new(fact.cds));
                }
                None => {
                    self.definition_sites.insert_mut(def_site, self.out.facts.defs.len());
                    self.out.facts.defs.push(fact);
                }
            }
        }
        for (sym, b, _) in &st.bindings {
            if let (Some(at), Some((from, len))) = (b.as_ref().and_then(|b| b.splice), outer.get(sym)) {
                self.env.set_splice(*sym, at as usize + from, *len);
                self.env.note_carrying(*sym);
            }
        }
        let mut sites = Vec::with_capacity(st.expansions.len());
        let mut used = Vec::with_capacity(st.expansions.len());
        for e in &st.expansions {
            used.push(self.out.facts.expansions.len());
            let key = (span_in(e.span, site), e.name);
            let existing = self.expansion_sites.get(&key).map(|s| s.fact());
            let unread = existing.is_some_and(|fact| self.out.facts.expansions[fact].cds.is_empty());
            let cds = match unread && self.package_capture.is_none() {
                true => Vec::new(),
                false => self.resolve_cds(&st, &mut ids, &reached, before, site, &e.cds),
            };
            let unmet = self.package_capture.as_ref().is_some_and(|rec| !rec.log.touched.contains_key(&key));
            let slot = |m: &mut Self, ids: &mut [Option<NodeId>], kind: CachedMeaning, node: Option<NodeId>| {
                let of = |id: Option<NodeId>| id.or(node).map_or(MeaningKind::Unknown, MeaningKind::Macro);
                match kind {
                    (0, _) => MeaningKind::Primitive,
                    (1, Some(n)) => of(m.resolve_one(&st, ids, &reached, before, site, n)),
                    (2, _) => MeaningKind::Register,
                    (3, _) => MeaningKind::Char,
                    (4, _) => MeaningKind::Undefined,
                    (6, _) => MeaningKind::UndefinedApproximated,
                    (7, _) => MeaningKind::UndefinedOnArm,
                    (8, _) => {
                        let slot = before.slots.get(e.name.0 as usize);
                        of(slot.and_then(|b| b.as_ref()?.defs.first().map(|d| d.site)))
                    }
                    _ => MeaningKind::Unknown,
                }
            };
            let also: Vec<_> = e.also.iter().map(|&(kind, n)| (slot(self, &mut ids, kind, None), n)).collect();
            let mut first = None;
            let made = match &e.fact {
                Some(f) => {
                    let node = f.node.and_then(|n| self.resolve_one(&st, &mut ids, &reached, before, site, n));
                    let meaning = slot(self, &mut ids, f.meaning, node);
                    first = Some((meaning, e.count.saturating_sub(e.also.iter().map(|a| a.1).sum())));
                    (existing.is_none() || unmet).then(|| Expansion {
                        name: e.name,
                        span: key.0,
                        package: f.package,
                        node,
                        meaning,
                        within: f.within,
                        arguments: if self.cfg.record_arguments { f.arguments.clone() } else { Vec::new() },
                        cds: cds.clone(),
                        count: e.count,
                        mode: e.mode,
                        depth: f.depth,
                        tokenized: f.tokenized,
                        also: (!also.is_empty()).then(|| Box::new(also.clone())),
                    })
                }
                None => None,
            };
            let ahead = matches!(e.fact, Some(CachedFact { meaning: (8, _), .. })) && ahead.contains(&e.name);
            self.note_replayed_site(key, e.mode, &cds, made.as_ref(), ahead);
            if let Some(fact) = existing {
                let row = &mut self.out.facts.expansions[fact];
                row.again(e.count, e.mode, &cds);
                first.into_iter().chain(also).for_each(|(meaning, n)| row.was(meaning, n));
                sites.push((key, fact, e.repeats, e.current));
                continue;
            }
            let Some(made) = made else { continue };
            let fact = self.out.facts.expansions.len();
            self.out.facts.expansions.push(made);
            self.expansion_sites
                .insert_mut(key, Site { repeats: e.repeats, progress: 0, source: 0, unread: 1, ..Site::fresh(fact) });
            sites.push((key, fact, e.repeats, e.current));
        }
        let base_loads = before.loads as i64;
        for l in &st.loads {
            let file = l.path.as_ref().map(|p| roots.decode(p)).and_then(|p| self.file_index(&p)).map(|i| i as FileId);
            self.out.facts.loads.push(Load {
                name: l.name.clone(),
                kind: l.kind,
                options: l.options.clone(),
                span: span_in(l.span, site),
                by: l.by,
                file,
                path: l.path.as_ref().map(|p| roots.decode(p)),
                status: {
                    let mut s = STATUSES[l.status as usize];
                    if let (LoadStatus::CaseMismatch { on_disk: od }, Some(actual_on_disk)) =
                        (&mut s, l.case_mismatch_on_disk)
                    {
                        *od = actual_on_disk;
                    }
                    s
                },
                required: l.required.clone(),
                provided: l.provided.clone(),
                depth: l.depth,
                certain: l.certain,
                call: l.call.map(|at| span_in(at, site)),
            });
        }
        for (load, provided) in &st.identifications {
            if let Some(i) = usize::try_from(base_loads + load).ok().filter(|&i| i < self.out.facts.loads.len()) {
                self.out.facts.loads[i].provided = provided.clone();
                self.note_identification(i, provided.clone());
            }
        }
        let replayed_from = self.out.facts.occurrences.len();
        let mut placed = Vec::with_capacity(st.occurrences.len());
        for o in &st.occurrences {
            placed.push(self.out.facts.occurrences.len());
            let Some(node_id) = self.resolve_one(&st, &mut ids, &reached, before, site, o.node) else {
                continue;
            };
            let certain = o.certain && self.exact();
            self.out.facts.occurrences.push(Occurrence {
                kind: o.kind,
                key: relocate_text(&o.key, &relocate),
                detail: o.detail.as_deref().map(|d| relocate_text(d, &relocate)),
                span: span_in(o.span, site),
                expanded: o.expanded.map(|s| span_in(s, site)),
                call: o.call.map(|(c, s)| (c, span_in(s, site))),
                site: o.site.map(|(c, s)| (c, span_in(s, site))),
                written: o.written.iter().map(|s| span_in(*s, site)).collect(),
                typed: o.typed.iter().map(|&(a, b, s)| (a, b, span_in(s, site))).collect(),
                arg: o.arg.map(|(a, b)| (span_in(a, site), span_in(b, site))),
                draws: o.draws,
                number: o.number.clone(),
                package: o.package,
                node: node_id,
                section: o.section.as_deref().map(Rc::from),
                certain,
                possible: o.possible,
            });
        }
        for c in &st.colors {
            self.out.facts.colors.push(ColorDef {
                name: c.name.clone(),
                shown: c.name.clone(),
                alias: c.alias,
                value: c.value.clone(),
                declared: c.declared.clone(),
                spec_span: c.spec_span.map(|s| span_in(s, site)),
                span: span_in(c.span, site),
                via: c.via,
                package: c.package,
                certain: c.certain && self.exact(),
            });
        }
        for u in &st.color_uses {
            let (kind, global, expand) = u.role;
            self.out.facts.color_uses.push(ColorUse {
                name: u.name.clone(),
                role: role_in(kind, global, expand),
                defined: u.defined,
                span: span_in(u.span, site),
                call: u.call.map(|c| span_in(c, site)),
                via: u.via,
                package: u.package,
                certain: u.certain && self.exact(),
            });
        }
        self.replay_facts_added(&st.facts, replayed_from, site);
        for (stack, op, span, certain) in &st.color_stack {
            self.out.facts.color_stack.push(ColorStack {
                stack: *stack,
                op: STACK_OPS[usize::from(*op).min(STACK_OPS.len() - 1)],
                span: span_in(*span, site),
                certain: *certain && self.exact(),
            });
        }
        for (severity, code, message, span, gap, count, live, raised) in &st.diagnostics {
            if let Some((gap_code, sym)) = gap
                && self.gaps.iter().any(|(c, s)| c == gap_code && s == sym)
            {
                if let Some(rec) = self.package_capture.as_mut() {
                    rec.log.gaps_seen.push((*gap_code, *sym));
                }
                continue;
            }
            let span = span_in(*span, site);
            // Only the user's own file can be an origin.
            let origin = self.own_file(span.file).then_some(span);
            let (severity, code, message) = (SEVERITIES[*severity as usize], *code, relocate_text(message, &relocate));
            let key = super::diag_key(code, span, &message, origin);
            let row = match self.diag_row(key, severity, &message) {
                Some(i) => {
                    self.note_row(i);
                    let d = &mut self.out.facts.diagnostics[i];
                    d.count = d.count.saturating_add(*count);
                    i
                }
                None => {
                    let after = placed.get(raised.0 as usize).copied().unwrap_or(self.out.facts.occurrences.len());
                    let uses = used.get(raised.1 as usize).copied().unwrap_or(self.out.facts.expansions.len());
                    let (count, opened) = (*count, None);
                    let row = Diagnostic { severity, code, message, span, count, origin, opened, after, uses };
                    self.push_row(key, row);
                    if !live {
                        self.retract_row();
                    }
                    self.out.facts.diagnostics.len() - 1
                }
            };
            if let (Some((gap_code, sym)), Some(rec)) = (gap, self.package_capture.as_mut()) {
                rec.log.gaps_new.push((*gap_code, *sym, row));
            }
        }
        for (code, sym) in &st.gaps {
            self.gaps.insert((*code, *sym));
        }
        for (field, text, source) in &st.metadata {
            let field = leak(field);
            self.out.metadata.retain(|entry| entry.field != field);
            if !text.is_empty() {
                self.out.metadata.push(Metadata { field, text: text.clone(), source: source.clone() });
            }
        }
        for &name in &st.name_reads {
            let name = self.out.interner.name(name).to_string();
            crate::analysis::observe::read_name(self, &name);
        }
        if let Some((mut left, refs)) = st.left.take() {
            let nodes: Vec<Option<NodeId>> =
                (refs.iter()).map(|r| self.resolve_one(&st, &mut ids, &reached, before, site, *r)).collect();
            left.map_nodes(|i| nodes.get(i.index()).copied().flatten());
            left.give(self);
        }
        for (span, kind, global, expand) in &st.csnames {
            self.note_csname(span_in(*span, site), role_in(*kind, *global, *expand));
        }
        for (sym, shape) in &st.shapes {
            if let Some(rec) = self.package_capture.as_mut() {
                rec.log.shapes.push((*sym, shape.clone()));
            }
            let slot = self.out.facts.shapes.entry(*sym).or_default();
            if shape.len() > slot.len() {
                *slot = shape.clone();
            }
        }

        for (name, cache) in &st.children {
            if let Some(rec) = self.package_capture.as_mut() {
                rec.log.children.push((name.clone(), cache.clone()));
            }
            self.out.package_caches.push((name.clone(), cache.clone(), "cached".into()));
        }

        self.sync_par();
        if let Some(lists) = &st.lists {
            let mut catcodes = CatcodeTable::latex();
            catcodes.apply_changes(&lists.catcodes);
            *self.catcodes = catcodes;
            self.end_line = EndLineChar(lists.end_line);
            let from = &before.lists;
            self.loaded = Rc::new([&from.loaded[..], &lists.loaded[..]].concat());
            self.read_by(&lists.readers);
            if self.class_options.is_empty() {
                self.class_options = lists.class_options.clone();
            }
            self.wild = lists.wild.clone();
            self.verbatim_environments =
                patched(&from.verbatim, &lists.verbatim).into_iter().map(|(n, ())| n).collect();
            self.section = lists.section.as_deref().map(Rc::from);
            self.lua
                .set_files(lists.lua.iter().map(|f| PathBuf::from(roots.decode(&f.display().to_string()))).collect());
            let at = |(lines, lo, hi): &StreamText| super::At {
                lines: Rc::new(relocated(lines, |path| roots.decode(path))),
                lo: *lo,
                hi: *hi,
                file: None,
            };
            let streams = patched(&from.streams, &lists.streams);
            self.streams =
                Rc::new(streams.iter().map(|(n, texts)| (*n, Rc::new(texts.iter().map(at).collect()))).collect());
            lists.outputs.iter().for_each(|(name, _)| self.output_read(name));
            self.outputs = Rc::new(patched(&from.outputs, &lists.outputs).into_iter().collect());
            self.pending = match &lists.held {
                Some(held) if held.is_empty() => super::pending_of(&from.pending),
                Some(held) => {
                    let mut lists = from.pending.clone();
                    lists.resize(lists.len().max(1), Vec::new());
                    lists.iter_mut().for_each(|list| list.extend(held.iter().cloned()));
                    super::pending_of(&lists)
                }
                None => super::pending_of(&lists.pending),
            };
            self.env.aliases = patched(&from.aliases, &lists.aliases).into_iter().collect();
        }
        self.carried = before.carried.clone();
        self.carried.apply(&st.carried);
        let s = &st.scalars;
        self.after_assignment = s.after_assignment;
        self.last_file = s.last_file.map(|span| span.file);
        self.file_call = s.file_call.map(|(sym, span)| (sym, span_in(span, site)));
        let reader = match &s.reader_vertex {
            Some(r) => made(&ids, r).or_else(|| self.resolve_one(&st, &mut ids, &reached, before, site, *r)),
            None => before.reader.filter(|_| s.reader),
        };
        self.out.graph.set_reader(reader);
        self.out.limits.clone_from(&before.limits);
        for hit in &s.limits {
            match self.out.limits.iter_mut().find(|h| h.key == hit.key) {
                Some(h) => h.count += hit.count,
                None => self.out.limits.push(LimitHit { at: span_in(hit.at, site), ..hit.clone() }),
            }
        }
        self.identifying = s.identifying.and_then(|i| usize::try_from(base_loads + i).ok());
        if s.call_shape.is_some() || st.scalars.finished_call || pending.is_none() {
            self.call_shape = s.call_shape.clone().map(|(sym, span, shape, depth)| {
                Rc::new((sym, span_in(span, site), shape, depth.wrapping_add(self.within.len())))
            });
        }
        self.last_named_cs = s.last_named_cs;
        self.set_lists_state(s.builder.1);
        if let Some(Value::List(items, texts)) = &s.pages.1 {
            let list = self.kp_listed(items, texts);
            if let Some(n) = &mut *self.natural {
                n.para.items = list;
            }
        }
        let mut recent = before.recent_file_spans.clone();
        recent.extend(s.recent_file_spans.iter().map(|span| span_in(*span, site)));
        let excess = recent.len().saturating_sub(RECENT_FILE_SPANS);
        recent.drain(..excess);
        *self.recent_file_spans = recent;
        self.rebase_steps(before.steps + s.steps);
        self.out.forks = before.forks + s.forks;
        self.names_in(before, &s.names, site);
        self.skip_replayed_steps(s.steps);
        self.source_progress = before.progress + s.progress;
        self.tex_errors = s.errors;
        self.env.assignments = before.assignments + s.assignments;
        (self.pages, self.lines_read) = (before.page.0 + s.page.0, before.page.1 + s.page.1);
        if let Some(read) = s.page.2 {
            self.doc_mark = before.assignments + read;
        }
        self.env.set_recent(s.recent.clone());
        let now = self.site_progress();
        self.keep_site_rests();
        for (key, fact, repeats, current) in sites {
            let progress = if current { now } else { !now };
            self.expansion_sites.insert_mut(key, Site { repeats, progress, source: 0, unread: 1, ..Site::fresh(fact) });
        }
        Ok(written)
    }

    /// No kept call effect replays in a cacheable load, so TeX's steps there are the run's plus a constant.
    fn names_out(&self, before: &Before, site: Span) -> NameCounters {
        let start = before.steps + self.out.call_memo[2];
        let ((was, _), ((file, line), lines, begun)) = (before.names, self.line_seq);
        let lines = (lines != was.1)
            .then(|| (lines.wrapping_sub(was.1), span_out(Span::new(file, line, 0), site), begun.wrapping_sub(start)));
        let (at, n) = self.digits_made;
        (lines, (self.digits_made != before.names.1).then(|| (at.wrapping_sub(start), n)))
    }

    fn names_in(&mut self, before: &Before, names: &NameCounters, site: Span) {
        let start = before.steps + self.out.call_memo[2];
        (self.line_seq, self.digits_made) = before.names;
        if let Some((lines, span, begun)) = names.0 {
            let span = span_in(span, site);
            self.line_seq = ((span.file, span.line), self.line_seq.1 + lines, start.wrapping_add(begun));
        }
        if let Some((at, n)) = names.1 {
            self.digits_made = (start.wrapping_add(at), n);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_one(
        &mut self,
        st: &Effect,
        ids: &mut [Option<NodeId>],
        reached: &HashSet<u32>,
        before: &Before,
        site: Span,
        r: VRef,
    ) -> Option<NodeId> {
        self.resolve_vertex(st, ids, reached, before, site, r, 0).first().copied()
    }

    fn resolve_defs(
        &mut self,
        st: &Effect,
        ids: &mut [Option<NodeId>],
        reached: &HashSet<u32>,
        before: &Before,
        site: Span,
        r: VRef,
    ) -> Vec<Made> {
        if let VRef::Before(sym) = r {
            let held = before.slots.get(sym.0 as usize).and_then(|b| b.as_ref());
            return held.map(|b| b.defs.to_vec()).unwrap_or_default();
        }
        let at = self.resolve_vertex(st, ids, reached, before, site, r, 0);
        at.into_iter().map(|id| Made::new(id, self.out.graph.maker(id))).collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_vertex(
        &mut self,
        st: &Effect,
        ids: &mut [Option<NodeId>],
        reached: &HashSet<u32>,
        before: &Before,
        site: Span,
        r: VRef,
        depth: usize,
    ) -> Vec<NodeId> {
        let i = match r {
            VRef::Before(sym) => {
                return before
                    .slots
                    .get(sym.0 as usize)
                    .and_then(|b| b.as_ref())
                    .map(|b| b.defs.iter().map(|d| d.site).collect())
                    .unwrap_or_default();
            }
            VRef::Table(i) => i as usize,
        };
        if let Some(id) = ids.get(i).copied().flatten() {
            return vec![id];
        }
        let Some(v) = st.vertices.get(i) else { return Vec::new() };
        if v.reader {
            ids[i] = before.reader;
            return before.reader.into_iter().collect();
        }
        let span = span_in(v.span, site);
        let tag = TAGS[v.tag as usize];
        if let Some(id) = self.out.graph.find(span, v.name, tag) {
            ids[i] = Some(id);
            return vec![id];
        }
        if !reached.contains(&(i as u32)) || depth > st.vertices.len() {
            return Vec::new();
        }
        let within =
            v.within.and_then(|w| self.resolve_vertex(st, ids, reached, before, site, w, depth + 1).first().copied());
        let mut cds = Vec::new();
        for (on, arm) in &v.cds {
            for on in self.resolve_vertex(st, ids, reached, before, site, *on, depth + 1) {
                cds.push(ControlDep { on, arm: *arm });
            }
        }
        let made = self.out.graph.made();
        let id = self.out.graph.push_vertex(Vertex { tag, name: v.name, key: v.key, span, cds: cds.clone(), within });
        if self.out.graph.made() > made && !v.new {
            for cd in &cds {
                self.out.graph.add_raw_edge(id, cd.on, EdgeKind::CONTROL);
            }
            if let Some(parent) = within {
                let from = self.out.graph.reader.unwrap_or(parent);
                self.out.graph.add_raw_edge(from, id, EdgeKind::EXPANDS);
            }
        }
        ids[i] = Some(id);
        vec![id]
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_cds(
        &mut self,
        st: &Effect,
        ids: &mut [Option<NodeId>],
        reached: &HashSet<u32>,
        before: &Before,
        site: Span,
        refs: &[(VRef, u32)],
    ) -> Vec<ControlDep> {
        let mut out = Vec::new();
        for (on, arm) in refs {
            for on in self.resolve_vertex(st, ids, reached, before, site, *on, 0) {
                out.push(ControlDep { on, arm: *arm });
            }
        }
        out
    }
}

fn surely_defined(held: &Binding) -> bool {
    match (&held.meaning, &held.may) {
        (_, Some(may)) => may.iter().all(Meaning::latex_defined),
        (Meaning::Unknown, None) => false,
        (meaning, None) => meaning.latex_defined(),
    }
}

/// Minimum tokens per segment, unless the file ends. Fewer checkpoints keep the cache small.
/// Measured on TikZ (8·10⁶ tokens) and amsmath (8·10⁴).
const SEGMENT_TOKENS: u64 = 20_000;

impl Machine<'_> {
    fn start_segment(&mut self) {
        self.settle_clock();
        let Some(rec) = self.package_capture.as_ref() else { return };
        let log = self.out.graph.log();
        let marks = Marks {
            names: self.out.interner.touches().len(),
            reached: self.out.graph.touches().len(),
            edges: log.map_or(0, |l| l.edges.len()),
            links: log.map_or(0, |l| l.links.len()),
            extents: log.map_or(0, |l| l.extents.len()),
            calls: self.out.calls.recorded().len(),
            observed: self.out.observed.recorded().len(),
            definitions: rec.log.definitions.len(),
            shapes: rec.log.shapes.len(),
            gaps_seen: rec.log.gaps_seen.len(),
            gaps_new: rec.log.gaps_new.len(),
            csnames: rec.log.csnames.len(),
            name_reads: self.name_reads.list.len(),
            left: crate::analysis::observe::Left::mark(self),
            origins: rec.log.origins.len(),
            identifications: rec.log.identifications.len(),
            opened: rec.log.opened.len(),
            loads: self.out.facts.loads.len(),
            occurrences: self.out.facts.occurrences.len(),
            colors: self.out.facts.colors.len(),
            color_uses: self.out.facts.color_uses.len(),
            color_stack: self.out.facts.color_stack.len(),
            vars: self.out.facts.vars.len(),
            letters: self.out.facts.letters.len(),
            groups: self.out.facts.groups.len(),
            diagnostics: self.out.facts.diagnostics.len(),
            literals: self.out.facts.literals.len(),
            raised: self.out.facts.raised.len(),
            items: self.out.facts.items.len(),
            label_counters: self.out.facts.label_counters.len(),
            skips: self.out.facts.skips.len(),
            touched: self.out.facts.touched.len(),
            quantities: self.out.facts.quantities.len(),
            text: self.out.facts.text.len() + self.out.facts.text.marks(),
            ends: ends(&self.out.facts.text),
            metadata: self.out.metadata.clone(),
            files: self.out.files.len(),
            children: rec.log.children.len(),
            steps: self.out.steps,
            lua: crate::plugins::lua::run::mark(self),
        };
        let seg_gaps = self.gaps.clone();
        // A rerun makes the last run's vertices out of number order, so count the ones made.
        let seg_vertices = NodeId::at(self.out.graph.made());
        let seg_call = self.call_shape.as_deref().map(|(sym, span, ..)| (*sym, *span));
        self.watch_flush();
        let _ = self.env.take_read_marks();
        let dirty = self.env.take_dirty();
        self.env.begin_segment();
        let (outputs, looks) = (self.outputs.clone(), self.list_looks());
        let seg_start = self.env.carrying().into_iter().map(|sym| (sym, self.env.slot(sym).cloned())).collect();
        let Some(rec) = self.package_capture.as_mut() else { return };
        let assigned: Vec<Sym> =
            std::mem::take(&mut rec.seg_assigned).into_iter().chain(dirty.iter().map(|d| d.0)).collect();
        for sym in assigned {
            rec.seg_prior.insert(sym, self.env.slot(sym).cloned());
        }
        rec.seg_start = seg_start;
        rec.seg_outputs = outputs;
        rec.seg_looks = looks;
        rec.log.written.get_mut().clear();
        rec.seg_copies.clear();
        rec.marks = marks;
        rec.seg_gaps = seg_gaps;
        rec.seg_vertices = seg_vertices;
        rec.seg_call = seg_call;
        rec.seg_call_finished = false;
        rec.log.sites.clear();
        rec.log.rows.clear();
        rec.log.rows_seen.clear();
        rec.log.site_modes.clear();
        rec.log.conditionals = Default::default();
        rec.log.repeated.clear();
    }

    pub(super) fn maybe_checkpoint(&mut self) {
        let Some(rec) = self.package_capture.as_ref() else { return };
        if !self.file_on_top(rec.frame) || rec.log.spoiled.is_some() {
            return;
        }
        let Some(Frame::File { mouth, .. }) = self.input.last() else { return };
        if mouth.file != rec.file {
            return;
        }
        let Some(mark) = mouth.quiet_line_mark(&self.catcodes) else { return };
        let long_enough = self.out.steps - rec.marks.steps >= SEGMENT_TOKENS;
        let tail = mouth.left() <= self.cfg.cache.tail;
        let bridged = rec.log.children.len() > rec.marks.children || rec.until.is_some_and(|line| mark.line >= line);
        if mark.line <= rec.last_line
            || !(long_enough || mark.ended || tail || bridged)
            || self.holds_list(rec)
            || !self.at_rest(rec.frame + 1, &rec.rest)
        {
            return;
        }
        self.checkpoint(mark);
    }

    /// Decided by the initial state, so it is no read: a replay decides again.
    pub(crate) fn redefines(&self, name: Sym) -> (bool, bool) {
        // Redefines only if certainly defined.
        let defined = self.env.slot_kind(name).is_some_and(surely_defined);
        if self.package_capture.is_some() && !self.env.meaning_written(name) {
            return (defined, true);
        }
        (self.env.defined_unread(name) && defined, false)
    }

    pub(crate) fn resolve_copies(
        &mut self,
        name: Sym,
        meaning: &Meaning,
        copies: &[crate::analysis::machine::CopyEvent],
        global: bool,
    ) -> Option<(usize, usize)> {
        let [copy] = copies else {
            for copy in copies {
                self.env.note_read(copy.sym, ReadKind::Meaning);
            }
            return None;
        };
        let text = meaning.as_macro().map(|m| m.replacement_text.clone());
        let old = self.env.slot(name).and_then(|b| crate::engine::env::copied_text(&b.meaning)).cloned();
        let kept = match (&text, &old) {
            (Some(text), Some(old)) => {
                copy.len == old.len()
                    && text.get(copy.at..copy.at + copy.len).is_some_and(|slice| same_tokens(slice, old))
            }
            _ => false,
        };
        let splice = (kept && global && copy.fresh && !self.on_paths() && self.package_capture.is_some())
            .then(|| self.env.splice_of(name, copy.len))
            .flatten();
        let (Some((start, len)), Some(text)) = (splice, text) else {
            self.env.note_read(name, ReadKind::Meaning);
            return None;
        };
        self.env.note_carrying(name);
        let room = copy.room.min(self.cfg.limits.expansion_tokens as i64 - 1 - text.len() as i64);
        let rec = self.package_capture.as_mut()?;
        let entry = rec.seg_copies.entry(name).or_insert((len, room));
        entry.1 = entry.1.min(room);
        Some((copy.at + start, len))
    }

    /// Such characters are stored as they are, so the segment depends on each.
    fn pin_stray_ambient(&mut self, dirty: &[(Sym, u8)]) {
        let mut stray = Vec::new();
        for (sym, _) in dirty {
            let Some(b) = self.env.peek(sym.0) else { continue };
            let held: Vec<(u32, u32)> = match self.env.amb(*sym) {
                Some(Amb::Text(holes)) => holes.iter().map(|h| (h.at, h.at + h.len)).collect(),
                _ => Vec::new(),
            };
            let text = b.meaning.as_macro().map(|m| m.replacement_text.rc());
            let toks = match &b.value {
                Value::Toks(t) => Some(t.clone()),
                _ => None,
            };
            let at = |i: usize| held.iter().any(|&(a, b)| (a..b).contains(&(i as u32)));
            stray.extend(text.iter().flat_map(|t| t.iter().enumerate().filter(|(i, _)| !at(*i)).map(|(_, t)| *t)));
            stray.extend(toks.iter().flat_map(|t| t.iter().copied()));
        }
        for frame in self.input.iter() {
            match frame {
                Frame::Tokens { toks, pos, .. } => stray.extend(toks.iter().skip(*pos).copied()),
                Frame::Returned(t) => stray.extend(t.iter().copied()),
                _ => {}
            }
        }
        stray.retain(|t| t.span.tag().is_some());
        if !stray.is_empty() {
            self.ambient_pin(&[stray]);
        }
    }

    fn adopt_amb(&mut self, name: Sym, amb: Amb) {
        self.env.set_amb(name, amb, true);
    }

    pub(crate) fn keep_holes(&mut self, name: Sym, holes: &[crate::engine::env::Hole], plain: bool) {
        use crate::engine::env::Amb;
        if holes.is_empty() {
            return;
        }
        let amb = Amb::Text(holes.to_vec());
        let text = self.env.peek(name.0).and_then(|b| b.meaning.as_macro()).map(|m| m.replacement_text.rc());
        let leaf = |sym: Sym| self.env.peek(sym.0).and_then(|b| b.value.as_int());
        let stands = |hole: &crate::engine::env::Hole| -> Option<bool> {
            let found = text.as_ref()?.get(hole.at as usize..(hole.at + hole.len) as usize)?;
            let source =
                |sym: Sym| self.env.peek(sym.0).and_then(|b| b.meaning.as_macro()).map(|m| m.replacement_text.rc());
            Some(
                print(&hole.src, &leaf, &source, found.first()?.span)?
                    .iter()
                    .map(|t| t.tok)
                    .eq(found.iter().map(|t| t.tok)),
            )
        };
        let sorted = holes.windows(2).all(|w| w[0].at + w[0].len <= w[1].at);
        let holds = plain && sorted && self.package_capture.is_some() && holes.iter().all(|h| stands(h) == Some(true));
        let last = self.package_capture.as_ref().map_or(0, |rec| rec.log.definitions.len().wrapping_sub(1));
        let defined = self
            .package_capture
            .as_ref()
            .is_some_and(|rec| rec.log.definitions.last().is_some_and(|(d, _)| d.name == name));
        self.env.set_amb(name, amb, holds && defined);
        if self.env.amb(name).is_none() {
            return;
        }
        let Some(rec) = self.package_capture.as_mut() else { return };
        rec.log.def_holes.insert(last, holes.to_vec());
    }

    pub(crate) fn note_copied(&mut self, name: Sym, at: usize, len: usize) {
        self.env.set_splice(name, at, len);
        let Some(rec) = self.package_capture.as_mut() else { return };
        let last = rec.log.definitions.len().wrapping_sub(1);
        if rec.log.definitions.last().is_some_and(|(d, _)| d.name == name) {
            rec.log.def_splices.insert(last, (at, len));
        }
    }

    pub(crate) fn note_call_finished(&mut self, sym: Sym, span: Span) {
        if let Some(rec) = self.package_capture.as_mut()
            && rec.seg_call == Some((sym, span))
        {
            rec.seg_call_finished = true;
        }
    }

    pub(crate) fn link_reads(&mut self, from: NodeId, name: Sym, defs: &[Made]) {
        self.link_edges(from, name, defs, EdgeKind::READS);
    }

    pub(crate) fn link_mentions(&mut self, from: NodeId, name: Sym, defs: &[Made]) {
        self.link_edges(from, name, defs, EdgeKind(EdgeKind::READS.0 | EdgeKind::MENTION.0));
    }

    pub(crate) fn link_edges(&mut self, from: NodeId, name: Sym, defs: &[Made], kind: EdgeKind) {
        let linked = self.package_capture.is_some() && !self.env.meaning_written(name);
        if linked {
            self.out.graph.begin_link(from, name, kind);
        }
        self.out.graph.link(from, name, defs, kind, self.env.stamp_of(name));
        if linked {
            self.out.graph.end_link();
        }
    }

    /// The read has already counted the token a replay counts again.
    pub(super) fn checkpoint_at_end(&mut self) {
        let Some(rec) = self.package_capture.as_ref() else { return };
        if !self.file_on_top(rec.frame) || rec.log.spoiled.is_some() {
            return;
        }
        let Some(Frame::File { mouth, .. }) = self.input.last() else { return };
        if mouth.file != rec.file {
            return;
        }
        let Some(mark) = mouth.line_mark().filter(|m| m.ended) else { return };
        if self.holds_list(rec) || !self.at_rest(rec.frame + 1, &rec.rest) {
            if self.cfg.verbose >= 3 {
                let (list, now) = (self.holds_list(rec), self.rest_state(rec.frame + 1, rec.rest.own, &mouth.readings));
                crate::util::progress::note!(
                    "satex: {} ends not at rest: a list held: {list}, {now:?}, begun as {:?}",
                    rec.name,
                    rec.rest
                );
            }
            return;
        }
        self.out.steps -= 1;
        self.checkpoint(mark);
        self.out.steps += 1;
    }

    pub(super) fn note_row(&mut self, i: usize) {
        let count = self.out.facts.diagnostics[i].count;
        let Some(rec) = self.package_capture.as_mut() else { return };
        if i < rec.marks.diagnostics && rec.log.rows_seen.insert(i) {
            rec.log.rows.push((i, count));
        }
    }

    pub(super) fn note_recent_site(&self, key: (Span, Sym), progress: u64) {
        let Some(rec) = self.package_capture.as_ref() else { return };
        let begun = progress == rec.progress && self.expansion_sites.get(&key).is_some_and(|s| s.progress == progress);
        if begun {
            self.recent_sites_used.set(self.recent_sites_used.get() + 1);
        }
    }

    /// `made` is the segment's own first use, which an earlier package's use of the same line is not.
    fn note_replayed_site(
        &mut self,
        key: (Span, Sym),
        mode: crate::engine::mode::Modes,
        cds: &[ControlDep],
        made: Option<&Expansion>,
        ahead: bool,
    ) {
        let Some(rec) = self.package_capture.as_ref() else { return };
        if let Some(site) = self.expansion_sites.get(&key)
            && site.fact() < rec.expansions_start
            && !rec.log.touched.contains_key(&key)
        {
            let met = &self.out.facts.expansions[site.fact()];
            let (fact, count) = (Expansion { count: 0, ..made.unwrap_or(met).clone() }, met.count);
            if let Some(rec) = self.package_capture.as_mut() {
                rec.log.touched.insert(key, (fact, count));
            }
        }
        self.note_site(key.0, key.1, mode, Some((cds, ahead)));
    }

    pub(super) fn note_site(
        &mut self,
        span: Span,
        name: Sym,
        mode: crate::engine::mode::Modes,
        replayed: Option<(&[ControlDep], bool)>,
    ) -> bool {
        let Some(rec) = self.package_capture.as_mut() else { return false };
        let (cds, ahead) = replayed.unwrap_or_else(|| (&self.cds, !self.env.meaning_written(name)));
        match rec.log.site_modes.entry((span, name)) {
            std::collections::hash_map::Entry::Occupied(mut met) => {
                let (modes, all, _) = met.get_mut();
                *modes = modes.union(mode);
                crate::analysis::facts::keep_common(all, cds);
                return false;
            }
            std::collections::hash_map::Entry::Vacant(met) => _ = met.insert((mode, cds.to_vec(), ahead)),
        }
        let met = self.expansion_sites.get(&(span, name)).map(|site| &self.out.facts.expansions[site.fact()]);
        let (count, also) = met.map_or_else(Default::default, |row| (row.count, row.also().to_vec()));
        rec.log.sites.push(((span, name), count, also));
        true
    }

    pub(crate) fn note_sized(&mut self, path: &str) {
        self.note_opened(&format!("{path}{ONLY_SIZE}"));
    }

    pub(crate) fn note_dated(&mut self, path: &str) {
        self.note_opened(&format!("{path}{ONLY_DATE}"));
    }

    pub(crate) fn note_opened(&mut self, path: &str) {
        if let Some(rec) = self.package_capture.as_mut() {
            rec.log.opened.push(path.to_string());
        }
    }

    pub(crate) fn note_identification(&mut self, load: usize, provided: Option<String>) {
        if let Some(rec) = self.package_capture.as_mut() {
            rec.log.identifications.push((load, provided));
        }
    }

    pub(crate) fn note_register_origin(&mut self, kind: RegKind, index: u16) {
        let Some(rec) = self.package_capture.as_ref() else { return };
        if index == crate::engine::tex::UNNUMBERED {
            return;
        }
        let noting = self.env.stop_noting();
        let mut holders: Vec<u8> = Vec::new();
        for (counter, before) in &rec.before.counters {
            if !allocates(*counter).contains(&kind) {
                continue;
            }
            let now = self.register_sym_peek(i64::from(*counter)).and_then(|sym| self.env.slot_value(sym));
            if now == Some(i64::from(index)) && now != *before {
                holders.push(*counter);
            }
        }
        self.env.resume_noting(noting);
        if holders.len() > 1
            && let Some(primary) = holders.iter().copied().find(|c| allocates(*c).first() == Some(&kind))
        {
            holders = vec![primary];
        }
        if let &[counter] = &holders[..] {
            if let Some(rec) = self.package_capture.as_mut() {
                rec.log.origins.push(((kind, index), counter));
            }
            let storage = self.register_sym(kind, i64::from(index));
            self.env.mark_written(storage, u8::MAX);
        }
    }

    pub(crate) fn note_csname(&mut self, span: Span, role: CsnameRole) {
        if let Some(rec) = &mut self.package_capture
            && rec.log.csname_spans.insert(span)
        {
            rec.log.csnames.push((span, role));
        }
        self.out.facts.csnames.entry(span).or_insert(role);
    }

    pub(crate) fn raise_once(&mut self, row: RaisedError) {
        let Some(at) = self.out.facts.raised.iter().position(|known| known.same(&row)) else {
            return self.out.facts.raised.push(row);
        };
        if let Some(rec) = self.package_capture.as_mut()
            && at < rec.before.raised
            && !rec.log.repeated.iter().any(|known| known.same(&row))
        {
            rec.log.repeated.push(row);
        }
    }

    /// No segment replays this, so the load is stored up to its last checkpoint.
    pub(crate) fn spoil_recording(&mut self, why: &'static str) {
        if let Some(rec) = self.package_capture.as_mut() {
            rec.log.spoiled.get_or_insert(why);
        }
    }

    fn checkpoint(&mut self, mark: LineMark) {
        if self.pressure > 0 {
            return self.spoil_recording(DEGRADED);
        }
        // No replay can pop an outer `\if` and push another in its place.
        let outer = self.package_capture.as_ref().map(|rec| rec.conds.clone()).unwrap_or_default();
        if !Rc::ptr_eq(&outer, &self.conds) && !self.conds.iter().take(outer.len()).eq(outer.iter()) {
            return self.spoil_recording("it closed a conditional open around it");
        }
        if matches!(self.input.last(), Some(Frame::File { mouth, .. }) if mouth.position().0 < mark.line)
            && let Some(Frame::File { mouth, .. }) = self.input.last_mut()
        {
            Rc::make_mut(mouth).note_partial_line();
        }
        self.note_pending_lines();
        let bridged = self.package_capture.as_ref().is_some_and(|rec| {
            rec.log.children.len() > rec.marks.children || rec.until.is_some_and(|line| mark.line >= line)
        });
        // Reading what the segment wrote to store it is no use of it.
        let noting = self.env.touched.noting(false);
        let node = self.encode_segment(mark);
        self.env.touched.noting(noting);
        if node.is_some() {
            self.clock_told();
        }
        let Some(mut node) = node else {
            return self.spoil_recording("a segment could not be written");
        };
        let Some(rec) = self.package_capture.as_mut() else { return };
        rec.last_line = mark.line;
        node.resume = rec.resume.filter(|_| rec.chain.is_empty());
        rec.chain.push(node);
        if bridged && !mark.ended {
            self.suspend_recording();
            return self.maybe_resume();
        }
        self.start_segment();
    }

    /// Building the kernel cache does not count: a cut there would repeat in every run.
    pub(crate) fn clocked(&self) -> std::time::Duration {
        let loads = self.suspended.iter().map(|s| (s.kind, s.started));
        let mut loads = loads.chain(self.package_capture.as_ref().map(|r| (r.kind, r.started)));
        let building = loads.find(|(kind, _)| *kind != LoadKind::Input).map(|(_, at)| at.elapsed());
        let built = self.out.caching + building.unwrap_or_default();
        match self.building_kernel {
            true => Default::default(),
            false => counted(self.started.elapsed(), built, self.cfg.limits.seconds),
        }
    }

    pub(super) fn finish_recording(&mut self, suspend: bool) -> Option<(Option<u32>, Option<u64>)> {
        let rec = self.package_capture.take()?;
        if let Some(follows) = &mut self.rehearsal {
            follows.stored |= follows.parent == rec.file;
        }
        // Outside `limits.seconds`, and counted once, when the outermost load's recording ends.
        if !suspend && self.suspended.is_empty() {
            self.out.caching += rec.started.elapsed();
        }
        self.env.end_tracking();
        self.out.interner.record_touches(false);
        self.out.graph.record_touches(false);
        self.out.graph.record_log(false);
        self.out.calls.record(false);
        self.out.observed.record(false);
        if let Some(why) = rec.log.spoiled
            && self.cfg.verbose >= 1
        {
            crate::util::progress::note!("satex: {} is recorded only up to line {}: {why}", rec.name, rec.last_line);
        }
        let again = suspend && rec.until.is_some();
        let total = self.out.steps - rec.read_from;
        if rec.chain.is_empty() {
            let cache = rec.cache.display().to_string();
            let stale = self.stale_noted(&rec.name, &cache);
            if rec.served > 0 && !stale && !again {
                let state = format!("{} {PARTLY}", rec.served * 100 / (rec.served + total).max(1));
                self.out.package_caches.push((rec.name.clone(), rec.cache.display().to_string(), state));
            }
            if rec.served == 0 && !suspend {
                let why = rec.log.spoiled.unwrap_or("no line of it was at rest");
                self.out.package_caches.push((
                    rec.name.clone(),
                    rec.cache.display().to_string(),
                    format!("not stored: {why}"),
                ));
            }
            return Some((rec.parent, rec.parent_id));
        }
        let dir = rec.cache.parent()?;
        crate::util::private_dir(dir).ok()?;
        let wait = std::time::Duration::from_secs(self.cfg.limits.lock_seconds);
        let Some(_lock) = crate::caches::format::StoreLock::take(&rec.cache, wait) else {
            self.out.package_caches.push((
                rec.name.clone(),
                rec.cache.display().to_string(),
                "not stored: another instance is storing it".into(),
            ));
            return None;
        };
        rewrite_before_store(&rec.cache);
        let bytes = std::fs::read(&rec.cache).unwrap_or_default();
        let mut file = decode(&rec.cache, &bytes).unwrap_or(CacheFile { trees: Vec::new() });
        let counts = self.open_counts();
        let mut open: Vec<&str> =
            (0..OPENABLE.len()).filter(|&i| counts[i] == rec.open_from[i]).map(|i| OPENABLE[i]).collect();
        if self.cfg.record_arguments {
            open.push(ARGUMENTS);
        }
        let target = append_target(&mut file, &rec.root, &open, rec.parent, rec.parent_id);
        note_append(&rec.name, rec.parent, target.map(|t| t.0), rec.chain.len());
        let Some((tree, mut parent)) = target else {
            self.out.package_caches.push((rec.name.clone(), rec.cache.display().to_string(), REWRITTEN.into()));
            return None;
        };
        let nodes = &mut file.trees[tree].nodes;
        for mut node in rec.chain {
            node.parent = parent;
            parent = Some(nodes.len() as u32);
            nodes.push(node);
        }
        let ended = (parent, parent.map(|k| node_id(&nodes[k as usize])));
        if file.trees.iter().map(|t| t.nodes.len()).sum::<usize>() > MAX_NODES {
            file.trees.truncate(1);
        }
        let mut full = false;
        let stored = crate::caches::store(&rec.cache, |out| {
            postcard::to_io(&file, out)?;
            full = self.cfg.cache.index.background && crate::caches::format::full(&self.cfg, dir);
            if full { Err("full".into()) } else { Ok(()) }
        });
        drop(file);
        drop(bytes);
        if full {
            self.out.package_caches.push((
                rec.name.clone(),
                rec.cache.display().to_string(),
                "not stored: the cache directory holds limits.cache_size".into(),
            ));
            return None;
        }
        stored.ok()?;
        crate::caches::format::touch(&rec.cache);
        if !again {
            crate::util::progress::package(&rec.cache, &rec.name, Some(rec.started.elapsed()));
        }
        if !suspend && self.cfg.verbose >= 1 {
            crate::util::progress::done(&format!("cached {}", rec.label), rec.started.elapsed());
        }
        crate::caches::format::stored(dir);
        let cache_text = rec.cache.display().to_string();
        let state = match rec.served {
            0 => "stored".to_string(),
            served => {
                let why = match self.out.package_caches.last() {
                    Some((name, cache, why)) if *name == rec.name && *cache == cache_text && why.starts_with(STALE) => {
                        let why = format!(" ({})", why.trim_start_matches(STALE));
                        self.out.package_caches.pop();
                        why
                    }
                    _ => String::new(),
                };
                format!("{} % cached{why}, rest stored", served * 100 / (served + total).max(1))
            }
        };
        if !again {
            self.out.package_caches.push((rec.name.clone(), cache_text, state));
        }
        Some(ended)
    }

    fn encode_segment(&mut self, mark: LineMark) -> Option<Node<'static>> {
        let touched = self.watch_flush();
        let roots = self.cache_roots();
        let dirty = self.env.take_dirty();
        self.pin_stray_ambient(&dirty);
        let mut reads = self.env.take_read_marks();
        if let Some(rec) = self.package_capture.as_mut() {
            rec.seg_assigned.extend(dirty.iter().map(|d| d.0));
        }
        let rec = self.package_capture.as_ref()?;
        let seg_binding = |sym: Sym| -> Option<&Binding> {
            match rec.seg_start.get(&sym) {
                Some(b) => b.as_ref(),
                None => match rec.seg_prior.get(&sym) {
                    Some(b) => b.as_ref(),
                    None => rec.before.slots.get(sym.0 as usize).and_then(|b| b.as_ref()),
                },
            }
        };
        let seg_text = |sym: Sym| seg_binding(sym).and_then(|b| crate::engine::env::copied_text(&b.meaning)).cloned();
        let whole: std::cell::RefCell<Vec<Sym>> = Default::default();
        let m = rec.marks.clone();
        // Files below that this segment only pushed onto and popped again do not matter, so it holds under any document.
        let text_of = |b: &Binding| b.meaning.as_macro().map(|m| m.replacement_text.rc());
        let stack =
            self.out.interner.lookup(FILE_STACK).and_then(|sym| Some((sym, seg_binding(sym).and_then(text_of)?)));
        let stack = stack.filter(|(sym, base)| {
            let logged = rec.log.definitions[m.definitions..].iter().filter(|(d, _)| d.name == *sym);
            let grown = |t: &[Token]| pushed(t, base).is_some();
            self.env.amb(*sym).is_none()
                && self.env.slot(*sym).and_then(text_of).is_some_and(|t| grown(&t))
                && logged.into_iter().all(|(d, _)| d.mac.as_ref().is_some_and(|mac| grown(&mac.replacement_text)))
        });
        let base_of = |sym: Sym| stack.as_ref().filter(|(s, _)| *s == sym).map(|(_, base)| base);
        let site = rec.site;
        let main = self.out.main_file;
        let before = &rec.before;
        let graph = &self.out.graph;
        let glog = graph.log()?;

        let first_new = rec.seg_vertices;
        let table: std::cell::RefCell<(HashMap<NodeId, u32>, Vec<NodeId>)> = Default::default();
        let reached_all: HashSet<NodeId> = graph.touches().iter().copied().collect();
        let vref = |id: NodeId| -> VRef {
            if (graph.stamp(id) as usize) < before.vertices
                && !reached_all.contains(&id)
                && let Some(owner) = before.def_owner().get(&id)
            {
                return VRef::Before(*owner);
            }
            let mut t = table.borrow_mut();
            if let Some(i) = t.0.get(&id) {
                return VRef::Table(*i);
            }
            let i = t.1.len() as u32;
            t.0.insert(id, i);
            t.1.push(id);
            VRef::Table(i)
        };
        let reached: Vec<(u32, Option<VRef>)> = graph.touches()[m.reached..]
            .iter()
            .zip(&graph.touch_readers()[m.reached..])
            .filter_map(|(id, reader)| match vref(*id) {
                VRef::Table(i) => Some((i, reader.map(vref))),
                VRef::Before(_) => None,
            })
            .collect();
        let logged = &glog.edges[m.edges..];
        let mut edges: Vec<CachedEdge> = Vec::with_capacity(logged.len());
        let mut links = glog.links[m.links..].iter().peekable();
        let (from_last, reader_last) = (std::cell::Cell::new(None), std::cell::Cell::new(None));
        let again = |last: &std::cell::Cell<Option<(NodeId, VRef)>>, id: NodeId| match last.get() {
            Some((known, at)) if known == id => at,
            _ => {
                let at = vref(id);
                last.set(Some((id, at)));
                at
            }
        };
        for (i, (from, to, kind, reader)) in logged.iter().enumerate() {
            while let Some((_, lfrom, name, lreader, lkind)) = links.next_if(|(at, ..)| *at <= m.edges + i) {
                edges.push((vref(*lfrom), VRef::Before(*name), lkind.0, lreader.map(vref)));
            }
            let to_ref = vref(*to);
            if *kind == EdgeKind::SIDE_EFFECT_ON_CALL
                && logged.get(i + 1).is_some_and(|(next_from, _, k, next_reader)| {
                    k.intersects(EdgeKind::READS) && next_reader.unwrap_or(*next_from) == *from
                })
            {
                continue;
            }
            edges.push((again(&from_last, *from), to_ref, kind.0, reader.map(|r| again(&reader_last, r))));
        }
        for (_, lfrom, name, lreader, lkind) in links {
            edges.push((vref(*lfrom), VRef::Before(*name), lkind.0, lreader.map(vref)));
        }
        dedup_edges(&mut edges);
        let extents: Vec<(Span, u32)> =
            glog.extents[m.extents..].iter().map(|(s, l)| (span_out(*s, site), *l)).collect();
        let calls = self.out.calls.recorded()[m.calls..].to_vec();
        let observed = self.out.observed.recorded()[m.observed..].to_vec();

        let counters: Vec<(u8, Sym, Option<i64>)> = before
            .counters
            .iter()
            .filter_map(|(c, v)| Some((*c, self.register_sym_peek(i64::from(*c))?, *v)))
            .collect();
        let mut moved: Vec<(u8, i64, i64, Vec<VRef>)> = Vec::new();
        for (counter, sym, from) in &counters {
            let binding = self.env.slot(*sym);
            let now = binding.and_then(|b| b.value.as_int());
            if now == *from {
                continue;
            }
            let (Some(from), Some(now)) = (*from, now) else { return None };
            let defs = binding.map(|b| b.defs.iter().map(|d| vref(d.site)).collect()).unwrap_or_default();
            moved.push((*counter, from, now, defs));
        }
        let moved_syms: HashSet<Sym> =
            counters.iter().filter(|(c, ..)| moved.iter().any(|(m, ..)| m == c)).map(|(_, s, _)| *s).collect();
        // A global write before a local one is what the group's end restores, so both replay alike.
        let depth = rec.rest.depth;
        let local = |sym: Sym, b: &Binding| if depth > 0 { self.env.level_of(sym.0) != 0 } else { !b.global };
        let edited_text = |mac: &MacroDef, name: Sym, below: Option<&[Token]>| {
            if let Some(base) = below {
                return Some((with_body(mac, |t| Some(pushed(t, base)?.into()))?, PUSHED));
            }
            let base = seg_binding(name)?.meaning.as_macro()?.replacement_text.rc();
            let (head, tail) = edit_of(&mac.replacement_text, &base)?;
            let middle = with_body(mac, |t| Some(t[head..t.len() - tail].iter().copied().collect()))?;
            Some((middle, (head as u32, tail as u32, self.text_digest(&base))))
        };
        let sites = |sym: Sym, b: &Binding, bits: u8| {
            let own = before.slots.get(sym.0 as usize).and_then(|b| b.as_ref()).map(|b| &b.defs);
            let known = |d: &NodeId| (graph.stamp(*d) as usize) < before.vertices && !reached_all.contains(d);
            let mut defs: Vec<VRef> = (b.defs.iter().map(|d| d.site))
                .map(|d| match own {
                    Some(own) if own.iter().any(|o| o.site == d) && known(&d) => VRef::Before(sym),
                    _ => vref(d),
                })
                .collect();
            defs.dedup();
            let bare = own.is_none_or(|own| own.is_empty())
                && bits & MEANING == 0
                && !self.env.written_part(sym, ReadKind::Meaning);
            if defs.is_empty() && bare {
                defs.push(VRef::Before(sym));
            }
            defs
        };
        let bindings: Vec<(Sym, Option<CachedBinding>, u8)> = dirty
            .iter()
            .filter(|(sym, bits)| *bits != 0 && !moved_syms.contains(sym))
            .flat_map(|(sym, bits)| {
                let amb = self.env.amb(*sym);
                let below = base_of(*sym);
                let spliced = self.env.slot(*sym).filter(|_| amb.is_none() && below.is_none()).and_then(|b| {
                    let (at, len) = self.env.splice(*sym)?;
                    let orig = seg_text(*sym)?;
                    Some((with_text(&b.meaning, |text| cut(text, at, len, &orig))?, at as u32))
                });
                if spliced.is_none() && below.is_none() && self.env.carries(*sym) {
                    whole.borrow_mut().push(*sym);
                }
                let edited = self.env.slot(*sym).filter(|_| spliced.is_none() && amb.is_none()).and_then(|b| {
                    let (mac, edit) = edited_text(b.meaning.as_macro()?, *sym, below.map(|b| &b[..]))?;
                    Some((Meaning::Macro(mac), edit))
                });
                let b = self.env.slot(*sym).map(|b| CachedBinding {
                    splice: spliced.as_ref().map(|(_, at)| *at),
                    edit: edited.as_ref().map(|(_, e)| *e),
                    may: b.may.as_ref().map(|may| may.to_vec()),
                    meaning: match (&spliced, &edited) {
                        (Some((m, _)), _) | (None, Some((m, _))) => m.clone(),
                        _ => b.meaning.clone(),
                    },
                    value: b.value.clone(),
                    defs: sites(*sym, b, *bits),
                    certain: b.certain,
                    global: b.global,
                    local: local(*sym, b),
                    amb: amb.clone(),
                });
                let saved =
                    (depth > 0 && self.env.level_of(sym.0) != 0).then(|| self.env.saved_global(sym.0)).flatten();
                let under = saved.filter(|(_, at)| *at > before.assignments).map(|(b, _)| {
                    if self.env.carries(*sym) {
                        whole.borrow_mut().push(*sym);
                    }
                    let b = CachedBinding {
                        defs: sites(*sym, &b, *bits),
                        meaning: b.meaning,
                        value: b.value,
                        certain: b.certain,
                        global: b.global,
                        local: false,
                        splice: None,
                        edit: None,
                        may: b.may.map(|may| may.to_vec()),
                        amb: None,
                    };
                    (*sym, Some(b), *bits)
                });
                under.into_iter().chain([(*sym, b, *bits)])
            })
            .collect();

        let cds = |cds: &[ControlDep]| -> Vec<(VRef, u32)> { cds.iter().map(|cd| (vref(cd.on), cd.arm)).collect() };
        let definitions: Vec<CachedDefinition> = rec.log.definitions[m.definitions..]
            .iter()
            .enumerate()
            .map(|(i, (d, relative))| {
                let holes = rec.log.def_holes.get(&(m.definitions + i)).cloned().unwrap_or_default();
                let below = base_of(d.name).filter(|_| holes.is_empty());
                let splice =
                    rec.log.def_splices.get(&(m.definitions + i)).filter(|_| holes.is_empty() && below.is_none());
                let spliced = splice.and_then(|&(at, len)| {
                    let orig = seg_text(d.name)?;
                    let mac = with_body(d.mac.as_ref()?, |text| cut(text, at, len, &orig))?;
                    Some((mac, at as u32))
                });
                if spliced.is_none() && splice.is_some() {
                    whole.borrow_mut().push(d.name);
                }
                let edited = d
                    .mac
                    .as_ref()
                    .filter(|_| spliced.is_none() && holes.is_empty())
                    .and_then(|mac| edited_text(mac, d.name, below.map(|b| &b[..])));
                (d, relative, spliced, edited, holes)
            })
            .map(|(d, relative, spliced, edited, holes)| CachedDefinition {
                splice: spliced.as_ref().map(|(_, at)| *at),
                edit: edited.as_ref().map(|(_, e)| *e),
                holes,
                relative: *relative,
                name: d.name,
                by: d.by,
                tag: d.tag.to_string(),
                subject: d.subject,
                mode: d.mode,
                span: span_out(d.span, site),
                key: span_out(d.key, site),
                call: d.call.map(|at| span_out(at, site)),
                wrote: d.wrote,
                package: d.package,
                node: vref(d.node),
                mac: match (spliced, edited) {
                    (Some((mac, _)), _) | (None, Some((mac, _))) => Some(mac),
                    _ => d.mac.clone(),
                },
                depth: d.depth,
                global: d.global,
                redefines: d.redefines,
                certain: d.certain,
                cds: cds(&d.cds),
                context: d.context.to_vec(),
                via: d.via,
                own: (d.spelled, d.stated),
            })
            .collect();
        let cached_meaning = |meaning: MeaningKind, ahead: bool| match meaning {
            MeaningKind::Primitive => (0, None),
            MeaningKind::Macro(_) if ahead => (8, None),
            MeaningKind::Macro(id) => (1, Some(vref(id))),
            MeaningKind::Register => (2, None),
            MeaningKind::Char => (3, None),
            MeaningKind::Undefined => (4, None),
            MeaningKind::Unknown => (5, None),
            MeaningKind::UndefinedApproximated => (6, None),
            MeaningKind::UndefinedOnArm => (7, None),
        };
        let definitions = merge_sites(definitions);
        let now = self.site_progress();
        let mut expansions = Vec::new();
        let mut made: Vec<(usize, usize)> = Vec::new();
        for (key, count, base) in &rec.log.sites {
            let Some(site_state) = self.expansion_sites.get(key) else { continue };
            let current = &self.out.facts.expansions[site_state.fact()];
            if made.last().is_none_or(|&(row, _)| row < site_state.fact()) {
                made.push((site_state.fact(), expansions.len()));
            }
            let (mode, all, ahead) = rec.log.site_modes.get(key).cloned().unwrap_or_default();
            let template = match rec.log.touched.get(key) {
                Some((fact, _)) => fact,
                None => current,
            };
            let first = !rec.log.first_seen.contains(key);
            let fact = first.then(|| CachedFact {
                package: template.package,
                node: template.node.map(vref),
                meaning: cached_meaning(template.meaning, ahead),
                within: template.within,
                arguments: template.arguments.clone(),
                depth: template.depth,
                tokenized: template.tokenized,
            });
            let also = (current.also().iter())
                .map(|&(m, n)| {
                    (
                        cached_meaning(m, false),
                        n.saturating_sub(base.iter().find(|b| b.0.same_kind(m)).map_or(0, |b| b.1)),
                    )
                })
                .filter(|a| a.1 > 0)
                .collect();
            expansions.push(CachedExpansion {
                also,
                name: key.1,
                span: span_out(key.0, site),
                fact,
                count: current.count.saturating_sub(*count),
                mode,
                cds: cds(if first && template.meaning.undefined() { &template.cds } else { &all }),
                repeats: site_state.repeats,
                current: site_state.progress == now,
            });
        }
        let occurrences: Vec<CachedOccurrence> = self
            .out
            .facts
            .occurrences
            .iter_from(m.occurrences)
            .map(|o| CachedOccurrence {
                kind: o.kind,
                key: o.key.clone(),
                detail: o.detail.clone(),
                span: span_out(o.span, site),
                package: o.package,
                node: vref(o.node),
                section: o.section.as_deref().map(str::to_string),
                certain: o.certain,
                expanded: o.expanded.map(|s| span_out(s, site)),
                call: o.call.map(|(c, s)| (c, span_out(s, site))),
                site: o.site.map(|(c, s)| (c, span_out(s, site))),
                written: o.written.iter().map(|s| span_out(*s, site)).collect(),
                typed: o.typed.iter().map(|&(a, b, s)| (a, b, span_out(s, site))).collect(),
                arg: o.arg.map(|(a, b)| (span_out(a, site), span_out(b, site))),
                draws: o.draws,
                number: o.number.clone(),
                possible: o.possible,
            })
            .collect();
        let colors: Vec<CachedColorDef> = self
            .out
            .facts
            .colors
            .iter_from(m.colors)
            .map(|c| CachedColorDef {
                name: c.name.clone(),
                alias: c.alias,
                value: c.value.clone(),
                declared: c.declared.clone(),
                spec_span: c.spec_span.map(|s| span_out(s, site)),
                span: span_out(c.span, site),
                via: c.via,
                package: c.package,
                certain: c.certain,
            })
            .collect();
        let color_uses: Vec<CachedColorUse> = self
            .out
            .facts
            .color_uses
            .iter_from(m.color_uses)
            .map(|u| CachedColorUse {
                name: u.name.clone(),
                role: role_out(u.role),
                defined: u.defined,
                span: span_out(u.span, site),
                call: u.call.map(|c| span_out(c, site)),
                via: u.via,
                package: u.package,
                certain: u.certain,
            })
            .collect();
        let color_stack: Vec<CachedColorStack> = self.out.facts.color_stack
            [m.color_stack.min(self.out.facts.color_stack.len())..]
            .iter()
            .map(|e| (e.stack, index_of(&STACK_OPS, &e.op), span_out(e.span, site), e.certain))
            .collect();
        let gap_of: HashMap<usize, (Code, Sym)> =
            rec.log.gaps_new[m.gaps_new..].iter().map(|(code, sym, at)| (*at, (*code, *sym))).collect();
        let diagnostics = rec
            .log
            .rows
            .iter()
            .copied()
            .chain((m.diagnostics..self.out.facts.diagnostics.len()).map(|i| (i, 0)))
            .filter_map(|(i, then)| {
                let d = &self.out.facts.diagnostics[i];
                (d.count > then).then(|| {
                    (
                        index_of(&SEVERITIES, &d.severity),
                        d.code,
                        d.message.clone(),
                        span_out(d.span, site),
                        gap_of.get(&i).map(|(code, sym)| (*code, *sym)),
                        d.count - then,
                        self.diag_live.get(i).is_none_or(|&n| n > 0),
                        (
                            d.after.saturating_sub(m.occurrences) as u32,
                            made.get(made.partition_point(|&(row, _)| row < d.uses)).map_or(expansions.len(), |m| m.1)
                                as u32,
                        ),
                    )
                })
            })
            .collect();
        let loads = self.out.facts.loads[m.loads..]
            .iter()
            .map(|l| {
                let case_mismatch_on_disk = match l.status {
                    LoadStatus::CaseMismatch { on_disk } => Some(on_disk),
                    _ => None,
                };
                CachedLoad {
                    name: l.name.clone(),
                    kind: l.kind,
                    options: l.options.clone(),
                    span: span_out(l.span, site),
                    by: l.by,
                    path: l.path.as_ref().map(|p| roots.encode(p)),
                    status: status_index(&l.status),
                    required: l.required.clone(),
                    provided: l.provided.clone(),
                    depth: l.depth,
                    certain: l.certain,
                    case_mismatch_on_disk,
                    call: l.call.map(|at| span_out(at, site)),
                }
            })
            .collect();
        let identifications = rec.log.identifications[m.identifications..]
            .iter()
            .map(|(load, provided)| (*load as i64 - before.loads as i64, provided.clone()))
            .collect();
        let now = self.lists();
        let streams = now.streams.clone();
        let mut lists = now.changed_since(&before.lists);
        // Stored even if unchanged, so that a replay over another stream state sets it the same.
        let set: Vec<i64> = (self.streams_written_since(rec.stream_writes_from))
            .filter(|n| lists.streams.binary_search_by_key(n, |e| e.0).is_err())
            .collect();
        lists.streams.extend(set.into_iter().map(|n| (n, streams.iter().find(|e| e.0 == n).and_then(|e| e.1.clone()))));
        lists.streams.sort_by_key(|e| e.0);
        if lists.held.is_none() {
            self.note_held_writes();
        }
        let lists = (rec.lists.as_ref() != Some(&lists)).then_some(lists);
        let identifying = self.identifying.map(|i| i as i64 - before.loads as i64);
        let looks = self.list_looks();
        let looked = |(modes, list, tail): super::ListsState| {
            let [of_list, of_tail] = [0, 1].map(|i| looks[i] != rec.seg_looks[i]);
            let state = (modes, list.filter(|_| of_list), tail.filter(|_| of_tail));
            self.page_apart(state).unwrap_or((state, None))
        };
        let (began, ends) = (looked(rec.before.builder), looked(self.lists_state()));
        let (builder, pages) = ((began.0, ends.0), (began.1, ends.1));
        let scalars = Scalars {
            steps: self.out.steps - before.steps,
            forks: self.out.forks - before.forks,
            progress: self.source_progress - before.progress,
            assignments: self.env.assignments - before.assignments,
            recent: self.env.recent(),
            after_assignment: self.after_assignment,
            last_file: self.last_file.map(|f| Span::new(f, 0, 0)),
            file_call: self.file_call.map(|(sym, span)| (sym, span_out(span, site))),
            identifying,
            call_shape: self
                .call_shape
                .as_deref()
                .cloned()
                .filter(|(sym, span, ..)| rec.seg_call != Some((*sym, *span)))
                .map(|(sym, span, shape, depth)| {
                    (sym, span_out(span, site), shape, depth.wrapping_sub(self.within.len()))
                }),
            finished_call: rec.seg_call_finished,
            reader: self.out.graph.reader.is_some(),
            reader_vertex: self.out.graph.reader.filter(|r| Some(*r) != rec.before.reader).map(vref),
            limits: self
                .out
                .limits
                .iter()
                .filter_map(|hit| {
                    let was = rec.before.limits.iter().find(|h| h.key == hit.key).map_or(0, |h| h.count);
                    (hit.count > was).then(|| LimitHit {
                        count: hit.count - was,
                        at: span_out(hit.at, site),
                        ..hit.clone()
                    })
                })
                .collect(),
            last_named_cs: self.last_named_cs,
            builder,
            pages,
            names: self.names_out(&rec.before, site),
            errors: self.tex_errors,
            page: (
                self.pages - before.page.0,
                self.lines_read - before.page.1,
                self.doc_mark.checked_sub(before.assignments),
            ),
            recent_file_spans: {
                let before = &rec.before.recent_file_spans;
                let kept = (0..=before.len())
                    .find(|e| self.recent_file_spans.starts_with(&before[*e..]))
                    .map_or(0, |e| before.len() - e);
                self.recent_file_spans[kept.min(self.recent_file_spans.len())..]
                    .iter()
                    .map(|s| span_out(*s, site))
                    .collect()
            },
        };
        let mut vertices = Vec::new();
        let mut i = 0;
        while i < table.borrow().1.len() {
            let id = table.borrow().1[i];
            let v = &graph.vertices[id.index()];
            vertices.push(CachedVertex {
                tag: index_of(&TAGS, &v.tag),
                name: v.name,
                key: v.key,
                new: graph.stamp(id) >= first_new.0,
                reader: before.reader == Some(id),
                span: span_out(v.span, site),
                cds: cds(&v.cds),
                within: graph.reached_within(id).map(vref),
            });
            i += 1;
        }
        let ended = self.out.facts.touched[m.touched..].iter();
        let ended = ended.map(|(file, t)| (Span { file: *file, line: 0, col: 0 }, t.clone())).collect();
        let mut effect = Effect {
            names: self.out.interner.touches()[m.names..].to_vec(),
            files: self.out.files[m.files..]
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    (
                        roots.encode(&f.path),
                        f.kind,
                        self.out.entry.get(m.files + i).copied().flatten().map(|s| span_out(s, site)),
                    )
                })
                .collect(),
            vertices,
            reached,
            edges,
            extents,
            calls,
            observed,
            bindings,
            moved,
            origins: rec.log.origins[m.origins..].to_vec(),
            definitions,
            expansions,
            loads,
            identifications,
            occurrences,
            colors,
            color_uses,
            color_stack,
            facts: self.facts_added(&before.facts, &m, site)?,
            diagnostics,
            metadata: metadata_changes(&m.metadata, &self.out.metadata),
            name_reads: match rec.kind {
                LoadKind::Input => Vec::new(),
                _ => self.name_reads.list.iter_from(m.name_reads).map(|r| r.name()).collect(),
            },
            left: (rec.kind == LoadKind::Input).then(|| {
                let (mut left, mut refs) = (crate::analysis::observe::Left::since(self, m.left), Vec::new());
                left.map_nodes(|node| {
                    refs.push(vref(node));
                    Some(NodeId::at(refs.len() - 1))
                });
                (left, refs)
            }),
            csnames: rec.log.csnames[m.csnames..]
                .iter()
                .map(|(span, role)| {
                    let (kind, global, expand) = role_out(*role);
                    (span_out(*span, site), kind, global, expand)
                })
                .collect(),
            shapes: rec.log.shapes[m.shapes..].to_vec(),
            gaps: rec.log.gaps_new[m.gaps_new..].iter().map(|(code, sym, _)| (*code, *sym)).collect(),
            scalars,
            lists: lists.clone(),
            carried: self.carried.delta(&before.carried),
            children: rec.log.children[m.children..].to_vec(),
            touched: (touched, ended),
            lua: crate::plugins::lua::run::since(self, m.lua)?.map(|runs| {
                let told = runs.iter().any(|run| run.names(&self.base.to_string_lossy()));
                (LuaHome { trees: self.trees(), folder: told.then(|| self.base.clone()) }, runs)
            }),
        };

        for sym in whole.into_inner() {
            match reads.iter_mut().find(|(s, _)| *s == sym) {
                Some((_, bits)) => *bits |= MEANING,
                None => reads.push((sym, MEANING)),
            }
        }
        let key = |(sym, bits): (Sym, u8)| (sym, if base_of(sym).is_some() { bits & !MEANING } else { bits });
        let reads: Vec<(Sym, u8)> =
            reads.into_iter().filter(|(sym, _)| !moved_syms.contains(sym)).map(key).filter(|r| r.1 != 0).collect();
        let mut copies: Vec<(Sym, u32, i64)> =
            rec.seg_copies.iter().map(|(sym, (len, room))| (*sym, *len as u32, *room)).collect();
        copies.sort_by_key(|(sym, ..)| *sym);
        let (mut mode, mut ranks) = (hash_mode(self, true), Vec::new());
        let mut read_bindings: Vec<(Sym, u8, u64)> = Vec::with_capacity(reads.len());
        for (sym, bits) in &reads {
            let before_binding = seg_binding(*sym);
            let alias = before.aliases.get(sym).map(|a| self.out.interner.name(*a).to_string());
            // A name absent at the start would key on this run alone, so names the analysis makes are written where made.
            debug_assert!(
                before_binding.is_some()
                    || !self.out.interner.name(*sym).starts_with('\u{2}')
                    || self.out.interner.is_register(*sym),
                "key on a name this load made unwritten: {}",
                self.out.interner.cs(*sym)
            );
            let digest;
            (digest, mode) = codec::with(mode, || binding_digest(before_binding, alias.as_deref(), *bits));
            read_bindings.push((*sym, *bits, digest));
            ranked(&mode, *sym, &mut ranks);
        }
        let gaps = rec.log.gaps_seen[m.gaps_seen..]
            .iter()
            .filter(|g| rec.seg_gaps.contains(g))
            .map(|(code, sym)| (*code, *sym))
            .collect();
        let dec = |h: &Hole| h.src.expr().cloned();
        let mut flows: Vec<Rc<Expr>> = effect.definitions.iter().flat_map(|d| &d.holes).filter_map(dec).collect();
        for amb in effect.bindings.iter().filter_map(|(_, b, _)| b.as_ref()?.amb.as_ref()) {
            match amb {
                Amb::Int(expr) => flows.push(expr.clone()),
                Amb::Text(holes) => flows.extend(holes.iter().filter_map(dec)),
            }
        }
        let (guards, kept) = self.env.take_guards();
        flows.extend(kept);
        let ambs: Vec<_> =
            (effect.bindings.iter()).filter_map(|(s, b, _)| Some((*s, b.as_ref()?.amb.clone()?))).collect();
        let mut leaves: Vec<Sym> =
            flows.iter().filter_map(|e| if let Expr::Leaf(sym) = **e { Some(sym) } else { None }).collect();
        leaves.sort();
        leaves.dedup();
        flows.retain(|e| !matches!(**e, Expr::Leaf(_)));
        flows.extend(leaves.into_iter().map(|sym| Rc::new(Expr::Leaf(sym))));
        let places: Vec<Span> = ranks.iter().map(|p| p.2).collect();
        self.tell_clock(read_bindings.iter().map(|(sym, bits, _)| (*sym, *bits)), &guards);
        ambs.iter().for_each(|(sym, amb)| self.pass_clock(*sym, amb));
        let mut earlier = self.scratch.load_places.get(&rec.file).cloned().unwrap_or_default();
        earlier.retain(|(_, at)| !places.contains(at));
        let earlier = named_of(&effect, earlier)?;
        let reads = Reads { copies, bindings: read_bindings, places, earlier, gaps, guards, flows };

        let mut stamps = Vec::new();
        let mut seen = HashSet::default();
        let opened = rec.log.opened[m.opened..].iter().cloned();
        let new_files = self.out.files[m.files..].iter().map(|f| f.path.clone());
        for path in opened.chain(new_files) {
            if path.starts_with('<') || !seen.insert(path.clone()) {
                continue;
            }
            if let Some(asked) = stamp_asked(&path) {
                stamps.push((roots.encode(&path), asked));
                continue;
            }
            // The file changed while the run read it: the reads are of the old text, the hash of the new one.
            if self.read_marks.get(&path).is_some_and(|then| !then.stands(Path::new(&path))) {
                return None;
            }
            let hash = crate::caches::format::content_hash(Path::new(&path))?;
            stamps.push((roots.encode(&path), hash));
        }
        let lookups: Vec<(String, LoadKind, Option<PathBuf>)> = self
            .resolver
            .asked_since(rec.lookups)
            .map(|((name, kind), found)| {
                (name.clone(), *kind, found.as_ref().map(|f| PathBuf::from(roots.encode(&f.display().to_string()))))
            })
            .collect();
        let written = {
            let asked = rec.log.written.borrow();
            let digest = |name: &String| (name.clone(), self.written_digest(&rec.seg_outputs, name));
            asked.iter().map(digest).collect::<Vec<_>>()
        };
        let steps = self.out.steps - m.steps;

        let encoded = |effect: &Effect| {
            let (bytes, mode) = codec::with(plain(), || (postcard::to_allocvec(&reads), encode_effect(effect)));
            let Mode::Encode { sym_order, file_order, .. } = mode else { return None };
            Some((bytes, sym_order, file_order))
        };
        let (mut bytes, mut sym_order, mut file_order) = encoded(&effect)?;
        let unbound = self.unbound_digits(&sym_order, &effect);
        if !unbound.is_empty() {
            effect.bindings.extend(unbound);
            (bytes, sym_order, file_order) = encoded(&effect)?;
        }
        let (reads, effect) = bytes;
        let names = sym_order.iter().map(|i| self.out.interner.name(Sym(*i))).collect();
        let paths = file_order
            .iter()
            .map(|f| match *f {
                LOAD_SITE => SITE.to_string(),
                f if f == main => MAIN.to_string(),
                f => self.out.files.get(f as usize).map_or_else(String::new, |i| roots.encode(&i.path)),
            })
            .collect();
        let node = Node {
            parent: None,
            resume: None,
            end: mark,
            last: mark.ended,
            steps,
            stamps,
            lookups,
            pseudo: self.pseudo_levels(),
            names,
            paths,
            written,
            reads: Cow::Owned(reads.ok()?),
            effect: Cow::Owned(effect.ok()?),
        };
        let rec = self.package_capture.as_mut()?;
        rec.lookups = self.resolver.asked();
        rec.log.site_modes.clear();
        rec.log.conditionals = Default::default();
        rec.log.repeated.clear();
        for (key, ..) in std::mem::take(&mut rec.log.sites) {
            rec.log.first_seen.insert(key);
        }
        if lists.is_some() {
            rec.lists = lists;
        }
        hold(self.scratch.load_places.entry(rec.file).or_default(), ranks);
        Some(node)
    }
}

fn origin_of(origins: &[((RegKind, u16), u8)], kind: RegKind, index: i64) -> Option<u8> {
    origins
        .iter()
        .find(|((k, i), _)| *k == kind && i64::from(*i) == index)
        .or_else(|| origins.iter().find(|((_, i), c)| i64::from(*i) == index && allocates(*c).contains(&kind)))
        .map(|(_, c)| *c)
}

fn decode<'a>(file: &Path, bytes: &'a [u8]) -> Result<CacheFile<'a>, Option<String>> {
    if bytes.is_empty() {
        return Err(None);
    }
    let bytes = crate::caches::unsealed(file, bytes).map_err(Some)?;
    let cached: CacheFile = postcard::from_bytes(bytes).map_err(|e| Some(format!("cannot decode it: {e}")))?;
    crate::caches::format::touch(file);
    Ok(cached)
}

fn same_tokens(a: &[Token], b: &[Token]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.tok == y.tok && x.span == y.span)
}

fn cut(text: &[Token], at: usize, len: usize, orig: &[Token]) -> Option<Rc<[Token]>> {
    let slice = text.get(at..at + len)?;
    if !same_tokens(slice, orig) {
        return None;
    }
    Some(text[..at].iter().chain(&text[at + len..]).copied().collect())
}

/// A site met again keeps its first fact, certain only if every one was, lasting as the longest one, with the last text.
fn merge_sites(definitions: Vec<CachedDefinition>) -> Vec<CachedDefinition> {
    let mut at: HashMap<super::DefSite, usize> = HashMap::default();
    let mut out: Vec<CachedDefinition> = Vec::with_capacity(definitions.len());
    for d in definitions {
        let site = (d.key, d.name, d.package, super::nest_id(&d.context));
        match at.get(&site) {
            Some(&i) => {
                let first = &mut out[i];
                first.certain &= d.certain;
                (first.depth, first.global) = (first.depth.min(d.depth), first.global | d.global);
                (first.mac, first.splice, first.edit, first.holes) = (d.mac, d.splice, d.edit, d.holes);
            }
            None => {
                at.insert(site, out.len());
                out.push(d);
            }
        }
    }
    out
}

/// expl3's stack of files being read (`\__file_input_push:n`): every load pushes its file and pops it again.
const FILE_STACK: &str = "g__file_stack_seq";

const PUSHED: (u32, u32, u64) = (1, u32::MAX, 0);

fn pushed<'a>(text: &'a [Token], base: &[Token]) -> Option<&'a [Token]> {
    let held = base.get(1..)?;
    let at = text.len().checked_sub(held.len()).filter(|&at| at >= 1 && text[0].tok == base[0].tok)?;
    text[at..].iter().zip(held).all(|(x, y)| x.tok == y.tok && x.span == y.span).then(|| &text[1..at])
}

fn edit_in((head, tail, _): (u32, u32, u64), text: &[Token], base: &[Token]) -> Option<Rc<[Token]>> {
    let head = head as usize;
    let from = if tail == PUSHED.1 { head } else { base.len().checked_sub(tail as usize)? };
    Some(base.get(..head)?.iter().chain(text).chain(base.get(from..)?).copied().collect())
}

fn edit_of(text: &[Token], base: &[Token]) -> Option<(usize, usize)> {
    const WORTH: usize = 64;
    let same = |x: &Token, y: &Token| x.tok == y.tok && x.span == y.span;
    let head = text.iter().zip(base).take_while(|(x, y)| same(x, y)).count();
    let room = text.len().min(base.len()) - head;
    let tail = text.iter().rev().zip(base.iter().rev()).take(room).take_while(|(x, y)| same(x, y)).count();
    (head + tail >= WORTH).then_some((head, tail))
}

fn splice_in(text: &[Token], at: usize, orig: &[Token]) -> Option<Rc<[Token]>> {
    let head = text.get(..at)?;
    Some(head.iter().chain(orig).chain(&text[at..]).copied().collect())
}

fn fill(
    text: &[Token],
    holes: &[Hole],
    leaf: &dyn Fn(Sym) -> Option<i64>,
    source: &dyn Fn(Sym) -> Option<Rc<[Token]>>,
) -> Option<(Rc<[Token]>, Vec<Hole>)> {
    let mut out: Vec<Token> = Vec::with_capacity(text.len());
    let (mut from, mut filled) = (0, Vec::with_capacity(holes.len()));
    for hole in holes {
        let (at, end) = (hole.at as usize, (hole.at + hole.len) as usize);
        out.extend_from_slice(text.get(from..at)?);
        let span = text.get(at..end)?.first()?.span;
        let start = out.len();
        out.extend(print(&hole.src, leaf, source, span)?);
        filled.push(Hole { at: start as u32, len: (out.len() - start) as u32, src: hole.src.clone() });
        from = end;
    }
    out.extend_from_slice(text.get(from..)?);
    Some((out.into(), filled))
}

/// A space is category 10 and any other character 12, as an engine input prints it.
fn print(
    src: &Src,
    leaf: &dyn Fn(Sym) -> Option<i64>,
    source: &dyn Fn(Sym) -> Option<Rc<[Token]>>,
    span: Span,
) -> Option<Vec<Token>> {
    use crate::engine::tex::{Catcode, Tok};
    if let Src::TextOf(sym) = src {
        let first =
            span.tag()? as usize / crate::analysis::machine::AMBIENT_SPAN * crate::analysis::machine::AMBIENT_SPAN;
        let tag = |i: usize| Span { col: Span::TAG | (first + i) as u32, ..span };
        return Some(source(*sym)?.iter().enumerate().map(|(i, t)| Token::new(t.tok, tag(i))).collect());
    }
    let value = src.expr()?.eval(leaf)?;
    Some(match src {
        Src::Chr(_) => {
            let c = crate::engine::tex::char_of(value)?;
            vec![Token::new(Tok::Chr(c, if c == ' ' { Catcode::Space } else { Catcode::Other }), span)]
        }
        _ => value.to_string().chars().map(|c| Token::new(Tok::Chr(c, Catcode::Other), span)).collect(),
    })
}

fn with_text(meaning: &Meaning, f: impl FnOnce(&[Token]) -> Option<Rc<[Token]>>) -> Option<Meaning> {
    with_body(meaning.as_macro()?, f).map(Meaning::Macro)
}

fn with_body(mac: &MacroDef, f: impl FnOnce(&[Token]) -> Option<Rc<[Token]>>) -> Option<Rc<MacroDef>> {
    let mut mac = mac.clone();
    mac.replacement_text = f(&mac.replacement_text)?.into();
    Some(Rc::new(mac))
}

fn metadata_changes(before: &[Metadata], after: &[Metadata]) -> Vec<(String, String, String)> {
    let of = |list: &[Metadata], field: &str| {
        list.iter().rfind(|x| x.field == field).map(|x| (x.text.clone(), x.source.clone()))
    };
    let mut fields: Vec<&str> = before.iter().chain(after).map(|x| x.field).collect();
    fields.sort_unstable();
    fields.dedup();
    fields
        .into_iter()
        .filter_map(|field| {
            let now = of(after, field);
            (now != of(before, field)).then(|| {
                let (text, source) = now.unwrap_or_default();
                (field.to_string(), text, source)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;
    use crate::analysis::machine::{Analysis, Machine};
    use crate::project::config::Config;

    #[test]
    fn a_file_taken_back_leaves_no_name_for_digests() {
        let cfg = Config::default();
        let mut m = Machine::new(&cfg, PathBuf::new());
        let named = |m: &mut Machine, path: &str| {
            let file = m.register_file(path.to_string(), LoadKind::Input) as usize;
            (file, hash_names(m).0[file].clone())
        };
        m.register_file("/texts/main.tex".to_string(), LoadKind::Input);
        let before = m.out.files.len();
        let (first, a) = named(&mut m, "/texts/a.tex");
        m.forget_files(before);
        let (second, b) = named(&mut m, "/texts/b.tex");
        assert_eq!(first, second, "the number is given again");
        assert_ne!(a, b, "the name is the new file's");
    }

    fn node(steps: u64) -> Node<'static> {
        Node {
            parent: None,
            resume: None,
            end: LineMark { pos: 0, line: 0, col: 0, force_eof: None, ended: false },
            last: false,
            steps,
            stamps: Vec::new(),
            lookups: Vec::new(),
            names: Texts::default(),
            paths: Vec::new(),
            written: Vec::new(),
            pseudo: 0,
            reads: Cow::Owned(Vec::new()),
            effect: Cow::Owned(vec![steps as u8]),
        }
    }

    fn tree<'a>(root: &str, nodes: Vec<Node<'a>>) -> Tree<'a> {
        Tree { root: vec![(root.to_string(), 1)], nodes }
    }

    fn root_of(name: &str) -> Vec<(String, u64)> {
        vec![(name.to_string(), 1)]
    }

    #[test]
    fn a_recording_is_appended_to_the_tree_its_root_names() {
        let mut file = CacheFile { trees: vec![tree("other", vec![]), tree("mine", vec![node(1)])] };
        let id = Some(node_id(&node(1)));
        assert_eq!(append_target(&mut file, &root_of("mine"), &[], Some(0), id).map(|t| t.0), Some(1));
        assert_eq!(append_target(&mut file, &root_of("mine"), &[], None, None).map(|t| t.0), Some(1));
        assert_eq!(append_target(&mut file, &root_of("new"), &[], None, None).map(|t| t.0), Some(0));
        assert_eq!(file.trees[0].root, root_of("new"));
    }

    #[test]
    fn a_tree_inserted_under_a_run_moves_its_index_and_the_recording_is_dropped() {
        let id = Some(node_id(&node(1)));
        let mut file = CacheFile { trees: vec![tree("theirs", vec![node(9)]), tree("mine", vec![node(1)])] };
        assert_eq!(
            append_target(&mut file, &root_of("mine"), &[], Some(0), id).map(|t| t.0),
            Some(1),
            "found by root, not by index"
        );
        assert_eq!(file.trees[0].nodes.len(), 1, "the other tree was not written into");
        let mut file = CacheFile { trees: vec![tree("mine", vec![node(7)])] };
        assert_eq!(append_target(&mut file, &root_of("mine"), &[], Some(0), id).map(|t| t.0), None);
    }

    #[test]
    fn a_recording_continues_no_other_that_differs_only_in_its_names() {
        let named = |name: &str| Node { names: std::iter::once(name).collect(), ..node(1) };
        let read_from = |path: &str| Node { paths: vec![path.to_string()], ..node(1) };
        let continued = |stands: Node<'static>, read: Node<'static>| {
            let mut file = CacheFile { trees: vec![tree("mine", vec![stands])] };
            append_target(&mut file, &root_of("mine"), &[], Some(0), Some(node_id(&read)))
        };
        assert_eq!(continued(named("one"), named("one")), Some((0, Some(0))));
        assert_eq!(continued(named("one"), named("two")), None);
        assert_eq!(continued(read_from("one"), read_from("two")), None);
    }

    #[test]
    fn a_cache_file_that_does_not_decode_is_a_miss() {
        let path = Path::new("package-x-d0-0.postcard");
        let good = postcard::to_allocvec(&CacheFile { trees: vec![tree("mine", vec![node(1)])] }).unwrap();
        for bytes in [&b"\xff\xff\xff\xff\xff"[..], &good[..good.len() / 2]] {
            assert!(matches!(decode(path, bytes), Err(Some(_))), "{bytes:?}");
        }
        assert!(matches!(decode(path, b""), Err(None)), "an empty file is no cache, not a damaged one");
    }

    #[test]
    fn a_tree_truncated_away_under_a_run_drops_the_recording() {
        let id = Some(node_id(&node(1)));
        let trees = (0..MAX_TREES).map(|i| tree(&format!("other{i}"), vec![node(9)])).collect();
        let mut file = CacheFile { trees };
        assert_eq!(append_target(&mut file, &root_of("mine"), &[], Some(0), id).map(|t| t.0), None);
        assert_eq!(file.trees.len(), MAX_TREES, "nothing was inserted");
        assert!(file.trees.iter().all(|t| t.nodes.len() == 1), "no tree was written into");
    }

    fn streams_root(streams: u64) -> Vec<(String, u64)> {
        vec![("engine".to_string(), 1), (STREAMS.to_string(), streams)]
    }

    #[test]
    fn a_chain_that_read_no_stream_serves_every_stream_state() {
        let mut file = CacheFile { trees: Vec::new() };
        assert_eq!(append_target(&mut file, &streams_root(5), &[STREAMS], None, None), Some((0, None)));
        file.trees[0].nodes.push(node(1));
        assert_eq!(file.trees[0].root, streams_root(ANY));
        assert_eq!(tree_for(&file, &streams_root(7), None, None), Some(0), "other streams fit");
        assert_eq!(tree_for(&file, &[("engine".to_string(), 2), (STREAMS.to_string(), 7)], None, None), None);
        assert_eq!(append_target(&mut file, &streams_root(7), &[STREAMS], None, None), Some((0, None)));
        assert_eq!(file.trees.len(), 1);
    }

    #[test]
    fn a_chain_that_read_a_stream_is_keyed_by_the_streams() {
        let mut first = node(1);
        let mut second = node(2);
        second.parent = Some(0);
        first.parent = None;
        let mut file = CacheFile { trees: vec![Tree { root: streams_root(ANY), nodes: vec![first, second] }] };
        let id = Some(node_id(&file.trees[0].nodes[1]));
        assert_eq!(append_target(&mut file, &streams_root(5), &[], Some(1), id), Some((0, Some(1))));
        assert_eq!(file.trees.len(), 2, "the open tree stays for other stream states");
        assert_eq!(file.trees[0].root, streams_root(5));
        assert_eq!(file.trees[0].nodes.iter().map(|n| n.parent).collect::<Vec<_>>(), vec![None, Some(0)]);
        assert_eq!(tree_for(&file, &streams_root(5), None, None), Some(0));
        assert_eq!(tree_for(&file, &streams_root(6), None, None), Some(1));
        let mut file = CacheFile { trees: vec![tree("x", vec![])] };
        file.trees[0].root = streams_root(ANY);
        assert_eq!(append_target(&mut file, &streams_root(5), &[], None, None), Some((0, None)));
        assert_eq!(file.trees[0].root, streams_root(5));
        assert_eq!(file.trees[1].root, streams_root(ANY));
    }

    #[test]
    fn a_chain_that_read_no_stream_joins_the_tree_its_load_reads() {
        let mut file = CacheFile { trees: Vec::new() };
        assert_eq!(append_target(&mut file, &streams_root(5), &[], None, None), Some((0, None)));
        file.trees[0].nodes.push(node(1));
        assert_eq!(append_target(&mut file, &streams_root(5), &[STREAMS], None, None), Some((0, None)));
        assert_eq!(file.trees.len(), 1, "one tree holds both chains");
        assert_eq!(append_target(&mut file, &streams_root(7), &[STREAMS], None, None), Some((0, None)));
        assert_eq!(file.trees.iter().map(|t| t.root.clone()).collect::<Vec<_>>(), [streams_root(ANY), streams_root(5)]);
        assert_eq!(tree_for(&file, &streams_root(5), None, None), Some(1));
        assert_eq!(tree_for(&file, &streams_root(7), None, None), Some(0));
    }

    #[test]
    fn an_edge_drawn_again_to_no_effect_is_stored_once() {
        let (a, b) = (VRef::Table(0), VRef::Table(1));
        let raw = EdgeKind::CONTROL.0;
        let read = EdgeKind::READS.0;
        let maker = EdgeKind::default().0;
        let mut edges = vec![
            (a, b, raw, None),
            (a, b, read, None),
            (a, b, raw, None),
            (a, b, read, None),
            (b, a, maker, None),
            (b, a, maker, None),
            (a, b, read, None),
            (a, b, raw, None),
        ];
        dedup_edges(&mut edges);
        let kinds: Vec<u16> = edges.iter().map(|e| e.2).collect();
        assert_eq!(kinds, vec![raw, read, maker, maker, read]);
    }

    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct Hooked;

    impl Drop for Hooked {
        fn drop(&mut self) {
            BEFORE_STORE.set(None);
        }
    }

    fn hook(f: impl Fn(&Path) + Send + 'static) -> Hooked {
        BEFORE_STORE.set(Some(Box::new(f)));
        Hooked
    }

    #[test]
    fn a_cache_build_is_outside_the_clock_for_the_length_of_the_limit() {
        let s = std::time::Duration::from_secs;
        let rows = [
            ((90, 80, 600), 10),
            ((700, 650, 600), 100),
            ((1200, 1200, 600), 600),
            ((1199, 1199, 600), 599),
            ((50, 0, 600), 50),
            ((5000, 4000, 0), 1000),
            ((3, 9, 600), 0),
        ];
        for ((elapsed, built, limit), counts) in rows {
            assert_eq!(counted(s(elapsed), s(built), limit), s(counts), "{elapsed} s, {built} s built, limit {limit}");
        }
    }

    /// A truncated kernel is never cached, and a debug build on a busy machine can exceed a time limit.
    fn unclocked() -> crate::project::config::Limits {
        crate::project::config::Limits { seconds: 0, ..Default::default() }
    }

    fn installed() -> bool {
        crate::project::paths::which("kpsewhich").is_ok()
    }

    fn test_config(cache: &Path) -> Config {
        Config {
            cache: crate::project::config::Cache { dir: Some(cache.into()), document: false, ..Default::default() },
            limits: unclocked(),
            ..Config::default()
        }
    }

    fn kernel() -> &'static Path {
        static KERNEL: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        KERNEL.get_or_init(|| {
            let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).join("target/scratch/test-kernel");
            std::fs::create_dir_all(&dir).expect("the shared kernel directory");
            Machine::analyze("\\relax\n", Some(&dir.join("kernel.tex")), &test_config(&dir));
            dir
        })
    }

    const GUARD: &str = "\\ProvidesPackage{guard}[2020/01/01 v1]\n\\def\\guardone{1}\n\\relax\n\
\\def\\guardtwo{2}\n\\relax\n\\ifdefined\\userflag\\def\\guardflagged{}\\fi\n\\def\\guardthree{3}\n";

    fn project(name: &str) -> crate::util::TestDir {
        let dir = crate::util::TestDir::new(&format!("graft-{name}"));
        fill(&dir);
        dir
    }

    fn fill(dir: &Path) {
        let cache = dir.join("cache");
        std::fs::create_dir_all(&cache).expect("temporary directory");
        std::fs::write(dir.join("guard.sty"), GUARD).expect("guard.sty");
        for entry in std::fs::read_dir(kernel()).expect("kernel cache").flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with("format-") {
                std::fs::copy(entry.path(), cache.join(&name)).expect("kernel cache copied");
            }
        }
    }

    fn analyze(dir: &Path, source: &str) -> Analysis {
        analyze_in(dir, &dir.join("cache"), source)
    }

    fn analyze_in(dir: &Path, cache: &Path, source: &str) -> Analysis {
        let cfg = test_config(cache);
        let path = dir.join("doc.tex");
        std::fs::write(&path, source).expect("doc.tex");
        Machine::analyze(source, Some(&path), &cfg)
    }

    const PLAIN: &str = "\\documentclass{article}\n\\usepackage{guard}\n\\begin{document}\\relax\\end{document}\n";
    const FLAGGED: &str =
        "\\documentclass{article}\n\\def\\userflag{}\n\\usepackage{guard}\n\\begin{document}\\relax\\end{document}\n";

    fn cache_of(analysis: &Analysis, package: &str) -> Option<PathBuf> {
        analysis.package_caches.iter().find(|(name, ..)| name == package).map(|(_, path, _)| PathBuf::from(path))
    }

    fn state_of(analysis: &Analysis, package: &str) -> Option<String> {
        analysis.package_caches.iter().rev().find(|(name, ..)| name == package).map(|(.., state)| state.clone())
    }

    fn sabotage(path: &Path, bogus: usize, keep: bool) {
        let Ok(bytes) = std::fs::read(path) else { return };
        let Ok(mut file) = decode(path, &bytes) else { return };
        if !keep {
            file.trees.clear();
        }
        for i in 0..bogus {
            file.trees.insert(0, tree(&format!("bogus{i}"), vec![node(9)]));
        }
        file.trees.truncate(MAX_TREES);
        crate::caches::keep(path, &file);
    }

    fn facts(a: &Analysis) -> Vec<String> {
        let mut out: Vec<String> = a
            .facts
            .defs
            .iter()
            .map(|d| format!("{} {}:{}", a.interner.name(d.name), a.file_name(d.span.file), d.span.line))
            .collect();
        out.extend(
            a.facts.diagnostics.iter().map(|d| format!("{} {}:{}", d.code, a.file_name(d.span.file), d.span.line)),
        );
        out
    }

    fn grafting(name: &str, bogus: usize, keep: bool) -> (Option<u32>, Option<usize>) {
        let _serial = crate::util::lock(&SERIAL);
        let dir = project(name);
        let first = analyze(&dir, PLAIN);
        assert_eq!(state_of(&first, "guard").as_deref(), Some("stored"), "{:?}", first.package_caches);
        let target_file = cache_of(&first, "guard").expect("a cache for guard");
        let once = std::sync::atomic::AtomicBool::new(false);
        LAST_APPEND.with_borrow_mut(Vec::clear);
        let _hooked = hook(move |path: &Path| {
            if path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("package-guard-"))
                && !once.swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                sabotage(path, bogus, keep);
            }
        });
        let second = analyze(&dir, FLAGGED);
        drop(_hooked);
        let seen = LAST_APPEND.with_borrow(Clone::clone);
        let (_, parent, target, chain) =
            seen.iter().find(|(n, ..)| n == "guard").cloned().expect("guard reached the store");
        assert!(chain > 0, "the run recorded something to store");

        let bytes = std::fs::read(&target_file).expect("the cache is readable");
        let file = decode(&target_file, &bytes).expect("the cache decodes");
        for (i, t) in file.trees.iter().enumerate() {
            if t.root.first().is_some_and(|(root, _)| root.starts_with("bogus")) {
                assert_eq!(t.nodes.len(), 1, "tree {i} was grafted into: {:?}", t.root);
            }
        }
        match target {
            Some(t) => {
                assert!(
                    !file.trees[t].root.first().is_some_and(|(root, _)| root.starts_with("bogus")),
                    "the chain went under a root this run never read"
                );
                let state = state_of(&second, "guard").unwrap_or_default();
                assert!(state.ends_with("stored") && !state.starts_with("not"), "{:?}", second.package_caches);
            }
            None => {
                assert!(parent.is_some(), "only a chain hanging from a node is refused");
                assert_eq!(state_of(&second, "guard").as_deref(), Some(REWRITTEN), "{:?}", second.package_caches);
            }
        }
        let after = analyze(&dir, FLAGGED);
        for entry in std::fs::read_dir(dir.join("cache")).expect("cache").flatten() {
            if entry.file_name().to_string_lossy().starts_with("package-") {
                std::fs::remove_file(entry.path()).expect("removed");
            }
        }
        let uncached = analyze(&dir, FLAGGED);
        assert_eq!(facts(&after), facts(&uncached), "a run against the rewritten cache");
        (parent, target)
    }

    #[test]
    fn a_tree_inserted_while_a_run_stores_is_not_grafted_into() {
        if !installed() {
            return;
        }
        let (_, target) = grafting("insert", 1, true);
        assert_ne!(target, Some(0), "the chain went to the tree that was pushed in front");
    }

    #[test]
    fn a_tree_truncated_away_while_a_run_stores_drops_the_recording() {
        if !installed() {
            return;
        }
        grafting("truncate", MAX_TREES, false);
    }

    #[test]
    fn a_segment_that_cannot_be_applied_yields_to_its_sibling() {
        if !installed() {
            return;
        }
        let _serial = crate::util::lock(&SERIAL);
        let dir = project("unapplied");
        let first = analyze(&dir, PLAIN);
        let path = cache_of(&first, "guard").expect("a cache for guard");
        let bytes = std::fs::read(&path).expect("the cache");
        let mut file = decode(&path, &bytes).expect("the cache decodes");
        for tree in &mut file.trees {
            let firsts: Vec<usize> = (0..tree.nodes.len()).filter(|&i| tree.nodes[i].parent.is_none()).collect();
            for at in firsts {
                let moved = tree.nodes.len() as u32;
                for n in &mut tree.nodes {
                    if n.parent == Some(at as u32) {
                        n.parent = Some(moved);
                    }
                }
                let good = tree.nodes[at].clone();
                tree.nodes[at].effect = Cow::Owned(vec![0xff; 3]);
                tree.nodes.push(good);
            }
        }
        assert!(crate::caches::keep(&path, &file), "written");
        for _ in 0..2 {
            let run = analyze(&dir, PLAIN);
            assert_eq!(state_of(&run, "guard").as_deref(), Some("cached"), "{:?}", run.package_caches);
            assert_eq!(facts(&run), facts(&first));
        }
    }

    #[test]
    fn documents_that_store_a_package_at_once_are_both_served() {
        if !installed() {
            return;
        }
        let _serial = crate::util::lock(&SERIAL);
        let dir = project("at-once");
        let direct = [PLAIN, FLAGGED].map(|doc| facts(&analyze(&dir, doc)));
        std::fs::remove_dir_all(&dir).expect("removed");
        fill(&dir);
        let first = analyze(&dir, PLAIN);
        let path = cache_of(&first, "guard").expect("a cache for guard");
        let theirs = std::fs::read(&path).expect("the cache");
        std::fs::remove_file(&path).expect("removed");
        let once = std::cell::Cell::new(false);
        let at = path.clone();
        let _hooked = hook(move |file: &Path| {
            if file == at && !once.replace(true) {
                std::fs::write(file, &theirs).expect("written");
            }
        });
        let second = analyze(&dir, FLAGGED);
        drop(_hooked);
        assert_eq!(state_of(&second, "guard").as_deref(), Some("stored"), "{:?}", second.package_caches);
        let stored = std::fs::read(&path).expect("the cache");
        let file = decode(&path, &stored).expect("the cache decodes");
        let firsts = file.trees[0].nodes.iter().filter(|n| n.parent.is_none()).count();
        assert_eq!((file.trees.len(), firsts), (1, 2), "one tree with a chain of each run");
        for (doc, direct) in [PLAIN, FLAGGED].iter().zip(direct) {
            let run = analyze(&dir, doc);
            assert_eq!(state_of(&run, "guard").as_deref(), Some("cached"), "{:?}", run.package_caches);
            assert_eq!(facts(&run), direct);
        }
    }

    const STREAMY: &str = "\\ProvidesPackage{streamy}[2020/01/01 v1]\n\\newread\\streamyin\n\
\\openin\\streamyin=streamy-data.tex\n\\read\\streamyin to\\streamyline\n\\stepcounter{section}\n\
\\newif\\ifstreamy\n\\expandafter\\def\\csname streamy@\\streamyline\\endcsname{}\n\\relax\n";

    #[test]
    fn a_replay_leaves_the_root_a_read_leaves() {
        if !installed() {
            return;
        }
        let _serial = crate::util::lock(&SERIAL);
        let dir = project("streamy");
        std::fs::write(dir.join("streamy.sty"), STREAMY).expect("streamy.sty");
        std::fs::write(dir.join("streamy-data.tex"), "first\nsecond\nthird\n").expect("data");
        let doc = "\\documentclass{article}\n\\usepackage{streamy}\n\\usepackage{guard}\n\
\\begin{document}\\read\\streamyin to\\x\\section{A}\\relax\\end{document}\n";
        let runs: Vec<(Analysis, Vec<String>)> = (0..3)
            .map(|_| {
                LOAD_ENDS.with_borrow_mut(Vec::clear);
                let run = analyze(&dir, doc);
                (run, LOAD_ENDS.take())
            })
            .collect();
        assert!(!runs[0].1.is_empty(), "the reading run records each load's end");
        for (run, ends) in &runs[1..] {
            for package in ["streamy", "guard"] {
                assert_eq!(state_of(run, package).as_deref(), Some("cached"), "{:?}", run.package_caches);
            }
            assert_eq!(facts(run), facts(&runs[0].0));
            assert_eq!(ends, &runs[0].1, "what each load carries on");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_replay_leaves_the_counters_names_are_made_of_where_a_read_does() {
        if !installed() {
            return;
        }
        let _serial = crate::util::lock(&SERIAL);
        let dir = project("namey");
        let package = "\\ProvidesPackage{namey}[2020/01/01 v1]\n\\edef\\nameya{\\pdfuniformdeviate 10 }\n\
\\edef\\nameyb{\\pdfuniformdeviate 10 }\n\\relax\n";
        std::fs::write(dir.join("namey.sty"), package).expect("namey.sty");
        let doc = "\\documentclass{article}\n\\usepackage{namey}\n\\usepackage{guard}\n\
\\begin{document}\\relax\\end{document}\n";
        let runs: Vec<(Analysis, Vec<String>)> = (0..2)
            .map(|_| {
                LOAD_ENDS.with_borrow_mut(Vec::clear);
                let run = analyze(&dir, doc);
                (run, LOAD_ENDS.take())
            })
            .collect();
        assert_eq!(state_of(&runs[1].0, "namey").as_deref(), Some("cached"), "{:?}", runs[1].0.package_caches);
        assert!(!runs[0].1.is_empty(), "the reading run records each load's end");
        assert_eq!(runs[1].1, runs[0].1, "the counters at each load's end, read vs served");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_segment_binds_every_unknown_number_it_names() {
        if !installed() {
            return;
        }
        let _serial = crate::util::lock(&SERIAL);
        let dir = project("numbered");
        let package = "\\ProvidesPackage{numbered}\n\\edef\\one{\\pdfuniformdeviate 1000 }\n\
\\newcommand\\two[1]{\\edef#1{\\pdfuniformdeviate 77 \\one}}\n\\two\\three\n";
        std::fs::write(dir.join("numbered.sty"), package).expect("numbered.sty");
        let doc = "\\documentclass{article}\n\\usepackage{numbered}\n\\begin{document}\\relax\\end{document}\n";
        let path = cache_of(&analyze(&dir, doc), "numbered").expect("the package is stored");
        let bytes = std::fs::read(&path).expect("the cache file");
        let file = decode(&path, &bytes).expect("it decodes");
        let mut numbers = 0;
        for node in file.trees.iter().flat_map(|t| &t.nodes) {
            let effect =
                decode_effect(&node.effect, &own_syms(node), &[0; 64], &Relocated::default(), 1).expect("an effect");
            let bound: Vec<u32> = effect.bindings.iter().map(|(sym, ..)| sym.0).collect();
            for (i, name) in
                node.names.iter().enumerate().filter(|(_, n)| n.starts_with(crate::engine::scan::TYPED_DIGITS))
            {
                numbers += 1;
                assert!(bound.contains(&(i as u32)), "{name:?} is named only");
            }
        }
        assert!(numbers > 1, "the package draws numbers");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_nested_package_counts_once() {
        if !installed() {
            return;
        }
        let _serial = crate::util::lock(&SERIAL);
        let dir = project("counted");
        let outer = "\\ProvidesPackage{outer}[2020/01/01 v1]\n\\def\\outera{}\n\\relax\n\\RequirePackage{guard}\n\\def\\outerb{}\n";
        std::fs::write(dir.join("outer.sty"), outer).expect("outer.sty");
        let doc = "\\documentclass{article}\n\\usepackage{outer}\n\\begin{document}\\relax\\end{document}\n";
        let first = analyze(&dir, doc);
        let caches = cache_of(&first, "guard").and_then(|c| Some(c.parent()?.to_path_buf())).expect("guard stored");
        let files = std::fs::read_dir(&caches).expect("caches").flatten();
        let stored = files.filter(|f| {
            let name = f.file_name().to_string_lossy().into_owned();
            name.ends_with(".postcard") && name.starts_with("package-")
        });
        assert_eq!(crate::util::progress::packages(&caches), (0, stored.count()));
        let later = dir.join("later");
        std::fs::create_dir_all(&later).expect("later");
        for file in std::fs::read_dir(&caches).expect("caches").flatten() {
            std::fs::copy(file.path(), later.join(file.file_name())).expect("copied");
        }
        let run = analyze_in(&dir, &later, doc);
        assert_eq!(state_of(&run, "outer").as_deref(), Some("cached"), "{:?}", run.package_caches);
        let (served, read) = crate::util::progress::packages(&later);
        assert!(served > 0 && read == 0, "{served} served, {read} read");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
