//! Reading tokens: input frames, pushing back, groups.

use super::*;

impl<'a> Machine<'a> {
    /// Whether the kernel is being read, as an `-ini` run reads it.
    pub(crate) fn in_format(&self) -> bool {
        self.budget.is_some()
    }

    pub fn intern(&mut self, s: &str) -> Sym {
        if !self.minted.get_mut().is_empty() {
            self.mint();
        }
        self.out.interner.intern(s)
    }

    /// [`Machine::intern`] of a name a document gives in full ([`crate::engine::tex::named_char`]).
    pub(crate) fn intern_named(&mut self, name: &str) -> Sym {
        let name: String = name.chars().map(crate::engine::tex::named_char).collect();
        self.intern(&name)
    }

    /// [`Machine::intern`] of the name `key` stands for ([`crate::engine::tex::Interner::keyed`]).
    pub(crate) fn intern_keyed(&mut self, key: crate::engine::tex::NameKey, name: impl FnOnce(&mut String)) -> Sym {
        if !self.minted.get_mut().is_empty() {
            self.mint();
        }
        let cell = crate::engine::commands::name_cell(&key);
        self.out.interner.keyed(key, cell, name)
    }

    /// [`Machine::intern`] of a name the code spells out: found by the text's address, not its hash.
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

    /// The line of the innermost file being read (`\inputlineno`): past a line's end, that line until the next is read
    /// (tex.web § 362).
    pub fn input_line(&self) -> Option<u32> {
        self.input.iter().rev().find_map(|frame| match frame {
            Frame::File { mouth, .. } => Some(mouth.tex_line()),
            Frame::Pseudo { mouth, .. } => Some(mouth.tex_line()),
            _ => None,
        })
    }

    /// The file the innermost input file frame reads.
    pub fn input_file(&self) -> Option<crate::engine::tex::FileId> {
        self.input.iter().rev().find_map(|frame| match frame {
            Frame::File { mouth, .. } => Some(mouth.here().file),
            _ => None,
        })
    }

    pub fn resolver_mut(&mut self) -> &mut Resolver {
        &mut self.resolver
    }

    pub fn package(&self) -> Option<Sym> {
        self.packages.last().map(|(name, _)| *name)
    }

    /// The next token, ending a scan that the end of a file interrupts.
    ///
    /// tex.web §§ 336-339: a file ending mid-scan ends that scan and returns nothing.
    /// A read outside a scan goes on in the file that opened this one, so `\futurelet`
    /// in `\@ifnextchar` sees past the end of an `\input` file.
    pub fn next_token(&mut self) -> Option<Token> {
        self.read(false)
    }

    /// tex.web §§ 380, 506: a conditional's operand takes the `\endtemplate` behind a `v` part as a command that does
    /// not expand. The `v` part then ends in no `&` or `\cr`.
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

    /// Every token read counts against the budget, so a runaway loop in any reader terminates.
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
        // Both checks start with a cheap test: they are hot.
        if self.cell_base == Some(self.align_state) && self.template_end_read(token) {
            return self.read(across_files);
        }
        // tex.web § 336: `check_outer_validity` runs on every token read, not only at a file's end.
        if self.scanner != Scanner::Normal
            && let Some(space) = self.outer_while_scanning(token)
        {
            return Some(space);
        }
        // tex.web § 780: outside a scan `\endtemplate` only says the cell's
        // `v` part is over; the `&` or `\cr` behind it ends the cell.
        if token.tok == Tok::Cs(self.end_template) {
            self.v_part_read();
            return self.read(across_files);
        }
        if token.tok != Tok::Cs(self.dont_expand) {
            self.noexpanded = None;
            return Some(token);
        }
        // tex.web § 358: the marker goes, and the token is read as `\relax` would be, whatever its meaning.
        let token = self.read_token(across_files)?;
        self.count_brace(&token, 1);
        self.noexpanded = Some(token);
        Some(token)
    }

    /// Whether the token the last read returned stood behind a `\noexpand`
    /// marker and would otherwise have been expanded.
    pub fn read_noexpanded(&self, token: Token) -> bool {
        self.noexpanded.is_some_and(|t| t.tok == token.tok && t.span == token.span)
    }

    /// The rest of a `{…}` group read at once from the token list on top, braces stripped:
    /// what [`Machine::read`] does token by token where a read only counts a step and a brace.
    /// `false`: nothing is read ([`Machine::list_run`]), or `\par` ends a short argument in it.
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

    /// The token list on top and where it stands, where reads from it are plain list reads of
    /// [`Machine::list_token`]: then a run of them is taken at once ([`Machine::take_reads`]).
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

    /// Whether [`Machine::read`] of `t` is a list read and no more: no tag, template end,
    /// `\noexpand` marker or, in a scan, `\outer` macro.
    pub(super) fn plain_read(&self, t: Token) -> bool {
        t.span.col & Span::TAG == 0
            && t.cs().is_none_or(|s| {
                s != self.end_template
                    && s != self.dont_expand
                    && !(self.scanner != Scanner::Normal
                        && self.env.peek(s.0).is_some_and(|b| matches!(&b.meaning, Meaning::Macro(m) if m.outer)))
            })
            // An active character may be `\outer` too: the slow read looks.
            && !(self.scanner != Scanner::Normal && t.is_cat(Catcode::Active))
    }

    /// How many reads from here meet no budget check, pause or step limit.
    pub(super) fn run_room(&self) -> usize {
        let steps = self.out.steps;
        let check = (CHECK_INTERVAL + self.checked_at).saturating_sub(steps);
        let room = self.cfg.limits.steps.saturating_sub(steps).min(check).min(PAUSE_MASK - (steps & PAUSE_MASK));
        if steps.wrapping_sub(self.checked_at) >= CHECK_INTERVAL { 0 } else { room as usize }
    }

    /// Takes `run`, the next tokens of the list on top ([`Machine::list_run`]), as `list_token`
    /// and `read` would one by one.
    pub(super) fn take_reads(&mut self, run: &[Token]) {
        if let Some(Frame::Tokens { pos, .. }) = self.input.last_mut() {
            *pos += run.len();
        }
        let Some(last) = run.last() else { return };
        // What each read sets, set once for the run.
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

    /// [`Machine::read_token`] where a token list is on top and nothing else decides the read:
    /// no budget check or pause due, no cut, no recording that ends. `None` leaves
    /// the read to it, with nothing changed but a top frame no longer shared.
    #[inline]
    pub(super) fn list_token(&mut self) -> Option<Token> {
        if !self.list_ready(0) {
            return None;
        }
        // Most reads: the list on top goes on, and no token was given back uncounted.
        if self.uncounted.is_empty()
            && let Some(t) = self.input.next_in_list()
        {
            self.last_file = None;
            return Some(self.counted_read(t));
        }
        self.list_token_back()
    }

    /// [`Machine::list_token`] where a token was given back, or the list on top is read out.
    #[inline(never)]
    fn list_token_back(&mut self) -> Option<Token> {
        let timed = self.out.timings.is_enabled();
        // A put-back frame read out goes as `take_token` drops it: no token behind it is a reread.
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
            // A token given back, mostly by a scan that expands it next.
            Frame::Returned(_) if !timed => self.pop_returned()?,
            _ => return None,
        };
        if again {
            return Some(self.uncounted_read(t));
        }
        Some(self.counted_read(t))
    }

    /// The next token of the list on top.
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

    /// Whether a read from the token list on top, `extra` frames above the input as it stands,
    /// is only that: no budget check or pause due, no cut, no recording that ends.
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

    /// The token after blanks, as [`Machine::skip_spaces`] then [`Machine::next_token`] read it.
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

    /// Whether [`Machine::read_again`] of `t` can skip the put-back frame: the read after it
    /// would be a list read where [`Machine::read`] only counts its brace (net nothing) and
    /// asks a name whether it is `\outer`. Not a `}`: [`Machine::after_cut`] counts the frame.
    pub(super) fn plain_reread(&self, t: Token) -> bool {
        t.span.col & Span::TAG == 0
            && !t.is_cat(Catcode::End)
            && !self.out.timings.is_enabled()
            && self.uncounted.is_empty()
            && self.cell_base.is_none()
            && self.plain_read(t)
    }

    /// `t`, just read, read again at once: what [`Machine::unread_uncounted`] and the read
    /// after it leave, without the put-back frame where [`Machine::plain_reread`] allows.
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

    /// The newest token of the put-back frame on top. An emptied frame stays until
    /// [`Machine::take_token`] pops it: popping it here broke a cut's view of the input
    /// (`termination::text_a_cut_left_raises_no_extra_brace`).
    #[inline]
    fn pop_returned(&mut self) -> Option<Token> {
        let Some(Frame::Returned(tokens)) = self.input.last_mut() else { return None };
        let t = tokens.pop()?;
        self.given_back(t);
        Some(t)
    }

    /// A token a lookahead gave back is read again: it came from the file being read when
    /// that file is where it stands.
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
        // a language server answers from its last analysis meanwhile, even inside one long command
        if self.out.steps & PAUSE_MASK == 0 {
            crate::util::progress::pause();
        }
        if self.out.timings.is_enabled() {
            self.out.timings.count_token();
        }
        self.out.timings.count_main_token();
        // A scan that began in text a cut dropped ends there: it never
        // reads on into the file below ([`Machine::scan_end`]).
        if self.scan_cut {
            if !(self.reading_command && self.step_depth == 1) {
                return None;
            }
            self.scan_cut = false;
            self.scan_starts.clear();
        }
        let looked = self.looked.take();
        loop {
            // A skipped region's readers find the input ended, as at the
            // budget: only the main loop reads on.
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
                    // A `\scantokens` pseudo file ends like a file.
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
                    // etex.ch § 362: `\everyeof` is read as the pseudo file ends, so the
                    // value its own text set counts. `\endinput` skips it.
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
                    // A pseudo file ends like a file.
                    if !text && !across_files && self.scanner != Scanner::Normal {
                        if self.file_ended_while_scanning(None) {
                            continue;
                        }
                        return None;
                    }
                }
                Some(Frame::File { mouth: rc, eof_seen, .. }) => {
                    // Kept for a reread only where a category may be undecided.
                    let mut before = (!catcodes.all_known()).then(|| rc.clone());
                    let mouth = Rc::make_mut(rc);
                    mouth.choices = true;
                    let next = looked
                        .and_then(|l| mouth.take_looked(l, *end_line))
                        .or_else(|| mouth.next_with(catcodes, &mut out.interner, *end_line));
                    let next = next.map(|t| mouth.named_par(t, *par, &mut out.interner));
                    note_lines(out, own_files, mouth);
                    // A line of choices this read ran into: taken apart at the loop's top.
                    if !mouth.choices {
                        continue;
                    }
                    if let Some(t) = next {
                        // A character that may be structural, or a letter that may carry a name on: a path for
                        // each category, on which it has that one, reads it again.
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
                        // Unshared again, so the reads below change it in place.
                        drop(before);
                        match self.scanner {
                            Scanner::Skipping => self.skip_directives(),
                            scanner => self.place_directives(!matches!(scanner, Scanner::Normal)),
                        }
                        let Some(Frame::File { mouth, .. }) = self.input.last_mut() else { return Some(t) };
                        let mouth = Rc::make_mut(mouth);
                        let here = mouth.here();
                        // The character an unknown-text token stood for, so
                        // that executing it later can be bounded by what
                        // that character could mean (tex.web §§ 232, 344).
                        let unknown = mouth.last_unknown.take();
                        let written = mouth.written.take();
                        let digit = (mouth.digit.take(), mouth.number.take());
                        if let Some(c) = unknown {
                            self.unknown_chars.insert(t.span, c);
                        }
                        let t = self.read_back(t, written, digit);
                        // A letter or an other character either way: one of the two tokens.
                        let plain = (1 << Catcode::Letter as u8) | (1 << Catcode::Other as u8);
                        let chars = unknown.filter(|&c| self.catcodes.cats(c) & !plain == 0);
                        // A path takes the guard's cuts made on its line before it came.
                        let key = self.guard_key(here);
                        if self.guard_seen.line != key {
                            self.guard_seen.line = key;
                            self.guard_seen.level = self.guard.lines.get(&key).map_or(0, |e| e.1);
                        }
                        self.source_progress += 1;
                        if self.own_file(t.span.file) {
                            // Of the user's files only: a package served from its cache reads no line.
                            if self.line_seq.0 != (t.span.file, t.span.line) {
                                self.line_seq = ((t.span.file, t.span.line), self.line_seq.1 + 1, self.out.tex_steps());
                            }
                            self.doc_mark = self.env.assignments;
                        }
                        self.env.clear_recent();
                        let main = self.reading_command && self.step_depth == 1;
                        self.read_on(t.span, main);
                        // What an expansion reads from the file itself (an
                        // argument, verbatim text) is part of its call.
                        if !self.reading_command
                            && let Some(call) = self.out.graph.reader.and_then(|r| self.out.graph.vertex(r))
                            && call.span.file == t.span.file
                            && t.span.line > call.span.line
                        {
                            let at = call.span;
                            self.out.graph.note_extent(at, t.span.line);
                        }
                        self.last_file = Some(t.span.file);
                        // A command read from the file itself: the lists a cut left are read out.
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
                    // etex.ch § 362: `\everyeof` is read before the file ends, so a scan may
                    // find its delimiter there. Only on running out; `\endinput` skips it.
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
                    // tex.web §§ 336-339: the file ends only a scan in progress. A read
                    // outside one goes on in the file that opened this one, so `\usepackage`
                    // on the last line of an `\input` file still loads.
                    if !across_files && self.scanner != Scanner::Normal {
                        if self.file_ended_while_scanning(Some(mouth.file)) {
                            continue;
                        }
                        return None;
                    }
                }
            }
            // The end of a captured package's file is a checkpoint when the main
            // loop reads past it. A look-ahead past it (`\@ifnextchar` after a
            // `\RequirePackage` on the last line) is a command still running,
            // which a replay to that end would drop.
            self.end_input_frame();
        }
    }

    /// What the main loop's next read does before it takes a token from a list ([`Machine::take_token`]):
    /// the lists read out go and the calls they end are recorded, that read's step counted.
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

    /// Pops the frame whose input ran out, as a read past its end does.
    pub(super) fn end_input_frame(&mut self) {
        if self.package_capture.is_some() && self.reading_command {
            self.checkpoint_at_end();
        }
        let outer = std::mem::replace(&mut self.popping_in_read, true);
        self.pop_frame();
        self.popping_in_read = outer;
    }

    /// tex.web §§ 336-339 `check_outer_validity`: an `\outer` control sequence met while
    /// scanning a definition, use, conditional text or token list is forbidden there.
    /// The scan is abandoned with the token that would have ended it, and the control
    /// sequence is read again as a command. A space takes its place.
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

    /// [`Machine::outer_while_scanning`] where `token` is forbidden: rare, out of line.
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
        self.diagnose(Severity::Warning, "forbidden-outer", token.span, said);
        self.unread(token);
        self.unread(Token::new(recovery, token.span));
        Some(Token::new(Tok::Chr(' ', Catcode::Space), token.span))
    }

    /// tex.web §§ 336-339 `check_outer_validity`: a file ending mid-scan ends it.
    /// The definition or text gets its `}`, the skipped conditional its `\fi`, and a
    /// macro call is abandoned, as `\par` with `long_state = outer_call` abandons it.
    /// `true` where the file closed and the `}` was put back behind it (§ 362: the file
    /// closes, then the check inserts): an `\ifcat` in an `\xdef` body may take it as its
    /// operand, a `\detokenize` in an `\edef` takes it and the outer scan goes on. The main
    /// file's end ends the scan where it stands.
    pub(super) fn file_ended_while_scanning(&mut self, file: Option<FileId>) -> bool {
        let (what, recovery) = match self.scanner {
            Scanner::Normal => return false,
            Scanner::Skipping => ("conditional text", "\\fi"),
            Scanner::Defining => ("definition", "}"),
            Scanner::Matching(_) => ("use", "\\par"),
            Scanner::Absorbing => ("text", "}"),
        };
        // A macro call reports it at the call, named (tex.web § 338).
        if matches!(self.scanner, Scanner::Matching(_)) {
            self.runaway = Runaway::FileEnded;
            return false;
        }
        self.scratch.skip_ended = self.scanner == Scanner::Skipping;
        let span = file.map_or_else(|| self.position_span(), |f| Span::new(f, 0, 0));
        // A scan library code opened ran to the end of the document's file:
        // TeX stops with an error there (§ 338), a fault of library code.
        // Only the main file's end is the document's: past a chapter's TeX
        // goes on.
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
        self.diagnose(Severity::Warning, "file-ended", span, said);
        if recovery != "}" || file == Some(self.out.main_file) {
            return false;
        }
        self.end_input_frame();
        self.unread(Token::new(Tok::Chr('}', Catcode::End), span));
        true
    }

    /// tex.web § 336: a scan of skipped text cut short is "Incomplete" its conditional, named as
    /// `print_cmd_chr(if_test, cur_if)` names it, since the line the skip began on.
    fn incomplete_if(&self) -> Option<String> {
        const IFS: &str = "if ifcat ifnum ifdim ifodd ifvmode ifhmode ifmmode ifinner ifvoid ifhbox ifvbox ifx ifeof \
                           iftrue iffalse ifcase ifdefined ifcsname iffontchar ifincsname ifpdfprimitive ifpdfabsnum \
                           ifpdfabsdim";
        let (line, kind) = self.scratch.skipping.filter(|_| self.scanner == Scanner::Skipping)?;
        let name =
            kind.and_then(|k| IFS.split(' ').nth(usize::from(k.unsigned_abs()).checked_sub(1)?)).unwrap_or("if...");
        Some(format!("Incomplete \\{name}; all text was ignored after line {line}")) // not prose: TeX's own words, tex.web § 336
    }

    /// How many frames the input stack holds.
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
                // § 1025: the output routine's text is used up but its group is
                // still open (a cut dropped the closing brace). End the routine
                // with its text, before the caller continues.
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
                // counted in the file: a build file names its lines by their text
                self.out.lines += u64::from(mouth.tex_line());
                // tex.web § 362: the end of an `\input` file closes no group.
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
                // A file that ended without a `\Provides…` line is past: a later line names no load of it,
                // and a run that read the file stands as one that found none.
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

    /// TeX reports groups still open when a job ends (tex.web § 1335). satex checks at
    /// every file boundary: a file returning deeper than it began has lost a `}` or
    /// `\endgroup` to an approximation. Leaving the level open would make a later
    /// unrelated `}` undo definitions made since, so it is dropped without restoring.
    /// A file ending inside a conditional leaves it open: a later `\else` or `\fi` is its (§§ 362, 494, 510). Past an
    /// approximation since the test its `\fi` may be what was lost, so its levels go with the file.
    pub(super) fn balance_conditionals(&mut self, file: FileId, depth: usize) {
        if self.conds.len() <= depth {
            return;
        }
        let sure = |(level, c): (usize, &CondFrame)| !c.many && !self.skip_unsure(c.at, level);
        if file != self.out.main_file && self.conds.iter().enumerate().skip(depth).all(sure) {
            // No replay of the load opens a conditional.
            return self.spoil_recording("it ended inside a conditional");
        }
        let open = self.conds.len() - depth;
        let opened = self.conds[depth].at;
        self.drop_conditionals(depth);
        let name = self.out.short_name(file).to_string();
        let at = format!("{}:{}", self.out.short_name(opened.file), opened.line);
        self.diagnose(
            Severity::Unsupported,
            "unbalanced-conditional",
            Span::new(file, 0, 0),
            format!("end of {name} occurred inside {open} unfinished conditional(s), the outermost begun at {at}"),
        );
    }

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
        // Assumption: a finished package closes the groups it opened. The main file's end is the
        // job's, which nothing reads past: there the open groups are a fact, no assumption.
        let severity = if file == self.out.main_file { Severity::Info } else { Severity::Assumption };
        self.diagnose(
            severity,
            "unbalanced-file",
            Span::new(file, 0, 0),
            format!("end of {name} occurred inside a group at level {open}. Opened by {}", where_from.join(", ")),
        );
    }

    /// tex.web § 325: before anything is pushed back into the input, used-up
    /// token lists are popped, so a macro whose expansion is over no longer
    /// counts as expanding. A loop that re-expands its result with
    /// `\expandafter` therefore does not nest.
    pub(super) fn end_used_up_lists(&mut self) {
        // A pseudo file stays until a read reaches its end (tex.web § 362).
        // The open output routine's text stays too: its `}` may be the token
        // put back, which closes the group from there (§ 1100).
        // An emptied put-back frame goes too (§ 325): a call pushed on it
        // would share it with its caller, who then reads what the call puts back.
        while self.input.last().is_some_and(|f| self.used_up(f)) {
            self.pop_frame();
        }
    }

    /// Whether [`Machine::end_used_up_lists`] pops `frame`.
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

    /// `\noexpand`'s put-back (tex.web § 369): `token` goes back behind the
    /// `dont_expand` marker, so its next read acts as `\relax` (§ 358). A
    /// lookahead that TeX does not make uses it to leave a marked token as it was.
    pub fn unread_noexpanded(&mut self, token: Token) {
        self.unread(token);
        self.unread(Token::new(Tok::Cs(self.dont_expand), token.span));
    }

    /// [`Machine::unread`] of a token read only to be handed to what reads it next, where TeX
    /// reads it once: its read is taken back, so the read that follows is its one step.
    pub(crate) fn unread_uncounted(&mut self, token: Token) {
        self.unread(token);
        self.uncounted.push(token);
    }

    /// Whether the read about to be made takes a token [`Machine::unread_uncounted`] gave back:
    /// it is then no step. Any other read forgets them: what took them read none again.
    #[inline]
    pub(super) fn reread_now(&mut self) -> bool {
        // Asked on every list read: mostly nothing was given back uncounted.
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

    /// `back_input` (tex.web § 325). A token read from behind `\noexpand`'s
    /// marker goes back without the marker, since the read consumed it. So
    /// `\count1=1\noexpand\x` expands `\x` afterwards.
    pub fn unread(&mut self, token: Token) {
        if self.read_noexpanded(token) {
            self.noexpanded = None;
        }
        if self.last_file == Some(token.span.file) {
            self.note_given_back(token.span);
        }
        self.put_back(std::slice::from_ref(&token));
        // § 325: `back_input` ends the used-up lists before it uncounts the brace, so a cell's `u`
        // part ending there sets the cell's count (§ 324) with the brace still read.
        self.count_brace(&token, -1);
    }

    /// [`Machine::end_used_up_lists`], then [`Machine::push_returned`], held. The put-back frame a
    /// token was just read from takes them again where nothing below it is used up: what
    /// popping and pushing it would leave.
    fn put_back(&mut self, tokens: &[Token]) {
        let n = self.input.len();
        if matches!(self.input.last(), Some(Frame::Returned(back)) if back.is_empty())
            && n > 1
            && !self.used_up(&self.input[n - 2])
            && let Some(Frame::Returned(back)) = self.input.last_mut()
        {
            back.extend(tokens.iter().rev().copied());
            self.held_tokens += tokens.len();
            return;
        }
        self.end_used_up_lists();
        self.held_tokens += tokens.len();
        self.push_returned(tokens);
    }

    /// Puts `tokens` back in reverse, into the top frame if it holds
    /// put-back tokens, else into a new one, reusing the last such frame
    /// read out: a lookahead's put-back is one token most of the time.
    pub(super) fn push_returned(&mut self, tokens: &[Token]) {
        // Only a frame that takes them is unshared.
        if matches!(self.input.last(), Some(Frame::Returned(_)))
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

    /// Records where a put-back token came from, one entry per position. Text a
    /// primitive produces has its operand's span (tex.web § 465, `\string`), so
    /// `\string` puts back a whole name at one span. Counting each token would
    /// push out the positions of real peeks.
    pub(super) fn note_given_back(&mut self, span: Span) {
        if self.recent_file_spans.contains(&span) {
            return;
        }
        // A file waiting below keeps its peeks: the window is each file's own.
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
        // Put back by a keyword scan (tex.web § 407): still counts as the file's.
        let last_file = self.last_file;
        for t in tokens.iter().filter(|t| last_file == Some(t.span.file)) {
            self.note_given_back(t.span);
        }
        self.put_back(tokens);
        for t in tokens {
            self.count_brace(t, -1); // after the lists end, as in [`Machine::unread`]
        }
    }

    /// The text a primitive made, before what is read next (tex.web § 470, `ins_list`). A long one is a list of its own:
    /// tokens put back are copied with every state kept, which a list read from its start is not.
    pub(crate) fn insert_made(&mut self, tokens: &[Token]) {
        const LONG: usize = 256;
        if tokens.len() < LONG { self.unread_all(tokens) } else { self.push_tokens(tokens.into()) }
    }

    /// The position of the file or `\scantokens` text the next read takes from, when no token
    /// list is left above it, with `at` tokens of the scan read.
    pub(crate) fn source_mark(&self, at: usize) -> Option<SourceMark> {
        let level = self.input.iter().rposition(|f| !read_out(f))?;
        let (mouth, eof_seen) = match &self.input[level] {
            Frame::File { mouth, eof_seen, .. } => (mouth.clone(), *eof_seen),
            Frame::Pseudo { mouth, pos: 0, .. } => (mouth.clone(), false),
            _ => return None,
        };
        Some(SourceMark { at, level, mouth, eof_seen, progress: self.source_progress, lines: self.lines_read })
    }

    /// Puts back what an abandoned scan read from `out[k]` on. File text read
    /// since `mark` is reread from the file instead, so the path ends up where
    /// a path that never read it would be.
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
                    // Its reads are no progress of a file's. `\everyeof` text is not the mouth's.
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

    /// Runs `f` on text already read, its braces counted where it stood: read again as inside
    /// its braces, no `&` in it ends a cell, and `align_state` stays (tex.web §§ 342, 357).
    pub(crate) fn reread_braced<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let braces = self.align_state;
        self.align_state += 1;
        let out = f(self);
        self.align_state = braces;
        out
    }

    /// tex.web §§ 325, 347, 357: reading an explicit brace adds `by` to
    /// `align_state`, putting one back adds `-by`.
    pub(crate) fn count_brace(&mut self, token: &Token, by: i64) {
        match token.tok {
            Tok::Chr(_, Catcode::Begin) => self.align_state += by,
            Tok::Chr(_, Catcode::End) => self.align_state -= by,
            _ => {}
        }
    }

    /// The next token, left where it is. A look, not a read of TeX's: it takes no step, so
    /// tokens put back in front of it later do not make its read count twice.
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
        // one read without a step already stays so
        if again {
            self.unread_uncounted(t)
        } else {
            self.unread(t)
        }
        Some(t)
    }

    /// The token [`Machine::unread_uncounted`] left on top, looked at in place: what reading it
    /// and putting it back would leave (a reread, its file span moved last), without the frame work.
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

    /// The character on top of a put-back frame, where reading it would be a plain list read and
    /// putting it back would leave the frame as it stands.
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

    /// What reading [`Machine::given_char`] `t` and putting it back leave, the frame as it
    /// stands: a read counted as TeX's where `counted`, else a look as [`Machine::peek`]'s.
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

    /// Pushes a token list TeX inserts on its own, such as `\everypar`
    /// (tex.web § 323 `begin_token_list`). What it expands is attributed to
    /// the list, not to the macro whose text triggered it.
    pub(crate) fn push_inserted(&mut self, sym: Sym, toks: Rc<[Token]>, span: Span) {
        let node = self.force_reference(sym, span);
        // The list is read here, so this place depends on the call that set
        // it, however often the name is rewritten.
        for def in self.env.link_defs(sym) {
            self.out.graph.add_raw_edge(node, def.site, EdgeKind::READS);
            if let Some(maker) = def.by() {
                self.out.graph.add_raw_edge(node, maker, EdgeKind::SIDE_EFFECT_ON_CALL);
            }
        }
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

    /// [`Machine::push_tokens`] for an expansion made of several lists, in
    /// reading order. Either all are pushed (and held as one) or none.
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
        // A pseudo file reads its first line right away, so a pending
        // `\endinput` removes that line and the pseudo file is empty (etex.ch § 362).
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
        // A `{` read from a file stands for itself. Any other opener may be a macro's.
        let site = if self.last_file == Some(span.file) { span } else { self.stood_at(span) };
        self.env.push_group_at(kind, span, site);
    }

    /// tex.web § 274 `new_save_level`: one group more than the engine has levels for is fatal. The outermost level is 1.
    #[cold]
    fn group_overflow(&mut self, span: Span) {
        let wide = self.out.plugins.engine.has_unicode_math();
        let most = if wide { crate::engine::exec::GROUP_LEVELS_WIDE } else { crate::engine::exec::GROUP_LEVELS };
        if self.env.depth() + 1 != most || self.halted {
            return;
        }
        let msg = format!("TeX capacity exceeded, sorry [grouping levels={most}]");
        if self.surely_run() && !self.env.many_groups() {
            let msg = format!("{msg}: TeX stops here, and so does satex");
            self.diagnose(Severity::Warning, "capacity-exceeded", span, msg);
            self.halted = true;
        } else {
            self.possible_tex_error(&msg, span);
        }
    }

    /// A closer meets a group that stands for any number of groups: a path
    /// where one of them closes, and one where there are none. Where no
    /// more paths may part, the group below joins it, so one path covers
    /// both.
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
        // The group below joins it, when of its kind: one path covers both.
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
                Severity::Assumption,
                "unbalanced-path",
                token.span,
                "a closer met any number of open groups and no more paths could part. One of them is assumed to close"
                    .into(),
            );
        }
        let typed = crate::engine::env::typed!(self, syms);
        self.env.unfold(true, &mut self.catcodes, &typed);
        self.mint();
    }

    /// After a cut, the `\begingroup`s its text opened wait for closers that went
    /// with it. A `}` that meets them above a `{` group closes them as the cut would
    /// ([`Machine::close_since`]). Whether there were any.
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
        self.diagnose(
            Severity::Assumption,
            "unbalanced-path",
            span,
            "a `}` after a cut met groups the cut text opened. They are assumed closed, as their closers went with the text".into(),
        );
        true
    }

    /// `}`, `\endgroup` or a closing `$`. Each ends only the kind of group its opener
    /// made (tex.web § 269). A closer with no group to end, or one that would
    /// close a group opened outside the analyzed region, is ignored: nothing to restore.
    pub fn close_group(&mut self, closer: GroupKind, token: Token) {
        let span = token.span;
        if self.env.top_many() {
            self.unfold_group(token);
        }
        let Some(kind) = self.env.group_kind() else {
            // tex.web § 1068: a `}` at the bottom level is deleted.
            if closer == GroupKind::Simple {
                self.diagnose(Severity::Warning, "too-many-braces", span, "`}` closes no group".into());
            }
            // § 1066 `off_save`: so is an `\endgroup`, "Extra \endgroup". After
            // a cut the group it closes may have opened in the text cut.
            if closer == GroupKind::SemiSimple && !self.after_cut() && !self.approximated {
                self.diagnose(Severity::Warning, "mismatched-group", span, "Extra \\endgroup".into());
            }
            return;
        };
        if !closer.closes(kind) {
            if closer == GroupKind::Simple {
                if self.after_cut() && self.close_cut_groups(span) {
                    return self.close_group(closer, token);
                }
                // tex.web § 1069: a `}` that meets `\begingroup` or `$` is deleted.
                let msg = format!("extra }}, or forgotten {}", name_of(kind));
                self.diagnose(Severity::Warning, "mismatched-group", span, msg);
                self.align_state += 1;
                return;
            }
            // tex.web § 1064 `off_save`: the closer the open group waits for is
            // inserted before this one, which is read again.
            // `\right` comes with a delimiter, the empty one
            let empty = if kind == GroupKind::MathLeft { "." } else { "" };
            let msg = format!("missing {}{empty} inserted before {}", name_of(kind), name_of(closer));
            self.diagnose(Severity::Warning, "mismatched-group", span, msg);
            self.unread(token);
            // The `}` put in is read, so a cell's `&` or `\cr` counts it (§ 1127 then puts a `{` before that).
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
        // tex.web § 800 `fin_align`: the entry group goes first.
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
        // tex.web §§ 1100, 1133: a box's paragraph ends before `unsave`,
        // so it is broken with the box's own `\hsize`.
        if nest.is_some_and(|n| n.level) && self.mode.meets(crate::engine::mode::Modes::HORIZONTAL) {
            self.end_graf();
        }
        let capped = nest.is_some_and(|n| n.level) && self.natural.is_none_or(|n| n.capped);
        self.scratch.max_depth = capped.then(|| self.dimen_parameter("boxmaxdepth"));
        let level = self.env.group_level();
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

    /// tex.web § 281 `unsave`: the innermost group's assignments undone, with the letters and box
    /// texts it changed. Its `\aftergroup` tokens.
    pub(crate) fn unsave(&mut self) -> Option<Vec<Token>> {
        // Only a group that changed a letter itself restores one (its depth or deeper). Compared
        // whole first: a group end rarely restores a category.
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
            // Changes further out may still wait: their groups compare again.
            self.letters_depth = Some(depth - 1).filter(|&d| d > 0);
        }
        popped
    }

    /// The next token if it is a math shift character, explicit or implicit.
    /// tex.web § 1138 reads the token after the first `$` and starts display math
    /// when it is another; § 1197 asks for the second `$` again at the end, so
    /// `$$ … $$` is one group, not two.
    pub(crate) fn take_math_shift(&mut self) -> bool {
        let Some(token) = self.next_token() else { return false };
        if self.category_of(token) == Some(Catcode::Math) {
            return true;
        }
        self.unread(token);
        false
    }

    /// The category a token acts with. A control sequence `\let` to a character
    /// carries that character's category and behaves exactly like it (tex.web § 1063;
    /// The TeXbook ch. 24: `\bgroup` is an implicit `{`).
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
