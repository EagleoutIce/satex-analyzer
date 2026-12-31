//! Concrete TeX object model: category codes, tokens, the mouth, and meanings.
//! References: The TeXbook, tex.web, xparse, ltcmd.

use crate::fixed::HashMap;
use std::borrow::Cow;
use std::fmt;
use std::rc::Rc;

use serde::{Deserialize, Serialize};

use crate::engine::builtins::Primitive;
use crate::util::seen;
pub use satex_base::fixed::NameHash;

pub type FileId = u16;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, PartialOrd, Ord)]
pub struct Span {
    pub file: FileId,
    pub line: u32,
    pub col: u32,
}

impl Span {
    pub const TAG: u32 = 1 << 31;

    /// A line with this bit set names a line of a build file by its text ([`Mouth::kept_lines`]), not by where it stands:
    /// [`kept_line`] finds it in the file.
    pub const KEPT: u32 = 1 << 31;

    pub fn tag(self) -> Option<u32> {
        (self.col & Self::TAG != 0).then_some(self.col & !Self::TAG)
    }

    pub fn new(file: FileId, line: u32, col: u32) -> Self {
        Self { file, line, col }
    }

    pub fn before(&self, line: u32, col: u32) -> bool {
        self.line < line || (self.line == line && self.col < col)
    }
}

pub mod codec {
    use crate::fixed::HashMap;
    use std::cell::RefCell;
    use std::rc::Rc;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::{Catcode, FileId, Span, Sym, Tok, Token};
    use crate::util::digest::Digest;

    pub enum Mode {
        Hash { names: super::Names, files: Vec<Rc<str>>, own: Vec<bool>, seen: Vec<Span> },
        Encode { syms: HashMap<u32, u32>, sym_order: Vec<u32>, files: HashMap<FileId, u32>, file_order: Vec<FileId> },
        Decode { syms: Vec<Sym>, files: Vec<FileId>, moved: std::sync::Arc<HashMap<Span, Span>> },
    }

    thread_local! {
        static MODE: RefCell<Option<Mode>> = const { RefCell::new(None) };
    }

    pub fn with<R>(mode: Mode, f: impl FnOnce() -> R) -> (R, Mode) {
        let (result, mode) = crate::util::slot::within(&MODE, Some(mode), f);
        (result, mode.expect("the codec mode is still in force"))
    }

    pub fn this_run() -> bool {
        MODE.with_borrow(Option::is_none)
    }

    enum Out {
        Plain,
        Text(Rc<str>),
        Index(u32),
    }

    fn sym_out(sym: Sym) -> Out {
        MODE.with(|m| match &mut *m.borrow_mut() {
            None | Some(Mode::Decode { .. }) => Out::Plain,
            Some(Mode::Hash { names, .. }) => Out::Text(names.get(sym.0 as usize).unwrap_or_default().into()),
            Some(Mode::Encode { syms, sym_order, .. }) => Out::Index(number(syms, sym_order, sym.0)),
        })
    }

    fn file_out(file: FileId) -> Out {
        MODE.with(|m| match &mut *m.borrow_mut() {
            None | Some(Mode::Decode { .. }) => Out::Plain,
            Some(Mode::Hash { files, .. }) => {
                Out::Text(files.get(file as usize).cloned().unwrap_or_else(|| Rc::from(format!("#{file}"))))
            }
            Some(Mode::Encode { files, file_order, .. }) => Out::Index(number(files, file_order, file)),
        })
    }

    const MOVED: u64 = u64::MAX;

    /// A value that caches hold very many of. A list of them is one byte string ([`pack`]) that
    /// skips serde per field.
    pub trait Packed: Sized {
        fn pack(&self, to: &mut Packer);
        fn unpack(from: &mut Unpacker) -> Option<Self>;
    }

    type Numbers<'a, K> = (&'a mut HashMap<K, u32>, &'a mut Vec<K>);

    pub struct Packer<'a> {
        bytes: Vec<u8>,
        tables: Option<(Numbers<'a, u32>, Numbers<'a, FileId>)>,
        here: Option<Span>,
    }

    impl Packer<'_> {
        pub fn num(&mut self, mut n: u64) {
            while n >= 0x80 {
                self.bytes.push(n as u8 | 0x80);
                n >>= 7;
            }
            self.bytes.push(n as u8);
        }

        pub fn signed(&mut self, n: i64) {
            self.num((n << 1 ^ n >> 63) as u64);
        }

        pub fn sym(&mut self, sym: Sym) -> u64 {
            self.tables.as_mut().map_or(sym.0, |((known, order), _)| number(known, order, sym.0)).into()
        }

        pub fn span(&mut self, at: Span) {
            match self.here.replace(at) {
                Some(last) if (last.file, last.line) == (at.file, at.line) => {
                    let step = i64::from(at.col) - i64::from(last.col);
                    self.num(((step << 1 ^ step >> 63) as u64) << 1);
                }
                _ => {
                    let file = self.tables.as_mut().map(|(_, (known, order))| number(known, order, at.file));
                    self.num(u64::from(file.unwrap_or(at.file.into())) << 1 | 1);
                    self.num(at.line.into());
                    self.num(at.col.into());
                }
            }
        }

        pub fn list<T: Packed>(&mut self, list: &[T]) {
            self.num(list.len() as u64);
            list.iter().for_each(|item| item.pack(self));
        }
    }

    pub struct Unpacker<'a> {
        bytes: &'a [u8],
        #[allow(clippy::type_complexity)]
        tables: Option<(&'a [Sym], &'a [FileId], &'a HashMap<Span, Span>)>,
        here: Span,
    }

    impl Unpacker<'_> {
        #[inline(always)]
        pub fn num(&mut self) -> Option<u64> {
            let (&first, mut rest) = self.bytes.split_first()?;
            let mut n = u64::from(first & 0x7f);
            if first >= 0x80 {
                let mut shift = 7;
                loop {
                    let (&byte, after) = rest.split_first().filter(|_| shift < 64)?;
                    n |= u64::from(byte & 0x7f) << shift;
                    (shift, rest) = (shift + 7, after);
                    if byte < 0x80 {
                        break;
                    }
                }
            }
            self.bytes = rest;
            Some(n)
        }

        #[inline(always)]
        pub fn signed(&mut self) -> Option<i64> {
            self.num().map(|n| (n >> 1) as i64 ^ -((n & 1) as i64))
        }

        #[inline]
        pub fn sym(&self, n: u64) -> Sym {
            match self.tables {
                Some((syms, ..)) => syms.get(n as usize).copied().unwrap_or(Sym(0)),
                None => Sym(n as u32),
            }
        }

        #[inline]
        pub fn span(&mut self) -> Option<Span> {
            let place = self.num()?;
            if place & 1 == 0 {
                let step = place >> 1;
                self.here.col = self.here.col.wrapping_add((step >> 1) as u32 ^ ((step & 1) as u32).wrapping_neg());
            } else {
                let (line, col) = (self.num()? as u32, self.num()? as u32);
                let file = match self.tables {
                    Some((_, files, _)) => files.get((place >> 1) as usize).copied().unwrap_or(0),
                    None => (place >> 1) as FileId,
                };
                self.here = Span { file, line, col };
            }
            match self.tables {
                Some((.., moved)) if !moved.is_empty() => moved.get(&self.here).copied(),
                _ => None,
            }
            .or(Some(self.here))
        }

        pub fn list<T: Packed>(&mut self) -> Option<Vec<T>> {
            // A byte an item at least: no length a broken file gives asks for more than it holds.
            let n = self.num().filter(|&n| n <= self.bytes.len() as u64)?;
            let mut list = Vec::with_capacity(n as usize);
            for _ in 0..n {
                list.push(T::unpack(self)?);
            }
            Some(list)
        }
    }

    pub fn pack<T: Packed>(list: &[T]) -> Vec<u8> {
        MODE.with_borrow_mut(|m| {
            crate::invariant!(!matches!(m, Some(Mode::Hash { .. })), "a packed list holds numbers of this run");
            let tables = match m {
                Some(Mode::Encode { syms, sym_order, files, file_order }) => {
                    Some(((syms, sym_order), (files, file_order)))
                }
                _ => None,
            };
            let mut to = Packer { bytes: Vec::with_capacity(4 * list.len() + 10), tables, here: None };
            to.list(list);
            to.bytes
        })
    }

    pub fn unpack_first<T: Packed>(bytes: &[u8]) -> Option<Vec<T>> {
        Unpacker { bytes, tables: None, here: Span::default() }.list()
    }

    pub fn unpack<T: Packed>(bytes: &[u8]) -> Option<Vec<T>> {
        MODE.with_borrow(|m| {
            let tables = match m {
                Some(Mode::Decode { syms, files, moved }) => Some((&syms[..], &files[..], &**moved)),
                _ => None,
            };
            let mut from = Unpacker { bytes, tables, here: Span::default() };
            from.list().filter(|_| from.bytes.is_empty())
        })
    }

    pub mod packed {
        use super::{Deserializer, Packed, Serializer, pack, unpack};

        pub fn serialize<S: Serializer, T: Packed>(list: &[T], s: S) -> Result<S::Ok, S::Error> {
            s.serialize_bytes(&pack(list))
        }

        pub fn deserialize<'de, D: Deserializer<'de>, T: Packed>(d: D) -> Result<Vec<T>, D::Error> {
            struct List<T>(std::marker::PhantomData<T>);
            impl<T: Packed> serde::de::Visitor<'_> for List<T> {
                type Value = Vec<T>;
                fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                    f.write_str("a packed list")
                }
                fn visit_bytes<E: serde::de::Error>(self, bytes: &[u8]) -> Result<Vec<T>, E> {
                    unpack(bytes).ok_or_else(|| E::custom("a packed list cut short"))
                }
            }
            d.deserialize_bytes(List(std::marker::PhantomData))
        }
    }

    impl Packed for Token {
        fn pack(&self, to: &mut Packer) {
            let word = match self.tok {
                Tok::Cs(sym) => to.sym(sym) << 2,
                Tok::Chr(c, cat) => (u64::from(c) << 5 | cat as u64) << 2 | 1,
                Tok::Param(n) => u64::from(n) << 2 | 2,
            };
            to.num(word);
            to.span(self.span);
        }

        #[inline]
        fn unpack(from: &mut Unpacker) -> Option<Token> {
            let word = from.num()?;
            let tok = match word & 3 {
                0 => Tok::Cs(from.sym(word >> 2)),
                1 => Tok::Chr(char::from_u32((word >> 7) as u32)?, Catcode::from_stored((word >> 2) as u8 & 31)?),
                _ => Tok::Param((word >> 2) as u8),
            };
            Some(Token { tok, span: from.span()? })
        }
    }

    impl crate::fixed::shared::Listed for Token {
        fn write<S: Serializer>(text: &[Token], s: S) -> Result<S::Ok, S::Error> {
            let digest = MODE.with_borrow_mut(|m| match m {
                Some(Mode::Hash { names, files, own, seen }) => Some(text_digest(text, names, files, own, seen)),
                _ => None,
            });
            match digest {
                Some(digest) => s.serialize_u64(digest),
                None => packed::serialize(text, s),
            }
        }

        fn read<'de, D: Deserializer<'de>>(d: D) -> Result<Rc<[Token]>, D::Error> {
            packed::deserialize(d).map(Rc::from)
        }
    }

    impl crate::fixed::shared::Listed for Sym {}
    impl crate::fixed::shared::Listed for super::Meaning {}
    impl crate::fixed::shared::InLists for Token {}

    fn number<K: Copy + Eq + std::hash::Hash>(known: &mut HashMap<K, u32>, order: &mut Vec<K>, key: K) -> u32 {
        let next = known.len() as u32;
        *known.entry(key).or_insert_with(|| {
            order.push(key);
            next
        })
    }

    /// A text's digest by names and paths, the same in every run. A span in an `own` file counts
    /// as [`MOVED`] and is kept in `seen`.
    pub fn text_digest(
        text: &[Token],
        names: &super::Names,
        files: &[Rc<str>],
        own: &[bool],
        seen: &mut Vec<Span>,
    ) -> u64 {
        let mut hash = Digest::new();
        hash.word(text.len() as u64);
        let mut last: Option<(FileId, bool)> = None;
        for t in text {
            match t.tok {
                Tok::Cs(sym) => hash.write(names.get(sym.0 as usize).map_or("", |n| n).as_bytes()),
                tok => hash.word(tok.word()),
            }
            let file = t.span.file;
            let moves = match last {
                Some((l, moves)) if l == file => moves,
                _ => {
                    let moves = own.get(file as usize) == Some(&true);
                    match files.get(file as usize) {
                        _ if moves => {}
                        Some(path) => hash.write(path.as_bytes()),
                        None => hash.word(file.into()),
                    }
                    last = Some((file, moves));
                    moves
                }
            };
            if moves {
                seen.push(t.span);
            }
            hash.word(if moves { MOVED } else { u64::from(t.span.line) << 32 | u64::from(t.span.col) });
        }
        hash.0
    }

    pub fn body_digest(body: &super::Body) -> Option<u64> {
        MODE.with_borrow_mut(|m| {
            let Some(Mode::Hash { names, files, own, seen }) = m else { return None };
            let kept = !own.is_empty();
            Some(body.digest().filter(|_| kept).unwrap_or_else(|| {
                let before = seen.len();
                let digest = text_digest(body, names, files, own, seen);
                if kept && seen.len() == before {
                    body.set_digest(digest);
                }
                digest
            }))
        })
    }

    #[derive(Serialize, Deserialize)]
    #[serde(rename = "Span")]
    struct SpanRepr<F> {
        file: F,
        line: u32,
        col: u32,
    }

    impl Serialize for Sym {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            match sym_out(*self) {
                Out::Plain => s.serialize_newtype_struct("Sym", &self.0),
                Out::Text(name) => s.serialize_str(&name),
                Out::Index(i) => s.serialize_newtype_struct("Sym", &i),
            }
        }
    }

    impl<'de> Deserialize<'de> for Sym {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Sym, D::Error> {
            #[derive(Deserialize)]
            #[serde(rename = "Sym")]
            struct Raw(u32);
            let Raw(n) = Raw::deserialize(d)?;
            Ok(MODE.with(|m| match &*m.borrow() {
                Some(Mode::Decode { syms, .. }) => syms.get(n as usize).copied().unwrap_or(Sym(0)),
                _ => Sym(n),
            }))
        }
    }

    impl Serialize for Span {
        fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            let (line, col) = (self.line, self.col);
            let own = MODE.with(|m| match &mut *m.borrow_mut() {
                Some(Mode::Hash { own, seen, .. }) if own.get(self.file as usize) == Some(&true) => {
                    seen.push(*self);
                    true
                }
                _ => false,
            });
            if own {
                return SpanRepr { file: "", line: 0, col: 0 }.serialize(s);
            }
            match file_out(self.file) {
                Out::Plain => SpanRepr { file: self.file, line, col }.serialize(s),
                Out::Text(path) => SpanRepr { file: &*path, line, col }.serialize(s),
                Out::Index(i) => SpanRepr { file: i, line, col }.serialize(s),
            }
        }
    }

    impl<'de> Deserialize<'de> for Span {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Span, D::Error> {
            let raw = SpanRepr::<u32>::deserialize(d)?;
            Ok(MODE.with(|m| match &*m.borrow() {
                Some(Mode::Decode { files, moved, .. }) => {
                    let file = files.get(raw.file as usize).copied().unwrap_or(0);
                    let span = Span { file, line: raw.line, col: raw.col };
                    moved.get(&span).copied().unwrap_or(span)
                }
                _ => Span { file: raw.file as FileId, line: raw.line, col: raw.col },
            }))
        }
    }
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.line, self.col)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct Sym(pub u32);

pub const ACTIVE: char = '\u{1}';

/// The code of a character satex does not know, such as a digit of an unknown `\the\count0`.
/// Like every [`reserved`] character it is satex's own: a document that spells one gets [`UNKNOWN_ANY`].
pub const UNKNOWN_CHAR: char = '\u{10FFFF}';

pub const UNKNOWN_CS: &str = "\u{2}unknown:";

pub const UNKNOWN_PREFIX: &str = "\u{2}unknown";

/// One digit, `0` to `9`, of an unknown number: what taking one token
/// from unknown digits yields (a character of category 12, tex.web § 465).
pub const UNKNOWN_DIGIT: char = '\u{10FFFE}';

/// One digit, `1` to `9`, of an unknown number: the first of a spelling
/// that `\the` and `\number` print, which never has a leading zero
/// (tex.web §§ 103, 104).
pub const UNKNOWN_NONZERO: char = '\u{10FFFB}';

pub const UNKNOWN_ANY: char = '\u{10FFFA}';

/// A line of only this character parts the texts a build file may hold: one per path that wrote it, up to `limits.meaning_set`.
pub const TEXT_OR: char = '\u{10FFF9}';

/// Parts the lines one written line may be (a join of build runs that wrote it differently): `a LINE_OR b`.
/// An empty one is no line at all.
pub const LINE_OR: char = '\u{10FFF6}';

pub const LINE_CHOICE: &str = "\u{2}line choice";

/// Opens and closes a number a run wrote that lies in an interval: `NUMBER lo..hi NUMBER` reads back as
/// unknown digits of that interval (a join of build runs that wrote 40 and 41).
pub const WRITTEN_NUMBER: char = '\u{10FFF5}';

/// A character 10 or 13 inside a line: only a file's own bytes end one (tex.web § 31, etex.ch § 1492).
const RAW_LF: char = '\u{10FFF4}';
const RAW_CR: char = '\u{10FFF3}';

/// `text` as one line of a [`Mouth`], whatever characters it holds.
pub fn raw_line(text: &str) -> String {
    text.replace('\n', RAW_LF.encode_utf8(&mut [0; 4])).replace('\r', RAW_CR.encode_utf8(&mut [0; 4]))
}

#[inline]
fn raw_char(c: char) -> char {
    match c {
        RAW_LF => '\n',
        RAW_CR => '\r',
        c => c,
    }
}

pub fn written_number(lo: i64, hi: i64) -> String {
    match lo == hi {
        true => lo.to_string(),
        false => format!("{WRITTEN_NUMBER}{lo}..{hi}{WRITTEN_NUMBER}"),
    }
}

pub fn read_written_number(s: &[char]) -> Option<((i64, i64), usize)> {
    let end = s.iter().position(|&c| c == WRITTEN_NUMBER || c == '\n')?;
    let text: String = s[..end].iter().collect();
    let (lo, hi) = text.split_once("..")?;
    let (lo, hi): (i64, i64) = (lo.parse().ok()?, hi.parse().ok()?);
    (s[end] == WRITTEN_NUMBER && lo < hi).then_some(((lo, hi), end + 1))
}

pub fn line_key(l: &str) -> &str {
    let Some(open) = l.find('{') else { return l };
    let head = l[..open].trim();
    let close = l[open..].find('}').map(|c| open + c + 1);
    if head.starts_with('\\') && head.matches('\\').count() == 1 && !head.contains(' ') {
        return close.map_or(l, |c| &l[..c]);
    }
    match close {
        Some(c) if l[c..].starts_with('{') && !l[open + 1..c].contains('{') => &l[..c],
        _ => head,
    }
}

pub fn kept_names(text: &str) -> impl Iterator<Item = u32> + '_ {
    use std::hash::BuildHasher;
    let mut nth: HashMap<&str, u32> = HashMap::default();
    text.lines().map(move |l| {
        let n = nth.entry(line_key(l)).or_default();
        *n += 1;
        NameHash.hash_one((line_key(l), *n)) as u32 | Span::KEPT
    })
}

pub fn kept_line(text: &str, named: u32) -> Option<u32> {
    kept_names(text).position(|n| n == named).map(|i| i as u32 + 1)
}

pub const UNKNOWN_LETTER: char = '\u{10FFFD}';

pub const UNKNOWN_OTHER: char = '\u{10FFFC}';

pub const UNKNOWN_HEX_LETTER: char = '\u{10FFF8}';
pub const UNKNOWN_HEX_OTHER: char = '\u{10FFF7}';

/// Unknown text of a known class written to a file: one character per class and lower bound
/// (`class * 2 + one`), read back as that text.
const WRITTEN_UNKNOWN: u32 = 0x10_FE00;

/// The last characters of plane 16 are satex's own. Only satex's tokens and the files a run wrote
/// hold one.
pub fn reserved(c: char) -> bool {
    c >= '\u{10FD00}'
}

pub fn char_of(code: i64) -> Option<char> {
    let c = match crate::engine::source::reads_kanji() && code > 0xFF {
        true => crate::engine::kanji::char_of(code)?,
        false => u32::try_from(code).ok().and_then(char::from_u32)?,
    };
    Some(if reserved(c) { UNKNOWN_ANY } else { c })
}

pub fn code_of(c: char, cat: Catcode) -> Option<i64> {
    if cat.is_kanji() { crate::engine::kanji::code_of(c) } else { Some(i64::from(u32::from(c))) }
}

const NAMED: u32 = 0x10_FF00;

/// The character a name holds for a document's `c`, so that no document spells a name of satex's own.
/// [`printed_name`] gives `c` back.
#[inline]
pub fn named_char(c: char) -> char {
    match c {
        '\0'..='\u{8}' | '\u{e}' => char::from_u32(NAMED + c as u32).expect("a private use char"),
        _ => c,
    }
}

pub fn written_unknown(class: TextClass, one: bool) -> char {
    char::from_u32(WRITTEN_UNKNOWN + u32::from(class.0 & !TextClass::HEX.0) * 2 + u32::from(one)).unwrap_or(UNKNOWN_ANY)
}

pub fn written_join(c: char) -> bool {
    c as u32 >= WRITTEN_UNKNOWN
}

pub fn written_class(c: char) -> Option<(TextClass, bool)> {
    let i = (c as u32).checked_sub(WRITTEN_UNKNOWN).filter(|i| *i < 256)?;
    Some((TextClass((i / 2) as u8), i % 2 == 1))
}

fn reads_as_written(cats: &CatcodeTable, class: TextClass) -> bool {
    let rows: [(TextClass, &str, Catcode); 6] = [
        (TextClass::DIGIT, "0123456789", Catcode::Other),
        (TextClass::SIGN, "+-.,", Catcode::Other),
        (TextClass::SPACE, " ", Catcode::Space),
        (TextClass::BRACE, "{", Catcode::Begin),
        (TextClass::BRACE, "}", Catcode::End),
        (TextClass::LETTER, "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ", Catcode::Letter),
    ];
    (rows.iter())
        .filter(|(bits, ..)| class.meets(*bits))
        .all(|(_, chars, cat)| chars.chars().all(|c| cats.cats(c) == 1 << *cat as u16))
}

#[inline]
pub fn is_unknown_char(c: char) -> bool {
    c >= UNKNOWN_HEX_OTHER && is_unknown_end(c)
}

fn is_unknown_end(c: char) -> bool {
    unknown_number_chars(c).is_some() || matches!(c, UNKNOWN_LETTER | UNKNOWN_OTHER | UNKNOWN_ANY)
}

#[inline]
pub fn is_unknown_text(c: char) -> bool {
    c >= UNKNOWN_ANY && matches!(c, UNKNOWN_LETTER | UNKNOWN_OTHER | UNKNOWN_ANY)
}

pub fn is_unknown_digit(c: char) -> bool {
    matches!(c, UNKNOWN_DIGIT | UNKNOWN_NONZERO)
}

pub fn unknown_number_chars(c: char) -> Option<&'static str> {
    match c {
        UNKNOWN_DIGIT => Some("0123456789"),
        UNKNOWN_NONZERO => Some("123456789"),
        UNKNOWN_CHAR => Some("0123456789-"),
        UNKNOWN_HEX_OTHER => Some("0123456789ABCDEFabcdef"),
        UNKNOWN_HEX_LETTER => Some("ABCDEFabcdef"),
        _ => None,
    }
}

pub fn may_equal_unknown_char(a: u32, b: u32) -> bool {
    let (letter, other) = (UNKNOWN_LETTER as u32, UNKNOWN_OTHER as u32);
    if a == UNKNOWN_ANY as u32 || b == UNKNOWN_ANY as u32 {
        return true;
    }
    let is = |c: u32, f: fn(char) -> bool| char::from_u32(c).is_some_and(f);
    let may_be = |c: u32, f: fn(char) -> bool| is(c, is_unknown_char) || is(c, f);
    if a == letter || b == letter {
        let x = if a == letter { b } else { a };
        return may_be(x, char::is_alphabetic);
    }
    if a == other || b == other {
        let x = if a == other { b } else { a };
        return may_be(x, |c| !c.is_alphabetic());
    }
    let (Some(x), Some(y)) = (char::from_u32(a), char::from_u32(b)) else { return false };
    match (unknown_number_chars(x), unknown_number_chars(y)) {
        (Some(xs), Some(ys)) => xs.chars().any(|c| ys.contains(c)),
        (Some(xs), None) => xs.contains(y),
        (None, Some(ys)) => ys.contains(x),
        (None, None) => false,
    }
}

/// What unknown text may hold: a set of token classes ordered by inclusion.
/// Digits ⊑ a number (sign, point) ⊑ a dimension (unit letters) ⊑ balanced text without control sequences ⊑ any text.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct TextClass(pub u8);

impl TextClass {
    pub const EMPTY: Self = Self(0);
    pub const DIGIT: Self = Self(1);
    pub const SIGN: Self = Self(2);
    pub const LETTER: Self = Self(4);
    pub const OTHER: Self = Self(8);
    pub const SPACE: Self = Self(16);
    pub const BRACE: Self = Self(32);
    pub const CS: Self = Self(64);
    /// Its letters and other characters are hex digits `0`–`9`, `A`–`F`,
    /// `a`–`f`: a restriction, kept only where it says something.
    pub const HEX: Self = Self(128);
    pub const WIDE: Self = Self(Self::PRINTED.0 | Self::LETTER.0);
    pub const NUMBER: Self = Self(Self::DIGIT.0 | Self::SIGN.0);
    pub const PRINTED: Self = Self(Self::NUMBER.0 | Self::OTHER.0 | Self::SPACE.0);
    pub const ANY: Self = Self(127);
    const LETTERS: [char; 8] = ['d', 's', 'l', 'o', '_', 'b', 'c', 'h'];
    pub const COUNT: usize = 256;

    pub fn new(bits: u8) -> Self {
        match bits & (Self::LETTER.0 | Self::OTHER.0) != 0 && bits & Self::CS.0 == 0 {
            true => Self(bits),
            false => Self(bits & !Self::HEX.0),
        }
    }

    pub fn hex(self) -> bool {
        self.0 & Self::HEX.0 != 0 || !self.meets(Self(Self::LETTER.0 | Self::OTHER.0 | Self::CS.0))
    }

    pub fn without(self, other: Self) -> Self {
        Self::new(self.0 & !(other.0 & !Self::HEX.0))
    }

    pub fn printed(self) -> Self {
        let mut c = self.0 & Self::PRINTED.0;
        if self.meets(Self(Self::LETTER.0 | Self::BRACE.0)) {
            c |= Self::OTHER.0;
        }
        if self.meets(Self::CS) {
            c |= Self::PRINTED.0;
        }
        let hex = self.0 & Self::HEX.0 != 0 && !self.meets(Self(Self::BRACE.0 | Self::CS.0));
        Self::new(c | if hex { Self::HEX.0 } else { 0 })
    }

    pub fn union(self, other: Self) -> Self {
        let hex = if self.hex() && other.hex() { Self::HEX.0 } else { 0 };
        Self::new((self.0 | other.0) & !Self::HEX.0 | hex)
    }

    pub fn contains(self, other: Self) -> bool {
        let bits = !Self::HEX.0;
        self.0 & other.0 & bits == other.0 & bits && (!self.hex() || other.hex())
    }

    pub fn meets(self, other: Self) -> bool {
        self.0 & other.0 & !Self::HEX.0 != 0
    }

    pub fn of(tok: Tok) -> Self {
        match tok {
            Tok::Chr(c, Catcode::Other) if c.is_ascii_digit() || is_unknown_digit(c) => Self::DIGIT,
            Tok::Chr(c, Catcode::Other) if "+-.,".contains(c) => Self::SIGN,
            Tok::Chr(c, Catcode::Other) if c == UNKNOWN_CHAR => Self::NUMBER,
            Tok::Chr(c, Catcode::Letter) if c.is_ascii_hexdigit() || c == UNKNOWN_HEX_LETTER => {
                Self(Self::LETTER.0 | Self::HEX.0)
            }
            Tok::Chr(_, Catcode::Letter) => Self::LETTER,
            Tok::Chr(_, Catcode::Space) => Self::SPACE,
            Tok::Chr(_, Catcode::Begin | Catcode::End) => Self::BRACE,
            Tok::Chr(_, Catcode::Active | Catcode::Param) => Self::CS,
            Tok::Chr(UNKNOWN_HEX_OTHER, _) => Self(Self::DIGIT.0 | Self::OTHER.0 | Self::HEX.0),
            Tok::Chr(c, _) if c.is_ascii_hexdigit() => Self(Self::OTHER.0 | Self::HEX.0),
            Tok::Chr(..) => Self::OTHER,
            _ => Self::CS,
        }
    }

    pub fn holds(self, tok: Tok) -> bool {
        self.meets(Self::of(tok))
    }

    pub fn spell(self) -> String {
        Self::LETTERS.iter().enumerate().filter(|(i, _)| self.0 & (1 << i) != 0).map(|(_, c)| *c).collect()
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut class = Self::EMPTY;
        for c in text.chars() {
            class.0 |= 1 << Self::LETTERS.iter().position(|l| *l == c)?;
        }
        Some(Self::new(class.0))
    }

    pub fn one_char(self) -> Option<Tok> {
        if self == Self::EMPTY || self.meets(Self(Self::SPACE.0 | Self::BRACE.0 | Self::CS.0)) {
            return None;
        }
        let hex = self.0 & Self::HEX.0 != 0;
        Some(match Self(self.0 & !Self::HEX.0) {
            Self::DIGIT => Tok::Chr(UNKNOWN_DIGIT, Catcode::Other),
            c if Self::NUMBER.contains(c) => Tok::Chr(UNKNOWN_CHAR, Catcode::Other),
            Self::LETTER => Tok::Chr(if hex { UNKNOWN_HEX_LETTER } else { UNKNOWN_LETTER }, Catcode::Letter),
            c if c.meets(Self::LETTER) => return None,
            c if hex && !c.meets(Self::SIGN) => Tok::Chr(UNKNOWN_HEX_OTHER, Catcode::Other),
            _ => Tok::Chr(UNKNOWN_OTHER, Catcode::Other),
        })
    }
}

#[derive(Default, Clone)]
pub struct Interner {
    /// The names up to the last fold, shared with checkpoint copies.
    base: Rc<NameTable>,
    rest: Rc<NameTable>,
    touched: Option<(Vec<u64>, Vec<Sym>)>,
    own: Rc<Vec<u64>>,
    keyed: Rc<std::collections::HashMap<NameKey, Sym, NameHash>>,
    cells: Rc<Vec<Rc<Vec<Sym>>>>,
    pub typed: Option<Rc<[Sym]>>,
}

const NO_CELL: Sym = Sym(u32::MAX);

/// Equal keys name the same name.
pub type NameKey = (KeyKind, StaticText, u64);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct StaticText(pub &'static str);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum KeyKind {
    Engine,
    FontField,
    FontParam,
    Unpinned,
    FontUnpinned,
    Code,
    AnyCode,
    Literal,
    Register,
    Box,
    Template,
}

pub const OWN_NAME: char = '\u{2}';

#[derive(Default, Clone, PartialEq, Hash, Serialize, Deserialize)]
pub struct Texts {
    text: String,
    #[serde(with = "ends")]
    ends: Vec<u32>,
}

mod ends {
    use std::borrow::Cow;

    pub fn serialize<S: serde::Serializer>(ends: &[u32], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(ends.iter().flat_map(|end| end.to_le_bytes()).collect::<Vec<_>>().as_slice())
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<u32>, D::Error> {
        let bytes: Cow<'de, [u8]> = serde_bytes::deserialize(d)?;
        Ok(bytes.as_chunks().0.iter().map(|end| u32::from_le_bytes(*end)).collect())
    }
}

impl Texts {
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    #[inline]
    pub fn get(&self, i: usize) -> Option<&str> {
        let end = *self.ends.get(i)?;
        let begin = if i == 0 { 0 } else { self.ends[i - 1] };
        self.text.get(begin as usize..end as usize)
    }

    pub fn iter(&self) -> impl Iterator<Item = &str> {
        (0..self.len()).filter_map(|i| self.get(i))
    }

    fn push(&mut self, text: &str) {
        self.text.push_str(text);
        self.ends.push(u32::try_from(self.text.len()).expect("names fit 4 GiB"));
    }
}

impl Texts {
    fn truncate(&mut self, n: usize) {
        self.ends.truncate(n);
        self.text.truncate(self.ends.last().map_or(0, |&end| end as usize));
    }

    fn alike(&self, other: &Texts) -> usize {
        let n = self.ends.len().min(other.ends.len());
        let bytes = |t: &Texts| n.checked_sub(1).map_or(0, |last| t.ends[last] as usize);
        let same = self.ends[..n] == other.ends[..n]
            && self.text.as_bytes()[..bytes(self)] == other.text.as_bytes()[..bytes(other)];
        if same { n } else { (0..n).find(|&i| self.get(i) != other.get(i)).unwrap_or(n) }
    }
}

impl<N: AsRef<str>> FromIterator<N> for Texts {
    fn from_iter<I: IntoIterator<Item = N>>(texts: I) -> Self {
        let mut all = Texts::default();
        texts.into_iter().for_each(|text| all.push(text.as_ref()));
        all
    }
}

#[derive(Default, Clone)]
pub struct NameTable {
    names: Texts,
    /// By hash. The next place tried grows with the taken ones: half a name's hash above its number plus one; 0 where free.
    index: Vec<u64>,
}

impl NameTable {
    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    #[inline]
    fn get(&self, i: usize) -> Option<&str> {
        self.names.get(i)
    }

    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.names.iter()
    }

    fn headed(&self, head: char) -> Vec<u64> {
        let (text, mut utf8) = (self.names.text.as_bytes(), [0; 4]);
        let head = head.encode_utf8(&mut utf8).as_bytes();
        let mut out = vec![0u64; self.len().div_ceil(64)];
        let mut begin = 0;
        for (i, &end) in self.names.ends.iter().enumerate() {
            out[i / 64] |= u64::from(text[begin..end as usize].starts_with(head)) << (i % 64);
            begin = end as usize;
        }
        out
    }

    #[inline]
    fn find(&self, name: &str, hash: u64) -> Result<usize, usize> {
        let mask = self.index.len() - 1;
        let (mut at, mut step) = (hash as usize & mask, 0);
        loop {
            let entry = self.index[at];
            if entry == 0 {
                return Err(at);
            }
            let i = entry as u32 as usize - 1;
            if entry >> 32 == hash >> 32 && self.get(i) == Some(name) {
                return Ok(i);
            }
            step += 1;
            at = (at + step) & mask;
        }
    }

    fn lookup(&self, name: &str) -> Option<usize> {
        if self.is_empty() {
            return None;
        }
        self.find(name, std::hash::BuildHasher::hash_one(&NameHash, name)).ok()
    }

    fn holds(&self, n: usize) -> bool {
        self.index.len() / 8 * 7 >= n
    }

    fn fit(&mut self, n: usize) {
        if !self.holds(n) {
            self.index = vec![0; (n / 7 * 8 + 8).next_power_of_two()];
            for i in 0..self.len() {
                let name = self.get(i).unwrap_or_default();
                let hash = std::hash::BuildHasher::hash_one(&NameHash, name);
                let mask = self.index.len() - 1;
                let (mut at, mut step) = (hash as usize & mask, 0);
                while self.index[at] != 0 {
                    step += 1;
                    at = (at + step) & mask;
                }
                self.index[at] = hash >> 32 << 32 | (i as u64 + 1);
            }
        }
    }

    pub fn push(&mut self, name: &str) {
        self.fit(self.len() + 1);
        let hash = std::hash::BuildHasher::hash_one(&NameHash, name);
        if let Err(at) = self.find(name, hash) {
            self.names.push(name);
            self.index[at] = hash >> 32 << 32 | self.len() as u64;
        }
    }
}

impl<N: AsRef<str>> FromIterator<N> for NameTable {
    fn from_iter<I: IntoIterator<Item = N>>(names: I) -> Self {
        let mut table = NameTable::default();
        names.into_iter().for_each(|name| table.push(name.as_ref()));
        table
    }
}

impl PartialEq for NameTable {
    fn eq(&self, other: &Self) -> bool {
        self.names == other.names
    }
}

pub mod indexed {
    use super::{NameTable, Texts};
    use serde::{Deserialize, Serialize};
    use std::borrow::Cow;

    pub fn serialize<S: serde::Serializer>(table: &NameTable, s: S) -> Result<S::Ok, S::Error> {
        let index: Vec<u8> = table.index.iter().flat_map(|entry| entry.to_le_bytes()).collect();
        (&table.names, serde_bytes::Bytes::new(&index)).serialize(s)
    }

    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<NameTable, D::Error> {
        #[derive(Deserialize)]
        struct Read<'a>(Texts, #[serde(borrow, with = "serde_bytes")] Cow<'a, [u8]>);
        let Read(names, index) = Read::deserialize(d)?;
        let index: Vec<u64> = index.as_chunks().0.iter().map(|entry| u64::from_le_bytes(*entry)).collect();
        let table = NameTable { names, index };
        // Every name placed and places left free, or a search might never end.
        let taken = table.index.iter().filter(|&&entry| entry != 0).count();
        let whole = taken == table.len() && table.holds(taken) && table.index.len().is_power_of_two();
        whole.then_some(table).ok_or_else(|| serde::de::Error::custom("the index does not fit the names"))
    }
}

impl Serialize for NameTable {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.names.serialize(s)
    }
}

impl<'de> Deserialize<'de> for NameTable {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut table = NameTable { names: Deserialize::deserialize(d)?, index: Vec::new() };
        table.fit(table.len());
        Ok(table)
    }
}

/// A copy's new names fold into the shared base past this many, plus a [`FOLD_SHARE`]th of the base.
const FOLD_AFTER: usize = 1024;
const FOLD_SHARE: usize = 16;

impl PartialEq for Interner {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.alike(other) == self.len() && self.touched == other.touched
    }
}

#[derive(Clone, Default)]
pub struct Names {
    base: Rc<NameTable>,
    rest: Rc<NameTable>,
}

impl Names {
    pub fn len(&self) -> usize {
        self.base.len() + self.rest.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    #[inline]
    pub fn get(&self, i: usize) -> Option<&str> {
        self.base.get(i).or_else(|| self.rest.get(i.checked_sub(self.base.len())?))
    }
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.base.iter().chain(self.rest.iter())
    }
    pub fn alike(&self, other: &Names) -> usize {
        let n = self.len().min(other.len());
        if !Rc::ptr_eq(&self.base, &other.base) {
            return (0..n).find(|&i| self.get(i) != other.get(i)).unwrap_or(n);
        }
        match Rc::ptr_eq(&self.rest, &other.rest) {
            true => n,
            false => self.base.len() + self.rest.names.alike(&other.rest.names),
        }
    }
    pub fn follow(&mut self, other: &Names, known: usize) {
        if !Rc::ptr_eq(&self.base, &other.base) {
            *self = Names { base: other.base.clone(), rest: Default::default() };
        }
        let rest = &mut Rc::make_mut(&mut self.rest).names;
        rest.truncate(known.saturating_sub(self.base.len()));
        (rest.len()..other.rest.len()).filter_map(|i| other.rest.get(i)).for_each(|name| rest.push(name));
    }
}

impl std::ops::Index<usize> for Names {
    type Output = str;
    fn index(&self, i: usize) -> &str {
        self.get(i).expect("a name of the interner")
    }
}

impl Serialize for Interner {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let names = self.names();
        let last = crate::fixed::shared::last_names(&names);
        let kept = last.map_or(0, |last| Some(last.len()).filter(|&n| last.alike(&names) == n).unwrap_or(0));
        let typed = self.typed.as_ref().map(|t| t.iter().map(|s| s.0).collect::<Vec<u32>>());
        (kept as u32, names.iter().skip(kept).collect::<NameTable>(), typed).serialize(s)
    }
}

impl<'de> Deserialize<'de> for Interner {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let (kept, more, typed) = <(u32, NameTable, Option<Vec<u32>>)>::deserialize(d)?;
        let mut interner = match kept {
            0 => Interner::from_table(more),
            _ => {
                let last = crate::fixed::shared::last_read::<Interner>().filter(|i| i.len() == kept as usize);
                let mut last = last.ok_or_else(|| serde::de::Error::custom("names kept from no interner"))?;
                more.iter().for_each(|name| _ = last.intern(name));
                last
            }
        };
        interner.typed = typed.map(|t| t.into_iter().map(Sym).collect());
        crate::fixed::shared::read_last(interner.clone());
        Ok(interner)
    }
}

impl Interner {
    pub fn from_names<N: AsRef<str>>(names: Vec<N>) -> Interner {
        Interner::from_table(names.into_iter().collect())
    }

    pub fn from_table(base: NameTable) -> Interner {
        let own = base.headed(OWN_NAME);
        Interner { base: Rc::new(base), own: Rc::new(own), ..Interner::default() }
    }

    #[inline]
    pub fn own(&self, sym: Sym) -> bool {
        self.own.get(sym.0 as usize / 64).is_some_and(|w| w >> (sym.0 % 64) & 1 == 1)
    }

    pub fn intern(&mut self, s: &str) -> Sym {
        let sym = match self.place(s) {
            Some(sym) => sym,
            None => {
                let sym = Sym((self.base.len() + self.rest.len()) as u32);
                if s.starts_with(OWN_NAME) {
                    let (own, i) = (Rc::make_mut(&mut self.own), sym.0 as usize);
                    own.resize(own.len().max(i / 64 + 1), 0);
                    own[i / 64] |= 1 << (i % 64);
                }
                Rc::make_mut(&mut self.rest).push(s);
                if self.rest.len() > FOLD_AFTER + self.base.len() / FOLD_SHARE {
                    let (base, rest) = (Rc::make_mut(&mut self.base), std::mem::take(&mut self.rest));
                    base.fit(base.len() + rest.len());
                    rest.iter().for_each(|name| base.push(name));
                }
                sym
            }
        };
        self.touch(sym);
        sym
    }

    pub fn is_register(&self, sym: Sym) -> bool {
        self.register_kind(sym).is_some()
    }

    /// The kind of the numbered register `sym` names.
    pub fn register_kind(&self, sym: Sym) -> Option<RegKind> {
        let text = self.name(sym).strip_prefix('\u{2}')?;
        let kind = text.trim_end_matches(|c: char| c.is_ascii_digit());
        (kind.len() < text.len()).then(|| RegKind::parse(kind.trim_end_matches('-')))?
    }

    /// The name of the numbered register, if it has one yet ([`Interner::register`]).
    pub fn register_named(&self, kind: RegKind, index: i64) -> Option<Sym> {
        self.key_sym(&(KeyKind::Register, StaticText(kind.as_str()), index as u64), None)
    }

    pub fn registered(&self, kind: &'static str, index: i64) -> bool {
        self.key_sym(&(KeyKind::Register, StaticText(kind), index as u64), None).is_some()
    }

    pub fn register(&mut self, prefix: char, kind: &'static str, index: i64) -> Sym {
        self.keyed((KeyKind::Register, StaticText(kind), index as u64), None, |t| *t = format!("{prefix}{kind}{index}"))
    }

    #[inline]
    /// `cell` places the key in the grid instead of the map; each key gets one cell and each cell one key.
    pub fn keyed(&mut self, key: NameKey, cell: Option<(usize, usize)>, name: impl FnOnce(&mut String)) -> Sym {
        if let Some(sym) = self.key_sym(&key, cell) {
            self.touch(sym);
            return sym;
        }
        let mut text = String::new();
        name(&mut text);
        let sym = self.intern(&text);
        self.keep_key(key, cell, sym);
        sym
    }

    pub fn lookup_keyed(&mut self, key: NameKey, cell: Option<(usize, usize)>, name: &str) -> Option<Sym> {
        if let Some(sym) = self.key_sym(&key, cell) {
            return Some(sym);
        }
        let sym = self.place(name)?;
        self.keep_key(key, cell, sym);
        Some(sym)
    }

    fn key_sym(&self, key: &NameKey, cell: Option<(usize, usize)>) -> Option<Sym> {
        match cell {
            Some((r, c)) => self.cells.get(r).and_then(|row| row.get(c)).copied().filter(|&s| s != NO_CELL),
            None => self.keyed.get(key).copied(),
        }
    }

    fn keep_key(&mut self, key: NameKey, cell: Option<(usize, usize)>, sym: Sym) {
        match cell {
            Some((r, c)) => {
                let rows = Rc::make_mut(&mut self.cells);
                if rows.len() <= r {
                    rows.resize_with(r + 1, Default::default);
                }
                let row = Rc::make_mut(&mut rows[r]);
                if row.len() <= c {
                    row.resize(c + 1, NO_CELL);
                }
                row[c] = sym;
            }
            None => _ = Rc::make_mut(&mut self.keyed).insert(key, sym),
        }
    }

    fn touch(&mut self, sym: Sym) {
        if let Some((seen, order)) = &mut self.touched {
            let word = sym.0 as usize / 64;
            if seen.len() <= word {
                seen.resize(word + 1, 0);
            }
            if seen[word] & (1 << (sym.0 % 64)) == 0 {
                seen[word] |= 1 << (sym.0 % 64);
                order.push(sym);
            }
        }
    }

    pub fn touches(&self) -> &[Sym] {
        self.touched.as_ref().map_or(&[][..], |(_, order)| &order[..])
    }

    pub fn record_touches(&mut self, on: bool) -> Vec<Sym> {
        let previous = std::mem::replace(&mut self.touched, on.then(|| (Vec::new(), Vec::new())));
        previous.map(|(_, order)| order).unwrap_or_default()
    }
    /// The symbol of a name the run met. Who asks reads the names ([`crate::util::seen`]).
    pub fn lookup(&self, s: &str) -> Option<Sym> {
        let found = self.place(s);
        match found {
            Some(_) => seen::note(seen::NAMES_HELD),
            None => seen::missed(s),
        }
        found
    }
    fn place(&self, s: &str) -> Option<Sym> {
        let i = self.base.lookup(s).or_else(|| Some(self.base.len() + self.rest.lookup(s)?))?;
        Some(Sym(i as u32))
    }
    pub fn name(&self, s: Sym) -> &str {
        let i = s.0 as usize;
        self.base.get(i).or_else(|| self.rest.get(i - self.base.len())).unwrap_or("?")
    }
    pub fn cs(&self, s: Sym) -> String {
        let name = self.name(s);
        let (mut out, name) = match name.strip_prefix(ACTIVE) {
            Some(rest) => (String::new(), rest),
            None => (String::from("\\"), name),
        };
        for ch in printed_name(name).chars() {
            match ch {
                '\u{0}'..='\u{1f}' => {
                    out.push_str("^^");
                    out.push(char::from(ch as u8 + 64));
                }
                '\u{7f}' => out.push_str("^^?"),
                '\u{FFFD}' => out.push_str("^^^^fffd"),
                _ => out.push(ch),
            }
        }
        out
    }

    pub fn typed_names(&self) -> Option<&[Sym]> {
        self.typed.as_deref()
    }

    pub fn len(&self) -> usize {
        seen::note(seen::NAMES);
        self.base.len() + self.rest.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn alike(&self, other: &Interner) -> usize {
        self.names().alike(&other.names())
    }

    pub fn holds(&self, other: &Interner) -> bool {
        self.alike(other) == other.len()
    }

    pub fn names(&self) -> Names {
        seen::note(seen::NAMES);
        Names { base: self.base.clone(), rest: self.rest.clone() }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Catcode {
    Escape = 0,
    Begin = 1,
    End = 2,
    Math = 3,
    Tab = 4,
    Eol = 5,
    Param = 6,
    Sup = 7,
    Sub = 8,
    Ignored = 9,
    Space = 10,
    Letter = 11,
    Other = 12,
    Active = 13,
    Comment = 14,
    Invalid = 15,
    /// `\kcatcode`s of the pTeX family, whose tokens they make kanji: ideographs, kana, other characters, Hangul and
    /// marks that join the character before them (01uptex_doc_utf8.txt, "kcatcode").
    Kanji = 16,
    Kana = 17,
    Kother = 18,
    Hangul = 19,
    Modifier = 20,
    /// `\kcatcode` 15: characters read as their UTF-8 bytes. No token has it.
    Bytes = 21,
    /// `\kcatcode` 14, upTeX's 16-bit Latin characters. No token has it.
    LatinUcs = 22,
}

pub type Cats = u32;
pub const ANY_CAT: Cats = 0xFFFF;
pub const ANY_KCAT: Cats = 0x7F_0000;

impl Catcode {
    const BY_CODE: [Catcode; 23] = {
        use Catcode::*;
        [
            Escape, Begin, End, Math, Tab, Eol, Param, Sup, Sub, Ignored, Space, Letter, Other, Active, Comment,
            Invalid, Kanji, Kana, Kother, Hangul, Modifier, Bytes, LatinUcs,
        ]
    };

    pub fn from_u8(n: u8) -> Option<Catcode> {
        Self::from_stored(n).filter(|cat| *cat <= Catcode::Invalid)
    }

    pub fn from_stored(n: u8) -> Option<Catcode> {
        Self::BY_CODE.get(n as usize).copied()
    }

    pub fn from_kcatcode(n: i64) -> Option<Catcode> {
        match n {
            14 => Some(Catcode::LatinUcs),
            15 => Some(Catcode::Bytes),
            16..=20 => Self::from_stored(n as u8),
            _ => None,
        }
    }

    pub fn kcatcode(self) -> i64 {
        match self {
            Catcode::LatinUcs => 14,
            Catcode::Bytes => 15,
            cat => cat as i64,
        }
    }

    pub fn is_kanji(self) -> bool {
        self >= Catcode::Kanji
    }

    pub fn is_kanji_token(self) -> bool {
        (Catcode::Kanji..=Catcode::Modifier).contains(&self)
    }

    pub fn is_word(self) -> bool {
        matches!(self, Catcode::Letter | Catcode::Kanji | Catcode::Kana | Catcode::Hangul)
    }

    pub fn is_text(self) -> bool {
        matches!(self, Catcode::Letter | Catcode::Other) || self.is_kanji()
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CatcodeTable {
    #[serde(with = "crate::fixed::array")]
    ascii: [Catcode; 256],
    wide: Rc<HashMap<char, Catcode>>,
    /// Whether a format has classified the letters (`load-unicode-data.tex`): a character past 255 not in
    /// `wide` is 11 where Unicode calls it a letter, else 12 as in INITEX.
    letters: bool,
    kanji: bool,
    /// Characters whose category satex could not pin down, each with its possible categories, one bit each (all for
    /// the top). tex.web has no such state. [`CatcodeTable::cat`] has no answer for them.
    unknown: Rc<std::collections::BTreeMap<char, Cats>>,
    reach: Option<(u32, u32)>,
    reach_cats: Cats,
    known: Rc<std::collections::BTreeSet<char>>,
    global: Rc<rpds::RedBlackTreeMap<char, bool>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SavedCat {
    pub cat: Catcode,
    /// [`CatcodeTable::may`] then.
    pub may: Cats,
    pub global: Option<bool>,
}

impl SavedCat {
    fn cats(self) -> Cats {
        if self.may == 0 { 1 << self.cat as u8 } else { self.may }
    }

    pub fn join(&mut self, other: SavedCat) {
        let joined = self.cats() | other.cats();
        self.may = if joined.count_ones() > 1 { joined } else { 0 };
        self.global = either_global(self.global, other.global);
    }
}

fn either_global(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    if a == b { a } else { Some(false) }
}

impl Eq for CatcodeTable {}

impl PartialEq for CatcodeTable {
    fn eq(&self, other: &Self) -> bool {
        self.ascii.iter().zip(&other.ascii).fold(true, |same, (a, b)| same & (a == b))
            && self.letters == other.letters
            && self.kanji == other.kanji
            && (Rc::ptr_eq(&self.wide, &other.wide) || self.wide == other.wide)
            && (Rc::ptr_eq(&self.unknown, &other.unknown) || self.unknown == other.unknown)
            && self.reach == other.reach
            && self.reach_cats == other.reach_cats
            && (Rc::ptr_eq(&self.known, &other.known) || self.known == other.known)
            && (Rc::ptr_eq(&self.global, &other.global) || self.global == other.global)
    }
}

impl Default for CatcodeTable {
    fn default() -> Self {
        Self::latex()
    }
}

impl CatcodeTable {
    pub fn print(&self) -> u64 {
        let CatcodeTable { ascii, wide, letters, kanji, unknown, reach, reach_cats, known, global } = self;
        let mut wide: Vec<_> = wide.iter().collect();
        wide.sort_unstable_by_key(|(c, _)| **c);
        let mut digest = crate::util::digest::Digest::new();
        digest.write(&ascii.map(|c| c as u8));
        digest.put(&(wide, letters, kanji, &**unknown, reach, reach_cats, &**known));
        digest.put(&global.iter().collect::<Vec<_>>());
        digest.0
    }

    pub fn refresh(&mut self, live: &CatcodeTable) {
        let CatcodeTable { ascii, wide, letters, kanji, unknown, reach, reach_cats, known, global } = self;
        (*ascii, *letters, *kanji, *reach, *reach_cats) =
            (live.ascii, live.letters, live.kanji, live.reach, live.reach_cats);
        if !Rc::ptr_eq(wide, &live.wide) {
            *wide = live.wide.clone();
        }
        if !Rc::ptr_eq(unknown, &live.unknown) {
            *unknown = live.unknown.clone();
        }
        if !Rc::ptr_eq(known, &live.known) {
            *known = live.known.clone();
        }
        if !Rc::ptr_eq(global, &live.global) {
            *global = live.global.clone();
        }
    }

    pub fn initex() -> Self {
        let mut ascii = [Catcode::Other; 256];
        for c in (b'a'..=b'z').chain(b'A'..=b'Z') {
            ascii[c as usize] = Catcode::Letter;
        }
        ascii[b'\\' as usize] = Catcode::Escape;
        ascii[b'%' as usize] = Catcode::Comment;
        ascii[0] = Catcode::Ignored;
        ascii[b'\r' as usize] = Catcode::Eol;
        ascii[b' ' as usize] = Catcode::Space;
        ascii[0x7f] = Catcode::Invalid;
        Self {
            ascii,
            wide: Rc::default(),
            letters: false,
            kanji: crate::engine::source::reads_kanji(),
            unknown: Rc::default(),
            reach: None,
            reach_cats: 0,
            known: Rc::default(),
            global: Rc::default(),
        }
    }

    pub fn follow_engine(&mut self) {
        self.kanji = crate::engine::source::reads_kanji();
    }

    pub fn strings() -> Self {
        let mut table = Self { ascii: [Catcode::Other; 256], ..Self::initex() };
        table.set(' ', Catcode::Space);
        table
    }

    pub fn latex() -> Self {
        let mut table = Self::initex();
        for (c, cat) in [
            ('{', Catcode::Begin),
            ('}', Catcode::End),
            ('$', Catcode::Math),
            ('&', Catcode::Tab),
            ('#', Catcode::Param),
            ('^', Catcode::Sup),
            ('_', Catcode::Sub),
            ('\t', Catcode::Space),
            ('~', Catcode::Active),
        ] {
            table.set(c, cat);
        }
        table.letters = true;
        if crate::engine::source::reads_unicode() && !table.kanji {
            for c in ('\u{80}'..='\u{ff}').filter(|c| c.is_alphabetic()) {
                table.set(c, Catcode::Letter);
            }
        }
        table
    }

    pub fn context() -> Self {
        let mut table = Self::initex();
        for (c, cat) in [
            ('{', Catcode::Begin),
            ('}', Catcode::End),
            ('$', Catcode::Math),
            ('#', Catcode::Param),
            ('\t', Catcode::Space),
            ('\x0c', Catcode::Eol),
            ('~', Catcode::Active),
            ('|', Catcode::Active),
        ] {
            table.set(c, cat);
        }
        table
    }

    pub fn ascii_low(&self) -> [u8; 128] {
        std::array::from_fn(|i| self.ascii[i] as u8)
    }

    /// The category of `c`, `None` where it may be one of several: what reads text asks this.
    #[inline]
    pub fn cat(&self, c: char) -> Option<Catcode> {
        (self.all_known() || !self.is_unknown(c)).then(|| self.get(c))
    }

    /// The category of `c` as a file has it: in a pTeX engine a character past ASCII has its `\kcatcode`, while
    /// [`CatcodeTable::cat`] is that of the byte `c`.
    #[inline]
    pub fn read(&self, c: char) -> Option<Catcode> {
        if self.kanji && !c.is_ascii() { self.kcat(c) } else { self.cat(c) }
    }

    pub fn kcat(&self, c: char) -> Option<Catcode> {
        use crate::engine::kanji::{MODE, key};
        let own = || key(c).map_or(Some(Catcode::Bytes), |key| self.cat(key));
        match self.cat(MODE)? {
            Catcode::Bytes => Some(Catcode::Bytes),
            Catcode::Kother => own().map(|cat| if cat.is_kanji_token() { cat } else { Catcode::Kother }),
            _ => own(),
        }
    }

    /// The last known category where `c` may be one of several. Fit only to print or compare.
    pub fn get(&self, c: char) -> Catcode {
        let n = c as u32;
        if n < 256 { self.ascii[n as usize] } else { self.wide.get(&c).copied().unwrap_or_else(|| self.plain(c)) }
    }

    /// The category of a character past 255 that nothing gave one. Unicode calls a number letter (`ⅷ`)
    /// alphabetic, the loader does not.
    fn plain(&self, c: char) -> Catcode {
        if self.kanji
            && let Some(cat) = crate::engine::kanji::initial(c)
        {
            return cat;
        }
        if self.letters && c.is_alphabetic() && !c.is_numeric() { Catcode::Letter } else { Catcode::Other }
    }

    pub fn set(&mut self, c: char, cat: Catcode) {
        let n = c as u32;
        if n < 256 {
            self.ascii[n as usize] = cat;
        } else if self.get(c) != cat {
            match self.plain(c) == cat {
                true => Rc::make_mut(&mut self.wide).remove(&c),
                false => Rc::make_mut(&mut self.wide).insert(c, cat),
            };
        }
        if self.unknown.contains_key(&c) {
            Rc::make_mut(&mut self.unknown).remove(&c);
        }
        if self.reaches(c) && !self.known.contains(&c) {
            Rc::make_mut(&mut self.known).insert(c);
        }
    }

    /// Where this holds, [`CatcodeTable::get`] is a guess and dispatch on it must widen.
    #[inline]
    pub fn is_unknown(&self, c: char) -> bool {
        self.may(c) != 0
    }

    pub fn all_known(&self) -> bool {
        self.reach.is_none() && self.unknown.is_empty()
    }

    pub fn cats(&self, c: char) -> Cats {
        match self.may(c) {
            0 => 1 << self.get(c) as u8,
            may => may,
        }
    }

    pub fn may(&self, c: char) -> Cats {
        let reach = self.reaches(c) && !self.known.contains(&c);
        let own = self.unknown.get(&c).copied().unwrap_or(1 << self.get(c) as u8);
        let cats = if reach { own | self.reach_cats } else { own };
        if cats.count_ones() > 1 { cats } else { 0 }
    }

    pub fn set_unknown(&mut self, c: char) {
        self.set_may(c, if crate::engine::kanji::initial(c).is_some() { ANY_KCAT } else { ANY_CAT });
    }

    pub fn set_may(&mut self, c: char, cats: Cats) {
        if let Some(cat) = (cats.count_ones() == 1).then(|| Catcode::from_stored(cats.trailing_zeros() as u8)).flatten()
        {
            return self.set(c, cat);
        }
        Rc::make_mut(&mut self.unknown).insert(c, cats);
        if self.known.contains(&c) {
            Rc::make_mut(&mut self.known).remove(&c);
        }
    }

    /// `\catcode` assigned one of `cats` through an unknown character number (tex.web § 1232): each
    /// character in `lo..=hi` is its old category or one of `cats`.
    pub fn set_reach(&mut self, lo: u32, hi: u32, cats: Cats) {
        let reach = self.reach.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi)));
        self.reach = Some(reach);
        self.reach_cats |= cats;
        let known: std::collections::BTreeSet<char> =
            self.known.iter().copied().filter(|&c| !(lo..=hi).contains(&(c as u32))).collect();
        self.known = Rc::new(known);
    }

    pub fn keep_structural(&mut self, lo: u32, hi: u32) -> bool {
        let ascii = (lo..=hi.min(255)).filter_map(char::from_u32);
        let kept: Vec<char> = ascii
            .chain(self.wide.keys().copied().filter(|c| (lo..=hi).contains(&(*c as u32))))
            .filter(|c| self.structural(*c))
            .collect();
        if !kept.is_empty() {
            Rc::make_mut(&mut self.known).extend(kept.iter().copied());
        }
        !kept.is_empty()
    }

    pub fn structural(&self, c: char) -> bool {
        !self.unknown.contains_key(&c) && !matches!(self.get(c), Catcode::Letter | Catcode::Other)
    }

    fn reaches(&self, c: char) -> bool {
        self.reach.is_some_and(|(lo, hi)| (lo..=hi).contains(&(c as u32)))
    }

    pub fn restore(&mut self, c: char, cat: Catcode, may: Cats) {
        self.set(c, cat);
        if may != 0 {
            self.set_may(c, may);
        }
    }

    pub fn take_table(&mut self, table: CatcodeTable) {
        let global = std::mem::take(&mut self.global);
        *self = CatcodeTable { global, ..table };
    }

    pub fn saved(&self, c: char) -> SavedCat {
        SavedCat { cat: self.get(c), may: self.may(c), global: self.global.get(&c).copied() }
    }

    pub fn set_global(&mut self, c: char, global: Option<bool>) {
        if self.global.get(&c).copied() != global {
            let map = Rc::make_mut(&mut self.global);
            match global {
                Some(sure) => map.insert_mut(c, sure),
                None => _ = map.remove_mut(&c),
            }
        }
    }

    /// A group that saved `old` of `c` ends (tex.web § 283). A global category stays; a path-only one may be either.
    pub fn end_group(&mut self, c: char, old: SavedCat) {
        match self.global.get(&c) {
            Some(true) => {}
            Some(false) => self.set_may(c, self.cats(c) | old.cats()),
            None => {
                self.restore(c, old.cat, old.may);
                self.set_global(c, old.global);
            }
        }
    }

    pub fn diff(&self, other: &CatcodeTable) -> Vec<(char, u8)> {
        let mut out = Vec::new();
        for (code, cat) in self.ascii.iter().enumerate() {
            if other.ascii[code] != *cat
                && let Some(c) = char::from_u32(code as u32)
            {
                out.push((c, *cat as u8));
            }
        }
        if !Rc::ptr_eq(&self.wide, &other.wide) {
            let named: std::collections::BTreeSet<char> = self.wide.keys().chain(other.wide.keys()).copied().collect();
            out.extend(named.into_iter().filter(|&c| self.get(c) != other.get(c)).map(|c| (c, self.get(c) as u8)));
        }
        out
    }

    pub fn changes(&self, other: &CatcodeTable) -> Vec<(char, Cats)> {
        self.disagreements(other).into_iter().map(|c| (c, self.cats(c))).collect()
    }

    pub fn apply_changes(&mut self, changes: &[(char, Cats)]) {
        changes.iter().for_each(|&(c, cats)| self.set_may(c, cats));
    }

    fn differs(&self, other: &CatcodeTable, c: char) -> bool {
        self.cats(c) != other.cats(c)
    }

    pub fn disagreements(&self, other: &CatcodeTable) -> Vec<char> {
        let mut out = Vec::new();
        for code in 0..256u32 {
            let c = char::from_u32(code).expect("below the surrogates");
            if self.differs(other, c) {
                out.push(c);
            }
        }
        let marked = [&self.known, &other.known];
        let mut wide: std::collections::BTreeSet<char> = marked
            .iter()
            .flat_map(|set| set.iter().copied())
            .chain(self.unknown.keys().chain(other.unknown.keys()).copied())
            .filter(|c| *c as u32 >= 256)
            .collect();
        if !Rc::ptr_eq(&self.wide, &other.wide) {
            wide.extend(self.wide.keys().chain(other.wide.keys()).copied());
        }
        for c in wide {
            if self.differs(other, c) {
                out.push(c);
            }
        }
        out
    }

    fn join_reach(&mut self, other: &CatcodeTable, widen: bool) {
        let Some((lo, hi)) = other.reach else { return };
        let reach = match self.reach {
            None => (lo, hi),
            Some((a, b)) if widen => (if lo < a { 0 } else { a }, if hi > b { char::MAX as u32 } else { b }),
            Some((a, b)) => (a.min(lo), b.max(hi)),
        };
        let candidates: Vec<char> = self.known.union(&other.known).copied().collect();
        let known: std::collections::BTreeSet<char> = candidates
            .into_iter()
            .filter(|c| !self.is_unknown(*c) && !other.is_unknown(*c) && self.get(*c) == other.get(*c))
            .collect();
        self.reach = Some(reach);
        self.reach_cats |= other.reach_cats;
        self.known = Rc::new(known);
    }

    pub fn join(&mut self, other: &CatcodeTable) {
        self.join_widen(other, false);
    }

    pub fn join_widen(&mut self, other: &CatcodeTable, widen: bool) {
        self.join_reach(other, widen);
        for c in self.disagreements(other) {
            self.set_may(c, self.cats(c) | other.cats(c));
        }
        if !Rc::ptr_eq(&self.global, &other.global) {
            let named: Vec<char> = self.global.keys().chain(other.global.keys()).copied().collect();
            for c in named {
                self.set_global(c, either_global(self.global.get(&c).copied(), other.global.get(&c).copied()));
            }
        }
    }

    pub fn apply(&mut self, deltas: &[(char, u8)]) {
        for (c, code) in deltas {
            if let Some(cat) = Catcode::from_stored(*code) {
                self.set(*c, cat);
            }
        }
    }

    pub fn at_letter(&mut self, yes: bool) {
        self.set('@', if yes { Catcode::Letter } else { Catcode::Other });
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Tok {
    Cs(Sym),
    Chr(char, Catcode),
    Param(u8),
}

impl Tok {
    pub fn word(self) -> u64 {
        match self {
            Tok::Cs(sym) => u64::from(sym.0),
            Tok::Chr(c, cat) => 1 << 62 | u64::from(c) << 8 | cat as u64,
            Tok::Param(n) => 2 << 62 | u64::from(n),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

/// Compares by value, not source, as `\ifx` needs.
impl PartialEq for Token {
    fn eq(&self, other: &Self) -> bool {
        self.tok == other.tok
    }
}

impl Eq for Token {}

pub fn group_end(toks: &[Token], from: usize) -> Option<usize> {
    let mut depth = 1usize;
    for (i, t) in toks.iter().enumerate().skip(from) {
        match t.tok {
            Tok::Chr(_, Catcode::Begin) => depth += 1,
            Tok::Chr(_, Catcode::End) => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

impl Token {
    pub fn new(tok: Tok, span: Span) -> Self {
        Self { tok, span }
    }

    /// Ambient characters hash by identity, so decisions do not depend on the date.
    pub fn key_word(self) -> u64 {
        self.span.tag().map_or_else(|| self.tok.word(), |tag| 3 << 62 | u64::from(tag))
    }
    pub fn cs(&self) -> Option<Sym> {
        match self.tok {
            Tok::Cs(s) => Some(s),
            _ => None,
        }
    }
    pub fn cat(&self) -> Option<Catcode> {
        match self.tok {
            Tok::Chr(_, c) => Some(c),
            _ => None,
        }
    }
    pub fn is_char(&self, ch: char) -> bool {
        matches!(self.tok, Tok::Chr(c, _) if c == ch)
    }
    pub fn is_cat(&self, cat: Catcode) -> bool {
        matches!(self.tok, Tok::Chr(_, c) if c == cat)
    }
    pub fn is_space(&self) -> bool {
        self.is_cat(Catcode::Space)
    }
}

pub fn detokenize(toks: &[Token], it: &Interner) -> String {
    detokenize_shown(toks, it, Shows::Ascii)
}

pub fn detokenize_shown(toks: &[Token], it: &Interner, shows: Shows) -> String {
    detokenize_by(toks, it, Some('\\'), &|c: char| c.is_alphabetic(), Selector::File { newline: None, shows })
}

pub const FROZEN: &str = "\u{4}primitive.";

pub const BACKEND: &str = "\u{4}backend.";

pub fn printed_name(name: &str) -> Cow<'_, str> {
    let name = name.strip_prefix(FROZEN).unwrap_or(name);
    if !name.as_bytes().contains(&0xF4) {
        return Cow::Borrowed(name);
    }
    let spelled = |c: char| (c as u32).checked_sub(NAMED).filter(|&i| i < 0x10).and_then(char::from_u32).unwrap_or(c);
    Cow::Owned(name.chars().map(spelled).collect())
}

/// A name satex made for its own bookkeeping (a register, a code table entry, an unknown marker).
/// It starts with a character no control sequence name can.
fn is_internal(name: &str) -> bool {
    matches!(name.chars().next(), Some('\u{1}'..='\u{8}'))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shows {
    Ascii,
    Bytes,
    Unicode,
    All,
}

impl Shows {
    fn shows(self, c: char) -> bool {
        matches!(
            (self, u32::from(c)),
            (_, 0x20..=0x7e | 0x100..)
                | (Self::All, _)
                | (Self::Bytes, 0x09..=0x0b | 0x80..)
                | (Self::Unicode, 0xa0..)
        )
    }
}

pub fn printable(c: char) -> String {
    let k = c as u32;
    if Shows::Ascii.shows(c) {
        c.to_string()
    } else if k < 0x40 {
        format!("^^{}", char::from(k as u8 + 0x40))
    } else if k < 0x80 {
        format!("^^{}", char::from(k as u8 - 0x40))
    } else {
        format!("^^{k:02x}")
    }
}

/// A token list as LuaTeX hands it to Lua (`\directlua`, `\luaescapestring`): every character as itself, never `^^X`
/// (probed: `a^^Jb` arrives as the bytes 97, 10, 98).
pub fn lua_string(toks: &[Token], it: &Interner) -> String {
    detokenize_by(toks, it, Some('\\'), &|c: char| c.is_alphabetic(), Selector::NewString)
}

#[derive(Clone, Copy)]
pub enum Selector {
    NewString,
    File { newline: Option<char>, shows: Shows },
}

pub fn detokenize_in(toks: &[Token], it: &Interner, escape: Option<char>, cats: &CatcodeTable, to: Selector) -> String {
    detokenize_by(toks, it, escape, &|c| cats.get(c) == Catcode::Letter, to)
}

fn detokenize_by(
    toks: &[Token],
    it: &Interner,
    escape: Option<char>,
    letter: &dyn Fn(char) -> bool,
    to: Selector,
) -> String {
    let mut out = String::new();
    let put = |out: &mut String, c: char| match to {
        Selector::File { newline, .. } if newline == Some(c) => out.push('\n'),
        Selector::File { shows, .. } if !shows.shows(c) => out.push_str(&printable(c)),
        _ => out.push(c),
    };
    for t in toks {
        match t.tok {
            Tok::Cs(sym) if it.name(sym).starts_with(BACKEND) => {
                if let Selector::File { .. } = to {
                    escape.into_iter().for_each(|c| put(&mut out, c));
                }
                let kind = it.name(sym)[BACKEND.len()..].split('.').next().unwrap_or_default();
                let _ = std::fmt::Write::write_fmt(&mut out, format_args!("[internal backend {kind}]"));
            }
            Tok::Cs(sym) => {
                let name = &*printed_name(it.name(sym));
                escape.into_iter().for_each(|c| put(&mut out, c));
                if name.is_empty() {
                    out.push_str("csname");
                    escape.into_iter().for_each(|c| put(&mut out, c));
                    out.push_str("endcsname ");
                    continue;
                }
                if is_internal(name) {
                    out.push_str(name);
                } else {
                    name.chars().for_each(|c| put(&mut out, c));
                }
                let mut chars = name.chars();
                let single = chars.next().filter(|_| chars.next().is_none());
                if single.is_none_or(letter) {
                    out.push(' ');
                }
            }
            Tok::Chr(c, Catcode::Param) => {
                put(&mut out, c);
                put(&mut out, c);
            }
            Tok::Chr(c, _) => put(&mut out, c),
            Tok::Param(n) => {
                out.push('#');
                out.push((b'0' + n) as char);
            }
        }
    }
    out
}

pub fn text_with_groups(toks: &[Token], it: &Interner) -> String {
    let mut out = String::new();
    for t in toks {
        match t.tok {
            Tok::Cs(sym) => {
                out.push('\\');
                out.push_str(it.name(sym));
            }
            Tok::Chr(c, Catcode::Param) => {
                out.push(c);
                out.push(c);
            }
            Tok::Chr(c, _) => out.push(c),
            Tok::Param(n) => {
                out.push('#');
                out.push((b'0' + n) as char);
            }
        }
    }
    out
}

pub fn text_of(toks: &[Token], it: &Interner) -> String {
    text_with(toks, it, |name, out| out.push_str(name))
}

pub fn label_text_of(toks: &[Token], it: &Interner) -> String {
    text_with(toks, it, |name, out| match name.trim_end() {
        "protect" => {}
        "nobreakspace" => out.push('~'),
        _ => out.push_str(name),
    })
}

fn text_with(toks: &[Token], it: &Interner, mut cs: impl FnMut(&str, &mut String)) -> String {
    let mut out = String::new();
    for t in toks {
        match t.tok {
            Tok::Cs(sym) => cs(it.name(sym), &mut out),
            Tok::Chr(_, Catcode::Begin | Catcode::End) => {}
            Tok::Chr(c, _) => out.push(c),
            Tok::Param(_) => {}
        }
    }
    out.trim().to_string()
}

/// tex.web § 479: only an other-character digit `1`..=`arity` names a parameter. Any other `#`
/// stays a `#` character.
pub fn param_ref(next: &Token, arity: u8) -> Option<u8> {
    match next.tok {
        Tok::Chr(d @ '1'..='9', Catcode::Other) if d as u8 - b'0' <= arity => Some(d as u8 - b'0'),
        _ => None,
    }
}

pub fn parameterize(tokens: Vec<Token>, arity: u8, mark: impl Fn(Sym) -> bool) -> Vec<Token> {
    let param = |t: &Token| t.is_cat(Catcode::Param) || t.cs().is_some_and(&mark);
    if !tokens.iter().any(param) {
        return tokens;
    }
    let mut out = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let token = tokens[i];
        if param(&token) {
            match tokens.get(i + 1) {
                Some(next) if param(next) => {
                    out.push(*next);
                    i += 2;
                    continue;
                }
                Some(next) if let Some(n) = param_ref(next, arity) => {
                    out.push(Token::new(Tok::Param(n), token.span));
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }
        out.push(token);
        i += 1;
    }
    out
}

pub fn brace_group(s: &str) -> Option<(&str, &str)> {
    let start = s.find('{')?;
    let mut depth = 0usize;
    for (at, c) in s[start..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    let end = start + at;
                    return Some((&s[start + 1..end], &s[end + 1..]));
                }
            }
            _ => {}
        }
    }
    None
}

fn verb_end(tail: &str) -> Option<usize> {
    let after = tail.strip_prefix("verb")?;
    let after = after.strip_prefix('*').unwrap_or(after);
    let d = after.chars().next().filter(|d| !d.is_alphabetic() && !d.is_whitespace() && *d != '*')?;
    let from = tail.len() - after.len() + d.len_utf8();
    Some(tail[from..].find(d).map_or(tail.len(), |e| from + e + d.len_utf8()))
}

/// Where a line's comment starts: its first `%` neither escaped by a `\` (The TeXbook, ch. 2) nor in a
/// `\verb` argument. Documents that give `%` another catcode are not covered, nor other verbatim readers
/// ([`real_comments`] takes the run's).
pub fn comment_start(line: &str) -> Option<usize> {
    let mut chars = line.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            '\\' => {
                if let Some(end) = verb_end(&line[at + 1..]) {
                    while chars.next_if(|(i, _)| *i < at + 1 + end).is_some() {}
                } else {
                    chars.next();
                }
            }
            '%' => return Some(at),
            _ => {}
        }
    }
    None
}

pub fn uncommented(line: &str) -> &str {
    &line[..comment_start(line).unwrap_or(line.len())]
}

pub fn uncommented_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let cut = uncommented(line).len();
        out.push_str(&line[..cut]);
        let rest = &line[cut..];
        out.extend(rest.chars().map(|c| if c == '\n' { "\n".to_string() } else { " ".repeat(c.len_utf8()) }));
    }
    out
}

/// The comments TeX reads: `(line from 1, byte of the `%`, line)`, the first `%` of each line that starts one
/// and that `verbatim(line, column)`, what a run read as text, does not hold. The one reader of directives and
/// magic comments.
pub fn real_comments(text: &str, verbatim: impl Fn(u32, u32) -> bool) -> Vec<(usize, usize, &str)> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let mut from = 0;
        while let Some(found) = comment_start(&line[from..]) {
            let at = from + found;
            if !verbatim(i as u32 + 1, crate::engine::source::col_of_byte(line, at)) {
                out.push((i + 1, at, line));
                break;
            }
            from = at + 1;
        }
    }
    out
}

pub fn comma_split(s: &str) -> Vec<String> {
    s.split(',').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum LineState {
    New,
    Skipping,
    Middle,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Mouth {
    #[serde(with = "crate::fixed::shared")]
    src: std::rc::Rc<[char]>,
    pos: usize,
    line: u32,
    col: u32,
    state: LineState,
    bytes: u8,
    kanji: bool,
    force_eof: Option<u32>,
    /// The `\endlinechar` in force when the line was read: a change later on the line affects only later lines (tex.web § 362).
    line_end: EndLineChar,
    pub last_unknown: Option<char>,
    pub undecided: Option<char>,
    pub written: Option<(TextClass, bool)>,
    pub digit: Option<char>,
    pub number: Option<(i64, i64)>,
    /// Set before a file read: a choice line ([`LINE_OR`]) reached in it gives [`LINE_CHOICE`] and clears the flag,
    /// so the line is taken apart before any of it is read.
    pub choices: bool,
    reduced: Option<(usize, Reduced)>,
    pub file: FileId,
    pub directives: Vec<Directive>,
    pub lines: Vec<LineRead>,
    reading: LineRead,
    #[serde(skip)]
    starts: std::cell::OnceCell<std::rc::Rc<[usize]>>,
    #[serde(skip)]
    origins: Option<std::rc::Rc<[Span]>>,
    pub readings: Vec<crate::engine::source::Reading>,
}

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
struct Reduced {
    c: char,
    width: usize,
    appended: bool,
    lacks: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct Looked {
    file: FileId,
    from: usize,
    end: usize,
    state: LineState,
    pub sym: Sym,
}

macro_rules! mouth_clone {
    ($($field:ident)*) => {
        impl Clone for Mouth {
            fn clone(&self) -> Self {
                Mouth { $($field: self.$field.clone(),)* }
            }

            fn clone_from(&mut self, src: &Self) {
                $(self.$field.clone_from(&src.$field);)*
            }
        }
    };
}

mouth_clone!(src pos line col state bytes kanji force_eof line_end last_unknown undecided written digit number choices reduced file directives lines reading starts origins readings);

impl std::fmt::Debug for Mouth {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let Mouth {
            src,
            pos,
            line,
            col,
            state,
            bytes,
            kanji,
            force_eof,
            line_end,
            last_unknown,
            undecided,
            written,
            digit,
            number,
            choices,
            reduced,
            file,
            directives,
            lines,
            reading,
            starts: _,
            origins: _,
            readings,
        } = self;
        let all: (&dyn std::fmt::Debug, &dyn std::fmt::Debug, &dyn std::fmt::Debug) = (
            &(src.len().saturating_sub(*pos), line, col, state, bytes, kanji, force_eof, line_end),
            &(last_unknown, undecided, written, digit, number, choices, reduced),
            &(file, directives, lines, reading, readings),
        );
        write!(f, "Mouth{all:?}")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LineRead {
    pub line: u32,
    pub comment: Option<u32>,
    pub skipped: u128,
}

pub const INPUT_ERROR: char = '\u{1}';

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Directive {
    pub span: Span,
    #[serde(deserialize_with = "directive_text")]
    pub text: std::rc::Rc<str>,
    pub stored: Option<bool>,
}

static DIRECTIVES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn directives_seen() -> bool {
    DIRECTIVES.load(std::sync::atomic::Ordering::Relaxed)
}

impl Directive {
    pub fn new(span: Span, text: std::rc::Rc<str>) -> Directive {
        DIRECTIVES.store(true, std::sync::atomic::Ordering::Relaxed);
        Directive { span, text, stored: None }
    }
}

fn directive_text<'de, D: serde::Deserializer<'de>>(d: D) -> Result<std::rc::Rc<str>, D::Error> {
    DIRECTIVES.store(true, std::sync::atomic::Ordering::Relaxed);
    <std::rc::Rc<str> as serde::Deserialize>::deserialize(d)
}

pub const DIRECTIVE: &str = "\\satex@";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct LineMark {
    pub pos: usize,
    pub line: u32,
    pub col: u32,
    pub force_eof: Option<u32>,
    pub ended: bool,
}

/// The character appended to each input line, `\endlinechar` (tex.web § 240). It makes a blank line `\par`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct EndLineChar(pub i32);

impl EndLineChar {
    /// No value satex could follow, so whether and what is appended is unknown. tex.web has no such state;
    /// this is the lattice top.
    pub const UNKNOWN: Self = Self(i32::MIN);

    pub fn is_unknown(self) -> bool {
        self.0 == Self::UNKNOWN.0
    }

    /// The character appended, if any (tex.web § 362: outside 0..=255 nothing is). Ask
    /// [`EndLineChar::is_unknown`] first; `None` also means unknown.
    pub fn char(self) -> Option<char> {
        u8::try_from(self.0).ok().map(char::from)
    }

    pub fn join(self, other: Self) -> Self {
        if self == other { self } else { Self::UNKNOWN }
    }
}

impl Default for EndLineChar {
    fn default() -> Self {
        EndLineChar(13)
    }
}

impl Mouth {
    pub fn new(src: &str, file: FileId) -> Self {
        use crate::engine::source::{joined, unix_ends};
        Self::shared(unix_ends(&joined(src)).chars().collect::<Vec<_>>().into(), 0, file)
    }

    pub fn within_line(src: &str, state: LineState) -> Self {
        Self { state, col: 2, ..Self::new(src, 0) }
    }

    pub fn state(&self) -> LineState {
        self.state
    }

    pub fn shared(src: std::rc::Rc<[char]>, pos: usize, file: FileId) -> Self {
        Self {
            src,
            pos,
            line: 1,
            col: 1,
            state: LineState::New,
            force_eof: None,
            line_end: EndLineChar::default(),
            last_unknown: None,
            undecided: None,
            written: None,
            digit: None,
            number: None,
            choices: false,
            reduced: None,
            bytes: 0,
            kanji: false,
            file,
            directives: Vec::new(),
            lines: Vec::new(),
            reading: LineRead::default(),
            starts: Default::default(),
            origins: None,
            readings: Vec::new(),
        }
    }

    fn line_span(&self) -> (usize, usize) {
        let end = self.src[self.pos..].iter().position(|&c| c == '\n').map_or(self.src.len(), |e| self.pos + e);
        (self.pos, end)
    }

    pub fn line_choices(&self) -> Option<Vec<String>> {
        if self.state != LineState::New || self.col != 1 {
            return None;
        }
        let (from, to) = self.line_span();
        let line = &self.src[from..to];
        line.contains(&LINE_OR).then(|| line.split(|&c| c == LINE_OR).map(|s| s.iter().collect()).collect())
    }

    pub fn types_next(&self, cats: &CatcodeTable) -> bool {
        self.col != 1
            && self.force_eof.is_none()
            && self.reduced.is_none()
            && self.bytes == 0
            && self.peek_at(0).is_some_and(|c| {
                if matches!(c, '\n' | '\r') {
                    return self.state == LineState::Middle
                        && self.line_end.char().is_some_and(|c| cats.cat(c) == Some(Catcode::Eol));
                }
                c < Self::PRIVATE
                    && match cats.read(c) {
                        Some(Catcode::Letter | Catcode::Other) => c != ' ',
                        Some(Catcode::Space) => self.state == LineState::Middle && !self.line_ends_at(self.pos),
                        _ => false,
                    }
            })
    }

    fn cat_at(&self, cats: &CatcodeTable, at: usize) -> Option<(char, Catcode)> {
        let c = self.src.get(at).copied().filter(|c| (' '..Self::PRIVATE).contains(c))?;
        Some((c, cats.read(c)?)).filter(|c| c.1 != Catcode::Sup && !c.1.is_kanji())
    }

    pub fn looked(&self, cats: &CatcodeTable, it: &Interner) -> Option<Looked> {
        if self.force_eof.is_some() || self.reduced.is_some() || self.bytes > 0 || self.line_choices().is_some() {
            return None;
        }
        let plain = |at: usize| self.cat_at(cats, at);
        if plain(self.pos)?.1 != Catcode::Escape {
            return None;
        }
        let (c, cat) = plain(self.pos + 1)?;
        let mut name = smallvec::SmallVec::<[u8; 64]>::new();
        let mut push = |c: char| name.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        push(c);
        let mut end = self.pos + 2;
        let state = match cat {
            Catcode::Letter => {
                while let Some((c, Catcode::Letter)) = plain(end) {
                    push(c);
                    end += 1;
                }
                if self.line_ends_at(end) {
                    let adds = |e: char| cats.cat(e).is_none_or(|k| k == Catcode::Letter);
                    if self.col == 1 || self.line_end.is_unknown() || self.line_end.char().is_some_and(adds) {
                        return None;
                    }
                } else {
                    plain(end)?;
                }
                LineState::Skipping
            }
            Catcode::Space if self.line_ends_at(self.pos + 1) => return None,
            Catcode::Space => LineState::Skipping,
            _ => LineState::Middle,
        };
        let sym = it.lookup(std::str::from_utf8(&name).ok()?)?;
        Some(Looked { file: self.file, from: self.pos, end, state, sym })
    }

    pub fn holds_arguments(
        &self,
        l: Looked,
        n: u8,
        cats: &CatcodeTable,
        it: &Interner,
        plain: impl Fn(Sym) -> bool,
    ) -> bool {
        let mut at = l.end;
        let cat = |at: usize| self.cat_at(cats, at).map(|c| c.1).filter(|_| !self.line_ends_at(at));
        let name = |at: &mut usize| {
            let from = *at + 1;
            *at = from + 1;
            if cat(from)? == Catcode::Letter {
                while cat(*at)? == Catcode::Letter {
                    *at += 1;
                }
            }
            let name: smallvec::SmallVec<[u8; 64]> =
                self.src[from..*at].iter().flat_map(|c| c.to_string().into_bytes()).collect();
            it.lookup(std::str::from_utf8(&name).ok()?).is_none_or(&plain).then_some(())
        };
        let mut argument = || {
            while cat(at)? == Catcode::Space {
                at += 1;
            }
            let mut depth = 0u32;
            loop {
                match cat(at)? {
                    Catcode::Escape => name(&mut at)?,
                    Catcode::Begin => (depth, at) = (depth + 1, at + 1),
                    Catcode::End => (depth, at) = (depth.checked_sub(1)?, at + 1),
                    Catcode::Letter | Catcode::Other => at += 1,
                    Catcode::Space | Catcode::Math | Catcode::Tab | Catcode::Sub if depth > 0 => at += 1,
                    _ => return None,
                }
                if depth == 0 {
                    return Some(());
                }
            }
        };
        (0..n).all(|_| argument().is_some())
    }

    pub fn take_looked(&mut self, l: Looked, end_line: EndLineChar) -> Option<Token> {
        if (l.file, l.from) != (self.file, self.pos) {
            return None;
        }
        if self.col == 1 {
            self.line_end = end_line;
        }
        let span = self.here();
        self.take(l.end - l.from);
        self.state = l.state;
        Some(Token::new(Tok::Cs(l.sym), span))
    }

    const PRIVATE: char = '\u{E000}';

    pub fn typed_run(&mut self, cats: &CatcodeTable, stop: &str, out: &mut String) -> u32 {
        let typed = |c: &char| {
            ('!'..Self::PRIVATE).contains(c)
                && matches!(cats.read(*c), Some(Catcode::Letter | Catcode::Other))
                && !stop.contains(*c)
        };
        if self.col == 1
            || self.state != LineState::Middle
            || self.force_eof.is_some()
            || self.reduced.is_some()
            || self.bytes > 0
        {
            return 0;
        }
        let spaced = cats.cat(' ') == Some(Catcode::Space);
        let (from, mut read) = (self.pos, 0);
        loop {
            let space = usize::from(spaced && self.peek_at(0) == Some(' '));
            let Some(c) = self.peek_at(space).filter(typed) else { break };
            out.extend((space == 1).then_some(' ').into_iter().chain([c]));
            self.pos += space + 1;
            read += 1;
        }
        self.col += (self.pos - from) as u32;
        read
    }

    pub fn put_line(&mut self, text: &str) {
        let (from, to) = self.line_span();
        let mut chars: Vec<char> = Vec::with_capacity(self.src.len() + text.len());
        chars.extend_from_slice(&self.src[..from]);
        chars.extend(text.chars());
        chars.extend_from_slice(&self.src[to..]);
        self.src = chars.into();
        self.starts = Default::default();
    }

    pub fn text_since(&self, line: u32, col: u32) -> String {
        self.chars_since(line, col).iter().collect()
    }

    pub fn read_since_holds(&self, line: u32, col: u32, text: &str) -> bool {
        let read = self.chars_since(line, col);
        match text.chars().count() {
            0 => true,
            n => read.windows(n).any(|w| w.iter().copied().eq(text.chars())),
        }
    }

    pub fn read_at(&self, line: u32, col: u32, text: &str) -> bool {
        let mut read = self.chars_since(line, col).iter().copied();
        text.chars().all(|c| read.next() == Some(c))
    }

    fn chars_since(&self, line: u32, col: u32) -> &[char] {
        let end = self.pos.min(self.src.len());
        let starts = self.starts.get_or_init(|| {
            std::iter::once(0).chain(self.src.iter().enumerate().filter(|c| *c.1 == '\n').map(|(i, _)| i + 1)).collect()
        });
        let start = match line.checked_sub(1).map(|i| i as usize) {
            None => 0,
            Some(i) => match starts.get(i) {
                None => return &[],
                Some(&first) => {
                    let next = starts.get(i + 1).copied().unwrap_or(self.src.len());
                    (first + col.saturating_sub(1) as usize).min(next.max(first))
                }
            },
        };
        if start >= end { &[] } else { &self.src[start..end] }
    }

    pub fn position(&self) -> (u32, u32) {
        (self.line, self.col)
    }

    pub fn line_mark(&self) -> Option<LineMark> {
        let ended = self.pos >= self.src.len() || self.force_eof.is_some_and(|line| self.line > line);
        (self.col == 1 || ended).then_some(LineMark {
            pos: self.pos,
            line: self.line,
            col: self.col,
            force_eof: self.force_eof,
            ended,
        })
    }

    /// [`Mouth::line_mark`], or the next line's start when the rest of this line makes no token under `cats`
    /// (ignored characters, trailing spaces, a comment): standing there reads the same tokens. expl3 code ends every line so.
    pub fn quiet_line_mark(&self, cats: &CatcodeTable) -> Option<LineMark> {
        if let Some(mark) = self.line_mark() {
            return Some(mark);
        }
        if self.force_eof.is_some() || self.line_end.is_unknown() {
            return None;
        }
        let mut at = self.pos;
        let mut comment = false;
        while let Some(&c) = self.src.get(at) {
            if c == '\n' || c == '\r' {
                break;
            }
            if comment {
                at += 1;
                continue;
            }
            let cat = cats.cat(c).filter(|_| c != '^')?;
            match cat {
                Catcode::Ignored => at += 1,
                _ if c == ' ' && self.line_ends_at(at) => at += 1,
                Catcode::Comment => {
                    let text: String = self.src[at + 1..].iter().take(DIRECTIVE.len()).collect();
                    if text == DIRECTIVE {
                        return None;
                    }
                    (comment, at) = (true, at + 1);
                }
                _ => return None,
            }
        }
        let quiet = comment
            || self.line_end.char().is_none_or(|e| match cats.cat(e) {
                Some(Catcode::Ignored | Catcode::Comment | Catcode::Invalid) => true,
                Some(Catcode::Space) => self.state != LineState::Middle,
                Some(Catcode::Eol) => self.state == LineState::Skipping,
                _ => false,
            });
        if !quiet {
            return None;
        }
        let pos = match (self.src.get(at)?, self.src.get(at + 1)) {
            ('\r', Some('\n')) => at + 2,
            ('\n', _) => at + 1,
            _ => return None,
        };
        Some(LineMark { pos, line: self.line + 1, col: 1, force_eof: self.force_eof, ended: pos >= self.src.len() })
    }

    pub fn file(src: &str, file: FileId) -> Self {
        match src.ends_with(['\n', '\r']) || src.is_empty() {
            true if !src.is_empty() => Mouth::new(src, file),
            _ => Mouth::new(&format!("{src}\n"), file),
        }
    }

    /// The lines not yet read are read `how`, not as satex reads: whether that changes any. Kept with the mouth: the
    /// file's text alone no longer says what is read of it.
    pub fn read_as(&mut self, how: crate::engine::source::Foreign) -> bool {
        let line = self.src[self.pos..].iter().take_while(|c| self.col > 1 && !matches!(c, '\n' | '\r')).count();
        self.read_from(self.pos + line, how)
    }

    fn read_from(&mut self, at: usize, how: crate::engine::source::Foreign) -> bool {
        let rest = self.src.get(at..).and_then(|rest| how.blur(rest));
        let changed = rest.is_some();
        if self.readings.last().is_none_or(|r| (r.at, r.how) != (at, how)) {
            self.readings.push(crate::engine::source::Reading { at, how, changed });
        }
        if let Some(rest) = rest {
            self.src = self.src[..at].iter().copied().chain(rest).collect();
        }
        changed
    }

    /// A line left before its end counts as read without a comment, which no incremental plugin trusts.
    fn end_read(&mut self, whole: bool) {
        let read = std::mem::take(&mut self.reading);
        self.lines.push(LineRead { line: self.line, comment: read.comment.filter(|_| whole), ..read });
    }

    pub fn note_partial_line(&mut self) {
        if self.col > 1 {
            self.lines.push(LineRead { line: self.line, comment: None, ..self.reading });
        }
    }

    pub fn seek(&mut self, mark: LineMark) {
        if self.col > 1 {
            self.end_read(false);
        }
        self.pos = mark.pos.min(self.src.len());
        self.line = mark.line;
        self.col = mark.col;
        self.force_eof = mark.force_eof;
    }

    pub fn named_par(&self, t: Token, par: Sym, it: &mut Interner) -> Token {
        match self.state == LineState::New && t.tok == Tok::Cs(it.intern("par")) {
            true => Token::new(Tok::Cs(par), t.span),
            false => t,
        }
    }

    /// Where a lookahead that gave back `toks` left this mouth, as if at their line's start: read from there under
    /// `cats`, it reads them and stands as it stands now.
    pub fn unpeeked(
        &self,
        toks: &[Token],
        cats: &CatcodeTable,
        it: &mut Interner,
        end: EndLineChar,
    ) -> Option<LineMark> {
        let line = toks.first().filter(|t| t.span.file == self.file && self.force_eof.is_none())?.span.line;
        let back = self.line.checked_sub(line)? as usize;
        let newlines = self.src[..self.pos.min(self.src.len())].iter().enumerate().rev().filter(|(_, c)| **c == '\n');
        let pos = match newlines.map(|(i, _)| i + 1).nth(back) {
            Some(pos) => pos,
            None if line == 1 => 0,
            None => return None,
        };
        let mark = LineMark { pos, line, col: 1, force_eof: None, ended: false };
        let mut again = Mouth { directives: Vec::new(), ..self.clone() };
        again.rewind(mark);
        for t in toks {
            let read = again.next_with(cats, it, end)?;
            if (read.tok, read.span) != (t.tok, t.span) {
                return None;
            }
        }
        let flags = (again.last_unknown, again.undecided, again.written, again.digit);
        ((again.pos, again.line, again.col, again.state, again.line_end)
            == (self.pos, self.line, self.col, self.state, self.line_end)
            && flags == (None, None, None, None)
            && again.directives.is_empty())
        .then_some(mark)
    }

    pub fn rewind(&mut self, mark: LineMark) {
        self.reading = LineRead::default();
        (self.pos, self.line, self.col, self.force_eof) = (mark.pos, mark.line, mark.col, mark.force_eof);
    }

    /// This mouth reading what `fresh` reads, which begins with what it has read; else the line where they differ.
    /// A begun line counts whole: TeX buffers it (tex.web § 31), and a token may look past its end (`\use`).
    /// The new text is read as this mouth was told to read ([`Mouth::read_as`]). Told so in vain in one text and not in
    /// the other, a full run says another row of the command: the file differs from its first line.
    pub fn retext(&self, fresh: &Mouth) -> Result<Self, u32> {
        let mut told = std::borrow::Cow::Borrowed(fresh);
        for r in &self.readings {
            if told.to_mut().read_from(r.at, r.how) != r.changed {
                return Err(1);
            }
        }
        let fresh = &*told;
        let begun = self.pos > 0 && self.src.get(self.pos - 1).is_some_and(|&c| c != '\n');
        let held = match begun {
            true => self.src[self.pos..].iter().position(|&c| c == '\n').map_or(self.src.len(), |i| self.pos + i + 1),
            false => self.pos,
        };
        match self.src[..held].iter().zip(fresh.src.iter()).position(|(a, b)| a != b) {
            None if fresh.src.len() >= held => {
                let read = Mouth { src: fresh.src.clone(), starts: Default::default(), ..self.clone() };
                let kept = read.origins.as_ref().is_some_and(|o| o.iter().any(|at| at.line & Span::KEPT != 0));
                Ok(if kept { read.kept_lines() } else { read })
            }
            at => {
                let at = at.unwrap_or(fresh.src.len());
                Err(1 + self.src[..at].iter().filter(|&&c| c == '\n').count() as u32)
            }
        }
    }

    pub fn retext_past(&self, fresh: &Mouth, line: u32) -> Option<Self> {
        let past = |src: &[char]| {
            let ends = src.iter().enumerate().filter(|&(_, &c)| c == '\n').map(|(i, _)| i + 1);
            ends.take(line as usize).last().filter(|_| line > 0)
        };
        let (was, now) = (past(&self.src)?, past(&fresh.src)?);
        let moved = |at: usize| at.checked_sub(was).map(|at| at + now);
        let reduced = match self.reduced {
            Some((at, r)) => Some((moved(at)?, r)),
            None => None,
        };
        (self.readings.is_empty() && self.line > line && self.src[was..] == fresh.src[now..]).then_some(())?;
        Some(Mouth {
            src: fresh.src.clone(),
            pos: moved(self.pos)?,
            reduced,
            starts: Default::default(),
            ..self.clone()
        })
    }

    pub fn end_input(&mut self) {
        self.force_eof.get_or_insert(self.line);
    }

    pub fn left(&self) -> usize {
        self.src.len().saturating_sub(self.pos)
    }

    pub fn ending(&self) -> bool {
        self.force_eof.is_some()
    }

    pub fn pending_eof(&self) -> bool {
        self.force_eof.is_some_and(|line| line >= self.line)
    }

    /// Hands the pending flag to this mouth. A file from `start_input` ends after its first line; a pseudo file
    /// yields nothing (tex.web § 362, etex.ch § 362).
    pub fn inherit_eof(&mut self, asks_first_line: bool) {
        self.force_eof = Some(match asks_first_line {
            true => self.line.saturating_sub(1),
            false => self.line,
        });
    }

    pub fn release_eof(&mut self) {
        self.force_eof = None;
    }

    pub fn source(&self) -> &std::rc::Rc<[char]> {
        &self.src
    }

    pub fn offset(&self) -> usize {
        self.pos
    }

    pub fn text(&self) -> &std::rc::Rc<[char]> {
        &self.src
    }

    pub fn since(&self, line: u32, col: u32) -> String {
        let end = self.pos.min(self.src.len());
        let mut start = end;
        let mut at = self.line;
        while start > 0 && at >= line {
            if self.src[start - 1] == '\n' {
                if at == line {
                    break;
                }
                at -= 1;
            }
            start -= 1;
        }
        let from = (start + col.saturating_sub(1) as usize).min(end);
        self.src[from..end].iter().collect()
    }

    pub fn here(&self) -> Span {
        self.placed(self.line, self.col)
    }

    pub fn line_of_text(&self) -> u32 {
        self.line
    }

    fn placed(&self, line: u32, col: u32) -> Span {
        match self.origins.as_ref().and_then(|o| o.get(line as usize - 1).or(o.last())) {
            Some(at) => Span::new(at.file, at.line, at.col + col - 1),
            None => Span::new(self.file, line, col),
        }
    }

    pub fn next_typed(&self) -> Option<Span> {
        let (mut line, mut col, mut comment) = (self.line, self.col, false);
        for &c in self.src.get(self.pos..)? {
            match c {
                '\n' => (line, col, comment) = (line + 1, 0, false),
                '%' => comment = true,
                c if !comment && !c.is_whitespace() => return Some(self.placed(line, col)),
                _ => {}
            }
            col += 1;
        }
        None
    }

    pub fn from_origins(mut self, origins: std::rc::Rc<[Span]>) -> Self {
        self.origins = Some(origins);
        self
    }

    pub fn kept_lines(self) -> Self {
        let text: String = self.src.iter().collect();
        let file = self.file;
        self.from_origins(kept_names(&text).map(|line| Span::new(file, line, 1)).collect())
    }

    pub fn tex_line(&self) -> u32 {
        let (at, ended) = (self.tex_here(), self.tex_here() != self.here());
        if at.line & Span::KEPT == 0 { at.line } else { self.line - u32::from(ended) }
    }

    pub fn tex_here(&self) -> Span {
        let ended = self.col == 1 && self.line > 1 && self.pos > 0 && self.src.get(self.pos - 1) == Some(&'\n');
        if !ended {
            return self.here();
        }
        let start = self.src[..self.pos - 1].iter().rposition(|&c| c == '\n').map_or(0, |i| i + 1);
        self.placed(self.line - 1, (self.pos - start) as u32)
    }

    pub fn read(&self) -> (usize, usize) {
        (self.pos, self.src.len())
    }

    fn bump(&mut self) -> Option<char> {
        let c = *self.src.get(self.pos)?;
        self.pos += 1;
        if c == '\n' {
            self.end_read(true);
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }

    fn note_directive(&mut self, comment: Span, start: usize) {
        let body = &self.src[start..self.pos];
        let lead = body.iter().take_while(|c| **c == ' ' || **c == '\t').count();
        let rest = &body[lead..];
        if !rest.contains(&'\u{1}')
            && rest.len() >= DIRECTIVE.len()
            && rest.iter().zip(DIRECTIVE.chars()).all(|(a, b)| *a == b)
        {
            let col = comment.col + 1 + u32::try_from(lead).unwrap_or(0);
            let text = rest[DIRECTIVE.len()..].iter().collect::<String>();
            self.directives.push(Directive::new(Span::new(self.file, comment.line, col), text.into()));
        }
    }

    fn peek_at(&self, k: usize) -> Option<char> {
        self.src.get(self.pos + k).copied()
    }

    fn sup_escape_at(&self, at: usize, cats: &CatcodeTable, name: bool) -> Option<Reduced> {
        if let Some((p, reduced)) = self.reduced
            && p == at
        {
            return Some(reduced);
        }
        let first = self.src.get(at).copied()?;
        let mut cur = raw_char(first);
        if self.src.get(at + 1).copied()? != first || cats.cat(cur) != Some(Catcode::Sup) {
            return None;
        }
        let line = &self.src
            [..self.src[at..].iter().position(|c| matches!(c, '\n' | '\r')).map_or(self.src.len(), |n| at + n)];
        let limit = line.iter().rposition(|c| *c != ' ').map_or(0, |n| n + 1);
        let get = |i: usize| match i.cmp(&limit) {
            std::cmp::Ordering::Less => Some(raw_char(line[i])),
            std::cmp::Ordering::Equal if self.line_end.is_unknown() => Some(UNKNOWN_ANY),
            std::cmp::Ordering::Equal => self.line_end.char(),
            std::cmp::Ordering::Greater => None,
        };
        let hex = |from: usize, n: usize| {
            (from..from + n).try_fold(0, |v, i| {
                let d = get(i).filter(|x| x.is_ascii_digit() || ('a'..='f').contains(x))?;
                Some(v * 16 + d.to_digit(16)?)
            })
        };
        use crate::text::Encoding;
        let encoding = crate::engine::source::encoding();
        let (mut loc, mut lacks) = (at + 1, 0);
        while cats.cat(cur) == Some(Catcode::Sup)
            && loc < limit
            && raw_char(line[loc]) == cur
            && let Some(a) = get(loc + 1)
        {
            let carets = (2..6).take_while(|n| line.get(loc + n - 1).is_some_and(|&c| raw_char(c) == cur)).count() + 2;
            let digits = match encoding {
                Encoding::Bytes | Encoding::Uptex | Encoding::Euc => 2,
                Encoding::Utf8 => (2..=carets).rev().find(|n| *n == 2 || loc + 2 * n - 4 <= limit).unwrap_or(2),
                Encoding::Lua => carets & !1,
            };
            let c = match hex(loc + digits - 1, digits) {
                // No text here holds a surrogate, or LuaTeX's characters past U+10FFFF.
                Some(n) if n <= 0x10_FFFF || encoding == Encoding::Lua => char_of(n.into()).unwrap_or(UNKNOWN_ANY),
                Some(_) => break,
                None => {
                    if encoding == Encoding::Lua && digits > 2 {
                        lacks = digits;
                        if name {
                            loc += 2;
                            continue;
                        }
                    }
                    let c = match a as u32 {
                        _ if a == UNKNOWN_ANY => a,
                        n @ 0..0x80 => char::from_u32(n ^ 0x40).unwrap_or(a),
                        _ => break,
                    };
                    (cur, loc) = (c, loc + 2);
                    continue;
                }
            };
            (cur, loc) = (c, loc + 2 * digits - 1);
        }
        let width = loc.min(limit) - at;
        (loc > at + 1).then_some(Reduced { c: cur, width, appended: loc > limit, lacks })
    }

    fn take_reduced(&mut self, Reduced { c, width, appended, lacks }: Reduced) -> char {
        match lacks {
            0 => {}
            6 => self.input_error(self.here(), "^^^^^^ needs six hex digits"),
            _ => self.input_error(self.here(), "^^^^ needs four hex digits"),
        }
        self.take(width);
        if appended {
            self.line_end = EndLineChar(-1);
        }
        c
    }

    fn input_error(&mut self, at: Span, error: &str) {
        self.directives.push(Directive::new(at, format!("{INPUT_ERROR}{error}").into()));
    }

    fn line_ends_at(&self, at: usize) -> bool {
        self.src[at.min(self.src.len())..].iter().find(|c| **c != ' ').is_some_and(|c| matches!(c, '\n' | '\r'))
    }

    fn skip_trailing_spaces(&mut self) {
        if self.peek_at(0) == Some(' ') && self.line_ends_at(self.pos) {
            while self.peek_at(0) == Some(' ') {
                self.bump();
            }
        }
    }

    pub fn skip_line(&mut self) -> Option<(u32, u32)> {
        if self.col == 1 {
            return None;
        }
        let from = (self.line, self.col);
        self.rest_of_line();
        self.end_line();
        self.state = LineState::New;
        Some(from)
    }

    fn rest_of_line(&mut self) {
        while self.peek_at(0).is_some_and(|n| !matches!(n, '\n' | '\r')) {
            self.bump();
        }
    }

    fn end_line(&mut self) {
        if self.peek_at(0) == Some('\r') && self.peek_at(1) == Some('\n') {
            self.bump();
        }
        self.bump();
    }

    fn take(&mut self, count: usize) {
        for _ in 0..count {
            self.bump();
        }
    }

    fn char_here(&self, c: char, cats: &CatcodeTable) -> (char, Option<Catcode>, u8) {
        let c = raw_char(c);
        match cats.read(c) {
            Some(Catcode::Bytes) => {
                let byte = char::from(c.encode_utf8(&mut [0; 4]).as_bytes()[usize::from(self.bytes)]);
                (byte, cats.cat(byte), self.bytes + 1)
            }
            Some(Catcode::LatinUcs) => (UNKNOWN_ANY, Some(Catcode::Other), 0),
            cat => (c, cat, 0),
        }
    }

    fn read_char(&mut self, cats: &CatcodeTable) -> Option<(char, Option<Catcode>)> {
        let c = self.peek_at(0)?;
        let (read, cat, bytes) = self.char_here(c, cats);
        self.bytes = if usize::from(bytes) == raw_char(c).len_utf8() { 0 } else { bytes };
        if self.bytes == 0 {
            self.bump();
        }
        Some((read, cat))
    }

    fn read_cs_name(&mut self, cats: &CatcodeTable, it: &mut Interner) -> Sym {
        self.read_cs_name_inner(cats, it).unwrap_or_else(|| it.intern(""))
    }

    fn read_cs_name_inner(&mut self, cats: &CatcodeTable, it: &mut Interner) -> Option<Sym> {
        self.kanji = false;
        let (first, cat) = match self.sup_escape_at(self.pos, cats, true) {
            Some(reduced) => {
                let c = self.take_reduced(reduced);
                (c, cats.cat(c))
            }
            None if self.line_ends_at(self.pos) => {
                self.skip_trailing_spaces();
                self.end_line();
                if self.line_end.is_unknown() {
                    return Some(self.unknown_cs(it));
                }
                let appended = self.line_end.char()?;
                self.state = LineState::New;
                return Some(it.intern(named_char(appended).encode_utf8(&mut [0; 4])));
            }
            None => self.read_char(cats)?,
        };
        let Some(cat) = cat.filter(|_| first != UNKNOWN_ANY) else {
            return Some(self.undecided_name(first, it));
        };
        if !cat.is_word() {
            self.kanji = cat.is_kanji();
            self.state = if cat == Catcode::Space { LineState::Skipping } else { LineState::Middle };
            let mut buf = [0u8; 4];
            return Some(it.intern(named_char(first).encode_utf8(&mut buf)));
        }
        let mut name = String::from(named_char(first));
        self.kanji = cat.is_kanji();
        while let Some(c) = self.peek_at(0) {
            if matches!(c, ' ' | '\n' | '\r') && self.line_ends_at(self.pos) {
                if self.line_end.is_unknown() {
                    return Some(self.unknown_cs(it));
                }
                if let Some(appended) = self.line_end.char() {
                    match cats.cat(appended) {
                        Some(Catcode::Letter) => {
                            self.skip_trailing_spaces();
                            self.end_line();
                            self.kanji = false;
                            name.push(named_char(appended));
                        }
                        Some(_) => {}
                        None => return Some(self.undecided_name(appended, it)),
                    }
                }
                break;
            }
            let (c, cat, _) = self.char_here(c, cats);
            match cat {
                Some(cat) if cat.is_word() => {
                    self.read_char(cats);
                    self.kanji = cat.is_kanji();
                    name.push(named_char(c));
                    continue;
                }
                Some(_) => {}
                None => return Some(self.undecided_name(c, it)),
            }
            let Some(reduced) = self.sup_escape_at(self.pos, cats, true) else { break };
            match cats.cat(reduced.c) {
                Some(Catcode::Letter) => {
                    self.kanji = false;
                    name.push(named_char(self.take_reduced(reduced)));
                }
                Some(_) => {
                    self.reduced = Some((self.pos, reduced));
                    break;
                }
                None => return Some(self.undecided_name(reduced.c, it)),
            }
        }
        self.state = LineState::Skipping;
        Some(it.intern(&name))
    }

    fn undecided_name(&mut self, c: char, it: &mut Interner) -> Sym {
        self.undecided = Some(c);
        self.unknown_cs(it)
    }

    fn undecided_char(&mut self, c: char, span: Span, it: &mut Interner) -> Token {
        self.last_unknown = Some(c);
        Token::new(Tok::Cs(self.undecided_name(c, it)), span)
    }

    fn unknown_cs(&mut self, it: &mut Interner) -> Sym {
        self.state = LineState::Middle;
        it.intern(UNKNOWN_CS)
    }

    pub fn next(&mut self, cats: &CatcodeTable, it: &mut Interner) -> Option<Token> {
        self.next_with(cats, it, EndLineChar::default())
    }

    /// `end_line` is appended to each line; if not `Eol`, it gives that category instead.
    pub fn next_with(&mut self, cats: &CatcodeTable, it: &mut Interner, end_line: EndLineChar) -> Option<Token> {
        let begun = self.line;
        loop {
            if self.force_eof.is_some_and(|line| self.line > line) {
                return None;
            }
            if self.col == 1 {
                self.line_end = end_line;
                self.state = LineState::New;
                if self.choices && self.line != begun && self.line_choices().is_some() {
                    self.choices = false;
                    return Some(Token::new(Tok::Cs(it.intern(LINE_CHOICE)), self.here()));
                }
            }
            self.skip_trailing_spaces();
            let span = self.here();
            let (c, cat, written) = match self.sup_escape_at(self.pos, cats, false) {
                Some(reduced) => {
                    let c = self.take_reduced(reduced);
                    (c, cats.cat(c), false)
                }
                None => {
                    let at = self.peek_at(0)?;
                    let written = raw_char(at) == at && self.char_here(at, cats).2 == 0;
                    let (c, cat) = self.read_char(cats)?;
                    (c, cat, written)
                }
            };
            // A line ends where the file says, whatever the catcode of 10 or 13: TeX sees the appended
            // `\endlinechar` (tex.web § 362). A written `^^J` is an ordinary character.
            let ends = written && matches!(c, '\n' | '\r');
            let Some(cat) = (if ends { Some(Catcode::Eol) } else { cat }) else {
                return Some(self.undecided_char(c, span, it));
            };
            // Unknown text a run wrote reads back as that text where its categories still hold (tex.web § 343),
            // else as any text. A written number reads as unknown digits of its interval likewise.
            if written && c == WRITTEN_NUMBER {
                let read = read_written_number(&self.src[self.pos..]);
                let class = match read {
                    Some(((lo, _), _)) if lo >= 0 => TextClass::DIGIT,
                    Some(_) => TextClass(TextClass::DIGIT.0 | TextClass::SIGN.0),
                    None => return Some(Token::new(Tok::Cs(self.unknown_cs(it)), span)),
                };
                (0..read.map_or(0, |r| r.1)).for_each(|_| _ = self.bump());
                self.written = Some((class, true)).filter(|&(class, _)| reads_as_written(cats, class));
                self.number = read.map(|r| r.0);
                return Some(Token::new(Tok::Cs(self.unknown_cs(it)), span));
            }
            if c == UNKNOWN_ANY || written && (c == LINE_OR || written_class(c).is_some()) {
                self.written = written_class(c).filter(|&(class, _)| reads_as_written(cats, class));
                return Some(Token::new(Tok::Cs(self.unknown_cs(it)), span));
            }
            if written && is_unknown_digit(c) {
                self.state = LineState::Middle;
                if !reads_as_written(cats, TextClass::DIGIT) {
                    let plain =
                        |d: char| matches!(cats.cat(d), Some(Catcode::Letter | Catcode::Other | Catcode::Active));
                    self.digit = unknown_number_chars(c).filter(|ds| ds.chars().all(plain)).map(|_| c);
                    return Some(Token::new(Tok::Cs(it.intern(UNKNOWN_CS)), span));
                }
                return Some(Token::new(Tok::Chr(c, Catcode::Other), span));
            }
            let kanji = std::mem::replace(&mut self.kanji, cat.is_kanji());
            match cat {
                Catcode::Ignored => continue,
                Catcode::Invalid => {
                    self.input_error(span, "Text line contains an invalid character");
                    continue;
                }
                Catcode::Comment => {
                    self.reading.comment = Some(span.col);
                    let start = self.pos;
                    self.rest_of_line();
                    self.note_directive(span, start);
                    self.end_line();
                    self.state = LineState::New;
                    continue;
                }
                Catcode::Eol => {
                    if ends {
                        if c == '\r' && self.peek_at(0) == Some('\n') {
                            self.bump();
                        }
                        if self.line_end.is_unknown() {
                            self.state = LineState::New;
                            return Some(Token::new(Tok::Cs(it.intern(UNKNOWN_CS)), span));
                        }
                        let Some(appended) = self.line_end.char() else {
                            self.state = LineState::New;
                            continue;
                        };
                        let Some(cat) = cats.cat(appended) else {
                            let token = self.undecided_char(appended, span, it);
                            self.state = LineState::New;
                            return Some(token);
                        };
                        if cat != Catcode::Eol {
                            let state = std::mem::replace(&mut self.state, LineState::New);
                            match cat {
                                Catcode::Ignored | Catcode::Comment | Catcode::Invalid => continue,
                                Catcode::Space if state == LineState::Middle => {
                                    return Some(Token::new(Tok::Chr(' ', Catcode::Space), span));
                                }
                                Catcode::Space => continue,
                                Catcode::Escape => return Some(Token::new(Tok::Cs(it.intern("")), span)),
                                cat => return Some(Token::new(Tok::Chr(appended, cat), span)),
                            }
                        }
                    } else {
                        self.rest_of_line();
                        self.end_line();
                    }
                    match std::mem::replace(&mut self.state, LineState::New) {
                        LineState::New => return Some(Token::new(Tok::Cs(it.intern("par")), span)),
                        LineState::Middle if !kanji => {
                            return Some(Token::new(Tok::Chr(' ', Catcode::Space), span));
                        }
                        LineState::Middle | LineState::Skipping => continue,
                    }
                }
                Catcode::Space => match self.state {
                    LineState::Middle => {
                        self.state = LineState::Skipping;
                        return Some(Token::new(Tok::Chr(' ', Catcode::Space), span));
                    }
                    _ => {
                        if written && span.col <= 128 {
                            self.reading.skipped |= 1 << (span.col - 1);
                        }
                        continue;
                    }
                },
                Catcode::Escape => {
                    let sym = self.read_cs_name(cats, it);
                    return Some(Token::new(Tok::Cs(sym), span));
                }
                Catcode::Modifier | Catcode::Kanji | Catcode::Kana | Catcode::Kother
                    if cat == Catcode::Modifier
                        || self.peek_at(0).is_some_and(|c| cats.read(c) == Some(Catcode::Modifier)) =>
                {
                    while self.peek_at(0).is_some_and(|c| cats.read(c) == Some(Catcode::Modifier)) {
                        self.bump();
                    }
                    self.state = LineState::Middle;
                    return Some(Token::new(Tok::Cs(it.intern(UNKNOWN_CS)), span));
                }
                cat => {
                    self.kanji |= kanji && matches!(cat, Catcode::Begin | Catcode::End);
                    self.state = LineState::Middle;
                    return Some(Token::new(Tok::Chr(c, cat), span));
                }
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ParamItem {
    Lit(Tok),
    Param(u8, Tok),
}

const MAX_PARAMS: u8 = 9;

#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct ParameterText {
    pub items: Vec<ParamItem>,
    pub arity: u8,
    pub brace_end: bool,
}

impl ParameterText {
    pub fn from_tokens(toks: &[Token], mark: impl Fn(Sym) -> bool) -> ParameterText {
        Self::parse(toks, mark).0
    }

    pub fn parse(toks: &[Token], mark: impl Fn(Sym) -> bool) -> (ParameterText, Option<Span>) {
        let mut misnumbered = None;
        let mut items = Vec::new();
        let mut arity = 0u8;
        let mut brace_end = false;
        let mut i = 0;
        while i < toks.len() {
            let t = toks[i];
            if t.is_cat(Catcode::Param) || t.cs().is_some_and(&mark) {
                match toks.get(i + 1).map(|n| n.tok) {
                    None => {
                        brace_end = true;
                        i += 1;
                        continue;
                    }
                    Some(Tok::Chr(d, Catcode::Other))
                        if d.is_ascii_digit() && d as u8 - b'0' == arity + 1 && arity < MAX_PARAMS =>
                    {
                        arity += 1;
                        items.push(ParamItem::Param(arity, t.tok));
                        i += 2;
                        continue;
                    }
                    Some(_) => {
                        misnumbered = misnumbered.or(Some(t.span));
                        if arity < MAX_PARAMS {
                            arity += 1;
                            items.push(ParamItem::Param(arity, t.tok));
                            i += 1;
                        } else {
                            i += 2;
                        }
                        continue;
                    }
                }
            }
            items.push(ParamItem::Lit(t.tok));
            i += 1;
        }
        (ParameterText { items, arity, brace_end }, misnumbered)
    }
    pub fn render(&self, it: &Interner) -> String {
        let mut out = String::new();
        for item in &self.items {
            match item {
                ParamItem::Param(n, _) => {
                    out.push('#');
                    out.push((b'0' + n) as char);
                }
                ParamItem::Lit(tok) => out.push_str(&detokenize(&[Token::new(*tok, Span::default())], it)),
            }
        }
        if self.brace_end {
            out.push_str("#{");
        }
        out
    }

    pub fn is_simple(&self) -> bool {
        self.items.iter().all(|i| matches!(i, ParamItem::Param(..)))
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum LeftOut {
    #[default]
    Unknown,
    NoValue,
    Default(String),
}

impl LeftOut {
    pub fn text(&self) -> Option<&str> {
        match self {
            LeftOut::Default(d) if !d.is_empty() && !d.contains('#') => Some(d),
            _ => None,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct Optional {
    pub left_out: LeftOut,
    pub key: Option<String>,
    pub tight: bool,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ArgType {
    Mandatory,
    Optional(Optional),
    Star,
    TokenFlag(char),
    Delimited { open: char, close: char, required: bool, optional: Optional },
    Embellishment(Vec<(char, LeftOut)>),
    Until(String),
    Literal(String),
    Keyword { word: String, value: Option<String> },
    Quantity(String),
}

#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct ArgSpec {
    pub items: Vec<ArgType>,
    pub raw: String,
}

impl ArgSpec {
    pub fn from_parameter_text(text: &ParameterText, interner: &Interner) -> Option<ArgSpec> {
        if !text.brace_end && !text.items.iter().any(|i| matches!(i, ParamItem::Lit(_))) {
            return None;
        }
        let lit = |tok: Tok| detokenize(&[Token::new(tok, Span::default())], interner);
        let delimited = |d: String| if d.is_empty() { ArgType::Mandatory } else { ArgType::Until(d) };
        let mut items = Vec::new();
        let mut pending: Option<String> = None;
        let mut prefix = String::new();
        for item in &text.items {
            match item {
                ParamItem::Lit(tok) => match &mut pending {
                    Some(delimiter) => delimiter.push_str(&lit(*tok)),
                    None => prefix.push_str(&lit(*tok)),
                },
                ParamItem::Param(..) => {
                    if !prefix.is_empty() {
                        items.push(ArgType::Literal(std::mem::take(&mut prefix)));
                    }
                    if let Some(delimiter) = pending.replace(String::new()) {
                        items.push(delimited(delimiter));
                    }
                }
            }
        }
        if let Some(mut delimiter) = pending {
            // `#1#{`: the argument runs to a `{`, which stays.
            if delimiter.is_empty() && text.brace_end {
                delimiter.push('{');
            }
            items.push(delimited(delimiter));
        }
        if !prefix.is_empty() {
            items.push(ArgType::Literal(prefix));
        }
        Some(ArgSpec { items, raw: text.render(interner) })
    }

    pub fn arity(&self) -> u8 {
        self.items.len() as u8
    }
}

pub fn expl3_arity(name: &str) -> Option<u8> {
    const ARGUMENT_TYPES: &str = "NncVvoxefTF";
    let (stem, signature) = name.split_once(':')?;
    if stem.is_empty() || !stem.contains('_') {
        return None;
    }
    if !signature.chars().all(|c| ARGUMENT_TYPES.contains(c)) {
        return None;
    }
    Some(signature.len() as u8)
}

named_enum! {
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
    pub enum RegKind {
        Count => "count",
        Dimen => "dimen",
        Skip => "skip",
        MuSkip => "muskip",
        Toks => "toks",
        Attribute => "attribute",
        Box => "box",
        Read => "read",
        Write => "write",
        Char => "char",
        MathChar => "mathchar",
        UMathChar => "Umathchar",
    }
}

impl RegKind {
    pub fn is_constant(self) -> bool {
        matches!(self, RegKind::Char | RegKind::MathChar | RegKind::UMathChar)
    }
}

/// The number of a register from `\newcount` and kin. satex does not number these: the value lives on the name.
pub const UNNUMBERED: u16 = u16::MAX;

/// A token list with spare room behind it. A longer text that begins like it is appended there, and
/// tokens are only added.
struct Room {
    tokens: Box<[std::cell::UnsafeCell<std::mem::MaybeUninit<Token>>]>,
    used: std::cell::Cell<usize>,
}

impl Room {
    fn of(text: &[Token]) -> Room {
        let empty = || std::cell::UnsafeCell::new(std::mem::MaybeUninit::uninit());
        let room =
            Room { tokens: std::iter::repeat_with(empty).take(2 * text.len()).collect(), used: Default::default() };
        room.add(text);
        room
    }

    fn first(&self, n: usize) -> &[Token] {
        assert!(n <= self.used.get(), "{n} tokens of {}", self.used.get());
        // SAFETY: `add` wrote the first `used` tokens and writes none of them again.
        unsafe { std::slice::from_raw_parts(self.tokens.as_ptr().cast(), n) }
    }

    fn holds_after(&self, n: usize, more: &[Token]) -> bool {
        let there = &self.first(self.used.get())[n..];
        let known = there.len().min(more.len());
        same_text(&there[..known], &more[..known]) && self.add(&more[known..])
    }

    fn add(&self, more: &[Token]) -> bool {
        let used = self.used.get();
        let Some(free) = self.tokens.get(used..used + more.len()) else { return false };
        for (slot, &token) in free.iter().zip(more) {
            // SAFETY: a slot past `used`, which no slice `first` gave out covers.
            unsafe { (*slot.get()).write(token) };
        }
        self.used.set(used + more.len());
        true
    }
}

impl Serialize for Room {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        crate::fixed::shared::Listed::write(self.first(self.used.get()), s)
    }
}

impl<'de> Deserialize<'de> for Room {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Room, D::Error> {
        let text: Rc<[Token]> = crate::fixed::shared::Listed::read(d)?;
        let slot = |&t| std::cell::UnsafeCell::new(std::mem::MaybeUninit::new(t));
        Ok(Room { tokens: text.iter().map(slot).collect(), used: text.len().into() })
    }
}

fn same_text(a: &[Token], b: &[Token]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x == y && x.span == y.span)
}

#[derive(Clone, Serialize, Deserialize)]
enum Text {
    Whole(#[serde(with = "crate::fixed::shared")] Rc<[Token]>),
    Start(#[serde(with = "crate::fixed::shared")] Rc<Room>, usize),
}

impl std::ops::Deref for Text {
    type Target = [Token];
    #[inline]
    fn deref(&self) -> &[Token] {
        match self {
            Text::Whole(text) => text,
            Text::Start(room, n) => room.first(*n),
        }
    }
}

#[derive(Clone)]
pub struct Body {
    made: std::cell::OnceCell<Text>,
    /// The format's packed texts ([`codec::pack`]), where this one begins, and the name it defined.
    stored: Option<(Rc<Stored>, u32, Sym)>,
    /// [`codec::text_digest`] where no token stands in a project file, so it is the same for every reader. 0 if unasked.
    digest: std::cell::Cell<u64>,
}

pub struct Stored {
    pub bytes: Vec<u8>,
    pub named: std::cell::Cell<bool>,
}

impl Body {
    pub fn stored(of: &Rc<Stored>, at: u32, name: Sym) -> Body {
        Body { made: Default::default(), stored: Some((of.clone(), at, name)), digest: Default::default() }
    }

    pub fn unread(&self) -> bool {
        self.made.get().is_none()
    }

    pub fn digest(&self) -> Option<u64> {
        let kept = || {
            let (of, at, _) = self.stored.as_ref().filter(|s| s.0.named.get())?;
            Some(u64::from_le_bytes(*of.bytes.get(*at as usize..)?.first_chunk()?))
        };
        Some(self.digest.get()).filter(|&d| d != 0).or_else(kept).filter(|&d| d != 0)
    }

    pub fn set_digest(&self, digest: u64) {
        self.digest.set(digest);
    }

    pub fn trust_digests(&self) {
        if let Some((of, ..)) = &self.stored {
            of.named.set(true);
        }
    }

    pub fn named(&self) -> Option<Sym> {
        self.stored.as_ref().map(|s| s.2)
    }

    pub fn after(former: Option<&Body>, text: Vec<Token>) -> Body {
        /// Shorter texts are copied.
        const WORTH: usize = 64;
        let former = former.and_then(|f| f.made.get()).filter(|f| f.len() >= WORTH);
        let Some(former) = former.filter(|f| text.get(..f.len()).is_some_and(|head| same_text(head, f))) else {
            return text.into();
        };
        let made = match former {
            _ if former.len() == text.len() => former.clone(),
            Text::Start(room, n) if room.holds_after(*n, &text[*n..]) => Text::Start(room.clone(), text.len()),
            _ => Text::Start(Rc::new(Room::of(&text)), text.len()),
        };
        Body { made: made.into(), stored: None, digest: Default::default() }
    }

    fn text(&self) -> &Text {
        self.made.get().unwrap_or_else(|| self.read())
    }

    #[doc(hidden)]
    pub fn list(&self) -> (*const Token, usize) {
        match self.text() {
            Text::Whole(text) => (text.as_ptr(), text.len()),
            Text::Start(room, _) => (room.tokens.as_ptr().cast(), room.tokens.len()),
        }
    }

    pub fn whole(&self) -> Option<&Rc<[Token]>> {
        match self.text() {
            Text::Whole(text) => Some(text),
            Text::Start(..) => None,
        }
    }

    pub fn is(&self, other: &Body) -> bool {
        std::ptr::eq::<[Token]>(&**self, &**other)
    }

    pub fn place(&self) -> usize {
        self.as_ptr() as usize ^ self.len() << (usize::BITS * 3 / 4)
    }

    #[cold]
    fn read(&self) -> &Text {
        self.made.get_or_init(|| {
            let text =
                self.stored.as_ref().and_then(|(of, at, _)| codec::unpack_first(of.bytes.get(*at as usize + 8..)?));
            Text::Whole(text.expect("the format holds the text").into())
        })
    }

    #[inline]
    pub fn rc(&self) -> Rc<[Token]> {
        match self.text() {
            Text::Whole(text) => text.clone(),
            Text::Start(..) => Rc::from(&**self),
        }
    }
}

impl std::ops::Deref for Body {
    type Target = [Token];
    #[inline]
    fn deref(&self) -> &[Token] {
        match self.made.get() {
            Some(text) => text,
            None => self.read(),
        }
    }
}

impl From<Rc<[Token]>> for Body {
    fn from(text: Rc<[Token]>) -> Body {
        Body { made: Text::Whole(text).into(), stored: None, digest: Default::default() }
    }
}

impl From<Vec<Token>> for Body {
    fn from(text: Vec<Token>) -> Body {
        Rc::<[Token]>::from(text).into()
    }
}

impl FromIterator<Token> for Body {
    fn from_iter<I: IntoIterator<Item = Token>>(text: I) -> Body {
        text.into_iter().collect::<Rc<[Token]>>().into()
    }
}

impl Default for Body {
    fn default() -> Body {
        Rc::<[Token]>::default().into()
    }
}

impl PartialEq for Body {
    fn eq(&self, other: &Body) -> bool {
        **self == **other
    }
}

impl fmt::Debug for Body {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&**self, f)
    }
}

impl Serialize for Body {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if let Some(digest) = codec::body_digest(self) {
            return s.serialize_u64(digest);
        }
        match self.text() {
            Text::Start(..) if !(codec::this_run() && crate::fixed::shared::shares()) => {
                Text::Whole(self.rc()).serialize(s)
            }
            text => text.serialize(s),
        }
    }
}

impl<'de> Deserialize<'de> for Body {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Body, D::Error> {
        match Text::deserialize(d)? {
            Text::Start(room, n) if n > room.used.get() => Err(serde::de::Error::custom("a text cut short")),
            text => Ok(Body { made: text.into(), stored: None, digest: Default::default() }),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MacroDef {
    pub parameter_text: ParameterText,
    pub arg_spec: Option<ArgSpec>,
    pub replacement_text: Body,
    pub long: bool,
    pub outer: bool,
    pub protected: bool,
}

impl MacroDef {
    /// Compares what calls do, not object identity, which differs between a cold and a cached run.
    pub fn same_as(&self, other: &MacroDef) -> bool {
        std::ptr::eq(self, other)
            || self.parameter_text == other.parameter_text
                && self.arg_spec == other.arg_spec
                && (self.long, self.outer, self.protected) == (other.long, other.outer, other.protected)
                && *self.replacement_text == *other.replacement_text
    }

    pub fn plain(&self) -> bool {
        self.parameter_text.items.is_empty() && !self.parameter_text.brace_end && self.arg_spec.is_none()
    }

    pub fn arity(&self) -> u8 {
        self.arg_spec.as_ref().map_or(self.parameter_text.arity, ArgSpec::arity)
    }

    pub fn selects(&self) -> Option<(u8, Option<u8>)> {
        let arity = self.undelimited().filter(|&n| n > 0)?;
        match self.replacement_text[..] {
            [] => Some((arity, None)),
            [Token { tok: Tok::Param(k), .. }] => Some((arity, Some(k))),
            _ => None,
        }
    }

    pub fn is_toggle(&self) -> bool {
        matches!(self.selects(), Some((2, Some(_))))
    }

    pub fn undelimited(&self) -> Option<u8> {
        match &self.arg_spec {
            Some(spec) => spec.items.iter().all(|item| *item == ArgType::Mandatory).then(|| spec.arity()),
            None => {
                let text = &self.parameter_text;
                let hash = |item: &ParamItem| matches!(item, ParamItem::Param(_, Tok::Chr('#', _)));
                (!text.brace_end && text.items.iter().all(hash)).then_some(text.arity)
            }
        }
    }
}

impl PartialEq for MacroDef {
    fn eq(&self, other: &Self) -> bool {
        let same_parameters = match (self.undelimited(), other.undelimited()) {
            (Some(a), Some(b)) => a == b,
            _ => self.parameter_text == other.parameter_text && self.arg_spec == other.arg_spec,
        };
        same_parameters
            && self.long == other.long
            && self.outer == other.outer
            && self.protected == other.protected
            && self.replacement_text == other.replacement_text
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Meaning {
    Undefined,
    Primitive(Primitive),
    Macro(#[serde(with = "crate::fixed::shared")] Rc<MacroDef>),
    Char(char, Catcode),
    Register(RegKind, u16),
    /// The top element: the name is defined, but not as what.
    Unknown,
}

impl Meaning {
    pub fn kind(&self) -> &'static str {
        match self {
            Meaning::Undefined => "undefined",
            Meaning::Primitive(_) => "primitive",
            Meaning::Macro(_) => "macro",
            Meaning::Char(..) => "char",
            Meaning::Register(kind, _) if kind.is_constant() => "char",
            Meaning::Register(..) => "register",
            Meaning::Unknown => "unknown",
        }
    }
    pub fn as_macro(&self) -> Option<&Rc<MacroDef>> {
        match self {
            Meaning::Macro(m) => Some(m),
            _ => None,
        }
    }
    pub fn prim(&self) -> Option<Primitive> {
        match self {
            Meaning::Primitive(p) => Some(*p),
            _ => None,
        }
    }
    pub fn is_relax(&self) -> bool {
        matches!(self, Meaning::Primitive(Primitive::Relax))
    }
    pub fn latex_defined(&self) -> bool {
        !(matches!(self, Meaning::Undefined) || self.is_relax())
    }
}

/// A control sequence name as written (`\foo`, `foo`): at most one backslash goes, so `\\` is the control symbol `\\`.
pub fn bare_name(name: &str) -> &str {
    name.strip_prefix('\\').filter(|rest| !rest.is_empty()).unwrap_or(name)
}

use codec::{Packed, Packer, Unpacker};

impl<T: Packed> Packed for Option<T> {
    fn pack(&self, to: &mut Packer) {
        to.num(self.is_some().into());
        self.iter().for_each(|value| value.pack(to));
    }
    #[inline]
    fn unpack(from: &mut Unpacker) -> Option<Option<T>> {
        match from.num()? {
            0 => Some(None),
            _ => T::unpack(from).map(Some),
        }
    }
}

impl Packed for Sym {
    fn pack(&self, to: &mut Packer) {
        let n = to.sym(*self);
        to.num(n);
    }
    fn unpack(from: &mut Unpacker) -> Option<Sym> {
        from.num().map(|n| from.sym(n))
    }
}

impl<T: Packed> Packed for (T, u32) {
    fn pack(&self, to: &mut Packer) {
        self.0.pack(to);
        to.num(self.1.into());
    }
    fn unpack(from: &mut Unpacker) -> Option<(T, u32)> {
        Some((T::unpack(from)?, u32::try_from(from.num()?).ok()?))
    }
}

impl<T: Packed> Packed for (T, T, u16, Option<T>) {
    fn pack(&self, to: &mut Packer) {
        self.0.pack(to);
        self.1.pack(to);
        to.num(u64::from(self.2) << 1 | u64::from(self.3.is_some()));
        self.3.iter().for_each(|reader| reader.pack(to));
    }
    #[inline]
    fn unpack(from: &mut Unpacker) -> Option<Self> {
        let (a, b, kind) = (T::unpack(from)?, T::unpack(from)?, from.num()?);
        let reader = if kind & 1 == 0 { None } else { Some(T::unpack(from)?) };
        Some((a, b, (kind >> 1) as u16, reader))
    }
}

#[cfg(test)]
mod register_names {
    use super::*;

    #[test]
    fn a_table_read_with_its_index_finds_every_name() {
        #[derive(serde::Serialize, serde::Deserialize)]
        struct Kept(#[serde(with = "super::indexed")] NameTable);
        let name = |i: usize| format!("name{i}");
        let names = 1000;
        let table: NameTable = (0..names).map(name).collect();
        let Kept(back) = postcard::from_bytes(&postcard::to_allocvec(&Kept(table.clone())).unwrap()).unwrap();
        assert!(back == table && back.index == table.index);
        let mut interner = Interner::from_table(back);
        assert!((0..=names).all(|i| interner.intern(&name(i)) == Sym(i as u32)));
        let mut full = table.clone();
        full.index.iter_mut().for_each(|entry| *entry |= 1);
        let foreign = NameTable { names: table.names, index: NameTable::default().index };
        for broken in [full, foreign] {
            assert!(postcard::from_bytes::<Kept>(&postcard::to_allocvec(&Kept(broken)).unwrap()).is_err());
        }
    }

    #[test]
    fn a_name_with_the_replacement_character_shows_it_escaped() {
        let mut interner = Interner::default();
        let plain = interner.intern("a\u{FFFD}");
        let active = interner.intern(&format!("{ACTIVE}\u{FFFD}"));
        assert_eq!(interner.cs(plain), "\\a^^^^fffd");
        assert_eq!(interner.cs(active), "^^^^fffd");
    }

    #[test]
    fn a_register_is_named_once_and_found_by_kind_and_number() {
        let mut a = Interner::default();
        let older = a.clone();
        let c5 = a.register('\u{2}', "count", 5);
        assert_eq!(a.name(c5), "\u{2}count5");
        assert_eq!(a.register('\u{2}', "count", 5), c5);
        assert_ne!(a.register('\u{2}', "dimen", 5), c5);
        for n in [-1, i64::MAX] {
            let sym = a.register('\u{2}', "toks", n);
            assert_eq!(a.register('\u{2}', "toks", n), sym);
            assert_eq!(a.name(sym), format!("\u{2}toks{n}"));
        }
        assert!(a.is_register(c5));
        assert!(!older.registered("count", 5));
        for (text, is) in [("count5", false), ("\u{2}count", false), ("\u{2}other5", false), ("\u{2}toks1", true)] {
            let sym = a.intern(text);
            assert_eq!(a.is_register(sym), is, "{text:?}");
        }
    }
}

#[cfg(test)]
mod quiet_marks {
    use super::*;

    fn mark_after(src: &str, expl: bool, end_line: i32) -> Option<(u32, u32)> {
        let mut cats = CatcodeTable::latex();
        if expl {
            cats.set(' ', Catcode::Ignored);
        }
        let mut it = Interner::default();
        let mut mouth = Mouth::file(src, 0);
        for _ in 0..3 {
            mouth.next_with(&cats, &mut it, EndLineChar(end_line)).expect("a token");
        }
        mouth.quiet_line_mark(&cats).map(|m| (m.line, m.col))
    }

    #[test]
    fn a_line_ending_in_a_control_word_marks_the_next_line() {
        let after = |src: &str, tokens: usize| {
            let (cats, mut it, mut mouth) = (CatcodeTable::latex(), Interner::default(), Mouth::file(src, 0));
            for _ in 0..tokens {
                mouth.next_with(&cats, &mut it, EndLineChar(13)).expect("a token");
            }
            mouth.quiet_line_mark(&cats).map(|m| (m.line, m.col))
        };
        assert_eq!(after("\\x\n\\y\n", 1), Some((2, 1)));
        assert_eq!(after("\\x  \n\\y\n", 1), Some((2, 1)));
        assert_eq!(after("\\x{}\n\\y\n", 3), None);
        assert_eq!(after("\\x\\,\n\\y\n", 2), None);
    }

    #[test]
    fn a_line_end_that_adds_no_token_marks_the_next_line() {
        assert_eq!(mark_after("\\x{}\n\\y\n", true, 32), Some((2, 1)));
        assert_eq!(mark_after("\\x{}% c\n\\y\n", false, 13), Some((2, 1)));
        assert_eq!(mark_after("\\x{}   \n\\y\n", true, 32), Some((2, 1)));
        assert_eq!(mark_after("\\x{}\n\\y\n", false, -1), Some((2, 1)));
    }

    #[test]
    fn a_line_end_that_adds_a_token_marks_nothing() {
        assert_eq!(mark_after("\\x{}\n\\y\n", false, 13), None);
        assert_eq!(mark_after("\\x{}a\n\\y\n", true, 32), None);
        assert_eq!(mark_after("\\x{}%\\satex@x\n\\y\n", false, 13), None);
        assert_eq!(mark_after("\\x{}^^20\n\\y\n", true, 32), None);
        assert_eq!(mark_after("\\x{}%\n\\y\n", true, 32), Some((2, 1)));
        assert_eq!(mark_after("\\x{}\u{7f}\n\\y\n", true, 32), None);
    }

    #[test]
    fn a_quiet_last_line_marks_the_end_of_the_file() {
        let cats = CatcodeTable::latex();
        let mut it = Interner::default();
        let mut mouth = Mouth::file("\\x{}%", 0);
        for _ in 0..3 {
            mouth.next_with(&cats, &mut it, EndLineChar(13)).expect("a token");
        }
        assert!(mouth.quiet_line_mark(&cats).is_some_and(|m| m.ended));
    }
}

#[cfg(test)]
mod from_names {
    use super::*;

    #[test]
    fn a_stored_name_list_numbers_like_interning_it() {
        let names: Vec<String> = (0..3000).map(|i| format!("n{}", i % 2500)).collect();
        let mut one_by_one = Interner::default();
        names.iter().for_each(|n| _ = one_by_one.intern(n));
        let mut stored = Interner::from_names(names.clone());
        assert!(stored == one_by_one);
        assert_eq!(stored.len(), 2500);
        assert_eq!(stored.lookup("n7"), Some(Sym(7)));
        assert_eq!(stored.intern("new"), one_by_one.intern("new"));
        assert_eq!(stored.name(Sym(2500)), "new");
    }
}

#[cfg(test)]
mod interner_tests {
    use super::*;

    #[test]
    fn interners_number_names_alike_up_to_the_first_they_number_apart() {
        let mut a = Interner::from_names::<String>(vec!["x".into(), "y".into()]);
        let mut b = a.clone();
        a.intern("p");
        b.intern("p");
        a.intern("q");
        b.intern("r");
        assert_eq!(a.alike(&b), a.lookup("q").unwrap().0 as usize);
        assert_eq!(a.alike(&a.clone()), a.len());
        let c = Interner::from_names::<String>(vec!["x".into(), "z".into()]);
        assert_eq!(a.alike(&c), a.lookup("y").unwrap().0 as usize);
    }

    #[test]
    fn a_list_of_names_follows_the_run_that_asks() {
        let mut a = Interner::from_names::<String>(vec!["x".into(), "y".into()]);
        let mut b = a.clone();
        a.intern("p");
        a.intern("only in a");
        b.intern("p");
        b.intern("b");
        let c = Interner::from_names::<String>(vec!["x".into(), "z".into()]);
        let mut list = Names::default();
        for run in [&a, &b, &a, &c, &b] {
            let names = run.names();
            list.follow(&names, list.alike(&names));
            assert!(list.iter().eq(names.iter()));
        }
    }
}

#[cfg(test)]
mod keyed_tests {
    use super::*;

    /// A build may store equal literals at two addresses.
    #[test]
    fn a_register_is_found_whatever_copy_of_its_kind_named_it() {
        let copy: &'static str = Box::leak(String::from(RegKind::Count.as_str()).into_boxed_str());
        let mut names = Interner::default();
        let any = names.register('\u{2}', copy, -1);
        assert_eq!(names.register_named(RegKind::Count, -1), Some(any));
        assert!(names.registered(RegKind::Count.as_str(), -1));
    }

    #[test]
    fn a_key_names_what_interning_its_name_gives_in_every_copy() {
        let key = |n| (KeyKind::FontField, StaticText("size"), n);
        let name = |n: u64| move |s: &mut String| *s = format!("font{n}.size");
        let mut a = Interner::default();
        let first = a.keyed(key(1), None, name(1));
        let mut b = a.clone();
        a.intern("only in a");
        b.intern("only in b");
        assert_eq!(a.keyed(key(2), None, name(2)), a.lookup("font2.size").unwrap());
        assert_eq!(b.keyed(key(2), None, name(2)), b.lookup("font2.size").unwrap());
        assert_eq!(b.keyed(key(1), None, name(1)), first);
        let mut rebuilt = Interner::from_names(a.names().iter().map(|n| n.to_string()).collect());
        assert_eq!(rebuilt.keyed(key(2), None, name(2)), a.keyed(key(2), None, name(2)));
        let other: &'static str = Box::leak(String::from("size").into_boxed_str());
        assert_eq!(a.keyed((KeyKind::FontField, StaticText(other), 1), None, name(1)), first);
        let in_cell = a.keyed(key(3), Some((2, 3)), name(3));
        let mut d = a.clone();
        assert_eq!(d.keyed(key(4), Some((2, 4)), name(4)), d.lookup("font4.size").unwrap());
        assert_eq!(a.keyed(key(3), Some((2, 3)), name(3)), in_cell);
        assert_eq!(d.keyed(key(3), Some((2, 3)), name(3)), in_cell);
        assert!(a.lookup("font4.size").is_none());
        assert_eq!(a.lookup_keyed(key(9), None, "font9.size"), None);
        assert_eq!(a.lookup_keyed(key(1), None, "font1.size"), Some(first));
        assert_eq!(a.lookup_keyed(key(3), Some((2, 3)), "font3.size"), Some(in_cell));
        let mut c = Interner::default();
        c.keyed(key(1), None, name(1));
        assert!(c == Interner::from_names::<String>(vec!["font1.size".into()]));
    }
}

#[cfg(test)]
mod text_since_tests {
    use super::{Catcode, CatcodeTable, Interner, LineState, Mouth, Tok};

    #[test]
    fn a_typed_run_reads_what_the_mouth_reads() {
        let text = "ab  cd e \n x=y, z^^41b% no\n\n  \\foo bär \u{4e2d}{g}\th?i\r\nlast  one";
        let mut cats = CatcodeTable::latex();
        cats.set_unknown('?');
        let mut names = Interner::default();
        let (mut single, mut runs) = (Mouth::new(text, 0), Mouth::new(text, 0));
        let mut read_at_once = 0;
        while let Some(token) = runs.next(&cats, &mut names) {
            assert_eq!(single.next(&cats, &mut names), Some(token));
            if !matches!(token.tok, Tok::Chr(_, Catcode::Letter | Catcode::Other)) {
                continue;
            }
            let mut run = String::new();
            let read = runs.typed_run(&cats, "=,", &mut run);
            let one_by_one = run.chars().map(|_| match single.next(&cats, &mut names).map(|t| t.tok) {
                Some(Tok::Chr(c, _)) => c,
                other => panic!("{other:?} in {run:?}"),
            });
            assert_eq!(one_by_one.collect::<String>(), run);
            assert_eq!(run.chars().filter(|c| *c != ' ').count() as u32, read);
            assert_eq!((runs.here(), runs.pos), (single.here(), single.pos), "{run:?}");
            assert!(read == 0 || runs.state == LineState::Middle);
            read_at_once += read;
        }
        assert_eq!(single.next(&cats, &mut names), None);
        assert!(read_at_once > 0);
    }

    #[test]
    fn text_since_agrees_with_a_scan() {
        let text = "ab\n\ncde\nf";
        let mut mouth = Mouth::new(text, 0);
        let chars: Vec<char> = text.chars().collect();
        for pos in 0..=chars.len() {
            mouth.pos = pos;
            for line in 0..6 {
                for col in 0..6 {
                    let (mut l, mut c, mut start) = (1u32, 1u32, None);
                    for (i, ch) in chars[..pos].iter().enumerate() {
                        if (l, c) >= (line, col) {
                            start = Some(i);
                            break;
                        }
                        if *ch == '\n' { (l, c) = (l + 1, 1) } else { c += 1 }
                    }
                    let want: String = start.map_or_else(String::new, |i| chars[i..pos].iter().collect());
                    assert_eq!(mouth.text_since(line, col), want, "pos {pos} at {line}:{col}");
                    for needle in ["", "c", "de", "b\n", "fg"] {
                        assert_eq!(mouth.read_since_holds(line, col, needle), want.contains(needle));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod quick_test_tests {
    use super::*;

    #[test]
    fn a_plane_of_global_catcodes_leaves_the_kept_copies_alone() {
        let plane = || ('\u{20000}'..='\u{2ffff}').step_by(2);
        let mut table = CatcodeTable::latex();
        for c in plane() {
            let (kept, old) = (table.clone(), table.saved(c));
            table.set_global(c, Some(true));
            table.set(c, Catcode::Letter);
            assert_eq!(kept.saved(c), old, "the copy");
            table.end_group(c, old);
        }
        assert!(plane().all(|c| table.saved(c).global == Some(true)));
    }

    #[test]
    fn tables_that_differ_in_one_entry_are_not_equal() {
        let table = CatcodeTable::default();
        assert!(table == table.clone());
        for c in (0..=255u8).map(char::from) {
            let mut other = table.clone();
            let cat = if table.get(c) == Catcode::Active { Catcode::Other } else { Catcode::Active };
            other.set(c, cat);
            assert!(table != other, "{c:?}");
            other.set(c, table.get(c));
            assert!(table == other, "{c:?}");
        }
    }

    #[test]
    fn every_stand_in_is_an_unknown_char() {
        for c in (0..=char::MAX as u32).filter_map(char::from_u32) {
            assert_eq!(is_unknown_char(c), is_unknown_end(c), "{c:?}");
        }
    }
}

#[cfg(test)]
mod token_texts {
    use super::codec::{Mode, with};
    use super::*;
    use crate::fixed::shared;

    #[derive(Serialize, Deserialize)]
    struct Text(#[serde(with = "crate::fixed::shared")] Rc<[Token]>);

    fn text() -> Rc<[Token]> {
        let at = |file, line, col| Span { file, line, col };
        Rc::from([
            Token::new(Tok::Cs(Sym(300)), at(2, 7, 40)),
            Token::new(Tok::Chr('a', Catcode::Letter), at(2, 7, 3)),
            Token::new(Tok::Chr(UNKNOWN_CHAR, Catcode::Other), at(2, 7, Span::TAG | 5)),
            Token::new(Tok::Param(9), at(2, 8, 0)),
            Token::new(Tok::Cs(Sym(7)), at(FileId::MAX, 8, u32::MAX)),
            Token::new(Tok::Cs(Sym(300)), at(FileId::MAX, 8, 0)),
        ])
    }

    fn same(a: &[Token], b: &[Token]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.tok == b.tok && a.span == b.span)
    }

    #[test]
    fn a_grown_text_shares_its_start_and_changes_no_other() {
        let long = |from: u32, n: u32| -> Vec<Token> {
            let token = |i| Token::new(Tok::Cs(Sym(i)), Span { file: 1, line: i, col: 0 });
            (from..from + n).map(token).collect()
        };
        let with = |a: &Body, more: &[Token]| Body::after(Some(a), [&a[..], more].concat());
        let first = Body::after(None, long(0, 100));
        let second = with(&first, &long(100, 5));
        let third = with(&second, &long(105, 5));
        let other = with(&second, &long(900, 7));
        let again = with(&second, &long(105, 5));
        for (text, tokens) in [(&first, long(0, 100)), (&second, long(0, 105)), (&third, long(0, 110))] {
            assert!(same(text, &tokens));
        }
        assert!(same(&other, &[long(0, 105), long(900, 7)].concat()));
        assert!(second.list() == third.list() && again.is(&third) && other.list() != second.list());
        assert!(!third.is(&second) && third.place() != second.place());
        let mut moved = long(0, 110);
        moved[3].span.line = 7;
        assert_ne!(Body::after(Some(&second), moved).list(), second.list());

        let alone = postcard::to_allocvec(&second).unwrap();
        assert_eq!(alone, postcard::to_allocvec(&Body::from(long(0, 105))).unwrap());
        let both = shared::with(|| postcard::to_allocvec(&[&second, &third])).unwrap();
        assert!(both.len() < alone.len() + 50, "{} bytes, {} for one", both.len(), alone.len());
        let [a, b] = shared::with(|| postcard::from_bytes::<[Body; 2]>(&both)).unwrap();
        assert!(same(&a, &second) && same(&b, &third) && a.list() == b.list());
        assert!(same(&with(&a, &long(700, 3)), &[long(0, 105), long(700, 3)].concat()) && same(&b, &third));
    }

    #[test]
    fn a_text_is_read_back_as_written_and_never_from_a_part() {
        let text = text();
        let bytes = postcard::to_allocvec(&Text(text.clone())).unwrap();
        assert!(same(&postcard::from_bytes::<Text>(&bytes).unwrap().0, &text));
        let shared = shared::with(|| postcard::to_allocvec(&[&text, &text].map(|t| Text(t.clone())))).unwrap();
        let back = shared::with(|| postcard::from_bytes::<[Text; 2]>(&shared)).unwrap();
        assert!(same(&back[0].0, &text) && Rc::ptr_eq(&back[0].0, &back[1].0));
        let inner = &bytes[1..];
        for n in 0..inner.len() {
            let cut = postcard::to_allocvec(serde_bytes::Bytes::new(&inner[..n])).unwrap();
            assert!(postcard::from_bytes::<Text>(&cut).is_err(), "{n} of {} bytes", inner.len());
        }
        let long = postcard::to_allocvec(serde_bytes::Bytes::new(&[inner, &[0]].concat())).unwrap();
        assert!(postcard::from_bytes::<Text>(&long).is_err());
    }

    #[test]
    fn a_text_is_renumbered_by_the_tables_of_the_run_that_reads_it() {
        let text = text();
        let encode = Mode::Encode {
            syms: Default::default(),
            sym_order: Vec::new(),
            files: Default::default(),
            file_order: Vec::new(),
        };
        let (bytes, mode) = with(encode, || postcard::to_allocvec(&Text(text.clone())).unwrap());
        let Mode::Encode { sym_order, file_order, .. } = mode else { unreachable!() };
        assert_eq!((sym_order, file_order), (vec![300, 7], vec![2, FileId::MAX]));
        let now = Span { file: 4, line: 70, col: 41 };
        let moved = [(Span { file: 4, ..text[0].span }, now)].into_iter().collect();
        let decode = Mode::Decode { syms: vec![Sym(1), Sym(2)], files: vec![4, 5], moved: std::sync::Arc::new(moved) };
        let (back, _) = with(decode, || postcard::from_bytes::<Text>(&bytes).unwrap().0);
        let names = |t: &[Token]| t.iter().filter_map(Token::cs).collect::<Vec<_>>();
        assert_eq!(names(&back), [Sym(1), Sym(2), Sym(1)]);
        assert_eq!(back.iter().map(|t| t.span.file).collect::<Vec<_>>(), [4, 4, 4, 4, 5, 5]);
        assert_eq!((back[0].span, back[1].span.col), (now, 3));
    }

    #[test]
    fn a_digest_depends_on_names_and_places_and_not_on_numbers() {
        let digest = |names: &[&str], files: &[&str], own: bool, text: &[(Tok, Span)]| {
            let names = Interner::from_names(names.to_vec()).names();
            let files: Vec<Rc<str>> = files.iter().map(|&f| f.into()).collect();
            let mode = Mode::Hash { names, own: vec![own; files.len()], files, seen: Vec::new() };
            let text = text.iter().map(|&(tok, span)| Token::new(tok, span)).collect();
            let (bytes, mode) = with(mode, || postcard::to_allocvec(&Text(text)).unwrap());
            let Mode::Hash { seen, .. } = mode else { unreachable!() };
            (bytes, seen)
        };
        let at = |file, line, col| Span { file, line, col };
        let (a, b) = (Tok::Cs(Sym(0)), Tok::Cs(Sym(1)));
        let here = digest(&["foo", "bar"], &["x", "y"], false, &[(a, at(0, 1, 1)), (b, at(1, 1, 2))]);
        let other = digest(&["bar", "foo"], &["y", "x"], false, &[(b, at(1, 1, 1)), (a, at(0, 1, 2))]);
        assert_eq!(here, other);
        let changed = [
            digest(&["fo", "obar"], &["x", "y"], false, &[(a, at(0, 1, 1)), (b, at(1, 1, 2))]),
            digest(&["foo", "bar"], &["x", "x"], false, &[(a, at(0, 1, 1)), (b, at(1, 1, 2))]),
            digest(&["foo", "bar"], &["x", "y"], false, &[(a, at(0, 1, 1)), (b, at(1, 2, 1))]),
            digest(&["foo", "bar"], &["x", "y"], false, &[(a, at(0, 1, 1))]),
            digest(&["foo", "bar"], &["x", "y"], false, &[(Tok::Param(0), at(0, 1, 1)), (b, at(1, 1, 2))]),
        ];
        assert!(changed.iter().all(|c| c.0 != here.0));
        let moved = |line| digest(&["foo"], &["x"], true, &[(a, at(0, line, 1))]);
        assert_eq!(moved(1).0, moved(9).0);
        assert_eq!(moved(9).1, [at(0, 9, 1)]);
    }

    #[test]
    fn a_kept_digest_answers_only_where_files_are_named_as_by_the_run() {
        let span = Span { file: 0, line: 1, col: 1 };
        let body = || Body::from(vec![Token::new(Tok::Cs(Sym(0)), span)]);
        let digest = |body: &Body, file: &str, own: Vec<bool>| {
            let names = Interner::from_names(vec!["foo"]).names();
            let mode = Mode::Hash { names, files: vec![file.into()], own, seen: Vec::new() };
            with(mode, || postcard::to_allocvec(body).unwrap()).0
        };
        let asked = body();
        let first = digest(&asked, "x", vec![false]);
        assert!(asked.digest().is_some() && digest(&asked, "x", vec![false]) == first);
        assert_eq!(digest(&asked, "y", Vec::new()), digest(&body(), "y", Vec::new()));
        assert_ne!(digest(&asked, "y", Vec::new()), first);
    }
}

#[cfg(test)]
mod comments {
    use super::*;

    #[test]
    fn a_percent_in_verbatim_text_starts_no_comment() {
        assert_eq!(uncommented("\\verb|50%| a % b"), "\\verb|50%| a ");
        assert_eq!(uncommented("\\verb*+%+\\%%"), "\\verb*+%+\\%");
        assert_eq!(uncommented("\\verbatiminput{a} % b"), "\\verbatiminput{a} ");
        let found = real_comments("x%y%z\nq", |line, col| line == 1 && col == 2);
        assert_eq!(found, [(1, 3, "x%y%z")]);
    }
}

#[cfg(test)]
mod broken_input {
    use super::*;

    #[test]
    fn no_source_line_is_too_broken() {
        const OWN: [&str; 8] = [",", "\\verb", "\\verb*", "|", "\\begin{verbatim}", "\\end{", "^^", "#"];
        for text in crate::util::broken(&OWN, 12, 10_000) {
            verb_end(&text);
            brace_group(&text);
            comment_start(&text);
            uncommented(&text);
            uncommented_text(&text);
            comma_split(&text);
        }
    }
}
