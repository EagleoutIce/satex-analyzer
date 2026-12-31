//! Document text: positions, edits and a file's line index.

use serde_json::{Value as Json, json};

use crate::engine::tex::Span;

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord, Hash)]
pub struct Pos {
    pub line: u32,
    pub col: u32,
}

impl Pos {
    pub fn new(line: u32, col: u32) -> Pos {
        Pos { line, col }
    }

    /// The place right of `s`, which is written from here on this line: the one way to move a position over text.
    pub fn past(self, s: &str) -> Pos {
        Pos::new(self.line, self.col + crate::engine::source::columns(s) as u32)
    }

    pub fn of(span: Span) -> Pos {
        Pos::new(span.line, span.col)
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Edit {
    pub path: String,
    pub start: Pos,
    pub end: Pos,
    pub replacement: String,
    /// The text from `start` to `end` the edit was made for.
    pub was: Option<String>,
}

impl Edit {
    /// Whether `text` still holds what the edit was made for.
    pub fn fits(&self, text: &Text) -> bool {
        self.was.as_deref().is_none_or(|was| text.slice(self.start, self.end) == Some(was))
    }

    pub fn to_json(&self) -> Json {
        json!({
            "path": self.path,
            "start": { "line": self.start.line, "col": self.start.col },
            "end": { "line": self.end.line, "col": self.end.col },
            "replacement": self.replacement,
            "was": self.was,
        })
    }

    pub fn from_json(value: &Json) -> Option<Edit> {
        let pos = |key: &str| {
            let at = value.get(key)?;
            Some(Pos::new(at.get("line")?.as_u64()? as u32, at.get("col")?.as_u64()? as u32))
        };
        Some(Edit {
            was: value.get("was").and_then(Json::as_str).map(str::to_string),
            path: value.get("path")?.as_str()?.to_string(),
            start: pos("start")?,
            end: pos("end")?,
            replacement: value.get("replacement")?.as_str()?.to_string(),
        })
    }
}

pub struct Text {
    body: String,
    starts: Vec<usize>,
    chars: std::cell::RefCell<Option<Recoded>>,
    read: std::rc::Rc<Reads>,
    /// Decoded from a file that is no UTF-8, one `char` per byte: a column counts `char`s.
    eight: bool,
}

/// The lines of a [`Text`] that were read, so that what a rule's answer hangs on is known.
#[derive(Default)]
pub struct Reads {
    lines: std::cell::RefCell<Vec<u64>>,
    whole: std::cell::Cell<bool>,
    count: std::cell::Cell<bool>,
}

impl Reads {
    pub fn mark(&self, from: u32, to: u32) {
        let mut lines = self.lines.borrow_mut();
        for line in from..=to {
            let (word, bit) = (line as usize / 64, 1 << (line % 64));
            if lines.len() <= word {
                lines.resize(word + 1, 0);
            }
            lines[word] |= bit;
        }
    }

    pub fn any(&self) -> bool {
        self.whole.get() || self.count.get() || !self.lines.borrow().is_empty()
    }

    fn lines(&self) -> Vec<u32> {
        let lines = self.lines.borrow();
        let bits = lines
            .iter()
            .zip(0..)
            .flat_map(|(w, at)| (0..64).filter(move |b| w >> b & 1 == 1).map(move |b| at * 64 + b));
        bits.collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Encoding {
    Bytes,
    #[default]
    Utf8,
    Lua,
    Uptex,
    Euc,
}

type Recoded = (Encoding, std::rc::Rc<[char]>, Vec<usize>);

pub struct Columns {
    chars: std::rc::Rc<[char]>,
    range: std::ops::Range<usize>,
}

impl std::ops::Deref for Columns {
    type Target = [char];
    fn deref(&self) -> &[char] {
        &self.chars[self.range.clone()]
    }
}

impl Text {
    pub fn new(body: String) -> Text {
        let mut starts = vec![0];
        starts.extend(crate::engine::source::unix_ends(&body).match_indices('\n').map(|(i, _)| i + 1));
        Text { body, starts, chars: Default::default(), read: Default::default(), eight: false }
    }

    /// The text of a file, `eight` if its bytes were no UTF-8.
    pub fn decoded(body: String, eight: bool) -> Text {
        Text { eight, ..Text::new(body) }
    }

    fn byte_wise(&self) -> bool {
        self.eight && crate::engine::source::encoding() != Encoding::Euc
    }

    fn col_of_byte(&self, line: &str, byte: usize) -> u32 {
        match self.byte_wise() {
            true => line[..byte].chars().count() as u32 + 1,
            false => crate::engine::source::col_of_byte(line, byte),
        }
    }

    pub fn line_count(&self) -> usize {
        self.read.count.set(true);
        self.starts.len()
    }

    pub fn body(&self) -> &str {
        self.read.whole.set(true);
        &self.body
    }

    pub fn take_read(&self) -> Reads {
        Reads {
            lines: self.read.lines.take().into(),
            whole: self.read.whole.take().into(),
            count: self.read.count.take().into(),
        }
    }

    pub fn reads_alike(&self, other: &Text, reads: &Reads) -> bool {
        if self.body == other.body {
            return true;
        }
        fn line(t: &Text, n: u32) -> Option<&str> {
            t.range_of(n).map(|(start, end)| &t.body[start..end])
        }
        !reads.whole.get()
            && (!reads.count.get() || self.starts.len() == other.starts.len())
            && reads.lines().into_iter().all(|n| line(self, n) == line(other, n))
    }

    fn line_range(&self, line: u32) -> Option<(usize, usize)> {
        self.read.mark(line, line);
        self.range_of(line)
    }

    fn range_of(&self, line: u32) -> Option<(usize, usize)> {
        let index = line.checked_sub(1)? as usize;
        let start = *self.starts.get(index)?;
        let end = self.starts.get(index + 1).map_or(self.body.len(), |next| next - 1);
        Some((start, end))
    }

    pub fn line(&self, line: u32) -> &str {
        self.line_range(line).map_or("", |(start, end)| &self.body[start..end])
    }

    /// The line as the engine reads it: under an 8-bit engine one `char` per byte. Index it by a
    /// [`Pos`]'s column, never by [`Self::line`]'s characters.
    pub fn columns(&self, line: u32) -> Columns {
        self.read.mark(line, line);
        let (chars, firsts) = self.recoded();
        let range = match line.checked_sub(1).and_then(|i| firsts.get(i as usize)) {
            Some(&first) => first..firsts.get(line as usize).map_or(chars.len(), |next| next - 1),
            None => 0..0,
        };
        Columns { chars, range }
    }

    fn recoded(&self) -> (std::rc::Rc<[char]>, std::cell::Ref<'_, [usize]>) {
        let encoding = crate::engine::source::encoding();
        if self.chars.borrow().as_ref().is_none_or(|c| c.0 != encoding) {
            let text = match self.byte_wise() {
                true => std::borrow::Cow::Borrowed(self.body.as_str()),
                false => crate::engine::source::recode(&self.body),
            };
            let chars: std::rc::Rc<[char]> = crate::engine::source::unix_ends(&text).chars().collect();
            let mut firsts = vec![0];
            firsts.extend(chars.iter().enumerate().filter(|c| *c.1 == '\n').map(|(i, _)| i + 1));
            *self.chars.borrow_mut() = Some((encoding, chars, firsts));
        }
        let cache = self.chars.borrow();
        let chars = cache.as_ref().expect("recoded above").1.clone();
        (chars, std::cell::Ref::map(cache, |c| c.as_ref().expect("recoded above").2.as_slice()))
    }

    /// The byte offset of a position. One column past the last character is the line's end, and a
    /// position on the line after the last is the file's end. Columns count what the engine reads:
    /// bytes under an 8-bit engine ([`crate::engine::source`]).
    pub fn offset(&self, pos: Pos) -> Option<usize> {
        let (start, end) = self.line_range(pos.line)?;
        let skip = pos.col.checked_sub(1)? as usize;
        let line = &self.body[start..end];
        let columns = match self.byte_wise() {
            true => line.chars().count(),
            false => crate::engine::source::columns(line),
        };
        let byte = || match self.byte_wise() {
            true => line.char_indices().nth(skip).map_or(line.len(), |c| c.0),
            false => crate::engine::source::byte_of_col(line, pos.col),
        };
        match columns.cmp(&skip) {
            std::cmp::Ordering::Less => None,
            std::cmp::Ordering::Equal => Some(end),
            std::cmp::Ordering::Greater => Some(start + byte()),
        }
    }

    pub fn chars_at(&self, pos: Pos) -> Option<(std::rc::Rc<[char]>, usize, std::rc::Rc<Reads>)> {
        let (start, offset) = (*self.starts.get(pos.line.checked_sub(1)? as usize)?, self.offset(pos)?);
        let encoding = crate::engine::source::encoding();
        let bytes = encoding == Encoding::Bytes && !self.eight;
        let (chars, firsts) = self.recoded();
        let into = &self.body[start..offset];
        let at = firsts[pos.line as usize - 1] + if bytes { into.len() } else { into.chars().count() };
        Some((chars, at, self.read.clone()))
    }

    pub fn pos(&self, offset: usize) -> Pos {
        let index = self.starts.partition_point(|start| *start <= offset).max(1) - 1;
        let start = self.starts[index];
        self.read.mark(index as u32 + 1, index as u32 + 1);
        let col = self.col_of_byte(&self.body[start..], offset - start);
        Pos::new(index as u32 + 1, col)
    }

    pub fn end(&self) -> Pos {
        self.read.count.set(true);
        self.pos(self.body.len())
    }

    pub fn slice(&self, start: Pos, end: Pos) -> Option<&str> {
        let (a, b) = (self.offset(start)?, self.offset(end)?);
        (a <= b).then(|| {
            self.read.mark(start.line, end.line);
            &self.body[a..b]
        })
    }

    pub fn utf16(&self, pos: Pos) -> Option<(u32, u32)> {
        let (start, _) = self.line_range(pos.line)?;
        let offset = self.offset(pos)?;
        Some((pos.line - 1, self.body[start..offset].encode_utf16().count() as u32))
    }

    pub fn code_point_col(&self, pos: Pos) -> Option<u32> {
        let (start, _) = self.line_range(pos.line)?;
        Some(self.body[start..self.offset(pos)?].chars().count() as u32 + 1)
    }

    pub fn from_utf16(&self, line: u32, utf16: u32) -> u32 {
        let text = self.line(line);
        let mut units = 0u32;
        for (at, c) in text.char_indices() {
            if units >= utf16 {
                return self.col_of_byte(text, at);
            }
            units += c.len_utf16() as u32;
        }
        self.col_of_byte(text, text.len())
    }
}

#[cfg(test)]
mod tests {
    use super::{Pos, Text};

    /// A rule that looked at one line must not run again for an edit of another.
    #[test]
    fn a_text_knows_what_was_read_of_it() {
        let text = Text::new("a\nb\nc\nd".to_string());
        let alike = |other: &str, read: &dyn Fn(&Text)| {
            read(&text);
            text.reads_alike(&Text::new(other.to_string()), &text.take_read())
        };
        assert!(alike("x\ny\nz", &|_| ()), "nothing read");
        type Row<'a> = (&'a str, &'a dyn Fn(&Text), [bool; 3]);
        let rows: [Row; 6] = [
            ("a line", &|t| assert_eq!(t.line(2), "b"), [true, false, true]),
            ("a line that is not there", &|t| assert_eq!(t.line(5), ""), [true, true, false]),
            ("how many lines", &|t| assert_eq!(t.line_count(), 4), [true, true, false]),
            ("a place", &|t| assert_eq!(t.offset(Pos::new(2, 2)), Some(3)), [true, false, true]),
            (
                "a stretch",
                &|t| assert_eq!(t.slice(Pos::new(1, 1), Pos::new(3, 2)), Some("a\nb\nc")),
                [false, false, true],
            ),
            ("all of it", &|t| assert_eq!(t.body().len(), 7), [false; 3]),
        ];
        for (what, read, want) in rows {
            let got = ["a\nb\nX\nd", "a\nX\nc\nd", "a\nb\nc\nd\ne"].map(|other| alike(other, read));
            assert_eq!(got, want, "{what}: an edit of line 3, of line 2, a fifth line");
        }
    }

    /// A copy per call made lints quadratic in line length.
    #[test]
    fn columns_view_each_line() {
        let text = Text::new("a\\relax b\n\nü x\nlast".to_string());
        for line in 1..=5 {
            let want: Vec<char> = crate::engine::source::recode(text.line(line)).chars().collect();
            assert_eq!(&*text.columns(line), want.as_slice(), "line {line}");
        }
    }
}
