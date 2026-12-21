//! Concrete TeX object model: category codes, tokens, the mouth, and meanings.
//! References: The TeXbook, tex.web, xparse, ltcmd.

use crate::fixed::HashMap;
use std::fmt;
use std::rc::Rc;

use serde::{Deserialize, Serialize};

use crate::engine::builtins::Primitive;

pub type FileId = u16;

/// A position in a source file: which [`FileId`], which line, which column.
/// Every [`Token`] carries one, and it is what every fact and diagnostic
/// points back to.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, PartialOrd, Ord)]
pub struct Span {
    pub file: FileId,
    pub line: u32,
    pub col: u32,
}

impl Span {
    /// A column with this bit set is no column: the token is character `col & !TAG` of an
    /// ambient input's text (the job's date or name), which a package cache fills in where
    /// it is served ([`crate::analysis::machine::AMBIENT`]).
    pub const TAG: u32 = 1 << 31;

    pub fn tag(self) -> Option<u32> {
        (self.col & Self::TAG != 0).then_some(self.col & !Self::TAG)
    }
}

/// How a [`Span`] and a [`Sym`] are written by serde. Without a
/// [`codec::Mode`] in force they are written as they are; a package cache
/// writes them against its own name and file tables instead, so that it can
/// be installed into a run that numbers names and files differently.
pub mod codec {
    use crate::fixed::HashMap;
    use std::cell::RefCell;
    use std::rc::Rc;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::{Catcode, FileId, Span, Sym, Tok, Token};
    use crate::util::digest::Digest;

    pub enum Mode {
        /// Names and paths are written out in full: equal bytes mean equal
        /// values in any run. A span in an `own` file is written as a mark
        /// and kept in `seen`: text that moved digests the same.
        Hash { names: super::Names, files: Vec<Rc<str>>, own: Vec<bool>, seen: Vec<Span> },
        /// Numbers are written as indices into tables built on the way.
        Encode { syms: HashMap<u32, u32>, sym_order: Vec<u32>, files: HashMap<FileId, u32>, file_order: Vec<FileId> },
        /// Indices are read back through the tables of the run installing it,
        /// and spans through `moved` where their text now stands.
        Decode { syms: Vec<Sym>, files: Vec<FileId>, moved: std::sync::Arc<HashMap<Span, Span>> },
    }

    thread_local! {
        static MODE: RefCell<Option<Mode>> = const { RefCell::new(None) };
    }

    /// Run `f` with `mode` in force and hand the mode back with its result.
    pub fn with<R>(mode: Mode, f: impl FnOnce() -> R) -> (R, Mode) {
        let previous = MODE.with(|m| m.borrow_mut().replace(mode));
        let result = f();
        let mode = MODE.with(|m| std::mem::replace(&mut *m.borrow_mut(), previous));
        (result, mode.expect("the codec mode is still in force"))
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

    /// What a digest takes for a span in an `own` file.
    const MOVED: u64 = u64::MAX;

    /// A value a cache holds very many of. A list of them is one byte string ([`pack`]), written
    /// and read without a step of serde per field, the mode's tables looked up once a list.
    pub trait Packed: Sized {
        fn pack(&self, to: &mut Packer);
        fn unpack(from: &mut Unpacker) -> Option<Self>;
    }

    type Numbers<'a, K> = (&'a mut HashMap<K, u32>, &'a mut Vec<K>);

    /// The bytes of a packed list, and where its last span was: the next is a step from it.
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

        /// A number whose sign counts, small where it is near zero.
        pub fn signed(&mut self, n: i64) {
            self.num((n << 1 ^ n >> 63) as u64);
        }

        /// What [`Unpacker::sym`] reads `sym` by.
        pub fn sym(&mut self, sym: Sym) -> u64 {
            self.tables.as_mut().map_or(sym.0, |((known, order), _)| number(known, order, sym.0)).into()
        }

        /// Along the line the last span was on, or a new file and line.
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

    /// A packed list being read, in the numbers of the run that reads it.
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
            debug_assert!(!matches!(m, Some(Mode::Hash { .. })), "a packed list holds numbers of this run");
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

    /// The list [`pack`] wrote where `bytes` begin, in the numbers it was packed with.
    pub(super) fn unpack_first<T: Packed>(bytes: &[u8]) -> Option<Vec<T>> {
        Unpacker { bytes, tables: None, here: Span::default() }.list()
    }

    /// The list [`pack`] wrote as exactly `bytes`.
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

    /// Serde for a list written by [`pack`].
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
                Tok::Chr(c, cat) => (u64::from(c) << 4 | cat as u64) << 2 | 1,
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
                1 => Tok::Chr(char::from_u32((word >> 6) as u32)?, Catcode::from_u8((word >> 2) as u8 & 15)?),
                _ => Tok::Param((word >> 2) as u8),
            };
            Some(Token { tok, span: from.span()? })
        }
    }

    /// Token texts are most of what a cache holds. A digest takes a text's own digest.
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
    impl crate::fixed::shared::Listed for Vec<Token> {}

    /// The number of `key` in a table built on the way.
    fn number<K: Copy + Eq + std::hash::Hash>(known: &mut HashMap<K, u32>, order: &mut Vec<K>, key: K) -> u32 {
        let next = known.len() as u32;
        *known.entry(key).or_insert_with(|| {
            order.push(key);
            next
        })
    }

    /// A text's digest by names and paths, the same in every run. A span in an `own` file counts
    /// as [`MOVED`] and is kept in `seen`.
    pub(crate) fn text_digest(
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

    /// [`text_digest`] of a macro's text, where the mode asks for digests. Asked for again (the
    /// next package reads it too), it is the same unless a token of it stands in the project.
    /// Only a mode that tells the project's files names files as the run does: any other digests
    /// the text itself.
    pub(super) fn body_digest(body: &super::Body) -> Option<u64> {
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

impl Span {
    pub fn new(file: FileId, line: u32, col: u32) -> Self {
        Self { file, line, col }
    }
    /// Source order within a document, used by positional filters.
    pub fn before(&self, line: u32, col: u32) -> bool {
        self.line < line || (self.line == line && self.col < col)
    }
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.line, self.col)
    }
}

/// The interned name of a control sequence: an index into an [`Interner`].
/// [`Tok::Cs`] and [`Meaning`] carry a `Sym` rather than the name's text.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct Sym(pub u32);

/// Active characters have their own region of the meaning table (tex.web
/// § 344), so `~` and `\~` never share a meaning. satex keeps that region
/// under a prefix that cannot be written in a source file.
pub const ACTIVE: char = '\u{1}';

/// The code of a character satex does not know, such as a digit of an
/// unknown `\the\count0`: U+10FFFF is a noncharacter no document spells.
pub const UNKNOWN_CHAR: char = '\u{10FFFF}';

/// The name of the token that stands for text satex cannot know
/// ([`Machine::unknown`](crate::analysis::machine::Machine)): no file can spell it
/// with the catcodes a run starts with.
pub const UNKNOWN_CS: &str = "\u{2}unknown:";

/// What the names of every kind of unknown text satex makes begin with:
/// [`UNKNOWN_CS`], typed digits, unknown names and the rest.
pub const UNKNOWN_PREFIX: &str = "\u{2}unknown";

/// One digit, `0` to `9`, of an unknown number: what taking one token
/// from unknown digits yields (a character of category 12, tex.web § 465).
pub const UNKNOWN_DIGIT: char = '\u{10FFFE}';

/// One digit, `1` to `9`, of an unknown number: the first of a spelling
/// that `\the` and `\number` print, which never has a leading zero
/// (tex.web §§ 103, 104).
pub const UNKNOWN_NONZERO: char = '\u{10FFFB}';

/// Any one character: what `\lowercase` makes of a character whose code
/// is not known, its category kept.
pub const UNKNOWN_ANY: char = '\u{10FFFA}';

/// A line of only this character parts the texts a file the build wrote
/// may hold: one per path that wrote it otherwise, up to `limits.meaning_set`.
pub const TEXT_OR: char = '\u{10FFF9}';

/// Parts the lines one written line may be (a join of build runs that wrote it
/// differently): `a LINE_OR b`. An empty one is no line at all.
pub const LINE_OR: char = '\u{10FFF6}';

/// What a file's mouth gives where a read runs into a line of choices
/// ([`Mouth::choices`]): no token of the file, a sign to take the line apart.
pub const LINE_CHOICE: &str = "\u{2}line choice";

/// Opens and closes a number a run wrote that lies in an interval:
/// `NUMBER lo..hi NUMBER` reads back as unknown digits of that interval,
/// spelled as `\number` prints (a join of build runs that wrote 40 and 41).
pub const WRITTEN_NUMBER: char = '\u{10FFF5}';

/// The text that writes a number in `lo..hi` ([`WRITTEN_NUMBER`]).
pub fn written_number(lo: i64, hi: i64) -> String {
    match lo == hi {
        true => lo.to_string(),
        false => format!("{WRITTEN_NUMBER}{lo}..{hi}{WRITTEN_NUMBER}"),
    }
}

/// The interval of a written number whose text after the opening
/// [`WRITTEN_NUMBER`] begins `s`, and the characters it takes with the close.
pub fn read_written_number(s: &[char]) -> Option<((i64, i64), usize)> {
    let end = s.iter().position(|&c| c == WRITTEN_NUMBER || c == '\n')?;
    let text: String = s[..end].iter().collect();
    let (lo, hi) = text.split_once("..")?;
    let (lo, hi): (i64, i64) = (lo.parse().ok()?, hi.parse().ok()?);
    (s[end] == WRITTEN_NUMBER && lo < hi).then_some(((lo, hi), end + 1))
}

/// One letter (category 11) of unknown text.
pub const UNKNOWN_LETTER: char = '\u{10FFFD}';

/// One character of category 12 of unknown text, not known to be a digit.
pub const UNKNOWN_OTHER: char = '\u{10FFFC}';

/// [`UNKNOWN_LETTER`] and [`UNKNOWN_OTHER`] that are hex digits
/// ([`TextClass::HEX`]).
pub const UNKNOWN_HEX_LETTER: char = '\u{10FFF8}';
pub const UNKNOWN_HEX_OTHER: char = '\u{10FFF7}';

/// Unknown text of a known class written to a file: one character per
/// class and lower bound (`class * 2 + one`), read back as that text.
const WRITTEN_UNKNOWN: u32 = 0x10_0000;

/// The character that writes unknown text of `class` to a file.
pub fn written_unknown(class: TextClass, one: bool) -> char {
    char::from_u32(WRITTEN_UNKNOWN + u32::from(class.0 & !TextClass::HEX.0) * 2 + u32::from(one)).unwrap_or(UNKNOWN_ANY)
}

/// Whether `c` is a character only a join writes into a build file: unknown text, a number's
/// interval, a choice of lines or of texts.
pub fn written_join(c: char) -> bool {
    c as u32 >= WRITTEN_UNKNOWN
}

/// The class and lower bound a [`written_unknown`] character stands for.
pub fn written_class(c: char) -> Option<(TextClass, bool)> {
    let i = (c as u32).checked_sub(WRITTEN_UNKNOWN).filter(|i| *i < 256)?;
    Some((TextClass((i / 2) as u8), i % 2 == 1))
}

/// Whether written text of `class` reads back as that class: its digits,
/// signs, spaces, braces and ASCII letters have the categories it names.
/// Other characters are taken to (a named gap: `\string` may write an
/// escape character).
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

/// Whether `c` is one character of unknown text.
#[inline]
pub fn is_unknown_char(c: char) -> bool {
    // They stand at the end of Unicode: most characters are told from them by one test.
    c >= UNKNOWN_HEX_OTHER && is_unknown_end(c)
}

fn is_unknown_end(c: char) -> bool {
    unknown_number_chars(c).is_some() || matches!(c, UNKNOWN_LETTER | UNKNOWN_OTHER | UNKNOWN_ANY)
}

/// Whether `c` is one unknown digit.
pub fn is_unknown_digit(c: char) -> bool {
    matches!(c, UNKNOWN_DIGIT | UNKNOWN_NONZERO)
}

/// The characters an unknown character of a number or a hex digit may be.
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

/// Whether character codes `a` and `b` may be equal when one is
/// [`UNKNOWN_CHAR`] (the digits of a number or its sign),
/// [`UNKNOWN_DIGIT`] (one digit), [`UNKNOWN_NONZERO`] (one digit but `0`),
/// [`UNKNOWN_LETTER`] or [`UNKNOWN_OTHER`].
pub fn may_equal_unknown_char(a: u32, b: u32) -> bool {
    let (letter, other) = (UNKNOWN_LETTER as u32, UNKNOWN_OTHER as u32);
    if a == UNKNOWN_ANY as u32 || b == UNKNOWN_ANY as u32 {
        return true;
    }
    let is = |c: u32, f: fn(char) -> bool| char::from_u32(c).is_some_and(f);
    // What each unknown character may be, the unknown ones included.
    let may_be = |c: u32, f: fn(char) -> bool| is(c, is_unknown_char) || is(c, f);
    if a == letter || b == letter {
        let x = if a == letter { b } else { a };
        return may_be(x, char::is_alphabetic);
    }
    if a == other || b == other {
        let x = if a == other { b } else { a };
        return may_be(x, |c| !c.is_alphabetic());
    }
    // Otherwise the characters of a number each may be meet.
    let (Some(x), Some(y)) = (char::from_u32(a), char::from_u32(b)) else { return false };
    match (unknown_number_chars(x), unknown_number_chars(y)) {
        (Some(xs), Some(ys)) => xs.chars().any(|c| ys.contains(c)),
        (Some(xs), None) => xs.contains(y),
        (None, Some(ys)) => ys.contains(x),
        (None, None) => false,
    }
}

/// What unknown text may hold: a set of token classes, ordered by
/// inclusion. Digits ⊑ a number (sign, point) ⊑ a dimension (unit letters)
/// ⊑ balanced text without control sequences ⊑ any text.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct TextClass(pub u8);

impl TextClass {
    pub const EMPTY: Self = Self(0);
    /// `0`–`9` of category 12.
    pub const DIGIT: Self = Self(1);
    /// `+`, `-`, `.` and `,` of category 12.
    pub const SIGN: Self = Self(2);
    /// Category 11.
    pub const LETTER: Self = Self(4);
    /// Any other character of category 12, or of another character
    /// category that does not open a group.
    pub const OTHER: Self = Self(8);
    pub const SPACE: Self = Self(16);
    /// Balanced braces.
    pub const BRACE: Self = Self(32);
    /// Control sequences, and so anything.
    pub const CS: Self = Self(64);
    /// Its letters and other characters are hex digits `0`–`9`, `A`–`F`,
    /// `a`–`f`: a restriction, kept only where it says something.
    pub const HEX: Self = Self(128);
    /// What nothing known types to: characters neither active nor braces.
    pub const WIDE: Self = Self(Self::PRINTED.0 | Self::LETTER.0);
    pub const NUMBER: Self = Self(Self::DIGIT.0 | Self::SIGN.0);
    /// What `\string`, `\meaning` and `\detokenize` print: characters of
    /// category 12 and spaces (tex.web § 464).
    pub const PRINTED: Self = Self(Self::NUMBER.0 | Self::OTHER.0 | Self::SPACE.0);
    pub const ANY: Self = Self(127);
    /// The one-letter spellings of the classes, in bit order: how a typed
    /// token names its class.
    const LETTERS: [char; 8] = ['d', 's', 'l', 'o', '_', 'b', 'c', 'h'];
    /// How many classes there are, [`Self::HEX`] ones among them.
    pub const COUNT: usize = 256;

    /// The class of these bits, [`Self::HEX`] dropped where it says nothing.
    pub fn new(bits: u8) -> Self {
        match bits & (Self::LETTER.0 | Self::OTHER.0) != 0 && bits & Self::CS.0 == 0 {
            true => Self(bits),
            false => Self(bits & !Self::HEX.0),
        }
    }

    /// Whether every letter and other character it holds is a hex digit.
    pub fn hex(self) -> bool {
        self.0 & Self::HEX.0 != 0 || !self.meets(Self(Self::LETTER.0 | Self::OTHER.0 | Self::CS.0))
    }

    /// The class without the categories of `other`.
    pub fn without(self, other: Self) -> Self {
        Self::new(self.0 & !(other.0 & !Self::HEX.0))
    }

    /// What `\detokenize` makes of text of this class: letters and
    /// braces become category 12, a name its characters and perhaps a
    /// space (tex.web § 262, § 464).
    pub fn printed(self) -> Self {
        let mut c = self.0 & Self::PRINTED.0;
        if self.meets(Self(Self::LETTER.0 | Self::BRACE.0)) {
            c |= Self::OTHER.0;
        }
        if self.meets(Self::CS) {
            c |= Self::PRINTED.0;
        }
        // Braces and names print characters that are no hex digits.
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

    /// The class of one token that is known, or an unknown character.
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

    /// Whether text of this class may hold `tok`.
    pub fn holds(self, tok: Tok) -> bool {
        self.meets(Self::of(tok))
    }

    /// The class as its letters.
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

    /// One character of this class, when every character it may hold has
    /// the same category: what taking one token from such text yields.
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

/// Hashes names for the interner: fast, as the table is never iterated.
#[derive(Default, Clone, Copy)]
pub struct NameHash;

pub struct NameHasher(u64);

impl std::hash::BuildHasher for NameHash {
    type Hasher = NameHasher;
    fn build_hasher(&self) -> NameHasher {
        NameHasher(0)
    }
}

impl std::hash::Hasher for NameHasher {
    fn write(&mut self, bytes: &[u8]) {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        let (chunks, remainder) = bytes.as_chunks::<8>();
        for &c in chunks {
            self.0 = (self.0.rotate_left(5) ^ u64::from_le_bytes(c)).wrapping_mul(K);
        }
        let mut tail = 0u64;
        for &b in remainder {
            tail = tail << 8 | u64::from(b);
        }
        self.0 = (self.0.rotate_left(5) ^ tail).wrapping_mul(K);
    }
    fn write_u64(&mut self, w: u64) {
        self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn write_u16(&mut self, w: u16) {
        self.write_u64(u64::from(w));
    }
    fn write_u8(&mut self, w: u8) {
        self.write_u64(u64::from(w));
    }
    fn write_u32(&mut self, w: u32) {
        self.write_u64(u64::from(w));
    }
    fn write_usize(&mut self, w: usize) {
        self.write_u64(w as u64);
    }
    fn write_isize(&mut self, w: isize) {
        self.write_u64(w as u64);
    }
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 29)
    }
}

/// The table of control sequence names: every [`Sym`] is an index into it,
/// and [`Token`] carries the [`Sym`] rather than the text.
#[derive(Default, Clone)]
pub struct Interner {
    /// The names up to the last fold, shared by the copies a checkpoint makes: a copy
    /// costs the names numbered since, not all of them.
    base: Rc<NameTable>,
    /// The names numbered since, after the base's.
    rest: Rc<NameTable>,
    /// While a package cache is being captured: every name asked for, in the
    /// order it was first asked for, which is the order a run that does not
    /// have them yet would number them in.
    touched: Option<(Vec<u64>, Vec<Sym>)>,
    /// A bit per name that begins with [`OWN_NAME`]: hot tests of satex's
    /// own names look here before they read the text.
    own: Rc<Vec<u64>>,
    /// Names asked for by [`NameKey`] ([`Interner::keyed`]): typesetting reads a font's
    /// fields and a character's codes per character, and formatting and hashing each
    /// name was a hot cost. Names are never taken back, so an entry stays right in every
    /// copy; not part of equality, which the names decide.
    keyed: Rc<std::collections::HashMap<NameKey, Sym, NameHash>>,
    /// The hottest of them by a row and a column the caller places them in
    /// ([`Interner::keyed`]): two indexes, no hash. Rows are shared apart, so a copy
    /// that adds a name copies one row.
    cells: Rc<Vec<Rc<Vec<Sym>>>>,
    /// The names of typed unknown text as the format holds them ([`Machine::typed_syms`]), for
    /// a sandbox over a copy of it: thousands to make anew. No part of what is written: one
    /// read back has none, and who needs them makes them.
    ///
    /// [`Machine::typed_syms`]: crate::analysis::machine::Machine::typed_syms
    pub(crate) typed: Option<Rc<[Sym]>>,
}

/// An empty cell of [`Interner::keyed`]'s grid.
const NO_CELL: Sym = Sym(u32::MAX);

/// What a hot name is built from: a kind, a static text and a number. The caller of
/// [`Interner::keyed`] builds the same name from the same key, and different names
/// from different ones.
pub type NameKey = (KeyKind, StaticText, u64);

/// A static text as a key, compared and hashed by where it lies: an equal text
/// elsewhere is only a second entry for the same name.
#[derive(Clone, Copy, Debug)]
pub struct StaticText(pub &'static str);

impl PartialEq for StaticText {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}

impl Eq for StaticText {}

impl std::hash::Hash for StaticText {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        h.write_usize(self.0.as_ptr() as usize);
        h.write_usize(self.0.len());
    }
}

/// The families of names [`NameKey`] stands for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum KeyKind {
    /// An engine key named by its text alone.
    Engine,
    /// A font's field: the field, the font.
    FontField,
    /// A font's `\fontdimen`: the font and the parameter, packed.
    FontParam,
    /// The slot for a family's unpinned writes: the family.
    Unpinned,
    /// The slot for a font field's unpinned writes: the field (empty for a parameter), the font.
    FontUnpinned,
    /// A character's entry in a code table: the table, the character.
    Code,
    /// The slot for every character of a code table: the table.
    AnyCode,
    /// A name the code spells out (`globaldefs`): the text is the name.
    Literal,
    /// A numbered register: the kind, the number.
    Register,
    /// A box register's recorded fact (`\u{4}box.⟨fact⟩.⟨n⟩`): the fact, the register.
    Box,
    /// An alignment's template state: the state, the alignment's level and column, packed.
    Template,
}

/// What satex's own names (registers, unknown text) begin with.
pub const OWN_NAME: char = '\u{2}';

/// Texts by number, standing in one, one after the other: each costs no allocation of its own.
#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Texts {
    text: String,
    /// Where each ends.
    #[serde(with = "ends")]
    ends: Vec<u32>,
}

/// Serde for [`Texts::ends`]: four bytes each, copied in one go. There are as many as names.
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
    pub(crate) fn len(&self) -> usize {
        self.ends.len()
    }

    #[inline]
    pub(crate) fn get(&self, i: usize) -> Option<&str> {
        let end = *self.ends.get(i)?;
        let begin = if i == 0 { 0 } else { self.ends[i - 1] };
        self.text.get(begin as usize..end as usize)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &str> {
        (0..self.len()).filter_map(|i| self.get(i))
    }

    fn push(&mut self, text: &str) {
        self.text.push_str(text);
        self.ends.push(u32::try_from(self.text.len()).expect("names fit 4 GiB"));
    }
}

impl<N: AsRef<str>> FromIterator<N> for Texts {
    fn from_iter<I: IntoIterator<Item = N>>(texts: I) -> Self {
        let mut all = Texts::default();
        texts.into_iter().for_each(|text| all.push(text.as_ref()));
        all
    }
}

/// Names by number, found by their text: one layer of an [`Interner`]. They stand in one text,
/// one after the other: a kernel has some two hundred thousand, and a string of its own for each
/// would cost every run an allocation.
#[derive(Default, Clone)]
pub(crate) struct NameTable {
    names: Texts,
    /// By hash, the next place tried the farther the more are taken: half a name's hash above
    /// its number plus one, 0 where free.
    index: Vec<u64>,
}

impl NameTable {
    pub(crate) fn len(&self) -> usize {
        self.names.len()
    }

    #[inline]
    fn get(&self, i: usize) -> Option<&str> {
        self.names.get(i)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &str> {
        self.names.iter()
    }

    /// A bit per name: whether it begins with `head`.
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

    /// The number of the name with this hash, or the free place it would take.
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
        if self.len() == 0 {
            return None;
        }
        self.find(name, std::hash::BuildHasher::hash_one(&NameHash, name)).ok()
    }

    /// Whether the index has room for `n` names: an eighth stays free.
    fn holds(&self, n: usize) -> bool {
        self.index.len() / 8 * 7 >= n
    }

    fn fit(&mut self, n: usize) {
        if !self.holds(n) {
            self.index = vec![0; (n / 7 * 8 + 8).next_power_of_two()];
            for i in 0..self.len() {
                let name = self.get(i).unwrap_or_default();
                let hash = std::hash::BuildHasher::hash_one(&NameHash, name);
                // No two are the same: the first free place, without a look at who has the others.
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

    /// Adds `name`, unless it is there.
    pub(crate) fn push(&mut self, name: &str) {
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

/// Serde for a [`NameTable`] with its index, which a kernel's names would cost every run to make
/// anew (hash and place each). Half the size of the names again, so only a format keeps it.
pub(crate) mod indexed {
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

/// Written as its text and its ends: the index is made anew.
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

/// New names a copy holds apart before they go into the shared base: a fold copies a
/// shared base once per this many names and a sixteenth of the base.
const FOLD_AFTER: usize = 1024;

/// Equal when they number the same names alike.
impl PartialEq for Interner {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.alike(other) == self.len() && self.touched == other.touched
    }
}

/// Every name of an [`Interner`], in symbol order, sharing its tables.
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
    /// How many of the first names both number alike: a shared table all at once.
    pub fn alike(&self, other: &Names) -> usize {
        let n = self.len().min(other.len());
        let shared = match Rc::ptr_eq(&self.base, &other.base) {
            true if Rc::ptr_eq(&self.rest, &other.rest) => n,
            true => self.base.len().min(n),
            false => 0,
        };
        (shared..n).find(|&i| self.get(i) != other.get(i)).unwrap_or(n)
    }
    /// The same names, the latest in a table of their own: kept while the interner goes on, it
    /// makes that copy nothing.
    pub fn apart(&self) -> Names {
        Names { base: self.base.clone(), rest: Rc::new(NameTable::clone(&self.rest)) }
    }
}

impl std::ops::Index<usize> for Names {
    type Output = str;
    fn index(&self, i: usize) -> &str {
        self.get(i).expect("a name of the interner")
    }
}

/// Written as its names: the rest is rebuilt from them. In a shared table, as the names past
/// those of the interner written before, where that one's are where this one's begin
/// ([`crate::fixed::shared::names_kept`]).
impl Serialize for Interner {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let names = self.names();
        let kept = crate::fixed::shared::names_kept(&names);
        (kept as u32, names.iter().skip(kept).collect::<NameTable>()).serialize(s)
    }
}

impl<'de> Deserialize<'de> for Interner {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let (kept, more) = <(u32, NameTable)>::deserialize(d)?;
        // The interner read before, which shares its table, and the names since.
        let interner = match kept {
            0 => Interner::from_table(more),
            _ => {
                let last = crate::fixed::shared::last_read::<Interner>().filter(|i| i.len() == kept as usize);
                let mut last = last.ok_or_else(|| serde::de::Error::custom("names kept from no interner"))?;
                more.iter().for_each(|name| _ = last.intern(name));
                last
            }
        };
        crate::fixed::shared::read_last(interner.clone());
        Ok(interner)
    }
}

impl Interner {
    /// Rebuild an interner from a stored name list, so that symbols recorded
    /// against it stay valid.
    pub fn from_names<N: AsRef<str>>(names: Vec<N>) -> Interner {
        Interner::from_table(names.into_iter().collect())
    }

    /// [`Interner::from_names`] of names already in a table: it is the base.
    pub(crate) fn from_table(base: NameTable) -> Interner {
        let own = base.headed(OWN_NAME);
        Interner { base: Rc::new(base), own: Rc::new(own), ..Interner::default() }
    }

    /// Whether `sym`'s name begins with [`OWN_NAME`].
    #[inline]
    pub fn own(&self, sym: Sym) -> bool {
        self.own.get(sym.0 as usize / 64).is_some_and(|w| w >> (sym.0 % 64) & 1 == 1)
    }

    pub fn intern(&mut self, s: &str) -> Sym {
        let sym = match self.lookup(s) {
            Some(sym) => sym,
            None => {
                let sym = Sym(self.len() as u32);
                if s.starts_with(OWN_NAME) {
                    let (own, i) = (Rc::make_mut(&mut self.own), sym.0 as usize);
                    own.resize(own.len().max(i / 64 + 1), 0);
                    own[i / 64] |= 1 << (i % 64);
                }
                Rc::make_mut(&mut self.rest).push(s);
                if self.rest.len() > FOLD_AFTER + self.base.len() / 16 {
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

    /// Whether `sym` names a numbered register ([`Interner::register`]), told by its text: a name
    /// read from a cache was never asked for by its key.
    pub fn is_register(&self, sym: Sym) -> bool {
        let text = self.name(sym);
        let kind = text.trim_end_matches(|c: char| c.is_ascii_digit());
        kind.len() < text.len()
            && kind.strip_prefix('\u{2}').is_some_and(|k| RegKind::parse(k.trim_end_matches('-')).is_some())
    }

    /// Whether the numbered register has a name yet ([`Interner::register`]), without making one.
    pub fn registered(&self, kind: &'static str, index: i64) -> bool {
        self.key_sym(&(KeyKind::Register, StaticText(kind), index as u64), None).is_some()
    }

    /// The name of a numbered register: `prefix`, `kind`, then `index`; formatted once.
    pub fn register(&mut self, prefix: char, kind: &'static str, index: i64) -> Sym {
        self.keyed((KeyKind::Register, StaticText(kind), index as u64), None, |t| *t = format!("{prefix}{kind}{index}"))
    }

    /// The name `key` stands for, which `name` writes where it was not asked for yet.
    #[inline]
    /// `cell` places the key in the grid instead of the map; the caller gives each key one
    /// cell and each cell one key.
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

    /// [`Interner::lookup`] of `name`, the name `key` stands for, found by the key where it
    /// was asked for before: no name is added and none counts as asked for.
    pub fn lookup_keyed(&mut self, key: NameKey, cell: Option<(usize, usize)>, name: &str) -> Option<Sym> {
        if let Some(sym) = self.key_sym(&key, cell) {
            return Some(sym);
        }
        let sym = self.lookup(name)?;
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

    /// The names asked for so far while recording, in order.
    pub fn touches(&self) -> &[Sym] {
        self.touched.as_ref().map_or(&[][..], |(_, order)| &order[..])
    }

    /// Start recording the names asked for, or stop and hand them back.
    pub fn record_touches(&mut self, on: bool) -> Vec<Sym> {
        let previous = std::mem::replace(&mut self.touched, on.then(|| (Vec::new(), Vec::new())));
        previous.map(|(_, order)| order).unwrap_or_default()
    }
    pub fn lookup(&self, s: &str) -> Option<Sym> {
        let i = self.base.lookup(s).or_else(|| Some(self.base.len() + self.rest.lookup(s)?))?;
        Some(Sym(i as u32))
    }
    pub fn name(&self, s: Sym) -> &str {
        let i = s.0 as usize;
        self.base.get(i).or_else(|| self.rest.get(i - self.base.len())).unwrap_or("?")
    }
    /// `\foo`, as TeX prints it (tex.web § 49).
    pub fn cs(&self, s: Sym) -> String {
        let name = self.name(s);
        // An active character prints as itself, not as a control sequence.
        let (mut out, name) = match name.strip_prefix(ACTIVE) {
            Some(rest) => (String::new(), rest),
            None => (String::from("\\"), name),
        };
        for ch in name.chars() {
            match ch {
                '\u{0}'..='\u{1f}' => {
                    out.push_str("^^");
                    out.push(char::from(ch as u8 + 64));
                }
                '\u{7f}' => out.push_str("^^?"),
                // the character a byte that is no UTF-8 is read as: no glyph to show
                '\u{FFFD}' => out.push_str("^^^^fffd"),
                _ => out.push(ch),
            }
        }
        out
    }

    pub fn len(&self) -> usize {
        self.base.len() + self.rest.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// How many of the first names both number alike. A run resumed from another's state
    /// shares its tables.
    pub fn alike(&self, other: &Interner) -> usize {
        self.names().alike(&other.names())
    }

    /// Whether every name of `other` is a name here, under the same symbol.
    pub fn holds(&self, other: &Interner) -> bool {
        self.alike(other) == other.len()
    }

    /// Every name, in symbol order, sharing the interner's tables.
    pub fn names(&self) -> Names {
        Names { base: self.base.clone(), rest: self.rest.clone() }
    }
}

/// The 16 category codes of The TeXbook § 232, the property a [`CatcodeTable`]
/// assigns to every character before the [`Mouth`] can turn it into a
/// [`Token`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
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
}

impl Catcode {
    const BY_CODE: [Catcode; 16] = {
        use Catcode::*;
        [Escape, Begin, End, Math, Tab, Eol, Param, Sup, Sub, Ignored, Space, Letter, Other, Active, Comment, Invalid]
    };

    pub fn from_u8(n: u8) -> Option<Catcode> {
        Self::BY_CODE.get(n as usize).copied()
    }
}

/// The catcode regime in force: every character maps to a [`Catcode`], which
/// the [`Mouth`] consults while it tokenizes. Local like other assignments,
/// so `\catcode` changes are undone by [`Env`](crate::engine::env::Env)'s save stack.
/// The characters past 255 are shared between copies: a path through an
/// undecided conditional copies the table and compares it at every join,
/// and unicode-math gives thousands of them a category.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CatcodeTable {
    #[serde(with = "crate::fixed::array")]
    ascii: [Catcode; 256],
    wide: Rc<HashMap<char, Catcode>>,
    /// A character past 255 not in `wide`: 12 in INITEX, 11 once a format
    /// has classified the letters.
    wide_default: Catcode,
    /// Characters whose category satex could not pin down, each with the
    /// categories it may have, one bit each (all for the top of the
    /// lattice). tex.web has no such state. [`CatcodeTable::get`] still
    /// answers with the last one known, a guess no reader may trust
    /// without asking [`CatcodeTable::is_unknown`] first.
    unknown: Rc<std::collections::BTreeMap<char, u16>>,
    /// The hull of the character codes a `\catcode` through a number satex
    /// could not pin down may have named: those categories are unknown but
    /// the ones assigned since, which `known` holds.
    reach: Option<(u32, u32)>,
    /// The categories those writes may have stored, one bit each: a character
    /// in reach is its last known category or one of these.
    reach_cats: u16,
    known: Rc<std::collections::BTreeSet<char>>,
    /// Characters given their category globally in a group: whether surely, or on some path only.
    global: Rc<std::collections::BTreeMap<char, bool>>,
}

/// A character's category as the save stack keeps it (tex.web § 276).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SavedCat {
    pub cat: Catcode,
    /// [`CatcodeTable::may`] then.
    pub may: u16,
    /// Whether it was global then: surely, or on some path only.
    pub global: Option<bool>,
}

impl SavedCat {
    fn cats(self) -> u16 {
        if self.may == 0 { 1 << self.cat as u8 } else { self.may }
    }

    /// What either path put on the save stack.
    pub fn join(&mut self, other: SavedCat) {
        let joined = self.cats() | other.cats();
        self.may = if joined.count_ones() > 1 { joined } else { 0 };
        self.global = either_global(self.global, other.global);
    }
}

/// Global for sure only where both paths say so.
fn either_global(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    if a == b { a } else { Some(false) }
}

/// Equal tables are equal fields: an `Rc` of one compares by address first.
impl Eq for CatcodeTable {}

impl PartialEq for CatcodeTable {
    fn eq(&self, other: &Self) -> bool {
        // Every entry, with no early end: the compiler compares sixteen at once.
        self.ascii.iter().zip(&other.ascii).fold(true, |same, (a, b)| same & (a == b))
            && self.wide_default == other.wide_default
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
    /// Becomes a copy of `live`, keeping the shared maps it already holds.
    pub fn refresh(&mut self, live: &CatcodeTable) {
        let CatcodeTable { ascii, wide, wide_default, unknown, reach, reach_cats, known, global } = self;
        (*ascii, *wide_default, *reach, *reach_cats) = (live.ascii, live.wide_default, live.reach, live.reach_cats);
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

    /// INITEX's table (tex.web § 232): letters 11, `\\` 0, `%` 14, `^^@` 9,
    /// `^^M` 5, space 10, `^^?` 15, everything else 12.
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
            wide_default: Catcode::Other,
            unknown: Rc::default(),
            reach: None,
            reach_cats: 0,
            known: Rc::default(),
            global: Rc::default(),
        }
    }

    /// INITEX defaults plus the assignments `latex.ltx` makes.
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
        table.wide_default = Catcode::Letter;
        table
    }

    /// The categories of the codes below 128, as [`CatcodeTable::get`] gives them, as bytes:
    /// two compare as one block.
    pub fn ascii_low(&self) -> [u8; 128] {
        std::array::from_fn(|i| self.ascii[i] as u8)
    }

    pub fn get(&self, c: char) -> Catcode {
        let n = c as u32;
        if n < 256 { self.ascii[n as usize] } else { *self.wide.get(&c).unwrap_or(&self.wide_default) }
    }

    pub fn set(&mut self, c: char, cat: Catcode) {
        let n = c as u32;
        if n < 256 {
            self.ascii[n as usize] = cat;
        } else if self.wide.get(&c) != Some(&cat) {
            Rc::make_mut(&mut self.wide).insert(c, cat);
        }
        // An assignment satex could follow makes the category known again.
        if self.unknown.contains_key(&c) {
            Rc::make_mut(&mut self.unknown).remove(&c);
        }
        if self.reaches(c) && !self.known.contains(&c) {
            Rc::make_mut(&mut self.known).insert(c);
        }
    }

    /// Whether the category of `c` is not known: [`CatcodeTable::get`]'s
    /// answer for it is a guess, and everything that dispatches on it must
    /// widen instead.
    #[inline]
    pub fn is_unknown(&self, c: char) -> bool {
        self.may(c) != 0
    }

    /// Whether every character's category is known: no `is_unknown` holds.
    pub fn all_known(&self) -> bool {
        self.reach.is_none() && self.unknown.is_empty()
    }

    /// The categories `c` may have, one bit each.
    pub fn cats(&self, c: char) -> u16 {
        match self.may(c) {
            0 => 1 << self.get(c) as u8,
            may => may,
        }
    }

    /// [`CatcodeTable::cats`] where more than one, else 0: what the save
    /// stack keeps beside the category.
    pub fn may(&self, c: char) -> u16 {
        let reach = self.reaches(c) && !self.known.contains(&c);
        let own = self.unknown.get(&c).copied().unwrap_or(1 << self.get(c) as u8);
        let cats = if reach { own | self.reach_cats } else { own };
        if cats.count_ones() > 1 { cats } else { 0 }
    }

    /// `\catcode` was given a number satex does not know: the character's
    /// category is anything from here on.
    pub fn set_unknown(&mut self, c: char) {
        self.set_may(c, u16::MAX);
    }

    /// The character's category is one of `cats`, one bit each.
    pub fn set_may(&mut self, c: char, cats: u16) {
        if let Some(cat) = (cats.count_ones() == 1).then(|| Catcode::from_u8(cats.trailing_zeros() as u8)).flatten() {
            return self.set(c, cat);
        }
        Rc::make_mut(&mut self.unknown).insert(c, cats);
        if self.known.contains(&c) {
            Rc::make_mut(&mut self.known).remove(&c);
        }
    }

    /// `\catcode` assigned one of `cats` (one bit per category) through a
    /// character number satex could not pin down (tex.web § 1232): each
    /// character in `lo..=hi` is its old category or one of `cats`.
    pub fn set_reach(&mut self, lo: u32, hi: u32, cats: u16) {
        let reach = self.reach.map_or((lo, hi), |(a, b)| (a.min(lo), b.max(hi)));
        self.reach = Some(reach);
        self.reach_cats |= cats;
        let known: std::collections::BTreeSet<char> =
            self.known.iter().copied().filter(|&c| !(lo..=hi).contains(&(c as u32))).collect();
        self.known = Rc::new(known);
    }

    /// The characters in `lo..=hi` of a structural category (neither letter
    /// nor other) and known keep it past [`CatcodeTable::set_reach`]: the
    /// named assumption `unknown-char-catcode`. Whether any was kept.
    pub fn keep_structural(&mut self, lo: u32, hi: u32) -> bool {
        let plain = |cat| matches!(cat, Catcode::Letter | Catcode::Other);
        let ascii = (lo..=hi.min(255)).filter_map(char::from_u32);
        let kept: Vec<char> = ascii
            .chain(self.wide.keys().copied().filter(|c| (lo..=hi).contains(&(*c as u32))))
            .filter(|c| !self.unknown.contains_key(c) && !plain(self.get(*c)))
            .collect();
        if !kept.is_empty() {
            Rc::make_mut(&mut self.known).extend(kept.iter().copied());
        }
        !kept.is_empty()
    }

    fn reaches(&self, c: char) -> bool {
        self.reach.is_some_and(|(lo, hi)| (lo..=hi).contains(&(c as u32)))
    }

    /// Put back what [`Env`](crate::engine::env::Env)'s save stack saved: `may` as
    /// [`CatcodeTable::may`] gave it.
    pub fn restore(&mut self, c: char, cat: Catcode, may: u16) {
        self.set(c, cat);
        if may != 0 {
            self.set_may(c, may);
        }
    }

    /// The categories of `table`, at the levels this one has them.
    pub fn take_table(&mut self, table: CatcodeTable) {
        let global = std::mem::take(&mut self.global);
        *self = CatcodeTable { global, ..table };
    }

    /// What the save stack keeps of `c`.
    pub fn saved(&self, c: char) -> SavedCat {
        SavedCat { cat: self.get(c), may: self.may(c), global: self.global.get(&c).copied() }
    }

    /// Whether `c` holds a category no group undoes (`None`: one it does).
    pub fn set_global(&mut self, c: char, global: Option<bool>) {
        if self.global.get(&c).copied() != global {
            let map = Rc::make_mut(&mut self.global);
            match global {
                Some(sure) => map.insert(c, sure),
                None => map.remove(&c),
            };
        }
    }

    /// A group that saved `old` of `c` ends (tex.web § 283): a category made global since stays,
    /// one made so on some path only may be either.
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
        for (c, cat) in self.wide.iter() {
            if other.get(*c) != *cat {
                out.push((*c, *cat as u8));
            }
        }
        out
    }

    /// Whether the two tables say different things about `c`.
    fn differs(&self, other: &CatcodeTable, c: char) -> bool {
        self.cats(c) != other.cats(c)
    }

    /// The characters the two tables do not agree about: over the category
    /// lattice of tex.web § 232 the join knows one only where both sides
    /// know it and name the same one.
    pub fn disagreements(&self, other: &CatcodeTable) -> Vec<char> {
        let mut out = Vec::new();
        for code in 0..256u32 {
            let c = char::from_u32(code).expect("below the surrogates");
            if self.differs(other, c) {
                out.push(c);
            }
        }
        // The wide characters two tables may part about: those either one
        // gave a category or marked, the rest being the shared default.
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

    /// Widen this table to cover `other` as well: the reach is the hull of
    /// both (widened, a bound that moved goes to the end of the codes), and
    /// a character in it is still known only where both sides know it and
    /// name the same category.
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

    /// The join of the two tables over the category lattice, written here.
    pub fn join(&mut self, other: &CatcodeTable) {
        self.join_widen(other, false);
    }

    /// [`CatcodeTable::join`], widening the reach of unpinned writes.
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
            if let Some(cat) = Catcode::from_u8(*code) {
                self.set(*c, cat);
            }
        }
    }

    pub fn at_letter(&mut self, yes: bool) {
        self.set('@', if yes { Catcode::Letter } else { Catcode::Other });
    }
}

/// The value half of a [`Token`]: a control sequence, a character with its
/// [`Catcode`], or `#n` inside a macro body's parameter text.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Tok {
    Cs(Sym),
    Chr(char, Catcode),
    Param(u8),
}

impl Tok {
    /// The token as one word, for hashing many fast.
    pub fn word(self) -> u64 {
        match self {
            Tok::Cs(sym) => u64::from(sym.0),
            Tok::Chr(c, cat) => 1 << 62 | u64::from(c) << 8 | cat as u64,
            Tok::Param(n) => 2 << 62 | u64::from(n),
        }
    }
}

/// One token as the [`Mouth`] produces it: a [`Tok`] paired with the [`Span`]
/// it was read from. [`Meaning`] and [`MacroDef`] work in terms of these once
/// the gullet and stomach take over.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

/// TeX tokens compare by value, not source (`\ifx` requirement).
impl PartialEq for Token {
    fn eq(&self, other: &Self) -> bool {
        self.tok == other.tok
    }
}

impl Eq for Token {}

/// The index of the `}` that closes a group, for `from` just after its
/// opening `{`. Counts only `Begin`/`End` characters; `None` when unclosed.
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

    /// The token as one word for the analysis's own hashes: an ambient character by which
    /// one it is, so what the analysis decides does not depend on the date.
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

/// A token list as satex shows it: on the terminal (tex.web § 59).
pub fn detokenize(toks: &[Token], it: &Interner) -> String {
    detokenize_by(
        toks,
        it,
        Some('\\'),
        &|c: char| c.is_alphabetic(),
        Selector::File { newline: None, shows: Shows::Ascii },
    )
}

/// The prefix of a frozen copy of a primitive: the `\\relax` an `\\else` waits
/// behind (tex.web § 510), the token `\\pdfprimitive` puts back.
pub const FROZEN: &str = "\u{4}primitive.";

/// The name a control sequence prints with: a frozen copy prints its
/// primitive's text, as TeX's frozen ones do (tex.web § 222 `text`).
pub fn printed_name(name: &str) -> &str {
    name.strip_prefix(FROZEN).unwrap_or(name)
}

/// A name satex made for its own bookkeeping rather than one a document
/// wrote: a register, a code table entry or a marker for something unknown.
/// They start with a character no control sequence name can.
fn is_internal(name: &str) -> bool {
    matches!(name.chars().next(), Some('\u{1}'..='\u{8}'))
}

/// The characters an engine shows as themselves (tex.web § 49), each probed with `\write`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shows {
    /// `' '` through `'~'`: pdfTeX without a format.
    Ascii,
    /// Tab, line feed, `^^K` and 128-255 too: pdfTeX's formats, built with `cp227.tcx`.
    Bytes,
    /// Anything from 160 up too: XeTeX.
    Unicode,
    /// LuaTeX.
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

/// tex.web § 49: a character the engine cannot show prints as `^^X`, with
/// `X` the character 64 above it below `@` and 64 below it above, and as
/// `^^` with two lowercase hex digits from 128 up.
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

/// A token list as LuaTeX hands it to Lua (`\directlua`, `\luaescapestring`):
/// every character as itself, never as `^^X` (probed: `a^^Jb` arrives as
/// the bytes 97, 10, 98).
pub fn lua_string(toks: &[Token], it: &Interner) -> String {
    detokenize_by(toks, it, Some('\\'), &|c: char| c.is_alphabetic(), Selector::NewString)
}

/// Where tex.web § 59 `print` sends text.
#[derive(Clone, Copy)]
pub enum Selector {
    /// A string (`\detokenize`, `\meaning`, `\scantokens`): every
    /// character as itself.
    NewString,
    /// A file or the terminal: `^^X` for what the engine cannot show, and a
    /// line break at `\newlinechar`, tested before that conversion.
    File { newline: Option<char>, shows: Shows },
}

/// A token list as the engine prints it (tex.web § 292 `show_token_list`),
/// with `\escapechar` `escape` (§ 63; `None` prints none). A one-character control sequence gets a space after it when that
/// character's category is letter now (§ 262), so `\_ ` under expl3's catcodes.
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
    // tex.web § 59: a string takes each character as it is; a file breaks
    // the line at `\newlinechar`, else shows what it cannot as `^^X` (§ 49).
    let put = |out: &mut String, c: char| match to {
        Selector::File { newline, .. } if newline == Some(c) => out.push('\n'),
        Selector::File { shows, .. } if !shows.shows(c) => out.push_str(&printable(c)),
        _ => out.push(c),
    };
    for t in toks {
        match t.tok {
            Tok::Cs(sym) => {
                let name = printed_name(it.name(sym));
                // tex.web § 63 `print_esc`.
                escape.into_iter().for_each(|c| put(&mut out, c));
                // tex.web § 262: the control sequence with the empty name
                // prints as `\csname\endcsname`.
                if name.is_empty() {
                    out.push_str("csname");
                    escape.into_iter().for_each(|c| put(&mut out, c));
                    out.push_str("endcsname ");
                    continue;
                }
                // A satex-own name is left as it stands, so its markers stay
                // recognizable.
                if is_internal(name) {
                    out.push_str(name);
                } else {
                    name.chars().for_each(|c| put(&mut out, c));
                }
                // tex.web § 262 (`print_cs`): a multi-letter name always ends
                // with a space, and a one-character name does when that
                // character's category is letter — `\a ` but `\!`.
                let mut chars = name.chars();
                let single = chars.next().filter(|_| chars.next().is_none());
                if single.is_none_or(letter) {
                    out.push(' ');
                }
            }
            // tex.web § 294: a parameter character prints doubled.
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

/// Like `text_of`, but keep braces for structure (args, key-value lists).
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

/// Text value of a token list (braces dropped, control sequences bare).
pub fn text_of(toks: &[Token], it: &Interner) -> String {
    text_with(toks, it, |name, out| out.push_str(name))
}

/// What `\ref` prints of a label's tokens, as [`text_of`] spells it: `\protect` prints
/// nothing, and the hard space `~` leaves in a `\protected@edef` of an older kernel
/// (`\protect\nobreakspace␣`, a robust command's inner name) prints as `~` again.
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

/// The parameter a `#` followed by `next` names in a body of `arity`
/// parameters. tex.web § 479: only an other-character digit `1`..=`arity`
/// names one. Any other `#` stays a `#` character, the token after it is read
/// again, and TeX says the number is illegal.
pub fn param_ref(next: &Token, arity: u8) -> Option<u8> {
    match next.tok {
        Tok::Chr(d @ '1'..='9', Catcode::Other) if d as u8 - b'0' <= arity => Some(d as u8 - b'0'),
        _ => None,
    }
}

/// Turn `#1` into placeholder and `##` into literal `#` (The TeXbook, ch. 20).
/// `mark` says which control sequences stand for `#` here: none but the
/// character in TeX, a token meaning `\alignmark` as well in LuaTeX.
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
                // tex.web § 479 stores the second of the two.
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

/// The content of the next `{…}` in `s`, braces balanced, and what follows.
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

/// Where a line's comment starts: its first `%` not escaped by a `\`
/// (The TeXbook, ch. 2). A document that gives `%` another category code
/// is beyond what this says.
pub fn comment_start(line: &str) -> Option<usize> {
    let mut chars = line.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '%' => return Some(at),
            _ => {}
        }
    }
    None
}

/// The comments TeX reads as comments: `(line number from 1, byte of the `%`, line)` for every
/// `%` outside `\verb` and the verbatim-like environments, whose text TeX prints.  The one
/// reader of directives and magic comments.
pub fn real_comments(text: &str) -> Vec<(usize, usize, &str)> {
    const VERBATIM: [&str; 7] = ["verbatim", "verbatim*", "Verbatim", "lstlisting", "minted", "comment", "alltt"];
    let mut out = Vec::new();
    let mut open: Option<&str> = None;
    for (i, line) in text.lines().enumerate() {
        let mut at = 0;
        while at < line.len() {
            if let Some(name) = open {
                let end = format!("\\end{{{name}}}");
                let Some(found) = line[at..].find(&end) else { break };
                at += found + end.len();
                open = None;
                continue;
            }
            let rest = &line[at..];
            let Some(j) = rest.find(['%', '\\']) else { break };
            if rest.as_bytes()[j] == b'%' {
                out.push((i + 1, at + j, line));
                break;
            }
            let tail = &rest[j + 1..];
            at += j + 1;
            if let Some(after) = tail.strip_prefix("verb") {
                let after = after.strip_prefix('*').unwrap_or(after);
                if let Some(d) = after.chars().next().filter(|d| !d.is_alphanumeric() && !d.is_whitespace()) {
                    let from = at + tail.len() - after.len() + d.len_utf8();
                    at = line[from..].find(d).map_or(line.len(), |e| from + e + d.len_utf8());
                    continue;
                }
            }
            if let Some((env, _)) = tail.strip_prefix("begin{").and_then(|t| t.split_once('}'))
                && let Some(name) = VERBATIM.iter().find(|n| **n == env)
            {
                open = Some(name);
            } else if let Some(c) = tail.chars().next() {
                at += c.len_utf8(); // `\%` and `\\` escape the next character
            }
        }
    }
    out
}

pub fn comma_split(s: &str) -> Vec<String> {
    s.split(',').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
enum LineState {
    New,
    Skipping,
    Middle,
}

/// The mouth of tex.web's three-stage model: turns source characters into
/// [`Token`]s under a [`CatcodeTable`] the caller supplies, since catcodes are
/// group-local and the mouth itself is not.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Mouth {
    /// Shared, so that a path through an undecided conditional copies the
    /// position and not the file.
    #[serde(with = "crate::fixed::shared")]
    src: std::rc::Rc<[char]>,
    pos: usize,
    line: u32,
    col: u32,
    state: LineState,
    /// Line `\endinput` appeared on, if any (tex.web § 362).
    force_eof: Option<u32>,
    /// The `\endlinechar` in force when the current line was read: TeX
    /// appends it then, so a change later on the same line only affects the
    /// lines after it (tex.web § 362).
    line_end: EndLineChar,
    /// The character the last unknown-text token stood for. Only catcode
    /// 13 runs a meaning (tex.web §§ 232, 344), so the character is what
    /// bounds what that token may do.
    pub last_unknown: Option<char>,
    /// The character of several possible categories the last token met:
    /// the reader may split the path on it and read again.
    pub undecided: Option<char>,
    /// The class of the typed unknown text a run wrote that the last token
    /// stands for ([`written_unknown`]).
    pub written: Option<(TextClass, bool)>,
    /// The unknown digit a run wrote that the last token stands for, its
    /// digits of other categories now: one of them, each as it reads now.
    pub digit: Option<char>,
    /// The interval of the written number the last token stands for
    /// ([`WRITTEN_NUMBER`]). [`Self::written`] is its class where its
    /// characters read as written, else `None`.
    pub number: Option<(i64, i64)>,
    /// Set by the machine before a read of a file: a line of several choices
    /// ([`LINE_OR`]) reached within that read gives [`LINE_CHOICE`] and clears
    /// it, so the reader takes the line apart before any of it is read.
    pub choices: bool,
    /// A `^^` after a control word, reduced when the name ended (tex.web
    /// § 356 rewrites the buffer), as [`Mouth::sup_escape_at`] gives it, its position first.
    reduced: Option<(usize, usize, char, bool)>,
    pub file: FileId,
    /// The `%\satex@…` directives of comments read since the reader last
    /// took them ([`Directive`]).
    pub directives: Vec<Directive>,
    /// How each line read to its end since the reader last took them was read.
    pub lines: Vec<LineRead>,
    /// The line being read: where its comment began, the spaces it skipped.
    reading: LineRead,
    /// Where each line of `src` starts, found once: asked per definition and load.
    #[serde(skip)]
    starts: std::cell::OnceCell<std::rc::Rc<[usize]>>,
}

/// A control sequence seen ahead in a file ([`Mouth::looked`]): its place, what is behind it, its name.
#[derive(Clone, Copy, Debug)]
pub struct Looked {
    file: FileId,
    from: usize,
    end: usize,
    state: LineState,
    pub sym: Sym,
}

/// How one read of a line went, as `satex lsp`'s incremental plugins ask:
/// the column its comment began at and the columns (below 129) whose space
/// it skipped in state N or S without a token (tex.web §§ 347, 354).
/// All but the text, which [`Mouth::source`] gives: the place as what is left to read.
/// Field by field, so that [`Clone::clone_from`] writes into the lists a copy already holds:
/// a command's start state copies the mouth it reads ([`crate::analysis::machine`]'s `Refresh`)
/// without an allocation.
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

mouth_clone!(src pos line col state force_eof line_end last_unknown undecided written digit number choices reduced file directives lines reading starts);

impl std::fmt::Debug for Mouth {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let Mouth {
            src,
            pos,
            line,
            col,
            state,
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
        } = self;
        let all: (&dyn std::fmt::Debug, &dyn std::fmt::Debug, &dyn std::fmt::Debug) = (
            &(src.len().saturating_sub(*pos), line, col, state, force_eof, line_end),
            &(last_unknown, undecided, written, digit, number, choices, reduced),
            &(file, directives, lines, reading),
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

/// The text of the [`Directive`] a character of category 15 leaves: no comment can spell it.
pub const INVALID_CHAR: &str = "\u{1}invalid";

/// A comment `%\satex@<kind><text>`: TeX skips it, satex runs it where it
/// stands. `text` is the rest of the comment after `\satex@`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Directive {
    pub span: Span,
    #[serde(deserialize_with = "directive_text")]
    pub text: std::rc::Rc<str>,
}

/// Set once a [`Directive`] was read or loaded in this process. Until then no reader holds
/// one, and the main loop need not look for one per step.
static DIRECTIVES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether some reader may hold a [`Directive`]: false only while none was ever made.
pub fn directives_seen() -> bool {
    DIRECTIVES.load(std::sync::atomic::Ordering::Relaxed)
}

impl Directive {
    pub fn new(span: Span, text: std::rc::Rc<str>) -> Directive {
        DIRECTIVES.store(true, std::sync::atomic::Ordering::Relaxed);
        Directive { span, text }
    }
}

/// A loaded directive's text: a directive exists from here on ([`directives_seen`]).
fn directive_text<'de, D: serde::Deserializer<'de>>(d: D) -> Result<std::rc::Rc<str>, D::Error> {
    DIRECTIVES.store(true, std::sync::atomic::Ordering::Relaxed);
    <std::rc::Rc<str> as serde::Deserialize>::deserialize(d)
}

/// The prefix that makes a comment a [`Directive`].
pub const DIRECTIVE: &str = "\\satex@";

/// A position a [`Mouth`] can be resumed at: the start of a line, or the
/// end of the file.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct LineMark {
    pub pos: usize,
    pub line: u32,
    pub col: u32,
    pub force_eof: Option<u32>,
    pub ended: bool,
}

/// The character appended to each input line, `\endlinechar` (tex.web § 240).
/// [`Mouth::next_with`] appends it before tokenizing, which is how a blank
/// line becomes `\par`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct EndLineChar(pub i32);

impl EndLineChar {
    /// No value satex could follow: what a line ends with, or whether
    /// anything is appended, is not known. tex.web has no such state. It
    /// is the top of the lattice for this parameter.
    pub const UNKNOWN: Self = Self(i32::MIN);

    pub fn is_unknown(self) -> bool {
        self.0 == Self::UNKNOWN.0
    }

    /// The character appended, if the value names one (tex.web § 362:
    /// outside 0..=255 nothing is appended). Ask
    /// [`EndLineChar::is_unknown`] first, where `None` means not known.
    pub fn char(self) -> Option<char> {
        u8::try_from(self.0).ok().map(char::from)
    }

    /// The join of two values: a line ends the same way on both sides or
    /// it is not known how it ends.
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
        Self::shared(src.chars().collect::<Vec<_>>().into(), 0, file)
    }

    /// A mouth reading `src` from `pos` on as if it began there: line 1, state N.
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
            file,
            directives: Vec::new(),
            lines: Vec::new(),
            reading: LineRead::default(),
            starts: Default::default(),
        }
    }

    /// The text from the mouth's place to the end of its line.
    fn line_span(&self) -> (usize, usize) {
        let end = self.src[self.pos..].iter().position(|&c| c == '\n').map_or(self.src.len(), |e| self.pos + e);
        (self.pos, end)
    }

    /// At the start of a line a join of build runs left one of several
    /// ([`LINE_OR`]): those lines, an empty one for no line.
    pub fn line_choices(&self) -> Option<Vec<String>> {
        if self.state != LineState::New || self.col != 1 {
            return None;
        }
        let (from, to) = self.line_span();
        let line = &self.src[from..to];
        line.contains(&LINE_OR).then(|| line.split(|&c| c == LINE_OR).map(|s| s.iter().collect()).collect())
    }

    /// Whether [`Mouth::next_with`] takes one character next, inside a line, and gives it as a
    /// letter, other character or space: no escape, no stand-in for text not known, no line's start.
    pub fn types_next(&self, cats: &CatcodeTable) -> bool {
        self.col != 1
            && self.force_eof.is_none()
            && self.reduced.is_none()
            && self.peek_at(0).is_some_and(|c| {
                c < Self::PRIVATE
                    && !cats.is_unknown(c)
                    && match cats.get(c) {
                        Catcode::Letter | Catcode::Other => c != ' ',
                        Catcode::Space => self.state == LineState::Middle && !self.line_ends_at(self.pos),
                        _ => false,
                    }
            })
    }

    /// The control sequence [`Mouth::next`] would give, where it is a name met before that lies plain
    /// in this line: no unknown or private character and no `^^` in it or right behind it, and no
    /// line end that may carry it on. `cats` knows every category.
    pub fn looked(&self, cats: &CatcodeTable, it: &Interner) -> Option<Looked> {
        if self.force_eof.is_some() || self.reduced.is_some() || self.line_choices().is_some() {
            return None;
        }
        let plain = |at: usize| {
            let c = self.src.get(at).copied().filter(|c| (' '..Self::PRIVATE).contains(c))?;
            Some((c, cats.get(c))).filter(|c| c.1 != Catcode::Sup)
        };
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
                // The line's end adds a character to the name where that is a letter ([`Mouth::read_cs_name`]).
                if self.line_ends_at(end) {
                    let adds = |e: char| cats.get(e) == Catcode::Letter;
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

    /// Whether `n` undelimited arguments (tex.web § 391) lie plain behind the name `l` found, whole in
    /// its line, each name in them one that `plain` takes or one never met. Reads no token.
    pub fn holds_arguments(
        &self,
        l: Looked,
        n: u8,
        cats: &CatcodeTable,
        it: &Interner,
        plain: impl Fn(Sym) -> bool,
    ) -> bool {
        let mut at = l.end;
        // The category of the character at `at`, where the mouth gives it as it stands.
        let cat = |at: usize| {
            let c = self.src.get(at).copied().filter(|c| (' '..Self::PRIVATE).contains(c))?;
            Some(cats.get(c)).filter(|c| *c != Catcode::Sup && !self.line_ends_at(at))
        };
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

    /// Reads the control sequence [`Mouth::looked`] found here, as [`Mouth::next_with`] would.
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

    /// The stand-ins for unknown text are private use characters.
    const PRIVATE: char = '\u{E000}';

    /// Reads on inside a line over the letters and other characters [`Mouth::next`] would give one
    /// by one, up to the first in `stop`, with the single spaces between them, into `out`. Says how
    /// many characters besides spaces it read.
    pub fn typed_run(&mut self, cats: &CatcodeTable, stop: &str, out: &mut String) -> u32 {
        let known = cats.all_known();
        let typed = |c: &char| {
            ('!'..Self::PRIVATE).contains(c)
                && matches!(cats.get(*c), Catcode::Letter | Catcode::Other)
                && (known || !cats.is_unknown(*c))
                && !stop.contains(*c)
        };
        if self.col == 1 || self.state != LineState::Middle || self.force_eof.is_some() || self.reduced.is_some() {
            return 0;
        }
        let spaced = cats.get(' ') == Catcode::Space && !cats.is_unknown(' ');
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

    /// Reads the line at the mouth's place as `text`. The text is copied for
    /// this mouth alone; the line count stays, so later lines keep their numbers.
    pub fn put_line(&mut self, text: &str) {
        let (from, to) = self.line_span();
        let mut chars: Vec<char> = Vec::with_capacity(self.src.len() + text.len());
        chars.extend_from_slice(&self.src[..from]);
        chars.extend(text.chars());
        chars.extend_from_slice(&self.src[to..]);
        self.src = chars.into();
        self.starts = Default::default();
    }

    /// Where the mouth stands, when that is the start of a line or the end
    /// of the file: a mouth [`Mouth::resumed`] there reads on the same.
    /// The source text from `line`:`col` up to where the mouth stands.
    pub fn text_since(&self, line: u32, col: u32) -> String {
        self.chars_since(line, col).iter().collect()
    }

    /// Whether the text read since `line`:`col` holds `text`, with no copy of it.
    pub fn read_since_holds(&self, line: u32, col: u32, text: &str) -> bool {
        let read = self.chars_since(line, col);
        match text.chars().count() {
            0 => true,
            n => read.windows(n).any(|w| w.iter().copied().eq(text.chars())),
        }
    }

    /// [`Mouth::text_since`] as the characters themselves.
    fn chars_since(&self, line: u32, col: u32) -> &[char] {
        let end = self.pos.min(self.src.len());
        let starts = self.starts.get_or_init(|| {
            std::iter::once(0).chain(self.src.iter().enumerate().filter(|c| *c.1 == '\n').map(|(i, _)| i + 1)).collect()
        });
        // The first character at or past `line`:`col`: a column past the line's end is the next line's start.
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

    /// Where the mouth stands: its line, and the column it has read to.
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

    /// [`Mouth::line_mark`], or the start of the next line when the rest of
    /// this one makes no token under `cats` (ignored characters, trailing
    /// spaces, a comment, an end of line that adds nothing): standing there
    /// reads the same tokens. expl3 code ends every line so.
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
            match cats.get(c) {
                _ if cats.is_unknown(c) || c == '^' => return None,
                Catcode::Ignored | Catcode::Invalid => at += 1,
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
        // What the end of the line adds (tex.web § 347): nothing, a space
        // skipped outside state M, or an end of line dropped in state S
        // (after a control word: `skip_blanks+car_ret` finishes the line).
        let quiet = comment
            || self.line_end.char().is_none_or(|e| match cats.get(e) {
                Catcode::Ignored | Catcode::Comment | Catcode::Invalid => true,
                Catcode::Space => self.state != LineState::Middle,
                Catcode::Eol => self.state == LineState::Skipping,
                _ => false,
            });
        if !quiet {
            return None;
        }
        // Where [`Mouth::end_line`] from `at` stands, without a copy of the mouth: asked before
        // every command ([`crate::analysis::machine::checkpoint`]), a copy was most of its allocations.
        let pos = match (self.src.get(at)?, self.src.get(at + 1)) {
            ('\r', Some('\n')) => at + 2,
            ('\n', _) => at + 1,
            _ => return None,
        };
        Some(LineMark { pos, line: self.line + 1, col: 1, force_eof: self.force_eof, ended: pos >= self.src.len() })
    }

    /// A mouth over the file `src`: its last line ends even without a
    /// final newline, and gets the `\endlinechar` (tex.web § 31 `input_ln`).
    pub fn file(src: &str, file: FileId) -> Self {
        match src.ends_with(['\n', '\r']) || src.is_empty() {
            true if !src.is_empty() => Mouth::new(src, file),
            // tex.web § 538: an empty file has a first line all the same, an empty one.
            _ => Mouth::new(&format!("{src}\n"), file),
        }
    }

    /// A mouth over the file `src` standing at `mark`.
    pub fn resumed(src: &str, file: FileId, mark: LineMark) -> Self {
        let mut mouth = Mouth::file(src, file);
        mouth.seek(mark);
        mouth
    }

    /// The line read so far ends its read; one left before its end counts
    /// as read without a comment, which no incremental plugin trusts.
    fn end_read(&mut self, whole: bool) {
        let read = std::mem::take(&mut self.reading);
        self.lines.push(LineRead { line: self.line, comment: read.comment.filter(|_| whole), ..read });
    }

    /// The line being read counts as read up to here, without a comment:
    /// what a resume at a [`Mouth::quiet_line_mark`] keeps of it.
    pub fn note_partial_line(&mut self) {
        if self.col > 1 {
            self.lines.push(LineRead { line: self.line, comment: None, ..self.reading });
        }
    }

    /// This mouth standing at `mark` of its file.
    pub fn seek(&mut self, mark: LineMark) {
        if self.col > 1 {
            self.end_read(false);
        }
        self.pos = mark.pos.min(self.src.len());
        self.line = mark.line;
        self.col = mark.col;
        self.force_eof = mark.force_eof;
    }

    /// `t` as just read, with `par` for the `\par` of an empty line: `\partokenname` named it.
    pub(crate) fn named_par(&self, t: Token, par: Sym, it: &mut Interner) -> Token {
        // Only an empty line leaves state N behind with a control sequence.
        match self.state == LineState::New && t.tok == Tok::Cs(it.intern("par")) {
            true => Token::new(Tok::Cs(par), t.span),
            false => t,
        }
    }

    /// Where a lookahead that gave back `toks` (in reading order) left this
    /// mouth as if it stood at the start of their line: read from there
    /// under `cats`, it reads them and stands as it stands now.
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

    /// This mouth standing at `mark` to read its line again: what it read
    /// of the line so far is read anew.
    pub fn rewind(&mut self, mark: LineMark) {
        self.reading = LineRead::default();
        (self.pos, self.line, self.col, self.force_eof) = (mark.pos, mark.line, mark.col, mark.force_eof);
    }

    /// This mouth reading what `fresh` reads, which begins with what this
    /// one has read so far; else the line where it differs first. A line
    /// begun counts whole: TeX holds it in its buffer (tex.web § 31), and a
    /// token read from it looked past its end (`\use` stops at a non-letter).
    pub fn retext(&self, fresh: &Mouth) -> Result<Self, u32> {
        let begun = self.pos > 0 && self.src.get(self.pos - 1).is_some_and(|&c| c != '\n');
        let held = match begun {
            true => self.src[self.pos..].iter().position(|&c| c == '\n').map_or(self.src.len(), |i| self.pos + i + 1),
            false => self.pos,
        };
        match self.src[..held].iter().zip(fresh.src.iter()).position(|(a, b)| a != b) {
            None if fresh.src.len() >= held => {
                Ok(Mouth { src: fresh.src.clone(), starts: Default::default(), ..self.clone() })
            }
            at => {
                let at = at.unwrap_or(fresh.src.len());
                Err(1 + self.src[..at].iter().filter(|&&c| c == '\n').count() as u32)
            }
        }
    }

    /// `\endinput` sets `force_eof` (tex.web §§ 362, 360).
    pub fn end_input(&mut self) {
        self.force_eof.get_or_insert(self.line);
    }

    /// The characters still to read.
    pub fn left(&self) -> usize {
        self.src.len().saturating_sub(self.pos)
    }

    /// Whether `\endinput` has ended the file at the end of its line.
    pub fn ending(&self) -> bool {
        self.force_eof.is_some()
    }

    /// Whether the flag `\endinput` set is still waiting for a new line.
    /// tex.web's `force_eof` is one global, so a file opened before the flag
    /// fires takes it over (tex.web § 362).
    pub fn pending_eof(&self) -> bool {
        self.force_eof.is_some_and(|line| line >= self.line)
    }

    /// Hand the pending flag to this mouth. A file `start_input` opened
    /// reads its first line without asking, so it ends after that line. A
    /// pseudo file asks before its first line, so it yields nothing
    /// (tex.web § 362, etex.ch § 362).
    pub fn inherit_eof(&mut self, asks_first_line: bool) {
        self.force_eof = Some(match asks_first_line {
            true => self.line.saturating_sub(1),
            false => self.line,
        });
    }

    /// Give up the pending flag, which another file has taken over.
    pub fn release_eof(&mut self) {
        self.force_eof = None;
    }

    /// How many characters of the file have been read.
    /// The text read: one of the texts a file a run wrote may hold.
    pub fn source(&self) -> &std::rc::Rc<[char]> {
        &self.src
    }

    pub fn offset(&self) -> usize {
        self.pos
    }

    /// The text this mouth reads: held, its address tells two texts apart.
    pub fn text(&self) -> &std::rc::Rc<[char]> {
        &self.src
    }

    /// The text from `line`, `col` up to what was read last.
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
        Span::new(self.file, self.line, self.col)
    }

    /// Where TeX's `l.` line stands: a line's end once read leaves TeX on
    /// that line until it needs the next (tex.web § 362), so just past a
    /// newline it is the newline's place, not the next line's start.
    pub fn tex_here(&self) -> Span {
        let ended = self.col == 1 && self.line > 1 && self.pos > 0 && self.src.get(self.pos - 1) == Some(&'\n');
        if !ended {
            return self.here();
        }
        let start = self.src[..self.pos - 1].iter().rposition(|&c| c == '\n').map_or(0, |i| i + 1);
        Span::new(self.file, self.line - 1, (self.pos - start) as u32)
    }

    /// Characters read so far and in all.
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

    /// The comment from `start` to here, when it is a [`Directive`].
    fn note_directive(&mut self, comment: Span, start: usize) {
        let body = &self.src[start..self.pos];
        let lead = body.iter().take_while(|c| **c == ' ' || **c == '\t').count();
        let rest = &body[lead..];
        if rest.len() >= DIRECTIVE.len() && rest.iter().zip(DIRECTIVE.chars()).all(|(a, b)| *a == b) {
            let col = comment.col + 1 + u32::try_from(lead).unwrap_or(0);
            let text = rest[DIRECTIVE.len()..].iter().collect::<String>();
            self.directives.push(Directive::new(Span::new(self.file, comment.line, col), text.into()));
        }
    }

    fn peek_at(&self, k: usize) -> Option<char> {
        self.src.get(self.pos + k).copied()
    }

    /// `^^A` / `^^41` notation (tex.web § 352), and the `^^^^0041` and `^^^^^^01f600` of the
    /// Unicode engines: the character, its width and whether it took the appended
    /// `\endlinechar`, the last character of the buffer (`^^` ending a line is `^^M`). What it
    /// gives may begin such a notation itself.
    fn sup_escape_at(&self, at: usize, cats: &CatcodeTable) -> Option<(char, usize, bool)> {
        if let Some((p, width, c, appended)) = self.reduced
            && p == at
        {
            return Some((c, width, appended));
        }
        let mut cur = self.src.get(at).copied()?;
        if cats.get(cur) != Catcode::Sup || self.src.get(at + 1).copied()? != cur {
            return None;
        }
        let line = &self.src
            [..self.src[at..].iter().position(|c| matches!(c, '\n' | '\r')).map_or(self.src.len(), |n| at + n)];
        let limit = line.iter().rposition(|c| *c != ' ').map_or(0, |n| n + 1);
        let get = |i: usize| match i.cmp(&limit) {
            std::cmp::Ordering::Less => Some(line[i]),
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
        let mut loc = at + 1;
        while cats.get(cur) == Catcode::Sup
            && loc < limit
            && line[loc] == cur
            && let Some(a) = get(loc + 1)
        {
            let carets = 1 + (loc..limit).take(5).take_while(|&i| line[i] == cur).count();
            let wide = matches!(carets, 4 | 6) && crate::engine::source::reads_unicode();
            let digits = if wide { carets } else { 2 };
            let wide = hex(loc + digits - 1, digits).and_then(char::from_u32).map(|c| (c, 2 * digits - 1));
            let Some((c, step)) = wide.or_else(|| match a as u32 {
                _ if a == UNKNOWN_ANY => Some((a, 2)),
                n @ 0..0x80 => char::from_u32(n ^ 0x40).map(|c| (c, 2)),
                _ => None,
            }) else {
                break;
            };
            (cur, loc) = (c, loc + step);
        }
        (loc > at + 1).then(|| (cur, loc.min(limit) - at, loc > limit))
    }

    /// Reads what [`Mouth::sup_escape_at`] found here.
    fn take_reduced(&mut self, width: usize, appended: bool) {
        self.take(width);
        if appended {
            self.line_end = EndLineChar(-1);
        }
    }

    /// Whether only spaces, which `input_ln` drops (tex.web § 31), stand
    /// between `at` and the newline.
    fn line_ends_at(&self, at: usize) -> bool {
        self.src[at.min(self.src.len())..].iter().find(|c| **c != ' ').is_some_and(|c| matches!(c, '\n' | '\r'))
    }

    /// Steps over the trailing spaces `input_ln` drops.
    fn skip_trailing_spaces(&mut self) {
        if self.peek_at(0) == Some(' ') && self.line_ends_at(self.pos) {
            while self.peek_at(0) == Some(' ') {
                self.bump();
            }
        }
    }

    /// Drop the rest of the line the mouth stands in: where that began,
    /// or `None` at the start of a line.
    pub fn skip_line(&mut self) -> Option<(u32, u32)> {
        if self.col == 1 {
            return None;
        }
        let from = (self.line, self.col);
        while let Some(n) = self.peek_at(0) {
            if n == '\n' || n == '\r' {
                break;
            }
            self.bump();
        }
        self.end_line();
        self.state = LineState::New;
        Some(from)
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

    /// Read control sequence name after escape (The TeXbook § 355).
    fn read_cs_name(&mut self, cats: &CatcodeTable, it: &mut Interner) -> Sym {
        self.read_cs_name_inner(cats, it).unwrap_or_else(|| it.intern(""))
    }

    fn read_cs_name_inner(&mut self, cats: &CatcodeTable, it: &mut Interner) -> Option<Sym> {
        let first = match self.sup_escape_at(self.pos, cats) {
            Some((decoded, width, appended)) => {
                self.take_reduced(width, appended);
                decoded
            }
            // An escape character at the end of a line names the appended
            // `\endlinechar`, or, when none is appended, nothing: the result
            // is `\csname\endcsname` (tex.web § 354).
            None if self.line_ends_at(self.pos) => {
                self.skip_trailing_spaces();
                self.end_line();
                // The name is the character the line ends with, which is
                // not known here (tex.web § 240).
                if self.line_end.is_unknown() {
                    self.state = LineState::Middle;
                    return Some(it.intern(UNKNOWN_CS));
                }
                let appended = self.line_end.char()?;
                self.state = match cats.get(appended) {
                    Catcode::Letter | Catcode::Space => LineState::Skipping,
                    _ => LineState::Middle,
                };
                return Some(it.intern(&appended.to_string()));
            }
            None => self.bump()?,
        };
        // Whether the name is this one character or goes on is the category
        // of `first`, which is not known: the name is not either.
        if cats.is_unknown(first) || first == UNKNOWN_ANY {
            self.state = LineState::Middle;
            self.undecided = Some(first);
            return Some(it.intern(UNKNOWN_CS));
        }
        if cats.get(first) != Catcode::Letter {
            self.state = if cats.get(first) == Catcode::Space { LineState::Skipping } else { LineState::Middle };
            let mut buf = [0u8; 4];
            return Some(it.intern(first.encode_utf8(&mut buf)));
        }
        let mut name = String::from(first);
        while let Some(c) = self.peek_at(0) {
            // The end of the line first: its trailing spaces and newline are no text, whatever
            // their category.
            if matches!(c, ' ' | '\n' | '\r') && self.line_ends_at(self.pos) {
                // Whether the appended character carries the name on is not known, so the
                // name is not either.
                if self.line_end.is_unknown() {
                    self.state = LineState::Middle;
                    return Some(it.intern(UNKNOWN_CS));
                }
                // The appended `\endlinechar` is the buffer's last character: a letter ends
                // the name (tex.web § 356).
                if let Some(appended) = self.line_end.char().filter(|a| cats.get(*a) == Catcode::Letter) {
                    self.skip_trailing_spaces();
                    self.end_line();
                    name.push(appended);
                }
                break;
            }
            // A character that may or may not carry the name on.
            if cats.is_unknown(c) {
                self.state = LineState::Middle;
                self.undecided = Some(c);
                return Some(it.intern(UNKNOWN_CS));
            }
            if cats.get(c) == Catcode::Letter {
                self.bump();
                name.push(c);
                continue;
            }
            match self.sup_escape_at(self.pos, cats) {
                Some((decoded, width, appended)) if cats.get(decoded) == Catcode::Letter => {
                    self.take_reduced(width, appended);
                    name.push(decoded);
                }
                Some((decoded, width, appended)) => {
                    self.reduced = Some((self.pos, width, decoded, appended));
                    break;
                }
                None => break,
            }
        }
        self.state = LineState::Skipping;
        Some(it.intern(&name))
    }

    /// Next token under the current catcode table, or `None` at EOF.
    pub fn next(&mut self, cats: &CatcodeTable, it: &mut Interner) -> Option<Token> {
        self.next_with(cats, it, EndLineChar::default())
    }

    /// `end_line` is appended to each line; if not `Eol`, produces that category instead.
    pub fn next_with(&mut self, cats: &CatcodeTable, it: &mut Interner, end_line: EndLineChar) -> Option<Token> {
        let begun = self.line;
        loop {
            if self.force_eof.is_some_and(|line| self.line > line) {
                return None;
            }
            // Every line starts in state N (tex.web § 360).
            if self.col == 1 {
                self.line_end = end_line;
                self.state = LineState::New;
                // A line of choices this read ran into (past a skipped line
                // end): the reader takes it apart first.
                if self.choices && self.line != begun && self.line_choices().is_some() {
                    self.choices = false;
                    return Some(Token::new(Tok::Cs(it.intern(LINE_CHOICE)), self.here()));
                }
            }
            self.skip_trailing_spaces();
            let span = self.here();
            let (c, written) = match self.sup_escape_at(self.pos, cats) {
                Some((decoded, width, appended)) => {
                    self.take_reduced(width, appended);
                    (decoded, false)
                }
                None => (self.bump()?, true),
            };
            // A line of the file ends where the file says, whatever the
            // catcode of character 10 or 13; what TeX sees there is the
            // appended `\endlinechar` (tex.web § 362). `^^J` written out is
            // an ordinary character, of category 12 in LaTeX.
            let cat = match written && (c == '\n' || c == '\r') {
                true => Catcode::Eol,
                false => cats.get(c),
            };
            // A category satex could not follow: what this character does to
            // the input is not known, so it stands for text that is not.
            if cat != Catcode::Eol && cats.is_unknown(c) {
                self.state = LineState::Middle;
                self.last_unknown = Some(c);
                self.undecided = Some(c);
                return Some(Token::new(Tok::Cs(it.intern(UNKNOWN_CS)), span));
            }
            // Text a run wrote to a file it did not know: the same unknown
            // text read back where the categories it was written in hold
            // now (tex.web § 343), else any text.
            // A number a run wrote in an interval: unknown digits of that interval
            // where digits (and a sign) read as written, else any text.
            if written && c == WRITTEN_NUMBER {
                self.state = LineState::Middle;
                let read = read_written_number(&self.src[self.pos..]);
                let class = match read {
                    Some(((lo, _), _)) if lo >= 0 => TextClass::DIGIT,
                    Some(_) => TextClass(TextClass::DIGIT.0 | TextClass::SIGN.0),
                    None => return Some(Token::new(Tok::Cs(it.intern(UNKNOWN_CS)), span)),
                };
                (0..read.map_or(0, |r| r.1)).for_each(|_| _ = self.bump());
                self.written = Some((class, true)).filter(|&(class, _)| reads_as_written(cats, class));
                self.number = read.map(|r| r.0);
                return Some(Token::new(Tok::Cs(it.intern(UNKNOWN_CS)), span));
            }
            // A choice of lines no reader resolved (in a line read whole): any text.
            if c == UNKNOWN_ANY || written && (c == LINE_OR || written_class(c).is_some()) {
                self.state = LineState::Middle;
                self.written = written_class(c).filter(|&(class, _)| reads_as_written(cats, class));
                return Some(Token::new(Tok::Cs(it.intern(UNKNOWN_CS)), span));
            }
            // One unknown digit the run wrote: a digit where every digit it
            // stands for is of category 12 now.
            if written && is_unknown_digit(c) {
                self.state = LineState::Middle;
                if !reads_as_written(cats, TextClass::DIGIT) {
                    let plain = |d: char| {
                        !cats.is_unknown(d) && matches!(cats.get(d), Catcode::Letter | Catcode::Other | Catcode::Active)
                    };
                    self.digit = unknown_number_chars(c).filter(|ds| ds.chars().all(plain)).map(|_| c);
                    return Some(Token::new(Tok::Cs(it.intern(UNKNOWN_CS)), span));
                }
                return Some(Token::new(Tok::Chr(c, Catcode::Other), span));
            }
            match cat {
                Catcode::Ignored => continue,
                // tex.web § 346: skipped, after an error the machine raises where it runs the directives
                Catcode::Invalid => {
                    self.directives.push(Directive::new(span, INVALID_CHAR.into()));
                    continue;
                }
                Catcode::Comment => {
                    self.reading.comment = Some(span.col);
                    let start = self.pos;
                    while let Some(n) = self.peek_at(0) {
                        if n == '\n' || n == '\r' {
                            break;
                        }
                        self.bump();
                    }
                    self.note_directive(span, start);
                    self.end_line();
                    self.state = LineState::New;
                    continue;
                }
                // tex.web § 348: the rest of the line goes, and the state alone says what is left.
                Catcode::Eol if !(written && matches!(c, '\n' | '\r')) => {
                    while self.peek_at(0).is_some_and(|n| !matches!(n, '\n' | '\r')) {
                        self.bump();
                    }
                    self.end_line();
                    match std::mem::replace(&mut self.state, LineState::New) {
                        LineState::New => return Some(Token::new(Tok::Cs(it.intern("par")), span)),
                        LineState::Middle => return Some(Token::new(Tok::Chr(' ', Catcode::Space), span)),
                        LineState::Skipping => continue,
                    }
                }
                Catcode::Eol => {
                    if c == '\r' && self.peek_at(0) == Some('\n') {
                        self.bump();
                    }
                    // What the line ends with is not known, so what it puts
                    // in the input is text that is not (tex.web § 240).
                    if self.line_end.is_unknown() {
                        self.state = LineState::New;
                        return Some(Token::new(Tok::Cs(it.intern(UNKNOWN_CS)), span));
                    }
                    let appended = match self.line_end.char() {
                        None => {
                            self.state = LineState::New;
                            continue;
                        }
                        Some(appended) => appended,
                    };
                    if cats.get(appended) != Catcode::Eol {
                        let state = std::mem::replace(&mut self.state, LineState::New);
                        match cats.get(appended) {
                            Catcode::Ignored | Catcode::Comment | Catcode::Invalid => continue,
                            // tex.web § 348: a character of category 10 is a
                            // space token, character code 32, and only in
                            // state M; in states N and S it is skipped.
                            Catcode::Space if state == LineState::Middle => {
                                return Some(Token::new(Tok::Chr(' ', Catcode::Space), span));
                            }
                            Catcode::Space => continue,
                            // tex.web § 354: nothing follows it, so the name is empty.
                            Catcode::Escape => return Some(Token::new(Tok::Cs(it.intern("")), span)),
                            cat => return Some(Token::new(Tok::Chr(appended, cat), span)),
                        }
                    }
                    match self.state {
                        LineState::New => {
                            self.state = LineState::New;
                            return Some(Token::new(Tok::Cs(it.intern("par")), span));
                        }
                        LineState::Middle => {
                            self.state = LineState::New;
                            return Some(Token::new(Tok::Chr(' ', Catcode::Space), span));
                        }
                        LineState::Skipping => {
                            self.state = LineState::New;
                            continue;
                        }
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
                cat => {
                    self.state = LineState::Middle;
                    return Some(Token::new(Tok::Chr(c, cat), span));
                }
            }
        }
    }
}

/// One element of a [`ParameterText`]: a literal token to match, or a `#n`
/// parameter placeholder.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ParamItem {
    Lit(Tok),
    /// `#n` with the token that stood for `#`: tex.web § 476 keeps its
    /// character (`match_token+cur_chr`), and § 508 compares it.
    Param(u8, Tok),
}

/// The `#1,#2.` part of a `\def`'s parameter text, matched against the call
/// to bind arguments before [`MacroDef::replacement_text`] is substituted.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct ParameterText {
    pub items: Vec<ParamItem>,
    pub arity: u8,
    /// `#1#{…}`: final argument delimited by `{`, left in input.
    pub brace_end: bool,
}

impl ParameterText {
    /// `mark` says which control sequences stand for `#` here, as in
    /// [`parameterize`].
    pub fn from_tokens(toks: &[Token], mark: impl Fn(Sym) -> bool) -> ParameterText {
        Self::parse(toks, mark).0
    }

    /// [`Self::from_tokens`], with the first `#` whose number is not the next
    /// one (tex.web § 476: "Parameters must be numbered consecutively", or
    /// past nine "You already have nine parameters").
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
                    // tex.web § 476 (`hash_brace`): a `#` at the end of the
                    // parameter text takes the body's `{` with it.
                    None => {
                        brace_end = true;
                        i += 1;
                        continue;
                    }
                    // tex.web § 479: the parameters are numbered as they
                    // come, whatever digit stands there. The digit is read
                    // only when it is the one expected.
                    Some(Tok::Chr(d, Catcode::Other))
                        if d.is_ascii_digit() && d as u8 - b'0' == arity + 1 && arity < 9 =>
                    {
                        arity += 1;
                        items.push(ParamItem::Param(arity, t.tok));
                        i += 2;
                        continue;
                    }
                    // "Parameters must be numbered consecutively": a token
                    // that is not the next number goes back and is read on,
                    // while the parameter takes the number it should have
                    // had. Past nine, "You already have nine parameters"
                    // drops the `#` and the token read with it.
                    Some(_) => {
                        misnumbered = misnumbered.or(Some(t.span));
                        if arity < 9 {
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
    /// Render parameter text as it appears in source.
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

/// One argument type from an xparse argument specification (`m`, `o`, `s`,
/// …), the vocabulary `\NewDocumentCommand` reads its arguments with.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ArgType {
    Mandatory,
    Optional(Option<String>),
    Star,
    TokenFlag(char),
    Delimited {
        open: char,
        close: char,
        required: bool,
        default: Option<String>,
    },
    Embellishment(String),
    /// `u{…}`: everything up to the delimiter, a `#n` a `\def` delimits.
    Until(String),
    /// Text a `\def`'s parameter text requires before its first argument.
    Literal(String),
    /// A keyword TeX's scanners accept here, with the quantity it takes:
    /// `\hbox to ⟨dimen⟩`, `\hskip … plus ⟨dimen⟩`, the `=` of `\count0=`.
    Keyword {
        word: String,
        value: Option<String>,
    },
    /// A quantity TeX scans here: `number`, `dimen`, `glue`, …
    Quantity(String),
}

/// An xparse argument signature: the list of [`ArgType`]s a
/// `\NewDocumentCommand`-family macro reads its arguments with.
/// [`MacroDef::arg_spec`] carries one when the macro came from that layer.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct ArgSpec {
    pub items: Vec<ArgType>,
    pub raw: String,
}

impl ArgSpec {
    /// A `\def` whose parameter text has delimiters reads exactly that
    /// (tex.web §§ 391-399): each `#n` is undelimited or runs to the text
    /// after it. `None` for a parameter text of bare `#n`s.
    pub fn from_parameter_text(text: &ParameterText, interner: &Interner) -> Option<ArgSpec> {
        if !text.brace_end && !text.items.iter().any(|i| matches!(i, ParamItem::Lit(_))) {
            return None;
        }
        let lit = |tok: Tok| detokenize(&[Token::new(tok, Span::default())], interner);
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
                        items.push(if delimiter.is_empty() { ArgType::Mandatory } else { ArgType::Until(delimiter) });
                    }
                }
            }
        }
        if let Some(mut delimiter) = pending {
            // `#1#{`: the argument runs to a `{`, which stays.
            if delimiter.is_empty() && text.brace_end {
                delimiter.push('{');
            }
            items.push(if delimiter.is_empty() { ArgType::Mandatory } else { ArgType::Until(delimiter) });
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

/// expl3 name signature gives arity per letter; `p`, `w`, `D` are unpredictable (interface3).
pub fn expl3_arity(name: &str) -> Option<u8> {
    const ARGUMENT_TYPES: &str = "NncVvoxefTF";
    const UNPREDICTABLE: &str = "pwD";
    let (stem, signature) = name.split_once(':')?;
    if stem.is_empty() || !stem.contains('_') {
        return None;
    }
    if !signature.chars().all(|c| ARGUMENT_TYPES.contains(c)) {
        let _ = UNPREDICTABLE;
        return None;
    }
    Some(signature.len() as u8)
}

named_enum! {
    /// Which TeX register kind a `\countdef`-style name addresses: count, dimen,
    /// skip, muskip, toks, box, or a read/write stream. [`Meaning::Register`]
    /// pairs it with the register number.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
    pub enum RegKind {
        Count => "count",
        Dimen => "dimen",
        Skip => "skip",
        MuSkip => "muskip",
        Toks => "toks",
        /// LuaTeX manual, "Attributes": an integer whose unset value is -"7FFFFFFF.
        Attribute => "attribute",
        Box => "box",
        Read => "read",
        Write => "write",
        /// `\chardef` and `\mathchardef`: a constant, not a register, whose
        /// number is its value (tex.web § 1224). The two are different
        /// meanings, so `\ifx` tells them apart.
        Char => "char",
        MathChar => "mathchar",
        /// `\Umathchardef` and `\Umathcharnumdef`: a `\Umathchar` constant,
        /// which `\ifx` and `\meaning` tell from a `\mathchar` one (XeTeX
        /// reference; LuaTeX manual, "Math").
        UMathChar => "Umathchar",
    }
}

impl RegKind {
    /// A `\chardef`-like constant: its number is its value, nothing is stored.
    pub fn is_constant(self) -> bool {
        matches!(self, RegKind::Char | RegKind::MathChar | RegKind::UMathChar)
    }
}

/// The number of a register allocated by a modeled `\newcount` and its
/// relatives, which satex does not number: its value lives on its own name
/// rather than on the numbered register.
pub const UNNUMBERED: u16 = u16::MAX;

/// A macro's replacement text. One from a format is decoded where it is first read: a document
/// reads few of the kernel's.
#[derive(Clone)]
pub struct Body {
    made: std::cell::OnceCell<Rc<[Token]>>,
    /// The format's texts, each packed for itself ([`codec::pack`]), where this one begins, and
    /// the name it defined there.
    stored: Option<(Rc<Stored>, u32, Sym)>,
    /// [`codec::text_digest`] of it where no token stands in a file of the project: the same for
    /// every reader then. 0 where no one asked yet.
    digest: std::cell::Cell<u64>,
}

/// A format's texts: before each, in eight bytes, its digest (0 for none).
pub(crate) struct Stored {
    pub(crate) bytes: Vec<u8>,
    /// Whether this run names the format's files as the digests do.
    pub(crate) named: std::cell::Cell<bool>,
}

impl Body {
    pub(crate) fn stored(of: &Rc<Stored>, at: u32, name: Sym) -> Body {
        Body { made: Default::default(), stored: Some((of.clone(), at, name)), digest: Default::default() }
    }

    /// Whether no one has asked for the text since the format was loaded.
    #[cfg(test)]
    pub(crate) fn unread(&self) -> bool {
        self.made.get().is_none()
    }

    /// Its digest where it is known.
    pub(crate) fn digest(&self) -> Option<u64> {
        let kept = || {
            let (of, at, _) = self.stored.as_ref().filter(|s| s.0.named.get())?;
            Some(u64::from_le_bytes(*of.bytes.get(*at as usize..)?.first_chunk()?))
        };
        Some(self.digest.get()).filter(|&d| d != 0).or_else(kept).filter(|&d| d != 0)
    }

    pub(crate) fn set_digest(&self, digest: u64) {
        self.digest.set(digest);
    }

    /// The digests stored beside the format's texts hold in this run, which names its files alike.
    pub(crate) fn trust_digests(&self) {
        if let Some((of, ..)) = &self.stored {
            of.named.set(true);
        }
    }

    /// The name whose text a format stored this as.
    pub(crate) fn named(&self) -> Option<Sym> {
        self.stored.as_ref().map(|s| s.2)
    }

    #[cold]
    fn read(&self) -> &Rc<[Token]> {
        self.made.get_or_init(|| {
            let text =
                self.stored.as_ref().and_then(|(of, at, _)| codec::unpack_first(of.bytes.get(*at as usize + 8..)?));
            Rc::from(text.expect("the format holds the text"))
        })
    }

    /// The text, shared.
    #[inline]
    pub fn rc(&self) -> Rc<[Token]> {
        Rc::clone(self)
    }
}

impl std::ops::Deref for Body {
    type Target = Rc<[Token]>;
    #[inline]
    fn deref(&self) -> &Rc<[Token]> {
        match self.made.get() {
            Some(text) => text,
            None => self.read(),
        }
    }
}

impl From<Rc<[Token]>> for Body {
    fn from(text: Rc<[Token]>) -> Body {
        Body { made: text.into(), stored: None, digest: Default::default() }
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
        crate::fixed::shared::serialize(&**self, s)
    }
}

impl<'de> Deserialize<'de> for Body {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Body, D::Error> {
        crate::fixed::shared::deserialize::<D, Rc<[Token]>>(d).map(Body::from)
    }
}

/// The compiled meaning of a macro: [`ParameterText`] to match, replacement
/// [`Token`]s to substitute into, and the `\long`/`\outer`/`\protected`
/// prefixes tex.web tracks per definition. [`Meaning::Macro`] wraps one.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MacroDef {
    pub parameter_text: ParameterText,
    /// Present when the macro came from the LaTeX/xparse layer.
    pub arg_spec: Option<ArgSpec>,
    pub replacement_text: Body,
    pub long: bool,
    pub outer: bool,
    pub protected: bool,
}

impl MacroDef {
    /// Whether the macro takes no parameters: its text is all it is.
    pub fn plain(&self) -> bool {
        self.parameter_text.items.is_empty() && !self.parameter_text.brace_end && self.arg_spec.is_none()
    }

    pub fn arity(&self) -> u8 {
        self.arg_spec.as_ref().map_or(self.parameter_text.arity, ArgSpec::arity)
    }

    /// How many undelimited parameters the macro takes, when that is all its
    /// parameter text is: `\def\x#1#2` and `\newcommand\x[2]` read the
    /// same arguments.
    fn undelimited(&self) -> Option<u8> {
        match &self.arg_spec {
            Some(spec) => spec.items.iter().all(|item| *item == ArgType::Mandatory).then(|| spec.arity()),
            None => {
                let text = &self.parameter_text;
                // `\newcommand` writes its parameters with `#`; another
                // parameter character makes another macro (tex.web § 508).
                let hash = |item: &ParamItem| matches!(item, ParamItem::Param(_, Tok::Chr('#', _)));
                (!text.brace_end && text.items.iter().all(hash)).then_some(text.arity)
            }
        }
    }
}

/// tex.web § 507: `\ifx` compares two macros by their prefixes, parameter
/// text and replacement text. How satex came to record the parameters is
/// not part of the meaning.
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

/// What a control sequence currently means: undefined, a [`Primitive`], a
/// [`MacroDef`], a `\let`-to-character, a register, or merely known to exist.
/// [`Env`](crate::engine::env::Env) maps every [`Sym`] to one; `\let` copies it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Meaning {
    Undefined,
    Primitive(Primitive),
    Macro(#[serde(with = "crate::fixed::shared")] Rc<MacroDef>),
    /// `\chardef`, `\mathchardef`, and `\let\x=a`.
    Char(char, Catcode),
    /// `\countdef\foo=12` and friends — a named register.
    Register(RegKind, u16),
    /// The abstract top element: we know the name is defined, not what it is.
    Unknown,
}

impl Meaning {
    pub fn kind(&self) -> &'static str {
        match self {
            Meaning::Undefined => "undefined",
            Meaning::Primitive(_) => "primitive",
            Meaning::Macro(_) => "macro",
            Meaning::Char(..) => "char",
            // `\chardef` and `\mathchardef` make constants, no registers (tex.web § 1224).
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
    /// Whether this meaning is `\relax` itself.
    pub fn is_relax(&self) -> bool {
        matches!(self, Meaning::Primitive(Primitive::Relax))
    }
    /// Defined as `\@ifundefined` sees it: a `\relax` name, as `\csname` leaves, is not.
    pub fn latex_defined(&self) -> bool {
        !(matches!(self, Meaning::Undefined) || self.is_relax())
    }
}

/// A control sequence's name as written (`\foo`, `foo`) without its escape:
/// at most one backslash goes, so `\\` names the control symbol `\\`, never
/// the null control sequence.
pub fn bare_name(name: &str) -> &str {
    name.strip_prefix('\\').filter(|rest| !rest.is_empty()).unwrap_or(name)
}

#[cfg(test)]
mod register_names {
    use super::*;

    /// Intuition: a format keeps its names' index, so a run finds them without hashing each
    /// anew. Pins that it is the index those names would get, so every name is found and a new
    /// one gets the next number, and that one which is not is refused: a search in a full or a
    /// foreign index would not end or find the wrong name.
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

    /// Intuition: `explain` lists the names a call creates. A byte that is no UTF-8 is read as
    /// U+FFFD, which prints as a broken box; a name shows it as TeX writes a character, `^^^^fffd`.
    /// Bug pinned: `explain '\\pause'` listed a bare replacement character.
    #[test]
    fn a_name_with_the_replacement_character_shows_it_escaped() {
        let mut interner = Interner::default();
        let plain = interner.intern("a\u{FFFD}");
        let active = interner.intern(&format!("{ACTIVE}\u{FFFD}"));
        assert_eq!(interner.cs(plain), "\\a^^^^fffd");
        assert_eq!(interner.cs(active), "^^^^fffd");
    }

    /// A register's name is formatted and interned once, then found by its key: the kind tells
    /// `\count5` from `\dimen5`, negative and huge numbers are keys like any, and a copy made
    /// before a register was named does not know it (keys are the copy's own). Whether a name is a
    /// register's is told by its text: bug pinned: one read from a cache was none, so the check of a
    /// package's key stopped every development build that loaded tikz.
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

    /// After `\x{}` on the first line: where a quiet mark stands, if any.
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

    /// After a control word TeX skips blanks, and the end of the line with them (tex.web § 347):
    /// a line that ends in one reads on at the next line's start. Without this a document whose
    /// lines are commands (`\Blinddocument` thirty times) had no place for a checkpoint in its body.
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
        // After a group's end the line's end is a space, after a control symbol too.
        assert_eq!(after("\\x{}\n\\y\n", 3), None);
        assert_eq!(after("\\x\\,\n\\y\n", 2), None);
    }

    #[test]
    fn a_line_end_that_adds_no_token_marks_the_next_line() {
        // expl3: the appended space is ignored.
        assert_eq!(mark_after("\\x{}\n\\y\n", true, 32), Some((2, 1)));
        // A comment, ignored characters, trailing spaces.
        assert_eq!(mark_after("\\x{}% c\n\\y\n", false, 13), Some((2, 1)));
        assert_eq!(mark_after("\\x{}   \n\\y\n", true, 32), Some((2, 1)));
        // No appended character at all.
        assert_eq!(mark_after("\\x{}\n\\y\n", false, -1), Some((2, 1)));
    }

    #[test]
    fn a_line_end_that_adds_a_token_marks_nothing() {
        // A space token in state M, text, a directive, a `^^` escape.
        assert_eq!(mark_after("\\x{}\n\\y\n", false, 13), None);
        assert_eq!(mark_after("\\x{}a\n\\y\n", true, 32), None);
        assert_eq!(mark_after("\\x{}%\\satex@x\n\\y\n", false, 13), None);
        assert_eq!(mark_after("\\x{}^^20\n\\y\n", true, 32), None);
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

    /// A stored name list numbers its names as interning them one by one
    /// does, a repeat keeping its first symbol, and new names go on after
    /// them: the kernel cache's interner is built in one table, not folded
    /// name by name.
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

    /// Intuition: two runs number their names alike up to the first one they number apart.
    /// Pins [`Interner::alike`], which carrying the scope rows over an edit asks instead of
    /// comparing every name's text: a copy shares its strings, a fresh table compares by text.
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
}

#[cfg(test)]
mod keyed_tests {
    use super::*;

    /// Intuition: a key names the symbol interning its name gives, in every copy of the
    /// table, also in copies that numbered other names since and in a table rebuilt from
    /// its names (where the keys are gone). Pins [`Interner::keyed`]: the per-character
    /// font and code reads now skip formatting their names, and a stale symbol after a
    /// checkpoint swapped the table would read another key's value.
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
        // An equal text elsewhere is another key for the same name.
        let other: &'static str = Box::leak(String::from("size").into_boxed_str());
        assert_eq!(a.keyed((KeyKind::FontField, StaticText(other), 1), None, name(1)), first);
        // A cell holds its name in copies that went on apart, each adding its own cells.
        let in_cell = a.keyed(key(3), Some((2, 3)), name(3));
        let mut d = a.clone();
        assert_eq!(d.keyed(key(4), Some((2, 4)), name(4)), d.lookup("font4.size").unwrap());
        assert_eq!(a.keyed(key(3), Some((2, 3)), name(3)), in_cell);
        assert_eq!(d.keyed(key(3), Some((2, 3)), name(3)), in_cell);
        assert!(a.lookup("font4.size").is_none());
        // A lookup by key adds no name.
        assert_eq!(a.lookup_keyed(key(9), None, "font9.size"), None);
        assert_eq!(a.lookup_keyed(key(1), None, "font1.size"), Some(first));
        assert_eq!(a.lookup_keyed(key(3), Some((2, 3)), "font3.size"), Some(in_cell));
        // The keys are a cache, not part of what the table is.
        let mut c = Interner::default();
        c.keyed(key(1), None, name(1));
        assert!(c == Interner::from_names::<String>(vec!["font1.size".into()]));
    }
}

#[cfg(test)]
mod text_since_tests {
    use super::{Catcode, CatcodeTable, Interner, LineState, Mouth, Tok};

    /// Intuition: reading a run of words at once is only a faster way to read its characters. Pins that
    /// [`Mouth::typed_run`], asked at every place it may be, gives the characters and the place that
    /// [`Mouth::next`] gives one by one: at `^^41`, comments, double and trailing spaces, tabs, marks to stop at,
    /// characters of any size and one whose category is not known.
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

    /// The text from a line and column to where the mouth stands, looked up by
    /// line start, agrees with a scan from the file's start for every place,
    /// columns past a line's end included. Pins the scan per call that made a
    /// file of definitions quadratic.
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

    /// Intuition: every saved start and every kept call compares whole tables, so the compare takes
    /// all entries at once, with no early end. Pins a table that differs in one entry only, at
    /// either end or between, taken for its equal: a path would go on with another's catcodes.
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

    /// Intuition: each character read is asked whether it stands for an unknown one, so most are
    /// told apart by their code's size. Pins a stand-in below that bound, read as a plain character.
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

    /// Intuition: a text is stored as one byte string, each place as a step from the last one.
    /// Pins that every token comes back with its own place, also where the column runs backwards,
    /// carries a tag or the file changes, and that no shorter or longer string passes for a text:
    /// a place read wrong would show in a finding only where a cache was served.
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

    /// Intuition: a cache numbers names and files in tables of its own, in the order the text
    /// meets them, so a run that numbers them otherwise reads the same text. A place that moved
    /// is read where it stands now.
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

    /// Intuition: the digest of a text a cache was recorded under is compared with the one here:
    /// it must not depend on how this run numbers names and files, must change with every name,
    /// character and place, and must not change where a project's own text only moved.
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

    /// Intuition: a macro's digest is kept once asked for, under the names the run gives its
    /// files. Pins that a digest under other names reads the text again: two equal texts, one
    /// digested before and one not, would differ (a build cut in two and the same build in one).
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
