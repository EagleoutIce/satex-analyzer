//! Expanding once, producing text, \the, \meaning and \csname.

use super::*;

impl Machine<'_> {
    /// One step of expansion, as `\expandafter` asks: an unexpandable token stays (tex.web § 367).
    pub(crate) fn expand_once(&mut self) {
        let Some(token) = self.next_token() else { return };
        let cs = match token.tok {
            Tok::Cs(sym) => Some(sym),
            _ => self.active_cs(token),
        };
        match cs {
            Some(sym) if self.expandable(sym) && !self.read_noexpanded(token) => {
                // read again to be expanded: one step, as in TeX
                self.step_read(token);
            }
            // An unknown meaning may expand to anything, unless a join left only non-expanding meanings.
            Some(sym)
                if matches!(self.env.meaning(sym), Meaning::Unknown)
                    && !self.is_unknown_marker(sym)
                    && !self.read_noexpanded(token)
                    && !self.joined_unexpandable(sym) =>
            {
                // Meanings besides plain macros: a path per meaning.
                if self.joined_texts(sym).is_none() && self.split_meaning(sym, token.span) {
                    self.unread(token);
                    return self.expand_once();
                }
                let unknown = self.one_of_texts(sym, token.span);
                self.unread(unknown);
            }
            // One of several texts: its first token expands on a path per text.
            _ if !self.characters_in_a_paragraph(token) && self.split_one_of(token) => self.expand_once(),
            // Typed text may hold an expanding name: its first token may expand to anything.
            Some(sym)
                if self.is_unknown_marker(sym)
                    && self.typed_shape(token).is_some()
                    && self.typed_text_expands(token)
                    && !self.read_noexpanded(token) =>
            {
                let unknown = self.unknown_text(Unk::Any, token.span);
                self.unread(unknown);
            }
            Some(sym) if matches!(self.env.meaning(sym), Meaning::Undefined) && !self.may_be_defined(sym) => {
                self.undefined(sym, token.span, true)
            }
            _ => self.unread(token),
        }
    }

    /// One expansion of an unknown name: the texts of the parameterless macros a join left it as one of, in a token,
    /// else unknown text.
    pub(crate) fn one_of_texts(&mut self, sym: Sym, span: Span) -> Token {
        // It uses each definition a join left the name.
        self.reference(sym, span);
        match self.joined_texts(sym) {
            Some(texts) => {
                self.scratch.owning = Some((sym, self.env.stamp_of(sym)));
                let t = self.one_of(texts, span);
                self.scratch.owning = None;
                t
            }
            None => self.unknown_text(Unk::Any, span),
        }
    }

    /// The texts of the parameterless macros a join left `sym`; `None` where it may mean anything else.
    pub(crate) fn joined_texts(&self, sym: Sym) -> Option<Vec<Rc<[Token]>>> {
        let may = self.env.slot(sym)?.may.as_ref()?;
        may.iter()
            .map(|m| m.as_macro().filter(|m| m.parameter_text.items.is_empty() && !m.parameter_text.brace_end))
            .map(|m| m.map(|m| m.replacement_text.rc()))
            .collect()
    }

    /// `\ifcsname` or `\begincsname` looked for `sym`, which neither makes. LuaTeX's `\lastnamedcs` is then `sym` where
    /// its table has the name, and a nameless undefined one where no text named it before: which, satex does not know.
    pub(crate) fn note_named(&mut self, sym: Sym) {
        let missing = self.out.plugins.engine.has_luatex() && self.defined_unsplit(sym) == Some(false);
        // No table has the empty name.
        self.last_named_cs = (!self.name(sym).is_empty()).then_some(if missing { self.unknown } else { sym });
    }

    /// Expands a gullet primitive and puts its characters back: swallowing them would let a delimited argument run past
    /// its delimiter.
    pub(super) fn produce_text(&mut self, kind: TextOf, by: Sym, span: Span) {
        let mut at = span;
        let text = match kind {
            // Its characters as the engine input holds them, tagged in a recorded load.
            TextOf::JobName => match self.ambient_text(crate::analysis::machine::JOB_NAME, span) {
                Some(text) => return self.insert_made(&text),
                None => self.job_name_text(),
            },
            // Arms of a test inside the scan join at its end.
            TextOf::Number | TextOf::Roman => match self.scan_number_joined() {
                Some(value) if kind == TextOf::Roman => roman(value),
                Some(value) => value.to_string(),
                None => {
                    // A bounded value prints as digits typed with its bound; a roman numeral as category-12 letters, perhaps none.
                    let spell = self.abs_spell.take();
                    let digits = match self.abs.take() {
                        // tex.web § 65 prints the digits read, leading zeros dropped.
                        Some(_)
                            if kind == TextOf::Number
                                && let Some((_, (lead, sym))) = spell =>
                        {
                            let mut text =
                                if lead > 0 { self.text_tokens(&lead.to_string(), span) } else { Vec::new() };
                            text.push(Token::new(Tok::Cs(sym), span));
                            text
                        }
                        Some(num) if kind == TextOf::Number => self.digits_in(num, span),
                        // A small interval is one of its numerals, so a name spelled from it splits per value (tex.web § 69).
                        Some(num)
                            if num.lo >= value::WORD_MIN
                                && num.hi <= value::WORD_MAX
                                && num.width() < u64::from(self.limits.meaning_set) =>
                        {
                            let texts =
                                (num.lo..=num.hi).map(|v| Rc::from(self.text_tokens(&roman(v), span))).collect();
                            vec![self.one_of(texts, span)]
                        }
                        _ if kind == TextOf::Roman => {
                            vec![self.unknown_text(Unk::Class(TextClass::OTHER, false, None, &[]), span)]
                        }
                        // Any 32-bit value: a sign and at most 10 digits (tex.web § 65).
                        _ => self.digits_in(Num::range(value::WORD_MIN, value::WORD_MAX), span),
                    };
                    return self.insert_made(&digits);
                }
            },
            TextOf::Detokenize => {
                let body = self.read_general_text();
                // Text with unknown parts: known runs are characters, unknown tokens stay, so a known prefix such as `data:,` is kept.
                if self.has_unknown(&body) {
                    let tokens = self.detokenize_known_runs(&body);
                    return self.insert_made(&tokens);
                }
                match self.detokenized(&body, at) {
                    Some(tokens) => return self.insert_made(&tokens),
                    None => return self.unread_unknown(span),
                }
            }
            TextOf::String | TextOf::Meaning | TextOf::The => {
                // tex.web § 471: `\string` and `\meaning` read with the scanner normal, so an `\outer` name is no error.
                let outer = std::mem::replace(&mut self.scanner, crate::analysis::machine::Scanner::Normal);
                let token = self.next_token();
                self.scanner = outer;
                let Some(token) = token else { return };
                if self.split_one_of(token) {
                    return self.produce_text(kind, by, span);
                }
                // One of several names where no path may part: one of their spellings, not unknown text (microtype's `\MT@font`
                // past a fork backstop).
                if kind == TextOf::String
                    && let Some(texts) = self.spellings_of_one_of(token, by)
                {
                    let token = self.one_of(texts, token.span);
                    return self.unread(token);
                }
                // The name `\meaning` prints: an active character's meaning may be open like a control sequence's (§ 1224).
                let named = match kind {
                    TextOf::Meaning => self.active_cs(token).or(token.cs()),
                    _ => None,
                };
                // tex.web §§ 358, 227: an expandable token behind `\noexpand`'s marker is `relax`, printed `\relax`.
                if let Some(sym) = named
                    && self.read_noexpanded(token)
                    && self.relax_when_noexpanded(&self.env.meaning(sym))
                {
                    let mut tokens = self.escape_tokens(span);
                    tokens.extend(self.text_tokens("relax", span));
                    return self.insert_made(&tokens);
                }
                // One of several meanings prints each on its path; a built name prints each name it may be, `\relax` if none
                // (tex.web § 372).
                if let Some(sym) = named
                    && (self.split_meaning(sym, token.span)
                        || self.split_defined(sym, token.span)
                        || self.split_family(sym, token.span))
                {
                    self.unread(token);
                    return self.produce_text(kind, by, span);
                }
                // Unknown digits and letters are category 12, which `\string` gives back as they are (tex.web § 465).
                if kind == TextOf::String && self.typed_shape(token).is_some() {
                    let typed =
                        token.cs().is_some_and(|sym| self.name(sym).starts_with(crate::engine::scan::TYPED_DIGITS));
                    let token = if typed { token } else { self.printed(token, true, span) };
                    return self.unread(token);
                }
                // Unknown text, or a name with an unknown escape, prints unknown.
                let text = token.cs().is_some_and(|sym| sym == self.unknown || self.is_unknown_digits(sym));
                let unknown_meaning = text
                    || match named {
                        Some(sym) => {
                            self.maybe_undefined(sym)
                                || matches!(
                                    self.env.meaning(sym),
                                    Meaning::Unknown | Meaning::Char(crate::engine::tex::UNKNOWN_CHAR, _)
                                )
                        }
                        None => token.cs().is_some_and(|sym| self.is_unknown_name(sym) || self.is_one_of_names(sym)),
                    };
                let escaped = matches!(
                    (kind, token.tok),
                    (TextOf::String, Tok::Cs(_)) | (TextOf::Meaning, Tok::Cs(_) | Tok::Chr(_, Catcode::Active))
                );
                // Each value `\escapechar` may have prints on a path of its own, which reads that value from then on: two
                // names printed one after the other both show the escape, or neither.
                if escaped && self.escape_state().is_none() {
                    let escape = self.intern("escapechar");
                    self.split_values(escape, span);
                }
                // `\string` and `\meaning` print category-12 characters and spaces (tex.web § 464): typed text, with the known part
                // of a built name around it.
                if unknown_meaning || (escaped && self.escape_state().is_none()) {
                    // Unknown text is more than the one token printed.
                    if kind == TextOf::The || text {
                        return self.unread_unknown(span);
                    }
                    if kind == TextOf::String
                        && !unknown_meaning
                        && let Tok::Cs(sym) = token.tok
                        && !self.name(sym).is_empty()
                    {
                        let name = crate::engine::tex::printed_name(self.name(sym)).to_string();
                        let mut tokens = self.escape_tokens(token.span);
                        tokens.extend(self.text_tokens(&name, token.span));
                        return self.insert_made(&tokens);
                    }
                    let mut tokens = Vec::new();
                    let known = match (kind, token.cs().and_then(|sym| self.name_pattern(sym))) {
                        (TextOf::String, Some(parts)) => Some(parts),
                        _ => None,
                    };
                    let one = known.is_none();
                    let mut class = TextClass::PRINTED;
                    if let Some((prefix, _)) = &known {
                        tokens.extend(self.escape_tokens(token.span));
                        tokens.extend(self.text_tokens(prefix, token.span));
                        // The gap prints what it holds: digits stay digits, which hold no quote or dot to scan for.
                        class = token.cs().map_or(class, |sym| self.name_gap_class(sym).printed());
                    }
                    tokens.push(self.unknown_text(Unk::Class(class, one, None, &[]), token.span));
                    if let Some((_, suffix)) = &known {
                        tokens.extend(self.text_tokens(suffix, token.span));
                    }
                    return self.insert_made(&tokens);
                }
                // The characters of a name stand where the name was written.
                if kind == TextOf::String {
                    at = token.span;
                }
                match (kind, token.tok) {
                    (TextOf::String, Tok::Cs(sym)) => {
                        // tex.web § 69: the escape is `\escapechar`, none if out of range. `\csstring` never prints one.
                        let bare = self.name(self.env.identity(by)) == "csstring";
                        let escape = if bare { None } else { self.escape_char() };
                        let name = crate::engine::tex::printed_name(self.name(sym)).to_string();
                        let mut text: String = escape.into_iter().collect();
                        // tex.web § 263: empty name prints as `\csname\endcsname`.
                        if name.is_empty() {
                            text.push_str("csname");
                            text.extend(escape);
                            text.push_str("endcsname");
                        }
                        text + &name
                    }
                    (TextOf::String, Tok::Chr(c, _)) => c.to_string(),
                    // A font name prints a size clause satex may not know (xetex.web `font_name_code`).
                    (TextOf::Meaning, _)
                        if let Some(sym) = named
                            && let Meaning::Primitive(Primitive::FontIdent(font)) = self.env.meaning(sym)
                            && self.font_name_known(font).is_none() =>
                    {
                        let mut tokens = self.text_tokens("select font ", at);
                        tokens.push(self.unknown_text(Unk::Class(TextClass::PRINTED, false, None, &[]), at));
                        return self.insert_made(&tokens);
                    }
                    // A register named by a number satex could not pin down prints that number (tex.web § 1224).
                    (TextOf::Meaning, _)
                        if let Some(sym) = named
                            && matches!(self.env.meaning(sym), Meaning::Register(k, crate::engine::tex::UNNUMBERED)
                            if !matches!(k, RegKind::Char | RegKind::MathChar | RegKind::UMathChar)) =>
                    {
                        let text = self.meaning_text(sym);
                        let mut tokens = self.text_tokens(&text, at);
                        let number = self.register_number_sym(sym);
                        match self.env.slot(number).and_then(|b| b.value.num()) {
                            Some((_, num)) => tokens.extend(self.digits_in(num, at)),
                            None => tokens.push(self.unknown_digits_token(at)),
                        }
                        return self.insert_made(&tokens);
                    }
                    // A `\Umathchardef` whose code satex could not pin down: its class, family and slot are unknown.
                    (TextOf::Meaning, _)
                        if let Some(sym) = named
                            && matches!(self.env.meaning(sym), Meaning::Register(RegKind::UMathChar, _))
                            && self.env.value(sym).as_int().is_none() =>
                    {
                        let esc: String = self.escape_char().into_iter().collect();
                        let mut tokens = self.text_tokens(&format!("{esc}Umathchar"), at);
                        tokens.push(self.unknown_text(Unk::Class(TextClass::PRINTED, false, None, &[]), at));
                        return self.insert_made(&tokens);
                    }
                    (TextOf::Meaning, _) if let Some(sym) = named => {
                        // Printing a meaning reads the definition (`\@onelevel@sanitize`): the text is made of it,
                        // which a test of the name (`\newcommand`'s) is not.
                        if let Some(read) = self.reference(sym, token.span) {
                            let defs = self.env.defs(sym);
                            self.link_edges(read, sym, &defs, crate::analysis::graph::EdgeKind::DEFINED_BY);
                        }
                        // Unknown text in a body prints as typed text, not as the name standing for it (tex.web § 294);
                        // a known body's characters stand where the body was written.
                        if let Meaning::Macro(m) = self.env.meaning(sym) {
                            let literal = m.parameter_text.items.iter().filter_map(|item| match item {
                                crate::engine::tex::ParamItem::Lit(tok) => Some(Token::new(*tok, at)),
                                crate::engine::tex::ParamItem::Param(..) => None,
                            });
                            if !self.settle_letters(&literal.collect::<Vec<_>>(), at)
                                || !self.settle_letters(&m.replacement_text, at)
                            {
                                return self.unread_unknown(at);
                            }
                            let unknown = self.has_unknown(&m.replacement_text);
                            let marks = if unknown { None } else { own_marks(&m) };
                            let known =
                                if unknown || marks.is_some() { None } else { self.text_known(&m.replacement_text) };
                            if unknown || marks.is_some() || known.is_some() {
                                let escape = self.escape_char();
                                let mut tokens = self.text_tokens(&self.macro_head(&m, escape), at);
                                tokens.extend(match (marks, known) {
                                    (Some(body), _) => self.detokenize_known_runs(&body),
                                    (_, Some(body)) => self.spelled(&m.replacement_text, &body, at),
                                    _ => self.detokenize_known_runs(&m.replacement_text),
                                });
                                return self.insert_made(&tokens);
                            }
                        }
                        self.meaning_text(sym)
                    }
                    (TextOf::Meaning, Tok::Chr(c, cat)) => char_meaning_text(c, cat),
                    (TextOf::The, _) => {
                        let tokens = self.the_tokens_from(token, span);
                        self.insert_made(&tokens);
                        return;
                    }
                    _ => String::new(),
                }
            }
        };
        let tokens = self.text_tokens(&text, at);
        self.insert_made(&tokens);
    }

    /// What `\the` yields (tex.web § 465): a token register its tokens, anything else the characters of its value.
    pub fn the_tokens(&mut self, span: Span) -> Vec<Token> {
        self.amb = None;
        self.scratch.line_print = false;
        self.next_token().map_or_else(Vec::new, |first| self.the_tokens_from(first, span))
    }

    /// tex.web § 428: "You can't use `…' after \the", which gives zero.
    fn the_nothing(&mut self, token: Token) -> Vec<Token> {
        let text = "You can't use this token after \\the: it gives 0";
        self.diagnose(Severity::Warning, "misused-command", token.span, text.into());
        self.text_tokens("0", token.span)
    }

    /// [`Machine::the_tokens`] from its first token, already read. Put back for a second read, a macro's last token would
    /// end that call.
    fn the_tokens_from(&mut self, first: Token, span: Span) -> Vec<Token> {
        self.amb = None;
        self.scratch.line_print = false;
        let mut first = Some(first);
        // `the_toks` reads its operand with `get_x_token`: `\the\csname c@page\endcsname` reaches the register.
        let sym = loop {
            let Some(token) = first.take().or_else(|| self.next_token()) else { return Vec::new() };
            let Some(sym) = token.cs().or_else(|| self.active_cs(token)) else {
                // Unknown text may name any quantity.
                return match token.tok {
                    Tok::Chr(c, _) if !crate::engine::tex::is_unknown_char(c) => self.the_nothing(token),
                    _ => vec![self.unknown_text(Unk::Any, span)],
                };
            };
            // tex.web §§ 358, 428: it reads as `\relax`, which is no quantity.
            if self.reads_as_relax(token, sym) {
                return self.the_nothing(token);
            }
            if !self.expandable(sym) && !self.undefined_name(sym) {
                if let Some(p) = self.env.meaning(sym).prim()
                    && let Some(ident) = self.font_identifier(p, sym, span)
                {
                    return ident;
                }
                break sym;
            }
            if !self.step_read(token) {
                return Vec::new();
            }
        };
        self.scratch.line_print = self.scratch.line_prints.is_some()
            && matches!(
                self.env.peek(sym.0).and_then(|b| b.meaning.prim()),
                Some(Primitive::LastItem(crate::engine::builtins::LastItem::InputLineNo))
            );
        // A name of unknown meaning prints some text, never nothing: the digits of its number while every meaning is a number,
        // else any text.
        if matches!(self.env.meaning(sym), Meaning::Unknown) {
            let binding = self.env.slot(sym);
            let may = binding.and_then(|b| b.may.clone());
            let held = binding.and_then(|b| b.value.num()).filter(|(q, _)| *q == value::Quantity::Int);
            let number = |m: &Meaning| self.internal_level(m) == Some(RegKind::Count);
            let numbers = may.as_deref().map(|ms| ms.iter().all(number));
            let any = Num::range(value::WORD_MIN, value::WORD_MAX);
            return match (held, numbers) {
                (Some((_, num)), None | Some(true)) => self.digits_in(num, span),
                (_, Some(true)) => self.digits_in(any, span),
                _ => vec![self.unknown_text(Unk::Any, span)],
            };
        }
        // Prepared before the slot is looked at, as a number scan does.
        self.amb_base = self.count_slot(sym).and_then(|slot| self.env.scanning(slot).map(|scanning| (slot, scanning)));
        let level = self.internal_level(&self.env.meaning(sym));
        // Only the interval this quantity leaves may type its digits.
        (self.abs, self.abs_exact) = (None, None);
        let value = self.internal_quantity(sym, span);
        self.amb_base = None;
        self.amb = self.amb.take().filter(|a| matches!(value, Some(Value::Int(n)) if n == a.value));
        // Glue prints its `plus` and `minus` parts where they may be nonzero (tex.web § 178).
        let zero = Num::exact(0);
        let (parts, width) = match &value {
            Some(Value::GlueNum { hull, .. }) => ((hull.stretch != zero, hull.shrink != zero), Some(hull.width)),
            _ => ((true, true), None),
        };
        match value {
            Some(Value::Toks(toks)) => toks.to_vec(),
            // An unknown dimension prints as `⟨digits⟩.⟨digits⟩pt` (tex.web
            // § 103), which `\def\getpt#1pt{…}` splits at.
            Some(Value::Unknown | Value::GlueNum { .. }) | None
                if matches!(level, Some(RegKind::Dimen | RegKind::Skip | RegKind::MuSkip)) =>
            {
                let unit = if level == Some(RegKind::MuSkip) { "mu" } else { "pt" };
                let num = if level == Some(RegKind::Dimen) { self.dimen_part(sym, span) } else { width };
                let mut tokens = self.printed_dimen(num, span);
                tokens.extend(self.text_tokens(unit, span));
                if level != Some(RegKind::Dimen) && parts != (false, false) {
                    tokens.push(self.glue_tail(parts, unit, span));
                }
                tokens
            }
            Some(Value::OneOf(set)) if level == Some(RegKind::Toks) => self.toks_member(sym, set, span),
            Some(Value::Unknown) | None if level == Some(RegKind::Toks) => vec![self.unknown_text(Unk::Any, span)],
            // A bounded number (`\the\numexpr`, a register in an interval) prints digits typed with its bound.
            Some(Value::Unknown) | None if level == Some(RegKind::Count) => match self.abs.take() {
                Some(num) if matches!(self.env.meaning(sym), Meaning::Register(RegKind::Count, _)) => {
                    self.register_digits(sym, num, span)
                }
                Some(num) => {
                    let set = self.exacts_read(num);
                    self.digits_set(num, set, span)
                }
                // No interval: any 32-bit value, as an unknown count register prints (tex.web § 465).
                None => self.digits_in(Num::range(value::WORD_MIN, value::WORD_MAX), span),
            },
            Some(Value::Unknown) | None if level.is_some() => {
                self.digits_in(Num::range(value::WORD_MIN, value::WORD_MAX), span)
            }
            Some(value) => {
                let text = value.render();
                self.text_tokens(&text, span)
            }
            None => self.the_nothing(Token::new(Tok::Cs(sym), span)),
        }
    }

    /// The `plus` and `minus` parts `\the` prints after a glue's width, where nonzero: a glue scan reads its keywords
    /// path by path (tex.web § 178).
    pub(super) fn glue_tail(&mut self, (stretch, shrink): (bool, bool), unit: &str, span: Span) -> Token {
        let part = |me: &mut Self, keyword: &str| {
            let mut text = me.text_tokens(&format!(" {keyword} "), span);
            text.extend(me.printed_dimen(None, span));
            let units = [unit, "fil", "fill", "filll"].iter().map(|u| Rc::from(me.text_tokens(u, span))).collect();
            text.push(me.one_of(units, span));
            text
        };
        let plus = if stretch { part(self, "plus") } else { Vec::new() };
        let minus = if shrink { part(self, "minus") } else { Vec::new() };
        let both = [plus.as_slice(), minus.as_slice()].concat();
        let texts = [Vec::new(), plus, minus, both].into_iter().map(Rc::from).collect();
        self.one_of(texts, span)
    }

    /// A dimension in `num` (any when `None`) as `\the` prints it, up to its unit: typed integer digits, a point, at most
    /// five digits (tex.web § 103). A negative value prints `-` first, also where the integer part is 0, so an interval
    /// straddling zero reaches below `-1` ([`Machine::digit_arms`]' `-` arm spells `-0`).
    /// tex.web § 1045: the next non-blank token after expansion is read as a command.
    pub(crate) fn ignore_spaces(&mut self) {
        while let Some(token) = self.next_x_command() {
            if !matches!(self.category_of(token), Some(Catcode::Space)) {
                // tex.web § 1045 reads on with the token as read: a `\\noexpand`ed one stays `\\relax`.
                if self.read_noexpanded(token) {
                    self.unread_noexpanded(token)
                } else {
                    self.unread(token)
                }
                break;
            }
        }
    }

    /// The interval of the dimension just read. One of several apart, as a sign test leaves an unknown one (a sum past
    /// `-\maxdimen` reads as `\maxdimen`, tex.web § 460), is printed on a path of its own: a later test then narrows it.
    fn dimen_part(&mut self, by: Sym, span: Span) -> Option<Num> {
        let (num, from) = (self.abs.take(), self.abs_from);
        let parts = from.filter(|f| f.2 == 0).and_then(|(sym, ..)| self.env.slot(sym)?.value.member_nums());
        let Some(parts) = parts.filter(|parts| parts.iter().any(|p| p.lo < p.hi)) else { return num };
        let mut part = num;
        self.split(by, span, parts.len(), |m, arm| {
            part = Some(parts[arm]);
            m.refine_from(from, parts[arm]);
            true
        });
        part
    }

    pub(crate) fn printed_dimen(&mut self, num: Option<Num>, span: Span) -> Vec<Token> {
        let unit = crate::engine::value::UNIT;
        let n = num.unwrap_or(Num::full(false));
        let mut tokens = match n.hi < 0 {
            true => {
                let mut t = self.text_tokens("-", span);
                t.extend(self.digits_in(Num::range(n.hi.saturating_neg() / unit, n.lo.saturating_neg() / unit), span));
                t
            }
            false => {
                let lo = n.lo.div_euclid(unit);
                self.digits_in(Num::range(lo, n.hi / unit), span)
            }
        };
        // A magnitude printed as one typed number: its fraction knows it.
        let whole = match tokens[..] {
            [.., t] if n.lo >= 0 || n.hi < 0 => t.cs().filter(|&sym| self.typed_digits_of(sym).is_some()),
            _ => None,
        };
        tokens.extend(self.text_tokens(".", span));
        let fraction = self.unknown_text(Unk::Class(TextClass::DIGIT, true, Some(5), &[]), span);
        tokens.push(match whole {
            Some(whole) => self.fraction_of(fraction, whole, if n.lo >= 0 { n } else { Num::range(-n.hi, -n.lo) }),
            None => fraction,
        });
        tokens
    }

    /// Unknown text in place of what an expandable primitive yields.
    pub(super) fn unread_unknown(&mut self, span: Span) {
        let token = self.unknown_text(Unk::Any, span);
        self.unread(token);
    }

    /// `\detokenize` of text with unknown tokens: known runs as characters, unknown tokens as they are. A run that cannot
    /// be spelled (a name under an unknown `\escapechar`) is unknown text.
    pub(super) fn detokenize_known_runs(&mut self, body: &[Token]) -> Vec<Token> {
        let mut out = Vec::with_capacity(body.len());
        let mut run: Vec<Token> = Vec::new();
        let flush = |me: &mut Self, run: &mut Vec<Token>, out: &mut Vec<Token>| {
            if run.is_empty() {
                return;
            }
            let span = run[0].span;
            match me.text_known(run) {
                Some(text) => out.extend(me.spelled(run, &text, span)),
                None => out.push(me.unknown_text(Unk::Class(TextClass::PRINTED, false, None, &[]), span)),
            }
            run.clear();
        };
        for &t in body {
            if self.has_unknown(&[t]) {
                flush(self, &mut run, &mut out);
                // One of several texts prints as one of their spellings, each as far as known. A text that holds itself, or nests
                // too deep, prints as text of its class.
                if let crate::analysis::machine::explore::Nested::Open(inner) = self.one_of_nested(t) {
                    let texts = inner.texts.iter().map(|m| Rc::from(self.detokenize_known_runs(m))).collect();
                    out.push(self.one_of(texts, t.span));
                    continue;
                }
                // Typed digits are category 12 and print as they are (tex.web § 465).
                let typed = t.cs().is_some_and(|sym| self.name(sym).starts_with(crate::engine::scan::TYPED_DIGITS));
                out.push(if typed { t } else { self.printed(t, false, t.span) });
            } else {
                run.push(t);
            }
        }
        flush(self, &mut run, &mut out);
        out
    }

    /// `text`, the spelling of `body` as characters: each at the user's own file token it spells (so a built name stays
    /// theirs), else at `at`.
    pub(super) fn spelled(&mut self, body: &[Token], text: &str, at: Span) -> Vec<Token> {
        if body.iter().any(|t| self.own_file(t.span.file)) {
            let parts: Option<Vec<String>> = body.iter().map(|t| self.text_known(std::slice::from_ref(t))).collect();
            if let Some(parts) = parts.filter(|p| p.concat() == text) {
                return body.iter().zip(parts).flat_map(|(t, p)| self.text_tokens(&p, t.span)).collect();
            }
        }
        self.text_tokens(text, at)
    }

    /// What `\detokenize` at `at` makes of `body` (tex.web § 1370), `None` where a part is unknown.
    pub(crate) fn detokenized(&mut self, body: &[Token], at: Span) -> Option<Vec<Token>> {
        let text = self.text_known(body)?;
        // Each character stands where it was written.
        if text.chars().count() == body.len() && body.iter().all(|t| t.cs().is_none()) {
            return Some(
                text.chars().zip(body).map(|(c, t)| Token::new(Tok::Chr(c, self.text_cat(c)), t.span)).collect(),
            );
        }
        Some(self.spelled(body, &text, at))
    }

    /// What `\string` (`by`) prints for each name `t` stands for, a one-of token whose texts are one known name each or a
    /// `\csname` of several names, when `\escapechar` is known.
    fn spellings_of_one_of(&mut self, t: Token, by: Sym) -> Option<Vec<Rc<[Token]>>> {
        let names: Vec<(String, Span)> = match self.one_of_members(t) {
            Some(texts) => (texts.iter())
                .map(|text| match &text[..] {
                    [x] => Some((self.name(x.cs()?).to_string(), x.span)),
                    _ => None,
                })
                .collect::<Option<_>>()?,
            None => {
                crate::analysis::machine::spelled_names(self.name(t.cs()?))?.map(|name| (name.into(), t.span)).collect()
            }
        };
        // A marker stands for text; an empty name prints `\csname\endcsname`.
        let marks = |c: char| c < ' ' || crate::engine::tex::is_unknown_char(c);
        if names.iter().any(|(name, _)| name.is_empty() || name.contains(marks)) {
            return None;
        }
        let escape = match self.name(self.env.identity(by)) == "csstring" {
            true => String::new(),
            false => self.escape_state()?.map(String::from).unwrap_or_default(),
        };
        let spell = |(name, at): &(String, Span)| {
            let text = format!("{escape}{}", crate::engine::tex::printed_name(name));
            self.text_tokens(&text, *at).into()
        };
        Some(names.iter().map(spell).collect())
    }

    /// What a name prints before its characters (tex.web § 63): under an unknown `\escapechar` at most one character. The
    /// spelling after it stays known, so a scan for a character it cannot hold decides at once.
    fn escape_tokens(&mut self, at: Span) -> Vec<Token> {
        match self.escape_state() {
            Some(escape) => self.text_tokens(&escape.map(String::from).unwrap_or_default(), at),
            None => vec![self.unknown_text(Unk::Class(TextClass::PRINTED, false, Some(1), &[]), at)],
        }
    }

    /// `\escapechar` as a character. `Some(None)` names none, `None` is unknown.
    pub(crate) fn escape_state(&mut self) -> Option<Option<char>> {
        // tex.web § 63: only a code the engine has names a character.
        let sym = self.intern("escapechar");
        let code = self.env.value(sym).as_int()?;
        match u32::try_from(code) {
            // Not known for a surrogate, which is no character here, and for one satex keeps for itself.
            Ok(c) if code <= crate::engine::scan::char_top() => {
                char::from_u32(c).filter(|&c| !crate::engine::tex::reserved(c)).map(Some)
            }
            _ => Some(None),
        }
    }

    /// The character `\escapechar` names, if it names one. Where it is not known the text is unknown before this is
    /// asked ([`Machine::settled`], [`Machine::escape_state`]); a trace shows the usual `\\`.
    pub(super) fn escape_char(&mut self) -> Option<char> {
        self.escape_state().unwrap_or(Some('\\'))
    }

    /// `\meaning` of a macro up to its replacement text:
    /// `⟨prefixes⟩macro:⟨parameter text⟩->` (tex.web §§ 294, 296).
    pub(crate) fn macro_head(&self, m: &crate::engine::tex::MacroDef, escape: Option<char>) -> String {
        let mut prefix = String::new();
        for (set, word) in [(m.protected, "protected"), (m.long, "long"), (m.outer, "outer")] {
            if set {
                prefix.extend(escape);
                prefix.push_str(word);
            }
        }
        if !prefix.is_empty() {
            prefix.push(' ');
        }
        // tex.web § 294: parameter text ending in `#{` shows only the `{`; each `#` shows its character.
        let mut parameters = String::new();
        for item in &m.parameter_text.items {
            match item {
                crate::engine::tex::ParamItem::Param(n, mark) => {
                    let mark = if let Tok::Chr(c, _) = mark { *c } else { '#' };
                    parameters.push_str(&format!("{mark}{n}"));
                }
                crate::engine::tex::ParamItem::Lit(tok) => parameters.push_str(&crate::engine::tex::detokenize_in(
                    &[Token::new(*tok, Span::default())],
                    &self.out.interner,
                    escape,
                    &self.catcodes,
                    crate::engine::tex::Selector::NewString,
                )),
            }
        }
        if m.parameter_text.brace_end {
            parameters.push('{');
        }
        format!("{prefix}macro:{parameters}->")
    }

    /// `\meaning` writes `macro:⟨parameter text⟩->⟨replacement text⟩` for a
    /// macro, and the primitive's own name otherwise (The TeXbook, ch. 20).
    pub(crate) fn meaning_text(&mut self, sym: Sym) -> String {
        let escape = self.escape_char();
        let esc: String = escape.into_iter().collect();
        match self.env.meaning(sym) {
            // tex.web § 296 (with e-TeX's `\protected`): prefixes print before
            // `macro`, in the order protected, long, outer.
            Meaning::Macro(m) => {
                let head = self.macro_head(&m, escape);
                head + &crate::engine::tex::detokenize_in(
                    &m.replacement_text,
                    &self.out.interner,
                    escape,
                    &self.catcodes,
                    crate::engine::tex::Selector::NewString,
                )
            }
            Meaning::Undefined => "undefined".into(),
            Meaning::Char(c, cat) => char_meaning_text(c, cat),
            // tex.web § 1224: a `\chardef` shows as `\char"⟨hex⟩`. Before the
            // unnumbered arm: code 65535 is a real character, not the marker.
            Meaning::Register(crate::engine::tex::RegKind::Char, index) => format!("{esc}char\"{index:X}"),
            // tex.web § 1224: a `\mathchardef` shows as `\mathchar"<hex>`.
            // LuaTeX pads to four digits (LuaTeX manual, "Math").
            Meaning::Register(crate::engine::tex::RegKind::MathChar, index) => {
                if self.out.plugins.engine.has_luatex() {
                    format!("{esc}mathchar\"{index:04X}")
                } else {
                    format!("{esc}mathchar\"{index:X}")
                }
            }
            // A `\Umathchardef` shows class, family and slot apart. `\ifx` tells
            // it from a `\mathchardef` (XeTeX reference; LuaTeX manual, "Math").
            Meaning::Register(crate::engine::tex::RegKind::UMathChar, _) => {
                let Some(code) = self.env.value(sym).as_int() else { return format!("{esc}Umathchar") };
                let engine = self.out.plugins.engine;
                let (class, family, slot) = crate::engine::builtins::split_math_code(code, engine);
                if engine.has_luatex() {
                    format!("{esc}Umathchar\"{class:X}\"{family:02X}\"{slot:06X}")
                } else {
                    format!("{esc}Umathchar\"{class:X}\"{family:X}\"{slot:X}")
                }
            }
            Meaning::Register(kind, crate::engine::tex::UNNUMBERED) => format!("{esc}{}", kind.as_str()),
            Meaning::Register(kind, index) => format!("{esc}{}{index}", kind.as_str()),
            // tex.web § 296: a primitive shows its own name, so
            // `\csname undefined\endcsname` reads back as `\relax`.
            Meaning::Primitive(Primitive::Relax) => format!("{esc}relax"),
            // tex.web § 1261: a font identifier shows the font it selects
            // (expl3's `\__cctab_chk_if_valid_aux:NTF` looks for it).
            Meaning::Primitive(Primitive::FontIdent(font)) => {
                format!("select font {}", self.font_name_text(font))
            }
            // ltx `print_cmd_chr`
            Meaning::Primitive(Primitive::LuaCall { id, protected }) => {
                format!("{}luacall {id}", if protected { "" } else { "expandable " })
            }
            // tex.web § 1222: a `\let` copy of a primitive still prints its own
            // name. pgfkeys tests `\meaning` of its `\expanded` copy for that.
            // § 296: a mark command adds a colon and the mark's text, empty until a page is built.
            Meaning::Primitive(p) => {
                let colon = match p {
                    Primitive::Convert(crate::engine::builtins::Convert::Mark(_)) => ":",
                    _ => "",
                };
                let name = primitive_name(self.out.plugins.engine, p);
                let original = self.env.identity(sym);
                format!("{esc}{}{colon}", name.as_deref().unwrap_or_else(|| self.name(original)))
            }
            _ => format!("{esc}{}", self.name(sym)),
        }
    }

    pub(crate) fn job_name(&self) -> String {
        let path = self.out.file_name(self.out.main_file).to_string();
        // tex.web § 532: a job read from no file is `texput`.
        if path == crate::analysis::machine::NO_FILE {
            return "texput".into();
        }
        std::path::Path::new(&path).file_stem().and_then(|stem| stem.to_str()).unwrap_or("texput").to_string()
    }

    /// `\jobname`: web2c quotes a name with a space, so `\input{\jobname.aux}` reads one file.
    pub(crate) fn job_name_text(&self) -> String {
        let job = crate::engine::source::recode(&self.job_name()).into_owned();
        // LuaTeX puts no quotes around a name with spaces, but `lualatex.ini` has a callback that does.
        let plugins = &self.out.plugins;
        let latex = self.cfg.load.format && plugins.kernel == crate::engine::Kernel::Latex;
        let quotes = !plugins.engine.has_luatex() || latex;
        if job.contains(' ') && quotes { format!("\"{job}\"") } else { job }
    }

    /// The category of a character `\string` and its kin give: `other`, but for the space and kanji, which have the
    /// `\kcatcode` of here (ptex-manual.pdf § 2.4).
    fn text_cat(&self, c: char) -> Catcode {
        match c {
            ' ' => Catcode::Space,
            '\0'..='\u{FF}' => Catcode::Other,
            _ if !crate::engine::source::reads_kanji() || crate::engine::tex::reserved(c) => Catcode::Other,
            _ => self.catcodes.kcat(c).filter(|cat| cat.is_kanji_token()).unwrap_or(Catcode::Kother),
        }
    }

    /// Characters produced by the gullet are `other`, except the space.
    pub(crate) fn text_tokens(&self, text: &str, span: Span) -> Vec<Token> {
        // Sized once: `chars` guesses a quarter of the bytes, so collecting grew the list.
        let mut out = Vec::with_capacity(text.len());
        out.extend(text.chars().map(|c| Token::new(Tok::Chr(c, self.text_cat(c)), span)));
        out
    }

    /// `\csname` reads with `get_x_token`, so it stops at the `\endcsname`
    /// expansion produces (tex.web § 372). This keeps `\expandafter\endcsname`.
    pub(super) fn build_csname(&mut self, span: Span) {
        let (name, at, files, spelled) = self.scan_csname_at(span, false);
        if let Some(token) = self.finish_csname(name, at, files, spelled, span, None) {
            self.unread(token);
        }
    }

    /// What `\csname` leaves once its name is read (tex.web § 372): the name's token, or `\relax` if undefined. `None`: it
    /// put back what it leaves itself. `next`: the token after it, where the input does not yet stand there.
    pub(crate) fn finish_csname(
        &mut self,
        name: Result<String, crate::analysis::machine::Gapped>,
        at: Span,
        files: Vec<crate::engine::tex::FileId>,
        spelled: Option<Vec<String>>,
        span: Span,
        next: Option<Token>,
    ) -> Option<Token> {
        if let Some(names) = spelled {
            for name in &names {
                crate::analysis::observe::csname(self, name, span, next);
                self.may_be_relax(name);
            }
            let token = self.one_of_spelled(&names, &crate::analysis::machine::one_of_names_text(&names), at);
            self.unread(token);
            return None;
        }
        // A name built from unknown text is known by the text around it.
        let name = match name {
            Ok(name) => name,
            Err((prefix, suffix, class, number)) => {
                let token = self.unknown_name_token(&prefix, &suffix, class, number, at);
                self.unread(token);
                return None;
            }
        };
        // An unknown digit makes one of ten names, an unknown character one of the number's characters; the token holds one
        // of their meanings (tex.web § 372).
        if name.contains(|c| crate::engine::tex::unknown_number_chars(c).is_some()) {
            let token = self.one_of_names(&name, at);
            self.unread(token);
            return None;
        }
        let sym = self.intern(&name);
        self.last_named_cs = (!name.is_empty()).then_some(sym);
        crate::analysis::observe::csname(self, &name, span, next);
        if let Some((from, at)) = self.name_slot.take() {
            crate::analysis::observe::slot(self, &name, from, at);
        }
        let before = self.env.read_parts(sym);
        let register = if let Meaning::Register(kind, _) = self.env.shape(sym) {
            crate::analysis::observe::arg_type(self, at, crate::analysis::roles::Ty::Named(kind));
            true
        } else {
            false
        };
        let relax = Meaning::Primitive(Primitive::Relax);
        if !self.env.is_defined(sym) {
            // A name of a family a loop may have defined (`\a5` after a
            // widened `\a\the\n`) is that definition or `\relax`.
            let binding = self.wild_binding(sym);
            self.env.set(sym, binding, false);
        } else if let Some(b) = self.env.slot(sym)
            && let Some(may) = b.may.as_ref().filter(|may| may.contains(&Meaning::Undefined))
        {
            // Defined on some paths only: on the others it is now `\relax`.
            let mut binding = b.clone();
            let mut meanings: Vec<Meaning> = may.iter().filter(|m| **m != Meaning::Undefined).cloned().collect();
            if !meanings.contains(&relax) {
                meanings.push(relax);
            }
            // Two meanings now, both defined: read as either, never as the
            // one the join kept.
            if meanings.len() > 1 {
                binding.meaning = Meaning::Unknown;
            }
            binding.may = Some(meanings.into());
            self.env.set(sym, binding, false);
        }
        // The token stands where the document wrote part of the name. Only a
        // name whose characters it all wrote is its own.
        if self.own_file(at.file) && !files.iter().all(|&f| self.own_file(f)) {
            self.carried.foreign_names.insert((sym, at));
        }
        self.built_name = Some((sym, at));
        // What it read only decided the `\relax` (or the observation of a register).
        if !register {
            self.env.moot_reads(sym, before);
        }
        Some(Token::new(Tok::Cs(sym), at))
    }

    /// `\csname` may have made `name`, or another it was one of, so where it is undefined it may be `\relax`
    /// (tex.web § 372). That is noted by its family ([`crate::analysis::machine::Wild`]), with any number at its end, and
    /// is no assignment: a loop that counts by names adds no name per pass, and a load stays cacheable. A later test of
    /// such a name reads either.
    fn may_be_relax(&mut self, name: &str) {
        let sym = self.intern(name);
        let undefined = self.env.slot(sym).is_none_or(|b| {
            b.may.as_deref().map_or(b.meaning == Meaning::Undefined, |may| may.contains(&Meaning::Undefined))
        });
        if !undefined || self.may_be_defined(sym) {
            return;
        }
        let (prefix, suffix, digits) = match crate::engine::exec::around_unknown(name) {
            Some((prefix, suffix)) => (prefix, suffix, false),
            None => (name.trim_end_matches(|c: char| c.is_ascii_digit()), "", true),
        };
        self.wild.add(prefix.to_string(), suffix.to_string(), digits, None, self.env.sets.meanings);
    }

    /// An undefined name a family write may have reached
    /// ([`crate::analysis::machine::Wild`]): `\relax` or one of the family's meanings.
    pub(super) fn wild_binding(&self, sym: Sym) -> Binding {
        let relax = Meaning::Primitive(Primitive::Relax);
        match self.wild.meanings(self.name(sym), self.env.sets.meanings) {
            Some(ms) if ms.is_empty() => Binding::builtin(relax),
            Some(mut ms) => {
                if !ms.contains(&relax) {
                    ms.insert(0, relax);
                }
                let mut b = Binding::builtin(Meaning::Unknown);
                b.may = Some(ms.into());
                b
            }
            None => Binding::builtin(Meaning::Unknown),
        }
    }

    /// Token for a `\csname` name with unknown digits: one of the names they
    /// make, each possibly made `\relax`.
    pub(super) fn one_of_names(&mut self, name: &str, at: Span) -> Token {
        if let Some(names) = number_spellings(name, usize::from(self.limits.name_spellings)) {
            return self.one_of_spelled(&names, name, at);
        }
        // Too many to spell out: the names with a meaning that fit, and `\relax` for the others.
        let (prefix, suffix) = crate::engine::exec::around_unknown(name).unwrap_or_default();
        let fits = |n: &str| {
            let fit = |(c, p): (char, char)| {
                c == p || crate::engine::tex::unknown_number_chars(p).is_some_and(|cs| cs.contains(c))
            };
            n.chars().count() == name.chars().count() && n.chars().zip(name.chars()).all(fit)
        };
        let mut meanings = self.wild.overlap_meanings(prefix, suffix, self.env.sets.meanings);
        let fitting: Vec<Sym> = self.bound_names(prefix, suffix).filter(|&s| fits(self.name(s))).collect();
        for s in fitting {
            let Some((ms, b)) = meanings.as_mut().zip(self.env.slot(s)) else { break };
            for m in b.may.as_deref().unwrap_or(std::slice::from_ref(&b.meaning)) {
                if *m != Meaning::Undefined && !ms.contains(m) {
                    ms.push(m.clone());
                }
            }
        }
        let mut binding = Binding::builtin(Meaning::Unknown);
        binding.may = meanings.filter(|ms| !ms.contains(&Meaning::Unknown)).map(|mut ms| {
            ms.insert(0, Meaning::Primitive(Primitive::Relax));
            ms.into()
        });
        let sym = self.intern(name);
        self.env.set(sym, binding, true);
        Token::new(Tok::Cs(sym), at)
    }

    /// An unknown part makes a name a family: `\relax` or a meaning of a name it may be (tex.web § 372).
    fn family_binding(&self, prefix: &str, suffix: &str, gap: TextClass) -> Binding {
        let mut b = Binding::builtin(Meaning::Unknown);
        b.may = self.family_meanings(prefix, suffix, gap, None).map(|mut ms| {
            ms.insert(0, Meaning::Primitive(Primitive::Relax));
            ms.into()
        });
        b
    }

    /// Token `name` for a `\csname` that is one of `candidates`: it holds
    /// one of their meanings, an undefined one made `\relax`.
    pub(super) fn one_of_spelled(&mut self, candidates: &[String], name: &str, at: Span) -> Token {
        let binding = self.spelled_binding(candidates, name);
        let sym = self.intern(name);
        // Read again unchanged, it is no assignment.
        if self
            .env
            .slot(sym)
            .is_none_or(|b| (&b.meaning, &b.may, &b.defs) != (&binding.meaning, &binding.may, &binding.defs))
        {
            self.env.set(sym, binding, true);
        }
        Token::new(Tok::Cs(sym), at)
    }

    /// What the one of `candidates` that `name` stands for may mean now.
    fn spelled_binding(&mut self, candidates: &[String], name: &str) -> Binding {
        let mut meanings: Vec<Meaning> = Vec::new();
        let mut add = |m: &Meaning| {
            if !meanings.contains(m) {
                meanings.push(m.clone());
            }
        };
        for candidate in candidates {
            let sym = self.intern(candidate);
            let binding = match self.env.meaning(sym) {
                Meaning::Undefined if self.may_be_real(sym) => self.wild_binding(sym),
                Meaning::Undefined if let Some((prefix, suffix)) = crate::engine::exec::around_unknown(candidate) => {
                    let letters = candidate
                        .chars()
                        .filter(|c| crate::engine::tex::is_unknown_char(*c))
                        .all(|c| c == crate::engine::tex::UNKNOWN_LETTER);
                    self.family_binding(prefix, suffix, if letters { TextClass::LETTER } else { TextClass::ANY })
                }
                Meaning::Undefined => {
                    if let Some((prefix, suffix)) =
                        name.split_once(|c| crate::engine::tex::unknown_number_chars(c).is_some())
                    {
                        self.wild.add(prefix.to_string(), suffix.to_string(), false, None, self.env.sets.meanings);
                    }
                    Binding::builtin(Meaning::Primitive(Primitive::Relax))
                }
                m => self.env.slot(sym).cloned().unwrap_or_else(|| Binding::builtin(m)),
            };
            // Undefined on some paths: `\relax` there (tex.web § 372).
            for m in binding.may.as_deref().unwrap_or(std::slice::from_ref(&binding.meaning)) {
                add(if *m == Meaning::Undefined { &Meaning::Primitive(Primitive::Relax) } else { m });
            }
        }
        let mut binding = if meanings.len() == 1 {
            Binding::builtin(meanings.pop().expect("one meaning"))
        } else {
            let mut b = Binding::builtin(Meaning::Unknown);
            // The set is exact, not a join. It is kept whole, up to ten meanings.
            if meanings.len() <= 10 && !meanings.contains(&Meaning::Unknown) {
                b.may = Some(meanings.into());
            }
            b
        };
        // It uses the definition of each.
        binding.defs = self.spelled_defs(candidates);
        binding
    }

    /// The definitions of all of `names`.
    fn spelled_defs(&self, names: &[String]) -> crate::engine::env::Defs {
        let syms = names.iter().filter_map(|name| self.out.interner.lookup(name));
        let mut defs: crate::engine::env::Defs =
            syms.filter_map(|sym| self.env.slot(sym)).flat_map(|b| b.defs.iter().copied()).collect();
        defs.sort_unstable();
        defs.dedup();
        defs
    }

    /// A read token `sym` that is one of several names means what they mean now, not what they did when it was made.
    /// Where none was defined since, it keeps what the path took of their meanings.
    pub(crate) fn names_read(&mut self, sym: Sym) {
        let Some(names) = self.names_of_one(sym) else { return };
        let name = self.name(sym).to_string();
        let now = self.spelled_binding(&names, &name);
        fn may(b: &Binding) -> &[Meaning] {
            b.may.as_deref().unwrap_or(std::slice::from_ref(&b.meaning))
        }
        let holds = |b: &Binding| b.defs == now.defs && may(b).iter().all(|m| may(&now).contains(m));
        if !self.env.slot(sym).is_some_and(holds) {
            self.env.set(sym, now, true);
        }
    }

    /// The name `\csname` and `\ifcsname` build: every character token up to
    /// `\endcsname`, read with `get_x_token` (tex.web § 372, etex.ch). The first
    /// unexpandable control sequence ends it, and TeX inserts `\endcsname` there.
    pub(super) fn scan_csname_text(&mut self, span: Span) -> Option<String> {
        self.scan_csname_at(span, false).0.ok()
    }

    /// The name, where its first character was written, the files its
    /// characters came from, and the names it is one of. An unknown part
    /// leaves only the text around it. `keep_spelled` (`\ifcsname`): names all
    /// spelled in full that it answers alike stay one of them, on one path.
    pub(super) fn scan_csname_at(&mut self, span: Span, keep_spelled: bool) -> CsnameScan {
        let depth = crate::engine::commands::enter(&crate::engine::commands::IN_CSNAME);
        let found = self.scan_csname_chars(span, keep_spelled);
        drop(depth);
        found
    }

    pub(super) fn scan_csname_chars(&mut self, span: Span, keep_spelled: bool) -> CsnameScan {
        let mut start = Accum::for_name();
        let n = start.name.as_deref_mut().expect("a name scan");
        (n.site, n.keep_spelled) = (span, keep_spelled);
        let mut acc = match self.cfg.arm_joins {
            true => self.scan_paths(Unit::Name, start),
            false => {
                let mut acc = start;
                self.scans.push(acc);
                loop {
                    let done = self.name_step();
                    if done || self.halted || self.out.exhausted {
                        break;
                    }
                }
                acc = self.scans.pop().unwrap_or_else(Accum::for_name);
                acc
            }
        };
        // One of several names: a path per name, with the command going on. Each replay runs the scan's choices again, so a
        // site that parted `meaning_set` paths keeps the name whole: the family the names share. A replay parts as its
        // run did.
        let names = acc.name.as_deref().map_or(0, |n| n.names.len());
        let spelled = acc.spelled();
        // A test over names spelled in full that all answer it alike needs no path each.
        let keep = acc.name.as_deref().is_some_and(|n| n.keep_spelled)
            && spelled.as_ref().is_some_and(|names| self.spelled_defined(names).is_some());
        if names < 2 || keep {
            // one name, or one of names alike: nothing to part
        } else if !self.replaying() && self.site_forked(span) >= u32::from(self.limits.meaning_set) {
            if spelled.is_none() {
                acc.name.as_deref_mut().expect("the name scan").collapse();
            }
        } else {
            let chosen = self.split(self.unknown, span, names, |m, arm| {
                let n = acc.name.as_deref_mut().expect("the name scan");
                // A replayed choice may count other arms: then any name.
                match n.keep(arm) {
                    Some(took) => m.take_again(&took),
                    None => n.collapse(),
                }
                true
            });
            if !chosen && spelled.is_none() {
                acc.name.as_deref_mut().expect("the name scan").collapse();
            }
        }
        let ended = acc.name.as_deref().is_some_and(|n| !n.closed && n.stopped.is_none())
            && (self.cutting() || self.at_text_end());
        let n = &mut **acc.name.get_or_insert_default();
        if ended {
            // The rest of the name is not there: no error of TeX's.
            n.unknown_part(TextClass::ANY, None);
            self.approximated = true;
        } else if !n.closed {
            let why = n.stopped.map_or_else(
                || "the input ends".to_string(),
                |sym| format!("\\{} ({}) cannot be expanded", self.name(sym), self.env.meaning(sym).kind()),
            );
            // tex.web § 373: `\endcsname` is inserted, the name is what
            // was built, and the token that stopped it is read again.
            self.diagnose(
                Severity::Warning,
                "missing-endcsname",
                span,
                format!("\\csname has no \\endcsname: {why} after `{}`", n.names[0].1),
            );
        }
        // the text the calling file wrote into the name, after what the code put before it
        self.name_slot = n.written_from.zip(n.at);
        let (at, files, spelled) = (n.at.unwrap_or(span), std::mem::take(&mut n.files), acc.spelled());
        (acc.built(), at, files, spelled)
    }

    /// One token of the name a `\csname` builds, on the scan on top of
    /// `scans`: whether the name is complete.
    pub(crate) fn name_step(&mut self) -> bool {
        let Some(t) = self.next_token() else { return true };
        let file_call = self.file_call;
        let acc = self.scans.last_mut().and_then(|a| a.name.as_deref_mut());
        let Some(n) = acc else { return true };
        let site = n.site;
        let cs = match t.tok {
            // A brace after an unknown part makes the name unknown; what follows it is left in place, not eaten into the name
            // (containment). The `\endcsname` counts as inserted here.
            Tok::Chr(_, Catcode::Begin | Catcode::End) if n.names.iter().any(|(prefix, _)| prefix.is_some()) => {
                n.closed = true;
                self.unread(t);
                self.diagnose(
                    Severity::Assumption,
                    "unknown-name-brace",
                    t.span,
                    "a brace after an unknown part of a \\csname name: the name ends there and is unknown".into(),
                );
                return true;
            }
            Tok::Chr(c, cat) if cat != Catcode::Active && crate::engine::tex::is_unknown_text(c) => {
                n.unknown_part(TextClass::ANY, None);
                return false;
            }
            Tok::Chr(c, cat) if cat != Catcode::Active => {
                n.take_char(c, t.span, file_call);
                return false;
            }
            Tok::Param(_) => return false,
            _ => t.cs().or_else(|| self.active_cs(t)),
        };
        let Some(sym) = cs else { return false };
        if matches!(self.env.meaning(sym).prim(), Some(Primitive::Endcsname)) {
            self.scans.last_mut().and_then(|a| a.name.as_deref_mut()).expect("the name scan").closed = true;
            return true;
        }
        // LuaTeX's back end has tokens of no control sequence, which a name takes as it takes a character (probed).
        if self.out.interner.name(sym).starts_with(crate::engine::tex::BACKEND) {
            let escape = Some('\\');
            let to = crate::engine::tex::Selector::File { newline: None, shows: crate::engine::tex::Shows::All };
            let text = crate::engine::tex::detokenize_in(&[t], &self.out.interner, escape, &self.catcodes, to);
            let n = self.scans.last_mut().and_then(|a| a.name.as_deref_mut()).expect("the name scan");
            text.chars().for_each(|c| n.take_char(c, t.span, file_call));
            return false;
        }
        // tex.web §§ 358, 372-373: `\relax` ends the name, and the token is read again without its marker.
        if self.reads_as_relax(t, sym) {
            self.unread(t);
            self.scans.last_mut().and_then(|a| a.name.as_deref_mut()).expect("the name scan").stopped = Some(sym);
            return true;
        }
        // One of several texts or meanings: a path per one where the run may part. Past `limits.loop_entries` reads at this
        // `\csname`, the token is an unknown part of the name, since a summary would join the arms again.
        let one = self.one_of_members(t).is_some_and(|texts| texts.len() == 1);
        // Number text of several spellings is a gap of its class: the
        // names it spells are told apart by that class, not a path each.
        let number = {
            let syms = self.typed_syms();
            crate::engine::env::typed!(self, syms).one_of_class(&t).is_some_and(|(c, _)| TextClass::NUMBER.contains(c))
        };
        if (one || !number && !self.loop_capped(site, sym)) && self.split_one_of_at(t, site) {
            return false;
        }
        // Not split: texts of characters keep the name one of their names.
        if let Some(texts) = self.one_of_chars(t) {
            let n = self.scans.last_mut().and_then(|a| a.name.as_deref_mut()).expect("the name scan");
            if n.names.len() * texts.len() <= usize::from(self.limits.meaning_set) {
                n.spell(&texts);
                return false;
            }
        }
        // A path per meaning, each reading the name on with its own: read
        // again, the token would meet the joined meaning once more.
        if matches!(self.env.meaning(sym), Meaning::Unknown) {
            self.split_meaning(sym, t.span);
        }
        // tex.web § 372: the name is spelled from the number's digits. A small interval is a path per value, so each path
        // builds the one name TeX builds. A test spells them all and parts only where they answer differently.
        if let Some(num) = self.typed_digits_of(sym)
            && num.width() < u64::from(self.limits.meaning_set)
        {
            let n = self.scans.last_mut().and_then(|a| a.name.as_deref_mut()).expect("the name scan");
            let count = num.width() as usize + 1;
            if n.keep_spelled && n.names.len() * count <= usize::from(self.limits.meaning_set) {
                n.spell_number(sym, num.lo..=num.hi);
                return false;
            }
            if !self.loop_capped(site, sym)
                && self.split(sym, t.span, count, |m, arm| {
                    let v = num.lo + arm as i64;
                    let live = m.refine_value(sym, Value::from_num(Quantity::Int, Num::exact(v)));
                    m.note_took(sym, Narrowed::Number(Num::exact(v)));
                    let digits = m.text_tokens(&v.to_string(), t.span);
                    m.unread_all(&digits);
                    live
                })
            {
                return false;
            }
        }
        // One digit is one character: the name is one of ten.
        if let Some(num) = self.typed_digits_of(sym).filter(|n| n.lo >= 0 && n.hi <= 9) {
            let c = if num.lo > 0 { crate::engine::tex::UNKNOWN_NONZERO } else { crate::engine::tex::UNKNOWN_DIGIT };
            self.unread(Token::new(Tok::Chr(c, Catcode::Other), t.span));
            return false;
        }
        // Unknown text of characters only is part of the name, as unknown digits are.
        if self.is_unknown_digits(sym)
            || matches!(self.env.meaning(sym), Meaning::Unknown)
            || self.typed_text_of(t).is_some()
        {
            let class = match self.is_unknown_digits(sym) {
                true => TextClass::DIGIT,
                // One of several texts: the class they share.
                false => {
                    let syms = self.typed_syms();
                    let typed = crate::engine::env::typed!(self, syms);
                    let one_of = typed.one_of_class(&t).filter(|(c, _)| !c.meets(TextClass::CS));
                    self.typed_text_of(t).or(one_of).map_or(TextClass::ANY, |(class, _)| class)
                }
            };
            let number = self.typed_digits_of(sym).map(|_| sym);
            self.scans
                .last_mut()
                .and_then(|a| a.name.as_deref_mut())
                .expect("the name scan")
                .unknown_part(class, number);
            return false;
        }
        // The name goes on after it.
        if matches!(self.env.meaning(sym), Meaning::Undefined) {
            self.undefined(sym, t.span, false);
            return false;
        }
        // tex.web § 372: `get_x_token` reads it once and expands it; one that stops the name is
        // read again (§ 373).
        let expandable = self.expandable(sym);
        if expandable {
            self.unread_uncounted(t)
        } else {
            self.unread(t)
        }
        if !expandable || {
            self.fast.many = true;
            !self.step()
        } {
            self.scans.last_mut().and_then(|a| a.name.as_deref_mut()).expect("the name scan").stopped = Some(sym);
            return true;
        }
        false
    }
}

/// The body of `m` as `\meaning` prints it where its last parameter was written with another
/// character than `#`: every `#1` shows that character (tex.web § 294, `match_chr`).
fn own_marks(m: &crate::engine::tex::MacroDef) -> Option<Vec<Token>> {
    let last = m.parameter_text.items.iter().rev().find_map(|i| match i {
        crate::engine::tex::ParamItem::Param(_, Tok::Chr(c, _)) => Some(*c),
        _ => None,
    });
    let mark = last.filter(|&c| c != '#')?;
    let shown = |t: &Token| match t.tok {
        Tok::Param(n) => vec![
            Token::new(Tok::Chr(mark, Catcode::Other), t.span),
            Token::new(Tok::Chr(char::from(b'0' + n), Catcode::Other), t.span),
        ],
        _ => vec![*t],
    };
    Some(m.replacement_text.iter().flat_map(shown).collect())
}
