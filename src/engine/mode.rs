//! TeX's modes (tex.web §§ 211-213): what `\ifvmode`, `\ifhmode`, `\ifmmode`
//! and `\ifinner` ask. The run keeps the set of modes it may be in and joins
//! paths that disagree to their union. A test decides only when every mode in
//! the set answers alike. A group that begins its own list saves the modes
//! around it (tex.web § 216 `push_nest`) and restores them at `pop_nest`.

use std::rc::Rc;

use crate::analysis::facts::{Overfull, Severity, Wide};
use crate::analysis::machine::{Machine, Step};
use crate::engine::builtins::{BoxCmd, Cond, Material, ModeCmd, Primitive};
use crate::engine::env::GroupKind;
use crate::engine::exec::Names;
use crate::engine::linebreak::{EJECT_PENALTY, INF_PENALTY};
use crate::engine::tex::{Catcode, Meaning, Span, Sym, Tok, Token};
use crate::engine::value::{GlueHull, Scaled, Value};

/// A set of TeX's six modes (tex.web § 211).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash, serde::Serialize, serde::Deserialize)]
pub struct Modes(u8);

impl Modes {
    pub const NONE: Modes = Modes(0);
    /// The set as [`Modes::of_bits`] reads it.
    pub(crate) fn bits(self) -> u8 {
        self.0
    }
    pub(crate) fn of_bits(bits: u8) -> Modes {
        Modes(bits)
    }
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
pub type BoxTarget = (Option<i64>, bool, Option<[(i64, i64); 2]>);
/// What the end of a group does: its code, its part and the register it fills.
pub type GroupEnd = (Option<u8>, u8, Option<BoxTarget>);
/// Width, height and depth `\unskip`/`\unkern` restore.
type Undo = (Dim, Dim, First);

/// The first item's height on a vertical list (tex.web § 1087). Lists that hold an item and lists that hold none yet
/// join without mixing: the next item is first on the latter alone.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct First {
    /// What the first item gives where there is one: a box or rule its height, anything else zero.
    height: Option<Dim>,
    /// Whether the list surely holds an item.
    held: bool,
}

impl First {
    pub fn of(height: Dim) -> First {
        First { height: Some(height), held: true }
    }

    /// An item giving `height` goes onto the list: first where the list may hold none.
    fn take(&mut self, height: Dim) {
        self.may_take(height);
        self.held = true;
    }

    /// [`First::take`] of an item that may be nothing.
    fn may_take(&mut self, height: Dim) {
        if !self.held {
            self.height = Some(self.height.map_or(height, |h| h.join(height)));
        }
    }

    fn join(self, other: First) -> First {
        let height = match (self.height, other.height) {
            (Some(a), Some(b)) => Some(a.join(b)),
            (a, b) => a.or(b),
        };
        First { height, held: self.held && other.held }
    }

    /// Whether the list surely holds an item.
    pub fn is_held(self) -> bool {
        self.held
    }

    /// Whether the list may hold an item.
    fn may_be(self) -> bool {
        self.height.is_some()
    }

    /// The height a `\vtop` of the list takes, zero for an empty one.
    fn value(self) -> Dim {
        let zero = Dim::exact(0);
        self.height.map_or(zero, |h| if self.held { h } else { h.join(zero) })
    }
}

/// What a group saved of the semantic nest.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Nest {
    /// The modes, and the modes of the enclosing list, before the group.
    pub mode: Modes,
    pub list: Modes,
    /// tex.web § 269; `None` where paths disagree.
    pub code: Option<u8>,
    /// Whether its end restores every mode. A math group `{…}` gives back only math.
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
    pub material: u16,
    /// The enclosing list's natural size, and whether the box joins it at its end (tex.web § 1076 `box_end`).
    pub natural: Option<Natural>,
    pub placed: bool,
    /// How many characters the document had set when the group opened.
    pub from: u32,
    /// How many box-use ranges existed when it opened: later ones are its own.
    pub carried: u32,
    /// How many literals existed when it opened: later ones are in it.
    pub literals: u32,
    /// How many whatsits waited for the shipout when it opened: the `\write`s after are in it.
    #[serde(default)]
    pub writes: u32,
    /// An `\halign`'s rows, or a `\noalign` in one.
    pub align: Option<Align>,
    /// How many conditionals were open when the group opened.
    pub conds: u32,
    /// The enclosing list's `\prevgraf`, restored at its end (tex.web §§ 216, 1244).
    #[serde(default)]
    pub graf: Option<crate::engine::value::Num>,
    /// The looks at `natural` when the group opened ([`Looked`]).
    #[serde(default)]
    pub looks: Looks,
    /// The direction of the box the group makes (LuaTeX), `None` where it is not known.
    #[serde(default)]
    pub direction: Option<i64>,
    /// How many spaces waited for material on the enclosing lists ([`crate::analysis::machine::Machine::spaces_wait`]),
    /// where the group opened a list of its own.
    #[serde(default)]
    pub spaces: Option<u32>,
}

/// A count of looks at the list's size, and of all at the list ([`crate::analysis::machine::Machine::list_looks`]), not part of what the group saved: any two compare equal.
#[derive(Clone, Copy, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Looks(pub u64, pub u64);

impl PartialEq for Looks {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// What an `\halign` or `\valign` keeps while its rows go onto the enclosing list
/// (tex.web §§ 770, 799).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Align {
    /// The `\tabskip` glue before the first column and after the last (§ 778).
    pub tabskip: Dim,
    /// The widest cell, once a row ended (§ 801).
    pub widest: Option<Dim>,
    /// A row has more than one column, whose widths are not followed.
    pub columns: bool,
    /// The width, when every cell was set with its template (tex.web §§ 789-791) and is followed: its columns and the `\tabskip` glue between them, summed (§ 801).
    pub exact: Option<Dim>,
    /// A `\valign` (§ 774): its cells are vertical lists and its rows columns, whose sizes are not followed.
    #[serde(default)]
    pub vertical: bool,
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
            vertical: self.vertical || other.vertical,
        }
    }
}

/// The modes of an alignment's list: rows and cells.
const ALIGN_MODES: Modes = Modes(Modes::INTERNAL_VERTICAL.0 | Modes::RESTRICTED_HORIZONTAL.0);

/// The register a box goes into that goes to `a` on one path and to `b` on the other: one of theirs, or none.
fn join_targets(a: Option<BoxTarget>, b: Option<BoxTarget>) -> Option<BoxTarget> {
    if a == b {
        return a;
    }
    let mut parts: Vec<(i64, i64)> = Vec::new();
    let mut any = false;
    for (register, _, within) in [a, b].into_iter().flatten() {
        match (register, within) {
            (Some(n), _) => parts.push((n, n)),
            (None, Some(within)) => parts.extend(within),
            (None, None) => any = true,
        }
    }
    parts.sort_unstable();
    parts.dedup();
    let rest = parts.get(1..).filter(|r| !r.is_empty()).unwrap_or(&parts);
    let hull = rest.iter().copied().reduce(|x, y| (x.0.min(y.0), x.1.max(y.1)));
    let within = parts.first().copied().zip(hull).filter(|_| !any).map(|(first, rest)| [first, rest]);
    Some((None, [a, b].into_iter().flatten().any(|t| t.1), within))
}

impl Nest {
    /// What its end does: paths that differ in it run other code there.
    pub fn end(&self) -> GroupEnd {
        (self.code, self.part, self.target)
    }

    pub fn join(self, other: Nest) -> Nest {
        // One path puts the box on the list and the other in a register: what the list then holds is not known.
        let apart = self.target.is_some() != other.target.is_some();
        Nest {
            mode: self.mode.union(other.mode),
            list: self.list.union(other.list),
            code: if self.code == other.code { self.code } else { None },
            level: self.level || other.level,
            part: self.part.max(other.part),
            target: join_targets(self.target, other.target),
            shift: if self.shift == other.shift { self.shift } else { Dim::ANY },
            to: if self.to == other.to { self.to } else { Packing::To(Dim::ANY) },
            material: self.material | other.material | if apart { MATERIAL | BOXED } else { 0 },
            natural: join_natural(self.natural, other.natural).filter(|_| !apart),
            placed: self.placed && other.placed,
            from: self.from.min(other.from),
            carried: self.carried.min(other.carried),
            literals: self.literals.min(other.literals),
            spaces: self.spaces.zip(other.spaces).map(|(a, b)| a.min(b)),
            writes: self.writes.min(other.writes),
            conds: self.conds.min(other.conds),
            graf: self.graf.zip(other.graf).map(|(a, b)| a.join(&b)),
            align: match (self.align, other.align) {
                (Some(a), Some(b)) => Some(a.join(b)),
                _ => None,
            },
            // No record began at this count: the joined list counts as looked at.
            looks: Looks(u64::MAX, u64::MAX),
            direction: self.direction.filter(|_| self.direction == other.direction),
        }
    }
}

/// A length known only within an interval. `hpack` (tex.web § 649) and `vpack` (§ 668) sum the items. An item satex cannot follow widens the interval, never drops out.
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
    /// The top of the lattice: any 32-bit length. Lists and `\advance` add past `\maxdimen` unchecked (tex.web §§ 656, 668, 1238); only a scan checks it (§ 461).
    pub const ANY: Dim = Dim { lo: crate::engine::value::WORD_MIN, hi: crate::engine::value::WORD_MAX };

    pub const fn exact(v: Scaled) -> Dim {
        Dim::bounded(v, v)
    }

    /// A sum past the word wraps, which is not modeled: any length then.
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
    /// tex.web § 679: the glue past a depth `d` and a height `h`: `\baselineskip`, or `d+\lineskip+h` where that is below `\lineskiplimit`.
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

/// The lines a paragraph made at its forced breaks (tex.web §§ 813-890), as the vertical list `post_line_break` builds them, and the line being set.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Para {
    /// How many lines, at least and at most.
    pub(crate) lines: (u32, u32),
    /// The lines' vertical list, as `vpack` sums it (tex.web § 668): length to the last box's baseline, and its depth. Its first height and `\prevdepth` are the paragraph's `first` and `prev_depth`.
    pub(crate) along: Dim,
    depth: Dim,
    /// Line parameters `line_break` reads at `\par`: they must not change before.
    shape: u64,
    /// The lines are not followed.
    pub(crate) lost: bool,
    /// A line before may not be `decent_fit` (tex.web § 817): `\adjdemerits` may favour another break.
    pub(crate) rough: bool,
    /// Legal breakpoints (tex.web § 831) on the current line, or more.
    breakpoints: u32,
    /// The vertical list's tail before the lines: `\parskip`, or empty.
    below: Last,
    /// Glue came on the current line: later words may hyphenate (tex.web §§ 866, 894).
    glued: bool,
    /// Breakpoints the characters after that glue added: a box or rule right after them takes them back (tex.web § 899).
    #[serde(default)]
    hyph: u32,
    /// The line may hold a break better than none: a negative penalty, or a negative or unknown infinite stretch (tex.web § 859).
    awkward: bool,
    /// After a forced break, glue, kerns and penalties that follow are discarded (tex.web § 879).
    fresh: bool,
    /// The current line's items, for the line breaker
    /// ([`crate::engine::linebreak`]); `None` where not followed.
    pub(crate) items: Option<u32>,
    /// The last line's fitness class (tex.web § 817).
    pub(crate) fit: u8,
    /// On an empty page, the `\topskip` the first box or line is topped up to (tex.web § 1001).
    top: Option<Dim>,
    /// The recorded vertical list the lines go onto, `\parskip` on it
    /// (tex.web § 1091); `None` where not followed.
    #[serde(default)]
    vlist: Option<u32>,
    /// Its first line would be the box after the list's last forced break: none comes where it ends empty (§ 1096).
    #[serde(default)]
    led: bool,
    /// A box or rule wider than the lines: that finding covers its overfull line.
    #[serde(default)]
    pub(crate) wide: bool,
    /// What may follow the last line, which is then no tail (tex.web § 655).
    #[serde(default)]
    moved: Option<Last>,
    /// What its words are hyphenated by ([`Machine::hyph_state`]), read where it began (tex.web §§ 1091, 1200). `None`
    /// where that is not known or a word was set in another language: then each may break anywhere.
    #[serde(default)]
    pub(crate) language: Option<crate::engine::hyph::Language>,
}

impl Para {
    /// What the hyphenation of the word being set rests on.
    fn word(&self) -> (u32, bool, u32) {
        (self.breakpoints, self.glued, self.hyph)
    }

    fn set_word(&mut self, word: (u32, bool, u32)) {
        (self.breakpoints, self.glued, self.hyph) = word;
    }

    fn join(self, other: Para) -> Para {
        if self == other {
            return self;
        }
        Para {
            lines: (self.lines.0.min(other.lines.0), self.lines.1.max(other.lines.1)),
            along: self.along.join(other.along),
            depth: self.depth.join(other.depth),
            // That of the lines made.
            shape: if self.lines.1 == 0 && other.lines.1 > 0 { other.shape } else { self.shape },
            lost: self.lost || other.lost || (self.shape != other.shape && self.lines.1.min(other.lines.1) > 0),
            rough: self.rough || other.rough || self.lines != other.lines,
            breakpoints: self.breakpoints.max(other.breakpoints),
            glued: self.glued || other.glued,
            hyph: self.hyph.min(other.hyph),
            awkward: self.awkward || other.awkward || self.fresh != other.fresh,
            below: self.below.merge(other.below),
            fresh: self.fresh && other.fresh,
            items: if self.items == other.items { self.items } else { None },
            vlist: if self.vlist == other.vlist { self.vlist } else { None },
            led: self.led || other.led,
            wide: self.wide || other.wide,
            moved: Last::moved(self.moved, other.moved),
            language: self.language.filter(|_| self.language == other.language),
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
    /// The length a stored [`Dim::value`] is; any length for another value.
    pub fn of(value: &Value) -> Dim {
        match value {
            Value::Dimen(d) => Dim::exact(*d),
            Value::Num { quantity: crate::engine::value::Quantity::Dimen, num, .. } => Dim::range(num.lo, num.hi),
            _ => Dim::ANY,
        }
    }

    /// The value a document reads back: a number if any, never zero for an unfollowed length.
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

/// Machine state whose every access counts a look. A run that ends at its starting count never read or wrote the value, so its effect holds for any value.
/// The count only grows: a copy carries it, and [`Looked::adopt`] puts a copy back above both.
/// [`Looked::peek`] serves snapshots compared only with each other: they differ only after a counted write.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Looked<T> {
    value: T,
    looks: std::cell::Cell<u64>,
    /// The looks at the list's end alone ([`Looked::end`]).
    #[serde(default)]
    ends: std::cell::Cell<u64>,
    /// The value at a count of looks, behind one pointer ([`Looked::shared`]).
    shared: std::cell::RefCell<Option<(u64, std::rc::Rc<T>)>>,
}

impl<T: Clone> Clone for Looked<T> {
    fn clone(&self) -> Self {
        Self {
            value: self.value.clone(),
            looks: self.looks.clone(),
            ends: self.ends.clone(),
            shared: self.shared.clone(),
        }
    }

    /// In place: a list's sizes take kilobytes, and each command's start saves them.
    fn clone_from(&mut self, other: &Self) {
        self.value.clone_from(&other.value);
        self.looks.set(other.looks());
        self.ends.set(other.ends());
        let (mine, theirs) = (self.shared.get_mut(), other.shared.borrow());
        let same = matches!((&*mine, &*theirs), (Some(a), Some(b)) if a.0 == b.0 && std::rc::Rc::ptr_eq(&a.1, &b.1));
        if !same {
            mine.clone_from(&theirs);
        }
    }
}

impl<T> Looked<T> {
    pub fn new(value: T) -> Self {
        Self { value, looks: Default::default(), ends: Default::default(), shared: Default::default() }
    }

    /// The value behind a pointer, without counting a look. Call-start records hold the pointer, not the value, and compare by it.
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

    /// The value for a reader of its end alone ([`Natural::ends_alike`]): counted apart.
    pub fn end(&self) -> &T {
        self.ends.set(self.ends.get() + 1);
        &self.value
    }

    pub fn ends(&self) -> u64 {
        self.ends.get()
    }

    /// Counts a look, as a replay of a run that looked does.
    pub fn touch(&self) {
        self.looks.set(self.looks.get() + 1);
    }

    /// Swaps in `value` and returns the held one. Runs until it is put back see another list, so neither swap counts as a look.
    pub fn set_aside(&mut self, value: T) -> T {
        self.shared.take();
        std::mem::replace(&mut self.value, value)
    }

    /// Takes `other`'s value, keeping the larger count, so no earlier run misses a look.
    pub fn adopt(&mut self, other: &Self)
    where
        T: Clone,
    {
        self.value.clone_from(&other.value);
        self.looks.set(self.looks().max(other.looks()) + 1);
        self.ends.set(self.ends().max(other.ends()) + 1);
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

/// An inline formula as TeX's hlist (tex.web §§ 760-767): pieces between the places it may break or stretch, with the spacing glue and penalties there. Glue in it is no breakpoint (§ 866), so a penalty 10000 goes before each.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct MathSeg {
    /// Where the current piece starts along the formula.
    pub start: crate::engine::value::Scaled,
    /// The greatest height and depth of the pieces before.
    pub height: crate::engine::value::Scaled,
    pub depth: crate::engine::value::Scaled,
    /// The last atom, a binary or relation one, whose penalty waits for what follows (§ 767).
    pub after: Option<u8>,
}

/// The natural size of the list being built, as `hpack` (tex.web § 649) and `vpack` (§ 668) find it, and the tail `\lastskip` and `\unskip` reach (§ 424, § 1105).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Natural {
    /// The sum along the list: the width of a horizontal list, the height
    /// of a vertical one (tex.web § 668 `x`).
    pub along: Dim,
    /// The largest height on a horizontal list (tex.web § 649 `h`); unused on a vertical one.
    pub height: Dim,
    /// The largest depth on a horizontal list, the depth the last box left
    /// on a vertical one (tex.web § 668 `d`).
    pub depth: Dim,
    /// The largest width of a vertical list's boxes (tex.web § 668 `w`); unused on a horizontal list.
    pub wide: Dim,
    /// The first box's or rule's height on a vertical list, which `\vtop` takes (tex.web § 1087). Zero once anything else came first.
    pub first: First,
    /// Whether a vertical list holds a box or rule, so the next takes interline glue (tex.web § 679 `prev_depth`). On a paragraph: whether it may still be empty, so `\par` makes no line (§ 1096).
    pub prior: bool,
    /// Whether `\boxmaxdepth` was set while building: `package` reads it before the group ends (tex.web § 1086).
    pub capped: bool,
    /// The tail, nearest item first: what `\lastskip` reads (tex.web § 424) and `\unskip` uncovers (§ 1105). `\sw@slant` in the LaTeX kernel reaches three deep.
    pub tail: [Last; TAIL],
    /// What lies under the tail window, where known: alignment row items (tex.web § 799), glue at even places and cell boxes at odd ones; nothing below.
    pub below: Option<u16>,
    /// The shape of the alignment row whose first items the list is ([`Row`]).
    pub row: Option<Sym>,
    /// Items the list holds at least: they leave only from its end (tex.web §§ 1080, 1105). Followed on internal vertical lists.
    pub held: u8,
    /// Boxes and rules a vertical list holds at least, on the page since its last break ([`Machine::page_holds`]).
    #[serde(default)]
    pub boxes: u8,
    /// The font and character of the word being set that ligatures and kerns with the next, not yet counted (tex.web § 1034 `cur_l`).
    pub pending: Option<(u32, u32)>,
    /// A native word's advances and kerns so far, in font units, and whether loose glyphs went onto `along`: XeTeX rounds the word's width once, at its end (`native_word_node`).
    #[serde(default)]
    pub word: (i64, bool),
    /// A horizontal list's space factor (tex.web § 212), where known.
    pub space_factor: Option<i64>,
    /// Whether `tail[0]` is a ligature (tex.web § 143), where known: `\lastnodetype` tells them apart. Its letters go in [`crate::engine::linebreak::Kp::Box`]'s `lig`.
    pub ligature: Option<u32>,
    /// The same of a character under the last item, which `\unskip` uncovers.
    pub covered: Option<u32>,
    /// A `\noboundary` came: the word it ends, or the one it starts, meets
    /// no boundary character (tex.web §§ 1030, 1038).
    pub no_boundary: bool,
    /// For `tail`'s items on a vertical list: the item, then the height, depth and first height before it (tex.web § 668), so `\unskip`, `\unkern` or `\lastbox` restores them; with the three after it, which show nothing changed since. Glue, kerns and `\unvbox`ed items have them.
    pub undo: [Option<(Last, [Undo; 2])>; TAIL],
    /// Boxes and rules that came onto the list through [`State::append_item`]: with the tail, whether it holds nothing else.
    pub solid: u8,
    /// An internal vertical list whose tail is [`Last::Box`]: the one line
    /// it holds, its width, height and depth, and the left margin kern
    /// pdfTeX put at its start (`None`: not known).
    pub line: Option<Line>,
    /// The forced breaks (penalties of -10000 or less) on it or carried by its `\vadjust` material, in order, each with whether a box came before it. They follow the lines onto the main list (tex.web § 889) and fire the output routine (§ 1005). A LaTeX float brings two, a `\pagebreak` in the same line one more.
    pub forced: Breaks,
    /// The glue of infinite shrink on it: that of its vertical list, on a horizontal list what `\vadjust` material
    /// takes out of it, and that of its own horizontal list in a box.
    #[serde(default)]
    pub shrinks: [Shrinks; 2],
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
    /// In inline math: the last atom is a box that a script after it sits on (tex.web § 756).
    pub math_box: Option<Nucleus>,
    /// In math: the code of the `\mathaccent` or `\radical` ([`RADICAL`]) whose nucleus comes
    /// next (tex.web §§ 1163, 1165);
    /// [`UNKNOWN_CODE`] where paths differ.
    #[serde(default)]
    pub accent: Option<u32>,
    /// In math: the `\left` delimiter and the list's math size, which sizes both delimiters whatever styles the list sets (tex.web §§ 726, 762); [`UNKNOWN_CODE`] where paths differ.
    #[serde(default)]
    pub left: Option<(u32, u8)>,
    /// In inline math: the list may hold a fraction (tex.web § 1181
    /// `incompleat_noad`).
    pub fraction: bool,
    /// In inline math: the numerator of the fraction in a group, its size, the fraction's style (and if display), and
    /// whether a rule parts it (`\over`) or none (`\atop`) (tex.web §§ 743-748).
    pub numerator: Option<([Scaled; 3], bool, (u8, bool))>,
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
    /// In inline math: the formula's pieces so far, which its own `para.items`
    /// records for the line breaker; `None` where not followed.
    #[serde(default)]
    pub math_seg: Option<MathSeg>,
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

    /// The last character becomes `ch`, its ligature with the one after it (tex.web § 753).
    fn ligature(&mut self, ch: u32) {
        match (usize::from(self.len).checked_sub(1).filter(|i| *i < ATOMS), u16::try_from(ch)) {
            (Some(i), Ok(ch)) if ch < 256 => self.codes[i] = self.codes[i] & 0xff00 | ch,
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

/// Marks [`Natural::accent`] as a `\radical`'s delimiter code (24 bits) rather than an accent's.
const RADICAL: u32 = 1 << 24;

/// A math code paths joined with different values: the construct waiting on it loses its size.
const UNKNOWN_CODE: u32 = u32::MAX;

impl Natural {
    /// A new list's: nothing on it, space factor 1000 (tex.web §§ 775, 1083).
    pub(crate) fn started() -> Self {
        Natural { space_factor: Some(1000), tail: [Last::Empty; TAIL], ..Natural::default() }
    }

    /// The formula's pieces are not followed: its size is the whole's again.
    pub(crate) fn math_lost(&mut self) {
        if let Some(seg) = self.math_seg.take() {
            self.height = self.height.max(Dim::exact(seg.height));
            self.depth = self.depth.max(Dim::exact(seg.depth));
        }
    }

    /// The forced breaks of a vertical list, with the box after the last one. `follow`: breaks came before the list.
    fn list_breaks(&self, follow: bool) -> Breaks {
        let mut breaks = self.forced;
        if follow || !breaks.is_empty() {
            breaks.box_here(self.boxed_since_break());
        }
        breaks
    }

    /// Adjust material's breaks go behind the box that came last (§§ 655, 796, 889). What the list ends in is not known.
    fn breaks_follow(&mut self, breaks: &Breaks) {
        if breaks.is_empty() {
            return;
        }
        self.forced.append(breaks, Some(true));
        self.pushed(Last::Penalty(EJECT_PENALTY));
        self.pushed(Last::unknown(breaks.end_boxed()));
    }

    /// Whether a box or rule came onto the list after its last forced break, `None` where the tail does not show it.
    fn boxed_since_break(&self) -> Option<bool> {
        // An item that may be a forced break itself may have taken a box before it.
        let (mut none, mut some) = (Some(false), Some(true));
        for last in &self.tail {
            let reads = last.reads();
            match last {
                Last::Empty => return none,
                Last::Penalty(p) if *p <= EJECT_PENALTY => return none,
                _ if reads.boxed == Some(true) => return some,
                _ if reads.boxed.is_none() => none = None,
                _ => {}
            }
            if reads.penalty.is_none_or(|p| p.lo <= EJECT_PENALTY) {
                some = None;
            }
        }
        None
    }

    /// A list whose size satex lost but whose tail it still follows is not
    /// the same as one it never followed: every length widens.
    pub fn any() -> Natural {
        Natural {
            along: Dim::ANY,
            height: Dim::ANY,
            depth: Dim::ANY,
            wide: Dim::ANY,
            first: First::of(Dim::ANY),
            prior: true,
            capped: true,
            tail: [Last::UNKNOWN; TAIL],
            para: Para { lost: true, ..Para::default() },
            prev_depth: Some(Dim::ANY),
            ..Natural::default()
        }
    }

    /// The `\prevdepth` interline glue is measured from: none at `ignore_depth` or less (tex.web § 679).
    pub fn above(&self) -> Option<Dim> {
        self.prev_depth.filter(|d| d.hi > crate::engine::builtins::IGNORE_DEPTH)
    }

    /// tex.web § 679 `append_to_vlist`: the interline glue above a box of
    /// height `h`, none after `ignore_depth` (`None`).
    fn interline_glue(&self, h: Dim, skips: Option<Interline>) -> Dim {
        match (self.above(), skips) {
            (None, _) => Dim::exact(0),
            (Some(d), Some(skips)) => skips.distance(d, h).reduced_by(d).reduced_by(h),
            (Some(_), None) => Dim::ANY,
        }
    }

    /// tex.web § 679: the interline glue node `spec` that comes before a box of height `h`.
    fn push_interline(&mut self, h: Dim, spec: Option<crate::engine::value::Glue>, skips: Option<Interline>) {
        let Some(d) = self.above() else { return };
        let width = spec.map_or_else(|| self.interline_glue(h, skips), |g| Dim::exact(g.width));
        let glue = Last::Glue(width, spec.map(|g| GlueHull::exact(&g)), false);
        if d.lo > crate::engine::builtins::IGNORE_DEPTH { self.pushed(glue) } else { self.perhaps(glue) }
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
        self.first.take(h);
        self.prev_depth = Some(d);
    }

    /// tex.web § 1001: the page's first box takes `\topskip` glue, which
    /// tops its height `h` up to the `\topskip` width.
    fn topped(&mut self, h: Dim) -> Dim {
        match self.para.top.take() {
            Some(top) if !self.first.may_be() => h.max(top),
            Some(top) if !self.first.is_held() => h.max(top).join(h),
            _ => h,
        }
    }

    /// An item went onto the list.
    fn pushed(&mut self, item: Last) {
        self.undo.copy_within(..TAIL - 1, 1);
        self.undo[0] = None;
        self.row = None;
        self.below = match (self.tail[TAIL - 1], self.below) {
            (Last::Empty, below) => below,
            (out, Some(k)) if out.kind() == Some(k % 2 == 1) => Some(k.saturating_add(1)),
            _ => None,
        };
        self.tail.copy_within(..TAIL - 1, 1);
        // A lone box followed by an item is no longer the list's size (a
        // forced break starts a new line): taken away, it is some box.
        if self.tail[1] == Last::Box {
            self.tail[1] = Last::Other;
        }
        self.tail[0] = item;
        self.covered = self.ligature.take();
        self.held = self.held.saturating_add(1);
    }

    /// Whether `\lastskip` and relatives say the same of both lists, after the same items were
    /// taken off too: all but the sums along the list and the paragraph, which neither reads.
    pub(crate) fn ends_alike(&self, other: &Natural) -> bool {
        let end = |n: &Natural| Natural {
            along: Dim::ANY,
            height: Dim::ANY,
            depth: Dim::ANY,
            wide: Dim::ANY,
            first: First::default(),
            prior: false,
            held: n.held.min(TAIL as u8 + 1),
            boxes: 0,
            undo: Default::default(),
            solid: 0,
            line: None,
            forced: Default::default(),
            shrinks: Default::default(),
            space_factor: None,
            prev_depth: None,
            para: Para::default(),
            // Which character only `\/` asks, with a look at all of the list.
            tail: n.tail.map(|l| if matches!(l, Last::Char(_)) { Last::Char(None) } else { l }),
            ligature: n.ligature.map(|l| u32::from(l != 0)),
            covered: n.covered.map(|l| u32::from(l != 0)),
            ..*n
        };
        // Copies are large: most lists that differ do so here.
        (self.pending, self.tail.map(|l| std::mem::discriminant(&l)))
            == (other.pending, other.tail.map(|l| std::mem::discriminant(&l)))
            && end(self) == end(other)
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
        self.tail.copy_within(1.., 0);
        self.tail[TAIL - 1] = next;
        self.ligature = self.covered.take();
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
            let first = if first.is_held() { first } else { self.first };
            let on = |size: Scaled| along.extended_by(depth).extended_by(Dim::exact(size));
            states.push(match *k {
                Kp::Box { h, d, .. } => (on(h), Dim::exact(d), first),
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
                // a line is an hbox (§ 889)
                Kp::Box { line: Some(_), .. } => Last::HBox(None),
                _ => Last::Other,
            };
            self.undo[k] = sums.then_some((self.tail[k], [states[at], states[at + 1]]));
        }
    }

    /// The list is empty again.
    fn emptied(&mut self) {
        self.tail = [Last::Empty; TAIL];
        (self.held, self.boxes) = (0, 0);
        self.below = None;
        self.row = None;
    }

    /// An alignment row came onto the empty list: tabskip glue first and
    /// last, a cell box between each two (tex.web § 799).
    fn unpacked_row(&mut self, Row { cols, shape }: Row) {
        self.emptied();
        self.below = Some(0);
        for k in 0..=2 * u32::from(cols) {
            self.pushed(Last::row_item(k as u16));
        }
        self.held = u8::try_from(2 * u32::from(cols) + 1).unwrap_or(u8::MAX);
        self.row = shape;
    }

    /// The columns of the rows in the window may be wider than when these ended.
    fn unshape_rows(&mut self) {
        for item in &mut self.tail {
            if let Last::HBox(Some(row)) = item {
                row.shape = None;
            }
        }
    }

    /// How many items the list has where they are the first of an alignment
    /// row, tabskip glue and cells in turn (what `\unskip` and `\lastbox`
    /// leave of it).
    fn row_items(&self) -> Option<u16> {
        let shown = self.tail.iter().take_while(|l| **l != Last::Empty).count();
        let total = self.below?.checked_add(u16::try_from(shown).ok()?)?;
        let fits =
            self.tail[..shown].iter().enumerate().all(|(i, l)| l.kind() == Some((total - 1 - i as u16) % 2 == 1));
        fits.then_some(total)
    }

    /// The alignment row the list is, glue first and last, down to its
    /// first glue alone.
    fn as_row(&self) -> Option<Row> {
        self.row_items().filter(|n| n % 2 == 1).map(|n| Row { cols: n / 2, shape: self.row })
    }

    /// An item that may or may not have been appended: the tail is the one
    /// or the other.
    fn perhaps(&mut self, item: Last) {
        self.row = None;
        if self.tail[TAIL - 1] != Last::Empty {
            self.below = None;
        }
        let mut next = self.tail;
        next[0] = item.merge(self.tail[0]);
        for ((i, prev), cur) in self.tail[0..TAIL - 1].iter().enumerate().zip(self.tail[1..].iter()) {
            next[i + 1] = prev.merge(*cur);
        }
        self.tail = next;
        (self.ligature, self.covered) = (None, None);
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
            self.first.take(Dim::exact(0));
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
            self.first.take(h);
            self.boxes = self.boxes.saturating_add(1);
            self.prior = true;
            self.prev_depth = Some(d.unwrap_or(Dim::ANY));
        }
    }

    /// A character, box or rule whose size satex does not know: every
    /// length it could have added widens, so the size is never
    /// under-approximated.
    fn widen(&mut self, horizontal: bool) {
        let (prior, boxes) = (self.prior, self.boxes);
        self.boxed(horizontal, [Some(Dim::ANY); 3], None);
        self.boxes = boxes;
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
            self.para.hyph = self.para.hyph.saturating_add(1);
        }
    }

    /// tex.web §§ 894-899: a word after glue is tried once, and dropped where a box or rule (`solid`) follows the characters after the glue at once. Those characters add no breakpoints, and no word is tried until the next glue. Any other item ends the word with its breakpoints kept.
    fn word_ends(&mut self, solid: bool) {
        let p = &mut self.para;
        if solid {
            if p.breakpoints != u32::MAX {
                p.breakpoints = p.breakpoints.saturating_sub(p.hyph);
            }
            p.glued = false;
        }
        p.hyph = 0;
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
            Last::Penalty(p) => p > EJECT_PENALTY && p < INF_PENALTY,
            _ => false,
        };
        if was && self.para.breakpoints != u32::MAX {
            self.para.breakpoints = self.para.breakpoints.saturating_sub(1);
        }
    }

    fn join(mut self, mut other: Natural) -> Natural {
        // Pieces that differ are not followed: each side's size is its whole formula's.
        if self.math_seg != other.math_seg || self.para.items != other.para.items {
            self.math_lost();
            other.math_lost();
        }
        let mut joined = Natural {
            along: self.along.join(other.along),
            height: self.height.join(other.height),
            depth: self.depth.join(other.depth),
            wide: self.wide.join(other.wide),
            first: self.first.join(other.first),
            prior: self.prior || other.prior,
            capped: self.capped || other.capped,
            tail: std::array::from_fn(|k| self.tail[k].merge(other.tail[k])),
            below: if self.below == other.below { self.below } else { None },
            row: if self.row == other.row { self.row } else { None },
            held: self.held.min(other.held),
            boxes: self.boxes.min(other.boxes),
            pending: self.pending,
            word: self.word,
            space_factor: if self.space_factor == other.space_factor { self.space_factor } else { None },
            ligature: if self.ligature == other.ligature { self.ligature } else { None },
            covered: if self.covered == other.covered { self.covered } else { None },
            no_boundary: self.no_boundary || other.no_boundary,
            math_prev: if self.math_prev == other.math_prev { self.math_prev } else { Some(None) },
            math_class: if self.math_class == other.math_class { self.math_class } else { Some(-1) },
            math_pending: self.math_pending,
            math_bin: if self.math_bin == other.math_bin { self.math_bin } else { Some(Scaled::MIN) },
            script: self.script,
            math_box: if self.math_box == other.math_box { self.math_box } else { None },
            accent: if self.accent == other.accent { self.accent } else { Some(UNKNOWN_CODE) },
            left: if self.left == other.left { self.left } else { Some((UNKNOWN_CODE, 0)) },
            fraction: self.fraction || other.fraction,
            numerator: self.numerator,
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
            // A script that comes next sits on one of two nuclei: it finds this one, which takes none.
            scripted: match (self.scripted == other.scripted, self.math_box == other.math_box) {
                (true, true) => self.scripted,
                _ => Some(Scripted {
                    sup: false,
                    size: [0; 3],
                    before: [Dim::ANY; 3],
                    after: Dim { lo: Scaled::MAX, hi: Scaled::MIN },
                    prev: None,
                    boxed: None,
                }),
            },
            math_breaks: self.math_breaks.max(other.math_breaks),
            math_seg: self.math_seg,
            solid: self.solid.max(other.solid),
            line: if self.line == other.line { self.line } else { None },
            forced: self.forced.join(other.forced),
            shrinks: std::array::from_fn(|k| self.shrinks[k].join(other.shrinks[k])),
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

/// Two `\prevdepth`s: `ignore_depth` and a depth join as any length.
fn join_prev(a: Option<Dim>, b: Option<Dim>) -> Option<Dim> {
    match (a, b) {
        (None, None) => None,
        (Some(a), Some(b)) => Some(a.join(b)),
        _ => Some(Dim::ANY),
    }
}

/// How many glues of infinite shrink there are, at least and at most. TeX meets each but once: an error in a paragraph
/// (tex.web § 826), on the page (§ 1004) and in a box being split (§ 976).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Shrinks {
    lo: u8,
    hi: u8,
}

impl Shrinks {
    const ONE: Shrinks = Shrinks { lo: 1, hi: 1 };

    fn of(glue: Option<crate::engine::value::Glue>) -> Shrinks {
        Self::count(usize::from(glue.is_some_and(|g| lists::infinite_shrink(&GlueHull::exact(&g)))))
    }

    fn count(n: usize) -> Shrinks {
        let n = u8::try_from(n).unwrap_or(u8::MAX);
        Shrinks { lo: n, hi: n }
    }

    /// Those of a recorded list.
    fn on(items: &[crate::engine::linebreak::Kp]) -> Shrinks {
        use crate::engine::linebreak::Kp;
        Self::count(items.iter().filter(|k| matches!(k, Kp::Glue { sh, sho, .. } if *sho > 0 && *sh != 0)).count())
    }

    /// Any of them may not be there.
    fn perhaps(self) -> Shrinks {
        Shrinks { lo: 0, ..self }
    }

    fn join(self, other: Shrinks) -> Shrinks {
        Shrinks { lo: self.lo.min(other.lo), hi: self.hi.max(other.hi) }
    }

    fn and(self, other: Shrinks) -> Shrinks {
        Shrinks { lo: self.lo.saturating_add(other.lo), hi: self.hi.saturating_add(other.hi) }
    }

    /// Without the item `last`, which left the list.
    fn without(self, last: Last) -> Shrinks {
        let gone = match last {
            Last::Glue(_, Some(g), _) => Shrinks::count(usize::from(lists::infinite_shrink(&g))),
            Last::Glue(_, None, _) | Last::Unknown(_) => Shrinks::ONE.perhaps(),
            _ => Shrinks::default(),
        };
        Shrinks { lo: self.lo.saturating_sub(gone.hi), hi: self.hi.saturating_sub(gone.lo) }
    }

    fn value(self) -> Value {
        use crate::engine::value::{Num, Quantity};
        Value::from_num(Quantity::Int, Num::range(self.lo.into(), self.hi.into()))
    }

    /// What [`Self::value`] stored, joined values too.
    fn stored(value: &Value) -> Option<Shrinks> {
        let (_, n) = value.num()?;
        let byte = |v: i64| v.clamp(0, u8::MAX.into()) as u8;
        Some(Shrinks { lo: byte(n.lo), hi: byte(n.hi) })
    }
}

/// How far back `\unskip` and relatives are followed.
pub const TAIL: usize = 4;
/// The box slots of the items under a list's last one ([`TAIL`] of them).
const UNDER: [&str; TAIL] = ["u0", "u1", "u2", "u3"];

/// etex.ch: the `\lastnodetype` of a noad and of the other nodes only math
/// lists hold (style, choice).
const NOAD: i8 = 15;
/// etex.ch: the `\lastnodetype` of a rule.
const RULE: i8 = 3;
/// etex.ch: the `\lastnodetype` of an insert, an adjust, a discretionary, a whatsit and a math node.
const INS: i8 = 4;
const ADJUST: i8 = 6;
const DISC: i8 = 8;
const WHATSIT: i8 = 9;
const MATH_NODE: i8 = 10;
/// A boundary of LuaTeX, over which a word goes on (`\lastnodetype` is -1).
const BOUNDARY: i8 = -2;
/// LuaTeX's node of `\localbrokenpenalty` and relatives, which ends a word (`\lastnodetype` is -1).
pub(crate) const LOCAL_PAR: i8 = -1;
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
    /// An hbox of unknown size, or an alignment row (tex.web § 799), unset
    /// while its alignment is open.
    HBox(Option<Row>),
    /// A vbox, which `\lastbox` takes back (tex.web § 1080).
    VBox,
    /// A node only `\lastnodetype` tells apart, by its type (etex.ch):
    /// 4 an insertion, 6 an adjust, 8 a discretionary, 9 a whatsit (tex.web
    /// § 1341), 10 a math node, 15 a noad.
    Node(i8),
    /// Not known which item, only what the `\last…` commands may read.
    Unknown(Reads),
}

/// Marks, insertions or boxes may follow the line, row or box: `\lastskip` and its like read zero.
const NODES: i64 = 1;
/// The material of a `\vadjust` may, and end in a penalty (a float's).
const PENALTIES: i64 = 2;
/// It may end in anything.
const ANYTHING: i64 = 3;

/// An alignment row, or what is left of it from its start.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Row {
    pub cols: u16,
    /// The sizes of the whole row where all are known, as a name ([`ROW`]): its width,
    /// height and depth, then each column's width.
    pub shape: Option<Sym>,
}

/// What the name of a row's shape starts with.
const ROW: &str = "\u{4}row";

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
    /// Whether the item is a box or rule (§ 1000), `None` where it may be.
    pub boxed: Option<bool>,
}

impl Row {
    /// As a box register's slot keeps it.
    fn value(self) -> Value {
        match (self.shape, char::from_u32(self.cols.into())) {
            (Some(shape), Some(cols)) => {
                let token = |tok| Token { tok, span: Span::default() };
                Value::Toks(Rc::from([token(Tok::Cs(shape)), token(Tok::Chr(cols, Catcode::Other))]))
            }
            _ => Value::Int(self.cols.into()),
        }
    }

    fn of(value: &Value) -> Option<Row> {
        match value {
            Value::Int(cols) => Some(Row { cols: u16::try_from(*cols).ok()?, shape: None }),
            Value::Toks(toks) => match toks[..] {
                [Token { tok: Tok::Cs(shape), .. }, Token { tok: Tok::Chr(cols, _), .. }] => {
                    Some(Row { cols: u16::try_from(u32::from(cols)).ok()?, shape: Some(shape) })
                }
                _ => None,
            },
            _ => None,
        }
    }
}

impl Machine<'_> {
    /// The name of a row's shape: its width, height and depth, then its columns' widths.
    fn row_shape(&mut self, sizes: &[Scaled]) -> Sym {
        let mut name = String::from(ROW);
        for size in sizes {
            let _ = std::fmt::Write::write_fmt(&mut name, format_args!(" {size}"));
        }
        self.out.interner.intern(&name)
    }

    /// The size of the row `shape` names, or of its cell in column `col`: as high and deep as
    /// the row, or the empty box a span leaves there (tex.web § 809).
    fn row_dims(&self, shape: Option<Sym>, col: Option<u16>) -> [Dim; 3] {
        let size = |i: usize| {
            let text = shape.and_then(|s| self.name(s).strip_prefix(ROW)?.split_whitespace().nth(i));
            text.and_then(|t| t.parse().ok()).map_or(Dim::ANY, Dim::exact)
        };
        match col {
            None => [size(0), size(1), size(2)],
            Some(col) => [size(3 + usize::from(col)), size(1).join(Dim::exact(0)), size(2).join(Dim::exact(0))],
        }
    }
}

impl Last {
    /// Any item at all.
    pub const UNKNOWN: Last = Last::unknown(None);

    /// An item only known to be a box or rule or not.
    const fn unknown(boxed: Option<bool>) -> Last {
        Last::Unknown(Reads { skip: None, mu: false, kern: None, penalty: None, boxed })
    }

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
                    boxed: a.boxed.filter(|_| a.boxed == b.boxed),
                })
            }
        }
    }

    /// The tail this box leaves where `moved` ([`Para::moved`]) may follow it.
    fn followed_by(self, moved: Option<Last>) -> Last {
        moved.map_or(self, |last| Last::Other.merge(last))
    }

    /// The end of either of two pieces of moved material.
    fn moved(a: Option<Last>, b: Option<Last>) -> Option<Last> {
        a.zip(b).map(|(a, b)| a.merge(b)).or(a).or(b)
    }

    /// What a cell's code ([`Last::adjusted`]) says of the material moved out of it.
    fn of_moved(code: i64) -> Option<Last> {
        match code {
            0 => None,
            NODES => Some(Last::Other),
            PENALTIES => Some(Last::Unknown(Reads { penalty: None, ..Last::Other.reads() })),
            _ => Some(Last::UNKNOWN),
        }
    }

    /// The last item of `\vadjust` material, behind its line: a node only its size is read of is any other.
    fn behind_line(self) -> Last {
        match self.adjusted() {
            NODES => Last::Other,
            _ => self,
        }
    }

    /// What of `\vadjust` material with this tail follows the line.
    fn adjusted(self) -> i64 {
        match self {
            Last::Glue(..) | Last::Kern(_) | Last::Unknown(_) => ANYTHING,
            Last::Penalty(_) => PENALTIES,
            _ => NODES,
        }
    }

    /// A glue, kern or penalty (what `\unskip` and its like take off, tex.web § 1105) as a
    /// box register's slot keeps it.
    fn discardable(self) -> Option<Value> {
        match self {
            Last::Glue(_, Some(g), mu) => Some(g.value(mu)).filter(|v| !matches!(v, Value::Unknown)),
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
            boxed: Some(false),
        };
        match self {
            Last::Glue(_, skip, mu) => Reads { skip, mu, ..zero },
            Last::Kern(k) => Reads { kern: Some(Dim::exact(k)), ..zero },
            Last::Penalty(p) => Reads { penalty: Some(crate::engine::value::Num::exact(p)), ..zero },
            Last::Unknown(reads) => reads,
            Last::Other | Last::Box | Last::HBox(_) | Last::VBox | Last::Node(RULE) => {
                Reads { boxed: Some(true), ..zero }
            }
            Last::Char(_) | Last::Empty | Last::Node(_) => zero,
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
/// Height and depth are intervals: a line of material satex did not follow
/// is still one box.
pub type Line = (Scaled, Dim, Dim, Option<Scaled>, Option<Scaled>);

/// A list holds an item.
pub(crate) const MATERIAL: u16 = 1;
/// A list may hold a box or a rule, which the page builder counts (§ 1000).
pub(crate) const BOXED: u16 = 2;
/// A list may hold a forced break, a penalty of -10000 or less, where
/// `\vsplit` stops (tex.web § 970).
pub(crate) const BREAKS: u16 = 4;
/// The tail of a math list, whatever is known of its size: whether it may have a superscript and may have none, the same
/// for a subscript, and whether it may be an operator and may be none (tex.web §§ 1159, 1176). Paths join by union as
/// above, and one way alone is sure.
const SUP: u16 = 8;
const NO_SUP: u16 = 16;
const SUB: u16 = 32;
const NO_SUB: u16 = 64;
const OP: u16 = 128;
const NO_OP: u16 = 256;
const NOAD_BITS: u16 = SUP | NO_SUP | SUB | NO_SUB | OP | NO_OP;
/// A list with nothing on it yet, or an item without scripts that is no operator.
const BARE: u16 = NO_SUP | NO_SUB | NO_OP;

/// What a box register records beside its state and size: one record value per register, so
/// a box is one write and one read, not one per fact. Each field is reset when the register changes.
const FACTS: [&str; 28] = [
    "first", "solid", "last", "one", "lw", "lh", "ld", "lmk", "ln", "lead", "calm", "held", "nh", "nd", "node", "vl",
    "row", "item", "u1", "u2", "u3", "lig", "dir", "wr", "brk", "boxes", "vshrink", "hshrink",
];
/// Where fact `which` lies in the record: by the text's address first, as callers name facts by literals.
fn fact_index(which: &str) -> usize {
    let at = FACTS.iter().position(|f| std::ptr::eq(*f, which));
    at.or_else(|| FACTS.iter().position(|f| *f == which)).expect("a box fact")
}

/// The slots a box register keeps beside its state: its size (which tests narrow), then [`FACTS`].
const BOX_SLOTS: [&str; 4] = ["wd", "ht", "dp", "facts"];

/// A box register's slots while `\setbox` and its packing write them ([`Machine::box_staged`]):
/// each slot is written once, at the end.
#[derive(Clone, Debug)]
pub(crate) struct BoxStage {
    n: i64,
    /// `None` until `set_box` made the register anew (with its scope); before that, writes go through.
    global: Option<bool>,
    /// The size once given, even unknown: a test of it narrows the slot, so the slot exists.
    dims: Option<[Value; 3]>,
    facts: [Value; FACTS.len()],
}

/// Which item `\unskip`, `\unkern` or `\unpenalty` takes away.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Removed {
    Glue,
    Kern,
    Penalty,
}

/// An item appended to the current list, by what it adds to its size.
pub(crate) enum Item {
    /// Nothing, or a whatsit, mark or insertion (tex.web §§ 655, 669). Which is not told apart, so a later `\unskip` leaves it as it was.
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
/// widens rather than being dropped. A formula in which other things wait for the next atom has no known size.
pub fn join_natural(a: Option<Natural>, b: Option<Natural>) -> Option<Natural> {
    let waits = |n: &Natural| (n.script, n.math_pending, n.numerator);
    a.zip(b).filter(|(a, b)| waits(a) == waits(b)).map(|(a, b)| a.join(b))
}

/// How many runs of forced breaks a list keeps apart ([`Breaks`]).
const FORCED: usize = 7;

/// The forced breaks (penalties of -10000 or less) of a vertical list, or that `\vadjust` material carries out of a
/// paragraph, row or box, in order. The page builder decides whether one finds the page empty (tex.web § 1000).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Breaks([Option<Forced>; FORCED]);

/// A run of forced breaks (penalty, `None` where not known, and whether a box came before it): `unit`
/// (one break or two) `reps` times, then its first once more when `half`.
/// The floats of one paragraph repeat one pair (§ 889), any number of them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Forced {
    unit: [(Option<i32>, bool); 2],
    two: bool,
    reps: u16,
    half: bool,
    may: May,
    #[serde(default)]
    way: Way,
}

/// Where a list may have ended in one of several ways (paths joined, [`Breaks::join`]): which of them the run is part
/// of. A way with no run has no breaks.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
struct Way {
    index: u8,
    /// How many ways there are, 0 for a run on every one.
    of: u8,
    /// The first run of its group of ways.
    first: bool,
}

impl Way {
    const NONE: Way = Way { index: 0, of: 0, first: false };
}

/// Whether `way` may be all of `part` and no more.
fn covers(way: &[Forced], part: &[Forced]) -> bool {
    if let [any] = way
        && any.may == May::BePart
        && part.iter().map(|r| r.count()).sum::<usize>() <= any.count()
    {
        return true;
    }
    let mut rest = part.iter().peekable();
    way.iter().all(|run| {
        let met = rest.next_if(|r| Forced { may: run.may, ..**r } == *run && r.may <= run.may).is_some();
        met || run.may != May::Is
    }) && rest.next().is_none()
}

/// Whether a run of forced breaks is there.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default, serde::Serialize, serde::Deserialize)]
enum May {
    #[default]
    Is,
    /// Not on every path, or its penalty may force nothing.
    Be,
    /// Any part of it: each break, the box before each, and one after the last.
    BePart,
}

impl Forced {
    /// A box after a break, as a penalty of 10000 that forces nothing.
    const BOX: Forced = Forced::one((Some(INF_PENALTY as i32), true));

    /// Any number of breaks.
    const ANY: Forced = Forced::up_to(u16::MAX);

    const fn one(x: (Option<i32>, bool)) -> Forced {
        Forced { unit: [x; 2], two: false, reps: 1, half: false, may: May::Is, way: Way::NONE }
    }

    /// At most `reps` breaks, nothing known of them.
    const fn up_to(reps: u16) -> Forced {
        Forced { unit: [(None, true); 2], two: false, reps, half: false, may: May::BePart, way: Way::NONE }
    }

    /// Any part of `self` and `before`.
    fn or_less(self, before: Forced) -> Forced {
        Forced::up_to(u16::try_from(self.count() + before.count()).unwrap_or(u16::MAX))
    }

    /// Whether it is the box after a break, and no break.
    fn is_box(self) -> bool {
        self.unit[0] == Forced::BOX.unit[0]
    }

    /// Appends `x` when it continues the run.
    fn take(&mut self, x: (Option<i32>, bool)) -> bool {
        match (self.two, self.half) {
            _ if self.may != May::Is || self.way.of > 0 || self.is_box() || self.reps == u16::MAX => return false,
            (false, _) if x == self.unit[0] => self.reps += 1,
            (false, _) if self.reps == 1 => (self.unit[1], self.two) = (x, true),
            (true, false) if x == self.unit[0] => self.half = true,
            (true, true) if x == self.unit[1] => (self.reps, self.half) = (self.reps + 1, false),
            _ => return false,
        }
        true
    }

    fn count(self) -> usize {
        (1 + usize::from(self.two)) * usize::from(self.reps) + usize::from(self.half)
    }

    /// The breaks in order.
    fn breaks(self) -> impl Iterator<Item = (Option<i32>, bool)> {
        (0..self.count()).map(move |k| self.unit[k % (1 + usize::from(self.two))])
    }
}

impl Breaks {
    pub(crate) fn is_empty(&self) -> bool {
        self.0[0].is_none()
    }

    /// Whether some of them may not be there.
    pub(crate) fn unsure(&self) -> bool {
        self.runs().any(|run| run.may != May::Is)
    }

    fn runs(&self) -> impl Iterator<Item = Forced> + use<> {
        self.0.into_iter().flatten()
    }

    fn last(&self) -> Option<usize> {
        self.0.iter().rposition(Option::is_some)
    }

    /// Nothing known of them.
    fn any() -> Breaks {
        let mut breaks = Breaks::default();
        breaks.push(Forced::ANY);
        breaks
    }

    /// What a `\vsplit` may leave of them (§ 977).
    fn rest(&self) -> Breaks {
        let mut breaks = Breaks::default();
        match self.runs().fold(0, |k: usize, run| k.saturating_add(run.count())) {
            0 => {}
            k => breaks.push(Forced::up_to(u16::try_from(k).unwrap_or(u16::MAX))),
        }
        breaks
    }

    /// Those of a recorded list, with the box after the last one.
    fn of_list(items: &[crate::engine::linebreak::Kp]) -> Breaks {
        use crate::engine::linebreak::Kp;
        let (mut breaks, mut boxed) = (Breaks::default(), false);
        for k in items {
            match *k {
                Kp::Box { .. } => boxed = true,
                Kp::Penalty(p @ ..=EJECT_PENALTY) => {
                    breaks.force(i32::try_from(p).ok(), Some(std::mem::take(&mut boxed)))
                }
                _ => {}
            }
        }
        if boxed {
            breaks.box_follows();
        }
        breaks
    }

    /// Whether a box came after the last break.
    fn end_boxed(&self) -> Option<bool> {
        match self.runs().last() {
            Some(Forced::BOX) => Some(true),
            Some(run) if run.may != May::Is || run.way.of > 0 => None,
            _ => Some(false),
        }
    }

    /// Past [`FORCED`] runs, the last ones are as many breaks that may be there. Any number takes in all that follow.
    fn push(&mut self, run: Forced) {
        let i = self.last().map_or(0, |i| i + 1);
        match self.last().and_then(|i| self.0[i]) {
            Some(Forced::ANY) => {}
            Some(last) if i == FORCED => {
                self.0[FORCED - 1] = Some(run.or_less(last));
            }
            _ => self.0[i] = Some(run),
        }
    }

    /// A forced break, `boxed` where a box came before it. Repeats share a run.
    fn force(&mut self, penalty: Option<i32>, boxed: Option<bool>) {
        let mut boxed = boxed.unwrap_or_else(|| {
            self.box_here(None);
            false
        });
        if let Some(i) = self.last().filter(|&i| self.0[i] == Some(Forced::BOX)) {
            (self.0[i], boxed) = (None, true);
        }
        let last = self.last().and_then(|i| self.0[i].as_mut());
        if !last.is_some_and(|run| run.take((penalty, boxed))) {
            self.push(Forced::one((penalty, boxed)));
        }
    }

    /// A penalty not known, which may force a break. The box before it is there either way.
    fn may_force(&mut self, boxed: Option<bool>) {
        self.box_here(boxed);
        self.push(Forced { may: May::Be, ..Forced::one((None, false)) });
    }

    /// Whether a box stands after the last break.
    fn box_here(&mut self, boxed: Option<bool>) {
        match (boxed, self.last().and_then(|i| self.0[i])) {
            (Some(false), _) | (_, Some(Forced::BOX)) => {}
            (Some(true), _) => self.push(Forced::BOX),
            (None, Some(last)) if last.is_box() && last.way.of == 0 => {}
            (None, _) => self.push(Forced { may: May::Be, ..Forced::BOX }),
        }
    }

    /// A box comes after the breaks, if there are any.
    fn box_follows(&mut self) {
        if !self.is_empty() {
            self.box_here(Some(true));
        }
    }

    /// The box last put after the breaks is not there, or may not be (`maybe`).
    fn box_missing(&mut self, maybe: bool) {
        if let Some(i) = self.last().filter(|&i| self.0[i] == Some(Forced::BOX)) {
            self.0[i] = maybe.then_some(Forced { may: May::Be, ..Forced::BOX });
        }
    }

    /// `more` go behind these, `boxed` where a box stood here since the last.
    fn append(&mut self, more: &Breaks, boxed: Option<bool>) {
        if !more.is_empty() {
            self.box_here(boxed);
        }
        for run in more.runs() {
            match run {
                Forced::BOX => self.box_here(Some(true)),
                Forced { may: May::Is, way: Way::NONE, .. } => {
                    run.breaks().for_each(|(p, boxed)| self.force(p, Some(boxed)))
                }
                _ => self.push(run),
            }
        }
    }

    /// The breaks of either of two lists: from the first run that differs, one of several ways ([`Way`]). A way that
    /// another one covers is dropped. Past [`FORCED`] runs, the end of the longest way is as many breaks as came, each
    /// of which may be there. Where that is not enough, any number.
    pub(crate) fn join(self, other: Breaks) -> Breaks {
        if self == other {
            return self;
        }
        let same = self.same_as(&other);
        let mut ways = self.ways(same);
        for way in other.ways(same) {
            if !ways.iter().any(|w| covers(w, &way)) {
                ways.retain(|w| !covers(&way, w));
                ways.push(way);
            }
        }
        let mut joined = self.up_to(same);
        let room = FORCED - same;
        if ways.iter().filter(|w| !w.is_empty()).count() > room {
            // No place for a way that may be anything.
            joined = joined.up_to(same.min(FORCED - 1));
            joined.push(Forced::ANY);
            return joined;
        }
        while ways.iter().map(Vec::len).sum::<usize>() > room {
            let longest = ways.iter_mut().max_by_key(|w| w.len()).expect("runs of a way");
            let (last, before) = (longest.pop(), longest.pop());
            longest.extend(last.zip(before).map(|(x, y)| x.or_less(y)));
        }
        let of = if ways.len() > 1 { u8::try_from(ways.len()).unwrap_or(u8::MAX) } else { 0 };
        let mut at = same;
        for (index, way) in (0..).zip(&ways) {
            for run in way {
                let way = if of == 0 { Way::NONE } else { Way { index, of, first: at == same } };
                joined.0[at] = Some(Forced { way, ..*run });
                at += 1;
            }
        }
        joined
    }

    /// How many runs both begin with, no group of ways cut.
    fn same_as(&self, other: &Breaks) -> usize {
        let mut same = self.0.iter().zip(&other.0).take_while(|(x, y)| x == y && x.is_some()).count();
        let inside = |b: &Breaks, i: usize| b.0.get(i).copied().flatten().is_some_and(|r| r.way.of > 0 && !r.way.first);
        while inside(self, same) || inside(other, same) {
            same -= 1;
        }
        same
    }

    /// The ways the runs from `from` on can be. Where there is more than one group of ways, one way of runs that each
    /// may be there.
    fn ways(&self, from: usize) -> Vec<Vec<Forced>> {
        let runs: Vec<Forced> = self.0[from..].iter().flatten().copied().collect();
        let of = runs.first().map_or(0, |r| r.way.of);
        let one = runs.iter().skip(1).all(|r| r.way.of == of && !r.way.first);
        match of {
            0 if one => vec![runs],
            _ if one => (0..of)
                .map(|k| runs.iter().filter(|r| r.way.index == k).map(|r| Forced { way: Way::NONE, ..*r }).collect())
                .collect(),
            _ => vec![
                runs.iter()
                    .map(|r| match r.way.of {
                        0 => *r,
                        _ => Forced { way: Way::NONE, may: r.may.max(May::Be), ..*r },
                    })
                    .collect(),
            ],
        }
    }

    /// The first `n` runs.
    fn up_to(mut self, n: usize) -> Breaks {
        self.0[n..].fill(None);
        self
    }

    /// Beside a list with none, which may hold a box.
    pub(crate) fn or_none(self) -> Breaks {
        let mut joined = self.join(Breaks::default());
        joined.box_here(None);
        joined
    }

    /// `next` came after `self` in a loop: what still changes is any number.
    pub(crate) fn widen(self, next: Breaks) -> Breaks {
        let joined = self.join(next);
        if joined == self {
            return self;
        }
        let same = self.same_as(&joined);
        let mut widened = self.up_to(same);
        widened.push(Forced::ANY);
        widened
    }
}

/// What a box set from another register's keeps of its list ([`Machine::box_kept`]).
type Kept = ([Last; TAIL], bool, [u8; 2], Breaks, [Shrinks; 2]);

/// tex.web § 463 `default_rule`: 0.4pt.
const DEFAULT_RULE: Scaled = 2 * crate::engine::value::UNIT / 5;

/// tex.web §§ 1015, 1017: the register the page is put in for the output routine.
const OUTPUT_BOX: i64 = 255;

/// The `part` of the math group `\eqno` begins (tex.web § 1142), and of the one `\leqno` begins.
const EQNO: u8 = 1;
const LEQNO: u8 = 4;

/// The `part` of the math group `$$` begins (tex.web § 1145).
const DISPLAY: u8 = 5;

/// The `part` of a box group that makes the box of leaders.
const LEADERS: u8 = 2;

/// The `part` of a box group that makes the box `\shipout` sends out.
const SHIPPED: u8 = 3;

/// The `part` of an `\halign`'s entry group (tex.web § 774), above the alignment's own.
const ENTRY: u8 = 0x80;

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
    /// The slot of register `n`'s recorded fact `which` (`\u{4}box.⟨which⟩.⟨n⟩`): found by its key,
    /// so no name is spelled out once it exists.
    pub(crate) fn box_key(&mut self, which: &'static str, n: i64) -> Sym {
        self.intern_keyed((crate::engine::tex::KeyKind::Box, crate::engine::tex::StaticText(which), n as u64), |s| {
            use std::fmt::Write;
            _ = write!(s, "\u{4}box.{which}.{n}");
        })
    }

    /// Which of `\wd`, `\ht`, `\dp` the primitive `by` stands for.
    pub(crate) fn box_dimen_name(&self, by: Sym) -> &'static str {
        match self.name(self.env.identity(by)) {
            "wd" => "wd",
            "ht" => "ht",
            _ => "dp",
        }
    }

    fn box_sym(&mut self, n: i64) -> Sym {
        self.register_sym(crate::engine::tex::RegKind::Box, n)
    }

    /// Runs `f`, which makes register `n` anew ([`Machine::set_box`]) and records its size and
    /// facts: they are kept aside and each slot is written once, after `f`.
    pub(super) fn box_staged<R>(&mut self, n: Option<i64>, f: impl FnOnce(&mut Self) -> R) -> R {
        self.box_stage_open(n);
        let out = f(self);
        self.box_commit();
        out
    }

    /// [`Machine::box_staged`] in two halves: [`Machine::box_commit`] must follow, with no
    /// return between.
    pub(super) fn box_stage_open(&mut self, n: Option<i64>) {
        self.box_commit();
        if let Some(n) = n {
            let stage = BoxStage { n, global: None, dims: None, facts: Default::default() };
            self.scratch.box_stage = Some(Box::new(stage));
        }
    }

    /// The stage for register `n` once `set_box` made it anew: writes to it go there.
    fn box_stage(&mut self, n: i64) -> Option<&mut BoxStage> {
        self.scratch.box_stage.as_deref_mut().filter(|s| s.n == n && s.global.is_some())
    }

    /// Writes what the stage holds: a slot written before, or one that gets a value, as
    /// `\setbox` assigns it (saved by the group, tex.web § 1077).
    pub(super) fn box_commit(&mut self) {
        let Some(stage) = self.scratch.box_stage.take() else { return };
        let BoxStage { n, global: Some(global), dims, facts } = *stage else { return };
        let facts = match facts.iter().all(|v| matches!(v, Value::Unknown)) {
            true => Value::Unknown,
            false => Value::Facts(Rc::from(facts)),
        };
        let given = dims.is_some();
        let dims = dims.unwrap_or_default();
        for (k, (which, value)) in BOX_SLOTS.into_iter().zip(dims.into_iter().chain([facts])).enumerate() {
            let key = self.box_key(which, n);
            if (k < 3 && given) || !matches!(value, Value::Unknown) || self.env.get(key).is_some() {
                self.env.set_value(key, value, global);
            }
        }
    }

    /// Register `n`'s fact `which` as stored: an interval stays one.
    fn box_fact_raw(&mut self, n: i64, which: &str) -> Value {
        self.box_commit();
        let i = fact_index(which);
        let key = self.box_key("facts", n);
        match self.env.read_value(key).map(|b| &b.value) {
            Some(Value::Facts(f)) => f.get(i).cloned().unwrap_or(Value::Unknown),
            _ => Value::Unknown,
        }
    }

    /// Register `n`'s fact `which` as [`crate::engine::env::Env::value`] reads a slot: an
    /// interval or set is unknown.
    pub(crate) fn box_fact(&mut self, n: i64, which: &str) -> Value {
        match self.box_fact_raw(n, which) {
            Value::Num { .. } | Value::OneOf(_) => Value::Unknown,
            v => v,
        }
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
    pub(crate) fn weaken_boxes(&mut self, global: bool) {
        self.weaken_registers(crate::engine::tex::RegKind::Box, None, Value::Unknown, global);
        self.weaken_box_dimens(None, global);
    }

    /// A write through a box register number known to lie in one of two
    /// intervals
    /// (tex.web § 1241): only those registers and their sizes may change.
    pub(crate) fn weaken_boxes_within(&mut self, within: [(i64, i64); 2], global: bool) {
        let range = within.map(|(lo, hi)| crate::engine::value::Num::range(lo, hi));
        self.weaken_registers(crate::engine::tex::RegKind::Box, Some(&range), Value::Unknown, global);
        self.box_commit();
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
            self.env.weaken(sym, &Value::Unknown, Value::Unknown, global);
        }
    }

    /// The same for `\wd`, `\ht` and `\dp`: `which` names one of them, or
    /// `None` all three.  A void box keeps its zeroes, which is what
    /// `alter_box_dimen` leaves them (tex.web § 1247).
    fn weaken_box_dimens(&mut self, which: Option<&str>, global: bool) {
        self.box_commit();
        let prefix = match which {
            Some(which) => format!("\u{4}box.{which}."),
            None => "\u{4}box.".to_string(),
        };
        for sym in self.bound_shaped(&prefix, "") {
            self.env.weaken(sym, &Value::Unknown, Value::Unknown, global);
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
        if state != BoxState::Void {
            crate::analysis::observe::used(self, n, take);
            // the `\write`s in it ship with each use ([`Machine::box_writes`])
            if let Value::Facts(writes) = self.box_fact(n, "wr")
                && let Some(spent) = self.box_writes_again(&writes)
                && !take
            {
                self.set_box_slot(Some(n), "wr", spent);
            }
        }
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

    /// Box register `register` now holds text set in these character ranges. No text in a
    /// register that held none changes nothing, so a kept effect may set such a box (the
    /// `\strutbox` of every `\selectfont`): its replay asks here again, as the register may
    /// hold text there ([`Machine::replay_memo`]).
    pub(crate) fn set_box_chars(&mut self, register: Option<i64>, ranges: Vec<(u32, u32)>, global: bool) {
        let empty = |v: &[(u32, u32)]| v.iter().all(|r| r.0 >= r.1);
        if let Some(n) = register
            && empty(&ranges)
            && self.box_chars.get(&n).is_none_or(|v| empty(v))
            && !(global && self.box_saves.iter().any(|s| s.1 == n))
            && self.exact()
        {
            return;
        }
        self.side_effects += 1;
        let text = &mut *self.out.facts.text;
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
    fn drop_chars(&mut self, mut ranges: Vec<(u32, u32)>) {
        if self.exact() {
            ranges.retain(|r| r.0 >= self.box_inexact);
            self.lose_chars(ranges);
        }
    }

    /// [`Self::drop_chars`] for text no other path can hold.
    fn lose_chars(&mut self, ranges: Vec<(u32, u32)>) {
        let held = |r: &(u32, u32), all: &[(u32, u32)]| all.iter().any(|h| h.0 < r.1 && r.0 < h.1);
        for r in ranges {
            if r.0 >= r.1
                || held(&r, &self.carried_chars)
                || held(&r, &self.fetched)
                || self.box_chars.values().any(|v| held(&r, v))
            {
                continue;
            }
            let text = &mut *self.out.facts.text;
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
        let text = &mut *self.out.facts.text;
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
        if let Some(stage) = self.scratch.box_stage.as_deref_mut().filter(|s| s.n == n) {
            *stage = BoxStage { n, global: Some(global), dims: None, facts: Default::default() };
            return;
        }
        // A slot never written reads as unknown at every level: only written ones are reset.
        for dimen in BOX_SLOTS {
            let key = self.box_key(dimen, n);
            if self.env.get(key).is_some() {
                self.env.set_value(key, Value::Unknown, global);
            }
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
            self.set_box_slot(register, "lh", h.value());
            self.set_box_slot(register, "ld", d.value());
            self.set_box_slot(register, "lmk", kern.map_or(Value::Unknown, Value::Dimen));
            self.set_box_slot(register, "ln", sum.map_or(Value::Unknown, Value::Dimen));
        }
    }

    /// What register `n` holds where recorded: a vbox of nothing
    /// (`Some(None)`) or of one line, or an hbox that is a line.
    pub(crate) fn box_line(&mut self, n: Option<i64>) -> Option<Option<Line>> {
        let n = n?;
        let slot = |m: &mut Self, which: &'static str| m.box_fact(n, which);
        match slot(self, "one") {
            Value::Int(0) => Some(None),
            Value::Int(1) => {
                let [h, d] = ["lh", "ld"].map(|k| Dim::of(&slot(self, k)));
                let [w, kern, sum] = ["lw", "lmk", "ln"].map(|k| slot(self, k).as_dimen());
                Some(Some((w?, h, d, kern, sum)))
            }
            _ => None,
        }
    }

    pub(crate) fn set_box_slot(&mut self, register: Option<i64>, which: &'static str, value: Value) {
        let Some(n) = register else { return };
        let i = fact_index(which);
        if let Some(stage) = self.box_stage(n) {
            stage.facts[i] = value;
            return;
        }
        // In place, as `\box` changes its register (tex.web § 1079).
        let key = self.box_key("facts", n);
        let mut facts = match self.env.read_value(key).map(|b| &b.value) {
            Some(Value::Facts(f)) => f.to_vec(),
            _ => Vec::new(),
        };
        facts.resize(FACTS.len(), Value::Unknown);
        facts[i] = value;
        self.env.set_value_in_place(key, Value::Facts(facts.into()));
    }

    /// An hbox's last item, which `\unhbox` uncovers for `\unskip` and
    /// relatives (tex.web §§ 1105, 1110). Glue, a kern, a penalty, or
    /// neither (empty toks); joins of different ones read as unknown.
    fn set_box_last(&mut self, register: Option<i64>, last: Last) {
        if register.is_none() {
            return;
        }
        let value = last.discardable().unwrap_or(match last {
            Last::Other | Last::Char(_) | Last::Box | Last::HBox(_) | Last::VBox | Last::Node(_) => {
                Value::Toks(Rc::from([]))
            }
            // Not known: what an earlier box in the register ended with
            // no longer holds.
            _ => Value::Unknown,
        });
        self.set_box_slot(register, "last", value);
        // The type of a node only `\lastnodetype` tells apart.
        let node = if let Last::Node(t) = last { Value::Int(t.into()) } else { Value::Unknown };
        self.set_box_slot(register, "node", node);
        // Which of the others: `\lastbox` after `\unvbox` takes an hbox, a row with its columns.
        let item = match last {
            Last::Char(_) => Value::Int(ITEM_CHAR),
            Last::Other => Value::Int(ITEM_OTHER),
            Last::Box | Last::HBox(None) => Value::Int(ITEM_HBOX),
            Last::HBox(Some(row)) => row.value(),
            Last::VBox => Value::Int(ITEM_VBOX),
            _ => Value::Unknown,
        };
        self.set_box_slot(register, "item", item);
        self.set_box_slot(register, "lig", Value::Unknown);
    }

    /// Whether register `n`'s list holds no forced break.
    fn box_calm(&mut self, n: Option<i64>) -> bool {
        n.is_some_and(|n| self.box_fact(n, "calm") == Value::Int(1))
    }

    /// The forced breaks on register `n`'s list ([`Natural::list_breaks`]).
    fn box_breaks(&mut self, n: Option<i64>) -> Breaks {
        match n.map(|n| self.box_fact(n, "brk")) {
            Some(Value::Breaks(breaks)) => *breaks,
            _ if self.box_calm(n) => Breaks::default(),
            _ if n.is_some_and(|n| matches!(self.box_state(n), BoxState::Void | BoxState::HBox)) => Breaks::default(),
            _ => Breaks::any(),
        }
    }

    fn set_box_breaks(&mut self, register: Option<i64>, breaks: &Breaks) {
        if !breaks.is_empty() {
            self.set_box_slot(register, "brk", Value::Breaks(Rc::new(*breaks)));
        }
    }

    /// How many items, and how many boxes and rules, register `n`'s vbox holds at least.
    fn box_held(&mut self, n: Option<i64>) -> [u8; 2] {
        let least = |m: &mut Self, n, which| m.box_fact(n, which).as_int().and_then(|k| u8::try_from(k).ok());
        ["held", "boxes"].map(|which| n.and_then(|n| least(self, n, which)).unwrap_or(0))
    }

    fn set_box_held(&mut self, register: Option<i64>, held: [u8; 2]) {
        for (which, k) in ["held", "boxes"].into_iter().zip(held).filter(|h| h.1 > 0) {
            self.set_box_slot(register, which, Value::Int(k.into()));
        }
    }

    /// The breaks and boxes of register `register`'s recorded list.
    fn set_box_list(&mut self, register: Option<i64>, items: &[crate::engine::linebreak::Kp]) {
        let breaks = Breaks::of_list(items);
        if breaks.is_empty() {
            self.set_box_calm(register);
        }
        self.set_box_breaks(register, &breaks);
        let boxes = items.iter().filter(|k| matches!(k, crate::engine::linebreak::Kp::Box { .. })).count();
        self.set_box_held(register, [0, boxes.min(u8::MAX.into()) as u8]);
        self.set_box_shrinks(register, [Shrinks::on(items), Shrinks::default()]);
    }

    fn set_box_calm(&mut self, register: Option<i64>) {
        self.set_box_slot(register, "calm", Value::Int(1));
    }

    /// What a box set from register `n`'s keeps of its list: its last
    /// item, whether it holds no forced break, how many items, and its forced breaks.
    fn box_kept(&mut self, n: Option<i64>) -> Kept {
        (self.box_window(n), self.box_calm(n), self.box_held(n), self.box_breaks(n), self.box_shrinks(n))
    }

    /// The glue of infinite shrink register `n`'s list holds ([`Natural::shrinks`]): as its list was packed, else as it
    /// is recorded. The page builder made that of the page finite (tex.web § 1004).
    fn box_shrinks(&mut self, n: Option<i64>) -> [Shrinks; 2] {
        let Some(n) = n else { return Default::default() };
        let packed = ["vshrink", "hshrink"].map(|which| Shrinks::stored(&self.box_fact_raw(n, which)));
        if let [Some(v), Some(h)] = packed {
            return [v, h];
        }
        let list = crate::engine::linebreak::vlist(self.box_fact_slot(n, "vl")).filter(|_| n != OUTPUT_BOX);
        let on = list.map_or(Shrinks::default(), |(items, _)| Shrinks::on(&items));
        match self.box_state(n) {
            BoxState::VBox => [on, Shrinks::default()],
            BoxState::HBox => [Shrinks::default(), on],
            _ => Default::default(),
        }
    }

    fn set_box_shrinks(&mut self, register: Option<i64>, shrinks: [Shrinks; 2]) {
        for (which, n) in ["vshrink", "hshrink"].into_iter().zip(shrinks) {
            self.set_box_slot(register, which, n.value());
        }
    }

    /// The glue, kerns and penalties right under the list's last item, which `\unskip` and
    /// its like uncover one by one after `\unvbox` or `\unhbox` (tex.web §§ 1105, 1110).
    /// The slots are unknown from the first other item on (`set_box` reset them).
    fn set_box_under(&mut self, register: Option<i64>, tail: [Last; TAIL]) {
        for (k, value) in tail.iter().enumerate().skip(1).map_while(|(k, l)| Some((k, l.discardable()?))) {
            self.set_box_slot(register, UNDER[k], value);
        }
    }

    /// The tail `\unvbox` or `\unhbox` of register `n` leaves: its list's last item over
    /// what [`Self::set_box_under`] kept, unknown past that.
    fn box_window(&mut self, n: Option<i64>) -> [Last; TAIL] {
        let mut tail = [Last::UNKNOWN; TAIL];
        tail[0] = self.box_last(n);
        for (k, slot) in tail.iter_mut().enumerate().skip(1) {
            match n.and_then(|n| Last::stored(self.box_fact(n, UNDER[k]))) {
                Some(last) => *slot = last,
                None => break,
            }
        }
        tail
    }

    fn carry_last(&mut self, context: BoxContext, (tail, calm, held, breaks, shrinks): Kept) {
        let last = tail[0];
        if let BoxContext::Set { register, .. } = context {
            self.set_box_last(register, last);
            self.set_box_under(register, tail);
            if calm {
                self.set_box_calm(register);
            }
            self.set_box_held(register, held);
            self.set_box_breaks(register, &breaks);
            self.set_box_shrinks(register, shrinks);
        }
    }

    fn box_last(&mut self, n: Option<i64>) -> Last {
        let Some(n) = n else { return Last::UNKNOWN };
        match self.box_fact(n, "last") {
            Value::Toks(t) if t.is_empty() => {
                match (self.box_fact(n, "node"), self.box_fact(n, "item")) {
                    (Value::Int(t), _) => Last::Node(t as i8),
                    (_, Value::Int(ITEM_CHAR)) => Last::Char(None),
                    // `Other` may be a box of unknown kind.
                    (_, Value::Int(ITEM_OTHER)) => Last::Other,
                    (_, Value::Int(ITEM_HBOX)) => Last::HBox(None),
                    (_, Value::Int(ITEM_VBOX)) => Last::VBox,
                    (_, value) => Row::of(&value).map_or(Last::UNKNOWN, |row| Last::HBox(Some(row))),
                }
            }
            value => Last::stored(value).unwrap_or(Last::UNKNOWN),
        }
    }

    /// A box dimension as stored: `Env::value` reads an interval as unknown.
    fn box_slot(&mut self, key: Sym) -> Value {
        self.box_commit();
        match self.env.num(key) {
            Some((quantity @ crate::engine::value::Quantity::Dimen, num)) => Value::from_num(quantity, num),
            _ => self.env.value(key),
        }
    }

    /// [`Machine::box_slot`] of a fact.
    pub(super) fn box_fact_slot(&mut self, n: i64, which: &str) -> Value {
        match self.box_fact_raw(n, which) {
            v @ (Value::Num { .. } | Value::OneOf(_)) => match v.num() {
                Some((quantity @ crate::engine::value::Quantity::Dimen, num)) => Value::from_num(quantity, num),
                _ => Value::Unknown,
            },
            v => v,
        }
    }

    /// A length register `n` records (`first`: the height of the first box
    /// of its vertical list, the width along its horizontal one).
    pub(super) fn box_dim_slot(&mut self, n: Option<i64>, which: &'static str) -> Option<Dim> {
        let n = n?;
        match self.box_fact_slot(n, which) {
            Value::Dimen(d) => Some(Dim::exact(d)),
            Value::Num { quantity: crate::engine::value::Quantity::Dimen, num, .. } => Some(Dim::range(num.lo, num.hi)),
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
            let key = self.box_key(which, n);
            Dim::of(&self.box_slot(key))
        })
    }

    /// What `hpack` and `vpack` found, kept as the interval it is: a
    /// length satex could not follow is never written down as zero.
    fn set_box_dims(&mut self, register: Option<i64>, dims: [Dim; 3]) {
        let Some(n) = register else { return self.weaken_box_dimens(None, true) };
        if self.box_state(n) == BoxState::Void {
            return;
        }
        if let Some(stage) = self.box_stage(n) {
            stage.dims = Some(dims.map(Dim::value));
            return;
        }
        for (which, dim) in ["wd", "ht", "dp"].into_iter().zip(dims) {
            let key = self.box_key(which, n);
            self.env.set_value_in_place(key, dim.value());
        }
    }

    fn reset_box_dimens(&mut self, n: i64) {
        self.box_commit();
        for dimen in BOX_SLOTS {
            let key = self.box_key(dimen, n);
            if self.env.get(key).is_some() {
                self.env.set_value_in_place(key, Value::Unknown);
            }
        }
    }

    /// `\wd`, `\ht`, `\dp` (tex.web § 420): zero for a void box; what an
    /// assignment gave it, or unknown, otherwise.
    pub(crate) fn box_dimen(&mut self, which: &'static str, n: Option<i64>) -> Option<Value> {
        let n = n?;
        match self.box_state(n) {
            BoxState::Void => Some(Value::Dimen(0)),
            _ => {
                let key = self.box_key(which, n);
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
    pub(crate) fn set_box_dimen(&mut self, which: &'static str, n: Option<i64>, value: Option<i64>) {
        let Some(n) = n else { return self.weaken_box_dimens(Some(which), true) };
        self.box_commit();
        match self.box_state(n) {
            BoxState::Void => {}
            state => {
                let key = self.box_key(which, n);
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
    use super::*;

    /// TeX keeps a length in a 32-bit word (tex.web § 461 checks only a scan); satex holds an i64 interval. A sum past the word is "any length", never a panic: an unknown glue width can reach the i64 ends, and adding two once crashed `hpack` on the newest TeX Live.
    #[test]
    fn lengths_past_the_word_are_any_and_sums_saturate() {
        let huge = Dim::exact(i64::MAX);
        assert!(huge.is_any());
        assert!(Dim { lo: i64::MAX, hi: i64::MAX }.extended_by(Dim { lo: i64::MAX, hi: i64::MAX }).is_any());
        assert!(Dim { lo: i64::MIN, hi: i64::MIN }.reduced_by(Dim { lo: i64::MAX, hi: i64::MAX }).is_any());
        assert_eq!(Dim::exact(3).extended_by(Dim::exact(4)), Dim::exact(7));
    }

    /// Taking glue of unknown specification off a list may take its infinite shrink off or not.
    #[test]
    fn unknown_glue_may_take_an_infinite_shrink_along() {
        let one = Shrinks::ONE;
        assert_eq!(one.without(Last::Glue(Dim::ANY, None, false)), one.perhaps());
        assert_eq!(one.without(Last::Kern(0)), one);
    }

    /// The paragraph shape kept in a join is that of the lines made: with the shape of the side without lines, a later
    /// change of shape would go unseen.
    #[test]
    fn a_join_keeps_the_shape_the_lines_were_made_with() {
        let shape = |shape: u64| Para { shape, ..Para::default() };
        let (bare, made) = (shape(1), Para { lines: (2, 2), ..shape(2) });
        assert_ne!(bare.shape, made.shape);
        assert_eq!(bare.join(made).shape, made.shape);
        assert_eq!(made.join(bare).shape, made.shape);
    }
}

// The methods of `Machine` in the engine modes, by what they do.
mod align;
mod boxes;
mod chars;
mod groups;
mod lists;
mod math;
mod paragraph;
