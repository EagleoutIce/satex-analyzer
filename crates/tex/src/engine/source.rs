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

use crate::engine::tex::Shows;
use crate::project::config::{Encoding, Engine};

thread_local! {
    static ENCODING: Cell<Encoding> = const { Cell::new(Encoding::Utf8) };
}

/// What `engine` prints of a character as it is, started with a format or without one.
pub fn shown_by(engine: Engine, format: bool) -> Shows {
    match engine {
        Engine::LuaTeX => Shows::All,
        Engine::XeTeX => Shows::Unicode,
        _ if format => Shows::Bytes,
        _ => Shows::Ascii,
    }
}

/// The encoding in force on this thread.
pub fn encoding() -> Encoding {
    ENCODING.with(Cell::get)
}

/// Whether an input character is a Unicode one, not a byte.
pub fn reads_unicode() -> bool {
    encoding() != Encoding::Bytes
}

/// Whether a pTeX engine reads: its characters are kanji tokens or bytes ([`crate::engine::kanji`]).
pub fn reads_kanji() -> bool {
    matches!(encoding(), Encoding::Uptex | Encoding::Euc)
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

/// What XeTeX reads bytes that make no character as.
const REPLACEMENT: char = '\u{FFFD}';

/// `bytes` past a UTF-8 byte order mark, where the engine's first column is.
pub fn without_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)
}

/// The bytes of a file that are no UTF-8: how many, and the line and column of the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Invalid {
    pub bytes: usize,
    pub line: u32,
    pub col: u32,
}

/// A file's bytes as the characters the engine reads, and those that were no UTF-8.
/// A UTF-8 byte order mark at the start is no text: web2c's `input_line` skips it (texmfmp.c),
/// so `\documentclass` after it is the first command.
/// Characters satex keeps for itself are any character in it ([`foreign`]).
pub fn decode_counted(bytes: &[u8]) -> (String, Option<Invalid>) {
    if encoding() == Encoding::Bytes {
        return (without_bom(bytes).iter().map(|&b| char::from(b)).collect(), None);
    }
    let (text, invalid) = decode_written(&legacy(bytes));
    let text = if has_jis(&text) { kanji_chars(&text).map(|(_, c)| c).collect() } else { text };
    (foreign(&text).unwrap_or(text), invalid)
}

/// What starts a character set of ISO-2022-JP: JIS X 0208 of 1978 and 1983, whose characters are two bytes.
const JIS_IN: [&str; 2] = ["\x1b$@", "\x1b$B"];
/// ASCII and JIS X 0201's Latin letters.
const JIS_OUT: [&str; 2] = ["\x1b(B", "\x1b(J"];

/// The characters of `text` a pTeX engine reads and the byte each starts at, with the ISO-2022-JP in it read as such:
/// ptexenc does so in every file, whatever its encoding (`input_line2` in ptexenc.c), and each line starts in ASCII.
fn kanji_chars(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let (mut at, mut two) = (0, false);
    std::iter::from_fn(move || {
        loop {
            let rest = &text[at..];
            let c = rest.chars().next()?;
            let set = |marks: [&str; 2]| marks.iter().any(|m| rest.starts_with(m));
            if c == '\x1b' && (set(JIS_IN) || set(JIS_OUT)) {
                two = set(JIS_IN);
                at += JIS_IN[0].len();
                continue;
            }
            two &= !matches!(c, '\n' | '\r');
            let pair = two.then(|| rest.as_bytes().get(..2)).flatten();
            let kanji = pair.and_then(|b| crate::engine::kanji::from_jis(u32::from(b[0]) << 8 | u32::from(b[1])));
            let from = at;
            at += if kanji.is_some() { 2 } else { c.len_utf8() };
            return Some((from, kanji.unwrap_or(c)));
        }
    })
}

/// Whether a pTeX engine reads `text` through [`kanji_chars`].
fn has_jis(text: &str) -> bool {
    reads_kanji() && text.contains('\x1b') && JIS_IN.iter().any(|m| text.contains(m))
}

/// A file as the UTF-8 it is in: pTeX guesses EUC-JP and Shift_JIS (`guess_input_kanji_encoding` in texmf.cnf, on for
/// the engines whose own characters are EUC), upTeX takes UTF-8. A file that is none of these stays as it is.
fn legacy(bytes: &[u8]) -> Cow<'_, [u8]> {
    if encoding() != Encoding::Euc || std::str::from_utf8(bytes).is_ok() {
        return Cow::Borrowed(bytes);
    }
    [encoding_rs::EUC_JP, encoding_rs::SHIFT_JIS]
        .iter()
        .find_map(|e| e.decode_without_bom_handling_and_without_replacement(bytes))
        .map_or(Cow::Borrowed(bytes), |text| Cow::Owned(text.into_owned().into_bytes()))
}

/// [`decode_counted`] of a file a run wrote, whose unknown text reads back as such.
pub fn decode_written(bytes: &[u8]) -> (String, Option<Invalid>) {
    let bytes = without_bom(bytes);
    if encoding() == Encoding::Bytes {
        return (as_bytes(bytes), None);
    }
    let mut rest = bytes;
    let mut out = String::with_capacity(bytes.len());
    let mut invalid = None;
    loop {
        match std::str::from_utf8(rest) {
            Ok(text) => {
                out.push_str(text);
                return (out, invalid);
            }
            Err(error) => {
                let (good, tail) = rest.split_at(error.valid_up_to());
                out.push_str(std::str::from_utf8(good).unwrap_or_default());
                let first = invalid.get_or_insert_with(|| {
                    let line = out.rsplit('\n').next().unwrap_or_default();
                    Invalid {
                        bytes: 0,
                        line: out.matches('\n').count() as u32 + 1,
                        col: line.chars().count() as u32 + 1,
                    }
                });
                // pTeX has a byte that is no part of a character as that byte.
                let (c, len) = if reads_kanji() { (char::from(tail[0]), 1) } else { sequence(tail) };
                first.bytes += len;
                out.push(c);
                rest = &tail[len..];
            }
        }
    }
}

/// The character XeTeX's `get_uni_c` (XeTeX_ext.c) reads at the start of `bytes`, which hold no UTF-8 there, and its
/// length: a byte of 80 to BF is that character, an overlong form its number, and what is cut short or past U+10FFFF
/// one replacement character. A surrogate is a character no text here holds, so any. LuaTeX stops with "String
/// contains an invalid utf-8 sequence" instead, so the caller records a gap.
fn sequence(bytes: &[u8]) -> (char, usize) {
    let lead = u32::from(bytes[0]);
    let (more, lead) = match lead {
        ..0xC0 => (0, lead),
        0xC0..0xE0 => (1, lead & 0x1F),
        0xE0..0xF0 => (2, lead & 0x0F),
        0xF0..0xF8 => (3, lead & 0x07),
        _ => return (REPLACEMENT, 1),
    };
    let mut c = lead;
    for k in 1..=more {
        match bytes.get(k) {
            Some(b) if b & 0xC0 == 0x80 => c = c << 6 | u32::from(b & 0x3F),
            _ => return (REPLACEMENT, k),
        }
    }
    let any = if (0xD800..0xE000).contains(&c) { crate::engine::tex::UNKNOWN_ANY } else { REPLACEMENT };
    (char::from_u32(c).unwrap_or(any), more + 1)
}

/// The least web2c's `max_in_open` may be: files nested less deep always open.
pub const INF_MAX_IN_OPEN: usize = 6;

/// The engine slot of `\XeTeXdefaultencoding`: 0 UTF-8, 1 [`Foreign::Bytes`], else [`Foreign::Any`].
pub const DEFAULT_ENCODING: &str = "input.encoding";

/// How XeTeX turns a file into characters where satex does not: another encoding than UTF-8, one whose bytes below 80
/// are ASCII or any, or `\XeTeXinputnormalization` 1 (composed) and others.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum Foreign {
    Bytes,
    Any,
    Composed,
    Normalized,
}

impl Foreign {
    /// By the name ICU takes, `None` for UTF-8. ICU skips case and punctuation in it.
    pub fn encoding(name: &str) -> Option<Foreign> {
        let name: String = name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
        let over_ascii = ["bytes", "iso8859", "latin", "windows125", "cp125", "macintosh", "macroman", "koi8"];
        match over_ascii.iter().any(|e| name.starts_with(e)) {
            true => Some(Foreign::Bytes),
            false => (name != "utf8").then_some(Foreign::Any),
        }
    }

    /// Whether `c` stays itself whatever stands around it.
    fn keeps(self, c: char) -> bool {
        match self {
            _ if matches!(c, '\n' | '\r') => true,
            Foreign::Any => false,
            Foreign::Bytes => c.is_ascii(),
            Foreign::Normalized => c < '\u{C0}',
            // Unicode's NFC_Quick_Check is Yes.
            Foreign::Composed => matches!(c, '\0'..'\u{300}' | '\u{388}'..'\u{483}' | '\u{48A}'..'\u{530}'
                | '\u{1E00}'..'\u{1F00}' | '\u{2010}'..'\u{205F}' | '\u{20A0}'..'\u{20C1}' | '\u{3001}'..'\u{302A}'
                | '\u{3041}'..'\u{3097}' | '\u{30A1}'..'\u{30FF}' | '\u{4E00}'..'\u{A000}' | '\u{AC00}'..'\u{D7A4}'),
        }
    }

    /// `text` with what this reads otherwise as unknown text, in its place; `None` if it changes nothing. A character
    /// may compose with the one before it.
    pub fn blur(self, text: &[char]) -> Option<Vec<char>> {
        let first = text.iter().position(|&c| !self.keeps(c))?;
        let mut out = text.to_vec();
        for i in first..text.len() {
            if !self.keeps(text[i]) {
                out[i] = crate::engine::tex::UNKNOWN_ANY;
                if self == Foreign::Composed && i > 0 && !matches!(text[i - 1], '\n' | '\r') {
                    out[i - 1] = crate::engine::tex::UNKNOWN_ANY;
                }
            }
        }
        Some(out)
    }
}

/// Where a file began to be read `how` ([`crate::engine::tex::Mouth::read_as`]): the characters before it, and whether
/// that changed any after it.
#[derive(Clone, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub struct Reading {
    pub at: usize,
    pub how: Foreign,
    pub changed: bool,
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
        _ if has_jis(text) => {
            let text: String = kanji_chars(text).map(|(_, c)| c).collect();
            Cow::Owned(foreign(&text).unwrap_or(text))
        }
        Encoding::Utf8 | Encoding::Lua | Encoding::Uptex | Encoding::Euc => {
            foreign(text).map_or(Cow::Borrowed(text), Cow::Owned)
        }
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
/// Only the text read counts: an editor's buffer is Unicode. With what of it is no UTF-8.
pub fn recode_read<'t>(text: &'t str, path: Option<&std::path::Path>) -> (Cow<'t, str>, Option<Invalid>) {
    // the disk's bytes, read past the overlay: this look is no read of the run's, so it records nothing
    let path = path.filter(|p| *p != std::path::Path::new(crate::project::overlay::NO_FILE));
    let raw = path.map_or_else(|| PIPED.get().cloned(), |p| crate::util::read(p).ok());
    let raw = raw.filter(|b| std::str::from_utf8(b).is_err() && b.len() == text.chars().count());
    match raw {
        Some(b) if text.chars().zip(&b).all(|(c, &x)| c == char::from(x)) => {
            let (text, invalid) = decode_counted(&b);
            (Cow::Owned(text), invalid)
        }
        _ => (recode(text), None),
    }
}

/// `text` of a pTeX engine, which holds kanji beside the bytes of other characters, with those put together again.
/// What spells no UTF-8 stands as it is, so a text is joined once however often this is asked.
pub fn joined(text: &str) -> Cow<'_, str> {
    let byte = |c: char| u8::try_from(c).ok().filter(|b| !b.is_ascii());
    // A character's first byte is one of these, and few texts hold any.
    if !reads_kanji() || !text.contains(|c: char| matches!(c, '\u{C2}'..='\u{F4}')) {
        return Cow::Borrowed(text);
    }
    let (mut out, mut run) = (String::with_capacity(text.len()), Vec::new());
    let flush = |run: &mut Vec<u8>, out: &mut String| {
        for chunk in run.utf8_chunks() {
            out.push_str(chunk.valid());
            out.extend(chunk.invalid().iter().map(|&b| char::from(b)));
        }
        run.clear();
    };
    for c in text.chars() {
        match byte(c) {
            Some(b) => run.push(b),
            None => {
                flush(&mut run, &mut out);
                out.push(c);
            }
        }
    }
    flush(&mut run, &mut out);
    Cow::Owned(out)
}

/// The bytes the engine writes for `text` it holds: the way back of [`decode`] and [`recode`].
pub fn encode(text: &str) -> Cow<'_, [u8]> {
    if matches!(encoding(), Encoding::Utf8 | Encoding::Lua) || text.is_ascii() {
        return Cow::Borrowed(text.as_bytes());
    }
    if reads_kanji() {
        return match joined(text) {
            Cow::Borrowed(text) => Cow::Borrowed(text.as_bytes()),
            Cow::Owned(text) => Cow::Owned(text.into_bytes()),
        };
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
    if reads_kanji() {
        return joined(text);
    }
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
        _ if has_jis(line) => kanji_chars(line).nth(skip).map_or(line.len(), |(at, _)| at),
        Encoding::Utf8 | Encoding::Lua | Encoding::Uptex | Encoding::Euc => {
            line.char_indices().nth(skip).map_or(line.len(), |(at, _)| at)
        }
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
        _ if has_jis(line) => {
            let before = kanji_chars(line).take_while(|&(from, _)| from <= at).count() as u32;
            before.max(1) + u32::from(at == line.len() && before > 0)
        }
        Encoding::Utf8 | Encoding::Lua | Encoding::Uptex | Encoding::Euc => {
            line[..floor(line, at)].chars().count() as u32 + 1
        }
        // Every byte is a column of its own, the ones inside a character too.
        Encoding::Bytes => at as u32 + 1,
    }
}

/// How many columns `text` spans, as a [`Mouth`](crate::engine::tex::Mouth) counts
/// them: bytes for an 8-bit engine, characters otherwise.
pub fn columns(text: &str) -> usize {
    match encoding() {
        _ if has_jis(text) => kanji_chars(text).count(),
        Encoding::Utf8 | Encoding::Lua | Encoding::Uptex | Encoding::Euc => text.chars().count(),
        Encoding::Bytes => text.len(),
    }
}

#[cfg(test)]
mod written_tests {
    /// ptexenc's reading, as `ptex -ini` and `uptex -ini` print these files (TeX Live 2026).
    #[test]
    fn a_japanese_file_reads_in_its_encoding() {
        use super::{Encoding, byte_of_col, col_of_byte, columns, decode, recode, with};
        let text = "[漢字かな]\n";
        let (euc, _, _) = encoding_rs::EUC_JP.encode(text);
        let (sjis, _, _) = encoding_rs::SHIFT_JIS.encode(text);
        let jis = "[\x1b$B4A;z$+$J\x1b(B]\n";
        for encoding in [Encoding::Euc, Encoding::Uptex] {
            with(encoding, || {
                assert_eq!((decode(text.as_bytes()).as_str(), decode(jis.as_bytes()).as_str()), (text, text));
                assert_eq!(recode(jis), text);
                // The columns are the engine's, the bytes the file's.
                let line = jis.trim_end();
                assert_eq!((columns(line), byte_of_col(line, 2), byte_of_col(line, 6)), (6, 4, line.len() - 1));
                assert_eq!((col_of_byte(line, 4), col_of_byte(line, line.len() - 1)), (2, 6));
            });
        }
        with(Encoding::Euc, || assert_eq!((decode(&euc), decode(&sjis)), (text.into(), text.into())));
        with(Encoding::Uptex, || assert_eq!(decode(&euc[..3]), "[\u{b4}\u{c1}"));
    }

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

#[cfg(test)]
mod broken_input {
    use super::*;

    /// Any bytes are a source file, and any column a place in a line.
    #[test]
    fn no_source_bytes_are_too_broken() {
        for bytes in crate::util::damaged("\u{feff}a é 😀 ^^ab\r\n%\n".as_bytes()) {
            decode(&bytes);
            decode_counted(&bytes);
            decode_written(&bytes);
            binary(&bytes);
            as_bytes(&bytes);
        }
        for line in crate::util::broken(&["^^", "\\"], 8, 4000) {
            recode(&line);
            encode(&line);
            as_written(&line);
            columns(&line);
            for at in [0, 1, 2, 3, 5, line.len(), line.len() + 1, usize::MAX] {
                byte_of_col(&line, u32::try_from(at).unwrap_or(u32::MAX));
                col_of_byte(&line, at);
                floor(&line, at);
            }
        }
    }
}
