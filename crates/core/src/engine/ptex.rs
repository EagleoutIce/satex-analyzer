//! What the pTeX family adds to TeX: kanji on a list, Japanese fonts, writing directions, its numbers and texts.

use crate::analysis::machine::Machine;
use crate::engine::builtins::{CodeTable, Direction, PtexNumber, PtexText};
use crate::engine::kanji;
use crate::engine::mode::{Dim, Last, Modes, Natural, Nest};
use crate::engine::tex::{Span, Sym};
use crate::engine::value::Value;

/// The release assumed without an engine to ask: TeX Live 2026's, `\ptexversion` and `\ptexrevision`, then
/// `\ptexminorversion`, `\uptexversion`, `\uptexrevision` and `\epTeXversion`.
pub(super) const VERSION: i64 = 4;
pub(super) const REVISION: &str = ".2";
pub(super) const RELEASES: &str = "1|2|.02|251130";

/// Stands for the font of a kanji where a list keeps its last character: what follows one is set apart from it.
const KANJI: u32 = u32::MAX;

/// Set once the document chose a direction other than yoko: a box's size is then another in each.
const TURNED: &str = "turned";
const DIRECTION: &str = "direction";

impl Machine<'_> {
    /// Whether the list ends in a kanji.
    pub(crate) fn after_kanji(&self) -> bool {
        matches!(self.natural.peek().as_ref().map(|n| n.tail[0]), Some(Last::Char(Some((KANJI, _)))))
    }

    /// `\kanjiskip`, `\xkanjiskip` or glue of the font goes between a kanji and what follows (ptex-manual.pdf § 3):
    /// the list's size is unknown from here.
    pub(crate) fn spaced_by_kanji(&mut self) {
        let Some(n) = self.natural.as_mut() else { return };
        let sf = n.space_factor;
        n.widen(true);
        n.space_factor = sf;
        n.para.items = None;
        n.tail[0] = Last::Char(None);
    }

    /// A kanji set in the current Japanese font (ptex-base.ch, `main_loop_j`). One alone has its own size.
    pub(crate) fn append_kanji(&mut self, c: char) {
        self.end_word();
        let alone = self.natural.peek().as_ref().is_some_and(|n| n.tail[0] == Last::Empty)
            && self.list_kind() == Some(true)
            && !self.mode.within(Modes::ANY_MATH);
        let size = self.list_font().filter(|_| alone).and_then(|font| {
            let (metrics, at) = (self.font_metrics(font)?, self.font_size(font)?);
            metrics.char_box(c.into(), at)
        });
        let empty = *self.natural.peek();
        self.unmetered_char(c.into());
        if size.is_some() {
            *self.natural = empty;
        }
        let Some(n) = self.natural.as_mut() else { return };
        if let Some(b) = size {
            n.character([b.width, b.height, b.depth].map(Dim::exact));
        }
        n.para.items = None;
        n.tail[0] = Last::Char(Some((KANJI, c.into())));
        n.space_factor = Some(1000);
    }

    /// The Japanese font chosen last by `\jfont` or `\tfont`, or the font `\font` stands for.
    pub(crate) fn font_named_by(&mut self, by: Sym) -> Option<u32> {
        let slot = match self.name(self.env.identity(by)) {
            "jfont" => "jfont",
            "tfont" => "tfont",
            "lastnodefont" => return None,
            _ => return self.current_font(),
        };
        self.engine_slot_int(slot, slot).and_then(|n| u32::try_from(n).ok())
    }

    /// `zw` (`\fontdimen` 6) or `zh` (5) of the Japanese font of the direction here.
    pub(super) fn japanese_unit(&mut self, k: usize) -> Option<crate::engine::value::Num> {
        let font = self.list_font()?;
        match self.font_dimen(font, k)? {
            Value::Dimen(v) => Some(crate::engine::value::Num::range(v, v)),
            _ => None,
        }
    }

    /// The font a kanji is set in here.
    fn list_font(&mut self) -> Option<u32> {
        let slot = if self.direction()? == Direction::Yoko { "jfont" } else { "tfont" };
        u32::try_from(self.engine_slot_int(slot, slot)?).ok()
    }

    /// Whether `font` has a JFM file: `Some(true)` for columns, `Some(false)` for lines. `None` where its file is unknown.
    pub(crate) fn japanese_font(&mut self, font: u32) -> Option<Option<bool>> {
        if !self.out.plugins.engine.has_ptex() || font == 0 {
            return Some(None);
        }
        Some(self.font_metrics(font)?.japanese())
    }

    /// The direction of the list here.
    fn direction(&mut self) -> Option<Direction> {
        match self.engine_slot_int(DIRECTION, DIRECTION)? {
            0 => Some(Direction::Yoko),
            1 => Some(Direction::Dtou),
            _ => Some(Direction::Tate),
        }
    }

    /// The direction is the list's, set at its top: a group in the list gives nothing back, the list's end does
    /// ([`Machine::end_direction`]). What a list out of yoko holds has no known size.
    pub(super) fn turn(&mut self, direction: Direction, by: Sym, span: Span) {
        let main = !self.env.nests().flatten().any(|n| n.level);
        let improper = self.mode.within(Modes::HORIZONTAL.union(Modes::ANY_MATH));
        let filled = !main && self.natural.is_some_and(|n| !matches!(n.tail[0], Last::Empty | Last::UNKNOWN));
        // ptex-base.ch: a group in the entry may turn it, the entry alone not
        let entry = self.env.nest().is_some_and(|n| n.align.is_some());
        if entry || !self.mode.is_empty() && improper || filled {
            let name = format!("\\{}", self.name(self.env.identity(by)));
            let text = match improper {
                _ if entry => format!("You can't use `{name}` in an alignment"),
                true => format!("Improper `{name}`: no list starts here"),
                false => format!("Use `{name}` at the top of the list"),
            };
            return self.diagnose(crate::analysis::facts::Severity::Warning, "misused-command", span, text);
        }
        let was = self.direction();
        // An error, and nothing turns, on a page that holds something.
        let sure = !main || *self.material == 0 || was == Some(direction);
        self.set_engine(DIRECTION, if sure { Value::Int(direction as i64) } else { Value::Unknown }, true);
        if was != Some(direction) {
            self.set_engine(TURNED, Value::Int(1), true);
            *self.natural = (!main && direction == Direction::Yoko).then(Natural::started);
        }
    }

    /// The list that `nest` began ends, or an entry of an alignment: the direction around it is in force again, and
    /// `nest` has the list's own.
    pub(crate) fn end_direction(&mut self, nest: &mut Nest) {
        if nest.spaces.is_none() || !self.may_be_turned() {
            return;
        }
        let own = self.direction().map(|d| d as i64);
        if own.is_none() || own != nest.direction {
            self.set_engine(DIRECTION, nest.direction.map_or(Value::Unknown, Value::Int), true);
        }
        nest.direction = own;
    }

    /// At the shipout no list is open.
    pub(crate) fn main_direction(&mut self) {
        let list = self.env.nests().flatten().find(|n| n.spaces.is_some()).copied();
        if let Some(mut nest) = list {
            self.end_direction(&mut nest);
        }
    }

    /// The direction a new list takes from the one around it, and whether its material keeps the size of its fonts:
    /// out of yoko, or with a `\ybaselineshift`, letters are moved off the line (ptex-manual.pdf § 5).
    pub(super) fn list_direction(&mut self) -> (Option<i64>, bool) {
        let direction = self.direction().map(|d| d as i64);
        (direction, direction == Some(0) && self.dimen_parameter("ybaselineshift") == Dim::exact(0))
    }

    /// The direction of the box in register `n`, once one was turned.
    fn box_turn(&mut self, n: i64) -> Option<i64> {
        if self.never_turned() { Some(0) } else { self.box_fact(n, "dir").as_int() }
    }

    /// `dims`, those of a box made in the direction `of`, as the list here reads them (ptex-base.ch, `new_dir_node`).
    pub(super) fn dims_here(&mut self, dims: [Dim; 3], of: Option<i64>) -> [Dim; 3] {
        let Some((of, here)) = of.zip(self.direction().map(|d| d as i64)) else { return [Dim::ANY; 3] };
        let [w, h, d] = dims;
        match (of, here) {
            _ if of == here => dims,
            (1, 2) | (2, 1) => [w, d, h],
            // the line of tate runs through the box's middle
            (0, 2) => {
                let half = Dim::range(w.lo.div_euclid(2), (w.hi + 1).div_euclid(2));
                [h.extended_by(d), half, half]
            }
            _ => [h.extended_by(d), w, Dim::exact(0)],
        }
    }

    /// The size of register `n` as the list here reads it.
    pub(super) fn turned_dims(&mut self, n: i64, dims: [Dim; 3]) -> [Dim; 3] {
        let of = self.box_turn(n);
        self.dims_here(dims, of)
    }

    /// Whether the list here has the direction register `n` was made in.
    pub(super) fn reads_as_made(&mut self, n: i64) -> bool {
        let of = self.box_turn(n);
        of.is_some() && of == self.direction().map(|d| d as i64)
    }

    /// Whether every box so far was made in yoko.
    pub(super) fn never_turned(&mut self) -> bool {
        self.engine_slot_int(TURNED, TURNED) == Some(0)
    }

    /// Whether a box may be of another direction than the list here, whose width is then the box's height (ptex-manual).
    pub(super) fn may_be_turned(&mut self) -> bool {
        self.out.plugins.engine.has_ptex() && !self.never_turned()
    }

    pub(super) fn direction_is(&mut self, asked: Direction) -> Option<bool> {
        let here = self.direction()?;
        let math = here == Direction::Tate && !self.mode.within(Modes::ANY_VERTICAL);
        match asked {
            // Math in tate turns the letters, and boxes in it hold on to that.
            Direction::Math if math => None,
            Direction::Math => Some(false),
            _ => Some(here == asked),
        }
    }

    pub(super) fn box_direction_is(&mut self, n: i64, asked: Direction) -> Option<bool> {
        use crate::engine::mode::BoxState;
        let of = self.box_turn(n);
        match self.box_state(n) {
            BoxState::Void => Some(false),
            // Boxes in the math of tate hold on to that.
            _ if asked == Direction::Math => (of == Some(0) || of == Some(Direction::Dtou as i64)).then_some(false),
            BoxState::Unknown => of.filter(|of| *of != asked as i64).map(|_| false),
            _ => of.map(|of| of == asked as i64),
        }
    }

    /// The parts of the release `\ptexversion` does not give.
    fn ptex_release(&mut self, nth: usize) -> Option<String> {
        let engine = self.out.plugins.engine;
        self.release(engine).banner.as_ref()?.split('|').nth(nth).map(str::to_string)
    }

    pub(super) fn ptex_number(&mut self, number: PtexNumber) -> Option<Value> {
        let engine = self.out.plugins.engine;
        let of_release = |m: &mut Self, nth| m.ptex_release(nth)?.parse().ok().map(Value::Int);
        match number {
            PtexNumber::Version => Some(Value::Int(self.release(engine).version)),
            PtexNumber::MinorVersion => of_release(self, 0),
            PtexNumber::UptexVersion => of_release(self, 1),
            PtexNumber::EpVersion => of_release(self, 3),
            PtexNumber::CjkToken => {
                let mode = self.catcodes.cat(kanji::MODE)?;
                (0..3).find(|&n| kanji::mode(n) == mode).map(|n| Value::Int(n.into()))
            }
            PtexNumber::Untracked | PtexNumber::PageStretch => None,
        }
    }

    pub(super) fn ptex_text(&mut self, text: PtexText) -> Option<String> {
        let engine = self.out.plugins.engine;
        match text {
            PtexText::Revision => Some(self.release(engine).revision.clone()),
            PtexText::UptexRevision => self.ptex_release(2),
            PtexText::Kansuji => {
                let n = self.scan_int()?;
                let digits = if n < 0 { String::new() } else { n.to_string() };
                digits
                    .bytes()
                    .map(|digit| {
                        let code = self.char_code_known(CodeTable::Kansuji, char::from(digit - b'0'))?;
                        crate::engine::tex::char_of(code)
                    })
                    .collect()
            }
            PtexText::From(code) => {
                let n = self.scan_int()?;
                Some(code.char(n).and_then(kanji::code_of).unwrap_or(0).to_string())
            }
            PtexText::To(code) => {
                let n = self.scan_int()?;
                Some(kanji::char_of(n).and_then(|c| code.of(c)).unwrap_or(-1).to_string())
            }
            PtexText::FontName => {
                self.scan_font_ident();
                None
            }
        }
    }
}
