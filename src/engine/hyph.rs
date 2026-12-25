//! TeX's hyphenation (tex.web §§ 919-965): `\patterns` and `\hyphenation` store
//! text per `\language`. A paragraph's end marks where each word may hyphenate.

use crate::analysis::facts::LineEnd;
use crate::analysis::machine::Machine;
use crate::engine::builtins::{CodeTable, Cond, Primitive};
use crate::engine::tex::{Catcode, Meaning, RegKind, Tok, Token};
use crate::engine::value::{Num, Value};
use std::collections::HashMap;
use std::rc::Rc;

/// Words by their letters, each with one value per gap: `\hyphenation`'s exceptions.
pub(crate) type Exceptions = HashMap<Vec<u32>, Vec<u8>>;

/// A language's patterns and exceptions.
pub(crate) type HyphTables = (Rc<Patterns>, Exceptions);

/// Patterns by letters, one value per gap (§ 923), plus their prefixes with none.
pub(crate) struct Patterns {
    map: HashMap<Vec<u32>, Vec<u8>>,
    /// Gap values of words seen before, since a paragraph's words recur. At most
    /// `words` (`limits.hyph_words`).
    memo: std::cell::RefCell<HashMap<Vec<u32>, Rc<[u8]>>>,
    words: usize,
}

/// What a paragraph's words are hyphenated by: `\language` and both `\hyphenmin` (tex.web § 1091), and in LuaTeX
/// whether `\uchyph` lets a word with a capital hyphenate.
pub(crate) type Language = ([u16; 3], bool);

/// tex.web §§ 898, 1091: the letters of a word that are hyphenated, and so the most either `\hyphenmin` asks.
pub(crate) const MAX_HYPH_WORD: usize = 63;
/// The engine value that is 1 once the patterns are packed ([`Machine::build_trie`]).
pub(crate) const TRIE: &str = "hyph.trie";

impl Patterns {
    /// § 923 of `word`, from the memo where it holds it.
    fn gaps(&self, word: &[u32]) -> Vec<u8> {
        if let Some(gaps) = self.memo.borrow().get(word) {
            return gaps.to_vec();
        }
        let gaps = apply(self, word);
        let mut memo = self.memo.borrow_mut();
        if memo.len() < self.words {
            memo.insert(word.to_vec(), Rc::from(gaps.as_slice()));
        }
        gaps
    }

    #[cfg(test)]
    fn get(&self, letters: &[u32]) -> Option<&Vec<u8>> {
        self.map.get(letters)
    }
}

impl Machine<'_> {
    /// tex.web § 891: the first second pass of a paragraph packs the patterns, and no more are taken (§ 960). `built` is
    /// [`Value::Unknown`] where the pass may have been needed. LuaTeX keeps no such trie.
    pub(crate) fn build_trie(&mut self, built: Value) {
        if self.no_format() && !self.out.plugins.engine.has_luatex() && self.engine_value(TRIE) != Value::Int(1) {
            self.set_engine(TRIE, built, true);
        }
    }

    /// `\patterns` or `\hyphenation` (§§ 934, 960) appends its lowercased text to the
    /// current language's. Text that is not plain characters makes it unknown, and TeX still checks the rest.
    pub(crate) fn store_hyphenation(&mut self, patterns: bool, text: Vec<Token>) {
        let key = self.hyph_language().map(|l| format!("{}.{l}", if patterns { "patterns" } else { "hyphenation" }));
        // `None` once the list is not known
        let mut out = match key.as_deref().map(|k| (self.engine_value(k), self.engine_value_set(k))) {
            Some((Value::Chars(t), _)) => Some(format!("{t} ")),
            None | Some((Value::Unknown, true)) => None,
            _ => Some(" ".to_string()),
        };
        // § 935 expands it. Patterns are characters already.
        let text = if patterns { text } else { self.expand_tokens(Rc::from(text)) };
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
                    // § 937: skipped. LuaTeX takes any character.
                    Some(0) if !patterns && !engine.has_luatex() => {
                        self.mode_error(t.span, "Not a letter".into());
                        continue;
                    }
                    // A byte past ASCII is a place in the font's encoding, not the letter the text shows.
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
            // What a command left standing reads after it is not known.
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

    /// `\language` as § 934 reads it: 0 outside 1..255 (LuaTeX: 1..16383), `None` if unknown.
    fn hyph_language(&mut self) -> Option<i64> {
        let sym = self.intern("language");
        let most = if self.out.plugins.engine.has_luatex() { 16383 } else { 255 };
        match self.env.value(sym) {
            Value::Unknown if self.env.get(sym).is_some() => None,
            v => Some(v.as_int().filter(|l| (1..=most).contains(l)).unwrap_or(0)),
        }
    }

    /// What a paragraph that began here is hyphenated by.
    pub(crate) fn hyph_state(&mut self) -> Option<Language> {
        let lang = self.hyph_language()? as u16;
        let [left, right] = self.hyphen_mins().map(|m| (m.lo == m.hi).then_some(m.lo as u16));
        let capitals = self.out.plugins.engine.has_luatex() && self.int_parameter("uchyph")? > 0;
        Some(([lang, left?, right?], capitals))
    }

    /// A word of a paragraph begins. tex.web § 1034 `fix_language` puts a node before it where `\language` is another
    /// than the last word's, and the breaker reads the nodes, not the parameters (§ 1376). LuaTeX's characters
    /// carry all of it (manual, "Languages").
    pub(crate) fn word_language(&mut self) {
        // Read in any case: a kept effect sets its words again in another paragraph.
        let (lang, all) = (self.hyph_language(), self.out.plugins.engine.has_luatex().then(|| self.hyph_state()));
        let Some(was) = self.natural.peek().as_ref().and_then(|n| n.para.language) else { return };
        let same = all.map_or(lang == Some(i64::from(was.0[0])), |all| all == Some(was));
        if let (false, Some(n)) = (same, self.natural.as_mut()) {
            n.para.language = None;
        }
    }

    /// A paragraph ends (§ 891): marks the hyphenation points of its words in
    /// [`crate::analysis::facts::Text::hyphens`], unless it is one line. Unknown text marks every gap.
    /// Where the lines are known, the points the breaker did not take go to [`crate::analysis::facts::Text::passed`].
    pub(crate) fn mark_hyphens(&mut self, one_line: bool, language: Option<Language>) {
        let set = self.out.facts.text.at.len() as u32;
        let from = std::mem::replace(&mut self.out.facts.text.hyphenated, set) as usize;
        if one_line {
            return;
        }
        // The paragraph's characters, read from the end: the text before it may be long.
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
        // No command runs in between, so each character's code is read once.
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
            // Arms of an undecided conditional each make a word of their own with the
            // letters around. Letters under two conditionals make too many words: every gap.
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
            // Both arms of a test, and of an `\ifcase` each that sets a letter here and one that sets none (tex.web § 509).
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
        // Lines the breaker set (§ 903): the points it did not take set no hyphen.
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

    /// § 1091 `norm_min`: `\lefthyphenmin` and `\righthyphenmin`, each the interval it lies in.
    fn hyphen_mins(&mut self) -> [Num; 2] {
        ["lefthyphenmin", "righthyphenmin"].map(|name| {
            let sym = self.intern(name);
            let known = self.int_parameter(name).map(Num::exact);
            let num = known.or_else(|| Some(self.env.num(sym)?.1)).unwrap_or(Num::range(1, 63));
            Num::range(num.lo.clamp(1, 63), num.hi.clamp(1, 63))
        })
    }

    /// The language's patterns and exceptions, `None` if unknown.
    pub(crate) fn hyph_tables(&mut self, language: Language) -> Option<HyphTables> {
        let lang = (!self.engine_value_set("hyph.lost")).then_some(i64::from(language.0[0]))?;
        Some((self.parsed_patterns(lang)?, self.exceptions(lang)?))
    }

    /// The language's patterns, parsed once per stored text.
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

    /// The language's `\hyphenation` words, each with its marked gaps.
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

    /// A stored text, empty if never set, `None` if unknown.
    fn hyph_text(&mut self, key: &str) -> Option<Rc<str>> {
        match self.engine_value(key) {
            Value::Chars(t) => Some(t),
            Value::Unknown if self.engine_value_set(key) => None,
            _ => Some("".into()),
        }
    }
}

/// The gap values of a lowercased word (§ 923, § 931).
pub(crate) fn hyf((p, e): &HyphTables, w: &[u32]) -> Vec<u8> {
    e.get(w).cloned().unwrap_or_else(|| p.gaps(w))
}

/// Where a word of lowercased letters (`None` unknown) may hyphenate: gap `j` lies after
/// letter `j` (§ 923), from `left` to `n - right` (§ 902). Unknown tables or letters: every gap.
pub(crate) fn points(
    tables: Option<&HyphTables>,
    word: &[Option<u32>],
    (left, right): (usize, usize),
) -> impl Iterator<Item = usize> {
    let n = word.len();
    let hyf = match (tables, word.iter().copied().collect::<Option<Vec<u32>>>()) {
        _ if n < left + right => Vec::new(),
        (Some(t), Some(w)) => hyf(t, &w),
        _ => vec![1u8; n + 1],
    };
    let gaps = if hyf.is_empty() { &[][..] } else { &hyf[left..=n - right] };
    (left..).zip(gaps.to_vec()).filter(|(_, h)| h % 2 == 1).map(|(j, _)| j)
}

/// Parses `\patterns` text: letters (`.` is the word's edge) and the gap values between.
/// `words` bounds the memo of [`Patterns`].
pub(crate) fn parse_patterns(text: &str, words: usize) -> Patterns {
    let mut patterns = HashMap::new();
    for word in text.split(' ') {
        let (mut letters, mut values) = (Vec::new(), vec![0u8]);
        for c in word.chars() {
            match c.to_digit(10) {
                Some(d) => *values.last_mut().unwrap() = d as u8,
                None => {
                    letters.push(if c == '.' { 0 } else { c as u32 });
                    values.push(0);
                }
            }
        }
        if !letters.is_empty() {
            patterns.insert(letters, values);
        }
    }
    // Prefixes with no values, so [`apply`] can stop a scan where no pattern goes on (§ 923).
    let prefixes: Vec<Vec<u32>> = patterns.keys().flat_map(|p| (1..p.len()).map(|n| p[..n].to_vec())).collect();
    for p in prefixes {
        patterns.entry(p).or_default();
    }
    Patterns { map: patterns, memo: Default::default(), words }
}

/// Parses `\hyphenation` text: letters, with gap value 1 at each `-`.
pub(crate) fn parse_exceptions(text: &str) -> Exceptions {
    let mut out = HashMap::new();
    for word in text.split(' ') {
        let (mut letters, mut gaps) = (Vec::new(), vec![0u8]);
        for c in word.chars() {
            if c == '-' {
                *gaps.last_mut().unwrap() = 1;
            } else {
                letters.push(c as u32);
                gaps.push(0);
            }
        }
        if !letters.is_empty() {
            out.insert(letters, gaps);
        }
    }
    out
}

/// § 923: every pattern matching inside `.word.` raises the gaps it covers.
fn apply(patterns: &Patterns, word: &[u32]) -> Vec<u8> {
    let mut w = vec![0];
    w.extend_from_slice(word);
    w.push(0);
    let mut hyf = vec![0u8; word.len() + 1];
    for s in 0..w.len() {
        for e in s + 1..=w.len() {
            let Some(values) = patterns.map.get(&w[s..e]) else { break };
            for (k, &v) in values.iter().enumerate() {
                // Gap before `w[s+k]` is after word letter `s+k-1`.
                if let Some(g) = (s + k).checked_sub(1).and_then(|j| hyf.get_mut(j)) {
                    *g = (*g).max(v);
                }
            }
        }
    }
    hyf
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Intuition: a scan stops once no pattern goes on, yet still finds every match, as TeX's
    /// trie walk does. Pins [`apply`] against trying every substring.
    #[test]
    fn stopping_where_no_pattern_goes_on_finds_every_match() {
        let patterns = parse_patterns(".ab1c a1b b2c3d 4cd 1d. ab2cde x1y", 0);
        let every = |word: &[u32]| {
            let w: Vec<u32> = [0].iter().chain(word).chain(&[0]).copied().collect();
            let mut hyf = vec![0u8; word.len() + 1];
            for s in 0..w.len() {
                for e in s + 1..=w.len() {
                    for (k, &v) in patterns.get(&w[s..e]).into_iter().flatten().enumerate() {
                        if let Some(g) = (s + k).checked_sub(1).and_then(|j| hyf.get_mut(j)) {
                            *g = (*g).max(v);
                        }
                    }
                }
            }
            hyf
        };
        for word in ["abcd", "abcde", "dcba", "abab", "cdcd", "xyab", "a", "bcdbcd"] {
            let w: Vec<u32> = word.chars().map(|c| c as u32).collect();
            assert_eq!(apply(&patterns, &w), every(&w), "{word}");
        }
        assert!(apply(&patterns, &[97, 98, 99, 100]).iter().any(|&v| v > 0));
    }

    /// Intuition: the memo caches a function of the patterns, so a word asked again, before and
    /// after the memo fills, gets the same gaps. Pins [`Patterns::gaps`].
    #[test]
    fn a_word_asked_for_again_gets_what_the_patterns_give() {
        let kept = parse_patterns(".ab1c a1b b2c3d 4cd 1d.", 2);
        for word in ["abcd", "dcba", "abcd", "cdcd", "dcba", "cdcd", "bcd"] {
            let w: Vec<u32> = word.chars().map(|c| c as u32).collect();
            assert_eq!(kept.gaps(&w), apply(&kept, &w), "{word}");
        }
        assert_eq!(kept.memo.borrow().len(), 2);
    }
}
