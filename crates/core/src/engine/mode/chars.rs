//! Character settling, italic correction, removing items.

use super::*;

impl Machine<'_> {
    /// `count` characters (at least one) of `chars` (unknown digits), each as wide as the
    /// widest and as narrow as the narrowest, with any kern the font may put around it.
    /// A possible ligature leaves them unmetered.
    pub(super) fn unknown_number_char(
        &mut self,
        c: u32,
        metrics: &crate::engine::tfm::Metrics,
        size: Scaled,
        chars: &str,
        count: (u32, u32),
    ) {
        let mut kern = (0, 0);
        let mut boxes = Vec::new();
        for m in chars.chars().map(u32::from) {
            let hull = metrics
                .char_box(m, size)
                .zip(kern_hull(metrics, m, size, true))
                .zip(kern_hull(metrics, m, size, false));
            let Some(((b, before), after)) = hull else { return self.unmetered_char(c) };
            kern = (kern.0.min(before.0 + after.0), kern.1.max(before.1 + after.1));
            boxes.push(b);
        }
        self.end_word();
        let Some(mut n) = *self.natural else { return };
        let span = |f: fn(&crate::engine::tfm::CharBox) -> Scaled| {
            (boxes.iter().map(f).min().unwrap_or(0), boxes.iter().map(f).max().unwrap_or(0))
        };
        let (w, h, d) = (span(|b| b.width), span(|b| b.height), span(|b| b.depth));
        let sf = n.space_factor;
        let (each, few, many) = ((w.0 + kern.0, w.1 + kern.1), i64::from(count.0), i64::from(count.1));
        let width = Dim::range((each.0 * few).min(each.0 * many), (each.1 * few).max(each.1 * many));
        n.character([width, Dim::range(h.0, h.1), Dim::range(d.0, d.1)]);
        n.para.breakpoints = n.para.breakpoints.saturating_add(count.1);
        n.pushed(Last::Char(None));
        n.space_factor = self.space_factor_after(c, sf);
        *self.natural = Some(n);
    }

    /// `n`'s pending character settled as if any character, or none, came next: its box and
    /// every kern it may get. A path still setting a word joins one whose word ended, without
    /// losing sizes. `n` as it is where the next character may ligature with it, or the font
    /// is unknown. A join reads the fork's bindings (a font keeps its name and size, tex.web
    /// § 1257); one loaded since is absent.
    pub(crate) fn settled_for_join(&mut self, mut n: Natural) -> Natural {
        let Some((font, c)) = n.pending else { return n };
        let Some((metrics, size)) = self.font_metrics(font).zip(self.font_size(font)) else { return n };
        let Some((b, (lo, hi))) = metrics.char_box(c, size).zip(kern_hull(&metrics, c, size, false)) else { return n };
        n.pending = None;
        n.character([Dim::range(b.width + lo, b.width + hi), Dim::exact(b.height), Dim::exact(b.depth)]);
        n.para.items = None;
        // A boundary kern may end the word (tex.web § 1040).
        if n.tail[0] == Last::Char(None) && (lo, hi) == (0, 0) {
            n.tail[0] = Last::Char(Some((font, c)));
        } else if (lo, hi) != (0, 0) {
            n.tail = [Last::UNKNOWN; TAIL];
        }
        n
    }

    /// The current font's metrics are known and lack `c`: TeX sets no node for it (tex.web § 1036
    /// `char_warning`), or the `.notdef` glyph (XeTeX). Whether it does. Math (which has its own check) and
    /// the characters of unknown text are not decided here.
    pub(crate) fn char_lacking(&mut self, c: u32) -> bool {
        // A kanji is set in a font of its own, whose first type has every one without a type.
        if self.mode.within(Modes::ANY_MATH) || crate::engine::kanji::is_code(c.into()) {
            return false;
        }
        let Some(font) = self.current_font() else { return false };
        let absent = match self.native_shaping(font) {
            Some(shaping) => shaping.lacks(c),
            None => match self.char_font(font).0 {
                Some(m) if m.is_empty() => return true,
                m => m.is_some_and(|m| !m.has_char(c)),
            },
        };
        // an unknown character may be one the font has: it stays a hole in the text
        absent && !char::from_u32(c).is_some_and(crate::engine::tex::is_unknown_char)
    }

    /// tex.web §§ 1034-1036: a character the font lacks only adjusts the space factor. The word
    /// before it ends at it, not at the right boundary (§ 1038: the lookahead found a character).
    pub(super) fn missing_char(&mut self, c: u32) {
        if let Some(n) = self.natural.as_mut().filter(|n| n.pending.is_some()) {
            n.no_boundary = true;
        }
        self.end_word();
        let Some(mut n) = *self.natural else { return };
        n.space_factor = self.space_factor_after(c, n.space_factor);
        *self.natural = Some(n);
    }

    /// A character with no metrics: its box widens the list, but
    /// it is still a character node for `\lastskip` and sets the space factor (tex.web § 1034).
    pub(crate) fn unmetered_char(&mut self, c: u32) {
        self.end_word();
        let Some(mut n) = *self.natural else { return };
        let sf = n.space_factor;
        n.widen(true);
        n.space_factor = self.space_factor_after(c, sf);
        // An unknown character may be one the font lacks, or its `\hyphenchar` (§ 1039).
        if char::from_u32(c).is_some_and(crate::engine::tex::is_unknown_char) {
            n.para.breakpoints = u32::MAX;
            n.perhaps(Last::Char(None));
        } else {
            n.pushed(Last::Char(None));
        }
        *self.natural = Some(n);
    }

    /// tex.web § 1034 `adjust_space_factor`.
    pub(super) fn space_factor_after(&mut self, c: u32, sf: Option<i64>) -> Option<i64> {
        let c = char::from_u32(c).unwrap_or('\0');
        let mut code = |c| self.char_code_known(crate::engine::builtins::CodeTable::Space, c);
        // A `\sfcode` satex could not follow, or one of several, leaves the space factor unknown.
        let code = if crate::engine::tex::is_unknown_char(c) {
            let mut codes = crate::engine::tex::unknown_number_chars(c)?.chars().map(code);
            let first = codes.next()??;
            codes.all(|code| code == Some(first)).then_some(first)?
        } else {
            code(c)?
        };
        adjust_space_factor(code, sf)
    }

    /// A dimension parameter as an interval; unset, it is zero (tex.web § 240).
    pub(crate) fn dimen_parameter(&mut self, name: &str) -> Dim {
        let sym = self.intern(name);
        match self.env.value(sym) {
            Value::Dimen(d) => Dim::exact(d),
            Value::Num { quantity: crate::engine::value::Quantity::Dimen, num, .. } => Dim::range(num.lo, num.hi),
            Value::Unknown if self.env.get(sym).is_none() => Dim::exact(0),
            _ => Dim::ANY,
        }
    }

    /// tex.web §§ 1112, 1113 `append_italic_correction`: a kern of the last character's italic
    /// correction, nothing where the tail is no character or ligature. In math it is a kern of 0.
    pub(super) fn italic_correction(&mut self) {
        crate::analysis::observe::close_overhang(self);
        *self.material |= MATERIAL | BOXED;
        self.end_word();
        if self.mode.within(Modes::ANY_MATH) {
            return self.append_item(Item::Kern(Some(0)));
        }
        let Some(n) = *self.natural else { return };
        match n.tail[0] {
            Last::Char(Some((font, c))) => {
                let bx = self.font_size(font).zip(self.font_metrics(font)).and_then(|(z, m)| m.char_box(c, z));
                self.append_item(Item::Kern(bx.map(|b| b.italic)));
            }
            // An unknown italic correction, or a tail that may be a character: the kern is unknown.
            Last::Char(None) | Last::Unknown(_) => self.append_item(Item::Kern(None)),
            // The tail is no character, so `\/` appends nothing.
            _ => {}
        }
    }

    /// tex.web § 1117: the size of `\-`'s pre-break text after the word before it ends,
    /// `Some(None)` for none; `None` where the font or its `\hyphenchar` is not known.
    pub(super) fn hyphen_pre_break(&mut self) -> Option<Option<(Scaled, Scaled, Scaled)>> {
        self.end_word();
        let font = self.current_font()?;
        let (metrics, size, hyph) = self.char_font(font);
        match u32::try_from(hyph.as_int()?) {
            // § 582 `new_character`: a character the font lacks is no node.
            Ok(c) => Some(metrics?.char_box(c, size?).map(|b| (b.width, b.height.max(0), b.depth.max(0)))),
            Err(_) => Some(None),
        }
    }

    /// The word ends: its last character is settled and meets the font's right boundary
    /// character (tex.web § 1038 `wrapup`), unless a `\noboundary` came.
    pub(crate) fn end_word(&mut self) {
        // No look: whether a word waits is what a kept effect always needs (its stand's `word`).
        if self.natural.peek().as_ref().is_none_or(|n| n.pending.is_none()) {
            return;
        }
        self.list_op(None);
    }

    /// [`Machine::end_word`] where a word waits.
    pub(crate) fn word_ended(&mut self) {
        let Some((font, c)) = self.natural.peek().as_ref().and_then(|n| n.pending) else { return };
        // The font is read once for the settling and the boundary.
        let (metrics, size, hyph) = self.char_font(font);
        self.settle_char(metrics.as_ref().zip(size).map(|(m, z)| (font, m, z, Some(&hyph))));
        let Some(n) = self.natural.as_mut() else { return };
        if std::mem::take(&mut n.no_boundary) {
            return;
        }
        let step = metrics
            .zip(size)
            .and_then(|(m, z)| Some((m.boundary_char()?, m, z)))
            .and_then(|(b, m, z)| m.lig_kern(c, b, z));
        if let Some(crate::engine::tfm::LigKern::Kern(k)) = step {
            let mut items = n.para.items;
            self.kp_push(&mut items, crate::engine::linebreak::Kp::Kern { w: k, explicit: false });
            let Some(n) = self.natural.as_mut() else { return };
            n.para.items = items;
        }
        let Some(n) = self.natural.as_mut() else { return };
        match step {
            Some(crate::engine::tfm::LigKern::Kern(k)) => {
                n.along = n.along.extended_by(Dim::exact(k));
                n.pushed(Last::Kern(k));
            }
            // A ligature with the boundary changes the word's last node in
            // a way not followed: its size and tail are not known.
            Some(crate::engine::tfm::LigKern::Lig { .. }) => {
                let sf = n.space_factor;
                n.para.items = None;
                n.widen(true);
                n.space_factor = sf;
                n.tail = [Last::UNKNOWN; TAIL];
                n.ligature = None;
            }
            None => {}
        }
    }

    /// The character not yet counted goes onto the list: its box is added
    /// and `\/` can read its italic correction. `known`: what the caller just read of a font (its
    /// metrics, size and `\hyphenchar`): a character in it reads none of that again.
    pub(super) fn settle_char(
        &mut self,
        known: Option<(u32, &Rc<crate::engine::tfm::Metrics>, Scaled, Option<&Value>)>,
    ) {
        if self.native_settle(true) {
            return;
        }
        // The list is changed in place: a copy of it is large.
        let Some((font, c)) = self.natural.as_ref().and_then(|n| n.pending) else { return };
        let known = known.filter(|k| k.0 == font);
        let (metrics, size, read) = match known {
            Some((_, m, z, h)) => (Some(m.clone()), Some(z), h.cloned()),
            None => {
                let (m, z, h) = self.char_font(font);
                (m, z, Some(h))
            }
        };
        let Some(&Natural { ligature, para: Para { items, .. }, .. }) = self.natural.as_ref() else { return };
        let mut items = items;
        let found = metrics.zip(size).and_then(|(m, z)| m.char_box(c, z));
        if let Some(b) = found {
            let lig = ligature.unwrap_or(crate::engine::linebreak::LIG_OPEN);
            self.kp_push(
                &mut items,
                crate::engine::linebreak::Kp::Box {
                    w: b.width,
                    h: b.height,
                    d: b.depth,
                    chr: Some((font, c)),
                    lig,
                    line: None,
                    kind: Default::default(),
                },
            );
            // tex.web § 1039: an empty discretionary follows `\hyphenchar`.
            let hyph = match read {
                Some(h) => h,
                None => self.font_field(font, "hyphenchar"),
            };
            match hyph {
                Value::Int(h) if h == i64::from(c) => {
                    self.kp_push(&mut items, crate::engine::linebreak::Kp::Disc(None, 0, None))
                }
                Value::Int(_) => {}
                _ => items = None,
            }
        }
        let Some(n) = self.natural.as_mut() else { return };
        n.pending = None;
        match found {
            Some(b) => {
                n.character([b.width, b.height, b.depth].map(Dim::exact));
                n.para.items = items;
                if n.tail[0] == Last::Char(None) {
                    n.tail[0] = Last::Char(Some((font, c)));
                }
            }
            None => {
                n.character([Dim::ANY; 3]);
                n.para.items = None;
            }
        }
    }

    /// `\unskip`, `\unkern` or `\unpenalty` (tex.web § 1105) take away a last item of their
    /// own kind, which is not told apart here. Before primitive `p`, the last item of the main
    /// vertical list is unknown if `p` may put items there other than through
    /// [`Machine::append_item`], or take them away (the page builder may have taken it, § 1105).
    /// Commands that put nothing on the current list leave its tail: `\setbox` (§ 1241), font
    /// and code assignments, messages (§ 1293), pdfTeX's PDF objects and `\immediate` file operations (§ 1375).
    pub(crate) fn appends_nothing(&self, p: crate::engine::builtins::Primitive) -> bool {
        use crate::engine::builtins::{Primitive as P, Syntax as S};
        match p {
            P::Write | P::Command(S::OpenOut | S::CloseOut) => self.prefixes.immediate,
            P::Command(
                S::SetBox
                | S::Interaction(_)
                | S::Token
                | S::Internal
                | S::FamilyFont
                | S::CopyFont { .. }
                | S::FontExpand
                | S::ReadLine
                | S::Font { .. }
                | S::FontText
                | S::PdfCatalog
                | S::PdfOutline
                | S::TwoTexts
                | S::UMathCharDef { .. }
                | S::SetFontId
                | S::ClearMarks
                | S::CombineToks(_)
                | S::LetCharCode
                | S::Hyphenation { .. }
                | S::Show
                | S::NoEffect,
            ) => true,
            _ => false,
        }
    }

    pub(crate) fn forget_main_tail(&mut self, p: crate::engine::builtins::Primitive) {
        use crate::engine::builtins::Primitive as P;
        // An unknown tail stays so, which a load being recorded still does to a known one.
        let unknown = matches!(self.main_tail.peek(), Last::Unknown(_)) && !self.recording_load();
        if !self.mode.meets(Modes::VERTICAL) || unknown {
            return;
        }
        use crate::engine::tex::RegKind as K;
        // Assignments, groups, messages and what expands put nothing on a list.
        let quiet = crate::engine::builtins::expandable(p)
            || matches!(
                p,
                P::Mode(ModeCmd::Par)
                | P::Def { .. }
                | P::Let { .. }
                | P::Prefix(_)
                | P::BeginGroup
                | P::EndGroup
                | P::Defer(_)
                | P::Allocate(_)
                | P::Register(K::Count | K::Dimen | K::Skip | K::MuSkip | K::Toks)
                | P::RegisterDef(_)
                // `\parshape`, box dimensions, penalty arrays and code tables are assignments (§§ 1242-1248)
                | P::Special(_)
                | P::FontDef
                | P::Arith(_)
                | P::IntegerParameter
                | P::DimenParameter
                | P::GlueParameter { .. }
                | P::TokensParameter
                | P::CatcodeAssign
                | P::CharCode(_)
                | P::Message { .. }
                // streams: `\read` is an assignment (tex.web §§ 1225, 1275)
                | P::OpenIn
                | P::CloseIn
                | P::Read
                | P::Relax
                | P::LastItem(_)
                | P::FontParam(_)
                | P::FontIdent(_)
                | P::IgnoreSpaces
                // `\uppercase` gives tokens back
                | P::CaseShift(_)
                // `\penalty`, `\kern` and `\vskip` append their own item, which sets the tail,
                // and may read the one before (`\vskip-\lastskip`, § 1017).
                | P::Typeset(crate::engine::builtins::Typeset::Number | crate::engine::builtins::Typeset::Dimen)
                // `\lastbox` asks for the tail first
                | P::Mode(ModeCmd::Box(BoxCmd::LastBox))
                | P::Mode(ModeCmd::Vertical(crate::engine::builtins::Material::Glue | crate::engine::builtins::Material::Fil(_)))
            );
        if !quiet && !self.appends_nothing(p) {
            *self.main_tail = Last::UNKNOWN;
            *self.main_depth = Dim::ANY;
        }
    }

    pub(crate) fn remove_item(&mut self, removed: Removed) {
        if removed == Removed::Glue
            && let Some(last) = self.natural.map(|n| n.tail[0])
        {
            if self.shrinks_break() {
                self.uncount_shrink("par.shrink", last);
            }
            let list = usize::from(self.list_kind() == Some(true));
            if let Some(n) = &mut *self.natural {
                n.shrinks[list] = n.shrinks[list].without(last);
            }
        }
        if removed == Removed::Glue {
            let own = self.open_spaces.len() > self.spaces_wait();
            self.taken_space = own.then(|| self.open_spaces.pop()).flatten();
        }
        self.end_word();
        let Some(mut n) = *self.natural else { return };
        // tex.web § 1105 in inline math: a last item of that kind goes, losing the list's size here.
        if self.mode.within(Modes::ANY_MATH) {
            let goes = matches!(
                (removed, n.tail[0]),
                (_, Last::Unknown(_))
                    | (Removed::Glue, Last::Glue(..))
                    | (Removed::Kern, Last::Kern(_))
                    | (Removed::Penalty, Last::Penalty(_))
            );
            if goes {
                *self.natural = None;
            }
            return;
        }
        let horizontal = self.list_kind();
        if removed == Removed::Glue && horizontal == Some(true) && matches!(n.tail[0], Last::Glue(w, ..) if w.lo > 0) {
            crate::analysis::observe::unskip(self);
        }
        self.kp_pop(&mut n.para.items, removed, n.tail[0]);
        let taken = match (removed, n.tail[0]) {
            // The tail is unknown, so what went is too: the size widens.
            (_, Last::Unknown(_)) => {
                match horizontal {
                    // tex.web § 1105: only glue, a kern or a penalty goes, so a horizontal list keeps its height and depth.
                    Some(true) => {
                        n.along = Dim::ANY;
                        n.para.breakpoints = u32::MAX;
                        n.para.awkward = true;
                        n.para.lost |= removed == Removed::Penalty;
                    }
                    Some(h) => {
                        n.widen(h);
                        // A forced break may be what went.
                        n.para.lost |= removed == Removed::Penalty;
                    }
                    None => {
                        *self.natural = None;
                        return;
                    }
                }
                n.tail = [Last::UNKNOWN; TAIL];
                n.held = n.held.saturating_sub(1);
                *self.natural = Some(n);
                return;
            }
            (Removed::Glue, Last::Glue(w, ..)) => w,
            (Removed::Kern, Last::Kern(w)) => Dim::exact(w),
            (Removed::Penalty, Last::Penalty(p)) => {
                // The paragraph's lines were set as if it broke there.
                n.para.lost |= p <= EJECT_PENALTY;
                Dim::exact(0)
            }
            _ => return,
        };
        match horizontal {
            // Discarded after a forced break, so never counted.
            Some(true) if n.para.fresh => {}
            // tex.web § 668: the depth the item before it left is not kept, so a vertical list only widens.
            Some(true) => n.along = n.along.reduced_by(taken),
            // A penalty has no size on a vertical list (tex.web § 668).
            Some(false) if removed == Removed::Penalty => {
                match n.undone() {
                    Some((.., first)) => n.first = first,
                    // it may have been the only item
                    None => n.first.held &= n.held > 1,
                }
            }
            // The glue or kern appended last: the list as it was before.
            Some(false) if let Some(before) = n.undone() => (n.along, n.depth, n.first) = before,
            // § 668: over glue or a kern (penalties between have no size) the depth was zero, so only the width is added.
            Some(false)
                if (n.tail[1..].iter().find(|l| !matches!(l, Last::Penalty(_))))
                    .is_some_and(|l| matches!(l, Last::Glue(..) | Last::Kern(_))) =>
            {
                n.along = n.along.reduced_by(taken)
            }
            _ => {
                n.along = Dim::ANY;
                n.depth = Dim::ANY;
                n.first.held &= n.held > 1;
            }
        }
        if horizontal == Some(true) {
            n.drop_break();
        }
        n.popped();
        // tex.web § 1096: what is left may be a null paragraph again.
        if horizontal == Some(true) && matches!(n.tail[0], Last::Empty | Last::Unknown(_)) {
            n.prior = true;
        }
        *self.natural = Some(n);
    }

    /// `\lastskip`, `\lastkern` or `\lastpenalty` of a list whose last item
    /// is known: zero unless it is of that kind (tex.web § 424).
    pub(crate) fn last_value(&mut self, removed: Removed) -> Option<Value> {
        // Asked on the main list too: once a paragraph ended, what it ends in hangs here.
        let list = *self.natural.end();
        // The main vertical list: its last item, whether or not the page builder took it.
        // A penalty may have been the page break, 10000 (tex.web § 1013): `\lastpenalty` stays unknown.
        if self.mode == Modes::VERTICAL {
            return match (removed, *self.main_tail) {
                (Removed::Penalty, Last::Penalty(_) | Last::Unknown(_)) => None,
                (_, tail) => tail.reads().value(removed),
            };
        }
        let n = list?;
        // tex.web §§ 1034-1036: the word being set is on the list and goes on after the expansion that asks, kerning with its next character.
        let tail = if n.pending.is_some() { Last::Char(None) } else { n.tail[0] };
        tail.reads().value(removed)
    }
}
