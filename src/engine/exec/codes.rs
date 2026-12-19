//! Character codes, case changes and catcodes.

use super::*;

impl Machine<'_> {
    pub(super) fn assign_char_code(&mut self, table: CodeTable, span: Span) {
        self.abs = None;
        self.abs_exact = None;
        let code = self.scan_number();
        let code = self.char_num(code, span);
        let parts = self.take_index();
        let abs = parts.as_deref().and_then(hull);
        let chars = self.scanned_chars(code, abs);
        self.read_equals();
        self.abs = None;
        self.abs_exact = None;
        let value = self.scan_number().map_or_else(|| self.scanned_abs(false), Value::Int);
        // tex.web § 1232: an out-of-range code is "Invalid code" and the engine
        // goes on with 0.
        let (most, signed) = self.code_limit(table);
        let value = match value {
            // A set or interval of codes stays one while every member is valid
            // and stored as read.
            Value::OneOf(_) | Value::Num { .. }
                if table == CodeTable::Math
                    || value.num().is_none_or(|(_, n)| n.hi > most || (n.lo < 0 && !signed)) =>
            {
                Value::Unknown
            }
            Value::Int(n) if n > most || (n < 0 && !signed) => {
                self.diagnose(
                    Severity::Warning,
                    "invalid-code",
                    span,
                    format!("invalid code ({n}) for \\{}, which takes at most {most}. 0 is used", table.as_str()),
                );
                Value::Int(0)
            }
            value => value,
        };
        // Where the engine packs math codes, a TeX82 code is packed on the way in.
        let value = match (table, &value) {
            (CodeTable::Math, Value::Int(n)) => {
                Value::Int(crate::engine::builtins::pack_math_code(*n, self.out.plugins.engine))
            }
            _ => value,
        };
        self.abs = None;
        self.abs_exact = None;
        let global = self.take_global();
        let Some(chars) = chars else {
            // Any character in the intervals may be the one assigned, each
            // interval apart. With no interval, any at all, and no entry is
            // known.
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
        /// Past this, widening per entry costs more than it keeps, and the whole
        /// table goes at once.
        const MOST: i64 = 4096;
        let num = abs?;
        let (lo, hi) = (num.lo.max(0), num.hi.min(i64::from(char::MAX as u32)));
        (hi - lo < MOST).then(|| (lo..=hi).filter_map(|n| u32::try_from(n).ok().and_then(char::from_u32)).collect())
    }

    /// The characters a scanned number may name: the one it is, or the few its
    /// interval lists. `None` when too many to widen each.
    pub(super) fn scanned_chars(
        &self,
        scanned: Option<i64>,
        abs: Option<crate::engine::value::Num>,
    ) -> Option<Vec<char>> {
        let limit = usize::from(self.limits.value_set).max(1) as i64;
        let members: Vec<i64> = match scanned {
            Some(n) => vec![n],
            None => {
                let num = abs?;
                let width = num.hi.checked_sub(num.lo)?;
                if width >= limit {
                    return None;
                }
                (num.lo..=num.hi).collect()
            }
        };
        (members.len() as i64 <= limit)
            .then(|| members.iter().filter_map(|n| u32::try_from(*n).ok().and_then(char::from_u32)).collect())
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
        let shift =
            |c: char, code: i64| u32::try_from(code).ok().and_then(char::from_u32).filter(|s| *s != '\0').unwrap_or(c);
        let mut shifted = Vec::with_capacity(body.len());
        for t in body.iter() {
            let Tok::Chr(c, cat) = t.tok else {
                shifted.push(*t);
                continue;
            };
            let value = self.code_value(table, c);
            let most = usize::from(self.limits.value_set);
            let codes = match value {
                Value::Int(code) => smallvec::smallvec![code],
                Value::Num { num, .. } if num.hi.saturating_sub(num.lo) < most as i64 => (num.lo..=num.hi).collect(),
                _ => value.exact_ints().filter(|v| v.len() <= most).unwrap_or_default(),
            };
            let token = |code: i64| Token::new(Tok::Chr(shift(c, code), cat), t.span);
            // A code a join left one of a few: a path for each where the
            // category shapes what reads it, else one of the characters.
            let mut taken = None;
            shifted.push(match codes[..] {
                [code] => token(code),
                [] if matches!(cat, Catcode::Letter | Catcode::Other) => self.unknown_text(Unk::Any, t.span),
                [] => Token::new(Tok::Chr(crate::engine::tex::UNKNOWN_ANY, cat), t.span),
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
            });
        }
        self.push_tokens(Rc::from(shifted));
    }

    /// tex.web § 434 `scan_char_num`: a character code past the engine's
    /// last is "Bad character code" and reads as 0.
    pub(crate) fn char_num(&mut self, code: Option<i64>, span: Span) -> Option<i64> {
        let most = if self.out.plugins.engine.has_unicode_math() { 0x10_ffff } else { 255 };
        match code {
            Some(c) if !(0..=most).contains(&c) => {
                self.diagnose(Severity::Warning, "invalid-code", span, format!("Bad character code ({c})"));
                Some(0)
            }
            code => code,
        }
    }

    pub(super) fn assign_catcode(&mut self, span: Span) {
        self.abs = None;
        self.abs_exact = None;
        let id = self.scan_begin();
        let code = self.scan_number();
        let code = self.char_num(code, span);
        let parts = self.take_index();
        let abs = parts.as_deref().and_then(hull);
        let chars = self.scanned_chars(code, abs);
        self.read_equals();
        self.abs = None;
        self.abs_exact = None;
        let cat = self.scan_number();
        let cat_abs = self.abs.take();
        // tex.web § 1232, as for the other codes ([`Machine::assign_char_code`])
        let cat = cat.map(|n| match (0..=15).contains(&n) {
            true => n,
            false => {
                let text = format!("invalid code ({n}) for \\catcode, which takes at most 15. 0 is used");
                self.diagnose(Severity::Warning, "invalid-code", span, text);
                0
            }
        });
        self.abs_exact = None;
        let catcode = cat.and_then(|n| Catcode::from_u8(n as u8));
        // A cut dropped the text the operands stood in: the assignment is the
        // skipped region's, whose category changes are assumed put back.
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
            (None, Some(n)) if n.lo <= 15 && n.hi >= 0 => (n.lo.max(0)..=n.hi.min(15)).fold(0, |m, k| m | 1 << k),
            _ => u16::MAX,
        };
        let (Some(ch), Some(catcode)) = (chars.as_ref().filter(|c| c.len() == 1).map(|c| c[0]), catcode) else {
            // Each character it may name keeps its category or takes one of
            // `cats`, each interval of them apart.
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
                        let one = lone && chars.len() == 1;
                        for ch in chars {
                            let old = if one { 0 } else { self.catcodes.cats(ch) };
                            self.set_catcode_may(ch, old | cats);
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
        self.set_catcode(ch, catcode);
        // `\ExplSyntaxOn` changes catcodes from inside the kernel. The change
        // belongs to the file line that asked for it.
        let at = self.raised_at(span);
        self.occurrence(OccKind::Catcode, ch.to_string(), Some((catcode as u8).to_string()), at);
    }
}
