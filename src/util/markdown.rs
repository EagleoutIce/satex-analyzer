//! Text a document, a package or a database holds, put into Markdown satex writes (hovers,
//! completion cards): it shows as it stands and is never a link, an image or HTML of its own.

/// The length of the run of backticks at `at`.
fn ticks_at(text: &str, at: usize) -> usize {
    text[at..].len() - text[at..].trim_start_matches('`').len()
}

/// The length of the longest run of backticks in `text`.
fn longest_run(text: &str) -> usize {
    text.split(|c| c != '`').map(str::len).max().unwrap_or(0)
}

/// The end of the code span that opens with the backticks at `from`, as CommonMark pairs them.
/// Only one or two backticks on one line: what every renderer here reads as a span.
fn span(text: &str, from: usize) -> Option<usize> {
    let ticks = ticks_at(text, from);
    let mut at = from + ticks;
    if ticks > 2 {
        return None;
    }
    loop {
        at += text[at..].find('`')?;
        let n = ticks_at(text, at);
        at += n;
        if n == ticks {
            return Some(at);
        }
    }
}

/// `text` as prose on one line. Code spans and emphasis keep their looks (a manual's `\cs{x}` is
/// `` `\x` ``), everything else that Markdown would act on is escaped.
pub(crate) fn prose(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(c) = text[at..].chars().next() {
        let next = text[at + c.len_utf8()..].chars().next();
        if let Some(end) = (c == '`').then(|| span(&text, at)).flatten() {
            out.push_str(&text[at..end]);
            at = end;
            continue;
        }
        // an unpaired run of backticks whole: part of it could pair with a later one
        if c == '`' {
            let n = ticks_at(&text, at);
            out.push_str(&"\\`".repeat(n));
            at += n;
            continue;
        }
        let escaped = match c {
            '[' | ']' | '<' | '~' => true,
            // `\foo` is text as it stands, `\[` would be an escape
            '\\' => next.is_none_or(|n| n.is_ascii_punctuation()),
            '&' => next.is_some_and(|n| n == '#' || n.is_ascii_alphanumeric()),
            _ => false,
        };
        if escaped {
            out.push('\\');
        }
        out.push(c);
        at += c.len_utf8();
    }
    out
}

/// `text` as one code span: its fence is longer than any run of backticks in it.
pub(crate) fn code(text: &str) -> String {
    let text = text.replace(['\n', '\r'], " ");
    let longest = longest_run(&text);
    if longest == 0 {
        return format!("`{text}`");
    }
    let fence = "`".repeat(longest + 1);
    format!("{fence} {text} {fence}")
}

/// `text` as a block of TeX code, its fence longer than any run of backticks in it.
pub(crate) fn block(text: &str) -> String {
    let longest = longest_run(text);
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}tex\n{text}\n{fence}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Intuition: text a document wrote is shown, not obeyed. The hole: a comment above a definition
    /// went into the hover as Markdown, so it could hold a link that runs an editor command.
    #[test]
    fn prose_holds_no_link_image_html_or_entity() {
        assert_eq!(prose("[a](command:x) ![b](http://c) <img>"), r"\[a\](command:x) !\[b\](http://c) \<img>");
        assert_eq!(prose("a\n\n[r]: command:x"), r"a \[r\]: command:x");
        assert_eq!(prose("&#91;a] &lt; R & D"), r"\&#91;a\] \&lt; R & D");
        assert_eq!(prose(r"\[a](x) \foo"), r"\\\[a\](x) \foo");
    }

    /// Intuition: what is well-formed keeps its looks, or every manual's text would show escapes.
    #[test]
    fn prose_keeps_code_spans_and_emphasis() {
        assert_eq!(prose(r"Sets `\x[a]` and *this*, ``a`b``."), r"Sets `\x[a]` and *this*, ``a`b``.");
    }

    /// Intuition: a backtick that pairs with nothing must not pair with one satex writes after it.
    /// The hole: a lone one turns the rest of the card into code, or code back into text.
    #[test]
    fn a_lone_backtick_is_text() {
        assert_eq!(prose("a ` [b](c)"), r"a \` \[b\](c)");
        assert_eq!(prose("``` [b](c) ```"), r"\`\`\` \[b\](c) \`\`\`");
        assert_eq!(prose("\\`[a](b)`"), "\\\\`[a](b)`");
    }

    /// Intuition: code stays code whatever it holds. The hole: a body with a backtick ended its
    /// span, and the rest of the body was live Markdown.
    #[test]
    fn code_is_not_left_by_backticks() {
        assert_eq!(code(r"\foo"), r"`\foo`");
        assert_eq!(code("a` [b](c) `d"), "`` a` [b](c) `d ``");
        assert_eq!(block("a\n```\n[b](c)"), "````tex\na\n```\n[b](c)\n````");
    }
}
