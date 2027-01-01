//! Material scans and alignments.

use super::*;
use crate::code::Code;

const V_READ: i64 = 2;

/// No width TeX makes: a row of an alignment not ended yet.
const ROW_WIDTH: Scaled = -crate::engine::value::MAX_DIMEN - 1;

impl Machine<'_> {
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
            Material::Glyph => match self.current_font().and_then(|font| self.font_native(font)) {
                Some(false) => {
                    let text = "Cannot use \\XeTeXglyph with a font that is no OpenType or AAT font".into();
                    self.diagnose(Code::IllegalInMode, span, text);
                }
                _ => {
                    let g = self.scan_int();
                    self.append_glyph(g);
                }
            },
            // tex.web § 1110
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
                // tex.web § 1110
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
                let state = self.fetch_box(n, if take { Fetch::Take } else { Fetch::Copy });
                self.unpackage_shrinks(state, shrinks, list.as_ref());
                if state != BoxState::Void && !calm && self.list_kind() != Some(true) {
                    *self.material |= BREAKS;
                }
                let ranges = std::mem::take(&mut self.fetched);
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
                    // tex.web § 1005
                    let length = self.page_length();
                    self.moved_onto_page();
                    match list {
                        Some(list) => {
                            self.set_page_length(length);
                            self.page_gives_list(Some(&list));
                            self.page_resumes(list, span);
                        }
                        None => {
                            self.page_gives(None);
                            self.replay_forced(&forced, false)
                        }
                    }
                } else if self.mode == Modes::VERTICAL
                    && state == BoxState::VBox
                    && let Some(list) = list.clone()
                    && self.page_recorded()
                {
                    let length = self.page_length();
                    self.moved_onto_page();
                    self.set_page_length(length);
                    self.page_gives_list(Some(&list));
                    self.page_resumes(list, span);
                } else if let (BoxState::VBox, true, Some(line)) = (state, empty, line)
                    && dims[0] == Dim::exact(line.map_or(0, |(w, ..)| w.max(0)))
                {
                    // tex.web § 1110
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
                    // tex.web § 970
                    self.append_item(Item::Zero);
                } else if state != BoxState::Void {
                    let breaks = *self.material & BREAKS;
                    let base = *self.natural;
                    let boxed = base.and_then(|n| n.boxed_since_break());
                    if self.mode == Modes::VERTICAL {
                        self.page_gives_list(list.as_ref());
                    } else if state == BoxState::VBox && self.output_active() {
                        self.output_gives_list(n, list.as_ref());
                    }
                    self.unpackage(state, dims, first, solid, list.clone());
                    if calm {
                        *self.material = *self.material & !BREAKS | breaks;
                    }
                    // tex.web § 1110
                    if state == BoxState::VBox
                        && self.list_kind() == Some(false)
                        && !matches!(last, Last::Unknown(_))
                        && let Some(n) = &mut *self.natural
                    {
                        n.tail[0] = last;
                    }
                    let horizontal = self.list_kind() == Some(true);
                    // tex.web § 1110
                    if (state == BoxState::HBox && horizontal || state == BoxState::VBox && !horizontal)
                        && solid != Some(0)
                        && let Some(n) = &mut *self.natural
                    {
                        match first.zip(solid) {
                            Some(_) if state == BoxState::HBox => n.tail[0] = last,
                            _ => (n.tail, n.below, n.undo) = (tail, None, [None; TAIL]),
                        }
                        n.ligature = ligature.and_then(|l| u32::try_from(l).ok());
                    }
                    // tex.web § 1110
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
                            // tex.web § 1000
                            self.freeze_page(boxes > 0);
                        } else {
                            n.forced = base.map_or(n.forced, |n| n.forced);
                            n.forced.append(&forced, boxed);
                        }
                    }
                    if let (Some(row), BoxState::HBox, true, Some(n)) = (row, state, horizontal, &mut *self.natural) {
                        n.unpacked_row(row);
                    }
                }
            }
            // tex.web § 463
            Material::Rule { shown } => {
                let [width, height, depth] = self.scan_rule_spec();
                // tex.web § 1056
                let item = match self.list_kind() {
                    Some(true) => Item::Rule { width: Some(width.unwrap_or(Some(DEFAULT_RULE))), height, depth },
                    None if self.mode.within(Modes::ANY_MATH) => {
                        Item::Rule { width: Some(width.unwrap_or(Some(DEFAULT_RULE))), height, depth }
                    }
                    // tex.web § 463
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
                if self.mode.meets(Modes::ANY_HORIZONTAL) && glue.width.lo > 0 {
                    self.note_text(' ', span);
                }
                if let Some(g) = glue.glue() {
                    crate::analysis::observe::glue(self, g, self.mode.meets(Modes::ANY_VERTICAL));
                }
                // The scan of the glue has the last word on it.
                let own = std::mem::take(&mut self.scratch.own_glue) && glue.glue() == Some(Default::default());
                self.append_item(Item::Glue(Dim::range(glue.width.lo, glue.width.hi), Some(glue)));
                if own
                    && let Some(mut n) = *self.natural
                    && let Some((k, before)) = self.kp_last(n.para.items)
                    && k == crate::engine::linebreak::Kp::glue(Default::default())
                {
                    n.para.items = Some(before);
                    self.kp_push(&mut n.para.items, crate::engine::linebreak::Kp::OWN_ZERO);
                    *self.natural = Some(n);
                }
            }
            // tex.web § 1060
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
            Material::Ghost => {
                self.next_x_token();
                self.append_item(Item::Unknown);
            }
            Material::Break => self.append_break(span),
            Material::Waiting => {
                let rest = self.list_slot("par.back");
                self.set_list_slot("par.back", Some(Default::default()));
                match rest {
                    Some(rest) => {
                        self.page_gives_list(Some(&rest));
                        self.page_resumes(rest, span)
                    }
                    None => {
                        self.page_gives(None);
                        self.moved_onto_page()
                    }
                }
            }
            Material::Rows { boxed: false, .. } => {
                if !self.output_active() {
                    self.clear_engine("output.unsure");
                }
                self.append_item(Item::Mark(None))
            }
            // tex.web §§ 888, 1110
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
            Material::NoBoundary | Material::Boundary { .. } if self.out.plugins.engine.has_luatex() => {
                if material == (Material::Boundary { number: true }) {
                    self.scan_int();
                }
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
            // tex.web §§ 831, 1117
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
                // tex.web § 1117
                let recorded = self.natural.is_some_and(|n| n.para.items.is_some());
                let pre = if material == Material::Hyphen && recorded { self.hyphen_pre_break() } else { None };
                if let Some(mut n) = *self.natural {
                    n.para.breakpoints = n.para.breakpoints.saturating_add(1);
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
            Material::Align => self.begin_align(span, true),
            Material::Space => {
                self.note_text(' ', span);
                let (width, spec) = self.space_glue(true);
                self.append_item(Item::glue(width, spec));
            }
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
            // tex.web § 1046
            Material::LR => {
                let on = self.mode.within(Modes::ANY_HORIZONTAL) && self.int_parameter("TeXXeTstate").is_some();
                self.append_item(if on { Item::Node(MATH_NODE) } else { Item::Unknown });
            }
        }
    }

    pub(super) fn lr_disabled(&mut self, by: Sym, span: Span) -> bool {
        let off = self.mode.within(Modes::ANY_HORIZONTAL) && self.int_parameter("TeXXeTstate").is_some_and(|s| s <= 0);
        if off {
            self.mode_error(span, format!("Improper \\{}", self.name(self.env.identity(by))));
        }
        off
    }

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

    /// tex.web § 645
    pub(super) fn scan_spec(&mut self) -> Packing {
        // tex.web § 460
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

    /// tex.web § 774, tex.web § 785, tex.web § 799, tex.web § 777
    pub(super) fn begin_align(&mut self, span: Span, vertical: bool) {
        // tex.web § 776
        if self.mode == Modes::DISPLAY_MATH
            && let Some(n) = &mut *self.natural
            && !matches!(n.tail[0], Last::Empty | Last::Unknown(_))
        {
            n.emptied();
            self.mode_error(span, "Improper \\halign inside $$'s".into());
        }
        let to = self.scan_spec();
        let outer = self.env.nest().filter(|n| n.part == DISPLAY).and_then(|n| n.natural);
        let above = outer.map_or(Some(Dim::ANY), |n| n.prev_depth);
        let cells = if vertical { Modes::INTERNAL_VERTICAL } else { Modes::RESTRICTED_HORIZONTAL };
        self.open_list(Some(group::ALIGN), cells, 0, span);
        let mut nest = self.env.nest().expect("the alignment's group is open");
        nest.to = to;
        // tex.web § 775
        if nest.list == Modes::DISPLAY_MATH {
            nest.natural = nest.natural.map(|_| Natural {
                rows: true,
                prev_depth: above,
                para: Para { items: Some(0), ..Para::default() },
                ..Natural::started()
            });
        }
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

    /// tex.web §§ 774, 791
    fn open_entry(&mut self, span: Span) {
        let Some(nest) = self.halign() else { return };
        self.open_group(GroupKind::Simple, span);
        self.env.set_nest(Nest { part: ENTRY, ..nest });
    }

    pub(crate) fn close_entry(&mut self) -> bool {
        let Some(nest) = self.halign().filter(|n| n.part == ENTRY) else { return false };
        let after = self.unsave();
        self.end_direction(&mut { nest });
        self.env.set_nest(Nest { part: 0, ..nest });
        self.unread_all(&after.unwrap_or_default());
        true
    }

    /// tex.web § 791
    pub(crate) fn next_entry(&mut self, span: Span) {
        if self.close_entry() {
            self.open_entry(span);
        }
    }

    pub(super) fn tpl(&mut self, what: &'static str) -> Sym {
        let d = self.tpl_depth();
        self.tpl_name(what, (d, 0), format_args!("{what}.{d}"))
    }

    fn tpl_col(&mut self, what: &'static str, j: impl TryInto<u32> + std::fmt::Display + Copy) -> Sym {
        let d = self.tpl_depth();
        let col = j.try_into().ok().and_then(|j| j.checked_add(1)).unwrap_or(u32::MAX);
        self.tpl_name(what, (d, col), format_args!("{what}.{j}.{d}"))
    }

    fn tpl_depth(&mut self) -> i64 {
        let depth = self.intern_static("\u{4}tpl.depth");
        self.tpl_count(depth)
    }

    fn tpl_count(&mut self, sym: Sym) -> i64 {
        self.split_values(sym, self.read_at);
        match self.env.read_value(sym).map(|b| b.value.clone()) {
            None => 0,
            Some(value) => value.as_int().unwrap_or_else(|| {
                let message = "the alignment's cell is unknown here, read as its first".to_string();
                self.note_gap_with(Code::OpenAlignment, sym, self.read_at, message);
                0
            }),
        }
    }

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

    pub(super) fn tpl_set(&mut self, what: &'static str, value: Value) {
        let sym = self.tpl(what);
        self.env.set_value_in_place(sym, value);
    }

    pub(super) fn align_primitive(&self, token: Token) -> Option<&str> {
        let sym = self.name_of(token)?;
        if self.env.meaning(sym) != Meaning::Primitive(Primitive::Command(crate::engine::builtins::Syntax::Nothing)) {
            return None;
        }
        Some(self.name(self.env.identity(sym))).filter(|n| matches!(*n, "cr" | "crcr" | "span" | "omit"))
    }

    /// tex.web §§ 777-784, tex.web §§ 789-791
    pub(super) fn capture_templates(&mut self, span: Span) -> bool {
        let depth = self.intern("\u{4}tpl.depth");
        let d = self.tpl_count(depth) + 1;
        self.env.set_value(depth, Value::Int(d), false);
        let mut columns: Vec<(Vec<Token>, Vec<Token>, Dim)> = Vec::new();
        let (mut u, mut v, mut sharp) = (Vec::new(), Vec::new(), false);
        // tex.web § 779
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
                    // tex.web § 783
                    self.diagnose(
                        Code::MissingSharp,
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
                self.diagnose(Code::ExtraSharp, t.span, "a template has a second `#`".into());
            } else {
                v.push(t);
            }
        };
        if !ended || columns.is_empty() {
            self.diagnose(Code::FileEnded, span, "the input ended in the alignment's preamble".into());
            return false;
        }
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
            local_col(self, "w", j, Value::Int(-1));
        }
        true
    }

    /// tex.web § 782
    pub(super) fn preamble_token(&mut self) -> Option<Token> {
        loop {
            let t = self.next_token()?;
            if self.align_primitive(t) == Some("span") {
                self.expand_once();
                continue;
            }
            if let Some(sym) = t.cs().or_else(|| self.active_cs(t))
                && self.name(self.env.identity(sym)) == "tabskip"
                && self.env.meaning(sym) == Meaning::Primitive(Primitive::GlueParameter { mu: false })
            {
                // tex.web § 778
                let p = Primitive::GlueParameter { mu: false };
                self.scoped(p, t.span, |m| m.execute_extra(p, sym, t.span));
                continue;
            }
            return Some(t);
        }
    }

    pub(super) fn templated(&mut self) -> bool {
        self.tpl_int("ok") == 1
    }

    /// tex.web § 791, tex.web § 796, 801
    pub(crate) fn template_cell_end(&mut self, token: Token, spans: bool) -> bool {
        if !self.templated() || self.between_rows() {
            return false;
        }
        if self.tpl_int("incell") != 1 {
            self.tpl_fail();
            return false;
        }
        if let Some(base) = self.cell_base.filter(|&base| base != i64::MIN && base != self.align_state) {
            self.align_error(token, self.align_state - base);
            return true;
        }
        let j = self.tpl_int("col");
        // tex.web §§ 791, 1128: `align_state` is 1000000 in the `v` part, so nothing in it ends a cell.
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
            // tex.web § 791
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
        // tex.web § 798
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

    /// tex.web §§ 1046, 1131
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
        self.diagnose(Code::MismatchedGroup, token.span, text);
        self.unread(token);
        match tok {
            Some(tok) => self.unread(Token::new(tok, token.span)),
            None => self.close_group(GroupKind::SemiSimple, token),
        }
        true
    }

    /// tex.web § 1132
    pub(crate) fn cr_inserted(&mut self, token: Token) -> bool {
        let entry = self.halign().is_some_and(|n| n.part == ENTRY) && !self.mode.is_empty() && !self.between_rows();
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
        self.diagnose(Code::MismatchedGroup, token.span, MISSING.into());
        // tex.web § 1127
        let read = i64::from(matches!(token.tok, Tok::Chr(_, Catcode::End)));
        let ends = |base: i64| base != i64::MIN && (-2..=0).contains(&(self.align_state + read - base));
        if !omit && !(before_v && self.cell_base.is_some_and(ends)) {
            return false;
        }
        if self.category_of(token) == Some(Catcode::End) {
            self.unread(token);
        } else {
            // tex.web § 1064
            self.unread(Token::new(Tok::Chr('}', Catcode::End), token.span));
            self.align_state -= 1;
        }
        let cr = self.frozen("cr", Primitive::Command(crate::engine::builtins::Syntax::Nothing), token.span);
        self.unread(cr);
        true
    }

    pub(crate) fn templates_lost(&mut self) -> bool {
        let ok = self.tpl("ok");
        self.env.value(ok) != Value::Int(1)
    }

    /// tex.web §§ 1127-1128
    fn align_error(&mut self, token: Token, open: i64) {
        if open.abs() > 2 {
            return self.misplaced(token);
        }
        let (c, cat) = if open > 0 { ('}', Catcode::End) } else { ('{', Catcode::Begin) };
        self.diagnose(Code::MissingLeftBrace, token.span, format!("missing {c} inserted"));
        self.unread(token);
        self.unread(Token::new(Tok::Chr(c, cat), token.span));
        self.align_state -= open.signum();
    }

    /// tex.web §§ 1128-1129
    pub(super) fn misplaced(&mut self, token: Token) {
        let (code, text) = match token.tok {
            Tok::Cs(by) if self.env.meaning(by) != Meaning::Primitive(Primitive::AlignTab) => {
                (Code::IllegalInMode, format!("Misplaced \\{}", self.name(self.env.identity(by))))
            }
            _ => (Code::MisplacedTab, "an `&` stands where no alignment takes it".into()),
        };
        self.diagnose_as(Severity::Warning, code, token.span, text);
    }

    /// tex.web §§ 347, 357, tex.web § 442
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

    /// tex.web § 793
    pub(super) fn template_of(&mut self, j: i64) -> i64 {
        let (n, p) = (self.tpl_int("n"), self.tpl_int("period"));
        if j < n || p < 0 { j } else { p + (j - p) % (n - p) }
    }

    pub(crate) fn tpl_fail(&mut self) {
        self.cell_base = None;
        self.tpl_set("ok", Value::Int(0));
    }

    /// tex.web § 324
    pub(crate) fn u_part_ended(&mut self, depth: usize) {
        if self.cell_base.is_some() && self.tpl_int("udepth") == depth as i64 {
            self.cell_base = Some(self.align_state);
            self.tpl_set("udepth", Value::Int(0));
        }
    }

    /// tex.web §§ 342, 789: an `&` or `\cr` read at `align_state` zero ends the cell whoever reads it, so a
    /// `\futurelet` sees the `v` part instead. `true` where the token was given back behind it.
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

    pub(crate) fn v_part_read(&mut self) {
        if self.templated() && self.tpl_int("vdone") == 1 {
            self.tpl_set("vdone", Value::Int(V_READ));
        }
    }

    /// tex.web § 780, tex.web § 336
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

    pub(super) fn cell_ender(&self, token: Token) -> bool {
        if matches!(token.tok, Tok::Chr(_, Catcode::Tab)) {
            return true;
        }
        match self.name_of(token) {
            // tex.web § 336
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

    /// tex.web § 791
    pub(crate) fn template_next_cell(&mut self, spans: bool, span: Span) {
        if !self.templated() || self.between_rows() {
            return;
        }
        let j = self.tpl_int("col") + 1;
        if j >= self.tpl_int("n") && self.tpl_int("period") < 0 {
            // tex.web § 792
            self.diagnose(Code::ExtraAlignmentTab, span, "a row has more cells than the preamble has templates".into());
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

    /// tex.web § 785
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

    /// tex.web § 791
    pub(super) fn template_cell_start(&mut self, j: i64, t: Token, fresh: bool) {
        // tex.web § 786
        self.align_cell(false);
        let omit = self.align_primitive(t) == Some("omit");
        // tex.web §§ 324, 788: `align_state` is zero where the `u` part ends, whatever braces it opened (LaTeX's
        // `{\hfil…#` cells).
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
                    // tex.web § 324: the frame's depth sets the base, since the expansion may read past or put back
                    // (siunitx) ([`Machine::u_part_ended`]).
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
        // tex.web § 791: in the `u` list `align_state` is 1000000 (siunitx 3.2 defines `\cr` there).
        let reading_u = !omit && self.tpl_int("udepth") != 0;
        self.cell_base = (!omit).then_some(if reading_u { i64::MIN } else { base });
        self.tpl_set("cdepth", Value::Int(self.env.depth() as i64));
        self.tpl_set("incell", Value::Int(1));
        self.tpl_set("vdone", Value::Int(0));
        // tex.web § 791
        if !fresh {
            return;
        }
        self.end_word();
        let start = self.natural.and_then(|n| n.along.known()).map_or(Value::Unknown, Value::Dimen);
        self.tpl_set("start", start);
        // tex.web § 787
        if let Some(n) = &mut *self.natural {
            n.emptied();
            (n.space_factor, n.ligature) = (Some(1000), None);
        }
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

    pub(super) fn halign(&self) -> Option<Nest> {
        self.env.nest().filter(|n| n.code == Some(group::ALIGN) && n.align.is_some())
    }

    /// tex.web § 785
    pub(crate) fn between_rows(&self) -> bool {
        self.mode == ALIGN_MODES && self.halign().is_some_and(|n| self.list == Self::cells(&n))
    }

    /// tex.web § 786
    pub(super) fn cells(nest: &Nest) -> Modes {
        match nest.align.is_some_and(|a| a.vertical) {
            true => Modes::INTERNAL_VERTICAL,
            false => Modes::RESTRICTED_HORIZONTAL,
        }
    }

    /// tex.web § 774
    pub(super) fn rows(nest: &Nest) -> Modes {
        ALIGN_MODES.without(Self::cells(nest))
    }

    /// tex.web § 785
    pub(super) fn may_peek(&self) -> bool {
        let rows = self.env.nest().filter(|n| n.code == Some(group::ALIGN));
        self.env.in_alignment()
            && (self.mode.is_empty()
                || rows.is_some_and(|n| n.align.is_none() || self.mode.meets(Modes::INTERNAL_VERTICAL)))
    }

    /// tex.web § 785
    pub(crate) fn align_peek(&mut self, p: Primitive, by: Sym) {
        // tex.web § 785
        if p == Primitive::Mode(ModeCmd::NoAlign) || !self.between_rows() || crate::engine::builtins::expandable(p) {
            return;
        }
        if p != Primitive::Command(crate::engine::builtins::Syntax::Nothing)
            || self.name(self.env.identity(by)) != "crcr"
        {
            self.align_cell(false);
        }
    }

    /// tex.web § 785
    pub(crate) fn align_cell(&mut self, tab: bool) {
        if self.between_rows() {
            self.mode = self.list;
        }
        if tab && let Some(mut nest) = self.halign() {
            nest.align = nest.align.map(|a| Align { columns: true, ..a });
            self.env.set_nest(nest);
        }
    }

    /// tex.web §§ 779, 799
    pub(super) fn align_cr(&mut self, crcr: bool, span: Span) -> bool {
        if self.halign().is_none() {
            return false;
        }
        // tex.web § 785
        if !(crcr && self.between_rows()) {
            self.next_entry(span);
            let Some(mut nest) = self.halign() else { return true };
            self.end_row(&mut nest);
            self.env.set_nest(nest);
            self.insert_every("everycr", span);
        }
        true
    }

    /// tex.web §§ 796, 799
    pub(super) fn end_row(&mut self, nest: &mut Nest) {
        self.end_word();
        // tex.web § 799
        *self.material |= MATERIAL | BOXED;
        crate::analysis::observe::align(self, crate::analysis::facts::Align::Row);
        let Some(mut align) = nest.align else { return };
        // tex.web § 796
        let adjusted = self.natural.map_or(Breaks::default(), |n| n.forced);
        let size = self.natural.map_or([Dim::ANY; 3], |n| [n.along, n.height.at_least_zero(), n.depth.at_least_zero()]);
        if align.vertical {
            nest.natural = Some(Natural::any());
            self.mode = ALIGN_MODES;
            *self.natural = Some(Natural::started());
            return;
        }
        match self.templated() {
            true => {
                // tex.web § 799, tex.web § 801
                let [_, h, d] = size;
                let lost = self.natural.is_some_and(|n| n.para.lost);
                let mut sizes = vec![0, h.known().unwrap_or_default(), d.known().unwrap_or_default()];
                let (widths, sum) = self.column_widths(align.tabskip.known());
                sizes.extend(widths);
                align.exact = sum.map(Dim::exact);
                align.widest = Some(Dim::ANY);
                let skips = self.interline();
                // tex.web § 799, tex.web § 796
                let width = sum.and_then(|sum| nest.to.size(Dim::exact(sum)).known());
                let shape = width.filter(|_| h.known().is_some() && d.known().is_some()).map(|width| {
                    sizes[0] = width;
                    self.row_shape(&sizes)
                });
                let shape = shape.filter(|_| self.tpl_int("spanned") == 0);
                let row = match (self.tpl_int("moved"), u16::try_from(self.tpl_int("col") + 1)) {
                    (0, Ok(cols)) => Last::HBox(Some(Row { cols, shape })),
                    (moved, _) => Last::Other.followed_by(Last::of_moved(moved)),
                };
                let spec = nest.natural.and_then(|n| n.above()).and_then(|above| self.interline_spec(above, h));
                let above = nest.natural.and_then(|n| n.above());
                let shrinks = self.interline_shrinks(above, h);
                let mut items = nest.natural.and_then(|n| n.para.items);
                let whole = matches!(row, Last::HBox(_)) && adjusted.is_empty() && !lost;
                match (h.known(), d.known(), above.is_none() || spec.is_some()) {
                    (Some(h), Some(d), true) if whole => {
                        if let Some(glue) = above.and(spec) {
                            self.kp_push(&mut items, crate::engine::linebreak::Kp::glue(glue));
                        }
                        self.kp_push(&mut items, crate::engine::linebreak::Kp::boxed(ROW_WIDTH, h, d));
                    }
                    _ => items = None,
                }
                if let Some(n) = &mut nest.natural {
                    // tex.web § 796
                    let cells = self.natural.map_or(Shrinks::default(), |n| n.shrinks[0]);
                    n.shrinks[0] = n.shrinks[0].and(shrinks).and(cells);
                    n.push_interline(h, spec, skips);
                    n.boxed(false, [None, Some(h), Some(d)], skips);
                    n.unshape_rows();
                    n.pushed(row);
                    n.para.items = items;
                    if lost {
                        n.widen(false);
                    }
                }
            }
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
                    // tex.web § 799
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

    /// tex.web § 806: the rows get their width once all of them are read.
    pub(super) fn widen_rows(&mut self, items: Option<u32>, width: Option<Scaled>) -> Option<u32> {
        use crate::engine::linebreak::Kp;
        let mut list = self.kp_list(items?);
        let row = |k: &Kp| matches!(k, Kp::Box { w: ROW_WIDTH, .. });
        let Some(first) = list.iter().position(row) else { return items };
        let width = width?;
        for k in &mut list[first..] {
            if let Kp::Box { w: w @ ROW_WIDTH, .. } = k {
                *w = width;
            }
        }
        let mut out = Some(0);
        list.into_iter().for_each(|k| self.kp_push(&mut out, k));
        out
    }

    /// tex.web §§ 801-803
    fn column_widths(&mut self, first: Option<Scaled>) -> (Vec<Scaled>, Option<Scaled>) {
        let spans: Vec<(i64, i64, Value)> = (0..self.tpl_int("nspan"))
            .map(|k| {
                let (q, w) = (self.tpl_col("sq", k), self.tpl_col("sw", k));
                let q = self.tpl_count(q);
                (q >> 16, q & 0xffff, self.env.value(w))
            })
            .collect();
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

    /// tex.web §§ 800-812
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

    /// tex.web § 1084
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
                // tex.web § 1079
                Meaning::Primitive(Primitive::Register(crate::engine::tex::RegKind::Box)) => {
                    let n = self.scan_box_number();
                    let dims = self.fetched_dims(n, context);
                    let last = self.box_kept(n);
                    self.scratch.box_ships = context == BoxContext::Ship;
                    let fetched = self.fetch_box(n, Fetch::Take);
                    self.box_end(context, fetched, dims);
                    return self.carry_last(context, last);
                }
                // tex.web § 463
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
                    self.diagnose(Code::MissingBox, span, "a <box> was supposed to be here".into());
                    self.unread(token);
                    return;
                }
            }
        }
    }

    /// tex.web § 1079
    pub(crate) fn begin_box(&mut self, kind: BoxCmd, context: BoxContext, span: Span) {
        let (code, modes) = match kind {
            BoxCmd::Copy => {
                let n = self.scan_box_number();
                let dims = self.fetched_dims(n, context);
                let last = self.box_kept(n);
                self.scratch.box_ships = context == BoxContext::Ship;
                let state = self.fetch_box(n, Fetch::Copy);
                self.box_end(context, state, dims);
                return self.carry_last(context, last);
            }
            // tex.web § 1080
            BoxCmd::LastBox => {
                self.scratch.box_writes_from = None;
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
                    // tex.web § 1091
                    Some(Last::Box) if self.list_kind() == Some(false) => {
                        let mut n = self.natural.expect("tail read");
                        let Some(line @ (w, h, d, _, sum)) = n.line else {
                            *self.natural = None;
                            return self.box_end(context, BoxState::Unknown, [Dim::ANY; 3]);
                        };
                        // tex.web § 1080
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
                        self.scratch.box_ends = self.last_ends(n.para.items);
                        let dims = [n.along, n.height, n.depth];
                        n.along = Dim::exact(0);
                        n.height = Dim::exact(0);
                        n.depth = Dim::exact(0);
                        n.prior = true;
                        n.solid = 0;
                        n.emptied();
                        n.para.items = n.para.items.and(self.list_kind().map(|_| 0));
                        *self.natural = Some(n);
                        self.box_end(context, BoxState::HBox, dims);
                        // `\parindent`'s box: LaTeX puts it back at the end of `\everypar`.
                        if let (BoxContext::Set { register, .. }, (direction, true)) = (context, self.list_direction())
                        {
                            self.note_box_direction(register, direction);
                        }
                        return;
                    }
                    _ => {
                        // tex.web § 1080
                        let open =
                            self.env.nests().rev().flatten().next().is_some_and(|n| n.code == Some(group::NO_ALIGN));
                        // tex.web §§ 809, 811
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
                        use crate::engine::linebreak::Kind;
                        let (kept, line) = match self.natural.map(|n| (n.tail[0], self.kp_last(n.para.items))) {
                            Some((
                                Last::HBox(_) | Last::VBox,
                                Some((crate::engine::linebreak::Kp::Box { chr: None, w, h, d, line, kind, .. }, prev)),
                            )) if taken.is_some() && !matches!(kind, Kind::Lines | Kind::Indented) => {
                                (Some(prev), line.map(|sum| (w, Dim::exact(h), Dim::exact(d), None, Some(sum))))
                            }
                            _ => (None, None),
                        };
                        // tex.web § 1081
                        let sized = match self.natural.and_then(|n| self.kp_last(n.para.items)) {
                            Some((crate::engine::linebreak::Kp::Box { h, d, .. }, _)) if kept.is_some() => {
                                [Dim::ANY, Dim::exact(h), Dim::exact(d)]
                            }
                            _ => [Dim::ANY; 3],
                        };
                        self.scratch.box_ends = self.last_ends(self.natural.and_then(|n| n.para.items));
                        let rest = kept.filter(|_| taken.is_some() && self.list_kind() == Some(false));
                        // The record may lack an item, which the sums of the whole list show.
                        let whole = self.natural.and_then(|n| {
                            let ([_, x, d], _) = self.vlist_size(n.para.items)?;
                            Some(n.along.agrees(x) && n.depth.agrees(d))
                        });
                        let rest = self.vlist_size(rest).filter(|_| whole == Some(true));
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
                            // tex.web § 1080
                            (Some(false), Some(n)) => {
                                // tex.web § 1080
                                match n.undone().filter(|_| taken.is_some()) {
                                    Some(before) => {
                                        (n.along, n.depth, n.first) = before;
                                        // tex.web § 668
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
                                if let Some((size, boxed)) = rest {
                                    n.measured(size, boxed);
                                }
                            }
                            _ => *self.natural = None,
                        }
                        if let (Some((tail, below, row, kind)), Some(n)) = (taken, &mut *self.natural) {
                            (n.tail, n.below) = (tail, below);
                            let dims = match (line, row.and_then(|r| r.shape), cell) {
                                (Some((w, h, d, ..)), ..) => [Dim::exact(w), h, d],
                                (None, None, Some((shape, col))) => self.row_dims(Some(shape), Some(col)),
                                (None, None, None) => sized,
                                (None, shape, _) => self.row_dims(shape, None),
                            };
                            self.box_end(context, kind, dims);
                            // tex.web § 1110
                            if let (Some(line @ (.., sum)), BoxContext::Set { register, .. }) = (line, context) {
                                self.set_box_line(register, Some(line));
                                self.set_box_first(register, sum.map_or(Dim::ANY, Dim::exact));
                            }
                            // tex.web § 799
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
            // tex.web § 977
            BoxCmd::VSplit => {
                let n = self.scan_named(Names::Register, span);
                self.scan_keyword("to");
                let to = self.scan_dimen();
                let line = self.box_line(n);
                let dims = self.box_dims(n);
                let real = n.map(|k| self.box_state(k));
                let [shrinks, _] = self.box_shrinks(n);
                let state = match self.fetch_box(n, Fetch::Split) {
                    // tex.web § 977
                    s @ (BoxState::Void | BoxState::HBox) => {
                        if s == BoxState::HBox {
                            let text = "\\vsplit needs a \\vbox".into();
                            self.diagnose(Code::MisusedCommand, span, text);
                        }
                        for key in ["marks.split", "disc.split"] {
                            self.set_list_slot(key, Some(Default::default()));
                        }
                        self.fetched.clear();
                        return self.box_end(context, BoxState::Void, [Dim::ANY; 3]);
                    }
                    _ => BoxState::Unknown,
                };
                // tex.web §§ 970-977
                let max = self.dimen_parameter("splitmaxdepth").known();
                // tex.web § 970
                let lead = n.map(|k| self.box_fact(k, "lead"));
                let calm = self.box_calm(n);
                // tex.web §§ 977-979
                let list = n.and_then(|k| crate::engine::linebreak::vlist(self.box_fact_slot(k, "vl")));
                let (top, saving) = (self.glue_parameter("splittopskip"), self.int_parameter("savingvdiscards"));
                let parts = match (&list, to, max, top, saving) {
                    (Some((items, _)), Some(h), Some(m), Some(top), Some(_))
                        if real == Some(BoxState::VBox) && line.is_none() =>
                    {
                        let reach = if self.page_holds_several() { crate::engine::value::MAX_DIMEN } else { h };
                        let split = crate::engine::linebreak::vsplit_list(items, reach, m, top);
                        if split.as_ref().is_some_and(|s| s.1 > 0)
                            && self.int_parameter("ignoreprimitiveerror").is_none_or(|v| v & 1 == 0)
                        {
                            let message = "Infinite glue shrinkage found in box being split";
                            self.diagnose(Code::InfiniteShrinkage, span, message.into());
                        }
                        split.map(|(parts, _)| (parts, h, m))
                    }
                    _ => None,
                };
                if let (Some(([head, rest, disc], h, m)), Some((_, texts))) = (parts, &list) {
                    let value = |l: &Vec<_>| Some((Rc::from(l.as_slice()), texts.clone()));
                    self.set_list_slot("marks.split", value(&head).map(|l| crate::engine::linebreak::marks(l, true)));
                    self.set_list_slot("disc.split", value(&disc).filter(|_| saving > Some(0)).or(value(&vec![])));
                    self.box_changed(n, BoxState::Void);
                    // tex.web § 1110
                    let first = |l: &[crate::engine::linebreak::Kp]| {
                        let first = l.iter().find(|k| k.boxed_item());
                        first.map_or(Dim::exact(0), |k| match k {
                            crate::engine::linebreak::Kp::Box { h, .. } => Dim::exact(*h),
                            _ => Dim::ANY,
                        })
                    };
                    if !rest.is_empty() {
                        self.box_changed(n, BoxState::VBox);
                        // All its `\write`s went with the part split off.
                        self.set_box_slot(n, "wr", Value::Int(0));
                        let dims = crate::engine::linebreak::vpack(&rest, crate::engine::value::MAX_DIMEN);
                        self.set_box_dims(n, dims);
                        self.set_box_natural(n, first(&rest), [dims[1], dims[2]]);
                        self.set_box_slot(n, "vl", crate::engine::linebreak::list_value(value(&rest)));
                        self.set_box_list(n, &rest);
                    }
                    self.fetched.clear();
                    let [w, x, d] = crate::engine::linebreak::vpack(&head, m);
                    self.set_badness(x.known().and_then(|x| self.pack_badness(&head, x, h)));
                    self.box_end(context, BoxState::VBox, [w, Dim::exact(h), d]);
                    self.carry_last(
                        context,
                        ([Last::UNKNOWN; TAIL], true, [0; 2], Breaks::default(), Default::default(), Vec::new()),
                    );
                    if let BoxContext::Set { register, .. } = context {
                        let [_, x, d] = crate::engine::linebreak::vpack(&head, crate::engine::value::MAX_DIMEN);
                        self.set_box_natural(register, first(&head), [x, d]);
                        self.set_box_slot(register, "vl", crate::engine::linebreak::list_value(value(&head)));
                        self.set_box_list(register, &head);
                        // tex.web § 970
                        if head.iter().all(|k| k.moves_out() || *k == crate::engine::linebreak::Kp::Whatsit) {
                            self.set_box_line(register, None);
                        }
                    }
                    return;
                }
                // tex.web §§ 972-974: with no forced break and both limits `\maxdimen`, the end of the list wins, so
                // all splits off.
                let max_dimen = crate::engine::value::MAX_DIMEN;
                self.set_list_slot("marks.split", None);
                self.set_list_slot("disc.split", None);
                if calm && real == Some(BoxState::VBox) && to.zip(max).is_some_and(|(h, m)| h.min(m) >= max_dimen) {
                    let mut last = self.box_kept(n);
                    // tex.web § 968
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
                    // All its `\write`s went with the part split off.
                    self.set_box_slot(n, "wr", Value::Int(0));
                    self.fetched.clear();
                    self.box_end(context, BoxState::VBox, [Dim::exact(0), Dim::exact(h), Dim::exact(0)]);
                    if let BoxContext::Set { register, .. } = context {
                        self.set_box_line(register, None);
                    }
                    return;
                }
                let sized = |l: Option<Line>| match l {
                    Some((w, h, d, ..)) => Some(Some((w, h.known()?, d.known()?))),
                    None => Some(None),
                };
                if let (BoxState::Unknown, Some(whole), Some(h), Some(max)) = (state, line, to, max)
                    && let Some(line) = sized(whole)
                    && real == Some(BoxState::VBox)
                    && [dims[0], dims[2]] == line.map_or([Dim::exact(0); 2], |(w, _, d)| [w, d].map(Dim::exact))
                {
                    let (w, d) = line.map_or((0, 0), |(w, _, d)| (w, d));
                    let d = if d > max { max.max(0) } else { d };
                    // tex.web §§ 674, 676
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
                // All its `\write`s went with the part split off.
                self.set_box_slot(n, "wr", Value::Int(0));
                if calm {
                    self.set_box_calm(n);
                }
                self.set_box_breaks(n, &breaks);
                self.fetched.clear();
                self.set_badness(None);
                // tex.web § 977
                let top = self.glue_parameter("splittopskip").map_or(Dim::ANY, |g| Dim::exact(g.width.max(0)));
                let left = dims[1].extended_by(dims[2]).extended_by(top);
                if !left.is_any() {
                    self.set_box_dims(n, [Dim::ANY, Dim::range(0, left.hi), Dim::ANY]);
                }
                let ht = to.map_or(Dim::ANY, Dim::exact);
                let dp = max.map_or(Dim::ANY, |m| Dim::range(Dim::ANY.lo, m));
                let state = if real == Some(BoxState::VBox) { BoxState::VBox } else { state };
                // tex.web § 976
                self.shrinks_error(shrinks.perhaps(), "in box being split");
                self.box_end(context, state, [Dim::ANY, ht, dp]);
                // tex.web § 973
                return self.carry_last(
                    context,
                    ([Last::UNKNOWN; TAIL], true, [0; 2], Breaks::default(), Default::default(), Vec::new()),
                );
            }
            BoxCmd::HBox => {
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
        // tex.web § 658, tex.web § 1110
        if modes == Modes::RESTRICTED_HORIZONTAL
            && let Some(n) = &mut *self.natural
        {
            n.para.items = Some(0);
        }
        let mut nest = self.env.nest().expect("the box's group is open");
        nest.to = to;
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
            // tex.web § 1078, tex.web §§ 656, 671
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
