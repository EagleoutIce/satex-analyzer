//! TeX's hyphenation (tex.web §§ 919-965): `\patterns` and `\hyphenation` store
//! text per `\language`. A paragraph's end marks where each word may hyphenate.

use std::collections::HashMap;
use std::rc::Rc;

pub type Exceptions = HashMap<Vec<u32>, Vec<u8>>;

pub type HyphTables = (Rc<Patterns>, Exceptions);

pub struct Patterns {
    map: HashMap<Vec<u32>, Vec<u8>>,
    memo: std::cell::RefCell<HashMap<Vec<u32>, Rc<[u8]>>>,
    words: usize,
}

pub type Language = ([u16; 3], bool);

pub const MAX_HYPH_WORD: usize = 63;

pub const TRIE: &str = "hyph.trie";

impl Patterns {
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

pub fn hyf((p, e): &HyphTables, w: &[u32]) -> Vec<u8> {
    e.get(w).cloned().unwrap_or_else(|| p.gaps(w))
}

pub fn points(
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

pub fn parse_patterns(text: &str, words: usize) -> Patterns {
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
    let prefixes: Vec<Vec<u32>> = patterns.keys().flat_map(|p| (1..p.len()).map(|n| p[..n].to_vec())).collect();
    for p in prefixes {
        patterns.entry(p).or_default();
    }
    Patterns { map: patterns, memo: Default::default(), words }
}

pub fn parse_exceptions(text: &str) -> Exceptions {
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

fn apply(patterns: &Patterns, word: &[u32]) -> Vec<u8> {
    let mut w = vec![0];
    w.extend_from_slice(word);
    w.push(0);
    let mut hyf = vec![0u8; word.len() + 1];
    for s in 0..w.len() {
        for e in s + 1..=w.len() {
            let Some(values) = patterns.map.get(&w[s..e]) else { break };
            for (k, &v) in values.iter().enumerate() {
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

    fn codes(word: &str) -> Vec<u32> {
        word.chars().map(u32::from).collect()
    }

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
            let w = codes(word);
            assert_eq!(apply(&patterns, &w), every(&w), "{word}");
        }
        assert!(apply(&patterns, &codes("abcd")).iter().any(|&v| v > 0));
    }

    #[test]
    fn a_word_asked_for_again_gets_what_the_patterns_give() {
        let kept = parse_patterns(".ab1c a1b b2c3d 4cd 1d.", 2);
        for word in ["abcd", "dcba", "abcd", "cdcd", "dcba", "cdcd", "bcd"] {
            let w = codes(word);
            assert_eq!(kept.gaps(&w), apply(&kept, &w), "{word}");
        }
        assert_eq!(kept.memo.borrow().len(), 2);
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    #[test]
    fn no_hyphenation_pattern_is_too_broken() {
        const OWN: [&str; 8] = [".", "-", "0", "5", "9", "ab", " ", "^^"];
        for text in crate::util::broken(&OWN, 14, 10_000) {
            parse_patterns(&text, 1);
            parse_exceptions(&text);
        }
    }
}
