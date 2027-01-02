//! Recording facts, diagnostics, occurrences and references.

use super::*;
use crate::analysis::facts::Typed;
use crate::analysis::facts::{Code, Fault, Reach, Repeat};
use crate::engine::env::{Defs, Made};

pub(super) fn is_trace_file(name: Option<&str>, out: &Analysis, file: FileId) -> bool {
    match name {
        None => file == out.main_file,
        Some(name) => out.files.get(file as usize).is_some_and(|f| crate::project::config::names_file(&f.path, name)),
    }
}

impl<'a> Machine<'a> {
    /// The kernel is not traced, so the trace does not depend on the state of the cache.
    pub fn record(&mut self, kind: Step, name: Sym, span: Span) {
        self.record_with(kind, name, span, || None::<&str>);
    }

    pub(crate) fn reading_library(&self) -> bool {
        self.innermost_file().is_some_and(|file| self.of_library(file))
    }

    fn of_library(&self, file: FileId) -> bool {
        let path = |id: FileId| self.out.files.get(id as usize).map(|f| std::path::Path::new(&f.path));
        file != self.out.main_file
            && !matches!((path(file), path(self.out.main_file)),
                (Some(f), Some(main)) if crate::project::paths::within(&crate::project::paths::dir_of(main), f))
    }

    pub(super) fn is_trace_file(&self, file: FileId) -> bool {
        is_trace_file(self.cfg.trace_file.as_deref(), &self.out, file)
    }

    pub(in crate::analysis) fn in_trace_range(&self, span: Span) -> bool {
        self.in_trace_steps() && self.in_trace_lines(span)
    }

    fn in_trace_steps(&self) -> bool {
        self.cfg
            .trace_steps
            .is_none_or(|(a, b)| self.traced.is_some_and(|n| (a..=b).contains(&u64::from(n.saturating_sub(1)))))
    }

    fn in_trace_lines(&self, span: Span) -> bool {
        self.cfg.trace_lines.is_none_or(|(a, b)| {
            let main = |s: &Span| self.is_trace_file(s.file);
            let anchor = match self.last_file == Some(span.file) && main(&span) {
                true => Some(span),
                false => self
                    .file_calls
                    .iter()
                    .filter_map(|(_, call, _)| *call)
                    .chain(self.file_call)
                    .map(|(_, s)| s)
                    .find(main),
            };
            let within = |s: Span| {
                (a..=b).contains(&s.line)
                    && (s.line > a || s.col >= self.cfg.trace_col)
                    && (s.line < b || s.col <= self.cfg.trace_end_col)
            };
            anchor.is_some_and(within) || main(&span) && self.after_file_call(span) && within(span)
        })
    }

    pub(crate) fn note_math(&mut self, code: i64, span: Span) {
        if !self.output_active() {
            crate::analysis::observe::math_atom(self, code, span);
        }
    }

    pub(crate) fn note_char(&mut self, c: u32, span: Span) {
        // Unknown text is a hole, which may hold no text there.
        if self.char_lacking(c) && !char::from_u32(c).is_some_and(crate::engine::tex::is_unknown_char) {
            return self.note_lost(c, span);
        }
        match char::from_u32(c) {
            Some(' ') if !crate::engine::source::reads_unicode() => self.note_text('\u{2423}', span),
            Some(c) => self.note_text(c, span),
            None => {}
        }
    }

    fn note_lost(&mut self, c: u32, span: Span) {
        if self.output_active() || self.package().is_some() || self.reading_format() {
            return;
        }
        self.text_broken = true;
        if let Some(c) = char::from_u32(c).filter(|_| !self.in_nullfont()) {
            crate::analysis::observe::quantity(self, c, span);
        }
        let asked = self.project_site;
        let site = if self.own_file(span.file) { span } else { asked.unwrap_or_else(|| self.call_site(span)) };
        let state = self.observed_font_state();
        let text = &mut *self.out.facts.text;
        let here = text.at.len() as u32;
        let row = (here, site, c, state);
        if text.lost.len() < self.cfg.limits.facts && text.lost.last() != Some(&row) {
            text.lost.push(row);
        }
    }

    pub(crate) fn held_by_capital(&mut self) -> bool {
        self.out.facts.text.chars.ends_with('.')
            && self.natural.and_then(|n| n.space_factor) == Some(1000)
            && self.char_code_known(crate::engine::builtins::CodeTable::Space, '.').is_some_and(|f| f >= 2000)
    }

    pub(crate) fn note_text(&mut self, c: char, span: Span) {
        const LIMIT: usize = 1 << 16;
        if self.output_active() {
            return;
        }
        let before = self.out.facts.text.at.len();
        crate::analysis::observe::typeset(self, c, span);
        if self.command_text.is_some() {
            self.command_char(c, before);
        }
        if self.cfg.trace
            && self.cfg.trace_lines.is_some()
            && self.out.typeset.len() < LIMIT
            && !self.reading_format()
            && self.in_trace_range(span)
        {
            self.out.typeset.push(c);
        }
    }

    pub(crate) fn within_files(&self) -> Rc<[FileId]> {
        const DEPTH: usize = 16;
        let mut files: Vec<FileId> = Vec::new();
        for (sym, _) in self.within.iter().rev().take(DEPTH) {
            let Meaning::Macro(m) = self.env.meaning(*sym) else { continue };
            if let Some(file) = m.replacement_text.first().map(|t| t.span.file)
                && !files.contains(&file)
            {
                files.push(file);
            }
        }
        files.into()
    }

    pub fn record_with<D: Into<Box<str>>>(
        &mut self,
        kind: Step,
        name: Sym,
        span: Span,
        detail: impl FnOnce() -> Option<D>,
    ) {
        let library = || self.cfg.trace_document_only && self.reading_library();
        if !self.cfg.trace || self.trace_full || self.reading_format() || library() {
            return;
        }
        if self.cfg.trace_document_only && !self.own_file(span.file) {
            return;
        }
        // Numbered before `--steps` and `--lines` pick, so a step has one number whatever they
        // keep.
        self.traced = self.traced.map(|n| n + 1);
        if !self.in_trace_steps() || !self.in_trace_lines(span) {
            return;
        }
        let (index, nth) = (self.traced.map(|n| n - 1), self.out.trace.len() as u32);
        if self.out.trace.len() >= self.cfg.limits.trace {
            self.trace_full = true;
            self.diagnose(
                Code::TraceTruncated,
                span,
                format!("trace stopped after {} events (limits.trace)", self.cfg.limits.trace),
            );
            self.limit_reached("trace", span);
            return;
        }
        let (queued, text) = self.ahead(24, 80);
        let ahead: Option<Box<str>> =
            Some(format!("{}{text}", crate::engine::tex::detokenize(&queued, &self.out.interner)).into());
        let mut names: Vec<Sym> = Vec::new();
        for t in &queued {
            if let Tok::Cs(sym) = t.tok
                && !names.contains(&sym)
                && names.len() < 12
            {
                names.push(sym);
            }
        }
        let state = self.cfg.trace_state.then(|| {
            let call = format!("{}{}", self.out.interner.cs(name), ahead.as_deref().unwrap_or_default());
            Box::new(self.snapshot(&[&[name][..], &names[..]].concat(), &text, &call))
        });
        let meanings =
            names.into_iter().map(|sym| (sym, self.meaning_text(sym).chars().take(inspect::TEXT).collect())).collect();
        let queued = queued
            .iter()
            .map(|t| {
                let text = crate::engine::tex::detokenize(std::slice::from_ref(t), &self.out.interner);
                match t.tok {
                    Tok::Chr(_, cat) => (text.into(), cat as u8),
                    _ => (text.trim_end().into(), 16),
                }
            })
            .collect();
        let fork = self.choices.iter().map(|c| c.arm.to_string()).collect::<Vec<_>>().join(".").into();
        self.out.trace.push(Event {
            index,
            nth,
            depth: self.within.len() as u16,
            kind,
            name,
            span,
            detail: detail().map(Into::into),
            ahead,
            fork,
            queued,
            meanings,
            state,
            set: self.out.facts.text.at.len() as u32,
            call: None,
        });
        if self.cfg.trace_stop == Some(nth) {
            self.halted = true;
        }
    }

    pub(super) fn ahead(&self, tokens: usize, chars: usize) -> (Vec<Token>, String) {
        let mut queued: Vec<Token> = Vec::new();
        for frame in self.input.iter().rev() {
            if queued.len() >= tokens {
                break;
            }
            match frame {
                Frame::Returned(toks) => queued.extend(toks.iter().rev().take(tokens - queued.len())),
                Frame::Tokens { toks, pos, .. } => {
                    queued.extend(toks.get(*pos..).unwrap_or_default().iter().take(tokens - queued.len()))
                }
                Frame::File { mouth, .. } => {
                    return (queued, mouth.source().iter().skip(mouth.offset()).take(chars).collect());
                }
                _ => {}
            }
        }
        (queued, String::new())
    }

    pub fn note_gap(&mut self, code: Code, name: Sym, span: Span) {
        let cs = self.out.interner.cs(name).to_string();
        let message = format!("{cs} is not interpreted here, so its effect is not in this analysis");
        self.note_gap_with(code, name, span, message);
    }

    pub fn note_gap_with(&mut self, code: Code, name: Sym, span: Span, message: String) {
        self.note_gap_as(code.severity(), code, name, span, message);
    }

    pub fn note_gap_as(&mut self, severity: Severity, code: Code, name: Sym, span: Span, message: String) {
        if !self.gaps.insert((code, name)) {
            self.raise_gap(severity, code);
            if let Some(capture) = &mut self.package_capture {
                capture.log.gaps_seen.push((code, name));
            }
            return;
        }
        self.diagnose_as(severity, code, span, message);
        let row = self.last_raised;
        if let Some(capture) = &mut self.package_capture {
            capture.log.gaps_new.push((code, name, row));
        }
    }

    pub(super) fn note_unknown_command(&mut self, name: Sym, span: Span) {
        if self.out.preamble_unknown().is_some() && self.project_file(span.file) {
            let text = format!("`{}` is not defined in this file: what it does and reads is unknown", self.name(name));
            let code = Code::CommandUnknown;
            self.note_gap_with(code, name, span, text);
        }
    }

    pub(super) fn raise_gap(&mut self, severity: Severity, code: Code) {
        if matches!(severity, Severity::Unsupported | Severity::Assumption) && code.meaning().widens {
            self.widen_around();
        }
    }

    pub(super) fn widen_around(&mut self) {
        self.gaps_raised = self.gaps_raised.saturating_add(1);
        let depth = self.edef_depth;
        self.gap_depth = Some(self.gap_depth.map_or(depth, |at| at.min(depth)));
    }

    /// On an arm over unknown or joined text the error is refuted, since a join keeps no tie
    /// between two names. Returns whether the arm may be no run at all.
    fn library_error(&mut self, text: &str, code: Code, span: Span) -> bool {
        let joined = self.blind || self.on_joined || self.took_unknown_arm();
        let contained = self.approximated && code.meaning().breaks && !self.scratch.member;
        if self.refute_if(joined && !contained, text, span) {
            return true;
        }
        self.certain_error(text, false, span);
        self.dropping_breaks |= self.dropping_possible && code.meaning().breaks;
        joined && self.dropping.is_some()
    }

    pub fn diagnose(&mut self, code: Code, span: Span, message: String) {
        self.diagnose_as(code.severity(), code, span, message);
    }

    pub fn diagnose_as(&mut self, mut severity: Severity, code: Code, span: Span, message: String) {
        if self.scan_stop.is_some() {
            return;
        }
        self.env.memo_odd();
        if code.meaning().reach == Reach::Skipped {
            self.mark_skip();
        }
        if severity == Severity::Warning && self.behind_cut() {
            severity = Severity::Imprecision;
        }
        // An engine error after an approximation elsewhere on the path may be no part of it, so it
        // is only possible.
        if severity == Severity::Warning && self.approximated {
            match code.meaning().fault {
                Fault::Tex(text) => self.possible_tex_error(text.unwrap_or(&message), span),
                Fault::Error => self.possible_tex_error(&capitalized(&message), span),
                _ => {}
            }
        }
        let engine = matches!(code.meaning().fault, Fault::Error | Fault::Warning);
        if severity == Severity::Warning && self.approximated && engine {
            severity = Severity::Imprecision;
        }
        self.raise_gap(severity, code);
        let opened = match code {
            Code::MismatchedGroup => self.env.open_group_sites().next_back(),
            Code::MissingDollar => self.env.open_math().filter(|(display, _)| !display).map(|m| m.1),
            _ => None,
        };
        match code.meaning().fault {
            // One of several texts goes with its error.
            Fault::Tex(text)
                if self.scratch.member && {
                    let text = text.map_or_else(|| message.clone(), str::to_string);
                    self.library_error(&text, code, span)
                } =>
            {
                return;
            }
            Fault::Tex(text)
                if self.scratch.approximations != self.scratch.approximations_at_command
                    || self.behind_cut()
                    || self.approximated =>
            {
                let text = text.map_or_else(|| message.clone(), str::to_string);
                severity = match self.library_error(&text, code, span) {
                    true => Severity::Imprecision,
                    false => Severity::Unsupported,
                };
            }
            Fault::Tex(text) => {
                let text = text.map_or_else(|| message.clone(), str::to_string);
                self.library_error(&text, code, span);
                self.tex_error(&text, span);
            }
            Fault::Error
                if severity == Severity::Warning
                    && self.scratch.approximations == self.scratch.approximations_at_command
                    && !self.approximated =>
            {
                self.tex_error_at(&capitalized(&message), self.raised_at(span), opened.unwrap_or(span));
            }
            _ if crate::analysis::facts::approximates(severity, code) => {
                self.scratch.approximations += 1;
                self.approximated = true;
            }
            _ => {}
        }
        if severity == Severity::Warning && !self.exact() {
            severity = Severity::Imprecision;
        }
        let mut origin = self.user_origin(span);
        if code == Code::RunawayArgument {
            origin = origin.or(self.project_site);
        }
        let engines = matches!(code.meaning().fault, Fault::Tex(_) | Fault::Error);
        if origin.is_some() && (opened.is_some() || engines) {
            origin = self.raised(span).or(origin);
        }
        let key = diag_key(code, span, &message, origin);
        if let Some(i) = self.diag_row(key, severity, &message) {
            self.note_row(i);
            self.log_raise(i);
            let d = &mut self.out.facts.diagnostics[i];
            let bound = self.cfg.limits.repeat_failures;
            let cuts = matches!(severity, Severity::Unsupported | Severity::Assumption)
                || code.meaning().repeat == Repeat::Cuts;
            if self.undo_mark != NO_UNDO {
                self.undo.push(Undo::Count(i, d.count));
            }
            if cuts && bound > 0 && code.meaning().repeat != Repeat::Never {
                if d.count >= bound {
                    return;
                }
                d.count += 1;
                if d.count == bound && severity != Severity::Assumption {
                    self.scratch.repeat_cut = Some((code, span));
                }
                return;
            }
            d.count = d.count.saturating_add(1);
            return;
        }
        let n = self.out.facts.diagnostics.len();
        self.log_raise(n);
        let (after, uses) = (self.out.facts.occurrences.len(), self.out.facts.expansions.len());
        self.push_row(key, Diagnostic { severity, code, message, span, count: 1, origin, opened, after, uses });
    }

    pub(crate) fn mark_skip(&mut self) {
        let at = self.out.facts.occurrences.len();
        let skips = &mut self.out.facts.skips;
        if skips.last().is_none_or(|&last| last < at) {
            skips.push(at);
        }
    }

    pub(crate) fn push_row(&mut self, key: (Code, Span, u64), row: Diagnostic) {
        let n = self.out.facts.diagnostics.len();
        self.diag_seen.insert(key, n);
        self.diag_live.resize(n + 1, 1);
        self.out.facts.diagnostics.push(row);
    }

    pub(crate) fn diag_row(&self, key: (Code, Span, u64), severity: Severity, message: &str) -> Option<usize> {
        let i = *self.diag_seen.get(&key)?;
        let d = self.out.facts.diagnostics.get(i)?;
        (d.severity == severity && d.message == message).then_some(i)
    }

    /// For a path that is no run of the document: rows only its raises made are not reported, but
    /// still count toward cutting repeats.
    pub(crate) fn retract(&mut self, rows: &[usize]) {
        for &i in rows {
            self.diag_live[i] = self.diag_live[i].saturating_sub(1);
        }
    }

    pub(crate) fn raised_rows(&self, raised: std::ops::Range<usize>) -> Vec<usize> {
        let base = self.diag_raised_base;
        self.diag_raised[raised.start - base..raised.end - base].to_vec()
    }

    pub(crate) fn retract_row(&mut self) {
        if let Some(n) = self.diag_live.last_mut() {
            *n = 0;
        }
    }

    pub(crate) fn raised_mark(&self) -> usize {
        self.diag_raised_base + self.diag_raised.len()
    }

    /// A run's log holds each row once, however often its code repeats the raise.
    pub(super) fn log_raise(&mut self, i: usize) {
        self.last_raised = i;
        if self.row_logged_at.len() <= i {
            self.row_logged_at.resize(i + 1, usize::MAX);
        }
        let mark = self.raise_marks.last().copied();
        if mark.is_some_and(|m| self.row_logged_at[i] != usize::MAX && self.row_logged_at[i] >= m) {
            return;
        }
        self.row_logged_at[i] = self.raised_mark();
        self.diag_raised.push(i);
        if let Some(n) = self.diag_live.get_mut(i) {
            *n += 1;
        }
    }

    pub(crate) fn raise_run(&mut self, begins: bool) {
        match begins {
            true => self.raise_marks.push(self.raised_mark()),
            false => {
                self.raise_marks.pop();
            }
        }
    }

    /// The last raise stays, since it names the row just raised.
    pub(crate) fn trim_raised(&mut self, floor: usize) {
        let drop = floor.saturating_sub(self.diag_raised_base).min(self.diag_raised.len().saturating_sub(1));
        if drop > 0 {
            self.diag_raised.drain(..drop);
            self.diag_raised_base += drop;
        }
    }

    pub(super) fn user_origin(&mut self, span: Span) -> Option<Span> {
        const DEPTH: usize = 64;
        if self.own_file(span.file) {
            return Some(span);
        }
        let mut places: Vec<(Span, bool)> = Vec::new();
        for frame in self.input.iter().rev().take(DEPTH) {
            match frame {
                Frame::Tokens { toks, pos, .. } => {
                    if let Some(t) = toks.get(pos.saturating_sub(1)) {
                        places.push((t.span, false));
                    }
                }
                Frame::File { mouth, package, .. } => places.push((mouth.tex_here(), package.is_some())),
                Frame::Pseudo { at, .. } => places.push((*at, false)),
                _ => {}
            }
        }
        for (place, package) in places {
            if self.own_file(place.file) {
                return Some(place);
            }
            if package {
                return None;
            }
        }
        None
    }

    pub(crate) fn call_site(&mut self, span: Span) -> Span {
        const DEPTH: usize = 256;
        for i in (self.input.len().saturating_sub(DEPTH)..self.input.len()).rev() {
            if let Frame::File { mouth, .. } = &self.input[i] {
                let place = mouth.here();
                if self.own_file(place.file) {
                    return place;
                }
            }
        }
        span
    }

    /// So that a label, citation or heading can be a slicing criterion.
    pub fn occurrence(&mut self, kind: OccKind, key: String, detail: Option<String>, span: Span) -> Option<NodeId> {
        self.occurrence_written(kind, key, detail, span, Box::default(), Box::default())
    }

    pub fn occurrence_written(
        &mut self,
        kind: OccKind,
        key: String,
        detail: Option<String>,
        span: Span,
        written: Box<[Span]>,
        typed: Typed,
    ) -> Option<NodeId> {
        self.finish_shape();
        // A call that records one key twice makes one occurrence, but each literal for the PDF
        // writer counts (`q … Q` from one `\tcolorbox` must stay balanced).
        let seen = self.said_before(kind, &key, span);
        if self.env.memo_recording() {
            self.memo_said.push(calls::Again::Said(kind, key.clone(), detail.clone(), typed.clone(), span));
        }
        if seen.is_some() {
            return seen;
        }
        let context = match (kind, self.file_call) {
            (OccKind::Graphics, Some((_, call))) => crate::analysis::observe::call_context(self, call),
            _ => self.occurrence_context(),
        };
        let context = crate::analysis::observe::OccContext { written, typed, ..context };
        let node = self.occurrence_in(kind, key, detail, span, &context);
        Some(node)
    }

    /// Only one made since the innermost open file was opened, or a recorded load lacks what the
    /// document said before it.
    pub(crate) fn said_before(&self, kind: OccKind, key: &str, span: Span) -> Option<NodeId> {
        let occurrences = &self.out.facts.occurrences;
        let since = self.file_calls.last().map_or(0, |&(.., from)| occurrences.len().saturating_sub(from));
        let mut recent = occurrences.iter().rev().take(since.min(32)).filter(|_| kind != OccKind::Pdf);
        recent.find(|o| o.span == span && o.kind == kind && o.key == key && o.call == self.file_call).map(|o| o.node)
    }

    pub fn own_site(&self, span: Span) -> Span {
        self.text_site.or(self.file_call).map_or(span, |(_, at)| at)
    }

    pub fn occurrence_context(&self) -> crate::analysis::observe::OccContext {
        crate::analysis::observe::OccContext {
            package: self.package(),
            expanded: self.project_site,
            call: self.file_call,
            site: self.text_site,
            within: self.within.last().map(|(_, node)| *node),
            cds: self.cds.to_vec(),
            section: self.section.clone(),
            certain: self.exact(),
            written: Box::default(),
            typed: Box::default(),
            parts: Default::default(),
        }
    }

    pub fn occurrence_in(
        &mut self,
        kind: OccKind,
        key: String,
        detail: Option<String>,
        span: Span,
        context: &crate::analysis::observe::OccContext,
    ) -> NodeId {
        let key = crate::engine::source::as_written(&key).into_owned();
        let name = self.intern(&key);
        let tag = match kind {
            OccKind::Label | OccKind::BibItem => VertexTag::VariableDefinition,
            _ => VertexTag::Use,
        };
        let node = self.out.graph.push_key(tag, name, span, context.within, &context.cds);
        if kind == OccKind::Section {
            self.section = Some(Rc::from(key.as_str()));
        }
        self.out.facts.occurrences.push(Occurrence {
            kind,
            arg: context.arg(kind, &key, span),
            draws: false,
            number: None,
            key,
            detail,
            span,
            expanded: context.expanded.filter(|e| *e != span),
            call: context.call,
            site: context.site,
            package: context.package,
            node,
            section: context.section.clone(),
            certain: context.certain,
            written: context.written.clone(),
            typed: context.typed.clone(),
            possible: false,
        });
        node
    }

    /// One record may stand for the same error of several paths: it is possible only if all are.
    pub(crate) fn note_possible(&mut self, node: NodeId, possible: bool) {
        let fresh = self.out.facts.occurrences.len().checked_sub(1);
        let Some(at) = self.out.facts.occurrences.iter().rposition(|o| o.node == node) else { return };
        let o = &mut self.out.facts.occurrences[at];
        o.possible = possible && (o.possible || fresh == Some(at));
    }

    pub(crate) fn exact(&self) -> bool {
        self.cds.is_empty() && !self.on_paths() && self.mode.is_known() && !self.after_maybe_end() && !self.read_outside
    }

    pub(super) fn after_maybe_end(&self) -> bool {
        !self.may_have_ended.is_empty() && self.innermost_file().is_some_and(|f| self.may_have_ended.contains(&f))
    }

    pub(crate) fn innermost_file(&self) -> Option<FileId> {
        self.input.iter().rev().find_map(|f| match f {
            Frame::File { mouth, .. } => Some(mouth.here().file),
            _ => None,
        })
    }

    pub(crate) fn call_stack(&self) -> impl Iterator<Item = Sym> + '_ {
        self.outer_calls().iter().map(|(sym, _)| *sym)
    }

    pub(crate) fn file_calls(&self) -> &[(Sym, crate::engine::env::NodeId)] {
        self.within.get(self.file_base().saturating_sub(1)..).unwrap_or_default()
    }

    /// The outermost open call that the innermost file made.
    pub(crate) fn document_call(&self) -> Option<crate::engine::env::NodeId> {
        self.within.get(self.file_base()).map(|(_, node)| *node)
    }

    fn file_base(&self) -> usize {
        self.input
            .iter()
            .rev()
            .find_map(|f| if let Frame::File { calls, .. } = f { Some(*calls) } else { None })
            .unwrap_or(0)
    }

    pub(crate) fn open_depth(&self, sym: Sym) -> u16 {
        let depth = self.expanding.get(sym.0 as usize).copied().unwrap_or(0);
        if depth == 0 {
            return 0;
        }
        let below = self.within.get(..self.file_base()).unwrap_or_default();
        depth.saturating_sub(below.iter().filter(|(s, _)| *s == sym).count() as u16)
    }

    /// Counted, so a package recorded without such a look serves under any outer calls.
    pub(crate) fn outer_calls(&self) -> &[(Sym, crate::engine::env::NodeId)] {
        self.outer_calls_used.set(self.outer_calls_used.get() + 1);
        &self.within
    }

    pub fn reference(&mut self, sym: Sym, span: Span) -> Option<NodeId> {
        let defs = self.env.defs(sym);
        if defs.is_empty() {
            return None;
        }
        Some(self.site_vertex(VertexTag::Use, sym, span, &defs))
    }

    pub(crate) fn note_tested(&mut self, sym: Sym) {
        self.note_met(sym, self.file_call.map_or(Span::default(), |c| c.1));
    }

    /// A use that runs nothing: a test, or an expansion that leaves a protected command as it is. Only of a definition the document's files hold, as no rule asks about a package's.
    pub(crate) fn note_met(&mut self, sym: Sym, span: Span) {
        if self.unrecorded {
            return;
        }
        let made = |n: NodeId| self.out.graph.vertex(n).map(|v| v.span.file);
        let files: smallvec::SmallVec<[FileId; 2]> =
            self.env.link_defs(sym).iter().filter_map(|d| made(d.site)).collect();
        if files.into_iter().any(|f| self.own_file(f)) {
            self.reference(sym, span);
        }
    }

    pub fn reads_definition_of(&mut self, node: NodeId, sym: Sym) {
        let defs = self.env.link_defs(sym);
        self.link_reads(node, sym, &defs);
    }

    pub fn force_reference(&mut self, sym: Sym, span: Span) -> NodeId {
        let within = self.within.last().map(|(_, n)| *n);
        self.out.graph.push(VertexTag::Use, sym, span, within, &self.cds)
    }

    pub(super) fn take_prefixes(&mut self) -> Prefixes {
        std::mem::take(&mut self.prefixes)
    }

    pub(super) fn made(&self, node: NodeId) -> Made {
        Made::new(node, self.out.graph.reader)
    }

    pub(super) fn def_sites(&mut self, name: Sym, node: NodeId) -> Defs {
        let made = self.made(node);
        if self.cds.is_empty() {
            return smallvec::smallvec![made];
        }
        self.defs_with(self.env.link_defs(name), made)
    }

    pub(super) fn defs_with(&mut self, mut defs: Defs, made: Made) -> Defs {
        if !defs.contains(&made) {
            for &before in defs.iter().filter(|d| d.site == made.site) {
                self.out.graph.charge_maker(made.by().unwrap_or(made.site), before);
            }
            defs.retain(|d| d.site != made.site);
            defs.push(made);
        }
        defs
    }

    pub(super) fn environment_half(&mut self, spelled: &str, span: Span) -> Option<Sym> {
        let (base, partner) = match spelled.strip_prefix("end") {
            Some(base) if !base.is_empty() => (base.to_string(), base.to_string()),
            _ => (spelled.to_string(), format!("end{spelled}")),
        };
        let partner = self.out.interner.lookup(&partner)?;
        const WINDOW: usize = 64;
        let defs = &mut self.out.facts.defs;
        let from = defs.len().saturating_sub(WINDOW);
        let mut found = false;
        for def in defs.iter_mut_from(from).filter(|d| d.name == partner && d.span == span) {
            if matches!(def.tag, "macro" | "alias" | "environment") {
                def.tag = "environment";
                found = true;
            }
        }
        // A capture logs a definition as it is made, so the retag above does not reach it and a
        // cached load would keep the first tag.
        if let Some(capture) = &mut self.package_capture {
            let log = &mut capture.log;
            for &i in log.defined_at.get(&(partner, span)).map_or(&[][..], Vec::as_slice) {
                let def = &mut log.definitions[i].0;
                if matches!(def.tag, "macro" | "alias" | "environment") {
                    def.tag = "environment";
                }
            }
        }
        found.then(|| self.intern(&base))
    }

    pub(super) fn switch_of(&mut self, meaning: &Meaning, spelled: &str) -> Option<Sym> {
        use crate::engine::builtins::Cond;
        let base = match meaning {
            Meaning::Primitive(Primitive::If(Cond::True | Cond::False)) => {
                spelled.strip_prefix("if").filter(|b| !matches!(*b, "true" | "false"))?.to_string()
            }
            Meaning::Macro(m) if m.parameter_text.items.is_empty() => {
                let [a, b, c] = &m.replacement_text[..] else { return None };
                let (Tok::Cs(a), Tok::Cs(b), Tok::Cs(c)) = (a.tok, b.tok, c.tok) else { return None };
                let value = match self.env.meaning(c).prim() {
                    Some(Primitive::If(Cond::True)) => "true",
                    Some(Primitive::If(Cond::False)) => "false",
                    _ => return None,
                };
                let target = self.name(b).strip_prefix("if")?.to_string();
                let lets = matches!(self.env.meaning(a).prim(), Some(Primitive::Let { future: false, .. }));
                (lets && spelled == format!("{target}{value}")).then_some(target)?
            }
            _ => return None,
        };
        Some(self.intern(&base))
    }

    /// Read from the text, never run: running `\value` runs the document's own (texinfo's never
    /// returns).
    pub(super) fn counter_namespace(&self) -> Option<String> {
        super::counter_prefix(&self.out.interner, &self.env)
    }

    pub(crate) fn spelled_bodies(&self, body: &[Token]) -> Option<Vec<Rc<[Token]>>> {
        let limit = usize::from(self.limits.meaning_set);
        let mut bodies: Vec<Vec<Token>> = vec![Vec::new()];
        let mut split = false;
        for t in body {
            match self.one_of_members(*t) {
                Some(texts) => {
                    split = true;
                    if bodies.len() * texts.len() > limit {
                        return None;
                    }
                    bodies = bodies
                        .iter()
                        .flat_map(|b| texts.iter().map(move |x| b.iter().chain(x.iter()).copied().collect()))
                        .collect();
                }
                None => bodies.iter_mut().for_each(|b| b.push(*t)),
            }
        }
        if !split {
            return None;
        }
        bodies.dedup();
        Some(bodies.into_iter().map(Rc::from).collect())
    }

    /// tex.web § 507: LaTeX's list loops test with `\ifx` against an empty macro, and the test
    /// splits per body.
    pub(crate) fn spread_joined_body(&mut self, t: Token) {
        let Some(sym) = t.cs() else { return };
        let Meaning::Macro(m) = self.env.meaning(sym) else { return };
        let Some(bodies) = self.spelled_bodies(&m.replacement_text) else { return };
        let may: Vec<Meaning> = bodies
            .into_iter()
            .map(|text| {
                Meaning::Macro(Rc::new(crate::engine::tex::MacroDef { replacement_text: text.into(), ..(*m).clone() }))
            })
            .collect();
        if may.len() > 1 {
            self.refine_to(sym, &may);
        }
    }
}

fn capitalized(message: &str) -> String {
    let mut text = message.to_string();
    if let Some(first) = text.get(..1).filter(|_| !message.starts_with("pdfTeX")) {
        text.replace_range(..1, &first.to_uppercase());
    }
    text
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_warning_the_run_raises_has_a_registered_kind() {
        use crate::analysis::facts::{Code, Fault, Severity};
        let own = [
            Code::ArgumentEndsInUnknown,
            Code::BibUnreadable,
            Code::InvalidUtf8,
            Code::MissingDollar,
            Code::MissingEnd,
            Code::PreloadUnreadable,
            Code::StalledLineSkipped,
            Code::TooManyErrors,
        ];
        let raised = regex::Regex::new(r"diagnose_as\(\s*Severity::Warning,\s*(?:\w+::)*Code::(\w+)").unwrap();
        let mut folders = ["/src", "/../reports/src", "/../editor/src", "/../../src"]
            .map(|dir| std::path::PathBuf::from(format!("{}{dir}", env!("CARGO_MANIFEST_DIR"))))
            .to_vec();
        let (mut seen, mut lost) = (0, Vec::new());
        while let Some(folder) = folders.pop() {
            for path in std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()) {
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                for kind in raised.captures_iter(&text).map(|c| c[1].to_string()) {
                    seen += 1;
                    let code = Code::ALL.iter().find(|c| c.as_str().replace('-', "").eq_ignore_ascii_case(&kind));
                    let known = code.is_some_and(|c| c.meaning().fault != Fault::No || own.contains(c));
                    if !known {
                        lost.push(format!("{}: {kind}", path.display()));
                    }
                }
            }
        }
        for &code in Code::ALL.iter().filter(|c| c.meaning().severity == Some(Severity::Warning)) {
            seen += 1;
            if code.meaning().fault == Fault::No && !own.contains(&code) {
                lost.push(format!("declared: {code}"));
            }
        }
        assert!(seen > 20 && lost.is_empty(), "{seen} seen, in no list: {lost:#?}");
    }
}
