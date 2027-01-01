//! Mode tests, paragraphs and line breaking.

use super::*;
use crate::code::Code;

fn mode_class(cond: Cond) -> Option<Modes> {
    Some(match cond {
        Cond::VMode => Modes::ANY_VERTICAL,
        Cond::HMode => Modes::ANY_HORIZONTAL,
        Cond::MathMode => Modes::ANY_MATH,
        Cond::InnerMode => Modes::INNER,
        _ => return None,
    })
}

impl Machine<'_> {
    /// tex.web § 501
    pub(crate) fn mode_test(&self, cond: Cond) -> Option<bool> {
        let class = mode_class(cond).unwrap_or(Modes::INNER);
        self.tested_mode().test(class)
    }

    /// tex.web §§ 774, 785: between an alignment's rows a test is expanded in `align_peek`, in the mode of the
    /// alignment's own list.
    fn tested_mode(&self) -> Modes {
        match self.halign().filter(|_| self.between_rows()) {
            Some(nest) => Self::rows(&nest),
            None => self.mode,
        }
    }

    pub(crate) fn mode_parts(&self, cond: Cond) -> Option<(Modes, Modes)> {
        let class = mode_class(cond)?;
        let mode = self.tested_mode();
        Some((mode.and(class), mode.without(class)))
    }

    pub(super) fn every(&mut self, name: &str) -> Option<Rc<[Token]>> {
        let sym = self.intern(name);
        match self.env.value(sym) {
            Value::Toks(tokens) => Some(tokens),
            _ => None,
        }
    }

    pub(crate) fn split_values(&mut self, sym: Sym, span: Span) {
        if let Some(values) = self.env.read_value(sym).and_then(|b| b.value.exacts()).filter(|v| v.len() > 1) {
            self.split(sym, span, values.len(), |m, arm| m.refine_value(sym, values[arm].clone()));
        }
    }

    /// tex.web § 323
    pub(super) fn insert_every(&mut self, name: &str, span: Span) {
        let sym = self.intern(name);
        self.split_values(sym, span);
        match self.every(name) {
            Some(tokens) if !tokens.is_empty() => {
                let sym = self.intern(name);
                self.push_inserted(sym, tokens, span);
            }
            Some(_) => {}
            None => {
                self.diagnose(Code::UnknownTokenList, span, format!("\\{name} is unknown here: its code was not run"))
            }
        }
    }

    pub(super) fn split_mode(&mut self, token: Token, part: Modes) -> bool {
        let rest = self.mode.without(part);
        if part.is_empty() || rest.is_empty() {
            return false;
        }
        let by = token.cs().or_else(|| self.active_cs(token)).unwrap_or_else(|| self.intern("ifvmode"));
        let parts = [part, rest];
        // Each path must read `token` before the paths can meet, or they meet at once in the modes they split.
        self.split(by, token.span, 2, move |m, arm| {
            let Some(&modes) = parts.get(arm) else { return false };
            m.mode = modes;
            m.fi_mark = m.fi_mark.map(|(at, depth, _)| (at, depth, true));
            m.mode_split = Some((token.span, m.conds.len()));
            m.unread(token);
            true
        })
    }

    /// tex.web § 1090
    pub(crate) fn horizontal_material(&mut self, token: Token) -> bool {
        *self.material |= MATERIAL | BOXED;
        if self.mode.meets(Modes::VERTICAL) {
            *self.main_tail = Last::UNKNOWN;
            *self.main_depth = Dim::ANY;
        }
        self.align_cell(false);
        let vertical = self.mode.and(Modes::ANY_VERTICAL);
        if vertical.is_empty() {
            return false;
        }
        if vertical != self.mode
            && self.every("everypar").is_none_or(|t| !t.is_empty())
            && self.split_mode(token, vertical)
        {
            return true;
        }
        self.unread(token);
        self.new_graf(token.span, true);
        true
    }

    /// tex.web § 1091
    pub(crate) fn new_graf(&mut self, span: Span, indented: bool) {
        self.set_engine("par.shrink", Value::Int(0), true);
        let on_page = self.mode == Modes::VERTICAL;
        if on_page && !self.page_empty() {
            self.page_takes_glue("parskip");
            self.page_may_break(&Item::Glue(Dim::exact(0), None));
        }
        if on_page {
            let start = Some(crate::analysis::observe::paragraph_head(self, span)).filter(|s| self.own_file(s.file));
            let text = &mut *self.out.facts.text;
            let at = text.at.len() as u32;
            if let Some(start) = start
                && text.par_starts.last().is_none_or(|s| s.0 < at)
                && text.par_starts.len() < self.cfg.limits.facts
            {
                text.par_starts.push((at, start));
            }
            // tex.web § 1091: the page builder has taken `\parskip`, and `along` counts the depth before it.
            *self.main_depth = Dim::exact(0);
        }
        self.mode = self.mode.map(|m| if m.meets(Modes::ANY_VERTICAL) { Modes::HORIZONTAL } else { m });
        if self.in_cell()
            && let Some(width) = self.line_shape()[0].known()
        {
            crate::analysis::observe::align(self, crate::analysis::facts::Align::Par(width));
        }
        let outer = self.natural.unwrap_or_else(Natural::any);
        let language = self.hyph_state();
        // tex.web § 1091
        let parskip = self.glue_parameter("parskip");
        let skip = parskip.map_or(Dim::ANY, |g| Dim::exact(g.width));
        let mut first = outer.first;
        let (skip, below) = match outer.tail[0] {
            Last::Empty => (Dim::exact(0), Last::Empty),
            Last::Unknown(_) if !first.is_held() => {
                first.may_take(Dim::exact(0));
                (Dim::exact(0).join(skip), Last::UNKNOWN)
            }
            _ => {
                first.take(Dim::exact(0));
                let glue =
                    |g: crate::engine::value::Glue| Last::Glue(Dim::exact(g.width), Some(GlueHull::exact(&g)), false);
                (skip, parskip.map_or(Last::UNKNOWN, glue))
            }
        };
        let skipped = match below {
            Last::Empty => Shrinks::default(),
            _ if on_page => Shrinks::default(),
            Last::Unknown(_) => Shrinks::of(parskip).perhaps(),
            _ => Shrinks::of(parskip),
        };
        // tex.web § 1000, tex.web § 1001
        let top = (on_page && self.page_empty()).then(|| self.topskip());
        let (skip, first, depth, prev_depth) = match top {
            Some(_) => (Dim::exact(0), First::default(), Dim::exact(0), None),
            None => (skip, first, outer.depth, outer.prev_depth),
        };
        // tex.web § 1091
        use crate::engine::linebreak::{Kp, Loose};
        let mut vlist = outer.para.items;
        match (below, parskip) {
            // tex.web § 1000
            _ if top.is_some() => {
                let kept = vlist.map(|id| self.kp_list(id)).map(|list| {
                    list.into_iter().filter(|k| !matches!(k, Kp::Glue { .. } | Kp::Kern { .. } | Kp::Penalty(_)))
                });
                vlist = kept.and_then(|kept| {
                    let mut items = Some(0);
                    kept.for_each(|k| self.kp_push(&mut items, k));
                    items
                });
            }
            (Last::Empty, _) => {}
            (Last::Glue(..), Some(g)) => self.kp_push(&mut vlist, Kp::glue(g)),
            _ => {
                let of = if below == Last::UNKNOWN { Loose::Any } else { Loose::Glue };
                self.kp_push(&mut vlist, Kp::Loose { w: Dim::exact(0), h: skip, d: Dim::exact(0), of });
            }
        }
        // tex.web § 1091
        let indent = if indented { self.dimen_parameter("parindent") } else { Dim::exact(0) };
        *self.natural = Some(Natural {
            undo: [None; TAIL],
            along: indent,
            height: Dim::exact(0),
            depth: Dim::exact(0),
            wide: outer.wide,
            first,
            prior: !indented,
            capped: outer.capped,
            tail: [if indented { Last::Box } else { Last::Empty }; TAIL],
            below: None,
            row: None,
            held: u8::from(indented),
            boxes: outer.boxes,
            pending: None,
            word: (0, false),
            space_factor: Some(1000),
            ligature: None,
            covered: None,
            no_boundary: false,
            solid: 0,
            line: None,
            forced: outer.forced,
            shrinks: [outer.shrinks[0].and(skipped), Shrinks::default()],
            math_prev: None,
            math_class: None,
            math_pending: None,
            math_bin: None,
            script: None,
            math_box: None,
            accent: None,
            left: None,
            fraction: false,
            numerator: None,
            atoms: Atoms::default(),
            style: 0,
            display: false,
            eqno: None,
            rows: false,
            scripted: None,
            math_breaks: 0,
            math_seg: None,
            para: Para {
                along: outer.along.extended_by(depth).extended_by(skip),
                below,
                items: Some(0),
                fit: 2,
                top,
                vlist,
                language,
                ..Para::default()
            },
            prev_depth,
        });
        if let Some(n) = &mut *self.natural {
            n.forced.box_follows();
            n.para.led = n.forced != outer.forced;
        }
        if indented {
            use crate::engine::linebreak::{End, Kind};
            let empty = Kind::H([End::Empty; 2]);
            self.record_item(indent.known().map(|w| Kp::Box {
                w,
                h: 0,
                d: 0,
                chr: None,
                lig: 0,
                line: None,
                kind: empty,
            }));
        }
        // tex.web § 1091
        self.set_prevgraf(Value::Int(0));
        self.insert_every("everypar", span);
        // tex.web § 1091
        if on_page {
            self.build_page(span);
        }
    }

    /// tex.web § 863
    pub(super) fn lone_line(&mut self, before: &Natural, n: &Natural, after: &mut Natural) {
        if before.prior || before.first.may_be() || n.para.below != Last::Empty {
            return;
        }
        let head = match before.para.items.and_then(|i| self.kp_list(i).first().copied()) {
            Some(crate::engine::linebreak::Kp::Box { chr, .. }) => chr,
            _ => before.para.head,
        };
        let [width, reach] = self.line_shape();
        let (Some(w), true, h, d) = (width.known(), n.first.is_held(), n.first.value(), n.para.depth) else { return };
        if reach != width || w < 0 || n.para.lost || n.para.lines != (1, 1) || n.para.along != h {
            return;
        }
        // tex.web § 889
        let sized = h.known().is_some() && d.known().is_some();
        if before.para.moved.is_some() || !sized && !n.forced.is_empty() {
            return;
        }
        let kern = match head {
            Some((font, c)) if sized => self.left_margin_kern(font, c),
            _ => None,
        };
        after.emptied();
        after.tail[0] = Last::Box;
        (after.held, after.boxes) = (1, 1);
        // tex.web § 889, tex.web § 816
        let end = match before.tail[0] {
            Last::Glue(w, ..) => w,
            _ => Dim::exact(0),
        };
        let skips = ["leftskip", "rightskip", "parfillskip"].map(|g| self.glue_natural(g));
        let sum = skips.into_iter().fold(before.along.reduced_by(end), Dim::extended_by).known();
        let sum = match self.overfull_rule(sum.map(|s| s - w)).known() {
            Some(0) => sum,
            _ => self.scratch.lines.first().and_then(|l| l.2),
        };
        after.line = Some((w, h, d, kern, sum));
    }

    pub(super) fn left_margin_kern(&mut self, font: u32, c: u32) -> Option<Scaled> {
        let protrudes = self.out.plugins.engine.props().pdf.microtype.map_or("XeTeXprotrudechars", |names| names[0]);
        if self.int_parameter(protrudes)? <= 0 {
            return Some(0);
        }
        let lp = self.lp_code(font, c)?;
        if lp == 0 {
            return Some(0);
        }
        let quad = self.font_dimen(font, 6)?.as_dimen()?;
        if lp < 0 || quad < 0 {
            return None;
        }
        let (x, d) = (i128::from(quad) * i128::from(lp), 1000);
        let w = x / d + i128::from(2 * (x % d) >= d);
        Some(-Scaled::try_from(w).ok()?)
    }

    pub(crate) fn set_tail(&mut self, last: Last) {
        if let Some(n) = &mut *self.natural {
            n.tail[0] = last;
        }
    }

    /// tex.web § 646
    pub(crate) fn set_badness(&mut self, badness: Option<i64>) {
        let sym = self.intern("badness");
        self.env.set_value(sym, badness.map_or(Value::Unknown, Value::Int), true);
    }

    /// tex.web §§ 658-667, 672-678
    pub(super) fn pack_badness_of(&self, n: &Natural, w: Dim) -> Option<i64> {
        self.pack_badness(&self.kp_list(n.para.items?), n.along.known()?, w.known()?)
    }

    /// tex.web § 664
    pub(super) fn hpack_excess(&self, n: &Natural, w: Dim) -> Option<Scaled> {
        let items = self.kp_list(n.para.items?);
        let [_, shrink] = Self::kp_glue(&items)?;
        let x = n.along.known()? - w.known()? - shrink[0];
        Some(if items.is_empty() || shrink[1..].iter().any(|&s| s != 0) { 0 } else { x })
    }

    /// tex.web §§ 658-667, 672-678
    pub(super) fn pack_badness(
        &self,
        items: &[crate::engine::linebreak::Kp],
        natural: Scaled,
        to: Scaled,
    ) -> Option<i64> {
        let x = to - natural;
        let [stretch, shrink] = Self::kp_glue(items)?;
        let total = if x > 0 { stretch } else { shrink };
        // tex.web §§ 659, 665
        if x == 0 || items.is_empty() || total[1..].iter().any(|&t| t != 0) {
            return Some(0);
        }
        // tex.web § 664
        Some(if x < 0 && total[0] < -x { 1_000_000 } else { crate::engine::linebreak::badness(x.abs(), total[0]) })
    }

    /// tex.web § 1244
    pub(super) fn set_prevgraf(&mut self, v: Value) {
        let sym = self.intern("prevgraf");
        self.env.set_value(sym, v, true);
    }

    /// tex.web §§ 847-848, 889
    pub(crate) fn line_width(&mut self) -> Dim {
        self.line_shape()[0]
    }

    /// tex.web § 848
    pub(crate) fn first_line_width(&mut self) -> Dim {
        let width = self.line_width();
        match self.engine_slot_int("parshape", "parshape") {
            Some(1..) if width.known().is_none() => {
                let l = self.engine_sym_fmt(format_args!("parshape.l1"));
                self.env.value(l).as_dimen().map_or(width, Dim::exact)
            }
            // tex.web §§ 848, 849: `\hangafter` lines stand before the indented ones
            _ if width.known().is_none() && self.no_par_shape() => {
                match (self.int_parameter("hangafter"), self.dimen_parameter("hangindent").known()) {
                    (Some(1..), _) => self.dimen_parameter("hsize"),
                    (Some(_), Some(hang)) => self.dimen_parameter("hsize").reduced_by(Dim::exact(hang.abs())),
                    _ => width,
                }
            }
            _ => width,
        }
    }

    pub(crate) fn no_par_shape(&mut self) -> bool {
        let parshape = self.intern("\u{4}parshape");
        match self.env.value(parshape) {
            Value::Int(0) => true,
            Value::Unknown => self.env.get(parshape).is_none(),
            _ => false,
        }
    }

    /// tex.web § 889, tex.web § 848
    pub(crate) fn line_shape(&mut self) -> [Dim; 2] {
        if !self.no_par_shape() {
            return self.par_shape_span().unwrap_or([Dim::ANY; 2]);
        }
        if self.dimen_parameter("hangindent") != Dim::exact(0) {
            return [Dim::ANY; 2];
        }
        let hsize = self.dimen_parameter("hsize");
        [hsize, hsize]
    }

    fn par_shape_span(&mut self) -> Option<[Dim; 2]> {
        let lines = self.engine_slot_int("parshape", "parshape")?;
        if !(1..=i64::from(self.limits.parshape_lines)).contains(&lines) {
            return None;
        }
        let mut span: Option<[Dim; 2]> = None;
        for k in 1..=lines {
            let (i, l) = (
                self.engine_sym_fmt(format_args!("parshape.i{k}")),
                self.engine_sym_fmt(format_args!("parshape.l{k}")),
            );
            let (i, l) = (self.env.value(i).as_dimen()?, self.env.value(l).as_dimen()?);
            let [width, reach] = [Dim::exact(l), Dim::exact(i + l)];
            span = Some(span.map_or([width, reach], |[w, r]| [w.join(width), r.join(reach)]));
        }
        span
    }

    /// tex.web § 679
    pub(super) fn interline(&mut self) -> Option<Interline> {
        let skips = Interline {
            baseline: self.glue_natural("baselineskip"),
            line: self.glue_natural("lineskip"),
            limit: self.dimen_parameter("lineskiplimit"),
        };
        (!skips.baseline.is_any() && !skips.line.is_any() && !skips.limit.is_any()).then_some(skips)
    }

    /// tex.web § 888
    pub(super) fn line_shrinks(&mut self, before: &Natural, n: &Natural) -> Shrinks {
        let kinds = ["baselineskip", "lineskip"].map(|g| Shrinks::of(self.glue_parameter(g)));
        if kinds == [Shrinks::default(); 2] {
            return Shrinks::default();
        }
        let (had, has) = (before.para.lines, n.para.lines);
        let added = (has.0.saturating_sub(had.0), has.1.saturating_sub(had.1));
        let set = &self.scratch.lines;
        let lines: Option<Vec<[Dim; 2]>> = if !set.is_empty() && added == (set.len() as u32, set.len() as u32) {
            Some(set.iter().map(|l| [Dim::exact(l.0), Dim::exact(l.1)]).collect())
        } else {
            let one = [before.height.at_least_zero(), before.depth.at_least_zero()];
            (added == (1, 1)).then(|| vec![one])
        };
        let mut found = Shrinks::count(had.1 as usize).perhaps();
        let Some(lines) = lines else { return found.and(Shrinks::count(added.1 as usize).perhaps()) };
        let mut above = before.above();
        for [h, d] in lines {
            found = found.and(self.interline_shrinks(above, h));
            above = Some(d);
        }
        found
    }

    /// tex.web § 679
    pub(super) fn interline_spec(&mut self, d: Dim, h: Dim) -> Option<crate::engine::value::Glue> {
        let (d, h, limit) = (d.known()?, h.known()?, self.dimen_parameter("lineskiplimit").known()?);
        let mut g = self.glue_parameter("baselineskip")?;
        g.width -= d + h;
        if g.width < limit { self.glue_parameter("lineskip") } else { Some(g) }
    }

    /// An integer parameter, 0 if never set (tex.web § 240), `None` if it may be one of several values.
    pub(crate) fn int_parameter(&mut self, name: &str) -> Option<i64> {
        let sym = self.intern(name);
        let sym = self.env.aliases.get(&sym).copied().unwrap_or(sym);
        match self.env.value(sym) {
            Value::Int(v) => Some(v),
            Value::Unknown if self.env.get(sym).is_none() => Some(0),
            _ => None,
        }
    }

    pub(crate) fn glue_parameter(&mut self, name: &str) -> Option<crate::engine::value::Glue> {
        let sym = self.intern(name);
        match self.env.value(sym) {
            Value::Glue(g) => Some(g),
            Value::Unknown if self.env.get(sym).is_none() => Some(Default::default()),
            _ => None,
        }
    }

    /// Sets the line since the last forced break (tex.web §§ 851-859): a line with infinite stretch has badness 0 and
    /// no break beats it while penalties and demerits are not negative and `\looseness` is 0 (§§ 816, 817, 889).
    pub(super) fn set_line(&mut self, n: &mut Natural, last: bool) {
        use std::hash::{Hash, Hasher};
        // tex.web § 826, tex.web § 816
        if last {
            self.found_shrink("par.shrink", n.tail[0], "in a paragraph");
        }
        let width = self.line_width();
        let left = self.glue_natural("leftskip");
        let right = self.glue_natural("rightskip");
        let skips = self.interline();
        let ints = [
            "looseness",
            "linepenalty",
            "adjdemerits",
            "doublehyphendemerits",
            "finalhyphendemerits",
            "hyphenpenalty",
            "exhyphenpenalty",
            "tolerance",
            "lastlinefit",
        ]
        .map(|name| self.int_parameter(name));
        let mut hasher = std::hash::DefaultHasher::new();
        (width, left, right, skips, ints).hash(&mut hasher);
        let shape = hasher.finish();
        let para = &mut n.para;
        if para.lines.1 > 0 && para.shape != shape {
            para.lost = true;
        }
        para.shape = shape;
        let Some(skips) = skips else {
            para.lost = true;
            self.note_line_ends(None);
            return self.note_lines(None, false);
        };
        let broken = self.break_lines(n, last);
        if broken.is_none() {
            self.build_trie(Value::Unknown);
            self.note_line_ends(None);
        }
        self.scratch.lines.clear();
        if let Some((lines, _)) = broken.as_ref().filter(|_| last && n.para.lines == n.para.since) {
            let line = |b: &crate::engine::linebreak::Broken| {
                let sum = self.overfull_rule(Some(b.excess)).known().map(|rule| b.natural + rule);
                (b.height, b.depth, sum, b.disc, b.at)
            };
            self.scratch.lines = lines.iter().map(line).collect();
        }
        self.note_lines(broken.as_ref().map(|b| &b.0[..]), n.para.wide);
        let stuck = self.stuck_part(n).filter(|s| !n.para.wide && self.reported(s.0) == Some(true));
        self.note_overfull(Wide::Part, stuck.map(|(excess, width)| (1, excess, width)), true);
        if let Some((lines, fit)) = broken {
            for b in lines {
                let (h, d) = self.line_size(n, Dim::exact(b.height), Dim::exact(b.depth));
                n.stack_lines((1, 1), h, d, skips);
            }
            n.para.fit = fit;
            return;
        }
        let [Some(loose), Some(line), Some(adj), Some(double), Some(fin), Some(hyphen), Some(ex), Some(tol), Some(fit)] =
            ints
        else {
            return self.push_line(n, false, skips);
        };
        let stretchy =
            |g: Option<crate::engine::value::Glue>| g.is_some_and(|g| g.stretch.order > 0 && g.stretch.amount > 0);
        let end = if last {
            self.glue_parameter("parfillskip")
        } else {
            match n.tail[0] {
                Last::Glue(_, g, _) => g.and_then(|g| g.glue()),
                _ => None,
            }
        };
        let stretch = stretchy(end) || stretchy(self.glue_parameter("rightskip"));
        let mut along = n.along;
        if last && let Last::Glue(w, ..) = n.tail[0] {
            along = along.reduced_by(w);
            // tex.web § 816
            n.drop_break();
        }
        // Why this is one line: it costs (l+b)² (tex.web § 859), and more lines cost at least 2l².
        let line_box = along.extended_by(left).extended_by(right);
        let least = [self.glue_parameter("leftskip"), self.glue_parameter("rightskip"), end]
            .into_iter()
            .try_fold(0, |s, g| g.map(|g| s + if g.stretch.order == 0 { g.stretch.amount } else { 0 }));
        let pre = self.int_parameter("pretolerance");
        let width = if last && n.para.lines == (0, 0) { self.first_line_width() } else { width };
        let low = match (width.known(), least, pre) {
            (Some(w), Some(s), Some(pre)) if line_box.hi <= w => {
                let b = crate::engine::linebreak::badness(w - line_box.lo, s);
                b <= 99 && (line + b).pow(2) < 2 * line * line && b <= tol && (pre < 0 || b <= pre)
            }
            _ => false,
        };
        let fits = width.known().is_some()
            && loose == 0
            && (1..INF_PENALTY).contains(&line)
            && [adj, double, fin, hyphen, ex, tol].iter().all(|&v| v >= 0)
            && fit <= 0
            && !n.para.awkward
            && (!n.para.rough || adj == 0)
            && (stretch || low)
            && line_box.hi <= width.lo;
        self.push_line(n, fits, skips);
    }

    /// tex.web § 889
    pub(super) fn note_lines(&mut self, lines: Option<&[crate::engine::linebreak::Broken]>, covered: bool) {
        let width = self.line_width().known().filter(|_| self.breaks_plainly());
        let over = lines.zip(width).and_then(|(lines, w)| {
            let mut over = (0, 0, w);
            for b in lines {
                if self.reported(b.excess)? {
                    (over.0, over.1) = (over.0 + 1, over.1.max(b.excess));
                }
            }
            Some(over)
        });
        self.note_overfull(Wide::Line, over.filter(|o| o.0 > 0 && !covered), over.is_some());
    }

    pub(crate) fn breaks_plainly(&mut self) -> bool {
        self.margins_at_most(0)
    }

    /// Whether protrusion and font expansion are at `most`: at 1 they change lines, but no break (pdfTeX manual,
    /// `\pdfprotrudechars`, `\pdfadjustspacing`).
    pub(crate) fn margins_at_most(&mut self, most: i64) -> bool {
        ["pdfprotrudechars", "pdfadjustspacing", "protrudechars", "adjustspacing", "XeTeXprotrudechars"]
            .iter()
            .all(|p| self.int_parameter(p).is_some_and(|v| v <= most))
    }

    pub(crate) fn note_content(&mut self, item: &Item) {
        if !self.mode.meets(Modes::HORIZONTAL) {
            return;
        }
        let w = match *item {
            Item::Box([w, ..]) => w.known(),
            Item::Rule { width: Some(w), .. } => w,
            _ => None,
        };
        let line = self.line_width().known().filter(|_| self.mode == Modes::HORIZONTAL);
        let over = w.zip(line).and_then(|(w, line)| Some((self.reported(w - line)?, w - line, line)));
        if let (Some((true, ..)), Some(n)) = (over, &mut *self.natural) {
            n.para.wide = true;
        }
        self.note_overfull(Wide::Content, over.filter(|o| o.0).map(|(_, e, l)| (1, e, l)), over.is_some());
    }

    /// tex.web §§ 664, 666
    pub(super) fn reported(&mut self, excess: Scaled) -> Option<bool> {
        let fuzz = self.dimen_parameter("hfuzz").known()?;
        Some(excess > 0 && (excess > fuzz || self.int_parameter("hbadness")? < 100))
    }

    /// tex.web § 666
    pub(super) fn overfull_rule(&mut self, excess: Option<Scaled>) -> Dim {
        let rule = self.dimen_parameter("overfullrule").at_least_zero();
        if rule == Dim::exact(0) || excess.is_some_and(|e| e <= 0) {
            return Dim::exact(0);
        }
        match excess.zip(self.dimen_parameter("hfuzz").known()) {
            Some((e, fuzz)) if e > fuzz => rule,
            Some(_) => Dim::exact(0),
            None => rule.join(Dim::exact(0)),
        }
    }

    /// `over`: the count, largest excess and width where surely overfull. An exact run's visits all happen, so a
    /// fitting one says nothing of another.
    pub(crate) fn note_overfull(&mut self, kind: Wide, over: Option<(u32, Scaled, Scaled)>, fits: bool) {
        let Some((_, at)) = self.file_call else { return };
        self.note_overfull_at(at, kind, over, fits);
    }

    pub(super) fn note_overfull_at(&mut self, at: Span, kind: Wide, over: Option<(u32, Scaled, Scaled)>, fits: bool) {
        if !self.own_file(at.file) {
            return;
        }
        let exact = self.exact();
        let o = self.out.facts.overfull.entry((at, kind)).or_insert(Overfull {
            count: 0,
            excess: 0,
            target: 0,
            unsure: false,
            visits: 0,
        });
        o.visits += 1;
        match over.filter(|_| exact) {
            _ if o.unsure => {}
            Some((c, e, t)) if o.count == 0 || o.target == t => {
                (o.count, o.excess, o.target) = (o.count.max(c), o.excess.max(e), t);
            }
            None if fits && exact => {}
            _ => o.unsure = true,
        }
    }

    pub(super) fn push_line(&mut self, n: &mut Natural, one: bool, skips: Interline) {
        let (h, d) = self.line_size(n, n.height.at_least_zero(), n.depth.at_least_zero());
        if n.para.breakpoints == 0 || one {
            n.stack_lines((1, 1), h, d, skips);
            // tex.web § 852
            n.para.fit = if one { 2 } else { crate::engine::linebreak::UNFIT };
        } else {
            n.para.fit = crate::engine::linebreak::UNFIT;
            let zero = Dim::exact(0);
            // Rounded up to a power of two so that an edit inside the line leaves the page length, and the next run can
            // meet the last one after the paragraph.
            let most = n.para.breakpoints.saturating_add(1).checked_next_power_of_two().unwrap_or(u32::MAX);
            let mut one = *n;
            one.stack_lines((1, 1), h, d, skips);
            n.stack_lines((2, most.max(2)), zero.join(h), zero.join(d), skips);
            *n = n.join(one);
            n.para.rough = true;
        }
    }

    fn line_size(&mut self, n: &Natural, mut h: Dim, mut d: Dim) -> (Dim, Dim) {
        if self.out.plugins.engine.has_pdftex() {
            h = self.line_override("pdfeachlineheight", h);
            if n.para.lines == (0, 0) {
                h = self.line_override("pdffirstlineheight", h);
            }
            d = self.line_override("pdfeachlinedepth", d);
            d = self.line_override("pdflastlinedepth", d);
        }
        (h, d)
    }

    fn line_override(&mut self, name: &str, natural: Dim) -> Dim {
        let set = self.dimen_parameter(name);
        let ignored = self.dimen_parameter("pdfignoreddimen");
        match (set.known(), ignored.known()) {
            (Some(set), Some(off)) if set == off => natural,
            (Some(set), Some(_)) => Dim::exact(set),
            _ => natural.join(set),
        }
    }

    /// tex.web § 851
    pub(super) fn forced_break(&mut self, n: &mut Natural) {
        self.set_line(n, false);
        // tex.web § 1096
        n.forced.box_follows();
        n.along = Dim::exact(0);
        n.height = Dim::exact(0);
        n.depth = Dim::exact(0);
        let p = &mut n.para;
        (p.breakpoints, p.glued, p.hyph, p.awkward, p.fresh, p.items) = (0, false, 0, false, true, Some(0));
    }

    pub(crate) fn glue_natural(&mut self, name: &str) -> Dim {
        self.glue_parameter(name).map_or(Dim::ANY, |g| Dim::exact(g.width))
    }

    /// tex.web § 1094
    pub(crate) fn vertical_material(&mut self, token: Token) -> bool {
        // tex.web § 1064, tex.web § 1095
        if self.mode == Modes::RESTRICTED_HORIZONTAL
            && let Some(kind) = self.env.group_kind()
        {
            let hrule = token.cs().is_some_and(|sym| matches!(self.name(self.env.identity(sym)), "hrule" | "nohrule"));
            let msg = if hrule {
                "You can't use `\\hrule' here except with leaders"
            } else {
                "missing } inserted before vertical material"
            };
            self.diagnose(Code::MismatchedGroup, token.span, msg.into());
            if !hrule {
                self.unread(token);
                self.close_group(kind, token);
            }
            return true;
        }
        let horizontal = self.mode.and(Modes::HORIZONTAL);
        if horizontal.is_empty() {
            self.par_inserted = None;
            return false;
        }
        let par = self.par;
        // After its `\par` TeX is back at the same command, and a `\par` macro may end the loop only after some rounds
        // (`\par@deathcycles`). Past `limits.site_expansions` it counts as endless.
        let rounds = match self.par_inserted {
            Some((span, n)) if span == token.span => n + 1,
            _ => 0,
        };
        self.par_inserted = Some((token.span, rounds));
        if rounds > self.cfg.limits.site_expansions {
            let (severity, message) = match self.assumes("assume_compiles", |a| a.assume_compiles) {
                true => (
                    Severity::Assumption,
                    "\\par before this command did not end the paragraph: assumed ended, as the document compiles",
                ),
                false => (
                    Severity::Warning,
                    "\\par was put before this command and the paragraph did not end: TeX puts it there again forever",
                ),
            };
            self.diagnose_as(severity, Code::ParAssumedToEndParagraph, token.span, message.into());
            self.par_inserted = None;
            self.end_graf();
            self.normal_paragraph(false);
            return false;
        }
        let primitive = self.env.meaning(par) == Meaning::Primitive(Primitive::Mode(ModeCmd::Par));
        if horizontal != self.mode {
            if primitive {
                self.end_graf();
                self.normal_paragraph(false);
                return false;
            }
            if self.split_mode(token, horizontal) {
                return true;
            }
        }
        self.unread(token);
        self.unread(Token::new(Tok::Cs(par), token.span));
        true
    }

    /// pdfTeX manual, § 4.21.5
    pub(crate) fn par_ends_group(&mut self, nest: Nest, token: Token) -> bool {
        let context = match nest.code {
            Some(group::VBOX | group::VTOP | group::VCENTER) => 1,
            Some(group::INSERT | group::NO_ALIGN | group::OUTPUT) => 2,
            _ => return false,
        };
        self.mode.meets(Modes::HORIZONTAL)
            && self.env.meaning(self.par) != Meaning::Primitive(Primitive::Mode(ModeCmd::Par))
            && self.int_parameter("partokencontext").is_none_or(|v| v >= context)
            && self.vertical_material(token)
    }

    pub(super) fn block_ended(&mut self) {
        let exact = self.exact();
        if self.in_inner_list() {
            return;
        }
        let text = &mut *self.out.facts.text;
        let at = text.at.len() as u32;
        if text.pars.last() != Some(&at) {
            text.pars.push(at);
            if !exact {
                text.open.push(at);
            }
        } else if exact && text.open.last() == Some(&at) {
            text.open.pop();
        }
    }

    /// A register set here loses its box where the group around ends (tex.web § 283), so the box can only be used in
    /// the list that group makes. A global one may be used anywhere.
    pub(crate) fn in_inner_list(&self) -> bool {
        let mut outer = self.env.nests().rev().flatten().take_while(|n| !matches!(n.target, Some((_, true, _))));
        outer.any(|n| n.target.is_none() && n.mode.meets(Modes::HORIZONTAL))
    }

    fn in_cell(&self) -> bool {
        self.env.in_alignment() && self.in_inner_list()
    }

    /// tex.web § 1096
    pub(crate) fn end_graf(&mut self) {
        self.par_inserted = None;
        if self.mode.meets(Modes::HORIZONTAL) {
            // tex.web § 816
            self.open_spaces.truncate(self.spaces_wait());
            self.taken_space = None;
            self.set_badness(None);
        }
        // tex.web § 1096: `end_graf` resets the error count.
        self.tex_errors = 0;
        let list = self.list.and(Modes::ANY_VERTICAL);
        let to = if list.is_empty() { Modes::VERTICAL } else { list };
        let graf = self.mode.and(Modes::HORIZONTAL);
        let only = graf == self.mode;
        self.mode = self.mode.map(|m| if m == Modes::HORIZONTAL { to } else { m });
        // tex.web § 1094
        if graf.is_empty() {
            if self.mode == Modes::VERTICAL {
                self.build_page(self.position_span());
            }
            let language = self.hyph_state();
            self.mark_hyphens(false, language);
            return;
        }
        if self.in_cell() {
            let null = self.natural.is_some_and(|n| n.tail[0] == Last::Empty);
            crate::analysis::observe::cell_paragraph_ends(self, null);
        }
        let Some(mut n) = *self.natural else {
            self.block_ended();
            self.mark_hyphens(false, None);
            self.set_prevgraf(Value::Unknown);
            return;
        };
        // tex.web §§ 1096, 987: a paragraph that holds something adds lines to the main vertical list.
        let followed = !matches!(n.tail[0], Last::Empty) && n.tail[0] != Last::UNKNOWN;
        let lines = !n.prior || followed;
        if only && to == Modes::VERTICAL && (lines || self.page_touched) {
            self.touch_page(lines);
        }
        // tex.web § 1096
        if n.para.led && !lines {
            n.forced.box_missing(n.tail[0] != Last::Empty);
        }
        if lines && only {
            n.boxes = n.boxes.saturating_add(1);
        }
        // tex.web § 889, tex.web § 1096
        let lined = n.wide.max(self.line_shape()[1]);
        let prior = n.prior || !only;
        let mut tail = [Last::UNKNOWN; TAIL];
        // tex.web § 889
        let end = Last::HBox(None).followed_by(n.para.moved);
        tail[0] = match (n.tail[0], prior) {
            (Last::Empty, _) => n.para.below,
            (_, true) => end.merge(n.para.below),
            _ => end,
        };
        if only && to == Modes::VERTICAL {
            *self.main_tail = tail[0];
        }
        // tex.web § 1096, tex.web § 816, tex.web § 890
        let mut before = n;
        if n.tail[0] != Last::Empty {
            self.set_line(&mut n, true);
            let lines = self.line_shrinks(&before, &n);
            n.shrinks[0] = n.shrinks[0].and(if prior { lines.perhaps() } else { lines });
            self.block_ended();
            self.par_kept = true;
        }
        let rigid = |g: Option<crate::engine::value::Glue>| g.is_some_and(|g| g.stretch.amount == 0);
        if self.out.document_depth.is_some()
            && before.tail[0] != Last::Empty
            && rigid(self.glue_parameter("leftskip"))
            && rigid(self.glue_parameter("rightskip"))
        {
            let text = &mut *self.out.facts.text;
            let at = text.at.len() as u32;
            if text.pars.last() == Some(&at) && text.rigid.last() != Some(&at) {
                text.rigid.push(at);
            }
        }
        n.para.lost |= self.engine_value_set("localbox");
        if n.para.lines == (1, 1) && !n.para.lost && !self.in_inner_list() {
            let text = &mut *self.out.facts.text;
            let (at, start) = (text.at.len() as u32, text.par_starts.last().map_or(0, |s| s.0));
            let k = text.lines.partition_point(|l| l.0 <= start);
            if text.lines[k..] == [(at, crate::analysis::facts::LineEnd::Unknown)] {
                text.lines[k].1 = crate::analysis::facts::LineEnd::Line;
            }
        }
        // tex.web § 890
        if n.para.lines.1 > 1 && self.line_penalty_may_force() {
            *self.material |= BREAKS;
        }
        // tex.web § 902
        self.mark_hyphens(n.para.lines.1 <= 1 && !n.para.lost, n.para.language.filter(|_| n.para.spoken.is_none()));
        if n.para.lost {
            (n.para.along, n.para.depth, n.prev_depth) = (Dim::ANY, Dim::ANY, Some(Dim::ANY));
            n.first.take(Dim::ANY);
        }
        // tex.web § 890
        let (lo, hi) = if n.para.lost {
            (0, crate::engine::value::WORD_MAX)
        } else {
            (i64::from(n.para.lines.0), i64::from(n.para.lines.1))
        };
        let lo = if prior { 0 } else { lo };
        self.set_prevgraf(Value::from_num(
            crate::engine::value::Quantity::Int,
            crate::engine::value::Num::range(lo, hi),
        ));
        if prior {
            n.para.along = n.para.along.join(before.para.along);
            n.para.depth = n.para.depth.join(before.para.depth);
            n.first = n.first.join(before.first);
            n.prev_depth = join_prev(n.prev_depth, before.prev_depth);
        }
        let after = Natural {
            along: n.para.along,
            height: Dim::ANY,
            depth: n.para.depth,
            // tex.web § 1096
            wide: match (n.tail[0], prior) {
                (Last::Empty, _) => n.wide,
                (_, true) => n.wide.join(lined),
                _ => lined,
            },
            first: n.first,
            prior: true,
            capped: n.capped,
            tail,
            boxes: n.boxes,
            shrinks: [n.shrinks[0], Shrinks::default()],
            prev_depth: n.prev_depth,
            ..Natural::default()
        };
        let mut after = after;
        let moved = before.para.moved.is_some() && !self.moves_marks(&before);
        if only && to == Modes::INTERNAL_VERTICAL {
            self.lone_line(&before, &n, &mut after);
            after.para.items = self.line_record(&before, &n).filter(|_| n.forced == before.forced && !moved);
            after.forced = n.forced;
            let boxed = n.forced.end_boxed();
            if !n.forced.is_empty() && boxed != Some(true) {
                after.tail = [Last::UNKNOWN; TAIL];
                (after.tail[0], after.tail[1]) = (Last::unknown(boxed), Last::Penalty(EJECT_PENALTY));
            }
        }
        // tex.web § 1005: past the page goal TeX broke at a place not followed, so the record is dropped.
        let past = |m: &mut Self| after.along.lo > m.page_goal().hi;
        if only && to == Modes::VERTICAL && n.forced.is_empty() && !moved && !past(self) {
            let list = self.line_record(&before, &n);
            // A routine set in a group, such as that of `multicols`, splits its page again, so it needs each line.
            after.para.items = if self.local_output() { list } else { list.and_then(|id| self.kp_folded(id)) };
        }
        *self.natural = Some(if only { after } else { after.join(n) });
        // tex.web § 669
        if only && to == Modes::VERTICAL {
            *self.main_depth = after.depth;
        }
        self.shrinks_reach_page();
        // tex.web § 889
        if self.mode == Modes::VERTICAL && !n.forced.is_empty() {
            let kept = before.para.vlist.replace(0);
            let list = self.line_record(&before, &n).filter(|_| only);
            before.para.vlist = kept;
            if !list.is_some_and(|list| self.lines_onto_page(&before, list)) {
                self.replay_forced(&n.forced, true);
            }
        }
    }

    /// tex.web §§ 889, 1005, tex.web § 1026
    fn lines_onto_page(&mut self, before: &Natural, list: u32) -> bool {
        use crate::engine::linebreak::{Kp, vpack};
        let items = self.kp_list(list);
        let size = |items: &[Kp]| vpack(items, crate::engine::value::MAX_DIMEN);
        let breaks = |k: &Kp| matches!(k, Kp::Penalty(..=EJECT_PENALTY));
        let Some(at) = items.iter().position(breaks) else { return false };
        let Kp::Penalty(p) = items[at] else { return false };
        let sure = |runs: &Breaks| runs.runs().all(|r| r.may == May::Is && r.way.of == 0);
        let count = |runs: &Breaks| runs.runs().filter(|r| !r.is_box()).map(Forced::count).sum::<usize>();
        if before.para.since != (0, 0)
            && !(sure(&before.forced) && count(&before.forced) == items.iter().filter(|k| breaks(k)).count())
        {
            return false;
        }
        let adjusts =
            self.kp_list(before.para.items.expect("a recorded paragraph")).into_iter().fold(Dim::exact(0), |sum, k| {
                match k {
                    Kp::Moved(Some(list)) => {
                        let [_, x, d] = size(&self.kp_list(list));
                        x.extended_by(d.at_least_zero()).extended_by(sum)
                    }
                    _ => sum,
                }
            });
        let Some(mut n) = *self.natural else { return false };
        let [_, x, d] = size(&items[..at]);
        // tex.web § 1001
        let first = items.iter().find_map(|k| if let Kp::Box { h, .. } = *k { Some(h) } else { None });
        let top = match (before.para.top, first) {
            (Some(top), Some(h)) => top.reduced_by(Dim::exact(h)).at_least_zero(),
            _ => Dim::exact(0),
        };
        n.along = before.para.along.extended_by(before.para.depth).reduced_by(adjusts);
        let above = n.along.extended_by(top);
        (n.along, n.depth) = (above.extended_by(x), d);
        let mut base = Natural { along: above, depth: Dim::exact(0), ..n };
        (base.tail, base.undo) = ([Last::UNKNOWN; TAIL], [None; TAIL]);
        base.tail[0] = before.para.below;
        (n.tail, n.below) = ([Last::UNKNOWN; TAIL], None);
        n.unpacked(&base, &items[..at]);
        n.para.items = before.para.vlist;
        items[..at].iter().for_each(|k| self.kp_push(&mut n.para.items, *k));
        (*self.main_tail, *self.main_depth) = (n.tail[0], n.depth);
        *self.natural = Some(n);
        let rest = self.vlist(items[at + 1..].to_vec());
        self.set_list_slot("par.back", Some(rest));
        let span = self.position_span();
        let mut text = self.own_penalty(p, span);
        text.push(self.own_command("\u{2}adjust list", Primitive::Mode(ModeCmd::Vertical(Material::Waiting)), span));
        self.push_tokens(text.into());
        true
    }

    /// tex.web § 889
    pub(super) fn record_adjust(&mut self, list: Option<Natural>) {
        use crate::engine::linebreak::{Kp, vpack};
        let Some((list, id)) = list.and_then(|m| Some((m, m.para.items?))) else { return };
        let [_, x, d] = vpack(&self.kp_list(id), crate::engine::value::MAX_DIMEN);
        if !list.along.agrees(x) || !list.depth.agrees(d) {
            return;
        }
        if let Some(mut n) = *self.natural
            && let Some((Kp::Moved(None), before)) = self.kp_last(n.para.items)
        {
            n.para.items = Some(before);
            self.kp_push(&mut n.para.items, Kp::Moved(Some(id)));
            *self.natural = Some(n);
        }
    }

    /// Only marks and inserts move out of its lines, which take no room.
    fn moves_marks(&self, n: &Natural) -> bool {
        use crate::engine::linebreak::Kp;
        n.para.items.is_some_and(|id| {
            self.kp_list(id).iter().all(|k| match *k {
                Kp::Moved(Some(list)) => self.kp_list(list).iter().all(|k| matches!(k, Kp::Mark(..) | Kp::Whatsit)),
                k => !k.moves_out() || matches!(k, Kp::Mark(..)),
            })
        })
    }

    /// tex.web §§ 889-890: the vertical list with the lines of the paragraph, each alone or all as one loose item.
    pub(super) fn line_record(&mut self, before: &Natural, n: &Natural) -> Option<u32> {
        let lines = std::mem::take(&mut self.scratch.lines);
        if before.tail[0] == Last::Empty {
            return before.para.vlist;
        }
        self.lines_recorded(before, n, lines).or_else(|| self.lines_loose(before, n))
    }

    /// The lines as one item, behind the marks and inserts that move out of them.
    fn lines_loose(&mut self, before: &Natural, n: &Natural) -> Option<u32> {
        use crate::engine::linebreak::{Kp, Loose};
        let mut items = before.para.vlist;
        if n.forced != before.forced || n.para.lines.1 > 1 && self.line_penalty_may_force() {
            return None;
        }
        for k in self.kp_list(before.para.items?) {
            match k {
                Kp::Moved(None) => return None,
                Kp::Moved(Some(list)) => (self.kp_list(list).into_iter())
                    .filter(|k| matches!(k, Kp::Mark(..) | Kp::Whatsit))
                    .for_each(|k| self.kp_push(&mut items, k)),
                Kp::Mark(..) => self.kp_push(&mut items, k),
                _ => {}
            }
        }
        let of = if before.prior { Loose::Any } else { Loose::Box };
        let wide = self.line_shape()[1];
        self.kp_push(&mut items, Self::loose_lines(&before.para, n, wide, of));
        items
    }

    /// What the paragraph so far added to the vertical list since `before`. `\topskip` is not of that list.
    pub(super) fn loose_lines(
        before: &Para,
        n: &Natural,
        w: Dim,
        of: crate::engine::linebreak::Loose,
    ) -> crate::engine::linebreak::Kp {
        use crate::engine::linebreak::Kp;
        let mut h = n.para.along.reduced_by(before.along.extended_by(before.depth));
        if let Some(top) = before.top.filter(|_| n.para.top.is_none() && !h.is_any()) {
            h = Dim::range(h.lo - top.hi.max(0), h.hi);
        }
        match n.para.lost {
            true => Kp::Loose { w, h: Dim::ANY, d: Dim::ANY, of },
            false => Kp::Loose { w, h, d: n.para.depth, of },
        }
    }

    fn lines_recorded(
        &mut self,
        before: &Natural,
        n: &Natural,
        lines: Vec<(Scaled, Scaled, Option<Scaled>, bool, usize)>,
    ) -> Option<u32> {
        use crate::engine::linebreak::{Kind, Kp};
        let mut items = before.para.vlist;
        let hlist = self.kp_list(before.para.items?);
        if before.prior || before.para.lines != before.para.since || n.para.lost || hlist.iter().any(|k| k.loose()) {
            return None;
        }
        let since = before.para.since;
        let added = (n.para.lines.0.checked_sub(since.0)?, n.para.lines.1.checked_sub(since.1)?);
        // tex.web § 889
        let mut adjusts = Vec::new();
        for (at, k) in hlist.iter().enumerate().filter(|(_, k)| k.moves_out()) {
            match *k {
                Kp::Moved(Some(list)) => adjusts.push((at, self.kp_list(list))),
                Kp::Mark(..) => adjusts.push((at, vec![*k])),
                _ => return None,
            }
        }
        let mut adjusts = adjusts.into_iter().peekable();
        let lines = match lines {
            lines if !lines.is_empty() && added == (lines.len() as u32, lines.len() as u32) => lines,
            _ if added == (1, 1) => {
                let (h, d) = (before.height.at_least_zero().known()?, before.depth.at_least_zero().known()?);
                vec![(h, d, None, false, hlist.len())]
            }
            _ => return None,
        };
        // An indented line stands for its reach, and is no box to take back.
        let [width, reach] = self.line_shape();
        let (w, kind) = match (width.known(), reach.known()) {
            (Some(w), Some(reach)) if w == reach => (w, Kind::H(Default::default())),
            (Some(_), Some(reach)) => (reach, Kind::Indented),
            // a lone line before any hanging one stands as in a plain paragraph
            _ if lines.len() == 1 && self.int_parameter("hangafter").is_some_and(|k| k > 0) && self.no_par_shape() => {
                (self.first_line_width().known()?, Kind::H(Default::default()))
            }
            _ => return None,
        };
        let display = self.mode.within(Modes::ANY_HORIZONTAL);
        let pens = self.line_penalties(lines.len(), display)?;
        // Only `\lastbox` asks for a line's natural width, and it takes nothing from the page (tex.web § 1080).
        let page = self.on_main_list();
        let mut prev = before.above();
        for (k, &(h, d, line, disc, end)) in lines.iter().enumerate() {
            let line = line.filter(|_| !page);
            if let Some(pd) = prev {
                let g = self.interline_spec(pd, Dim::exact(h))?;
                self.kp_push(&mut items, Kp::glue(g));
            }
            self.kp_push(&mut items, Kp::Box { w, h, d, chr: None, lig: 0, line, kind });
            while let Some((_, list)) = adjusts.next_if(|(at, _)| *at <= end || k + 1 == lines.len()) {
                list.into_iter().for_each(|k| self.kp_push(&mut items, k));
            }
            // tex.web § 890
            if let Some(&pen) = pens.get(k) {
                let pen = pen + if disc { self.int_parameter("brokenpenalty")? } else { 0 };
                if pen != 0 {
                    self.kp_push(&mut items, Kp::Penalty(pen));
                }
            }
            prev = Some(Dim::exact(d));
        }
        items
    }

    /// tex.web § 890
    fn line_penalties(&mut self, count: usize, display: bool) -> Option<Vec<i64>> {
        let [widow, widows] = match display {
            true => ["displaywidowpenalty", "displaywidowpenalties"],
            false => ["widowpenalty", "widowpenalties"],
        };
        for array in ["interlinepenalties", "clubpenalties", widows] {
            if self.penalty_array_count(array) != Some(0) {
                return None;
            }
        }
        let [inter, club, widow] = ["interlinepenalty", "clubpenalty", widow].map(|p| self.int_parameter(p));
        let (inter, club, widow) = (inter?, club?, widow?);
        Some(
            (1..count)
                .map(|line| inter + if line == 1 { club } else { 0 } + if line + 1 == count { widow } else { 0 })
                .collect(),
        )
    }

    fn penalty_array_count(&mut self, array: &str) -> Option<i64> {
        match self.out.interner.lookup(&format!("\u{4}{array}.count")) {
            Some(sym) if self.env.get(sym).is_some() => self.env.value(sym).as_int(),
            _ => Some(0),
        }
    }

    /// tex.web § 890, etex_man § 3.12
    pub(super) fn line_penalty_may_force(&mut self) -> bool {
        let mut least = 0;
        for (param, array, add) in [
            ("interlinepenalty", "interlinepenalties", false),
            ("clubpenalty", "clubpenalties", true),
            ("widowpenalty", "widowpenalties", true),
            ("displaywidowpenalty", "displaywidowpenalties", true),
            ("brokenpenalty", "", true),
        ] {
            let count = if array.is_empty() { Some(0) } else { self.penalty_array_count(array) };
            let values: Vec<_> = match count {
                Some(0) => vec![self.int_parameter(param)],
                Some(k) => (1..=k).map(|i| self.engine_int(&format!("{array}.{i}"))).collect(),
                None => vec![None],
            };
            let Some(low) = values.into_iter().try_fold(i64::MAX, |m, v| v.map(|v| m.min(v))) else { return true };
            least += if add { low.min(0) } else { low };
        }
        least <= EJECT_PENALTY
    }

    /// tex.web §§ 1145, 1199-1205
    pub(crate) fn display_may_force(&mut self) -> bool {
        self.line_penalty_may_force()
            || ["predisplaypenalty", "postdisplaypenalty"]
                .iter()
                .any(|p| self.int_parameter(p).is_none_or(|v| v <= EJECT_PENALTY))
    }

    pub(super) fn arm_of(&mut self, arms: usize, refused: usize, span: Span) -> usize {
        let (by, mut taken) = (self.intern("penalty"), None);
        self.split(by, span, arms, |_, arm| {
            taken = Some(arm);
            true
        });
        taken.unwrap_or_else(|| {
            self.breaks_cut(span);
            refused
        })
    }

    pub(super) fn breaks_cut(&mut self, span: Span) {
        let message = "too many possible page breaks here: page numbers from here on may differ";
        self.diagnose(Code::PageBreaksCut, span, message.into());
    }

    fn own_command(&mut self, name: &str, p: Primitive, span: Span) -> Token {
        let sym = self.intern(name);
        self.env.set(sym, crate::engine::env::Binding::builtin(Meaning::Primitive(p)), true);
        Token::new(Tok::Cs(sym), span)
    }

    fn own_penalty(&mut self, p: i64, span: Span) -> Vec<Token> {
        use crate::engine::builtins::Typeset;
        let penalty = self.own_command("\u{2}adjust penalty", Primitive::Typeset(Typeset::Number), span);
        let digits =
            p.to_string().chars().map(|c| (c, Catcode::Other)).chain([(' ', Catcode::Space)]).collect::<Vec<_>>();
        std::iter::once(penalty).chain(digits.into_iter().map(|(c, cat)| Token::new(Tok::Chr(c, cat), span))).collect()
    }

    /// Replays the forced breaks of material moved onto the page as commands no document redefines. `sized`: its size
    /// is already on the page.
    pub(super) fn replay_forced(&mut self, forced: &Breaks, sized: bool) {
        let span = self.position_span();
        let own = |m: &mut Self, name: &str, p: Primitive| m.own_command(name, p, span);
        let vertical = |material: Material| Primitive::Mode(ModeCmd::Vertical(material));
        let unknown = own(self, "\u{2}adjust break", vertical(Material::Break));
        let length = self.page_length().hi.max(0);
        let most = |of: Scaled| vertical(Material::Rows { boxed: true, most: Some(of) });
        let (first, behind) = match sized {
            true => (own(self, "\u{2}adjust box", most(0)), own(self, "\u{2}adjust rest", most(length))),
            false => {
                let rows = own(self, "\u{2}rows", vertical(Material::Rows { boxed: true, most: None }));
                (rows, rows)
            }
        };
        let mut between = first;
        let mut text = Vec::new();
        let mut taken = 0;
        for run in forced.runs() {
            if run.way.first {
                taken = self.arm_of(usize::from(run.way.of), 0, span);
            }
            if run.way.of > 0 && usize::from(run.way.index) != taken {
                continue;
            }
            let count = run.count();
            let most = count.min(FORCED);
            let (kept, box_after) = match run.may {
                May::Is => (count, false),
                May::Be => (count * (1 - self.arm_of(2, 0, span)), false),
                May::BePart => {
                    let arm = self.arm_of(2 * (most + 1), 2 * most, span);
                    (arm / 2, arm % 2 == 1)
                }
            };
            if run.may == May::BePart && kept == most && count > most {
                self.breaks_cut(span);
            }
            for (p, boxed) in run.breaks().take(kept) {
                if boxed {
                    text.push(between);
                }
                match p {
                    _ if run.is_box() => {}
                    Some(p) => text.extend(self.own_penalty(i64::from(p), span)),
                    None => text.push(unknown),
                }
                if !run.is_box() {
                    between = behind;
                }
            }
            if box_after {
                text.push(between);
            }
        }
        if sized && text.contains(&behind) {
            self.set_page_length(self.page_length().join(Dim::exact(0)));
        }
        if !sized {
            text.push(own(self, "\u{2}marks", vertical(Material::Rows { boxed: false, most: None })));
        }
        self.push_tokens(std::rc::Rc::from(text));
    }

    /// tex.web § 1070
    pub(crate) fn normal_paragraph(&mut self, certain: bool) {
        let engine = |m: &mut Self, key: &str| m.intern(&format!("\u{4}{key}"));
        let mut resets = Vec::new();
        for (name, default) in
            [("looseness", Value::Int(0)), ("hangindent", Value::Dimen(0)), ("hangafter", Value::Int(1))]
        {
            resets.push((self.intern(name), default));
        }
        for key in ["parshape", "interlinepenalties.count"] {
            resets.push((engine(self, key), Value::Int(0)));
        }
        for (sym, default) in resets {
            let value = self.env.value(sym);
            if value != default {
                let value = if certain { default } else { value.join(&default, self.env.sets) };
                self.env.set_value(sym, value, false);
            }
        }
    }

    pub(super) fn note_paragraph_end(&mut self, at: Span) {
        let Some(call) = self.out.graph.reader.and_then(|r| self.out.graph.vertex(r)) else { return };
        let (name, from) = (call.name, call.span);
        if (at.file == from.file && at >= from) || !self.own_file(from.file) {
            return;
        }
        self.out.facts.paragraph_enders.insert(name);
    }
}
