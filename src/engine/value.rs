//! TeX base types: number, dimen, glue, muglue, token list (The TeXbook).

use std::rc::Rc;

use serde::{Deserialize, Serialize};

use crate::engine::tex::Token;

pub type Scaled = i64;

/// One point in scaled points (tex.web § 101 `unity`).
pub const UNIT: Scaled = 1 << 16;
pub const MAX_DIMEN: Scaled = (1 << 30) - 1;
/// tex.web § 445: `scan_int` reports "Number too big" and uses this limit instead.
pub const MAX_INT: i64 = (1 << 31) - 1;
/// The most digits `\the` prints for a number's magnitude.
pub const MAX_INT_DIGITS: u32 = MAX_INT.ilog10() + 1;
/// TeX's 32-bit `integer` range. `\advance` (tex.web § 1238) does not check overflow and wraps within it.
pub const WORD_MIN: i64 = i32::MIN as i64;
pub const WORD_MAX: i64 = i32::MAX as i64;

/// `n` as a 32-bit integer, wrapped the way web2c's C arithmetic wraps.
pub fn wrap(n: i64) -> i64 {
    i64::from(n as i32)
}

/// tex.web § 105 `mult_and_add`: `n*x+y` if it stays within `±max_answer`, else `None`.
/// Computed on 32-bit integers as web2c does (`negate` of -2^31 stays -2^31).
/// `mult_integers` is `nx_plus_y` with `y = 0` (bound 2^31-1; `nx_plus_y` bound 2^30-1).
pub fn mult_and_add(n: i64, x: i64, y: i64, max_answer: i64) -> Option<i64> {
    let (mut n, mut x, y, m) = (n as i32, x as i32, y as i32, max_answer as i32);
    if n < 0 {
        x = x.wrapping_neg();
        n = n.wrapping_neg();
    }
    if n == 0 {
        return Some(i64::from(y));
    }
    (x <= m.wrapping_sub(y) / n && x.wrapping_neg() <= m.wrapping_add(y) / n)
        .then(|| i64::from(n.wrapping_mul(x).wrapping_add(y)))
}

/// tex.web § 106 `x_over_n`: `x/n` truncated toward zero on 32-bit
/// integers. `None` (`arith_error`) when `n` is zero.
pub fn x_over_n(x: i64, n: i64) -> Option<i64> {
    let (mut x, mut n) = (x as i32, n as i32);
    if n == 0 {
        return None;
    }
    if n < 0 {
        x = x.wrapping_neg();
        n = n.wrapping_neg();
    }
    // web2c's C folds `-((-x) div n)` to `x div n`: -2^31 / 2 is -2^30 though `-x` wraps.
    Some(i64::from(x.wrapping_div(n)))
}

/// tex.web § 1229 `trap_zero_glue`: a zero glue stored in a register becomes `zero_glue`, of normal order.
pub fn trap_zero_glue(value: Value) -> Value {
    let zero = |g: &Glue| g.width == 0 && g.stretch.amount == 0 && g.shrink.amount == 0;
    match value {
        Value::Glue(g) if zero(&g) => Value::Glue(Glue::default()),
        Value::MuGlue(g) if zero(&g) => Value::MuGlue(Glue::default()),
        other => other,
    }
}
/// tex.web § 452: fraction digits past these cannot change the value.
const MAX_DECIMAL_DIGITS: usize = 17;
const MAX_FIL_ORDER: u8 = 3;

/// tex.web § 458, with pdfTeX's and LuaTeX's `nd`/`nc`: each ⟨unit⟩ as `n/d` of a point. The one unit table.
pub(crate) const UNITS: [(&str, i64, i64); 12] = [
    ("pt", 1, 1),
    ("pc", 12, 1),
    ("in", 7227, 100),
    ("bp", 7227, 7200),
    ("cm", 7227, 254),
    ("mm", 7227, 2540),
    ("dd", 1238, 1157),
    ("cc", 14856, 1157),
    ("nd", 685, 642),
    ("nc", 1370, 107),
    ("sp", 1, 65536),
    // Math units are stored as points; only the printed name differs (tex.web § 455).
    ("mu", 1, 1),
];

/// A glue's stretch or shrink component: an amount and an order of infinity
/// (`fil`, `fill`, `filll`). Half of a [`Glue`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Stretch {
    pub amount: Scaled,
    pub order: u8,
}

/// TeX glue: a natural [`Scaled`] width plus [`Stretch`] and shrink. What
/// `\skip` registers and rubber lengths like `\hfill` hold.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Glue {
    pub width: Scaled,
    pub stretch: Stretch,
    pub shrink: Stretch,
}

/// The quantity kind an abstract number stands for. A count and a dimension share one [`Num`];
/// glue has one per component (tex.web § 150, [`Value::GlueNum`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Quantity {
    Int,
    Dimen,
    Glue,
    MuGlue,
}

/// What a `\count`, `\dimen`, `\skip` or `\toks` register holds, or `Unknown` when not pinned down.
/// Read per [`crate::engine::tex::Sym`] by [`crate::engine::env::Env::value`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub enum Value {
    Int(i64),
    Dimen(Scaled),
    Glue(Glue),
    MuGlue(Glue),
    Toks(#[serde(with = "crate::fixed::shared")] Rc<[Token]>),
    #[default]
    Unknown,
    /// A color, as xcolor stores one in `\\color@⟨name⟩` (xcolor § 2.5).
    Color(Colors),
    /// A count or dimension known only to lie in an interval: what a join past `limits.value_set`,
    /// arithmetic or a typesetting result leaves. A test decides by the interval.
    Num {
        quantity: Quantity,
        num: Num,
        /// What it is exactly, over unknowns that are one value each ([`Lin`]).
        #[serde(default)]
        form: Option<Lin>,
    },
    /// Glue with inexact components: one interval per component. The glue form of [`Value::Num`].
    GlueNum {
        quantity: Quantity,
        hull: Box<GlueHull>,
    },
    /// A few possible values of one kind, in a fixed order: up to `limits.value_set` exact values,
    /// or up to `limits.interval_set` if intervals are among them. The one set lift for every kind
    /// ([`Value::join`]). Read as a plain value it is unknown.
    OneOf(Rc<[Value]>),
    /// A recorded vertical list, as `\vsplit` and the page builder read it
    /// (tex.web §§ 968-979, 1012-1014): its items, its marks' texts by index.
    List(Rc<[crate::engine::linebreak::Kp]>, Rc<[Rc<[Token]>]>),
    /// The facts a box register records beside its state and size. The fields are set together
    /// (tex.web § 1077), so one write per box; they join and widen one by one.
    Facts(Rc<[Value]>),
    /// The forced breaks on a box register's list, one of its [`Value::Facts`].
    Breaks(Rc<crate::engine::mode::Breaks>),
    /// A language's hyphenation patterns (tex.web § 934). No TeX code reads them, and a kernel
    /// holds millions, so they are no tokens.
    Chars(Rc<str>),
}

/// Atoms a [`Lin`] holds at most: past them a sum is its interval alone.
pub const LIN_ATOMS: usize = 2;

/// A number as `Σ k·x + c` over atoms `x`: typed digits or a printed dimension, each one value on a
/// path. Kept where TeX's integer arithmetic is exact (no rounding, no overflow), so `x - x` is 0
/// where intervals only know `[-w, w]`. An atom never changes, so a register written anew needs no
/// invalidation: its new value has a new form or none.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Lin {
    /// By atom, in order; a zero factor is an empty place.
    terms: [(crate::engine::tex::Sym, i64); LIN_ATOMS],
    c: i64,
}

impl Lin {
    pub fn constant(c: i64) -> Lin {
        Lin { terms: [(crate::engine::tex::Sym(0), 0); LIN_ATOMS], c }
    }

    pub fn atom(x: crate::engine::tex::Sym) -> Lin {
        let mut lin = Lin::constant(0);
        lin.terms[0] = (x, 1);
        lin
    }

    /// The number, when no atom is left.
    pub fn value(&self) -> Option<i64> {
        self.terms().next().is_none().then_some(self.c)
    }

    pub fn terms(&self) -> impl Iterator<Item = (crate::engine::tex::Sym, i64)> + '_ {
        self.terms.iter().copied().filter(|t| t.1 != 0)
    }

    /// `self + k·other`. `None` past [`LIN_ATOMS`] atoms or `i64`.
    pub fn add(&self, other: &Lin, k: i64) -> Option<Lin> {
        let mut out = *self;
        out.c = self.c.checked_add(other.c.checked_mul(k)?)?;
        for (x, b) in other.terms() {
            let b = b.checked_mul(k)?;
            match out.terms.iter_mut().find(|t| t.1 != 0 && t.0 == x) {
                Some(t) => t.1 = t.1.checked_add(b)?,
                None => *out.terms.iter_mut().find(|t| t.1 == 0)? = (x, b),
            }
        }
        for t in &mut out.terms {
            if t.1 == 0 {
                *t = (crate::engine::tex::Sym(0), 0);
            }
        }
        // One order, so that equal forms compare equal.
        out.terms.sort_unstable_by_key(|t| (t.1 == 0, t.0));
        Some(out)
    }

    pub fn scale(&self, k: i64) -> Option<Lin> {
        Lin::constant(0).add(self, k)
    }

    /// `self / d` where every factor divides: then TeX's truncating or rounding division is exact.
    pub fn divide(&self, d: i64) -> Option<Lin> {
        let divides = |n: i64| d != 0 && n % d == 0;
        (divides(self.c) && self.terms().all(|t| divides(t.1))).then(|| {
            let mut out = *self;
            out.terms.iter_mut().for_each(|t| t.1 /= d);
            out.c /= d;
            out
        })
    }

    /// The atoms renamed by `f`.
    pub fn rename(&self, f: impl Fn(crate::engine::tex::Sym) -> crate::engine::tex::Sym) -> Option<Lin> {
        self.terms().try_fold(Lin::constant(self.c), |acc, (x, k)| acc.add(&Lin::atom(f(x)), k))
    }

    /// Its interval, each atom in the interval `of` gives it.
    pub fn range(&self, of: impl Fn(crate::engine::tex::Sym) -> Option<Num>) -> Option<Num> {
        self.terms().try_fold(Num::exact(self.c), |acc, (x, k)| {
            let n = of(x)?;
            let (a, b) = (n.lo.checked_mul(k)?, n.hi.checked_mul(k)?);
            Some(Num::range(acc.lo.checked_add(a.min(b))?, acc.hi.checked_add(a.max(b))?))
        })
    }
}

/// [`SetLimits::default`](crate::engine::env::SetLimits)'s values. A run takes `limits.value_set`.
pub const MAY_VALUES: usize = 5;
/// [`SetLimits::default`](crate::engine::env::SetLimits)'s intervals. A run takes `limits.interval_set`.
pub const MAY_INTERVALS: usize = 4;

/// An abstract number (scaled points, or one glue component) in the interval `[lo, hi]`.
/// The full interval of its kind is the lattice top, which widening reaches. Exact values are
/// [`Value::OneOf`]'s. `nz` excludes 0 from an interval around it, for `\the`'s output and for tests against 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Num {
    pub lo: i64,
    pub hi: i64,
    #[serde(default)]
    pub nz: bool,
}

impl Num {
    /// The values as every answer shows them (`⟨0 to 9⟩`), a dimension's (`dimen`) in points.
    pub fn shown(&self, dimen: bool) -> String {
        let one = |n: i64| if dimen { render_dimen(n as Scaled) } else { n.to_string() };
        let all = Num::full(dimen);
        match (self.lo, self.hi) {
            (lo, hi) if lo <= all.lo && hi >= all.hi => format!("⟨any {}⟩", if dimen { "length" } else { "number" }),
            (lo, hi) if lo == hi => one(lo),
            (lo, hi) if hi >= all.hi => format!("⟨{} or more⟩", one(lo)),
            (lo, hi) if lo <= all.lo => format!("⟨{} or less⟩", one(hi)),
            (lo, hi) if hi == lo + 1 => format!("⟨{} or {}⟩", one(lo), one(hi)),
            (lo, hi) => format!("⟨{} to {}⟩", one(lo), one(hi)),
        }
    }

    pub fn exact(n: i64) -> Num {
        Num { lo: n, hi: n, nz: false }
    }

    /// Whether anything is known of it: some 32-bit number is not in it.
    pub fn is_bounded(&self) -> bool {
        self.lo > -MAX_INT || self.hi < MAX_INT
    }
    pub fn range(lo: i64, hi: i64) -> Num {
        Num { lo: lo.min(hi), hi: hi.max(lo), nz: false }
    }

    /// `[lo, hi]`, excluding 0 when `nz`. An end at 0 moves inward, and `nz`
    /// is kept only while 0 lies strictly inside. `None` when empty.
    pub fn without_zero(lo: i64, hi: i64, nz: bool) -> Option<Num> {
        let lo = if nz && lo == 0 { 1 } else { lo };
        let hi = if nz && hi == 0 { -1 } else { hi };
        (lo <= hi).then_some(Num { lo, hi, nz: nz && lo < 0 && hi > 0 })
    }

    /// How far its ends stand apart: of an interval no bound was found for, more than an `i64` holds.
    pub fn width(&self) -> u64 {
        self.hi.abs_diff(self.lo)
    }

    /// Whether 0 is not among its values.
    pub fn excludes_zero(&self) -> bool {
        self.nz || self.lo > 0 || self.hi < 0
    }

    /// Greatest lower bound: the values both hold. `None` when none.
    pub fn meet(&self, other: &Num) -> Option<Num> {
        Num::without_zero(self.lo.max(other.lo), self.hi.min(other.hi), self.nz || other.nz)
    }

    /// Every value a scan of this kind gives: a dimension within `\maxdimen` (tex.web § 461), a count
    /// down to `-2^31` via `\advance` (§ 1238). Stored dimensions are [`crate::engine::mode::Dim::ANY`].
    pub fn full(dimen: bool) -> Num {
        match dimen {
            true => Num::range(-MAX_DIMEN, MAX_DIMEN),
            false => Num::range(WORD_MIN, WORD_MAX),
        }
    }

    /// Least upper bound: the interval spanning both.
    pub fn join(&self, other: &Num) -> Num {
        let nz = self.excludes_zero() && other.excludes_zero();
        Num::without_zero(self.lo.min(other.lo), self.hi.max(other.hi), nz).expect("a join is never empty")
    }

    /// Widening: a bound that grew goes to the end of TeX's 32-bit range, not `\maxdimen`, which
    /// `\advance` may pass (tex.web § 1238), so a loop that keeps advancing stays covered.
    pub fn widen(&self, next: &Num) -> Num {
        let lo = if next.lo < self.lo { WORD_MIN } else { self.lo };
        let hi = if next.hi > self.hi { WORD_MAX } else { self.hi };
        let nz = self.excludes_zero() && next.excludes_zero();
        Num::without_zero(lo, hi, nz).expect("a widening is never empty")
    }

    /// The negated values. -2^31 negates to itself on 32 bits, as in [`Num::lift`].
    pub fn neg(&self) -> Num {
        match self.lo > WORD_MIN {
            true => Num { nz: self.nz, ..Num::range(-self.hi, -self.lo) },
            false if self.hi <= WORD_MIN => *self,
            false => Num { nz: self.excludes_zero(), ..Num::range(WORD_MIN, WORD_MAX) },
        }
    }

    /// The absolute values, -2^31 among them where it is one of `self`.
    pub fn abs(&self) -> Num {
        if self.lo >= 0 {
            *self
        } else if self.hi <= 0 || self.lo <= WORD_MIN {
            self.neg()
        } else {
            Num::range(if self.nz { 1 } else { 0 }, self.hi.max(-self.lo))
        }
    }

    /// Interval arithmetic: `exact` at a point when both ends agree, else `ideal` (`None` only at a
    /// zero divisor) at the corners, cut at zero. Each operation is monotone per argument on a
    /// constant-sign part, so the corners bound it. An ideal result outside `range` is an error, or
    /// with `wrap` a 32-bit wrap-around. `None` when every combination errors.
    pub fn lift(
        args: &[&Num],
        range: (i64, i64),
        wrap: bool,
        exact: impl Fn(&[i64]) -> Option<i64>,
        ideal: impl Fn(&[i64]) -> Option<i64>,
    ) -> (Option<Num>, bool) {
        if args.iter().all(|a| a.lo == a.hi) {
            let point: Vec<i64> = args.iter().map(|a| a.lo).collect();
            return match exact(&point) {
                Some(v) => (Some(Num::exact(v)), false),
                None => (None, true),
            };
        }
        let combos = |pts: &[Vec<i64>]| -> Vec<Vec<i64>> {
            pts.iter().fold(vec![Vec::new()], |acc, xs| {
                acc.iter().flat_map(|c| xs.iter().map(move |&x| [c.clone(), vec![x]].concat())).collect()
            })
        };
        let pts: Vec<Vec<i64>> = args
            .iter()
            .map(|a| {
                let mut p = vec![a.lo, a.hi];
                p.extend([-1, 0, 1].into_iter().filter(|v| a.lo <= *v && *v <= a.hi));
                p
            })
            .collect();
        let (mut lo, mut hi, mut err, mut any, mut wrapped) = (i64::MAX, i64::MIN, false, false, false);
        // The ideal results' hull bounds every value: past one bound, every concrete run errs.
        let (mut ilo, mut ihi, mut undefined) = (i64::MAX, i64::MIN, false);
        for c in combos(&pts) {
            // Past a corner's overflow, the values up to the bound stay reachable.
            let Some(v) = ideal(&c) else {
                (err, any, lo, hi, undefined) = (true, true, range.0, range.1, true);
                continue;
            };
            (ilo, ihi) = (ilo.min(v), ihi.max(v));
            if v < range.0 || v > range.1 {
                if wrap {
                    wrapped = true;
                } else {
                    err = true;
                }
            }
            any = true;
            lo = lo.min(v.clamp(range.0, range.1));
            hi = hi.max(v.clamp(range.0, range.1));
        }
        if wrapped {
            return (Some(Num::range(WORD_MIN, WORD_MAX)), err);
        }
        // -2^31 negates to itself on 32 bits (tex.web § 105): no certain error there.
        if !wrap && !undefined && args.iter().all(|a| a.lo > WORD_MIN) && (ilo > range.1 || ihi < range.0) {
            return (None, true);
        }
        (any.then(|| Num::range(lo, hi)), err)
    }

    /// The set lift for arithmetic (TeX's one set lift, on exact numbers): every `exact` combination
    /// of bounded sets, deduplicated, while there are at most `members` of them and at most 64 combined
    /// points, as enumerating costs the product of the set sizes. `None` otherwise: the caller falls
    /// back to [`Num::lift`] on the hulls.
    pub fn lift_points(
        sets: &[&[i64]],
        members: usize,
        exact: impl Fn(&[i64]) -> Option<i64>,
    ) -> Option<(Exacts, bool)> {
        let count = sets.iter().map(|s| s.len()).product::<usize>();
        const MAX_POINTS: usize = 64;
        if count > MAX_POINTS {
            return None;
        }
        // Mostly one or two points: held inline.
        let (mut out, mut err) = (Exacts::new(), false);
        // Up to three operands: no heap.
        let mut c: smallvec::SmallVec<[i64; 4]> = smallvec::smallvec![0; sets.len()];
        // The combinations in order, the last set's member changing fastest.
        for k in 0..count {
            let mut rest = k;
            for (x, xs) in c.iter_mut().zip(sets).rev() {
                (*x, rest) = (xs[rest % xs.len()], rest / xs.len());
            }
            match exact(&c) {
                Some(v) => {
                    if !out.contains(&v) {
                        out.push(v);
                    }
                }
                None => err = true,
            }
        }
        (!out.is_empty() && out.len() <= members).then_some((out, err))
    }

    /// `self relation other` when the interval alone decides it, else `None`.
    pub fn compare(&self, relation: char, other: &Num) -> Option<bool> {
        match relation {
            '<' if self.hi < other.lo => Some(true),
            '<' if self.lo >= other.hi => Some(false),
            '>' if self.lo > other.hi => Some(true),
            '>' if self.hi <= other.lo => Some(false),
            '=' if self.lo == self.hi && other.lo == other.hi && self.lo == other.lo => Some(true),
            '=' if self.hi < other.lo || self.lo > other.hi => Some(false),
            // A number known to be nonzero, compared with 0.
            '=' if (self.excludes_zero() && *other == Num::exact(0))
                || (other.excludes_zero() && *self == Num::exact(0)) =>
            {
                Some(false)
            }
            _ => None,
        }
    }

    /// Whether it is odd, when the interval is a single value.
    pub fn odd(&self) -> Option<bool> {
        (self.lo == self.hi).then_some(self.lo % 2 != 0)
    }

    /// Narrows `self` to where `self relation bound` is `holds`: what a test teaches its arm.
    /// `None` when no value fits.
    pub fn narrow(&self, relation: char, bound: i64, holds: bool) -> Option<Num> {
        let (lo, hi) = match (relation, holds) {
            ('<', true) => (self.lo, self.hi.min(bound.saturating_sub(1))),
            ('<', false) => (self.lo.max(bound), self.hi),
            ('>', true) => (self.lo.max(bound.saturating_add(1)), self.hi),
            ('>', false) => (self.lo, self.hi.min(bound)),
            ('=', true) => (bound.max(self.lo), bound.min(self.hi)),
            // Not equal to the bound: an end at the bound moves inward.
            ('=', false) => (
                if self.lo == bound { self.lo.saturating_add(1) } else { self.lo },
                if self.hi == bound { self.hi.saturating_sub(1) } else { self.hi },
            ),
            _ => (self.lo, self.hi),
        };
        // Known to be nonzero from now on.
        let nz = self.nz || (relation == '=' && !holds && bound == 0);
        Num::without_zero(lo, hi, nz)
    }
}

/// A glue's abstract form (tex.web § 150): one interval per component, lifted componentwise as
/// [`Colors`] does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlueHull {
    pub width: Num,
    pub stretch: Num,
    pub stretch_order: Num,
    pub shrink: Num,
    pub shrink_order: Num,
}

impl GlueHull {
    pub fn exact(g: &Glue) -> GlueHull {
        GlueHull {
            width: Num::exact(g.width),
            stretch: Num::exact(g.stretch.amount),
            stretch_order: Num::exact(i64::from(g.stretch.order)),
            shrink: Num::exact(g.shrink.amount),
            shrink_order: Num::exact(i64::from(g.shrink.order)),
        }
    }

    /// Every glue of the kind: any 32-bit words, as `\advance` checks no component against `\maxdimen` (tex.web § 1239).
    pub fn full() -> GlueHull {
        GlueHull {
            width: Num::full(false),
            stretch: Num::full(false),
            stretch_order: Num::range(0, i64::from(MAX_FIL_ORDER)),
            shrink: Num::full(false),
            shrink_order: Num::range(0, i64::from(MAX_FIL_ORDER)),
        }
    }

    /// The one glue it is, when every component is exact.
    pub fn glue(&self) -> Option<Glue> {
        let one = |n: Num| (n.lo == n.hi).then_some(n.lo);
        let part =
            |amount: Num, order: Num| Some(Stretch { amount: one(amount)?, order: u8::try_from(one(order)?).ok()? });
        Some(Glue {
            width: one(self.width)?,
            stretch: part(self.stretch, self.stretch_order)?,
            shrink: part(self.shrink, self.shrink_order)?,
        })
    }

    /// The glue a value may be, coerced as [`crate::engine::scan`]'s `glue_of`
    /// does; a set lift joins its members.
    pub fn of(value: &Value) -> Option<GlueHull> {
        let zero = GlueHull::exact(&Glue::default());
        match value {
            Value::Glue(g) | Value::MuGlue(g) => Some(GlueHull::exact(g)),
            Value::Int(n) | Value::Dimen(n) => Some(GlueHull { width: Num::exact(*n), ..zero }),
            Value::Num { num, .. } => Some(GlueHull { width: *num, ..zero }),
            Value::GlueNum { hull, .. } => Some(**hull),
            Value::OneOf(set) => set.iter().map(GlueHull::of).reduce(|a, b| Some(a?.join(&b?)))?,
            _ => None,
        }
    }

    /// As a value: the exact glue where it is one, unknown where it may be
    /// any, else the hull.
    pub fn value(self, mu: bool) -> Value {
        match self.glue() {
            Some(g) if mu => Value::MuGlue(g),
            Some(g) => Value::Glue(g),
            None if self == GlueHull::full() => Value::Unknown,
            None => {
                Value::GlueNum { quantity: if mu { Quantity::MuGlue } else { Quantity::Glue }, hull: Box::new(self) }
            }
        }
    }

    /// tex.web § 461: a minus sign negates every amount, not the orders.
    pub fn neg(&self) -> GlueHull {
        GlueHull { width: self.width.neg(), stretch: self.stretch.neg(), shrink: self.shrink.neg(), ..*self }
    }

    /// tex.web § 1239: `self` advanced by `by`. Widths add on 32 bits, past `\maxdimen` and wrapping; of two infinities the higher
    /// order stands, unless what is added has none of it; equal orders add. Orders not
    /// known apart give every case.
    pub fn add(&self, by: &GlueHull) -> GlueHull {
        let sum = |a: Num, b: Num| {
            let word = (WORD_MIN, WORD_MAX);
            let sum = Num::lift(&[&a, &b], word, true, |v| Some(wrap(v[0] + v[1])), |v| Some(v[0] + v[1])).0;
            sum.unwrap_or(Num::full(false))
        };
        let part = |a: Num, ao: Num, b: Num, bo: Num| {
            let (amount, order) = if ao.lo == ao.hi && ao == bo {
                (sum(a, b), ao)
            } else if bo.hi < ao.lo && a.excludes_zero() {
                (a, ao)
            } else if ao.hi < bo.lo && b.excludes_zero() {
                (b, bo)
            } else {
                (a.join(&b).join(&sum(a, b)), ao.join(&bo))
            };
            // An amount of zero is of normal order.
            (amount, if amount.excludes_zero() { order } else { order.join(&Num::exact(0)) })
        };
        let (stretch, stretch_order) = part(self.stretch, self.stretch_order, by.stretch, by.stretch_order);
        let (shrink, shrink_order) = part(self.shrink, self.shrink_order, by.shrink, by.shrink_order);
        GlueHull { width: sum(self.width, by.width), stretch, stretch_order, shrink, shrink_order }
    }

    /// Least upper bound, componentwise.
    pub fn join(&self, other: &GlueHull) -> GlueHull {
        GlueHull {
            width: self.width.join(&other.width),
            stretch: self.stretch.join(&other.stretch),
            stretch_order: self.stretch_order.join(&other.stretch_order),
            shrink: self.shrink.join(&other.shrink),
            shrink_order: self.shrink_order.join(&other.shrink_order),
        }
    }
}

named_enum! {
    /// One of xcolor's color models (xcolor, table 3), with the two pseudo
    /// models that name a color instead of measuring one.
    #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
    pub enum Model {
        Rgb => "rgb",
        Cmy => "cmy",
        Cmyk => "cmyk",
        Hsb => "hsb",
        Gray => "gray",
        /// `RGB`, whole numbers up to `\rangeRGB`.
        IntRgb => "RGB",
        /// `HTML`, six hexadecimal digits.
        Html => "HTML",
        /// `HSB`, whole numbers up to `\rangeHSB`.
        IntHsb => "HSB",
        /// `Gray`, whole numbers up to `\rangeGray`.
        IntGray => "Gray",
        /// `Hsb`, a hue in degrees up to `\rangeHsb`.
        DegHsb => "Hsb",
        /// `tHsb`, `Hsb` with the hue transformed by `\rangetHsb`.
        DegTHsb => "tHsb",
        /// `wave`, a wavelength in nanometres.
        Wave => "wave",
        Named => "named",
        Ps => "ps",
    }
}

impl Model {
    /// How many components the model takes. `HTML` counts the three bytes
    /// its six digits spell.
    pub fn arity(self) -> usize {
        match self {
            Model::Cmyk => 4,
            Model::Gray | Model::IntGray | Model::Wave => 1,
            Model::Named | Model::Ps => 0,
            _ => 3,
        }
    }

    /// What `\XC@coremodel` converts it to before xcolor stores it.
    pub fn core(self) -> Model {
        match self {
            Model::IntRgb | Model::Html => Model::Rgb,
            Model::IntHsb | Model::DegHsb | Model::DegTHsb | Model::Wave => Model::Hsb,
            Model::IntGray => Model::Gray,
            other => other,
        }
    }

    /// Range of component `i` in scaled points: xcolor's `\rangeRGB`, `\rangeHSB`, `\rangeHsb` and
    /// `\rangeGray` defaults, where the model is scaled by one. `None` without components.
    pub fn bounds(self, i: usize) -> Option<(Scaled, Scaled)> {
        let top = match self {
            Model::Rgb | Model::Cmy | Model::Cmyk | Model::Hsb | Model::Gray => UNIT,
            Model::IntRgb | Model::Html => 255 * UNIT,
            Model::IntHsb => 240 * UNIT,
            Model::IntGray => 15 * UNIT,
            Model::DegHsb | Model::DegTHsb if i == 0 => 360 * UNIT,
            Model::DegHsb | Model::DegTHsb => UNIT,
            // Every wavelength outside this is black (xcolor § 2.3).
            Model::Wave => return (i == 0).then_some((363 * UNIT, 814 * UNIT)),
            Model::Named | Model::Ps => return None,
        };
        (i < self.arity()).then_some((0, top))
    }

    /// Whether the model's components are written as whole numbers.
    pub fn whole(self) -> bool {
        matches!(self, Model::IntRgb | Model::Html | Model::IntHsb | Model::IntGray)
    }
}

/// A color as xcolor holds it: a model and one abstract number per component, in scaled points
/// (as `\strip@pt` of a `\dimen`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color {
    pub model: Model,
    pub components: Rc<[Num]>,
}

impl Color {
    pub fn new(model: Model, components: Vec<Num>) -> Color {
        Color { model, components: components.into() }
    }

    /// The color exactly, when every component is one value.
    pub fn exact(&self) -> Option<Vec<Scaled>> {
        self.components.iter().map(|c| (c.lo == c.hi).then_some(c.lo)).collect()
    }

    /// `1,0.50195,0`, as xcolor writes the spec.
    pub fn spell(&self) -> String {
        self.components.iter().map(spell_component).collect::<Vec<_>>().join(",")
    }
}

/// `1`, `0.50195`, `?` for a component that is not one value.
fn spell_component(c: &Num) -> String {
    if c.lo != c.hi {
        return "?".into();
    }
    let mut s = render_dimen(c.lo);
    s.truncate(s.len() - "pt".len());
    match s.strip_suffix(".0") {
        Some(whole) => whole.to_string(),
        None => s,
    }
}

/// What a color-valued binding may hold: one model, each component bounded by a [`Num`]. Exact colors
/// are [`Color::exact`]; a set of them is [`Value::OneOf`], not a set of `Colors`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Colors {
    /// Component-wise bounds over every member.
    pub hull: Color,
}

impl Colors {
    pub fn exact(color: Color) -> Colors {
        Colors { hull: color }
    }

    /// Least upper bound. Two models have no common bound: xcolor's conversion rounds to scaled points,
    /// so a converted spec is not what the other model would store. `None` goes to [`Value::Unknown`].
    pub fn join(&self, other: &Colors) -> Option<Colors> {
        if self.hull.model != other.hull.model {
            return None;
        }
        let arity = self.hull.components.len();
        if arity != other.hull.components.len() {
            return None;
        }
        let hull: Vec<Num> = (0..arity).map(|i| self.hull.components[i].join(&other.hull.components[i])).collect();
        Some(Colors { hull: Color::new(self.hull.model, hull) })
    }
}

impl Colors {
    pub fn rgb(&self) -> Option<crate::util::color::Rgb> {
        self.hull.rgb()
    }
}

impl Color {
    /// The color as red, green and blue when exact (xcolor § 6.3). Whole-number models count to their
    /// default range; hue models in degrees are left out.
    pub fn rgb(&self) -> Option<crate::util::color::Rgb> {
        let top = match self.model {
            Model::IntRgb
            | Model::Html
            | Model::IntGray
            | Model::Rgb
            | Model::Cmy
            | Model::Cmyk
            | Model::Gray
            | Model::Hsb => self.model.bounds(0)?.1 as f64,
            _ => return None,
        };
        let c: Vec<f64> = self.exact()?.iter().map(|&v| v as f64 / top).collect();
        Some(match (self.model.core(), &c[..]) {
            (Model::Rgb, [r, g, b]) => [*r, *g, *b],
            (Model::Cmy, [cy, m, y]) => [1.0 - cy, 1.0 - m, 1.0 - y],
            (Model::Cmyk, [cy, m, y, k]) => [(1.0 - cy) * (1.0 - k), (1.0 - m) * (1.0 - k), (1.0 - y) * (1.0 - k)],
            (Model::Gray, [g]) => [*g; 3],
            (Model::Hsb, [h, s, v]) => {
                let i = (h * 6.0).floor();
                let f = h * 6.0 - i;
                let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
                match i as i32 % 6 {
                    0 => [*v, t, p],
                    1 => [q, *v, p],
                    2 => [p, *v, t],
                    3 => [p, q, *v],
                    4 => [t, p, *v],
                    _ => [*v, p, q],
                }
            }
            _ => return None,
        })
    }
}

/// `⟨decimal constant⟩` as xcolor's arithmetic holds it: scaled points,
/// rounded the way `scan_decimal` rounds (tex.web § 102).
pub fn parse_component(s: &str) -> Option<Scaled> {
    scale_by(UNIT, s.trim())
}

/// `⟨model⟩{⟨spec⟩}` as the run wrote it, with each component an exact
/// [`Num`]. `None` when the model carries no components or the spec is not
/// the numbers the model takes.
pub fn parse_color(model: Model, spec: &str) -> Option<Color> {
    if model.arity() == 0 {
        return None;
    }
    if model == Model::Html {
        let digits = spec.trim();
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let bytes = (0..3).map(|i| i64::from_str_radix(&digits[2 * i..2 * i + 2], 16).ok());
        let components: Option<Vec<Num>> = bytes.map(|b| Some(Num::exact(b? * UNIT))).collect();
        return Some(Color::new(model, components?));
    }
    let components: Option<Vec<Num>> = spec.split(',').map(|part| Some(Num::exact(parse_component(part)?))).collect();
    let components = components?;
    (components.len() == model.arity()).then(|| Color::new(model, components))
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Dimen(a), Value::Dimen(b)) => a == b,
            (Value::Glue(a), Value::Glue(b)) | (Value::MuGlue(a), Value::MuGlue(b)) => a == b,
            (Value::Toks(a), Value::Toks(b)) => {
                a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.tok == y.tok)
            }
            (Value::Num { quantity: x, num: a, form: f }, Value::Num { quantity: y, num: b, form: g }) => {
                x == y && a == b && f == g
            }
            (Value::GlueNum { quantity: x, hull: a }, Value::GlueNum { quantity: y, hull: b }) => x == y && a == b,
            (Value::Color(a), Value::Color(b)) => a == b,
            (Value::OneOf(a), Value::OneOf(b)) => a == b,
            (Value::Facts(a), Value::Facts(b)) => a == b,
            (Value::Breaks(a), Value::Breaks(b)) => a == b,
            (Value::Chars(a), Value::Chars(b)) => a == b,
            (Value::List(a, x), Value::List(b, y)) => {
                a == b
                    && x.len() == y.len()
                    && x.iter().zip(y.iter()).all(|(p, q)| Value::Toks(p.clone()) == Value::Toks(q.clone()))
            }
            _ => false,
        }
    }
}

/// A few exact numbers a register may hold: one inline in the common case.
pub(crate) type Exacts = smallvec::SmallVec<[i64; 2]>;

impl Value {
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(n) | Value::Dimen(n) => Some(*n),
            Value::Glue(g) | Value::MuGlue(g) => Some(g.width),
            _ => None,
        }
    }

    pub fn as_dimen(&self) -> Option<Scaled> {
        self.as_int()
    }

    /// The token lists this may be: itself, or each member of a [`Value::OneOf`] of lists. `None` otherwise.
    pub(crate) fn token_lists(&self) -> Option<Vec<Rc<[Token]>>> {
        self.exacts()?.into_iter().map(|v| if let Value::Toks(t) = v { Some(t) } else { None }).collect()
    }

    /// The exact values of one kind when there are few: itself, or [`Value::OneOf`]'s members. `None`
    /// once it is only an interval or hull (past `limits.value_set`, or a typesetting result), or
    /// [`Value::Unknown`].
    pub(crate) fn exacts(&self) -> Option<Vec<Value>> {
        match self {
            Value::Unknown | Value::Num { .. } | Value::GlueNum { .. } => None,
            Value::Color(c) if c.hull.exact().is_none() => None,
            Value::OneOf(set) => Some(set.to_vec()),
            other => Some(vec![other.clone()]),
        }
    }

    /// [`Value::exacts`], as plain numbers: a count or dimension's exact
    /// members. `None` for anything that is not a bounded set of numbers.
    pub(crate) fn exact_ints(&self) -> Option<Exacts> {
        match self {
            Value::OneOf(set) => set.iter().map(Value::as_dimen).collect(),
            Value::Unknown | Value::Num { .. } | Value::GlueNum { .. } => None,
            Value::Color(c) if c.hull.exact().is_none() => None,
            other => other.as_dimen().map(|n| smallvec::smallvec![n]),
        }
    }

    /// A [`Value::OneOf`] of numbers as member intervals (exact ones as intervals of one): a test
    /// decides member by member and narrows each. `None` otherwise.
    pub(crate) fn member_nums(&self) -> Option<Vec<Num>> {
        let Value::OneOf(set) = self else { return None };
        let nums: Vec<(Quantity, Num)> = set.iter().map(Value::num).collect::<Option<_>>()?;
        nums.iter().all(|(q, _)| *q == nums[0].0).then(|| nums.into_iter().map(|(_, n)| n).collect())
    }

    /// The interval or hull an exact value widens to; other kinds are already one. [`Value::OneOf`]
    /// widens this way past `limits.value_set`.
    fn hull(&self) -> Value {
        match self {
            Value::Int(n) => Value::interval(Quantity::Int, Num::exact(*n)),
            Value::Dimen(d) => Value::interval(Quantity::Dimen, Num::exact(*d)),
            Value::Glue(g) => Value::GlueNum { quantity: Quantity::Glue, hull: Box::new(GlueHull::exact(g)) },
            Value::MuGlue(g) => Value::GlueNum { quantity: Quantity::MuGlue, hull: Box::new(GlueHull::exact(g)) },
            // A text has no interval domain: unknown once it is not one of a few exact ones.
            Value::Toks(_) | Value::Chars(_) => Value::Unknown,
            // A set of numbers joins with an interval as its own interval.
            Value::OneOf(_) => match self.num() {
                Some((quantity, num)) => Value::interval(quantity, num),
                None => self.clone(),
            },
            other => other.clone(),
        }
    }

    /// Least upper bound of two widened values of one kind ([`Value::Num`], [`Value::GlueNum`],
    /// non-exact [`Value::Color`], [`Value::Unknown`]). [`Value::Unknown`] when the kinds differ.
    fn join_hulls(a: &Value, b: &Value) -> Value {
        match (a, b) {
            (Value::Num { quantity: x, num: p, .. }, Value::Num { quantity: y, num: q, .. }) if x == y => {
                Value::interval(*x, p.join(q))
            }
            (Value::GlueNum { quantity: x, hull: p }, Value::GlueNum { quantity: y, hull: q }) if x == y => {
                Value::GlueNum { quantity: *x, hull: Box::new(p.join(q)) }
            }
            (Value::Color(p), Value::Color(q)) => p.join(q).map_or(Value::Unknown, Value::Color),
            _ => Value::Unknown,
        }
    }

    /// The members of the set lift this is: [`Value::OneOf`]'s, else
    /// itself. `None` for [`Value::Unknown`], which no set holds.
    fn members(&self) -> Option<Vec<Value>> {
        match self {
            Value::Unknown | Value::Facts(_) | Value::Breaks(_) => None,
            // Forms that differ join to their intervals.
            &Value::Num { quantity, num, .. } => Some(vec![Value::interval(quantity, num)]),
            Value::OneOf(set) => Some(set.to_vec()),
            other => Some(vec![other.clone()]),
        }
    }

    /// The set lift every kind shares: the union of two sets. A number held by a member's interval is
    /// dropped; overlapping or touching intervals merge.
    fn union(mut a: Vec<Value>, b: Vec<Value>) -> Vec<Value> {
        for mut v in b {
            while let Some((q, n)) = v.num() {
                let near = |w: &Value| {
                    w.num().is_some_and(|(p, m)| {
                        p == q
                            && m.lo <= n.hi.saturating_add(1)
                            && n.lo <= m.hi.saturating_add(1)
                            && (w.exacts().is_none() || v.exacts().is_none())
                    })
                };
                let Some(i) = a.iter().position(near) else { break };
                let (_, m) = a.swap_remove(i).num().expect("a number");
                v = Value::interval(q, m.join(&n));
            }
            if !a.contains(&v) {
                a.push(v);
            }
        }
        a
    }

    /// Least upper bound: equal values stay; else the union of members ([`Value::OneOf`]) while it has
    /// at most `sets.values` exact members, or `sets.intervals` with an interval among them; else the
    /// join of every member's hull. Kinds that differ join to [`Value::Unknown`].
    pub fn join(self, other: &Value, sets: crate::engine::env::SetLimits) -> Value {
        if &self == other {
            return self;
        }
        // One form on both sides: still that value, in the hull.
        if let (Value::Num { quantity: q, num: a, form: Some(f) }, Value::Num { quantity: p, num: b, form: Some(g) }) =
            (&self, other)
            && (q, f) == (p, g)
        {
            return Value::Num { quantity: *q, num: a.join(b), form: Some(*f) };
        }
        if let (Value::Facts(a), Value::Facts(b)) = (&self, other) {
            let field = |(x, y): (&Value, &Value)| x.join_part(y).unwrap_or_else(|| x.clone().join(y, sets));
            return Value::Facts(a.iter().zip(b.iter()).map(field).collect());
        }
        if let Some(fields) = self.fields_or_none(other) {
            return fields;
        }
        let (Some(a), Some(b)) = (self.members(), other.members()) else { return Value::Unknown };
        let set = Value::union(a, b);
        let exact = set.iter().all(|v| v.exacts().is_some());
        if set.len() <= if exact { sets.values } else { sets.intervals } {
            let mut set = set;
            // One order for one set, so that equal joins compare equal.
            set.sort_by_cached_key(|v| format!("{v:?}"));
            return if set.len() == 1 { set.into_iter().next().unwrap() } else { Value::OneOf(set.into()) };
        }
        set.into_iter().map(|v| v.hull()).reduce(|a, b| Value::join_hulls(&a, &b)).unwrap_or(Value::Unknown)
    }

    /// Two fields of a [`Value::Facts`] that are parts themselves, one of which may be missing. Breaks may be there or
    /// not. A box's `\write`s that differ keep whether they were run (`0`: on no path), then unknown.
    fn join_part(&self, other: &Value) -> Option<Value> {
        let run = |v: &Value| matches!(v, Value::Facts(f) if f.first() != Some(&Value::Int(0)));
        match (self, other) {
            (Value::Breaks(a), Value::Breaks(b)) => Some(Value::Breaks(Rc::new(a.join(**b)))),
            (Value::Breaks(a), _) | (_, Value::Breaks(a)) => Some(Value::Breaks(Rc::new(a.or_none()))),
            (Value::Facts(a), Value::Facts(b)) if a == b => Some(self.clone()),
            (Value::Facts(_), _) | (_, Value::Facts(_)) => {
                Some(Value::Facts(Rc::from([Value::Int((run(self) || run(other)).into()), Value::Unknown])))
            }
            _ => None,
        }
    }

    /// A [`Value::Facts`] beside a path with none: its parts may be there ([`Value::join_part`]).
    fn fields_or_none(&self, other: &Value) -> Option<Value> {
        let ((Value::Facts(a), Value::Unknown) | (Value::Unknown, Value::Facts(a))) = (self, other) else {
            return None;
        };
        let parts: Vec<Value> = a.iter().map(|v| v.join_part(&Value::Unknown).unwrap_or(Value::Unknown)).collect();
        parts.iter().any(|v| !matches!(v, Value::Unknown)).then(|| Value::Facts(parts.into()))
    }

    /// [`Value::Facts`] widened field by field, `self` the older: a number whose bounds move goes to
    /// the end of its range, other changes to unknown. `None` for other kinds.
    pub fn widen_fields(&self, next: &Value) -> Option<Value> {
        let (Value::Facts(a), Value::Facts(b)) = (self, next) else { return self.fields_or_none(next) };
        let part = |x: &Value, y: &Value| match (x, y) {
            (Value::Breaks(a), Value::Breaks(b)) => Some(Value::Breaks(Rc::new(a.widen(**b)))),
            _ => x.join_part(y),
        };
        let field = |x: &Value, y: &Value| match (x.num(), y.num()) {
            _ if let Some(v) = part(x, y) => v,
            _ if x == y => x.clone(),
            (Some((p, m)), Some((q, n))) if p == q && m.lo > m.hi => Value::interval(p, m.join(&n)),
            (Some((p, m)), Some((q, n))) if p == q => Value::interval(p, m.widen(&m.join(&n))),
            _ => Value::Unknown,
        };
        Some(Value::Facts(a.iter().zip(b.iter()).map(|(x, y)| field(x, y)).collect()))
    }

    /// The abstract number with its quantity kind: a known count or dimension exactly, a [`Value::Num`]
    /// as it stands, or the join of a [`Value::OneOf`] of numbers. `None` otherwise, glue included
    /// (a test reads a glue width via [`Value::as_dimen`]).
    pub fn num(&self) -> Option<(Quantity, Num)> {
        match self {
            Value::Int(n) => Some((Quantity::Int, Num::exact(*n))),
            Value::Dimen(d) => Some((Quantity::Dimen, Num::exact(*d))),
            Value::Num { quantity, num, .. } => Some((*quantity, *num)),
            Value::OneOf(set) => {
                let mut nums = set.iter().map(Value::num).collect::<Option<Vec<_>>>()?.into_iter();
                let first = nums.next()?;
                nums.try_fold(first, |(q, acc), (q2, n2)| (q == q2).then(|| (q, acc.join(&n2))))
            }
            _ => None,
        }
    }

    /// Whether it is odd: decided by every exact member when there are few, else by a single-value interval.
    pub fn odd(&self) -> Option<bool> {
        match self.exact_ints() {
            Some(ints) => {
                let mut odds = ints.iter().map(|n| n % 2 != 0);
                let first = odds.next()?;
                odds.all(|o| o == first).then_some(first)
            }
            None => self.num()?.1.odd(),
        }
    }

    /// The value an abstract number stands for: known when it is one.
    pub fn from_num(quantity: Quantity, num: Num) -> Value {
        match (num.lo == num.hi, quantity) {
            (true, Quantity::Int) => Value::Int(num.lo),
            (true, Quantity::Dimen) => Value::Dimen(num.lo),
            _ => Value::interval(quantity, num),
        }
    }

    /// The count interval `lo..hi`.
    pub fn int_range(lo: i64, hi: i64) -> Value {
        Value::interval(Quantity::Int, Num::range(lo, hi))
    }

    /// An interval of no known form.
    pub fn interval(quantity: Quantity, num: Num) -> Value {
        Value::Num { quantity, num, form: None }
    }

    /// [`Value::from_num`] with its form where known: a form with no atom left is that number.
    pub fn with_form(quantity: Quantity, num: Num, form: Option<Lin>) -> Value {
        match form.and_then(|f| f.value()) {
            Some(n) => Value::from_num(quantity, Num::exact(n)),
            None if num.lo != num.hi && form.is_some() => Value::Num { quantity, num, form },
            None => Value::from_num(quantity, num),
        }
    }

    /// Its form: a known count or dimension's number, a [`Value::Num`]'s own.
    pub fn form(&self) -> Option<Lin> {
        match self {
            Value::Int(n) | Value::Dimen(n) => Some(Lin::constant(*n)),
            Value::Num { form, .. } => *form,
            _ => None,
        }
    }

    pub fn render(&self) -> String {
        match self {
            Value::Int(n) => n.to_string(),
            Value::Dimen(d) => render_dimen(*d),
            Value::Glue(g) => render_glue(g, "pt"),
            Value::MuGlue(g) => render_glue(g, "mu"),
            Value::Toks(t) => format!("<{} tokens>", t.len()),
            Value::Chars(t) => format!("<{} characters>", t.chars().count()),
            Value::Color(c) => format!("{} {}", c.hull.model.as_str(), c.hull.spell()),
            Value::Num { quantity: Quantity::Int, num, .. } => num.shown(false),
            Value::Num { quantity: Quantity::Dimen, num, .. } => num.shown(true),
            Value::OneOf(set) => format!("{{{}}}", set.iter().map(Value::render).collect::<Vec<_>>().join("|")),
            Value::Unknown
            | Value::Num { .. }
            | Value::GlueNum { .. }
            | Value::List(..)
            | Value::Facts(_)
            | Value::Breaks(_) => "⟨?⟩".into(),
        }
    }
}

/// tex.web § 103: a dimension prints with as many decimals as it needs, at least one, rounded so that
/// reading it back gives the same scaled points.
pub fn render_dimen(sp: Scaled) -> String {
    let mut out = String::new();
    let mut value = sp;
    if value < 0 {
        out.push('-');
        value = -value;
    }
    out.push_str(&(value / UNIT).to_string());
    out.push('.');
    let mut fraction = 10 * (value % UNIT) + 5;
    let mut delta = 10;
    loop {
        if delta > UNIT {
            fraction += UNIT / 2 - delta / 2;
        }
        out.push(char::from(b'0' + (fraction / UNIT) as u8));
        fraction = 10 * (fraction % UNIT);
        delta *= 10;
        if fraction <= delta {
            break;
        }
    }
    out.push_str("pt");
    out
}

fn render_glue(g: &Glue, unit: &str) -> String {
    let scalar = |sp: Scaled| {
        let mut s = render_dimen(sp);
        s.truncate(s.len() - "pt".len());
        s
    };
    let mut s = format!("{}{unit}", scalar(g.width));
    for (label, part) in [("plus", g.stretch), ("minus", g.shrink)] {
        if part.amount != 0 {
            s.push(' ');
            s.push_str(label);
            s.push(' ');
            s.push_str(&match part.order {
                0 => format!("{}{unit}", scalar(part.amount)),
                n => format!("{}fi{}", scalar(part.amount), "l".repeat(n as usize)),
            });
        }
    }
    s
}

fn clamp(sp: i128) -> Scaled {
    sp.clamp(-(MAX_DIMEN as i128), MAX_DIMEN as i128) as Scaled
}

/// `⟨optional signs⟩⟨digits⟩` with TeX's `` ` ``, `"` and `'` prefixes.
pub fn parse_int(s: &str) -> Option<i64> {
    let (sign, rest) = signs(s.trim());
    let rest = rest.trim();
    let mut chars = rest.chars();
    let n = match chars.next()? {
        '"' => i64::from_str_radix(chars.as_str().trim(), 16).ok()?,
        '\'' => i64::from_str_radix(chars.as_str().trim(), 8).ok()?,
        '`' => chars.next().map(|c| c as i64)?,
        _ => {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            if digits.is_empty() {
                return None;
            }
            digits.parse().unwrap_or(MAX_INT)
        }
    };
    Some(sign * n.min(MAX_INT))
}

fn signs(s: &str) -> (i64, &str) {
    let mut sign = 1;
    let mut rest = s;
    loop {
        rest = rest.trim_start();
        match rest.as_bytes().first() {
            Some(b'-') => {
                sign = -sign;
                rest = &rest[1..];
            }
            Some(b'+') => rest = &rest[1..],
            _ => return (sign, rest),
        }
    }
}

/// `⟨optional signs⟩⟨decimal constant⟩⟨unit⟩` as scaled points. Font-relative units (`em`, `ex`) and
/// `\fill` are not decidable statically.
pub fn parse_dimen(s: &str) -> Option<Scaled> {
    let (sign, rest) = signs(s.trim());
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect();
    let unit = rest[digits.len()..].trim().to_ascii_lowercase();
    let (num, den) = decimal(&digits)?;
    let &(_, ratio_n, ratio_d) = UNITS.iter().find(|(u, _, _)| unit.starts_with(u))?;
    // TeX rounds the decimal to scaled points, ties away from zero (tex.web § 102), then truncates the
    // unit conversion toward zero: `0.1pt` is 6554sp, `1in` is 4736286sp.
    let scaled = (num as i128 * UNIT as i128 * 2 + den as i128) / (den as i128 * 2);
    let sp = scaled * ratio_n as i128 / ratio_d as i128;
    Some(clamp(sign as i128 * sp))
}

fn decimal(s: &str) -> Option<(i64, i64)> {
    let s = s.replace(',', ".");
    let (int, frac) = s.split_once('.').unwrap_or((s.as_str(), ""));
    if int.is_empty() && frac.is_empty() {
        return None;
    }
    let frac: String = frac.chars().take(MAX_DECIMAL_DIGITS).collect();
    let den = 10i64.checked_pow(frac.len() as u32)?;
    let int: i64 = if int.is_empty() { 0 } else { int.parse().ok()? };
    let f: i64 = if frac.is_empty() { 0 } else { frac.parse().ok()? };
    Some((int.checked_mul(den)?.checked_add(f)?, den))
}

/// tex.web § 453: `⟨factor⟩⟨internal unit⟩` (`.5\textwidth`) scales the unit. The integer part
/// multiplies; the fraction, rounded to 2^-16 as `scan_decimal` does, gives `xn_over_d(unit, f, 2^16)`.
pub fn scale_by(unit: Scaled, factor: &str) -> Option<Scaled> {
    let (sign, rest) = signs(factor.trim());
    let (num, den) = decimal(rest)?;
    let (whole, part) = (num / den, num % den);
    let f = (part as i128 * UNIT as i128 * 2 + den as i128) / (den as i128 * 2);
    let sp = whole as i128 * unit as i128 + f * unit as i128 / UNIT as i128;
    Some(clamp(sign as i128 * sp))
}

/// `⟨dimen⟩ [plus ⟨dimen⟩] [minus ⟨dimen⟩]` with orders of infinity.
pub fn parse_glue(s: &str) -> Option<Glue> {
    let lower = s.to_ascii_lowercase();
    let cut = |key: &str| lower.find(key);
    let (base, rest) = match cut(" plus").or_else(|| cut(" minus")) {
        Some(i) => (&s[..i], &s[i..]),
        None => (s, ""),
    };
    let mut glue = Glue { width: parse_dimen(base)?, ..Default::default() };
    let lower = rest.to_ascii_lowercase();
    for (key, slot) in [("plus", 0), ("minus", 1)] {
        let Some(i) = lower.find(key) else { continue };
        let tail = &rest[i + key.len()..];
        let end = lower[i + key.len()..].find(if key == "plus" { "minus" } else { "plus" }).unwrap_or(tail.len());
        let part = parse_stretch(&tail[..end])?;
        if slot == 0 {
            glue.stretch = part;
        } else {
            glue.shrink = part;
        }
    }
    Some(glue)
}

pub fn parse_stretch(s: &str) -> Option<Stretch> {
    let lower = s.to_ascii_lowercase();
    if let Some(i) = lower.find("fi") {
        let order = lower[i + 2..].chars().take_while(|c| *c == 'l').count().max(1);
        let (sign, digits) = signs(&s[..i]);
        let (num, den) = decimal(digits.trim()).unwrap_or((1, 1));
        return Some(Stretch {
            amount: clamp(sign as i128 * num as i128 * UNIT as i128 / den as i128),
            order: (order as u8).min(MAX_FIL_ORDER),
        });
    }
    Some(Stretch { amount: parse_dimen(s)?, order: 0 })
}

/// `\numexpr` / `\dimexpr` (ε-TeX): `+ - * /` with left-to-right evaluation
/// and TeX's rounding division.
pub fn eval_expr(s: &str, dimen: bool) -> Option<i64> {
    let mut lexer = ExprLexer { s: s.as_bytes(), i: 0 };
    let v = expr(&mut lexer, dimen)?;
    Some(if dimen { clamp(v as i128) } else { v })
}

struct ExprLexer<'a> {
    s: &'a [u8],
    i: usize,
}

impl ExprLexer<'_> {
    fn skip(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.skip();
        if self.i < self.s.len() && self.s[self.i] == c {
            self.i += 1;
            return true;
        }
        false
    }
    fn peek(&mut self) -> Option<u8> {
        self.skip();
        self.s.get(self.i).copied()
    }
}

/// ε-TeX stops with "Arithmetic overflow" and yields nothing when a step
/// of an expression leaves the range of its kind (etex manual, `\numexpr`).
fn in_range(v: i64, dimen: bool) -> Option<i64> {
    let max = if dimen { MAX_DIMEN } else { MAX_INT };
    (-max..=max).contains(&v).then_some(v)
}

fn expr(l: &mut ExprLexer, dimen: bool) -> Option<i64> {
    let mut acc = term(l, dimen)?;
    loop {
        match l.peek() {
            Some(op @ (b'+' | b'-')) => {
                l.i += 1;
                let t = term(l, dimen)?;
                acc = in_range(if op == b'+' { acc.checked_add(t) } else { acc.checked_sub(t) }?, dimen)?;
            }
            _ => return Some(acc),
        }
    }
}

fn term(l: &mut ExprLexer, dimen: bool) -> Option<i64> {
    let mut acc = factor(l, dimen)?;
    loop {
        match l.peek() {
            Some(b'*') => {
                l.i += 1;
                acc = in_range(acc.checked_mul(factor(l, false)?)?, dimen)?;
            }
            Some(b'/') => {
                l.i += 1;
                let d = factor(l, false)?;
                if d == 0 {
                    return None;
                }
                // ε-TeX rounds to nearest, ties away from zero.
                let sign = if (acc < 0) != (d < 0) { -1 } else { 1 };
                acc = sign * ((acc.abs() * 2 + d.abs()) / (d.abs() * 2));
            }
            _ => return Some(acc),
        }
    }
}

fn factor(l: &mut ExprLexer, dimen: bool) -> Option<i64> {
    if l.eat(b'(') {
        let v = expr(l, dimen)?;
        l.eat(b')');
        return Some(v);
    }
    l.skip();
    let start = l.i;
    // A sign may open a factor. Only a later one separates terms.
    if matches!(l.s.get(l.i), Some(b'+' | b'-')) {
        l.i += 1;
    }
    while l.i < l.s.len() && !matches!(l.s[l.i], b'+' | b'-' | b'*' | b'/' | b')') {
        l.i += 1;
    }
    let text = std::str::from_utf8(&l.s[start..l.i]).ok()?.trim();
    if text.is_empty() {
        return None;
    }
    if dimen { parse_dimen(text).or_else(|| parse_int(text).map(|n| n * UNIT)) } else { parse_int(text) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units() {
        assert_eq!(parse_dimen("1pt"), Some(65536));
        assert_eq!(parse_dimen("1in"), Some(4736286));
        assert_eq!(parse_dimen("1pc"), Some(786432));
        assert_eq!(parse_dimen("-0.5pt"), Some(-32768));
        assert_eq!(parse_dimen("1sp"), Some(1));
        assert_eq!(parse_dimen("1em"), None);
    }

    #[test]
    fn numbers() {
        assert_eq!(parse_int("`a"), Some(97));
        assert_eq!(parse_int("\"FF"), Some(255));
        assert_eq!(parse_int("'10"), Some(8));
        assert_eq!(parse_int("--3"), Some(3));
    }

    #[test]
    fn glue() {
        let g = parse_glue("10pt plus 2pt minus 1fil").unwrap();
        assert_eq!(g.width, 10 * UNIT);
        assert_eq!(g.stretch, Stretch { amount: 2 * UNIT, order: 0 });
        assert_eq!(g.shrink, Stretch { amount: UNIT, order: 1 });
    }

    #[test]
    fn expressions() {
        assert_eq!(eval_expr("2*3+4", false), Some(10));
        assert_eq!(eval_expr("7/2", false), Some(4));
        assert_eq!(eval_expr("1pt*2", true), Some(2 * UNIT));
    }

    /// Abstract numbers at TeX's edges, each with the concrete values it stands for.
    fn nums() -> Vec<(Num, Vec<i64>)> {
        let mut out = Vec::new();
        for c in [0i64, 1, -1, 5, -5, MAX_DIMEN, -MAX_DIMEN, MAX_INT, WORD_MIN, WORD_MIN + 1] {
            for w in [0i64, 1, 2] {
                let (lo, hi) = ((c - w).max(WORD_MIN), (c + w).min(WORD_MAX));
                out.push((Num::range(lo, hi), (lo..=hi).collect()));
                if let Some(n) = Num::without_zero(lo, hi, true).filter(|n| n.nz) {
                    out.push((n, (lo..=hi).filter(|&v| v != 0).collect()));
                }
            }
        }
        out
    }

    /// Whether `num` stands for `v`: inside the interval.
    fn holds(num: &Num, v: i64) -> bool {
        num.lo <= v && v <= num.hi && !(num.nz && v == 0)
    }

    /// A [`Num`] keeps what it promises: `lo <= hi`.
    fn well_formed(num: &Num) {
        assert!(num.lo <= num.hi && (!num.nz || (num.lo < 0 && num.hi > 0)), "{num:?}");
    }

    #[test]
    fn join_is_an_upper_bound_of_both() {
        for (a, xs) in nums() {
            for (b, ys) in nums() {
                let j = a.join(&b);
                well_formed(&j);
                for v in xs.iter().chain(&ys) {
                    assert!(holds(&j, *v), "{v} lost joining {a:?} and {b:?}");
                }
            }
        }
    }

    #[test]
    fn widening_only_grows() {
        for (a, xs) in nums() {
            for (b, ys) in nums() {
                let w = a.widen(&a.join(&b));
                well_formed(&w);
                for v in xs.iter().chain(&ys) {
                    assert!(holds(&w, *v), "{v} lost widening {a:?} past {b:?}");
                }
            }
        }
    }

    #[test]
    fn negation_covers_every_member() {
        for (a, xs) in nums() {
            let n = a.neg();
            well_formed(&n);
            for v in &xs {
                let v = (*v as i32).wrapping_neg().into();
                assert!(holds(&n, v), "{v}, negated, is lost from {a:?}");
            }
        }
    }

    /// A comparison is decided only when every pair of concrete values
    /// decides it alike.
    #[test]
    fn a_decided_comparison_holds_for_every_pair() {
        for (a, xs) in nums() {
            for (b, ys) in nums() {
                for relation in ['<', '>', '='] {
                    let Some(answer) = a.compare(relation, &b) else { continue };
                    for &x in &xs {
                        for &y in &ys {
                            let concrete = match relation {
                                '<' => x < y,
                                '>' => x > y,
                                _ => x == y,
                            };
                            assert_eq!(concrete, answer, "{relation} on {a:?} and {b:?} at ({x}, {y})");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_decided_parity_holds_for_every_member() {
        for (a, xs) in nums() {
            let Some(answer) = a.odd() else { continue };
            for v in &xs {
                assert_eq!(v % 2 != 0, answer, "parity of {a:?} at {v}");
            }
        }
    }

    /// Narrowing keeps every value the test leaves, and no arm loses one.
    #[test]
    fn narrowing_keeps_every_value_the_test_leaves() {
        for (a, xs) in nums() {
            for bound in [0i64, 1, -1, 5, MAX_DIMEN, WORD_MIN, MAX_INT] {
                for relation in ['<', '>', '='] {
                    for holds_test in [false, true] {
                        let narrowed = a.narrow(relation, bound, holds_test);
                        if let Some(n) = &narrowed {
                            well_formed(n);
                        }
                        for &v in &xs {
                            let concrete = match relation {
                                '<' => v < bound,
                                '>' => v > bound,
                                _ => v == bound,
                            };
                            if concrete != holds_test {
                                continue;
                            }
                            let n = narrowed
                                .as_ref()
                                .unwrap_or_else(|| panic!("{a:?} {relation} {bound} = {holds_test} dropped {v}"));
                            assert!(holds(n, v), "{v} lost narrowing {a:?} by {relation} {bound} = {holds_test}");
                        }
                    }
                }
            }
        }
    }

    /// Every value of 2..3 times 2^30 is past `\multiply`'s bound, so the error is certain (`None`); 0..2
    /// holds 0 and 2^30, so it only may err. Pins the clipped hull that hid certain errors.
    #[test]
    fn lift_says_an_error_every_value_makes() {
        let mult = |v: &[i64]| mult_and_add(v[0], v[1], 0, MAX_INT);
        let ideal = |v: &[i64]| v[0].checked_mul(v[1]);
        let by = Num::exact(1 << 30);
        assert_eq!(Num::lift(&[&Num::range(2, 3), &by], (-MAX_INT, MAX_INT), false, mult, ideal), (None, true));
        let (num, err) = Num::lift(&[&Num::range(0, 2), &by], (-MAX_INT, MAX_INT), false, mult, ideal);
        assert!(err && num.is_some_and(|n| n.lo == 0 && n.hi >= 1 << 30));
        // A wrap is no error: `\advance` past the bound wraps on every value.
        let add = |v: &[i64]| Some(wrap(v[0] + v[1]));
        let sum = |v: &[i64]| Some(v[0] + v[1]);
        assert!(
            Num::lift(&[&Num::range(MAX_INT - 1, MAX_INT), &Num::exact(5)], (WORD_MIN, WORD_MAX), true, add, sum)
                .0
                .is_some()
        );
    }

    /// `\advance`, `\multiply` and `\divide` on abstract numbers cover
    /// every concrete result, including the `negate` wrap at -2^31 that
    /// `Machine::abs_arith` joins `[-2^31, 0]` for (tex.web §§ 105-107,
    /// 1238-1240).
    #[test]
    fn register_arithmetic_covers_every_concrete_result() {
        let ns = nums();
        for (a, xs) in &ns {
            for (b, ys) in &ns {
                for (name, range, wrap_on, exact, ideal) in ops() {
                    let (got, err) = Num::lift(&[a, b], range, wrap_on, exact, ideal);
                    let mut got = got;
                    // `Machine::abs_arith`: -2^31 negated stays negative, so
                    // the corners do not bound the 32-bit answer.
                    let enumerated = a.lo == a.hi && b.lo == b.hi;
                    if name != "advance" && !enumerated && (a.lo == WORD_MIN || b.lo == WORD_MIN) {
                        got = got.map(|n| n.join(&Num::range(WORD_MIN, 0)));
                    }
                    for &x in xs {
                        for &y in ys {
                            match exact(&[x, y]) {
                                Some(v) => {
                                    let n = got
                                        .as_ref()
                                        .unwrap_or_else(|| panic!("{name}({x}, {y}) = {v}, abstract says error"));
                                    assert!(holds(n, v), "{name}({x}, {y}) = {v}, not in {n:?}");
                                }
                                None => assert!(err, "{name}({x}, {y}) errs, not flagged"),
                            }
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::type_complexity)]
    fn ops() -> Vec<(&'static str, (i64, i64), bool, fn(&[i64]) -> Option<i64>, fn(&[i64]) -> Option<i64>)> {
        vec![
            ("advance", (WORD_MIN, WORD_MAX), true, |v| Some(wrap(v[0] + v[1])), |v| Some(v[0] + v[1])),
            ("multiply", (-MAX_INT, MAX_INT), false, |v| mult_and_add(v[0], v[1], 0, MAX_INT), |v| Some(v[0] * v[1])),
            (
                "multiply-dimen",
                (-MAX_DIMEN, MAX_DIMEN),
                false,
                |v| mult_and_add(v[0], v[1], 0, MAX_DIMEN),
                |v| Some(v[0] * v[1]),
            ),
            ("divide", (WORD_MIN, WORD_MAX), true, |v| x_over_n(v[0], v[1]), |v| (v[1] != 0).then(|| v[0] / v[1])),
        ]
    }
}
