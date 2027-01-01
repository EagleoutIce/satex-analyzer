//! Display and inline math: atoms, fractions, delimiters, scripts.

use super::*;
use crate::code::Code;
use crate::engine::commands::Key;
use crate::engine::linebreak::{End, Kind, Kp, Loose};
use crate::engine::umath::{MathParam, size_style, style_number};

const CHAIN: usize = 256;

/// Read by tex.web's `mlist_to_hlist` at the formula's end (§§ 719-767), not where the atom needing them is met
/// ([`Machine::formula_param`]).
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

/// Beside the bits of [`Machine::font_bit`].
const UNSEEN_BOX: i64 = 1 << 48;
/// The last box, until its ends are told ([`Machine::formula_box_ends`]).
const LAST_BOX: i64 = 1 << 49;
/// How far the characters at the ends of the formula's boxes protrude at the left and at the right.
const FORMULA_ENDS: [&str; 2] = ["math.left", "math.right"];

impl Machine<'_> {
    pub(super) fn formula_depth(&self) -> usize {
        self.env.nests().filter(|n| n.is_some_and(|n| n.code == Some(group::MATH_SHIFT))).count()
    }

    pub(super) fn formula_opens(&mut self) {
        let depth = self.formula_depth();
        for (key, none) in [("math.reads", Value::Int(0)), ("math.fonts", Value::Int(0))]
            .into_iter()
            .chain(FORMULA_ENDS.map(|side| (side, Value::Dimen(0))))
        {
            let sym = self.engine_sym_fmt(format_args!("{key}.{depth}"));
            self.env.set_value(sym, none, true);
        }
    }

    /// The font of a family as a formula is set in it: noted, so that only a change of a font already read counts.
    pub(crate) fn formula_font(&mut self, by: Sym, family: i64) -> Option<u32> {
        self.formula_holds(self.font_bit(by, family));
        self.family_font(by, family)
    }

    pub(super) fn formula_holds(&mut self, bit: i64) {
        let depth = self.formula_depth();
        if depth > 0 {
            let key = self.engine_sym_fmt(format_args!("math.fonts.{depth}"));
            if let Some(bits) = self.env.value(key).as_int().filter(|bits| bits & bit == 0) {
                self.env.set_value(key, Value::Int(bits | bit), true);
            }
        }
    }

    pub(super) fn formula_takes_box(&mut self) {
        let key = self.engine_sym_fmt(format_args!("math.fonts.{}", self.formula_depth()));
        let more = self.env.value(key).as_int().is_some_and(|bits| bits & LAST_BOX != 0);
        self.formula_holds(if more { UNSEEN_BOX } else { LAST_BOX });
    }

    /// The box just put into the formula ends so.
    pub(super) fn formula_box_ends(&mut self, ends: [End; 2]) {
        let mut spans = [Some([0; 2]); 2];
        for (side, end) in ends.into_iter().enumerate() {
            spans[side] = match end {
                End::Bare | End::Empty => Some([0; 2]),
                End::Within(lo, hi) => Some([lo, hi]),
                End::Char(font, c, crate::engine::linebreak::LIG_NONE) => {
                    self.protrusion(font, c, side).map(|w| [w.min(0), w.max(0)])
                }
                _ => None,
            };
        }
        let [Some(left), Some(right)] = spans else { return };
        let depth = self.formula_depth();
        let key = self.engine_sym_fmt(format_args!("math.fonts.{depth}"));
        let Some(bits) = self.env.value(key).as_int().filter(|bits| bits & LAST_BOX != 0) else { return };
        self.env.set_value(key, Value::Int(bits & !LAST_BOX), true);
        for (name, [lo, hi]) in FORMULA_ENDS.into_iter().zip([left, right]) {
            let key = self.engine_sym_fmt(format_args!("{name}.{depth}"));
            let had = self.env.value(key);
            let all = Dim::of(&had).join(Dim::range(lo.into(), hi.into()));
            self.env.set_value(key, all.value(), true);
        }
    }

    /// `char_pw` of pdftex.web, as [`Machine::margins`] rounds it.
    fn protrusion(&mut self, font: u32, c: u32, side: usize) -> Option<i32> {
        let quad = self.font_dimen(font, 6)?.as_dimen()?;
        i32::try_from(crate::engine::linebreak::over(quad, self.margin_codes(font, c)?[side])).ok()
    }

    /// What a line meets in the formula that ends here. Only its characters of text size stretch with the
    /// line, none of a box in it or of a script, and what protrudes at a margin has a code or stands in a box.
    pub(super) fn formula_kind(&mut self) -> Kind {
        let key = self.engine_sym_fmt(format_args!("math.fonts.{}", self.formula_depth()));
        let Some(bits) = self.env.value(key).as_int() else { return Kind::Any };
        let mut ends = [End::Any; 2];
        if bits & (UNSEEN_BOX | LAST_BOX) == 0 {
            for (end, name) in ends.iter_mut().zip(FORMULA_ENDS) {
                let key = self.engine_sym_fmt(format_args!("{name}.{}", self.formula_depth()));
                let span = Dim::of(&self.env.value(key));
                *end = match (i32::try_from(span.lo), i32::try_from(span.hi)) {
                    (Ok(0), Ok(0)) => End::Bare,
                    (Ok(lo), Ok(hi)) if !span.is_any() => End::Within(lo, hi),
                    _ => End::Any,
                };
            }
        }
        for (size, by) in ["textfont", "scriptfont", "scriptscriptfont"].into_iter().enumerate() {
            let by = self.intern(by);
            for family in (0..16).filter(|f| bits & 1 << (size as i64 * 16 + f) != 0) {
                let Some(font) = self.family_font(by, family) else { return Kind::Any };
                if size == 0 && self.font_field_set(font, Key::Static("expandstep")) {
                    return Kind::Any;
                }
                if self.font_field_set(font, Key::Static("margins")) {
                    ends = [End::Any; 2];
                }
            }
        }
        Kind::H(ends)
    }

    /// Families past 15 share the bits of the others.
    fn font_bit(&self, by: Sym, family: i64) -> i64 {
        let size = ["textfont", "scriptfont"].iter().position(|n| *n == self.name(by)).unwrap_or(2);
        1 << (size as i64 * 16 + (family & 15))
    }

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

    fn formula_reads_hold(&mut self, depth: usize, mask: i64) -> bool {
        let key = self.engine_sym_fmt(format_args!("math.reads.{depth}"));
        let Some(bits) = self.env.value(key).as_int() else { return false };
        (0..FORMULA_END_READS.len()).filter(|i| bits & mask & 1 << i != 0).all(|i| {
            let first = self.engine_sym_fmt(format_args!("math.read.{depth}.{i}"));
            let sym = self.intern(FORMULA_END_READS[i]);
            self.env.value(sym) == self.env.value(first)
        })
    }

    /// tex.web § 720: TeX sets a formula with the fonts at its end, so one that has read another font of the family has
    /// no known size. One set in a group inside the formula is another at its end.
    pub(crate) fn family_changes(&mut self, by: Sym, family: Option<i64>, global: bool) {
        let depth = self.formula_depth();
        let own = match global {
            true => self.env.list_code() == Some(group::MATH_SHIFT),
            false => matches!(self.env.group_kind(), Some(GroupKind::Math { .. })),
        };
        let fresh = own && self.natural.is_some_and(|n| n.tail[0] == Last::Empty && n.numerator.is_none());
        for depth in if global { 1 } else { depth.max(1) }..=depth - usize::from(fresh && depth > 0) {
            let key = self.engine_sym_fmt(format_args!("math.fonts.{depth}"));
            let read =
                self.env.value(key).as_int().zip(family).is_none_or(|(bits, f)| bits & self.font_bit(by, f) != 0);
            if !read && (own || global) {
                continue;
            }
            self.set_engine(&format!("math.reads.{depth}"), Value::Unknown, true);
        }
    }

    /// tex.web § 719
    pub(super) fn formula_ends(&mut self, math: Option<Natural>) -> Option<Natural> {
        math.filter(|_| self.formula_reads_hold(self.formula_depth(), -1))
    }

    /// tex.web §§ 1194-1196, tex.web §§ 1194, 1199
    pub(super) fn formula_box(&mut self, math: Option<Natural>) -> [Dim; 3] {
        let Some(mut m) = math.filter(|m| m.script.is_none() && m.accent.is_none()) else { return [Dim::ANY; 3] };
        self.end_atoms(&mut m);
        m.math_lost();
        let italic = self.prev_italic(m.math_prev);
        [m.along.extended_by(italic), m.height.at_least_zero(), m.depth.at_least_zero()]
    }

    /// tex.web § 1145, tex.web § 1200
    pub(super) fn display_begins(&mut self, mut n: Natural) -> Natural {
        let before = n;
        if n.tail[0] != Last::Empty {
            self.set_line(&mut n, true);
            let lines = self.line_shrinks(&before, &n);
            n.shrinks[0] = n.shrinks[0].and(if n.prior { lines.perhaps() } else { lines });
            let lined = self.line_shape()[1];
            n.wide = if n.prior { n.wide.join(lined) } else { n.wide.max(lined) };
            if n.prior {
                n.para = Para { along: n.para.along.join(before.para.along), ..n.para };
                n.para.depth = n.para.depth.join(before.para.depth);
                n.first = n.first.join(before.first);
                n.prev_depth = join_prev(n.prev_depth, before.prev_depth);
                n.para.lines.0 = before.para.lines.0;
            }
        }
        // tex.web § 889
        let size = self.predisplay_size(&before, &n);
        self.scratch.predisplay = size;
        let vlist = self.line_record(&before, &n).filter(|_| n.forced == before.forced);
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
            vlist,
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

    /// tex.web §§ 1146-1148: how far the line before the display reaches, with two quads.
    fn predisplay_size(&mut self, before: &Natural, n: &Natural) -> Dim {
        let none = Dim::exact(-crate::engine::value::MAX_DIMEN);
        if before.tail[0] == Last::Empty {
            return none;
        }
        let size = self.last_line_reach(before, n).unwrap_or(Dim::ANY);
        if before.prior { size.join(none) } else { size }
    }

    fn last_line_reach(&mut self, before: &Natural, n: &Natural) -> Option<Dim> {
        let most = crate::engine::value::MAX_DIMEN;
        let lines = n.para.lines.0.checked_sub(before.para.lines.0)?;
        if n.para.lines.1.checked_sub(before.para.lines.1)? != lines || n.para.lost {
            return None;
        }
        let items = self.kp_list(before.para.items?);
        let ends = &self.scratch.lines;
        let from = match lines {
            1 => 0,
            _ if ends.len() == lines as usize => ends[ends.len() - 2].4,
            _ => return None,
        };
        let mut line = items.get(from..)?;
        if from > 0 {
            if matches!(line.first(), Some(Kp::Disc(..))) {
                return None;
            }
            let first = line.iter().position(|k| !matches!(k, Kp::Glue { .. } | Kp::Kern { .. } | Kp::Penalty(_)))?;
            line = &line[first..];
        }
        if line.iter().any(|k| k.loose()) {
            return None;
        }
        // tex.web § 816: the glue a paragraph ends with is taken off.
        if let [rest @ .., Kp::Glue { .. }] = line {
            line = rest;
        }
        let [width, reach] = self.line_shape().map(|d| d.known());
        let (width, reach) = (width?, reach?);
        let quad = self.current_font().and_then(|f| self.font_dimen(f, 6))?.as_dimen()?;
        let mut all = vec![Kp::glue(self.glue_parameter("leftskip")?)];
        all.extend_from_slice(line);
        all.extend([self.glue_parameter("parfillskip")?, self.glue_parameter("rightskip")?].map(Kp::glue));
        let (natural, [st, sh]) = (all.iter().map(|k| k.width()).sum::<Scaled>(), Self::kp_glue(&all)?);
        // tex.web §§ 658, 664
        let order = |sum: [Scaled; 4]| (0..4u8).rev().find(|&o| sum[usize::from(o)] != 0);
        let set = match natural.cmp(&width) {
            std::cmp::Ordering::Less => order(st).map(|o| (true, o)),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => order(sh).map(|o| (false, o)),
        };
        let (mut at, mut size) = (reach - width + 2 * quad, -most);
        for k in all {
            if let Kp::Glue { st, sto, sh, sho, .. } = k
                && (set == Some((true, sto)) && st != 0 || set == Some((false, sho)) && sh != 0)
            {
                at = most;
            }
            if at < most {
                at += k.width();
            }
            if matches!(k, Kp::Box { .. }) {
                size = at;
                if at == most {
                    break;
                }
            }
        }
        // Protrusion and expansion move the end of the line by less than this.
        let near = if self.breaks_plainly() || size.abs() == most { 0 } else { quad + width / 20 };
        Some(Dim::range(size - near, size + near))
    }

    /// tex.web § 1203: whether the glue around the display is the long one.
    fn long_skips(&mut self, math: Option<Natural>, w: Dim) -> Option<bool> {
        let [size, z, s] = ["predisplaysize", "displaywidth", "displayindent"].map(|p| self.dimen_parameter(p));
        let m = math?;
        let centred = z.reduced_by(w).at_least_zero();
        let beside = m.eqno.map_or(0, |(_, [e, ..])| e.hi);
        let least = if m.para.led { 0 } else { centred.lo.saturating_sub(beside).max(0) / 2 };
        let from = Dim::range(least, centred.hi / 2 + 1).extended_by(s);
        if from.hi <= size.lo {
            return Some(true);
        }
        (from.lo > size.hi).then_some(false)
    }

    /// tex.web §§ 1201-1202: a formula too wide for the line is packed to it, and shrinks no further than its glue.
    fn display_fits(&mut self, math: Option<Natural>, w: Dim, span: Span) {
        let shrink = |m: &Self, n: Natural| match n.math_breaks {
            0 => Some([0; 4]),
            _ if n.math_seg.is_none() || n.fraction || n.numerator.is_some() => None,
            _ => Self::kp_glue(&m.kp_list(n.para.items?)).map(|g| g[1]),
        };
        let z = self.dimen_parameter("displaywidth").known();
        let excess = math.and_then(|n| shrink(self, n)).zip(w.known()).zip(z).map(|((shrink, w), z)| {
            let rigid = shrink[1..].iter().all(|&s| s == 0);
            (if rigid { w - z - shrink[0] } else { 0 }, z)
        });
        let over = excess.and_then(|(e, z)| Some((self.reported(e)?, e, z)));
        let at = self.raised_at(span);
        self.note_overfull_at(at, Wide::Box, over.filter(|o| o.0).map(|(_, e, z)| (1, e, z)), over.is_some());
    }

    /// tex.web §§ 1199-1205
    pub(super) fn close_display(&mut self, mut n: Natural, math: Option<Natural>, span: Span) -> Natural {
        let eqno = math.and_then(|m| m.eqno);
        let rows = math.filter(|m| m.rows);
        let [w, h, d] = match rows {
            Some(m) => [m.wide, m.along, m.depth],
            None => self.formula_box(math),
        };
        if rows.is_none() {
            self.display_fits(math, w, span);
        }
        let skips = self.interline();
        let left = rows.is_some() || matches!(eqno, Some((true, _)));
        let long = if left { Some(true) } else { self.long_skips(math, w) };
        const LONG: [&str; 2] = ["abovedisplayskip", "belowdisplayskip"];
        const SHORT: [&str; 2] = ["abovedisplayshortskip", "belowdisplayshortskip"];
        // The glue above and below, in the one or two ways it may be.
        let [one, two] = match long {
            Some(true) => [LONG, LONG],
            Some(false) => [SHORT, SHORT],
            None => [LONG, SHORT],
        };
        let [g1, g2] = [0, 1].map(|k| self.glue_natural(one[k]).join(self.glue_natural(two[k])));
        let penalties = ["predisplaypenalty", "postdisplaypenalty"].map(|p| self.int_parameter(p));
        if penalties.iter().any(|p| p.is_none_or(|p| p <= EJECT_PENALTY)) {
            *self.material |= BREAKS;
        }
        // tex.web §§ 1203-1206: the display with its glue and penalties is one item, as it may stand in several ways.
        let before = n.para;
        let still = penalties.iter().all(|p| p.is_some_and(|p| p > EJECT_PENALTY))
            && math.is_some_and(|m| m.para.moved.is_none());
        let list = n.para.vlist.take().filter(|_| still);
        // tex.web §§ 1203-1206: each item, where it is known how the display stands.
        let (z, s) = (self.dimen_parameter("displaywidth"), self.dimen_parameter("displayindent"));
        // tex.web § 1199
        let quad = self.math_param(MathParam::Quad, style_number(0, false));
        // tex.web §§ 1201-1202
        let fits = eqno
            .zip(quad)
            .is_some_and(|((_, [ew, ..]), q)| ew.lo > 0 && w.hi.saturating_add(ew.hi).saturating_add(q) <= z.lo);
        let known = long.zip(s.known()).and_then(|(_, s)| match rows {
            Some(m) => {
                let mut rows = self.kp_list(m.para.items?);
                for k in &mut rows {
                    if let Kp::Box { w, .. } = k {
                        *w += s;
                    }
                }
                Some(rows)
            }
            None if math.is_none_or(|m| m.para.led) || eqno.is_some_and(|(left, _)| left || !fits) => None,
            None => {
                let (h, d) = eqno.map_or((h, d), |(_, [_, eh, ed])| (h.max(eh), d.max(ed)));
                let (h, d, z) = (h.known()?, d.known()?, z.known()?);
                let w = if fits { z } else { w.known()?.min(z) };
                let mut list = Vec::new();
                if let Some(above) = n.above() {
                    list.push(Kp::glue(self.interline_spec(above, Dim::exact(h))?));
                }
                list.push(Kp::boxed(s + (z - w + 1) / 2 + w, h, d));
                Some(list)
            }
        });
        let glued = one.map(|g| self.glue_parameter(g));
        let laid = known.zip(list).and_then(|(rows, mut list)| {
            let ([Some(above), Some(below)], [Some(before), Some(after)]) = (glued, penalties) else { return None };
            let ends = [vec![Kp::Penalty(before), Kp::glue(above)], vec![Kp::Penalty(after), Kp::glue(below)]];
            let [start, end] = ends;
            for k in start.into_iter().chain(rows).chain(end) {
                let mut at = Some(list);
                self.kp_push(&mut at, k);
                list = at?;
            }
            Some(list)
        });
        let list = list.filter(|_| laid.is_some() || rows.is_none_or(|m| m.forced.is_empty()));
        let record = |m: &mut Self, mut n: Natural, wide: Dim| {
            if laid.is_some() {
                n.para.vlist = laid;
                return n;
            }
            n.para.vlist = list;
            let item = Self::loose_lines(&before, &n, wide, Loose::Box);
            if list.is_some() {
                m.kp_push(&mut n.para.vlist, item);
            }
            n
        };
        let mut ways: Vec<Vec<Option<[Dim; 2]>>> = Vec::new();
        match eqno {
            None => ways.push(vec![None, Some([h, d]), None]),
            Some((left, [_, eh, ed])) => {
                let beside = [h.max(eh), d.max(ed)];
                ways.push(vec![None, Some(beside), None]);
                if !fits {
                    ways.push(if left {
                        vec![Some([eh, ed]), Some([h, d]), None]
                    } else {
                        vec![None, Some([h, d]), Some([eh, ed])]
                    });
                }
            }
        }
        let gives = [0, 1].map(|k| {
            let [a, b] = [one[k], two[k]].map(|g| self.glue_parameter(g).map(|g| GlueHull::exact(&g)));
            a.zip(b).map(|(a, b)| a.join(&b))
        });
        gives.into_iter().for_each(|g| self.page_gives(g));
        let hull = [one, two].map(|g| self.glue_parameter(g[1]).map(|g| GlueHull::exact(&g)));
        let hull = hull[0].zip(hull[1]).map(|(a, b)| a.join(&b));
        let Some(skips) = skips.filter(|_| n.first.is_held() || n.para.top.is_none()) else {
            // tex.web § 1000
            n.para.lost = true;
            return record(self, n, Dim::ANY);
        };
        n.first.take(Dim::exact(0));
        // tex.web § 1203
        let [one, two] = [one, two].map(|g| g.map(|g| Shrinks::of(self.glue_parameter(g))));
        let shrinks = [one[0].join(two[0]), one[1].join(two[1])];
        let mut joined: Option<Natural> = None;
        for way in ways {
            let mut m = n;
            let last = way.len() - 1;
            for (k, item) in way.into_iter().enumerate() {
                match item {
                    Some([h, d]) if rows.is_some() => {
                        m.shrinks[0] = m.shrinks[0].and(rows.map_or(Shrinks::default(), |r| r.shrinks[0]));
                        let top = m.topped(h);
                        m.para.along = m.para.along.extended_by(m.para.depth).extended_by(top);
                        m.para.depth = d;
                        m.first.take(h);
                        m.prev_depth = rows.and_then(|r| r.prev_depth);
                    }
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
                // tex.web § 1205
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
        let start = n.para.along.extended_by(n.para.depth);
        let mut n = joined.unwrap_or(n);
        // `\predisplaypenalty` keeps the line above with the display.
        let line = self.glue_natural("baselineskip");
        self.unbroken(n.para.along.extended_by(n.para.depth).extended_by(line).hi.saturating_sub(start.hi));
        match rows.map(|m| m.list_breaks(false)).filter(|b| !b.is_empty()) {
            Some(breaks) => n.forced.append(&breaks, Some(true)),
            None => n.forced.box_follows(),
        }
        n.para.led = false;
        // tex.web § 1200
        n.para.lines = (n.para.lines.0.saturating_add(3), n.para.lines.1.saturating_add(3));
        n.para.since = n.para.lines;
        // tex.web §§ 1202-1205
        n.wide = Dim::range(n.wide.lo, n.wide.hi.max(s.extended_by(z).hi));
        record(self, n, s.extended_by(z))
    }

    /// tex.web §§ 1199-1200: the display's parameters are read before `unsave`, so this runs while its group is open.
    pub(super) fn finish_display(&mut self, span: Span) {
        let Some(mut nest) = self.env.nest().filter(|n| n.part == DISPLAY) else { return };
        if let Some(p) = nest.natural {
            let math = self.formula_ends(*self.natural);
            nest.natural = Some(self.close_display(p, math, span));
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
                let (surround, odd, kind) = self.scratch.formula_end.take().unwrap_or((Dim::ANY, true, Kind::Any));
                let last = self.prev_italic(m.math_prev);
                m.along = m.along.extended_by(last);
                let mut pieces = self.math_pieces(&m, surround);
                for k in pieces.iter_mut().flatten() {
                    if let Kp::Box { w, h, d, kind: of @ Kind::Any, .. } = k
                        && (*w, *h, *d) != (0, 0, 0)
                    {
                        *of = kind;
                    }
                }
                Self::math_lost(&mut m);
                let width = m.along.extended_by(surround);
                let items = self.natural.and_then(|n| n.para.items);
                self.append_item(Item::Box([width, m.height, m.depth]));
                // tex.web § 1196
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
                if let (None, Some(n)) = (&pieces, *self.natural)
                    && let Some((Kp::Box { w, h, d, chr: None, lig, line, kind: Kind::Any }, before)) =
                        self.kp_last(n.para.items)
                    && (w, h, d) != (0, 0, 0)
                {
                    let mut items = Some(before);
                    self.kp_push(&mut items, Kp::Box { w, h, d, chr: None, lig, line, kind });
                    *self.natural = Some(Natural { para: Para { items, ..n.para }, ..n });
                }
                self.math_off(surround, m.math_breaks, odd, pieces.is_some());
                // Its breaks are not known.
                if let (true, Some(n)) = (items.is_some() && m.para.moved.is_none(), &mut *self.natural)
                    && n.para.items.is_none()
                {
                    n.para.items = items;
                    let of = Loose::Box;
                    self.record_item(Some(Kp::Loose { w: width, h: m.height, d: m.depth, of }));
                }
                if let Some(n) = self.natural.as_mut() {
                    n.pushed(Last::Node(MATH_NODE));
                    n.space_factor = Some(1000);
                }
            }
            // tex.web § 1196, tex.web §§ 424, 1105
            None => {
                self.append_item(Item::Unknown);
                if let Some(n) = self.natural.as_mut() {
                    n.pushed(Last::Node(MATH_NODE));
                    n.space_factor = Some(1000);
                }
            }
        }
    }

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

    /// tex.web § 755
    pub(super) fn prev_italic(&mut self, prev: Option<Option<(i64, u32, u32)>>) -> Dim {
        match prev {
            Some(Some((_, font, c))) => self.math_italic(font, c, false),
            Some(None) => Dim::ANY,
            None => Dim::exact(0),
        }
    }

    /// tex.web § 755
    pub(super) fn math_italic(&mut self, font: u32, c: u32, text: bool) -> Dim {
        if let Some(shaping) = self.native_shaping(font) {
            return self.font_size(font).and_then(|z| shaping.math_italic(c, z)).unwrap_or(Dim::ANY);
        }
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

    /// tex.web §§ 1151-1155, 752-755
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

    /// tex.web §§ 1151, 1160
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

    /// tex.web § 1155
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

    /// A character `\Umathchardef` defined, in math.
    pub(crate) fn umath_char(&mut self, code: Option<i64>) {
        let parts = code.map(crate::engine::commands::umath_parts);
        self.tail_class(parts.map(|p| p.0));
        if self.natural.is_none() {
            return;
        }
        let fam = self.intern("fam");
        let family = parts.and_then(|(class, family, _)| match self.env.value(fam) {
            _ if class != 7 => Some(family),
            Value::Int(f) if (0..256).contains(&f) => Some(f),
            Value::Int(_) => Some(family),
            _ => None,
        });
        match parts.zip(family) {
            Some(((class, _, ch), family)) => self.math_atom(class, family, ch as u32),
            None => *self.natural = None,
        }
    }

    /// tex.web § 1151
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
            self.formula_font(by, family)
        });
        match parts.and_then(|p| u32::try_from(p.2).ok()).zip(font) {
            Some((c, font)) => {
                self.note_char(c, span);
                self.append_chars_in(Some(font), c, (1, 1));
            }
            None => self.append_item(Item::Unknown),
        }
    }

    /// tex.web §§ 764, 766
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

    fn atom_muglue(&mut self, left: Option<i8>, right: u8, style: u8) -> Option<Value> {
        u8::try_from(left?).map_or(Some(Value::Unknown), |left| self.atom_space(left, right, style))
    }

    fn muglue_width(&mut self, glue: &Option<Value>, style: u8) -> Dim {
        match glue {
            None => Dim::exact(0),
            Some(Value::MuGlue(g)) => self.mu_width(g.width, style).map_or(Dim::ANY, Dim::exact),
            Some(_) => Dim::ANY,
        }
    }

    /// tex.web §§ 716-717: `cur_mu` is the math quad over 18. LuaTeX takes the quad of the size's plain style, but that
    /// of a style command's own style after one, so where the two differ the width is not known.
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

    pub(crate) fn math_style(&self) -> u8 {
        self.natural.map_or(style_number(0, false), |n| style_number(n.style, n.display))
    }

    pub(crate) fn math_followed(&self) -> bool {
        self.mode.within(Modes::ANY_MATH) && self.natural.is_some_and(|n| n.script.is_none())
    }

    pub(super) fn next_atom(&mut self, n: &mut Natural) -> u8 {
        let italic = self.prev_italic(n.math_prev);
        let t = n.math_pending.take().unwrap_or(0);
        n.along = n.along.extended_by(italic);
        let space = self.begin_atom(n, t);
        n.along = n.along.extended_by(space);
        n.math_prev = None;
        n.pushed(Last::Node(NOAD));
        t
    }

    /// tex.web §§ 728-729, 764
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
        n.para.led |= glue.is_some() && n.along.lo <= 0;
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

    /// tex.web § 716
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

    /// tex.web § 767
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
        let Some(added) = items.iter().map(|k| k.across().known()).sum::<Option<Scaled>>() else {
            return Self::math_lost(n);
        };
        seg.start = along + added;
        n.math_seg = Some(seg);
        (n.height, n.depth) = (Dim::exact(0), Dim::exact(0));
    }

    pub(super) fn math_lost(n: &mut Natural) {
        n.math_lost();
    }

    /// tex.web § 729
    pub(super) fn end_atoms(&mut self, n: &mut Natural) {
        if let Some(back) = n.math_bin.take() {
            self.take_back(n, back);
            Self::math_lost(n);
        }
    }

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

    pub(crate) fn math_comp(&mut self, t: u8) {
        if let Some(n) = &mut *self.natural {
            n.math_pending = Some(t);
        }
    }

    /// tex.web § 1181
    pub(super) fn math_fraction(&mut self, by: Sym, at: Span) {
        // tex.web § 1183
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
            let base = nest.natural.filter(|_| nest.code == Some(group::MATH) && nest.part != SCRIPT_GROUP)?;
            let start = Self::restart(n, base);
            let codes = n.atoms.codes()?;
            (!n.fraction && self.replay(start, codes) == Some([n.along, n.height, n.depth]))
                .then(|| self.atoms_size(codes, Self::part_style(&n, true)))
                .flatten()
                .map(|size| (size, rule, base))
        });
        if numerator.is_none() && self.natural.is_some_and(|n| n.display) {
            *self.natural = None;
        }
        let Some(n) = &mut *self.natural else { return };
        if let Some((size, rule, base)) = numerator {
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

    /// tex.web § 702
    fn part_style(n: &Natural, numerator: bool) -> u8 {
        match n.display {
            true => n.style | u8::from(!numerator),
            false => Self::script_style(n.style, numerator),
        }
    }

    pub(super) fn restart(n: Natural, base: Natural) -> Natural {
        Natural { along: base.along, height: Dim::exact(0), depth: Dim::exact(0), ..Self::list_start(n) }
    }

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

    pub(super) fn replay(&mut self, start: Natural, codes: &[u16]) -> Option<[Dim; 3]> {
        let saved = self.natural.replace(start);
        for &c in codes {
            self.math_atom(i64::from(c >> 12), i64::from(c >> 8 & 0xf), u32::from(c & 0xff));
        }
        let n = std::mem::replace(&mut *self.natural, saved)?;
        Some([n.along, n.height, n.depth])
    }

    /// tex.web § 720, tex.web § 755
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

    /// tex.web §§ 743-748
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
        // tex.web § 706
        let null = self.formula_param("nulldelimiterspace", Self::dimen_parameter)?.known()?;
        Some([x[0].max(z[0]) + 2 * null, (x[1] + up).max(axis), (z[2] + down).max(-axis)])
    }

    /// tex.web §§ 752-755, 764
    pub(super) fn math_atom(&mut self, class: i64, fam: i64, ch: u32) {
        let Some(mut n) = *self.natural else { return };
        if let Some(sup) = n.script {
            return self.math_script_char(n, sup, fam, ch);
        }
        (n.math_box, n.scripted) = (None, None);
        // tex.web § 1151
        let before = n.tail[0];
        n.pushed(Last::Node(NOAD));
        // tex.web §§ 1151, 1165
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
        let font = self.formula_font(by, fam);
        let known = font.and_then(|f| Some((f, self.font_metrics(f)?, self.font_size(f)?)));
        let Some((font, m, z, b)) = known.and_then(|(f, m, z)| Some((f, m.clone(), z, m.char_box(ch, z)?))) else {
            let plain = accent.is_none() && t != 1;
            *self.natural =
                font.filter(|_| plain).and_then(|font| self.native_atom(n, t, [fam, font.into(), ch.into()]));
            return;
        };
        // tex.web § 752, tex.web § 755
        let ord = n.math_class == Some(0);
        match n.math_prev {
            Some(Some((f, pf, left))) => {
                use crate::engine::tfm::{CharBox, LigKern};
                // tex.web § 752
                let apart = matches!(before, Last::Penalty(_)) || matches!(before, Last::Node(t) if t != NOAD);
                let text = f == fam && ord && t <= 6 && accent.is_none() && !apart;
                let step = if text { m.lig_kern(left, ch, z) } else { None };
                // tex.web § 753
                if let Some(LigKern::Lig { op: 0, char: lig }) = step {
                    let fits = |(old, new): &(CharBox, CharBox)| new.height >= old.height && new.depth >= old.depth;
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
                    // tex.web § 753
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
            // tex.web § 737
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

    /// A character of an OpenType math font. LuaTeX sets its glyph and, unless scripts follow, its italic correction,
    /// also before another character: such a font has no kerns between them.
    fn native_atom(&mut self, mut n: Natural, t: u8, [fam, font, ch]: [i64; 3]) -> Option<Natural> {
        let (font, ch) = (font as u32, ch as u32);
        if !self.out.plugins.engine.has_luatex() {
            return None;
        }
        let (shaping, size) = (self.native_shaping(font)?, self.font_size(font)?);
        shaping.math_italic(ch, size)?;
        let b = shaping.math_box(ch, size)?;
        let [w, h, d] = [b.width.known()?, b.height.known()?, b.depth.known()?].map(Dim::exact);
        if let Some(prev) = n.math_prev {
            let (_, font, ch) = prev.filter(|&(_, f, _)| self.native_shaping(f).is_some())?;
            n.along = n.along.extended_by(self.math_italic(font, ch, false));
        }
        let space = self.begin_atom(&mut n, t);
        n.along = n.along.extended_by(space).extended_by(w);
        (n.height, n.depth) = (n.height.max(h), n.depth.max(d));
        n.atoms.push(t, fam, ch);
        (n.math_prev, n.math_box) = (Some(Some((fam, font, ch))), None);
        Some(n)
    }

    /// tex.web § 1165, tex.web § 1163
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

    /// tex.web § 738, tex.web § 752, tex.web § 737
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
        let f = self.formula_font(by, i64::from(code >> 8 & 0xf))?;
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

    /// tex.web § 1186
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

    /// tex.web §§ 760-762
    pub(super) fn left_right(&mut self, mut inner: Natural, outer: Natural, right: u32) -> Option<Natural> {
        let (left, size) = inner.left.filter(|_| inner.script.is_none() && inner.math_pending.is_none())?;
        let italic = self.prev_italic(inner.math_prev);
        let space = self.begin_atom(&mut inner, 5);
        let axis = self.axis_height(size)?;
        let factor = self.formula_param("delimiterfactor", Self::int_parameter)??;
        let shortfall = self.formula_param("delimitershortfall", Self::dimen_parameter)?.known()?;
        // tex.web § 762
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

    /// tex.web § 703
    pub(super) fn axis_height(&mut self, size: u8) -> Option<Scaled> {
        self.math_param(MathParam::Axis, style_number(2 * size, false))
    }

    /// tex.web §§ 706-714, tex.web § 737
    pub(super) fn var_delimiter(&mut self, code: u32, size: u8, v: [Scaled; 2], centred: bool) -> Option<[Dim; 3]> {
        if code == UNKNOWN_CODE || v[1] > crate::engine::value::MAX_DIMEN {
            return None;
        }
        let (mut tried, mut ext) = (Vec::new(), None);
        'search: for (z, x) in [(code >> 20 & 0xf, code >> 12 & 0xff), (code >> 8 & 0xf, code & 0xff)] {
            if z == 0 && x == 0 {
                continue;
            }
            for s in (0..=size).rev() {
                let by = self.size_font(s);
                let g = self.formula_font(by, i64::from(z))?;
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

    /// tex.web §§ 713-714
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
        // tex.web § 714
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

    /// tex.web § 749, tex.web § 750
    pub(super) fn math_op(
        &mut self,
        mut n: Natural,
        m: &crate::engine::tfm::Metrics,
        z: Scaled,
        ch: u32,
    ) -> Option<Natural> {
        if n.display && self.math_param_given(MathParam::OperatorSize, style_number(n.style, true)) {
            return None;
        }
        let ch = m.successor(ch).filter(|&c| n.display && m.has_char(c)).unwrap_or(ch);
        let b = m.char_box(ch, z)?;
        let axis = self.axis_height(n.style >> 1)?;
        // tex.web § 720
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

    /// tex.web §§ 749, 1186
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

    pub(super) fn set_noad(&mut self, tail: u16) {
        *self.material = *self.material & !NOAD_BITS | tail;
    }

    /// tex.web § 1151
    fn tail_class(&mut self, class: Option<i64>) {
        if *self.material & NOAD_BITS == BARE && class.is_none_or(|c| c == 1) {
            self.set_noad(if class.is_some() { BARE & !NO_OP | OP } else { BARE | OP });
        }
    }

    /// tex.web §§ 1151-1193
    pub(crate) fn tail_moves(&mut self, token: Token) {
        use crate::engine::builtins::{CodeTable, Primitive as P, Syntax as S, Typeset, UMath, math_code_is_active};
        use crate::engine::tex::RegKind;
        let engine = self.out.plugins.engine;
        let char_class = |m: &mut Self, c: Option<char>| match c.and_then(|c| m.char_code_known(CodeTable::Math, c)) {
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
                            // tex.web § 1105
                            | P::Typeset(Typeset::Plain)
                            // tex.web § 1110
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
            Meaning::Register(RegKind::MathChar, _) => self.set_noad(BARE),
            Meaning::Register(..) => {}
            Meaning::Unknown | Meaning::Undefined => *self.material |= BARE | OP,
            _ => self.set_noad(BARE),
        }
    }

    /// tex.web §§ 1176-1177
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

    /// tex.web § 1159: `None` is `\displaylimits`.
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

    /// tex.web §§ 1151-1155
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

    /// tex.web § 1176, tex.web § 1177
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
            // tex.web § 1176, tex.web § 756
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

    pub(crate) fn note_script(&mut self, sup: bool) {
        if self.package().is_none() && !self.reading_format() {
            self.script_pending = Some(sup);
            crate::analysis::observe::align(self, crate::analysis::facts::Align::Script(sup));
        }
    }

    /// tex.web § 702
    pub(super) fn script_style(style: u8, sup: bool) -> u8 {
        let size = ((style >> 1) + 1).min(2);
        size * 2 + if sup { style & 1 } else { 1 }
    }

    pub(crate) fn size_font(&mut self, size: u8) -> Sym {
        self.intern(["textfont", "scriptfont", "scriptscriptfont"][usize::from(size.min(2))])
    }

    /// tex.web §§ 755-758, tex.web § 1151, tex.web § 720
    pub(super) fn math_script_char(&mut self, n: Natural, sup: bool, fam: i64, c: u32) {
        let by = self.size_font(((n.style >> 1) + 1).min(2));
        let script = self.formula_font(by, fam).and_then(|f| self.font_metrics(f)?.char_box(c, self.font_size(f)?));
        let Some(b) = script else {
            *self.natural = None;
            return;
        };
        let (w, h, d) = (b.width + b.italic, b.height.max(0), b.depth.max(0));
        self.place_script(n, sup, w, h, d);
    }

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

    /// tex.web §§ 756-759, tex.web § 720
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
        // tex.web § 756
        let char_nucleus = match (n.math_prev, n.math_box) {
            (Some(Some((_, nucleus, left))), _) => Some((nucleus, left)),
            (None, Some(_)) => None,
            _ => {
                *self.natural = None;
                return;
            }
        };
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
        // tex.web §§ 757-759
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
        // tex.web § 755, tex.web § 749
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
