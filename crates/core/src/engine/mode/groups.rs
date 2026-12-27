//! Paragraph ends, groups, choices and mode commands.

use super::*;

impl Machine<'_> {
    /// `\par` (tex.web § 1094).
    pub(super) fn par(&mut self) {
        let acting = self.mode.and(Modes::ANY_VERTICAL.union(Modes::HORIZONTAL));
        if acting.is_empty() {
            return;
        }
        crate::analysis::observe::close_overhang(self);
        self.end_graf();
        self.normal_paragraph(acting == self.mode);
    }

    /// An unknown command may have started or ended a paragraph.
    /// `breaks`: it may have added a forced break (tex.web § 970).
    pub(crate) fn widen_mode(&mut self, breaks: bool) {
        *self.material |= MATERIAL | BOXED | if breaks { BREAKS } else { 0 };
        self.set_badness(None);
        *self.natural = None;
        if self.mode.meets(Modes::ANY_MATH) {
            *self.material |= BARE | OP;
        }
        let mut mode = self.mode;
        if mode.meets(Modes::ANY_VERTICAL) {
            mode = mode.union(Modes::HORIZONTAL);
        }
        if mode.meets(Modes::HORIZONTAL) {
            let list = self.list.and(Modes::ANY_VERTICAL);
            mode = mode.union(if list.is_empty() { Modes::VERTICAL } else { list });
        }
        self.mode = mode;
    }

    /// The `{` a box, an insertion or a math part begins with (tex.web § 403 `scan_left_brace`).
    /// TeX inserts a missing one.
    pub(super) fn box_left_brace(&mut self, span: Span) -> Span {
        loop {
            let Some(token) = self.next_x_token() else { return span };
            match token.tok {
                Tok::Chr(_, Catcode::Space) => {}
                Tok::Chr(_, Catcode::Begin) => return token.span,
                Tok::Cs(sym) => match self.env.meaning(sym) {
                    Meaning::Primitive(Primitive::Relax) => {}
                    Meaning::Char(_, Catcode::Space) => {}
                    Meaning::Char(_, Catcode::Begin) => return token.span,
                    _ => {
                        self.unread(token);
                        break;
                    }
                },
                _ => {
                    self.unread(token);
                    break;
                }
            }
        }
        self.diagnose(Severity::Warning, "missing-left-brace", span, "missing { inserted".into());
        span
    }

    /// Open the group of a list of its own, in `modes`.
    pub(super) fn open_list(&mut self, code: Option<u8>, modes: Modes, part: u8, span: Span) {
        crate::analysis::observe::box_break(self);
        let at = self.box_left_brace(span);
        self.open_group(GroupKind::Simple, at);
        self.record(Step::OpenGroup, Sym(0), at);
        // tex.web § 216 `push_nest`: a vertical list counts its own lines.
        let graf = (modes == Modes::INTERNAL_VERTICAL).then(|| {
            let sym = self.intern("prevgraf");
            let any = crate::engine::value::Num::range(0, crate::engine::value::WORD_MAX);
            let outer = self.env.num(sym).map_or(any, |n| n.1);
            self.set_prevgraf(Value::Int(0));
            outer
        });
        let ptex = self.out.plugins.engine.has_ptex();
        let (direction, as_made) = if ptex { self.list_direction() } else { (Some(0), true) };
        self.env.set_nest(Nest {
            graf,
            direction,
            spaces: Some(self.open_spaces.len() as u32),
            ..self.nest_here(code, true, part)
        });
        *self.material = 0;
        // tex.web § 1083: a box's horizontal list starts at 1000. A
        // vertical list's items are recorded for `\vsplit`.
        let para = Para { items: (modes == Modes::INTERNAL_VERTICAL).then_some(0), ..Para::default() };
        *self.natural = as_made.then(|| Natural { para, ..Natural::started() });
        self.mode = modes;
        self.list = modes;
        // tex.web § 1083: a box's vertical list starts with `\prevdepth` at
        // `ignore_depth`; the group gives the enclosing list's back at `}`.
        if modes == Modes::INTERNAL_VERTICAL {
            let sym = self.intern("prevdepth");
            self.env.set_value(sym, Value::Dimen(crate::engine::builtins::IGNORE_DEPTH), false);
        }
    }

    /// What a group opened here saves of the nest: the modes, the list and its natural size, nothing to shift, pack or fill.
    pub(super) fn nest_here(&self, code: Option<u8>, level: bool, part: u8) -> Nest {
        let looks = Looks(self.natural.looks(), self.list_looks()[0]);
        Nest {
            mode: self.mode,
            list: self.list,
            code,
            level,
            part,
            target: None,
            shift: Dim::exact(0),
            to: Packing::Natural,
            material: *self.material,
            natural: *self.natural,
            placed: false,
            from: self.out.facts.text.at.len() as u32,
            carried: self.carried_chars.len() as u32,
            literals: self.out.facts.literals.len() as u32,
            writes: self.pending_count(),
            align: None,
            conds: self.conds.len() as u32,
            graf: None,
            looks,
            direction: Some(0),
            spaces: None,
        }
    }

    /// A `{` of a simple group: in math it begins a math list (tex.web § 1153 `scan_math`, `push_math(math_group)`).
    pub(crate) fn simple_group_opened(&mut self) {
        let math = self.mode.and(Modes::ANY_MATH);
        if math.is_empty() {
            return;
        }
        // a `{…}` script: it ends with its group
        if self.script_pending.take().is_some() {
            self.script_groups.push(self.env.depth());
        }
        let code = if math == self.mode { Some(group::MATH) } else { None };
        // tex.web §§ 1153, 1186: a math group is one atom of the type `\mathord` … `\mathinner` gave it,
        // its list starts afresh. Its space before it goes on now.
        let mut part = 0;
        let script = self.natural.and_then(|n| n.script).filter(|_| code.is_some());
        if script.is_some() {
            // A `{…}` script is a list of its own, in the style a script
            // gets (§ 1176); the nucleus waits in the group's saved list.
            part = SCRIPT_GROUP;
        } else if code.is_some()
            && let Some(mut n) = *self.natural
        {
            n.math_box = None;
            part = self.next_atom(&mut n);
            // An accent's nucleus (§ 1165) is a list of its own, set cramped (§ 738).
            if n.accent.is_some() {
                part = ACCENT_GROUP;
            }
            *self.natural = Some(n);
        }
        self.env.set_nest(self.nest_here(code, false, part));
        if code.is_some()
            && let Some(n) = &mut *self.natural
        {
            (n.math_class, n.math_bin, n.math_prev, n.math_pending) = (None, None, None, None);
            (n.scripted, n.fraction, n.numerator, n.atoms) = (None, false, None, Atoms::default());
            // A box of the outer list: no breaks of its own (§ 720).
            n.math_seg = None;
            if let Some(sup) = script {
                (n.style, n.script, n.math_box) = (Self::script_style(n.style, sup), None, None);
                n.display = false;
            }
            if part == ACCENT_GROUP {
                (n.style, n.accent, n.left) = (n.style | 1, None, None);
            }
            if script.is_some() || part == ACCENT_GROUP {
                n.along = Dim::exact(0);
            }
            // The group's list starts empty; its box's height and depth the outer list takes at its end.
            (n.height, n.depth, n.tail) = (Dim::exact(0), Dim::exact(0), [Last::Empty; TAIL]);
        }
        self.mode = self.mode.map(|m| if m.meets(Modes::ANY_MATH) { Modes::MATH } else { m });
        self.set_noad(BARE);
    }

    /// A group ended: the modes it saved come back (tex.web § 1085 `package`, § 1186, § 1100), and a
    /// `\discretionary` or `\mathchoice` goes on to its next part (tex.web §§ 1119, 1174).
    pub(crate) fn group_closed(&mut self, nest: Option<Nest>, span: Span) {
        while self.script_groups.last().is_some_and(|&d| self.env.depth() < d) {
            self.script_groups.pop();
            crate::analysis::observe::align(self, crate::analysis::facts::Align::ScriptEnd);
        }
        let Some(mut nest) = nest else { return };
        self.end_direction(&mut nest);
        if let Some(outer) = nest.graf {
            self.set_prevgraf(Value::from_num(crate::engine::value::Quantity::Int, outer));
        }
        // tex.web § 1132: a `}` ending a row stands for a missing `\cr`.
        if nest.code == Some(group::ALIGN) && nest.align.is_some() {
            if self.mode != ALIGN_MODES {
                self.end_row(&mut nest);
                // § 1132: a row the `}` ended had no `v` part.
                if let Some(a) = &mut nest.align {
                    a.exact = None;
                }
                if let Some(n) = &mut nest.natural {
                    n.unshape_rows();
                }
            }
            let width = Self::align_width(&nest);
            if let (Some(n), Some(w)) = (&mut nest.natural, width) {
                n.wide = n.wide.max(w);
            }
            crate::analysis::observe::align(self, crate::analysis::facts::Align::End);
        }
        if nest.code == Some(group::HBOX)
            && nest.placed
            && matches!(nest.to, Packing::To(width) if width.known().is_some())
            && nest.shift == Dim::exact(0)
        {
            crate::analysis::observe::align(self, crate::analysis::facts::Align::BoxEnd);
        }
        if nest.code == Some(group::MATH) && self.degree_read() {
            self.await_math_operand(span);
        }
        if !nest.level {
            self.mode = self.mode.without(Modes::ANY_MATH).union(nest.mode.and(Modes::ANY_MATH));
            // The noad of the group, or the one it is a script of, is the tail again.
            self.set_noad(nest.material & NOAD_BITS);
            // The group's list, boxed (tex.web §§ 720, 755): its last character's italic correction, then the atom.
            if nest.code == Some(group::MATH) && nest.part == SCRIPT_GROUP {
                let outer = nest.natural.unwrap_or_else(Natural::any);
                self.close_script_group(outer);
            } else if nest.code == Some(group::MATH) && nest.part == ACCENT_GROUP {
                *self.natural =
                    self.natural.zip(nest.natural).and_then(|(inner, outer)| self.close_accent_group(inner, outer));
            } else if nest.code == Some(group::MATH)
                && let Some(mut n) = self.natural.or(nest.natural.map(|o| Natural {
                    // A size lost in the group widens; the noad is followed.
                    along: Dim::ANY,
                    height: Dim::ANY,
                    depth: Dim::ANY,
                    math_breaks: u32::MAX,
                    ..o
                }))
            {
                if n.fraction {
                    self.close_fraction(&mut n, nest.natural);
                }
                let outer = nest.natural.unwrap_or_else(Natural::any);
                // § 1186: an ordinary character alone is the nucleus; any other list is a box a script sits by.
                // One accent alone takes the group's place, which a box does not follow.
                let single = n.tail[0] == Last::Node(NOAD)
                    && n.tail[1] == Last::Empty
                    && matches!(n.math_prev, Some(Some(_)))
                    && n.atoms.codes().is_some_and(|c| c.len() == 1 && c[0] >> 12 == 0);
                // § 749: an operator atom's list is its box, around which limits sit (§ 750).
                let op = nest.part == 1;
                let (alone, width) =
                    (n.math_prev.flatten().filter(|_| single), n.along.reduced_by(outer.along).known());
                let nucleus = (n.atoms.codes().is_some() && (nest.part == 0 || op && width.is_some()) && !single)
                    .then(|| n.height.known().zip(n.depth.known()))
                    .flatten()
                    .map(|(h, d)| Nucleus::plain(h, d));
                let prev = if single && nest.part == 0 { n.math_prev } else { None };
                if prev.is_none() {
                    let italic = self.prev_italic(n.math_prev);
                    self.end_atoms(&mut n);
                    n.along = n.along.extended_by(italic);
                }
                (n.height, n.depth) = (outer.height.max(n.height), outer.depth.max(n.depth));
                (n.math_class, n.math_bin, n.math_prev) = (outer.math_class, outer.math_bin, prev);
                (n.math_box, n.tail) = (nucleus, outer.tail);
                (n.math_seg, n.math_breaks) = (outer.math_seg, outer.math_breaks);
                // A style or fraction inside stays in the group's list (§ 1186).
                (n.scripted, n.fraction, n.style, n.display) = (None, outer.fraction, outer.style, outer.display);
                // tex.web §§ 1153, 1186: the group's noad is the tail again.
                n.pushed(Last::Node(NOAD));
                let mut list = (n.script.is_none() && n.math_pending.is_none()).then_some(n);
                if op {
                    list = list.and_then(|n| self.op_group(n, &outer, alone, width));
                }
                *self.natural = list;
            }
            return;
        }
        // The spaces of the lists around it go on waiting. The last glue of an `\hbox` stays in it.
        let mut spaces = std::mem::take(&mut self.open_spaces);
        let own = spaces.split_off(nest.spaces.map_or(spaces.len(), |n| spaces.len().min(n as usize)));
        if self.mode.meets(Modes::RESTRICTED_HORIZONTAL) {
            own.into_iter().for_each(|s| self.out.facts.kept_spaces.insert_mut(s, ()));
        }
        // tex.web § 1085: a `\vbox` ends the paragraph still open in it.
        if self.mode.meets(Modes::HORIZONTAL) {
            self.end_graf();
        }
        self.open_spaces = spaces;
        self.mode = nest.mode;
        self.list = nest.list;
        let material = std::mem::replace(&mut *self.material, nest.material);
        self.end_word();
        let natural = std::mem::replace(&mut *self.natural, nest.natural);
        if nest.target.is_some() {
            self.box_set_aside(nest.looks);
        }
        // tex.web § 1100: what the output routine left on its list goes back onto the page, ahead of what waits.
        if nest.code == Some(group::OUTPUT) {
            use crate::engine::linebreak::Kp;
            // a recorded list goes item by item
            let list = natural.and_then(|o| o.para.items).map(|id| self.vlist_of(id));
            let waits = self.list_slot("output.back").filter(|w| !w.0.is_empty());
            // A list not recorded goes as a whole, but its breaks are read again.
            let mut breaks = match natural {
                _ if list.is_some() => Breaks::default(),
                Some(left) => left.list_breaks(false),
                None if material & BREAKS != 0 => Breaks::any(),
                None => Breaks::default(),
            };
            let sure = self.page_touched || natural.is_some_and(|left| left.boxes > 0);
            self.page_touched |= list.is_none() && breaks.is_empty() && material & BOXED != 0;
            if self.page_touched {
                self.freeze_page(sure);
            }
            // the boxes it put on its list (a here-float's `\box\@currbox`) reach the page with it:
            // no box encloses an output routine
            self.place_chars(Vec::new(), false);
            // etex.ch: the page discards go with the routine; then the
            // break's penalty, now 10000, is discarded (§ 1017).
            if let Some(n) = &mut *self.natural
                && material != 0
                && list.is_none()
            {
                n.para.items = None;
                n.wide = n.wide.max(natural.map_or(Dim::ANY, |o| o.wide.at_least_zero()));
            }
            self.set_list_slot("disc.page", Some(Default::default()));
            let main = self.natural.and_then(|n| n.para.items);
            self.save_discard(main.map(|_| crate::engine::linebreak::Kp::Penalty(INF_PENALTY)));
            // tex.web § 1026: the page builder resumes where the routine was fired, whichever way its code went;
            // paths parted inside it meet there.
            self.at_join = Some(crate::analysis::machine::JoinAt::Output);
            // the page holds it again: its length counts toward the next break
            match list {
                // § 1017: the penalty the page broke at, now 10000, stands before what waits.
                Some(list) => {
                    use crate::engine::linebreak::vlist_cat;
                    let broke = (vec![Kp::Penalty(INF_PENALTY)].into(), Default::default());
                    let list = vlist_cat(list, Some(broke));
                    self.page_resumes(vlist_cat(list, waits), span)
                }
                // Which breaks are on the list is not known, and each round of them fires the routine that leaves the
                // next: the ways through are followed once, not `\maxdeadcycles` deep.
                None if breaks.unsure() && self.fixed_engine_int("output.unsure") != Some(0) => {
                    self.breaks_cut(span);
                    self.clear_engine("output.again");
                    self.moved_onto_page();
                    if let Some(waits) = waits {
                        self.page_resumes(waits, span);
                    }
                }
                None if !breaks.is_empty() => {
                    if breaks.unsure() {
                        self.set_engine("output.unsure", Value::Int(1), true);
                        if self.fixed_engine_int("end.round") != Some(0) {
                            self.set_engine("end.unsure", Value::Int(1), true);
                        }
                    }
                    if let Some((items, _)) = waits {
                        breaks.append(&Breaks::of_list(&items), None);
                        self.set_list_slot("output.back", Some(Default::default()));
                    }
                    let again = self.fixed_engine_int("output.again").unwrap_or(0);
                    self.set_engine("output.again", Value::Int(again + 1), true);
                    self.moved_onto_page();
                    self.replay_forced(&breaks, false);
                }
                None => {
                    self.clear_engine("output.again");
                    if material != 0 {
                        let along = natural.map_or(Dim::ANY, |o| o.along);
                        self.set_page_length(self.page_length().extended_by(along));
                    }
                    if let Some(waits) = waits {
                        self.page_resumes(waits, span);
                    }
                }
            }
            return;
        }
        let kind = match nest.code {
            Some(group::HBOX | group::ADJUSTED_HBOX) => BoxState::HBox,
            Some(group::VBOX | group::VTOP | group::VCENTER) => BoxState::VBox,
            _ => BoxState::Unknown,
        };
        // tex.web §§ 649, 668: the box's size is its list's natural size, or its `to` size in its own direction.
        let mut n = natural.unwrap_or_else(Natural::any);
        let dims = match kind {
            BoxState::Unknown => [Dim::ANY; 3],
            // tex.web § 649: `hpack` starts height and depth at zero.
            BoxState::HBox => [nest.to.size(n.along), n.height.max(Dim::exact(0)), n.depth.max(Dim::exact(0))],
            _ => {
                // tex.web § 668: `vpackage` moves the depth past
                // `\boxmaxdepth` into the height.
                let inner = self.scratch.max_depth.take();
                let limit = if n.capped { inner.unwrap_or(Dim::ANY) } else { self.dimen_parameter("boxmaxdepth") };
                let (along, depth) = if n.depth.hi <= limit.lo {
                    (n.along, n.depth)
                } else if n.depth.lo >= limit.hi {
                    (n.along.extended_by(n.depth).reduced_by(limit), limit)
                } else {
                    (n.along.extended_by(n.depth).reduced_by(limit).join(n.along), n.depth.join(limit))
                };
                let n = Natural { along, depth, undo: [None; TAIL], ..n };
                let height = nest.to.size(n.along);
                // tex.web § 1087: a `\vtop` takes its height from its first box; the rest of the packed box is its depth.
                if nest.code == Some(group::VTOP) {
                    let first = n.first.value();
                    [n.wide, first, height.extended_by(n.depth).reduced_by(first)]
                } else if nest.code == Some(group::VCENTER) {
                    // tex.web § 736: centred on the axis of the size of the list around it.
                    let axis = self.axis_height(nest.natural.map_or(0, |n| n.style >> 1));
                    let total = height.extended_by(n.depth);
                    let h = match (axis, total.known()) {
                        // `half` (§ 100) rounds an odd total up.
                        (Some(a), Some(t)) => Dim::exact(a + if t % 2 != 0 { (t + 1) / 2 } else { t / 2 }),
                        _ => Dim::ANY,
                    };
                    [n.wide.at_least_zero(), h, total.reduced_by(h)]
                } else {
                    // tex.web § 668: `vpack` starts the width at zero.
                    [n.wide.at_least_zero(), height, n.depth]
                }
            }
        };
        // tex.web §§ 658, 673: a list packed to its natural size is not bad.
        let natural_size = match nest.to {
            Packing::Natural => true,
            Packing::Spread(by) => by == Dim::exact(0),
            Packing::To(to) => kind == BoxState::HBox && to.known().is_some() && to == n.along,
        };
        if kind != BoxState::Unknown || nest.code == Some(group::ALIGN) {
            let badness = match natural_size {
                true => Some(0),
                false if kind == BoxState::HBox => self.hpack_badness(&n, nest.to.size(n.along)),
                false => None,
            };
            self.set_badness(badness);
        }
        if kind == BoxState::HBox && !natural_size {
            let to = nest.to.size(n.along).known();
            let over = to.zip(self.hpack_excess(&n, nest.to.size(n.along)));
            let rule = self.overfull_rule(over.map(|o| o.1));
            if rule != Dim::exact(0) {
                n.along = n.along.extended_by(rule);
                match rule.known() {
                    Some(w) => {
                        n.pushed(Last::Node(RULE));
                        self.kp_push(&mut n.para.items, crate::engine::linebreak::Kp::boxed(w, 0, 0));
                    }
                    None => {
                        n.perhaps(Last::Node(RULE));
                        n.para.items = None;
                    }
                }
            }
            let over = over.and_then(|(to, e)| Some((self.reported(e)?, e, to)));
            self.note_overfull(Wide::Box, over.filter(|o| o.0).map(|(_, e, to)| (1, e, to)), over.is_some());
        }
        let now = self.out.facts.text.at.len() as u32;
        let inside = self.carries(nest.list);
        if self.command_text.is_some() {
            self.command_box(&nest, now, kind == BoxState::VBox, dims, nest.placed && nest.target.is_none());
        }
        if let Some((register, global, within)) = nest.target {
            let ranges = self.gather_chars(&nest, now);
            crate::analysis::observe::boxed(self, register, nest.literals, &ranges);
            self.set_aside(nest.from, now);
            self.set_box_chars(register, ranges, global);
            self.box_stage_open(register);
            self.set_box(register, kind, global, within);
            if kind != BoxState::Unknown {
                self.set_box_dims(register, dims);
            }
            if let Some(writes) = self.box_writes(nest.writes) {
                self.set_box_slot(register, "wr", writes);
            }
            // A vbox with no forced break, where `\vsplit` stops (§ 970).
            if matches!(nest.code, Some(group::VBOX | group::VTOP)) && material & BREAKS == 0 {
                self.set_box_calm(register);
            }
            if kind == BoxState::VBox {
                self.set_box_breaks(register, &n.list_breaks(false));
            }
            self.set_box_shrinks(register, n.shrinks);
            // What `\vsplit` splits (§ 977): the recorded list, where it
            // sums to the list's natural size.
            if kind == BoxState::VBox
                && let Some(id) = n.para.items
                && let [_, x, d] = crate::engine::linebreak::vpack(&self.kp_list(id), crate::engine::value::MAX_DIMEN)
                && [n.along, n.depth].map(|v| v.known()) == [Some(x), Some(d)]
            {
                let v = crate::engine::linebreak::list_value(Some(self.vlist_of(id)));
                self.set_box_slot(register, "vl", v);
            }
            // What `\unhbox` puts back (§ 1110): the recorded list, where it sums to the natural width.
            if kind == BoxState::HBox
                && let Some(id) = n.para.items
                && n.along.known() == Some(self.kp_list(id).iter().map(|k| k.width()).sum())
            {
                let v = crate::engine::linebreak::list_value(Some(self.vlist_of(id)));
                self.set_box_slot(register, "vl", v);
            }
            if kind == BoxState::VBox {
                self.set_box_held(register, [n.held, n.boxes]);
            }
            // A naturally packed vbox of one line or nothing: what
            // `\vsplit` and `\unvbox` find in it.
            if nest.code == Some(group::VBOX) && nest.to == Packing::Natural && !n.capped {
                match (n.tail[0], n.line) {
                    (Last::Empty, _) => self.set_box_line(register, None),
                    (Last::Box, Some(line)) => self.set_box_line(register, Some(line)),
                    _ => {}
                }
            }
            // What `\unvbox` of it adds (§ 1110): its list's first height and natural size, however packed.
            // `\unhbox` adds the sum along its list.
            if kind == BoxState::VBox {
                self.set_box_natural(register, n.first.value(), [n.along, n.depth]);
            } else if kind == BoxState::HBox {
                self.set_box_first(register, n.along);
            }
            // An hbox of boxes and rules alone: its natural width (§ 649), set as `first` above.
            if kind == BoxState::HBox && nest.to == Packing::Natural && n.rigid() {
                self.set_box_slot(register, "solid", Value::Int(i64::from(n.solid)));
            }
            // What `\unskip` after `\unhbox` of it, or `\lastskip` after `\unvbox`, sees (§§ 1105, 1110).
            if matches!(kind, BoxState::HBox | BoxState::VBox) {
                self.note_box_direction(register, nest.direction);
                self.set_box_last(register, n.tail[0]);
                self.set_box_under(register, n.tail);
                // A row it still is: `\unhbox` gives back its cells.
                if let (BoxState::HBox, Some(row)) = (kind, n.as_row()) {
                    self.set_box_slot(register, "row", row.value());
                }
                if let Some(ligature) = n.ligature {
                    self.set_box_slot(register, "lig", Value::Int(ligature.into()));
                }
            }
            self.box_commit();
        } else if nest.placed {
            let own = self.gather_chars(&nest, now);
            if crate::analysis::observe::drawing(self) {
                crate::analysis::observe::placed(self, nest.literals, &own, nest.shift);
            }
            self.place_chars(own, inside);
            let dims = if self.may_be_turned() { self.dims_here(dims, nest.direction) } else { dims };
            let dims = self.shifted(dims, nest.shift);
            self.note_content(&Item::Box(dims));
            self.append_item(Item::Box(dims));
            self.box_tail(kind);
            if nest.code == Some(group::ADJUSTED_HBOX)
                && n.para.moved.is_some()
                && let Some(outer) = &mut *self.natural
            {
                outer.tail[0] = outer.tail[0].followed_by(n.para.moved);
            }
            if nest.code == Some(group::ADJUSTED_HBOX) {
                self.take_shrinks(n.shrinks[0]);
            }
            // § 1076: `\vadjust` material in it follows it on the list.
            if nest.code == Some(group::ADJUSTED_HBOX) && n.para.lost && self.list_kind() != Some(true) {
                self.append_item(Item::Unknown);
            }
            // § 655: marks, inserts and adjusts in it follow it, unrecorded.
            // A recorded list without them moves nothing.
            if nest.code == Some(group::ADJUSTED_HBOX)
                && n.para.items.is_none_or(|id| self.kp_list(id).iter().any(|k| k.moves_out()))
            {
                self.record_item(None);
            }
            let adjusted = if nest.code == Some(group::ADJUSTED_HBOX) { n.forced } else { Breaks::default() };
            if self.mode == Modes::VERTICAL && !adjusted.is_empty() {
                self.replay_forced(&adjusted, false);
            } else if let Some(n) = &mut *self.natural {
                n.breaks_follow(&adjusted);
            }
            // § 1076: a box on the main vertical list builds the page.
            if self.mode == Modes::VERTICAL {
                self.build_page(span);
            }
        } else if nest.code == Some(group::INSERT) {
            // the text after an insert stands apart from the insert's, as after a box
            crate::analysis::observe::box_break(self);
            if nest.part != 1 {
                let now = self.out.facts.text.at.len() as u32;
                self.out.facts.text.inserts.push((nest.from, now));
            }
            // An ins or adjust node: no size, the list's tail. To the line breaker a whatsit is an item
            // before glue (§§ 147, 866).
            self.append_item(Item::Node(if nest.part == 1 { ADJUST } else { INS }));
            if nest.part == 1 {
                self.record_adjust(natural);
            }
            match nest.part {
                1 => self.moves_out(natural.map_or(Last::UNKNOWN, |m| m.tail[0].behind_line())),
                _ => self.insert_ends(natural),
            }
            // tex.web § 889: `\vadjust` material follows the line, as wide
            // as it is (§ 668).
            if nest.part == 1
                && let Some(n) = &mut *self.natural
            {
                n.wide = n.wide.max(natural.map_or(Dim::ANY, |m| m.wide.at_least_zero()));
                n.shrinks[0] = n.shrinks[0].and(natural.map_or(Shrinks::default(), |m| m.shrinks[0]));
                // § 889: after its line, with no interline glue, the line's depth is kept for the next; the
                // paragraph grows by the material's size, and its depth may be the list's.
                if self.mode == Modes::HORIZONTAL {
                    match natural {
                        Some(m) => {
                            let size = m.along.extended_by(m.depth.at_least_zero());
                            n.para.along = n.para.along.extended_by(size);
                            n.para.depth = n.para.depth.join(m.depth.at_least_zero());
                        }
                        None => n.para.lost = true,
                    }
                }
                // Its forced breaks go where it goes: behind the line (§ 889), row (§ 796) or box (§ 655). In any
                // other box it stays.
                let moves = self.mode == Modes::HORIZONTAL
                    || match self.env.list_code() {
                        Some(group::ADJUSTED_HBOX) => true,
                        Some(group::ALIGN) => self.tpl_int("incell") == 1,
                        _ => false,
                    };
                if let (true, Some(m), Some(n)) = (moves, natural, &mut *self.natural) {
                    let line = n.forced.is_empty() && self.list == Modes::INTERNAL_VERTICAL;
                    n.forced.append(&m.list_breaks(!n.forced.is_empty()), Some(line));
                }
            }
        } else if nest.code == Some(group::MATH_SHIFT) {
            match nest.part {
                // § 1200: the display, and the lines before it, go onto the list around the paragraph.
                DISPLAY => {
                    self.touch_page(true);
                    if self.mode == Modes::HORIZONTAL && self.list == Modes::VERTICAL {
                        self.freeze_page(true);
                    }
                }
                EQNO | LEQNO => {
                    let size = self.formula_box(natural);
                    if let Some(n) = &mut *self.natural {
                        n.eqno = Some((nest.part == LEQNO, size));
                    }
                }
                _ => self.close_math(natural),
            }
        } else if nest.code == Some(group::DISC) {
            // tex.web §§ 651, 1119-1120: `hpack` skips the break texts; the text without a break follows the node
            // in the list. Its items are characters, boxes, rules and kerns (§ 1121).
            // The line breaker sees the node with its texts' sizes, `None` for an empty one (§ 869), and the
            // replacement as one box after it: the pre-break text records the node, the post-break text completes it.
            if nest.part < 3
                && let Some(mut n) = *self.natural
            {
                use crate::engine::linebreak::Kp;
                let size = natural.and_then(|m| {
                    let dims = (m.along.known()?, m.height.at_least_zero().known()?, m.depth.at_least_zero().known()?);
                    Some((m.tail[0] != Last::Empty).then_some(dims))
                });
                match (size, self.kp_last(n.para.items)) {
                    (Some(pre), _) if nest.part == 1 => self.kp_push(&mut n.para.items, Kp::Disc(pre, 1, None)),
                    (Some(post), Some((Kp::Disc(pre, 1, None), prev))) => {
                        n.para.items = Some(prev);
                        self.kp_push(&mut n.para.items, Kp::Disc(pre, 1, post));
                    }
                    _ => n.para.items = None,
                }
                *self.natural = Some(n);
            }
            if nest.part == 3 {
                match (natural, *self.natural) {
                    // § 1120: the replacement text is flushed.
                    (Some(inner), _)
                        if !nest.mode.is_empty()
                            && nest.mode.within(Modes::ANY_MATH)
                            && !matches!(inner.tail[0], Last::Empty | Last::Unknown(_)) =>
                    {
                        self.mode_error(span, "Illegal math \\discretionary".into());
                    }
                    (Some(inner), Some(outer)) => {
                        // LuaTeX kerns the replacement with the word around it as it packs the line.
                        let loose = self.out.plugins.engine.has_luatex() && inner.tail[0] != Last::Empty;
                        let along = if loose { Dim::ANY } else { inner.along };
                        let dims = [along, inner.height.max(Dim::exact(0)), inner.depth.max(Dim::exact(0))];
                        self.append_item(Item::Box(dims));
                        if let Some(n) = &mut *self.natural {
                            (n.space_factor, n.solid) = (outer.space_factor, outer.solid);
                            // §§ 1120-1121: the replacement's items follow the node in the list.
                            match inner.tail[0] {
                                Last::Empty => n.tail = outer.tail,
                                last => (n.tail[0], n.ligature) = (last, inner.ligature),
                            }
                        }
                    }
                    _ => *self.natural = None,
                }
            }
        } else if nest.code == Some(group::MATH_CHOICE) {
            self.choice_closed(&nest, natural);
            // tex.web § 1174: the choice node is the tail of the list
            // around it.
            if nest.part & 15 == 4
                && let Some(n) = &mut *self.natural
            {
                n.pushed(Last::Other);
            }
        } else if nest.align.is_some() {
            // §§ 800-812: the finished rows go onto the enclosing list, their
            // text with them.
            // What a row or `\noalign` put on the alignment's list is on the one around it, forced breaks too.
            *self.material |= material;
            if nest.code == Some(group::ALIGN) {
                self.place_chars(vec![(nest.from, now)], inside);
                self.rows_appended(material & BOXED != 0);
                self.shrinks_reach_page();
                if nest.mode.meets(Modes::ANY_VERTICAL) {
                    self.block_ended();
                }
                if nest.align.is_some_and(|a| a.vertical) {
                    *self.natural = None;
                }
            }
            // The rows, or the `\noalign` material, went onto the alignment's vertical list.
            if nest.code == Some(group::NO_ALIGN)
                && let Some(mut rows) = self.halign()
            {
                rows.natural = natural;
                self.env.set_nest(rows);
                self.template_row_start();
            }
        } else if nest.part == SHIPPED {
            // its text and the boxes used in it reach the page
            let own = self.gather_chars(&nest, now);
            self.place_chars(own, false);
            self.ship_mag(kind != BoxState::Unknown);
            self.ship_pending();
            if kind == BoxState::Unknown {
                *self.natural = None;
            }
        } else if nest.part == LEADERS {
            // tex.web § 1078: the box goes on no list. It is how the glue after it looks, not text of the line:
            // the leaders mark stands for all of it, the last glyph too.
            // What was set in it is lost also where the line itself is uncertain (a contents line read back):
            // no register or list holds it on any path. Boxes made before it opened may be used again.
            let from = nest.from;
            let own = self.gather_chars(&nest, now).into_iter().filter(|r| r.0 >= from).collect();
            self.set_aside(from, now);
            self.lose_chars(own);
            self.leader_glue(dims.map(Some));
        } else if kind == BoxState::Unknown {
            *self.natural = None;
        }
        match nest.code {
            Some(group::DISC) if nest.part < 3 => {
                self.open_list(Some(group::DISC), Modes::RESTRICTED_HORIZONTAL, nest.part + 1, span);
            }
            Some(group::MATH_CHOICE) if nest.part & 15 < 4 => self.open_choice(nest.part + 1, span),
            _ => {}
        }
    }

    /// The `k`-th list of a `\mathchoice` (low four bits of `part`; the high ones the list the style picks,
    /// or 0). The picked one goes on from the list around it, taking the choice's place (tex.web § 731).
    pub(super) fn open_choice(&mut self, part: u8, span: Span) {
        let outer = *self.natural;
        self.open_list(Some(group::MATH_CHOICE), Modes::MATH, part, span);
        if part >> 4 == part & 15
            && let Some(mut n) = outer
        {
            // Its list starts empty (tex.web § 1174).
            n.emptied();
            *self.natural = Some(n);
        }
    }

    /// A `\mathchoice` list ended: the picked one is the list around it
    /// from here on; the others are dropped.
    pub(super) fn choice_closed(&mut self, nest: &Nest, inner: Option<Natural>) {
        match nest.part >> 4 {
            0 => *self.natural = None,
            chosen if chosen == nest.part & 15 => *self.natural = inner,
            // § 731: nor is its text set
            chosen if chosen != 0 => {
                let now = self.out.facts.text.at.len() as u32;
                let ranges = self.gather_chars(nest, now);
                self.set_aside(nest.from, now);
                self.drop_chars(ranges);
                return;
            }
            _ => {}
        }
        // the boxes the list keeps go on with the list around it
        let carried = self.carried_chars.split_off((nest.carried as usize).min(self.carried_chars.len()));
        let inside = self.carries(nest.list);
        self.place_chars(carried, inside);
    }

    /// Whether a box ended on a list of kind `list` travels with an enclosing box: in an internal
    /// list, or in a `\mathchoice` list the style may drop (tex.web § 731). A formula goes where the list around it goes.
    fn carries(&self, list: Modes) -> bool {
        let nests = || self.env.nests().rev().flatten();
        let formula = |l: &Modes| l.within(Modes::ANY_MATH);
        let list = if formula(&list) { nests().map(|n| n.list).find(|l| !formula(l)).unwrap_or(list) } else { list };
        list.within(Modes::INTERNAL_VERTICAL.union(Modes::RESTRICTED_HORIZONTAL))
            || nests().next().is_some_and(|n| n.code == Some(group::MATH_CHOICE))
    }

    /// A math shift character (tex.web §§ 1137-1138, 1193-1194).
    pub(crate) fn math_shift_token(&mut self, token: Token) {
        self.math_shift(token, None)
    }

    /// `kind`: what a LuaTeX `\Ustart…` or `\Ustop…` says, which needs no second `$`.
    pub(crate) fn math_shift(&mut self, token: Token, kind: Option<bool>) {
        let span = token.span;
        if self.mode.within(Modes::ANY_MATH) {
            self.fix_script_space();
        }
        if let Some(GroupKind::Math { display }) = self.env.group_kind() {
            // tex.web § 1194: the `$` that ends an `\eqno` ends the display too, and needs its second `$`.
            // § 1197 reads it with expansion, before `unsave`.
            let eqno = self.env.nest().is_some_and(|n| matches!(n.part, EQNO | LEQNO));
            if (display || eqno)
                && kind.is_none()
                && let Some(next) = self.next_x_token()
                && self.category_of(next) != Some(Catcode::Math)
            {
                self.unread(next);
                if !self.is_unknown(next) {
                    self.diagnose(
                        Severity::Warning,
                        "display-half-closed",
                        span,
                        "Display math should end with $$".into(),
                    );
                }
            }
            if !display {
                // § 1196: the formula is set before `unsave`, with its own group's values.
                *self.natural = self.formula_ends(*self.natural);
                let odd = ["binoppenalty", "relpenalty"].iter().any(|p| self.int_parameter(p).is_none_or(|p| p < 0));
                self.scratch.formula_end = Some((self.dimen_parameter("mathsurround"), odd));
                self.close_group(GroupKind::Math { display: false }, token);
                self.scratch.formula_end = None;
            }
            if (display || eqno)
                && let Some(GroupKind::Math { display: true }) = self.env.group_kind()
            {
                self.finish_display();
                self.close_group(GroupKind::Math { display: true }, token);
            }
            // tex.web § 1199: a display may be packed to fit the line;
            // § 1200 `resume_after_display` scans an optional space.
            if display || eqno {
                self.set_badness(None);
                let language = self.hyph_state();
                if let Some(n) = self.natural.as_mut() {
                    n.para.language = language;
                }
                self.scan_optional_x_space();
            }
            return;
        }
        // tex.web § 1193: a `$` that meets another group in math is `off_save`.
        if self.mode.within(Modes::ANY_MATH) {
            // The next list of a `\mathchoice` opens where the one before it closes (§ 1174).
            let at =
                |m: &Self| (m.env.depth(), m.env.nest().filter(|n| n.code == Some(group::MATH_CHOICE)).map(|n| n.part));
            let open = at(self);
            self.close_group(GroupKind::Math { display: self.mode == Modes::DISPLAY_MATH }, token);
            // A join lost the formula's group: this `$` closed nothing, and the
            // `\\par` waiting behind it would ask for it forever.
            if at(self) == open && self.mode.within(Modes::ANY_MATH) {
                self.mode = Modes::HORIZONTAL;
            }
            return;
        }
        if self.horizontal_material(token) {
            return;
        }
        *self.material |= MATERIAL | BOXED;
        self.end_word();
        // tex.web § 1138: `$$` is display math only in unrestricted horizontal mode.
        let display = kind.unwrap_or_else(|| self.mode.meets(Modes::HORIZONTAL) && self.take_math_shift());
        // The lines before a display are packed: `\badness` is theirs (§ 1145, as at `\par`).
        if display {
            self.set_badness(None);
        }
        // Inline math keeps the list around it, for its size to be added; a display the
        // paragraph's lines before it.
        let outer = if self.list_kind() != Some(true) {
            None
        } else if display {
            self.natural.map(|n| self.display_begins(n))
        } else {
            *self.natural
        };
        *self.natural = None;
        self.open_group(GroupKind::Math { display }, span);
        let part = if display { DISPLAY } else { 0 };
        self.env.set_nest(Nest { natural: outer, from: 0, ..self.nest_here(Some(group::MATH_SHIFT), true, part) });
        self.formula_opens();
        self.set_noad(BARE);
        let inner = if display { Modes::DISPLAY_MATH } else { Modes::MATH };
        self.mode = inner;
        self.list = inner;
        // tex.web § 1139 `push_math`: `\fam` is -1 in the new math list.
        let fam = self.intern("fam");
        self.env.set_value(fam, Value::Int(-1), false);
        // The math list's size, while it holds only plain characters. It starts empty (tex.web § 1139 `push_math`).
        *self.natural = outer.map(|_| Natural {
            tail: [Last::Empty; TAIL],
            display,
            math_seg: (!display).then_some(crate::engine::mode::MathSeg::default()),
            para: Para { items: (!display).then_some(0), ..Para::default() },
            ..Natural::default()
        });
        if display {
            // tex.web §§ 1146-1149: the last line's width is not followed; the line's width and
            // indent are those of every line where they are alike.
            let [z, reach] = self.line_shape();
            let s = if z.is_any() || reach.is_any() { Dim::ANY } else { reach.reduced_by(z) };
            for (name, v) in [("predisplaysize", Dim::ANY), ("displaywidth", z), ("displayindent", s)] {
                let sym = self.intern(name);
                self.env.set_value(sym, v.value(), false);
            }
        }
        self.insert_every(if display { "everydisplay" } else { "everymath" }, span);
    }

    /// A command the mode governs (tex.web § 1045). tex.web § 1048 `report_illegal_case`: whether `by`, read as
    /// `token`, is dropped or read again here, where only the `legal` modes allow it.
    pub(crate) fn illegal_case(&mut self, token: Token, by: Sym, legal: Modes) -> bool {
        if !self.mode.is_empty() && !self.mode.meets(legal) {
            self.you_cant(by, token.span);
            return true;
        }
        self.mode != self.mode.and(legal) && self.split_mode(token, self.mode.and(legal))
    }

    /// tex.web § 1049 `you_cant`.
    pub(crate) fn you_cant(&mut self, by: Sym, span: Span) {
        let (name, mode) = (self.name(self.env.identity(by)), self.mode.names().join(" or "));
        self.mode_error(span, format!("You can't use `\\{name}' in {mode} mode"));
    }

    /// An error of a command where it stands.
    pub(crate) fn mode_error(&mut self, span: Span, message: String) {
        self.diagnose(Severity::Warning, "illegal-in-mode", span, message);
    }

    pub(crate) fn mode_command(&mut self, cmd: ModeCmd, by: Sym, span: Span) {
        let token = Token::new(Tok::Cs(by), span);
        match cmd {
            ModeCmd::Par => {
                self.note_paragraph_end(span);
                self.par()
            }
            ModeCmd::StartPar { .. } | ModeCmd::QuitVMode => {
                // tex.web § 1093: `\indent` in horizontal mode appends an
                // empty box `\parindent` wide.
                if matches!(cmd, ModeCmd::StartPar { indent: true }) && self.mode.meets(Modes::ANY_HORIZONTAL) {
                    let indent = self.dimen_parameter("parindent");
                    self.append_item(Item::Box([indent, Dim::exact(0), Dim::exact(0)]));
                }
                let vertical = self.mode.and(Modes::ANY_VERTICAL);
                if vertical.is_empty() {
                    return;
                }
                if vertical != self.mode
                    && self.every("everypar").is_none_or(|t| !t.is_empty())
                    && self.split_mode(token, vertical)
                {
                    return;
                }
                self.new_graf(span, matches!(cmd, ModeCmd::StartPar { indent: true }));
            }
            // ltx `run_relax`: in math a boundary is nothing, its number is read on.
            ModeCmd::Horizontal(Material::Boundary { .. }) if self.mode.within(Modes::ANY_MATH) => {}
            ModeCmd::Horizontal(Material::Boundary { .. })
                if self.mode.meets(Modes::ANY_MATH) && self.split_mode(token, Modes::ANY_MATH) => {}
            ModeCmd::Horizontal(material) => {
                if !self.horizontal_material(token) && !(material == Material::LR && self.lr_disabled(by, span)) {
                    self.scan_material(material, span);
                }
            }
            ModeCmd::Vertical(Material::Align) => {
                if !self.vertical_material(token) {
                    self.begin_align(span, false);
                }
            }
            ModeCmd::Vertical(material) => {
                if !self.vertical_material(token) {
                    self.scan_material(material, span);
                }
            }
            ModeCmd::Box(kind) => self.begin_box(kind, BoxContext::Direct, span),
            ModeCmd::Shift { .. } => {
                // tex.web § 1073: `\raise` and `\moveleft` shift the other
                // way round from `\lower` and `\moveright`.
                let back = {
                    let name = self.name(self.env.identity(by));
                    name == "raise" || name == "moveleft"
                };
                let amount = self.scan_dimen().map_or(Dim::ANY, Dim::exact);
                let shift = if back { Dim::exact(0).reduced_by(amount) } else { amount };
                self.scan_box(BoxContext::Shift(shift), span);
            }
            ModeCmd::Leaders => {
                if self.mode.meets(Modes::ANY_HORIZONTAL) {
                    crate::analysis::observe::align(self, crate::analysis::facts::Align::Leaders);
                }
                self.scan_box(BoxContext::Leaders, span)
            }
            // maincontrol.c `append_local_box`: each line of a paragraph gets the box, so its
            // height is not followed.
            ModeCmd::LocalBox => {
                self.set_engine("localbox", Value::Int(1), false);
                self.open_list(None, Modes::RESTRICTED_HORIZONTAL, 0, span);
            }
            ModeCmd::ShipOut => {
                crate::analysis::observe::page(self, span);
                self.scan_box(BoxContext::Ship, span)
            }
            // tex.web § 1099 `begin_insert_or_adjust`.
            ModeCmd::Insert { vadjust } => {
                if !vadjust {
                    let class = self.scan_named(Names::Insert, span);
                    if class == Some(OUTPUT_BOX) {
                        // tex.web § 1099
                        self.diagnose(Severity::Warning, "bad-register-code", span, "You can't \\insert255".into());
                    }
                    self.insert_begins(class);
                }
                // `\vadjust` follows the line (tex.web § 889); out of a box or
                // cell it makes the outer list's size unknown (§§ 796, 1076).
                if vadjust
                    && self.mode != Modes::HORIZONTAL
                    && let Some(n) = &mut *self.natural
                {
                    n.para.lost = true;
                }
                self.open_list(Some(group::INSERT), Modes::INTERNAL_VERTICAL, u8::from(vadjust), span);
                self.normal_paragraph(true);
            }
            // tex.web § 785: the material goes into the alignment's own list, which satex does not tell from its cells.
            ModeCmd::NoAlign if self.between_rows() => {
                // tex.web § 785: no list of its own, the material goes
                // between the rows.
                let rows = self.halign().and_then(|n| n.natural);
                // the material goes where the rows go: a `\valign`'s between its columns
                let modes = self.halign().map_or(ALIGN_MODES, |n| Self::rows(&n));
                self.open_list(Some(group::NO_ALIGN), modes, 0, span);
                let mut nest = self.env.nest().expect("the group is open");
                nest.align = Some(Align::default());
                self.env.set_nest(nest);
                *self.natural = rows;
                let sym = self.intern("prevdepth");
                let depth = match rows.map(|n| n.prev_depth) {
                    Some(None) => Value::Dimen(crate::engine::builtins::IGNORE_DEPTH),
                    Some(Some(d)) => d.known().map_or(Value::Unknown, Value::Dimen),
                    None => Value::Unknown,
                };
                self.env.set_value(sym, depth, false);
                self.normal_paragraph(false);
            }
            // tex.web §§ 1126, 1129: anywhere but `align_peek` it is "Misplaced \noalign", ignored.
            ModeCmd::NoAlign if !self.may_peek() => {
                self.misplaced(token);
            }
            // Joined paths, no known mode or a `\valign`: between rows or not.
            ModeCmd::NoAlign => {
                let modes = Modes::INTERNAL_VERTICAL.union(Modes::RESTRICTED_HORIZONTAL);
                self.open_list(Some(group::NO_ALIGN), modes, 0, span);
                self.normal_paragraph(false);
            }
            // tex.web § 1172 `append_choices`.
            ModeCmd::MathChoice => {
                if self.mode.meets(Modes::ANY_MATH) {
                    // In inline math the style here picks the list (tex.web
                    // § 731): the text, script or scriptscript one.
                    let chosen =
                        match (self.mode, *self.natural) {
                            (m, Some(n))
                                if m.within(Modes::ANY_MATH) && n.script.is_none() && n.math_pending.is_none() =>
                            {
                                if n.display { 1 } else { 2 + (n.style >> 1) }
                            }
                            _ => 0,
                        };
                    self.open_choice(1 | chosen << 4, span);
                }
            }
            // tex.web § 1171: a style node; the atoms after it are set in that style (§ 763), and the character
            // before it keeps its italic correction (§ 755).
            ModeCmd::MathStyle(code) => {
                if !self.mode.meets(Modes::ANY_MATH) {
                    return;
                }
                match *self.natural {
                    Some(mut n)
                        if self.mode.within(Modes::ANY_MATH) && n.script.is_none() && n.math_pending.is_none() =>
                    {
                        let italic = self.prev_italic(n.math_prev);
                        n.along = n.along.extended_by(italic);
                        (n.math_prev, n.math_box, n.scripted) = (None, None, None);
                        // `\displaystyle` is text size (§ 703); `display` marks its own steps.
                        (n.style, n.display) = if code >= 2 { (code - 2, false) } else { (code, true) };
                        // a fraction does not replay the list in its own style
                        n.atoms.len = u8::MAX;
                        n.pushed(Last::Node(NOAD));
                        *self.natural = Some(n);
                    }
                    _ => *self.natural = None,
                }
            }
            // tex.web § 1142 `start_eq_no`: only in display math.
            ModeCmd::EqNo => {
                if self.mode == Modes::DISPLAY_MATH
                    && matches!(self.env.group_kind(), Some(GroupKind::Math { display: true }))
                {
                    let left = self.name(self.env.identity(by)) == "leqno";
                    crate::analysis::observe::align(self, crate::analysis::facts::Align::EqNo(left));
                    self.open_group(GroupKind::Math { display: false }, span);
                    let part = if left { LEQNO } else { EQNO };
                    self.env.set_nest(Nest { from: 0, ..self.nest_here(Some(group::MATH_SHIFT), true, part) });
                    self.formula_opens();
                    self.set_noad(BARE);
                    // its own formula, in text style (tex.web § 1194)
                    *self.natural = self.natural.map(|_| Natural { tail: [Last::Empty; TAIL], ..Natural::default() });
                    self.record_item(None);
                    self.mode = Modes::MATH;
                    self.list = Modes::MATH;
                    let fam = self.intern("fam");
                    self.env.set_value(fam, Value::Int(-1), false);
                    self.insert_every("everymath", span);
                }
            }
            // tex.web §§ 1191-1192, etex.ch `\middle`: the delimiter, then `unsave` of the math left group and
            // `push_math` of a new one. Another group is `off_save`, read again after its closer; a math shift
            // group makes it "Extra \right".
            ModeCmd::LeftRight { opens, closes, options } => {
                let kind = self.env.group_kind();
                if closes && matches!(kind, Some(GroupKind::Simple | GroupKind::SemiSimple)) {
                    return self.close_group(GroupKind::MathLeft, token);
                }
                // an opening, closing or (`\middle`) ordinary atom of the delimiter's small variant
                let class = match (opens, closes) {
                    (true, false) => 4,
                    (false, true) => 5,
                    _ => 0,
                };
                let resized = options && self.scan_delimiter_options();
                let code = self.scan_delimiter().filter(|_| !resized);
                let math = self.mode.within(Modes::ANY_MATH);
                if let Some(small) = code.map(|c| c >> 12 & 0xfff).filter(|&s| s > 0)
                    && math
                {
                    self.note_math(class << 12 | small, span);
                }
                let code = code.and_then(|c| u32::try_from(c).ok()).unwrap_or(UNKNOWN_CODE);
                match kind {
                    Some(GroupKind::MathLeft) if closes => {
                        let outer = self.env.nest().and_then(|n| n.natural);
                        let list = match (*self.natural, outer, opens) {
                            (Some(inner), Some(outer), false) => self.left_right(inner, outer, code),
                            _ => None,
                        };
                        self.close_group(GroupKind::MathLeft, token);
                        *self.natural = list;
                    }
                    _ if closes => {
                        if matches!(kind, Some(GroupKind::Math { .. })) {
                            let msg = format!("Extra \\{}", self.name(self.env.identity(by)));
                            self.diagnose(Severity::Warning, "mismatched-group", span, msg);
                        }
                        if math {
                            *self.natural = None;
                        }
                        return;
                    }
                    _ => {}
                }
                if opens && math {
                    // § 1191: the list up to `\right` becomes one inner atom; it starts after an
                    // opening one, its left delimiter's (§ 762).
                    let inner = self.natural.filter(|n| n.script.is_none() && n.math_pending.is_none()).map(|mut n| {
                        let italic = self.prev_italic(n.math_prev);
                        let space = self.begin_atom(&mut n, 7);
                        n.along = n.along.extended_by(italic).extended_by(space);
                        (n.math_prev, n.math_box, n.scripted) = (None, None, None);
                        n.pushed(Last::Node(NOAD));
                        n
                    });
                    *self.natural = inner;
                    self.open_group(GroupKind::MathLeft, span);
                    self.env.set_nest(self.nest_here(Some(group::MATH_LEFT), false, 0));
                    self.set_noad(BARE);
                    self.mode = Modes::MATH;
                    *self.natural = inner.filter(|_| !closes).map(|n| Natural {
                        along: Dim::exact(0),
                        height: Dim::exact(0),
                        depth: Dim::exact(0),
                        math_class: Some(4),
                        math_breaks: 0,
                        left: Some((code, n.style >> 1)),
                        accent: None,
                        math_seg: None,
                        ..Self::list_start(n)
                    });
                }
            }
        }
    }
}
