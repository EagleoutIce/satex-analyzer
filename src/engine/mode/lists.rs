//! Appending items, unpackaging, spaces and characters.

use super::*;

impl Machine<'_> {
    /// An item goes onto the current list: its natural size grows by it
    /// (tex.web §§ 651-656 `hpack`, 669-670 `vpack`).
    pub(crate) fn append_item(&mut self, item: Item) {
        // § 796: a cell's marks and insertions move out after its row.
        if matches!(item, Item::Mark(_) | Item::Node(4 | 6) | Item::Unknown)
            && self.env.in_alignment()
            && self.tpl_int("incell") == 1
        {
            self.tpl_set("moved", Value::Int(1));
        }
        match item {
            Item::Rule { .. } | Item::Box(_) | Item::Unknown => self.spaces_followed(),
            Item::Glue(..) => self.open_spaces.extend(self.taken_space.take()),
            _ => {}
        }
        let fresh = self.page_empty();
        // right after a paragraph on the page's list: marks and writes may come between, no space
        if self.mode.meets(Modes::ANY_VERTICAL) && matches!(item, Item::Glue(..) | Item::Kern(_)) {
            self.par_kept = false;
        }
        if matches!(item, Item::Penalty(Some(10000..))) && self.mode == Modes::VERTICAL && self.par_kept {
            let text = &mut self.out.facts.text;
            let at = text.at.len() as u32;
            if text.pars.last() == Some(&at) && text.kept.last() != Some(&at) {
                text.kept.push(at);
            }
        }
        // A penalty in a horizontal list breaks a line, not the list (§ 1103).
        let forced = matches!(item, Item::Penalty(p) if p.is_none_or(|p| p <= -10000));
        if matches!(item, Item::Unknown) || forced && self.mode.meets(Modes::ANY_VERTICAL) {
            self.material |= BREAKS;
        }
        self.material |=
            if matches!(item, Item::Box(_) | Item::Rule { .. } | Item::Unknown) { MATERIAL | BOXED } else { MATERIAL };
        if self.mode.meets(Modes::VERTICAL) {
            self.page_so_far_moved(false);
            self.contribute(&item);
            self.main_tail = match (self.mode == Modes::VERTICAL, &item) {
                (false, _) | (_, Item::Unknown | Item::Glue(_, None)) => Last::UNKNOWN,
                (_, Item::Glue(w, spec)) => Last::Glue(*w, *spec, false),
                (_, Item::Kern(Some(k))) => Last::Kern(*k),
                (_, Item::Penalty(Some(p))) => Last::Penalty(*p),
                (_, Item::Kern(None) | Item::Penalty(None)) => Last::UNKNOWN,
                _ => Last::Other,
            };
            // § 669: a box sets the depth, glue and kerns clear it.
            self.main_depth = match (self.mode == Modes::VERTICAL, &item) {
                (false, _) | (_, Item::Unknown) => Dim::ANY,
                (_, Item::Box([_, _, d])) => *d,
                (_, Item::Rule { depth: Some(Some(d)), .. }) => Dim::exact(*d),
                (_, Item::Rule { .. }) => Dim::ANY,
                (_, Item::Glue(..) | Item::Kern(_)) => Dim::exact(0),
                (_, Item::Penalty(_) | Item::Zero | Item::Mark(_) | Item::Node(_)) => self.main_depth,
            };
        }
        // tex.web § 1001: the first box on the page gets `\topskip` glue,
        // a legal break when a whatsit precedes it (§ 973).
        if self.mode == Modes::VERTICAL && self.page_empty() {
            match item {
                Item::Node(_) => self.set_engine("page.mark", Value::Int(1), true),
                Item::Box([_, h, _]) => {
                    let top = self.glue_parameter("topskip").filter(|g| g.shrink.amount == 0);
                    let lead = match (self.fixed_engine_int("page.mark"), h.known(), top) {
                        (Some(1), Some(h), Some(g)) => Value::Dimen(g.width.max(h)),
                        _ => Value::Int(0),
                    };
                    self.set_engine("page.lead", lead, true);
                }
                _ => {}
            }
        }
        // tex.web §§ 987, 1000: the page builder freezes the page dimensions
        // when a box or rule reaches the main vertical list, not for glue,
        // kerns, penalties, marks or whatsits, and never for a box's contents.
        match item {
            Item::Rule { .. } if self.mode == Modes::VERTICAL => self.set_engine("page.rule", Value::Int(1), true),
            Item::Box(_) | Item::Rule { .. } | Item::Unknown => self.touch_page(),
            _ => {}
        }
        self.end_word();
        let Some(mut n) = *self.natural else { return };
        n.para.moved |= matches!(item, Item::Zero | Item::Mark(_) | Item::Node(4 | 6) | Item::Unknown)
            && !self.mode.within(Modes::ANY_VERTICAL);
        // A whatsit in inline math has no size (tex.web § 730).
        if matches!(item, Item::Zero | Item::Mark(_) | Item::Node(_)) && self.mode.within(Modes::ANY_MATH) {
            // It is the math list's tail all the same (tex.web § 1105 sees it).
            match item {
                Item::Node(t) => n.pushed(Last::Node(t)),
                _ => n.perhaps(Last::Other),
            }
            *self.natural = Some(n);
            return;
        }
        n.scripted = None;
        if self.mode.within(Modes::ANY_HORIZONTAL) {
            n.word_ends(matches!(item, Item::Box(_) | Item::Rule { .. }));
        }
        // A penalty in inline math is no atom and has no size (tex.web § 730);
        // below 10000 it is a breakpoint of the formula.
        if let (Item::Penalty(p), true, None) = (&item, self.mode.within(Modes::ANY_MATH), &n.script) {
            // No penalty of its own after the atom before (tex.web § 767).
            if let Some(seg) = &mut n.math_seg {
                seg.after = None;
            }
            match p {
                Some(p) => self.math_cut(&mut n, &[crate::engine::linebreak::Kp::Penalty(*p)]),
                None => Self::math_lost(&mut n),
            }
            n.math_breaks = match p {
                Some(10000..) => n.math_breaks,
                Some(0..) => n.math_breaks.saturating_add(1),
                _ => u32::MAX,
            };
            n.pushed(p.map_or(Last::UNKNOWN, Last::Penalty));
            *self.natural = Some(n);
            return;
        }
        // A box in inline math is an ordinary atom (tex.web §§ 1076, 736):
        // the character before it takes its italic correction (§ 755), and
        // two ordinary atoms have no space between them (§ 764).
        if let (Item::Box([w, h, d]), true) = (&item, self.mode.within(Modes::ANY_MATH)) {
            n.math_box = (h.lo == h.hi && d.lo == d.hi).then_some(Nucleus::plain(h.lo, d.lo));
            self.next_atom(&mut n);
            n.along = n.along.extended_by(*w);
            (n.height, n.depth) = (n.height.max(*h), n.depth.max(*d));
            *self.natural = Some(n);
            return;
        }
        // Glue or a kern in inline math is no atom: the spacing between
        // atoms passes over it (tex.web § 761), and the character before it
        // takes its italic correction (§§ 752, 755).
        if let (Item::Glue(..) | Item::Kern(_), true) = (&item, self.mode.within(Modes::ANY_MATH))
            && n.script.is_none()
        {
            n.math_box = None;
            if let Item::Glue(_, spec) = item {
                let spec = spec.and_then(|g| g.glue());
                n.math_breaks = Self::more_breaks(n.math_breaks, spec.map(|g| (g.stretch.amount, g.shrink.amount)));
            }
            let w = match item {
                Item::Glue(w, _) => w,
                Item::Kern(w) => w.map_or(Dim::ANY, Dim::exact),
                _ => unreachable!("matched above"),
            };
            let italic = self.prev_italic(n.math_prev);
            n.along = n.along.extended_by(italic);
            // Glue in a formula is no breakpoint (tex.web § 866); glue in math units
            // or that may stretch or shrink is not followed here.
            let mut items = self.math_penalty(&mut n, None);
            match (&item, w.known()) {
                (Item::Glue(_, spec), Some(w))
                    if spec.and_then(|g| g.glue()).is_some_and(|g| g.stretch.amount == 0 && g.shrink.amount == 0) =>
                {
                    items.extend([
                        crate::engine::linebreak::Kp::Penalty(10000),
                        crate::engine::linebreak::Kp::Glue { w, st: 0, sto: 0, sh: 0, sho: 0 },
                    ]);
                }
                (Item::Kern(_), Some(w)) => items.push(crate::engine::linebreak::Kp::Kern { w, explicit: true }),
                _ => Self::math_lost(&mut n),
            }
            self.math_cut(&mut n, &items);
            n.along = n.along.extended_by(w);
            n.math_prev = None;
            // The glue's specification is not kept: `\mskip` is in math
            // units, which `\lastskip` reports as such (tex.web § 424).
            n.pushed(match (&item, w.known()) {
                (Item::Glue(..), _) => Last::Glue(w, None, false),
                (Item::Kern(_), Some(w)) => Last::Kern(w),
                _ => Last::UNKNOWN,
            });
            *self.natural = Some(n);
            return;
        }
        // A rule in inline math is no atom: its size counts, a running height or depth
        // nothing, and the atoms on either side space as if it were not there
        // (tex.web §§ 730, 1056).
        if let (Item::Rule { width, height, depth }, true) = (&item, self.mode.within(Modes::ANY_MATH))
            && n.script.is_none()
        {
            let size = |d: &Option<Option<Scaled>>| d.map(|d| d.map_or(Dim::ANY, Dim::exact));
            n.math_box = None;
            let italic = self.prev_italic(n.math_prev);
            n.along = n.along.extended_by(italic).extended_by(size(width).unwrap_or(Dim::ANY));
            n.math_prev = None;
            if let Some(h) = size(height) {
                n.height = n.height.max(h);
            }
            if let Some(d) = size(depth) {
                n.depth = n.depth.max(d);
            }
            n.pushed(Last::Node(RULE));
            *self.natural = Some(n);
            return;
        }
        // The main vertical list is the page's: tracked as a vertical list,
        // and glue, kerns and penalties are discarded while the page is
        // empty (tex.web § 1000).
        let horizontal = match self.list_kind() {
            Some(h) => h,
            None if self.mode == Modes::VERTICAL => {
                if self.page_empty() && matches!(item, Item::Glue(..) | Item::Kern(_) | Item::Penalty(_)) {
                    return self.save_discard(self.kp_of(&item, false).flatten());
                }
                // The page's first box: the interline glue before it is
                // discarded too, no depth precedes it, and it takes
                // `\topskip` glue (§ 1001).
                if fresh && matches!(item, Item::Box(_) | Item::Rule { .. }) {
                    (n.depth, n.prev_depth, n.first) = (Dim::exact(0), None, None);
                    n.para.top = Some(self.topskip());
                }
                false
            }
            None => {
                *self.natural = None;
                return;
            }
        };
        let skips = self.interline();
        if n.para.items.is_some() {
            use crate::engine::linebreak::Kp;
            // § 679: interline glue above a box on a vertical list.
            if let (false, Item::Box([_, h, _]), Some(d)) = (horizontal, &item, n.prev_depth) {
                match self.interline_spec(d, *h) {
                    Some(g) => self.kp_push(&mut n.para.items, Kp::glue(g)),
                    None => n.para.items = None,
                }
            }
            let k = self.kp_of(&item, horizontal);
            match k {
                Some(Some(k)) => self.kp_push(&mut n.para.items, k),
                Some(None) => n.para.items = None,
                None => {}
            }
        }
        // tex.web § 463: a running length is `null_flag`, which neither
        // maximum in § 651 nor § 668 ever takes.
        // tex.web § 1096: glue, a kern, a penalty or a whatsit makes the
        // paragraph not null.
        if horizontal && matches!(item, Item::Glue(..) | Item::Kern(_) | Item::Penalty(_) | Item::Node(_)) {
            n.prior = false;
        }
        let rule = |d: Option<Option<Scaled>>| match d {
            None => None,
            Some(Some(v)) => Some(Dim::exact(v)),
            Some(None) => Some(Dim::ANY),
        };
        match item {
            // Nothing, or a whatsit: the tail is the new item or the one
            // that was there, so a last glue, kern or penalty is in doubt.
            Item::Zero | Item::Mark(_) => {
                // A mark or insertion would end the discarding (tex.web § 879).
                n.para.awkward |= n.para.fresh;
                n.para.fresh = false;
                n.perhaps(Last::Other)
            }
            Item::Node(t) => {
                n.para.fresh = false;
                n.pushed(Last::Node(t))
            }
            Item::Penalty(p) => {
                // tex.web § 859: a negative penalty may make a break pay.
                if p.is_none_or(|p| p > -10000 && p < 10000) {
                    n.para.breakpoints = n.para.breakpoints.saturating_add(1);
                    n.para.awkward |= p.is_none_or(|p| p < 0);
                }
                // tex.web § 851: a penalty of -10000 or less forces a line
                // break.
                if let Some(p) = p.filter(|p| *p <= -10000 && self.mode == Modes::INTERNAL_VERTICAL) {
                    n.force(
                        i32::try_from(p).unwrap_or(i32::MIN),
                        matches!(n.tail[0], Last::Box | Last::Other | Last::HBox(_) | Last::VBox | Last::Node(RULE)),
                    );
                }
                match p {
                    Some(p) if p <= -10000 && self.mode == Modes::HORIZONTAL => self.forced_break(&mut n),
                    _ if self.mode.meets(Modes::HORIZONTAL) && p.is_none_or(|p| p <= -10000) => {
                        n.along = Dim::ANY;
                        n.para.lost = true;
                    }
                    _ => {}
                }
                n.pushed(p.map_or(Last::UNKNOWN, Last::Penalty));
            }
            Item::Kern(k) => {
                let before = (n.along, n.depth, n.first);
                n.advance(horizontal, k.map_or(Dim::ANY, Dim::exact));
                n.pushed(k.map_or(Last::UNKNOWN, Last::Kern));
                if !horizontal {
                    n.undo[0] = Some((n.tail[0], [before, (n.along, n.depth, n.first)]));
                }
            }
            Item::Glue(w, spec) => {
                // tex.web § 868: glue is a legal breakpoint only after a
                // node that is not discardable, or after a kern.
                // Any glue lets the next word be hyphenated (§ 866).
                let after = !matches!(n.tail[0], Last::Glue(..) | Last::Penalty(_) | Last::Empty);
                if horizontal && !n.para.fresh {
                    if after {
                        n.para.breakpoints = n.para.breakpoints.saturating_add(1);
                    }
                    n.para.glued = true;
                    // tex.web § 859: negative infinite stretch may make a
                    // break pay; negative finite stretch, a line worse
                    // than `set_line` bounds it.
                    n.para.awkward |= spec.is_none_or(|g| g.stretch.lo < 0);
                }
                let before = (n.along, n.depth, n.first);
                n.advance(horizontal, w);
                n.pushed(Last::Glue(w, spec, false));
                if !horizontal {
                    n.undo[0] = Some((n.tail[0], [before, (n.along, n.depth, n.first)]));
                }
            }
            Item::Rule { width, height, depth } => {
                // tex.web § 1056: no interline glue before or after a rule.
                if !horizontal {
                    n.prev_depth = None;
                }
                n.boxed(horizontal, [rule(width), rule(height), rule(depth)], skips);
                n.solid = n.solid.saturating_add(1);
                if !horizontal {
                    n.prev_depth = None;
                }
                n.pushed(Last::Node(RULE));
            }
            Item::Box(dims) => {
                // tex.web § 679: interline glue comes before a box on a vertical list,
                // unless `\prevdepth` is `ignore_depth` or less.
                if let (false, Some(d)) = (horizontal, n.prev_depth) {
                    let spec = self.interline_spec(d, dims[1]);
                    let width = spec.map_or_else(|| n.interline_glue(dims[1], skips), |g| Dim::exact(g.width));
                    let glue = Last::Glue(width, spec.map(|g| GlueHull::exact(&g)), false);
                    if d.lo > crate::engine::builtins::IGNORE_DEPTH { n.pushed(glue) } else { n.perhaps(glue) }
                }
                n.boxed(horizontal, dims.map(Some), skips);
                n.pushed(Last::Other);
                n.solid = n.solid.saturating_add(1);
            }
            Item::Unknown => {
                n.widen(horizontal);
                n.para.breakpoints = u32::MAX;
                n.para.awkward = true;
                // Material satex did not follow may have set it.
                n.space_factor = None;
                n.tail = [Last::UNKNOWN; TAIL];
            }
        }
        *self.natural = Some(n);
    }

    /// The node that ends a formula, `w` wide (tex.web § 1196): a
    /// breakpoint where glue follows (§ 866), its width gone at a break
    /// (§ 881) and discarded after one (§ 879), as an explicit kern's. A
    /// formula that breaks at its own penalties (§ 761) or stretches
    /// (`breaks` of them at most) is not followed: its breakpoints are
    /// counted, and a penalty that may make a break pay makes the list
    /// awkward.
    pub(super) fn math_off(&mut self, w: Dim, breaks: u32, pieces: bool) {
        let Some(mut n) = *self.natural else { return };
        n.advance(true, w);
        let kern = w.known().filter(|_| breaks == 0 || pieces);
        if let Some(w) = kern {
            self.kp_push(&mut n.para.items, crate::engine::linebreak::Kp::Kern { w, explicit: true });
        }
        *self.natural = Some(n);
        if breaks == 0 && kern.is_none() {
            self.unfollowed_breaks();
        } else if breaks > 0 {
            let pens = ["binoppenalty", "relpenalty"].map(|name| self.int_parameter(name));
            let odd = breaks == u32::MAX || pens.iter().any(|p| p.is_none_or(|p| p < 0));
            if let Some(n) = &mut *self.natural {
                n.para.breakpoints = n.para.breakpoints.saturating_add(breaks).saturating_add(2);
                n.para.awkward |= odd;
                if !pieces {
                    n.para.items = None;
                }
            }
        }
    }

    /// One more place a formula may break or stretch at, given the stretch
    /// and shrink of the glue there (`None`: not known): glue that is
    /// negative or unknown can be anywhere.
    pub(super) fn more_breaks(count: u32, spec: Option<(Scaled, Scaled)>) -> u32 {
        match spec {
            Some((0, 0)) => count,
            Some((st, sh)) if st >= 0 && sh >= 0 => count.saturating_add(1),
            _ => u32::MAX,
        }
    }

    /// Material of a stated size that need not be one box (a stub's): it ends no word
    /// (tex.web § 899), so the line's breakpoints stay as counted.
    pub(crate) fn append_sized(&mut self, dims: [Dim; 3]) {
        let word = self.natural.map(|n| n.para.word());
        self.append_item(Item::Box(dims));
        if let (Some(n), Some(word)) = (&mut *self.natural, word) {
            n.para.set_word(word);
        }
    }

    /// Material whose breakpoints and penalties are not followed went onto
    /// the line.
    pub(super) fn unfollowed_breaks(&mut self) {
        if let Some(n) = &mut *self.natural {
            n.para.breakpoints = u32::MAX;
            n.para.awkward = true;
            n.para.items = None;
        }
    }

    /// tex.web § 1110 `unpackage`: the box's list goes onto the current
    /// one.  `hpack` (§ 649) takes the largest height and depth, which the
    /// box has whatever it was packed to; `vpack` (§ 668) the largest
    /// width.  The sum along the list is followed only for an hbox of
    /// boxes and rules packed naturally, recorded as its `first`, with
    /// `solid` of them: § 1110 moves `tail` to the list's last, so the
    /// tail is then known. Any other hbox adds its recorded sum along.
    pub(super) fn unpackage(
        &mut self,
        state: BoxState,
        dims: [Dim; 3],
        first: Option<Dim>,
        solid: Option<u8>,
        list: Option<crate::engine::linebreak::VList>,
    ) {
        // § 1110 leaves the space factor as it was.
        let sf = self.natural.map(|n| n.space_factor);
        self.unpackage_items(state, dims, first, solid, list);
        if let (Some(n), Some(sf)) = (&mut *self.natural, sf) {
            n.space_factor = sf;
        }
    }

    pub(super) fn unpackage_items(
        &mut self,
        state: BoxState,
        [w, h, d]: [Dim; 3],
        first: Option<Dim>,
        solid: Option<u8>,
        list: Option<crate::engine::linebreak::VList>,
    ) {
        crate::analysis::observe::box_break(self);
        match (state, self.list_kind()) {
            (BoxState::HBox, Some(true)) if let Some((along, k)) = first.zip(solid) => {
                if k == 0 {
                    return;
                }
                self.append_item(Item::Box([along, h, d]));
                if let Some(n) = &mut *self.natural {
                    for _ in 1..k {
                        n.pushed(Last::Other);
                    }
                    n.solid = n.solid.saturating_add(k - 1);
                }
                return;
            }
            // Any other hbox: its items keep their natural widths (§ 1110
            // moves the list, glue unset), so they add the sum along it
            // that was recorded when it was packed.
            (BoxState::HBox, Some(true)) => {
                self.end_word();
                if let Some(n) = &mut *self.natural {
                    n.para.moved = true;
                }
                let mut items = self.natural.and_then(|n| n.para.items);
                self.append_item(Item::Box([first.unwrap_or(Dim::ANY), h, d]));
                self.unfollowed_breaks();
                // The recorded items themselves: the line breaker breaks them as TeX does.
                match list {
                    Some((list, _)) => list.iter().for_each(|&k| self.kp_push(&mut items, k)),
                    None => items = None,
                }
                if let Some(n) = &mut *self.natural {
                    n.para.items = items;
                }
            }
            // A naturally packed list adds up to the box's height and
            // depth, and begins with its recorded first box. § 1110 puts no
            // interline glue above it and leaves `\prevdepth` as it was;
            // the record takes the list's recorded items.
            (BoxState::VBox, Some(false)) => {
                let size = if first.is_some() { [w, h, d] } else { [w, Dim::ANY, Dim::ANY] };
                let Some(before) = *self.natural else { return self.append_item(Item::Box(size)) };
                if let Some(n) = &mut *self.natural {
                    n.prev_depth = None;
                }
                self.append_item(Item::Box(size));
                // Its marks' texts are the list's own: not followed.
                let mut items = before.para.items;
                match list {
                    Some((list, _)) if !list.iter().any(|k| matches!(k, crate::engine::linebreak::Kp::Mark(..))) => {
                        list.iter().for_each(|&k| self.kp_push(&mut items, k))
                    }
                    _ => items = None,
                }
                if let Some(n) = &mut *self.natural {
                    if first.is_some() {
                        n.first = before.first.or(first);
                    }
                    n.prev_depth = before.prev_depth;
                    n.tail = [Last::UNKNOWN; TAIL];
                    n.para.items = items;
                }
                return;
            }
            _ => return self.append_item(Item::Unknown),
        }
        // What the list ends in is the box's.
        if let Some(n) = &mut *self.natural {
            n.tail = [Last::UNKNOWN; TAIL];
        }
    }

    /// Interword glue (tex.web §§ 1041-1044): `\spaceskip` or the font's
    /// space/stretch/shrink, scaled by the space factor unless it is 1000,
    /// and at 2000 or more `\xspaceskip` or that plus the font's extra space.
    /// A control space takes the first (§ 1045). Where the space factor is
    /// not known, the width is known only if both choices agree.
    pub(crate) fn space_glue(&mut self, control: bool) -> (Option<Scaled>, Option<crate::engine::value::Glue>) {
        use crate::engine::value::{Glue, Stretch};
        let factor = self.natural.and_then(|n| n.space_factor);
        let font = self.current_font_dimens([2, 3, 4, 7]);
        let mut skip = |name: &str| {
            let sym = self.intern(name);
            match self.env.value(sym) {
                // A zero skip is `zero_glue` (§ 1229), which § 1041 passes over.
                Value::Glue(g) => Some((g != Glue::default()).then_some(g)),
                _ => None,
            }
        };
        let (Some(space_skip), Some(xspace_skip), [Some(space), Some(stretch), Some(shrink), Some(extra)]) =
            (skip("spaceskip"), skip("xspaceskip"), font)
        else {
            return (None, None);
        };
        let normal = space_skip.unwrap_or(Glue {
            width: space,
            stretch: Stretch { amount: stretch, order: 0 },
            shrink: Stretch { amount: shrink, order: 0 },
        });
        // Zero glue at every space factor (`\nullfont`, `\spaceskip0pt`).
        if normal == Glue::default() && extra == Scaled::default() && xspace_skip.is_none() {
            return (Some(normal.width), Some(normal));
        }
        let spaced = |sf: i64| if control { normal } else { interword(normal, xspace_skip, extra, sf) };
        match factor {
            Some(sf) => {
                let g = spaced(sf);
                (Some(g.width), Some(g))
            }
            None => {
                let wide = xspace_skip.map_or(normal.width + extra, |x| x.width);
                ((control || wide == normal.width).then_some(normal.width), control.then_some(normal))
            }
        }
    }

    /// What a primitive that may put an item on the current list does to its
    /// natural size before it is obeyed. Primitives that scan their size
    /// first (kerns, penalties, glue, rules, boxes) add it once they have.
    pub(crate) fn natural_before(&mut self, p: Primitive, by: Sym, at: Span) {
        use crate::engine::builtins::{PdfOp, Syntax, Typeset};
        // tex.web § 1113 `append_italic_correction`: `\/` is a kern, not
        // nothing, so it may not be passed over as a zero-size command.
        if p == Primitive::Command(Syntax::Nothing) {
            let name = self.name(self.env.identity(by));
            let (cr, crcr, span, omit) = (name == "cr", name == "crcr", name == "span", name == "omit");
            if name == "/" {
                return self.italic_correction();
            }
            if (cr || crcr || span) && self.template_cell_end(Token::new(Tok::Cs(by), at), span) {
                return;
            }
            if (cr || crcr) && self.align_cr(crcr, at) {
                self.template_row_start();
                return;
            }
            if (cr || crcr || span) && !self.mode.is_empty() && !self.env.in_alignment() {
                return self.misplaced(Token::new(Tok::Cs(by), at));
            }
            if span {
                self.align_cell(true);
                self.template_next_cell(true, at);
            }
            // tex.web §§ 1126, 1129: an `\omit` a cell's start did not take
            // (§ 788) is misplaced, where satex ran the cell's template.
            if omit && (!self.env.in_alignment() || self.templated() && !self.may_peek()) {
                return self.misplaced(Token::new(Tok::Cs(by), at));
            }
        }
        // `\pdfrefximage` adds its box once its number is read, and so do
        // `\mathchar` and `\delimiter` their atom in inline math.
        if p == Primitive::Command(Syntax::Number)
            && (matches!(self.name(self.env.identity(by)), "pdfrefximage" | "mathaccent" | "radical")
                || self.math_char_command(by).is_some())
        {
            return;
        }
        let item = match p {
            Primitive::Mode(
                ModeCmd::Horizontal(_)
                | ModeCmd::Vertical(_)
                | ModeCmd::Box(_)
                | ModeCmd::Shift { .. }
                | ModeCmd::Leaders
                | ModeCmd::ShipOut
                | ModeCmd::Insert { .. }
                | ModeCmd::StartPar { .. }
                | ModeCmd::QuitVMode
                | ModeCmd::MathStyle(_)
                | ModeCmd::MathChoice
                | ModeCmd::EqNo
                | ModeCmd::LeftRight { .. },
            )
            | Primitive::Typeset(Typeset::Number | Typeset::Dimen | Typeset::Glue)
            | Primitive::Accent => return,
            // tex.web § 785: its material goes between the rows.
            Primitive::Mode(ModeCmd::NoAlign) if self.between_rows() => return,
            // These can't be `\immediate`, so they always add a whatsit.
            Primitive::Pdf(PdfOp::Literal | PdfOp::Special)
            | Primitive::Command(Syntax::PdfColorStack | Syntax::PdfStartLink | Syntax::Whatsit) => Item::Node(9),
            // tex.web §§ 732, 1171: `\nonscript` is glue of no size in math,
            // which cancels the next glue in script styles; elsewhere it is
            // "Missing $" (§ 1046).
            Primitive::Command(Syntax::NonScript)
                if self.math_followed() && crate::engine::umath::size_style(self.math_style()) == 2 =>
            {
                Item::glue(Some(0), Some(Default::default()))
            }
            Primitive::Command(Syntax::NonScript) => Item::Unknown,
            Primitive::Command(Syntax::SetLanguage) if self.mode.within(Modes::ANY_HORIZONTAL) => Item::Node(9),
            Primitive::Command(Syntax::SetLanguage) if !self.mode.meets(Modes::ANY_HORIZONTAL) => return,
            _ if self.appends_nothing(p) => return,
            // otherwise a file operation is a whatsit (tex.web §§ 1350-1352)
            Primitive::Write | Primitive::Command(Syntax::OpenOut | Syntax::CloseOut) => Item::Node(9),
            // LuaTeX's `\pdfextension` (literal, colorstack, obj, …) adds a whatsit or nothing
            // (LuaTeX manual § 3.2.2): no size either way.
            Primitive::Pdf(PdfOp::Object | PdfOp::Resources | PdfOp::Extension) => Item::Zero,
            // What a command appends has no size, except for math material
            // and images and forms placed as boxes (tex.web § 1058, the
            // pdfTeX, XeTeX and LuaTeX manuals).
            Primitive::Command(Syntax::Fraction { .. }) if self.mode.within(Modes::ANY_MATH) => {
                return self.math_fraction(by);
            }
            Primitive::Command(Syntax::UMath(crate::engine::builtins::UMath::Skewed { .. }))
                if self.mode.within(Modes::ANY_MATH) =>
            {
                return self.math_fraction(by);
            }
            // They append what they build once it is read.
            Primitive::Command(
                Syntax::UMath(_) | Syntax::UseResource | Syntax::PdfXForm | Syntax::Deferred | Syntax::Obsolete,
            ) => return,
            // `note_mark` appends a mark once its text is read.
            Primitive::Command(Syntax::NumberText) => return,
            Primitive::Command(Syntax::GeneralText) if self.name(self.env.identity(by)) == "mark" => return,
            Primitive::Command(syntax) => match syntax {
                Syntax::Number
                | Syntax::Dimen
                | Syntax::Fraction { .. }
                | Syntax::Numbers(_)
                | Syntax::MathAccent
                | Syntax::PicFile
                | Syntax::RuleSpec
                | Syntax::BoxSpec
                | Syntax::VSplit => Item::Unknown,
                _ => Item::Zero,
            },
            _ => Item::Unknown,
        };
        self.append_item(item);
    }

    /// A character typeset in the current font (tex.web §§ 1034-1040): it
    /// kerns or forms a `=:` ligature with the character before it in the
    /// same word, or with the font's left boundary at the word's start.
    /// Other ligatures, missing characters and native fonts are not followed.
    pub(crate) fn append_char(&mut self, c: u32) {
        self.append_chars(c, (1, 1))
    }

    /// [`Machine::append_char`] `count` times; more than once only for an
    /// unknown number character `c` (typed digits).
    pub(crate) fn append_chars(&mut self, c: u32, count: (u32, u32)) {
        self.spaces_followed();
        self.material = MATERIAL | BOXED;
        // The lines a paragraph breaks into are boxes, so a character set
        // outside a box will reach the page.
        self.touch_page();
        if self.natural.is_none() {
            return;
        }
        if self.mode.within(Modes::ANY_MATH) {
            return self.math_char(c);
        }
        if self.list_kind() != Some(true) {
            *self.natural = None;
            return;
        }
        let font = self.current_font();
        if let Some((f, shaping)) = font.and_then(|f| Some((f, self.native_shaping(f)?))) {
            return self.native_char(f, &shaping, c);
        }
        let read = font.map(|f| self.char_font(f));
        let Some((font, (Some(metrics), Some(size), hyph))) = font.zip(read) else { return self.unmetered_char(c) };
        if !metrics.has_char(c) {
            return match char::from_u32(c).and_then(crate::engine::tex::unknown_number_chars) {
                Some(chars) => self.unknown_number_char(c, &metrics, size, chars, count),
                None => self.unmetered_char(c),
            };
        }
        // The list is changed in place: a copy of it is large.
        let pending = self.natural.as_ref().and_then(|n| n.pending);
        let within = matches!(pending, Some((f, _)) if f == font);
        let step = match pending {
            Some((_, left)) if within => {
                let apart = self.natural.as_mut().is_some_and(|n| std::mem::take(&mut n.no_boundary));
                let step = metrics.lig_kern(left, c, size);
                step.filter(|s| !apart || matches!(s, crate::engine::tfm::LigKern::Kern(_)))
            }
            // A word starts: it meets the font's left boundary first.
            _ => {
                self.end_word();
                let Some(n) = self.natural.as_mut() else { return };
                match std::mem::take(&mut n.no_boundary) {
                    true => None,
                    false => metrics.left_boundary(c, size),
                }
            }
        };
        // tex.web § 1039: a character equal to `\hyphenchar` is followed by a discretionary.
        let bump = !matches!(hyph, Value::Int(h) if h != i64::from(c));
        let kern = match step {
            Some(crate::engine::tfm::LigKern::Lig { .. }) => None,
            Some(crate::engine::tfm::LigKern::Kern(k)) => Some(k),
            None => None,
        };
        let settles = !matches!(step, Some(crate::engine::tfm::LigKern::Lig { .. }));
        let mut items = None;
        if settles {
            // Nothing was written since this character read its font: the one before settles with it.
            self.settle_char_with(Some((font, &metrics, size, Some(&hyph))));
            items = self.natural.as_ref().map(|n| n.para.items);
            if let (Some(k), Some(items)) = (kern, items.as_mut()) {
                self.kp_push(items, crate::engine::linebreak::Kp::Kern { w: k, explicit: false });
            }
        }
        let sf = self.natural.as_ref().map(|n| n.space_factor);
        let sf = sf.map(|sf| self.space_factor_after(c, sf));
        let Some(n) = self.natural.as_mut() else { return };
        if bump {
            n.para.breakpoints = n.para.breakpoints.saturating_add(1);
        }
        match step {
            // The boundary and the first character make one ligature node.
            Some(crate::engine::tfm::LigKern::Lig { op: 0, char }) if !within && metrics.has_char(char) => {
                n.pending = Some((font, char));
                n.pushed(Last::Char(None));
                n.ligature = Some(crate::engine::linebreak::lig_letter(crate::engine::linebreak::LIG_NONE, c));
            }
            // The ligature takes the place of the character before it, so
            // the tail is still the one node.
            Some(crate::engine::tfm::LigKern::Lig { op: 0, char }) if metrics.has_char(char) => {
                use crate::engine::linebreak::{LIG_NONE, LIG_OPEN, lig_letter};
                let left = n.pending.map_or(0, |(_, l)| l);
                let had = match n.ligature {
                    Some(0) => lig_letter(LIG_NONE, left),
                    l => l.unwrap_or(LIG_OPEN),
                };
                n.pending = Some((font, char));
                n.tail[0] = Last::Char(None);
                n.ligature = Some(lig_letter(had, c));
            }
            // The other ligature operations keep or repeat characters. The
            // size of what they leave is not followed.
            Some(crate::engine::tfm::LigKern::Lig { .. }) => {
                n.pending = None;
                n.para.items = None;
                let sf = n.space_factor;
                n.widen(true);
                n.space_factor = sf;
                n.tail = [Last::UNKNOWN; TAIL];
                n.tail[0] = Last::Char(None);
            }
            _ => {
                if let Some(k) = kern {
                    n.along = n.along.extended_by(Dim::exact(k));
                }
                if let Some(items) = items {
                    n.para.items = items;
                }
                n.pending = Some((font, c));
                n.pushed(Last::Char(None));
                n.ligature = Some(0);
            }
        }
        if let Some(sf) = sf {
            n.space_factor = sf;
        }
    }

    /// A character in a native font: it pends with the word, and each next one
    /// kerns or ligates with it as [`crate::engine::native::Shaping::step`] says.
    /// The word is one node to XeTeX, so line breaks in it are not followed.
    pub(super) fn native_char(&mut self, font: u32, shaping: &crate::engine::native::Shaping, c: u32) {
        use crate::engine::native::{LOOSE, Step};
        // tex.web § 1039: a character equal to `\hyphenchar` is followed by a discretionary.
        if !matches!(self.font_field(font, "hyphenchar"), Value::Int(h) if h != i64::from(c))
            && let Some(n) = self.natural.as_mut()
        {
            n.para.breakpoints = n.para.breakpoints.saturating_add(1);
        }
        let step = match self.natural.and_then(|n| n.pending) {
            Some((f, left)) if f == font => Some(shaping.step(left, c)),
            _ => None,
        };
        let next = match step {
            Some(Step::Lig(glyph)) => {
                let Some(n) = self.natural.as_mut() else { return };
                n.pending = Some((font, glyph));
                None
            }
            Some(Step::Next { left_loose, kern, next }) => {
                if let Some((_, left)) = self.natural.as_mut().and_then(|n| n.pending.as_mut()) {
                    *left |= if left_loose { LOOSE } else { 0 };
                }
                self.native_settle(false);
                let size = self.font_size(font);
                let Some(n) = self.natural.as_mut() else { return };
                match size {
                    Some(z) if shaping.per_glyph() => n.along = n.along.extended_by(shaping.item(kern, z)),
                    Some(_) => n.word.0 += kern,
                    None => n.along = Dim::ANY,
                }
                Some(next)
            }
            None => {
                self.end_word();
                Some(c)
            }
        };
        let Some(mut n) = *self.natural else { return };
        if let Some(next) = next {
            n.pending = Some((font, next));
            n.pushed(Last::Char(None));
        }
        n.ligature = None;
        n.para.items = None;
        n.space_factor = self.space_factor_after(c, n.space_factor);
        *self.natural = Some(n);
    }

    /// The pending glyph of a native word goes onto the list; where the word ends
    /// (`flush`), XeTeX's width of it too. `false` where the pending font is no native one.
    pub(super) fn native_settle(&mut self, flush: bool) -> bool {
        // A look without copying the list: most pending characters are in no native font.
        self.natural.touch();
        let Some((font, t)) = self.natural.peek().as_ref().and_then(|n| n.pending) else { return false };
        let Some(shaping) = self.native_shaping(font) else { return false };
        let Some(mut n) = *self.natural else { return false };
        n.pending = None;
        let size = self.font_size(font);
        let b = size.map(|z| shaping.glyph_box(t, z));
        match (&b, size) {
            (Some(b), Some(_)) => {
                let width = match b.advance {
                    Some(a) if !shaping.per_glyph() => {
                        n.word.0 += a;
                        Dim::exact(0)
                    }
                    _ => {
                        n.word.1 |= b.advance.is_none();
                        b.width
                    }
                };
                n.character([width, b.height, b.depth]);
            }
            _ => n.character([Dim::ANY; 3]),
        }
        if flush {
            if !shaping.per_glyph() {
                n.along = n.along.extended_by(size.map_or(Dim::ANY, |z| shaping.word(n.word.0, z, n.word.1)));
            }
            n.word = (0, false);
        }
        n.para.items = None;
        *self.natural = Some(n);
        true
    }

    /// tex.web §§ 1122-1125 `make_accent`: accent character `a` of the
    /// current font, over the character that follows the assignments after
    /// it (in the font they leave): as wide as that character, as high as
    /// the accent raised by the difference to its font's x-height. With no
    /// character after it, the accent is a character of its own.
    pub(crate) fn make_accent(&mut self, a: Option<i64>) {
        self.end_word();
        let a = a.and_then(|a| u32::try_from(a).ok());
        let f = self.current_font();
        let accent = f.zip(a).and_then(|(f, a)| Some((f, a, self.char_metrics(f, a)?)));
        let x = f.and_then(|f| self.font_dimen(f, 5)?.as_dimen());
        if self.mode != Modes::RESTRICTED_HORIZONTAL && self.mode != Modes::HORIZONTAL {
            *self.natural = None;
        }
        let Some((f, a, ab)) = accent else {
            // Whether there is an accent to set, or a character it takes,
            // is not known: the rest is read as ordinary material.
            if f.zip(a).is_none_or(|(f, a)| self.font_metrics(f).is_none_or(|m| m.has_char(a))) {
                *self.natural = None;
            }
            return;
        };
        let q = self.accent_base();
        let g = self.current_font();
        let base = match (q, g) {
            (Some(Some((c, span))), Some(g)) => {
                let at = self.out.facts.text.len();
                self.note_char(c, span);
                let text = &mut self.out.facts.text;
                if text.len() > at {
                    text.accents.push((at as u32, a as u16));
                }
                match self.char_metrics(g, c) {
                    Some(m) => Some(Some((g, c, m))),
                    // § 582: a missing character is no node.
                    None if self.font_metrics(g).is_some_and(|m| !m.has_char(c)) => Some(None),
                    None => None,
                }
            }
            (Some(None), _) => Some(None),
            _ => None,
        };
        let Some(mut n) = self.natural.filter(|_| base.is_some()) else {
            *self.natural = None;
            return;
        };
        n.para.items = None;
        let (tail, [w, h, d]) = match base.flatten() {
            None => (Last::Char(Some((f, a))), [ab.width, ab.height, ab.depth]),
            Some((g, c, b)) => {
                // § 1125: an accent not at the character's height is boxed
                // and shifted, which packs it. The two kerns cancel.
                let Some(x) = x else {
                    *self.natural = None;
                    return;
                };
                let shift = x - b.height;
                if shift != 0 {
                    self.set_badness(Some(0));
                }
                (Last::Char(Some((g, c))), [b.width, b.height.max(ab.height - shift), b.depth.max(ab.depth + shift)])
            }
        };
        n.character([w, h, d].map(Dim::exact));
        n.pushed(tail);
        (n.pending, n.ligature, n.space_factor) = (None, Some(0), Some(1000));
        *self.natural = Some(n);
    }

    /// A character's box in font `f`.
    pub(super) fn char_metrics(&mut self, f: u32, c: u32) -> Option<crate::engine::tfm::CharBox> {
        self.font_metrics(f)?.char_box(c, self.font_size(f)?)
    }

    /// tex.web § 1123: the assignments after an accent, then the character
    /// it goes over: `Some(None)` where none follows, `None` where that is
    /// not known.
    pub(super) fn accent_base(&mut self) -> Option<Option<(u32, Span)>> {
        use crate::engine::builtins::{Material, Primitive as P};
        loop {
            let t = self.next_x_token()?;
            let meaning = match t.tok {
                Tok::Cs(sym) => self.env.meaning(sym),
                Tok::Chr(c, Catcode::Active) => {
                    let sym = self.active_sym(c);
                    self.env.meaning(sym)
                }
                Tok::Chr(c, cat) => Meaning::Char(c, cat),
                Tok::Param(_) => Meaning::Unknown,
            };
            match meaning {
                Meaning::Char(_, Catcode::Space) | Meaning::Primitive(P::Relax) => {}
                Meaning::Char(c, Catcode::Letter | Catcode::Other) => return Some(Some((u32::from(c), t.span))),
                Meaning::Register(crate::engine::tex::RegKind::Char, _) => {
                    let c = t.cs().and_then(|sym| self.env.value(sym).as_int());
                    return c.and_then(|c| u32::try_from(c).ok()).map(|c| Some((c, t.span)));
                }
                Meaning::Primitive(P::Mode(ModeCmd::Horizontal(Material::Char))) => {
                    let c = self.scan_named(Names::Char, t.span)?;
                    return Some(Some((c as u32, t.span)));
                }
                Meaning::Primitive(p) if crate::engine::builtins::assignment(p) && t.cs().is_some() => {
                    self.execute(p, t.cs().expect("checked"), t.span);
                }
                // Commands that are no assignment end them (§ 1270).
                Meaning::Primitive(P::Mode(_) | P::Typeset(_) | P::Accent) | Meaning::Char(..) => {
                    self.unread(t);
                    return Some(None);
                }
                _ => {
                    self.unread(t);
                    return None;
                }
            }
        }
    }
}
