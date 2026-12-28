//! `satex/hyphenate`: where words may take a discretionary hyphen, by the run's patterns and codes.

use super::Facts;
use crate::engine::linebreak::Tables;

pub fn points(facts: &mut Facts, words: &[String]) -> Vec<Vec<u32>> {
    let tables = facts.patterns();
    let mins = facts.mins().unwrap_or((1, 1));
    words
        .iter()
        .map(|w| {
            let chars: Vec<char> = w.chars().collect();
            let mut out = Vec::new();
            let mut i = 0;
            while i < chars.len() {
                let start = i;
                let mut word = Vec::new();
                while let Some(&c) = chars.get(i) {
                    match facts.lower(c as u32) {
                        Some(0) => break,
                        l => word.push(l.map(|v| v as u32)),
                    }
                    i += 1;
                }
                i += usize::from(word.is_empty());
                out.extend(crate::engine::hyph::points(tables.as_ref(), &word, mins).map(|j| (start + j) as u32));
            }
            out
        })
        .collect()
}
