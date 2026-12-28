//! The concrete tokens an abstract token may stand for, read by the conditionals and scans.

use super::Machine;
use crate::engine::tex::{
    Catcode, TextClass, Tok, Token, UNKNOWN_DIGIT, UNKNOWN_HEX_LETTER, UNKNOWN_HEX_OTHER, UNKNOWN_LETTER, UNKNOWN_OTHER,
};
use crate::engine::tex::{Meaning, Sym};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TokenClass {
    pub chars: Vec<(u32, Catcode)>,
    pub text: TextClass,
    pub cs: Option<Vec<Sym>>,
    pub empty: bool,
    pub several: bool,
}

/// A control sequence gets code 256 (tex.web § 506), as XeTeX's `too_big_usv` is past every Unicode
/// one.
pub(crate) type Operand = (u32, u8);
pub(crate) const CONTROL_SEQUENCE: Operand = (0x11_0000, 16);

impl Default for TokenClass {
    fn default() -> Self {
        Self { chars: Vec::new(), text: TextClass::EMPTY, cs: Some(Vec::new()), empty: false, several: false }
    }
}

impl TokenClass {
    pub fn any() -> Self {
        Self { chars: Vec::new(), text: TextClass::ANY, cs: None, empty: true, several: true }
    }

    fn one(tok: Tok) -> Self {
        match tok {
            Tok::Chr(c, k) => Self { chars: vec![(c as u32, k)], ..Self::default() },
            Tok::Cs(sym) => Self { cs: Some(vec![sym]), ..Self::default() },
            _ => Self { cs: None, ..Self::default() },
        }
    }

    pub fn join(&mut self, other: Self) {
        for c in other.chars {
            if !self.chars.contains(&c) {
                self.chars.push(c);
            }
        }
        self.cs = match (self.cs.take(), other.cs) {
            (Some(mut a), Some(b)) => {
                a.extend(b.into_iter().filter(|s| !a.contains(s)).collect::<Vec<_>>());
                Some(a)
            }
            _ => None,
        };
        self.text = self.text.union(other.text);
        self.empty |= other.empty;
        self.several |= other.several;
    }

    pub(crate) fn of_text(class: TextClass, one: bool, cs: Vec<Sym>) -> Self {
        let cs = (!class.contains(TextClass::CS)).then_some(cs);
        Self { chars: Vec::new(), text: class, cs, empty: !one, several: true }
    }

    fn text_chars(class: TextClass) -> Vec<(u32, Catcode)> {
        let mut chars = Vec::new();
        let other = Catcode::Other;
        let (letter, any) = match class.hex() {
            true => (UNKNOWN_HEX_LETTER as u32, UNKNOWN_HEX_OTHER as u32),
            false => (UNKNOWN_LETTER as u32, UNKNOWN_OTHER as u32),
        };
        if class.meets(TextClass::DIGIT) {
            chars.push((UNKNOWN_DIGIT as u32, other));
        }
        if class.meets(TextClass::SIGN) {
            chars.extend("+-.,".chars().map(|c| (c as u32, other)));
        }
        if class.meets(TextClass::LETTER) {
            chars.push((letter, Catcode::Letter));
        }
        if class.meets(TextClass::OTHER) {
            let cats = [other, Catcode::Math, Catcode::Tab, Catcode::Sup, Catcode::Sub];
            chars.extend(cats.map(|k| (any, k)));
            chars.extend(cats.map(|k| (letter, k)));
        }
        if class.meets(TextClass::SPACE) {
            chars.push((' ' as u32, Catcode::Space));
        }
        if class.meets(TextClass::BRACE) {
            chars.extend([Catcode::Begin, Catcode::End].map(|k| (UNKNOWN_OTHER as u32, k)));
        }
        chars
    }

    pub fn may_brace(&self) -> bool {
        self.text.contains(TextClass::BRACE) || self.chars.iter().any(|c| matches!(c.1, Catcode::Begin | Catcode::End))
    }

    pub fn disjoint(&self, other: &Self) -> bool {
        let cs = match (&self.cs, &other.cs) {
            (Some(a), Some(b)) => a.iter().any(|s| b.contains(s)),
            (Some(x), None) | (None, Some(x)) => !x.is_empty(),
            (None, None) => true,
        };
        let chars = |c: &Self| c.chars.iter().chain(&Self::text_chars(c.text)).copied().collect::<Vec<_>>();
        let (xs, ys) = (chars(self), chars(other));
        let meet = |&(c, k): &(u32, Catcode)| {
            ys.iter().any(|&(d, l)| k == l && (c == d || crate::engine::tex::may_equal_unknown_char(c, d)))
        };
        !cs && !xs.iter().any(meet)
    }

    pub fn may_be(&self, tok: Tok) -> bool {
        match tok {
            Tok::Cs(sym) => self.cs.as_ref().is_none_or(|cs| cs.contains(&sym)),
            Tok::Chr(c, k) => {
                self.text.holds(tok)
                    || self.chars.iter().any(|&(d, l)| {
                        l == k && (d == c as u32 || crate::engine::tex::may_equal_unknown_char(d, c as u32))
                    })
            }
            _ => true,
        }
    }
}

fn compare(a: Operand, b: Operand, by_code: bool) -> (bool, bool) {
    if !by_code {
        return (a.1 == b.1, a.1 == b.1);
    }
    let special = |c: u32| char::from_u32(c).is_some_and(crate::engine::tex::is_unknown_char);
    let may = a.0 == b.0 || crate::engine::tex::may_equal_unknown_char(a.0, b.0);
    (may, a.0 == b.0 && !special(a.0))
}

pub(crate) fn decide(xs: &[Operand], ys: &[Operand], by_code: bool) -> Option<bool> {
    let (mut may, mut must) = (false, true);
    for &x in xs {
        for &y in ys {
            let (m, n) = compare(x, y, by_code);
            may |= m;
            must &= n;
        }
    }
    match (may, must) {
        (false, _) => Some(false),
        (true, true) => Some(true),
        _ => None,
    }
}

impl Machine<'_> {
    pub(crate) fn texts_differ(&self, x: &[Token], y: &[Token]) -> bool {
        let first = |text: &[Token]| {
            let mut class = TokenClass { empty: true, ..TokenClass::default() };
            for t in text {
                let c = self.token_class(*t, true);
                let more = c.empty;
                class.join(TokenClass { empty: false, ..c });
                if !more {
                    class.empty = false;
                    break;
                }
            }
            class
        };
        let (a, b) = (first(x), first(y));
        !(a.empty && b.empty) && a.disjoint(&b)
    }

    pub(crate) fn token_class(&self, t: Token, first: bool) -> TokenClass {
        let Tok::Cs(sym) = t.tok else { return TokenClass::one(t.tok) };
        let texts = match self.one_of_nested(t) {
            super::explore::Nested::Open(inner) => Some(inner),
            super::explore::Nested::Again | super::explore::Nested::Deep => return TokenClass::any(),
            super::explore::Nested::No => None,
        };
        if let Some(texts) = texts {
            let mut class = TokenClass::default();
            for text in &texts.texts {
                class.several |= text.len() > 1;
                if text.is_empty() {
                    class.empty = true;
                }
                let mut may_be_empty = true;
                for x in text.iter().filter(|x| x.tok != t.tok) {
                    let c = self.token_class(*x, first);
                    let more = c.empty;
                    class.join(TokenClass { empty: false, ..c });
                    if !more {
                        may_be_empty = false;
                        if first {
                            break;
                        }
                    }
                }
                class.empty |= may_be_empty;
            }
            return class;
        }
        if sym == self.unknown_digits || sym == self.unknown_more {
            let chars = vec![(crate::engine::tex::UNKNOWN_CHAR as u32, Catcode::Other)];
            let text = TextClass::DIGIT;
            return TokenClass { chars, text, cs: Some(Vec::new()), empty: sym == self.unknown_more, several: true };
        }
        if self.name(sym).starts_with(crate::engine::scan::TYPED_DIGITS) {
            let other = |c: char| (c as u32, Catcode::Other);
            // Only a slice starting at the first digit has a known first digit (no leading zero).
            let num = self.typed_digits_of(sym).filter(|_| self.typed_slice(sym).is_none_or(|(.., i, _)| i == 0));
            let place = self.typed_digits_of(sym).filter(|n| {
                0 <= n.lo && n.hi <= 9 && self.typed_slice(sym).is_none_or(|(_, _, i, j)| j.checked_sub(i) == Some(1))
            });
            let mut chars: Vec<(u32, Catcode)> = match (num, first) {
                _ if let Some(n) = place => self.typed_first_digits(sym, n).into_iter().map(other).collect(),
                (Some(num), true) => self.typed_first_digits(sym, num).into_iter().map(other).collect(),
                _ => ('0'..='9').map(other).collect(),
            };
            // Only a whole number that may be negative can start with `-`.
            if num.is_some_and(|n| n.lo < 0) {
                chars.push(other('-'));
            }
            let several = num.is_none_or(|n| n.lo < 0 || n.hi > 9);
            return TokenClass { chars, cs: Some(Vec::new()), empty: false, several, ..TokenClass::default() };
        }
        if let Some((class, one, cs)) = self.typed_shape(t) {
            return TokenClass::of_text(class, one, cs);
        }
        if self.is_unknown_marker(sym) {
            return TokenClass::any();
        }
        TokenClass::one(t.tok)
    }

    pub(crate) fn class_operands(&self, t: Token, noexpanded: bool) -> Option<Vec<Operand>> {
        let class = self.token_class(t, true);
        if class.empty {
            return None;
        }
        if !noexpanded && class.chars.iter().any(|c| c.1 == Catcode::Active) {
            return None;
        }
        let chars = class.chars.iter().chain(&TokenClass::text_chars(class.text)).copied().collect::<Vec<_>>();
        let mut out: Vec<Operand> = chars.iter().map(|&(c, k)| (c, k as u8)).collect();
        for sym in class.cs? {
            let operand = match self.env.meaning(sym) {
                Meaning::Char(c, k) => (c as u32, k as u8),
                Meaning::Unknown => return None,
                Meaning::Undefined if !noexpanded => return None,
                m if !noexpanded && self.expandable_meaning(&m) => return None,
                _ if self.is_unknown_marker(sym) => return None,
                _ => CONTROL_SEQUENCE,
            };
            if !out.contains(&operand) {
                out.push(operand);
            }
        }
        Some(out)
    }
}
