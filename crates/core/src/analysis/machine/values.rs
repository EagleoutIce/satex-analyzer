//! Tokenizing, reading values, skipping conditional text.

use super::*;
use crate::engine::tex::LineState;

/// Deep enough for the `\@currname`-style indirections packages use.
const MAX_VALUE_DEPTH: u16 = 16;

impl<'a> Machine<'a> {
    /// Tokenize a string under the current catcodes, every token at `at`, so synthesized material keeps a real position.
    pub fn tokenize_at(&mut self, text: &str, at: Span) -> Vec<Token> {
        let mut tokens = self.tokenize(text);
        for token in &mut tokens {
            token.span = at;
        }
        tokens
    }

    /// Text a run wrote, read as a file's text reads (unknown text and numbers in intervals), its tokens at `at`.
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

    /// One string Lua printed, read as LuaTeX's `textoken.w` reads it. `tex.print` (`line`) makes it a line of its own,
    /// without `\endlinechar` where it is the `last` the chunk prints (LuaTeX manual, "print"). `tex.sprint` goes on in
    /// `state`, the line's so far, and starts none.
    pub(crate) fn tokenize_printed(&mut self, text: &str, line: bool, last: bool, state: &mut LineState) -> Vec<Token> {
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

    /// One line as the engine reads it from a file: `\endlinechar` appended, the line starting in state N.
    /// `columns`: `at` is the line's start in a file, each token stands at its column.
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

    /// A token the mouth read from a file, line or `\scantokens` pseudo file: written text of a known class
    /// (`written`) reads back as that class, an unknown digit (`digit`) as [`Machine::written_digit`].
    pub(super) fn read_back(
        &mut self,
        t: Token,
        written: Option<(TextClass, bool)>,
        (digit, number): (Option<char>, Option<(i64, i64)>),
    ) -> Token {
        // A number written in an interval (a join of runs wrote 40 and 41) is a number of its own in it, one per read.
        match (written, number) {
            (Some(_), Some((lo, hi))) => {
                return self.digits_in(crate::engine::value::Num::range(lo, hi), t.span).pop().unwrap_or(t);
            }
            // Its digits of other categories (an active `1`) spell as they read now, while few, else unknown text.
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
            // Digits written of an unknown number (a page in the `.aux`) are a number of their own, one per read.
            // A name built from it (`\csname c@\page\endcsname`) is that number's name, so later lookups meet its definition.
            (Some((TextClass::DIGIT, true)), _) => {
                let num = crate::engine::value::Num::range(0, crate::engine::value::MAX_INT);
                self.digits_in(num, t.span).pop().unwrap_or(t)
            }
            (Some((class, one)), _) => self.unknown_text(Unk::Class(class, one, None, &[]), t.span),
            (_, Some(c)) => self.written_digit(c, t.span),
            _ => t,
        }
    }

    /// Category 12: one of the digits of another category, each as it reads (tex.web § 343), or the unknown digit if still 12.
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

    /// The ⟨control sequence⟩ a TeX assignment defines. `get_r_token` (tex.web § 1215) skips spaces and takes one token.
    /// Unlike a LaTeX macro argument it never looks inside a group, so `\edef~{…}` defines nothing here.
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
                // tex.web § 1215: the definition is of a name nothing calls.
                self.diagnose(Severity::Warning, "missing-cs", t.span, "Missing control sequence inserted".into());
                Some(self.intern(&format!("{}inaccessible", crate::engine::tex::FROZEN)))
            }
        }
    }

    /// TeX defines or sets the name `sym` read at `at`: the variable of an expl3 module function where it is the first
    /// argument of the project's last call. `\prop_get:NnN` stores into a `tl` behind it, and library names are not looked at.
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

    /// Keeps the project's call of `sym` at `at` and where its first argument stands. `\seq_set_split:Nnn` reads none
    /// itself but hands them on: the first is then what the file holds next, in a macro's text the token one blank
    /// behind the name.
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
            Some(Span { col: at.col + name.chars().count() as u32 + 2, ..at })
        };
        if let Some(first) = first.or_else(behind) {
            self.project_call = Some((sym, first));
        }
    }

    /// A control sequence argument: `\foo`, or `{\foo}` as LaTeX writes it.
    pub fn read_cs(&mut self) -> Option<Sym> {
        self.skip_spaces();
        let t = self.next_token()?;
        // `\newcommand\foo` and `\newcommand{\foo}` are the same argument.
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

    /// Expand parameterless macros, so `\usepackage{\mypackages}` yields its text and `\edef` stores what TeX stores.
    ///
    /// Iterative, with one budget for the whole expansion: nesting multiplies, so a per-level cap would not bound it.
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

    /// Whether the token being executed was read from a file, not produced by an expansion.
    pub fn at_top_level(&self) -> bool {
        self.within.is_empty()
    }

    /// Make `node` depend on every name the expansion of `toks` meets, expanded or left in place:
    /// `\message{\thefoo}` reads `\thefoo` and the counter under it.
    pub fn reads_value(&mut self, node: NodeId, toks: &[Token]) {
        // In meeting order, with a set beside it: a long walk was quadratic.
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

    /// Skip the text of an arm not taken (tex.web § 494): nested conditionals are counted, nothing is executed.
    /// Stops at `\fi`, and at `\else`/`\or` unless `to_fi`. Returns the primitive that ended the skip.
    /// `level`: the skipped conditional's frame index, where it stands or will stand. `kind`: its `\currentiftype`
    /// while its frame is not pushed yet.
    pub fn pass_text(&mut self, to_fi: bool, at: Span, level: usize, kind: Option<i8>) -> Option<(Primitive, Span)> {
        let scanner = std::mem::replace(&mut self.scanner, Scanner::Skipping);
        let kind = kind.or_else(|| self.conds.iter().rev().find(|c| c.at == at).and_then(|c| c.kind));
        let skipping = self.scratch.skipping.replace((self.position_span().line, kind));
        let id = self.scan_begin();
        // Past an approximation a skip may have lost its `\fi` to a call: in a scan of text it stays in that text.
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

    /// The approximations made before the test of the conditional at `span`, whose frame comes next: a skip of its text
    /// is TeX's own while none follows ([`Machine::skip_unsure`]). The fast tier's; `conditional` does the same.
    pub(crate) fn note_test_gaps(&mut self, span: Span) {
        let now = (self.gaps_raised, self.scratch.approximations);
        let gaps = self.scratch.cond_gaps.entry((self.conds.len(), span)).or_insert(now);
        if *gaps != now {
            *gaps = crate::analysis::machine::UNSURE;
        }
    }

    /// Whether satex approximated since the test of the conditional at `at` on `level` was read: its skipped text may
    /// then differ from TeX's. No record: unsure.
    pub(super) fn skip_unsure(&self, at: Span, level: usize) -> bool {
        let now = (self.gaps_raised, self.scratch.approximations);
        self.scratch.cond_gaps.get(&(level, at)).is_none_or(|&then| then != now)
    }

    /// [`Self::pass_text`] for a conditional whose test left conditionals open above it (tex.web § 498).
    /// tex.web § 500: while it skips, a `\fi` of one of those ends that one, and its `\or` or `\else` is passed over.
    /// `base`: the condition stack depth before the conditional was read.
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

    /// [`Self::pass_text_in`] over the plain reads of the token list on top ([`Machine::list_run`]) up to a budget check
    /// ([`Machine::run_room`]), or to the `\fi`, `\else` or `\or` ending the skip. `None`: none of them, the skip goes on.
    fn pass_list(&mut self, nesting: &mut CondDepth, to_fi: bool) -> Option<(Primitive, Span)> {
        let (toks, at) = self.list_run()?;
        let room = self.run_room();
        // The reads are taken at once where the run stops.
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

    /// [`Machine::cond_prim`] of a token being skipped, a path per kind where a join left it several. Where nothing known
    /// bounds its kind it is taken for no conditional, and the run says so ([`Machine::kind_open`]).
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

    /// Whether `t`, by the name `sym`, may be a conditional, `\else`, `\or` or `\fi` (tex.web § 494) or, as unknown text,
    /// hold one unbalanced, though no meaning known of it is one.
    pub(super) fn kind_open(&self, t: Token, sym: Sym) -> bool {
        let role = |m: &Meaning| crate::engine::env::skip_role(m) != 0;
        if self.out.interner.own(sym) && self.is_unknown_marker(sym) {
            return match self.one_of_nested(t) {
                super::explore::Nested::Open(inner) => inner.texts.iter().any(|text| !self.balanced(text)),
                super::explore::Nested::Again => false,
                super::explore::Nested::Deep => true,
                // A name built from unknown text may have a known meaning.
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
            // A name an unknown one may have been when it was defined.
            None if self.wild.is_empty() => false,
            None => {
                let family = self.wild.meanings(self.out.interner.name(sym), self.env.sets.meanings);
                family.is_none_or(|ms| ms.iter().any(role))
            }
        }
    }

    /// The name whose kind is open in the texts `t` stands for, `sym` where none is named.
    fn open_name(&self, t: Token, sym: Sym) -> Sym {
        let super::explore::Nested::Open(inner) = self.one_of_nested(t) else { return sym };
        let mut held = inner.texts.iter().flat_map(|text| text.iter()).filter_map(|&x| Some((x, self.name_of(x)?)));
        held.find(|&(x, name)| self.kind_open(x, name)).map_or(sym, |(x, name)| self.open_name(x, name))
    }

    /// Whether `t` stands for one of several texts, a part of a conditional in one and the kind of every name in them known.
    /// Not a repetition: its texts have no end.
    fn conditional_texts(&self, t: Token) -> bool {
        let open = |x: Token| self.name_of(x).is_some_and(|sym| self.kind_open(x, sym));
        if !t.cs().is_some_and(|sym| self.out.interner.own(sym) && self.is_unknown_marker(sym)) || !open(t) {
            return false;
        }
        let super::explore::Nested::Open(inner) = self.one_of_nested(t) else { return false };
        let known = |x: Token| x.tok != t.tok && (!open(x) || self.conditional_texts(x));
        inner.texts.iter().all(|text| text.iter().all(|&x| known(x)))
    }

    /// Skipped text holds a name of any meaning (one row per name, as every later skip rests on the same), or unknown text
    /// or a name such text may have defined (one row for all).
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
        self.note_gap_with("unknown-kind", sym, span, Severity::Assumption, message);
    }

    /// What skipped text sees of `t` (tex.web § 494): only what names a meaning, by [`Env::skip_prim`].
    pub(crate) fn cond_prim(&self, t: Token) -> Option<Primitive> {
        self.env.skip_prim(self.name_of(t)?)
    }

    /// [`Machine::cond_prim`] where every meaning `t` may have agrees on it, `None` where one may open or close a
    /// conditional and another not. What looks ahead or takes a shortcut asks this.
    pub(crate) fn sure_prim(&self, t: Token) -> Option<Option<Primitive>> {
        let Some(sym) = self.name_of(t) else { return Some(None) };
        let prim = self.env.skip_prim(sym);
        let open = match CondDepth::role(prim) {
            0 => prim.is_none() && self.kind_open(t, sym),
            _ => self.env.apart(sym, crate::engine::env::skip_role),
        };
        (!open).then_some(prim)
    }

    /// Whether the text a skip passed holds the `}` that ends the body scan `j`.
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

    /// Skipping expands nothing, so it reads only the input stack or a file, and no token budget cuts it short.
    /// `body`: the body scan it stays in. Where it passes that body's `}` and leaves the lists it began in, the scan ends
    /// in unknown text. Without the `}`, a later macro may end the body (`\iffalse{\fi}`).
    pub(super) fn pass_text_in(
        &mut self,
        to_fi: bool,
        at: Span,
        level: usize,
        mut body: Option<usize>,
    ) -> Option<(Primitive, Span)> {
        let mut nesting = CondDepth::default();
        loop {
            // Decided once, where the skip leaves the lists.
            if let Some(scan) = body.filter(|&j| self.text_levels() < self.scans[j].base) {
                body = None;
                if self.skipped_end(scan) {
                    let name = self.out.short_name(at.file).to_string();
                    let message = format!(
                        "skipping a conditional begun at {name}:{} after an approximation ran past the text it stands in, which is taken as unknown text",
                        at.line
                    );
                    self.diagnose(Severity::Assumption, "undecided-condition", at, message);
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
                // tex.web §§ 336, 362: a file ending inside skipped text is closed and `\fi` inserted. That ends this skip
                // or one nested level; the rest is skipped in the file below.
                if !std::mem::take(&mut self.scratch.skip_ended) {
                    break;
                }
                let end = self.position_span();
                if nesting.feed(Some(Primitive::Fi)).is_some() {
                    return Some((Primitive::Fi, end));
                }
                // The conditional began in this file, which ends its level ([`Machine::balance_conditionals`]).
                // Past an approximation its skipped levels may be none, so the skip ends with the file.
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
            // TeX skips one of the texts, whose `\or`, `\else` and `\fi` count (tex.web § 494): a path per text.
            if self.conditional_texts(t) && self.needed(true, |m| m.split_one_of(t)) {
                continue;
            }
            if let Some(log) = &mut self.skip_log {
                log.push(t);
            }
            // A skip entering another file past an approximation ends here, as if `\fi` were inserted (tex.web § 336).
            // A marker forks the path skipping on. Without one it is a deliberate skip (comment.sty).
            if self.last_file.is_some_and(|f| f != at.file) && self.skip_unsure(at, level) {
                self.unread(t);
                // A library conditional skipping into the document's text is no run of it (`analysis.assume_compiles`).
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
            match nesting.feed(self.skipped_prim(t)) {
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
