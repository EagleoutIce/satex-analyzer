//! Mode tests, paragraphs and line breaking.

use super::*;

/// The modes `\ifvmode`, `\ifhmode`, `\ifmmode` and `\ifinner` test for.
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
    /// `\ifvmode`, `\ifhmode`, `\ifmmode`, `\ifinner` (tex.web § 501).
    pub(crate) fn mode_test(&self, cond: Cond) -> Option<bool> {
        let class = mode_class(cond).unwrap_or(Modes::INNER);
        self.tested_mode().test(class)
    }

    /// The modes a test sees: between an alignment's rows it is expanded in `align_peek`, before a row begins, so in the
    /// mode of the alignment's own list, internal vertical of an `\halign`, restricted horizontal of a `\valign`
    /// (tex.web §§ 774, 785).
    fn tested_mode(&self) -> Modes {
        match self.halign().filter(|_| self.between_rows()) {
            Some(nest) => Self::rows(&nest),
            None => self.mode,
        }
    }

    /// The modes where the test is true, and where it is false.
    pub(crate) fn mode_parts(&self, cond: Cond) -> Option<(Modes, Modes)> {
        let class = mode_class(cond)?;
        let mode = self.tested_mode();
        Some((mode.and(class), mode.without(class)))
    }

    /// A token list parameter such as `\everypar`: `None` when unknown.
    pub(super) fn every(&mut self, name: &str) -> Option<Rc<[Token]>> {
        let sym = self.intern(name);
        match self.env.value(sym) {
            Value::Toks(tokens) => Some(tokens),
            _ => None,
        }
    }

    /// A parameter or register a join left a few values: one path for each.
    pub(crate) fn split_values(&mut self, sym: Sym, span: Span) {
        if let Some(values) = self.env.read_value(sym).and_then(|b| b.value.exacts()).filter(|v| v.len() > 1) {
            self.split(sym, span, values.len(), |m, arm| m.refine_value(sym, values[arm].clone()));
        }
    }

    /// tex.web § 323 `begin_token_list` of `\everypar` and relatives.
    pub(super) fn insert_every(&mut self, name: &str, span: Span) {
        let sym = self.intern(name);
        self.split_values(sym, span);
        match self.every(name) {
            Some(tokens) if !tokens.is_empty() => {
                let sym = self.intern(name);
                self.push_inserted(sym, tokens, span);
            }
            Some(_) => {}
            None => self.diagnose(
                Severity::Assumption,
                "unknown-token-list",
                span,
                format!("\\{name} is unknown here, and what it holds was not run"),
            ),
        }
    }

    /// One path per mode group, each rereading `token`, which depends on the mode.
    pub(super) fn split_mode(&mut self, token: Token, part: Modes) -> bool {
        let rest = self.mode.without(part);
        if part.is_empty() || rest.is_empty() {
            return false;
        }
        let by = token.cs().or_else(|| self.active_cs(token)).unwrap_or_else(|| self.intern("ifvmode"));
        let parts = [part, rest];
        // Each path begins with `token` given back. Paths must read it before they
        // can meet, or they meet at once in the modes they split.
        self.split(by, token.span, 2, move |m, arm| {
            let Some(&modes) = parts.get(arm) else { return false };
            m.mode = modes;
            // They came through one `\fi`, but meet only once in one mode.
            m.fi_mark = m.fi_mark.map(|(at, depth, _)| (at, depth, true));
            m.mode_split = Some((token.span, m.conds.len()));
            m.unread(token);
            true
        })
    }

    /// Horizontal material in a vertical mode starts a paragraph (tex.web § 1090:
    /// `back_input; new_graf`). `true` when it did, `false` to obey `token` as is.
    pub(crate) fn horizontal_material(&mut self, token: Token) -> bool {
        *self.material |= MATERIAL | BOXED;
        // A paragraph the main vertical list gets the lines of.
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

    /// tex.web § 1091 `new_graf`.
    pub(super) fn new_graf(&mut self, span: Span, indented: bool) {
        self.set_engine("par.shrink", Value::Int(0), true);
        let on_page = self.mode == Modes::VERTICAL;
        if on_page && !self.page_empty() {
            self.page_takes_glue("parskip");
        }
        if on_page {
            // the letter that began it, else the call read from the user's file that set it
            let call = self.file_call.map(|c| c.1).filter(|c| self.own_file(c.file));
            let start = if self.own_file(span.file) { Some(span) } else { call };
            let text = &mut *self.out.facts.text;
            let at = text.at.len() as u32;
            if let Some(start) = start
                && text.par_starts.last().is_none_or(|s| s.0 < at)
                && text.par_starts.len() < self.cfg.limits.facts
            {
                text.par_starts.push((at, start));
            }
        }
        self.mode = self.mode.map(|m| if m.meets(Modes::ANY_VERTICAL) { Modes::HORIZONTAL } else { m });
        if self.in_cell()
            && let Some(width) = self.line_shape()[0].known()
        {
            crate::analysis::observe::align(self, crate::analysis::facts::Align::Par(width));
        }
        // A new horizontal list follows only its tail and space factor; the
        // vertical list it goes onto parks its fields for `end_graf`.
        let outer = self.natural.unwrap_or_else(Natural::any);
        let language = self.hyph_state();
        // tex.web § 1091: `\parskip` goes onto a list that is not empty.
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
        // § 1000: an empty page discards the glue above its first line,
        // which takes `\topskip` (§ 1001).
        let top = (on_page && self.page_empty()).then(|| self.topskip());
        let (skip, first, depth, prev_depth) = match top {
            Some(_) => (Dim::exact(0), First::default(), Dim::exact(0), None),
            None => (skip, first, outer.depth, outer.prev_depth),
        };
        // The vertical list's record goes on below `\parskip` (§ 1091).
        let mut vlist = outer.para.items;
        match (below, parskip) {
            // § 1000: an empty page keeps none of the glue, kerns and penalties it was given.
            _ if top.is_some() => {
                let kept = vlist.map(|id| self.kp_list(id)).map(|list| {
                    use crate::engine::linebreak::Kp;
                    list.into_iter().filter(|k| !matches!(k, Kp::Glue { .. } | Kp::Kern { .. } | Kp::Penalty(_)))
                });
                vlist = kept.and_then(|kept| {
                    let mut items = Some(0);
                    kept.for_each(|k| self.kp_push(&mut items, k));
                    items
                });
            }
            (Last::Empty, _) => {}
            (Last::Glue(..), Some(g)) => self.kp_push(&mut vlist, crate::engine::linebreak::Kp::glue(g)),
            _ => vlist = None,
        }
        // tex.web § 1091: the indent box is `\parindent` wide, and the list has the size of its one line.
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
        // The paragraph's first line comes after the breaks before it.
        if let Some(n) = &mut *self.natural {
            n.forced.box_follows();
            n.para.led = n.forced != outer.forced;
        }
        if indented {
            self.record_item(indent.known().map(|w| crate::engine::linebreak::Kp::boxed(w, 0, 0)));
        }
        // tex.web § 1091.
        self.set_prevgraf(Value::Int(0));
        self.insert_every("everypar", span);
        // § 1091: a paragraph begun on the main vertical list builds the page.
        if on_page {
            self.build_page(span);
        }
    }

    /// The one line `before` sets on the empty list `after`: its size, and the left margin kern
    /// pdfTeX's `post_line_break` puts first, from the character or ligature it starts with (none known otherwise).
    /// Without a legal break it is one line (tex.web § 863), with the list's height and depth intervals and no kern known.
    pub(super) fn lone_line(&mut self, before: &Natural, n: &Natural, after: &mut Natural) {
        if before.prior || before.first.may_be() || n.para.below != Last::Empty {
            return;
        }
        let head = before.para.items.and_then(|i| self.kp_list(i).first().copied());
        let [width, reach] = self.line_shape();
        let (Some(w), true, h, d) = (width.known(), n.first.is_held(), n.first.value(), n.para.depth) else { return };
        if reach != width || w < 0 || n.para.lost || n.para.lines != (1, 1) || n.para.along != h {
            return;
        }
        // What moved out of it (§ 889) is on the list too. Sizes that add up mean no forced break is.
        let sized = h.known().is_some() && d.known().is_some();
        if before.para.moved.is_some() || !sized && !n.forced.is_empty() {
            return;
        }
        // pdfTeX's `char_pw` takes a ligature's `lig_char`, which a ligature box holds here.
        let kern = match head {
            Some(crate::engine::linebreak::Kp::Box { chr: Some((font, c)), .. }) if sized => {
                self.left_margin_kern(font, c)
            }
            _ => None,
        };
        after.emptied();
        after.tail[0] = Last::Box;
        (after.held, after.boxes) = (1, 1);
        // § 889: its list is the paragraph's with the final glue gone (§ 816)
        // and the skips around it.
        let end = match before.tail[0] {
            Last::Glue(w, ..) => w,
            _ => Dim::exact(0),
        };
        let skips = ["leftskip", "rightskip", "parfillskip"].map(|g| self.glue_natural(g));
        let sum = skips.into_iter().fold(before.along.reduced_by(end), Dim::extended_by).known();
        // Too wide but for its shrink, which the breaker added up.
        let sum = match self.overfull_rule(sum.map(|s| s - w)).known() {
            Some(0) => sum,
            _ => self.scratch.lines.first().and_then(|l| l.2),
        };
        after.line = Some((w, h, d, kern, sum));
    }

    /// pdfTeX's left `char_pw`: `\lpcode` thousandths of the font's quad, rounded, taken away at a line start when `\pdfprotrudechars` is positive.
    pub(super) fn left_margin_kern(&mut self, font: u32, c: u32) -> Option<Scaled> {
        if self.int_parameter("pdfprotrudechars")? <= 0 {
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
        // `round_xn_over_d`: a remainder of half or more rounds up.
        let (x, d) = (i128::from(quad) * i128::from(lp), 1000);
        let w = x / d + i128::from(2 * (x % d) >= d);
        Some(-Scaled::try_from(w).ok()?)
    }

    /// The tail item, where the list is followed.
    pub(crate) fn set_tail(&mut self, last: Last) {
        if let Some(n) = &mut *self.natural {
            n.tail[0] = last;
        }
    }

    /// tex.web § 646 `last_badness`, set by every `hpack` and `vpack`;
    /// `None` where not followed.
    pub(crate) fn set_badness(&mut self, badness: Option<i64>) {
        let sym = self.intern("badness");
        self.env.set_value(sym, badness.map_or(Value::Unknown, Value::Int), true);
    }

    /// tex.web §§ 658-667 `hpack`: the badness of list `n` packed to `w`,
    /// from its glue per order; `None` where its items are not followed.
    pub(super) fn hpack_badness(&self, n: &Natural, w: Dim) -> Option<i64> {
        Some(self.pack_badness(&self.kp_list(n.para.items?), n.along.known()?, w.known()?))
    }

    /// tex.web § 664: how far list `n` packed to `w` is too wide, its finite
    /// shrink used up; zero where infinite shrink takes any excess or the
    /// list is empty.
    pub(super) fn hpack_excess(&self, n: &Natural, w: Dim) -> Option<Scaled> {
        let items = self.kp_list(n.para.items?);
        let [_, shrink] = Self::kp_glue(&items);
        let x = n.along.known()? - w.known()? - shrink[0];
        Some(if items.is_empty() || shrink[1..].iter().any(|&s| s != 0) { 0 } else { x })
    }

    /// §§ 658-667, 672-678: the badness of recorded list `items` of
    /// natural size `natural` packed to `to`.
    pub(super) fn pack_badness(&self, items: &[crate::engine::linebreak::Kp], natural: Scaled, to: Scaled) -> i64 {
        let x = to - natural;
        let [stretch, shrink] = Self::kp_glue(items);
        let total = if x > 0 { stretch } else { shrink };
        // §§ 659, 665: only finite glue in a list that is not empty counts.
        if x == 0 || items.is_empty() || total[1..].iter().any(|&t| t != 0) {
            return 0;
        }
        // § 664: a list that cannot shrink enough is overfull.
        if x < 0 && total[0] < -x { 1_000_000 } else { crate::engine::linebreak::badness(x.abs(), total[0]) }
    }

    /// `\prevgraf` (tex.web § 1244): not grouped.
    pub(super) fn set_prevgraf(&mut self, v: Value) {
        let sym = self.intern("prevgraf");
        self.env.set_value(sym, v, true);
    }

    /// tex.web §§ 847-848, 889: without `\parshape` or `\hangindent`, every
    /// line of a paragraph is packed to exactly `\hsize`.
    pub(crate) fn line_width(&mut self) -> Dim {
        self.line_shape()[0]
    }

    /// The width of a paragraph's first line (tex.web § 848): every line's, else `\parshape`'s first
    /// (listings' breaking lines set two).
    pub(crate) fn first_line_width(&mut self) -> Dim {
        let width = self.line_width();
        match self.engine_slot_int("parshape", "parshape") {
            Some(1..) if width.known().is_none() => {
                let l = self.engine_sym_fmt(format_args!("parshape.l1"));
                self.env.value(l).as_dimen().map_or(width, Dim::exact)
            }
            _ => width,
        }
    }

    /// The width every line is packed to, and its shift right of the reference point:
    /// its indent (tex.web § 889 `shift_amount`). An alike `\parshape` (§ 848), as `\list` sets, gives both.
    pub(crate) fn line_shape(&mut self) -> [Dim; 2] {
        let parshape = self.intern("\u{4}parshape");
        match self.env.value(parshape) {
            Value::Int(0) => {}
            Value::Unknown if self.env.get(parshape).is_none() => {}
            _ => return self.uniform_par_shape().map_or([Dim::ANY; 2], |(i, l)| [Dim::exact(l), Dim::exact(i + l)]),
        }
        if self.dimen_parameter("hangindent") != Dim::exact(0) {
            return [Dim::ANY; 2];
        }
        let hsize = self.dimen_parameter("hsize");
        [hsize, hsize]
    }

    /// The indent and length of every `\parshape` line, where all are known and alike.
    pub(super) fn uniform_par_shape(&mut self) -> Option<(Scaled, Scaled)> {
        let lines = self.engine_slot_int("parshape", "parshape")?;
        if !(1..=i64::from(self.limits.parshape_lines)).contains(&lines) {
            return None;
        }
        let mut shape = None;
        for k in 1..=lines {
            let (i, l) = (
                self.engine_sym_fmt(format_args!("parshape.i{k}")),
                self.engine_sym_fmt(format_args!("parshape.l{k}")),
            );
            let (i, l) = (self.env.value(i).as_dimen()?, self.env.value(l).as_dimen()?);
            if shape.is_some_and(|s| s != (i, l)) {
                return None;
            }
            shape = Some((i, l));
        }
        shape
    }

    /// `\baselineskip`, `\lineskip` and `\lineskiplimit` (tex.web § 679).
    pub(super) fn interline(&mut self) -> Option<Interline> {
        let skips = Interline {
            baseline: self.glue_natural("baselineskip"),
            line: self.glue_natural("lineskip"),
            limit: self.dimen_parameter("lineskiplimit"),
        };
        (!skips.baseline.is_any() && !skips.line.is_any() && !skips.limit.is_any()).then_some(skips)
    }

    /// tex.web § 888: the interline glue of infinite shrink above the lines `n` holds past those of `before`. It is read
    /// where the paragraph ends: that above lines a forced break set earlier may have been another.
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

    /// § 679: the interline glue above a box of height `h` after depth `d`.
    pub(super) fn interline_spec(&mut self, d: Dim, h: Dim) -> Option<crate::engine::value::Glue> {
        let (d, h, limit) = (d.known()?, h.known()?, self.dimen_parameter("lineskiplimit").known()?);
        let mut g = self.glue_parameter("baselineskip")?;
        g.width -= d + h;
        if g.width < limit { self.glue_parameter("lineskip") } else { Some(g) }
    }

    /// An integer parameter, zero where never set (tex.web § 240). `None` where it may be one of several:
    /// what is done then is the caller's, so engine code reads a number by name in no other way.
    pub(crate) fn int_parameter(&mut self, name: &str) -> Option<i64> {
        let sym = self.intern(name);
        // A name `\let` to another parameter reads that one (`\pdfprotrudechars` in LuaTeX).
        let sym = self.env.aliases.get(&sym).copied().unwrap_or(sym);
        match self.env.value(sym) {
            Value::Int(v) => Some(v),
            Value::Unknown if self.env.get(sym).is_none() => Some(0),
            _ => None,
        }
    }

    /// A glue parameter, `zero_glue` where never set.
    pub(crate) fn glue_parameter(&mut self, name: &str) -> Option<crate::engine::value::Glue> {
        let sym = self.intern(name);
        match self.env.value(sym) {
            Value::Glue(g) => Some(g),
            Value::Unknown if self.env.get(sym).is_none() => Some(Default::default()),
            _ => None,
        }
    }

    /// The line the paragraph has set since its last forced break ends at a penalty of -10000 or less
    /// (tex.web § 851), or at `\par` (`last`), where `line_break` drops a final glue and appends
    /// `\penalty10000\parfillskip` (§ 816). Its lines go into `n.para`.
    ///
    /// tex.web §§ 851-859: a line that fits with infinite stretch has badness 0 and costs `\linepenalty`²,
    /// which no break beats when penalties, `\adjdemerits` and hyphen demerits are not negative, the line
    /// before is `decent_fit` (§ 817) and `\looseness` is 0. Without a legal breakpoint it is one line however wide,
    /// else one line per breakpoint, each `hpack`ed (§ 889) between zero and the line's height and depth.
    pub(super) fn set_line(&mut self, n: &mut Natural, last: bool) {
        use std::hash::{Hash, Hasher};
        // § 826, once per paragraph, after § 816 dropped a last glue.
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
        // a paragraph broken whole at its end keeps its lines for its recorded list
        self.scratch.lines.clear();
        if let Some((lines, _)) = broken.as_ref().filter(|_| last && n.para.lines == n.para.since) {
            let line = |b: &crate::engine::linebreak::Broken| {
                let sum = self.overfull_rule(Some(b.excess)).known().map(|rule| b.natural + rule);
                (b.height, b.depth, sum, b.disc, b.at)
            };
            self.scratch.lines = lines.iter().map(line).collect();
        }
        self.note_lines(broken.as_ref().map(|b| &b.0[..]), n.para.wide);
        // No visit undoes it: a visit that proves nothing says nothing of another.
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
            // § 816 turns it into `\penalty10000`.
            n.drop_break();
        }
        // Finite stretch: badness at most `b` (§ 108, the glue stretches no less than nothing unless `awkward`).
        // One line costs (l+b)² (§ 859), no `\adjdemerits` for b ≤ 99 (§ 817). More lines cost at least 2l², so one line wins below that.
        let line_box = along.extended_by(left).extended_by(right);
        let least = [self.glue_parameter("leftskip"), self.glue_parameter("rightskip"), end]
            .into_iter()
            .try_fold(0, |s, g| g.map(|g| s + if g.stretch.order == 0 { g.stretch.amount } else { 0 }));
        let pre = self.int_parameter("pretolerance");
        // One line is the first: only its width counts.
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

    /// The overfull lines a segment broke into (tex.web § 889 packs each to
    /// the line width), unless margin kerns or expanded fonts change them;
    /// none where wide content set in it is reported instead (`covered`).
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

    /// Whether neither margin kerns nor expanded fonts change the lines.
    pub(crate) fn breaks_plainly(&mut self) -> bool {
        ["pdfprotrudechars", "pdfadjustspacing", "protrudechars", "adjustspacing", "XeTeXprotrudechars"]
            .iter()
            .all(|p| self.int_parameter(p).is_some_and(|v| v <= 0))
    }

    /// A box or rule set in a paragraph: wider than its lines, it sticks
    /// out whatever the line breaker does.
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

    /// tex.web §§ 664, 666: whether `hpack` reports a box `excess` too wide:
    /// overfull at all, then past `\hfuzz` or with `\hbadness` below 100.
    pub(super) fn reported(&mut self, excess: Scaled) -> Option<bool> {
        let fuzz = self.dimen_parameter("hfuzz").known()?;
        Some(excess > 0 && (excess > fuzz || self.int_parameter("hbadness")? < 100))
    }

    /// tex.web § 666: how wide the `\overfullrule` is that `hpack` puts at the end of a list `excess` too wide.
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

    /// One visit to the user's call that ended a line or box: `over` the
    /// count, largest excess and target width where it is surely overfull,
    /// `fits` where it surely is not. An exact run's visits all happen, so
    /// one that fits says nothing of another; one not known undoes all.
    pub(crate) fn note_overfull(&mut self, kind: Wide, over: Option<(u32, Scaled, Scaled)>, fits: bool) {
        let Some(at) = self.file_call.map(|c| c.1).filter(|c| self.own_file(c.file)) else { return };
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

    /// The current line's lines go below the paragraph's: one where `one`
    /// or there is no breakpoint, else up to one per breakpoint.
    pub(super) fn push_line(&mut self, n: &mut Natural, one: bool, skips: Interline) {
        let (h, d) = self.line_size(n, n.height.at_least_zero(), n.depth.at_least_zero());
        if n.para.breakpoints == 0 || one {
            n.stack_lines((1, 1), h, d, skips);
            // A line with infinite stretch has badness 0 (tex.web § 852).
            n.para.fit = if one { 2 } else { crate::engine::linebreak::UNFIT };
        } else {
            n.para.fit = crate::engine::linebreak::UNFIT;
            let zero = Dim::exact(0);
            // Rounded up to a power of two: an edit inside the line then
            // leaves the page length as it was, so the run after meets the last one past the paragraph, not past the page.
            let most = n.para.breakpoints.saturating_add(1).checked_next_power_of_two().unwrap_or(u32::MAX);
            // One line is as high as the list. More lines stand a line apart, only the first may be lower: a box of text is never flat.
            let mut one = *n;
            one.stack_lines((1, 1), h, d, skips);
            n.stack_lines((2, most.max(2)), zero.join(h), zero.join(d), skips);
            *n = n.join(one);
            n.para.rough = true;
        }
    }

    /// The height and depth of the next line: its own `h` and `d`, or what pdfTeX's parameters set.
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

    /// `natural`, a line's height or depth, unless `name` sets it: any value but `\pdfignoreddimen` does.
    fn line_override(&mut self, name: &str, natural: Dim) -> Dim {
        let set = self.dimen_parameter(name);
        let ignored = self.dimen_parameter("pdfignoreddimen");
        match (set.known(), ignored.known()) {
            (Some(set), Some(off)) if set == off => natural,
            (Some(set), Some(_)) => Dim::exact(set),
            _ => natural.join(set),
        }
    }

    /// A forced break in a paragraph (tex.web § 851): the line so far is
    /// set and a new one starts.
    pub(super) fn forced_break(&mut self, n: &mut Natural) {
        self.set_line(n, false);
        // § 1096: another line follows.
        n.forced.box_follows();
        n.along = Dim::exact(0);
        n.height = Dim::exact(0);
        n.depth = Dim::exact(0);
        let p = &mut n.para;
        (p.breakpoints, p.glued, p.hyph, p.awkward, p.fresh, p.items) = (0, false, 0, false, true, Some(0));
    }

    /// The natural width of a glue parameter such as `\parskip`.
    pub(crate) fn glue_natural(&mut self, name: &str) -> Dim {
        self.glue_parameter(name).map_or(Dim::ANY, |g| Dim::exact(g.width))
    }

    /// Vertical material in horizontal mode (tex.web § 1094
    /// `head_for_vmode`): a `\par` token goes in front of it.  `true` when
    /// `token` was put back.
    pub(crate) fn vertical_material(&mut self, token: Token) -> bool {
        // In a box the open group's closer goes in front (`off_save`,
        // § 1064); `\hrule` there is an error and is dropped (§ 1095).
        if self.mode == Modes::RESTRICTED_HORIZONTAL
            && let Some(kind) = self.env.group_kind()
        {
            let hrule = token.cs().is_some_and(|sym| matches!(self.name(self.env.identity(sym)), "hrule" | "nohrule"));
            let msg = if hrule {
                "You can't use `\\hrule' here except with leaders"
            } else {
                "missing } inserted before vertical material"
            };
            self.diagnose(Severity::Warning, "mismatched-group", token.span, msg.into());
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
        // Back at the same command after its `\par`, still horizontal: TeX puts
        // `\par` there again, and a `\par` macro may end the loop after rounds
        // (LaTeX's list `\par` counts `\par@deathcycles`). Past
        // `limits.site_expansions` rounds it is TeX's endless loop, and a run that
        // compiles had it end the paragraph.
        let rounds = match self.par_inserted {
            Some((span, n)) if span == token.span => n + 1,
            _ => 0,
        };
        self.par_inserted = Some((token.span, rounds));
        if rounds > self.cfg.limits.site_expansions {
            // Without `analysis.assume_compiles` it is TeX's endless loop, and
            // the path goes on as the one that ends would.
            let (severity, message) = match self.assumes("assume_compiles", |a| a.assume_compiles) {
                true => (
                    Severity::Assumption,
                    "\\par was put before this command and the paragraph did not end. As in a run that compiles, it is assumed to have ended",
                ),
                false => (
                    Severity::Warning,
                    "\\par was put before this command and the paragraph did not end: TeX puts it there again forever",
                ),
            };
            self.diagnose(severity, "par-assumed-to-end-paragraph", token.span, message.into());
            self.par_inserted = None;
            self.end_graf();
            self.normal_paragraph(false);
            return false;
        }
        let primitive = self.env.meaning(par) == Meaning::Primitive(Primitive::Mode(ModeCmd::Par));
        if horizontal != self.mode {
            if primitive {
                // The paragraph ends where there is one, as `\par` would.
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

    /// Whether a paragraph open at the end `token` of `nest` ends by its `\par` token, read
    /// before `token` is read again: `\partokencontext` 1 asks for it in vertical boxes, 2 also
    /// in insertions, `\vadjust`, `\noalign` and the output routine (pdfTeX manual, § 4.21.5).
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

    /// What was set so far ends a block of the page: a paragraph, or an
    /// alignment's rows. One inside a box or alignment that goes into an
    /// outer paragraph is part of that one; a `\setbox` box is set apart.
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

    /// Whether the list being built goes into an outer paragraph (a box or alignment in it), not
    /// set apart by `\setbox`.
    pub(crate) fn in_inner_list(&self) -> bool {
        let mut outer = self.env.nests().rev().flatten().take_while(|n| n.target.is_none());
        outer.any(|n| n.mode.meets(Modes::HORIZONTAL))
    }

    /// Whether the list being built is part of an alignment's cell.
    fn in_cell(&self) -> bool {
        self.env.in_alignment() && self.in_inner_list()
    }

    /// tex.web § 1096 `end_graf`: horizontal mode goes back to the vertical
    /// list the paragraph belongs to.
    pub(crate) fn end_graf(&mut self) {
        self.par_inserted = None;
        if self.mode.meets(Modes::HORIZONTAL) {
            // § 816: the last glue goes, and glue before it only widens the last line's end
            self.open_spaces.truncate(self.spaces_wait());
            self.taken_space = None;
            self.set_badness(None);
        }
        // tex.web § 1096: the error count starts over with each paragraph.
        self.tex_errors = 0;
        let list = self.list.and(Modes::ANY_VERTICAL);
        let to = if list.is_empty() { Modes::VERTICAL } else { list };
        let graf = self.mode.and(Modes::HORIZONTAL);
        let only = graf == self.mode;
        self.mode = self.mode.map(|m| if m == Modes::HORIZONTAL { to } else { m });
        // tex.web § 1094: a `\par` in vertical mode leaves the list alone,
        // and on the main vertical list builds the page.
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
        // §§ 1096, 987: a paragraph that holds something adds its lines to
        // the main vertical list, and the page builder takes them, whatever it holds.
        let followed = !matches!(n.tail[0], Last::Empty) && n.tail[0] != Last::UNKNOWN;
        let lines = !n.prior || followed;
        if only && to == Modes::VERTICAL && (lines || self.page_touched) {
            self.touch_page(lines);
        }
        // § 1096: a paragraph that holds nothing puts no line behind the breaks before it.
        if n.para.led && !lines {
            n.forced.box_missing(n.tail[0] != Last::Empty);
        }
        if lines && only {
            n.boxes = n.boxes.saturating_add(1);
        }
        // tex.web § 889: each line is a box of the line width, so the
        // vertical list is at least that wide.  A paragraph that may hold
        // nothing may add no line at all (§ 1096).
        let lined = n.wide.max(self.line_shape()[1]);
        // No line where the list may be empty, or there may be no paragraph.
        let prior = n.prior || !only;
        // The last line's box, or a null paragraph's list as it was.
        let mut tail = [Last::UNKNOWN; TAIL];
        // Its last line, an hbox (tex.web § 889).
        let end = Last::HBox(None).followed_by(n.para.moved);
        tail[0] = match (n.tail[0], prior) {
            (Last::Empty, _) => n.para.below,
            (_, true) => end.merge(n.para.below),
            _ => end,
        };
        // the main vertical list ends as the paragraph's list does: `\lastskip` reads its last line
        if only && to == Modes::VERTICAL {
            *self.main_tail = tail[0];
        }
        // tex.web § 1096: a null paragraph makes no line; else the last
        // line is set (§ 816) and the lines go onto the vertical list (§ 890).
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
            // One inside an outer paragraph ends none of its own ([`Machine::block_ended`]).
            let text = &mut *self.out.facts.text;
            let at = text.at.len() as u32;
            if text.pars.last() == Some(&at) && text.rigid.last() != Some(&at) {
                text.rigid.push(at);
            }
        }
        n.para.lost |= self.engine_value_set("localbox");
        // one line, though the breaker was not followed: it ends with the paragraph
        if n.para.lines == (1, 1) && !n.para.lost && !self.in_inner_list() {
            let text = &mut *self.out.facts.text;
            let (at, start) = (text.at.len() as u32, text.par_starts.last().map_or(0, |s| s.0));
            let k = text.lines.partition_point(|l| l.0 <= start);
            if text.lines[k..] == [(at, crate::analysis::facts::LineEnd::Unknown)] {
                text.lines[k].1 = crate::analysis::facts::LineEnd::Line;
            }
        }
        // § 890: the penalty between two lines may force a break.
        if n.para.lines.1 > 1 && self.line_penalty_may_force() {
            *self.material |= BREAKS;
        }
        // A hyphen is set only at a line's end (§ 902): one line, none.
        self.mark_hyphens(n.para.lines.1 <= 1 && !n.para.lost, n.para.language);
        if n.para.lost {
            (n.para.along, n.para.depth, n.prev_depth) = (Dim::ANY, Dim::ANY, Some(Dim::ANY));
            n.first.take(Dim::ANY);
        }
        // tex.web § 890: `\prevgraf` counts the lines.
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
        // A paragraph that may hold nothing may add no line.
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
            // § 1096: a surely null paragraph adds nothing.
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
        // A paragraph of one character alone on an empty internal vertical
        // list makes it one line, packed to the line width with no indent.
        let mut after = after;
        let moved = before.para.moved.is_some();
        if only && to == Modes::INTERNAL_VERTICAL {
            self.lone_line(&before, &n, &mut after);
            after.para.items = self.line_record(&before, &n).filter(|_| n.forced.is_empty() && !moved);
            // A break that came last is an adjust's behind the last line; every other has a line after it.
            after.forced = n.forced;
            let boxed = n.forced.end_boxed();
            if !n.forced.is_empty() && boxed != Some(true) {
                after.tail = [Last::UNKNOWN; TAIL];
                (after.tail[0], after.tail[1]) = (Last::unknown(boxed), Last::Penalty(EJECT_PENALTY));
            }
        }
        // The page keeps its record, so its marks and size are known to the output routine. Not past its goal: TeX
        // broke it there (§ 1005) at a place not followed, so the record is no page's, and its sums would keep an
        // edit's run from the last run's states to the document's end.
        let past = |m: &mut Self| after.along.lo > m.page_goal().hi;
        if only && to == Modes::VERTICAL && n.forced.is_empty() && !moved && !past(self) {
            after.para.items = self.line_record(&before, &n).and_then(|id| self.kp_folded(id));
        }
        // Where the mode was in doubt, the vertical list may be as it was.
        *self.natural = Some(if only { after } else { after.join(n) });
        // § 669: the main list's depth is its last line's.
        if only && to == Modes::VERTICAL {
            *self.main_depth = after.depth;
        }
        self.shrinks_reach_page();
        // tex.web § 889: `\vadjust` material follows the lines on the
        // vertical list, so its forced breaks (a float's) reach the page
        // builder there: read as the commands that put them.
        if self.mode == Modes::VERTICAL && !n.forced.is_empty() {
            let kept = before.para.vlist.replace(0);
            let list = self.line_record(&before, &n).filter(|_| only);
            before.para.vlist = kept;
            if !list.is_some_and(|list| self.lines_onto_page(&before, list)) {
                self.replay_forced(&n.forced, true);
            }
        }
    }

    /// tex.web §§ 889, 1005: the lines and adjusts `list` of the paragraph `before` go onto the page one by one: those up
    /// to the first forced break are on the page it ends, the rest waits for the output routine's end (§ 1026).
    /// `false` where their sizes are not the paragraph's.
    fn lines_onto_page(&mut self, before: &Natural, list: u32) -> bool {
        use crate::engine::linebreak::{Kp, vpack};
        let items = self.kp_list(list);
        let size = |items: &[Kp]| vpack(items, crate::engine::value::MAX_DIMEN);
        let breaks = |k: &Kp| matches!(k, Kp::Penalty(..=EJECT_PENALTY));
        let Some(at) = items.iter().position(breaks) else { return false };
        let Kp::Penalty(p) = items[at] else { return false };
        // A display's list is not recorded: a break before it is none of these.
        let sure = |runs: &Breaks| runs.runs().all(|r| r.may == May::Is && r.way.of == 0);
        let count = |runs: &Breaks| runs.runs().filter(|r| !r.is_box()).map(Forced::count).sum::<usize>();
        if before.para.since != (0, 0)
            && !(sure(&before.forced) && count(&before.forced) == items.iter().filter(|k| breaks(k)).count())
        {
            return false;
        }
        // The adjusts' sizes are in the paragraph's length already.
        let adjusts =
            self.kp_list(before.para.items.expect("a recorded paragraph")).into_iter().fold(0, |sum, k| match k {
                Kp::Moved(Some(list)) => {
                    let [_, x, d] = size(&self.kp_list(list));
                    sum + x + d.max(0)
                }
                _ => sum,
            });
        let Some(mut n) = *self.natural else { return false };
        let [_, x, d] = size(&items[..at]);
        // § 1001: `\topskip` glue above the page's first box.
        let first = items.iter().find_map(|k| if let Kp::Box { h, .. } = *k { Some(h) } else { None });
        let top = match (before.para.top, first) {
            (Some(top), Some(h)) => top.reduced_by(Dim::exact(h)).at_least_zero(),
            _ => Dim::exact(0),
        };
        n.along = before.para.along.extended_by(before.para.depth).reduced_by(Dim::exact(adjusts));
        n.along = n.along.extended_by(top).extended_by(Dim::exact(x));
        n.depth = Dim::exact(d);
        let mut base = Natural { along: n.along.reduced_by(Dim::exact(x)), depth: Dim::exact(0), ..n };
        (base.tail, base.undo) = ([Last::UNKNOWN; TAIL], [None; TAIL]);
        base.tail[0] = before.para.below;
        (n.tail, n.below) = ([Last::UNKNOWN; TAIL], None);
        n.unpacked(&base, &items[..at]);
        // The break takes the page's record with these lines at once.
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

    /// The adjust just put on the paragraph's list holds `list`, where that is recorded with its size (§ 889).
    pub(super) fn record_adjust(&mut self, list: Option<Natural>) {
        use crate::engine::linebreak::{Kp, vpack};
        let Some((list, id)) = list.and_then(|m| Some((m, m.para.items?))) else { return };
        let [_, x, d] = vpack(&self.kp_list(id), crate::engine::value::MAX_DIMEN);
        if (list.along, list.depth) != (Dim::exact(x), Dim::exact(d)) {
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

    /// tex.web §§ 889-890: the recorded vertical list after the paragraph
    /// `before` set as `n`: a null paragraph adds nothing; each line adds its
    /// interline glue, its box and, between lines, the penalty § 890 puts
    /// there. Ins, mark and adjust material that would follow a line (a
    /// whatsit may stand for one) is not followed.
    pub(super) fn line_record(&mut self, before: &Natural, n: &Natural) -> Option<u32> {
        use crate::engine::linebreak::Kp;
        let mut items = before.para.vlist;
        if before.tail[0] == Last::Empty {
            return items;
        }
        let hlist = self.kp_list(before.para.items?);
        let [width, reach] = self.line_shape();
        let w = width.known().filter(|_| reach == width)?;
        if before.prior || before.para.lines != before.para.since || n.para.lost {
            return None;
        }
        let since = before.para.since;
        let added = (n.para.lines.0.checked_sub(since.0)?, n.para.lines.1.checked_sub(since.1)?);
        // § 889: an adjust's list goes behind its line. An insert's or a mark's place is not followed.
        let mut adjusts = Vec::new();
        for (at, k) in hlist.iter().enumerate().filter(|(_, k)| k.moves_out()) {
            let Kp::Moved(Some(list)) = *k else { return None };
            adjusts.push((at, list));
        }
        let mut adjusts = adjusts.into_iter().peekable();
        // the lines the breaker set, else the one line the paragraph's size is
        let lines = match std::mem::take(&mut self.scratch.lines) {
            lines if !lines.is_empty() && added == (lines.len() as u32, lines.len() as u32) => lines,
            _ if added == (1, 1) => {
                let (h, d) = (before.height.at_least_zero().known()?, before.depth.at_least_zero().known()?);
                vec![(h, d, None, false, hlist.len())]
            }
            _ => return None,
        };
        let pens = self.line_penalties(lines.len())?;
        let mut prev = before.above();
        for (k, &(h, d, line, disc, end)) in lines.iter().enumerate() {
            if let Some(pd) = prev {
                let g = self.interline_spec(pd, Dim::exact(h))?;
                self.kp_push(&mut items, Kp::glue(g));
            }
            self.kp_push(
                &mut items,
                Kp::Box { w, h, d, chr: None, lig: 0, line, kind: crate::engine::linebreak::Kind::H },
            );
            while let Some((_, list)) = adjusts.next_if(|&(at, _)| at <= end || k + 1 == lines.len()) {
                self.kp_list(list).into_iter().for_each(|k| self.kp_push(&mut items, k));
            }
            // § 890: the penalty after each line but the last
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

    /// tex.web § 890: the penalty after each of `count` lines but the last, without
    /// `\brokenpenalty`: `\interlinepenalty`, `\clubpenalty` after the first, `\widowpenalty`
    /// before the last. `None` where ε-TeX's penalty arrays are set.
    fn line_penalties(&mut self, count: usize) -> Option<Vec<i64>> {
        for array in ["interlinepenalties", "clubpenalties", "widowpenalties"] {
            if self.penalty_array_count(array) != Some(0) {
                return None;
            }
        }
        let [inter, club, widow] = ["interlinepenalty", "clubpenalty", "widowpenalty"].map(|p| self.int_parameter(p));
        let (inter, club, widow) = (inter?, club?, widow?);
        Some(
            (1..count)
                .map(|line| inter + if line == 1 { club } else { 0 } + if line + 1 == count { widow } else { 0 })
                .collect(),
        )
    }

    /// How many values ε-TeX's penalty array `array` holds (0: none set).
    fn penalty_array_count(&mut self, array: &str) -> Option<i64> {
        // looked up, not interned: a name never set is no array
        match self.out.interner.lookup(&format!("\u{4}{array}.count")) {
            Some(sym) if self.env.get(sym).is_some() => self.env.value(sym).as_int(),
            _ => Some(0),
        }
    }

    /// tex.web § 890, etex_man § 3.12: whether the penalty between two lines
    /// may be -10000 or less: the least interline penalty plus whichever of
    /// the club, widow and broken penalties are negative.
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

    /// tex.web §§ 1145, 1199-1205: whether a display, which breaks the
    /// paragraph's lines before it, may put a forced break on the list.
    pub(crate) fn display_may_force(&mut self) -> bool {
        self.line_penalty_may_force()
            || ["predisplaypenalty", "postdisplaypenalty"]
                .iter()
                .any(|p| self.int_parameter(p).is_none_or(|v| v <= EJECT_PENALTY))
    }

    /// The arm of an undecided choice about page breaks, `refused` where satex may not part more paths.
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
        let message = "more ways to break pages here than satex follows: page numbers from here on may differ";
        self.diagnose(Severity::Imprecision, "page-breaks-cut", span, message.into());
    }

    /// `p` under a `name` no document redefines.
    fn own_command(&mut self, name: &str, p: Primitive, span: Span) -> Token {
        let sym = self.intern(name);
        self.env.set(sym, crate::engine::env::Binding::builtin(Meaning::Primitive(p)), true);
        Token::new(Tok::Cs(sym), span)
    }

    /// `\penalty⟨p⟩` as a document cannot redefine it.
    fn own_penalty(&mut self, p: i64, span: Span) -> Vec<Token> {
        use crate::engine::builtins::Typeset;
        let penalty = self.own_command("\u{2}adjust penalty", Primitive::Typeset(Typeset::Number), span);
        let digits =
            p.to_string().chars().map(|c| (c, Catcode::Other)).chain([(' ', Catcode::Space)]).collect::<Vec<_>>();
        std::iter::once(penalty).chain(digits.into_iter().map(|(c, cat)| Token::new(Tok::Chr(c, cat), span))).collect()
    }

    /// The forced breaks of material moved onto the page, read again as commands through names no document redefines.
    /// `sized`: its size is on the page already, so an empty box stands for one, else one of unknown size. The first
    /// break takes that size away: a box behind it is any part of it. One that only may be there parts two paths.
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
            // A run that only may be there parts the paths, by how many of its breaks are.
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
        // What comes behind the first break is no part of the page it ends.
        if sized && text.contains(&behind) {
            self.set_page_length(self.page_length().join(Dim::exact(0)));
        }
        if !sized {
            text.push(own(self, "\u{2}marks", vertical(Material::Rows { boxed: false, most: None })));
        }
        self.push_tokens(std::rc::Rc::from(text));
    }

    /// tex.web § 1070 `normal_paragraph`: the paragraph shape parameters go
    /// back to their defaults.  Not `certain` when only some paths reset
    /// them.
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

    /// A `\par` from the code of the document's command now running, not
    /// from an argument read after it: that command ends a paragraph.
    pub(super) fn note_paragraph_end(&mut self, at: Span) {
        let Some(call) = self.out.graph.reader.and_then(|r| self.out.graph.vertex(r)) else { return };
        let (name, from) = (call.name, call.span);
        if (at.file == from.file && at >= from) || !self.own_file(from.file) {
            return;
        }
        self.out.facts.paragraph_enders.insert(name);
    }
}
