//! Save stack: slot table and undo journal (The TeXbook § 275), driving conditional rollback and join.

use crate::fixed::{HashMap, LookupMap, LookupSet};
use std::rc::Rc;

use crate::engine::mode::Nest;
use crate::engine::tex::{Catcode, CatcodeTable, Interner, Meaning, SavedCat, Span, Sym, TextClass, Tok, Token};
use crate::engine::value::Value;

mod changed;
use changed::Changed;
pub use changed::Walked;
/// No trail entry.
const NONE: u32 = u32::MAX;

/// A vertex of the dependency graph. Its own type, so a run's state can be renumbered whole.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, serde::Deserialize)]
#[serde(transparent)]
pub struct NodeId(pub u32);

thread_local! {
    /// While [`renumbered`] writes a value: each vertex's number in the other numbering.
    static RENUMBER: std::cell::RefCell<Option<(Vec<u32>, bool)>> = const { std::cell::RefCell::new(None) };
}

/// Written as its number, or as the number `map` gives it while [`renumbered`] writes.
impl serde::Serialize for NodeId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let id = RENUMBER.with_borrow_mut(|r| match r {
            Some((map, lost)) if self.0 != u32::MAX => match map.get(self.0 as usize).copied() {
                Some(id) if id != u32::MAX => Some(id),
                Some(_) if self.0 < NodeId::FOREIGN => Some(self.0 | NodeId::FOREIGN),
                _ => {
                    *lost = true;
                    None
                }
            },
            _ => Some(self.0),
        });
        if id != Some(self.0) {
            crate::fixed::shared::moved();
        }
        // One lost number fails the whole value.
        s.serialize_u32(id.ok_or_else(|| serde::ser::Error::custom("a vertex numbered apart"))?)
    }
}

/// `write` with every [`NodeId`] renumbered by `map`. A vertex `map` gives `u32::MAX` is written
/// as [`NodeId::FOREIGN`]. `None` if `write` met a vertex `map` does not hold.
pub fn renumbered<T>(map: Vec<u32>, write: impl FnOnce() -> T) -> Option<T> {
    let (out, last) = crate::util::slot::within(&RENUMBER, Some((map, false)), write);
    last.is_some_and(|(_, lost)| !lost).then_some(out)
}

impl NodeId {
    /// The mark of a vertex of another run that has no number in this one ([`renumbered`]).
    pub const FOREIGN: u32 = 1 << 31;

    /// The vertex at `i`.
    pub fn at(i: usize) -> Self {
        Self(i as u32)
    }

    /// Its index into the graph's vertices.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

impl std::fmt::Debug for NodeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::fmt::Display for NodeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// A definition a binding has: its site, and the call of the document whose run made it there. Every call that runs a
/// body shares its sites, so only the binding knows the call, and a group's end gives both back (tex.web § 282).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct Made {
    pub site: NodeId,
    /// The site itself where no call made it.
    by: NodeId,
}

impl Made {
    /// In a kept effect: the call that replays it. No graph has so many vertices.
    const REPLAY: NodeId = NodeId(NONE);
    /// In a kept effect: what the name has where the effect is made again. The run left it as it was, on some path.
    pub const HELD: Self = Self { site: NodeId(NONE), by: NodeId(NONE) };
    /// So many calls at most are kept apart at one site. An earlier one is not lost: a call that defines a name under
    /// a condition is charged with those before it (`Machine::def_sites`).
    pub const CALLS: usize = 16;

    pub fn new(site: NodeId, by: Option<NodeId>) -> Self {
        Self { site, by: by.unwrap_or(site) }
    }

    /// The call whose run made it.
    #[inline]
    pub fn by(self) -> Option<NodeId> {
        (self.by != self.site).then_some(self.by)
    }

    /// As the effect of a run by one of `calls` keeps it.
    pub fn kept(self, calls: [Option<NodeId>; 2]) -> Self {
        match self.by() {
            Some(by) if calls.contains(&Some(by)) => Self { by: Self::REPLAY, ..self },
            Some(_) => Self::HELD,
            None => self,
        }
    }

    /// As `reader` makes a [`Made::kept`] one again, at `site`.
    pub fn again(self, site: NodeId, reader: Option<NodeId>) -> Self {
        Self::new(site, if self.by == Self::REPLAY { reader } else { self.by() })
    }

    /// With each vertex as `at` finds it.
    pub fn moved(self, mut at: impl FnMut(NodeId) -> Option<NodeId>) -> Option<Self> {
        if self == Self::HELD {
            return Some(self);
        }
        let by = match self.by() {
            Some(by) if by != Self::REPLAY => Some(at(by)?),
            by => by,
        };
        Some(Self::new(at(self.site)?, by))
    }
}

/// A name's definitions. Usually one or two, so copies stay off the heap.
pub type Defs = smallvec::SmallVec<[Made; 2]>;

/// What a control sequence is bound to: its [`Meaning`], [`Value`], and the
/// definitions that [`Made`] it. [`Env`] stores one per active [`Sym`].
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Binding {
    pub meaning: Meaning,
    pub value: Value,
    pub defs: Defs,
    pub certain: bool,
    /// Set by `\global`, `\gdef`, `\xdef`, `\glet`.
    pub global: bool,
    /// The meanings a join left the name with, when they differ and are few.
    /// `meaning` is then unknown, which is what code that ignores this set sees.
    #[serde(with = "crate::fixed::shared::opt")]
    pub may: Option<std::rc::Rc<[Meaning]>>,
}

// By hand: `from_slice` copies in one go. Bindings are cloned on every write.
impl Clone for Binding {
    fn clone(&self) -> Self {
        Self {
            meaning: self.meaning.clone(),
            value: self.value.clone(),
            defs: Defs::from_slice(&self.defs),
            certain: self.certain,
            global: self.global,
            may: self.may.clone(),
        }
    }
}

impl Binding {
    /// Whether `test` holds for one of the meanings it may have.
    #[inline]
    fn any(&self, test: impl Fn(&Meaning) -> bool) -> bool {
        match &self.may {
            None => test(&self.meaning),
            Some(may) => may.iter().any(test),
        }
    }

    pub fn new(meaning: Meaning, def: Made) -> Self {
        Self { meaning, value: Value::Unknown, defs: smallvec::smallvec![def], certain: true, global: false, may: None }
    }
    pub fn builtin(meaning: Meaning) -> Self {
        Self { meaning, value: Value::Unknown, defs: Defs::new(), certain: true, global: true, may: None }
    }
}

/// Save-stack entry. Catcodes are local like other assignments.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
enum Entry {
    Meaning {
        sym: u32,
        old: Option<Binding>,
        /// The level `old` was made at.
        level: u32,
        /// The primitive `old` was a copy of ([`Env::aliases`]).
        alias: Option<Sym>,
        /// When `old` was written ([`Env::stamp`]).
        stamp: u64,
    },
    Catcode {
        character: char,
        old: SavedCat,
    },
}

/// Kind of group (tex.web § 269): `{`/`}`, `\begingroup`/`\endgroup`, or `$...$`. A closer closes
/// only its opener's kind ([`GroupKind::closes`], enforced by [`Env::pop_group`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum GroupKind {
    Simple,
    SemiSimple,
    Math {
        display: bool,
    },
    /// `\left`…`\right` (tex.web § 1191 `math_left_group`).
    MathLeft,
}

impl GroupKind {
    pub fn closes(self, group: GroupKind) -> bool {
        matches!(
            (self, group),
            (GroupKind::Simple, GroupKind::Simple)
                | (GroupKind::SemiSimple, GroupKind::SemiSimple)
                | (GroupKind::Math { .. }, GroupKind::Math { .. })
                | (GroupKind::MathLeft, GroupKind::MathLeft)
        )
    }
}

/// Set in a slot's group level where some path holds the slot at a lower one: it made the write global, or did not make
/// it. What such a path holds outlasts the groups, so their saves restore it too ([`Env::resave`]).
const LOWER: u32 = 1 << 30;

/// The highest level a path holds the slot at.
fn top_level(level: u32) -> u32 {
    level & !LOWER
}

/// The level of a slot held at `x` on one path and at `y` on another.
fn either_level(x: u32, y: u32) -> u32 {
    match (top_level(x).max(top_level(y)), x == y) {
        (0, _) => 0,
        (_, true) => x,
        (top, false) => top | LOWER,
    }
}

/// Saved entries, in write order.
type Journal = Vec<Entry>;

/// Entries of the save stack copied for the price of one map entry walked ([`Walked`]): a copy visits no map.
const COPIED_PER_WALK: usize = 16;

/// A logged write: the name, its group depth (0 if global: a local one is undone once fewer groups
/// are open), and [`Env::assignments`] when made (0 when unknown).
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
struct Write {
    sym: u32,
    depth: u32,
    at: u64,
}

/// Open group: journal start, kind, saved `\aftergroup` tokens.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct Mark {
    journal: usize,
    kind: GroupKind,
    after: Vec<Token>,
    /// The token that opened it, for unbalanced-group errors, and where the document stood then.
    opened: Span,
    site: Span,
    /// The semantic nest saved at entry (tex.web § 216). Shared: a nest is kilobytes.
    nest: Option<Rc<Nest>>,
    /// Grows with every opening.
    id: u64,
    /// Stands for any number of such groups, including none (a widened stack).
    many: bool,
}

/// Meaning table and save stack: bindings are pushed and undone per group.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Env {
    pub slots: crate::fixed::Chunked<Option<Binding>>,
    /// Group level of each slot's binding, 0 for level one (tex.web § 221 `eq_level`). A local
    /// assignment saves the old binding once per level (§ 277). A `\global` one is made at level one, so it survives (§ 283).
    /// With [`LOWER`], a set: this level or a lower one.
    level: crate::fixed::Chunked<u32>,
    journal: Journal,
    /// Shared with the paths that saw it. While forks are open, [`Env::undo`] logs how to restore it.
    marks: Rc<Vec<Mark>>,
    /// While forks are open: how to undo each change to the group and save stacks, and where each fork's part begins.
    undo: Undo,
    /// The last group id given out.
    group_ids: u64,
    /// Per changed slot and fork, the first change's old binding, linked to the slot's previous
    /// entry, so the next path of an undecided conditional starts from the same bindings.
    /// Chunked: a checkpoint taken while a fork is open shares it.
    #[serde(with = "crate::fixed::flat")]
    trail: crate::fixed::Chunked<(u32, Option<Binding>, u32, u32, u64)>,
    /// Per slot, its latest trail entry, `NONE` for none.
    trailed: crate::fixed::Chunked<u32>,
    /// Per open fork, the fewest groups the running path stood in since.
    lows: Vec<usize>,
    /// Per open fork, innermost last: where its trail begins.
    floors: Vec<usize>,
    /// Per open fork, the current bindings of the slots changed since. Most forks see one path only,
    /// so it is built from the trail when a path first asks.
    changed: Vec<Option<Changed>>,
    forks: usize,
    /// Forks several paths continued from. A package load's record does not follow them.
    paths: usize,
    /// Writes since [`Env::clear_recent`], to widen a loop that does not end. Bounded by [`Env::fold_recent`].
    recent: Vec<Write>,
    /// [`Env::assignments`] when the log was last cleared, set or folded. Exact for marks after it.
    recent_from: u64,
    /// Entries the last fold kept, 0 since a clear.
    #[serde(skip)]
    recent_kept: usize,
    /// Which history the stamps count in: a fresh environment (a run, a snapshot, a loaded
    /// cache) starts one, its clones share it.
    #[serde(skip)]
    epoch: Epoch,
    /// Per slot, [`Env::assignments`] at the write its binding came from. A group end puts back
    /// the old one, so a name whose write a group end undid is not widened.
    stamp: crate::fixed::Stamps,
    /// What the join the running path came from kept of its arms ([`Corr`]), less names written since.
    corr: Option<Rc<Corr>>,
    /// The primitive a name was `\let` to, for primitives satex models alike (tex.web keeps the `chr`
    /// code in the copy). A parameter's value lives with that primitive. `\meaning` and `\ifx` tell copies apart.
    pub aliases: HashMap<Sym, Sym>,
    /// Assignments so far. A loop that assigns changes state; one that only re-expands does not.
    pub assignments: u64,
    /// Writes that changed a name or register, or other state a later read may see (catcodes, `\\read`). Equal counts mean no change.
    pub effective: u64,
    /// The part of `effective` made by slot writes (each logged in `recent`) and by categories, whose tables compare.
    /// The rest is state no slot holds.
    pub slot_changes: u64,
    /// Category assignments so far.
    pub categories: u64,
    /// How large a set of meanings or values a join keeps.
    pub sets: SetLimits,
    /// While a package cache is captured: every slot read, as a bit set.
    tracking: std::cell::Cell<bool>,
    reads: std::cell::RefCell<Reads>,
    /// Whether a read or write is noted at all: by `tracking`, or for a load's footprint (`watch`).
    noting: std::cell::Cell<bool>,
    /// The loads being read, innermost last ([`Env::watch_begin`]). Clones share them, so a path
    /// rewound keeps what it read.
    #[serde(skip)]
    watch: Rc<std::cell::RefCell<Vec<Watch>>>,
    /// Which logs run: the bits of [`Row::seen`] that count.
    #[serde(default, serialize_with = "names_half")]
    logs: std::cell::Cell<u64>,
    /// Reads the logs took since cleared, a half each. Folding never moves the bound.
    #[serde(default, serialize_with = "names_half")]
    counts: std::cell::Cell<u64>,
    /// While calls are recorded: every name read, in order, with the stamp of its binding.
    #[serde(with = "crate::fixed::flat::cell")]
    read_log: std::cell::RefCell<crate::fixed::Chunked<(u32, u64)>>,
    /// Set once the log passed [`READ_LOG`]; it is incomplete from then on.
    log_full: std::cell::Cell<bool>,
    /// How often cleared ([`ReadMark`]).
    #[serde(default)]
    cleared: std::cell::Cell<u64>,
    /// What the logs of both kinds already hold.
    #[serde(skip)]
    rows: Rows,
    /// Clear time, length then, and length when last asked ([`Env::read_log_peak`]).
    #[serde(skip)]
    read_spans: std::cell::RefCell<Vec<(u64, usize, usize)>>,
    #[serde(skip)]
    read_asked: std::cell::Cell<usize>,
    /// Path switches (rewinds, resumes). A run another path's steps interleaved keeps no effect.
    #[serde(skip)]
    pub switches: u64,
    #[serde(skip)]
    memo: std::cell::RefCell<MemoLog>,
    /// Map entries walked, for `Machine::charge`.
    #[serde(skip)]
    pub walked: Walked,
    /// While a run keeps checkpoints: when each slot was last read or written.
    #[serde(skip)]
    pub touched: LastUse,
    /// Like `touched`, for names read only as `\outer` or as a conditional (a scan or skipped text
    /// meets them): two bindings that agree on that read alike.
    #[serde(skip)]
    pub kind_touched: LastUse,
    /// Like `touched`, for a name read only as one whole side of a decided number test: a binding that leaves each
    /// such test ([`LastUse::tests`]) its outcome reads alike. Timed by `touched`'s clock.
    #[serde(skip)]
    pub tested: LastUse,
    /// The name whose reads are such a test's side, while that side is scanned.
    #[serde(skip)]
    pub testing: Testing,
    /// While a trial's reads are noted ([`Env::note_own`]): the groups open, plus one, when a slot last took a whole new
    /// binding on every path. 0 where it may still hold, or a group's end may bring back, what it held before the noting.
    #[serde(skip)]
    own: Option<crate::fixed::Chunked<u32>>,
    #[serde(skip)]
    distinct: Distinct,
}

/// What the logs know of a name. A read or write of it asks one row, not the table.
#[derive(Default, Clone)]
struct Row {
    /// Reads every open record's logs already hold: counted, not logged again. A half for the
    /// [`MemoLog`] ([`MEMO`]), one for the read log ([`NAMES`]), each the number of the record begun
    /// last and the parts read since. A write clears both.
    seen: std::cell::Cell<u64>,
    /// [`Rows::clock`] when its slot last changed, by an assignment or any other way.
    wrote: u64,
    /// Its last entry in [`MemoLog::pre`], plus one, counted over the whole run.
    pre: u32,
    /// That entry if its value is an assignment made since, else 0: a read is marked with it, and a
    /// record begun before that assignment sees what it wrote itself, so the read guards nothing there
    /// ([`Env::memo_since`]). Other writes (a group's restore, a refinement) clear it.
    mark: u32,
}

/// A [`Row`] per name. A copy starts empty: it logs each name once more, nothing hidden.
struct Rows {
    /// The generation of each half, with all of [`SEEN`] set.
    now: std::cell::Cell<u64>,
    rows: std::cell::RefCell<Vec<Row>>,
    /// Counts slot changes.
    clock: u64,
    /// Tells this table's clock from every other's.
    id: u64,
}

impl Default for Rows {
    fn default() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Rows { now: SEEN.into(), rows: Default::default(), clock: 0, id }
    }
}

/// A time in an [`Env`]'s slot-change history ([`Env::moment`]). The default is no time, and so is
/// one read back from a file.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Moment(#[serde(skip)] u64, u64);

impl Clone for Rows {
    fn clone(&self) -> Self {
        Rows::default()
    }
}

const MEMO: u64 = u32::MAX as u64;
const NAMES: u64 = !MEMO;
/// What the half of the [`MemoLog`] says was read: the name at all, its meaning, all of it.
const KIND: u64 = 1;
const MEANING: u64 = 2 | KIND;
const WHOLE: u64 = 4 | MEANING;
/// A read as the read log takes it: the memo log notes which reads were such ([`LOGGED`]).
const NAMED: u64 = 1 << 32 | 8;
const SEEN: u64 = 1 << 32 | 15;
/// One read in each half of [`Env::counts`], a bit every read sets.
const ONES: u64 = 1 << 32 | 1;
/// Lifts a count past [`READ_LOG`] to its half's top bit.
const FULL: u64 = ((1 << 31) - 1 - READ_LOG as u64) * ONES;

/// A saved run goes on with its read log, with no record whose effect may be kept.
fn names_half<S: serde::Serializer>(of: &std::cell::Cell<u64>, to: S) -> Result<S::Ok, S::Error> {
    serde::Serialize::serialize(&(of.get() & NAMES), to)
}

impl Rows {
    /// The bits of [`SEEN`] not set for `sym`, beside those of generations other than now's.
    #[inline]
    fn unseen(&self, sym: u32) -> u64 {
        self.rows.borrow().get(sym as usize).map_or(0, |r| r.seen.get()) ^ self.now.get()
    }

    #[cold]
    fn hold(&self, sym: u32) {
        self.rows.borrow_mut().resize((sym as usize + 1).next_power_of_two(), Row::default());
    }

    /// `want` is logged of `sym` now. Gives its mark.
    fn note(&self, sym: u32, want: u64) -> u32 {
        if sym as usize >= self.rows.borrow().len() {
            self.hold(sym);
        }
        let (rows, now) = (self.rows.borrow(), self.now.get());
        let row = &rows[sym as usize];
        let keep = |half: u64| if (row.seen.get() ^ now) & !SEEN & half == 0 { row.seen.get() & half } else { 0 };
        row.seen.set(now & !SEEN | keep(MEMO) | keep(NAMES) | want);
        row.mark
    }

    /// A record begins, or the log `half` was cleared: nothing it took so far counts.
    fn begin(&self, half: u64) {
        let step = (2 << 32 | 16) & half;
        let next = (self.now.get() & half).wrapping_add(step) & half;
        if next & !SEEN == 0 {
            self.rows.borrow().iter().for_each(|r| r.seen.set(r.seen.get() & !half));
        }
        self.now.set(self.now.get() & !half | next);
    }

    /// The row of a name whose slot changes now.
    #[inline]
    fn write(&mut self, i: usize) -> &mut Row {
        if i >= self.rows.get_mut().len() {
            self.hold(i as u32);
        }
        self.clock += 1;
        let row = &mut self.rows.get_mut()[i];
        row.seen.set(0);
        (row.wrote, row.mark) = (self.clock, 0);
        row
    }
}

/// Takes each name of a log once, sorted: a bit per name met and, per name, the row that holds
/// it. Sorting the log would cost `n log n` at a record's end. A copy starts empty:
/// it is scratch, all bits clear between two uses.
#[derive(Default)]
struct Distinct(std::cell::RefCell<Met>);

#[derive(Default)]
struct Met {
    bits: Vec<u64>,
    /// A bit per non-empty word of `bits`.
    words: Vec<u64>,
    /// Per name met, its last row in the list being made.
    at: Vec<u32>,
}

impl Clone for Distinct {
    fn clone(&self) -> Self {
        Distinct::default()
    }
}

impl Distinct {
    /// `rows` by `name`, each row joined into an earlier one of its name where `join` returns true.
    fn of<'r, T: Copy + 'r>(
        &self,
        rows: impl Iterator<Item = &'r T>,
        name: impl Fn(T) -> u32,
        mut join: impl FnMut(&mut T, T) -> bool,
    ) -> Vec<T> {
        const NONE: u32 = u32::MAX;
        let met = &mut *self.0.borrow_mut();
        // Each row with the one before it of its name.
        let mut out: Vec<(T, u32)> = Vec::new();
        'rows: for &row in rows {
            let i = name(row) as usize;
            let (w, bit) = (i / 64, 1u64 << (i % 64));
            if w >= met.bits.len() {
                let words = (w + 1).next_power_of_two().max(64);
                met.bits.resize(words, 0);
                met.words.resize(words / 64, 0);
                met.at.resize(words * 64, 0);
            }
            let mut before = NONE;
            if met.bits[w] & bit != 0 {
                before = met.at[i];
                let mut k = before;
                while let Some(r) = out.get_mut(k as usize) {
                    if join(&mut r.0, row) {
                        continue 'rows;
                    }
                    k = r.1;
                }
            } else {
                met.bits[w] |= bit;
                met.words[w / 64] |= 1 << (w % 64);
            }
            met.at[i] = out.len() as u32;
            out.push((row, before));
        }
        let mut sorted = Vec::with_capacity(out.len());
        for (u, words) in met.words.iter_mut().enumerate() {
            while *words != 0 {
                let w = u * 64 + words.trailing_zeros() as usize;
                *words &= *words - 1;
                let mut bits = std::mem::take(&mut met.bits[w]);
                while bits != 0 {
                    let mut k = met.at[w * 64 + bits.trailing_zeros() as usize];
                    bits &= bits - 1;
                    while let Some(r) = out.get(k as usize) {
                        sorted.push(r.0);
                        k = r.1;
                    }
                }
            }
        }
        sorted
    }

    /// The names of `reads` (`sym | PARTS`), each once per mark, sorted, with the bits of all its
    /// reads under that mark. A name read before and after its own write keeps both: records part differently.
    fn reads<'r>(&self, reads: impl Iterator<Item = &'r u64>) -> Vec<u64> {
        let join = |had: &mut u64, r: u64| {
            let same = *had >> 32 == r >> 32;
            *had |= if same { r & u64::from(PARTS) } else { 0 };
            same
        };
        self.of(reads, |r| r as u32 & !PARTS, join)
    }

    /// The names of `reads`, each once with its least stamp, sorted.
    fn least<'r>(&self, reads: impl Iterator<Item = &'r (u32, u64)>) -> Vec<(u32, u64)> {
        self.of(
            reads,
            |r| r.0,
            |had, r| {
                had.1 = had.1.min(r.1);
                true
            },
        )
    }

    /// `names`, each once, sorted.
    fn names(&self, names: &[u32]) -> Vec<u32> {
        self.of(names.iter(), |n| n, |_, _| true)
    }
}

/// A write of all of a binding.
const WHOLE_WRITE: u8 = ReadKind::Meaning.bit() | ReadKind::Value.bit();

/// When each entry (a slot, a list node) was last used, as the step count at its top-level command:
/// the run from any point on depended on every entry with a later time. After an edit the last run's
/// rest is reused only where it used nothing the new run holds differently. A copy keeps the clock and
/// not the times. The clock runs ahead of steps by `shift`, which only grows ([`LastUse::track`]).
#[derive(Default)]
pub struct LastUse {
    on: std::cell::Cell<bool>,
    now: std::cell::Cell<u64>,
    shift: std::cell::Cell<u64>,
    last: std::cell::RefCell<Vec<u64>>,
    tests: std::cell::RefCell<Vec<Test>>,
}

/// [`Env::testing`]: a copy is scanning no side.
#[derive(Default)]
pub struct Testing(std::cell::Cell<Option<u32>>);

impl Clone for Testing {
    fn clone(&self) -> Self {
        Testing::default()
    }
}

impl Testing {
    pub fn set(&self, sym: Option<u32>) {
        self.0.set(sym);
    }
}

/// A decided number test one side of which was a name's digits and nothing else: the name's slot, the relation,
/// the other side, whether the name stood left, the outcome, and when.
pub type Test = (u32, char, i64, bool, bool, u64);

/// Whether `test` comes out as it did with `value` for its name.
pub fn test_holds(&(_, relation, other, left, out, _): &Test, value: i64) -> bool {
    let (a, b) = if left { (value, other) } else { (other, value) };
    out == match relation {
        '<' => a < b,
        '>' => a > b,
        _ => a == b,
    }
}

impl Clone for LastUse {
    fn clone(&self) -> Self {
        LastUse { now: self.now.clone(), shift: self.shift.clone(), ..LastUse::default() }
    }
}

impl LastUse {
    /// Notes entry `i` as used now.
    #[inline]
    pub fn note(&self, i: usize) {
        if self.on.get() {
            let mut last = self.last.borrow_mut();
            match last.get_mut(i) {
                Some(t) => *t = self.now.get(),
                None => grow(&mut last, i, self.now.get()),
            }
        }
        #[cold]
        fn grow(last: &mut Vec<u64>, i: usize, now: u64) {
            last.resize(i + 1, 0);
            last[i] = now;
        }
    }

    /// Notes entry `i` as used at `at`, whether or not uses are noted here.
    fn put(&self, i: usize, at: u64) {
        let mut last = self.last.borrow_mut();
        if last.len() <= i {
            last.resize(i + 1, 0);
        }
        last[i] = at;
    }

    /// The tests noted at step `from` or later.
    pub fn tests(&self, from: u64) -> Vec<Test> {
        let mut tests = self.tests.borrow_mut();
        tests.retain(|t| t.5 >= from);
        tests.clone()
    }

    /// Goes on with these times and tests.
    pub fn carry(&self, last: Vec<u64>, tests: Vec<Test>) {
        (*self.last.borrow_mut(), *self.tests.borrow_mut()) = (last, tests);
    }

    /// Sets whether uses are noted and returns the old setting. Reads made only to store a cache are not uses.
    pub fn noting(&self, on: bool) -> bool {
        self.on.replace(on)
    }

    /// Sets the time [`LastUse::note`] notes, from step `steps`.
    #[inline]
    pub fn tick(&self, steps: u64) {
        self.now.set(steps.wrapping_add(self.shift.get()));
    }

    /// Whether uses are noted.
    pub fn on(&self) -> bool {
        self.on.get()
    }

    /// The time [`LastUse::note`] notes.
    pub fn now(&self) -> u64 {
        self.now.get()
    }

    /// Resumes noting uses on top of `last` (an earlier run's [`LastUse::times`]) at time `now`.
    pub fn track(&self, mut last: Vec<u64>, now: u64, steps: u64) {
        last.iter_mut().for_each(|t| *t = (*t).min(now));
        self.on.set(true);
        self.set_clock(now, steps);
        *self.last.borrow_mut() = last;
    }

    /// Sets the clock to `now` at step `steps`.
    pub fn set_clock(&self, now: u64, steps: u64) {
        self.now.set(now);
        self.shift.set(now.wrapping_sub(steps));
    }

    /// Per entry, when it was last used, 0 for never.
    pub fn times(&self) -> Vec<u64> {
        self.last.borrow().clone()
    }

    /// The entries used at step `from` or later, with when, by entry.
    pub fn since(&self, from: u64) -> Vec<(u32, u64)> {
        let last = self.last.borrow();
        (last.iter().enumerate()).filter(|&(_, &t)| t >= from).map(|(i, &t)| (i as u32, t)).collect()
    }

    /// `mine` joined with the last run's `rest` (entry, time) from step `was` on, shifted to `now`.
    pub fn joined(mut mine: Vec<u64>, rest: impl IntoIterator<Item = (usize, u64)>, was: u64, now: u64) -> Vec<u64> {
        for (i, rest) in rest.into_iter().filter(|&(_, t)| t >= was) {
            if i >= mine.len() {
                mine.resize(i + 1, 0);
            }
            mine[i] = mine[i].max(rest - was + now);
        }
        mine
    }
}

/// What calls whose effect may be kept did to the slots: reads, pre-write values, globals, and
/// changes no assignment replays (`odd`).
#[derive(Clone, Default)]
struct MemoLog {
    /// Each read, with its mark ([`Row::mark`]) in the high half.
    reads: Vec<u64>,
    /// Parts of `reads` an ended record took, by start, so no part is read twice.
    parts: std::collections::BTreeMap<usize, (usize, Rc<[u64]>)>,
    pre: Vec<(u32, Option<Binding>)>,
    /// Entries `pre` had when cleared. Entries are counted over the run.
    base: u32,
    floor: u32,
    globals: Vec<u32>,
    locals: Vec<u32>,
    odd: u64,
    full: bool,
}

impl MemoLog {
    /// How many entries `pre` took over the run.
    fn end(&self) -> u32 {
        self.base + self.pre.len() as u32
    }
}

/// What [`Env::opened_since`] gives: each group's kind and place, outermost first, and per name
/// the saved bindings with their level and stamp, in save order.
#[derive(Debug, Default)]
pub struct Opened {
    pub groups: Vec<(GroupKind, Span)>,
    pub saved: LookupMap<u32, Vec<(Option<Binding>, u32, u64)>>,
}

/// Where a record's part of the read log begins. A later mark is greater.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize)]
pub struct ReadMark {
    log: u64,
    at: usize,
}

/// Where a record's part of the [`MemoLog`] begins.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct MemoMark {
    /// When it began: what it read and did not write has held since.
    pub began: Moment,
    reads: usize,
    pre: u32,
    globals: usize,
    locals: usize,
}

impl MemoMark {
    /// The mark as [`Env::memo_at`] gives it.
    pub fn at(&self) -> [usize; 3] {
        [self.reads, self.globals, self.locals]
    }
}

/// Whether `m` is an `\outer` macro (tex.web § 336).
pub fn outer_macro(m: &Meaning) -> bool {
    matches!(m, Meaning::Macro(m) if m.outer)
}

/// Whether `m` is a parameter character (tex.web § 476).
pub fn param_char(m: &Meaning) -> bool {
    matches!(m, Meaning::Char(_, crate::engine::tex::Catcode::Param))
}

/// What skipped text sees of `m` (tex.web § 494).
pub fn skip_role(m: &Meaning) -> u8 {
    crate::analysis::machine::CondDepth::role(m.prim())
}

/// A binding's kind: `\outer` macro, primitive, and 0 undefined, 1 unknown, 2 other, 3 a parameter character.
pub type Kind = (bool, Option<crate::engine::builtins::Primitive>, u8);

/// [`Env::kind`] of a slot. `None` if the binding is not one meaning for sure.
pub fn kind_of(b: Option<&Binding>) -> Option<Kind> {
    match b {
        None => Some((false, None, 0)),
        Some(b) if b.may.is_some() || !b.certain => None,
        Some(b) => Some((
            outer_macro(&b.meaning),
            b.meaning.prim(),
            match b.meaning {
                Meaning::Undefined => 0,
                Meaning::Unknown => 1,
                Meaning::Char(_, crate::engine::tex::Catcode::Param) => 3,
                _ => 2,
            },
        )),
    }
}

/// Bits of a memo-log entry above the name, as in [`Row::seen`].
const PARTS: u32 = u32::MAX << PART;
/// The top four bits of an entry, [`Row::seen`]'s width.
const PART: u32 = u32::BITS - 4;
const LOGGED: u32 = 8 << PART;

/// Reads the log holds. A call that reads more cannot be summarized.
pub const READ_LOG: usize = 1 << 22;

/// Which part of a binding a read looked at.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum ReadKind {
    /// The meaning, with its flags and definition sites.
    Meaning,
    /// The value a register or parameter holds.
    Value,
    /// What assigning keeps: the binding without its value (an empty slot is a new register).
    Kept,
    /// Only whether the name has a meaning.
    Defined,
    /// Only whether the meaning opens, divides or closes a conditional (tex.web § 494).
    Skip,
    /// Only whether the name has definition sites, by which the dependency graph links to them. A
    /// package cache relinks the actual sites on replay.
    Defs,
    /// Only whether the meaning is a parameterless all-character macro that an `\edef` of the same
    /// name copies unread. A replay remakes that definition from the text it finds.
    Copy,
    /// Only what `\ifx` compares by: that it is a macro, or else the whole meaning (tex.web § 507).
    Shape,
}

impl ReadKind {
    pub const fn bit(self) -> u8 {
        1 << self as u8
    }

    /// Whether a load that wrote the parts `written` of a name reads this part as its own.
    /// Every part but the value is a view of the meaning.
    fn covered(self, written: u8) -> bool {
        match self {
            ReadKind::Value => written & ReadKind::Value.bit() != 0,
            _ => written & ReadKind::Meaning.bit() != 0,
        }
    }
}

/// The parts of a name that are views of its meaning ([`ReadKind::covered`]).
const MEANING_PARTS: u8 = !ReadKind::Value.bit();

/// What one load read and wrote ([`Env::watch_begin`]): the parts ([`ReadKind::bit`]) per name.
#[derive(Default, Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Touched {
    /// Read while the load had not written them for good.
    pub reads: Vec<(Sym, u8)>,
    pub writes: Vec<(Sym, u8)>,
    /// The parts of `writes` written for good: they hide the load's later reads.
    #[serde(default)]
    pub kept: Vec<(Sym, u8)>,
    /// What was read back after being written for good: the writer used it itself.
    #[serde(skip)]
    pub reread: Vec<(Sym, u8)>,
}

impl Touched {
    pub fn is_empty(&self) -> bool {
        self.reads.is_empty() && self.writes.is_empty()
    }

    /// Both, each list sorted by name.
    pub fn add(&mut self, more: &Touched) {
        let merged = |a: &[(Sym, u8)], b: &[(Sym, u8)]| {
            let mut all: std::collections::BTreeMap<Sym, u8> = a.iter().copied().collect();
            b.iter().for_each(|(sym, bits)| *all.entry(*sym).or_insert(0) |= bits);
            all.into_iter().collect::<Vec<_>>()
        };
        if !more.reads.is_empty() {
            self.reads = merged(&self.reads, &more.reads);
        }
        if !more.writes.is_empty() {
            self.writes = merged(&self.writes, &more.writes);
        }
        if !more.kept.is_empty() {
            self.kept = merged(&self.kept, &more.kept);
        }
        if !more.reread.is_empty() {
            self.reread = merged(&self.reread, &more.reread);
        }
    }
}

#[derive(Default, Clone)]
struct Watch {
    /// Since the last [`Env::watch_take`].
    read: LookupMap<u32, u8>,
    wrote: LookupMap<u32, u8>,
    /// Parts written for good since the load began: outside every group and path, or globally.
    kept: LookupMap<u32, u8>,
    /// Those of `kept` since the last take.
    held: LookupMap<u32, u8>,
    /// Parts read after they were written for good.
    reread: LookupMap<u32, u8>,
    /// Nothing is noted: a cache is serving the load, and its own reads and writes are not the load's.
    quiet: bool,
    /// Read parts a `\csname` added that a whole overwrite makes moot, as the recording's.
    moot: LookupMap<u32, u8>,
}

impl Watch {
    fn reads(&mut self, sym: u32, bits: u8) {
        if self.quiet {
            return;
        }
        self.moot.remove(&sym);
        let kept = self.kept.get(&sym).copied().unwrap_or(0);
        let own = if kept & ReadKind::Meaning.bit() != 0 { MEANING_PARTS } else { 0 } | kept & ReadKind::Value.bit();
        if bits & !own != 0 {
            *self.read.entry(sym).or_insert(0) |= bits & !own;
        }
        if bits & own != 0 {
            *self.reread.entry(sym).or_insert(0) |= bits & own;
        }
    }

    fn writes(&mut self, sym: u32, bits: u8, kept: bool) {
        if self.quiet {
            return;
        }
        *self.wrote.entry(sym).or_insert(0) |= bits;
        if kept {
            *self.kept.entry(sym).or_insert(0) |= bits;
            *self.held.entry(sym).or_insert(0) |= bits;
        }
    }

    fn take(&mut self) -> Touched {
        self.moot.clear();
        let sorted = |map: &mut LookupMap<u32, u8>| {
            let taken = std::mem::take(map).into_iter().filter(|(_, bits)| *bits != 0);
            let mut out: Vec<(Sym, u8)> = taken.map(|(sym, bits)| (Sym(sym), bits)).collect();
            out.sort();
            out
        };
        Touched {
            reads: sorted(&mut self.read),
            writes: sorted(&mut self.wrote),
            kept: sorted(&mut self.held),
            reread: sorted(&mut self.reread),
        }
    }
}

/// An integer a load computed from slots it has not written (its *leaves*), by TeX's arithmetic.
/// Where the value only flows into what the load leaves, a package cache stores the expression and
/// fills in the leaves from the state it is served into.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Expr {
    Leaf(Sym),
    Const(i64),
    Op(crate::engine::builtins::Arith, Rc<Expr>, Rc<Expr>),
    Neg(Rc<Expr>),
}

impl Expr {
    pub fn leaves(&self, out: &mut Vec<Sym>) {
        match self {
            Expr::Leaf(sym) => out.push(*sym),
            Expr::Const(_) => {}
            Expr::Op(_, a, b) => {
                a.leaves(out);
                b.leaves(out);
            }
            Expr::Neg(a) => a.leaves(out),
        }
    }

    /// The expression with each leaf renamed by `name`. `None` if a leaf has no name.
    pub fn renamed(&self, name: &dyn Fn(Sym) -> Option<Sym>) -> Option<Rc<Expr>> {
        Some(Rc::new(match self {
            Expr::Leaf(sym) => Expr::Leaf(name(*sym)?),
            Expr::Const(c) => Expr::Const(*c),
            Expr::Op(op, a, b) => Expr::Op(*op, a.renamed(name)?, b.renamed(name)?),
            Expr::Neg(a) => Expr::Neg(a.renamed(name)?),
        }))
    }

    /// Its value with each leaf from `leaf`. `None` if a leaf is unknown or TeX reports overflow
    /// (tex.web §§ 1238-1240).
    pub fn eval(&self, leaf: &dyn Fn(Sym) -> Option<i64>) -> Option<i64> {
        match self {
            Expr::Leaf(sym) => leaf(*sym),
            Expr::Const(n) => Some(*n),
            Expr::Op(op, a, b) => crate::engine::exec::int_arith(a.eval(leaf)?, b.eval(leaf)?, *op, false),
            Expr::Neg(a) => Some(crate::engine::value::wrap(-a.eval(leaf)?)),
        }
    }
}

/// Source of a hole's tokens: decimal digits of an integer, one character by code, or an input's text.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Src {
    Dec(Rc<Expr>),
    Chr(Rc<Expr>),
    TextOf(Sym),
}

impl Src {
    pub fn expr(&self) -> Option<&Rc<Expr>> {
        match self {
            Src::Dec(e) | Src::Chr(e) => Some(e),
            Src::TextOf(_) => None,
        }
    }
}

/// Tokens `at..at + len` of a replacement text stand for `src`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Hole {
    pub at: u32,
    pub len: u32,
    pub src: Src,
}

/// What a slot a load wrote holds, as a function of its leaves. The slot holds the concrete content.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Amb {
    Int(Rc<Expr>),
    Text(Vec<Hole>),
}

impl Amb {
    /// The slots it depends on, each with the part read of it.
    pub fn sources(&self, out: &mut Vec<(Sym, ReadKind)>) {
        let mut leaves = Vec::new();
        match self {
            Amb::Int(e) => e.leaves(&mut leaves),
            Amb::Text(holes) => {
                for hole in holes {
                    match &hole.src {
                        Src::TextOf(sym) => out.push((*sym, ReadKind::Meaning)),
                        src => src.expr().into_iter().for_each(|e| e.leaves(&mut leaves)),
                    }
                }
            }
        }
        out.extend(leaves.into_iter().map(|sym| (sym, ReadKind::Value)));
    }

    /// A text whose holes are all ambient characters: expanding it moves the tags along.
    pub fn tagged(&self) -> bool {
        matches!(self, Amb::Text(holes) if holes.iter().all(|h| !matches!(h.src, Src::Dec(_))))
    }
}

/// A test a load decided on its leaves, and its outcome.
pub type Guard = (Rc<Expr>, char, Rc<Expr>, bool);

/// A number scan of one integer quantity: its [`Expr`], value, and the exact reads it logged,
/// which [`Env::retract`] takes back when the consumer keeps the expression.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Scanned {
    pub expr: Rc<Expr>,
    pub value: i64,
    undo: Vec<(u32, u8)>,
    serial: u64,
}

/// Reads while a package cache is captured. Per slot: the parts read while still holding their
/// pre-load value, and the parts overwritten since. A group end restores both.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Reads {
    read: LookupMap<u32, u8>,
    written: LookupMap<u32, u8>,
    /// Slots assigned since the last [`Env::take_dirty`], in order.
    dirty: Vec<u32>,
    dirty_seen: LookupSet<u32>,
    /// Journal position, slot, the parts written when saved, and the saved binding's stamp.
    saved: Vec<(usize, u32, u8, u64)>,
    /// Slots the load copied pre-load text into. Reads depend on that text.
    carrying: LookupSet<u32>,
    /// The slot whose meaning is copied through. Reading it counts as that copy.
    copying: Option<u32>,
    /// Slots assigned since the segment began, and those whose text holds what they held then.
    touched: LookupSet<u32>,
    splices: LookupMap<u32, (usize, usize)>,
    /// Read parts from a `\csname` that a whole overwrite makes moot (`\cs_gset:cpn`).
    moot: LookupMap<u32, u8>,
    /// Slots whose content is a function of its leaves ([`Amb`]), and the slots it names. A plain
    /// read or a leaf write settles it into exact reads ([`Reads::settle`]).
    ambient: LookupMap<u32, Amb>,
    sources: LookupSet<u32>,
    guards: Vec<Guard>,
    /// Expressions whose exact reads were taken back. Each found a known integer the segment depends on.
    kept: Vec<Rc<Expr>>,
    /// Slots the last expression scan read exactly ([`Env::scanned`]). Once one is read again,
    /// the reads are no longer the scan's alone to take back.
    #[serde(skip)]
    pending: Vec<u32>,
    #[serde(skip)]
    serial: u64,
    #[serde(skip)]
    shared: bool,
    /// The reader accounts for the slot's [`Amb`] itself.
    #[serde(skip)]
    quiet: bool,
    /// Reads go unnoted while writes are noted ([`Env::pause_reads`]).
    paused: bool,
}

impl Reads {
    /// `amb`'s content was read or may change: the segment now depends on the exact leaves.
    fn settle(&mut self, amb: &Amb) {
        let mut sources = Vec::new();
        amb.sources(&mut sources);
        for (sym, kind) in sources {
            self.shared |= self.pending.contains(&sym.0);
            *self.read.entry(sym.0).or_insert(0) |= kind.bit();
        }
    }
}

/// The save stack where paths split. Groups open and close per path, so the stack is copied, not trailed.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Fork {
    trail: usize,
    /// Its index in [`Env::floors`].
    level: usize,
    /// Whether several paths continued from it ([`Env::part`]).
    parted: bool,
    /// Where its part of [`Env::undo`] begins: the group stack's, the save stack's.
    undo: (usize, usize),
    /// The groups open where the paths split.
    depth: usize,
    corr: Option<Rc<Corr>>,
}

impl Fork {
    /// The groups open where the paths split.
    pub fn depth(&self) -> usize {
        self.depth
    }
}

/// [`Env::undo`] logs: one per stack, so a pop cancels the push before it.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Undo {
    marks: Vec<MarkUndo>,
    journal: Vec<JournalUndo>,
    /// Per open fork, innermost last: the logs' lengths when it was made.
    floors: Vec<(usize, usize)>,
}

/// How to undo one change to the group stack.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
enum MarkUndo {
    Push,
    Pop(Mark),
    /// The innermost mark before a change in place.
    Set(Mark),
    /// The whole stack before a change of several marks.
    All(Rc<Vec<Mark>>),
}

/// How to undo one change to the save stack.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
enum JournalUndo {
    Push,
    Pop(Entry),
    /// The entry that stood at this place.
    Set(usize, Entry),
    All(Journal),
}

/// Logs past this since the enclosing fork fold into one entry when an inner fork ends: a loop under
/// an open fork opens and ends one per round.
const UNDO_FOLD: usize = 64;

/// What one path did to the bindings, relative to its [`Fork`].
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct PathEnv {
    pub slots: Changed,
    journal: Journal,
    marks: Rc<Vec<Mark>>,
    corr: Option<Rc<Corr>>,
    /// The fewest groups the path was in since the fork. Those and their saves belong to the fork.
    low: usize,
}

impl PathEnv {
    /// Names this path and `other` (same fork) bind differently.
    pub fn differing(&self, other: &PathEnv, walked: &Walked) -> Vec<Sym> {
        self.differing_over(other, |_| None, walked)
    }

    /// Like [`PathEnv::differing`], comparing a name only one path changed with its binding at the fork (`base`).
    /// One changed back to the same binding does not differ.
    pub fn differing_over(
        &self,
        other: &PathEnv,
        base: impl Fn(u32) -> Option<Option<Binding>>,
        walked: &Walked,
    ) -> Vec<Sym> {
        let differs = |k: u32, b: &Option<Binding>| base(k).is_none_or(|old| !same_slot(&old, b));
        // Shared subtrees bind their names alike.
        (self.slots.pairs(&other.slots, |s| Changed::settled(s, u32::MAX), walked).into_iter())
            .filter(|&(k, mine, theirs)| match (mine, theirs) {
                (Some((m, _)), Some((t, _))) => !same_slot(m, t),
                (Some((b, _)), None) | (None, Some((b, _))) => differs(k, b),
                (None, None) => false,
            })
            .map(|(k, ..)| Sym(k))
            .collect()
    }

    /// Whether both paths bind `sym` alike: neither changed it, or both to the same binding.
    pub fn binds_alike(&self, other: &PathEnv, sym: Sym) -> bool {
        match (self.slots.get(&sym.0), other.slots.get(&sym.0)) {
            (Some((x, _)), Some((y, _))) => same_slot(x, y),
            (x, y) => x.is_none() && y.is_none(),
        }
    }

    /// How many slots the path changed since its fork.
    pub fn len(&self) -> usize {
        self.slots.size()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// The binding the path gave `sym` since its fork, if it changed it.
    pub fn changed(&self, sym: Sym) -> Option<&Binding> {
        self.slots.get(&sym.0).and_then(|(binding, _)| binding.as_ref())
    }

    /// The names the path changed since its fork.
    pub fn syms(&self, walked: &Walked) -> Vec<Sym> {
        self.slots.keys(walked).map(|&s| Sym(s)).collect()
    }
}

/// `partition_point` galloping back from the end. Marks asked about are mostly recent, so this
/// touches only the log's tail: its cost is the log of the distance, not of the log.
fn partition_from_end<T>(list: &[T], before: impl Fn(&T) -> bool) -> usize {
    let (mut hi, mut step) = (list.len(), 1);
    while hi > 0 && !before(&list[hi - 1]) {
        let lo = hi.saturating_sub(step);
        if before(&list[lo]) {
            return lo + 1 + list[lo + 1..hi].partition_point(&before);
        }
        (hi, step) = (lo, step * 2);
    }
    hi
}

/// `names` sorted, each once. A bitset drops the repeats before the sort, as loops repeat names.
fn distinct_sorted(names: Vec<u32>) -> Vec<u32> {
    // A short list sorts as it is: the bitset is as long as its highest name.
    const SHORT: usize = 64;
    let mut out = if names.len() <= SHORT {
        names
    } else {
        let mut seen = vec![0u64; names.iter().max().map_or(0, |&m| m as usize / 64 + 1)];
        names
            .iter()
            .copied()
            .filter(|&n| {
                let (word, bit) = (n as usize / 64, 1u64 << (n % 64));
                let new = seen[word] & bit == 0;
                seen[word] |= bit;
                new
            })
            .collect()
    };
    out.sort_unstable();
    out.dedup();
    out
}

/// A history of writes ([`Env::write_of`]). Each default one is new.
#[derive(Debug, Clone)]
struct Epoch(u64);

impl Default for Epoch {
    fn default() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Epoch(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }
}

impl Env {
    pub fn with_capacity(n: usize) -> Self {
        Self {
            slots: crate::fixed::Chunked::filled(n, None),
            level: crate::fixed::Chunked::filled(n, 0),
            trailed: crate::fixed::Chunked::filled(n, NONE),
            stamp: crate::fixed::Stamps::filled(n, 0),
            ..Default::default()
        }
    }

    /// `n` slots from `numbers` (values of names in order) and `bindings`, as [`Env::set`] would
    /// leave them globally, but unlogged and with one stamp: no mark is older than a kernel.
    pub fn holding<V: Iterator<Item = Value>>(
        n: usize,
        numbers: impl Iterator<Item = (u32, usize, V)>,
        bindings: impl Iterator<Item = (u32, Binding)>,
    ) -> Self {
        let stamp = crate::fixed::Stamps::filled(n, 1);
        let mut env = Env { stamp, ..Env::with_capacity(n) };
        for (first, len, mut values) in numbers {
            env.assignments += len as u64;
            env.slots.over(first as usize, len, |slots| {
                for (slot, value) in slots.iter_mut().zip(&mut values) {
                    *slot = Some(Binding { value, ..Binding::builtin(Meaning::Unknown) });
                }
            });
        }
        for (i, binding) in bindings {
            env.assignments += 1;
            env.slots[i as usize] = Some(Binding { global: true, ..binding });
        }
        (env.effective, env.slot_changes) = (env.assignments, env.assignments);
        env
    }

    #[inline]
    fn grow(&mut self, sym: Sym) {
        let n = sym.0 as usize + 1;
        if self.slots.len() < n {
            self.slots.resize(n, None);
            self.level.resize(n, 0);
            self.trailed.resize(n, NONE);
            self.stamp.resize(n);
        }
    }

    /// The primitive `sym` is a copy of, or `sym`. A copy given a new meaning counts as itself.
    pub fn identity(&self, sym: Sym) -> Sym {
        match self.aliases.get(&sym) {
            Some(&original) if matches!(self.get(sym).map(|b| &b.meaning), Some(Meaning::Primitive(_))) => original,
            _ => sym,
        }
    }

    /// The open groups, outermost first: kind, where opened, and whether it is widened.
    pub fn group_stack(&self) -> impl DoubleEndedIterator<Item = (GroupKind, crate::engine::tex::Span, bool)> + '_ {
        self.marks.iter().map(|m| (m.kind, m.opened, m.many))
    }

    /// The names a join left paired ([`Corr`]), and how many arm rows pair them.
    pub fn paired(&self) -> (Vec<Sym>, usize) {
        self.corr.as_ref().map_or((Vec::new(), 0), |c| (c.syms.iter().map(|&s| Sym(s)).collect(), c.arms.len()))
    }

    #[inline]
    /// The binding without its value: a read of its meaning only.
    pub fn kept(&self, sym: Sym) -> Option<&Binding> {
        self.log_meaning_read(sym);
        self.peek(sym.0)
    }

    /// The whole binding: its meaning and its value.
    pub fn get(&self, sym: Sym) -> Option<&Binding> {
        self.log_read(sym);
        if self.noting.get() {
            self.note_read(sym, ReadKind::Meaning);
            self.note_read(sym, ReadKind::Value);
        }
        self.slot_again(sym)
    }

    #[inline]
    /// The first `n` bindings, sharing their chunks, read as [`Env::get`] reads each.
    pub fn bindings(&self, n: usize) -> crate::fixed::Chunked<Option<Binding>> {
        if self.tracking.get() && !self.reads.borrow().paused {
            (0..n as u32).for_each(|i| _ = self.get(Sym(i)));
        } else {
            // Every name at once: the records around cannot tell them apart.
            self.memo_odd();
            if self.logging() {
                self.log_over();
            }
        }
        self.slots.clone()
    }

    /// [`Env::slot`] right after [`Env::log_read`] of `sym`: the second read is only counted.
    #[inline]
    fn slot_again(&self, sym: Sym) -> Option<&Binding> {
        self.counts.set(self.counts.get() + (self.logs.get() & MEMO & ONES));
        self.peek(sym.0)
    }

    pub fn slot(&self, sym: Sym) -> Option<&Binding> {
        self.memo_read(sym.0, true);
        self.peek(sym.0)
    }

    /// The slot `sym` holds, not logged as a read.
    pub fn peek(&self, sym: u32) -> Option<&Binding> {
        self.slots.get(sym as usize).and_then(|s| s.as_ref())
    }

    /// Every macro and its text, not logged as read.
    pub fn macros(&self) -> impl Iterator<Item = (Sym, &[crate::engine::tex::Token])> {
        let bound = self.slots.iter().enumerate();
        bound.filter_map(|(i, b)| Some((Sym(i as u32), &b.as_ref()?.meaning.as_macro()?.replacement_text[..])))
    }

    /// Every bound name. Sweeps a family of names, such as all registers when a number is unknown.
    pub fn bound(&self) -> Vec<Sym> {
        self.memo_odd();
        self.slots.iter().enumerate().filter(|(_, s)| s.is_some()).map(|(i, _)| Sym(i as u32)).collect()
    }

    /// A register's value as a number, without recording a read.
    pub fn slot_value(&self, sym: Sym) -> Option<i64> {
        self.slot(sym).and_then(|b| b.value.as_int())
    }

    /// Records a read of `kind` of `sym`, unless the load already overwrote that part.
    #[cold]
    pub fn note_read(&self, sym: Sym, kind: ReadKind) {
        if !self.noting.get() || self.reads.borrow().paused {
            return;
        }
        if let Some(watch) = self.watch.borrow_mut().last_mut() {
            // The meaning of an undefined name says only that it is undefined.
            let undefined = || self.peek(sym.0).is_none_or(|b| matches!(b.meaning, Meaning::Undefined));
            let kind = if kind != ReadKind::Value && undefined() { ReadKind::Defined } else { kind };
            watch.reads(sym.0, kind.bit());
        }
        self.note_seen(sym, kind);
    }

    /// A read the analysis makes for itself, which TeX's code does not make: a recording keys on
    /// it, a load's footprint does not hold it.
    fn note_seen(&self, sym: Sym, kind: ReadKind) {
        if !self.tracking.get() {
            return;
        }
        let mut reads = self.reads.borrow_mut();
        if reads.paused {
            return;
        }
        reads.moot.remove(&sym.0);
        reads.shared |= kind == ReadKind::Value && reads.pending.contains(&sym.0);
        if !reads.quiet && !reads.ambient.is_empty() {
            let looked = match reads.ambient.get(&sym.0) {
                Some(Amb::Int(_)) => kind == ReadKind::Value,
                Some(Amb::Text(_)) => matches!(kind, ReadKind::Meaning | ReadKind::Kept | ReadKind::Copy),
                None => false,
            };
            if looked && let Some(amb) = reads.ambient.remove(&sym.0) {
                reads.settle(&amb);
            }
        }
        let kind = match kind {
            ReadKind::Meaning if reads.copying == Some(sym.0) => ReadKind::Copy,
            kind => kind,
        };
        let written = reads.written.get(&sym.0).copied().unwrap_or(0);
        let covered = kind.covered(written)
            && !(matches!(kind, ReadKind::Meaning | ReadKind::Copy) && reads.carrying.contains(&sym.0));
        if !covered {
            *reads.read.entry(sym.0).or_insert(0) |= kind.bit();
        }
    }

    fn drop_moot(&self, sym: u32) {
        if !self.noting.get() {
            return;
        }
        if let Some(watch) = self.watch.borrow_mut().last_mut()
            && let Some(bits) = watch.moot.remove(&sym)
            && let Some(read) = watch.read.get_mut(&sym)
        {
            *read &= !bits;
        }
        if !self.tracking.get() {
            return;
        }
        let mut reads = self.reads.borrow_mut();
        let Some(bits) = reads.moot.remove(&sym) else { return };
        if let Some(read) = reads.read.get_mut(&sym) {
            *read &= !bits;
            if *read == 0 {
                reads.read.remove(&sym);
            }
        }
    }

    /// The parts of `sym` read so far, for [`Env::moot_reads`]: by the recording, by the load watched.
    pub fn read_parts(&self, sym: Sym) -> (u8, u8) {
        if !self.noting.get() {
            return (0, 0);
        }
        let watched = self.watch.borrow().last().and_then(|w| w.read.get(&sym.0).copied()).unwrap_or(0);
        (self.reads.borrow().read.get(&sym.0).copied().unwrap_or(0), watched)
    }

    /// Drops the parts of `sym` read since `before` ([`Env::read_parts`]) if its meaning is
    /// overwritten for good (globally or outside every group) before any read.
    pub fn moot_reads(&self, sym: Sym, (before, watched): (u8, u8)) {
        if !self.noting.get() || self.paths > 0 {
            return;
        }
        if let Some(watch) = self.watch.borrow_mut().last_mut() {
            let added = watch.read.get(&sym.0).copied().unwrap_or(0) & !watched;
            if added != 0 {
                watch.moot.insert(sym.0, added);
            }
        }
        if !self.tracking.get() {
            return;
        }
        let mut reads = self.reads.borrow_mut();
        let added = reads.read.get(&sym.0).copied().unwrap_or(0) & !before;
        if added != 0 {
            reads.moot.insert(sym.0, added);
        }
    }

    fn note_write(&self, sym: u32, bits: u8) {
        if !self.noting.get() {
            return;
        }
        if let Some(watch) = self.watch.borrow_mut().last_mut() {
            watch.writes(sym, bits, self.paths == 0 && self.marks.is_empty());
        }
        if !self.tracking.get() {
            return;
        }
        let mut reads = self.reads.borrow_mut();
        if reads.dirty_seen.insert(sym) {
            reads.dirty.push(sym);
        }
        // Paths of an undecided conditional rewind, so their writes are no reason to stop recording reads.
        if self.paths == 0 {
            *reads.written.entry(sym).or_insert(0) |= bits;
        }
    }

    /// Reads since the last call. Starts a new record. Writes stay known.
    pub fn take_read_marks(&self) -> Vec<(Sym, u8)> {
        let mut reads = self.reads.borrow_mut();
        reads.moot.clear();
        let read = std::mem::take(&mut reads.read);
        drop(reads);
        let mut out: Vec<(Sym, u8)> = read.into_iter().map(|(sym, bits)| (Sym(sym), bits)).collect();
        out.sort_by_key(|(sym, _)| *sym);
        out
    }

    /// Slots assigned since the last call, in order, with their written parts.
    pub fn take_dirty(&self) -> Vec<(Sym, u8)> {
        let mut reads = self.reads.borrow_mut();
        reads.dirty_seen.clear();
        let dirty = std::mem::take(&mut reads.dirty);
        dirty.into_iter().map(|sym| (Sym(sym), reads.written.get(&sym).copied().unwrap_or(0))).collect()
    }

    /// Whether the recorded load assigned `sym`'s meaning. Always true on a path of an undecided
    /// conditional, whose writes are not recorded.
    pub fn meaning_written(&self, sym: Sym) -> bool {
        self.paths > 0
            || self.reads.borrow().written.get(&sym.0).is_some_and(|bits| bits & ReadKind::Meaning.bit() != 0)
    }

    /// Records that parts `bits` of `sym` were written, as a replayed load did.
    pub fn mark_written(&self, sym: Sym, bits: u8) {
        *self.reads.borrow_mut().written.entry(sym.0).or_insert(0) |= bits;
    }

    /// While `sym`'s meaning is copied through, its reads are [`ReadKind::Copy`].
    pub fn set_copying(&self, sym: Option<Sym>) {
        self.reads.borrow_mut().copying = sym.map(|s| s.0);
    }

    /// Whether reading `sym`'s meaning depends on the pre-load state: unwritten, or holding copied pre-load text.
    pub fn meaning_fresh(&self, sym: Sym) -> bool {
        let reads = self.reads.borrow();
        !self.meaning_written(sym) || reads.carrying.contains(&sym.0)
    }

    /// Records that `sym` now holds text from before the load.
    pub fn note_carrying(&self, sym: Sym) {
        if self.tracking.get() {
            self.reads.borrow_mut().carrying.insert(sym.0);
        }
    }

    pub fn carries(&self, sym: Sym) -> bool {
        self.reads.borrow().carrying.contains(&sym.0)
    }

    pub fn carrying(&self) -> Vec<Sym> {
        let mut out: Vec<Sym> = self.reads.borrow().carrying.iter().map(|&s| Sym(s)).collect();
        out.sort();
        out
    }

    /// Where `sym`'s segment-start text sits in its current text, if it still does: unassigned (at 0,
    /// the whole `len`), or only copied.
    pub fn splice_of(&self, sym: Sym, len: usize) -> Option<(usize, usize)> {
        let reads = self.reads.borrow();
        match reads.splices.get(&sym.0) {
            Some(&splice) => Some(splice),
            None if !reads.touched.contains(&sym.0) => Some((0, len)),
            None => None,
        }
    }

    /// Where a copy put that text, if one did and nothing was assigned since.
    pub fn splice(&self, sym: Sym) -> Option<(usize, usize)> {
        self.reads.borrow().splices.get(&sym.0).copied()
    }

    pub fn set_splice(&self, sym: Sym, at: usize, len: usize) {
        if self.tracking.get() {
            self.reads.borrow_mut().splices.insert(sym.0, (at, len));
        }
    }

    /// Whether a load is recorded on one path. Only there values are kept as functions of leaves,
    /// and its writes are recorded ([`Env::note_write`]).
    pub fn symbolic(&self) -> bool {
        self.tracking.get() && self.paths == 0
    }

    /// What the content of `sym` is as a function of the load's leaves, if the load made it one.
    pub fn amb(&self, sym: Sym) -> Option<Amb> {
        self.reads.borrow().ambient.get(&sym.0).cloned()
    }

    /// The load left `sym` holding `amb` if `holds`, said after the write. Otherwise, or if a rewind
    /// may undo it or `amb` names a slot already written, `amb`'s slots are read exactly.
    pub fn set_amb(&self, sym: Sym, amb: Amb, holds: bool) {
        if !self.tracking.get() {
            return;
        }
        let symbolic = self.symbolic();
        let mut reads = self.reads.borrow_mut();
        let mut sources = Vec::new();
        amb.sources(&mut sources);
        let written = |reads: &Reads, (s, kind): &(Sym, ReadKind)| {
            reads.written.get(&s.0).copied().unwrap_or(0) & kind.bit() != 0
        };
        if !holds || !symbolic || sources.iter().any(|source| written(&reads, source)) {
            return reads.settle(&amb);
        }
        reads.sources.extend(sources.into_iter().map(|(s, _)| s.0));
        reads.ambient.insert(sym.0, amb);
    }

    /// A served segment left `sym` holding `amb`. Unless a later served segment wrote a slot it names,
    /// this one holds it too.
    pub fn restore_amb(&self, sym: Sym, amb: Amb) {
        let mut reads = self.reads.borrow_mut();
        let mut sources = Vec::new();
        amb.sources(&mut sources);
        if sources.iter().all(|(s, kind)| reads.written.get(&s.0).copied().unwrap_or(0) & kind.bit() == 0) {
            reads.sources.extend(sources.into_iter().map(|(s, _)| s.0));
            reads.ambient.insert(sym.0, amb);
        }
    }

    /// What `amb` names is read exactly: its consumer could not keep it as a function.
    pub fn settle_amb(&self, amb: &Amb) {
        if self.tracking.get() {
            self.reads.borrow_mut().settle(amb);
        }
    }

    /// Reads of slots with an [`Amb`] while `on` are the reader's to account for.
    pub fn quiet(&self, on: bool) {
        self.reads.borrow_mut().quiet = on;
    }

    /// Whether `sym` holds a text of tagged ambient characters ([`Amb::tagged`]).
    pub fn tagged(&self, sym: Sym) -> bool {
        self.tracking.get() && self.reads.borrow().ambient.get(&sym.0).is_some_and(Amb::tagged)
    }

    /// The meaning, read to expand or `\let`-copy it. Tagged ambient text stays a function of its characters.
    pub fn meaning_to_move(&self, sym: Sym) -> Meaning {
        let tagged = self.tagged(sym);
        let quiet = tagged && !std::mem::replace(&mut self.reads.borrow_mut().quiet, true);
        let meaning = self.meaning(sym);
        if quiet {
            self.quiet(false);
        }
        meaning
    }

    /// Before reading the integer `sym`: its expression, the load's function of its leaves, or the slot
    /// itself while unwritten. `None` if no load is recorded or a rewind may undo the read. [`Env::scanned`] completes
    /// it.
    pub fn scanning(&self, sym: Sym) -> Option<Scanned> {
        if !self.symbolic() {
            return None;
        }
        let reads = self.reads.borrow();
        let bit = ReadKind::Value.bit();
        let expr = match reads.ambient.get(&sym.0) {
            Some(Amb::Int(expr)) => expr.clone(),
            Some(Amb::Text(_)) => return None,
            None if reads.written.get(&sym.0).copied().unwrap_or(0) & bit == 0 => Rc::new(Expr::Leaf(sym)),
            None => return None,
        };
        let mut leaves = Vec::new();
        expr.leaves(&mut leaves);
        // The exact reads this adds are its own to take back.
        let undo = leaves.iter().filter(|s| reads.read.get(&s.0).copied().unwrap_or(0) & bit == 0);
        let undo = undo.map(|s| (s.0, bit)).collect();
        Some(Scanned { expr, value: 0, undo, serial: 0 })
    }

    /// After the read [`Env::scanning`] prepared gave `value`. The slot's function stands again for the consumer to
    /// keep or not.
    pub fn scanned(&self, mut scanned: Scanned, sym: Sym, value: i64) -> Scanned {
        let mut reads = self.reads.borrow_mut();
        if !matches!(*scanned.expr, Expr::Leaf(_)) {
            reads.ambient.insert(sym.0, Amb::Int(scanned.expr.clone()));
        }
        // From here on a read of the slot or of a leaf is someone else's.
        reads.serial += 1;
        reads.pending = scanned.undo.iter().map(|(s, _)| *s).chain([sym.0]).collect();
        reads.shared = false;
        (scanned.value, scanned.serial) = (value, reads.serial);
        scanned
    }

    /// The consumer keeps `scanned`'s expression, and its exact reads are taken back. Only if no other
    /// scan came and nothing read those slots since; else `false`.
    pub fn retract(&self, scanned: &Scanned) -> bool {
        let mut reads = self.reads.borrow_mut();
        if !self.symbolic() || reads.serial != scanned.serial || reads.shared {
            return false;
        }
        reads.pending.clear();
        reads.kept.push(scanned.expr.clone());
        for (sym, bits) in &scanned.undo {
            if let Some(read) = reads.read.get_mut(sym) {
                *read &= !bits;
                if *read == 0 {
                    reads.read.remove(sym);
                }
            }
        }
        true
    }

    /// Whether the load recorded wrote `kind` of `sym` since tracking began.
    pub fn written_part(&self, sym: Sym, kind: ReadKind) -> bool {
        self.reads.borrow().written.get(&sym.0).copied().unwrap_or(0) & kind.bit() != 0
    }

    /// An expression a served segment kept in place of exact reads ([`Env::take_guards`]).
    pub fn keep(&self, expr: Rc<Expr>) {
        if self.tracking.get() {
            self.reads.borrow_mut().kept.push(expr);
        }
    }

    /// A test the load decided on its leaves.
    pub fn guard(&self, guard: Guard) {
        self.reads.borrow_mut().guards.push(guard);
    }

    /// Tests decided and expressions kept since the last call.
    pub fn take_guards(&self) -> (Vec<Guard>, Vec<Rc<Expr>>) {
        let mut reads = self.reads.borrow_mut();
        (std::mem::take(&mut reads.guards), std::mem::take(&mut reads.kept))
    }

    /// A segment begins: nothing is assigned since.
    pub fn begin_segment(&self) {
        let mut reads = self.reads.borrow_mut();
        reads.touched.clear();
        reads.splices.clear();
    }

    /// Stop recording and forget what was recorded.
    pub fn end_tracking(&self) {
        self.tracking.set(false);
        self.noting.set(!self.watch.borrow().is_empty());
        *self.reads.borrow_mut() = Reads::default();
    }

    /// Logs a read of all of `sym`, for both logs.
    #[inline]
    fn log_read(&self, sym: Sym) {
        self.touch(sym.0);
        self.log_parts(sym.0, WHOLE | NAMED);
    }

    /// Logs a read of `want` ([`SEEN`], [`NAMED`]) of `sym` in the running logs, and counts it toward their bounds.
    #[inline]
    fn log_parts(&self, sym: u32, want: u64) {
        let on = self.logs.get();
        if on == 0 {
            return;
        }
        let generations = |half: u64| if want & half != 0 { half & !SEEN } else { 0 };
        let want = want & on;
        let count = self.counts.get() + (want & ONES);
        self.counts.set(count);
        let missing = self.rows.unseen(sym) & ((generations(MEMO) | generations(NAMES)) & on | want);
        if missing | (count + FULL) & (ONES << 31) != 0 {
            self.log_new(sym, want, missing);
        }
    }

    /// [`Env::log_parts`] of a read some log has to take.
    #[cold]
    #[inline(never)]
    fn log_new(&self, sym: u32, want: u64, missing: u64) {
        let mark = self.rows.note(sym, want);
        if self.counted(MEMO) > READ_LOG {
            let mut memo = self.memo.borrow_mut();
            memo.full = true;
            self.recount(MEMO);
            memo.reads.clear();
            memo.parts.clear();
            self.rows.begin(MEMO);
        } else if missing & MEMO != 0 {
            let mut memo = self.memo.borrow_mut();
            if !memo.full {
                memo.reads.push(u64::from(mark) << 32 | (want & SEEN & MEMO) << PART | u64::from(sym));
            }
        }
        if self.counted(NAMES) > READ_LOG {
            self.log_over();
        } else if missing & NAMES != 0 {
            self.read_log.borrow_mut().push((sym, self.stamp_of(Sym(sym))));
        }
    }

    /// The log ran over: later reads are not listed.
    fn log_over(&self) {
        self.read_span(self.recount(NAMES).min(READ_LOG));
        self.read_log.borrow_mut().clear();
        self.rows.begin(NAMES);
        self.switch(NAMES, false);
        self.log_full.set(true);
    }

    /// The reads the log `half` took since it was cleared.
    fn counted(&self, half: u64) -> usize {
        ((self.counts.get() & half) / (half & ONES)) as usize
    }

    /// The log `half` is cleared. Gives how many reads it took.
    fn recount(&self, half: u64) -> usize {
        let count = self.counted(half);
        self.counts.set(self.counts.get() & !half);
        count
    }

    /// Turns a part of [`Env::logs`] on or off.
    fn switch(&self, part: u64, on: bool) {
        self.logs.set(self.logs.get() & !part | if on { part } else { 0 });
    }

    /// Logs every name read (`on`), or stops and forgets the log. While a fork is open, a path set
    /// aside keeps running for records begun in it.
    pub fn log_reads(&self, on: bool) {
        if !self.floors.is_empty() && !self.log_full.get() {
            return self.switch(NAMES, on || self.logging());
        }
        self.switch(NAMES, on);
        self.log_full.set(false);
        if !on {
            self.read_span(self.recount(NAMES));
            self.read_log.borrow_mut().clear();
            self.rows.begin(NAMES);
        }
    }

    /// Logs a read of `sym`'s meaning, or of all of it (`value`), for the call memo alone.
    #[inline]
    fn memo_read(&self, sym: u32, value: bool) {
        self.touch(sym);
        self.memo_log(sym, value);
    }

    /// [`Env::memo_read`] without using the slot.
    #[inline]
    fn memo_log(&self, sym: u32, value: bool) {
        self.log_parts(sym, if value { WHOLE } else { MEANING });
    }

    /// What a reader sees that looks only for `\outer` (tex.web § 336), a conditional in skipped text
    /// (§ 494), or definedness.
    pub fn kind(&self, sym: u32) -> Option<Kind> {
        kind_of(self.peek(sym))
    }

    /// The slot, for a reader of its [`Env::kind`] alone.
    pub fn slot_kind(&self, sym: Sym) -> Option<&Binding> {
        // a kept state is compared by less than the kind ([`Env::kind_alike`]), a trial's answer by all of it
        match self.own {
            None => self.touch(sym.0),
            Some(_) => self.touch_kind(sym.0),
        }
        self.memo_log_kind(sym.0)
    }

    /// Logs a read of `sym`'s kind alone: a macro redefined as another macro reads the same.
    #[inline]
    pub fn memo_log_kind(&self, sym: u32) -> Option<&Binding> {
        let b = self.peek(sym);
        if self.memo_recording() {
            self.log_parts(sym, if kind_of(b).is_some() { KIND } else { WHOLE });
        }
        b
    }

    /// Notes `sym` as read or written now. Every read goes through [`Env::memo_read`] and
    /// every write through [`Env::log`], a group end's restores too.
    #[inline]
    fn touch(&self, sym: u32) {
        if self.touched.on() && self.own_since(sym as usize) == 0 {
            match self.testing.0.get() == Some(sym) {
                true => self.tested.put(sym as usize, self.touched.now()),
                false => self.touched.note(sym as usize),
            }
        }
    }

    /// The number `sym` stands for as a macro without parameters whose text is digits only.
    pub fn digits_of(&self, sym: Sym) -> Option<i64> {
        let b = self.peek(sym.0).filter(|b| b.certain && b.may.is_none())?;
        let Meaning::Macro(m) = &b.meaning else { return None };
        let digit = |t: &Token| match t.tok {
            Tok::Chr(d @ '0'..='9', Catcode::Other) => Some(i64::from(d as u8 - b'0')),
            _ => None,
        };
        let text = &m.replacement_text;
        (m.plain() && (1..=9).contains(&text.len())).then_some(())?;
        text.iter().try_fold(0, |n, t| Some(n * 10 + digit(t)?))
    }

    /// The side of a number test scanned as `sym` alone decided it as `test` says, or (`None`) decided nothing kept:
    /// its reads are then whole reads after all.
    pub fn tested_as(&self, sym: Sym, test: Option<(char, i64, bool, bool)>) {
        if !self.touched.on() || self.own_since(sym.0 as usize) != 0 {
            return;
        }
        // Each state a run keeps takes the tests before it: a run that keeps none holds few.
        let mut tests = self.tested.tests.borrow_mut();
        match test.filter(|_| tests.len() < 1 << 12) {
            Some((relation, other, left, out)) => tests.push((sym.0, relation, other, left, out, self.touched.now())),
            None => self.touched.note(sym.0 as usize),
        }
    }

    /// Notes `sym` as read by its kind alone ([`Env::kind_touched`]).
    #[inline]
    fn touch_kind(&self, sym: u32) {
        if self.kind_touched.on() && self.own_since(sym as usize) == 0 {
            self.kind_touched.note(sym as usize);
        }
    }

    /// From now on a write is no use, and nor is a read of what was written since ([`Env::own`]). A copy knows what was.
    pub fn note_own(&mut self) {
        self.own.get_or_insert_default();
    }

    /// [`Env::own`] of slot `i`.
    #[inline]
    fn own_since(&self, i: usize) -> u32 {
        self.own.as_ref().and_then(|own| own.get(i)).map_or(0, |d| *d)
    }

    fn set_own(&mut self, i: usize, since: u32) {
        if let Some(own) = self.own.as_mut().filter(|own| own.get(i).map_or(0, |d| *d) != since) {
            if own.len() <= i {
                own.resize(i + 1, 0);
            }
            own[i] = since;
        }
    }

    /// Whether reads go to the read log of running records.
    pub fn logging(&self) -> bool {
        self.logs.get() & NAMES != 0
    }

    /// Now, for [`Env::changed_since`].
    pub fn moment(&self) -> Moment {
        Moment(self.rows.id, self.rows.clock)
    }

    /// When `sym`'s slot last changed.
    pub fn last_change(&self, sym: u32) -> Moment {
        Moment(self.rows.id, self.rows.rows.borrow().get(sym as usize).map_or(0, |r| r.wrote))
    }

    /// Whether a name's slot may hold another binding than at `then`. No for one no write, group end,
    /// refinement or path switch changed.
    pub fn changed_since(&self, then: Moment) -> impl Fn(u32) -> bool {
        let rows = self.rows.rows.borrow();
        let known = then.0 == self.rows.id;
        move |sym| !known || rows.get(sym as usize).is_some_and(|r| r.wrote > then.1)
    }

    /// A kept call effect is applied: the logs take the reads its run made, so records around it see the same.
    pub fn replay_reads(&self, memo: impl Iterator<Item = (u32, bool)> + Clone, kinds: &[u32], logged: &[Sym]) {
        for &sym in kinds {
            self.touch_kind(sym);
            self.memo_log_kind(sym);
        }
        if self.noting.get() {
            for (sym, value) in memo.clone() {
                self.note_read(Sym(sym), ReadKind::Meaning);
                if value {
                    self.note_read(Sym(sym), ReadKind::Value);
                }
            }
        }
        if self.touched.on.get() {
            memo.clone().for_each(|(sym, _)| self.touch(sym));
        }
        memo.for_each(|(sym, value)| self.log_parts(sym, if value { WHOLE } else { MEANING }));
        logged.iter().for_each(|sym| self.log_parts(sym.0, NAMED));
    }

    /// A change no assignment replays: a running record keeps no effect.
    pub fn memo_odd(&self) {
        if self.memo_recording() {
            self.memo.borrow_mut().odd += 1;
        }
    }

    /// Whether the log ran over: no open record keeps its effect.
    pub fn memo_full(&self) -> bool {
        self.memo.borrow().full
    }

    pub fn memo_odds(&self) -> u64 {
        self.memo.borrow().odd
    }

    /// A record whose effect may be kept begins: the log runs, and pre-write values are logged again.
    pub fn memo_open(&mut self) -> MemoMark {
        self.switch(MEMO, true);
        let memo = self.memo.get_mut();
        memo.floor = memo.end();
        self.rows.begin(MEMO);
        let began = Moment(self.rows.id, self.rows.clock);
        MemoMark {
            began,
            reads: memo.reads.len(),
            pre: memo.end(),
            globals: memo.globals.len(),
            locals: memo.locals.len(),
        }
    }

    /// Where the logs stand at a list operation's start or end. The next read is logged even if the last was the same.
    pub fn memo_at(&self) -> [usize; 3] {
        self.rows.begin(MEMO);
        let memo = self.memo.borrow();
        [memo.reads.len(), memo.globals.len(), memo.locals.len()]
    }

    /// The names read and those written between two [`Env::memo_at`], sorted.
    pub fn memo_between(&self, [from, to]: [[usize; 3]; 2]) -> Option<[Vec<u32>; 2]> {
        let memo = self.memo.borrow();
        let mut reads: Vec<u32> = memo.reads.get(from[0]..to[0])?.iter().map(|&r| r as u32 & !PARTS).collect();
        let mut writes = memo.globals.get(from[1]..to[1])?.to_vec();
        writes.extend(memo.locals.get(from[2]..to[2])?);
        for v in [&mut reads, &mut writes] {
            v.sort_unstable();
            v.dedup();
        }
        (!memo.full).then_some([reads, writes])
    }

    /// Whether a call is being recorded for a kept effect.
    pub fn memo_recording(&self) -> bool {
        self.logs.get() & MEMO != 0
    }

    pub fn memo_floor(&mut self, floor: Option<MemoMark>) {
        match floor {
            Some(m) => self.memo.get_mut().floor = m.pre,
            None => {
                self.switch(MEMO, false);
                // The logs keep their buffers: a new record fills them again.
                let memo = self.memo.get_mut();
                memo.reads.clear();
                memo.parts.clear();
                memo.base = memo.end();
                memo.pre.clear();
                memo.globals.clear();
                memo.locals.clear();
                (memo.floor, memo.full) = (memo.base, false);
                self.recount(MEMO);
                self.rows.begin(MEMO);
            }
        }
    }

    /// Since `from`: names read, each once (`None` if the log ran over), names read for their kind alone,
    /// names for the read log, the pre-write bindings, and names written globally and locally.
    #[allow(clippy::type_complexity)]
    pub fn memo_since(
        &self,
        from: MemoMark,
    ) -> Option<(Vec<(u32, bool)>, Vec<u32>, Vec<Sym>, Vec<(u32, Option<Binding>)>, [Vec<u32>; 2])> {
        let mut memo = self.memo.borrow_mut();
        if memo.full {
            return None;
        }
        // Each name once: read whole if any read took more than its meaning.
        let end = memo.reads.len();
        memo.reads.get(from.reads..)?;
        // Parts of ended records the log already has are skipped.
        let mut pieces: Vec<&[u64]> = Vec::new();
        let mut at = from.reads;
        for (&start, (stop, names)) in memo.parts.range(from.reads..) {
            if start < at {
                continue;
            }
            pieces.extend([&memo.reads[at..start], &names[..]]);
            at = *stop;
        }
        pieces.push(&memo.reads[at..end]);
        let log = self.distinct.reads(pieces.into_iter().flatten());
        // A read of a value this record assigned before it read it sees the run's own write.
        let mut met: Vec<u32> = Vec::new();
        for r in log.iter().filter(|&&r| (r >> 32) as u32 <= from.pre).map(|&r| r as u32) {
            match met.last_mut() {
                Some(last) if *last & !PARTS == r & !PARTS => *last |= r & PARTS,
                _ => met.push(r),
            }
        }
        let part = |r: &u32| u64::from(*r >> PART);
        let reads: Vec<(u32, bool)> = (met.iter().filter(|&r| part(r) & MEANING == MEANING))
            .map(|r| (r & !PARTS, part(r) & WHOLE == WHOLE))
            .collect();
        let kinds: Vec<u32> = met.iter().filter(|&r| part(r) & MEANING == KIND).map(|r| r & !PARTS).collect();
        let mut logged: Vec<Sym> =
            log.iter().map(|&r| r as u32).filter(|r| r & LOGGED != 0).map(|r| Sym(r & !PARTS)).collect();
        logged.dedup();
        // The parts inside this one are in it.
        drop(memo.parts.split_off(&from.reads));
        memo.parts.insert(from.reads, (end, log.into()));
        // Each name's first entry: the others are never asked for.
        let pre = memo.pre.get((from.pre - memo.base) as usize..).unwrap_or_default();
        let held: Vec<(u32, u32)> = pre.iter().zip(0..).map(|(p, i)| (p.0, i)).collect();
        let held = self.distinct.of(held.iter(), |p| p.0, |_, _| true);
        let mut read = met.iter().map(|r| r & !PARTS).peekable();
        let before = (held.into_iter())
            .filter(|p| {
                while read.next_if(|r| *r < p.0).is_some() {}
                read.peek() == Some(&p.0)
            })
            .map(|(sym, i)| (sym, pre[i as usize].1.clone()))
            .collect();
        let names = |v: &[u32], from: usize| self.distinct.names(v.get(from..).unwrap_or_default());
        Some((reads, kinds, logged, before, [names(&memo.globals, from.globals), names(&memo.locals, from.locals)]))
    }

    /// The highest group level a slot's binding may have been made at (0: global).
    pub fn level_of(&self, sym: u32) -> u32 {
        top_level(self.level.get(sym as usize).copied().unwrap_or(0))
    }

    /// Whether the innermost group itself set `sym`, `None` where that depends on the path.
    pub fn own_level(&self, sym: Sym) -> Option<bool> {
        let level = self.level.get(sym.0 as usize).copied().unwrap_or(0);
        (level & LOWER == 0).then_some(level as usize == self.depth())
    }

    /// Whether another slot, or one a group saved, holds the very token list of `sym`.
    pub fn shares_list(&self, sym: Sym) -> bool {
        let Some(Value::Toks(list)) = self.peek(sym.0).map(|b| &b.value) else { return false };
        let same = |b: &Binding| matches!(&b.value, Value::Toks(l) if std::rc::Rc::ptr_eq(l, list));
        let mut journal = self.journal.clone();
        let mut saved = std::iter::from_fn(|| journal.pop());
        saved.any(|e| matches!(&e, Entry::Meaning { old: Some(old), .. } if same(old)))
            || (0..self.slots.len() as u32).any(|i| i != sym.0 && self.peek(i).is_some_and(&same))
    }

    /// The global binding a local assignment in the innermost group saved for `sym`:
    /// what the group's end restores (tex.web § 283), and the assignment that made it.
    pub fn saved_global(&self, sym: u32) -> Option<(Binding, u64)> {
        let (from, mut journal) = (self.marks.last()?.journal, self.journal.clone());
        while journal.len() > from {
            if let Some(Entry::Meaning { sym: s, old, level, stamp, .. }) = journal.pop()
                && s == sym
            {
                return old.filter(|_| level == 0).map(|old| (old, stamp));
            }
        }
        None
    }

    /// `\aftergroup` tokens the innermost group holds.
    pub fn after_len(&self) -> usize {
        self.after_len_at(self.marks.len())
    }

    /// `\aftergroup` tokens the group `depth` groups deep holds.
    pub fn after_len_at(&self, depth: usize) -> usize {
        depth.checked_sub(1).and_then(|i| self.marks.get(i)).map_or(0, |m| m.after.len())
    }

    /// The groups open past `depth` and what they saved, if re-opening and reassigning them reproduces
    /// them: plain `\begingroup`s with no `\aftergroup` tokens and no catcode changes.
    pub fn opened_since(&self, depth: usize) -> Option<Opened> {
        let Some(marks) = self.marks.get(depth..).filter(|m| !m.is_empty()) else {
            return (self.marks.len() == depth).then(Opened::default);
        };
        let plain = |m: &Mark| m.kind == GroupKind::SemiSimple && !m.many && m.nest.is_none() && m.after.is_empty();
        if !marks.iter().all(plain) {
            return None;
        }
        let mut out = Opened { groups: marks.iter().map(|m| (m.kind, m.opened)).collect(), ..Default::default() };
        let mut journal = self.journal.clone();
        while journal.len() > marks[0].journal {
            let Entry::Meaning { sym, old, level, stamp, .. } = journal.pop()? else { return None };
            out.saved.entry(sym).or_default().push((old, top_level(level), stamp));
        }
        // Popped newest first; kept in the order saved.
        out.saved.values_mut().for_each(|v| v.reverse());
        Some(out)
    }

    /// Those the group `depth` groups deep holds from the `from`th on.
    pub fn after_from(&self, depth: usize, from: usize) -> &[Token] {
        depth.checked_sub(1).and_then(|i| self.marks.get(i)).and_then(|m| m.after.get(from..)).unwrap_or_default()
    }

    /// A read of `sym`'s meaning only, for the logs.
    #[inline]
    fn log_meaning_read(&self, sym: Sym) {
        self.touch(sym.0);
        self.log_parts(sym.0, MEANING | NAMED);
    }

    /// Notes that the read log, `len` long, is cleared now: marks set in it tell nothing more.
    fn read_span(&self, len: usize) {
        self.cleared.set(self.cleared.get() + 1);
        if len > 0 {
            self.read_spans.borrow_mut().push((self.touched.now.get(), len, self.read_asked.replace(0)));
        }
    }

    /// Whether a run with a `longer` read log (negative: shorter) at step `at` tells the same: alike
    /// until one runs over ([`READ_LOG`]), and after both have. The longer log runs over sooner, so
    /// alike if this log stayed under the bound, or was last asked that long before it ran over.
    pub fn read_log_alike(&self, at: u64, longer: isize) -> bool {
        let spans = self.read_spans.borrow();
        let (len, asked) = spans.iter().find(|s| s.0 >= at).map_or((self.counted(NAMES), 0), |s| (s.1, s.2));
        // A shorter run's log is under the bound wherever this one's is.
        let Ok(longer) = usize::try_from(longer) else { return len < READ_LOG };
        len + longer < READ_LOG || (len >= READ_LOG && asked + longer < READ_LOG)
    }

    /// How many reads the log took since it was cleared ([`READ_LOG`] bounds it).
    pub fn read_log_len(&self) -> usize {
        self.counted(NAMES)
    }

    /// The run is over: its log is no part of the result. It may still run for a record that ended while a fork was
    /// open.
    pub fn run_over(&mut self) {
        self.read_log.get_mut().clear();
        self.recount(NAMES);
        self.switch(NAMES, false);
        self.log_full.set(false);
        self.cleared.set(0);
    }

    /// Where a record's part of the log begins.
    pub fn read_mark(&self) -> ReadMark {
        self.rows.begin(NAMES);
        ReadMark { log: self.cleared.get(), at: self.read_log.borrow().len() }
    }

    /// Where `from`'s part of the log begins, if it is all there.
    fn read_from(&self, from: ReadMark) -> Option<usize> {
        let at = from.at;
        (!self.log_full.get() && from.log == self.cleared.get() && at <= self.read_log.borrow().len()).then_some(at)
    }

    /// Names read since the log was at `from`, each once and sorted, or `None` if it does not reach back.
    /// With `fold`, and no record begun past `from`, the part folds to one entry per name with its
    /// earliest stamp, which tells every record begun before it what the part did ([`Env::read_before`]):
    /// a record ending inside a long-open one leaves it its names, not its reads. Not while a fork is
    /// open: a path set aside may hold a record begun past `from`.
    pub fn reads_since(&self, from: ReadMark, fold: bool) -> Option<Vec<Sym>> {
        let from = self.read_from(from)?;
        let fold = fold && self.floors.is_empty();
        self.read_asked.set(self.counted(NAMES));
        let mut log = self.read_log.borrow_mut();
        let part = self.distinct.least(log.iter_from(from));
        if fold && part.len() < log.len() - from {
            log.truncate(from);
            log.extend(part.iter().copied());
        }
        Some(part.into_iter().map(|r| Sym(r.0)).collect())
    }

    /// Of `syms` (sorted), those read since `from` while holding a binding from assignment `at` or before.
    /// `None` if the log does not reach back.
    pub fn read_before(&self, from: ReadMark, at: u64, syms: &[Sym]) -> Option<Vec<Sym>> {
        if syms.is_empty() {
            return Some(Vec::new());
        }
        let from = self.read_from(from)?;
        let log = self.read_log.borrow();
        self.read_asked.set(self.counted(NAMES));
        let mut met: Vec<Sym> = (log.iter_from(from))
            .filter(|&&(sym, stamp)| stamp <= at && syms.binary_search(&Sym(sym)).is_ok())
            .map(|&(sym, _)| Sym(sym))
            .collect();
        met.sort_unstable();
        met.dedup();
        Some(met)
    }

    /// Stops noting reads while `on`, but not writes. A served segment's reads are taken on by name.
    /// Returns the old setting.
    pub fn pause_reads(&self, on: bool) -> bool {
        std::mem::replace(&mut self.reads.borrow_mut().paused, on)
    }

    pub fn track_reads(&self, on: bool) -> bool {
        self.noting.set(on || !self.watch.borrow().is_empty());
        self.tracking.replace(on)
    }

    /// Nothing is noted until [`Env::resume_noting`] takes what this returns.
    pub fn stop_noting(&self) -> (bool, bool) {
        (self.tracking.replace(false), self.noting.replace(false))
    }

    pub fn resume_noting(&self, (tracking, noting): (bool, bool)) {
        self.tracking.set(tracking);
        self.noting.set(noting);
    }

    /// A load begins: its reads and writes are noted apart from those of the load around it.
    pub fn watch_begin(&self) {
        self.watch.borrow_mut().push(Watch::default());
        self.noting.set(true);
    }

    /// What the innermost load read and wrote since the last call.
    pub fn watch_take(&self) -> Touched {
        self.watch.borrow_mut().last_mut().map(Watch::take).unwrap_or_default()
    }

    /// The innermost load did `touched` too, in this order: a stretch a cache served, or a load inside it.
    pub fn watch_add(&self, touched: &Touched) {
        let mut watch = self.watch.borrow_mut();
        let Some(watch) = watch.last_mut() else { return };
        let quiet = std::mem::replace(&mut watch.quiet, false);
        touched.reads.iter().for_each(|(sym, bits)| watch.reads(sym.0, *bits));
        touched.writes.iter().for_each(|(sym, bits)| watch.writes(sym.0, *bits, false));
        touched.kept.iter().for_each(|(sym, bits)| watch.writes(sym.0, *bits, true));
        touched.reread.iter().for_each(|(sym, bits)| *watch.reread.entry(sym.0).or_insert(0) |= bits);
        watch.quiet = quiet;
    }

    /// Whether the innermost load notes nothing from here ([`Env::watch_add`] aside): what serves
    /// it from a cache is no read or write of its own. Returns what held before.
    pub fn watch_quiet(&self, on: bool) -> bool {
        self.watch.borrow_mut().last_mut().is_some_and(|watch| std::mem::replace(&mut watch.quiet, on))
    }

    /// The innermost load ended: what is left of it since the last take.
    pub fn watch_end(&self) -> Touched {
        let left = self.watch.borrow_mut().pop().map(|mut w| w.take()).unwrap_or_default();
        self.noting.set(self.tracking.get() || !self.watch.borrow().is_empty());
        left
    }

    /// A copy of the run reads on by itself: its loads are its own from here.
    pub fn watch_apart(&mut self) {
        let own = self.watch.borrow().clone();
        self.watch = Rc::new(own.into());
    }

    /// No load is watched any more.
    pub fn watch_reset(&mut self) {
        self.watch = Rc::default();
        self.noting.set(self.tracking.get());
    }

    /// How many loads are watched.
    pub fn watching(&self) -> usize {
        self.watch.borrow().len()
    }

    /// Whether the name is defined, as [`Env::is_defined`] says it, noted by no load as read.
    pub fn defined_unread(&self, sym: Sym) -> bool {
        !matches!(self.slot_kind(sym).map(|b| &b.meaning), None | Some(Meaning::Undefined))
    }

    #[inline]
    pub fn meaning(&self, sym: Sym) -> Meaning {
        match self.read_meaning(sym) {
            Some(b) => b.meaning.clone(),
            None => Meaning::Undefined,
        }
    }

    /// The binding whose meaning TeX code reads. Every reader of meanings goes through here.
    #[inline]
    pub fn read_meaning(&self, sym: Sym) -> Option<&Binding> {
        self.log_meaning_read(sym);
        if self.noting.get() {
            self.note_read(sym, ReadKind::Meaning);
        }
        self.peek(sym.0)
    }

    /// The meaning as the analysis watches it, not as TeX code reads it. Kept call effects depend on it.
    pub fn observed_meaning(&self, sym: Sym) -> Meaning {
        self.memo_read(sym.0, false);
        self.note_seen(sym, ReadKind::Meaning);
        self.peek(sym.0).map_or(Meaning::Undefined, |b| b.meaning.clone())
    }

    /// The meaning, for a reader that only tells macros from other meanings. A macro's text is not read.
    pub fn shape(&self, sym: Sym) -> Meaning {
        self.log_meaning_read(sym);
        if self.noting.get() {
            self.note_read(sym, ReadKind::Shape);
        }
        self.peek(sym.0).map_or(Meaning::Undefined, |b| b.meaning.clone())
    }

    /// Whether `sym` means an `\outer` macro (tex.web § 336, checked for every token read).
    /// Not a read of the meaning. One of several meanings is enough ([`Env::apart`]).
    pub fn is_outer(&self, sym: Sym) -> bool {
        self.touch_kind(sym.0);
        self.memo_log_kind(sym.0).is_some_and(|b| b.any(outer_macro))
    }

    /// Whether `sym` is `\let` to a parameter character, which a definition's scan reads as `#` (tex.web § 476).
    /// Not a read of the meaning. One of several meanings is enough ([`Env::apart`]).
    pub fn is_param_char(&self, sym: Sym) -> bool {
        self.touch_kind(sym.0);
        self.memo_log_kind(sym.0).is_some_and(|b| b.any(param_char))
    }

    /// The primitive, as skipped text sees it: only whether it is a conditional, `\else`, `\or` or `\fi` is read.
    /// Of several meanings one that is such ([`Env::apart`]).
    pub fn skip_prim(&self, sym: Sym) -> Option<crate::engine::builtins::Primitive> {
        if self.noting.get() {
            self.note_read(sym, ReadKind::Skip);
        }
        self.touch_kind(sym.0);
        self.memo_log_kind(sym.0).and_then(|b| match &b.may {
            None => b.meaning.prim(),
            Some(may) => may.iter().find(|m| skip_role(m) != 0).and_then(Meaning::prim),
        })
    }

    /// Whether the meanings a join left `sym` differ in `kind`. Asked only after a kind read found one of the kind.
    pub fn apart<K: PartialEq>(&self, sym: Sym, kind: impl Fn(&Meaning) -> K) -> bool {
        let may = self.peek(sym.0).and_then(|b| b.may.as_deref());
        may.is_some_and(|may| may.iter().any(|m| kind(m) != kind(&may[0])))
    }

    /// When each slot was last used in any way ([`Env::touched`] and [`Env::kind_touched`]).
    pub fn use_times(&self) -> Vec<u64> {
        let mut all = self.touched.times();
        for other in [self.kind_touched.times(), self.tested.times()] {
            all.resize(all.len().max(other.len()), 0);
            all.iter_mut().zip(other).for_each(|(a, k)| *a = (*a).max(k));
        }
        all
    }

    /// The slots used since uses were noted, and those used by their kind alone ([`Env::kind`]), one used both ways in
    /// both. With [`Env::note_own`], only those read before they were written.
    pub fn used(&self) -> [Vec<usize>; 2] {
        const BLOCK: usize = 64;
        // a name read as a test's side counts as read whole here
        let [mut all, kind] = [&self.touched, &self.kind_touched].map(|of| {
            let mut all = Vec::new();
            let last = of.last.borrow();
            // most of a format's names are never used: a block of them is passed over at once
            for (block, times) in last.chunks(BLOCK).enumerate().filter(|(_, t)| t.iter().fold(0, |a, t| a | t) != 0) {
                all.extend(times.iter().enumerate().filter(|&(_, &t)| t > 0).map(|(i, _)| block * BLOCK + i));
            }
            all
        });
        // a name read as a test's side counts as read whole here
        let tested = self.tested.last.borrow();
        if tested.iter().any(|&t| t > 0) {
            all.extend(tested.iter().enumerate().filter(|&(_, &t)| t > 0).map(|(i, _)| i));
            all.sort_unstable();
            all.dedup();
        }
        [all, kind]
    }

    /// Room in the tables a run grows by name for the names below `n`: a copy then takes them as they are, and grows none.
    pub fn fit(&self, n: usize) {
        if let Some(last) = n.checked_sub(1) {
            self.rows.hold(last as u32);
        }
    }

    /// Whether `other` binds `sym` alike for a read of its kind alone ([`Env::kind_touched`]).
    pub fn kind_alike(&self, other: &Env, sym: Sym) -> bool {
        let kind = |b: Option<&Binding>| b.map(|b| (outer_macro(&b.meaning), b.meaning.prim(), b.may.clone()));
        kind(self.peek(sym.0)) == kind(other.peek(sym.0))
    }

    /// The definition sites to link a graph edge to. Reads nothing: a package cache relinks on replay,
    /// and kept effects and reruns do not compare them.
    pub fn link_defs(&self, sym: Sym) -> Defs {
        self.peek(sym.0).map(|b| Defs::from_slice(&b.defs)).unwrap_or_default()
    }

    /// The definition sites. Reading them matters only when something depends on whether there are any.
    pub fn defs(&self, sym: Sym) -> Defs {
        if self.noting.get() {
            self.note_read(sym, ReadKind::Defs);
        }
        self.slot(sym).map(|b| Defs::from_slice(&b.defs)).unwrap_or_default()
    }

    pub fn is_defined(&self, sym: Sym) -> bool {
        if self.noting.get() {
            self.note_read(sym, ReadKind::Defined);
        }
        // Its kind says whether it is defined.
        self.defined_unread(sym)
    }

    /// Whether `sym` is defined, `None` where its meanings differ in that. A meaning beyond every set may be
    /// undefined too: a join past its limit drops that member with the others.
    pub fn defined(&self, sym: Sym) -> Option<bool> {
        if self.noting.get() {
            self.note_read(sym, ReadKind::Defined);
        }
        let of = |m: &Meaning| (!matches!(m, Meaning::Unknown)).then_some(!matches!(m, Meaning::Undefined));
        match self.slot_kind(sym) {
            None => Some(false),
            Some(Binding { may: Some(may), .. }) => {
                let first = of(may.first()?)?;
                may.iter().all(|m| of(m) == Some(first)).then_some(first)
            }
            Some(b) => of(&b.meaning),
        }
    }

    /// Slots holding a meaning. A format cache stores this, so a rebuild and a cache hit report the same number.
    pub fn meaning_count(&self) -> usize {
        self.slots
            .iter()
            .filter(|slot| slot.as_ref().is_some_and(|binding| !matches!(binding.meaning, Meaning::Undefined)))
            .count()
    }

    /// Whether a path through an undecided conditional is running.
    pub fn forking(&self) -> bool {
        self.paths > 0
    }

    pub fn journal_len(&self) -> usize {
        self.journal.len()
    }

    /// Trail, journal, recent names and open forks, for the memory report.
    pub fn sizes(&self) -> [usize; 4] {
        [self.trail.len(), self.journal.len(), self.recent.len(), self.floors.len()]
    }

    /// Group depth. 0 is the outer, global level.
    pub fn depth(&self) -> usize {
        self.marks.len()
    }

    /// The lowest group level TeX could report. A widened group may be higher.
    pub fn group_level(&self) -> usize {
        self.marks.iter().filter(|m| !m.many).count()
    }

    /// Whether `other` has the same groups and saves since `since`. With `slots`, also whether it binds every name
    /// alike.
    pub fn alike(&self, other: &Env, since: (u64, usize), slots: bool) -> bool {
        self.marks.len() == other.marks.len()
            && self.journal_len() == other.journal_len()
            && (!slots || self.slots.alike(&other.slots, same_slot))
            && self.saves(since.1) == other.saves(since.1)
    }

    /// Binds `slots` as `from` does, as if assigned now. Other names keep what the earlier run left.
    pub fn carry(&mut self, from: &Env, slots: &[u32]) {
        for &sym in slots {
            let i = sym as usize;
            self.grow(Sym(sym));
            self.assignments += 1;
            self.rows.write(i);
            self.stamp.set(i, self.assignments);
            self.level[i] = from.level.get(i).copied().unwrap_or(0);
            self.slots[i] = from.peek(sym).cloned();
            match from.aliases.get(&Sym(sym)) {
                Some(&alias) => self.aliases.insert(Sym(sym), alias),
                None => self.aliases.remove(&Sym(sym)),
            };
        }
    }

    /// The groups and the saves made since the first `from`, as text with every token's place.
    fn saves(&self, from: usize) -> String {
        format!("{:?}{:?}", self.marks, &self.journal[from.min(self.journal.len())..])
    }

    /// The slots `other` binds differently, in order, whoever made what they hold.
    pub fn bound_otherwise(&self, other: &Env) -> Vec<u32> {
        self.slots_apart(other, |_, _| false)
    }

    /// The slots `other` binds differently or by other definitions, in order: a graph names the calls that made them.
    pub fn differing(&self, other: &Env) -> Vec<u32> {
        self.differing_by(other, |_, _| false)
    }

    /// [`Env::differing`], also counting a name bound alike as differing where `other_wise` tells the two bindings apart.
    pub fn differing_by(&self, other: &Env, other_wise: impl Fn(&Binding, &Binding) -> bool) -> Vec<u32> {
        self.slots_apart(other, |a, b| a.defs != b.defs || other_wise(a, b))
    }

    fn slots_apart(&self, other: &Env, other_wise: impl Fn(&Binding, &Binding) -> bool) -> Vec<u32> {
        let same = |a: Option<&Option<Binding>>, b: Option<&Option<Binding>>| match (a, b) {
            (Some(a), Some(b)) => same_slot(a, b) && !matches!((a, b), (Some(x), Some(y)) if other_wise(x, y)),
            (a, b) => a.is_none_or(Option::is_none) && b.is_none_or(Option::is_none),
        };
        let mut apart: Vec<u32> = self.slots.differing(&other.slots, same).into_iter().map(|i| i as u32).collect();
        // copies of other primitives satex models alike
        let aliased = (self.aliases.iter().chain(&other.aliases))
            .filter(|(k, _)| self.aliases.get(k) != other.aliases.get(k))
            .map(|(k, _)| k.0);
        apart.extend(aliased);
        apart.sort_unstable();
        apart.dedup();
        apart
    }

    /// [`Env::saves`] and the bindings written since `since`, less the names `but` (sorted): what a later
    /// reader of this state may meet that the runs did not share.
    pub fn trace(&self, since: (u64, usize), but: &[u32]) -> String {
        let kept = |i: &usize| but.binary_search(&(*i as u32)).is_err();
        let written: Vec<_> = self.stamp.after(since.0).filter(kept).map(|i| &self.slots[i]).collect();
        self.saves(since.1) + &format!("{written:?}")
    }

    /// Whether some open group stands for any number of groups.
    pub fn many_groups(&self) -> bool {
        self.marks.iter().any(|m| m.many)
    }

    /// Whether the innermost group stands for any number of groups.
    pub fn top_many(&self) -> bool {
        self.marks.last().is_some_and(|m| m.many)
    }

    /// A closer meets an innermost widened group. With `more`, one of them closes, the entry stays,
    /// and its saves become unknown. Otherwise the entry goes and its saves move to the group below.
    pub fn unfold(&mut self, more: bool, catcodes: &mut CatcodeTable, typed: &Typed) {
        if !more {
            self.discard_group();
            return;
        }
        let Some(mark) = self.marks.last().cloned() else { return };
        self.memo_odd();
        self.effective += 1;
        for entry in self.saved_since(mark.journal) {
            match entry {
                Entry::Meaning { sym, .. } => self.widen_in_place(Sym(sym), typed),
                Entry::Catcode { character, .. } => catcodes.set_unknown(character),
            }
        }
        self.group_ids += 1;
        let one = Mark { journal: self.journal.len(), many: false, id: self.group_ids, ..mark };
        self.push_mark(one);
    }

    /// Groups `top..=to` (1-based depths) became one at `top` without ending: a write in them is undone
    /// only when that one ends. Applied to every path's writes, which only keeps more of them.
    pub fn merge_recent(&mut self, top: usize, to: usize) {
        let (top, to) = (top as u32, to as u32);
        if to > top {
            // Monotone in the depth, so a folded log stays one ([`Env::fold_recent`]).
            for w in &mut self.recent {
                w.depth = match w.depth {
                    d if d <= top => d,
                    d if d <= to => top,
                    d => d - (to - top),
                };
            }
        }
    }

    /// The saves made since the journal held `from`, latest first.
    fn saved_since(&self, from: usize) -> Vec<Entry> {
        let mut journal = self.journal.clone();
        let mut saved = Vec::new();
        while journal.len() > from {
            saved.push(journal.pop().expect("length checked"));
        }
        saved
    }

    /// Slots in `saved` written deeper than the open groups count as written in the innermost one.
    fn clamp_levels(&mut self, saved: &[Entry]) {
        let level = self.marks.len() as u32;
        for entry in saved {
            if let Entry::Meaning { sym, .. } = *entry
                && self.level_of(sym) > level
            {
                let i = sym as usize;
                self.log(i);
                self.level[i] = either_level(level, level | self.level[i] & LOWER);
                self.changed(i);
            }
        }
    }

    /// Collapses the groups from `from` up into one widened group, if all are plain and alike.
    pub fn many_since(&mut self, from: usize) -> bool {
        let Some(first) = self.marks.get(from).cloned() else { return true };
        let open = self.marks.len();
        let alike = |m: &Mark| {
            m.kind == first.kind
                && m.nest.is_none()
                && m.after.iter().map(|t| t.tok).eq(first.after.iter().map(|t| t.tok))
        };
        if !self.marks[from..].iter().all(alike) {
            return false;
        }
        self.memo_odd();
        self.effective += 1;
        let saved = self.saved_since(first.journal);
        let marks = self.marks_mut();
        marks[from].many = true;
        marks.truncate(from + 1);
        self.lower();
        self.clamp_levels(&saved);
        self.merge_recent(from + 1, open);
        true
    }

    /// How many open groups were opened up to group `id`.
    pub fn depth_upto(&self, id: u64) -> usize {
        self.marks.iter().take_while(|m| m.id <= id).count()
    }

    /// The innermost group stands for any number of its kind.
    pub fn set_top_many(&mut self) {
        if let Some(mark) = self.last_mark_mut() {
            mark.many = true;
        }
    }

    /// The newest group id given out, and the innermost open group's.
    pub fn group_ids(&self) -> (u64, Option<u64>) {
        (self.group_ids, self.marks.last().map(|m| m.id))
    }

    /// A fresh group id, for a group made by a widening.
    pub fn next_group_id(&mut self) -> u64 {
        self.group_ids += 1;
        self.group_ids
    }

    /// Local or global assignment. A global one survives every enclosing group, as in TeX.
    pub fn set(&mut self, sym: Sym, binding: Binding, global: bool) {
        self.grow(sym);
        self.set_tracked(sym, binding, global, WHOLE_WRITE);
    }

    fn set_tracked(&mut self, sym: Sym, mut binding: Binding, global: bool, writes: u8) {
        let i = sym.0 as usize;
        let own = match self.own {
            Some(_) if self.floors.is_empty() && !self.top_many() && writes & WHOLE_WRITE == WHOLE_WRITE => {
                // a global one stands below every group
                let since = if global { 1 } else { self.marks.len() as u32 + 1 };
                Some(self.own_since(i)).filter(|had| *had > 0).map_or(since, |had| had.min(since))
            }
            Some(_) => self.own_since(i),
            None => 0,
        };
        self.log(i);
        self.set_own(i, own);
        if self.memo_recording() {
            // An entry of a cleared log marks nothing: every open record began past it.
            let row = &mut self.rows.rows.get_mut()[i];
            row.mark = row.pre;
        }
        self.assignments += 1;
        if !self.slots.get(i).and_then(Option::as_ref).is_some_and(|b| {
            b.meaning == binding.meaning && same_value(&b.value, &binding.value) && b.may == binding.may
        }) {
            self.effective += 1;
            self.slot_changes += 1;
        }
        self.log_write(sym.0, if global { 0 } else { self.marks.len() as u32 });
        let stamp = self.stamp.set(i, self.assignments);
        if (global || self.marks.is_empty()) && writes & ReadKind::Meaning.bit() != 0 && self.paths == 0 {
            self.drop_moot(sym.0);
        }
        if global {
            if self.memo_recording() {
                self.memo.get_mut().globals.push(sym.0);
            }
            self.note_write(sym.0, writes);
            if self.noting.get()
                && self.paths == 0
                && let Some(watch) = self.watch.borrow_mut().last_mut()
            {
                watch.writes(sym.0, writes, true);
            }
            binding.global = true;
            self.level[i] = 0;
            self.slots[i] = Some(binding);
            self.changed(i);
            return;
        }
        if self.memo_recording() {
            self.memo.get_mut().locals.push(sym.0);
        }
        let current = self.marks.len() as u32;
        // A level that only may be lower has its save: this group's end restores what each path holds below it.
        if current > 0 && self.level[i] != current && top_level(self.level[i]) != current {
            // Moved, not copied: the slot takes the new binding below.
            let old = self.slots[i].take();
            if self.tracking.get() {
                let mut reads = self.reads.borrow_mut();
                let written = reads.written.get(&sym.0).copied().unwrap_or(0);
                reads.saved.push((self.journal.len(), sym.0, written, stamp));
            }
            let alias = self.aliases.get(&sym).copied();
            self.push_entry(Entry::Meaning { sym: sym.0, old, level: self.level[i], alias, stamp });
        }
        self.note_write(sym.0, writes);
        self.level[i] = current;
        self.slots[i] = Some(binding);
        self.changed(i);
    }

    pub fn value(&self, sym: Sym) -> Value {
        match self.read_value(sym).map(|b| &b.value) {
            None | Some(Value::Num { .. } | Value::OneOf(_)) => Value::Unknown,
            Some(value) => value.clone(),
        }
    }

    /// The binding whose value TeX code reads.
    #[inline]
    pub fn read_value(&self, sym: Sym) -> Option<&Binding> {
        self.log_read(sym);
        if self.noting.get() {
            self.note_read(sym, ReadKind::Value);
        }
        self.slot_again(sym)
    }

    /// The abstract number a register holds: exact when known, `None` if not a number.
    pub fn num(&self, sym: Sym) -> Option<(crate::engine::value::Quantity, crate::engine::value::Num)> {
        self.log_read(sym);
        if self.noting.get() {
            self.note_read(sym, ReadKind::Value);
        }
        self.slot_again(sym)?.value.num()
    }

    /// Records what a test taught a path about a register. Not an assignment, so the save stack is
    /// not involved. `keep` says which arms of [`Env::arms`] may hold it.
    pub fn refine_value(&mut self, sym: Sym, value: Value, keep: &[bool]) {
        self.memo_odd();
        self.effective += 1;
        let i = sym.0 as usize;
        let Some(Some(binding)) = self.slots.get(i) else { return };
        let binding = Binding { value, ..binding.clone() };
        self.correlate(i, keep);
        self.log(i);
        self.slots[i] = Some(binding);
        self.changed(i);
    }

    /// Assigns a value and keeps the rest of the binding. Reads only the kept parts, not the old value
    /// (an empty slot gets a new register slot's parts).
    pub fn set_value(&mut self, sym: Sym, value: Value, global: bool) {
        self.effective += 1;
        self.slot_changes += 1;
        if self.noting.get() {
            self.note_read(sym, ReadKind::Kept);
        }
        self.memo_read(sym.0, false);
        let mut binding = match self.peek(sym.0) {
            Some(b) => b.clone(),
            None => Binding::builtin(Meaning::Unknown),
        };
        binding.value = value;
        self.grow(sym);
        self.set_tracked(sym, binding, global, ReadKind::Value.bit());
    }

    /// A write that may not reach `sym`: it holds `value` or what it held, `base` if unset. A path the write does not
    /// reach keeps its level, and a global one outlasts the groups that saved the slot.
    pub fn weaken(&mut self, sym: Sym, value: &Value, base: Value, global: bool) {
        self.weaken_each([sym], value, base, global);
    }

    /// [`Env::weaken`] for each of `syms`, all different.
    pub fn weaken_each(&mut self, syms: impl IntoIterator<Item = Sym>, value: &Value, base: Value, global: bool) {
        let mut outlast = Vec::new();
        for sym in syms {
            if self.weaken_here(sym, value, &base, global) {
                outlast.push((sym.0, Binding { value: value.clone(), ..Binding::builtin(Meaning::Unknown) }));
            }
        }
        self.outlast(outlast, Some(&base));
    }

    /// [`Env::weaken`] but for what the groups restore. Whether they may restore the write too.
    fn weaken_here(&mut self, sym: Sym, value: &Value, base: &Value, global: bool) -> bool {
        self.grow(sym);
        let i = sym.0 as usize;
        let (bound, was) = (self.slot(sym).is_some(), self.level[i]);
        let old = self.slot(sym).map_or_else(|| base.clone(), |b| b.value.clone());
        let joined = old.clone().join(value, self.sets);
        let outlasts = global && was != 0;
        // A slot the join does not move is left alone, so a repeat sweep is free.
        if !bound || !(joined == old || matches!((&joined, &old), (Value::Unknown, Value::Unknown))) {
            match outlasts {
                true => {
                    self.write_in_place(sym, joined);
                    self.changed(i);
                }
                false => self.set_value(sym, joined, global),
            }
            self.relevel(i, either_level(was, self.level[i]));
        }
        if outlasts {
            self.relevel(i, was | LOWER);
            self.log_write(sym.0, 0);
        }
        outlasts
    }

    /// `sym` gets what a summarized call left. With `global`, some run of it wrote the name globally.
    pub fn set_summed(&mut self, sym: Sym, binding: Binding, global: bool) {
        let (mark, sure) = (self.assignments, binding.global);
        self.set(sym, binding, sure);
        if global && !sure {
            self.maybe_global(mark);
        }
    }

    /// The assignments after `mark` may have been global (an unknown `\globaldefs`, tex.web § 1214).
    pub fn maybe_global(&mut self, mark: u64) {
        let mut written = Vec::new();
        for Sym(sym) in self.recent_since(mark) {
            let i = sym as usize;
            if let (level @ 1.., Some(binding)) = (self.level[i], self.slots[i].clone()) {
                written.push((sym, binding));
                self.relevel(i, level | LOWER);
                self.log_write(sym, 0);
            }
        }
        self.outlast(written, None);
    }

    /// Slot `i`, just written, counts as held at `level`.
    fn relevel(&mut self, i: usize, level: u32) {
        if self.level[i] != level {
            self.log(i);
            self.level[i] = level;
            self.changed(i);
        }
    }

    /// The open groups may restore each name's binding in `written` too, where they saved the name (`base` for one saved
    /// unset). One walk of the save stack for all of them: a write through an unknown number reaches thousands.
    fn outlast(&mut self, mut written: Vec<(u32, Binding)>, base: Option<&Value>) {
        if written.is_empty() {
            return;
        }
        written.sort_by_key(|(sym, _)| *sym);
        let sets = self.sets;
        self.resave(|s, old, level, _| {
            let binding = &written[written.binary_search_by_key(&s, |(sym, _)| *sym).ok()?].1;
            let unset = || base.map(|value| Binding { value: value.clone(), ..binding.clone() });
            Some((join(old.clone().or_else(unset), Some(binding.clone()), sets, None), either_level(level, 0)))
        });
    }

    /// Changes what the open groups restore: `change` gives an entry's new binding and level from its name, binding,
    /// level and stamp, `None` to leave it. What changed counts as written now.
    fn resave(&mut self, change: impl Fn(u32, &Option<Binding>, u32, u64) -> Option<(Option<Binding>, u32)>) {
        self.walked.add(self.journal.len() / COPIED_PER_WALK);
        let (now, logged, mut changed) = (self.assignments, self.undo_floor().is_some(), false);
        for (k, entry) in self.journal.iter_mut().enumerate() {
            if let Entry::Meaning { sym, old, level, alias, stamp } = entry
                && let Some((binding, to)) = change(*sym, old, *level, *stamp)
                && !(to == *level && same_slot(old, &binding))
            {
                let new = Entry::Meaning { sym: *sym, old: binding, level: to, alias: *alias, stamp: now };
                let before = std::mem::replace(entry, new);
                changed = true;
                if logged {
                    self.undo.journal.push(JournalUndo::Set(k, before));
                }
            }
        }
        if changed {
            self.memo_odd();
        }
    }

    /// Changes a value in place, unsaved: TeX's `box(n):=null` (tex.web § 1079). A group that saved
    /// the register undoes it at its end.
    pub fn set_value_in_place(&mut self, sym: Sym, value: Value) {
        self.write_in_place(sym, value);
        self.changed_in_place(sym.0 as usize);
    }

    /// [`Env::set_value_in_place`] before the groups that restore the change are told.
    fn write_in_place(&mut self, sym: Sym, value: Value) {
        self.effective += 1;
        self.slot_changes += 1;
        self.grow(sym);
        let i = sym.0 as usize;
        self.log(i);
        self.wrote_in_place(i);
        self.note_write(sym.0, ReadKind::Value.bit());
        match &mut self.slots[i] {
            Some(binding) => binding.value = value,
            slot => {
                let mut binding = Binding::builtin(Meaning::Unknown);
                binding.value = value;
                *slot = Some(binding);
            }
        }
    }

    /// Slot `i` was changed where it stands. Where a path may hold it below the groups that saved it, they restore the
    /// change too.
    fn changed_in_place(&mut self, i: usize) {
        self.changed(i);
        if self.level[i] & LOWER != 0
            && let Some(binding) = self.slots[i].clone()
        {
            self.outlast(vec![(i as u32, binding)], None);
            self.log_write(i as u32, 0);
        }
    }

    pub fn push_group(&mut self, kind: GroupKind, opened: Span) {
        self.push_group_at(kind, opened, opened);
    }

    /// A group the token `opened` opens where the document stands at `site`.
    pub fn push_group_at(&mut self, kind: GroupKind, opened: Span, site: Span) {
        self.group_ids += 1;
        let (journal, after, id) = (self.journal.len(), Vec::new(), self.group_ids);
        self.push_mark(Mark { journal, kind, after, opened, site, nest: None, id, many: false });
    }

    /// The innermost open group's id, 0 outside every group.
    pub fn group_id(&self) -> u64 {
        self.marks.last().map_or(0, |m| m.id)
    }

    /// The id of the group `depth` groups deep, or of the innermost one
    /// when fewer are open.
    pub fn group_id_at(&self, depth: usize) -> u64 {
        match depth {
            0 => 0,
            d => self.marks.get(d - 1).map_or(self.group_id(), |m| m.id),
        }
    }

    /// Closes the innermost group if opened after group `id`, as `\endgroup` does (tex.web §§ 281-283).
    /// Only `{}` and `\begingroup` groups close. With `keep_many`, a widened group stays open. A restored
    /// value written after assignment `since` becomes unknown, as the dropped text would write it again. Returns whether it closed.
    pub fn close_since(
        &mut self,
        id: u64,
        since: u64,
        keep_many: bool,
        catcodes: &mut CatcodeTable,
        typed: &Typed,
    ) -> bool {
        let n = self.marks.last().is_some_and(|mark| {
            mark.id > id && !(keep_many && mark.many) && matches!(mark.kind, GroupKind::Simple | GroupKind::SemiSimple)
        });
        if n {
            let mut restored = Vec::new();
            self.memo_odd();
            self.effective += 1;
            let mark = self.pop_mark().expect("checked");
            self.lower();
            self.unwind_into(mark.journal, Some(&mut *catcodes), Some(&mut restored));
            for (sym, stamp) in restored {
                if stamp >= since {
                    self.widen_in_place(Sym(sym), typed);
                }
            }
        }
        n
    }

    /// Record what the innermost group saved of the semantic nest.
    pub fn set_nest(&mut self, nest: Nest) {
        if let Some(mark) = self.last_mark_mut() {
            mark.nest = Some(Rc::new(nest));
        }
    }

    /// What the innermost group of the region saved of the semantic nest.
    pub fn nest(&self) -> Option<Nest> {
        self.group_kind()?;
        self.marks.last().and_then(|m| m.nest.as_deref().copied())
    }

    /// The nests the open groups saved, innermost last: borrowed, a nest is kilobytes.
    pub fn nests(&self) -> impl DoubleEndedIterator<Item = Option<&Nest>> + '_ {
        self.marks.iter().map(|m| m.nest.as_deref())
    }

    /// Each saved nest becomes what `to` makes of it, given how many groups are open under it: a run that goes on
    /// from another's state counts the characters set before a box otherwise ([`Nest::from`]).
    pub fn renest(&mut self, mut to: impl FnMut(usize, &Nest) -> Nest) {
        for (i, mark) in Rc::make_mut(&mut self.marks).iter_mut().enumerate() {
            if let Some(nest) = &mut mark.nest {
                let now = to(i, nest);
                if now != **nest {
                    *nest = Rc::new(now);
                }
            }
        }
    }

    /// The group code of the innermost list, past the plain groups in it.
    pub fn list_code(&self) -> Option<u8> {
        self.marks.iter().rev().find_map(|m| m.nest.as_deref())?.code
    }

    /// Whether an `\halign` or `\valign` group is open anywhere.
    pub fn in_alignment(&self) -> bool {
        self.marks.iter().any(|m| m.nest.as_ref().is_some_and(|n| n.code == Some(crate::engine::mode::group::ALIGN)))
    }

    /// Where each group still open was opened, innermost last.
    pub fn open_group_spans(&self) -> Vec<(GroupKind, Span)> {
        self.marks.iter().map(|mark| (mark.kind, mark.opened)).collect()
    }

    /// Where the document stood as each open group was opened, innermost last.
    pub fn open_group_sites(&self) -> impl DoubleEndedIterator<Item = Span> + '_ {
        self.marks.iter().map(|mark| mark.site)
    }

    /// Whether the innermost open formula is a display, and where the document stood as it began.
    pub fn open_math(&self) -> Option<(bool, Span)> {
        self.marks.iter().rev().find_map(|m| match m.kind {
            GroupKind::Math { display } => Some((display, m.site)),
            _ => None,
        })
    }

    pub fn group_kind(&self) -> Option<GroupKind> {
        self.marks.last().map(|m| m.kind)
    }

    /// Pop a group, restoring assignments. Returns `\aftergroup` tokens (tex.web § 269). No change of its own: what
    /// it undoes counted as it was written, inside the group.
    pub fn pop_group(&mut self, catcodes: &mut CatcodeTable) -> Option<Vec<Token>> {
        self.group_kind()?;
        let mark = self.pop_mark()?;
        self.lower();
        self.unwind(mark.journal, Some(catcodes));
        Some(mark.after)
    }

    /// A group closed: every open fork's path now stood in fewer groups.
    fn lower(&mut self) {
        let depth = self.marks.len();
        for low in &mut self.lows {
            *low = (*low).min(depth);
        }
    }

    /// Drops a group without undoing it: its assignments join the enclosing group (file end inside open groups).
    /// So does the level of what it wrote: a group opened later has to save it.
    pub fn discard_group(&mut self) -> bool {
        let Some(mark) = self.pop_mark() else { return false };
        self.memo_odd();
        self.effective += 1;
        self.lower();
        self.clamp_levels(&self.saved_since(mark.journal));
        true
    }

    /// `\aftergroup⟨token⟩`: save token, insert at group end (tex.web §§ 326, 282).
    pub fn save_after(&mut self, token: Token) {
        if let Some(mark) = self.last_mark_mut() {
            mark.after.push(token);
        }
    }

    /// `character` gets a category (tex.web §§ 1214, 277, 279). A local one saves the old for the group's end.
    /// `Some(false)` means global on some path only.
    pub fn save_catcode(&mut self, character: char, catcodes: &mut CatcodeTable, global: Option<bool>) {
        self.effective += 1;
        self.slot_changes += 1;
        self.categories += 1;
        if self.marks.is_empty() {
            return;
        }
        if global != Some(true) {
            self.push_entry(Entry::Catcode { character, old: catcodes.saved(character) });
        }
        catcodes.set_global(character, global);
    }

    /// The current bindings without a save stack. A sandbox run starts from
    /// them and cannot undo past them.
    pub fn snapshot(&self) -> Env {
        Env {
            slots: self.slots.clone(),
            level: crate::fixed::Chunked::filled(self.level.len(), 0),
            stamp: crate::fixed::Stamps::filled(self.level.len(), 0),
            trailed: crate::fixed::Chunked::filled(self.level.len(), NONE),
            aliases: self.aliases.clone(),
            ..Default::default()
        }
    }

    fn unwind(&mut self, to: usize, catcodes: Option<&mut CatcodeTable>) {
        self.unwind_into(to, catcodes, None);
    }

    fn unwind_into(
        &mut self,
        to: usize,
        mut catcodes: Option<&mut CatcodeTable>,
        mut restored: Option<&mut Vec<(u32, u64)>>,
    ) {
        while self.journal.len() > to {
            let entry = self.pop_entry().expect("journal length checked");
            if self.tracking.get() {
                // The group end restores the parts held before, including whether they came from
                // before the load. A binding made global in between stays, and a save changed since
                // ([`Env::resave`]) restores what the load wrote.
                let at = self.journal.len();
                let mut reads = self.reads.borrow_mut();
                while let Some(&(saved, sym, written, at_save)) = reads.saved.last().filter(|(saved, ..)| *saved >= at)
                {
                    reads.saved.pop();
                    if saved == at
                        && matches!(entry, Entry::Meaning { sym: s, stamp, .. }
                            if s == sym && stamp == at_save && self.level[s as usize] != 0)
                    {
                        reads.written.insert(sym, written);
                    }
                }
            }
            match entry {
                // tex.web § 283: a binding made global since is retained.
                Entry::Meaning { sym, .. } if self.level[sym as usize] == 0 => {}
                Entry::Meaning { sym, old, level, alias, stamp } => {
                    let index = sym as usize;
                    match alias {
                        Some(alias) => self.aliases.insert(Sym(sym), alias),
                        None => self.aliases.remove(&Sym(sym)),
                    };

                    // The group's value ends here for good ([`Env::rewind`] settles the rest).
                    if self.tracking.get() && self.paths == 0 {
                        self.reads.borrow_mut().ambient.remove(&sym);
                    }
                    // what it held in this group or one around it is the trial's too
                    let own = Some(self.own_since(index)).filter(|own| *own <= self.marks.len() as u32 + 1);
                    self.log(index);
                    self.set_own(index, own.unwrap_or(0));
                    self.level[index] = level;
                    self.stamp.set(index, stamp);
                    self.slots[index] = old;
                    self.changed(index);
                    if let Some(r) = restored.as_deref_mut() {
                        r.push((sym, stamp));
                    }
                    if self.tracking.get() {
                        let mut reads = self.reads.borrow_mut();
                        if reads.dirty_seen.insert(sym) {
                            reads.dirty.push(sym);
                        }
                    }
                }
                Entry::Catcode { character, old } => {
                    if let Some(table) = catcodes.as_deref_mut() {
                        table.end_group(character, old);
                    }
                }
            }
        }
        let mut reads = self.reads.borrow_mut();
        while reads.saved.last().is_some_and(|(at, ..)| *at >= to) {
            reads.saved.pop();
        }
    }

    /// Names assigned since [`Env::clear_recent`], for a package cache that replays a load.
    pub fn recent(&self) -> Vec<Sym> {
        self.recent.iter().map(|w| Sym(w.sym)).collect()
    }

    pub fn set_recent(&mut self, recent: Vec<Sym>) {
        self.clear_recent();
        self.recent = recent.into_iter().map(|s| Write { sym: s.0, depth: 0, at: 0 }).collect();
    }

    pub fn clear_recent(&mut self) {
        self.recent.clear();
        self.recent_from = self.assignments;
        self.recent_kept = 0;
    }

    /// Logs a write of `sym`. A log past `limits.write_log` that doubled since its last fold is folded first.
    fn log_write(&mut self, sym: u32, depth: u32) {
        if self.recent.len() >= self.sets.write_log.max(2 * self.recent_kept) {
            self.fold_recent();
        }
        self.recent.push(Write { sym, depth, at: self.assignments });
    }

    /// Bounds the log by names: of each name its first write stays, and a later one only if less deep
    /// than all before it. The log still says what was written since it began. A mark from before the
    /// fold reads as one from before a clear, since a rewind may put back a name whose later write was dropped.
    fn fold_recent(&mut self) {
        let mut least: std::collections::HashMap<u32, u32, crate::engine::tex::NameHash> = Default::default();
        self.recent.retain(|w| match least.entry(w.sym) {
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(w.depth);
                true
            }
            std::collections::hash_map::Entry::Occupied(mut e) => {
                let less = w.depth < *e.get();
                if less {
                    e.insert(w.depth);
                }
                less
            }
        });
        self.recent.shrink_to(2 * self.recent.len());
        self.recent_from = self.assignments;
        self.recent_kept = self.recent.len();
    }

    /// Whether the log holds every write after assignment `mark`: not cleared, set or folded since.
    pub fn logged_since(&self, mark: u64) -> bool {
        self.recent_from <= mark
    }

    /// The log after assignment `mark`, all of it if the log no longer answers for `mark` ([`Env::logged_since`]).
    fn recent_after(&self, mark: u64) -> &[Write] {
        match self.logged_since(mark) {
            true => &self.recent[partition_from_end(&self.recent, |w| w.at <= mark)..],
            false => &self.recent,
        }
    }

    /// Names written after assignment `at`, sorted, including writes undone since. `None` if the log was cleared.
    pub fn written_since(&self, at: u64) -> Option<Vec<Sym>> {
        let names: Vec<u32> = self.logged_since(at).then(|| self.recent_after(at).iter().map(|w| w.sym).collect())?;
        Some(distinct_sorted(names).into_iter().map(Sym).collect())
    }

    /// Names assigned after assignment `mark`, each once. Writes undone by a group end or a rewind are left out.
    pub fn recent_since(&self, mark: u64) -> Vec<Sym> {
        self.recent_within(mark, u32::MAX)
    }

    /// Like [`Env::recent_since`], but only writes that outlive the groups above `depth` (tex.web § 283):
    /// global ones and locals at most `depth` deep.
    pub fn recent_within(&self, mark: u64, depth: u32) -> Vec<Sym> {
        let log = self.recent_after(mark);
        // Loops repeat names: keep each name's first write in one pass.
        let first = self.distinct.of(log.iter().filter(|w| w.depth <= depth), |w| w.sym, |_, _| true);
        let kept = first.into_iter().filter(|w| self.stamp.get(w.sym as usize).is_none_or(|&s| s >= w.at));
        kept.map(|w| Sym(w.sym)).collect()
    }

    /// [`Env::stamp_of`] with its history: equal only for the same write of one history.
    pub fn write_of(&self, sym: Sym) -> (u64, u64) {
        (self.epoch.0, self.stamp_of(sym))
    }

    /// The assignment that last wrote `sym` on this path (0: none).
    pub fn stamp_of(&self, sym: Sym) -> u64 {
        self.stamp.get(sym.0 as usize).copied().unwrap_or(0)
    }

    /// Names written after assignment `mark`, each once.
    pub fn written_after(&self, mark: u64) -> Vec<Sym> {
        // Use the stamps, not `recent`: a widening clears `recent`, and a later
        // cut may reach back further.
        self.stamp.after(mark).map(|i| Sym(i as u32)).collect()
    }

    /// Makes `syms` hold anything of their kind. With `toward`, each is joined with what `toward` holds
    /// (an accumulator stays typed). A name `toward` never wrote becomes unknown. What the open groups restore for them
    /// is widened alike where it was written after assignment `since`.
    pub fn widen(&mut self, syms: &[Sym], toward: Option<(&PathEnv, &Fork)>, since: u64, typed: &Typed) {
        let late = |e: &Entry| matches!(e, Entry::Meaning { stamp, .. } if *stamp > since);
        if self.journal.iter().any(late) {
            let (names, sets) = (syms.iter().map(|s| s.0).collect::<std::collections::HashSet<u32>>(), self.sets);
            self.resave(|sym, old, level, stamp| {
                (stamp > since && names.contains(&sym)).then(|| (old.clone().map(|b| widened(b, typed, sets)), level))
            });
        }
        for &sym in syms {
            let i = sym.0 as usize;
            // What the other path holds: its own write, or the fork's binding
            // it kept (so a token list's braces survive the widening).
            let Some(theirs) = toward.map(|(t, fork)| match t.slots.get(&sym.0) {
                Some((b, _)) => b.clone(),
                None => self.at_fork(fork, sym.0),
            }) else {
                self.widen_in_place(sym, typed);
                continue;
            };
            // Unbound here: the other side's write joins "undefined" (D2).
            let mine = self.slots.get(i).cloned().flatten();
            if mine.is_none() && theirs.is_none() {
                continue;
            }
            let joined = join(theirs.clone(), mine.clone(), self.sets, Some(typed));
            let Some(mut joined) = widen_slot(&theirs, joined, self.sets, typed, Reach::Havoc) else {
                self.widen_in_place(sym, typed);
                continue;
            };
            if same_slot(&mine, &Some(joined.clone())) {
                continue;
            }
            joined.certain = false;
            self.put_in_place(sym, joined);
        }
    }

    /// `sym` holds `binding`, a widening of its old value, in place.
    pub fn put_widened(&mut self, sym: Sym, binding: Binding) {
        self.put_in_place(sym, binding);
        self.changed_in_place(sym.0 as usize);
    }

    fn put_in_place(&mut self, sym: Sym, binding: Binding) {
        let i = sym.0 as usize;
        self.grow(sym);
        self.log(i);
        self.wrote_in_place(i);
        self.note_write(sym.0, ReadKind::Meaning.bit() | ReadKind::Value.bit());
        self.slots[i] = Some(binding);
        self.changed(i);
    }

    /// Slot `i` was changed where it stands, at its own level.
    fn wrote_in_place(&mut self, i: usize) {
        self.memo_odd();
        self.assignments += 1;
        self.effective += 1;
        self.slot_changes += 1;
        self.log_write(i as u32, self.level_of(i as u32));
        self.stamp.set(i, self.assignments);
    }

    /// A name a dropped text may define: undefined here, of unknown meaning after.
    pub fn may_define(&mut self, sym: Sym) {
        if self.peek(sym.0).is_some_and(|b| b.meaning != Meaning::Undefined || b.may.is_some()) {
            return;
        }
        let i = sym.0 as usize;
        self.grow(sym);
        self.log(i);
        self.wrote_in_place(i);
        self.note_write(sym.0, ReadKind::Meaning.bit() | ReadKind::Value.bit());
        self.slots[i] = Some(Binding { certain: false, global: false, ..Binding::builtin(Meaning::Unknown) });
        self.changed_in_place(i);
    }

    /// Makes `sym` hold anything at its last write's group level. A group end still restores what it saved,
    /// and a local write never becomes global (`binding.global` only says that some write was global).
    fn widen_in_place(&mut self, sym: Sym, typed: &Typed) {
        let i = sym.0 as usize;
        let Some(Some(binding)) = self.slots.get(i).cloned() else { return };
        // A hull reads every token: charged like a walk, so a loop of widenings meets the line budget.
        let texts = binding.may.as_deref().unwrap_or(std::slice::from_ref(&binding.meaning));
        self.walked.add(1 + texts.iter().filter_map(|m| m.as_macro()).map(|d| d.replacement_text.len()).sum::<usize>());
        let binding = widened(binding, typed, self.sets);
        // Already fully wide: widening again changes nothing a read could see.
        if same_slot(&self.slots[i], &Some(binding.clone())) {
            return;
        }
        self.log(i);
        self.wrote_in_place(i);
        self.note_write(sym.0, ReadKind::Meaning.bit() | ReadKind::Value.bit());
        self.slots[i] = Some(binding);
        self.changed(i);
    }

    #[inline]
    fn log(&mut self, i: usize) {
        self.unpair(i);
        match self.own {
            None => self.touch(i as u32),
            // what it gets may be made of what it held: a later read is one
            Some(_) => self.set_own(i, 0),
        }
        let recording = self.memo_recording();
        let row = self.rows.write(i);
        if recording {
            let memo = self.memo.get_mut();
            if memo.pre.len() >= READ_LOG {
                memo.full = true;
            } else if row.pre <= memo.floor {
                memo.pre.push((i as u32, self.slots.get(i).cloned().flatten()));
                row.pre = memo.end();
            }
        }
        if self.tracking.get() {
            let mut reads = self.reads.borrow_mut();
            reads.touched.insert(i as u32);
            reads.splices.remove(&(i as u32));
            if !reads.ambient.is_empty() {
                // Old content may come back (rewind, group end): its leaves are read exactly.
                // A changing leaf settles every function of it.
                let back = self.paths > 0 || self.level.get(i).is_none_or(|l| *l != self.marks.len() as u32);
                if let Some(amb) = reads.ambient.remove(&(i as u32))
                    && back
                {
                    reads.settle(&amb);
                }
                if reads.sources.contains(&(i as u32)) {
                    let mut named = Vec::new();
                    let of: Vec<u32> = reads
                        .ambient
                        .iter()
                        .filter(|(_, amb)| {
                            named.clear();
                            amb.sources(&mut named);
                            named.iter().any(|(s, _)| s.0 == i as u32)
                        })
                        .map(|(slot, _)| *slot)
                        .collect();
                    for slot in of {
                        if let Some(amb) = reads.ambient.remove(&slot) {
                            reads.settle(&amb);
                        }
                    }
                }
            }
        }
        if let Some(&floor) = self.floors.last() {
            let prev = self.trailed[i];
            if prev == NONE || (prev as usize) < floor {
                self.trailed[i] = self.trail.len() as u32;
                self.trail.push((i as u32, self.slots[i].clone(), self.level[i], prev, self.stamp[i]));
            }
        }
    }

    /// Slot `i` was written: every open fork sees it changed.
    #[inline]
    fn changed(&mut self, i: usize) {
        if self.changed.iter().all(Option::is_none) {
            return;
        }
        let entry = (self.slots[i].clone(), self.level[i]);
        for map in self.changed.iter_mut().flatten() {
            map.insert_mut(i as u32, entry.clone());
        }
    }

    /// Where the innermost open fork's part of the logs begins, if one is open.
    fn undo_floor(&self) -> Option<(usize, usize)> {
        self.undo.floors.last().copied()
    }

    fn push_mark(&mut self, mark: Mark) {
        if self.undo_floor().is_some() {
            self.undo.marks.push(MarkUndo::Push);
        }
        crate::push_shared(&mut self.marks, mark);
    }

    /// The innermost mark taken off. One pushed since the innermost fork only cancels its push.
    fn pop_mark(&mut self) -> Option<Mark> {
        let mark = Rc::make_mut(&mut self.marks).pop()?;
        match self.undo_floor() {
            Some((floor, _))
                if self.undo.marks.len() > floor && matches!(self.undo.marks.last(), Some(MarkUndo::Push)) =>
            {
                self.undo.marks.pop();
            }
            Some(_) => self.undo.marks.push(MarkUndo::Pop(mark.clone())),
            None => {}
        }
        Some(mark)
    }

    /// The innermost mark, to change in place: saved first unless pushed or saved since the innermost fork.
    fn last_mark_mut(&mut self) -> Option<&mut Mark> {
        let last = self.marks.last()?;
        if let Some((floor, _)) = self.undo_floor()
            && !(self.undo.marks.len() > floor
                && matches!(self.undo.marks.last(), Some(MarkUndo::Push | MarkUndo::Set(_))))
        {
            self.undo.marks.push(MarkUndo::Set(last.clone()));
        }
        Rc::make_mut(&mut self.marks).last_mut()
    }

    /// The group stack, to change several marks: saved whole first.
    fn marks_mut(&mut self) -> &mut Vec<Mark> {
        if self.undo_floor().is_some() {
            self.undo.marks.push(MarkUndo::All(self.marks.clone()));
        }
        Rc::make_mut(&mut self.marks)
    }

    fn push_entry(&mut self, entry: Entry) {
        if self.undo_floor().is_some() {
            self.undo.journal.push(JournalUndo::Push);
        }
        self.journal.push(entry);
    }

    /// The newest save stack entry taken off. One pushed since the innermost fork only cancels its push.
    fn pop_entry(&mut self) -> Option<Entry> {
        let entry = self.journal.pop()?;
        match self.undo_floor() {
            Some((_, floor))
                if self.undo.journal.len() > floor && matches!(self.undo.journal.last(), Some(JournalUndo::Push)) =>
            {
                self.undo.journal.pop();
            }
            Some(_) => self.undo.journal.push(JournalUndo::Pop(entry.clone())),
            None => {}
        }
        Some(entry)
    }

    /// Both stacks replaced, as a path's.
    fn set_stacks(&mut self, marks: Rc<Vec<Mark>>, journal: Journal) {
        if self.undo_floor().is_some() {
            self.undo.marks.push(MarkUndo::All(std::mem::replace(&mut self.marks, marks)));
            self.undo.journal.push(JournalUndo::All(std::mem::replace(&mut self.journal, journal)));
        } else {
            (self.marks, self.journal) = (marks, journal);
        }
    }

    /// `marks`, the group stack as it stands, as it stood when the marks log had `len` entries.
    fn marks_at(&self, mut marks: Rc<Vec<Mark>>, len: usize) -> Rc<Vec<Mark>> {
        for op in self.undo.marks[len..].iter().rev() {
            match op {
                MarkUndo::Push => _ = Rc::make_mut(&mut marks).pop(),
                MarkUndo::Pop(mark) => Rc::make_mut(&mut marks).push(mark.clone()),
                MarkUndo::Set(mark) => *Rc::make_mut(&mut marks).last_mut().expect("a mark was set") = mark.clone(),
                MarkUndo::All(all) => marks = all.clone(),
            }
        }
        marks
    }

    /// `journal`, the save stack as it stands, as it stood when the journal log had `len` entries.
    fn journal_at(&self, mut journal: Journal, len: usize) -> Journal {
        for op in self.undo.journal[len..].iter().rev() {
            match op {
                JournalUndo::Push => _ = journal.pop(),
                JournalUndo::Pop(entry) => journal.push(entry.clone()),
                JournalUndo::Set(k, entry) => journal[*k] = entry.clone(),
                JournalUndo::All(all) => journal = all.clone(),
            }
        }
        journal
    }

    /// An inner fork ended: a long part of the logs since the enclosing fork folds into one entry.
    fn fold_undo(&mut self, (marks, journal): (usize, usize)) {
        if self.undo.marks.len() > marks + UNDO_FOLD {
            let all = self.marks_at(self.marks.clone(), marks);
            self.undo.marks.truncate(marks);
            self.undo.marks.push(MarkUndo::All(all));
        }
        if self.undo.journal.len() > journal + UNDO_FOLD {
            let all = self.journal_at(self.journal.clone(), journal);
            self.undo.journal.truncate(journal);
            self.undo.journal.push(JournalUndo::All(all));
        }
    }

    /// A point the bindings can be rewound to.
    pub fn fork(&mut self) -> Fork {
        self.forks += 1;
        self.floors.push(self.trail.len());
        self.changed.push(None);
        self.lows.push(self.marks.len());
        let undo = (self.undo.marks.len(), self.undo.journal.len());
        self.undo.floors.push(undo);
        Fork {
            trail: self.trail.len(),
            level: self.floors.len() - 1,
            parted: false,
            undo,
            depth: self.marks.len(),
            corr: self.corr.clone(),
        }
    }

    /// Several paths go on from `fork`.
    pub fn part(&mut self, fork: &mut Fork) {
        fork.parted = true;
        self.paths += 1;
    }

    /// The fork is done. The bindings stay as the running path left them.
    pub fn unfork(&mut self, fork: Fork) {
        self.forks -= 1;
        self.paths -= usize::from(fork.parted);
        // Note now what the paths left different from the fork: a later read depends on the load for it.
        if fork.parted && self.paths == 0 && self.tracking.get() {
            for k in fork.trail..self.trail.len() {
                let sym = self.trail[k].0;
                let (now, then) = (self.slots[sym as usize].as_ref(), self.at_fork(&fork, sym));
                if !now
                    .zip(then.as_ref())
                    .is_some_and(|(a, b)| a.meaning == b.meaning && same_value(&a.value, &b.value) && a.may == b.may)
                    && (now.is_some() || then.is_some())
                {
                    self.note_write(sym, ReadKind::Meaning.bit() | ReadKind::Value.bit());
                }
            }
        }
        crate::invariant!(fork.level + 1 == self.floors.len(), "forks end innermost first");
        self.floors.truncate(fork.level);
        self.changed.truncate(fork.level);
        self.lows.truncate(fork.level);
        self.undo.floors.truncate(fork.level);
        match self.undo.floors.last().copied() {
            None => _ = (self.undo.marks.clear(), self.undo.journal.clear()),
            Some(outer) => self.fold_undo(outer),
        }
        if self.forks == 0 {
            for (sym, ..) in &self.trail {
                self.trailed[*sym as usize] = NONE;
            }
            self.trail.clear();
        } else {
            crate::invariant!(self.trail.len() >= fork.trail);
            self.fold_trail(fork.trail);
        }
    }

    /// The trail past `from` after a fork ends, as the enclosing fork needs it: each slot's first change
    /// since then. Later changes save bindings no rewind needs, and a loop under nested conditionals would keep them
    /// all.
    fn fold_trail(&mut self, from: usize) {
        let Some(&floor) = self.floors.last() else { return };
        let mut kept = from;
        for k in from..self.trail.len() {
            let (sym, prev) = (self.trail[k].0 as usize, self.trail[k].3);
            if prev == NONE || (prev as usize) < floor {
                self.trailed[sym] = kept as u32;
                self.trail.swap(kept, k);
                kept += 1;
            } else if (prev as usize) < from {
                // The slot's first change since the enclosing fork came before this fork.
                self.trailed[sym] = prev;
            }
        }
        self.trail.truncate(kept);
    }

    /// What `sym` held when `fork` was made: from the trail if it changed
    /// since, else its current binding.
    pub fn at_fork(&self, fork: &Fork, sym: u32) -> Option<Binding> {
        self.entry_at(fork, sym).0.clone()
    }

    /// [`Env::at_fork`] with the level the binding was made at.
    fn entry_at(&self, fork: &Fork, sym: u32) -> (&Option<Binding>, u32) {
        let (mut e, mut first) = (self.trailed.get(sym as usize).copied().unwrap_or(NONE), None);
        while e != NONE && e as usize >= fork.trail {
            first = Some(e as usize);
            e = self.trail[e as usize].3;
        }
        match first {
            Some(e) => (&self.trail[e].1, self.trail[e].2),
            None => (self.slots.get(sym as usize).unwrap_or(&None), self.level.get(sym as usize).copied().unwrap_or(0)),
        }
    }

    /// What the running path changed since `fork`.
    pub fn path(&mut self, fork: &Fork) -> PathEnv {
        crate::invariant!(self.floors.get(fork.level) == Some(&fork.trail), "the fork is open");
        let (trail, slots, level, walked) = (self.trail.iter_from(fork.trail), &self.slots, &self.level, &self.walked);
        let slots = self.changed.get_mut(fork.level).map_or_else(Changed::new, |map| {
            let entry = |sym: u32| (sym, (slots[sym as usize].clone(), level[sym as usize]));
            map.get_or_insert_with(|| Changed::collect(trail.map(|e| entry(e.0)), walked)).clone()
        });
        let low = self.lows.get(fork.level).copied().unwrap_or(fork.depth);
        // The save stack is copied whole: a loop that saves a new name each round copies more of it each time.
        self.walked.add((self.journal.len() + self.marks.len()) / COPIED_PER_WALK);
        PathEnv { slots, journal: self.journal.clone(), marks: self.marks.clone(), low, corr: self.corr.clone() }
    }

    /// Back to the bindings `fork` saw.
    pub fn rewind(&mut self, fork: &Fork) {
        self.switches += 1;
        self.effective += 1;
        // Slots go back without a write: no function of the load's leaves outlives that.
        if self.tracking.get() && self.trail.len() > fork.trail {
            let mut reads = self.reads.borrow_mut();
            for (_, amb) in std::mem::take(&mut reads.ambient) {
                reads.settle(&amb);
            }
        }

        let mut popped = Vec::new();
        while self.trail.len() > fork.trail {
            let (sym, slot, saved, prev, stamp) = self.trail.pop().expect("trail length checked");
            self.rows.write(sym as usize);
            self.stamp.set(sym as usize, stamp);
            self.slots[sym as usize] = slot;
            self.level[sym as usize] = saved;
            self.trailed[sym as usize] = prev;
            popped.push(sym);
        }
        // An outer fork sees each slot as it is now, or unchanged if it changed after this fork.
        self.floors.truncate(fork.level + 1);
        self.changed.truncate(fork.level + 1);
        self.lows.truncate(fork.level + 1);
        if let Some(low) = self.lows.get_mut(fork.level) {
            *low = fork.depth;
        }
        self.undo.floors.truncate(fork.level + 1);
        let (marks, journal) = (std::mem::take(&mut self.marks), std::mem::take(&mut self.journal));
        (self.marks, self.journal) = (self.marks_at(marks, fork.undo.0), self.journal_at(journal, fork.undo.1));
        self.undo.marks.truncate(fork.undo.0);
        self.undo.journal.truncate(fork.undo.1);
        if let Some(own) = self.changed.get_mut(fork.level) {
            *own = None;
        }
        self.walked.add(popped.len());
        popped.sort_unstable();
        popped.dedup();
        for sym in popped {
            let i = sym as usize;
            let entry = (self.slots[i].clone(), self.level[i]);
            for (floor, map) in self.floors.iter().zip(&mut self.changed).take(fork.level) {
                let Some(map) = map else { continue };
                if self.trailed[i] != NONE && self.trailed[i] as usize >= *floor {
                    map.insert_mut(sym, entry.clone());
                } else {
                    map.remove_mut(&sym);
                }
            }
        }
        self.corr = fork.corr.clone();
    }

    /// Continues `path` from `fork`. Only names the two paths hold differently move ([`Changed::pairs`]),
    /// so paths taking turns pay for what sets them apart. A name both hold alike keeps the running path's
    /// stamp: it is no older than what `path` wrote, since only going back to the fork's binding lowers one.
    pub fn resume(&mut self, fork: &Fork, path: PathEnv) {
        RESUMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let innermost = self.floors.len() == fork.level + 1 && self.changed.len() == fork.level + 1;
        let Some(live) = self.changed.last_mut().filter(|_| innermost).and_then(Option::take) else {
            return self.resume_rewound(fork, path);
        };
        self.switches += 2;
        self.effective += 2;
        if self.tracking.get() && self.trail.len() > fork.trail {
            let mut reads = self.reads.borrow_mut();
            for (_, amb) in std::mem::take(&mut reads.ambient) {
                reads.settle(&amb);
            }
        }
        // Without the fork's own map, a write reaches the outer forks' maps only.
        self.changed.pop();
        self.corr = None;
        // The path's map, built on the running one's: what both hold alike stays one entry.
        let mut own = live.clone();
        let pairs = live.pairs(&path.slots, |_| true, &self.walked);
        for (sym, mine, theirs) in pairs {
            let i = sym as usize;
            if mine.zip(theirs).is_some_and(|(a, b)| a.1 == b.1 && identical(&a.0, &b.0)) {
                continue;
            }
            RESUME_SLOTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            match theirs {
                Some(entry) => own.insert_mut(sym, entry.clone()),
                None => drop(own.remove_mut(&sym)),
            }
            // A name the path left as the fork has it is the fork's, not written.
            let theirs = theirs.filter(|(slot, saved)| match self.seen(fork, i) {
                Some(e) => self.trail[e].2 != *saved || !same_slot(&self.trail[e].1, slot),
                None => self.level[i] != *saved || !same_slot(&self.slots[i], slot),
            });
            if let Some((slot, saved)) = theirs {
                self.log(i);
                self.slots[i] = slot.clone();
                self.level[i] = *saved;
                self.stamp.set(i, self.assignments);
                self.changed(i);
            } else if let Some(e) = self.seen(fork, i) {
                // Back to what the fork saw, as a rewind puts it: the trail keeps the entry.
                let (_, slot, saved, prev, stamp) = self.trail[e].clone();
                (self.slots[i], self.level[i]) = (slot, saved);
                self.rows.write(i);
                self.stamp.set(i, stamp);
                let entry = (self.slots[i].clone(), saved);
                for (floor, map) in self.floors.iter().zip(&mut self.changed) {
                    let Some(map) = map else { continue };
                    if prev != NONE && prev as usize >= *floor {
                        map.insert_mut(sym, entry.clone());
                    } else {
                        map.remove_mut(&sym);
                    }
                }
            }
        }
        self.changed.push(Some(own));
        self.resume_stack(fork, path);
    }

    /// The trail entry with what `fork`, the innermost, saw of slot `i`, if it changed since.
    fn seen(&self, fork: &Fork, i: usize) -> Option<usize> {
        Some(self.trailed[i] as usize).filter(|&e| self.trailed[i] != NONE && e >= fork.trail)
    }

    /// The save stack of `path`, from `fork`.
    fn resume_stack(&mut self, fork: &Fork, path: PathEnv) {
        if let Some(low) = self.lows.get_mut(fork.level) {
            *low = fork.depth;
        }
        // The logs reach back to the innermost fork only: what the path before did to its groups goes.
        if self.undo.marks.len() > fork.undo.0 || self.undo.journal.len() > fork.undo.1 {
            self.walked.add(self.undo.marks.len() - fork.undo.0 + self.undo.journal.len() - fork.undo.1);
            let (marks, journal) = (std::mem::take(&mut self.marks), std::mem::take(&mut self.journal));
            let (marks, journal) = (self.marks_at(marks, fork.undo.0), self.journal_at(journal, fork.undo.1));
            (self.marks, self.journal) = (marks, journal);
            self.undo.marks.truncate(fork.undo.0);
            self.undo.journal.truncate(fork.undo.1);
        }
        self.set_stacks(path.marks, path.journal);
        for low in &mut self.lows {
            *low = (*low).min(path.low);
        }
        self.corr = path.corr;
    }

    /// [`Env::resume`] by way of the fork: everything back, then all of `path`.
    fn resume_rewound(&mut self, fork: &Fork, path: PathEnv) {
        self.switches += 1;
        self.effective += 1;
        self.rewind(fork);
        RESUME_SLOTS.fetch_add(path.slots.size() as u64, std::sync::atomic::Ordering::Relaxed);

        // Share the path's map as the fork's own, so each head and parked path does not get a copy.
        let own = self.changed.len() == fork.level + 1;
        if own {
            self.changed.pop();
        }
        self.corr = None;
        for (sym, (slot, saved)) in path.slots.iter(&self.walked) {
            let i = *sym as usize;
            // A name the path left as the fork has it does not count as written.
            if self.level[i] == *saved && same_slot(&self.slots[i], slot) {
                continue;
            }
            self.log(i);
            self.slots[i] = slot.clone();
            self.level[i] = *saved;
            // What the path wrote counts as written now.
            self.stamp.set(i, self.assignments);
            self.changed(i);
        }
        if own {
            self.changed.push(Some(path.slots.clone()));
        }
        self.resume_stack(fork, path);
    }

    /// Rebases `paths` (each from `fork`) onto the running path's state, so `fork` can close. A name the
    /// running path changed but a path did not gets what `fork` saw. False if the running path changed nothing since
    /// `fork`.
    pub fn rebase(&mut self, fork: &Fork, paths: &mut [&mut PathEnv]) -> bool {
        self.switches += 1;
        self.effective += 1;
        let live = self.path(fork);
        if live.slots.is_empty() {
            return false;
        }
        self.rewind(fork);
        // Build what `fork` saw of each changed name once and share it. Each path lays its changes over it:
        // cost is names plus changes, not their product.
        let mut seen = Changed::new();
        for sym in live.slots.keys(&self.walked) {
            self.grow(Sym(*sym));
            let i = *sym as usize;
            seen.insert_mut(*sym, (self.slots[i].clone(), self.level[i]));
        }
        for path in paths.iter_mut() {
            // Lay the smaller map over the larger.
            if path.slots.size() * 2 <= seen.size() {
                let mut slots = seen.clone();
                for (sym, slot) in path.slots.iter(&self.walked) {
                    slots.insert_mut(*sym, slot.clone());
                }
                path.slots = slots;
            } else {
                for (sym, slot) in seen.iter(&self.walked) {
                    if !path.slots.contains_key(sym) {
                        path.slots.insert_mut(*sym, slot.clone());
                    }
                }
            }
            path.low = path.low.min(live.low);
        }
        self.resume(fork, live);
        true
    }

    /// The slot `sym` now holds.
    pub fn slot_at(&self, sym: u32) -> Option<Binding> {
        self.memo_read(sym, true);
        self.slots.get(sym as usize).cloned().flatten()
    }

    /// [`Env::slot_at`] for a call's record: a copy the run's rest does not depend on, so not a use
    /// ([`Env::touched`]). The taker drops it where the name may differ
    /// ([`crate::analysis::machine::Machine::records_onto`]).
    pub fn slot_recorded(&self, sym: u32) -> Option<Binding> {
        self.memo_log(sym, true);
        self.slots.get(sym as usize).cloned().flatten()
    }

    /// Continues as if `sym` held `slot`, e.g. a loop head's state joined with what the loop reached. Not an
    /// assignment.
    pub fn assume(&mut self, sym: u32, slot: Option<Binding>) {
        self.memo_odd();
        self.effective += 1;
        let i = sym as usize;
        self.grow(Sym(sym));
        self.log(i);
        self.slots[i] = slot;
        self.changed(i);
    }

    /// Records that a name with several possible meanings holds `meaning` on this path. Not an assignment.
    /// `keep` as in [`Env::refine_value`].
    pub fn refine(&mut self, sym: Sym, meaning: Meaning, keep: &[bool]) {
        self.memo_odd();
        self.effective += 1;
        let i = sym.0 as usize;
        let Some(Some(binding)) = self.slots.get(i) else { return };
        let binding = Binding { meaning, may: None, ..binding.clone() };
        self.correlate(i, keep);
        self.log(i);
        self.slots[i] = Some(binding);
        self.changed(i);
    }

    /// [`Env::refine`] to the meanings in `members`. If several remain, the
    /// name keeps them as its meaning set.
    pub fn refine_to(&mut self, sym: Sym, members: &[Meaning], keep: &[bool]) {
        match members {
            [one] => self.refine(sym, one.clone(), keep),
            _ => self.refine_may(sym, members, keep),
        }
    }

    /// [`Env::refine_to`], but `members` stays a set even with one member: the texts a one-of token stands for.
    pub fn refine_may(&mut self, sym: Sym, members: &[Meaning], keep: &[bool]) {
        self.memo_odd();
        self.effective += 1;
        let i = sym.0 as usize;
        let Some(Some(binding)) = self.slots.get(i) else { return };
        let binding = Binding { meaning: Meaning::Unknown, may: Some(members.into()), ..binding.clone() };
        self.correlate(i, keep);
        self.log(i);
        self.slots[i] = Some(binding);
        self.changed(i);
    }

    /// The groups the running path stands in, outermost first: each one's
    /// kind and waiting `\aftergroup` tokens.
    pub fn groups(&self) -> Vec<(GroupKind, bool, Vec<Tok>)> {
        groups(&self.marks)
    }

    /// Gives `sym` a meaning determined by its name, the same on every path
    /// and never undone by a rewind. No change of state: a loop that draws a random number each round, and so
    /// names a new one, still meets the state it was in.
    pub fn constant(&mut self, sym: Sym, binding: Binding) {
        self.memo_odd();
        self.grow(sym);
        let i = sym.0 as usize;
        self.unpair(i);
        self.rows.write(i);
        self.slots[i] = Some(Binding { global: true, ..binding });
        self.level[i] = 0;
        // Not journaled, so no rewind undoes it: it holds on every path.
        let paths = std::mem::take(&mut self.paths);
        self.note_write(sym.0, ReadKind::Meaning.bit() | ReadKind::Value.bit());
        self.paths = paths;
    }

    /// Least upper bound of two paths from `fork` in the same groups. A name with different meanings
    /// gets the set of both. `after[i]` holds the joined `\aftergroup` tokens of group `i` where they
    /// differ (tex.web § 326). `widen` grows a slot to anything of its kind ([`Reach`]). With `paired`, the
    /// arms stay paired ([`Corr`]) where widening left the join. Also returns the names where the bound holds
    /// more than `a`, and whether its waiting tokens grew. The running path's bindings stay.
    pub fn join_paths(
        &mut self,
        fork: &Fork,
        a: &PathEnv,
        b: &PathEnv,
        typed: &Typed,
        (widen, paired): (Option<Reach>, bool),
        after: &[Option<Vec<Token>>],
    ) -> (PathEnv, Vec<Sym>, bool) {
        // Shared subtrees whose names join to themselves leave `a`'s map as it is.
        let depth = a.marks.len() as u32;
        let mut touched: Vec<u32> = a
            .slots
            .pairs(&b.slots, |s| Changed::settled(s, depth), &self.walked)
            .into_iter()
            .map(|(k, ..)| k)
            .collect();
        touched.sort_unstable();
        let mut grown = Vec::new();
        // Start from `a`'s map, shared where the join keeps `a`'s binding.
        let mut slots = a.slots.clone();
        let (mut apart, mut lost) = (Vec::new(), Vec::new());
        // Slots only one path made global: every group that saved one restores either binding.
        let mut kept = std::collections::HashSet::new();
        for sym in touched {
            let seen = self.entry_at(fork, sym);
            let side = |p: &PathEnv| p.slots.get(&sym).cloned().unwrap_or_else(|| (seen.0.clone(), seen.1));
            let ((old, x), (new, y)) = (side(a), side(b));
            let differ = !identical(&old, &new);
            let (old, new) = match differ {
                true => (self.settle(fork, a, old, typed), self.settle(fork, b, new, typed)),
                false => (old, new),
            };
            // A level beyond the joined groups is one only `b` was in.
            let within = |l: u32| top_level(l).min(depth) | l & LOWER;
            let level = either_level(within(x), within(y));
            if (x == 0) != (y == 0) {
                kept.insert(sym);
            }
            let joined = join(old.clone(), new, self.sets, Some(typed));
            let joined = match widen {
                Some(reach) => {
                    let widened = widen_slot(&old, joined.clone(), self.sets, typed, reach);
                    // Arms stay paired in what the widening left as the join.
                    if !identical(&joined, &widened) {
                        lost.push(sym);
                    }
                    widened
                }
                None => joined,
            };
            if differ {
                apart.push(sym);
            }
            // A register changed in place ([`Env::changed_in_place`]) reads its level too.
            let lower = level & !x & LOWER != 0 && joined.as_ref().is_some_and(|b| b.meaning == Meaning::Unknown);
            if !same_slot(&old, &joined) || lower {
                grown.push(Sym(sym));
            }
            if a.slots.get(&sym).is_some_and(|(kept, l)| *l == level && identical(kept, &joined)) {
                continue;
            }
            slots.insert_mut(sym, (joined, level));
        }
        let mut marks = Vec::clone(&a.marks);
        let mut waiting = false;
        for ((mark, other), joined) in marks.iter_mut().zip(b.marks.iter()).zip(after) {
            if let Some(text) = joined {
                waiting |=
                    !(mark.after.len() == text.len() && mark.after.iter().zip(text).all(|(x, y)| x.tok == y.tok));
                mark.after = text.clone();
            }
            // Join what the groups saved of the semantic nest like the bindings.
            mark.nest = match (mark.nest.take(), &other.nest) {
                (Some(x), Some(y)) => Some(Rc::new(x.join(**y))),
                (x, y) => x.or_else(|| y.clone()),
            };
        }
        let low = a.low.min(b.low);
        let journal = self.join_journals(fork, (a, b, low), kept, &mut marks, (widen, typed), &mut grown);
        let corr = paired.then(|| self.correlated(fork, apart, a, b, &lost)).flatten();
        (PathEnv { slots, journal, marks: Rc::new(marks), low, corr }, grown, waiting)
    }

    /// `binding` as path `p` holds it. A one-of token `p` narrowed to one text ([`Env::refine_may`])
    /// becomes that text, so arms that took different texts join as texts.
    fn settle(&self, fork: &Fork, p: &PathEnv, binding: Option<Binding>, typed: &Typed) -> Option<Binding> {
        let text = |t: &Token| -> Option<Rc<[Token]>> {
            let sym = t.cs()?;
            let name = typed.interner.name(sym);
            name.strip_prefix(crate::analysis::machine::UNKNOWN_NAME)?
                .strip_prefix(crate::analysis::machine::explore::ONE_OF)?;
            let held = p.slots.get(&sym.0).map_or_else(|| self.at_fork(fork, sym.0), |(b, _)| b.clone());
            match held?.may.as_deref() {
                Some([Meaning::Macro(d)]) => Some(d.replacement_text.rc()),
                _ => None,
            }
        };
        let spell = |m: &Meaning| match m {
            Meaning::Macro(d) if d.replacement_text.iter().any(|t| text(t).is_some()) => {
                let body: Vec<Token> =
                    d.replacement_text.iter().flat_map(|t| text(t).map_or_else(|| vec![*t], |x| x.to_vec())).collect();
                Some(Meaning::Macro(Rc::new(crate::engine::tex::MacroDef {
                    replacement_text: body.into(),
                    ..(**d).clone()
                })))
            }
            _ => None,
        };
        let mut b = binding?;
        if let Some(m) = spell(&b.meaning) {
            b.meaning = m;
        }
        if let Some(may) = &b.may
            && may.iter().any(|m| spell(m).is_some())
        {
            b.may = Some(may.iter().map(|m| spell(m).unwrap_or_else(|| m.clone())).collect());
        }
        Some(b)
    }

    /// The arms of a join of `a` and `b` over the names `apart`, each path's own arms if it came from a join.
    /// `None` past `sets.meanings` arms, or if fewer than two names differ.
    fn correlated(&self, fork: &Fork, mut apart: Vec<u32>, a: &PathEnv, b: &PathEnv, lost: &[u32]) -> Option<Rc<Corr>> {
        for c in [&a.corr, &b.corr].into_iter().flatten() {
            for &sym in &c.syms {
                if !apart.contains(&sym) {
                    apart.push(sym);
                }
            }
        }
        apart.retain(|sym| !lost.contains(sym));
        // Names the arms were paired in already come first and are kept.
        let paired = |s: &u32| [&a.corr, &b.corr].into_iter().flatten().any(|c| c.syms.contains(s));
        apart.sort_by_key(|s| !paired(s));
        apart.truncate(self.sets.names);
        if apart.len() < 2 {
            return None;
        }
        let mut arms: Vec<Vec<Option<Binding>>> = Vec::new();
        for p in [a, b] {
            let own = |sym: u32| p.slots.get(&sym).map_or_else(|| self.at_fork(fork, sym), |(b, _)| b.clone());
            let theirs: Vec<Option<&[Option<Binding>]>> = match &p.corr {
                Some(c) => c.arms.iter().map(|arm| Some(&arm[..])).collect(),
                None => vec![None],
            };
            for arm in theirs {
                let pick = |sym: u32| match (arm, &p.corr) {
                    (Some(arm), Some(c)) => match c.syms.iter().position(|&s| s == sym) {
                        Some(n) => arm[n].clone(),
                        None => own(sym),
                    },
                    _ => own(sym),
                };
                let row: Vec<Option<Binding>> = apart.iter().map(|&sym| pick(sym)).collect();
                if !arms.iter().any(|r| r.iter().zip(&row).all(|(x, y)| identical(x, y))) {
                    arms.push(row);
                }
            }
        }
        let mut corr = Corr { syms: apart, arms };
        corr.reduce(self.sets);
        (corr.arms.len() >= 2 && corr.arms.len() <= self.sets.arms).then(|| Rc::new(corr))
    }

    /// Whether every state of `here` is one of `head`'s arms ([`Corr`]), both paths from `fork`.
    pub fn covers(&self, fork: &Fork, head: &PathEnv, here: &PathEnv) -> bool {
        let Some(corr) = &head.corr else { return true };
        let own = |sym: u32| here.slots.get(&sym).map_or_else(|| self.at_fork(fork, sym), |(b, _)| b.clone());
        let rows: Vec<Vec<Option<Binding>>> = match &here.corr {
            Some(c) => c
                .arms
                .iter()
                .map(|arm| {
                    let at =
                        |sym: u32| c.syms.iter().position(|&s| s == sym).map_or_else(|| own(sym), |n| arm[n].clone());
                    corr.syms.iter().map(|&sym| at(sym)).collect()
                })
                .collect(),
            None => vec![corr.syms.iter().map(|&sym| own(sym)).collect()],
        };
        let within =
            |h: &Option<Binding>, x: &Option<Binding>| same_slot(&join(h.clone(), x.clone(), self.sets, None), h);
        rows.iter().all(|row| corr.arms.iter().any(|arm| arm.iter().zip(row).all(|(h, x)| within(h, x))))
    }

    /// Slot `i` is written, so the arms no longer tell its binding. Dropped here once, not per fork and path.
    #[inline]
    fn unpair(&mut self, i: usize) {
        let Some(corr) = &self.corr else { return };
        let Some(n) = corr.syms.iter().position(|&s| s as usize == i) else { return };
        let keep: Vec<usize> = (0..corr.syms.len()).filter(|&m| m != n).collect();
        self.corr = (keep.len() >= 2).then(|| Rc::new(corr.project(&keep)));
    }

    /// The bindings `sym` has in the running path's join arms ([`Corr`]), empty if not kept.
    pub fn arms(&self, sym: Sym) -> Vec<Option<Binding>> {
        let Some(corr) = self.corr.clone() else { return Vec::new() };
        let Some(n) = corr.syms.iter().position(|&s| s == sym.0) else { return Vec::new() };
        corr.arms.iter().map(|arm| arm[n].clone()).collect()
    }

    /// Refines slot `i` to what the arms flagged in `keep` allow. The other names of the [`Corr`] are refined alike.
    fn correlate(&mut self, i: usize, keep: &[bool]) {
        let Some(corr) = self.corr.clone() else { return };
        let Some(n) = corr.syms.iter().position(|&s| s as usize == i) else { return };
        let keep: Vec<usize> = (0..corr.arms.len()).filter(|&k| keep.get(k) == Some(&true)).collect();
        if keep.is_empty() || keep.len() == corr.arms.len() {
            return;
        }
        self.corr = None;
        for m in (0..corr.syms.len()).filter(|&m| m != n) {
            let joined = keep.iter().map(|&k| corr.arms[k][m].clone()).reduce(|x, y| join(x, y, self.sets, None));
            let j = corr.syms[m] as usize;
            let joined = joined.flatten();
            if !identical(&self.slots[j], &joined) {
                self.log(j);
                self.slots[j] = joined;
                self.changed(j);
            }
        }
        let rest: Vec<usize> = (0..corr.syms.len()).filter(|&m| m != n).collect();
        let corr =
            Corr { syms: corr.syms.clone(), arms: keep.iter().map(|&k| corr.arms[k].clone()).collect() }.project(&rest);
        self.corr = (rest.len() >= 2 && corr.arms.len() >= 2).then(|| Rc::new(corr));
    }

    /// The save stacks of two paths from `fork` joined (tex.web §§ 268-283). An entry of a slot in `slots`, or saved by
    /// either path since the fork, restores what either path would hold once its group ended ([`Saves::after`]). `marks`
    /// are `a`'s, updated to where their groups now start. `grown` gets the names restored to more than `a` does.
    fn join_journals(
        &mut self,
        fork: &Fork,
        (a, b, low): (&PathEnv, &PathEnv, usize),
        mut slots: std::collections::HashSet<u32>,
        marks: &mut [Mark],
        (widen, typed): (Option<Reach>, &Typed),
        grown: &mut Vec<Sym>,
    ) -> Journal {
        // Only groups neither path left since the fork share what the fork saved.
        let fork_marks = self.marks_at(self.marks.clone(), fork.undo.0);
        let base = match fork_marks.get(low) {
            Some(m) => m.journal,
            None => self.journal_at(self.journal.clone(), fork.undo.1).len(),
        };
        // A widened group dropped its saves ([`Env::many_since`]).
        let base = base.min(a.journal.len()).min(b.journal.len());
        // Below, the paths differ only in entries changed since ([`Env::resave`]), which carry another stamp.
        let stamp = |e: &Entry| match e {
            Entry::Meaning { stamp, .. } => *stamp,
            Entry::Catcode { .. } => 0,
        };
        let below = a.journal[..base].iter().zip(&b.journal[..base]).filter(|(x, y)| stamp(x) != stamp(y));
        let above = a.journal[base..].iter().chain(&b.journal[base..]);
        let entries = below.map(|(x, _)| x).chain(above);
        slots.extend(entries.filter_map(|e| Some(e.slot()).filter(|s| !s.0).map(|s| s.1)));
        self.walked.add(a.journal.len() + b.journal.len() - 2 * base);
        let mut journal = a.journal[..base].to_vec();
        if slots.is_empty() && a.journal.len() == base && b.journal.len() == base {
            return journal;
        }

        self.assignments += 1;
        let (now, sets) = (self.assignments, self.sets);
        let (mine, theirs) = (Saves::of(a, &slots), Saves::of(b, &slots));
        let mut either = |entry: &Entry, g: usize| {
            let &Entry::Meaning { sym, alias, .. } = entry else { return entry.clone() };
            let [(old, x, at), (new, y, other)] = [&mine, &theirs].map(|p| p.after(sym, g, self.entry_at(fork, sym)));
            let level = either_level(x, y);
            if identical(old, new) {
                let stamp = at.max(other).unwrap_or_else(|| stamp(entry));
                return Entry::Meaning { sym, old: old.clone(), level, alias, stamp };
            }
            let joined = join(old.clone(), new.clone(), sets, None);
            let joined = match widen {
                Some(reach) => widen_slot(old, joined, sets, typed, reach),
                None => joined,
            };
            if !same_slot(old, &joined) {
                grown.push(Sym(sym));
            }
            Entry::Meaning { sym, old: joined, level, alias, stamp: now }
        };
        for (k, entry) in journal.iter_mut().enumerate() {
            if !entry.slot().0 && slots.contains(&entry.slot().1) {
                *entry = either(entry, group_at(&a.marks, k));
            }
        }
        // A group only `a` stands in keeps its saves, joined with what `b`
        // holds; one only `b` stands in is not in the join.
        let mut y = segments(&b.journal, &b.marks, base).into_iter();
        for (g, mine) in segments(&a.journal, &a.marks, base).into_iter().enumerate() {
            if g > 0 && marks[g - 1].journal >= base {
                marks[g - 1].journal = journal.len();
            }
            // A slot saved twice in a group ends it with one binding: a character with its first save.
            let first = |entries: Vec<Entry>| {
                let mut seen = std::collections::HashSet::new();
                entries.into_iter().filter(move |e| seen.insert(e.slot()))
            };
            let mut at: std::collections::HashMap<(bool, u32), usize> = Default::default();
            for entry in first(mine).chain(first(y.next().unwrap_or_default())) {
                match at.entry(entry.slot()) {
                    std::collections::hash_map::Entry::Vacant(e) => {
                        e.insert(journal.len());
                        journal.push(either(&entry, g));
                    }
                    std::collections::hash_map::Entry::Occupied(e) => journal[*e.get()].join_cats(entry),
                }
            }
        }
        journal
    }
}

/// What a path saved of some slots, oldest first: each save's group and entry.
struct Saves<'a> {
    path: &'a PathEnv,
    of: std::collections::HashMap<u32, Vec<(usize, &'a Entry)>>,
}

impl<'a> Saves<'a> {
    fn of(path: &'a PathEnv, slots: &std::collections::HashSet<u32>) -> Self {
        let mut of: std::collections::HashMap<u32, Vec<_>> = Default::default();
        for (k, entry) in path.journal.iter().enumerate() {
            if let Entry::Meaning { sym, .. } = entry
                && slots.contains(sym)
            {
                of.entry(*sym).or_default().push((group_at(&path.marks, k), entry));
            }
        }
        Saves { path, of }
    }

    /// What the path holds in slot `sym` once group `g` and those in it ended, at which level, and when a save it comes
    /// from was written. A binding made global stays (tex.web § 283). `held` is what the fork held.
    fn after(&self, sym: u32, g: usize, held: (&'a Option<Binding>, u32)) -> (&'a Option<Binding>, u32, Option<u64>) {
        let (mut held, mut level) = self.path.slots.get(&sym).map_or(held, |(b, l)| (b, *l));
        let mut at = None;
        for &(_, entry) in self.of.get(&sym).into_iter().flatten().rev().take_while(|(k, _)| *k >= g) {
            if let Entry::Meaning { old, level: made, stamp, .. } = entry
                && level != 0
            {
                (held, level, at) = (old, *made, Some(*stamp));
            }
        }
        (held, level, at)
    }
}

impl Entry {
    /// The slot the entry saves: a name or a character's category.
    fn slot(&self) -> (bool, u32) {
        match self {
            Entry::Meaning { sym, .. } => (false, *sym),
            Entry::Catcode { character, .. } => (true, u32::from(*character)),
        }
    }

    /// Two paths saved the same character's category: what either may put back.
    fn join_cats(&mut self, other: Entry) {
        if let (Entry::Catcode { old, .. }, Entry::Catcode { old: theirs, .. }) = (self, other) {
            old.join(theirs);
        }
    }
}

/// What a path saved above `base`, by group: first what lies below every group, then each open group,
/// outermost first.
fn segments(journal: &Journal, marks: &[Mark], base: usize) -> Vec<Vec<Entry>> {
    let mut segments = vec![Vec::new(); marks.len() + 1];
    for (k, entry) in journal.iter().skip(base).cloned().enumerate() {
        segments[group_at(marks, base + k)].push(entry);
    }
    segments
}

/// The group the save at `at` belongs to: 0 below every group.
fn group_at(marks: &[Mark], at: usize) -> usize {
    marks.iter().rposition(|m| m.journal <= at).map_or(0, |g| g + 1)
}

impl PathEnv {
    /// [`Env::groups`] of a parked path.
    pub fn groups(&self) -> Vec<(GroupKind, bool, Vec<Tok>)> {
        groups(&self.marks)
    }

    /// What the end of each open group does, outermost first.
    pub fn ends(&self) -> Vec<Option<crate::engine::mode::GroupEnd>> {
        self.marks.iter().map(|m| m.nest.as_deref().map(Nest::end)).collect()
    }

    /// The groups `from..to` as one widened group (none open there: one inserted, of `kind` with `after`
    /// waiting). Their saves become its saves. Only groups opened since the fork, so the fork's levels stay.
    pub fn many_from(&mut self, from: usize, to: usize, kind: GroupKind, after: &[Token], id: u64, walked: &Walked) {
        let journal = self.journal.len();
        let marks = Rc::make_mut(&mut self.marks);
        match from < to {
            true => {
                marks[from].many = true;
                marks.drain(from + 1..to);
            }
            false => {
                let journal = marks.get(from).map_or(journal, |m| m.journal);
                let (after, at) = (after.to_vec(), Span::default());
                let mark = Mark { journal, kind, after, opened: at, site: at, nest: None, id, many: true };
                marks.insert(from, mark);
            }
        }
        // A slot written in the merged groups counts as written in the widened one. One written above moves with its
        // group.
        let (top, to) = ((from + 1) as u32, to as u32);
        let level = |l: u32| match l {
            l if top_level(l) < top => l,
            l if top_level(l) <= to => top | l & LOWER,
            l => l + top - to,
        };
        let moved: Vec<(u32, Option<Binding>, u32)> = (self.slots.iter(walked))
            .filter(|(_, (_, l))| level(*l) != *l)
            .map(|(s, (b, l))| (*s, b.clone(), level(*l)))
            .collect();
        for (sym, binding, l) in moved {
            self.slots.insert_mut(sym, (binding, l));
        }
    }

    /// Each open group's id and where it was opened, outermost first.
    pub fn group_marks(&self) -> Vec<(u64, Span)> {
        self.marks.iter().map(|m| (m.id, m.opened)).collect()
    }

    /// Whether the groups from `from` up saved nothing of the nest: no box
    /// or alignment group.
    pub fn plain_from(&self, from: usize) -> bool {
        self.marks.iter().skip(from).all(|m| m.nest.is_none())
    }

    /// The waiting `\aftergroup` tokens of group `i`.
    pub fn after_at(&self, i: usize) -> Vec<Token> {
        self.marks.get(i).map(|m| m.after.clone()).unwrap_or_default()
    }

    /// Where each open group was opened, outermost first.
    pub fn openers(&self) -> Vec<Span> {
        self.marks.iter().map(|m| m.opened).collect()
    }

    /// The `\aftergroup` tokens waiting in each group, outermost first.
    pub fn after(&self) -> Vec<&[Token]> {
        self.marks.iter().map(|m| m.after.as_slice()).collect()
    }
}

fn groups(marks: &[Mark]) -> Vec<(GroupKind, bool, Vec<Tok>)> {
    marks.iter().map(|m| (m.kind, m.many, m.after.iter().map(|t| t.tok).collect())).collect()
}

/// [`SetLimits::default`]'s meanings and arms. A run takes `limits.meaning_set` and `limits.join_arms`.
pub const MAY_MEANINGS: usize = 5;

/// The bindings one name holds in a join's arms, by class ([`same_slot`]): per arm
/// its class, per class the first binding met.
struct Classes {
    ids: Vec<u32>,
    reps: Vec<Option<Binding>>,
}

impl Classes {
    fn of<'a>(cells: impl Iterator<Item = &'a Option<Binding>>) -> Classes {
        let mut reps: Vec<Option<Binding>> = Vec::new();
        let ids = (cells.map(|c| match reps.iter().position(|r| same_slot(r, c)) {
            Some(k) => k as u32,
            None => {
                reps.push(c.clone());
                reps.len() as u32 - 1
            }
        }))
        .collect();
        Classes { ids, reps }
    }
}

/// What a join of paths kept of its arms: per arm, the bindings of the names they differ in. A path that
/// learns one name's binding learns the others' from the arms that allow it (`\pgfmath`'s operation stack
/// and its top stay paired).
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Corr {
    syms: Vec<u32>,
    arms: Vec<Vec<Option<Binding>>>,
}

impl Corr {
    /// Past `sets.arms` arms, the name with the most distinct bindings is
    /// forgotten first: few-valued pairings (an operation stacked or not) are
    /// what tells the arms apart. Arms then alike in every name merge.
    /// Rows compare by class numbers ([`Classes`]), not by bindings: a join of
    /// many arms compared every binding pair once per forgotten name.
    fn reduce(&mut self, sets: SetLimits) {
        let mut cls: Vec<Classes> =
            (0..self.syms.len()).map(|n| Classes::of(self.arms.iter().map(|r| &r[n]))).collect();
        while self.arms.len() > sets.arms && self.syms.len() > 2 {
            let drop = (0..self.syms.len()).max_by_key(|&n| cls[n].reps.len()).expect("names");
            self.syms.remove(drop);
            cls.remove(drop);
            // Per merged row: the old row it began as, and the row. A name whose join
            // left a binding outside its class is compared by binding from then on.
            // While no name is, a row's classes are its key.
            let mut rows: Vec<(usize, Vec<Option<Binding>>)> = Vec::new();
            let mut dirty = vec![false; cls.len()];
            let mut keyed: crate::fixed::LookupMap<Vec<u32>, usize> = Default::default();
            for (i, mut row) in std::mem::take(&mut self.arms).into_iter().enumerate() {
                row.remove(drop);
                let alike = |(f, r): &(usize, Vec<Option<Binding>>)| {
                    (cls.iter().zip(&dirty).enumerate())
                        .all(|(n, (c, &d))| if d { same_slot(&r[n], &row[n]) } else { c.ids[*f] == c.ids[i] })
                };
                let found = match dirty.contains(&true) {
                    false => match keyed.entry(cls.iter().map(|c| c.ids[i]).collect()) {
                        std::collections::hash_map::Entry::Occupied(e) => Some(*e.get()),
                        std::collections::hash_map::Entry::Vacant(e) => {
                            e.insert(rows.len());
                            None
                        }
                    },
                    true => rows.iter().position(alike),
                };
                match found {
                    Some(g) => {
                        let (f, r) = &mut rows[g];
                        for (n, (x, y)) in r.iter_mut().zip(row).enumerate() {
                            *x = join(std::mem::take(x), y, sets, None);
                            dirty[n] |= !same_slot(x, &cls[n].reps[cls[n].ids[*f] as usize]);
                        }
                    }
                    None => rows.push((i, row)),
                }
            }
            for (n, c) in cls.iter_mut().enumerate() {
                *c = match dirty[n] {
                    true => Classes::of(rows.iter().map(|(_, r)| &r[n])),
                    false => Classes {
                        ids: rows.iter().map(|(f, _)| c.ids[*f]).collect(),
                        reps: std::mem::take(&mut c.reps),
                    },
                };
            }
            self.arms = rows.into_iter().map(|(_, r)| r).collect();
        }
    }

    /// Only the names at `keep`.
    fn project(&self, keep: &[usize]) -> Corr {
        let pick = |row: &Vec<Option<Binding>>| keep.iter().map(|&n| row[n].clone()).collect();
        Corr { syms: keep.iter().map(|&n| self.syms[n]).collect(), arms: self.arms.iter().map(pick).collect() }
    }
}

/// Bounds on what a join keeps: sets of meanings, values and intervals, paired names and arms, text names, and the
/// write log.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct SetLimits {
    pub meanings: usize,
    pub arms: usize,
    pub names: usize,
    pub values: usize,
    pub intervals: usize,
    /// Control sequences typed text names ([`Typed::named`]).
    pub text_names: usize,
    /// Writes the log holds before it is folded ([`Env::fold_recent`]).
    pub write_log: usize,
}

impl Default for SetLimits {
    fn default() -> Self {
        SetLimits {
            meanings: MAY_MEANINGS,
            arms: MAY_MEANINGS,
            names: 64,
            values: crate::engine::value::MAY_VALUES,
            intervals: crate::engine::value::MAY_INTERVALS,
            text_names: 8,
            write_log: 1 << 20,
        }
    }
}

/// Whether two slots hold the same abstract state: the same meaning (or
/// set of meanings), value and certainty.  Which definitions made them does
/// not count: it is what a use depends on, not what it sees.
/// The same binding in every part a join looks at, definition sites too.
pub fn identical(a: &Option<Binding>, b: &Option<Binding>) -> bool {
    same_slot(a, b)
        && match (a, b) {
            (Some(x), Some(y)) => x.defs == y.defs && x.global == y.global && x.may == y.may,
            _ => true,
        }
}

/// [`same_slot`] of `a` and `b`, or with `value` false what a read of the
/// meaning sees.
pub fn same_part(a: Option<&Binding>, b: Option<&Binding>, value: bool) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            same_meaning(x, y) && x.certain == y.certain && (!value || same_value(&x.value, &y.value))
        }
        _ => false,
    }
}

pub fn same_slot(a: &Option<Binding>, b: &Option<Binding>) -> bool {
    same_binding(a.as_ref(), b.as_ref())
}

/// [`same_slot`] on borrowed slots, so a comparison clones neither.
pub fn same_binding(a: Option<&Binding>, b: Option<&Binding>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => same_meaning(x, y) && same_value(&x.value, &y.value) && x.certain == y.certain,
        _ => false,
    }
}

/// `now` widened against `old` ([`Num::widen`]) when the two differ only in the number they hold.
pub fn widen_number(old: Option<&Binding>, now: Option<&Binding>) -> Option<Binding> {
    let (x, y) = (old?, now?);
    let ((p, m), (q, n)) = (x.value.num()?, y.value.num()?);
    let num = m.widen(&m.join(&n));
    (p == q && same_meaning(x, y)).then(|| Binding { value: Value::interval(p, num), certain: false, ..y.clone() })
}

fn same_meaning(x: &Binding, y: &Binding) -> bool {
    one_meaning(&x.meaning, &y.meaning)
        && match (&x.may, &y.may) {
            (None, None) => true,
            (Some(p), Some(q)) => p.len() == q.len() && p.iter().all(|m| q.contains(m)),
            _ => false,
        }
}

/// `a == b`, without reading a shared definition: meanings compare
/// reflexively, and paths mostly hold the definition they copied.
fn one_meaning(a: &Meaning, b: &Meaning) -> bool {
    matches!((a, b), (Meaning::Macro(p), Meaning::Macro(q)) if Rc::ptr_eq(p, q)) || a == b
}

/// Whether two bindings alike hold texts whose tokens stand elsewhere in a file `moves` picks: meanings and
/// values compare without places, and what is set from such a text names them.
pub fn text_moved(a: &Binding, b: &Binding, moves: impl Fn(crate::engine::tex::FileId) -> bool) -> bool {
    let moved = |p: &[Token], q: &[Token]| p.iter().zip(q).any(|(x, y)| x.span != y.span && moves(x.span.file));
    matches!((&a.meaning, &b.meaning), (Meaning::Macro(p), Meaning::Macro(q))
        if !Rc::ptr_eq(p, q) && moved(&p.replacement_text, &q.replacement_text))
        || matches!((&a.value, &b.value), (Value::Toks(p), Value::Toks(q)) if !Rc::ptr_eq(p, q) && moved(p, q))
}

fn same_value(a: &Value, b: &Value) -> bool {
    matches!((a, b), (Value::Toks(p), Value::Toks(q)) if Rc::ptr_eq(p, q))
        || a == b
        || matches!((a, b), (Value::Unknown, Value::Unknown))
        // A record's unknown fields are alike as above.
        || matches!((a, b), (Value::Facts(p), Value::Facts(q)) if p.len() == q.len() && p.iter().zip(q.iter()).all(|(x, y)| same_value(x, y)))
}

/// Why a slot is widened, which decides how much of its texts' structure
/// (the tokens between digit runs: operators, letters) the hull keeps.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reach {
    /// A join a pass runs from: a loop head's, or an uncut summary's. The members are every text a path
    /// reaching it holds, so a hull keeping what all share is their upper bound. A later pass writing
    /// another text widens further ([`Reach::Havoc`]).
    Joined,
    /// Writes no pass checks: a summary toward the loop's entry or one cut short, a call summarized by
    /// its effect, or an unfollowed group end. An unseen write may be any text of its kind: only the class survives, or the one text all members are.
    Havoc,
}

/// Widening at a loop head. A slot the loop still changes after the widening delay may hold anything
/// of its kind: an unknown meaning (a switch stays an undecided switch) and an unknown value. At a loop
/// head ([`Reach`]), texts with the same operators between digit runs keep them, one hull per run
/// ([`shaped`]). Others keep their texts with each digit run as one `digits` token ([`numbers`]), while
/// that leaves at most `sets.meanings` texts. A loop appending digits to a number stays a number. No later pass grows past that.
pub fn widen_slot(
    old: &Option<Binding>,
    new: Option<Binding>,
    sets: SetLimits,
    typed: &Typed,
    reach: Reach,
) -> Option<Binding> {
    if same_slot(old, &new) {
        return new;
    }
    let (Some(x), Some(y)) = (old, &new) else { return join(old.clone(), new, sets, Some(typed)) };
    let (meaning_grows, value_grows) = (!same_meaning(x, y), !same_value(&x.value, &y.value));
    let (xv, yv) = (x.value.num(), y.value.num());
    let toks = typed_toks_join(&[&x.value, &y.value], typed, true);
    // A box's record widens field by field.
    let facts = x.value.widen_fields(&y.value);
    let mut joined = join(old.clone(), new, sets, Some(typed))?;
    // Only `undefined` joined the head's meanings: this join is its own widening, and its code keeps its texts.
    if meaning_grows && defined_grows(x, &joined) {
        use crate::engine::builtins::{Cond, Primitive};
        let switch = matches!(joined.meaning.prim(), Some(Primitive::If(_)));
        // Texts are kept only while no more than the head had: a set growing every pass is hulled.
        let joins = reach == Reach::Joined;
        let had = numbers(x, sets, typed, joins).map_or(usize::MAX, |t| t.len());
        // Name lists (LaTeX float queues) move names between them: exact up to the bound, then hulled.
        let names = name_lists(&joined, typed);
        let texts = || numbers(&joined, sets, typed, joins).filter(|t| names || t.len() <= had);
        // The run structure first: `numbers` would make the `1` of `+1` digits.
        let ops = || joins.then(|| hull_by(&joined, &|t| shaped(t, typed))).flatten();
        (joined.meaning, joined.may) = match (switch, ops()) {
            (true, _) => (Meaning::Primitive(Primitive::If(Cond::Opaque)), None),
            (_, Some(hull)) => hull,
            _ => match texts() {
                Some(mut texts) if texts.len() == 1 => (texts.pop().expect("one text"), None),
                Some(texts) => (Meaning::Unknown, Some(texts.into())),
                // Macros taking arguments are code that no pass can make up texts for: the join's set stays.
                None if takes_arguments(&joined) => (joined.meaning.clone(), joined.may.clone()),
                None => hull_meaning(&joined, typed, reach, sets),
            },
        };
    }
    if value_grows {
        // A bound that still moves goes to the end of the kind's range.
        joined.value = match (xv, yv) {
            _ if facts.is_some() => facts.expect("checked"),
            // An empty hull (a family no write reached yet) grows by joining.
            (Some((a, p)), Some((b, q))) if a == b && p.lo > p.hi => Value::interval(a, p.join(&q)),
            (Some((a, p)), Some((b, q))) if a == b => Value::interval(a, p.widen(&p.join(&q))),
            // Token lists keep their common ends around typed text: a pgfmath stack keeps its braces.
            // A few stay a set.
            _ => match toks {
                Some(toks) => Value::Toks(toks),
                None if joined.value.token_lists().is_some_and(|l| l.len() > 1) => joined.value,
                None => Value::Unknown,
            },
        };
    }
    Some(joined)
}

/// Whether `new` may have a defined meaning `old` may not.
fn defined_grows(old: &Binding, new: &Binding) -> bool {
    let members = |b: &Binding| b.may.as_deref().map_or_else(|| vec![b.meaning.clone()], <[Meaning]>::to_vec);
    let had = members(old);
    members(new).iter().any(|m| *m != Meaning::Undefined && !had.iter().any(|h| one_meaning(h, m)))
}

/// Whether `b` is a set of meanings, each a macro with parameters.
fn takes_arguments(b: &Binding) -> bool {
    b.may.is_some() && is_code(b)
}

/// Every meaning `b` may have is a macro that takes arguments: code, whose
/// texts no pass makes up ([`widen_slot`]).
pub fn is_code(b: &Binding) -> bool {
    let code = |m: &Meaning| m.as_macro().is_some_and(|d| !d.parameter_text.items.is_empty());
    b.may.as_deref().map_or(code(&b.meaning), |may| may.iter().all(code))
}

/// Whether every meaning `b` may have is a parameterless macro whose text
/// is known control sequences only: a list of names, as a float queue.
fn name_lists(b: &Binding, typed: &Typed) -> bool {
    let members = b.may.as_deref().unwrap_or(std::slice::from_ref(&b.meaning));
    members.iter().all(|m| {
        m.as_macro().is_some_and(|d| {
            d.parameter_text.items.is_empty()
                && !d.parameter_text.brace_end
                && d.replacement_text.iter().all(|t| t.cs().is_some() && typed.classify(t).is_none())
        })
    })
}

type Hulled = (Meaning, Option<std::rc::Rc<[Meaning]>>);

/// The meaning and set a widened binding keeps: the macros' hull, still
/// perhaps undefined where the set held that.
fn hull_meaning(b: &Binding, typed: &Typed, reach: Reach, sets: SetLimits) -> Hulled {
    if let Some(kept) = one_names(b, typed, sets.meanings) {
        return kept;
    }
    let limit = sets.text_names;
    let hull = |t: &[&[Token]]| names_hull(t, typed, limit).or_else(|| Some(text_hull(t, typed, reach)));
    hull_by(b, &hull).unwrap_or((Meaning::Unknown, None))
}

/// Pointers: parameterless macros of like prefixes whose texts are each one token, a known name
/// (microtype's `\MT@font` holds a font's name) or one of several such texts. Widened, each stays one of
/// those texts: the set of their meanings while it fits `meanings`, one meaning for one text. `None` otherwise.
fn one_names(b: &Binding, typed: &Typed, meanings: usize) -> Option<Hulled> {
    let members = b.may.as_deref().unwrap_or(std::slice::from_ref(&b.meaning));
    let (mut kept, mut first): (Vec<Meaning>, Option<&crate::engine::tex::MacroDef>) = (Vec::new(), None);
    for m in members.iter().filter(|m| **m != Meaning::Undefined) {
        let Meaning::Macro(d) = m else { return None };
        let name = typed.one_name(&d.replacement_text)?;
        let f = *first.get_or_insert(d);
        if !d.plain() || (d.long, d.outer, d.protected) != (f.long, f.outer, f.protected) {
            return None;
        }
        if !kept.iter().any(|k| k.as_macro().is_some_and(|k| k.replacement_text[0].cs() == Some(name))) {
            kept.push(m.clone());
        }
    }
    if members.contains(&Meaning::Undefined) {
        kept.push(Meaning::Undefined);
    }
    match kept.len() {
        0 => None,
        1 => Some((kept.pop().expect("one"), None)),
        n if n <= meanings => Some((Meaning::Unknown, Some(kept.into()))),
        _ => None,
    }
}

/// Meanings a family of names was given, widened: two or more parameterless
/// macros of like prefixes are their hull ([`hull_meaning`]), so texts that
/// grow per pass (a note per record read) stay one meaning. `None` where
/// `ms` are no such macros.
pub fn macros_hull(ms: &[Meaning], typed: &Typed, limit: usize) -> Option<Meaning> {
    if ms.len() < 2 {
        return None;
    }
    let b = Binding { may: Some(ms.into()), ..Binding::builtin(Meaning::Unknown) };
    let hull = |t: &[&[Token]]| names_hull(t, typed, limit).or_else(|| Some(text_hull(t, typed, Reach::Havoc)));
    macro_hull(&b, &hull)
}

/// Lists of names (`\@elt\bx@A\@elt\bx@B`) as one typed text that may
/// hold their names, in any order and number: a float queue keeps which
/// boxes it holds. `None` for other texts or past `limit` names.
fn names_hull(texts: &[&[Token]], typed: &Typed, limit: usize) -> Option<Vec<Token>> {
    let (names, one) = typed.names_of(texts, limit)?;
    let span = texts.iter().find_map(|t| t.first()).map_or_else(Span::default, |t| t.span);
    Some(vec![Token::new(Tok::Cs(typed.named(one, &names)), span)])
}

/// How texts are hulled into one: `None` where they are refused.
type TextHull<'a> = dyn Fn(&[&[Token]]) -> Option<Vec<Token>> + 'a;

/// [`hull_meaning`] with the texts' hull `hull`: `None` where `b` is no
/// such macro or `hull` refuses its texts.
fn hull_by(b: &Binding, hull: &TextHull<'_>) -> Option<Hulled> {
    let m = macro_hull(b, hull)?;
    Some(match b.may.as_deref().is_some_and(|m| m.contains(&Meaning::Undefined)) {
        true => (Meaning::Unknown, Some(vec![Meaning::Undefined, m].into())),
        false => (m, None),
    })
}

/// A macro without parameters whose text is any text of the classes its texts have, if every defined
/// meaning is such a macro with the same prefixes. Widened, it stays one, which `\ifx` can still tell
/// from other kinds. Its length is bounded only where all texts share one: a widened write that repeats changes it.
fn macro_hull(b: &Binding, hull: &TextHull<'_>) -> Option<Meaning> {
    let members = b.may.as_deref().unwrap_or(std::slice::from_ref(&b.meaning));
    let members: Vec<&Meaning> = members.iter().filter(|m| **m != Meaning::Undefined).collect();
    let mut first: Option<&crate::engine::tex::MacroDef> = None;
    for m in &members {
        let Meaning::Macro(d) = m else { return None };
        let plain = d.plain();
        let f = *first.get_or_insert(d);
        if !plain || (d.long, d.outer, d.protected) != (f.long, f.outer, f.protected) {
            return None;
        }
    }
    let def = first?;
    let texts = members.iter().filter_map(|m| match m {
        Meaning::Macro(d) => Some(&d.replacement_text[..]),
        _ => None,
    });
    let texts: Vec<&[Token]> = texts.collect();
    let text: std::rc::Rc<[Token]> = hull(&texts)?.into();
    Some(Meaning::Macro(std::rc::Rc::new(crate::engine::tex::MacroDef {
        replacement_text: text.into(),
        ..def.clone()
    })))
}

/// Typed text for any text of the classes `texts` have: at a loop head
/// their [`shaped`] hull where they have one, else one token (text
/// inserted between operators is a text that grew, and a summary's write
/// may be any text of its kind).
fn text_hull(texts: &[&[Token]], typed: &Typed, reach: Reach) -> Vec<Token> {
    let shape = (reach == Reach::Joined).then(|| shaped(texts, typed)).flatten();
    shape.unwrap_or_else(|| {
        let texts: Vec<Vec<Token>> = texts.iter().map(|t| unslice(t, typed.interner)).collect();
        run_hull(&texts.iter().map(Vec::as_slice).collect::<Vec<_>>(), typed, false)
    })
}

/// Texts with the same operators between typed runs: the operators stay, one hull per run, so `+1` never
/// folds into the digits before it. A `-` beginning a run is its sign. Sound only where `texts` are all
/// a reaching path may hold ([`Reach::Joined`]). `None` for other shapes.
fn shaped(texts: &[&[Token]], typed: &Typed) -> Option<Vec<Token>> {
    let texts: Vec<Vec<Token>> = texts.iter().map(|t| unslice(t, typed.interner)).collect();
    let lits = |t: &[Token]| {
        let mut lit: Vec<bool> = Vec::with_capacity(t.len());
        for (i, x) in t.iter().enumerate() {
            let sign = x.tok == Tok::Chr('-', Catcode::Other)
                && (i == 0 || lit[i - 1])
                && t.get(i + 1).is_some_and(|n| typed.classify(n).is_some());
            lit.push(typed.classify(x).is_none() && !sign);
        }
        lit
    };
    let op = |t: &Token| matches!(t.tok, Tok::Chr(c, Catcode::Other) if !c.is_ascii_digit());
    // The runs between operators and the operators, in order.
    let parts = |t: &[Token]| {
        let lit = lits(t);
        let (mut runs, mut ops, mut run) = (Vec::new(), Vec::new(), Vec::new());
        for (x, l) in t.iter().zip(lit) {
            if l {
                runs.push(std::mem::take(&mut run));
                ops.push(*x);
            } else {
                run.push(*x);
            }
        }
        runs.push(run);
        (runs, ops)
    };
    let parted: Vec<(Vec<Vec<Token>>, Vec<Token>)> = texts.iter().map(|t| parts(t)).collect();
    let shape = |(runs, ops): &(Vec<Vec<Token>>, Vec<Token>)| {
        (ops.iter().map(|t| t.tok).collect::<Vec<_>>(), runs.iter().map(Vec::is_empty).collect::<Vec<_>>())
    };
    let first = shape(&parted[0]);
    let kept = texts.len() > 1 && !first.0.is_empty() && parted[0].1.iter().all(op);
    if !kept || parted.iter().any(|p| shape(p) != first) {
        return None;
    }
    let mut out = Vec::new();
    for (i, l) in parted[0].1.iter().map(Some).chain([None]).enumerate() {
        if !parted[0].0[i].is_empty() {
            out.extend(run_hull(&parted.iter().map(|(r, _)| &r[i][..]).collect::<Vec<_>>(), typed, true));
        }
        out.extend(l.copied());
    }
    Some(out)
}

/// Typed text for any text of the classes `texts` have, at least one token when each has one. Texts of
/// one bounded length keep it, and several that are one printed number stay it. Between operators (`run`), alike texts stay as they are, and printed
/// integers stay printed ([`printed_hull`]).
fn run_hull(texts: &[&[Token]], typed: &Typed, run: bool) -> Vec<Token> {
    if let [[t], rest @ ..] = texts
        && !rest.is_empty()
        && t.cs().is_some_and(|s| typed.interner.name(s).starts_with(crate::engine::scan::TYPED_DIGITS))
        && rest.iter().all(|r| matches!(r, [u] if u.tok == t.tok))
    {
        return vec![*t];
    }
    if run && texts.iter().all(|t| t.iter().map(|x| x.tok).eq(texts[0].iter().map(|x| x.tok))) {
        return texts[0].to_vec();
    }
    if let Some(text) = printed_hull(texts, typed).filter(|_| run) {
        return text;
    }
    let (mut one, mut class, mut span) = (true, TextClass::EMPTY, None);
    let mut lens: Vec<Option<u32>> = Vec::new();
    for text in texts {
        one &= typed.holds_one(text);
        let len = |t: &Token| text_len(typed.interner, t).or(matches!(t.tok, Tok::Chr(..)).then_some(1));
        lens.push(text.iter().try_fold(0, |n, t| Some(n + len(t)?)));
        for t in *text {
            span = span.or(Some(t.span));
            class = class.union(typed.class_of(t).map_or_else(|| TextClass::of(t.tok), |c| c.0));
        }
    }
    let len = lens.first().copied().flatten().filter(|n| *n > 0 && lens.iter().all(|l| *l == Some(*n)));
    vec![Token::new(Tok::Cs(typed.make(class, one, len)), span.unwrap_or_default())]
}

/// Integer digits as `\the` prints them, after a `-` where negative (tex.web §§ 65, 103): whether it
/// may be negative, holds at least one digit, and its most digits. `None` for other text, or digits of no bound.
fn printed(text: &[Token], typed: &Typed) -> Option<(bool, bool, u32)> {
    use crate::engine::tex::{UNKNOWN_CHAR, UNKNOWN_DIGIT, UNKNOWN_NONZERO};
    let name = |t: &Token| t.cs().map(|s| typed.interner.name(s));
    // A whole typed number: its interval, sign included.
    let whole = |t: &Token| {
        let (lo, hi) = name(t)?.strip_prefix(crate::engine::scan::TYPED_DIGITS)?.split_once('#')?.0.split_once("..")?;
        Some((lo.parse::<i64>().ok()?, hi.parse::<i64>().ok()?))
    };
    let lead = |t: &Token| {
        name(t).filter(|n| n.contains(crate::analysis::machine::LEAD_MARK))?;
        Some((typed.classify(t)?.1, text_len(typed.interner, t)?))
    };
    let digits = |n: i64| n.unsigned_abs().checked_ilog10().unwrap_or(0) + 1;
    let other = |c: char| Tok::Chr(c, Catcode::Other);
    let (neg, text) = match text {
        [t, rest @ ..] if t.tok == other('-') => (true, rest),
        // A sign or first digit, the digits after it (`unknown_number`).
        [t, l] if t.tok == other(UNKNOWN_CHAR) => return lead(l).filter(|l| !l.0).map(|(_, n)| (true, true, n)),
        _ => (false, text),
    };
    match text {
        [t] if matches!(t.tok, Tok::Chr('0' | UNKNOWN_DIGIT, Catcode::Other)) => Some((neg, true, 1)),
        // After a `-`, at least one digit.
        [t] if let Some((one, n)) = lead(t) => (one || !neg).then_some((neg, one, n)),
        [t] if let Some((lo, hi)) = whole(t) => {
            (!neg || lo >= 0).then(|| (neg || lo < 0, true, digits(lo).max(digits(hi))))
        }
        [f, rest @ ..] => {
            let nonzero = matches!(f.tok, Tok::Chr('1'..='9' | UNKNOWN_NONZERO, Catcode::Other))
                || whole(f).is_some_and(|(lo, _)| lo >= 1);
            let len = |t: &Token| match t.tok {
                Tok::Chr('0'..='9' | UNKNOWN_DIGIT, Catcode::Other) => Some(1),
                _ if typed.classify(t)?.0 == TextClass::DIGIT && whole(t).is_none_or(|(lo, _)| lo >= 0) => {
                    text_len(typed.interner, t)
                }
                _ => None,
            };
            let n = text.iter().try_fold(0, |n, t| Some(n + len(t)?))?;
            (nonzero && rest.iter().all(|t| lead(t).is_none())).then_some((neg, true, n))
        }
        [] => None,
    }
}

/// The printed integer any of `texts` is ([`printed`]). The sign is one unknown character before the
/// digits where one may be negative ([`crate::analysis::machine::LEAD_MARK`]). `None` if one is no such
/// text or the digits pass [`MAX_LEN`].
fn printed_hull(texts: &[&[Token]], typed: &Typed) -> Option<Vec<Token>> {
    let (mut neg, mut one, mut len) = (false, true, 0);
    for text in texts {
        let (n, o, l) = printed(text, typed)?;
        (neg, one, len) = (neg || n, one && o, len.max(l));
    }
    let span = texts.iter().find_map(|t| t.first())?.span;
    let lead = |one| Some(Token::new(Tok::Cs(typed.syms[lead_index(one, len)?]), span));
    Some(match neg {
        false => vec![lead(one)?],
        true if one => vec![Token::new(Tok::Chr(crate::engine::tex::UNKNOWN_CHAR, Catcode::Other), span), lead(false)?],
        true => return None,
    })
}

/// `text` with each run of slices spelling a typed number as that number, so a path that read it
/// apart and one that did not hold one text.
fn unslice(text: &[Token], interner: &Interner) -> Vec<Token> {
    let slice = |t: &Token| crate::engine::scan::slice_of(interner.name(t.cs()?));
    use crate::engine::scan::{complete, continues};
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        // As a scan reads them back ([`continues`]): each slice goes on where the last stopped.
        if let Some((mut k, 0, mut j, w)) = slice(&text[i]) {
            let mut n = i + 1;
            while !complete(k, j)
                && let Some((l, a, e, v)) = text.get(n).and_then(slice)
                && v == w
                && continues((k, j), (l, a))
            {
                (k, j, n) = (k.max(l), e, n + 1);
            }
            if complete(k, j)
                && let Some(w) = interner.lookup(&format!("{}{w}", crate::engine::scan::TYPED_DIGITS))
            {
                out.push(Token::new(Tok::Cs(w), text[i].span));
                i = n;
                continue;
            }
        }
        out.push(text[i]);
        i += 1;
    }
    out
}

/// The meanings `b` may have, each a parameterless macro with every digit run made one `digits` token.
/// `None` if one is not such a macro, or there are more than `sets.meanings` texts. Without `joins`
/// ([`Reach::Havoc`]) only where all are one text.
fn numbers(b: &Binding, sets: SetLimits, typed: &Typed, joins: bool) -> Option<Vec<Meaning>> {
    let members = match (&b.may, &b.meaning) {
        (Some(set), _) => set.to_vec(),
        (None, m) => vec![m.clone()],
    };
    let (mut texts, mut wholes): (Vec<Meaning>, Vec<Meaning>) = (Vec::new(), Vec::new());
    for m in members {
        let Meaning::Macro(def) = m else { return None };
        if !def.parameter_text.items.is_empty() || def.parameter_text.brace_end {
            return None;
        }
        let whole = unslice(&def.replacement_text, typed.interner);
        let text = unknown_runs(&whole, typed);
        for (set, text) in [(&mut wholes, whole.into()), (&mut texts, text)] {
            let m = Meaning::Macro(std::rc::Rc::new(crate::engine::tex::MacroDef {
                replacement_text: text.into(),
                ..(*def).clone()
            }));
            if !set.contains(&m) {
                set.push(m);
            }
        }
    }
    // Texts that differ only in how far a number was read apart are one.
    if wholes.len() == 1 {
        return Some(wholes);
    }
    (joins && texts.len() <= sets.meanings).then_some(texts)
}

/// Separates a typed name from its length bound: the most tokens it may hold.
pub const LEN_MARK: char = '\u{5}';
/// Before the class a one-of token's name spells ([`Typed::one_of_class`]). No gap, so the name
/// does not read as partly unknown.
pub const CLASS_MARK: char = '\u{8}';
/// The longest bound a typed name carries: a sign and 19 digits.
pub const MAX_LEN: u32 = i64::MAX.ilog10() + 2;
/// The classes whose text carries a bound: what `\the` and `\number`
/// print (tex.web §§ 65, 103), what `\string` prints (an unknown
/// `\escapechar` is at most one character, tex.web § 63), and hex
/// digits as letters and as printed (`\int_to_Hex:n`).
pub const BOUNDED: [TextClass; 5] = [
    TextClass::DIGIT,
    TextClass::NUMBER,
    TextClass::PRINTED,
    TextClass(TextClass::DIGIT.0 | TextClass::LETTER.0 | TextClass::HEX.0),
    TextClass(TextClass::DIGIT.0 | TextClass::OTHER.0 | TextClass::HEX.0),
];

/// Where the typed name of `class`, lower bound `one`, at most `len`
/// tokens and `serial` (0 the canonical one) stands in the typed names.
pub fn bounded_index(class: TextClass, one: bool, len: u32, serial: usize) -> Option<usize> {
    let b = BOUNDED.iter().position(|c| *c == class)?;
    let serials = crate::analysis::machine::REST_SERIALS + 1;
    (1..=MAX_LEN).contains(&len).then(|| {
        crate::analysis::machine::BOUNDED_BASE
            + (((b * 2 + usize::from(one)) * MAX_LEN as usize + len as usize - 1) * serials + serial)
    })
}

/// Where the printed integers ([`crate::analysis::machine::LEAD_MARK`]) stand in the typed names, after
/// the bounded ones: one name per lower bound and bound.
const LEAD_BASE: usize = crate::analysis::machine::BOUNDED_BASE
    + BOUNDED.len() * 2 * MAX_LEN as usize * (crate::analysis::machine::REST_SERIALS + 1);
/// How many typed names the machine makes.
pub const TYPED_NAMES: usize = LEAD_BASE + 2 * MAX_LEN as usize;

/// Where the printed integer of at most `len` digits, at least one where
/// `one`, stands in the typed names.
pub fn lead_index(one: bool, len: u32) -> Option<usize> {
    (1..=MAX_LEN).contains(&len).then(|| LEAD_BASE + usize::from(one) * MAX_LEN as usize + len as usize - 1)
}

/// The most tokens unknown text `t` may hold: one for an unknown
/// character, the bound a typed name carries, or the length of the
/// spelling of the interval typed digits lie in. Known digits have none:
/// a loop's counter is any digits, whatever its length.
pub fn text_len(interner: &Interner, t: &Token) -> Option<u32> {
    let name = match t.tok {
        Tok::Chr(c, _) if crate::engine::tex::is_unknown_char(c) => return Some(1),
        Tok::Cs(sym) => interner.name(sym),
        _ => return None,
    };
    if let Some((_, len)) = name.rsplit_once(LEN_MARK) {
        return len.parse().ok();
    }
    let typed = name.strip_prefix(crate::engine::scan::TYPED_DIGITS)?;
    // A slice `[i, j)` with its end known; one to the end (`j` 0) is bounded by its interval, as other typed digits are.
    if let Some((_, i, j, _)) = crate::engine::scan::slice_of(name)
        && j > i
    {
        return Some(j - i);
    }
    let (lo, hi) = typed.split(['@', '#']).next()?.split_once("..")?;
    let (lo, hi): (i64, i64) = (lo.parse().ok()?, hi.parse().ok()?);
    let digits = |n: i64| n.unsigned_abs().checked_ilog10().unwrap_or(0) + 1;
    Some(digits(lo).max(digits(hi)) + u32::from(lo < 0))
}

/// [`Typed`] of machine `$m` over `$syms`. A macro, so the borrow of `$m` splits by field.
#[macro_export]
macro_rules! typed {
    ($m:expr, $syms:expr) => {
        $crate::engine::env::Typed {
            interner: &$m.out.interner,
            syms: &$syms,
            digits: $m.unknown_digits,
            more: $m.unknown_more,
            minted: &$m.minted,
            serial: ($m.line_seq.1, $m.out.tex_steps().saturating_sub($m.line_seq.2)),
        }
    };
}
pub use crate::typed;

/// Typed names an env call gave.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Minted {
    /// Those not yet interned, in the order of their symbols.
    pub new: Vec<String>,
    /// Those interned before. An earlier run may have interned a name this run has not bound.
    pub known: Vec<Sym>,
}

impl Minted {
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.new.is_empty() && self.known.is_empty()
    }
}

/// The names of typed unknown text, for widening without the machine: what a token stands for, and
/// the token for a class.
pub struct Typed<'a> {
    pub interner: &'a Interner,
    /// The name per class and lower bound, `class * 2 + one`.
    pub syms: &'a [Sym],
    pub digits: Sym,
    pub more: Sym,
    /// Typed names made here. The machine interns and binds them after the env call
    /// ([`crate::analysis::machine::Machine::mint`]).
    pub minted: &'a std::cell::RefCell<Minted>,
    /// The line and steps since it began, which name the numbers made here
    /// ([`crate::analysis::machine::Machine::digits_in`]).
    pub serial: (u64, u64),
}

/// The name of typed text of `class`, at least one token where `one`,
/// that may hold the control sequences `names` (sorted, each once).
pub fn named_text(class: TextClass, one: bool, names: impl Iterator<Item = impl AsRef<str>>) -> String {
    use crate::analysis::machine::{TYPED_TEXT, UNKNOWN_NAME, UNKNOWN_NAME_GAP};
    let mut name = format!("{UNKNOWN_NAME}{TYPED_TEXT}{}{}", class.spell(), if one { '+' } else { '*' });
    for n in names {
        name.push(UNKNOWN_NAME_GAP);
        name.push_str(n.as_ref());
    }
    name
}

impl Typed<'_> {
    /// The digits of the number in `num` that joins `runs`, one typed name per join: named by where it is
    /// made and the runs, since two joins at one step make two numbers. The machine gives the name its
    /// interval ([`crate::analysis::machine::Machine::mint`]).
    pub fn number(&self, num: crate::engine::value::Num, runs: &[&[Token]], span: Span) -> Vec<Token> {
        use std::hash::{Hash, Hasher};
        if num.lo == num.hi {
            return num.lo.to_string().chars().map(|c| Token::new(Tok::Chr(c, Catcode::Other), span)).collect();
        }
        let mut hash = std::hash::DefaultHasher::new();
        for t in runs.iter().flat_map(|r| r.iter()) {
            match t.tok {
                Tok::Cs(s) => self.interner.name(s).hash(&mut hash),
                tok => tok.hash(&mut hash),
            }
        }
        let mut minted = self.minted.borrow_mut();
        let ((line, steps), at) = (self.serial, minted.new.len());
        // Four places: never the name of a number the machine made.
        let name = format!(
            "{}{}..{}#{line}.{steps}.{at}.{}",
            crate::engine::scan::TYPED_DIGITS,
            num.lo,
            num.hi,
            hash.finish()
        );
        let sym = match self.interner.lookup(&name) {
            Some(sym) => {
                minted.known.push(sym);
                sym
            }
            None => {
                minted.new.push(name);
                Sym((self.interner.len() + at) as u32)
            }
        };
        vec![Token::new(Tok::Cs(sym), span)]
    }

    /// Typed text holding only `names`, at least one token where `one`. Interned if known, else minted.
    pub fn named(&self, one: bool, names: &std::collections::BTreeSet<String>) -> Sym {
        let name = named_text(TextClass::EMPTY, one, names.iter());
        let mut minted = self.minted.borrow_mut();
        if let Some(sym) = self.interner.lookup(&name) {
            minted.known.push(sym);
            return sym;
        }
        let at = minted.new.iter().position(|n| *n == name).unwrap_or_else(|| {
            minted.new.push(name);
            minted.new.len() - 1
        });
        Sym((self.interner.len() + at) as u32)
    }

    /// The class, lower bound and control sequences a typed name spells,
    /// `None` for any other name.
    pub fn parse_name(name: &str) -> Option<(TextClass, bool, Vec<&str>)> {
        let name = name.split_once(crate::analysis::machine::REST_SERIAL).map_or(name, |(name, _)| name);
        if name == crate::analysis::machine::MORE_DIGITS {
            return Some((TextClass::DIGIT, false, Vec::new()));
        }
        let rest = name
            .strip_prefix(crate::analysis::machine::UNKNOWN_NAME)?
            .strip_prefix(crate::analysis::machine::TYPED_TEXT)?;
        let mut parts = rest.split(crate::analysis::machine::UNKNOWN_NAME_GAP);
        let head = parts.next()?;
        let (spelled, one) = head.split_at(head.len().checked_sub(1)?);
        Some((TextClass::parse(spelled)?, one == "+", parts.collect()))
    }

    /// What `t` stands for when it is unknown text, one unknown character
    /// or a known digit: its class and whether it is at least one token.
    pub fn classify(&self, t: &Token) -> Option<(TextClass, bool)> {
        match t.tok {
            Tok::Chr(c, Catcode::Other) if c.is_ascii_digit() => Some((TextClass::DIGIT, true)),
            Tok::Chr(c, _) if crate::engine::tex::is_unknown_char(c) => Some((TextClass::of(t.tok), true)),
            Tok::Cs(sym) if sym == self.digits => Some((TextClass::DIGIT, true)),
            Tok::Cs(sym) if sym == self.more => Some((TextClass::DIGIT, false)),
            Tok::Cs(sym) => {
                let name = self.interner.name(sym);
                if name.starts_with(crate::engine::scan::TYPED_DIGITS) {
                    return Some((TextClass::DIGIT, true));
                }
                // Text holding named control sequences is left as is: a run cannot be named here.
                match Self::parse_name(name) {
                    Some((class, one, cs)) if cs.is_empty() => Some((class, one)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The class of the texts a one-of token ([`crate::analysis::machine::Machine::one_of`])
    /// stands for, which its name spells after its [`CLASS_MARK`].
    pub fn one_of_class(&self, t: &Token) -> Option<(TextClass, bool)> {
        let name = self.interner.name(t.cs()?);
        let rest = name
            .strip_prefix(crate::analysis::machine::UNKNOWN_NAME)?
            .strip_prefix(crate::analysis::machine::explore::ONE_OF)?;
        let (_, head) = rest.rsplit_once(CLASS_MARK)?;
        let head = head.split(crate::analysis::machine::UNKNOWN_NAME_GAP).next()?;
        let (spelled, one) = head.split_at(head.len().checked_sub(1)?);
        Some((TextClass::parse(spelled)?, one == "+"))
    }

    /// The names a one-of token of lists of names spells after its class
    /// ([`Typed::names_of`]): `None` for other tokens.
    pub fn one_of_names(&self, t: &Token) -> Option<Vec<&str>> {
        let name = self.interner.name(t.cs()?);
        let rest = name
            .strip_prefix(crate::analysis::machine::UNKNOWN_NAME)?
            .strip_prefix(crate::analysis::machine::explore::ONE_OF)?;
        let (_, head) = rest.rsplit_once(CLASS_MARK)?;
        let names: Vec<&str> = head.split(crate::analysis::machine::UNKNOWN_NAME_GAP).skip(1).collect();
        (!names.is_empty()).then_some(names)
    }

    /// The token `text` is, if it is one known control sequence or a one-of token for lists of names
    /// ([`Typed::one_of_names`]). No name is minted here.
    pub fn one_name(&self, text: &[Token]) -> Option<Sym> {
        let [t] = text else { return None };
        let sym = t.cs().filter(|s| (s.0 as usize) < self.interner.len())?;
        let plain = !self.interner.name(sym).starts_with(|c: char| c < ' ');
        (plain || self.one_of_names(t).is_some()).then_some(sym)
    }

    /// The names texts of names only may hold, and whether every text holds one: plain names, typed
    /// names ([`named_text`]) and one-of tokens of such lists. `None` for other texts or past `limit`.
    pub fn names_of(&self, texts: &[&[Token]], limit: usize) -> Option<(std::collections::BTreeSet<String>, bool)> {
        let (mut names, mut one) = (std::collections::BTreeSet::new(), true);
        for text in texts {
            let mut some = false;
            for t in *text {
                let sym = t.cs()?;
                if let Some(cs) = self.one_of_names(t) {
                    names.extend(cs.into_iter().map(str::to_owned));
                    some |= self.one_of_class(t)?.1;
                    continue;
                }
                // Made by this env call: not interned yet.
                let minted = (sym.0 as usize)
                    .checked_sub(self.interner.len())
                    .and_then(|k| self.minted.borrow().new.get(k).cloned());
                let name = minted.as_deref().unwrap_or_else(|| self.interner.name(sym));
                match Self::parse_name(name) {
                    Some((class, o, cs)) if class == TextClass::EMPTY && !cs.is_empty() => {
                        names.extend(cs.into_iter().map(str::to_owned));
                        some |= o;
                    }
                    // A marker stands for text, not for itself.
                    _ if name.starts_with(|c: char| c < ' ') => return None,
                    _ => {
                        names.insert(name.to_owned());
                        some = true;
                    }
                }
            }
            one &= some;
        }
        (!names.is_empty() && names.len() <= limit).then_some((names, one))
    }

    /// Whether `text` holds at least one token: some token of it is not
    /// typed text that may be empty.
    pub fn holds_one(&self, text: &[Token]) -> bool {
        text.iter().any(|t| self.class_of(t).is_none_or(|(_, one)| one))
    }

    /// The class of typed text or of one of several texts `t` stands for,
    /// and whether it holds at least one token.
    pub fn class_of(&self, t: &Token) -> Option<(TextClass, bool)> {
        self.classify(t).or_else(|| self.one_of_class(t))
    }

    /// The token for typed text, `None` for the empty text: a token for it would be a `\@elt` delimiter
    /// no list matches (a float list it heads never pops).
    pub fn text(&self, class: TextClass, one: bool, len: Option<u32>, span: Span) -> Option<Token> {
        (class != TextClass::EMPTY || one).then(|| Token::new(Tok::Cs(self.make(class, one, len)), span))
    }

    pub fn make(&self, class: TextClass, one: bool, len: Option<u32>) -> Sym {
        if let Some(i) = len.and_then(|len| bounded_index(class, one, len, 0)) {
            return self.syms[i];
        }
        match (class, one) {
            (TextClass::DIGIT, true) => self.digits,
            (TextClass::DIGIT, false) => self.more,
            _ => self.syms[class.0 as usize * 2 + usize::from(one)],
        }
    }
}

/// `text` with every run of unknown text (digits `0`–`9` of category 12,
/// unknown characters, typed unknown text) as one typed token of the class
/// the run spans, at least one token when any part of the run is (tex.web
/// § 465 prints a number as such characters).
pub fn unknown_runs(text: &[Token], typed: &Typed) -> std::rc::Rc<[Token]> {
    let mut out: Vec<Token> = Vec::with_capacity(text.len());
    let mut run: Option<(TextClass, bool, Option<u32>, Span)> = None;
    let flush = |run: &mut Option<(TextClass, bool, Option<u32>, Span)>, out: &mut Vec<Token>| {
        if let Some((class, one, len, span)) = run.take() {
            out.extend(typed.text(class, one, len, span));
        }
    };
    for t in text {
        match typed.classify(t) {
            Some((class, one)) => {
                let len = text_len(typed.interner, t);
                run = Some(match run {
                    Some((c, o, l, span)) => (c.union(class), o || one, l.zip(len).map(|(a, b)| a + b), span),
                    None => (class, one, len, t.span),
                });
            }
            None => {
                flush(&mut run, &mut out);
                out.push(*t);
            }
        }
    }
    flush(&mut run, &mut out);
    out.into()
}

/// [`unknown_runs`] of two texts that agree outside their runs. A run they spell differently keeps the
/// tokens both spell alike at its start and end, and only the middle becomes one typed token. Else the
/// five zeros a delimited argument counts after a differing digit lose their length, and a path reads
/// past the delimiter. `None` when the texts differ elsewhere. The differing parts join to one token of
/// both classes, at least one character only where both are, of their length if they agree.
pub fn unknown_runs_apart(a: &[Token], b: &[Token], typed: &Typed) -> Option<Vec<Token>> {
    let split = |text: &[Token]| {
        let mut segs: Vec<(bool, usize, usize)> = Vec::new();
        for (i, t) in text.iter().enumerate() {
            let run = typed.classify(t).is_some();
            match segs.last_mut() {
                Some(last) if run && last.0 => last.2 = i + 1,
                _ => segs.push((run, i, i + 1)),
            }
        }
        segs
    };
    let (sa, sb) = (split(a), split(b));
    if sa.len() != sb.len() {
        return None;
    }
    let toks = |t: &[Token]| t.iter().map(|t| t.tok).collect::<Vec<_>>();
    let mut out = Vec::with_capacity(a.len());
    for (x, y) in sa.iter().zip(&sb) {
        let (ra, rb) = (&a[x.1..x.2], &b[y.1..y.2]);
        if x.0 != y.0 {
            return None;
        }
        if !x.0 {
            if toks(ra) != toks(rb) {
                return None;
            }
            out.extend_from_slice(ra);
            continue;
        }
        if toks(ra) == toks(rb) {
            out.extend(unknown_runs(ra, typed).iter());
            continue;
        }
        let pre = ra.iter().zip(rb).take_while(|(p, q)| p.tok == q.tok).count().min(ra.len().min(rb.len()) - 1);
        let room = ra.len().min(rb.len()) - 1 - pre;
        let suf = ra.iter().rev().zip(rb.iter().rev()).take_while(|(p, q)| p.tok == q.tok).count().min(room);
        let (ma, mb) = (&ra[pre..ra.len() - suf], &rb[pre..rb.len() - suf]);
        // The differing parts: one token for either.
        let (ca, cb) = (unknown_runs(ma, typed), unknown_runs(mb, typed));
        let (&[ta], &[tb]) = (&ca[..], &cb[..]) else { return None };
        let ((class, one), (other, more)) = (typed.classify(&ta)?, typed.classify(&tb)?);
        // Lengths that differ stay open: a bound that grows each pass would never settle.
        let len = text_len(typed.interner, &ta).filter(|&x| text_len(typed.interner, &tb) == Some(x));
        out.extend_from_slice(&ra[..pre]);
        out.extend(typed.text(class.union(other), one && more, len, ta.span));
        out.extend_from_slice(&ra[ra.len() - suf..]);
    }
    Some(out)
}

/// `binding` at a loop head ([`crate::analysis::machine`]): any value, and a macro's meanings as their [`macro_hull`].
fn widened(mut binding: Binding, typed: &Typed, sets: SetLimits) -> Binding {
    binding.value = Value::Unknown;
    if !is_code(&binding) && (matches!(binding.meaning, Meaning::Macro(_)) || binding.may.is_some()) {
        (binding.meaning, binding.may) = hull_meaning(&binding, typed, Reach::Havoc, sets);
    }
    binding.certain = false;
    binding
}

pub fn join_slot(a: Option<Binding>, b: Option<Binding>, sets: SetLimits) -> Option<Binding> {
    join(a, b, sets, None)
}

/// Least upper bound of two possible bindings: a name the paths gave different meanings keeps up to `sets.meanings` of
/// them.
fn join(a: Option<Binding>, b: Option<Binding>, sets: SetLimits, typed: Option<&Typed>) -> Option<Binding> {
    match (a, b) {
        (None, None) => None,
        // Undefined on the other path. It keeps its meaning where defined, and a test of definedness sees both (`may`).
        (Some(x), None) | (None, Some(x))
            if x.may.is_some() || !matches!(x.meaning, Meaning::Unknown | Meaning::Undefined) =>
        {
            let mut may: Vec<Meaning> = x.may.as_deref().map_or_else(|| vec![x.meaning.clone()], <[Meaning]>::to_vec);
            if !may.contains(&Meaning::Undefined) {
                may.push(Meaning::Undefined);
            }
            let meaning = if may.len() > sets.meanings + 1 { Meaning::Unknown } else { x.meaning.clone() };
            let may = (may.len() <= sets.meanings + 1).then(|| may.into());
            Some(Binding { meaning, may, certain: false, value: Value::Unknown, ..x })
        }
        // Never assigned on the other path: its default there is not known here.
        (Some(x), None) | (None, Some(x)) => {
            Some(Binding { certain: false, value: x.value.join(&Value::Unknown, sets), ..x })
        }
        (Some(x), Some(y)) => {
            // The meanings either path may have given the name, or `None` if one is unknown.
            let members = |b: &Binding| match (&b.may, &b.meaning) {
                (Some(set), _) => Some(set.to_vec()),
                (None, Meaning::Unknown) => None,
                (None, m) => Some(vec![m.clone()]),
            };
            let set = match (members(&x), members(&y)) {
                (Some(mut a), Some(b)) => {
                    for m in b {
                        if !a.contains(&m) {
                            a.push(m);
                        }
                    }
                    Some(a)
                }
                _ => None,
            };
            // Top on one side only is not the other side's set (D1).
            let same = x.meaning == y.meaning
                && set.as_ref().map_or(members(&x).is_none() && members(&y).is_none(), |s| s.len() == 1);
            let defs = union_defs(x.defs, &y.defs);
            let mut value = x.value.clone().join(&y.value, sets);
            if matches!(value, Value::Unknown)
                && let Some(typed) = typed
                && let Some(text) = typed_toks_join(&[&x.value, &y.value], typed, false)
            {
                value = Value::Toks(text);
            }
            // A switch on one path and not the other is still a conditional, an undecided one.
            use crate::engine::builtins::{Cond, Primitive};
            let switch = |m: &Meaning| matches!(m.prim(), Some(Primitive::If(Cond::True | Cond::False | Cond::Opaque)));
            let (meaning, may) = match (same, switch(&x.meaning) && switch(&y.meaning), set) {
                (true, ..) => (x.meaning, x.may),
                (false, true, set) => {
                    let set = set.unwrap_or_default();
                    let mut known = set.iter().filter(|m| switch(m));
                    let one = known.next().filter(|_| known.next().is_none()).cloned();
                    let m = one.unwrap_or(Meaning::Primitive(Primitive::If(Cond::Opaque)));
                    let may = set.contains(&Meaning::Undefined).then(|| vec![m.clone(), Meaning::Undefined].into());
                    (m, may)
                }
                // One meaning or undefined: read with that meaning, as the one-sided join leaves it.
                (false, false, Some(set)) if maybe_undefined(&set).is_some() => {
                    (maybe_undefined(&set).expect("checked").clone(), Some(set.into()))
                }
                // Texts differing only in numbers are one text with those numbers typed: a set would split every path.
                (false, false, Some(set)) if let Some(m) = typed.and_then(|t| numbers_join(&set, t)) => (m, None),
                (false, false, Some(set)) if set.len() <= sets.meanings => (Meaning::Unknown, Some(set.into())),
                // Past the limit, macros differing in balanced text without control sequences are one macro with that
                // part typed.
                (false, false, Some(set)) => match typed.and_then(|typed| typed_join(&set, typed, false)) {
                    Some(meaning) => (meaning, None),
                    // Lists of names: one list of the names they hold.
                    None => typed
                        .and_then(|typed| {
                            let b = Binding { may: Some(set.into()), ..Binding::builtin(Meaning::Unknown) };
                            hull_by(&b, &|t| names_hull(t, typed, sets.text_names))
                        })
                        .unwrap_or((Meaning::Unknown, None)),
                },
                (false, false, _) => (Meaning::Unknown, None),
            };
            let (certain, global) = (x.certain && y.certain, x.global && y.global);
            Some(Binding { meaning, may, value, defs, certain, global })
        }
    }
}

/// The definitions of either side, sorted, each once. Sorted sides merge linearly: a name redefined in many arms holds
/// thousands, and a sort per join made a run quadratic.
fn union_defs(a: Defs, b: &Defs) -> Defs {
    let sorted = |d: &[Made]| d.is_sorted_by(|x, y| x < y);
    if !sorted(&a) || !sorted(b) {
        let mut d = a;
        d.extend(b.iter().copied());
        d.sort_unstable();
        d.dedup();
        return few_calls(d);
    }
    if a == *b || b.is_empty() {
        return a;
    }
    let mut d = Defs::with_capacity(a.len() + b.len());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let next = a[i].min(b[j]);
        i += usize::from(a[i] == next);
        j += usize::from(b[j] == next);
        d.push(next);
    }
    d.extend(a[i..].iter().chain(&b[j..]).copied());
    few_calls(d)
}

/// `defs`, sorted, with the last [`Made::CALLS`] calls of each site.
fn few_calls(mut defs: Defs) -> Defs {
    if defs.len() > Made::CALLS {
        let all = std::mem::take(&mut defs);
        let past = |i: usize| all.get(i + Made::CALLS).is_some_and(|later| later.site == all[i].site);
        defs = (0..all.len()).filter(|&i| !past(i)).map(|i| all[i]).collect();
    }
    defs
}

/// The one meaning of `set` besides being undefined, when that is all it holds.
fn maybe_undefined(set: &[Meaning]) -> Option<&Meaning> {
    match set {
        [Meaning::Undefined, m] | [m, Meaning::Undefined] if !matches!(m, Meaning::Unknown | Meaning::Undefined) => {
            Some(m)
        }
        _ => None,
    }
}

/// Tokens all `texts` share at their beginning and end, the end not reaching into the beginning
/// ([`keep_ends`]). Widened, typed text next to the middle joins it, so the next pass meets one typed token.
fn common_ends(texts: &[&[Token]], typed: &Typed, widen: bool) -> (usize, usize) {
    let first = texts[0];
    let head =
        (0..first.len()).take_while(|&i| texts.iter().all(|t| t.get(i).is_some_and(|x| x.tok == first[i].tok))).count();
    let shortest = texts.iter().map(|t| t.len()).min().unwrap_or(0);
    let suffix = (0..shortest)
        .take_while(|&i| texts.iter().all(|t| t[t.len() - 1 - i].tok == first[first.len() - 1 - i].tok))
        .count();
    let (mut head, mut tail) = keep_ends(head, suffix, shortest);
    while widen && head > 0 && typed.classify(&first[head - 1]).is_some() {
        head -= 1;
    }
    while widen && tail > 0 && typed.classify(&first[first.len() - tail]).is_some() {
        tail -= 1;
    }
    (head, tail)
}

/// The common beginning and end two or more texts keep around their differing middle, from their common
/// prefix and suffix and the shortest one's length: the beginning as long as it goes, yet where it
/// swallows a whole text, its last token goes to the end. A text that grows by `piece/` per pass
/// (`\\pgfkeys@pathtoks`) then stays one that ends in `/`, which a delimited read (`#1/\\relax`) needs.
pub fn keep_ends(prefix: usize, suffix: usize, shortest: usize) -> (usize, usize) {
    let head = prefix.min(shortest);
    match (shortest - head).min(suffix) {
        0 if head == shortest && head > 0 && suffix > 0 => (head - 1, 1),
        tail => (head, tail),
    }
}

/// The shape of a family of texts (an expl3 kind's constants): the ends all
/// share around typed text of the classes between them, at least one token
/// when each middle has one. `None` for fewer than two texts or no common end.
pub fn ends_hull(texts: &[&[Token]], typed: &Typed) -> Option<Vec<Token>> {
    let (head, tail) = (texts.len() >= 2).then(|| common_ends(texts, typed, true))?;
    if head + tail == 0 {
        return None;
    }
    let first = texts[0];
    let (mut class, mut one) = (TextClass::EMPTY, true);
    for t in texts {
        let middle = &t[head..t.len() - tail];
        one &= typed.holds_one(middle);
        for x in middle {
            class = class.union(typed.class_of(x).map_or_else(|| TextClass::of(x.tok), |c| c.0));
        }
    }
    Some(join_ends(first, head, tail, |span| typed.text(class, one, None, span)))
}

/// The first `head` and last `tail` tokens of `first` around `middle`, made at their seam.
fn join_ends(first: &[Token], head: usize, tail: usize, middle: impl FnOnce(Span) -> Option<Token>) -> Vec<Token> {
    let span = first.get(head).or(first.last()).map_or(Span::default(), |t| t.span);
    let mut text = first[..head].to_vec();
    text.extend(middle(span));
    text.extend_from_slice(&first[first.len() - tail..]);
    text
}

/// The texts of the parameterless macros `set`, and the first one's definition. `None` for any other meaning.
fn plain_macro_texts(set: &[Meaning]) -> Option<(Vec<&[Token]>, &crate::engine::tex::MacroDef)> {
    let mut texts: Vec<&[Token]> = Vec::with_capacity(set.len());
    let mut def = None;
    for m in set {
        let Meaning::Macro(d) = m else { return None };
        if !d.parameter_text.items.is_empty() || d.parameter_text.brace_end || d.arg_spec.is_some() {
            return None;
        }
        texts.push(&d.replacement_text);
        def.get_or_insert(d);
    }
    Some((texts, def?))
}

/// `def` with `text` as its replacement.
fn with_text(def: &crate::engine::tex::MacroDef, text: Vec<Token>) -> Meaning {
    Meaning::Macro(std::rc::Rc::new(crate::engine::tex::MacroDef { replacement_text: text.into(), ..def.clone() }))
}

/// What `parts` may hold: their classes, whether each holds a token, and the hull of their bounds, each
/// the sum of its tokens'. `None` for a control sequence or an unbalanced brace.
fn parts_shape<'a>(parts: impl Iterator<Item = &'a [Token]>, typed: &Typed) -> Option<(TextClass, bool, Option<u32>)> {
    let (mut class, mut one, mut len) = (TextClass::EMPTY, true, Some(0));
    for part in parts {
        one &= typed.holds_one(part);
        let sum = part.iter().try_fold(0, |n, x| Some(n + text_len(typed.interner, x)?));
        len = len.zip(sum).map(|(a, b)| a.max(b));
        let mut depth = 0i32;
        for x in part {
            match x.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                Tok::Chr(_, Catcode::End) => depth -= 1,
                _ => {}
            }
            if depth < 0 {
                return None;
            }
            class = class.union(typed.class_of(x).map_or_else(|| TextClass::of(x.tok), |c| c.0));
        }
        if depth != 0 || class.contains(TextClass::CS) {
            return None;
        }
    }
    Some((class, one, len))
}

/// One macro for the parameterless macros `set`: common beginning and end, and typed text between them when
/// that is balanced and holds no control sequence. `None` otherwise. Widened, the middle has no length bound.
fn typed_join(set: &[Meaning], typed: &Typed, widen: bool) -> Option<Meaning> {
    let (texts, def) = plain_macro_texts(set)?;
    let first = texts[0];
    let (head, tail) = common_ends(&texts, typed, widen);
    if let Some(text) = stretches_join(&texts, typed, widen, TextClass(!TextClass::CS.0)) {
        return Some(with_text(def, text));
    }
    let (class, one, len) = parts_shape(texts.iter().map(|t| &t[head..t.len() - tail]), typed)?;
    let text = join_ends(first, head, tail, |span| typed.text(class, one, len.filter(|_| !widen), span));
    Some(with_text(def, text))
}

/// Parameterless macros of one length whose texts differ only in numbers: one macro, the
/// numbers typed digits ([`stretches_join`]).
fn numbers_join(set: &[Meaning], typed: &Typed) -> Option<Meaning> {
    let (texts, def) = plain_macro_texts(set)?;
    let number = TextClass(TextClass::DIGIT.0 | TextClass::SIGN.0);
    let is_number = |t: &Token| number.contains(typed.class_of(t).map_or_else(|| TextClass::of(t.tok), |c| c.0));
    // Each text as the tokens between its numbers, and its numbers.
    let parted = |t: &[Token]| {
        let (mut rest, mut runs, mut run) = (Vec::new(), Vec::new(), (0, 0));
        for (k, x) in t.iter().enumerate() {
            if is_number(x) {
                if run.1 == run.0 {
                    run = (k, k);
                }
                run.1 = k + 1;
            } else {
                runs.push(run);
                rest.push(x.tok);
                run = (k + 1, k + 1);
            }
        }
        runs.push(run);
        (rest, runs)
    };
    let parts: Vec<_> = texts.iter().map(|t| parted(t)).collect();
    // Only structured text (commands between the numbers): a number alone keeps its set.
    if parts.iter().any(|p| p.0 != parts[0].0) || !parts[0].0.iter().any(|t| matches!(t, Tok::Cs(_))) {
        return None;
    }
    let first = texts[0];
    let mut text = Vec::with_capacity(first.len());
    for (i, &(a, b)) in parts[0].1.iter().enumerate() {
        let runs: Vec<&[Token]> = texts.iter().zip(&parts).map(|(t, p)| &t[p.1[i].0..p.1[i].1]).collect();
        // A differing number is data only where it begins an argument or a value, not in a command (`\count1`).
        let opens = |t: &[Token], p: &(Vec<Tok>, Vec<(usize, usize)>)| {
            p.1[i].0.checked_sub(1).is_none_or(|k| matches!(t[k].tok, Tok::Chr(_, Catcode::Begin) | Tok::Chr('=', _)))
        };
        match runs.iter().all(|r| r.iter().map(|x| x.tok).eq(first[a..b].iter().map(|x| x.tok))) {
            true => text.extend_from_slice(&first[a..b]),
            false if texts.iter().zip(&parts).all(|(t, p)| opens(t, p)) => {
                text.extend(number_hull(&runs, typed).or_else(|| stretch_join(&runs, typed, false, number))?)
            }
            false => return None,
        }
        if let Some(&x) = first.get(b) {
            text.push(x);
        }
    }
    Some(with_text(def, text))
}

/// Decimals as `\the` prints them ([`crate::engine::scan::printed_number`], digits after a point) with typed
/// integer parts: the digits of the integers' hull keep sign and bounds, the fractions join apart. An integer
/// part equal to the hull is kept, so a join settles.
fn number_hull(runs: &[&[Token]], typed: &Typed) -> Option<Vec<Token>> {
    let point = Tok::Chr('.', Catcode::Other);
    let name = |t: &Token| t.cs().map(|s| typed.interner.name(s));
    let (ints, fracs): (Vec<&[Token]>, Vec<&[Token]>) =
        runs.iter().map(|r| r.split_at(r.iter().position(|t| t.tok == point).unwrap_or(r.len()))).unzip();
    let typed_int =
        |r: &[Token]| r.iter().any(|t| name(t).is_some_and(|n| n.starts_with(crate::engine::scan::TYPED_DIGITS)));
    if !ints.iter().any(|r| typed_int(r)) || fracs.iter().any(|f| f.is_empty() != fracs[0].is_empty()) {
        return None;
    }
    let nums: Vec<_> =
        ints.iter().map(|r| crate::engine::scan::printed_number(r, typed.interner)).collect::<Option<_>>()?;
    let hull = nums.iter().copied().reduce(|a, b| a.join(&b))?;
    let mut text = match ints.iter().zip(&nums).find(|(r, n)| **n == hull && r.len() == 1) {
        Some((r, _)) => r.to_vec(),
        None => typed.number(hull, &ints, ints[0].first()?.span),
    };
    if let Some(&[dot, ..]) = fracs.first().map(|f| &f[..]) {
        let digits: Vec<&[Token]> = fracs.iter().map(|f| &f[1..]).collect();
        text.push(dot);
        match digits.iter().all(|d| d.iter().map(|t| t.tok).eq(digits[0].iter().map(|t| t.tok))) {
            true => text.extend_from_slice(digits[0]),
            false => text.extend(stretch_join(&digits, typed, false, TextClass::DIGIT)?),
        }
    }
    Some(text)
}

/// Texts of one length alike but for stretches apart: each stretch joins alone, as typed text of at most `allow`.
fn stretches_join(texts: &[&[Token]], typed: &Typed, widen: bool, allow: TextClass) -> Option<Vec<Token>> {
    let first = *texts.first()?;
    if texts.len() < 2 || texts.iter().any(|t| t.len() != first.len()) {
        return None;
    }
    let alike = |k: usize| texts.iter().all(|t| t[k].tok == first[k].tok);
    let mut text = Vec::with_capacity(first.len());
    let mut k = 0;
    while k < first.len() {
        if alike(k) {
            text.push(first[k]);
            k += 1;
            continue;
        }
        let end = (k..first.len()).find(|&j| alike(j)).unwrap_or(first.len());
        let parts: Vec<&[Token]> = texts.iter().map(|t| &t[k..end]).collect();
        text.extend(stretch_join(&parts, typed, widen, allow)?);
        k = end;
    }
    Some(text)
}

/// [`typed_join`] of stretches that differ: typed text of what they may hold, or `None` for a control
/// sequence, an unbalanced brace or a class past `allow`.
fn stretch_join(parts: &[&[Token]], typed: &Typed, widen: bool, allow: TextClass) -> Option<Vec<Token>> {
    let (class, one, len) = parts_shape(parts.iter().copied(), typed)?;
    if !allow.contains(class) {
        return None;
    }
    let span = parts[0].first().map_or(Span::default(), |t| t.span);
    Some(typed.text(class, one, len.filter(|_| !widen), span).into_iter().collect())
}

/// Path switches and the slots they carried, for `--stats -vvvv`.
pub static RESUMES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static RESUME_SLOTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Token lists past `sets.values`: common beginning and end around typed text, as [`typed_join`]
/// widens macros. A pgfmath stack keeps its braces and its numbers stay digits (tex.web § 1227).
fn typed_toks_join(values: &[&Value], typed: &Typed, widen: bool) -> Option<std::rc::Rc<[Token]>> {
    let mut set = Vec::new();
    for v in values {
        for t in v.token_lists()? {
            let def = crate::engine::tex::MacroDef {
                parameter_text: Default::default(),
                arg_spec: None,
                replacement_text: t.into(),
                long: false,
                outer: false,
                protected: false,
            };
            set.push(Meaning::Macro(std::rc::Rc::new(def)));
        }
    }
    match typed_join(&set, typed, widen)? {
        Meaning::Macro(d) => Some(d.replacement_text.rc()),
        _ => None,
    }
}

/// The text a meaning copies through: a parameterless, non-`\protected`, non-`\outer` macro whose
/// non-empty text is characters expansion leaves alone (none active, no `#`). An `\edef` appends it unread.
pub fn copied_text(meaning: &Meaning) -> Option<&crate::engine::tex::Body> {
    let Meaning::Macro(m) = meaning else { return None };
    let text = &m.replacement_text;
    let plain = m.arg_spec.is_none()
        && m.parameter_text.items.is_empty()
        && !m.parameter_text.brace_end
        && !m.protected
        && !m.outer
        && !text.is_empty()
        && text
            .iter()
            .all(|t| matches!(t.tok, crate::engine::tex::Tok::Chr(_, cat) if !matches!(cat, Catcode::Active | Catcode::Param)));
    plain.then_some(text)
}

#[cfg(test)]
mod tests {
    /// Renumbering a state's vertices copies what names a moved vertex and shares the rest, as a
    /// clone would. Bug pinned: the rerun of a build renumbered its record through its encoding, and
    /// with it held every binding and macro text of the packages twice (150 MB for biblatex and TikZ).
    #[test]
    fn a_renumbered_copy_shares_what_names_no_moved_vertex() {
        use super::*;
        use crate::fixed::{Chunked, shared};
        use std::rc::Rc;
        #[derive(serde::Serialize, serde::Deserialize)]
        struct State(
            #[serde(with = "crate::fixed::flat")] Chunked<NodeId>,
            #[serde(with = "crate::fixed::shared::opt")] Option<Rc<String>>,
            #[serde(with = "crate::fixed::shared::all")] Vec<Rc<Named>>,
        );
        #[derive(serde::Serialize, serde::Deserialize)]
        struct Named(#[serde(with = "crate::fixed::shared")] Rc<NodeId>, u8);
        let n = 3 * Chunked::<NodeId>::CHUNK;
        // The last vertex moves, alone, and one no state has a number for in the new numbering.
        let mut map: Vec<u32> = (0..n as u32 + 1).collect();
        map[n - 1] = n as u32;
        let (still, moving) = (Rc::new(NodeId(1)), Rc::new(NodeId(n as u32 - 1)));
        // The moved vertex is met again behind a second pointer: that one holds it too.
        let named = |v: &Rc<NodeId>, i| Rc::new(Named(v.clone(), i));
        let pairs = vec![named(&still, 0), named(&moving, 1), named(&moving, 2)];
        let state = State((0..n).map(NodeId::at).collect(), Some(Rc::new("text".into())), pairs);
        let back: State = renumbered(map, || shared::rewritten(&state)).flatten().expect("renumbered");
        assert!(back.0.iter().map(|v| v.0).eq((0..n as u32 - 1).chain([n as u32])));
        let same = |c: usize| back.0.shares_chunk(&state.0, c);
        assert_eq!([same(0), same(1), same(2)], [true, true, false]);
        assert!(Rc::ptr_eq(back.1.as_ref().expect("read"), state.1.as_ref().expect("wrote")));
        assert!(Rc::ptr_eq(&back.2[0], &state.2[0]) && Rc::ptr_eq(&back.2[0].0, &still));
        assert_eq!((back.2[1].0.0, back.2[2].0.0), (n as u32, n as u32));
        assert!(Rc::ptr_eq(&back.2[1].0, &back.2[2].0), "the copy shares what the state did");
        // A vertex the numbering lacks fails the whole.
        assert!(renumbered(vec![0], || shared::rewritten(&state)).is_none());
    }

    /// A text one pass extends by `piece/` (pgfkeys' path) is a prefix of the next. Joined with
    /// the whole shorter text as their start, the middle may be any text, so `#1/\relax` read on past
    /// `\relax` (missing-endcsname at pgfkeys.code.tex:214). Its last token belongs to the end.
    #[test]
    fn a_join_keeps_the_end_a_whole_text_shares() {
        use super::keep_ends;
        // `/a/` against `/a/b/`: prefix 3 (all of the shorter), suffix 1
        assert_eq!(keep_ends(3, 1, 3), (2, 1));
        // no common end: the start stays whole
        assert_eq!(keep_ends(3, 0, 3), (3, 0));
        // room for both: the end is capped by what the start leaves
        assert_eq!(keep_ends(2, 4, 5), (2, 3));
        assert_eq!(keep_ends(0, 2, 4), (0, 2));
        // an empty text keeps nothing
        assert_eq!(keep_ends(0, 0, 0), (0, 0));
    }

    /// A switch that is not set on some path stays perhaps undefined however the paths join: `\\ifdefined` sees both.
    #[test]
    fn a_join_of_switches_keeps_the_undefined_path() {
        use super::{Binding, SetLimits, join_slot};
        use crate::engine::builtins::{Cond, Primitive};
        use crate::engine::tex::Meaning;
        let switch = |c| Meaning::Primitive(Primitive::If(c));
        let set = |c| Some(Binding::builtin(switch(c)));
        let sets = SetLimits::default();
        let perhaps = join_slot(set(Cond::True), None, sets);
        for (a, b) in [(perhaps.clone(), set(Cond::False)), (set(Cond::False), perhaps.clone())] {
            let joined = join_slot(a, b, sets).expect("a binding");
            assert_eq!(joined.meaning, switch(Cond::Opaque));
            assert!(joined.may.is_some_and(|m| m.contains(&Meaning::Undefined)));
        }
        // The same switch or none on both sides: nothing is lost.
        let same = join_slot(perhaps.clone(), set(Cond::True), sets).expect("a binding");
        assert_eq!((same.meaning, same.may), perhaps.map(|b| (b.meaning, b.may)).expect("a binding"));
    }

    /// Comparing arms by class numbers forgets the same names and merges the same arms as
    /// comparing every binding pair, which was quadratic.
    #[test]
    fn arms_reduce_by_classes_as_by_bindings() {
        use super::{Binding, Corr, SetLimits, join, same_slot};
        use crate::engine::value::Value;
        let cell = |v: u64| {
            Some(Binding {
                value: Value::Int((v % 7) as i64),
                ..Binding::builtin(crate::engine::tex::Meaning::Unknown)
            })
        };
        let sets = SetLimits { arms: 6, ..SetLimits::default() };
        let mut reduced = 0;
        for seed in 0..40u64 {
            // Name n holds one of n + 1 values, so names differ in how many they hold.
            let (names, arms) = (2 + seed as usize % 6, 7 + seed as usize % 20);
            let mut x = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let mut next = || {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                x >> 33
            };
            let rows: Vec<Vec<Option<Binding>>> =
                (0..arms).map(|_| (0..names).map(|n| cell(next() % (n as u64 + 1))).collect()).collect();
            let mut got = Corr { syms: (0..names as u32).collect(), arms: rows.clone() };
            got.reduce(sets);
            // The reference: every binding pair compared, every round.
            let mut want = Corr { syms: (0..names as u32).collect(), arms: rows };
            while want.arms.len() > sets.arms && want.syms.len() > 2 {
                let distinct = |n: usize| {
                    let mut seen: Vec<&Option<Binding>> = Vec::new();
                    for row in &want.arms {
                        if !seen.iter().any(|x| same_slot(x, &row[n])) {
                            seen.push(&row[n]);
                        }
                    }
                    seen.len()
                };
                let drop = (0..want.syms.len()).max_by_key(|&n| distinct(n)).expect("names");
                want.syms.remove(drop);
                let mut merged: Vec<Vec<Option<Binding>>> = Vec::new();
                for mut row in std::mem::take(&mut want.arms) {
                    row.remove(drop);
                    match merged.iter_mut().find(|r| r.iter().zip(&row).all(|(x, y)| same_slot(x, y))) {
                        Some(r) => {
                            *r = std::mem::take(r).into_iter().zip(row).map(|(x, y)| join(x, y, sets, None)).collect()
                        }
                        None => merged.push(row),
                    }
                }
                want.arms = merged;
            }
            assert_eq!(got.syms, want.syms, "seed {seed}");
            reduced += usize::from(got.syms.len() < names);
            let same = |a: &[Option<Binding>], b: &[Option<Binding>]| a.iter().zip(b).all(|(x, y)| same_slot(x, y));
            assert!(
                got.arms.len() == want.arms.len() && got.arms.iter().zip(&want.arms).all(|(a, b)| same(a, b)),
                "seed {seed}"
            );
        }
        assert!(reduced > 20, "most tables forget names: {reduced}");
    }

    /// Forked paths take turns on one read log. A path set aside keeps its record's reads,
    /// and a cleared log tells an older mark "not known", never "read nothing".
    #[test]
    fn a_path_set_aside_keeps_its_part_of_the_read_log() {
        let mut env = Env::with_capacity(8);
        env.log_reads(true);
        let first = env.fork();
        let mark = env.read_mark();
        env.get(Sym(1));
        env.get(Sym(1));
        let aside = env.path(&first);
        env.rewind(&first);
        let other = env.read_mark();
        env.get(Sym(2));
        env.reads_since(other, true);
        env.log_reads(false);
        env.log_reads(true);
        env.resume(&first, aside.clone());
        env.get(Sym(3));
        let read = env.reads_since(mark, true).expect("the log is whole");
        assert!([1, 3].iter().all(|&s| read.contains(&Sym(s))), "{read:?}");
        env.unfork(first);
        env.log_reads(false);
        env.log_reads(true);
        assert_eq!(env.reads_since(mark, false), None, "that log is gone");
        assert_eq!(env.read_before(mark, 9, &[Sym(1)]), None, "that log is gone");
    }

    /// A folded read log tells outer records the same names and stamps as the unfolded one,
    /// and its bound counts reads, not entries.
    #[test]
    fn a_folded_read_log_tells_outer_records_the_same() {
        use super::{Env, ReadMark, Sym};
        let mark = |at: usize| ReadMark { log: 0, at };
        for seed in 0..30u64 {
            let mut x = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let mut next = |m: u64| {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (x >> 33) % m
            };
            let (env, plain) = (Env::default(), Env::default());
            let (outer, len) = (next(5) as usize, 10 + next(40) as usize);
            for _ in 0..len {
                let read = (next(6) as u32, next(9));
                env.read_log.borrow_mut().push(read);
                plain.read_log.borrow_mut().push(read);
            }
            env.counts.set((len as u64) << 32);
            let inner = outer + next((len - outer) as u64) as usize;
            assert_eq!(env.reads_since(mark(inner), true), plain.reads_since(mark(inner), false), "seed {seed}");
            assert_eq!(env.read_log_len(), len, "the bound counts reads: seed {seed}");
            let names: Vec<Sym> = (0..6).map(Sym).collect();
            assert_eq!(env.reads_since(mark(outer), false), plain.reads_since(mark(outer), false), "seed {seed}");
            for at in 0..10 {
                assert_eq!(
                    env.read_before(mark(outer), at, &names),
                    plain.read_before(mark(outer), at, &names),
                    "seed {seed} at {at}"
                );
            }
        }
    }

    /// Bug guard for the fast path: the same set as sorting everything.
    #[test]
    fn distinct_sorted_is_sort_and_dedup() {
        for len in [0usize, 5, 64, 65, 1000] {
            let names: Vec<u32> =
                (0..len as u32).map(|i| (i * 7919 + 13) % (len as u32 / 3 + 2)).chain([100_000]).collect();
            let mut want = names.clone();
            want.sort_unstable();
            want.dedup();
            assert_eq!(super::distinct_sorted(names), want);
        }
    }

    /// The write log is searched from its end (a mark is mostly recent):
    /// every split point of every length agrees with `partition_point`.
    #[test]
    fn partition_from_end_is_partition_point() {
        for len in 0..40usize {
            let list: Vec<usize> = (0..len).collect();
            for mark in 0..=len + 1 {
                let want = list.partition_point(|&x| x < mark);
                assert_eq!(super::partition_from_end(&list, |&x| x < mark), want, "len {len} mark {mark}");
            }
        }
    }

    use super::*;

    /// tex.web §§ 336, 494: skipped text and the `\outer` check read a name's kind only. A record that
    /// met a name there holds while the name stays a macro, so scratch macros in skipped branches keep their effects.
    #[test]
    fn a_skipped_name_is_read_for_its_kind_alone() {
        let mut env = Env::with_capacity(8);
        let mac = |text: char| {
            let t = Token::new(Tok::Chr(text, Catcode::Letter), Span::default());
            Binding::builtin(Meaning::Macro(Rc::new(crate::engine::tex::MacroDef {
                parameter_text: Default::default(),
                arg_spec: None,
                replacement_text: vec![t].into(),
                long: false,
                outer: false,
                protected: false,
            })))
        };
        env.set(Sym(1), mac('a'), false);
        env.set(Sym(2), mac('a'), false);
        let mark = env.memo_open();
        assert!(!env.is_outer(Sym(1)));
        assert!(env.skip_prim(Sym(1)).is_none());
        assert!(env.slot_kind(Sym(3)).is_none());
        env.skip_prim(Sym(2));
        env.kept(Sym(2));
        let (reads, kinds, ..) = env.memo_since(mark).expect("not full");
        assert_eq!(reads, [(2, false)]);
        assert_eq!(kinds, [1, 3]);
        let was = env.kind(1);
        env.set(Sym(1), mac('b'), false);
        assert_eq!(env.kind(1), was, "another macro is the same kind");
        env.set(Sym(1), Binding::builtin(Meaning::Primitive(crate::engine::builtins::Primitive::Relax)), false);
        assert_ne!(env.kind(1), was, "a primitive is not");
        assert_ne!(env.kind(3), env.kind(2), "undefined is not a macro's kind");
    }

    /// A scan reads a name's kind twice. The log takes it once, but a record opened between the two
    /// sights still gets it, and the bound counts both.
    #[test]
    fn a_name_read_twice_in_a_row_is_logged_once_for_every_record() {
        let mut env = Env::with_capacity(8);
        let outer = env.memo_open();
        env.is_outer(Sym(1));
        env.skip_prim(Sym(1));
        assert_eq!(env.memo.borrow().reads.len(), 1, "the second sight folds");
        assert_eq!(env.counted(MEMO), 2, "the bound counts both");
        let inner = env.memo_open();
        env.skip_prim(Sym(1));
        assert_eq!(env.memo_since(inner).expect("not full").1, [1], "the inner record met it");
        assert_eq!(env.memo_since(outer).expect("not full").1, [1]);
    }

    /// In `A B A` the second `A` is folded only where every open record already holds it. A fold by
    /// name alone lost the reads of a record begun after the first sight.
    #[test]
    fn a_name_read_again_later_is_folded_only_where_every_open_record_has_it() {
        let mut env = Env::with_capacity(8);
        let outer = env.memo_open();
        env.skip_prim(Sym(1));
        env.skip_prim(Sym(2));
        env.skip_prim(Sym(1));
        let (len, count) = (env.memo.borrow().reads.len(), env.counted(MEMO));
        assert_eq!((len, count), (2, 3), "the second sight of 1 folds, the bound counts all three");
        let inner = env.memo_open();
        env.skip_prim(Sym(1));
        assert_eq!(env.memo.borrow().reads.len(), 3, "a record begun after the first sight logs its own");
        assert_eq!(env.memo_since(inner).expect("not full").1, [1]);
        let other = 4095;
        env.memo_floor(Some(outer));
        env.skip_prim(Sym(1));
        env.skip_prim(Sym(other));
        env.skip_prim(Sym(1));
        let kinds = env.memo_since(outer).expect("not full").1;
        assert!(kinds.contains(&1) && kinds.contains(&other), "{kinds:?}");
    }

    /// A read before and after the run's own write are two reads: the second sees the write, which guards
    /// nothing. The fold compares the whole read, its mark too.
    #[test]
    fn a_name_read_after_the_runs_own_write_is_a_read_of_its_own() {
        let mut env = Env::with_capacity(8);
        let mark = env.memo_open();
        env.get(Sym(4));
        let before = env.memo.borrow().reads.len();
        env.set(Sym(4), Binding::builtin(Meaning::Undefined), false);
        env.get(Sym(4));
        assert_eq!(env.memo.borrow().reads.len(), before + 1);
        let reads = env.memo_since(mark).expect("not full").0;
        assert_eq!(reads, [(4, true)], "the first read stands, once");
    }

    /// A write hides a read only from records begun before it. Cleared logs need no sweep over the rows.
    #[test]
    fn a_write_of_an_ended_record_hides_no_later_read() {
        let mut env = Env::with_capacity(8);
        let write = |env: &mut Env| env.set(Sym(4), Binding::builtin(Meaning::Undefined), false);
        env.memo_open();
        write(&mut env);
        env.memo_floor(None);
        let next = env.memo_open();
        env.memo_read(4, true);
        assert_eq!(env.memo_since(next).expect("log").0, [(4, true)]);
        write(&mut env);
        env.memo_read(4, true);
        let (reads, _, _, pre, _) = env.memo_since(next).expect("log");
        assert_eq!((reads.len(), pre.len()), (1, 1), "what it met, and that it held something before the write");
        env.memo_floor(None);
        let last = env.memo_open();
        write(&mut env);
        env.memo_read(4, true);
        assert_eq!(env.memo_since(last).expect("log").0, [], "its own write hides the read");
    }

    /// An entry is noted when its number is past the table, and the table grows to it: a use
    /// of entry 1000 is found by [`LastUse::since`] and the entries between are never used.
    #[test]
    fn a_use_past_the_table_grows_it() {
        let last = LastUse::default();
        last.track(Vec::new(), 0, 0);
        last.tick(10);
        last.note(3);
        last.tick(20);
        last.note(1000);
        last.note(3);
        let times = last.times();
        assert_eq!((times.len(), times[3], times[1000], times[4]), (1001, 20, 20, 0));
        assert_eq!(last.since(1), [(3, 20), (1000, 20)]);
    }

    /// A record's reads are each name once, a whole-value read winning over a meaning read, whether its
    /// own or an ended inner record's.
    #[test]
    fn a_record_reads_each_name_once_with_inner_parts_merged() {
        let mut env = Env::with_capacity(8);
        let outer = env.memo_open();
        env.get(Sym(5));
        env.kept(Sym(3));
        let inner = env.memo_open();
        env.kept(Sym(3));
        env.get(Sym(2));
        env.kept(Sym(7));
        env.kept(Sym(2));
        let reads = |r: Option<(Vec<(u32, bool)>, _, _, _, _)>| r.expect("not full").0;
        assert_eq!(reads(env.memo_since(inner)), [(2, true), (3, false), (7, false)]);
        env.memo_floor(Some(outer));
        env.kept(Sym(2));
        env.get(Sym(3));
        env.kept(Sym(1));
        assert_eq!(reads(env.memo_since(outer)), [(1, false), (2, true), (3, true), (5, true), (7, false)]);
    }

    /// A family's shape keeps the ends its texts share: l3fp's constants all end in `;`, so a widened fp
    /// keeps the delimiters its parsers read. Without them a `;` scan ran to the end of the file.
    #[test]
    fn the_ends_a_family_shares_stay_around_typed_text() {
        let mut interner = Interner::default();
        for pad in ["x0", "x1", "x2"] {
            interner.intern(pad);
        }
        let cs = |n: &str, i: &mut Interner| Token::new(Tok::Cs(i.intern(n)), Span::default());
        let (fp, chk, exact) =
            (cs("s__fp", &mut interner), cs("__fp_chk:w", &mut interner), cs("s__fp_exact", &mut interner));
        let syms: Vec<Sym> = (0..TYPED_NAMES as u32).map(|i| Sym(1000 + i)).collect();
        let minted = Default::default();
        let typed =
            Typed { interner: &interner, syms: &syms, digits: Sym(1), more: Sym(2), minted: &minted, serial: (0, 0) };
        let chr = |c, cat| Token::new(Tok::Chr(c, cat), Span::default());
        let other = |c| chr(c, Catcode::Other);
        let zero = [fp, chk, other('0'), other('0'), exact, other(';')];
        let one =
            [fp, chk, other('1'), other('0'), chr('{', Catcode::Begin), other('1'), chr('}', Catcode::End), other(';')];
        let shape = ends_hull(&[&zero, &one], &typed).expect("a shape");
        assert_eq!(shape.len(), 4, "{shape:?}");
        assert_eq!((shape[0], shape[1], shape[3]), (fp, chk, other(';')));
        let middle = shape[2];
        assert!(middle.cs().is_some() && !zero.contains(&middle) && !one.contains(&middle), "the middle is typed text");
        assert!(ends_hull(&[&zero], &typed).is_none(), "one text tells no shape");
        assert!(ends_hull(&[&zero, &[other('x')]], &typed).is_none(), "no common end");
    }

    /// Macros alike but for `\long` join to that text, nothing in between.
    #[test]
    fn hull_of_empty_texts_is_empty() {
        let interner = Interner::default();
        let syms: Vec<Sym> = (0..TYPED_NAMES as u32).map(|i| Sym(1000 + i)).collect();
        let minted = Default::default();
        let typed =
            Typed { interner: &interner, syms: &syms, digits: Sym(1), more: Sym(2), minted: &minted, serial: (0, 0) };
        let def = |long| {
            Meaning::Macro(Rc::new(crate::engine::tex::MacroDef {
                parameter_text: Default::default(),
                arg_spec: None,
                replacement_text: vec![Token::new(Tok::Cs(Sym(7)), Span::default())].into(),
                long,
                outer: false,
                protected: false,
            }))
        };
        // Texts alike but for `\long`: the middle between them is empty.
        let Some(Meaning::Macro(d)) = typed_join(&[def(false), def(true)], &typed, false) else { panic!("a macro") };
        assert_eq!(d.replacement_text.iter().map(|t| t.tok).collect::<Vec<_>>(), [Tok::Cs(Sym(7))]);
    }

    /// A widened macro of digits stays a parameterless macro of unknown
    /// digits: its class survives, `\ifx` still sees a macro.
    #[test]
    fn widened_macro_keeps_its_text_class() {
        let interner = Interner::default();
        // The table as the machine builds it: 256 one-of names, the rest
        // serials, and the names typed with a length bound.
        let syms: Vec<Sym> = (0..TYPED_NAMES as u32).map(|i| Sym(1000 + i)).collect();
        let minted = Default::default();
        let typed =
            Typed { interner: &interner, syms: &syms, digits: Sym(1), more: Sym(2), minted: &minted, serial: (0, 0) };
        let digit = |c| Token::new(Tok::Chr(c, crate::engine::tex::Catcode::Other), Span::default());
        let def = crate::engine::tex::MacroDef {
            parameter_text: Default::default(),
            arg_spec: None,
            replacement_text: vec![digit('1'), digit('2')].into(),
            long: false,
            outer: false,
            protected: false,
        };
        let b = widened(Binding::builtin(Meaning::Macro(std::rc::Rc::new(def))), &typed, SetLimits::default());
        let Meaning::Macro(d) = &b.meaning else { panic!("not a macro: {:?}", b.meaning) };
        // Two digits widen to digits of that length.
        let two = syms[bounded_index(TextClass::DIGIT, true, 2, 0).expect("bounded")];
        assert_eq!(d.replacement_text.iter().map(|t| t.tok).collect::<Vec<_>>(), vec![Tok::Cs(two)]);
        assert!(!b.certain);
    }

    /// A loop head that defined a name on one pass only: `undefined` joins its meaning, and the widening
    /// keeps the text (here code with `+40`), so the parser still runs it.
    #[test]
    fn maybe_undefined_at_a_head_keeps_its_text() {
        let interner = Interner::default();
        let syms: Vec<Sym> = (0..TYPED_NAMES as u32).map(|i| Sym(1000 + i)).collect();
        let minted = Default::default();
        let typed =
            Typed { interner: &interner, syms: &syms, digits: Sym(1), more: Sym(2), minted: &minted, serial: (0, 0) };
        let other = |c| Token::new(Tok::Chr(c, Catcode::Other), Span::default());
        let text = vec![Token::new(Tok::Cs(Sym(7)), Span::default()), other('+'), other('4'), other('0')];
        let def = Meaning::Macro(Rc::new(crate::engine::tex::MacroDef {
            parameter_text: Default::default(),
            arg_spec: None,
            replacement_text: text.into(),
            long: false,
            outer: false,
            protected: false,
        }));
        let old = Binding::builtin(def.clone());
        let new = Binding { may: Some(vec![def.clone(), Meaning::Undefined].into()), ..Binding::builtin(def.clone()) };
        for reach in [Reach::Joined, Reach::Havoc] {
            let b = widen_slot(&Some(old.clone()), Some(new.clone()), SetLimits::default(), &typed, reach)
                .expect("a binding");
            let may = b.may.as_deref().expect("still maybe undefined");
            assert!(may.contains(&Meaning::Undefined) && may.contains(&def), "{reach:?}: {may:?}");
        }
    }

    /// A summary widens a pointer to one known name (a font's, as microtype's `\MT@font`) or a token for
    /// one of such names. It stays one of them, never "these names, any number", which `\string` could only print as
    /// unknown text.
    #[test]
    fn widened_pointer_stays_one_name() {
        let mut interner = Interner::default();
        let (a, b) = (interner.intern("fontA"), interner.intern("fontB"));
        // A token for one of the two names, as `\csname` makes from an unknown family.
        use crate::analysis::machine::{UNKNOWN_NAME, UNKNOWN_NAME_GAP as GAP, explore::ONE_OF};
        let either = interner.intern(&format!("{UNKNOWN_NAME}{ONE_OF}[1, 2]{CLASS_MARK}x+{GAP}fontA{GAP}fontB"));
        let syms: Vec<Sym> = (0..TYPED_NAMES as u32).map(|i| Sym(1000 + i)).collect();
        let minted = Default::default();
        let typed =
            Typed { interner: &interner, syms: &syms, digits: Sym(1), more: Sym(2), minted: &minted, serial: (0, 0) };
        let def = |s: Sym| {
            Meaning::Macro(Rc::new(crate::engine::tex::MacroDef {
                parameter_text: Default::default(),
                arg_spec: None,
                replacement_text: vec![Token::new(Tok::Cs(s), Span::default())].into(),
                long: false,
                outer: false,
                protected: false,
            }))
        };
        let one = widened(Binding::builtin(def(a)), &typed, SetLimits::default());
        assert_eq!((one.meaning, one.may), (def(a), None));
        let mut both = Binding::builtin(Meaning::Unknown);
        both.may = Some(vec![def(a), def(b), def(a)].into());
        let both = widened(both, &typed, SetLimits::default());
        assert_eq!(both.may.as_deref(), Some(&[def(a), def(b)][..]));
        // The one-of token stays as it is: one of its names on each path.
        let mut mixed = Binding::builtin(Meaning::Unknown);
        mixed.may = Some(vec![def(a), def(either)].into());
        let mixed = widened(mixed, &typed, SetLimits::default());
        assert_eq!(mixed.may.as_deref(), Some(&[def(a), def(either)][..]));
    }

    /// [`one_names`] takes only pointers: parameterless macros of one kind whose text is one plain name,
    /// with "undefined" kept in a set within `meanings`. Others, such as a body or another prefix (`\long`), widen by
    /// the hull.
    #[test]
    fn one_names_takes_only_pointers_of_one_kind() {
        let mut interner = Interner::default();
        let names: Vec<Sym> = (0..4).map(|i| interner.intern(&format!("font{i}"))).collect();
        let marker = interner.intern("\u{1}x");
        let syms: Vec<Sym> = (0..TYPED_NAMES as u32).map(|i| Sym(1000 + i)).collect();
        let minted = Default::default();
        let typed =
            Typed { interner: &interner, syms: &syms, digits: Sym(1), more: Sym(2), minted: &minted, serial: (0, 0) };
        let text = |toks: &[Sym], long: bool| {
            let replacement_text: Rc<[Token]> = toks.iter().map(|s| Token::new(Tok::Cs(*s), Span::default())).collect();
            Meaning::Macro(Rc::new(crate::engine::tex::MacroDef {
                parameter_text: Default::default(),
                arg_spec: None,
                replacement_text: replacement_text.into(),
                long,
                outer: false,
                protected: false,
            }))
        };
        let set = |members: Vec<Meaning>| {
            let mut b = Binding::builtin(Meaning::Unknown);
            b.may = Some(members.into());
            b
        };
        let one = |n: Sym| text(&[n], false);
        let kept = one_names(&set(vec![one(names[0]), one(names[1]), one(names[0])]), &typed, 8).expect("a pointer");
        assert_eq!(kept.1.as_deref(), Some(&[one(names[0]), one(names[1])][..]), "each name once");
        let with_undefined = set(vec![one(names[0]), Meaning::Undefined]);
        let kept = one_names(&with_undefined, &typed, 8).expect("a pointer");
        assert_eq!(kept.1.as_deref(), Some(&[one(names[0]), Meaning::Undefined][..]));
        assert!(
            one_names(&set(vec![one(names[0]), one(names[1]), one(names[2])]), &typed, 2).is_none(),
            "past the bound"
        );
        assert!(one_names(&set(vec![one(names[0]), text(&[names[1]], true)]), &typed, 8).is_none(), "another prefix");
        assert!(
            one_names(&set(vec![one(names[0]), text(&[names[1], names[2]], false)]), &typed, 8).is_none(),
            "two tokens"
        );
        assert!(one_names(&set(vec![one(names[0]), one(marker)]), &typed, 8).is_none(), "a marker is no name");
        assert!(one_names(&set(vec![one(names[0]), Meaning::Unknown]), &typed, 8).is_none(), "an unknown meaning");
        let undefined = one_names(&set(vec![Meaning::Undefined]), &typed, 8);
        assert_eq!(undefined, Some((Meaning::Undefined, None)), "undefined alone stays undefined");
    }

    /// Numbers joined at a loop head keep the operator between them, and
    /// the run structure comes before [`numbers`]: `12+1` and `345+1`
    /// widen to a printed integer, `+`, the `1` both hold. A summary
    /// ([`Reach::Havoc`]) keeps no structure: one token.
    #[test]
    fn widened_sum_keeps_its_operator() {
        let interner = Interner::default();
        let syms: Vec<Sym> = (0..TYPED_NAMES as u32).map(|i| Sym(1000 + i)).collect();
        let minted = Default::default();
        let typed =
            Typed { interner: &interner, syms: &syms, digits: Sym(1), more: Sym(2), minted: &minted, serial: (0, 0) };
        let def = |s: &str| {
            Meaning::Macro(Rc::new(crate::engine::tex::MacroDef {
                parameter_text: Default::default(),
                arg_spec: None,
                replacement_text: s.chars().map(|c| Token::new(Tok::Chr(c, Catcode::Other), Span::default())).collect(),
                long: false,
                outer: false,
                protected: false,
            }))
        };
        let mut b = Binding::builtin(Meaning::Unknown);
        b.may = Some(vec![def("12+1"), def("345+1")].into());
        // A summary's widening may be any text of the kind: one token.
        let Meaning::Macro(d) = &widened(b, &typed, SetLimits::default()).meaning else { panic!("not a macro") };
        assert_eq!(d.replacement_text.len(), 1);
        let plus = Tok::Chr('+', Catcode::Other);
        let lead = syms[lead_index(true, 3).expect("lead")];
        let widen = |a: &str, b: &str, reach| {
            let (old, new) = (Binding::builtin(def(a)), Binding::builtin(def(b)));
            let b = widen_slot(&Some(old), Some(new), SetLimits::default(), &typed, reach).expect("a binding");
            let members = b.may.as_deref().unwrap_or(std::slice::from_ref(&b.meaning)).to_vec();
            let text = |m: &Meaning| match m {
                Meaning::Macro(d) => d.replacement_text.iter().map(|t| t.tok).collect::<Vec<_>>(),
                m => panic!("not a macro: {m:?}"),
            };
            members.iter().map(text).collect::<Vec<_>>()
        };
        assert_eq!(widen("12+1", "345+1", Reach::Joined), [vec![Tok::Cs(lead), plus, Tok::Chr('1', Catcode::Other)]]);
        assert_eq!(widen("12+1", "345+1", Reach::Havoc).iter().map(Vec::len).collect::<Vec<_>>(), [1]);
        // Other shapes (more texts than the head had, or a growing set) are one token too.
        for reach in [Reach::Joined, Reach::Havoc] {
            assert_eq!(widen("12+1", "345-1", reach).iter().map(Vec::len).collect::<Vec<_>>(), [1]);
        }
    }

    /// Slices that spell all of a number read back as it, whatever the
    /// cut: a known length, an open one, the whole as one slice. Others
    /// stay as they are, and every input ends (an open length is 0).
    #[test]
    fn slices_spelling_a_whole_number_are_that_number() {
        use crate::engine::scan::{OPEN, TYPED_DIGITS};
        let mut interner = Interner::default();
        let w = interner.intern(&format!("{TYPED_DIGITS}0..214#7"));
        let v = interner.intern(&format!("{TYPED_DIGITS}0..99#8"));
        let mut cut = |n: Sym, k: u32, i: u32, j: u32| {
            let whole = interner.name(n).strip_prefix(TYPED_DIGITS).unwrap_or_default().to_string();
            Token::new(Tok::Cs(interner.intern(&format!("{TYPED_DIGITS}0..9@{k}:{i}:{j}:{whole}"))), Span::default())
        };
        let (o, plus) = (OPEN, Token::new(Tok::Chr('+', Catcode::Other), Span::default()));
        let [a, b, c, d, e, f, g, h] = [
            cut(w, 3, 0, 1),
            cut(w, 3, 1, 3),
            cut(w, o, 0, 1),
            cut(w, o, 1, o),
            cut(w, o, 0, o),
            cut(v, 2, 0, 1),
            cut(w, 3, 2, 3),
            cut(w, 3, 1, 2),
        ];
        let whole = |s: Sym| Token::new(Tok::Cs(s), Span::default());
        let cases: [(Vec<Token>, Vec<Token>); 8] = [
            (vec![a, b], vec![whole(w)]),
            (vec![c, d], vec![whole(w)]),
            (vec![e], vec![whole(w)]),
            (vec![e, e], vec![whole(w), whole(w)]),
            (vec![c, d, plus, a, h, g], vec![whole(w), plus, whole(w)]),
            (vec![a], vec![a]),
            (vec![a, f], vec![a, f]),
            (vec![b, a, g], vec![b, a, g]),
        ];
        for (text, want) in cases {
            let toks = |t: &[Token]| t.iter().map(|t| t.tok).collect::<Vec<_>>();
            assert_eq!(toks(&unslice(&text, &interner)), toks(&want), "{:?}", toks(&text));
        }
    }

    /// Printed decimals and an operator, joined at a loop head, over signs, widths and decimals: each
    /// pair's hull holds both, keeps `.` and `+1`, and holds no leading zero or lone `-` (no octal or missing-number
    /// path).
    #[test]
    fn printed_numbers_hull_to_printed_numbers() {
        let interner = Interner::default();
        let syms: Vec<Sym> = (0..TYPED_NAMES as u32).map(|i| Sym(1000 + i)).collect();
        let minted = Default::default();
        let typed =
            Typed { interner: &interner, syms: &syms, digits: Sym(1), more: Sym(2), minted: &minted, serial: (0, 0) };
        let mut lang: std::collections::HashMap<Sym, String> =
            std::collections::HashMap::from([(Sym(1), "[0-9]+".into()), (Sym(2), "[0-9]*".into())]);
        for len in 1..=MAX_LEN {
            for one in [false, true] {
                let int = format!("(0|[1-9][0-9]{{0,{}}})", len - 1);
                lang.insert(syms[lead_index(one, len).expect("lead")], if one { int } else { format!("{int}?") });
                let i = bounded_index(TextClass::DIGIT, one, len, 0).expect("bounded");
                lang.insert(syms[i], format!("[0-9]{{{},{len}}}", u32::from(one)));
            }
        }
        let pattern = |text: &[Token]| {
            let mut p = String::from("^");
            for (i, t) in text.iter().enumerate() {
                match t.tok {
                    // A sign or first digit: the digits after it say which.
                    Tok::Chr(crate::engine::tex::UNKNOWN_CHAR, _) => p.push_str("-?"),
                    Tok::Chr(c, _) => p.push_str(&regex::escape(&c.to_string())),
                    Tok::Cs(s)
                        if i > 0 && text[i - 1].tok == Tok::Chr(crate::engine::tex::UNKNOWN_CHAR, Catcode::Other) =>
                    {
                        p.push_str(lang[&s].trim_end_matches('?'))
                    }
                    Tok::Cs(s) => p.push_str(&lang[&s]),
                    Tok::Param(_) => panic!("no parameter in a hull"),
                }
            }
            regex::Regex::new(&(p + "$")).expect("pattern")
        };
        let chars =
            |s: &str| s.chars().map(|c| Token::new(Tok::Chr(c, Catcode::Other), Span::default())).collect::<Vec<_>>();
        let mut members = Vec::new();
        for sign in ["", "-"] {
            for int in ["0", "7", "42", "305", "16383"] {
                for dec in ["0", "5", "25", "125"] {
                    members.push(format!("{sign}{int}.{dec}+1"));
                }
            }
        }
        for a in &members {
            for b in &members {
                let (x, y) = (chars(a), chars(b));
                let hull = text_hull(&[&x, &y], &typed, Reach::Joined);
                let p = pattern(&hull);
                assert!(p.is_match(a) && p.is_match(b), "{a} | {b}: {p}");
                assert!(
                    hull.ends_with(&chars("+1")[..]) && hull.iter().any(|t| t.tok == Tok::Chr('.', Catcode::Other))
                );
                for bad in ["08.5+1", "-.5+1", "-08.0+1", ".5+1"] {
                    assert!(!p.is_match(bad), "{a} | {b}: {p} holds {bad}");
                }
                // Only a negative member brings the sign, then for both.
                let (neg, int) =
                    (a.starts_with('-') || b.starts_with('-'), |s: &str| s.split('.').next().map(str::to_owned));
                let other = |s: &str| s.strip_prefix('-').map_or_else(|| format!("-{s}"), str::to_owned);
                assert_eq!(p.is_match(&other(b)), neg && int(a) != int(b), "{a} | {b}: {p}");
            }
        }
        // The mutant without printed integers: digits of any spelling, so
        // the octal `08` path this hull rules out.
        let (x, y) = (chars("7"), chars("42"));
        assert!(pattern(&run_hull(&[&x, &y], &typed, false)).is_match("08"));
        assert!(!pattern(&run_hull(&[&x, &y], &typed, true)).is_match("08"));
        // A summary's write is any text of its kind: no structure kept,
        // for every pair (the hull still holds both).
        for a in &members {
            for b in members.iter().step_by(7) {
                let hull = text_hull(&[&chars(a), &chars(b)], &typed, Reach::Havoc);
                assert_eq!(hull.len(), 1, "{a} | {b}");
            }
        }
    }

    /// Widening `12+1` and `345+1`: a loop head's join keeps the `+1`, while a summary keeps no structure,
    /// since a pass not run may write another shape. A summary treated as a join would keep `+`.
    #[test]
    fn a_summary_keeps_no_operator_a_head_join_does() {
        let interner = Interner::default();
        let syms: Vec<Sym> = (0..TYPED_NAMES as u32).map(|i| Sym(1000 + i)).collect();
        let minted = Default::default();
        let typed =
            Typed { interner: &interner, syms: &syms, digits: Sym(1), more: Sym(2), minted: &minted, serial: (0, 0) };
        let mac = |s: &str| {
            Binding::builtin(Meaning::Macro(Rc::new(crate::engine::tex::MacroDef {
                parameter_text: Default::default(),
                arg_spec: None,
                replacement_text: s.chars().map(|c| Token::new(Tok::Chr(c, Catcode::Other), Span::default())).collect(),
                long: false,
                outer: false,
                protected: false,
            })))
        };
        let toks = |b: &Binding| match &b.meaning {
            Meaning::Macro(d) => d.replacement_text.iter().map(|t| t.tok).collect::<Vec<_>>(),
            m => panic!("not a macro: {m:?}"),
        };
        let (x, plus) = (Sym(3), Tok::Chr('+', Catcode::Other));
        let mut env = Env::with_capacity(8);
        env.set(x, mac("12+1"), true);
        let fork = env.fork();
        let began = env.path(&fork);
        env.set(x, mac("345+1"), true);
        let pass = env.path(&fork);
        for (reach, kept) in [(Reach::Joined, true), (Reach::Havoc, false)] {
            let (joined, _, _) = env.join_paths(&fork, &began, &pass, &typed, (Some(reach), false), &[]);
            let b = joined.slots.get(&x.0).and_then(|(b, _)| b.clone()).expect("joined");
            assert_eq!(toks(&b).contains(&plus), kept, "{reach:?}: {:?}", toks(&b));
        }
        env.resume(&fork, pass.clone());
        env.widen(&[x], Some((&began, &fork)), u64::MAX, &typed);
        let b = env.slot(x).expect("widened");
        assert_eq!(toks(b).len(), 1, "a summary keeps one token: {:?}", toks(b));
        env.unfork(fork);
    }

    fn int(n: i64) -> Binding {
        let mut b = Binding::builtin(Meaning::Unknown);
        b.value = Value::Int(n);
        b
    }

    fn value(env: &Env, sym: u32) -> Option<i64> {
        env.slot(Sym(sym)).and_then(|b| b.value.as_int())
    }

    /// A path holds exactly the slots changed since its fork, as they
    /// stand; a rewind puts every slot back, with nested forks too.
    #[test]
    fn paths_hold_what_changed_since_their_fork() {
        let mut env = Env::with_capacity(8);
        env.set(Sym(1), int(1), true);
        let outer = env.fork();
        env.set(Sym(1), int(10), true);
        env.set(Sym(2), int(20), true);
        env.set(Sym(2), int(21), true);
        let inner = env.fork();
        env.set(Sym(2), int(22), true);
        env.set(Sym(3), int(30), true);
        assert_eq!(env.trail.len(), 4, "one entry per slot and fork");
        let deep = env.path(&inner);
        assert_eq!(deep.slots.size(), 2);
        assert_eq!(deep.slots.get(&2).and_then(|(b, _)| b.as_ref()?.value.as_int()), Some(22));
        let wide = env.path(&outer);
        assert_eq!(wide.slots.size(), 3);
        assert_eq!(wide.slots.get(&1).and_then(|(b, _)| b.as_ref()?.value.as_int()), Some(10));
        env.rewind(&inner);
        assert_eq!((value(&env, 2), value(&env, 3)), (Some(21), None));
        let wide = env.path(&outer);
        assert_eq!(wide.slots.size(), 2, "the inner change is gone from the outer path");
        assert_eq!(wide.slots.get(&2).and_then(|(b, _)| b.as_ref()?.value.as_int()), Some(21));
        env.resume(&inner, deep.clone());
        assert_eq!((value(&env, 2), value(&env, 3)), (Some(22), Some(30)));
        env.unfork(inner);
        env.rewind(&outer);
        assert_eq!((value(&env, 1), value(&env, 2), value(&env, 3)), (Some(1), None, None));
        assert!(env.path(&outer).slots.is_empty());
        env.unfork(outer);
        assert!(env.trail.is_empty() && env.changed.is_empty());
    }

    /// A loop under an open fork keeps one trail entry per slot, not one per round. Saved bindings of every
    /// round held each body the loop built (13 GB on a tikz picture). Rewinding still restores what the fork saw.
    #[test]
    fn ended_inner_forks_leave_one_entry_per_slot() {
        let rounds = 100;
        let mut env = Env::with_capacity(8);
        env.set(Sym(1), int(1), true);
        let outer = env.fork();
        for n in 0..rounds {
            let inner = env.fork();
            env.set(Sym(1), int(n), true);
            env.set(Sym(2 + (n % 2) as u32), int(n), true);
            env.unfork(inner);
        }
        assert_eq!(env.trail.len(), 3, "one entry per slot the loop wrote");
        assert_eq!(env.path(&outer).slots.size(), 3);
        assert_eq!(value(&env, 1), Some(rounds - 1));
        env.rewind(&outer);
        assert_eq!((value(&env, 1), value(&env, 2), value(&env, 3)), (Some(1), None, None));
        env.unfork(outer);
        assert!(env.trail.is_empty());
    }

    /// An outer record merges an ended inner record's part of the log instead of sorting it again.
    /// The merge must equal a sort, and the inner record sees only its own reads.
    #[test]
    fn a_record_around_an_ended_one_reads_what_both_read() {
        let mut env = Env::with_capacity(8);
        let outer = env.memo_open();
        for _ in 0..1000 {
            env.memo_read(1, false);
            env.memo_read(2, true);
            env.memo_read(2, false);
        }
        let inner = env.memo_open();
        env.memo_read(1, true);
        env.memo_read(2, false);
        let reads = |m| env.memo_since(m).expect("log").0;
        assert_eq!(reads(inner), [(1, true), (2, false)], "the inner record logs its own reads");
        env.memo_read(3, false);
        assert_eq!(reads(outer), [(1, true), (2, true), (3, false)]);
    }

    /// A read after the record's own assignment guards nothing there, but a record begun after
    /// the assignment keeps it. A scratch macro redefined by a call must not part kept effects.
    #[test]
    fn a_read_of_an_own_assignment_guards_only_records_begun_after_it() {
        let mut env = Env::with_capacity(8);
        let outer = env.memo_open();
        env.memo_read(4, true);
        env.set(Sym(5), Binding::builtin(Meaning::Unknown), false);
        let inner = env.memo_open();
        env.memo_read(5, true);
        let reads = |m| env.memo_since(m).expect("log").0;
        assert_eq!(reads(inner), [(5, true)], "the inner record met the value");
        assert_eq!(reads(outer), [(4, true)], "the outer record made it");
    }

    /// The write log is bounded by names and group depths, not by writes, and folding it loses nothing a
    /// mark needs. Pins the abort of a `\foreach` that assigned for minutes (one entry per write: 2 GiB).
    #[test]
    fn a_folded_write_log_says_what_the_whole_one_says() {
        const NAMES: u32 = 6;
        const DEPTHS: u32 = 3;
        const WRITES: u64 = 1500;
        const CLEAR: u64 = 5;
        let mut cats = crate::engine::tex::CatcodeTable::default();
        let mut whole = Env::with_capacity(8);
        let mut folded = whole.clone();
        whole.sets.write_log = usize::MAX;
        folded.sets.write_log = 4;
        let (mut marks, mut forks, mut seed) = (vec![0u64], Vec::new(), 1u64);
        let (bound, mut grown, mut shallower) = (2 * (NAMES * (DEPTHS + 1)) as usize, 0, 0);
        for n in 0..WRITES {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let (pick, sym) = ((seed >> 33) % 16, Sym(1 + (seed >> 40) as u32 % NAMES));
            for (i, env) in [&mut whole, &mut folded].into_iter().enumerate() {
                match pick {
                    0 if (env.marks.len() as u32) < DEPTHS => env.push_group(GroupKind::Simple, Span::default()),
                    1 if !env.marks.is_empty() => _ = env.pop_group(&mut cats),
                    2 => forks.push(env.fork()),
                    3 => env.merge_recent(1, DEPTHS as usize),
                    // A token read from a file: the log starts over, inside groups too.
                    5 if n % CLEAR == 0 => env.clear_recent(),
                    // A rewind puts back what the fork saw, stamps too: a later write is undone.
                    4 if !forks.is_empty() => {
                        let fork = forks.remove(forks.len() + i - 2);
                        env.rewind(&fork);
                        env.unfork(fork);
                    }
                    _ => env.set(sym, int(n as i64), pick % 2 == 0),
                }
            }
            assert_eq!(whole.assignments, folded.assignments);
            marks.push(whole.assignments);
            assert_eq!(folded.recent_since(0), whole.recent_since(0), "after {n} steps");
            for &mark in marks.iter().rev().step_by(31) {
                let exact = folded.logged_since(mark);
                assert!(!exact || folded.written_since(mark) == whole.written_since(mark));
                for depth in 0..=DEPTHS {
                    let (f, w) = (folded.recent_within(mark, depth), whole.recent_within(mark, depth));
                    assert!(if exact { f == w } else { w.iter().all(|s| f.contains(s)) }, "mark {mark}, depth {depth}");
                }
            }
            assert!(folded.recent.len() <= bound, "{} entries", folded.recent.len());
            grown = grown.max(whole.recent.len());
            let first = |sym: u32| whole.recent.iter().find(|w| w.sym == sym).map_or(0, |w| w.depth);
            shallower += usize::from(whole.recent.last().is_some_and(|w| w.depth < first(w.sym)));
        }
        assert!(grown > 4 * bound, "the whole log grows with the writes: {grown}");
        assert!(shallower > 0, "the case a fold must keep: a name written again less deep than its first write");
    }

    /// Forks copy neither stack. While forks are open each change logs how to undo it, and a
    /// rewind replays the log backwards. A random walk over groups, writes, `\aftergroup`, widening and
    /// nested forks checks that each rewind gives back exactly what its fork saw, and that a join reads the
    /// fork's stacks.
    #[test]
    fn a_rewind_puts_back_the_stacks_its_fork_saw() {
        const STEPS: u64 = 20_000;
        let mut cats = CatcodeTable::default();
        let mut env = Env::with_capacity(8);
        let state = |env: &Env| (env.saves(0), (1..6).map(|s| value(env, s)).collect::<Vec<_>>());
        let (mut forks, mut seed, mut rewinds, mut saved) = (Vec::<(Fork, _)>::new(), 7u64, 0, 0);
        for n in 0..STEPS {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let (pick, sym) = ((seed >> 33) % 16, Sym(1 + (seed >> 40) as u32 % 5));
            match pick {
                0 | 1 if env.marks.len() < 6 => env.push_group(GroupKind::Simple, Span::default()),
                2 if !env.marks.is_empty() => _ = env.pop_group(&mut cats),
                3 => env.save_after(Token::new(Tok::Chr('x', Catcode::Letter), Span::default())),
                4 if env.marks.len() > 2 => _ = env.many_since(env.marks.len() - 2),
                5 if forks.len() < 4 => forks.push((env.fork(), state(&env))),
                6 | 7 if !forks.is_empty() => {
                    let (fork, seen) = forks.last().expect("checked");
                    env.rewind(fork);
                    assert_eq!(&state(&env), seen, "rewind after {n} steps");
                    rewinds += 1;
                    if pick == 7 {
                        env.unfork(forks.pop().expect("checked").0);
                    }
                }
                8 if !forks.is_empty() => env.unfork(forks.pop().expect("checked").0),
                9 => env.save_catcode('x', &mut cats, None),
                // a write that may reach any of the names, and one that may be global: both change what groups saved
                12 => {
                    let before = env.saves(0);
                    env.weaken_each((1..6).map(Sym), &int(n as i64).value, Value::Int(0), seed & 1 == 0);
                    saved += usize::from(!forks.is_empty() && env.saves(0) != before);
                }
                13 => env.set_value_in_place(sym, int(n as i64).value),
                14 => {
                    let mark = env.assignments;
                    env.set(sym, int(n as i64), false);
                    env.maybe_global(mark);
                }
                _ => env.set(sym, int(n as i64), pick % 2 == 0),
            }
            assert!(!forks.is_empty() || env.undo.marks.is_empty() && env.undo.journal.is_empty());
        }
        assert!(rewinds > STEPS / 20, "{rewinds} rewinds");
        assert!(saved > STEPS as usize / 100, "{saved} changes of saved entries under a fork");
    }

    /// A write through an unknown number may reach every register the groups saved. The undo log keeps
    /// each entry it changed once, a name saved in two groups in both. Bug pinned: it kept the whole save stack per
    /// register, 12 GB for one `\toks` in an undecided sort.
    #[test]
    fn a_write_to_many_saved_names_logs_each_entry_once() {
        const NAMES: u32 = 1600;
        let mut env = Env::with_capacity(NAMES as usize);
        for group in 0..2 {
            env.push_group(GroupKind::Simple, Span::default());
            (0..NAMES).for_each(|sym| env.set(Sym(sym), int(group), false));
        }
        let (fork, before) = (env.fork(), env.saves(0));
        env.walked.take();
        for round in 0..3 {
            env.weaken_each((0..NAMES).map(Sym), &int(7 + round).value, Value::Int(0), true);
        }
        assert!(env.undo.journal.iter().all(|op| matches!(op, JournalUndo::Set(..))));
        assert!(env.undo.journal.len() <= 3 * env.journal.len(), "{}", env.undo.journal.len());
        assert_eq!(env.walked.take(), 3 * (2 * u64::from(NAMES) / COPIED_PER_WALK as u64), "one walk a round");
        assert_ne!(env.saves(0), before);
        env.rewind(&fork);
        assert_eq!(env.saves(0), before);
        env.unfork(fork);
    }

    /// A kept effect rechecks only names said to have changed. A slot changed in silence would
    /// replay a stale effect. A random walk over every way a slot changes checks that a name said unchanged holds what
    /// it held, and that a copy takes no time of its original's as its own.
    #[test]
    fn a_name_said_unchanged_holds_what_it_held() {
        const STEPS: u64 = 20_000;
        const NAMES: u32 = 6;
        let mut cats = CatcodeTable::default();
        let mut env = Env::with_capacity(8);
        let state = |env: &Env| (0..NAMES).map(|s| env.peek(s).cloned()).collect::<Vec<_>>();
        let (mut forks, mut paths) = (Vec::<(Fork, usize)>::new(), Vec::<PathEnv>::new());
        let (mut seen, mut seed, mut kept) = (Vec::<(Moment, Vec<Option<Binding>>)>::new(), 11u64, 0);
        for n in 0..STEPS {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let (pick, sym) = ((seed >> 33) % 16, Sym((seed >> 40) as u32 % NAMES));
            let value = |n: u64| int((n % 3) as i64).value;
            match pick {
                0 | 1 if env.marks.len() < 6 => env.push_group(GroupKind::Simple, Span::default()),
                2 | 3 if !env.marks.is_empty() => _ = env.pop_group(&mut cats),
                4 if forks.len() < 3 => forks.push((env.fork(), paths.len())),
                5 | 6 if !forks.is_empty() => {
                    let fork = &forks.last().expect("checked").0;
                    paths.push(env.path(fork));
                    env.rewind(fork);
                }
                7 | 8 if forks.last().is_some_and(|f| f.1 < paths.len()) => {
                    env.resume(&forks.last().expect("checked").0, paths.last().expect("checked").clone());
                }
                9 if !forks.is_empty() => {
                    let (fork, from) = forks.pop().expect("checked");
                    paths.truncate(from);
                    env.unfork(fork);
                }
                10 => env.refine_value(sym, value(n), &[]),
                11 => env.set_value_in_place(sym, value(n)),
                12 if forks.is_empty() => env.constant(sym, int(n as i64 % 3)),
                13 => env.assume(sym.0, Some(int(n as i64 % 3))),
                _ => env.set(sym, int(n as i64 % 3), pick % 2 == 0),
            }
            for (then, held) in &seen {
                let (changed, now) = (env.changed_since(*then), state(&env));
                for s in (0..NAMES).filter(|&s| !changed(s)) {
                    assert!(same_slot(&now[s as usize], &held[s as usize]), "name {s} after {n} steps, pick {pick}");
                    kept += 1;
                }
            }
            if n % 7 == 0 {
                seen.insert(0, (env.moment(), state(&env)));
                seen.truncate(4);
            }
        }
        assert!(kept > STEPS, "{kept} names said unchanged");
        let copy = env.clone();
        assert!((0..NAMES).all(|s| copy.changed_since(env.moment())(s)), "the copy has its own history");
    }

    /// A saved nest is shared by copies of the group stack and only ever replaced whole, so no
    /// copy sees another's. Rewinding to a fork restores the old nest, and a clone keeps its own.
    #[test]
    fn a_saved_nest_is_the_fork_s_after_the_path_set_another() {
        use crate::engine::mode::Nest;
        let mut env = Env::default();
        let mut cats = CatcodeTable::default();
        let nest = |part: u8| Nest {
            mode: Default::default(),
            list: Default::default(),
            code: None,
            level: false,
            part,
            target: None,
            shift: Default::default(),
            to: crate::engine::mode::Packing::Natural,
            material: 0,
            natural: None,
            placed: false,
            from: 0,
            carried: 0,
            literals: 0,
            writes: 0,
            align: None,
            conds: 0,
            graf: None,
            looks: Default::default(),
            direction: Some(0),
            spaces: None,
        };
        let (before, after) = (nest(1), nest(2));
        env.push_group(GroupKind::Simple, Span::default());
        env.set_nest(before);
        let (fork, copy) = (env.fork(), env.clone());
        env.set_nest(after);
        env.push_group(GroupKind::Simple, Span::default());
        assert_eq!(env.nests().collect::<Vec<_>>(), [Some(&after), None]);
        env.pop_group(&mut cats);
        assert_eq!(env.nest(), Some(after));
        env.rewind(&fork);
        assert_eq!(env.nest(), Some(before));
        env.unfork(fork);
        assert_eq!(copy.nest(), Some(before));
    }

    /// Saving a path copies the save stack, which grows by an entry per name a group assigns. The line pays
    /// for the copy. Bug pinned: it was free, so a loop over new names took minutes in steps that counted seconds.
    #[test]
    fn saving_a_path_is_paid_by_the_save_stack_it_copies() {
        let mut env = Env::with_capacity(64);
        let fork = env.fork();
        env.push_group(GroupKind::Simple, Span::default());
        let paid = |env: &mut Env| {
            env.path(&fork);
            env.walked.take();
            env.path(&fork);
            env.walked.take()
        };
        let few = paid(&mut env);
        (0..1600).for_each(|sym| env.set(Sym(sym), int(1), false));
        assert_eq!(paid(&mut env) - few, 1600 / COPIED_PER_WALK as u64);
    }

    /// Paths taking turns differ in a few names, so a resume moves only those. It must leave
    /// bindings and maps as the plain way does (rewind, then the whole path), and tell no write as older than
    /// it was: a memo or a loop's write set asks the stamps. The join's rewind made each switch pay for all writes.
    #[test]
    fn a_resume_moves_what_differs_and_ends_as_the_plain_one() {
        let mut seed = 11u64;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        let syms = 40u32;
        let mut fast = Env::with_capacity(64);
        for sym in 0..syms / 2 {
            fast.set(Sym(sym), int(i64::from(sym)), true);
        }
        let outer = fast.fork();
        fast.set(Sym(1), int(-1), true);
        fast.path(&outer);
        let fork = fast.fork();
        let mut plain = fast.clone();
        let mut parked: Vec<(PathEnv, PathEnv, std::collections::HashMap<Sym, u64>)> = Vec::new();
        let mut wrote = std::collections::HashMap::new();
        let entries = |env: &mut Env, fork: &Fork| -> Vec<(u32, Option<i64>, u32)> {
            let mut all: Vec<_> = (env.path(fork).slots.iter(&Walked::default()))
                .map(|(k, (b, level))| (*k, b.as_ref().and_then(|b| b.value.as_int()), *level))
                .collect();
            all.sort_unstable();
            all
        };
        for step in 0..4000 {
            for env in [&mut fast, &mut plain] {
                env.assignments += 1;
            }
            let (sym, to) = (Sym(next(u64::from(syms)) as u32), next(3) as i64);
            match next(10) {
                0 => parked.push((fast.path(&fork), plain.path(&fork), wrote.clone())),
                1 | 2 if !parked.is_empty() => {
                    let (a, b, theirs) = parked.swap_remove(next(parked.len() as u64) as usize);
                    parked.push((fast.path(&fork), plain.path(&fork), std::mem::replace(&mut wrote, theirs)));
                    fast.resume(&fork, a.clone());
                    plain.resume_rewound(&fork, b.clone());
                    for sym in 0..syms {
                        assert_eq!(value(&fast, sym), value(&plain, sym), "step {step}, name {sym}");
                        assert_eq!(fast.level[sym as usize], plain.level[sym as usize]);
                        let forks = same_slot(&fast.slots[sym as usize], &fast.at_fork(&fork, sym));
                        let at = wrote.get(&Sym(sym)).copied().unwrap_or(0);
                        assert!(forks || fast.stamp_of(Sym(sym)) >= at, "step {step}, name {sym}");
                    }
                    assert_eq!(entries(&mut fast, &fork), entries(&mut plain, &fork), "step {step}");
                    // The outer map may keep a name written back to what that fork saw.
                    let moved = |env: &mut Env| -> Vec<(u32, Option<i64>, u32)> {
                        let kept = entries(env, &outer);
                        let seen = |sym: u32| env.at_fork(&outer, sym).and_then(|b| b.value.as_int());
                        kept.into_iter().filter(|(sym, now, _)| seen(*sym) != *now).collect()
                    };
                    assert_eq!(moved(&mut fast), moved(&mut plain), "step {step}");
                }
                _ => {
                    fast.set(sym, int(to), true);
                    plain.set(sym, int(to), true);
                    wrote.insert(sym, fast.stamp_of(sym));
                }
            }
        }
        for env in [&mut fast, &mut plain] {
            env.rewind(&fork);
        }
        for sym in 0..syms {
            assert_eq!(value(&fast, sym), value(&plain, sym));
            assert_eq!(fast.stamp_of(Sym(sym)), plain.stamp_of(Sym(sym)));
        }
    }

    /// A path rebased onto the running path resumes from a fresh fork as it stood: a slot only the running
    /// path changed goes back to what the old fork saw.
    #[test]
    fn a_rebased_path_resumes_as_it_was() {
        let mut env = Env::with_capacity(8);
        env.set(Sym(1), int(1), true);
        env.set(Sym(2), int(2), true);
        let old = env.fork();
        env.set(Sym(1), int(10), true);
        let mut shelved = env.path(&old);
        env.rewind(&old);
        env.set(Sym(2), int(20), true);
        env.set(Sym(3), int(30), true);
        assert!(env.rebase(&old, &mut [&mut shelved]));
        assert_eq!((value(&env, 1), value(&env, 2), value(&env, 3)), (Some(1), Some(20), Some(30)));
        env.unfork(old);
        let fresh = env.fork();
        env.set(Sym(4), int(40), true);
        env.resume(&fresh, shelved.clone());
        let state = (value(&env, 1), value(&env, 2), value(&env, 3), value(&env, 4));
        assert_eq!(state, (Some(10), Some(2), None, None));
        env.rewind(&fresh);
        assert_eq!((value(&env, 1), value(&env, 2), value(&env, 3)), (Some(1), Some(20), Some(30)));
        env.unfork(fresh);
    }
}
