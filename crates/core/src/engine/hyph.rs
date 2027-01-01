//! TeX's hyphenation (tex.web §§ 919-965).

use crate::analysis::facts::LineEnd;
use crate::analysis::machine::Machine;
use crate::engine::builtins::{CodeTable, Cond, Primitive};
use crate::engine::tex::{Catcode, Meaning, RegKind, Tok, Token};
use crate::engine::value::{Num, Value};
pub use satex_tex::engine::hyph::*;
use std::rc::Rc;

impl Machine<'_> {
    /// tex.web § 891, tex.web § 960
    pub(crate) fn build_trie(&mut self, built: Value) {
        if self.no_format() && !self.out.plugins.engine.has_luatex() && self.engine_value(TRIE) != Value::Int(1) {
            self.set_engine(TRIE, built, true);
        }
    }

    /// tex.web §§ 934, 960
    pub(crate) fn store_hyphenation(&mut self, patterns: bool, text: Vec<Token>) {
        let key = self.hyph_language().map(|l| format!("{}.{l}", if patterns { "patterns" } else { "hyphenation" }));
        let mut out = match key.as_deref().map(|k| (self.engine_value(k), self.engine_value_set(k))) {
            Some((Value::Chars(t), _)) => Some(format!("{t} ")),
            None | Some((Value::Unknown, true)) => None,
            _ => Some(" ".to_string()),
        };
        // tex.web §§ 935, 960: both expand what they read, as the active bytes of the converters of hyph-utf8.
        let text = self.expand_tokens(Rc::from(text));
        let engine = self.out.plugins.engine;
        for t in text {
            let c = match t.tok {
                Tok::Chr(_, Catcode::Space) => Some(' '),
                Tok::Chr(c, _) if crate::engine::tex::is_unknown_char(c) => None,
                Tok::Chr(c, Catcode::Letter | Catcode::Other)
                    if c == '.' && patterns || c == '-' && !patterns || c.is_ascii_digit() && patterns =>
                {
                    Some(c)
                }
                Tok::Chr(c, Catcode::Letter | Catcode::Other) => match self.char_code_known(CodeTable::Lower, c) {
                    // tex.web § 937
                    Some(0) if !patterns && !engine.has_luatex() => {
                        self.mode_error(t.span, "Not a letter".into());
                        continue;
                    }
                    lc => lc
                        .filter(|&lc| lc > 0 && (lc < 128 || patterns || engine.has_unicode_math()))
                        .and_then(crate::engine::tex::char_of)
                        .filter(|&c| !crate::engine::tex::reserved(c)),
                },
                _ => None,
            };
            match (&mut out, c) {
                (Some(out), Some(c)) => out.push(c),
                _ => out = None,
            }
            let reads = |sym| !matches!(self.env.meaning(sym), Meaning::Register(RegKind::Char, _));
            if t.is_cat(Catcode::Active) || t.cs().is_some_and(reads) {
                out = None;
                break;
            }
        }
        match key {
            Some(key) => self.set_engine(&key, out.map_or(Value::Unknown, |t| Value::Chars(t.into())), true),
            None => self.set_engine("hyph.lost", Value::Unknown, true),
        }
    }

    /// tex.web § 934
    fn hyph_language(&mut self) -> Option<i64> {
        let sym = self.intern("language");
        let most = if self.out.plugins.engine.has_luatex() { 16383 } else { 255 };
        match self.env.value(sym) {
            Value::Unknown if self.env.get(sym).is_some() => None,
            v => Some(v.as_int().filter(|l| (1..=most).contains(l)).unwrap_or(0)),
        }
    }

    pub(crate) fn hyph_state(&mut self) -> Option<Language> {
        let lang = self.hyph_language()? as u16;
        let [left, right] = self.hyphen_mins().map(|m| (m.lo == m.hi).then_some(m.lo as u16));
        let capitals = self.out.plugins.engine.has_luatex() && self.int_parameter("uchyph")? > 0;
        Some(([lang, left?, right?], capitals))
    }

    /// tex.web § 1034, tex.web § 1376
    pub(crate) fn word_language(&mut self) {
        let (lang, all) = (self.hyph_language(), self.out.plugins.engine.has_luatex().then(|| self.hyph_state()));
        let Some((first, was)) =
            (self.natural.peek().as_ref()).and_then(|n| n.para.language.map(|l| (l, n.para.spoken)))
        else {
            return;
        };
        let was = was.unwrap_or(first);
        let same = all.map_or(lang == Some(i64::from(was.0[0])), |all| all == Some(was));
        if same {
            return;
        }
        // LuaTeX keeps the language in each character.
        let now = self.hyph_state().filter(|_| all.is_none());
        if let Some(n) = self.natural.as_mut() {
            (n.para.language, n.para.spoken) = (now.and(n.para.language), now);
        }
        if let Some(now) = now {
            self.record_item(Some(crate::engine::linebreak::Kp::Lang(now)));
        }
    }

    /// tex.web § 891
    pub(crate) fn mark_hyphens(&mut self, one_line: bool, language: Option<Language>) {
        let set = self.out.facts.text.at.len() as u32;
        let from = std::mem::replace(&mut self.out.facts.text.hyphenated, set) as usize;
        if one_line {
            return;
        }
        let text = &self.out.facts.text;
        let mut tail: Vec<char> = text.chars.chars().rev().take(text.at.len().saturating_sub(from)).collect();
        tail.reverse();
        let chars: Vec<(char, bool)> = (tail.into_iter().zip(text.at.iter_from(from)))
            .map(|(c, s)| (c, s.modes.within(crate::engine::mode::Modes::RESTRICTED_HORIZONTAL)))
            .collect();
        if chars.is_empty() {
            return;
        }
        let [left, right] = language.map_or([1; 2], |l| [l.0[1], l.0[2]].map(usize::from));
        let tables = language.and_then(|l| self.hyph_tables(l));
        let arms = std::mem::take(&mut self.out.facts.text.arms);
        let mut marks = Vec::new();
        let mut codes = crate::fixed::HashMap::<char, Option<i64>>::default();
        let mut i = 0;
        while i < chars.len() {
            let mut word = Vec::new();
            let start = i;
            while let Some(&(c, false)) = chars.get(i) {
                match *codes.entry(c).or_insert_with(|| self.char_code_known(CodeTable::Lower, c)) {
                    Some(0) => break,
                    lc => word.push(lc.map(|v| v as u32)),
                }
                i += 1;
            }
            if word.is_empty() {
                i += 1;
                continue;
            }
            let of = |j: usize| {
                let i = (from + start + j) as u32;
                let at = arms.partition_point(|a| a.0 < i);
                arms[at..].iter().take_while(move |a| a.0 == i)
            };
            let mut ons = (0..word.len()).flat_map(of).map(|a| a.1);
            let one = ons.next();
            if ons.any(|on| Some(on) != one) {
                word.fill(None);
            }
            let first = marks.len();
            // tex.web § 509
            let mut by: Vec<u32> = (0..word.len()).flat_map(of).map(|a| a.2).chain([0]).collect();
            if let Some(on) = one {
                let name = self.out.graph.vertex(on).map(|v| v.name);
                let case = name.is_some_and(|n| self.env.meaning(n).prim() == Some(Primitive::If(Cond::Case)));
                by.push(if case { u32::MAX } else { 1 });
            }
            by.sort_unstable();
            by.dedup();
            for arm in by {
                let kept: Vec<usize> = (0..word.len())
                    .filter(|&j| word[j].is_none() || of(j).next().is_none() || of(j).any(|a| a.2 == arm))
                    .collect();
                let word: Vec<Option<u32>> = kept.iter().map(|&j| word[j]).collect();
                marks.extend(points(tables.as_ref(), &word, (left, right)).map(|k| (from + start + kept[k]) as u32));
            }
            marks[first..].sort_unstable();
        }
        marks.dedup();
        // tex.web § 903
        let text = &mut *self.out.facts.text;
        let lines = &text.lines[text.lines.partition_point(|l| l.0 as usize <= from)..];
        if lines.last().is_some_and(|l| l.0 as usize == text.at.len()) && lines.iter().all(|l| l.1 != LineEnd::Unknown)
        {
            let passed = marks.iter().filter(|m| !lines.contains(&(**m, LineEnd::Hyphen)));
            text.passed.extend(passed.collect::<Vec<_>>());
        }
        text.arms = arms;
        text.hyphens.extend(marks);
    }

    /// tex.web § 1091
    fn hyphen_mins(&mut self) -> [Num; 2] {
        ["lefthyphenmin", "righthyphenmin"].map(|name| {
            let sym = self.intern(name);
            let known = self.int_parameter(name).map(Num::exact);
            let num = known.or_else(|| Some(self.env.num(sym)?.1)).unwrap_or(Num::range(1, 63));
            Num::range(num.lo.clamp(1, 63), num.hi.clamp(1, 63))
        })
    }

    pub(crate) fn hyph_tables(&mut self, language: Language) -> Option<HyphTables> {
        let lang = (!self.engine_value_set("hyph.lost")).then_some(i64::from(language.0[0]))?;
        Some((self.parsed_patterns(lang)?, self.exceptions(lang)?))
    }

    fn parsed_patterns(&mut self, lang: i64) -> Option<Rc<Patterns>> {
        let text = self.hyph_text(&format!("patterns.{lang}"))?;
        if let Some((t, p)) = &self.hyph_cache
            && Rc::ptr_eq(t, &text)
        {
            return Some(p.clone());
        }
        let patterns = Rc::new(parse_patterns(&text, self.cfg.limits.hyph_words));
        self.hyph_cache = Some((text, patterns.clone()));
        Some(patterns)
    }

    fn exceptions(&mut self, lang: i64) -> Option<Exceptions> {
        Some(parse_exceptions(&self.hyph_text(&format!("hyphenation.{lang}"))?))
    }

    pub(crate) fn engine_value(&mut self, key: &str) -> Value {
        let sym = self.engine_sym(key);
        self.env.value(sym)
    }

    pub(crate) fn engine_value_set(&mut self, key: &str) -> bool {
        let sym = self.engine_sym(key);
        self.env.get(sym).is_some()
    }

    fn hyph_text(&mut self, key: &str) -> Option<Rc<str>> {
        match self.engine_value(key) {
            Value::Chars(t) => Some(t),
            Value::Unknown if self.engine_value_set(key) => None,
            _ => Some("".into()),
        }
    }
}
