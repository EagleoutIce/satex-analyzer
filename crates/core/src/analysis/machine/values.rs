//! Tokenizing, reading values, skipping conditional text.

use super::*;
use crate::analysis::facts::Code;
use crate::engine::tex::LineState;

const MAX_VALUE_DEPTH: u16 = 16;

impl<'a> Machine<'a> {
    pub fn tokenize_at(&mut self, text: &str, at: Span) -> Vec<Token> {
        let mut tokens = self.tokenize(text);
        for token in &mut tokens {
            token.span = at;
        }
        tokens
    }

    pub(super) fn tokenize_written(&mut self, text: &str, at: Span) -> Vec<Token> {
        let mut mouth = Mouth::new(text, 0);
        let mut out = Vec::new();
        while let Some(t) = mouth.next(&self.catcodes, &mut self.out.interner) {
            out.push(self.read_back(
                Token::new(t.tok, at),
                mouth.written.take(),
                (mouth.digit.take(), mouth.number.take()),
            ));
        }
        out
    }

    pub(crate) fn tokenize_printed(&mut self, text: &str, line: bool, last: bool, state: &mut LineState) -> Vec<Token> {
        let text = &crate::engine::tex::raw_line(text);
        let mut mouth = match (line, last) {
            (true, false) => Mouth::new(&format!("{text}\n"), 0),
            (true, true) => Mouth::new(text.trim_end_matches(' '), 0),
            (false, _) => Mouth::within_line(text, if *state == LineState::New { LineState::Middle } else { *state }),
        };
        let mut out = Vec::new();
        while let Some(t) = mouth.next_with(&self.catcodes, &mut self.out.interner, self.end_line) {
            out.push(self.read_back(t, mouth.written.take(), (mouth.digit.take(), mouth.number.take())));
        }
        *state = mouth.state();
        out
    }

    pub fn tokenize_line(&mut self, text: &str, at: Span, columns: bool) -> Vec<Token> {
        let text = format!("{text}\n");
        let mut mouth = Mouth::new(&text, 0);
        let mut out = Vec::new();
        while let Some(mut t) = mouth.next_with(&self.catcodes, &mut self.out.interner, self.end_line) {
            t.span = Span { col: if columns { at.col + t.span.col - 1 } else { at.col }, ..at };
            out.push(self.read_back(t, mouth.written.take(), (mouth.digit.take(), mouth.number.take())));
        }
        out
    }

    pub(super) fn read_back(
        &mut self,
        t: Token,
        written: Option<(TextClass, bool)>,
        (digit, number): (Option<char>, Option<(i64, i64)>),
    ) -> Token {
        // A number written in an interval (a join of runs wrote 40 and 41) is a number of its own,
        // one per read.
        match (written, number) {
            (Some(_), Some((lo, hi))) => {
                return self.digits_in(crate::engine::value::Num::range(lo, hi), t.span).pop().unwrap_or(t);
            }
            (None, Some((lo, hi))) if hi.abs_diff(lo) < u64::from(self.cfg.limits.meaning_set) => {
                let texts = (lo..=hi)
                    .map(|n| {
                        self.tokenize(&n.to_string())
                            .into_iter()
                            .map(|x| Token::new(x.tok, t.span))
                            .collect::<Rc<[Token]>>()
                    })
                    .collect();
                return self.one_of(texts, t.span);
            }
            _ => {}
        }
        match (written, digit) {
            // So a name built from an unknown page number (`\csname c@\page\endcsname`) meets its
            // definition on later lookups.
            (Some((TextClass::DIGIT, true)), _) => {
                let num = crate::engine::value::Num::range(0, crate::engine::value::MAX_INT);
                self.digits_in(num, t.span).pop().unwrap_or(t)
            }
            (Some((class, one)), _) => self.unknown_text(Unk::Class(class, one, None, &[]), t.span),
            (_, Some(c)) => self.written_digit(c, t.span),
            _ => t,
        }
    }

    pub(super) fn written_digit(&mut self, c: char, span: Span) -> Token {
        let digits = crate::engine::tex::unknown_number_chars(c).unwrap_or_default();
        let mut toks: Vec<Tok> = (digits.chars())
            .map(|d| Tok::Chr(d, self.catcodes.get(d)))
            .filter(|t| !matches!(t, Tok::Chr(_, Catcode::Other)))
            .collect();
        if toks.len() < digits.chars().count() {
            toks.push(Tok::Chr(c, Catcode::Other));
        }
        self.one_of(toks.into_iter().map(|t| Rc::from([Token::new(t, span)])).collect(), span)
    }

    pub fn tokenize(&mut self, text: &str) -> Vec<Token> {
        let mut mouth = Mouth::new(text, 0);
        let mut out = Vec::new();
        let Self { catcodes, out: analysis, .. } = self;
        while let Some(t) = mouth.next(catcodes, &mut analysis.interner) {
            out.push(t);
        }
        out
    }

    /// tex.web § 1215 `get_r_token`: it never looks inside a group, so `\edef~{…}` defines nothing
    /// here.
    pub fn read_r_token(&mut self) -> Option<Sym> {
        self.skip_spaces();
        let mut t = self.next_token()?;
        if let Some(members) = self.one_of_members(t)
            && let Some(names) = members
                .iter()
                .map(|m| match **m {
                    [n @ Token { tok: Tok::Cs(_) | Tok::Chr(_, Catcode::Active), .. }] => Some(n),
                    _ => None,
                })
                .collect::<Option<Vec<Token>>>()
        {
            let mut arm = None;
            let groups: Vec<Vec<usize>> = (0..names.len()).map(|i| vec![i]).collect();
            if self.split_one_of_groups(t, t.span, &groups, |_, i| {
                arm = Some(i);
                i < names.len()
            }) {
                t = Token { span: t.span, ..*arm.and_then(|i| names.get(i))? };
            }
        }
        if self.split_names_in(t, None) {
            t = self.next_token()?;
        }
        self.name_token = Some(t);
        match t.tok {
            Tok::Cs(sym) => {
                let kind = self.note_variable(sym, t.span);
                crate::analysis::observe::arg_type(
                    self,
                    t.span,
                    kind.map_or(crate::analysis::roles::Ty::Cs, |k| k.ty()),
                );
                Some(sym)
            }
            Tok::Chr(c, Catcode::Active) => Some(self.active_sym(c)),
            _ => {
                self.probe_scans(t, "cs");
                self.unread(t);
                self.diagnose(Code::MissingCs, t.span, "Missing control sequence inserted".into());
                Some(self.intern(&format!("{}inaccessible", crate::engine::tex::FROZEN)))
            }
        }
    }

    /// For an expl3 module function it is the first argument: `\prop_get:NnN` stores into a `tl`
    /// behind it.
    pub(crate) fn note_variable(&mut self, sym: Sym, at: Span) -> Option<crate::analysis::roles::VarKind> {
        let (by, _) = self.project_call.filter(|(_, first)| *first == at)?;
        let kind = crate::analysis::roles::VarKind::of_function(self.name(by))?;
        if !self.own_file(at.file) {
            return None;
        }
        if self.out.facts.vars.len() < self.cfg.limits.facts {
            self.out.facts.vars.push(crate::analysis::facts::VarUse { name: sym, kind, by, span: at });
        }
        Some(kind)
    }

    pub(crate) fn note_project_call(&mut self, sym: Sym, at: Span, first: Option<Span>) {
        if !self.own_file(at.file) {
            return;
        }
        let behind = || {
            let name = self.name(sym);
            crate::analysis::roles::VarKind::of_function(name)?;
            let reading = self.input.last().and_then(|f| match f {
                Frame::File { mouth, .. } => mouth.next_typed().filter(|next| next.file == at.file),
                _ => None,
            });
            if reading.is_some_and(|next| at.before(next.line, next.col)) && self.last_file == Some(at.file) {
                return reading;
            }
            Some(Span { col: at.col + crate::engine::source::columns(name) as u32 + 2, ..at })
        };
        if let Some(first) = first.or_else(behind) {
            self.project_call = Some((sym, first));
        }
    }

    pub fn read_cs(&mut self) -> Option<Sym> {
        self.skip_spaces();
        let t = self.next_token()?;
        self.note_shape(t.span, "{}");
        match t.tok {
            Tok::Cs(sym) => Some(sym),
            Tok::Chr(c, Catcode::Active) => Some(self.active_sym(c)),
            Tok::Chr(_, Catcode::Begin) => {
                let body = self.read_group_body();
                body.iter().find_map(Token::cs)
            }
            _ => {
                self.unread(t);
                None
            }
        }
    }

    pub fn read_text(&mut self) -> String {
        let raw = self.read_undelimited();
        let expanded = self.expand_for_value(&raw);
        text_of(&expanded, &self.out.interner)
    }

    pub fn text_of(&self, toks: &[Token]) -> String {
        text_of(toks, &self.out.interner)
    }

    /// One budget for the whole expansion, since nesting multiplies.
    pub fn expand_for_value(&self, toks: &[Token]) -> Vec<Token> {
        let budget = self.cfg.limits.expansion_tokens;
        let mut out = Vec::with_capacity(toks.len());
        let mut stack: Vec<(Rc<[Token]>, usize, u16)> = vec![(Rc::from(toks), 0, 0)];
        while let Some((source, position, depth)) = stack.last_mut() {
            let Some(token) = source.get(*position).copied() else {
                stack.pop();
                continue;
            };
            *position += 1;
            if out.len() >= budget {
                out.push(Token::new(Tok::Chr(crate::engine::tex::UNKNOWN_ANY, Catcode::Other), token.span));
                break;
            }
            match token.tok {
                Tok::Cs(sym) if *depth < MAX_VALUE_DEPTH => match self.env.meaning(sym) {
                    Meaning::Macro(m) if m.arity() == 0 && !m.replacement_text.is_empty() => {
                        let next = *depth + 1;
                        stack.push((m.replacement_text.rc(), 0, next));
                    }
                    _ => out.push(token),
                },
                _ => out.push(token),
            }
        }
        out
    }

    pub fn at_top_level(&self) -> bool {
        self.within.is_empty()
    }

    pub fn reads_value(&mut self, node: NodeId, toks: &[Token]) {
        // In meeting order. The set beside it keeps long walks linear.
        let (mut seen, mut met): (Vec<Sym>, crate::fixed::LookupSet<Sym>) = Default::default();
        let mut forming: Vec<Sym> = Vec::new();
        let mut stack: Vec<(Rc<[Token]>, u16)> = vec![(Rc::from(toks), 0)];
        while let Some((source, depth)) = stack.pop() {
            for (at, token) in source.iter().enumerate() {
                let sym = match token.tok {
                    Tok::Cs(sym) => sym,
                    Tok::Chr(c, Catcode::Active) => self.active_sym(c),
                    _ => continue,
                };
                if met.contains(&sym) && !forming.contains(&sym) {
                    continue;
                }
                let formed = match self.env.meaning(sym).prim() {
                    Some(Primitive::Csname) => {
                        if !forming.contains(&sym) {
                            forming.push(sym);
                        }
                        let rest = &source[at + 1..];
                        let end = rest.iter().position(
                            |t| matches!(t.tok, Tok::Cs(s) if self.env.meaning(s).prim() == Some(Primitive::Endcsname)),
                        );
                        end.map(|end| self.text_of(&rest[..end]))
                    }
                    _ => None,
                };
                if let Some(name) = formed.filter(|n| !n.is_empty()) {
                    let formed = self.intern(&name);
                    if met.insert(formed) {
                        seen.push(formed);
                    }
                }
                if met.contains(&sym) || seen.len() >= self.cfg.limits.expansion_tokens {
                    continue;
                }
                met.insert(sym);
                seen.push(sym);
                if let Meaning::Macro(m) = self.env.meaning(sym)
                    && depth < MAX_VALUE_DEPTH
                {
                    stack.push((m.replacement_text.rc(), depth + 1));
                }
            }
        }
        for sym in seen {
            self.reads_definition_of(node, sym);
            let storage = self.storage(sym);
            if storage != sym {
                self.reads_definition_of(node, storage);
            }
        }
    }

    pub fn read_equals(&mut self) {
        self.scan_optional_equals();
    }

    /// `level`: the skipped conditional's frame index. `kind`: its `\currentiftype` while the frame
    /// is not pushed yet.
    pub fn pass_text(&mut self, to_fi: bool, at: Span, level: usize, kind: Option<i8>) -> Option<(Primitive, Span)> {
        let scanner = std::mem::replace(&mut self.scanner, Scanner::Skipping);
        let kind = kind.or_else(|| self.conds.iter().rev().find(|c| c.at == at).and_then(|c| c.kind));
        let skipping = self.scratch.skipping.replace((self.position_span().line, kind));
        let id = self.scan_begin();
        // A lost `\fi` must not take a scan's skip out of its text.
        let body = self.scans.iter().rposition(|a| a.text).filter(|&j| !self.scans[j].list);
        let body = body.filter(|_| self.approximated || self.skip_unsure(at, level));
        let log = body.and_then(|_| self.skip_log.replace(Vec::new()));
        let found = self.pass_text_in(to_fi, at, level, body);
        if body.is_some() {
            let skipped = std::mem::replace(&mut self.skip_log, log).unwrap_or_default();
            if self.scan_stop.is_some() && self.scan_stop == body {
                self.unread_all(&skipped);
            }
            if let Some(log) = &mut self.skip_log {
                log.extend(skipped);
            }
        }
        self.scan_end(id);
        (self.scanner, self.scratch.skipping) = (scanner, skipping);
        found
    }

    pub(crate) fn note_test_gaps(&mut self, span: Span) {
        let now = (self.gaps_raised, self.scratch.approximations);
        let gaps = self.scratch.cond_gaps.entry((self.conds.len(), span)).or_insert(now);
        if *gaps != now {
            *gaps = crate::analysis::machine::UNSURE;
        }
    }

    pub(super) fn skip_unsure(&self, at: Span, level: usize) -> bool {
        let now = (self.gaps_raised, self.scratch.approximations);
        self.scratch.cond_gaps.get(&(level, at)).is_none_or(|&then| then != now)
    }

    /// tex.web §§ 498, 500: a `\fi` of a conditional the test left open ends that one.
    pub(crate) fn pass_outer(
        &mut self,
        to_fi: bool,
        at: Span,
        base: usize,
        kind: Option<i8>,
    ) -> Option<(Primitive, Span)> {
        loop {
            match self.pass_text(to_fi, at, base, kind)? {
                (Primitive::Fi, mark) if self.conds.len() > base => {
                    if let Some(inner) = self.conds.last() {
                        self.note_cond_mark(inner.at, mark, true);
                    }
                    self.pop_conditional();
                }
                (Primitive::Else | Primitive::Or, _) if self.conds.len() > base => {}
                found => return Some(found),
            }
        }
    }

    fn pass_list(&mut self, nesting: &mut CondDepth, to_fi: bool) -> Option<(Primitive, Span)> {
        let (toks, at) = self.list_run()?;
        let room = self.run_room();
        let (mut n, mut found) = (0, None);
        for &t in toks[at..].iter().take(room) {
            if !self.plain_read(t) || self.conditional_texts(t) {
                break;
            }
            n += 1;
            if let Some(log) = &mut self.skip_log {
                log.push(t);
            }
            match nesting.feed(self.skipped_prim(t)) {
                Some(Primitive::Fi) => found = Some((Primitive::Fi, t.span)),
                Some(kind) if !to_fi => found = Some((kind, t.span)),
                _ => continue,
            }
            break;
        }
        self.take_reads(&toks[at..at + n]);
        found
    }

    /// Where nothing bounds its kind it counts as no conditional, which the run reports.
    #[inline]
    fn skipped_prim(&mut self, t: Token) -> Option<Primitive> {
        let sym = self.name_of(t)?;
        let prim = self.env.skip_prim(sym);
        if CondDepth::role(prim) != 0 {
            if self.part_kind(sym, t.span, crate::engine::env::skip_role) {
                return self.env.skip_prim(sym);
            }
        } else if prim.is_none() && self.kind_open(t, sym) {
            self.assume_no_conditional(self.open_name(t, sym), t.span);
        }
        prim
    }

    pub(super) fn kind_open(&self, t: Token, sym: Sym) -> bool {
        let role = |m: &Meaning| crate::engine::env::skip_role(m) != 0;
        if self.out.interner.own(sym) && self.is_unknown_marker(sym) {
            return match self.one_of_nested(t) {
                super::explore::Nested::Open(inner) => inner.texts.iter().any(|text| !self.balanced(text)),
                super::explore::Nested::Again => false,
                super::explore::Nested::Deep => true,
                super::explore::Nested::No if self.is_unknown_name(sym) && self.env.peek(sym.0).is_some() => {
                    self.env.peek(sym.0).is_some_and(|b| b.may.is_none() && matches!(b.meaning, Meaning::Unknown))
                }
                super::explore::Nested::No => {
                    let kind = |m: &Meaning| role(m) || matches!(m, Meaning::Unknown);
                    let open = |&s: &Sym| self.env.peek(s.0).is_some_and(|b| kind(&b.meaning) || b.may.is_some());
                    self.token_class(t, false).cs.is_none_or(|cs| cs.iter().any(open))
                }
            };
        }
        match self.env.peek(sym.0) {
            Some(b) => b.may.is_none() && matches!(b.meaning, Meaning::Unknown),
            None if self.wild.is_empty() => false,
            None => {
                let family = self.wild.meanings(self.out.interner.name(sym), self.env.sets.meanings);
                family.is_none_or(|ms| ms.iter().any(role))
            }
        }
    }

    fn open_name(&self, t: Token, sym: Sym) -> Sym {
        let super::explore::Nested::Open(inner) = self.one_of_nested(t) else { return sym };
        let mut held = inner.texts.iter().flat_map(|text| text.iter()).filter_map(|&x| Some((x, self.name_of(x)?)));
        held.find(|&(x, name)| self.kind_open(x, name)).map_or(sym, |(x, name)| self.open_name(x, name))
    }

    /// Repetitions are excluded, since their texts have no end.
    fn conditional_texts(&self, t: Token) -> bool {
        let open = |x: Token| self.name_of(x).is_some_and(|sym| self.kind_open(x, sym));
        if !t.cs().is_some_and(|sym| self.out.interner.own(sym) && self.is_unknown_marker(sym)) || !open(t) {
            return false;
        }
        let super::explore::Nested::Open(inner) = self.one_of_nested(t) else { return false };
        let known = |x: Token| x.tok != t.tok && (!open(x) || self.conditional_texts(x));
        inner.texts.iter().all(|text| text.iter().all(|&x| known(x)))
    }

    // One row per name, since every later skip rests on the same.
    #[cold]
    pub(super) fn assume_no_conditional(&mut self, sym: Sym, span: Span) {
        self.approximated = true;
        let named = !self.is_unknown_marker(sym) && self.env.peek(sym.0).is_some();
        let (sym, what) = match named {
            true => (sym, self.out.interner.cs(sym).to_string()),
            false => (self.unknown, "unknown text, or a name it may have defined,".to_string()),
        };
        let message =
            format!("{what} may hold a conditional, `\\else`, `\\or` or `\\fi`, and is skipped as if it held none");
        self.note_gap_with(Code::UnknownKind, sym, span, message);
    }

    pub(crate) fn cond_prim(&self, t: Token) -> Option<Primitive> {
        self.env.skip_prim(self.name_of(t)?)
    }

    /// `None` where the meanings `t` may have disagree. Lookaheads and shortcuts must ask this, not
    /// one meaning.
    pub(crate) fn sure_prim(&self, t: Token) -> Option<Option<Primitive>> {
        let Some(sym) = self.name_of(t) else { return Some(None) };
        let prim = self.env.skip_prim(sym);
        let open = match CondDepth::role(prim) {
            0 => prim.is_none() && self.kind_open(t, sym),
            _ => self.env.apart(sym, crate::engine::env::skip_role),
        };
        (!open).then_some(prim)
    }

    fn skipped_end(&self, j: usize) -> bool {
        let mut open = self.scans[j].depth;
        self.skip_log.iter().flatten().any(|t| match t.tok {
            Tok::Chr(_, Catcode::Begin) => {
                open += 1;
                false
            }
            Tok::Chr(_, Catcode::End) if open == 0 => true,
            Tok::Chr(_, Catcode::End) => {
                open -= 1;
                false
            }
            _ => false,
        })
    }

    /// Without the `}` in the skipped text a later macro may end the body (`\iffalse{\fi}`).
    pub(super) fn pass_text_in(
        &mut self,
        to_fi: bool,
        at: Span,
        level: usize,
        mut body: Option<usize>,
    ) -> Option<(Primitive, Span)> {
        let mut nesting = CondDepth::default();
        loop {
            if let Some(scan) = body.filter(|&j| self.text_levels() < self.scans[j].base) {
                body = None;
                if self.skipped_end(scan) {
                    let name = self.out.short_name(at.file).to_string();
                    let message = format!(
                        "skipping a conditional begun at {name}:{} after an approximation ran past the text it stands in, which is taken as unknown text",
                        at.line
                    );
                    self.diagnose(Code::UndecidedCondition, at, message);
                    self.scan_stop = Some(scan);
                    return None;
                }
            }
            if let Some(found) = self.pass_list(&mut nesting, to_fi) {
                return Some(found);
            }
            if body.is_some_and(|j| self.text_levels() < self.scans[j].base) {
                continue;
            }
            let Some(t) = self.next_token() else {
                // tex.web §§ 336, 362.
                if !std::mem::take(&mut self.scratch.skip_ended) {
                    break;
                }
                let end = self.position_span();
                if nesting.feed(Some(Primitive::Fi)).is_some() {
                    return Some((Primitive::Fi, end));
                }
                // Past an approximation the skipped levels may not exist, so the skip ends with the
                // file.
                let home = matches!(self.input.last(), Some(Frame::File { conds, .. }) if level >= *conds);
                if home && self.skip_unsure(at, level) {
                    let name = self.out.short_name(at.file).to_string();
                    self.diagnose(Code::UnbalancedConditional,
                        end,
                        format!(
                            "skipping a conditional begun at {name}:{} after an approximation reached the end of the file it began in. The {} conditional(s) its skipped text opened are assumed to end there too",
                            at.line, nesting.0 + 1
                        ),
                    );
                    return Some((Primitive::Fi, end));
                }
                self.end_input_frame();
                continue;
            };
            if self.conditional_texts(t) && self.needed(true, |m| m.split_one_of(t)) {
                continue;
            }
            if let Some(log) = &mut self.skip_log {
                log.push(t);
            }
            // tex.web § 336. Without a marker the skip is deliberate (comment.sty).
            if self.last_file.is_some_and(|f| f != at.file) && self.skip_unsure(at, level) {
                self.unread(t);
                let ends = self.may_refute(at) && self.own_file(t.span.file);
                let name = self.out.short_name(at.file).to_string();
                let on = if ends { "it ends there" } else { "both its end there and the skip on are analyzed" };
                self.diagnose(
                    Code::ConditionalCrossesFile,
                    t.span,
                    format!("skipping a conditional begun at {name}:{} reached another file's text. {on}", at.line),
                );
                if ends {
                    return Some((Primitive::Fi, t.span));
                }
                let nested = u8::try_from(nesting.0).unwrap_or(u8::MAX);
                let marker = self.intern(&format!("\u{2}skip crossing:{nested}:{to_fi}"));
                let meaning = Meaning::Primitive(Primitive::SkipCrossing { nested, to_fi });
                self.env.set(marker, crate::engine::env::Binding::builtin(meaning), true);
                self.unread(Token::new(Tok::Cs(marker), t.span));
                return Some((Primitive::Fi, t.span));
            }
            match nesting.feed(self.skipped_prim(t)) {
                Some(Primitive::Fi) => return Some((Primitive::Fi, t.span)),
                Some(kind) if !to_fi => return Some((kind, t.span)),
                _ => {}
            }
        }
        self.diagnose(Code::UnterminatedConditional, at, "no matching \\fi before the input ends".into());
        None
    }
}
