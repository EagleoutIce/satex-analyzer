//! Character codes, case changes and catcodes.

use super::*;
use crate::engine::tex::{ANY_CAT, Cats, UNKNOWN_ANY, char_of};

/// tex.web § 1288: the character `c` of case code `code` shifts to: itself for 0.
pub(crate) fn shifted_char(c: char, code: i64) -> char {
    char_of(code).filter(|s| *s != '\0').unwrap_or(c)
}

/// tex.web § 232: the highest category code.
const MAX_CATCODE: i64 = 15;

impl Machine<'_> {
    /// The code assigned in the table `name`, read as a ⟨number⟩ and as TeX stores it: one the table does not take is
    /// "Invalid code" and 0 (tex.web § 1232), also of a number known by its interval or few values.
    fn scan_code(&mut self, name: &str, (most, signed): (i64, bool), span: Span) -> Value {
        self.clear_abs();
        let read = match self.scan_number() {
            Some(n) => Some(self.valid_code(name, n, (most, signed), span)),
            None => {
                let least = if signed { value::WORD_MIN } else { 0 };
                self.limit_open(Num::range(least, most), "invalid-code", span, |read| match read {
                    Some(n) => format!("invalid code ({n}) for \\{name}, which takes at most {most}. 0 is used"),
                    None => format!("Invalid code for \\{name}"),
                })
            }
        };
        let code = read.map_or_else(|| self.scanned_abs(false), Value::Int);
        self.clear_abs();
        code
    }

    pub(super) fn assign_char_code(&mut self, table: CodeTable, span: Span) {
        self.clear_abs();
        let code = self.scan_named(Names::Char, span);
        // An interval of pTeX's codes is none of characters.
        let parts = self.take_index().filter(|_| crate::engine::source::encoding() != crate::text::Encoding::Euc);
        let abs = parts.as_deref().and_then(hull);
        let chars = self.scanned_chars(code, abs);
        self.read_equals();
        let value = self.scan_code(table.as_str(), self.code_limit(table), span);
        // Where the engine packs math codes, a TeX82 code is packed on the way in, which an interval does not follow.
        let value = match (table, &value) {
            (CodeTable::Math, Value::Int(n)) => {
                Value::Int(crate::engine::builtins::pack_math_code(*n, self.out.plugins.engine))
            }
            (CodeTable::Math, _) => Value::Unknown,
            (CodeTable::Delimiter, Value::Int(n)) if *n < 0 && self.out.plugins.engine.has_luatex() => {
                Value::Int(crate::engine::commands::split_delimiter(*n))
            }
            _ => value,
        };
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
            return self.write_code(table, character, value, global, span);
        }
        for character in chars {
            self.join_code(table, character, &value, global, span);
        }
    }

    /// `c`'s entry holds `value` from here.
    pub(crate) fn write_code(&mut self, table: CodeTable, c: char, value: Value, global: bool, span: Span) {
        let target = self.char_code_sym(table, c);
        self.env.set_value(target, value, global);
        self.record(Step::Assign, target, span);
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
    pub(crate) fn case_shifted(&mut self, table: CodeTable, t: Token) -> Token {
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

    pub(super) fn assign_catcode(&mut self, span: Span) {
        self.clear_abs();
        let id = self.scan_begin();
        let read = self.scan_number();
        // A number too wide to list pins no character down, however few the engine has: structural ones are
        // assumed not meant, the others are those its parts name.
        let wide = read.is_none() && Self::interval_chars(self.abs).is_none();
        let code = self.named_open(Names::Char, read, span);
        let parts = self.take_index();
        let abs = parts.as_deref().and_then(hull);
        let chars = self.scanned_chars(code, abs);
        self.read_equals();
        let code = self.scan_code("catcode", (MAX_CATCODE, false), span);
        let catcode = code.as_int().and_then(|n| Catcode::from_u8(n as u8));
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
        let cats: Cats = match (code.exact_ints(), code.num()) {
            (Some(codes), _) => codes.iter().fold(0, |m, k| m | 1 << k),
            (None, Some((_, n))) => (n.lo..=n.hi).fold(0, |m, k| m | 1 << k),
            _ => ANY_CAT,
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
                        let chars = if wide { self.without_structural(chars, span) } else { chars };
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
        // One `\lstinline` changes a hundred characters. What a package changes of an ordinary one for the document within
        // a group, the group's end undoes: no fact hangs on it. (A kept call's changes lie in a group of its own, so this
        // says the same where the call is replayed.)
        let ordinary =
            !matches!(ch, '\\' | '{' | '}' | '$' | '&' | '#' | '^' | '_' | '%' | '~' | ' ' | '\t' | '\r' | '\n');
        let undone = global.is_none() && self.env.group_level() > 0;
        if ordinary && undone && !self.out.project_file(span.file) && self.out.project_file(at.file) {
            return;
        }
        self.occurrence(OccKind::Catcode, ch.to_string(), Some((catcode as u8).to_string()), at);
    }
}
