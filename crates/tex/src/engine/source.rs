//! Input decoding: `tex` and `pdftex` are 8-bit (tex.web § 232), XeTeX and LuaTeX read UTF-8. A decoded `String` has
//! one `char` per input character, so a column counts bytes under [`Encoding::Bytes`].

use std::borrow::Cow;
use std::cell::Cell;

use crate::engine::engines::Prints;
use crate::engine::tex::Shows;
use crate::project::config::{Encoding, Engine};

thread_local! {
    static ENCODING: Cell<Encoding> = const { Cell::new(Encoding::Utf8) };
}

pub fn shown_by(engine: Engine, format: bool) -> Shows {
    match engine.props().prints {
        Prints::All => Shows::All,
        Prints::Unicode => Shows::Unicode,
        Prints::Bytes if format => Shows::Bytes,
        Prints::Bytes => Shows::Ascii,
    }
}

pub fn encoding() -> Encoding {
    ENCODING.with(Cell::get)
}

pub fn reads_unicode() -> bool {
    encoding() != Encoding::Bytes
}

pub fn reads_kanji() -> bool {
    matches!(encoding(), Encoding::Uptex | Encoding::Euc)
}

/// Settle the encoding for the run.  [`crate::analysis::machine::Machine::analyze`]
/// calls it once the engine is known, before any source is tokenized.
pub fn set_encoding(encoding: Encoding) {
    ENCODING.with(|cell| cell.set(encoding));
}

pub fn with<R>(encoding: Encoding, f: impl FnOnce() -> R) -> R {
    crate::util::slot::within(&ENCODING, encoding, f).0
}

const REPLACEMENT: char = '\u{FFFD}';

pub fn without_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Invalid {
    pub bytes: usize,
    pub line: u32,
    pub col: u32,
}

/// Also returns what was no UTF-8. web2c's `input_line` skips a leading byte order mark
/// (texmfmp.c). Characters satex keeps for itself become any character ([`foreign`]).
pub fn decode_counted(bytes: &[u8]) -> (String, Option<Invalid>) {
    if encoding() == Encoding::Bytes {
        return (without_bom(bytes).iter().map(|&b| char::from(b)).collect(), None);
    }
    let (text, invalid) = decode_written(&legacy(bytes));
    let text = if has_jis(&text) { kanji_chars(&text).map(|(_, c)| c).collect() } else { text };
    (foreign(&text).unwrap_or(text), invalid)
}

const JIS_IN: [&str; 2] = ["\x1b$@", "\x1b$B"];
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

fn has_jis(text: &str) -> bool {
    reads_kanji() && text.contains('\x1b') && JIS_IN.iter().any(|m| text.contains(m))
}

fn legacy(bytes: &[u8]) -> Cow<'_, [u8]> {
    if encoding() != Encoding::Euc || std::str::from_utf8(bytes).is_ok() {
        return Cow::Borrowed(bytes);
    }
    [encoding_rs::EUC_JP, encoding_rs::SHIFT_JIS]
        .iter()
        .find_map(|e| e.decode_without_bom_handling_and_without_replacement(bytes))
        .map_or(Cow::Borrowed(bytes), |text| Cow::Owned(text.into_owned().into_bytes()))
}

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
                    Invalid { bytes: 0, line: out.matches('\n').count() as u32 + 1, col: columns(line) as u32 + 1 }
                });
                let (c, len) = if reads_kanji() { (char::from(tail[0]), 1) } else { sequence(tail) };
                first.bytes += len;
                out.push(c);
                rest = &tail[len..];
            }
        }
    }
}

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

pub const INF_MAX_IN_OPEN: usize = 6;

pub const DEFAULT_ENCODING: &str = "input.encoding";

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum Foreign {
    Bytes,
    Any,
    Composed,
    Normalized,
}

impl Foreign {
    pub fn encoding(name: &str) -> Option<Foreign> {
        let name: String = name.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
        let over_ascii = ["bytes", "iso8859", "latin", "windows125", "cp125", "macintosh", "macroman", "koi8"];
        match over_ascii.iter().any(|e| name.starts_with(e)) {
            true => Some(Foreign::Bytes),
            false => (name != "utf8").then_some(Foreign::Any),
        }
    }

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

#[derive(Clone, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub struct Reading {
    pub at: usize,
    pub how: Foreign,
    pub changed: bool,
}

pub fn foreign(text: &str) -> Option<String> {
    use crate::engine::tex::{UNKNOWN_ANY, reserved};
    (text.as_bytes().contains(&0xF4) && text.contains(reserved))
        .then(|| text.replace(reserved, UNKNOWN_ANY.encode_utf8(&mut [0; 4])))
}

pub fn decode(bytes: &[u8]) -> String {
    decode_counted(bytes).0
}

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
/// `text` with a carriage return that ends a line by itself written as a line feed: TeX ends a line at it, so
/// lines and columns count it. Each byte and character keeps its place.
pub fn unix_ends(text: &str) -> Cow<'_, str> {
    let lone = |b: &[u8], i: usize| b[i] == b'\r' && b.get(i + 1) != Some(&b'\n');
    if !(0..text.len()).any(|i| lone(text.as_bytes(), i)) {
        return Cow::Borrowed(text);
    }
    let mut chars = text.chars().peekable();
    let ends = std::iter::from_fn(|| {
        let c = chars.next()?;
        Some(if c == '\r' && chars.peek() != Some(&'\n') { '\n' } else { c })
    });
    Cow::Owned(ends.collect())
}

/// Why a file that is no text is none, where its first bytes say how to mend it.
pub fn not_text(bytes: &[u8]) -> &'static str {
    match bytes {
        [0xff, 0xfe, ..] | [0xfe, 0xff, ..] => "UTF-16, which TeX does not read: save it as UTF-8",
        _ => "not a text file",
    }
}

pub fn read_text(mut bytes: Vec<u8>) -> String {
    // the byte order mark comes off here alone, as TeX reads it: columns count from the first character after it
    let mark = bytes.len() - without_bom(&bytes).len();
    bytes.drain(..mark);
    String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().iter().map(|&b| char::from(b)).collect())
}

/// Whether `bytes` are an image or archive named by mistake. Compressed data holds a control byte
/// in every ninth place, so a sixteenth decides. Invalid UTF-8 says nothing, as 8-bit encodings are
/// read.
pub fn binary(bytes: &[u8]) -> bool {
    // NULs a writer padded the end with are none of the text's
    let end = bytes.iter().rposition(|&b| b != 0 && !b.is_ascii_whitespace()).map_or(0, |i| i + 1);
    let bytes = &bytes[..end];
    let control = |&&b: &&u8| b == 0x7F || b < b' ' && !b"\t\n\x0c\r".contains(&b);
    bytes.iter().filter(control).count() * 16 > bytes.len()
}

static PIPED: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();

pub fn read_piped(bytes: Vec<u8>) -> String {
    let text = read_text(bytes.clone());
    let _ = PIPED.set(bytes);
    text
}

pub fn recode_read<'t>(text: &'t str, path: Option<&std::path::Path>) -> (Cow<'t, str>, Option<Invalid>) {
    // the file's bytes: this look is no read of the run's, so it records nothing
    let path = path.filter(|p| *p != std::path::Path::new(crate::project::overlay::NO_FILE));
    let raw = path.map_or_else(|| PIPED.get().cloned(), |p| crate::project::overlay::peek_bytes(p).ok());
    let raw = raw.filter(|b| std::str::from_utf8(b).is_err() && b.len() == text.chars().count());
    match raw {
        Some(b) if text.chars().zip(&b).all(|(c, &x)| c == char::from(x)) => {
            let (text, invalid) = decode_counted(&b);
            (Cow::Owned(text), invalid)
        }
        _ => (recode(text), None),
    }
}

pub fn joined(text: &str) -> Cow<'_, str> {
    let byte = |c: char| u8::try_from(c).ok().filter(|b| !b.is_ascii());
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

fn outside(text: &str, other: fn(u8) -> char) -> Cow<'_, str> {
    let Cow::Owned(bytes) = encode(text) else { return Cow::Borrowed(text) };
    let mut out = String::with_capacity(text.len());
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
        out.extend(chunk.invalid().iter().map(|&b| other(b)));
    }
    Cow::Owned(out)
}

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

pub fn file_name(name: &str) -> Cow<'_, str> {
    outside(name, |_| REPLACEMENT)
}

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

pub fn byte_of_col(line: &str, col: u32) -> usize {
    let skip = col.saturating_sub(1) as usize;
    match encoding() {
        _ if has_jis(line) => kanji_chars(line).nth(skip).map_or(line.len(), |(at, _)| at),
        Encoding::Utf8 | Encoding::Lua | Encoding::Uptex | Encoding::Euc => {
            line.char_indices().nth(skip).map_or(line.len(), |(at, _)| at)
        }
        // A column inside a character names the character it is part of: a byte offset must start one.
        Encoding::Bytes => line.floor_char_boundary(skip),
    }
}

pub fn col_of_byte(line: &str, at: usize) -> u32 {
    let at = at.min(line.len());
    match encoding() {
        _ if has_jis(line) => {
            let before = kanji_chars(line).take_while(|&(from, _)| from <= at).count() as u32;
            before.max(1) + u32::from(at == line.len() && before > 0)
        }
        Encoding::Utf8 | Encoding::Lua | Encoding::Uptex | Encoding::Euc => {
            line[..line.floor_char_boundary(at)].chars().count() as u32 + 1
        }
        Encoding::Bytes => at as u32 + 1,
    }
}

pub fn columns(text: &str) -> usize {
    match encoding() {
        _ if has_jis(text) => kanji_chars(text).count(),
        Encoding::Utf8 | Encoding::Lua | Encoding::Uptex | Encoding::Euc => text.chars().count(),
        Encoding::Bytes => text.len(),
    }
}

#[cfg(test)]
mod written_tests {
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
                let line = jis.trim_end();
                assert_eq!((columns(line), byte_of_col(line, 2), byte_of_col(line, 6)), (6, 4, line.len() - 1));
                assert_eq!((col_of_byte(line, 4), col_of_byte(line, line.len() - 1)), (2, 6));
            });
        }
        with(Encoding::Euc, || assert_eq!((decode(&euc), decode(&sjis)), (text.into(), text.into())));
        with(Encoding::Uptex, || assert_eq!(decode(&euc[..3]), "[\u{b4}\u{c1}"));
    }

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
        with(Encoding::Utf8, || assert_eq!(as_written("\u{c3}\u{a4}"), "\u{c3}\u{a4}"));
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    #[test]
    fn no_source_bytes_are_too_broken() {
        for bytes in crate::util::damaged("\u{feff}a é 😀 ^^ab\r\n%\n".as_bytes()) {
            decode(&bytes);
            decode_counted(&bytes);
            decode_written(&bytes);
            binary(&bytes);
            as_bytes(&bytes);
        }
        for line in crate::util::broken(&["^^"], 8, 4000) {
            recode(&line);
            encode(&line);
            as_written(&line);
            columns(&line);
            for at in [0, 1, 2, 3, 5, line.len(), line.len() + 1, usize::MAX] {
                byte_of_col(&line, u32::try_from(at).unwrap_or(u32::MAX));
                col_of_byte(&line, at);
            }
        }
    }
}
