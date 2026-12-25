//! The document as the reader sees it: the characters the run typeset, each
//! mapped to its byte offset and source position.
//!
//! Rules search `chars()` with string methods and map matches back with
//! [`View::at`]. They never read the interpreter. [`View::is_word_prose`]
//! decides whether a prose rule may report a character, [`View::is_text`]
//! whether a neighbour reads as prose, [`View::prose_at`] the same for a
//! source position and [`Rewrite`] says what belongs there instead.
//! Formula rules ask [`View::is_formula`], font rules [`View::is_prose`].

use crate::fixed::HashMap;
use std::cell::OnceCell;

use crate::analysis::facts::{FontState, Spot};
use crate::analysis::machine::Analysis;
use crate::engine::mode::Modes;
use crate::engine::tex::{FileId, Span};
use crate::linter::Severity;
use crate::linter::fix::{Applicability, Edit, Pos, Sources};
use crate::linter::kept::Once;
use crate::queries::query::{Ligatures, Set};

/// The punctuation the typographic rules follow, as chktex lists it.
pub const PUNCTUATION: &str = ".,;:!?";

/// [`crate::analysis::facts::Text`] with a byte offset per character.
pub struct View<'a> {
    text: &'a crate::analysis::facts::Text,
    states: &'a [FontState],
    /// Its characters as one string, and where each begins.
    set: String,
    offsets: Vec<u32>,
    /// The characters that begin a line of their own ([`crate::analysis::facts::Text::line_starts`]), ascending.
    lines: Vec<u32>,
    /// One per character: whether it is program text. Empty when none is.
    code: Vec<bool>,
    /// The source positions [`View::code_at`] holds for.
    code_at: crate::linter::verbatim::Bodies,
    /// The source positions [`View::lost_at`] holds for.
    lost_at: crate::linter::verbatim::Bodies,
    /// The source positions the run read verbatim.
    verbatim_at: crate::linter::verbatim::Bodies,
    /// One per file: whether the author wrote it.
    document: Vec<bool>,
    /// `\ttdefault`: code shown as text is set in it.
    mono: Option<String>,
    /// The name and mode of each command site of the document. Built on first use.
    sites: OnceCell<HashMap<Span, (Modes, Vec<crate::engine::tex::Sym>)>>,
    interner: &'a crate::engine::tex::Interner,
    expansions: &'a crate::fixed::Chunked<crate::analysis::facts::Expansion>,
    /// The first character the run set at each source position. Built on first use.
    at_span: OnceCell<HashMap<Span, usize>>,
    analysis: &'a Analysis,
    /// What each font state of the run makes of its slots. Built on first use.
    glyphs: Once<crate::queries::query::Glyphs<'a>>,
    ligatures: std::cell::RefCell<Ligatures<'a>>,
    sources: &'a Sources,
    /// What it was built of.
    pub(super) basis: std::rc::Rc<super::kept::Basis>,
}

impl<'a> View<'a> {
    /// The characters a *document* set. Packages, classes and literate sources
    /// are code, so their view is empty and prose rules stay silent.
    pub fn of(analysis: &'a Analysis, sources: &'a Sources) -> View<'a> {
        let (view, basis) = sources.basis(|| View::build(analysis, sources));
        View { basis, ..view }
    }

    fn build(analysis: &'a Analysis, sources: &'a Sources) -> View<'a> {
        thread_local! {
            /// One per thread, never freed.
            static NOTHING: &'static crate::analysis::facts::Text = Box::leak(Box::default());
        }
        let prose = !matches!(
            analysis.settings.profile,
            Some(
                crate::project::config::Profile::Package
                    | crate::project::config::Profile::Class
                    | crate::project::config::Profile::Literate
            )
        );
        let text = match prose {
            true => &analysis.facts.text,
            false => NOTHING.with(|t| *t),
        };
        let set: String = text.chars.chars().collect();
        let offsets = set.char_indices().map(|(at, _)| at as u32).collect();
        let document: Vec<bool> = (0..analysis.files.len()).map(|f| analysis.project_file(f as FileId)).collect();
        let [verbatim_at, code_at, lost_at] = crate::linter::verbatim::code(analysis, sources);
        View {
            text,
            states: &analysis.font_states,
            set,
            offsets,
            lines: text.line_starts(),
            code: code_of(text, &document, &code_at),
            code_at,
            lost_at,
            verbatim_at,
            document,
            mono: crate::analysis::machine::macro_text(analysis, "ttdefault"),
            sites: OnceCell::new(),
            interner: &analysis.interner,
            expansions: &analysis.facts.expansions,
            at_span: OnceCell::new(),
            analysis,
            glyphs: Once::default(),
            ligatures: Ligatures::of(analysis).into(),
            sources,
            basis: Default::default(),
        }
    }

    /// Everything the document set, in order.
    pub fn chars(&self) -> &str {
        &self.set
    }

    pub fn len(&self) -> usize {
        self.text.at.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.at.is_empty()
    }

    /// The character the run set at a source position.
    pub fn at_span(&self, span: Span) -> Option<usize> {
        let map = self.at_span.get_or_init(|| {
            let mut out: HashMap<Span, usize> = HashMap::with_capacity_and_hasher(self.len(), Default::default());
            for i in 0..self.len() {
                if let Some(span) = self.span(i) {
                    out.entry(span).or_insert(i);
                }
            }
            out
        });
        map.get(&span).copied()
    }

    /// The character index a byte offset into [`View::chars`] falls in.
    pub fn at(&self, byte: usize) -> usize {
        self.offsets.partition_point(|start| (*start as usize) < byte)
    }

    /// The byte offset a character index starts at.
    pub fn byte(&self, index: usize) -> usize {
        self.offsets.get(index).map_or(self.set.len(), |at| *at as usize)
    }

    pub fn spot(&self, index: usize) -> Option<&'a Spot> {
        self.text.at.get(index)
    }

    pub fn span(&self, index: usize) -> Option<Span> {
        self.spot(index).map(|spot| spot.span)
    }

    /// The font the character was set in (fntguide § 2). `None` when unknown.
    pub fn font(&self, index: usize) -> Option<&'a FontState> {
        let state = self.spot(index)?.font_state;
        self.states.get(usize::from(state)).filter(|_| state != 0)
    }

    /// Whether every run sets this character, not only one path through an undecided conditional.
    pub fn certain(&self, index: usize) -> bool {
        self.spot(index).is_some_and(|spot| spot.certain)
    }

    /// Whether the character is program text: read verbatim, or left by an undefined command or environment.
    pub fn code(&self, index: usize) -> bool {
        self.code.get(index).copied().unwrap_or(false)
    }

    /// [`View::code`] for a source position, which need not have set anything.
    pub fn code_at(&self, span: Span) -> bool {
        self.code_at.holds(span.file, span.line, span.col)
    }

    /// Whether an undefined command or environment was to read what stands at a source position: an error there may
    /// follow from it.
    pub fn lost_at(&self, span: Span) -> bool {
        self.lost_at.holds(span.file, span.line, span.col)
    }

    pub fn modes(&self, index: usize) -> Modes {
        self.spot(index).map_or(Modes::NONE, |spot| spot.modes)
    }

    pub fn math(&self, index: usize) -> bool {
        self.modes(index).meets(Modes::ANY_MATH)
    }

    /// The math family of the character's `\mathcode`. Family 1 holds the italic letters.
    pub fn family(&self, index: usize) -> Option<u16> {
        let at = self.text.math.binary_search_by_key(&(index as u32), |m| m.0).ok()?;
        Some((self.text.math[at].1 >> 8) & 0xf)
    }

    /// Whether the run placed the character in a known text mode.
    pub fn text_mode(&self, index: usize) -> bool {
        let modes = self.modes(index);
        modes.is_known() && !modes.is_empty() && !modes.meets(Modes::ANY_MATH)
    }

    /// Whether the author wrote the file, not a package.
    pub fn document(&self, file: FileId) -> bool {
        self.document.get(file as usize).copied().unwrap_or(false)
    }

    /// Whether the document set the character.
    pub fn is_ours(&self, index: usize) -> bool {
        self.span(index).is_some_and(|span| self.document(span.file))
    }

    /// What a font-measuring rule (italic correction, accent) may report: ours, certain, not code.
    /// Characters only an undecided path sets may be code the analysis lost, so they are excluded.
    pub fn is_prose(&self, index: usize) -> bool {
        self.is_ours(index) && self.certain(index) && !self.code(index)
    }

    /// Whether the character is set in the typewriter family (`\texttt`, `\url`, listings).
    pub fn typewriter(&self, index: usize) -> bool {
        self.mono.as_deref().is_some_and(|mono| self.font(index).is_some_and(|f| &*f.family == mono))
    }

    /// Whether the character reads as prose, whoever set it: not math, code or typewriter.
    /// A formula or key beside a trigger is no word.
    pub fn is_text(&self, index: usize) -> bool {
        !self.math(index) && !self.code(index) && !self.typewriter(index)
    }

    /// The characters a prose rule may report: [`View::is_prose`] and [`View::is_text`].
    pub fn is_word_prose(&self, index: usize) -> bool {
        self.is_prose(index) && self.is_text(index)
    }

    /// The characters a math-reading rule may report.
    pub fn is_formula(&self, index: usize) -> bool {
        self.is_prose(index) && self.math(index)
    }

    /// Prose or formula, for rules reading both (three periods, `640x480`).
    pub fn is_prose_or_formula(&self, index: usize) -> bool {
        self.is_word_prose(index) || self.is_formula(index)
    }

    /// The character at `index` when it [`View::is_text`].
    pub fn text_char(&self, index: usize) -> Option<char> {
        self.char_at(index).filter(|_| self.is_text(index))
    }

    /// Whether the run set `span` in an alignment cell (`\\halign`, `tabular`), between its begin and end marks.
    pub fn in_alignment(&self, span: Span) -> bool {
        use crate::analysis::facts::Align;
        // A call's own characters may carry no place (`\\ref`'s number): use the next character set on its line.
        const NEAR_COLUMNS: u32 = 200; // bounds the lookups one line costs
        let near = || {
            let mut columns = span.col..span.col.saturating_add(NEAR_COLUMNS);
            columns.find_map(|c| self.at_span(Span::new(span.file, span.line, c)))
        };
        let Some(at) = self.at_span(span).or_else(near) else { return false };
        let mut depth = 0i32;
        for (_, mark) in self.text.align.iter().take_while(|(before, _)| *before as usize <= at) {
            match mark {
                Align::Begin => depth += 1,
                Align::End => depth -= 1,
                _ => {}
            }
        }
        depth > 0
    }

    /// Whether the document wrote prose at a source position: no code, and text if set, else not math by the command's mode.
    pub fn prose_at(&self, span: Span) -> bool {
        if !self.document(span.file) || self.code_at(span) {
            return false;
        }
        if let Some(i) = self.at_span(span) {
            return self.is_text(i);
        }
        !self.site(span).is_some_and(|(m, _)| m.is_known() && m.meets(Modes::ANY_MATH))
    }

    /// The commands the run read at a source position of the document.
    pub fn commands_at(&self, span: Span) -> &[crate::engine::tex::Sym] {
        self.site(span).map_or(&[], |(_, names)| names)
    }

    /// The mode and names of the first command at a source position. Tokens from templates or packages share positions.
    fn site(&self, span: Span) -> Option<&(Modes, Vec<crate::engine::tex::Sym>)> {
        let sites = self.sites.get_or_init(|| {
            let mut out: HashMap<Span, (Modes, Vec<_>)> = HashMap::default();
            for e in self.expansions.iter().filter(|e| self.document(e.span.file)) {
                out.entry(e.span).or_insert((e.mode, Vec::new())).1.push(e.name);
            }
            out
        });
        sites.get(&span)
    }

    /// Whether the run read `at` as a catcode lexer does: no verbatim text, and no command of another name there
    /// (`\p@` seen as `\p` under `\makeatletter`, `\seq_new:N` under `\ExplSyntaxOn`). `name` is the lexer's control sequence.
    pub fn read_as_lexed(&self, file: FileId, at: Pos, name: Option<&str>) -> bool {
        let span = Span::new(file, at.line, at.col);
        match (name, self.site(span)) {
            (Some(n), Some((_, names))) => names.iter().any(|s| self.interner.name(*s) == n),
            _ => !self.verbatim_at.holds(file, at.line, at.col),
        }
    }

    /// Every character the document set, in order.
    pub fn ours(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        (0..self.len()).filter(|i| self.is_ours(*i))
    }

    /// Every character `wanted` holds for, in order, with its index.  A rule about a few
    /// characters looks for them first and asks the view about those alone.
    pub fn find(&self, wanted: impl Fn(char) -> bool) -> impl Iterator<Item = (usize, char)> {
        self.chars().chars().enumerate().filter(move |(_, c)| wanted(*c))
    }

    /// [`crate::analysis::facts::Text::runs`]: a rule about fonts judges a run, not a character.
    pub fn runs(&self) -> impl Iterator<Item = crate::analysis::facts::Run> {
        self.text.runs()
    }

    /// Whether TeX set this character straight after the one before, so a
    /// ligature between the two is the one the reader gets.
    pub fn joined(&self, index: usize) -> bool {
        self.spot(index).is_some_and(|spot| !spot.broken)
    }

    /// Whether the font joins the character with the one before or after it into another
    /// (tex.web § 1035): `,,` is `„` in T1, `` !` `` is `¡`.
    pub fn in_ligature(&self, index: usize) -> bool {
        // the fonts met before are not read again
        crate::util::seen::note(crate::util::seen::OPEN);
        let mut fonts = self.ligatures.borrow_mut();
        let mut pair = |a: usize, b: usize| {
            let (Some(x), Some(y)) = (self.char_at(a), self.char_at(b).filter(|_| self.joined(b))) else {
                return false;
            };
            let font = self.font(b).filter(|f| self.font(a) == Some(f)).map(|f| f.font);
            font.is_some_and(|f| matches!(fonts.set(f, Some((&x.to_string(), x as u32)), y), Set::Joins(..)))
        };
        index.checked_sub(1).is_some_and(|before| pair(before, index)) || pair(index, index + 1)
    }

    /// Whether the character follows the one before it on the page: no box ([`crate::analysis::facts::Spot::apart`])
    /// and no line end between them.
    pub fn beside(&self, index: usize) -> bool {
        self.spot(index).is_some_and(|spot| !spot.apart) && !self.starts_line(index)
    }

    /// Whether a paragraph, a table cell or a forced line break ended right before the character.
    pub fn starts_line(&self, index: usize) -> bool {
        index == 0 || self.lines.binary_search(&(index as u32)).is_ok()
    }

    /// The character `before` places in front of `index` on its line, 1 the nearest.
    pub fn left(&self, index: usize, before: usize) -> Option<char> {
        (0..before).all(|k| index > k && !self.starts_line(index - k)).then(|| self.char_at(index - before)).flatten()
    }

    /// The character at `index` when it stands on the line of the one before it.
    pub fn right(&self, index: usize) -> Option<char> {
        self.char_at(index).filter(|_| !self.starts_line(index))
    }

    pub fn char_at(&self, index: usize) -> Option<char> {
        self.text.chars.get(index)
    }

    /// The characters `range` covers.
    pub fn slice(&self, range: std::ops::Range<usize>) -> &str {
        &self.set[self.byte(range.start)..self.byte(range.end)]
    }

    /// How far a run of `c` reaches from `index`, over characters TeX joined to the one before.
    pub fn run_of(&self, index: usize, c: char) -> usize {
        let mut end = index;
        while self.char_at(end) == Some(c) && (end == index || self.joined(end)) {
            end += 1;
        }
        end
    }

    /// The character before `index` on its line that is not a space, with its index.
    pub fn before(&self, index: usize) -> Option<(usize, char)> {
        let line = (0..index).rev().take_while(|i| !self.starts_line(i + 1));
        line.filter_map(|i| Some((i, self.char_at(i)?))).find(|(_, c)| *c != ' ')
    }

    /// The character at or after `index` that is not a space, on the line of the one before it, with its index.
    pub fn after(&self, index: usize) -> Option<(usize, char)> {
        let line = (index..self.len()).take_while(|i| !self.starts_line(*i));
        line.filter_map(|i| Some((i, self.char_at(i)?))).find(|(_, c)| *c != ' ')
    }

    /// The characters of the word ending right before `index`.
    pub fn word_range_before(&self, index: usize) -> std::ops::Range<usize> {
        let mut start = index;
        while self.left(start, 1).is_some_and(char::is_alphanumeric) {
            start -= 1;
        }
        start..index
    }

    /// The characters of the word starting at `index`.
    pub fn word_range_after(&self, index: usize) -> std::ops::Range<usize> {
        let mut end = index;
        while self.char_at(end).is_some_and(char::is_alphanumeric) && (end == index || !self.starts_line(end)) {
            end += 1;
        }
        index..end
    }

    /// The word ending right before `index`.
    pub fn word_before(&self, index: usize) -> &str {
        self.slice(self.word_range_before(index))
    }

    /// The word starting at `index`.
    pub fn word_after(&self, index: usize) -> &str {
        self.slice(self.word_range_after(index))
    }

    /// The characters of `range` as the reader sees them: each slot of an 8-bit font read through the encoding the
    /// run loaded for it (T1 slot 255 is `ß`, not Latin-1 `ÿ`). For messages; matching works on [`View::chars`].
    pub fn shown(&self, range: std::ops::Range<usize>) -> String {
        let glyphs = self.glyphs.get_or_init(self.sources, || crate::queries::query::Glyphs::of(self.analysis));
        range
            .filter_map(|i| {
                let (state, c) = (self.spot(i)?.font_state, self.char_at(i)?);
                let c = glyphs.char(state, c);
                // a letter `\accent` built (OT1's `ü`) reads as the one letter it shows
                let accents = &self.text.accents;
                let accent = accents.binary_search_by_key(&(i as u32), |a| a.0).ok().map(|k| accents[k].1);
                Some(accent.and_then(|a| glyphs.accented(state, a, &c.to_string())).unwrap_or(c.to_string()))
            })
            .collect()
    }

    /// Whether the character reaches the page: not set into a box that was measured and never placed.
    pub fn on_page(&self, index: usize) -> bool {
        let within = |ranges: &[(u32, u32)]| ranges.iter().any(|r| (r.0 as usize..r.1 as usize).contains(&index));
        within(&self.text.placed) || !(within(&self.text.dropped) || within(&self.text.boxed))
    }

    /// The document's space tokens an argument scan skipped ([`crate::analysis::facts::Text::eaten`]), each with
    /// the first character set after it.
    pub fn eaten(&self) -> HashMap<Span, usize> {
        self.text.eaten.iter().map(|&(i, at)| (at, i as usize)).collect()
    }

    /// Whether `range` stands as those very characters in one line of one
    /// source file, so an edit over it says what the reader wrote.
    pub fn literal(&self, range: std::ops::Range<usize>) -> Option<(Span, Span)> {
        let (first, last) = (self.spot(range.start)?, self.spot(range.end.checked_sub(1)?)?);
        let contiguous = (range.start + 1..range.end).all(|i| self.joined(i));
        let same_line = (first.span.file, first.span.line) == (last.span.file, last.span.line);
        let width = last.span.col.checked_sub(first.span.col)? as usize == range.len() - 1;
        (contiguous && same_line && width).then_some((first.span, last.span))
    }
}

/// Which of `text`'s characters are [`View::code`]. Empty when none is.
fn code_of(
    text: &crate::analysis::facts::Text,
    document: &[bool],
    bodies: &crate::linter::verbatim::Bodies,
) -> Vec<bool> {
    if text.at.is_empty() || bodies.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<bool> =
        text.at.iter().map(|spot| bodies.holds(spot.span.file, spot.span.line, spot.span.col)).collect();
    // An active character in a verbatim body (`\verb`'s `-`) comes from the kernel: code if the document's neighbours are.
    let ours = |i: usize| document.get(text.at[i].span.file as usize).copied().unwrap_or(false);
    let mut i = 0;
    while i < out.len() {
        if ours(i) {
            i += 1;
            continue;
        }
        let end = (i..out.len()).find(|&k| ours(k)).unwrap_or(out.len());
        if i > 0 && out[i - 1] && out.get(end).copied().unwrap_or(false) {
            out[i..end].fill(true);
        }
        i = end;
    }
    out
}

/// An edit replacing the source `range`, when it stands there literally and the file may change.
pub fn replace(
    edits: &crate::linter::fix::Edits,
    view: &View,
    range: std::ops::Range<usize>,
    with: &str,
) -> Option<Vec<Edit>> {
    let (first, last) = view.literal(range.clone())?;
    let (path, _) = edits.text(first.file)?;
    let start = Pos::new(first.line, first.col);
    let end = Pos::new(last.line, last.col + 1);
    let replacement = delimited(with, view.char_at(range.end), view.math(range.start));
    Some(vec![Edit { path, start, end, replacement }])
}

/// A control word swallows the space after it and reads on into a letter, so one that ends the
/// replacement needs `{}` before either (tex.web § 354). In math a space sets nothing: one ends the name.
fn delimited(with: &str, next: Option<char>, math: bool) -> String {
    let word = with.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let ends_in_word = word.len() < with.len() && word.ends_with('\\') && !word.ends_with("\\\\");
    match next {
        Some(c) if ends_in_word && math && c.is_alphabetic() => format!("{with} "),
        _ if math => with.to_string(),
        Some(c) if ends_in_word && (c.is_alphabetic() || c.is_whitespace()) => format!("{with}{{}}"),
        _ => with.to_string(),
    }
}

/// A finding over set characters, with the text that belongs there. Emitted by [`crate::linter::Report::rewrite`].
pub struct Rewrite {
    pub range: std::ops::Range<usize>,
    pub name: String,
    pub message: String,
    /// What belongs there, when an edit can write it.
    pub want: Option<String>,
    /// The fix's own words. Defaults to `write \`want\``.
    pub fix: Option<String>,
    pub applicability: Applicability,
    /// Below the rule's own severity, for checks chktex keeps off by default.
    pub severity: Option<Severity>,
}

impl Rewrite {
    fn base(range: std::ops::Range<usize>, name: impl Into<String>, message: String) -> Rewrite {
        Rewrite {
            range,
            name: name.into(),
            message,
            want: None,
            fix: None,
            applicability: Applicability::Unsafe,
            severity: None,
        }
    }

    pub fn new(
        range: std::ops::Range<usize>,
        name: impl Into<String>,
        message: String,
        want: impl Into<String>,
    ) -> Rewrite {
        Rewrite { want: Some(want.into()), ..Rewrite::base(range, name, message) }
    }

    /// A finding without an edit.
    pub fn told(
        range: std::ops::Range<usize>,
        name: impl Into<String>,
        message: String,
        fix: impl Into<String>,
    ) -> Rewrite {
        Rewrite { fix: Some(fix.into()), ..Rewrite::base(range, name, message) }
    }

    pub fn fix(self, description: impl Into<String>) -> Rewrite {
        Rewrite { fix: Some(description.into()), ..self }
    }

    pub fn at(self, severity: Severity) -> Rewrite {
        Rewrite { severity: Some(severity), ..self }
    }
}
