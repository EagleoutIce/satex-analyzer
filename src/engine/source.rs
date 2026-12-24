//! Input decoding: a file's bytes as the characters the engine reads.
//!
//! `tex` and `pdftex` are 8-bit: a byte ≥ 128 gets its category from the catcode table like any character,
//! 12 by default (tex.web § 232). XeTeX and LuaTeX read UTF-8. The choice is made once per run, from the
//! settled [`Engine`](crate::project::config::Engine), and every source a [`Mouth`](crate::engine::tex::Mouth)
//! reads passes through [`decode`] or [`recode`] first.
//!
//! A decoded source is a Rust `String` with one `char` per input character: under [`Encoding::Bytes`] a column
//! counts bytes, under [`Encoding::Utf8`] characters. [`byte_of_col`] and [`col_of_byte`] convert between a
//! column and a byte offset in the file as written.

use std::borrow::Cow;
use std::cell::Cell;

use crate::project::config::Encoding;

thread_local! {
    static ENCODING: Cell<Encoding> = const { Cell::new(Encoding::Utf8) };
}

/// The encoding in force on this thread.
pub fn encoding() -> Encoding {
    ENCODING.with(Cell::get)
}

/// Whether an input character is a Unicode one, not a byte.
pub fn reads_unicode() -> bool {
    encoding() == Encoding::Utf8
}

/// Settle the encoding for the run.  [`crate::analysis::machine::Machine::analyze`]
/// calls it once the engine is known, before any source is tokenized.
pub fn set_encoding(encoding: Encoding) {
    ENCODING.with(|cell| cell.set(encoding));
}

/// Run `f` under `encoding` and put the old one back.
pub fn with<R>(encoding: Encoding, f: impl FnOnce() -> R) -> R {
    crate::util::slot::within(&ENCODING, encoding, f).0
}

/// What XeTeX reads a byte no UTF-8 character starts with as.
const REPLACEMENT: char = '\u{FFFD}';

/// `bytes` past a UTF-8 byte order mark, where the engine's first column is.
pub fn without_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)
}

/// A file's bytes as the characters the engine reads, and the count of bytes that were no UTF-8.
/// A UTF-8 byte order mark at the start is no text: web2c's `input_line` skips it (texmfmp.c),
/// so `\documentclass` after it is the first command.
/// Characters satex keeps for itself are any character in it ([`foreign`]).
pub fn decode_counted(bytes: &[u8]) -> (String, usize) {
    if encoding() == Encoding::Bytes {
        return (without_bom(bytes).iter().map(|&b| char::from(b)).collect(), 0);
    }
    let (text, invalid) = decode_written(bytes);
    (foreign(&text).unwrap_or(text), invalid)
}

/// [`decode_counted`] of a file a run wrote, whose unknown text reads back as such.
pub fn decode_written(bytes: &[u8]) -> (String, usize) {
    let bytes = without_bom(bytes);
    if encoding() == Encoding::Bytes {
        return (as_bytes(bytes), 0);
    }
    let mut rest = bytes;
    let mut out = String::with_capacity(bytes.len());
    let mut invalid = 0;
    loop {
        match std::str::from_utf8(rest) {
            Ok(text) => {
                out.push_str(text);
                return (out, invalid);
            }
            Err(error) => {
                let (good, tail) = rest.split_at(error.valid_up_to());
                out.push_str(std::str::from_utf8(good).unwrap_or_default());
                // XeTeX reads one replacement character per unusable byte sequence, however long
                // (`E2 80 78` gives one, then `x`). LuaTeX stops with "invalid utf-8 sequence" instead, so the caller records a gap.
                let skip = error.error_len().unwrap_or(tail.len()).clamp(1, tail.len());
                out.push(REPLACEMENT);
                invalid += skip;
                rest = &tail[skip..];
            }
        }
    }
}

/// `text` where no run of satex's wrote it: its [`reserved`](crate::engine::tex::reserved) characters stand for any.
/// `None` for text without one.
pub fn foreign(text: &str) -> Option<String> {
    use crate::engine::tex::{UNKNOWN_ANY, reserved};
    // Each begins with this byte, which most files never hold.
    (text.as_bytes().contains(&0xF4) && text.contains(reserved))
        .then(|| text.replace(reserved, UNKNOWN_ANY.encode_utf8(&mut [0; 4])))
}

/// A file's bytes as the characters the engine reads.
pub fn decode(bytes: &[u8]) -> String {
    decode_counted(bytes).0
}

/// Text already held as UTF-8 (read before the encoding was settled, or an editor's buffer), as the engine's characters.
pub fn recode(text: &str) -> Cow<'_, str> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    match encoding() {
        Encoding::Utf8 => foreign(text).map_or(Cow::Borrowed(text), Cow::Owned),
        Encoding::Bytes => Cow::Owned(text.bytes().map(char::from).collect()),
    }
}

/// Bytes read before the encoding is settled: UTF-8, else one character per byte, which [`recode_read`]
/// turns back. Every reader of a document goes through it: a path's, an `\input`'s, stdin's.
pub fn read_text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().iter().map(|&b| char::from(b)).collect())
}

/// Whether `bytes` are no text: an image or archive named by mistake. Compressed data holds a control byte in
/// every ninth place, a text none, so a sixteenth of them decides. Bytes that are no UTF-8 say nothing: they are
/// the letters of an 8-bit encoding (KOI8-R, Latin-1), which TeX reads. A stray NUL in a text is TeX's to report.
pub fn binary(bytes: &[u8]) -> bool {
    let control = |&&b: &&u8| b == 0x7F || b < b' ' && !b"\t\n\x0c\r".contains(&b);
    bytes.iter().filter(control).count() * 16 > bytes.len()
}

/// The bytes of the document piped in on stdin, which has no path to read them again from.
static PIPED: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();

/// [`read_text`] of stdin's bytes, kept for [`recode_read`].
pub fn read_piped(bytes: Vec<u8>) -> String {
    let text = read_text(bytes.clone());
    let _ = PIPED.set(bytes);
    text
}

/// [`recode`] of the document text [`read_text`] read from `path`, or from stdin when there is no path.
/// Text read one character per byte is decoded from those bytes, as an `\input` file is (recoding would split each one).
/// Only the text read counts: an editor's buffer is Unicode.
pub fn recode_read<'t>(text: &'t str, path: Option<&std::path::Path>) -> Cow<'t, str> {
    // the disk's bytes, read past the overlay: this look is no read of the run's, so it records nothing
    let raw = path.map_or_else(|| PIPED.get().cloned(), |p| crate::util::read(p).ok());
    let raw = raw.filter(|b| std::str::from_utf8(b).is_err() && b.len() == text.chars().count());
    match raw {
        Some(b) if text.chars().zip(&b).all(|(c, &x)| c == char::from(x)) => Cow::Owned(decode(&b)),
        _ => recode(text),
    }
}

/// The bytes the engine writes for `text` it holds: the way back of [`decode`] and [`recode`].
pub fn encode(text: &str) -> Cow<'_, [u8]> {
    if reads_unicode() || text.is_ascii() {
        return Cow::Borrowed(text.as_bytes());
    }
    let mut bytes = Vec::with_capacity(text.len());
    for c in text.chars() {
        match u8::try_from(c) {
            Ok(byte) => bytes.push(byte),
            Err(_) => bytes.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
        }
    }
    Cow::Owned(bytes)
}

/// [`encode`]d text as UTF-8, a byte that is none as `other` says.
fn outside(text: &str, other: fn(u8) -> char) -> Cow<'_, str> {
    let Cow::Owned(bytes) = encode(text) else { return Cow::Borrowed(text) };
    let mut out = String::with_capacity(text.len());
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
        out.extend(chunk.invalid().iter().map(|&b| other(b)));
    }
    Cow::Owned(out)
}

/// Text an 8-bit engine read byte by byte (`H\u{c3}\u{a4}rer`), as the file wrote it (`Härer`),
/// so a key compares with a `.bib` file. A byte that is no UTF-8 is the Latin-1 character it is shown with.
/// Bytes that spell a character satex keeps for itself are any character.
pub fn as_written(text: &str) -> Cow<'_, str> {
    if reads_unicode() || !text.contains('\u{F4}') {
        return outside(text, char::from);
    }
    static SPELLED: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new("\u{F4}\u{8F}[\u{B4}-\u{BF}][\u{80}-\u{BF}]").expect("a constant pattern")
    });
    let text = SPELLED.replace_all(text, crate::engine::tex::UNKNOWN_ANY.encode_utf8(&mut [0; 4]) as &str);
    Cow::Owned(outside(&text, char::from).into_owned())
}

/// The file the engine's `name` spells. A byte that is no UTF-8 fits no file satex can name.
pub fn file_name(name: &str) -> Cow<'_, str> {
    outside(name, |_| REPLACEMENT)
}

/// Each byte a character of its own, as an 8-bit engine reads it. Unknown text a run wrote, and the mark
/// between texts, stay one character each, so they read back as such.
fn as_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&b) = bytes.get(at) {
        let marker = (b == 0xF4)
            .then(|| bytes.get(at..at + 4).and_then(|s| std::str::from_utf8(s).ok()))
            .flatten()
            .and_then(|s| s.chars().next())
            .filter(|c| {
                crate::engine::tex::is_unknown_char(*c)
                    || crate::engine::tex::written_class(*c).is_some()
                    || *c == crate::engine::tex::TEXT_OR
                    || *c == crate::engine::tex::LINE_OR
                    || *c == crate::engine::tex::WRITTEN_NUMBER
            });
        match marker {
            Some(c) => {
                out.push(c);
                at += 4;
            }
            None => {
                out.push(char::from(b));
                at += 1;
            }
        }
    }
    out
}

/// The byte offset in `line`, as the file writes it, of the satex column
/// `col` (1-based).  A column past the line is its end.
pub fn byte_of_col(line: &str, col: u32) -> usize {
    let skip = col.saturating_sub(1) as usize;
    match encoding() {
        Encoding::Utf8 => line.char_indices().nth(skip).map_or(line.len(), |(at, _)| at),
        // A column inside a character names the character it is part of: a byte offset must start one.
        Encoding::Bytes => floor(line, skip.min(line.len())),
    }
}

/// `at`, moved back to where the character it is inside starts.
fn floor(line: &str, mut at: usize) -> usize {
    while at > 0 && !line.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// The satex column of a byte offset in `line`, as the file writes it.
pub fn col_of_byte(line: &str, at: usize) -> u32 {
    let at = at.min(line.len());
    match encoding() {
        Encoding::Utf8 => line[..floor(line, at)].chars().count() as u32 + 1,
        // Every byte is a column of its own, the ones inside a character too.
        Encoding::Bytes => at as u32 + 1,
    }
}

/// How many columns `text` spans, as a [`Mouth`](crate::engine::tex::Mouth) counts
/// them: bytes for an 8-bit engine, characters otherwise.
pub fn columns(text: &str) -> usize {
    match encoding() {
        Encoding::Utf8 => text.chars().count(),
        Encoding::Bytes => text.len(),
    }
}

#[cfg(test)]
mod written_tests {
    /// An 8-bit engine's bytes of UTF-8 text are the text the file wrote, and both ways back agree.
    #[test]
    fn bytes_of_utf8_read_back_as_written() {
        use super::{Encoding, as_written, decode, encode, file_name, recode, with};
        with(Encoding::Bytes, || {
            assert_eq!(as_written("H\u{c3}\u{a4}rer"), "Härer");
            assert_eq!(as_written("plain"), "plain");
            assert_eq!(as_written("caf\u{e9} \u{c3}\u{a4}"), "café ä");
            assert_eq!(file_name("caf\u{e9}"), "caf\u{fffd}");
            for text in ["Härer", "u\u{308}", "★", "\u{10fcff}"] {
                assert_eq!(as_written(&recode(text)), text);
                assert_eq!(decode(&encode(&recode(text))), recode(text));
            }
        });
        // No file forges a character of satex's own: not one it reads, not one it has the engine write byte by byte.
        let (forged, any) = ("a\u{10fffe}\u{10fef0}", "a\u{10fffa}\u{10fffa}");
        with(Encoding::Bytes, || {
            assert_eq!(recode(forged), "a\u{f4}\u{8f}\u{bf}\u{be}\u{f4}\u{8f}\u{bb}\u{b0}");
            assert_eq!(decode(forged.as_bytes()), recode(forged));
            assert_eq!(as_written(&recode(forged)), any);
            assert_eq!(super::decode_written(forged.as_bytes()).0, forged);
        });
        with(Encoding::Utf8, || {
            assert_eq!((recode(forged).as_ref(), decode(forged.as_bytes()).as_str()), (any, any));
            assert_eq!(super::decode_written(forged.as_bytes()).0, forged);
        });
        // A Unicode engine holds what the file wrote.
        with(Encoding::Utf8, || assert_eq!(as_written("\u{c3}\u{a4}"), "\u{c3}\u{a4}"));
    }
}
