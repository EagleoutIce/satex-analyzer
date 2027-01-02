//! Assignments and catcode changes.

use super::*;
use crate::analysis::facts::Code;

impl<'a> Machine<'a> {
    pub fn defer_after_group(&mut self) {
        let Some(token) = self.next_token() else { return };
        self.env.save_after(token);
    }

    /// A definition independent of the old value, so a scratch register does not drag in its last
    /// writer.
    pub fn assign(&mut self, name: Sym, value: crate::engine::value::Value, global: bool, span: Span) {
        self.assign_through(name, name, value, global, span);
    }

    pub fn assign_through(
        &mut self,
        via: Sym,
        name: Sym,
        value: crate::engine::value::Value,
        global: bool,
        span: Span,
    ) {
        self.assign_with(via, name, value, global, span, false);
    }

    pub fn assign_from_old(
        &mut self,
        via: Sym,
        name: Sym,
        value: crate::engine::value::Value,
        global: bool,
        span: Span,
    ) {
        self.assign_with(via, name, value, global, span, true);
    }

    pub(super) fn assign_with(
        &mut self,
        via: Sym,
        name: Sym,
        value: crate::engine::value::Value,
        global: bool,
        span: Span,
        derived: bool,
    ) {
        // An assignment a macro makes on behalf of a register the file named
        // (`\setlength{\gap}` running `\gap#2`) happens at that call.
        let span = match self.file_call {
            Some((_, call)) if via != name && call.file != span.file => call,
            _ => span,
        };
        if let Some(line) = self.source_extent(span) {
            self.out.graph.note_extent(span, line);
        }
        let within = self.within.last().map(|(_, node)| *node);
        let node = self.out.graph.push(VertexTag::VariableDefinition, via, span, within, &self.cds);
        if via != name {
            let defs = self.env.link_defs(via);
            self.link_reads(node, via, &defs);
        }
        // A package cache counts it as a read only when the name means something else.
        let noting = self.env.stop_noting();
        let mut binding = self.env.kept(name).cloned().unwrap_or_else(|| Binding::builtin(Meaning::Unknown));
        self.env.resume_noting(noting);
        self.env.note_read(name, crate::engine::env::ReadKind::Kept);
        if !self.cds.is_empty() {
            self.env.note_read(name, crate::engine::env::ReadKind::Defs);
        }
        if derived {
            let defs = binding.defs.clone();
            self.link_reads(node, name, &defs);
        }
        if let (true, Some(caller)) = (global, within) {
            self.out.graph.edge(node, caller, EdgeKind::SIDE_EFFECT_ON_CALL);
        }
        if let Some(call) = self.out.graph.reader {
            self.out.graph.made_by(node, call);
        }
        let shown = self.cfg.trace.then(|| match derived {
            true => format!("{} → {}", binding.value.render(), value.render()),
            false => value.render(),
        });
        binding.defs = self.set_back(name, &value).unwrap_or_else(|| self.def_sites(name, node));
        binding.value = value;
        binding.certain = self.cds.is_empty();
        self.env.set(name, binding, global);
        self.record_with(Step::Assign, name, span, || shown);
    }

    /// The replaced definitions are read first, since they are older than this write.
    pub fn note_assignment(&mut self, name: Sym, value: crate::engine::value::Value, global: bool, span: Span) {
        let within = self.within.last().map(|(_, node)| *node);
        let node = self.out.graph.push(VertexTag::VariableDefinition, name, span, within, &self.cds);
        let defs = self.env.link_defs(name);
        self.link_reads(node, name, &defs);
        self.env.set_value(name, value, global);
        if let Some(call) = self.out.graph.reader {
            self.out.graph.made_by(node, call);
        }
        let sites = self.def_sites(name, node);
        if let Some(mut binding) = self.env.get(name).cloned() {
            binding.defs = sites;
            self.env.set(name, binding, global);
        }
    }

    /// The assignment is in the graph, but no later read names it as its definition: a package that sets `\hsize` for
    /// its own work is not used by the paragraphs after it.
    pub fn show_assignment(&mut self, name: Sym, span: Span) {
        let within = self.within.last().map(|(_, node)| *node);
        self.out.graph.push(VertexTag::VariableDefinition, name, span, within, &self.cds);
    }

    pub fn set_catcode(&mut self, character: char, catcode: Catcode, global: Option<bool>) {
        match global {
            None => self.leak_catcode_recs(),
            Some(_) => self.leak_call_recs(),
        }
        self.region_catcode(character);
        let was = self.catcodes.get(character) == Catcode::Letter;
        if character.is_ascii_punctuation() && was != (catcode == Catcode::Letter) {
            let depth = self.env.depth();
            self.letters_depth = Some(self.letters_depth.map_or(depth, |d| d.max(depth)));
            self.note_letter(character, !was);
        }
        self.env.save_catcode(character, &mut self.catcodes, global);
        self.catcodes.set(character, catcode);
    }

    pub(super) fn letters(&self) -> Vec<char> {
        mask_chars(letter_mask(&self.catcodes.ascii_low())).collect()
    }

    pub(super) fn note_letter(&mut self, character: char, letter: bool) {
        let site = self.call_site(Span::default());
        if self.own_file(site.file) && self.out.facts.letters.len() < self.cfg.limits.facts {
            self.out.facts.letters.push((site, character, letter));
        }
    }

    /// tex.web § 1232. The group does not restore what was never one character's. Under
    /// `analysis.assume_unknown_char_catcode` a structural character (neither letter nor other) is
    /// assumed not to be the one.
    pub fn set_catcodes_reach(
        &mut self,
        abs: Option<crate::engine::value::Num>,
        cats: crate::engine::tex::Cats,
        span: Span,
    ) {
        let top = i64::from(char::MAX as u32);
        let (lo, hi) = abs.map_or((0, top), |n| (n.lo.clamp(0, top), n.hi.clamp(0, top)));
        self.leak_call_recs();
        self.catcodes.set_reach(lo as u32, hi as u32, cats);
        if self.assumes("assume_unknown_char_catcode", |a| a.assume_unknown_char_catcode)
            && self.catcodes.keep_structural(lo as u32, hi as u32)
        {
            self.structural_kept(span);
        }
    }

    pub fn without_structural(&mut self, mut chars: Vec<char>, span: Span) -> Vec<char> {
        let all = chars.len();
        if self.assumes("assume_unknown_char_catcode", |a| a.assume_unknown_char_catcode) {
            chars.retain(|&c| !self.catcodes.structural(c));
        }
        if chars.len() < all {
            self.structural_kept(span);
        }
        chars
    }

    fn structural_kept(&mut self, span: Span) {
        self.diagnose(Code::UnknownCharCatcode,
            span,
            "\\catcode of an unknown character: structural characters are assumed to keep their categories (`analysis.assume_unknown_char_catcode`)".into(),
        );
    }

    pub(crate) fn cutting(&self) -> bool {
        self.guard_seen.cut
    }

    pub(crate) fn split_catcode(&mut self, c: char, span: Span) -> bool {
        let cats = self.catcodes.cats(c);
        if cats.count_ones() > SPLIT_CATS {
            return false;
        }
        let arms: Vec<Catcode> = (0..16).filter(|k| cats & 1 << k != 0).filter_map(Catcode::from_u8).collect();
        let mut taken = None;
        if !self.split(self.unknown, span, arms.len(), |_, arm| {
            taken = Some(arms[arm]);
            true
        }) {
            return false;
        }
        if let Some(cat) = taken {
            let global = self.catcodes.saved(c).global;
            self.env.save_catcode(c, &mut self.catcodes, global);
            self.catcodes.set(c, cat);
        }
        true
    }

    pub fn set_catcode_may(&mut self, character: char, cats: crate::engine::tex::Cats, global: Option<bool>) {
        if self.catcodes.cats(character) == cats && global.is_none() {
            return;
        }
        self.leak_call_recs();
        self.region_catcode(character);
        self.env.save_catcode(character, &mut self.catcodes, global);
        self.catcodes.set_may(character, cats);
    }

    pub(super) fn lists_state(&self) -> ListsState {
        (
            (self.mode, self.par_inserted, self.list, self.page_touched, self.page_grew),
            Some((*self.material.peek(), *self.natural.peek())),
            Some((*self.main_tail.peek(), *self.main_depth.peek())),
        )
    }

    pub(super) fn set_lists_state(&mut self, (modes, list, tail): ListsState) {
        (self.mode, self.par_inserted, self.list, self.page_touched, self.page_grew) = modes;
        if let Some(list) = list {
            (*self.material, *self.natural) = list;
        }
        if let Some(tail) = tail {
            (*self.main_tail, *self.main_depth) = tail;
        }
    }

    pub(crate) fn skip_replayed_steps(&mut self, steps: u64) {
        self.guard.step = self.guard.step.saturating_add(steps).min(self.out.steps);
    }

    pub(super) fn region_catcode(&mut self, c: char) {
        if !self.region.catcodes.iter().any(|r| r.0 == c) {
            self.region.catcodes.push((c, self.catcodes.get(c), self.catcodes.may(c)));
        }
    }

    pub(crate) fn source_depth(&self) -> usize {
        self.region.depth
    }

    pub(super) fn read_on(&mut self, span: Span, main: bool) {
        self.region.catcodes.clear();
        self.region.depth = self.env.depth();
        let progress = self.source_progress;
        if main && (progress > self.region.progress || (self.waiting == 0 && progress != self.region.progress)) {
            self.region = Region { progress: self.source_progress, span, depth: self.env.depth(), ..Region::default() };
        }
    }

    pub fn set_end_line(&mut self, value: i32) {
        self.end_line = EndLineChar(value);
    }

    pub(crate) fn sync_par(&mut self) {
        // A new name here would number the document's names differently.
        let named = self.out.interner.lookup(&format!("{}par", crate::engine::commands::ENGINE));
        self.par = match named.map(|sym| self.env.value(sym)) {
            Some(crate::engine::value::Value::Toks(t)) if let [Token { tok: Tok::Cs(par), .. }] = t[..] => par,
            _ => self.intern_static("par"),
        };
    }

    /// tex.web § 236.
    pub(crate) fn sync_end_line(&mut self) {
        let sym = self.intern_static("endlinechar");
        // A package cache keys on the copy itself.
        if let Some(value) = self.env.slot_value(sym).and_then(|v| i32::try_from(v).ok()) {
            self.end_line = EndLineChar(value);
        }
    }
}

pub(super) fn letter_mask(cats: &[u8; 128]) -> u128 {
    let letter = Catcode::Letter as u8;
    (b'!'..=b'~').filter(|&c| c.is_ascii_punctuation() && cats[c as usize] == letter).fold(0, |m, c| m | 1 << c)
}

pub(super) fn mask_chars(mut mask: u128) -> impl Iterator<Item = char> {
    std::iter::from_fn(move || {
        let c = (mask != 0).then(|| char::from(mask.trailing_zeros() as u8));
        mask &= mask.wrapping_sub(1);
        c
    })
}
