//! TeX base types: number, dimen, glue, muglue, token list (The TeXbook).

use std::rc::Rc;

use serde::{Deserialize, Serialize};

use crate::engine::tex::{RegKind, Token};

pub type Scaled = i64;

pub const UNIT: Scaled = 1 << 16;
pub const MAX_DIMEN: Scaled = (1 << 30) - 1;
pub const MAX_INT: i64 = (1 << 31) - 1;
pub const MAX_INT_DIGITS: u32 = MAX_INT.ilog10() + 1;
pub const WORD_MIN: i64 = i32::MIN as i64;
pub const WORD_MAX: i64 = i32::MAX as i64;

pub fn wrap(n: i64) -> i64 {
    i64::from(n as i32)
}

/// tex.web § 105 `mult_and_add` on 32-bit integers as web2c computes it: `mult_integers` has bound
/// 2^31-1, `nx_plus_y` 2^30-1.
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
const MAX_DECIMAL_DIGITS: usize = 17;
const MAX_FIL_ORDER: u8 = 3;

pub const UNITS: [(&str, i64, i64); 12] = [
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

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Stretch {
    pub amount: Scaled,
    pub order: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Glue {
    pub width: Scaled,
    pub stretch: Stretch,
    pub shrink: Stretch,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Quantity {
    Int,
    Dimen,
    Glue,
    MuGlue,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub enum Value {
    Int(i64),
    Dimen(Scaled),
    Glue(Glue),
    MuGlue(Glue),
    Toks(#[serde(with = "crate::fixed::shared")] Rc<[Token]>),
    #[default]
    Unknown,
    Color(Colors),
    Num {
        quantity: Quantity,
        num: Num,
        #[serde(default)]
        form: Option<Lin>,
    },
    GlueNum {
        quantity: Quantity,
        hull: Box<GlueHull>,
    },
    OneOf(Rc<[Value]>),
    List(Rc<[crate::engine::linebreak::Kp]>, Rc<[Rc<[Token]>]>),
    Facts(Rc<[Value]>),
    Breaks(Rc<crate::engine::mode::Breaks>),
    Chars(Rc<str>),
}

pub const LIN_ATOMS: usize = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Lin {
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

    pub fn value(&self) -> Option<i64> {
        self.terms().next().is_none().then_some(self.c)
    }

    pub fn terms(&self) -> impl Iterator<Item = (crate::engine::tex::Sym, i64)> + '_ {
        self.terms.iter().copied().filter(|t| t.1 != 0)
    }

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
        out.terms.sort_unstable_by_key(|t| (t.1 == 0, t.0));
        Some(out)
    }

    pub fn scale(&self, k: i64) -> Option<Lin> {
        Lin::constant(0).add(self, k)
    }

    pub fn divide(&self, d: i64) -> Option<Lin> {
        let divides = |n: i64| n.checked_rem(d) == Some(0);
        (divides(self.c) && self.terms().all(|t| divides(t.1))).then(|| {
            let mut out = *self;
            out.terms.iter_mut().for_each(|t| t.1 /= d);
            out.c /= d;
            out
        })
    }

    pub fn rename(&self, f: impl Fn(crate::engine::tex::Sym) -> crate::engine::tex::Sym) -> Option<Lin> {
        self.terms().try_fold(Lin::constant(self.c), |acc, (x, k)| acc.add(&Lin::atom(f(x)), k))
    }

    pub fn range(&self, of: impl Fn(crate::engine::tex::Sym) -> Option<Num>) -> Option<Num> {
        self.terms().try_fold(Num::exact(self.c), |acc, (x, k)| {
            let n = of(x)?;
            let (a, b) = (n.lo.checked_mul(k)?, n.hi.checked_mul(k)?);
            Some(Num::range(acc.lo.checked_add(a.min(b))?, acc.hi.checked_add(a.max(b))?))
        })
    }
}

pub const MAY_VALUES: usize = 5;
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
    pub fn shown(&self, dimen: bool) -> String {
        let one = |n: i64| if dimen { render_dimen(n as Scaled) } else { n.to_string() };
        let all = Num::full(dimen);
        match (self.lo, self.hi) {
            (lo, hi) if lo <= all.lo && hi >= all.hi => format!("⟨any {}⟩", if dimen { "length" } else { "number" }),
            (lo, hi) if lo == hi => one(lo),
            (lo, hi) if hi >= all.hi => format!("⟨{} or more⟩", one(lo)),
            (lo, hi) if lo <= all.lo => format!("⟨{} or less⟩", one(hi)),
            (lo, hi) if lo.checked_add(1) == Some(hi) => format!("⟨{} or {}⟩", one(lo), one(hi)),
            (lo, hi) => format!("⟨{} to {}⟩", one(lo), one(hi)),
        }
    }

    pub const EMPTY: Num = Num { lo: i64::MAX, hi: i64::MIN, nz: false };

    pub fn is_empty(&self) -> bool {
        self.lo > self.hi
    }

    pub fn exact(n: i64) -> Num {
        Num { lo: n, hi: n, nz: false }
    }

    pub fn is_bounded(&self) -> bool {
        self.lo > -MAX_INT || self.hi < MAX_INT
    }
    pub fn range(lo: i64, hi: i64) -> Num {
        Num { lo: lo.min(hi), hi: hi.max(lo), nz: false }
    }

    pub fn without_zero(lo: i64, hi: i64, nz: bool) -> Option<Num> {
        let lo = if nz && lo == 0 { 1 } else { lo };
        let hi = if nz && hi == 0 { -1 } else { hi };
        (lo <= hi).then_some(Num { lo, hi, nz: nz && lo < 0 && hi > 0 })
    }

    pub fn width(&self) -> u64 {
        self.hi.abs_diff(self.lo)
    }

    pub fn excludes_zero(&self) -> bool {
        self.nz || self.lo > 0 || self.hi < 0
    }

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

    pub fn join(&self, other: &Num) -> Num {
        match (self.is_empty(), other.is_empty()) {
            (true, _) => *other,
            (_, true) => *self,
            _ => self.spanning(other, self.lo.min(other.lo), self.hi.max(other.hi)),
        }
    }

    /// A bound that grew goes to the end of TeX's 32-bit range, not `\maxdimen`, which `\advance`
    /// may pass (tex.web § 1238). [`Num::EMPTY`] widens to what comes next.
    pub fn widen(&self, next: &Num) -> Num {
        if self.is_empty() || next.is_empty() {
            return self.join(next);
        }
        let end = |past: bool, word: i64, none: i64| if past { none } else { word };
        let lo = if next.lo < self.lo { end(next.lo < WORD_MIN, WORD_MIN, i64::MIN) } else { self.lo };
        let hi = if next.hi > self.hi { end(next.hi > WORD_MAX, WORD_MAX, i64::MAX) } else { self.hi };
        self.spanning(next, lo, hi)
    }

    fn spanning(&self, other: &Num, lo: i64, hi: i64) -> Num {
        Num { lo, hi, nz: lo < 0 && hi > 0 && self.excludes_zero() && other.excludes_zero() }
    }

    pub fn neg(&self) -> Num {
        match self.lo > WORD_MIN {
            true => Num { nz: self.nz, ..Num::range(-self.hi, -self.lo) },
            false if self.hi <= WORD_MIN => *self,
            false => Num { nz: self.excludes_zero(), ..Num::range(WORD_MIN, WORD_MAX) },
        }
    }

    pub fn abs(&self) -> Num {
        if self.lo >= 0 {
            *self
        } else if self.hi <= 0 || self.lo <= WORD_MIN {
            self.neg()
        } else {
            Num::range(if self.nz { 1 } else { 0 }, self.hi.max(-self.lo))
        }
    }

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
        let (mut out, mut err) = (Exacts::new(), false);
        let mut c: smallvec::SmallVec<[i64; 4]> = smallvec::smallvec![0; sets.len()];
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

    pub fn compare(&self, relation: char, other: &Num) -> Option<bool> {
        match relation {
            '<' if self.hi < other.lo => Some(true),
            '<' if self.lo >= other.hi => Some(false),
            '>' if self.lo > other.hi => Some(true),
            '>' if self.hi <= other.lo => Some(false),
            '=' if self.lo == self.hi && other.lo == other.hi && self.lo == other.lo => Some(true),
            '=' if self.hi < other.lo || self.lo > other.hi => Some(false),
            '=' if (self.excludes_zero() && *other == Num::exact(0))
                || (other.excludes_zero() && *self == Num::exact(0)) =>
            {
                Some(false)
            }
            _ => None,
        }
    }

    pub fn odd(&self) -> Option<bool> {
        (self.lo == self.hi).then_some(self.lo % 2 != 0)
    }

    pub fn narrow(&self, relation: char, bound: i64, holds: bool) -> Option<Num> {
        let (lo, hi) = match (relation, holds) {
            ('<', true) => (self.lo, self.hi.min(bound.saturating_sub(1))),
            ('<', false) => (self.lo.max(bound), self.hi),
            ('>', true) => (self.lo.max(bound.saturating_add(1)), self.hi),
            ('>', false) => (self.lo, self.hi.min(bound)),
            ('=', true) => (bound.max(self.lo), bound.min(self.hi)),
            ('=', false) => (
                if self.lo == bound { self.lo.saturating_add(1) } else { self.lo },
                if self.hi == bound { self.hi.saturating_sub(1) } else { self.hi },
            ),
            _ => (self.lo, self.hi),
        };
        let nz = self.nz || (relation == '=' && !holds && bound == 0);
        Num::without_zero(lo, hi, nz)
    }
}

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

    pub fn full() -> GlueHull {
        GlueHull {
            width: Num::full(false),
            stretch: Num::full(false),
            stretch_order: Num::range(0, i64::from(MAX_FIL_ORDER)),
            shrink: Num::full(false),
            shrink_order: Num::range(0, i64::from(MAX_FIL_ORDER)),
        }
    }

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

    pub fn neg(&self) -> GlueHull {
        GlueHull { width: self.width.neg(), stretch: self.stretch.neg(), shrink: self.shrink.neg(), ..*self }
    }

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
            (amount, if amount.excludes_zero() { order } else { order.join(&Num::exact(0)) })
        };
        let (stretch, stretch_order) = part(self.stretch, self.stretch_order, by.stretch, by.stretch_order);
        let (shrink, shrink_order) = part(self.shrink, self.shrink_order, by.shrink, by.shrink_order);
        GlueHull { width: sum(self.width, by.width), stretch, stretch_order, shrink, shrink_order }
    }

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
    #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
    pub enum Model {
        Rgb => "rgb",
        Cmy => "cmy",
        Cmyk => "cmyk",
        Hsb => "hsb",
        Gray => "gray",
        IntRgb => "RGB",
        Html => "HTML",
        IntHsb => "HSB",
        IntGray => "Gray",
        DegHsb => "Hsb",
        DegTHsb => "tHsb",
        Wave => "wave",
        Named => "named",
        Ps => "ps",
    }
}

impl Model {
    pub fn arity(self) -> usize {
        match self {
            Model::Cmyk => 4,
            Model::Gray | Model::IntGray | Model::Wave => 1,
            Model::Named | Model::Ps => 0,
            _ => 3,
        }
    }

    pub fn core(self) -> Model {
        match self {
            Model::IntRgb | Model::Html => Model::Rgb,
            Model::IntHsb | Model::DegHsb | Model::DegTHsb | Model::Wave => Model::Hsb,
            Model::IntGray => Model::Gray,
            other => other,
        }
    }

    pub fn bounds(self, i: usize) -> Option<(Scaled, Scaled)> {
        let top = match self {
            Model::Rgb | Model::Cmy | Model::Cmyk | Model::Hsb | Model::Gray => UNIT,
            Model::IntRgb | Model::Html => 255 * UNIT,
            Model::IntHsb => 240 * UNIT,
            Model::IntGray => 15 * UNIT,
            Model::DegHsb | Model::DegTHsb if i == 0 => 360 * UNIT,
            Model::DegHsb | Model::DegTHsb => UNIT,
            Model::Wave => return (i == 0).then_some((363 * UNIT, 814 * UNIT)),
            Model::Named | Model::Ps => return None,
        };
        (i < self.arity()).then_some((0, top))
    }

    pub fn whole(self) -> bool {
        matches!(self, Model::IntRgb | Model::Html | Model::IntHsb | Model::IntGray)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color {
    pub model: Model,
    pub components: Rc<[Num]>,
}

impl Color {
    pub fn new(model: Model, components: Vec<Num>) -> Color {
        Color { model, components: components.into() }
    }

    pub fn exact(&self) -> Option<Vec<Scaled>> {
        self.components.iter().map(|c| (c.lo == c.hi).then_some(c.lo)).collect()
    }

    pub fn spell(&self) -> String {
        self.components.iter().map(spell_component).collect::<Vec<_>>().join(",")
    }
}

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Colors {
    pub hull: Color,
}

impl Colors {
    pub fn exact(color: Color) -> Colors {
        Colors { hull: color }
    }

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

pub fn parse_component(s: &str) -> Option<Scaled> {
    scale_by(UNIT, s.trim())
}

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

pub type Exacts = smallvec::SmallVec<[i64; 2]>;

impl Value {
    /// What a register of `kind` holds before the first assignment (tex.web § 232).
    pub fn unassigned(kind: RegKind) -> Value {
        match kind {
            RegKind::Dimen => Value::Dimen(0),
            RegKind::Skip => Value::Glue(Glue::default()),
            RegKind::MuSkip => Value::MuGlue(Glue::default()),
            RegKind::Toks => Value::Toks(Rc::from(Vec::new())),
            RegKind::Attribute => Value::Int(-MAX_INT),
            _ => Value::Int(0),
        }
    }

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

    pub fn token_lists(&self) -> Option<Vec<Rc<[Token]>>> {
        self.exacts()?.into_iter().map(|v| if let Value::Toks(t) = v { Some(t) } else { None }).collect()
    }

    pub fn exacts(&self) -> Option<Vec<Value>> {
        match self {
            Value::Unknown | Value::Num { .. } | Value::GlueNum { .. } => None,
            Value::Color(c) if c.hull.exact().is_none() => None,
            Value::OneOf(set) => Some(set.to_vec()),
            other => Some(vec![other.clone()]),
        }
    }

    pub fn exact_ints(&self) -> Option<Exacts> {
        match self {
            Value::OneOf(set) => set.iter().map(Value::as_dimen).collect(),
            Value::Unknown | Value::Num { .. } | Value::GlueNum { .. } => None,
            Value::Color(c) if c.hull.exact().is_none() => None,
            other => other.as_dimen().map(|n| smallvec::smallvec![n]),
        }
    }

    pub fn member_nums(&self) -> Option<Vec<Num>> {
        let Value::OneOf(set) = self else { return None };
        let nums: Vec<(Quantity, Num)> = set.iter().map(Value::num).collect::<Option<_>>()?;
        nums.iter().all(|(q, _)| *q == nums[0].0).then(|| nums.into_iter().map(|(_, n)| n).collect())
    }

    fn hull(&self) -> Value {
        match self {
            Value::Int(n) => Value::interval(Quantity::Int, Num::exact(*n)),
            Value::Dimen(d) => Value::interval(Quantity::Dimen, Num::exact(*d)),
            Value::Glue(g) => Value::GlueNum { quantity: Quantity::Glue, hull: Box::new(GlueHull::exact(g)) },
            Value::MuGlue(g) => Value::GlueNum { quantity: Quantity::MuGlue, hull: Box::new(GlueHull::exact(g)) },
            Value::Toks(_) | Value::Chars(_) => Value::Unknown,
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

    fn members(&self) -> Option<Vec<Value>> {
        match self {
            Value::Unknown | Value::Facts(_) | Value::Breaks(_) => None,
            &Value::Num { quantity, num, .. } => Some(vec![Value::interval(quantity, num)]),
            Value::OneOf(set) => Some(set.to_vec()),
            other => Some(vec![other.clone()]),
        }
    }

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

    pub fn join(self, other: &Value, sets: crate::engine::env::SetLimits) -> Value {
        if &self == other {
            return self;
        }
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
            set.sort_by_cached_key(|v| format!("{v:?}"));
            return if set.len() == 1 { set.into_iter().next().unwrap() } else { Value::OneOf(set.into()) };
        }
        set.into_iter().map(|v| v.hull()).reduce(|a, b| Value::join_hulls(&a, &b)).unwrap_or(Value::Unknown)
    }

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

    fn fields_or_none(&self, other: &Value) -> Option<Value> {
        let ((Value::Facts(a), Value::Unknown) | (Value::Unknown, Value::Facts(a))) = (self, other) else {
            return None;
        };
        let parts: Vec<Value> = a.iter().map(|v| v.join_part(&Value::Unknown).unwrap_or(Value::Unknown)).collect();
        parts.iter().any(|v| !matches!(v, Value::Unknown)).then(|| Value::Facts(parts.into()))
    }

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

    pub fn from_num(quantity: Quantity, num: Num) -> Value {
        match (num.lo == num.hi, quantity) {
            (true, Quantity::Int) => Value::Int(num.lo),
            (true, Quantity::Dimen) => Value::Dimen(num.lo),
            _ => Value::interval(quantity, num),
        }
    }

    pub fn int_range(lo: i64, hi: i64) -> Value {
        Value::interval(Quantity::Int, Num::range(lo, hi))
    }

    pub fn interval(quantity: Quantity, num: Num) -> Value {
        Value::Num { quantity, num, form: None }
    }

    pub fn with_form(quantity: Quantity, num: Num, form: Option<Lin>) -> Value {
        match form.and_then(|f| f.value()) {
            Some(n) => Value::from_num(quantity, Num::exact(n)),
            None if num.lo != num.hi && form.is_some() => Value::Num { quantity, num, form },
            None => Value::from_num(quantity, num),
        }
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_widened_number_holds_both() {
        for (a, b) in [(3, 5), (5, 3), (1 << 40, 1 << 50), (1 << 50, 1 << 40), (-(1 << 50), -(1 << 40)), (0, 1 << 40)] {
            let w = Num::exact(a).widen(&Num::exact(b));
            assert!([a, b].iter().all(|n| w.lo <= *n && *n <= w.hi), "{a} and {b}: {} to {}", w.lo, w.hi);
        }
    }

    #[test]
    fn no_number_joins_and_widens_as_nothing() {
        let one = Num::exact(3);
        for join in [Num::join, Num::widen] {
            assert_eq!((join(&Num::EMPTY, &one), join(&one, &Num::EMPTY)), (one, one));
            assert!(join(&Num::EMPTY, &Num::EMPTY).is_empty());
        }
    }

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
    fn the_ends_of_a_word_do_not_overflow() {
        let least = Lin::constant(i64::MIN);
        assert_eq!((least.divide(-1), least.divide(0)), (None, None));
        assert_eq!(least.divide(1), Some(least));
        assert!(!Num::EMPTY.shown(false).is_empty());
    }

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

    fn holds(num: &Num, v: i64) -> bool {
        num.lo <= v && v <= num.hi && !(num.nz && v == 0)
    }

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

    #[test]
    fn lift_says_an_error_every_value_makes() {
        let mult = |v: &[i64]| mult_and_add(v[0], v[1], 0, MAX_INT);
        let ideal = |v: &[i64]| v[0].checked_mul(v[1]);
        let by = Num::exact(1 << 30);
        assert_eq!(Num::lift(&[&Num::range(2, 3), &by], (-MAX_INT, MAX_INT), false, mult, ideal), (None, true));
        let (num, err) = Num::lift(&[&Num::range(0, 2), &by], (-MAX_INT, MAX_INT), false, mult, ideal);
        assert!(err && num.is_some_and(|n| n.lo == 0 && n.hi >= 1 << 30));
        let add = |v: &[i64]| Some(wrap(v[0] + v[1]));
        let sum = |v: &[i64]| Some(v[0] + v[1]);
        assert!(
            Num::lift(&[&Num::range(MAX_INT - 1, MAX_INT), &Num::exact(5)], (WORD_MIN, WORD_MAX), true, add, sum)
                .0
                .is_some()
        );
    }

    #[test]
    fn register_arithmetic_covers_every_concrete_result() {
        let ns = nums();
        for (a, xs) in &ns {
            for (b, ys) in &ns {
                for (name, range, wrap_on, exact, ideal) in ops() {
                    let (got, err) = Num::lift(&[a, b], range, wrap_on, exact, ideal);
                    let mut got = got;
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

#[cfg(test)]
mod broken_input {
    use super::*;

    #[test]
    fn no_value_text_is_too_broken() {
        const OWN: [&str; 18] = [
            "pt",
            "in",
            "sp",
            "em",
            "fil",
            "plus",
            "minus",
            "+",
            "-",
            ".",
            ",",
            "0",
            "9",
            "999999999999999999",
            "AABBCC",
            "e",
            "  ",
            ";",
        ];
        for text in crate::util::broken(&OWN, 9, 20_000) {
            parse_dimen(&text);
            parse_component(&text);
            scale_by(MAX_DIMEN as Scaled, &text);
            scale_by(Scaled::MIN, &text);
            for model in [Model::Rgb, Model::Html, Model::Gray, Model::Cmyk] {
                parse_color(model, &text);
            }
        }
    }
}
