//! What a run records of a control sequence it expands. The full machine and the fast tier
//! ([`super::fast`]) share this code, so the facts and graph do not depend on which ran.

use super::*;
use crate::engine::env::Made;

impl Machine<'_> {
    /// Notes on a control sequence read to be run or expanded, before its meaning acts.
    pub(super) fn note_cs(&mut self, sym: Sym, span: Span) {
        // An active byte of a letter (utf8.def) read by a call is text, not a call. One read
        // straight from a file is the document's, whatever opened the file.
        if self.last_file != Some(span.file)
            && !self.within.is_empty()
            && matches!(self.name(sym).as_bytes(), [1, b, ..] if !b.is_ascii())
        {
            return;
        }
        // Written at `span`, not a name built by `\csname`.
        let written = self.built_name != Some((sym, span));
        if self.own_file(span.file) && written {
            self.project_site = Some(span);
        }
        // Read straight from a file, it starts a new call. From a macro body, it belongs to the running one.
        if self.last_file == Some(span.file) {
            self.text_site = None;
            // Text set before the new call is never raised at again ([`Machine::raised_at`]).
            // A file reads on, and no call before it comes back while the file is open once.
            let once = self.file_calls.iter().filter(|(f, ..)| *f == span.file).count() <= 1;
            if once && self.typed_at.is_some_and(|t| t.file == span.file && (t.line, t.col) <= (span.line, span.col)) {
                self.typed_at = None;
            }
            self.file_call = Some((sym, span));
            self.finish_shape();
            self.call_shape = Some(Rc::new((sym, span, String::new(), self.within.len())));
        } else if written && self.after_file_call(span) {
            (self.text_site, self.text_depth) = (Some((sym, span)), self.within.len());
        }
    }

    /// Whether the fast tier recorded this operation already, in its place, before it gave it
    /// back ([`Machine::noted`]). Anything else run first leaves none waiting.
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

    /// A primitive's trace step, use vertex and expansion fact, as it runs.
    pub(super) fn note_primitive(&mut self, sym: Sym, span: Span) {
        self.record(Step::Execute, sym, span);
        let node = self.reference(sym, span);
        self.count_expansion(sym, span, MeaningKind::Primitive, node, Vec::new());
    }

    /// [`Machine::note_primitive`], by the fast tier: `tokenized` as [`Machine::count_expansion_before`].
    pub(super) fn note_primitive_before(&mut self, sym: Sym, span: Span, tokenized: bool) {
        self.record(Step::Execute, sym, span);
        let node = self.reference(sym, span);
        self.count_expansion_before(sym, span, MeaningKind::Primitive, node, tokenized);
    }

    /// A macro call's vertex, wired to the definitions it reads. Returns the vertex and the
    /// definition it runs.
    pub(super) fn note_call(&mut self, sym: Sym, span: Span) -> (NodeId, Option<NodeId>) {
        let defs = self.env.link_defs(sym);
        let (node, met) = self.site_vertex_met(VertexTag::MacroCall, sym, span, &defs);
        // Met in the same context within a caller of the same name: already added. Rows are
        // kept only outside the kernel's build ([`DependencyGraph::call`]).
        if let Some(caller) = self.within.last().map(|(name, _)| *name).filter(|_| !self.unrecorded && !met) {
            self.out.calls.add(caller, sym);
        }
        self.observe_call(sym, span);
        self.note_callee(sym);
        (node, defs.first().map(|d| d.site))
    }

    /// A call a kept effect makes again ([`Machine::remake_sites`]), as the run made it, wired to
    /// the definitions the name has now.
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

    /// The vertex of a use or call (`tag`) of `sym` at `span`, wired to the definitions it reads.
    /// A site met again in the same context adds nothing ([`crate::analysis::graph::DependencyGraph::call`]).
    pub(super) fn site_vertex(&mut self, tag: VertexTag, sym: Sym, span: Span, defs: &[Made]) -> NodeId {
        self.site_vertex_met(tag, sym, span, defs).0
    }

    /// [`Machine::site_vertex`], and whether the call was met before in the same context.
    fn site_vertex_met(&mut self, tag: VertexTag, sym: Sym, span: Span, defs: &[Made]) -> (NodeId, bool) {
        let within = self.within.last().copied();
        if self.package_capture.is_none() {
            let written = self.env.stamp_of(sym);
            return self.out.graph.call(tag, sym, span, within, &self.cds, (defs, written));
        }
        // A cached package logs the read by name ([`Machine::link_reads`]).
        let node = self.out.graph.push(tag, sym, span, within.map(|w| w.1), &self.cds);
        self.link_reads(node, sym, defs);
        (node, false)
    }

    /// Until the file is read again, attribute everything to the last call read from it,
    /// including what an expansion leaves for the main loop.
    pub(super) fn charge_to(&mut self, call: NodeId) {
        if self.out.graph.reader.is_none() {
            self.out.graph.set_reader(Some(call));
        }
    }

    /// A call's expansion begins. Its text is what the input reads next, and calls in it are
    /// made within it until used up ([`Machine::pop_frame`]).
    pub(super) fn open_call(&mut self, sym: Sym, node: NodeId) {
        self.bump_expanding(sym, 1);
        self.charge_to(node);
        crate::push_shared(&mut self.within, (sym, node));
    }

    /// A call's text is used up: its expansion is over.
    pub(super) fn close_call(&mut self, sym: Sym) {
        if let Some(n) = self.expanding.get_mut(sym.0 as usize) {
            *n = n.saturating_sub(1);
        }
        Rc::make_mut(&mut self.within).pop();
        // Its expansion is over, so it has read all its input.
        if self.call_shape.as_deref().is_some_and(|(.., depth)| self.within.len() < *depth) {
            self.finish_shape();
        }
    }
}
