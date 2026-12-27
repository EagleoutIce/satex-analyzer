//! One step: characters, budget, faults, guard lines, resync.

use super::*;

/// Waiting paths whose square charges a step to its line once more.
const WAITING_PER_STEP: usize = 16;

/// How often a cut halves the budget of the lines after it ([`LineGuard::cuts`]).
pub(super) const LINE_HALVINGS: u32 = 5;

impl<'a> Machine<'a> {
    /// One step. `read`: the token a scan just read for it ([`Machine::step_read`]).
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
        // tex.web § 358: behind a `\noexpand` marker an expandable or undefined
        // token acts as `\relax`, which does nothing.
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
                    self.diagnose(Severity::Warning, "double-script", token.span, text.into());
                }
                Some(false) => {}
                _ => self.possible_tex_error(text, token.span),
            }
        } else if math && (!awaited || self.math_operand.is_some()) {
            self.tail_moves(token);
        }
        // Inline math whose size is followed holds only characters: any
        // other command may add atoms of unknown size.
        if math && self.natural.is_some() {
            let plain = match token.cs().or_else(|| self.active_cs(token)) {
                // said and ignored: a `#` anywhere, an `&` with no alignment open (tex.web §§ 1045, 1128)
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
            // A script is one character here: expansion, spaces and
            // `\relax` may come before it (tex.web §§ 404, 1151). A math
            // character given by name is that character (§ 1151).
            let not_one = self.natural.is_some_and(|n| n.script.is_some() || n.accent.is_some())
                && match token.tok {
                    // an implicit `{` opens a script group as `{` does (§ 1153)
                    Tok::Cs(sym) if self.category_of(token) != Some(Catcode::Begin) => {
                        !self.expandable(sym)
                            && !self.env.meaning(sym).is_relax()
                            && !self.script_transparent(sym)
                            && !self.names_math_char(sym)
                    }
                    // `{` opens a script group (`SCRIPT_GROUP` in `crate::engine::mode`).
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
                // A built name parts per meaning and goes on in this step:
                // given back, its paths would join at once, undoing it.
                // Letters in a paragraph: typed text of their class, one path.
                if command && self.characters_in_a_paragraph(token) {
                    let texts = self.one_of_members(token).unwrap_or_default();
                    // One letter or other character each (`\alphalph`'s letters): one
                    // character of unknown code, horizontal material that keeps the
                    // mode (tex.web § 1090). Typed text may be code, which may end the
                    // paragraph, and the next letter parted the paths by mode.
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
                // Only an `Unknown` meaning parts by family or by meaning ([`Machine::split_family`],
                // [`Machine::split_meaning`]). Looked at, not read: the command reads it next.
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
            // tex.web § 344: an active character acts as the control sequence
            // of that single character, while staying a character token.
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

    /// A command the main loop takes from a file is read on no call's behalf, also in a file an
    /// expansion still running opened (`\input`). A package's lines, and the library files they
    /// read, stay their load's.
    pub(crate) fn leave_reader(&mut self, at: Span) {
        if self.last_file == Some(at.file)
            && (self.within.is_empty()
                || self.own_file(at.file)
                    && !self.out.files.get(usize::from(at.file)).is_some_and(|f| f.kind.is_package()))
        {
            self.out.graph.set_reader(None);
        }
    }

    /// A character token that is not typeset material: the ones that open and
    /// close a group.  A control sequence `\let` to such a character comes
    /// here too (tex.web § 1063).
    pub(super) fn do_character(&mut self, token: Token) {
        // tex.web § 1211 skips spaces after a prefix.
        if self.category_of(token) != Some(Catcode::Space) {
            self.drop_prefixes(None, token.span);
        }
        match self.category_of(token) {
            Some(Catcode::Begin) => {
                self.end_word();
                crate::analysis::observe::word_break(self);
                // tex.web § 785: a `{` between an `\halign`'s rows begins
                // a row, and its group is in that row's first cell.
                self.align_cell(false);
                self.open_group(GroupKind::Simple, token.span);
                self.record(Step::OpenGroup, Sym(0), token.span);
                self.simple_group_opened();
            }
            Some(Catcode::End) => {
                self.end_word();
                // A plain group in text sets nothing between its characters
                // and the next (`12{,}5`, the `{}` of `~`); the end of a
                // list's group or a math group does (`\sum_{i=1}^{N}`).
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
                // tex.web § 785: so does a `$`.
                self.align_cell(false);
                self.math_shift_token(token)
            }
            // tex.web § 1128: an `&` with no alignment open is deleted.
            Some(Catcode::Tab) if !self.mode.is_empty() && !self.env.in_alignment() => {
                self.diagnose(
                    Severity::Warning,
                    "misplaced-tab",
                    token.span,
                    "an `&` stands where no alignment is open".into(),
                );
            }
            // tex.web § 785: an `&` ends a cell, and between rows begins one.
            Some(Catcode::Tab) => {
                if !self.template_cell_end(token, false) {
                    self.end_word();
                    self.next_entry(token.span);
                    self.align_cell(true);
                    self.template_next_cell(false, token.span);
                }
            }
            Some(Catcode::Sup | Catcode::Sub) if self.insert_dollar(token, None) => {}
            // tex.web § 1045: a `#` is illegal in every mode, and ignored
            Some(Catcode::Param) if !self.mode.is_empty() => {
                crate::analysis::observe::text_break(self);
                self.end_word();
                let modes = self.mode.names();
                let mode = if modes.len() == 1 { modes[0] } else { "this" };
                let msg = format!("You can't use `macro parameter character #' in {mode} mode");
                self.diagnose(Severity::Warning, "macro-parameter-character", token.span, msg);
            }
            // tex.web § 785: spaces between rows are skipped.
            Some(Catcode::Space) if self.between_rows() => {}
            // tex.web § 1043: a space in horizontal mode is glue; vertical
            // mode ignores it, so it sets nothing.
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
                    // A space of zero glue sets nothing, whatever the mode.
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
            // ptex-base.ch, `main_loop_j`: a kanji is horizontal material in a font of its own.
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
            // tex.web § 1090: a letter or other character is horizontal
            // material.
            Some(Catcode::Letter | Catcode::Other) => {
                // tex.web § 1151: in math, a character of the active math code
                // is its active character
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
            // A command whose meaning is unknown may do anything to the mode.
            None if token.cs().is_some_and(|sym| matches!(self.env.meaning(sym), Meaning::Unknown)) => {
                let digits = self.digit_chars(token);
                // What it sets is unknown, perhaps nothing: a hole in the text, never no text.
                self.note_token(digits.map_or(u32::from(crate::engine::tex::UNKNOWN_ANY), |d| d.0), token);
                // Number text in a paragraph or a box is only characters (§ 1034).
                if self.mode.within(crate::engine::mode::Modes::ANY_HORIZONTAL)
                    && let Some((c, count)) = digits
                {
                    return self.append_chars(c, count);
                }
                // Characters put no penalty on a list (§ 1090), but a math
                // shift among them may set a display (§ 1145).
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

    /// Character `c` of `token` in the typeset text, with the values a spelled number stands for,
    /// when not one.
    fn note_token(&mut self, c: u32, token: Token) {
        let at = self.out.facts.text.at.len() as u32;
        self.note_char(c, token.span);
        let num = token.cs().and_then(|s| self.typed_digits_of(s)).filter(|n| n.lo < n.hi);
        let text = &mut *self.out.facts.text;
        if let Some(num) = num.filter(|_| text.at.len() as u32 > at) {
            text.numbers.push((at, num));
        }
    }

    /// Typed text of digits, maybe a sign: the unknown character each one
    /// is and how few and how many there are, when bounded and never none.
    fn digit_chars(&self, token: Token) -> Option<(u32, (u32, u32))> {
        let (TextClass::DIGIT, true) = self.typed_text_of(token)? else { return None };
        // A slice of a number's spelling may be short of its digits.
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

    /// The code of a character token, or of the character a control
    /// sequence is `\let` to.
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

    /// Every collection a run appends to has a ceiling: the first one reached stops the analysis instead of
    /// growing the process.
    /// Trade precision for finishing as the budget runs low (off by default). Past `degrade_at_percent` of
    /// `limits.steps`, and at each further third of what is left, every limit that only costs time is halved
    /// (down to 1): paths and sets kept apart, choices per command, loop and recursion widening, call summaries,
    /// fork and line budgets. The work left per line then shrinks, so the run converges. Every result stays an
    /// over-approximation: a lower limit only joins, widens or cuts sooner.
    pub(super) fn degrade(&mut self, key: &'static str, used: u64) {
        let start = u64::from(self.limits.degrade_at_percent);
        if start >= 100 || used < start {
            return;
        }
        /// A stage at the start, one more per third of what is left.
        const STAGES: u64 = 3;
        let stage = (1 + (used - start) * STAGES / (100 - start)).min(STAGES) as u8;
        if stage <= self.pressure {
            return;
        }
        self.pressure = stage;
        let base = &self.cfg.limits;
        let half = |n: u16| (n >> stage).max(1);
        // A zero limit (off) stays zero; others shrink by `s` bits, to at least 1.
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
        // The budgets halve twice as fast: they bound work, not precision.
        limits.site_forks = shrink!(base.site_forks, 2 * stage);
        limits.line_steps = shrink!(base.line_steps, 2 * stage);
        limits.text_line_steps = shrink!(base.text_line_steps, 2 * stage);
        self.env.sets = set_limits(limits);
        // Reported when the run ends: a replayed command rolls back what it
        // diagnosed, and this must not be rolled back with it.
        if self.degraded_at.is_none() {
            self.degraded_at = Some((key, self.position_span()));
        }
    }

    /// The one place work besides reading tokens is paid: a driver iteration that reads no token (a re-meet,
    /// a summary pass, a join, a resume) costs one step's walk, so the line guard bounds every loop. Map entries
    /// a join, compare or resume walks are paid too, to the line, so many paths at one line cannot stall it.
    pub(in crate::analysis) fn charge(&mut self, mark: &mut u64) {
        // A token read again without a step ([`Machine::unread_uncounted`]) was a read.
        let reread = std::mem::take(&mut self.reread);
        // Paid as work, not as a read: the steps count the tokens TeX reads, the same
        // whichever tier read them, and the line pays for both ([`Machine::guard_line`]).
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

    /// The guard as if it had just checked. A read load is checked every `CHECK_INTERVAL` steps, a replayed one
    /// not at all, so where the next check falls (and where a line is cut) would depend on the cache. Both start
    /// counting anew at the load's end. What is dropped (under one interval of steps, and the walks) was the load's own.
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

    /// Ends the run on every path, not only the running one's reading ([`Machine::halted`]).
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
        // Ended on one path ([`Machine::end_kernel`]), the kernel has no other to go on with.
        if self.building_kernel && self.out.exhausted {
            self.halted = true;
            return true;
        }
        if self.guard_line() {
            return true;
        }
        // Degraded at a share of the steps only: seconds and memory differ
        // between runs, so they only stop the run, never steer it.
        if self.budget.is_none() {
            let used = u128::from(self.out.steps) * 100 / u128::from(self.cfg.limits.steps.max(1));
            self.degrade("steps", used.min(100) as u64);
        }
        // Sizes a region can grow and give back: past them the region is
        // cut as the guard cuts a line, and the run reads on.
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
        // A full graph only stops growing: the analysis goes on.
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
            Severity::Unsupported,
            "budget-exhausted",
            at,
            format!("analysis stopped here: {reason} (limits.{key}) exceeded, nothing after it is checked"),
        );
        self.limit_reached(key, at);
        true
    }

    /// Drops every token list being read, down to the file, closes what their text opened
    /// ([`Machine::close_since`]) and joins what the text may do ([`Machine::may_run_dropped`]). Their closers go
    /// too, else the file's next `}` or `\fi` would close one of their levels (tex.web § 336). `own` stops at the first
    /// list holding the document's text. `called` stops at the first list entered before the document's text was last
    /// read: a caller such as `\include` continues. Without `whole`, a library list holding tokens placed beside the document's text stops it too.
    /// The list the cut command reads from always goes, as its rest is mid-command. Returns the groups and
    /// conditionals closed.
    pub(super) fn give_up_lists(&mut self, own: bool, called: bool, whole: bool) -> (usize, usize) {
        let (mut at, mut dropped) = (None, std::mem::take(&mut self.scratch.cut_calls));
        // The list the cut command read from is cut mid-command, so it always goes. So does all a cut scan read from:
        // left, its rest would run as text TeX never makes.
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
            // A list below it entered before the document's text was last read is a caller of that text
            // (`\include` around a chapter): it continues. A line-budget cut (`whole`) gives up the whole command,
            // lists entered since included, even with document tokens (an argument, a map's items). Any other cut
            // gives up only its own expansion, so library code holding such tokens (or unknowns an earlier cut left)
            // continues, and the command around it still runs its closers (a tagged graphic's structure end).
            let entered = matches!(self.input.last(), Some(Frame::Tokens { at, .. }) if at.2 < self.doc_mark);
            let holds = !whole && mine > 0 && mine < pending.len();
            if called && !reading && self.input.len() <= scan && (entered || holds) {
                break;
            }
            reading &= self.input.last().is_some_and(read_out);
            // tex.web § 1100: the output routine ends as a unit, and the code
            // that called the page builder continues.
            let output = matches!(self.input.last(), Some(Frame::Tokens { expanding: Some(s), upper: false, .. }) if *s == self.output_sym)
                && self.output_active();
            at = explore::lower(at, self.input.last());
            self.drop_list(&mut dropped);
            if output {
                break;
            }
        }
        self.mark_cut_scans();
        // Nothing dropped. The cut still left the expansions since the
        // document's last token unfinished, so only their writes become unknown.
        let Some(at) = at else {
            self.widen_since(self.doc_mark);
            self.may_run_dropped(&dropped, 0, &[], self.position_span());
            return (0, 0);
        };
        // A cut leaves the groups its region opened open (`resync`).
        let closed = self.close_since(at, called);
        // What the dropped calls assigned and the closed groups left becomes
        // unknown; values the groups restored stay.
        self.widen_since(at.2);
        self.may_run_dropped(&dropped, closed.0, &[], self.position_span());
        closed
    }

    /// Closes the conditionals above `at.0` and the groups opened after group `at.1`, as their closers would
    /// (tex.web §§ 281-283, 496). Restored values written after assignment `at.2` are widened
    /// ([`crate::engine::env::Env::close_since`]). Returns the groups and conditionals closed.
    pub(crate) fn close_since(&mut self, at: (usize, u64, u64), keep_many: bool) -> (usize, usize) {
        // Groups closed here restore categories a name was looked at under.
        self.looked.set(None);
        let conds = self.conds.len().saturating_sub(at.0);
        for _ in 0..conds {
            self.pop_conditional();
        }
        // A list's group restores the surrounding modes (tex.web § 1085). What
        // the dropped text would have added to the list is unknown.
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

    /// A group closed without reading its closer. It restores the modes
    /// around its list, whose contents are unknown (tex.web § 1085), and an
    /// output routine ends with it, the rest of its list unread (§ 1100).
    pub(crate) fn group_dropped(&mut self, nest: Option<crate::engine::mode::Nest>, span: Span) {
        if let Some(n) = nest.filter(|n| n.code == Some(crate::engine::mode::group::OUTPUT)) {
            self.end_output(n, span);
        }
        if nest.is_some() {
            *self.natural = None;
            self.group_closed(nest, span);
        }
    }

    /// tex.web § 989 `output_active`: an output group is open (§§ 1025, 1100).
    /// Once a page passes `\vsize` with forced breaks only (`analysis.assume_forced_page_breaks`), it stands for
    /// several of TeX's pages. What an output routine splits off to a page's height (a note column, an insert)
    /// is spread over them, and the assumption covers the split too: nothing is left for a next page.
    /// Else a column of all the page's notes overflows, the class adds a page for the rest, and the next run
    /// places every note anew: the build never settles.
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

    /// tex.web § 1100: the output routine ends as one unit. The rest of its
    /// list is flushed, and the conditionals it opened close with it, since a
    /// cut inside it may have dropped their `\fi`.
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
                Severity::Assumption,
                "unbalanced-path",
                span,
                "the output routine ended inside conditionals it opened. They are assumed closed with it".into(),
            );
        }
    }

    /// Any value of `name`'s expl3 kind (`\l_x_fp` is an fp): the ends the
    /// kind's constants (`\c_zero_fp`, `\c_nan_fp`, ...) share around typed
    /// text of their middles' classes ([`crate::engine::env::ends_hull`]).
    /// `None` for other names or kinds whose constants share no ends.
    pub(super) fn kind_shape(&mut self, name: Sym) -> Option<Vec<Token>> {
        if !self.assumes("assume_variable_kind_shape", |a| a.assume_variable_kind_shape) {
            return None;
        }
        let full = self.name(name);
        let rest = full.strip_prefix(['l', 'g', 'c']).and_then(|r| r.strip_prefix('_'))?;
        let kind = rest.rsplit_once('_')?.1;
        // a register is no macro and has no text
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

    /// A widened expl3 variable whose text lost its kind's shape
    /// ([`Machine::kind_shape`]) is assumed to hold a value of its kind, as
    /// only the module's functions write one (`variable-kind-shape`).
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
        self.diagnose(
            Severity::Assumption,
            "variable-kind-shape",
            self.position_span(),
            format!("{shown} was widened past its kind's shape. It is assumed to hold a value of its kind, as the module's functions write"),
        );
        let meaning = Meaning::Macro(Rc::new(MacroDef { replacement_text: shape.into(), ..(*def).clone() }));
        self.env.refine(sym, meaning, &[]);
    }

    /// Called when a scan begins: records the input depth, not counting used-up levels.
    pub(crate) fn scan_begin(&mut self) -> usize {
        let n = self.live_levels();
        self.scan_starts.push((n, false, self.read_at));
        self.scan_starts.len() - 1
    }

    /// Whether `analysis.assume_compiles` applies to a fault opened at
    /// `opener`. Only library code is assumed to compile, never the document's text.
    pub(super) fn may_refute(&mut self, opener: Span) -> bool {
        self.assumes("assume_compiles", |a| a.assume_compiles)
            && self.probe.is_none()
            && !self.keep_errors
            && !self.own_file(opener.file)
    }

    /// A fault opened by library code at `opener` (a runaway scan) on a path that rests on an approximation
    /// (an arm over unknown text). Under `analysis.assume_compiles` the path is refuted, whatever error it
    /// raised: dropped while another path continues, or kept with TeX's recovery if it is the last. Each
    /// drop is reported (`assumed-compiles`). Returns whether it was refuted.
    pub(crate) fn refute_if(&mut self, approximated: bool, text: &str, opener: Span) -> bool {
        let refuted = self.may_refute(opener) && approximated;
        if refuted {
            self.dropping = Some(text.to_string());
            self.dropping_possible = false;
            self.dropping_breaks = true;
        }
        refuted
    }

    /// A scan opened by library code at `at` ran to the end of the document's
    /// file. Refuted on an arm over unknown text, else a possible library
    /// error that [`Machine::certain_error`] judges.
    pub(super) fn library_runaway(&mut self, text: &str, at: Span) {
        if !self.refute_if(self.took_unknown_arm(), text, at) {
            self.certain_error(text, false, at);
            self.dropping_breaks |= self.dropping_possible;
        }
    }

    /// The input depth, not counting used-up levels.
    pub(super) fn live_levels(&self) -> usize {
        self.input.len() - self.input.iter().rev().take_while(|f| read_out(f)).count()
    }

    /// The number of expansions left to read. A list that is part of a
    /// multi-list expansion ([`Frame::Tokens`] `upper`) counts with it.
    pub(super) fn text_levels(&self) -> usize {
        self.levels_to(usize::MAX).0
    }

    /// Counts [`Machine::text_levels`] up to `most`: how many there are, and the input frames below the last.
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

    /// Ends a scan cut short with what TeX may give it from behind its text: groups that follow at once may be arguments
    /// of the code dropped (`\romannumeral0\add{#1}` takes the next `{…}`), so the unknown token stands for them too.
    fn drop_scan_arguments(&mut self) {
        // As the main loop does before it reads on ([`Machine::take_token`]). These reads are the scan's.
        self.scan_cut = false;
        self.scan_starts.clear();
        let cut = std::mem::take(&mut self.guard_seen.cut);
        let main = std::mem::take(&mut self.reading_command);
        // To the group's own `}`: a `\par` in it ends the call in TeX, and the text is unknown either way.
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

    /// Called when a scan ends: whether a cut dropped the text it began in.
    /// Its reads then found the input ended, as at the budget, so it keeps
    /// what it read before the cut and the rest is unknown.
    pub(crate) fn scan_end(&mut self, id: usize) -> bool {
        let cut = self.scan_starts.get(id).is_some_and(|s| s.1);
        self.scan_starts.truncate(id);
        // The enclosing scans continue: their text is still there.
        self.scan_cut = self.scan_starts.iter().any(|s| s.1);
        if cut {
            let at = self.position_span();
            self.diagnose(
                Severity::Imprecision,
                "scan-cut-at-resync",
                at,
                "a scan that began in text the analysis gave up ends there. What it would have read is unknown".into(),
            );
        }
        cut
    }

    /// The scans that began in token lists a cut just dropped.
    pub(in crate::analysis) fn mark_cut_scans(&mut self) {
        let n = self.input.len();
        for s in self.scan_starts.iter_mut() {
            s.1 |= s.0 > n;
            self.scan_cut |= s.1;
        }
    }

    /// The note added to a diagnostic for what [`Machine::give_up_lists`] closed.
    pub(super) fn closed_note((groups, closed): (usize, usize)) -> String {
        match (groups, closed) {
            (0, 0) => String::new(),
            (g, 0) => format!(", and the {g} group(s) it opened were closed"),
            (0, c) => format!(", and the {c} conditional(s) it opened were closed"),
            (g, c) => format!(", and the {g} group(s) and {c} conditional(s) it opened were closed"),
        }
    }

    /// The input stack index of the innermost file being read.
    pub(crate) fn file_level(&self) -> Option<usize> {
        self.input.iter().rposition(|f| matches!(f, Frame::File { .. } | Frame::Pseudo { .. }))
    }

    /// A possible `error` raised by library code on an approximated path, with
    /// no exact path beside it. TeX's recovery would continue into the caller's
    /// text. Instead the call is summarized: its pending lists are dropped down
    /// to the file or a list holding the document's text, what it assigned
    /// becomes unknown, and an unknown token stands for the rest.
    pub(crate) fn contain_fault(&mut self, error: &str, file: Option<usize>) {
        // None of the call's code is left to read (its file ended and its lists
        // are used up, apart from put-back tokens), so TeX's recovery is all there is.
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
        self.diagnose(
            Severity::Imprecision,
            "fault-contained",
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

    /// Whether a recursion following the document's own nesting is given up at `depth` levels: a step inside a
    /// scan ([`Machine::step`]), a quantity inside a quantity ([`Machine::internal_quantity`]). Then what the
    /// expansion assigned is unknown, its pending lists are dropped, and the run goes on.
    /// `limits.nesting` decides, the same on every thread and build. The stack is the backstop for odd-sized
    /// levels and for nesting without a step (a loop's passes): a quarter of `limits.stack` used since the run
    /// began ([`crate::project::config::on_stack`] left half free).
    pub(crate) fn nested_out(&mut self, depth: u32) -> bool {
        let stack = self.stack_spent();
        if depth < self.cfg.limits.nesting && !stack {
            return false;
        }
        // How deep the package's load stood is no part of its cache's key.
        self.spoil_recording("an expansion nested too deeply");
        // A kernel without what the cut expansion defined is none, and reading on in it finds
        // unknown names at every turn: the format ends here, as at its step budget.
        self.end_kernel();
        // The nest reads the line itself, not a list the cut drops: the line's rest is what it would take, no commands.
        // Run as such it raised errors no run of TeX has, and nested again, as deep.
        let above = self.input.iter().rev().find(|f| !read_out(f) && !matches!(f, Frame::Returned(_)));
        let typed = matches!(above, Some(Frame::File { .. }));
        let balanced = Self::closed_note(self.give_up_lists(false, true, false));
        if stack {
            self.stack_cut = true;
            self.limit_reached("stack", self.position_span());
        } else {
            let (file, line) = self.position();
            self.diagnose(
                Severity::Unsupported,
                "nesting-widened",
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

    /// Drops the rest of the line at `at` and warns about it. Returns whether
    /// anything was left on the line.
    pub(crate) fn skip_line(&mut self, at: Span) -> bool {
        let Some(i) = self.input.iter().rposition(|f| matches!(f, Frame::File { .. })) else { return false };
        let Frame::File { mouth, .. } = &mut self.input[i] else { return false };
        if mouth.file != at.file {
            return false;
        }
        let mut ahead = (**mouth).clone();
        let Some((line, col)) = Rc::make_mut(mouth).skip_line() else { return false };
        // As the categories now stand, up to a character that has none.
        let mut read = 0;
        let rest: Vec<Token> = std::iter::from_fn(|| ahead.next(&self.catcodes, &mut self.out.interner))
            .take_while(|t| t.span.line == line && std::mem::replace(&mut read, t.span.col) < t.span.col)
            .collect();
        self.may_run_dropped(&rest, 0, &[], at);
        let file = self.out.short_name(at.file).to_string();
        self.diagnose(
            Severity::Warning,
            "stalled-line-skipped",
            Span::new(at.file, line, col),
            format!("analysis was cut at {file}:{line}. The rest of the line from column {col} was not analyzed"),
        );
        true
    }

    pub(super) fn guard_key(&self, at: Span) -> GuardKey {
        let (stream, line) = self.carried.stream_read.map_or((0, 0), |(s, l, ..)| (s, l));
        (at.file, at.line, stream, line)
    }

    /// LaTeX's own test: `\\@nodocument` is `\\relax` once the body began.
    pub(crate) fn in_preamble(&mut self) -> bool {
        let name = self.intern_static("@nodocument");
        matches!(self.env.observed_meaning(name), Meaning::Macro(_))
    }

    /// Ends the kernel being built, on every path: it is read exactly or not at all.
    pub(super) fn end_kernel(&mut self) {
        if self.building_kernel {
            self.stop_run();
        }
    }

    /// The termination guard, run on every check whatever the path, scan or replay. The steps since the last
    /// check are charged to the source line being read (and the line `\read` took last), summed over all paths.
    /// Past `limits.line_steps` the expansion above the line is cut (skipped, and continued with an unknown
    /// token). Past it again the rest of the line is skipped. A third time, or with no line left to skip, the
    /// run stops. A path parked on the line before a cut gets the cut when it runs again.
    /// A kernel is read exactly or not at all: a line of it past `limits.format_line_steps` ends it there.
    /// Returns whether the run stopped.
    pub(super) fn guard_line(&mut self) -> bool {
        self.walked += self.env.walked.take();
        let per = self.walk_per_step();
        let walk = self.walked / per;
        let spent = self.out.steps.saturating_sub(self.guard.step) + walk;
        // Under a budget (a probe or sandbox run) no line guard applies: the work walked between steps counts
        // as steps, so the budget bounds the work as the line guard does.
        if self.budget.is_some() && !self.building_kernel {
            self.out.steps += walk;
        }
        (self.guard.step, self.walked) = (self.out.steps, self.walked % per);
        let at = self.position_span();
        let key = self.guard_key(at);
        // The line of `\\begin{document}` still runs the end-of-preamble hooks.
        if self.guard.body.is_none() && at.file == self.out.main_file && !self.in_preamble() {
            let begins = |o: &&Occurrence| o.kind == OccKind::BeginEnvironment && o.key == "document";
            let began = self.out.facts.occurrences.iter().find(begins).map(|o| o.span);
            // the check comes now and then: it may first see the body further on in the line
            let col = began.map_or(at.col, |s| at.col.min(s.col + r"\begin{document}".len() as u32));
            self.guard.body = Some((began.map_or(key, |s| (s.file, s.line, 0, 0)), col));
        }
        let mut body = false;
        if let Some((begun, col)) = self.guard.body {
            // `\begin{document}x\end{document}`: what follows on the line is text, with a count of its own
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
        // Paths that part without end keep each other waiting, and each is compared with each: a step costs more with
        // the square of their number, so a walk of unknown text ends in seconds, and a line on few paths keeps its budget.
        let spent = spent * (1 + (self.waiting.pow(2) / WAITING_PER_STEP.pow(2)) as u64);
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
        // the reader stands behind the call that ran on
        let call = Some(self.own_site(at)).filter(|s| (s.file, s.line) == (at.file, at.line)).unwrap_or(at);
        if !behind {
            self.limit_reached(name, call);
        }
        if level == 1 && !behind {
            self.diagnose(
                Severity::Unsupported,
                "line-budget-cut",
                call,
                format!("analysis spent more than {limit} steps at {file}:{}. The expansion it was in was cut: what it assigned is unknown", at.line),
            );
        }
        let skipped = level >= 2 && self.skip_line(at);
        // The cut drops the lists, so a file with text left continues. A line
        // still stuck after `line_overruns` cuts ends the run: the hard bound.
        let stuck = !skipped && !self.input_left() || u32::from(level) >= self.limits.line_overruns;
        if !behind && level >= 2 && stuck {
            self.stop_run();
            self.diagnose(
                Severity::Unsupported,
                "budget-exhausted",
                at,
                format!("analysis stopped: {file}:{} overran limits.{name} after its rest was skipped", at.line),
            );
            return true;
        }
        self.guard_seen.budget = true;
        self.cut();
        false
    }

    /// The number of choices made at `site` while this source line is read,
    /// as [`Machine::hot_site`] counts them.
    pub(crate) fn site_forked(&self, site: Span) -> u32 {
        self.site_forks(site).all
    }

    /// [`Machine::site_forked`], and how many of them count for `limits.site_forks`.
    pub(super) fn site_forks(&self, site: Span) -> SiteForks {
        self.guard.forks.get(&(self.guard_key(self.position_span()), site)).copied().unwrap_or_default()
    }

    /// Counts a choice at `site` per source line, over all paths and replays. Past `limits.site_forks` no path
    /// forks there again: the caller widens instead (an undecided conditional skips its arms and applies what
    /// they may do). Returns whether the limit is passed.
    pub(crate) fn hot_site(&mut self, site: Span) -> bool {
        // An undecided choice is decided by counts of the line, not by names read.
        self.env.memo_odd();
        if self.cfg.verbose >= 2 {
            *self.guard.choices.entry((site.file, site.line)).or_default() += 1;
        }
        let limit = self.limits.site_forks;
        // A choice inside a value scan may fork more, since its arms join where
        // the scan ends. A walker over unknown text forks per token, so even
        // there the count is bounded.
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
        if *count == limit + 1 {
            let file = self.out.short_name(site.file).to_string();
            let at = self.position_span();
            self.diagnose(
                Severity::Imprecision,
                "site-forks-widened",
                site,
                format!(
                    "more than {limit} undecided choices were made at {file}:{} while line {} was read. Later ones there are widened",
                    site.line, at.line
                ),
            );
        }
        true
    }

    /// Cuts the region past a size limit ([`Machine::cut`]) and reports it once.
    pub(super) fn cut_region(&mut self, key: &'static str) {
        if !self.guard_seen.cut {
            let at = self.region.span;
            let file = self.out.short_name(at.file).to_string();
            self.diagnose(
                Severity::Imprecision,
                "region-skipped",
                at,
                format!("analysis skipped the rest of the expansion after {file}:{}: it passed limits.{key}. What it assigned is unknown", at.line),
            );
            self.limit_reached(key, at);
        }
        self.cut();
    }

    /// Unwinds to the main loop, which continues after an unknown token
    /// ([`Machine::resync`]). If called again before that, it resyncs right there.
    pub(super) fn cut(&mut self) {
        // The scans in flight end with it, the outermost one's text too.
        if self.guard_seen.scan.is_none() {
            self.guard_seen.scan = self.scans.first().map(|a| {
                let from = self.levels_to(a.base).1;
                // A number or a name is read on past the list it began in, so the lists below that it took a token of are
                // its too. A number's code may also take what follows, wherever the number stands.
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

    /// Cuts where the run is and continues right away ([`Machine::resync`]).
    pub(in crate::analysis) fn resync_now(&mut self) {
        self.guard_seen.cut = true;
        self.resync();
    }

    /// The main loop goes on after a skipped region. What was assigned since the last source token is unknown,
    /// the remaining token lists are dropped down to the file, and categories changed since are either their old
    /// or new value. What the skipped rest may assign is joined in ([`Machine::may_run_dropped`]).
    pub(super) fn resync(&mut self) {
        // Groups closed here restore categories a name was looked at under.
        self.looked.set(None);
        self.guard_seen.call_cut = None;
        self.leak_call_recs();
        let output = self.output_active();
        // Groups the skipped expansion opened stand for any number of them
        // (P6), since its rest may close them or open more. Dropping the
        // lists leaves them open.
        let from = self.region.depth.min(self.env.depth());
        if self.env.depth() > from && !self.env.many_since(from) {
            self.diagnose(
                Severity::Assumption,
                "region-groups",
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
        // An output routine's text goes nowhere, so it gets no unknown token.
        if std::mem::take(&mut self.guard_seen.cut) && !(output && !self.output_active()) {
            let at = self.position_span();
            let unknown = self.unknown_text(Unk::Any, at);
            self.push_tokens(Rc::from(vec![unknown]));
        }
        // A category the skipped expansion changed is either its old value or
        // the one it set (P6): the rest of the expansion may or may not restore it.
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
                Severity::Assumption,
                "region-catcodes",
                self.region.span,
                format!("a skipped expansion changed the category of {chars:?}. Each is its old one or the one set"),
            );
        }
        // Lines the skipped rest would write are unknown (P6). Adding a line of
        // unknown text to every file open for writing would make each later read
        // unknown, so instead this is an assumption and is reported.
        self.note_outputs();
        if !self.stream_files.is_empty() {
            self.diagnose(
                Severity::Assumption,
                "region-writes",
                self.region.span,
                "a skipped expansion may have written more to the files open for writing. That is assumed not done"
                    .to_string(),
            );
        }
    }

    /// A gap met `limits.repeat_failures` times at one place: said once.
    /// The loop it is in is bounded by the loop summaries, the stall cut
    /// and the region share, which keep a continuation.
    pub(super) fn abandon_repeat(&mut self, code: &'static str, at: Span) {
        let file = self.out.short_name(at.file).to_string();
        self.diagnose(
            Severity::Unsupported,
            "repeated-failure",
            at,
            format!("{code} at {file}:{} was met {} times", at.line, self.cfg.limits.repeat_failures),
        );
    }
}
