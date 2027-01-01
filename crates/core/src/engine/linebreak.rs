//! TeX's line breaker (tex.web §§ 813-890) for paragraphs whose items, metrics and parameters are all known. Others
//! keep the line-count interval of [`crate::engine::mode`].

use crate::analysis::facts::LineEnd;
use crate::analysis::machine::Machine;
use crate::code::Code;
use crate::engine::builtins::CodeTable;
use crate::engine::commands::Key;
use crate::engine::mode::{Dim, Natural};
use crate::engine::tex::Token;
use crate::engine::tfm::LigKern;
use crate::engine::value::{Glue, MAX_DIMEN, Scaled, Value};
pub use satex_tex::engine::linebreak::*;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Arena {
    nodes: crate::fixed::Chunked<(Kp, u32, u32)>,
    chars: crate::fixed::Chunked<u32>,
    index: crate::fixed::SharedMap<(Kp, u32), u32>,
    next: crate::fixed::Chunked<u32>,
    pub(crate) texts: crate::fixed::Chunked<std::rc::Rc<[crate::engine::tex::Token]>>,
    /// The texts by what they hold and where they stand. Behind `texts` after a load.
    #[serde(skip)]
    told: crate::fixed::SharedMap<u64, u32>,
    #[serde(skip)]
    told_to: usize,
}

fn placed_alike(a: &Rc<[Token]>, b: &Rc<[Token]>) -> bool {
    Rc::ptr_eq(a, b) || a.iter().map(|t| t.span).eq(b.iter().map(|t| t.span))
}

impl Arena {
    /// The number of `text`: the one it had where a run before recorded it on this line, so the lists number alike.
    /// Its columns are those of the last record.
    pub(crate) fn text(&mut self, text: Rc<[Token]>) -> u32 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let parts = |text: &[Token]| -> Vec<_> { text.iter().map(|t| (t.tok, t.span.file, t.span.line)).collect() };
        let key = |text: &[Token]| {
            let mut h = DefaultHasher::new();
            parts(text).hash(&mut h);
            h.finish()
        };
        for (i, text) in self.texts.iter_from(self.told_to).enumerate() {
            self.told.insert_mut(key(text), (self.told_to + i) as u32);
        }
        self.told_to = self.texts.len();
        let key = key(&text);
        let same = |t: &u32| parts(&self.texts[*t as usize]) == parts(&text);
        if let Some(t) = self.told.get(&key).copied().filter(same) {
            if !placed_alike(&self.texts[t as usize], &text) {
                self.texts[t as usize] = text;
            }
            return t;
        }
        let t = self.texts.len() as u32;
        self.texts.push(text);
        self.told.insert_mut(key, t);
        self.told_to += 1;
        t
    }

    /// The classes of the marks both hold, at other places here than in `other`.
    pub(crate) fn marks_moved(&self, other: &Arena) -> Vec<i64> {
        let both = self.texts.iter().zip(other.texts.iter()).enumerate();
        let moved: Vec<u32> = both.filter(|(_, (a, b))| !placed_alike(a, b)).map(|(i, _)| i as u32).collect();
        if moved.is_empty() {
            return Vec::new();
        }
        let class = |(k, ..): &(Kp, u32, u32)| match k {
            Kp::Mark(c, t) if moved.contains(t) => Some(*c),
            _ => None,
        };
        let mut all: Vec<i64> = self.nodes.iter().filter_map(class).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// `self` plus the lists `other` adds, or `None` where `other` holds over half of `most` (`limits.list_items`) or
    /// is not `self` grown. The counts of shared lists stay `self`'s.
    pub(crate) fn grown(&self, other: &Arena, most: usize) -> Option<Arena> {
        let same = other.nodes.starts_with(&self.nodes) && other.texts.starts_with(&self.texts);
        (same && other.nodes.len() <= most / 2).then(|| {
            let mut all = other.clone();
            let apart = self.chars.differing(&other.chars, |mine, theirs| mine.is_none() || mine == theirs);
            apart.into_iter().for_each(|i| all.chars[i] = self.chars[i]);
            all
        })
    }

    pub(crate) fn recount(&mut self, mut id: u32, [mine, met, then]: [&Arena; 3], by: i64) {
        while let Some(i) = id.checked_sub(1).map(|i| i as usize) {
            let (Some(&(_, before, _)), Some(&counted)) = (self.nodes.get(i), then.chars.get(i)) else { return };
            let old = mine.chars.get(i).filter(|_| met.chars.get(i) == Some(&counted));
            self.chars[i] = old.copied().unwrap_or_else(|| u32::try_from(i64::from(counted) + by).unwrap_or(counted));
            id = before;
        }
    }

    pub(crate) fn holds(&self, other: &Arena) -> bool {
        self.nodes.starts_with(&other.nodes) && self.texts.starts_with(&other.texts)
    }
}

pub(crate) const LIG_NONE: u32 = 0;

pub(crate) const LIG_OPEN: u32 = u32::MAX;

/// Up to three letter codes below 256, their count in the top byte.
pub(crate) fn lig_letter(had: u32, c: u32) -> u32 {
    let n = had >> 24;
    if had == LIG_OPEN || n >= 3 || c > 255 {
        return LIG_OPEN;
    }
    (had & 0xff_ffff) | c << (8 * n) | (n + 1) << 24
}

pub(crate) fn letters(c: u32, lig: u32) -> Option<Vec<u32>> {
    match lig {
        LIG_NONE => Some(vec![c]),
        LIG_OPEN => None,
        l => Some((0..l >> 24).map(|i| l >> (8 * i) & 0xff).collect()),
    }
}

const AWFUL: i64 = 0o7777777777;

pub(crate) const DECENT: u8 = 2;

const DEPLORABLE: i64 = 100000;

impl Machine<'_> {
    pub(crate) fn kp_last(&self, items: Option<u32>) -> Option<(Kp, u32)> {
        let id = items.filter(|&i| i > 0)?;
        let &(item, prev, _) = self.kp.nodes.get(id as usize - 1)?;
        Some((item, prev))
    }

    pub(crate) fn kp_push(&mut self, items: &mut Option<u32>, item: Kp) {
        let Some(prev) = *items else { return };
        // whatsits after whatsits are still "whatsits, if anything"
        let zero = |k: &Kp| matches!(k, Kp::Loose { of: Loose::Zero, .. });
        if zero(&item) && self.kp_last(*items).is_some_and(|(last, _)| zero(&last)) {
            return;
        }
        let chars = self.out.facts.text.at.len() as u32;
        let a = &mut self.kp;
        let Some(len) = (prev == 0).then_some(0).or_else(|| a.nodes.get(prev as usize - 1).map(|n| n.2)) else {
            *items = None;
            return;
        };
        let full = a.nodes.len() >= self.cfg.limits.list_items;
        if full || len as usize >= self.cfg.limits.paragraph_items {
            let key = if full { "list_items" } else { "paragraph_items" };
            self.limit_reached(key, self.position_span());
            *items = None;
            return;
        }
        let next = a.nodes.len() as u32 + 1;
        if a.next.len() < next as usize {
            a.next.resize(next as usize, 0);
        }
        let hint = a.next[prev as usize];
        let id = match hint.checked_sub(1).map(|h| a.nodes[h as usize]) {
            Some((k, p, _)) if k == item && p == prev => hint,
            _ => {
                let id = match a.index.get(&(item, prev)) {
                    Some(&id) => id,
                    None => {
                        a.index.insert_mut((item, prev), next);
                        a.nodes.push((item, prev, len + 1));
                        a.chars.push(0);
                        a.next.push(0);
                        next
                    }
                };
                a.next[prev as usize] = id;
                id
            }
        };
        if a.chars[id as usize - 1] != chars {
            a.chars[id as usize - 1] = chars;
        }
        *items = Some(id);
    }

    /// tex.web §§ 656-657
    pub(crate) fn kp_glue(items: &[Kp]) -> Option<[[Scaled; 4]; 2]> {
        if items.iter().any(|k| k.loose()) {
            return None;
        }
        let mut total = [[0; 4]; 2];
        for k in items {
            if let Kp::Glue { st, sto, sh, sho, .. } = *k {
                total[0][usize::from(sto.min(3))] += st;
                total[1][usize::from(sho.min(3))] += sh;
            }
        }
        Some(total.map(|t| t.map(|s| Scaled::from(s as i32))))
    }

    pub(crate) fn kp_pop(
        &mut self,
        items: &mut Option<u32>,
        removed: crate::engine::mode::Removed,
        last: crate::engine::mode::Last,
    ) {
        use crate::engine::mode::{Last, Removed};
        let Some((k, prev)) = self.kp_last(*items) else { return };
        let hit = matches!(
            (removed, last),
            (Removed::Glue, Last::Glue(..))
                | (Removed::Kern, Last::Kern(_))
                | (Removed::Penalty, Last::Penalty(_))
                | (_, Last::Unknown(_))
        );
        if hit {
            *items = match (last, k) {
                (Last::Glue(w, ..), Kp::Glue { w: v, .. }) if w.known() == Some(v) => Some(prev),
                (Last::Kern(w), Kp::Kern { w: v, .. }) | (Last::Penalty(w), Kp::Penalty(v)) if w == v => Some(prev),
                _ => None,
            };
        }
    }

    fn kp_chars(&self, mut id: u32) -> Vec<u32> {
        let mut out = Vec::new();
        while id > 0 {
            out.push(self.kp.chars[id as usize - 1]);
            id = self.kp.nodes[id as usize - 1].1;
        }
        out.reverse();
        out
    }

    pub(crate) fn kp_list(&self, mut id: u32) -> Vec<Kp> {
        let len = id.checked_sub(1).map_or(0, |i| self.kp.nodes[i as usize].2);
        let mut out = Vec::with_capacity(len as usize);
        while id > 0 {
            let (k, prev, _) = self.kp.nodes[id as usize - 1];
            out.push(k);
            id = prev;
        }
        out.reverse();
        out
    }

    pub(crate) fn kp_held(&self, id: u32) -> Option<Vec<Kp>> {
        (id as usize <= self.kp.nodes.len()).then(|| self.kp_list(id))
    }

    pub(crate) fn kp_listed(&mut self, items: &[Kp], texts: &[Rc<[crate::engine::tex::Token]>]) -> Option<u32> {
        let mut list = Some(0);
        for &k in items {
            let k = self.with_text(k, texts);
            self.kp_push(&mut list, k);
        }
        list
    }

    pub(crate) fn kp_folded(&mut self, id: u32) -> Option<u32> {
        let items = self.kp_list(id);
        let folded = fold_page(&items);
        if folded == items {
            return Some(id);
        }
        let mut list = Some(0);
        folded.into_iter().for_each(|k| self.kp_push(&mut list, k));
        list
    }

    /// tex.web § 879
    fn segment(&self, n: &Natural) -> Option<(Vec<Kp>, usize)> {
        let items = self.kp_list(n.para.items?);
        let start = if n.para.lines == (0, 0) { 0 } else { skip_discardable(&items, 0) };
        let size = Kp::size(&items[start..]);
        let exact = size.iter().all(|x| x.known().is_some()) && !items.iter().any(|k| k.loose());
        (exact && size == [n.along, n.height.at_least_zero(), n.depth.at_least_zero()]).then_some((items, start))
    }

    /// tex.web § 866
    pub(crate) fn stuck_part(&mut self, n: &Natural) -> Option<(Scaled, Scaled)> {
        let p = n.para;
        let spaced = ["pdfadjustinterwordglue", "pdfprependkern", "pdfappendkern"];
        if p.lost
            || p.rough
            || self.breaks_plainly()
            || !self.out.plugins.engine.has_pdftex()
            || !spaced.iter().all(|s| self.int_parameter(s).is_some_and(|v| v <= 0))
        {
            return None;
        }
        let width = self.line_width().known()?;
        let shrink = self.fixed_engine_int("fontexpand")?.clamp(0, 1000);
        let (items, start) = self.segment(n)?;
        let uchyph = self.int_parameter("uchyph")?;
        let (items, ..) = hyphenate(&mut Set(self, p.language), &items, start, uchyph)?;
        let least = |w: Scaled, sh: Scaled, order: u8| (order == 0 || sh == 0).then_some(w - sh).filter(|l| *l >= 0);
        let mut around = 0;
        for (name, on_each) in [("leftskip", true), ("rightskip", true), ("parfillskip", false)] {
            let g = self.glue_parameter(name)?;
            around += least(g.width, g.shrink.amount, g.shrink.order)? * Scaled::from(on_each);
        }
        let (mut widest, mut part, mut chars) = (0, (0, 0), std::collections::BTreeSet::new());
        // tex.web § 882
        let (mut replaced, mut reset) = (0u8, false);
        for (i, k) in items[start..].iter().enumerate() {
            let gone = replaced > 0;
            replaced = replaced.saturating_sub(1);
            let ends = match *k {
                Kp::Box { w: 0.., chr: Some(c), .. } => {
                    chars.insert(c);
                    false
                }
                Kp::Box { w: 0.., h: 0, d: 0, chr: None, .. } if i == 0 && p.lines == (0, 0) => false,
                Kp::Kern { explicit: false, .. } | Kp::Whatsit | Kp::Lang(_) | Kp::Moved(_) | Kp::Mark(..) => false,
                Kp::Kern { w: 0.., .. } | Kp::Penalty(_) => true,
                Kp::Glue { w, sh, sho, .. } => {
                    least(w, sh, sho)?;
                    true
                }
                Kp::Disc(pre, r, post) => {
                    (replaced, reset) = (r, reset || r > 0 || post.is_some());
                    [pre, post].iter().flatten().all(|b| b.0 >= 0).then_some(true)?
                }
                _ => return None,
            };
            match k.width() {
                _ if ends => {}
                w @ 0.. if !gone => part.0 += w,
                0.. => {}
                w => part.1 += w,
            }
            if ends || i + 1 == items.len() - start {
                let at_least = part.0 * (1000 - shrink) / 1000 + part.1;
                (at_least >= 0).then_some(())?;
                (widest, part) = (widest.max(at_least), (0, 0));
            }
        }
        let mut hang = [0; 2];
        let mut fonts = std::collections::BTreeSet::new();
        for (font, c) in chars {
            // tex.web § 903
            let hyphen = fonts
                .insert(font)
                .then(|| self.font_field(font, "hyphenchar").as_int())
                .flatten()
                .and_then(|h| u32::try_from(h).ok());
            let quad = self.font_dimen(font, 6)?.as_dimen().filter(|q| *q >= 0)?;
            for c in [Some(c), hyphen].into_iter().flatten() {
                let codes = if reset { [1000; 2] } else { self.margin_codes(font, c)? };
                hang = [0, 1].map(|side| hang[side].max(quad * codes[side].clamp(0, 1000) / 1000 + 1));
            }
        }
        let excess = widest + around - hang[0] - hang[1] - width;
        (excess > 0).then_some((excess, width))
    }

    /// How a hanging paragraph's lines are set, for the reports: nothing breaks one (tex.web § 848).
    fn record_hang(&mut self) -> Option<()> {
        let indent = self.dimen_parameter("hangindent").known().filter(|&i| i != 0)?;
        self.no_par_shape().then_some(())?;
        let hang = (indent, self.int_parameter("hangafter")?);
        let (width, emergency) =
            (self.dimen_parameter("hsize").known()?, self.dimen_parameter("emergencystretch").known());
        let params = Params::read(width, emergency, self, |m, n| m.int_parameter(n), |m, n| m.glue_parameter(n))?;
        let at = self.out.facts.text.at.len() as u32;
        self.out.facts.text.breaks.push((at, Params { hang, ..params }));
        Some(())
    }

    /// tex.web § 816
    pub(crate) fn break_lines(&mut self, n: &Natural, last: bool) -> Option<(Vec<Broken>, u8)> {
        let p = n.para;
        if p.lost || p.rough && p.lines.1 > 0 {
            return None;
        }
        let first = p.lines == (0, 0);
        if !p.aside {
            self.record_hang();
        }
        let even = self.line_width().known();
        let width = even.or_else(|| self.first_line_width().known().filter(|_| first))?;
        let emergency = self.dimen_parameter("emergencystretch").known();
        let mut params = Params::read(width, emergency, self, |m, n| m.int_parameter(n), |m, n| m.glue_parameter(n))?;
        let skips = [&mut params.left, &mut params.right, &mut params.fill].map(|g| {
            let infinite = g.shrink.order > 0 && g.shrink.amount != 0;
            g.shrink.order *= u8::from(!infinite);
            infinite
        });
        let at = self.out.facts.text.at.len() as u32;
        let breaks = &mut self.out.facts.text.breaks;
        if even.is_some() && !p.aside && breaks.last() != Some(&(at, params)) {
            breaks.push((at, params));
        }
        p.items?;
        // tex.web § 826
        if (skips[0] || skips[1] || last && skips[2])
            && let Some((_, at)) = self.file_call
        {
            let message = "Infinite glue shrinkage found in a paragraph";
            self.diagnose(Code::InfiniteShrinkage, at, message.into());
        }
        let (mut items, start) = self.segment(n)?;
        items.iter_mut().for_each(|k| _ = finite_shrink(k));
        if p.fit == UNFIT && params.dem[1] != 0 {
            return None;
        }
        let fit0 = if p.fit == UNFIT { DECENT } else { p.fit };
        if even.is_none() {
            if no_first_line(items, start, fit0, last, &params) {
                self.build_trie(Value::Int(1));
            }
            return None;
        }
        let chars = self.kp_chars(p.items?);
        let plain = self.margins_at_most(1);
        if !plain && items.iter().any(|k| matches!(k, Kp::Box { kind: Kind::Accent, .. })) {
            return None;
        }
        let margins = if plain { None } else { self.margins(&items) };
        let exact = margins.and_then(|mut m| {
            line_break(items.clone(), start, fit0, last, &params, Some(&mut m), &mut Set(self, p.language))
        });
        let b = match exact {
            Some(b) => b,
            None => {
                let b = line_break(items.clone(), start, fit0, last, &params, None, &mut Set(self, p.language))?;
                if !plain {
                    self.breaks_in_margins(&items, start, fit0, last, &params, p.language, &b)?;
                }
                b
            }
        };
        if b.second {
            self.build_trie(Value::Int(1));
        }
        let text = &self.out.facts.text;
        let lead = |k: &Kp| match *k {
            Kp::Box { chr: Some((_, c)), lig, .. } => letters(c, lig).map(|l| l.len() as u32),
            _ => Some(0),
        };
        let own = || chars.first().zip(items.first()).and_then(|(&c, k)| c.checked_sub(lead(k)?));
        let base = if first { own() } else { text.lines.last().map(|l| l.0) };
        let ends = base.and_then(|base| line_ends(&items, &chars, &b, base, at));
        self.note_line_ends(ends);
        Some((b.lines, b.fit))
    }

    fn font_shapes(&mut self, font: u32) -> Option<Shapes> {
        let size = self.font_size(font)?;
        match self.native_shaping(font) {
            Some(s) => s.per_glyph().then_some(Shapes::Glyphs(s, size)),
            None => Some(Shapes::Tfm(self.font_metrics(font)?, size)),
        }
    }

    /// What the protruding margins and the font expansion of pdfTeX and LuaTeX add to a line, where every code is known.
    fn margins(&mut self, items: &[Kp]) -> Option<Margins> {
        let [protrudes, expands] = self.out.plugins.engine.props().pdf.microtype?;
        let protrudes = self.int_parameter(protrudes)? > 1;
        let expands = self.int_parameter(expands)? > 1;
        let mut m = Margins { luatex: self.out.plugins.engine.has_luatex(), ..Margins::default() };
        let (mut fonts, mut boxed) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
        for k in items {
            let ((font, c), lig) = match *k {
                Kp::Box { chr: Some(c), lig, .. } => (c, lig),
                Kp::Box { kind: Kind::H(ends), .. } => {
                    for end in ends {
                        if let (End::Char(font, c, _), true) = (end, protrudes) {
                            boxed.insert((font, c));
                        }
                    }
                    continue;
                }
                _ => continue,
            };
            let hyphen = match fonts.insert(font) {
                true => {
                    if expands && self.font_field_set(font, Key::Static("expandstep")) {
                        let field = |m: &mut Self, f| m.font_field(font, f).as_int();
                        let [stretch, shrink, step] =
                            ["expandstretch", "expandshrink", "expandstep"].map(|f| field(self, f));
                        let (limits, step) = ([stretch?, shrink?], step?);
                        // Fonts of other limits in one paragraph are a fatal error.
                        let steps = limits.map(|l| l / step);
                        (m.steps.is_none_or(|s| s == steps)).then_some(())?;
                        m.steps = Some(steps);
                        let metrics = self.font_metrics(font);
                        (metrics.is_some() || m.luatex).then_some(())?;
                        m.fonts.insert(font, (limits, metrics, self.font_size(font)?));
                    }
                    u32::try_from(self.font_field(font, "hyphenchar").as_int()?).ok()
                }
                false => None,
            };
            let mut shown: Vec<u32> = [Some(c), hyphen].into_iter().flatten().collect();
            // A break inside a ligature shows other characters.
            if let Some(l) = letters(c, lig).filter(|l| l.len() > 1) {
                let shapes = self.font_shapes(font)?;
                for cut in 1..l.len() {
                    let before: Vec<u32> = l[..cut].iter().copied().chain(hyphen).collect();
                    for half in [&before[..], &l[cut..]] {
                        let (set, _) = set_letters(&shapes, font, half)?;
                        shown.extend(
                            set.iter()
                                .filter_map(|k| if let Kp::Box { chr, .. } = k { *chr } else { None })
                                .map(|c| c.1),
                        );
                    }
                }
            }
            for c in shown {
                if m.chars.contains_key(&(font, c)) {
                    continue;
                }
                let quad = self.font_dimen(font, 6)?.as_dimen()?;
                let codes = if protrudes { self.margin_codes(font, c) } else { Some([0; 2]) };
                // The slot of a glyph that no character names is not known: it counts as any.
                if codes.is_none() && c & crate::engine::native::GLYPH != 0 {
                    continue;
                }
                let codes = codes?;
                let factor = match m.fonts.contains_key(&font) {
                    true => self.expansion_code(font, c)?.max(0),
                    false => 0,
                };
                m.chars.insert((font, c), (codes.map(|code| over(quad, code)), factor));
            }
        }
        for (font, c) in boxed {
            if !m.chars.contains_key(&(font, c)) && c & crate::engine::native::GLYPH == 0 {
                let (quad, codes) = (self.font_dimen(font, 6)?.as_dimen()?, self.margin_codes(font, c)?);
                let factor = if m.fonts.contains_key(&font) { self.expansion_code(font, c)?.max(0) } else { 0 };
                m.chars.insert((font, c), (codes.map(|code| over(quad, code)), factor));
            }
        }
        if items.iter().any(|k| matches!(k, Kp::Box { h, d, chr: None, kind: Kind::Any, .. } if h + d > 0)) {
            for by in ["textfont", "scriptfont", "scriptscriptfont"] {
                let by = self.intern(by);
                for family in 0..16 {
                    let font = self.family_font(by, family)?;
                    if font == 0 || !fonts.insert(font) && m.formulas {
                        continue;
                    }
                    m.formulas |= expands && self.font_field_set(font, Key::Static("expandstep"));
                }
            }
        }
        if protrudes {
            m.any = self.margin_spans();
        }
        Some(m)
    }

    /// Whether the lines end where `b` has them however far characters protrude and the font shrinks (pdfTeX manual,
    /// "Micro-typographic extensions"). Each only makes a line as good as wider lines are. Where the glue ends every line
    /// with infinite stretch, a line that fits costs the same in any width and one too long costs less in a wider one.
    /// So breaks that are best in the widest lines, and fit without shrinking in the narrowest, are best in all between.
    /// One line costs less than two where no penalty rewards a break and it need shrink only a little. One without a place to
    /// break before its last box has one line in any width.
    #[allow(clippy::too_many_arguments)]
    fn breaks_in_margins(
        &mut self,
        items: &[Kp],
        start: usize,
        fit0: u8,
        last: bool,
        params: &Params,
        language: Option<crate::engine::hyph::Language>,
        b: &Breaking,
    ) -> Option<()> {
        let endless = |g: &Glue| g.stretch.order > 0 && g.stretch.amount > 0;
        let rewarded = |k: &Kp| matches!(*k, Kp::Penalty(p) if p < 0);
        let one = last && b.lines.len() == 1 && !items.iter().any(rewarded);
        // Only the second pass has tried every hyphen.
        if one && b.second && params.fill.width == 0 && params.fill.shrink.amount == 0 {
            let boxed = |k: &Kp| matches!(k, Kp::Box { .. });
            let held = |k: &Kp| {
                boxed(k) || matches!(k, Kp::Whatsit | Kp::Lang(_) | Kp::Mark(..) | Kp::Kern { explicit: false, .. })
            };
            let body = &b.items[start..];
            let end = body.iter().rposition(boxed).map_or(0, |i| i + 1);
            let empty = |k: &Kp| !matches!(k, Kp::Disc(Some(pre), ..) if pre.0 != 0);
            if body[..end].iter().all(held) && body[end..].iter().all(empty) {
                return Some(());
            }
        }
        let one = one && !b.second && endless(&params.fill);
        if b.second || !(one || endless(&params.left) || endless(&params.right)) {
            return None;
        }
        let chars: std::collections::BTreeSet<(u32, u32)> =
            (items.iter()).filter_map(|k| if let Kp::Box { chr, .. } = k { *chr } else { None }).collect();
        let (mut least, mut most) = ([0; 2], [0; 2]);
        for (font, c) in chars {
            let quad = self.font_dimen(font, 6)?.as_dimen().filter(|q| *q >= 0)?;
            for (side, code) in self.margin_codes(font, c)?.into_iter().enumerate() {
                let far = quad * code.clamp(-1000, 1000) / 1000;
                least[side] = least[side].min(far - 1);
                most[side] = most[side].max(far + 1);
            }
        }
        // Boxes and formulas may end in any font.
        for k in items.iter().filter(|k| matches!(k, Kp::Box { chr: None, .. })) {
            for side in 0..2 {
                let [lo, hi] = match End::of(side, [k]) {
                    None | Some(End::Bare | End::Empty | End::Over) => continue,
                    Some(End::Within(lo, hi)) => [lo.into(), hi.into()],
                    Some(End::Any | End::Char(..)) => self.margin_spans()?[side],
                };
                (least[side], most[side]) = (least[side].min(lo), most[side].max(hi));
            }
        }
        let width = params.width;
        let shrink =
            match ["pdfadjustspacing", "adjustspacing"].iter().all(|p| self.int_parameter(p).is_some_and(|v| v <= 0)) {
                true => 0,
                false => self.fixed_engine_int("fontexpand")?.clamp(0, 900),
            };
        if one {
            let shrinks = |g: Glue| if g.shrink.order == 0 { g.shrink.amount.max(0) } else { 0 };
            let body = &items[start..items.len() - usize::from(matches!(items.last(), Some(Kp::Glue { .. })))];
            let inner = body.iter().map(|k| if let Kp::Glue { sh, sho: 0, .. } = *k { sh.max(0) } else { 0 });
            let give = inner.sum::<Scaled>() + shrinks(params.left) + shrinks(params.right) + shrinks(params.fill);
            // pdftex.web, `try_break`: where the font shrinks enough, up to half a step of it is left to the glue.
            let step = if shrink == 0 { 0 } else { self.fixed_engine_int("fontexpandstep")? };
            let left = (width + most[0] + most[1]) * shrink / 1000 * step / 1000 + 1;
            let short = (b.lines[0].natural - width - least[0] - least[1]).max(if shrink == 0 { 0 } else { left });
            let bad = if short <= 0 { Some(0) } else { (short <= give).then(|| badness(short, give)) };
            let penalty = params.dem[0];
            if bad.is_some_and(|b| b <= params.pretolerance && penalty > 0 && (penalty + b).pow(2) < 2 * penalty.pow(2))
            {
                return Some(());
            }
        }
        let widest = (width + most[0] + most[1]) * 1000 / (1000 - shrink) + 1;
        let narrowest = width + least[0] + least[1];
        let mut with = |width| {
            let params = Params { width, ..*params };
            line_break(items.to_vec(), start, fit0, last, &params, None, &mut Set(self, language)).filter(|b| !b.second)
        };
        let (wide, narrow) = (with(widest)?, with(narrowest)?);
        let ends = |b: &Breaking| b.lines.iter().map(|l| l.at).collect::<Vec<_>>();
        let fits = narrow.lines.iter().all(|l| l.natural <= narrowest);
        (fits && ends(&wide) == ends(&narrow) && ends(b) == ends(&narrow)).then_some(())
    }

    pub(crate) fn note_line_ends(&mut self, ends: Option<Vec<(u32, LineEnd)>>) {
        if self.in_inner_list() {
            return;
        }
        let at = self.out.facts.text.at.len() as u32;
        let lines = &mut self.out.facts.text.lines;
        match ends {
            Some(ends) => lines.extend(ends),
            None if lines.last() != Some(&(at, LineEnd::Unknown)) => lines.push((at, LineEnd::Unknown)),
            None => {}
        }
    }
}

/// What a font makes of a row of letters.
pub(crate) enum Shapes {
    Tfm(Rc<crate::engine::tfm::Metrics>, Scaled),
    /// An OpenType font whose glyphs are set one by one (LuaTeX).
    Glyphs(Rc<crate::engine::native::Shaping>, Scaled),
}

impl Shapes {
    pub(crate) fn char_box(&self, c: u32) -> Option<crate::engine::tfm::CharBox> {
        match self {
            Shapes::Tfm(m, z) => m.char_box(c, *z),
            Shapes::Glyphs(s, z) if c & crate::engine::native::LOOSE == 0 => {
                let b = s.glyph_box(c, *z);
                let (width, height, depth) = (b.width.known()?, b.height.known()?, b.depth.known()?);
                Some(crate::engine::tfm::CharBox { width, height, depth, italic: 0 })
            }
            Shapes::Glyphs(..) => None,
        }
    }

    /// `None` where it is not known.
    pub(crate) fn lig_kern(&self, left: u32, right: u32) -> Option<Option<LigKern>> {
        use crate::engine::native::Step;
        match self {
            Shapes::Tfm(m, z) => Some(m.lig_kern(left, right, *z)),
            Shapes::Glyphs(s, z) => match s.step(left, right) {
                Step::Lig(char) => Some(Some(LigKern::Lig { op: 0, char })),
                Step::Next { left_loose: false, kern, next } if next == right => {
                    let w = s.kern_item(kern, Some(*z))?.known()?;
                    Some((w != 0).then_some(LigKern::Kern(w)))
                }
                Step::Next { .. } => None,
            },
        }
    }

    pub(crate) fn boundary_char(&self) -> Option<u32> {
        if let Shapes::Tfm(m, _) = self { m.boundary_char() } else { None }
    }

    pub(crate) fn left_boundary(&self, right: u32) -> Option<LigKern> {
        if let Shapes::Tfm(m, z) = self { m.left_boundary(right, *z) } else { None }
    }
}

pub(crate) trait Tables {
    fn lower(&mut self, c: u32) -> Option<i64>;
    fn hyphen_char(&mut self, font: u32) -> Option<i64>;
    fn shapes(&mut self, font: u32) -> Option<Shapes>;
    fn patterns(&mut self) -> Option<crate::engine::hyph::HyphTables>;
    /// tex.web § 1091
    fn mins(&mut self) -> Option<(usize, usize)>;
    fn speak(&mut self, _: crate::engine::hyph::Language) {}
}

struct Set<'a, 'm>(&'a mut Machine<'m>, Option<crate::engine::hyph::Language>);

impl Tables for Set<'_, '_> {
    fn lower(&mut self, c: u32) -> Option<i64> {
        self.0.char_code_known(CodeTable::Lower, char::from_u32(c)?)
    }
    fn hyphen_char(&mut self, font: u32) -> Option<i64> {
        self.0.font_field(font, "hyphenchar").as_int()
    }
    fn shapes(&mut self, font: u32) -> Option<Shapes> {
        self.0.font_shapes(font)
    }
    fn patterns(&mut self) -> Option<crate::engine::hyph::HyphTables> {
        self.0.hyph_tables(self.1?)
    }
    fn mins(&mut self) -> Option<(usize, usize)> {
        let ([_, left, right], capitals) = self.1?;
        let luatex = self.0.out.plugins.engine.has_luatex();
        (!luatex || capitals == (self.0.int_parameter("uchyph")? > 0)).then_some((left.into(), right.into()))
    }
    fn speak(&mut self, language: crate::engine::hyph::Language) {
        self.1 = Some(language);
    }
}

pub(crate) struct Breaking {
    pub lines: Vec<Broken>,
    pub fit: u8,
    pub items: Vec<Kp>,
    pub points: Vec<(usize, usize, usize)>,
    /// tex.web § 863
    pub second: bool,
}

/// tex.web § 816
fn first_pass(mut items: Vec<Kp>, start: usize, fit0: u8, last: bool, p: &Params) -> Option<(Vec<Kp>, Pass)> {
    if last {
        // tex.web § 816
        if matches!(items.last(), Some(Kp::Glue { .. })) {
            items.pop();
        }
        items.push(Kp::Penalty(INF_PENALTY));
        items.push(Kp::glue(p.fill));
    }
    // tex.web § 825
    let infinite = |k: &Kp| matches!(*k, Kp::Glue { sho, sh, .. } if sho > 0 && sh != 0);
    if items.iter().chain(&[Kp::glue(p.left), Kp::glue(p.right)]).any(infinite) {
        return None;
    }
    let mut bg = [0i64; 6];
    for g in [p.left, p.right] {
        add(&mut bg, Kp::glue(g));
    }
    let pass = Pass { width: p.width, bg, dem: p.dem, start, fit0, end_hyphenated: last };
    Some((items, pass))
}

/// tex.web § 863
fn no_first_line(items: Vec<Kp>, start: usize, fit0: u8, last: bool, p: &Params) -> bool {
    first_pass(items, start, fit0, last, p).is_some_and(|(items, pass)| {
        p.pretolerance < 0 || matches!(pass.run(&items, None, p.pretolerance, false), Err(true))
    })
}

/// tex.web §§ 813-890
pub(crate) fn line_break(
    items: Vec<Kp>,
    start: usize,
    fit0: u8,
    last: bool,
    p: &Params,
    mut margins: Option<&mut Margins>,
    tables: &mut impl Tables,
) -> Option<Breaking> {
    let (items, pass) = first_pass(items, start, fit0, last, p)?;
    let done = |items, points, (lines, fit), second| Breaking { lines, fit, items, points, second };
    // tex.web § 863
    if p.pretolerance >= 0
        && let Ok(r) = pass.run(&items, margins.as_deref(), p.pretolerance, false)
    {
        return Some(done(items, Vec::new(), r, false));
    }
    let known = |m: Option<&Margins>| m.is_none_or(|m| !m.open.get()).then_some(());
    known(margins.as_deref())?;
    let (hyphenated, points, discs) = hyphenate(tables, &items, start, p.uchyph)?;
    if let Some(m) = &mut margins {
        m.discs = discs;
    }
    if let Ok(r) = pass.run(&hyphenated, margins.as_deref(), p.tolerance, p.emergency <= 0) {
        return Some(done(hyphenated, points, r, true));
    }
    known(margins.as_deref())?;
    let mut third = pass;
    third.bg[1] += p.emergency;
    let r = (p.emergency > 0).then(|| third.run(&hyphenated, margins.as_deref(), p.tolerance, true).ok()).flatten()?;
    Some(done(hyphenated, points, r, true))
}

type Placed = (usize, usize, usize);

type Passed = (Dims, u8, Option<Dims>);

/// The items before and after a break, for each place of one.
type Discs = HashMap<usize, [Vec<Kp>; 2]>;

type Hyphenated = (Vec<Kp>, Vec<Placed>, Discs);

/// tex.web §§ 894-918
fn hyphenate(t: &mut impl Tables, items: &[Kp], start: usize, uc: i64) -> Option<Hyphenated> {
    for k in &items[..start] {
        if let Kp::Lang(l) = *k {
            t.speak(l);
        }
    }
    let (mut left, mut right) = t.mins()?;
    let mut tables = t.patterns();
    let mut out: Vec<Kp> = items[..start].to_vec();
    let mut points: HashMap<usize, (Dims, (usize, usize))> = HashMap::new();
    let mut passed: HashMap<usize, (Passed, (usize, usize))> = HashMap::new();
    let mut placed = Vec::new();
    // By the item of the break, and whether it stands before the item it replaces.
    let (mut parts, mut discs) = (HashMap::<(usize, bool), [Vec<Kp>; 2]>::new(), Discs::new());
    let letters_at = |k: Option<&Kp>| match k {
        Some(&Kp::Box { chr: Some((f, c)), lig, .. }) => Some((f, letters(c, lig))),
        _ => None,
    };
    for i in start..items.len() {
        // tex.web § 1363
        if let Kp::Lang(l) = items[i] {
            t.speak(l);
            ((left, right), tables) = (t.mins()?, t.patterns());
        }
        if !matches!(items[i], Kp::Glue { .. }) {
            continue;
        }
        // tex.web § 896
        let mut s = i + 1;
        let (hf, c) = loop {
            match items.get(s) {
                k @ Some(Kp::Box { chr: Some(_), .. }) => {
                    let (f, l) = letters_at(k).expect("a character");
                    let c = l?[0];
                    if t.lower(c)? == 0 {
                        s += 1;
                        continue;
                    }
                    break (f, c);
                }
                Some(Kp::Kern { explicit: false, .. } | Kp::Whatsit) => s += 1,
                Some(&Kp::Lang(l)) => {
                    t.speak(l);
                    ((left, right), tables) = (t.mins()?, t.patterns());
                    s += 1;
                }
                _ => break (0, u32::MAX),
            }
        };
        if c == u32::MAX || t.lower(c)? != i64::from(c) && uc <= 0 {
            continue;
        }
        let hyf_char = match t.hyphen_char(hf)? {
            h @ 0..=255 => h as u32,
            _ => continue,
        };
        // tex.web §§ 897-898
        let mut word = Vec::new();
        let mut at = Vec::new();
        let mut e = s;
        'word: loop {
            match items.get(e) {
                k @ Some(Kp::Box { chr: Some((f, _)), .. }) if *f == hf => {
                    let l = letters_at(k).expect("a character").1?;
                    let mut lcs = Vec::new();
                    for &c in &l {
                        match t.lower(c)? {
                            0 => break 'word,
                            lc => lcs.push(lc as u32),
                        }
                    }
                    if word.len() + lcs.len() > crate::engine::hyph::MAX_HYPH_WORD {
                        break;
                    }
                    at.extend(std::iter::repeat_n(e, lcs.len()));
                    word.extend(lcs);
                }
                Some(Kp::Kern { explicit: false, .. }) => {}
                _ => break,
            }
            e += 1;
        }
        if word.len() < left + right {
            continue;
        }
        // tex.web § 899
        let ok = loop {
            match items.get(e) {
                Some(Kp::Box { chr: Some(_), .. } | Kp::Kern { explicit: false, .. }) => e += 1,
                None
                | Some(
                    Kp::Whatsit
                    | Kp::Lang(_)
                    | Kp::Moved(_)
                    | Kp::Mark(..)
                    | Kp::Glue { .. }
                    | Kp::Penalty(_)
                    | Kp::Kern { .. },
                )
                | Some(Kp::Box { kind: Kind::Accent, .. }) => break true,
                _ => break false,
            }
        };
        if !ok {
            continue;
        }
        let hyf = crate::engine::hyph::hyf(tables.as_ref()?, &word);
        let m = t.shapes(hf)?;
        // tex.web § 915
        let bchar = m.boundary_char();
        let hyphen_end = match bchar.and_then(|bc| m.lig_kern(hyf_char, bc)).flatten() {
            None => 0,
            Some(LigKern::Kern(x)) => x,
            Some(LigKern::Lig { .. }) => return None,
        };
        let b = m.char_box(hyf_char)?;
        let mut hyphen = vec![Kp::Box {
            w: b.width,
            h: b.height,
            d: b.depth,
            chr: Some((hf, hyf_char)),
            lig: LIG_NONE,
            line: None,
            kind: Kind::Any,
        }];
        let kern = |w: Scaled| (w != 0).then_some(Kp::Kern { w, explicit: false });
        hyphen.extend(kern(hyphen_end));
        let b = crate::engine::tfm::CharBox { width: b.width + hyphen_end, ..b };
        for j in left..=word.len() - right {
            if hyf[j].is_multiple_of(2) {
                continue;
            }
            let (k, next) = (at[j - 1], at[j]);
            let Some(&Kp::Box { w, h, d, chr: Some((_, prev)), .. }) = items.get(k) else {
                return None;
            };
            // tex.web § 916
            let first = letters_at(items.get(next)).and_then(|(_, l)| l)?[0];
            if m.left_boundary(first).is_some() {
                return None;
            }
            let disc = if k == next {
                // tex.web §§ 913-916
                let l = letters_at(items.get(k)).and_then(|(_, l)| l)?;
                let cut = j - at.iter().position(|&x| x == k)?;
                let mut pre_letters = l[..cut].to_vec();
                pre_letters.push(hyf_char);
                let (mut before, last) = set_letters(&m, hf, &pre_letters)?;
                let pre = (Kp::extent(&before), last);
                before.extend(kern(hyphen_end));
                let (follows, follow) = match items.get(k + 1) {
                    Some(&Kp::Kern { explicit: false, .. }) => (1, items.get(k + 2)),
                    n => (0, n),
                };
                let (mut rest, last) = set_letters(&m, hf, &l[cut..])?;
                let mut post = Kp::extent(&rest);
                match letters_at(follow) {
                    Some((f, l)) if f == hf => match m.lig_kern(last, l?[0])? {
                        None => {}
                        Some(LigKern::Kern(x)) => {
                            post.0 += x;
                            rest.extend(kern(x));
                        }
                        Some(LigKern::Lig { .. }) => return None,
                    },
                    Some(_) => return None,
                    // The word ends here: its right boundary follows, as in the list.
                    None if bchar.is_some_and(|bc| m.lig_kern(last, bc) != Some(None)) => return None,
                    None => {}
                }
                let pre = ((pre.0.0 + hyphen_end, pre.0.1, pre.0.2), pre.1);
                parts.insert((k, true), [before, rest]);
                (pre.0, 1 + follows, Some(post))
            } else {
                // tex.web § 909, tex.web §§ 914-918, tex.web § 915
                let with_hyphen = match m.lig_kern(prev, hyf_char)? {
                    None => None,
                    Some(LigKern::Kern(x)) => Some(x),
                    Some(LigKern::Lig { .. }) => return None,
                };
                let between = match items.get(k + 1) {
                    _ if k + 1 == next => None,
                    Some(&Kp::Kern { w, explicit: false }) if k + 2 == next => Some(w),
                    _ => return None,
                };
                if with_hyphen.is_none() && between.is_none() {
                    points.insert(k, ((b.width, b.height, b.depth), (s, j)));
                    parts.insert((k, false), [hyphen.clone(), Vec::new()]);
                    continue;
                }
                let pre = (w + with_hyphen.unwrap_or(0) + b.width, h.max(b.height), d.max(b.depth));
                let before = [items[k]].into_iter().chain(kern(with_hyphen.unwrap_or(0))).chain(hyphen.clone());
                parts.insert((k, true), [before.collect(), Vec::new()]);
                (pre, 1 + u8::from(between.is_some()), None)
            };
            if passed.insert(k, (disc, (s, j))).is_some() {
                return None;
            }
        }
    }
    for (i, k) in items.iter().enumerate().skip(start) {
        if let Some(&((pre, r, post), (s, j))) = passed.get(&i) {
            placed.push((out.len(), s, j));
            discs.extend(parts.remove(&(i, true)).map(|p| (out.len(), p)));
            out.push(Kp::Disc(Some(pre), r, post));
        }
        out.push(*k);
        if let Some(&(pre, (s, j))) = points.get(&i) {
            placed.push((out.len(), s, j));
            discs.extend(parts.remove(&(i, false)).map(|p| (out.len(), p)));
            out.push(Kp::Disc(Some(pre), 0, None));
        }
    }
    Some((out, placed, discs))
}

/// tex.web §§ 1034-1040
pub(crate) fn set_letters(m: &Shapes, font: u32, letters: &[u32]) -> Option<(Vec<Kp>, u32)> {
    let mut items = Vec::new();
    let mut put = |c: u32, lig: u32, kern: Option<Scaled>| {
        let b = m.char_box(c)?;
        items.push(Kp::Box {
            w: b.width,
            h: b.height,
            d: b.depth,
            chr: Some((font, c)),
            lig,
            line: None,
            kind: Kind::Any,
        });
        if let Some(w) = kern {
            items.push(Kp::Kern { w, explicit: false });
        }
        Some(())
    };
    let (&first, rest) = letters.split_first()?;
    let (mut cur, mut lig) = (first, LIG_NONE);
    for &next in rest {
        match m.lig_kern(cur, next)? {
            None => put(cur, lig, None)?,
            Some(LigKern::Kern(x)) => put(cur, lig, Some(x))?,
            Some(LigKern::Lig { op: 0, char }) => {
                let had = if lig == LIG_NONE { lig_letter(LIG_NONE, cur) } else { lig };
                (cur, lig) = (char, lig_letter(had, next));
                continue;
            }
            Some(LigKern::Lig { .. }) => return None,
        }
        (cur, lig) = (next, LIG_NONE);
    }
    put(cur, lig, None)?;
    Some((items, cur))
}

fn add(sums: &mut [i64; 6], k: Kp) {
    sums[0] += k.width();
    if let Kp::Glue { st, sto, sh, .. } = k {
        sums[1 + usize::from(sto.min(3))] += st;
        sums[5] += sh;
    }
}

/// tex.web § 869
fn after_break(items: &[Kp], e: usize) -> usize {
    match items.get(e) {
        Some(Kp::Disc(_, r, _)) => e + 1 + usize::from(*r),
        _ => e,
    }
}

/// tex.web § 879
fn skip_discardable(items: &[Kp], mut s: usize) -> usize {
    while matches!(items.get(s), Some(Kp::Glue { .. } | Kp::Penalty(_) | Kp::Kern { explicit: true, .. })) {
        s += 1;
    }
    s
}

/// tex.web §§ 826, 976
fn finite_shrink(k: &mut Kp) -> bool {
    match k {
        Kp::Glue { sho, sh, .. } if *sho > 0 && *sh != 0 => std::mem::take(sho) > 0,
        _ => false,
    }
}

/// tex.web §§ 970-974. `None` where the break depends on what is not known of a loose item.
fn vert_break(items: &mut [Kp], h: Scaled, dmax: Scaled) -> Option<(usize, usize)> {
    let mut infinite = 0;
    let (mut cur, mut prev_dp, mut st, mut sh, mut best, mut least) = (0, 0, [0; 4], 0, 0, AWFUL);
    for i in 0..=items.len() {
        let open = |k: &Kp| match k {
            // Only a glue after it asks whether it is there.
            Kp::Loose { of: Loose::Zero, .. } => {
                let next = items[i..].iter().find(|k| !matches!(k, Kp::Loose { of: Loose::Zero, .. }));
                matches!(next, Some(Kp::Glue { .. })) && (i == 0 || !items[i - 1].non_discardable())
            }
            k => k.loose() || matches!(k, Kp::Box { kind: Kind::Lines, .. }),
        };
        if items.get(i).is_some_and(open) {
            return all_fits(items, i, (cur, prev_dp), h, dmax).map(|at| (at, infinite));
        }
        let pi = match items.get(i) {
            None => Some(EJECT_PENALTY),
            Some(Kp::Glue { .. }) => (i > 0 && items[i - 1].non_discardable()).then_some(0),
            Some(Kp::Kern { .. }) => matches!(items.get(i + 1), Some(Kp::Glue { .. })).then_some(0),
            Some(Kp::Penalty(p)) => Some(*p),
            _ => None,
        };
        if let Some(pi) = pi.filter(|&p| p < INF_PENALTY) {
            // tex.web § 975
            let b = match cur < h {
                true if st[1..] != [0; 3] => 0,
                true => badness(h - cur, st[0]),
                false if cur - h > sh => AWFUL,
                false => badness(cur - h, sh),
            };
            let b = match b < AWFUL {
                true if pi <= EJECT_PENALTY => pi,
                true if b < INF_BAD => b + pi,
                true => DEPLORABLE,
                false => b,
            };
            if b <= least {
                (best, least) = (i, b);
            }
            if b == AWFUL || pi <= EJECT_PENALTY {
                break;
            }
        }
        infinite += items.get_mut(i).is_some_and(finite_shrink) as usize;
        match items.get(i) {
            Some(&Kp::Box { h, d, .. }) => (cur, prev_dp) = (cur + prev_dp + h, d),
            Some(&Kp::Glue { w, st: s, sto, sh: k, .. }) => {
                st[usize::from(sto.min(3))] += s;
                sh += k;
                (cur, prev_dp) = (cur + prev_dp + w, 0);
            }
            Some(&Kp::Kern { w, .. }) => (cur, prev_dp) = (cur + prev_dp + w, 0),
            _ => {}
        }
        if prev_dp > dmax {
            (cur, prev_dp) = (cur + prev_dp - dmax, dmax);
        }
    }
    Some((best, infinite))
}

/// The first forced break or the end from `from` on, if all before it surely fits: each break there then costs more.
fn all_fits(
    items: &[Kp],
    from: usize,
    (mut cur, mut prev_dp): (Scaled, Scaled),
    h: Scaled,
    dmax: Scaled,
) -> Option<usize> {
    // Nothing is taller than `\maxdimen`.
    let fits = |cur: Scaled| cur <= h || h >= crate::engine::value::MAX_DIMEN;
    for (i, k) in items.iter().enumerate().skip(from) {
        if matches!(k, Kp::Penalty(..=EJECT_PENALTY)) {
            return fits(cur).then_some(i);
        }
        if !fits(cur) {
            return None;
        }
        let held = [Kp::Box { w: 0, h: cur, d: prev_dp, chr: None, lig: 0, line: None, kind: Kind::Any }, *k];
        let [_, x, d] = vpack(&held, dmax);
        (cur, prev_dp) = (x.hi, d.hi);
    }
    fits(cur).then_some(items.len())
}

pub(crate) type VList = (Rc<[Kp]>, Rc<[Rc<[crate::engine::tex::Token]>]>);

pub(crate) fn vlist(value: Value) -> Option<VList> {
    match value {
        Value::List(items, texts) => Some((items, texts)),
        _ => None,
    }
}

pub(crate) fn vlist_cat((items, texts): VList, b: Option<VList>) -> VList {
    let Some((more, more_texts)) = b else { return (items, texts) };
    let moved = more.iter().map(|k| match *k {
        Kp::Mark(c, t) => Kp::Mark(c, t + texts.len() as u32),
        k => k,
    });
    (items.iter().copied().chain(moved).collect(), texts.iter().chain(more_texts.iter()).cloned().collect())
}

/// tex.web § 1012
pub(crate) fn marks((items, texts): VList, first: bool) -> VList {
    let mut of: std::collections::BTreeMap<i64, (usize, usize)> = Default::default();
    for (i, k) in items.iter().enumerate() {
        if let Kp::Mark(c, _) = *k {
            of.entry(c).and_modify(|m| m.1 = i).or_insert((i, i));
        }
    }
    let read = of.into_values().flat_map(|(a, b)| [Some(a).filter(|a| first && *a < b), Some(b)]).flatten();
    let (kept, said): (Vec<Kp>, Vec<_>) = (read.enumerate())
        .filter_map(|(n, i)| match items[i] {
            Kp::Mark(c, t) => Some((Kp::Mark(c, n as u32), texts[t as usize].clone())),
            _ => None,
        })
        .unzip();
    (kept.into(), said.into())
}

pub(crate) fn ends_of(k: Option<&Kp>) -> [End; 2] {
    match k {
        Some(&Kp::Box { kind: Kind::H(ends), .. }) => ends,
        _ => Default::default(),
    }
}

pub(crate) fn list_value(list: Option<VList>) -> Value {
    list.map_or(Value::Unknown, |(items, texts)| Value::List(items, texts))
}

/// tex.web §§ 977-979, tex.web § 968
pub(crate) fn vsplit_list(items: &[Kp], h: Scaled, dmax: Scaled, mut top: Glue) -> Option<([Vec<Kp>; 3], usize)> {
    let mut items = items.to_vec();
    let (at, infinite) = vert_break(&mut items, h, dmax)?;
    let (mut kept, mut disc) = (Vec::new(), Vec::new());
    for (i, &k) in items[at..].iter().enumerate() {
        match k {
            Kp::Glue { .. } | Kp::Kern { .. } | Kp::Penalty(_) => disc.push(k),
            Kp::Box { h, .. } => {
                top.width = (top.width - h).max(0);
                kept.push(Kp::glue(top));
                kept.extend_from_slice(&items[at + i..]);
                break;
            }
            // What of it goes, and the glue above it, are not known.
            Kp::Loose { w, d, of: Loose::Glue | Loose::Box | Loose::Any, .. } => {
                kept.push(Kp::Loose {
                    w: w.join(Dim::exact(0)),
                    h: Dim::ANY,
                    d: d.join(Dim::exact(0)),
                    of: Loose::Any,
                });
                kept.extend_from_slice(&items[at + i + 1..]);
                break;
            }
            _ => kept.push(k),
        }
    }
    items.truncate(at);
    Some(([items, kept, disc], infinite))
}

/// tex.web § 108
pub(crate) fn badness(t: i64, s: i64) -> i64 {
    if t == 0 {
        return 0;
    }
    if s <= 0 {
        return INF_BAD;
    }
    let r = if t <= 7230584 {
        t * 297 / s
    } else if s >= 1663497 {
        t / (s / 297)
    } else {
        t
    };
    if r > 1290 { INF_BAD } else { (r * r * r + 0o400000) / 0o1000000 }
}

/// tex.web § 664, tex.web §§ 658, 664
#[derive(Clone, Copy, Debug)]
pub(crate) struct Broken {
    pub(crate) height: Scaled,
    /// tex.web § 889
    pub(crate) natural: Scaled,
    /// tex.web § 890
    pub(crate) disc: bool,
    pub(crate) depth: Scaled,
    pub(crate) excess: Scaled,
    pub(crate) at: usize,
    pub(crate) set: (f64, u8),
}

/// pdftex.web, `round_xn_over_d`, per mille.
pub(crate) fn over(x: Scaled, n: i64) -> Scaled {
    let y = (x.abs() * n.abs() * 2 + 1000) / 2000;
    if (x < 0) == (n < 0) { y } else { -y }
}

/// The least and the most, which differ where a box may end in any character.
type Span = [Scaled; 2];

type MarginFont = ([i64; 2], Option<Rc<crate::engine::tfm::Metrics>>, Scaled);

/// What a line gains by protruding characters and by the stretch and shrink of its fonts (pdftex.web, `try_break`).
#[derive(Default)]
pub(crate) struct Margins {
    /// The widths a character protrudes by at the left and at the right, and its `\efcode`.
    chars: HashMap<(u32, u32), ([Scaled; 2], i64)>,
    /// How far anything may protrude, `None` where a code is not known.
    any: Option<[Span; 2]>,
    /// How far a font stretches and shrinks, with its kerns.
    fonts: HashMap<u32, MarginFont>,
    luatex: bool,
    /// A formula may use a font that stretches.
    formulas: bool,
    /// The steps up to the most a font stretches and shrinks.
    steps: Option<[i64; 2]>,
    /// The items before and after the break of a hyphenated place.
    discs: Discs,
    /// A line cost another amount within what is known: no break is certain.
    open: std::cell::Cell<bool>,
}

impl Margins {
    fn spread(&self, items: &[Kp], i: usize) -> [Span; 2] {
        let chr = |i: usize| match items.get(i) {
            Some(Kp::Box { chr, .. }) => *chr,
            _ => None,
        };
        let font = |c: (u32, u32)| self.fonts.get(&c.0).zip(self.chars.get(&c)).map(|(f, c)| (f, c.1));
        // `char_stretch`, `kern_stretch`: the width in the widest and the narrowest font against the width set.
        let give = |set: Scaled, own: Scaled, [st, sh]: [i64; 2], factor| {
            [over(over(own, 1000 + st) - set, factor), over(set - over(own, 1000 - sh), factor)]
        };
        match items[i] {
            Kp::Box { w, chr: Some(c), .. } if self.chars.contains_key(&c) => {
                font(c).map(|((limits, ..), factor)| give(w, w, *limits, factor).map(|g| [g.max(0); 2]))
            }
            Kp::Box { w, chr: Some(c), .. } if self.fonts.contains_key(&c.0) => Some(self.some(w)),
            Kp::Box { w, h, d, kind: Kind::Any, .. } if self.formulas && h + d > 0 => Some(self.some(w)),
            // Beside a glyph whose code is not known.
            Kp::Kern { w, explicit: false }
                if i.checked_sub(1)
                    .and_then(chr)
                    .is_some_and(|c| self.fonts.contains_key(&c.0) && !self.chars.contains_key(&c)) =>
            {
                Some(self.some(w.abs()).map(|[_, most]| [-most, most]))
            }
            Kp::Kern { w, explicit: false } => {
                let (l, r) = i.checked_sub(1).and_then(chr).zip(chr(i + 1)).filter(|(l, r)| l.0 == r.0).unzip();
                l.zip(r).and_then(|(l, r)| font(l).map(|f| (f, l.1, r.1))).map(|(((limits, m, z), factor), l, r)| {
                    // pdfTeX takes the kern of the two characters as they stand: one before a ligature belongs to the
                    // ligature's first letter, and counts as none. LuaTeX takes every kern as it was set.
                    let own = match m.as_ref().filter(|_| !self.luatex).map(|m| m.lig_kern(l, r, *z)) {
                        None => w,
                        Some(Some(LigKern::Kern(w))) => w,
                        _ => 0,
                    };
                    give(w, own, *limits, factor).map(|g| [g; 2])
                })
            }
            _ => None,
        }
        .unwrap_or_default()
    }

    fn total(&self, items: &[Kp]) -> [Span; 2] {
        (0..items.len()).fold([[0; 2]; 2], |sum, i| plus(sum, self.spread(items, i)))
    }

    /// How far what a margin meets protrudes, and what it adds to the shrink of the fonts and takes from their stretch.
    fn edge<'k>(&self, side: usize, from_margin: impl Iterator<Item = &'k Kp>) -> [Span; 2] {
        match End::of(side, from_margin) {
            Some(End::Char(font, c, lig)) if let Some((pw, factor)) = self.chars.get(&(font, c)) => {
                // `cal_margin_kern_var` takes the ligature itself for no character, so its left protrusion, at
                // either end, is what the narrower font seems to win.
                let twice = !self.luatex && lig != LIG_NONE && *factor > 0 && self.fonts.contains_key(&font);
                [[pw[side]; 2], [if twice { pw[0] } else { 0 }; 2]]
            }
            Some(End::Within(lo, hi)) => [[lo.into(), hi.into()], [0; 2]],
            Some(End::Any | End::Char(..)) => self.anything(side),
            Some(End::Bare | End::Empty | End::Over) | None => Default::default(),
        }
    }

    fn anything(&self, side: usize) -> [Span; 2] {
        let any = self.any.unwrap_or([[-MAX_DIMEN, MAX_DIMEN]; 2]);
        [any[side], if self.steps.is_some() { [any[0][0].min(0), any[0][1]] } else { [0; 2] }]
    }

    /// The sum of [`Self::edge`] at both ends of the line `from..to`, after the break at `disc` where it has one.
    fn edges(&self, items: &[Kp], from: usize, disc: Option<usize>, to: usize) -> [Span; 2] {
        // Before a paragraph's first box that is not the empty one of its indent, discardable items go too.
        let from = skip_discardable(items, from);
        let left = match disc {
            Some(i) => self.discs.get(&i).map_or(self.anything(0), |d| self.edge(0, d[1].iter().take(1))),
            None => self.edge(0, items[from.min(to)..to].iter()),
        };
        let right = match items.get(to) {
            Some(Kp::Disc(Some(_), ..)) => {
                self.discs.get(&to).map_or(self.anything(1), |d| self.edge(1, d[0].iter().rev().take(1)))
            }
            _ => self.edge(1, items[from.min(to)..to].iter().rev()),
        };
        plus(left, right)
    }

    /// What the text of the break at `i`, before or after it, stretches and shrinks: of an explicit one only its size is
    /// known.
    fn broken(&self, items: &[Kp], i: usize, after: bool) -> [Span; 2] {
        match (self.discs.get(&i), items.get(i)) {
            (Some(d), _) => self.total(&d[usize::from(after)]),
            (None, Some(&Kp::Disc(before, _, post))) => self.some(if after { post } else { before }.map_or(0, |d| d.0)),
            _ => Default::default(),
        }
    }

    /// What `w` of unknown characters stretches and shrinks at most.
    fn some(&self, w: Scaled) -> [Span; 2] {
        let most = |side: usize| self.fonts.values().map(|(l, ..)| l[side]).max();
        [0, 1].map(|side| [0, most(side).filter(|_| w > 0).map_or(0, |l| over(w, l) + 1000)])
    }

    /// The least and the most a line lacks once its fonts have stretched or shrunk. Where they shrink enough, LuaTeX
    /// leaves what is over for the glue to stretch by, and pdfTeX for it to shrink by.
    fn lacks(&self, short: Span, give: [Span; 2]) -> Span {
        let Some(steps) = self.steps else { return short };
        let one = |short: Scaled, give: [Scaled; 2]| {
            let side = usize::from(short < 0);
            match (short.abs(), give[side]) {
                (0, _) | (_, ..=0) => short,
                (lack, give) => {
                    let left = if give > lack { give / steps[side].max(1) / 2 } else { lack - give };
                    if short < 0 && !(self.luatex && give > lack) { -left } else { left }
                }
            }
        };
        let [stretch, shrink] = give;
        if [short, stretch, shrink].iter().all(|s| s[0] == s[1]) {
            return [one(short[0], [stretch[0], shrink[0]]); 2];
        }
        // Of a line short by `lack`, what is left where the fonts may give enough, and where they may not.
        let left = |lack: Span, side: usize| {
            let ([least, most], step) = (give[side], 2 * steps[side].max(1));
            let enough = (most > lack[0]).then_some([least.max(lack[0]) / step, most / step]);
            let too_little = (least <= lack[1]).then_some([(lack[0] - most).max(0), lack[1] - least.max(0)]);
            [enough, too_little]
        };
        let minus = |l: Span| [-l[1], -l[0]];
        let up = (short[1] > 0).then(|| left([short[0].max(0), short[1]], 0));
        let down = (short[0] < 0).then(|| {
            let [enough, too_little] = left([(-short[1]).max(0), -short[0]], 1);
            [if self.luatex { enough } else { enough.map(minus) }, too_little.map(minus)]
        });
        let all = [up, down].into_iter().flatten().flatten().flatten();
        all.reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])]).unwrap_or(short)
    }
}

fn plus(a: [Span; 2], b: [Span; 2]) -> [Span; 2] {
    [0, 1].map(|side| [0, 1].map(|end| a[side][end] + b[side][end]))
}

#[derive(Clone, Copy)]
struct Pass {
    width: Scaled,
    bg: [i64; 6],
    dem: [i64; 6],
    start: usize,
    fit0: u8,
    end_hyphenated: bool,
}

struct Active {
    start: usize,
    /// tex.web § 840
    post: Option<Dims>,
    disc: Option<usize>,
    fit: u8,
    hyphenated: bool,
    /// The least and the most, as the lines' costs are known.
    total: [i64; 2],
    passive: Option<usize>,
}

impl Pass {
    /// tex.web §§ 829-860, 863-875
    fn run(
        &self,
        items: &[Kp],
        margins: Option<&Margins>,
        threshold: i64,
        last_pass: bool,
    ) -> Result<(Vec<Broken>, u8), bool> {
        let n = items.len();
        let mut spread = vec![[[0; 2]; 2]; if margins.is_some() { n + 1 } else { 0 }];
        if let Some(m) = margins {
            (0..n).for_each(|i| spread[i + 1] = plus(spread[i], m.spread(items, i)));
        }
        // What the line `from..to` lacks, with its natural width and after a break at `disc`.
        let lacks = |natural: Scaled, from: usize, disc: Option<usize>, to: usize| -> Span {
            let short = self.width - natural;
            let Some(m) = margins else { return [short; 2] };
            let [protrudes, twice] = m.edges(items, from, disc, to);
            let mut give = [0, 1].map(|side| [0, 1].map(|x| spread[to.max(from)][side][x] - spread[from][side][x]));
            if let Some(i) = disc {
                give = plus(give, m.broken(items, i, true));
            }
            if matches!(items.get(to), Some(Kp::Disc(Some(_), ..))) {
                give = plus(give, m.broken(items, to, false));
            }
            give = plus(give, [[-twice[1], -twice[0]], twice]);
            m.lacks(protrudes.map(|p| short + p), give)
        };
        let open = || {
            margins.inspect(|m| m.open.set(true));
            false
        };
        let mut pre = vec![[0i64; 6]; n + 1];
        for (i, k) in items.iter().enumerate() {
            pre[i + 1] = pre[i];
            add(&mut pre[i + 1], *k);
        }
        let mut passive: Vec<(usize, Option<usize>, Option<Dims>)> = Vec::new();
        let mut active = vec![Active {
            start: self.start,
            post: None,
            disc: None,
            fit: self.fit0,
            hyphenated: false,
            total: [0; 2],
            passive: None,
        }];
        let [line_pen, adj, double, fin, hyph, ex] = self.dem;
        for e in self.start..=n {
            let (pi, hyphenated, brk) = match items.get(e) {
                None => (EJECT_PENALTY, self.end_hyphenated, None),
                Some(Kp::Glue { .. }) if e > 0 => match items[e - 1] {
                    k if k.non_discardable() || matches!(k, Kp::Kern { explicit: false, .. }) => (0, false, None),
                    _ => continue,
                },
                Some(Kp::Kern { explicit: true, .. }) if matches!(items.get(e + 1), Some(Kp::Glue { .. })) => {
                    (0, false, None)
                }
                Some(Kp::Penalty(p)) if *p < INF_PENALTY => ((*p).max(EJECT_PENALTY), false, None),
                // tex.web § 869, tex.web § 831
                Some(Kp::Disc(b, ..)) => match if b.is_some() { hyph } else { ex } {
                    p if p >= INF_PENALTY => continue,
                    p => (p.max(EJECT_PENALTY), true, *b),
                },
                _ => continue,
            };
            let mut minimal = [[AWFUL; 2]; 4];
            let mut best: [Option<usize>; 4] = [None; 4];
            let mut minimum = [AWFUL; 2];
            let mut kept = Vec::new();
            let count = active.len();
            for (ri, r) in std::mem::take(&mut active).into_iter().enumerate() {
                let mut s = pre[e];
                for (x, y) in s.iter_mut().zip(pre[r.start]) {
                    *x -= y;
                }
                for (x, y) in s.iter_mut().zip(self.bg) {
                    *x += y;
                }
                s[0] += brk.map_or(0, |b| b.0) + r.post.map_or(0, |p| p.0);
                let cost = |shortfall: Scaled| {
                    if shortfall > 0 {
                        if s[2] != 0 || s[3] != 0 || s[4] != 0 {
                            (0, DECENT)
                        } else if shortfall > 7230584 && s[1] < 1663497 {
                            (INF_BAD, 0)
                        } else {
                            let b = badness(shortfall, s[1]);
                            (
                                b,
                                if b > 99 {
                                    0
                                } else if b > 12 {
                                    1
                                } else {
                                    DECENT
                                },
                            )
                        }
                    } else {
                        let b = if -shortfall > s[5] { INF_BAD + 1 } else { badness(-shortfall, s[5]) };
                        (b, if b > 12 { 3 } else { DECENT })
                    }
                };
                let [least, most] = lacks(s[0], r.start, r.disc, e);
                let (ends, fits): (Vec<i64>, Vec<u8>) = [least, most].map(cost).into_iter().unzip();
                let (b, fit) = ([ends[0].min(ends[1]), ends[0].max(ends[1])], fits[0]);
                let b = if least < 0 && most > 0 { [0, b[1]] } else { b };
                let class = |b: i64| (b > INF_BAD, b > threshold);
                if class(b[0]) != class(b[1]) || !class(b[0]).1 && fits[0] != fits[1] {
                    return Err(open());
                }
                let mut artificial = false;
                let stays = if b[0] > INF_BAD || pi == EJECT_PENALTY {
                    // tex.web § 854
                    if last_pass && minimum[0] == AWFUL && ri + 1 == count && kept.is_empty() {
                        artificial = true;
                    } else if b[0] > threshold {
                        continue;
                    }
                    false
                } else if b[0] > threshold {
                    kept.push(r);
                    continue;
                } else {
                    true
                };
                // tex.web § 859
                let mut d = [0; 2];
                if !artificial {
                    if line_pen + b[0] < 0 && b[0] != b[1] {
                        return Err(open());
                    }
                    let mut more = if pi > EJECT_PENALTY { pi.signum() * pi * pi } else { 0 };
                    if hyphenated && r.hyphenated {
                        more += if e < n { double } else { fin };
                    }
                    if (i16::from(fit) - i16::from(r.fit)).abs() > 1 {
                        more += adj;
                    }
                    let squared = |d: i64| if d.abs() >= 10000 { 100000000 } else { d * d };
                    d = b.map(|b| squared(line_pen + b) + more);
                }
                d = [d[0] + r.total[0], d[1] + r.total[1]];
                let least = &mut minimal[usize::from(fit)];
                if d[1] <= least[0] {
                    *least = d;
                    passive.push((e, r.passive, brk));
                    best[usize::from(fit)] = Some(passive.len() - 1);
                    minimum = [0, 1].map(|x| minimum[x].min(d[x]));
                } else if d[0] <= least[1] {
                    return Err(open());
                }
                if stays {
                    kept.push(r);
                }
            }
            active = kept;
            // tex.web § 836
            if minimum[0] < AWFUL {
                let limit = minimum.map(|m| if adj.abs() >= AWFUL - m { AWFUL - 1 } else { m + adj.abs() });
                let next = after_break(items, e);
                // tex.web § 840
                let post = match items.get(e) {
                    Some(&Kp::Disc(_, _, p)) => p,
                    _ => None,
                };
                for fit in 0..4u8 {
                    let total = minimal[usize::from(fit)];
                    if total[0] <= limit[1] && total[1] > limit[0] {
                        return Err(open());
                    }
                    if total[1] <= limit[0] {
                        active.push(Active {
                            start: if post.is_some() { next } else { skip_discardable(items, next) },
                            post,
                            disc: post.and(Some(e)),
                            fit,
                            hyphenated,
                            total,
                            passive: best[usize::from(fit)],
                        });
                    }
                }
            }
            if active.is_empty() {
                return Err(passive.is_empty());
            }
            if e == n {
                // tex.web § 874
                let ends = || active.iter().filter(|r| r.passive.is_some_and(|q| passive[q].0 == n));
                // tex.web § 836
                if !self.end_hyphenated && adj != 0 && ends().any(|r| ends().any(|o| o.fit != r.fit)) {
                    return Err(false);
                }
                let mut bestr: Option<&Active> = None;
                for r in ends() {
                    match bestr {
                        Some(b) if r.total[0] >= b.total[1] => {}
                        Some(b) if r.total[1] >= b.total[0] => return Err(open()),
                        _ => bestr = Some(r),
                    }
                }
                let r = bestr.ok_or(false)?;
                let mut ends = Vec::new();
                let mut q = r.passive;
                while let Some(i) = q {
                    ends.push((passive[i].0, passive[i].2));
                    q = passive[i].1;
                }
                ends.reverse();
                let (mut from, mut post, mut after) = (self.start, None, None);
                let lines = ends
                    .into_iter()
                    .map(|(to, brk)| {
                        let (mut h, mut d) = (0, 0);
                        for (_, kh, kd) in [brk, post].into_iter().flatten() {
                            (h, d) = (h.max(kh), d.max(kd));
                        }
                        for k in &items[from.min(to)..to] {
                            if let Kp::Box { h: kh, d: kd, .. } = k {
                                (h, d) = (h.max(*kh), d.max(*kd));
                            }
                        }
                        // tex.web § 889, tex.web § 664
                        let mut s = pre[to];
                        for ((x, y), b) in s.iter_mut().zip(pre[from.min(to)]).zip(self.bg) {
                            *x += b - y;
                        }
                        let ends = [brk, post].into_iter().flatten().map(|b| b.0).sum::<Scaled>();
                        // The width without what the margins and the fonts take, so far as it is known.
                        let taken = lacks(s[0] + ends, from.min(to), after, to)[1] + s[0] + ends - self.width;
                        let (natural, width) = (s[0] + ends - taken, self.width);
                        let excess = natural - width - s[5];
                        let set = match (1..=4).rev().find(|&o| s[o] != 0) {
                            Some(o) if natural < width => ((width - natural) as f64 / s[o] as f64, o as u8 - 1),
                            _ if natural > width && s[5] != 0 => {
                                (-((natural - width) as f64 / s[5] as f64).min(1.0), 0)
                            }
                            _ => (0.0, 0),
                        };
                        post = match items.get(to) {
                            Some(&Kp::Disc(_, _, p)) => p,
                            _ => None,
                        };
                        after = post.and(Some(to));
                        from = after_break(items, to);
                        if post.is_none() {
                            from = skip_discardable(items, from);
                        }
                        let disc = matches!(items.get(to), Some(Kp::Disc(..)));
                        Broken { height: h, natural, disc, depth: d, excess, at: to, set }
                    })
                    .collect();
                return Ok((lines, r.fit));
            }
        }
        Err(false)
    }
}

impl Machine<'_> {
    pub(crate) fn record_item(&mut self, item: Option<Kp>) {
        let Some(mut n) = *self.natural else { return };
        match item {
            Some(k) => self.kp_push(&mut n.para.items, k),
            None => n.para.items = None,
        }
        *self.natural = Some(n);
    }

    /// tex.web § 655: what moves out of a horizontal box follows it.
    pub(crate) fn record_moved(&mut self, moved: Option<Vec<Kp>>) {
        for k in moved.unwrap_or(vec![Kp::Moved(None)]) {
            match k {
                Kp::Moved(None) => self.record_item(None),
                Kp::Moved(Some(list)) => self.kp_list(list).into_iter().for_each(|k| self.record_item(Some(k))),
                k => self.record_item(Some(k)),
            }
        }
    }

    pub(crate) fn vlist_of(&self, id: u32) -> VList {
        self.vlist(self.kp_list(id))
    }

    pub(crate) fn vlist(&self, items: Vec<Kp>) -> VList {
        let mut texts = Vec::new();
        let items = items.into_iter().map(|k| match k {
            Kp::Mark(c, t) => {
                texts.push(self.kp.texts[t as usize].clone());
                Kp::Mark(c, texts.len() as u32 - 1)
            }
            Kp::Moved(_) => Kp::Moved(None),
            k => k,
        });
        (items.collect(), texts.into())
    }

    pub(crate) fn list_slot(&mut self, key: &str) -> Option<VList> {
        let sym = self.engine_sym(key);
        match self.env.get(sym) {
            None => Some((Rc::from([]), Rc::from([]))),
            Some(_) => vlist(self.env.value(sym)),
        }
    }

    pub(crate) fn set_list_slot(&mut self, key: &str, list: Option<VList>) {
        self.set_engine(key, list_value(list), true);
    }
}

/// tex.web § 1034
pub(crate) fn line_ends(items: &[Kp], chars: &[u32], b: &Breaking, base: u32, now: u32) -> Option<Vec<(u32, LineEnd)>> {
    use LineEnd as L;
    let fixed = |k: &Kp| {
        matches!(
            k,
            Kp::Glue { .. }
                | Kp::Box { chr: None, .. }
                | Kp::Kern { explicit: true, .. }
                | Kp::Penalty(_)
                | Kp::Whatsit
                | Kp::Lang(_)
                | Kp::Moved(_)
                | Kp::Mark(..)
        )
    };
    let after = |list: &[Kp], anchors: &mut dyn Iterator<Item = u32>| -> Option<Vec<u32>> {
        let mut pos = base;
        let mut out = vec![base];
        for k in list {
            match *k {
                // tex.web § 816
                _ if fixed(k) => pos = anchors.next().unwrap_or(now),
                Kp::Box { chr: Some((_, c)), lig, .. } => pos += letters(c, lig)?.len() as u32,
                _ => {}
            }
            out.push(pos);
        }
        Some(out)
    };
    let anchor_chars = || items.iter().zip(chars).filter(|(k, _)| fixed(k)).map(|(_, &c)| c);
    let given = after(items, &mut anchor_chars())?;
    let broken = after(&b.items, &mut anchor_chars())?;
    let mut out = Vec::with_capacity(b.lines.len());
    for line in &b.lines {
        let end = match b.items.get(line.at) {
            None => (now, L::Line),
            Some(Kp::Disc(..)) => match b.points.iter().find(|p| p.0 == line.at) {
                Some(&(_, s, j)) => (given[s] + j as u32, L::Hyphen),
                None => (broken[line.at], L::Line),
            },
            Some(_) => (broken[line.at + 1], L::Line),
        };
        out.push(end);
    }
    let rising = out.iter().try_fold(base, |was, &(e, _)| (e > was && e <= now).then_some(e)).is_some();
    (rising && out.last().is_some_and(|l| l.0 == now)).then_some(out)
}
