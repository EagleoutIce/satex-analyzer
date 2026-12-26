//! Lua in a LuaTeX run: `\directlua`, `\latelua`, `\luaescapestring` and
//! the catcode tables (LuaTeX manual, "Lua related primitives", "Catcode
//! tables"). Packages built on them (`luacode`, expl3's `\lua_now:n`,
//! `ltluatex`) run from their own source like any other.
//!
//! A chunk is the expanded argument as LuaTeX hands it to Lua. It runs in the
//! run's Lua state ([`super::lua_run`]), and its printed output is read back.
//! What a chunk or function that does not run to its end may have done to TeX is
//! unknown, as far as the code it reaches tells ([`reach`]).

pub mod run;

/// Lua's tokens as far as satex reads Lua: names and numbers, strings as their
/// value behind a `"`, and punctuation. Comments are dropped (Lua manual § 3.1).
pub fn lex(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    lex_at(&chars).into_iter().map(|(_, token)| token).collect()
}

/// The tokens of [`lex`], each with where it starts.
pub fn lex_at(chars: &[char]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let (c, from) = (chars[at], at);
        if c.is_whitespace() {
            at += 1;
        } else if c == '-' && chars.get(at + 1) == Some(&'-') {
            at += 2;
            match long_bracket(chars, at) {
                Some(level) => at = skip_long(chars, at, level),
                None => {
                    while at < chars.len() && chars[at] != '\n' {
                        at += 1;
                    }
                }
            }
        } else if c == '"' || c == '\'' {
            let mut s = String::from("\"");
            at += 1;
            while at < chars.len() && chars[at] != c {
                if chars[at] == '\\' && at + 1 < chars.len() {
                    at += 1;
                    s.push(match chars[at] {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        other => other,
                    });
                } else {
                    s.push(chars[at]);
                }
                at += 1;
            }
            at += 1;
            out.push((from, s));
        } else if let Some(level) = long_bracket(chars, at) {
            let start = at + level + 2;
            let end = skip_long(chars, at, level);
            let stop = end.saturating_sub(level + 2).max(start);
            // A newline right after the opening bracket is not part of the
            // string (Lua manual § 3.1).
            let start = if chars.get(start) == Some(&'\n') { start + 1 } else { start };
            let body: String = chars[start.min(stop)..stop].iter().collect();
            out.push((from, format!("\"{body}")));
            at = end;
        } else if c.is_alphanumeric() || c == '_' {
            while at < chars.len() && (chars[at].is_alphanumeric() || chars[at] == '_') {
                at += 1;
            }
            out.push((from, chars[from..at].iter().collect()));
        } else if c == '.' && chars.get(at + 1) == Some(&'.') {
            out.push((from, "..".into()));
            at += 2;
        } else if c == '=' && chars.get(at + 1) == Some(&'=') {
            out.push((from, "==".into()));
            at += 2;
        } else {
            out.push((from, c.to_string()));
            at += 1;
        }
    }
    out
}

/// `[[`, `[==[`: the level of a long bracket opening at `at`.
pub fn long_bracket(chars: &[char], at: usize) -> Option<usize> {
    if chars.get(at) != Some(&'[') {
        return None;
    }
    let mut level = 0;
    while chars.get(at + 1 + level) == Some(&'=') {
        level += 1;
    }
    (chars.get(at + 1 + level) == Some(&'[')).then_some(level)
}

pub fn skip_long(chars: &[char], at: usize, level: usize) -> usize {
    let close: Vec<char> =
        std::iter::once(']').chain(std::iter::repeat_n('=', level)).chain(std::iter::once(']')).collect();
    let mut i = at + level + 2;
    while i + close.len() <= chars.len() {
        if chars[i..i + close.len()] == close[..] {
            return i + close.len();
        }
        i += 1;
    }
    chars.len()
}
