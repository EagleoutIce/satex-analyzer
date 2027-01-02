//! Reading tokens: input frames, pushing back, groups.

use super::*;
use crate::analysis::facts::Code;
use crate::engine::commands::ENGINE;
use crate::engine::env::{Binding, Defs, Made};
use crate::engine::tex::Meaning;
use crate::engine::value::Value;

/// Put-back text of this many tokens is shared, not copied.
const LONG_RETURNED: usize = 256;

impl<'a> Machine<'a> {
    pub(crate) fn in_format(&self) -> bool {
        self.budget.is_some()
    }

    pub fn intern(&mut self, s: &str) -> Sym {
        if !self.minted.get_mut().is_empty() {
            self.mint();
        }
        self.out.interner.intern(s)
    }

    pub(crate) fn intern_named(&mut self, name: &str) -> Sym {
        let name: String = name.chars().map(crate::engine::tex::named_char).collect();
        self.intern(&name)
    }

    pub(crate) fn intern_keyed(&mut self, key: crate::engine::tex::NameKey, name: impl FnOnce(&mut String)) -> Sym {
        if !self.minted.get_mut().is_empty() {
            self.mint();
        }
        let cell = crate::engine::commands::name_cell(&key);
        self.out.interner.keyed(key, cell, name)
    }

    pub(crate) fn intern_static(&mut self, s: &'static str) -> Sym {
        self.intern_keyed((crate::engine::tex::KeyKind::Literal, crate::engine::tex::StaticText(s), 0), |t| {
            t.push_str(s)
        })
    }

    pub fn name(&self, s: Sym) -> &str {
        self.out.interner.name(s)
    }

    pub fn base(&self) -> &Path {
        &self.base
    }

    pub fn input_line(&self) -> Option<u32> {
        self.input.iter().rev().find_map(|frame| match frame {
            Frame::File { mouth, .. } => Some(mouth.tex_line()),
            Frame::Pseudo { mouth, .. } => Some(mouth.tex_line()),
            _ => None,
        })
    }

    pub fn input_file(&self) -> Option<crate::engine::tex::FileId> {
        self.input.iter().rev().find_map(|frame| match frame {
            Frame::File { mouth, .. } => Some(mouth.here().file),
            _ => None,
        })
    }

    pub fn resolver_mut(&mut self) -> &mut Resolver {
        self.asked_installation = true;
        &mut self.resolver
    }

    pub fn package(&self) -> Option<Sym> {
        self.packages.last().map(|(name, _)| *name)
    }

    /// tex.web §§ 336-339: a file ending mid-scan ends the scan. A read outside one goes on in the
    /// file that opened this one.
    pub fn next_token(&mut self) -> Option<Token> {
        self.read(false)
    }

    /// tex.web §§ 380, 506: a conditional's operand takes the `\endtemplate` behind a `v` part, so
    /// that part ends in no `&` or `\cr`.
    pub(crate) fn operand_ends_template(&mut self) -> bool {
        if !self.in_v_part() {
            return false;
        }
        let Some(token) = self.list_token().or_else(|| self.read_token(false)) else { return false };
        let ends = self.end_template_read(token);
        if !ends {
            self.unread_uncounted(token);
        }
        ends
    }

    /// Every read counts against the budget, so a runaway loop in any reader terminates.
    pub(super) fn read(&mut self, across_files: bool) -> Option<Token> {
        let token = match self.list_token() {
            Some(token) => token,
            None => self.read_token(across_files)?,
        };
        if token.span.col & Span::TAG != 0 {
            self.ambient_read(token);
        }
        self.count_brace(&token, 1);
        if let Tok::Cs(sym) = token.tok
            && self.out.interner.own(sym)
        {
            self.names_read(sym);
        }
        if self.cell_base == Some(self.align_state) && self.template_end_read(token) {
            return self.read(across_files);
        }
        // tex.web § 336: `check_outer_validity` runs on every token read, not only at a file's end.
        if self.scanner != Scanner::Normal
            && let Some(space) = self.outer_while_scanning(token)
        {
            return Some(space);
        }
        // tex.web § 780.
        if token.tok == Tok::Cs(self.end_template) {
            self.v_part_read();
            return self.read(across_files);
        }
        if token.tok != Tok::Cs(self.dont_expand) {
            self.noexpanded = None;
            return Some(token);
        }
        // tex.web § 358.
        let token = self.read_token(across_files)?;
        self.count_brace(&token, 1);
        self.noexpanded = Some(token);
        Some(token)
    }

    pub fn read_noexpanded(&self, token: Token) -> bool {
        self.noexpanded.is_some_and(|t| t.tok == token.tok && t.span == token.span)
    }

    pub(super) fn group_from_list(&mut self, out: &mut Vec<Token>) -> bool {
        let Some((toks, at)) = self.list_run() else { return false };
        let par = (!self.long_argument || self.runaway == Runaway::Outer).then_some(self.par);
        let mut depth = 1usize;
        let mut end = None;
        for (i, t) in toks[at..].iter().enumerate() {
            if !self.plain_read(*t) || t.cs().is_some_and(|s| Some(s) == par) {
                return false;
            }
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                Tok::Chr(_, Catcode::End) => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(i);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(end) = end.filter(|&end| end < self.run_room()) else { return false };
        out.extend_from_slice(&toks[at..at + end]);
        self.take_reads(&toks[at..=at + end]);
        true
    }

    pub(super) fn list_run(&self) -> Option<(Rc<[Token]>, usize)> {
        if self.halted
            || self.cell_base.is_some()
            || !self.uncounted.is_empty()
            || self.out.timings.is_enabled()
            || self.scan_stop.is_some()
            || self.scan_cut
            || self.guard_seen.cut
            || self.call_rec_ends()
        {
            return None;
        }
        let Some(Frame::Tokens { toks, pos, .. }) = self.input.last() else { return None };
        Some((toks.clone(), *pos))
    }

    pub(super) fn plain_read(&self, t: Token) -> bool {
        t.span.col & Span::TAG == 0
            && t.cs().is_none_or(|s| {
                s != self.end_template
                    && s != self.dont_expand
                    && !(self.scanner != Scanner::Normal
                        && self.env.peek(s.0).is_some_and(|b| matches!(&b.meaning, Meaning::Macro(m) if m.outer)))
            })
            && !(self.scanner != Scanner::Normal && t.is_cat(Catcode::Active))
    }

    pub(super) fn run_room(&self) -> usize {
        let steps = self.out.steps;
        let check = (CHECK_INTERVAL + self.checked_at).saturating_sub(steps);
        let room = self.cfg.limits.steps.saturating_sub(steps).min(check).min(PAUSE_MASK - (steps & PAUSE_MASK));
        if steps.wrapping_sub(self.checked_at) >= CHECK_INTERVAL { 0 } else { room as usize }
    }

    pub(super) fn take_reads(&mut self, run: &[Token]) {
        if let Some(Frame::Tokens { pos, .. }) = self.input.last_mut() {
            *pos += run.len();
        }
        let Some(last) = run.last() else { return };
        self.out.steps += run.len() as u64;
        self.read += run.len() as u64;
        (self.read_at, self.last_file, self.noexpanded) = (last.span, None, None);
        let (scanning, main) = (self.scanner != Scanner::Normal, self.out.main_file);
        for &t in run {
            self.out.timings.count_main_token();
            if t.span.file == main {
                self.out.timings.at_main_line(t.span.line);
            }
            self.count_brace(&t, 1);
            if scanning && let Tok::Cs(s) = t.tok {
                self.env.is_outer(s);
            }
        }
    }

    #[inline]
    pub(super) fn list_token(&mut self) -> Option<Token> {
        if !self.list_ready(0) {
            return None;
        }
        if self.uncounted.is_empty()
            && let Some(t) = self.input.next_in_list()
        {
            self.last_file = None;
            return Some(self.counted_read(t));
        }
        self.list_token_back()
    }

    #[inline(never)]
    fn list_token_back(&mut self) -> Option<Token> {
        let timed = self.out.timings.is_enabled();
        if !timed && matches!(self.input.last(), Some(Frame::Returned(back)) if back.is_empty()) {
            self.uncounted.clear();
            self.pop_frame();
            if self.call_rec_ends() {
                return None;
            }
            let t = self.take_list_token()?;
            return Some(self.counted_read(t));
        }
        let again = match self.input.last() {
            Some(Frame::Returned(_)) => !timed && self.reread_now(),
            Some(Frame::Tokens { .. }) => self.reread_now(),
            _ => false,
        };
        let t = match self.input.last_mut()? {
            Frame::Tokens { .. } => self.take_list_token()?,
            Frame::Returned(_) if !timed => self.pop_returned()?,
            _ => return None,
        };
        if again {
            return Some(self.uncounted_read(t));
        }
        Some(self.counted_read(t))
    }

    #[inline]
    fn take_list_token(&mut self) -> Option<Token> {
        let Some(Frame::Tokens { toks, pos, .. }) = self.input.last_mut() else { return None };
        let t = *toks.get(*pos)?;
        *pos += 1;
        self.last_file = None;
        Some(t)
    }

    #[inline]
    fn counted_read(&mut self, t: Token) -> Token {
        self.out.steps += 1;
        self.read += 1;
        self.uncounted_read(t)
    }

    #[inline]
    fn uncounted_read(&mut self, t: Token) -> Token {
        if self.out.timings.is_enabled() {
            self.out.timings.count_token();
        }
        self.out.timings.count_main_token();
        self.read_at = t.span;
        if t.span.file == self.out.main_file {
            self.out.timings.at_main_line(t.span.line);
        }
        t
    }

    #[inline]
    fn list_ready(&self, extra: usize) -> bool {
        let steps = self.out.steps;
        !(self.halted
            || steps >= self.cfg.limits.steps
            || steps.wrapping_sub(self.checked_at) >= CHECK_INTERVAL
            || (steps + 1) & PAUSE_MASK == 0
            || self.scan_stop.is_some()
            || self.scan_cut
            || self.guard_seen.cut
            || self.call_rec_ends_above(extra))
    }

    pub(crate) fn next_non_space(&mut self) -> Option<Token> {
        let t = loop {
            match self.next_token() {
                None => return self.next_token(),
                Some(t) if t.is_space() => crate::analysis::observe::eaten_space(self, t.span),
                Some(t) => break t,
            }
        };
        self.read_again(t, false)
    }

    /// Not a `}`, since [`Machine::after_cut`] counts its put-back frame.
    pub(super) fn plain_reread(&self, t: Token) -> bool {
        t.span.col & Span::TAG == 0
            && !t.is_cat(Catcode::End)
            && !self.out.timings.is_enabled()
            && self.uncounted.is_empty()
            && self.cell_base.is_none()
            && self.plain_read(t)
    }

    pub(super) fn read_again(&mut self, t: Token, across_files: bool) -> Option<Token> {
        if !self.plain_reread(t) {
            self.unread_uncounted(t);
            return self.read(across_files);
        }
        self.noexpanded = None;
        if self.last_file == Some(t.span.file) {
            self.note_given_back(t.span);
        }
        self.end_used_up_lists();
        self.held_tokens += 1;
        if !self.list_ready(1) {
            self.count_brace(&t, -1);
            self.push_returned(std::slice::from_ref(&t));
            self.uncounted.push(t);
            return self.read(across_files);
        }
        self.reread = true;
        self.given_back(t);
        let t = self.uncounted_read(t);
        if self.scanner != Scanner::Normal
            && let Tok::Cs(s) = t.tok
        {
            self.env.is_outer(s);
        }
        Some(t)
    }

    /// An emptied frame stays until [`Machine::take_token`] pops it, or a cut's view of the input
    /// breaks (`termination::text_a_cut_left_raises_no_extra_brace`).
    #[inline]
    fn pop_returned(&mut self) -> Option<Token> {
        let Some(Frame::Returned(tokens)) = self.input.last_mut() else { return None };
        let t = tokens.pop()?;
        self.given_back(t);
        Some(t)
    }

    fn given_back(&mut self, t: Token) {
        self.held_tokens = self.held_tokens.saturating_sub(1);
        let given = self.recent_file_spans.iter().rposition(|s| *s == t.span);
        let from_file = given.map(|i| self.recent_file_spans.swap_remove(i)).is_some();
        self.last_file = from_file.then_some(t.span.file);
    }

    pub(super) fn read_token(&mut self, across_files: bool) -> Option<Token> {
        let t = self.take_token(across_files);
        if let Some(t) = t {
            self.read_at = t.span;
        }
        if self.out.timings.is_enabled()
            && let Some(t) = t
            && self.last_file.is_some()
            && self.own_file(t.span.file)
        {
            self.out.timings.at_site(t.span.file, t.span.line);
        }
        if let Some(t) = t
            && t.span.file == self.out.main_file
        {
            self.out.timings.at_main_line(t.span.line);
        }
        t
    }

    pub(super) fn take_token(&mut self, across_files: bool) -> Option<Token> {
        if self.over_budget() || self.scan_stop.is_some_and(|j| self.scans.len() > j) {
            return None;
        }
        if !self.reread_now() {
            self.out.steps += 1;
            self.read += 1;
        }
        if self.out.steps & PAUSE_MASK == 0 {
            crate::util::progress::pause();
        }
        if self.out.timings.is_enabled() {
            self.out.timings.count_token();
        }
        self.out.timings.count_main_token();
        // A scan that began in text a cut dropped never reads on into the file below
        // ([`Machine::scan_end`]).
        if self.scan_cut {
            if !(self.reading_command && self.step_depth == 1) {
                return None;
            }
            self.scan_cut = false;
            self.scan_starts.clear();
        }
        let looked = self.looked.take();
        loop {
            if self.guard_seen.cut {
                if !(self.reading_command && self.step_depth == 1) {
                    return None;
                }
                if self.guard_seen.call_cut.take().is_some_and(|at| self.end_learned_call(at)) {
                    self.guard_seen.budget = false;
                } else {
                    self.resync();
                }
            }
            if !self.call_recs.is_empty() {
                if self.call_rec_ends() {
                    self.end_call_recs();
                }
                if matches!(self.input.last(), Some(Frame::File { .. } | Frame::Pseudo { .. })) {
                    self.leak_call_recs();
                }
            }
            if let Some(Frame::File { mouth, .. }) = self.input.last()
                && let Some(choices) = mouth.line_choices()
            {
                self.choose_line(&choices);
            }
            let Self { input, catcodes, end_line, par, out, own_files, .. } = self;
            match input.last_mut() {
                None => return None,
                Some(Frame::Boundary) => {
                    self.scratch.ran_out += 1;
                    return None;
                }
                Some(Frame::Returned(_)) => {
                    if let Some(t) = self.pop_returned() {
                        return Some(t);
                    }
                }
                Some(Frame::Tokens { toks, pos, expanding, .. }) => {
                    if let Some(t) = toks.get(*pos) {
                        *pos += 1;
                        let t = *t;
                        self.last_file = None;
                        return Some(t);
                    }
                    if *expanding == Some(self.pseudo_file) && !across_files && self.scanner != Scanner::Normal {
                        if self.file_ended_while_scanning(None) {
                            continue;
                        }
                        return None;
                    }
                }
                Some(Frame::Pseudo { mouth, at, eof, pos, text }) => {
                    let text = *text;
                    let mut load = false;
                    let mouth = Rc::make_mut(mouth);
                    let next = match mouth.next_with(catcodes, &mut out.interner, *end_line) {
                        Some(t) => Some((
                            Token::new(mouth.named_par(t, *par, &mut out.interner).tok, *at),
                            mouth.written.take(),
                            (mouth.digit.take(), mouth.number.take()),
                        )),
                        None => {
                            load = !text && *pos == 0 && eof.is_empty() && !mouth.ending();
                            eof.get(*pos).copied().inspect(|_| *pos += 1).map(|t| (t, None, (None, None)))
                        }
                    };
                    if let Some((t, written, digit)) = next {
                        let t = self.read_back(t, written, digit);
                        self.last_file = None;
                        return Some(t);
                    }
                    // etex.ch § 362: `\everyeof` is read as the pseudo file ends, so the value its
                    // own text set counts.
                    if load {
                        let sym = self.intern("everyeof");
                        if let crate::engine::value::Value::Toks(toks) = self.env.value(sym)
                            && !toks.is_empty()
                        {
                            let toks = toks.clone();
                            if let Some(Frame::Pseudo { eof, .. }) = self.input.last_mut() {
                                *eof = toks;
                            }
                            continue;
                        }
                    }
                    if !text && !across_files && self.scanner != Scanner::Normal {
                        if self.file_ended_while_scanning(None) {
                            continue;
                        }
                        return None;
                    }
                }
                Some(Frame::File { mouth: rc, eof_seen, .. }) => {
                    let mut before = (!catcodes.all_known()).then(|| rc.clone());
                    let mouth = Rc::make_mut(rc);
                    mouth.choices = true;
                    let next = looked
                        .and_then(|l| mouth.take_looked(l, *end_line))
                        .or_else(|| mouth.next_with(catcodes, &mut out.interner, *end_line));
                    let next = next.map(|t| mouth.named_par(t, *par, &mut out.interner));
                    note_lines(out, own_files, mouth);
                    if !mouth.choices {
                        continue;
                    }
                    if let Some(t) = next {
                        if let Some(c) = mouth.undecided.take() {
                            let cats = catcodes.cats(c);
                            let plain = (1 << Catcode::Letter as u8) | (1 << Catcode::Other as u8);
                            let in_name = mouth.last_unknown.is_none();
                            if (in_name || cats & !plain != 0)
                                && let Some(before) = before.take()
                            {
                                let after = std::mem::replace(mouth, Rc::unwrap_or_clone(before));
                                if self.split_catcode(c, t.span) {
                                    continue;
                                }
                                if let Some(Frame::File { mouth, .. }) = self.input.last_mut() {
                                    *mouth = Rc::new(after);
                                }
                            }
                        }
                        drop(before);
                        match self.scanner {
                            Scanner::Skipping => self.skip_directives(),
                            scanner => self.place_directives(!matches!(scanner, Scanner::Normal)),
                        }
                        let Some(Frame::File { mouth, .. }) = self.input.last_mut() else { return Some(t) };
                        let mouth = Rc::make_mut(mouth);
                        let here = mouth.here();
                        let unknown = mouth.last_unknown.take();
                        let written = mouth.written.take();
                        let digit = (mouth.digit.take(), mouth.number.take());
                        if let Some(c) = unknown {
                            self.unknown_chars.insert(t.span, c);
                        }
                        let t = self.read_back(t, written, digit);
                        let plain = (1 << Catcode::Letter as u8) | (1 << Catcode::Other as u8);
                        let chars = unknown.filter(|&c| self.catcodes.cats(c) & !plain == 0);
                        let key = self.guard_key(here);
                        if self.guard_seen.line != key {
                            self.guard_seen.line = key;
                            self.guard_seen.level = self.guard.lines.get(&key).map_or(0, |e| e.1);
                        }
                        self.source_progress += 1;
                        if self.own_file(t.span.file) {
                            if self.line_seq.0 != (t.span.file, t.span.line) {
                                self.line_seq = ((t.span.file, t.span.line), self.line_seq.1 + 1, self.out.tex_steps());
                            }
                            self.doc_mark = self.env.assignments;
                        }
                        self.env.clear_recent();
                        let main = self.reading_command && self.step_depth == 1;
                        self.read_on(t.span, main);
                        // What an expansion reads from the file itself is part of its call.
                        if !self.reading_command
                            && let Some(call) = self.out.graph.reader.and_then(|r| self.out.graph.vertex(r))
                            && call.span.file == t.span.file
                            && t.span.line > call.span.line
                        {
                            let at = call.span;
                            self.out.graph.note_extent(at, t.span.line);
                        }
                        self.last_file = Some(t.span.file);
                        if self.reading_command && self.cut_taint.is_some_and(|floor| self.input.len() <= floor) {
                            self.cut_taint = None;
                        }
                        if let Some(c) = chars {
                            let texts = [Catcode::Letter, Catcode::Other]
                                .map(|cat| Rc::from([Token::new(Tok::Chr(c, cat), t.span)]) as Rc<[Token]>);
                            return Some(self.one_of(texts.into(), t.span));
                        }
                        return Some(t);
                    }
                    // etex.ch § 362: `\everyeof` is read before the file ends, so a scan may find
                    // its delimiter there.
                    if !mouth.ending() && !std::mem::replace(eof_seen, true) {
                        let eof = self.intern("everyeof");
                        if let crate::engine::value::Value::Toks(toks) = self.env.value(eof)
                            && !toks.is_empty()
                        {
                            let toks = toks.clone();
                            self.push_tokens(toks);
                            continue;
                        }
                    }
                    let Some(Frame::File { mouth, .. }) = self.input.last() else { continue };
                    // tex.web §§ 336-339: a read outside a scan goes on, so `\usepackage` on the
                    // last line of an `\input` file still loads.
                    if !across_files && self.scanner != Scanner::Normal {
                        if self.file_ended_while_scanning(Some(mouth.file)) {
                            continue;
                        }
                        return None;
                    }
                }
            }
            // A checkpoint only when the main loop reads past the file. A replay would drop a
            // command still looking ahead (`\@ifnextchar` after a last-line `\RequirePackage`).
            self.end_input_frame();
        }
    }

    pub(super) fn end_read_out(&mut self) {
        let outer = (std::mem::replace(&mut self.reading_command, true), std::mem::replace(&mut self.step_depth, 1));
        (self.out.steps, self.read) = (self.out.steps + 1, self.read + 1);
        loop {
            if self.call_rec_ends() {
                self.end_call_recs();
            }
            if !self.input.last().is_some_and(read_out) {
                break;
            }
            self.uncounted.clear();
            self.end_input_frame();
        }
        (self.out.steps, self.read) = (self.out.steps - 1, self.read - 1);
        (self.reading_command, self.step_depth) = outer;
    }

    pub(super) fn end_input_frame(&mut self) {
        if self.package_capture.is_some() && self.reading_command {
            self.checkpoint_at_end();
        }
        let outer = std::mem::replace(&mut self.popping_in_read, true);
        self.pop_frame();
        self.popping_in_read = outer;
    }

    #[inline]
    pub(super) fn outer_while_scanning(&mut self, token: Token) -> Option<Token> {
        if self.scanner == Scanner::Normal {
            return None;
        }
        let end_template = self.end_template_read(token);
        let sym = self.outer_name(token);
        if sym.is_none() && !end_template {
            return None;
        }
        if let Some(sym) = sym
            && self.part_kind(sym, token.span, crate::engine::env::outer_macro)
            && self.outer_name(token).is_none()
        {
            return None;
        }
        self.forbidden_outer(token, sym)
    }

    #[inline(never)]
    fn forbidden_outer(&mut self, token: Token, sym: Option<Sym>) -> Option<Token> {
        let (what, recovery) = match self.scanner {
            Scanner::Normal => return None,
            Scanner::Skipping => ("conditional text", Tok::Cs(self.intern("fi"))),
            Scanner::Defining => ("definition", Tok::Chr('}', Catcode::End)),
            Scanner::Matching(_) => ("use", Tok::Cs(self.par)),
            Scanner::Absorbing => ("text", Tok::Chr('}', Catcode::End)),
        };
        let of = match self.scanner {
            Scanner::Matching(call) => {
                self.runaway = Runaway::Outer;
                format!(" of \\{}", self.name(call))
            }
            _ => String::new(),
        };
        let name = sym.map_or_else(|| "endtemplate".to_string(), |sym| self.name(sym).to_string());
        let said = self.incomplete_if().unwrap_or_else(|| {
            format!("Forbidden control sequence found while scanning {what}{of}: \\{name} is \\outer, so the scan stops here")
        });
        self.diagnose(Code::ForbiddenOuter, token.span, said);
        self.unread(token);
        self.unread(Token::new(recovery, token.span));
        Some(Token::new(Tok::Chr(' ', Catcode::Space), token.span))
    }

    /// tex.web §§ 336-339 `check_outer_validity`. Returns `true` where the file closed and the `}`
    /// went back behind it (§ 362), so an `\ifcat` or `\detokenize` in the outer scan may take it.
    pub(super) fn file_ended_while_scanning(&mut self, file: Option<FileId>) -> bool {
        let (what, recovery) = match self.scanner {
            Scanner::Normal => return false,
            Scanner::Skipping => ("conditional text", "\\fi"),
            Scanner::Defining => ("definition", "}"),
            Scanner::Matching(_) => ("use", "\\par"),
            Scanner::Absorbing => ("text", "}"),
        };
        if matches!(self.scanner, Scanner::Matching(_)) {
            self.runaway = Runaway::FileEnded;
            return false;
        }
        self.scratch.skip_ended = self.scanner == Scanner::Skipping;
        let span = file.map_or_else(|| self.position_span(), |f| Span::new(f, 0, 0));
        let opener = self.scan_starts.last().map(|s| s.2);
        if let Some(opener) = opener.filter(|o| !self.own_file(o.file))
            && file.is_some_and(|f| self.own_file(f))
        {
            if file == Some(self.out.main_file) {
                self.ran_off.get_or_insert(opener);
            }
            self.library_runaway(&format!("File ended while scanning {what}"), opener);
        }
        let said =
            self.incomplete_if().unwrap_or_else(|| format!("file ended while scanning {what}. {recovery} inserted"));
        self.diagnose(Code::FileEnded, span, said);
        if recovery != "}" || file == Some(self.out.main_file) {
            return false;
        }
        self.end_input_frame();
        self.unread(Token::new(Tok::Chr('}', Catcode::End), span));
        true
    }

    /// tex.web § 336.
    fn incomplete_if(&self) -> Option<String> {
        const IFS: &str = "if ifcat ifnum ifdim ifodd ifvmode ifhmode ifmmode ifinner ifvoid ifhbox ifvbox ifx ifeof \
                           iftrue iffalse ifcase ifdefined ifcsname iffontchar ifincsname ifpdfprimitive ifpdfabsnum \
                           ifpdfabsdim";
        let (line, kind) = self.scratch.skipping.filter(|_| self.scanner == Scanner::Skipping)?;
        let name =
            kind.and_then(|k| IFS.split(' ').nth(usize::from(k.unsigned_abs()).checked_sub(1)?)).unwrap_or("if...");
        Some(format!("Incomplete \\{name}; all text was ignored after line {line}")) // not prose: TeX's own words, tex.web § 336
    }

    pub(crate) fn input_depth(&self) -> usize {
        self.input.len()
    }

    pub(super) fn pop_frame(&mut self) {
        let Some(frame) = self.input.pop() else { return };
        if matches!(frame, Frame::Tokens { .. }) && self.cell_base.is_some() {
            self.u_part_ended(self.input.len() + 1);
        }
        match frame {
            Frame::Boundary => {}
            Frame::Returned(tokens) => {
                self.held_tokens = self.held_tokens.saturating_sub(tokens.len());
                if tokens.capacity() <= SPARE_TOKENS {
                    self.spare_tokens = tokens;
                }
            }
            Frame::Tokens { expanding, held, upper, .. } => {
                self.held_tokens = self.held_tokens.saturating_sub(held);
                // tex.web § 1025.
                if !self.ending_output && expanding == Some(self.output_sym) && !upper && self.output_active() {
                    let output = Some(crate::engine::mode::group::OUTPUT);
                    let found = self
                        .env
                        .nests()
                        .enumerate()
                        .find_map(|(p, n)| n.filter(|n| n.code == output).map(|n| (p, n.conds as usize)));
                    if let Some((p, conds)) = found {
                        self.close_since((conds, self.env.group_id_at(p), self.env.assignments), false);
                    }
                }
                if let Some(sym) = expanding.filter(|_| !upper) {
                    self.close_call(sym);
                }
            }
            Frame::Pseudo { .. } => self.bump_expanding(self.pseudo_file, -1),
            Frame::File { mouth, package, depth, conds, ends_at, .. } => {
                let mut mouth = Rc::unwrap_or_clone(mouth);
                self.pass_directives_on(&mut mouth);
                self.source_progress = self.source_progress.max(ends_at.unwrap_or_default());
                self.out.timings.leave_file();
                self.out.lines += u64::from(mouth.line_of_text());
                // tex.web § 362.
                if package.is_some() || mouth.file == self.out.main_file {
                    self.balance_file(mouth.file, depth);
                }
                self.balance_conditionals(mouth.file, conds);
                if let Some((_, outer)) = self.alone.as_ref().filter(|_| mouth.file == self.out.main_file) {
                    *self.within = outer.clone();
                }
                if package.is_some() {
                    Rc::make_mut(&mut self.packages).pop();
                    if self.packages.is_empty()
                        && let Some(start) = self.load_start.take()
                    {
                        self.out.load_steps += self.out.steps.saturating_sub(start);
                    }
                }
                let name = package.unwrap_or(Sym(0));
                self.record(Step::CloseFile, name, Span::new(mouth.file, 0, 0));
                if self.file_calls.last().is_some_and(|(file, ..)| *file == mouth.file) {
                    self.file_call = self.file_calls.pop().and_then(|(_, call, _)| call);
                }
                self.file_depth = self.file_depth.saturating_sub(1);
                self.rehearsals_at_end();
                let ended = |l: usize| self.out.facts.loads.get(l).is_some_and(|load| load.file == Some(mouth.file));
                if self.identifying.is_some_and(ended) {
                    self.identifying = None;
                }
                if self.package_capture.as_ref().is_some_and(|c| c.file == mouth.file) {
                    self.finish_recording(false);
                }
                if self.suspended.last().is_some_and(|s| s.file == mouth.file)
                    && let Some(load) = self.suspended.pop()
                {
                    self.rehearse(load.file, load.parent, load.parent_id);
                }
                if self.cacheable_load == Some(mouth.file) {
                    self.end_nested_load(mouth.file);
                }
                if self.building.as_ref().is_some_and(|(file, ..)| *file == mouth.file) {
                    self.building = None;
                }
                self.watch_end(mouth.file);
            }
        }
    }

    /// A conditional a file leaves open stays (§§ 362, 494, 510), unless an approximation may have
    /// lost its `\fi`.
    pub(super) fn balance_conditionals(&mut self, file: FileId, depth: usize) {
        if self.conds.len() <= depth {
            return;
        }
        let sure = |(level, c): (usize, &CondFrame)| !c.many && !self.skip_unsure(c.at, level);
        if file != self.out.main_file && self.conds.iter().enumerate().skip(depth).all(sure) {
            return self.spoil_recording("it ended inside a conditional");
        }
        let open = self.conds.len() - depth;
        let opened = self.conds[depth].at;
        self.drop_conditionals(depth);
        let name = self.out.short_name(file).to_string();
        let at = format!("{}:{}", self.out.short_name(opened.file), opened.line);
        self.diagnose_as(
            Severity::Unsupported,
            Code::UnbalancedConditional,
            Span::new(file, 0, 0),
            format!("end of {name} occurred inside {open} unfinished conditional(s), the outermost begun at {at}"),
        );
    }

    /// A group the file leaves open is dropped without restoring, or a later unrelated `}` would
    /// undo its definitions.
    pub(super) fn balance_file(&mut self, file: FileId, depth: usize) {
        let spans = self.env.open_group_spans();
        let mut open = 0;
        while self.env.depth() > depth && self.env.discard_group() {
            open += 1;
        }
        if open == 0 {
            return;
        }
        let name = self.out.short_name(file).to_string();
        let where_from: Vec<String> = spans
            .iter()
            .rev()
            .take(3)
            .map(|(kind, span)| format!("{} at {}:{}", opened_by(*kind), self.out.short_name(span.file), span.line))
            .collect();
        // Assumption: a finished package closes its groups. Not at the main file's end, where the
        // open groups are a fact.
        let severity = if file == self.out.main_file { Severity::Info } else { Severity::Assumption };
        self.diagnose_as(
            severity,
            Code::UnbalancedFile,
            Span::new(file, 0, 0),
            format!("end of {name} occurred inside a group at level {open}. Opened by {}", where_from.join(", ")),
        );
    }

    /// tex.web § 325: used-up lists are popped first, so an `\expandafter` loop does not nest.
    pub(super) fn end_used_up_lists(&mut self) {
        // A pseudo file (§ 362) and the output routine's text (§ 1100) stay. An emptied put-back
        // frame goes, or a call pushed on it would share it with its caller.
        while self.input.last().is_some_and(|f| self.used_up(f)) {
            self.pop_frame();
        }
    }

    fn used_up(&self, frame: &Frame) -> bool {
        match frame {
            Frame::Tokens { toks, pos, expanding, upper, .. } => {
                *pos >= toks.len()
                    && *expanding != Some(self.pseudo_file)
                    && !(*expanding == Some(self.output_sym) && !*upper && self.output_active())
            }
            Frame::Returned(t) => t.is_empty(),
            _ => false,
        }
    }

    /// `\noexpand`'s put-back (tex.web §§ 358, 369).
    pub fn unread_noexpanded(&mut self, token: Token) {
        self.unread(token);
        self.unread(Token::new(Tok::Cs(self.dont_expand), token.span));
    }

    /// Takes the read back, for a token TeX reads only once.
    pub(crate) fn unread_uncounted(&mut self, token: Token) {
        self.unread(token);
        self.uncounted.push(token);
    }

    // Any other read forgets the uncounted tokens, since what took them back read none again.
    #[inline]
    pub(super) fn reread_now(&mut self) -> bool {
        !self.uncounted.is_empty() && self.reread_given()
    }

    #[inline(never)]
    fn reread_given(&mut self) -> bool {
        let Some(&want) = self.uncounted.last() else { return false };
        let next = match self.input.last() {
            Some(Frame::Returned(back)) => back.last(),
            Some(Frame::Tokens { toks, pos, .. }) => toks.get(*pos),
            _ => None,
        };
        let same = next.is_some_and(|t| t.tok == want.tok && t.span == want.span);
        if same {
            self.uncounted.pop();
            self.reread = true;
        } else {
            self.uncounted.clear();
        }
        same
    }

    /// `back_input` (tex.web § 325). The read consumed `\noexpand`'s marker, so
    /// `\count1=1\noexpand\x` expands `\x` afterwards.
    pub fn unread(&mut self, token: Token) {
        if self.read_noexpanded(token) {
            self.noexpanded = None;
        }
        if self.last_file == Some(token.span.file) {
            self.note_given_back(token.span);
        }
        self.put_back(std::slice::from_ref(&token));
        // tex.web §§ 324, 325: the used-up lists end before the brace is uncounted.
        self.count_brace(&token, -1);
    }

    fn put_back(&mut self, tokens: &[Token]) {
        let n = self.input.len();
        if matches!(self.input.last(), Some(Frame::Returned(back)) if back.is_empty())
            && n > 1
            && !self.used_up(&self.input[n - 2])
            && let Some(Frame::Returned(back)) = self.input.last_mut()
        {
            back.extend(tokens.iter().rev().copied());
        } else {
            self.end_used_up_lists();
            self.push_returned(tokens);
        }
        self.held_tokens += tokens.len();
        self.share_returned();
    }

    /// Every path and every undo copies put-back text, so a long one becomes a shared list: a loop
    /// putting back more than it reads would cost its whole text at every step.
    fn share_returned(&mut self) {
        let Some(Frame::Returned(back)) = self.input.last() else { return };
        if back.len() < LONG_RETURNED || back.iter().any(|t| self.recent_file_spans.contains(&t.span)) {
            return;
        }
        let toks: Rc<[Token]> = back.iter().rev().copied().collect();
        let at = (self.conds.len(), self.env.group_id(), self.env.assignments);
        self.input.pop();
        let held = toks.len();
        self.push_frame(Frame::Tokens { toks, pos: 0, expanding: None, held, upper: false, at });
    }

    /// What a recorded call puts back stays its own, or the call would end with its list while its text still waits.
    /// Not on split paths: they meet by the levels of their input, which must not tell which calls each has recorded.
    pub(super) fn push_returned(&mut self, tokens: &[Token]) {
        if !(self.call_rec_ends() && self.exact())
            && matches!(self.input.last(), Some(Frame::Returned(_)))
            && let Some(Frame::Returned(top)) = self.input.last_mut()
        {
            return top.extend(tokens.iter().rev().copied());
        }
        let mut list = std::mem::take(&mut self.spare_tokens);
        list.clear();
        list.extend(tokens.iter().rev().copied());
        self.input.push(Frame::Returned(list));
    }

    pub(super) fn push_frame(&mut self, frame: Frame) {
        self.input.push(frame);
    }

    /// A primitive's text has its operand's span (tex.web § 465), so `\string` puts a whole name at
    /// one span. Counting each token would push out real peeks.
    pub(super) fn note_given_back(&mut self, span: Span) {
        if self.recent_file_spans.contains(&span) {
            return;
        }
        let mut own = self.recent_file_spans.iter().enumerate().filter(|(_, s)| s.file == span.file).map(|(i, _)| i);
        if let Some(oldest) = own.next()
            && own.count() + 1 >= RECENT_FILE_SPANS
        {
            self.recent_file_spans.remove(oldest);
        }
        self.recent_file_spans.push(span);
    }

    pub fn unread_all(&mut self, tokens: &[Token]) {
        if tokens.is_empty() {
            return;
        }
        let last_file = self.last_file;
        for t in tokens.iter().filter(|t| last_file == Some(t.span.file)) {
            self.note_given_back(t.span);
        }
        self.put_back(tokens);
        for t in tokens {
            self.count_brace(t, -1); // after the lists end, as in [`Machine::unread`]
        }
    }

    pub(crate) fn insert_made(&mut self, tokens: &[Token]) {
        if tokens.len() < LONG_RETURNED { self.unread_all(tokens) } else { self.push_tokens(tokens.into()) }
    }

    pub(crate) fn source_mark(&self, at: usize) -> Option<SourceMark> {
        let level = self.input.iter().rposition(|f| !read_out(f))?;
        let (mouth, eof_seen) = match &self.input[level] {
            Frame::File { mouth, eof_seen, .. } => (mouth.clone(), *eof_seen),
            Frame::Pseudo { mouth, pos: 0, .. } => (mouth.clone(), false),
            _ => return None,
        };
        Some(SourceMark { at, level, mouth, eof_seen, progress: self.source_progress, lines: self.lines_read })
    }

    /// File text read since `mark` is read from the file again, so the path ends up like one that
    /// never read it.
    pub(crate) fn give_back(&mut self, out: &mut Vec<Token>, k: usize, mark: Option<&SourceMark>) {
        let tail = out.split_off(k);
        let read = mark.map_or(0, |m| (k + tail.len()).saturating_sub(m.at).min(tail.len()));
        let split = tail.len() - read;
        let rewinds = mark.is_some_and(|m| {
            let progress = self.source_progress - m.progress;
            read > 0
                && self.input.iter().rposition(|f| !read_out(f)) == Some(m.level)
                && match &self.input[m.level] {
                    Frame::File { mouth, .. } => {
                        progress == read as u64
                            && mouth.file == m.mouth.file
                            && tail[split..].iter().all(|t| t.span.file == m.mouth.file)
                    }
                    Frame::Pseudo { pos, .. } => progress == 0 && *pos == 0,
                    _ => false,
                }
        });
        let Some(m) = mark.filter(|_| rewinds) else { return self.unread_all(&tail) };
        for t in &tail[split..] {
            self.count_brace(t, -1);
        }
        match &mut self.input[m.level] {
            Frame::File { mouth, eof_seen, .. } => (*mouth, *eof_seen) = (m.mouth.clone(), m.eof_seen),
            Frame::Pseudo { mouth, .. } => *mouth = m.mouth.clone(),
            _ => {}
        }
        (self.source_progress, self.lines_read) = (m.progress, m.lines);
        self.unread_all(&tail[..split]);
    }

    /// No `&` in `f`'s text ends a cell and `align_state` stays (tex.web §§ 342, 357).
    pub(crate) fn reread_braced<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let braces = self.align_state;
        self.align_state += 1;
        let out = f(self);
        self.align_state = braces;
        out
    }

    /// tex.web §§ 325, 347, 357.
    pub(crate) fn count_brace(&mut self, token: &Token, by: i64) {
        match token.tok {
            Tok::Chr(_, Catcode::Begin) => self.align_state += by,
            Tok::Chr(_, Catcode::End) => self.align_state -= by,
            _ => {}
        }
    }

    /// Takes no step, so tokens put back in front of it do not make its read count twice.
    pub fn peek(&mut self) -> Option<Token> {
        if let Some(t) = self.peek_reread() {
            return Some(t);
        }
        if let Some(t) = self.given_char() {
            self.look_again(t, false);
            return Some(t);
        }
        let (steps, read) = (self.out.steps, self.read);
        let t = self.next_token()?;
        let again = self.out.steps == steps;
        (self.out.steps, self.read) = (steps, read);
        if again {
            self.unread_uncounted(t)
        } else {
            self.unread(t)
        }
        Some(t)
    }

    fn peek_reread(&mut self) -> Option<Token> {
        let Some(Frame::Returned(back)) = self.input.last() else { return None };
        let (&t, &want) = (back.last()?, self.uncounted.last()?);
        let plain = t.tok == want.tok
            && t.span == want.span
            && t.span.col & Span::TAG == 0
            && self.cell_base.is_none()
            && self.scanner == Scanner::Normal
            && t.tok != Tok::Cs(self.end_template)
            && t.tok != Tok::Cs(self.dont_expand)
            && !self.out.timings.is_enabled();
        if !plain || !self.list_ready(0) {
            return None;
        }
        self.reread = true;
        self.noexpanded = None;
        let given = self.recent_file_spans.iter().rposition(|s| *s == t.span);
        if let Some(i) = given {
            self.recent_file_spans.swap_remove(i);
            self.recent_file_spans.push(t.span);
        }
        self.last_file = given.map(|_| t.span.file);
        Some(self.uncounted_read(t))
    }

    pub(crate) fn given_char(&self) -> Option<Token> {
        let n = self.input.len();
        let Some(Frame::Returned(back)) = self.input.last() else { return None };
        let &t = back.last()?;
        let plain = matches!(t.tok, Tok::Chr(_, cat) if cat != Catcode::Active && cat != Catcode::Tab);
        (plain
            && t.span.col & Span::TAG == 0
            && !self.out.timings.is_enabled()
            && self.list_ready(0)
            && !(back.len() == 1 && n > 1 && self.used_up(&self.input[n - 2])))
        .then_some(t)
    }

    pub(crate) fn look_again(&mut self, t: Token, counted: bool) {
        let again = self.reread_now();
        self.given_back(t);
        if counted && !again {
            self.out.steps += 1;
            self.read += 1;
        }
        self.uncounted_read(t);
        self.noexpanded = None;
        if self.last_file == Some(t.span.file) {
            self.note_given_back(t.span);
        }
        self.held_tokens += 1;
        if !counted && again {
            self.uncounted.push(t);
        }
    }

    pub fn push_tokens(&mut self, toks: Rc<[Token]>) {
        if toks.is_empty() || self.held_tokens + toks.len() > self.cfg.limits.held_tokens {
            if !toks.is_empty() {
                let at = toks[0].span;
                self.limit_reached("held_tokens", at);
            }
            return;
        }
        self.held_tokens += toks.len();
        self.end_used_up_lists();
        let held = toks.len();
        let at = (self.conds.len(), self.env.group_id(), self.env.assignments);
        self.push_frame(Frame::Tokens { toks, pos: 0, expanding: None, held, upper: false, at });
    }

    /// tex.web § 323. What it expands is attributed to the list, not to the macro that triggered
    /// it.
    pub(crate) fn push_inserted(&mut self, sym: Sym, toks: Rc<[Token]>, span: Span) {
        let node = self.force_reference(sym, span);
        // The list is read here, so this place depends on the call that set it, however often the
        // name is rewritten.
        let defs = self.env.link_defs(sym);
        for def in defs.iter() {
            self.out.graph.add_raw_edge(node, def.site, EdgeKind::READS);
            if let Some(maker) = def.by() {
                self.out.graph.add_raw_edge(node, maker, EdgeKind::SIDE_EFFECT_ON_CALL);
            }
        }
        self.note_list(sym, &toks, &defs, node);
        self.end_used_up_lists();
        self.bump_expanding(sym, 1);
        crate::push_shared(&mut self.within, (sym, node));
        let before = self.input.len();
        let held = toks.len();
        self.push_parts(smallvec::smallvec![(toks, held)], sym);
        if self.input.len() == before {
            Rc::make_mut(&mut self.within).pop();
        }
    }

    /// Notes that `node` reads the list `toks` of `sym`, which `defs` set, for [`Machine::set_back`].
    fn note_list(&mut self, sym: Sym, toks: &Rc<[Token]>, defs: &Defs, node: NodeId) {
        let found = self.engine_sym(&format!("{}.read", self.name(sym)));
        let value = Value::Toks(toks.clone());
        let defs = std::iter::once(Made::new(node, None)).chain(defs.iter().copied()).collect();
        self.env.set(found, Binding { value, defs, ..Binding::builtin(Meaning::Unknown) }, true);
    }

    /// The definitions of the list `name`, if `value` is what it held when TeX read it and it is set from within that
    /// very run. Such a list, as LaTeX's `\\everypar` at each paragraph, is as it was before.
    pub(super) fn set_back(&mut self, name: Sym, value: &Value) -> Option<Defs> {
        let Value::Toks(toks) = value else { return None };
        let mut around = self.within.last().map(|(_, node)| *node);
        if around.is_none() || !self.cds.is_empty() {
            return None;
        }
        let found = self.out.interner.lookup(&format!("{ENGINE}{}.read", self.name(name)))?;
        if !matches!(self.env.value(found), Value::Toks(had) if had[..] == toks[..]) {
            return None;
        }
        let defs = self.env.defs(found);
        let (read, before) = defs.split_first()?;
        while around != Some(read.site) {
            around = self.out.graph.vertex(around?)?.within.filter(|&at| at >= read.site);
        }
        Some(Defs::from_slice(before))
    }

    pub(super) fn push_parts(&mut self, mut parts: super::Parts, sym: Sym) {
        parts.retain(|(toks, _)| !toks.is_empty());
        let held: usize = parts.iter().map(|(_, n)| n).sum();
        if parts.is_empty() || self.held_tokens + held > self.cfg.limits.held_tokens {
            self.bump_expanding(sym, -1);
            if let Some((toks, _)) = parts.first() {
                self.limit_reached("held_tokens", toks[0].span);
            }
            return;
        }
        self.held_tokens += held;
        let last = parts.len() - 1;
        let at = (self.conds.len(), self.env.group_id(), self.env.assignments);
        for (i, (toks, held)) in parts.into_iter().enumerate().rev() {
            self.push_frame(Frame::Tokens { toks, pos: 0, expanding: Some(sym), held, upper: i < last, at });
        }
    }

    pub(crate) fn push_pseudo(&mut self, mut mouth: Box<Mouth>, at: Span, eof: Rc<[Token]>, text: bool) {
        self.end_used_up_lists();
        // etex.ch § 362: a pseudo file reads its first line at once, so a pending `\endinput`
        // empties it.
        if self.take_pending_eof() {
            mouth.inherit_eof(true);
        }
        self.input.push(Frame::Pseudo { mouth: Rc::from(mouth), at, eof, pos: 0, text });
    }

    pub(crate) fn bump_expanding(&mut self, sym: Sym, delta: i32) {
        let i = sym.0 as usize;
        if self.expanding.len() <= i {
            self.expanding.resize(i + 1, 0);
        }
        self.expanding[i] = if delta < 0 { self.expanding[i].saturating_sub(1) } else { self.expanding[i] + 1 };
    }

    pub fn open_group(&mut self, kind: GroupKind, span: Span) {
        if self.env.depth() + 1 >= crate::engine::exec::GROUP_LEVELS {
            self.group_overflow(span);
        }
        let site = if self.last_file == Some(span.file) { span } else { self.stood_at(span) };
        self.env.push_group_at(kind, span, site);
    }

    /// tex.web § 274. The outermost level is 1.
    #[cold]
    fn group_overflow(&mut self, span: Span) {
        let wide = self.out.plugins.engine.has_unicode_math();
        let most = if wide { crate::engine::exec::GROUP_LEVELS_WIDE } else { crate::engine::exec::GROUP_LEVELS };
        if self.env.depth() + 1 != most || self.halted {
            return;
        }
        let msg = format!("TeX capacity exceeded, sorry [grouping levels={most}]");
        if self.surely_run() && !self.env.many_groups() {
            let msg = format!("{msg}: TeX and the analysis stop here");
            self.diagnose(Code::CapacityExceeded, span, msg);
            self.halted = true;
        } else {
            self.possible_tex_error(&msg, span);
        }
    }

    pub(super) fn unfold_group(&mut self, token: Token) {
        let syms = self.typed_syms();
        let by = token.cs().unwrap_or(self.unknown);
        if self.split(by, token.span, 2, |m, arm| {
            let typed = crate::engine::env::typed!(m, syms);
            m.env.unfold(arm == 0, &mut m.catcodes, &typed);
            true
        }) {
            return;
        }
        let kinds: Vec<GroupKind> = self.env.groups().iter().rev().take(2).map(|g| g.0).collect();
        let typed = crate::engine::env::typed!(self, syms);
        if let [top, below] = kinds[..]
            && top == below
        {
            self.env.unfold(false, &mut self.catcodes, &typed);
            self.mint();
            self.env.set_top_many();
        } else {
            self.diagnose(
                Code::UnbalancedPath,
                token.span,
                "path limit reached: this group end is assumed to close one of the open groups".into(),
            );
        }
        let typed = crate::engine::env::typed!(self, syms);
        self.env.unfold(true, &mut self.catcodes, &typed);
        self.mint();
    }

    /// A cut drops the closers of the `\begingroup`s its text opened. A `}` that meets them closes
    /// them as the cut would.
    fn close_cut_groups(&mut self, span: Span) -> bool {
        let groups = self.env.groups();
        let n = groups.iter().rev().take_while(|g| g.0 == GroupKind::SemiSimple && !g.1).count();
        if n == 0 || groups.iter().rev().nth(n).is_none_or(|g| g.0 != GroupKind::Simple) {
            return false;
        }
        for _ in 0..n {
            let nest = self.env.nest();
            let syms = self.typed_syms();
            let typed = crate::engine::env::typed!(self, syms);
            self.env.close_since(0, self.doc_mark, false, &mut self.catcodes, &typed);
            self.mint();
            self.group_dropped(nest, span);
        }
        self.diagnose(Code::UnbalancedPath,
            span,
            "a `}` after a cut met groups the cut text opened. They are assumed closed, as their closers went with the text".into(),
        );
        true
    }

    /// tex.web § 269. A closer with no group, or one for a group opened outside the analyzed
    /// region, is ignored.
    pub fn close_group(&mut self, closer: GroupKind, token: Token) {
        let span = token.span;
        if self.env.top_many() {
            self.unfold_group(token);
        }
        let Some(kind) = self.env.group_kind() else {
            // tex.web § 1068.
            if closer == GroupKind::Simple {
                self.diagnose(Code::TooManyBraces, span, "`}` closes no group".into());
            }
            // tex.web § 1066. After a cut the group may have opened in the cut text.
            if closer == GroupKind::SemiSimple && !self.after_cut() && !self.approximated {
                self.diagnose(Code::MismatchedGroup, span, "Extra \\endgroup".into());
            }
            return;
        };
        if !closer.closes(kind) {
            if closer == GroupKind::Simple {
                if self.after_cut() && self.close_cut_groups(span) {
                    return self.close_group(closer, token);
                }
                // tex.web § 1069.
                let msg = format!("extra }}, or forgotten {}", name_of(kind));
                self.diagnose(Code::MismatchedGroup, span, msg);
                self.align_state += 1;
                return;
            }
            // tex.web § 1064.
            let empty = if kind == GroupKind::MathLeft { "." } else { "" };
            let msg = format!("missing {}{empty} inserted before {}", name_of(kind), name_of(closer));
            self.diagnose(Code::MismatchedGroup, span, msg);
            // tex.web § 1197: one `$` is inserted, and what follows is no second one
            if kind == (GroupKind::Math { display: true }) {
                self.diagnose(Code::DisplayHalfClosed, span, "Display math should end with $$".into());
            }
            self.unread(token);
            // The inserted `}` is read, so a cell's `&` or `\cr` counts it (tex.web § 1127).
            self.align_state -= i64::from(kind == GroupKind::Simple);
            return self.close_group(kind, token);
        }
        if closer == GroupKind::SemiSimple
            && self.within.is_empty()
            && let Some((_, opened)) = self.env.open_group_spans().last().copied()
            && opened.file == span.file
            && opened.line < span.line
            && self.own_file(span.file)
        {
            self.out.facts.groups.push((opened, span));
        }
        if closer == GroupKind::Simple && self.cr_inserted(token) {
            return;
        }
        // tex.web § 800.
        self.close_entry();
        let ended = crate::analysis::observe::environment_set(self)
            .then(|| crate::analysis::observe::current_environment(self))
            .flatten();
        let nest = self.env.nest();
        if nest.is_some_and(|n| n.level && self.par_ends_group(n, token)) {
            return;
        }
        if let Some(n) = nest.filter(|n| n.code == Some(crate::engine::mode::group::OUTPUT)) {
            self.end_output(n, span);
        }
        // tex.web §§ 1100, 1133: the box's paragraph ends before `unsave`, with the box's own
        // `\hsize`.
        if nest.is_some_and(|n| n.level) && self.mode.meets(crate::engine::mode::Modes::HORIZONTAL) {
            self.end_graf();
        }
        let capped = nest.is_some_and(|n| n.level) && self.natural.is_none_or(|n| n.capped);
        self.scratch.max_depth = capped.then(|| self.dimen_parameter("boxmaxdepth"));
        let level = self.env.group_level();
        self.note_ending(span);
        let popped = self.unsave();
        let plain = kind == GroupKind::SemiSimple && nest.is_none() && popped.as_ref().is_some_and(Vec::is_empty);
        if let Some(after) = popped {
            self.unread_all(&after);
            self.group_closed(nest, span);
        }
        if let Some(inner) = ended {
            crate::analysis::observe::environment_closed(self, inner, span);
        }
        if !self.call_recs.is_empty() {
            self.note_group_closed(level, token, plain);
        }
        self.sync_end_line();
    }

    /// Keeps what the innermost group's end restores, for the questions about a place of the document.
    fn note_ending(&mut self, closer: Span) {
        // a package's groups are no places of the document, and its cache does not carry them
        if self.package_capture.is_some() || self.package().is_some() {
            return;
        }
        let mut sites = self.env.open_group_sites().rev();
        let (Some(open), parent) = (sites.next(), sites.next()) else { return };
        drop(sites);
        if !self.own_file(open.file) {
            return;
        }
        let typed = self.within.is_empty() && self.own_file(closer.file);
        // one that a call opened inside another of its own and closed again is seen from no place
        if !typed && parent == Some(open) && self.stood_at(closer) == open {
            return;
        }
        if !self.env.ends_a_definition() {
            return;
        }
        // the group holds up to and at a typed closer, else up to what the call has read of the file
        let read = || {
            let here = self.input.iter().rev().find_map(|frame| match frame {
                Frame::File { mouth, .. } => Some(mouth.here()),
                _ => None,
            })?;
            (here.file == open.file).then(|| Span { col: here.col.saturating_sub(1), ..here })
        };
        let close = match typed {
            true => closer,
            false => read().unwrap_or_else(|| self.stood_at(closer)),
        };
        let (depth, certain) = (self.env.group_level() as u16, self.surely_run());
        let end = crate::analysis::facts::Ended { open, close, depth, certain };
        // a loop ends the same group over and over
        if self.out.facts.ended.last() != Some(&end) {
            self.out.facts.ended.push(end);
        }
    }

    /// tex.web § 281. Returns the group's `\aftergroup` tokens.
    pub(crate) fn unsave(&mut self) -> Option<Vec<Token>> {
        // Only a group that changed a letter itself restores one.
        let depth = self.env.depth();
        let before = self.letters_depth.filter(|&d| d >= depth && depth > 0).map(|_| self.catcodes.ascii_low());
        let popped = self.env.pop_group(&mut self.catcodes);
        self.restore_box_chars();
        if let Some(cats) = before {
            let now = self.catcodes.ascii_low();
            let (before, now) = match cats == now {
                true => (0, 0),
                false => (super::assign::letter_mask(&cats), super::assign::letter_mask(&now)),
            };
            for c in super::assign::mask_chars(before & !now) {
                self.note_letter(c, false);
            }
            for c in super::assign::mask_chars(now & !before) {
                self.note_letter(c, true);
            }
            self.letters_depth = Some(depth - 1).filter(|&d| d > 0);
        }
        popped
    }

    /// tex.web §§ 1138, 1197: `$$ … $$` is one group.
    pub(crate) fn take_math_shift(&mut self) -> bool {
        let Some(token) = self.next_token() else { return false };
        if self.category_of(token) == Some(Catcode::Math) {
            return true;
        }
        self.unread(token);
        false
    }

    /// tex.web § 1063.
    pub fn category_of(&self, token: Token) -> Option<Catcode> {
        match token.tok {
            Tok::Chr(_, catcode) => Some(catcode),
            Tok::Cs(sym) => match self.env.meaning_to_move(sym) {
                Meaning::Char(_, catcode) => Some(catcode),
                _ => None,
            },
            Tok::Param(_) => None,
        }
    }
}

#[cfg(test)]
mod returned_tests {
    use super::*;

    /// Trials of pgf's arrow macros never ended: each branch copied all text put back so far.
    #[test]
    fn long_put_back_text_is_shared_and_read_in_order() {
        const TEXTS: usize = 40;
        let cfg = bare_config();
        let mut m = Machine::new(&cfg, std::path::PathBuf::new());
        let text = |i: usize| -> Vec<Token> {
            let chr = char::from(b'a' + (i % 26) as u8);
            vec![Token::new(Tok::Chr(chr, Catcode::Letter), Span::default()); LONG_RETURNED / 3]
        };
        for i in 0..TEXTS {
            m.unread_all(&text(i));
        }
        let copied = m.input.iter().map(|f| if let Frame::Returned(t) = f { t.len() } else { 0 }).sum::<usize>();
        assert!(copied < LONG_RETURNED, "{copied} tokens would be copied by each branch");
        for t in (0..TEXTS).rev().flat_map(text) {
            assert_eq!(m.next_token().map(|n| n.tok), Some(t.tok));
        }
    }
}
