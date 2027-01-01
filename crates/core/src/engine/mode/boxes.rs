//! Boxes, leaders and the page builder.

use super::*;
use crate::code::Code;
use crate::engine::linebreak::{End, Kp, Loose};
use std::rc::Rc;

/// tex.web § 108: in percent, how far glue stretches before its badness is infinite.
const MOST_STRETCHED: i64 = 435;

/// tex.web § 1054
const END_PENALTY: i64 = -0o10000000000;

impl Machine<'_> {
    /// tex.web § 1075
    pub(super) fn box_end(&mut self, context: BoxContext, state: BoxState, dims: [Dim; 3]) {
        let ends = std::mem::take(&mut self.scratch.box_ends);
        crate::analysis::observe::box_break(self);
        let dims = if self.turned() { [Dim::ANY; 3] } else { dims };
        if let BoxContext::Direct | BoxContext::Shift(_) = context {
            let shift = if let BoxContext::Shift(shift) = context { shift } else { Dim::exact(0) };
            crate::analysis::observe::used_at(self, shift);
        }
        match context {
            BoxContext::Set { register, global, within } => {
                let ranges = std::mem::take(&mut self.fetched);
                crate::analysis::observe::reboxed(self, register, &ranges);
                self.set_box_chars(register, ranges, global);
                let from = self.scratch.box_writes_from.take().unwrap_or(u32::MAX);
                let writes = self.box_writes(from);
                self.box_staged(register, |m| {
                    m.set_box(register, state, global, within);
                    if state != BoxState::Void {
                        m.set_box_slot(register, "wr", writes);
                    }
                    if state != BoxState::Unknown {
                        m.set_box_dims(register, dims);
                    }
                    if state == BoxState::HBox {
                        m.set_box_ends(register, ends);
                    }
                });
            }
            BoxContext::Direct => self.append_box(state, dims, ends),
            BoxContext::Shift(shift) => {
                let dims = self.shifted(dims, shift);
                self.append_box(state, dims, ends);
                // tex.web § 1081
                if let Some(n) = &mut *self.natural
                    && n.tail[0] == Last::Box
                {
                    n.tail[0] = Last::Other;
                }
            }
            BoxContext::Ship => {
                self.scratch.box_ships = false;
                let ranges = std::mem::take(&mut self.fetched);
                self.place_chars(ranges, false);
                if state != BoxState::Void {
                    self.ship_mag(state != BoxState::Unknown);
                }
                self.ship_box();
            }
            BoxContext::Leaders => {
                self.fetched.clear();
                if state != BoxState::Void {
                    self.leader_glue(dims.map(Some));
                }
            }
        }
    }

    /// tex.web § 1078
    pub(super) fn leader_glue(&mut self, dims: [Option<Dim>; 3]) {
        let token = loop {
            let Some(t) = self.next_nonblank_x_token() else { return };
            if self.meaning_of(t) != Meaning::Primitive(Primitive::Relax) {
                break t;
            }
        };
        let along = match self.meaning_of(token) {
            Meaning::Unknown => None,
            Meaning::Primitive(Primitive::Mode(ModeCmd::Horizontal(Material::Glue | Material::Fil(_)))) => {
                self.mode.test(Modes::ANY_VERTICAL).map(|v| !v)
            }
            Meaning::Primitive(Primitive::Mode(ModeCmd::Vertical(Material::Glue | Material::Fil(_)))) => {
                self.mode.test(Modes::ANY_VERTICAL)
            }
            _ => Some(false),
        };
        self.unread(token);
        if along == Some(false) && !self.mode.is_empty() {
            self.mode_error(token.span, "Leaders not followed by proper glue".into());
        } else {
            self.leader_size(dims);
        }
    }

    /// tex.web §§ 656, 671
    fn leader_size(&mut self, [w, h, d]: [Option<Dim>; 3]) {
        let horizontal = self.list_kind();
        let Some(n) = &mut *self.natural else { return };
        match horizontal {
            Some(true) => {
                if let Some(h) = h {
                    n.height = n.height.max(h);
                }
                if let Some(d) = d {
                    n.depth = n.depth.max(d);
                }
            }
            Some(false) => {
                if let Some(w) = w {
                    n.wide = n.wide.max(w);
                }
            }
            None => {}
        }
    }

    /// tex.web § 653, tex.web § 670, tex.web § 720
    pub(super) fn shifted(&self, [w, h, d]: [Dim; 3], shift: Dim) -> [Dim; 3] {
        let (hs, ds) = (h.reduced_by(shift), d.extended_by(shift));
        match self.list_kind() {
            Some(true) => [w, hs, ds],
            _ if !self.mode.is_empty() && self.mode.within(Modes::ANY_MATH) => {
                [w, hs.at_least_zero(), ds.at_least_zero()]
            }
            _ => [w.extended_by(shift), h, d],
        }
    }

    /// tex.web § 1076
    pub(crate) fn append_box(&mut self, state: BoxState, dims: [Dim; 3], ends: [End; 2]) {
        let ranges = std::mem::take(&mut self.fetched);
        crate::analysis::observe::background(self, &ranges, dims);
        crate::analysis::observe::posed(self, &ranges);
        self.place_chars(ranges, self.mode.within(Modes::INTERNAL_VERTICAL.union(Modes::RESTRICTED_HORIZONTAL)));
        crate::analysis::observe::box_break(self);
        // tex.web § 1080
        let alone = state == BoxState::HBox
            && self.list_kind() == Some(true)
            && self.natural.is_some_and(|n| {
                n.tail[0] == Last::Empty && [n.along, n.height, n.depth].iter().all(|d| *d == Dim::exact(0))
            })
            && dims[0].known().is_some()
            && dims[1..].iter().all(|d| d.known().is_some_and(|v| v >= 0));
        let item = match state {
            BoxState::Void => return,
            BoxState::Unknown => Item::Unknown,
            _ => Item::Box(dims),
        };
        self.note_content(&item);
        let (breaks, before) = (*self.material & BREAKS, *self.natural);
        self.append_item(item);
        if state == BoxState::Unknown {
            *self.material = *self.material & !BREAKS | breaks;
            if let (Some(n), Some(before)) = (&mut *self.natural, before) {
                n.forced = before.forced;
                if self.mode == Modes::INTERNAL_VERTICAL && !n.forced.is_empty() {
                    n.forced.box_here(None);
                }
            }
        }
        self.box_tail(state, ends);
        if alone && let Some(n) = &mut *self.natural {
            n.emptied();
            n.tail[0] = Last::Box;
            (n.held, n.boxes) = (1, 1);
        }
    }

    /// tex.web § 1080
    pub(super) fn box_tail(&mut self, kind: BoxState, ends: [End; 2]) {
        let math = self.mode.meets(Modes::ANY_MATH);
        if math && kind == BoxState::HBox {
            self.formula_box_ends(ends);
        }
        if let Some(n) = &mut *self.natural
            && n.tail[0] == Last::Other
            && !math
        {
            n.tail[0] = match kind {
                BoxState::HBox => Last::HBox(None),
                BoxState::VBox => Last::VBox,
                _ => Last::Other,
            };
        }
        self.record_kind(kind, ends);
    }

    pub(super) fn last_ends(&self, items: Option<u32>) -> [End; 2] {
        crate::engine::linebreak::ends_of(self.kp_last(items).as_ref().map(|(k, _)| k))
    }

    /// tex.web § 1026
    pub(super) fn record_kind(&mut self, state: BoxState, ends: [End; 2]) {
        use crate::engine::linebreak::Kind;
        let as_kind = match state {
            BoxState::HBox => Kind::H(ends),
            BoxState::VBox => Kind::V,
            _ => return,
        };
        let list = self.list_kind().is_some() || self.mode == Modes::VERTICAL;
        let Some(mut n) = self.natural.filter(|_| list) else { return };
        if let Some((Kp::Box { w, h, d, chr: None, lig, line, kind: Kind::Any }, before)) = self.kp_last(n.para.items) {
            n.para.items = Some(before);
            self.kp_push(&mut n.para.items, Kp::Box { w, h, d, chr: None, lig, line, kind: as_kind });
            *self.natural = Some(n);
        }
    }

    /// tex.web §§ 987, 1000
    pub(super) fn freeze_page(&mut self, sure: bool) {
        let built = self.fixed_engine_int("page.built");
        if self.output_active() {
            return;
        }
        self.scratch.page_fed = self.out.steps;
        if built == Some(1) {
            return;
        }
        for (name, slot) in [("vsize", "page.vsize"), ("maxdepth", "page.maxdepth")] {
            let frozen = self.page_frozen(name, slot).value();
            self.set_engine(slot, frozen, true);
        }
        if self.fixed_engine_int("page.set") != Some(0) {
            let assigned = built.map_or(Value::Unknown, Value::Int);
            self.set_engine("page.set.pagegoal", assigned, true);
        }
        self.set_engine("page.built", if sure { Value::Int(1) } else { Value::Unknown }, true);
    }

    /// tex.web § 1000
    fn page_holds(&mut self) -> Option<bool> {
        let boxes = self.natural.filter(|_| self.mode == Modes::VERTICAL).map_or(0, |n| n.boxes);
        match self.page_touched {
            false => Some(false),
            true => (boxes > 0 || self.fixed_engine_int("page.built") == Some(1)).then_some(true),
        }
    }

    fn page_decided(&mut self, span: Span) -> bool {
        let holds = self.page_holds().unwrap_or_else(|| self.arm_of(2, 1, span) == 1);
        if holds {
            self.freeze_page(true);
        } else if self.page_touched {
            self.page_touched = false;
            for key in ["page.built", "page.rule", "page.wait", "page.top"] {
                self.clear_engine(key);
            }
            self.set_page_length(Dim::exact(0));
            self.page_so_far_moved(true);
        }
        holds
    }

    /// tex.web § 987
    fn page_frozen(&mut self, name: &str, slot: &str) -> Dim {
        let now = self.dimen_parameter(name);
        let sym = self.engine_sym(slot);
        match self.fixed_engine_int("page.built") {
            Some(1) => self.slot_value(sym).map_or(Dim::ANY, |v| Dim::of(&v)),
            Some(_) => now,
            None => now.join(self.slot_value(sym).map_or(now, |v| Dim::of(&v))),
        }
    }

    /// tex.web § 987, tex.web § 1245, tex.web §§ 1009, 1010
    pub(crate) fn page_goal(&mut self) -> Dim {
        let goal = self.intern("pagegoal");
        let goal = match self.page_assigned(goal) {
            None | Some(Value::Int(_)) => self.page_frozen("vsize", "page.vsize"),
            Some(v) => Dim::of(&v),
        };
        goal.reduced_by(self.page_lowered())
    }

    /// The room of the tallest page yet. After a break LaTeX gives the room of a top float back to `\vsize`.
    pub(crate) fn tallest_page(&mut self) -> Scaled {
        let sym = self.engine_sym("page.tallest");
        let before = match self.slot_value(sym) {
            None | Some(Value::Int(_)) => 0,
            Some(v) => Dim::of(&v).hi,
        };
        let tallest = before.max(self.page_frozen("vsize", "page.vsize").hi).max(self.page_goal().hi);
        // `multicols` sets a taller `\vsize` in its group only.
        let vsize = self.intern("vsize");
        if tallest != before && self.env.level_of(vsize.0) == 0 {
            self.set_engine("page.tallest", Dim::exact(tallest).value(), true);
        }
        tallest
    }

    /// A block of this height has no break inside, so a page may end that much early (tex.web § 1005).
    pub(super) fn unbroken(&mut self, size: Scaled) {
        if self.package().is_none() && size > self.most_unbroken() {
            self.set_engine("page.unbroken", Dim::exact(size).value(), true);
        }
    }

    pub(crate) fn most_unbroken(&mut self) -> Scaled {
        let sym = self.engine_sym("page.unbroken");
        match self.slot_value(sym) {
            None | Some(Value::Int(_)) => 0,
            Some(v) => Dim::of(&v).hi,
        }
    }

    /// tex.web § 1004: the glue on the page may shrink and stretch by this much more. `None`: by any amount.
    pub(super) fn page_gives(&mut self, glue: Option<crate::engine::value::GlueHull>) {
        let far = crate::engine::value::MAX_DIMEN;
        if self.package().is_some() {
            return;
        }
        // A skip taken back (`\addvspace`) counts only where every path does so.
        let least = if self.exact() { -far } else { 0 };
        let most = |by: Scaled, order: i64| match order > 0 {
            true if by > 0 => far,
            true => 0,
            false => by.max(least),
        };
        let by =
            glue.map_or([far; 2], |g| [most(g.shrink.hi, g.shrink_order.hi), most(g.stretch.hi, g.stretch_order.hi)]);
        if by != [0; 2] {
            let [a, b] = self.page_given();
            let sum =
                [(a, by[0]), (b, by[1])].map(|(a, by)| if a == far { far } else { a.saturating_add(by).clamp(0, far) });
            self.scratch.page_give = (self.sure_page(), sum);
        }
    }

    pub(super) fn page_gives_list(&mut self, list: Option<&crate::engine::linebreak::VList>) {
        for k in list.iter().flat_map(|l| l.0.iter()) {
            match *k {
                crate::engine::linebreak::Kp::Glue { st, sto, sh, sho, .. } => {
                    let part = |amount, order| crate::engine::value::Stretch { amount, order };
                    let g = crate::engine::value::Glue { width: 0, stretch: part(st, sto), shrink: part(sh, sho) };
                    self.page_gives(Some(crate::engine::value::GlueHull::exact(&g)));
                }
                k if k.loose() => self.page_gives(None),
                _ => {}
            }
        }
        if list.is_none() {
            self.page_gives(None);
        }
    }

    /// An `\unvbox` in the output routine: what it takes from the page, or from a box made here, is counted, unless
    /// the page shipped since.
    pub(super) fn output_gives_list(&mut self, n: Option<i64>, list: Option<&crate::engine::linebreak::VList>) {
        let shipped = self.scratch.output_from != self.pages_made();
        let counted = n.is_some_and(|n| n == OUTPUT_BOX || self.scratch.output_boxes.contains(&(self.sure_page(), n)));
        if shipped || !counted {
            self.page_gives_list(list);
        }
    }

    fn page_given(&self) -> [Scaled; 2] {
        let (shipped, sum) = self.scratch.page_give;
        if shipped == self.sure_page() { sum } else { [0; 2] }
    }

    /// How far the page's glue may shrink and stretch at most.
    pub(crate) fn page_give(&mut self) -> [Scaled; 2] {
        let far = crate::engine::value::MAX_DIMEN;
        let rigid = |g: crate::engine::value::Glue| g.stretch.amount == 0 && g.shrink.amount == 0;
        let lines = ["baselineskip", "lineskip"].map(|g| self.glue_parameter(g).is_some_and(rigid));
        let top = self.glue_parameter("topskip").is_some_and(rigid);
        if lines == [true; 2] && top { self.page_given() } else { [far; 2] }
    }

    /// Pages up to the last that surely shipped. One of some paths does not end the page of the others.
    pub(super) fn sure_page(&self) -> u32 {
        self.out.facts.text.pages.iter().rposition(|p| p.2).map_or(0, |i| i as u32 + 1)
    }

    fn page_lowered(&mut self) -> Dim {
        let sym = self.engine_sym("page.lowered");
        match self.slot_value(sym) {
            None | Some(Value::Int(_)) => Dim::exact(0),
            Some(v) => Dim::of(&v),
        }
    }

    fn lower_goal(&mut self, by: Dim) {
        // tex.web § 1010
        let lowered = self.page_lowered().extended_by(by.join(Dim::exact(0)));
        self.set_engine("page.lowered", lowered.value(), true);
    }

    /// § 1100: an insert of class `n` begins. `page.inserts` and `page.insert.⟨n⟩` are 1 where one reaches the page, 2
    /// where it may, and the latter 3 where its rest also reaches the next page.
    pub(super) fn insert_begins(&mut self, class: Option<i64>) {
        use crate::engine::tex::RegKind;
        let on_page = self.mode == Modes::VERTICAL
            || self.mode == Modes::HORIZONTAL && self.list == Modes::VERTICAL
            || self.mode == Modes::INTERNAL_VERTICAL && self.env.list_code() == Some(group::OUTPUT);
        if on_page || self.fixed_engine_int("page.inserts") == Some(0) {
            self.set_engine("page.inserts", Value::Int(if on_page { 1 } else { 2 }), true);
        }
        self.set_insert_penalties(None);
        let Some(n) = class.filter(|n| (0..OUTPUT_BOX).contains(n)) else {
            self.set_engine("page.insert.any", Value::Int(1), true);
            self.set_engine("page.insert.class", Value::Int(-1), false);
            return self.lower_goal(Dim::ANY);
        };
        let key = format!("page.insert.{n}");
        let before = self.fixed_engine_int(&key);
        if !matches!(before, Some(1 | 3)) {
            self.set_engine(&key, Value::Int(if on_page { 1 } else { 2 }), true);
            let glue = self.register_sym(RegKind::Skip, n);
            let skip = match self.env.get(glue).map(|_| self.env.value(glue)) {
                None => Dim::exact(0),
                Some(Value::Glue(g)) => Dim::exact(g.width),
                Some(_) => Dim::ANY,
            };
            // tex.web § 1009
            let stretch = match self.env.get(glue).map(|_| self.env.value(glue)) {
                None => Some(0),
                Some(Value::Glue(g)) => (g.stretch.order == 0).then_some(g.stretch.amount.max(0)),
                Some(_) => None,
            };
            let sum = self.fixed_engine_int("page.insert.stretch").zip(stretch).map(|(a, b)| a + b);
            self.set_engine("page.insert.stretch", sum.map_or(Value::Unknown, Value::Int), true);
            let left = if self.box_state(n) == BoxState::Void { Dim::exact(0) } else { Dim::ANY };
            self.lower_goal(skip.extended_by(left));
        }
        let count = self.register_sym(RegKind::Count, n);
        let scale = self.env.get(count).map_or(Some(0), |b| b.value.as_int());
        self.set_engine("page.insert.scale", scale.map_or(Value::Unknown, Value::Int), false);
        let room = self.register_sym(RegKind::Dimen, n);
        let room = self.env.get(room).map_or(Dim::exact(0), |b| Dim::of(&b.value));
        self.set_engine("page.insert.room", room.value(), false);
        self.set_engine("page.insert.class", Value::Int(if on_page { n } else { -1 }), false);
    }

    /// tex.web §§ 1009, 1010
    pub(super) fn insert_ends(&mut self, natural: Option<Natural>) {
        let size = natural.map_or(Dim::ANY, |n| n.along.extended_by(n.depth.at_least_zero()));
        let whole = matches!(self.fixed_engine_int("page.insert.scale"), Some(0..=1000));
        // A mark in it is read once its box is set.
        let list = natural.and_then(|n| n.para.items).map(|id| self.kp_list(id));
        if list.as_ref().is_none_or(|l| l.iter().any(|k| k.moves_out() || matches!(k, Kp::Penalty(..=EJECT_PENALTY)))) {
            self.set_engine("page.insert.marks", Value::Int(1), true);
        }
        let (sum, room) = (self.engine_sym("page.insert.size"), self.engine_sym("page.insert.room"));
        let room = self.slot_value(room).map_or(Dim::ANY, |v| Dim::of(&v));
        self.lower_goal(if whole { size } else { Dim::ANY });
        let sum = self.slot_value(sum).map_or(Dim::exact(0), |v| Dim::of(&v)).extended_by(size);
        self.set_engine("page.insert.size", sum.value(), true);
        let splits = match self.assumes("assume_forced_page_breaks", |a| a.assume_forced_page_breaks) {
            true => sum.lo > room.hi,
            false => sum.hi > room.lo || self.page_length().hi > self.page_goal().lo,
        };
        if splits && natural.is_none_or(|n| n.tail[1] != Last::Empty) {
            self.set_engine("page.insert.splits", Value::Int(1), true);
            // tex.web § 1010
            let parts = (list.zip(room.known()).zip(self.dimen_parameter("splitmaxdepth").known()))
                .and_then(|((l, h), d)| crate::engine::linebreak::vsplit_list(&l, h, d, Default::default()));
            // tex.web § 976
            let met = match &parts {
                Some((_, met)) => Shrinks::count(*met),
                None => natural.map_or(Shrinks::default(), |n| n.shrinks[0].perhaps()),
            };
            let sure = sum == size && size.lo > room.hi;
            self.shrinks_error(if sure { met } else { met.perhaps() }, "in box being split");
            if let (Some(n @ 0..), true) = (self.fixed_engine_int("page.insert.class"), sure)
                && parts.is_some_and(|([_, rest, _], _)| !rest.is_empty())
            {
                self.set_engine(&format!("page.insert.{n}"), Value::Int(3), true);
            }
        }
    }

    /// tex.web § 1010, tex.web §§ 1012, 1023
    fn set_insert_penalties(&mut self, to: Option<i64>) {
        if to.is_none() || self.int_parameter("insertpenalties") != to {
            let sym = self.intern("insertpenalties");
            self.env.set_value(sym, to.map_or(Value::Unknown, Value::Int), true);
        }
    }

    /// tex.web §§ 1014, 1018
    fn insert_boxes(&mut self, forced: bool) {
        if self.fixed_engine_int("page.inserts") == Some(0) {
            return self.set_insert_penalties(Some(0));
        }
        let held = self.int_parameter("holdinginserts").map(|h| h > 0);
        // tex.web § 1020
        let (here, forced) = (forced, forced && self.fixed_engine_int("page.insert.splits") == Some(0));
        // tex.web §§ 1014, 1018: it counts the inserts held over.
        self.set_insert_penalties((forced && held == Some(false)).then_some(0));
        let mut rests = false;
        if held != Some(true) && self.fixed_engine_int("page.insert.any") != Some(0) {
            self.weaken_boxes(true);
        }
        for n in 0..OUTPUT_BOX {
            let key = format!("page.insert.{n}");
            let made = self.fixed_engine_int(&key);
            if made == Some(0) {
                continue;
            }
            if held != Some(true) {
                let reaches = here && held.is_some() && matches!(made, Some(1 | 3));
                let filled = reaches || self.box_state(n) == BoxState::VBox;
                let plain =
                    self.box_state(n) == BoxState::Void && self.fixed_engine_int("page.insert.marks") == Some(0);
                self.set_box(Some(n), if filled { BoxState::VBox } else { BoxState::Unknown }, true, None);
                // Its `\write`s are held as the page's.
                self.set_box_slot(Some(n), "wr", Value::Int(0));
                if plain {
                    let (size, d) = (Dim::ANY, Dim::range(0, crate::engine::value::MAX_DIMEN));
                    let held: Rc<[Kp]> = [Kp::Loose { w: size, h: size, d, of: Loose::Any }].into();
                    self.set_box_slot(Some(n), "vl", crate::engine::linebreak::list_value(Some((held, [].into()))));
                }
            }
            let rest = here && made == Some(3);
            rests |= rest;
            self.set_engine(
                &key,
                Value::Int(if rest {
                    1
                } else if forced {
                    0
                } else {
                    2
                }),
                true,
            );
        }
        if forced {
            self.clear_engine("page.inserts");
            self.clear_engine("page.insert.any");
            self.clear_engine("page.insert.size");
            self.clear_engine("page.insert.stretch");
            self.clear_engine("page.insert.marks");
            if self.engine_value_set("page.lowered") {
                self.set_engine("page.lowered", Dim::exact(0).value(), true);
            }
        } else {
            self.set_engine("page.inserts", Value::Int(if rests { 1 } else { 2 }), true);
        }
    }

    pub(crate) fn touch_page(&mut self, sure: bool) {
        // tex.web § 1096
        let outer = Modes::HORIZONTAL.union(Modes::DISPLAY_MATH);
        if self.mode.meets(Modes::VERTICAL) || self.mode.meets(outer) && self.list.meets(Modes::VERTICAL) {
            self.page_so_far_moved(!self.page_touched);
            // tex.web § 1001
            if !self.page_touched {
                self.page_heights_unmet();
                self.page_takes_glue("topskip");
                // The glue is as it was at the first box, not as it is when the page goes out.
                let top = self.glue_parameter("topskip").map_or(Value::Unknown, Value::Glue);
                self.set_engine("page.top", top, true);
            }
            // tex.web §§ 987, 1076
            if self.mode == Modes::VERTICAL {
                self.freeze_page(sure);
                self.clear_engine("page.rule");
            }
            self.page_touched = true;
            self.page_grew = !self.assumes("assume_forced_page_breaks", |a| a.assume_forced_page_breaks);
            // tex.web §§ 1096, 1145
            if !self.mode.within(Modes::HORIZONTAL) {
                self.set_badness(None);
            }
        }
    }

    /// tex.web § 812, tex.web § 1005
    pub(super) fn rows_appended(&mut self, boxed: bool) {
        if self.mode == Modes::VERTICAL
            && let Some(n) = &mut *self.natural
            && !n.forced.is_empty()
        {
            let forced = n.list_breaks(false);
            n.forced = Default::default();
            self.moved_onto_page();
            return self.replay_forced(&forced, false);
        }
        if !boxed {
            return;
        }
        if self.mode.meets(Modes::VERTICAL) {
            if self.page_empty() {
                // tex.web § 1001
                let top = self.topskip().max(Dim::exact(0));
                self.set_page_length(Dim::exact(0).join(self.page_length().extended_by(top)));
            }
            // tex.web § 1000
            self.set_engine("page.wait", Value::Unknown, true);
            *self.main_tail = Last::UNKNOWN;
            *self.main_depth = Dim::ANY;
        }
        self.touch_page(self.natural.is_some_and(|n| n.boxes > 0));
    }

    pub(super) fn moved_onto_page(&mut self) {
        self.set_page_length(Dim::ANY);
        self.set_engine("page.wait", Value::Unknown, true);
        *self.main_tail = Last::UNKNOWN;
        *self.main_depth = Dim::ANY;
        if let Some(n) = &mut *self.natural {
            n.tail = [Last::UNKNOWN; TAIL];
        }
    }

    /// tex.web § 1103
    pub(crate) fn append_penalty(&mut self, span: Span) {
        let penalty = self.scan_number();
        let may = penalty.is_none() && self.abs.is_none_or(|n| n.lo <= EJECT_PENALTY);
        self.put_penalty(penalty, may, span);
    }

    pub(super) fn put_penalty(&mut self, penalty: Option<i64>, may: bool, span: Span) {
        let forced = penalty.filter(|p| *p <= EJECT_PENALTY);
        if self.mode == Modes::HORIZONTAL && forced.is_some() {
            crate::analysis::observe::align(self, crate::analysis::facts::Align::Break);
        }
        let before = self.natural.map_or([Last::UNKNOWN; TAIL], |n| n.tail);
        if may
            && self.mode == Modes::INTERNAL_VERTICAL
            && let Some(n) = &mut *self.natural
        {
            n.forced.may_force(n.boxed_since_break());
        }
        self.append_item(Item::Penalty(penalty));
        if self.mode != Modes::VERTICAL {
            return;
        }
        // tex.web §§ 1005, 1012, tex.web § 1103
        self.take_contributions();
        if let Some(p) = forced {
            return self.fire_up(p, before, span);
        }
        if may && self.page_touched && !self.output_active() {
            if self.arm_of(2, 1, span) == 0 {
                self.fire_unknown(before, span);
            }
            if self.output_active() {
                return;
            }
        }
        self.build_page(span);
    }

    pub(super) fn append_break(&mut self, span: Span) {
        let before = self.natural.map_or([Last::UNKNOWN; TAIL], |n| n.tail);
        self.append_item(Item::Penalty(None));
        if self.mode == Modes::VERTICAL {
            self.take_contributions();
            self.fire_unknown(before, span);
        }
    }

    fn fire_unknown(&mut self, before: [Last; TAIL], span: Span) {
        let pages = self.pages;
        self.fire_up(EJECT_PENALTY, before, span);
        if self.pages != pages {
            let sym = self.intern("outputpenalty");
            let any = crate::engine::value::Num::range(crate::engine::value::WORD_MIN, EJECT_PENALTY);
            self.env.set_value(sym, Value::from_num(crate::engine::value::Quantity::Int, any), true);
        }
    }

    /// tex.web § 1245
    pub(crate) fn page_assigned(&mut self, named: Sym) -> Option<Value> {
        let sym = self.engine_sym(&format!("page.set.{}", self.name(named)));
        self.slot_value(sym)
    }

    fn slot_value(&self, sym: Sym) -> Option<Value> {
        self.env.get(sym).map(|b| b.value.clone())
    }

    /// tex.web §§ 987, 994
    pub(super) fn page_so_far_moved(&mut self, fresh: bool) {
        if self.fixed_engine_int("page.set") == Some(0) {
            return;
        }
        for name in crate::engine::builtins::PAGE_SO_FAR {
            let sym = self.engine_sym_fmt(format_args!("page.set.{name}"));
            match self.env.value(sym) {
                _ if fresh => self.env.set_value(sym, Value::Int(0), true),
                Value::Int(_) => {}
                // tex.web § 1010
                _ if name == "pagegoal" => {}
                _ => self.env.set_value(sym, Value::Unknown, true),
            }
        }
        if fresh {
            self.clear_engine("page.set");
        }
    }

    pub(super) fn save_discard(&mut self, k: Option<crate::engine::linebreak::Kp>) {
        let saved = match self.int_parameter("savingvdiscards") {
            Some(..=0) => return,
            Some(_) => self
                .list_slot("disc.page")
                .zip(k)
                .map(|((items, texts), k)| ([&items[..], &[k]].concat().into(), texts)),
            None => None,
        };
        self.set_list_slot("disc.page", saved);
    }

    /// tex.web §§ 994, 1000: glue, kerns and rules wait until the page builder runs. `page.wait` is the page length
    /// before the first that waits, unset when none does, an integer on an empty page.
    pub(super) fn contribute(&mut self, item: &Item) {
        let waits = matches!(item, Item::Glue(..) | Item::Kern(_) | Item::Rule { .. });
        let wait = match (self.mode == Modes::VERTICAL, item) {
            (_, Item::Penalty(_) | Item::Zero | Item::Mark(_) | Item::Node(_)) | (false, Item::Rule { .. }) => return,
            (true, _) if waits && self.page_empty() => Value::Int(1),
            (true, _) if waits && self.page_wait() != Some(None) => return,
            (true, _) if waits => self.page_length().extended_by(self.page_excess()).value(),
            (true, _) => return self.clear_engine("page.wait"),
            (false, _) => Value::Unknown,
        };
        self.set_engine("page.wait", wait, true);
    }

    /// tex.web § 1003: depth past `\maxdepth` counts into the page total.
    pub(crate) fn page_excess(&mut self) -> Dim {
        let max = self.page_frozen("maxdepth", "page.maxdepth");
        self.main_depth.reduced_by(max).at_least_zero()
    }

    /// tex.web § 1003
    pub(crate) fn page_depth(&mut self) -> Option<Dim> {
        let max = self.page_frozen("maxdepth", "page.maxdepth");
        let depth = *self.main_depth;
        let depth = Dim::range(depth.lo.min(max.lo), depth.hi.min(max.hi));
        (self.page_wait() == Some(None) && !depth.is_any()).then_some(depth)
    }

    pub(crate) fn page_wait(&mut self) -> Option<Option<Dim>> {
        let sym = self.engine_sym("page.wait");
        match self.slot_value(sym) {
            None => Some(None),
            Some(v) => match v.num() {
                Some((crate::engine::value::Quantity::Int, _)) => Some(None),
                Some((crate::engine::value::Quantity::Dimen, n)) => Some(Some(Dim::range(n.lo, n.hi))),
                _ => None,
            },
        }
    }

    pub(super) fn found_shrink(&mut self, key: &'static str, dropped: Last, place: &str) {
        let waiting = self.shrinks_waiting(key);
        if waiting != Shrinks::default() {
            self.set_engine(key, Value::Int(0), true);
            self.shrinks_error(waiting.without(dropped), place);
        }
    }

    pub(super) fn shrinks_error(&mut self, met: Shrinks, place: &str) {
        let severity = match met {
            Shrinks { hi: 0, .. } => return,
            Shrinks { lo: 0, .. } => Severity::Imprecision,
            _ => Severity::Warning,
        };
        let at = self.file_call.map_or_else(|| self.position_span(), |(_, at)| at);
        self.diagnose_as(severity, Code::InfiniteShrinkage, at, format!("Infinite glue shrinkage found {place}"));
    }

    /// tex.web §§ 994, 1056
    pub(crate) fn take_contributions(&mut self) {
        // tex.web § 1004
        self.found_shrink("page.shrink", Last::Empty, "on current page");
        let rule = self.fixed_engine_int("page.rule");
        if rule != Some(0) {
            self.touch_page(rule.is_some());
        }
    }

    /// tex.web §§ 1005, 1012-1025, tex.web § 1023
    pub(crate) fn fire_up(&mut self, penalty: i64, before: [Last; TAIL], span: Span) {
        if !self.page_touched || self.output_active() {
            if !self.page_touched && self.mode == Modes::VERTICAL {
                // tex.web § 1000
                self.clear_engine("page.wait");
            }
            return;
        }
        if penalty <= EJECT_PENALTY && !self.page_decided(span) {
            return;
        }
        if self.assumes("assume_forced_page_breaks", |a| a.assume_forced_page_breaks) {
            crate::analysis::observe::page_fill(self);
        }
        self.page_touched = false;
        self.pages += 1;
        // tex.web § 421, tex.web § 1017
        self.clear_engine("page.wait");
        let goal = self.page_goal();
        self.set_engine("page.out.pagegoal", goal.value(), true);
        let total = self.intern("pagetotal");
        let total = self.page_dimension(total).filter(|_| penalty <= EJECT_PENALTY);
        self.set_engine("page.out.pagetotal", total.unwrap_or(Value::Unknown), true);
        // tex.web § 991
        self.set_engine("page.out.pagedepth", Dim::exact(0).value(), true);
        self.page_writes_taken();
        let deepest = self.page_frozen("maxdepth", "page.maxdepth");
        let filled = self.page_length().hi > goal.lo;
        self.page_so_far_moved(true);
        // tex.web §§ 1012-1014
        let page = match &mut *self.natural {
            Some(n) if self.mode == Modes::VERTICAL => {
                std::mem::replace(&mut n.para.items, (penalty <= EJECT_PENALTY).then_some(0))
            }
            _ => None,
        };
        // Only what a mark command may read is kept, else no run after an edit meets a state of the last one.
        use crate::engine::linebreak::{marks, vlist_cat};
        let hist = (self.list_slot("marks.hist").zip(self.list_slot("marks.page")))
            .map(|(h, p)| marks(vlist_cat(h, Some(p)), false));
        self.set_list_slot("marks.hist", hist);
        let page = page.filter(|_| penalty <= EJECT_PENALTY).map(|id| self.vlist_of(id));
        let page_list = page.clone();
        self.set_list_slot("marks.page", page.map(|p| marks(p, true)));
        // tex.web § 1017
        let wide = match &mut *self.natural {
            Some(n) if self.mode == Modes::VERTICAL && penalty > EJECT_PENALTY => {
                n.wide = Dim::exact(0).join(n.wide);
                n.wide
            }
            Some(n) if self.mode == Modes::VERTICAL => std::mem::replace(&mut n.wide, Dim::exact(0)),
            _ => Dim::ANY,
        };
        let held = penalty <= EJECT_PENALTY && wide.hi <= 0 && !self.keeps_part();
        self.set_engine("output.box", Value::Int(0), true);
        self.scratch.output_from = self.pages_made();
        let page = self.sure_page();
        self.scratch.output_boxes.retain(|b| b.0 == page);
        self.set_engine("page.held", Value::Int(held.into()), true);
        let width = if penalty <= EJECT_PENALTY { wide } else { Dim::exact(0).join(wide) };
        // tex.web § 1000, tex.web § 1001
        let main = self.natural.filter(|_| self.mode == Modes::VERTICAL);
        let top = match main.map(|n| n.first) {
            Some(first) if first.is_held() => Dim::exact(0),
            _ => self.glue_parameter("topskip").map_or(Dim::ANY, |g| Dim::range(0, g.width.max(0))),
        };
        let along = self.page_length();
        let natural = along.extended_by(top);
        // tex.web § 1005
        let forced = penalty <= EJECT_PENALTY;
        self.set_page_length(if forced { Dim::exact(0) } else { Dim::range(0, natural.hi.max(0)) });
        self.page_touched =
            !forced && main.is_some_and(|n| matches!(n.tail[0], Last::Box | Last::HBox(_) | Last::VBox));
        let boxes = main.map_or(1, |n| n.boxes.max(1));
        if let Some(n) = self.natural.as_mut().filter(|_| main.is_some()) {
            (n.first, n.boxes) = (First::default(), self.page_touched.into());
        }
        self.clear_engine("page.built");
        self.insert_boxes(forced);
        let sym = self.intern("outputpenalty");
        self.env.set_value(sym, Value::Int(penalty), true);
        self.box_stage_open(Some(OUTPUT_BOX));
        self.set_box(Some(OUTPUT_BOX), BoxState::VBox, true, None);
        self.set_box_slot(Some(OUTPUT_BOX), "wr", Value::Int(0));
        // tex.web § 669
        let depth = match (deepest.is_any(), self.main_depth.is_any()) {
            (true, _) => Dim::ANY,
            (_, true) => Dim::range(0, deepest.hi.max(0)),
            _ => Dim::range(self.main_depth.lo.min(deepest.lo), self.main_depth.hi.min(deepest.hi)),
        };
        self.set_box_dims(Some(OUTPUT_BOX), [width.at_least_zero(), goal, depth]);
        if penalty <= EJECT_PENALTY {
            self.set_box_natural(Some(OUTPUT_BOX), Dim::range(0, natural.hi.max(0)), [natural, *self.main_depth]);
            let list = page_list.and_then(|list| self.page_box_list(list, penalty, [natural, *self.main_depth]));
            self.set_box_slot(Some(OUTPUT_BOX), "vl", crate::engine::linebreak::list_value(list));
        }
        // tex.web § 1005
        self.set_box_calm(Some(OUTPUT_BOX));
        self.set_box_held(Some(OUTPUT_BOX), [0, if forced { boxes } else { 1 }]);
        // tex.web § 1017
        self.set_box_last(Some(OUTPUT_BOX), before[0]);
        // tex.web § 1005
        let mut tail = before;
        let cut = tail.iter().position(|l| matches!(l, Last::Penalty(p) if *p <= EJECT_PENALTY)).unwrap_or(TAIL);
        tail[cut..].fill(Last::UNKNOWN);
        self.set_box_under(Some(OUTPUT_BOX), tail);
        let lead = self.engine_sym("page.lead");
        let lead = self.env.value(lead);
        self.set_box_slot(Some(OUTPUT_BOX), "lead", lead);
        self.box_commit();
        self.set_engine("page.lead", Value::Int(0), true);
        self.clear_engine("page.top");
        self.clear_engine("page.mark");
        let output = self.intern("output");
        self.split_values(output, span);
        // tex.web § 1024: after `\maxdeadcycles` outputs without a `\shipout`, TeX ships the page itself.
        let most = self.int_parameter("maxdeadcycles").map_or(crate::engine::value::WORD_MAX, |m| m.max(1));
        let again = self.fixed_engine_int("output.again").unwrap_or(most);
        let looped = again >= most && self.int_parameter("deadcycles") != Some(0);
        match self.every("output") {
            Some(tokens) if !tokens.is_empty() && !looped => {
                let count = self.int_parameter("deadcycles").map(|dead| (dead + 1).min(most));
                let least = count.filter(|_| !filled).unwrap_or(1);
                let dead = crate::engine::value::Num::range(least, count.unwrap_or(most));
                let dead = Value::from_num(crate::engine::value::Quantity::Int, dead);
                let sym = self.intern("deadcycles");
                self.env.set_value(sym, dead, true);
                self.push_inserted(output, tokens, span);
                self.open_list(Some(group::OUTPUT), Modes::INTERNAL_VERTICAL, 0, span);
            }
            // tex.web § 1023
            Some(tokens) => {
                if !tokens.is_empty() {
                    let message = format!("Output loop---{most} consecutive dead cycles");
                    self.diagnose(Code::OutputLoop, span, message);
                }
                self.ship_pending();
                self.set_box(Some(OUTPUT_BOX), BoxState::Void, true, None);
                self.set_list_slot("disc.page", None);
                if self.page_touched {
                    self.freeze_page(true);
                }
            }
            None => {
                self.ship_pending();
                self.diagnose(Code::UnknownTokenList, span, "\\output is unknown here: its code was not run".into())
            }
        }
    }

    /// tex.web § 1054 `its_all_over`: a routine that always puts its page back never lets `\end` finish, so satex goes
    /// round `\maxdeadcycles` times.
    pub(crate) fn page_flushed(&mut self, end: Token) -> bool {
        let most = self.int_parameter("maxdeadcycles").unwrap_or(1).max(1);
        let round = self.fixed_engine_int("end.round").unwrap_or(most);
        if self.mode != Modes::VERTICAL || self.natural.is_none() || round >= most {
            return false;
        }
        if self.fixed_engine_int("end.unsure") != Some(0) {
            self.breaks_cut(end.span);
            return false;
        }
        let holds = self.page_decided(end.span)
            || ["page.mark", "page.rule", "page.inserts", "page.wait"]
                .iter()
                .any(|k| self.fixed_engine_int(*k) == Some(1))
            || self.int_parameter("deadcycles").is_some_and(|dead| dead != 0);
        if !holds {
            let rest = round == 0
                && self.fixed_engine_int("page.insert.splits") != Some(0)
                && self.fixed_engine_int("page.inserts") != Some(0);
            let (by, mut goes) = (self.intern("output"), false);
            if !rest
                || !self.split(by, end.span, 2, |_, arm| {
                    goes = arm == 1;
                    true
                })
                || !goes
            {
                return false;
            }
        }
        self.set_engine("end.round", Value::Int(round + 1), true);
        self.unread(end);
        let hsize = self.dimen_parameter("hsize");
        self.append_item(Item::Box([hsize, Dim::exact(0), Dim::exact(0)]));
        self.box_tail(BoxState::HBox, [End::Empty; 2]);
        let stretch = crate::engine::value::Stretch { amount: crate::engine::value::UNIT, order: 2 };
        self.append_item(Item::glue(Some(0), Some(crate::engine::value::Glue { stretch, ..Default::default() })));
        let before = self.natural.map_or([Last::UNKNOWN; TAIL], |n| n.tail);
        self.append_item(Item::Penalty(Some(END_PENALTY)));
        self.take_contributions();
        self.fire_up(END_PENALTY, before, end.span);
        true
    }

    /// tex.web § 1026, tex.web §§ 1000, 1005
    pub(super) fn page_resumes(&mut self, (items, texts): crate::engine::linebreak::VList, span: Span) {
        use crate::engine::linebreak::vpack;
        let holds = |m: &mut Self, part: &mut Vec<Kp>| {
            let [w, x, d] = vpack(part, crate::engine::value::MAX_DIMEN);
            m.set_page_length(m.page_length().extended_by(x.join(x.extended_by(d))));
            if let Some(n) = m.natural.as_mut().filter(|_| m.mode == Modes::VERTICAL) {
                n.wide = n.wide.max(w);
            }
            part.clear();
        };
        if !self.page_recorded()
            && let Some(n) = self.natural.as_mut().filter(|_| self.mode == Modes::VERTICAL)
        {
            n.para.items = None;
        }
        let mut part = Vec::new();
        for (i, k) in items.iter().enumerate() {
            match *k {
                Kp::Glue { .. } | Kp::Kern { .. } | Kp::Penalty(_) if !self.page_touched => {}
                Kp::Penalty(p @ ..=EJECT_PENALTY) => {
                    holds(self, &mut part);
                    let measured = self.page_measured();
                    let before = self.natural.filter(|_| measured).map_or([Last::UNKNOWN; TAIL], |n| n.tail);
                    self.record_resumed(*k, &texts);
                    let again = self.fixed_engine_int("output.again").unwrap_or(0);
                    self.set_engine("output.again", Value::Int(again + 1), true);
                    self.fire_up(p, before, span);
                    if self.output_active() {
                        return self.set_list_slot("output.back", Some((items[i + 1..].into(), texts)));
                    }
                }
                k => {
                    if k.boxed_item() {
                        if !self.page_touched {
                            let top = match k {
                                Kp::Box { h, .. } => self.topskip().reduced_by(Dim::exact(h)).max(Dim::exact(0)),
                                _ => self.topskip().join(Dim::exact(0)),
                            };
                            self.set_page_length(self.page_length().extended_by(top));
                        }
                        self.page_touched = true;
                        self.freeze_page(true);
                    }
                    self.record_resumed(k, &texts);
                    part.push(k);
                }
            }
        }
        holds(self, &mut part);
        if self.page_touched {
            self.page_measured();
        }
        self.clear_engine("output.again");
        self.set_list_slot("output.back", Some(Default::default()));
    }

    pub(crate) fn on_main_list(&self) -> bool {
        self.mode == Modes::VERTICAL || self.mode == Modes::HORIZONTAL && self.list == Modes::VERTICAL
    }

    /// How far down the main list's last box ends at most, and whether the page may break right after it (tex.web
    /// § 1000). What follows such a break counts as one step lower.
    pub(crate) fn height_so_far(&mut self) -> Option<(Scaled, bool)> {
        let n = self.natural.filter(|_| self.mode == Modes::VERTICAL)?;
        let after = n.tail.iter().position(|l| !matches!(l, Last::Glue(..) | Last::Kern(_) | Last::Penalty(_)))?;
        // A skip taken back (`\addvspace`) moves no box.
        let hung: Scaled = (n.tail[..after].iter())
            .map(|l| match l {
                Last::Glue(w, ..) => w.lo,
                Last::Kern(k) => *k,
                _ => 0,
            })
            .sum();
        let legal = Self::breaks_after(&n.tail[..after]);
        let end = n.along.hi.saturating_sub(hung).max(0);
        (!n.along.is_any() && end < crate::engine::value::MAX_DIMEN).then(|| (end.saturating_add(legal.into()), legal))
    }

    /// tex.web §§ 1002, 1004: the most of the last box's depth that the page counts, as glue or a kern follows. A page
    /// that ends right after the box leaves it out.
    pub(crate) fn depth_counted(&mut self) -> Scaled {
        let max = self.page_frozen("maxdepth", "page.maxdepth").hi.max(0);
        let n = self.natural.filter(|_| self.mode == Modes::VERTICAL);
        let after = |l: &&Last| matches!(l, Last::Glue(..) | Last::Kern(_) | Last::Penalty(_));
        if n.is_some_and(|n| n.tail.iter().take_while(after).all(|l| matches!(l, Last::Penalty(_)))) {
            return 0;
        }
        let list = n.and_then(|n| n.para.items).map(|id| self.kp_list(id));
        match list.as_ref().and_then(|l| l.iter().rfind(|k| k.boxed_item())) {
            Some(Kp::Box { d, .. }) => (*d).clamp(0, max),
            Some(Kp::Loose { d, .. }) => d.hi.clamp(0, max),
            _ => max,
        }
    }

    fn breaks_after(after: &[Last]) -> bool {
        matches!(after, [.., Last::Glue(..)] | [.., Last::Glue(..), Last::Kern(_)])
            || after.iter().any(|l| matches!(l, Last::Penalty(p) if *p < INF_PENALTY))
    }

    /// tex.web § 1000: the page may break where `item` is appended.
    pub(super) fn page_may_break(&mut self, item: &Item) {
        if self.mode != Modes::VERTICAL
            || !self.page_touched
            || self.output_active()
            || self.fixed_engine_int("page.later") != Some(0)
        {
            return;
        }
        let kept =
            |l: Last| !matches!(l, Last::Glue(..) | Last::Kern(_) | Last::Penalty(_) | Last::Empty | Last::Unknown(_));
        let tail = self.natural.map_or([Last::Empty; TAIL], |n| n.tail);
        let legal = match item {
            Item::Glue(..) => kept(tail[0]) || matches!(tail[0], Last::Kern(_)) && kept(tail[1]),
            Item::Penalty(Some(p)) => *p < INF_PENALTY,
            _ => false,
        };
        // Below the goal the page is too full, and TeX has taken an earlier place.
        if let Some((h, after)) = self.height_so_far().filter(|_| legal)
            && h - i64::from(after) <= self.page_goal().lo
        {
            self.set_engine("page.legal", Value::Int(h - i64::from(after)), true);
        }
    }

    pub(crate) fn page_heights_unmet(&mut self) {
        ["page.legal", "page.early", "page.met"].iter().for_each(|k| self.clear_engine(k));
    }

    /// Once the page is `full` it broke before, and what stands from there on may be on the next one. TeX takes the last cheapest place (tex.web § 1005): the last legal one before the page
    /// got full (`page.legal`), or an earlier one that the stretch above it reaches from (`page.early`).
    pub(crate) fn may_have_broken(&mut self, full: bool, goal: Dim) {
        if self.mode != Modes::VERTICAL || self.fixed_engine_int("page.later") != Some(0) {
            return;
        }
        let here = self.height_so_far();
        let met = self.fixed_engine_int("page.met").unwrap_or(0);
        if here.is_some_and(|(h, _)| h < met) {
            // The page was taken away, or a negative skip came.
            self.page_heights_unmet();
            self.writes_lose_height();
            return self.may_have_broken(full, goal);
        }
        if full {
            let [legal, early] = ["page.legal", "page.early"].map(|k| self.fixed_engine_int(k).unwrap_or(1));
            let at = if early == 0 { legal } else { legal.min(early - 1) };
            self.page_heights_unmet();
            return self.page_broke_at(at.max(0));
        }
        let Some((h, legal)) = here else { return };
        let end = h - i64::from(legal);
        if self.fixed_engine_int("page.early") == Some(0) {
            let stretch = self.natural.and_then(|n| n.para.items).and_then(|id| Self::kp_glue(&self.kp_list(id)));
            let most = match stretch {
                Some([[s, 0, 0, 0], _]) => s,
                _ => self.page_give()[1],
            };
            let most = self.fixed_engine_int("page.insert.stretch").map(|more| most + more);
            // tex.web § 108: no break before this height, as the glue cannot fill the rest.
            let from = most.map_or(0, |s| goal.lo - s * MOST_STRETCHED / 100);
            if from <= end {
                self.set_engine("page.early", Value::Int(met.max(from - 1) + 1), true);
            }
        }
        self.set_engine("page.met", Value::Int(end), true);
    }

    /// Once the page passes another `\vsize`, its length becomes a range starting there, so that two runs differing
    /// before it agree again after it ([`Machine::page_dimension`]).
    fn page_passed(&mut self) {
        if self.package().is_some() || self.reading_format() {
            return;
        }
        let (length, size) = (self.page_length(), self.page_frozen("vsize", "page.vsize").hi);
        let far = crate::engine::value::MAX_DIMEN;
        if self.mode != Modes::VERTICAL
            || self.output_active()
            || !(1..far).contains(&size)
            || length.hi <= size
            || length.hi >= far
        {
            return;
        }
        let slot = self.engine_sym("page.passed");
        let was = match self.slot_value(slot) {
            None | Some(Value::Int(_)) => None,
            Some(v) => Some(Dim::of(&v)),
        }
        .filter(|was| was.lo <= length.lo && was.hi <= length.hi);
        let pages = |length: Scaled| (length.max(1) - 1) / size;
        let mut now = length;
        if let Some(was) = was {
            if pages(length.lo) > pages(was.lo) {
                now.lo = pages(length.lo) * size + 1;
            }
            if pages(length.hi) > pages(was.hi) {
                now.hi = (pages(length.hi) * size).saturating_add(length.hi - was.hi);
            }
        }
        if now != length {
            self.set_page_length(now);
            if let Some(n) = &mut *self.natural {
                (n.undo, n.para.items) = ([None; TAIL], None);
            }
        }
        self.set_engine("page.passed", now.value(), true);
    }

    pub(crate) fn with_text(
        &mut self,
        k: crate::engine::linebreak::Kp,
        texts: &[std::rc::Rc<[Token]>],
    ) -> crate::engine::linebreak::Kp {
        use crate::engine::linebreak::Kp;
        let Kp::Mark(c, t) = k else { return k };
        Kp::Mark(c, self.kp.text(texts[t as usize].clone()))
    }

    pub(super) fn page_recorded(&mut self) -> bool {
        self.page_from_record().is_some_and(|(_, size)| self.page_length().agrees(size[1]))
    }

    /// tex.web § 1026
    fn record_resumed(&mut self, k: crate::engine::linebreak::Kp, texts: &[std::rc::Rc<[Token]>]) {
        if self.mode != Modes::VERTICAL {
            return;
        }
        let k = self.with_text(k, texts);
        let Some(mut items) = self.natural.map(|n| n.para.items) else { return };
        self.kp_push(&mut items, k);
        if let Some(n) = &mut *self.natural {
            n.para.items = items;
        }
    }

    /// tex.web § 1001
    fn page_from_record(&mut self) -> Option<(Vec<crate::engine::linebreak::Kp>, [Dim; 3])> {
        let id = self.natural.filter(|_| self.mode == Modes::VERTICAL)?.para.items?;
        let list = self.below_topskip(self.kp_list(id))?;
        let size = crate::engine::linebreak::vpack(&list, crate::engine::value::MAX_DIMEN);
        Some((list, size))
    }

    fn page_measured(&mut self) -> bool {
        let Some((list, [_, x, d])) = self.page_from_record() else { return false };
        *self.main_depth = d;
        if let Some(n) = &mut *self.natural {
            n.first = First::of(Dim::exact(0));
            let mut base = Natural { along: Dim::exact(0), depth: Dim::exact(0), undo: [None; TAIL], ..*n };
            base.tail = [Last::Empty; TAIL];
            (n.along, n.depth) = (x, d);
            (n.tail, n.below) = ([Last::UNKNOWN; TAIL], None);
            n.unpacked(&base, &list);
            *self.main_tail = n.tail[0];
        }
        true
    }

    /// tex.web § 1001
    fn below_topskip(
        &mut self,
        mut list: Vec<crate::engine::linebreak::Kp>,
    ) -> Option<Vec<crate::engine::linebreak::Kp>> {
        let top = match self.engine_value("page.top") {
            Value::Glue(g) => g,
            Value::Int(0) => self.glue_parameter("topskip")?,
            _ if !self.engine_value_set("page.top") => self.glue_parameter("topskip")?,
            _ => return None,
        };
        if let Some(at) = list.iter().position(|k| k.boxed_item()) {
            let zero = Dim::exact(0);
            let glue = match list[at] {
                Kp::Box { h, .. } => Kp::glue(crate::engine::value::Glue { width: (top.width - h).max(0), ..top }),
                _ => Kp::Loose { w: zero, h: Dim::exact(top.width).join(zero), d: zero, of: Loose::Glue },
            };
            list.insert(at, glue);
        }
        Some(list)
    }

    /// tex.web § 1017, tex.web § 1001
    pub(super) fn page_box_list(
        &mut self,
        (items, texts): crate::engine::linebreak::VList,
        penalty: i64,
        size: [Dim; 2],
    ) -> Option<crate::engine::linebreak::VList> {
        use crate::engine::linebreak::vpack;
        let (&Kp::Penalty(p), items) = items.split_last()? else { return None };
        let list = self.below_topskip(items.to_vec())?;
        let [_, x, d] = vpack(&list, crate::engine::value::MAX_DIMEN);
        (p == penalty && size[0].agrees(x) && size[1].agrees(d)).then(|| (list.into(), texts))
    }

    /// tex.web § 994, tex.web § 1005
    pub(crate) fn build_page(&mut self, span: Span) {
        self.clear_engine("page.wait");
        self.take_contributions();
        self.page_so_far_moved(false);
        if self.assumes("assume_forced_page_breaks", |a| a.assume_forced_page_breaks) {
            crate::analysis::observe::page_fill(self);
            self.page_passed();
            return;
        }
        if !std::mem::take(&mut self.page_grew) || self.output_active() || !self.page_touched {
            return;
        }
        // tex.web § 1008
        if self.page_length().hi <= self.page_goal().lo {
            return;
        }
        let by = self.intern("output");
        self.split(by, span, 2, |m, arm| {
            if arm == 0 {
                if let Some(n) = &mut *m.natural {
                    n.tail[1..].fill(Last::UNKNOWN);
                }
                m.fire_up(INF_PENALTY, [Last::UNKNOWN; TAIL], span);
            }
            true
        });
    }

    pub(crate) fn page_length(&self) -> Dim {
        self.page_length_of(*self.natural)
    }

    fn page_length_of(&self, natural: Option<Natural>) -> Dim {
        match natural {
            Some(n) if self.mode == Modes::VERTICAL => n.along,
            Some(n) => n.para.along,
            None => Dim::ANY,
        }
    }

    /// `\pagetotal` is of the main list, also read in a box (tex.web § 982): its length, and whether it has a first box.
    pub(crate) fn main_length(&self, natural: Option<Natural>) -> (Dim, First) {
        let Some(nest) = self.env.nests().flatten().next() else {
            return (self.page_length_of(natural), natural.map_or_else(First::default, |n| n.first));
        };
        match nest.natural {
            Some(n) if nest.mode == Modes::VERTICAL => (n.along, n.first),
            Some(n) if nest.mode == Modes::HORIZONTAL && nest.list == Modes::VERTICAL => (n.para.along, n.first),
            _ => (Dim::ANY, First::default()),
        }
    }

    pub(super) fn set_page_length(&mut self, length: Dim) {
        let vertical = self.mode == Modes::VERTICAL;
        if let Some(n) = &mut *self.natural {
            match vertical {
                true => n.along = length,
                false => n.para.along = length,
            }
        }
    }

    /// tex.web § 986, tex.web §§ 1080, 1105
    pub(crate) fn page_took_all(&mut self) -> bool {
        self.mode == Modes::VERTICAL
            && matches!(*self.main_tail, Last::HBox(_) | Last::VBox | Last::Box | Last::Penalty(_))
            && self.page_wait() == Some(None)
            && self.fixed_engine_int("page.rule") == Some(0)
    }

    pub(crate) fn page_empty(&self) -> bool {
        !self.page_touched
    }

    /// tex.web § 1001
    pub(super) fn topskip(&mut self) -> Dim {
        self.glue_natural("topskip")
    }

    /// `Some(true)` a horizontal list, `Some(false)` an internal vertical one. `None` for the main vertical list, whose
    /// tail the page builder may take (tex.web § 1000), math and unknown modes.
    pub(crate) fn list_kind(&self) -> Option<bool> {
        if self.mode.is_empty() {
            None
        } else if self.mode.within(Modes::ANY_HORIZONTAL) {
            Some(true)
        } else if self.mode == Modes::INTERNAL_VERTICAL {
            Some(false)
        } else {
            None
        }
    }

    pub(super) fn kp_of(&self, item: &Item, horizontal: bool) -> Option<Option<crate::engine::linebreak::Kp>> {
        use crate::engine::linebreak::Kind;
        let zero = Dim::exact(0);
        let loose = |[w, h, d]: [Dim; 3], of| Some(Some(Kp::Loose { w, h, d, of }));
        let glue = |w: Dim| loose(if horizontal { [w, zero, zero] } else { [zero, w, zero] }, Loose::Glue);
        let known = |d: Option<Option<Scaled>>| d.flatten();
        match *item {
            Item::Penalty(Some(..=EJECT_PENALTY)) if self.mode == Modes::HORIZONTAL => None,
            Item::Penalty(Some(p)) => Some(Some(Kp::Penalty(p))),
            Item::Glue(w, g) => match g.and_then(|g| g.glue()) {
                Some(g) => Some(Some(Kp::glue(g))),
                None => glue(w),
            },
            Item::Kern(Some(w)) => Some(Some(Kp::Kern { w, explicit: true })),
            Item::Kern(None) => glue(Dim::ANY),
            Item::Zero => loose([zero; 3], Loose::Zero),
            // tex.web § 866
            Item::Node(MATH_NODE) => Some(Some(Kp::Kern { w: 0, explicit: true })),
            Item::Node(INS | ADJUST) => Some(Some(Kp::Moved(None))),
            Item::Node(_) => Some(Some(Kp::Whatsit)),
            Item::Mark(k) => Some(k),
            Item::Box(b) => match b.map(|x| x.known()) {
                [Some(w), Some(h), Some(d)] => Some(Some(Kp::boxed(w, h, d))),
                _ => loose(b, Loose::Box),
            },
            // tex.web § 651, tex.web § 668
            Item::Rule { width, height, depth } => {
                let across =
                    |d: Option<Option<Scaled>>, running: bool| if running { d.unwrap_or(Some(0)) } else { known(d) };
                let (width, height, depth) =
                    (across(width, !horizontal), across(height, horizontal), across(depth, horizontal));
                let rule = |((w, h), d)| Kp::Box { w, h, d, chr: None, lig: 0, line: None, kind: Kind::Rule };
                match width.zip(height).zip(depth) {
                    Some(size) => Some(Some(rule(size))),
                    None => loose([width, height, depth].map(|x| x.map_or(Dim::ANY, Dim::exact)), Loose::Box),
                }
            }
            _ => Some(None),
        }
    }

    pub(super) fn spaces_followed(&mut self) {
        let from = self.spaces_wait();
        self.open_spaces.drain(from..).for_each(|s| self.out.facts.kept_spaces.insert_mut(s, ()));
        self.taken_space = None;
    }

    pub(super) fn spaces_wait(&self) -> usize {
        let open = self.open_spaces.len();
        let outer = (open > 0).then(|| self.env.nests().rev().find_map(|n| n?.spaces)).flatten();
        outer.map_or(0, |n| open.min(n as usize))
    }
}
