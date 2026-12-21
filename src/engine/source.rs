//! Input decoding: a file's bytes as the characters the engine reads.
//!
//! `tex` and `pdftex` are 8-bit.  They read bytes, and a byte ≥ 128 gets its
//! category from the catcode table like any other character, 12 by default
//! (tex.web § 232).  XeTeX and LuaTeX read UTF-8 characters.  The choice is
//! made once per run, from the settled [`Engine`](crate::project::config::Engine),
//! and every source a [`Mouth`](crate::engine::tex::Mouth) reads passes through
//! [`decode`] or [`recode`] first.
//!
//! A decoded source is held as a Rust `String` in which one `char` is one
//! input character: under [`Encoding::Bytes`] that is one byte, so a column
//! counts bytes, and under [`Encoding::Utf8`] it is one character.
//! [`byte_of_col`] and [`col_of_byte`] convert between such a column and a
//! byte offset in the file as it is written.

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
    let previous = ENCODING.with(|cell| cell.replace(encoding));
    let result = f();
    ENCODING.with(|cell| cell.set(previous));
    result
}

/// What XeTeX reads a byte no UTF-8 character starts with as.
const REPLACEMENT: char = '\u{FFFD}';

/// `bytes` past a UTF-8 byte order mark, where the engine's first column is.
pub fn without_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)
}

/// A file's bytes as the characters the engine reads, with the count of
/// bytes that were no UTF-8. A UTF-8 byte order mark at the start is no text: web2c's
/// `input_line` skips it (texmfmp.c), so `\documentclass` after it is the first command.
pub fn decode_counted(bytes: &[u8]) -> (String, usize) {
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
                // XeTeX reads one replacement character per byte sequence it
                // cannot use, however long: `E2 80 78` gives one and then
                // `x`.  LuaTeX stops with "invalid utf-8 sequence" instead,
                // which is why the caller records a gap.
                let skip = error.error_len().unwrap_or(tail.len()).clamp(1, tail.len());
                out.push(REPLACEMENT);
                invalid += skip;
                rest = &tail[skip..];
            }
        }
    }
}

/// A file's bytes as the characters the engine reads.
pub fn decode(bytes: &[u8]) -> String {
    decode_counted(bytes).0
}

/// Text already held as UTF-8 — a document read before the encoding was
/// settled, or an editor's buffer — as the characters the engine reads.
pub fn recode(text: &str) -> Cow<'_, str> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    match encoding() {
        Encoding::Utf8 => Cow::Borrowed(text),
        Encoding::Bytes => Cow::Owned(as_bytes(text.as_bytes())),
    }
}

/// Bytes read as text before the encoding is settled: UTF-8, else one character per byte, which
/// [`recode_read`] turns back into those bytes. Every reader of a document goes through it: a path's,
/// an `\input`'s, stdin's.
pub fn read_text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().iter().map(|&b| char::from(b)).collect())
}

/// Whether `bytes` are no text: a quarter of them control bytes or no UTF-8, as in an image or an
/// archive named by mistake. A stray NUL or Latin-1 byte in a text is TeX's to report, where it stands.
pub fn binary(bytes: &[u8]) -> bool {
    let control = |&b: &u8| b == 0x7F || b < b' ' && !b"\t\n\x0c\r".contains(&b);
    let odd: usize = bytes.utf8_chunks().map(|c| c.invalid().len() + c.valid().bytes().filter(control).count()).sum();
    odd * 4 > bytes.len()
}

/// The bytes of the document piped in on stdin, which has no path to read them again from.
static PIPED: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();

/// [`read_text`] of stdin's bytes, kept for [`recode_read`].
pub fn read_piped(bytes: Vec<u8>) -> String {
    let text = read_text(bytes.clone());
    let _ = PIPED.set(bytes);
    text
}

/// [`recode`] of the document text [`read_text`] read from `path`, or from stdin without one. Text
/// [`read_text`] took one character per byte is decoded from those bytes, as an `\input` file is: recoding
/// them would split each one. Only the very text read counts: an editor's buffer is Unicode.
pub fn recode_read<'t>(text: &'t str, path: Option<&std::path::Path>) -> Cow<'t, str> {
    // the disk's bytes, read past the overlay: this look is no read of the run's, so it records nothing
    let raw = path.map_or_else(|| PIPED.get().cloned(), |p| std::fs::read(p).ok());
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

/// Text an 8-bit engine read byte by byte (`H\u{c3}\u{a4}rer`) as the file wrote it (`Härer`). A key
/// compared with a `.bib` file, or shown to the author, is the written one. A byte that is no
/// UTF-8 is the Latin-1 character a file with such bytes is shown with.
pub fn as_written(text: &str) -> Cow<'_, str> {
    outside(text, char::from)
}

/// The file the engine's `name` spells. A byte that is no UTF-8 fits no file satex can name.
pub fn file_name(name: &str) -> Cow<'_, str> {
    outside(name, |_| REPLACEMENT)
}

/// Each byte a character of its own, as an 8-bit engine reads it; only
/// the unknown text a run wrote and the mark between the texts a file may
/// hold stay one character each, so they read back as such.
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
        // A column inside a character names the character it is part of,
        // since a byte offset must stand where a character starts.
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
            for text in ["Härer", "u\u{308}", "★", "\u{10fffd}"] {
                assert_eq!(as_written(&recode(text)), text);
                assert_eq!(decode(&encode(&recode(text))), recode(text));
            }
        });
        // A Unicode engine holds what the file wrote.
        with(Encoding::Utf8, || assert_eq!(as_written("\u{c3}\u{a4}"), "\u{c3}\u{a4}"));
    }
}
