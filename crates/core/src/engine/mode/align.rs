//! Material scans and alignments.

use super::*;

/// A cell's `vdone` once its `v` part is read to the end, 1 while it is being read.
const V_READ: i64 = 2;

impl Machine<'_> {
    /// What a horizontal or vertical command scans once the mode is right.
    pub(super) fn scan_material(&mut self, material: Material, span: Span) {
        match material {
            Material::Char => match self.scan_named(Names::Char, span) {
                Some(code) => {
                    let c = code;
                    let set = crate::engine::tex::char_of(c);
                    let c = set.map_or(c, |set| set as i64);
                    let set = set.map(|c| Token::new(Tok::Chr(c, Catcode::Other), span));
                    if crate::engine::kanji::is_code(code) {
                        self.note_char(c as u32, span);
                        self.append_code(c as u32, true);
                    } else if !set.is_some_and(|t| self.inter_char_code(c as u32, t)) {
                        self.note_char(c as u32, span);
                        self.append_char(c as u32)
                    }
                }
                _ => self.append_item(Item::Unknown),
            },
            // xetex.web: "Cannot use \XeTeXglyph with …; not a native platform font", and the number is not read.
            Material::Glyph => match self.current_font().and_then(|font| self.font_native(font)) {
                Some(false) => {
                    let text = "Cannot use \\XeTeXglyph with a font that is no OpenType or AAT font".into();
                    self.diagnose(Severity::Warning, "illegal-in-mode", span, text);
                }
                _ => {
                    let g = self.scan_int();
                    self.append_glyph(g);
                }
            },
            // tex.web § 1110: `\unhbox` and `\unvbox` empty the register; `copy` does not.
            Material::Unpackage { take } => {
                let n = self.scan_box_number();
                let fits = match n.map(|k| self.box_state(k)) {
                    Some(BoxState::HBox) => Modes::ANY_HORIZONTAL,
                    Some(BoxState::VBox) => Modes::ANY_VERTICAL,
                    _ => self.mode,
                };
                if !self.mode.is_empty() && !self.mode.meets(fits) {
                    return self.mode_error(span, "Incompatible list can't be unboxed".into());
                }
                let mut dims = self.box_dims(n);
                let first = self.box_dim_slot(n, "first");
                // A vbox gives back its list at its natural size (§ 1110), unknown where its size is not followed.
                let natural = ["nh", "nd"].map(|which| self.box_dim_slot(n, which));
                if natural[0].is_some() || first.is_some() && n.is_some_and(|k| self.box_state(k) == BoxState::VBox) {
                    dims = [dims[0], natural[0].unwrap_or(Dim::ANY), natural[1].unwrap_or(Dim::ANY)];
                }
                let solid = match n.map(|k| self.box_fact(k, "solid")) {
                    Some(Value::Int(k)) => u8::try_from(k).ok(),
                    _ => None,
                };
                let tail = self.box_window(n);
                let last = tail[0];
                let ligature = n.and_then(|k| self.box_fact(k, "lig").as_int());
                let line = self.box_line(n);
                let calm = self.box_calm(n);
                let list = n.and_then(|k| crate::engine::linebreak::vlist(self.box_fact_slot(k, "vl")));
                let held = self.natural.map(|m| m.held.saturating_add(self.box_held(n)[0]));
                let boxes = self.box_held(n)[1];
                let row = n
                    .and_then(|k| Row::of(&self.box_fact(k, "row")))
                    .filter(|_| self.natural.is_some_and(|n| n.tail[0] == Last::Empty));
                let (forced, shrinks) = (self.box_breaks(n), self.box_shrinks(n));
                let state = self.fetch_box(n, take);
                self.unpackage_shrinks(state, shrinks, list.as_ref());
                // A vbox's forced breaks come along onto a vertical list.
                if state != BoxState::Void && !calm && self.list_kind() != Some(true) {
                    *self.material |= BREAKS;
                }
                // A void register adds nothing.
                let ranges = std::mem::take(&mut self.fetched);
                // A box known to hold no box or rule brings none along.
                if state != BoxState::Void && line != Some(None) {
                    *self.material |= BOXED;
                }
                if state != BoxState::Void {
                    self.place_chars(
                        ranges,
                        self.mode.within(Modes::INTERNAL_VERTICAL.union(Modes::RESTRICTED_HORIZONTAL)),
                    );
                }
                let empty = self.list_kind() == Some(false)
                    && self
                        .natural
                        .is_some_and(|n| n.tail[0] == Last::Empty && n.along == Dim::exact(0) && !n.first.may_be());
                if state != BoxState::Void && self.mode.meets(Modes::ANY_MATH) {
                    *self.natural = None;
                } else if self.mode == Modes::VERTICAL && !forced.is_empty() {
                    // § 1005: its breaks end pages here, from its recorded list where there is one.
                    let length = self.page_length();
                    self.moved_onto_page();
                    match list {
                        Some(list) => {
                            self.set_page_length(length);
                            self.page_resumes(list, span);
                        }
                        None => self.replay_forced(&forced, false),
                    }
                } else if self.mode == Modes::VERTICAL
                    && state == BoxState::VBox
                    && let Some(list) = list.clone()
                    && self.page_recorded()
                {
                    // Item by item, so the page keeps its record.
                    let length = self.page_length();
                    self.moved_onto_page();
                    self.set_page_length(length);
                    self.page_resumes(list, span);
                } else if let (BoxState::VBox, true, Some(line)) = (state, empty, line)
                    && dims[0] == Dim::exact(line.map_or(0, |(w, ..)| w.max(0)))
                {
                    // tex.web § 1110: the line goes onto the empty list as it is, with no interline glue; nothing for an empty box.
                    if let (Some((w, h, d, ..)), Some(n)) = (line, &mut *self.natural) {
                        n.along = h;
                        n.depth = d;
                        n.wide = n.wide.max(Dim::exact(w));
                        n.first = First::of(h);
                        n.emptied();
                        n.tail[0] = Last::Box;
                        (n.held, n.boxes) = (1, 1);
                        n.line = line;
                        *self.material = MATERIAL | BOXED;
                    }
                } else if state == BoxState::VBox && line == Some(None) && self.list_kind() != Some(true) {
                    // § 970: a split-off part ahead of the first box holds whatsits and marks, no box.
                    self.append_item(Item::Zero);
                } else if state != BoxState::Void {
                    // A list with no forced break brings none, whatever else it holds.
                    let breaks = *self.material & BREAKS;
                    let base = *self.natural;
                    let boxed = base.and_then(|n| n.boxed_since_break());
                    self.unpackage(state, dims, first, solid, list.clone());
                    if calm {
                        *self.material = *self.material & !BREAKS | breaks;
                    }
                    // § 1110: the list's tail is the box's last item.
                    if state == BoxState::VBox
                        && self.list_kind() == Some(false)
                        && !matches!(last, Last::Unknown(_))
                        && let Some(n) = &mut *self.natural
                    {
                        n.tail[0] = last;
                    }
                    let horizontal = self.list_kind() == Some(true);
                    // § 1110: an empty list leaves `tail` where it was.
                    if (state == BoxState::HBox && horizontal || state == BoxState::VBox && !horizontal)
                        && solid != Some(0)
                        && let Some(n) = &mut *self.natural
                    {
                        // A list of boxes and rules alone keeps the tail it pushed.
                        match first.zip(solid) {
                            Some(_) if state == BoxState::HBox => n.tail[0] = last,
                            _ => (n.tail, n.below, n.undo) = (tail, None, [None; TAIL]),
                        }
                        n.ligature = ligature.and_then(|l| u32::try_from(l).ok());
                    }
                    // § 1110: the box's items, not the one item it stood for.
                    if let (Some(n), Some(held)) = (&mut *self.natural, held) {
                        n.held = held;
                    }
                    if let (BoxState::VBox, false, Some(base), Some((items, _)), Some(n)) =
                        (state, horizontal, base, &list, &mut *self.natural)
                    {
                        n.unpacked(&base, items);
                    }
                    if self.mode.within(Modes::ANY_VERTICAL)
                        && let Some(n) = &mut *self.natural
                    {
                        n.boxes = base.map_or(0, |n| n.boxes).saturating_add(boxes);
                        if self.mode == Modes::VERTICAL {
                            // § 1000: its boxes start the page.
                            self.freeze_page(boxes > 0);
                        } else {
                            n.forced = base.map_or(n.forced, |n| n.forced);
                            n.forced.append(&forced, boxed);
                        }
                    }
                    // An alignment row onto an empty list: its items are the list.
                    if let (Some(row), BoxState::HBox, true, Some(n)) = (row, state, horizontal, &mut *self.natural) {
                        n.unpacked_row(row);
                    }
                }
            }
            // tex.web § 463 `scan_rule_spec`: a `\vrule` is 0.4pt wide unless said otherwise,
            // its height and depth running. An `\hrule` is 0.4pt high, nothing deep, its width running.
            Material::Rule { shown } => {
                let [width, height, depth] = self.scan_rule_spec();
                // A formula's list takes a `\vrule` as a line does (§ 1056).
                let item = match self.list_kind() {
                    Some(true) => Item::Rule { width: Some(width.unwrap_or(Some(DEFAULT_RULE))), height, depth },
                    None if self.mode.within(Modes::ANY_MATH) => {
                        Item::Rule { width: Some(width.unwrap_or(Some(DEFAULT_RULE))), height, depth }
                    }
                    // The main vertical list's too (§ 463).
                    Some(false) | None if self.mode.within(Modes::ANY_VERTICAL) => Item::Rule {
                        width,
                        height: Some(height.unwrap_or(Some(DEFAULT_RULE))),
                        depth: Some(depth.unwrap_or(Some(0))),
                    },
                    _ => Item::Unknown,
                };
                if shown {
                    crate::analysis::observe::rule(
                        self,
                        self.mode.meets(Modes::ANY_HORIZONTAL),
                        [width, height, depth],
                        span,
                    );
                    self.note_content(&item);
                }
                self.append_item(item);
            }
            Material::Glue => {
                let glue = self.scan_glue_hull(false);
                // Positive glue in a line (`\quad` after a section number) is page space, as an interword space is.
                if self.mode.meets(Modes::ANY_HORIZONTAL) && glue.width.lo > 0 {
                    self.note_text(' ', span);
                }
                if let Some(g) = glue.glue() {
                    crate::analysis::observe::glue(self, g, self.mode.meets(Modes::ANY_VERTICAL));
                }
                self.append_item(Item::Glue(Dim::range(glue.width.lo, glue.width.hi), Some(glue)));
            }
            // tex.web § 1060: `fil`, `fill`, `ss` and `fil_neg` glue.
            // `\hfi`: glue of an order satex has not
            Material::Fil(crate::engine::builtins::FI) => self.append_item(Item::Unknown),
            Material::Fil(code) => {
                use crate::engine::value::{Glue, Stretch};
                let unit = |amount: Scaled, order| Stretch { amount: amount * crate::engine::value::UNIT, order };
                let (stretch, shrink) = match code {
                    0 => (unit(1, 1), unit(0, 0)),
                    1 => (unit(1, 2), unit(0, 0)),
                    2 => (unit(1, 1), unit(1, 1)),
                    _ => (unit(-1, 1), unit(0, 0)),
                };
                let glue = Glue { width: 0, stretch, shrink };
                crate::analysis::observe::glue(self, glue, self.mode.meets(Modes::ANY_VERTICAL));
                self.append_item(Item::glue(Some(0), Some(glue)))
            }
            // It may kern with a neighbour: its place has no known size.
            Material::Ghost => {
                self.next_x_token();
                self.append_item(Item::Unknown);
            }
            Material::Break => self.append_break(span),
            Material::Waiting => {
                let rest = self.list_slot("par.back");
                self.set_list_slot("par.back", Some(Default::default()));
                match rest {
                    Some(rest) => self.page_resumes(rest, span),
                    None => self.moved_onto_page(),
                }
            }
            Material::Rows { boxed: false, .. } => {
                // The end of a routine's breaks read again.
                if !self.output_active() {
                    self.clear_engine("output.unsure");
                }
                self.append_item(Item::Mark(None))
            }
            // tex.web §§ 888, 1110: a moved list gets no interline glue and leaves `\prevdepth` as it was.
            Material::Rows { most, .. } => {
                let before = self.natural.as_mut().and_then(|n| n.prev_depth.take());
                self.append_item(Item::Box([most.map_or(Dim::ANY, |most| Dim::range(0, most)); 3]));
                if let Some(n) = &mut *self.natural {
                    n.prev_depth = before;
                    if most.is_some() {
                        n.tail[0] = Last::VBox;
                    }
                }
            }
            // LuaTeX sets ligatures and then kerns over a whole word's nodes: a boundary in it
            // stops the first, not the second.
            Material::NoBoundary | Material::Boundary { .. } if self.out.plugins.engine.has_luatex() => {
                if material == (Material::Boundary { number: true }) {
                    self.scan_int();
                }
                // The word ends without its font's right boundary, and the node stands behind its last character
                // whatever comes next.
                if let Some(n) = &mut *self.natural {
                    n.no_boundary |= n.pending.is_some();
                }
                self.end_word();
                if let Some(n) = &mut *self.natural {
                    n.pushed(Last::Node(BOUNDARY));
                }
            }
            Material::Boundary { .. } => {}
            Material::NoBoundary => {
                if let Some(n) = &mut *self.natural {
                    n.no_boundary = true;
                }
                self.end_word();
            }
            // tex.web §§ 831, 1117: a discretionary is a legal breakpoint,
            // and the last node; `\-` one with no width before a break.
            Material::Discretionary | Material::Hyphen | Material::ExHyphen => {
                if material == Material::ExHyphen {
                    let sym = self.intern("exhyphenchar");
                    match self.env.value(sym).as_int().map(u32::try_from) {
                        Some(Ok(c)) if c > 0 => {
                            self.end_word();
                            self.append_char(c);
                            self.end_word();
                        }
                        Some(_) => {}
                        None => self.append_item(Item::Unknown),
                    }
                }
                // § 1117: `\-` breaks before the font's `\hyphenchar`, nothing where the font lacks it.
                let recorded = self.natural.is_some_and(|n| n.para.items.is_some());
                let pre = if material == Material::Hyphen && recorded { self.hyphen_pre_break() } else { None };
                if let Some(mut n) = *self.natural {
                    n.para.breakpoints = n.para.breakpoints.saturating_add(1);
                    // `\discretionary`'s texts are recorded as they end (`close_list`).
                    match pre {
                        Some(pre) => self.kp_push(&mut n.para.items, crate::engine::linebreak::Kp::Disc(pre, 0, None)),
                        None if material != Material::Discretionary => n.para.items = None,
                        None => {}
                    }
                    n.pushed(Last::Node(DISC));
                    *self.natural = Some(n);
                }
                if material == Material::Discretionary {
                    self.open_list(Some(group::DISC), Modes::RESTRICTED_HORIZONTAL, 1, span);
                }
            }
            // An `\halign` begins in vertical mode, so here only a `\valign`.
            Material::Align => self.begin_align(span, true),
            // A control space sets interword glue, a space on the page.
            Material::Space => {
                self.note_text(' ', span);
                let (width, spec) = self.space_glue(true);
                self.append_item(Item::glue(width, spec));
            }
            // etex.ch: the saved items go onto the list, and are no longer saved.
            Material::Discards(split) => {
                use crate::engine::linebreak::Kp;
                let key = if split { "disc.split" } else { "disc.page" };
                let Some((items, _)) = self.list_slot(key) else { return self.append_item(Item::Unknown) };
                self.set_list_slot(key, Some(Default::default()));
                for &k in items.iter() {
                    self.append_item(match k {
                        Kp::Glue { w, st, sto, sh, sho } => {
                            let (stretch, shrink) = (
                                crate::engine::value::Stretch { amount: st, order: sto },
                                crate::engine::value::Stretch { amount: sh, order: sho },
                            );
                            Item::glue(Some(w), Some(crate::engine::value::Glue { width: w, stretch, shrink }))
                        }
                        Kp::Kern { w, .. } => Item::Kern(Some(w)),
                        Kp::Penalty(p) => Item::Penalty(Some(p)),
                        _ => Item::Unknown,
                    });
                }
            }
            // etex.ch: `new_math(0, cur_chr)` where TeX--XeT is on (state
            // above zero); in math it is "Missing $" (tex.web § 1046).
            Material::LR => {
                let on = self.mode.within(Modes::ANY_HORIZONTAL) && self.int_parameter("TeXXeTstate").is_some();
                self.append_item(if on { Item::Node(MATH_NODE) } else { Item::Unknown });
            }
        }
    }

    /// etex.ch `eTeX_enabled`: whether `\beginL` or a relative is an error, as TeX--XeT is off.
    pub(super) fn lr_disabled(&mut self, by: Sym, span: Span) -> bool {
        let off = self.mode.within(Modes::ANY_HORIZONTAL) && self.int_parameter("TeXXeTstate").is_some_and(|s| s <= 0);
        if off {
            self.mode_error(span, format!("Improper \\{}", self.name(self.env.identity(by))));
        }
        off
    }

    /// xetex.web: `\XeTeXglyph` appends a whatsit as large as glyph `g` of the font. Followed in a box only.
    fn append_glyph(&mut self, g: Option<i64>) {
        self.end_word();
        let font = self.current_font();
        let shaped = font.and_then(|f| Some((self.native_shaping(f)?, self.font_size(f)?)));
        let size = shaped.zip(g).and_then(|((shaping, size), g)| shaping.node_box(g, size));
        let (Some(size), true) = (size, self.mode == Modes::RESTRICTED_HORIZONTAL) else {
            return self.append_item(Item::Unknown);
        };
        let Some(n) = self.natural.as_mut() else { return };
        n.character(size);
        n.pushed(Last::Node(WHATSIT));
        n.para.items = None;
    }

    /// tex.web § 645 `scan_spec`: `to` or `spread` and a dimension, or neither.
    pub(super) fn scan_spec(&mut self) -> Packing {
        // § 460
        let most = crate::engine::value::MAX_DIMEN;
        let dimen = |m: &mut Self| m.scan_dimen().map_or(Dim::range(-most, most), Dim::exact);
        if self.scan_keyword("to") {
            Packing::To(dimen(self))
        } else if self.scan_keyword("spread") {
            Packing::Spread(dimen(self))
        } else {
            Packing::Natural
        }
    }

    /// tex.web § 774 `init_align`: an `\halign`'s cells are restricted horizontal lists (§ 785),
    /// its rows go onto the enclosing vertical list (§ 799); a `\valign` (`vertical`) is the same
    /// turned: vertical cells, columns. The preamble is read (§ 777), then `\everycr` and the
    /// first row follow (§ 785).
    pub(super) fn begin_align(&mut self, span: Span, vertical: bool) {
        // tex.web § 776: a display holds nothing before it, else that is flushed.
        if self.mode == Modes::DISPLAY_MATH
            && let Some(n) = &mut *self.natural
            && !matches!(n.tail[0], Last::Empty | Last::Unknown(_))
        {
            n.emptied();
            self.mode_error(span, "Improper \\halign inside $$'s".into());
        }
        let to = self.scan_spec();
        let cells = if vertical { Modes::INTERNAL_VERTICAL } else { Modes::RESTRICTED_HORIZONTAL };
        self.open_list(Some(group::ALIGN), cells, 0, span);
        let mut nest = self.env.nest().expect("the alignment's group is open");
        nest.to = to;
        nest.align = Some(Align { tabskip: self.glue_natural("tabskip"), vertical, ..Align::default() });
        self.env.set_nest(nest);
        if !self.capture_templates(span) {
            return;
        }
        crate::analysis::observe::align(self, crate::analysis::facts::Align::Begin);
        let mut nest = self.env.nest().expect("the alignment's group is open");
        nest.align = nest.align.map(|a| Align { columns: self.tpl_int("n") > 1, ..a });
        self.env.set_nest(nest);
        self.mode = ALIGN_MODES;
        *self.natural = Some(Natural::started());
        self.open_entry(span);
        self.insert_every("everycr", span);
        self.template_row_start();
    }

    /// tex.web §§ 774, 791: each entry of an `\halign` is a group of its own (`align_group`)
    /// above the alignment's, closed and opened again where a cell ends (`&`, `\cr`, not
    /// `\span`), so what a cell assigns locally ends with it.
    fn open_entry(&mut self, span: Span) {
        let Some(nest) = self.halign() else { return };
        self.open_group(GroupKind::Simple, span);
        self.env.set_nest(Nest { part: ENTRY, ..nest });
    }

    /// The entry group's `unsave`, where it is the innermost: its nest goes on in the
    /// alignment's group.
    pub(crate) fn close_entry(&mut self) -> bool {
        let Some(nest) = self.halign().filter(|n| n.part == ENTRY) else { return false };
        let after = self.unsave();
        self.end_direction(&mut { nest });
        self.env.set_nest(Nest { part: 0, ..nest });
        self.unread_all(&after.unwrap_or_default());
        true
    }

    /// A cell ended: tex.web § 791 `fin_col`'s `unsave; new_save_level(align_group)`.
    pub(crate) fn next_entry(&mut self, span: Span) {
        if self.close_entry() {
            self.open_entry(span);
        }
    }

    /// The name of the template state `what` of the innermost alignment.
    pub(super) fn tpl(&mut self, what: &'static str) -> Sym {
        let d = self.tpl_depth();
        self.tpl_name(what, (d, 0), format_args!("{what}.{d}"))
    }

    /// The name of the template state `what` of column `j`.
    fn tpl_col(&mut self, what: &'static str, j: impl TryInto<u32> + std::fmt::Display + Copy) -> Sym {
        let d = self.tpl_depth();
        let col = j.try_into().ok().and_then(|j| j.checked_add(1)).unwrap_or(u32::MAX);
        self.tpl_name(what, (d, col), format_args!("{what}.{j}.{d}"))
    }

    fn tpl_depth(&mut self) -> i64 {
        let depth = self.intern_static("\u{4}tpl.depth");
        self.tpl_count(depth)
    }

    /// A counter of the templates, 0 where unset: a path per value where a join left several.
    fn tpl_count(&mut self, sym: Sym) -> i64 {
        self.split_values(sym, self.read_at);
        match self.env.read_value(sym).map(|b| b.value.clone()) {
            None => 0,
            Some(value) => value.as_int().unwrap_or_else(|| {
                let message = "the alignment's cell is not known here, read as its first".to_string();
                self.note_gap_with("open-alignment", sym, self.read_at, Severity::Unsupported, message);
                0
            }),
        }
    }

    /// Found by its parts: spelled and looked up as text once only.
    fn tpl_name(&mut self, what: &'static str, (d, col): (i64, u32), name: std::fmt::Arguments) -> Sym {
        use crate::engine::tex::{KeyKind, StaticText};
        match u32::try_from(d) {
            Ok(d) if col != u32::MAX => {
                let parts = u64::from(d) << 32 | u64::from(col);
                self.intern_keyed((KeyKind::Template, StaticText(what), parts), |s| {
                    _ = std::fmt::Write::write_fmt(s, format_args!("\u{4}tpl.{name}"));
                })
            }
            _ => self.intern(&format!("\u{4}tpl.{name}")),
        }
    }

    pub(super) fn tpl_int(&mut self, what: &'static str) -> i64 {
        let sym = self.tpl(what);
        self.tpl_count(sym)
    }

    /// Set at the alignment's level, from within the groups a template
    /// may have opened in a cell.
    pub(super) fn tpl_set(&mut self, what: &'static str, value: Value) {
        let sym = self.tpl(what);
        self.env.set_value_in_place(sym, value);
    }

    /// A `\cr`, `\crcr`, `\span` or `\omit` primitive: its name.
    pub(super) fn align_primitive(&self, token: Token) -> Option<&str> {
        let sym = self.name_of(token)?;
        if self.env.meaning(sym) != Meaning::Primitive(Primitive::Command(crate::engine::builtins::Syntax::Nothing)) {
            return None;
        }
        Some(self.name(self.env.identity(sym))).filter(|n| matches!(*n, "cr" | "crcr" | "span" | "omit"))
    }

    /// tex.web §§ 777-784: the preamble's templates `u_j # v_j`, read as
    /// TeX reads them: unexpanded but for what `\span` expands, `\tabskip`
    /// assigned where it stands, `&` and `\cr` only outside braces. The
    /// preamble is not run; each cell gets its template (§§ 789-791).
    /// `false` where the input ended first.
    pub(super) fn capture_templates(&mut self, span: Span) -> bool {
        let depth = self.intern("\u{4}tpl.depth");
        let d = self.tpl_count(depth) + 1;
        self.env.set_value(depth, Value::Int(d), false);
        // Each template with the `\tabskip` glue that follows its column.
        let mut columns: Vec<(Vec<Token>, Vec<Token>, Dim)> = Vec::new();
        let (mut u, mut v, mut sharp) = (Vec::new(), Vec::new(), false);
        // § 779: an `&` that begins a template starts the periodic part.
        let mut period = None;
        let outside = self.align_state;
        let ended = loop {
            let Some(t) = self.preamble_token() else { break false };
            let meaning = self.name_of(t).map(|sym| self.env.meaning(sym));
            let tab = matches!(t.tok, Tok::Chr(_, Catcode::Tab))
                || matches!(meaning, Some(Meaning::Primitive(Primitive::AlignTab) | Meaning::Char(_, Catcode::Tab)));
            let cr = matches!(self.align_primitive(t), Some("cr" | "crcr"));
            let param = matches!(t.tok, Tok::Chr(_, Catcode::Param))
                || matches!(meaning, Some(Meaning::Char(_, Catcode::Param) | Meaning::Primitive(Primitive::AlignMark)));
            let ends = (tab || cr) && self.align_state == outside;
            if !sharp {
                if param {
                    sharp = true;
                } else if ends && tab && u.is_empty() && period.is_none() {
                    period = Some(columns.len());
                } else if ends {
                    // § 783: the `#` is taken to stand before this token.
                    self.diagnose(
                        Severity::Warning,
                        "missing-sharp",
                        t.span,
                        "a template of the alignment's preamble has no `#`".into(),
                    );
                    self.unread(t);
                    sharp = true;
                } else if !u.is_empty()
                    || !(matches!(t.tok, Tok::Chr(_, Catcode::Space))
                        || matches!(meaning, Some(Meaning::Char(_, Catcode::Space))))
                {
                    u.push(t);
                }
                continue;
            }
            if ends {
                columns.push((std::mem::take(&mut u), std::mem::take(&mut v), self.glue_natural("tabskip")));
                sharp = false;
                if cr {
                    break true;
                }
            } else if param {
                self.diagnose(Severity::Warning, "extra-sharp", t.span, "a template has a second `#`".into());
            } else {
                v.push(t);
            }
        };
        if !ended || columns.is_empty() {
            self.diagnose(Severity::Warning, "file-ended", span, "the input ended in the alignment's preamble".into());
            return false;
        }
        // The state lives at the alignment's level (`tpl_set`).
        let local = |m: &mut Self, what: &'static str, value: Value| {
            let sym = m.tpl(what);
            m.env.set_value(sym, value, false);
        };
        let local_col = |m: &mut Self, what: &'static str, j: usize, value: Value| {
            let sym = m.tpl_col(what, j);
            m.env.set_value(sym, value, false);
        };
        local(self, "ok", Value::Int(1));
        local(self, "n", Value::Int(columns.len() as i64));
        // A `&&` before the `\cr` makes nothing periodic.
        local(self, "period", Value::Int(period.filter(|p| *p < columns.len()).map_or(-1, |p| p as i64)));
        local(self, "m", Value::Int(columns.len() as i64));
        for what in ["col", "incell", "omit", "vdone", "cdepth", "spans", "nspan", "spanned", "moved", "udepth"] {
            local(self, what, Value::Int(0));
        }
        local(self, "start", Value::Unknown);
        for (j, (u, v, skip)) in columns.into_iter().enumerate() {
            local_col(self, "u", j, Value::Toks(Rc::from(u)));
            local_col(self, "v", j, Value::Toks(Rc::from(v)));
            local_col(self, "t", j, skip.known().map_or(Value::Unknown, Value::Dimen));
            // Not set yet: no cell of the column has ended.
            local_col(self, "w", j, Value::Int(-1));
        }
        true
    }

    /// tex.web § 782 `get_preamble_token`: the next token of a preamble,
    /// past what `\span` expands and the `\tabskip` glue assigned there.
    pub(super) fn preamble_token(&mut self) -> Option<Token> {
        loop {
            let t = self.next_token()?;
            if self.align_primitive(t) == Some("span") {
                self.expand_once();
                continue;
            }
            if let Tok::Cs(sym) = t.tok
                && self.name(self.env.identity(sym)) == "tabskip"
                && self.env.meaning(sym) == Meaning::Primitive(Primitive::GlueParameter { mu: false })
            {
                // § 778: an assignment like any other, `\globaldefs` too.
                let p = Primitive::GlueParameter { mu: false };
                self.scoped(p, t.span, |m| m.execute_extra(p, sym, t.span));
                continue;
            }
            return Some(t);
        }
    }

    /// Whether the cells of the innermost alignment, past its preamble, are
    /// set with their templates.
    pub(super) fn templated(&mut self) -> bool {
        self.tpl_int("ok") == 1
    }

    /// An `&` or `\cr` ends a cell (tex.web § 791): its `v` part goes first,
    /// then the cell's width counts toward its column's (§ 796, 801).
    /// `true` where `token` was given back behind the `v` part.
    pub(crate) fn template_cell_end(&mut self, token: Token, spans: bool) -> bool {
        if !self.templated() || self.between_rows() {
            return false;
        }
        if self.tpl_int("incell") != 1 {
            self.tpl_fail();
            return false;
        }
        // In the `u` part the count is not the cell's yet ([`Self::u_part_ended`]).
        if let Some(base) = self.cell_base.filter(|&base| base != i64::MIN && base != self.align_state) {
            self.align_error(token, self.align_state - base);
            return true;
        }
        let j = self.tpl_int("col");
        // § 791: `align_state` is 1000000 in the `v` part, so what its expansion brings ends no cell (§ 1128).
        if self.tpl_int("vdone") == 1 && self.tpl_int("omit") == 0 {
            self.misplaced(token);
            return true;
        }
        let back = self.tpl_int("vdone") == V_READ || self.tpl_int("omit") == 1;
        if back && self.env.depth() as i64 != self.tpl_int("cdepth") {
            return self.close_in_cell(token);
        }
        self.cell_base = None;
        if self.tpl_int("omit") == 0 && self.tpl_int("vdone") == 0 {
            self.tpl_set("vdone", Value::Int(1));
            let v = self.template_of(j);
            let v = self.tpl_col("v", v);
            let Value::Toks(v) = self.env.value(v) else {
                self.tpl_fail();
                return false;
            };
            self.unread(token);
            self.unread(Token::new(Tok::Cs(self.end_template), token.span));
            self.push_tokens(v);
            return true;
        }
        if spans {
            // § 791: a `\span` packs nothing; the cell goes on in the next
            // column, and its width counts toward the columns it spans.
            let spans = self.tpl_int("spans") + 1;
            self.tpl_set("spans", Value::Int(spans));
            self.tpl_set("spanned", Value::Int(1));
            self.tpl_set("vdone", Value::Int(0));
            return false;
        }
        self.end_word();
        let along = self.natural.map_or(Dim::ANY, |n| n.along);
        let start = self.tpl("start");
        let start = match self.env.value(start) {
            Value::Dimen(s) => Dim::exact(s),
            _ => Dim::ANY,
        };
        let width = match (along.known(), start.known()) {
            (Some(a), Some(s)) => Some(a - s),
            _ => None,
        };
        let widest = |old: Value| match (old, width) {
            (Value::Int(-1), Some(w)) => Value::Dimen(w),
            (Value::Dimen(b), Some(w)) => Value::Dimen(b.max(w)),
            _ => Value::Unknown,
        };
        // § 798: a spanned cell is kept as the widest of its first and last column, for [`Self::column_widths`].
        let key = match self.tpl_int("spans") {
            0 => self.tpl_col("w", j),
            n => {
                let pair = Value::Int((j - n) << 16 | j);
                let count = self.tpl_int("nspan");
                let k = (0..count).find(|&k| {
                    let q = self.tpl_col("sq", k);
                    self.env.value(q) == pair
                });
                let k = k.unwrap_or(count);
                let (q, w) = (self.tpl_col("sq", k), self.tpl_col("sw", k));
                if k == count {
                    self.env.set_value_in_place(q, pair);
                    self.env.set_value_in_place(w, Value::Int(-1));
                    self.tpl_set("nspan", Value::Int(count + 1));
                }
                w
            }
        };
        let widest = widest(self.env.value(key));
        self.env.set_value_in_place(key, widest);
        for what in ["incell", "vdone", "spans"] {
            self.tpl_set(what, Value::Int(0));
        }
        false
    }

    /// tex.web §§ 1046, 1131 `do_endv`: past the `v` part a formula or a group the cell opened is still open. What closes
    /// it goes before `token`, which is read again. The cell is lost where the open groups may not be TeX's.
    fn close_in_cell(&mut self, token: Token) -> bool {
        let sure = !self.env.top_many() && !self.approximated && !self.after_cut();
        let deeper = self.env.depth() as i64 > self.tpl_int("cdepth");
        let math = !self.mode.is_empty() && self.mode.within(Modes::ANY_MATH);
        let (closer, tok) = match self.env.group_kind().filter(|_| sure && deeper) {
            Some(_) if math => ("$", Some(Tok::Chr('$', Catcode::Math))),
            Some(GroupKind::Simple) => ("}", Some(Tok::Chr('}', Catcode::End))),
            Some(GroupKind::SemiSimple) => ("\\endgroup", None),
            _ => {
                self.tpl_fail();
                return false;
            }
        };
        let text = format!("missing {closer} inserted before the cell's end");
        self.diagnose(Severity::Warning, "mismatched-group", token.span, text);
        self.unread(token);
        match tok {
            Some(tok) => self.unread(Token::new(tok, token.span)),
            None => self.close_group(GroupKind::SemiSimple, token),
        }
        true
    }

    /// tex.web § 1132: a `}` that meets a cell's own group ends the alignment, the last `\cr` missing. One goes in before
    /// the `}`, which is read again, so the cell gets its `v` part and the row its end. `false` where satex does not know
    /// that a cell waits for one: the group closes as it stands.
    pub(crate) fn cr_inserted(&mut self, token: Token) -> bool {
        let entry = self.halign().is_some_and(|n| n.part == ENTRY) && !self.mode.is_empty() && !self.between_rows();
        // what an approximated run left out may have ended the cell
        if !entry || self.approximated || self.after_cut() {
            return false;
        }
        const MISSING: &str = "Missing \\cr inserted";
        let mut is = |what: &'static str, n: i64| {
            let sym = self.tpl(what);
            self.env.value(sym) == Value::Int(n)
        };
        let (cell, omit, before_v) = (is("ok", 1) && is("incell", 1), is("omit", 1), is("vdone", 0));
        if !cell {
            self.possible_tex_error(MISSING, token.span);
            return false;
        }
        self.diagnose(Severity::Warning, "mismatched-group", token.span, MISSING.into());
        // The `\cr` ends the cell at its own brace count, or with up to two `{` put in (§ 1127). In the `u` and `v` parts and
        // behind a `{` left open TeX meets the `}` again and again, until its hundredth error.
        let read = i64::from(matches!(token.tok, Tok::Chr(_, Catcode::End)));
        let ends = |base: i64| base != i64::MIN && (-2..=0).contains(&(self.align_state + read - base));
        if !omit && !(before_v && self.cell_base.is_some_and(ends)) {
            return false;
        }
        if self.category_of(token) == Some(Catcode::End) {
            self.unread(token);
        } else {
            // `off_save` closes the group before another closer (§ 1064), its `}` not counted yet
            self.unread(Token::new(Tok::Chr('}', Catcode::End), token.span));
            self.align_state -= 1;
        }
        let cr = self.frozen("cr", Primitive::Command(crate::engine::builtins::Syntax::Nothing), token.span);
        self.unread(cr);
        true
    }

    /// Whether the innermost alignment's cells are not set with their templates, so a `$` one opens is not seen.
    pub(crate) fn templates_lost(&mut self) -> bool {
        let ok = self.tpl("ok");
        self.env.value(ok) != Value::Int(1)
    }

    /// tex.web §§ 1127-1128 `align_error`: `token` would end a cell `open` braces inside it. Near
    /// the cell's level the brace is inserted before it, farther in `token` is dropped.
    fn align_error(&mut self, token: Token, open: i64) {
        if open.abs() > 2 {
            return self.misplaced(token);
        }
        let (c, cat) = if open > 0 { ('}', Catcode::End) } else { ('{', Catcode::Begin) };
        self.diagnose(Severity::Warning, "missing-left-brace", token.span, format!("missing {c} inserted"));
        self.unread(token);
        self.unread(Token::new(Tok::Chr(c, cat), token.span));
        // putting the brace back and reading it cancel out: the cell is one brace nearer its level
        self.align_state -= open.signum();
    }

    /// tex.web §§ 1128-1129: an alignment's command where no cell takes it, dropped.
    pub(super) fn misplaced(&mut self, token: Token) {
        let (code, text) = match token.tok {
            Tok::Cs(by) if self.env.meaning(by) != Meaning::Primitive(Primitive::AlignTab) => {
                ("illegal-in-mode", format!("Misplaced \\{}", self.name(self.env.identity(by))))
            }
            _ => ("misplaced-tab", "an `&` stands where no alignment takes it".into()),
        };
        self.diagnose(Severity::Warning, code, token.span, text);
    }

    /// What reading `toks` adds to `align_state` (§§ 347, 357): its explicit
    /// `{` less its `}`, but a brace after `` ` `` is a code (§ 442).
    pub(super) fn brace_balance(toks: &[Token]) -> i64 {
        let mut code = false;
        toks.iter().fold(0, |sum, t| {
            let by = match t.tok {
                _ if code => 0,
                Tok::Chr(_, Catcode::Begin) => 1,
                Tok::Chr(_, Catcode::End) => -1,
                _ => 0,
            };
            code = t.tok == Tok::Chr('`', Catcode::Other);
            sum + by
        })
    }

    /// The template of column `j`: past the last, the periodic part's
    /// again (tex.web § 793).
    pub(super) fn template_of(&mut self, j: i64) -> i64 {
        let (n, p) = (self.tpl_int("n"), self.tpl_int("period"));
        if j < n || p < 0 { j } else { p + (j - p) % (n - p) }
    }

    /// The cells' templates are no longer followed: also at a cell boundary satex does not follow
    /// (`\span`, an `&` it does not read as one).
    pub(crate) fn tpl_fail(&mut self) {
        self.cell_base = None;
        self.tpl_set("ok", Value::Int(0));
    }

    /// tex.web § 324: the cell's `u` list just ended (its frame at `depth` popped): the cell's
    /// text counts its braces from here.
    pub(crate) fn u_part_ended(&mut self, depth: usize) {
        if self.cell_base.is_some() && self.tpl_int("udepth") == depth as i64 {
            self.cell_base = Some(self.align_state);
            self.tpl_set("udepth", Value::Int(0));
        }
    }

    /// tex.web § 342: an `&` or `\cr` (`\crcr`) that `get_next` reads with
    /// `align_state` zero ends the cell where it is read, whoever reads it:
    /// a `\futurelet` looking ahead meets the cell's `v` part instead
    /// (§ 789), as do argument and skipped-text scans. `true` where the
    /// token was given back behind that `v` part.
    pub(crate) fn template_end_read(&mut self, token: Token) -> bool {
        if self.cell_base != Some(self.align_state) {
            return false;
        }
        if !self.cell_ender(token) || !self.templated() || self.between_rows() {
            return false;
        }
        if self.tpl_int("incell") != 1 || self.tpl_int("vdone") != 0 || self.tpl_int("omit") != 0 {
            return false;
        }
        let spans = self.align_primitive(token) == Some("span");
        self.template_cell_end(token, spans)
    }

    /// The `v` part is over: the token behind it ends the cell.
    pub(crate) fn v_part_read(&mut self) {
        if self.templated() && self.tpl_int("vdone") == 1 {
            self.tpl_set("vdone", Value::Int(V_READ));
        }
    }

    /// tex.web § 780: the `v` part [`Self::template_end_read`] put back ends
    /// in `\endtemplate`, a command past `outer_call` (§ 336): whether
    /// `token` is that one, read while its cell still waits for its end.
    pub(crate) fn end_template_read(&mut self, token: Token) -> bool {
        token.tok == Tok::Cs(self.end_template) && self.in_v_part()
    }

    pub(crate) fn in_v_part(&mut self) -> bool {
        self.cell_base.is_none()
            && self.templated()
            && !self.between_rows()
            && self.tpl_int("incell") == 1
            && self.tpl_int("vdone") == 1
            && self.tpl_int("omit") == 0
    }

    /// An `&`, `\cr`, `\crcr` or `\span`: what ends a cell at `align_state` zero.
    pub(super) fn cell_ender(&self, token: Token) -> bool {
        if matches!(token.tok, Tok::Chr(_, Catcode::Tab)) {
            return true;
        }
        match self.name_of(token) {
            // Engine bookkeeping, as § 336's `\outer` check: not a read of the meaning.
            Some(sym) => match self.env.slot(sym).map(|b| &b.meaning) {
                Some(Meaning::Char(_, Catcode::Tab) | Meaning::Primitive(Primitive::AlignTab)) => true,
                Some(Meaning::Primitive(Primitive::Command(crate::engine::builtins::Syntax::Nothing))) => {
                    matches!(self.name(self.env.identity(sym)), "cr" | "crcr" | "span")
                }
                _ => false,
            },
            _ => false,
        }
    }

    /// After an `&` or a `\span`: the next cell begins, or with `spans`
    /// the cell goes on in the next column (tex.web § 791).
    pub(crate) fn template_next_cell(&mut self, spans: bool, span: Span) {
        if !self.templated() || self.between_rows() {
            return;
        }
        let j = self.tpl_int("col") + 1;
        if j >= self.tpl_int("n") && self.tpl_int("period") < 0 {
            // § 792: the row ends as at a `\cr`.
            self.diagnose(
                Severity::Warning,
                "extra-alignment-tab",
                span,
                "a row has more cells than the preamble has templates".into(),
            );
            if spans {
                self.tpl_fail();
            }
            if self.align_cr(false, span) {
                self.template_row_start();
            }
            return;
        }
        crate::analysis::observe::align(self, crate::analysis::facts::Align::Cell);
        if j >= self.tpl_int("m") {
            self.tpl_set("m", Value::Int(j + 1));
            let w = self.tpl_col("w", j);
            self.env.set_value_in_place(w, Value::Int(-1));
        }
        self.tpl_set("col", Value::Int(j));
        let Some(t) = self.next_nonblank_x_token() else { return };
        self.template_cell_start(j, t, !spans);
    }

    /// After a `\cr`, a `\crcr` or a `\noalign`: the next row begins
    /// with its first cell, unless the alignment or the row is something
    /// else (tex.web § 785 `align_peek`).
    pub(crate) fn template_row_start(&mut self) {
        if !self.templated() || !self.between_rows() {
            return;
        }
        let Some(t) = self.next_nonblank_x_token() else { return };
        let end = match t.tok {
            Tok::Chr(_, Catcode::End) => true,
            _ => self.name_of(t).is_some_and(|sym| {
                matches!(self.env.meaning(sym), Meaning::Char(_, Catcode::End))
                    || self.env.meaning(sym) == Meaning::Primitive(Primitive::Mode(ModeCmd::NoAlign))
                    || self.align_primitive(t) == Some("crcr")
            }),
        };
        if end {
            self.unread(t);
            return;
        }
        self.tpl_set("col", Value::Int(0));
        self.tpl_set("moved", Value::Int(0));
        self.tpl_set("spanned", Value::Int(0));
        self.template_cell_start(0, t, true);
    }

    /// Cell `j` begins at `t`, the first token of it after expansion:
    /// `\omit` drops the template, else its `u` part goes first (§ 791).
    pub(super) fn template_cell_start(&mut self, j: i64, t: Token, fresh: bool) {
        // § 786 `init_row`: the row's own restricted horizontal mode, also where `\omit` begins it
        self.align_cell(false);
        let omit = self.align_primitive(t) == Some("omit");
        // § 324: `align_state` is zero where the `u` part ends, whatever braces it
        // opened (LaTeX's `{\hfil…#` cells). The cell's text starts at the count past
        // the `u` part; `t` (it may be a `{`) is not read yet (§ 788).
        if !omit {
            self.unread(t);
        }
        let mut base = self.align_state;
        if !omit {
            let u = self.template_of(j);
            let u = self.tpl_col("u", u);
            match self.env.value(u) {
                Value::Toks(u) => {
                    base += Self::brace_balance(&u);
                    let below = self.input_depth();
                    self.push_tokens(u);
                    // § 324: `align_state` counts from where the `u` list ends, whatever its expansion
                    // read past it or put back (siunitx's cells peek and skip `{`). Its frame's depth
                    // sets the base ([`Machine::u_part_ended`]); an empty `u` pushes none.
                    let depth = if self.input_depth() > below { self.input_depth() as i64 } else { 0 };
                    self.tpl_set("udepth", Value::Int(depth));
                }
                _ => {
                    self.tpl_fail();
                    return;
                }
            }
        }
        self.tpl_set("omit", Value::Int(i64::from(omit)));
        // § 791: while the `u` list is read `align_state` is 1000000, so no `&` or `\cr`
        // its expansion reads ends the cell (siunitx 3.2 defines `\cr` there).
        let reading_u = !omit && self.tpl_int("udepth") != 0;
        self.cell_base = (!omit).then_some(if reading_u { i64::MIN } else { base });
        self.tpl_set("cdepth", Value::Int(self.env.depth() as i64));
        self.tpl_set("incell", Value::Int(1));
        self.tpl_set("vdone", Value::Int(0));
        // § 791: a spanned cell goes on in the same list.
        if !fresh {
            return;
        }
        self.end_word();
        let start = self.natural.and_then(|n| n.along.known()).map_or(Value::Unknown, Value::Dimen);
        self.tpl_set("start", start);
        // § 787: each cell is a list of its own.
        if let Some(n) = &mut *self.natural {
            n.emptied();
            (n.space_factor, n.ligature) = (Some(1000), None);
        }
        // a `\valign`'s cell starts as a vertical box does
        if self.list == Modes::INTERNAL_VERTICAL {
            let sym = self.intern("prevdepth");
            self.env.set_value(sym, Value::Dimen(crate::engine::builtins::IGNORE_DEPTH), false);
            self.normal_paragraph(true);
        }
    }

    pub(super) fn next_nonblank_x_token(&mut self) -> Option<Token> {
        loop {
            let t = self.next_x_or_protected()?;
            if !self.is_spacer(t) {
                return Some(t);
            }
        }
    }

    /// The `\halign` whose group is the innermost.
    pub(super) fn halign(&self) -> Option<Nest> {
        self.env.nest().filter(|n| n.code == Some(group::ALIGN) && n.align.is_some())
    }

    /// Between the rows of an `\halign`, where TeX only looks for what
    /// comes next (tex.web § 785 `align_peek`).
    pub(crate) fn between_rows(&self) -> bool {
        self.mode == ALIGN_MODES && self.halign().is_some_and(|n| self.list == Self::cells(&n))
    }

    /// The mode of the cells of alignment `nest` (tex.web § 786 `init_row`).
    pub(super) fn cells(nest: &Nest) -> Modes {
        match nest.align.is_some_and(|a| a.vertical) {
            true => Modes::INTERNAL_VERTICAL,
            false => Modes::RESTRICTED_HORIZONTAL,
        }
    }

    /// The mode of alignment `nest`'s own list, which takes its rows (tex.web § 774 `init_align`): never its cells'.
    pub(super) fn rows(nest: &Nest) -> Modes {
        ALIGN_MODES.without(Self::cells(nest))
    }

    /// Whether the run may be at `align_peek` (tex.web § 785): between the
    /// rows of the innermost alignment, or in no mode satex knows. A join
    /// with a path between rows keeps its `\vmode` bit; a `\valign`'s rows
    /// are not followed.
    pub(super) fn may_peek(&self) -> bool {
        let rows = self.env.nest().filter(|n| n.code == Some(group::ALIGN));
        self.env.in_alignment()
            && (self.mode.is_empty()
                || rows.is_some_and(|n| n.align.is_none() || self.mode.meets(Modes::INTERNAL_VERTICAL)))
    }

    /// tex.web § 785: what a primitive does between rows. Anything but
    /// `\crcr` or `\noalign` begins a row.
    pub(crate) fn align_peek(&mut self, p: Primitive, by: Sym) {
        // § 785 looks past what expands: it begins no row.
        if p == Primitive::Mode(ModeCmd::NoAlign) || !self.between_rows() || crate::engine::builtins::expandable(p) {
            return;
        }
        if p != Primitive::Command(crate::engine::builtins::Syntax::Nothing)
            || self.name(self.env.identity(by)) != "crcr"
        {
            self.align_cell(false);
        }
    }

    /// tex.web § 785: anything but a space, `\crcr` or `\noalign` between
    /// rows begins a row. `tab`: a `&` or `\span`, so the row has columns.
    pub(crate) fn align_cell(&mut self, tab: bool) {
        if self.between_rows() {
            self.mode = self.list;
        }
        if tab && let Some(mut nest) = self.halign() {
            nest.align = nest.align.map(|a| Align { columns: true, ..a });
            self.env.set_nest(nest);
        }
    }

    /// A `\cr` or `\crcr` ends the preamble or a row (tex.web §§ 779,
    /// 799), and `\everycr` follows. False where no `\halign` of satex's
    /// takes it.
    pub(super) fn align_cr(&mut self, crcr: bool, span: Span) -> bool {
        if self.halign().is_none() {
            return false;
        }
        // § 785: a `\crcr` right after a `\cr` does nothing.
        if !(crcr && self.between_rows()) {
            self.next_entry(span);
            let Some(mut nest) = self.halign() else { return true };
            self.end_row(&mut nest);
            self.env.set_nest(nest);
            self.insert_every("everycr", span);
        }
        true
    }

    /// tex.web §§ 796, 799: each cell and its row are packed naturally, so
    /// the row's height and depth are maxima from zero.
    pub(super) fn end_row(&mut self, nest: &mut Nest) {
        self.end_word();
        // The row is a box, an empty one too (§ 799).
        *self.material |= MATERIAL | BOXED;
        crate::analysis::observe::align(self, crate::analysis::facts::Align::Row);
        let Some(mut align) = nest.align else { return };
        // § 796: its cells' `\vadjust` material follows it.
        let adjusted = self.natural.map_or(Breaks::default(), |n| n.forced);
        let size = self.natural.map_or([Dim::ANY; 3], |n| [n.along, n.height.at_least_zero(), n.depth.at_least_zero()]);
        if align.vertical {
            // A `\valign`'s columns go side by side: their sizes are not followed.
            nest.natural = Some(Natural::any());
            self.mode = ALIGN_MODES;
            *self.natural = Some(Natural::started());
            return;
        }
        match self.templated() {
            true => {
                // Each cell holds its template: the row is as high and deep
                // as its cells (§ 799), the alignment as wide as its
                // columns and the glue after each used one (§ 801).
                let [_, h, d] = size;
                let lost = self.natural.is_some_and(|n| n.para.lost);
                let mut sizes = vec![0, h.known().unwrap_or_default(), d.known().unwrap_or_default()];
                let (widths, sum) = self.column_widths(align.tabskip.known());
                sizes.extend(widths);
                align.exact = sum.map(Dim::exact);
                align.widest = Some(Dim::ANY);
                let skips = self.interline();
                // § 799: a row of the columns its cells reached, unless a
                // cell's marks or insertions follow it (§ 796).
                let width = sum.and_then(|sum| nest.to.size(Dim::exact(sum)).known());
                let shape = width.filter(|_| h.known().is_some() && d.known().is_some()).map(|width| {
                    sizes[0] = width;
                    self.row_shape(&sizes)
                });
                // A spanned cell is one box over its columns: such a row's boxes are not followed.
                let shape = shape.filter(|_| self.tpl_int("spanned") == 0);
                let row = match (self.tpl_int("moved"), u16::try_from(self.tpl_int("col") + 1)) {
                    (0, Ok(cols)) => Last::HBox(Some(Row { cols, shape })),
                    (moved, _) => Last::Other.followed_by(Last::of_moved(moved)),
                };
                let spec = nest.natural.and_then(|n| n.above()).and_then(|above| self.interline_spec(above, h));
                let above = nest.natural.and_then(|n| n.above());
                let shrinks = self.interline_shrinks(above, h);
                if let Some(n) = &mut nest.natural {
                    // § 796
                    let cells = self.natural.map_or(Shrinks::default(), |n| n.shrinks[0]);
                    n.shrinks[0] = n.shrinks[0].and(shrinks).and(cells);
                    n.push_interline(h, spec, skips);
                    n.boxed(false, [None, Some(h), Some(d)], skips);
                    // A later row may widen the columns of those before.
                    n.unshape_rows();
                    n.pushed(row);
                    n.para.items = None;
                    if lost {
                        n.widen(false);
                    }
                }
            }
            // Cells past a boundary satex lost hold templates it did not
            // set: they add what they make.
            false => {
                align.exact = None;
                let [w, h, d] = size;
                let w = w.join(w.extended_by(Dim::ANY));
                let (h, d) = (h.join(h.max(Dim::ANY)), d.join(d.max(Dim::ANY)));
                align.widest = Some(align.widest.map_or(w, |m| m.max(w)));
                let lost = self.natural.is_some_and(|n| n.para.lost);
                let skips = self.interline();
                if let Some(n) = &mut nest.natural {
                    n.boxed(false, [None, Some(h), Some(d)], skips);
                    n.pushed(if lost { Last::UNKNOWN } else { Last::Other });
                    n.para.items = None;
                    // § 799: a cell's `\vadjust` material follows the row.
                    if lost {
                        n.widen(false);
                    }
                }
            }
        }
        if let Some(n) = &mut nest.natural {
            n.breaks_follow(&adjusted);
        }
        nest.align = Some(align);
        self.mode = ALIGN_MODES;
        *self.natural = Some(Natural::started());
    }

    /// tex.web §§ 801-803: each column's width, 0pt where unknown, and their sum with the `\tabskip` glue from
    /// `first` on. A column no cell ended in is 0pt wide and has no glue after it. A spanned cell widens its last
    /// column by what the columns before it and their glue lack.
    fn column_widths(&mut self, first: Option<Scaled>) -> (Vec<Scaled>, Option<Scaled>) {
        let spans: Vec<(i64, i64, Value)> = (0..self.tpl_int("nspan"))
            .map(|k| {
                let (q, w) = (self.tpl_col("sq", k), self.tpl_col("sw", k));
                let q = self.tpl_count(q);
                (q >> 16, q & 0xffff, self.env.value(w))
            })
            .collect();
        // Per column: where it begins, measured from the first one's left edge.
        let (mut widths, mut begins, mut at) = (Vec::new(), Vec::new(), Some(0));
        for j in 0..self.tpl_int("m") {
            let (w, t) = (self.tpl_col("w", j), self.template_of(j));
            let t = self.tpl_col("t", t);
            begins.push(at);
            let mut width = match self.env.value(w) {
                Value::Int(-1) => Some(None),
                Value::Dimen(w) => Some(Some(w)),
                _ => None,
            };
            for (i, _, w) in spans.iter().filter(|s| s.1 == j) {
                let rest = match (w, at, usize::try_from(*i).ok().and_then(|i| *begins.get(i)?)) {
                    (Value::Dimen(w), Some(at), Some(from)) => Some(w - (at - from)),
                    _ => None,
                };
                width = width.zip(rest).map(|(old, rest)| Some(old.map_or(rest, |old: Scaled| old.max(rest))));
            }
            widths.push(width.flatten().unwrap_or(0));
            at = match (at, width, self.env.value(t)) {
                (at, Some(None), _) => at,
                (Some(at), Some(Some(w)), Value::Dimen(t)) => Some(at + w + t),
                _ => None,
            };
        }
        (widths, first.zip(at).map(|(first, at)| first + at))
    }

    /// tex.web §§ 800-812 `fin_align`: every row is as wide as the
    /// alignment, its columns' widths and `\tabskip` glue or its `to` size.
    pub(super) fn align_width(nest: &Nest) -> Option<Dim> {
        let align = nest.align.filter(|a| !a.vertical)?;
        let widest = align.widest?;
        let natural = match align.exact {
            Some(exact) => exact,
            _ if align.columns => Dim::ANY,
            _ => widest.extended_by(align.tabskip),
        };
        Some(nest.to.size(natural))
    }

    /// tex.web § 1084 `scan_box`.
    pub(crate) fn scan_box(&mut self, context: BoxContext, span: Span) {
        loop {
            let Some(token) = self.next_x_token() else { return };
            let meaning = match token.tok {
                Tok::Chr(_, Catcode::Space) => continue,
                Tok::Cs(sym) => self.env.meaning(sym),
                Tok::Chr(c, Catcode::Active) => {
                    let sym = self.active_sym(c);
                    self.env.meaning(sym)
                }
                _ => Meaning::Undefined,
            };
            match meaning {
                Meaning::Primitive(Primitive::Relax) | Meaning::Char(_, Catcode::Space) => continue,
                Meaning::Primitive(Primitive::Mode(ModeCmd::Box(kind))) => {
                    return self.begin_box(kind, context, token.span);
                }
                // `\box⟨n⟩` fetches a register and leaves it void
                // (tex.web § 1079).
                Meaning::Primitive(Primitive::Register(crate::engine::tex::RegKind::Box)) => {
                    let n = self.scan_box_number();
                    let dims = self.fetched_dims(n, context);
                    let last = self.box_kept(n);
                    let fetched = self.fetch_box(n, true);
                    self.box_end(context, fetched, dims);
                    return self.carry_last(context, last);
                }
                // tex.web § 463: a `\vrule` 0.4pt wide, an `\hrule` 0.4pt
                // high and nothing deep, the rest running.
                Meaning::Primitive(Primitive::Mode(
                    rule @ (ModeCmd::Horizontal(Material::Rule { .. }) | ModeCmd::Vertical(Material::Rule { .. })),
                )) if context == BoxContext::Leaders => {
                    let vrule = matches!(rule, ModeCmd::Horizontal(_));
                    let [w, h, d] = self.scan_rule_spec();
                    let size = |given: Option<Option<Scaled>>, default: Option<Scaled>| match given {
                        Some(Some(v)) => Some(Dim::exact(v)),
                        Some(None) => Some(Dim::ANY),
                        None => default.map(Dim::exact),
                    };
                    let w = size(w, vrule.then_some(DEFAULT_RULE));
                    let h = size(h, (!vrule).then_some(DEFAULT_RULE));
                    let d = size(d, (!vrule).then_some(0));
                    return self.leader_glue([w, h, d]);
                }
                _ => {
                    self.diagnose(Severity::Warning, "missing-box", span, "a <box> was supposed to be here".into());
                    self.unread(token);
                    return;
                }
            }
        }
    }

    /// tex.web § 1079 `begin_box`.
    pub(crate) fn begin_box(&mut self, kind: BoxCmd, context: BoxContext, span: Span) {
        let (code, modes) = match kind {
            BoxCmd::Copy => {
                let n = self.scan_box_number();
                let dims = self.fetched_dims(n, context);
                let last = self.box_kept(n);
                let state = self.fetch_box(n, false);
                self.box_end(context, state, dims);
                return self.carry_last(context, last);
            }
            // tex.web § 1080: `\lastbox` is the box at the tail of the
            // current list, and void where the tail is no box. The list
            // loses what it gives.
            BoxCmd::LastBox => {
                if !self.mode.is_empty() && self.mode.within(Modes::ANY_MATH) || self.page_took_all() {
                    let by = self.intern("lastbox");
                    self.you_cant(by, span);
                    return self.box_end(context, BoxState::Void, [Dim::ANY; 3]);
                }
                if self.mode.meets(Modes::VERTICAL) {
                    *self.main_tail = Last::UNKNOWN;
                }
                let tail = self.natural.map(|n| n.tail[0]);
                let state = match tail {
                    Some(Last::Glue(..) | Last::Kern(_) | Last::Penalty(_) | Last::Char(_) | Last::Empty) => {
                        BoxState::Void
                    }
                    // The only item is an hbox (the indent box, § 1091, or one appended to an empty list):
                    // it was the list's size, and the list is empty again.
                    Some(Last::Box) if self.list_kind() == Some(false) => {
                        let mut n = self.natural.expect("tail read");
                        let Some(line @ (w, h, d, _, sum)) = n.line else {
                            *self.natural = None;
                            return self.box_end(context, BoxState::Unknown, [Dim::ANY; 3]);
                        };
                        // tex.web § 1080: the list is empty again;
                        // `\prevdepth` stays as it was.
                        (n.along, n.depth, n.wide, n.first, n.line, n.para.items) =
                            (Dim::exact(0), Dim::exact(0), Dim::exact(0), First::default(), None, None);
                        n.emptied();
                        *self.natural = Some(n);
                        self.box_end(context, BoxState::HBox, [Dim::exact(w), h, d]);
                        if let BoxContext::Set { register, .. } = context {
                            self.set_box_line(register, Some(line));
                            self.set_box_first(register, sum.map_or(Dim::ANY, Dim::exact));
                        }
                        return;
                    }
                    Some(Last::Box) => {
                        let mut n = self.natural.expect("tail read");
                        let dims = [n.along, n.height, n.depth];
                        n.along = Dim::exact(0);
                        n.height = Dim::exact(0);
                        n.depth = Dim::exact(0);
                        n.prior = true;
                        n.solid = 0;
                        n.emptied();
                        // The main vertical list's page is not emptied.
                        n.para.items = n.para.items.and(self.list_kind().map(|_| 0));
                        *self.natural = Some(n);
                        return self.box_end(context, BoxState::HBox, dims);
                    }
                    _ => {
                        // A box known as such, not an unset row in its own
                        // alignment's `\noalign` (§ 1080 takes no unset node).
                        let open =
                            self.env.nests().rev().flatten().next().is_some_and(|n| n.code == Some(group::NO_ALIGN));
                        // A cell by its column, or the row itself (§§ 809, 811).
                        let cell = self.natural.and_then(|n| Some((n.row?, n.row_items()?.checked_sub(2)? / 2)));
                        let taken = self.natural.filter(|_| !open).and_then(|mut n| match n.tail[0] {
                            Last::HBox(row) => {
                                n.popped();
                                Some((n.tail, n.below, row, BoxState::HBox))
                            }
                            Last::VBox => {
                                n.popped();
                                Some((n.tail, n.below, None, BoxState::VBox))
                            }
                            _ => None,
                        });
                        // The recorded list without the box taken, and the box where it is a line.
                        let (kept, line) = match self.natural.map(|n| (n.tail[0], self.kp_last(n.para.items))) {
                            Some((
                                Last::HBox(_) | Last::VBox,
                                Some((crate::engine::linebreak::Kp::Box { chr: None, w, h, d, line, kind, .. }, prev)),
                            )) if taken.is_some() && kind != crate::engine::linebreak::Kind::Lines => {
                                (Some(prev), line.map(|sum| (w, Dim::exact(h), Dim::exact(d), None, Some(sum))))
                            }
                            _ => (None, None),
                        };
                        // The recorded box keeps its height and depth. A shift is in its width there, and gone here (§ 1081).
                        let sized = match self.natural.and_then(|n| self.kp_last(n.para.items)) {
                            Some((crate::engine::linebreak::Kp::Box { h, d, .. }, _)) if kept.is_some() => {
                                [Dim::ANY, Dim::exact(h), Dim::exact(d)]
                            }
                            _ => [Dim::ANY; 3],
                        };
                        // A horizontal list loses a box of some size; the
                        // vertical list a paragraph is in keeps its width.
                        match (self.list_kind(), &mut *self.natural) {
                            (Some(true), Some(n)) => {
                                n.along = Dim::ANY;
                                n.height = Dim::ANY;
                                n.depth = Dim::ANY;
                                n.prior = true;
                                n.tail = [Last::UNKNOWN; TAIL];
                                n.pending = None;
                                n.space_factor = None;
                                n.ligature = None;
                                n.held = n.held.saturating_sub(1);
                            }
                            // At most one item went (§ 1080). A recorded list loses
                            // its last box, so a later `\vsplit` still reads it.
                            (Some(false), Some(n)) => {
                                // The list as it was before the box, where that is followed:
                                // § 1080 takes the one node off and leaves `\prevdepth` alone.
                                match n.undone().filter(|_| taken.is_some()) {
                                    Some(before) => {
                                        (n.along, n.depth, n.first) = before;
                                        // § 668: an emptied list is 0pt wide, else its rest is at most as wide
                                        let wide =
                                            if kept == Some(0) { Dim::exact(0) } else { n.wide.join(Dim::exact(0)) };
                                        (n.wide, n.line) = (wide, None);
                                        (n.held, n.solid) = (n.held.saturating_sub(1), n.solid.saturating_sub(1));
                                        n.boxes = n.boxes.saturating_sub(1);
                                        n.undo.copy_within(1.., 0);
                                        n.undo[TAIL - 1] = None;
                                    }
                                    None => {
                                        let (held, boxes) = (n.held.saturating_sub(1), n.boxes.saturating_sub(1));
                                        *n = Natural {
                                            held,
                                            boxes,
                                            forced: n.forced,
                                            shrinks: n.shrinks,
                                            ..Natural::any()
                                        }
                                    }
                                }
                                n.para.items = kept;
                            }
                            _ => *self.natural = None,
                        }
                        // The box went: what was under it is the tail.
                        if let (Some((tail, below, row, kind)), Some(n)) = (taken, &mut *self.natural) {
                            (n.tail, n.below) = (tail, below);
                            let dims = match (line, row.and_then(|r| r.shape), cell) {
                                (Some((w, h, d, ..)), ..) => [Dim::exact(w), h, d],
                                (None, None, Some((shape, col))) => self.row_dims(Some(shape), Some(col)),
                                (None, None, None) => sized,
                                (None, shape, _) => self.row_dims(shape, None),
                            };
                            self.box_end(context, kind, dims);
                            // a line's list, for `\unhbox` (§ 1110)
                            if let (Some(line @ (.., sum)), BoxContext::Set { register, .. }) = (line, context) {
                                self.set_box_line(register, Some(line));
                                self.set_box_first(register, sum.map_or(Dim::ANY, Dim::exact));
                            }
                            // A row's items, for `\unhbox` (§ 799).
                            if let (Some(row), BoxContext::Set { register, .. }) = (row, context) {
                                self.set_box_slot(register, "row", row.value());
                                self.set_box_slot(register, "held", Value::Int(2 * i64::from(row.cols) + 1));
                            }
                            return;
                        }
                        BoxState::Unknown
                    }
                };
                return self.box_end(context, state, [Dim::ANY; 3]);
            }
            // tex.web § 977: the split-off part is a vbox, or void when
            // the register is.
            BoxCmd::VSplit => {
                let n = self.scan_named(Names::Register, span);
                self.scan_keyword("to");
                let to = self.scan_dimen();
                let line = self.box_line(n);
                let dims = self.box_dims(n);
                let real = n.map(|k| self.box_state(k));
                let [shrinks, _] = self.box_shrinks(n);
                let state = match self.fetch_box(n, false) {
                    // § 977 (etex.ch): the split marks and discards are emptied; a void register or
                    // an hbox splits off nothing and is left as it was.
                    s @ (BoxState::Void | BoxState::HBox) => {
                        if s == BoxState::HBox {
                            let text = "\\vsplit needs a \\vbox".into();
                            self.diagnose(Severity::Warning, "misused-command", span, text);
                        }
                        for key in ["marks.split", "disc.split"] {
                            self.set_list_slot(key, Some(Default::default()));
                        }
                        self.fetched.clear();
                        return self.box_end(context, BoxState::Void, [Dim::ANY; 3]);
                    }
                    _ => BoxState::Unknown,
                };
                // tex.web §§ 970-977: a vbox of one line or nothing has no breakpoint but its end,
                // so `vert_break` splits all of it off, packed to the requested height; the register is void.
                let max = self.dimen_parameter("splitmaxdepth").known();
                // § 970: a page whose first box follows a whatsit breaks at
                // its `\topskip` glue when that box does not fit: only what
                // came before splits off.
                let lead = n.map(|k| self.box_fact(k, "lead"));
                let calm = self.box_calm(n);
                // §§ 977-979: a recorded list splits as TeX splits it; etex.ch
                // sets the split marks and discards anew at each split.
                let list = n.and_then(|k| crate::engine::linebreak::vlist(self.box_fact_slot(k, "vl")));
                let (top, saving) = (self.glue_parameter("splittopskip"), self.int_parameter("savingvdiscards"));
                let parts = match (&list, to, max, top, saving) {
                    // A vbox of one line or nothing splits below, keeping what it knows of the line.
                    (Some((items, _)), Some(h), Some(m), Some(top), Some(_))
                        if real == Some(BoxState::VBox)
                            && line.is_none()
                            && !crate::engine::linebreak::folded(items) =>
                    {
                        // A page that stands for several of TeX's holds a column's worth on each:
                        // what is split off for it is all there is.
                        let reach = if self.page_holds_several() { crate::engine::value::MAX_DIMEN } else { h };
                        let (parts, infinite) = crate::engine::linebreak::vsplit_list(items, reach, m, top);
                        // pdfTeX manual, "\\ignoreprimitiveerror": 1 makes a warning of this error alone.
                        if infinite > 0 && self.int_parameter("ignoreprimitiveerror").is_none_or(|v| v & 1 == 0) {
                            let message = "Infinite glue shrinkage found in box being split";
                            self.diagnose(Severity::Warning, "infinite-shrinkage", span, message.into());
                        }
                        Some((parts, h, m))
                    }
                    _ => None,
                };
                if let (Some(([head, rest, disc], h, m)), Some((_, texts))) = (parts, list) {
                    let value = |l: &Vec<_>| Some((Rc::from(l.as_slice()), texts.clone()));
                    self.set_list_slot("marks.split", value(&head).map(|l| crate::engine::linebreak::marks(l, true)));
                    self.set_list_slot("disc.split", value(&disc).filter(|_| saving > Some(0)).or(value(&vec![])));
                    self.box_changed(n, BoxState::Void);
                    // What `\unvbox` of a part gives back (§ 1110): its first box's height and natural size.
                    let first = |l: &[crate::engine::linebreak::Kp]| {
                        let h = l.iter().find_map(|k| {
                            if let crate::engine::linebreak::Kp::Box { h, .. } = k { Some(*h) } else { None }
                        });
                        Dim::exact(h.unwrap_or(0))
                    };
                    if !rest.is_empty() {
                        self.box_changed(n, BoxState::VBox);
                        let dims = crate::engine::linebreak::vpack(&rest, crate::engine::value::MAX_DIMEN);
                        self.set_box_dims(n, dims.map(Dim::exact));
                        self.set_box_natural(n, first(&rest), [dims[1], dims[2]].map(Dim::exact));
                        self.set_box_slot(n, "vl", crate::engine::linebreak::list_value(value(&rest)));
                        self.set_box_list(n, &rest);
                    }
                    self.fetched.clear();
                    let [w, x, d] = crate::engine::linebreak::vpack(&head, m);
                    self.set_badness(Some(self.pack_badness(&head, x, h)));
                    self.box_end(context, BoxState::VBox, [w, h, d].map(Dim::exact));
                    self.carry_last(
                        context,
                        ([Last::UNKNOWN; TAIL], true, [0; 2], Breaks::default(), Default::default(), Vec::new()),
                    );
                    if let BoxContext::Set { register, .. } = context {
                        let [_, x, d] = crate::engine::linebreak::vpack(&head, crate::engine::value::MAX_DIMEN);
                        self.set_box_natural(register, first(&head), [x, d].map(Dim::exact));
                        self.set_box_slot(register, "vl", crate::engine::linebreak::list_value(value(&head)));
                        self.set_box_list(register, &head);
                        // § 970: a part of whatsits and marks alone holds no box.
                        if head.iter().all(|k| k.moves_out() || *k == crate::engine::linebreak::Kp::Whatsit) {
                            self.set_box_line(register, None);
                        }
                    }
                    return;
                }
                self.set_list_slot("marks.split", None);
                self.set_list_slot("disc.split", None);
                // §§ 972-974: with no forced break, a split to `\maxdimen`
                // and `\splitmaxdepth` that large finds no prefix too full
                // (sums stay within `\maxdimen`), so the list's end, at the
                // eject cost, wins: all of it splits off.
                let max_dimen = crate::engine::value::MAX_DIMEN;
                if calm && real == Some(BoxState::VBox) && to.zip(max).is_some_and(|(h, m)| h.min(m) >= max_dimen) {
                    let mut last = self.box_kept(n);
                    // § 968: the split drops what stood before the first box.
                    last.5.clear();
                    self.box_changed(n, BoxState::Void);
                    self.fetched.clear();
                    self.set_badness(None);
                    self.box_end(context, BoxState::VBox, [dims[0], Dim::exact(max_dimen), Dim::ANY]);
                    return self.carry_last(context, last);
                }
                if let (BoxState::Unknown, Some(Value::Dimen(top)), Some(h)) = (state, lead, to)
                    && real == Some(BoxState::VBox)
                    && h < top
                {
                    self.set_badness(Some(if h > 0 { 10000 } else { 0 }));
                    self.box_changed(n, BoxState::Unknown);
                    self.fetched.clear();
                    self.box_end(context, BoxState::VBox, [Dim::exact(0), Dim::exact(h), Dim::exact(0)]);
                    if let BoxContext::Set { register, .. } = context {
                        self.set_box_line(register, None);
                    }
                    return;
                }
                // a line of unknown size splits as an unknown list does
                let sized = |l: Option<Line>| match l {
                    Some((w, h, d, ..)) => Some(Some((w, h.known()?, d.known()?))),
                    None => Some(None),
                };
                if let (BoxState::Unknown, Some(whole), Some(h), Some(max)) = (state, line, to, max)
                    && let Some(line) = sized(whole)
                    && real == Some(BoxState::VBox)
                    // The list splits, not its packing: a box packed to
                    // another height (`\box255`) splits alike.
                    && [dims[0], dims[2]] == line.map_or([Dim::exact(0); 2], |(w, _, d)| [w, d].map(Dim::exact))
                {
                    let (w, d) = line.map_or((0, 0), |(w, _, d)| (w, d));
                    let d = if d > max { max.max(0) } else { d };
                    // tex.web §§ 674, 676: a line with no glue, packed to `h`,
                    // is underfull or overfull past any stretch or shrink.
                    let x = line.map_or(0, |(_, natural, _)| h - natural);
                    let badness = match x.signum() {
                        1 => 10000,
                        -1 => 1_000_000,
                        _ => 0,
                    };
                    self.set_badness(Some(badness));
                    self.box_changed(n, BoxState::Void);
                    self.fetched.clear();
                    self.box_end(context, BoxState::VBox, [Dim::exact(w.max(0)), Dim::exact(h), Dim::exact(d)]);
                    if let BoxContext::Set { register, .. } = context {
                        self.set_box_line(register, whole);
                    }
                    return;
                }
                let breaks = self.box_breaks(n).rest();
                self.box_changed(n, BoxState::Unknown);
                if calm {
                    self.set_box_calm(n);
                }
                self.set_box_breaks(n, &breaks);
                self.fetched.clear();
                self.set_badness(None);
                // tex.web § 977: what is left keeps part of the material and
                // gains `\splittopskip` at its top, packed to its natural size.
                let top = self.glue_parameter("splittopskip").map_or(Dim::ANY, |g| Dim::exact(g.width.max(0)));
                let left = dims[1].extended_by(dims[2]).extended_by(top);
                if !left.is_any() {
                    self.set_box_dims(n, [Dim::ANY, Dim::range(0, left.hi), Dim::ANY]);
                }
                // The part split off is packed to the height asked for, its
                // depth at most `\splitmaxdepth`.
                let ht = to.map_or(Dim::ANY, Dim::exact);
                let dp = max.map_or(Dim::ANY, |m| Dim::range(Dim::ANY.lo, m));
                let state = if real == Some(BoxState::VBox) { BoxState::VBox } else { state };
                // § 976, of the items before the break.
                self.shrinks_error(shrinks.perhaps(), "in box being split");
                self.box_end(context, state, [Dim::ANY, ht, dp]);
                // § 973: `vert_break` stops at the first forced break.
                return self.carry_last(
                    context,
                    ([Last::UNKNOWN; TAIL], true, [0; 2], Breaks::default(), Default::default(), Vec::new()),
                );
            }
            BoxCmd::HBox => {
                // A box appended to a vertical list may take `\vadjust`
                // material with it.
                let code = match context {
                    BoxContext::Direct | BoxContext::Shift(_) => {
                        self.mode.test(Modes::ANY_VERTICAL).map(|v| if v { group::ADJUSTED_HBOX } else { group::HBOX })
                    }
                    _ => Some(group::HBOX),
                };
                (code, Modes::RESTRICTED_HORIZONTAL)
            }
            BoxCmd::VBox => (Some(group::VBOX), Modes::INTERNAL_VERTICAL),
            BoxCmd::VTop => (Some(group::VTOP), Modes::INTERNAL_VERTICAL),
            BoxCmd::VCenter => (Some(group::VCENTER), Modes::INTERNAL_VERTICAL),
        };
        let direction = self.out.plugins.engine.has_luatex().then(|| self.scan_box_direction(span));
        let to = self.scan_spec();
        self.open_list(code, modes, 0, span);
        if let Some(direction) = direction {
            self.begin_box_direction(direction);
        }
        // An hbox's items: its badness sums them (§ 658), `\unhbox` puts them back (§ 1110).
        if modes == Modes::RESTRICTED_HORIZONTAL
            && let Some(n) = &mut *self.natural
        {
            n.para.items = Some(0);
        }
        let mut nest = self.env.nest().expect("the box's group is open");
        nest.to = to;
        // a box of a set width in the line: what a view sets as that wide (a `\numberline`)
        if matches!(context, BoxContext::Direct)
            && code == Some(group::HBOX)
            && let Packing::To(width) = to
            && let Some(width) = width.known()
        {
            crate::analysis::observe::align(self, crate::analysis::facts::Align::BoxTo(width));
        }
        match context {
            BoxContext::Set { register, global, within } => nest.target = Some((register, global, within)),
            BoxContext::Direct => nest.placed = true,
            BoxContext::Shift(shift) => {
                nest.placed = true;
                nest.shift = shift;
            }
            // tex.web § 1078: the leader box itself goes on no list, but
            // the list's packing counts its size (§§ 656, 671).
            BoxContext::Leaders => nest.part = LEADERS,
            BoxContext::Ship => nest.part = SHIPPED,
        }
        self.env.set_nest(nest);
        if modes == Modes::INTERNAL_VERTICAL {
            self.normal_paragraph(true);
            self.insert_every("everyvbox", span);
        } else {
            self.insert_every("everyhbox", span);
        }
    }
}
