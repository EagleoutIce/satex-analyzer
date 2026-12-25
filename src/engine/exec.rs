//! The effect of every primitive in `builtins`.

use std::rc::Rc;

use crate::engine::builtins::{
    Arith, CodeTable, Cond, DefMode, Deferred, Limit, LoadKind, OccKind, Owned, Prefix, Primitive, Taken, TextOf,
};
use crate::engine::env::{Binding, GroupKind};

use crate::analysis::facts::Severity;
use crate::analysis::graph::ControlDep;
use crate::analysis::graph::EdgeKind;
use crate::analysis::machine::{Accum, CondFrame, CondLimit, CondSite, Machine, Narrowed, SourceMark, Step, Unit, Unk};
use crate::engine::scan::glue_of;
use crate::engine::tex::TextClass;
use crate::engine::tex::{Body, Catcode, MacroDef, Meaning, ParameterText, RegKind, Span, Sym, Tok, Token};
use crate::project::config::Engine;

/// A `\csname` scan: the name or the text around its unknown part, its place, its files, and the names it may be.
type CsnameScan =
    (Result<String, crate::analysis::machine::Gapped>, Span, Vec<crate::engine::tex::FileId>, Option<Vec<String>>);
use crate::engine::value::{self, Glue, Num, Quantity, Value};

/// What a test teaches each arm: the modes where it holds or fails, the register intervals it read,
/// and for a switch a join left undecided whether it is negated (each arm learns which).
type Learn = (
    Option<(crate::engine::mode::Modes, crate::engine::mode::Modes)>,
    Vec<(Sym, Option<Value>, Option<Value>)>,
    Option<bool>,
);

/// The operands of `\if` or `\ifcat` a token may stand for, one list of
/// (character, category) pairs per text, and the rest of a one-of text to put back. Inlined: no allocation per operand.
type Operands = (smallvec::SmallVec<[Pairs; 1]>, Option<Token>);
/// (character, category) pairs of one text.
type Pairs = smallvec::SmallVec<[(u32, u8); 2]>;
pub(crate) type Narrowing = (
    Sym,
    crate::engine::value::Quantity,
    crate::engine::value::Num,
    Option<crate::engine::value::Exacts>,
    char,
    (i64, i64),
);
/// A constant spelled as known digits (their value, none for 0) and then typed digits ([`Machine::abs_spell`]).
pub(crate) type Spell = (i64, Sym);
/// A number read as a register's value plus a constant ([`Machine::abs_from`]).
pub(crate) type From = (Sym, crate::engine::value::Quantity, i64);

/// tex.web § 1232: `"8000` is the largest math code.
const MATH_CODE_MAX: i64 = 0x8000;

/// What a scanned number names. TeX reads each with one procedure: a number past its last is an error, and 0 is used (tex.web §§ 433-437).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Names {
    Register,
    Marks,
    Insert,
    Char,
    Stream,
    /// LuaTeX writes to 128 files, the others to 16 (tex.web § 1350).
    OutStream,
    Family,
    MathChar,
    Delimiter,
    CharClass,
}

impl Names {
    /// The last number `engine` takes, and its error's word. `None`: any.
    pub(crate) fn last(self, engine: Engine) -> Option<(i64, &'static str)> {
        let lua = engine == Engine::LuaTeX;
        Some(match self {
            // etex.ch `max_reg_num`; LuaTeX manual § 2.4, "the register ranges"
            Names::Marks if lua => (0xffff, "marks code"),
            Names::Register | Names::Insert if lua => (0xffff, "register code"),
            Names::Register | Names::Marks => (0x7fff, "register code"),
            Names::Insert => (0xff, "register code"),
            Names::Char if engine.has_unicode_math() => (0x10_ffff, "character code"),
            Names::Char => (0xff, "character code"),
            Names::OutStream if lua => (127, "number"),
            Names::Stream | Names::OutStream => (15, "number"),
            Names::Family if engine.has_unicode_math() => (0xff, "math family"),
            Names::Family => (15, "number"),
            // LuaTeX splits a larger code into class, family and character.
            Names::MathChar if lua => (value::MAX_INT, "mathchar"),
            Names::MathChar => (0x7fff, "mathchar"),
            Names::Delimiter if lua => return None,
            Names::Delimiter => (0x7ff_ffff, "delimiter code"),
            Names::CharClass => (4096, "character class"),
        })
    }

    /// The code of the row that says a number is out of range.
    fn refused(self) -> &'static str {
        if self == Names::Char { "invalid-code" } else { "bad-register-code" }
    }
}

/// TeX Live's `max_in_open`: input files open at a time.
pub(crate) const MAX_IN_OPEN: usize = 15;

/// Group levels TeX and pdfTeX have (`max_quarterword`, tex.web § 110), and those of XeTeX and LuaTeX.
pub(crate) const GROUP_LEVELS: usize = 255;
pub(crate) const GROUP_LEVELS_WIDE: usize = 65_535;

/// What `\if` and `\ifcat` compare for a token whose meaning is unknown.
const UNKNOWN_OPERAND: (u32, u8) = (u32::MAX, u8::MAX);

/// Keeps the per-character code tables out of the control sequence namespace, as the register names are.
pub(crate) const CODE: char = '\u{3}';

/// tex.web § 298 (`print_cmd_chr`): a character meaning is named by one fixed phrase per command code, never by the category's number.
fn char_meaning_text(c: char, cat: Catcode) -> String {
    let phrase = match cat {
        Catcode::Begin => "begin-group character",
        Catcode::End => "end-group character",
        Catcode::Math => "math shift character",
        Catcode::Tab => "alignment tab character",
        Catcode::Param => "macro parameter character",
        Catcode::Sup => "superscript character",
        Catcode::Sub => "subscript character",
        Catcode::Space => "blank space",
        Catcode::Letter => "the letter",
        _ => "the character",
    };
    format!("{phrase} {c}")
}

/// tex.web §§ 1238-1240: `\advance` is 32-bit addition, which wraps.
/// `\multiply` uses `mult_integers` (count) or `nx_plus_y` (dimension, up to `\maxdimen`), `\divide` uses `x_over_n`.
/// `None` is "Arithmetic overflow".
pub(crate) fn int_arith(a: i64, b: i64, op: Arith, dimen: bool) -> Option<i64> {
    match op {
        Arith::Advance => Some(value::wrap(a + b)),
        Arith::Multiply => value::mult_and_add(a, b, 0, if dimen { value::MAX_DIMEN } else { value::MAX_INT }),
        Arith::Divide => value::x_over_n(a, b),
    }
}

/// `value`, what `op` gave on `x` and `y`, with the form of the result where TeX's is exact for
/// every value: no wrap or overflow (tex.web §§ 1238-1240), a division without rest.
pub(crate) fn arith_form(
    value: Value,
    (x, a): (Option<Num>, Option<value::Lin>),
    (y, b): (Option<Num>, Option<value::Lin>),
    op: Arith,
) -> Value {
    let Some((quantity, num)) = value.num() else { return value };
    let form = (|| {
        let (x, a, y, b) = (x?, a?, y?, b?);
        let fits = |lo: i64, hi: i64, max: i64| -max <= lo && hi <= max;
        match op {
            Arith::Advance => {
                fits(x.lo.checked_add(y.lo)?, x.hi.checked_add(y.hi)?, value::WORD_MAX).then(|| a.add(&b, 1))?
            }
            Arith::Multiply => {
                let (k, f, n) = match (b.value(), a.value()) {
                    (Some(k), _) => (k, a, x),
                    (_, Some(k)) => (k, b, y),
                    _ => return None,
                };
                let (p, q) = (n.lo.checked_mul(k)?, n.hi.checked_mul(k)?);
                let max = if quantity == Quantity::Dimen { value::MAX_DIMEN } else { value::MAX_INT };
                fits(p.min(q), p.max(q), max).then(|| f.scale(k))?
            }
            // `x_over_n` of -2^31 by -1 wraps.
            Arith::Divide => (x.lo > value::WORD_MIN).then(|| a.divide(b.value()?))?,
        }
    })();
    match form {
        Some(f) if f.value().is_some() || matches!(value, Value::Num { .. }) => {
            Value::with_form(quantity, num, Some(f))
        }
        _ => value,
    }
}

/// [`int_arith`] on unbounded integers, for interval corners ([`Num::lift`]).
/// `None` for a zero divisor or past `i64`: an overflowing corner.
fn ideal_arith(a: i64, b: i64, op: Arith) -> Option<i64> {
    match op {
        Arith::Advance => a.checked_add(b),
        Arith::Multiply => a.checked_mul(b),
        Arith::Divide => a.checked_div(b),
    }
}

/// tex.web § 1239: glues add componentwise. A higher order of infinity
/// replaces a lower one instead of adding.
fn add_glue(a: Glue, b: Glue) -> Glue {
    let combine = |mut x: value::Stretch, y: value::Stretch| {
        if x.amount == 0 {
            x.order = 0;
        }
        if x.order == y.order {
            x.amount = value::wrap(x.amount + y.amount);
        } else if x.order < y.order && y.amount != 0 {
            x = y;
        }
        x
    };
    Glue {
        width: value::wrap(a.width + b.width),
        stretch: combine(a.stretch, b.stretch),
        shrink: combine(a.shrink, b.shrink),
    }
}

/// tex.web § 1240: scale glue width and components, keep infinity orders.
fn scale_glue(g: Glue, n: i64, op: Arith) -> Option<Glue> {
    let scale = |x: i64| -> Option<i64> { int_arith(x, n, op, true).filter(|_| op != Arith::Advance) };
    Some(Glue {
        width: scale(g.width)?,
        stretch: value::Stretch { amount: scale(g.stretch.amount)?, order: g.stretch.order },
        shrink: value::Stretch { amount: scale(g.shrink.amount)?, order: g.shrink.order },
    })
}

fn hull(parts: &[Num]) -> Option<Num> {
    parts.iter().copied().reduce(|a, b| a.join(&b))
}

/// What a count or dimension register may hold: any 32-bit word, since `\advance` checks nothing (tex.web § 1238).
/// Only a scan keeps a dimension within `\maxdimen` (§ 460).
fn register_top(kind: RegKind) -> Option<Num> {
    matches!(kind, RegKind::Count | RegKind::Attribute | RegKind::Dimen).then(|| Num::full(false))
}

/// What of a dimension in one of `held` a scan reads as one in `read`: it takes `\maxdimen` for all past it, of either
/// sign (tex.web § 460).
fn read_as(held: &[Num], read: Num) -> Vec<Num> {
    let past = read.hi >= value::MAX_DIMEN;
    let up = Num { hi: if past { value::WORD_MAX } else { read.hi }, ..read };
    let down = past.then(|| Num::range(value::WORD_MIN, -value::MAX_DIMEN - 1));
    down.into_iter().chain([up]).flat_map(|part| held.iter().filter_map(move |h| h.meet(&part))).collect()
}

impl Machine<'_> {
    /// The number of a `what` that `n` names: `n`, or TeX's error and 0.
    pub(crate) fn named(&mut self, what: Names, n: i64, span: Span) -> i64 {
        match what.last(self.out.plugins.engine) {
            Some((most, word)) if !(0..=most).contains(&n) => {
                let text = format!("Bad {word} ({n}), which must be between 0 and {most}. 0 is used");
                self.diagnose(Severity::Warning, what.refused(), span, text);
                0
            }
            _ => n,
        }
    }

    /// The number of a `what`, read as a ⟨number⟩. `None` leaves its interval as any number does, with what TeX takes
    /// of it ([`Machine::limit_open`]).
    pub(crate) fn scan_named(&mut self, what: Names, span: Span) -> Option<i64> {
        let read = self.scan_number();
        self.named_open(what, read, span)
    }

    /// [`Machine::scan_named`] of the number just `read`.
    pub(super) fn named_open(&mut self, what: Names, read: Option<i64>, span: Span) -> Option<i64> {
        if let Some(n) = read {
            return Some(self.named(what, n, span));
        }
        let (most, word) = what.last(self.out.plugins.engine)?;
        self.limit_open(Num::range(0, most), what.refused(), span, |read| match read {
            Some(n) => format!("Bad {word} ({n}), which must be between 0 and {most}. 0 is used"),
            None => format!("Bad {word}"),
        })
    }

    /// The open number a scan left, where TeX takes only `allowed` ones: any other is an error and 0 (tex.web §§ 433-437,
    /// 1232). The one number TeX then surely uses, else `None` and the scan's interval holds those it may use. `say` words
    /// the error for the numbers read, all outside, or without them where only some are.
    pub(super) fn limit_open(
        &mut self,
        allowed: Num,
        code: &'static str,
        span: Span,
        say: impl Fn(Option<&str>) -> String,
    ) -> Option<i64> {
        let read = self.abs.filter(|n| n.lo < allowed.lo || n.hi > allowed.hi)?;
        let exact = self.abs_exact.as_ref().is_some_and(|members| !members.is_empty());
        let mut used: Vec<Num> = self.take_index()?.iter().filter_map(|part| part.meet(&allowed)).collect();
        match used.is_empty() {
            true => self.diagnose(Severity::Warning, code, span, say(Some(&read.shown(false)))),
            false if read.is_bounded() => self.possible_tex_error(&say(None), span),
            false => {}
        }
        let zero = Num::exact(0);
        if used.iter().all(|part| *part == zero) {
            return Some(0);
        }
        if used.iter().all(|part| part.excludes_zero()) {
            used.push(zero);
        }
        self.abs = hull(&used);
        match exact {
            true => self.abs_exact = Some(used.iter().map(|part| part.lo).collect()),
            false => self.abs_parts = Some(used),
        }
        None
    }

    /// A stream's ⟨4-bit number⟩ (tex.web § 435: outside 0..=15 it is "Bad number" and 0). An interval read
    /// splits the path per stream it may name, narrowing the register so a later read names the same stream. `None`: any.
    pub(in crate::engine) fn scan_stream(&mut self, by: Sym, what: Names, span: Span) -> Option<i64> {
        self.abs_from = None;
        if let Some(n) = self.scan_number() {
            return Some(self.named(what, n, span));
        }
        let (most, word) = what.last(self.out.plugins.engine)?;
        if self.abs.is_some_and(|n| n.is_bounded() && (n.lo < 0 || n.hi > most)) {
            self.possible_tex_error(&format!("Bad {word}"), span);
        }
        let from = self.abs_from.take();
        let mut arms: Vec<(i64, Num)> = Vec::new();
        for p in self.take_index()? {
            arms.extend((p.lo.max(0)..=p.hi.min(most)).map(|s| (s, Num::exact(s))));
            if p.lo < 0 {
                arms.push((0, Num::range(p.lo, p.hi.min(-1))));
            }
            if p.hi > most {
                arms.push((0, Num::range(p.lo.max(most + 1), p.hi)));
            }
        }
        if let [(s, _), rest @ ..] = &arms[..]
            && rest.iter().all(|(t, _)| t == s)
        {
            return Some(*s);
        }
        let mut stream = None;
        self.split(by, span, arms.len(), |m, arm| {
            let (s, part) = arms[arm];
            m.refine_from(from, part);
            stream = Some(s);
            true
        });
        stream
    }
}

fn zero_of(kind: RegKind) -> Value {
    match kind {
        RegKind::Dimen => Value::Dimen(0),
        RegKind::Skip => Value::Glue(Glue::default()),
        RegKind::MuSkip => Value::MuGlue(Glue::default()),
        RegKind::Toks => Value::Toks(Rc::from(Vec::new())),
        RegKind::Attribute => Value::Int(-value::MAX_INT),
        _ => Value::Int(0),
    }
}

/// Lower-case roman numerals, as `\romannumeral` writes them.
pub(crate) fn roman(value: i64) -> String {
    const NUMERALS: [(i64, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    if value <= 0 {
        return String::new();
    }
    let mut left = value;
    let mut out = String::new();
    for (amount, numeral) in NUMERALS {
        while left >= amount {
            out.push_str(numeral);
            left -= amount;
        }
    }
    out
}

impl Machine<'_> {
    /// `\advance`, `\multiply`, `\divide` (tex.web §§ 1238–1240). `\multiply`
    /// and `\divide` keep the register on error. `\advance` wraps, so a sum
    /// leaving 32 bits may be anything. An unknown operand is any value.
    /// While a join left the register and the operand few enough exact
    /// values, the set lift applies the operation member by member
    /// (`current_x`, `operand_x`); otherwise the interval version below.
    #[allow(clippy::too_many_arguments)]
    fn abs_arith(
        &mut self,
        quantity: Quantity,
        current: Option<Num>,
        current_x: Option<crate::engine::value::Exacts>,
        operand: Option<Num>,
        operand_x: Option<crate::engine::value::Exacts>,
        op: Arith,
        span: Span,
    ) -> Value {
        self.abs_from = None;
        let dimen = quantity == Quantity::Dimen;
        let Some(current) = current else { return Value::Unknown };
        if let (Some(xs), Some(ys)) = (&current_x, &operand_x)
            && xs.len() * ys.len() <= 64
        {
            // Kept on error, as `\multiply` and `\divide` keep it (`\advance` always wraps). A member that erred
            // for some operand joins in the whole of `current`, as the interval fallback below joins the whole interval.
            let mut out: smallvec::SmallVec<[i64; 4]> = smallvec::SmallVec::new();
            let mut any_err = false;
            for &x in xs {
                for &y in ys {
                    match int_arith(x, y, op, dimen) {
                        Some(v) if !out.contains(&v) => out.push(v),
                        Some(_) => {}
                        None => any_err = true,
                    }
                }
            }
            if any_err {
                // Every member erred: TeX's error on every run.
                if out.is_empty() {
                    self.diagnose(Severity::Warning, "arithmetic-overflow", span, "Arithmetic overflow".into());
                } else {
                    self.possible_tex_error("Arithmetic overflow", span);
                }
                for &x in xs {
                    if !out.contains(&x) {
                        out.push(x);
                    }
                }
            }
            if out.len() <= self.env.sets.values {
                out.sort_unstable();
                return match out[..] {
                    [n] => Value::from_num(quantity, Num::exact(n)),
                    _ => Value::OneOf(out.into_iter().map(|n| Value::from_num(quantity, Num::exact(n))).collect()),
                };
            }
        }
        let advance = matches!(op, Arith::Advance);
        let operand = operand.unwrap_or_else(|| {
            if dimen && advance { Num::full(true) } else { Num::range(value::WORD_MIN, value::WORD_MAX) }
        });
        // `\multiply` errs past its `max_answer`. `\advance` and `\divide` wrap (x_over_n of -2^31 by -1).
        let range = match op {
            Arith::Multiply if dimen => (-value::MAX_DIMEN, value::MAX_DIMEN),
            Arith::Multiply => (-value::MAX_INT, value::MAX_INT),
            _ => (value::WORD_MIN, value::WORD_MAX),
        };
        let (num, err) = Num::lift(
            &[&current, &operand],
            range,
            op != Arith::Multiply,
            |v| int_arith(v[0], v[1], op, dimen),
            |v| ideal_arith(v[0], v[1], op),
        );
        // On 32 bits, `mult_and_add` and `x_over_n` of -2^31 (`negate` wraps) may give -2^31 … 0.
        let exact = current.lo == current.hi && operand.lo == operand.hi;
        let num = if op != Arith::Advance && !exact && (current.lo == value::WORD_MIN || operand.lo == value::WORD_MIN)
        {
            num.map(|n| n.join(&Num::range(value::WORD_MIN, 0)))
        } else {
            num
        };
        let num = match num {
            Some(num) if err => {
                self.possible_tex_error("Arithmetic overflow", span);
                num.join(&current)
            }
            Some(num) => num,
            None => {
                self.diagnose(Severity::Warning, "arithmetic-overflow", span, "Arithmetic overflow".into());
                current
            }
        };
        Value::from_num(quantity, num)
    }

    /// The members of a register's set as intervals: its exact values, or the intervals a join left ([`Value::member_nums`]).
    /// Only when their hull is `whole`, the operand the test read.
    fn members_of(&self, sym: Sym, exact: Option<&[i64]>, whole: Num) -> Option<smallvec::SmallVec<[Num; 2]>> {
        let members: smallvec::SmallVec<[Num; 2]> = match exact {
            Some(exact) => exact.iter().map(|&n| Num::exact(n)).collect(),
            None => self.env.get(sym).and_then(|b| b.value.member_nums())?.into(),
        };
        (hull(&members) == Some(whole)).then_some(members)
    }

    /// `\ifnum`/`\ifdim` on abstract numbers, decided when the intervals decide.
    /// An undecided test of a register against a known value is remembered for each arm ([`Machine::narrowing`]).
    #[allow(clippy::type_complexity)]
    #[allow(clippy::too_many_arguments)]
    fn decide_numbers(
        &mut self,
        xs: Option<Num>,
        xs_exact: Option<crate::engine::value::Exacts>,
        relation: Option<char>,
        ys: Option<Num>,
        ys_exact: Option<crate::engine::value::Exacts>,
        (a, b): (Option<i64>, Option<i64>),
        (from_a, from_b): (Option<From>, Option<From>),
        forms: (Option<value::Lin>, Option<value::Lin>),
    ) -> Option<bool> {
        self.narrowing = None;
        let relation = relation?;
        // Their difference over the atoms: a number, or an interval narrower than the two apart.
        if let (Some(fa), Some(fb)) = forms
            && let Some(d) = fa.add(&fb, -1).and_then(|d| d.range(|x| self.atom_range(x)))
            && let Some(answer) = d.compare(relation, &Num::exact(0))
        {
            return Some(answer);
        }
        // Both sides read the same register or typed number, plus a constant: one value on this path, so the constants decide.
        if let (Some((x, kx, cx)), Some((y, ky, cy))) = (from_a, from_b)
            && (x, kx) == (y, ky)
        {
            return Num::exact(cx).compare(relation, &Num::exact(cy));
        }
        // Two typed numbers, each plus a constant: what a test taught of their difference decides it again.
        if let (Some(x), Some(y), Some(fa), Some(fb)) = (xs, ys, from_a, from_b)
            && let Some(answer) = self.relate_typed(x, fa, relation, y, fb)
        {
            return Some(answer);
        }
        // A register a join left as a set is decided member by member: every pair of members must agree.
        let members = |exact: &Option<crate::engine::value::Exacts>, from: Option<From>, whole: Option<Num>| {
            let from = from.filter(|f| f.2 == 0);
            whole.and_then(|w| {
                from.and_then(|(sym, ..)| self.members_of(sym, exact.as_deref(), w)).or(Some(smallvec::smallvec![w]))
            })
        };
        if let (Some(xm), Some(ym)) = (members(&xs_exact, from_a, xs), members(&ys_exact, from_b, ys))
            && let Some(Some(answer)) =
                alike_option(xm.iter().flat_map(|x| ym.iter().map(move |y| x.compare(relation, y))))
        {
            return Some(answer);
        }
        let decided = match (&xs, &ys) {
            (Some(x), Some(y)) => x.compare(relation, y),
            _ => None,
        };
        if decided.is_some() {
            return decided;
        }
        // A register against a known number. On the right, the relation reads the other way round.
        let flipped = flip_relation(relation);
        // Against an interval each arm keeps the end that holds for every member: `x<y` gives `x<y.hi`, its failure `x>=y.lo`.
        let bounds = |relation: char, exact: Option<i64>, other: Option<Num>| match (exact, other, relation) {
            (Some(n), ..) => Some((n, n)),
            (None, Some(o), '<') => Some((o.hi, o.lo)),
            (None, Some(o), '>') => Some((o.lo, o.hi)),
            _ => None,
        };
        // `x+c` against a bound is `x` against the bound less `c`.
        let less = |c: i64, n: Num, exact: Option<crate::engine::value::Exacts>, (p, q): (i64, i64)| {
            let d = |v: i64| v.saturating_sub(c);
            (Num::range(d(n.lo), d(n.hi)), exact.map(|e| e.into_iter().map(d).collect()), (d(p), d(q)))
        };
        self.narrowing = match (from_a, xs, bounds(relation, b, ys), from_b, ys, bounds(flipped, a, xs)) {
            (Some((sym, dimen, c)), Some(x), Some(bound), ..) => {
                let (x, exact, bound) = less(c, x, xs_exact, bound);
                Some((sym, dimen, x, exact, relation, bound))
            }
            (_, _, _, Some((sym, dimen, c)), Some(y), Some(bound)) => {
                let (y, exact, bound) = less(c, y, ys_exact, bound);
                Some((sym, dimen, y, exact, flipped, bound))
            }
            _ => None,
        };
        None
    }
}

impl Machine<'_> {
    /// The interval of an atom of a [`value::Lin`]: typed digits, or the magnitude of a printed dimension.
    fn atom_range(&self, x: Sym) -> Option<Num> {
        self.typed_digits_of(x).or_else(|| self.printed_fraction(x).map(|(_, mag)| mag))
    }

    /// `x+cx R y+cy` for typed numbers is `x-y R cy-cx`, decided by the path's slot for `x-y` or taught to it ([`Machine::relating`]).
    /// Registers change, so only typed numbers qualify.
    fn relate_typed(&mut self, a: Num, (x, qx, cx): From, relation: char, b: Num, (y, qy, cy): From) -> Option<bool> {
        let typed =
            |m: &Self, s: Sym| m.is_unknown_marker(s) && m.name(s).starts_with(crate::engine::scan::TYPED_DIGITS);
        if qx != qy || x == y || !typed(self, x) || !typed(self, y) {
            return None;
        }
        // One slot per pair, operands in name order.
        let swap = self.name(x) > self.name(y);
        let ((x, cx, a), (y, cy, b), relation) =
            if swap { ((y, cy, b), (x, cx, a), flip_relation(relation)) } else { ((x, cx, a), (y, cy, b), relation) };
        let key = format!("difference {} {}", self.name(x), self.name(y));
        let sym = self.engine_sym(&key);
        let (lo, hi) = (a.lo.saturating_sub(cx), a.hi.saturating_sub(cx));
        let (ylo, yhi) = (b.lo.saturating_sub(cy), b.hi.saturating_sub(cy));
        let hull = Num::range(lo.saturating_sub(yhi), hi.saturating_sub(ylo));
        let held = self.env.slot(sym).and_then(|b| b.value.num()).and_then(|(_, n)| n.meet(&hull));
        let d = held.unwrap_or(hull);
        let k = cy.saturating_sub(cx);
        if let Some(answer) = d.compare(relation, &Num::exact(k)) {
            return Some(answer);
        }
        if held.is_none() {
            self.env.set_value(sym, Value::from_num(Quantity::Int, d), true);
        }
        self.relating = Some((sym, Quantity::Int, d, None, relation, (k, k)));
        None
    }
}

/// An operand of a comparison: its interval, exact members, value and register.
type Operand = (Option<Num>, Option<crate::engine::value::Exacts>, Option<i64>, Option<From>);

/// pdfTeX's `\ifpdfabsnum`/`\ifpdfabsdim`: both operands as absolute values. The register is dropped, so no arm narrows it.
fn absolute(abs: bool, [x, y]: [Operand; 2]) -> (Operand, Operand) {
    if !abs {
        return (x, y);
    }
    let f = |(n, e, v, _): Operand| -> Operand {
        // on 32 bits, as TeX negates
        let abs = |v: i64| i64::from((v as i32).wrapping_abs());
        (n.map(|n| n.abs()), e.map(|e| e.into_iter().map(abs).collect()), v.map(abs), None)
    };
    (f(x), f(y))
}

/// `relation` read with its operands swapped.
fn flip_relation(relation: char) -> char {
    match relation {
        '<' => '>',
        '>' => '<',
        r => r,
    }
}

/// The common answer when every member gives one and all agree.
fn alike_option(mut answers: impl Iterator<Item = Option<bool>>) -> Option<Option<bool>> {
    let Some(first) = answers.next() else { return Some(None) };
    let first = first?;
    let mut same = true;
    for answer in answers {
        same &= answer? == first;
    }
    Some(same.then_some(first))
}

/// Common answer if all members agree, else `None`.
fn alike(mut answers: impl Iterator<Item = bool>) -> Option<bool> {
    let first = answers.next()?;
    answers.all(|x| x == first).then_some(first)
}

/// An engine's startup primitives: one name each, `None` when several share the modeled meaning.
#[derive(Default)]
struct Primitives {
    names: crate::fixed::HashMap<Primitive, Option<String>>,
    by_name: crate::fixed::HashMap<String, Primitive>,
}

/// `f` of `engine`'s [`Primitives`], built once per thread and engine.
fn with_primitives<R>(engine: crate::project::config::Engine, f: impl FnOnce(&Primitives) -> R) -> R {
    thread_local! {
        static CACHE: std::cell::RefCell<Vec<(crate::project::config::Engine, Primitives)>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }
    CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        let at = cache.iter().position(|(e, _)| *e == engine).unwrap_or_else(|| {
            let mut interner = crate::engine::tex::Interner::default();
            let mut all = Primitives::default();
            for (sym, meaning) in crate::engine::builtins::initial_meanings(&mut interner, engine) {
                let Meaning::Primitive(q) = meaning else { continue };
                let name = interner.name(sym).to_string();
                all.by_name.insert(name.clone(), q);
                // tex.web § 226: primitives are control words and a few control symbols. Other entries model macros, such as expl3's `\use:e`.
                if name.chars().all(|c| c.is_ascii_alphabetic()) || name.chars().count() == 1 {
                    all.names
                        .entry(q)
                        .and_modify(|seen| {
                            if seen.as_deref() != Some(name.as_str()) {
                                *seen = None;
                            }
                        })
                        .or_insert(Some(name));
                }
            }
            cache.push((engine, all));
            cache.len() - 1
        });
        f(&cache[at].1)
    })
}

/// The engine's one name for a primitive, or `None` when several share the
/// modeled meaning.
pub(crate) fn primitive_name(engine: crate::project::config::Engine, p: Primitive) -> Option<String> {
    with_primitives(engine, |all| all.names.get(&p).cloned().flatten())
}

/// Whether no two primitives of the engine share the modeled meaning `p`.
fn one_primitive(engine: crate::project::config::Engine, p: Primitive) -> bool {
    with_primitives(engine, |all| all.names.get(&p).is_none_or(Option::is_some))
}

/// The primitive `name` is at startup.
pub(crate) fn primitive_named(engine: crate::project::config::Engine, name: &str) -> Option<Primitive> {
    with_primitives(engine, |all| all.by_name.get(name).copied())
}

/// The primitive some engine has by `name`, by the catalogue: no installed engine is asked.
pub(crate) fn primitive_of_any(name: &str) -> Option<Primitive> {
    static ALL: std::sync::LazyLock<crate::fixed::HashMap<String, Primitive>> = std::sync::LazyLock::new(|| {
        let mut interner = crate::engine::tex::Interner::default();
        let mut all: crate::fixed::HashMap<String, Primitive> = Default::default();
        for &engine in crate::project::config::Engine::ALL {
            for (sym, meaning) in crate::engine::builtins::catalog(&mut interner, engine) {
                if let Meaning::Primitive(p) = meaning {
                    all.entry(interner.name(sym).to_string()).or_insert(p);
                }
            }
        }
        all
    });
    ALL.get(name).copied()
}

/// Whether `name` is an engine primitive meaning `p` at startup. `\aftergroup` is. A `\csname` giving `\relax` for an unknown name is not.
fn is_primitive_named(engine: crate::project::config::Engine, name: &str, p: Primitive) -> bool {
    with_primitives(engine, |all| all.by_name.get(name) == Some(&p))
}

/// How many tokens of a call's input `params` match (tex.web §§ 392-399), `get` giving them one by one.
/// `None` where the input runs out, is opaque or does not match.
fn reach(params: &ParameterText, get: &mut impl FnMut(usize) -> Option<Token>) -> Option<usize> {
    use crate::engine::tex::ParamItem;
    let (items, mut i, mut k) = (&params.items, 0, 0);
    while k < items.len() {
        if let ParamItem::Lit(tok) = items[k] {
            if get(i)?.tok != tok {
                return None;
            }
            (i, k) = (i + 1, k + 1);
            continue;
        }
        let delimiter: Vec<Tok> = items[k + 1..]
            .iter()
            .map_while(|item| match item {
                ParamItem::Lit(t) => Some(*t),
                ParamItem::Param(..) => None,
            })
            .collect();
        if delimiter.is_empty() {
            while get(i)?.is_space() {
                i += 1;
            }
        }
        let mut depth = 0usize;
        loop {
            let t = get(i)?;
            if depth == 0 && !delimiter.is_empty() {
                let mut found = true;
                for (j, d) in delimiter.iter().enumerate() {
                    if get(i + j)?.tok != *d {
                        found = false;
                        break;
                    }
                }
                if found {
                    i += delimiter.len();
                    break;
                }
            }
            i += 1;
            if t.is_cat(Catcode::Begin) {
                depth += 1;
            } else if t.is_cat(Catcode::End) {
                depth = depth.checked_sub(1)?;
            }
            if depth == 0 && delimiter.is_empty() {
                break;
            }
        }
        k += 1 + delimiter.len();
    }
    Some(i)
}

/// The names a name with unknown number characters may be: each such character one it may equal ([`crate::engine::tex::unknown_number_chars`]).
/// A `\csname` over it looks them up, a definition through it reaches them. `None` past `most` names
/// (`limits.name_spellings`): the name is then one of its family, the names around its unknown part.
pub(crate) fn number_spellings(name: &str, most: usize) -> Option<Vec<String>> {
    let options = |c: char| crate::engine::tex::unknown_number_chars(c);
    let count = name.chars().filter_map(options).try_fold(1usize, |n, cs| n.checked_mul(cs.len()))?;
    let mut candidates = vec![String::new()];
    for c in name.chars().filter(|_| count <= most) {
        let options: Vec<char> = options(c).map_or(vec![c], |cs| cs.chars().collect());
        candidates = candidates.iter().flat_map(|p| options.iter().map(move |o| format!("{p}{o}"))).collect();
    }
    (count <= most).then_some(candidates)
}

/// The known text before the first and after the last unknown character of a name.
pub(crate) fn around_unknown(name: &str) -> Option<(&str, &str)> {
    let (prefix, rest) = name.split_once(crate::engine::tex::is_unknown_char)?;
    Some((prefix, rest.rsplit_once(crate::engine::tex::is_unknown_char).map_or(rest, |(_, s)| s)))
}

// The methods of this impl, by what they do.
pub(crate) mod codes;
mod commands;
mod conditionals;
mod io;
mod registers;
mod tests;
mod texts;
