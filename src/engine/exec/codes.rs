//! Character codes, case changes and catcodes.

use super::*;
use crate::engine::tex::{UNKNOWN_ANY, char_of};

/// tex.web § 1288: the character `c` of case code `code` shifts to: itself for 0.
fn shifted_char(c: char, code: i64) -> char {
    char_of(code).filter(|s| *s != '\0').unwrap_or(c)
}

/// tex.web § 232: the highest category code.
const MAX_CATCODE: i64 = 15;

impl Machine<'_> {
    /// A code known by its interval may be one the table `name` refuses (tex.web § 1232).
    fn may_be_no_code(&mut self, name: &str, code: Option<Num>, (most, signed): (i64, bool), span: Span) {
        if code.is_some_and(|n| n.lo < n.hi && n.is_bounded() && (n.hi > most || n.lo < 0 && !signed)) {
            self.possible_tex_error(&format!("Invalid code for \\{name}"), span);
        }
    }

    pub(super) fn assign_char_code(&mut self, table: CodeTable, span: Span) {
        self.clear_abs();
        let code = self.scan_named(Names::Char, span);
        let parts = self.take_index();
        let abs = parts.as_deref().and_then(hull);
        let chars = self.scanned_chars(code, abs);
        self.read_equals();
        self.clear_abs();
        let value = self.scan_number().map_or_else(|| self.scanned_abs(false), Value::Int);
        // tex.web § 1232: an out-of-range code is "Invalid code" and the engine
        // goes on with 0.
        let (most, signed) = self.code_limit(table);
        self.may_be_no_code(table.as_str(), value.num().map(|(_, n)| n), (most, signed), span);
        let value = match value {
            // A set or interval of codes stays one while every member is valid
            // and stored as read.
            Value::OneOf(_) | Value::Num { .. }
                if table == CodeTable::Math
                    || value.num().is_none_or(|(_, n)| n.hi > most || (n.lo < 0 && !signed)) =>
            {
                Value::Unknown
            }
            Value::Int(n) => Value::Int(self.valid_code(table.as_str(), n, (most, signed), span)),
            value => value,
        };
        // Where the engine packs math codes, a TeX82 code is packed on the way in.
        let value = match (table, &value) {
            (CodeTable::Math, Value::Int(n)) => {
                Value::Int(crate::engine::builtins::pack_math_code(*n, self.out.plugins.engine))
            }
            _ => value,
        };
        self.clear_abs();
        let global = self.take_global();
        let Some(chars) = chars else {
            // Any character in the intervals may be the one assigned. With no
            // interval, any character, and no entry is known.
            let (mut widened, mut reach) = (Vec::new(), Vec::new());
            for part in parts.iter().flatten() {
                match Self::interval_chars(Some(*part)) {
                    Some(chars) => widened.extend(chars),
                    None => reach.push(*part),
                }
            }
            for character in widened {
                self.join_code(table, character, &value, global, span);
            }
            match parts {
                Some(_) => reach.iter().for_each(|part| self.weaken_code_table(table, Some(part), &value, global)),
                None => self.weaken_code_table(table, None, &value, global),
            }
            let what = match parts.is_none() || !reach.is_empty() {
                true => "each entry it may name holds its old code or the new",
                false => "every code it may name is unknown",
            };
            return self.diagnose(
                Severity::Imprecision,
                "unknown-char-code",
                span,
                format!("\\{} of a character satex could not pin down: {what}", table.as_str()),
            );
        };
        // Any may be the one assigned, so each holds its old code or the new.
        if let [character] = chars[..] {
            let target = self.char_code_sym(table, character);
            self.env.set_value(target, value, global);
            return self.record(Step::Assign, target, span);
        }
        for character in chars {
            self.join_code(table, character, &value, global, span);
        }
    }

    /// An assignment that may have named `c`'s entry: it holds its old code or `value`.
    pub(crate) fn join_code(&mut self, table: CodeTable, c: char, value: &Value, global: bool, span: Span) {
        let target = self.char_code_sym(table, c);
        let joined = self.code_value(table, c).join(value, self.env.sets);
        self.env.set_value(target, joined, global);
        self.record(Step::Assign, target, span);
    }

    /// Every character a scanned interval covers, to widen each. `None` when
    /// too wide to name them.
    pub(super) fn interval_chars(abs: Option<crate::engine::value::Num>) -> Option<Vec<char>> {
        /// Wider than this, weakening the whole table costs less than widening each entry.
        const MOST: i64 = 4096;
        let num = abs?;
        let (lo, hi) = (num.lo.max(0), num.hi.min(i64::from(char::MAX as u32)));
        (hi - lo < MOST).then(|| (lo..=hi).filter_map(char_of).collect())
    }

    /// The characters a scanned number may name: the one it is, or the few its
    /// interval lists. `None` when too many to widen each.
    pub(super) fn scanned_chars(
        &self,
        scanned: Option<i64>,
        abs: Option<crate::engine::value::Num>,
    ) -> Option<Vec<char>> {
        let limit = usize::from(self.limits.value_set).max(1) as i64;
        let (lo, hi) = match scanned {
            Some(n) => (n, n),
            None => {
                let num = abs?;
                if num.hi.checked_sub(num.lo)? >= limit {
                    return None;
                }
                (num.lo, num.hi)
            }
        };
        Some((lo..=hi).filter_map(char_of).collect())
    }

    pub(crate) fn char_code_sym(&mut self, table: CodeTable, c: char) -> Sym {
        let t = table.as_str();
        self.intern_keyed((crate::engine::tex::KeyKind::Code, crate::engine::tex::StaticText(t), c.into()), |s| {
            *s = format!("{CODE}{t}{c}")
        })
    }

    /// The slot for every character of a table. Real entries are one
    /// character long, so `{CODE}any` is none of them.
    pub(super) fn any_code_sym(&mut self, table: CodeTable) -> Sym {
        let t = table.as_str();
        self.intern_keyed((crate::engine::tex::KeyKind::AnyCode, crate::engine::tex::StaticText(t), 0), |s| {
            *s = format!("{CODE}{t}{CODE}any")
        })
    }

    /// A write through an unpinned character number may reach any entry
    /// `index` spans (all for `None`): each holds its old code or `value`.
    pub(crate) fn weaken_code_table(&mut self, table: CodeTable, index: Option<&Num>, value: &Value, global: bool) {
        let any = self.any_code_sym(table);
        self.reach_family(any, index, value, global);
    }

    /// A character's initial code in the table's form. Math codes are packed
    /// where the engine packs them.
    pub(super) fn code_default(&self, table: CodeTable, c: char) -> i64 {
        let value = table.default_for(c);
        match table {
            CodeTable::Math => crate::engine::builtins::pack_math_code(value, self.out.plugins.engine),
            _ => value,
        }
    }

    /// What `c`'s entry holds: its code, one of a few, or unknown. Unpinned
    /// writes that may have named it add what they stored.
    pub(super) fn code_value(&mut self, table: CodeTable, c: char) -> Value {
        // Any character may have any code.
        if c == UNKNOWN_ANY {
            return Value::Unknown;
        }
        let sym = self.char_code_sym(table, c);
        // One read: `get` logs the value read too.
        let own = match self.env.get(sym).map(|b| b.value.clone()) {
            Some(own) => own,
            None => Value::Int(self.code_default(table, c)),
        };
        let any = self.any_code_sym(table);
        self.family_value(any, Some(i64::from(c as u32)), own)
    }

    /// [`Machine::char_code`], `None` where it is not one known code.
    pub(crate) fn char_code_known(&mut self, table: CodeTable, c: char) -> Option<i64> {
        self.code_value(table, c).as_int()
    }

    /// tex.web § 1288 (`case_shift`): each character with a non-zero
    /// `\lccode`/`\uccode` becomes that character, keeping its category.
    /// Control sequences pass through. The result goes back into the input.
    pub(super) fn case_shift(&mut self, table: CodeTable) {
        let body = self.read_general_text();
        let shifted: Vec<Token> = body.iter().map(|t| self.case_shifted(table, *t)).collect();
        self.push_tokens(Rc::from(shifted));
    }

    /// `t` as [`Machine::case_shift`] leaves it: of a token that stands for several texts, each text; unknown text
    /// becomes text of the class its characters may shift to.
    fn case_shifted(&mut self, table: CodeTable, t: Token) -> Token {
        let (c, cat) = match t.tok {
            Tok::Chr(c, cat) if !crate::engine::tex::is_unknown_char(c) => (c, cat),
            Tok::Cs(sym) if !self.out.interner.own(sym) => return t,
            _ => return self.unknown_shifted(table, t),
        };
        let value = self.code_value(table, c);
        let most = usize::from(self.limits.value_set);
        let codes = match value {
            Value::Int(code) => smallvec::smallvec![code],
            Value::Num { num, .. } if num.hi.saturating_sub(num.lo) < most as i64 => (num.lo..=num.hi).collect(),
            _ => value.exact_ints().filter(|v| v.len() <= most).unwrap_or_default(),
        };
        let token = |code: i64| Token::new(Tok::Chr(shifted_char(c, code), cat), t.span);
        // A code a join left one of a few: a path each where the category shapes the read.
        let mut taken = None;
        match codes[..] {
            [code] => token(code),
            [] if matches!(cat, Catcode::Letter | Catcode::Other) => self.unknown_text(Unk::Any, t.span),
            [] => Token::new(Tok::Chr(UNKNOWN_ANY, cat), t.span),
            _ if !matches!(cat, Catcode::Letter | Catcode::Other)
                && self.split(self.unknown, t.span, codes.len(), |_, arm| {
                    taken = Some(codes[arm]);
                    true
                }) =>
            {
                token(taken.unwrap_or(c as i64))
            }
            _ => {
                let texts = codes.iter().map(|&code| Rc::from([token(code)])).collect();
                self.one_of(texts, t.span)
            }
        }
    }

    fn unknown_shifted(&mut self, table: CodeTable, t: Token) -> Token {
        use crate::analysis::machine::explore::Nested;
        use crate::engine::tex::UNKNOWN_LETTER;
        const NUMBER: TextClass = TextClass(TextClass::NUMBER.0 | TextClass::SPACE.0);
        const PLAIN: TextClass = TextClass(TextClass::NUMBER.0 | TextClass::OTHER.0);
        let (class, one, len, cs) = match (t.tok, self.one_of_nested(t)) {
            (_, Nested::Open(open)) => {
                let each = |m: &mut Self, x: &Rc<[Token]>| x.iter().map(|x| m.case_shifted(table, *x)).collect();
                let texts = open.texts.iter().map(|x| each(self, x)).collect();
                return self.one_of(texts, t.span);
            }
            (_, Nested::Again | Nested::Deep) => (TextClass::ANY, false, None, Vec::new()),
            (Tok::Chr(_, Catcode::Other), _) => (TextClass::of(t.tok), true, Some(1), Vec::new()),
            (Tok::Chr(_, cat), _) => {
                let any = if cat == Catcode::Letter { UNKNOWN_LETTER } else { UNKNOWN_ANY };
                return Token::new(Tok::Chr(any, cat), t.span);
            }
            _ => match self.typed_shape(t) {
                Some((class, one, cs)) => (class, one, self.text_len(t), cs),
                None => return t,
            },
        };
        let stays = |c| self.char_code_known(table, c).is_some_and(|code| shifted_char(c, code) == c);
        // A number whose characters all stay is the same text. Other text is any of its categories, no longer itself.
        if NUMBER.contains(class) && "0123456789+-., ".chars().all(stays) {
            return t;
        }
        let kept = class.0 & !TextClass::HEX.0 | if class.meets(PLAIN) { PLAIN.0 } else { 0 };
        self.unknown_text(Unk::Class(TextClass(kept), one, len, &cs), t.span)
    }

    pub(super) fn assign_catcode(&mut self, span: Span) {
        self.clear_abs();
        let id = self.scan_begin();
        let code = self.scan_named(Names::Char, span);
        let parts = self.take_index();
        let abs = parts.as_deref().and_then(hull);
        let chars = self.scanned_chars(code, abs);
        self.read_equals();
        self.clear_abs();
        let cat = self.scan_number();
        let cat_abs = self.abs.take();
        // tex.web § 1232, as for the other codes ([`Machine::assign_char_code`])
        let cat = cat.map(|n| self.valid_code("catcode", n, (MAX_CATCODE, false), span));
        self.may_be_no_code("catcode", cat_abs, (MAX_CATCODE, false), span);
        self.abs_exact = None;
        let catcode = cat.and_then(|n| Catcode::from_u8(n as u8));
        let either = self.prefixes.either;
        let global = (self.take_global() || either).then_some(!either);
        // A cut dropped the operands: the skipped region's category changes are assumed put back.
        if (self.scan_end(id) || self.cutting()) && (chars.is_none() || catcode.is_none()) {
            return self.diagnose(
                Severity::Assumption,
                "region-catcodes",
                span,
                "a \\catcode in a skipped expansion lost its operands to the cut. Categories are assumed unchanged"
                    .into(),
            );
        }
        if chars.as_ref().is_some_and(Vec::is_empty) {
            return;
        }
        // The categories the value may be, one bit each.
        let cats: u16 = match (catcode, cat_abs) {
            (Some(c), _) => 1 << c as u8,
            (None, Some(n)) if n.lo <= MAX_CATCODE && n.hi >= 0 => {
                (n.lo.max(0)..=n.hi.min(MAX_CATCODE)).fold(0, |m, k| m | 1 << k)
            }
            _ => u16::MAX,
        };
        let (Some(ch), Some(catcode)) =
            (chars.as_deref().and_then(|c| (c.len() == 1 && c[0] != UNKNOWN_ANY).then(|| c[0])), catcode)
        else {
            // Each character named keeps its category or takes one of `cats`.
            let parts: Vec<Option<Num>> = match (&chars, parts) {
                (None, Some(parts)) => parts.into_iter().map(Some).collect(),
                _ => vec![abs],
            };
            let lone = parts.len() == 1;
            for part in parts {
                match chars.clone().or_else(|| Self::interval_chars(part)) {
                    // One character takes one of `cats`, each of several keeps
                    // its own or takes one.
                    Some(chars) => {
                        let one = lone && chars.len() == 1 && chars[0] != UNKNOWN_ANY;
                        for ch in chars {
                            let old = if one { 0 } else { self.catcodes.cats(ch) };
                            self.set_catcode_may(ch, old | cats, global);
                        }
                    }
                    None => self.set_catcodes_reach(part, cats, span),
                }
            }
            return self.diagnose(
                Severity::Imprecision,
                "unknown-catcode",
                span,
                "\\catcode of a character or with a value satex could not pin down. Each category it may name is its old one or the one assigned".into(),
            );
        };
        self.set_catcode(ch, catcode, global);
        // `\ExplSyntaxOn` changes catcodes from inside the kernel. The change
        // belongs to the file line that asked for it.
        let at = self.raised_at(span);
        self.occurrence(OccKind::Catcode, ch.to_string(), Some((catcode as u8).to_string()), at);
    }
}
