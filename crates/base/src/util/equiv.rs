//! When two texts count as the same. Every comparison picks from this one
//! ladder of levels, so no rule folds text by a private recipe.

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Exact,
    #[default]
    Glyphs,
    Case,
    Letters,
}

pub fn key(text: &str, level: Level) -> String {
    if level == Level::Exact {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    let fold = level >= Level::Case;
    for c in text.chars().flat_map(glyph).flat_map(|c| {
        let lower = fold.then(|| c.to_lowercase());
        lower.into_iter().flatten().chain((!fold).then_some(c))
    }) {
        if level == Level::Letters {
            if c.is_alphanumeric() {
                out.push(c);
            }
        } else if c.is_whitespace() {
            space = !out.is_empty();
        } else {
            if std::mem::take(&mut space) {
                out.push(' ');
            }
            out.push(c);
        }
    }
    out
}

fn glyph(c: char) -> impl Iterator<Item = char> {
    let s: &'static str = match c {
        'ﬀ' => "ff",
        'ﬁ' => "fi",
        'ﬂ' => "fl",
        'ﬃ' => "ffi",
        'ﬄ' => "ffl",
        'ﬅ' | 'ﬆ' => "st",
        '‘' | '’' => "'",
        '“' | '”' => "\"",
        '\u{a0}' | '\u{202f}' | '~' => " ",
        _ => "",
    };
    let one = s.is_empty().then_some(c);
    one.into_iter().chain(s.chars())
}

#[cfg(test)]
mod tests {
    use super::{Level, key};

    #[test]
    fn levels_nest() {
        let pairs = [
            ("TinyNet", "TinyNet"),
            ("e\u{fb03}cient", "efficient"),
            ("a  b", "a\u{a0}b"),
            ("TinyNet", "tinynet"),
            ("Tiny-Net", "tiny net"),
        ];
        let first = [Level::Exact, Level::Glyphs, Level::Glyphs, Level::Case, Level::Letters];
        let levels = [Level::Exact, Level::Glyphs, Level::Case, Level::Letters];
        for ((a, b), from) in pairs.iter().zip(first) {
            for l in levels {
                assert_eq!(key(a, l) == key(b, l), l >= from, "{a:?} {b:?} at {l:?}");
            }
        }
        assert_eq!(key("  x  ", Level::Glyphs), "x");
    }
}
