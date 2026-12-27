//! Document text: positions, edits and a file's line index.

use serde_json::{Value as Json, json};

use crate::engine::tex::Span;

/// A place in a file: 1-based line, and 1-based column counted in characters,
/// as every [`Span`] counts them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord, Hash)]
pub struct Pos {
    pub line: u32,
    pub col: u32,
}

impl Pos {
    pub fn new(line: u32, col: u32) -> Pos {
        Pos { line, col }
    }

    pub fn of(span: Span) -> Pos {
        Pos::new(span.line, span.col)
    }
}

/// Replaces the text from `start` up to, not including, `end`. An insertion has `start == end`; a deletion has an empty `replacement`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Edit {
    pub path: String,
    pub start: Pos,
    pub end: Pos,
    pub replacement: String,
}

impl Edit {
    pub fn to_json(&self) -> Json {
        json!({
            "path": self.path,
            "start": { "line": self.start.line, "col": self.start.col },
            "end": { "line": self.end.line, "col": self.end.col },
            "replacement": self.replacement,
        })
    }

    pub fn from_json(value: &Json) -> Option<Edit> {
        let pos = |key: &str| {
            let at = value.get(key)?;
            Some(Pos::new(at.get("line")?.as_u64()? as u32, at.get("col")?.as_u64()? as u32))
        };
        Some(Edit {
            path: value.get("path")?.as_str()?.to_string(),
            start: pos("start")?,
            end: pos("end")?,
            replacement: value.get("replacement")?.as_str()?.to_string(),
        })
    }
}

/// A file's text with its line starts, for moving between [`Pos`]itions,
/// byte offsets and the UTF-16 columns editors count in.
pub struct Text {
    body: String,
    starts: Vec<usize>,
    /// The body as the engine reads it, recoded once per encoding, with each line's first character.
    chars: std::cell::RefCell<Option<Recoded>>,
    /// What was read of it since [`Text::take_read`].
    read: std::rc::Rc<Reads>,
}

/// The lines of a [`Text`] read, a bit each, or all of it: every way to its characters marks them, so what a
/// rule's answer hangs on is known without its saying so. A line's number is a place, its text is a read.
#[derive(Default)]
pub struct Reads {
    lines: std::cell::RefCell<Vec<u64>>,
    whole: std::cell::Cell<bool>,
    /// Whether the number of lines was asked for.
    count: std::cell::Cell<bool>,
}

impl Reads {
    /// `from..=to` were read.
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

/// What one input character is: one byte, or one UTF-8 character.
/// `Engine::encoding` picks it, and `crate::engine::source` holds the run's choice.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Encoding {
    /// Every byte is its own character, code 0..=255.
    Bytes,
    #[default]
    Utf8,
    /// UTF-8 characters by LuaTeX's rules.
    Lua,
    /// upTeX: a character is a kanji token, or its UTF-8 bytes where its `\kcatcode` is 15.
    Uptex,
    /// pTeX: the same for the characters of JIS X 0208, whose codes are EUC-JP. All others are bytes.
    Euc,
}

type Recoded = (Encoding, std::rc::Rc<[char]>, Vec<usize>);

/// One line's columns ([`Text::columns`]): a view into the recoded body, so
/// asking for a line costs no copy of it.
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
        starts.extend(body.match_indices('\n').map(|(i, _)| i + 1));
        Text { body, starts, chars: Default::default(), read: Default::default() }
    }

    pub fn line_count(&self) -> usize {
        self.read.count.set(true);
        self.starts.len()
    }

    pub fn body(&self) -> &str {
        self.read.whole.set(true);
        &self.body
    }

    /// What was read since the last call.
    pub fn take_read(&self) -> Reads {
        Reads {
            lines: self.read.lines.take().into(),
            whole: self.read.whole.take().into(),
            count: self.read.count.take().into(),
        }
    }

    /// Whether whoever read `reads` of this text reads the same in `other`. Asking reads nothing.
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

    /// The line without its end-of-line character.
    pub fn line(&self, line: u32) -> &str {
        self.line_range(line).map_or("", |(start, end)| &self.body[start..end])
    }

    /// The line as the engine reads it, one `char` per column: under an 8-bit engine, each byte
    /// ([`crate::engine::source`]). Index it by a [`Pos`]'s column, never by [`Self::line`]'s characters.
    pub fn columns(&self, line: u32) -> Columns {
        self.read.mark(line, line);
        let (chars, firsts) = self.recoded();
        let range = match line.checked_sub(1).and_then(|i| firsts.get(i as usize)) {
            Some(&first) => first..firsts.get(line as usize).map_or(chars.len(), |next| next - 1),
            None => 0..0,
        };
        Columns { chars, range }
    }

    /// The body recoded once per encoding, with each line's first character.
    fn recoded(&self) -> (std::rc::Rc<[char]>, std::cell::Ref<'_, [usize]>) {
        let encoding = crate::engine::source::encoding();
        if self.chars.borrow().as_ref().is_none_or(|c| c.0 != encoding) {
            let chars: std::rc::Rc<[char]> = crate::engine::source::recode(&self.body).chars().collect();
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
        match crate::engine::source::columns(line).cmp(&skip) {
            std::cmp::Ordering::Less => None,
            std::cmp::Ordering::Equal => Some(end),
            std::cmp::Ordering::Greater => Some(start + crate::engine::source::byte_of_col(line, pos.col)),
        }
    }

    /// The characters the engine reads, shared, and the index of `pos` in them, as
    /// [`crate::engine::source::recode`] reads the body from `pos` on. Whoever reads on marks the lines it reads.
    pub fn chars_at(&self, pos: Pos) -> Option<(std::rc::Rc<[char]>, usize, std::rc::Rc<Reads>)> {
        let (start, offset) = (*self.starts.get(pos.line.checked_sub(1)? as usize)?, self.offset(pos)?);
        let encoding = crate::engine::source::encoding();
        let bytes = encoding == Encoding::Bytes;
        let (chars, firsts) = self.recoded();
        let into = &self.body[start..offset];
        let at = firsts[pos.line as usize - 1] + if bytes { into.len() } else { into.chars().count() };
        Some((chars, at, self.read.clone()))
    }

    pub fn pos(&self, offset: usize) -> Pos {
        let index = self.starts.partition_point(|start| *start <= offset).max(1) - 1;
        let start = self.starts[index];
        self.read.mark(index as u32 + 1, index as u32 + 1);
        let col = crate::engine::source::col_of_byte(&self.body[start..], offset - start);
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

    /// The position as the Language Server Protocol counts it: 0-based line,
    /// and the column in UTF-16 code units.
    pub fn utf16(&self, pos: Pos) -> Option<(u32, u32)> {
        let (start, _) = self.line_range(pos.line)?;
        let offset = self.offset(pos)?;
        Some((pos.line - 1, self.body[start..offset].encode_utf16().count() as u32))
    }

    /// The column of `pos` (1-based) in code points, as editors, GitHub and SARIF's `unicodeCodePoints`
    /// count it. Under an 8-bit engine a satex column counts bytes.
    pub fn code_point_col(&self, pos: Pos) -> Option<u32> {
        let (start, _) = self.line_range(pos.line)?;
        Some(self.body[start..self.offset(pos)?].chars().count() as u32 + 1)
    }

    /// The satex column of an LSP column (UTF-16 code units) on `line`.
    pub fn from_utf16(&self, line: u32, utf16: u32) -> u32 {
        let text = self.line(line);
        let mut units = 0u32;
        for (at, c) in text.char_indices() {
            if units >= utf16 {
                return crate::engine::source::col_of_byte(text, at);
            }
            units += c.len_utf16() as u32;
        }
        crate::engine::source::col_of_byte(text, text.len())
    }
}

#[cfg(test)]
mod tests {
    use super::{Pos, Text};

    /// Bug: a rule that looked at one line ran again for an edit of any other.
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

    /// `columns` is a view into the body recoded once: each line, including empty ones and a last
    /// one without its newline, reads as the line itself. Pins the per-call copy that made lints quadratic in line length.
    #[test]
    fn columns_view_each_line() {
        let text = Text::new("a\\relax b\n\nü x\nlast".to_string());
        for line in 1..=5 {
            let want: Vec<char> = crate::engine::source::recode(text.line(line)).chars().collect();
            assert_eq!(&*text.columns(line), want.as_slice(), "line {line}");
        }
    }
}
