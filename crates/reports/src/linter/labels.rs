//! `\label`s whose number is not the one of the thing they stand at: none at all, or another counter's.

/// `a figure`, `an equation`.
pub fn with_article(noun: &str) -> String {
    format!("{} {noun}", if noun.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" })
}
