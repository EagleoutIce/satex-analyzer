//! Reading undelimited arguments.

use super::*;

impl<'a> Machine<'a> {
    /// `read` as the argument scan of a call of `sym`, its last argument ending in unknown text
    /// where the scan was cut. Returns with it the runaway the scan interrupted.
    #[inline]
    fn scan_arguments(
        &mut self,
        sym: Sym,
        long: bool,
        read: impl FnOnce(&mut Self) -> Vec<Vec<Token>>,
    ) -> (Vec<Vec<Token>>, Runaway) {
        let outer = std::mem::replace(&mut self.long_argument, long);
        let interrupted = std::mem::take(&mut self.runaway);
        let scanner = std::mem::replace(&mut self.scanner, Scanner::Matching(sym));
        let id = self.scan_begin();
        let mut arguments = read(self);
        if self.scan_end(id) {
            let unknown = self.unknown_text(Unk::Any, self.position_span());
            if let Some(last) = arguments.last_mut() {
                last.push(unknown);
            }
        }
        self.scanner = scanner;
        self.long_argument = outer;
        (arguments, interrupted)
    }

    pub(crate) fn read_arguments(&mut self, sym: Sym, m: &MacroDef) -> Vec<Vec<Token>> {
        let (arguments, interrupted) = self.scan_arguments(sym, m.long, |it| match &m.arg_spec {
            Some(spec) => it.read_signature(spec),
            None => {
                let mask = it.rejoined_params(m);
                let outer = std::mem::replace(&mut it.scratch.rejoined, (mask, false));
                // Ambient characters are moved into the arguments, compared only with literals.
                let lits = m.parameter_text.items.iter().filter_map(|i| match i {
                    ParamItem::Lit(t) => Some(t),
                    _ => None,
                });
                let moving = it.moving.replace(super::delimited::cat_bits(lits));
                let arguments = it.match_parameter_text(&m.parameter_text);
                it.moving = moving;
                it.scratch.rejoined = outer;
                arguments
            }
        });
        // tex.web § 362: the file is closed before the call it ended is dropped, so a scan around
        // the call reads on below it.
        if self.runaway == Runaway::FileEnded
            && self.scanner != Scanner::Normal
            && match self.input.last() {
                Some(Frame::File { .. } | Frame::Pseudo { .. }) => true,
                Some(Frame::Tokens { expanding, .. }) => *expanding == Some(self.pseudo_file),
                _ => false,
            }
        {
            self.end_input_frame();
        }
        if self.runaway == Runaway::No {
            self.runaway = interrupted;
        }
        arguments
    }

    /// The `n` undelimited arguments of a call satex runs without its
    /// macro (an expl3 function it steps over, a modeled `\use:…`), read
    /// as TeX reads a `\long` macro's (tex.web §§ 336-339, 392): a file
    /// ending first ends the scan there, a runaway, and the call is
    /// dropped. `None` then, said as TeX says it.
    pub(crate) fn read_call_arguments(&mut self, sym: Sym, n: usize, span: Span) -> Option<Vec<Vec<Token>>> {
        let (arguments, interrupted) = self.scan_arguments(sym, true, |m| {
            let mut arguments: Vec<Vec<Token>> = Vec::with_capacity(n);
            for _ in 0..n {
                if m.runaway != Runaway::No {
                    break;
                }
                arguments.push(m.read_undelimited());
            }
            arguments
        });
        let runaway = std::mem::replace(&mut self.runaway, interrupted);
        if runaway == Runaway::No {
            return Some(arguments);
        }
        if runaway == Runaway::Cut {
            self.loosen_lost_closers(&arguments, &[], span);
            self.may_run_call(sym, &arguments, span);
        }
        if runaway == Runaway::FileEnded {
            let name = self.name(sym).to_string();
            let message = format!("File ended while scanning use of \\{name}: its argument never closes");
            self.diagnose(Severity::Warning, "runaway-argument", span, message);
        }
        None
    }

    /// An argument scan found no token. Where the text is run on its own, the argument goes on in
    /// what follows it, which is not there: the call is dropped ([`Runaway::Ended`]) and counted,
    /// so the run of the text knows it read past its end. Never an empty argument, with which a
    /// recursion that walks to a delimiter would call itself for ever.
    pub(super) fn list_ended(&mut self) {
        if self.runaway == Runaway::No && self.at_text_end() {
            self.runaway = Runaway::Ended;
        }
    }

    /// Whether a text run on its own is read out. The scan that finds it so goes on in what is not there: counted, for
    /// the run of the text.
    pub(crate) fn at_text_end(&mut self) -> bool {
        let unread = |f: &&Frame| !matches!(f, Frame::Tokens { toks, pos, .. } if *pos >= toks.len());
        let ended = matches!(self.input.iter().rev().find(unread), Some(Frame::Boundary));
        self.scratch.lists_ended += u32::from(ended);
        ended
    }

    /// tex.web § 392/396: a non-`\long` macro may not take `\par` in an argument.
    /// TeX reports "Paragraph ended before … was complete" and abandons the call,
    /// so nothing is substituted and the tokens read are dropped. After an `\outer`
    /// token (`long_state = outer_call`) the inserted `\par` ends even a `\long`
    /// call, silently: the outer token was reported.
    pub(super) fn runaway_argument(&mut self, t: Token) -> bool {
        let outer = self.runaway == Runaway::Outer;
        if self.long_argument && !outer {
            return false;
        }
        let Tok::Cs(sym) = t.tok else { return false };
        if sym != self.par {
            return false;
        }
        // The inserted one is read out (tex.web § 396: `back_error` for `long_state=call` only).
        if !outer {
            self.unread(t);
            self.runaway = Runaway::Par;
        }
        true
    }

    pub fn skip_spaces(&mut self) {
        while let Some(t) = self.next_token() {
            if !t.is_space() {
                // TeX keeps it as the token read (tex.web § 393): one step
                self.unread_uncounted(t);
                return;
            }
            if matches!(self.scanner, Scanner::Matching(_)) {
                crate::analysis::observe::eaten_space(self, t.span);
            }
        }
    }

    /// An argument holding `toks`, in a list a call gave back if there is one.
    fn argument_of(&mut self, toks: &[Token]) -> Vec<Token> {
        let mut argument = self.spare_args.0.pop().unwrap_or_default();
        argument.extend_from_slice(toks);
        argument
    }

    /// A call's arguments, copied into its body: their lists hold the next call's.
    pub(super) fn keep_spare(&mut self, arguments: Vec<Vec<Token>>) {
        /// Lists kept.
        const SPARE: usize = 32;
        /// The room of the largest list kept.
        const LONGEST: usize = 256;
        for mut argument in arguments {
            if self.spare_args.0.len() < SPARE && argument.capacity() <= LONGEST {
                argument.clear();
                self.spare_args.0.push(argument);
            }
        }
    }

    /// The contents of a `{…}` group, braces stripped, nesting kept. It ends at the
    /// matching `}`, however far away (tex.web § 392). Scans expand nothing, so they
    /// read only the input stack or a file: no runaway, and no token budget cuts them.
    /// Every read still costs a step.
    pub fn read_group_body(&mut self) -> Vec<Token> {
        let mut out = std::mem::take(&mut self.body);
        out.clear();
        if self.group_from_list(&mut out) {
            let body = self.argument_of(&out);
            self.body = out;
            return body;
        }
        let mut depth = 1usize;
        while let Some(t) = self.next_token() {
            if self.runaway_argument(t) {
                let unknown = self.unknown_argument(&out, t.span);
                self.body = out;
                return unknown;
            }
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                Tok::Chr(_, Catcode::End) => {
                    depth -= 1;
                    if depth == 0 {
                        let body = self.argument_of(&out);
                        self.body = out;
                        return body;
                    }
                }
                _ => {}
            }
            out.push(t);
        }
        let at = out.first().map(|t| t.span).unwrap_or_default();
        // A file that ended the scan is the call's error, reported there, and TeX drops what the
        // argument read (tex.web § 396 `flush_list`): the `\end{document}` it swallowed never runs.
        match self.runaway {
            Runaway::FileEnded => {}
            _ => {
                self.diagnose(Severity::Unsupported, "unbalanced-group", at, "group never closes".into());
                self.unread_all(&out);
            }
        }
        let unknown = self.unknown_argument(&out, at);
        self.body = out;
        unknown
    }

    /// Note an argument the call being described just read, if it read it
    /// from the file the call itself stands in and after the call.
    pub(super) fn note_shape(&mut self, at: Span, item: &str) {
        let from_file = self.last_file;
        let Some(cs) = &mut self.call_shape else { return };
        let (_, call, shape, _) = Rc::make_mut(cs);
        if from_file != Some(call.file) || at.file != call.file {
            return;
        }
        if (at.line, at.col) < (call.line, call.col) {
            return;
        }
        shape.push_str(item);
    }

    /// Keep the fullest shape seen for a command: a call that leaves an
    /// optional argument out reads fewer items than one that gives it, and
    /// the fuller call is the one that describes the command.
    pub(super) fn finish_shape(&mut self) {
        let Some(cs) = self.call_shape.take() else { return };
        let (sym, span, shape, _) = Rc::try_unwrap(cs).unwrap_or_else(|rc| (*rc).clone());
        self.note_call_finished(sym, span);
        if shape.is_empty() {
            return;
        }
        if let Some(capture) = &mut self.package_capture
            && capture.seg_call != Some((sym, span))
        {
            capture.log.shapes.push((sym, shape.clone()));
        }
        let slot = self.out.facts.shapes.entry(sym).or_default();
        if shape.len() > slot.len() {
            *slot = shape;
        }
    }

    /// TeX's undelimited argument: one token, or a braced group with the outer
    /// braces removed (The TeXbook, ch. 20).
    /// Takes the next token when it is one digit, known or not.
    pub(super) fn digit_follows(&mut self) -> bool {
        use crate::engine::tex::{UNKNOWN_DIGIT, UNKNOWN_NONZERO};
        let Some(d) = self.next_token() else { return false };
        let digit = matches!(d.tok, Tok::Chr('0'..='9' | UNKNOWN_DIGIT | UNKNOWN_NONZERO, Catcode::Other));
        if !digit {
            self.unread(d);
        }
        digit
    }

    /// Whether a quarter of `limits.stack` is used since the run began ([`Machine::nested_out`]).
    pub(super) fn stack_spent(&self) -> bool {
        self.stack_base.saturating_sub(stack_here()) > self.cfg.limits.stack.as_u64() as usize / 4
    }

    /// An undelimited argument (tex.web § 392). Reads nest: typed text that may be empty
    /// takes the argument after it. Each level counts against `limits.nesting`, and the
    /// stack is the backstop. Past them the argument is unknown text and nothing more is
    /// read: what TeX takes stays in the input, read again as the next argument.
    pub fn read_undelimited(&mut self) -> Vec<Token> {
        if self.step_depth + self.read_depth >= self.cfg.limits.nesting || self.stack_spent() {
            let span = self.position_span();
            self.diagnose(
                Severity::Unsupported,
                "argument-nesting-widened",
                span,
                format!("argument reads nested deeper than limits.nesting ({}): the argument is unknown text, and what it would take stays to be read", self.cfg.limits.nesting),
            );
            self.approximated = true;
            return vec![self.unknown_text(Unk::Any, span)];
        }
        self.read_depth += 1;
        let read = self.read_argument();
        self.read_depth -= 1;
        read
    }

    /// A path per arm, `split` naming the fork and `refined` taking the arm's part.
    fn split_arms(
        &mut self,
        split: Sym,
        refined: Sym,
        span: Span,
        arms: &[(crate::engine::value::Num, Vec<Token>)],
    ) -> bool {
        self.split(split, span, arms.len(), |m, arm| {
            let (part, text) = &arms[arm];
            let value = crate::engine::value::Value::from_num(crate::engine::value::Quantity::Int, *part);
            let live = m.refine_value(refined, value);
            m.unread_all(text);
            live
        })
    }

    pub(super) fn read_argument(&mut self) -> Vec<Token> {
        match self.next_non_space() {
            None => {
                self.list_ended();
                Vec::new()
            }
            Some(t) if t.is_cat(Catcode::Begin) => {
                self.note_shape(t.span, "{}");

                self.read_group_body()
            }
            // In text a cut left, no error ([`Machine::cut_right_brace`]).
            Some(t) if t.is_cat(Catcode::End) && self.after_cut() => {
                self.unread(t);
                self.cut_right_brace(t.span, Vec::new())
            }
            // An unmatched `}` can never become an argument (tex.web § 395):
            // the `\par` inserted before it is read instead.
            Some(t) if t.is_cat(Catcode::End) => {
                self.unread(t);
                self.extra_right_brace(t);
                self.read_undelimited()
            }
            Some(t) if self.runaway_argument(t) => Vec::new(),
            // TeX reads the first digit (or `-`). A slice of several places is its
            // first place and the rest. A number gets a path per sign, zero and length,
            // each again a first place and rest, so `\__int_div_truncate:NwNw #1#2`
            // puts it back together whole ([`Machine::digit_arms`]).
            Some(t) if let Some(num) = t.cs().and_then(|sym| self.typed_digits_of(sym)) => {
                let sym = t.cs().expect("typed digits are a name");
                if let Some((whole, k, i, j)) = self.typed_slice(sym) {
                    // The rest of a number whose length is open: a path per length.
                    if k == crate::engine::scan::OPEN && j == crate::engine::scan::OPEN && i > 0 {
                        let whole_num = self.typed_digits_of(whole).unwrap_or(num);
                        let arms = self.rest_arms(whole, whole_num, i, t.span);
                        if let [(_, text)] = &arms[..] {
                            let text = text.clone();
                            self.unread_all(&text);
                            return self.read_undelimited();
                        }
                        if self.split_arms(sym, whole, t.span, &arms) {
                            return self.read_undelimited();
                        }
                        self.longest_digits(t);
                        let Some((_, text)) = arms.last() else { return vec![t] };
                        self.unread_all(text);
                        return self.read_undelimited();
                    }
                    if j - i > 1 {
                        let whole_num = self.typed_digits_of(whole).unwrap_or(num);
                        let first = self.slice_token(whole, whole_num, (k, i, i + 1), t.span);
                        let rest = self.slice_token(whole, whole_num, (k, i + 1, j), t.span);
                        self.unread_all(&[first, rest]);
                        return self.read_undelimited();
                    }
                    return vec![t];
                }
                if (0..=9).contains(&num.lo) && num.hi <= 9 {
                    return vec![t];
                }
                // A test narrowed it to one number: its digits.
                if num.lo == num.hi {
                    let digits = self.text_tokens(&num.lo.to_string(), t.span);
                    self.unread_all(&digits);
                    return self.read_undelimited();
                }
                if self.part_digits(t, num) {
                    return self.read_undelimited();
                }
                // A macro that puts them back together reads them whole, as TeX
                // gives them. Else digits of any length part as TeX reads them
                // (tex.web § 392, one token per parameter): a `-` alone, the
                // magnitude after it, a `0` alone ([`Machine::part_signs`]),
                // then digits 1 to 9 first, by length as bounded ones.
                if self.scratch.rejoined.1 {
                    self.read_whole.insert(sym);
                    return vec![t];
                }
                if num.lo <= 0 && self.part_signs(t, num, true) || num.lo > 0 && self.part_lengths(t, num) {
                    return self.read_undelimited();
                }
                // No more paths may part by sign: whole, said so.
                self.read_whole.insert(sym);
                self.diagnose(
                    Severity::Assumption,
                    "digits-read-as-one-token",
                    t.span,
                    "a number of unknown digits was read as one argument where TeX reads its first digit, since no more paths may part. The macro is assumed to put it back together whole".into(),
                );
                vec![t]
            }
            // The rest of unknown text, perhaps none: a path where it is
            // empty, one where it is not ([`Machine::one_token`] reads that).
            Some(t) if let Some((class, false)) = self.typed_text_of(t) => {
                // Digits, perhaps none, before a digit (padding, as `#1.#2#3#4#5#6` over a printed
                // dimension and `00000` reads it): the argument is a digit either way, and what
                // stays is such digits again, the read digit their last. No path parts.
                if class == TextClass::DIGIT && self.digit_follows() {
                    let rest = self.unknown_text(Unk::Class(class, false, self.text_len(t), &[]), t.span);
                    self.unread(rest);
                    return vec![Token::new(Tok::Chr(crate::engine::tex::UNKNOWN_DIGIT, Catcode::Other), t.span)];
                }
                // Spaces before an argument are skipped (tex.web § 393): its first token is none.
                let head = class.without(TextClass::SPACE);
                if head == TextClass::EMPTY {
                    return self.read_undelimited();
                }
                // Empty, it would leave a library call the `}` around it (tex.web § 395): it is not.
                if self.end_refutes_empty() {
                    let full = self.unknown_text(Unk::Class(class, true, self.text_len(t), &[]), t.span);
                    self.narrow_pending(t, &[full], false);
                    self.unread(full);
                    return self.read_undelimited();
                }
                if self.split_rest(t, class) {
                    return self.read_undelimited();
                }
                // Digits of a bounded length: the longest spelling, read on.
                if class == TextClass::DIGIT && self.text_len(t).is_some() {
                    self.longest_digits(t);
                    let full = self.unknown_text(Unk::Class(class, true, self.text_len(t), &[]), t.span);
                    self.narrow_pending(t, &[full], false);
                    self.unread(full);
                    return self.read_undelimited();
                }
                // No more paths may part. The argument is the text's first token, or the
                // next argument where the text is empty (tex.web § 392): one covers both.
                // Nothing behind the text is taken; the next argument stays to be read.
                let whole = class.meets(TextClass::new(TextClass::BRACE.0 | TextClass::CS.0));
                let first = match whole {
                    true => self.unknown_text(Unk::Of(&[&[t]]), t.span),
                    false => self.unknown_text(Unk::Class(head, true, Some(1), &[]), t.span),
                };
                let next = self.next_argument();
                if let Some((_, text)) = &next {
                    self.unread_all(text);
                }
                let len = self.text_len(t).map(|n| n.saturating_sub(1));
                if len != Some(0) {
                    let rest = self.unknown_text(Unk::Class(class, false, len, &[]), t.span);
                    self.unread(rest);
                }
                self.diagnose(
                    Severity::Assumption,
                    "rest-or-next-argument",
                    t.span,
                    "unknown text that may be empty was read as an argument where no more paths may part: the argument is its first token or the argument after it, which stays to be read".into(),
                );
                match next {
                    Some((read, _)) => vec![self.unknown_text(Unk::Of(&[&[first], &read]), t.span)],
                    None => vec![first],
                }
            }
            // One of several texts: the argument is that text's first token.
            Some(t) if self.one_of_matters(t) => match self.split_one_of(t) {
                true => self.read_undelimited(),
                // No more paths may part here: the argument is one of the
                // texts' first arguments, the rest one of their rests, both
                // still known. Unpaired, so it over-approximates.
                false if let Some((head, rest)) = self.one_of_first(t) => {
                    self.unread_all(&rest);
                    head
                }
                // A text with no token (empty, spaces only) takes the next
                // argument: each text gets that argument's text after it.
                false if let Some(u) = self.one_of_then_next(t) => {
                    self.unread(u);
                    self.read_undelimited()
                }
                // A text with no first argument of its own: the token stands
                // for its texts as one argument, and said so.
                false => {
                    self.diagnose(
                        Severity::Assumption,
                        "one-of-read-as-one-token",
                        t.span,
                        "text that is one of several was read as one argument. Where its texts have more tokens than one, the rest is assumed not to matter".into(),
                    );
                    vec![t]
                }
            },
            // A printed number's sign or first digit, its digits after it
            // ([`LEAD_MARK`]).
            Some(t) if t.tok == Tok::Chr(crate::engine::tex::UNKNOWN_CHAR, Catcode::Other) => {
                let Some(rest) = self.next_token() else { return vec![t] };
                let first =
                    self.text_len(rest).filter(|_| self.is_lead(rest)).and_then(|n| self.lead_first(rest, true, n));
                if first.is_none() {
                    self.unread(rest);
                }
                vec![Token::new(first.unwrap_or(t.tok), t.span)]
            }
            // Typed text of one token or more is its first character, then
            // a rest of one character or none ([`Machine::one_token`]).
            Some(t) => {
                self.note_shape(t.span, "{}");
                match self.one_token(t, true) {
                    Some(t) => self.argument_of(&[t]),
                    None => self.read_undelimited(),
                }
            }
        }
    }

    /// Whether an unmatched `}` is next and library code calls: text before it that may be empty holds
    /// the argument, as the code compiles (`\edef\a{\expandafter\@gobbletwo\a}`, [`Machine::may_refute`]).
    fn end_refutes_empty(&mut self) -> bool {
        self.reading.is_some_and(|at| self.may_refute(at)) && self.peek().is_some_and(|t| t.is_cat(Catcode::End))
    }

    /// Typed digits `t` in `num` as TeX reads them, put back on a path per
    /// sign and length ([`Machine::digit_arms`]). `false` for digits of any
    /// length (a 32-bit value nothing bounds: a split keeps nothing of their
    /// bound), or where no more paths may part.
    pub(crate) fn part_digits(&mut self, t: Token, num: crate::engine::value::Num) -> bool {
        !crate::engine::scan::unbounded_digits(num) && self.part_lengths(t, num)
    }

    /// [`Machine::part_digits`] for digits of any length too.
    pub(super) fn part_lengths(&mut self, t: Token, num: crate::engine::value::Num) -> bool {
        let Some(sym) = t.cs() else { return false };
        let arms = self.digit_arms(sym, num, t.span);
        if let [(_, text)] = &arms[..] {
            self.unread_all(text);
            return true;
        }
        if self.split_arms(sym, sym, t.span, &arms) {
            return true;
        }
        match arms.last() {
            Some((_, text)) if text.iter().all(|x| x.tok != t.tok) => {
                self.longest_digits(t);
                self.unread_all(text);
                true
            }
            _ => false,
        }
    }

    /// No more paths may part over digits `t` a read takes apart: it takes
    /// the longest spelling, one place per read, and says so.
    pub(super) fn longest_digits(&mut self, t: Token) {
        self.diagnose(
            Severity::Assumption,
            "digits-read-longest",
            t.span,
            "no more paths may part over unknown digits read one by one: they are taken to have the most digits they may".into(),
        );
    }

    /// The undelimited parameters `#k` of `m` (bit k) that its body only
    /// puts back together with a delimited `#k+1` (`#1#2\sep`) or tests by
    /// the first character (`\if #1-`), `#k+1` only after `#k`: typed digits
    /// read there whole give the text TeX gives, and the test narrows them.
    pub(super) fn rejoined_params(&self, m: &MacroDef) -> u32 {
        let items = &m.parameter_text.items;
        let body = &m.replacement_text;
        let tests = |t: &Token| {
            t.cs().is_some_and(|sym| {
                matches!(
                    self.env.meaning(sym),
                    Meaning::Primitive(Primitive::If(
                        crate::engine::builtins::Cond::Chars | crate::engine::builtins::Cond::Catcodes
                    ))
                )
            })
        };
        let mut mask = 0;
        for w in items.windows(3) {
            let [ParamItem::Param(k, _), ParamItem::Param(l, _), ParamItem::Lit(_)] = w else { continue };
            let (k, l) = (*k, *l);
            let rejoins = body.iter().enumerate().all(|(i, t)| match t.tok {
                Tok::Param(n) if n == k => {
                    body.get(i + 1).is_some_and(|x| x.tok == Tok::Param(l)) || i > 0 && tests(&body[i - 1])
                }
                Tok::Param(n) if n == l => i > 0 && body[i - 1].tok == Tok::Param(k),
                _ => true,
            });
            if rejoins && k < 32 {
                mask |= 1 << k;
            }
        }
        mask
    }

    /// Typed digits `t` in `num`, some negative, put back on a path each:
    /// `-` and their magnitude, or `t` without its negative part.
    pub(crate) fn part_sign(&mut self, t: Token, num: crate::engine::value::Num) -> bool {
        self.part_signs(t, num, false)
    }

    /// Typed digits `t` in `num` put back on a path per sign: `-` and their
    /// magnitude, `t` without its negative part. With `zero`, `0` is a path
    /// of its own, so `t` on the last one begins with a digit 1 to 9.
    pub(super) fn part_signs(&mut self, t: Token, num: crate::engine::value::Num, zero: bool) -> bool {
        use crate::engine::value::{Num, Quantity, Value};
        let Some(sym) = t.cs() else { return false };
        let zero = zero && num.lo <= 0 && num.hi >= 0;
        let from = if zero { 1 } else { 0 };
        let arms: Vec<u8> = [(num.lo < 0, 0), (zero, 1), (num.hi >= from, 2)]
            .into_iter()
            .filter_map(|(on, arm)| on.then_some(arm))
            .collect();
        let arm_of = |m: &mut Self, arm: u8| match arm {
            0 => {
                let mut text = m.text_tokens("-", t.span);
                // A negative integer's magnitude is 1 or more: `\number` never prints `-0`. The
                // values from 0 up are the other arms', with zero parted off or not.
                let negative = Num::range(num.lo, num.hi.min(-1));
                text.extend(m.digits_in(crate::engine::scan::magnitude(negative), t.span));
                // Not narrowed: pgfmath's parser reads the same digits again
                // where a narrowed copy loses its operator (tikz bend).
                m.unread_all(&text);
                true
            }
            1 => {
                let text = m.text_tokens("0", t.span);
                m.unread_all(&text);
                m.refine_value(sym, Value::from_num(Quantity::Int, Num::range(0, 0)))
            }
            _ => {
                let live = m.refine_value(sym, Value::from_num(Quantity::Int, Num::range(from.max(num.lo), num.hi)));
                m.unread(t);
                live
            }
        };
        match arms[..] {
            [] => false,
            [0] => {
                arm_of(self, 0);
                true
            }
            [_] if !zero => false,
            [arm] => {
                arm_of(self, arm);
                true
            }
            _ => self.split(sym, t.span, arms.len(), |m, i| arm_of(m, arms[i])),
        }
    }

    /// Unknown digits taken as one token (an undelimited argument, the
    /// token `\futurelet` looks at) are their first digit, one character
    /// of category 12. The rest, perhaps none, is read next (tex.web § 465
    /// prints a number as characters). Read as an undelimited argument
    /// (`skip`), spaces go first (tex.web § 393): text that may hold them
    /// is its first other character, or, spaces only, none (`None`).
    pub(crate) fn one_token(&mut self, t: Token, skip: bool) -> Option<Token> {
        let Some((class, true)) = self.typed_text_of(t) else { return Some(t) };
        if let Some(c) = self.text_len(t).filter(|_| self.is_lead(t)).and_then(|n| self.lead_first(t, false, n)) {
            return Some(Token::new(c, t.span));
        }
        // One token read, the rest holds one fewer: none at a bound of 1.
        let len = self.text_len(t).map(|n| n - 1);
        let rest = (len != Some(0)).then(|| self.unknown_text(Unk::Class(class, false, len, &[]), t.span));
        let spaces = skip && class.meets(TextClass::SPACE);
        if let Some(c) = class.one_char() {
            if let Some(rest) = rest {
                self.unread(rest);
            }
            return Some(Token::new(c, t.span));
        }
        // Text over two categories: a path per category of its first
        // character, and one for spaces only. Braces and names stay one token.
        let chars = Self::class_chars(if spaces { class.without(TextClass::SPACE) } else { class });
        let arms = chars.len() + usize::from(spaces);
        let Some(sym) = t.cs().filter(|_| !chars.is_empty() && arms > 1) else { return Some(t) };
        let mut first = None;
        if !self.split(sym, t.span, arms, |_, arm| {
            first = chars.get(arm).copied();
            true
        }) {
            // No more paths may part: one character of the class, the rest
            // put back. Braces or names may make the first more: read whole.
            let head = if spaces { class.without(TextClass::SPACE) } else { class };
            if head.meets(TextClass::new(TextClass::BRACE.0 | TextClass::CS.0)) {
                return Some(t);
            }
            if let Some(rest) = rest {
                self.unread(rest);
            }
            return Some(self.unknown_text(Unk::Class(head, true, Some(1), &[]), t.span));
        }
        let first = first?;
        if let Some(rest) = rest {
            self.unread(rest);
        }
        Some(Token::new(first, t.span))
    }

    /// The first character of the integer digits `t` ([`LEAD_MARK`]), at
    /// most `n` of them, after a sign or digit where `sign`: a path for
    /// `-` (every digit still to come), for `0` (nothing after it, no
    /// leading zero) and for 1-9 (at most `n - 1` digits after it), the
    /// rest put back. `None` where no more paths may part.
    pub(super) fn lead_first(&mut self, t: Token, sign: bool, n: u32) -> Option<Tok> {
        let span = t.span;
        let other = |c| Tok::Chr(c, Catcode::Other);
        let mut first = None;
        // The rest is made on the path that takes it: made before, it would
        // spend a rest serial ([`REST_SERIALS`]) where no path parts.
        let parted = self.split(t.cs()?, span, 2 + usize::from(sign), |m, arm| {
            let rest = match arm {
                0 => None,
                1 => (n > 1).then(|| m.unknown_text(Unk::Class(TextClass::DIGIT, false, Some(n - 1), &[]), span)),
                _ => Some(m.lead_digits(true, n, span)),
            };
            first = Some(other(['0', crate::engine::tex::UNKNOWN_NONZERO, '-'][arm]));
            if let Some(rest) = rest {
                m.unread(rest);
            }
            true
        });
        parted.then_some(first).flatten()
    }

    /// What a scan gives when it cannot vouch for its read: unknown text (tex.web § 392).
    /// Dropping it would say the argument was empty, which the scan never earned.
    pub(super) fn unknown_argument(&mut self, read: &[Token], span: Span) -> Vec<Token> {
        self.scan_abandoned = true;
        // A runaway scan drops the call and its arguments (tex.web § 396).
        if read.is_empty() || self.runaway != Runaway::No {
            return Vec::new();
        }
        // Typed by what the scan read: its classes and control sequences.
        vec![self.unknown_text(Unk::Of(&[read]), span)]
    }

    /// Whether `t` is wholly unknown text to a scan for `needle`: the
    /// unknown marker, or an unknown character that may be a token of
    /// `needle`. Not the rest of unknown text a scan split off: that is
    /// taken to hold no delimiter, so a loop that takes text apart ends
    /// (parting there again spends the command's choices on every pass,
    /// and hyperref's space loop then runs out of them).
    pub(super) fn is_unknown_text(&self, t: Token, needle: &[Tok]) -> bool {
        t.tok == Tok::Cs(self.unknown)
            || matches!(t.tok, Tok::Chr(c, _) if crate::engine::tex::is_unknown_char(c))
                && self.may_hold(t, needle) == Some(true)
    }

    /// Whether the argument a scan reads ends inside the wholly unknown
    /// text `t`: a path each way ([`Machine::branch`]). `None` where no
    /// more paths may part: the caller reads on and over-approximates
    /// the other end ([`Machine::unforked_end`]).
    pub(super) fn unknown_ends_argument(&mut self, t: Token) -> Option<bool> {
        let needed = self.scratch.fork_needed;
        self.unknown_end(t.span, needed).map(|arm| arm == 0)
    }

    /// The choice of where an argument ends in unknown text at `span`. Text a
    /// loop summary left there (a summary continuation) parts no path: the
    /// summary holds every pass, so the one path reads on and covers both
    /// ends ([`Machine::unforked_end`]), and no head stands on it again. Nor does it on a page being built: that
    /// a float fits ([`Machine::page_arm`]) says nothing of where a text ends.
    /// In a scan of text no one path covers both, as the text behind the call differs: the scan ends as a whole
    /// in unknown text, as at a refused conditional ([`Machine::widen_conditional`]).
    pub(super) fn unknown_end(&mut self, span: Span, needed: bool) -> Option<usize> {
        // A replay follows the choice its run made here.
        let scripted = self.script.get(self.choices.len()).is_some_and(|s| s.span == span);
        let assumed = !needed && !scripted && self.page_building(span).is_some();
        let arm = match (assumed || self.scratch.summarized.contains(&span), needed) {
            (true, _) => None,
            (_, true) => self.branch_needed(self.unknown, 2, span),
            _ => self.branch(self.unknown, 2, span),
        };
        // The scan reads on where TeX may have ended it: an error it runs into is a possible one.
        self.approximated |= arm.is_none();
        if arm.is_none()
            && !self.cutting()
            && self.scan_stop.is_none()
            && let Some(scan) = self.scans.iter().rposition(|a| a.text)
        {
            let message = "an argument may end inside unknown text, but no more paths may part: the expansion it is in is taken as unknown text";
            self.diagnose(Severity::Imprecision, "unforked-argument-end", span, message.into());
            self.scan_stop = Some(scan);
        }
        arm
    }

    /// No path parted where the argument `out` may end at `out[at]`, inside
    /// it or before it: the scan read on to the real end, whose delimiter
    /// `after` it took. The argument from `out[at]` on is unknown text
    /// covering both ends, and what the other end leaves to run after the
    /// call (the tail, the delimiter) may run (D8). Its effects are done
    /// before the call's body, not after it.
    pub(super) fn unforked_end(
        &mut self,
        mut out: Vec<Token>,
        at: Option<usize>,
        after: &[Token],
        span: Span,
    ) -> Vec<Token> {
        let Some(at) = at else { return out };
        let tail = out.split_off(at.min(out.len()));
        // A group or conditional the text between the ends opens or closes is open on TeX's path or not from here on.
        let between = [&tail[..], after].concat();
        self.read_outside |= !self.whole(&between) || between.iter().any(|&t| self.sure_prim(t).is_none());
        self.may_run_rest(&tail, after, span);
        if !tail.is_empty() {
            out.push(self.unknown_text(Unk::Of(&[&tail, &[]]), span));
        }
        self.end_refused(
            span,
            "an argument may end inside unknown text, but no more paths may part: it is read to its real end, as unknown text, and what the other end runs may have run",
        );
        out
    }

    /// Says that one path reads on past an argument end no path took. TeX may read other text from here on, so
    /// what the call and the lists below it raise are possible errors, as behind a cut.
    pub(super) fn end_refused(&mut self, span: Span, message: &str) {
        self.taint_after_cut();
        self.diagnose(Severity::Imprecision, "unforked-argument-end", span, message.into());
    }

    /// What an argument end no path took leaves to run: `tail`, the unknown
    /// or one-of tokens in it standing for any of their texts, then `after`.
    pub(super) fn may_run_rest(&mut self, tail: &[Token], after: &[Token], span: Span) {
        let mut named = Vec::new();
        let mut texts: Vec<Rc<[Token]>> = vec![Rc::from([tail, after].concat())];
        for &x in tail {
            named.extend(self.typed_shape(x).map(|(_, _, n)| n).unwrap_or_default());
            texts.extend(self.one_of_members(x).unwrap_or_default());
        }
        let texts: Vec<&[Token]> = texts.iter().map(|x| &x[..]).collect();
        self.may_run(self.unknown, &named, &texts, span);
    }

    /// What a test or read taught one arm of unknown `from` (a typed rest,
    /// one of several texts): its copies in the lists waiting above the
    /// nearest file, or in the call read now where `one_call`, become `to`.
    /// A copy is the same token from the same place.
    pub(crate) fn narrow_pending(&mut self, from: Token, to: &[Token], one_call: bool) {
        let same = |t: &Token| t.tok == from.tok && t.span == from.span;
        let swap = |toks: &[Token]| -> Vec<Token> {
            toks.iter().flat_map(|t| if same(t) { to } else { std::slice::from_ref(t) }).copied().collect()
        };
        for frame in self.input.iter_mut().rev() {
            match frame {
                Frame::Tokens { toks, pos, .. } => {
                    if toks[*pos..].iter().any(same) {
                        let mut new = toks[..*pos].to_vec();
                        new.extend(swap(&toks[*pos..]));
                        *toks = Rc::from(new);
                    }
                    if one_call {
                        break;
                    }
                }
                Frame::Returned(tokens) => {
                    let before = tokens.len();
                    *tokens = swap(tokens);
                    self.held_tokens = (self.held_tokens + tokens.len()).saturating_sub(before);
                }
                _ => break,
            }
        }
    }

    /// An argument that is one one-of token, used more than once, is one
    /// choice: its copies carry one mark ([`Machine::narrow_one_of_copies`]).
    pub(super) fn mark_one_choice(&mut self, m: &MacroDef, arguments: &mut [Vec<Token>]) {
        for (k, argument) in arguments.iter_mut().enumerate() {
            let [t] = &mut argument[..] else { continue };
            if self.one_of_members(*t).is_none() {
                continue;
            }
            let mut uses = m.replacement_text.iter().filter(|x| x.tok == Tok::Param(k as u8 + 1));
            if let (Some(first), Some(_)) = (uses.next(), uses.next()) {
                t.span = first.span;
                self.scratch.one_choice.insert((t.span, t.tok));
            }
        }
    }

    /// A path took `text` of one-of `t`. Copies of one argument waiting in
    /// the call read now took it too. Other tokens of the same texts may be
    /// other choices ([`Machine::one_of`] names a token by its texts).
    pub(crate) fn narrow_one_of_copies(&mut self, t: Token, text: &[Token]) {
        if self.scratch.one_choice.contains(&(t.span, t.tok)) {
            self.narrow_pending(t, text, true);
        }
    }

    /// The token lists waiting to be read above the nearest file, in
    /// reading order: what a scan sees without opening a file.
    pub(super) fn pending_lists(&self) -> Vec<Token> {
        let mut rest = Vec::new();
        for frame in self.input.iter().rev() {
            match frame {
                Frame::Tokens { toks, pos, .. } => rest.extend_from_slice(&toks[*pos..]),
                Frame::Returned(tokens) => rest.extend(tokens.iter().rev().copied()),
                _ => break,
            }
        }
        rest
    }

    /// What a loop pass has left to read, ordered: first the lines its
    /// streams have left (a pass that reads a line of a known file is one
    /// of finitely many), then [`Machine::levels_bound`], each `u32::MAX`
    /// where unbounded. A pass that begins with less ends by construction.
    /// Only a change of the stream half between passes reads the streams
    /// ([`Machine::compare_bounds`]): its value alone keys no package cache.
    pub(crate) fn pass_bound(&self, input: &Input, streams: &Streams) -> u64 {
        let lines = (!streams.contains_key(&ANY_STREAM)).then(|| {
            // An unread stream ([`deferred_line`]) may hold any number of lines.
            let left = |a: &At| match (a.lo == CLOSED, deferred_file(a)) {
                (true, _) => 0,
                (_, Some(_)) => u32::MAX as usize,
                _ => a.lines.len().saturating_sub(a.lo),
            };
            streams.values().map(|t| t.iter().map(left).max().unwrap_or(0)).sum::<usize>()
        });
        let tokens = self.levels_bound(input, false);
        let lines = lines.map(|n| u32::try_from(n).unwrap_or(u32::MAX - 1));
        u64::from(lines.unwrap_or(u32::MAX)) << 32 | u64::from(tokens.unwrap_or(u32::MAX))
    }

    /// Reads the streams if a pass bound `bound` is compared with one of
    /// `before`, whose stream halves differ ([`Machine::pass_bound`]). Equal
    /// halves leave the tokens to decide, whatever the streams hold.
    pub(crate) fn compare_bounds(&self, before: impl IntoIterator<Item = u64>, bound: u64) {
        if before.into_iter().any(|b| b >> 32 != bound >> 32) {
            self.use_streams();
        }
    }

    /// The most tokens `input`'s token lists may hold, typed text by its bound; `None` when none
    /// of it is bounded. `past_summaries` leaves out a summary's continuation: the
    /// unknown text a summarized loop left ([`Machine::read_unknown`] at its span).
    pub(crate) fn levels_bound(&self, input: &Input, past_summaries: bool) -> Option<u32> {
        let lists = input.iter().rev().map_while(|frame| match frame {
            Frame::Tokens { toks, pos, .. } => Some(&toks[*pos..]),
            Frame::Returned(tokens) => Some(&tokens[..]),
            _ => None,
        });
        let continuation = |t: &&Token| {
            past_summaries
                && t.cs().is_some_and(|s| self.is_unknown_marker(s))
                && self.scratch.summarized.contains(&t.span)
        };
        let (sum, bounded) = self.tokens_bound(lists.flatten().filter(|t| !continuation(t)))?;
        bounded.then_some(sum)
    }

    /// The most tokens `text` may hold and whether unknown text is among
    /// them: typed text by its bound, one of several texts by the longest.
    pub(super) fn tokens_bound<'t>(&self, text: impl Iterator<Item = &'t Token>) -> Option<(u32, bool)> {
        let (mut sum, mut bounded) = (0u32, false);
        for t in text {
            let n = match self.text_len(*t) {
                Some(n) => n,
                None => match self.one_of_nested(*t) {
                    explore::Nested::Open(inner) => {
                        let lens: Option<Vec<u32>> =
                            inner.texts.iter().map(|m| Some(self.tokens_bound(m.iter())?.0)).collect();
                        lens?.into_iter().max().unwrap_or(0)
                    }
                    explore::Nested::No if self.typed_shape(*t).is_none() && t.cs() != Some(self.unknown) => {
                        sum = sum.saturating_add(1);
                        continue;
                    }
                    // Unknown text, or a text that holds itself: no bound.
                    _ => return None,
                },
            };
            (sum, bounded) = (sum.saturating_add(n), true);
        }
        Some((sum, bounded))
    }

    /// Where `delimiter` starts in `text` at level 0, or `None` if a `}` at level 0
    /// comes first or it is absent.
    pub(super) fn find_delimiter(text: &[Token], delimiter: &[Tok]) -> Option<usize> {
        let mut depth = 0usize;
        for (i, t) in text.iter().enumerate() {
            match t.tok {
                Tok::Chr(_, Catcode::Begin) => depth += 1,
                Tok::Chr(_, Catcode::End) if depth == 0 => return None,
                Tok::Chr(_, Catcode::End) => depth -= 1,
                _ => {}
            }
            if depth == 0 && text[i..].iter().zip(delimiter).filter(|(t, d)| t.tok == **d).count() == delimiter.len() {
                return Some(i);
            }
        }
        None
    }

    /// A delimited scan that read `out` and now meets `t`, one of several
    /// texts that may hold `delimiter`: each text is looked at in its
    /// place. A text the delimiter lies inside ends the argument there,
    /// with the text's prefix in it and its rest read next. A delimiter
    /// that only straddles a text's end is the caller's
    /// ([`Machine::straddles`]). `Unknown` when a text is not known in full,
    /// its unknown text may hold the delimiter, or no more paths may part:
    /// the caller then ends the argument at `t`, read as unknown text.
    pub(super) fn scan_one_of(&mut self, t: Token, delimiter: &[Tok], out: &[Token], tail_free: bool) -> OneOfScan {
        let Some(texts) = self.one_of_members(t) else { return OneOfScan::Unknown };
        // Unknown text in a text may hold the delimiter, or go on one the
        // argument may end in.
        let continues = |m: &Self, x: &[Token]| {
            !tail_free && delimiter.len() > 1 && x.first().is_some_and(|f| m.hole(*f).is_some())
        };
        // Texts with unknown text that may hold the delimiter, known texts
        // without it, and known texts with it.
        let [mut dark, mut far, mut inside]: [Vec<usize>; 3] = Default::default();
        for (i, text) in texts.iter().enumerate() {
            match Self::find_delimiter(text, delimiter) {
                _ if continues(self, text) || self.hides_delimiter(text, delimiter) => dark.push(i),
                Some(_) => inside.push(i),
                None if explore::balanced(text) => far.push(i),
                None => return OneOfScan::Unknown,
            }
        }
        if !far.is_empty() {
            // No text holds it: the token is one more token of the argument,
            // unless a text ends in the delimiter's first tokens, which may
            // run on into what comes after (tex.web § 392): a path per text.
            if inside.is_empty() && dark.is_empty() {
                let begins = |x: &[Token]| {
                    let seen: Vec<Tok> = out.iter().chain(x).map(|t| t.tok).collect();
                    (1..delimiter.len().min(seen.len() + 1)).any(|j| seen[seen.len() - j..] == delimiter[..j])
                };
                if !far.iter().any(|&i| !texts[i].is_empty() && begins(&texts[i])) {
                    return OneOfScan::Pass;
                }
                return if self.split_one_of(t) { OneOfScan::Again } else { OneOfScan::Refused };
            }
            // The argument never ends in a text without the delimiter: a
            // path per kind, each with the token for its texts. Read as
            // unknown text instead, the scan would end in it on every pass
            // of a loop over it and never get past.
            let parts: Vec<Vec<usize>> = [dark, far, inside].into_iter().filter(|g| !g.is_empty()).collect();
            let parted = self.split_one_of_groups(t, t.span, &parts, |m, arm| {
                match &parts[arm][..] {
                    [one] => m.unread_all(&texts[*one]),
                    group => {
                        let token = m.one_of(group.iter().map(|&i| texts[i].clone()).collect(), t.span);
                        m.unread(token);
                    }
                }
                true
            });
            return if parted { OneOfScan::Again } else { OneOfScan::Refused };
        }
        // Unknown text may hold the delimiter or go on one: read as unknown.
        if !dark.is_empty() {
            return OneOfScan::Unknown;
        }
        let one = |m: &mut Self, parts: Vec<Rc<[Token]>>| -> Vec<Token> {
            let first = &parts[0];
            match parts.iter().all(|p| p.iter().map(|t| t.tok).eq(first.iter().map(|t| t.tok))) {
                true => first.to_vec(),
                false => vec![m.one_of(parts, t.span)],
            }
        };
        // The text before and after the delimiter part as two tokens of their
        // own, which lose which goes with which: a path per text instead
        // where the token is a macro's value read again later.
        if inside.len() > 1 && t.cs().is_some_and(|sym| self.one_of_owner(sym).is_some()) && self.code_apart(&texts) {
            return if self.split_one_of(t) { OneOfScan::Again } else { OneOfScan::Refused };
        }
        let mut argument = out.to_vec();
        let mut prefixes = Vec::new();
        let mut rests = Vec::new();
        for &i in &inside {
            let at = Self::find_delimiter(&texts[i], delimiter).expect("found above");
            prefixes.push(Rc::from(&texts[i][..at]));
            rests.push(Rc::from(&texts[i][at + delimiter.len()..]));
        }
        let back = one(self, rests);
        self.unread_all(&back);
        argument.extend(one(self, prefixes));
        OneOfScan::Argument(strip_braces(argument))
    }

    /// Whether `t` stands for one of several texts ([`Machine::one_of`])
    /// that a scan for `needle` cannot pass as one token: one of them may
    /// hold a token of the delimiter, or may be empty, so the delimiter
    /// could straddle it.
    pub(super) fn one_of_hides(&self, t: Token, needle: &[Tok], before: Option<Option<Token>>) -> bool {
        let Some(texts) = self.one_of_members(t) else { return false };
        // A text that may be empty lets the delimiter straddle it, where
        // what came before may begin the delimiter.
        let straddles = match before {
            None => true,
            Some(None) => false,
            Some(Some(p)) => {
                delimiter_prefix(needle).contains(&p.tok) || self.may_hold(p, needle).is_some_and(|may| may)
            }
        };
        if straddles && (before.is_none() || needle.len() > 1) && self.token_class(t, false).empty {
            return true;
        }
        texts.iter().any(|text| {
            text.iter().enumerate().any(|(i, x)| match x.tok {
                _ if self.may_hold(*x, needle).is_some() => {
                    let prev = if i == 0 { before } else { Some(text.get(i - 1).copied()) };
                    self.typed_may_hold(*x, prev, needle)
                }
                _ => {
                    let class = self.token_class(*x, false);
                    class.empty || needle.iter().any(|d| class.may_be(*d))
                }
            })
        })
    }
}
