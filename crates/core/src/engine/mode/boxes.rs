//! Boxes, leaders and the page builder.

use super::*;

/// § 1054: the penalty `\end` breaks the last page at.
const END_PENALTY: i64 = -0o10000000000;

impl Machine<'_> {
    /// tex.web § 1075 `box_end`: a finished box goes to a register, the
    /// current list, or nowhere satex follows.
    pub(super) fn box_end(&mut self, context: BoxContext, state: BoxState, dims: [Dim; 3]) {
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
                self.box_staged(register, |m| {
                    m.set_box(register, state, global, within);
                    if state != BoxState::Unknown {
                        m.set_box_dims(register, dims);
                    }
                });
            }
            BoxContext::Direct => self.append_box(state, dims),
            BoxContext::Shift(shift) => {
                let dims = self.shifted(dims, shift);
                self.append_box(state, dims);
                // `\lastbox` takes the box back at its shifted size (§ 1081).
                if let Some(n) = &mut *self.natural
                    && n.tail[0] == Last::Box
                {
                    n.tail[0] = Last::Other;
                }
            }
            BoxContext::Ship => {
                let ranges = std::mem::take(&mut self.fetched);
                self.place_chars(ranges, false);
                if state != BoxState::Void {
                    self.ship_mag(state != BoxState::Unknown);
                }
                self.ship_pending();
            }
            BoxContext::Leaders => {
                self.fetched.clear();
                if state != BoxState::Void {
                    self.leader_glue(dims.map(Some));
                }
            }
        }
    }

    /// tex.web § 1078: after a leaders box or rule of size `dims` comes glue along the list, else the leaders go.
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

    /// tex.web §§ 656, 671: a leaders box or rule makes a horizontal list as
    /// high and deep as it is, a vertical one as wide. A running length
    /// (`None`) does neither.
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

    /// tex.web § 653 and § 670: a shifted box raises the height and lowers the
    /// depth of a horizontal list, and widens a vertical one. In math it is
    /// packed alone (§ 720 `clean_box`).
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

    /// Appends a box register's contents to the current list. A void
    /// register appends nothing (tex.web § 1076).
    pub(crate) fn append_box(&mut self, state: BoxState, dims: [Dim; 3]) {
        let ranges = std::mem::take(&mut self.fetched);
        crate::analysis::observe::background(self, &ranges, dims[0]);
        crate::analysis::observe::posed(self, &ranges);
        self.place_chars(ranges, self.mode.within(Modes::INTERNAL_VERTICAL.union(Modes::RESTRICTED_HORIZONTAL)));
        crate::analysis::observe::box_break(self);
        // A known-size hbox onto an empty horizontal list is the list itself,
        // as `\lastbox` takes it back (§ 1080).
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
            // It may be void. What breaks it holds stay in it.
            *self.material = *self.material & !BREAKS | breaks;
            if let (Some(n), Some(before)) = (&mut *self.natural, before) {
                n.forced = before.forced;
                if self.mode == Modes::INTERNAL_VERTICAL && !n.forced.is_empty() {
                    n.forced.box_here(None);
                }
            }
        }
        self.box_tail(state);
        if alone && let Some(n) = &mut *self.natural {
            n.emptied();
            n.tail[0] = Last::Box;
            (n.held, n.boxes) = (1, 1);
        }
    }

    /// The tail a box leaves, by its kind, for `\lastbox` (tex.web § 1080).
    /// In math a box is a noad.
    pub(super) fn box_tail(&mut self, kind: BoxState) {
        let math = self.mode.meets(Modes::ANY_MATH);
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
        self.record_kind(kind);
    }

    /// The box that came last is recorded with its kind, which a page put back keeps (§ 1026).
    fn record_kind(&mut self, state: BoxState) {
        use crate::engine::linebreak::{Kind, Kp};
        let as_kind = match state {
            BoxState::HBox => Kind::H,
            BoxState::VBox => Kind::V,
            _ => return,
        };
        let vertical = self.list_kind() == Some(false) || self.mode == Modes::VERTICAL;
        let Some(mut n) = self.natural.filter(|_| vertical) else { return };
        if let Some((Kp::Box { w, h, d, chr: None, lig, line, kind: Kind::Any }, before)) = self.kp_last(n.para.items) {
            n.para.items = Some(before);
            self.kp_push(&mut n.para.items, Kp::Box { w, h, d, chr: None, lig, line, kind: as_kind });
            *self.natural = Some(n);
        }
    }

    /// §§ 987, 1000: the page's first box or rule freezes its goal and largest depth (`page.vsize`,
    /// `page.maxdepth`); an output routine's list is not the page. Where it only may have come (not `sure`), so do they.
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
            // A goal assigned to the empty page is gone. Where the page may have been frozen before, it may hold.
            let assigned = built.map_or(Value::Unknown, Value::Int);
            self.set_engine("page.set.pagegoal", assigned, true);
        }
        self.set_engine("page.built", if sure { Value::Int(1) } else { Value::Unknown }, true);
    }

    /// § 1000: whether a box or rule is on the page. `None` where not every path has one, or one of unknown kind came.
    fn page_holds(&mut self) -> Option<bool> {
        let boxes = self.natural.filter(|_| self.mode == Modes::VERTICAL).map_or(0, |n| n.boxes);
        match self.page_touched {
            false => Some(false),
            true => (boxes > 0 || self.fixed_engine_int("page.built") == Some(1)).then_some(true),
        }
    }

    /// [`Machine::page_holds`], a path for each where it is not known. The empty page is one again.
    fn page_decided(&mut self, span: Span) -> bool {
        let holds = self.page_holds().unwrap_or_else(|| self.arm_of(2, 1, span) == 1);
        if holds {
            self.freeze_page(true);
        } else if self.page_touched {
            self.page_touched = false;
            for key in ["page.built", "page.rule", "page.wait"] {
                self.clear_engine(key);
            }
            self.set_page_length(Dim::exact(0));
            self.page_so_far_moved(true);
        }
        holds
    }

    /// § 987: parameter `name` as the page froze it in `slot`, else as it is now.
    fn page_frozen(&mut self, name: &str, slot: &str) -> Dim {
        let now = self.dimen_parameter(name);
        let sym = self.engine_sym(slot);
        match self.fixed_engine_int("page.built") {
            Some(1) => self.slot_value(sym).map_or(Dim::ANY, |v| Dim::of(&v)),
            Some(_) => now,
            None => now.join(self.slot_value(sym).map_or(now, |v| Dim::of(&v))),
        }
    }

    /// The page goal: `\vsize` when the page's first box came (§ 987), or what was assigned to `\pagegoal` since
    /// (§ 1245), less what inserts took (§§ 1009, 1010).
    pub(crate) fn page_goal(&mut self) -> Dim {
        let goal = self.intern("pagegoal");
        let goal = match self.page_assigned(goal) {
            None | Some(Value::Int(_)) => self.page_frozen("vsize", "page.vsize"),
            Some(v) => Dim::of(&v),
        };
        goal.reduced_by(self.page_lowered())
    }

    /// How much inserts may have lowered the goal.
    fn page_lowered(&mut self) -> Dim {
        let sym = self.engine_sym("page.lowered");
        match self.slot_value(sym) {
            None | Some(Value::Int(_)) => Dim::exact(0),
            Some(v) => Dim::of(&v),
        }
    }

    fn lower_goal(&mut self, by: Dim) {
        // An insert in a box never reaches the page, and a split one takes less (§ 1010).
        let lowered = self.page_lowered().extended_by(by.join(Dim::exact(0)));
        self.set_engine("page.lowered", lowered.value(), true);
    }

    /// § 1100: an insert of class `n` begins. `page.inserts` and `page.insert.⟨n⟩` are 1 where one
    /// reaches the page, 2 where it may, the latter 3 where its rest also reaches the next page.
    /// The first of its class takes the class's `\skip` and what its box still holds (§ 1009).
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
            let skip = self.register_sym(RegKind::Skip, n);
            let skip = match self.env.get(skip).map(|_| self.env.value(skip)) {
                None => Dim::exact(0),
                Some(Value::Glue(g)) => Dim::exact(g.width),
                Some(_) => Dim::ANY,
            };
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

    /// §§ 1009, 1010: the insert's list ended and is `natural`. It lowers the goal by its size times the class's
    /// `\count` over 1000. One past the class's `\dimen` or the page is split where it may break, and the rest waits
    /// for the next page. All classes count together against the one's `\dimen`: a split too many is only possible.
    pub(super) fn insert_ends(&mut self, natural: Option<Natural>) {
        let size = natural.map_or(Dim::ANY, |n| n.along.extended_by(n.depth.at_least_zero()));
        let whole = matches!(self.fixed_engine_int("page.insert.scale"), Some(0..=1000));
        let (sum, room) = (self.engine_sym("page.insert.size"), self.engine_sym("page.insert.room"));
        let room = self.slot_value(room).map_or(Dim::ANY, |v| Dim::of(&v));
        self.lower_goal(if whole { size } else { Dim::ANY });
        let sum = self.slot_value(sum).map_or(Dim::exact(0), |v| Dim::of(&v)).extended_by(size);
        self.set_engine("page.insert.size", sum.value(), true);
        // Pages that break only where forced have room for all that is on them.
        let splits = match self.assumes("assume_forced_page_breaks", |a| a.assume_forced_page_breaks) {
            true => sum.lo > room.hi,
            false => sum.hi > room.lo || self.page_length().hi > self.page_goal().lo,
        };
        // A list of one item has no place to break.
        if splits && natural.is_none_or(|n| n.tail[1] != Last::Empty) {
            self.set_engine("page.insert.splits", Value::Int(1), true);
            // § 1010: what TeX's own break of the list leaves waits for the next page. Less room leaves no less.
            let list = natural.and_then(|n| n.para.items).map(|id| self.kp_list(id));
            let parts = (list.zip(room.known()).zip(self.dimen_parameter("splitmaxdepth").known()))
                .map(|((l, h), d)| crate::engine::linebreak::vsplit_list(&l, h, d, Default::default()));
            // § 976, of the split that may be.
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

    /// `\insertpenalties`: what splitting this page's inserts costs (tex.web § 1010), and once it ended how many wait
    /// for the next (§§ 1012, 1023). Neither is followed where there is an insert.
    fn set_insert_penalties(&mut self, to: Option<i64>) {
        if to.is_none() || self.int_parameter("insertpenalties") != to {
            let sym = self.intern("insertpenalties");
            self.env.set_value(sym, to.map_or(Value::Unknown, Value::Int), true);
        }
    }

    /// §§ 1014, 1018: a page that ends puts its inserts into the boxes of their classes, unless `\holdinginserts`
    /// is positive. Past a break that was not `forced`, some may wait for the next page.
    fn insert_boxes(&mut self, forced: bool) {
        if self.fixed_engine_int("page.inserts") == Some(0) {
            return self.set_insert_penalties(Some(0));
        }
        self.set_insert_penalties(None);
        let held = self.int_parameter("holdinginserts").map(|h| h > 0);
        // The rest of a split one is on the next page, which may split it again. The first of a class to reach the page
        // is on it, in part at least (§ 1020).
        let (here, forced) = (forced, forced && self.fixed_engine_int("page.insert.splits") == Some(0));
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
                self.set_box(Some(n), if filled { BoxState::VBox } else { BoxState::Unknown }, true, None);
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
            if self.engine_value_set("page.lowered") {
                self.set_engine("page.lowered", Dim::exact(0).value(), true);
            }
        } else {
            self.set_engine("page.inserts", Value::Int(if rests { 1 } else { 2 }), true);
        }
    }

    /// A box or rule reaches the page, or may (not `sure`).
    pub(crate) fn touch_page(&mut self, sure: bool) {
        // Paragraph material goes to the list it is on (§ 1096): in a vbox, never the page.
        let outer = Modes::HORIZONTAL.union(Modes::DISPLAY_MATH);
        if self.mode.meets(Modes::VERTICAL) || self.mode.meets(outer) && self.list.meets(Modes::VERTICAL) {
            self.page_so_far_moved(!self.page_touched);
            // § 1001: `\topskip` glue goes above the page's first box.
            if !self.page_touched {
                self.page_takes_glue("topskip");
            }
            // §§ 987, 1076: a box on the main vertical list freezes the page.
            if self.mode == Modes::VERTICAL {
                self.freeze_page(sure);
                self.clear_engine("page.rule");
            }
            self.page_touched = true;
            // Read only without the assumption: under it, a page gone would leave a trace no run looks at.
            self.page_grew = !self.assumes("assume_forced_page_breaks", |a| a.assume_forced_page_breaks);
            // The page builder may run now. Lines reach it at the paragraph's end,
            // which sets `\badness` (§§ 1096, 1145), so characters leave it.
            if !self.mode.within(Modes::HORIZONTAL) {
                self.set_badness(None);
            }
        }
    }

    /// tex.web § 812: an alignment's rows and `\noalign` material went onto the list around it as one, then the
    /// page builder runs. On the page they start it, as a box does, and their forced breaks end it (§ 1005).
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
                // § 1001: what stood before the first box is dropped, and `\topskip` glue stands there instead.
                let top = self.topskip().max(Dim::exact(0));
                self.set_page_length(Dim::exact(0).join(self.page_length().extended_by(top)));
            }
            // § 1000: glue or a kern a last `\noalign` left still waits, how much is not followed.
            self.set_engine("page.wait", Value::Unknown, true);
            *self.main_tail = Last::UNKNOWN;
            *self.main_depth = Dim::ANY;
        }
        self.touch_page(self.natural.is_some_and(|n| n.boxes > 0));
    }

    /// A list whose items are not followed goes onto the page: its length and end are not known, nor what of it waits.
    pub(super) fn moved_onto_page(&mut self) {
        self.set_page_length(Dim::ANY);
        self.set_engine("page.wait", Value::Unknown, true);
        *self.main_tail = Last::UNKNOWN;
        *self.main_depth = Dim::ANY;
        if let Some(n) = &mut *self.natural {
            n.tail = [Last::UNKNOWN; TAIL];
        }
    }

    /// § 1103: a ⟨number⟩ as a penalty on the list.
    pub(crate) fn append_penalty(&mut self, span: Span) {
        let penalty = self.scan_number();
        // An interval that ends above -10000 forces nothing.
        let may = penalty.is_none() && self.abs.is_none_or(|n| n.lo <= EJECT_PENALTY);
        self.put_penalty(penalty, may, span);
    }

    /// A penalty goes onto the list. `may`: its value is not known, and it may force a break.
    pub(super) fn put_penalty(&mut self, penalty: Option<i64>, may: bool, span: Span) {
        let forced = penalty.filter(|p| *p <= EJECT_PENALTY);
        if self.mode == Modes::HORIZONTAL && forced.is_some() {
            crate::analysis::observe::align(self, crate::analysis::facts::Align::Break);
        }
        // The item before, where the tail is followed.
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
        // tex.web §§ 1005, 1012: a forced break on the main vertical list ejects the page, which is then empty.
        // Otherwise the penalty builds the page (§ 1103).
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

    /// A forced break whose penalty is not known, on the page.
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

    /// tex.web § 1245 `alter_page_so_far`: a page dimension assigned since the
    /// page builder last set it. Global, as the array is.
    pub(crate) fn page_assigned(&mut self, named: Sym) -> Option<Value> {
        let sym = self.engine_sym(&format!("page.set.{}", self.name(named)));
        self.slot_value(sym)
    }

    /// What `sym` holds, an interval too, which [`crate::engine::env::Env::value`] reads as unknown.
    fn slot_value(&self, sym: Sym) -> Option<Value> {
        self.env.get(sym).map(|b| b.value.clone())
    }

    /// tex.web §§ 987, 994: the page builder sets the page dimensions, anew
    /// where it starts a page (`fresh`), else by what it moves.
    pub(super) fn page_so_far_moved(&mut self, fresh: bool) {
        // The page keys are fixed names: no unpinned write reaches them.
        if self.fixed_engine_int("page.set") == Some(0) {
            return;
        }
        for name in crate::engine::builtins::PAGE_SO_FAR {
            let sym = self.engine_sym_fmt(format_args!("page.set.{name}"));
            match self.env.value(sym) {
                _ if fresh => self.env.set_value(sym, Value::Int(0), true),
                Value::Int(_) => {}
                // § 1010: only inserts move the goal.
                _ if name == "pagegoal" => {}
                _ => self.env.set_value(sym, Value::Unknown, true),
            }
        }
        if fresh {
            self.clear_engine("page.set");
        }
    }

    /// etex.ch `\savingvdiscards`: an item the page builder discards (`None`:
    /// unknown which) is kept for `\pagediscards`.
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

    /// tex.web §§ 994, 1000, 1056: glue, kerns and rules wait on the
    /// contribution list until the page builder runs after a box or penalty.
    /// `page.wait` keeps the page length before the first that waits (`0`:
    /// none waits, `1`: one waits on an empty page, which has no length yet).
    pub(super) fn contribute(&mut self, item: &Item) {
        let waits = matches!(item, Item::Glue(..) | Item::Kern(_) | Item::Rule { .. });
        let wait = match (self.mode == Modes::VERTICAL, item) {
            (_, Item::Penalty(_) | Item::Zero | Item::Mark(_) | Item::Node(_)) | (false, Item::Rule { .. }) => return,
            (true, _) if waits && self.page_empty() => Value::Int(1),
            (true, _) if waits && self.page_wait() != Some(None) => return,
            (true, _) if waits => self.page_length().value(),
            (true, _) => return self.clear_engine("page.wait"),
            (false, _) => Value::Unknown,
        };
        self.set_engine("page.wait", wait, true);
    }

    /// The page length before the waiting glue and kerns (`Some(None)`: none
    /// waits, `None`: unknown).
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

    /// TeX meets the glue of infinite shrink that waits under `key`, all but `dropped` if that is one: an error, only a
    /// possible one where the count is open.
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
        self.diagnose(severity, "infinite-shrinkage", at, format!("Infinite glue shrinkage found {place}"));
    }

    /// tex.web §§ 994, 1056: a rule on the main vertical list waits on the
    /// contribution list, which the page builder empties at its next run
    /// (after a box, penalty, `\par`, or paragraph start). Only then is the
    /// page frozen.
    pub(crate) fn take_contributions(&mut self) {
        // § 1004
        self.found_shrink("page.shrink", Last::Empty, "on current page");
        let rule = self.fixed_engine_int("page.rule");
        if rule != Some(0) {
            self.touch_page(rule.is_some());
        }
    }

    /// tex.web §§ 1005, 1012-1025: a forced break ejects a page holding a box.
    /// `\box255` gets the page (size unknown here), `\outputpenalty` the
    /// penalty, and `\output` runs in its own group in internal vertical mode.
    /// Without an output routine the page ships out (§ 1023).
    pub(crate) fn fire_up(&mut self, penalty: i64, before: [Last; TAIL], span: Span) {
        if !self.page_touched || self.output_active() {
            if !self.page_touched && self.mode == Modes::VERTICAL {
                // § 1000: glue and kerns before the first box are dropped.
                self.clear_engine("page.wait");
            }
            return;
        }
        // A page that may be empty ends on one path only. One that fills is not.
        if penalty <= EJECT_PENALTY && !self.page_decided(span) {
            return;
        }
        // Pages break only where forced, so record the fill before this break.
        if self.assumes("assume_forced_page_breaks", |a| a.assume_forced_page_breaks) {
            crate::analysis::observe::page_fill(self);
        }
        self.page_touched = false;
        self.pages += 1;
        // What the routine reads (§ 421), and packs the page to (§ 1017).
        self.clear_engine("page.wait");
        let goal = self.page_goal();
        self.set_engine("page.out.pagegoal", goal.value(), true);
        let total = self.intern("pagetotal");
        let total = self.page_dimension(total).filter(|_| penalty <= EJECT_PENALTY);
        self.set_engine("page.out.pagetotal", total.unwrap_or(Value::Unknown), true);
        let deepest = self.page_frozen("maxdepth", "page.maxdepth");
        // Pages that filled before this break may have been shipped.
        let filled = self.page_length().hi > goal.lo;
        self.page_so_far_moved(true);
        // §§ 1012-1014: the page's marks, those of earlier pages kept apart.
        // A forced break takes the whole list; past any other, it is lost.
        let page = match &mut *self.natural {
            Some(n) if self.mode == Modes::VERTICAL => {
                std::mem::replace(&mut n.para.items, (penalty <= EJECT_PENALTY).then_some(0))
            }
            _ => None,
        };
        // Only what a mark command may read of them: else a run after an edit meets no state of the last one.
        use crate::engine::linebreak::{marks, vlist_cat};
        let hist = (self.list_slot("marks.hist").zip(self.list_slot("marks.page")))
            .map(|(h, p)| marks(vlist_cat(h, Some(p)), false));
        self.set_list_slot("marks.hist", hist);
        let page = page.filter(|_| penalty <= EJECT_PENALTY).map(|id| self.vlist_of(id));
        let page_list = page.clone();
        self.set_list_slot("marks.page", page.map(|p| marks(p, true)));
        // § 1017: `\box255` is as wide as its widest item: all of the page at a forced break.
        let wide = match &mut *self.natural {
            Some(n) if self.mode == Modes::VERTICAL && penalty > EJECT_PENALTY => {
                n.wide = Dim::exact(0).join(n.wide);
                n.wide
            }
            Some(n) if self.mode == Modes::VERTICAL => std::mem::replace(&mut n.wide, Dim::exact(0)),
            _ => Dim::ANY,
        };
        let width = if penalty <= EJECT_PENALTY { wide } else { Dim::exact(0).join(wide) };
        // At a forced break the page holds the whole list (top discards
        // not counted, § 1000) and `\topskip` glue (§ 1001), which the
        // length holds once its first box is followed.
        let main = self.natural.filter(|_| self.mode == Modes::VERTICAL);
        let top = match main.map(|n| n.first) {
            Some(first) if first.is_held() => Dim::exact(0),
            _ => self.glue_parameter("topskip").map_or(Dim::ANY, |g| Dim::range(0, g.width.max(0))),
        };
        let along = self.page_length();
        let natural = along.extended_by(top);
        // The next page starts empty. A box that came last stands after any break but a forced one (§ 1005), and
        // is on it with some of what came before.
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
        // § 669: depth at most `\maxdepth`.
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
        // § 1005: the page ends at its first forced break.
        self.set_box_calm(Some(OUTPUT_BOX));
        self.set_box_held(Some(OUTPUT_BOX), [0, if forced { boxes } else { 1 }]);
        // § 1017: the break stays behind, so the page's last item is what preceded the penalty.
        self.set_box_last(Some(OUTPUT_BOX), before[0]);
        // What lies under an earlier forced break went with that break's page (§ 1005).
        let mut tail = before;
        let cut = tail.iter().position(|l| matches!(l, Last::Penalty(p) if *p <= EJECT_PENALTY)).unwrap_or(TAIL);
        tail[cut..].fill(Last::UNKNOWN);
        self.set_box_under(Some(OUTPUT_BOX), tail);
        let lead = self.engine_sym("page.lead");
        let lead = self.env.value(lead);
        self.set_box_slot(Some(OUTPUT_BOX), "lead", lead);
        self.box_commit();
        self.set_engine("page.lead", Value::Int(0), true);
        self.clear_engine("page.mark");
        let output = self.intern("output");
        self.split_values(output, span);
        // § 1024: an output with no `\shipout` since is a dead cycle. At `\maxdeadcycles` of them TeX ships instead:
        // counted where one routine's list fires the next ([`Machine::page_resumes`]).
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
            // § 1023: no output routine ships the page.
            Some(tokens) => {
                if !tokens.is_empty() {
                    let message = format!("Output loop---{most} consecutive dead cycles");
                    self.diagnose(Severity::Imprecision, "output-loop", span, message);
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
                self.diagnose(
                    Severity::Assumption,
                    "unknown-token-list",
                    span,
                    "\\output is unknown here, and what it holds was not run".into(),
                )
            }
        }
    }

    /// tex.web § 1054 `its_all_over`: while something is on the page or waits for it, or the last output shipped
    /// nothing, `\end` puts an empty line, `\vfill` and a forced break on the page and is read again. A routine that
    /// always puts its page back never lets TeX end: satex goes round `\maxdeadcycles` times. Where only the rest of a
    /// split insert may be on the page, one path goes round, once.
    pub(crate) fn page_flushed(&mut self, end: Token) -> bool {
        let most = self.int_parameter("maxdeadcycles").unwrap_or(1).max(1);
        // A count not known may be the last round's.
        let round = self.fixed_engine_int("end.round").unwrap_or(most);
        if self.mode != Modes::VERTICAL || self.natural.is_none() || round >= most {
            return false;
        }
        // One round of a routine whose breaks are not known holds the ways of the next.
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
        self.box_tail(BoxState::HBox);
        let stretch = crate::engine::value::Stretch { amount: crate::engine::value::UNIT, order: 2 };
        self.append_item(Item::glue(Some(0), Some(crate::engine::value::Glue { stretch, ..Default::default() })));
        let before = self.natural.map_or([Last::UNKNOWN; TAIL], |n| n.tail);
        self.append_item(Item::Penalty(Some(END_PENALTY)));
        self.take_contributions();
        self.fire_up(END_PENALTY, before, end.span);
        true
    }

    /// tex.web § 1026: the list an output routine leaves goes before the
    /// contributions, and the page builder runs over it again (§§ 1000, 1005).
    /// Glue, kerns and penalties on an empty page are dropped, and a forced
    /// penalty on a page holding a box fires the routine again. What follows
    /// waits in `output.back` until the routine ends.
    pub(super) fn page_resumes(&mut self, (items, texts): crate::engine::linebreak::VList, span: Span) {
        use crate::engine::linebreak::{Kp, vpack};
        let holds = |m: &mut Self, part: &mut Vec<Kp>| {
            let [w, x, d] = vpack(part, crate::engine::value::MAX_DIMEN);
            // a last box's depth counts once something follows
            m.set_page_length(m.page_length().extended_by(Dim::range(x.min(x + d), x.max(x + d))));
            if let Some(n) = m.natural.as_mut().filter(|_| m.mode == Modes::VERTICAL) {
                n.wide = n.wide.max(Dim::exact(w));
            }
            part.clear();
        };
        // A record that is not all of the page tells nothing of what follows it.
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
                    if let Kp::Box { h, .. } = k {
                        if !self.page_touched {
                            let top = self.topskip().reduced_by(Dim::exact(h)).max(Dim::exact(0));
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

    /// The page passed another `\vsize`: its length, which counts all since the last page shipped, becomes a range
    /// that holds it and starts at that `\vsize`, as far behind it as the last item reached. So two runs whose text
    /// differs before a `\vsize` have the same length again behind it. Where TeX broke the page is not known: what a
    /// document reads there is no more than this ([`Machine::page_dimension`]).
    fn page_passed(&mut self) {
        // A package leaves no page of its own, and what it reads keys its cache.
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
        // The length one item before; one of an earlier page tells nothing.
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

    /// The item `k` of a list kept with its marks' `texts`, for a record that keeps them with all others.
    pub(crate) fn with_text(
        &mut self,
        k: crate::engine::linebreak::Kp,
        texts: &[std::rc::Rc<[Token]>],
    ) -> crate::engine::linebreak::Kp {
        use crate::engine::linebreak::Kp;
        let Kp::Mark(c, t) = k else { return k };
        self.kp.texts.push(texts[t as usize].clone());
        Kp::Mark(c, self.kp.texts.len() as u32 - 1)
    }

    /// Whether the page's record is all of the page.
    pub(super) fn page_recorded(&mut self) -> bool {
        self.page_from_record().is_some_and(|(_, size)| self.page_length() == Dim::exact(size[1]))
    }

    /// § 1026: an item an output routine left goes onto the page's record, so the next `\box255` holds it.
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

    /// The page's recorded items with the `\topskip` glue (§ 1001), and their size.
    fn page_from_record(&mut self) -> Option<(Vec<crate::engine::linebreak::Kp>, [Scaled; 3])> {
        let id = self.natural.filter(|_| self.mode == Modes::VERTICAL)?.para.items?;
        let list = self.below_topskip(self.kp_list(id))?;
        let size = crate::engine::linebreak::vpack(&list, crate::engine::value::MAX_DIMEN);
        Some((list, size))
    }

    /// The page's length, depth and last items from its record: whether it has one.
    fn page_measured(&mut self) -> bool {
        let Some((list, [_, x, d])) = self.page_from_record() else { return false };
        *self.main_depth = Dim::exact(d);
        if let Some(n) = &mut *self.natural {
            n.first = First::of(Dim::exact(0));
            let mut base = Natural { along: Dim::exact(0), depth: Dim::exact(0), undo: [None; TAIL], ..*n };
            base.tail = [Last::Empty; TAIL];
            (n.along, n.depth) = (Dim::exact(x), Dim::exact(d));
            (n.tail, n.below) = ([Last::UNKNOWN; TAIL], None);
            n.unpacked(&base, &list);
            *self.main_tail = n.tail[0];
        }
        true
    }

    /// The page's items with the `\topskip` glue before the first box or rule (§ 1001).
    fn below_topskip(
        &mut self,
        mut list: Vec<crate::engine::linebreak::Kp>,
    ) -> Option<Vec<crate::engine::linebreak::Kp>> {
        use crate::engine::linebreak::Kp;
        let top = self.glue_parameter("topskip")?;
        if let Some((at, h)) = list.iter().enumerate().find_map(|(i, k)| match k {
            Kp::Box { h, .. } => Some((i, *h)),
            _ => None,
        }) {
            list.insert(at, Kp::glue(crate::engine::value::Glue { width: (top.width - h).max(0), ..top }));
        }
        Some(list)
    }

    /// The `\box255` list at a forced break (tex.web § 1017), from the page
    /// record: without the break's penalty, which stays behind, and with the
    /// `\topskip` glue (§ 1001) before the first box or rule. `None` if it
    /// does not add up to `size`.
    pub(super) fn page_box_list(
        &mut self,
        (items, texts): crate::engine::linebreak::VList,
        penalty: i64,
        size: [Dim; 2],
    ) -> Option<crate::engine::linebreak::VList> {
        use crate::engine::linebreak::{Kp, vpack};
        let (&Kp::Penalty(p), items) = items.split_last()? else { return None };
        let list = self.below_topskip(items.to_vec())?;
        let [_, x, d] = vpack(&list, crate::engine::value::MAX_DIMEN);
        (p == penalty && size.map(|v| v.known()) == [Some(x), Some(d)]).then(|| (list.into(), texts))
    }

    /// tex.web § 994 `build_page` where the page may have filled: material
    /// reached it since the last look, and its height against `\vsize` is
    /// unknown. One path fires the output routine (§ 1005, a break at glue:
    /// `\outputpenalty` 10000), the other goes on; they join after.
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
        // § 1008: the page fills only past its goal.
        if self.page_length().hi <= self.page_goal().lo {
            return;
        }
        let by = self.intern("output");
        self.split(by, span, 2, |m, arm| {
            if arm == 0 {
                // The break is at glue somewhere before the page's last item, which is
                // not known. What lies under that item may go with the page.
                if let Some(n) = &mut *m.natural {
                    n.tail[1..].fill(Last::UNKNOWN);
                }
                m.fire_up(INF_PENALTY, [Last::UNKNOWN; TAIL], span);
            }
            true
        });
    }

    /// The page length: the main vertical list's, or the `para` list's while a
    /// paragraph on it is open.
    pub(crate) fn page_length(&self) -> Dim {
        match *self.natural {
            Some(n) if self.mode == Modes::VERTICAL => n.along,
            Some(n) => n.para.along,
            None => Dim::ANY,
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

    /// Whether the page builder has certainly not frozen the page (tex.web § 986).
    /// tex.web §§ 1080, 1105: whether the page builder surely took all of the main vertical list,
    /// so nothing can be taken off its end.
    pub(crate) fn page_took_all(&mut self) -> bool {
        self.mode == Modes::VERTICAL
            && matches!(*self.main_tail, Last::HBox(_) | Last::VBox | Last::Box | Last::Penalty(_))
            && self.page_wait() == Some(None)
            && self.fixed_engine_int("page.rule") == Some(0)
    }

    pub(crate) fn page_empty(&self) -> bool {
        !self.page_touched
    }

    /// The `\topskip` width (tex.web § 1001).
    pub(super) fn topskip(&mut self) -> Dim {
        self.glue_natural("topskip")
    }

    /// Which list is being built: `Some(true)` horizontal, `Some(false)` a
    /// vertical list of its own. `None` for the main vertical list (whose
    /// tail the page builder may take, tex.web § 1000), math, and unknown modes.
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

    /// The recorded form of `item` on the list (`None`: not recorded,
    /// `Some(None)`: not known).
    pub(super) fn kp_of(&self, item: &Item, horizontal: bool) -> Option<Option<crate::engine::linebreak::Kp>> {
        use crate::engine::linebreak::Kp;
        let known = |d: Option<Option<Scaled>>| d.flatten();
        match *item {
            Item::Penalty(Some(..=EJECT_PENALTY)) if self.mode == Modes::HORIZONTAL => None,
            Item::Penalty(Some(p)) => Some(Some(Kp::Penalty(p))),
            Item::Glue(_, Some(g)) => Some(g.glue().map(Kp::glue)),
            Item::Kern(Some(w)) => Some(Some(Kp::Kern { w, explicit: true })),
            // § 866: a math node breaks as an explicit kern does.
            Item::Node(MATH_NODE) => Some(Some(Kp::Kern { w: 0, explicit: true })),
            Item::Node(INS | ADJUST) => Some(Some(Kp::Moved(None))),
            Item::Node(_) => Some(Some(Kp::Whatsit)),
            Item::Mark(k) if !horizontal => Some(k),
            Item::Box(b) => Some(
                b.map(|x| x.known()).iter().copied().collect::<Option<Vec<_>>>().map(|b| Kp::boxed(b[0], b[1], b[2])),
            ),
            // A running length adds nothing across: height and depth of a horizontal
            // list (§ 651), width of a vertical one (§ 668).
            Item::Rule { width, height, depth } => {
                let across =
                    |d: Option<Option<Scaled>>, running: bool| if running { d.unwrap_or(Some(0)) } else { known(d) };
                let (width, height, depth) =
                    (across(width, !horizontal), across(height, horizontal), across(depth, horizontal));
                Some(width.zip(height).zip(depth).map(|((w, h), d)| Kp::boxed(w, h, d)))
            }
            _ => Some(None),
        }
    }

    /// Material follows the open spaces' glue: they show.
    pub(super) fn spaces_followed(&mut self) {
        let from = self.spaces_wait();
        self.open_spaces.drain(from..).for_each(|s| self.out.facts.kept_spaces.insert_mut(s, ()));
        self.taken_space = None;
    }

    /// Where this list's own begin among the open spaces: those before are of the lists around its box.
    pub(super) fn spaces_wait(&self) -> usize {
        let open = self.open_spaces.len();
        let outer = (open > 0).then(|| self.env.nests().rev().find_map(|n| n?.spaces)).flatten();
        outer.map_or(0, |n| open.min(n as usize))
    }
}
