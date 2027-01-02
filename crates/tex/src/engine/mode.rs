//! //! TeX's modes (tex.web §§ 211-213), as `\ifvmode`, `\ifinner` and the like ask them. The run
//! keeps the set of modes it may be in, and a test decides only when all of them answer alike.

mod lists;
pub use lists::infinite_shrink;

use crate::engine::linebreak::{EJECT_PENALTY, INF_PENALTY};
use crate::engine::tex::{Catcode, Span, Sym, Tok, Token};
use crate::engine::value::{GlueHull, Scaled, Value};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash, serde::Serialize, serde::Deserialize)]
pub struct Modes(pub u8);

impl Modes {
    pub const NONE: Modes = Modes(0);
    pub fn bits(self) -> u8 {
        self.0
    }
    pub fn of_bits(bits: u8) -> Modes {
        Modes(bits)
    }
    pub const VERTICAL: Modes = Modes(1);
    pub const INTERNAL_VERTICAL: Modes = Modes(2);
    pub const HORIZONTAL: Modes = Modes(4);
    pub const RESTRICTED_HORIZONTAL: Modes = Modes(8);
    pub const DISPLAY_MATH: Modes = Modes(16);
    pub const MATH: Modes = Modes(32);
    pub const ANY_VERTICAL: Modes = Modes(1 | 2);
    pub const ANY_HORIZONTAL: Modes = Modes(4 | 8);
    pub const ANY_MATH: Modes = Modes(16 | 32);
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

    pub fn test(self, class: Modes) -> Option<bool> {
        if self.within(class) && !self.is_empty() {
            Some(true)
        } else if !self.meets(class) {
            Some(false)
        } else {
            None
        }
    }

    pub fn map(self, f: impl Fn(Modes) -> Modes) -> Modes {
        (0..6).map(|bit| Modes(1 << bit)).filter(|m| self.meets(*m)).fold(Modes::NONE, |acc, m| acc.union(f(m)))
    }

    pub fn names(self) -> Vec<&'static str> {
        const NAMES: [&str; 6] =
            ["vertical", "internal vertical", "horizontal", "restricted horizontal", "display math", "math"];
        (0..6).filter(|bit| self.0 & (1 << bit) != 0).map(|bit| NAMES[bit]).collect()
    }
}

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
    pub const OUTPUT: u8 = 8;
}

pub type BoxTarget = (Option<i64>, bool, Option<[(i64, i64); 2]>);

pub type GroupEnd = (Option<u8>, u8, Option<BoxTarget>);

pub type Undo = (Dim, Dim, First);

/// The first item's height on a vertical list (tex.web § 1087). Lists that hold an item join apart
/// from those that hold none, as the next item is first only on the latter.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct First {
    height: Option<Dim>,
    pub held: bool,
}

impl First {
    pub fn of(height: Dim) -> First {
        First { height: Some(height), held: true }
    }

    pub fn take(&mut self, height: Dim) {
        self.may_take(height);
        self.held = true;
    }

    pub fn may_take(&mut self, height: Dim) {
        if !self.held {
            self.height = Some(self.height.map_or(height, |h| h.join(height)));
        }
    }

    pub fn join(self, other: First) -> First {
        let height = match (self.height, other.height) {
            (Some(a), Some(b)) => Some(a.join(b)),
            (a, b) => a.or(b),
        };
        First { height, held: self.held && other.held }
    }

    pub fn is_held(self) -> bool {
        self.held
    }

    pub fn may_be(self) -> bool {
        self.height.is_some()
    }

    pub fn value(self) -> Dim {
        let zero = Dim::exact(0);
        self.height.map_or(zero, |h| if self.held { h } else { h.join(zero) })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Nest {
    pub mode: Modes,
    pub list: Modes,
    pub code: Option<u8>,
    /// Whether its end restores every mode. A math group `{…}` gives back only math.
    pub level: bool,
    pub part: u8,
    pub target: Option<BoxTarget>,
    pub shift: Dim,
    pub to: Packing,
    pub material: u16,
    pub natural: Option<Natural>,
    pub placed: bool,
    pub from: u32,
    pub carried: u32,
    pub literals: u32,
    #[serde(default)]
    pub writes: u32,
    pub align: Option<Align>,
    pub conds: u32,
    #[serde(default)]
    pub graf: Option<crate::engine::value::Num>,
    /// The looks at `natural` when the group opened ([`Looked`]).
    #[serde(default)]
    pub looks: Looks,
    #[serde(default)]
    pub direction: Option<i64>,
    #[serde(default)]
    pub spaces: Option<u32>,
}

/// Counts looks at the list, not part of what the group saved: any two compare equal.
#[derive(Clone, Copy, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Looks(pub u64, pub u64);

impl PartialEq for Looks {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Align {
    pub tabskip: Dim,
    pub widest: Option<Dim>,
    pub columns: bool,
    pub exact: Option<Dim>,
    #[serde(default)]
    pub vertical: bool,
}

impl Align {
    pub fn join(self, other: Align) -> Align {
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

pub fn join_targets(a: Option<BoxTarget>, b: Option<BoxTarget>) -> Option<BoxTarget> {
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
    pub fn end(&self) -> GroupEnd {
        (self.code, self.part, self.target)
    }

    pub fn join(self, other: Nest) -> Nest {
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
            looks: Looks(u64::MAX, u64::MAX),
            direction: self.direction.filter(|_| self.direction == other.direction),
        }
    }
}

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

    /// A sum past the word wraps, which is not modeled, so the result is any length.
    pub const fn bounded(lo: Scaled, hi: Scaled) -> Dim {
        if lo < Dim::ANY.lo || hi > Dim::ANY.hi || lo > hi { Dim::ANY } else { Dim { lo, hi } }
    }

    pub fn range(lo: Scaled, hi: Scaled) -> Dim {
        Dim::bounded(lo, hi)
    }

    pub fn known(self) -> Option<Scaled> {
        (self.lo == self.hi).then_some(self.lo)
    }

    pub fn is_any(self) -> bool {
        self == Dim::ANY
    }

    pub fn extended_by(self, other: Dim) -> Dim {
        Dim::bounded(self.lo.saturating_add(other.lo), self.hi.saturating_add(other.hi))
    }

    /// Whether the length `of` a recorded list may be this one, which was followed apart from it.
    pub fn agrees(self, of: Dim) -> bool {
        if of.known().is_some() { self == of } else { self.lo <= of.hi && of.lo <= self.hi }
    }

    pub fn reduced_by(self, other: Dim) -> Dim {
        Dim::bounded(self.lo.saturating_sub(other.hi), self.hi.saturating_sub(other.lo))
    }

    pub fn max(self, other: Dim) -> Dim {
        Dim::bounded(self.lo.max(other.lo), self.hi.max(other.hi))
    }

    pub fn join(self, other: Dim) -> Dim {
        Dim::bounded(self.lo.min(other.lo), self.hi.max(other.hi))
    }

    pub fn times(self, lo: u32, hi: u32) -> Dim {
        let (lo, hi) = (i128::from(lo), i128::from(hi));
        let ends =
            [i128::from(self.lo) * lo, i128::from(self.lo) * hi, i128::from(self.hi) * lo, i128::from(self.hi) * hi];
        let (a, b) = (ends.iter().min().copied().unwrap_or(0), ends.iter().max().copied().unwrap_or(0));
        match (Scaled::try_from(a), Scaled::try_from(b)) {
            (Ok(a), Ok(b)) => Dim::bounded(a, b),
            _ => Dim::ANY,
        }
    }

    pub fn at_least_zero(self) -> Dim {
        self.max(Dim::exact(0))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Interline {
    pub baseline: Dim,
    pub line: Dim,
    pub limit: Dim,
}

impl Interline {
    pub fn distance(self, d: Dim, h: Dim) -> Dim {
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

pub const OPEN_GLYPH: u32 = u32::MAX;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Para {
    pub lines: (u32, u32),
    /// The lines' vertical list, as `vpack` sums it (tex.web § 668): length to the last box's baseline, and its depth. Its first height and `\prevdepth` are the paragraph's `first` and `prev_depth`.
    pub along: Dim,
    pub depth: Dim,
    /// Line parameters `line_break` reads at `\par`: they must not change before.
    pub shape: u64,
    pub lost: bool,
    pub rough: bool,
    pub breakpoints: u32,
    pub below: Last,
    pub glued: bool,
    /// Breakpoints the characters after that glue added: a box or rule right after them takes them back (tex.web § 899).
    #[serde(default)]
    pub hyph: u32,
    pub awkward: bool,
    pub fresh: bool,
    pub items: Option<u32>,
    /// The glyph shaped text begins the list with ([`crate::engine::native`]), which keeps no `items`. [`OPEN_GLYPH`]
    /// until it is settled.
    #[serde(default)]
    pub head: Option<(u32, u32)>,
    pub fit: u8,
    /// On an empty page, the `\topskip` the first box or line is topped up to (tex.web § 1001).
    pub top: Option<Dim>,
    #[serde(default)]
    pub vlist: Option<u32>,
    /// A forced break leads the paragraph; on a math list, that glue may be its first item.
    #[serde(default)]
    pub led: bool,
    #[serde(default)]
    pub wide: bool,
    #[serde(default)]
    pub moved: Option<Last>,
    /// What its words are hyphenated by ([`Machine::hyph_state`]), read where it began (tex.web §§ 1091, 1200). `None`
    /// where that is not known or a word was set in another language: then each may break anywhere.
    #[serde(default)]
    pub language: Option<crate::engine::hyph::Language>,
    /// The language of its last word, where that is another one (tex.web § 1376, `clang`).
    #[serde(default)]
    pub spoken: Option<crate::engine::hyph::Language>,
    #[serde(default)]
    pub since: (u32, u32),
    /// Its text ends in that of a vertical list within (a float, a `\parbox`), whose lines are not this paragraph's.
    #[serde(default)]
    pub aside: bool,
}

impl Para {
    pub fn word(&self) -> (u32, bool, u32) {
        (self.breakpoints, self.glued, self.hyph)
    }

    pub fn set_word(&mut self, word: (u32, bool, u32)) {
        (self.breakpoints, self.glued, self.hyph) = word;
    }

    pub fn join(self, other: Para) -> Para {
        if self == other {
            return self;
        }
        Para {
            lines: (self.lines.0.min(other.lines.0), self.lines.1.max(other.lines.1)),
            along: self.along.join(other.along),
            depth: self.depth.join(other.depth),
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
            head: self.head.filter(|_| self.head == other.head),
            vlist: if self.vlist == other.vlist { self.vlist } else { None },
            led: self.led || other.led,
            wide: self.wide || other.wide,
            moved: Last::moved(self.moved, other.moved),
            language: self.language.filter(|_| self.language == other.language && self.spoken == other.spoken),
            spoken: self.spoken.filter(|_| self.spoken == other.spoken),
            since: if self.since == other.since { self.since } else { (u32::MAX, 0) },
            aside: self.aside && other.aside,
            fit: if self.fit == other.fit { self.fit } else { crate::engine::linebreak::UNFIT },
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

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Packing {
    Natural,
    To(Dim),
    Spread(Dim),
}

impl Packing {
    pub fn size(self, natural: Dim) -> Dim {
        match self {
            Packing::Natural => natural,
            Packing::To(to) => to,
            Packing::Spread(by) => natural.extended_by(by),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct MathSeg {
    pub start: crate::engine::value::Scaled,
    pub height: crate::engine::value::Scaled,
    pub depth: crate::engine::value::Scaled,
    pub after: Option<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Natural {
    pub along: Dim,
    pub height: Dim,
    pub depth: Dim,
    pub wide: Dim,
    pub first: First,
    /// Whether a vertical list holds a box or rule, so the next takes interline glue (tex.web § 679 `prev_depth`). On a paragraph: whether it may still be empty, so `\par` makes no line (§ 1096).
    pub prior: bool,
    pub capped: bool,
    /// The tail, nearest item first: what `\lastskip` reads (tex.web § 424) and `\unskip` uncovers (§ 1105). `\sw@slant` in the LaTeX kernel reaches three deep.
    pub tail: [Last; TAIL],
    pub below: Option<u16>,
    pub row: Option<Sym>,
    /// Items the list holds at least: they leave only from its end (tex.web §§ 1080, 1105). Followed on internal vertical lists.
    pub held: u8,
    #[serde(default)]
    pub boxes: u8,
    /// The font and character of the word being set that ligatures and kerns with the next, not yet counted (tex.web § 1034 `cur_l`).
    pub pending: Option<(u32, u32)>,
    /// A native word's advances and kerns so far, in font units, and whether loose glyphs went onto `along`: XeTeX rounds the word's width once, at its end (`native_word_node`).
    #[serde(default)]
    pub word: (i64, bool),
    pub space_factor: Option<i64>,
    pub ligature: Option<u32>,
    pub covered: Option<u32>,
    pub no_boundary: bool,
    pub undo: [Option<(Last, [Undo; 2])>; TAIL],
    pub solid: u8,
    pub line: Option<Line>,
    /// The forced breaks (penalties of -10000 or less) on it or carried by its `\vadjust` material, in order, each with whether a box came before it. They follow the lines onto the main list (tex.web § 889) and fire the output routine (§ 1005). A LaTeX float brings two, a `\pagebreak` in the same line one more.
    pub forced: Breaks,
    #[serde(default)]
    pub shrinks: [Shrinks; 2],
    /// In inline math: the last math character (family, font, char), whose
    /// italic correction and kern wait for the next (tex.web §§ 752, 755).
    /// `Some(None)`: not known.
    pub math_prev: Option<Option<(i64, u32, u32)>>,
    pub math_class: Option<i8>,
    pub math_pending: Option<u8>,
    /// In inline math: the last atom is a binary one, which turns ordinary
    /// before a relation, closing, punctuation or the end (tex.web § 729):
    /// what its spacing would then take back. `Some(i64::MIN)`: not known.
    pub math_bin: Option<Scaled>,
    pub script: Option<bool>,
    pub math_box: Option<Nucleus>,
    /// In math: the code of the `\mathaccent` or `\radical` ([`RADICAL`]) whose nucleus comes
    /// next (tex.web §§ 1163, 1165);
    /// [`UNKNOWN_CODE`] where paths differ.
    #[serde(default)]
    pub accent: Option<u32>,
    #[serde(default)]
    pub left: Option<(u32, u8)>,
    pub fraction: bool,
    pub numerator: Option<([Scaled; 3], bool, (u8, bool))>,
    pub atoms: Atoms,
    pub style: u8,
    #[serde(default)]
    pub display: bool,
    #[serde(default)]
    pub eqno: Option<(bool, [Dim; 3])>,
    /// tex.web § 1206: a display that is the rows of an alignment, a vertical list.
    #[serde(default)]
    pub rows: bool,
    pub scripted: Option<Scripted>,
    /// In inline math: the formula is no rigid box to the line breaker if
    /// this is not zero. A binary or relation atom came, after which it may
    /// break (tex.web § 761), or glue that may stretch or shrink: how many
    /// of them at most, `u32::MAX` where that is not known.
    pub math_breaks: u32,
    #[serde(default)]
    pub math_seg: Option<MathSeg>,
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
    pub len: u8,
}

pub const ATOMS: usize = 8;

impl Atoms {
    pub fn push(&mut self, class: u8, fam: i64, ch: u32) {
        let i = usize::from(self.len);
        match (i < ATOMS, u16::try_from(ch)) {
            (true, Ok(ch)) if ch < 256 && (0..16).contains(&fam) && class < 8 => {
                self.codes[i] = u16::from(class) << 12 | (fam as u16) << 8 | ch;
                self.len += 1;
            }
            _ => self.len = u8::MAX,
        }
    }

    pub fn ligature(&mut self, ch: u32) {
        match (usize::from(self.len).checked_sub(1).filter(|i| *i < ATOMS), u16::try_from(ch)) {
            (Some(i), Ok(ch)) if ch < 256 => self.codes[i] = self.codes[i] & 0xff00 | ch,
            _ => self.len = u8::MAX,
        }
    }

    pub fn codes(&self) -> Option<&[u16]> {
        self.codes.get(..usize::from(self.len))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Scripted {
    pub sup: bool,
    pub size: [Scaled; 3],
    pub before: [Dim; 3],
    pub after: Dim,
    pub prev: Option<Option<(i64, u32, u32)>>,
    pub boxed: Option<Nucleus>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Nucleus {
    pub height: Scaled,
    pub depth: Scaled,
    pub op: Option<Op>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Op {
    pub italic: Scaled,
    pub width: Scaled,
    pub limits: bool,
    pub before: [Dim; 3],
}

impl Nucleus {
    pub fn plain(height: Scaled, depth: Scaled) -> Nucleus {
        Nucleus { height: height.max(0), depth: depth.max(0), op: None }
    }
}

pub fn half(x: Scaled) -> Scaled {
    if x % 2 != 0 { (x + 1).div_euclid(2) } else { x / 2 }
}

pub const UNKNOWN_CODE: u32 = u32::MAX;

impl Natural {
    pub fn started() -> Self {
        Natural { space_factor: Some(1000), tail: [Last::Empty; TAIL], ..Natural::default() }
    }

    pub fn math_lost(&mut self) {
        if let Some(seg) = self.math_seg.take() {
            self.height = self.height.max(Dim::exact(seg.height));
            self.depth = self.depth.max(Dim::exact(seg.depth));
        }
    }

    pub fn list_breaks(&self, follow: bool) -> Breaks {
        let mut breaks = self.forced;
        if follow || !breaks.is_empty() {
            breaks.box_here(self.boxed_since_break());
        }
        breaks
    }

    pub fn breaks_follow(&mut self, breaks: &Breaks) {
        if breaks.is_empty() {
            return;
        }
        self.forced.append(breaks, Some(true));
        self.pushed(Last::Penalty(EJECT_PENALTY));
        self.pushed(Last::unknown(breaks.end_boxed()));
    }

    pub fn boxed_since_break(&self) -> Option<bool> {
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

    /// A list whose tail is still followed differs from one never followed, so every length widens.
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

    pub fn interline_glue(&self, h: Dim, skips: Option<Interline>) -> Dim {
        match (self.above(), skips) {
            (None, _) => Dim::exact(0),
            (Some(d), Some(skips)) => skips.distance(d, h).reduced_by(d).reduced_by(h),
            (Some(_), None) => Dim::ANY,
        }
    }

    pub fn push_interline(&mut self, h: Dim, spec: Option<crate::engine::value::Glue>, skips: Option<Interline>) {
        let Some(d) = self.above() else { return };
        let width = spec.map_or_else(|| self.interline_glue(h, skips), |g| Dim::exact(g.width));
        let glue = Last::Glue(width, spec.map(|g| GlueHull::exact(&g)), false);
        if d.lo > crate::engine::builtins::IGNORE_DEPTH { self.pushed(glue) } else { self.perhaps(glue) }
    }

    pub fn stack_lines(&mut self, (lo, hi): (u32, u32), h: Dim, d: Dim, skips: Interline) {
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

    pub fn topped(&mut self, h: Dim) -> Dim {
        match self.para.top.take() {
            Some(top) if !self.first.may_be() => h.max(top),
            Some(top) if !self.first.is_held() => h.max(top).join(h),
            _ => h,
        }
    }

    pub fn pushed(&mut self, item: Last) {
        self.undo.copy_within(..TAIL - 1, 1);
        self.undo[0] = None;
        self.row = None;
        self.below = match (self.tail[TAIL - 1], self.below) {
            (Last::Empty, below) => below,
            (out, Some(k)) if out.kind() == Some(k % 2 == 1) => Some(k.saturating_add(1)),
            _ => None,
        };
        self.tail.copy_within(..TAIL - 1, 1);
        if self.tail[1] == Last::Box {
            self.tail[1] = Last::Other;
        }
        self.tail[0] = item;
        self.covered = self.ligature.take();
        self.held = self.held.saturating_add(1);
    }

    /// Whether `\lastskip` and relatives say the same of both lists, after the same items were
    /// taken off too: all but the sums along the list and the paragraph, which neither reads.
    pub fn ends_alike(&self, other: &Natural) -> bool {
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
            tail: n.tail.map(|l| if matches!(l, Last::Char(_)) { Last::Char(None) } else { l }),
            ligature: n.ligature.map(|l| u32::from(l != 0)),
            covered: n.covered.map(|l| u32::from(l != 0)),
            ..*n
        };
        (self.pending, self.tail.map(|l| std::mem::discriminant(&l)))
            == (other.pending, other.tail.map(|l| std::mem::discriminant(&l)))
            && end(self) == end(other)
    }

    pub fn popped(&mut self) {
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

    /// The size of a vertical list whose followed items are all that is left (tex.web § 668), and whether a box is.
    pub fn measured(&mut self, [w, x, d]: [Dim; 3], boxed: bool) {
        (self.along, self.depth, self.wide) = (x, d, w);
        if !boxed {
            self.first = First::default();
        }
    }

    pub fn undone(&self) -> Option<Undo> {
        let (item, [before, after]) = self.undo[0]?;
        (item == self.tail[0] && !matches!(item, Last::Unknown(_)) && after == (self.along, self.depth, self.first))
            .then_some(before)
    }

    pub fn unpacked(&mut self, base: &Natural, items: &[crate::engine::linebreak::Kp]) {
        use crate::engine::linebreak::Kp;
        let mut states = vec![(base.along, base.depth, base.first)];
        for k in items {
            let (along, depth, first) = states[states.len() - 1];
            let first = if first.is_held() { first } else { self.first };
            let on = |size: Scaled| along.extended_by(depth).extended_by(Dim::exact(size));
            states.push(match *k {
                Kp::Box { h, d, .. } => (on(h), Dim::exact(d), first),
                Kp::Glue { w, .. } | Kp::Kern { w, .. } => (on(w), Dim::exact(0), first),
                Kp::Loose { .. } => {
                    let [_, x, d] = crate::engine::linebreak::vpack(&[*k], Scaled::MAX);
                    (along.extended_by(depth).extended_by(x), d, first)
                }
                _ => (along, depth, first),
            });
        }
        let sums = states[items.len()] == (self.along, self.depth, self.first);
        let own = self.tail;
        use crate::engine::linebreak::Kind;
        let folded = |k: &Kp| k.loose() || matches!(k, Kp::Box { kind: Kind::Lines | Kind::Indented, .. });
        let shown = items.iter().rev().take_while(|k| !folded(k)).count();
        for (k, &mine) in own.iter().enumerate() {
            if k >= shown && shown < items.len() {
                self.undo[k..].fill(None);
                break;
            }
            let Some(at) = items.len().checked_sub(k + 1) else {
                self.tail[k..].copy_from_slice(&base.tail[..TAIL - k]);
                self.undo[k..].copy_from_slice(&base.undo[..TAIL - k]);
                break;
            };
            self.tail[k] = match items[at] {
                // The register's own record of the item stands.
                _ if !matches!(mine, Last::Unknown(_)) => mine,
                Kp::Glue { w, st, sto, sh, sho } => {
                    let sto = if st == 0 { 0 } else { sto };
                    use crate::engine::value::{Glue, Stretch};
                    let (stretch, shrink) = (Stretch { amount: st, order: sto }, Stretch { amount: sh, order: sho });
                    Last::Glue(Dim::exact(w), Some(GlueHull::exact(&Glue { width: w, stretch, shrink })), false)
                }
                Kp::Kern { w, .. } => Last::Kern(w),
                Kp::Penalty(p) => Last::Penalty(p),
                Kp::Box { kind: crate::engine::linebreak::Kind::H(_), .. } => Last::HBox(None),
                Kp::Box { kind: crate::engine::linebreak::Kind::V, .. } => Last::VBox,
                _ => Last::Other,
            };
            self.undo[k] = sums.then_some((self.tail[k], [states[at], states[at + 1]]));
        }
    }

    pub fn emptied(&mut self) {
        self.tail = [Last::Empty; TAIL];
        (self.held, self.boxes) = (0, 0);
        self.below = None;
        self.row = None;
    }

    pub fn unpacked_row(&mut self, Row { cols, shape }: Row) {
        self.emptied();
        self.below = Some(0);
        for k in 0..=2 * u32::from(cols) {
            self.pushed(Last::row_item(k as u16));
        }
        self.held = u8::try_from(2 * u32::from(cols) + 1).unwrap_or(u8::MAX);
        self.row = shape;
    }

    pub fn unshape_rows(&mut self) {
        for item in &mut self.tail {
            if let Last::HBox(Some(row)) = item {
                row.shape = None;
            }
        }
    }

    pub fn row_items(&self) -> Option<u16> {
        let shown = self.tail.iter().take_while(|l| **l != Last::Empty).count();
        let total = self.below?.checked_add(u16::try_from(shown).ok()?)?;
        let fits =
            self.tail[..shown].iter().enumerate().all(|(i, l)| l.kind() == Some((total - 1 - i as u16) % 2 == 1));
        fits.then_some(total)
    }

    pub fn as_row(&self) -> Option<Row> {
        self.row_items().filter(|n| n % 2 == 1).map(|n| Row { cols: n / 2, shape: self.row })
    }

    pub fn perhaps(&mut self, item: Last) {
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

    pub fn advance(&mut self, horizontal: bool, by: Dim) {
        if horizontal {
            if !self.para.fresh {
                self.along = self.along.extended_by(by);
            }
        } else {
            self.along = self.along.extended_by(self.depth).extended_by(by);
            self.depth = Dim::exact(0);
            self.first.take(Dim::exact(0));
        }
    }

    pub fn boxed(&mut self, horizontal: bool, [w, h, d]: [Option<Dim>; 3], skips: Option<Interline>) {
        if horizontal {
            self.along = self.along.extended_by(w.unwrap_or(Dim::ANY));
            if let Some(h) = h {
                self.height = self.height.max(h);
            }
            if let Some(d) = d {
                self.depth = self.depth.max(d);
            }
            self.space_factor = Some(1000);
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

    pub fn widen(&mut self, horizontal: bool) {
        let (prior, boxes) = (self.prior, self.boxes);
        self.boxed(horizontal, [Some(Dim::ANY); 3], None);
        self.boxes = boxes;
        if horizontal {
            self.prior = prior;
        }
    }

    pub fn character(&mut self, box_: [Dim; 3]) {
        let sf = self.space_factor;
        self.boxed(true, box_.map(Some), None);
        self.space_factor = sf;
        if self.para.glued {
            self.para.breakpoints = self.para.breakpoints.saturating_add(1);
            self.para.hyph = self.para.hyph.saturating_add(1);
        }
    }

    /// tex.web §§ 894-899: a word after glue is tried once, and dropped where a box or rule (`solid`) follows the characters after the glue at once. Those characters add no breakpoints, and no word is tried until the next glue. Any other item ends the word with its breakpoints kept.
    pub fn word_ends(&mut self, solid: bool) {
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
    pub fn rigid(&self) -> bool {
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

    pub fn drop_break(&mut self) {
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

    pub fn join(mut self, mut other: Natural) -> Natural {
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
            rows: self.rows || other.rows,
            eqno: match (self.eqno, other.eqno) {
                (a, b) if a == b => a,
                (Some((l, a)), Some((r, b))) if l == r => Some((l, std::array::from_fn(|k| a[k].join(b[k])))),
                (Some((l, a)), None) | (None, Some((l, a))) => Some((l, a.map(|x| x.join(Dim::exact(0))))),
                _ => Some((false, [Dim::ANY; 3])),
            },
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
        if self.pending != other.pending
            || self.word != other.word
            || self.style != other.style
            || self.display != other.display
            || self.rows != other.rows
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

pub fn join_prev(a: Option<Dim>, b: Option<Dim>) -> Option<Dim> {
    match (a, b) {
        (None, None) => None,
        (Some(a), Some(b)) => Some(a.join(b)),
        _ => Some(Dim::ANY),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Shrinks {
    pub lo: u8,
    pub hi: u8,
}

impl Shrinks {
    pub const ONE: Shrinks = Shrinks { lo: 1, hi: 1 };

    pub fn of(glue: Option<crate::engine::value::Glue>) -> Shrinks {
        Self::count(usize::from(glue.is_some_and(|g| lists::infinite_shrink(&GlueHull::exact(&g)))))
    }

    pub fn count(n: usize) -> Shrinks {
        let n = u8::try_from(n).unwrap_or(u8::MAX);
        Shrinks { lo: n, hi: n }
    }

    pub fn on(items: &[crate::engine::linebreak::Kp]) -> Shrinks {
        use crate::engine::linebreak::Kp;
        Self::count(items.iter().filter(|k| matches!(k, Kp::Glue { sh, sho, .. } if *sho > 0 && *sh != 0)).count())
    }

    pub fn perhaps(self) -> Shrinks {
        Shrinks { lo: 0, ..self }
    }

    pub fn join(self, other: Shrinks) -> Shrinks {
        Shrinks { lo: self.lo.min(other.lo), hi: self.hi.max(other.hi) }
    }

    pub fn and(self, other: Shrinks) -> Shrinks {
        Shrinks { lo: self.lo.saturating_add(other.lo), hi: self.hi.saturating_add(other.hi) }
    }

    pub fn without(self, last: Last) -> Shrinks {
        let gone = match last {
            Last::Glue(_, Some(g), _) => Shrinks::count(usize::from(lists::infinite_shrink(&g))),
            Last::Glue(_, None, _) | Last::Unknown(_) => Shrinks::ONE.perhaps(),
            _ => Shrinks::default(),
        };
        Shrinks { lo: self.lo.saturating_sub(gone.hi), hi: self.hi.saturating_sub(gone.lo) }
    }

    pub fn value(self) -> Value {
        use crate::engine::value::{Num, Quantity};
        Value::from_num(Quantity::Int, Num::range(self.lo.into(), self.hi.into()))
    }

    pub fn stored(value: &Value) -> Option<Shrinks> {
        let (_, n) = value.num()?;
        let byte = |v: i64| v.clamp(0, u8::MAX.into()) as u8;
        Some(Shrinks { lo: byte(n.lo), hi: byte(n.hi) })
    }
}

/// How far back `\unskip` and relatives are followed.
pub const TAIL: usize = 4;

pub const RULE: i8 = 3;

pub const DISC: i8 = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Last {
    #[default]
    Other,
    Char(Option<(u32, u32)>),
    Glue(Dim, Option<GlueHull>, bool),
    Kern(Scaled),
    Penalty(i64),
    Empty,
    Box,
    HBox(Option<Row>),
    VBox,
    Node(i8),
    Unknown(Reads),
}

pub const NODES: i64 = 1;

pub const PENALTIES: i64 = 2;

pub const ANYTHING: i64 = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Row {
    pub cols: u16,
    pub shape: Option<Sym>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Reads {
    pub skip: Option<GlueHull>,
    pub mu: bool,
    pub kern: Option<Dim>,
    pub penalty: Option<crate::engine::value::Num>,
    pub boxed: Option<bool>,
}

impl Reads {
    /// Whether the list keeps its size when `removed` takes its last item: there is no such item, or it is 0.
    pub fn nothing_of(&self, removed: Removed) -> bool {
        let none = Last::Empty.reads();
        match removed {
            Removed::Glue => self.skip == none.skip,
            Removed::Kern => self.kern == none.kern,
            Removed::Penalty => false,
        }
    }
}

impl Row {
    pub fn value(self) -> Value {
        match (self.shape, char::from_u32(self.cols.into())) {
            (Some(shape), Some(cols)) => {
                let token = |tok| Token { tok, span: Span::default() };
                Value::Toks(Rc::from([token(Tok::Cs(shape)), token(Tok::Chr(cols, Catcode::Other))]))
            }
            _ => Value::Int(self.cols.into()),
        }
    }

    pub fn of(value: &Value) -> Option<Row> {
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

impl Last {
    pub const UNKNOWN: Last = Last::unknown(None);

    pub const fn unknown(boxed: Option<bool>) -> Last {
        Last::Unknown(Reads { skip: None, mu: false, kern: None, penalty: None, boxed })
    }

    pub fn merge(self, other: Last) -> Last {
        match (self, other) {
            _ if self == other => self,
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

    pub fn followed_by(self, moved: Option<Last>) -> Last {
        moved.map_or(self, |last| Last::Other.merge(last))
    }

    pub fn moved(a: Option<Last>, b: Option<Last>) -> Option<Last> {
        a.zip(b).map(|(a, b)| a.merge(b)).or(a).or(b)
    }

    pub fn of_moved(code: i64) -> Option<Last> {
        match code {
            0 => None,
            NODES => Some(Last::Other),
            PENALTIES => Some(Last::Unknown(Reads { penalty: None, ..Last::Other.reads() })),
            _ => Some(Last::UNKNOWN),
        }
    }

    pub fn behind_line(self) -> Last {
        match self.adjusted() {
            NODES => Last::Other,
            _ => self,
        }
    }

    pub fn adjusted(self) -> i64 {
        match self {
            Last::Glue(..) | Last::Kern(_) | Last::Unknown(_) => ANYTHING,
            Last::Penalty(_) => PENALTIES,
            _ => NODES,
        }
    }

    pub fn discardable(self) -> Option<Value> {
        match self {
            Last::Glue(_, Some(g), mu) => Some(g.value(mu)).filter(|v| !matches!(v, Value::Unknown)),
            Last::Kern(k) => Some(Value::Dimen(k)),
            Last::Penalty(p) => Some(Value::Int(p)),
            _ => None,
        }
    }

    pub fn stored(value: Value) -> Option<Last> {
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

    pub fn reads(self) -> Reads {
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

    pub fn row_item(k: u16) -> Last {
        if k % 2 == 1 { Last::HBox(None) } else { Last::Glue(Dim::ANY, None, false) }
    }

    pub fn kind(self) -> Option<bool> {
        match self {
            Last::HBox(None) => Some(true),
            Last::Glue(_, _, false) => Some(false),
            _ => None,
        }
    }
}

impl Reads {
    pub fn value(self, removed: Removed) -> Option<Value> {
        use crate::engine::value::{Num, Quantity};
        let value = match removed {
            Removed::Glue => self.skip?.value(self.mu),
            Removed::Kern => self.kern.map(|d| Value::from_num(Quantity::Dimen, Num::range(d.lo, d.hi)))?,
            Removed::Penalty => Value::from_num(Quantity::Int, self.penalty?),
        };
        (!matches!(value, Value::Unknown)).then_some(value)
    }
}

pub type Line = (Scaled, Dim, Dim, Option<Scaled>, Option<Scaled>);

pub const MATERIAL: u16 = 1;

pub const BOXED: u16 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Removed {
    Glue,
    Kern,
    Penalty,
}

pub enum Item {
    /// Nothing, or a whatsit, mark or insertion (tex.web §§ 655, 669). Which is not told apart, so a later `\unskip` leaves it as it was.
    Zero,
    Node(i8),
    Penalty(Option<i64>),
    Kern(Option<Scaled>),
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
    Mark(Option<crate::engine::linebreak::Kp>),
}

impl Item {
    pub fn glue(width: Option<Scaled>, spec: Option<crate::engine::value::Glue>) -> Item {
        Item::Glue(width.map_or(Dim::ANY, Dim::exact), spec.map(|g| GlueHull::exact(&g)))
    }
}

pub fn join_natural(a: Option<Natural>, b: Option<Natural>) -> Option<Natural> {
    let waits = |n: &Natural| (n.script, n.math_pending, n.numerator);
    a.zip(b).filter(|(a, b)| waits(a) == waits(b)).map(|(a, b)| a.join(b))
}

pub const FORCED: usize = 7;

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
    pub may: May,
    #[serde(default)]
    pub way: Way,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Way {
    pub index: u8,
    pub of: u8,
    pub first: bool,
}

impl Way {
    pub const NONE: Way = Way { index: 0, of: 0, first: false };
}

pub fn covers(way: &[Forced], part: &[Forced]) -> bool {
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

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum May {
    #[default]
    Is,
    Be,
    BePart,
}

impl Forced {
    pub const BOX: Forced = Forced::one((Some(INF_PENALTY as i32), true));

    pub const ANY: Forced = Forced::up_to(u16::MAX);

    pub const fn one(x: (Option<i32>, bool)) -> Forced {
        Forced { unit: [x; 2], two: false, reps: 1, half: false, may: May::Is, way: Way::NONE }
    }

    pub const fn up_to(reps: u16) -> Forced {
        Forced { unit: [(None, true); 2], two: false, reps, half: false, may: May::BePart, way: Way::NONE }
    }

    pub fn or_less(self, before: Forced) -> Forced {
        Forced::up_to(u16::try_from(self.count() + before.count()).unwrap_or(u16::MAX))
    }

    pub fn is_box(self) -> bool {
        self.unit[0] == Forced::BOX.unit[0]
    }

    pub fn take(&mut self, x: (Option<i32>, bool)) -> bool {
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

    pub fn count(self) -> usize {
        (1 + usize::from(self.two)) * usize::from(self.reps) + usize::from(self.half)
    }

    pub fn breaks(self) -> impl Iterator<Item = (Option<i32>, bool)> {
        (0..self.count()).map(move |k| self.unit[k % (1 + usize::from(self.two))])
    }
}

impl Breaks {
    pub fn is_empty(&self) -> bool {
        self.0[0].is_none()
    }

    pub fn unsure(&self) -> bool {
        self.runs().any(|run| run.may != May::Is)
    }

    pub fn runs(&self) -> impl Iterator<Item = Forced> + use<> {
        self.0.into_iter().flatten()
    }

    pub fn last(&self) -> Option<usize> {
        self.0.iter().rposition(Option::is_some)
    }

    pub fn any() -> Breaks {
        let mut breaks = Breaks::default();
        breaks.push(Forced::ANY);
        breaks
    }

    pub fn rest(&self) -> Breaks {
        let mut breaks = Breaks::default();
        match self.runs().fold(0, |k: usize, run| k.saturating_add(run.count())) {
            0 => {}
            k => breaks.push(Forced::up_to(u16::try_from(k).unwrap_or(u16::MAX))),
        }
        breaks
    }

    pub fn of_list(items: &[crate::engine::linebreak::Kp]) -> Breaks {
        use crate::engine::linebreak::Kp;
        let (mut breaks, mut boxed) = (Breaks::default(), false);
        for k in items {
            match *k {
                Kp::Box { .. } => boxed = true,
                Kp::Loose { .. } => boxed |= k.boxed_item(),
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

    pub fn end_boxed(&self) -> Option<bool> {
        match self.runs().last() {
            Some(Forced::BOX) => Some(true),
            Some(run) if run.may != May::Is || run.way.of > 0 => None,
            _ => Some(false),
        }
    }

    pub fn push(&mut self, run: Forced) {
        let i = self.last().map_or(0, |i| i + 1);
        match self.last().and_then(|i| self.0[i]) {
            Some(Forced::ANY) => {}
            Some(last) if i == FORCED => {
                self.0[FORCED - 1] = Some(run.or_less(last));
            }
            _ => self.0[i] = Some(run),
        }
    }

    pub fn force(&mut self, penalty: Option<i32>, boxed: Option<bool>) {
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

    pub fn may_force(&mut self, boxed: Option<bool>) {
        self.box_here(boxed);
        self.push(Forced { may: May::Be, ..Forced::one((None, false)) });
    }

    pub fn box_here(&mut self, boxed: Option<bool>) {
        match (boxed, self.last().and_then(|i| self.0[i])) {
            (Some(false), _) | (_, Some(Forced::BOX)) => {}
            (Some(true), _) => self.push(Forced::BOX),
            (None, Some(last)) if last.is_box() && last.way.of == 0 => {}
            (None, _) => self.push(Forced { may: May::Be, ..Forced::BOX }),
        }
    }

    pub fn box_follows(&mut self) {
        if !self.is_empty() {
            self.box_here(Some(true));
        }
    }

    pub fn box_missing(&mut self, maybe: bool) {
        if let Some(i) = self.last().filter(|&i| self.0[i] == Some(Forced::BOX)) {
            self.0[i] = maybe.then_some(Forced { may: May::Be, ..Forced::BOX });
        }
    }

    pub fn append(&mut self, more: &Breaks, boxed: Option<bool>) {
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

    /// A way that another covers is dropped. Past [`FORCED`] runs, the end of the longest way
    /// becomes that many breaks that may be there, or any number.
    pub fn join(self, other: Breaks) -> Breaks {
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

    pub fn same_as(&self, other: &Breaks) -> usize {
        let mut same = self.0.iter().zip(&other.0).take_while(|(x, y)| x == y && x.is_some()).count();
        let inside = |b: &Breaks, i: usize| b.0.get(i).copied().flatten().is_some_and(|r| r.way.of > 0 && !r.way.first);
        while inside(self, same) || inside(other, same) {
            same -= 1;
        }
        same
    }

    pub fn ways(&self, from: usize) -> Vec<Vec<Forced>> {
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

    pub fn up_to(mut self, n: usize) -> Breaks {
        self.0[n..].fill(None);
        self
    }

    pub fn or_none(self) -> Breaks {
        let mut joined = self.join(Breaks::default());
        joined.box_here(None);
        joined
    }

    pub fn widen(self, next: Breaks) -> Breaks {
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
