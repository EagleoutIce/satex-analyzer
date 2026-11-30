//! TeX's modes (tex.web §§ 211-213): what `\ifvmode`, `\ifhmode`, `\ifmmode`
//! and `\ifinner` ask. The run keeps the set of modes it may be in; paths
//! that disagree join to their union, and a test decides only when every
//! mode in the set answers alike. The nest lives in the save stack: a group
//! that begins its own list (a box, math, an insertion) saves the modes
//! around it (tex.web § 216 `push_nest`) and restores them at `pop_nest`.

use std::rc::Rc;

use crate::analysis::facts::{Overfull, Severity, Wide};
use crate::analysis::machine::{Machine, Step};
use crate::engine::builtins::{BoxCmd, Cond, Material, ModeCmd, Primitive};
use crate::engine::env::GroupKind;
use crate::engine::tex::{Catcode, Meaning, Span, Sym, Tok, Token};
use crate::engine::value::{GlueHull, Scaled, Value};

/// A set of TeX's six modes (tex.web § 211).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash, serde::Serialize, serde::Deserialize)]
pub struct Modes(u8);

impl Modes {
    pub const NONE: Modes = Modes(0);
    /// `vmode`: the main vertical list.
    pub const VERTICAL: Modes = Modes(1);
    /// `-vmode`: internal vertical, in a `\vbox`.
    pub const INTERNAL_VERTICAL: Modes = Modes(2);
    /// `hmode`: a paragraph.
    pub const HORIZONTAL: Modes = Modes(4);
    /// `-hmode`: restricted horizontal, in an `\hbox`.
    pub const RESTRICTED_HORIZONTAL: Modes = Modes(8);
    /// `mmode`: display math.
    pub const DISPLAY_MATH: Modes = Modes(16);
    /// `-mmode`: non-display math.
    pub const MATH: Modes = Modes(32);
    pub const ANY_VERTICAL: Modes = Modes(1 | 2);
    pub const ANY_HORIZONTAL: Modes = Modes(4 | 8);
    pub const ANY_MATH: Modes = Modes(16 | 32);
    /// tex.web § 211: the negative modes are the inner ones.
    pub const INNER: Modes = Modes(2 | 8 | 32);

    pub fn union(self, other: Modes) -> Modes {
        Modes(self.0 | other.0)
    }

    pub fn and(self, other: Modes) -> Modes {
        Modes(self.0 & other.0)
    }

    pub fn without(self, other: Modes) -> Modes {
        Modes(self.0 & !other.0)
    }

    /// At most one mode: the run knows which it is in.
    pub fn is_known(self) -> bool {
        self.0.count_ones() <= 1
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn meets(self, other: Modes) -> bool {
        self.0 & other.0 != 0
    }

    pub fn within(self, other: Modes) -> bool {
        self.0 & !other.0 == 0
    }

    /// Whether the run is in one of `class`: `None` when some of the modes
    /// it may be in are and some are not.
    pub fn test(self, class: Modes) -> Option<bool> {
        if self.within(class) && !self.is_empty() {
            Some(true)
        } else if !self.meets(class) {
            Some(false)
        } else {
            None
        }
    }

    /// Each mode of the set taken through `f`.
    pub fn map(self, f: impl Fn(Modes) -> Modes) -> Modes {
        (0..6).map(|bit| Modes(1 << bit)).filter(|m| self.meets(*m)).fold(Modes::NONE, |acc, m| acc.union(f(m)))
    }

    /// The names of the set's modes, as `\showlists` prints them (tex.web § 211).
    pub fn names(self) -> Vec<&'static str> {
        const NAMES: [&str; 6] =
            ["vertical", "internal vertical", "horizontal", "restricted horizontal", "display math", "math"];
        (0..6).filter(|bit| self.0 & (1 << bit) != 0).map(|bit| NAMES[bit]).collect()
    }
}

/// tex.web § 269: the group codes `\currentgrouptype` reports.
pub mod group {
    pub const SIMPLE: u8 = 1;
    pub const HBOX: u8 = 2;
    pub const ADJUSTED_HBOX: u8 = 3;
    pub const VBOX: u8 = 4;
    pub const VTOP: u8 = 5;
    pub const ALIGN: u8 = 6;
    pub const NO_ALIGN: u8 = 7;
    pub const MATH: u8 = 9;
    pub const DISC: u8 = 10;
    pub const INSERT: u8 = 11;
    pub const VCENTER: u8 = 12;
    pub const MATH_CHOICE: u8 = 13;
    pub const SEMI_SIMPLE: u8 = 14;
    pub const MATH_SHIFT: u8 = 15;
    pub const MATH_LEFT: u8 = 16;
    /// tex.web § 269 `output_group`.
    pub const OUTPUT: u8 = 8;
}

/// A `\setbox` target: register, global, and its pending dimensions.
type BoxTarget = (Option<i64>, bool, Option<[(i64, i64); 2]>);
/// Width, height and depth `\unskip`/`\unkern` restore.
type Undo = (Dim, Dim, Option<Dim>);

/// What a group saved of the semantic nest.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Nest {
    /// The modes, and the modes of the enclosing list, before the group.
    pub mode: Modes,
    pub list: Modes,
    /// tex.web § 269; `None` where paths disagree.
    pub code: Option<u8>,
    /// Whether the group holds a list of its own, whose end restores every
    /// mode. A math group `{…}` gives back only math.
    pub level: bool,
    /// Which part of a `\discretionary` or `\mathchoice`, or `EQNO`.
    pub part: u8,
    /// The box register a `\setbox` fills when the box ends, and whether
    /// globally (tex.web § 1077 `box_end`).
    pub target: Option<BoxTarget>,
    /// What `\raise` and relatives shift the box by (tex.web § 1073).
    pub shift: Dim,
    /// How the box is packed (tex.web § 644).
    pub to: Packing,
    /// What may have been put on the enclosing list ([`MATERIAL`], [`BOXED`]).
    pub material: u8,
    /// The enclosing list's natural size, and whether the box goes onto
    /// that list when it ends (tex.web § 1076 `box_end`).
    pub natural: Option<Natural>,
    pub placed: bool,
    /// How many characters the document had set when the group opened.
    pub from: u32,
    /// How many ranges boxes used before carried when it opened: the rest are its own.
    pub carried: u32,
    /// How many literals the run had written when it opened: the rest are in it.
    pub literals: u32,
    /// An `\halign`'s rows, or a `\noalign` in one.
    pub align: Option<Align>,
    /// How many conditionals were open when the group opened.
    pub conds: u32,
    /// The enclosing vertical list's `\prevgraf`, which a vertical list of
    /// its own gives back at its end (tex.web §§ 216, 1244: the nest's).
    #[serde(default)]
    pub graf: Option<crate::engine::value::Num>,
}

/// What an `\halign` keeps while its rows go onto the enclosing list
/// (tex.web §§ 770, 799).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Align {
    /// The `\tabskip` glue before the first column and after the last (§ 778).
    pub tabskip: Dim,
    /// The widest cell, once a row ended (§ 801).
    pub widest: Option<Dim>,
    /// A row has more than one column, whose widths are not followed.
    pub columns: bool,
    /// The alignment's width where every cell was set with its template
    /// (tex.web §§ 789-791) and is followed: its columns' widths and the
    /// `\tabskip` glue between them, summed (§ 801).
    pub exact: Option<Dim>,
}

impl Align {
    fn join(self, other: Align) -> Align {
        let pair = |a: Option<Dim>, b: Option<Dim>| match (a, b) {
            (Some(a), Some(b)) => Some(a.join(b)),
            (None, None) => None,
            _ => Some(Dim::ANY),
        };
        let exact = self.exact.zip(other.exact).map(|(a, b)| a.join(b));
        Align {
            tabskip: self.tabskip.join(other.tabskip),
            widest: pair(self.widest, other.widest),
            columns: self.columns || other.columns,
            exact,
        }
    }
}

/// The modes of an alignment's list: rows and cells.
const ALIGN_MODES: Modes = Modes(Modes::INTERNAL_VERTICAL.0 | Modes::RESTRICTED_HORIZONTAL.0);

impl Nest {
    pub fn join(self, other: Nest) -> Nest {
        Nest {
            mode: self.mode.union(other.mode),
            list: self.list.union(other.list),
            code: if self.code == other.code { self.code } else { None },
            level: self.level || other.level,
            part: self.part.max(other.part),
            target: if self.target == other.target { self.target } else { None },
            shift: if self.shift == other.shift { self.shift } else { Dim::ANY },
            to: if self.to == other.to { self.to } else { Packing::To(Dim::ANY) },
            material: self.material | other.material,
            natural: join_natural(self.natural, other.natural),
            placed: self.placed && other.placed,
            from: self.from.min(other.from),
            carried: self.carried.min(other.carried),
            literals: self.literals.min(other.literals),
            conds: self.conds.min(other.conds),
            graf: self.graf.zip(other.graf).map(|(a, b)| a.join(&b)),
            align: match (self.align, other.align) {
                (Some(a), Some(b)) => Some(a.join(b)),
                _ => None,
            },
        }
    }
}

/// A length satex knows only within an interval. `hpack` (tex.web § 649) and
/// `vpack` (§ 668) add the list's items up. An item satex cannot follow
/// widens the interval rather than being left out, to avoid under-approximating.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, serde::Serialize, serde::Deserialize)]
pub struct Dim {
    pub lo: Scaled,
    pub hi: Scaled,
}

impl Default for Dim {
    fn default() -> Dim {
        Dim::exact(0)
    }
}

impl Dim {
    /// Every length TeX holds, the 32-bit word: the top of the lattice.
    /// Lists add up and `\advance` adds past `\maxdimen` unchecked
    /// (tex.web §§ 656, 668, 1238); only a scan checks it (§ 461).
    pub const ANY: Dim = Dim { lo: crate::engine::value::WORD_MIN, hi: crate::engine::value::WORD_MAX };

    pub const fn exact(v: Scaled) -> Dim {
        Dim::bounded(v, v)
    }

    /// A length whose sum left the word wraps, which is not modeled: any
    /// length then.
    const fn bounded(lo: Scaled, hi: Scaled) -> Dim {
        if lo < Dim::ANY.lo || hi > Dim::ANY.hi || lo > hi { Dim::ANY } else { Dim { lo, hi } }
    }

    pub fn range(lo: Scaled, hi: Scaled) -> Dim {
        Dim::bounded(lo, hi)
    }

    /// The length itself, when the interval holds only one.
    pub fn known(self) -> Option<Scaled> {
        (self.lo == self.hi).then_some(self.lo)
    }

    pub fn is_any(self) -> bool {
        self == Dim::ANY
    }

    pub fn extended_by(self, other: Dim) -> Dim {
        Dim::bounded(self.lo.saturating_add(other.lo), self.hi.saturating_add(other.hi))
    }

    pub fn reduced_by(self, other: Dim) -> Dim {
        Dim::bounded(self.lo.saturating_sub(other.hi), self.hi.saturating_sub(other.lo))
    }

    /// tex.web § 649: the largest height on the list.
    pub fn max(self, other: Dim) -> Dim {
        Dim::bounded(self.lo.max(other.lo), self.hi.max(other.hi))
    }

    pub fn join(self, other: Dim) -> Dim {
        Dim::bounded(self.lo.min(other.lo), self.hi.max(other.hi))
    }

    /// The length taken between `lo` and `hi` times.
    fn times(self, lo: u32, hi: u32) -> Dim {
        let (lo, hi) = (i128::from(lo), i128::from(hi));
        let ends =
            [i128::from(self.lo) * lo, i128::from(self.lo) * hi, i128::from(self.hi) * lo, i128::from(self.hi) * hi];
        let (a, b) = (ends.iter().min().copied().unwrap_or(0), ends.iter().max().copied().unwrap_or(0));
        match (Scaled::try_from(a), Scaled::try_from(b)) {
            (Ok(a), Ok(b)) => Dim::bounded(a, b),
            _ => Dim::ANY,
        }
    }

    /// tex.web § 649: `hpack` starts height and depth at zero.
    pub(crate) fn at_least_zero(self) -> Dim {
        self.max(Dim::exact(0))
    }
}

/// The interline glue parameters (tex.web § 679).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
struct Interline {
    baseline: Dim,
    line: Dim,
    limit: Dim,
}

impl Interline {
    /// tex.web § 679: from one baseline to the next, past a depth `d` and a
    /// height `h`: `\baselineskip`, or `d+\lineskip+h` where the glue
    /// left would be below `\lineskiplimit`.
    fn distance(self, d: Dim, h: Dim) -> Dim {
        let s = d.extended_by(h);
        let t = self.baseline.reduced_by(self.limit);
        let skip = (s.lo <= t.hi).then_some(self.baseline);
        let line = (s.hi > t.lo).then(|| Dim::bounded(s.lo.max(t.lo + 1), s.hi).extended_by(self.line));
        match (skip, line) {
            (Some(a), Some(b)) => a.join(b),
            (a, b) => a.or(b).unwrap_or(Dim::ANY),
        }
    }
}

/// The lines a paragraph made at its forced breaks so far (tex.web
/// §§ 813-890), as the vertical list `post_line_break` builds of them, and
/// the line being set since.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Para {
    /// How many lines, at least and at most.
    pub(crate) lines: (u32, u32),
    /// The vertical list the lines go onto, as `vpack` sums it (tex.web
    /// § 668): the length down to its last box's baseline, and that box's
    /// depth. Its first height and `\prevdepth` are the paragraph's
    /// `first` and `prev_depth`.
    pub(crate) along: Dim,
    depth: Dim,
    /// The line parameters the lines were set with: `line_break` reads them
    /// at `\par`, so they must not have changed by then.
    shape: u64,
    /// The lines are not followed.
    pub(crate) lost: bool,
    /// A line before may not be `decent_fit` (tex.web § 817), so
    /// `\adjdemerits` may favour another break.
    pub(crate) rough: bool,
    /// Legal breakpoints (tex.web § 831) on the current line, or more.
    breakpoints: u32,
    /// The vertical list's tail before the lines: `\parskip`, or empty.
    below: Last,
    /// Glue came on the current line: the words after it may be hyphenated
    /// (tex.web § 866, § 894).
    glued: bool,
    /// The current line may hold a better break than none: a negative
    /// penalty, a negative or unknown infinite stretch (tex.web § 859).
    awkward: bool,
    /// After a forced break: the glue, kerns and penalties that follow are
    /// discarded (tex.web § 879).
    fresh: bool,
    /// The current line's items, for the line breaker
    /// ([`crate::engine::linebreak`]); `None` where not followed.
    pub(crate) items: Option<u32>,
    /// The last line's fitness class (tex.web § 817).
    pub(crate) fit: u8,
    /// On an empty page: the `\topskip` its first box or line is topped up
    /// to (tex.web § 1001).
    top: Option<Dim>,
    /// The recorded vertical list the lines go onto, `\parskip` on it
    /// (tex.web § 1091); `None` where not followed.
    #[serde(default)]
    vlist: Option<u32>,
    /// A box or rule wider than the lines was set in it: that finding
    /// covers its overfull line.
    #[serde(default)]
    pub(crate) wide: bool,
    /// A mark, insertion or `\vadjust` may be in it: it would follow
    /// the last line (tex.web § 655), which then is not the list's tail.
    #[serde(default)]
    moved: bool,
}

impl Para {
    fn join(self, other: Para) -> Para {
        if self == other {
            return self;
        }
        Para {
            lines: (self.lines.0.min(other.lines.0), self.lines.1.max(other.lines.1)),
            along: self.along.join(other.along),
            depth: self.depth.join(other.depth),
            shape: self.shape,
            lost: self.lost || other.lost || (self.shape != other.shape && self.lines.1.min(other.lines.1) > 0),
            rough: self.rough || other.rough || self.lines != other.lines,
            breakpoints: self.breakpoints.max(other.breakpoints),
            glued: self.glued || other.glued,
            awkward: self.awkward || other.awkward || self.fresh != other.fresh,
            below: self.below.merge(other.below),
            fresh: self.fresh && other.fresh,
            items: if self.items == other.items { self.items } else { None },
            vlist: if self.vlist == other.vlist { self.vlist } else { None },
            wide: self.wide || other.wide,
            moved: self.moved || other.moved,
            fit: if self.fit == other.fit { self.fit } else { crate::engine::linebreak::UNFIT },
            // One side not topped: the first box's own height or more.
            top: match (self.top, other.top) {
                (None, None) => None,
                (a, b) => {
                    let none = Dim::exact(-crate::engine::value::MAX_DIMEN);
                    Some(a.unwrap_or(none).join(b.unwrap_or(none)))
                }
            },
        }
    }
}

impl Dim {
    /// The value a document reads back: a number only where there is one,
    /// and never zero for a length satex could not follow.
    pub fn value(self) -> Value {
        match self.known() {
            Some(v) => Value::Dimen(v),
            None if self.is_any() => Value::Unknown,
            None => Value::from_num(
                crate::engine::value::Quantity::Dimen,
                crate::engine::value::Num::range(self.lo, self.hi),
            ),
        }
    }
}

/// tex.web § 644: a box is packed to its list's natural size, `to` a
/// given size, or `spread` past the natural one.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Packing {
    Natural,
    To(Dim),
    Spread(Dim),
}

impl Packing {
    /// The size the box gets, from the list's natural size.
    fn size(self, natural: Dim) -> Dim {
        match self {
            Packing::Natural => natural,
            Packing::To(to) => to,
            Packing::Spread(by) => natural.extended_by(by),
        }
    }
}

/// Machine state whose every access counts a look: a run that ends at the
/// count it began with never read nor wrote the value, so what it did holds
/// whatever the value is. The count only grows: a copy carries it and
/// [`Looked::adopt`] puts a copy back above both. [`Looked::peek`] is for
/// snapshots that are compared with each other only: two of one run differ
/// only after a write, which counted.
#[derive(Clone, Default)]
pub struct Looked<T> {
    value: T,
    looks: std::cell::Cell<u64>,
    /// The value at a count of looks, behind one pointer ([`Looked::shared`]).
    shared: std::cell::RefCell<Option<(u64, std::rc::Rc<T>)>>,
}

impl<T> Looked<T> {
    pub fn new(value: T) -> Self {
        Self { value, looks: Default::default(), shared: Default::default() }
    }

    /// The value behind a pointer, without counting a look: the same pointer while
    /// nobody looks. What records where a call began holds a word, not the value,
    /// and two such records compare by the pointer.
    pub fn shared(&self) -> std::rc::Rc<T>
    where
        T: Clone,
    {
        let mut kept = self.shared.borrow_mut();
        match &*kept {
            Some((looks, value)) if *looks == self.looks() => value.clone(),
            _ => kept.insert((self.looks(), std::rc::Rc::new(self.value.clone()))).1.clone(),
        }
    }

    /// Whether `other` is the pointer [`Looked::shared`] gives now: then it holds the value.
    pub fn shares(&self, other: &std::rc::Rc<T>) -> bool {
        matches!(&*self.shared.borrow(), Some((looks, value)) if *looks == self.looks() && std::rc::Rc::ptr_eq(value, other))
    }

    /// The value without counting a look.
    pub fn peek(&self) -> &T {
        &self.value
    }

    pub fn looks(&self) -> u64 {
        self.looks.get()
    }

    /// Counts a look, as a replay of a run that looked does.
    pub fn touch(&self) {
        self.looks.set(self.looks.get() + 1);
    }

    /// Takes `other`'s value, keeping the larger count: it never goes back,
    /// so no run that began before misses a look.
    pub fn adopt(&mut self, other: &Self)
    where
        T: Clone,
    {
        self.value.clone_from(&other.value);
        self.looks.set(self.looks().max(other.looks()) + 1);
    }
}

/// The value alone: states are compared by what they print (`comparable_path`).
impl<T: std::fmt::Debug> std::fmt::Debug for Looked<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.value.fmt(f)
    }
}

impl<T> std::ops::Deref for Looked<T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.touch();
        &self.value
    }
}

impl<T> std::ops::DerefMut for Looked<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.touch();
        &mut self.value
    }
}

/// The natural size of the list being built, as `hpack` (tex.web § 649)
/// and `vpack` (§ 668) find it, and the tail `\lastskip` and `\unskip`
/// reach (§ 424, § 1105).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Natural {
    /// The sum along the list: the width of a horizontal list, the height
    /// of a vertical one (tex.web § 668 `x`).
    pub along: Dim,
    /// The largest height on a horizontal list (tex.web § 649 `h`).  Not
    /// used on a vertical one.
    pub height: Dim,
    /// The largest depth on a horizontal list, the depth the last box left
    /// on a vertical one (tex.web § 668 `d`).
    pub depth: Dim,
    /// A vertical list's width: the largest of its boxes' (tex.web § 668
    /// `w`).  Not used on a horizontal list.
    pub wide: Dim,
    /// The height of the first box or rule of a vertical list: `\vtop` takes
    /// it as its height (tex.web § 1087). Zero once anything else came
    /// first, `None` while the list is empty.
    pub first: Option<Dim>,
    /// Whether a vertical list already holds a box or rule, so that the
    /// next one takes interline glue (tex.web § 679 `prev_depth`).  On a
    /// paragraph: whether it may still hold nothing, so that `\par` may
    /// make no line (§ 1096).
    pub prior: bool,
    /// Whether `\boxmaxdepth` was set while this list was being built:
    /// `package` reads it before the group ends (tex.web § 1086), which is
    /// past where satex can still see it.
    pub capped: bool,
    /// The tail of the list, nearest first: what `\lastskip` and relatives
    /// read (tex.web § 424) and what `\unskip` and relatives uncover as
    /// they take items away (§ 1105).  `\sw@slant` in the LaTeX kernel
    /// reaches three deep.
    pub tail: [Last; TAIL],
    /// What lies under the tail window, where known: that many items of an
    /// alignment row (tex.web § 799), glue at even places from the list's
    /// start and cell boxes at odd ones, and nothing below them.
    pub below: Option<u16>,
    /// How many items the list holds at least: items leave only from its
    /// end (tex.web §§ 1080, 1105), so it is not empty while this is not
    /// zero. Followed on internal vertical lists.
    pub held: u8,
    /// The font and character of the word being set that ligatures and
    /// kerns with what comes next, not yet counted (tex.web § 1034 `cur_l`).
    pub pending: Option<(u32, u32)>,
    /// A native word's exact advances and kerns so far, in font units, and whether loose glyphs went onto `along` on their own: XeTeX rounds a word's
    /// width once, as it ends (`native_word_node`).
    #[serde(default)]
    pub word: (i64, bool),
    /// A horizontal list's space factor (tex.web § 212), where known.
    pub space_factor: Option<i64>,
    /// Whether the character node `tail[0]` is a ligature (tex.web § 143),
    /// where known: `\lastnodetype` tells the two apart. A ligature's
    /// letters, packed as [`crate::engine::linebreak::Kp::Box`]'s `lig`.
    pub ligature: Option<u32>,
    /// A `\noboundary` came: the word it ends, or the one it starts, meets
    /// no boundary character (tex.web §§ 1030, 1038).
    pub no_boundary: bool,
    /// For the items of `tail` on a vertical list: the item, and the height, depth and
    /// first height the list had before it (tex.web § 668 adds the depth before an item
    /// into the height), so that `\unskip`, `\unkern` or `\lastbox` taking it away
    /// restores them; with the three after it, which tell that nothing else changed them
    /// since. Glue and kerns appended here and the items of an `\unvbox`ed recorded list
    /// have them.
    pub undo: [Option<(Last, [Undo; 2])>; TAIL],
    /// How many boxes and rules came onto the list through
    /// [`State::append_item`]: with the tail, whether it holds nothing else.
    pub solid: u8,
    /// An internal vertical list whose tail is [`Last::Box`]: the one line
    /// it holds, its width, height and depth, and the left margin kern
    /// pdfTeX put at its start (`None`: not known).
    pub line: Option<Line>,
    /// The forced breaks (penalties of -10000 or less) its `\vadjust`
    /// material carries to the page, in order, each with whether a box
    /// or other node came before it there: they follow the paragraph's
    /// lines onto the main vertical list (tex.web § 889) and fire the
    /// output routine there (§ 1005). A LaTeX float brings two, a
    /// `\pagebreak` in the same line one more.
    pub forced: [Option<Forced>; FORCED],
    /// In inline math: the last math character (family, font, char), whose
    /// italic correction and kern wait for the next (tex.web §§ 752, 755).
    /// `Some(None)`: not known.
    pub math_prev: Option<Option<(i64, u32, u32)>>,
    /// In inline math: the class of the last atom, for the space before
    /// the next (tex.web § 764). `Some(-1)`: not known.
    pub math_class: Option<i8>,
    /// In inline math: the type `\mathord` … `\mathinner` gave the next
    /// atom (tex.web § 1156).
    pub math_pending: Option<u8>,
    /// In inline math: the last atom is a binary one, which turns ordinary
    /// before a relation, closing, punctuation or the end (tex.web § 729):
    /// what its spacing would then take back. `Some(i64::MIN)`: not known.
    pub math_bin: Option<Scaled>,
    /// In inline math: a `^` (`true`) or `_` came after that character,
    /// whose script is the next character (tex.web § 1176).
    pub script: Option<bool>,
    /// In inline math: the last atom is a box, the nucleus a script after it sits on (tex.web
    /// § 756).
    pub math_box: Option<Nucleus>,
    /// In math: the code of the `\mathaccent` whose nucleus comes next (tex.web § 1165);
    /// [`UNKNOWN_CODE`] where paths differ.
    #[serde(default)]
    pub accent: Option<u32>,
    /// In math: the `\left` delimiter of the list and the list's math size, which sizes both
    /// delimiters whatever styles the list sets (tex.web §§ 726, 762); [`UNKNOWN_CODE`] where
    /// paths differ.
    #[serde(default)]
    pub left: Option<(u32, u8)>,
    /// In inline math: the list may hold a fraction (tex.web § 1181
    /// `incompleat_noad`).
    pub fraction: bool,
    /// In inline math: the numerator of the fraction in a group, its size in its style, and
    /// whether a rule parts it (`\over`) or none (`\atop`) (tex.web §§ 743-748).
    pub numerator: Option<([Scaled; 3], bool, u8)>,
    /// In inline math: the characters the list holds since it began, replayed in another
    /// style for a fraction's parts.
    pub atoms: Atoms,
    /// In inline math: the style the list is set in, twice its size (0 text,
    /// 1 script, 2 scriptscript) plus one where cramped (tex.web § 688).
    pub style: u8,
    /// In math: the style is display style (tex.web § 688): the steps whose
    /// size differs from text style lose the size where they are not modelled.
    #[serde(default)]
    pub display: bool,
    /// In display math: the `\eqno` (`false`) or `\leqno` box's width, height and depth (tex.web
    /// § 1194).
    #[serde(default)]
    pub eqno: Option<(bool, [Dim; 3])>,
    /// In inline math: the script just set, which a script of the other
    /// kind after it joins (tex.web § 759).
    pub scripted: Option<Scripted>,
    /// In inline math: the formula is no rigid box to the line breaker if
    /// this is not zero. A binary or relation atom came, after which it may
    /// break (tex.web § 761), or glue that may stretch or shrink: how many
    /// of them at most, `u32::MAX` where that is not known.
    pub math_breaks: u32,
    /// A paragraph's lines so far (tex.web § 815).
    pub para: Para,
    /// A vertical list's `\prevdepth` (tex.web § 219), `None` at
    /// `ignore_depth`; on a paragraph, that of the list it goes onto.
    pub prev_depth: Option<Dim>,
}

/// The math codes of a list's characters, while it holds at most [`ATOMS`]; `len` past it: more
/// or not known.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Atoms {
    codes: [u16; ATOMS],
    len: u8,
}

/// Characters an [`Atoms`] keeps.
const ATOMS: usize = 8;

impl Atoms {
    fn push(&mut self, class: u8, fam: i64, ch: u32) {
        let i = usize::from(self.len);
        match (i < ATOMS, u16::try_from(ch)) {
            (true, Ok(ch)) if ch < 256 && (0..16).contains(&fam) && class < 8 => {
                self.codes[i] = u16::from(class) << 12 | (fam as u16) << 8 | ch;
                self.len += 1;
            }
            _ => self.len = u8::MAX,
        }
    }

    fn codes(&self) -> Option<&[u16]> {
        self.codes.get(..usize::from(self.len))
    }
}

/// A script placed after its nucleus: the script box, and the list as it
/// was before and after.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Scripted {
    sup: bool,
    size: [Scaled; 3],
    before: [Dim; 3],
    after: Dim,
    prev: Option<Option<(i64, u32, u32)>>,
    boxed: Option<Nucleus>,
}

/// A box nucleus (tex.web § 756): its height and depth in the list. An operator's (§ 749) also
/// keeps its italic correction, its width and the list's size before it, for limits (§ 750).
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Nucleus {
    height: Scaled,
    depth: Scaled,
    op: Option<Op>,
}

/// An operator nucleus ([`Nucleus`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Op {
    italic: Scaled,
    width: Scaled,
    limits: bool,
    before: [Dim; 3],
}

impl Nucleus {
    /// `make_scripts` hpacks the nucleus from zero (tex.web § 756).
    fn plain(height: Scaled, depth: Scaled) -> Nucleus {
        Nucleus { height: height.max(0), depth: depth.max(0), op: None }
    }
}

/// tex.web § 100 `half`.
fn half(x: Scaled) -> Scaled {
    if x % 2 != 0 { (x + 1).div_euclid(2) } else { x / 2 }
}

/// The family of an accented character ([`Natural::math_prev`]): no text with the next (§ 752).
const ACCENTED: i64 = -1;

/// A math code paths joined with different values: the construct waiting on it loses its size.
const UNKNOWN_CODE: u32 = u32::MAX;

impl Natural {
    /// A forced break `\vadjust` material carries ([`Natural::forced`]).
    /// Every one is kept: whether it finds the page empty (tex.web § 1000)
    /// is the page builder's to decide, after the routine the one before
    /// fired. Repeats share a slot ([`Forced`]). Past [`FORCED`] runs the
    /// last slot stands for the rest.
    fn force(&mut self, penalty: i32, after_box: bool) {
        let x = (penalty, after_box);
        let last = self.forced.iter().rposition(Option::is_some);
        if last.and_then(|i| self.forced[i].as_mut()).is_some_and(|f| f.take(x)) {
            return;
        }
        let i = last.map_or(0, |i| (i + 1).min(FORCED - 1));
        let boxed = i == FORCED - 1 && self.forced[i].is_some_and(|f| f.breaks().any(|b| b.1));
        self.forced[i] = Some(Forced::one((penalty, after_box || boxed)));
    }

    /// A list whose size satex lost but whose tail it still follows is not
    /// the same as one it never followed: every length widens.
    pub fn any() -> Natural {
        Natural {
            along: Dim::ANY,
            height: Dim::ANY,
            depth: Dim::ANY,
            wide: Dim::ANY,
            first: Some(Dim::ANY),
            prior: true,
            capped: true,
            tail: [Last::UNKNOWN; TAIL],
            para: Para { lost: true, ..Para::default() },
            prev_depth: Some(Dim::ANY),
            ..Natural::default()
        }
    }

    /// tex.web § 679 `append_to_vlist`: the interline glue above a box of
    /// height `h`, none after `ignore_depth` (`None`).
    fn interline_glue(&self, h: Dim, skips: Option<Interline>) -> Dim {
        match (self.prev_depth, skips) {
            (None, _) => Dim::exact(0),
            (Some(d), Some(skips)) => skips.distance(d, h).reduced_by(d).reduced_by(h),
            (Some(_), None) => Dim::ANY,
        }
    }

    /// `count` lines of height `h` and depth `d` go onto the vertical list
    /// a paragraph keeps in `para` (tex.web § 890).
    fn stack_lines(&mut self, (lo, hi): (u32, u32), h: Dim, d: Dim, skips: Interline) {
        let glue = self.interline_glue(h, Some(skips));
        let top = self.topped(h);
        let p = &mut self.para;
        p.along = p.along.extended_by(p.depth).extended_by(glue).extended_by(top);
        if hi > 1 {
            p.along = p.along.extended_by(skips.distance(d, h).times(lo - 1, hi - 1));
        }
        p.depth = d;
        p.lines = (p.lines.0.saturating_add(lo), p.lines.1.saturating_add(hi));
        self.first.get_or_insert(h);
        self.prev_depth = Some(d);
    }

    /// tex.web § 1001: the page's first box takes `\topskip` glue, which
    /// tops its height `h` up to the `\topskip` width.
    fn topped(&mut self, h: Dim) -> Dim {
        match self.para.top.take() {
            Some(top) if self.first.is_none() => h.max(top),
            _ => h,
        }
    }

    /// An item went onto the list.
    fn pushed(&mut self, item: Last) {
        self.undo.copy_within(..TAIL - 1, 1);
        self.undo[0] = None;
        self.below = match (self.tail[TAIL - 1], self.below) {
            (Last::Empty, below) => below,
            (out, Some(k)) if out.kind() == Some(k % 2 == 1) => Some(k.saturating_add(1)),
            _ => None,
        };
        for k in (1..TAIL).rev() {
            self.tail[k] = self.tail[k - 1];
        }
        // A lone box followed by an item is no longer the list's size (a
        // forced break starts a new line): taken away, it is some box.
        if self.tail[1] == Last::Box {
            self.tail[1] = Last::Other;
        }
        self.tail[0] = item;
        self.ligature = None;
        self.held = self.held.saturating_add(1);
    }

    /// An item came off the list. What it uncovers past the window comes
    /// from [`Natural::below`], else is not followed.
    fn popped(&mut self) {
        self.undo.copy_within(1.., 0);
        self.undo[TAIL - 1] = None;
        let next = match (self.tail[TAIL - 1], self.below) {
            (Last::Empty, _) => Last::Empty,
            (Last::Unknown(_), _) | (_, None) => Last::UNKNOWN,
            (_, Some(0)) => Last::Empty,
            (_, Some(k)) => Last::row_item(k - 1),
        };
        self.below = self.below.filter(|_| !matches!(next, Last::Unknown(_))).map(|k| k.saturating_sub(1));
        for k in 1..TAIL {
            self.tail[k - 1] = self.tail[k];
        }
        self.tail[TAIL - 1] = next;
        self.ligature = None;
        self.held = self.held.saturating_sub(1);
    }

    /// What the list was before its last item came, where that is followed.
    fn undone(&self) -> Option<Undo> {
        let (item, [before, after]) = self.undo[0]?;
        (item == self.tail[0] && !matches!(item, Last::Unknown(_)) && after == (self.along, self.depth, self.first))
            .then_some(before)
    }

    /// tex.web § 1110: the recorded list `items` came onto this vertical list, which was
    /// `base` before. Its last items are the tail, over the tail the list had; each has
    /// the list's size before and after it (§ 668) where they add up to the size now.
    fn unpacked(&mut self, base: &Natural, items: &[crate::engine::linebreak::Kp]) {
        use crate::engine::linebreak::Kp;
        let mut states = vec![(base.along, base.depth, base.first)];
        for k in items {
            let (along, depth, first) = states[states.len() - 1];
            let on = |size: Scaled| along.extended_by(depth).extended_by(Dim::exact(size));
            states.push(match *k {
                Kp::Box { h, d, .. } => (on(h), Dim::exact(d), first.or(self.first)),
                Kp::Glue { w, .. } | Kp::Kern { w, .. } => (on(w), Dim::exact(0), first),
                _ => (along, depth, first),
            });
        }
        let sums = states[items.len()] == (self.along, self.depth, self.first);
        let own = self.tail;
        for (k, &mine) in own.iter().enumerate() {
            // Past the list's first item: what was there before.
            let Some(at) = items.len().checked_sub(k + 1) else {
                self.tail[k..].copy_from_slice(&base.tail[..TAIL - k]);
                self.undo[k..].copy_from_slice(&base.undo[..TAIL - k]);
                break;
            };
            self.tail[k] = match items[at] {
                // The register's own record of the item stands.
                _ if !matches!(mine, Last::Unknown(_)) => mine,
                Kp::Glue { w, st, sto, sh, sho } => {
                    use crate::engine::value::{Glue, Stretch};
                    let (stretch, shrink) = (Stretch { amount: st, order: sto }, Stretch { amount: sh, order: sho });
                    Last::Glue(Dim::exact(w), Some(GlueHull::exact(&Glue { width: w, stretch, shrink })), false)
                }
                Kp::Kern { w, .. } => Last::Kern(w),
                Kp::Penalty(p) => Last::Penalty(p),
                _ => Last::Other,
            };
            self.undo[k] = sums.then_some((self.tail[k], [states[at], states[at + 1]]));
        }
    }

    /// The list is empty again.
    fn emptied(&mut self) {
        self.tail = [Last::Empty; TAIL];
        self.held = 0;
        self.below = None;
    }

    /// An alignment row of `cols` columns came onto the empty list: tabskip
    /// glue first and last, a cell box between each two (tex.web § 799).
    fn unpacked_row(&mut self, cols: u16) {
        self.emptied();
        self.below = Some(0);
        for k in 0..=2 * u32::from(cols) {
            self.pushed(Last::row_item(k as u16));
        }
        self.held = u8::try_from(2 * u32::from(cols) + 1).unwrap_or(u8::MAX);
    }

    /// The columns of the alignment row the list is, tabskip glue first
    /// and last (what is left of a row after `\unskip` and `\lastbox`,
    /// down to its first glue alone).
    fn row_cols(&self) -> Option<u16> {
        let shown = self.tail.iter().take_while(|l| **l != Last::Empty).count();
        let total = self.below?.checked_add(u16::try_from(shown).ok()?)?;
        let fits =
            self.tail[..shown].iter().enumerate().all(|(i, l)| l.kind() == Some((total - 1 - i as u16) % 2 == 1));
        (total % 2 == 1 && fits).then_some(total / 2)
    }

    /// An item that may or may not have been appended: the tail is the one
    /// or the other.
    fn perhaps(&mut self, item: Last) {
        if self.tail[TAIL - 1] != Last::Empty {
            self.below = None;
        }
        let mut next = self.tail;
        next[0] = item.merge(self.tail[0]);
        for ((i, prev), cur) in self.tail[0..TAIL - 1].iter().enumerate().zip(self.tail[1..].iter()) {
            next[i + 1] = prev.merge(*cur);
        }
        self.tail = next;
        self.ligature = None;
    }

    /// tex.web § 651, § 669: glue and kerns add their size along the list.
    /// A vertical list first settles the depth the last box left.
    fn advance(&mut self, horizontal: bool, by: Dim) {
        if horizontal {
            // tex.web § 879: discarded after a forced break.
            if !self.para.fresh {
                self.along = self.along.extended_by(by);
            }
        } else {
            self.along = self.along.extended_by(self.depth).extended_by(by);
            self.depth = Dim::exact(0);
            // tex.web § 1087: only a box or rule first gives `\vtop` its
            // height.
            self.first.get_or_insert(Dim::exact(0));
        }
    }

    /// tex.web § 651, § 668: a box or rule of the given size.  A `None`
    /// length is running (§ 463 `null_flag`), which no maximum takes.
    fn boxed(&mut self, horizontal: bool, [w, h, d]: [Option<Dim>; 3], skips: Option<Interline>) {
        if horizontal {
            self.along = self.along.extended_by(w.unwrap_or(Dim::ANY));
            if let Some(h) = h {
                self.height = self.height.max(h);
            }
            if let Some(d) = d {
                self.depth = self.depth.max(d);
            }
            // tex.web § 1056, § 1060: a box or rule sets the space factor.
            self.space_factor = Some(1000);
            // A paragraph holding a box, rule or character makes a line.
            self.prior = false;
            self.para.fresh = false;
        } else {
            let h = h.unwrap_or(Dim::ANY);
            let glue = self.interline_glue(h, skips);
            let top = self.topped(h);
            self.along = self.along.extended_by(self.depth).extended_by(glue).extended_by(top);
            self.depth = d.unwrap_or(Dim::ANY);
            if let Some(w) = w {
                self.wide = self.wide.max(w);
            }
            self.first.get_or_insert(h);
            self.prior = true;
            self.prev_depth = Some(d.unwrap_or(Dim::ANY));
        }
    }

    /// A character, box or rule whose size satex does not know: every
    /// length it could have added widens, so the size is never
    /// under-approximated.
    fn widen(&mut self, horizontal: bool) {
        let prior = self.prior;
        self.boxed(horizontal, [Some(Dim::ANY); 3], None);
        // What was not followed may be nothing: a paragraph may still be
        // empty.
        if horizontal {
            self.prior = prior;
        }
    }

    /// A character on a horizontal list (tex.web § 651 `char_node`).  The
    /// space factor is the reader's, not a box's.
    fn character(&mut self, box_: [Dim; 3]) {
        let sf = self.space_factor;
        self.boxed(true, box_.map(Some), None);
        self.space_factor = sf;
        // tex.web § 894: a word after glue may be hyphenated anywhere.
        if self.para.glued {
            self.para.breakpoints = self.para.breakpoints.saturating_add(1);
        }
    }

    /// The list holds only boxes and rules: no glue, kern, penalty,
    /// character or breakpoint (tex.web § 831), so its natural width is
    /// what `\unhbox` of it adds, and it adds no breakpoint.
    fn rigid(&self) -> bool {
        let k = usize::from(self.solid);
        k < TAIL
            && self.tail[..k]
                .iter()
                .all(|l| matches!(l, Last::Other | Last::Box | Last::HBox(_) | Last::VBox | Last::Node(RULE)))
            && self.tail[k] == Last::Empty
            && self.pending.is_none()
            && self.para.breakpoints == 0
            && !self.para.glued
            && !self.para.awkward
    }

    /// The last item of a paragraph goes (tex.web §§ 816, 1105): the
    /// breakpoint it was is gone. Glue was one after a node that is not
    /// discardable (§ 868), a penalty when below 10000 (§ 859).
    fn drop_break(&mut self) {
        let was = match self.tail[0] {
            Last::Glue(..) => {
                !self.para.fresh
                    && !matches!(self.tail[1], Last::Glue(..) | Last::Penalty(_) | Last::Empty | Last::Unknown(_))
            }
            Last::Penalty(p) => p > -10000 && p < 10000,
            _ => false,
        };
        if was && self.para.breakpoints != u32::MAX {
            self.para.breakpoints = self.para.breakpoints.saturating_sub(1);
        }
    }

    fn join(self, other: Natural) -> Natural {
        let mut joined = Natural {
            along: self.along.join(other.along),
            height: self.height.join(other.height),
            depth: self.depth.join(other.depth),
            wide: self.wide.join(other.wide),
            first: join_first(self.first, other.first),
            prior: self.prior || other.prior,
            capped: self.capped || other.capped,
            tail: std::array::from_fn(|k| self.tail[k].merge(other.tail[k])),
            below: if self.below == other.below { self.below } else { None },
            held: self.held.min(other.held),
            pending: self.pending,
            word: self.word,
            space_factor: if self.space_factor == other.space_factor { self.space_factor } else { None },
            ligature: if self.ligature == other.ligature { self.ligature } else { None },
            no_boundary: self.no_boundary || other.no_boundary,
            math_prev: if self.math_prev == other.math_prev { self.math_prev } else { Some(None) },
            math_class: if self.math_class == other.math_class && self.math_pending == other.math_pending {
                self.math_class
            } else {
                Some(-1)
            },
            math_pending: if self.math_pending == other.math_pending { self.math_pending } else { None },
            math_bin: if self.math_bin == other.math_bin { self.math_bin } else { Some(Scaled::MIN) },
            script: if self.script == other.script { self.script } else { None },
            math_box: if self.math_box == other.math_box { self.math_box } else { None },
            accent: if self.accent == other.accent { self.accent } else { Some(UNKNOWN_CODE) },
            left: if self.left == other.left { self.left } else { Some((UNKNOWN_CODE, 0)) },
            fraction: self.fraction || other.fraction,
            numerator: if self.numerator == other.numerator { self.numerator } else { None },
            atoms: if self.atoms == other.atoms { self.atoms } else { Atoms { len: u8::MAX, ..self.atoms } },
            style: self.style.max(other.style),
            display: self.display || other.display,
            // A path without a number joins as one of no size (§ 1199 hpacks the box from zero).
            eqno: match (self.eqno, other.eqno) {
                (a, b) if a == b => a,
                (Some((l, a)), Some((r, b))) if l == r => Some((l, std::array::from_fn(|k| a[k].join(b[k])))),
                (Some((l, a)), None) | (None, Some((l, a))) => Some((l, a.map(|x| x.join(Dim::exact(0))))),
                _ => Some((false, [Dim::ANY; 3])),
            },
            scripted: if self.scripted == other.scripted { self.scripted } else { None },
            math_breaks: self.math_breaks.max(other.math_breaks),
            solid: self.solid.max(other.solid),
            line: if self.line == other.line { self.line } else { None },
            forced: std::array::from_fn(|i| self.forced[i].or(other.forced[i])),
            para: self.para.join(other.para),
            prev_depth: join_prev(self.prev_depth, other.prev_depth),
            undo: if self.undo == other.undo { self.undo } else { [None; TAIL] },
        };
        // A character not yet counted differs between the paths: its own
        // size is not known, so the lengths it would add widen.
        if self.pending != other.pending
            || self.word != other.word
            || self.style != other.style
            || self.display != other.display
        {
            joined.pending = None;
            joined.along = Dim::ANY;
            joined.height = joined.height.max(Dim::ANY);
            joined.depth = joined.depth.max(Dim::ANY);
            joined.wide = joined.wide.max(Dim::ANY);
        }
        joined
    }
}

/// Two lists' first heights: one that has none yet joins as zero.
fn join_first(a: Option<Dim>, b: Option<Dim>) -> Option<Dim> {
    match (a, b) {
        (None, None) => None,
        (a, b) => Some(a.unwrap_or(Dim::exact(0)).join(b.unwrap_or(Dim::exact(0)))),
    }
}

/// Two `\prevdepth`s: `ignore_depth` and a depth join as any length.
fn join_prev(a: Option<Dim>, b: Option<Dim>) -> Option<Dim> {
    match (a, b) {
        (None, None) => None,
        (Some(a), Some(b)) => Some(a.join(b)),
        _ => Some(Dim::ANY),
    }
}

/// How far back `\unskip` and relatives are followed.
pub const TAIL: usize = 4;

/// etex.ch: the `\lastnodetype` of a noad and of the other nodes only math
/// lists hold (style, choice).
const NOAD: i8 = 15;
/// etex.ch: the `\lastnodetype` of a rule.
const RULE: i8 = 3;
/// A box register's last item when no node type tells it: a character,
/// another item, an hbox, a vbox; a positive number is an alignment row of that many columns.
const ITEM_CHAR: i64 = -1;
const ITEM_OTHER: i64 = -2;
const ITEM_HBOX: i64 = -3;
const ITEM_VBOX: i64 = -4;

/// The last item of a list, as far as `\lastskip`, `\lastkern` and
/// `\lastpenalty` tell items apart.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Last {
    /// None, or one that is neither glue, a kern, a penalty nor a
    /// character.
    #[default]
    Other,
    /// A character or ligature node, by the font and character `\/` takes
    /// its italic correction from (tex.web § 1113); `None` where that is
    /// not known.
    Char(Option<(u32, u32)>),
    /// Glue by its natural width and its specification, each an interval
    /// per component (no specification where `\lastskip` does not read it),
    /// and whether it is `mu_glue`, which `\lastskip` reads in mu (§ 424).
    Glue(Dim, Option<GlueHull>, bool),
    Kern(Scaled),
    Penalty(i64),
    /// Nothing at all: the list is empty.
    Empty,
    /// An hbox that is the list's only item and its whole size: the indent
    /// box of a paragraph (tex.web § 1091), or one appended to an empty
    /// list.
    Box,
    /// An hbox of unknown size; with a count, an alignment row of that many
    /// columns (tex.web § 799), unset while its alignment is open.
    HBox(Option<u16>),
    /// A vbox, which `\lastbox` takes back (tex.web § 1080).
    VBox,
    /// A node only `\lastnodetype` tells apart, by its type (etex.ch):
    /// 4 an insertion, 6 an adjust, 8 a discretionary, 9 a whatsit (tex.web
    /// § 1341), 10 a math node, 15 a noad.
    Node(i8),
    /// Not known which item, only what the `\last…` commands may read.
    Unknown(Reads),
}

/// What `\lastskip`, `\lastkern` and `\lastpenalty` may read off a tail
/// of several possible items (tex.web § 424): an interval each, `None`
/// for any.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Reads {
    pub skip: Option<GlueHull>,
    /// `skip` is in mu.
    pub mu: bool,
    pub kern: Option<Dim>,
    pub penalty: Option<crate::engine::value::Num>,
}

impl Last {
    /// Any item at all.
    pub const UNKNOWN: Last = Last::Unknown(Reads { skip: None, mu: false, kern: None, penalty: None });

    /// The tail where two paths, or an item that may not have been
    /// appended, leave different ones: of different kinds, what each
    /// `\last…` reads is joined.
    pub(crate) fn merge(self, other: Last) -> Last {
        match (self, other) {
            _ if self == other => self,
            // `Other` may be a box, which `\lastbox` takes: never a character.
            (Last::Char(_), Last::Char(_)) => Last::Char(None),
            (Last::HBox(_), Last::HBox(_)) => Last::HBox(None),
            (Last::Glue(w, p, a), Last::Glue(v, q, b)) => {
                Last::Glue(w.join(v), p.zip(q).filter(|_| a == b).map(|(p, q)| p.join(&q)), a)
            }
            _ => {
                let (a, b) = (self.reads(), other.reads());
                Last::Unknown(Reads {
                    skip: a.skip.zip(b.skip).filter(|_| a.mu == b.mu).map(|(p, q)| p.join(&q)),
                    mu: a.mu,
                    kern: a.kern.zip(b.kern).map(|(p, q)| p.join(q)),
                    penalty: a.penalty.zip(b.penalty).map(|(p, q)| p.join(&q)),
                })
            }
        }
    }

    /// A glue, kern or penalty (what `\unskip` and its like take off, tex.web § 1105) as a
    /// box register's slot keeps it.
    fn discardable(self) -> Option<Value> {
        match self {
            Last::Glue(_, Some(g), mu) => Some(g.value(mu)).filter(|v| *v != Value::Unknown),
            Last::Kern(k) => Some(Value::Dimen(k)),
            Last::Penalty(p) => Some(Value::Int(p)),
            _ => None,
        }
    }

    /// The item [`Last::discardable`] stored.
    fn stored(value: Value) -> Option<Last> {
        use crate::engine::value::Quantity;
        match value {
            Value::Glue(g) => Some(Last::Glue(Dim::exact(g.width), Some(GlueHull::exact(&g)), false)),
            Value::GlueNum { quantity: Quantity::Glue, hull } => {
                Some(Last::Glue(Dim::range(hull.width.lo, hull.width.hi), Some(*hull), false))
            }
            Value::Dimen(k) => Some(Last::Kern(k)),
            Value::Int(p) => Some(Last::Penalty(p)),
            _ => None,
        }
    }

    /// What `\lastskip`, `\lastkern` and `\lastpenalty` read off it: zero
    /// unless it is of that kind (tex.web § 424).
    pub(crate) fn reads(self) -> Reads {
        let zero = Reads {
            skip: Some(GlueHull::exact(&crate::engine::value::Glue::default())),
            mu: false,
            kern: Some(Dim::exact(0)),
            penalty: Some(crate::engine::value::Num::exact(0)),
        };
        match self {
            Last::Glue(_, skip, mu) => Reads { skip, mu, ..zero },
            Last::Kern(k) => Reads { kern: Some(Dim::exact(k)), ..zero },
            Last::Penalty(p) => Reads { penalty: Some(crate::engine::value::Num::exact(p)), ..zero },
            Last::Unknown(reads) => reads,
            Last::Other | Last::Char(_) | Last::Empty | Last::Box | Last::HBox(_) | Last::VBox | Last::Node(_) => zero,
        }
    }

    /// The item at place `k` from the start of an alignment row: tabskip
    /// glue at even places, a cell box at odd ones (tex.web § 799).
    fn row_item(k: u16) -> Last {
        if k % 2 == 1 { Last::HBox(None) } else { Last::Glue(Dim::ANY, None, false) }
    }

    /// Whether it may stand in an alignment row: `Some(true)` a cell box,
    /// `Some(false)` glue.
    fn kind(self) -> Option<bool> {
        match self {
            Last::HBox(None) => Some(true),
            Last::Glue(_, _, false) => Some(false),
            _ => None,
        }
    }
}

impl Reads {
    /// What the `\last…` command of `removed`'s kind reads.
    fn value(self, removed: Removed) -> Option<Value> {
        use crate::engine::value::{Num, Quantity};
        let value = match removed {
            Removed::Glue => self.skip?.value(self.mu),
            Removed::Kern => self.kern.map(|d| Value::from_num(Quantity::Dimen, Num::range(d.lo, d.hi)))?,
            Removed::Penalty => Value::from_num(Quantity::Int, self.penalty?),
        };
        (!matches!(value, Value::Unknown)).then_some(value)
    }
}

/// A line of a paragraph as a box on a vertical list (tex.web § 889):
/// width, height, depth, the left margin kern pdfTeX put first in it, and
/// the natural width of its list, which `\unhbox` adds (`None`: not known).
pub type Line = (Scaled, Scaled, Scaled, Option<Scaled>, Option<Scaled>);

/// A list holds an item.
pub(crate) const MATERIAL: u8 = 1;
/// A list may hold a box or a rule, which the page builder counts (§ 1000).
pub(crate) const BOXED: u8 = 2;
/// A list may hold a forced break, a penalty of -10000 or less, where
/// `\vsplit` stops (tex.web § 970).
pub(crate) const BREAKS: u8 = 4;

/// What a box register records beside its state, each reset when it changes.
const BOX_SLOTS: [&str; 24] = [
    "wd", "ht", "dp", "first", "solid", "last", "one", "lw", "lh", "ld", "lmk", "ln", "lead", "calm", "held", "nh",
    "nd", "node", "vl", "row", "item", "u1", "u2", "u3",
];

/// Which item `\unskip`, `\unkern` or `\unpenalty` takes away.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Removed {
    Glue,
    Kern,
    Penalty,
}

/// An item appended to the current list, by what it adds to its size.
pub(crate) enum Item {
    /// Nothing, or a whatsit, mark or insertion, which no list counts
    /// (tex.web §§ 655, 669).  Which of them is not told apart, so what a
    /// later `\unskip` takes stays as it was.
    Zero,
    /// A node of no size and this `\lastnodetype` (etex.ch), surely the new
    /// tail: an insertion (4), an adjust (6), a whatsit (9, tex.web
    /// § 1341), an LR math node (10).
    Node(i8),
    Penalty(Option<i64>),
    Kern(Option<Scaled>),
    /// Glue by its natural width and its specification, as [`Last::Glue`].
    Glue(Dim, Option<GlueHull>),
    /// A rule: each of its three lengths, `None` where running (tex.web
    /// § 463), `Some(None)` where satex does not know it.
    Rule {
        width: Option<Option<Scaled>>,
        height: Option<Option<Scaled>>,
        depth: Option<Option<Scaled>>,
    },
    Box([Dim; 3]),
    Unknown,
    /// A mark, recorded on a vertical list; `None`: its class not known.
    Mark(Option<crate::engine::linebreak::Kp>),
}

impl Item {
    /// Glue whose width and specification are each known or not.
    pub(crate) fn glue(width: Option<Scaled>, spec: Option<crate::engine::value::Glue>) -> Item {
        Item::Glue(width.map_or(Dim::ANY, Dim::exact), spec.map(|g| GlueHull::exact(&g)))
    }
}

/// Two paths' natural sizes: each length joined, so a size that differs
/// widens rather than being dropped.
pub fn join_natural(a: Option<Natural>, b: Option<Natural>) -> Option<Natural> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.join(b)),
        _ => None,
    }
}

/// The runs of forced breaks one paragraph's `\vadjust` material keeps
/// apart ([`Natural::forced`]).
const FORCED: usize = 7;

/// A run of forced breaks (penalty, whether a box came before it): `unit`
/// (one break or two) `reps` times, then its first once more when `half`.
/// The floats of one paragraph repeat one pair (§ 889), any number of them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Forced {
    unit: [(i32, bool); 2],
    two: bool,
    reps: u16,
    half: bool,
}

impl Forced {
    fn one(x: (i32, bool)) -> Forced {
        Forced { unit: [x; 2], two: false, reps: 1, half: false }
    }

    /// Appends `x` when it continues the run.
    fn take(&mut self, x: (i32, bool)) -> bool {
        match (self.two, self.half) {
            _ if self.reps == u16::MAX => return false,
            (false, _) if x == self.unit[0] => self.reps += 1,
            (false, _) if self.reps == 1 => (self.unit[1], self.two) = (x, true),
            (true, false) if x == self.unit[0] => self.half = true,
            (true, true) if x == self.unit[1] => (self.reps, self.half) = (self.reps + 1, false),
            _ => return false,
        }
        true
    }

    /// The breaks in order.
    pub fn breaks(self) -> impl Iterator<Item = (i32, bool)> {
        let n = 1 + usize::from(self.two);
        (0..n * usize::from(self.reps) + usize::from(self.half)).map(move |k| self.unit[k % n])
    }
}

/// tex.web § 463 `default_rule`: 0.4pt.
const DEFAULT_RULE: Scaled = 26214;

/// The `part` of the math group `\eqno` begins (tex.web § 1142), and of the one `\leqno` begins.
const EQNO: u8 = 1;
const LEQNO: u8 = 4;

/// The `part` of the math group `$$` begins (tex.web § 1145).
const DISPLAY: u8 = 5;

/// The `part` of a box group that makes the box of leaders.
const LEADERS: u8 = 2;

/// The `part` of a box group that makes the box `\shipout` sends out.
const SHIPPED: u8 = 3;

/// tex.web § 1071 `box_context`: where the box goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BoxContext {
    /// Appended to the current list.
    Direct,
    /// `\raise` and relatives, by how much the box is shifted.
    Shift(Dim),
    /// `\setbox`: the register, if known, whether the assignment is
    /// global, and the range an unknown register number lies in, if known.
    Set { register: Option<i64>, global: bool, within: Option<[(i64, i64); 2]> },
    /// `\leaders`.
    Leaders,
    /// `\shipout`.
    Ship,
}

impl Machine<'_> {
    /// `\ifvmode`, `\ifhmode`, `\ifmmode`, `\ifinner` (tex.web § 501).
    pub(crate) fn mode_test(&self, cond: Cond) -> Option<bool> {
        let class = match cond {
            Cond::VMode => Modes::ANY_VERTICAL,
            Cond::HMode => Modes::ANY_HORIZONTAL,
            Cond::MathMode => Modes::ANY_MATH,
            _ => Modes::INNER,
        };
        self.mode.test(class)
    }

    /// For a mode test, the modes in which it is true and those in which
    /// it is false.
    pub(crate) fn mode_parts(&self, cond: Cond) -> Option<(Modes, Modes)> {
        let class = match cond {
            Cond::VMode => Modes::ANY_VERTICAL,
            Cond::HMode => Modes::ANY_HORIZONTAL,
            Cond::MathMode => Modes::ANY_MATH,
            Cond::InnerMode => Modes::INNER,
            _ => return None,
        };
        Some((self.mode.and(class), self.mode.without(class)))
    }

    /// A token list parameter such as `\everypar`: `None` when unknown.
    fn every(&mut self, name: &str) -> Option<Rc<[Token]>> {
        let sym = self.intern(name);
        match self.env.value(sym) {
            Value::Toks(tokens) => Some(tokens),
            _ => None,
        }
    }

    /// tex.web § 323 `begin_token_list` of `\everypar` and relatives.
    fn insert_every(&mut self, name: &str, span: Span) {
        // Paths joined with different lists hold them all: a path for each.
        let sym = self.intern(name);
        if let Some(lists) = self.env.value(sym).token_lists().filter(|l| l.len() > 1) {
            self.split(sym, span, lists.len(), |m, arm| {
                let Some(list) = lists.get(arm) else { return false };
                m.refine_value(sym, Value::Toks(list.clone()));
                true
            });
        }
        match self.every(name) {
            Some(tokens) if !tokens.is_empty() => {
                let sym = self.intern(name);
                self.push_inserted(sym, tokens, span);
            }
            Some(_) => {}
            None => self.diagnose(
                Severity::Imprecision,
                "unknown-token-list",
                span,
                format!("\\{name} is unknown here, and what it holds was not run"),
            ),
        }
    }

    /// Run one path with the modes `part` and one with the rest, each
    /// reading `token` again: what `token` does depends on which it is.
    fn split_mode(&mut self, token: Token, part: Modes) -> bool {
        let rest = self.mode.without(part);
        if part.is_empty() || rest.is_empty() {
            return false;
        }
        let by = token.cs().or_else(|| self.active_cs(token)).unwrap_or_else(|| self.intern("ifvmode"));
        let parts = [part, rest];
        // Each path begins with `token` given back, which may join a frame
        // of tokens already given back: the paths must read it before they
        // can meet, or they meet at once in the modes they split.
        self.split(by, token.span, 2, move |m, arm| {
            let Some(&modes) = parts.get(arm) else { return false };
            m.mode = modes;
            // They came through one `\fi`, but meet only once in one mode.
            m.fi_mark = m.fi_mark.map(|(at, depth, _)| (at, depth, true));
            m.mode_split = Some((token.span, m.conds.len()));
            m.unread(token);
            true
        })
    }

    /// Horizontal material in a vertical mode (tex.web § 1090: `back_input;
    /// new_graf`): the paragraph starts and `token` is read again.  `true`
    /// when that happened; `false` when `token` is to be obeyed as it is.
    pub(crate) fn horizontal_material(&mut self, token: Token) -> bool {
        self.material = MATERIAL | BOXED;
        // A paragraph the main vertical list gets the lines of.
        if self.mode.meets(Modes::VERTICAL) {
            self.main_tail = Last::UNKNOWN;
            self.main_depth = Dim::ANY;
        }
        self.align_cell(false);
        let vertical = self.mode.and(Modes::ANY_VERTICAL);
        if vertical.is_empty() {
            return false;
        }
        if vertical != self.mode
            && self.every("everypar").is_none_or(|t| !t.is_empty())
            && self.split_mode(token, vertical)
        {
            return true;
        }
        self.unread(token);
        self.new_graf(token.span, true);
        true
    }

    /// tex.web § 1091 `new_graf`.
    fn new_graf(&mut self, span: Span, indented: bool) {
        let on_page = self.mode == Modes::VERTICAL;
        if on_page {
            // the letter that began it, else the call read from the user's file that set it
            let call = self.file_call.map(|c| c.1).filter(|c| self.own_file(c.file));
            let start = if self.own_file(span.file) { Some(span) } else { call };
            let text = &mut self.out.facts.text;
            let at = text.at.len() as u32;
            if let Some(start) = start
                && text.par_starts.last().is_none_or(|s| s.0 < at)
                && text.par_starts.len() < self.cfg.limits.facts
            {
                text.par_starts.push((at, start));
            }
        }
        self.mode = self.mode.map(|m| if m.meets(Modes::ANY_VERTICAL) { Modes::HORIZONTAL } else { m });
        // A new horizontal list follows only its tail and space factor; the
        // vertical list it goes onto parks its fields for `end_graf`.
        let outer = self.natural.unwrap_or_else(Natural::any);
        // tex.web § 1091: `\parskip` goes onto a list that is not empty.
        let parskip = self.glue_parameter("parskip");
        let skip = parskip.map_or(Dim::ANY, |g| Dim::exact(g.width));
        let (skip, first, below) = match outer.tail[0] {
            Last::Empty => (Dim::exact(0), outer.first, Last::Empty),
            Last::Unknown(_) if outer.first.is_none() => (Dim::exact(0).join(skip), Some(Dim::ANY), Last::UNKNOWN),
            _ => (
                skip,
                outer.first.or(Some(Dim::exact(0))),
                parskip.map_or(Last::UNKNOWN, |g| Last::Glue(Dim::exact(g.width), Some(GlueHull::exact(&g)), false)),
            ),
        };
        // § 1000: an empty page discards the glue above its first line,
        // which takes `\topskip` (§ 1001).
        let top = (on_page && self.page_empty()).then(|| self.topskip());
        let (skip, first, depth, prev_depth) = match top {
            Some(_) => (Dim::exact(0), None, Dim::exact(0), None),
            None => (skip, first, outer.depth, outer.prev_depth),
        };
        // The vertical list's record goes on below `\parskip` (§ 1091).
        let mut vlist = outer.para.items;
        match (below, parskip) {
            (Last::Empty, _) => {}
            (Last::Glue(..), Some(g)) => self.kp_push(&mut vlist, crate::engine::linebreak::Kp::glue(g)),
            _ => vlist = None,
        }
        // tex.web § 1091: the indent box is `\parindent` wide.  The list's
        // width, height and depth are those of the one line it may make.
        let indent = if indented { self.dimen_parameter("parindent") } else { Dim::exact(0) };
        *self.natural = Some(Natural {
            undo: [None; TAIL],
            along: indent,
            height: Dim::exact(0),
            depth: Dim::exact(0),
            wide: outer.wide,
            first,
            prior: !indented,
            capped: outer.capped,
            tail: [if indented { Last::Box } else { Last::Empty }; TAIL],
            below: None,
            held: u8::from(indented),
            pending: None,
            word: (0, false),
            space_factor: Some(1000),
            ligature: None,
            no_boundary: false,
            solid: 0,
            line: None,
            forced: [None; FORCED],
            math_prev: None,
            math_class: None,
            math_pending: None,
            math_bin: None,
            script: None,
            math_box: None,
            accent: None,
            left: None,
            fraction: false,
            numerator: None,
            atoms: Atoms::default(),
            style: 0,
            display: false,
            eqno: None,
            scripted: None,
            math_breaks: 0,
            para: Para {
                along: outer.along.extended_by(depth).extended_by(skip),
                below,
                items: Some(0),
                fit: 2,
                top,
                vlist: vlist.filter(|_| top.is_none()),
                ..Para::default()
            },
            prev_depth,
        });
        if indented {
            self.record_item(indent.known().map(|w| crate::engine::linebreak::Kp::Box {
                w,
                h: 0,
                d: 0,
                chr: None,
                lig: 0,
            }));
        }
        // tex.web § 1091.
        self.set_prevgraf(Value::Int(0));
        self.insert_every("everypar", span);
        // § 1091: a paragraph begun on the main vertical list builds the page.
        if on_page {
            self.build_page(span);
        }
    }

    /// The one line a paragraph `before` set on the empty vertical list
    /// `after` makes it: its size, and the left margin kern pdfTeX's
    /// `post_line_break` puts first in it, from the character or ligature
    /// it starts with (none known where it starts otherwise).
    fn lone_line(&mut self, before: &Natural, n: &Natural, after: &mut Natural) {
        if before.prior || before.first.is_some() || n.para.below != Last::Empty {
            return;
        }
        let head = before.para.items.and_then(|i| self.kp_list(i).first().copied());
        let [width, reach] = self.line_shape();
        let (Some(w), Some(h), Some(d)) = (width.known(), n.first.and_then(|f| f.known()), n.para.depth.known()) else {
            return;
        };
        if reach != width || w < 0 || n.para.lost || n.para.lines != (1, 1) || n.para.along != Dim::exact(h) {
            return;
        }
        // pdfTeX's `char_pw` takes a ligature's own character (`lig_char`),
        // which is the one a ligature box here holds.
        let kern = match head {
            Some(crate::engine::linebreak::Kp::Box { chr: Some((font, c)), .. }) => self.left_margin_kern(font, c),
            _ => None,
        };
        after.emptied();
        after.tail[0] = Last::Box;
        after.held = 1;
        // § 889: its list is the paragraph's with the final glue gone (§ 816)
        // and the skips around it.
        let end = match before.tail[0] {
            Last::Glue(w, ..) => w,
            _ => Dim::exact(0),
        };
        let skips = ["leftskip", "rightskip", "parfillskip"].map(|g| self.glue_natural(g));
        let sum = skips.into_iter().fold(before.along.reduced_by(end), Dim::extended_by).known();
        after.line = Some((w, h, d, kern, sum));
    }

    /// pdfTeX's `char_pw` at the left: `\lpcode` thousandths of the
    /// font's quad, rounded, taken away at the start of a line where
    /// `\pdfprotrudechars` is positive.
    fn left_margin_kern(&mut self, font: u32, c: u32) -> Option<Scaled> {
        if self.int_parameter("pdfprotrudechars")? <= 0 {
            return Some(0);
        }
        let lp = self.lp_code(font, c)?;
        if lp == 0 {
            return Some(0);
        }
        let quad = self.font_dimen(font, 6)?.as_dimen()?;
        if lp < 0 || quad < 0 {
            return None;
        }
        // `round_xn_over_d`: a remainder of half or more rounds up.
        let (x, d) = (i128::from(quad) * i128::from(lp), 1000);
        let w = x / d + i128::from(2 * (x % d) >= d);
        Some(-Scaled::try_from(w).ok()?)
    }

    /// The tail item, where the list is followed.
    pub(crate) fn set_tail(&mut self, last: Last) {
        if let Some(n) = &mut *self.natural {
            n.tail[0] = last;
        }
    }

    /// tex.web § 646 `last_badness`, set by every `hpack` and `vpack`;
    /// `None` where not followed.
    pub(crate) fn set_badness(&mut self, badness: Option<i64>) {
        let sym = self.intern("badness");
        self.env.set_value(sym, badness.map_or(Value::Unknown, Value::Int), true);
    }

    /// tex.web §§ 658-667 `hpack`: the badness of list `n` packed to `w`,
    /// from its glue per order; `None` where its items are not followed.
    fn hpack_badness(&self, n: &Natural, w: Dim) -> Option<i64> {
        Some(self.pack_badness(&self.kp_list(n.para.items?), n.along.known()?, w.known()?))
    }

    /// tex.web § 664: how far list `n` packed to `w` is too wide, its finite
    /// shrink used up; zero where infinite shrink takes any excess or the
    /// list is empty.
    fn hpack_excess(&self, n: &Natural, w: Dim) -> Option<Scaled> {
        let items = self.kp_list(n.para.items?);
        let [_, shrink] = Self::kp_glue(&items);
        let x = n.along.known()? - w.known()? - shrink[0];
        Some(if items.is_empty() || shrink[1..].iter().any(|&s| s != 0) { 0 } else { x })
    }

    /// §§ 658-667, 672-678: the badness of recorded list `items` of
    /// natural size `natural` packed to `to`.
    fn pack_badness(&self, items: &[crate::engine::linebreak::Kp], natural: Scaled, to: Scaled) -> i64 {
        let x = to - natural;
        let [stretch, shrink] = Self::kp_glue(items);
        let total = if x > 0 { stretch } else { shrink };
        // §§ 659, 665: only finite glue in a list that is not empty counts.
        if x == 0 || items.is_empty() || total[1..].iter().any(|&t| t != 0) {
            return 0;
        }
        // § 664: a list that cannot shrink enough is overfull.
        if x < 0 && total[0] < -x { 1_000_000 } else { crate::engine::linebreak::badness(x.abs(), total[0]) }
    }

    /// `\prevgraf` (tex.web § 1244): not grouped.
    fn set_prevgraf(&mut self, v: Value) {
        let sym = self.intern("prevgraf");
        self.env.set_value(sym, v, true);
    }

    /// tex.web §§ 847-848, 889: without `\parshape` or `\hangindent`, every
    /// line of a paragraph is packed to exactly `\hsize`.
    pub(crate) fn line_width(&mut self) -> Dim {
        self.line_shape()[0]
    }

    /// The width every line of a paragraph is packed to, and how far its
    /// box reaches right of the vertical list's reference point: its
    /// indent added (tex.web § 889 `shift_amount`). A `\parshape` whose
    /// lines are all alike (§ 848), as `\list` sets, gives both.
    fn line_shape(&mut self) -> [Dim; 2] {
        let parshape = self.intern("\u{4}parshape");
        match self.env.value(parshape) {
            Value::Int(0) => {}
            Value::Unknown if self.env.get(parshape).is_none() => {}
            _ => return self.uniform_par_shape().map_or([Dim::ANY; 2], |(i, l)| [Dim::exact(l), Dim::exact(i + l)]),
        }
        if self.dimen_parameter("hangindent") != Dim::exact(0) {
            return [Dim::ANY; 2];
        }
        let hsize = self.dimen_parameter("hsize");
        [hsize, hsize]
    }

    /// The indent and length of every line of `\parshape`, where all are
    /// known and alike.
    fn uniform_par_shape(&mut self) -> Option<(Scaled, Scaled)> {
        let lines = self.engine_slot_int("parshape", "parshape")?;
        if !(1..=i64::from(self.limits.parshape_lines)).contains(&lines) {
            return None;
        }
        let mut shape = None;
        for k in 1..=lines {
            let (i, l) = (
                self.engine_sym_fmt(format_args!("parshape.i{k}")),
                self.engine_sym_fmt(format_args!("parshape.l{k}")),
            );
            let (i, l) = (self.env.value(i).as_dimen()?, self.env.value(l).as_dimen()?);
            if shape.is_some_and(|s| s != (i, l)) {
                return None;
            }
            shape = Some((i, l));
        }
        shape
    }

    /// `\baselineskip`, `\lineskip` and `\lineskiplimit` (tex.web § 679).
    fn interline(&mut self) -> Option<Interline> {
        let skips = Interline {
            baseline: self.glue_natural("baselineskip"),
            line: self.glue_natural("lineskip"),
            limit: self.dimen_parameter("lineskiplimit"),
        };
        (!skips.baseline.is_any() && !skips.line.is_any() && !skips.limit.is_any()).then_some(skips)
    }

    /// An integer parameter, zero where never set (tex.web § 240).
    /// § 679: the interline glue above a box of height `h` after depth `d`.
    fn interline_spec(&mut self, d: Dim, h: Dim) -> Option<crate::engine::value::Glue> {
        let (d, h, limit) = (d.known()?, h.known()?, self.dimen_parameter("lineskiplimit").known()?);
        let mut g = self.glue_parameter("baselineskip")?;
        g.width -= d + h;
        if g.width < limit { self.glue_parameter("lineskip") } else { Some(g) }
    }

    pub(crate) fn int_parameter(&mut self, name: &str) -> Option<i64> {
        let sym = self.intern(name);
        match self.env.value(sym) {
            Value::Int(v) => Some(v),
            Value::Unknown if self.env.get(sym).is_none() => Some(0),
            _ => None,
        }
    }

    /// A glue parameter, `zero_glue` where never set.
    pub(crate) fn glue_parameter(&mut self, name: &str) -> Option<crate::engine::value::Glue> {
        let sym = self.intern(name);
        match self.env.value(sym) {
            Value::Glue(g) => Some(g),
            Value::Unknown if self.env.get(sym).is_none() => Some(Default::default()),
            _ => None,
        }
    }

    /// The line the paragraph has set since its last forced break ends:
    /// at a penalty of -10000 or less (tex.web § 851), or at `\par`
    /// (`last`), where `line_break` drops a final glue and appends
    /// `\penalty10000\parfillskip` (§ 816).  Its lines go into `n.para`.
    ///
    /// tex.web §§ 851-859: where the line fits the line width at its
    /// natural width plus `\leftskip` and `\rightskip`, and infinite
    /// stretch makes its badness 0, it is one line of demerits
    /// `\linepenalty`², which no break in it beats: every line costs at
    /// least that much when penalties, `\adjdemerits` and the hyphen
    /// demerits are not negative, the line before is `decent_fit` (§ 817)
    /// and `\looseness` is 0.  Without a legal breakpoint it is one line
    /// however wide.  Otherwise it is one line up to one per breakpoint,
    /// each `hpack`ed (§ 889) between zero and the line's height and depth.
    fn set_line(&mut self, n: &mut Natural, last: bool) {
        use std::hash::{Hash, Hasher};
        let width = self.line_width();
        let left = self.glue_natural("leftskip");
        let right = self.glue_natural("rightskip");
        let skips = self.interline();
        let ints = [
            "looseness",
            "linepenalty",
            "adjdemerits",
            "doublehyphendemerits",
            "finalhyphendemerits",
            "hyphenpenalty",
            "exhyphenpenalty",
            "tolerance",
            "lastlinefit",
        ]
        .map(|name| self.int_parameter(name));
        let mut hasher = std::hash::DefaultHasher::new();
        (width, left, right, skips, ints).hash(&mut hasher);
        let shape = hasher.finish();
        let para = &mut n.para;
        if para.lines.1 > 0 && para.shape != shape {
            para.lost = true;
        }
        para.shape = shape;
        let Some(skips) = skips else {
            para.lost = true;
            self.note_line_ends(None);
            return self.note_lines(None, false);
        };
        let broken = self.break_lines(n, last);
        if broken.is_none() {
            self.note_line_ends(None);
        }
        self.note_lines(broken.as_ref().map(|b| &b.0[..]), n.para.wide);
        if let Some((lines, fit)) = broken {
            for b in lines {
                n.stack_lines((1, 1), Dim::exact(b.height), Dim::exact(b.depth), skips);
            }
            n.para.fit = fit;
            return;
        }
        let [Some(loose), Some(line), Some(adj), Some(double), Some(fin), Some(hyphen), Some(ex), Some(tol), Some(fit)] =
            ints
        else {
            return self.push_line(n, false, skips);
        };
        let stretchy =
            |g: Option<crate::engine::value::Glue>| g.is_some_and(|g| g.stretch.order > 0 && g.stretch.amount > 0);
        let end = if last {
            self.glue_parameter("parfillskip")
        } else {
            match n.tail[0] {
                Last::Glue(_, g, _) => g.and_then(|g| g.glue()),
                _ => None,
            }
        };
        let stretch = stretchy(end) || stretchy(self.glue_parameter("rightskip"));
        let mut along = n.along;
        if last && let Last::Glue(w, ..) = n.tail[0] {
            along = along.reduced_by(w);
            // § 816 turns it into `\penalty10000`.
            n.drop_break();
        }
        // Finite stretch: the line's badness is at most `b` (§ 108, from
        // the most it falls short and the least it stretches, its glue
        // stretching no less than nothing when not `awkward`). One line
        // costs (l+b)² (§ 859), and no `\adjdemerits` for b ≤ 99 (§ 817);
        // more lines cost at least 2l², so one line wins below that.
        let line_box = along.extended_by(left).extended_by(right);
        let least = [self.glue_parameter("leftskip"), self.glue_parameter("rightskip"), end]
            .into_iter()
            .try_fold(0, |s, g| g.map(|g| s + if g.stretch.order == 0 { g.stretch.amount } else { 0 }));
        let pre = self.int_parameter("pretolerance");
        let low = match (width.known(), least, pre) {
            (Some(w), Some(s), Some(pre)) if line_box.hi <= w => {
                let b = crate::engine::linebreak::badness(w - line_box.lo, s);
                b <= 99 && (line + b).pow(2) < 2 * line * line && b <= tol && (pre < 0 || b <= pre)
            }
            _ => false,
        };
        let fits = width.known().is_some()
            && loose == 0
            && (1..10000).contains(&line)
            && [adj, double, fin, hyphen, ex, tol].iter().all(|&v| v >= 0)
            && fit <= 0
            && !n.para.awkward
            && (!n.para.rough || adj == 0)
            && (stretch || low)
            && line_box.hi <= width.lo;
        self.push_line(n, fits, skips);
    }

    /// The overfull lines a segment broke into (tex.web § 889 packs each to
    /// the line width), unless margin kerns or expanded fonts change them;
    /// none where wide content set in it is reported instead (`covered`).
    fn note_lines(&mut self, lines: Option<&[crate::engine::linebreak::Broken]>, covered: bool) {
        let plain = ["pdfprotrudechars", "pdfadjustspacing", "protrudechars", "adjustspacing", "XeTeXprotrudechars"]
            .iter()
            .all(|p| self.int_parameter(p).is_some_and(|v| v <= 0));
        let width = self.line_width().known().filter(|_| plain);
        let over = lines.zip(width).and_then(|(lines, w)| {
            let mut over = (0, 0, w);
            for b in lines {
                if self.reported(b.excess)? {
                    (over.0, over.1) = (over.0 + 1, over.1.max(b.excess));
                }
            }
            Some(over)
        });
        self.note_overfull(Wide::Line, over.filter(|o| o.0 > 0 && !covered), over.is_some());
    }

    /// A box or rule set in a paragraph: wider than its lines, it sticks
    /// out whatever the line breaker does.
    pub(crate) fn note_content(&mut self, item: &Item) {
        if !self.mode.meets(Modes::HORIZONTAL) {
            return;
        }
        let w = match *item {
            Item::Box([w, ..]) => w.known(),
            Item::Rule { width: Some(w), .. } => w,
            _ => None,
        };
        let line = self.line_width().known().filter(|_| self.mode == Modes::HORIZONTAL);
        let over = w.zip(line).and_then(|(w, line)| Some((self.reported(w - line)?, w - line, line)));
        if let (Some((true, ..)), Some(n)) = (over, &mut *self.natural) {
            n.para.wide = true;
        }
        self.note_overfull(Wide::Content, over.filter(|o| o.0).map(|(_, e, l)| (1, e, l)), over.is_some());
    }

    /// tex.web §§ 664, 666: whether `hpack` reports a box `excess` too wide:
    /// overfull at all, then past `\hfuzz` or with `\hbadness` below 100.
    fn reported(&mut self, excess: Scaled) -> Option<bool> {
        let fuzz = self.dimen_parameter("hfuzz").known()?;
        Some(excess > 0 && (excess > fuzz || self.int_parameter("hbadness")? < 100))
    }

    /// One visit to the user's call that ended a line or box: `over` the
    /// count, largest excess and target width where it is surely overfull,
    /// `fits` where it surely is not. An exact run's visits all happen, so
    /// one that fits says nothing of another; one not known undoes all.
    pub(crate) fn note_overfull(&mut self, kind: Wide, over: Option<(u32, Scaled, Scaled)>, fits: bool) {
        let Some(at) = self.file_call.map(|c| c.1).filter(|c| self.own_file(c.file)) else { return };
        let exact = self.exact();
        let o = self.out.facts.overfull.entry((at, kind)).or_insert(Overfull {
            count: 0,
            excess: 0,
            target: 0,
            unsure: false,
        });
        match over.filter(|_| exact) {
            _ if o.unsure => {}
            Some((c, e, t)) if o.count == 0 || o.target == t => {
                (o.count, o.excess, o.target) = (o.count.max(c), o.excess.max(e), t);
            }
            None if fits && exact => {}
            _ => o.unsure = true,
        }
    }

    /// The current line's lines go below the paragraph's: one where `one`
    /// or there is no breakpoint, else up to one per breakpoint.
    fn push_line(&mut self, n: &mut Natural, one: bool, skips: Interline) {
        let (h, d) = (n.height.at_least_zero(), n.depth.at_least_zero());
        if n.para.breakpoints == 0 || one {
            n.stack_lines((1, 1), h, d, skips);
            // A line with infinite stretch has badness 0 (tex.web § 852).
            n.para.fit = if one { 2 } else { crate::engine::linebreak::UNFIT };
        } else {
            n.para.fit = crate::engine::linebreak::UNFIT;
            let zero = Dim::exact(0);
            // The bound is rounded up to a power of two: a word typed into the line then
            // leaves it, and the page's length with it, as it was, so the run after the
            // edit meets the last one past the paragraph, not past the page.
            let most = n.para.breakpoints.saturating_add(1).checked_next_power_of_two().unwrap_or(u32::MAX);
            n.stack_lines((1, most), zero.join(h), zero.join(d), skips);
            n.para.rough = true;
        }
    }

    /// A forced break in a paragraph (tex.web § 851): the line so far is
    /// set and a new one starts.
    fn forced_break(&mut self, n: &mut Natural) {
        self.set_line(n, false);
        n.along = Dim::exact(0);
        n.height = Dim::exact(0);
        n.depth = Dim::exact(0);
        let p = &mut n.para;
        (p.breakpoints, p.glued, p.awkward, p.fresh, p.items) = (0, false, false, true, Some(0));
    }

    /// The natural width of a glue parameter such as `\parskip`.
    fn glue_natural(&mut self, name: &str) -> Dim {
        let sym = self.intern(name);
        match self.env.value(sym) {
            Value::Glue(g) => Dim::exact(g.width),
            Value::Unknown if self.env.get(sym).is_none() => Dim::exact(0),
            _ => Dim::ANY,
        }
    }

    /// Vertical material in horizontal mode (tex.web § 1094
    /// `head_for_vmode`): a `\par` token goes in front of it.  `true` when
    /// `token` was put back.
    pub(crate) fn vertical_material(&mut self, token: Token) -> bool {
        // In a box the open group's closer goes in front (`off_save`,
        // § 1064); `\hrule` there is an error and is dropped (§ 1095).
        if self.mode == Modes::RESTRICTED_HORIZONTAL
            && let Some(kind) = self.env.group_kind()
        {
            let hrule = token.cs().is_some_and(|sym| self.name(self.env.identity(sym)) == "hrule");
            let msg = if hrule { "\\hrule in a box is dropped" } else { "missing } inserted before vertical material" };
            self.diagnose(Severity::Warning, "mismatched-group", token.span, msg.into());
            if !hrule {
                self.unread(token);
                self.close_group(kind, token);
            }
            return true;
        }
        let horizontal = self.mode.and(Modes::HORIZONTAL);
        if horizontal.is_empty() {
            self.par_inserted = None;
            return false;
        }
        let par = self.par;
        // Back at the same command after its `\par`, still horizontal: TeX puts
        // `\par` there again, and a `\par` macro may end the loop after rounds
        // (LaTeX's list `\par` counts `\par@deathcycles`). Past
        // `limits.site_expansions` rounds it is TeX's endless loop, and a run that
        // compiles had it end the paragraph.
        let rounds = match self.par_inserted {
            Some((span, n)) if span == token.span => n + 1,
            _ => 0,
        };
        self.par_inserted = Some((token.span, rounds));
        if rounds > self.cfg.limits.site_expansions {
            // Without `analysis.assume_compiles` it is TeX's endless loop, and
            // the path goes on as the one that ends would.
            let (severity, message) = match self.cfg.compiles() {
                true => (
                    Severity::Assumption,
                    "\\par was put before this command and the paragraph did not end. As in a run that compiles, it is assumed to have ended",
                ),
                false => (
                    Severity::Warning,
                    "\\par was put before this command and the paragraph did not end: TeX puts it there again forever",
                ),
            };
            self.diagnose(severity, "par-assumed-to-end-paragraph", token.span, message.into());
            self.par_inserted = None;
            self.end_graf();
            self.normal_paragraph(false);
            return false;
        }
        let primitive = self.env.meaning(par) == Meaning::Primitive(Primitive::Mode(ModeCmd::Par));
        if horizontal != self.mode {
            if primitive {
                // The paragraph ends where there is one, as `\par` would.
                self.end_graf();
                self.normal_paragraph(false);
                return false;
            }
            if self.split_mode(token, horizontal) {
                return true;
            }
        }
        self.unread(token);
        self.unread(Token::new(Tok::Cs(par), token.span));
        true
    }

    /// What was set so far ends a block of the page: a paragraph, or an
    /// alignment's rows. One inside a box or alignment that goes into an
    /// outer paragraph is part of that one; a `\setbox` box is set apart.
    fn block_ended(&mut self) {
        let exact = self.exact();
        if self.in_inner_list() {
            return;
        }
        let text = &mut self.out.facts.text;
        let at = text.at.len() as u32;
        if text.pars.last() != Some(&at) {
            text.pars.push(at);
            if !exact {
                text.open.push(at);
            }
        } else if exact && text.open.last() == Some(&at) {
            text.open.pop();
        }
    }

    /// Whether the list being built goes into an outer paragraph (a box or alignment in it), not
    /// set apart by `\setbox`.
    pub(crate) fn in_inner_list(&self) -> bool {
        let mut outer = self.env.nests().rev().flatten().take_while(|n| n.target.is_none());
        outer.any(|n| n.mode.meets(Modes::HORIZONTAL))
    }

    /// tex.web § 1096 `end_graf`: horizontal mode goes back to the vertical
    /// list the paragraph belongs to.
    pub(crate) fn end_graf(&mut self) {
        self.par_inserted = None;
        if self.mode.meets(Modes::HORIZONTAL) {
            // § 816: the last glue goes, and glue before it only widens the last line's end
            self.open_spaces.clear();
            self.taken_space = None;
            self.set_badness(None);
        }
        // tex.web § 1096: the error count starts over with each paragraph.
        self.tex_errors = 0;
        let list = self.list.and(Modes::ANY_VERTICAL);
        let to = if list.is_empty() { Modes::VERTICAL } else { list };
        let graf = self.mode.and(Modes::HORIZONTAL);
        let only = graf == self.mode;
        self.mode = self.mode.map(|m| if m == Modes::HORIZONTAL { to } else { m });
        // tex.web § 1094: a `\par` in vertical mode leaves the list alone,
        // and on the main vertical list builds the page.
        if graf.is_empty() {
            if self.mode == Modes::VERTICAL {
                self.take_contributions();
            }
            self.mark_hyphens(false);
            return;
        }
        let Some(mut n) = *self.natural else {
            self.block_ended();
            self.mark_hyphens(false);
            self.set_prevgraf(Value::Unknown);
            return;
        };
        // §§ 1096, 987: a paragraph that holds something adds its lines to
        // the main vertical list, and the page builder takes them.
        if only && to == Modes::VERTICAL && !matches!(n.tail[0], Last::Empty) && n.tail[0] != Last::UNKNOWN {
            self.freeze_page();
        }
        // tex.web § 889: each line is a box of the line width, so the
        // vertical list is at least that wide.  A paragraph that may hold
        // nothing may add no line at all (§ 1096).
        let lined = n.wide.max(self.line_shape()[1]);
        // The last line's box, or a null paragraph's list as it was.
        let mut tail = [Last::UNKNOWN; TAIL];
        tail[0] = match (n.tail[0], n.prior) {
            (Last::Empty, _) => n.para.below,
            (_, true) => Last::Other.merge(n.para.below),
            // Its last line, an hbox (tex.web § 889).
            _ if !n.para.moved => Last::HBox(None),
            _ => Last::Other,
        };
        // the main vertical list ends as the paragraph's list does: `\lastskip` reads its last line
        if only && to == Modes::VERTICAL {
            self.main_tail = tail[0];
        }
        // tex.web § 1096: a null paragraph makes no line; else the last
        // line is set (§ 816) and the lines go onto the vertical list (§ 890).
        let before = n;
        if n.tail[0] != Last::Empty {
            self.set_line(&mut n, true);
            self.block_ended();
            self.par_kept = true;
        }
        let rigid = |g: Option<crate::engine::value::Glue>| g.is_some_and(|g| g.stretch.amount == 0);
        if self.out.document_depth.is_some()
            && before.tail[0] != Last::Empty
            && rigid(self.glue_parameter("leftskip"))
            && rigid(self.glue_parameter("rightskip"))
        {
            // `pars` ends with this paragraph; the end before is where it began.
            let text = &self.out.facts.text;
            let start = text.pars.iter().rev().nth(1).map_or(0, |&c| c as usize);
            let set = text.at.get(start..).unwrap_or_default().iter().filter(|s| s.modes == Modes::HORIZONTAL).count();
            self.out.justified_text += set as u64;
        }
        // one line, though the breaker was not followed: it ends with the paragraph
        if n.para.lines == (1, 1) && !n.para.lost && !self.in_inner_list() {
            let text = &mut self.out.facts.text;
            let (at, start) = (text.at.len() as u32, text.par_starts.last().map_or(0, |s| s.0));
            let k = text.lines.partition_point(|l| l.0 <= start);
            if text.lines[k..] == [(at, crate::analysis::facts::LineEnd::Unknown)] {
                text.lines[k].1 = crate::analysis::facts::LineEnd::Line;
            }
        }
        // § 890: the penalty between two lines may force a break.
        if n.para.lines.1 > 1 && self.line_penalty_may_force() {
            self.material |= BREAKS;
        }
        // A hyphen is set only at a line's end (§ 902): one line, none.
        self.mark_hyphens(n.para.lines.1 <= 1 && !n.para.lost);
        if n.para.lost {
            (n.para.along, n.para.depth, n.prev_depth) = (Dim::ANY, Dim::ANY, Some(Dim::ANY));
            n.first = n.first.or(Some(Dim::ANY));
        }
        // tex.web § 890: `\prevgraf` counts the lines.
        let (lo, hi) = if n.para.lost {
            (0, crate::engine::value::WORD_MAX)
        } else {
            (i64::from(n.para.lines.0), i64::from(n.para.lines.1))
        };
        let lo = if n.prior || !only { 0 } else { lo };
        self.set_prevgraf(Value::from_num(
            crate::engine::value::Quantity::Int,
            crate::engine::value::Num::range(lo, hi),
        ));
        // A paragraph that may hold nothing may add no line.
        if n.prior {
            n.para.along = n.para.along.join(before.para.along);
            n.para.depth = n.para.depth.join(before.para.depth);
            n.first = join_first(n.first, before.first);
            n.prev_depth = join_prev(n.prev_depth, before.prev_depth);
        }
        let after = Natural {
            along: n.para.along,
            height: Dim::ANY,
            depth: n.para.depth,
            // § 1096: a surely null paragraph adds nothing.
            wide: match (n.tail[0], n.prior) {
                (Last::Empty, _) => n.wide,
                (_, true) => n.wide.join(lined),
                _ => lined,
            },
            first: n.first,
            prior: true,
            capped: n.capped,
            tail,
            prev_depth: n.prev_depth,
            ..Natural::default()
        };
        // A paragraph of one character alone on an empty internal vertical
        // list makes it one line, packed to the line width with no indent.
        let mut after = after;
        if only && to == Modes::INTERNAL_VERTICAL {
            self.lone_line(&before, &n, &mut after);
        }
        if only && to == Modes::INTERNAL_VERTICAL {
            after.para.items = self.line_record(&before, &n);
        }
        // Where the mode was in doubt, the vertical list may be as it was.
        *self.natural = Some(if only { after } else { after.join(n) });
        // § 669: the main list's depth is its last line's.
        if only && to == Modes::VERTICAL {
            self.main_depth = after.depth;
        }
        // tex.web § 889: `\vadjust` material follows the lines on the
        // vertical list, so its forced breaks (a float's) reach the page
        // builder there: read as the commands that put them.
        if self.mode == Modes::VERTICAL && n.forced[0].is_some() {
            self.replay_forced(n.forced);
        }
    }

    /// tex.web §§ 889-890: the recorded vertical list after the paragraph
    /// `before` set as `n`: a null paragraph adds nothing, one line its
    /// interline glue and its box. More lines, or ins, mark and adjust
    /// material that would follow the line (a whatsit may stand for one),
    /// are not followed.
    fn line_record(&mut self, before: &Natural, n: &Natural) -> Option<u32> {
        use crate::engine::linebreak::Kp;
        let mut items = before.para.vlist;
        if before.tail[0] == Last::Empty {
            return items;
        }
        let hlist = self.kp_list(before.para.items?);
        let [width, reach] = self.line_shape();
        let w = width.known().filter(|_| reach == width)?;
        let (h, d) = (before.height.at_least_zero().known()?, before.depth.at_least_zero().known()?);
        if before.prior || before.para.lines != (0, 0) || n.para.lost || n.para.lines != (1, 1) || n.forced[0].is_some()
        {
            return None;
        }
        if hlist.iter().any(|k| matches!(k, Kp::Whatsit | Kp::Mark(..))) {
            return None;
        }
        if let Some(pd) = before.prev_depth {
            let g = self.interline_spec(pd, Dim::exact(h))?;
            self.kp_push(&mut items, Kp::glue(g));
        }
        self.kp_push(&mut items, Kp::Box { w, h, d, chr: None, lig: 0 });
        items
    }

    /// tex.web § 890, etex_man § 3.12: whether the penalty between two lines
    /// may be -10000 or less: the least interline penalty plus whichever of
    /// the club, widow and broken penalties are negative.
    fn line_penalty_may_force(&mut self) -> bool {
        let mut least = 0;
        for (param, array, add) in [
            ("interlinepenalty", "interlinepenalties", false),
            ("clubpenalty", "clubpenalties", true),
            ("widowpenalty", "widowpenalties", true),
            ("displaywidowpenalty", "displaywidowpenalties", true),
            ("brokenpenalty", "", true),
        ] {
            let count = match array {
                "" => Some(0),
                _ => {
                    // Looked up, not interned: a name never set is no array.
                    match self.out.interner.lookup(&format!("\u{4}{array}.count")) {
                        Some(sym) if self.env.get(sym).is_some() => self.env.value(sym).as_int(),
                        _ => Some(0),
                    }
                }
            };
            let values: Vec<_> = match count {
                Some(0) => vec![self.int_parameter(param)],
                Some(k) => (1..=k).map(|i| self.engine_int(&format!("{array}.{i}"))).collect(),
                None => vec![None],
            };
            let Some(low) = values.into_iter().try_fold(i64::MAX, |m, v| v.map(|v| m.min(v))) else { return true };
            least += if add { low.min(0) } else { low };
        }
        least <= -10000
    }

    /// tex.web §§ 1145, 1199-1205: whether a display, which breaks the
    /// paragraph's lines before it, may put a forced break on the list.
    pub(crate) fn display_may_force(&mut self) -> bool {
        self.line_penalty_may_force()
            || ["predisplaypenalty", "postdisplaypenalty"]
                .iter()
                .any(|p| self.int_parameter(p).is_none_or(|v| v <= -10000))
    }

    /// `\penalty⟨first⟩`, then `\vbox{}\penalty⟨second⟩`, through names of
    /// their own that no document redefines.
    fn replay_forced(&mut self, forced: [Option<Forced>; FORCED]) {
        use crate::engine::builtins::{BoxCmd, ModeCmd, Typeset};
        let span = self.position_span();
        let own = |m: &mut Self, name: &str, p: Primitive| {
            let sym = m.intern(name);
            m.env.set(sym, crate::engine::env::Binding::builtin(Meaning::Primitive(p)), true);
            Token::new(Tok::Cs(sym), span)
        };
        let penalty = own(self, "\u{2}adjust penalty", Primitive::Typeset(Typeset::Number));
        let vbox = own(self, "\u{2}adjust vbox", Primitive::Mode(ModeCmd::Box(BoxCmd::VBox)));
        let chr = |c: char, cat: Catcode| Token::new(Tok::Chr(c, cat), span);
        let mut text = Vec::new();
        for (p, boxed) in forced.into_iter().flatten().flat_map(Forced::breaks) {
            if boxed {
                text.extend([vbox, chr('{', Catcode::Begin), chr('}', Catcode::End)]);
            }
            text.push(penalty);
            text.extend(p.to_string().chars().map(|c| chr(c, Catcode::Other)));
            text.push(chr(' ', Catcode::Space));
        }
        self.push_tokens(std::rc::Rc::from(text));
    }

    /// tex.web § 1070 `normal_paragraph`: the paragraph shape parameters go
    /// back to their defaults.  Not `certain` when only some paths reset
    /// them.
    pub(crate) fn normal_paragraph(&mut self, certain: bool) {
        let engine = |m: &mut Self, key: &str| m.intern(&format!("\u{4}{key}"));
        let mut resets = Vec::new();
        for (name, default) in
            [("looseness", Value::Int(0)), ("hangindent", Value::Dimen(0)), ("hangafter", Value::Int(1))]
        {
            resets.push((self.intern(name), default));
        }
        for key in ["parshape", "interlinepenalties.count"] {
            resets.push((engine(self, key), Value::Int(0)));
        }
        for (sym, default) in resets {
            let value = self.env.value(sym);
            if value != default {
                let value =
                    if certain { default } else { value.join(&default, crate::engine::env::SetLimits::default()) };
                self.env.set_value(sym, value, false);
            }
        }
    }

    /// A `\par` from the code of the document's command now running, not
    /// from an argument read after it: that command ends a paragraph.
    fn note_paragraph_end(&mut self, at: Span) {
        let Some(call) = self.out.graph.reader.and_then(|r| self.out.graph.vertex(r)) else { return };
        let (name, from) = (call.name, call.span);
        if (at.file == from.file && at >= from) || !self.own_file(from.file) {
            return;
        }
        self.out.facts.paragraph_enders.insert(name);
    }

    /// `\par` (tex.web § 1094).
    fn par(&mut self) {
        let acting = self.mode.and(Modes::ANY_VERTICAL.union(Modes::HORIZONTAL));
        if acting.is_empty() {
            return;
        }
        crate::analysis::observe::close_overhang(self);
        self.end_graf();
        self.normal_paragraph(acting == self.mode);
    }

    /// An unknown command may have started or ended a paragraph.
    /// `breaks`: it may have added a forced break (tex.web § 970).
    pub(crate) fn widen_mode(&mut self, breaks: bool) {
        self.material |= MATERIAL | BOXED | if breaks { BREAKS } else { 0 };
        self.set_badness(None);
        *self.natural = None;
        let mut mode = self.mode;
        if mode.meets(Modes::ANY_VERTICAL) {
            mode = mode.union(Modes::HORIZONTAL);
        }
        if mode.meets(Modes::HORIZONTAL) {
            let list = self.list.and(Modes::ANY_VERTICAL);
            mode = mode.union(if list.is_empty() { Modes::VERTICAL } else { list });
        }
        self.mode = mode;
    }

    /// The `{` a box, an insertion or a math part begins with (tex.web
    /// § 403 `scan_left_brace`).  TeX inserts a missing one.
    fn box_left_brace(&mut self, span: Span) -> Span {
        loop {
            let Some(token) = self.next_x_token() else { return span };
            match token.tok {
                Tok::Chr(_, Catcode::Space) => {}
                Tok::Chr(_, Catcode::Begin) => return token.span,
                Tok::Cs(sym) => match self.env.meaning(sym) {
                    Meaning::Primitive(Primitive::Relax) => {}
                    Meaning::Char(_, Catcode::Space) => {}
                    Meaning::Char(_, Catcode::Begin) => return token.span,
                    _ => {
                        self.unread(token);
                        break;
                    }
                },
                _ => {
                    self.unread(token);
                    break;
                }
            }
        }
        self.diagnose(Severity::Warning, "missing-left-brace", span, "missing { inserted".into());
        span
    }

    /// Open the group of a list of its own, in `modes`.
    fn open_list(&mut self, code: Option<u8>, modes: Modes, part: u8, span: Span) {
        crate::analysis::observe::box_break(self);
        let at = self.box_left_brace(span);
        self.open_group(GroupKind::Simple, at);
        self.record(Step::OpenGroup, Sym(0), at);
        // tex.web § 216 `push_nest`: a vertical list counts its own lines.
        let graf = (modes == Modes::INTERNAL_VERTICAL).then(|| {
            let sym = self.intern("prevgraf");
            let any = crate::engine::value::Num::range(0, crate::engine::value::WORD_MAX);
            let outer = self.env.num(sym).map_or(any, |n| n.1);
            self.set_prevgraf(Value::Int(0));
            outer
        });
        self.env.set_nest(Nest { graf, ..self.nest_here(code, true, part) });
        self.material = 0;
        // tex.web § 1083: a box's horizontal list starts at 1000. A
        // vertical list's items are recorded for `\vsplit`.
        let para = Para { items: (modes == Modes::INTERNAL_VERTICAL).then_some(0), ..Para::default() };
        *self.natural =
            Some(Natural { space_factor: Some(1000), tail: [Last::Empty; TAIL], para, ..Natural::default() });
        self.mode = modes;
        self.list = modes;
        // tex.web § 1083: a box's vertical list starts with `\prevdepth` at
        // `ignore_depth`; the group gives the enclosing list's back at `}`.
        if modes == Modes::INTERNAL_VERTICAL {
            let sym = self.intern("prevdepth");
            self.env.set_value(sym, Value::Dimen(crate::engine::builtins::IGNORE_DEPTH), false);
        }
    }

    /// What a group opened here saves of the nest: the modes, the list and
    /// its natural size, nothing to shift, pack or fill.
    fn nest_here(&self, code: Option<u8>, level: bool, part: u8) -> Nest {
        Nest {
            mode: self.mode,
            list: self.list,
            code,
            level,
            part,
            target: None,
            shift: Dim::exact(0),
            to: Packing::Natural,
            material: self.material,
            natural: *self.natural,
            placed: false,
            from: self.out.facts.text.at.len() as u32,
            carried: self.carried_chars.len() as u32,
            literals: self.out.facts.literals.len() as u32,
            align: None,
            conds: self.conds.len() as u32,
            graf: None,
        }
    }

    /// A `{` of a simple group: in math it begins a math list (tex.web
    /// § 1153 `scan_math`, `push_math(math_group)`).
    pub(crate) fn simple_group_opened(&mut self) {
        let math = self.mode.and(Modes::ANY_MATH);
        if math.is_empty() {
            return;
        }
        // a `{…}` script: it ends with its group
        if self.script_pending.take().is_some() {
            self.script_groups.push(self.env.depth());
        }
        let code = if math == self.mode { Some(group::MATH) } else { None };
        // tex.web §§ 1153, 1186: a math group is one atom, ordinary or of
        // the type `\mathord` … `\mathinner` gave it, whose list starts
        // afresh. Its space before it goes on now.
        let mut part = 0;
        let script = self.natural.and_then(|n| n.script).filter(|_| code.is_some());
        if script.is_some() {
            // A `{…}` script is a list of its own, in the style a script
            // gets (§ 1176); the nucleus waits in the group's saved list.
            part = SCRIPT_GROUP;
        } else if code.is_some()
            && let Some(mut n) = *self.natural
        {
            n.math_box = None;
            part = self.next_atom(&mut n);
            // An accent's nucleus (§ 1165) is a list of its own, set cramped (§ 738).
            if n.accent.is_some() {
                part = ACCENT_GROUP;
            }
            *self.natural = Some(n);
        }
        self.env.set_nest(self.nest_here(code, false, part));
        if code.is_some()
            && let Some(n) = &mut *self.natural
        {
            (n.math_class, n.math_bin, n.math_prev, n.math_pending) = (None, None, None, None);
            (n.scripted, n.fraction, n.numerator, n.atoms) = (None, false, None, Atoms::default());
            if let Some(sup) = script {
                (n.style, n.script, n.math_box) = (Self::script_style(n.style, sup), None, None);
                n.display = false;
            }
            if part == ACCENT_GROUP {
                (n.style, n.accent, n.left) = (n.style | 1, None, None);
            }
            if script.is_some() || part == ACCENT_GROUP {
                n.along = Dim::exact(0);
            }
            // The group's list starts empty; its box's height and depth the outer list takes at
            // its end.
            (n.height, n.depth, n.tail) = (Dim::exact(0), Dim::exact(0), [Last::Empty; TAIL]);
        }
        self.mode = self.mode.map(|m| if m.meets(Modes::ANY_MATH) { Modes::MATH } else { m });
    }

    /// A group ended: the modes it saved come back (tex.web § 1085
    /// `package`, § 1186, § 1100), and a `\discretionary` or `\mathchoice`
    /// goes on to its next part (tex.web §§ 1119, 1174).
    pub(crate) fn group_closed(&mut self, nest: Option<Nest>, span: Span) {
        while self.script_groups.last().is_some_and(|&d| self.env.depth() < d) {
            self.script_groups.pop();
            crate::analysis::observe::align(self, crate::analysis::facts::Align::ScriptEnd);
        }
        let Some(mut nest) = nest else { return };
        if let Some(outer) = nest.graf {
            self.set_prevgraf(Value::from_num(crate::engine::value::Quantity::Int, outer));
        }
        // tex.web § 1132: a `}` ending a row stands for a missing `\cr`.
        if nest.code == Some(group::ALIGN) && nest.align.is_some() {
            if self.mode != ALIGN_MODES {
                self.end_row(&mut nest);
                // § 1132: a row the `}` ended had no `v` part.
                if let Some(a) = &mut nest.align {
                    a.exact = None;
                }
            }
            let width = Self::align_width(&nest);
            if let (Some(n), Some(w)) = (&mut nest.natural, width) {
                n.wide = n.wide.max(w);
            }
            crate::analysis::observe::align(self, crate::analysis::facts::Align::End);
        }
        if nest.code == Some(group::HBOX)
            && nest.placed
            && matches!(nest.to, Packing::To(width) if width.known().is_some())
            && nest.shift == Dim::exact(0)
        {
            crate::analysis::observe::align(self, crate::analysis::facts::Align::BoxEnd);
        }
        if !nest.level {
            self.mode = self.mode.without(Modes::ANY_MATH).union(nest.mode.and(Modes::ANY_MATH));
            // The group's list, boxed (tex.web §§ 720, 755): its last
            // character's italic correction, then the atom it is.
            if nest.code == Some(group::MATH) && nest.part == SCRIPT_GROUP {
                let outer = nest.natural.unwrap_or_else(Natural::any);
                self.close_script_group(outer);
            } else if nest.code == Some(group::MATH) && nest.part == ACCENT_GROUP {
                *self.natural =
                    self.natural.zip(nest.natural).and_then(|(inner, outer)| self.close_accent_group(inner, outer));
            } else if nest.code == Some(group::MATH)
                && let Some(mut n) = self.natural.or(nest.natural.map(|o| Natural {
                    // A size lost in the group widens; the noad is followed.
                    along: Dim::ANY,
                    height: Dim::ANY,
                    depth: Dim::ANY,
                    math_breaks: u32::MAX,
                    ..o
                }))
            {
                if n.fraction {
                    self.close_fraction(&mut n, nest.natural);
                }
                let outer = nest.natural.unwrap_or_else(Natural::any);
                // § 1186: an ordinary character alone is the nucleus itself; any other list a box,
                // whose height and depth a script sits by. One accent alone takes the group's
                // place, which a box does not follow.
                let single = n.tail[0] == Last::Node(NOAD)
                    && n.tail[1] == Last::Empty
                    && matches!(n.math_prev, Some(Some(_)))
                    && n.atoms.codes().is_some_and(|c| c.len() == 1 && c[0] >> 12 == 0);
                let nucleus = (n.atoms.codes().is_some() && nest.part == 0 && !single)
                    .then(|| n.height.known().zip(n.depth.known()))
                    .flatten()
                    .map(|(h, d)| Nucleus::plain(h, d));
                let prev = if single && nest.part == 0 { n.math_prev } else { None };
                if prev.is_none() {
                    let italic = self.prev_italic(n.math_prev);
                    Self::end_atoms(&mut n);
                    n.along = n.along.extended_by(italic);
                }
                (n.height, n.depth) = (outer.height.max(n.height), outer.depth.max(n.depth));
                (n.math_class, n.math_bin, n.math_prev) = (outer.math_class, outer.math_bin, prev);
                (n.math_box, n.tail) = (nucleus, outer.tail);
                // A style or fraction inside stays in the group's list (§ 1186).
                (n.scripted, n.fraction, n.style, n.display) = (None, outer.fraction, outer.style, outer.display);
                // tex.web §§ 1153, 1186: the group's noad is the tail again.
                n.pushed(Last::Node(NOAD));
                // § 749: an operator whose list is one character is centred
                // on the axis, which this sum does not follow.
                let op = nest.part == 1;
                *self.natural = (n.script.is_none() && n.math_pending.is_none() && !op).then_some(n);
            }
            return;
        }
        // tex.web § 1085: a `\vbox` ends the paragraph still open in it.
        if self.mode.meets(Modes::HORIZONTAL) {
            self.end_graf();
        }
        self.mode = nest.mode;
        self.list = nest.list;
        let material = std::mem::replace(&mut self.material, nest.material);
        self.end_word();
        let natural = std::mem::replace(&mut *self.natural, nest.natural);
        // tex.web § 1100: what the output routine left on its list goes
        // back onto the page, ahead of what waits.
        if nest.code == Some(group::OUTPUT) {
            use crate::engine::linebreak::Kp;
            // what it left with a forced break in it, or behind one that waits, goes item by item
            let list = natural.and_then(|o| o.para.items).map(|id| self.vlist_of(id));
            let waits = self.list_slot("output.back").filter(|w| !w.0.is_empty());
            let list = list.filter(|l| waits.is_some() || l.0.iter().any(|k| matches!(k, Kp::Penalty(..=-10000))));
            self.page_touched |= list.is_none() && material & BOXED != 0;
            // the boxes it put on its list (a here-float's `\box\@currbox`) reach the page with it:
            // no box encloses an output routine
            self.place_chars(Vec::new(), false);
            // etex.ch: the page discards go with the routine; then the
            // break's penalty, now 10000, is discarded (§ 1017).
            if let Some(n) = &mut *self.natural
                && material != 0
            {
                n.para.items = None;
            }
            self.set_list_slot("disc.page", Some(Default::default()));
            let main = self.natural.and_then(|n| n.para.items);
            self.save_discard(main.map(|_| crate::engine::linebreak::Kp::Penalty(10000)));
            // § 1026: the page builder resumes where the routine was
            // fired, whichever way its code went: paths parted inside it
            // meet there.
            self.at_join = Some(crate::analysis::machine::JoinAt::Output);
            // the page holds it again: its length counts toward the next break
            match list {
                Some(list) => self.page_resumes(crate::engine::linebreak::vlist_cat(list, waits), span),
                None => {
                    if material != 0 {
                        let along = natural.map_or(Dim::ANY, |o| o.along);
                        self.set_page_length(self.page_length().extended_by(along));
                    }
                    if let Some(waits) = waits {
                        self.page_resumes(waits, span);
                    }
                }
            }
            return;
        }
        let kind = match nest.code {
            Some(group::HBOX | group::ADJUSTED_HBOX) => BoxState::HBox,
            Some(group::VBOX | group::VTOP | group::VCENTER) => BoxState::VBox,
            _ => BoxState::Unknown,
        };
        // tex.web §§ 649, 668: the box's size is its list's natural size,
        // or its `to` size in its own direction.
        let n = natural.unwrap_or_else(Natural::any);
        let dims = match kind {
            BoxState::Unknown => [Dim::ANY; 3],
            // tex.web § 649: `hpack` starts height and depth at zero.
            BoxState::HBox => [nest.to.size(n.along), n.height.max(Dim::exact(0)), n.depth.max(Dim::exact(0))],
            _ => {
                // tex.web § 668: `vpackage` moves the depth past
                // `\boxmaxdepth` into the height.
                let limit = if n.capped { Dim::ANY } else { self.dimen_parameter("boxmaxdepth") };
                let (along, depth) = if n.depth.hi <= limit.lo {
                    (n.along, n.depth)
                } else if n.depth.lo >= limit.hi {
                    (n.along.extended_by(n.depth).reduced_by(limit), limit)
                } else {
                    (n.along.extended_by(n.depth).reduced_by(limit).join(n.along), n.depth.join(limit))
                };
                let n = Natural { along, depth, undo: [None; TAIL], ..n };
                let height = nest.to.size(n.along);
                // tex.web § 1087: a `\vtop` takes its height from its first
                // box, and the rest of the packed box is its depth.
                if nest.code == Some(group::VTOP) {
                    let first = n.first.unwrap_or(Dim::exact(0));
                    [n.wide, first, height.extended_by(n.depth).reduced_by(first)]
                } else if nest.code == Some(group::VCENTER) {
                    // tex.web § 736: centred on the axis of the text size,
                    // as `math_char` reads its fonts.
                    let by = self.intern("textfont");
                    let axis = self.family_font(by, 2).and_then(|f| self.font_dimen(f, 22)?.as_dimen());
                    let total = height.extended_by(n.depth);
                    let h = match (axis, total.known()) {
                        // `half` (§ 100) rounds an odd total up.
                        (Some(a), Some(t)) => Dim::exact(a + if t % 2 != 0 { (t + 1) / 2 } else { t / 2 }),
                        _ => Dim::ANY,
                    };
                    [n.wide.at_least_zero(), h, total.reduced_by(h)]
                } else {
                    // tex.web § 668: `vpack` starts the width at zero.
                    [n.wide.at_least_zero(), height, n.depth]
                }
            }
        };
        // tex.web §§ 658, 673: a list packed to its natural size is not bad.
        let natural_size = match nest.to {
            Packing::Natural => true,
            Packing::Spread(by) => by == Dim::exact(0),
            Packing::To(to) => kind == BoxState::HBox && to.known().is_some() && to == n.along,
        };
        if kind != BoxState::Unknown || nest.code == Some(group::ALIGN) {
            let badness = match natural_size {
                true => Some(0),
                false if kind == BoxState::HBox => self.hpack_badness(&n, nest.to.size(n.along)),
                false => None,
            };
            self.set_badness(badness);
        }
        if kind == BoxState::HBox && !natural_size {
            let to = nest.to.size(n.along).known();
            let over = to.zip(self.hpack_excess(&n, nest.to.size(n.along)));
            let over = over.and_then(|(to, e)| Some((self.reported(e)?, e, to)));
            self.note_overfull(Wide::Box, over.filter(|o| o.0).map(|(_, e, to)| (1, e, to)), over.is_some());
        }
        let now = self.out.facts.text.at.len() as u32;
        let inside = nest.list.within(Modes::INTERNAL_VERTICAL.union(Modes::RESTRICTED_HORIZONTAL));
        if self.command_text.is_some() {
            self.command_box(&nest, now, kind == BoxState::VBox, dims, nest.placed && nest.target.is_none());
        }
        if let Some((register, global, within)) = nest.target {
            let ranges = self.gather_chars(&nest, now);
            crate::analysis::observe::boxed(self, nest.literals, &ranges);
            self.set_aside(nest.from, now);
            self.set_box_chars(register, ranges, global);
            self.set_box(register, kind, global, within);
            if kind != BoxState::Unknown {
                self.set_box_dims(register, dims);
            }
            // A vbox with no forced break, where `\vsplit` stops (§ 970).
            if matches!(nest.code, Some(group::VBOX | group::VTOP)) && material & BREAKS == 0 {
                self.set_box_calm(register);
            }
            // What `\vsplit` splits (§ 977): the recorded list, where it
            // sums to the list's natural size.
            if kind == BoxState::VBox
                && let Some(id) = n.para.items
                && let [_, x, d] = crate::engine::linebreak::vpack(&self.kp_list(id), crate::engine::value::MAX_DIMEN)
                && [n.along, n.depth].map(|v| v.known()) == [Some(x), Some(d)]
            {
                let v = crate::engine::linebreak::list_value(Some(self.vlist_of(id)));
                self.set_box_slot(register, "vl", v);
            }
            // What `\unhbox` puts back (§ 1110): the recorded list, where it sums to the natural width.
            if kind == BoxState::HBox
                && let Some(id) = n.para.items
                && n.along.known() == Some(self.kp_list(id).iter().map(|k| k.width()).sum())
            {
                let v = crate::engine::linebreak::list_value(Some(self.vlist_of(id)));
                self.set_box_slot(register, "vl", v);
            }
            if kind == BoxState::VBox && n.held > 0 {
                self.set_box_slot(register, "held", Value::Int(n.held.into()));
            }
            // A naturally packed vbox of one line or nothing: what
            // `\vsplit` and `\unvbox` find in it.
            if nest.code == Some(group::VBOX) && nest.to == Packing::Natural && !n.capped {
                match (n.tail[0], n.line) {
                    (Last::Empty, _) => self.set_box_line(register, None),
                    (Last::Box, Some(line)) => self.set_box_line(register, Some(line)),
                    _ => {}
                }
            }
            // What `\unvbox` of it adds (§ 1110): its list's first height
            // and natural size, however it was packed. `\unhbox` adds the
            // sum along its list.
            if kind == BoxState::VBox {
                self.set_box_natural(register, n.first.unwrap_or(Dim::exact(0)), [n.along, n.depth]);
            } else if kind == BoxState::HBox {
                self.set_box_first(register, n.along);
            }
            // An hbox of boxes and rules alone: its natural width (§ 649).
            if kind == BoxState::HBox && nest.to == Packing::Natural && n.rigid() {
                self.set_box_first(register, n.along);
                self.set_box_slot(register, "solid", Value::Int(i64::from(n.solid)));
            }
            // What `\unskip` after `\unhbox` of it, or `\lastskip` after
            // `\unvbox`, sees (§§ 1105, 1110).
            if matches!(kind, BoxState::HBox | BoxState::VBox) {
                self.set_box_last(register, n.tail[0]);
                self.set_box_under(register, n.tail);
                // A row it still is: `\unhbox` gives back its cells.
                if let (BoxState::HBox, Some(cols)) = (kind, n.row_cols()) {
                    self.set_box_slot(register, "row", Value::Int(cols.into()));
                }
                if let Some(ligature) = n.ligature {
                    self.set_box_slot(register, "lig", Value::Int(ligature.into()));
                }
            }
        } else if nest.placed {
            let own = self.gather_chars(&nest, now);
            if crate::analysis::observe::drawing(self) {
                crate::analysis::observe::placed(self, &own, nest.shift);
            }
            self.place_chars(own, inside);
            let dims = self.shifted(dims, nest.shift);
            self.note_content(&Item::Box(dims));
            self.append_item(Item::Box(dims));
            self.box_tail(kind);
            // § 1076: `\vadjust` material in it follows it on the list.
            if nest.code == Some(group::ADJUSTED_HBOX) && n.para.lost && self.list_kind() != Some(true) {
                self.append_item(Item::Unknown);
            }
            // § 655: marks, inserts and adjusts in it follow it, unrecorded.
            // A recorded list without them (whatsits stand for ins and adjust nodes) moves nothing.
            let moves = |k: &crate::engine::linebreak::Kp| {
                matches!(k, crate::engine::linebreak::Kp::Whatsit | crate::engine::linebreak::Kp::Mark(..))
            };
            if nest.code == Some(group::ADJUSTED_HBOX)
                && n.para.items.is_none_or(|id| self.kp_list(id).iter().any(moves))
            {
                self.record_item(None);
            }
            // § 1076: a box on the main vertical list builds the page.
            if self.mode == Modes::VERTICAL {
                self.build_page(span);
            }
        } else if nest.code == Some(group::INSERT) {
            // the text after an insert stands apart from the insert's, as after a box
            crate::analysis::observe::box_break(self);
            if nest.part != 1 {
                let now = self.out.facts.text.at.len() as u32;
                self.out.facts.text.inserts.push((nest.from, now));
            }
            // An ins (4) or adjust (6) node: no size, the list's tail, and to the
            // line breaker an item before glue as a whatsit is (§§ 147, 866).
            self.append_item(Item::Node(if nest.part == 1 { 6 } else { 4 }));
            // tex.web § 889: `\vadjust` material follows the line, as wide
            // as it is (§ 668).
            if nest.part == 1
                && let Some(n) = &mut *self.natural
            {
                n.wide = n.wide.max(natural.map_or(Dim::ANY, |m| m.wide.at_least_zero()));
                // § 889: after its line, with no interline glue, the line's
                // depth kept for the next: the paragraph grows by the
                // material's size; last on it, its depth may be the list's.
                if self.mode == Modes::HORIZONTAL {
                    match natural {
                        Some(m) => {
                            let size = m.along.extended_by(m.depth.at_least_zero());
                            n.para.along = n.para.along.extended_by(size);
                            n.para.depth = n.para.depth.join(m.depth.at_least_zero());
                            for (p, boxed) in m.forced.into_iter().flatten().flat_map(Forced::breaks) {
                                n.force(p, boxed);
                            }
                        }
                        None => n.para.lost = true,
                    }
                }
            }
        } else if nest.code == Some(group::MATH_SHIFT) {
            match nest.part {
                DISPLAY => {}
                EQNO | LEQNO => {
                    let size = self.formula_box(natural);
                    if let Some(n) = &mut *self.natural {
                        n.eqno = Some((nest.part == LEQNO, size));
                    }
                }
                _ => self.close_math(natural),
            }
        } else if nest.code == Some(group::DISC) {
            // tex.web §§ 651, 1119-1120: `hpack` skips the break texts, and
            // the text without a break follows the node as part of the list.
            // Its items are characters, boxes, rules and kerns (§ 1121).
            if nest.part == 3 {
                match (natural, *self.natural) {
                    (Some(inner), Some(outer)) => {
                        let dims = [inner.along, inner.height.max(Dim::exact(0)), inner.depth.max(Dim::exact(0))];
                        self.append_item(Item::Box(dims));
                        if let Some(n) = &mut *self.natural {
                            (n.space_factor, n.solid) = (outer.space_factor, outer.solid);
                        }
                    }
                    _ => *self.natural = None,
                }
            }
        } else if nest.code == Some(group::MATH_CHOICE) {
            self.choice_closed(nest.part, natural);
            // tex.web § 1174: the choice node is the tail of the list
            // around it.
            if nest.part & 15 == 4
                && let Some(n) = &mut *self.natural
            {
                n.pushed(Last::Other);
            }
        } else if nest.align.is_some() {
            // §§ 800-812: the finished rows go onto the enclosing list, their
            // text with them.
            if nest.code == Some(group::ALIGN) {
                self.place_chars(vec![(nest.from, now)], inside);
                if nest.mode.meets(Modes::ANY_VERTICAL) {
                    self.block_ended();
                }
            }
            // The rows, or the `\noalign` material, went onto the
            // alignment's vertical list.
            if nest.code == Some(group::NO_ALIGN)
                && let Some(mut rows) = self.halign()
            {
                rows.natural = natural;
                self.env.set_nest(rows);
                self.template_row_start();
            }
        } else if nest.part == SHIPPED {
            // its text and the boxes used in it reach the page
            let own = self.gather_chars(&nest, now);
            self.place_chars(own, false);
            self.ship_pending();
            if kind == BoxState::Unknown {
                *self.natural = None;
            }
        } else if nest.part == LEADERS {
            self.leader_size(dims.map(Some));
        } else if kind == BoxState::Unknown {
            *self.natural = None;
        }
        match nest.code {
            Some(group::DISC) if nest.part < 3 => {
                self.open_list(Some(group::DISC), Modes::RESTRICTED_HORIZONTAL, nest.part + 1, span);
            }
            Some(group::MATH_CHOICE) if nest.part & 15 < 4 => self.open_choice(nest.part + 1, span),
            _ => {}
        }
    }

    /// The `k`-th list of a `\mathchoice` (low four bits of `part`; the
    /// high ones the list the style picks, or 0). The picked one goes on
    /// from the list around it: it takes the choice's place (tex.web § 731).
    fn open_choice(&mut self, part: u8, span: Span) {
        let outer = *self.natural;
        self.open_list(Some(group::MATH_CHOICE), Modes::MATH, part, span);
        if part >> 4 == part & 15
            && let Some(mut n) = outer
        {
            // Its list starts empty (tex.web § 1174).
            n.emptied();
            *self.natural = Some(n);
        }
    }

    /// A `\mathchoice` list ended: the picked one is the list around it
    /// from here on; the others are dropped.
    fn choice_closed(&mut self, part: u8, inner: Option<Natural>) {
        match part >> 4 {
            0 => *self.natural = None,
            chosen if chosen == part & 15 => *self.natural = inner,
            _ => {}
        }
    }

    /// A math shift character (tex.web §§ 1137-1138, 1193-1194).
    pub(crate) fn math_shift_token(&mut self, token: Token) {
        let span = token.span;
        if let Some(GroupKind::Math { display }) = self.env.group_kind() {
            // tex.web § 1194: the `$` that ends an `\eqno` ends the display
            // too, and needs its second `$`.
            // § 1197 reads it with expansion, before `unsave`.
            let eqno = self.env.nest().is_some_and(|n| matches!(n.part, EQNO | LEQNO));
            if (display || eqno)
                && let Some(next) = self.next_x_token()
                && self.category_of(next) != Some(Catcode::Math)
            {
                self.unread(next);
            }
            if !display {
                self.close_group(GroupKind::Math { display: false }, token);
            }
            if (display || eqno)
                && let Some(GroupKind::Math { display: true }) = self.env.group_kind()
            {
                self.finish_display();
                self.close_group(GroupKind::Math { display: true }, token);
            }
            // tex.web § 1199: a display may be packed to fit the line;
            // § 1200 `resume_after_display` scans an optional space.
            if display || eqno {
                self.set_badness(None);
                self.scan_optional_x_space();
            }
            return;
        }
        // tex.web § 1193: a `$` that meets another group in math is `off_save`.
        if self.mode.within(Modes::ANY_MATH) {
            let depth = self.env.depth();
            self.close_group(GroupKind::Math { display: self.mode == Modes::DISPLAY_MATH }, token);
            // A join lost the formula's group: this `$` closed nothing, and the
            // `\\par` waiting behind it would ask for it forever.
            if self.env.depth() == depth && self.mode.within(Modes::ANY_MATH) {
                self.mode = Modes::HORIZONTAL;
            }
            return;
        }
        if self.horizontal_material(token) {
            return;
        }
        self.material = MATERIAL | BOXED;
        self.end_word();
        // tex.web § 1138: `$$` is display math only in unrestricted
        // horizontal mode.
        let display = self.mode.meets(Modes::HORIZONTAL) && self.take_math_shift();
        // Inline math keeps the list around it, for its size to be added; a display the
        // paragraph's lines before it.
        let outer = if self.list_kind() != Some(true) {
            None
        } else if display {
            self.natural.map(|n| self.display_begins(n))
        } else {
            *self.natural
        };
        *self.natural = None;
        self.open_group(GroupKind::Math { display }, span);
        let part = if display { DISPLAY } else { 0 };
        self.env.set_nest(Nest { natural: outer, from: 0, ..self.nest_here(Some(group::MATH_SHIFT), true, part) });
        let inner = if display { Modes::DISPLAY_MATH } else { Modes::MATH };
        self.mode = inner;
        self.list = inner;
        // tex.web § 1139 `push_math`: `\fam` is -1 in the new math list.
        let fam = self.intern("fam");
        self.env.set_value(fam, Value::Int(-1), false);
        // The math list's size, while it holds only plain characters. It
        // starts empty (tex.web § 1139 `push_math`).
        *self.natural = outer.map(|_| Natural { tail: [Last::Empty; TAIL], display, ..Natural::default() });
        if display {
            // tex.web §§ 1146-1149: the last line's width is not followed; the line's width and
            // indent are those of every line where they are alike.
            let [z, reach] = self.line_shape();
            let s = if z.is_any() || reach.is_any() { Dim::ANY } else { reach.reduced_by(z) };
            for (name, v) in [("predisplaysize", Dim::ANY), ("displaywidth", z), ("displayindent", s)] {
                let sym = self.intern(name);
                self.env.set_value(sym, v.value(), false);
            }
        }
        self.insert_every(if display { "everydisplay" } else { "everymath" }, span);
    }

    /// A command the mode governs (tex.web § 1045).
    pub(crate) fn mode_command(&mut self, cmd: ModeCmd, by: Sym, span: Span) {
        let token = Token::new(Tok::Cs(by), span);
        match cmd {
            ModeCmd::Par => {
                self.note_paragraph_end(span);
                self.par()
            }
            ModeCmd::StartPar { .. } | ModeCmd::QuitVMode => {
                // tex.web § 1093: `\indent` in horizontal mode appends an
                // empty box `\parindent` wide.
                if matches!(cmd, ModeCmd::StartPar { indent: true }) && self.mode.meets(Modes::ANY_HORIZONTAL) {
                    let indent = self.dimen_parameter("parindent");
                    self.append_item(Item::Box([indent, Dim::exact(0), Dim::exact(0)]));
                }
                let vertical = self.mode.and(Modes::ANY_VERTICAL);
                if vertical.is_empty() {
                    return;
                }
                if vertical != self.mode
                    && self.every("everypar").is_none_or(|t| !t.is_empty())
                    && self.split_mode(token, vertical)
                {
                    return;
                }
                self.new_graf(span, matches!(cmd, ModeCmd::StartPar { indent: true }));
            }
            ModeCmd::Horizontal(material) => {
                if !self.horizontal_material(token) {
                    self.scan_material(material, span);
                }
            }
            ModeCmd::Vertical(Material::Align) => {
                if !self.vertical_material(token) {
                    self.begin_halign(span);
                }
            }
            ModeCmd::Vertical(material) => {
                if !self.vertical_material(token) {
                    self.scan_material(material, span);
                }
            }
            ModeCmd::Box(kind) => self.begin_box(kind, BoxContext::Direct, span),
            ModeCmd::Shift { vertical } => {
                // tex.web §§ 1048-1049, 1073: `\raise` and `\lower` move a box
                // in a horizontal list or in math, `\moveleft` and `\moveright`
                // in a vertical one; elsewhere the command is an error and is
                // ignored.
                let legal = if vertical { Modes::ANY_HORIZONTAL.union(Modes::ANY_MATH) } else { Modes::ANY_VERTICAL };
                if !self.mode.is_empty() && !self.mode.meets(legal) {
                    let msg = format!("\\{} is not allowed in this mode and is ignored", self.name(by));
                    self.diagnose(Severity::Warning, "illegal-in-mode", span, msg);
                    return;
                }
                if self.split_mode(token, self.mode.and(legal)) {
                    return;
                }
                // tex.web § 1073: `\raise` and `\moveleft` shift the other
                // way round from `\lower` and `\moveright`.
                let back = {
                    let name = self.name(self.env.identity(by));
                    name == "raise" || name == "moveleft"
                };
                let amount = self.scan_dimen().map_or(Dim::ANY, Dim::exact);
                let shift = if back { Dim::exact(0).reduced_by(amount) } else { amount };
                self.scan_box(BoxContext::Shift(shift), span);
            }
            ModeCmd::Leaders => {
                if self.mode.meets(Modes::ANY_HORIZONTAL) {
                    crate::analysis::observe::align(self, crate::analysis::facts::Align::Leaders);
                }
                self.scan_box(BoxContext::Leaders, span)
            }
            ModeCmd::ShipOut => {
                crate::analysis::observe::page(self, span);
                self.scan_box(BoxContext::Ship, span)
            }
            // tex.web § 1099 `begin_insert_or_adjust`.
            ModeCmd::Insert { vadjust } => {
                if !vadjust {
                    self.scan_number();
                    // § 1009: an insert on the page lowers its goal.
                    self.set_engine("page.inserts", Value::Int(1), true);
                }
                // `\vadjust` follows the line (tex.web § 889); out of a box or
                // cell it makes the outer list's size unknown (§§ 796, 1076).
                if vadjust
                    && self.mode != Modes::HORIZONTAL
                    && let Some(n) = &mut *self.natural
                {
                    n.para.lost = true;
                }
                if vadjust && self.mode.meets(Modes::RESTRICTED_HORIZONTAL) {
                    self.template_lost();
                }
                self.open_list(Some(group::INSERT), Modes::INTERNAL_VERTICAL, u8::from(vadjust), span);
                self.normal_paragraph(true);
            }
            // tex.web § 785: the material goes into the alignment's own
            // list, which satex does not tell from its cells.
            ModeCmd::NoAlign if self.between_rows() => {
                // tex.web § 785: no list of its own, the material goes
                // between the rows.
                let rows = self.halign().and_then(|n| n.natural);
                self.open_list(Some(group::NO_ALIGN), Modes::INTERNAL_VERTICAL, 0, span);
                let mut nest = self.env.nest().expect("the group is open");
                nest.align = Some(Align::default());
                self.env.set_nest(nest);
                *self.natural = rows;
                let sym = self.intern("prevdepth");
                let depth = match rows.map(|n| n.prev_depth) {
                    Some(None) => Value::Dimen(crate::engine::builtins::IGNORE_DEPTH),
                    Some(Some(d)) => d.known().map_or(Value::Unknown, Value::Dimen),
                    None => Value::Unknown,
                };
                self.env.set_value(sym, depth, false);
                self.normal_paragraph(false);
            }
            // tex.web §§ 1126, 1129: anywhere but `align_peek` it is "Misplaced \noalign", ignored.
            ModeCmd::NoAlign if !self.may_peek() => {
                self.diagnose(Severity::Warning, "illegal-in-mode", span, "Misplaced \\noalign".into());
            }
            // Joined paths, no known mode or a `\valign`: between rows or not.
            ModeCmd::NoAlign => {
                let modes = Modes::INTERNAL_VERTICAL.union(Modes::RESTRICTED_HORIZONTAL);
                self.open_list(Some(group::NO_ALIGN), modes, 0, span);
                self.normal_paragraph(false);
            }
            // tex.web § 1172 `append_choices`.
            ModeCmd::MathChoice => {
                if self.mode.meets(Modes::ANY_MATH) {
                    // In inline math the style here picks the list (tex.web
                    // § 731): the text, script or scriptscript one.
                    let chosen =
                        match (self.mode, *self.natural) {
                            (m, Some(n))
                                if m.within(Modes::ANY_MATH) && n.script.is_none() && n.math_pending.is_none() =>
                            {
                                if n.display { 1 } else { 2 + (n.style >> 1) }
                            }
                            _ => 0,
                        };
                    self.open_choice(1 | chosen << 4, span);
                }
            }
            // tex.web § 1171: a style node; the atoms after it are set in
            // that style (§ 763), and the character before it keeps its
            // italic correction (§ 755).
            ModeCmd::MathStyle(code) => {
                if !self.mode.meets(Modes::ANY_MATH) {
                    return;
                }
                match *self.natural {
                    Some(mut n)
                        if self.mode.within(Modes::ANY_MATH) && n.script.is_none() && n.math_pending.is_none() =>
                    {
                        let italic = self.prev_italic(n.math_prev);
                        n.along = n.along.extended_by(italic);
                        (n.math_prev, n.math_box, n.scripted) = (None, None, None);
                        // `\displaystyle` is text size (§ 703); `display` marks its own steps.
                        (n.style, n.display) = if code >= 2 { (code - 2, false) } else { (code, true) };
                        // a fraction does not replay the list in its own style
                        n.atoms.len = u8::MAX;
                        n.pushed(Last::Node(NOAD));
                        *self.natural = Some(n);
                    }
                    _ => *self.natural = None,
                }
            }
            // tex.web § 1142 `start_eq_no`: only in display math.
            ModeCmd::EqNo => {
                if self.mode == Modes::DISPLAY_MATH
                    && matches!(self.env.group_kind(), Some(GroupKind::Math { display: true }))
                {
                    let left = self.name(self.env.identity(by)) == "leqno";
                    crate::analysis::observe::align(self, crate::analysis::facts::Align::EqNo(left));
                    self.open_group(GroupKind::Math { display: false }, span);
                    let part = if left { LEQNO } else { EQNO };
                    self.env.set_nest(Nest { from: 0, ..self.nest_here(Some(group::MATH_SHIFT), true, part) });
                    // its own formula, in text style (tex.web § 1194)
                    *self.natural = self.natural.map(|_| Natural { tail: [Last::Empty; TAIL], ..Natural::default() });
                    self.record_item(None);
                    self.mode = Modes::MATH;
                    self.list = Modes::MATH;
                    let fam = self.intern("fam");
                    self.env.set_value(fam, Value::Int(-1), false);
                    self.insert_every("everymath", span);
                }
            }
            // tex.web §§ 1191-1192, etex.ch `\middle`: the delimiter, then
            // `unsave` of the math left group and `push_math` of a new one.
            // Another group is `off_save`, read again after its closer; a
            // math shift group makes it "Extra \right".
            ModeCmd::LeftRight { opens, closes } => {
                let kind = self.env.group_kind();
                if closes && matches!(kind, Some(GroupKind::Simple | GroupKind::SemiSimple)) {
                    return self.close_group(GroupKind::MathLeft, token);
                }
                // an opening, closing or (`\middle`) ordinary atom of the delimiter's small variant
                let class = match (opens, closes) {
                    (true, false) => 4,
                    (false, true) => 5,
                    _ => 0,
                };
                let code = self.scan_delimiter();
                let math = self.mode.within(Modes::ANY_MATH);
                if let Some(small) = code.map(|c| c >> 12 & 0xfff).filter(|&s| s > 0)
                    && math
                {
                    self.note_math(class << 12 | small, span);
                }
                let code = code.and_then(|c| u32::try_from(c).ok()).unwrap_or(UNKNOWN_CODE);
                match kind {
                    Some(GroupKind::MathLeft) if closes => {
                        let outer = self.env.nest().and_then(|n| n.natural);
                        let list = match (*self.natural, outer, opens) {
                            (Some(inner), Some(outer), false) => self.left_right(inner, outer, code),
                            _ => None,
                        };
                        self.close_group(GroupKind::MathLeft, token);
                        *self.natural = list;
                    }
                    _ if closes => {
                        if math {
                            *self.natural = None;
                        }
                        return;
                    }
                    _ => {}
                }
                if opens && math {
                    // § 1191: the list up to `\right` becomes one inner atom; it starts after an
                    // opening one, its left delimiter's (§ 762).
                    let inner = self.natural.filter(|n| n.script.is_none() && n.math_pending.is_none()).map(|mut n| {
                        let italic = self.prev_italic(n.math_prev);
                        let space = self.begin_atom(&mut n, 7);
                        n.along = n.along.extended_by(italic).extended_by(space);
                        (n.math_prev, n.math_box, n.scripted) = (None, None, None);
                        n.pushed(Last::Node(NOAD));
                        n
                    });
                    *self.natural = inner;
                    self.open_group(GroupKind::MathLeft, span);
                    self.env.set_nest(self.nest_here(Some(group::MATH_LEFT), false, 0));
                    self.mode = Modes::MATH;
                    *self.natural = inner.filter(|_| !closes).map(|n| Natural {
                        along: Dim::exact(0),
                        height: Dim::exact(0),
                        depth: Dim::exact(0),
                        math_class: Some(4),
                        math_breaks: 0,
                        left: Some((code, n.style >> 1)),
                        accent: None,
                        ..Self::list_start(n)
                    });
                }
            }
        }
    }

    /// What a horizontal or vertical command scans once the mode is right.
    fn scan_material(&mut self, material: Material, span: Span) {
        match material {
            Material::Char => match self.scan_number().and_then(|c| self.char_num(Some(c), span)) {
                Some(c) if c >= 0 => {
                    if let Some(ch) = u32::try_from(c).ok().and_then(char::from_u32) {
                        self.note_text(ch, span);
                    }
                    self.append_char(c as u32)
                }
                _ => self.append_item(Item::Unknown),
            },
            // tex.web § 1110: `\unhbox` and `\unvbox` empty the register,
            // the `copy` forms do not.
            Material::Unpackage { take } => {
                let n = self.scan_box_number();
                let mut dims = self.box_dims(n);
                let first = self.box_dim_slot(n, "first");
                // A vbox gives back its list at its natural size (§ 1110), whatever it was
                // packed to: unknown where the list's size was not followed.
                let natural = ["nh", "nd"].map(|which| self.box_dim_slot(n, which));
                if natural[0].is_some() || first.is_some() && n.is_some_and(|k| self.box_state(k) == BoxState::VBox) {
                    dims = [dims[0], natural[0].unwrap_or(Dim::ANY), natural[1].unwrap_or(Dim::ANY)];
                }
                let solid = n.map(|n| self.intern(&format!("\u{4}box.solid.{n}")));
                let solid = match solid.map(|k| self.env.value(k)) {
                    Some(Value::Int(k)) => u8::try_from(k).ok(),
                    _ => None,
                };
                let tail = self.box_window(n);
                let last = tail[0];
                let ligature = n.map(|n| self.intern(&format!("\u{4}box.lig.{n}")));
                let ligature = ligature.and_then(|key| self.env.value(key).as_int());
                let line = self.box_line(n);
                let calm = self.box_calm(n);
                let list = n.and_then(|k| {
                    let key = self.intern(&format!("\u{4}box.vl.{k}"));
                    crate::engine::linebreak::vlist(self.box_slot(key))
                });
                let held = self.natural.map(|m| m.held.saturating_add(self.box_held(n)));
                let row =
                    n.map(|k| self.intern(&format!("\u{4}box.row.{k}"))).and_then(|key| self.env.value(key).as_int());
                let row = row
                    .and_then(|k| u16::try_from(k).ok())
                    .filter(|_| self.natural.is_some_and(|n| n.tail[0] == Last::Empty));
                let state = self.fetch_box(n, take);
                // A vbox's forced breaks come along onto a vertical list.
                if state != BoxState::Void && !calm && self.list_kind() != Some(true) {
                    self.material |= BREAKS;
                }
                // A void register adds nothing.
                let ranges = std::mem::take(&mut self.fetched);
                // A box known to hold no box or rule brings none along.
                if state != BoxState::Void && line != Some(None) {
                    self.material |= BOXED;
                }
                if state != BoxState::Void {
                    self.place_chars(
                        ranges,
                        self.mode.within(Modes::INTERNAL_VERTICAL.union(Modes::RESTRICTED_HORIZONTAL)),
                    );
                }
                let empty = self.list_kind() == Some(false)
                    && self
                        .natural
                        .is_some_and(|n| n.tail[0] == Last::Empty && n.along == Dim::exact(0) && n.first.is_none());
                if state != BoxState::Void && self.mode.meets(Modes::ANY_MATH) {
                    *self.natural = None;
                } else if let (BoxState::VBox, true, Some(line)) = (state, empty, line)
                    && dims.iter().all(|d| d.known().is_some())
                    && dims[0] == Dim::exact(line.map_or(0, |(w, ..)| w.max(0)))
                {
                    // tex.web § 1110: the line goes onto the empty list as it
                    // is, with no interline glue; nothing, for an empty box.
                    if let (Some((w, h, d, ..)), Some(n)) = (line, &mut *self.natural) {
                        n.along = Dim::exact(h);
                        n.depth = Dim::exact(d);
                        n.wide = n.wide.max(Dim::exact(w));
                        n.first = Some(Dim::exact(h));
                        n.emptied();
                        n.tail[0] = Last::Box;
                        n.held = 1;
                        n.line = line;
                        self.material = MATERIAL | BOXED;
                    }
                } else if state == BoxState::VBox && line == Some(None) && self.list_kind() != Some(true) {
                    // § 970: a split-off part ahead of the first box holds
                    // whatsits and marks, no box.
                    self.append_item(Item::Zero);
                } else if state != BoxState::Void {
                    // A list with no forced break brings none, whatever else it holds.
                    let breaks = self.material & BREAKS;
                    let base = *self.natural;
                    self.unpackage(state, dims, first, solid, list.clone());
                    if calm {
                        self.material = self.material & !BREAKS | breaks;
                    }
                    // § 1110: the list's tail is the box's last item.
                    if state == BoxState::VBox
                        && self.list_kind() == Some(false)
                        && !matches!(last, Last::Unknown(_))
                        && let Some(n) = &mut *self.natural
                    {
                        n.tail[0] = last;
                    }
                    let horizontal = self.list_kind() == Some(true);
                    // § 1110: an empty list leaves `tail` where it was.
                    if (state == BoxState::HBox && horizontal || state == BoxState::VBox && !horizontal)
                        && solid != Some(0)
                        && let Some(n) = &mut *self.natural
                    {
                        // A list of boxes and rules alone keeps the tail it pushed.
                        match first.zip(solid) {
                            Some(_) if state == BoxState::HBox => n.tail[0] = last,
                            _ => (n.tail, n.below, n.undo) = (tail, None, [None; TAIL]),
                        }
                        n.ligature = ligature.and_then(|l| u32::try_from(l).ok());
                    }
                    // § 1110: the box's items, not the one item it stood for.
                    if let (Some(n), Some(held)) = (&mut *self.natural, held) {
                        n.held = held;
                    }
                    if let (BoxState::VBox, false, Some(base), Some((items, _)), Some(n)) =
                        (state, horizontal, base, &list, &mut *self.natural)
                    {
                        n.unpacked(&base, items);
                    }
                    // An alignment row onto an empty list: its items are the list.
                    if let (Some(cols), BoxState::HBox, true, Some(n)) = (row, state, horizontal, &mut *self.natural) {
                        n.unpacked_row(cols);
                    }
                }
            }
            // tex.web § 463 `scan_rule_spec`: a `\vrule` is 0.4pt wide unless
            // said otherwise, its height and depth running. An `\hrule` is
            // 0.4pt high and nothing deep, its width running.
            Material::Rule => {
                let [width, height, depth] = self.scan_rule_spec();
                let item = match self.list_kind() {
                    Some(true) => Item::Rule { width: Some(width.unwrap_or(Some(DEFAULT_RULE))), height, depth },
                    // The main vertical list's too (§ 463).
                    Some(false) | None if self.mode.within(Modes::ANY_VERTICAL) => Item::Rule {
                        width,
                        height: Some(height.unwrap_or(Some(DEFAULT_RULE))),
                        depth: Some(depth.unwrap_or(Some(0))),
                    },
                    _ => Item::Unknown,
                };
                crate::analysis::observe::rule(
                    self,
                    self.mode.meets(Modes::ANY_HORIZONTAL),
                    [width, height, depth],
                    span,
                );
                self.note_content(&item);
                self.append_item(item);
            }
            Material::Glue => {
                let glue = self.scan_glue_hull(false);
                // Positive glue in a line (`\quad` after a section number)
                // is space on the page, as an interword space is.
                if self.mode.meets(Modes::ANY_HORIZONTAL) && glue.width.lo > 0 {
                    self.note_text(' ', span);
                }
                if let Some(g) = glue.glue() {
                    crate::analysis::observe::glue(self, g, self.mode.meets(Modes::ANY_VERTICAL));
                }
                self.append_item(Item::Glue(Dim::range(glue.width.lo, glue.width.hi), Some(glue)));
            }
            // tex.web § 1060: `fil`, `fill`, `ss` and `fil_neg` glue.
            Material::Fil(code) => {
                use crate::engine::value::{Glue, Stretch};
                let unit = |amount: Scaled, order| Stretch { amount: amount * 65536, order };
                let (stretch, shrink) = match code {
                    0 => (unit(1, 1), unit(0, 0)),
                    1 => (unit(1, 2), unit(0, 0)),
                    2 => (unit(1, 1), unit(1, 1)),
                    _ => (unit(-1, 1), unit(0, 0)),
                };
                let glue = Glue { width: 0, stretch, shrink };
                crate::analysis::observe::glue(self, glue, self.mode.meets(Modes::ANY_VERTICAL));
                self.append_item(Item::glue(Some(0), Some(glue)))
            }
            Material::NoBoundary => {
                if let Some(n) = &mut *self.natural {
                    n.no_boundary = true;
                }
                self.end_word();
            }
            // tex.web §§ 831, 1117: a discretionary is a legal breakpoint,
            // and the last node; `\-` one with no width before a break.
            Material::Discretionary | Material::Hyphen => {
                if let Some(n) = &mut *self.natural {
                    n.para.breakpoints = n.para.breakpoints.saturating_add(1);
                    n.para.items = None;
                    n.pushed(Last::Node(8));
                }
                if material == Material::Discretionary {
                    self.open_list(Some(group::DISC), Modes::RESTRICTED_HORIZONTAL, 1, span);
                }
            }
            // tex.web § 774 `init_align`: the preamble and the rows are one
            // group. satex runs the cells in the alignment's list.
            Material::Align => {
                if self.scan_keyword("to") || self.scan_keyword("spread") {
                    self.scan_dimen();
                }
                let modes = Modes::INTERNAL_VERTICAL.union(Modes::RESTRICTED_HORIZONTAL);
                self.open_list(Some(group::ALIGN), modes, 0, span);
            }
            // A control space sets interword glue, a space on the page.
            Material::Space => {
                self.note_text(' ', span);
                let (width, spec) = self.space_glue(true);
                self.append_item(Item::glue(width, spec));
            }
            // etex.ch: the saved items go onto the list, and are no longer saved.
            Material::Discards(split) => {
                use crate::engine::linebreak::Kp;
                let key = if split { "disc.split" } else { "disc.page" };
                let Some((items, _)) = self.list_slot(key) else { return self.append_item(Item::Unknown) };
                self.set_list_slot(key, Some(Default::default()));
                for &k in items.iter() {
                    self.append_item(match k {
                        Kp::Glue { w, st, sto, sh, sho } => {
                            let (stretch, shrink) = (
                                crate::engine::value::Stretch { amount: st, order: sto },
                                crate::engine::value::Stretch { amount: sh, order: sho },
                            );
                            Item::glue(Some(w), Some(crate::engine::value::Glue { width: w, stretch, shrink }))
                        }
                        Kp::Kern { w, .. } => Item::Kern(Some(w)),
                        Kp::Penalty(p) => Item::Penalty(Some(p)),
                        _ => Item::Unknown,
                    });
                }
            }
            // etex.ch: `new_math(0, cur_chr)` where TeX--XeT is on (state
            // above zero); in math it is "Missing $" (tex.web § 1046).
            Material::LR => {
                let sym = self.intern("TeXXeTstate");
                match (self.mode.within(Modes::ANY_HORIZONTAL), self.env.value(sym)) {
                    (true, Value::Int(s)) if s <= 0 => {}
                    (true, Value::Int(_)) => self.append_item(Item::Node(10)),
                    _ => self.append_item(Item::Unknown),
                }
            }
        }
    }

    /// tex.web § 645 `scan_spec`: `to` or `spread` and a dimension, or neither.
    fn scan_spec(&mut self) -> Packing {
        let dimen = |m: &mut Self| m.scan_dimen().map_or(Dim::ANY, Dim::exact);
        if self.scan_keyword("to") {
            Packing::To(dimen(self))
        } else if self.scan_keyword("spread") {
            Packing::Spread(dimen(self))
        } else {
            Packing::Natural
        }
    }

    /// tex.web § 774 `init_align` for an `\halign`: its cells are
    /// restricted horizontal lists (§ 785), its rows go onto the enclosing
    /// vertical list (§ 799). The preamble is read (§ 777), then
    /// `\everycr` and the first row follow (§ 785).
    fn begin_halign(&mut self, span: Span) {
        let to = self.scan_spec();
        self.open_list(Some(group::ALIGN), Modes::RESTRICTED_HORIZONTAL, 0, span);
        let mut nest = self.env.nest().expect("the alignment's group is open");
        nest.to = to;
        nest.align = Some(Align { tabskip: self.glue_natural("tabskip"), ..Align::default() });
        self.env.set_nest(nest);
        if !self.capture_templates(span) {
            return;
        }
        crate::analysis::observe::align(self, crate::analysis::facts::Align::Begin);
        let mut nest = self.env.nest().expect("the alignment's group is open");
        nest.align = nest.align.map(|a| Align { columns: self.tpl_int("n") > 1, ..a });
        self.env.set_nest(nest);
        self.mode = ALIGN_MODES;
        *self.natural = Some(Natural { space_factor: Some(1000), tail: [Last::Empty; TAIL], ..Natural::default() });
        self.insert_every("everycr", span);
        self.template_row_start();
    }

    /// The name of the template state `what` of the innermost alignment.
    fn tpl(&mut self, what: &str) -> Sym {
        let depth = self.intern("\u{4}tpl.depth");
        let d = self.env.value(depth).as_int().unwrap_or(0);
        self.intern(&format!("\u{4}tpl.{what}.{d}"))
    }

    fn tpl_int(&mut self, what: &str) -> i64 {
        let sym = self.tpl(what);
        self.env.value(sym).as_int().unwrap_or(0)
    }

    /// Set at the alignment's level, from within the groups a template
    /// may have opened in a cell.
    fn tpl_set(&mut self, what: &str, value: Value) {
        let sym = self.tpl(what);
        self.env.set_value_in_place(sym, value);
    }

    /// A `\cr`, `\crcr`, `\span` or `\omit` primitive: its name.
    fn align_primitive(&self, token: Token) -> Option<&str> {
        let Tok::Cs(sym) = token.tok else { return None };
        if self.env.meaning(sym) != Meaning::Primitive(Primitive::Command(crate::engine::builtins::Syntax::Nothing)) {
            return None;
        }
        Some(self.name(self.env.identity(sym))).filter(|n| matches!(*n, "cr" | "crcr" | "span" | "omit"))
    }

    /// tex.web §§ 777-784: the preamble's templates `u_j # v_j`, read as
    /// TeX reads them: unexpanded but for what `\span` expands, `\tabskip`
    /// assigned where it stands, `&` and `\cr` only outside braces. The
    /// preamble is not run; each cell gets its template (§§ 789-791).
    /// `false` where the input ended first.
    fn capture_templates(&mut self, span: Span) -> bool {
        let depth = self.intern("\u{4}tpl.depth");
        let d = self.env.value(depth).as_int().unwrap_or(0) + 1;
        self.env.set_value(depth, Value::Int(d), false);
        // Each template with the `\tabskip` glue that follows its column.
        let mut columns: Vec<(Vec<Token>, Vec<Token>, Dim)> = Vec::new();
        let (mut u, mut v, mut sharp) = (Vec::new(), Vec::new(), false);
        // § 779: an `&` that begins a template starts the periodic part.
        let mut period = None;
        let outside = self.align_state;
        let ended = loop {
            let Some(t) = self.preamble_token() else { break false };
            let meaning = match t.tok {
                Tok::Cs(sym) => Some(self.env.meaning(sym)),
                _ => None,
            };
            let tab = matches!(t.tok, Tok::Chr(_, Catcode::Tab))
                || matches!(meaning, Some(Meaning::Primitive(Primitive::AlignTab) | Meaning::Char(_, Catcode::Tab)));
            let cr = matches!(self.align_primitive(t), Some("cr" | "crcr"));
            let param = matches!(t.tok, Tok::Chr(_, Catcode::Param))
                || matches!(meaning, Some(Meaning::Char(_, Catcode::Param) | Meaning::Primitive(Primitive::AlignMark)));
            let ends = (tab || cr) && self.align_state == outside;
            if !sharp {
                if param {
                    sharp = true;
                } else if ends && tab && u.is_empty() && period.is_none() {
                    period = Some(columns.len());
                } else if ends {
                    // § 783: the `#` is taken to stand before this token.
                    self.diagnose(
                        Severity::Warning,
                        "missing-sharp",
                        t.span,
                        "a template of the alignment's preamble has no `#`".into(),
                    );
                    self.unread(t);
                    sharp = true;
                } else if !u.is_empty()
                    || !(matches!(t.tok, Tok::Chr(_, Catcode::Space))
                        || matches!(meaning, Some(Meaning::Char(_, Catcode::Space))))
                {
                    u.push(t);
                }
                continue;
            }
            if ends {
                columns.push((std::mem::take(&mut u), std::mem::take(&mut v), self.glue_natural("tabskip")));
                sharp = false;
                if cr {
                    break true;
                }
            } else if param {
                self.diagnose(Severity::Warning, "extra-sharp", t.span, "a template has a second `#`".into());
            } else {
                v.push(t);
            }
        };
        if !ended || columns.is_empty() {
            self.diagnose(Severity::Warning, "file-ended", span, "the input ended in the alignment's preamble".into());
            return false;
        }
        // The state lives at the alignment's level (`tpl_set`).
        let local = |m: &mut Self, what: &str, value: Value| {
            let sym = m.tpl(what);
            m.env.set_value(sym, value, false);
        };
        local(self, "ok", Value::Int(1));
        local(self, "n", Value::Int(columns.len() as i64));
        // A `&&` before the `\cr` makes nothing periodic.
        local(self, "period", Value::Int(period.filter(|p| *p < columns.len()).map_or(-1, |p| p as i64)));
        local(self, "m", Value::Int(columns.len() as i64));
        for what in ["col", "incell", "omit", "vdone", "cdepth", "spans", "moved", "udepth"] {
            local(self, what, Value::Int(0));
        }
        local(self, "start", Value::Unknown);
        for (j, (u, v, skip)) in columns.into_iter().enumerate() {
            local(self, &format!("u.{j}"), Value::Toks(Rc::from(u)));
            local(self, &format!("v.{j}"), Value::Toks(Rc::from(v)));
            local(self, &format!("t.{j}"), skip.known().map_or(Value::Unknown, Value::Dimen));
            // Not set yet: no cell of the column has ended.
            local(self, &format!("w.{j}"), Value::Int(-1));
        }
        true
    }

    /// tex.web § 782 `get_preamble_token`: the next token of a preamble,
    /// past what `\span` expands and the `\tabskip` glue assigned there.
    fn preamble_token(&mut self) -> Option<Token> {
        loop {
            let t = self.next_token()?;
            if self.align_primitive(t) == Some("span") {
                self.expand_once();
                continue;
            }
            if let Tok::Cs(sym) = t.tok
                && self.name(self.env.identity(sym)) == "tabskip"
                && self.env.meaning(sym) == Meaning::Primitive(Primitive::GlueParameter { mu: false })
            {
                // § 778: an assignment like any other, `\globaldefs` too.
                let p = Primitive::GlueParameter { mu: false };
                self.scoped(p, t.span, |m| m.execute_extra(p, sym, t.span));
                continue;
            }
            return Some(t);
        }
    }

    /// Whether the cells of the innermost alignment, past its preamble, are
    /// set with their templates.
    fn templated(&mut self) -> bool {
        self.tpl_int("ok") == 1
    }

    /// An `&` or `\cr` ends a cell (tex.web § 791): its `v` part goes first,
    /// then the cell's width counts toward its column's (§ 796, 801).
    /// `true` where `token` was given back behind the `v` part.
    pub(crate) fn template_cell_end(&mut self, token: Token, spans: bool) -> bool {
        if !self.templated() || self.between_rows() {
            return false;
        }
        if self.tpl_int("incell") != 1 {
            self.tpl_fail();
            return false;
        }
        let j = self.tpl_int("col");
        let back = self.tpl_int("vdone") == 1 || self.tpl_int("omit") == 1;
        // Past the `v` part the cell's groups are closed (§ 1131).
        if back && self.env.depth() as i64 != self.tpl_int("cdepth") {
            self.tpl_fail();
            return false;
        }
        self.cell_base = None;
        if self.tpl_int("omit") == 0 && self.tpl_int("vdone") == 0 {
            self.tpl_set("vdone", Value::Int(1));
            let v = self.template_of(j);
            let v = self.tpl(&format!("v.{v}"));
            let Value::Toks(v) = self.env.value(v) else {
                self.tpl_fail();
                return false;
            };
            self.unread(token);
            self.unread(Token::new(Tok::Cs(self.end_template), token.span));
            self.push_tokens(v);
            return true;
        }
        if spans {
            // § 791: a `\span` packs nothing; the cell goes on in the next
            // column, and its width counts toward the columns it spans.
            self.tpl_set("spans", Value::Int(1));
            self.tpl_set("vdone", Value::Int(0));
            return false;
        }
        self.end_word();
        let along = self.natural.map_or(Dim::ANY, |n| n.along);
        let start = self.tpl("start");
        let start = match self.env.value(start) {
            Value::Dimen(s) => Dim::exact(s),
            _ => Dim::ANY,
        };
        let width = match (along.known(), start.known()) {
            (Some(a), Some(s)) => Some(a - s),
            _ => None,
        };
        let key = self.tpl(&format!("w.{j}"));
        // § 801: a spanned cell widens its last column by what the columns
        // it spans lack, which is not followed.
        let width = width.filter(|_| self.tpl_int("spans") == 0);
        let widest = match (self.env.value(key), width) {
            (Value::Int(-1), Some(w)) => Value::Dimen(w),
            (Value::Dimen(b), Some(w)) => Value::Dimen(b.max(w)),
            _ => Value::Unknown,
        };
        self.env.set_value_in_place(key, widest);
        for what in ["incell", "vdone", "spans"] {
            self.tpl_set(what, Value::Int(0));
        }
        false
    }

    /// What reading `toks` adds to `align_state` (§§ 347, 357): its explicit
    /// `{` less its `}`, but a brace after `` ` `` is a code (§ 442).
    fn brace_balance(toks: &[Token]) -> i64 {
        let mut code = false;
        toks.iter().fold(0, |sum, t| {
            let by = match t.tok {
                _ if code => 0,
                Tok::Chr(_, Catcode::Begin) => 1,
                Tok::Chr(_, Catcode::End) => -1,
                _ => 0,
            };
            code = t.tok == Tok::Chr('`', Catcode::Other);
            sum + by
        })
    }

    /// The template of column `j`: past the last, the periodic part's
    /// again (tex.web § 793).
    fn template_of(&mut self, j: i64) -> i64 {
        let (n, p) = (self.tpl_int("n"), self.tpl_int("period"));
        if j < n || p < 0 { j } else { p + (j - p) % (n - p) }
    }

    /// The cells' templates are no longer followed.
    fn tpl_fail(&mut self) {
        self.cell_base = None;
        self.tpl_set("ok", Value::Int(0));
    }

    /// tex.web § 324: the cell's `u` list just ended (its frame at `depth` popped): the cell's
    /// text counts its braces from here.
    pub(crate) fn u_part_ended(&mut self, depth: usize) {
        if self.cell_base.is_some() && self.tpl_int("udepth") == depth as i64 {
            self.cell_base = Some(self.align_state);
            self.tpl_set("udepth", Value::Int(0));
        }
    }

    /// tex.web § 342: an `&` or `\cr` (`\crcr`) that `get_next` reads with
    /// `align_state` zero ends the cell where it is read, whoever reads it:
    /// a `\futurelet` looking ahead meets the cell's `v` part instead
    /// (§ 789), as do argument and skipped-text scans. `true` where the
    /// token was given back behind that `v` part.
    pub(crate) fn template_end_read(&mut self, token: Token) -> bool {
        if self.cell_base != Some(self.align_state) {
            return false;
        }
        if !self.cell_ender(token) || !self.templated() || self.between_rows() {
            return false;
        }
        if self.tpl_int("incell") != 1 || self.tpl_int("vdone") != 0 || self.tpl_int("omit") != 0 {
            return false;
        }
        let spans = self.align_primitive(token) == Some("span");
        self.template_cell_end(token, spans)
    }

    /// tex.web § 780: the `v` part [`Self::template_end_read`] put back ends
    /// in `\endtemplate`, a command past `outer_call` (§ 336): whether
    /// `token` is that one, read while its cell still waits for its end.
    pub(crate) fn end_template_read(&mut self, token: Token) -> bool {
        token.tok == Tok::Cs(self.end_template)
            && self.cell_base.is_none()
            && self.templated()
            && !self.between_rows()
            && self.tpl_int("incell") == 1
            && self.tpl_int("vdone") == 1
            && self.tpl_int("omit") == 0
    }

    /// An `&`, `\cr`, `\crcr` or `\span`: what ends a cell at `align_state` zero.
    fn cell_ender(&self, token: Token) -> bool {
        match token.tok {
            Tok::Chr(_, Catcode::Tab) => true,
            // Engine bookkeeping, as § 336's `\outer` check: not a read of
            // the meaning.
            Tok::Cs(sym) => match self.env.slot(sym).map(|b| &b.meaning) {
                Some(Meaning::Char(_, Catcode::Tab) | Meaning::Primitive(Primitive::AlignTab)) => true,
                Some(Meaning::Primitive(Primitive::Command(crate::engine::builtins::Syntax::Nothing))) => {
                    matches!(self.name(self.env.identity(sym)), "cr" | "crcr" | "span")
                }
                _ => false,
            },
            _ => false,
        }
    }

    /// A cell boundary satex does not follow (`\span`, an `&` it does not
    /// read as one): the cells' templates are no longer followed.
    pub(crate) fn template_lost(&mut self) {
        self.tpl_fail();
    }

    /// After an `&` or a `\span`: the next cell begins, or with `spans`
    /// the cell goes on in the next column (tex.web § 791).
    pub(crate) fn template_next_cell(&mut self, spans: bool, span: Span) {
        if !self.templated() || self.between_rows() {
            return;
        }
        let j = self.tpl_int("col") + 1;
        if j >= self.tpl_int("n") && self.tpl_int("period") < 0 {
            // § 792: the row ends as at a `\cr`.
            self.diagnose(
                Severity::Warning,
                "extra-alignment-tab",
                span,
                "a row has more cells than the preamble has templates".into(),
            );
            if spans {
                self.tpl_fail();
            }
            if self.align_cr(false, span) {
                self.template_row_start();
            }
            return;
        }
        crate::analysis::observe::align(self, crate::analysis::facts::Align::Cell);
        if j >= self.tpl_int("m") {
            self.tpl_set("m", Value::Int(j + 1));
            let w = self.tpl(&format!("w.{j}"));
            self.env.set_value_in_place(w, Value::Int(-1));
        }
        self.tpl_set("col", Value::Int(j));
        let Some(t) = self.next_nonblank_x_token() else { return };
        self.template_cell_start(j, t, !spans);
    }

    /// After a `\cr`, a `\crcr` or a `\noalign`: the next row begins
    /// with its first cell, unless the alignment or the row is something
    /// else (tex.web § 785 `align_peek`).
    pub(crate) fn template_row_start(&mut self) {
        if !self.templated() || !self.between_rows() {
            return;
        }
        let Some(t) = self.next_nonblank_x_token() else { return };
        let end = match t.tok {
            Tok::Chr(_, Catcode::End) => true,
            Tok::Cs(sym) => {
                matches!(self.env.meaning(sym), Meaning::Char(_, Catcode::End))
                    || self.env.meaning(sym) == Meaning::Primitive(Primitive::Mode(ModeCmd::NoAlign))
                    || self.align_primitive(t) == Some("crcr")
            }
            _ => false,
        };
        if end {
            self.unread(t);
            return;
        }
        self.tpl_set("col", Value::Int(0));
        self.tpl_set("moved", Value::Int(0));
        self.template_cell_start(0, t, true);
    }

    /// Cell `j` begins at `t`, the first token of it after expansion:
    /// `\omit` drops the template, else its `u` part goes first (§ 791).
    fn template_cell_start(&mut self, j: i64, t: Token, fresh: bool) {
        let omit = self.align_primitive(t) == Some("omit");
        // § 324: `align_state` is zero where the `u` part ends, whatever
        // braces it opened (LaTeX's `{\hfil…#` cells): the cell's text starts
        // at the count past reading the `u` part.
        let mut base = self.align_state;
        if !omit {
            self.unread(t);
            let u = self.template_of(j);
            let u = self.tpl(&format!("u.{u}"));
            match self.env.value(u) {
                Value::Toks(u) => {
                    base += Self::brace_balance(&u);
                    let below = self.input_depth();
                    self.push_tokens(u);
                    // § 324: where the `u` list ends, `align_state` counts from there, whatever its
                    // expansion read past it or put back (siunitx's cells peek and skip `{`): the
                    // frame's depth, so that its end sets the base ([`Machine::u_part_ended`]); an
                    // empty `u` pushes no frame and the static count stands
                    let depth = if self.input_depth() > below { self.input_depth() as i64 } else { 0 };
                    self.tpl_set("udepth", Value::Int(depth));
                }
                _ => {
                    self.tpl_fail();
                    return;
                }
            }
        }
        self.tpl_set("omit", Value::Int(i64::from(omit)));
        // § 791: while the `u` list is read `align_state` is 1000000, so no `&` or `\cr`
        // its expansion reads ends the cell (siunitx 3.2 defines `\cr` there); the base
        // is set where the list ends ([`Self::u_part_ended`]).
        let reading_u = !omit && self.tpl_int("udepth") != 0;
        self.cell_base = (!omit).then_some(if reading_u { i64::MIN } else { base });
        self.tpl_set("cdepth", Value::Int(self.env.depth() as i64));
        self.tpl_set("incell", Value::Int(1));
        self.tpl_set("vdone", Value::Int(0));
        // § 791: a spanned cell goes on in the same list.
        if !fresh {
            return;
        }
        self.end_word();
        let start = self.natural.and_then(|n| n.along.known()).map_or(Value::Unknown, Value::Dimen);
        self.tpl_set("start", start);
        // § 787: each cell is a list of its own.
        if let Some(n) = &mut *self.natural {
            n.emptied();
            (n.space_factor, n.ligature) = (Some(1000), None);
        }
    }

    fn next_nonblank_x_token(&mut self) -> Option<Token> {
        loop {
            let t = self.next_x_or_protected()?;
            if !matches!(t.tok, Tok::Chr(_, Catcode::Space)) {
                return Some(t);
            }
        }
    }

    /// The `\halign` whose group is the innermost.
    fn halign(&self) -> Option<Nest> {
        self.env.nest().filter(|n| n.code == Some(group::ALIGN) && n.align.is_some())
    }

    /// Between the rows of an `\halign`, where TeX only looks for what
    /// comes next (tex.web § 785 `align_peek`).
    pub(crate) fn between_rows(&self) -> bool {
        self.mode == ALIGN_MODES && self.list == Modes::RESTRICTED_HORIZONTAL && self.halign().is_some()
    }

    /// Whether the run may be at `align_peek` (tex.web § 785): between the
    /// rows of the innermost alignment, or in no mode satex knows. A join
    /// with a path between rows keeps its `\vmode` bit; a `\valign`'s rows
    /// are not followed.
    fn may_peek(&self) -> bool {
        let rows = self.env.nest().filter(|n| n.code == Some(group::ALIGN));
        self.env.in_alignment()
            && (self.mode.is_empty()
                || rows.is_some_and(|n| n.align.is_none() || self.mode.meets(Modes::INTERNAL_VERTICAL)))
    }

    /// tex.web § 785: what a primitive does between rows. Anything but
    /// `\crcr` or `\noalign` begins a row.
    pub(crate) fn align_peek(&mut self, p: Primitive, by: Sym) {
        // § 785 looks past what expands: it begins no row.
        if p == Primitive::Mode(ModeCmd::NoAlign) || !self.between_rows() || crate::engine::builtins::expandable(p) {
            return;
        }
        if p != Primitive::Command(crate::engine::builtins::Syntax::Nothing)
            || self.name(self.env.identity(by)) != "crcr"
        {
            self.align_cell(false);
        }
    }

    /// tex.web § 785: anything but a space, `\crcr` or `\noalign` between
    /// rows begins a row. `tab`: a `&` or `\span`, so the row has columns.
    pub(crate) fn align_cell(&mut self, tab: bool) {
        if self.between_rows() {
            self.mode = Modes::RESTRICTED_HORIZONTAL;
        }
        if tab && let Some(mut nest) = self.halign() {
            nest.align = nest.align.map(|a| Align { columns: true, ..a });
            self.env.set_nest(nest);
        }
    }

    /// A `\cr` or `\crcr` ends the preamble or a row (tex.web §§ 779,
    /// 799), and `\everycr` follows. False where no `\halign` of satex's
    /// takes it.
    fn align_cr(&mut self, crcr: bool, span: Span) -> bool {
        let Some(mut nest) = self.halign() else { return false };
        // § 785: a `\crcr` right after a `\cr` does nothing.
        if !(crcr && self.between_rows()) {
            self.end_row(&mut nest);
            self.env.set_nest(nest);
            self.insert_every("everycr", span);
        }
        true
    }

    /// tex.web §§ 796, 799: each cell and its row are packed naturally, so
    /// the row's height and depth are maxima from zero.
    fn end_row(&mut self, nest: &mut Nest) {
        self.end_word();
        crate::analysis::observe::align(self, crate::analysis::facts::Align::Row);
        let Some(mut align) = nest.align else { return };
        let size = self.natural.map_or([Dim::ANY; 3], |n| [n.along, n.height.at_least_zero(), n.depth.at_least_zero()]);
        match self.templated() {
            true => {
                // Each cell holds its template: the row is as high and deep
                // as its cells (§ 799), the alignment as wide as its
                // columns and the glue after each used one (§ 801).
                let [_, h, d] = size;
                let lost = self.natural.is_some_and(|n| n.para.lost);
                let mut sum = align.tabskip.known();
                for j in 0..self.tpl_int("m") {
                    let (w, t) = (self.tpl(&format!("w.{j}")), self.template_of(j));
                    let t = self.tpl(&format!("t.{t}"));
                    sum = match (sum, self.env.value(w), self.env.value(t)) {
                        (s, Value::Int(-1), _) => s,
                        (Some(s), Value::Dimen(w), Value::Dimen(t)) => Some(s + w + t),
                        _ => None,
                    };
                }
                align.exact = sum.map(Dim::exact);
                align.widest = Some(Dim::ANY);
                let skips = self.interline();
                // § 799: a row of the columns its cells reached, unless a
                // cell's marks or insertions follow it (§ 796).
                let row = match (self.tpl_int("moved"), u16::try_from(self.tpl_int("col") + 1)) {
                    (0, Ok(cols)) => Last::HBox(Some(cols)),
                    _ => Last::Other,
                };
                if let Some(n) = &mut nest.natural {
                    n.boxed(false, [None, Some(h), Some(d)], skips);
                    n.pushed(row);
                    n.para.items = None;
                    if lost {
                        n.widen(false);
                    }
                }
            }
            // Cells past a boundary satex lost hold templates it did not
            // set: they add what they make.
            false => {
                align.exact = None;
                let [w, h, d] = size;
                let w = w.join(w.extended_by(Dim::ANY));
                let (h, d) = (h.join(h.max(Dim::ANY)), d.join(d.max(Dim::ANY)));
                align.widest = Some(align.widest.map_or(w, |m| m.max(w)));
                let lost = self.natural.is_some_and(|n| n.para.lost);
                let skips = self.interline();
                if let Some(n) = &mut nest.natural {
                    n.boxed(false, [None, Some(h), Some(d)], skips);
                    n.pushed(Last::Other);
                    n.para.items = None;
                    // § 799: a cell's `\vadjust` material follows the row.
                    if lost {
                        n.widen(false);
                    }
                }
            }
        }
        nest.align = Some(align);
        self.mode = ALIGN_MODES;
        *self.natural = Some(Natural { space_factor: Some(1000), tail: [Last::Empty; TAIL], ..Natural::default() });
    }

    /// tex.web §§ 800-812 `fin_align`: every row is as wide as the
    /// alignment, its columns' widths and `\tabskip` glue or its `to` size.
    fn align_width(nest: &Nest) -> Option<Dim> {
        let align = nest.align?;
        let widest = align.widest?;
        let natural = match align.exact {
            Some(exact) => exact,
            _ if align.columns => Dim::ANY,
            _ => widest.extended_by(align.tabskip),
        };
        Some(nest.to.size(natural))
    }

    /// tex.web § 1084 `scan_box`.
    pub(crate) fn scan_box(&mut self, context: BoxContext, span: Span) {
        loop {
            let Some(token) = self.next_x_token() else { return };
            let meaning = match token.tok {
                Tok::Chr(_, Catcode::Space) => continue,
                Tok::Cs(sym) => self.env.meaning(sym),
                Tok::Chr(c, Catcode::Active) => {
                    let sym = self.active_sym(c);
                    self.env.meaning(sym)
                }
                _ => Meaning::Undefined,
            };
            match meaning {
                Meaning::Primitive(Primitive::Relax) | Meaning::Char(_, Catcode::Space) => continue,
                Meaning::Primitive(Primitive::Mode(ModeCmd::Box(kind))) => {
                    return self.begin_box(kind, context, token.span);
                }
                // `\box⟨n⟩` fetches a register and leaves it void
                // (tex.web § 1079).
                Meaning::Primitive(Primitive::Register(crate::engine::tex::RegKind::Box)) => {
                    let n = self.scan_box_number();
                    let dims = self.box_dims(n);
                    let last = self.box_kept(n);
                    let fetched = self.fetch_box(n, true);
                    self.box_end(context, fetched, dims);
                    return self.carry_last(context, last);
                }
                // tex.web § 463: a `\vrule` 0.4pt wide, an `\hrule` 0.4pt
                // high and nothing deep, the rest running.
                Meaning::Primitive(Primitive::Mode(
                    rule @ (ModeCmd::Horizontal(Material::Rule) | ModeCmd::Vertical(Material::Rule)),
                )) if context == BoxContext::Leaders => {
                    let vrule = matches!(rule, ModeCmd::Horizontal(_));
                    let [w, h, d] = self.scan_rule_spec();
                    let size = |given: Option<Option<Scaled>>, default: Option<Scaled>| match given {
                        Some(Some(v)) => Some(Dim::exact(v)),
                        Some(None) => Some(Dim::ANY),
                        None => default.map(Dim::exact),
                    };
                    let w = size(w, vrule.then_some(DEFAULT_RULE));
                    let h = size(h, (!vrule).then_some(DEFAULT_RULE));
                    let d = size(d, (!vrule).then_some(0));
                    return self.leader_size([w, h, d]);
                }
                _ => {
                    self.diagnose(Severity::Warning, "missing-box", span, "a <box> was supposed to be here".into());
                    self.unread(token);
                    return;
                }
            }
        }
    }

    /// tex.web § 1079 `begin_box`.
    pub(crate) fn begin_box(&mut self, kind: BoxCmd, context: BoxContext, span: Span) {
        let (code, modes) = match kind {
            BoxCmd::Copy => {
                let n = self.scan_box_number();
                let dims = self.box_dims(n);
                let last = self.box_kept(n);
                let state = self.fetch_box(n, false);
                self.box_end(context, state, dims);
                return self.carry_last(context, last);
            }
            // tex.web § 1080: `\lastbox` is the box at the tail of the
            // current list, and void where the tail is no box. The list
            // loses what it gives.
            BoxCmd::LastBox => {
                let tail = self.natural.map(|n| n.tail[0]);
                let state = match tail {
                    Some(Last::Glue(..) | Last::Kern(_) | Last::Penalty(_) | Last::Char(_) | Last::Empty) => {
                        BoxState::Void
                    }
                    // The list's only item is an hbox: the indent box
                    // (tex.web § 1091) or one appended to an empty list. It
                    // was the list's size, and the list is empty again.
                    Some(Last::Box) if self.list_kind() == Some(false) => {
                        let mut n = self.natural.expect("tail read");
                        let Some(line @ (w, h, d, _, sum)) = n.line else {
                            *self.natural = None;
                            return self.box_end(context, BoxState::Unknown, [Dim::ANY; 3]);
                        };
                        // tex.web § 1080: the list is empty again;
                        // `\prevdepth` stays as it was.
                        (n.along, n.depth, n.wide, n.first, n.line, n.para.items) =
                            (Dim::exact(0), Dim::exact(0), Dim::exact(0), None, None, None);
                        n.emptied();
                        *self.natural = Some(n);
                        self.box_end(context, BoxState::HBox, [w, h, d].map(Dim::exact));
                        if let BoxContext::Set { register, .. } = context {
                            self.set_box_line(register, Some(line));
                            self.set_box_first(register, sum.map_or(Dim::ANY, Dim::exact));
                        }
                        return;
                    }
                    Some(Last::Box) => {
                        let mut n = self.natural.expect("tail read");
                        let dims = [n.along, n.height, n.depth];
                        n.along = Dim::exact(0);
                        n.height = Dim::exact(0);
                        n.depth = Dim::exact(0);
                        n.prior = true;
                        n.solid = 0;
                        n.emptied();
                        // The main vertical list's page is not emptied.
                        n.para.items = n.para.items.and(self.list_kind().map(|_| 0));
                        *self.natural = Some(n);
                        return self.box_end(context, BoxState::HBox, dims);
                    }
                    _ => {
                        // A box known as such, not an unset row in its own
                        // alignment's `\noalign` (§ 1080 takes no unset node).
                        let open =
                            self.env.nests().rev().flatten().next().is_some_and(|n| n.code == Some(group::NO_ALIGN));
                        let taken = self.natural.filter(|_| !open).and_then(|mut n| match n.tail[0] {
                            Last::HBox(row) => {
                                n.popped();
                                Some((n.tail, n.below, row, BoxState::HBox))
                            }
                            Last::VBox => {
                                n.popped();
                                Some((n.tail, n.below, None, BoxState::VBox))
                            }
                            _ => None,
                        });
                        // The recorded list without the box taken.
                        let kept = match self.natural.map(|n| (n.tail[0], self.kp_last(n.para.items))) {
                            Some((
                                Last::HBox(_) | Last::VBox,
                                Some((crate::engine::linebreak::Kp::Box { chr: None, .. }, prev)),
                            )) if taken.is_some() => Some(prev),
                            _ => None,
                        };
                        // A horizontal list loses a box of some size; the
                        // vertical list a paragraph is in keeps its width.
                        match (self.list_kind(), &mut *self.natural) {
                            (Some(true), Some(n)) => {
                                n.along = Dim::ANY;
                                n.height = Dim::ANY;
                                n.depth = Dim::ANY;
                                n.prior = true;
                                n.tail = [Last::UNKNOWN; TAIL];
                                n.pending = None;
                                n.space_factor = None;
                                n.ligature = None;
                                n.held = n.held.saturating_sub(1);
                            }
                            // At most one item went (§ 1080). A recorded list loses
                            // its last box, so a later `\vsplit` still reads it.
                            (Some(false), Some(n)) => {
                                // The list as it was before the box, where that is followed:
                                // § 1080 takes the one node off and leaves `\prevdepth` alone.
                                match n.undone().filter(|_| taken.is_some()) {
                                    Some(before) => {
                                        (n.along, n.depth, n.first) = before;
                                        (n.wide, n.line) = (n.wide.join(Dim::exact(0)), None);
                                        (n.held, n.solid) = (n.held.saturating_sub(1), n.solid.saturating_sub(1));
                                        n.undo.copy_within(1.., 0);
                                        n.undo[TAIL - 1] = None;
                                    }
                                    None => *n = Natural { held: n.held.saturating_sub(1), ..Natural::any() },
                                }
                                n.para.items = kept;
                            }
                            _ => *self.natural = None,
                        }
                        // The box went: what was under it is the tail.
                        if let (Some((tail, below, row, kind)), Some(n)) = (taken, &mut *self.natural) {
                            (n.tail, n.below) = (tail, below);
                            self.box_end(context, kind, [Dim::ANY; 3]);
                            // A row's items, for `\unhbox` (§ 799).
                            if let (Some(cols), BoxContext::Set { register, .. }) = (row, context) {
                                self.set_box_slot(register, "row", Value::Int(cols.into()));
                                self.set_box_slot(register, "held", Value::Int(2 * i64::from(cols) + 1));
                            }
                            return;
                        }
                        BoxState::Unknown
                    }
                };
                return self.box_end(context, state, [Dim::ANY; 3]);
            }
            // tex.web § 977: the split-off part is a vbox, or void when
            // the register is.
            BoxCmd::VSplit => {
                let n = self.scan_number();
                self.scan_keyword("to");
                let to = self.scan_dimen();
                let line = self.box_line(n);
                let dims = self.box_dims(n);
                let real = n.map(|k| self.box_state(k));
                let state = match self.fetch_box(n, false) {
                    BoxState::Void => BoxState::Void,
                    _ => BoxState::Unknown,
                };
                // tex.web §§ 970-977: a vbox of one line or nothing has no
                // legal breakpoint but its end, so `vert_break` splits all
                // of it off, packed to the height asked for, and the
                // register is void.
                let max = self.dimen_parameter("splitmaxdepth").known();
                // § 970: a page whose first box follows a whatsit breaks at
                // its `\topskip` glue when that box does not fit: only what
                // came before splits off.
                let lead = n.map(|k| {
                    let key = self.intern(&format!("\u{4}box.lead.{k}"));
                    self.env.value(key)
                });
                let calm = self.box_calm(n);
                // §§ 977-979: a recorded list splits as TeX splits it; etex.ch
                // sets the split marks and discards anew at each split.
                let vl = n.map(|k| self.intern(&format!("\u{4}box.vl.{k}")));
                let list = vl.and_then(|key| crate::engine::linebreak::vlist(self.box_slot(key)));
                let (top, saving) = (self.glue_parameter("splittopskip"), self.int_parameter("savingvdiscards"));
                let parts = match (&list, to, max, top, saving) {
                    // A vbox of one line or nothing splits below, keeping what it knows of the line.
                    (Some((items, _)), Some(h), Some(m), Some(top), Some(_))
                        if real == Some(BoxState::VBox) && line.is_none() =>
                    {
                        // A page that stands for several of TeX's holds a column's worth on each:
                        // what is split off for it is all there is.
                        let reach = if self.page_holds_several() { crate::engine::value::MAX_DIMEN } else { h };
                        crate::engine::linebreak::vsplit_list(items, reach, m, top).map(|p| (p, h, m))
                    }
                    _ => None,
                };
                if let (Some(([head, rest, disc], h, m)), Some((_, texts))) = (parts, list) {
                    let value = |l: &Vec<_>| Some((Rc::from(l.as_slice()), texts.clone()));
                    self.set_list_slot("marks.split", value(&head));
                    self.set_list_slot("disc.split", value(&disc).filter(|_| saving > Some(0)).or(value(&vec![])));
                    self.box_changed(n, BoxState::Void);
                    // What `\unvbox` of a part gives back (§ 1110): its first box's height and natural size.
                    let first = |l: &[crate::engine::linebreak::Kp]| {
                        let h = l.iter().find_map(|k| {
                            if let crate::engine::linebreak::Kp::Box { h, .. } = k { Some(*h) } else { None }
                        });
                        Dim::exact(h.unwrap_or(0))
                    };
                    if !rest.is_empty() {
                        self.box_changed(n, BoxState::VBox);
                        let dims = crate::engine::linebreak::vpack(&rest, crate::engine::value::MAX_DIMEN);
                        self.set_box_dims(n, dims.map(Dim::exact));
                        self.set_box_natural(n, first(&rest), [dims[1], dims[2]].map(Dim::exact));
                        self.set_box_slot(n, "vl", crate::engine::linebreak::list_value(value(&rest)));
                    }
                    self.fetched.clear();
                    let [w, x, d] = crate::engine::linebreak::vpack(&head, m);
                    self.set_badness(Some(self.pack_badness(&head, x, h)));
                    self.box_end(context, BoxState::VBox, [w, h, d].map(Dim::exact));
                    self.carry_last(context, ([Last::UNKNOWN; TAIL], true, 0));
                    if let BoxContext::Set { register, .. } = context {
                        let [_, x, d] = crate::engine::linebreak::vpack(&head, crate::engine::value::MAX_DIMEN);
                        self.set_box_natural(register, first(&head), [x, d].map(Dim::exact));
                        self.set_box_slot(register, "vl", crate::engine::linebreak::list_value(value(&head)));
                        // § 970: a part of whatsits and marks alone holds no box.
                        if head.iter().all(|k| {
                            matches!(k, crate::engine::linebreak::Kp::Whatsit | crate::engine::linebreak::Kp::Mark(..))
                        }) {
                            self.set_box_line(register, None);
                        }
                    }
                    return;
                }
                self.set_list_slot("marks.split", None);
                self.set_list_slot("disc.split", None);
                // §§ 972-974: with no forced break, a split to `\maxdimen`
                // and `\splitmaxdepth` that large finds no prefix too full
                // (sums stay within `\maxdimen`), so the list's end, at the
                // eject cost, wins: all of it splits off.
                let max_dimen = crate::engine::value::MAX_DIMEN;
                if calm && real == Some(BoxState::VBox) && to.zip(max).is_some_and(|(h, m)| h.min(m) >= max_dimen) {
                    let last = self.box_kept(n);
                    self.box_changed(n, BoxState::Void);
                    self.fetched.clear();
                    self.set_badness(None);
                    self.box_end(context, BoxState::VBox, [dims[0], Dim::exact(max_dimen), Dim::ANY]);
                    return self.carry_last(context, last);
                }
                if let (BoxState::Unknown, Some(Value::Dimen(top)), Some(h)) = (state, lead, to)
                    && real == Some(BoxState::VBox)
                    && h < top
                {
                    self.set_badness(Some(if h > 0 { 10000 } else { 0 }));
                    self.box_changed(n, BoxState::Unknown);
                    self.fetched.clear();
                    self.box_end(context, BoxState::VBox, [Dim::exact(0), Dim::exact(h), Dim::exact(0)]);
                    if let BoxContext::Set { register, .. } = context {
                        self.set_box_line(register, None);
                    }
                    return;
                }
                if let (BoxState::Unknown, Some(line), Some(h), Some(max)) = (state, line, to, max)
                    && real == Some(BoxState::VBox)
                    // The list splits, not its packing: a box packed to
                    // another height (`\box255`) splits alike.
                    && [dims[0], dims[2]] == line.map_or([Dim::exact(0); 2], |(w, _, d, ..)| [w, d].map(Dim::exact))
                {
                    let (w, d) = line.map_or((0, 0), |(w, _, d, ..)| (w, d));
                    let d = if d > max { max.max(0) } else { d };
                    // tex.web §§ 674, 676: a line with no glue, packed to `h`,
                    // is underfull or overfull past any stretch or shrink.
                    let x = line.map_or(0, |(_, natural, ..)| h - natural);
                    let badness = match x.signum() {
                        1 => 10000,
                        -1 => 1_000_000,
                        _ => 0,
                    };
                    self.set_badness(Some(badness));
                    self.box_changed(n, BoxState::Void);
                    self.fetched.clear();
                    self.box_end(context, BoxState::VBox, [Dim::exact(w.max(0)), Dim::exact(h), Dim::exact(d)]);
                    if let BoxContext::Set { register, .. } = context {
                        self.set_box_line(register, line);
                    }
                    return;
                }
                self.box_changed(n, BoxState::Unknown);
                if calm {
                    self.set_box_calm(n);
                }
                self.fetched.clear();
                // A void register splits off nothing and packs nothing (§ 977).
                if state == BoxState::Void {
                    return self.box_end(context, state, [Dim::ANY; 3]);
                }
                self.set_badness(None);
                // tex.web § 977: what is left keeps part of the material and
                // gains `\splittopskip` at its top, packed to its natural size.
                let top = self.glue_parameter("splittopskip").map_or(Dim::ANY, |g| Dim::exact(g.width.max(0)));
                let left = dims[1].extended_by(dims[2]).extended_by(top);
                if !left.is_any() {
                    self.set_box_dims(n, [Dim::ANY, Dim::range(0, left.hi), Dim::ANY]);
                }
                // The part split off is packed to the height asked for, its
                // depth at most `\splitmaxdepth`.
                let ht = to.map_or(Dim::ANY, Dim::exact);
                let dp = max.map_or(Dim::ANY, |m| Dim::range(Dim::ANY.lo, m));
                let state = if real == Some(BoxState::VBox) { BoxState::VBox } else { state };
                self.box_end(context, state, [Dim::ANY, ht, dp]);
                // § 973: `vert_break` stops at the first forced break.
                return self.carry_last(context, ([Last::UNKNOWN; TAIL], true, 0));
            }
            BoxCmd::HBox => {
                // A box appended to a vertical list may take `\vadjust`
                // material with it.
                let code = match context {
                    BoxContext::Direct | BoxContext::Shift(_) => {
                        self.mode.test(Modes::ANY_VERTICAL).map(|v| if v { group::ADJUSTED_HBOX } else { group::HBOX })
                    }
                    _ => Some(group::HBOX),
                };
                (code, Modes::RESTRICTED_HORIZONTAL)
            }
            BoxCmd::VBox => (Some(group::VBOX), Modes::INTERNAL_VERTICAL),
            BoxCmd::VTop => (Some(group::VTOP), Modes::INTERNAL_VERTICAL),
            BoxCmd::VCenter => (Some(group::VCENTER), Modes::INTERNAL_VERTICAL),
        };
        let to = self.scan_spec();
        self.open_list(code, modes, 0, span);
        // An hbox's items: its badness sums them (§ 658), `\unhbox` puts them back (§ 1110).
        if modes == Modes::RESTRICTED_HORIZONTAL
            && let Some(n) = &mut *self.natural
        {
            n.para.items = Some(0);
        }
        let mut nest = self.env.nest().expect("the box's group is open");
        nest.to = to;
        // a box of a set width in the line: what a view sets as that wide (a `\numberline`)
        if matches!(context, BoxContext::Direct)
            && code == Some(group::HBOX)
            && let Packing::To(width) = to
            && let Some(width) = width.known()
        {
            crate::analysis::observe::align(self, crate::analysis::facts::Align::BoxTo(width));
        }
        match context {
            BoxContext::Set { register, global, within } => nest.target = Some((register, global, within)),
            BoxContext::Direct => nest.placed = true,
            BoxContext::Shift(shift) => {
                nest.placed = true;
                nest.shift = shift;
            }
            // tex.web § 1078: the leader box itself goes on no list, but
            // the list's packing counts its size (§§ 656, 671).
            BoxContext::Leaders => nest.part = LEADERS,
            BoxContext::Ship => nest.part = SHIPPED,
        }
        self.env.set_nest(nest);
        if modes == Modes::INTERNAL_VERTICAL {
            self.normal_paragraph(true);
            self.insert_every("everyvbox", span);
        } else {
            self.insert_every("everyhbox", span);
        }
    }
}

impl Machine<'_> {
    /// tex.web § 1075 `box_end` for a box that is already made: it goes
    /// into a register, onto the current list, or somewhere satex does not
    /// follow.
    fn box_end(&mut self, context: BoxContext, state: BoxState, dims: [Dim; 3]) {
        crate::analysis::observe::box_break(self);
        match context {
            BoxContext::Set { register, global, within } => {
                let ranges = std::mem::take(&mut self.fetched);
                self.set_box_chars(register, ranges, global);
                self.set_box(register, state, global, within);
                if state != BoxState::Unknown {
                    self.set_box_dims(register, dims);
                }
            }
            BoxContext::Direct => self.append_box(state, dims),
            BoxContext::Shift(shift) => {
                let dims = self.shifted(dims, shift);
                self.append_box(state, dims);
                // `\lastbox` takes the box back with its shift (§ 1081),
                // not at the size it gave the list.
                if let Some(n) = &mut *self.natural
                    && n.tail[0] == Last::Box
                {
                    n.tail[0] = Last::Other;
                }
            }
            BoxContext::Ship => {
                let ranges = std::mem::take(&mut self.fetched);
                self.place_chars(ranges, false);
                self.ship_pending();
            }
            BoxContext::Leaders => {
                self.fetched.clear();
                if state != BoxState::Void {
                    self.leader_size(dims.map(Some));
                }
            }
        }
    }

    /// tex.web §§ 656, 671: the box or rule of leaders makes a horizontal
    /// list as high and deep as it is, a vertical one as wide; a running
    /// length (`None`) does neither.
    fn leader_size(&mut self, [w, h, d]: [Option<Dim>; 3]) {
        let horizontal = self.list_kind();
        let Some(n) = &mut *self.natural else { return };
        match horizontal {
            Some(true) => {
                if let Some(h) = h {
                    n.height = n.height.max(h);
                }
                if let Some(d) = d {
                    n.depth = n.depth.max(d);
                }
            }
            Some(false) => {
                if let Some(w) = w {
                    n.wide = n.wide.max(w);
                }
            }
            None => {}
        }
    }

    /// tex.web § 653 and § 670: a shifted box raises the height and lowers
    /// the depth of a horizontal list, and widens a vertical one. In a
    /// formula it is packed alone (§ 720 `clean_box`, § 653).
    fn shifted(&self, [w, h, d]: [Dim; 3], shift: Dim) -> [Dim; 3] {
        let (hs, ds) = (h.reduced_by(shift), d.extended_by(shift));
        match self.list_kind() {
            Some(true) => [w, hs, ds],
            _ if !self.mode.is_empty() && self.mode.within(Modes::ANY_MATH) => {
                [w, hs.at_least_zero(), ds.at_least_zero()]
            }
            _ => [w.extended_by(shift), h, d],
        }
    }

    /// A box register's contents appended to the current list. A void
    /// register appends nothing (tex.web § 1076).
    pub(crate) fn append_box(&mut self, state: BoxState, dims: [Dim; 3]) {
        let ranges = std::mem::take(&mut self.fetched);
        crate::analysis::observe::background(self, &ranges, dims[0]);
        self.place_chars(ranges, self.mode.within(Modes::INTERNAL_VERTICAL.union(Modes::RESTRICTED_HORIZONTAL)));
        crate::analysis::observe::box_break(self);
        // An hbox of known size, none of it above or below what an empty
        // horizontal list starts at, onto an empty horizontal list: the
        // list is that box, as `\lastbox` takes it back (§ 1080).
        let alone = state == BoxState::HBox
            && self.list_kind() == Some(true)
            && self.natural.is_some_and(|n| {
                n.tail[0] == Last::Empty && [n.along, n.height, n.depth].iter().all(|d| *d == Dim::exact(0))
            })
            && dims[0].known().is_some()
            && dims[1..].iter().all(|d| d.known().is_some_and(|v| v >= 0));
        let item = match state {
            BoxState::Void => return,
            BoxState::Unknown => Item::Unknown,
            _ => Item::Box(dims),
        };
        self.note_content(&item);
        self.append_item(item);
        self.box_tail(state);
        if alone && let Some(n) = &mut *self.natural {
            n.emptied();
            n.tail[0] = Last::Box;
            n.held = 1;
        }
    }

    /// The box just appended is the tail by its kind, which `\lastbox`
    /// takes back (tex.web § 1080); a box in a formula is a noad.
    fn box_tail(&mut self, kind: BoxState) {
        let math = self.mode.meets(Modes::ANY_MATH);
        if let Some(n) = &mut *self.natural
            && n.tail[0] == Last::Other
            && !math
        {
            n.tail[0] = match kind {
                BoxState::HBox => Last::HBox(None),
                BoxState::VBox => Last::VBox,
                _ => Last::Other,
            };
        }
    }

    /// A box or rule may have reached the main vertical list, unless the
    /// mode says it certainly went into a box of its own (tex.web § 1000).
    /// Past this point the page dimensions are the page builder's, not read
    /// as an empty page's, since satex does not run the page builder.
    /// §§ 987, 1000: material on the page freezes its goal; an output
    /// routine's list is not the page.
    fn freeze_page(&mut self) {
        if !self.output_active() {
            self.set_engine("page.built", Value::Int(1), true);
        }
    }

    pub(crate) fn touch_page(&mut self) {
        // A paragraph's material goes to the list the paragraph is on
        // (tex.web § 1096): in a vbox, never to the page.
        let outer = Modes::HORIZONTAL.union(Modes::DISPLAY_MATH);
        if self.mode.meets(Modes::VERTICAL) || self.mode.meets(outer) && self.list.meets(Modes::VERTICAL) {
            self.page_so_far_moved(!self.page_touched);
            // §§ 987, 1076: a box certainly on the main vertical list goes
            // to the page, which freezes its dimensions.
            if self.mode == Modes::VERTICAL {
                self.freeze_page();
                self.set_engine("page.rule", Value::Int(0), true);
            }
            self.page_touched = true;
            self.page_grew = true;
            self.set_badness(None);
        }
    }

    /// tex.web § 1245 `alter_page_so_far`: what was assigned to a page
    /// dimension since the page builder last set it; global, as the array is.
    pub(crate) fn page_assigned(&mut self, named: Sym) -> Option<Value> {
        let sym = self.engine_sym(&format!("page.set.{}", self.name(named)));
        self.env.get(sym).map(|_| self.env.value(sym))
    }

    /// tex.web §§ 987, 994: the page builder sets the page dimensions: anew
    /// where it starts a page (`fresh`), else by what it moves.
    fn page_so_far_moved(&mut self, fresh: bool) {
        if self.engine_slot_int("page", "page.set") == Some(0) {
            return;
        }
        for name in crate::engine::builtins::PAGE_SO_FAR.split_whitespace() {
            let sym = self.engine_sym_fmt(format_args!("page.set.{name}"));
            match self.env.value(sym) {
                _ if fresh => self.env.set_value(sym, Value::Int(0), true),
                Value::Int(_) => {}
                _ => self.env.set_value(sym, Value::Unknown, true),
            }
        }
        if fresh {
            self.set_engine("page.set", Value::Int(0), true);
        }
    }

    /// etex.ch `\savingvdiscards`: an item the page builder discards
    /// (`None`: not known which) is kept for `\pagediscards`.
    fn save_discard(&mut self, k: Option<crate::engine::linebreak::Kp>) {
        let saved = match self.int_parameter("savingvdiscards") {
            Some(..=0) => return,
            Some(_) => self
                .list_slot("disc.page")
                .zip(k)
                .map(|((items, texts), k)| ([&items[..], &[k]].concat().into(), texts)),
            None => None,
        };
        self.set_list_slot("disc.page", saved);
    }

    /// tex.web §§ 994, 1000, 1056: glue, kerns and rules wait on the
    /// contribution list until the page builder runs, which it does right
    /// after a box or a penalty: `page.wait` keeps the page's length before
    /// the first that waits (`0`: none waits).
    fn contribute(&mut self, item: &Item) {
        let waits = matches!(item, Item::Glue(..) | Item::Kern(_) | Item::Rule { .. });
        let wait = match (self.mode == Modes::VERTICAL, item) {
            (_, Item::Penalty(_) | Item::Zero | Item::Mark(_) | Item::Node(_)) | (false, Item::Rule { .. }) => return,
            (true, _) if waits && (self.page_empty() || self.page_wait() != Some(None)) => return,
            (true, _) if waits => self.page_length().value(),
            (true, _) => Value::Int(0),
            (false, _) => Value::Unknown,
        };
        self.set_engine("page.wait", wait, true);
    }

    /// The page's length before the glue and kerns that wait (`Some(None)`:
    /// none waits, `None`: not known).
    pub(crate) fn page_wait(&mut self) -> Option<Option<Dim>> {
        let sym = self.engine_sym("page.wait");
        match self.env.get(sym).map(|_| self.env.value(sym)) {
            None | Some(Value::Int(0)) => Some(None),
            Some(v) => match v.num() {
                Some((crate::engine::value::Quantity::Dimen, n)) => Some(Some(Dim::range(n.lo, n.hi))),
                _ => None,
            },
        }
    }

    /// tex.web §§ 994, 1056: a rule on the main vertical list waits on the
    /// contribution list, which the page builder empties at its next run
    /// (after a box, a penalty, `\par`, a paragraph begun): only then are
    /// the page's dimensions frozen.
    pub(crate) fn take_contributions(&mut self) {
        if self.engine_slot_int("page", "page.rule") != Some(0) {
            self.touch_page();
        }
    }

    /// tex.web §§ 1005, 1012-1025: a forced break on the main vertical list
    /// ejects a page that holds a box: `\box255` gets the page (its size
    /// unknown here), `\outputpenalty` the penalty, and `\output` runs in
    /// a group of its own in internal vertical mode. Without an output
    /// routine the page is shipped out (§ 1023).
    pub(crate) fn fire_up(&mut self, penalty: i64, before: [Last; TAIL], span: Span) {
        if !self.page_touched || self.output_active() {
            return;
        }
        // what filled before this break, while pages break only where forced
        if self.cfg.analysis.assume_forced_page_breaks {
            crate::analysis::observe::page_fill(self);
        }
        self.page_touched = false;
        self.pages += 1;
        // §§ 1012-1014: the page's marks, those of earlier pages kept apart.
        // A forced break takes the whole list; past any other, it is lost.
        let page = match &mut *self.natural {
            Some(n) if self.mode == Modes::VERTICAL => {
                std::mem::replace(&mut n.para.items, (penalty <= -10000).then_some(0))
            }
            _ => None,
        };
        let hist = match (self.list_slot("marks.hist"), self.list_slot("marks.page")) {
            (Some((h, ht)), Some((p, pt))) if h.len() < self.cfg.limits.paragraph_items => {
                use crate::engine::linebreak::Kp;
                let marks = p.iter().filter_map(|k| match *k {
                    Kp::Mark(c, t) => Some(Kp::Mark(c, t + ht.len() as u32)),
                    _ => None,
                });
                Some((h.iter().copied().chain(marks).collect(), ht.iter().chain(pt.iter()).cloned().collect()))
            }
            _ => None,
        };
        self.set_list_slot("marks.hist", hist);
        let page = page.filter(|_| penalty <= -10000).map(|id| self.vlist_of(id));
        let page_list = page.clone();
        self.set_list_slot("marks.page", page);
        // § 1017: `\box255` is as wide as the widest item up to the break:
        // all of the page at a forced break, else at most that.
        let wide = match &mut *self.natural {
            Some(n) if self.mode == Modes::VERTICAL => std::mem::replace(&mut n.wide, Dim::exact(0)),
            _ => Dim::ANY,
        };
        let width = if penalty <= -10000 { wide } else { Dim::exact(0).join(wide) };
        // At a forced break the page holds all of the list (its top
        // discards are not counted, § 1000) and `\topskip` glue (§ 1001),
        // which the length holds once its first box is followed.
        let main = self.natural.filter(|_| self.mode == Modes::VERTICAL);
        let top = match main.and_then(|n| n.first) {
            Some(_) => Dim::exact(0),
            None => self.glue_parameter("topskip").map_or(Dim::ANY, |g| Dim::range(0, g.width.max(0))),
        };
        let along = self.page_length();
        let natural = along.extended_by(top);
        // The next page starts empty. Past a break at glue, what followed
        // it is not followed.
        self.set_page_length(Dim::exact(0));
        if let Some(n) = self.natural.as_mut().filter(|_| main.is_some()) {
            n.first = None;
        }
        self.set_engine("page.wait", Value::Int(0), true);
        self.set_engine("page.built", Value::Int(0), true);
        self.set_engine("page.inserts", Value::Int(0), true);
        let sym = self.intern("outputpenalty");
        self.env.set_value(sym, Value::Int(penalty), true);
        self.set_box(Some(255), BoxState::VBox, true, None);
        // § 1017: packed to the page goal, its depth at most `\maxdepth`.
        let dimen = |m: &mut Self, name: &str| {
            let sym = m.intern(name);
            match m.env.value(sym) {
                Value::Dimen(d) => Some(d),
                _ => None,
            }
        };
        let height = dimen(self, "vsize").map_or(Dim::ANY, Dim::exact);
        // § 669: the page's depth, at most `\maxdepth`.
        let depth = match dimen(self, "maxdepth") {
            Some(max) if !self.main_depth.is_any() => {
                Dim::range(self.main_depth.lo.min(max), self.main_depth.hi.min(max))
            }
            Some(max) => Dim::range(0, max.max(0)),
            None => Dim::ANY,
        };
        self.set_box_dims(Some(255), [width.at_least_zero(), height, depth]);
        if penalty <= -10000 {
            self.set_box_natural(Some(255), Dim::range(0, natural.hi.max(0)), [natural, self.main_depth]);
            let list = page_list.and_then(|list| self.page_box_list(list, penalty, [natural, self.main_depth]));
            self.set_box_slot(Some(255), "vl", crate::engine::linebreak::list_value(list));
        }
        // § 1005: the page ends at its first forced break.
        self.set_box_calm(Some(255));
        // § 1017: the page runs up to the break, which stays behind: its
        // last item is what preceded the penalty.
        self.set_box_last(Some(255), before[0]);
        // What lies under an earlier forced break went with that break's page (§ 1005).
        let mut tail = before;
        let cut = tail.iter().position(|l| matches!(l, Last::Penalty(p) if *p <= -10000)).unwrap_or(TAIL);
        tail[cut..].fill(Last::UNKNOWN);
        self.set_box_under(Some(255), tail);
        let lead = self.engine_sym("page.lead");
        let lead = self.env.value(lead);
        self.set_box_slot(Some(255), "lead", lead);
        self.set_engine("page.lead", Value::Int(0), true);
        self.set_engine("page.mark", Value::Int(0), true);
        match self.every("output") {
            Some(tokens) if !tokens.is_empty() => {
                // § 1024: one more output since the last `\shipout`, not counted: under
                // `\maxdeadcycles`, past which TeX stops ("Output loop").
                let most = self.int_parameter("maxdeadcycles").map_or(crate::engine::value::WORD_MAX, |m| m.max(1));
                let dead =
                    Value::from_num(crate::engine::value::Quantity::Int, crate::engine::value::Num::range(1, most));
                let sym = self.intern("deadcycles");
                self.env.set_value(sym, dead, true);
                let output = self.intern("output");
                self.push_inserted(output, tokens, span);
                self.open_list(Some(group::OUTPUT), Modes::INTERNAL_VERTICAL, 0, span);
            }
            // § 1023: no output routine ships the page.
            Some(_) => {
                self.ship_pending();
                self.set_box(Some(255), BoxState::Void, true, None);
                self.set_list_slot("disc.page", None);
            }
            None => {
                self.ship_pending();
                self.diagnose(
                    Severity::Imprecision,
                    "unknown-token-list",
                    span,
                    "\\output is unknown here, and what it holds was not run".into(),
                )
            }
        }
    }

    /// tex.web § 1026: the list an output routine leaves goes before the contributions, and
    /// the page builder goes on over it (§§ 1000, 1005): glue, kerns and penalties on an
    /// empty page are dropped, and a forced penalty on a page that holds a box fires the
    /// routine again. What follows that penalty waits in `output.back` for the routine's end.
    fn page_resumes(&mut self, (items, texts): crate::engine::linebreak::VList, span: Span) {
        use crate::engine::linebreak::{Kp, vpack};
        let holds = |m: &mut Self, part: &mut Vec<Kp>| {
            let [_, x, d] = vpack(part, crate::engine::value::MAX_DIMEN);
            // the depth of its last box counts once something follows
            m.set_page_length(m.page_length().extended_by(Dim::range(x.min(x + d), x.max(x + d))));
            part.clear();
        };
        let mut part = Vec::new();
        for (i, k) in items.iter().enumerate() {
            match *k {
                Kp::Glue { .. } | Kp::Kern { .. } | Kp::Penalty(_) if !self.page_touched => {}
                Kp::Penalty(p @ ..=-10000) => {
                    holds(self, &mut part);
                    self.fire_up(p, [Last::UNKNOWN; TAIL], span);
                    if self.output_active() {
                        return self.set_list_slot("output.back", Some((items[i + 1..].into(), texts)));
                    }
                }
                k => {
                    self.page_touched |= matches!(k, Kp::Box { .. });
                    part.push(k);
                }
            }
        }
        holds(self, &mut part);
        self.set_list_slot("output.back", Some(Default::default()));
    }

    /// The list of `\box255` at a forced break (tex.web § 1017), from the page's record: without
    /// the break's penalty, which stays behind, and with the `\topskip` glue § 1001 puts
    /// before the first box or rule. `None` where it does not add up to the page's `size`.
    fn page_box_list(
        &mut self,
        (items, texts): crate::engine::linebreak::VList,
        penalty: i64,
        size: [Dim; 2],
    ) -> Option<crate::engine::linebreak::VList> {
        use crate::engine::linebreak::{Kp, vpack};
        let (&Kp::Penalty(p), items) = items.split_last()? else { return None };
        let top = self.glue_parameter("topskip")?;
        let mut list = items.to_vec();
        if let Some((at, h)) = items.iter().enumerate().find_map(|(i, k)| match k {
            Kp::Box { h, .. } => Some((i, *h)),
            _ => None,
        }) {
            list.insert(at, Kp::glue(crate::engine::value::Glue { width: (top.width - h).max(0), ..top }));
        }
        let [_, x, d] = vpack(&list, crate::engine::value::MAX_DIMEN);
        (p == penalty && size.map(|v| v.known()) == [Some(x), Some(d)]).then(|| (list.into(), texts))
    }

    /// tex.web § 994 `build_page` where the page may have filled: material
    /// reached it since the last look, and its height against `\vsize` is
    /// not known. One path fires the output routine (§ 1005, a break at
    /// glue: `\outputpenalty` 10000), the other goes on; they join where
    /// they meet again.
    pub(crate) fn build_page(&mut self, span: Span) {
        self.set_engine("page.wait", Value::Int(0), true);
        self.take_contributions();
        self.page_so_far_moved(false);
        if self.cfg.analysis.assume_forced_page_breaks {
            crate::analysis::observe::page_fill(self);
            return;
        }
        if !std::mem::take(&mut self.page_grew) || self.output_active() || !self.page_touched {
            return;
        }
        // § 1008: the page fills only past its goal, `\vsize` without inserts.
        let vsize = self.intern("vsize");
        if let Value::Dimen(goal) = self.env.value(vsize)
            && self.page_length().hi <= goal
        {
            return;
        }
        if !self.every("output").is_some_and(|t| !t.is_empty()) {
            return;
        }
        let by = self.intern("output");
        self.split(by, span, 2, |m, arm| {
            if arm == 0 {
                // The break is at glue before it, somewhere: the page's
                // last item is not known.
                // What lies under the list's last item may go with the page.
                if let Some(n) = &mut *m.natural {
                    n.tail[1..].fill(Last::UNKNOWN);
                }
                m.fire_up(10000, [Last::UNKNOWN; TAIL], span);
            }
            true
        });
    }

    /// How much the page holds: the main vertical list's length, kept in
    /// `para` while a paragraph begun on it is open.
    pub(crate) fn page_length(&self) -> Dim {
        match *self.natural {
            Some(n) if self.mode == Modes::VERTICAL => n.along,
            Some(n) => n.para.along,
            None => Dim::ANY,
        }
    }

    fn set_page_length(&mut self, length: Dim) {
        let vertical = self.mode == Modes::VERTICAL;
        if let Some(n) = &mut *self.natural {
            match vertical {
                true => n.along = length,
                false => n.para.along = length,
            }
        }
    }

    /// Whether the page builder has certainly not frozen the page
    /// dimensions yet (tex.web § 986).
    pub(crate) fn page_empty(&self) -> bool {
        !self.page_touched
    }

    /// The `\topskip` width (tex.web § 1001).
    fn topskip(&mut self) -> Dim {
        self.glue_parameter("topskip").map_or(Dim::ANY, |g| Dim::exact(g.width))
    }

    /// Which list is being built: `Some(true)` horizontal, `Some(false)` a
    /// vertical list of its own. `None` for the main vertical list (whose
    /// tail the page builder may take away, tex.web § 1000), for math, and
    /// where the mode is not known.
    pub(crate) fn list_kind(&self) -> Option<bool> {
        if self.mode.is_empty() {
            None
        } else if self.mode.within(Modes::ANY_HORIZONTAL) {
            Some(true)
        } else if self.mode == Modes::INTERNAL_VERTICAL {
            Some(false)
        } else {
            None
        }
    }

    /// What item `item` is to the recorded list (`None`: not recorded,
    /// `Some(None)`: not known).
    fn kp_of(&self, item: &Item, horizontal: bool) -> Option<Option<crate::engine::linebreak::Kp>> {
        use crate::engine::linebreak::Kp;
        let known = |d: Option<Option<Scaled>>| d.flatten();
        match *item {
            Item::Penalty(Some(..=-10000)) if self.mode == Modes::HORIZONTAL => None,
            Item::Penalty(Some(p)) => Some(Some(Kp::Penalty(p))),
            Item::Glue(_, Some(g)) => Some(g.glue().map(Kp::glue)),
            Item::Kern(Some(w)) => Some(Some(Kp::Kern { w, explicit: true })),
            // § 866: a math node breaks as an explicit kern does.
            Item::Node(10) => Some(Some(Kp::Kern { w: 0, explicit: true })),
            Item::Node(_) => Some(Some(Kp::Whatsit)),
            Item::Mark(k) if !horizontal => Some(k),
            Item::Box(b) => Some(b.map(|x| x.known()).iter().copied().collect::<Option<Vec<_>>>().map(|b| Kp::Box {
                w: b[0],
                h: b[1],
                d: b[2],
                chr: None,
                lig: 0,
            })),
            // § 668: a running width adds nothing to a vertical list.
            Item::Rule { width, height, depth } => {
                let width = if horizontal { known(width) } else { width.unwrap_or(Some(0)) };
                Some(width.zip(known(height)).zip(known(depth)).map(|((w, h), d)| Kp::Box {
                    w,
                    h,
                    d,
                    chr: None,
                    lig: 0,
                }))
            }
            _ => Some(None),
        }
    }

    /// Material follows the open spaces' glue: they show.
    fn spaces_followed(&mut self) {
        let spans = std::mem::take(&mut self.open_spaces);
        self.out.facts.kept_spaces.extend(spans);
        self.taken_space = None;
    }

    /// An item goes onto the current list: its natural size grows by it
    /// (tex.web §§ 651-656 `hpack`, 669-670 `vpack`).
    pub(crate) fn append_item(&mut self, item: Item) {
        // § 796: a cell's marks and insertions move out after its row.
        if matches!(item, Item::Mark(_) | Item::Node(4 | 6) | Item::Unknown)
            && self.env.in_alignment()
            && self.tpl_int("incell") == 1
        {
            self.tpl_set("moved", Value::Int(1));
        }
        match item {
            Item::Rule { .. } | Item::Box(_) | Item::Unknown => self.spaces_followed(),
            Item::Glue(..) => self.open_spaces.extend(self.taken_space.take()),
            _ => {}
        }
        let fresh = self.page_empty();
        // right after a paragraph on the page's list: marks and writes may come between, no space
        if self.mode.meets(Modes::ANY_VERTICAL) && matches!(item, Item::Glue(..) | Item::Kern(_)) {
            self.par_kept = false;
        }
        if matches!(item, Item::Penalty(Some(10000..))) && self.mode == Modes::VERTICAL && self.par_kept {
            let text = &mut self.out.facts.text;
            let at = text.at.len() as u32;
            if text.pars.last() == Some(&at) && text.kept.last() != Some(&at) {
                text.kept.push(at);
            }
        }
        // A penalty in a horizontal list breaks a line, not the list (§ 1103).
        let forced = matches!(item, Item::Penalty(p) if p.is_none_or(|p| p <= -10000));
        if matches!(item, Item::Unknown) || forced && self.mode.meets(Modes::ANY_VERTICAL) {
            self.material |= BREAKS;
        }
        self.material |=
            if matches!(item, Item::Box(_) | Item::Rule { .. } | Item::Unknown) { MATERIAL | BOXED } else { MATERIAL };
        if self.mode.meets(Modes::VERTICAL) {
            self.page_so_far_moved(false);
            self.contribute(&item);
            self.main_tail = match (self.mode == Modes::VERTICAL, &item) {
                (false, _) | (_, Item::Unknown | Item::Glue(_, None)) => Last::UNKNOWN,
                (_, Item::Glue(w, spec)) => Last::Glue(*w, *spec, false),
                (_, Item::Kern(Some(k))) => Last::Kern(*k),
                (_, Item::Penalty(Some(p))) => Last::Penalty(*p),
                (_, Item::Kern(None) | Item::Penalty(None)) => Last::UNKNOWN,
                _ => Last::Other,
            };
            // § 669: a box sets the depth, glue and kerns clear it.
            self.main_depth = match (self.mode == Modes::VERTICAL, &item) {
                (false, _) | (_, Item::Unknown) => Dim::ANY,
                (_, Item::Box([_, _, d])) => *d,
                (_, Item::Rule { depth: Some(Some(d)), .. }) => Dim::exact(*d),
                (_, Item::Rule { .. }) => Dim::ANY,
                (_, Item::Glue(..) | Item::Kern(_)) => Dim::exact(0),
                (_, Item::Penalty(_) | Item::Zero | Item::Mark(_) | Item::Node(_)) => self.main_depth,
            };
        }
        // tex.web § 1001: the first box on the page gets `\topskip` glue,
        // a legal break when a whatsit precedes it (§ 973).
        if self.mode == Modes::VERTICAL && self.page_empty() {
            match item {
                Item::Node(_) => self.set_engine("page.mark", Value::Int(1), true),
                Item::Box([_, h, _]) => {
                    let top = self.glue_parameter("topskip").filter(|g| g.shrink.amount == 0);
                    let lead = match (self.engine_slot_int("page", "page.mark"), h.known(), top) {
                        (Some(1), Some(h), Some(g)) => Value::Dimen(g.width.max(h)),
                        _ => Value::Int(0),
                    };
                    self.set_engine("page.lead", lead, true);
                }
                _ => {}
            }
        }
        // tex.web §§ 987, 1000: the page builder freezes the page dimensions
        // when a box or rule reaches the main vertical list, not for glue,
        // kerns, penalties, marks or whatsits, and never for a box's contents.
        match item {
            Item::Rule { .. } if self.mode == Modes::VERTICAL => self.set_engine("page.rule", Value::Int(1), true),
            Item::Box(_) | Item::Rule { .. } | Item::Unknown => self.touch_page(),
            _ => {}
        }
        self.end_word();
        let Some(mut n) = *self.natural else { return };
        n.para.moved |= matches!(item, Item::Zero | Item::Mark(_) | Item::Node(4 | 6) | Item::Unknown)
            && !self.mode.within(Modes::ANY_VERTICAL);
        // A whatsit in inline math has no size (tex.web § 730).
        if matches!(item, Item::Zero | Item::Mark(_) | Item::Node(_)) && self.mode.within(Modes::ANY_MATH) {
            // It is the math list's tail all the same (tex.web § 1105 sees it).
            match item {
                Item::Node(t) => n.pushed(Last::Node(t)),
                _ => n.perhaps(Last::Other),
            }
            *self.natural = Some(n);
            return;
        }
        n.scripted = None;
        // A penalty in inline math is no atom and has no size (tex.web § 730);
        // below 10000 it is a breakpoint of the formula.
        if let (Item::Penalty(p), true, None) = (&item, self.mode.within(Modes::ANY_MATH), &n.script) {
            n.math_breaks = match p {
                Some(10000..) => n.math_breaks,
                Some(0..) => n.math_breaks.saturating_add(1),
                _ => u32::MAX,
            };
            n.pushed(p.map_or(Last::UNKNOWN, Last::Penalty));
            *self.natural = Some(n);
            return;
        }
        // A box in inline math is an ordinary atom (tex.web §§ 1076, 736):
        // the character before it takes its italic correction (§ 755), and
        // two ordinary atoms have no space between them (§ 764).
        if let (Item::Box([w, h, d]), true) = (&item, self.mode.within(Modes::ANY_MATH)) {
            n.math_box = (h.lo == h.hi && d.lo == d.hi).then_some(Nucleus::plain(h.lo, d.lo));
            self.next_atom(&mut n);
            n.along = n.along.extended_by(*w);
            (n.height, n.depth) = (n.height.max(*h), n.depth.max(*d));
            *self.natural = Some(n);
            return;
        }
        // Glue or a kern in inline math is no atom: the spacing between
        // atoms passes over it (tex.web § 761), and the character before it
        // takes its italic correction (§§ 752, 755).
        if let (Item::Glue(..) | Item::Kern(_), true) = (&item, self.mode.within(Modes::ANY_MATH))
            && n.script.is_none()
        {
            n.math_box = None;
            if let Item::Glue(_, spec) = item {
                let spec = spec.and_then(|g| g.glue());
                n.math_breaks = Self::more_breaks(n.math_breaks, spec.map(|g| (g.stretch.amount, g.shrink.amount)));
            }
            let w = match item {
                Item::Glue(w, _) => w,
                Item::Kern(w) => w.map_or(Dim::ANY, Dim::exact),
                _ => unreachable!("matched above"),
            };
            let italic = self.prev_italic(n.math_prev);
            n.along = n.along.extended_by(italic).extended_by(w);
            n.math_prev = None;
            // The glue's specification is not kept: `\mskip` is in math
            // units, which `\lastskip` reports as such (tex.web § 424).
            n.pushed(match (&item, w.known()) {
                (Item::Glue(..), _) => Last::Glue(w, None, false),
                (Item::Kern(_), Some(w)) => Last::Kern(w),
                _ => Last::UNKNOWN,
            });
            *self.natural = Some(n);
            return;
        }
        // The main vertical list is the page's: tracked as a vertical list,
        // and glue, kerns and penalties are discarded while the page is
        // empty (tex.web § 1000).
        let horizontal = match self.list_kind() {
            Some(h) => h,
            None if self.mode == Modes::VERTICAL => {
                if self.page_empty() && matches!(item, Item::Glue(..) | Item::Kern(_) | Item::Penalty(_)) {
                    return self.save_discard(self.kp_of(&item, false).flatten());
                }
                // The page's first box: the interline glue before it is
                // discarded too, no depth precedes it, and it takes
                // `\topskip` glue (§ 1001).
                if fresh && matches!(item, Item::Box(_) | Item::Rule { .. }) {
                    (n.depth, n.prev_depth, n.first) = (Dim::exact(0), None, None);
                    n.para.top = Some(self.topskip());
                }
                false
            }
            None => {
                *self.natural = None;
                return;
            }
        };
        let skips = self.interline();
        if n.para.items.is_some() {
            use crate::engine::linebreak::Kp;
            // § 679: interline glue above a box on a vertical list.
            if let (false, Item::Box([_, h, _]), Some(d)) = (horizontal, &item, n.prev_depth) {
                match self.interline_spec(d, *h) {
                    Some(g) => self.kp_push(&mut n.para.items, Kp::glue(g)),
                    None => n.para.items = None,
                }
            }
            let k = self.kp_of(&item, horizontal);
            match k {
                Some(Some(k)) => self.kp_push(&mut n.para.items, k),
                Some(None) => n.para.items = None,
                None => {}
            }
        }
        // tex.web § 463: a running length is `null_flag`, which neither
        // maximum in § 651 nor § 668 ever takes.
        // tex.web § 1096: glue, a kern, a penalty or a whatsit makes the
        // paragraph not null.
        if horizontal && matches!(item, Item::Glue(..) | Item::Kern(_) | Item::Penalty(_) | Item::Node(_)) {
            n.prior = false;
        }
        let rule = |d: Option<Option<Scaled>>| match d {
            None => None,
            Some(Some(v)) => Some(Dim::exact(v)),
            Some(None) => Some(Dim::ANY),
        };
        match item {
            // Nothing, or a whatsit: the tail is the new item or the one
            // that was there, so a last glue, kern or penalty is in doubt.
            Item::Zero | Item::Mark(_) => {
                // A mark or insertion would end the discarding (tex.web § 879).
                n.para.awkward |= n.para.fresh;
                n.para.fresh = false;
                n.perhaps(Last::Other)
            }
            Item::Node(t) => {
                n.para.fresh = false;
                n.pushed(Last::Node(t))
            }
            Item::Penalty(p) => {
                // tex.web § 859: a negative penalty may make a break pay.
                if p.is_none_or(|p| p > -10000 && p < 10000) {
                    n.para.breakpoints = n.para.breakpoints.saturating_add(1);
                    n.para.awkward |= p.is_none_or(|p| p < 0);
                }
                // tex.web § 851: a penalty of -10000 or less forces a line
                // break.
                if let Some(p) = p.filter(|p| *p <= -10000 && self.mode == Modes::INTERNAL_VERTICAL) {
                    n.force(
                        i32::try_from(p).unwrap_or(i32::MIN),
                        matches!(n.tail[0], Last::Box | Last::Other | Last::HBox(_) | Last::VBox | Last::Node(RULE)),
                    );
                }
                match p {
                    Some(p) if p <= -10000 && self.mode == Modes::HORIZONTAL => self.forced_break(&mut n),
                    _ if self.mode.meets(Modes::HORIZONTAL) && p.is_none_or(|p| p <= -10000) => {
                        n.along = Dim::ANY;
                        n.para.lost = true;
                    }
                    _ => {}
                }
                n.pushed(p.map_or(Last::UNKNOWN, Last::Penalty));
            }
            Item::Kern(k) => {
                let before = (n.along, n.depth, n.first);
                n.advance(horizontal, k.map_or(Dim::ANY, Dim::exact));
                n.pushed(k.map_or(Last::UNKNOWN, Last::Kern));
                if !horizontal {
                    n.undo[0] = Some((n.tail[0], [before, (n.along, n.depth, n.first)]));
                }
            }
            Item::Glue(w, spec) => {
                // tex.web § 868: glue is a legal breakpoint only after a
                // node that is not discardable, or after a kern.
                // Any glue lets the next word be hyphenated (§ 866).
                let after = !matches!(n.tail[0], Last::Glue(..) | Last::Penalty(_) | Last::Empty);
                if horizontal && !n.para.fresh {
                    if after {
                        n.para.breakpoints = n.para.breakpoints.saturating_add(1);
                    }
                    n.para.glued = true;
                    // tex.web § 859: negative infinite stretch may make a
                    // break pay; negative finite stretch, a line worse
                    // than `set_line` bounds it.
                    n.para.awkward |= spec.is_none_or(|g| g.stretch.lo < 0);
                }
                let before = (n.along, n.depth, n.first);
                n.advance(horizontal, w);
                n.pushed(Last::Glue(w, spec, false));
                if !horizontal {
                    n.undo[0] = Some((n.tail[0], [before, (n.along, n.depth, n.first)]));
                }
            }
            Item::Rule { width, height, depth } => {
                // tex.web § 1056: no interline glue before or after a rule.
                if !horizontal {
                    n.prev_depth = None;
                }
                n.boxed(horizontal, [rule(width), rule(height), rule(depth)], skips);
                n.solid = n.solid.saturating_add(1);
                if !horizontal {
                    n.prev_depth = None;
                }
                n.pushed(Last::Node(RULE));
            }
            Item::Box(dims) => {
                // tex.web § 679: interline glue comes before a box on a vertical list,
                // unless `\prevdepth` is `ignore_depth` or less.
                if let (false, Some(d)) = (horizontal, n.prev_depth) {
                    let spec = self.interline_spec(d, dims[1]);
                    let width = spec.map_or_else(|| n.interline_glue(dims[1], skips), |g| Dim::exact(g.width));
                    let glue = Last::Glue(width, spec.map(|g| GlueHull::exact(&g)), false);
                    if d.lo > crate::engine::builtins::IGNORE_DEPTH { n.pushed(glue) } else { n.perhaps(glue) }
                }
                n.boxed(horizontal, dims.map(Some), skips);
                n.pushed(Last::Other);
                n.solid = n.solid.saturating_add(1);
            }
            Item::Unknown => {
                n.widen(horizontal);
                n.para.breakpoints = u32::MAX;
                n.para.awkward = true;
                // Material satex did not follow may have set it.
                n.space_factor = None;
                n.tail = [Last::UNKNOWN; TAIL];
            }
        }
        *self.natural = Some(n);
    }

    /// The node that ends a formula, `w` wide (tex.web § 1196): a
    /// breakpoint where glue follows (§ 866), its width gone at a break
    /// (§ 881) and discarded after one (§ 879), as an explicit kern's. A
    /// formula that breaks at its own penalties (§ 761) or stretches
    /// (`breaks` of them at most) is not followed: its breakpoints are
    /// counted, and a penalty that may make a break pay makes the list
    /// awkward.
    fn math_off(&mut self, w: Dim, breaks: u32) {
        let Some(mut n) = *self.natural else { return };
        n.advance(true, w);
        let kern = w.known().filter(|_| breaks == 0);
        if let Some(w) = kern {
            self.kp_push(&mut n.para.items, crate::engine::linebreak::Kp::Kern { w, explicit: true });
        }
        *self.natural = Some(n);
        if breaks == 0 && kern.is_none() {
            self.unfollowed_breaks();
        } else if breaks > 0 {
            let pens = ["binoppenalty", "relpenalty"].map(|name| self.int_parameter(name));
            let odd = breaks == u32::MAX || pens.iter().any(|p| p.is_none_or(|p| p < 0));
            if let Some(n) = &mut *self.natural {
                n.para.breakpoints = n.para.breakpoints.saturating_add(breaks).saturating_add(2);
                n.para.awkward |= odd;
                n.para.items = None;
            }
        }
    }

    /// One more place a formula may break or stretch at, given the stretch
    /// and shrink of the glue there (`None`: not known): glue that is
    /// negative or unknown can be anywhere.
    fn more_breaks(count: u32, spec: Option<(Scaled, Scaled)>) -> u32 {
        match spec {
            Some((0, 0)) => count,
            Some((st, sh)) if st >= 0 && sh >= 0 => count.saturating_add(1),
            _ => u32::MAX,
        }
    }

    /// Material whose breakpoints and penalties are not followed went onto
    /// the line.
    fn unfollowed_breaks(&mut self) {
        if let Some(n) = &mut *self.natural {
            n.para.breakpoints = u32::MAX;
            n.para.awkward = true;
            n.para.items = None;
        }
    }

    /// tex.web § 1110 `unpackage`: the box's list goes onto the current
    /// one.  `hpack` (§ 649) takes the largest height and depth, which the
    /// box has whatever it was packed to; `vpack` (§ 668) the largest
    /// width.  The sum along the list is followed only for an hbox of
    /// boxes and rules packed naturally, recorded as its `first`, with
    /// `solid` of them: § 1110 moves `tail` to the list's last, so the
    /// tail is then known. Any other hbox adds its recorded sum along.
    fn unpackage(
        &mut self,
        state: BoxState,
        dims: [Dim; 3],
        first: Option<Dim>,
        solid: Option<u8>,
        list: Option<crate::engine::linebreak::VList>,
    ) {
        // § 1110 leaves the space factor as it was.
        let sf = self.natural.map(|n| n.space_factor);
        self.unpackage_items(state, dims, first, solid, list);
        if let (Some(n), Some(sf)) = (&mut *self.natural, sf) {
            n.space_factor = sf;
        }
    }

    fn unpackage_items(
        &mut self,
        state: BoxState,
        [w, h, d]: [Dim; 3],
        first: Option<Dim>,
        solid: Option<u8>,
        list: Option<crate::engine::linebreak::VList>,
    ) {
        crate::analysis::observe::box_break(self);
        match (state, self.list_kind()) {
            (BoxState::HBox, Some(true)) if let Some((along, k)) = first.zip(solid) => {
                if k == 0 {
                    return;
                }
                self.append_item(Item::Box([along, h, d]));
                if let Some(n) = &mut *self.natural {
                    for _ in 1..k {
                        n.pushed(Last::Other);
                    }
                    n.solid = n.solid.saturating_add(k - 1);
                }
                return;
            }
            // Any other hbox: its items keep their natural widths (§ 1110
            // moves the list, glue unset), so they add the sum along it
            // that was recorded when it was packed.
            (BoxState::HBox, Some(true)) => {
                self.end_word();
                if let Some(n) = &mut *self.natural {
                    n.para.moved = true;
                }
                let mut items = self.natural.and_then(|n| n.para.items);
                self.append_item(Item::Box([first.unwrap_or(Dim::ANY), h, d]));
                self.unfollowed_breaks();
                // The recorded items themselves: the line breaker breaks them as TeX does.
                match list {
                    Some((list, _)) => list.iter().for_each(|&k| self.kp_push(&mut items, k)),
                    None => items = None,
                }
                if let Some(n) = &mut *self.natural {
                    n.para.items = items;
                }
            }
            // A naturally packed list adds up to the box's height and
            // depth, and begins with its recorded first box. § 1110 puts no
            // interline glue above it and leaves `\prevdepth` as it was;
            // the record takes the list's recorded items.
            (BoxState::VBox, Some(false)) => {
                let size = if first.is_some() { [w, h, d] } else { [w, Dim::ANY, Dim::ANY] };
                let Some(before) = *self.natural else { return self.append_item(Item::Box(size)) };
                if let Some(n) = &mut *self.natural {
                    n.prev_depth = None;
                }
                self.append_item(Item::Box(size));
                // Its marks' texts are the list's own: not followed.
                let mut items = before.para.items;
                match list {
                    Some((list, _)) if !list.iter().any(|k| matches!(k, crate::engine::linebreak::Kp::Mark(..))) => {
                        list.iter().for_each(|&k| self.kp_push(&mut items, k))
                    }
                    _ => items = None,
                }
                if let Some(n) = &mut *self.natural {
                    if first.is_some() {
                        n.first = before.first.or(first);
                    }
                    n.prev_depth = before.prev_depth;
                    n.tail = [Last::UNKNOWN; TAIL];
                    n.para.items = items;
                }
                return;
            }
            _ => return self.append_item(Item::Unknown),
        }
        // What the list ends in is the box's.
        if let Some(n) = &mut *self.natural {
            n.tail = [Last::UNKNOWN; TAIL];
        }
    }

    /// Interword glue (tex.web §§ 1041-1044): `\spaceskip` or the font's
    /// space/stretch/shrink, scaled by the space factor unless it is 1000,
    /// and at 2000 or more `\xspaceskip` or that plus the font's extra space.
    /// A control space takes the first (§ 1045). Where the space factor is
    /// not known, the width is known only if both choices agree.
    pub(crate) fn space_glue(&mut self, control: bool) -> (Option<Scaled>, Option<crate::engine::value::Glue>) {
        use crate::engine::value::{Glue, Stretch};
        let factor = self.natural.and_then(|n| n.space_factor);
        let font = [2, 3, 4, 7].map(|k| self.current_font_dimen(k));
        let mut skip = |name: &str| {
            let sym = self.intern(name);
            match self.env.value(sym) {
                // A zero skip is `zero_glue` (§ 1229), which § 1041 passes over.
                Value::Glue(g) => Some((g != Glue::default()).then_some(g)),
                _ => None,
            }
        };
        let (Some(space_skip), Some(xspace_skip), [Some(space), Some(stretch), Some(shrink), Some(extra)]) =
            (skip("spaceskip"), skip("xspaceskip"), font)
        else {
            return (None, None);
        };
        let normal = space_skip.unwrap_or(Glue {
            width: space,
            stretch: Stretch { amount: stretch, order: 0 },
            shrink: Stretch { amount: shrink, order: 0 },
        });
        // Zero glue at every space factor (`\nullfont`, `\spaceskip0pt`).
        if normal == Glue::default() && extra == Scaled::default() && xspace_skip.is_none() {
            return (Some(normal.width), Some(normal));
        }
        let spaced = |sf: i64| if control { normal } else { interword(normal, xspace_skip, extra, sf) };
        match factor {
            Some(sf) => {
                let g = spaced(sf);
                (Some(g.width), Some(g))
            }
            None => {
                let wide = xspace_skip.map_or(normal.width + extra, |x| x.width);
                ((control || wide == normal.width).then_some(normal.width), control.then_some(normal))
            }
        }
    }

    /// What a primitive that may put an item on the current list does to its
    /// natural size before it is obeyed. Primitives that scan their size
    /// first (kerns, penalties, glue, rules, boxes) add it once they have.
    pub(crate) fn natural_before(&mut self, p: Primitive, by: Sym, at: Span) {
        use crate::engine::builtins::{PdfOp, Syntax, Typeset};
        // tex.web § 1113 `append_italic_correction`: `\/` is a kern, not
        // nothing, so it may not be passed over as a zero-size command.
        if p == Primitive::Command(Syntax::Nothing) {
            let name = self.name(self.env.identity(by));
            let (cr, crcr, span, omit) = (name == "cr", name == "crcr", name == "span", name == "omit");
            if name == "/" {
                return self.italic_correction();
            }
            if (cr || crcr || span) && self.template_cell_end(Token::new(Tok::Cs(by), at), span) {
                return;
            }
            if (cr || crcr) && self.align_cr(crcr, at) {
                self.template_row_start();
                return;
            }
            if span {
                self.align_cell(true);
                self.template_next_cell(true, at);
            }
            // tex.web §§ 1126, 1129: an `\omit` a cell's start did not take
            // (§ 788) is misplaced, where satex ran the cell's template.
            if omit && (!self.env.in_alignment() || self.templated() && !self.may_peek()) {
                let msg = "Misplaced \\omit".into();
                return self.diagnose(Severity::Warning, "illegal-in-mode", at, msg);
            }
        }
        // `\pdfrefximage` adds its box once its number is read, and so do
        // `\mathchar` and `\delimiter` their atom in inline math.
        if p == Primitive::Command(Syntax::Number)
            && (matches!(self.name(self.env.identity(by)), "pdfrefximage" | "mathaccent")
                || self.math_char_command(by).is_some())
        {
            return;
        }
        let item = match p {
            Primitive::Mode(
                ModeCmd::Horizontal(_)
                | ModeCmd::Vertical(_)
                | ModeCmd::Box(_)
                | ModeCmd::Shift { .. }
                | ModeCmd::Leaders
                | ModeCmd::ShipOut
                | ModeCmd::Insert { .. }
                | ModeCmd::StartPar { .. }
                | ModeCmd::QuitVMode
                | ModeCmd::MathStyle(_)
                | ModeCmd::MathChoice
                | ModeCmd::EqNo
                | ModeCmd::LeftRight { .. },
            )
            | Primitive::Typeset(Typeset::Number | Typeset::Dimen | Typeset::Glue)
            | Primitive::Accent => return,
            // tex.web § 785: its material goes between the rows.
            Primitive::Mode(ModeCmd::NoAlign) if self.between_rows() => return,
            // These can't be `\immediate`, so they always add a whatsit.
            Primitive::Pdf(PdfOp::Literal | PdfOp::Special)
            | Primitive::Command(Syntax::PdfColorStack | Syntax::PdfStartLink | Syntax::Whatsit) => Item::Node(9),
            // tex.web §§ 732, 1171: `\nonscript` is glue of no size in math,
            // which cancels the next glue in script styles; elsewhere it is
            // "Missing $" (§ 1046).
            Primitive::Command(Syntax::NonScript) if self.math_followed() && self.math_size() == 0 => {
                Item::glue(Some(0), Some(Default::default()))
            }
            Primitive::Command(Syntax::NonScript) => Item::Unknown,
            Primitive::Command(Syntax::SetLanguage) if self.mode.within(Modes::ANY_HORIZONTAL) => Item::Node(9),
            Primitive::Command(Syntax::SetLanguage) if !self.mode.meets(Modes::ANY_HORIZONTAL) => return,
            _ if self.appends_nothing(p) => return,
            // otherwise a file operation is a whatsit (tex.web §§ 1350-1352)
            Primitive::Write | Primitive::Command(Syntax::OpenOut | Syntax::CloseOut) => Item::Node(9),
            // LuaTeX's `\pdfextension` (literal, colorstack, obj, …) adds a whatsit or nothing
            // (LuaTeX manual, "PDF extensions"): no size either way.
            Primitive::Pdf(PdfOp::Object | PdfOp::Resources | PdfOp::Extension) => Item::Zero,
            // What a command appends has no size, except for math material
            // and images and forms placed as boxes (tex.web § 1058, the
            // pdfTeX, XeTeX and LuaTeX manuals).
            Primitive::Command(Syntax::Fraction { .. }) if self.mode.within(Modes::ANY_MATH) => {
                return self.math_fraction(by);
            }
            // `note_mark` appends a mark once its text is read.
            Primitive::Command(Syntax::NumberText) => return,
            Primitive::Command(Syntax::GeneralText) if self.name(self.env.identity(by)) == "mark" => return,
            Primitive::Command(syntax) => match syntax {
                Syntax::Number
                | Syntax::Dimen
                | Syntax::Fraction { .. }
                | Syntax::Numbers(_)
                | Syntax::MathAccent
                | Syntax::PicFile
                | Syntax::RuleSpec
                | Syntax::BoxSpec
                | Syntax::VSplit => Item::Unknown,
                _ => Item::Zero,
            },
            _ => Item::Unknown,
        };
        self.append_item(item);
    }

    /// A character typeset in the current font (tex.web §§ 1034-1040): it
    /// kerns or forms a `=:` ligature with the character before it in the
    /// same word, or with the font's left boundary at the word's start.
    /// Other ligatures, missing characters and native fonts are not followed.
    pub(crate) fn append_char(&mut self, c: u32) {
        self.spaces_followed();
        self.material = MATERIAL | BOXED;
        // The lines a paragraph breaks into are boxes, so a character set
        // outside a box will reach the page.
        self.touch_page();
        if self.natural.is_none() {
            return;
        }
        if self.mode.within(Modes::ANY_MATH) {
            return self.math_char(c);
        }
        if self.list_kind() != Some(true) {
            *self.natural = None;
            return;
        }
        let font = self.current_font();
        if let Some((f, shaping)) = font.and_then(|f| Some((f, self.native_shaping(f)?))) {
            return self.native_char(f, &shaping, c);
        }
        let known = font.and_then(|f| Some((f, self.font_metrics(f)?, self.font_size(f)?)));
        let Some((font, metrics, size)) = known else { return self.unmetered_char(c) };
        if !metrics.has_char(c) {
            return match char::from_u32(c).and_then(crate::engine::tex::unknown_number_chars) {
                Some(chars) => self.unknown_number_char(c, &metrics, size, chars),
                None => self.unmetered_char(c),
            };
        }
        let mut n = self.natural.expect("checked above");
        // tex.web § 1039: a character equal to `\hyphenchar` is followed by a discretionary.
        if !matches!(self.font_field(font, "hyphenchar"), Value::Int(h) if h != i64::from(c)) {
            n.para.breakpoints = n.para.breakpoints.saturating_add(1);
        }
        let within = matches!(n.pending, Some((f, _)) if f == font);
        let step = match n.pending {
            Some((f, left)) if f == font => metrics.lig_kern(left, c, size),
            // A word starts: it meets the font's left boundary first.
            _ => {
                self.end_word();
                let Some(next) = *self.natural else { return };
                n = next;
                match std::mem::take(&mut n.no_boundary) {
                    true => None,
                    false => metrics.left_boundary(c, size),
                }
            }
        };
        match step {
            // The boundary and the first character make one ligature node.
            Some(crate::engine::tfm::LigKern::Lig { op: 0, char }) if !within && metrics.has_char(char) => {
                n.pending = Some((font, char));
                n.pushed(Last::Char(None));
                n.ligature = Some(crate::engine::linebreak::lig_letter(crate::engine::linebreak::LIG_NONE, c));
            }
            // The ligature takes the place of the character before it, so
            // the tail is still the one node.
            Some(crate::engine::tfm::LigKern::Lig { op: 0, char }) if metrics.has_char(char) => {
                use crate::engine::linebreak::{LIG_NONE, LIG_OPEN, lig_letter};
                let left = n.pending.map_or(0, |(_, l)| l);
                let had = match n.ligature {
                    Some(0) => lig_letter(LIG_NONE, left),
                    l => l.unwrap_or(LIG_OPEN),
                };
                n.pending = Some((font, char));
                n.tail[0] = Last::Char(None);
                n.ligature = Some(lig_letter(had, c));
            }
            // The other ligature operations keep or repeat characters. The
            // size of what they leave is not followed.
            Some(crate::engine::tfm::LigKern::Lig { .. }) => {
                n.pending = None;
                n.para.items = None;
                let sf = n.space_factor;
                n.widen(true);
                n.space_factor = sf;
                n.tail = [Last::UNKNOWN; TAIL];
                n.tail[0] = Last::Char(None);
            }
            step => {
                self.settle_char();
                let Some(next) = *self.natural else { return };
                n = next;
                if let Some(crate::engine::tfm::LigKern::Kern(k)) = step {
                    n.along = n.along.extended_by(Dim::exact(k));
                    self.kp_push(&mut n.para.items, crate::engine::linebreak::Kp::Kern { w: k, explicit: false });
                }
                n.pending = Some((font, c));
                n.pushed(Last::Char(None));
                n.ligature = Some(0);
            }
        }
        n.space_factor = self.space_factor_after(c, n.space_factor);
        *self.natural = Some(n);
    }

    /// A character in a native font: it pends with the word, and each next one
    /// kerns or ligates with it as [`crate::engine::native::Shaping::step`] says.
    /// The word is one node to XeTeX, so line breaks in it are not followed.
    fn native_char(&mut self, font: u32, shaping: &crate::engine::native::Shaping, c: u32) {
        use crate::engine::native::{LOOSE, Step};
        // tex.web § 1039: a character equal to `\hyphenchar` is followed by a discretionary.
        if !matches!(self.font_field(font, "hyphenchar"), Value::Int(h) if h != i64::from(c))
            && let Some(n) = self.natural.as_mut()
        {
            n.para.breakpoints = n.para.breakpoints.saturating_add(1);
        }
        let step = match self.natural.and_then(|n| n.pending) {
            Some((f, left)) if f == font => Some(shaping.step(left, c)),
            _ => None,
        };
        let next = match step {
            Some(Step::Lig(glyph)) => {
                let Some(n) = self.natural.as_mut() else { return };
                n.pending = Some((font, glyph));
                None
            }
            Some(Step::Next { left_loose, kern, next }) => {
                if let Some((_, left)) = self.natural.as_mut().and_then(|n| n.pending.as_mut()) {
                    *left |= if left_loose { LOOSE } else { 0 };
                }
                self.native_settle(false);
                let size = self.font_size(font);
                let Some(n) = self.natural.as_mut() else { return };
                match size {
                    Some(z) if shaping.per_glyph() => n.along = n.along.extended_by(shaping.item(kern, z)),
                    Some(_) => n.word.0 += kern,
                    None => n.along = Dim::ANY,
                }
                Some(next)
            }
            None => {
                self.end_word();
                Some(c)
            }
        };
        let Some(mut n) = *self.natural else { return };
        if let Some(next) = next {
            n.pending = Some((font, next));
            n.pushed(Last::Char(None));
        }
        n.ligature = None;
        n.para.items = None;
        n.space_factor = self.space_factor_after(c, n.space_factor);
        *self.natural = Some(n);
    }

    /// The pending glyph of a native word goes onto the list; where the word ends
    /// (`flush`), XeTeX's width of it too. `false` where the pending font is no native one.
    fn native_settle(&mut self, flush: bool) -> bool {
        let Some(mut n) = *self.natural else { return false };
        let Some((font, t)) = n.pending else { return false };
        let Some(shaping) = self.native_shaping(font) else { return false };
        n.pending = None;
        let size = self.font_size(font);
        let b = size.map(|z| shaping.glyph_box(t, z));
        match (&b, size) {
            (Some(b), Some(_)) => {
                let width = match b.advance {
                    Some(a) if !shaping.per_glyph() => {
                        n.word.0 += a;
                        Dim::exact(0)
                    }
                    _ => {
                        n.word.1 |= b.advance.is_none();
                        b.width
                    }
                };
                n.character([width, b.height, b.depth]);
            }
            _ => n.character([Dim::ANY; 3]),
        }
        if flush {
            if !shaping.per_glyph() {
                n.along = n.along.extended_by(size.map_or(Dim::ANY, |z| shaping.word(n.word.0, z, n.word.1)));
            }
            n.word = (0, false);
        }
        n.para.items = None;
        *self.natural = Some(n);
        true
    }

    /// tex.web §§ 1122-1125 `make_accent`: accent character `a` of the
    /// current font, over the character that follows the assignments after
    /// it (in the font they leave): as wide as that character, as high as
    /// the accent raised by the difference to its font's x-height. With no
    /// character after it, the accent is a character of its own.
    pub(crate) fn make_accent(&mut self, a: Option<i64>) {
        self.end_word();
        // `scan_char_num` (§ 434) takes a bad code as 0.
        let a = a.map(|a| if (0..=255).contains(&a) { a as u32 } else { 0 });
        let f = self.current_font();
        let accent = f.zip(a).and_then(|(f, a)| Some((f, a, self.char_metrics(f, a)?)));
        let x = f.and_then(|f| self.font_dimen(f, 5)?.as_dimen());
        if self.mode != Modes::RESTRICTED_HORIZONTAL && self.mode != Modes::HORIZONTAL {
            *self.natural = None;
        }
        let Some((f, a, ab)) = accent else {
            // Whether there is an accent to set, or a character it takes,
            // is not known: the rest is read as ordinary material.
            if f.zip(a).is_none_or(|(f, a)| self.font_metrics(f).is_none_or(|m| m.has_char(a))) {
                *self.natural = None;
            }
            return;
        };
        let q = self.accent_base();
        let g = self.current_font();
        let base = match (q, g) {
            (Some(Some((c, span))), Some(g)) => {
                if let Some(ch) = char::from_u32(c) {
                    self.note_text(ch, span);
                }
                match self.char_metrics(g, c) {
                    Some(m) => Some(Some((g, c, m))),
                    // § 582: a missing character is no node.
                    None if self.font_metrics(g).is_some_and(|m| !m.has_char(c)) => Some(None),
                    None => None,
                }
            }
            (Some(None), _) => Some(None),
            _ => None,
        };
        let Some(mut n) = self.natural.filter(|_| base.is_some()) else {
            *self.natural = None;
            return;
        };
        n.para.items = None;
        let (tail, [w, h, d]) = match base.flatten() {
            None => (Last::Char(Some((f, a))), [ab.width, ab.height, ab.depth]),
            Some((g, c, b)) => {
                // § 1125: an accent not at the character's height is boxed
                // and shifted, which packs it. The two kerns cancel.
                let Some(x) = x else {
                    *self.natural = None;
                    return;
                };
                let shift = x - b.height;
                if shift != 0 {
                    self.set_badness(Some(0));
                }
                (Last::Char(Some((g, c))), [b.width, b.height.max(ab.height - shift), b.depth.max(ab.depth + shift)])
            }
        };
        n.character([w, h, d].map(Dim::exact));
        n.pushed(tail);
        (n.pending, n.ligature, n.space_factor) = (None, Some(0), Some(1000));
        *self.natural = Some(n);
    }

    /// A character's box in font `f`.
    fn char_metrics(&mut self, f: u32, c: u32) -> Option<crate::engine::tfm::CharBox> {
        self.font_metrics(f)?.char_box(c, self.font_size(f)?)
    }

    /// tex.web § 1123: the assignments after an accent, then the character
    /// it goes over: `Some(None)` where none follows, `None` where that is
    /// not known.
    fn accent_base(&mut self) -> Option<Option<(u32, Span)>> {
        use crate::engine::builtins::{Material, Primitive as P};
        loop {
            let t = self.next_x_token()?;
            let meaning = match t.tok {
                Tok::Cs(sym) => self.env.meaning(sym),
                Tok::Chr(c, Catcode::Active) => {
                    let sym = self.active_sym(c);
                    self.env.meaning(sym)
                }
                Tok::Chr(c, cat) => Meaning::Char(c, cat),
                Tok::Param(_) => Meaning::Unknown,
            };
            match meaning {
                Meaning::Char(_, Catcode::Space) | Meaning::Primitive(P::Relax) => {}
                Meaning::Char(c, Catcode::Letter | Catcode::Other) => return Some(Some((u32::from(c), t.span))),
                Meaning::Register(crate::engine::tex::RegKind::Char, _) => {
                    let c = t.cs().and_then(|sym| self.env.value(sym).as_int());
                    return c.and_then(|c| u32::try_from(c).ok()).map(|c| Some((c, t.span)));
                }
                Meaning::Primitive(P::Mode(ModeCmd::Horizontal(Material::Char))) => {
                    let c = self.scan_number()?;
                    return Some(Some((if (0..=255).contains(&c) { c as u32 } else { 0 }, t.span)));
                }
                Meaning::Primitive(p) if crate::engine::builtins::assignment(p) && t.cs().is_some() => {
                    self.execute(p, t.cs().expect("checked"), t.span);
                }
                // Commands that are no assignment end them (§ 1270).
                Meaning::Primitive(P::Mode(_) | P::Typeset(_) | P::Accent) | Meaning::Char(..) => {
                    self.unread(t);
                    return Some(None);
                }
                _ => {
                    self.unread(t);
                    return None;
                }
            }
        }
    }

    /// tex.web §§ 1194-1196: inline math ends. A list of plain characters
    /// adds its size and two `\mathsurround` kerns; anything else widens.
    /// The box a formula's list packs into at its natural size (tex.web §§ 1194, 1199): its
    /// last character's italic correction added; any size where the list is not followed.
    fn formula_box(&mut self, math: Option<Natural>) -> [Dim; 3] {
        let Some(mut m) = math.filter(|m| m.script.is_none() && m.accent.is_none()) else { return [Dim::ANY; 3] };
        Self::end_atoms(&mut m);
        let italic = self.prev_italic(m.math_prev);
        [m.along.extended_by(italic), m.height.at_least_zero(), m.depth.at_least_zero()]
    }

    /// tex.web § 1145: at `$$` the paragraph so far is broken into lines, as at `\par` but for
    /// `\displaywidowpenalty`; after the display a new list starts empty (§ 1200).
    fn display_begins(&mut self, mut n: Natural) -> Natural {
        let before = n;
        if n.tail[0] != Last::Empty {
            self.set_line(&mut n, true);
            let lined = self.line_shape()[1];
            n.wide = if n.prior { n.wide.join(lined) } else { n.wide.max(lined) };
            // A list that may hold nothing may make no line.
            if n.prior {
                n.para = Para { along: n.para.along.join(before.para.along), ..n.para };
                n.para.depth = n.para.depth.join(before.para.depth);
                n.first = join_first(n.first, before.first);
                n.prev_depth = join_prev(n.prev_depth, before.prev_depth);
                n.para.lines.0 = before.para.lines.0;
            }
        }
        // the lines after the display are not followed from its end
        self.note_line_ends(None);
        self.set_prevgraf(Value::Unknown);
        let para = Para {
            breakpoints: 0,
            glued: false,
            awkward: false,
            fresh: false,
            rough: false,
            items: Some(0),
            fit: 2,
            vlist: None,
            ..n.para
        };
        Natural {
            wide: n.wide,
            first: n.first,
            capped: n.capped,
            tail: [Last::Empty; TAIL],
            space_factor: Some(1000),
            forced: n.forced,
            para,
            prev_depth: n.prev_depth,
            ..Natural::default()
        }
    }

    /// tex.web §§ 1199-1205: the display goes onto the paragraph's vertical list: the penalty
    /// before it, the glue above it, its box and the number's, the penalty and glue below.
    /// `\predisplaysize` is not followed, so each skip is the normal or the short one; a number
    /// that may not fit beside the formula may go on a line of its own.
    fn close_display(&mut self, mut n: Natural, math: Option<Natural>) -> Natural {
        let eqno = math.and_then(|m| m.eqno);
        let [w, h, d] = self.formula_box(math);
        let skips = self.interline();
        let [above, short_above, below, short_below] =
            ["abovedisplayskip", "abovedisplayshortskip", "belowdisplayskip", "belowdisplayshortskip"]
                .map(|g| self.glue_natural(g));
        let penalties = ["predisplaypenalty", "postdisplaypenalty"].map(|p| self.int_parameter(p));
        if penalties.iter().any(|p| p.is_none_or(|p| p <= -10000)) {
            self.material |= BREAKS;
        }
        let (z, s) = (self.dimen_parameter("displaywidth"), self.dimen_parameter("displayindent"));
        // § 1199: `e`, the number's width, and `q`, with a quad of space.
        let quad = self.size_font(0);
        let quad = self.family_font(quad, 2).and_then(|f| self.font_dimen(f, 6)?.as_dimen());
        // Each way the display may go, as the items it appends: a box, or glue (`None`).
        let mut ways: Vec<Vec<Option<[Dim; 2]>>> = Vec::new();
        let (g1, g2) = (above.join(short_above), below.join(short_below));
        match eqno {
            None => ways.push(vec![None, Some([h, d]), None]),
            Some((left, [ew, eh, ed])) => {
                let beside = [h.max(eh), d.max(ed)];
                ways.push(vec![None, Some(beside), None]);
                // §§ 1201-1202: it is set beside unless the formula is too wide for it.
                let fits = quad.is_some_and(|q| ew.lo > 0 && w.hi.saturating_add(ew.hi).saturating_add(q) <= z.lo);
                if !fits {
                    ways.push(if left {
                        vec![Some([eh, ed]), Some([h, d]), None]
                    } else {
                        vec![None, Some([h, d]), Some([eh, ed])]
                    });
                }
            }
        }
        let left = matches!(eqno, Some((true, _)));
        let (g1, g2) = if left { (above, below) } else { (g1, g2) };
        let hull = |m: &mut Self, name: &str| m.glue_parameter(name).map(|g| GlueHull::exact(&g));
        let hull = match (hull(self, "belowdisplayskip"), hull(self, "belowdisplayshortskip")) {
            (Some(a), _) if left => Some(a),
            (Some(a), Some(b)) => Some(a.join(&b)),
            _ => None,
        };
        let Some(skips) = skips.filter(|_| n.first.is_some() || n.para.top.is_none()) else {
            // A display first on an empty page loses its glue there (§ 1000): not followed.
            n.para.lost = true;
            return n;
        };
        n.first.get_or_insert(Dim::exact(0));
        let mut joined: Option<Natural> = None;
        for way in ways {
            let mut m = n;
            let last = way.len() - 1;
            for (k, item) in way.into_iter().enumerate() {
                match item {
                    Some([h, d]) => m.stack_lines((0, 0), h, d, skips),
                    None => {
                        let g = if k == 0 { g1 } else { g2 };
                        m.para.along = m.para.along.extended_by(m.para.depth).extended_by(g);
                        m.para.depth = Dim::exact(0);
                    }
                }
                // § 1205: the list ends with the glue below, or with the penalty after a number.
                if k == last {
                    m.para.below = match (item, penalties[1]) {
                        (None, _) => Last::Glue(g2, hull, false),
                        (Some(_), Some(p)) => Last::Penalty(p),
                        _ => Last::UNKNOWN,
                    };
                }
            }
            joined = Some(joined.map_or(m, |j| j.join(m)));
        }
        let mut n = joined.unwrap_or(n);
        // § 1200: `\prevgraf` counts the display as three lines.
        n.para.lines = (n.para.lines.0.saturating_add(3), n.para.lines.1.saturating_add(3));
        // Every box of it ends by the line's end (§§ 1202-1205).
        n.wide = Dim::range(n.wide.lo, n.wide.hi.max(s.extended_by(z).hi));
        n
    }

    /// tex.web §§ 1199-1200: the display's parameters are read before `unsave`, so its
    /// vertical part goes onto the paragraph its group keeps while the group is open.
    fn finish_display(&mut self) {
        let Some(mut nest) = self.env.nest().filter(|n| n.part == DISPLAY) else { return };
        if let Some(p) = nest.natural {
            nest.natural = Some(self.close_display(p, *self.natural));
            self.env.set_nest(nest);
        }
    }

    fn close_math(&mut self, math: Option<Natural>) {
        if self.natural.is_none() || self.list_kind() != Some(true) {
            *self.natural = None;
            return;
        }
        match math.filter(|m| m.script.is_none() && m.accent.is_none()) {
            Some(mut m) => {
                Self::end_atoms(&mut m);
                let surround = self.dimen_parameter("mathsurround");
                let last = self.prev_italic(m.math_prev);
                let width = m.along.extended_by(last).extended_by(surround);
                self.append_item(Item::Box([width, m.height, m.depth]));
                self.math_off(surround, m.math_breaks);
                if let Some(n) = self.natural.as_mut() {
                    n.space_factor = Some(1000);
                }
            }
            // Its size is not known, but tex.web § 1196 ends the formula
            // with a math node and sets the space factor to 1000 whatever
            // it holds: `\lastskip`, `\lastkern` and `\lastpenalty` are
            // zero after it, and `\unskip` takes nothing away (§§ 424, 1105).
            None => {
                self.append_item(Item::Unknown);
                if let Some(n) = self.natural.as_mut() {
                    n.pushed(Last::Other);
                    n.space_factor = Some(1000);
                }
            }
        }
    }

    /// The italic correction of the character an atom follows, as text
    /// does not take it (tex.web § 755): none after no character, unknown
    /// after an unknown one.
    fn prev_italic(&mut self, prev: Option<Option<(i64, u32, u32)>>) -> Dim {
        match prev {
            Some(Some((_, font, c))) => self.math_italic(font, c, false),
            Some(None) => Dim::ANY,
            None => Dim::exact(0),
        }
    }

    /// tex.web § 755: the italic correction a math character adds, none for
    /// a text character in a font with interword space.
    fn math_italic(&mut self, font: u32, c: u32, text: bool) -> Dim {
        let known = self.font_metrics(font).zip(self.font_size(font));
        let Some((m, z)) = known else { return Dim::ANY };
        let Some(b) = m.char_box(c, z) else { return Dim::ANY };
        match self.font_dimen(font, 2).and_then(|v| v.as_dimen()) {
            Some(space) if text && space != 0 => Dim::exact(0),
            Some(_) => Dim::exact(b.italic),
            None if text => Dim::range(b.italic.min(0), b.italic.max(0)),
            None => Dim::exact(b.italic),
        }
    }

    /// tex.web §§ 1151-1155, 752-755: a character in inline math, while the
    /// list holds only characters. A plain Ord adds its box, its italic
    /// correction and its kern with the one before it. Other
    /// classes add math spacing, so the width is lost. An operator is
    /// shifted, so the whole size is.
    fn math_char(&mut self, c: u32) {
        if self.natural.is_none() {
            return;
        }
        let Some((class, fam, ch)) = self.math_class(c) else {
            *self.natural = None;
            return;
        };
        self.math_atom(class, fam, ch);
    }

    /// In inline math, `\mathchar` and `\delimiter` are atoms of the math
    /// code their number gives: the number itself, and a delimiter's small
    /// variant (tex.web §§ 1151, 1160). The shift that takes the code from
    /// the number.
    pub(crate) fn math_char_command(&self, by: Sym) -> Option<u32> {
        if !self.mode.within(Modes::ANY_MATH) {
            return None;
        }
        match self.name(self.env.identity(by)) {
            "mathchar" => Some(0),
            "delimiter" => Some(12),
            _ => None,
        }
    }

    /// tex.web § 1155: `\mathchar` and a `\mathchardef` constant, in inline
    /// math: the atom of math code `code`, its family from `\fam` for class 7.
    pub(crate) fn math_code_char(&mut self, code: Option<i64>) {
        if self.natural.is_none() {
            return;
        }
        let Some(code) = code.filter(|&v| (0..0x8000).contains(&v)) else {
            *self.natural = None;
            return;
        };
        let (class, fam, ch) = (code >> 12, (code >> 8) & 0xf, (code & 0xff) as u32);
        let fam = match class {
            7 => {
                let sym = self.intern("fam");
                match self.env.value(sym) {
                    Value::Int(f) if (0..16).contains(&f) => f,
                    Value::Int(_) => fam,
                    _ => {
                        *self.natural = None;
                        return;
                    }
                }
            }
            _ => fam,
        };
        self.math_atom(class, fam, ch);
    }

    /// tex.web §§ 764-766: the space between atoms of type `left` and
    /// `right` in text style (0 ord … 7 inner): none, or `\thinmuskip`,
    /// `\medmuskip` or `\thickmuskip` at their natural width.
    fn math_space(&mut self, left: Option<i8>, right: u8, size: u8) -> Dim {
        let Some(left) = left else { return Dim::exact(0) };
        // The spaces of the table that hold in text style only.
        if matches!(Self::space_code(left, right), Some(b'0'))
            || (size > 0 && matches!(Self::space_code(left, right), Some(b'2'..=b'4')))
        {
            return Dim::exact(0);
        }
        let Some(name) = Self::space_name(Some(left), right) else { return Dim::ANY };
        let sym = self.intern(name);
        let Value::MuGlue(g) = self.env.value(sym) else { return Dim::ANY };
        self.mu_width(g.width, size).map_or(Dim::ANY, Dim::exact)
    }

    /// tex.web § 764: the entry of the spacing table between atoms of
    /// types `left` and `right`.
    fn space_code(left: i8, right: u8) -> Option<u8> {
        const TABLE: [&[u8; 8]; 8] =
            [b"02340001", b"22*40001", b"33**3**3", b"44*04004", b"00*00000", b"02340001", b"11*11111", b"12341011"];
        let row = usize::try_from(left).ok().and_then(|l| TABLE.get(l))?;
        row.get(usize::from(right)).copied()
    }

    /// The muskip that spaces atoms of types `left` and `right` in text
    /// style, where one does.
    fn space_name(left: Option<i8>, right: u8) -> Option<&'static str> {
        match Self::space_code(left?, right)? {
            b'1' | b'2' => Some("thinmuskip"),
            b'3' => Some("medmuskip"),
            b'4' => Some("thickmuskip"),
            _ => None,
        }
    }

    /// The stretch and shrink of the muskip `name`, where known.
    fn muskip_stretch(&mut self, name: &str) -> Option<(Scaled, Scaled)> {
        let sym = self.intern(name);
        match self.env.value(sym) {
            Value::MuGlue(g) => Some((g.stretch.amount, g.shrink.amount)),
            _ => None,
        }
    }

    /// A width in math units in math size `size` (tex.web §§ 716-717, 732):
    /// `cur_mu` is the math quad over 18, applied as `n.f`.
    pub(crate) fn mu_width(&mut self, width: Scaled, size: u8) -> Option<Scaled> {
        const UNIT: i64 = 1 << 16;
        let by = self.size_font(size);
        let quad = self.family_font(by, 2).and_then(|f| self.font_dimen(f, 6)).and_then(|v| v.as_dimen());
        let m = quad.and_then(|q| crate::engine::value::x_over_n(q, 18))?;
        let (n, f) = (m.div_euclid(UNIT), m.rem_euclid(UNIT));
        let y = crate::engine::scan::xn_over_d(width, f, UNIT).0;
        n.checked_mul(width).and_then(|v| v.checked_add(y)).filter(|w| w.abs() <= crate::engine::value::MAX_DIMEN)
    }

    /// The math size of the formula being built: 0 text, 1 script, 2
    /// scriptscript.
    pub(crate) fn math_size(&self) -> u8 {
        self.natural.map_or(0, |n| n.style >> 1)
    }

    /// Whether the list being built is inline math whose atoms are followed.
    pub(crate) fn math_followed(&self) -> bool {
        self.mode.within(Modes::ANY_MATH) && self.natural.is_some_and(|n| n.script.is_none())
    }

    /// The pending atom follows the character before it: that character's
    /// italic correction, then the space before the atom. Its type.
    fn next_atom(&mut self, n: &mut Natural) -> u8 {
        let italic = self.prev_italic(n.math_prev);
        let t = n.math_pending.take().unwrap_or(0);
        let space = self.begin_atom(n, t);
        n.along = n.along.extended_by(italic).extended_by(space);
        n.math_prev = None;
        // The noad that holds it is the list's new tail.
        n.pushed(Last::Node(NOAD));
        t
    }

    /// tex.web §§ 728-729, 764: an atom of type `t` follows. A binary atom
    /// first in the list or after a binary, operator, relation, opening or
    /// punctuation is ordinary. A binary atom before a relation, closing or
    /// punctuation was ordinary, so its spacing is taken back. The space
    /// before the atom.
    fn begin_atom(&mut self, n: &mut Natural, t: u8) -> Dim {
        let t = if t == 2 && matches!(n.math_class, None | Some(1..=4) | Some(6)) { 0 } else { t };
        let mut left = n.math_class;
        if let Some(back) = n.math_bin.take()
            && matches!(t, 3 | 5 | 6)
        {
            n.along = match back {
                Scaled::MIN => Dim::ANY,
                b => n.along.reduced_by(Dim::exact(b)),
            };
            left = Some(0);
        }
        let size = n.style >> 1;
        let space = self.math_space(left, t, size);
        if let Some(name) = Self::space_name(left, t) {
            let spec = self.muskip_stretch(name);
            n.math_breaks = Self::more_breaks(n.math_breaks, spec);
        }
        if t == 2 {
            let ord = self.math_space(left, 0, size);
            n.math_bin = Some(match (space.known(), ord.known()) {
                (Some(a), Some(b)) => a - b,
                _ => Scaled::MIN,
            });
        }
        n.math_class = Some(t as i8);
        if matches!(t, 2 | 3) {
            n.math_breaks = n.math_breaks.saturating_add(1);
        }
        space
    }

    /// tex.web § 729: a binary atom last in its list is ordinary.
    fn end_atoms(n: &mut Natural) {
        if let Some(back) = n.math_bin.take() {
            n.along = match back {
                Scaled::MIN => Dim::ANY,
                b => n.along.reduced_by(Dim::exact(b)),
            };
        }
    }

    /// `\mathord` … `\mathinner` in inline math: the next atom's type.
    pub(crate) fn math_comp(&mut self, t: u8) {
        if let Some(n) = &mut *self.natural {
            n.math_pending = Some(t);
        }
    }

    /// tex.web § 1181 `math_fraction`: the list so far becomes the
    /// numerator and the list starts afresh, unless it holds a fraction
    /// already ("Ambiguous"). The fraction's size is not followed.
    fn math_fraction(&mut self, by: Sym) {
        let rule = match self.name(self.env.identity(by)) {
            "over" => Some(true),
            "atop" => Some(false),
            _ => None,
        };
        let numerator = self.natural.zip(self.env.nest()).zip(rule).and_then(|((n, nest), rule)| {
            // The list a group began, of characters only: it again in the numerator's style.
            let base = nest.natural.filter(|_| nest.code == Some(group::MATH) && nest.part != SCRIPT_GROUP)?;
            let start = Self::restart(n, base);
            let codes = n.atoms.codes()?;
            (!n.fraction && self.replay(start, codes) == Some([n.along, n.height, n.depth]))
                .then(|| self.atoms_size(codes, Self::script_style(n.style, true)))
                .flatten()
                .map(|size| (size, rule, base))
        });
        // § 744: a fraction in display style takes `num1`, `denom1`, `delim1`: not modelled.
        if self.natural.is_some_and(|n| n.display) {
            *self.natural = None;
        }
        let Some(n) = &mut *self.natural else { return };
        if let Some((size, rule, base)) = numerator {
            // The denominator starts afresh in its style; the group's start comes back at its end.
            let style = Self::script_style(n.style, false);
            *n = Natural { numerator: Some((size, rule, n.style)), fraction: true, style, ..Self::restart(*n, base) };
            n.emptied();
            return;
        }
        let (tail, again) = (n.tail, n.fraction);
        n.emptied();
        if again {
            n.tail = std::array::from_fn(|k| tail[k].merge(Last::Empty));
        }
        (n.along, n.height, n.depth) = (Dim::ANY, Dim::ANY, Dim::ANY);
        (n.math_class, n.math_bin, n.math_prev, n.math_box, n.scripted) = (None, None, None, None, None);
        (n.fraction, n.numerator) = (true, None);
    }

    /// `n` back at the start of its group's list, which came after `base`: as wide, of no
    /// height or depth yet.
    fn restart(n: Natural, base: Natural) -> Natural {
        Natural { along: base.along, height: Dim::exact(0), depth: Dim::exact(0), ..Self::list_start(n) }
    }

    /// `base` with no atom before the next.
    fn list_start(base: Natural) -> Natural {
        Natural {
            math_class: None,
            math_bin: None,
            math_prev: None,
            math_pending: None,
            scripted: None,
            script: None,
            math_box: None,
            fraction: false,
            numerator: None,
            atoms: Atoms::default(),
            ..base
        }
    }

    /// The width, height and depth `start` reaches with the characters `codes`.
    fn replay(&mut self, start: Natural, codes: &[u16]) -> Option<[Dim; 3]> {
        let saved = self.natural.replace(start);
        for &c in codes {
            self.math_atom(i64::from(c >> 12), i64::from(c >> 8 & 0xf), u32::from(c & 0xff));
        }
        let n = std::mem::replace(&mut *self.natural, saved)?;
        Some([n.along, n.height, n.depth])
    }

    /// tex.web § 720 `clean_box`: the characters `codes` boxed alone in `style`, with the
    /// italic correction of the last (§ 755; `hpack` counts it before the kern is dropped).
    fn atoms_size(&mut self, codes: &[u16], style: u8) -> Option<[Scaled; 3]> {
        let start =
            Natural { style, along: Dim::exact(0), height: Dim::exact(0), depth: Dim::exact(0), ..Natural::default() };
        let saved = self.natural.replace(Self::list_start(start));
        for &c in codes {
            self.math_atom(i64::from(c >> 12), i64::from(c >> 8 & 0xf), u32::from(c & 0xff));
        }
        let n = std::mem::replace(&mut *self.natural, saved)?;
        let italic = self.prev_italic(n.math_prev);
        let mut n = n;
        Self::end_atoms(&mut n);
        Some([n.along.extended_by(italic).known()?, n.height.known()?, n.depth.known()?])
    }

    /// tex.web §§ 743-748 `make_fraction` in a text or smaller style, without delimiters:
    /// numerator and denominator centred over each other, shifted by the parameters of the
    /// style's size, and a null delimiter at each side. The group's list becomes it alone.
    fn close_fraction(&mut self, n: &mut Natural, outer: Option<Natural>) {
        let size = self.fraction_box(n, outer);
        let Some(base) = outer.filter(|_| size.is_some()) else {
            (n.along, n.height, n.depth) = (Dim::ANY, Dim::ANY, Dim::ANY);
            return;
        };
        let [w, h, d] = size.expect("a fraction box");
        let style = n.numerator.map_or(n.style, |(.., s)| s);
        *n = Natural { style, ..Self::restart(*n, base) };
        n.along = base.along.extended_by(Dim::exact(w));
        (n.height, n.depth) = (Dim::exact(h), Dim::exact(d));
    }

    fn fraction_box(&mut self, n: &Natural, outer: Option<Natural>) -> Option<[Scaled; 3]> {
        let ((x, rule, style), base) = n.numerator.zip(outer)?;
        let codes = n.atoms.codes()?;
        (self.replay(Self::restart(*n, base), codes)? == [n.along, n.height, n.depth]).then_some(())?;
        let z = self.atoms_size(codes, n.style)?;
        let by = self.size_font(style >> 1);
        let (sy, ex) = (self.family_font(by, 2)?, self.family_font(by, 3)?);
        let mut param = |f, k| self.font_dimen(f, k).and_then(|v| v.as_dimen());
        let (axis, drt) = (param(sy, 22)?, param(ex, 8)?);
        let thickness = if rule { drt } else { 0 };
        let (mut up, mut down) = (param(sy, if rule { 9 } else { 10 })?, param(sy, 12)?);
        if rule {
            let (clr, delta) = (thickness, half(thickness));
            up += (clr - ((up - x[2]) - (axis + delta))).max(0);
            down += (clr - ((axis - delta) - (z[1] - down))).max(0);
        } else {
            let delta = half(3 * drt - ((up - x[2]) - (z[1] - down)));
            if delta > 0 {
                up += delta;
                down += delta;
            }
        }
        // a null delimiter is an empty box centred on the axis (§ 706)
        let null = self.dimen_parameter("nulldelimiterspace").known()?;
        Some([x[0].max(z[0]) + 2 * null, (x[1] + up).max(axis), (z[2] + down).max(-axis)])
    }

    /// One atom of class `class` from family `fam`, while the list holds
    /// only characters (tex.web §§ 752-755, 764).
    fn math_atom(&mut self, class: i64, fam: i64, ch: u32) {
        let Some(mut n) = *self.natural else { return };
        if let Some(sup) = n.script {
            return self.math_script_char(n, sup, class, fam, ch);
        }
        (n.math_box, n.scripted) = (None, None);
        // tex.web § 1151: a noad is the list's new tail.
        n.pushed(Last::Node(NOAD));
        // An accent's nucleus is the character alone, an ordinary atom (§§ 1151, 1165).
        let accent = n.accent.take();
        if accent.is_some() {
            if n.math_pending.is_some() {
                *self.natural = None;
                return;
            }
            n.atoms.len = u8::MAX;
        }
        let t = if accent.is_some() {
            0
        } else {
            n.math_pending.take().unwrap_or(if class == 7 { 0 } else { class as u8 })
        };
        let by = self.size_font(n.style >> 1);
        let font = self.family_font(by, fam);
        let known = font.and_then(|f| Some((f, self.font_metrics(f)?, self.font_size(f)?)));
        let Some((font, m, z, b)) = known.and_then(|(f, m, z)| Some((f, m.clone(), z, m.char_box(ch, z)?))) else {
            *self.natural = None;
            return;
        };
        // tex.web § 752: a character before one of the same family is text:
        // it kerns with it, and keeps its italic correction only in a font
        // without interword space (§ 755).
        let ord = n.math_class == Some(0);
        match n.math_prev {
            Some(Some((f, pf, left))) => {
                let text = f == fam && ord && t <= 6 && accent.is_none();
                n.along = n.along.extended_by(self.math_italic(pf, left, text));
                if text {
                    match m.lig_kern(left, ch, z) {
                        Some(crate::engine::tfm::LigKern::Kern(k)) => n.along = n.along.extended_by(Dim::exact(k)),
                        Some(crate::engine::tfm::LigKern::Lig { .. }) => {
                            *self.natural = None;
                            return;
                        }
                        None => {}
                    }
                }
            }
            Some(None) => n.along = Dim::ANY,
            None => {}
        }
        let space = self.begin_atom(&mut n, t);
        n.along = n.along.extended_by(space);
        if t == 1 {
            n.atoms.push(t, fam, ch);
            *self.natural = self.math_op(n, &m, z, ch, by);
            return;
        }
        n.along = n.along.extended_by(Dim::exact(b.width));
        n.height = n.height.max(Dim::exact(b.height));
        n.depth = n.depth.max(Dim::exact(b.depth));
        n.math_prev = Some(Some((fam, font, ch)));
        n.atoms.push(t, fam, ch);
        if let Some(a) = accent {
            let italic = self.math_italic(font, ch, false).known();
            let Some(top) = italic.and_then(|i| self.accent_top(n.style, a, b.width + i, b.height.max(0))) else {
                *self.natural = None;
                return;
            };
            n.height = n.height.max(Dim::exact(top));
            n.math_prev = Some(Some((ACCENTED, font, ch)));
        }
        *self.natural = Some(n);
    }

    /// `\mathaccent` (tex.web § 1165): its character, from `\fam` for class 7, waits for
    /// its nucleus.
    pub(crate) fn math_accent(&mut self, code: Option<i64>) {
        let Some(mut n) = *self.natural else { return };
        let fam = self.intern("fam");
        let fam = match (code, self.env.value(fam)) {
            (Some(c), Value::Int(f)) if c >> 12 == 7 && (0..16).contains(&f) => Some(f),
            (Some(c), Value::Int(_)) => Some(c >> 8 & 0xf),
            (Some(c), _) if c >> 12 != 7 => Some(c >> 8 & 0xf),
            _ => None,
        };
        match (code.filter(|c| (0..0x8000).contains(c)), fam) {
            (Some(c), Some(f)) if n.script.is_none() && n.accent.is_none() && n.math_pending.is_none() => {
                n.accent = Some((f as u32) << 8 | (c & 0xff) as u32);
                *self.natural = Some(n);
            }
            _ => *self.natural = None,
        }
    }

    /// tex.web § 738 `make_math_accent` over a nucleus `w` wide and `h` high in `style`: the
    /// accent's largest successor no wider, set on it less the smaller of `h` and the accent
    /// font's x-height. The box's height is at least this. A character nucleus keeps its
    /// scripts below the accent (the swap), which this does not depend on; the character
    /// takes its italic correction before the next atom, as no text (§ 752).
    fn accent_top(&mut self, style: u8, accent: u32, w: Scaled, h: Scaled) -> Option<Scaled> {
        const CHAIN: usize = 256;
        let by = self.size_font(style >> 1);
        let f = self.family_font(by, i64::from(accent >> 8 & 0xf))?;
        let (m, at) = (self.font_metrics(f)?, self.font_size(f)?);
        let mut c = Some(accent & 0xff).filter(|&c| m.has_char(c))?;
        for _ in 0..CHAIN {
            match m.successor(c).filter(|&y| m.has_char(y)) {
                Some(y) if m.char_box(y, at)?.width <= w => c = y,
                _ => break,
            }
        }
        let x_height = self.font_dimen(f, 5)?.as_dimen()?;
        let b = m.char_box(c, at)?;
        Some(b.height + b.depth - h.min(x_height) + h)
    }

    /// The end of an accent's `{…}` nucleus (tex.web § 1186): one character alone is that
    /// character; any other list is a box, which a script sits on.
    fn close_accent_group(&mut self, mut inner: Natural, mut outer: Natural) -> Option<Natural> {
        let accent = outer.accent.take()?;
        let single = inner.tail[0] == Last::Node(NOAD)
            && inner.tail[1] == Last::Empty
            && matches!(inner.math_prev, Some(Some(_)))
            && inner.atoms.codes().is_some_and(|c| c.len() == 1 && c[0] >> 12 == 0);
        if inner.script.is_some() || inner.fraction {
            return None;
        }
        let italic = self.prev_italic(inner.math_prev);
        Self::end_atoms(&mut inner);
        let w = inner.along.extended_by(italic).known()?;
        let (h, d) = (inner.height.known()?, inner.depth.known()?);
        let top = self.accent_top(outer.style, accent, w, h)?.max(h);
        outer.along = outer.along.extended_by(if single { inner.along } else { Dim::exact(w) });
        outer.depth = outer.depth.max(Dim::exact(d));
        outer.height = outer.height.max(Dim::exact(top));
        outer.math_prev = match inner.math_prev {
            Some(Some((_, font, ch))) if single => Some(Some((ACCENTED, font, ch))),
            _ => None,
        };
        outer.math_box = (!single).then_some(Nucleus::plain(top, d));
        outer.atoms.len = u8::MAX;
        Some(outer)
    }

    /// tex.web §§ 760-762 `make_left_right` at `\right`: the delimiters sized to the list
    /// `inner` holds, around it, as one inner atom of the list `outer`.
    fn left_right(&mut self, mut inner: Natural, outer: Natural, right: u32) -> Option<Natural> {
        let (left, size) = inner.left.filter(|_| inner.script.is_none() && inner.math_pending.is_none())?;
        let italic = self.prev_italic(inner.math_prev);
        let space = self.begin_atom(&mut inner, 5);
        let axis = self.axis_height(size)?;
        let factor = self.int_parameter("delimiterfactor")?;
        let shortfall = self.dimen_parameter("delimitershortfall").known()?;
        // § 762: the delimiters reach as far from the axis as the list, `\delimiterfactor`
        // per mille of it, or that less twice `\delimitershortfall`.
        let reach = |h: Scaled, d: Scaled| {
            let delta1 = (h - axis).max(d + axis);
            (delta1 / 500 * factor).max(2 * delta1 - shortfall)
        };
        let (h, d) = (inner.height, inner.depth);
        let v = [reach(h.lo, d.lo), reach(h.hi, d.hi)];
        let [l, r] = [left, right].map(|c| self.var_delimiter(c, size, v));
        let (l, r) = (l?, r?);
        let mut n = outer;
        n.along =
            n.along.extended_by(l[0]).extended_by(inner.along).extended_by(italic).extended_by(space).extended_by(r[0]);
        let height = h.max(l[1]).max(r[1]);
        let depth = d.max(l[2]).max(r[2]);
        (n.height, n.depth) = (n.height.max(height), n.depth.max(depth));
        n.math_box = height.known().zip(depth.known()).map(|(h, d)| Nucleus::plain(h, d));
        Some(n)
    }

    /// tex.web § 703 `axis_height` of math size `size`.
    fn axis_height(&mut self, size: u8) -> Option<Scaled> {
        let by = self.size_font(size);
        self.family_font(by, 2).and_then(|f| self.font_dimen(f, 22)?.as_dimen())
    }

    /// tex.web §§ 706-714 `var_delimiter`: delimiter `code`'s box in math size `size`, centred
    /// on the axis: its width, height and depth in the list. The box is the first variant at
    /// least `v` high and deep, its small one then its large one, each from the size's font
    /// down to the text font along its successors; else an extensible one built to `v`, else
    /// the largest. `v` an interval: every box a length of it takes, hulled.
    fn var_delimiter(&mut self, code: u32, size: u8, v: [Scaled; 2]) -> Option<[Dim; 3]> {
        const CHAIN: usize = 256;
        if code == UNKNOWN_CODE || v[1] > crate::engine::value::MAX_DIMEN {
            return None;
        }
        // the variants, each larger than all before, up to the first extensible one
        let (mut tried, mut ext) = (Vec::new(), None);
        'search: for (z, x) in [(code >> 20 & 0xf, code >> 12 & 0xff), (code >> 8 & 0xf, code & 0xff)] {
            if z == 0 && x == 0 {
                continue;
            }
            for s in (0..=size).rev() {
                let by = self.size_font(s);
                let g = self.family_font(by, i64::from(z))?;
                if g == 0 {
                    continue;
                }
                let (m, at) = (self.font_metrics(g)?, self.font_size(g)?);
                let mut y = Some(x);
                for _ in 0..CHAIN {
                    let Some(c) = y.filter(|&c| m.has_char(c)) else { break };
                    if let Some(recipe) = m.extensible(c) {
                        ext = Some((m.clone(), at, recipe));
                        break 'search;
                    }
                    let b = m.char_box(c, at)?;
                    let u = b.height + b.depth;
                    if u > tried.last().map_or(0, |t: &(Scaled, _)| t.0) {
                        tried.push((u, b));
                        if u >= v[1] {
                            break 'search;
                        }
                    }
                    y = m.successor(c);
                }
            }
        }
        let axis = self.axis_height(size)?;
        let centred = |w: Scaled, h: Scaled, d: Scaled| {
            let shift = half(h - d) - axis;
            [w, h - shift, d + shift]
        };
        let mut boxes = Vec::new();
        for (i, &(u, b)) in tried.iter().enumerate() {
            let below = if i == 0 { Scaled::MIN } else { tried[i - 1].0 };
            if u >= v[0] && below < v[1] {
                boxes.push(centred(b.width + b.italic, b.height, b.depth));
            }
        }
        let largest = tried.last().map_or(Scaled::MIN, |t| t.0);
        if v[1] > largest {
            match &ext {
                Some((m, at, recipe)) => {
                    for v in [v[0].max(largest.saturating_add(1)), v[1]] {
                        let [w, h, d] = Self::extensible(m, *at, *recipe, v)?;
                        boxes.push(centred(w, h, d));
                    }
                }
                None => match tried.last() {
                    Some(&(_, b)) => boxes.push(centred(b.width + b.italic, b.height, b.depth)),
                    None => {
                        let null = self.dimen_parameter("nulldelimiterspace").known()?;
                        boxes.push(centred(null, 0, 0));
                    }
                },
            }
        }
        let hull = |k: usize| {
            let lo = boxes.iter().map(|b| b[k]).min()?;
            Some(Dim::range(lo, boxes.iter().map(|b| b[k]).max()?))
        };
        Some([hull(0)?, hull(1)?, hull(2)?])
    }

    /// tex.web §§ 713-714: the extensible delimiter of `c` built to at least `v`: its pieces
    /// bottom to top, the repeated one as often on each side of a middle one. Its width, and the
    /// height of the top piece with the rest below.
    fn extensible(m: &crate::engine::tfm::Metrics, at: Scaled, recipe: [u8; 4], v: Scaled) -> Option<[Scaled; 3]> {
        let [top, mid, bot, rep] = recipe.map(u32::from);
        let piece = |c: u32| m.char_box(c, at);
        let r = piece(rep)?;
        let width = r.width + r.italic;
        let u = r.height + r.depth;
        let mut w = 0;
        for p in [bot, mid, top].into_iter().filter(|&p| p != 0) {
            let b = piece(p)?;
            w += b.height + b.depth;
        }
        // § 714: each repetition adds `u`, twice with a middle piece
        let step = if mid != 0 { 2 * u } else { u };
        let n = if u > 0 && w < v { (v - w + step - 1) / step } else { 0 };
        w += n * step;
        let last = if top != 0 {
            top
        } else if mid != 0 && n == 0 {
            mid
        } else if n > 0 {
            rep
        } else if bot != 0 {
            bot
        } else {
            return Some([width, 0, w]);
        };
        let height = piece(last)?.height;
        Some([width, height, w - height])
    }

    /// tex.web § 749 `make_op`: an operator character, in display style its successor, boxed
    /// with its italic correction and centred on the axis. In display style it takes limits
    /// (§ 750), which its scripts build.
    fn math_op(
        &mut self,
        mut n: Natural,
        m: &crate::engine::tfm::Metrics,
        z: Scaled,
        ch: u32,
        by: Sym,
    ) -> Option<Natural> {
        let ch = m.successor(ch).filter(|&c| n.display && m.has_char(c)).unwrap_or(ch);
        let b = m.char_box(ch, z)?;
        let axis = self.family_font(by, 2).and_then(|f| self.font_dimen(f, 22)?.as_dimen())?;
        // `clean_box` hpacks the character and its italic kern from zero (§ 720).
        let (w, h, d) = (b.width + b.italic, b.height.max(0), b.depth.max(0));
        let shift = half(h - d) - axis;
        let before = [n.along, n.height, n.depth];
        n.along = n.along.extended_by(Dim::exact(w));
        n.height = n.height.max(Dim::exact(h - shift));
        n.depth = n.depth.max(Dim::exact(d + shift));
        n.math_prev = None;
        let op = Op { italic: b.italic, width: w, limits: n.display, before };
        n.math_box = Some(Nucleus { height: (h - shift).max(0), depth: (d + shift).max(0), op: Some(op) });
        Some(n)
    }

    /// tex.web § 1159: `\limits`, `\nolimits` or `\displaylimits` (`None`) on the operator
    /// just set; on anything else an error, whose size satex does not follow.
    pub(crate) fn math_limits(&mut self, limits: Option<bool>) {
        let Some(mut n) = *self.natural else { return };
        match n.math_box.as_mut().and_then(|b| b.op.as_mut()) {
            Some(op) if n.script.is_none() && n.scripted.is_none() => {
                op.limits = limits.unwrap_or(n.display);
                *self.natural = Some(n);
            }
            _ => *self.natural = None,
        }
    }

    /// tex.web §§ 1151-1155: the class, family and position of a math
    /// character, the family of a variable one from `\fam` where that is one.
    fn math_class(&mut self, c: u32) -> Option<(i64, i64, u32)> {
        let code = char::from_u32(c).and_then(|ch| self.char_code_known(crate::engine::builtins::CodeTable::Math, ch));
        let code = code.filter(|&v| (0..0x8000).contains(&v))?;
        let (class, fam, ch) = (code >> 12, (code >> 8) & 0xf, (code & 0xff) as u32);
        if class != 7 {
            return Some((class, fam, ch));
        }
        let sym = self.intern("fam");
        match self.env.value(sym) {
            Value::Int(f) if (0..16).contains(&f) => Some((class, f, ch)),
            Value::Int(_) => Some((class, fam, ch)),
            _ => None,
        }
    }

    /// tex.web § 1176: `^` or `_` after a character in inline math. Its
    /// script is the next character; anything else loses the size.  True
    /// for a second script of the same kind on the noad just scripted, TeX's
    /// `Double superscript` (§ 1177), which then starts a new empty noad.
    pub(crate) fn math_script(&mut self, sup: bool) -> bool {
        let double = self.natural.is_some_and(|n| {
            n.tail[0] == Last::Node(NOAD)
                && (n.math_prev, n.math_box, n.script) == (None, None, None)
                && n.scripted.is_some_and(|r| r.after == n.along && r.sup == sup)
        });
        if let Some(mut n) = self.natural.filter(|_| double) {
            self.next_atom(&mut n);
            (n.math_box, n.script, n.scripted) = (Some(Nucleus::plain(0, 0)), Some(sup), None);
            *self.natural = Some(n);
            return true;
        }
        match *self.natural {
            Some(mut n)
                if (matches!(n.math_prev, Some(Some(_)))
                    || (n.math_prev.is_none() && n.math_box.is_some())
                    || n.scripted.is_some_and(|r| r.after == n.along && r.sup != sup))
                    && n.script.is_none() =>
            {
                n.script = Some(sup);
                *self.natural = Some(n);
            }
            // § 1176: no noad to take it: a new one, its nucleus empty, an
            // empty box for the script's shifts (§ 756). A noad whose nucleus is not followed
            // loses the size.
            Some(mut n)
                if n.math_prev.is_none()
                    && n.math_box.is_none()
                    && n.scripted.is_none()
                    && n.script.is_none()
                    && n.tail[0] != Last::Node(NOAD) =>
            {
                self.next_atom(&mut n);
                n.math_box = Some(Nucleus::plain(0, 0));
                n.script = Some(sup);
                *self.natural = Some(n);
            }
            _ => *self.natural = None,
        }
        false
    }

    /// A `^` or `_` in math, any style: where its script begins, for a view.
    pub(crate) fn note_script(&mut self, sup: bool) {
        if self.package().is_none() && !self.reading_format() {
            self.script_pending = Some(sup);
            crate::analysis::observe::align(self, crate::analysis::facts::Align::Script(sup));
        }
    }

    /// The style of a script in `style` (tex.web § 702): one size down, to
    /// scriptscript at most, and cramped for a subscript.
    fn script_style(style: u8, sup: bool) -> u8 {
        let size = ((style >> 1) + 1).min(2);
        size * 2 + if sup { style & 1 } else { 1 }
    }

    /// The name of the font table (`\textfont` …) of math size `size`.
    pub(crate) fn size_font(&mut self, size: u8) -> Sym {
        self.intern(["textfont", "scriptfont", "scriptscriptfont"][usize::from(size.min(2))])
    }

    /// tex.web §§ 755-758: an ordinary character as the one script of a
    /// nucleus, set in the font of the size below it.
    fn math_script_char(&mut self, n: Natural, sup: bool, class: i64, fam: i64, c: u32) {
        let by = self.size_font(((n.style >> 1) + 1).min(2));
        let font = self.family_font(by, fam).filter(|_| matches!(class, 0 | 7));
        let script = font.and_then(|f| self.font_metrics(f)?.char_box(c, self.font_size(f)?));
        let Some(b) = script else {
            *self.natural = None;
            return;
        };
        let (w, h, d) = (b.width + b.italic, b.height.max(0), b.depth.max(0));
        self.place_script(n, sup, w, h, d);
    }

    /// The end of a `{…}` script: the list it held, boxed.
    fn close_script_group(&mut self, outer: Natural) {
        let Some(mut n) = self.natural.filter(|n| n.script.is_none()) else {
            *self.natural = None;
            return;
        };
        let italic = self.prev_italic(n.math_prev);
        Self::end_atoms(&mut n);
        let size = n.along.extended_by(italic).known().zip(n.height.known()).zip(n.depth.known());
        match (size, outer.script) {
            (Some(((w, h), d)), Some(sup)) => self.place_script(outer, sup, w, h, d),
            _ => *self.natural = None,
        }
    }

    /// tex.web §§ 756-759: a script box of this size set after the nucleus
    /// of `n`, a character or a box, with its italic correction (but for a
    /// subscript alone) and `\scriptspace` (§ 720), shifted by the
    /// parameters of the math fonts of the nucleus' size. A script of the
    /// other kind after one sets both in a column.
    fn place_script(&mut self, mut n: Natural, sup: bool, w: Scaled, height: Scaled, depth: Scaled) {
        let mut size = [[w, height, depth]; 2];
        let mut flip = None;
        if let Some(r) = n.scripted.filter(|r| r.after == n.along && r.sup != sup) {
            (n.along, n.height, n.depth) = (r.before[0], r.before[1], r.before[2]);
            (n.math_prev, n.math_box) = (r.prev, r.boxed);
            size[usize::from(r.sup)] = r.size;
            flip = Some(r.sup);
        }
        let record = Scripted {
            sup,
            size: size[usize::from(sup)],
            before: [n.along, n.height, n.depth],
            after: n.along,
            prev: n.math_prev,
            boxed: n.math_box,
        };
        // A character nucleus, or a box one sitting the script by the
        // script font's drops (tex.web § 756).
        let char_nucleus = match (n.math_prev, n.math_box) {
            (Some(Some((_, nucleus, left))), _) => Some((nucleus, left)),
            (None, Some(_)) => None,
            _ => {
                *self.natural = None;
                return;
            }
        };
        let (here, below) = (n.style >> 1, ((n.style >> 1) + 1).min(2));
        let (here, below) = (self.size_font(here), self.size_font(below));
        let op = n.math_box.and_then(|b| b.op).filter(|_| char_nucleus.is_none());
        if let Some(op) = op.filter(|o| o.limits) {
            let present = [flip.is_some() || !sup, flip.is_some() || sup];
            let nucleus = n.math_box.expect("an operator nucleus");
            return self.place_limits(n, nucleus, op, size, present, record);
        }
        let drops = match n.math_box {
            Some(Nucleus { height: bh, depth: bd, .. }) if char_nucleus.is_none() => {
                let ss = self.family_font(below, 2);
                let mut sparam = |k| ss.and_then(|f| self.font_dimen(f, k)).and_then(|v| v.as_dimen());
                let (Some(sup_drop), Some(sub_drop)) = (sparam(18), sparam(19)) else {
                    *self.natural = None;
                    return;
                };
                (bh - sup_drop, bd + sub_drop)
            }
            _ => (0, 0),
        };
        let (sy, ex) = (self.family_font(here, 2), self.family_font(here, 3));
        let mut param = |k| sy.and_then(|f| self.font_dimen(f, k)).and_then(|v| v.as_dimen());
        // The shift up is `sup1` in display style, `sup2`, `sup3` where cramped; the shift down
        // `sub1`, `sub2` beside a superscript (§§ 757-759).
        let both = flip.is_some();
        let k = if n.display && n.style & 1 == 0 { 13 } else { 14 + usize::from(n.style & 1) };
        let (up, down) = (param(k), param(16 + usize::from(both)));
        let (Some(x_height), Some(up), Some(down)) = (param(5), up, down) else {
            *self.natural = None;
            return;
        };
        let (sup_box, sub_box) = (size[1], size[0]);
        let delta = match (char_nucleus, op) {
            (Some((nucleus, left)), _) => self.math_italic(nucleus, left, false),
            (_, Some(op)) => Dim::exact(op.italic),
            _ => Dim::exact(0),
        };
        let ss = self.dimen_parameter("scriptspace");
        let mut shift_up = drops.0.max(up).max(sup_box[2] + x_height.abs() / 4);
        let mut shift_down = drops.1.max(down);
        let mut cols = Dim::exact(w);
        if both {
            let Some(thick) = ex.and_then(|f| self.font_dimen(f, 8)?.as_dimen()) else {
                *self.natural = None;
                return;
            };
            let gap = (shift_up - sup_box[2]) - (sub_box[1] - shift_down);
            if gap < 4 * thick {
                shift_down = 4 * thick - (shift_up - sup_box[2]) + sub_box[1];
                let psi = (x_height * 4).abs() / 5 - (shift_up - sup_box[2]);
                if psi > 0 {
                    shift_up += psi;
                    shift_down -= psi;
                }
            }
            cols = Dim::exact(sub_box[0]).max(delta.extended_by(Dim::exact(sup_box[0])));
        } else {
            shift_down = shift_down.max(height - (x_height * 4).abs() / 5);
        }
        let (h, d) = match (both, sup) {
            (true, _) => (sup_box[1] + shift_up, sub_box[2] + shift_down),
            (_, true) => (height + shift_up, depth - shift_up),
            _ => (height - shift_down, depth + shift_down),
        };
        // A character's italic correction is a kern only before a superscript alone (§ 755);
        // an operator's box loses it before a subscript (§ 749).
        match op {
            None if sup && !both => n.along = n.along.extended_by(delta),
            Some(op) if !sup || both => n.along = n.along.reduced_by(Dim::exact(op.italic)),
            _ => {}
        }
        n.along = n.along.extended_by(cols).extended_by(ss);
        n.height = n.height.max(Dim::exact(h));
        n.depth = n.depth.max(Dim::exact(d));
        (n.math_prev, n.script, n.math_box) = (None, None, None);
        n.scripted = (!both).then_some(Scripted { after: n.along, ..record });
        *self.natural = Some(n);
    }

    /// tex.web §§ 750-751: an operator's limits, the superscript above it and the subscript
    /// below, each `clean_box`ed and centred in a column as wide as the widest, kept apart by
    /// `big_op_spacing1` … `big_op_spacing5` (family 3's parameters 9-13). The column replaces
    /// the operator in the list.
    fn place_limits(
        &mut self,
        mut n: Natural,
        y: Nucleus,
        op: Op,
        size: [[Scaled; 3]; 2],
        present: [bool; 2],
        record: Scripted,
    ) {
        let ex = self.size_font(n.style >> 1);
        let ex = self.family_font(ex, 3);
        let spacing: Option<Vec<Scaled>> =
            (9..=13).map(|k| ex.and_then(|f| self.font_dimen(f, k)?.as_dimen())).collect();
        let Some(&[s1, s2, s3, s4, s5]) = spacing.as_deref() else {
            *self.natural = None;
            return;
        };
        let ([zw, zh, zd], [xw, xh, xd]) = (size[0], size[1]);
        let mut width = op.width;
        let (mut height, mut depth) = (y.height, y.depth);
        if present[1] {
            width = width.max(xw);
            height += s5 + xh + xd + (s3 - xd).max(s1);
        }
        if present[0] {
            width = width.max(zw);
            depth += s5 + zh + zd + (s4 - zh).max(s2);
        }
        let [along, h, d] = op.before;
        let after = along.extended_by(Dim::exact(width));
        (n.along, n.height, n.depth) = (after, h.max(Dim::exact(height)), d.max(Dim::exact(depth)));
        (n.math_prev, n.script, n.math_box) = (None, None, None);
        let both = present[0] && present[1];
        n.scripted = (!both).then_some(Scripted { after, ..record });
        *self.natural = Some(n);
    }

    /// A character that is one of `chars` (an unknown digit): a box as wide
    /// as the widest and as narrow as the narrowest, each with any kern a
    /// character of the font may put before or after it. A ligature it may
    /// form leaves it unmetered.
    fn unknown_number_char(&mut self, c: u32, metrics: &crate::engine::tfm::Metrics, size: Scaled, chars: &str) {
        let mut kern = (0, 0);
        let mut boxes = Vec::new();
        for m in chars.chars().map(u32::from) {
            let hull = metrics
                .char_box(m, size)
                .zip(kern_hull(metrics, m, size, true))
                .zip(kern_hull(metrics, m, size, false));
            let Some(((b, before), after)) = hull else { return self.unmetered_char(c) };
            kern = (kern.0.min(before.0 + after.0), kern.1.max(before.1 + after.1));
            boxes.push(b);
        }
        self.end_word();
        let Some(mut n) = *self.natural else { return };
        let span = |f: fn(&crate::engine::tfm::CharBox) -> Scaled| {
            (boxes.iter().map(f).min().unwrap_or(0), boxes.iter().map(f).max().unwrap_or(0))
        };
        let (w, h, d) = (span(|b| b.width), span(|b| b.height), span(|b| b.depth));
        let sf = n.space_factor;
        n.character([Dim::range(w.0 + kern.0, w.1 + kern.1), Dim::range(h.0, h.1), Dim::range(d.0, d.1)]);
        n.para.breakpoints = n.para.breakpoints.saturating_add(1);
        n.pushed(Last::Char(None));
        n.space_factor = self.space_factor_after(c, sf);
        *self.natural = Some(n);
    }

    /// `n`'s pending character settled as if any character, or none, came
    /// next: its box and every kern it may get, so a path still setting a
    /// word joins one whose word ended without losing the sizes. `n` as it
    /// is where the next character may form a ligature with it, or the
    /// font is not known. A join reads the fork's bindings, where a font
    /// keeps the name and size it was loaded with (tex.web § 1257); one
    /// loaded since is not there.
    pub(crate) fn settled_for_join(&mut self, mut n: Natural) -> Natural {
        let Some((font, c)) = n.pending else { return n };
        let Some((metrics, size)) = self.font_metrics(font).zip(self.font_size(font)) else { return n };
        let Some((b, (lo, hi))) = metrics.char_box(c, size).zip(kern_hull(&metrics, c, size, false)) else { return n };
        n.pending = None;
        n.character([Dim::range(b.width + lo, b.width + hi), Dim::exact(b.height), Dim::exact(b.depth)]);
        n.para.items = None;
        // A boundary kern may end the word (tex.web § 1040).
        if n.tail[0] == Last::Char(None) && (lo, hi) == (0, 0) {
            n.tail[0] = Last::Char(Some((font, c)));
        } else if (lo, hi) != (0, 0) {
            n.tail = [Last::UNKNOWN; TAIL];
        }
        n
    }

    /// A character whose font satex has no metrics for, or which the font
    /// lacks: its box widens the list, but it is still a character node
    /// for `\lastskip` and it still sets the space factor (tex.web § 1034).
    fn unmetered_char(&mut self, c: u32) {
        self.end_word();
        let Some(mut n) = *self.natural else { return };
        let sf = n.space_factor;
        n.widen(true);
        n.space_factor = self.space_factor_after(c, sf);
        n.pushed(Last::Char(None));
        *self.natural = Some(n);
    }

    /// tex.web § 1034 `adjust_space_factor`.
    fn space_factor_after(&mut self, c: u32, sf: Option<i64>) -> Option<i64> {
        // A `\sfcode` satex could not follow leaves the space factor unknown.
        let code =
            self.char_code_known(crate::engine::builtins::CodeTable::Space, char::from_u32(c).unwrap_or('\0'))?;
        adjust_space_factor(code, sf)
    }

    /// A dimension parameter as an interval; unset it is zero (tex.web
    /// § 240: every parameter starts at zero).
    pub(crate) fn dimen_parameter(&mut self, name: &str) -> Dim {
        let sym = self.intern(name);
        match self.env.value(sym) {
            Value::Dimen(d) => Dim::exact(d),
            Value::Num { quantity: crate::engine::value::Quantity::Dimen, num } => Dim::range(num.lo, num.hi),
            Value::Unknown if self.env.get(sym).is_none() => Dim::exact(0),
            _ => Dim::ANY,
        }
    }

    /// tex.web § 1113 `append_italic_correction`: a kern of the last
    /// character's italic correction, and nothing where the tail is not a
    /// character or ligature.
    fn italic_correction(&mut self) {
        crate::analysis::observe::close_overhang(self);
        self.material = MATERIAL | BOXED;
        self.end_word();
        let Some(n) = *self.natural else { return };
        match n.tail[0] {
            Last::Char(Some((font, c))) => {
                let bx = self.font_size(font).zip(self.font_metrics(font)).and_then(|(z, m)| m.char_box(c, z));
                self.append_item(Item::Kern(bx.map(|b| b.italic)));
            }
            // A character whose italic correction is not known, or a tail
            // that may be one: the kern it adds is not known either.
            Last::Char(None) | Last::Unknown(_) => self.append_item(Item::Kern(None)),
            // The tail is no character, so `\/` appends nothing.
            _ => {}
        }
    }

    /// The word ends: its last character is settled and meets the font's
    /// right boundary character (tex.web § 1038 `wrapup`), unless a
    /// `\noboundary` came.
    pub(crate) fn end_word(&mut self) {
        // No look: whether a word waits is what a kept effect always needs (its stand's `word`).
        let Some((font, c)) = self.natural.peek().and_then(|n| n.pending) else { return };
        self.settle_char();
        let Some(mut n) = *self.natural else { return };
        if std::mem::take(&mut n.no_boundary) {
            *self.natural = Some(n);
            return;
        }
        let size = self.font_size(font);
        let step = self
            .font_metrics(font)
            .zip(size)
            .and_then(|(m, z)| Some((m.boundary_char()?, m, z)))
            .and_then(|(b, m, z)| m.lig_kern(c, b, z));
        match step {
            Some(crate::engine::tfm::LigKern::Kern(k)) => {
                n.along = n.along.extended_by(Dim::exact(k));
                n.pushed(Last::Kern(k));
                self.kp_push(&mut n.para.items, crate::engine::linebreak::Kp::Kern { w: k, explicit: false });
            }
            // A ligature with the boundary changes the word's last node in
            // a way not followed: its size and tail are not known.
            Some(crate::engine::tfm::LigKern::Lig { .. }) => {
                let sf = n.space_factor;
                n.para.items = None;
                n.widen(true);
                n.space_factor = sf;
                n.tail = [Last::UNKNOWN; TAIL];
                n.ligature = None;
            }
            None => {}
        }
        *self.natural = Some(n);
    }

    /// The character not yet counted goes onto the list: its box is added
    /// and `\/` can read its italic correction.
    fn settle_char(&mut self) {
        if self.native_settle(true) {
            return;
        }
        let Some(mut n) = *self.natural else { return };
        let Some((font, c)) = n.pending.take() else { return };
        let size = self.font_size(font);
        match self.font_metrics(font).zip(size).and_then(|(m, z)| m.char_box(c, z)) {
            Some(b) => {
                n.character([b.width, b.height, b.depth].map(Dim::exact));
                let lig = n.ligature.unwrap_or(crate::engine::linebreak::LIG_OPEN);
                self.kp_push(
                    &mut n.para.items,
                    crate::engine::linebreak::Kp::Box {
                        w: b.width,
                        h: b.height,
                        d: b.depth,
                        chr: Some((font, c)),
                        lig,
                    },
                );
                // tex.web § 1039: an empty discretionary follows `\hyphenchar`.
                match self.font_field(font, "hyphenchar") {
                    Value::Int(h) if h == i64::from(c) => {
                        self.kp_push(&mut n.para.items, crate::engine::linebreak::Kp::Disc(None, 0, None))
                    }
                    Value::Int(_) => {}
                    _ => n.para.items = None,
                }
                if n.tail[0] == Last::Char(None) {
                    n.tail[0] = Last::Char(Some((font, c)));
                }
            }
            None => {
                n.character([Dim::ANY; 3]);
                n.para.items = None;
            }
        }
        *self.natural = Some(n);
    }

    /// `\unskip`, `\unkern` or `\unpenalty` (tex.web § 1105): each takes
    /// away a last item of its own kind. Which kind is not told apart here.
    /// Before primitive `p`: where it may put items on the main vertical
    /// list other than through [`Machine::append_item`], or take them away
    /// (`\unskip` there may find the page builder took the item, tex.web
    /// § 1105), its last item is no longer known.
    /// Commands that put nothing on the current list, so its tail stays: `\setbox` (an
    /// assignment, tex.web § 1241), font and code assignments, messages (§ 1293), the
    /// document-level PDF objects (pdfTeX manual) and an `\immediate` file operation (§ 1375).
    pub(crate) fn appends_nothing(&self, p: crate::engine::builtins::Primitive) -> bool {
        use crate::engine::builtins::{Primitive as P, Syntax as S};
        match p {
            P::Write | P::Command(S::OpenOut | S::CloseOut) => self.prefixes.immediate,
            P::Command(
                S::SetBox
                | S::Interaction(_)
                | S::Token
                | S::Internal
                | S::FamilyFont
                | S::CopyFont { .. }
                | S::FontExpand
                | S::ReadLine
                | S::Font
                | S::FontText
                | S::PdfCatalog
                | S::PdfOutline
                | S::TwoTexts
                | S::UMathCharDef { .. }
                | S::SetFontId,
            ) => true,
            _ => false,
        }
    }

    pub(crate) fn forget_main_tail(&mut self, p: crate::engine::builtins::Primitive) {
        use crate::engine::builtins::Primitive as P;
        if !self.mode.meets(Modes::VERTICAL) || matches!(self.main_tail, Last::Unknown(_)) {
            return;
        }
        use crate::engine::tex::RegKind as K;
        // Assignments, groups, messages and what expands put nothing on a list.
        let quiet = crate::engine::builtins::expandable(p)
            || matches!(
                p,
                P::Mode(ModeCmd::Par)
                | P::Def { .. }
                | P::Let { .. }
                | P::Prefix(_)
                | P::BeginGroup
                | P::EndGroup
                | P::Defer(_)
                | P::Allocate(_)
                | P::Register(K::Count | K::Dimen | K::Skip | K::MuSkip | K::Toks)
                | P::RegisterDef(_)
                // `\parshape`, box dimensions, penalty arrays and code tables are assignments (§§ 1242-1248)
                | P::Special(_)
                | P::FontDef
                | P::Arith(_)
                | P::IntegerParameter
                | P::DimenParameter
                | P::GlueParameter { .. }
                | P::TokensParameter
                | P::CatcodeAssign
                | P::CharCode(_)
                | P::Message { .. }
                // streams: `\read` is an assignment (tex.web §§ 1225, 1275)
                | P::OpenIn
                | P::CloseIn
                | P::Read
                | P::Relax
                | P::LastItem(_)
                | P::FontParam(_)
                | P::FontIdent(_)
                | P::IgnoreSpaces
                // `\uppercase` gives tokens back
                | P::CaseShift(_)
                // `\penalty`, `\kern` and `\vskip` append their own item, which sets the tail,
                // and may read the one before it (`\vskip-\lastskip`, § 1017)
                | P::Typeset(crate::engine::builtins::Typeset::Number | crate::engine::builtins::Typeset::Dimen)
                | P::Mode(ModeCmd::Vertical(crate::engine::builtins::Material::Glue | crate::engine::builtins::Material::Fil(_)))
            );
        if !quiet && !self.appends_nothing(p) {
            self.main_tail = Last::UNKNOWN;
            self.main_depth = Dim::ANY;
        }
    }

    pub(crate) fn remove_item(&mut self, removed: Removed) {
        if removed == Removed::Glue {
            self.taken_space = self.open_spaces.pop();
        }
        self.end_word();
        let Some(mut n) = *self.natural else { return };
        // tex.web § 1105 in inline math: an item of that kind last in the
        // math list goes, which loses the list's size here; any other tail
        // stays.
        if self.mode.within(Modes::ANY_MATH) {
            let goes = matches!(
                (removed, n.tail[0]),
                (_, Last::Unknown(_))
                    | (Removed::Glue, Last::Glue(..))
                    | (Removed::Kern, Last::Kern(_))
                    | (Removed::Penalty, Last::Penalty(_))
            );
            if goes {
                *self.natural = None;
            }
            return;
        }
        let horizontal = self.list_kind();
        self.kp_pop(&mut n.para.items, removed, n.tail[0]);
        let taken = match (removed, n.tail[0]) {
            // What the tail is is not known, so neither is what went. The
            // size widens rather than staying as it was.
            (_, Last::Unknown(_)) => {
                match horizontal {
                    // tex.web § 1105: only glue, a kern or a penalty goes,
                    // so a horizontal list keeps its height and depth.
                    Some(true) => {
                        n.along = Dim::ANY;
                        n.para.breakpoints = u32::MAX;
                        n.para.awkward = true;
                        n.para.lost |= removed == Removed::Penalty;
                    }
                    Some(h) => {
                        n.widen(h);
                        // A forced break may be what went.
                        n.para.lost |= removed == Removed::Penalty;
                    }
                    None => {
                        *self.natural = None;
                        return;
                    }
                }
                n.tail = [Last::UNKNOWN; TAIL];
                n.held = n.held.saturating_sub(1);
                *self.natural = Some(n);
                return;
            }
            (Removed::Glue, Last::Glue(w, ..)) => w,
            (Removed::Kern, Last::Kern(w)) => Dim::exact(w),
            (Removed::Penalty, Last::Penalty(p)) => {
                // The paragraph's lines were set as if it broke there.
                n.para.lost |= p <= -10000;
                Dim::exact(0)
            }
            _ => return,
        };
        match horizontal {
            // Discarded after a forced break, so never counted.
            Some(true) if n.para.fresh => {}
            // tex.web § 668: the depth the item before it left is not kept,
            // so a vertical list only widens.
            Some(true) => n.along = n.along.reduced_by(taken),
            // A penalty has no size on a vertical list (tex.web § 668).
            Some(false) if removed == Removed::Penalty => {}
            // The glue or kern appended last: the list as it was before.
            Some(false) if let Some(before) = n.undone() => (n.along, n.depth, n.first) = before,
            // § 668: over glue or a kern (penalties between have no size) the depth
            // was zero, so the item added its width alone.
            Some(false)
                if (n.tail[1..].iter().find(|l| !matches!(l, Last::Penalty(_))))
                    .is_some_and(|l| matches!(l, Last::Glue(..) | Last::Kern(_))) =>
            {
                n.along = n.along.reduced_by(taken)
            }
            _ => {
                n.along = Dim::ANY;
                n.depth = Dim::ANY;
            }
        }
        if horizontal == Some(true) {
            n.drop_break();
        }
        n.popped();
        // tex.web § 1096: what is left may be a null paragraph again.
        if horizontal == Some(true) && matches!(n.tail[0], Last::Empty | Last::Unknown(_)) {
            n.prior = true;
        }
        *self.natural = Some(n);
    }

    /// `\lastskip`, `\lastkern` or `\lastpenalty` of a list whose last item
    /// is known: zero unless it is of that kind (tex.web § 424).
    pub(crate) fn last_value(&mut self, removed: Removed) -> Option<Value> {
        // The main vertical list: its last item, whether the page builder
        // took it or not. A penalty may have been the page break, which
        // makes it 10000 (tex.web § 1013), so `\lastpenalty` stays unknown.
        if self.mode == Modes::VERTICAL {
            return match (removed, self.main_tail) {
                (Removed::Penalty, Last::Penalty(_) | Last::Unknown(_)) => None,
                (_, tail) => tail.reads().value(removed),
            };
        }
        let n = (*self.natural)?;
        // tex.web §§ 1034-1036: the word being set is on the list already
        // and goes on after the expansion that asks, kerning with its next
        // character.
        let tail = if n.pending.is_some() { Last::Char(None) } else { n.tail[0] };
        tail.reads().value(removed)
    }
}

impl Machine<'_> {
    /// Unknown digits (see [`Machine::unknown_digits`]).
    pub(crate) fn unknown_digits_token(&mut self, span: Span) -> Token {
        let meaning = Meaning::Char(crate::engine::tex::UNKNOWN_CHAR, crate::engine::tex::Catcode::Other);
        if self.env.meaning(self.unknown_digits) != meaning {
            self.env.set(self.unknown_digits, crate::engine::env::Binding::builtin(meaning), true);
        }
        Token::new(Tok::Cs(self.unknown_digits), span)
    }

    /// Whether `sym` is one of the markers for unknown text.
    pub(crate) fn is_unknown_marker(&self, sym: Sym) -> bool {
        sym == self.unknown || self.is_unknown_digits(sym) || self.is_unknown_name(sym)
    }

    /// How many tokens text with unknown parts may stand for: unknown text
    /// may be empty or anything, unknown digits are at least one character.
    /// `None` as the upper end means no bound.
    pub(crate) fn text_length(&self, tokens: &[Token]) -> (usize, Option<usize>) {
        let mut min = 0;
        let mut bounded = true;
        for t in tokens {
            match t.tok {
                Tok::Cs(sym) if self.is_unknown_digits(sym) && !self.is_more_digits(sym) => {
                    min += 1;
                    bounded = false;
                }
                Tok::Cs(sym) if self.is_unknown_marker(sym) => bounded = false,
                _ => min += 1,
            }
        }
        (min, bounded.then_some(min))
    }

    pub(crate) fn has_unknown(&self, tokens: &[Token]) -> bool {
        tokens.iter().any(|t| match t.tok {
            Tok::Cs(sym) => self.is_unknown_marker(sym),
            _ => false,
        })
    }
}

/// What a box register holds, as far as the run knows (tex.web § 230).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BoxState {
    Void,
    HBox,
    VBox,
    Unknown,
}

impl Machine<'_> {
    fn box_sym(&mut self, n: i64) -> Sym {
        self.register_sym(crate::engine::tex::RegKind::Box, n)
    }

    /// The box register `n`: void until something is put in it.
    pub(crate) fn box_state(&mut self, n: i64) -> BoxState {
        let sym = self.box_sym(n);
        let value = self.env.get(sym).map(|b| b.value.clone());
        match value {
            // A `\setbox` through a number satex could not pin down may
            // have reached a register it has not seen written.
            None if self.any_register_written(crate::engine::tex::RegKind::Box, Some(n)) => BoxState::Unknown,
            None => BoxState::Void,
            Some(Value::Int(0)) => BoxState::Void,
            Some(Value::Int(1)) => BoxState::HBox,
            Some(Value::Int(2)) => BoxState::VBox,
            Some(_) => BoxState::Unknown,
        }
    }

    /// A write through a box number satex could not pin down: every box
    /// register may hold what was set, and one never set is no longer
    /// known to be void (tex.web §§ 1077, 1079).
    fn weaken_boxes(&mut self, global: bool) {
        self.weaken_registers(crate::engine::tex::RegKind::Box, None, Value::Unknown, global);
        self.weaken_box_dimens(None, global);
    }

    /// A write through a box register number known to lie in one of two
    /// intervals
    /// (tex.web § 1241): only those registers and their sizes may change.
    fn weaken_boxes_within(&mut self, within: [(i64, i64); 2], global: bool) {
        let range = within.map(|(lo, hi)| crate::engine::value::Num::range(lo, hi));
        self.weaken_registers(crate::engine::tex::RegKind::Box, Some(&range), Value::Unknown, global);
        let targets: Vec<Sym> = (self.bound_shaped("\u{4}box.", "").into_iter())
            .filter(|&s| {
                let name = self.name(s);
                name.strip_prefix("\u{4}box.")
                    .and_then(|rest| rest.rsplit_once('.'))
                    .and_then(|(_, n)| n.parse::<i64>().ok())
                    .is_some_and(|n| within.iter().any(|&(lo, hi)| lo <= n && n <= hi))
            })
            .collect();
        for sym in targets {
            self.env.set_value(sym, Value::Unknown, global);
        }
    }

    /// The same for `\wd`, `\ht` and `\dp`: `which` names one of them, or
    /// `None` all three.  A void box keeps its zeroes, which is what
    /// `alter_box_dimen` leaves them (tex.web § 1247).
    fn weaken_box_dimens(&mut self, which: Option<&str>, global: bool) {
        let prefix = match which {
            Some(which) => format!("\u{4}box.{which}."),
            None => "\u{4}box.".to_string(),
        };
        for sym in self.bound_shaped(&prefix, "") {
            self.env.set_value(sym, Value::Unknown, global);
        }
    }

    /// `\box`, `\copy`, `\unhbox` and relatives take the register's box.
    /// `take` leaves the register void, without a save-stack entry
    /// (tex.web § 1079 `box(cur_val):=null`).
    pub(crate) fn fetch_box(&mut self, n: Option<i64>, take: bool) -> BoxState {
        self.side_effects += 1;
        let Some(n) = n else {
            // A number satex could not pin down names any register, and
            // taking its box leaves that one void.
            if take {
                self.weaken_boxes(true);
            }
            return BoxState::Unknown;
        };
        self.note_box_use(Some(n));
        let state = self.box_state(n);
        self.fetched = if take {
            self.box_chars.remove(&n).unwrap_or_default()
        } else {
            self.box_chars.get(&n).cloned().unwrap_or_default()
        };
        if take {
            self.box_changed(Some(n), BoxState::Void);
        }
        state
    }

    /// Box register `register` now holds text set in these character ranges.
    fn set_box_chars(&mut self, register: Option<i64>, ranges: Vec<(u32, u32)>, global: bool) {
        self.side_effects += 1;
        let text = &mut self.out.facts.text;
        for &r in ranges.iter().filter(|r| r.0 < r.1) {
            if text.boxed.len() < self.cfg.limits.facts && text.boxed.last() != Some(&r) {
                text.boxed.push(r);
            }
        }
        self.note_box_use(register);
        let Some(n) = register else { return };
        let depth = self.env.depth();
        if global {
            // a global value outlives every group: nothing is put back (tex.web § 283)
            self.box_saves.retain(|s| s.1 != n);
        } else if depth > 0 && !self.box_saves.iter().any(|s| s.0 == depth && s.1 == n) {
            // the outer value is saved, not lost
            let old = self.box_chars.insert(n, ranges);
            self.box_saves.push((depth, n, old));
            return;
        }
        if let Some(old) = self.box_chars.insert(n, ranges) {
            self.drop_chars(old);
        }
    }

    /// tex.web § 283 `unsave` for the box registers set locally in the group that ended:
    /// their text the group set is lost.
    pub(crate) fn restore_box_chars(&mut self) {
        let depth = self.env.depth();
        while let Some((_, n, old)) = self.box_saves.pop_if(|s| s.0 > depth) {
            let lost = match old {
                Some(old) => self.box_chars.insert(n, old),
                None => self.box_chars.remove(&n),
            };
            if let Some(lost) = lost {
                self.drop_chars(lost);
            }
        }
    }

    /// A box register used or set: where paths parted or its number is not known, what was set
    /// so far may be held where this path cannot see it.
    fn note_box_use(&mut self, register: Option<i64>) {
        self.side_effects += 1;
        if register.is_none() || !self.exact() {
            self.box_inexact = self.out.facts.text.at.len() as u32;
        }
    }

    /// Text no register or open list holds any more: it never reaches the page. Only text set
    /// since every box use was certain, so no other path holds it.
    fn drop_chars(&mut self, ranges: Vec<(u32, u32)>) {
        let held = |r: &(u32, u32), all: &[(u32, u32)]| all.iter().any(|h| h.0 < r.1 && r.0 < h.1);
        if !self.exact() {
            return;
        }
        for r in ranges {
            if r.0 >= r.1
                || r.0 < self.box_inexact
                || held(&r, &self.carried_chars)
                || held(&r, &self.fetched)
                || self.box_chars.values().any(|v| held(&r, v))
            {
                continue;
            }
            let text = &mut self.out.facts.text;
            if text.dropped.len() < self.cfg.limits.facts {
                text.dropped.push(r);
            }
        }
    }

    /// The text set from `from` to `now` but in the boxes set aside on the way.
    fn own_chars(&self, from: u32, now: u32) -> Vec<(u32, u32)> {
        let (mut out, mut at) = (Vec::new(), from);
        let first = self.aside.partition_point(|a| a.1 <= from);
        for &(a, b) in self.aside[first..].iter().take_while(|a| a.0 < now) {
            if a > at {
                out.push((at, a));
            }
            at = at.max(b);
        }
        if at < now {
            out.push((at, now));
        }
        out
    }

    /// What a box made from `from` to `now` holds, in the order of its list:
    /// boxes made earlier and used in it first, then what was set in it and
    /// the boxes made in it, as set.
    fn gather_chars(&mut self, nest: &Nest, now: u32) -> Vec<(u32, u32)> {
        let from = nest.from;
        // the boxes used in it since it opened: those before travel with the enclosing box
        let carried = self.carried_chars.split_off((nest.carried as usize).min(self.carried_chars.len()));
        let (mut ranges, mut within): (Vec<_>, Vec<_>) = carried.into_iter().partition(|r| r.0 < from);
        // no text of its own, boxes made before used in it, rules both ways at its place: a frame around them
        let text = &mut self.out.facts.text;
        let ruled = |k| text.rules.iter().rev().take_while(|r| r.0 == from).any(|r| r.1 == k);
        if from == now
            && ruled(crate::analysis::facts::Rule::Vertical)
            && ruled(crate::analysis::facts::Rule::Horizontal)
            && let (Some(a), Some(b)) = (ranges.iter().map(|r| r.0).min(), ranges.iter().map(|r| r.1).max())
            && text.frames.last() != Some(&(a, b))
            && text.frames.len() < self.cfg.limits.facts
        {
            text.frames.push((a, b));
        }
        within.extend(self.own_chars(from, now));
        within.sort_by_key(|r| r.0);
        ranges.extend(within);
        ranges
    }

    /// The text from `from` to `now` went into a register, not the enclosing list.
    fn set_aside(&mut self, mut from: u32, now: u32) {
        while let Some(&(a, _)) = self.aside.last().filter(|l| l.1 > from) {
            self.aside.pop();
            from = from.min(a);
        }
        self.aside.push((from, now));
    }

    /// A box's text reached the list: the page when no box encloses the
    /// list, else it travels with the enclosing box.
    fn place_chars(&mut self, ranges: Vec<(u32, u32)>, inside: bool) {
        if inside {
            self.carried_chars.extend(ranges);
        } else {
            let mut all = std::mem::take(&mut self.carried_chars);
            all.extend(ranges);
            self.out.facts.text.placed.extend(all.into_iter().filter(|r| r.0 < r.1));
        }
    }

    /// A register changed in place, as `\box` and `\vsplit` change it.
    fn box_changed(&mut self, n: Option<i64>, state: BoxState) {
        // tex.web § 1079 saves nothing, so the change outlives its group.
        let Some(n) = n else { return self.weaken_boxes(true) };
        if self.box_state(n) == state {
            return;
        }
        let sym = self.box_sym(n);
        self.env.set_value_in_place(sym, box_value(state));
        self.reset_box_dimens(n);
    }

    /// `\setbox`: a register assignment (tex.web § 1077).
    pub(crate) fn set_box(
        &mut self,
        register: Option<i64>,
        state: BoxState,
        global: bool,
        within: Option<[(i64, i64); 2]>,
    ) {
        let Some(n) = register else {
            return match within {
                Some(range) => self.weaken_boxes_within(range, global),
                None => self.weaken_boxes(global),
            };
        };
        let sym = self.box_sym(n);
        self.env.set_value(sym, box_value(state), global);
        for dimen in BOX_SLOTS {
            let key = self.intern(&format!("\u{4}box.{dimen}.{n}"));
            self.env.set_value(key, Value::Unknown, global);
        }
    }

    fn set_box_first(&mut self, register: Option<i64>, first: Dim) {
        self.set_box_slot(register, "first", first.value());
    }

    /// A vbox's list as `\unvbox` finds it: first height, natural height
    /// and depth, whatever it was packed to (§ 1110).
    fn set_box_natural(&mut self, register: Option<i64>, first: Dim, [h, d]: [Dim; 2]) {
        self.set_box_first(register, first);
        self.set_box_slot(register, "nh", h.value());
        self.set_box_slot(register, "nd", d.value());
    }

    /// What register `register`'s vbox holds: nothing (`None`), or one
    /// line, an hbox (tex.web § 889).
    fn set_box_line(&mut self, register: Option<i64>, line: Option<Line>) {
        self.set_box_slot(register, "one", Value::Int(i64::from(line.is_some())));
        if let Some((w, h, d, kern, sum)) = line {
            self.set_box_slot(register, "lw", Value::Dimen(w));
            self.set_box_slot(register, "lh", Value::Dimen(h));
            self.set_box_slot(register, "ld", Value::Dimen(d));
            self.set_box_slot(register, "lmk", kern.map_or(Value::Unknown, Value::Dimen));
            self.set_box_slot(register, "ln", sum.map_or(Value::Unknown, Value::Dimen));
        }
    }

    /// What register `n` holds where recorded: a vbox of nothing
    /// (`Some(None)`) or of one line, or an hbox that is a line.
    pub(crate) fn box_line(&mut self, n: Option<i64>) -> Option<Option<Line>> {
        let n = n?;
        let slot = |m: &mut Self, which: &str| {
            let key = m.intern(&format!("\u{4}box.{which}.{n}"));
            m.env.value(key)
        };
        match slot(self, "one") {
            Value::Int(0) => Some(None),
            Value::Int(1) => {
                let [w, h, d] = ["lw", "lh", "ld"].map(|k| slot(self, k).as_dimen());
                let [kern, sum] = ["lmk", "ln"].map(|k| slot(self, k).as_dimen());
                Some(Some((w?, h?, d?, kern, sum)))
            }
            _ => None,
        }
    }

    fn set_box_slot(&mut self, register: Option<i64>, which: &str, value: Value) {
        let Some(n) = register else { return };
        let key = self.intern(&format!("\u{4}box.{which}.{n}"));
        self.env.set_value_in_place(key, value);
    }

    /// An hbox's last item, which `\unhbox` uncovers for `\unskip` and
    /// relatives (tex.web §§ 1105, 1110). Glue, a kern, a penalty, or
    /// neither (empty toks); joins of different ones read as unknown.
    fn set_box_last(&mut self, register: Option<i64>, last: Last) {
        let Some(n) = register else { return };
        let value = last.discardable().unwrap_or(match last {
            Last::Other | Last::Char(_) | Last::Box | Last::HBox(_) | Last::VBox | Last::Node(_) => {
                Value::Toks(Rc::from([]))
            }
            // Not known: what an earlier box in the register ended with
            // no longer holds.
            _ => Value::Unknown,
        });
        let key = self.intern(&format!("\u{4}box.last.{n}"));
        self.env.set_value_in_place(key, value);
        // The type of a node only `\lastnodetype` tells apart.
        let node = if let Last::Node(t) = last { Value::Int(t.into()) } else { Value::Unknown };
        self.set_box_slot(register, "node", node);
        // Which of the others: `\lastbox` after `\unvbox` takes an hbox, a row with its columns.
        let item = match last {
            Last::Char(_) => Value::Int(ITEM_CHAR),
            Last::Other => Value::Int(ITEM_OTHER),
            Last::Box | Last::HBox(None) => Value::Int(ITEM_HBOX),
            Last::HBox(Some(cols)) => Value::Int(cols.into()),
            Last::VBox => Value::Int(ITEM_VBOX),
            _ => Value::Unknown,
        };
        self.set_box_slot(register, "item", item);
        self.set_box_slot(register, "lig", Value::Unknown);
    }

    /// Whether register `n`'s list holds no forced break.
    fn box_calm(&mut self, n: Option<i64>) -> bool {
        n.is_some_and(|n| {
            let key = self.intern(&format!("\u{4}box.calm.{n}"));
            self.env.value(key) == Value::Int(1)
        })
    }

    /// How many items register `n`'s vbox holds at least.
    fn box_held(&mut self, n: Option<i64>) -> u8 {
        let Some(n) = n else { return 0 };
        let key = self.intern(&format!("\u{4}box.held.{n}"));
        self.env.value(key).as_int().and_then(|k| u8::try_from(k).ok()).unwrap_or(0)
    }

    fn set_box_calm(&mut self, register: Option<i64>) {
        self.set_box_slot(register, "calm", Value::Int(1));
    }

    /// What a box set from register `n`'s keeps of its list: its last
    /// item, whether it holds no forced break, and how many items.
    fn box_kept(&mut self, n: Option<i64>) -> ([Last; TAIL], bool, u8) {
        (self.box_window(n), self.box_calm(n), self.box_held(n))
    }

    /// The glue, kerns and penalties right under the list's last item, which `\unskip` and
    /// its like uncover one by one after `\unvbox` or `\unhbox` (tex.web §§ 1105, 1110).
    /// The slots are unknown from the first other item on (`set_box` reset them).
    fn set_box_under(&mut self, register: Option<i64>, tail: [Last; TAIL]) {
        for (k, value) in tail.iter().enumerate().skip(1).map_while(|(k, l)| Some((k, l.discardable()?))) {
            self.set_box_slot(register, &format!("u{k}"), value);
        }
    }

    /// The tail `\unvbox` or `\unhbox` of register `n` leaves: its list's last item over
    /// what [`Self::set_box_under`] kept, unknown past that.
    fn box_window(&mut self, n: Option<i64>) -> [Last; TAIL] {
        let mut tail = [Last::UNKNOWN; TAIL];
        tail[0] = self.box_last(n);
        for (k, slot) in tail.iter_mut().enumerate().skip(1) {
            let key = n.map(|n| self.intern(&format!("\u{4}box.u{k}.{n}")));
            match key.and_then(|key| Last::stored(self.env.value(key))) {
                Some(last) => *slot = last,
                None => break,
            }
        }
        tail
    }

    fn carry_last(&mut self, context: BoxContext, (tail, calm, held): ([Last; TAIL], bool, u8)) {
        let last = tail[0];
        if let BoxContext::Set { register, .. } = context {
            self.set_box_last(register, last);
            self.set_box_under(register, tail);
            if calm {
                self.set_box_calm(register);
            }
            if held > 0 {
                self.set_box_slot(register, "held", Value::Int(held.into()));
            }
        }
    }

    fn box_last(&mut self, n: Option<i64>) -> Last {
        let Some(n) = n else { return Last::UNKNOWN };
        let key = self.intern(&format!("\u{4}box.last.{n}"));
        match self.env.value(key) {
            Value::Toks(t) if t.is_empty() => {
                let key = self.intern(&format!("\u{4}box.node.{n}"));
                let item = self.intern(&format!("\u{4}box.item.{n}"));
                match (self.env.value(key), self.env.value(item)) {
                    (Value::Int(t), _) => Last::Node(t as i8),
                    (_, Value::Int(ITEM_CHAR)) => Last::Char(None),
                    // `Other` may be a box of unknown kind.
                    (_, Value::Int(ITEM_OTHER)) => Last::Other,
                    (_, Value::Int(ITEM_HBOX)) => Last::HBox(None),
                    (_, Value::Int(ITEM_VBOX)) => Last::VBox,
                    (_, Value::Int(cols)) => u16::try_from(cols).map_or(Last::UNKNOWN, |c| Last::HBox(Some(c))),
                    _ => Last::UNKNOWN,
                }
            }
            value => Last::stored(value).unwrap_or(Last::UNKNOWN),
        }
    }

    /// A box dimension as stored: `Env::value` reads an interval as unknown.
    fn box_slot(&mut self, key: Sym) -> Value {
        match self.env.num(key) {
            Some((quantity @ crate::engine::value::Quantity::Dimen, num)) => Value::from_num(quantity, num),
            _ => self.env.value(key),
        }
    }

    /// A length register `n` records (`first`: the height of the first box
    /// of its vertical list, the width along its horizontal one).
    fn box_dim_slot(&mut self, n: Option<i64>, which: &str) -> Option<Dim> {
        let n = n?;
        let key = self.intern(&format!("\u{4}box.{which}.{n}"));
        match self.box_slot(key) {
            Value::Dimen(d) => Some(Dim::exact(d)),
            Value::Num { quantity: crate::engine::value::Quantity::Dimen, num } => Some(Dim::range(num.lo, num.hi)),
            _ => None,
        }
    }

    /// The width, height and depth of box register `n`, each within what
    /// is known of it.
    pub(crate) fn box_dims(&mut self, n: Option<i64>) -> [Dim; 3] {
        let Some(n) = n else { return [Dim::ANY; 3] };
        // tex.web § 420: a void box reads as zero in all three.
        if self.box_state(n) == BoxState::Void {
            return [Dim::exact(0); 3];
        }
        ["wd", "ht", "dp"].map(|which| {
            let key = self.intern(&format!("\u{4}box.{which}.{n}"));
            match self.box_slot(key) {
                Value::Dimen(d) => Dim::exact(d),
                Value::Num { quantity: crate::engine::value::Quantity::Dimen, num } => Dim::range(num.lo, num.hi),
                _ => Dim::ANY,
            }
        })
    }

    /// What `hpack` and `vpack` found, kept as the interval it is: a
    /// length satex could not follow is never written down as zero.
    fn set_box_dims(&mut self, register: Option<i64>, dims: [Dim; 3]) {
        let Some(n) = register else { return self.weaken_box_dimens(None, true) };
        if self.box_state(n) == BoxState::Void {
            return;
        }
        for (which, dim) in ["wd", "ht", "dp"].into_iter().zip(dims) {
            let key = self.intern(&format!("\u{4}box.{which}.{n}"));
            self.env.set_value_in_place(key, dim.value());
        }
    }

    fn reset_box_dimens(&mut self, n: i64) {
        for dimen in BOX_SLOTS {
            let key = self.intern(&format!("\u{4}box.{dimen}.{n}"));
            if self.env.get(key).is_some() {
                self.env.set_value_in_place(key, Value::Unknown);
            }
        }
    }

    /// `\wd`, `\ht`, `\dp` (tex.web § 420): zero for a void box; what an
    /// assignment gave it, or unknown, otherwise.
    pub(crate) fn box_dimen(&mut self, which: &str, n: Option<i64>) -> Option<Value> {
        let n = n?;
        match self.box_state(n) {
            BoxState::Void => Some(Value::Dimen(0)),
            _ => {
                let key = self.intern(&format!("\u{4}box.{which}.{n}"));
                match self.box_slot(key) {
                    // tex.web §§ 649, 668: `hpack` starts height and depth
                    // at zero and takes the maximum, `vpack` the width, so
                    // the bound `set_box_dims` kept is what the test gets.
                    Value::Unknown => None,
                    value => Some(value),
                }
            }
        }
    }

    /// `\wd⟨n⟩=⟨dimen⟩` (tex.web § 1247): a void box is left alone, and the
    /// change is made in place, as `\box` makes its own.
    pub(crate) fn set_box_dimen(&mut self, which: &str, n: Option<i64>, value: Option<i64>) {
        let Some(n) = n else { return self.weaken_box_dimens(Some(which), true) };
        match self.box_state(n) {
            BoxState::Void => {}
            state => {
                let key = self.intern(&format!("\u{4}box.{which}.{n}"));
                let value = if state == BoxState::Unknown {
                    Value::Unknown
                } else {
                    value.map_or(Value::Unknown, Value::Dimen)
                };
                self.env.set_value_in_place(key, value);
            }
        }
    }
}

fn box_value(state: BoxState) -> Value {
    match state {
        BoxState::Void => Value::Int(0),
        BoxState::HBox => Value::Int(1),
        BoxState::VBox => Value::Int(2),
        BoxState::Unknown => Value::Unknown,
    }
}

/// [`Nest::part`] of a math group that is a script.
const SCRIPT_GROUP: u8 = 0xff;
/// The `part` of a math group that is an accent's nucleus.
const ACCENT_GROUP: u8 = 0xfe;

/// The kerns the font may put on one side of `c`, `before` it or after,
/// from any character or the boundary; 0 for a neighbour that is none.
/// `None` where a ligature may form there instead.
fn kern_hull(metrics: &crate::engine::tfm::Metrics, c: u32, size: Scaled, before: bool) -> Option<(Scaled, Scaled)> {
    use crate::engine::tfm::LigKern;
    let (lo, hi) = metrics.char_range();
    let others = (lo.max(0)..=hi.max(0)).filter_map(|x| u32::try_from(x).ok());
    let mut steps: Box<dyn Iterator<Item = Option<LigKern>>> = match before {
        true => Box::new(others.map(|x| metrics.lig_kern(x, c, size)).chain([metrics.left_boundary(c, size)])),
        false => Box::new(
            others
                .map(|x| metrics.lig_kern(c, x, size))
                .chain([metrics.boundary_char().and_then(|x| metrics.lig_kern(c, x, size))]),
        ),
    };
    steps.try_fold((0, 0), |(a, b), step| match step {
        Some(LigKern::Lig { .. }) => None,
        Some(LigKern::Kern(k)) => Some((a.min(k), b.max(k))),
        None => Some((a, b)),
    })
}

/// tex.web § 1034 `adjust_space_factor`: the space factor after a character of `\sfcode` `code`.
pub(crate) fn adjust_space_factor(code: i64, sf: Option<i64>) -> Option<i64> {
    match (code, sf) {
        (1000, _) => Some(1000),
        (0, sf) => sf,
        (code, _) if code < 1000 => Some(code),
        (_, Some(sf)) if sf < 1000 => Some(1000),
        (code, Some(_)) => Some(code),
        (_, None) => None,
    }
}

/// tex.web §§ 1043-1044: interword glue at space factor `sf` from the normal glue, `\xspaceskip`
/// (`None` when zero) and the font's extra space.
pub(crate) fn interword(
    normal: crate::engine::value::Glue,
    xspace: Option<crate::engine::value::Glue>,
    extra: Scaled,
    sf: i64,
) -> crate::engine::value::Glue {
    if sf == 1000 {
        return normal;
    }
    if sf >= 2000
        && let Some(x) = xspace
    {
        return x;
    }
    let mut g = normal;
    if sf >= 2000 {
        g.width += extra;
    }
    g.stretch.amount = crate::engine::scan::xn_over_d(g.stretch.amount, sf, 1000).0;
    g.shrink.amount = crate::engine::scan::xn_over_d(g.shrink.amount, 1000, sf).0;
    g
}

#[cfg(test)]
mod tests {
    use super::Dim;

    /// TeX keeps a length in a 32-bit word (tex.web § 461 checks only a scan); satex holds it in an
    /// i64 interval. A sum past the word is "any length" (the sound over-approximation), never a
    /// panic: an unknown glue width can reach the i64 ends, and a box adding two of them up once
    /// crashed `hpack` with an overflow on the newest TeX Live.
    #[test]
    fn lengths_past_the_word_are_any_and_sums_saturate() {
        let huge = Dim::exact(i64::MAX);
        assert!(huge.is_any());
        assert!(Dim { lo: i64::MAX, hi: i64::MAX }.extended_by(Dim { lo: i64::MAX, hi: i64::MAX }).is_any());
        assert!(Dim { lo: i64::MIN, hi: i64::MIN }.reduced_by(Dim { lo: i64::MAX, hi: i64::MAX }).is_any());
        assert_eq!(Dim::exact(3).extended_by(Dim::exact(4)), Dim::exact(7));
    }
}
