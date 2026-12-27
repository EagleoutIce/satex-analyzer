//! Display and inline math: atoms, fractions, delimiters, scripts.

use super::*;
use crate::code::Code;
use crate::engine::linebreak::Kp;
use crate::engine::umath::{MathParam, size_style, style_number};

/// Successor steps followed: a chain through a TFM font's 256 characters visits each at most once.
const CHAIN: usize = 256;

/// The parameters tex.web's `mlist_to_hlist` reads when the formula ends (§§ 719-767), not where satex
/// meets the atom that needs them ([`Machine::formula_param`]).
const FORMULA_END_READS: [&str; 9] = [
    "nulldelimiterspace",
    "scriptspace",
    "delimiterfactor",
    "delimitershortfall",
    "thinmuskip",
    "medmuskip",
    "thickmuskip",
    "binoppenalty",
    "relpenalty",
];

impl Machine<'_> {
    /// How many formulas are open: the key of the innermost one's reads.
    pub(super) fn formula_depth(&self) -> usize {
        self.env.nests().filter(|n| n.is_some_and(|n| n.code == Some(group::MATH_SHIFT))).count()
    }

    /// A formula opens: it has read none of [`FORMULA_END_READS`].
    pub(super) fn formula_opens(&mut self) {
        let sym = self.engine_sym_fmt(format_args!("math.reads.{}", self.formula_depth()));
        self.env.set_value(sym, Value::Int(0), true);
    }

    /// `read` of parameter `name` for the formula being built. TeX reads it at the formula's end: the
    /// formula keeps the first value it reads, and a later read where the value changed since is `None`.
    pub(crate) fn formula_param<T>(&mut self, name: &str, read: impl FnOnce(&mut Self, &str) -> T) -> Option<T> {
        let depth = self.formula_depth();
        if depth > 0 {
            let i = FORMULA_END_READS.iter().position(|n| *n == name).expect("a parameter the formula's end reads");
            let key = self.engine_sym_fmt(format_args!("math.reads.{depth}"));
            let bits = self.env.value(key).as_int()?;
            if bits & 1 << i == 0 {
                let sym = self.intern(name);
                let value = self.env.value(sym);
                let first = self.engine_sym_fmt(format_args!("math.read.{depth}.{i}"));
                self.env.set_value(first, value, true);
                self.env.set_value(key, Value::Int(bits | 1 << i), true);
            } else if !self.formula_reads_hold(depth, 1 << i) {
                return None;
            }
        }
        Some(read(self, name))
    }

    /// Whether the parameters of `mask` that formula `depth` read still hold the values it read first.
    fn formula_reads_hold(&mut self, depth: usize, mask: i64) -> bool {
        let key = self.engine_sym_fmt(format_args!("math.reads.{depth}"));
        let Some(bits) = self.env.value(key).as_int() else { return false };
        (0..FORMULA_END_READS.len()).filter(|i| bits & mask & 1 << i != 0).all(|i| {
            let first = self.engine_sym_fmt(format_args!("math.read.{depth}.{i}"));
            let sym = self.intern(FORMULA_END_READS[i]);
            self.env.value(sym) == self.env.value(first)
        })
    }

    /// `\textfont` or a relative changes a family, for good if `global`. TeX sets the formula with the fonts at its
    /// end (tex.web § 720): one whose atoms may have read another, or where a group undoes this one, has no size known.
    pub(crate) fn family_changes(&mut self, global: bool) {
        let depth = self.formula_depth();
        // Before the formula's first atom, all its atoms read the new one: LaTeX's `\everymath`.
        let own = match global {
            true => self.env.list_code() == Some(group::MATH_SHIFT),
            false => matches!(self.env.group_kind(), Some(GroupKind::Math { .. })),
        };
        let fresh = own && self.natural.is_some_and(|n| n.tail[0] == Last::Empty && n.numerator.is_none());
        for depth in if global { 1 } else { depth.max(1) }..=depth - usize::from(fresh && depth > 0) {
            self.set_engine(&format!("math.reads.{depth}"), Value::Unknown, true);
        }
    }

    /// The innermost formula ends, its group still open: its size stands where what it read still holds (§ 719).
    pub(super) fn formula_ends(&mut self, math: Option<Natural>) -> Option<Natural> {
        math.filter(|_| self.formula_reads_hold(self.formula_depth(), -1))
    }

    /// tex.web §§ 1194-1196: inline math ends. A list of plain characters
    /// adds its size and two `\mathsurround` kerns; anything else widens.
    /// Box of a formula's list at its natural size (tex.web §§ 1194, 1199), with the
    /// last character's italic correction. Unknown where the list is not followed.
    pub(super) fn formula_box(&mut self, math: Option<Natural>) -> [Dim; 3] {
        let Some(mut m) = math.filter(|m| m.script.is_none() && m.accent.is_none()) else { return [Dim::ANY; 3] };
        self.end_atoms(&mut m);
        let italic = self.prev_italic(m.math_prev);
        [m.along.extended_by(italic), m.height.at_least_zero(), m.depth.at_least_zero()]
    }

    /// tex.web § 1145: at `$$` the paragraph so far is broken into lines, as at `\par` but for
    /// `\displaywidowpenalty`; after the display a new list starts empty (§ 1200).
    pub(super) fn display_begins(&mut self, mut n: Natural) -> Natural {
        let before = n;
        if n.tail[0] != Last::Empty {
            self.set_line(&mut n, true);
            let lines = self.line_shrinks(&before, &n);
            n.shrinks[0] = n.shrinks[0].and(if n.prior { lines.perhaps() } else { lines });
            let lined = self.line_shape()[1];
            n.wide = if n.prior { n.wide.join(lined) } else { n.wide.max(lined) };
            // A list that may hold nothing may make no line.
            if n.prior {
                n.para = Para { along: n.para.along.join(before.para.along), ..n.para };
                n.para.depth = n.para.depth.join(before.para.depth);
                n.first = n.first.join(before.first);
                n.prev_depth = join_prev(n.prev_depth, before.prev_depth);
                n.para.lines.0 = before.para.lines.0;
            }
        }
        // the lines after the display are not followed from its end
        self.note_line_ends(None);
        self.set_prevgraf(Value::Unknown);
        let para = Para {
            breakpoints: 0,
            glued: false,
            hyph: 0,
            awkward: false,
            fresh: false,
            rough: false,
            items: Some(0),
            fit: 2,
            vlist: None,
            ..n.para
        };
        Natural {
            wide: n.wide,
            first: n.first,
            capped: n.capped,
            tail: [Last::Empty; TAIL],
            space_factor: Some(1000),
            forced: n.forced,
            shrinks: [n.shrinks[0], Shrinks::default()],
            para,
            prev_depth: n.prev_depth,
            ..Natural::default()
        }
    }

    /// tex.web §§ 1199-1205: the display goes onto the paragraph's vertical list: the penalty
    /// before it, the glue above it, its box and the number's, the penalty and glue below.
    /// `\predisplaysize` is not followed, so each skip is the normal or the short one; a number
    /// that may not fit beside the formula may go on a line of its own.
    pub(super) fn close_display(&mut self, mut n: Natural, math: Option<Natural>) -> Natural {
        let eqno = math.and_then(|m| m.eqno);
        let [w, h, d] = self.formula_box(math);
        let skips = self.interline();
        let [above, short_above, below, short_below] =
            ["abovedisplayskip", "abovedisplayshortskip", "belowdisplayskip", "belowdisplayshortskip"]
                .map(|g| self.glue_natural(g));
        let penalties = ["predisplaypenalty", "postdisplaypenalty"].map(|p| self.int_parameter(p));
        if penalties.iter().any(|p| p.is_none_or(|p| p <= EJECT_PENALTY)) {
            *self.material |= BREAKS;
        }
        let (z, s) = (self.dimen_parameter("displaywidth"), self.dimen_parameter("displayindent"));
        // § 1199: `e`, the number's width, and `q`, with a quad of space.
        let quad = self.math_param(MathParam::Quad, style_number(0, false));
        // Each way the display may go, as the items it appends: a box, or glue (`None`).
        let mut ways: Vec<Vec<Option<[Dim; 2]>>> = Vec::new();
        let (g1, g2) = (above.join(short_above), below.join(short_below));
        match eqno {
            None => ways.push(vec![None, Some([h, d]), None]),
            Some((left, [ew, eh, ed])) => {
                let beside = [h.max(eh), d.max(ed)];
                ways.push(vec![None, Some(beside), None]);
                // §§ 1201-1202: it is set beside unless the formula is too wide for it.
                let fits = quad.is_some_and(|q| ew.lo > 0 && w.hi.saturating_add(ew.hi).saturating_add(q) <= z.lo);
                if !fits {
                    ways.push(if left {
                        vec![Some([eh, ed]), Some([h, d]), None]
                    } else {
                        vec![None, Some([h, d]), Some([eh, ed])]
                    });
                }
            }
        }
        let left = matches!(eqno, Some((true, _)));
        let (g1, g2) = if left { (above, below) } else { (g1, g2) };
        let hull = |m: &mut Self, name: &str| m.glue_parameter(name).map(|g| GlueHull::exact(&g));
        let hull = match (hull(self, "belowdisplayskip"), hull(self, "belowdisplayshortskip")) {
            (Some(a), _) if left => Some(a),
            (Some(a), Some(b)) => Some(a.join(&b)),
            _ => None,
        };
        let Some(skips) = skips.filter(|_| n.first.is_held() || n.para.top.is_none()) else {
            // A display first on an empty page loses its glue there (§ 1000): not followed.
            n.para.lost = true;
            return n;
        };
        n.first.take(Dim::exact(0));
        // The glue of infinite shrink around it (§ 1203); that above an equation number on the left is the long one.
        let [long, short, long_below, short_below] =
            ["abovedisplayskip", "abovedisplayshortskip", "belowdisplayskip", "belowdisplayshortskip"]
                .map(|g| Shrinks::of(self.glue_parameter(g)));
        let shrinks = if left { [long, long_below] } else { [long.join(short), long_below.join(short_below)] };
        let mut joined: Option<Natural> = None;
        for way in ways {
            let mut m = n;
            let last = way.len() - 1;
            for (k, item) in way.into_iter().enumerate() {
                match item {
                    Some([h, d]) => {
                        m.shrinks[0] = m.shrinks[0].and(self.interline_shrinks(m.above(), h));
                        m.stack_lines((0, 0), h, d, skips)
                    }
                    None => {
                        let g = if k == 0 { g1 } else { g2 };
                        m.shrinks[0] = m.shrinks[0].and(shrinks[usize::from(k > 0)]);
                        m.para.along = m.para.along.extended_by(m.para.depth).extended_by(g);
                        m.para.depth = Dim::exact(0);
                    }
                }
                // § 1205: the list ends with the glue below, or with the penalty after a number.
                if k == last {
                    m.para.below = match (item, penalties[1]) {
                        (None, _) => Last::Glue(g2, hull, false),
                        (Some(_), Some(p)) => Last::Penalty(p),
                        _ => Last::UNKNOWN,
                    };
                }
            }
            joined = Some(joined.map_or(m, |j| j.join(m)));
        }
        let mut n = joined.unwrap_or(n);
        // The display comes after an adjust's break before it.
        n.forced.box_follows();
        n.para.led = false;
        // § 1200: `\prevgraf` counts the display as three lines.
        n.para.lines = (n.para.lines.0.saturating_add(3), n.para.lines.1.saturating_add(3));
        n.para.since = n.para.lines;
        // Every box of it ends by the line's end (§§ 1202-1205).
        n.wide = Dim::range(n.wide.lo, n.wide.hi.max(s.extended_by(z).hi));
        n
    }

    /// tex.web §§ 1199-1200: the display's parameters are read before `unsave`, so its
    /// vertical part goes onto the paragraph its group keeps while the group is open.
    pub(super) fn finish_display(&mut self) {
        let Some(mut nest) = self.env.nest().filter(|n| n.part == DISPLAY) else { return };
        if let Some(p) = nest.natural {
            let math = self.formula_ends(*self.natural);
            nest.natural = Some(self.close_display(p, math));
            self.env.set_nest(nest);
        }
    }

    pub(super) fn close_math(&mut self, math: Option<Natural>) {
        if self.natural.is_none() || self.list_kind() != Some(true) {
            *self.natural = None;
            return;
        }
        match math.filter(|m| m.script.is_none() && m.accent.is_none()) {
            Some(mut m) => {
                if let Some(back) = m.math_bin.take() {
                    self.take_back(&mut m, back);
                }
                let (surround, odd) = self.scratch.formula_end.take().unwrap_or((Dim::ANY, true));
                let last = self.prev_italic(m.math_prev);
                m.along = m.along.extended_by(last);
                let pieces = self.math_pieces(&m, surround);
                Self::math_lost(&mut m);
                let width = m.along.extended_by(surround);
                let items = self.natural.and_then(|n| n.para.items);
                self.append_item(Item::Box([width, m.height, m.depth]));
                // The pieces in place of the one box (tex.web § 1196: a math node on either side).
                if let (Some(pieces), Some(n)) = (&pieces, &mut *self.natural) {
                    n.para.items = items;
                    let mut items = items;
                    for &k in pieces {
                        self.kp_push(&mut items, k);
                    }
                    if let Some(n) = &mut *self.natural {
                        n.para.items = items;
                    }
                }
                self.math_off(surround, m.math_breaks, odd, pieces.is_some());
                if let Some(n) = self.natural.as_mut() {
                    n.pushed(Last::Node(MATH_NODE));
                    n.space_factor = Some(1000);
                }
            }
            // Size unknown: tex.web § 1196 ends the formula with a math node at space factor 1000,
            // so `\lastskip`, `\lastkern` and `\lastpenalty` are zero and `\unskip` takes nothing
            // (§§ 424, 1105).
            None => {
                self.append_item(Item::Unknown);
                if let Some(n) = self.natural.as_mut() {
                    n.pushed(Last::Node(MATH_NODE));
                    n.space_factor = Some(1000);
                }
            }
        }
    }

    /// The formula `m` as the line breaker's items, its math nodes `surround` wide,
    /// where it was cut into pieces and each is known.
    fn math_pieces(&mut self, m: &Natural, surround: Dim) -> Option<Vec<Kp>> {
        let seg = m.math_seg.filter(|_| !m.fraction && m.numerator.is_none())?;
        let (Some(along), Some(h), Some(d), Some(s)) =
            (m.along.known(), m.height.known(), m.depth.known(), surround.known())
        else {
            return None;
        };
        let cut = self.kp_list(m.para.items?);
        if cut.is_empty()
            || !cut
                .iter()
                .all(|k| matches!(k, Kp::Box { chr: None, .. } | Kp::Glue { .. } | Kp::Penalty(_) | Kp::Kern { .. }))
        {
            return None;
        }
        let on = Kp::Kern { w: s, explicit: true };
        let last = Kp::boxed(along - seg.start, h, d);
        Some(std::iter::once(on).chain(cut).chain([last]).collect())
    }

    /// Italic correction of the character an atom follows (tex.web § 755). Math takes it, text
    /// does not. None after no character, unknown after an unknown one.
    pub(super) fn prev_italic(&mut self, prev: Option<Option<(i64, u32, u32)>>) -> Dim {
        match prev {
            Some(Some((_, font, c))) => self.math_italic(font, c, false),
            Some(None) => Dim::ANY,
            None => Dim::exact(0),
        }
    }

    /// tex.web § 755: the italic correction a math character adds, none for
    /// a text character in a font with interword space.
    pub(super) fn math_italic(&mut self, font: u32, c: u32, text: bool) -> Dim {
        let known = self.font_metrics(font).zip(self.font_size(font));
        let Some((m, z)) = known else { return Dim::ANY };
        let Some(b) = m.char_box(c, z) else { return Dim::ANY };
        match self.font_dimen(font, 2).and_then(|v| v.as_dimen()) {
            Some(space) if text && space != 0 => Dim::exact(0),
            Some(_) => Dim::exact(b.italic),
            None if text => Dim::range(b.italic.min(0), b.italic.max(0)),
            None => Dim::exact(b.italic),
        }
    }

    /// tex.web §§ 1151-1155, 752-755: a character in inline math, while the
    /// list holds only characters. A plain Ord adds its box, its italic
    /// correction and its kern with the one before it. Other
    /// classes add math spacing, so the width is lost. An operator is
    /// shifted, so the whole size is.
    pub(super) fn math_char(&mut self, c: u32) {
        if self.natural.is_none() {
            return;
        }
        let Some((class, fam, ch)) = self.math_class(c) else {
            *self.natural = None;
            return;
        };
        self.math_atom(class, fam, ch);
    }

    /// In inline math, `\mathchar` and `\delimiter` are atoms of the math
    /// code their number gives: the number itself, and a delimiter's small
    /// variant (tex.web §§ 1151, 1160). The shift that takes the code from
    /// the number.
    pub(crate) fn math_char_command(&self, by: Sym) -> Option<u32> {
        if !self.mode.within(Modes::ANY_MATH) {
            return None;
        }
        match self.name(self.env.identity(by)) {
            "mathchar" => Some(0),
            "delimiter" => Some(12),
            _ => None,
        }
    }

    /// tex.web § 1155: `\mathchar` and a `\mathchardef` constant, in inline
    /// math: the atom of math code `code`, its family from `\fam` for class 7.
    pub(crate) fn math_code_char(&mut self, code: Option<i64>) {
        self.tail_class(code.map(|c| c >> 12 & 7));
        if self.natural.is_none() {
            return;
        }
        let Some(code) = code.filter(|&v| (0..0x8000).contains(&v)) else {
            *self.natural = None;
            return;
        };
        let (class, fam, ch) = (code >> 12, (code >> 8) & 0xf, (code & 0xff) as u32);
        let Some(fam) = self.family_of(class, fam) else {
            *self.natural = None;
            return;
        };
        self.math_atom(class, fam, ch);
    }

    /// The family a math character of class `class` is set in: `\fam`'s for class 7 (tex.web § 1151), where known.
    fn family_of(&mut self, class: i64, family: i64) -> Option<i64> {
        if class != 7 {
            return Some(family);
        }
        let sym = self.intern("fam");
        match self.env.value(sym) {
            Value::Int(f) if (0..16).contains(&f) => Some(f),
            Value::Int(_) => Some(family),
            _ => None,
        }
    }

    /// A `\mathchardef` constant in LuaTeX's text ([`Machine::insert_dollar`]): the character in its family's text font.
    pub(crate) fn text_math_char(&mut self, sym: Sym, kind: crate::engine::tex::RegKind, span: Span) {
        if !self.out.plugins.engine.has_luatex() || !self.mode.within(Modes::ANY_HORIZONTAL) {
            return;
        }
        let code = self.env.value(sym).as_int();
        let parts = code.map(|c| match kind {
            crate::engine::tex::RegKind::UMathChar => crate::engine::commands::umath_parts(c),
            _ => (c >> 12 & 7, c >> 8 & 0xf, c & 0xff),
        });
        let font = parts.and_then(|(class, family, _)| {
            let family = self.family_of(class, family)?;
            let by = self.intern("textfont");
            self.family_font(by, family)
        });
        match parts.and_then(|p| u32::try_from(p.2).ok()).zip(font) {
            Some((c, font)) => {
                self.note_char(c, span);
                self.append_chars_in(Some(font), c, (1, 1));
            }
            None => self.append_item(Item::Unknown),
        }
    }

    /// tex.web §§ 764, 766: the muskip between atoms of types `left` and `right` (0 ord …
    /// 7 inner) at text or a script's size (`small`), where the table has one.
    pub(crate) fn space_name(left: u8, right: u8, small: bool) -> Option<&'static str> {
        const TABLE: [&[u8; 8]; 8] =
            [b"02340001", b"22*40001", b"33**3**3", b"44*04004", b"00*00000", b"02340001", b"11*11111", b"12341011"];
        match TABLE.get(usize::from(left))?.get(usize::from(right))? {
            b'2' => Some("thinmuskip"),
            b'1' if !small => Some("thinmuskip"),
            b'3' if !small => Some("medmuskip"),
            b'4' if !small => Some("thickmuskip"),
            _ => None,
        }
    }

    /// The muglue between atoms of types `left` and `right` in `style`
    /// ([`style_number`]): `None` where there is none, unknown after an atom not known.
    fn atom_muglue(&mut self, left: Option<i8>, right: u8, style: u8) -> Option<Value> {
        u8::try_from(left?).map_or(Some(Value::Unknown), |left| self.atom_space(left, right, style))
    }

    /// That glue's width.
    fn muglue_width(&mut self, glue: &Option<Value>, style: u8) -> Dim {
        match glue {
            None => Dim::exact(0),
            Some(Value::MuGlue(g)) => self.mu_width(g.width, style).map_or(Dim::ANY, Dim::exact),
            Some(_) => Dim::ANY,
        }
    }

    /// A width in math units in `style` (tex.web §§ 716-717, 732): `cur_mu` is the math quad
    /// over 18, applied as `n.f`. LuaTeX takes the quad of the size's plain style, but after a
    /// style command that style's own: not known where the two differ.
    pub(crate) fn mu_width(&mut self, width: Scaled, style: u8) -> Option<Scaled> {
        use crate::engine::value::UNIT;
        let quad = self.math_param(MathParam::Quad, size_style(style))?;
        if self.math_param(MathParam::Quad, style) != Some(quad) {
            return None;
        }
        let m = crate::engine::value::x_over_n(quad, 18)?;
        let (n, f) = (m.div_euclid(UNIT), m.rem_euclid(UNIT));
        let y = crate::engine::scan::xn_over_d(width, f, UNIT).0;
        n.checked_mul(width).and_then(|v| v.checked_add(y)).filter(|w| w.abs() <= crate::engine::value::MAX_DIMEN)
    }

    /// The style of the formula being built ([`style_number`]).
    pub(crate) fn math_style(&self) -> u8 {
        self.natural.map_or(style_number(0, false), |n| style_number(n.style, n.display))
    }

    /// Whether the list being built is inline math whose atoms are followed.
    pub(crate) fn math_followed(&self) -> bool {
        self.mode.within(Modes::ANY_MATH) && self.natural.is_some_and(|n| n.script.is_none())
    }

    /// The pending atom follows the character before it: that character's
    /// italic correction, then the space before the atom. Its type.
    pub(super) fn next_atom(&mut self, n: &mut Natural) -> u8 {
        let italic = self.prev_italic(n.math_prev);
        let t = n.math_pending.take().unwrap_or(0);
        n.along = n.along.extended_by(italic);
        let space = self.begin_atom(n, t);
        n.along = n.along.extended_by(space);
        n.math_prev = None;
        // The noad that holds it is the list's new tail.
        n.pushed(Last::Node(NOAD));
        t
    }

    /// tex.web §§ 728-729, 764: an atom of type `t` follows. A binary atom
    /// first in the list or after a binary, operator, relation, opening or
    /// punctuation is ordinary. A binary atom before a relation, closing or
    /// punctuation was ordinary, so its spacing is taken back. The space
    /// before the atom.
    pub(super) fn begin_atom(&mut self, n: &mut Natural, t: u8) -> Dim {
        let t = if t == 2 && matches!(n.math_class, None | Some(1..=4) | Some(6)) { 0 } else { t };
        let mut left = n.math_class;
        if let Some(back) = n.math_bin.take()
            && matches!(t, 3 | 5 | 6)
        {
            self.take_back(n, back);
            left = Some(0);
        }
        let style = style_number(n.style, n.display);
        let glue = self.atom_muglue(left, t, style);
        let space = self.muglue_width(&glue, style);
        if let Some(glue) = &glue {
            let spec = match glue {
                Value::MuGlue(g) => Some((g.stretch.amount, g.shrink.amount)),
                _ => None,
            };
            n.math_breaks = Self::more_breaks(n.math_breaks, spec);
        }
        if t == 2 {
            let ord = self.atom_muglue(left, 0, style);
            let ord = self.muglue_width(&ord, style);
            n.math_bin = Some(match (space.known(), ord.known()) {
                (Some(a), Some(b)) => a - b,
                _ => Scaled::MIN,
            });
        }
        let mut items = self.math_penalty(n, Some(t));
        if let Some(glue) = glue {
            match self.math_spacing(glue, style) {
                Some(g) => items.extend([Kp::Penalty(INF_PENALTY), g]),
                None => Self::math_lost(n),
            }
        }
        self.math_cut(n, &items);
        if let Some(seg) = &mut n.math_seg {
            seg.after = matches!(t, 2 | 3).then_some(t);
        }
        n.math_class = Some(t as i8);
        if matches!(t, 2 | 3) {
            n.math_breaks = n.math_breaks.saturating_add(1);
        }
        space
    }

    /// The muglue `glue` in points (tex.web § 716 `math_glue`), where known.
    fn math_spacing(&mut self, glue: Value, style: u8) -> Option<Kp> {
        let Value::MuGlue(g) = glue else { return None };
        let mut mu = |amount: Scaled, order: u8| if order == 0 { self.mu_width(amount, style) } else { Some(amount) };
        Some(Kp::Glue {
            w: mu(g.width, 0)?,
            st: mu(g.stretch.amount, g.stretch.order)?,
            sto: g.stretch.order,
            sh: mu(g.shrink.amount, g.shrink.order)?,
            sho: g.shrink.order,
        })
    }

    /// tex.web § 767: the penalty after the binary or relation atom before,
    /// as what follows it is `next` (an atom's type, `None` for other
    /// material); none before a penalty, a relation after a relation, or at
    /// the end. A binary atom may still turn ordinary: what follows it then
    /// is not followed.
    pub(super) fn math_penalty(&mut self, n: &mut Natural, next: Option<u8>) -> Vec<Kp> {
        let Some(after) = n.math_seg.as_mut().and_then(|s| s.after.take()) else { return Vec::new() };
        if after == 2 && next.is_none() {
            Self::math_lost(n);
            return Vec::new();
        }
        if after == 3 && next == Some(3) {
            return Vec::new();
        }
        match self.formula_param(if after == 2 { "binoppenalty" } else { "relpenalty" }, Self::int_parameter).flatten()
        {
            Some(p) if p >= INF_PENALTY => Vec::new(),
            Some(p) => vec![Kp::Penalty(p)],
            None => {
                Self::math_lost(n);
                Vec::new()
            }
        }
    }

    /// The formula's piece so far ends at the top of its list, where `items`
    /// follow: the piece goes to the line breaker as a box, then them.
    pub(super) fn math_cut(&mut self, n: &mut Natural, items: &[Kp]) {
        if items.is_empty() || n.script.is_some() {
            return;
        }
        let Some(mut seg) = n.math_seg else { return };
        let (Some(along), Some(h), Some(d)) = (n.along.known(), n.height.known(), n.depth.known()) else {
            return Self::math_lost(n);
        };
        let piece = Kp::boxed(along - seg.start, h, d);
        for &k in std::iter::once(&piece).chain(items) {
            self.kp_push(&mut n.para.items, k);
        }
        (seg.height, seg.depth) = (seg.height.max(h), seg.depth.max(d));
        seg.start = along + items.iter().map(|k| k.width()).sum::<Scaled>();
        n.math_seg = Some(seg);
        (n.height, n.depth) = (Dim::exact(0), Dim::exact(0));
    }

    pub(super) fn math_lost(n: &mut Natural) {
        n.math_lost();
    }

    /// tex.web § 729: a binary atom last in its list is ordinary.
    pub(super) fn end_atoms(&mut self, n: &mut Natural) {
        if let Some(back) = n.math_bin.take() {
            self.take_back(n, back);
            Self::math_lost(n);
        }
    }

    /// The last atom, a binary one, is ordinary: the space `back` before it goes, also
    /// from the line breaker's items, where it is the last thing they hold.
    fn take_back(&mut self, n: &mut Natural, back: Scaled) {
        if back == Scaled::MIN {
            Self::math_lost(n);
            n.along = Dim::ANY;
            return;
        }
        n.along = n.along.reduced_by(Dim::exact(back));
        match &mut n.math_seg {
            Some(seg) if seg.after == Some(2) => (seg.after, seg.start) = (None, seg.start - back),
            _ => return Self::math_lost(n),
        }
        match self.kp_last(n.para.items) {
            Some((Kp::Glue { w, .. }, glued)) if w == back => match self.kp_last(Some(glued)) {
                Some((Kp::Penalty(INF_PENALTY), before)) => n.para.items = Some(before),
                _ => Self::math_lost(n),
            },
            _ if back == 0 => {}
            _ => Self::math_lost(n),
        }
    }

    /// `\mathord` … `\mathinner` in inline math: the next atom's type.
    pub(crate) fn math_comp(&mut self, t: u8) {
        if let Some(n) = &mut *self.natural {
            n.math_pending = Some(t);
        }
    }

    /// tex.web § 1181 `math_fraction`: the list so far becomes the
    /// numerator and the list starts afresh, unless it holds a fraction
    /// already ("Ambiguous"). Parts of characters only are followed.
    pub(super) fn math_fraction(&mut self, by: Sym, at: Span) {
        // tex.web § 1183: the list's group holds `incompleat_noad`; a group in it has none yet.
        let level = Value::Int(self.env.depth() as i64);
        if self.engine_value("fraction") == level {
            self.scratch.ambiguous = true;
            // not prose: TeX's own message
            return self.mode_error(at, "Ambiguous; you need another { and }".into());
        }
        self.set_engine("fraction", level, false);
        let rule = match self.name(self.env.identity(by)) {
            "over" => Some(true),
            "atop" => Some(false),
            _ => None,
        };
        let numerator = self.natural.zip(self.env.nest()).zip(rule).and_then(|((n, nest), rule)| {
            // The list a group began, of characters only: it again in the numerator's style.
            let base = nest.natural.filter(|_| nest.code == Some(group::MATH) && nest.part != SCRIPT_GROUP)?;
            let start = Self::restart(n, base);
            let codes = n.atoms.codes()?;
            (!n.fraction && self.replay(start, codes) == Some([n.along, n.height, n.depth]))
                .then(|| self.atoms_size(codes, Self::part_style(&n, true)))
                .flatten()
                .map(|size| (size, rule, base))
        });
        // A display's fraction that is not followed: no size.
        if numerator.is_none() && self.natural.is_some_and(|n| n.display) {
            *self.natural = None;
        }
        let Some(n) = &mut *self.natural else { return };
        if let Some((size, rule, base)) = numerator {
            // The denominator starts afresh in its style; the group's start comes back at its end.
            let style = Self::part_style(n, false);
            let numerator = Some((size, rule, (n.style, n.display)));
            *n = Natural { numerator, fraction: true, style, display: false, ..Self::restart(*n, base) };
            n.emptied();
            return;
        }
        let (tail, again) = (n.tail, n.fraction);
        n.emptied();
        if again {
            n.tail = std::array::from_fn(|k| tail[k].merge(Last::Empty));
        }
        (n.along, n.height, n.depth) = (Dim::ANY, Dim::ANY, Dim::ANY);
        (n.math_class, n.math_bin, n.math_prev, n.math_box, n.scripted) = (None, None, None, None, None);
        (n.fraction, n.numerator) = (true, None);
    }

    /// tex.web § 702 `num_style`, `denom_style`: text style in a display, else the scripts'. The denominator is cramped.
    fn part_style(n: &Natural, numerator: bool) -> u8 {
        match n.display {
            true => n.style | u8::from(!numerator),
            false => Self::script_style(n.style, numerator),
        }
    }

    /// `n` back at the start of its group's list, which came after `base`: as wide, of no
    /// height or depth yet.
    pub(super) fn restart(n: Natural, base: Natural) -> Natural {
        Natural { along: base.along, height: Dim::exact(0), depth: Dim::exact(0), ..Self::list_start(n) }
    }

    /// `base` with no atom before the next.
    pub(super) fn list_start(base: Natural) -> Natural {
        Natural {
            math_class: None,
            math_bin: None,
            math_prev: None,
            math_pending: None,
            scripted: None,
            script: None,
            math_box: None,
            fraction: false,
            numerator: None,
            atoms: Atoms::default(),
            ..base
        }
    }

    /// The width, height and depth `start` reaches with the characters `codes`.
    pub(super) fn replay(&mut self, start: Natural, codes: &[u16]) -> Option<[Dim; 3]> {
        let saved = self.natural.replace(start);
        for &c in codes {
            self.math_atom(i64::from(c >> 12), i64::from(c >> 8 & 0xf), u32::from(c & 0xff));
        }
        let n = std::mem::replace(&mut *self.natural, saved)?;
        Some([n.along, n.height, n.depth])
    }

    /// tex.web § 720 `clean_box`: the characters `codes` boxed alone in `style`, with the
    /// italic correction of the last (§ 755; `hpack` counts it before the kern is dropped).
    pub(super) fn atoms_size(&mut self, codes: &[u16], style: u8) -> Option<[Scaled; 3]> {
        let start =
            Natural { style, along: Dim::exact(0), height: Dim::exact(0), depth: Dim::exact(0), ..Natural::default() };
        let saved = self.natural.replace(Self::list_start(start));
        for &c in codes {
            self.math_atom(i64::from(c >> 12), i64::from(c >> 8 & 0xf), u32::from(c & 0xff));
        }
        let n = std::mem::replace(&mut *self.natural, saved)?;
        let italic = self.prev_italic(n.math_prev);
        let mut n = n;
        self.end_atoms(&mut n);
        Some([n.along.extended_by(italic).known()?, n.height.known()?, n.depth.known()?])
    }

    /// tex.web §§ 743-748 `make_fraction` without delimiters:
    /// numerator and denominator centred over each other, shifted by the parameters of the
    /// style's size, and a null delimiter at each side. The group's list becomes it alone.
    pub(super) fn close_fraction(&mut self, n: &mut Natural, outer: Option<Natural>) {
        let size = self.fraction_box(n, outer);
        let Some(base) = outer.filter(|_| size.is_some()) else {
            (n.along, n.height, n.depth) = (Dim::ANY, Dim::ANY, Dim::ANY);
            return;
        };
        let [w, h, d] = size.expect("a fraction box");
        let (style, display) = n.numerator.map_or((n.style, n.display), |(.., s)| s);
        *n = Natural { style, display, ..Self::restart(*n, base) };
        n.along = base.along.extended_by(Dim::exact(w));
        (n.height, n.depth) = (Dim::exact(h), Dim::exact(d));
    }

    pub(super) fn fraction_box(&mut self, n: &Natural, outer: Option<Natural>) -> Option<[Scaled; 3]> {
        let ((x, rule, (style, display)), base) = n.numerator.zip(outer)?;
        let codes = n.atoms.codes()?;
        (self.replay(Self::restart(*n, base), codes)? == [n.along, n.height, n.depth]).then_some(())?;
        let z = self.atoms_size(codes, n.style)?;
        use MathParam as P;
        let axis = self.axis_height(style >> 1)?;
        let mut param = |p| self.math_param(p, style_number(style, display));
        let (mut up, mut down) = match rule {
            true => (param(P::FractionNumUp)?, param(P::FractionDenomDown)?),
            false => (param(P::StackNumUp)?, param(P::StackDenomDown)?),
        };
        if rule {
            let delta = half(param(P::FractionRule)?);
            let (above, below) = (param(P::FractionNumVgap)?, param(P::FractionDenomVgap)?);
            up += (above - ((up - x[2]) - (axis + delta))).max(0);
            down += (below - ((axis - delta) - (z[1] - down))).max(0);
        } else {
            let delta = half(param(P::StackVgap)? - ((up - x[2]) - (z[1] - down)));
            if delta > 0 {
                up += delta;
                down += delta;
            }
        }
        // a null delimiter is an empty box centred on the axis (§ 706)
        let null = self.formula_param("nulldelimiterspace", Self::dimen_parameter)?.known()?;
        Some([x[0].max(z[0]) + 2 * null, (x[1] + up).max(axis), (z[2] + down).max(-axis)])
    }

    /// One atom of class `class` from family `fam`, while the list holds
    /// only characters (tex.web §§ 752-755, 764).
    pub(super) fn math_atom(&mut self, class: i64, fam: i64, ch: u32) {
        let Some(mut n) = *self.natural else { return };
        if let Some(sup) = n.script {
            return self.math_script_char(n, sup, fam, ch);
        }
        (n.math_box, n.scripted) = (None, None);
        // tex.web § 1151: a noad is the list's new tail.
        let before = n.tail[0];
        n.pushed(Last::Node(NOAD));
        // An accent's nucleus is the character alone, an ordinary atom (§§ 1151, 1165).
        let accent = n.accent.take();
        if accent.is_some() {
            if n.math_pending.is_some() {
                *self.natural = None;
                return;
            }
            n.atoms.len = u8::MAX;
        }
        let t = if accent.is_some() {
            0
        } else {
            n.math_pending.take().unwrap_or(if class == 7 { 0 } else { class as u8 })
        };
        let by = self.size_font(n.style >> 1);
        let font = self.family_font(by, fam);
        let known = font.and_then(|f| Some((f, self.font_metrics(f)?, self.font_size(f)?)));
        let Some((font, m, z, b)) = known.and_then(|(f, m, z)| Some((f, m.clone(), z, m.char_box(ch, z)?))) else {
            *self.natural = None;
            return;
        };
        // tex.web § 752: a character before one of the same family is text:
        // it kerns with it, and keeps its italic correction only in a font
        // without interword space (§ 755).
        let ord = n.math_class == Some(0);
        match n.math_prev {
            Some(Some((f, pf, left))) => {
                use crate::engine::tfm::{CharBox, LigKern};
                // § 752 looks at the next node only: a penalty or whatsit between the two ends their text.
                let apart = matches!(before, Last::Penalty(_)) || matches!(before, Last::Node(t) if t != NOAD);
                let text = f == fam && ord && t <= 6 && accent.is_none() && !apart;
                let step = if text { m.lig_kern(left, ch, z) } else { None };
                // tex.web § 753, `=:`: the ligature takes the place of the character before, this
                // one is gone, and the ligature is looked at again with what follows (`ff` then `i`).
                // Its box in place of the old one: the list's height and depth stay exact where
                // it is no lower than what it replaces.
                if let Some(LigKern::Lig { op: 0, char: lig }) = step {
                    let fits = |(old, new): &(CharBox, CharBox)| new.height >= old.height && new.depth >= old.depth;
                    // What may stand between them (a whatsit or nothing) leaves it open.
                    let next = pf == font && before == Last::Node(NOAD);
                    let boxes = m.char_box(left, z).zip(m.char_box(lig, z)).filter(|b| next && fits(b));
                    let Some((old, new)) = boxes else {
                        *self.natural = None;
                        return;
                    };
                    n.atoms.ligature(lig);
                    n.along = n.along.reduced_by(Dim::exact(old.width)).extended_by(Dim::exact(new.width));
                    (n.height, n.depth) = (n.height.max(Dim::exact(new.height)), n.depth.max(Dim::exact(new.depth)));
                    n.math_prev = Some(Some((fam, font, lig)));
                    *self.natural = Some(n);
                    return;
                }
                n.along = n.along.extended_by(self.math_italic(pf, left, text));
                match step {
                    Some(LigKern::Kern(k)) => n.along = n.along.extended_by(Dim::exact(k)),
                    // The other ligatures keep one or both characters (§ 753): not followed.
                    Some(LigKern::Lig { .. }) => {
                        *self.natural = None;
                        return;
                    }
                    None => {}
                }
            }
            Some(None) => n.along = Dim::ANY,
            None => {}
        }
        let space = self.begin_atom(&mut n, t);
        n.along = n.along.extended_by(space);
        if t == 1 {
            n.atoms.push(t, fam, ch);
            *self.natural = self.math_op(n, &m, z, ch);
            return;
        }
        let (mut size, mut prev) = ([b.width, b.height, b.depth], Some((fam, font, ch)));
        n.atoms.push(t, fam, ch);
        if let Some(a) = accent {
            let italic = self.math_italic(font, ch, false).known();
            let x = italic.map(|i| [b.width + i, b.height.max(0), b.depth.max(0)]);
            let Some(over) = x.and_then(|x| self.over_box(n.style, n.display, a, x)) else {
                *self.natural = None;
                return;
            };
            // The accent sits on the character; a radical's box takes its place (§ 737).
            (size, prev) = match a & RADICAL {
                0 => ([b.width, over[1].max(b.height), b.depth], Some((ACCENTED, font, ch))),
                _ => (over, None),
            };
        }
        n.along = n.along.extended_by(Dim::exact(size[0]));
        n.height = n.height.max(Dim::exact(size[1]));
        n.depth = n.depth.max(Dim::exact(size[2]));
        n.math_prev = prev.map(Some);
        n.math_box = prev.is_none().then_some(Nucleus::plain(size[1], size[2]));
        *self.natural = Some(n);
    }

    /// `\mathaccent` (tex.web § 1165): its character, from `\fam` for class 7, waits for
    /// its nucleus. `\radical` (§ 1163): its delimiter does, marked [`RADICAL`].
    pub(crate) fn math_accent(&mut self, code: Option<i64>, accent: bool) {
        let Some(mut n) = *self.natural else { return };
        if !accent {
            let waits = n.script.is_none() && n.accent.is_none() && n.math_pending.is_none();
            n.accent = code.filter(|c| waits && (0..1 << 27).contains(c)).map(|c| RADICAL | (c & 0xff_ffff) as u32);
            *self.natural = n.accent.map(|_| n);
            return;
        }
        let fam = self.intern("fam");
        let fam = match (code, self.env.value(fam)) {
            (Some(c), Value::Int(f)) if c >> 12 == 7 && (0..16).contains(&f) => Some(f),
            (Some(c), Value::Int(_)) => Some(c >> 8 & 0xf),
            (Some(c), _) if c >> 12 != 7 => Some(c >> 8 & 0xf),
            _ => None,
        };
        match (code.filter(|c| (0..0x8000).contains(c)), fam) {
            (Some(c), Some(f)) if n.script.is_none() && n.accent.is_none() && n.math_pending.is_none() => {
                n.accent = Some((f as u32) << 8 | (c & 0xff) as u32);
                *self.natural = Some(n);
            }
            _ => *self.natural = None,
        }
    }

    /// Accent over a cramped nucleus `x` (width, height, depth) in `style`: its size.
    /// tex.web § 738 `make_math_accent`: the largest successor no wider, set on the nucleus less
    /// the smaller of its height and the accent font's x-height. A character nucleus keeps its
    /// scripts below the accent (the swap), which this does not depend on. The character takes
    /// its italic correction before the next atom (§ 752).
    /// § 737 `make_radical` ([`RADICAL`]): the covering delimiter, its clearance and the rule,
    /// raised to hang from a rule as thick as the sign is high.
    pub(super) fn over_box(&mut self, style: u8, display: bool, code: u32, x: [Scaled; 3]) -> Option<[Scaled; 3]> {
        let [w, h, d] = x;
        let by = self.size_font(style >> 1);
        if code == UNKNOWN_CODE {
            return None;
        }
        if code & RADICAL != 0 {
            use MathParam as P;
            let style_no = style_number(style, display);
            let mut clr = self.math_param(P::RadicalVgap, style_no)?;
            // An old font's rule is as thick as the sign is high; LuaTeX's takes a given one.
            let given = match self.math_param_given(P::RadicalRule, style_no) {
                true => Some(self.math_param(P::RadicalRule, style_no)?),
                false => None,
            };
            let v = h + d + clr + given.map_or_else(|| self.math_param(P::FractionRule, style_no), Some)?;
            let [yw, yh, yd] = self.var_delimiter(code & !RADICAL, style >> 1, [v, v], false)?.map(Dim::known);
            let (yw, yh, yd) = (yw?, yh?, yd?);
            let rule = given.unwrap_or(yh);
            let kern =
                if self.out.plugins.engine.has_luatex() { self.math_param(P::RadicalKern, style_no)? } else { yh };
            let yd = yd + yh - rule;
            clr += half((yd - (h + d + clr)).max(0));
            return Some([yw + w.max(0), (h + clr + rule + kern.max(0)).max(0), (yd - h - clr).max(d)]);
        }
        let f = self.family_font(by, i64::from(code >> 8 & 0xf))?;
        let (m, at) = (self.font_metrics(f)?, self.font_size(f)?);
        let mut c = Some(code & 0xff).filter(|&c| m.has_char(c))?;
        for _ in 0..CHAIN {
            match m.successor(c).filter(|&y| m.has_char(y)) {
                Some(y) if m.char_box(y, at)?.width <= w => c = y,
                _ => break,
            }
        }
        let x_height = self.font_dimen(f, 5)?.as_dimen()?;
        let b = m.char_box(c, at)?;
        Some([w, (b.height + b.depth - h.min(x_height) + h).max(h), d])
    }

    /// The end of an accent's `{…}` nucleus (tex.web § 1186): one character alone is that
    /// character; any other list is a box, which a script sits on.
    pub(super) fn close_accent_group(&mut self, mut inner: Natural, mut outer: Natural) -> Option<Natural> {
        let accent = outer.accent.take()?;
        let single = accent & RADICAL == 0
            && inner.tail[0] == Last::Node(NOAD)
            && inner.tail[1] == Last::Empty
            && matches!(inner.math_prev, Some(Some(_)))
            && inner.atoms.codes().is_some_and(|c| c.len() == 1 && c[0] >> 12 == 0);
        if inner.script.is_some() || inner.fraction {
            return None;
        }
        let italic = self.prev_italic(inner.math_prev);
        self.end_atoms(&mut inner);
        let w = inner.along.extended_by(italic).known()?;
        let (h, d) = (inner.height.known()?, inner.depth.known()?);
        let [w, top, d] = self.over_box(outer.style, outer.display, accent, [w, h, d])?;
        outer.along = outer.along.extended_by(if single { inner.along } else { Dim::exact(w) });
        outer.depth = outer.depth.max(Dim::exact(d));
        outer.height = outer.height.max(Dim::exact(top));
        outer.math_prev = match inner.math_prev {
            Some(Some((_, font, ch))) if single => Some(Some((ACCENTED, font, ch))),
            _ => None,
        };
        outer.math_box = (!single).then_some(Nucleus::plain(top, d));
        outer.atoms.len = u8::MAX;
        Some(outer)
    }

    /// tex.web §§ 760-762 `make_left_right` at `\right`: the delimiters sized to the list
    /// `inner` holds, around it, as one inner atom of the list `outer`.
    pub(super) fn left_right(&mut self, mut inner: Natural, outer: Natural, right: u32) -> Option<Natural> {
        let (left, size) = inner.left.filter(|_| inner.script.is_none() && inner.math_pending.is_none())?;
        let italic = self.prev_italic(inner.math_prev);
        let space = self.begin_atom(&mut inner, 5);
        let axis = self.axis_height(size)?;
        let factor = self.formula_param("delimiterfactor", Self::int_parameter)??;
        let shortfall = self.formula_param("delimitershortfall", Self::dimen_parameter)?.known()?;
        // § 762: the delimiters reach as far from the axis as the list, `\delimiterfactor`
        // per mille of it, or that less twice `\delimitershortfall`.
        let reach = |h: Scaled, d: Scaled| {
            let delta1 = (h - axis).max(d + axis);
            (delta1 / 500 * factor).max(2 * delta1 - shortfall)
        };
        let (h, d) = (inner.height, inner.depth);
        let v = [reach(h.lo, d.lo), reach(h.hi, d.hi)];
        let [l, r] = [left, right].map(|c| self.var_delimiter(c, size, v, true));
        let (l, r) = (l?, r?);
        let mut n = outer;
        n.along =
            n.along.extended_by(l[0]).extended_by(inner.along).extended_by(italic).extended_by(space).extended_by(r[0]);
        let height = h.max(l[1]).max(r[1]);
        let depth = d.max(l[2]).max(r[2]);
        (n.height, n.depth) = (n.height.max(height), n.depth.max(depth));
        n.math_box = height.known().zip(depth.known()).map(|(h, d)| Nucleus::plain(h, d));
        Some(n)
    }

    /// tex.web § 703 `axis_height` of math size `size`.
    pub(super) fn axis_height(&mut self, size: u8) -> Option<Scaled> {
        self.math_param(MathParam::Axis, style_number(2 * size, false))
    }

    /// tex.web §§ 706-714 `var_delimiter`: delimiter `code`'s box in math size `size`, centred
    /// on the axis: its width, height and depth in the list. The box is the first variant at
    /// least `v` high and deep, its small one then its large one, each from the size's font
    /// down to the text font along its successors; else an extensible one built to `v`, else
    /// the largest. `v` an interval: every box a length of it takes, hulled. Not `centred`: the
    /// box as it is, for a radical to raise (§ 737).
    pub(super) fn var_delimiter(&mut self, code: u32, size: u8, v: [Scaled; 2], centred: bool) -> Option<[Dim; 3]> {
        if code == UNKNOWN_CODE || v[1] > crate::engine::value::MAX_DIMEN {
            return None;
        }
        // the variants, each larger than all before, up to the first extensible one
        let (mut tried, mut ext) = (Vec::new(), None);
        'search: for (z, x) in [(code >> 20 & 0xf, code >> 12 & 0xff), (code >> 8 & 0xf, code & 0xff)] {
            if z == 0 && x == 0 {
                continue;
            }
            for s in (0..=size).rev() {
                let by = self.size_font(s);
                let g = self.family_font(by, i64::from(z))?;
                if g == 0 {
                    continue;
                }
                let (m, at) = (self.font_metrics(g)?, self.font_size(g)?);
                let mut y = Some(x);
                for _ in 0..CHAIN {
                    let Some(c) = y.filter(|&c| m.has_char(c)) else { break };
                    if let Some(recipe) = m.extensible(c) {
                        ext = Some((m.clone(), at, recipe));
                        break 'search;
                    }
                    let b = m.char_box(c, at)?;
                    let u = b.height + b.depth;
                    if u > tried.last().map_or(0, |t: &(Scaled, _)| t.0) {
                        tried.push((u, b));
                        if u >= v[1] {
                            break 'search;
                        }
                    }
                    y = m.successor(c);
                }
            }
        }
        let axis = self.axis_height(size)?;
        let centred = |w: Scaled, h: Scaled, d: Scaled| {
            let shift = if centred { half(h - d) - axis } else { 0 };
            [w, h - shift, d + shift]
        };
        let mut boxes = Vec::new();
        for (i, &(u, b)) in tried.iter().enumerate() {
            let below = if i == 0 { Scaled::MIN } else { tried[i - 1].0 };
            if u >= v[0] && below < v[1] {
                boxes.push(centred(b.width + b.italic, b.height, b.depth));
            }
        }
        let largest = tried.last().map_or(Scaled::MIN, |t| t.0);
        if v[1] > largest {
            match &ext {
                Some((m, at, recipe)) => {
                    for v in [v[0].max(largest.saturating_add(1)), v[1]] {
                        let [w, h, d] = Self::extensible(m, *at, *recipe, v)?;
                        boxes.push(centred(w, h, d));
                    }
                }
                None => match tried.last() {
                    Some(&(_, b)) => boxes.push(centred(b.width + b.italic, b.height, b.depth)),
                    None => {
                        let null = self.formula_param("nulldelimiterspace", Self::dimen_parameter)?.known()?;
                        boxes.push(centred(null, 0, 0));
                    }
                },
            }
        }
        let hull = |k: usize| {
            let lo = boxes.iter().map(|b| b[k]).min()?;
            Some(Dim::range(lo, boxes.iter().map(|b| b[k]).max()?))
        };
        Some([hull(0)?, hull(1)?, hull(2)?])
    }

    /// tex.web §§ 713-714: the extensible delimiter of `c` built to at least `v`: its pieces
    /// bottom to top, the repeated one as often on each side of a middle one. Its width, and the
    /// height of the top piece with the rest below.
    pub(super) fn extensible(
        m: &crate::engine::tfm::Metrics,
        at: Scaled,
        recipe: [u8; 4],
        v: Scaled,
    ) -> Option<[Scaled; 3]> {
        let [top, mid, bot, rep] = recipe.map(u32::from);
        let piece = |c: u32| m.char_box(c, at);
        let r = piece(rep)?;
        let width = r.width + r.italic;
        let u = r.height + r.depth;
        let mut w = 0;
        for p in [bot, mid, top].into_iter().filter(|&p| p != 0) {
            let b = piece(p)?;
            w += b.height + b.depth;
        }
        // § 714: each repetition adds `u`, twice with a middle piece
        let step = if mid != 0 { 2 * u } else { u };
        let n = if u > 0 && w < v { (v - w + step - 1) / step } else { 0 };
        w += n * step;
        let last = if top != 0 {
            top
        } else if mid != 0 && n == 0 {
            mid
        } else if n > 0 {
            rep
        } else if bot != 0 {
            bot
        } else {
            return Some([width, 0, w]);
        };
        let height = piece(last)?.height;
        Some([width, height, w - height])
    }

    /// tex.web § 749 `make_op`: an operator character, in display style its successor, boxed
    /// with its italic correction and centred on the axis. In display style it takes limits
    /// (§ 750), which its scripts build.
    pub(super) fn math_op(
        &mut self,
        mut n: Natural,
        m: &crate::engine::tfm::Metrics,
        z: Scaled,
        ch: u32,
    ) -> Option<Natural> {
        // LuaTeX: a given `\Umathoperatorsize` picks a variant as a delimiter of that size.
        if n.display && self.math_param_given(MathParam::OperatorSize, style_number(n.style, true)) {
            return None;
        }
        let ch = m.successor(ch).filter(|&c| n.display && m.has_char(c)).unwrap_or(ch);
        let b = m.char_box(ch, z)?;
        let axis = self.axis_height(n.style >> 1)?;
        // `clean_box` hpacks the character and its italic kern from zero (§ 720).
        let (w, h, d) = (b.width + b.italic, b.height.max(0), b.depth.max(0));
        let shift = half(h - d) - axis;
        let before = [n.along, n.height, n.depth];
        n.along = n.along.extended_by(Dim::exact(w));
        n.height = n.height.max(Dim::exact(h - shift));
        n.depth = n.depth.max(Dim::exact(d + shift));
        n.math_prev = None;
        let op = Op { italic: b.italic, width: w, limits: n.display, before };
        n.math_box = Some(Nucleus { height: (h - shift).max(0), depth: (d + shift).max(0), op: Some(op) });
        Some(n)
    }

    /// tex.web §§ 749, 1186: `\mathop{…}` closed onto `outer`. One ordinary character `alone`
    /// is the operator character itself ([`Machine::math_op`]). Any other list is a box `width`
    /// wide with no italic correction: it stays where the list set it and takes limits.
    pub(super) fn op_group(
        &mut self,
        mut n: Natural,
        outer: &Natural,
        alone: Option<(i64, u32, u32)>,
        width: Option<Scaled>,
    ) -> Option<Natural> {
        let before = [outer.along, outer.height, outer.depth];
        if let Some((_, font, ch)) = alone {
            let (m, z) = (self.font_metrics(font)?, self.font_size(font)?);
            [n.along, n.height, n.depth] = before;
            return self.math_op(n, &m, z, ch);
        }
        if let (Some(b), Some(width)) = (n.math_box.as_mut(), width) {
            b.op = Some(Op { italic: 0, width, limits: n.display, before });
        }
        Some(n)
    }

    /// What the tail of the math list is now, the list itself as it was.
    pub(super) fn set_noad(&mut self, tail: u16) {
        *self.material = *self.material & !NOAD_BITS | tail;
    }

    /// The atom just set is one of math class `class`, `None` where that is not known. An operand's class counts for
    /// nothing (tex.web § 1151): its atom is no operator already, or has the script it is.
    fn tail_class(&mut self, class: Option<i64>) {
        if *self.material & NOAD_BITS == BARE && class.is_none_or(|c| c == 1) {
            self.set_noad(if class.is_some() { BARE & !NO_OP | OP } else { BARE | OP });
        }
    }

    /// tex.web §§ 1151-1193: the tail the command `token` leaves on the math list, also where the list's size is not
    /// followed. What appends nothing leaves it, an atom takes its place, and so does any other node.
    pub(crate) fn tail_moves(&mut self, token: Token) {
        use crate::engine::builtins::{CodeTable, Primitive as P, Syntax as S, Typeset, UMath, math_code_is_active};
        use crate::engine::tex::RegKind;
        let engine = self.out.plugins.engine;
        let char_class = |m: &mut Self, c: Option<char>| match c.and_then(|c| m.char_code_known(CodeTable::Math, c)) {
            // its active character is read next
            Some(code) if math_code_is_active(code, engine) => {}
            code => {
                m.set_noad(BARE);
                m.tail_class(code.map(|c| match engine.has_unicode_math() {
                    true => crate::engine::builtins::split_math_code(c, engine).0,
                    false => c >> 12 & 7,
                }));
            }
        };
        match self.category_of(token) {
            Some(Catcode::Letter | Catcode::Other) => {
                let c = self.typeset_code(token).and_then(char::from_u32);
                return char_class(self, c);
            }
            Some(Catcode::Begin) => return self.set_noad(BARE),
            Some(Catcode::Active) | None => {}
            Some(_) => return,
        }
        let Some(sym) = token.cs().or_else(|| self.active_cs(token)) else { return };
        match self.env.meaning(sym) {
            Meaning::Undefined if !self.may_be_defined(sym) => {}
            meaning if self.expandable_meaning(&meaning) => {}
            Meaning::Primitive(p)
                if crate::engine::builtins::assignment(p)
                    || self.appends_nothing(p)
                    || matches!(
                        p,
                        P::Prefix(_)
                            | P::BeginGroup
                            | P::EndGroup
                            | P::Relax
                            | P::Message { .. }
                            | P::Defer(_)
                            | P::IgnoreSpaces
                            | P::OpenIn
                            | P::CloseIn
                            | P::CaseShift(_)
                            | P::Command(S::Limits | S::Deferred | S::MathOption | S::Show | S::UMath(UMath::Script { .. }))
                            // § 1105: an atom is no glue, kern or penalty, and stays.
                            | P::Typeset(Typeset::Plain)
                            // § 1110: in math nothing is unboxed.
                            | P::Mode(ModeCmd::Horizontal(Material::Unpackage { .. }))
                    ) => {}
            Meaning::Primitive(P::Command(S::MathComp(1))) => self.set_noad(BARE & !NO_OP | OP),
            Meaning::Register(RegKind::Char, _) => {
                let c = self.env.value(sym).as_int().and_then(|c| char::from_u32(c as u32));
                char_class(self, c);
            }
            Meaning::Register(RegKind::UMathChar, _) => {
                self.set_noad(BARE);
                let code = self.env.value(sym).as_int();
                self.tail_class(code.map(|c| crate::engine::builtins::split_math_code(c, engine).0));
            }
            // [`Machine::math_code_char`] adds its class
            Meaning::Register(RegKind::MathChar, _) => self.set_noad(BARE),
            Meaning::Register(..) => {}
            Meaning::Unknown | Meaning::Undefined => *self.material |= BARE | OP,
            _ => self.set_noad(BARE),
        }
    }

    /// Whether the noad a script comes to has one of its kind already: surely, perhaps (`None`) or not (tex.web
    /// §§ 1176-1177). It has one now, or the new noad does that TeX starts after its error.
    pub(crate) fn tail_scripted(&mut self, sup: bool) -> Option<bool> {
        let (has, lacks) = if sup { (SUP, NO_SUP) } else { (SUB, NO_SUB) };
        let tail = *self.material & NOAD_BITS;
        let double = match (tail & has != 0, tail & lacks != 0) {
            (true, false) => Some(true),
            (true, true) => None,
            _ => Some(false),
        };
        let on = if double == Some(true) || tail == 0 { BARE } else { tail };
        self.set_noad(on & !lacks | has);
        double
    }

    /// tex.web § 1159: `\limits`, `\nolimits` or `\displaylimits` (`None`) on the operator
    /// just set; on anything else an error, whose size satex does not follow.
    pub(crate) fn math_limits(&mut self, limits: Option<bool>, span: Span) {
        let text = "Limit controls must follow a math operator";
        match *self.material & (OP | NO_OP) {
            OP => {}
            tail if tail & OP == 0 => self.diagnose(Code::MisplacedLimits, span, text.into()),
            _ => self.possible_tex_error(text, span),
        }
        let Some(mut n) = *self.natural else { return };
        match n.math_box.as_mut().and_then(|b| b.op.as_mut()) {
            Some(op) if n.script.is_none() && n.scripted.is_none() => {
                op.limits = limits.unwrap_or(n.display);
                *self.natural = Some(n);
            }
            _ => *self.natural = None,
        }
    }

    /// tex.web §§ 1151-1155: the class, family and position of a math
    /// character, the family of a variable one from `\fam` where that is one.
    pub(super) fn math_class(&mut self, c: u32) -> Option<(i64, i64, u32)> {
        let code = char::from_u32(c).and_then(|ch| self.char_code_known(crate::engine::builtins::CodeTable::Math, ch));
        let engine = self.out.plugins.engine;
        let code = code.filter(|&v| v >= 0 && !crate::engine::builtins::math_code_is_active(v, engine))?;
        let (class, fam, ch) = match engine.has_unicode_math() {
            true => crate::engine::builtins::split_math_code(code, engine),
            false => (code >> 12, (code >> 8) & 0xf, code & 0xff),
        };
        let ch = ch as u32;
        if class != 7 {
            return Some((class, fam, ch));
        }
        let sym = self.intern("fam");
        match self.env.value(sym) {
            Value::Int(f) if (0..if engine.has_unicode_math() { 256 } else { 16 }).contains(&f) => Some((class, f, ch)),
            Value::Int(_) => Some((class, fam, ch)),
            _ => None,
        }
    }

    /// tex.web § 1176: `^` or `_` after a character in inline math. Its
    /// script is the next character; anything else loses the size. `double`: the noad has one of
    /// this kind ([`Machine::tail_scripted`]), and a new empty noad starts (§ 1177).
    pub(crate) fn math_script(&mut self, sup: bool, double: bool) {
        if let Some(mut n) = self.natural.filter(|_| double) {
            self.next_atom(&mut n);
            (n.math_box, n.script, n.scripted) = (Some(Nucleus::plain(0, 0)), Some(sup), None);
            *self.natural = Some(n);
            return;
        }
        match *self.natural {
            Some(mut n)
                if (matches!(n.math_prev, Some(Some(_)))
                    || (n.math_prev.is_none() && n.math_box.is_some())
                    || n.scripted.is_some_and(|r| r.after == n.along && r.sup != sup))
                    && n.script.is_none() =>
            {
                n.script = Some(sup);
                *self.natural = Some(n);
            }
            // § 1176: no noad to take it: a new one, its nucleus empty, an
            // empty box for the script's shifts (§ 756). A noad whose nucleus is not followed
            // loses the size.
            Some(mut n)
                if n.math_prev.is_none()
                    && n.math_box.is_none()
                    && n.scripted.is_none()
                    && n.script.is_none()
                    && n.tail[0] != Last::Node(NOAD) =>
            {
                self.next_atom(&mut n);
                n.math_box = Some(Nucleus::plain(0, 0));
                n.script = Some(sup);
                *self.natural = Some(n);
            }
            _ => *self.natural = None,
        }
    }

    /// A `^` or `_` in math, any style: where its script begins, for a view.
    pub(crate) fn note_script(&mut self, sup: bool) {
        if self.package().is_none() && !self.reading_format() {
            self.script_pending = Some(sup);
            crate::analysis::observe::align(self, crate::analysis::facts::Align::Script(sup));
        }
    }

    /// The style of a script in `style` (tex.web § 702): one size down, to
    /// scriptscript at most, and cramped for a subscript.
    pub(super) fn script_style(style: u8, sup: bool) -> u8 {
        let size = ((style >> 1) + 1).min(2);
        size * 2 + if sup { style & 1 } else { 1 }
    }

    /// The name of the font table (`\textfont` …) of math size `size`.
    pub(crate) fn size_font(&mut self, size: u8) -> Sym {
        self.intern(["textfont", "scriptfont", "scriptscriptfont"][usize::from(size.min(2))])
    }

    /// tex.web §§ 755-758: a character as the one script of a nucleus, set in the font of the size below it.
    /// Its class counts for nothing: § 1151 keeps only family and character, and § 720 sets them as an Ord.
    pub(super) fn math_script_char(&mut self, n: Natural, sup: bool, fam: i64, c: u32) {
        let by = self.size_font(((n.style >> 1) + 1).min(2));
        let script = self.family_font(by, fam).and_then(|f| self.font_metrics(f)?.char_box(c, self.font_size(f)?));
        let Some(b) = script else {
            *self.natural = None;
            return;
        };
        let (w, h, d) = (b.width + b.italic, b.height.max(0), b.depth.max(0));
        self.place_script(n, sup, w, h, d);
    }

    /// The end of a `{…}` script: the list it held, boxed.
    pub(super) fn close_script_group(&mut self, outer: Natural) {
        let Some(mut n) = self.natural.filter(|n| n.script.is_none()) else {
            *self.natural = None;
            return;
        };
        let italic = self.prev_italic(n.math_prev);
        self.end_atoms(&mut n);
        let size = n.along.extended_by(italic).known().zip(n.height.known()).zip(n.depth.known());
        match (size, outer.script) {
            (Some(((w, h), d)), Some(sup)) => self.place_script(outer, sup, w, h, d),
            _ => *self.natural = None,
        }
    }

    /// tex.web §§ 756-759: a script box of this size set after the nucleus
    /// of `n`, a character or a box, with its italic correction (but for a
    /// subscript alone) and `\scriptspace` (§ 720), shifted by the
    /// parameters of the math fonts of the nucleus' size. A script of the
    /// other kind after one sets both in a column.
    pub(super) fn place_script(&mut self, mut n: Natural, sup: bool, w: Scaled, height: Scaled, depth: Scaled) {
        let mut size = [[w, height, depth]; 2];
        let mut flip = None;
        if let Some(r) = n.scripted.filter(|r| r.after == n.along && r.sup != sup) {
            (n.along, n.height, n.depth) = (r.before[0], r.before[1], r.before[2]);
            (n.math_prev, n.math_box) = (r.prev, r.boxed);
            size[usize::from(r.sup)] = r.size;
            flip = Some(r.sup);
        }
        let record = Scripted {
            sup,
            size: size[usize::from(sup)],
            before: [n.along, n.height, n.depth],
            after: n.along,
            prev: n.math_prev,
            boxed: n.math_box,
        };
        // A character nucleus, or a box one sitting the script by the
        // script font's drops (tex.web § 756).
        let char_nucleus = match (n.math_prev, n.math_box) {
            (Some(Some((_, nucleus, left))), _) => Some((nucleus, left)),
            (None, Some(_)) => None,
            _ => {
                *self.natural = None;
                return;
            }
        };
        // mlist.c `make_scripts`: another mode sets scripts at fixed shifts.
        if self.out.plugins.engine.has_luatex() && self.int_parameter("mathscriptsmode") != Some(0) {
            *self.natural = None;
            return;
        }
        use MathParam as P;
        let style = style_number(n.style, n.display);
        let op = n.math_box.and_then(|b| b.op).filter(|_| char_nucleus.is_none());
        if let Some(op) = op.filter(|o| o.limits) {
            let present = [flip.is_some() || !sup, flip.is_some() || sup];
            let nucleus = n.math_box.expect("an operator nucleus");
            return self.place_limits(n, nucleus, op, size, present, record);
        }
        let drops = match n.math_box {
            Some(Nucleus { height: bh, depth: bd, .. }) if char_nucleus.is_none() => {
                let drops = [P::SupShiftDrop, P::SubShiftDrop].map(|p| self.math_param(p, style));
                let [Some(sup_drop), Some(sub_drop)] = drops else {
                    *self.natural = None;
                    return;
                };
                (bh - sup_drop, bd + sub_drop)
            }
            _ => (0, 0),
        };
        // The shifts and the limits to them (§§ 757-759), the shift down beside a superscript
        // another one.
        let both = flip.is_some();
        let down = if both { P::SubSupShiftDown } else { P::SubShiftDown };
        let params = [P::SupShiftUp, down, P::SupBottomMin, P::SubTopMax, P::SubSupVgap, P::SupSubBottomMax]
            .map(|p| self.math_param(p, style));
        let [Some(up), Some(down), Some(bottom_min), Some(top_max), Some(vgap), Some(bottom_max)] = params else {
            *self.natural = None;
            return;
        };
        let (sup_box, sub_box) = (size[1], size[0]);
        let delta = match (char_nucleus, op) {
            (Some((nucleus, left)), _) => self.math_italic(nucleus, left, false),
            (_, Some(op)) => Dim::exact(op.italic),
            _ => Dim::exact(0),
        };
        let ss = self.script_space(style);
        let mut shift_up = drops.0.max(up).max(sup_box[2] + bottom_min);
        let mut shift_down = drops.1.max(down);
        let mut cols = Dim::exact(w);
        if both {
            let gap = (shift_up - sup_box[2]) - (sub_box[1] - shift_down);
            if gap < vgap {
                shift_down = vgap - (shift_up - sup_box[2]) + sub_box[1];
                let psi = bottom_max - (shift_up - sup_box[2]);
                if psi > 0 {
                    shift_up += psi;
                    shift_down -= psi;
                }
            }
            cols = Dim::exact(sub_box[0]).max(delta.extended_by(Dim::exact(sup_box[0])));
        } else {
            shift_down = shift_down.max(height - top_max);
        }
        let (h, d) = match (both, sup) {
            (true, _) => (sup_box[1] + shift_up, sub_box[2] + shift_down),
            (_, true) => (height + shift_up, depth - shift_up),
            _ => (height - shift_down, depth + shift_down),
        };
        // A character's italic correction is a kern only before a superscript alone (§ 755);
        // an operator's box loses it before a subscript (§ 749).
        match op {
            None if sup && !both => n.along = n.along.extended_by(delta),
            Some(op) if !sup || both => n.along = n.along.reduced_by(Dim::exact(op.italic)),
            _ => {}
        }
        n.along = n.along.extended_by(cols).extended_by(ss);
        n.height = n.height.max(Dim::exact(h));
        n.depth = n.depth.max(Dim::exact(d));
        (n.math_prev, n.script, n.math_box) = (None, None, None);
        n.scripted = (!both).then_some(Scripted { after: n.along, ..record });
        *self.natural = Some(n);
    }

    /// tex.web §§ 750-751: an operator's limits, the superscript above it and the subscript
    /// below, each `clean_box`ed and centred in a column as wide as the widest, kept apart by
    /// `big_op_spacing1` … `big_op_spacing5` (family 3's parameters 9-13). The column replaces
    /// the operator in the list.
    pub(super) fn place_limits(
        &mut self,
        mut n: Natural,
        y: Nucleus,
        op: Op,
        size: [[Scaled; 3]; 2],
        present: [bool; 2],
        record: Scripted,
    ) {
        use MathParam as P;
        let gaps = [
            P::LimitAboveVgap,
            P::LimitBelowVgap,
            P::LimitAboveBgap,
            P::LimitBelowBgap,
            P::LimitAboveKern,
            P::LimitBelowKern,
        ];
        let gaps = gaps.map(|p| self.math_param(p, style_number(n.style, n.display)));
        let [Some(s1), Some(s2), Some(s3), Some(s4), Some(above), Some(below)] = gaps else {
            *self.natural = None;
            return;
        };
        let ([zw, zh, zd], [xw, xh, xd]) = (size[0], size[1]);
        let mut width = op.width;
        let (mut height, mut depth) = (y.height, y.depth);
        if present[1] {
            width = width.max(xw);
            height += above + xh + xd + (s3 - xd).max(s1);
        }
        if present[0] {
            width = width.max(zw);
            depth += below + zh + zd + (s4 - zh).max(s2);
        }
        let [along, h, d] = op.before;
        let after = along.extended_by(Dim::exact(width));
        (n.along, n.height, n.depth) = (after, h.max(Dim::exact(height)), d.max(Dim::exact(depth)));
        (n.math_prev, n.script, n.math_box) = (None, None, None);
        let both = present[0] && present[1];
        n.scripted = (!both).then_some(Scripted { after, ..record });
        *self.natural = Some(n);
    }
}
