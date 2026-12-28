//! Reading undelimited arguments.

use super::*;
use crate::analysis::facts::Code;

impl<'a> Machine<'a> {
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
        // tex.web § 362: the file closes before the call is dropped, so a scan around the call
        // reads on below it.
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

    /// Reads them as TeX reads a `\long` macro's (tex.web §§ 336-339, 392), for a call run without
    /// its macro. `None` if a file ends first, which is reported as TeX does.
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
            self.diagnose(Code::RunawayArgument, span, message);
        }
        None
    }

    /// Where the text runs on its own, the argument would be in what follows it, so the call is
    /// dropped. An empty argument would make a recursion that walks to a delimiter call itself for
    /// ever.
    pub(super) fn list_ended(&mut self) {
        if self.runaway == Runaway::No && self.at_text_end() {
            self.runaway = Runaway::Ended;
        }
    }

    /// Finding a text read out is counted, since the scan goes on in what is not there.
    pub(crate) fn at_text_end(&mut self) -> bool {
        let unread = |f: &&Frame| !matches!(f, Frame::Tokens { toks, pos, .. } if *pos >= toks.len());
        let ended = matches!(self.input.iter().rev().find(unread), Some(Frame::Boundary));
        self.scratch.lists_ended += u32::from(ended);
        ended
    }

    /// tex.web §§ 392, 396. After an `\outer` token the inserted `\par` ends even a `\long` call,
    /// silently.
    pub(super) fn runaway_argument(&mut self, t: Token) -> bool {
        let outer = self.runaway == Runaway::Outer;
        if self.long_argument && !outer {
            return false;
        }
        let Tok::Cs(sym) = t.tok else { return false };
        if sym != self.par {
            return false;
        }
        if !outer {
            self.unread(t);
            self.runaway = Runaway::Par;
        }
        true
    }

    pub fn skip_spaces(&mut self) {
        while let Some(t) = self.next_token() {
            if !t.is_space() {
                // tex.web § 393.
                self.unread_uncounted(t);
                return;
            }
            if matches!(self.scanner, Scanner::Matching(_)) {
                crate::analysis::observe::eaten_space(self, t.span);
            }
        }
    }

    fn argument_of(&mut self, toks: &[Token]) -> Vec<Token> {
        let mut argument = self.spare_args.0.pop().unwrap_or_default();
        argument.extend_from_slice(toks);
        argument
    }

    pub(super) fn keep_spare(&mut self, arguments: Vec<Vec<Token>>) {
        const SPARE: usize = 32;
        const LONGEST: usize = 256;
        for mut argument in arguments {
            if self.spare_args.0.len() < SPARE && argument.capacity() <= LONGEST {
                argument.clear();
                self.spare_args.0.push(argument);
            }
        }
    }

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
        // tex.web § 396 `flush_list`: what the argument swallowed, an `\end{document}` included,
        // never runs.
        match self.runaway {
            Runaway::FileEnded => {}
            _ => {
                self.diagnose(Code::UnbalancedGroup, at, "group never closes".into());
                self.unread_all(&out);
            }
        }
        let unknown = self.unknown_argument(&out, at);
        self.body = out;
        unknown
    }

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

    pub(super) fn digit_follows(&mut self) -> bool {
        use crate::engine::tex::{UNKNOWN_DIGIT, UNKNOWN_NONZERO};
        let Some(d) = self.next_token() else { return false };
        let digit = matches!(d.tok, Tok::Chr('0'..='9' | UNKNOWN_DIGIT | UNKNOWN_NONZERO, Catcode::Other));
        if !digit {
            self.unread(d);
        }
        digit
    }

    pub(super) fn stack_spent(&self) -> bool {
        self.stack_base.saturating_sub(stack_here()) > self.cfg.limits.stack.as_u64() as usize / 4
    }

    /// Nested reads count against `limits.nesting`. Past it the argument is unknown text and what
    /// TeX would take stays to be read as the next argument.
    pub fn read_undelimited(&mut self) -> Vec<Token> {
        if self.step_depth + self.read_depth >= self.cfg.limits.nesting || self.stack_spent() {
            let span = self.position_span();
            self.diagnose(Code::ArgumentNestingWidened,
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
            Some(t) if t.is_cat(Catcode::End) && self.after_cut() => {
                self.unread(t);
                self.cut_right_brace(t.span, Vec::new())
            }
            // tex.web § 395.
            Some(t) if t.is_cat(Catcode::End) => {
                self.unread(t);
                self.extra_right_brace(t);
                self.read_undelimited()
            }
            Some(t) if self.runaway_argument(t) => Vec::new(),
            Some(t) if let Some(num) = t.cs().and_then(|sym| self.typed_digits_of(sym)) => {
                let sym = t.cs().expect("typed digits are a name");
                if let Some((whole, k, i, j)) = self.typed_slice(sym) {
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
                if num.lo == num.hi {
                    let digits = self.text_tokens(&num.lo.to_string(), t.span);
                    self.unread_all(&digits);
                    return self.read_undelimited();
                }
                if self.part_digits(t, num) {
                    return self.read_undelimited();
                }
                // A macro that puts them back together reads them whole. Else digits of any length
                // part as TeX reads them, one token per parameter (tex.web § 392).
                if self.scratch.rejoined.1 {
                    self.read_whole.insert(sym);
                    return vec![t];
                }
                if num.lo <= 0 && self.part_signs(t, num, true) || num.lo > 0 && self.part_lengths(t, num) {
                    return self.read_undelimited();
                }
                self.read_whole.insert(sym);
                self.diagnose(Code::DigitsReadAsOneToken,
                    t.span,
                    "a number of unknown digits was read as one argument where TeX reads its first digit, since no more paths may part. The macro is assumed to put it back together whole".into(),
                );
                vec![t]
            }
            Some(t) if let Some((class, false)) = self.typed_text_of(t) => {
                if class == TextClass::DIGIT && self.digit_follows() {
                    let rest = self.unknown_text(Unk::Class(class, false, self.text_len(t), &[]), t.span);
                    self.unread(rest);
                    return vec![Token::new(Tok::Chr(crate::engine::tex::UNKNOWN_DIGIT, Catcode::Other), t.span)];
                }
                let head = class.without(TextClass::SPACE);
                if head == TextClass::EMPTY {
                    return self.read_undelimited();
                }
                // An empty one would leave a library call the `}` around it (tex.web § 395).
                if self.end_refutes_empty() {
                    let full = self.unknown_text(Unk::Class(class, true, self.text_len(t), &[]), t.span);
                    self.narrow_pending(t, &[full], false);
                    self.unread(full);
                    return self.read_undelimited();
                }
                if self.split_rest(t, class) {
                    return self.read_undelimited();
                }
                if class == TextClass::DIGIT && self.text_len(t).is_some() {
                    self.longest_digits(t);
                    let full = self.unknown_text(Unk::Class(class, true, self.text_len(t), &[]), t.span);
                    self.narrow_pending(t, &[full], false);
                    self.unread(full);
                    return self.read_undelimited();
                }
                // The argument is the text's first token or, for an empty text, the next argument.
                // One argument covers both, and nothing behind the text is taken.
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
                self.diagnose(Code::RestOrNextArgument,
                    t.span,
                    "unknown text that may be empty was read as an argument where no more paths may part: the argument is its first token or the argument after it, which stays to be read".into(),
                );
                match next {
                    Some((read, _)) => vec![self.unknown_text(Unk::Of(&[&[first], &read]), t.span)],
                    None => vec![first],
                }
            }
            Some(t) if self.one_of_matters(t) => match self.split_one_of(t) {
                true => self.read_undelimited(),
                // Unpaired first arguments and rests over-approximate.
                false if let Some((head, rest)) = self.one_of_first(t) => {
                    self.unread_all(&rest);
                    head
                }
                false if let Some(u) = self.one_of_then_next(t) => {
                    self.unread(u);
                    self.read_undelimited()
                }
                false => {
                    self.diagnose(Code::OneOfReadAsOneToken,
                        t.span,
                        "text that is one of several was read as one argument. Where its texts have more tokens than one, the rest is assumed not to matter".into(),
                    );
                    vec![t]
                }
            },
            Some(t) if t.tok == Tok::Chr(crate::engine::tex::UNKNOWN_CHAR, Catcode::Other) => {
                let Some(rest) = self.next_token() else { return vec![t] };
                let first =
                    self.text_len(rest).filter(|_| self.is_lead(rest)).and_then(|n| self.lead_first(rest, true, n));
                if first.is_none() {
                    self.unread(rest);
                }
                vec![Token::new(first.unwrap_or(t.tok), t.span)]
            }
            Some(t) => {
                self.note_shape(t.span, "{}");
                match self.one_token(t, true) {
                    Some(t) => self.argument_of(&[t]),
                    None => self.read_undelimited(),
                }
            }
        }
    }

    /// Library code compiles, so before an unmatched `}` an argument of possibly empty text is not
    /// empty.
    fn end_refutes_empty(&mut self) -> bool {
        self.reading.is_some_and(|at| self.may_refute(at)) && self.peek().is_some_and(|t| t.is_cat(Catcode::End))
    }

    pub(crate) fn part_digits(&mut self, t: Token, num: crate::engine::value::Num) -> bool {
        !crate::engine::scan::unbounded_digits(num) && self.part_lengths(t, num)
    }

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

    pub(super) fn longest_digits(&mut self, t: Token) {
        self.diagnose(Code::DigitsReadLongest,
            t.span,
            "no more paths may part over unknown digits read one by one: they are taken to have the most digits they may".into(),
        );
    }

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

    pub(crate) fn part_sign(&mut self, t: Token, num: crate::engine::value::Num) -> bool {
        self.part_signs(t, num, false)
    }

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
                // `\number` never prints `-0`, so a negative integer's magnitude is 1 or more.
                let negative = Num::range(num.lo, num.hi.min(-1));
                text.extend(m.digits_in(crate::engine::scan::magnitude(negative), t.span));
                // Not narrowed: pgfmath's parser reads the same digits again, where a narrowed copy
                // loses its operator (tikz bend).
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

    pub(crate) fn one_token(&mut self, t: Token, skip: bool) -> Option<Token> {
        let Some((class, true)) = self.typed_text_of(t) else { return Some(t) };
        if let Some(c) = self.text_len(t).filter(|_| self.is_lead(t)).and_then(|n| self.lead_first(t, false, n)) {
            return Some(Token::new(c, t.span));
        }
        let len = self.text_len(t).map(|n| n - 1);
        let rest = (len != Some(0)).then(|| self.unknown_text(Unk::Class(class, false, len, &[]), t.span));
        let spaces = skip && class.meets(TextClass::SPACE);
        if let Some(c) = class.one_char() {
            if let Some(rest) = rest {
                self.unread(rest);
            }
            return Some(Token::new(c, t.span));
        }
        let chars = Self::class_chars(if spaces { class.without(TextClass::SPACE) } else { class });
        let arms = chars.len() + usize::from(spaces);
        let Some(sym) = t.cs().filter(|_| !chars.is_empty() && arms > 1) else { return Some(t) };
        let mut first = None;
        if !self.split(sym, t.span, arms, |_, arm| {
            first = chars.get(arm).copied();
            true
        }) {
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

    pub(super) fn lead_first(&mut self, t: Token, sign: bool, n: u32) -> Option<Tok> {
        let span = t.span;
        let other = |c| Tok::Chr(c, Catcode::Other);
        let mut first = None;
        // Made only on the path that takes it, or it spends a rest serial ([`REST_SERIALS`]) where
        // no path parts.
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

    /// Unknown text, not nothing: an empty argument was never read (tex.web § 392).
    pub(super) fn unknown_argument(&mut self, read: &[Token], span: Span) -> Vec<Token> {
        self.scan_abandoned = true;
        if read.is_empty() || self.runaway != Runaway::No {
            return Vec::new();
        }
        vec![self.unknown_text(Unk::Of(&[read]), span)]
    }

    /// A rest that a scan split off counts as holding no delimiter, or parting there again each
    /// pass spends the command's choices and a loop that takes text apart never ends.
    pub(super) fn is_unknown_text(&self, t: Token, needle: &[Tok]) -> bool {
        t.tok == Tok::Cs(self.unknown)
            || matches!(t.tok, Tok::Chr(c, _) if crate::engine::tex::is_unknown_char(c))
                && self.may_hold(t, needle) == Some(true)
    }

    pub(super) fn unknown_ends_argument(&mut self, t: Token) -> Option<bool> {
        let needed = self.scratch.fork_needed;
        self.unknown_end(t.span, needed).map(|arm| arm == 0)
    }

    /// A loop summary's continuation parts no path, since the summary holds every pass. In a scan
    /// of text no one path covers both ends, so the scan ends as unknown text.
    pub(super) fn unknown_end(&mut self, span: Span, needed: bool) -> Option<usize> {
        let scripted = self.script.get(self.choices.len()).is_some_and(|s| s.span == span);
        let assumed = !needed && !scripted && self.page_building(span).is_some();
        let arm = match (assumed || self.scratch.summarized.contains(&span), needed) {
            (true, _) => None,
            (_, true) => self.branch_needed(self.unknown, 2, span),
            _ => self.branch(self.unknown, 2, span),
        };
        self.approximated |= arm.is_none();
        if arm.is_none()
            && !self.cutting()
            && self.scan_stop.is_none()
            && let Some(scan) = self.scans.iter().rposition(|a| a.text)
        {
            let message = "an argument may end inside unknown text, but no more paths may part: the expansion it is in is taken as unknown text";
            self.diagnose(Code::UnforkedArgumentEnd, span, message.into());
            self.scan_stop = Some(scan);
        }
        arm
    }

    /// No path parted where the argument may end at `out[at]`, so the scan read on to the real end
    /// (D8). The argument from there is unknown text, and what the other end leaves to run is run
    /// too.
    pub(super) fn unforked_end(
        &mut self,
        mut out: Vec<Token>,
        at: Option<usize>,
        after: &[Token],
        span: Span,
    ) -> Vec<Token> {
        let Some(at) = at else { return out };
        let tail = out.split_off(at.min(out.len()));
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

    /// What the call raises from here on are possible errors, as behind a cut.
    pub(super) fn end_refused(&mut self, span: Span, message: &str) {
        self.taint_after_cut();
        self.diagnose(Code::UnforkedArgumentEnd, span, message.into());
    }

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

    /// Other tokens of the same texts may be other choices, since a one-of token is named by its
    /// texts.
    pub(crate) fn narrow_one_of_copies(&mut self, t: Token, text: &[Token]) {
        if self.scratch.one_choice.contains(&(t.span, t.tok)) {
            self.narrow_pending(t, text, true);
        }
    }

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

    /// A pass that begins with less left than the one before ends by construction. Only a change in
    /// the stream half reads the streams, or their value would key package caches.
    pub(crate) fn pass_bound(&self, input: &Input, streams: &Streams) -> u64 {
        let lines = (!streams.contains_key(&ANY_STREAM)).then(|| {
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

    pub(crate) fn compare_bounds(&self, before: impl IntoIterator<Item = u64>, bound: u64) {
        if before.into_iter().any(|b| b >> 32 != bound >> 32) {
            self.use_streams();
        }
    }

    /// `past_summaries` leaves out the unknown text a summarized loop left.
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
                    _ => return None,
                },
            };
            (sum, bounded) = (sum.saturating_add(n), true);
        }
        Some((sum, bounded))
    }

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

    /// `Unknown` if a text is not fully known or no more paths may part: the caller then ends the
    /// argument at `t` as unknown text.
    pub(super) fn scan_one_of(&mut self, t: Token, delimiter: &[Tok], out: &[Token], tail_free: bool) -> OneOfScan {
        let Some(texts) = self.one_of_members(t) else { return OneOfScan::Unknown };
        let continues = |m: &Self, x: &[Token]| {
            !tail_free && delimiter.len() > 1 && x.first().is_some_and(|f| m.hole(*f).is_some())
        };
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
            // tex.web § 392: a text ending in the delimiter's first tokens may run on into what
            // follows.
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
            // A path per kind of text. Read as unknown text instead, every pass of a loop over it
            // would end the scan there.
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
        // Two separate tokens lose which text goes with which rest, so a macro value read again
        // later gets a path per text.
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

    /// A text that may be empty lets the delimiter straddle it.
    pub(super) fn one_of_hides(&self, t: Token, needle: &[Tok], before: Option<Option<Token>>) -> bool {
        let Some(texts) = self.one_of_members(t) else { return false };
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
