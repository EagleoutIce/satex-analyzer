//! The terminal's vocabulary, named by meaning. No other module names a hue or an escape code (tested below).
//! A color only repeats what a word or sign says, and `anstream` drops it for `NO_COLOR` and non-terminals.

use super::acts;
pub use anstyle::Style;
use anstyle::{AnsiColor, Color};

const fn hue(color: AnsiColor) -> Style {
    Style::new().fg_color(Some(Color::Ansi(color)))
}

pub const ERROR: Style = hue(AnsiColor::Red).bold();
pub const WARNING: Style = hue(AnsiColor::Yellow);
pub const INFO: Style = hue(AnsiColor::Blue);
/// Done, reused, no findings.
pub const SUCCESS: Style = hue(AnsiColor::Green);
/// satex could not tell: a widened or unknown value, a partial check. Not a fault of the document.
pub const IMPRECISION: Style = hue(AnsiColor::Magenta);
/// A name or link the reader can follow.
pub const NAME: Style = hue(AnsiColor::Cyan);
/// Gray, which every terminal shows; SGR 2 (dim) some ignore.
pub const SECONDARY: Style = hue(AnsiColor::BrightBlack);
/// Weight and shape, for what is not one of the meanings above.
pub const STRONG: Style = Style::new().bold();
pub const CACHED: Style = Style::new().underline();

/// `style`'s color in the terminal's 16, for a screen that styles cells itself.
pub fn index(style: Style) -> Option<u8> {
    match style.get_fg_color() {
        Some(Color::Ansi(color)) => Some(anstyle::Ansi256Color::from(color).0),
        _ => None,
    }
}

pub fn paint(style: Style, text: &str) -> String {
    format!("{style}{text}{style:#}")
}

pub const ESC: char = '\x1b';
/// Ends an OSC 8 sequence.
const ST: &str = "\x1b\\";
pub const CLEAR_LINE: &str = "\r\x1b[2K";
pub const CLEAR_REST: &str = "\r\x1b[K";
pub const CLEAR_SCREEN: &str = "\x1b[2J\x1b[H";
pub const FRAME_CLEAR: &str = "\r\x1b[J";
pub const ERASE_LINE_END: &str = "\x1b[K";
/// Opens a frame drawn at once, the cursor hidden.
pub const FRAME_OPEN: &str = "\x1b[?2026h\x1b[?25l";
pub const WRAP_OFF: &str = "\x1b[?7l";
pub const FRAME_CLOSE: &str = "\x1b[J\x1b[?7h\x1b[?25h\x1b[?2026l";
/// Ends every style and link a cut line left open.
pub const RESET: &str = "\x1b[0m\x1b]8;;\x1b\\";
/// Mouse reports off, cursor shown, the main screen back.
pub const LEAVE_SCREEN: &str = "\x1b[?1006l\x1b[?1015l\x1b[?1003l\x1b[?1002l\x1b[?1000l\x1b[?25h\x1b[?1049l";

/// The cursor `rows` up.
pub fn up(rows: usize) -> String {
    format!("\x1b[{rows}A")
}

pub const LINK_CLOSE: &str = "\x1b]8;;\x1b\\";

/// Opens an OSC 8 link to `url`.
pub fn link_open(url: &str) -> String {
    format!("\x1b]8;;{url}\x1b\\")
}

/// `text` as a link to `url`.
pub fn link(url: &str, text: &str) -> String {
    link_open(url) + text + LINK_CLOSE
}

/// Text for a terminal: the styles and file links satex writes (`ESC [ … m`,
/// `ESC ] 8 ; ; … ESC \`) stay, and every other control character, which a
/// document's text or a file name may carry, shows as `�`: nothing printed
/// moves the cursor, clears the screen or retitles the terminal.
pub fn terminal_safe(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let kept = match c {
            ESC => {
                let style = rest[1..].strip_prefix('[').and_then(|r| {
                    let params = r.find(|c: char| !c.is_ascii_digit() && c != ';' && c != ':')?;
                    r[params..].starts_with('m').then_some(2 + params + 1)
                });
                // not prose: an OSC 8 hyperlink
                let link = rest[1..].strip_prefix("]8;").and_then(|r| {
                    let end = r.find(ST)?;
                    (!r[..end].contains(|c: char| c.is_control())).then_some(4 + end + 2)
                });
                style.or(link)
            }
            '\n' | '\t' => Some(1),
            c if acts(c) => None,
            c => Some(c.len_utf8()),
        };
        match kept {
            Some(n) => {
                out.push_str(&rest[..n]);
                rest = &rest[n..];
            }
            None => {
                out.push('\u{FFFD}');
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    #[test]
    fn only_this_module_names_a_hue_or_an_escape_code() {
        const HUES: [&str; 14] = [
            "\\x1b",
            "\\x1B",
            "\\u{1b}",
            "\\u{1B}",
            "\\033",
            "AnsiColor",
            "Color::Black",
            "Color::Red",
            "Color::Green",
            "Color::Yellow",
            "Color::Blue",
            "Color::Magenta",
            "Color::Cyan",
            "Color::Rgb",
        ];
        const MORE: [&str; 4] = ["Color::Gray", "Color::DarkGray", "Color::White", "Color::Light"];
        fn walk(dir: &Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                let name = entry.file_name();
                if path.is_dir() {
                    if name != "tests" && name != "target" {
                        walk(&path, found);
                    }
                } else if path.extension().is_some_and(|e| e == "rs")
                    && name != "tests.rs"
                    && !path.ends_with("base/src/util/style.rs")
                {
                    let text = std::fs::read_to_string(&path).unwrap_or_default();
                    let code = text.split("#[cfg(test)]\nmod ").next().unwrap_or_default();
                    for (n, line) in code.lines().enumerate() {
                        // ISO-2022-JP shifts in a document's text begin with the same byte and are no terminal code
                        if !line.contains("JIS_") && HUES.iter().chain(&MORE).any(|hue| line.contains(hue)) {
                            found.push(format!("{}:{}: {}", path.display(), n + 1, line.trim()));
                        }
                    }
                }
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut found = Vec::new();
        walk(&root.join("src"), &mut found);
        walk(&root.join("crates"), &mut found);
        assert!(found.is_empty(), "use crate::util::style:\n{}", found.join("\n"));
    }
}
