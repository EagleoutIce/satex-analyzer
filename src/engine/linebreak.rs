//! TeX's line breaker (tex.web §§ 813-890, Knuth-Plass) for a paragraph with all items,
//! metrics and parameters known. Anything else keeps the line-count interval of [`crate::engine::mode`].

use crate::analysis::facts::LineEnd;
use crate::analysis::machine::Machine;
use crate::engine::builtins::CodeTable;
use crate::engine::mode::Natural;
use crate::engine::tfm::LigKern;
use crate::engine::value::{Glue, Scaled, Value};
use std::collections::HashMap;
use std::rc::Rc;

/// One item of a paragraph's horizontal list, as `line_break` reads it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub enum Kp {
    /// A box, rule or character (`chr`: font and code; `lig`: letters, see [`lig_letter`]).
    Box {
        w: Scaled,
        h: Scaled,
        d: Scaled,
        chr: Option<(u32, u32)>,
        lig: u32,
        /// A line set by the breaker (§ 889): its natural width, which `\unhbox` adds.
        line: Option<Scaled>,
    },
    /// Width, stretch and shrink, each with its order.
    Glue {
        w: Scaled,
        st: Scaled,
        sto: u8,
        sh: Scaled,
        sho: u8,
    },
    /// `explicit` from `\kern` or `\/`, else a font kern.
    Kern {
        w: Scaled,
        explicit: bool,
    },
    Penalty(i64),
    /// It stays in its line, as a node of no size.
    Whatsit,
    /// An insert or adjust: it leaves its line or box with what it holds (§ 655), an adjust's list where recorded. That
    /// is a list of this arena, so a [`VList`] has none.
    Moved(Option<u32>),
    /// A discretionary: pre-break box (none after a `\hyphenchar`, § 1039), replaced item count
    /// (§ 145 `replace_count`), post-break box.
    Disc(Option<Dims>, u8, Option<Dims>),
    /// A mark of a class, its text by index into [`Arena::texts`] or a [`VList`] (§ 141).
    Mark(i64, u32),
}

impl Kp {
    pub(crate) fn glue(g: Glue) -> Kp {
        Kp::Glue { w: g.width, st: g.stretch.amount, sto: g.stretch.order, sh: g.shrink.amount, sho: g.shrink.order }
    }
    /// A box that is no character and no line of the breaker's.
    pub(crate) fn boxed(w: Scaled, h: Scaled, d: Scaled) -> Kp {
        Kp::Box { w, h, d, chr: None, lig: 0, line: None }
    }
    /// Width, height and depth of `items` set side by side.
    fn extent(items: &[Kp]) -> (Scaled, Scaled, Scaled) {
        items.iter().fold((0, 0, 0), |(w, h, d), k| match *k {
            Kp::Box { w: bw, h: bh, d: bd, .. } => (w + bw, h.max(bh), d.max(bd)),
            k => (w + k.width(), h, d),
        })
    }
    pub(crate) fn width(self) -> Scaled {
        match self {
            Kp::Box { w, .. } | Kp::Glue { w, .. } | Kp::Kern { w, .. } => w,
            _ => 0,
        }
    }
    /// § 148 `precedes_break`: glue after it is a breakpoint.
    fn non_discardable(self) -> bool {
        matches!(self, Kp::Box { .. } | Kp::Whatsit | Kp::Moved(_) | Kp::Disc(..) | Kp::Mark(..))
    }
    /// § 655: whether it leaves its line or box for the list around it.
    pub(crate) fn moves_out(self) -> bool {
        matches!(self, Kp::Moved(_) | Kp::Mark(..))
    }
}

/// The recorded lists, hash-consed: a list is the id of its last node. Copies share older lists.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Arena {
    nodes: crate::fixed::Chunked<(Kp, u32, u32)>,
    /// Per node: the characters set when it was last pushed, i.e. where a line breaks in the text.
    /// Not part of the node, so lists stay shared.
    chars: crate::fixed::Chunked<u32>,
    index: crate::fixed::SharedMap<(Kp, u32), u32>,
    /// Per list: the node a push onto it gave last. A repeated push (a second pass, a repeated
    /// text) finds its node here, checked, without the walk through `index`.
    next: crate::fixed::Chunked<u32>,
    pub(crate) texts: crate::fixed::Chunked<std::rc::Rc<[crate::engine::tex::Token]>>,
}

impl Arena {
    /// `self` with every list `other` holds, under `other`'s names, plus its own new ones past them.
    /// Lists are asked for by name, so extra ones change nothing up to `most` (`limits.list_items`).
    /// `None` where `other` holds over half of that bound, or is not `self` grown. The counts of its
    /// lists stay `self`'s: an open paragraph shares its first items (the indent) with later ones, which
    /// `other` counted last.
    pub(crate) fn grown(&self, other: &Arena, most: usize) -> Option<Arena> {
        let same = other.nodes.starts_with(&self.nodes) && other.texts.starts_with(&self.texts);
        (same && other.nodes.len() <= most / 2).then(|| {
            let mut all = other.clone();
            let apart = self.chars.differing(&other.chars, |mine, theirs| mine.is_none() || mine == theirs);
            apart.into_iter().for_each(|i| all.chars[i] = self.chars[i]);
            all
        })
    }

    /// The counts of the open list `id` where a run goes on from another run's state `then`: the items that
    /// run pushed since both stood alike (`met`) count `by` characters more, the older ones as `mine`.
    pub(crate) fn recount(&mut self, mut id: u32, [mine, met, then]: [&Arena; 3], by: i64) {
        while let Some(i) = id.checked_sub(1).map(|i| i as usize) {
            let (Some(&(_, before, _)), Some(&counted)) = (self.nodes.get(i), then.chars.get(i)) else { return };
            let old = mine.chars.get(i).filter(|_| met.chars.get(i) == Some(&counted));
            self.chars[i] = old.copied().unwrap_or_else(|| u32::try_from(i64::from(counted) + by).unwrap_or(counted));
            id = before;
        }
    }

    /// Whether `self` holds every list of `other` under the same names.
    pub(crate) fn holds(&self, other: &Arena) -> bool {
        self.nodes.starts_with(&other.nodes) && self.texts.starts_with(&other.texts)
    }
}

/// A box's width, height and depth.
type Dims = (Scaled, Scaled, Scaled);

/// `Kp::Box`'s `lig` of a character that is no ligature.
pub(crate) const LIG_NONE: u32 = 0;
/// A ligature whose letters are not followed.
pub(crate) const LIG_OPEN: u32 = u32::MAX;

/// Ligature `had` with letter `c` joined on (§ 143 `lig_ptr`): up to three
/// codes below 256, their count in the top byte.
pub(crate) fn lig_letter(had: u32, c: u32) -> u32 {
    let n = had >> 24;
    if had == LIG_OPEN || n >= 3 || c > 255 {
        return LIG_OPEN;
    }
    (had & 0xff_ffff) | c << (8 * n) | (n + 1) << 24
}

/// The letters of character `c` with `lig`; `None` where not followed.
pub(crate) fn letters(c: u32, lig: u32) -> Option<Vec<u32>> {
    match lig {
        LIG_NONE => Some(vec![c]),
        LIG_OPEN => None,
        l => Some((0..l >> 24).map(|i| l >> (8 * i) & 0xff).collect()),
    }
}

const INF_BAD: i64 = 10000;
/// tex.web § 157 `inf_penalty` and `eject_penalty`: never break, always break.
pub(crate) const INF_PENALTY: i64 = INF_BAD;
pub(crate) const EJECT_PENALTY: i64 = -INF_PENALTY;
const AWFUL: i64 = 0o7777777777;
pub(crate) const DECENT: u8 = 2;
const DEPLORABLE: i64 = 100000;
/// A line's fitness class is not known.
pub(crate) const UNFIT: u8 = 4;

impl Machine<'_> {
    /// The last item of the recorded list `items` and the list before it.
    pub(crate) fn kp_last(&self, items: Option<u32>) -> Option<(Kp, u32)> {
        let id = items.filter(|&i| i > 0)?;
        let &(item, prev, _) = self.kp.nodes.get(id as usize - 1)?;
        Some((item, prev))
    }

    /// `item` goes onto the paragraph's recorded list `items`.
    pub(crate) fn kp_push(&mut self, items: &mut Option<u32>, item: Kp) {
        let Some(prev) = *items else { return };
        let chars = self.out.facts.text.at.len() as u32;
        let a = &mut self.kp;
        // A list whose nodes a restored path no longer holds is dropped.
        let Some(len) = (prev == 0).then_some(0).or_else(|| a.nodes.get(prev as usize - 1).map(|n| n.2)) else {
            *items = None;
            return;
        };
        let full = a.nodes.len() >= self.cfg.limits.list_items;
        if full || len as usize >= self.cfg.limits.paragraph_items {
            // This list (or every later one) is not recorded. Reported, with the setting to raise.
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
        // Only a changed count unshares the chunk.
        if a.chars[id as usize - 1] != chars {
            a.chars[id as usize - 1] = chars;
        }
        *items = Some(id);
    }

    /// tex.web §§ 656-657: the stretch and shrink of the recorded list `items`, per order.
    pub(crate) fn kp_glue(items: &[Kp]) -> [[Scaled; 4]; 2] {
        let mut total = [[0; 4]; 2];
        for k in items {
            if let Kp::Glue { st, sto, sh, sho, .. } = *k {
                total[0][usize::from(sto.min(3))] += st;
                total[1][usize::from(sho.min(3))] += sh;
            }
        }
        // TeX adds in 32-bit words, and a sum past them wraps.
        total.map(|t| t.map(|s| Scaled::from(s as i32)))
    }

    /// `\unskip` and relatives remove the recorded tail, if it is the item `last` names.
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

    /// The characters set when each item of list `id` was pushed.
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

    /// The recorded list of the segment of `n` ending here and where its first line starts
    /// (§ 879), where the list is the one the segment's summary counts.
    fn segment(&self, n: &Natural) -> Option<(Vec<Kp>, usize)> {
        let items = self.kp_list(n.para.items?);
        let start = if n.para.lines == (0, 0) { 0 } else { skip_discardable(&items, 0) };
        let (w, h, d) = Kp::extent(&items[start..]);
        let summary = [n.along, n.height.at_least_zero(), n.depth.at_least_zero()].map(|x| x.known());
        (summary == [Some(w), Some(h), Some(d)]).then_some((items, start))
    }

    /// pdfTeX with margin kerning or font expansion breaks lines satex does not follow. Each line
    /// still holds whole every part of the list that has no breakpoint (§ 866), so the widest part
    /// bounds a line from below: its characters and font kerns shrunk as far as `\pdffontexpand`
    /// lets any font, a character hung into each margin as far as any `\lpcode` and `\rpcode`
    /// of the list's, and nothing else on the line narrower than nothing. By how much that is
    /// still wider than the line, with the line's width; `None` where it is not or is not known.
    pub(crate) fn stuck_part(&mut self, n: &Natural) -> Option<(Scaled, Scaled)> {
        let p = n.para;
        // What moves or adds glue and kerns (`\pdfadjustinterwordglue`) is not in the list.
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
        let (items, _) = hyphenate(&mut Set(self, p.language), &items, start, uchyph)?;
        // A glue at its least: with it nothing on a line is below zero wide.
        let least = |w: Scaled, sh: Scaled, order: u8| (order == 0 || sh == 0).then_some(w - sh).filter(|l| *l >= 0);
        let mut around = 0;
        for (name, on_each) in [("leftskip", true), ("rightskip", true), ("parfillskip", false)] {
            let g = self.glue_parameter(name)?;
            around += least(g.width, g.shrink.amount, g.shrink.order)? * Scaled::from(on_each);
        }
        // A part: what shrinks with its font, and its negative kerns.
        let (mut widest, mut part, mut chars) = (0, (0, 0), std::collections::BTreeSet::new());
        // How many items a break before them takes away (§ 882), and whether a break sets
        // characters the list does not name.
        let (mut replaced, mut reset) = (0u8, false);
        for (i, k) in items[start..].iter().enumerate() {
            let gone = replaced > 0;
            replaced = replaced.saturating_sub(1);
            let ends = match *k {
                Kp::Box { w: 0.., chr: Some(c), .. } => {
                    chars.insert(c);
                    false
                }
                // The paragraph's indent: an empty box hangs no character out.
                Kp::Box { w: 0.., h: 0, d: 0, chr: None, .. } if i == 0 && p.lines == (0, 0) => false,
                Kp::Kern { explicit: false, .. } | Kp::Whatsit | Kp::Moved(_) | Kp::Mark(..) => false,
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
                // Below zero, it would make room for the others on its line.
                (at_least >= 0).then_some(())?;
                (widest, part) = (widest.max(at_least), (0, 0));
            }
        }
        let mut hang = [0; 2];
        let mut fonts = std::collections::BTreeSet::new();
        for (font, c) in chars {
            // A break in a word of the font sets its hyphen at the margin (§ 903).
            let hyphen = fonts
                .insert(font)
                .then(|| self.font_field(font, "hyphenchar").as_int())
                .flatten()
                .and_then(|h| u32::try_from(h).ok());
            let quad = self.font_dimen(font, 6)?.as_dimen().filter(|q| *q >= 0)?;
            for c in [Some(c), hyphen].into_iter().flatten() {
                let codes = if reset { [1000; 2] } else { self.margin_codes(font, c)? };
                // pdfTeX `char_pw`: the code is thousandths of the quad, at most 1000, rounded.
                hang = [0, 1].map(|side| hang[side].max(quad * codes[side].clamp(0, 1000) / 1000 + 1));
            }
        }
        let excess = widest + around - hang[0] - hang[1] - width;
        (excess > 0).then_some((excess, width))
    }

    /// The lines the segment of `n` ending here breaks into, with the last line's fitness class,
    /// where all is known. `last`: at `\par` (§ 816), else at a forced break.
    pub(crate) fn break_lines(&mut self, n: &Natural, last: bool) -> Option<(Vec<Broken>, u8)> {
        let p = n.para;
        if p.lost || p.rough && p.lines.1 > 0 {
            return None;
        }
        let first = p.lines == (0, 0);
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
        if even.is_some() && breaks.last() != Some(&(at, params)) {
            breaks.push((at, params));
        }
        p.items?;
        // § 826: reported once per paragraph; the break goes on with the shrink made finite.
        // Glue in the list is counted as it comes (`Machine::shrink_found`).
        if (skips[0] || skips[1] || last && skips[2])
            && let Some((_, at)) = self.file_call
        {
            let message = "Infinite glue shrinkage found in a paragraph";
            self.diagnose(crate::analysis::facts::Severity::Warning, "infinite-shrinkage", at, message.into());
        }
        let (mut items, start) = self.segment(n)?;
        items.iter_mut().for_each(|k| _ = finite_shrink(k));
        if p.fit == UNFIT && params.dem[1] != 0 {
            return None;
        }
        let fit0 = if p.fit == UNFIT { DECENT } else { p.fit };
        if even.is_none() {
            // Lines of several widths are not broken, but where no first line fits, a second pass is made.
            if no_first_line(items, start, fit0, last, &params) {
                self.build_trie(Value::Int(1));
            }
            return None;
        }
        let chars = self.kp_chars(p.items?);
        let b = line_break(items.clone(), start, fit0, last, &params, &mut Set(self, p.language))?;
        if b.second {
            self.build_trie(Value::Int(1));
        }
        let text = &self.out.facts.text;
        // The paragraph's own start: the count before its first item, wherever the paragraph stands (a node's).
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

    /// The lines of a paragraph outside any horizontal list go into [`crate::analysis::facts::Text::lines`].
    /// `None`: not known.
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

/// What `line_break` reads beyond the list: codes, fonts and hyphenation tables. The machine
/// answers from its state, a plugin from a finished run's.
pub(crate) trait Tables {
    /// `\lccode`, `None` unknown.
    fn lower(&mut self, c: u32) -> Option<i64>;
    /// `\hyphenchar` of a font, `None` unknown.
    fn hyphen_char(&mut self, font: u32) -> Option<i64>;
    /// A font's metrics and size.
    fn metrics(&mut self, font: u32) -> Option<(Rc<crate::engine::tfm::Metrics>, Scaled)>;
    /// The language's patterns and exceptions.
    fn patterns(&mut self) -> Option<crate::engine::hyph::HyphTables>;
    /// `\lefthyphenmin` and `\righthyphenmin` (§ 1091).
    /// `None` where either is not known.
    fn mins(&mut self) -> Option<(usize, usize)>;
}

/// The machine's state, and what the paragraph is hyphenated by ([`crate::engine::mode::Para::language`]).
struct Set<'a, 'm>(&'a mut Machine<'m>, Option<crate::engine::hyph::Language>);

impl Tables for Set<'_, '_> {
    fn lower(&mut self, c: u32) -> Option<i64> {
        self.0.char_code_known(CodeTable::Lower, char::from_u32(c)?)
    }
    fn hyphen_char(&mut self, font: u32) -> Option<i64> {
        self.0.font_field(font, "hyphenchar").as_int()
    }
    fn metrics(&mut self, font: u32) -> Option<(Rc<crate::engine::tfm::Metrics>, Scaled)> {
        Some((self.0.font_metrics(font)?, self.0.font_size(font)?))
    }
    fn patterns(&mut self) -> Option<crate::engine::hyph::HyphTables> {
        self.0.hyph_tables(self.1?)
    }
    fn mins(&mut self) -> Option<(usize, usize)> {
        let ([_, left, right], capitals) = self.1?;
        // LuaTeX read `\uchyph` with the words, `hyphenate` takes the paragraph's end's.
        let luatex = self.0.out.plugins.engine.has_luatex();
        (!luatex || capitals == (self.0.int_parameter("uchyph")? > 0)).then_some((left.into(), right.into()))
    }
}

/// The parameters `line_break` reads (tex.web §§ 236-247), all known, with `\looseness` 0 and
/// `\lastlinefit` 0 or less. Other values are not followed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Params {
    /// The width of every line (`\hsize`, or a uniform `\parshape`).
    pub width: Scaled,
    /// `\linepenalty`, `\adjdemerits`, `\doublehyphendemerits`,
    /// `\finalhyphendemerits`, `\hyphenpenalty`, `\exhyphenpenalty`.
    pub dem: [i64; 6],
    pub tolerance: i64,
    pub pretolerance: i64,
    pub uchyph: i64,
    pub emergency: Scaled,
    pub left: Glue,
    pub right: Glue,
    pub fill: Glue,
}

impl Params {
    /// The parameters `cx` gives through `int` and `glue`; `None` where one is not known.
    pub(crate) fn read<C>(
        width: Scaled,
        emergency: Option<Scaled>,
        cx: &mut C,
        int: impl Fn(&mut C, &str) -> Option<i64>,
        glue: impl Fn(&mut C, &str) -> Option<Glue>,
    ) -> Option<Params> {
        #[rustfmt::skip]
        let [loose, line, adj, double, fin, hyph, ex, tol, fit, pretol, uc] = [
            "looseness", "linepenalty", "adjdemerits", "doublehyphendemerits", "finalhyphendemerits",
            "hyphenpenalty", "exhyphenpenalty", "tolerance", "lastlinefit", "pretolerance", "uchyph",
        ]
        .map(|name| int(cx, name));
        if loose? != 0 || fit? > 0 {
            return None;
        }
        Some(Params {
            width,
            dem: [line?, adj?, double?, fin?, hyph?, ex?],
            tolerance: tol?,
            pretolerance: pretol?,
            uchyph: uc?,
            emergency: emergency?,
            left: glue(cx, "leftskip")?,
            right: glue(cx, "rightskip")?,
            fill: glue(cx, "parfillskip")?,
        })
    }
}

/// What [`line_break`] made: the lines, the last line's fitness class, the list it broke (hyphenated
/// in the second pass), and each discretionary hyphen: its index, its word's first letter's index and
/// the word's letters before it.
pub(crate) struct Breaking {
    pub lines: Vec<Broken>,
    pub fit: u8,
    pub items: Vec<Kp>,
    pub points: Vec<(usize, usize, usize)>,
    /// Whether the pass without hyphenation failed (§ 863).
    pub second: bool,
}

/// `items` as `line_break` starts on them (§ 816), and the pass over them.
fn first_pass(mut items: Vec<Kp>, start: usize, fit0: u8, last: bool, p: &Params) -> Option<(Vec<Kp>, Pass)> {
    if last {
        // § 816: a final glue becomes `\penalty10000`, then `\parfillskip`.
        if matches!(items.last(), Some(Kp::Glue { .. })) {
            items.pop();
        }
        items.push(Kp::Penalty(INF_PENALTY));
        items.push(Kp::glue(p.fill));
    }
    // § 825: infinite shrink is an error TeX makes finite.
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

/// Whether the pass without hyphenation finds no feasible first line (§ 863), whatever the widths of later ones.
fn no_first_line(items: Vec<Kp>, start: usize, fit0: u8, last: bool, p: &Params) -> bool {
    first_pass(items, start, fit0, last, p)
        .is_some_and(|(items, pass)| p.pretolerance < 0 || matches!(pass.run(&items, p.pretolerance, false), Err(true)))
}

/// tex.web §§ 813-890 `line_break` of `items` from `start` (past a forced break, with the line
/// before at fitness `fit0`), at `\par` when `last`.
pub(crate) fn line_break(
    items: Vec<Kp>,
    start: usize,
    fit0: u8,
    last: bool,
    p: &Params,
    tables: &mut impl Tables,
) -> Option<Breaking> {
    let (items, pass) = first_pass(items, start, fit0, last, p)?;
    let done = |items, points, (lines, fit), second| Breaking { lines, fit, items, points, second };
    // § 863: a pass without hyphenation, one with it, one with `\emergencystretch`.
    if p.pretolerance >= 0
        && let Ok(r) = pass.run(&items, p.pretolerance, false)
    {
        return Some(done(items, Vec::new(), r, false));
    }
    let (hyphenated, points) = hyphenate(tables, &items, start, p.uchyph)?;
    if let Ok(r) = pass.run(&hyphenated, p.tolerance, p.emergency <= 0) {
        return Some(done(hyphenated, points, r, true));
    }
    let mut third = pass;
    third.bg[1] += p.emergency;
    let r = (p.emergency > 0).then(|| third.run(&hyphenated, p.tolerance, true).ok()).flatten()?;
    Some(done(hyphenated, points, r, true))
}

/// Where a discretionary went: its item, its word's first letter, the letters before it.
type Placed = (usize, usize, usize);
/// A discretionary's pre-break width, replaced items and post-break width.
type Passed = (Dims, u8, Option<Dims>);

/// §§ 894-918: the second pass's list, with a discretionary hyphen at each hyphenation point of
/// each word after glue. `None` where a word is not followed exactly (ligatures with the hyphen,
/// boundary characters, unknown codes or patterns).
fn hyphenate(t: &mut impl Tables, items: &[Kp], start: usize, uc: i64) -> Option<(Vec<Kp>, Vec<Placed>)> {
    let (left, right) = t.mins()?;
    let tables = t.patterns();
    let mut out: Vec<Kp> = items[..start].to_vec();
    // Discretionaries after an item, with the word's first letter and the letters before it.
    let mut points: HashMap<usize, (Dims, (usize, usize))> = HashMap::new();
    // Discretionaries before an item: pre-break, replaced items, post-break.
    let mut passed: HashMap<usize, (Passed, (usize, usize))> = HashMap::new();
    let mut placed = Vec::new();
    let letters_at = |k: Option<&Kp>| match k {
        Some(&Kp::Box { chr: Some((f, c)), lig, .. }) => Some((f, letters(c, lig))),
        _ => None,
    };
    for i in start..items.len() {
        if !matches!(items[i], Kp::Glue { .. }) {
            continue;
        }
        // § 896: the first letter after the glue.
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
        // §§ 897-898: the letters, a ligature's all or none, font kerns between them.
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
        // § 899: what follows must permit hyphenation.
        let ok = loop {
            match items.get(e) {
                Some(Kp::Box { chr: Some(_), .. } | Kp::Kern { explicit: false, .. }) => e += 1,
                None | Some(Kp::Whatsit | Kp::Moved(_) | Kp::Glue { .. } | Kp::Penalty(_) | Kp::Kern { .. }) => {
                    break true;
                }
                _ => break false,
            }
        };
        if !ok {
            continue;
        }
        let hyf = crate::engine::hyph::hyf(tables.as_ref()?, &word);
        let (m, z) = t.metrics(hf)?;
        // § 915: the pre-break text ends in the hyphen, then the font's right boundary.
        let bchar = m.boundary_char();
        let hyphen_end = match bchar.and_then(|bc| m.lig_kern(hyf_char, bc, z)) {
            None => 0,
            Some(LigKern::Kern(x)) => x,
            Some(LigKern::Lig { .. }) => return None,
        };
        let b = m.char_box(hyf_char, z)?;
        let b = crate::engine::tfm::CharBox { width: b.width + hyphen_end, ..b };
        for j in left..=word.len() - right {
            if hyf[j].is_multiple_of(2) {
                continue;
            }
            let (k, next) = (at[j - 1], at[j]);
            let Some(&Kp::Box { w, h, d, chr: Some((_, prev)), .. }) = items.get(k) else {
                return None;
            };
            // § 916: a left boundary program puts material at the start of the post-break text.
            let first = letters_at(items.get(next)).and_then(|(_, l)| l)?[0];
            if m.left_boundary(first, z).is_some() {
                return None;
            }
            let disc = if k == next {
                // §§ 913-916, inside ligature `k`: its letters up to the point and the hyphen before
                // the break, the rest after it, with its kern to the next letter.
                let l = letters_at(items.get(k)).and_then(|(_, l)| l)?;
                let cut = j - at.iter().position(|&x| x == k)?;
                let mut pre_letters = l[..cut].to_vec();
                pre_letters.push(hyf_char);
                let pre = reconstitute(&m, z, &pre_letters)?;
                let (kern, follow) = match items.get(k + 1) {
                    Some(&Kp::Kern { explicit: false, .. }) => (1, items.get(k + 2)),
                    n => (0, n),
                };
                let (mut post, last) = reconstitute(&m, z, &l[cut..])?;
                match letters_at(follow) {
                    Some((f, l)) if f == hf => match m.lig_kern(last, l?[0], z) {
                        None => {}
                        Some(LigKern::Kern(x)) => post.0 += x,
                        Some(LigKern::Lig { .. }) => return None,
                    },
                    Some(_) => return None,
                    // The word ends here: its right boundary follows, as in the list.
                    None if bchar.is_some_and(|bc| m.lig_kern(last, bc, z).is_some()) => return None,
                    None => {}
                }
                let pre = ((pre.0.0 + hyphen_end, pre.0.1, pre.0.2), pre.1);
                (pre.0, 1 + kern, Some(post))
            } else {
                // § 909: a kern with the hyphen, or with the next letter, passes the hyphen at this
                // letter. The discretionary goes before it and replaces it and its kern (§§ 914-918).
                // Its pre-break text is the letter, the kern with the hyphen, and the hyphen (§ 915).
                let with_hyphen = match m.lig_kern(prev, hyf_char, z) {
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
                    continue;
                }
                let pre = (w + with_hyphen.unwrap_or(0) + b.width, h.max(b.height), d.max(b.depth));
                (pre, 1 + u8::from(between.is_some()), None)
            };
            // Two discretionaries at one item are not followed.
            if passed.insert(k, (disc, (s, j))).is_some() {
                return None;
            }
        }
    }
    for (i, k) in items.iter().enumerate().skip(start) {
        if let Some(&((pre, r, post), (s, j))) = passed.get(&i) {
            placed.push((out.len(), s, j));
            out.push(Kp::Disc(Some(pre), r, post));
        }
        out.push(*k);
        if let Some(&(pre, (s, j))) = points.get(&i) {
            placed.push((out.len(), s, j));
            out.push(Kp::Disc(Some(pre), 0, None));
        }
    }
    Some((out, placed))
}

/// §§ 906-911 `reconstitute`: `letters` set with their ligatures and kerns (only `=:` followed),
/// and the last character.
fn reconstitute(m: &crate::engine::tfm::Metrics, z: Scaled, letters: &[u32]) -> Option<(Dims, u32)> {
    let (items, last) = set_letters(m, z, 0, letters)?;
    Some((Kp::extent(&items), last))
}

/// `letters` as the main loop sets them (§§ 1034-1040): a box per character or `=:` ligature, its
/// letters in `lig`, font kerns between; the last character. `None` for another ligature or a missing character.
pub(crate) fn set_letters(
    m: &crate::engine::tfm::Metrics,
    z: Scaled,
    font: u32,
    letters: &[u32],
) -> Option<(Vec<Kp>, u32)> {
    let mut items = Vec::new();
    let mut put = |c: u32, lig: u32, kern: Option<Scaled>| {
        let b = m.char_box(c, z)?;
        items.push(Kp::Box { w: b.width, h: b.height, d: b.depth, chr: Some((font, c)), lig, line: None });
        if let Some(w) = kern {
            items.push(Kp::Kern { w, explicit: false });
        }
        Some(())
    };
    let (&first, rest) = letters.split_first()?;
    let (mut cur, mut lig) = (first, LIG_NONE);
    for &next in rest {
        match m.lig_kern(cur, next, z) {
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

/// § 869: past a discretionary with a pre-break text, and its replacement too.
fn after_break(items: &[Kp], e: usize) -> usize {
    match items.get(e) {
        Some(Kp::Disc(_, r, _)) => e + 1 + usize::from(*r),
        _ => e,
    }
}

/// § 879: after a break, glue, penalties and explicit kerns are discarded.
fn skip_discardable(items: &[Kp], mut s: usize) -> usize {
    while matches!(items.get(s), Some(Kp::Glue { .. } | Kp::Penalty(_) | Kp::Kern { explicit: true, .. })) {
        s += 1;
    }
    s
}

/// § 668 `vpack`: width, natural height and depth of a vertical list, with depth at most `max`.
pub(crate) fn vpack(items: &[Kp], max: Scaled) -> [Scaled; 3] {
    let [mut w, mut x, mut d] = [0; 3];
    for k in items {
        match *k {
            Kp::Box { w: bw, h, d: bd, .. } => (w, x, d) = (w.max(bw), x + d + h, bd),
            Kp::Glue { w: g, .. } | Kp::Kern { w: g, .. } => (x, d) = (x + d + g, 0),
            _ => {}
        }
    }
    if d > max { [w, x + d - max, max] } else { [w, x, d] }
}

/// §§ 826, 976: makes infinite shrink finite. Returns whether `k` had any, which is an error.
fn finite_shrink(k: &mut Kp) -> bool {
    match k {
        Kp::Glue { sho, sh, .. } if *sho > 0 && *sh != 0 => std::mem::take(sho) > 0,
        _ => false,
    }
}

/// §§ 970-974 `vert_break`: the best break of a vertical list for height `h` and depth `dmax`
/// (the list's length if none), and how many glues it met shrank infinitely.
fn vert_break(items: &mut [Kp], h: Scaled, dmax: Scaled) -> (usize, usize) {
    let mut infinite = 0;
    let (mut cur, mut prev_dp, mut st, mut sh, mut best, mut least) = (0, 0, [0; 4], 0, 0, AWFUL);
    for i in 0..=items.len() {
        let pi = match items.get(i) {
            None => Some(EJECT_PENALTY),
            Some(Kp::Glue { .. }) => (i > 0 && items[i - 1].non_discardable()).then_some(0),
            Some(Kp::Kern { .. }) => matches!(items.get(i + 1), Some(Kp::Glue { .. })).then_some(0),
            Some(Kp::Penalty(p)) => Some(*p),
            _ => None,
        };
        if let Some(pi) = pi.filter(|&p| p < INF_PENALTY) {
            // § 975.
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
    (best, infinite)
}

/// A recorded vertical list kept in the environment ([`Value::List`]).
pub(crate) type VList = (Rc<[Kp]>, Rc<[Rc<[crate::engine::tex::Token]>]>);

pub(crate) fn vlist(value: Value) -> Option<VList> {
    match value {
        Value::List(items, texts) => Some((items, texts)),
        _ => None,
    }
}

/// `a` then `b` as one list, with the marks of `b` pointing past the texts of `a`.
pub(crate) fn vlist_cat((items, texts): VList, b: Option<VList>) -> VList {
    let Some((more, more_texts)) = b else { return (items, texts) };
    let moved = more.iter().map(|k| match *k {
        Kp::Mark(c, t) => Kp::Mark(c, t + texts.len() as u32),
        k => k,
    });
    (items.iter().copied().chain(moved).collect(), texts.iter().chain(more_texts.iter()).cloned().collect())
}

pub(crate) fn list_value(list: Option<VList>) -> Value {
    list.map_or(Value::Unknown, |(items, texts)| Value::List(items, texts))
}

/// §§ 977-979 `vsplit` to `h`: the part split off, the rest as `prune_page_top` (§ 968) leaves
/// it below `\splittopskip` `top`, the items it discards (etex.ch `\splitdiscards`), and the
/// number of glues in error.
pub(crate) fn vsplit_list(items: &[Kp], h: Scaled, dmax: Scaled, mut top: Glue) -> ([Vec<Kp>; 3], usize) {
    let mut items = items.to_vec();
    let (at, infinite) = vert_break(&mut items, h, dmax);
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
            _ => kept.push(k),
        }
    }
    items.truncate(at);
    ([items, kept, disc], infinite)
}

/// § 108.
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

/// One line `line_break` made: its height, depth, its natural width less shrink against the line
/// width (§ 664), the item it ends at (the list's length at the end), and its glue set (§§ 658, 664):
/// the ratio (negative when it shrinks) and the stretch order.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Broken {
    pub(crate) height: Scaled,
    /// Its list's natural width, which `\unhbox` adds (§ 889).
    pub(crate) natural: Scaled,
    /// It ends at a discretionary (§ 890 adds `\brokenpenalty`).
    pub(crate) disc: bool,
    pub(crate) depth: Scaled,
    pub(crate) excess: Scaled,
    pub(crate) at: usize,
    pub(crate) set: (f64, u8),
}

#[derive(Clone, Copy)]
struct Pass {
    width: Scaled,
    bg: [i64; 6],
    /// `\linepenalty`, `\adjdemerits`, double and final hyphen demerits, `\hyphenpenalty`, `\exhyphenpenalty`.
    dem: [i64; 6],
    start: usize,
    fit0: u8,
    end_hyphenated: bool,
}

struct Active {
    start: usize,
    /// The post-break text the line starts with (§ 840).
    post: Option<Dims>,
    fit: u8,
    hyphenated: bool,
    total: i64,
    passive: Option<usize>,
}

impl Pass {
    /// §§ 829-860, 863-875 with `\looseness`=0 and one line width. All active nodes are one class. The error: whether no
    /// first line was feasible.
    fn run(&self, items: &[Kp], threshold: i64, last_pass: bool) -> Result<(Vec<Broken>, u8), bool> {
        let n = items.len();
        let mut pre = vec![[0i64; 6]; n + 1];
        for (i, k) in items.iter().enumerate() {
            pre[i + 1] = pre[i];
            add(&mut pre[i + 1], *k);
        }
        // Break positions: (item, previous passive, pre-break box).
        let mut passive: Vec<(usize, Option<usize>, Option<Dims>)> = Vec::new();
        let mut active =
            vec![Active { start: self.start, post: None, fit: self.fit0, hyphenated: false, total: 0, passive: None }];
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
                // § 869: `try_break` at a discretionary's penalty, none at 10000 or more (§ 831).
                Some(Kp::Disc(b, ..)) => match if b.is_some() { hyph } else { ex } {
                    p if p >= INF_PENALTY => continue,
                    p => (p.max(EJECT_PENALTY), true, *b),
                },
                _ => continue,
            };
            let mut minimal = [AWFUL; 4];
            let mut best: [Option<usize>; 4] = [None; 4];
            let mut minimum = AWFUL;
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
                let shortfall = self.width - s[0];
                let (b, fit) = if shortfall > 0 {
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
                };
                let mut artificial = false;
                let stays = if b > INF_BAD || pi == EJECT_PENALTY {
                    // § 854.
                    if last_pass && minimum == AWFUL && ri + 1 == count && kept.is_empty() {
                        artificial = true;
                    } else if b > threshold {
                        continue;
                    }
                    false
                } else if b > threshold {
                    kept.push(r);
                    continue;
                } else {
                    true
                };
                // § 859.
                let mut d = 0;
                if !artificial {
                    d = line_pen + b;
                    d = if d.abs() >= 10000 { 100000000 } else { d * d };
                    if pi > 0 {
                        d += pi * pi;
                    } else if pi < 0 && pi > EJECT_PENALTY {
                        d -= pi * pi;
                    }
                    if hyphenated && r.hyphenated {
                        d += if e < n { double } else { fin };
                    }
                    if (i16::from(fit) - i16::from(r.fit)).abs() > 1 {
                        d += adj;
                    }
                }
                d += r.total;
                if d <= minimal[usize::from(fit)] {
                    minimal[usize::from(fit)] = d;
                    passive.push((e, r.passive, brk));
                    best[usize::from(fit)] = Some(passive.len() - 1);
                    minimum = minimum.min(d);
                }
                if stays {
                    kept.push(r);
                }
            }
            active = kept;
            // § 836.
            if minimum < AWFUL {
                let limit = if adj.abs() >= AWFUL - minimum { AWFUL - 1 } else { minimum + adj.abs() };
                let next = after_break(items, e);
                // § 840: nothing is discarded after a post-break text.
                let post = match items.get(e) {
                    Some(&Kp::Disc(_, _, p)) => p,
                    _ => None,
                };
                for fit in 0..4u8 {
                    if minimal[usize::from(fit)] <= limit {
                        active.push(Active {
                            start: if post.is_some() { next } else { skip_discardable(items, next) },
                            post,
                            fit,
                            hyphenated,
                            total: minimal[usize::from(fit)],
                            passive: best[usize::from(fit)],
                        });
                    }
                }
            }
            if active.is_empty() {
                return Err(passive.is_empty());
            }
            if e == n {
                // § 874: the fewest demerits, first on ties, among nodes made at the end.
                let ends = || active.iter().filter(|r| r.passive.is_some_and(|q| passive[q].0 == n));
                // A forced break mid-paragraph keeps a node per fitness class (§ 836). With
                // `\adjdemerits` the lines after it choose among them, which this segment cannot know.
                if !self.end_hyphenated && adj != 0 && ends().any(|r| ends().any(|o| o.fit != r.fit)) {
                    return Err(false);
                }
                let mut bestr: Option<&Active> = None;
                for r in ends() {
                    if bestr.is_none_or(|b| r.total < b.total) {
                        bestr = Some(r);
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
                let (mut from, mut post) = (self.start, None);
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
                        // § 889 `hpack`: natural width past its finite shrink (§ 664).
                        let mut s = pre[to];
                        for ((x, y), b) in s.iter_mut().zip(pre[from.min(to)]).zip(self.bg) {
                            *x += b - y;
                        }
                        let ends = [brk, post].into_iter().flatten().map(|b| b.0).sum::<Scaled>();
                        let (natural, width) = (s[0] + ends, self.width);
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
    /// `item` goes onto the current paragraph's recorded list. `None` stops following it.
    pub(crate) fn record_item(&mut self, item: Option<Kp>) {
        let Some(mut n) = *self.natural else { return };
        match item {
            Some(k) => self.kp_push(&mut n.para.items, k),
            None => n.para.items = None,
        }
        *self.natural = Some(n);
    }

    /// Arena list `id` as a list of its own, with its marks' texts.
    pub(crate) fn vlist_of(&self, id: u32) -> VList {
        self.vlist(self.kp_list(id))
    }

    /// `items` of the arena as a list of its own.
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

    /// The list in engine slot `key`. Empty before any.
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

/// Where each line of `b` ends in the text. `items` is the list given to the breaker, `chars` the
/// characters set when each item was pushed, `base` those before the segment, `now` at its end.
/// Glue, character-less boxes, explicit kerns, penalties, whatsits and marks fix the count; a
/// character box's count is its letters after the last such item (§ 1034). `None` where the counts
/// do not rise along the lines (a list copied from a box, `\unhbox`).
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
                | Kp::Moved(_)
                | Kp::Mark(..)
        )
    };
    // The count after each item of a list. Its fixed items, in order, have counts `anchors`.
    let after = |list: &[Kp], anchors: &mut dyn Iterator<Item = u32>| -> Option<Vec<u32>> {
        let mut pos = base;
        let mut out = vec![base];
        for k in list {
            match *k {
                // `\parfillskip` and its penalty (§ 816) come after the given list.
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
                // After an explicit hyphen: a character of the text.
                None => (broken[line.at], L::Line),
            },
            Some(_) => (broken[line.at + 1], L::Line),
        };
        out.push(end);
    }
    let rising = out.iter().try_fold(base, |was, &(e, _)| (e > was && e <= now).then_some(e)).is_some();
    (rising && out.last().is_some_and(|l| l.0 == now)).then_some(out)
}
