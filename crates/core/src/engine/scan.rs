//! TeX's scanning routines (tex.web part 26): ⟨number⟩, ⟨dimen⟩, ⟨glue⟩ and keywords. An unknown value is `None`, but
//! its tokens are consumed as the engine would.

use crate::analysis::machine::{Machine, Unk};
use crate::code::Code;
use crate::engine::builtins::{Primitive, Special};
use crate::engine::env::Binding;
use crate::engine::tex::{Catcode, Meaning, RegKind, Span, Sym, Tok, Token};
use crate::engine::value::{
    Exacts, Glue, GlueHull, Lin, MAX_DIMEN, MAX_INT, Num, Scaled, Stretch, UNIT, Value, WORD_MAX, WORD_MIN,
    mult_and_add,
};
pub use satex_tex::engine::scan::*;

/// The integer part's interval and the fraction's ends in units of 2^-16. Where the flag is set the ends pair least
/// with least: one number between them.
type Ranged = (Num, (i64, i64), bool);

fn digit_count(n: i64) -> u32 {
    n.max(0).to_string().len() as u32
}

/// Places `[i, j)` of the `k`-digit spelling of a number in `num`. With `k` [`OPEN`] the length is not known, and an
/// open `j` runs to the end.
fn places(num: Num, (k, i, j): (u32, u32, u32)) -> Num {
    if k == OPEN {
        let (short, long) = (digit_count(num.lo), digit_count(num.hi));
        let lead = |n: i64, len: u32| n.max(0) / 10i64.pow(len - 1);
        return match (i, j) {
            (0, OPEN) => num,
            (0, 1) if short == long => Num::range(lead(num.lo, short), lead(num.hi, long)),
            (0, 1) => Num::range(1, 9),
            (_, OPEN) => Num::range(0, 10i64.pow(long.saturating_sub(i)) - 1),
            _ => Num::range(0, 10i64.pow(j - i) - 1),
        };
    }
    let (p, m) = (10i64.pow(k - j), 10i64.pow(j - i));
    let (lo, hi) = (num.lo.max(0) / p, num.hi.max(0) / p);
    match lo / m == hi / m {
        true => Num::range(lo % m, hi % m),
        false => Num::range(0, m - 1),
    }
}

/// What a number in `num` spells after its `-`. It includes 0, as a dimension in (-1pt, 0) prints `-0.`.
pub(crate) fn magnitude(num: Num) -> Num {
    Num::range(0.max(num.hi.saturating_neg()), num.lo.saturating_neg())
}

pub(crate) fn first_digits(num: Num) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    if num.lo < 0 {
        out.extend(first_digits(magnitude(num)));
        if num.hi < 0 {
            return out;
        }
    }
    let (lo, hi) = (num.lo.max(0), num.hi.max(0));
    if lo == 0 && !num.nz && !out.contains(&'0') {
        out.push('0');
    }
    let mut p = 1i64;
    while p <= hi {
        let (a, b) = (lo.max(p), hi.min(p.saturating_mul(10) - 1));
        if a <= b {
            for d in (a / p)..=(b / p) {
                let c = char::from(b'0' + d as u8);
                if !out.contains(&c) {
                    out.push(c);
                }
            }
        }
        if p > i64::MAX / 10 {
            break;
        }
        p *= 10;
    }
    out
}

/// tex.web § 438
const DECIMAL: i64 = 10;

const OCTAL: i64 = 8;

const HEXADECIMAL: i64 = 16;

/// tex.web § 452
const MAX_FRACTION_DIGITS: usize = 17;

/// tex.web § 102
const TWO: i64 = 1 << 17;

/// tex.web § 453, tex.web § 448
const MAX_POINTS: i64 = 1 << 14;

const DIMEN_LIMIT: i64 = 1 << 30;

/// tex.web § 454
const MAX_FIL_ORDER: u8 = 3;

/// tex.web § 236
const MAG_UNITY: i64 = 1000;

/// tex.web § 288
const MAX_MAG: i64 = 32768;

/// tex.web § 286
pub(crate) const MAG_SET: &str = "mag.set";

/// tex.web § 442
const IMPROPER_ALPHABETIC: i64 = '0' as i64;

pub(crate) fn char_top() -> i64 {
    match crate::engine::source::encoding() {
        crate::project::config::Encoding::Bytes => 255,
        _ => 0x10_FFFF,
    }
}

/// tex.web § 102
fn round_decimals(digits: &[i64]) -> i64 {
    let mut a = 0;
    for d in digits.iter().rev() {
        a = (a + d * TWO) / 10;
    }
    (a + 1) / 2
}

/// tex.web § 107
pub fn xn_over_d(x: i64, n: i64, d: i64) -> (i64, i64) {
    let product = x.unsigned_abs() as i128 * n as i128;
    let (q, r) = ((product / d as i128) as i64, (product % d as i128) as i64);
    if x >= 0 { (q, r) } else { (-q, -r) }
}

pub fn round_xn_over_d(x: i64, n: i64, d: i64) -> i64 {
    const B: i64 = 0o100000;
    let a = x.abs();
    let t = (a % B) * n;
    let u = (a / B) * n + t / B;
    let v = (u % d) * B + t % B;
    let u = B * (u / d) + v / d + i64::from(2 * (v % d) >= d);
    if x >= 0 { u } else { -u }
}

/// tex.web § 455
fn scale_unit(n: i64, v: i64, f: i64) -> Scaled {
    mult_and_add(n, v, xn_over_d(v, f, UNIT).0, MAX_DIMEN).unwrap_or(DIMEN_LIMIT)
}

pub(crate) fn glue_of(value: &Value) -> Option<Glue> {
    match value {
        Value::Glue(g) | Value::MuGlue(g) => Some(*g),
        Value::Int(n) | Value::Dimen(n) => Some(Glue { width: *n, ..Default::default() }),
        _ => None,
    }
}

/// ptex-manual.pdf § 3.1
const QUARTERS: [(&str, i64, i64); 2] = [("Q", 7227, 10_160), ("H", 7227, 10_160)];

impl Machine<'_> {
    /// tex.web § 380
    #[inline]
    pub fn next_x_token(&mut self) -> Option<Token> {
        self.next_x(false, false, false)
    }

    /// tex.web §§ 785, 791
    #[inline]
    pub fn next_x_or_protected(&mut self) -> Option<Token> {
        self.next_x(true, false, true)
    }

    /// tex.web § 1045
    pub(crate) fn next_x_command(&mut self) -> Option<Token> {
        self.next_x(false, false, true)
    }

    #[inline]
    fn next_x(&mut self, protected: bool, signs: bool, peek: bool) -> Option<Token> {
        loop {
            let token = self.next_token()?;
            if self.read_noexpanded(token) {
                return Some(token);
            }
            // tex.web § 370
            let Some(sym) = token.cs().or_else(|| self.active_cs(token)) else {
                return Some(token);
            };
            let look = |m: &Self, meaning: &Meaning| {
                let noexpand = meaning.prim() == Some(Primitive::NoExpand);
                (
                    noexpand,
                    m.expandable_meaning(meaning)
                        && !(protected && matches!(meaning, Meaning::Macro(d) if d.protected)),
                    matches!(meaning, Meaning::Unknown),
                )
            };
            let (noexpand, expands, open) = match self.env.tagged(sym) {
                true => look(self, &self.env.meaning_to_move(sym)),
                false => self.env.read_meaning(sym).map_or((false, false, false), |b| look(self, &b.meaning)),
            };
            if noexpand {
                return self.noexpanded_next();
            }
            if open && self.may_expand(sym) && !(signs && self.signs_within(sym, 4)) {
                if self.split_meaning(sym, token.span) {
                    self.unread(token);
                    continue;
                }
                self.unexpanded(sym, token.span);
            }
            if !expands && !self.undefined_name(sym) {
                return Some(token);
            }
            self.fast.many |= !protected;
            if peek {
                self.leave_reader(token.span);
            }
            if !self.step_read(token) {
                return None;
            }
        }
    }

    /// A name with indistinguishable meanings ends the scan ([`Machine::split_meaning`] refused). A value scan answers
    /// unknown, others report what they did.
    #[cold]
    pub(crate) fn unexpanded(&mut self, sym: Sym, span: Span) {
        self.approximated = true;
        if self.scanning == 0 && self.env.slot(sym).is_some_and(|b| b.may.is_some()) {
            let name = self.out.interner.cs(sym).to_string();
            let message = format!("{name} may expand here: assumed not to");
            let gap = crate::analysis::facts::Severity::Unsupported;
            self.note_gap_as(gap, Code::UnexpandedName, sym, span, message);
        }
    }

    /// tex.web § 380
    pub(crate) fn may_expand(&self, sym: Sym) -> bool {
        matches!(self.env.meaning(sym), Meaning::Unknown)
            && !self.is_unknown_marker(sym)
            && !self.joined_unexpandable(sym)
    }

    /// tex.web § 367
    pub fn noexpanded_next(&mut self) -> Option<Token> {
        let outer = std::mem::replace(&mut self.scanner, crate::analysis::machine::Scanner::Normal);
        let next = self.next_token();
        self.scanner = outer;
        // tex.web § 358
        if let Some(t) = next
            && (t.cs().is_some() || self.active_cs(t).is_some())
        {
            self.noexpanded = Some(t);
        }
        next
    }

    /// tex.web § 344
    pub(crate) fn is_spacer(&self, token: Token) -> bool {
        let sym = match token.tok {
            Tok::Chr(_, Catcode::Space) => return true,
            Tok::Cs(sym) => Some(sym),
            Tok::Chr(c, Catcode::Active) => self.out.interner.lookup(&format!("{}{c}", crate::engine::tex::ACTIVE)),
            _ => None,
        };
        sym.is_some_and(|sym| matches!(self.env.meaning(sym), Meaning::Char(_, Catcode::Space)))
    }

    /// tex.web § 358
    pub(crate) fn is_relax(&mut self, token: Token) -> bool {
        let Some(sym) = self.active_cs(token).or(token.cs()) else { return false };
        let meaning = self.env.meaning(sym);
        meaning.is_relax() || (self.read_noexpanded(token) && self.relax_when_noexpanded(&meaning))
    }

    /// tex.web § 443
    pub(crate) fn scan_optional_x_space(&mut self) {
        if let Some(token) = self.next_x_token()
            && !self.is_spacer(token)
        {
            self.unread(token);
        }
    }

    pub(crate) fn next_non_blank_x_token(&mut self) -> Option<Token> {
        loop {
            let token = self.next_x_token()?;
            if !self.is_spacer(token) {
                return Some(token);
            }
        }
    }

    /// Set only inside a scan ([`Machine::scanning_value`]).
    fn undecided_scan(&mut self) {
        self.scratch.scan_doubt = true;
        self.scan_undecided |= self.scanning > 0;
    }

    /// tex.web § 441
    fn scan_signs(&mut self) -> Option<(bool, Token)> {
        let mut negative = false;
        loop {
            let token = self.next_x(false, true, false)?;
            if self.is_spacer(token) {
                continue;
            }
            let plain = self.plain_token(token);
            match token.tok {
                Tok::Chr('-', Catcode::Other) => negative = !negative,
                Tok::Chr('+', Catcode::Other) => {}
                _ if plain => return Some((negative, token)),
                // pgfmath's `\pgfmath@sign` joins sign macros, so the sign is unknown and the number is read on.
                Tok::Cs(sym) if self.signs_within(sym, 4) => self.undecided_scan(),
                Tok::Chr(crate::engine::tex::UNKNOWN_CHAR, Catcode::Other) => {
                    self.undecided_scan();
                    return Some((
                        negative,
                        Token::new(Tok::Chr(crate::engine::tex::UNKNOWN_DIGIT, Catcode::Other), token.span),
                    ));
                }
                // tex.web § 449
                _ if self.split_scanned(token) => {}
                _ => return Some((negative, token)),
            }
        }
    }

    fn signs_within(&self, sym: Sym, depth: u8) -> bool {
        let Some(may) = self.env.slot(sym).and_then(|b| b.may.clone()) else { return false };
        depth > 0
            && self.walk(may.len())
            && may.iter().all(|m| {
                m.as_macro().is_some_and(|m| {
                    m.parameter_text.items.is_empty()
                        && !m.parameter_text.brace_end
                        && m.replacement_text.iter().all(|t| match t.tok {
                            Tok::Chr('-' | '+', Catcode::Other) | Tok::Chr(_, Catcode::Space) => true,
                            Tok::Cs(inner) => self.signs_within(inner, depth - 1),
                            _ => false,
                        })
                })
            })
    }

    /// tex.web § 410
    pub fn internal_level(&self, meaning: &Meaning) -> Option<RegKind> {
        let level = |kind: RegKind| match kind {
            RegKind::Attribute
            | RegKind::Box
            | RegKind::Read
            | RegKind::Write
            | RegKind::Char
            | RegKind::MathChar
            | RegKind::UMathChar => RegKind::Count,
            other => other,
        };
        match meaning {
            Meaning::Register(kind, _) => Some(level(*kind)),
            Meaning::Primitive(p) => match p {
                Primitive::Register(kind) | Primitive::Expr(kind) => Some(level(*kind)),
                Primitive::IntegerParameter
                | Primitive::CatcodeAssign
                | Primitive::CharCode(_)
                | Primitive::Lua(crate::engine::builtins::LuaOp::SelectCatcodes) => Some(RegKind::Count),
                Primitive::DimenParameter => Some(RegKind::Dimen),
                Primitive::Mode(crate::engine::builtins::ModeCmd::MathStyle(_)) => {
                    self.out.plugins.engine.has_luatex().then_some(RegKind::Count)
                }
                other => Machine::extra_level(*other),
            },
            _ => None,
        }
    }

    pub(crate) fn expand_pdf_variable(&mut self, span: Span) {
        const DIMENS: [&str; 6] = ["horigin", "vorigin", "linkmargin", "destmargin", "threadmargin", "xformmargin"];
        const TEXTS: [&str; 7] =
            ["pageattr", "pageresources", "pagesattr", "xformattr", "xformresources", "trailerid", "pkmode"];
        #[rustfmt::skip]
        const NUMBERS: [&str; 27] = [
            "compresslevel", "objcompresslevel", "recompress", "decimaldigits", "gamma", "imageresolution",
            "imageapplygamma", "imagegamma", "imagehicolor", "imageaddfilename", "pkresolution", "pkfixeddpi",
            "inclusionerrorlevel", "inclusioncopyfonts", "gentounicode", "pagebox", "minorversion", "majorversion",
            "uniqueresname", "omitcidset", "omitcharset", "omitinfodict", "omitmediabox", "omitprocset",
            "suppressoptionalinfo", "ignoreunknownimages", "ptexprefix",
        ];
        let kinds = [
            ("dimension", &DIMENS[..], Primitive::DimenParameter, Value::Dimen(0)),
            ("tokenlist", &TEXTS[..], Primitive::TokensParameter, Value::Toks(std::rc::Rc::from([]))),
            ("integer", &NUMBERS[..], Primitive::IntegerParameter, Value::Int(0)),
        ];
        for (kind, names, parameter, initial) in kinds {
            let Some(name) = names.iter().find(|k| self.scan_keyword(k)) else { continue };
            let sym = self.intern(&format!("{}{kind}.{name}", crate::engine::tex::BACKEND));
            if self.env.get(sym).is_none() {
                self.env.set(sym, Binding::builtin(Meaning::Primitive(parameter)), true);
                // As pdfTeX's token lists, which no format sets.
                let value = match (self.no_format(), *name) {
                    (false, _) if parameter != Primitive::TokensParameter => Value::Unknown,
                    (_, "majorversion") => Value::Int(1),
                    _ => initial,
                };
                self.env.set_value(sym, value, true);
            }
            return self.unread(Token::new(Tok::Cs(sym), span));
        }
    }

    pub(crate) fn skip_letters(&mut self) {
        while let Some(t) = self.next_token() {
            if !matches!(t.tok, Tok::Chr(_, Catcode::Letter)) {
                self.unread(t);
                break;
            }
        }
    }

    /// tex.web § 413
    fn scan_internal(&mut self, token: Token) -> Option<(RegKind, Option<Value>)> {
        let sym = token.cs().or_else(|| self.active_cs(token))?;
        match self.env.meaning(sym).prim() {
            Some(Primitive::Special(Special::Direction { named: true } | Special::BoxDirection { named: true })) => {
                self.internal_quantity(sym, token.span);
                return Some((RegKind::Count, Some(Value::Int(0))));
            }
            Some(Primitive::Special(Special::HjCode | Special::LanguageNumber(_))) => {
                self.unread(token);
                self.missing_number(Some(token));
                return Some((RegKind::Dimen, Some(Value::Dimen(0))));
            }
            _ => {}
        }
        let level = self.internal_level(&self.env.meaning(sym))?;
        // tex.web § 413
        if level == RegKind::Toks {
            self.unread(token);
            self.missing_number(Some(token));
            return Some((RegKind::Dimen, Some(Value::Dimen(0))));
        }
        let value = self.internal_quantity(sym, token.span).filter(|v| !matches!(v, Value::Unknown));
        Some((level, value))
    }

    fn reads_whole(&self, token: Token) -> bool {
        token.tok == Tok::Chr('`', Catcode::Other)
            || token.cs().is_some_and(|sym| {
                self.typed_digits_of(sym).is_some() || {
                    let meaning = self.env.meaning(sym);
                    matches!(meaning, Meaning::Register(..))
                        || matches!(
                            meaning.prim(),
                            Some(
                                Primitive::Register(_)
                                    | Primitive::LastItem(_)
                                    | Primitive::IntegerParameter
                                    | Primitive::DimenParameter
                                    | Primitive::Lua(crate::engine::builtins::LuaOp::SelectCatcodes)
                                    | Primitive::Expr(_)
                                    | Primitive::Special(crate::engine::builtins::Special::BoxDimen)
                            )
                        )
                }
            })
    }

    pub(crate) fn count_slot(&mut self, sym: Sym) -> Option<Sym> {
        match self.env.peek(sym.0)?.meaning {
            Meaning::Register(RegKind::Count, index) if index != crate::engine::tex::UNNUMBERED => {
                Some(self.register_sym(RegKind::Count, i64::from(index)))
            }
            Meaning::Primitive(Primitive::IntegerParameter) => Some(self.env.aliases.get(&sym).copied().unwrap_or(sym)),
            _ => None,
        }
    }

    /// tex.web § 440
    pub fn scan_int(&mut self) -> Option<i64> {
        self.amb = None;
        let (negative, token) = self.scan_signs()?;
        let slot = token.cs().filter(|_| self.env.symbolic()).and_then(|sym| self.count_slot(sym));
        let direct = slot.is_some();
        self.amb_base = slot.and_then(|slot| self.env.scanning(slot).map(|scanning| (slot, scanning)));
        self.amb = None;
        self.probe_scans(token, "number");
        let register = self.reads_whole(token);
        let outer = self.spell_owner.0;
        self.spell_owner.1 += 1;
        let mine = self.spell_owner.1;
        self.spell_owner.0 = mine;
        (self.abs_spell, self.abs, self.abs_exact, self.abs_parts, self.abs_whole) = (None, None, None, None, false);
        self.abs_lin = None;
        let magnitude = self.scan_int_from(token).0;
        self.spell_owner.0 = outer;
        let keep = (register || std::mem::take(&mut self.abs_whole)) && magnitude.is_none();
        self.abs_spell = self.abs_spell.take().filter(|(owner, _)| keep && !negative && *owner == mine);

        let abs = self.abs.take().filter(|_| keep);
        let exact = self.abs_exact.take().filter(|_| keep && !negative);
        let parts = self.abs_parts.take().filter(|_| keep && !negative);
        self.abs = abs.map(|num| if negative { num.neg() } else { num });
        if negative {
            self.negate_lin();
        }
        self.abs_exact = exact;
        self.abs_parts = parts;
        if negative || self.abs.is_none() {
            self.abs_from = None;
        }
        self.amb_base = None;
        self.amb = self.amb.take().filter(|a| direct && magnitude == Some(a.value));
        let magnitude = magnitude?;
        // tex.web § 440
        let value = if negative { crate::engine::value::wrap(-magnitude) } else { magnitude };
        if negative && let Some(a) = self.amb.as_mut() {
            (a.expr, a.value) = (std::rc::Rc::new(crate::engine::env::Expr::Neg(a.expr.clone())), value);
        }
        Some(value)
    }

    fn scan_int_from(&mut self, token: Token) -> (Option<i64>, bool) {
        if !self.plain_token(token)
            && let Some(scanned) = self.scan_unknown_int(token)
        {
            return scanned;
        }
        self.abs_odd = None;
        match token.tok {
            Tok::Chr('`', Catcode::Other) => (self.scan_alphabetic_constant(), false),
            Tok::Chr('\'', Catcode::Other) => (self.scan_digits(OCTAL, None).0, false),
            Tok::Chr('"', Catcode::Other) => (self.scan_digits(HEXADECIMAL, None).0, false),
            _ => match self.scan_internal(token) {
                Some((kind, value)) => {
                    self.mixed_glue(kind == RegKind::MuSkip, false, token.span);
                    self.abs_odd = None;
                    (value.and_then(|v| v.as_int()), false)
                }
                None => self.scan_digits(DECIMAL, Some(token)),
            },
        }
    }

    fn scan_unknown_int(&mut self, token: Token) -> Option<(Option<i64>, bool)> {
        if let Some(mut num) = token.cs().and_then(|sym| self.typed_digits_of(sym)) {
            // Set after reading on, since that may run a scan with its own interval.
            let mut next = self.next_x_token();
            while let Some(t) = next
                && (self.split_scanned(t) || self.split_digits_end(t))
            {
                next = self.next_x_token();
            }
            let mut from = token.cs();
            let mut exact = from.and_then(|sym| self.env.slot(sym)?.value.exact_ints());
            if let Some((whole, mut k, i, mut j)) = token.cs().and_then(|sym| self.typed_slice(sym)) {
                while let Some((w, l, i, e)) = next.and_then(|t| self.typed_slice(t.cs()?))
                    && w == whole
                    && continues((k, j), (l, i))
                {
                    (k, j) = (k.max(l), e);
                    next = self.next_x_token();
                }
                exact = None;
                if let Some(n) = self.typed_digits_of(whole) {
                    num = places(n, (k, i, j));
                    from = (i == 0 && complete(k, j)).then_some(whole);
                }
            }
            if let Some(t) = next
                && let Some(n) = t.cs().filter(|&c| self.typed_slice(c).is_none()).and_then(|c| self.typed_digits_of(c))
                && n.lo < 0
                && self.part_sign(t, n)
            {
                next = self.next_x_token();
            }
            let more = next.is_some_and(|t| {
                self.digit(t, DECIMAL).is_some()
                    || matches!(t.tok, Tok::Chr(c, Catcode::Other) if crate::engine::tex::is_unknown_digit(c))
                    || t.cs().is_some_and(|sym| self.is_unknown_digits(sym))
            }) || next.is_some_and(|t| self.is_unknown(t));
            if more {
                let backed_up = self.scan_digits(DECIMAL, next).1;
                self.abs_spell = None;
                self.unsigned_number(num.lo >= 0);
                return Some((None, backed_up));
            }
            // tex.web § 445
            let backed_up = match next {
                Some(t) if self.is_spacer(t) => false,
                Some(t) => {
                    self.unread(t);
                    true
                }
                None => true,
            };
            let from = from.map(|sym| (sym, crate::engine::value::Quantity::Int, 0));
            (self.abs, self.abs_exact, self.abs_from, self.abs_odd) = (Some(num), exact, from, None);
            self.abs_lin = from.map(|(sym, ..)| (num, crate::engine::value::Lin::atom(sym)));
            return Some(((num.lo == num.hi).then_some(num.lo), backed_up));
        }
        let digits =
            token.tok == Tok::Cs(self.unknown_digits) || token.cs().is_some_and(|sym| self.is_more_digits(sym));
        if digits {
            return Some(self.scan_digits(DECIMAL, Some(token)));
        }
        if self.split_scanned(token) {
            return Some(match self.next_x_token() {
                Some(token) => {
                    let whole = self.reads_whole(token);
                    let scanned = self.scan_int_from(token);
                    self.abs_whole |= whole;
                    scanned
                }
                None => (self.missing_number(None), false),
            });
        }
        if self.is_unknown(token) {
            let unsigned = token.cs().is_some_and(|sym| !self.is_unknown_name(sym)) && self.digits_first(token);
            self.unsigned_number(unsigned);
            self.abs_odd = None;
            return Some((None, true));
        }
        None
    }

    /// A token TeX reads by its own rules: a known character, or a name with one known meaning that is no satex name.
    /// Reads are logged so that caches see them.
    fn plain_token(&self, token: Token) -> bool {
        match token.tok {
            Tok::Chr(c, cat) => cat != Catcode::Active && !crate::engine::tex::is_unknown_char(c),
            Tok::Cs(sym) => {
                !self.out.interner.own(sym)
                    && !self.read_noexpanded(token)
                    && self.env.slot(sym).is_some_and(|b| b.may.is_none())
                    && !matches!(self.env.meaning(sym), Meaning::Unknown | Meaning::Undefined)
            }
            Tok::Param(_) => false,
        }
    }

    /// tex.web § 442
    fn name_cat(&self, c: char) -> Catcode {
        match crate::engine::source::reads_kanji() && c > '\u{FF}' {
            true => Catcode::Kother,
            false => Catcode::Other,
        }
    }

    fn scan_alphabetic_constant(&mut self) -> Option<i64> {
        let token = self.next_token()?;
        // A brace read as its code must not change `align_state` (array's `\ifnum0=`}\fi`).
        self.count_brace(&token, -1);
        let code = match token.tok {
            Tok::Chr(c, _) if crate::engine::tex::is_unknown_char(c) => None,
            Tok::Chr(c, cat) => crate::engine::tex::code_of(c, cat),
            Tok::Cs(sym) => {
                let name = crate::engine::tex::printed_name(self.name(sym));
                let mut chars = name.chars();
                let c = chars.next().filter(|_| chars.next().is_none());
                c.and_then(|c| crate::engine::tex::code_of(c, self.name_cat(c)))
            }
            Tok::Param(_) => None,
        };
        match code {
            Some(code) => {
                self.scan_optional_x_space();
                Some(code)
            }
            None if let Some((codes, exact)) = self.char_codes(token) => {
                self.scan_optional_x_space();
                (self.abs, self.abs_exact, self.abs_from) = (Some(codes), exact, None);
                None
            }
            // Unknown text: its first character may be any (assumption `one-of-read-as-one-token`).
            None if self.is_unknown(token) => {
                self.scan_optional_x_space();
                (self.abs, self.abs_exact, self.abs_from) = (Some(Num::range(0, char_top())), None, None);
                None
            }
            None => {
                self.unread(token);
                Some(IMPROPER_ALPHABETIC)
            }
        }
    }

    fn char_codes(&self, token: Token) -> Option<(Num, Option<crate::engine::value::Exacts>)> {
        let digit = |t: &Token| {
            let num = self.typed_digits_of(t.cs()?)?;
            ((0..=9).contains(&num.lo) && num.hi <= 9).then(|| Num::range(48 + num.lo, 48 + num.hi))
        };
        if let Some(codes) = digit(&token) {
            return Some((codes, None));
        }
        if let Tok::Chr(c, _) = token.tok
            && crate::engine::tex::is_unknown_char(c)
        {
            let codes = crate::engine::tex::unknown_number_chars(c).map_or(Num::range(0, char_top()), |s| {
                s.chars().map(|d| Num::exact(d as i64)).reduce(|a, b| a.join(&b)).expect("digits")
            });
            return Some((codes, None));
        }
        let mut hull: Option<Num> = None;
        let mut exact = Some(crate::engine::value::Exacts::new());
        for text in self.one_of_members(token)? {
            let n = match &*text {
                [Token { tok: Tok::Chr(c, _), .. }] if !crate::engine::tex::is_unknown_char(*c) => {
                    Num::exact(*c as i64)
                }
                [t] => digit(t)?,
                _ => return None,
            };
            exact = exact.filter(|_| n.lo == n.hi).map(|mut e: crate::engine::value::Exacts| {
                e.push(n.lo);
                e
            });
            hull = Some(hull.map_or(n, |h| h.join(&n)));
        }
        Some((hull?, exact))
    }

    fn split_scanned(&mut self, token: Token) -> bool {
        self.one_of_members(token).is_some_and(|texts| texts.iter().all(|t| self.exact_text(t)))
            && self.split_one_of_refining(token)
    }

    fn split_digits_end(&mut self, token: Token) -> bool {
        let ends = |t: Option<&Token>| match t.map(|t| t.tok) {
            None => true,
            Some(tok @ Tok::Chr(c, cat)) => {
                cat != Catcode::Active
                    && !crate::engine::tex::is_unknown_char(c)
                    && self.digit(Token::new(tok, token.span), DECIMAL).is_none()
            }
            Some(Tok::Cs(_) | Tok::Param(_)) => false,
        };
        self.one_of_members(token).is_some_and(|texts| texts.iter().all(|x| ends(x.first())))
            && self.split_one_of_refining(token)
    }

    fn exact_text(&self, text: &[Token]) -> bool {
        let mut work: Vec<std::rc::Rc<[Token]>> = vec![std::rc::Rc::from(text)];
        let mut seen: crate::fixed::HashSet<crate::engine::tex::Sym> = crate::fixed::HashSet::default();
        while let Some(text) = work.pop() {
            for t in text.iter() {
                let exact = match t.tok {
                    Tok::Chr(c, _) => {
                        !crate::engine::tex::is_unknown_char(c)
                            || matches!(c, crate::engine::tex::UNKNOWN_DIGIT | crate::engine::tex::UNKNOWN_NONZERO)
                    }
                    Tok::Cs(sym) if let Some(texts) = self.one_of_members(*t) => {
                        if seen.insert(sym) {
                            work.extend(texts);
                        }
                        true
                    }
                    Tok::Cs(sym) => {
                        (self.typed_digits_of(sym).is_some() || !self.is_unknown_digits(sym))
                            && !self.is_unknown_name(sym)
                            && !matches!(self.env.meaning(sym), Meaning::Unknown)
                    }
                    Tok::Param(_) => true,
                };
                if !exact {
                    return false;
                }
            }
        }
        true
    }

    fn digit(&self, token: Token, radix: i64) -> Option<i64> {
        match token.tok {
            Tok::Chr(c @ '0'..='9', Catcode::Other) => Some(c as i64 - '0' as i64).filter(|d| *d < radix),
            Tok::Chr(c @ 'A'..='F', Catcode::Other | Catcode::Letter) if radix == HEXADECIMAL => {
                Some(c as i64 - 'A' as i64 + 10)
            }
            _ => None,
        }
    }

    /// tex.web §§ 444-445
    fn scan_digits(&mut self, radix: i64, first: Option<Token>) -> (Option<i64>, bool) {
        let mut value: i64 = 0;
        let mut any = false;
        let mut unknown = false;
        // tex.web § 445
        let mut unsigned = None;
        let mut next = first.or_else(|| self.next_x_token());
        let mut last = None;
        let mut hull = Some((0i64, 0i64));
        // tex.web § 445
        let cap = |v: i64| v.min(MAX_INT);
        let mut big = None;
        let owner = self.spell_owner.0;
        let mut spell: Option<(i64, Option<Sym>)> = (radix == 10).then_some((0, None));
        let result = loop {
            let Some(token) = next else { break None };
            let plain = self.plain_token(token);
            if !plain && self.split_scanned(token) {
                next = self.next_x_token();
                continue;
            }
            let digits = match token.tok {
                _ if plain => false,
                Tok::Chr(c, Catcode::Other) => crate::engine::tex::is_unknown_digit(c),
                Tok::Cs(sym) => self.is_unknown_digits(sym),
                _ => false,
            };
            unsigned.get_or_insert_with(|| self.digits_first(token));
            let maybe = !plain && !digits && self.is_unknown(token);
            if digits || maybe {
                let typed = token.cs().filter(|_| radix == 10).and_then(|sym| self.typed_digits_of(sym));
                if let Some(n) = typed
                    && n.lo < 0
                    && (any || unknown)
                    && self.typed_slice(token.cs().expect("typed digits are a name")).is_none()
                    && self.part_sign(token, n)
                {
                    next = self.next_x_token();
                    continue;
                }
                let width = |d: i64| match token.cs().and_then(|c| self.typed_slice(c)) {
                    Some((_, _, i, j)) => (j != OPEN).then(|| j - i),
                    None => Some(d.to_string().len() as u32),
                };
                let whole = token.cs().filter(|&c| typed.is_some_and(|n| n.lo >= 0) && self.typed_slice(c).is_none());
                spell = match (spell, whole) {
                    (Some((lead, None)), Some(sym)) => Some((lead, Some(sym))),
                    _ => None,
                };
                let place = match token.tok {
                    Tok::Chr(c, _) if radix == 10 && digits => {
                        Some(Num::range((c == crate::engine::tex::UNKNOWN_NONZERO).into(), 9))
                    }
                    _ => typed,
                };
                hull = match (hull, place) {
                    (Some((lo, hi)), Some(n)) if n.lo >= 0 => {
                        let append =
                            |v: i64, d: i64| Some(v.saturating_mul(10i64.saturating_pow(width(d)?)).saturating_add(d));
                        append(lo, n.lo).zip(append(hi, n.hi)).map(|(lo, hi)| (cap(lo), cap(hi)))
                    }
                    _ => None,
                };
                any |= !maybe && !token.cs().is_some_and(|sym| self.is_more_digits(sym));
                unknown = true;
                last = None;
                next = self.next_x_token();
                continue;
            }
            let Some(d) = self.digit(token, radix) else {
                if !any && unknown {
                    self.unread(token);
                    break Some(true);
                }
                if !any {
                    self.unread(token);
                    self.abs_odd = None;
                    return (self.missing_number(Some(token)), true);
                }
                if self.is_spacer(token) {
                    break Some(false);
                }
                self.unread(token);
                break Some(true);
            };
            if !any {
                self.note_label_test([&token]);
            }
            any = true;
            last = Some(d);
            spell = spell.filter(|(_, typed)| typed.is_none()).map(|(lead, _)| (cap(lead * 10 + d), None));
            hull = hull.map(|(lo, hi)| (cap(lo.saturating_mul(radix) + d), cap(hi.saturating_mul(radix) + d)));
            value = value * radix + d;
            if value > MAX_INT {
                (value, big) = (MAX_INT, Some(token.span));
            }
            next = self.next_x_token();
        };
        if let Some(span) = big.filter(|_| !unknown) {
            self.diagnose(Code::NumberTooBig, span, "Number too big".into());
        }
        self.abs_odd = last.map(|d| d % 2 != 0);
        if unknown {
            self.unsigned_number(unsigned == Some(true));
            if let Some((lo, hi)) = hull.filter(|_| any).filter(|&(_, h)| h <= MAX_INT) {
                (self.abs, self.abs_whole) = (Some(Num::range(lo, hi)), true);
                self.abs_spell = spell
                    .and_then(|(lead, typed)| Some((lead, typed?)))
                    .filter(|&(_, sym)| hi < MAX_INT || self.read_whole.contains(&sym))
                    .map(|s| (owner, s));
            }
            return (None, result.unwrap_or(false));
        }
        match result {
            Some(backed_up) => (Some(value), backed_up),
            None => (any.then_some(value).or_else(|| self.missing_number(None)), false),
        }
    }

    /// tex.web §§ 456, 459
    fn illegal_unit(&mut self, inserted: &str) {
        let mut spaces = Vec::new();
        let token = loop {
            let Some(token) = self.next_token() else { return };
            if !matches!(token.tok, Tok::Chr(_, crate::engine::tex::Catcode::Space)) {
                break token;
            }
            spaces.push(token);
        };
        let plain = match token.tok {
            Tok::Cs(sym) => {
                matches!(self.env.meaning(sym), Meaning::Primitive(p) if !crate::engine::builtins::expandable(p))
            }
            Tok::Chr(_, crate::engine::tex::Catcode::Active) => false,
            Tok::Chr(c, _) => !crate::engine::tex::is_unknown_char(c),
            _ => false,
        };
        self.unread(token);
        for space in spaces.into_iter().rev() {
            self.unread(space);
        }
        if plain {
            let message = format!("Illegal unit of measure ({inserted} inserted)");
            self.diagnose(Code::IllegalUnit, token.span, message);
            self.misread(Some(token));
        }
    }

    fn misread(&mut self, t: Option<Token>) {
        let end = t.is_none_or(|t| t.is_space() || self.is_relax(t));
        self.dropping_breaks |= self.dropping_possible && !end;
    }

    /// tex.web § 446
    fn missing_number(&mut self, at: Option<Token>) -> Option<i64> {
        if self.scan_undecided {
            return None;
        }
        let span = at.map(|t| t.span).unwrap_or_default();
        let seen = at.map_or_else(
            || "the end of the input".into(),
            |t| crate::engine::tex::detokenize(&[t], &self.out.interner),
        );
        let message = format!("missing number before `{seen}`, treated as zero");
        // A run that compiles never reaches an undefined name here on a path resting on an approximation.
        if at.and_then(|t| t.cs()).is_some_and(|sym| matches!(self.env.meaning(sym), Meaning::Undefined)) {
            self.refute_if(self.approximated, &message, span);
        }
        // Joined texts keep no tie to what was read before, so this character may never be here.
        let blurred = |t: Token| matches!(t.tok, Tok::Chr(c, _) if crate::engine::tex::is_unknown_char(c));
        if at.is_some_and(blurred) && self.refute_if(true, &message, span) {
            return None;
        }
        self.diagnose(Code::MissingNumber, span, message);
        self.misread(at);
        Some(0)
    }

    /// tex.web § 448
    pub fn scan_dimension(&mut self) -> Option<Scaled> {
        self.scan_dimen_with(false, false, None).0
    }

    /// tex.web § 448
    pub fn scan_mu_dimen(&mut self) -> Option<Scaled> {
        self.scanning_value(|m| m.scan_dimen_with(true, false, None).0)
    }

    fn scan_dimen_with(&mut self, mu: bool, inf: bool, shortcut: Option<Option<i64>>) -> (Option<Scaled>, u8) {
        self.abs_whole = false;
        let scanned = self.scan_dimen_parts(mu, inf, shortcut);
        if !std::mem::take(&mut self.abs_whole) {
            (self.abs, self.abs_exact, self.abs_from, self.abs_lin) = (None, None, None, None);
        }
        scanned
    }

    fn scan_dimen_parts(&mut self, mu: bool, inf: bool, shortcut: Option<Option<i64>>) -> (Option<Scaled>, u8) {
        self.scratch.fil_order = 0;
        let mut negative = false;
        let mut fraction = 0;
        let mut range: Option<crate::engine::value::Num>;
        let (mut fractions, mut paired) = ((0, 0), false);
        let mut print: Option<(Sym, Num)> = None;
        let integer = match shortcut {
            Some(integer) => {
                range = integer.map(crate::engine::value::Num::exact).or_else(|| self.abs.take());
                integer
            }
            None => {
                let Some((mut signs, mut token)) = self.scan_signs() else { return (None, 0) };
                // tex.web § 448, tex.web § 325
                if self.read_noexpanded(token) && token.cs().is_some_and(|sym| self.expandable(sym)) {
                    self.unread(token);
                    let Some((more, next)) = self.scan_signs() else { return (None, 0) };
                    (signs, token) = (signs ^ more, next);
                }
                (self.abs, self.abs_exact, self.abs_lin) = (None, None, None);
                self.probe_scans(token, if mu { "mudimen" } else { "dimen" });
                negative = signs;
                let joined = token.cs().filter(|_| !self.plain_token(token)).and_then(|sym| self.joined_texts(sym));
                let texts = joined.or_else(|| self.one_of_members(token)).unwrap_or_default();
                let unit = if texts.is_empty() { Vec::new() } else { self.take_points() };
                let spelled = |m: &Self, t: &[Token]| match &unit[..] {
                    [] => m.dimen_text(t),
                    unit => m.dimen_text(&[t, unit].concat()),
                };
                let hull = texts.iter().map(|t| spelled(self, t)).reduce(|a, b| Some(a?.join(&b?))).flatten();
                if hull.is_none() {
                    unit.into_iter().rev().for_each(|t| self.unread(t));
                }
                if let Some(num) = hull {
                    let num = clamp_dimen(&if negative { num.neg() } else { num });
                    // tex.web § 455
                    if let Some(t) = self.next_x_token().filter(|&t| !self.is_spacer(t)) {
                        self.unread(t);
                    }
                    (self.abs, self.abs_exact, self.abs_from, self.abs_whole) = (Some(num), None, None, true);
                    return ((num.lo == num.hi).then_some(num.lo), 0);
                }
                match self.scan_internal(token) {
                    Some((RegKind::Count, value)) => {
                        let integer = value.and_then(|v| v.as_int());
                        range = integer.map(crate::engine::value::Num::exact).or_else(|| self.abs.take());
                        integer
                    }
                    // tex.web § 449
                    Some((kind, value)) => {
                        self.mixed_glue(kind == RegKind::MuSkip, mu, token.span);
                        let width = value.as_ref().and_then(GlueHull::of).map(|g| g.width);
                        let value = value.and_then(|v| v.as_dimen());
                        if value.is_some() {
                            self.abs = None;
                        } else if kind != RegKind::Dimen {
                            self.abs = width;
                            (self.abs_from, self.abs_lin) = (None, None);
                        }
                        self.abs_exact = None;
                        // `attach_sign` clamps before the sign. The clamped value is not the register's, so see
                        // [`Machine::narrowed`].
                        if let Some(num) = self.abs.take() {
                            let mut clamped = clamp_dimen(&num);
                            if clamped != num {
                                self.dimen_may_pass(&num);
                                self.abs_lin = None;
                                let held = self.abs_from.and_then(|(sym, ..)| self.env.slot(sym)?.value.member_nums());
                                let parts = held.into_iter().flatten().map(|part| clamp_dimen(&part));
                                clamped = parts.reduce(|a, b| a.join(&b)).unwrap_or(clamped);
                            }
                            self.abs = Some(clamped);
                        }
                        if negative {
                            self.abs = self.abs.take().map(|num| num.neg());
                            self.abs_from = None;
                            self.negate_lin();
                        }
                        self.abs_whole = self.abs.is_some();
                        // tex.web § 447
                        let order = if inf { self.scratch.fil_order } else { 0 };
                        return (value.map(|v| self.attach_sign(v, negative)), order);
                    }
                    None if matches!(token.tok, Tok::Chr('.' | ',', Catcode::Other)) => {
                        fractions = self.scan_fraction().0;
                        fraction = fractions.0;
                        range = Some(crate::engine::value::Num::exact(0));
                        (fractions.0 == fractions.1).then_some(0)
                    }
                    None => {
                        self.abs_from = None;
                        let (mut integer, backed_up) = self.scan_int_from(token);
                        range = match integer {
                            Some(n) => Some(crate::engine::value::Num::exact(n)),
                            None => self.abs.take(),
                        };
                        let whole = self.abs_from.map(|from| from.0);
                        let given = self.given_char().filter(|t| !matches!(t.tok, Tok::Chr('.' | ',', _)));
                        if backed_up && let Some(t) = given {
                            self.look_again(t, true);
                        } else if backed_up && let Some(point) = self.next_token() {
                            if matches!(point.tok, Tok::Chr('.' | ',', Catcode::Other)) {
                                let printed;
                                (fractions, printed) = self.scan_fraction();
                                // tex.web § 103
                                if let Some((of, mag)) = printed.and_then(|f| self.printed_fraction(f))
                                    && Some(of) == whole
                                    && let Some(r) = range
                                    && let Some(mag) = mag.meet(&Num::range(
                                        r.lo.saturating_mul(UNIT),
                                        r.hi.saturating_mul(UNIT).saturating_add(UNIT - 1),
                                    ))
                                    && let Some(mag) = self.printed_left(printed, mag)
                                {
                                    print = printed.map(|f| (f, mag));
                                    range = Some(Num::range(mag.lo / UNIT, mag.hi / UNIT));
                                    fractions = (mag.lo % UNIT, mag.hi % UNIT);
                                    paired = true;
                                }
                                fraction = fractions.0;
                                integer = integer.filter(|_| fractions.0 == fractions.1);
                            } else {
                                self.unread(point);
                            }
                        }
                        integer
                    }
                }
            }
        };
        let (integer, negative) = match integer {
            Some(n) if n < 0 => (Some(-n), !negative),
            other => (other, negative),
        };
        self.abs = None;
        let range = range.filter(|_| integer.is_none()).map(|r| (r, fractions, paired));
        let (value, order) = self.scan_units(mu, inf, integer, fraction, range);
        // The print read in `pt` without sign is the value, which a test narrows ([`Machine::decide_numbers`]). Past
        // `\maxdimen` reads as `\maxdimen`.
        if let Some((f, mag)) = print.filter(|p| self.abs == Some(clamp_dimen(&p.1))) {
            self.abs_from = (!negative).then_some((f, crate::engine::value::Quantity::Dimen, 0));
            self.abs_lin = (self.abs == Some(mag)).then(|| (mag, crate::engine::value::Lin::atom(f)));
        }
        if negative {
            self.abs = self.abs.take().map(|num| num.neg());
            self.abs_exact = None;
            self.negate_lin();
        }
        (value.map(|v| self.attach_sign(v, negative)), order)
    }

    /// tex.web § 460
    fn reads_own(&self, sym: Sym) -> bool {
        let num = self.env.slot(sym).and_then(|b| b.value.num());
        self.is_unknown_marker(sym) || num.is_some_and(|(_, num)| clamp_dimen(&num) == num)
    }

    fn take_points(&mut self) -> Vec<Token> {
        let mut unit = Vec::new();
        for want in ['p', 't'] {
            let next = self.next_token();
            unit.extend(next);
            if !next.is_some_and(|t| matches!(t.tok, Tok::Chr(c, Catcode::Letter | Catcode::Other) if c == want)) {
                unit.drain(..).rev().for_each(|t| self.unread(t));
                break;
            }
        }
        unit
    }

    /// tex.web § 103
    fn dimen_text(&self, text: &[Token]) -> Option<Num> {
        let chr = |t: &Token, c: char| matches!(t.tok, Tok::Chr(x, Catcode::Letter | Catcode::Other) if x == c);
        let digit = |t: &Token| match t.tok {
            Tok::Chr(c @ '0'..='9', Catcode::Other) => Some(i64::from(c as u8 - b'0')),
            _ => None,
        };
        let (negative, text) = match text.split_first() {
            Some((t, rest)) if chr(t, '-') => (true, rest),
            _ => (false, text),
        };
        let [body @ .., p, t] = text else { return None };
        if !chr(p, 'p') || !chr(t, 't') {
            return None;
        }
        let mut parts = body.split(|t| chr(t, '.'));
        let (whole, fraction) = (parts.next()?, parts.next().unwrap_or_default());
        if parts.next().is_some() {
            return None;
        }
        let typed = match whole {
            [t] => t.cs().and_then(|sym| Some((sym, self.typed_digits_of(sym).filter(|n| n.lo >= 0)?))),
            _ => None,
        };
        let int = match typed {
            Some((_, n)) => n,
            None if !whole.is_empty() && whole.len() <= (MAX_DIMEN / UNIT).ilog10() as usize + 1 => {
                Num::exact(whole.iter().try_fold(0, |n, t| Some(n * 10 + digit(t)?))?)
            }
            None => return None,
        };
        let mag = match fraction {
            [f] if f.cs().is_some_and(|s| self.printed_fraction(s).is_some())
                || self.typed_shape(*f).is_some_and(|(class, ..)| class == crate::engine::tex::TextClass::DIGIT) =>
            {
                let all = Num::range(int.lo.saturating_mul(UNIT), int.hi.saturating_mul(UNIT).saturating_add(UNIT - 1));
                match f.cs().and_then(|f| Some((f, self.printed_fraction(f)?))) {
                    Some((f, (of, mag))) if Some(of) == typed.map(|t| t.0) => {
                        self.printed_left(Some(f), mag.meet(&all)?)?
                    }
                    _ => all,
                }
            }
            digits => {
                let digits: Vec<i64> = digits.iter().map(digit).collect::<Option<_>>()?;
                let f = round_decimals(&digits[..digits.len().min(MAX_FRACTION_DIGITS)]);
                Num::range(int.lo.saturating_mul(UNIT) + f, int.hi.saturating_mul(UNIT).saturating_add(f))
            }
        };
        Some(if negative { mag.neg() } else { mag })
    }

    fn printed_left(&self, f: Option<Sym>, mag: Num) -> Option<Num> {
        match f.and_then(|f| self.env.slot(f)).and_then(|b| b.value.num()) {
            Some((crate::engine::value::Quantity::Dimen, left)) => mag.meet(&left),
            _ => Some(mag),
        }
    }

    /// tex.web § 452
    fn scan_fraction(&mut self) -> ((i64, i64), Option<Sym>) {
        let (mut lo, mut hi) = (Vec::new(), Vec::new());
        let (mut sole, mut read) = (None, 0);
        let (mut lo_end, mut shifted, mut nines) = (false, false, false);
        while let Some(token) = self.next_x_token() {
            read += 1;
            if self.is_unknown(token) {
                sole = token.cs();
                let typed = token.cs().and_then(|sym| Some((self.typed_digits_of(sym)?, self.digit_width(sym)?)));
                match typed.filter(|(num, _)| num.lo >= 0 && !lo_end && !shifted) {
                    Some((num, width)) => {
                        let pad = |n: i64| -> Vec<i64> {
                            format!("{n:0>w$}", w = width as usize).bytes().map(|b| i64::from(b - b'0')).collect()
                        };
                        lo.extend(pad(num.lo));
                        hi.extend(pad(num.hi));
                    }
                    None => {
                        lo_end = true;
                        nines |= shifted;
                        shifted = true;
                        match crate::engine::env::text_len(&self.out.interner, &token) {
                            Some(len) if !nines => hi.extend(std::iter::repeat_n(9, len as usize)),
                            _ => nines = true,
                        }
                    }
                }
                continue;
            }
            let unknown = match token.tok {
                Tok::Chr(c, Catcode::Other) if crate::engine::tex::is_unknown_digit(c) => {
                    Some((i64::from(c == crate::engine::tex::UNKNOWN_NONZERO), 9))
                }
                _ => None,
            };
            match self.digit(token, DECIMAL).map(|d| (d, d)).or(unknown) {
                Some((least, most)) => {
                    nines |= shifted;
                    if !lo_end {
                        lo.push(least);
                    }
                    if !nines {
                        hi.push(most);
                    }
                }
                None => {
                    read -= 1;
                    if !self.is_spacer(token) {
                        self.unread(token);
                    }
                    break;
                }
            }
        }
        if nines {
            hi.resize(hi.len().max(MAX_FRACTION_DIGITS), 9);
        }
        lo.truncate(MAX_FRACTION_DIGITS);
        hi.truncate(MAX_FRACTION_DIGITS);
        ((round_decimals(&lo), round_decimals(&hi)), sole.filter(|_| read == 1))
    }

    fn digit_width(&self, sym: Sym) -> Option<u32> {
        if let Some((_, k, i, j)) = self.typed_slice(sym) {
            return (k != OPEN && j != OPEN).then(|| j - i);
        }
        let num = self.typed_digits_of(sym)?;
        (digit_count(num.lo) == digit_count(num.hi)).then(|| digit_count(num.lo))
    }

    fn digits_first(&self, token: Token) -> bool {
        let first = |t: &Token| match t.tok {
            Tok::Chr(c, Catcode::Other) => c.is_ascii_digit() || crate::engine::tex::is_unknown_digit(c),
            Tok::Cs(sym) if self.is_more_digits(sym) => false,
            Tok::Cs(sym) => sym == self.unknown_digits || self.typed_digits_of(sym).is_some_and(|num| num.lo >= 0),
            _ => false,
        };
        if first(&token) {
            return true;
        }
        let Some(binding) = token.cs().and_then(|sym| self.env.slot(sym)) else { return false };
        let members = binding.may.as_deref().unwrap_or(std::slice::from_ref(&binding.meaning));
        members.iter().all(|m| match m {
            Meaning::Macro(d) => {
                let rest = |t: &Token| first(t) || t.cs().is_some_and(|sym| self.is_unknown_digits(sym));
                d.parameter_text.items.is_empty()
                    && d.replacement_text.first().is_some_and(first)
                    && d.replacement_text.iter().all(rest)
            }
            _ => false,
        })
    }

    /// tex.web § 445
    fn unsigned_number(&mut self, unsigned: bool) {
        self.abs = unsigned.then(|| Num::range(0, MAX_INT));
        (self.abs_exact, self.abs_from, self.abs_whole) = (None, None, unsigned);
    }

    pub(crate) fn is_unknown(&mut self, token: Token) -> bool {
        let sym = token.cs().or_else(|| self.active_cs(token));
        let unknown = sym.is_some_and(|sym| {
            self.is_unknown_digits(sym)
                || self.is_unknown_name(sym)
                || matches!(self.env.meaning(sym), Meaning::Unknown)
        });
        self.approximated |= unknown;
        unknown
    }

    pub(crate) fn is_unknown_digits(&self, sym: Sym) -> bool {
        sym == self.unknown_digits
            || self.out.interner.own(sym) && (self.is_more_digits(sym) || self.name(sym).starts_with(TYPED_DIGITS))
    }

    pub(crate) fn typed_digits_of(&self, sym: Sym) -> Option<Num> {
        if !self.out.interner.own(sym) || !self.name(sym).starts_with(TYPED_DIGITS) {
            return None;
        }
        let (lo, hi) = self.name(sym)[TYPED_DIGITS.len()..].split(['#', '@']).next()?.split_once("..")?;
        let ty = Num::range(lo.parse().ok()?, hi.parse().ok()?);
        let Some((_, num)) = self.env.slot(sym).and_then(|b| b.value.num()) else { return Some(ty) };
        Some(num.meet(&ty).unwrap_or(ty))
    }

    pub(crate) fn typed_first_digits(&self, sym: Sym, num: Num) -> Vec<char> {
        let few = self.env.slot(sym).filter(|b| b.value.num().is_some_and(|(_, held)| held == num));
        match few.and_then(|b| b.value.member_nums()) {
            Some(members) => {
                let mut out: Vec<char> = members.into_iter().flat_map(first_digits).collect();
                out.sort_unstable();
                out.dedup();
                out
            }
            None => first_digits(num),
        }
    }

    /// tex.web § 392
    pub(crate) fn digits_all_begin(&self, t: Token, prefix: &[Tok]) -> bool {
        let (Some(digits), Some(sym)) = (prefix_digits(prefix).filter(|d| !d.is_empty()), t.cs()) else { return false };
        let Some(num) = self.typed_digits_of(sym).filter(|_| self.typed_slice(sym).is_none()) else { return false };
        let (k, d) = (digit_count(num.lo), digits.len() as u32);
        if num.lo < 0 || digit_count(num.hi) != k || k < d {
            return false;
        }
        let (Ok(p), r) = (digits.parse::<i64>(), 10i64.pow(k - d)) else { return false };
        p * r <= num.lo && num.hi < (p + 1) * r
    }

    /// tex.web § 392
    pub(crate) fn digits_after(&mut self, t: Token, prefix: &[Tok]) -> Option<Option<Vec<Token>>> {
        let digits = prefix_digits(prefix)?;
        let sym = t.cs()?;
        let num = self.typed_digits_of(sym)?;
        let d = digits.len() as u32;
        let (whole, k, i, j) = match self.typed_slice(sym) {
            Some((whole, k, i, j)) if k != OPEN && j != OPEN && j - i >= d => (whole, k, i, j),
            Some(_) => return None,
            None if num.lo >= 0 && digit_count(num.lo) == digit_count(num.hi) && digit_count(num.lo) >= d => {
                (sym, digit_count(num.lo), 0, digit_count(num.lo))
            }
            None => return None,
        };
        let (p, r) = (digits.parse::<i64>().ok()?, 10i64.pow(j - i - d));
        let Some(narrow) = num.meet(&Num::range(p * r, (p + 1) * r - 1)) else { return Some(None) };
        if whole == sym && !self.refine_value(sym, Value::from_num(crate::engine::value::Quantity::Int, narrow)) {
            return Some(None);
        }
        if i + d == j {
            return Some(Some(Vec::new()));
        }
        let whole_num = self.typed_digits_of(whole).unwrap_or(num);
        Some(Some(vec![self.slice_token(whole, whole_num, (k, i + d, j), t.span)]))
    }

    pub(crate) fn typed_slice(&self, sym: Sym) -> Option<(Sym, u32, u32, u32)> {
        let (k, i, j, whole) = slice_of(self.name(sym))?;
        Some((self.out.interner.lookup(&format!("{TYPED_DIGITS}{whole}"))?, k, i, j))
    }

    /// Typed digits for places `[i, j)`, named after `whole`, so a scan can join adjacent slices back to it.
    pub(crate) fn slice_token(&mut self, whole: Sym, num: Num, (k, i, j): (u32, u32, u32), span: Span) -> Token {
        let num = places(num, (k, i, j));
        // By name, since a replayed cache numbers names anew.
        let whole = self.name(whole).strip_prefix(TYPED_DIGITS).unwrap_or_default().to_string();
        let name = format!("{TYPED_DIGITS}{}..{}@{k}:{i}:{j}:{whole}", num.lo, num.hi);
        let sym = self.typed_name(&name, Value::interval(crate::engine::value::Quantity::Int, num));
        Token::new(Tok::Cs(sym), span)
    }

    /// One arm per sign and digit count up to `limits.digit_lengths`, one for all longer lengths. Several digits are a
    /// first place and slices of `whole`.
    pub(crate) fn digit_arms(&mut self, whole: Sym, num: Num, span: Span) -> Vec<(Num, Vec<Token>)> {
        let mut arms = Vec::new();
        if num.lo < 0 {
            let mut text = self.text_tokens("-", span);
            text.extend(self.digits_in(magnitude(num), span));
            arms.push((Num::range(num.lo, num.hi.min(0)), text));
        }
        if num.hi >= 0
            && num.lo <= 9
            && let Some(one) = Num::without_zero(num.lo.max(0), num.hi.min(9), num.excludes_zero())
        {
            arms.push((one, vec![self.slice_token(whole, one, (1, 0, 1), span)]));
        }
        let (mut k, hi) = (digit_count(num.lo.max(10)), digit_count(num.hi.max(0)));
        let apart = u32::from(self.limits.digit_lengths).max(2) - 1;
        while num.hi >= 10 && k <= hi {
            let top = if k + 1 - digit_count(num.lo.max(10)) >= apart { hi } else { k };
            let part = Num::range(num.lo.max(10i64.saturating_pow(k - 1)), num.hi.min(10i64.saturating_pow(top) - 1));
            let len = if top == k { k } else { OPEN };
            let text = vec![
                self.slice_token(whole, part, (len, 0, 1), span),
                self.slice_token(whole, part, (len, 1, len), span),
            ];
            arms.push((part, text));
            k = top + 1;
        }
        let most = self.scratch.split_digits.entry(whole).or_default();
        *most = arms.len().max(*most);
        arms
    }

    pub(crate) fn rest_arms(&mut self, whole: Sym, num: Num, i: u32, span: Span) -> Vec<(Num, Vec<Token>)> {
        let mut arms = Vec::new();
        for k in digit_count(num.lo).max(i + 1)..=digit_count(num.hi) {
            let part = Num::range(num.lo.max(10i64.saturating_pow(k - 1)), num.hi.min(10i64.saturating_pow(k) - 1));
            if part.lo > part.hi {
                continue;
            }
            let mut text = vec![self.slice_token(whole, part, (k, i, i + 1), span)];
            if k > i + 1 {
                text.push(self.slice_token(whole, part, (k, i + 1, k), span));
            }
            arms.push((part, text));
        }
        arms
    }

    pub(crate) fn digits_in(&mut self, num: Num, span: Span) -> Vec<Token> {
        self.digits_set(num, None, span)
    }

    pub(crate) fn digits_set(&mut self, num: Num, set: Option<Value>, span: Span) -> Vec<Token> {
        if num.lo == num.hi {
            return self.text_tokens(&num.lo.to_string(), span);
        }
        // One name per number, so that a test narrows only this one. Counted in TeX steps, so a replay names alike.
        self.mints += 1;
        let steps = self.out.tex_steps();
        let n = if self.digits_made.0 == steps { self.digits_made.1 + 1 } else { 0 };
        self.digits_made = (steps, n);
        // Line and steps since it survive an edit elsewhere.
        if steps < self.line_seq.2 {
            self.line_seq = (self.line_seq.0, self.line_seq.1 + 1, steps);
        }
        let (_, line, begun) = self.line_seq;
        self.digits_valued(num, set, &format!("{line}.{}.{n}", steps - begun), span)
    }

    /// Every read gives the same token, so a test against itself is decided ([`Machine::decide_numbers`]).
    pub(crate) fn digits_of(&mut self, num: Num, id: &str, span: Span) -> Vec<Token> {
        self.digits_valued(num, None, id, span)
    }

    fn typed_name(&mut self, name: &str, value: Value) -> Sym {
        let sym = self.intern(name);
        if self.env.slot(sym).is_none() {
            let mut binding =
                crate::engine::env::Binding::builtin(Meaning::Char(crate::engine::tex::UNKNOWN_CHAR, Catcode::Other));
            binding.value = value;
            self.env.constant(sym, binding);
        }
        sym
    }

    fn digits_valued(&mut self, num: Num, set: Option<Value>, id: &str, span: Span) -> Vec<Token> {
        let whole = Value::interval(crate::engine::value::Quantity::Int, num);
        let value = set.filter(|v| matches!(v, Value::OneOf(_))).unwrap_or(whole);
        let sym = self.typed_name(&format!("{TYPED_DIGITS}{}..{}#{id}", num.lo, num.hi), value);
        vec![Token::new(Tok::Cs(sym), span)]
    }

    pub(crate) fn exacts_read(&mut self, num: Num) -> Option<Value> {
        let exact = self.abs_exact.take()?;
        let set = exact.iter().map(|&n| Value::Int(n)).reduce(|a, b| a.join(&b, self.env.sets))?;
        set.num().is_some_and(|(_, held)| held == num).then_some(set)
    }

    /// The same register read again before a write gives the same token, so a test narrowing one read narrows both.
    pub(crate) fn register_digits(&mut self, reg: Sym, num: Num, span: Span) -> Vec<Token> {
        let set = self.exacts_read(num);
        let storage = self.storage(reg);
        let key = (storage, self.env.stamp_of(storage), num.lo, num.hi);
        if let Some(&sym) = self.scratch.read_digits.get(&key)
            && self.typed_digits_of(sym).is_some()
        {
            return vec![Token::new(Tok::Cs(sym), span)];
        }
        let tokens = self.digits_set(num, set, span);
        if let [Token { tok: Tok::Cs(sym), .. }] = tokens[..] {
            self.scratch.read_digits.insert(key, sym);
            self.scratch.digits_of_reg.insert(sym, (storage, key.1));
        }
        tokens
    }

    /// tex.web §§ 453-458
    fn scan_units(
        &mut self,
        mu: bool,
        inf: bool,
        integer: Option<i64>,
        fraction: i64,
        range: Option<Ranged>,
    ) -> (Option<Scaled>, u8) {
        let outer = self.ranged.take();
        let (value, order) = self.scan_unit_of(mu, inf, integer, fraction, range);
        let ranged = std::mem::replace(&mut self.ranged, outer);
        if value.is_none()
            && let Some(num) = ranged
        {
            self.abs = Some(num);
            self.abs_exact = None;
            self.abs_from = None;
            self.abs_whole = true;
        }
        (value, order)
    }

    /// tex.web § 460
    fn dimen_may_pass(&mut self, num: &Num) {
        if num.width() < MAX_DIMEN.unsigned_abs() {
            self.possible_tex_error("Dimension too large", self.read_at);
        }
    }

    /// tex.web § 448
    fn set_ranged(&mut self, range: Option<Ranged>, conv: impl Fn(i64, i64) -> Option<Scaled>) {
        // An end at the type's limit, in points or sp, means nothing is known there, so it is not reported as too
        // large.
        let known = |n: &i64| [MAX_INT, MAX_INT / UNIT].iter().all(|m| !(*m..=m + 1).contains(n));
        let over = |n: i64, f: i64| {
            n.checked_abs().filter(known).and_then(|n| conv(n, f)).is_some_and(|v| v.abs() >= DIMEN_LIMIT)
        };
        if let Some((r, (_, f), _)) = range
            && r.lo < r.hi
            && (over(r.lo, f) || over(r.hi, f))
        {
            self.possible_tex_error("Dimension too large", self.read_at);
        }
        self.ranged = range.and_then(|(r, (flo, fhi), paired)| {
            let at = |n: i64, f: i64| {
                let v = conv(n.checked_abs()?, f)?;
                let v = if v.abs() >= DIMEN_LIMIT { MAX_DIMEN } else { v };
                Some(if n < 0 { -v } else { v })
            };
            let (a, b) = if paired { (flo, fhi) } else { (fhi, flo) };
            let ends = [at(r.lo, flo)?, at(r.lo, a)?, at(r.hi, b)?, at(r.hi, fhi)?];
            Some(crate::engine::value::Num::range(*ends.iter().min()?, *ends.iter().max()?))
        });
    }

    fn scan_unit_of(
        &mut self,
        mu: bool,
        inf: bool,
        integer: Option<i64>,
        fraction: i64,
        range: Option<Ranged>,
    ) -> (Option<Scaled>, u8) {
        // tex.web § 458
        let lin = self
            .abs_lin
            .take()
            .filter(|(g, _)| fraction == 0 && range.is_some_and(|(r, f, p)| r == *g && f == (0, 0) && !p));
        if inf && self.scan_keyword("fil") {
            let mut order = 1;
            while self.scan_keyword("l") {
                // tex.web § 454
                if order == MAX_FIL_ORDER {
                    let text = "Illegal unit of measure (replaced by filll)".into();
                    self.diagnose(Code::IllegalUnit, self.read_at, text);
                }
                order = (order + 1).min(MAX_FIL_ORDER);
            }
            let value = integer.map(|n| attach_fraction(n, fraction));
            self.scan_optional_x_space();
            self.scratch.fil_order = order;
            return (value, order);
        }
        let engine = self.out.plugins.engine;
        if inf && (engine.has_luatex() || engine.has_ptex()) && self.scan_keyword("fi") {
            self.scan_optional_x_space();
            self.scratch.fil_order = 1;
            return (None, 1);
        }
        // tex.web § 455
        if let Some(t) = self.given_char().filter(|t| !t.is_space()) {
            self.look_again(t, true);
        } else if let Some(token) = self.next_non_blank_x_token() {
            match self.scan_internal(token) {
                Some((kind, unit)) => {
                    // tex.web § 455
                    self.mixed_glue(kind == RegKind::MuSkip, mu, token.span);
                    let unit = unit.and_then(|v| v.as_dimen());
                    let value = integer.zip(unit).map(|(n, v)| scale_unit(n, v, fraction));
                    if let Some(v) = unit {
                        self.set_ranged(range, |n, f| Some(scale_unit(n, v, f)));
                    }
                    let abs = self.abs.take().filter(|_| value.is_none() && kind == RegKind::Dimen);
                    // tex.web § 455
                    let unit_lin = self.abs_lin.take().filter(|(g, _)| fraction == 0 && abs == Some(*g));
                    self.abs_lin = unit_lin.zip(integer).and_then(|((g, l), n)| {
                        Some((Num::range(g.lo.checked_mul(n)?, g.hi.checked_mul(n)?), l.scale(n)?))
                    });
                    self.abs = abs.and_then(|num| {
                        let n = integer?;
                        let [lo, hi] = [num.lo, num.hi].map(|v| scale_unit(n, v, fraction));
                        if [num.lo, num.hi, lo, hi].iter().all(|v| v.abs() < DIMEN_LIMIT) {
                            return Some(Num::range(lo, hi));
                        }
                        self.dimen_may_pass(&num);
                        Some(Num::full(true))
                    });
                    self.abs_exact = None;
                    self.abs_from = None;
                    self.abs_whole = self.abs.is_some();
                    return (value, 0);
                }
                None => self.unread(token),
            }
        }
        if mu {
            // tex.web § 456
            if !self.scan_keyword("mu") && integer.is_some() {
                self.illegal_unit("mu");
            }
            let value = integer.map(|n| attach_fraction(n, fraction));
            self.set_ranged(range, |n, f| Some(attach_fraction(n, f)));
            self.scan_optional_x_space();
            return (value, 0);
        }
        // tex.web § 455
        let font_unit = if self.scan_keyword("em") {
            Some(6)
        } else if self.scan_keyword("ex") {
            Some(5)
        } else {
            None
        };
        // ptex-manual.pdf § 3.1
        let zenkaku = match font_unit {
            None if !self.out.plugins.engine.has_ptex() => None,
            None if self.scan_keyword("zw") => Some(6),
            None if self.scan_keyword("zh") => Some(5),
            _ => None,
        };
        if let Some(k) = font_unit.or(zenkaku) {
            let units = match zenkaku {
                Some(_) => self.japanese_unit(k),
                None => self.current_font_dimen_range(k),
            };
            let unit = units.filter(|u| u.lo == u.hi).map(|u| u.lo);
            // tex.web § 460
            let value = integer.zip(unit).map(|(n, v)| scale_unit(n, v, fraction));
            match (unit, units) {
                (Some(v), _) => self.set_ranged(range, |n, f| Some(scale_unit(n, v, f))),
                (None, Some(u)) if u.lo > -MAX_DIMEN && u.hi < MAX_DIMEN => {
                    let ends: Option<Vec<Num>> = [u.lo, u.hi]
                        .into_iter()
                        .map(|v| match integer {
                            Some(n) => Some(Num::exact(scale_unit(n, v, fraction))),
                            None => {
                                self.set_ranged(range, |n, f| Some(scale_unit(n, v, f)));
                                self.ranged
                            }
                        })
                        .collect();
                    // tex.web § 460
                    self.ranged = ends.map(|e| e[0].join(&e[1])).filter(|h| h.lo > -DIMEN_LIMIT && h.hi < DIMEN_LIMIT);
                }
                _ => {}
            }
            self.scan_optional_x_space();
            return (value, 0);
        }
        let engine = self.out.plugins.engine;
        let pixel = match engine {
            _ if engine.has_pdftex() => Some("pdfpxdimen"),
            _ if engine.has_luatex() => Some("pxdimen"),
            _ => None,
        };
        if let Some(pixel) = pixel.filter(|_| self.scan_keyword("px")) {
            let sym = self.intern(pixel);
            let unit = self.env.value(sym).as_dimen();
            self.scan_optional_x_space();
            let value = integer.zip(unit).map(|(n, v)| scale_unit(n, v, fraction));
            if let Some(v) = unit {
                self.set_ranged(range, |n, f| Some(scale_unit(n, v, f)));
            }
            return (value, 0);
        }
        let (mut integer, mut fraction) = (integer, fraction);
        let mut range = range;
        if self.scan_keyword("true") {
            let mag = self.prepare_mag();
            if mag != Some(MAG_UNITY) {
                range = None;
                integer = integer.zip(mag).map(|(n, mag)| {
                    let (q, r) = xn_over_d(n, MAG_UNITY, mag);
                    let f = (MAG_UNITY * fraction + UNIT * r) / mag;
                    fraction = f % UNIT;
                    q + f / UNIT
                });
            }
        }
        let pt = self.scan_keyword("pt");
        // tex.web § 458
        let mut others = crate::engine::value::UNITS
            .iter()
            .filter(|(u, _, _)| !matches!(*u, "pt" | "sp" | "mu") && (pixel.is_some() || !matches!(*u, "nd" | "nc")))
            .chain(if engine.has_ptex() { &QUARTERS[..] } else { &[] });
        let ratio = if pt { None } else { others.find(|(unit, _, _)| self.scan_keyword(unit)) };
        let value = if let Some(&(_, num, denom)) = ratio {
            let conv = |n: i64, fraction: i64| {
                let (q, r) = xn_over_d(n, num, denom);
                let f = (num * fraction + UNIT * r) / denom;
                Some(attach_fraction(q + f / UNIT, f % UNIT))
            };
            self.set_ranged(range, conv);
            integer.and_then(|n| conv(n, fraction))
        } else if !pt && self.scan_keyword("sp") {
            self.set_ranged(range, |n, _| Some(n));
            self.abs_lin = lin.zip(range).map(|((_, l), (r, ..))| (Num::range(r.lo, r.hi), l));
            integer
        } else {
            // tex.web § 459
            if !pt && integer.is_some() {
                self.illegal_unit("pt");
            }
            self.set_ranged(range, |n, f| Some(attach_fraction(n, f)));
            self.abs_lin = lin.zip(range).and_then(|((_, l), (r, ..))| {
                Some((Num::range(r.lo.checked_mul(UNIT)?, r.hi.checked_mul(UNIT)?), l.scale(UNIT)?))
            });
            integer.map(|n| attach_fraction(n, fraction))
        };
        self.scan_optional_x_space();
        (value, 0)
    }

    /// tex.web § 288
    pub(crate) fn prepare_mag(&mut self) -> Option<i64> {
        let (mag_sym, set_sym) = (self.intern_static("mag"), self.engine_sym(MAG_SET));
        let [mags, sets] = [mag_sym, set_sym].map(|sym| self.env.get(sym).and_then(|b| b.value.exact_ints()));
        let (mut used, mut errors, mut pairs) = (Exacts::new(), Vec::new(), 0);
        for (&mag, &set) in mags.iter().flatten().flat_map(|m| sets.iter().flatten().map(move |s| (m, s))) {
            let (is, error) = match set {
                0 if (1..=MAX_MAG).contains(&mag) => (mag, None),
                0 => (MAG_UNITY, Some(format!("Illegal magnification has been changed to 1000 ({mag})"))),
                _ if set == mag => (mag, None),
                _ => (set, Some(format!("Incompatible magnification ({mag}), the previous value {set} is retained"))),
            };
            pairs += 1;
            errors.extend(error);
            if !used.contains(&is) {
                used.push(is);
            }
        }
        let (span, certain) = (self.read_at, errors.len() == pairs);
        for error in &errors {
            match certain {
                true => self.tex_error(error, span),
                false => self.possible_tex_error(error, span),
            }
        }
        let used = (used.len() == 1).then_some(used);
        let mag = used.as_ref().map(|u| u[0]);
        for (sym, was) in [(mag_sym, mags), (set_sym, sets)] {
            if used.is_none() || was != used {
                self.env.set_value(sym, mag.map_or(Value::Unknown, Value::Int), true);
            }
        }
        mag
    }

    /// tex.web § 617
    pub(crate) fn ship_mag(&mut self, certain: bool) {
        let (mag, set) = (self.intern_static("mag"), self.engine_sym(MAG_SET));
        let [mags, sets] = [mag, set].map(|sym| self.env.get(sym).and_then(|b| b.value.exact_ints()));
        let lua = self.out.plugins.engine.has_luatex();
        let first = sets.as_deref() == Some(&[0]);
        if first && certain && !lua {
            self.prepare_mag();
        } else if mags != sets || sets.is_none() {
            self.env.set_value(set, Value::Unknown, true);
            if !first && !(lua && sets.is_none()) {
                self.env.set_value(mag, Value::Unknown, true);
            }
        }
    }

    /// tex.web § 408
    pub(crate) fn mixed_glue(&mut self, is_mu: bool, mu: bool, span: Span) {
        if is_mu != mu {
            self.diagnose(Code::IncompatibleGlue, span, "Incompatible glue units".into());
        }
    }

    /// tex.web § 448
    fn attach_sign(&mut self, value: Scaled, negative: bool) -> Scaled {
        if value.abs() < DIMEN_LIMIT {
            return if negative { -value } else { value };
        }
        self.diagnose(Code::DimensionTooLarge, self.read_at, "Dimension too large".into());
        if negative { -MAX_DIMEN } else { MAX_DIMEN }
    }

    fn is_attribute(&self, token: Token) -> bool {
        let meaning = self.name_of(token).map(|sym| self.env.meaning(sym));
        matches!(
            meaning,
            Some(
                Meaning::Register(RegKind::Attribute, _) | Meaning::Primitive(Primitive::Register(RegKind::Attribute))
            )
        )
    }

    /// tex.web § 461
    pub fn scan_glue_spec(&mut self, mu: bool) -> Option<GlueHull> {
        let (negative, token) = self.scan_signs()?;
        self.probe_scans(token, if mu { "muglue" } else { "glue" });
        self.scratch.own_glue = false;
        let sign = |num: Num| if negative { num.neg() } else { num };
        let width = match self.scan_internal(token) {
            Some((kind @ (RegKind::Skip | RegKind::MuSkip), value)) => {
                self.mixed_glue(kind == RegKind::MuSkip, mu, token.span);
                let hull = value.as_ref().and_then(GlueHull::of).unwrap_or_else(GlueHull::full);
                return Some(if negative { hull.neg() } else { hull });
            }
            Some((RegKind::Count, value)) if self.is_attribute(token) => {
                let sign = |n: i64| if negative { -n } else { n };
                value
                    .and_then(|v| v.as_int())
                    .map(sign)
                    .map(Num::exact)
                    .or_else(|| Some(Num::range(crate::engine::value::WORD_MIN, crate::engine::value::WORD_MAX)))
            }
            Some((RegKind::Count, value)) => {
                let integer = value.and_then(|v| v.as_int()).map(|n| if negative { -n } else { n });
                self.abs = self.abs.take().filter(|_| integer.is_none()).map(sign);
                let width = self.scan_dimen_with(mu, false, Some(integer)).0;
                width.map(Num::exact).or_else(|| self.abs.take())
            }
            Some((_, value)) => {
                self.mixed_glue(false, mu, token.span);
                match value.and_then(|v| v.as_dimen()) {
                    Some(v) => Some(Num::exact(if negative { -v } else { v })),
                    None => self.abs.take().map(sign),
                }
            }
            None => {
                self.unread(token);
                let width = self.scan_dimen_with(mu, false, None).0;
                width.map(Num::exact).or_else(|| self.abs.take()).map(sign)
            }
        };
        let mut hull = GlueHull::exact(&Glue::default());
        self.scratch.own_glue = true;
        hull.width = width.unwrap_or(Num::full(true));
        for (keyword, stretch) in [("plus", true), ("minus", false)] {
            if !self.scan_keyword(keyword) {
                continue;
            }
            let (amount, order) = self.scan_dimen_with(mu, true, None);
            let (amount, order) = match (amount, self.abs.take()) {
                (Some(a), _) => (Num::exact(a), Num::exact(order.into())),
                (None, Some(num)) => (num, Num::exact(order.into())),
                (None, None) => (Num::full(true), GlueHull::full().stretch_order),
            };
            if stretch {
                (hull.stretch, hull.stretch_order) = (amount, order);
            } else {
                (hull.shrink, hull.shrink_order) = (amount, order);
            }
        }
        Some(hull)
    }

    /// tex.web § 407
    pub fn scan_keyword(&mut self, keyword: &str) -> bool {
        let mut read: smallvec::SmallVec<[Token; 4]> = smallvec::SmallVec::new();
        let mut wanted = keyword.chars();
        let mut want = wanted.next();
        if let Some(letter) = want
            && let Some(t) = self.given_char()
            && !matches!(t.tok, Tok::Chr(c, cat) if cat == Catcode::Space || c == letter || c == letter.to_ascii_uppercase()
                || crate::engine::tex::is_unknown_char(c))
        {
            self.look_again(t, true);
            self.probe_scans(t, keyword);
            return false;
        }
        while let Some(letter) = want {
            let Some(token) = self.next_x_token() else {
                self.unread_all(&read);
                return false;
            };
            if read.is_empty() && !self.is_spacer(token) {
                self.probe_scans(token, keyword);
            }
            if self.one_of_members(token).is_some() && self.split_one_of(token) {
                self.unread_all(&read);
                read.clear();
                want = keyword.chars().next();
                wanted = keyword.chars();
                wanted.next();
                continue;
            }
            match token.tok {
                Tok::Chr(c, cat) if cat != Catcode::Active && (c == letter || c == letter.to_ascii_uppercase()) => {
                    read.push(token);
                    want = wanted.next();
                }
                _ if read.is_empty() && self.is_spacer(token) => {}
                _ => {
                    if let Some(sym) = token.cs().or_else(|| self.active_cs(token))
                        && self.may_expand(sym)
                        && !self.read_noexpanded(token)
                    {
                        self.undecided_scan();
                    } else if self.may_go_on(token, letter) {
                        self.keyword_in_doubt(token, keyword);
                    }
                    read.push(token);
                    self.unread_all(&read);
                    return false;
                }
            }
        }
        true
    }

    fn may_go_on(&mut self, t: Token, letter: char) -> bool {
        let goes_on = |m: &Self, class: &crate::analysis::machine::classes::TokenClass| {
            let spelled = |c: char| [Catcode::Letter, Catcode::Other].iter().any(|&cat| class.may_be(Tok::Chr(c, cat)));
            spelled(letter)
                || spelled(letter.to_ascii_uppercase())
                || class.cs.as_ref().is_none_or(|cs| cs.iter().any(|&sym| m.expandable(sym) || m.may_expand(sym)))
        };
        if self.known_text(t) {
            return false;
        }
        let class = self.token_class(t, true);
        goes_on(self, &class)
            || class.empty
                && self.peek().is_some_and(|next| self.is_spacer(next) || goes_on(self, &self.token_class(next, true)))
    }

    fn known_text(&self, t: Token) -> bool {
        match t.tok {
            Tok::Chr(c, _) => !crate::engine::tex::is_unknown_char(c),
            Tok::Cs(sym) if self.out.interner.own(sym) => {
                self.is_unknown_name(sym) && !matches!(self.env.meaning(sym), Meaning::Unknown)
            }
            _ => true,
        }
    }

    #[cold]
    fn keyword_in_doubt(&mut self, t: Token, keyword: &str) {
        self.approximated = true;
        self.undecided_scan();
        if self.scanning == 0 {
            let message = format!("unknown text may hold the keyword `{keyword}` here: assumed not to");
            self.in_doubt(t, &message);
        }
    }

    #[cold]
    fn in_doubt(&mut self, t: Token, message: &str) {
        self.approximated = true;
        self.undecided_scan();
        let gap = crate::analysis::facts::Severity::Assumption;
        self.note_gap_as(gap, Code::UndecidedKeyword, t.cs().unwrap_or(self.unknown), t.span, message.into());
    }
}

/// tex.web § 460: 2^30 or more reads as `\maxdimen`. The clamp is not monotone, so an interval that passes the limit
/// must also hold `\maxdimen`.
fn clamp_dimen(num: &Num) -> Num {
    if num.lo > -DIMEN_LIMIT && num.hi < DIMEN_LIMIT {
        return *num;
    }
    let (lo, hi) = (num.lo.max(-MAX_DIMEN), num.hi.min(MAX_DIMEN));
    if lo > hi { Num::exact(MAX_DIMEN) } else { Num::range(lo, hi).join(&Num::exact(MAX_DIMEN)) }
}

/// tex.web § 453
fn attach_fraction(integer: i64, fraction: i64) -> Scaled {
    if integer >= MAX_POINTS { DIMEN_LIMIT } else { integer * UNIT + fraction }
}

/// A `scan_expr` term in one unknown `x`: `x + c`, `round((x + c)/d)`, or that times `d`, with the interval of `x + c`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Form {
    None,
    Lin(Sym, i64),
    Quot(Sym, i64, i64, (i64, i64)),
    Rem(Sym, i64, i64, (i64, i64)),
}

impl Machine<'_> {
    fn as_now(&self, form: Form, value: Num) -> Num {
        let Form::Lin(x, c) = form else { return value };
        let now = self.typed_digits_of(x).or_else(|| self.env.slot(x).and_then(|b| b.value.num()).map(|(_, n)| n));
        match now {
            Some(n) if n.lo.saturating_add(c).max(value.lo) <= n.hi.saturating_add(c).min(value.hi) => {
                Num::range(n.lo.saturating_add(c).max(value.lo), n.hi.saturating_add(c).min(value.hi))
            }
            _ => value,
        }
    }
}

fn remainder(d: i64, (lo, hi): (i64, i64)) -> (i64, i64) {
    let a = d.abs();
    let h = a / 2;
    if a % 2 == 1 {
        return (-h, h);
    }
    (if hi >= h { -h } else { 1 - h }, if lo <= -h { h } else { h - 1 })
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum ExprOp {
    None,
    Add,
    Sub,
    Mult,
    Div,
    Scale,
}

/// tex.web § 108
const INFINITY: i64 = (1 << 31) - 1;

fn add_or_sub(x: i64, y: i64, max_answer: i64, negative: bool) -> Option<i64> {
    let y = if negative { -y } else { y };
    ((x >= 0 && y <= max_answer - x) || (x < 0 && y >= -max_answer - x)).then_some(x + y)
}

fn quotient(n: i64, d: i64) -> Option<i64> {
    if d == 0 {
        return None;
    }
    let negative = (n < 0) != (d < 0);
    let (n, d) = (n.abs(), d.abs());
    let mut a = n / d;
    if 2 * (n - a * d) >= d {
        a += 1;
    }
    Some(if negative { -a } else { a })
}

fn fract_ideal(x: i64, n: i64, d: i64) -> Option<i64> {
    if d == 0 {
        return None;
    }
    let negative = ((x < 0) != (n < 0)) != (d < 0);
    let (p, d) = ((i128::from(x) * i128::from(n)).abs(), i128::from(d).abs());
    let q = i64::try_from((2 * p + d) / (2 * d)).ok()?;
    Some(if negative { -q } else { q })
}

fn fract(x: i64, n: i64, d: i64, max_answer: i64) -> Option<i64> {
    let q = fract_ideal(x, n, d)?;
    (q.abs() <= max_answer).then_some(q)
}

/// tex.web § 239
fn normalize_glue(mut g: Glue) -> Glue {
    if g.stretch.amount == 0 {
        g.stretch.order = 0;
    }
    if g.shrink.amount == 0 {
        g.shrink.order = 0;
    }
    g
}

/// etex.ch `num_error`: an erring expression is 0. `err` is (may err, must err).
fn settle((num, may): (Option<Num>, bool), err: &mut (bool, bool)) -> Num {
    match num {
        None => {
            *err = (true, true);
            Num::exact(0)
        }
        Some(num) => {
            err.0 |= may;
            num
        }
    }
}

fn prefix_digits(prefix: &[Tok]) -> Option<String> {
    prefix
        .iter()
        .map(|d| match d {
            Tok::Chr(c, Catcode::Other) if c.is_ascii_digit() => Some(*c),
            _ => None,
        })
        .collect()
}

fn within(num: &Num) -> (i64, i64) {
    let most = num.lo.abs().max(num.hi.abs());
    (-most, most)
}

/// One abstract step of `scan_expr`: exact over all combinations while there are few (`Num::lift_points`), else on the
/// hulls (`Num::lift`, then [`settle`]). Errors are joined in once at the end.
#[allow(clippy::too_many_arguments)]
fn step(
    nums: &[&Num],
    points: &[Option<&[i64]>],
    members: usize,
    range: (i64, i64),
    wrap: bool,
    exact: impl Fn(&[i64]) -> Option<i64>,
    ideal: impl Fn(&[i64]) -> Option<i64>,
    err: &mut (bool, bool),
) -> (Num, Option<crate::engine::value::Exacts>) {
    if let Some(sets) = points.iter().copied().collect::<Option<smallvec::SmallVec<[&[i64]; 4]>>>()
        && let Some((mut out, any_err)) = Num::lift_points(&sets, members, &exact)
    {
        err.0 |= any_err;
        if out.len() <= members {
            out.sort_unstable();
            return (Num::range(out[0], out[out.len() - 1]), Some(out));
        }
    }
    (settle(Num::lift(nums, range, wrap, exact, ideal), err), None)
}

impl Machine<'_> {
    /// The token that goes on or ends an expression (etex.ch `scan_expr`), and whether unknown text before it may have
    /// held operators. Such text splits the run: it stays, is empty, or belongs to the expression.
    fn next_in_expr(&mut self, nested: bool) -> (Option<Token>, bool) {
        let (mut ran, mut open) = (None, false);
        let token = loop {
            let Some(t) = self.next_non_blank_x_token() else { break None };
            let named = self.name_of(t).is_some_and(|sym| matches!(self.env.meaning(sym), Meaning::Unknown));
            if self.plain_token(t) || self.read_noexpanded(t) || self.known_text(t) && !named {
                break Some(t);
            }
            if self.one_of_members(t).is_some() && self.split_one_of(t) {
                continue;
            }
            let class = self.token_class(t, true);
            let operator = |c: char| (nested || c != ')') && class.may_be(Tok::Chr(c, Catcode::Other));
            let names = |&sym: &Sym| self.may_expand(sym) || self.expandable(sym) || self.env.meaning(sym).is_relax();
            let goes_on = "+-*/)".chars().any(operator) || class.cs.as_ref().is_none_or(|cs| cs.iter().any(names));
            let sym = t.cs().or_else(|| self.active_cs(t)).unwrap_or(self.unknown);
            let mut arms = vec![(true, goes_on)];
            arms.extend(class.empty.then_some((false, false)));
            arms.extend(goes_on.then_some((false, true)));
            let full = self.typed_text_of(t).filter(|_| class.empty);
            let rest =
                full.map_or(t, |(class, _)| self.unknown_text(Unk::Class(class, true, self.text_len(t), &[]), t.span));
            let mut taken = None;
            let parted = arms.len() == 1
                || self.split(sym, t.span, arms.len(), |m, arm| {
                    taken = arms.get(arm).copied();
                    match taken {
                        Some((true, _)) if rest.tok != t.tok => m.narrow_pending(t, &[rest], false),
                        Some((false, false)) => m.narrow_pending(t, &[], false),
                        _ => {}
                    }
                    true
                });
            if !parted {
                self.in_doubt(t, "unknown text may continue an expression here: assumed to end it");
            }
            match taken.unwrap_or(arms[0]) {
                (true, more) => {
                    open |= more;
                    break Some(rest);
                }
                (false, more) => {
                    open |= more;
                    ran = more.then_some(t);
                }
            }
        };
        let ends =
            |t: Token| matches!(t.tok, Tok::Chr('+' | '-' | '*' | '/' | ')', Catcode::Other)) || self.is_relax(t);
        if let (Some(t), false) = (ran, token.is_none_or(ends)) {
            self.in_doubt(t, "unknown text may end inside an expression here: assumed not to continue an operand");
        }
        (token, open)
    }

    /// e-TeX's `scan_expr` (`\numexpr` and relatives). Overflow zeroes the whole expression with "Arithmetic overflow".
    /// A glue expression with an unknown operand is unknown. `site` is the command's token.
    pub(crate) fn scan_expr(&mut self, kind: RegKind, site: Span) -> Value {
        struct Frame {
            l: RegKind,
            s: ExprOp,
            r: ExprOp,
            e: Glue,
            t: Glue,
            n: i64,
            ea: Num,
            ta: Num,
            na: Num,
            ea_x: Option<crate::engine::value::Exacts>,
            ta_x: Option<crate::engine::value::Exacts>,
            na_x: Option<crate::engine::value::Exacts>,
            ef: Form,
            tf: Form,
            el: Option<Lin>,
            tl: Option<Lin>,
        }
        let level = |k: RegKind| match k {
            RegKind::Count => 0,
            RegKind::Dimen => 1,
            RegKind::Skip => 2,
            _ => 3,
        };
        let members = self.env.sets.values;
        let mut stack: Vec<Frame> = Vec::new();
        let mut l = kind;
        let mut arith = false;
        let mut err = (false, false);
        let mut unknown = false;
        let mut open = false;
        let zero = Glue::default();
        let (e, ea, ea_x, ef, el) = 'restart: loop {
            let (mut r, mut e, mut s, mut t, mut n) = (ExprOp::None, zero, ExprOp::None, zero, 0i64);
            let (mut ea, mut ta, mut na) = (Num::exact(0), Num::exact(0), Num::exact(0));
            let (mut ea_x, mut ta_x, mut na_x) =
                (Some(smallvec::smallvec![0i64]), Some(smallvec::smallvec![0i64]), Some(smallvec::smallvec![0i64]));
            let (mut ef, mut tf) = (Form::None, Form::None);
            let (mut el, mut tl): (Option<Lin>, Option<Lin>) = (None, None);
            'next: loop {
                let o_level = if s == ExprOp::None { l } else { RegKind::Count };
                let Some(token) = self.next_non_blank_x_token() else { break 'restart (e, ea, ea_x, Form::None, None) };
                if token.is_char('(') && token.is_cat(Catcode::Other) {
                    stack.push(Frame { l, s, r, e, t, n, ea, ta, na, ea_x, ta_x, na_x, ef, tf, el, tl });
                    l = o_level;
                    continue 'restart;
                }
                self.unread(token);
                (self.abs, self.abs_exact, self.abs_from) = (None, None, None);
                let f = match o_level {
                    RegKind::Count => self.scan_int().map(|v| Glue { width: v, ..zero }),
                    RegKind::Dimen => self.scan_dimension().map(|v| Glue { width: v, ..zero }),
                    k => {
                        let hull = self.scan_glue_spec(k != RegKind::Skip);
                        let glue = hull.as_ref().and_then(|g| g.glue());
                        if glue.is_none() {
                            self.abs = hull.map(|h| h.width);
                        }
                        glue
                    }
                };
                // A join's few exact values are kept for the set lift below.
                let mut fa_x = match &f {
                    Some(g) => Some(smallvec::smallvec![g.width]),
                    None => self.abs_exact.take(),
                };
                let mut fa = match &f {
                    Some(g) => Num::exact(g.width),
                    None => self.abs.take().unwrap_or_else(|| Num::range(WORD_MIN, WORD_MAX)),
                };
                let lin = self.scanned_form(f.map(|g| g.width), Some(fa));
                let mut fl = lin.filter(|_| matches!(o_level, RegKind::Count | RegKind::Dimen));

                let mut ff = match self.abs_from {
                    Some((sym, q, c))
                        if f.is_none()
                            && (o_level == RegKind::Count
                                || (o_level == RegKind::Dimen
                                    && q == crate::engine::value::Quantity::Dimen
                                    && self.reads_own(sym))) =>
                    {
                        Form::Lin(sym, c)
                    }
                    _ => Form::None,
                };
                (self.abs, self.abs_exact) = (None, None);
                let mut f = f.unwrap_or_else(|| {
                    unknown = true;
                    zero
                });
                'found: loop {
                    let (token, more) = self.next_in_expr(!stack.is_empty());
                    open |= more;
                    let mut o = match token {
                        Some(t) if t.is_char('+') && t.is_cat(Catcode::Other) => ExprOp::Add,
                        Some(t) if t.is_char('-') && t.is_cat(Catcode::Other) => ExprOp::Sub,
                        Some(t) if t.is_char('*') && t.is_cat(Catcode::Other) => ExprOp::Mult,
                        Some(t) if t.is_char('/') && t.is_cat(Catcode::Other) => ExprOp::Div,
                        other => {
                            if let Some(t) = other {
                                let relax = self.is_relax(t);
                                let close = t.is_char(')') && t.is_cat(Catcode::Other);
                                if stack.is_empty() {
                                    if !relax {
                                        self.unread(t);
                                    }
                                } else if !close {
                                    self.diagnose(
                                        Code::MissingParen,
                                        t.span,
                                        "missing ) inserted for expression".into(),
                                    );
                                    self.unread(t);
                                }
                            }
                            ExprOp::None
                        }
                    };
                    let lv = level(l);
                    let limit = if lv == 0 || s > ExprOp::Sub { INFINITY } else { MAX_DIMEN };
                    let out = |x: i64| x.abs() > limit;
                    if out(f.width) || (lv >= 2 && s <= ExprOp::Sub && (out(f.stretch.amount) || out(f.shrink.amount)))
                    {
                        arith = true;
                        f = zero;
                    }
                    (fa, fa_x) = step(
                        &[&fa],
                        &[fa_x.as_deref()],
                        members,
                        (-limit, limit),
                        false,
                        |v| (v[0].abs() <= limit).then_some(v[0]),
                        |v| Some(v[0]),
                        &mut err,
                    );
                    let mut num_error = |v: Option<i64>| {
                        v.unwrap_or_else(|| {
                            arith = true;
                            0
                        })
                    };
                    let each = |g: Glue, op: &mut dyn FnMut(i64) -> i64| Glue {
                        width: op(g.width),
                        stretch: Stretch { amount: op(g.stretch.amount), ..g.stretch },
                        shrink: Stretch { amount: op(g.shrink.amount), ..g.shrink },
                    };
                    let max = if lv == 0 { INFINITY } else { MAX_DIMEN };
                    match s {
                        ExprOp::None => {
                            t = if lv >= 2 && o != ExprOp::None { normalize_glue(f) } else { f };
                            tf = ff;
                            tl = fl;
                            ta = fa;
                            ta_x = fa_x.clone();
                        }
                        ExprOp::Mult if o == ExprOp::Div => {
                            n = f.width;
                            na = fa;
                            na_x = fa_x.clone();
                            o = ExprOp::Scale;
                        }
                        ExprOp::Mult => {
                            tf = match (tf, ff) {
                                (Form::Quot(x, c, d, y), _) if exact(&fa) == Some(d) => Form::Rem(x, c, d, y),
                                (_, Form::Quot(x, c, d, y)) if exact(&ta) == Some(d) => Form::Rem(x, c, d, y),
                                _ => Form::None,
                            };
                            tl = match (exact(&fa), exact(&ta)) {
                                (Some(k), _) => tl.and_then(|l| l.scale(k)),
                                (_, Some(k)) => fl.and_then(|l| l.scale(k)),
                                _ => None,
                            };
                            t = each(t, &mut |x| num_error(mult_and_add(x, f.width, 0, max)));
                            (ta, ta_x) = step(
                                &[&ta, &fa],
                                &[ta_x.as_deref(), fa_x.as_deref()],
                                members,
                                (-max, max),
                                false,
                                |v| mult_and_add(v[0], v[1], 0, max),
                                |v| v[0].checked_mul(v[1]),
                                &mut err,
                            );
                        }
                        ExprOp::Div => {
                            tf = match (tf, exact(&fa)) {
                                (Form::Lin(x, c), Some(d)) if d != 0 => Form::Quot(x, c, d, (ta.lo, ta.hi)),
                                _ => Form::None,
                            };
                            tl = exact(&fa).and_then(|d| tl?.divide(d));
                            t = each(t, &mut |x| num_error(quotient(x, f.width)));
                            (ta, ta_x) = step(
                                &[&ta, &fa],
                                &[ta_x.as_deref(), fa_x.as_deref()],
                                members,
                                within(&ta),
                                false,
                                |v| quotient(v[0], v[1]),
                                |v| quotient(v[0], v[1]),
                                &mut err,
                            );
                        }
                        ExprOp::Scale => {
                            tf = Form::None;
                            tl = exact(&na).zip(exact(&fa)).and_then(|(n, d)| tl?.scale(n)?.divide(d));
                            t = each(t, &mut |x| num_error(fract(x, n, f.width, max)));
                            (ta, ta_x) = step(
                                &[&ta, &na, &fa],
                                &[ta_x.as_deref(), na_x.as_deref(), fa_x.as_deref()],
                                members,
                                (-max, max),
                                false,
                                |v| fract(v[0], v[1], v[2], max),
                                |v| fract_ideal(v[0], v[1], v[2]),
                                &mut err,
                            );
                        }
                        ExprOp::Add | ExprOp::Sub => {}
                    }
                    if o > ExprOp::Sub {
                        s = o;
                    } else {
                        s = ExprOp::None;
                        let sub = r == ExprOp::Sub;
                        if r == ExprOp::None {
                            e = t;
                            ef = tf;
                            el = tl;
                            ea = ta;
                            ea_x = ta_x.clone();
                        } else {
                            let op = |a: i64, b: i64| if sub { a.checked_sub(b) } else { a.checked_add(b) };
                            el = el.zip(tl).and_then(|(a, b)| a.add(&b, if sub { -1 } else { 1 }));
                            let bound = match (ef, tf) {
                                (Form::Lin(x, c1), Form::Rem(z, c, d, y)) if sub && x == z => {
                                    let (lo, hi) = remainder(d, y);
                                    Some((c1 - c + lo, c1 - c + hi))
                                }
                                _ => None,
                            };
                            ef = match (ef, tf, exact(&ea), exact(&ta)) {
                                (Form::Lin(x, c), _, _, Some(k)) => op(c, k).map_or(Form::None, |c| Form::Lin(x, c)),
                                (_, Form::Lin(x, c), Some(k), _) if !sub => {
                                    op(c, k).map_or(Form::None, |c| Form::Lin(x, c))
                                }
                                _ => Form::None,
                            };
                            let max = if lv == 0 { INFINITY } else { MAX_DIMEN };
                            e.width = num_error(add_or_sub(e.width, t.width, max, sub));
                            (ea, ea_x) = step(
                                &[&ea, &ta],
                                &[ea_x.as_deref(), ta_x.as_deref()],
                                members,
                                (-max, max),
                                false,
                                |v| add_or_sub(v[0], v[1], max, sub),
                                |v| op(v[0], v[1]),
                                &mut err,
                            );
                            if let Some((lo, hi)) = bound
                                && !err.0
                                && lo.max(ea.lo) <= hi.min(ea.hi)
                            {
                                ea = Num::range(lo.max(ea.lo), hi.min(ea.hi));
                                if let Some(xs) = ea_x.as_mut() {
                                    xs.retain(|v| (lo..=hi).contains(v));
                                }
                            }
                            if lv >= 2 {
                                // e-TeX's quirk: a higher order replaces a lower one unnegated, even when subtracted.
                                for (x, y) in [(&mut e.stretch, t.stretch), (&mut e.shrink, t.shrink)] {
                                    if x.order == y.order {
                                        x.amount = num_error(add_or_sub(x.amount, y.amount, MAX_DIMEN, sub));
                                    } else if x.order < y.order && y.amount != 0 {
                                        *x = y;
                                    }
                                }
                                e = normalize_glue(e);
                            }
                        }
                        r = o;
                    }
                    if o != ExprOp::None {
                        continue 'next;
                    }
                    let Some(saved) = stack.pop() else { break 'restart (e, self.as_now(ef, ea), ea_x, ef, el) };
                    f = e;
                    fa = ea;
                    fa_x = ea_x;
                    ff = ef;
                    fl = el;
                    Frame { l, s, r, e, t, n, ea, ta, na, ea_x, ta_x, na_x, ef, tf, el, tl } = saved;
                    continue 'found;
                }
            }
        };
        if open {
            use crate::engine::value::{GlueHull, Quantity};
            self.approximated = true;
            self.abs_from = None;
            return match kind {
                RegKind::Count => Value::interval(Quantity::Int, Num::range(-INFINITY, INFINITY)),
                RegKind::Dimen => Value::interval(Quantity::Dimen, Num::full(true)),
                _ => GlueHull { width: Num::full(true), ..GlueHull::full() }.value(kind == RegKind::MuSkip),
            };
        }
        self.abs_from = match ef {
            Form::Lin(x, c) if kind == RegKind::Count => Some((x, crate::engine::value::Quantity::Int, c)),
            Form::Lin(x, c) if kind == RegKind::Dimen => Some((x, crate::engine::value::Quantity::Dimen, c)),
            _ => None,
        };
        if err.0 && !err.1 && unknown {
            self.possible_tex_error("Arithmetic overflow", site);
        }
        if (arith && !unknown) || err.1 {
            self.diagnose(Code::ArithmeticOverflow, self.read_at, "Arithmetic overflow".into());
        }
        let quantity = match kind {
            RegKind::Count => crate::engine::value::Quantity::Int,
            RegKind::Dimen => crate::engine::value::Quantity::Dimen,
            _ if unknown => {
                let hull = crate::engine::value::GlueHull {
                    width: clamp_dimen(&ea),
                    ..crate::engine::value::GlueHull::full()
                };
                return hull.value(kind == RegKind::MuSkip);
            }
            _ => {
                let e = if arith { zero } else { e };
                return if kind == RegKind::Skip { Value::Glue(e) } else { Value::MuGlue(e) };
            }
        };
        let zero = Value::from_num(quantity, Num::exact(0));
        if err.1 {
            return zero;
        }
        if let Some(l) = el.filter(|l| !arith && !err.0 && (ea_x.is_none() || l.value().is_some())) {
            return Value::with_form(quantity, ea, Some(l));
        }
        let value = match ea_x {
            Some(members) => members
                .into_iter()
                .map(|n| Value::from_num(quantity, Num::exact(n)))
                .reduce(|a, b| a.join(&b, self.env.sets))
                .unwrap_or(Value::Unknown),
            None => Value::from_num(quantity, ea),
        };
        if err.0 { value.join(&zero, self.env.sets) } else { value }
    }
}

pub(crate) fn unbounded_digits(num: Num) -> bool {
    let any = |lo: i64, hi: i64| lo <= 9 && hi >= 1_000_000_000;
    let positive = num.hi < 1 || any(num.lo.max(1), num.hi);
    let negative = num.lo >= 0 || any(num.hi.min(-1).saturating_neg(), num.lo.saturating_neg());
    num.lo < num.hi && positive && negative
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::value::{WORD_MAX, WORD_MIN, mult_and_add, wrap, x_over_n};

    const EDGES: [i64; 14] =
        [0, 1, -1, 7, -7, 1 << 15, 46341, 65536, MAX_DIMEN, -MAX_DIMEN, WORD_MAX, WORD_MIN, WORD_MIN + 1, 1 << 30];

    fn boxes() -> Vec<(Num, Vec<i64>)> {
        let mut out = Vec::new();
        for &c in &EDGES {
            for w in [0i64, 1, 3, 9] {
                let lo = (c - w).max(WORD_MIN);
                let hi = (c + w).min(WORD_MAX);
                out.push((Num::range(lo, hi), (lo..=hi).collect()));
            }
        }
        out
    }

    fn sound(args: &[&(Num, Vec<i64>)], got: &(Option<Num>, bool), exact: &dyn Fn(&[i64]) -> Option<i64>) {
        let mut combos = vec![Vec::new()];
        for (_, xs) in args {
            combos =
                combos.iter().flat_map(|c: &Vec<i64>| xs.iter().map(move |&x| [c.clone(), vec![x]].concat())).collect();
        }
        for c in combos {
            match exact(&c) {
                Some(v) => {
                    let num = got.0.as_ref().unwrap_or_else(|| panic!("{c:?} gives {v}, abstract says error"));
                    assert!(num.lo <= v && v <= num.hi, "{c:?} gives {v}, not in {num:?}");
                }
                None => assert!(got.1, "{c:?} errs, not flagged"),
            }
        }
    }

    #[test]
    fn lifted_arithmetic_covers_every_concrete_result() {
        let bs = boxes();
        for a in &bs {
            for b in &bs {
                let two = [a, b];
                let lift2 = |range,
                             wrap_: bool,
                             exact: &dyn Fn(&[i64]) -> Option<i64>,
                             ideal: &dyn Fn(&[i64]) -> Option<i64>| {
                    let got = Num::lift(&[&a.0, &b.0], range, wrap_, exact, ideal);
                    sound(&two, &got, exact);
                };
                lift2((WORD_MIN, WORD_MAX), true, &|v| Some(wrap(v[0] + v[1])), &|v| Some(v[0] + v[1]));
                for max in [MAX_INT, MAX_DIMEN] {
                    if [a, b].iter().all(|x| x.0.lo > WORD_MIN) {
                        lift2((-max, max), false, &|v| mult_and_add(v[0], v[1], 0, max), &|v| Some(v[0] * v[1]));
                    }
                    if [a, b].iter().all(|x| -max <= x.0.lo && x.0.hi <= max) {
                        lift2((-max, max), false, &|v| add_or_sub(v[0], v[1], max, true), &|v| Some(v[0] - v[1]));
                    }
                }
                if [a, b].iter().all(|x| x.0.lo > WORD_MIN) {
                    lift2((WORD_MIN, WORD_MAX), true, &|v| x_over_n(v[0], v[1]), &|v| (v[1] != 0).then(|| v[0] / v[1]));
                }
                lift2(within(&a.0), false, &|v| quotient(v[0], v[1]), &|v| quotient(v[0], v[1]));
            }
        }
        let few: Vec<_> = bs.iter().filter(|b| b.1.len() <= 3).step_by(2).collect();
        for a in &few {
            for b in &few {
                for d in &few {
                    let exact = |v: &[i64]| fract(v[0], v[1], v[2], MAX_DIMEN);
                    let got = Num::lift(&[&a.0, &b.0, &d.0], (-MAX_DIMEN, MAX_DIMEN), false, exact, |v| {
                        fract_ideal(v[0], v[1], v[2])
                    });
                    sound(&[a, b, d], &got, &exact);
                }
            }
        }
    }

    #[test]
    fn fract_and_quotient_round_ties_away_from_zero() {
        assert_eq!(quotient(7, 2), Some(4));
        assert_eq!(quotient(-7, 2), Some(-4));
        assert_eq!(quotient(5, -2), Some(-3));
        assert_eq!(quotient(1, 0), None);
        assert_eq!(fract(7, 11, 3, INFINITY), Some(26));
        assert_eq!(fract(INFINITY, 2, 2, INFINITY), Some(INFINITY));
        assert_eq!(fract(65536, 32768, 2, INFINITY), Some(1 << 30));
        assert_eq!(fract(1, -1, 2, INFINITY), Some(-1));
        assert_eq!(fract(INFINITY, 2, 1, INFINITY), None);
        assert_eq!(mult_and_add(-65536, 32768, 0, INFINITY), None);
        assert_eq!(mult_and_add(1, WORD_MIN, 0, INFINITY), Some(WORD_MIN));
        assert_eq!(x_over_n(WORD_MIN, -1), Some(WORD_MIN));
        assert_eq!(x_over_n(-7, 2), Some(-3));
    }
}
