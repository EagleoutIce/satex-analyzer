//! What a run records of a control sequence it expands, shared with the fast tier so facts and
//! graph do not depend on which ran.

use super::*;
use crate::engine::env::Made;

impl Machine<'_> {
    pub(super) fn note_cs(&mut self, sym: Sym, span: Span) {
        // An active byte of a letter (utf8.def) read by a call is text, not a call.
        if self.last_file != Some(span.file)
            && !self.within.is_empty()
            && matches!(self.name(sym).as_bytes(), [1, b, ..] if !b.is_ascii())
        {
            return;
        }
        let written = self.built_name != Some((sym, span));
        if self.own_file(span.file) && written {
            self.project_site = Some(span);
            if !self.given_by_build(sym) {
                let asked = self.scanning > 0 || !self.scans.is_empty() || !self.testing.is_empty();
                self.asked = asked && self.mode != crate::engine::mode::Modes::NONE;
            }
        }
        if self.last_file == Some(span.file) {
            self.text_site = None;
            // Text set before the new call is never raised at again ([`Machine::raised_at`]).
            let once = self.file_calls.iter().filter(|(f, ..)| *f == span.file).count() <= 1;
            if once && self.typed_at.is_some_and(|t| t.file == span.file && (t.line, t.col) <= (span.line, span.col)) {
                self.typed_at = None;
            }
            self.file_call = Some((sym, span));
            self.finish_shape();
            self.call_shape = Some(Rc::new((sym, span, String::new(), self.within.len())));
        } else if written && self.after_file_call(span) {
            (self.text_site, self.text_depth) = (Some((sym, span)), self.within.len());
            self.note_run_text(span, true);
        }
    }

    /// The document's token `at`, run from a text handed to the call: a name the call bound before
    /// it, in a group still open, is bound for that text.
    pub(super) fn note_run_text(&mut self, at: Span, content: bool) {
        if self.lent.is_empty() || !self.own_file(at.file) {
            return;
        }
        let level = self.env.group_level() as u16;
        let call = self.file_call.map(|(_, at)| at);
        let defs = &mut self.out.facts.defs;
        self.lent.retain(|&(i, name)| {
            let Some(def) = defs.get_mut(i).filter(|d| d.depth <= level && d.call == call) else { return false };
            def.lent = content && name.file == at.file && (name.line, name.col) < (at.line, at.col);
            !def.lent
        });
    }

    pub(super) fn take_noted(&mut self, sym: Sym, span: Span) -> bool {
        if self.noted.is_empty() {
            return false;
        }
        if self.noted[0] == (sym, span) {
            self.noted.remove(0);
            return true;
        }
        self.noted.clear();
        false
    }

    pub(super) fn note_primitive(&mut self, sym: Sym, span: Span) {
        self.record(Step::Execute, sym, span);
        let node = self.reference(sym, span);
        self.count_expansion(sym, span, MeaningKind::Primitive, node, Vec::new());
    }

    pub(super) fn note_primitive_before(&mut self, sym: Sym, span: Span, tokenized: bool) {
        self.record(Step::Execute, sym, span);
        let node = self.reference(sym, span);
        self.count_expansion_before(sym, span, MeaningKind::Primitive, node, tokenized);
    }

    pub(super) fn note_call(&mut self, sym: Sym, span: Span) -> (NodeId, Option<NodeId>) {
        let defs = self.env.link_defs(sym);
        let (node, met) = self.site_vertex_met(VertexTag::MacroCall, sym, span, &defs);
        if let Some(caller) = self.within.last().map(|(name, _)| *name).filter(|_| !self.unrecorded && !met) {
            self.out.calls.add(caller, sym);
        }
        self.observe_call(sym, span);
        self.note_callee(sym);
        (node, defs.first().map(|d| d.site))
    }

    pub(super) fn remake_call(
        &mut self,
        tag: VertexTag,
        sym: Sym,
        span: Span,
        within: (Sym, NodeId),
        cds: Vec<ControlDep>,
    ) -> (Option<NodeId>, Option<NodeId>) {
        let mut calls = (**self.within).clone();
        calls.push(within);
        let calls = std::mem::replace(&mut *self.within, Rc::new(calls));
        let cds = std::mem::replace(&mut *self.cds, Rc::new(cds));
        let made = match tag {
            VertexTag::Use => (self.reference(sym, span), None),
            _ => {
                let (node, def) = self.note_call(sym, span);
                (Some(node), def)
            }
        };
        (*self.within, *self.cds) = (calls, cds);
        made
    }

    pub(super) fn site_vertex(&mut self, tag: VertexTag, sym: Sym, span: Span, defs: &[Made]) -> NodeId {
        self.site_vertex_met(tag, sym, span, defs).0
    }

    fn site_vertex_met(&mut self, tag: VertexTag, sym: Sym, span: Span, defs: &[Made]) -> (NodeId, bool) {
        let within = self.within.last().copied();
        if self.package_capture.is_none() {
            let written = self.env.stamp_of(sym);
            return self.out.graph.call(tag, sym, span, within, &self.cds, (defs, written));
        }
        let node = self.out.graph.push(tag, sym, span, within.map(|w| w.1), &self.cds);
        self.link_reads(node, sym, defs);
        (node, false)
    }

    pub(super) fn charge_to(&mut self, call: NodeId) {
        if self.out.graph.reader.is_none() {
            self.out.graph.set_reader(Some(call));
        }
    }

    pub(super) fn open_call(&mut self, sym: Sym, node: NodeId) {
        self.bump_expanding(sym, 1);
        self.charge_to(node);
        crate::push_shared(&mut self.within, (sym, node));
    }

    pub(super) fn close_call(&mut self, sym: Sym) {
        if let Some(n) = self.expanding.get_mut(sym.0 as usize) {
            *n = n.saturating_sub(1);
        }
        Rc::make_mut(&mut self.within).pop();
        if self.call_shape.as_deref().is_some_and(|(.., depth)| self.within.len() < *depth) {
            self.finish_shape();
        }
    }
}
