//! Cross-references and author names typed by hand, which a label or bibliography
//! entry could supply. Also cleveref references to a label type with no format.

/// cleveref's call for `key`, `\Cref` where the word it replaces is capital.
pub fn cref_call(upper: bool, key: &str) -> String {
    format!("{}{{{key}}}", if upper { r"\Cref" } else { r"\cref" })
}

/// Whether `word` is `name`, or an abbreviation of it with a period.
pub fn names(name: &str, word: &str) -> bool {
    word == name || word.strip_suffix('.').is_some_and(|stem| stem.len() >= 2 && name.starts_with(stem))
}
