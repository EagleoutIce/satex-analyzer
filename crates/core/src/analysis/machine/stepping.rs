//! One step: characters, budget, faults, guard lines, resync.

use super::*;
use crate::analysis::facts::Code;

const WAITING_PER_STEP: usize = 16;

pub(super) const LINE_HALVINGS: u32 = 5;

impl<'a> Machine<'a> {
    pub(super) fn step_once(&mut self, read: Option<Token>) -> bool {
        if let Some((code, at)) = self.scratch.repeat_cut.take() {
            self.abandon_repeat(code, at);
        }
        if self.over_budget() {
            return false;
        }
        let command = std::mem::take(&mut self.command_level);
        if command && (self.package_capture.is_some() || !self.suspended.is_empty()) {
            self.unpeek_line();
        }
        if command && self.package_capture.is_some() {
            self.maybe_checkpoint();
        } else if command && !self.suspended.is_empty() {
            self.maybe_resume();
        }
        self.reading_command = command;
        let token = match read {
            Some(t) => self.read_again(t, true),
            None => self.read(true),
        };
        self.reading_command = false;
        let Some(token) = token else { return false };
        if command && self.run_directives(token) {
            return true;
        }
        self.heat_step(token.span);
        if self.probe_reached(token) {
            return false;
        }
        if self.inter_char(token) {
            return true;
        }
        // tex.web § 358.
        if self.read_noexpanded(token)
            && let Some(sym) = token.cs().or_else(|| self.active_cs(token))
            && self.relax_when_noexpanded(&self.env.meaning_to_move(sym))
        {
            return true;
        }
        if command && !self.call_recs.is_empty() && calls::is_text(&token) {
            self.end_calls_at_text(token);
        }
        if command {
            self.leave_reader(token.span);
        }
        if self.last_file == Some(token.span.file) && token.cs().is_none() && self.own_file(token.span.file) {
            self.typed_at = Some(token.span);
        }
        if !self.lent.is_empty() && token.cs().is_none() && self.last_file != Some(token.span.file) {
            let text = matches!(token.tok, Tok::Chr(_, Catcode::Letter | Catcode::Other));
            self.note_run_text(token.span, text);
        }
        let awaited = self.math_operand.is_some();
        if awaited && self.math_operand(token) {
            return true;
        }
        let math = self.mode.meets(crate::engine::mode::Modes::ANY_MATH);
        let script = match self.category_of(token) {
            Some(c @ (Catcode::Sup | Catcode::Sub)) if math => Some(c == Catcode::Sup),
            _ => None,
        };
        let mut double = false;
        if let Some(sup) = script {
            let text = if sup { "Double superscript" } else { "Double subscript" };
            let sure = self.mode.within(crate::engine::mode::Modes::ANY_MATH);
            match self.tail_scripted(sup) {
                Some(true) if sure => {
                    double = true;
                    self.diagnose(Code::DoubleScript, token.span, text.into());
                }
                Some(false) => {}
                _ => self.possible_tex_error(text, token.span),
            }
        } else if math && (!awaited || self.math_operand.is_some()) {
            self.tail_moves(token);
        }
        if math && self.natural.is_some() {
            let plain = match token.cs().or_else(|| self.active_cs(token)) {
                _ if self.category_of(token) == Some(Catcode::Param) => true,
                _ if self.category_of(token) == Some(Catcode::Tab) => !self.env.in_alignment(),
                Some(sym) => self.adds_no_atom(sym),
                None => matches!(
                    self.category_of(token),
                    Some(
                        Catcode::Letter
                            | Catcode::Other
                            | Catcode::Space
                            | Catcode::Math
                            | Catcode::Begin
                            | Catcode::End
                    )
                ),
            };
            // tex.web §§ 404, 1151.
            let not_one = self.natural.is_some_and(|n| n.script.is_some() || n.accent.is_some())
                && match token.tok {
                    Tok::Cs(sym) if self.category_of(token) != Some(Catcode::Begin) => {
                        !self.expandable(sym)
                            && !self.env.meaning(sym).is_relax()
                            && !self.script_transparent(sym)
                            && !self.names_math_char(sym)
                    }
                    _ => !matches!(
                        self.category_of(token),
                        Some(Catcode::Letter | Catcode::Other | Catcode::Space | Catcode::Begin)
                    ),
                };
            match script {
                Some(sup) => self.math_script(sup, double),
                None if !plain || not_one => *self.natural = None,
                None => {}
            }
        }
        if let Some(sup) = script {
            self.note_script(sup);
            self.await_math_operand(token.span);
        }
        match token.tok {
            Tok::Cs(sym) => {
                // A built name splits by meaning within this step, since paths given back would
                // join again at once.
                if command && self.characters_in_a_paragraph(token) {
                    let texts = self.one_of_members(token).unwrap_or_default();
                    // Unknown horizontal material that keeps the mode (tex.web § 1090). As typed
                    // text it may end the paragraph, and the next letter parts the paths by mode.
                    let one = |t: &Rc<[Token]>, cat: &[Catcode]| matches!(&t[..], [x] if matches!(x.tok, Tok::Chr(_, c) if cat.contains(&c)));
                    if texts.iter().all(|t| one(t, &[Catcode::Letter, Catcode::Other])) {
                        let tok = match texts.iter().all(|t| one(t, &[Catcode::Letter])) {
                            true => Tok::Chr(crate::engine::tex::UNKNOWN_LETTER, Catcode::Letter),
                            false => Tok::Chr(crate::engine::tex::UNKNOWN_OTHER, Catcode::Other),
                        };
                        self.unread(Token::new(tok, token.span));
                        return true;
                    }
                    let refs: Vec<&[Token]> = texts.iter().map(|t| &t[..]).collect();
                    let typed = self.unknown_text(Unk::Of(&refs), token.span);
                    self.unread(typed);
                    return true;
                }
                let unknown = command && self.env.peek(sym.0).is_some_and(|b| matches!(b.meaning, Meaning::Unknown));
                if command && !(unknown && self.split_family(sym, token.span)) && self.split_one_of(token) {
                    return true;
                }
                if unknown {
                    self.split_meaning(sym, token.span);
                }
                self.command_level = command
                    && matches!(
                        self.env.peek(sym.0).and_then(|b| b.meaning.prim()),
                        Some(Primitive::If(_) | Primitive::SkipCrossing { .. })
                    );
                self.head_call = command;
                self.do_control_sequence(sym, token.span);
                self.command_level = false;
            }
            // tex.web § 344.
            Tok::Chr(c, Catcode::Active) => {
                let sym = self.active_sym(c);
                if command {
                    self.split_meaning(sym, token.span);
                }
                self.head_call = command;
                self.do_control_sequence(sym, token.span);
            }
            _ => self.do_character(token),
        }
        true
    }

    pub(crate) fn leave_reader(&mut self, at: Span) {
        if self.last_file == Some(at.file)
            && (self.within.is_empty()
                || self.own_file(at.file)
                    && !self.out.files.get(usize::from(at.file)).is_some_and(|f| f.kind.is_package()))
        {
            self.out.graph.set_reader(None);
        }
    }

    pub(super) fn do_character(&mut self, token: Token) {
        if self.category_of(token) != Some(Catcode::Space) {
            self.drop_prefixes(None, token.span);
        }
        match self.category_of(token) {
            Some(Catcode::Begin) => {
                self.end_word();
                crate::analysis::observe::word_break(self);
                // tex.web § 785.
                self.align_cell(false);
                self.open_group(GroupKind::Simple, token.span);
                self.record(Step::OpenGroup, Sym(0), token.span);
                self.simple_group_opened();
            }
            Some(Catcode::End) => {
                self.end_word();
                // A plain group in text sets nothing between its neighbours (`12{,}5`), unlike a
                // list's or math group's end.
                let plain = self.env.group_kind() == Some(GroupKind::Simple)
                    && self.env.nest().is_none()
                    && !self.mode.meets(crate::engine::mode::Modes::ANY_MATH);
                match plain {
                    true => crate::analysis::observe::word_break(self),
                    false => crate::analysis::observe::text_break(self),
                }
                self.close_group(GroupKind::Simple, token);
                self.record(Step::CloseGroup, Sym(0), token.span);
            }
            Some(Catcode::Math) => {
                crate::analysis::observe::text_break(self);
                self.align_cell(false);
                self.math_shift_token(token)
            }
            Some(Catcode::Tab) if !self.mode.is_empty() && !self.env.in_alignment() => {
                self.diagnose(Code::MisplacedTab, token.span, "an `&` stands where no alignment is open".into());
            }
            Some(Catcode::Tab) => {
                if !self.template_cell_end(token, false) {
                    self.end_word();
                    self.next_entry(token.span);
                    self.align_cell(true);
                    self.template_next_cell(false, token.span);
                }
            }
            Some(Catcode::Sup | Catcode::Sub) if self.insert_dollar(token, None) => {}
            Some(Catcode::Param) if !self.mode.is_empty() => {
                crate::analysis::observe::text_break(self);
                self.end_word();
                let modes = self.mode.names();
                let mode = if modes.len() == 1 { modes[0] } else { "this" };
                let msg = format!("You can't use `macro parameter character #' in {mode} mode");
                self.diagnose(Code::MacroParameterCharacter, token.span, msg);
            }
            Some(Catcode::Space) if self.between_rows() => {}
            // tex.web § 1043.
            Some(Catcode::Space) => {
                if !self.mode.within(crate::engine::mode::Modes::ANY_VERTICAL) {
                    let held = self.packages.is_empty() && self.held_by_capital();
                    self.note_text(' ', token.span);
                    let text = &mut *self.out.facts.text;
                    let at = (text.at.len() as u32).saturating_sub(1);
                    if held && text.chars.ends_with(' ') && text.held.last() != Some(&at) {
                        text.held.push(at);
                    }
                }
                let glue = self.mode.meets(crate::engine::mode::Modes::ANY_HORIZONTAL).then(|| self.space_glue(false));
                if self.packages.is_empty() {
                    let void = glue.is_some_and(|(_, spec)| spec == Some(crate::engine::value::Glue::default()));
                    let modes = self.out.facts.spaces.get_or_insert_with(&token.span, Default::default);
                    if !void {
                        *modes = modes.union(self.mode);
                    }
                }
                if let Some((width, spec)) = glue {
                    self.append_item(crate::engine::mode::Item::glue(width, spec));
                    if self.packages.is_empty() {
                        self.open_spaces.push(token.span);
                    }
                }
            }
            // ptex-base.ch, `main_loop_j`.
            Some(cat) if cat.is_kanji() => {
                if !self.horizontal_material(token) {
                    match self.typeset_code(token).and_then(char::from_u32) {
                        Some(c) => {
                            self.note_token(c.into(), token);
                            self.append_kanji(c);
                        }
                        None => self.append_item(crate::engine::mode::Item::Unknown),
                    }
                }
            }
            Some(Catcode::Letter | Catcode::Other) => {
                // tex.web § 1151: the active math code.
                let c = self.typeset_code(token).and_then(char::from_u32);
                let engine = self.out.plugins.engine;
                if self.mode.within(crate::engine::mode::Modes::ANY_MATH)
                    && let Some(c) = c
                    && self
                        .char_code_known(crate::engine::builtins::CodeTable::Math, c)
                        .is_some_and(|code| crate::engine::builtins::math_code_is_active(code, engine))
                {
                    self.unread(Token::new(Tok::Chr(c, Catcode::Active), token.span));
                } else if !self.horizontal_material(token) {
                    if let Some(c) = self.typeset_code(token) {
                        self.note_token(c, token);
                    }
                    match (self.digit_chars(token), self.typeset_code(token)) {
                        (Some((c, count)), _) => self.append_chars(c, count),
                        (_, Some(c)) => self.append_char(c),
                        _ => self.append_item(crate::engine::mode::Item::Unknown),
                    }
                }
            }
            None if token.cs().is_some_and(|sym| matches!(self.env.meaning(sym), Meaning::Unknown)) => {
                let digits = self.digit_chars(token);
                // What it sets is unknown, so it is a hole in the text, never no text.
                self.note_token(digits.map_or(u32::from(crate::engine::tex::UNKNOWN_ANY), |d| d.0), token);
                if self.mode.within(crate::engine::mode::Modes::ANY_HORIZONTAL)
                    && let Some((c, count)) = digits
                {
                    return self.append_chars(c, count);
                }
                // Characters put no penalty on a list (tex.web § 1090), but a math shift among them
                // may set a display (§ 1145).
                let breaks = match self.typed_text_of(token) {
                    Some((class, _)) if !class.meets(TextClass::CS) => {
                        class.meets(TextClass::OTHER) && self.display_may_force()
                    }
                    _ => true,
                };
                self.widen_mode(breaks);
            }
            _ => {
                crate::analysis::observe::text_break(self);
                self.end_word()
            }
        }
    }

    fn note_token(&mut self, c: u32, token: Token) {
        let at = self.out.facts.text.at.len() as u32;
        self.note_char(c, token.span);
        let num = token.cs().and_then(|s| self.typed_digits_of(s)).filter(|n| n.lo < n.hi);
        let text = &mut *self.out.facts.text;
        if let Some(num) = num.filter(|_| text.at.len() as u32 > at) {
            text.numbers.push((at, num));
        }
    }

    fn digit_chars(&self, token: Token) -> Option<(u32, (u32, u32))> {
        let (TextClass::DIGIT, true) = self.typed_text_of(token)? else { return None };
        if crate::engine::scan::slice_of(self.name(token.cs()?)).is_some() {
            return None;
        }
        let many = self.text_len(token)?;
        let digits = |n: i64| n.unsigned_abs().checked_ilog10().unwrap_or(0) + 1;
        let (c, few) = match self.typed_digits_of(token.cs()?) {
            Some(n) if n.hi < 0 => (crate::engine::tex::UNKNOWN_CHAR, digits(n.hi) + 1),
            Some(n) if n.lo < 0 => (crate::engine::tex::UNKNOWN_CHAR, 1),
            Some(n) => (crate::engine::tex::UNKNOWN_DIGIT, digits(n.lo)),
            None => (crate::engine::tex::UNKNOWN_DIGIT, 1),
        };
        Some((u32::from(c), (few.min(many), many)))
    }

    pub(crate) fn typeset_code(&self, token: Token) -> Option<u32> {
        match token.tok {
            Tok::Chr(c, _) => Some(u32::from(c)),
            Tok::Cs(sym) => match self.env.meaning(sym) {
                Meaning::Char(c, _) => Some(u32::from(c)),
                _ => None,
            },
            _ => None,
        }
    }

    /// Past `degrade_at_percent` of the budget, limits that only cost time are halved in stages.
    /// This stays sound: a lower limit only joins, widens or cuts sooner.
    pub(super) fn degrade(&mut self, key: &'static str, used: u64) {
        let start = u64::from(self.limits.degrade_at_percent);
        if start >= 100 || used < start {
            return;
        }
        const STAGES: u64 = 3;
        let stage = (1 + (used - start) * STAGES / (100 - start)).min(STAGES) as u8;
        if stage <= self.pressure {
            return;
        }
        self.pressure = stage;
        let base = &self.cfg.limits;
        let half = |n: u16| (n >> stage).max(1);
        macro_rules! shrink {
            ($n:expr, $s:expr) => {
                match $n {
                    0 => 0,
                    n => (n >> $s).max(1),
                }
            };
        }
        let limits = &mut self.limits;
        limits.paths = half(base.paths);
        limits.alike = half(base.alike);
        limits.heads_apart = half(base.heads_apart);
        limits.choices = half(base.choices);
        limits.meaning_splits = base.meaning_splits >> stage;
        limits.widen_after = half(base.widen_after);
        limits.recursion_depth = half(base.recursion_depth);
        limits.call_summary_after = shrink!(base.call_summary_after, stage);
        limits.meaning_set = half(base.meaning_set);
        limits.value_set = half(base.value_set);
        limits.interval_set = half(base.interval_set);
        limits.join_arms = half(base.join_arms);
        limits.site_forks = shrink!(base.site_forks, 2 * stage);
        limits.line_steps = shrink!(base.line_steps, 2 * stage);
        limits.text_line_steps = shrink!(base.text_line_steps, 2 * stage);
        self.env.sets = set_limits(limits);
        // Reported at the end, so a replayed command's rollback does not remove it.
        if self.degraded_at.is_none() {
            self.degraded_at = Some((key, self.position_span()));
        }
    }

    /// Every loop iteration that reads no token must charge here, so the line guard bounds it.
    pub(in crate::analysis) fn charge(&mut self, mark: &mut u64) {
        let reread = std::mem::take(&mut self.reread);
        // Walked work is kept apart from steps, which count the tokens TeX reads, whichever tier
        // read them.
        if self.out.steps == *mark && !reread {
            self.walked += self.walk_per_step();
        }
        *mark = self.out.steps;
        self.walked += self.env.walked.take();
        if self.out.steps.wrapping_sub(self.checked_at) >= CHECK_INTERVAL
            || self.walked >= CHECK_INTERVAL.saturating_mul(self.walk_per_step())
            || self.out.steps >= self.cfg.limits.steps
            || crate::analysis::budget::over()
        {
            self.checked_at = self.out.steps;
            self.check_budget();
        }
    }

    /// A replayed load is never checked, so the count restarts after any load or line cuts would
    /// depend on the cache.
    pub(super) fn settle_guard(&mut self) {
        (self.guard.step, self.checked_at, self.walked) = (self.out.steps, self.out.steps, 0);
        self.env.walked.take();
    }

    pub(super) fn walk_per_step(&self) -> u64 {
        self.limits.walk_per_step.max(1)
    }

    pub(crate) fn over_budget(&mut self) -> bool {
        if self.halted {
            return true;
        }
        if self.out.steps < self.cfg.limits.steps && self.out.steps.wrapping_sub(self.checked_at) < CHECK_INTERVAL {
            return false;
        }
        self.checked_at = self.out.steps;
        self.check_budget()
    }

    pub(super) fn stop_run(&mut self) {
        (self.halted, self.out.exhausted) = (true, true);
    }

    pub(crate) fn check_budget(&mut self) -> bool {
        if self.halted {
            return true;
        }
        if crate::analysis::probe::preempted() || crate::analysis::probe::run_cancelled() {
            self.stop_run();
            return true;
        }
        if self.building_kernel && self.out.exhausted {
            self.halted = true;
            return true;
        }
        if self.guard_line() {
            return true;
        }
        // Seconds and memory differ between runs, so they may stop a run but not steer it.
        if self.budget.is_none() {
            let used = u128::from(self.out.steps) * 100 / u128::from(self.cfg.limits.steps.max(1));
            self.degrade("steps", used.min(100) as u64);
        }
        let limits = &self.cfg.limits;
        let size = [
            (self.input.len() >= limits.expansion_stack, "expansion_stack"),
            (self.held_tokens >= limits.held_tokens, "held_tokens"),
            (self.env.journal_len() >= limits.save_stack, "save_stack"),
        ]
        .into_iter()
        .find_map(|(over, key)| over.then_some(key));
        if let Some(key) = size {
            self.cut_region(key);
        }
        if self.out.graph.full() && !self.graph_full_noted {
            self.graph_full_noted = true;
            let at = self.input.iter().rev().find_map(|f| match f {
                Frame::File { mouth, .. } => Some(mouth.here()),
                _ => None,
            });
            self.limit_reached("vertices", at.unwrap_or_default());
        }
        crate::util::beat();
        if BUGS.get() > 0 && !self.reading_format() && self.out.steps >= RUN_CUT_AFTER.get() {
            BUGS.set(BUGS.get() - 1);
            panic!("planted by a test");
        }
        let facts = &self.out.facts;
        let used = facts.defs.len() + facts.expansions.len() + facts.occurrences.len();
        let max_steps = self.budget.unwrap_or(self.cfg.limits.steps).min(self.probe_cap);
        let (reason, key) = if self.out.steps >= max_steps {
            ("token budget", if self.budget.is_some() { "format_steps" } else { "steps" })
        } else if used >= self.cfg.limits.facts {
            ("fact budget", "facts")
        } else if self.cfg.limits.seconds > 0
            && (self.clocked().as_secs() >= self.cfg.limits.seconds
                || CUT_NOW.get() && !self.reading_format() && self.out.steps >= RUN_CUT_AFTER.get())
        {
            ("time limit", "seconds")
        } else if self.cfg.limits.memory.as_u64() > 0
            && crate::analysis::budget::charged() as u64 >= self.cfg.limits.memory.as_u64()
            && !self.let_go()
        {
            ("memory limit", "memory")
        } else {
            return false;
        };
        self.stop_run();
        let at = self.position_span();
        self.diagnose(
            Code::BudgetExhausted,
            at,
            format!("analysis stopped here: {reason} (limits.{key}) exceeded, nothing after it is checked"),
        );
        self.limit_reached(key, at);
        true
    }

    /// The closers of the dropped lists go too, or the file's next `}` or `\fi` would close one of
    /// their levels (tex.web § 336). `own` stops at the first list with document text, `called` at
    /// a caller entered before the document's text was last read.
    pub(super) fn give_up_lists(&mut self, own: bool, called: bool, whole: bool) -> (usize, usize) {
        let (mut at, mut dropped) = (None, std::mem::take(&mut self.scratch.cut_calls));
        // The list the cut command reads from always goes, and all a cut scan read from, or its
        // rest runs as text TeX never makes.
        let scan = self.guard_seen.scan.map_or(usize::MAX, |(from, _)| from);
        let mut reading = true;
        loop {
            let pending = match self.input.last() {
                Some(Frame::Pseudo { .. }) if !own => Vec::new(),
                last => match last.and_then(list_files) {
                    Some(files) => files,
                    None => break,
                },
            };
            let mine = pending.iter().filter(|&&f| self.own_file(f)).count();
            if own && mine > 0 {
                break;
            }
            // Only a line-budget cut (`whole`) gives up the whole command. Others leave the command
            // around the expansion to run its closers.
            let entered = matches!(self.input.last(), Some(Frame::Tokens { at, .. }) if at.2 < self.doc_mark);
            let holds = !whole && mine > 0 && mine < pending.len();
            if called && !reading && self.input.len() <= scan && (entered || holds) {
                break;
            }
            reading &= self.input.last().is_some_and(read_out);
            // tex.web § 1100.
            let output = matches!(self.input.last(), Some(Frame::Tokens { expanding: Some(s), upper: false, .. }) if *s == self.output_sym)
                && self.output_active();
            at = explore::lower(at, self.input.last());
            self.drop_list(&mut dropped);
            if output {
                break;
            }
        }
        self.mark_cut_scans();
        let Some(at) = at else {
            self.widen_since(self.doc_mark);
            self.may_run_dropped(&dropped, 0, &[], self.position_span());
            return (0, 0);
        };
        let closed = self.close_since(at, called);
        self.widen_since(at.2);
        self.may_run_dropped(&dropped, closed.0, &[], self.position_span());
        closed
    }

    /// As their closers would (tex.web §§ 281-283, 496).
    pub(crate) fn close_since(&mut self, at: (usize, u64, u64), keep_many: bool) -> (usize, usize) {
        self.looked.set(None);
        let conds = self.conds.len().saturating_sub(at.0);
        for _ in 0..conds {
            self.pop_conditional();
        }
        let span = self.position_span();
        let mut groups = 0;
        loop {
            let nest = self.env.nest();
            let syms = self.typed_syms();
            let typed = crate::engine::env::typed!(self, syms);
            let closed = self.env.close_since(at.1, at.2, keep_many, &mut self.catcodes, &typed);
            self.mint();
            if !closed {
                break;
            }
            self.group_dropped(nest, span);
            groups += 1;
        }
        (groups, conds)
    }

    /// tex.web §§ 1085, 1100.
    pub(crate) fn group_dropped(&mut self, nest: Option<crate::engine::mode::Nest>, span: Span) {
        if let Some(n) = nest.filter(|n| n.code == Some(crate::engine::mode::group::OUTPUT)) {
            self.end_output(n, span);
        }
        if nest.is_some() {
            *self.natural = None;
            self.group_closed(nest, span);
        }
    }

    /// Under `analysis.assume_forced_page_breaks` an output group stands for several pages.
    /// Otherwise all the page's notes overflow one column, each run adds a page and moves them, and
    /// the build never settles.
    pub(crate) fn page_holds_several(&self) -> bool {
        let text = &self.out.facts.text;
        let shipped = text.pages.len() as u32;
        self.assumes("assume_forced_page_breaks", |a| a.assume_forced_page_breaks)
            && self.output_active()
            && (text.fills.iter().any(|f| f.2 == shipped) || text.open_pages.contains(&shipped))
    }

    pub(crate) fn output_active(&self) -> bool {
        self.env.nests().flatten().any(|n| n.code == Some(crate::engine::mode::group::OUTPUT))
    }

    /// Conditionals close too, since a cut inside the routine may have dropped their `\fi` (tex.web
    /// § 1100).
    pub(crate) fn end_output(&mut self, nest: crate::engine::mode::Nest, span: Span) {
        let sym = self.intern("output");
        let list = self.input.iter().rposition(|f| matches!(f, Frame::Tokens { expanding: Some(s), .. } if *s == sym));
        let outer = std::mem::replace(&mut self.ending_output, true);
        while list.is_some_and(|i| self.input.len() > i) {
            self.pop_frame();
        }
        self.ending_output = outer;
        if self.conds.len() > nest.conds as usize {
            while self.conds.len() > nest.conds as usize {
                self.pop_conditional();
            }
            self.diagnose(
                Code::UnbalancedPath,
                span,
                "the output routine ended inside conditionals it opened. They are assumed closed with it".into(),
            );
        }
    }

    pub(super) fn kind_shape(&mut self, name: Sym) -> Option<Vec<Token>> {
        if !self.assumes("assume_variable_kind_shape", |a| a.assume_variable_kind_shape) {
            return None;
        }
        let full = self.name(name);
        let rest = full.strip_prefix(['l', 'g', 'c']).and_then(|r| r.strip_prefix('_'))?;
        let kind = rest.rsplit_once('_')?.1;
        let kind = crate::analysis::roles::VarKind::parse(kind).filter(|k| k.ty() != crate::analysis::roles::Ty::Cs)?;
        let kind = kind.as_str();
        let suffix = format!("_{kind}");
        let interner = &self.out.interner;
        let (seen, names) = &mut self.kind_constants;
        names.extend((*seen..interner.len() as u32).map(Sym).filter(|&s| interner.name(s).starts_with("c_")));
        *seen = interner.len() as u32;
        let constants: Vec<Rc<[Token]>> = (names.iter().copied())
            .filter(|&s| interner.name(s).ends_with(&suffix))
            .filter_map(|s| match self.env.meaning(s) {
                Meaning::Macro(d) if d.plain() => Some(d.replacement_text.rc()),
                _ => None,
            })
            .collect();
        let syms = self.typed_syms();
        let texts: Vec<&[Token]> = constants.iter().map(|t| &t[..]).collect();
        crate::engine::env::ends_hull(&texts, &crate::engine::env::typed!(self, syms))
    }

    /// Assumes only the module's functions write such a variable (`variable-kind-shape`).
    pub(super) fn shape_by_kind(&mut self, sym: Sym) {
        let Meaning::Macro(def) = self.env.meaning(sym) else { return };
        if !def.plain() {
            return;
        }
        let Some(shape) = self.kind_shape(sym) else { return };
        let (head, tail) = (shape.first().map(|t| t.tok), shape.last().map(|t| t.tok));
        let text = &def.replacement_text;
        if text.first().map(|t| t.tok) == head && text.last().map(|t| t.tok) == tail {
            return;
        }
        let shown = self.out.interner.cs(sym);
        self.diagnose(Code::VariableKindShape,
            self.position_span(),
            format!("{shown} was widened past its kind's shape. It is assumed to hold a value of its kind, as the module's functions write"),
        );
        let meaning = Meaning::Macro(Rc::new(MacroDef { replacement_text: shape.into(), ..(*def).clone() }));
        self.env.refine(sym, meaning, &[]);
    }

    pub(crate) fn scan_begin(&mut self) -> usize {
        let n = self.live_levels();
        self.scan_starts.push((n, false, self.read_at));
        self.scan_starts.len() - 1
    }

    pub(super) fn may_refute(&mut self, opener: Span) -> bool {
        self.assumes("assume_compiles", |a| a.assume_compiles)
            && self.probe.is_none()
            && !self.keep_errors
            && !self.own_file(opener.file)
    }

    pub(crate) fn refute_if(&mut self, approximated: bool, text: &str, opener: Span) -> bool {
        let refuted = self.may_refute(opener) && approximated;
        if refuted {
            self.dropping = Some(text.to_string());
            self.dropping_possible = false;
            self.dropping_breaks = true;
        }
        refuted
    }

    pub(super) fn library_runaway(&mut self, text: &str, at: Span) {
        if !self.refute_if(self.took_unknown_arm(), text, at) {
            self.certain_error(text, false, at);
            self.dropping_breaks |= self.dropping_possible;
        }
    }

    pub(super) fn live_levels(&self) -> usize {
        self.input.len() - self.input.iter().rev().take_while(|f| read_out(f)).count()
    }

    pub(super) fn text_levels(&self) -> usize {
        self.levels_to(usize::MAX).0
    }

    fn levels_to(&self, most: usize) -> (usize, usize) {
        let (mut n, mut live, mut from) = (0, false, 0);
        for (i, f) in self.input.iter().enumerate() {
            if !matches!(f, Frame::Tokens { upper: true, .. }) {
                n += usize::from(live);
                (live, from) = (false, i);
            }
            live |= !read_out(f);
            if live && n + 1 == most {
                return (most, from);
            }
        }
        (n + usize::from(live), self.input.len())
    }

    /// Code that was dropped may have taken the groups that follow as arguments
    /// (`\romannumeral0\add{#1}`).
    fn drop_scan_arguments(&mut self) {
        self.scan_cut = false;
        self.scan_starts.clear();
        let cut = std::mem::take(&mut self.guard_seen.cut);
        let main = std::mem::take(&mut self.reading_command);
        let (long, runaway) = (std::mem::replace(&mut self.long_argument, true), self.runaway);
        let mut dropped = Vec::new();
        while let Some(open) = self.peek().filter(|t| t.is_cat(Catcode::Begin)) {
            if self.next_token().is_none() {
                break;
            }
            let body = self.read_group_body();
            dropped.push(open);
            dropped.extend(body);
            dropped.push(Token::new(Tok::Chr('}', Catcode::End), open.span));
        }
        (self.guard_seen.cut, self.reading_command) = (cut, main);
        (self.long_argument, self.runaway) = (long, runaway);
        if !dropped.is_empty() {
            self.may_run_dropped(&dropped, 0, &[], self.position_span());
        }
    }

    pub(crate) fn scan_end(&mut self, id: usize) -> bool {
        let cut = self.scan_starts.get(id).is_some_and(|s| s.1);
        self.scan_starts.truncate(id);
        self.scan_cut = self.scan_starts.iter().any(|s| s.1);
        if cut {
            let at = self.position_span();
            self.diagnose(
                Code::ScanCutAtResync,
                at,
                "a scan that began in text the analysis gave up ends there. What it would have read is unknown".into(),
            );
        }
        cut
    }

    pub(in crate::analysis) fn mark_cut_scans(&mut self) {
        let n = self.input.len();
        for s in self.scan_starts.iter_mut() {
            s.1 |= s.0 > n;
            self.scan_cut |= s.1;
        }
    }

    pub(super) fn closed_note((groups, closed): (usize, usize)) -> String {
        match (groups, closed) {
            (0, 0) => String::new(),
            (g, 0) => format!(", and the {g} group(s) it opened were closed"),
            (0, c) => format!(", and the {c} conditional(s) it opened were closed"),
            (g, c) => format!(", and the {g} group(s) and {c} conditional(s) it opened were closed"),
        }
    }

    pub(crate) fn file_level(&self) -> Option<usize> {
        self.input.iter().rposition(|f| matches!(f, Frame::File { .. } | Frame::Pseudo { .. }))
    }

    /// TeX's recovery would run on into the caller's text, so the call is summarized instead.
    pub(crate) fn contain_fault(&mut self, error: &str, file: Option<usize>) {
        if self.file_level() < file {
            return;
        }
        let lists = self.input.iter().rev().take_while(|f| list_files(f).is_some());
        let pending =
            lists.filter(|f| matches!(f, Frame::Tokens { .. })).filter_map(list_files).find(|t| !t.is_empty());
        if pending.is_none_or(|files| files.into_iter().any(|f| self.own_file(f))) {
            return;
        }
        let span = self.position_span();
        let balanced = Self::closed_note(self.give_up_lists(true, false, false));
        self.diagnose(Code::FaultContained,
            span,
            format!(
                "library code raised `{}`, maybe only on approximated values. The call is summarized: what it assigned is unknown{balanced}",
                error.lines().next().unwrap_or_default()
            ),
        );
        self.approximated = true;
        self.taint_after_cut();
        let unknown = self.unknown_text(Unk::Any, span);
        self.push_tokens(Rc::from(vec![unknown]));
    }

    /// `limits.nesting` decides, the same on every thread and build. The stack is only a backstop.
    pub(crate) fn nested_out(&mut self, depth: u32) -> bool {
        let stack = self.stack_spent();
        if depth < self.cfg.limits.nesting && !stack {
            return false;
        }
        self.spoil_recording("an expansion nested too deeply");
        // A kernel without what the cut expansion defined is of no use, so the format ends here.
        self.end_kernel();
        // The line's rest is skipped: run as commands it raised errors no TeX run has and nested as
        // deep again.
        let above = self.input.iter().rev().find(|f| !read_out(f) && !matches!(f, Frame::Returned(_)));
        let typed = matches!(above, Some(Frame::File { .. }));
        let balanced = Self::closed_note(self.give_up_lists(false, true, false));
        if stack {
            self.stack_cut = true;
            self.limit_reached("stack", self.position_span());
        } else {
            let (file, line) = self.position();
            self.diagnose(Code::NestingWidened,
                Span::default(),
                format!(
                    "an expansion at {file}:{line} nested deeper than limits.nesting ({}). What it assigned is unknown{balanced}",
                    self.cfg.limits.nesting
                ),
            );
        }
        if typed {
            self.skip_line(self.position_span());
            self.cut();
        }
        true
    }

    pub(crate) fn skip_line(&mut self, at: Span) -> bool {
        let Some(i) = self.input.iter().rposition(|f| matches!(f, Frame::File { .. })) else { return false };
        let Frame::File { mouth, .. } = &mut self.input[i] else { return false };
        if mouth.file != at.file {
            return false;
        }
        let mut ahead = (**mouth).clone();
        let Some((line, col)) = Rc::make_mut(mouth).skip_line() else { return false };
        let mut read = 0;
        let rest: Vec<Token> = std::iter::from_fn(|| ahead.next(&self.catcodes, &mut self.out.interner))
            .take_while(|t| t.span.line == line && std::mem::replace(&mut read, t.span.col) < t.span.col)
            .collect();
        self.may_run_dropped(&rest, 0, &[], at);
        let file = self.out.short_name(at.file).to_string();
        self.diagnose(
            Code::StalledLineSkipped,
            Span::new(at.file, line, col),
            format!("analysis was cut at {file}:{line}. The rest of the line from column {col} was not analyzed"),
        );
        true
    }

    pub(super) fn guard_key(&self, at: Span) -> GuardKey {
        let (stream, line) = self.carried.stream_read.map_or((0, 0), |(s, l, ..)| (s, l));
        (at.file, at.line, stream, line)
    }

    pub(crate) fn in_preamble(&mut self) -> bool {
        let name = self.intern_static("@nodocument");
        matches!(self.env.observed_meaning(name), Meaning::Macro(_))
    }

    pub(super) fn end_kernel(&mut self) {
        if self.building_kernel {
            self.stop_run();
        }
    }

    /// Steps are charged to the source line being read, over all paths. Past `limits.line_steps`
    /// the expansion is cut, then the line's rest is skipped, then the run stops. A kernel line is
    /// never cut: the kernel ends.
    pub(super) fn guard_line(&mut self) -> bool {
        self.walked += self.env.walked.take();
        let per = self.walk_per_step();
        let walk = self.walked / per;
        let spent = self.out.steps.saturating_sub(self.guard.step) + walk;
        // Under a budget no line guard applies, so walked work counts as steps and the budget
        // bounds it.
        if self.budget.is_some() && !self.building_kernel {
            self.out.steps += walk;
        }
        (self.guard.step, self.walked) = (self.out.steps, self.walked % per);
        let at = self.position_span();
        let key = self.guard_key(at);
        if self.guard.body.is_none() && at.file == self.out.main_file && !self.in_preamble() {
            let begins = |o: &&Occurrence| o.kind == OccKind::BeginEnvironment && o.key == "document";
            let began = self.out.facts.occurrences.iter().find(begins).map(|o| o.span);
            let col = began
                .map_or(at.col, |s| at.col.min(s.col + crate::engine::source::columns(r"\begin{document}") as u32));
            self.guard.body = Some((began.map_or(key, |s| (s.file, s.line, 0, 0)), col));
        }
        let mut body = false;
        if let Some((begun, col)) = self.guard.body {
            if begun == key && at.col > col {
                self.guard.body = Some((begun, u32::MAX));
                self.guard.lines.entry(key).or_default().0 = 0;
            }
            body = begun != key || self.guard.body.is_some_and(|b| b.1 == u32::MAX);
        }
        let (name, limit) = match (self.limits.line_steps, self.limits.text_line_steps) {
            _ if self.building_kernel => ("format_line_steps", self.limits.format_line_steps),
            (line, text) if (1..line).contains(&text) && body => ("text_line_steps", text),
            (line, _) => ("line_steps", line),
        };
        let limit = if limit == 0 { 0 } else { (limit >> self.guard.cuts.min(LINE_HALVINGS)).max(1) };
        if limit == 0 || self.budget.is_some() && !self.building_kernel || self.halted {
            return false;
        }
        if self.cfg.verbose >= 2 {
            *self.guard.tally.entry((at.file, at.line)).or_default() += spent;
        }
        // Paths that part without end are each compared with each other, so a step is charged more
        // with the square of their number.
        let spent = spent * (1 + (self.waiting.pow(2) / WAITING_PER_STEP.pow(2)) as u64);
        // What a line does after its choices were widened is work on unknown values: it grows without end and finds
        // little, so it uses the line's budget up sooner than exact work.
        let spent = match self.guard.widened == Some(key) {
            true => spent.saturating_mul(self.limits.widened_step_cost.max(1)),
            false => spent,
        };
        let entry = self.guard.lines.entry(key).or_default();
        entry.0 += spent;
        if entry.0 > self.guard.peak {
            let crossed = entry.0.ilog2() > self.guard.peak.max(1).ilog2();
            self.guard.peak = entry.0;
            if self.cfg.verbose >= 4 && crossed {
                crate::util::progress::note!("satex: line {at:?} took {} steps", entry.0);
            }
        }
        if self.guard_seen.line != key {
            self.guard_seen.line = key;
            self.guard_seen.level = entry.1;
        }
        let behind = self.guard_seen.level < entry.1;
        if !behind && entry.0 <= limit {
            return false;
        }
        if self.building_kernel {
            self.end_kernel();
            self.limit_reached(name, at);
            return true;
        }
        if !behind {
            entry.0 = 0;
            entry.1 += 1;
            self.guard.cuts += 1;
        }
        let level = entry.1;
        self.guard_seen.level = level;
        let file = self.out.short_name(at.file).to_string();
        let call = Some(self.own_site(at)).filter(|s| (s.file, s.line) == (at.file, at.line)).unwrap_or(at);
        if !behind {
            self.limit_reached(name, call);
        }
        if level == 1 && !behind {
            self.diagnose(Code::LineBudgetCut,
                call,
                format!("analysis spent more than {limit} steps at {file}:{}. The expansion it was in was cut: what it assigned is unknown", at.line),
            );
        }
        let skipped = level >= 2 && self.skip_line(at);
        let stuck = !skipped && !self.input_left() || u32::from(level) >= self.limits.line_overruns;
        if !behind && level >= 2 && stuck {
            self.stop_run();
            self.diagnose(
                Code::BudgetExhausted,
                at,
                format!("analysis stopped: {file}:{} overran limits.{name} after its rest was skipped", at.line),
            );
            return true;
        }
        self.guard_seen.budget = true;
        self.cut();
        false
    }

    pub(crate) fn site_forked(&self, site: Span) -> u32 {
        self.site_forks(site).all
    }

    pub(super) fn site_forks(&self, site: Span) -> SiteForks {
        self.guard.forks.get(&(self.guard_key(self.position_span()), site)).copied().unwrap_or_default()
    }

    /// Past `limits.site_forks` the caller must widen instead of forking. Returns whether the limit
    /// is passed.
    pub(crate) fn hot_site(&mut self, site: Span) -> bool {
        self.env.memo_odd();
        if self.cfg.verbose >= 2 {
            *self.guard.choices.entry((site.file, site.line)).or_default() += 1;
        }
        let limit = self.limits.site_forks;
        let limit = if self.scanning > 0 { limit.saturating_mul(self.limits.scan_site_factor) } else { limit };
        if limit == 0 || self.budget.is_some() {
            return false;
        }
        let key = (self.guard_key(self.position_span()), site);
        let SiteForks { all, fresh: count } = self.guard.forks.entry(key).or_default();
        (*all, *count) = (all.saturating_add(1), count.saturating_add(1));
        if *count <= limit {
            return false;
        }
        self.guard.widened = Some(key.0);
        if *count == limit + 1 {
            let file = self.out.short_name(site.file).to_string();
            let at = self.position_span();
            self.diagnose(Code::SiteForksWidened,
                site,
                format!(
                    "more than {limit} undecided choices were made at {file}:{} while line {} was read. Later ones there are widened",
                    site.line, at.line
                ),
            );
        }
        true
    }

    pub(super) fn cut_region(&mut self, key: &'static str) {
        if !self.guard_seen.cut {
            let at = self.region.span;
            let file = self.out.short_name(at.file).to_string();
            self.diagnose(Code::RegionSkipped,
                at,
                format!("analysis skipped the rest of the expansion after {file}:{}: it passed limits.{key}. What it assigned is unknown", at.line),
            );
            self.limit_reached(key, at);
        }
        self.cut();
    }

    pub(super) fn cut(&mut self) {
        if self.guard_seen.scan.is_none() {
            self.guard_seen.scan = self.scans.first().map(|a| {
                let from = self.levels_to(a.base).1;
                // A number or name is read on past the list it began in, so lower lists it took
                // from are cut too.
                match a.text {
                    true => (from, false),
                    false => (
                        from.min(self.input.read_since(a.epoch)),
                        self.scans.iter().any(|a| a.name.is_none() && !a.text),
                    ),
                }
            });
        }
        if std::mem::replace(&mut self.guard_seen.cut, true) {
            self.resync();
        }
    }

    pub(in crate::analysis) fn resync_now(&mut self) {
        self.guard_seen.cut = true;
        self.resync();
    }

    pub(super) fn resync(&mut self) {
        self.looked.set(None);
        self.guard_seen.call_cut = None;
        self.leak_call_recs();
        let output = self.output_active();
        // The skipped rest may close the groups it opened or open more (P6).
        let from = self.region.depth.min(self.env.depth());
        if self.env.depth() > from && !self.env.many_since(from) {
            self.diagnose(Code::RegionGroups,
                self.region.span,
                "a skipped expansion opened groups of different kinds. They are closed as its rest might, and assumed not left open".to_string(),
            );
        }
        let whole = std::mem::take(&mut self.guard_seen.budget);
        self.give_up_lists(false, true, whole);
        if let Some((_, true)) = self.guard_seen.scan.take()
            && self.reading_command
            && self.step_depth == 1
        {
            self.drop_scan_arguments();
        }
        if std::mem::take(&mut self.guard_seen.cut) && !(output && !self.output_active()) {
            let at = self.position_span();
            let unknown = self.unknown_text(Unk::Any, at);
            self.push_tokens(Rc::from(vec![unknown]));
        }
        // The skipped rest may or may not restore a category (P6).
        let changed = std::mem::take(&mut self.region.catcodes);
        for &(c, cat, may) in &changed {
            let now = self.catcodes.cats(c);
            self.catcodes.restore(c, cat, may);
            let cats = self.catcodes.cats(c) | now;
            self.set_catcode_may(c, cats, self.catcodes.saved(c).global);
        }
        if !changed.is_empty() {
            let chars: String = changed.iter().map(|r| r.0).collect();
            self.diagnose(
                Code::RegionCatcodes,
                self.region.span,
                format!("a skipped expansion changed the category of {chars:?}. Each is its old one or the one set"),
            );
        }
        // Making every open output file's later reads unknown would be too coarse, so this is a
        // reported assumption (P6).
        self.note_outputs();
        if !self.stream_files.is_empty() {
            self.diagnose(
                Code::RegionWrites,
                self.region.span,
                "a skipped expansion may have written more to the files open for writing. That is assumed not done"
                    .to_string(),
            );
        }
    }

    pub(super) fn abandon_repeat(&mut self, code: Code, at: Span) {
        let file = self.out.short_name(at.file).to_string();
        self.diagnose(
            Code::RepeatedFailure,
            at,
            format!("{code} at {file}:{} was met {} times", at.line, self.cfg.limits.repeat_failures),
        );
    }
}
