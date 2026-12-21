//! Tokenizing, reading values, skipping conditional text.

use super::*;

impl<'a> Machine<'a> {
    /// Tokenize a string under the current catcodes, attributing every token
    /// to `at` so that synthesized material keeps a real source position.
    pub fn tokenize_at(&mut self, text: &str, at: Span) -> Vec<Token> {
        let mut tokens = self.tokenize(text);
        for token in &mut tokens {
            token.span = at;
        }
        tokens
    }

    /// Text a run wrote, read as a file's text reads (unknown text and numbers
    /// in intervals of their class), its tokens at `at`.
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

    /// One line as the engine reads it from a file: the current
    /// `\endlinechar` is appended, and the line starts in state N.
    pub fn tokenize_line_at(&mut self, text: &str, at: Span) -> Vec<Token> {
        let text = format!("{text}\n");
        let mut mouth = Mouth::new(&text, 0);
        let mut out = Vec::new();
        while let Some(mut t) = mouth.next_with(&self.catcodes, &mut self.out.interner, self.end_line) {
            t.span = at;
            out.push(self.read_back(t, mouth.written.take(), (mouth.digit.take(), mouth.number.take())));
        }
        out
    }

    /// A token the mouth read from a file, a line or a `\scantokens` pseudo
    /// file: text the run wrote of a known class (`written`) reads back as
    /// that class, an unknown digit (`digit`) as [`Machine::written_digit`].
    pub(super) fn read_back(
        &mut self,
        t: Token,
        written: Option<(TextClass, bool)>,
        (digit, number): (Option<char>, Option<(i64, i64)>),
    ) -> Token {
        // A number a run wrote in an interval (a join of runs that wrote 40
        // and 41): a number of its own in that interval, one per read.
        match (written, number) {
            (Some(_), Some((lo, hi))) => {
                return self.digits_in(crate::engine::value::Num::range(lo, hi), t.span).pop().unwrap_or(t);
            }
            // Its digits of other categories now (an active `1`): each spelling
            // as it reads now, while they are few, else unknown text.
            (None, Some((lo, hi))) if hi - lo < i64::from(self.cfg.limits.meaning_set) => {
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
            // Digits a run wrote of a number it did not know (a page in the `.aux`): a number
            // of its own, one per read. A name built from it (`\csname c@\page\endcsname`)
            // is then that number's name, so a definition under it meets later lookups.
            (Some((TextClass::DIGIT, true)), _) => {
                let num = crate::engine::value::Num::range(0, crate::engine::value::MAX_INT);
                self.digits_in(num, t.span).pop().unwrap_or(t)
            }
            (Some((class, one)), _) => self.unknown_text(Unk::Class(class, one, None, &[]), t.span),
            (_, Some(c)) => self.written_digit(c, t.span),
            _ => t,
        }
    }

    /// category 12: one of the digits of another category now, each as it
    /// reads (tex.web § 343), or the unknown digit for those still 12.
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

    /// Tokenize a string under the current catcodes.
    pub fn tokenize(&mut self, text: &str) -> Vec<Token> {
        let mut mouth = Mouth::new(text, 0);
        let mut out = Vec::new();
        let Self { catcodes, out: analysis, .. } = self;
        while let Some(t) = mouth.next(catcodes, &mut analysis.interner) {
            out.push(t);
        }
        out
    }

    /// The ⟨control sequence⟩ a TeX assignment defines.  `get_r_token`
    /// (tex.web § 1215) skips spaces and takes one token, which has to be a
    /// control sequence. Unlike a LaTeX macro argument it never looks inside
    /// a group, so `\edef~{…}` on an active character defines nothing here
    /// rather than the first name the group happens to contain.
    pub fn read_r_token(&mut self) -> Option<Sym> {
        self.skip_spaces();
        let mut t = self.next_token()?;
        // One of several names: a path per name.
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
        self.name_token = Some(t);
        match t.tok {
            Tok::Cs(sym) => {
                // A name an expl3 module function defines is a variable of that module. In the
                // project's text, only the first argument of the function it called on it is:
                // `\prop_get:NnN` stores into a `tl`. Library text records neither (`arg_type`
                // keeps the project's types only), so its names are not looked at.
                let own = self.own_file(t.span.file);
                let kind = |f: Sym| Some((crate::analysis::roles::VarKind::of_function(self.name(f))?, f));
                let var = self.project_call.filter(|(_, at)| own && *at == t.span).and_then(|(f, _)| kind(f));
                crate::analysis::observe::arg_type(
                    self,
                    t.span,
                    var.map_or(crate::analysis::roles::Ty::Cs, |(k, _)| crate::analysis::roles::Ty::Var(k)),
                );
                if let Some((kind, by)) = var
                    && own
                    && self.out.facts.vars.len() < self.cfg.limits.facts
                {
                    self.out.facts.vars.push(crate::analysis::facts::VarUse { name: sym, kind, by, span: t.span });
                }
                Some(sym)
            }
            Tok::Chr(c, Catcode::Active) => Some(self.active_sym(c)),
            _ => {
                self.probe_scans(t, "cs");
                self.unread(t);
                // tex.web § 1215: the definition is of a name nothing calls.
                self.diagnose(Severity::Warning, "missing-cs", t.span, "Missing control sequence inserted".into());
                Some(self.intern(&format!("{}inaccessible", crate::engine::tex::FROZEN)))
            }
        }
    }

    /// A control sequence argument: `\foo`, or `{\foo}` as LaTeX writes it.
    pub fn read_cs(&mut self) -> Option<Sym> {
        self.skip_spaces();
        let t = self.next_token()?;
        // A control sequence argument: `\newcommand\foo` and
        // `\newcommand{\foo}` are the same argument, written two ways.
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

    /// An argument read for its text value: names, options, file names.
    pub fn read_text(&mut self) -> String {
        let raw = self.read_undelimited();
        let expanded = self.expand_for_value(&raw);
        text_of(&expanded, &self.out.interner)
    }

    pub fn text_of(&self, toks: &[Token]) -> String {
        text_of(toks, &self.out.interner)
    }

    /// Expand parameterless macros so that `\usepackage{\mypackages}` and
    /// `\csname\@currname\endcsname` yield their text, and so that `\edef`
    /// stores what it would really store.
    ///
    /// Iterative, with one budget shared by the whole expansion: nesting
    /// multiplies, so a per-level cap would not bound anything.
    pub fn expand_for_value(&self, toks: &[Token]) -> Vec<Token> {
        /// Deep enough for the `\@currname`-style indirections packages use.
        const MAX_VALUE_DEPTH: u16 = 16;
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
                // What is cut is unknown, not absent.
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

    /// Whether the token being executed was read from a file rather than
    /// produced by an expansion.
    pub fn at_top_level(&self) -> bool {
        self.within.is_empty()
    }

    /// Make `node` depend on every name the expansion of `toks` meets, the
    /// ones [`Machine::expand_for_value`] expands and the ones it leaves in
    /// place: `\message{\thefoo}` reads `\thefoo` and the counter under it.
    pub fn reads_value(&mut self, node: NodeId, toks: &[Token]) {
        const MAX_VALUE_DEPTH: u16 = 16;
        // In meeting order (the edges' order), with a set beside it: a long walk was quadratic.
        let (mut seen, mut met): (Vec<Sym>, crate::fixed::LookupSet<Sym>) = Default::default();
        // The names that mean `\csname`: met again, they form another name.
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
                // A name formed from characters: `\csname c@foo\endcsname`.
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
            // `\the\mycount` reads the register `\mycount` names.
            let storage = self.storage(sym);
            if storage != sym {
                self.reads_definition_of(node, storage);
            }
        }
    }

    /// tex.web § 405: blanks and an `=` read with expansion.
    pub fn read_equals(&mut self) {
        self.scan_optional_equals();
    }

    /// Skip the text of an arm that is not taken, as `pass_text` does
    /// (tex.web § 494): nested conditionals are counted, nothing is executed.
    /// Stops at `\fi`, and at `\else`/`\or` unless `to_fi`. Returns the
    /// primitive that ended the skip.
    /// `level` is the skipped conditional's frame's index on the stack,
    /// where it stands or, not pushed yet, will stand.
    /// `kind` is its `\currentiftype` while its frame is not pushed yet.
    pub fn pass_text(&mut self, to_fi: bool, at: Span, level: usize, kind: Option<i8>) -> Option<(Primitive, Span)> {
        let scanner = std::mem::replace(&mut self.scanner, Scanner::Skipping);
        let kind = kind.or_else(|| self.conds.iter().rev().find(|c| c.at == at).and_then(|c| c.kind));
        let skipping = self.scratch.skipping.replace((self.position_span().line, kind));
        let id = self.scan_begin();
        let found = self.pass_text_in(to_fi, at, level);
        self.scan_end(id);
        (self.scanner, self.scratch.skipping) = (scanner, skipping);
        found
    }

    /// Whether satex approximated since the test of the conditional at `at`
    /// on `level` was read: what its skipped text holds may then not be
    /// TeX's. No record: unsure.
    pub(super) fn skip_unsure(&self, at: Span, level: usize) -> bool {
        let now = (self.gaps_raised, self.scratch.approximations);
        self.scratch.cond_gaps.get(&(level, at)).is_none_or(|&then| then != now)
    }

    /// [`Self::pass_text`] for a conditional whose own test left conditionals
    /// open above it (tex.web § 498).  tex.web § 500: while it skips, a `\fi`
    /// of one of those ends that one and the skip goes on, and an `\or` or
    /// `\else` of one is passed over.  `base` is how deep the condition stack
    /// was before the conditional was read.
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

    /// [`Self::pass_text_in`] over the plain reads of the token list on top
    /// ([`Machine::list_run`]) up to a budget check or pause ([`Machine::run_room`]), or up
    /// to the `\fi`, `\else` or `\or` the skip ends at. `None`: none of them, the skip goes on.
    fn pass_list(&mut self, nesting: &mut CondDepth, to_fi: bool) -> Option<(Primitive, Span)> {
        let (toks, at) = self.list_run()?;
        let room = self.run_room();
        // The reads are taken at once where the run stops.
        let (mut n, mut found) = (0, None);
        for &t in toks[at..].iter().take(room) {
            if !self.plain_read(t) {
                break;
            }
            n += 1;
            if let Some(log) = &mut self.skip_log {
                log.push(t);
            }
            match nesting.feed(self.cond_prim(t)) {
                Some(Primitive::Fi) => found = Some((Primitive::Fi, t.span)),
                Some(kind) if !to_fi => found = Some((kind, t.span)),
                _ => continue,
            }
            break;
        }
        self.take_reads(&toks[at..at + n]);
        found
    }

    /// What skipped text sees of `t` (tex.web § 494): only control
    /// sequences, by [`Env::skip_prim`].
    pub(crate) fn cond_prim(&self, t: Token) -> Option<Primitive> {
        let Tok::Cs(sym) = t.tok else { return None };
        self.env.skip_prim(sym)
    }

    /// Skipping holds and expands nothing, so it reads only what the input
    /// stack holds or a file, and no token budget cuts it short.
    pub(super) fn pass_text_in(&mut self, to_fi: bool, at: Span, level: usize) -> Option<(Primitive, Span)> {
        let mut nesting = CondDepth::default();
        loop {
            if let Some(found) = self.pass_list(&mut nesting, to_fi) {
                return Some(found);
            }
            let Some(t) = self.next_token() else {
                // tex.web §§ 336, 362: a file that ends inside skipped text is
                // closed and `\fi` inserted. It ends this skip or one nested
                // level; the rest is skipped on in the file below.
                if !std::mem::take(&mut self.scratch.skip_ended) {
                    break;
                }
                let end = self.position_span();
                if nesting.feed(Some(Primitive::Fi)).is_some() {
                    return Some((Primitive::Fi, end));
                }
                // The conditional began in this file, which ends its level
                // ([`Machine::balance_conditionals`]). Past an approximation
                // the levels its skipped text opened may be none, so the
                // skip ends with the file, never reading on through the rest.
                let home = matches!(self.input.last(), Some(Frame::File { conds, .. }) if level >= *conds);
                if home && self.skip_unsure(at, level) {
                    let name = self.out.short_name(at.file).to_string();
                    self.diagnose(
                        Severity::Assumption,
                        "unbalanced-conditional",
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
            if let Some(log) = &mut self.skip_log {
                log.push(t);
            }
            // A skip crossing into another file past an approximation ends here, as if
            // `\fi` were inserted (tex.web § 336); a marker forks the path
            // skipping on. Without one it is a deliberate skip (comment.sty).
            if self.last_file.is_some_and(|f| f != at.file) && self.skip_unsure(at, level) {
                self.unread(t);
                // A library conditional skipping on into the document's text
                // is no run of it (`analysis.assume_compiles`): it ends here.
                let ends = self.may_refute(at) && self.own_file(t.span.file);
                let name = self.out.short_name(at.file).to_string();
                let on = if ends { "it ends there" } else { "both its end there and the skip on are analyzed" };
                self.diagnose(
                    Severity::Imprecision,
                    "conditional-crosses-file",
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
            match nesting.feed(self.cond_prim(t)) {
                Some(Primitive::Fi) => return Some((Primitive::Fi, t.span)),
                Some(kind) if !to_fi => return Some((kind, t.span)),
                _ => {}
            }
        }
        self.diagnose(
            Severity::Unsupported,
            "unterminated-conditional",
            at,
            "no matching \\fi before the input ends".into(),
        );
        None
    }
}
